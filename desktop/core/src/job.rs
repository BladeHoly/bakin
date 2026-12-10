//! The tools' processes (yt-dlp, ffmpeg, ffprobe) in a Windows Job object (PLAN-1.0 D1, Q4;
//! OPT F3): every tool starts suspended, joins a kill-on-close job of its own, and only then runs,
//! so whatever it starts in turn (yt-dlp.exe is two processes; yt-dlp starts ffmpeg) is in the job
//! from its first instruction. Cancelling ends the whole tree at once (`TerminateJobObject`, not
//! `taskkill /T`), and if Bakin ends, however it ends, Windows closes the job and the tree dies with
//! it. In game mode every job runs below normal priority ([`set_game_mode`]); the player never does
//! (OPT X5: it isn't a tool).
//!
//! [`Cancel`] is the «stop» flag a job waits on (Python's `threading.Event`).

use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::Duration;

#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, HANDLE};
#[cfg(windows)]
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation, QueryInformationJobObject,
    SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_PRIORITY_CLASS,
};

/// `CREATE_NO_WINDOW`: tools never flash a console.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_SUSPENDED: u32 = 0x0000_0004;
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
const NORMAL_PRIORITY_CLASS: u32 = 0x0000_0020;

/// Whether `bytes` start a Windows program (PE): «MZ», and «PE\0\0» where the DOS header says.
pub fn is_pe(bytes: &[u8]) -> bool {
    if bytes.len() < 0x40 || &bytes[..2] != b"MZ" {
        return false;
    }
    let at = u32::from_le_bytes([bytes[0x3c], bytes[0x3d], bytes[0x3e], bytes[0x3f]]) as usize;
    bytes.get(at..at + 4) == Some(b"PE\0\0".as_slice())
}

/// Before any tool starts: an `.exe` that isn't a Windows program (a half download, a corrupt
/// copy, a test's stand-in bytes) is refused here instead of run. Windows would answer it with a
/// modal «Unsupported 16-Bit Application» box on the user's screen (2026-12-07: a cargo test ran
/// a fake `yt-dlp.exe` and the box popped up over the user's work). In a test build, error boxes
/// are off for this process and what it starts, whatever slips through.
///
/// In a test build a refusal is also a panic: a test that writes bytes into an `.exe` and runs it
/// fails, by name, instead of passing quietly (use a real stand-in: `bakin-fake-ytdlp`).
pub fn guard(cmd: &Command) -> std::io::Result<()> {
    quiet_errors_in_tests();
    let r = check(cmd);
    if let Err(e) = &r {
        if crate::paths::in_test_build() {
            panic!("a test tried to run an .exe that isn't a Windows program ({e}): use a real stand-in such as bakin-fake-ytdlp");
        }
    }
    r
}

/// [`guard`]'s check alone: Err when `cmd`'s program is an `.exe` that isn't a Windows program.
pub fn check(cmd: &Command) -> std::io::Result<()> {
    let exe = std::path::Path::new(cmd.get_program());
    if exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && exe.is_file() {
        let mut head = vec![0u8; 4096];
        let n = std::fs::File::open(exe).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).unwrap_or(0);
        head.truncate(n);
        // the PE header can sit past 4 KB in theory; then read it all (never for a real tool)
        let ok = is_pe(&head) || (n == head.capacity() && std::fs::read(exe).is_ok_and(|b| is_pe(&b)));
        if !ok {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{} no es un programa de Windows", exe.display())));
        }
    }
    Ok(())
}

/// `SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX)` once,
/// only in a test build (`cargo test`): Windows never shows a modal error from a test run.
fn quiet_errors_in_tests() {
    #[cfg(windows)]
    if crate::paths::in_test_build() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            #[link(name = "kernel32")]
            extern "system" {
                fn SetErrorMode(mode: u32) -> u32;
            }
            // SAFETY: a plain flag setter for this process (inherited by its children).
            unsafe {
                SetErrorMode(0x0001 | 0x0002 | 0x8000);
            }
        });
    }
}

/// Game mode right now (new jobs start low).
static LOW: AtomicBool = AtomicBool::new(false);
/// The jobs alive, to lower or raise them all when game mode comes or goes.
static LIVE: Mutex<Vec<Weak<Inner>>> = Mutex::new(Vec::new());

struct Inner {
    #[cfg(windows)]
    handle: HANDLE,
}

// SAFETY: a job handle is a kernel handle, usable from any thread; it's closed once, in Drop.
unsafe impl Send for Inner {}
unsafe impl Sync for Inner {}

#[cfg(windows)]
impl Drop for Inner {
    fn drop(&mut self) {
        // SAFETY: our own handle, closed once. Closing the last handle ends what's inside.
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

/// One tool's process tree. Dropping it (or Bakin ending) ends the tree.
#[derive(Clone)]
pub struct Job {
    inner: Arc<Inner>,
}

impl Job {
    /// A kill-on-close job, below normal if a game is in front. None if Windows refused.
    #[cfg(windows)]
    pub fn new() -> Option<Job> {
        // SAFETY: plain Win32 calls; the handle is owned by `Inner` from here on.
        let handle = unsafe { CreateJobObjectW(None, windows::core::PCWSTR::null()).ok()? };
        let job = Job { inner: Arc::new(Inner { handle }) };
        if !job.limits(LOW.load(Ordering::SeqCst)) {
            return None;
        }
        let mut live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
        live.retain(|w| w.strong_count() > 0);
        live.push(Arc::downgrade(&job.inner));
        Some(job)
    }

    #[cfg(not(windows))]
    pub fn new() -> Option<Job> {
        None
    }

    #[cfg(windows)]
    fn limits(&self, low: bool) -> bool {
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        // the priority limit is set both ways: lifting it alone would leave them below normal
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PRIORITY_CLASS;
        info.BasicLimitInformation.PriorityClass = if low { BELOW_NORMAL_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS };
        // SAFETY: the struct outlives the call that reads it.
        unsafe {
            SetInformationJobObject(
                self.inner.handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const core::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .is_ok()
        }
    }

    /// Starts `cmd` (no window) suspended, puts it in this job, then lets it run.
    pub fn spawn(&self, cmd: &mut Command) -> std::io::Result<Child> {
        self.spawn_with(cmd, false)
    }

    /// [`Job::spawn`], below normal priority even outside game mode when `low` (the loudness
    /// scan: measuring never competes with playback).
    pub fn spawn_with(&self, cmd: &mut Command, low: bool) -> std::io::Result<Child> {
        guard(cmd)?;
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use std::os::windows::process::CommandExt;
            let low = low || LOW.load(Ordering::SeqCst);
            if low {
                self.limits(true);
            }
            let class = if low { BELOW_NORMAL_PRIORITY_CLASS } else { 0 };
            cmd.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED | class);
            let mut child = cmd.spawn()?;
            // SAFETY: the child's handle is valid while `child` lives.
            let joined = unsafe { AssignProcessToJobObject(self.inner.handle, HANDLE(child.as_raw_handle())).is_ok() };
            if !joined || !resume(child.id()) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(std::io::Error::other("could not start the tool"));
            }
            Ok(child)
        }
        #[cfg(not(windows))]
        {
            let _ = low;
            cmd.spawn()
        }
    }

    /// Ends every process in the job (the ✕, a timeout).
    pub fn terminate(&self) {
        #[cfg(windows)]
        // SAFETY: our own handle.
        unsafe {
            let _ = TerminateJobObject(self.inner.handle, 1);
        }
    }

    /// The processes in the job right now (`usage` shows them as Bakin's children).
    pub fn pids(&self) -> Vec<u32> {
        #[cfg(windows)]
        {
            // JOBOBJECT_BASIC_PROCESS_ID_LIST: two u32 counts, then the ids (ULONG_PTR each)
            let mut buf = vec![0usize; 2 + 256];
            let mut got = 0u32;
            // SAFETY: the buffer is as big as we say; Windows writes no more than that.
            let ok = unsafe {
                QueryInformationJobObject(
                    Some(self.inner.handle),
                    JobObjectBasicProcessIdList,
                    buf.as_mut_ptr() as *mut core::ffi::c_void,
                    (buf.len() * std::mem::size_of::<usize>()) as u32,
                    Some(&mut got),
                )
                .is_ok()
            };
            if !ok {
                return Vec::new();
            }
            let head = buf[0];
            // first usize holds NumberOfAssignedProcesses (low u32) and NumberOfProcessIdsInList (high u32)
            let n = ((head >> 32) as u32 as usize).min(256);
            buf[1..1 + n].iter().map(|&p| p as u32).collect()
        }
        #[cfg(not(windows))]
        Vec::new()
    }
}

/// Resume a process started with `CREATE_SUSPENDED` (std keeps no thread handle): its threads, by
/// a snapshot of the system's threads.
#[cfg(windows)]
fn resume(pid: u32) -> bool {
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32};
    use windows::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};
    // SAFETY: plain Win32 calls with structs that outlive them; handles closed here.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else { return false };
        let mut e = THREADENTRY32 { dwSize: std::mem::size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut resumed = 0;
        let mut more = Thread32First(snap, &mut e).is_ok();
        while more {
            if e.th32OwnerProcessID == pid {
                if let Ok(t) = OpenThread(THREAD_SUSPEND_RESUME, false, e.th32ThreadID) {
                    if ResumeThread(t) != u32::MAX {
                        resumed += 1;
                    }
                    let _ = CloseHandle(t);
                }
            }
            more = Thread32Next(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        resumed > 0
    }
}

/// Game mode came or went: every live job's processes below normal, or back to normal.
pub fn set_game_mode(on: bool) {
    LOW.store(on, Ordering::SeqCst);
    let live: Vec<Arc<Inner>> = LIVE.lock().unwrap_or_else(|e| e.into_inner()).iter().filter_map(Weak::upgrade).collect();
    for inner in live {
        let _ = Job { inner }.limits(on);
    }
}

/// Whether tools start below normal now.
pub fn game_mode() -> bool {
    LOW.load(Ordering::SeqCst)
}

/// A «stop» flag a job checks and waits on (Python's `threading.Event`).
#[derive(Clone, Default)]
pub struct Cancel {
    inner: Arc<(Mutex<bool>, Condvar)>,
}

impl Cancel {
    pub fn new() -> Cancel {
        Cancel::default()
    }
    pub fn set(&self) {
        let (m, c) = &*self.inner;
        *m.lock().unwrap_or_else(|e| e.into_inner()) = true;
        c.notify_all();
    }
    pub fn is_set(&self) -> bool {
        *self.inner.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Waits up to `d`; true if it was set meanwhile (or already).
    pub fn wait(&self, d: Duration) -> bool {
        let (m, c) = &*self.inner;
        let g = m.lock().unwrap_or_else(|e| e.into_inner());
        let (g, _) = c.wait_timeout_while(g, d, |set| !*set).unwrap_or_else(|e| e.into_inner());
        *g
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::process::Stdio;
    use std::time::Instant;

    fn gone_within(child: &mut Child, wait: Duration) -> bool {
        let until = Instant::now() + wait;
        while Instant::now() < until {
            if let Ok(Some(_)) = child.try_wait() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    #[test]
    fn a_tool_and_what_it_starts_die_together() {
        // cmd starts ping: two processes, like yt-dlp.exe; both in the job from the start
        let job = Job::new().expect("job");
        let mut child = job
            .spawn(Command::new("cmd").args(["/c", "ping -n 30 127.0.0.1 >nul"]).stdout(Stdio::null()).stderr(Stdio::null()))
            .expect("spawn");
        let until = Instant::now() + Duration::from_secs(5);
        while job.pids().len() < 2 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        let pids = job.pids();
        assert!(pids.len() >= 2 && pids.contains(&child.id()), "{pids:?}");
        job.terminate();
        assert!(gone_within(&mut child, Duration::from_secs(5)));
        let until = Instant::now() + Duration::from_secs(5);
        while !job.pids().is_empty() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(job.pids().is_empty(), "the child's child survived");
    }

    #[test]
    fn dropping_the_job_ends_the_tree() {
        let job = Job::new().expect("job");
        let mut child = job.spawn(Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(Stdio::null())).expect("spawn");
        drop(job); // what Bakin's process ending does
        assert!(gone_within(&mut child, Duration::from_secs(5)));
    }

    #[test]
    fn cancel_wakes_a_wait() {
        let c = Cancel::new();
        assert!(!c.wait(Duration::from_millis(10)));
        let c2 = c.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            c2.set();
        });
        let t0 = Instant::now();
        assert!(c.wait(Duration::from_secs(10)));
        assert!(t0.elapsed() < Duration::from_secs(5));
        t.join().unwrap();
        assert!(c.is_set());
    }
}
