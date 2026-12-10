//! Z9: the minimal debug-only probe. HTTP/1 on 127.0.0.1:<random>, a 32-byte
//! random token written to a scratch file; every request needs
//! `Authorization: Bearer <token>` (else 401) and a loopback Host (else 403).
//! `/tree` (test ids + bounds), `/screenshot` (PrintWindow of OUR window
//! only), `/metrics`. Compiled only with `feature = "probe"`.

use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use windows::Win32::Foundation::HWND;

use crate::win32;

pub struct Probe {
    pub port: u16,
    pub token: String,
}

pub fn start(out_dir: &Path, main_hwnd: isize, metrics: Arc<Mutex<Value>>) -> std::io::Result<Probe> {
    let server = tiny_http::Server::http("127.0.0.1:0")
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    let port = server.server_addr().to_ip().map(|a| a.port()).unwrap_or(0);
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).map_err(|e| std::io::Error::other(e.to_string()))?;
    let token: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    std::fs::write(
        out_dir.join("probe.json"),
        serde_json::to_vec_pretty(&json!({"port": port, "token": token, "pid": std::process::id()}))?,
    )?;
    let expected = format!("Bearer {token}");
    std::thread::Builder::new().name("proto-probe".into()).spawn(move || {
        for req in server.incoming_requests() {
            let header = |name: &'static str| {
                req.headers()
                    .iter()
                    .find(|h| h.field.equiv(name))
                    .map(|h| h.value.as_str().to_string())
            };
            let host_ok = header("Host").is_some_and(|h| {
                h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}")
            });
            if !host_ok {
                let _ = req.respond(tiny_http::Response::from_string("bad host").with_status_code(403));
                continue;
            }
            if header("Authorization").as_deref() != Some(expected.as_str()) {
                let _ = req.respond(tiny_http::Response::from_string("no token").with_status_code(401));
                continue;
            }
            let url = req.url().to_string();
            let json_ct = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
            match url.split('?').next().unwrap_or("") {
                "/tree" => {
                    let nodes: Vec<Value> = crate::registry::snapshot()
                        .into_iter()
                        .map(|(id, n)| json!({"id": id, "role": n.role, "bounds": [n.x, n.y, n.w, n.h]}))
                        .collect();
                    let hwnd = HWND(main_hwnd as *mut _);
                    let r = win32::window_rect(hwnd);
                    let body = json!({
                        "window": {"rect_px": [r.left, r.top, r.right - r.left, r.bottom - r.top],
                                   "dpi": win32::window_dpi(hwnd)},
                        "nodes": nodes,
                    });
                    let _ = req.respond(tiny_http::Response::from_string(body.to_string()).with_header(json_ct));
                }
                "/screenshot" => {
                    let flags = if url.contains("plain=1") { 0 } else { win32::PW_RENDERFULLCONTENT };
                    let cap = win32::print_window(HWND(main_hwnd as *mut _), flags);
                    let ratio = cap.non_black_ratio();
                    let resp = tiny_http::Response::from_data(cap.png())
                        .with_header(tiny_http::Header::from_bytes("Content-Type", "image/png").unwrap())
                        .with_header(
                            tiny_http::Header::from_bytes("X-Non-Black", format!("{ratio:.4}")).unwrap(),
                        )
                        .with_header(
                            tiny_http::Header::from_bytes("X-PrintWindow-Ok", cap.ok.to_string()).unwrap(),
                        );
                    let _ = req.respond(resp);
                }
                "/metrics" => {
                    let mut m = metrics.lock().unwrap().clone();
                    let (pws, ws, pb) = win32::memory_mb();
                    m["private_ws_mb"] = json!(pws);
                    m["ws_mb"] = json!(ws);
                    m["private_bytes_mb"] = json!(pb);
                    let _ = req.respond(tiny_http::Response::from_string(m.to_string()).with_header(json_ct));
                }
                _ => {
                    let _ = req.respond(tiny_http::Response::from_string("not found").with_status_code(404));
                }
            }
        }
    })?;
    Ok(Probe { port, token })
}

/// A tiny HTTP/1.0 client for the self-test (std only).
pub fn get(port: u16, path: &str, token: Option<&str>) -> std::io::Result<(u16, Vec<(String, String)>, Vec<u8>)> {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port))?;
    s.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
    let auth = token.map(|t| format!("Authorization: Bearer {t}\r\n")).unwrap_or_default();
    write!(s, "GET {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\n{auth}\r\n")?;
    let mut buf = Vec::new();
    s.read_to_end(&mut buf)?;
    let split = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(buf.len());
    let head = String::from_utf8_lossy(&buf[..split]).to_string();
    let body = buf.get(split + 4..).unwrap_or(&[]).to_vec();
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    Ok((status, headers, body))
}
