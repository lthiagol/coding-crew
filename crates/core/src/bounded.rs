//! Running a tool hugo does not own: the harness the catalogue reads and herdr.
//!
//! A tool is watched, not waited on. One that answers is read; one still
//! running at the bound is killed and reported, so the window never waits on
//! it. A tool runs in its own process group, so what it started dies with it.

use std::ffi::OsStr;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// How often a run looks at the tool it started.
const POLL: Duration = Duration::from_millis(10);

/// How long the output of a tool that exited is still read. A child it left
/// holding its pipes does not hold the read longer: the group is killed and
/// the tool's exit stands.
const DRAIN_GRACE: Duration = Duration::from_millis(500);

/// How long a drain is waited on once the group is killed and its pipes close.
const CLOSE_GRACE: Duration = Duration::from_millis(200);

/// What a tool printed, and how it ended.
pub struct Answer {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Run `tool` with `args`, and read its answer by `bound`.
///
/// A tool that exits by the bound answers with its status. Its output is read
/// for a short grace past the exit: a child it left holding the pipes is killed
/// with the group, and the output read so far is kept. A tool still running at
/// the bound is killed with its group, and the run answers with a timeout
/// error.
pub fn run<I, S>(tool: &str, args: I, bound: Duration) -> io::Result<Answer>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    run_in(None, tool, args, bound)
}

/// [`run_in`], for a caller a signal may end: while the tool runs, SIGINT,
/// SIGTERM and SIGHUP kill its group, and the caller exits `128 + signo`.
/// Once the run ends, those signals take their default action again.
pub fn run_guarded_in<I, S>(
    dir: Option<&Path>,
    tool: &str,
    args: I,
    bound: Duration,
) -> io::Result<Answer>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let guard = Guard::install()?;
    let answer = start(dir, tool, args, bound, Some(&guard));
    drop(guard);
    answer
}

/// [`run`], started in `dir` when one is given: a command whose meaning is
/// the project it runs in.
pub fn run_in<I, S>(dir: Option<&Path>, tool: &str, args: I, bound: Duration) -> io::Result<Answer>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    start(dir, tool, args, bound, None)
}

fn start<I, S>(
    dir: Option<&Path>,
    tool: &str,
    args: I,
    bound: Duration,
    guard: Option<&Guard>,
) -> io::Result<Answer>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    // A bound no deadline holds is refused before the tool starts: nothing to
    // kill, and the wait's deadline cannot overflow (A-F8).
    let deadline = Instant::now()
        .checked_add(bound)
        .ok_or_else(|| past_any_deadline(bound))?;
    let mut command = Command::new(tool);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = dir {
        command.current_dir(dir);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn()?;
    let group = child.id();
    // Both pipes are drained beside the wait: a tool that prints more than a
    // pipe holds would block before it exits, and the bound would then kill a
    // run that was only slow to be drained.
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let status = loop {
        act_on_signal(guard, group);
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                kill_group(group);
                let _ = child.wait();
                return Err(timed_out(bound));
            }
            Ok(None) => thread::sleep(POLL),
            Err(error) => {
                kill_group(group);
                let _ = child.wait();
                return Err(error);
            }
        }
    };
    // A signal that landed as the leader exited is acted on before the output
    // is read or handed back: nothing may be recorded after it (A-F14).
    act_on_signal(guard, group);
    let until = Instant::now() + DRAIN_GRACE;
    let closed = finished(&stdout, until) & finished(&stderr, until);
    if !closed {
        // Something the tool started still holds a pipe: it goes with the
        // group, and its closed pipe ends the drain. One outside the group
        // keeps the pipe open; what was read by then is the output.
        kill_group(group);
        let until = Instant::now() + CLOSE_GRACE;
        finished(&stdout, until);
        finished(&stderr, until);
    }
    // The drain window is one a signal may land in too.
    act_on_signal(guard, group);
    Ok(Answer {
        status,
        stdout: stdout.taken(),
        stderr: stderr.taken(),
    })
}

/// Act on a signal the guard caught, when one is guarded and one has landed.
fn act_on_signal(guard: Option<&Guard>, group: u32) {
    if let Some(guard) = guard {
        guard.check(group);
    }
}

/// Kill the process group the tool leads, and everything in it.
///
/// The signal goes to the group itself, not to a pid (A-F14): a pid the
/// leader left may be reused, while the group id still names the group for as
/// long as it has a member. `killpg` takes the id directly; a `kill` on
/// `PATH` is not an interface this crate can rely on.
#[cfg(unix)]
fn kill_group(group: u32) {
    // SAFETY: `killpg` reads a process group id and a signal number, both
    // plain integers; the group is the one the tool was started in.
    unsafe {
        libc::killpg(group as libc::pid_t, libc::SIGKILL);
    }
}

#[cfg(not(unix))]
fn kill_group(_group: u32) {}

fn timed_out(bound: Duration) -> io::Error {
    io::Error::new(
        io::ErrorKind::TimedOut,
        format!("timed out after {bound:?}"),
    )
}

/// A bound past what a deadline holds: the run is refused, not started.
fn past_any_deadline(bound: Duration) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("a bound of {bound:?} is past any deadline"),
    )
}

/// A pipe read on its own thread, so the wait on the tool is not the wait on
/// its output. The bytes gather as they are read, so a run that gives up on
/// the pipe still keeps what it said.
struct Drain {
    bytes: Arc<Mutex<Vec<u8>>>,
    done: Receiver<()>,
}

impl Drain {
    /// The bytes read so far.
    fn taken(&self) -> Vec<u8> {
        self.bytes
            .lock()
            .map(|bytes| bytes.clone())
            .unwrap_or_default()
    }
}

fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> Drain {
    let bytes = Arc::new(Mutex::new(Vec::new()));
    let (sender, done) = mpsc::channel();
    let gathered = Arc::clone(&bytes);
    thread::spawn(move || {
        if let Some(mut pipe) = pipe {
            let mut chunk = [0u8; 8192];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(read) => match gathered.lock() {
                        Ok(mut bytes) => bytes.extend_from_slice(&chunk[..read]),
                        Err(_) => break,
                    },
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        }
        let _ = sender.send(());
    });
    Drain { bytes, done }
}

/// Whether a drain reached the end of its pipe by `until`. A drain still
/// reading is abandoned, not joined: its thread ends with the pipe. One whose
/// thread failed counts as finished.
fn finished(drain: &Drain, until: Instant) -> bool {
    !matches!(
        drain
            .done
            .recv_timeout(until.saturating_duration_since(Instant::now())),
        Err(RecvTimeoutError::Timeout)
    )
}

/// The signal handlers of a guarded run: each records its signal, and the
/// run's poll acts on it.
struct Guard {
    #[cfg(unix)]
    caught: Arc<std::sync::atomic::AtomicUsize>,
    #[cfg(unix)]
    ids: Vec<signal_hook::SigId>,
}

#[cfg(unix)]
impl Guard {
    fn install() -> io::Result<Guard> {
        use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
        defaults::hold()?;
        let caught = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut guard = Guard {
            caught,
            ids: Vec::new(),
        };
        for signal in [SIGINT, SIGTERM, SIGHUP] {
            let id = signal_hook::flag::register_usize(
                signal,
                Arc::clone(&guard.caught),
                signal as usize,
            )?;
            guard.ids.push(id);
        }
        Ok(guard)
    }

    /// On a caught signal, kill the group and exit as the signal would have.
    fn check(&self, group: u32) {
        let signal = self.caught.load(std::sync::atomic::Ordering::SeqCst);
        if signal != 0 {
            kill_group(group);
            std::process::exit(128 + signal as i32);
        }
    }
}

#[cfg(unix)]
impl Drop for Guard {
    fn drop(&mut self) {
        for id in self.ids.drain(..) {
            signal_hook::low_level::unregister(id);
        }
        defaults::release();
    }
}

/// The default actions of the guarded signals. Unregistering a handler does
/// not restore the default, so each signal keeps one handler that runs the
/// default while no guard is live.
#[cfg(unix)]
mod defaults {
    use std::io;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, OnceLock};

    /// Live guards, and the flag that runs the defaults when there are none.
    struct State {
        live: usize,
        enabled: Arc<AtomicBool>,
    }

    static STATE: OnceLock<Mutex<State>> = OnceLock::new();

    pub(super) fn hold() -> io::Result<()> {
        let state = STATE.get_or_init(|| {
            Mutex::new(State {
                live: 0,
                enabled: Arc::new(AtomicBool::new(false)),
            })
        });
        let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
        if state.live == 0 {
            state.enabled.store(false, Ordering::SeqCst);
        }
        static REGISTERED: OnceLock<()> = OnceLock::new();
        if REGISTERED.get().is_none() {
            use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
            for signal in [SIGINT, SIGTERM, SIGHUP] {
                signal_hook::flag::register_conditional_default(
                    signal,
                    Arc::clone(&state.enabled),
                )?;
            }
            let _ = REGISTERED.set(());
        }
        state.live += 1;
        Ok(())
    }

    pub(super) fn release() {
        let Some(state) = STATE.get() else { return };
        let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
        state.live = state.live.saturating_sub(1);
        if state.live == 0 {
            state.enabled.store(true, Ordering::SeqCst);
        }
    }
}

#[cfg(not(unix))]
impl Guard {
    fn install() -> io::Result<Guard> {
        Ok(Guard {})
    }

    fn check(&self, _group: u32) {}
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_bound_past_any_deadline_is_refused_not_panicked_on() {
        let error = match run("true", [] as [&str; 0], Duration::from_secs(u64::MAX)) {
            Ok(_) => panic!("a bound no deadline holds must be refused"),
            Err(error) => error,
        };
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn a_run_that_never_answers_is_killed_at_the_bound() {
        let started = Instant::now();
        let error = match run("sleep", ["30"], Duration::from_millis(100)) {
            Ok(_) => panic!("a run that never answers must time out"),
            Err(error) => error,
        };
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(10), "{error}");
    }

    #[test]
    fn output_that_lands_within_the_grace_is_still_read() {
        let answer = run(
            "sh",
            ["-c", "(sleep 0.2; echo late) & echo early"],
            Duration::from_secs(10),
        )
        .expect("an answer");
        assert_eq!(answer.stdout, b"early\nlate\n");
    }

    #[test]
    fn output_read_before_a_holder_outside_the_group_is_kept() {
        if Command::new("sh")
            .args(["-c", "command -v setsid"])
            .stdout(Stdio::null())
            .status()
            .map_or(true, |status| !status.success())
        {
            return;
        }
        let marker = format!("sleep 79.{}", std::process::id());
        let script = format!("(setsid {marker} &) ; echo passed");
        let answer =
            run("sh", ["-c", script.as_str()], Duration::from_secs(10)).expect("an answer");
        let _ = Command::new("pkill").args(["-f", &marker]).status();
        assert_eq!(answer.status.code(), Some(0));
        assert_eq!(answer.stdout, b"passed\n");
    }

    #[test]
    fn a_tool_that_exits_keeps_its_status_though_a_child_holds_its_pipes() {
        let started = Instant::now();
        let answer = run(
            "sh",
            ["-c", "(sleep 20 &) ; echo hi; exit 4"],
            Duration::from_secs(10),
        )
        .expect("an answer, not a timeout");
        assert_eq!(answer.status.code(), Some(4));
        assert_eq!(answer.stdout, b"hi\n");
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    /// Whether a process whose command line holds `marker` still runs.
    fn running(marker: &str) -> bool {
        Command::new("pgrep")
            .args(["-f", marker])
            .stdout(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    #[test]
    fn a_timeout_kills_what_the_tool_started() {
        let marker = format!("sleep 77.{}", std::process::id());
        let script = format!("{marker}; echo done");
        let error = match run("sh", ["-c", script.as_str()], Duration::from_millis(200)) {
            Ok(_) => panic!("the run must time out"),
            Err(error) => error,
        };
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        thread::sleep(Duration::from_millis(200));
        assert!(!running(&marker), "the child outlived the timeout");
    }

    #[test]
    fn a_child_left_holding_the_pipes_is_killed() {
        let marker = format!("sleep 78.{}", std::process::id());
        let script = format!("({marker} &) ; echo hi");
        run("sh", ["-c", script.as_str()], Duration::from_secs(10)).expect("an answer");
        thread::sleep(Duration::from_millis(200));
        assert!(!running(&marker), "the child outlived the run");
    }

    #[test]
    fn a_run_that_answers_is_read_with_its_status() {
        let answer = run(
            "sh",
            ["-c", "echo ok; echo oops >&2; exit 3"],
            Duration::from_secs(10),
        )
        .expect("an answer");
        assert_eq!(answer.stdout, b"ok\n");
        assert_eq!(answer.stderr, b"oops\n");
        assert_eq!(answer.status.code(), Some(3));
    }

    #[test]
    fn a_run_starts_in_the_directory_it_names() {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let dir = scratch.path();

        let answer =
            run_in(Some(dir), "sh", ["-c", "pwd"], Duration::from_secs(10)).expect("an answer");
        let printed = String::from_utf8_lossy(&answer.stdout);
        assert_eq!(
            std::fs::canonicalize(printed.trim()).expect("the printed folder"),
            std::fs::canonicalize(dir).expect("the scratch folder")
        );
    }

    /// A process that ran a guarded run is still ended by SIGTERM: the child
    /// half runs in a re-executed test binary, so the signal ends it alone.
    #[test]
    fn sigterm_ends_the_caller_after_a_guarded_run() {
        use std::os::unix::process::ExitStatusExt;
        const CHILD: &str = "BOUNDED_SIGTERM_CHILD";
        if std::env::var_os(CHILD).is_some() {
            run_guarded_in(None, "true", [] as [&str; 0], Duration::from_secs(10))
                .expect("an answer");
            Command::new("kill")
                .args(["-TERM", &std::process::id().to_string()])
                .status()
                .expect("kill");
            thread::sleep(Duration::from_secs(5));
            std::process::exit(0);
        }
        let status = Command::new(std::env::current_exe().expect("the test binary"))
            .args([
                "--exact",
                "bounded::tests::sigterm_ends_the_caller_after_a_guarded_run",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("the child test");
        assert_eq!(
            status.signal(),
            Some(signal_hook::consts::SIGTERM),
            "{status:?}"
        );
    }
}
