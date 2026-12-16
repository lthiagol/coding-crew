# 0024. Batches — an ordered package of tasks, run as one

- **Status:** ✅ accepted
- **Date:** 2026-12-02
- **Deciders:** coding-crew (the human, 2026-12-02)
- **Amended by:** [0026](0026-four-roles-and-talita-skills.md) — role words: `creator` → `planner`, `runner` → `builder`; the rule is unchanged
- **Amended by:** TSK155 (2026-12-14, the human) — a stuck batch member is skipped and the batch's independent members run; a started member leaves its batch on the human's word (`batch remove --instructed-by`) once it is stuck, done or released (an in-flight member is refused at removal); the orchestrator drops a removed member's `batch_left` row only when no crew row holds the task, no live claim covers it, and its status is not `executing`, `code-review` or `remediating` — a marked row in flight stays; see the amendment below
- **Amends:** [0007](0007-one-writer.md), [0015](0015-identity.md) — a human (`--role human`) runs `task approve` directly; `planned_by` names the human's actor id.

## Context

Planning ends in a run order: which approved tasks run, and in what order
(the planner skill's § Plan calls a run's tasks a batch). Today that order
lives only in a report to the human. At hugo the human marks the tasks again,
one by one, and orders them with `+`/`-`. The plan is made twice, and the
second time without the dependency checks talita runs.

## Decision

### The record

A **batch** is an ordered list of task ids with an id and a title. It is
written by talita alone, under `coding-crew/batches/BAT01-<slug>.json`.

| field | meaning |
|---|---|
| `id` | `BAT01`, `BAT02`…; never reused |
| `title`, `slug` | as a task's |
| `tasks[]` | task ids, in run order |
| `created`, `updated` | stamps |
| `overlays.cancelled` | `{at, by, reason}`, as a task's overlay |

A batch has no approval and no content of its own: its members carry the
briefs and the gates. Its status is **derived**, never stored; TM § 10a.2
sets the precedence:

| status | when |
|---|---|
| `cancelled` | the overlay is set |
| `done` | every member is done |
| `running` | a member is in flight: approved with a live claim, or executing, code-review or remediating |
| `stuck` | a member is blocked, deferred, cancelled or in `needs-human` |
| `draft` | a member is not approved yet |
| `ready` | every member not done is approved |

The members' task statuses alone decide it, never the runtime record; every
batch matches exactly one row.

### The rules, checked on every write

- **Order.** Every member comes after each member it depends on. A
  dependency outside the batch must be `done`, or in an earlier batch that is
  not cancelled.
- **One open batch.** A task is in at most one batch that is neither done nor
  cancelled.
- **Members.** Draft, groomed or approved tasks may be added; a started, done
  or cancelled task may not. A member that starts stays in the batch, unless
  it is no longer in flight and the human instructs its removal (`batch remove
  --instructed-by`; see the amendment below).

### The verbs

`talita batch create --title`, `batch retitle`, `batch add <BAT> --task
<TSK>… [--after <TSK>]`, `batch remove <BAT> --task <TSK>… [--instructed-by
<human>]`, `batch move <BAT> <TSK> --after <TSK>|--first`, `batch cancel
--reason`, and the reads `batch show`, `batch list`. Writers: a creator, or a
human (`--role human`). A started member's removal carries `--instructed-by
<human>`, the human's word, and is refused while the member is in flight (see
the amendment below). Each write is journaled.

`talita run start --batch <BAT>` starts a run over the batch's members not
done, in its order. The runtime record's queue rows carry the batch id.

### Where it shows

- **hugo** draws a batch as one queue row, `BAT01  <title>  ready · 2 of 5
  done`: an id, a title and a count, never a member's content (the seam rule).
  Marking it queues its members in order; `+`/`-` move it whole. While it
  runs, the row names the member in flight.
- **raul** has a Batches tab: the batches with their ordered members and
  derived status. From it the human creates, retitles and orders batches, and
  approves a member, each act run through talita.
- **The orchestrator** runs the queue as before; a stuck member is skipped
  like a skipped dependent, and the batch's independent members run (see the
  amendment below).

### raul runs talita (amends ADR 0007)

ADR 0007 gives the human "a route to talita" from raul. raul now runs it
from the screen: it calls `talita` with `--role human`, and talita
enforces every rule. raul still writes no file itself. The acts are the batch
writes above and `task approve`; nothing else.

### Amendment 2026-12-14: a run goes on past a stuck batch member

The rule above made a batch member that left the batch `stuck` stop the run: a
member in `needs-human`, or blocked, deferred or cancelled mid-run, stopped the
whole batch and the rest stayed queued. That costs the batch's independent
work: a member the human must rule on can wait while the members that do not
depend on it run. On 2026-12-14 BAT17 lost TSK141 to cancellation (not a
defect) and stayed stuck for good: a started member could not be removed
(`batch.member_status`), so the run had to be restarted with the rest as plain
tasks. The human ruled the same day that a run goes on past a stuck member and
that a started member may leave its batch on the human's word (ITM14, TSK155).

- **A stuck member is skipped, like a skipped dependent.** A batch member in
  `needs-human`, or with a cancelled, blocked or deferred overlay, is not
  claimable: the orchestrator skips it, names it in the report, and runs the
  batch's members that do not depend on it, in order. A member that waits on a
  skipped member is skipped too, and the skip carries down the chain, as it
  does for a dependent whose dependency is stuck. A member cancelled mid-run
  follows the same rule: it cannot come back, and the batch's independent
  members run. None of these stops the run; a blocked agent, a failed gate and
  a builder or reviewer that stops short keep their own rules.
- **The batch still derives `stuck`.** The derived status (§ 10a.2) is
  unchanged: a member in `needs-human`, or with a cancelled, blocked or
  deferred overlay, keeps the batch `stuck` while no member is in flight. The
  status names the members; the run's progress is the runtime record's. A
  stuck member is skipped in the run, not removed from the batch.
- **A started member may leave its batch on the human's word.** `talita batch
  remove <BAT> --task <TSK>… --instructed-by <human>` removes a started member
  once it is no longer in flight; it may leave once it is stuck, done or
  released. An in-flight member — one a crew row holds or a live claim covers
  — is refused (`batch.member_status`) even with the human's word. Without
  `--instructed-by <human>` a started member still stays (`batch.member_status`);
  an unstarted member is removed as before. Any status past `approved`, `done`
  included, may leave on those terms. The human's name is recorded in the
  `batch_removed` journal event's note (`instructed by <human>`), as on the
  other verbs that take the human's word (ADR 0015). The other batch rules
  still run on the resulting batch: a cancelled batch refuses the write
  (`batch.cancelled`), and removing a member that another member still depends
  on is refused `batch.order` unless the dependency is done or in an earlier
  batch that is not cancelled — remove the dependents in the same call, or
  cancel the batch.
- **Removal clears the batch's state.** The human removes a started member once
  it is not in flight — stuck, done or released — and the batch's derived
  status leaves `stuck` when the member was the stuck one; the task record
  stays, only its membership goes. `batch remove` writes the batch file and
  its journal events alone, never the run's runtime record (ADR 0018). In an
  open run the orchestrator, who owns the run's record, drops the removed
  member's marked queue row with `talita queue drop <TSK>` (ADR 0018) only
  when no crew row holds the task, no live claim covers it, and its status is
  not `executing`, `code-review` or `remediating`; a marked row in flight
  stays, and W6 waits on it as any task in flight — done and skipped rows
  included when idle — so the queue keeps no row naming a batch the task has
  left once the row is dropped and the batch row no longer counts it or reads
  `stuck` from it (TM § 10a.4, § 11.2).
  The removed member's row is the exception to ADR 0018's rule that the queue
  keeps every task the run took, held and done included; ADR 0018 and TM § 11.2
  name it. `queue show` and `run show` mark a queued row whose `batch` no
  longer holds the task — the batch is missing or its `tasks[]` no longer lists
  it — `batch_left: true`, computed on read and never stored, so the
  orchestrator learns a member has left without being told; computing the mark
  reads the batch files, and a batch file that does not parse makes both reads
  refuse `store.unreadable` (7) with the `git checkout -- <path>` remedy, rows
  unmarked, as every other batch read. On each pass it drops a marked row with
  `talita queue drop <TSK>` only when no crew row holds the task, no live claim
  covers it, and its status is not `executing`, `code-review` or
  `remediating` — a marked row in flight stays and is waited on as any task in
  flight — before it picks the next task, and names in the run's report any
  removed member whose dropped row was done or skipped. In a stopped run no
  orchestrator owns the record: the closed run's record is left as the run
  stopped it, the reads still mark a `batch_left` row for the human
  (refusing `store.unreadable` if a batch file does not parse), and the next
  `run start` writes a fresh record without it.
  A `needs-human` member may instead be resumed from a planner
  session (`task resume`: `needs-human` → `executing`); the run takes it up as
  any task in flight, in this run while it is open or in the next. A cancelled
  member leaves only by removal: it refuses every event (`task.cancelled`),
  `resume` and `reopen` among them. Neither case needs the run restarted or the
  batch cancelled and replanned.

The alternative — stop the run and lay the batch aside until the human rules —
lost the independent work and forced a restart. Removing a stuck member
automatically would drop a task the human may still resume; only the human's
word takes a started member out of the batch once it is not in flight, and it
clears the batch when the member can go no further. TM § 10a.2–10a.4 and
§ 11.1–11.2, `commands.md`'s `batch` section and `flow.md`'s W4a, W6, W18 and
W24 state the same rule.

### Alternatives considered

| Option | Lost because |
|---|---|
| An epic: a parent task grouping children | a parent is a refinement record (TM § 10); an epic groups by subject, not run order |
| The order as dependencies only | a dependency says what must be done first, not what runs next; two unrelated tasks have no order |
| Store the order in hugo's configuration | the plan would leave the project's folder and skip talita's checks |
| raul writes the batch file itself | two writers of one record (ADR 0007) |

## Consequences

### Positive

- The plan is made once, checked by talita, and run by hugo as written.
- hugo's queue reads as the plan does.
- A stuck batch member does not hold back the batch's independent members; the
  human rules on it while the run goes on.

### Negative

- A seventh tab in raul, and raul depends on `talita` on PATH for its acts.
- Approval can now be given from raul as well as through an agent.
- A batch with a stuck member still derives `stuck` until the member is
  resumed or removed — a `needs-human` member resumes, a cancelled one only
  leaves by removal; while a run is open, the run's progress and the batch's
  status can differ.
- Clearing a started member is the human's act (`--instructed-by`); an in-flight
  member — one a crew row holds or a live claim covers — is refused until it
  is stuck, done or released, and a planner alone cannot remove a started one.

### Follow-up

- `crates/core/src/batch.rs` `check_removable` takes the human's word and
  refuses an in-flight member: `crates/talita` `batch remove --instructed-by
  <human>` allows a started member once it is stuck, done or released, records
  the note and refuses it without the flag (`batch.member_status`); a member a
  crew row holds or a live claim covers is refused even with the flag; a test
  proves each case.
- The orchestrator skill's rule (`crates/talita/skills/orchestrator.md`) takes
  the skip rule in place of "a batch member ... stops the run", drops a
  `batch_left` row from `queue show`/`run show` with `talita queue drop <TSK>`
  on each pass only when no crew row holds the task, no live claim covers it,
  and its status is not `executing`, `code-review` or `remediating` — a marked
  row in flight stays and W6 waits on it as any task in flight — and names a
  dropped removed member in the run's report when it was done or skipped, with
  its pinning test in `crates/talita/tests/skill.rs`.
- The planner skill's `Batches` paragraph (`crates/talita/skills/planner.md`)
  takes `batch remove --instructed-by <human>` for a started member once it is
  stuck, done or released, refuses an in-flight member (a crew row holds it or
  a live claim covers it), and drops "a started member cannot leave" and the
  block-the-task workaround the amendment replaces.
- `talita batch remove` writes the batch file and the journal only; while a run
  is open the orchestrator drops a removed member's marked queue row with
  `talita queue drop <TSK>` (TM § 10a.4, § 11.2) only when no crew row holds
  the task, no live claim covers it, and its status is not `executing`,
  `code-review` or `remediating` — a marked row in flight stays and W6 waits on
  it as any task in flight; done and skipped rows included when idle (ADR 0018
  amended 2026-12-14) — so the record keeps no row naming a batch the task has
  left once dropped and the batch row no longer reads it; a test proves
  `batch remove` leaves `runtime.json` untouched and `queue drop` removes the
  row.
- `talita queue show` and `run show` mark a queue row `batch_left: true` when
  its `batch` id names no batch or a batch whose `tasks[]` no longer lists the
  task, computed on read and never stored; a batch file that does not parse
  makes both reads refuse `store.unreadable` (7), remedy `git checkout --
  <path>`, rows unmarked; a test proves a removed member's row is marked, a
  member still in its batch is not, and an unreadable batch file is refused.
- `docs/hugo/orchestrator.md` and `docs/hugo/screens.md` show the run going on
  past a stuck member and the idle `batch_left` row drop (a marked row in
  flight stays); raul's Batches tab (`docs/tui/screens.md`) offers a started
  member's removal on the human's word once it is not in flight, refusing an
  in-flight member.
