//! Process numbers: private working set (Task Manager's «Memoria»), commit, this
//! process's video memory (DXGI per-process usage), CPU time and time since launch.

use windows::Win32::Foundation::{FILETIME, HANDLE};
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

#[derive(Clone, Copy, Default, Debug)]
pub struct Mem {
    pub private_ws_mb: f64,
    pub commit_mb: f64,
    pub vram_mb: f64,
}

pub fn mem(vram: &Vram) -> Mem {
    let mut c = PROCESS_MEMORY_COUNTERS_EX2::default();
    c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
    unsafe {
        let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS, c.cb);
    }
    Mem {
        private_ws_mb: c.PrivateWorkingSetSize as f64 / 1048576.0,
        commit_mb: c.PrivateUsage as f64 / 1048576.0,
        vram_mb: vram.usage_mb(),
    }
}

pub struct Vram(Vec<IDXGIAdapter3>);

impl Vram {
    pub fn new() -> Self {
        let mut out = Vec::new();
        unsafe {
            if let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() {
                let mut i = 0;
                while let Ok(a) = f.EnumAdapters1(i) {
                    i += 1;
                    if let Ok(d) = a.GetDesc1() {
                        if d.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                            continue;
                        }
                    }
                    if let Ok(a3) = windows::core::Interface::cast::<IDXGIAdapter3>(&a) {
                        out.push(a3);
                    }
                }
            }
        }
        Vram(out)
    }

    /// Local + non-local video memory this process has committed, over all adapters.
    pub fn usage_mb(&self) -> f64 {
        let mut total = 0u64;
        for a in &self.0 {
            for group in [DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL] {
                let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                if unsafe { a.QueryVideoMemoryInfo(0, group, &mut info) }.is_ok() {
                    total += info.CurrentUsage;
                }
            }
        }
        total as f64 / 1048576.0
    }
}

fn ft(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

fn times() -> (u64, u64) {
    let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    let h: HANDLE = unsafe { GetCurrentProcess() };
    unsafe {
        let _ = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u);
    }
    (ft(c), ft(k) + ft(u))
}

/// CPU time used by the process so far, in ms.
pub fn cpu_ms() -> f64 {
    times().1 as f64 / 10_000.0
}

/// Milliseconds since the process was created (launch → now).
pub fn since_launch_ms() -> f64 {
    let created = times().0;
    let now = {
        let st = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
        // FILETIME epoch is 1601-01-01
        (st.as_nanos() / 100) as u64 + 116_444_736_000_000_000
    };
    now.saturating_sub(created) as f64 / 10_000.0
}

pub fn percentile(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let i = ((v.len() - 1) as f64 * p).round() as usize;
    v[i]
}
