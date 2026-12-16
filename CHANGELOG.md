# Changelog

What each release changes, for the people who install it. The record of how
it was built is in [`DONE.md`](DONE.md).

## Unreleased

## v0.1.13 (2026-12-16)

### Added

- talita: `round file --focus fixes`, for a round that reviews only the fixes.
- hugo learns an opencode model's effort levels and flags a configured level
  the model does not take, before the run.
- raul's Settings edits a dotted TOML key and the values of an inline table.
- raul folds closed work on the Tasks, Batches and Backlog tabs; `f` shows or
  hides it under a sort without groups.
- raul's Backlog sorts with `o` and `O`, filters with `/`, and reads
  `[raul.backlog] sort` and `reverse`, each with a Settings row.

### Changed

- raul leaves a cancelled task out of Path and the Overview counts, whatever its
  status, and a held row on Path says `blocked` or `deferred`.
- The skills review the whole change once; from round 2 a review reads only the
  fixes since the last round and what they broke (ADR 0025).
- raul's Tasks tab opens sorted by status when the configuration names no
  `[raul.tasks] sort`; a new configuration file names none.
- hugo draws an open run's batch as running between its members.
- raul's tests run under `make test-ceiling`.

### Fixed

- talita's journal repair keeps an event of an unknown kind in place instead of
  moving it out (ADR 0018).
- talita refuses `task depend` and `run start --batch` while a batch file is
  unreadable, and refuses `task re-review` while a criterion's evidence failed.
- hugo's rustdoc warnings; the orchestrator doc's failure table.

## v0.1.12 (2026-12-14)

### Added

- hugo runs the crew in rex as well as herdr (ADR 0027). `hugo mux` verbs —
  `check`, `tab open|close`, `agent start|list|get|prompt` — answer in JSON
  for either multiplexer; `[mux] kind = auto|herdr|rex` in the configuration
  picks one, and hugo's sidebar shows and changes it.
- hugo: `agent prompt --until working|blocked|idle`, so a `/clear` is
  confirmed by the agent going idle.
- hugo's orchestrator prompt names the role and the work it runs.
- talita: `evidence run` fills an empty summary itself.
- Core: `CODING_CREW_CEILING_DIRECTORIES` stops project discovery above the
  folders it names, as `GIT_CEILING_DIRECTORIES` does; `make test` sets it, so
  the suite passes with a `coding-crew/` folder above `TMPDIR`.
- Theme: three light presets (light, latte, alucard), their contrast figures
  recomputed by test; a theme file at `~/.config/coding-crew/themes/<name>.toml`
  names the 23 slots as `#rrggbb`, and a malformed one is named with its reason.
- hugo: pi is the third harness (ADR 0028).
- hugo: the audit mode lists a run's agents and resumes their sessions; the
  crew pane lists every role, live, absent or not used; the round section opens
  with the flow and the agent at work.
- hugo: `mux check` names the caller's tab, and the orchestrator closes the
  run's tabs at the stop.
- talita and hugo name the commit they were built from (`talita --version`,
  hugo's header).
- hugo: `mux agent start --agent <name>` waits on rex until opencode runs that
  agent, and the start fails after 30 s on another.
- talita: `round file` refuses an ok round while a criterion is failed, and
  `pass-review` refuses while one is (`review.criteria_not_failed`).

### Changed

- Skills: no skill names herdr; the orchestrator works through `hugo mux`. A
  native id hugo minted at the start is authoritative; after a `/clear` the
  orchestrator waits for the reviewer's moved id.
- Skills: builders and reviewers never run `git stash`, `git reset`,
  `git restore`, `git checkout --` or `git clean` in the project's clone; a
  reviewer checks tests against HEAD in a throwaway worktree.
- Skills, planner: the session file lives in
  `${XDG_STATE_HOME:-~/.local/state}/coding-crew`, not `/tmp`.
- The Bash guard hook matches a forbidden command only where it is a command:
  after a boundary, a prefix word (`sudo`, `env`, `FOO=1`) or inside `$( )`;
  quoted text no longer trips it. It also refuses `git stash`.
- Skills, orchestrator: Preflight goes on when no run exists, and neither
  Preflight nor an early stop touches another orchestrator's run. Resume checks
  the builder in herdr before a takeover, and an earlier builder's job ends
  when its task leaves `executing`. Briefs keep two counters and prompt the
  reviewer each round.
- raul: the Tasks tab names the sort in force.
- Skills: the builder writes REPORT after its hand-back; the orchestrator's
  waits end on the task's status, with a 5-minute REPORT grace.
- Skills: the last-round predicate is stated once per skill and doc; at the
  spent budget a refused reviewer call with no high finding is settled, not
  escalated, and the reviewer replies `last-round` or `refused`.
- talita: the gates hold across edits, reopens and sessions, and bad input is
  refused cleanly; the clock overrides live only in debug builds.
- hugo: a code-review row no agent holds reads `waiting · review` and leaves
  the running tally; a batch reads talita's count, done batches included.
- hugo: after a failed catalogue read the footer offers `s retry`; the start
  names what failed and refuses what will fail; the model picker lists
  opencode's models from `opencode models`.
- raul: a long jump on Path settles in a bounded number of layouts.
- raul: the detail document cuts each line to the pane, so it fits from 3
  columns up.

### Fixed

- hugo: herdr's `done` reads as idle, not gone; under rex, `agent list` shows
  only the agents hugo named.
- talita: `round file` returns `review.focus_repeated` in the top-level
  warnings.
- raul: the Overview counts card keeps its dense form when a task is held; the
  date sort is a total order; a path that does not exist is refused by name.
- raul: a cancelled in-flight task is left out of the live tree and its
  counts; cancelled tasks are marked; a dependency wait is told apart from a
  hold.
- raul: the `claimed:yes` filter means a live claim; the Backlog badge counts
  open items only.
- raul: a list tab names an unreadable file instead of showing "no tasks yet".
- raul: the review state is drawn as the derived doc lists it.
- raul: Settings saves any file and never panics.
- raul finds the project from any path it is given.
- hugo: under rex, an opencode agent at its prompt reads idle though its
  status still says working; an opencode builder no longer starts on the
  default `build` agent and model.
- hugo: `mux tab close` refuses a tab id that reads as a flag.
- talita: a batch write is refused while another batch file is unreadable;
  `settle` titles an item by its finding's defect, not its `where:` line.
- Core: a JSON failure is named by its error code and message, not its opening
  brace.
- raul: the detail border title and notice draw the id raw.

## v0.1.11 (2026-12-04)

### Added

- `talita project migrate` renames the old role words in stored files and the
  flow configuration. Run it once after upgrading.

### Changed

- Four roles, one name each ([ADR 0026](docs/decisions/0026-four-roles-and-talita-skills.md)):
  `planner` replaces `creator`, and `builder` replaces `runner`, with no alias.
  The command line refuses the old words, and stored files holding them are
  refused until `talita project migrate` runs.
- Skills: `talita --skill <role>` serves the four skills. `hugo --skill` is
  gone; hugo starts the orchestrator with `talita --skill orchestrator`.

## v0.1.10 (2026-12-04)

### Added

- `talita task settle <TSK>` ([ADR 0025](docs/decisions/0025-the-orchestrator-settles-the-last-round.md)):
  after the last review round of the budget, with no high finding open, the
  orchestrator turns each open finding into an item and takes the task to
  `done`. A high finding still escalates to the human.
- The orchestrator saves an escalated task's work as a patch beside its
  baseline and restores it when the task resumes, instead of discarding it.

### Changed

- Skills: the reviewer leaves the last round's outcome to the orchestrator,
  and raises a failed criterion as a high finding; the planner splits a task
  per independent item; the builder renews its lease on a long job; the
  orchestrator's review wait covers a round filed with no verdict.

## v0.1.9 (2026-12-03)

### Added

- `make disk` reports the build's disk use: the target dir by profile and
  incremental cache, cargo's registry and git, and the temp folder's space,
  inodes and leftover test folders. `make disk-clean` removes the incremental
  caches and the stale `coding-crew-test.*` / `raul-pty-sweep-*` folders
  (untouched for an hour); `make clean` is still `cargo clean`.

- **Batches** ([ADR 0024](docs/decisions/0024-batches.md)): an ordered package
  of tasks, run as one. Stored in `coding-crew/batches/BATnn-<slug>.json`; its
  status (`draft`, `ready`, `running`, `stuck`, `done`, `cancelled`) is derived
  from its members.
  - talita: `batch create`, `retitle`, `add`, `remove`, `move`, `cancel`,
    `show`, `list`; `run start --batch <BAT>`; `task depend` re-checks a
    batch's order. Six codes: `batch.not_found`, `batch.not_member`,
    `batch.order`, `batch.member_open`, `batch.member_status`,
    `batch.cancelled`.
  - raul: a Batches tab on `6` (Settings moves to `7`). From it the human
    creates, retitles, adds, removes, reorders and approves, each through
    talita.
  - hugo: an open batch is one queue row, marked and moved whole, started
    with `--batch`; while it runs the row names the member in flight.
  - Skills: the planner writes its run order as a batch; the orchestrator
    reports `n of m done` per batch and stops the run when a member leaves
    the batch stuck.
- A human may approve a task in their own name (`--role human`);
  `planned_by` holds the human's actor id (ADR 0024 amends 0015).

### Changed

- `run start` refuses a task named twice (`input.invalid`); it used to drop
  the duplicate.
- A journal event other than a batch event must carry a `task`; every reader
  counts one without as unreadable.

### Fixed

- The tests no longer leak folders into `/tmp` (they once exhausted its
  inodes): `make test` runs in its own temp folder and fails if a test leaves
  anything behind, every test holds its folder in a `tempfile::TempDir`, and
  the width sweep removes its output after a pass.

## Earlier releases

v0.1.0 to v0.1.8 (2026-11-29 to 2026-12-02) predate this file. Their tags are
in git; what each built is in `DONE.md`.
