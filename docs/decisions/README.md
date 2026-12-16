# Decision records

One file per decision, `NNNN-short-slug.md`, numbered from `0001`.

## Should this be an ADR?

Four questions. All four must be yes.

| # | Question |
|--:|---|
| 1 | **Hard to reverse?** Would changing it later cost meaningfully? |
| 2 | **Surprising without context?** Will a reader look at the code and wonder *why on earth*? |
| 3 | **A real trade-off?** Were there genuine alternatives, picked for specific reasons? |
| 4 | **Does a reader need the reasoning, or just the decision?** |

Question 4 is the one that separates an ADR from a reference doc. If the decision is
obvious once stated, it belongs in a reference document — a glossary entry, a README
section — not here.

**Fails 1?** It is cheap to reverse: skip the ADR and just reverse it.
**Fails 2?** Nobody will wonder, so there is nothing to record.
**Fails 3?** There was no real alternative, so there is nothing to say beyond "we did the
obvious thing".

## Format

```markdown
# NNNN. <Title>

- **Status:** proposed | accepted | superseded by NNNN
- **Date:** YYYY-MM-DD
- **Deciders:** <who>

## Context
<the forces at play — constraints, evidence>

## Decision
<what we are doing>

## Consequences
### Positive
### Negative
### Follow-up
```

Length is not a virtue — a decision that needs three sections gets three sections. But an
ADR is a *record*, not a breadcrumb: it carries the reasoning and the evidence, because
the reasoning is what survives.

**Say it once.** If a fact belongs to a glossary, a reference doc or the code, the ADR
points at it rather than repeating it. The vocabulary of record is
[docs/vocabulary.md](../vocabulary.md).

## Index

| # | Title | Status |
|---|---|---|
| [0001](0001-naming.md) | Naming — the project, the interfaces, the binaries | ✅ accepted |
| [0002](0002-work-folder.md) | One work folder | ✅ accepted |
| [0003](0003-smaller-tasks.md) | Smaller tasks — one artifact, three kinds | ✅ accepted |
| [0004](0004-lighter-gates.md) | Lighter gates for small tasks | ✅ accepted |
| [0005](0005-roles.md) | Roles — agent roles only | ✅ accepted |
| [0006](0006-evidence.md) | Evidence — commands, exit codes, and derived status | ✅ accepted |
| [0007](0007-one-writer.md) | One writer — talita writes, raul reads | ✅ accepted |
| [0008](0008-session-boundaries.md) | Session boundaries are structural | ✅ accepted |
| [0009](0009-markdown-projection.md) | JSON for agents, markdown for humans — the record and the display | ✅ accepted |
| [0010](0010-project-boundary.md) | A project boundary stops store discovery | ✅ accepted |
| [0011](0011-flow-files.md) | The flow's files live with the project | ✅ accepted |
| [0012](0012-noun-verb-grammar.md) | talita's grammar — noun, then verb | ✅ accepted |
| [0013](0013-intent-verbs.md) | Intent verbs only — no field editing | ✅ accepted |
| [0014](0014-output-and-errors.md) | talita's output and errors — machine first | ✅ accepted |
| [0015](0015-identity.md) | Identity — how actor, role and session reach a call | ✅ accepted |
| [0016](0016-concurrency.md) | Concurrency — one lock, atomic writes, optional revision check | ✅ accepted |
| [0017](0017-review-record.md) | The review record — a round is filed whole | ✅ accepted |
| [0018](0018-runtime-and-journal-writers.md) | The runtime record and the journal — who writes them, and when | ✅ accepted |
| [0019](0019-evidence.md) | Evidence — talita runs the verification | ✅ accepted |
| [0020](0020-claims-and-leases.md) | Claims and leases | ✅ accepted |
| [0021](0021-the-sessions-map.md) | The sessions map — who wrote, and how to resume them | ✅ accepted |
| [0022](0022-unapprove-before-work.md) | Unapprove — an approved task returns to grooming before work starts | ✅ accepted |
| [0023](0023-two-harnesses.md) | Two harnesses — claude and opencode; the third is dropped | ✅ accepted |
| [0024](0024-batches.md) | Batches — an ordered package of tasks, run as one | ✅ accepted |
| [0025](0025-the-orchestrator-settles-the-last-round.md) | The orchestrator settles the last review round | ✅ accepted |
| [0026](0026-four-roles-and-talita-skills.md) | Four roles, one name each; talita serves the skills | ✅ accepted |
| [0027](0027-the-multiplexer.md) | The multiplexer — herdr or rex, behind hugo's mux verbs | ✅ accepted |
| [0028](0028-pi-is-the-third-harness.md) | pi is the third harness | ✅ accepted |
| [0029](0029-run-owns-its-files.md) | The run owns its files, talita carries the hand-offs, the project names its commands | 🟡 proposed |
| [0030](0030-run-next-record-answers.md) | `talita run next` — the record answers the orchestrator's next action | 🟡 proposed |
| [0031](0031-the-human-holds-a-run-between-tasks.md) | The human holds a run between tasks | 🟡 proposed |
