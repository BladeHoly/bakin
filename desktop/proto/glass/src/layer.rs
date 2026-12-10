//! Mode (c): «Refractar el escritorio». A DirectComposition layer of our own, composed **under**
//! GPUI's UI, fed by DXGI Desktop Duplication and blurred with Dual Kawase at half resolution.
//!
//! The tricks from docs/research/2026-11-07-refraccion-del-escritorio.md, «Los trucos»:
//! 1. work only when something changed: the duplication's dirty/move rects are intersected with
//!    the window (plus the blur's margin); if none touches it, nothing is copied or drawn;
//! 2. copy only what changed: a GPU mirror of the area under the window, patched rect by rect;
//! 3. **everything stays on the GPU**: the captured desktop is only ever copied GPU→GPU
//!    (`CopySubresourceRegion` into a DEFAULT-usage texture). There is no STAGING texture, no
//!    `Map`, no readback anywhere in this file: what Bakin sees behind its window never reaches
//!    the CPU, a file or the network. Keep it that way.
//! 4. Dual Kawase at half resolution (and lower);
//! 5. 30 fps cap;
//! 6. echo: rects inside our own window right after GPUI repainted are ours, and dropped;
//! 7. the capture is released while the window is hidden, minimized or cloaked, while a
//!    full-screen app is in front (OPT B4, `SHQueryUserNotificationState`), and retried 2 s after
//!    `DXGI_ERROR_ACCESS_LOST`.
//!
//! Two placements (`LayerTarget`):
//! * `Own` (default): the layer lives in a separate, click-through, never-activated window that
//!   **owns** GPUI's window (so it always stays right under it). Only that window gets
//!   `WDA_EXCLUDEFROMCAPTURE`, so the capture sees what's behind Bakin, while the UI itself is
//!   still visible to screenshots, OBS and Discord.
//! * `Same`: `CreateTargetForHwnd(gpui_hwnd, FALSE)`, a second, non-topmost target on GPUI's own
//!   HWND, composed under GPUI's topmost one. Display affinity is per HWND, so this layer can't
//!   be excluded from capture without excluding the UI too; the duplication then sees our own
//!   output under the window and every rect inside the window has to be treated as echo.

use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        Arc, Mutex,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use windows::{
    core::{w, Interface},
    Win32::{
        Foundation::*,
        Graphics::{
            Direct3D::*,
            Direct3D11::*,
            DirectComposition::*,
            Dwm::*,
            Dxgi::{Common::*, *},
            Gdi::*,
        },
        System::{LibraryLoader::GetModuleHandleW, Performance::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

static VS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/vs_main.cso"));
static PS_DOWN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ps_down.cso"));
static PS_UP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ps_up.cso"));
static PS_COMP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ps_comp.cso"));

const FRAME_MIN: Duration = Duration::from_millis(33); // 30 fps cap
const BLUR_MARGIN: i32 = 48; // physical px around the window that the blur reaches into
const ECHO_WINDOW_MS: u64 = 50;
const DOWN_LEVELS: usize = 4; // 1/2 → 1/4 → 1/8 → 1/16, then back up to 1/2

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayerTarget {
    Own,
    Same,
}

#[derive(Default)]
pub struct Stats {
    pub acquired: AtomicU64,
    pub timeouts: AtomicU64,
    pub pointer_only: AtomicU64,
    pub gated: AtomicU64,
    pub echo_rects: AtomicU64,
    /// Changed rects that touched the area under the window, and how many were exactly our
    /// own window's rect (our own present, reported back by DWM).
    pub rects_near: AtomicU64,
    pub rects_whole_window: AtomicU64,
    pub rect_samples: Mutex<Vec<String>>,
    pub processed: AtomicU64,
    pub releases: AtomicU64,
    pub access_lost: AtomicU64,
    pub fullscreen_pauses: AtomicU64,
    pub init_ms: AtomicU64,
    pub lag_us: Mutex<Vec<u64>>,
    pub error: Mutex<Option<String>>,
}

pub struct Shared {
    pub stop: AtomicBool,
    /// QPC ms of GPUI's last paint, for echo filtering.
    pub ui_paint_ms: AtomicU64,
    pub stats: Stats,
}

pub struct Layer {
    pub shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    layer_hwnd: Option<HWND>,
    gpui_hwnd: HWND,
}

pub fn qpc_ms() -> u64 {
    let mut c = 0i64;
    let mut f = 0i64;
    unsafe {
        let _ = QueryPerformanceCounter(&mut c);
        let _ = QueryPerformanceFrequency(&mut f);
    }
    (c as f64 * 1000.0 / f as f64) as u64
}

fn qpc_to_us(ticks: i64) -> u64 {
    let mut f = 0i64;
    unsafe {
        let _ = QueryPerformanceFrequency(&mut f);
    }
    (ticks as f64 * 1_000_000.0 / f as f64) as u64
}

unsafe extern "system" fn layer_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// The window's client area in physical screen coordinates.
pub fn client_rect_screen(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut r).ok()?;
        let mut pts = [POINT { x: r.left, y: r.top }, POINT { x: r.right, y: r.bottom }];
        MapWindowPoints(Some(hwnd), None, &mut pts);
        Some(RECT { left: pts[0].x, top: pts[0].y, right: pts[1].x, bottom: pts[1].y })
    }
}

impl Layer {
    /// Must be called on GPUI's thread (the layer window is pumped by GPUI's message loop).
    pub fn start(gpui_hwnd: HWND, target: LayerTarget) -> Layer {
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            ui_paint_ms: AtomicU64::new(0),
            stats: Stats::default(),
        });
        let layer_hwnd = match target {
            LayerTarget::Own => Some(unsafe { create_layer_window(gpui_hwnd) }),
            LayerTarget::Same => None,
        };
        let target_hwnd = layer_hwnd.unwrap_or(gpui_hwnd);
        let (g, t) = (gpui_hwnd.0 as isize, target_hwnd.0 as isize);
        let own = layer_hwnd.is_some();
        let sh = shared.clone();
        let thread = std::thread::Builder::new()
            .name("glass-layer".into())
            .spawn(move || {
                let gpui = HWND(g as *mut _);
                let tgt = HWND(t as *mut _);
                if let Err(e) = run(gpui, tgt, own, &sh) {
                    *sh.stats.error.lock().unwrap() = Some(format!("{e:?}"));
                    eprintln!("glass layer: {e:?}");
                }
            })
            .unwrap();
        Layer { shared, thread: Some(thread), layer_hwnd, gpui_hwnd }
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        self.shared.stop.store(true, Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if let Some(h) = self.layer_hwnd.take() {
            unsafe {
                SetWindowLongPtrW(self.gpui_hwnd, GWLP_HWNDPARENT, 0);
                let _ = DestroyWindow(h);
            }
        }
    }
}

unsafe fn create_layer_window(gpui_hwnd: HWND) -> HWND {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let class = w!("BakinProtoGlassLayer");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(layer_wndproc),
            hInstance: hinst.into(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc); // a second registration fails harmlessly
        let r = client_rect_screen(gpui_hwnd).unwrap_or_default();
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            class,
            w!("Bakin glass layer"),
            WS_POPUP,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .unwrap();
        // Rounded like GPUI's window, so the layer never sticks out of its corners.
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as _, 4);
        // Only this layer leaves the capture; the UI stays visible to recordings.
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        // The layer owns GPUI's window: an owned window always stays above its owner.
        SetWindowLongPtrW(gpui_hwnd, GWLP_HWNDPARENT, hwnd.0 as isize);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        hwnd
    }
}

struct Level {
    tex: ID3D11Texture2D,
    rtv: ID3D11RenderTargetView,
    srv: ID3D11ShaderResourceView,
    w: u32,
    h: u32,
}

struct Gpu {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps_down: ID3D11PixelShader,
    ps_up: ID3D11PixelShader,
    ps_comp: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    cbuf: ID3D11Buffer,
    output: IDXGIOutput1,
    out_origin: (i32, i32),
    out_size: (i32, i32),
}

/// Everything sized to the window: the mirror, the blur chain, the swap chain.
struct Sized {
    region: RECT, // in output coordinates: window + margin, clipped to the output
    window: RECT, // in output coordinates
    mirror: Level,
    downs: Vec<Level>,
    ups: Vec<Level>,
    swap: IDXGISwapChain1,
    _dcomp: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Params {
    halfpixel: [f32; 2],
    uv_off: [f32; 2],
    uv_scale: [f32; 2],
    sat: f32,
    pad: f32,
}

fn level(device: &ID3D11Device, w: u32, h: u32) -> windows::core::Result<Level> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w.max(1),
        Height: h.max(1),
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        // DEFAULT usage, GPU only: never STAGING, never CPU access (see the module docs).
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    unsafe {
        let mut tex = None;
        device.CreateTexture2D(&desc, None, Some(&mut tex))?;
        let tex = tex.unwrap();
        let mut rtv = None;
        device.CreateRenderTargetView(&tex, None, Some(&mut rtv))?;
        let mut srv = None;
        device.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
        Ok(Level { tex, rtv: rtv.unwrap(), srv: srv.unwrap(), w: w.max(1), h: h.max(1) })
    }
}

fn intersect(a: &RECT, b: &RECT) -> Option<RECT> {
    let r = RECT { left: a.left.max(b.left), top: a.top.max(b.top), right: a.right.min(b.right), bottom: a.bottom.min(b.bottom) };
    (r.left < r.right && r.top < r.bottom).then_some(r)
}

fn inside(a: &RECT, b: &RECT) -> bool {
    a.left >= b.left && a.top >= b.top && a.right <= b.right && a.bottom <= b.bottom
}

/// Finds the adapter + output that show the window, and builds the device on that adapter
/// (Desktop Duplication needs the device on the output's own adapter).
unsafe fn make_gpu(gpui: HWND) -> windows::core::Result<Gpu> {
    unsafe {
        let mon = MonitorFromWindow(gpui, MONITOR_DEFAULTTONEAREST);
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let mut i = 0;
        loop {
            let adapter = factory.EnumAdapters1(i)?; // errors out (NOT_FOUND) when none matched
            i += 1;
            let mut j = 0;
            while let Ok(out) = adapter.EnumOutputs(j) {
                j += 1;
                let desc = out.GetDesc()?;
                if desc.Monitor != mon {
                    continue;
                }
                let mut device = None;
                let mut ctx = None;
                D3D11CreateDevice(
                    &adapter,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1]),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut ctx),
                )?;
                let device: ID3D11Device = device.unwrap();
                let ctx = ctx.unwrap();
                let mut vs = None;
                device.CreateVertexShader(VS, None, Some(&mut vs))?;
                let ps = |b: &[u8]| -> windows::core::Result<ID3D11PixelShader> {
                    let mut p = None;
                    device.CreatePixelShader(b, None, Some(&mut p))?;
                    Ok(p.unwrap())
                };
                let (ps_down, ps_up, ps_comp) = (ps(PS_DOWN)?, ps(PS_UP)?, ps(PS_COMP)?);
                let sd = D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MaxLOD: D3D11_FLOAT32_MAX,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    ..Default::default()
                };
                let mut sampler = None;
                device.CreateSamplerState(&sd, Some(&mut sampler))?;
                let bd = D3D11_BUFFER_DESC {
                    ByteWidth: std::mem::size_of::<Params>() as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                };
                let mut cbuf = None;
                device.CreateBuffer(&bd, None, Some(&mut cbuf))?;
                let dc = desc.DesktopCoordinates;
                return Ok(Gpu {
                    device,
                    ctx,
                    vs: vs.unwrap(),
                    ps_down,
                    ps_up,
                    ps_comp,
                    sampler: sampler.unwrap(),
                    cbuf: cbuf.unwrap(),
                    output: out.cast()?,
                    out_origin: (dc.left, dc.top),
                    out_size: (dc.right - dc.left, dc.bottom - dc.top),
                });
            }
        }
    }
}

unsafe fn make_sized(gpu: &Gpu, target_hwnd: HWND, win_screen: RECT) -> windows::core::Result<Sized> {
    unsafe {
        let (ox, oy) = gpu.out_origin;
        let window = RECT { left: win_screen.left - ox, top: win_screen.top - oy, right: win_screen.right - ox, bottom: win_screen.bottom - oy };
        let out_rect = RECT { left: 0, top: 0, right: gpu.out_size.0, bottom: gpu.out_size.1 };
        let grown = RECT { left: window.left - BLUR_MARGIN, top: window.top - BLUR_MARGIN, right: window.right + BLUR_MARGIN, bottom: window.bottom + BLUR_MARGIN };
        let region = intersect(&grown, &out_rect).unwrap_or(out_rect);
        let (rw, rh) = ((region.right - region.left) as u32, (region.bottom - region.top) as u32);
        let mirror = level(&gpu.device, rw, rh)?;
        let mut downs = Vec::new();
        let (mut w, mut h) = (rw, rh);
        for _ in 0..DOWN_LEVELS {
            w = (w / 2).max(1);
            h = (h / 2).max(1);
            downs.push(level(&gpu.device, w, h)?);
        }
        // ups mirror downs[0..DOWN_LEVELS-1] sizes, from small to the half-res one
        let mut ups = Vec::new();
        for d in downs.iter().rev().skip(1) {
            ups.push(level(&gpu.device, d.w, d.h)?);
        }
        let (ww, wh) = ((window.right - window.left).max(1) as u32, (window.bottom - window.top).max(1) as u32);
        let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: ww,
            Height: wh,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            ..Default::default()
        };
        let swap = factory.CreateSwapChainForComposition(&gpu.device, &desc, None)?;
        let dxgi_device: IDXGIDevice = gpu.device.cast()?;
        let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
        // FALSE = not topmost: on GPUI's own HWND this target composes under GPUI's (TRUE) one.
        let target = dcomp.CreateTargetForHwnd(target_hwnd, false)?;
        let visual = dcomp.CreateVisual()?;
        visual.SetContent(&swap)?;
        target.SetRoot(&visual)?;
        dcomp.Commit()?;
        Ok(Sized { region, window, mirror, downs, ups, swap, _dcomp: dcomp, _target: target, _visual: visual })
    }
}

unsafe fn pass(gpu: &Gpu, ps: &ID3D11PixelShader, src: &ID3D11ShaderResourceView, rtv: &ID3D11RenderTargetView, w: u32, h: u32, p: Params) {
    unsafe {
        let ctx = &gpu.ctx;
        ctx.UpdateSubresource(&gpu.cbuf, 0, None, &p as *const _ as _, 0, 0);
        ctx.PSSetShaderResources(0, Some(&[None]));
        ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
        ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: w as f32, Height: h as f32, MinDepth: 0.0, MaxDepth: 1.0 }]));
        ctx.PSSetShader(ps, None);
        ctx.PSSetShaderResources(0, Some(&[Some(src.clone())]));
        ctx.Draw(3, 0);
        ctx.PSSetShaderResources(0, Some(&[None]));
        ctx.OMSetRenderTargets(None, None);
    }
}

unsafe fn render(gpu: &Gpu, s: &Sized) -> windows::core::Result<()> {
    unsafe {
        let ctx = &gpu.ctx;
        ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx.IASetInputLayout(None);
        ctx.VSSetShader(&gpu.vs, None);
        ctx.PSSetSamplers(0, Some(&[Some(gpu.sampler.clone())]));
        ctx.PSSetConstantBuffers(0, Some(&[Some(gpu.cbuf.clone())]));
        let hp = |l: &Level| [0.5 / l.w as f32, 0.5 / l.h as f32];
        let mut src = (&s.mirror.srv, hp(&s.mirror));
        for d in &s.downs {
            pass(gpu, &gpu.ps_down, src.0, &d.rtv, d.w, d.h, Params { halfpixel: src.1, ..Default::default() });
            src = (&d.srv, hp(d));
        }
        for u in &s.ups {
            pass(gpu, &gpu.ps_up, src.0, &u.rtv, u.w, u.h, Params { halfpixel: src.1, ..Default::default() });
            src = (&u.srv, hp(u));
        }
        let back: ID3D11Texture2D = s.swap.GetBuffer(0)?;
        let mut rtv = None;
        gpu.device.CreateRenderTargetView(&back, None, Some(&mut rtv))?;
        let rtv = rtv.unwrap();
        let (rw, rh) = ((s.region.right - s.region.left) as f32, (s.region.bottom - s.region.top) as f32);
        let p = Params {
            uv_off: [(s.window.left - s.region.left) as f32 / rw, (s.window.top - s.region.top) as f32 / rh],
            uv_scale: [(s.window.right - s.window.left) as f32 / rw, (s.window.bottom - s.window.top) as f32 / rh],
            sat: 1.6,
            ..Default::default()
        };
        let (ww, wh) = ((s.window.right - s.window.left) as u32, (s.window.bottom - s.window.top) as u32);
        pass(gpu, &gpu.ps_comp, src.0, &rtv, ww, wh, p);
        s.swap.Present(0, DXGI_PRESENT(0)).ok()?;
        Ok(())
    }
}

fn hidden(gpui: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(gpui).as_bool() || IsIconic(gpui).as_bool() {
            return true;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(gpui, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        cloaked != 0
    }
}

fn fullscreen_app_in_front() -> bool {
    matches!(unsafe { SHQueryUserNotificationState() }, Ok(s) if s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_BUSY || s == QUNS_PRESENTATION_MODE)
}

fn run(gpui: HWND, target: HWND, own: bool, sh: &Shared) -> windows::core::Result<()> {
    let st = &sh.stats;
    let t0 = Instant::now();
    let gpu = unsafe { make_gpu(gpui)? };
    let mut dup: Option<IDXGIOutputDuplication> = None;
    let mut sized: Option<Sized> = None;
    let mut win_screen = RECT::default();
    let mut force = true;
    let mut last_present = Instant::now() - FRAME_MIN;
    let mut last_fs_check = Instant::now() - Duration::from_secs(5);
    let mut fs_paused = false;
    let mut retry_at: Option<Instant> = None;
    let mut rects: Vec<RECT> = Vec::new();
    let mut moves: Vec<DXGI_OUTDUPL_MOVE_RECT> = Vec::new();
    let mut first = true;
    // Diagnostic: do everything but draw, to tell our own echo from real changes behind.
    let no_present = std::env::var("BAKIN_PROTO_NO_PRESENT").is_ok();
    let mut echo_pending = false;

    while !sh.stop.load(Relaxed) {
        if last_fs_check.elapsed() > Duration::from_secs(1) {
            last_fs_check = Instant::now();
            let fs = fullscreen_app_in_front();
            if fs && !fs_paused {
                st.fullscreen_pauses.fetch_add(1, Relaxed);
            }
            fs_paused = fs;
        }
        if hidden(gpui) || fs_paused {
            if dup.take().is_some() {
                st.releases.fetch_add(1, Relaxed);
            }
            force = true;
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        if let Some(at) = retry_at {
            if Instant::now() < at {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            retry_at = None;
        }
        // Follow the window: move the layer window with it, resize everything on a size change.
        let now_rect = client_rect_screen(gpui).unwrap_or_default();
        if now_rect != win_screen || sized.is_none() {
            let resized = (now_rect.right - now_rect.left, now_rect.bottom - now_rect.top) != (win_screen.right - win_screen.left, win_screen.bottom - win_screen.top);
            win_screen = now_rect;
            if own {
                unsafe {
                    let _ = SetWindowPos(target, None, win_screen.left, win_screen.top, win_screen.right - win_screen.left, win_screen.bottom - win_screen.top, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER);
                }
            }
            if resized || sized.is_none() {
                drop(sized.take()); // free the old textures and swap chain first
                sized = Some(unsafe { make_sized(&gpu, target, win_screen)? });
            } else if let Some(s) = sized.as_mut() {
                let (ox, oy) = gpu.out_origin;
                let w = RECT { left: win_screen.left - ox, top: win_screen.top - oy, right: win_screen.right - ox, bottom: win_screen.bottom - oy };
                let out_rect = RECT { left: 0, top: 0, right: gpu.out_size.0, bottom: gpu.out_size.1 };
                let grown = RECT { left: w.left - BLUR_MARGIN, top: w.top - BLUR_MARGIN, right: w.right + BLUR_MARGIN, bottom: w.bottom + BLUR_MARGIN };
                if let Some(r) = intersect(&grown, &out_rect) {
                    if (r.right - r.left, r.bottom - r.top) == (s.region.right - s.region.left, s.region.bottom - s.region.top) {
                        s.region = r;
                        s.window = w;
                    } else {
                        sized = Some(unsafe { make_sized(&gpu, target, win_screen)? });
                    }
                }
            }
            force = true;
        }
        let s = sized.as_ref().unwrap();
        if dup.is_none() {
            match unsafe { gpu.output.DuplicateOutput(&gpu.device) } {
                Ok(d) => dup = Some(d),
                Err(e) => {
                    *st.error.lock().unwrap() = Some(format!("DuplicateOutput: {e:?}"));
                    retry_at = Some(Instant::now() + Duration::from_secs(2));
                    continue;
                }
            }
            force = true;
        }
        let d = dup.as_ref().unwrap();
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut res: Option<IDXGIResource> = None;
        match unsafe { d.AcquireNextFrame(100, &mut info, &mut res) } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                st.timeouts.fetch_add(1, Relaxed);
                continue;
            }
            Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                st.access_lost.fetch_add(1, Relaxed);
                dup = None;
                retry_at = Some(Instant::now() + Duration::from_secs(2));
                continue;
            }
            Err(e) => return Err(e),
        }
        st.acquired.fetch_add(1, Relaxed);
        if info.LastPresentTime == 0 && !force {
            st.pointer_only.fetch_add(1, Relaxed);
            unsafe { d.ReleaseFrame()? };
            continue;
        }
        // Which changed rects touch the area under the window?
        rects.clear();
        let win_rect_in_out = s.window;
        if info.TotalMetadataBufferSize > 0 {
            unsafe {
                let mut need = 0u32;
                moves.resize((info.TotalMetadataBufferSize as usize / std::mem::size_of::<DXGI_OUTDUPL_MOVE_RECT>()) + 1, Default::default());
                if d.GetFrameMoveRects((moves.len() * std::mem::size_of::<DXGI_OUTDUPL_MOVE_RECT>()) as u32, moves.as_mut_ptr(), &mut need).is_ok() {
                    let n = need as usize / std::mem::size_of::<DXGI_OUTDUPL_MOVE_RECT>();
                    rects.extend(moves[..n].iter().map(|m| m.DestinationRect));
                }
                let base = rects.len();
                rects.resize(base + info.TotalMetadataBufferSize as usize / std::mem::size_of::<RECT>() + 1, RECT::default());
                let cap = ((rects.len() - base) * std::mem::size_of::<RECT>()) as u32;
                if d.GetFrameDirtyRects(cap, rects.as_mut_ptr().add(base), &mut need).is_ok() {
                    rects.truncate(base + need as usize / std::mem::size_of::<RECT>());
                } else {
                    rects.truncate(base);
                }
            }
        }
        let ui_recent = qpc_ms().saturating_sub(sh.ui_paint_ms.load(Relaxed)) < ECHO_WINDOW_MS;
        let mut copy: Vec<RECT> = Vec::new();
        let mut trigger = false;
        let echo_frame = echo_pending && info.LastPresentTime != 0;
        for r in &rects {
            let Some(c) = intersect(r, &s.region) else { continue };
            st.rects_near.fetch_add(1, Relaxed);
            if *r == s.window {
                st.rects_whole_window.fetch_add(1, Relaxed);
            }
            {
                let mut v = st.rect_samples.lock().unwrap();
                if v.len() >= 12 {
                    v.remove(0); // keep the latest ones, after the window settled
                }
                {
                    v.push(format!("{}x{}@{},{} (win {}x{}@{},{})", r.right - r.left, r.bottom - r.top, r.left, r.top, s.window.right - s.window.left, s.window.bottom - s.window.top, s.window.left, s.window.top));
                }
            }
            // Echo (trick 6). Our layer is excluded from the capture, but DWM still reports the
            // area we presented as dirty in the next frame, often merged with whatever else
            // changed on screen. So right after our own present, the part of a rect that falls
            // inside the window doesn't count as a change; GPUI repaints, the same. In `Same`
            // placement the capture shows our own layer, so the window's area never counts.
            // Every changed rect near the window is still copied into the mirror (GPU only): it
            // only decides whether to *draw*.
            copy.push(c);
            let touches_window = intersect(&c, &win_rect_in_out).is_some();
            // DWM may report one present twice (flip chain), so a rect that is exactly our window
            // is always ours: something behind changing exactly that rect is far-fetched.
            let ours_exactly = *r == s.window;
            let echo = touches_window && (!own || echo_frame || ours_exactly || (ui_recent && inside(&c, &win_rect_in_out)));
            if echo {
                st.echo_rects.fetch_add(1, Relaxed);
            } else if touches_window {
                trigger = true;
            }
        }
        if info.LastPresentTime != 0 {
            echo_pending = false;
        }
        if force {
            copy = vec![s.region];
            trigger = true;
        }
        if !trigger {
            // Nothing under the window changed (the margin is refreshed, but not drawn).
            st.gated.fetch_add(1, Relaxed);
            if !copy.is_empty() {
                unsafe {
                    let desk: ID3D11Texture2D = res.unwrap().cast()?;
                    for c in &copy {
                        let b = D3D11_BOX { left: c.left as u32, top: c.top as u32, front: 0, right: c.right as u32, bottom: c.bottom as u32, back: 1 };
                        gpu.ctx.CopySubresourceRegion(&s.mirror.tex, 0, (c.left - s.region.left) as u32, (c.top - s.region.top) as u32, 0, &desk, 0, Some(&b));
                    }
                }
            }
            unsafe { d.ReleaseFrame()? };
            continue;
        }
        // GPU→GPU copies of the changed parts into the mirror. No staging, no Map: the captured
        // desktop never leaves the GPU.
        unsafe {
            let desk: ID3D11Texture2D = res.unwrap().cast()?;
            for c in &copy {
                let b = D3D11_BOX { left: c.left as u32, top: c.top as u32, front: 0, right: c.right as u32, bottom: c.bottom as u32, back: 1 };
                gpu.ctx.CopySubresourceRegion(&s.mirror.tex, 0, (c.left - s.region.left) as u32, (c.top - s.region.top) as u32, 0, &desk, 0, Some(&b));
            }
            d.ReleaseFrame()?;
        }
        force = false;
        let since = last_present.elapsed();
        if since < FRAME_MIN {
            std::thread::sleep(FRAME_MIN - since);
        }
        if !no_present {
            unsafe { render(&gpu, s)? };
            echo_pending = true;
        }
        last_present = Instant::now();
        st.processed.fetch_add(1, Relaxed);
        if info.LastPresentTime != 0 {
            let mut now = 0i64;
            unsafe {
                let _ = QueryPerformanceCounter(&mut now);
            }
            st.lag_us.lock().unwrap().push(qpc_to_us(now - info.LastPresentTime));
        }
        if first {
            first = false;
            st.init_ms.store(t0.elapsed().as_millis() as u64, Relaxed);
        }
    }
    Ok(())
}

