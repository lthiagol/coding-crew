# 0025. The orchestrator settles the last review round

- **Status:** ✅ accepted
- **Date:** 2026-12-03
- **Deciders:** coding-crew (the human, 2026-12-03)
- **Amended by:** [0026](0026-four-roles-and-talita-skills.md) — role words: `creator` → `planner`, `runner` → `builder`; the rule is unchanged
- **Amends:** [0017](0017-review-record.md) — the verdict on the round filed is
  its filer's, except at the last round of the budget, which the orchestrator
  settles.

## Context

The review loop converges slowly. TSK24 took seven external rounds and
escalated twice: each fix opened the next round's finding, and the focus
rotation found a fresh angle every round (ITM22). The human's policy for the
batch that follows (2026-12-03):

- within the review budget the crew fixes everything the reviewer finds;
- after the last round, the low and medium findings become items and the run
  goes on;
- a high finding escalates to the human.

talita gives the round's outcome to the reviewer alone: `pass-review`,
`request-changes` and `escalate` are the reviewer's, `review.no_open_findings`
blocks `done`, and no verb lets the orchestrator turn a spent budget's open
findings into follow-ups. The run therefore escalates on every low finding
left at the last round.

## Decision

### `task settle <TSK>`

`code-review` → `done`, the orchestrator's; core's `Event::Settle`.

| Gate | Checks |
|---|---|
| `review.round_left` | the external rounds of `review.max_rounds` are filed |
| `review.round_current` | the latest external round was filed in this `code-review` |
| `review.findings_exist` | at least one finding is open |
| `review.finding_high` | no open finding is `high` |

A refused settle names every failing gate and the call that clears it
(ADR 0014). A round left names the reviewer's verdict or the next round; a high
finding names the reviewer's change request (`request-changes`) while a round is
left, and the escalation once the budget is spent.

### What it writes

For each open finding, in one locked write:

- an **item**: kind `bug`, the title from the finding's heading, a body naming
  the task, the finding, its severity and its text, and the finding's `where`
  as the item's scope;
- the finding closed `fixed`, with resolution `item ITMnn`;
- the journal: one `item_raised` per item, then `settled` on the task.

The task moves to `done` in the same write. No finding is fixed and no code
changes: the items carry the work the round would have asked for.

### Amending 0017 for the last round only

ADR 0017's filing rules give the last round's verdict to the session that
filed it, and its way out is `task escalate` with the findings open. That still
holds for the reviewer. What changes: with the budget spent, an orchestrator
may settle instead, when every open finding is low or medium and at least one
is open. A high finding is the reviewer's to escalate — talita does not decide
a defect's severity for the human.

### Alternatives considered

| Option | Lost because |
|---|---|
| Escalate on every finding left at the last round | the policy: a low finding is a follow-up, not a human's decision |
| Let the reviewer settle | the reviewer files rounds; the run's order and the follow-ups are the orchestrator's |
| Auto-fix the last round's findings | unbounded: the round that was meant to close the task would open another |
| Keep the findings open on the done task | `review.no_open_findings` would refuse the move, and a done task with open findings reads as unfinished work |

## Consequences

### Positive

- A spent budget on low and medium findings no longer stops the run.
- Every follow-up has a record: the finding names its item, the item names its
  finding in its body.
- The high finding stays a human's decision.

### Negative

- `done` no longer implies every finding was fixed; a settled task's findings
  are closed as items.
- Two new journal kinds, `item_raised` and `settled`.
- The orchestrator writes items, a record the creator owned.
- The items are written before the task, so a failure between the two leaves
  items no finding names. Both writes are under the same lock and the task's
  save is the last step; the window is one file write.

### Follow-up

- The orchestrator skill calls `task settle` at the last round (the next task).
- raul may group a task's settled findings with the items they became.
