# 0031. The human holds a run between tasks

- **Status:** ✅ accepted
- **Date:** 2026-12-15
- **Deciders:** coding-crew (proposed by TSK157; accepted by the human, 2026-12-16)
- **Amends:** [0015](0015-identity.md) — the human's direct acts gain `run hold` and `run release`; [0018](0018-runtime-and-journal-writers.md) — the named writers of `runtime.json` gain those two `run` verbs; talita remains its only writer

## Context

The only way to pause a run today is a chat message to the orchestrator. The
message queues behind whatever the orchestrator or its agent is doing, and it
is not in the record. In the BAT01 dogfood on 2026-12-03 (ITM25) the human
sent `stop before TSK64` to the orchestrator's pane; it arrived after the
orchestrator had claimed and started TSK64, so it killed the builder and
released the claim. A hold set before the next pick or dispatch would have
stopped that dispatch with no lost builder.

No verb or runtime field holds a run. Three nearby things do not fit:

- **`run stop`** ends the run: `stamp.runs` becomes `false` and the crew and
  queue are left for a new `run start` to replace. A pause must keep the run
  open — queue, crew, round folder, baselines and claims intact — so the
  same run continues on release.
- **A task overlay** (`blocked`, `deferred`, `cancelled`) is on one task, not
  on the run; it refuses that task's verbs rather than pausing the loop.
- **A chat message** is not in the record and hugo cannot show it.

The record already has the seam for this: `runtime.json` is the flow's record,
read by hugo and written by talita alone (ADR 0007, ADR 0018). ADR 0030 makes
`talita run next` the record's answer to the orchestrator's next action. The
human needs the same answer on their own terms: a field in the record that
the orchestrator checks before each pick and each dispatch, and that hugo
shows and sets.

## Decision

### Two `run` verbs, the human's

| Verb | Who | When | Writes | J |
|---|---|---|---|---|
| `talita run hold --why "<text>"` | the human (`--role human`, no session) | a record with `stamp.runs: true` | `runtime.json`: sets `hold {why, by, at}` | — |
| `talita run release` | the human (`--role human`, no session) | a record with `stamp.runs: true` | `runtime.json`: removes `hold`; no hold: writes nothing | — |

- The human's actor id from `--as` is recorded in `hold.by`, the instant of
  the write in `hold.at`, and the required non-empty `--why` in `hold.why`.
  `run hold` on an already held run replaces the hold with the latest word.
  `run release` on an open run with no hold succeeds and changes nothing:
  `ok`, the record returned, `wrote: []`.
- Any agent role is refused `role.wrong` (5). No new error code is added
  (ADR 0014): no record is `run.absent` (3), a stopped record is
  `status.wrong` (4) naming the stop reason, and an empty `--why` is
  `input.invalid` (2). The refused call writes nothing.
- Both are `run` verbs in ADR 0012's grammar. A `run hold` and a `run release`
  that removes a hold write the runtime record and nothing else: no task file,
  no journal event (ADR 0018 does not journal run verbs), no crew, queue or
  claim change. The record's `updated_at` is stamped and its derived fields
  are recomputed by the same write path as every other `run` write; the result
  is `{"runtime": <record>}`. A `run release` on an open run with no hold is
  the no-op above: it writes nothing, stamps no `updated_at` and recomputes
  nothing.
- Under ADR 0015 and ADR 0018 this is the human's own write: the human calls
  the verb directly, as with overlays and notes, and hugo runs talita for
  them as raul does for its acts (ADR 0024). Talita is still the only writer
  of `runtime.json`.
- The hold is not a lock on talita's other `run` verbs either: `run stop`
  clears `hold` and a later `run start` writes a fresh record with none. The
  orchestrator must not call its own `run` verbs to lift, shed or reset the
  human's hold; a stop and restart over the same tasks to get past it is the
  agent's breach of this ADR's rule (see the runtime field and the
  orchestrator's check below).

### The runtime-record field

The record gains one optional top-level field, `hold`:

```json
"hold": {
  "why": "stop before TSK64",
  "by": "luiz",
  "at": "2026-12-15T09:00:00Z"
}
```

It is absent when the run is not held. It is not part of `stamp`: a held run
still has `stamp.runs: true` and no `stamp.why`; it is open, not stopped.
`run hold` is its writer; the other verbs touch it only as follows:

- `run hold` sets or replaces it;
- `run release` removes it;
- `run stop` removes it with the stop stamp (a stopped run is not held);
- `run start` writes a fresh record with none;
- `run refresh` recomputes the derived fields and leaves the written fields,
  `hold` included, as they are; `run refresh --rebuild` on a record that
  parses is the same refresh, keeping every written field, and moves aside and
  replaces only a record that does not parse, writing a fresh stopped record
  with none.

Those lines are facts about what the verbs do, not a way for an agent to clear
the human's hold: the hold is not a lock on talita's run verbs either. A
`run stop` clears `hold` with the stop stamp, and a later `run start` over
the same tasks writes a fresh record with none. (`run refresh --rebuild`
cannot clear a hold on a readable record: it keeps `hold` as `run refresh`
does, and only an unparseable record, which has none to keep, is replaced by a
fresh stopped one.) Stopping a run and starting it again over the same tasks
to shed a hold is the agent's breach of this ADR's rule; the record shows it
in the stopped run (its stop reason, no `hold`) and the new one (`started_at`,
no `hold`). The orchestrator never calls `run stop` or `run start` for the
hold's sake — to lift, shed or reset it.

No task verb, `queue` verb, `crew` verb or `run show` writes it. `run show`
returns it with the record; its `stale` rule is unchanged. A hold does not
exempt the record from ADR 0018's stale rule: `run hold` and a `run release`
that removes a hold stamp `updated_at` like every record write (a no-op
release writes nothing and stamps nothing), and nothing writes for the hold
itself while it stands, while other verbs — a task verb by any agent, a
`queue` or `crew` verb — still stamp `updated_at` as ADR 0018 says. A held
record with a held lease (a task in `code-review` keeps its claim, ADR 0020)
therefore becomes `stale: true` only when no write lands for longer than the
longest lease the crew holds. A held record with no held lease is still never
stale under that rule. A hold is never a stop reason and does not pause or
clear the `stale` flag.

### The orchestrator's check

The orchestrator reads `talita run show`'s `hold` **before each pick and
before each dispatch**:

- **Before each pick**: before choosing the next task (before reading the
  queue or acting on `run next`'s answer), and again at Pick after any job it
  was waiting on ends.
- **Before each dispatch**: before claiming, starting, opening a tab or
  prompting any agent — the Build job's claim/start/tab/prompt, a takeover,
  a Fix builder, and a reviewer round (including a replacement). The check
  goes immediately before the dispatch's first write or agent start (the
  builder's `claim take` or `task start`, the fix job's `crew assign`, the
  reviewer's `crew assign` or prompt), so a hold that lands while the
  orchestrator was about to dispatch stops it there; no claim is taken and no
  agent is started.

While `hold` is present the orchestrator picks nothing and dispatches
nothing. The hold itself stops nothing: the orchestrator does **not** call
`run stop` because of the hold, and the run stays open. It does not kill,
release, revert or interrupt an agent or claim already working: the current
job and its wait run as usual, and the next pick or dispatch checks again. A
hold does not gate the in-flight task's completion or the skill's own early
stops: `task settle` at the last round (ADR 0025) runs as usual while held,
with the task's hand-back, Pass and commit; and a blocked agent, a red gate it
does not repair, a refused push, a red CI run, a missing project, a failed
batch member, a builder or reviewer that stops short or refuses, or a patch
that does not apply still call `talita run stop --why` with their reason,
clearing the hold with the stop stamp. Such a stop ends the run and leaves it
stopped: the orchestrator reports it and does not call `run start` over the
same tasks to get past the hold — a stop and restart to shed it is that same
breach, shown in the record by the stopped run and the new one. While held
the orchestrator waits at the pick or dispatch boundary — re-reading `run show` — whatever `stale` reads: a stale
held record is no reason to stop the run or to act on `run next`'s `stop
record-stale` while the hold stands. It waits until the hold is released or
the run is stopped; on release it re-checks and continues from the paused
point (Pick, or the dispatch it was about to make) on `run next`'s answer,
which for a record still stale under ADR 0018's rule is `stop record-stale`
as ADR 0030 says (stop the run and ask the human).

The hold gates only the orchestrator's pick and dispatch. It changes no task
status, gate, claim, lease, batch rule or settlement rule: `task block`,
`task approve`, `task settle`, `claim take` and the other verbs still answer
as before, and a planner or the human can keep working on tasks while the run
is held. Nor is it a lock on the run verbs: `run stop` and `run start` still
answer for their own reasons, but the orchestrator does not use them to lift,
shed or reset the hold. A hold never aborts an in-flight task, and a held task
in the gate-red-on-HEAD sense is a different thing (a `held:` note, ADR 0030's
`resume`/`held`).

### Beside `run next`

ADR 0030's `talita run next` is the record's answer to the orchestrator's
next action; the hold is the human's answer to the same question. They do
not contradict each other:

- `run next` and the hold are two answers to "what does the orchestrator do
  next": a present `hold` answers **wait**; with no hold, the orchestrator
  acts on `run next`'s answer. The orchestrator reads the hold from
  `run show` before it calls or acts on `run next`; the hold is not a new
  action or `stop_reason` in ADR 0030's decision table, and it adds no row
  to it.
- A hold does not exempt the record from ADR 0018's stale rule, and a held
  record is not a contradiction. `stamp.runs` stays `true` and the hold adds
  no row to ADR 0030's decision table: `run next` reads the record's facts
  and answers `stop record-stale` when `stale: true`, whatever `hold` says,
  as ADR 0030's table rules. Holding writes the record once; nothing writes
  for the hold itself while it stands, but other verbs still stamp `updated_at`
  as ADR 0018 says, so `updated_at` ages only between writes: a task in
  `code-review` keeps its claim (ADR 0020), the crew holds a two-hour lease,
  and a hold with no write landing for longer than the lease's length makes
  `run show` report `stale: true` with `hold` present. The hold is the human's deliberate pause,
  not a damaged or stuck record, and it is never itself a stop reason: while
  held the orchestrator waits whatever `stale` reads and does not act on
  `stop record-stale`, and once the hold is released `run next` answers as
  the record stands — a record stale then answers `stop record-stale`, as
  ADR 0030 says.
- A hold is not `run stop`: `run next`'s `stop` actions are still the
  record's stops (`run-stopped`, `record-stale`, `empty-queue`, `queue-done`,
  …), and a hold adds none. The orchestrator does not call `run stop` for the
  hold itself or to end it; the skill's own early stops still call it with
  their reason, and that stop clears the hold. A stop-and-restart is no way
  past the hold either: `run stop` clears `hold` and `run start` writes a
  fresh record with none, so nothing in the new record refuses it — the
  orchestrator stopping or starting a run to shed the human's hold is the
  agent's breach of this ADR's rule, shown in the record by the stop and the
  new run. While held, the orchestrator waits at the pick and dispatch
  boundaries without acting on a `pick`, `resume` or `stop` that `run next`
  may answer; a `settle` it answers is the in-flight task's last-round
  settle and is acted on as ADR 0025 says. On release it re-reads and
  continues on the answer of the moment.

This also leaves the decided neighbours untouched: claims and leases (ADR
0020) keep running, ADR 0018's stale rule and ADR 0030's `record-stale`
answer stand, batches (ADR 0024) keep their derived status, and the last-round
settle (ADR 0025) is unchanged and runs while held; the hold only adds the
human's wait at the pick and dispatch boundaries.

### Hugo's key and display

hugo reads the record on every redraw, so a hold set from the key or from a
human's terminal shows at once.

- **Key.** `H` toggles the hold on a live run (`h` stays the audit). The
  footer names it `H hold` when the run is live and unheld, `H release` when
  it is held, and omits it when no run is live (never a key that does
  nothing). A held record counts as held for the key and the footer even when
  `run show` reports `stale: true`. On an unheld run, `H` opens a one-line
  input for `--why`: `enter` runs `talita run hold --why <text>` as the human,
  `esc` cancels, and an
  empty input is not sent. On a held run, `H` runs `talita run release` at
  once. The call runs beside the window as hugo's acts do; a refusal is
  shown on the note as another talita call's is. hugo writes no file itself:
  it calls talita under the human identity (`--role human --as <human>`, as
  raul does).
- **Display.** While `stamp.runs` is true and `hold` is present, the title
  line's pill reads `held`, and the stamp at the foot replaces `running since
  <started_at>` with `󰏤 held since <at>: <why>` on `semantic.warn`, the line
  cut with `…` when the pane is narrower than it. The held display wins over
  hugo's stale stamp when the two meet: a held record that `run show` calls
  `stale: true` still shows the `held` pill, the held stamp and the `H
  release` key, not the `not running` pill and `󰏤 not running: the run's
  record is stale`. A held run is still shown open: the crew, queue, round,
  budget and findings stay as the record holds them. On release the stamp
  returns to `󰑮 running since <started_at>`; a record with no hold that `run
  show` calls stale keeps hugo's stale stamp, and a stopped run keeps `󰏤 not
  running: <why>` and is not held.
- **Display reads the record as it stands.** Once a stop clears a hold, hugo
  shows `󰏤 not running: <why>` and no `held` pill; a fresh `run start` shows
  its own `started_at` and no hold. A stop-and-restart is visible in the
  record as the stopped run with its reason and the new run; this ADR's rule,
  not hugo, forbids the orchestrator shedding a hold that way.

## Alternatives considered

| Option | Lost because |
|---|---|
| A chat message to the orchestrator's pane | queues behind the running command (ITM25) and lives in no record; hugo cannot show or set it |
| `run stop` and a later `run start` | ends the run; the queue, crew and round are replaced, there is no resume in place, and a stop-and-restart sheds a held run's hold with no human word — which this ADR rules the agent's breach, not a way to release |
| A task overlay or note | per task, not the run; it refuses task verbs and would make the human mark every queued task |
| A task status or a new core lifecycle event | the hold is the run's, not the task's; it changes no task status and adds no gate to task verbs |
| A hold in hugo's own configuration | hugo cannot read it to the orchestrator, and the flow's record belongs to talita (ADR 0007, ADR 0018) |
| A journal event for the hold | journal events are task moves; run/crew/queue verbs are not journaled (ADR 0018), and hugo reads the runtime record |
| Let an agent lift the hold with its own verbs (`run release`, or `run stop` and `run start`) | the pause is the human's brake; an agent must not lift, shed or hang the human's hold on its own. Talita's gate refuses an agent `run release`; `run stop` clears the hold and `run start` writes none, so the stop-and-restart breach is ruled in this ADR and shown in the record |
| Carry `hold` across `run stop`/`run start`, or refuse the orchestrator's `run` verbs while held | a stopped run is not held and a new run is a fresh record (ADR 0018); `run stop` must still work for the skill's early stops, and the record cannot tell an agent's restart from the human's — the rule and the visible stop and new run are the brake |
| A time-limited hold that expires on its own | needs a timer writer, and the human's reason is not a lease; the human releases it |
| Exempt a held record from the stale rule, or refresh it on a timer | changes ADR 0018's stale rule or adds a timer writer; staleness still reports the last write honestly, and the held display covers a deliberate pause without weakening the rule |

## Consequences

### Positive

- The human can pause a run immediately from hugo without racing the
  orchestrator's pane, and the reason, actor and time are in the record.
- A held run stays open: queue, crew, tasks, claims and round files are
  untouched; release continues the same run.
- The orchestrator, hugo and the CLI share one field and one rule; hugo
  shows why the run is waiting and offers one key to hold or release.
- Talita remains the only writer of `runtime.json`; ADR 0014, ADR 0018, ADR
  0020, ADR 0024, ADR 0025 and ADR 0030 keep their rules.
- A held run keeps ADR 0018's stale rule and ADR 0030's `record-stale`
  answer: the record's last write still ages while held (other task verbs
  stamp `updated_at` as usual), `run show` reports stale honestly, and hugo's
  held display wins while the hold stands.
- A stop that clears a hold leaves the stop reason in the record, and a
  stop-and-restart past a hold is the agent's breach, visible as the stopped
  run and the fresh one.

### Negative

- Another written field on the runtime record and two human `run` verbs;
  talita's record writers list and the command reference must say who may
  call them.
- The hold is only as good as the orchestrator's check and its rule: it is
  advisory in the record, not a lock on task verbs or on the orchestrator's
  own run verbs — `run stop` clears it and a `run start` over the same tasks
  writes none — so the skill must check it at each pick and dispatch and must
  not stop and restart a run to shed it; the record shows such a breach as
  the stop and the new run.
- A hold set while a task is in flight lets the current job finish and pauses
  at the next dispatch or pick; the task can sit waiting for its next dispatch
  or pick until the human releases, which the record makes visible.
- A held run with a held lease can report `stale: true` while the human has
  deliberately paused it; the orchestrator must wait anyway while held, and
  `run next` answers `stop record-stale` for a stale record once the hold is
  gone.
- hugo gains a write act (through talita) beyond its reads and start; its
  seam docs and tests must name it.

### Follow-up

- Add the optional `hold` field to `crates/core/src/runtime.rs` (`hold {why,
  by, at}`, absent when none), carried through saves and preserved by `run
  refresh`; a test proves it round-trips and `run refresh` keeps it.
- Add `run hold --why` and `run release` to `crates/talita/src/cli.rs` and
  `src/runtime.rs`, gated to `--role human` (agents `role.wrong`), refusing
  `run.absent`/`status.wrong`/`input.invalid` as above; `run hold` sets and
  `run release` removes `hold`, `run stop` clears it, `run start` writes none,
  `run refresh` keeps it and `run refresh --rebuild` replaces only an
  unparseable record with a fresh stopped one carrying none (`--rebuild` on a
  readable held record is a plain refresh that keeps `hold`); `run hold` and a
  `run release` that removes a hold write `runtime.json` and no journal, and
  `run release` with no hold writes nothing and stamps nothing. Tests in
  `crates/talita/tests/` cover set/replace, release, the no-op, the refusals,
  `updated_at` and the derived fields, no journal, `run stop` clearing the
  hold, the record a stop-and-restart leaves (the stop reason kept, a fresh
  `started_at`, no `hold`), a readable held record kept by `run refresh
  --rebuild`, and a held record with an aged `updated_at` still reporting
  `stale: true` under ADR 0018's rule.
- Add the hold checks to `crates/talita/skills/orchestrator.md` (Pick and
  every dispatch: Build, Fix, Review and takeovers/replacements), with the
  wait while held whatever `stale` reads and the `run next` answer on release,
  leaving the last-round settle and the skill's early stops as they are; the
  skill also rules that the orchestrator never calls `run stop` or `run start`
  for the hold's sake — to lift, shed or reset it — and after an early stop
  that cleared one it reports the stop and does not restart the run over
  those tasks. Pin these rules in
  `crates/talita/tests/skill.rs`, and update
  `docs/talita/flow.md` (W6, W7, W11, W14, W21), `docs/hugo/orchestrator.md`
  (S2 and the dispatch steps), `docs/talita/commands.md` (the `run` section
  and error codes), `docs/tasks/task-model.md` § 11.2 and `docs/roles/roles.md`
  (the human's direct acts) to match.
- Add hugo's `H` key and its inline why input, the `held` title pill and the
  `󰏤 held since <at>: <why>` stamp to `crates/hugo/src/app.rs`, with the held
  display winning over the stale stamp and the `H release` key staying on a
  held stale record, with tests and pinned screens in `crates/hugo/tests/`,
  and document the key and display in `docs/hugo/screens.md` (footer, title
  pill, stamp and cut rule).
