# 0018. The runtime record and the journal — who writes them, and when

- **Status:** ✅ accepted
- **Date:** 2026-11-22
- **Deciders:** coding-crew (the human, 2026-11-22)
- **Amended by:** [0026](0026-four-roles-and-talita-skills.md) — role words: `creator` → `planner`, `runner` → `builder`; the rule is unchanged
- **Amended by:** TSK148 (2026-12-14, the human) — an event of an unknown kind is a pass-through: the reader skips it, and `journal repair` leaves it in place (see the amendment below)
- **Amended by:** TSK155 (2026-12-14, the human) — the orchestrator drops the marked queue row of a batch member the human removed only when no crew row holds the task, no live claim covers it, and its status is not `executing`, `code-review` or `remediating`; a marked row in flight stays; the queue keeps every other task the run took
- **Amended by:** [0029](0029-run-owns-its-files.md) (proposed, 2026-12-16) — the run record gains the run's tab ids, the reviewer's session and native ids and the baseline's place, written by talita verbs; the orchestrator writes no plumbing files

## Context

raul reads the journal (`activity.json`); hugo reads only the runtime record
(`runtime.json`). Nothing writes either (TM § 11.1, § 11.2, § 15;
`TODO.md:204-217`). Both shapes are provisional and "the writer settles
them".

The journal: `{events: [{at, kind, task, by, model?, harness?, session?, note?}]}`,
`task` required, nine kinds (`created … commented`,
`crates/core/src/activity.rs:12-22`). No kind exists for groom, start, a
filed round, finding resolution, resume, reopen or the overlays
(`inv-hugo.md` § 1b). The mock derives events from task history, partly from
notes that start "Approved by" (`mock-data/generate.py:1332-1407`) — a
generator convention, not the model.

The runtime record mixes two kinds of fields (`inv-hugo.md` gap 2):

| Derivable from the task files | Known only to the run |
|---|---|
| queue `status`, `claimable` | `started_at`, `stamp` |
| `round` (`task`, `stage`, `number`, `earlier`) | crew rows: `role`, `model`, `state` |
| `budget`, `findings`, `severities` | which tasks the run takes, in what order |

hugo trusts `claimable` as given (`inv-hugo.md` § 3). Nothing tells hugo an
agent or the orchestrator died: `stamp.runs` stays `true`.

## Decision

### The journal is a side effect, never a verb

Every task verb that changes a task appends its event in the same locked
write ([ADR 0016](0016-concurrency.md)). There is no `journal append`: a
free journal writer would be the escape hatch ADR 0013 forbids, and an event
nothing happened for. `journal show` reads it.

Kinds, one per act (bold = new; core's enum and raul's reader gain them):

| Kind | Written by |
|---|---|
| `created` | `task create`, `item promote` (note: `from ITM<nn>`) |
| **`groomed`** | `task groom` |
| `approved` | `task approve` (note: `instructed by <human>`, when the flag is given) |
| `claimed` | `claim take` (note on takeover: `took over from <actor>`, only when a holder existed; after `task resume` into `executing` or `task reopen` the claim is released, so the next claim is plain, 2026-11-29) |
| **`released`** | `claim release`, `task cancel` with a live claim, `task resume` into `executing` and `task reopen` with a claim (after their own event, 2026-11-24; not a `resume` into `remediating`, A7) |
| **`started`** | `task start` |
| **`round_filed`** | `round file` (note: `self` or `external n`, focus, verdict) |
| `finding_raised` | `round file` (one per finding), `finding open` |
| **`finding_resolved`** | `finding resolve`, `finding dismiss` (note: fixed or dismissed) |
| `review_requested` | `task finish` |
| **`changes_requested`** | `task request-changes` |
| `remediated` | `task re-review` (note: `after round <n>`; the dated record is `review.re_reviews[]`, [ADR 0017](0017-review-record.md)) |
| `escalated` | `task escalate` |
| `completed` | `task pass-review` |
| **`resumed`** · **`reopened`** | `task resume`, `task reopen` (note: instructed by, reason) |
| **`blocked`** · **`unblocked`** · **`deferred`** · **`undeferred`** · **`cancelled`** | the overlay verbs (note: reason) |
| `commented` | `note add`, `comment add`, `task prioritize` after approval (note: `priority <old> -> <new>`) |

Every event carries `at`, `kind`, `task` and `by`; a call that names
`--model` or `--harness` records them on each of its events, and a note when
the act has one. The model and the harness are optional: an event a call
appends without them carries neither, and an older journal reads unchanged.
An agent's event carries its session (`session`, the acting session of the
call), so a handoff names the agent that made it. A human's event carries no
session (ADR 0015).

Not journaled: content edits (intent, scope, criteria, steps, meta — but for a
post-approval priority change, below), questions, evidence, item moves,
run/crew/queue verbs. The task file is their record; the journal is the feed of
moves. `by` stays the role word (`runner`, `reviewer`, `creator`,
`orchestrator`, `human`); the actor id is in the task file, and the session is
on the event.

talita writes no "Approved by" notes. The generator's convention should move
to journal events.

A priority change is the one meta edit the journal carries. Approval freezes
the task's content, not its place in the run: `task prioritize` works after
approval up to `done`, and appends a note naming the old and new value
(`NOTE-nn`, also returned in the call's result) together with a `commented`
event carrying the same line. Done and cancelled refuse.

### talita owns `runtime.json`; derived fields are always recomputed

talita is the runtime record's only writer, as ADR 0007 asks of every file.

- **Written fields** come from explicit orchestrator verbs: `run start|stop`,
  `crew join|leave|assign|idle|stall`, `queue add|drop`.
- **Derived fields** are recomputed from the task files on **every** talita
  write while a record exists — a task verb by any agent, or a run verb. hugo
  never shows a `claimable` older than the last write.
- **Side effects on crew rows**, where the task verb makes them certain:

| Task verb | Crew row of the acting actor |
|---|---|
| `claim take` | holds the task, `since` now, `executing` |
| `task finish`, `task re-review` | `idle`, keeps the hold |
| `round file` (external) | `idle`, keeps the hold |
| `task pass-review`, `task escalate` | every row holding the task released, `idle` |
| `claim release`, `task cancel`, `task resume`, `task reopen` | rows holding the task released |

The reviewer's `reviewing` state, an orchestrator's `reviewing` state under
`crew assign --review` (2026-11-24), and a remediation builder's hold have no
task verb behind them; the orchestrator sets them with `crew assign`.

Crew rows gain `actor` (optional; hugo ignores it) so a task verb finds the
caller's row.

### How the derived fields are computed

| Field | Rule |
|---|---|
| `queue[].status` | the task file's status |
| `queue[].claimable` | `approved` · no overlay · no live claim · every `depends_on` done — the same core function raul's Claimable uses |
| `round` | present when a crew row holds a task. `task` = that task. `stage` = `external` while a row is `reviewing` it (a reviewer's, or an orchestrator's under `crew assign --review`) or it is `remediating`; else `self`. `number` = external rounds filed + 1 for `external`; `0` for `self` |
| `earlier[]` | the external rounds filed, oldest first; `raised` = findings that round opened |
| `budget` | `spent` = `number` for `external`, external rounds filed for `self`; `total` = `review.max_rounds` |
| `findings`, `severities` | open findings of the task in flight, by severity |

Self rounds never enter `earlier` or `budget` (TM § 4.3: self rounds do not
consume the budget). This settles `inv-hugo.md` gap 7; the generator's
invariant `budget.spent == round.number` holds for `external` only.

The queue keeps every task the run took, held and done included (TM § 11.2),
except the row of a batch member the human removed on their word
(`batch remove --instructed-by`, ADR 0024 amended 2026-12-14): while a run is
open the orchestrator drops that marked row with `queue drop` only when no
crew row holds the task, no live claim covers it, and its status is not
`executing`, `code-review` or `remediating` — done and skipped rows included;
a marked row in flight stays and W6 waits on it as any task in flight. The
pane hides held ones. design-record's "the queue holds unclaimed work"
describes the pane, not the record.

### Staleness

No heartbeat. The record's last write is **its own `updated_at`**, an optional
RFC 3339 field talita stamps on every write of the record. The file's
modification time plays no part: the record lives in the project's folder, so a
clone, a checkout or a copy makes a dead run look fresh. `run show` reports
`stale: true` when the time since `updated_at` passes **the longest lease the
crew holds** — the length of a held task's claim, `lease_expires_at` minus its
`at`. A lease that has already expired still counts: that is the crashed case.
A record with no `updated_at` has no known last write and is never stale; one
whose `updated_at` does not parse is stale, as a claim with a malformed lease
reads expired. A record that holds no lease is not stale either, and with the
default two-hour lease a run that wrote a minute ago never is. The orchestrator
calls
`run stop --why` on every exit it controls. A crashed run stays `runs: true`
until the next `run start`, which refuses (`run.active`) and names `run stop`
as the remedy. Liveness in hugo is later.

### Alternatives considered

| Option | Lost because |
|---|---|
| A `journal append` verb | an unchecked writer; events with no act behind them |
| Journal kinds kept at nine | groom, start, resume, reopen and overlays would be invisible in raul's activity |
| The orchestrator writes `runtime.json` itself | a second writer (ADR 0007); its derived fields would drift from the tasks |
| Derive the whole record on read, no file | hugo reads a file by design, and crew, order and stamp are not in the tasks |
| Recompute derived fields only on run verbs | `claimable` would go stale between orchestrator calls |
| A heartbeat field, renewed by the orchestrator | a write every few seconds, and hugo does not read it yet |

### Settled 2026-11-22

- Settled 2026-11-22: talita owns `runtime.json`: orchestrator verbs for written fields, derived fields recomputed on every write.
- Settled 2026-11-22: Journal kinds: one per lifecycle and review act, as listed above.
- Settled 2026-11-23: The journal's `by` stays the role word, and the actor is
  not recorded. The role and the model are what matter, and the harness is an
  extra: an event carries the model and the harness when the call named them
  (the human's ruling, replacing the line of 2026-11-22 that deferred the
  actor and the session). *Superseded in part 2026-11-27: the session is
  recorded, below.*
- Settled 2026-11-22: Items are not journaled; later.
- Settled 2026-11-22: Dead runs: `run show` reports `stale`, `run start` refuses an active record; a heartbeat is later.
- Settled 2026-11-23: Staleness is measured from the record's `updated_at`
  against the longest lease the crew holds — the lease's length, never its
  remaining time, and a record without the field is never stale — and
  `run start` writes a new record (the human's ruling, replacing the file's
  modification time).
- Settled 2026-11-22: Crew `model` is the model alone; harness and effort stay in the configuration.
- Settled 2026-11-24: `crew assign --review` names the review state for an
  orchestrator's row, so a 2- or 1-agent crew shows its external rounds (O1 Q5).
  The row's state is `reviewing` only by that flag; a builder's row refuses it.
- Settled 2026-11-24: `task resume` and `task reopen` release the task's claim
  and the rows holding it, journaled as `released` (O1 Q8; ADR 0020 amended).
  Settled 2026-11-29 (A7): a `task resume` into `remediating` keeps the claim.
- Settled 2026-11-27: Each event carries the acting agent's session as
  `session`, optional, serialized only when present, like `model` and
  `harness`. A handoff between agents (builder, reviewer, orchestrator) is then
  traced by the agent that made it. `by` stays the role word; no new kind. A
  human's session is not recorded (ADR 0015). Replaces the 2026-11-23 line's
  "the actor is not recorded" for the session.

### Amendment 2026-12-14: an unknown journal kind stays in place

An older talita read a newer kind as damage, so `journal repair` moved a newer
talita's events to `activity.json.bad-<stamp>` (ruled 2026-11-29; superseded).
The human ruled on 2026-12-14 that the older talita keeps them.

- An event whose `kind` is a string this build does not know is a pass-through:
  the reader skips it — it is not in the events read and is not counted
  `unreadable` — and a save carries it through unchanged in its place. An entry
  whose JSON text would not round-trip unchanged through the reader's value
  (duplicate keys, a number or string it would re-spell) counts `unreadable`
  instead, so the write guard refuses the journal.
- `talita journal repair` leaves unknown-kind events in the journal. It moves
  only malformed events (no string `kind`, a known kind that does not read, or
  an entry a rewrite would alter) and non-JSON fragments to
  `activity.json.bad-<stamp>`.
- A new journal kind is still a core enum change; this is what an older reader
  does until it learns the kind.

## Consequences

### Positive

- Both records have one writer, and every fact in them traces to a verb.
- hugo's `claimable` and counts match the task files after every write.
- The journal covers every lifecycle move, so raul's activity is complete.

### Negative

- Every task write also rewrites `runtime.json` while a run exists.
- A journal write that fails after the task file is written refuses the call
  with the task already on disk. The write order
  ([ADR 0016](0016-concurrency.md)) puts the truth first: the journal never
  claims a move that did not happen, and the reverse window — a task written
  with no event — is accepted. It takes a full disk or a vanished permission
  between the two writes.
- New journal kinds are a core enum change; an older reader skips an event of
  an unknown kind without counting it unreadable, and keeps it in place through
  a save. `talita journal repair` leaves it where it is (amended 2026-12-14;
  the 2026-11-29 ruling that moved unknown-kind events to
  `activity.json.bad-<stamp>` is superseded).
- A crash leaves `runs: true` until a human or the next run clears it.

### Follow-up

- TM § 11.1 settles the kinds; § 11.2 settles the derivation rules above.
- `mock-data/generate.py` emits the new kinds and stops deriving `approved`
  from notes.
- The flow skills call the run, crew and queue verbs at the points the
  sequence diagram in `docs/talita/README.md` shows.
