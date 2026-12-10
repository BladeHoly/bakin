//! The probe's element registry: test id → role and bounds from the last frame.
//! Process-wide (the probe's HTTP thread reads a frozen copy).

use std::collections::BTreeMap;
use std::sync::Mutex;

use gpui_kit::{Bounds, Pixels};

#[derive(Clone, Debug)]
pub struct Node {
    pub role: &'static str,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

static NODES: Mutex<BTreeMap<&'static str, Node>> = Mutex::new(BTreeMap::new());

pub fn record(id: &'static str, role: &'static str, b: Bounds<Pixels>) {
    let n = Node {
        role,
        x: f32::from(b.origin.x),
        y: f32::from(b.origin.y),
        w: f32::from(b.size.width),
        h: f32::from(b.size.height),
    };
    NODES.lock().unwrap().insert(id, n);
}

pub fn snapshot() -> BTreeMap<&'static str, Node> {
    NODES.lock().unwrap().clone()
}
