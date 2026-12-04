# 0021. The sessions map — who wrote, and how to resume them

- **Status:** ✅ accepted
- **Date:** 2026-11-30
- **Deciders:** coding-crew (the human, 2026-11-30)
- **Amended by:** [0026](0026-four-roles-and-talita-skills.md) — role words: `creator` → `planner`, `runner` → `builder`; the rule is unchanged

## Context

ADR 0015 records a talita session on the journal's events and on evidence;
ADR 0018 keeps the journal's `by` as the role word and carries the model and
the harness when a call names them. None of those is the harness's own session
id. A talita session (`ses-runner-builder-1-…`) names a working session talita
mints; a harness session (`claude --session-id <id>`, `opencode -s <id>`, …)
names the transcript. Once an agent's tab closes, nothing linked a task or a run
to the transcript that would let a human resume it (TSK15), and the
independence gates had no record of every session that wrote (TSK23, A-F4).

The task file already holds `claimed.by`, `planned_by` and each round's
`session`, but one fact each, for one act. The map is the per-session record.

## Decision

### The map

A task carries `sessions`, a map keyed by the **talita session**. Each entry
is `{actor, role, harness, model, native}`:

| field | rule |
|---|---|
| `actor` | the actor id the session acted as |
| `role` | `creator` · `runner` · `reviewer` · `orchestrator` |
| `harness` | the harness that ran it; empty when the call named none |
| `model` | the model that ran it; empty when the call named none |
| `native` | the harness's own session id; empty when the call named none |

It is **optional on read**: an absent map reads empty, so every task written
before this decision loads unchanged. An empty map is not written, so a task no
agent has written keeps its old shape.

### Who writes it, and when

The **first write of a session on the task** writes the session's entry. It is
written once: a later write by the same session keeps the entry it has. The
creator does not seed it at `task create`; the creator's own first write does.
The map is not one of the frozen sections (`intent`, `scope`, acceptance
criteria — ADR 0013), so an approved task keeps its shape and the map is
written through execution.

### Where the parts come from

The parts are the call's identity, flag over env (ADR 0015):

| part | flag | env |
|---|---|---|
| harness | `--harness` | `TALITA_HARNESS` |
| model | `--model` | `TALITA_MODEL` |
| native id | `--native-session` | `TALITA_NATIVE_SESSION` |

A part the call names none of is an empty string in the entry. **A native id
needs a harness**: a write that names a native id and no harness is
`identity.missing` (5) and writes nothing, because a dispatch without a harness
cannot resume the session. **A session keeps its first native id**: a later
write from the same session that names a different native id is
`identity.conflict` (5) and writes nothing. A write that names none keeps the
entry as it is.

The orchestrator passes the builder's flags when it claims and starts for it
(TSK33, D-F13). Without that, the first write records the orchestrator's
harness, model and native id for the builder's session, and the builder's own
first write is refused `identity.conflict`. That is the intended trap: a
session's identity is written once, and the flow must name it right the first
time.

### The journal

A call's journal events carry `native`, the harness's own session id, beside
the existing `session` (ADR 0018). `by` stays the role word, and a human's
event carries neither `session` nor `native`. The map is the task's record;
the event is the feed's, so a run's start event carries the native id of the
call that started the task, and the audit can find that session.

`run start` itself stays unjournaled: ADR 0018's rule that run, crew and queue
verbs are not journaled stands, and the journal still needs a task id for every
event.

## Consequences

### Positive

- A closed tab loses nothing: a human can find the transcript from the task or
  from the journal.
- The independence gates and the audit have one record of every session that
  wrote, with the harness that can resume it.

### Negative

- A task file grows by one entry per session that writes it.
- A call with the wrong harness, model or native id for its session is refused
  rather than quietly recorded; TSK33 must pass the right flags.

### Follow-up

- TSK23 reads the map for A-F4 and A-F6.
- TSK15 lists a run's agents from the tasks' maps and resumes them by harness.
- raul does not paint the map yet.
