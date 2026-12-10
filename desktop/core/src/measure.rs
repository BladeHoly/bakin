//! Measuring without telemetry (PLAN-1.0 A8, §2; OPT N1): with `BAKIN_MEASURE=1` (and
//! `BAKIN_HOME`, so only a test copy measures), Bakin writes `measure.json` in its data
//! folder every 10 s and when it quits. Nothing leaves the PC; nothing is measured
//! otherwise (every call below is a no-op then).
//!
//! What the window calls:
//!
//! * [`first_frame`] when its first frame is drawn (GPUI's `on_next_frame`): ms since the
//!   process started (Windows' own creation time, so the loader counts too);
//! * [`library_ready`] when the whole library is listed;
//! * [`frame`] for every frame drawn, with its CPU time (render → last paint), and
//!   [`scroll_frame`] instead while it scrolls; p50/p95 of each go to the file;
//! * [`input`] on every user event: a 10 s window with none is *idle*, and the frames
//!   drawn in idle windows give `idle_frames_per_min` (≤ 5) and `gpu_idle_pct` (< 1 %).
//!
//! Every 10 s a thread samples the private working set of every process in Bakin's
//! tree (this one and everything below it, as the Task Manager counts it), their CPU %
//! of the machine, and their GPU % from PDH's `\GPU Engine(*)\Utilization Percentage`
//! (instances `pid_<pid>_…_engtype_<type>`: summed per engine type, the busiest type,
//! as the Task Manager shows it). The keys match `packaging/budgets.json`.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

pub const FILE: &str = "measure.json";
pub const PERIOD: Duration = Duration::from_secs(10);
/// Samples kept in the file (10 minutes).
const KEEP_SAMPLES: usize = 60;

/// `BAKIN_MEASURE=1`.
pub fn enabled() -> bool {
    std::env::var_os("BAKIN_MEASURE").is_some_and(|v| v == "1")
}

// ------------------------------------------------------------------ frame times

/// Frame times in 0.1 ms buckets up to 200 ms (anything slower lands in the last one).
#[derive(Clone, Debug)]
pub struct Histogram {
    buckets: Vec<u64>,
    count: u64,
}

const BUCKET_MS: f64 = 0.1;
const BUCKETS: usize = 2000;

impl Default for Histogram {
    fn default() -> Self {
        Histogram { buckets: vec![0; BUCKETS + 1], count: 0 }
    }
}

impl Histogram {
    pub fn add(&mut self, d: Duration) {
        let i = ((d.as_secs_f64() * 1000.0 / BUCKET_MS) as usize).min(BUCKETS);
        self.buckets[i] += 1;
        self.count += 1;
    }

    pub fn count(&self) -> u64 {
        self.count
    }

    /// The `p`-th percentile (0–100) in ms, as the bucket's upper edge; None when empty.
    pub fn percentile(&self, p: f64) -> Option<f64> {
        if self.count == 0 {
            return None;
        }
        let rank = ((p / 100.0) * self.count as f64).ceil().max(1.0) as u64;
        let mut seen = 0;
        for (i, n) in self.buckets.iter().enumerate() {
            seen += n;
            if seen >= rank {
                return Some(round2((i + 1) as f64 * BUCKET_MS));
            }
        }
        None
    }
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

// ------------------------------------------------------------------ GPU (PDH)

/// The pid in a `GPU Engine` instance name (`pid_1234_luid_0x…_phys_0_eng_3_engtype_3D`).
pub fn instance_pid(name: &str) -> Option<u32> {
    name.strip_prefix("pid_")?.split('_').next()?.parse().ok()
}

fn instance_engtype(name: &str) -> &str {
    name.rsplit_once("engtype_").map(|(_, t)| t).unwrap_or("")
}

/// The GPU % of these processes from `(instance, utilization)` pairs: summed per engine
/// type, the busiest type (the Task Manager's «GPU» column).
pub fn gpu_pct(instances: &[(String, f64)], pids: &HashSet<u32>) -> f64 {
    let mut by_type: HashMap<&str, f64> = HashMap::new();
    for (name, v) in instances {
        if instance_pid(name).is_some_and(|p| pids.contains(&p)) && v.is_finite() {
            *by_type.entry(instance_engtype(name)).or_default() += v;
        }
    }
    round2(by_type.values().copied().fold(0.0, f64::max))
}

// ------------------------------------------------------------------ the state

#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    /// Seconds since measuring started.
    pub t: f64,
    pub mb: f64,
    pub cpu_pct: f64,
    pub gpu_pct: f64,
    pub frames: u64,
    pub idle: bool,
}

#[derive(Default)]
struct State {
    first_frame_ms: Option<f64>,
    library_ready_ms: Option<f64>,
    frames: Histogram,
    scroll: Histogram,
    /// frames drawn and whether a user event came, since the last sample
    window_frames: u64,
    window_input: bool,
    idle_secs: f64,
    idle_frames: u64,
    idle_gpu: Vec<f64>,
    samples: VecDeque<Sample>,
    processes: Vec<(u32, String, f64)>,
    peak_mb: f64,
    cpu_sum: f64,
}

pub struct Measure {
    file: PathBuf,
    started: Instant,
    /// ms the process had lived when measuring started
    age_at_start_ms: f64,
    state: Mutex<State>,
}

static GLOBAL: OnceLock<Measure> = OnceLock::new();

/// Start measuring into `<BAKIN_HOME>/measure.json` if `BAKIN_MEASURE=1` and
/// `BAKIN_HOME` is set (a test copy); None otherwise. The sampler runs every 10 s.
pub fn start_from_env() -> Option<&'static Measure> {
    if !enabled() {
        return None;
    }
    let home = std::env::var_os("BAKIN_HOME").filter(|h| !h.is_empty())?;
    Some(start(Path::new(&home), PERIOD))
}

/// Start measuring into `<dir>/measure.json` (once; later calls return the same).
pub fn start(dir: &Path, period: Duration) -> &'static Measure {
    let mut fresh = false;
    let m = GLOBAL.get_or_init(|| {
        fresh = true;
        Measure::new(dir.join(FILE))
    });
    if fresh {
        let _ = std::thread::Builder::new().name("bakin-measure".into()).spawn(move || m.run(period));
    }
    m
}

fn global() -> Option<&'static Measure> {
    GLOBAL.get()
}

/// The window drew its first frame.
pub fn first_frame() {
    if let Some(m) = global() {
        m.first_frame();
    }
}

/// The whole library is listed.
pub fn library_ready() {
    if let Some(m) = global() {
        m.library_ready();
    }
}

/// A frame was drawn; `cpu` = its CPU time (render → last paint).
pub fn frame(cpu: Duration) {
    if let Some(m) = global() {
        m.frame(cpu, false);
    }
}

/// A frame was drawn while scrolling.
pub fn scroll_frame(cpu: Duration) {
    if let Some(m) = global() {
        m.frame(cpu, true);
    }
}

/// The user did something (key, click, wheel, drag): this window isn't idle.
pub fn input() {
    if let Some(m) = global() {
        m.input();
    }
}

/// Write the file now (quitting).
pub fn finish() {
    if let Some(m) = global() {
        let _ = m.write();
    }
}

impl Measure {
    pub fn new(file: PathBuf) -> Measure {
        Measure { file, started: Instant::now(), age_at_start_ms: sys::process_age_ms().unwrap_or(0.0), state: Mutex::new(State::default()) }
    }

    /// ms since the process started.
    pub fn since_process_start_ms(&self) -> f64 {
        round2(self.age_at_start_ms + self.started.elapsed().as_secs_f64() * 1000.0)
    }

    pub fn first_frame(&self) {
        let ms = self.since_process_start_ms();
        self.state.lock().unwrap().first_frame_ms.get_or_insert(ms);
    }

    pub fn library_ready(&self) {
        let ms = self.since_process_start_ms();
        self.state.lock().unwrap().library_ready_ms.get_or_insert(ms);
    }

    pub fn frame(&self, cpu: Duration, scrolling: bool) {
        let mut s = self.state.lock().unwrap();
        s.window_frames += 1;
        if scrolling {
            s.scroll.add(cpu);
        } else {
            s.frames.add(cpu);
        }
    }

    pub fn input(&self) {
        self.state.lock().unwrap().window_input = true;
    }

    /// Close the current window with a sample (memory MB, CPU %, GPU %, its processes).
    pub fn record(&self, secs: f64, mb: f64, cpu_pct: f64, gpu_pct: f64, processes: Vec<(u32, String, f64)>) {
        let t = round2(self.started.elapsed().as_secs_f64());
        let mut s = self.state.lock().unwrap();
        let idle = !s.window_input;
        let frames = s.window_frames;
        if idle {
            s.idle_secs += secs;
            s.idle_frames += frames;
            s.idle_gpu.push(gpu_pct);
        }
        s.window_frames = 0;
        s.window_input = false;
        s.peak_mb = s.peak_mb.max(mb);
        s.cpu_sum += cpu_pct;
        s.processes = processes;
        s.samples.push_back(Sample { t, mb, cpu_pct, gpu_pct, frames, idle });
        while s.samples.len() > KEEP_SAMPLES {
            s.samples.pop_front();
        }
    }

    pub fn to_json(&self) -> Value {
        let s = self.state.lock().unwrap();
        let last = s.samples.back();
        let n = s.samples.len().max(1) as f64;
        let idle_fpm = (s.idle_secs > 0.0).then(|| round2(s.idle_frames as f64 * 60.0 / s.idle_secs));
        let gpu_idle = (!s.idle_gpu.is_empty()).then(|| round2(s.idle_gpu.iter().sum::<f64>() / s.idle_gpu.len() as f64));
        let mut out = Map::new();
        out.insert("_v".into(), json!(1));
        out.insert("pid".into(), json!(std::process::id()));
        out.insert("measured_s".into(), json!(round2(self.started.elapsed().as_secs_f64())));
        out.insert("first_frame_ms".into(), json!(s.first_frame_ms));
        out.insert("library_ready_ms".into(), json!(s.library_ready_ms));
        out.insert("frames".into(), json!(s.frames.count()));
        out.insert("frame_p50_ms".into(), json!(s.frames.percentile(50.0)));
        out.insert("frame_p95_ms".into(), json!(s.frames.percentile(95.0)));
        out.insert("scroll_frames".into(), json!(s.scroll.count()));
        out.insert("scroll_frame_p50_ms".into(), json!(s.scroll.percentile(50.0)));
        out.insert("scroll_frame_p95_ms".into(), json!(s.scroll.percentile(95.0)));
        out.insert("idle_frames_per_min".into(), json!(idle_fpm));
        out.insert("idle_s".into(), json!(round2(s.idle_secs)));
        out.insert("memory_mb".into(), json!(last.map(|x| x.mb)));
        out.insert("memory_peak_mb".into(), json!(s.peak_mb));
        out.insert("cpu_pct".into(), json!(last.map(|x| x.cpu_pct)));
        out.insert("cpu_avg_pct".into(), json!(last.map(|_| round2(s.cpu_sum / n))));
        out.insert("gpu_pct".into(), json!(last.map(|x| x.gpu_pct)));
        out.insert("gpu_idle_pct".into(), json!(gpu_idle));
        out.insert(
            "processes".into(),
            Value::Array(s.processes.iter().map(|(pid, name, mb)| json!({"pid": pid, "name": name, "mb": mb})).collect()),
        );
        out.insert(
            "samples".into(),
            Value::Array(
                s.samples
                    .iter()
                    .map(|x| json!({"t": x.t, "mb": x.mb, "cpu_pct": x.cpu_pct, "gpu_pct": x.gpu_pct, "frames": x.frames, "idle": x.idle}))
                    .collect(),
            ),
        );
        Value::Object(out)
    }

    pub fn write(&self) -> std::io::Result<()> {
        crate::write_json_atomic(&self.file, &self.to_json(), Some(1))
    }

    /// The sampler: every `period`, memory, CPU and GPU of the tree, then the file.
    fn run(&self, period: Duration) {
        let mut sampler = sys::Sampler::new();
        loop {
            let t0 = Instant::now();
            std::thread::sleep(period);
            let s = sampler.sample(t0.elapsed());
            self.record(t0.elapsed().as_secs_f64(), s.mb, s.cpu_pct, s.gpu_pct, s.processes);
            let _ = self.write();
        }
    }
}

/// One sample of Bakin's process tree.
#[derive(Clone, Debug, Default)]
pub struct TreeSample {
    pub mb: f64,
    pub cpu_pct: f64,
    pub gpu_pct: f64,
    /// (pid, exe, MB)
    pub processes: Vec<(u32, String, f64)>,
}

/// `me` and every process below it, from (pid, parent pid, exe name) of all of them
/// (as `usage.rs` counts Configuración › Consumo).
pub fn descendants(me: u32, all: &[(u32, u32, String)]) -> Vec<(u32, String)> {
    let name = all.iter().find(|p| p.0 == me).map(|p| p.2.clone()).unwrap_or_default();
    let mut ours = vec![(me, name)];
    let mut i = 0;
    while i < ours.len() {
        let parent = ours[i].0;
        for (pid, ppid, name) in all {
            if *ppid == parent && *pid != parent && !ours.iter().any(|(p, _)| p == pid) {
                ours.push((*pid, name.clone()));
            }
        }
        i += 1;
    }
    ours
}

fn mb(bytes: u64) -> f64 {
    (bytes as f64 / 1_048_576.0 * 10.0).round() / 10.0
}

#[cfg(windows)]
mod sys {
    use super::*;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    use windows::Win32::System::Performance::*;
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2};
    use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    fn ft(t: FILETIME) -> u64 {
        ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
    }

    /// (creation, kernel + user) in 100 ns units.
    fn times(h: HANDLE) -> Option<(u64, u64)> {
        let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        // SAFETY: four correctly typed out-parameters for a valid process handle.
        unsafe { GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u).ok()? };
        Some((ft(c), ft(k) + ft(u)))
    }

    pub fn process_age_ms() -> Option<f64> {
        // SAFETY: the pseudo-handle of this process needs no closing.
        let (created, _) = times(unsafe { GetCurrentProcess() })?;
        // SAFETY: no arguments; returns the time by value.
        let now = ft(unsafe { GetSystemTimeAsFileTime() });
        Some(now.saturating_sub(created) as f64 / 10_000.0)
    }

    /// (pid, parent pid, exe name) of every process on the machine.
    pub fn processes() -> Vec<(u32, u32, String)> {
        let mut out = Vec::new();
        // SAFETY: a snapshot handle read with a correctly sized entry, then closed.
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            if Process32FirstW(snap, &mut e).is_ok() {
                loop {
                    let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                    out.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..len])));
                    if Process32NextW(snap, &mut e).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
        out
    }

    /// Private working set (bytes) and CPU time (100 ns) of a process.
    fn usage(pid: u32) -> Option<(u64, u64)> {
        // SAFETY: a query-only handle, a correctly sized counters struct, closed after.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut c = PROCESS_MEMORY_COUNTERS_EX2::default();
            let ok = GetProcessMemoryInfo(
                h,
                &mut c as *mut PROCESS_MEMORY_COUNTERS_EX2 as *mut PROCESS_MEMORY_COUNTERS,
                std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
            );
            let cpu = times(h).map(|t| t.1);
            let _ = CloseHandle(h);
            ok.ok()?;
            Some((c.PrivateWorkingSetSize as u64, cpu.unwrap_or(0)))
        }
    }

    /// `\GPU Engine(*)\Utilization Percentage`, collected at every sample.
    struct Gpu {
        query: PDH_HQUERY,
        counter: PDH_HCOUNTER,
    }

    impl Gpu {
        fn open() -> Option<Gpu> {
            Gpu::open_path("\\GPU Engine(*)\\Utilization Percentage")
        }

        /// Any wildcard counter (`\GPU Process Memory(*)\Dedicated Usage` for the leak suite).
        fn open_path(counter_path: &str) -> Option<Gpu> {
            let mut query = PDH_HQUERY::default();
            let mut counter = PDH_HCOUNTER::default();
            let path: Vec<u16> = format!("{counter_path}\0").encode_utf16().collect();
            // SAFETY: out-parameters for a new query and counter; the path is NUL-terminated.
            unsafe {
                if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                    return None;
                }
                if PdhAddEnglishCounterW(query, PCWSTR(path.as_ptr()), 0, &mut counter) != 0 {
                    PdhCloseQuery(query);
                    return None;
                }
                PdhCollectQueryData(query);
            }
            Some(Gpu { query, counter })
        }

        /// Every instance's utilization since the last collection.
        fn read(&mut self) -> Vec<(String, f64)> {
            let mut out = Vec::new();
            // SAFETY: the array is sized by PDH's first call and read within its count;
            // instance names point into the same buffer.
            unsafe {
                if PdhCollectQueryData(self.query) != 0 {
                    return out;
                }
                let fmt = PDH_FMT(PDH_FMT_DOUBLE.0 | 0x0000_8000); // PDH_FMT_NOCAP100
                let (mut size, mut count) = (0u32, 0u32);
                let r = PdhGetFormattedCounterArrayW(self.counter, fmt, &mut size, &mut count, None);
                if r != PDH_MORE_DATA || size == 0 {
                    return out;
                }
                let item = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
                let mut buf: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = vec![Default::default(); (size as usize).div_ceil(item) + 1];
                if PdhGetFormattedCounterArrayW(self.counter, fmt, &mut size, &mut count, Some(buf.as_mut_ptr())) != 0 {
                    return out;
                }
                for it in buf.iter().take(count as usize) {
                    let st = it.FmtValue.CStatus;
                    if st != PDH_CSTATUS_VALID_DATA && st != PDH_CSTATUS_NEW_DATA {
                        continue;
                    }
                    let name = it.szName.to_string().unwrap_or_default();
                    out.push((name, it.FmtValue.Anonymous.doubleValue));
                }
            }
            out
        }
    }

    impl Drop for Gpu {
        fn drop(&mut self) {
            // SAFETY: closes the query this struct opened (and its counter).
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }

    /// This process's committed memory, handles, GDI and USER objects; the Task Manager's memory
    /// of the whole tree; and the GPU memory (dedicated + shared, MB) the tree holds (QA C1039).
    pub fn counters() -> super::Counters {
        use windows::Win32::System::Threading::{GetGuiResources, GetProcessHandleCount, GR_GDIOBJECTS, GR_USEROBJECTS};
        let ours = descendants(std::process::id(), &processes());
        let tm: u64 = ours.iter().filter(|(_, n)| !n.eq_ignore_ascii_case("conhost.exe")).filter_map(|(p, _)| usage(*p)).map(|u| u.0).sum();
        let mut out = super::Counters { tm_mb: mb(tm), processes: ours.len() as u32, ..Default::default() };
        // SAFETY: this process's pseudo-handle, a correctly sized counters struct, an out u32.
        unsafe {
            let h = GetCurrentProcess();
            let mut c = PROCESS_MEMORY_COUNTERS_EX2 { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
            if GetProcessMemoryInfo(h, &mut c as *mut PROCESS_MEMORY_COUNTERS_EX2 as *mut PROCESS_MEMORY_COUNTERS, c.cb).is_ok() {
                out.commit_mb = mb(c.PrivateUsage as u64);
            }
            let mut n = 0u32;
            if GetProcessHandleCount(h, &mut n).is_ok() {
                out.handles = n;
            }
            out.gdi = GetGuiResources(h, GR_GDIOBJECTS);
            out.user = GetGuiResources(h, GR_USEROBJECTS);
        }
        // GPU memory: gauges, one collection is enough
        let pids: HashSet<u32> = ours.iter().map(|p| p.0).collect();
        let (mut gpu, mut any) = (0.0, false);
        for path in ["\\GPU Process Memory(*)\\Dedicated Usage", "\\GPU Process Memory(*)\\Shared Usage"] {
            if let Some(mut q) = Gpu::open_path(path) {
                for (name, v) in q.read() {
                    if instance_pid(&name).is_some_and(|p| pids.contains(&p)) && v.is_finite() {
                        gpu += v;
                        any = true;
                    }
                }
            }
        }
        out.gpu_mb = any.then(|| mb(gpu as u64));
        out
    }

    pub struct Sampler {
        gpu: Option<Gpu>,
        cpu_before: HashMap<u32, u64>,
        cpus: f64,
    }

    impl Sampler {
        pub fn new() -> Sampler {
            let mut s = Sampler { gpu: Gpu::open(), cpu_before: HashMap::new(), cpus: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64 };
            s.sample(Duration::ZERO); // the CPU and GPU baselines
            s
        }

        pub fn sample(&mut self, wall: Duration) -> TreeSample {
            let me = std::process::id();
            let ours = descendants(me, &processes());
            let mut out = TreeSample::default();
            let mut total = 0u64;
            let mut cpu_delta = 0u64;
            let mut now_cpu = HashMap::new();
            for (pid, name) in &ours {
                if name.eq_ignore_ascii_case("conhost.exe") {
                    continue;
                }
                let Some((ws, cpu)) = usage(*pid) else { continue };
                total += ws;
                cpu_delta += cpu.saturating_sub(*self.cpu_before.get(pid).unwrap_or(&cpu));
                now_cpu.insert(*pid, cpu);
                out.processes.push((*pid, name.clone(), mb(ws)));
            }
            self.cpu_before = now_cpu;
            out.mb = mb(total);
            let wall_100ns = wall.as_nanos() as f64 / 100.0;
            out.cpu_pct = if wall_100ns > 0.0 { round2(cpu_delta as f64 / wall_100ns / self.cpus * 100.0) } else { 0.0 };
            let pids: HashSet<u32> = ours.iter().map(|p| p.0).collect();
            out.gpu_pct = self.gpu.as_mut().map(|g| gpu_pct(&g.read(), &pids)).unwrap_or(0.0);
            out
        }
    }
}

#[cfg(not(windows))]
mod sys {
    use super::*;

    pub fn process_age_ms() -> Option<f64> {
        None
    }

    pub fn counters() -> super::Counters {
        super::Counters::default()
    }

    pub struct Sampler;

    impl Sampler {
        pub fn new() -> Sampler {
            Sampler
        }

        pub fn sample(&mut self, _wall: Duration) -> TreeSample {
            TreeSample::default()
        }
    }
}

/// What the leak suite watches (QA C1039), read at once (no waiting, unlike [`sample_once`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Counters {
    /// This process's committed memory (PrivateUsage), MB.
    pub commit_mb: f64,
    /// The Task Manager's memory: private working set of this process and everything below it, MB.
    pub tm_mb: f64,
    /// GPU memory (dedicated + shared) of the tree, MB; None when Windows has no such counter.
    pub gpu_mb: Option<f64>,
    pub handles: u32,
    pub gdi: u32,
    pub user: u32,
    /// Processes in the tree.
    pub processes: u32,
}

impl Counters {
    pub fn to_json(&self) -> Value {
        json!({ "commit_mb": self.commit_mb, "tm_mb": self.tm_mb, "gpu_mb": self.gpu_mb, "handles": self.handles, "gdi": self.gdi, "user": self.user, "processes": self.processes })
    }
}

/// [`Counters`] now.
pub fn counters() -> Counters {
    sys::counters()
}

/// One sample of this process's tree right now (`wall` = time since the previous one).
pub fn sample_once() -> TreeSample {
    let mut s = sys::Sampler::new();
    std::thread::sleep(Duration::from_millis(200));
    s.sample(Duration::from_millis(200))
}

/// The budget keys `measure.json` answers, with their values (for the smoke and tests).
pub fn budget_values(measure: &Value) -> BTreeMap<&'static str, Option<f64>> {
    ["first_frame_ms", "idle_frames_per_min", "scroll_frame_p95_ms", "gpu_idle_pct"]
        .into_iter()
        .map(|k| (k, measure.get(k).and_then(Value::as_f64)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_of_frame_times() {
        let mut h = Histogram::default();
        assert_eq!(h.percentile(95.0), None);
        for i in 1..=100 {
            h.add(Duration::from_micros(i * 100)); // 0.1 … 10 ms
        }
        assert_eq!(h.count(), 100);
        assert_eq!(h.percentile(50.0), Some(5.1));
        assert_eq!(h.percentile(95.0), Some(9.6));
        h.add(Duration::from_secs(3)); // off the scale: the last bucket
        assert_eq!(h.percentile(100.0), Some(200.1));
    }

    #[test]
    fn gpu_of_our_processes_only_busiest_engine_type() {
        let inst = |s: &str, v: f64| (s.to_string(), v);
        let all = vec![
            inst("pid_10_luid_0x00000000_0x0000D1A5_phys_0_eng_0_engtype_3D", 0.4),
            inst("pid_10_luid_0x00000000_0x0000D1A5_phys_0_eng_1_engtype_3D", 0.3),
            inst("pid_11_luid_0x00000000_0x0000D1A5_phys_0_eng_5_engtype_VideoDecode", 0.5),
            inst("pid_99_luid_0x00000000_0x0000D1A5_phys_0_eng_0_engtype_3D", 80.0), // a game
            inst("garbage", 50.0),
        ];
        let ours: HashSet<u32> = [10, 11].into();
        assert_eq!(gpu_pct(&all, &ours), 0.7);
        assert_eq!(gpu_pct(&all, &HashSet::new()), 0.0);
        assert_eq!(instance_pid("pid_1234_luid_x"), Some(1234));
        assert_eq!(instance_pid("luid_x"), None);
    }

    #[test]
    fn the_tree_is_this_process_and_everything_below_it() {
        let p = |a: u32, b: u32, n: &str| (a, b, n.to_string());
        let all = vec![p(1, 0, "explorer.exe"), p(10, 1, "bakin.exe"), p(11, 10, "bakin-catalog.exe"), p(12, 11, "yt-dlp.exe"), p(20, 1, "game.exe")];
        let ours: Vec<u32> = descendants(10, &all).iter().map(|x| x.0).collect();
        assert_eq!(ours, vec![10, 11, 12]);
        assert_eq!(descendants(10, &all)[0].1, "bakin.exe");
    }

    #[test]
    fn idle_windows_give_frames_per_minute_and_gpu() {
        let t = tempfile::tempdir().unwrap();
        let m = Measure::new(t.path().join(FILE));
        m.first_frame();
        m.first_frame(); // only the first counts
        let ff = m.to_json()["first_frame_ms"].as_f64().unwrap();
        assert!(ff >= 0.0);
        // a busy window: input and 300 frames (scrolling)
        m.input();
        for _ in 0..300 {
            m.frame(Duration::from_micros(900), true);
        }
        m.record(10.0, 80.0, 3.0, 12.0, vec![(1, "bakin.exe".into(), 80.0)]);
        // two idle windows: 1 frame in 20 s, GPU 0.2 and 0.4
        m.frame(Duration::from_micros(500), false);
        m.record(10.0, 70.0, 0.1, 0.2, vec![]);
        m.record(10.0, 70.0, 0.1, 0.4, vec![]);
        m.library_ready();
        let j = m.to_json();
        assert_eq!(j["first_frame_ms"].as_f64(), Some(ff));
        assert_eq!(j["idle_frames_per_min"], json!(3.0));
        assert_eq!(j["gpu_idle_pct"], json!(0.3));
        assert_eq!(j["scroll_frames"], json!(300));
        assert_eq!(j["scroll_frame_p95_ms"], json!(1.0));
        assert_eq!(j["frame_p50_ms"], json!(0.6));
        assert_eq!(j["memory_peak_mb"], json!(80.0));
        assert_eq!(j["memory_mb"], json!(70.0));
        assert_eq!(j["samples"].as_array().unwrap().len(), 3);
        assert!(j["library_ready_ms"].as_f64().unwrap() >= ff);
        let b = budget_values(&j);
        assert_eq!(b["idle_frames_per_min"], Some(3.0));
        // the file
        m.write().unwrap();
        let back: Value = serde_json::from_slice(&std::fs::read(t.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(back["_v"], 1);
        assert_eq!(back["gpu_idle_pct"], json!(0.3));
    }

    #[test]
    fn without_the_variable_nothing_is_measured() {
        // the free functions are no-ops until start(); start_from_env needs both variables
        frame(Duration::from_millis(1));
        input();
        first_frame();
        if std::env::var_os("BAKIN_MEASURE").is_none() {
            assert!(!enabled());
            assert!(start_from_env().is_none());
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_real_sample_of_this_process() {
        assert!(sys::process_age_ms().unwrap() > 0.0);
        let s = sample_once();
        assert!(s.mb > 0.0, "{s:?}");
        assert!(s.processes.iter().any(|p| p.0 == std::process::id()));
        assert!(s.cpu_pct >= 0.0 && s.gpu_pct >= 0.0);
    }

    /// QA C1039: the leak suite's counters are real numbers for this process, and a handle opened
    /// shows up (then goes when it's closed).
    #[cfg(windows)]
    #[test]
    fn the_leak_counters_see_this_process() {
        let a = counters();
        assert!(a.commit_mb > 0.0 && a.tm_mb > 0.0 && a.handles > 0 && a.processes >= 1, "{a:?}");
        let files: Vec<std::fs::File> = (0..64).map(|_| tempfile::tempfile().unwrap()).collect();
        let b = counters();
        assert!(b.handles >= a.handles + 50, "{a:?} → {b:?}");
        drop(files);
        let c = counters();
        assert!(c.handles + 50 <= b.handles, "{b:?} → {c:?}");
        let j = c.to_json();
        for k in ["commit_mb", "tm_mb", "gpu_mb", "handles", "gdi", "user"] {
            assert!(j.get(k).is_some(), "{k} missing in {j}");
        }
    }
}
