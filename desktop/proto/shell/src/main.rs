//! Bakin 1.0 step zero: the shell prototype binary.
//!
//!   bakin-proto-shell --auto  --out DIR    runs every Z1/Z4/Z7/Z9 check, writes DIR/results-<label>.json, quits
//!   bakin-proto-shell --empty --out DIR    one empty window: first frame + private working set, quits
//!   bakin-proto-shell --interactive        main + mini + tray for the user's by-hand checks
//!   bakin-proto-shell --wfp X Y            helper: prints WindowFromPoint(X,Y) from ANOTHER process
//!   bakin-proto-shell bakin-proto://...    second instance: forwards its args through the pipe
//!
//! Hard rules: windows open with `focus: false`, are shown with
//! SWP_NOACTIVATE, nothing calls activate_window / SetForegroundWindow /
//! SendInput; only messages to our own windows; no registry writes.

mod probe;
mod system;
mod win32;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bakin_proto_shell::{registry, MainView, MiniView, TITLEBAR_H};
use gpui_kit::{
    div, point, prelude::*, px, rgb, size, AnyWindowHandle, App, AsyncApp, Bounds, Entity,
    TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
};
use serde_json::{json, Value};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Auto,
    Empty,
    Interactive,
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

fn main() {
    let t0 = Instant::now();
    let args: Vec<String> = std::env::args().collect();

    if let Some(i) = args.iter().position(|a| a == "--wfp") {
        let x: i32 = args[i + 1].parse().unwrap();
        let y: i32 = args[i + 2].parse().unwrap();
        let h = win32::root_of(win32::window_from_point(x, y));
        println!("{}", h.0 as isize);
        return;
    }

    let mode = if args.iter().any(|a| a == "--auto") {
        Mode::Auto
    } else if args.iter().any(|a| a == "--empty") {
        Mode::Empty
    } else {
        Mode::Interactive
    };
    let out_dir = PathBuf::from(arg_value(&args, "--out").unwrap_or_else(|| ".".into()));
    let _ = std::fs::create_dir_all(&out_dir);
    let label = arg_value(&args, "--label").unwrap_or_else(|| "run".into());

    // Single instance (Z7). --empty runs don't take part (measurement only).
    let instance_rx = if mode == Mode::Empty {
        None
    } else {
        match system::acquire_instance() {
            system::Instance::Secondary => {
                let fwd: Vec<String> = args.iter().skip(1).cloned().collect();
                match system::forward_to_primary(&fwd) {
                    Ok(()) => {
                        println!("forwarded");
                        std::process::exit(0)
                    }
                    Err(e) => {
                        eprintln!("forward failed: {e}");
                        std::process::exit(3)
                    }
                }
            }
            system::Instance::Primary { _mutex, rx } => {
                std::mem::forget(_mutex);
                Some(rx)
            }
        }
    };

    let fg_before = win32::foreground();
    let results = Arc::new(Mutex::new(json!({
        "label": label,
        "gpui": "gpui-pre =0.3.11 + gpui-kit =0.9.0",
        "direct_composition_disabled": std::env::var("GPUI_DISABLE_DIRECT_COMPOSITION").is_ok(),
        "foreground_before": fg_before.0 as isize,
    })));

    gpui_kit::application().run(move |cx: &mut App| {
        gpui_kit::init(cx);
        // AUMID for the process (no registry: SetCurrentProcessExplicitAppUserModelID only).
        cx.set_app_identity("BakinProto.Shell", "Bakin prototipo");
        let first_frame: Rc<RefCell<Option<f64>>> = Rc::new(RefCell::new(None));

        let monitors = win32::monitors();
        // Prefer the secondary monitor (games usually run on the primary one).
        let target = monitors
            .iter()
            .find(|m| m["primary"] == false)
            .or(monitors.first())
            .cloned()
            .unwrap_or(json!({"work_px": [0, 0, 1280, 720], "scale": 1.0}));
        let work: Vec<i32> = target["work_px"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap() as i32)
            .collect();
        let scale = target["scale"].as_f64().unwrap_or(1.0) as f32;
        results.lock().unwrap()["monitors"] = json!(monitors);
        results.lock().unwrap()["target_monitor"] = target.clone();

        let opts = |w: f32, h: f32, kind: WindowKind| WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.), px(0.)),
                size: size(px(w), px(h)),
            })),
            titlebar: Some(TitlebarOptions {
                title: Some("Bakin prototipo".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            focus: false,
            show: false,
            kind,
            window_background: WindowBackgroundAppearance::Opaque,
            window_min_size: Some(size(px(200.), px(48.))),
            ..Default::default()
        };

        if mode == Mode::Empty {
            let ff = first_frame.clone();
            let (handle, _) = gpui_kit::open_window(opts(360., 64., WindowKind::Normal), cx, move |window, cx| {
                window.on_next_frame(move |_, _| {
                    *ff.borrow_mut() = Some(t0.elapsed().as_secs_f64() * 1000.0);
                });
                cx.new(|_| EmptyView)
            })
            .expect("open empty window");
            let drawn_ms = registry::snapshot().contains_key("empty").then(|| t0.elapsed().as_secs_f64() * 1000.0);
            let results = results.clone();
            let out_dir = out_dir.clone();
            let work = work.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                let hwnd = wait_hwnd(handle, cx).await;
                place_and_show(hwnd, work[0] + work[2] - 400, work[1] + work[3] - 140, 360., 64., scale);
                let visible_ms = t0.elapsed().as_secs_f64() * 1000.0;
                wait_first_frame(&first_frame, cx, 2000).await;
                let ffm = *first_frame.borrow();
                sleep(cx, 3000).await;
                let (pws, ws, pb) = win32::memory_mb();
                let mut r = results.lock().unwrap();
                r["empty"] = json!({
                    "first_frame_drawn_ms": drawn_ms,
                    "visible_ms": visible_ms,
                    "first_vsync_frame_ms": ffm,
                    "private_ws_mb_after_3s": pws,
                    "ws_mb": ws,
                    "private_bytes_mb": pb,
                    "foreground_after_is_ours": win32::foreground() == hwnd,
                    "foreground_unchanged": win32::foreground() == fg_before,
                });
                write_results(&out_dir, &r);
                drop(r);
                cx.update(|cx| cx.quit());
            })
            .detach();
            return;
        }

        // ---- main + mini, both hidden until their first frame ----
        let ff = first_frame.clone();
        let (main_handle, main_view) = gpui_kit::open_window(opts(720., 440., WindowKind::Normal), cx, move |window, cx| {
            window.on_next_frame(move |_, _| {
                *ff.borrow_mut() = Some(t0.elapsed().as_secs_f64() * 1000.0);
            });
            cx.new(|cx| MainView::new(window, cx))
        })
        .expect("open main window");
        // GPUI draws (and presents) the first frame synchronously inside open_window
        let drawn_ms = registry::snapshot()
            .contains_key("input-1")
            .then(|| t0.elapsed().as_secs_f64() * 1000.0);
        let (mini_handle, _) = gpui_kit::open_window(opts(360., 64., WindowKind::Normal), cx, |_, cx| cx.new(|_| MiniView))
            .expect("open mini window");

        // tray inside GPUI's loop
        let tray = system::create_tray();
        results.lock().unwrap()["z7_tray"] = match &tray {
            Ok(_) => json!({"ok": true, "created_on": "gpui main thread"}),
            Err(e) => json!({"ok": false, "error": e}),
        };
        let tray = Rc::new(RefCell::new(tray.ok()));

        // pump tray/menu/instance events into the foreground executor
        let received: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        {
            let received = received.clone();
            let tray = tray.clone();
            cx.spawn(async move |cx: &mut AsyncApp| loop {
                sleep(cx, 100).await;
                if let Some(rx) = &instance_rx {
                    while let Ok(msg) = rx.try_recv() {
                        received.borrow_mut().push(msg);
                    }
                }
                while let Ok(ev) = tray_icon::menu::MenuEvent::receiver().try_recv() {
                    let quit = tray.borrow().as_ref().is_some_and(|t| t.quit_id == ev.id);
                    received.borrow_mut().push(format!("menu:{:?}", ev.id));
                    if quit {
                        let _ = cx.update(|cx| cx.quit());
                    }
                }
                while let Ok(ev) = tray_icon::TrayIconEvent::receiver().try_recv() {
                    if let tray_icon::TrayIconEvent::Click { .. } = ev {
                        received.borrow_mut().push("tray:click".into());
                    }
                }
            })
            .detach();
        }

        let results = results.clone();
        let out_dir = out_dir.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            let main = wait_hwnd(main_handle, cx).await;
            let mini = wait_hwnd(mini_handle, cx).await;
            let visible_before_show = win32::is_visible(main);
            let fg_mid = win32::foreground();

            // place on the target monitor, still hidden; let GPUI redraw at the final size
            let (mx, my) = (work[0] + 40, work[1] + 40);
            let sp = |v: f32| (v * scale).round() as i32;
            place_hidden(main, mx, my, 720., 440., scale);
            place_hidden(mini, mx + sp(300.), my + sp(300.), 360., 64., scale);
            sleep(cx, 50).await;
            let cap_hidden = win32::print_window(main, win32::PW_RENDERFULLCONTENT);
            win32::show_no_activate(main, mx, my, sp(720.), sp(440.));
            win32::show_no_activate(mini, mx + sp(300.), my + sp(300.), sp(360.), sp(64.));
            let visible_ms = t0.elapsed().as_secs_f64() * 1000.0;
            // capture right after showing: content already there = no flash
            let cap0 = win32::print_window(main, win32::PW_RENDERFULLCONTENT);
            let fired = wait_first_frame(&first_frame, cx, 1000).await;
            let first_frame_ms = *first_frame.borrow();
            sleep(cx, 300).await;
            let fg_after_show = win32::foreground();

            let gpui_scale = main_handle
                .update(cx, |_, w, _| w.scale_factor())
                .unwrap_or(0.0);
            let gpui_displays: Vec<Value> = cx
                .update(|cx| {
                    cx.displays()
                        .iter()
                        .map(|d| {
                            let b = d.bounds();
                            json!({"id": format!("{:?}", d.id()),
                                   "bounds": [f32::from(b.origin.x), f32::from(b.origin.y),
                                              f32::from(b.size.width), f32::from(b.size.height)]})
                        })
                        .collect::<Vec<Value>>()
                });

            {
                let mut r = results.lock().unwrap();
                r["z1_show"] = json!({
                    "first_frame_drawn_ms_sync_in_open_window": drawn_ms,
                    "visible_ms": visible_ms,
                    "first_vsync_frame_after_show_fired": fired,
                    "first_vsync_frame_after_show_ms": first_frame_ms,
                    "capture_while_hidden_non_black": cap_hidden.non_black_ratio(),
                    "hidden_until_shown": !visible_before_show,
                    "capture_right_after_show_non_black": cap0.non_black_ratio(),
                    "style": format!("{:#x}", win32::style(main)),
                    "ex_style": format!("{:#x}", win32::ex_style(main)),
                    "has_WS_THICKFRAME": win32::style(main) & WS_THICKFRAME.0 != 0,
                    "has_WS_EX_NOREDIRECTIONBITMAP": win32::ex_style(main) & 0x0020_0000 != 0,
                });
                r["z4_dpi"] = json!({
                    "main_window_dpi": win32::window_dpi(main),
                    "gpui_scale_factor": gpui_scale,
                    "gpui_displays": gpui_displays,
                });
                r["z4_focus"] = json!({
                    "foreground_before": fg_before.0 as isize,
                    "foreground_after_open_hidden": fg_mid.0 as isize,
                    "foreground_after_show": fg_after_show.0 as isize,
                    "ours_never_foreground": fg_mid != main && fg_mid != mini && fg_after_show != main && fg_after_show != mini,
                    "unchanged": fg_after_show == fg_before,
                });
            }
            let _ = std::fs::write(out_dir.join(format!("shot-after-show-{label}.png")), cap0.png());

            if mode == Mode::Interactive {
                // by-hand session: mini topmost with its left half click-through
                win32::set_topmost(mini, true);
                win32::subclass_pass_region(mini, sp(180.));
                #[cfg(feature = "probe")]
                {
                    let metrics = Arc::new(Mutex::new(json!({"first_frame_drawn_ms": drawn_ms})));
                    let _ = probe::start(&out_dir, main.0 as isize, metrics);
                }
                let _keep = (main_view, tray);
                // stays until the tray's «Salir» or closing the window
                loop {
                    sleep(cx, 1000).await;
                    let open = cx.update(|cx| cx.windows().len());
                    if open == 0 {
                        let _ = cx.update(|cx| cx.quit());
                        return;
                    }
                }
            }

            // ---------------- Z1: hit tests (messages only) ----------------
            let r = win32::window_rect(main);
            let (midx, midy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
            let edges = [
                ("left", r.left + 2, midy, "HTLEFT"),
                ("right", r.right - 3, midy, "HTRIGHT"),
                ("top", midx, r.top + 2, "HTTOP"),
                ("bottom", midx, r.bottom - 3, "HTBOTTOM"),
                ("top_left", r.left + 2, r.top + 2, "HTTOPLEFT"),
                ("top_right", r.right - 3, r.top + 2, "HTTOPRIGHT"),
                ("bottom_left", r.left + 2, r.bottom - 3, "HTBOTTOMLEFT"),
                ("bottom_right", r.right - 3, r.bottom - 3, "HTBOTTOMRIGHT"),
            ];
            let mut edge_res = Vec::new();
            let mut edges_ok = 0;
            for (name, x, y, want) in edges {
                let got = win32::ht_name(win32::nc_hit_test(main, x, y));
                if got == want {
                    edges_ok += 1;
                }
                edge_res.push(json!({"edge": name, "got": got, "want": want}));
            }
            // title bar areas: tell GPUI where the "mouse" is with a posted WM_MOUSEMOVE, then hit-test
            let nodes = registry::snapshot();
            let cr = win32::client_rect_screen(main);
            let mut areas = Vec::new();
            let mut areas_ok = 0;
            for (id, want) in [
                ("titlebar-drag", "HTCAPTION"),
                ("btn-min", "HTMINBUTTON"),
                ("btn-max", "HTMAXBUTTON"),
                ("btn-close", "HTCLOSE"),
                ("input-1", "HTCLIENT"),
            ] {
                let Some(n) = nodes.get(id) else {
                    areas.push(json!({"id": id, "error": "not in registry"}));
                    continue;
                };
                let (lx, ly) = (n.x + n.w / 2., n.y + n.h / 2.);
                let (cxp, cyp) = (sp(lx), sp(ly));
                win32::post_mouse_move(main, cxp, cyp);
                sleep(cx, 80).await;
                let got = win32::ht_name(win32::nc_hit_test(main, cr.left + cxp, cr.top + cyp));
                if got == want {
                    areas_ok += 1;
                }
                areas.push(json!({"id": id, "got": got, "want": want}));
            }
            unsafe {
                let _ = PostMessageW(Some(main), 0x02A3 /* WM_MOUSELEAVE */, Default::default(), Default::default());
            }
            results.lock().unwrap()["z1_hit_test"] = json!({
                "edges": edge_res, "edges_ok": edges_ok,
                "caption_areas": areas, "caption_ok": areas_ok,
                "titlebar_h_logical": TITLEBAR_H,
            });

            // ---------------- Z4: topmost live ----------------
            let t = Instant::now();
            let on = win32::set_topmost(mini, true) && win32::is_topmost(mini);
            let off = win32::set_topmost(mini, false) && !win32::is_topmost(mini);
            let on2 = win32::set_topmost(mini, true) && win32::is_topmost(mini);
            let toggle_us = t.elapsed().as_micros();
            sleep(cx, 100).await;
            let fg_topmost = win32::foreground();
            results.lock().unwrap()["z4_topmost"] = json!({
                "on": on, "off": off, "on_again": on2, "three_toggles_us": toggle_us,
                "foreground_unchanged": fg_topmost == fg_before,
            });

            // ---------------- Z4: click-through ----------------
            let mr = win32::window_rect(mini);
            let left_pt = (mr.left + sp(60.), (mr.top + mr.bottom) / 2);
            let right_pt = (mr.right - sp(60.), (mr.top + mr.bottom) / 2);
            let main_free_pt = (r.left + sp(100.), r.bottom - sp(40.)); // main, not under mini
            let wfp_other = |x: i32, y: i32| -> isize {
                let exe = std::env::current_exe().unwrap();
                std::process::Command::new(exe)
                    .args(["--wfp", &x.to_string(), &y.to_string()])
                    .output()
                    .ok()
                    .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok())
                    .unwrap_or(0)
            };
            let name = |h: isize| -> &'static str {
                if h == main.0 as isize {
                    "main"
                } else if h == mini.0 as isize {
                    "mini"
                } else {
                    "other"
                }
            };
            let main_on_top_there = name(wfp_other(main_free_pt.0, main_free_pt.1)) == "main";
            let mini_on_top = name(wfp_other(left_pt.0, left_pt.1)) == "mini";

            // (a) subclass + HTTRANSPARENT on the left 180 px
            let sub_ok = win32::subclass_pass_region(mini, sp(180.));
            sleep(cx, 50).await;
            let a = json!({
                "subclass_installed": sub_ok,
                "nchittest_left": win32::ht_name(win32::nc_hit_test(mini, left_pt.0, left_pt.1)),
                "nchittest_right": win32::ht_name(win32::nc_hit_test(mini, right_pt.0, right_pt.1)),
                "same_thread_window_from_point_left": name(win32::root_of(win32::window_from_point(left_pt.0, left_pt.1)).0 as isize),
                "other_process_window_from_point_left": name(wfp_other(left_pt.0, left_pt.1)),
                "other_process_window_from_point_right": name(wfp_other(right_pt.0, right_pt.1)),
                "still_renders_non_black": win32::print_window(mini, win32::PW_RENDERFULLCONTENT).non_black_ratio(),
            });
            win32::remove_subclass(mini);

            // (b) WS_EX_TRANSPARENT alone
            let ex0 = win32::ex_style(mini);
            unsafe {
                SetWindowLongPtrW(mini, GWL_EXSTYLE, (ex0 | WS_EX_TRANSPARENT.0) as isize);
            }
            sleep(cx, 50).await;
            let b = json!({
                "ex_style": format!("{:#x}", win32::ex_style(mini)),
                "other_process_window_from_point_left": name(wfp_other(left_pt.0, left_pt.1)),
                "still_renders_non_black": win32::print_window(mini, win32::PW_RENDERFULLCONTENT).non_black_ratio(),
            });
            unsafe {
                SetWindowLongPtrW(mini, GWL_EXSTYLE, ex0 as isize);
            }

            // (c) WS_EX_LAYERED | WS_EX_TRANSPARENT on top of WS_EX_NOREDIRECTIONBITMAP
            let ex_after = win32::set_whole_click_through(mini, true);
            sleep(cx, 200).await;
            // force a GPUI redraw while layered
            let _ = mini_handle.update(cx, |_, w, _| w.refresh());
            sleep(cx, 200).await;
            let c = json!({
                "ex_style": format!("{:#x}", ex_after),
                "other_process_window_from_point_left": name(wfp_other(left_pt.0, left_pt.1)),
                "other_process_window_from_point_right": name(wfp_other(right_pt.0, right_pt.1)),
                "still_renders_non_black": win32::print_window(mini, win32::PW_RENDERFULLCONTENT).non_black_ratio(),
            });
            let _ = std::fs::write(
                out_dir.join(format!("shot-mini-layered-{label}.png")),
                win32::print_window(mini, win32::PW_RENDERFULLCONTENT).png(),
            );
            win32::set_whole_click_through(mini, false);
            sleep(cx, 100).await;
            results.lock().unwrap()["z4_click_through"] = json!({
                "precondition_main_on_top_at_free_point": main_on_top_there,
                "precondition_mini_on_top": mini_on_top,
                "a_subclass_httransparent": a,
                "b_ws_ex_transparent_only": b,
                "c_layered_plus_transparent": c,
            });

            // ---------------- Z4: two windows ----------------
            results.lock().unwrap()["z4_two_windows"] = json!({
                "main_visible": win32::is_visible(main),
                "mini_visible": win32::is_visible(mini),
                "open_windows": cx.update(|cx| cx.windows().len()),
            });

            // ---------------- Z7 ----------------
            let hk = system::hotkey_roundtrip();
            let smtc = system::smtc_probe();
            let toast = system::toast_probe("BakinProto.Shell");
            // second instance forwards a link through the pipe
            let exe = std::env::current_exe().unwrap();
            let t = Instant::now();
            let second = std::process::Command::new(&exe)
                .arg("bakin-proto://open?x=1&y=%C3%B1")
                .output();
            let mut got = false;
            for _ in 0..30 {
                sleep(cx, 50).await;
                if received.borrow().iter().any(|m| m.contains("bakin-proto://open?x=1")) {
                    got = true;
                    break;
                }
            }
            {
                let mut r = results.lock().unwrap();
                r["z7_hotkey"] = hk;
                r["z7_smtc"] = smtc;
                r["z7_toast"] = toast;
                r["z7_toast"]["note"] = json!("gpui-pre show_system_notification writes HKCU\\Software\\Classes\\AppUserModelId\\<id> (system_notifications.rs:191): not called");
                r["z7_single_instance"] = json!({
                    "second_exit_code": second.as_ref().ok().and_then(|o| o.status.code()),
                    "second_stdout": second.as_ref().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default(),
                    "primary_received": got,
                    "roundtrip_ms": t.elapsed().as_millis(),
                    "messages": received.borrow().clone(),
                });
                r["z7_deep_link"] = json!({"registry_written": false, "register_fn_compiled": true,
                    "gpui_register_url_scheme": "unimplemented on Windows (platform.rs:1152)"});
            }

            // ---------------- Z9: probe ----------------
            #[cfg(feature = "probe")]
            {
                let metrics = Arc::new(Mutex::new(json!({"first_frame_drawn_ms": drawn_ms, "visible_ms": visible_ms, "first_vsync_frame_ms": first_frame_ms})));
                match probe::start(&out_dir, main.0 as isize, metrics) {
                    Ok(p) => {
                        let (port, token) = (p.port, p.token.clone());
                        let out = out_dir.clone();
                        let lbl = label.clone();
                        let res = cx
                            .background_executor()
                            .spawn(async move {
                                let unauth = probe::get(port, "/tree", None).map(|r| r.0).unwrap_or(0);
                                let bad_token = probe::get(port, "/tree", Some("nope")).map(|r| r.0).unwrap_or(0);
                                let tree = probe::get(port, "/tree", Some(&token)).ok();
                                let tree_json: Value = tree
                                    .as_ref()
                                    .and_then(|t| serde_json::from_slice(&t.2).ok())
                                    .unwrap_or(json!(null));
                                let ids: Vec<String> = tree_json["nodes"]
                                    .as_array()
                                    .map(|a| a.iter().filter_map(|n| n["id"].as_str().map(String::from)).collect())
                                    .unwrap_or_default();
                                let shot = |q: &str| {
                                    probe::get(port, &format!("/screenshot{q}"), Some(&token)).ok().map(|(s, h, b)| {
                                        let hv = |k: &str| h.iter().find(|x| x.0 == k).map(|x| x.1.clone());
                                        (s, hv("x-non-black"), hv("x-printwindow-ok"), b)
                                    })
                                };
                                let full = shot("");
                                let plain = shot("?plain=1");
                                if let Some((_, _, _, b)) = &full {
                                    let _ = std::fs::write(out.join(format!("probe-screenshot-{lbl}.png")), b);
                                }
                                let metrics = probe::get(port, "/metrics", Some(&token))
                                    .ok()
                                    .and_then(|m| serde_json::from_slice::<Value>(&m.2).ok());
                                json!({
                                    "port_random": port,
                                    "no_token_status": unauth,
                                    "bad_token_status": bad_token,
                                    "tree_status": tree.as_ref().map(|t| t.0),
                                    "tree_ids": ids,
                                    "screenshot_full_content": full.as_ref().map(|f| json!({"status": f.0, "non_black": f.1, "printwindow_ok": f.2, "png_bytes": f.3.len()})),
                                    "screenshot_plain_flags0": plain.as_ref().map(|f| json!({"status": f.0, "non_black": f.1, "printwindow_ok": f.2})),
                                    "metrics": metrics,
                                })
                            })
                            .await;
                        results.lock().unwrap()["z9_probe"] = res;
                    }
                    Err(e) => results.lock().unwrap()["z9_probe"] = json!({"error": e.to_string()}),
                }
            }

            // ---------------- memory with two windows, final focus check ----------------
            let (pws, ws, pb) = win32::memory_mb();
            {
                let mut r = results.lock().unwrap();
                r["memory_two_windows_mb"] = json!({"private_ws": pws, "ws": ws, "private_bytes": pb});
                let fg_end = win32::foreground();
                r["z4_focus"]["foreground_end"] = json!(fg_end.0 as isize);
                r["z4_focus"]["unchanged_at_end"] = json!(fg_end == fg_before);
                r["z4_focus"]["ours_at_end"] = json!(fg_end == main || fg_end == mini);
                r["main_view_clicks"] = json!(cx.update(|cx| main_view.read(cx).clicks));
                write_results(&out_dir, &r);
            }
            drop(tray.borrow_mut().take());
            let _ = cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

struct EmptyView;
impl gpui_kit::Render for EmptyView {
    fn render(&mut self, _: &mut gpui_kit::Window, _: &mut gpui_kit::Context<Self>) -> impl gpui_kit::IntoElement {
        bakin_proto_shell::tracked("empty", "region", div().size_full().bg(rgb(0x121218)))
    }
}

async fn sleep(cx: &mut AsyncApp, ms: u64) {
    cx.background_executor().timer(Duration::from_millis(ms)).await;
}

async fn wait_hwnd(handle: AnyWindowHandle, cx: &mut AsyncApp) -> HWND {
    handle
        .update(cx, |_, window, _| win32::hwnd_of(window))
        .unwrap_or_default()
}

async fn wait_first_frame(ff: &Rc<RefCell<Option<f64>>>, cx: &mut AsyncApp, max_ms: u64) -> bool {
    let start = Instant::now();
    while ff.borrow().is_none() {
        if start.elapsed().as_millis() as u64 > max_ms {
            return false;
        }
        sleep(cx, 5).await;
    }
    true
}

fn place_hidden(hwnd: HWND, x: i32, y: i32, w: f32, h: f32, scale: f32) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            (w * scale).round() as i32,
            (h * scale).round() as i32,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

fn place_and_show(hwnd: HWND, x: i32, y: i32, w: f32, h: f32, scale: f32) {
    win32::show_no_activate(hwnd, x, y, (w * scale).round() as i32, (h * scale).round() as i32);
}

fn write_results(out_dir: &std::path::Path, r: &Value) {
    let label = r["label"].as_str().unwrap_or("run");
    let _ = std::fs::write(
        out_dir.join(format!("results-{label}.json")),
        serde_json::to_vec_pretty(r).unwrap(),
    );
}

#[allow(dead_code)]
fn _types(_: Entity<MainView>) {}
