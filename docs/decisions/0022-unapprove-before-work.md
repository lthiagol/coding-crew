# 0022. Unapprove — an approved task returns to grooming before work starts

- **Status:** ✅ accepted
- **Date:** 2026-11-30
- **Deciders:** coding-crew (the human, 2026-11-30)
- **Amended by:** [0026](0026-four-roles-and-talita-skills.md) — role words: `creator` → `planner`, `runner` → `builder`; the rule is unchanged
- **Amends:** [0013](0013-intent-verbs.md)

## Context

ADR 0013 freezes `intent`, `scope` and the acceptance criteria at approval:
from `approved` on, every content verb refuses with `section.frozen` and the
remedy is a child task. The freeze protects the brief a task was approved
against.

It has no way back. A change found after approval but before a runner has
claimed and started the task (DF 16: the full review's D-F13 on TSK14) has only
cancel-and-recreate: a new id, a cancelled task, and dependents repointed by
hand. Nothing has been built at that point, so changing the brief costs no
work; the child-task route is for a change to an approved brief after work has
started.

## Decision

### The verb

`talita task unapprove <TSK> --instructed-by <human> --reason <text>` moves an
`approved` task with no live claim back to `groomed`.

- **Who.** A creator, or a human through its route (ADR 0015). The creator acts
  as `creator` and names the human. `--instructed-by` is required, as it is on
  `resume` and `reopen`; `--reason` is required and non-empty. The human's name
  and the reason are the journal's note.
- **The gate.** `claim.held` — no live claim (ADR 0020). An expired claim does
  not hold the task; the move releases it, as `resume` and `reopen` do. A live
  claim is someone about to start, or starting: the task does not change under
  them.
- **Refused.** On every status but `approved` (`status.wrong`), and on a live
  claim (`claim.held`). A refused move writes nothing (ADR 0018).
- **Writes.** Status `groomed`; `planned_by` cleared; an expired claim removed;
  crew rows holding the task released. The journal appends `groomed`, note
  `instructed by <human>: <reason>`, then `released` when a claim was removed.
- **The journal kind.** No new kind: the task returns to `groomed`, and the
  existing kind already means that. raul paints it as `groomed`; the display of
  the event is out of this decision's scope.

### What the amendment does to the freeze

`approved` is still the status that freezes the brief; `unapprove` does not
edit a frozen section, it leaves the frozen status. The move back to `groomed`
makes `intent`, `scope` and the acceptance criteria writable through their
verbs again, because the freeze is a property of the status. The task must be
approved again — `planned_by` is set anew at that approval — and the gates of
`approve` run again.

Nothing else thaws. The steps, the meta and the overlays are already open by
their own rules. Dependents are untouched: they still depend on this task, and
its ids do not change. Evidence, findings and rounds are past work and stay:
the verb runs before any of them can exist.

### What stays out

A change after work has started stays the child task's: once a runner claims,
a live claim refuses `unapprove` (`claim.held`), and once it starts the status
is `executing` (`status.wrong`); TM § 9's rule stands. raul's and hugo's display of the event is
out of scope.

### Alternatives considered

| Option | Lost because |
|---|---|
| Cancel and recreate, then repoint the dependents | a new id, a cancelled task, and hand edits to every dependent |
| Allow an approved task with a live claim | the runner's brief changes under it before or during the start |
| A `task approve --revoke` flag | two intents in one verb; the noun–verb grammar names each act (ADR 0012) |
| Edit the frozen sections in place | the record of what was approved would be silently rewritten; ADR 0013's freeze exists to prevent exactly that |
| A new journal kind `unapproved` | the task's status is `groomed` and raul would need a new display the scope excludes; the note names the act |

## Consequences

### Positive

- A change before work starts costs no new id and no dependent edits.
- The withdrawal is on the record, with the human and the reason.
- The freeze keeps its meaning: only the status that freezes can thaw the
  brief, and only before a claim starts.

### Negative

- Approval is no longer one-way: a task can cycle `approved` → `groomed` →
  `approved`, and each move is journaled.
- An expired claim is swept by the verb; a runner that comes back after the
  lease lapsed finds the task groomed, not approved.

### Follow-up

- None for raul or hugo: the journal's `groomed` kind and the status already
  display.
