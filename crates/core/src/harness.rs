//! The harnesses an agent runs in: the tools coding-crew starts agents in, and
//! what each one takes.
//!
//! This table is the only list of harnesses. The configuration names one by
//! its `name`; hugo and raul list its models and starts its agents through it.
//! An entry says how the tool is found, how herdr names its kind, how its
//! models are listed — and so which effort levels each model takes, since the
//! levels belong to the model — and how a model and an effort become the
//! arguments and environment that start an agent in it. The listing itself is
//! read by [`crate::catalog`].

use std::env;
use std::ffi::OsStr;
use std::io;
use std::path::Path;

use serde_json::json;

/// One harness: a tool an agent runs in.
#[derive(Debug, Clone, Copy)]
pub struct Harness {
    /// The name the configuration holds: `claude`, `opencode` or `pi`.
    pub name: &'static str,
    /// The program: found on `PATH`, and run to list its models.
    pub binary: &'static str,
    /// The agent kind the herdr backend starts the tool as. It is herdr's
    /// alone: the rule both muxes take is the agent's name (ADR 0027).
    pub herdr_kind: &'static str,
    /// Where the tool's models are listed, and the levels each one takes.
    pub models: Models,
    /// How the harness takes its own session id, when it takes one. `None` is
    /// a harness with no session flag: its id is known only after it starts.
    pub native: Option<Native>,
    /// How the harness opens a session it saved: the flag its command carries
    /// the id after. `None` is a harness with no resume command, so nothing
    /// can open its transcripts again.
    pub resume: Option<&'static str>,
    /// The arguments and environment that start an agent: the agent's name,
    /// its model and its effort, when it has one.
    start: fn(&str, &str, Option<&str>) -> Invocation,
}

/// How a harness names its own session: the flag its start carries the id
/// after, and what the id starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Native {
    /// The flag the start arguments carry the id after.
    pub flag: &'static str,
    /// What the id starts with: opencode refuses an id that is not one of its
    /// `ses` ids; claude takes the uuid alone.
    pub prefix: &'static str,
}

/// Where a harness's models are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Models {
    /// The models the table holds, each with the levels it takes.
    Curated(&'static [CuratedModel]),
    /// The harness's program, read once or twice: `ids` names the models, and
    /// `efforts`, when it has one, the levels each one takes. A listing that
    /// names a model's levels beside the model needs no second command.
    Command {
        ids: Command,
        /// Where the levels are listed, when the harness lists them in a
        /// command of its own. Best effort: an empty, failing or slow answer
        /// leaves the levels unknown, and the models listed.
        efforts: Option<Command>,
    },
}

/// One command a harness is read through: the arguments after the program, and
/// how its answer reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    pub args: &'static [&'static str],
    pub listing: Listing,
}

/// A model the table holds, and the effort levels it takes, lowest first. An
/// empty list is a model that takes no level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CuratedModel {
    pub id: &'static str,
    pub efforts: &'static [&'static str],
}

/// How a harness's listing reads: the format its program prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listing {
    /// One model id per line, with an optional ` - label`. No levels.
    Lines,
    /// `opencode api model.list --param types=chat`: JSON, one entry per
    /// model, with its `variants` as the levels.
    Opencode,
    /// `pi --list-models`: a table whose columns are `provider`, `model`,
    /// `context`, `max-out`, `thinking` and `images`. One model per row, the
    /// provider in the first column, and the `thinking` column says whether
    /// the model thinks.
    Pi,
}

/// What starts an agent in a harness: the arguments after the program, and the
/// environment the tool reads its model from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Invocation {
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// The supported harnesses. Nothing else is a harness.
pub const HARNESSES: [Harness; 3] = [CLAUDE, OPENCODE, PI];

/// Claude's levels, for the models that take all five.
const FIVE: &[&str] = &["low", "medium", "high", "xhigh", "max"];
/// Claude's levels, for the models that take three.
const THREE: &[&str] = &["low", "medium", "high"];

const CLAUDE: Harness = Harness {
    name: "claude",
    binary: "claude",
    herdr_kind: "claude",
    models: Models::Curated(&[
        CuratedModel {
            id: "opus",
            efforts: FIVE,
        },
        CuratedModel {
            id: "sonnet",
            efforts: FIVE,
        },
        CuratedModel {
            id: "haiku",
            efforts: THREE,
        },
        CuratedModel {
            id: "fable",
            efforts: FIVE,
        },
        CuratedModel {
            id: "claude-opus-5-5",
            efforts: FIVE,
        },
        CuratedModel {
            id: "claude-sonnet-5-5",
            efforts: FIVE,
        },
        CuratedModel {
            id: "claude-haiku-5-5",
            efforts: THREE,
        },
        CuratedModel {
            id: "claude-fable-5-1",
            efforts: FIVE,
        },
    ]),
    native: Some(Native {
        flag: "--session-id",
        prefix: "",
    }),
    // `claude --resume <id>` opens a saved session.
    resume: Some("--resume"),
    start: claude_start,
};

const OPENCODE: Harness = Harness {
    name: "opencode",
    binary: "opencode",
    herdr_kind: "opencode",
    models: Models::Command {
        // The user-facing list: `opencode models` prints one model id per line.
        ids: Command {
            args: &["models"],
            listing: Listing::Lines,
        },
        // The levels each model takes: `model.list` names them as variants
        // when asked for the chat types. The background service has settled
        // after `models`, where a standalone server answers before it does;
        // an empty or failing answer still leaves them unknown.
        efforts: Some(Command {
            args: &["api", "model.list", "--param", "types=chat"],
            listing: Listing::Opencode,
        }),
    },
    // opencode refuses an id that does not start with `ses`.
    native: Some(Native {
        flag: "--session",
        prefix: "ses_",
    }),
    // `opencode -s <id>` opens the session the id names.
    resume: Some("-s"),
    start: opencode_start,
};

const PI: Harness = Harness {
    name: "pi",
    binary: "pi",
    herdr_kind: "pi",
    models: Models::Command {
        // The models are pi's own: `pi --list-models` prints a table, one
        // model per row, with the provider in the first column. The row's
        // `thinking` column says whether the model thinks, so the listing
        // names the levels with the models and needs no second command.
        ids: Command {
            args: &["--list-models"],
            listing: Listing::Pi,
        },
        efforts: None,
    },
    // pi takes a session id of its own: it opens the session with that id, or
    // creates it.
    native: Some(Native {
        flag: "--session-id",
        prefix: "",
    }),
    // `pi --session <id>` opens a saved session by its id.
    resume: Some("--session"),
    start: pi_start,
};

/// claude takes the model and the effort as flags, and runs unattended in
/// its auto permission mode.
fn claude_start(_agent: &str, model: &str, effort: Option<&str>) -> Invocation {
    let mut args = words(&["--model", model]);
    if let Some(effort) = effort {
        args.extend(words(&["--effort", effort]));
    }
    args.extend(words(&["--permission-mode", "auto"]));
    Invocation {
        args,
        env: Vec::new(),
    }
}

/// opencode's interactive mode takes no model flag: the model is read from the
/// configuration in `OPENCODE_CONFIG_CONTENT`, where the effort is the model's
/// `#variant`. The agent is the one the configuration names as the default.
fn opencode_start(agent: &str, model: &str, effort: Option<&str>) -> Invocation {
    let model = match effort {
        Some(effort) => format!("{model}#{effort}"),
        None => model.to_string(),
    };
    let config = json!({
        "default_agent": agent,
        "agent": { (agent): { "mode": "primary", "model": model } },
    });
    Invocation {
        args: words(&["--standalone", "--auto"]),
        env: vec![("OPENCODE_CONFIG_CONTENT".to_string(), config.to_string())],
    }
}

/// pi takes the model and the thinking level as flags, and starts without
/// asking: `--approve` answers the question it would ask about the working
/// folder, so the agent begins on its own. The agent's prompt reaches it
/// through the mux, as it does for the other harnesses.
fn pi_start(_agent: &str, model: &str, effort: Option<&str>) -> Invocation {
    let mut args = words(&["--model", model]);
    if let Some(effort) = effort {
        args.extend(words(&["--thinking", effort]));
    }
    args.extend(words(&["--approve"]));
    Invocation {
        args,
        env: Vec::new(),
    }
}

fn words(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| part.to_string()).collect()
}

/// The harness a configuration names, when the table has it.
pub fn find(name: &str) -> Option<&'static Harness> {
    HARNESSES.iter().find(|harness| harness.name == name)
}

/// The names of the harnesses, in the table's order.
pub fn names() -> Vec<&'static str> {
    HARNESSES.iter().map(|harness| harness.name).collect()
}

impl Harness {
    /// The arguments and environment that start `agent` on `model` at
    /// `effort`, with `native` as the harness's own session id when the
    /// harness takes one. An agent with no effort starts on the tool's own
    /// default, and so does one whose effort is empty: the `none` an unlisted
    /// model is given.
    ///
    /// A harness with no session flag starts without the id: `native` is not
    /// known before the start, and is read from herdr after it.
    pub fn invocation(
        &self,
        agent: &str,
        model: &str,
        effort: Option<&str>,
        native: Option<&str>,
    ) -> Invocation {
        let mut started = (self.start)(agent, model, effort.filter(|effort| !effort.is_empty()));
        if let Some((flag, native)) = self.native.zip(native) {
            started.args.push(flag.flag.to_string());
            started.args.push(native.to_string());
        }
        started
    }

    /// The harness's own session id for a uuid that names it: its prefix and
    /// the uuid. `None` is a harness with no session flag.
    pub fn native_id(&self, uuid: &str) -> Option<String> {
        self.native.map(|native| format!("{}{uuid}", native.prefix))
    }

    /// A fresh native id for the harness, minted now. `None` is a harness
    /// with no session flag: its id is known only after the start.
    pub fn mint_native(&self) -> io::Result<Option<String>> {
        match self.native {
            Some(_) => Ok(self.native_id(&crate::native::uuid_v4()?)),
            None => Ok(None),
        }
    }

    /// The arguments that resume the session `native` in the harness: the
    /// harness's own resume flag and the id. `None` is a harness with no
    /// resume command, or an empty id — nothing to open.
    pub fn resume_args(&self, native: &str) -> Option<Vec<String>> {
        let flag = self.resume?;
        (!native.is_empty()).then(|| words(&[flag, native]))
    }

    /// The levels a model the table holds takes, when the table holds it. A
    /// model read from a command is not in the table, so its levels are the
    /// catalogue's to say.
    pub fn curated_efforts(&self, model: &str) -> Option<&'static [&'static str]> {
        match self.models {
            Models::Curated(models) => models
                .iter()
                .find(|known| known.id == model)
                .map(|known| known.efforts),
            Models::Command { .. } => None,
        }
    }

    /// Whether the program is on `PATH`, so the tool can be run at all.
    pub fn on_path(&self) -> bool {
        on_path(self.binary)
    }
}

/// Whether `program` is on `PATH` as an executable, so a harness's tool can be
/// run at all. A file without the executable bit is not a tool: it would fail
/// once a start had claimed and opened its tab.
pub fn on_path(program: &str) -> bool {
    env::var_os("PATH").is_some_and(|path| on_path_of(&path, program))
}

/// Whether `program` resolves to an executable on `path`, as hugo's own PATH
/// check asks for `hugo` and `talita`.
fn on_path_of(path: &OsStr, program: &str) -> bool {
    env::split_paths(path).any(|dir| is_executable(&dir.join(program)))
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

#[cfg(test)]
impl Harness {
    /// The harness, read through `binary` instead of its own program: a test
    /// stands a script in for the tool.
    pub(crate) fn with_binary(self, binary: &'static str) -> Harness {
        Harness { binary, ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A uuid, as the mint and the skill's placeholder stand in for.
    const UUID: &str = "0b6f2a3c-1d4e-4f50-8a9b-0c1d2e3f4a5b";

    /// The harness's own session id for [`UUID`], as the mint shapes it.
    fn native(harness: &Harness) -> Option<String> {
        harness.native_id(UUID)
    }

    fn started_on(harness: &Harness, model: &str) -> Invocation {
        harness.invocation("builder", model, Some("high"), native(harness).as_deref())
    }

    #[test]
    fn the_table_holds_the_three_supported_harnesses_and_no_others() {
        assert_eq!(names(), ["claude", "opencode", "pi"]);
        assert!(find("aider").is_none());
        assert!(find("claude").is_some());
    }

    #[test]
    fn every_harness_has_a_program_a_kind_and_models() {
        for harness in HARNESSES {
            assert!(!harness.binary.is_empty(), "{}", harness.name);
            assert!(!harness.herdr_kind.is_empty(), "{}", harness.name);
            match harness.models {
                Models::Curated(models) => assert!(!models.is_empty(), "{}", harness.name),
                Models::Command { ids, .. } => assert!(!ids.args.is_empty(), "{}", harness.name),
            }
        }
    }

    #[test]
    fn every_harness_is_started_as_its_own_herdr_kind() {
        let kinds: Vec<&str> = HARNESSES.iter().map(|harness| harness.herdr_kind).collect();
        assert_eq!(kinds, ["claude", "opencode", "pi"]);
    }

    #[test]
    fn claude_takes_five_levels_on_opus_sonnet_and_fable_and_three_on_haiku() {
        let claude = find("claude").expect("claude");
        for model in [
            "opus",
            "sonnet",
            "fable",
            "claude-opus-5-5",
            "claude-fable-5-1",
        ] {
            assert_eq!(
                claude.curated_efforts(model),
                Some(FIVE),
                "{model} takes five levels"
            );
        }
        for model in ["haiku", "claude-haiku-5-5"] {
            assert_eq!(claude.curated_efforts(model), Some(THREE), "{model}");
        }
        assert_eq!(claude.curated_efforts("claude-nothing-5"), None);
    }

    #[test]
    fn claude_lists_its_aliases_and_full_ids() {
        let Models::Curated(models) = find("claude").expect("claude").models else {
            panic!("claude's models are curated");
        };
        for model in [
            "opus",
            "sonnet",
            "haiku",
            "fable",
            "claude-opus-5-5",
            "claude-sonnet-5-5",
            "claude-haiku-5-5",
            "claude-fable-5-1",
        ] {
            assert!(
                models.iter().any(|known| known.id == model),
                "{model} is not listed"
            );
        }
    }

    #[test]
    fn opencode_lists_its_models_from_its_own_command() {
        // The ids come from `opencode models`, the user-facing command; the
        // levels come from `model.list` for the chat types, which names them
        // as variants.
        assert_eq!(
            find("opencode").expect("opencode").models,
            Models::Command {
                ids: Command {
                    args: &["models"],
                    listing: Listing::Lines,
                },
                efforts: Some(Command {
                    args: &["api", "model.list", "--param", "types=chat"],
                    listing: Listing::Opencode,
                }),
            }
        );
    }

    #[test]
    fn pi_lists_its_models_from_its_own_command() {
        // The models come from `pi --list-models`, and the listing names the
        // levels with them: the table needs no second command.
        assert_eq!(
            find("pi").expect("pi").models,
            Models::Command {
                ids: Command {
                    args: &["--list-models"],
                    listing: Listing::Pi,
                },
                efforts: None,
            }
        );
    }

    #[test]
    fn a_command_harness_has_no_curated_levels() {
        // Their levels are read from the listing, not held in the table.
        assert_eq!(
            find("opencode")
                .expect("opencode")
                .curated_efforts("opencode-go/glm-5.3"),
            None
        );
    }

    #[test]
    fn claude_starts_with_its_model_effort_auto_permissions_and_session_id() {
        let claude = find("claude").expect("claude");
        assert_eq!(
            started_on(claude, "claude-haiku-5-5"),
            Invocation {
                args: words(&[
                    "--model",
                    "claude-haiku-5-5",
                    "--effort",
                    "high",
                    "--permission-mode",
                    "auto",
                    "--session-id",
                    UUID,
                ]),
                env: Vec::new(),
            }
        );
    }

    #[test]
    fn claude_without_an_effort_takes_its_own_default() {
        let claude = find("claude").expect("claude");
        assert_eq!(
            claude
                .invocation("builder", "opus", None, native(claude).as_deref())
                .args,
            [
                "--model",
                "opus",
                "--permission-mode",
                "auto",
                "--session-id",
                UUID
            ]
        );
    }

    #[test]
    fn an_empty_effort_starts_with_no_effort_flag() {
        // The `none` an unlisted model is given is stored empty: it starts as
        // an agent with no effort does, on every harness.
        for harness in HARNESSES {
            assert_eq!(
                harness.invocation(
                    "builder",
                    "some-model",
                    Some(""),
                    native(&harness).as_deref(),
                ),
                harness.invocation("builder", "some-model", None, native(&harness).as_deref()),
                "{}",
                harness.name
            );
        }
    }

    #[test]
    fn opencode_reads_its_model_and_effort_from_the_configuration_in_its_environment() {
        let opencode = find("opencode").expect("opencode");
        let started = started_on(opencode, "opencode-go/glm-5.3");
        assert_eq!(
            started.args,
            [
                "--standalone",
                "--auto",
                "--session",
                "ses_0b6f2a3c-1d4e-4f50-8a9b-0c1d2e3f4a5b"
            ]
        );
        assert_eq!(started.env.len(), 1);
        let (key, value) = &started.env[0];
        assert_eq!(key, "OPENCODE_CONFIG_CONTENT");
        let config: serde_json::Value = serde_json::from_str(value).expect("the config is JSON");
        assert_eq!(
            config,
            json!({
                "default_agent": "builder",
                "agent": {
                    "builder": {
                        "mode": "primary",
                        "model": "opencode-go/glm-5.3#high",
                    }
                }
            })
        );
    }

    #[test]
    fn opencode_without_an_effort_names_the_model_alone() {
        let opencode = find("opencode").expect("opencode");
        let started = opencode.invocation(
            "reviewer",
            "opencode-go/glm-5.3",
            None,
            native(opencode).as_deref(),
        );
        let config: serde_json::Value =
            serde_json::from_str(&started.env[0].1).expect("the config is JSON");
        assert_eq!(config["agent"]["reviewer"]["model"], "opencode-go/glm-5.3");
    }

    #[test]
    fn pi_start_args_carry_model_thinking_and_session_id() {
        // pi takes the model and the thinking level as flags, and its own
        // session id after `--session-id`: the id opens the session, or
        // creates it.
        let pi = find("pi").expect("pi");
        assert_eq!(
            pi.invocation(
                "builder",
                "minimax/MiniMax-M3.1-Flash",
                Some("high"),
                native(pi).as_deref(),
            ),
            Invocation {
                args: words(&[
                    "--model",
                    "minimax/MiniMax-M3.1-Flash",
                    "--thinking",
                    "high",
                    "--approve",
                    "--session-id",
                    UUID,
                ]),
                env: Vec::new(),
            }
        );
    }

    #[test]
    fn pi_without_an_effort_starts_with_no_thinking_flag() {
        let pi = find("pi").expect("pi");
        assert_eq!(
            pi.invocation(
                "reviewer",
                "minimax/MiniMax-M3",
                None,
                native(pi).as_deref()
            )
            .args,
            [
                "--model",
                "minimax/MiniMax-M3",
                "--approve",
                "--session-id",
                UUID
            ]
        );
    }

    #[test]
    fn each_harness_names_its_own_session_id_the_way_it_takes_it() {
        // claude takes the uuid alone; opencode refuses an id that does not
        // start with `ses`; pi opens the session with the id it is given.
        let claude = find("claude").expect("claude");
        assert_eq!(claude.native_id(UUID).as_deref(), Some(UUID));
        let opencode = find("opencode").expect("opencode");
        assert_eq!(
            opencode.native_id(UUID).as_deref(),
            Some("ses_0b6f2a3c-1d4e-4f50-8a9b-0c1d2e3f4a5b")
        );
        let pi = find("pi").expect("pi");
        assert_eq!(pi.native_id(UUID).as_deref(), Some(UUID));
    }

    #[test]
    fn each_harness_resumes_with_its_own_flag_and_the_id() {
        // The resume command is the table's, so a harness added later opens
        // its sessions with no change in the window: claude takes `--resume`,
        // opencode `-s`, and pi `--session`.
        for (name, flag) in [
            ("claude", "--resume"),
            ("opencode", "-s"),
            ("pi", "--session"),
        ] {
            let harness = find(name).expect(name);
            assert_eq!(
                harness.resume_args(UUID),
                Some(words(&[flag, UUID])),
                "{name}"
            );
        }
        // An id that is not there is nothing to resume, and a harness with no
        // resume command has none either.
        assert_eq!(find("claude").expect("claude").resume_args(""), None);
        assert_eq!(without_a_flag().resume_args(UUID), None);
    }

    /// A harness with no session flag, of the kind the table no longer holds.
    fn without_a_flag() -> Harness {
        Harness {
            name: "flagless",
            binary: "flagless",
            herdr_kind: "flagless",
            models: Models::Curated(&[]),
            native: None,
            resume: None,
            start: claude_start,
        }
    }

    #[test]
    fn a_harness_with_no_session_flag_starts_without_the_id() {
        // The argument is not known before the start: it is read from herdr
        // after it, and it is not handed to a harness that has no flag.
        let flagless = without_a_flag();
        assert_eq!(
            flagless
                .invocation("builder", "auto", None, Some(UUID))
                .args,
            ["--model", "auto", "--permission-mode", "auto"]
        );
        assert_eq!(
            flagless.invocation("builder", "auto", None, None).args,
            flagless
                .invocation("builder", "auto", None, Some(UUID))
                .args
        );
    }

    #[test]
    fn minting_a_native_id_shapes_it_for_the_harness() {
        let opencode = find("opencode").expect("opencode");
        let native = opencode.mint_native().expect("the OS's random bytes");
        let native = native.expect("opencode takes a session id");
        let uuid = native
            .strip_prefix("ses_")
            .unwrap_or_else(|| panic!("{native}"));
        assert_eq!(uuid.len(), 36, "{native}");
        assert_eq!(opencode.native_id(uuid).as_deref(), Some(native.as_str()));
        // Two mints are two ids: each agent's transcript is its own.
        assert_ne!(opencode.mint_native().expect("minted"), Some(native));
        // A harness with no flag has no id to mint.
        assert_eq!(without_a_flag().mint_native().expect("minted"), None);
    }

    #[test]
    fn a_program_that_is_not_on_the_path_is_not_found() {
        let missing = Harness {
            name: "missing",
            binary: "coding-crew-no-such-harness-binary",
            herdr_kind: "missing",
            models: Models::Command {
                ids: Command {
                    args: &[],
                    listing: Listing::Lines,
                },
                efforts: None,
            },
            native: None,
            resume: None,
            start: claude_start,
        };
        assert!(!missing.on_path());
    }

    #[cfg(unix)]
    fn set_mode(file: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(mode)).expect("a mode");
    }

    #[test]
    fn a_program_that_is_not_executable_is_not_on_the_path() {
        // A stale file named as the harness's binary — a half-finished
        // install, a restored backup — is not a tool: it would fail after the
        // start claimed and opened its tab.
        let scratch = tempfile::Builder::new()
            .prefix("hugo-harness-path-")
            .tempdir()
            .expect("a scratch folder");
        let bin = scratch.path().join("bin");
        std::fs::create_dir_all(&bin).expect("a folder");
        let program = "coding-crew-inert-harness";
        let file = bin.join(program);
        std::fs::write(&file, "").expect("a file");
        #[cfg(unix)]
        set_mode(&file, 0o644);
        let path = env::join_paths([&bin]).expect("a PATH");
        assert!(
            !on_path_of(&path, program),
            "a file without the executable bit counted as installed"
        );
        #[cfg(unix)]
        {
            set_mode(&file, 0o755);
            assert!(on_path_of(&path, program), "an executable is not found");
        }
    }
}
