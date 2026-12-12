# Changelog

What each release changes, for the people who install it. The record of how
it was built is in [`DONE.md`](DONE.md).

## Unreleased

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
