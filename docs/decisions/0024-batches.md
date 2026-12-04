# 0024. Batches — an ordered package of tasks, run as one

- **Status:** ✅ accepted
- **Date:** 2026-12-02
- **Deciders:** coding-crew (the human, 2026-12-02)
- **Amended by:** [0026](0026-four-roles-and-talita-skills.md) — role words: `creator` → `planner`, `runner` → `builder`; the rule is unchanged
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
  or cancelled task may not. A member that starts stays in the batch.

### The verbs

`talita batch create --title`, `batch retitle`, `batch add <BAT> --task
<TSK>… [--after <TSK>]`, `batch remove`, `batch move <BAT> <TSK> --after
<TSK>|--first`, `batch cancel --reason`, and the reads `batch show`, `batch
list`. Writers: a creator, or a human (`--role human`). Each write is
journaled.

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
- **The orchestrator** runs the queue as before; a member that fails stops the
  run, and the rest of the batch stays queued.

### raul runs talita (amends ADR 0007)

ADR 0007 gives the human "a route to talita" from raul. raul now runs it
from the screen: it calls `talita` with `--role human`, and talita
enforces every rule. raul still writes no file itself. The acts are the batch
writes above and `task approve`; nothing else.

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

### Negative

- A seventh tab in raul, and raul depends on `talita` on PATH for its acts.
- Approval can now be given from raul as well as through an agent.
