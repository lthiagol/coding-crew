//! The docs' command surface: no doc outside the two that name the old verbs
//! on purpose names a flat verb. The grammar is noun, then verb (ADR 0012);
//! the flow docs describe the crew through `hugo mux`, never through a
//! backend's own calls (ADR 0027).

use std::fs;
use std::path::{Path, PathBuf};

/// The flat verbs ADR 0012 replaced.
const FLAT_VERBS: [&str; 22] = [
    "create",
    "list",
    "show",
    "groom",
    "approve",
    "ask",
    "answer",
    "set-meta",
    "reopen",
    "resume",
    "block",
    "defer",
    "cancel",
    "unblock",
    "undefer",
    "add-step",
    "review",
    "finding",
    "comment",
    "pass-review",
    "request-changes",
    "escalate",
];

/// The two docs that name the old verbs on purpose: the renaming table and
/// the drift table.
const KEEPERS: [&str; 2] = ["docs/talita/commands.md", "docs/talita/decisions.md"];

/// The old rule TSK56 replaced: a verification that printed nothing proved
/// nothing. `evidence run` now summarizes such a run `exit <code>`, so exit 0
/// reads passed.
const OLD_SILENCE_RULES: [&str; 4] = [
    "nothing said is a failure",
    "said nothing has proved nothing",
    "with an empty summary",
    "with a non-empty summary",
];

/// The docs that describe the crew, and where each links the mux verbs' one
/// definition place: `docs/hugo/mux.md` (ADR 0027).
const FLOW_DOCS: [(&str, &str); 3] = [
    ("docs/hugo/orchestrator.md", "mux.md"),
    ("docs/talita/flow.md", "../hugo/mux.md"),
    ("docs/hugo/design-record.md", "mux.md"),
];

/// A backend's own call words: a flow doc that quotes one describes the crew
/// through a backend, not through the verbs (ADR 0027, decision 2).
const BACKEND_CALLS: [&str; 6] = [
    "herdr agent",
    "herdr tab",
    "rex window",
    "rex send",
    "rex api",
    "rex block",
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

fn markdown_files(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display())) {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            markdown_files(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "md") {
            found.push(path);
        }
    }
}

#[test]
fn no_doc_names_a_flat_verb() {
    let root = repo_root();
    let mut files = Vec::new();
    markdown_files(&root.join("docs"), &mut files);
    markdown_files(&root.join("crates/talita/skills"), &mut files);
    assert!(
        files.len() > 20,
        "the docs were not found: {} files",
        files.len()
    );

    let keepers: Vec<PathBuf> = KEEPERS.iter().map(|path| root.join(path)).collect();
    let mut hits = Vec::new();
    for file in &files {
        if keepers.contains(file) {
            continue;
        }
        let text =
            fs::read_to_string(file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        for (number, line) in text.lines().enumerate() {
            for verb in FLAT_VERBS {
                if names_flat_verb(line, verb) {
                    let relative = file.strip_prefix(&root).unwrap_or(file);
                    hits.push(format!(
                        "{}:{}: talita {verb} — {}",
                        relative.display(),
                        number + 1,
                        line.trim()
                    ));
                }
            }
        }
    }

    assert!(
        hits.is_empty(),
        "{} doc lines name a flat verb:\n{}",
        hits.len(),
        hits.join("\n")
    );
}

/// Whether `line` names `verb` as a flat verb: `talita <verb>` with a word
/// boundary after it. Two nouns are also flat verbs, so the grammar's own use
/// is not a hit: `talita finding resolve` and `talita comment add`.
fn names_flat_verb(line: &str, verb: &str) -> bool {
    let needle = format!("talita {verb}");
    let mut from = 0;
    while let Some(offset) = line[from..].find(&needle) {
        let start = from + offset;
        let end = start + needle.len();
        if bounded(line, start, end) && !is_noun_verb(line[end..].trim_start(), verb) {
            return true;
        }
        from = end;
    }
    false
}

fn bounded(line: &str, start: usize, end: usize) -> bool {
    !line[..start].chars().next_back().is_some_and(is_word)
        && !line[end..].chars().next().is_some_and(is_word)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

fn is_noun_verb(rest: &str, verb: &str) -> bool {
    let next = rest
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '-');
    match verb {
        "finding" => matches!(next, "open" | "resolve" | "dismiss"),
        "comment" => next == "add",
        _ => false,
    }
}

/// Every `talita <noun> <verb>` a skill names is a pair the command reference
/// documents, and each skill names at least one. The skills are what the
/// agents type, so a call the grammar does not have is a call that fails.
#[test]
fn every_talita_call_in_a_skill_is_in_the_grammar() {
    let root = repo_root();
    let commands =
        fs::read_to_string(root.join("docs/talita/commands.md")).expect("the command reference");
    let mut skills = Vec::new();
    markdown_files(&root.join("crates/talita/skills"), &mut skills);
    assert_eq!(skills.len(), 4, "the skills were not found: {skills:?}");

    let mut hits = Vec::new();
    for file in &skills {
        let text =
            fs::read_to_string(file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        let relative = file.strip_prefix(&root).unwrap_or(file);
        let mut calls = 0;
        for (number, line) in text.lines().enumerate() {
            for (noun, verb) in talita_calls(line) {
                calls += 1;
                if !documents(&commands, noun, verb) {
                    hits.push(format!(
                        "{}:{}: talita {noun} {verb} — {}",
                        relative.display(),
                        number + 1,
                        line.trim()
                    ));
                }
            }
        }
        assert!(calls > 0, "{} names no talita call", relative.display());
    }

    assert!(
        hits.is_empty(),
        "{} skill lines name a talita call the grammar does not document:\n{}",
        hits.len(),
        hits.join("\n")
    );
}

/// No doc under `docs/` states the rule ADR 0019 dropped. The other ADRs are
/// the record of what was decided when: they keep the words they were written
/// with.
#[test]
fn no_doc_says_a_silent_verification_fails() {
    let root = repo_root();
    let mut files = Vec::new();
    markdown_files(&root.join("docs"), &mut files);
    assert!(
        files.len() > 20,
        "the docs were not found: {} files",
        files.len()
    );

    let adrs = root.join("docs/decisions");
    let mut hits = Vec::new();
    for file in &files {
        if file.starts_with(&adrs) && !file.ends_with("0019-evidence.md") {
            continue;
        }
        let text =
            fs::read_to_string(file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        for (number, line) in text.lines().enumerate() {
            for rule in OLD_SILENCE_RULES {
                if line.contains(rule) {
                    let relative = file.strip_prefix(&root).unwrap_or(file);
                    hits.push(format!(
                        "{}:{}: {rule} — {}",
                        relative.display(),
                        number + 1,
                        line.trim()
                    ));
                }
            }
        }
    }

    assert!(
        hits.is_empty(),
        "{} doc lines state the old silence rule:\n{}",
        hits.len(),
        hits.join("\n")
    );
}

/// The flow docs describe the crew through `hugo mux` (ADR 0027): agents are
/// started, watched and prompted by the verbs, the backends are named as
/// backends, and the verbs' one definition place is linked. The loop docs
/// quote the verbs; the design record rules on the start and links it.
#[test]
fn the_flow_docs_describe_the_crew_through_hugo_mux() {
    let root = repo_root();
    let mut hits = Vec::new();
    for (path, verbs_at) in FLOW_DOCS {
        let file = root.join(path);
        let text =
            fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        for (number, line) in text.lines().enumerate() {
            for call in BACKEND_CALLS {
                if line.contains(call) {
                    hits.push(format!("{}:{}: {call} — {}", path, number + 1, line.trim()));
                }
            }
        }
        assert!(
            text.contains(&format!("]({verbs_at})")),
            "{path} does not link the verbs' definition place"
        );
    }
    assert!(
        hits.is_empty(),
        "{} flow doc lines quote a backend's own call:\n{}",
        hits.len(),
        hits.join("\n")
    );

    for (path, verbs) in [
        (
            "docs/hugo/orchestrator.md",
            [
                "hugo mux tab open",
                "hugo mux agent start",
                "hugo mux agent list",
                "hugo mux agent get",
                "hugo mux agent prompt",
                "hugo mux tab close",
            ],
        ),
        (
            "docs/talita/flow.md",
            [
                "hugo mux tab open",
                "hugo mux agent start",
                "hugo mux agent list",
                "hugo mux agent get",
                "hugo mux agent prompt",
                "hugo mux tab close",
            ],
        ),
    ] {
        let text =
            fs::read_to_string(root.join(path)).unwrap_or_else(|error| panic!("{}: {error}", path));
        for verb in verbs {
            assert!(
                text.contains(verb),
                "{path} does not quote `{verb}`: the crew is not described through the mux"
            );
        }
    }
}

/// A prompt call a flow doc quotes is one the verb takes: mux.md makes
/// `--timeout` as required as `--until`, so a call written from W7's flags is
/// not refused `usage.invalid`. W7 names the flags as orchestrator.md S4
/// does.
#[test]
fn the_flow_docs_prompt_call_names_the_flags_the_verb_requires() {
    // FIND-02 (TSK95): W7 quoted the call without `--timeout`.
    let root = repo_root();
    let text = fs::read_to_string(root.join("docs/talita/flow.md"))
        .unwrap_or_else(|error| panic!("docs/talita/flow.md: {error}"));
    let w7 = text
        .split("### W7 ")
        .nth(1)
        .and_then(|rest| rest.split("### W8 ").next())
        .expect("no W7 section in docs/talita/flow.md");
    let prompt = w7
        .lines()
        .find(|line| line.contains("hugo mux agent prompt"))
        .expect("W7 quotes no `hugo mux agent prompt`");
    for flag in ["--until working", "--until blocked", "--timeout <ms>"] {
        assert!(
            prompt.contains(flag),
            "{flag} is missing from the prompt call:\n{prompt}"
        );
    }
}

/// The `talita <noun> <verb>` pairs a line names. A flag after `talita`, or a
/// word that is not a lowercase word, names no pair.
fn talita_calls(line: &str) -> Vec<(&str, &str)> {
    const WORD: &str = "talita ";
    let mut calls = Vec::new();
    let mut from = 0;
    while let Some(offset) = line[from..].find(WORD) {
        let start = from + offset;
        from = start + WORD.len();
        if !bounded(line, start, start + WORD.len() - 1) {
            continue;
        }
        let mut words = line[from..]
            .split_whitespace()
            .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric() && c != '-'));
        if let (Some(noun), Some(verb)) = (words.next(), words.next())
            && is_lower_word(noun)
            && is_lower_word(verb)
        {
            calls.push((noun, verb));
        }
    }
    calls
}

/// A lowercase word, as the grammar's nouns and verbs are written.
fn is_lower_word(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_lowercase())
        && word.chars().all(|c| c.is_ascii_lowercase() || c == '-')
}

/// Whether the command reference names `noun verb` as a whole phrase.
fn documents(commands: &str, noun: &str, verb: &str) -> bool {
    let pair = format!("{noun} {verb}");
    let mut from = 0;
    while let Some(offset) = commands[from..].find(&pair) {
        let start = from + offset;
        let end = start + pair.len();
        if bounded(commands, start, end) {
            return true;
        }
        from = end;
    }
    false
}

#[test]
fn the_scan_reads_a_talita_call_as_a_noun_and_a_verb() {
    assert_eq!(
        talita_calls("`talita task finish TSK04`"),
        [("task", "finish")]
    );
    assert_eq!(
        talita_calls("talita claim take <TSK> --lease 2h; then talita evidence run <TSK>"),
        [("claim", "take"), ("evidence", "run")]
    );
    assert!(talita_calls("talita --help").is_empty());
    assert!(talita_calls("notalita task finish").is_empty());
    assert!(talita_calls("talita Task Finish").is_empty());
    assert!(documents("`task finish <TSK>`", "task", "finish"));
    assert!(!documents("`task finished <TSK>`", "task", "finish"));
    assert!(documents("`finding resolve <TSK>`", "finding", "resolve"));
    assert!(!documents("`begin finding resolve`", "finding", "re"));
}

#[test]
fn the_scan_tells_a_flat_verb_from_the_grammar() {
    assert!(names_flat_verb("`talita create \"A task\"`", "create"));
    assert!(names_flat_verb("talita create|list|show", "create"));
    assert!(!names_flat_verb("talita task create --title A", "create"));
    assert!(!names_flat_verb("a talita creates nothing", "create"));
    assert!(!names_flat_verb("notalita create", "create"));
    assert!(!names_flat_verb(
        "talita finding resolve TSK01 FIND-01",
        "finding"
    ));
    assert!(names_flat_verb(
        "talita finding TSK01 --severity high",
        "finding"
    ));
    assert!(!names_flat_verb(
        "talita comment add TSK01 FIND-01 --body hi",
        "comment"
    ));
    assert!(names_flat_verb(
        "talita comment TSK01 FIND-01 \"hi\"",
        "comment"
    ));
}

/// The design doc's mux checks (S4, S5) follow ADR 0027 decision 5 as amended:
/// the minted id is authoritative, the mux's id is compared with it only when
/// the mux reports one, and a mux that reports none never stops a run. A doc
/// that compared the mux's id with the record's and stopped on an absent one
/// would restore the stop that halts every opencode run (TSK112 FIND-02).
#[test]
fn the_orchestrator_docs_mux_checks_take_the_minted_id_as_authoritative() {
    let root = repo_root();
    let text = fs::read_to_string(root.join("docs/hugo/orchestrator.md"))
        .unwrap_or_else(|error| panic!("docs/hugo/orchestrator.md: {error}"));
    let flat = |part: &str| part.split_whitespace().collect::<Vec<_>>().join(" ");
    let s4 = flat(
        text.split("### S4 ")
            .nth(1)
            .and_then(|rest| rest.split("### S5 ").next())
            .expect("no S4 section in docs/hugo/orchestrator.md"),
    );
    let s5 = flat(
        text.split("### S5 ")
            .nth(1)
            .and_then(|rest| rest.split("### S6 ").next())
            .expect("no S5 section in docs/hugo/orchestrator.md"),
    );

    for expected in [
        "`$NATIVE`, the id hugo minted for the builder before its tab opened, is the builder's native id for a harness started with a session flag, and it is authoritative (ADR 0027 decision 5)",
        "They are compared only when the mux answers one",
        "An empty `$MUX` is not a fault: nothing is noted and nothing stops",
    ] {
        assert!(s4.contains(expected), "{expected} is missing:\n{s4}");
    }
    for expected in [
        "`$NATIVE`, the id hugo minted for the reviewer, read back from `<round>/reviewer-native`, is its native id for a harness started with a session flag, and it is authoritative (ADR 0027 decision 5)",
        "none is not a fault: nothing is noted and nothing stops the dispatch",
        "no entry in the map: `$NATIVE`, the minted id",
        "an entry whose `native` is empty: stop the dispatch for the human and journal it",
        "The mux answering no id is not what stops it: the record holding none is",
    ] {
        assert!(s5.contains(expected), "{expected} is missing:\n{s5}");
    }

    // The old rule is gone: no record-vs-mux equality, and no stop for a mux
    // that names no id.
    for gone in [
        "They must be equal and non-empty",
        "stops the run for the human: a brief that names no id",
    ] {
        assert!(
            !text.contains(gone),
            "the doc still carries {gone}:\n{text}"
        );
    }
}

/// The full review's docs findings (TSK27), each pinned where the code is the
/// authority: A-F16 the step verbs' statuses, A-F17 `criterion defer` on a
/// missing follow-up, A-F18 the § 3.2 diagram, D-F18 roles.md, talita's README
/// and hugo's orchestrator.
#[test]
fn docs_match_the_full_review_findings() {
    let root = repo_root();
    let read = |path: &str| {
        fs::read_to_string(root.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
    };
    let commands = read("docs/talita/commands.md");
    let task_model = read("docs/tasks/task-model.md");
    let roles = read("docs/roles/roles.md");
    let readme = read("docs/talita/README.md");
    let orchestrator = read("docs/hugo/orchestrator.md");

    // A-F16: `step add` and `step revise` are the planner's in draft and
    // groomed, the working builder's in executing and remediating. The role
    // alone is not the gate: a builder in `approved` or `code-review` is
    // refused too.
    let add = section_row(&commands, "## step", "`add`").expect("no step `add` row");
    let when = "draft, groomed; executing, remediating (working builder)";
    assert_eq!(cells(add)[4], when, "the step `add` row's When column");
    let revise = section_row(&commands, "## step", "`revise`").expect("no step `revise` row");
    let revise_when = cells(revise)[4];
    assert!(
        revise_when == "same" || revise_when == when,
        "the step `revise` row's When column is {revise_when}"
    );

    // A-F17: a `--follow-up` the project holds no file for is `task.not_found`;
    // only `<TSK>` itself is `input.invalid`.
    let defer =
        section_row(&commands, "## criterion", "`defer`").expect("no criterion `defer` row");
    for expected in [
        "a task it holds no file for is `task.not_found` (3)",
        "`<TSK>` itself is `input.invalid` (2)",
    ] {
        assert!(defer.contains(expected), "{expected} is missing:\n{defer}");
    }

    // A-F18: § 3.2's edges carry the gates of § 3.3, `overlay.clear` on start
    // included, and `criteria.verified` on groom.
    let groom = diagram_edge(&task_model, "draft --> groomed");
    assert!(groom.contains("criteria.verified"), "{groom}");
    let start = diagram_edge(&task_model, "approved --> executing");
    assert!(start.contains("overlay.clear"), "{start}");

    // D-F18: an escalated task resumes into `remediating` too when a finding
    // is open (TM § 3.2, ruling A7).
    let acts = roles
        .lines()
        .find(|line| line.contains("— → `draft`"))
        .expect("roles.md's where-roles-act table");
    assert!(
        acts.contains("`needs-human` → `remediating`"),
        "the planner's row does not name the resume into remediating:\n{acts}"
    );
    assert!(
        roles.contains(
            "the task returns to `executing`, or to `remediating` when a finding is open"
        ),
        "roles.md's order does not name the resume into remediating"
    );

    // D-F18: talita's README leaves the crew as the skill does: the builder's
    // row is left when the reviewer takes the task, and the fix builder's when
    // its job is handed back.
    let crew: Vec<String> = readme
        .lines()
        .filter_map(|line| line.trim().strip_prefix("O->>T: talita crew "))
        .map(|call| {
            call.split_whitespace()
                .take_while(|word| !word.starts_with("--"))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    assert_eq!(
        crew,
        [
            "join orchestrator",
            "join builder-1",
            "join reviewer-1",
            "assign reviewer-1 TSK04",
            "leave builder-1",
            "join builder-2",
            "assign builder-2 TSK04",
            "leave builder-2",
            "assign reviewer-1 TSK04",
        ],
        "the README's crew calls are not the skill's"
    );

    // D-F18: a review is one session for the run, not a fresh session per act:
    // `review.round_owner` (ADR 0017) is what the table's reviewer row holds.
    let flat = |part: &str| part.split_whitespace().collect::<Vec<_>>().join(" ");
    let identity = flat(
        orchestrator
            .split("## Identity")
            .nth(1)
            .and_then(|rest| rest.split("| agent | mints |").next())
            .expect("no `## Identity` section in docs/hugo/orchestrator.md"),
    );
    assert!(
        identity.contains(
            "The reviewer is not per act: one session files every round and gives every verdict \
             for the run"
        ),
        "§ Identity still lists a review as a fresh session per act:\n{identity}"
    );
    assert!(
        !identity.contains("a build job, a fix job, a review"),
        "§ Identity still lists a review as a fresh session per act:\n{identity}"
    );
}

/// The row of the table after `section` whose first cell is `verb`.
fn section_row<'a>(doc: &'a str, section: &str, verb: &str) -> Option<&'a str> {
    let body = doc.split(section).nth(1)?;
    let cell = format!("| {verb} |");
    body.lines()
        .find(|line| line.trim_start().starts_with(&cell))
        .map(str::trim)
}

/// The cells of a markdown table row, trimmed; the outer empties are kept so
/// the indexes are the table's columns plus one.
fn cells(row: &str) -> Vec<&str> {
    row.split('|').map(str::trim).collect()
}

/// The line of § 3.2's diagram that draws `edge`.
fn diagram_edge<'a>(doc: &'a str, edge: &str) -> &'a str {
    doc.lines()
        .find(|line| line.trim_start().starts_with(edge))
        .unwrap_or_else(|| panic!("no `{edge}` edge in the diagram"))
}
