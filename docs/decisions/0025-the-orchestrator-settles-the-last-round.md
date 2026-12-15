# 0025. The orchestrator settles the last review round

- **Status:** ✅ accepted
- **Date:** 2026-12-03
- **Deciders:** coding-crew (the human, 2026-12-03)
- **Amended by:** [0026](0026-four-roles-and-talita-skills.md) — role words: `creator` → `planner`, `runner` → `builder`; the rule is unchanged
- **Amended by:** TSK156 (2026-12-14, the human) — round 1 is the full review; from round 2 the focus is `fixes` (the diff since the last round and its regressions); new low and medium findings outside that diff become items; see the amendment below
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

### Amendment 2026-12-14: rounds after the first review the fixes

TSK137 took all five rounds and TSK142 four; each later round found a new case
beyond the fix it reviewed, and every finding was real (ITM22, TSK156). The
focus rotation on later rounds — `edge-cases`, `security`, `empirical`,
`design` — asked a fresh question of the whole change each time, so the loop
found new low and medium work on code the first full review had already passed.
The human's word of 2026-12-14: round 1 is the full review; from round 2 the
review reads the fixes; a new low or medium finding outside that diff becomes
an item instead of opening another round of work on the task, and a high
finding stays reachable for the reviewer to escalate.

- **Round 1 is the full review.** It keeps the `spec-compliance` focus: the
  reviewer reads the whole change through both CODE and SPEC, every criterion,
  the tests and the gate. Its findings go to remediation as before.
- **From round 2 the focus is `fixes`.** The reviewer reads the diff since the
  last external round — the remediation the previous round asked for — and its
  regressions, not a fresh lens over the whole change. The focus rotation after
  round 1 is retired: `fixes` joins the focus values, and the orchestrator
  names `fixes` for every later external round. A defect in that diff or a
  regression it introduced is a finding as before, at any severity;
  `changes-needed` sends the task to remediation and the next round is `fixes`
  again.
- **New low and medium findings outside that diff become items.** A new low or
  medium defect on code outside the fixes diff — code the earlier review
  already saw and passed — is not opened as a finding and never asks for
  another round of work on the task. The reviewer records it in the round's
  `notes` as an observation, with its severity (`low` or `medium`) and the
  finding's four-line shape (`where`, defect, scenario, fix). This extends the
  orchestrator's item write from `task settle` to a `fixes` round's
  observations: once the follow-up task adds the call, its gate and the journal
  write, the orchestrator raises one item per observation after the round is
  filed, in `task settle`'s item shape — kind `bug`, the title from the
  observation's heading or first line, a body naming the task and the round
  and carrying the severity and text, the `where` as scope, and `item_raised`
  journaled on the task. Until that call lands, the observation stays in the
  round's `notes` and no item is raised. The task does not move and no finding
  opens. The round's verdict is decided by the fixes diff alone: `ok` when the
  fixes and their regressions are sound, even with observations in the notes,
  and `changes-needed` when they are not.
- **A high finding is still the reviewer's to escalate.** A new high defect is
  never turned into an item: the reviewer files it as a finding as before and
  the existing gates stand — `request-changes` while the budget is left, and
  `escalate` once the budget is spent (`W18`, `W18a`), its findings open for
  the human.
- **The repeated-focus warning stays a warning.** Every external round from
  round 2 on has the focus `fixes`, so the round after the first `fixes` round
  repeats the previous external round's focus by design; `round file` raises
  `review.focus_repeated` (decision 20, ADR 0017) on it and on each later
  round. That warning is expected on a `fixes` round; it does not refuse the
  round, and decision 20 stands unchanged.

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
- Later rounds review the fixes and their regressions instead of opening new
  work on code the first full review passed; a task converges.
- Low and medium findings outside the fixes diff keep a record: an item once
  the follow-up adds the orchestrator's call, and the round's `notes` until
  then.

### Negative

- `done` no longer implies every finding was fixed; a settled task's findings
  are closed as items.
- Two new journal kinds, `item_raised` and `settled`.
- The orchestrator writes items, a record the creator owned.
- The items are written before the task, so a failure between the two leaves
  items no finding names. Both writes are under the same lock and the task's
  save is the last step; the window is one file write.
- A task's second and later rounds no longer sweep the whole change: a low or
  medium defect outside a fix's diff waits as an item.
- Once the follow-up adds its call, the orchestrator raises items from
  observations in a fixes round's notes (until then they stay only in the
  round's notes), and a later `fixes` round repeats the previous focus and
  raises the repeated-focus warning by design.

### Follow-up

- The orchestrator skill calls `task settle` at the last round (the next task).
- raul may group a task's settled findings with the items they became.
- Add `fixes` to core's `Focus` (`crates/core/src/task.rs`) and `parse_focus`
  (`crates/talita/src/review.rs`), with tests in
  `crates/core/tests/task_model.rs`, `crates/talita/tests/review.rs` and
  `crates/talita/tests/flow.rs`; the repeated-focus warning stays.
- Add the orchestrator's item write for a `fixes` round's observations in
  `crates/talita/src/review.rs` beside `settle`, the `item_raised` journal
  event in `crates/core/src/activity.rs`, and the command in
  `crates/talita/src/cli.rs` if it is a verb, with tests in
  `crates/talita/tests/review.rs`.
- Update `crates/talita/skills/orchestrator.md`: from round 2 the review brief
  names `FOCUS=fixes`, the diff since the last round and its regressions; raise
  one item per outside-diff low or medium observation and name the items in the
  report; leave high findings to the reviewer's escalation. Update its pinning
  test in `crates/talita/tests/skill.rs`.
- Update `crates/talita/skills/reviewer.md`: round 1 is the full review; from
  round 2 read the diff since the last round and its regressions; record a new
  low or medium finding outside the diff in the round's notes as an item
  observation, not as a finding; file a high finding and escalate as before.
  Update its pinning test in `crates/talita/tests/skill.rs`.
- Update `crates/talita/skills/builder.md` (the focus list),
  `docs/skills/task-review.md` (the focus table and rounds) and
  `docs/hugo/orchestrator.md` (the focus rotation in S3 and Review) with the
  `fixes` rule. The planner skill (`crates/talita/skills/planner.md`) takes the
  items as ordinary items and needs no rule change.
- Update `docs/talita/README.md`: its external round 2 example
  (`talita round file TSK04 --kind external --focus edge-cases --verdict ok`)
  must name the `fixes` focus from round 2 on, not a retired rotation value.
- Update `docs/decisions/0017-review-record.md`: its flag-form external round
  example (`talita round file TSK04 --kind external --focus edge-cases --verdict ok`)
  must name `spec-compliance` for round 1 or `fixes` for a later round, not
  `edge-cases`.
