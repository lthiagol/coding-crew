# 0029. The run owns its files, talita carries the hand-offs, the project names its commands

- **Status:** ✅ accepted
- **Date:** 2026-12-16
- **Deciders:** coding-crew (proposed by TSK171; accepted by the human, 2026-12-16)
- **Amends:** [0011](0011-flow-files.md) — `coding-crew/flow/project.toml` joins the project's flow files, written by talita; [0018](0018-runtime-and-journal-writers.md) — the run record gains the run's tab ids, the reviewer's session and native ids and the baseline's place, written by talita verbs; [0030](0030-run-next-record-answers.md) — its "stays in the skill" table and Context change where they keep native ids, briefs, reports, review files, the round folder or the baseline's place outside the record; the REPORT rules of `crates/talita/skills/orchestrator.md` and `crates/talita/skills/builder.md` — a report is the task's records plus one closing note per job, and no brief, report or review file exists

## Context

A run scatters state and hand-offs over `/tmp` and the round folder, and no one
owns them. The human's nine problems (2026-12-14), each mapped to a decision or
to out-of-scope:

| # | Problem | Answered by |
|---|---|---|
| 1 | Trash with no owner | Scratch; Cleanup by the orchestrator |
| 2 | Hand-offs written twice: talita's records and brief, report and review files the orchestrator polls beside the status | Hand-offs through talita |
| 3 | Builders stopping after REPORT (TSK142) | Hand-offs through talita; the builder skill's REPORT rule |
| 4 | Reviewers filing only a file (dogfood row 35) | A review is its filed round |
| 5 | `/tmp` cleaners deleting run state mid-run (ITM21) | Scratch under `~/.cache/coding-crew/`, not `/tmp` |
| 6 | Unowned scratch builds | Per-task `TMPDIR` |
| 7 | Killed-run leftovers | Run-folders sweep; the orchestrator's gate runs in the task's scratch too |
| 8 | `target/` growth (18 GB) | Project commands: `clean` and `clean_after_run` |
| 9 | Other sessions' temp | Out of scope: deleted by hand |

The neighbours stand: ADR 0002 (the work folder), ADR 0010 (the project
boundary), ADR 0011 (findings live in the task, flow files with the project),
ADR 0018 (talita writes `runtime.json`, written fields come from named verbs),
ADR 0021 (the sessions map; it stays authoritative for the reviewer's native
id and the gates that read it), ADR 0027 (the mux verbs) and ADR 0030 (`talita
run next` answers the next action; this ADR amends its table below). This ADR
gives the run's own files one owner and removes the hand-off copies; where ADR
0030's table keeps native ids, briefs, reports, review files, the round folder
or the baseline's place in the skill, this ADR changes those rows.

## Decision

### Project commands

The project's commands live in `<project>/coding-crew/flow/project.toml`,
written by talita (`project init` writes empty defaults):

```toml
[commands]
gate = ""
clean = ""

[run]
clean_after_run = false
```

`[commands] gate` is the project's gate (the commit's claim, and the gate on
HEAD); `[commands] clean` is the project's clean; `[run] clean_after_run` says
whether the run runs it at the stop. `AGENTS.md` points at `project.toml` as
the place the project's commands are named. **coding-crew never knows what a
command does**: talita stores the string and runs it whole, and never parses,
rewrites or infers its effect. Per-project commands sit with the project
(ADR 0010, ADR 0011); machine policy stays in `~/.config/coding-crew/config.toml`.

### raul's Settings

Settings is one tab with two groups: **this project** above **this machine**.
"this project" is `coding-crew/flow/project.toml`, edited through talita calls
— raul never writes under `coding-crew/` (ADR 0007); "this machine" is
`~/.config/coding-crew/config.toml`, as today. One tab, not a second tab or a
second window: the human sees the project's commands above the machine's
policy.

### Run state in talita

The run's **tab ids**, the **reviewer's session and native ids**, and the
**baseline's place** become fields of the run record (`runtime.json`), written
by talita verbs. **The orchestrator writes no plumbing files**: the tab-id
files, the reviewer's session, native, moved and tab files, and the
baseline-path bookkeeping it keeps by hand are fields of the record, read and
written through talita. The record stays talita's only (ADR 0007, ADR 0018);
the orchestrator calls the verbs. The **task's sessions map (ADR 0021) stays
authoritative for the reviewer's native id** and for the identities the gates
read (`review.independent` reads the map, and a later write naming a different
native id for a session is still refused `identity.conflict`). The runtime
field records only the run's own view — which reviewer session and native id
the run dispatched — and where the two disagree the task's map wins.

### Scratch

The run's scratch lives at
`~/.cache/coding-crew/<project-dir>-<short path hash>/run-<id>/`, created by
`run start`. Each task has its own folder, `TSK…/`, which is passed as every
agent's `TMPDIR` in the start env, for builds, tests and the gate log. **Agents
write scratch only under `TMPDIR`.** The orchestrator's own gate — before a
commit, and on HEAD — runs in the task's scratch too, so a killed run leaves
nothing in `/tmp`. Its `TMPDIR` is a fresh short `g.XXXXXX` leaf made under the
task's scratch with a fixed template (no task id or log name in it); because
the scratch base is still longer than `/tmp/g.XXXXXX`, the ADR records an
exemption from the skill's old `/tmp`-rooted, at-most-13-character TMPDIR pin.
Follow-up 4 changes the skill and its pin test
`the_orchestrator_runs_the_gate_unpiped_and_reads_its_own_exit`
(`crates/talita/tests/skill.rs:2209-2213`). raul's
`a_missing_path_is_refused_by_name` stays green as it is. Scratch is the
run's, under the user's cache, outside the repository and outside `/tmp`.

### Cleanup by the orchestrator

An explicit talita call drops a task's scratch after its commit or cancel — not
while the task waits on the human (escalated, blocked, held) or is left in
flight. At the stop the orchestrator, in order: closes tabs, stops the run
(`talita run stop`), drops the run folder, runs the project's `clean` when
`clean_after_run`, then reports. A failed `clean` is reported and never fails
the run. The next `run start` sweeps run folders that are not live. Cleanup is
the orchestrator's; talita owns the scratch and the record.

### Hand-offs through talita

`talita task brief <TSK> --job k` prints the brief from the task plus the
run's part (the findings to fix, the takeover reason). A **builder's report**
is its steps, evidence, questions, deviations and one closing note per job. A
**reviewer's reasoning** is its findings' descriptions plus the round's notes.
**There are no brief, report or review files**: the records are the hand-off,
and the orchestrator waits on talita's status and the mux state alone.
The REPORT rules of the orchestrator and builder skills are amended to match.

### A review is its filed round

A review is done only when its round is filed in talita: a reviewer that ends
with no round filed is dead and re-prompted, and **nobody files a round for it
from a file** (dogfood row 35). A round file or an OUTFILE is not a round and
changes no status or answer.

### Alternatives considered

| Option | Lost because |
|---|---|
| Keep scratch in `/tmp`, namespaced per run | `/tmp` cleaners still delete run state mid-run (ITM21), killed runs still leave trash there, and the trash has no owner |
| Put project commands in `config.toml` | per-project commands would sit in per-machine policy shared by every project (ADR 0011) |
| Let coding-crew parse or understand a command | the projects name arbitrary commands; a parser would make the tool know what a command does and couple it to each project's build |
| A second Settings tab for `project.toml` | one tab with the project group above the machine group shows both at once; two tabs hide one |
| The orchestrator writes a run-state file for tabs, reviewer ids and the baseline | a second writer beside `runtime.json` (ADR 0007, ADR 0018); the facts belong in the record the readers and verbs already hold |
| Briefs, reports and reviews stay files, with a pointer in talita | hand-offs written twice, the defect itself; a REPORT file invites stopping after it (TSK142) and an OUTFILE invites filing only a file (row 35) |
| Drop a task's scratch on every status change | a revisit, takeover or resume still needs it; dropping is explicit after commit or cancel, never while waiting on the human or in flight |
| Have the orchestrator run `clean` itself on a schedule | coding-crew would choose when a project's clean matters; `clean_after_run` makes the stop the place and the project names the command |

## Consequences

### Positive

- Every file of the run has one owner: project commands in the tree, run state
  in `runtime.json`, scratch under the cache dropped at a known point.
- Hand-offs have one record; talita's status and the mux state tell the
  orchestrator where the job is, so a builder cannot stop after a report file
  and a reviewer cannot file only a file.
- `/tmp` stays clean of the run's files, and a killed run leaves nothing there.
- `target/` growth has a named project command and a stop-time hook.
- Settings shows project and machine policy in one tab; raul edits the project
  file through talita calls.

### Negative

- `runtime.json` gains fields and the run verbs gain writers; the orchestrator
  skill loses its file bookkeeping and must call the verbs for tab, reviewer
  and baseline facts.
- The scratch path depends on the project folder name and a path hash; a cache
  cleaner can still delete scratch, and the run recreates what it needs.
- The gate's scratch-rooted `TMPDIR` is longer than the old `/tmp/g.XXXXXX`
  pin; the skill's pin test is amended. raul's path test stays green as it
  is.
- `clean` runs a command coding-crew does not understand: a slow or wrong
  project `clean` costs at each stop, and a failed clean is only reported.
- The change spans talita, raul, the skills and the docs; until the tasks land,
  today's `/tmp` files and file hand-offs remain.

### Follow-up

Implementation tasks to plan:

1. **`project.toml`**: `project init` writes the empty defaults; a talita read
   exposes the project file and its values; talita is its only writer;
   `AGENTS.md` points at it; tests and `commands.md`, `task-model.md` updates.
2. **raul Settings**: one tab with the "this project" group (`project.toml`,
   edited through talita calls) above "this machine"; `screens.md` and tests.
3. **Run state in `runtime.json`**: tab ids, the reviewer's session and native
   ids and the baseline's place as fields written by talita verbs; the
   orchestrator and builder skills stop writing plumbing files; tests pinning
   the writers and the amended ADR 0018.
4. **Scratch**: `run start` creates
   `~/.cache/coding-crew/<project-dir>-<short path hash>/run-<id>/`; per-task
   `TMPDIR` in each agent's start env; the orchestrator's gate before a commit
   and on HEAD runs in the task's scratch with a fresh `g.XXXXXX` leaf as its
   `TMPDIR` (exempt from the old `/tmp`-rooted, at-most-13-character pin);
   update the skill and its pin test
   `the_orchestrator_runs_the_gate_unpiped_and_reads_its_own_exit`
   (`crates/talita/tests/skill.rs:2209-2213`); tests for the path and env.
5. **Cleanup**: the explicit talita call dropping a task's scratch (refused or
   skipped while escalated, blocked, held or in flight); the stop sequence
   (close tabs, stop the run, drop the run folder, project `clean` when
   `clean_after_run`, report; a failed clean reported, not fatal); the next
   `run start` sweeps non-live run folders; tests.
6. **Hand-offs**: `talita task brief <TSK> --job k` printing the task and run's
   part; the closing note per job; the orchestrator and builder skills'
   amended REPORT rules (steps, evidence, questions, deviations and one closing
   note; findings' descriptions plus round notes); no brief, report or review
   files; skill and doc tests.
7. **Review round rule**: the orchestrator skill and its tests — a reviewer
   that ends with no round filed is dead and re-prompted, and nobody files a
   round for it from a file (row 35).
8. **Docs and gate**: update `commands.md`, `flow.md`, `task-model.md`,
   `screens.md`, the orchestrator and builder skills, and the docs/skill pins;
   `make check`.
