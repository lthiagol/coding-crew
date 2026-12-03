//! The Batches tab's acts: each one `talita` call, made for the human
//! (ADR 0024, amending ADR 0007). raul writes no file itself; talita checks
//! every rule, and the window reads the folder again once the call is back.
//!
//! A call runs on its own thread under the bounded runner, so the window
//! keeps drawing; a second act waits until the first is back.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use coding_crew_core::bounded;
use serde_json::Value;

/// The command the acts run, found on PATH.
pub const TALITA: &str = "talita";

/// How long a call may take before it is killed and reported.
const BOUND: Duration = Duration::from_secs(10);

/// The note of a tab whose acts are off.
pub const MISSING: &str = "talita is not on PATH: the acts need it";

/// What a call said, drawn above the footer until the next act.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// The call did what it says.
    Done(String),
    /// talita's refusal: its message, and its remedy when it names one.
    Refused {
        message: String,
        remedy: Option<String>,
    },
}

/// One act, as talita is called for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    /// The noun, the verb, the ids and the flags.
    pub args: Vec<String>,
    /// What a success says; `None` for a create, which names the new id.
    pub done: Option<String>,
}

/// What a line typed above the footer is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// `batch create --title`.
    Create,
    /// `batch retitle <BAT> --title`.
    Retitle(String),
    /// `batch add <BAT> --task …`, after a member when one is named.
    Add {
        batch: String,
        after: Option<String>,
    },
}

impl Ask {
    /// The words before the typed text.
    pub fn prompt(&self) -> String {
        match self {
            Ask::Create => "new batch title: ".to_string(),
            Ask::Retitle(batch) => format!("{batch} title: "),
            Ask::Add { batch, after } => match after {
                Some(after) => format!("add to {batch} after {after} (ids): "),
                None => format!("add to {batch} (ids): "),
            },
        }
    }

    /// The call the typed text makes.
    pub fn call(&self, text: &str) -> Call {
        let words = |words: &[&str]| words.iter().map(|word| (*word).to_string()).collect();
        match self {
            Ask::Create => Call {
                args: words(&["batch", "create", "--title", text]),
                done: None,
            },
            Ask::Retitle(batch) => Call {
                args: words(&["batch", "retitle", batch, "--title", text]),
                done: Some(format!("retitled {batch}")),
            },
            Ask::Add { batch, after } => {
                let ids: Vec<&str> = text.split_whitespace().collect();
                let mut args: Vec<String> = words(&["batch", "add", batch]);
                for id in &ids {
                    args.push("--task".to_string());
                    args.push((*id).to_string());
                }
                if let Some(after) = after {
                    args.push("--after".to_string());
                    args.push(after.clone());
                }
                Call {
                    args,
                    done: Some(format!("added {} to {batch}", ids.join(" "))),
                }
            }
        }
    }
}

/// `batch remove <BAT> --task <TSK>`.
pub fn remove(batch: &str, task: &str) -> Call {
    Call {
        args: strings(&["batch", "remove", batch, "--task", task]),
        done: Some(format!("removed {task} from {batch}")),
    }
}

/// `batch move <BAT> <TSK> --after <TSK>`, or `--first` with no member before.
pub fn move_after(batch: &str, task: &str, after: Option<&str>) -> Call {
    let mut args = strings(&["batch", "move", batch, task]);
    match after {
        Some(after) => args.extend(strings(&["--after", after])),
        None => args.push("--first".to_string()),
    }
    Call {
        args,
        done: Some(format!("moved {task} in {batch}")),
    }
}

/// `task approve <TSK>`.
pub fn approve(task: &str) -> Call {
    Call {
        args: strings(&["task", "approve", task]),
        done: Some(format!("approved {task}")),
    }
}

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_string()).collect()
}

/// The first executable `talita` on `path`.
pub fn find(path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .map(|dir| dir.join(TALITA))
        .find(|candidate| is_executable(candidate))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// The human the calls are made as: `TALITA_ACTOR`, else the login name.
pub fn actor() -> String {
    ["TALITA_ACTOR", "USER", "LOGNAME"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty())
        .unwrap_or_else(|| "human".to_string())
}

/// The full argv after the program: the project, the human's identity, then
/// the act's own words.
pub fn argv(project: &Path, actor: &str, call: &Call) -> Vec<String> {
    let mut args = vec![
        "--project".to_string(),
        project.display().to_string(),
        "--role".to_string(),
        "human".to_string(),
        "--as".to_string(),
        actor.to_string(),
    ];
    args.extend(call.args.iter().cloned());
    args
}

/// Run one call and read talita's envelope.
fn run(program: &Path, args: &[String], done: Option<String>) -> Said {
    let refused = |message: String| Said::Refused {
        message,
        remedy: None,
    };
    let answer = match bounded::run(&program.display().to_string(), args, BOUND) {
        Ok(answer) => answer,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return refused(MISSING.to_string());
        }
        Err(error) => return refused(format!("talita: {error}")),
    };
    let Ok(envelope) = serde_json::from_slice::<Value>(&answer.stdout) else {
        let said = String::from_utf8_lossy(&answer.stderr).trim().to_string();
        return refused(if said.is_empty() {
            format!("talita answered no JSON ({})", answer.status)
        } else {
            said
        });
    };
    if envelope["ok"].as_bool() == Some(true) {
        let id = envelope["data"]["batch"]["id"]
            .as_str()
            .unwrap_or("a batch");
        return Said::Done(done.unwrap_or_else(|| format!("created {id}")));
    }
    let error = &envelope["error"];
    let message = error["message"].as_str().map_or_else(
        || format!("talita failed ({})", answer.status),
        str::to_string,
    );
    let message = match error["code"].as_str() {
        Some(code) if !message.starts_with(code) => format!("{code}: {message}"),
        _ => message,
    };
    Said::Refused {
        message,
        remedy: error["remedy"]
            .as_str()
            .filter(|remedy| !remedy.is_empty())
            .map(str::to_string),
    }
}

/// The acts' state: talita's path, the line being typed, the approval
/// asked, the call running and what the last one said.
#[derive(Debug)]
pub struct Acts {
    /// talita, when PATH has it: the acts are off without it.
    pub talita: Option<PathBuf>,
    /// The human the calls are made as.
    pub actor: String,
    /// The line typed above the footer, while it is open.
    pub input: Option<(Ask, String)>,
    /// The member whose approval is asked, while the question is open.
    pub confirm: Option<String>,
    /// What the last call said, until the next act.
    pub said: Option<Said>,
    /// The call running, as its words, and where its answer arrives.
    running: Option<(String, Receiver<Said>)>,
}

impl Acts {
    /// The acts with talita looked up on this process's PATH.
    pub fn looked() -> Self {
        Self::with(find(&std::env::var_os("PATH").unwrap_or_default()), actor())
    }

    /// The acts with a given talita and human.
    pub fn with(talita: Option<PathBuf>, actor: String) -> Self {
        Self {
            talita,
            actor,
            input: None,
            confirm: None,
            said: None,
            running: None,
        }
    }

    /// Look for talita on PATH again.
    pub fn look(&mut self) {
        self.talita = find(&std::env::var_os("PATH").unwrap_or_default());
    }

    /// Whether the acts can run: talita is there and no call is running.
    pub fn ready(&self) -> bool {
        self.talita.is_some() && self.running.is_none()
    }

    /// The words of the call running, while one is.
    pub fn running(&self) -> Option<&str> {
        self.running.as_ref().map(|(words, _)| words.as_str())
    }

    /// Start a call beside the window. Nothing starts while another runs.
    pub fn start(&mut self, project: &Path, call: Call) {
        let Some(program) = self.talita.clone() else {
            return;
        };
        if self.running.is_some() {
            return;
        }
        self.said = None;
        let args = argv(project, &self.actor, &call);
        let words = format!("talita {}", call.args[..2.min(call.args.len())].join(" "));
        let (send, receive) = mpsc::channel();
        thread::spawn(move || {
            let _ = send.send(run(&program, &args, call.done));
        });
        self.running = Some((words, receive));
    }

    /// Take the answer of the call running, when it is back. Returns whether
    /// one arrived: the window reads the folder again and redraws.
    pub fn settle(&mut self) -> bool {
        let Some((_, receive)) = &self.running else {
            return false;
        };
        let said = match receive.try_recv() {
            Ok(said) => said,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Said::Refused {
                message: "talita's call ended without an answer".to_string(),
                remedy: None,
            },
        };
        self.running = None;
        self.said = Some(said);
        true
    }

    /// Wait for the call running, by `bound`.
    #[cfg(test)]
    pub fn wait(&mut self, bound: Duration) {
        let start = std::time::Instant::now();
        while self.running.is_some() && start.elapsed() < bound {
            if !self.settle() {
                thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

/// A stand-in talita for the tests: it writes its argv, one word a line, to
/// `argv` beside it, and answers with `reply.json` from its folder.
#[cfg(test)]
pub mod stand_in {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    const SCRIPT: &str = r#"#!/bin/sh
here=$(dirname "$0")
: > "$here/argv"
for word in "$@"; do printf '%s\n' "$word" >> "$here/argv"; done
cat "$here/reply.json"
"#;

    /// A success with no data.
    pub const OK: &str = r#"{"ok":true,"data":{}}"#;

    /// A scratch folder, removed when the guard drops, even on a failed test.
    pub struct Folder(PathBuf);

    impl std::ops::Deref for Folder {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// An empty scratch folder named for `name`.
    pub fn empty(name: &str) -> Folder {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("raul-{name}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a scratch folder");
        Folder(dir)
    }

    /// A folder holding the stand-in, answering `reply`.
    pub fn folder(name: &str, reply: &str) -> Folder {
        let dir = empty(&format!("stand-in-talita-{name}"));
        let script = dir.join("talita");
        fs::write(&script, SCRIPT).expect("the stand-in");
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("executable");
        fs::write(dir.join("reply.json"), reply).expect("the reply");
        dir
    }

    /// The argv the stand-in was last called with.
    pub fn argv(dir: &Path) -> Vec<String> {
        fs::read_to_string(dir.join("argv"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ran(name: &str, reply: &str, call: Call) -> (Said, Vec<String>) {
        let dir = stand_in::folder(name, reply);
        let mut acts = Acts::with(Some(dir.join(TALITA)), "luiz".to_string());
        acts.start(Path::new("/p"), call);
        assert!(acts.running().is_some());
        acts.wait(Duration::from_secs(5));
        (acts.said.clone().expect("an answer"), stand_in::argv(&dir))
    }

    #[test]
    fn a_call_runs_as_the_human_with_the_acts_words() {
        let (said, argv) = ran("argv", stand_in::OK, remove("BAT02", "TSK44"));
        assert_eq!(
            argv,
            [
                "--project",
                "/p",
                "--role",
                "human",
                "--as",
                "luiz",
                "batch",
                "remove",
                "BAT02",
                "--task",
                "TSK44"
            ]
        );
        assert_eq!(said, Said::Done("removed TSK44 from BAT02".to_string()));
    }

    #[test]
    fn a_create_names_the_new_batch() {
        let reply = r#"{"ok":true,"data":{"batch":{"id":"BAT03"}}}"#;
        let (said, argv) = ran("create", reply, Ask::Create.call("The plan"));
        assert_eq!(argv[6..], ["batch", "create", "--title", "The plan"]);
        assert_eq!(said, Said::Done("created BAT03".to_string()));
    }

    #[test]
    fn a_refusal_is_talitas_message_and_remedy() {
        let reply = r#"{"ok":false,"error":{"code":"batch.order","message":"TSK45 depends on TSK44, which comes after it","remedy":"talita batch move BAT02 TSK45 --after TSK44"}}"#;
        let (said, _) = ran("refused", reply, move_after("BAT02", "TSK45", None));
        assert_eq!(
            said,
            Said::Refused {
                message: "batch.order: TSK45 depends on TSK44, which comes after it".to_string(),
                remedy: Some("talita batch move BAT02 TSK45 --after TSK44".to_string()),
            }
        );
    }

    #[test]
    fn the_acts_words_are_the_specs() {
        let add = Ask::Add {
            batch: "BAT02".into(),
            after: Some("TSK44".into()),
        };
        assert_eq!(
            add.call(" TSK29  TSK30 ").args,
            strings(&[
                "batch", "add", "BAT02", "--task", "TSK29", "--task", "TSK30", "--after", "TSK44"
            ])
        );
        assert_eq!(
            Ask::Retitle("BAT01".into()).call("New").args,
            strings(&["batch", "retitle", "BAT01", "--title", "New"])
        );
        assert_eq!(
            move_after("BAT02", "TSK45", Some("TSK44")).args,
            strings(&["batch", "move", "BAT02", "TSK45", "--after", "TSK44"])
        );
        assert_eq!(
            move_after("BAT02", "TSK45", None).args,
            strings(&["batch", "move", "BAT02", "TSK45", "--first"])
        );
        assert_eq!(
            approve("TSK44").args,
            strings(&["task", "approve", "TSK44"])
        );
    }

    #[test]
    fn talita_is_found_on_path_or_not_at_all() {
        let dir = stand_in::folder("find", stand_in::OK);
        let empty = stand_in::empty("no-talita");
        let path = std::env::join_paths([&*empty, &*dir]).expect("a PATH");
        assert_eq!(find(&path), Some(dir.join(TALITA)));
        assert_eq!(find(empty.as_os_str()), None);
        let mut acts = Acts::with(None, "luiz".into());
        assert!(!acts.ready());
        acts.start(Path::new("/p"), approve("TSK44"));
        assert!(acts.running().is_none(), "no call starts without talita");
    }
}
