# Task model

The unit of work in coding-crew. One task, one file, JSON, under the managed
project's own `coding-crew/work/` folder. A task is groomed by a planner
agent with a human, executed by a builder agent, reviewed by a reviewer agent,
and read by a human.

| doc | what it owns |
|---|---|
| [roles/roles.md](../roles/roles.md) | actors, roles, who may write which section, session boundaries |
| [tasks/smaller-tasks.md](smaller-tasks.md) | the work that is not a task yet (`ITM01`) |
| [vocabulary.md](../vocabulary.md) | the names of record |
| [decisions/](../decisions/) | why each choice was made |

The code is `crates/core` (`task.rs`, `lifecycle.rs`, `actor.rs`, `store.rs`);
`crates/core/tests/task_model.rs` carries the gates.

## 1. Design constraints

Every rule below traces to a failure the model has to survive. This is the
checklist the domain must satisfy.

| # | Constraint | Why |
|--:|---|---|
| C1 | **One source of truth per fact.** Nothing derived is stored. | A stored value that can be derived is a value that can disagree with the thing it was derived from |
| C2 | **No index file.** The folder *is* the index. | An index drifts from the records it indexes; the folder cannot |
| C3 | **Every field has a writer.** No dead flags. | A flag nothing writes is a flag the reader must still interpret |
| C4 | **Gates and transitions are one step.** | A transition that can be performed without its guards is a transition with no guards |
| C5 | **Every state is reachable and producible.** | A state nothing produces is a state the reader must still render |
| C6 | **One closed enum per concept.** | Three answers to one question in three places is three answers |
| C7 | **Evidence, not assertion.** | A result that matched nothing is not a result |
| C8 | **Evidence is append-only.** | Overwriting evidence erases the record of what was actually run |
| C9 | **The domain is UI-free.** | The two surfaces share the model; neither shells out to the other |
| C10 | **One writer.** talita writes, raul reads. | Two writers to one file is a merge conflict with no referee |
| C11 | **Unknown values are errors.** | A reader that tolerates what it does not know reports a task that is not there |
| C12 | **Material edits after approval are visible.** | An approved task rewritten in place leaves no trail |

## 2. Anatomy

### 2.1 The sections

```
Task
├── identity      id · title · slug · parent · children · created · updated · kind · promoted_from
├── status        status · status_since · overlays · claim · planned_by
├── meta          priority · effort · tags
├── intent        outcome · problem
├── scope         in_scope[] · out_of_scope[]
├── criteria      [AcceptanceCriterion]
├── steps         [Step]
├── review        max_rounds · rounds[] · verdict · findings[]
├── questions     [Question]
├── notes         [Note]
├── depends_on[]
├── sessions      {talita session → SessionEntry}
```

Every section has one owner (see
[roles/roles.md § Ownership by section](../roles/roles.md#ownership-by-section)).
A role may not write another role's section.

### 2.2 The file

```json
{
  "schema_version": 1,
  "id": "TSK01",
  "title": "Add lane filtering to raul",
  "slug": "add-lane-filtering-to-raul",
  "parent": null,
  "children": [],
  "created": "2026-11-13T10:00:00Z",
  "updated": "2026-11-13T12:30:00Z",
  "revision": 4,
  "kind": "task",
  "promoted_from": null,
  "status": "groomed",
  "status_since": "2026-11-13T12:00:00Z",
  "overlays": { "blocked": null, "deferred": null, "cancelled": null },
  "claim": null,
  "planned_by": "s-planner-1",
  "meta": { "priority": "normal", "effort": "M", "tags": [] },
  "intent": { "outcome": "", "problem": "" },
  "scope": { "in_scope": [], "out_of_scope": [] },
  "acceptance_criteria": [
    { "id": "ACCEPT-01", "description": "", "verification": "",
      "status": "pending", "evidence": [], "deferral": null,
      "failure_reason": "" }
  ],
  "steps": [
    { "id": "STP-01", "order": 1, "action": "", "done_when": "", "files": [],
      "status": "pending", "covers": [], "depends_on": [], "deviation": "" }
  ],
  "review": {
    "max_rounds": 5,
    "rounds": [],
    "verdict": null,
    "findings": [],
    "re_reviews": []
  },
  "questions": [],
  "notes": [],
  "depends_on": [],
  "sessions": {
    "ses-builder-builder-1-abcdefghijkl": {
      "actor": "builder-1",
      "role": "builder",
      "harness": "opencode",
      "model": "opencode-go/deepseek-v4.1-flash",
      "native": "ses_abcdefghijkl"
    }
  }
}
```

### 2.3 Fields

| field | type | meaning |
|---|---|---|
| `schema_version` | `u32` | the shape of this file. Currently `1` |
| `id` | string | `TSK01`, child `TSK03.1` |
| `title` | string | what the task is |
| `slug` | string | the title, lowercased and hyphenated, cut to 200 characters so `<id>-<slug>.json` fits a file name. Drives the file name |
| `parent` | id or null | the task this one refines |
| `children[]` | ids | the tasks this one spawned |
| `created`, `updated` | timestamp | RFC 3339. `updated` moves on every write |
| `revision` | `u32` | a write counter, moved on by every write. A caller that read revision `n` and writes with `--expect-revision n` is refused when the file has moved on ([ADR 0016](../decisions/0016-concurrency.md)). `0` on a file written before the field existed |
| `kind` | `task` \| `bug` \| `feature` | `bug`/`feature` is a **small task**: the step rules do not apply to it. See [smaller-tasks.md](smaller-tasks.md) |
| `promoted_from` | id or null | the smaller task this task became |
| `status` | enum | one canonical status. Never a combined string |
| `status_since` | timestamp | RFC 3339. When the task entered the status it is in. Moves on every status transition; it does not move on any other write. A file written before the field existed falls back to `created` — the wait it names is then a **lower bound**, not the wait |
| `overlays` | three slots | orthogonal to the status. Each slot holds `{reason, by, at}` or null |
| `claim` | object or null | `{by, session, at, lease_expires_at}` — who holds the task and in which session |
| `planned_by` | session, a human's actor id ([ADR 0024](../decisions/0024-batches.md)), or null | the session that approved the task, or the human who did. Used by the review-independence gate |
| `meta.priority` | `urgent` \| `high` \| `normal` \| `low` | |
| `meta.effort` | `S` \| `M` \| `L` | |
| `meta.tags[]` | strings | free |
| `intent.outcome` | string | what must be true when the task is done |
| `intent.problem` | string | why it is worth doing |
| `scope.in_scope[]` | strings | the work |
| `scope.out_of_scope[]` | strings | the work that is explicitly **not** in this task. At least one is required to groom |
| `depends_on[]` | ids | tasks that must be `done` before this one starts |
| `questions[]` | `[Question]` | `{id, question, status, answer, raised_by, raised_at, resolved_by, resolved_at, instructed_by}` |
| `notes[]` | `[Note]` | `{id, author, body, at}` — what the execution learned |
| `sessions` | `{session → SessionEntry}` | each talita session that has written to the task, keyed by the session id. An entry is `{actor, role, harness, model, native}`: the harness's own session id is what resumes the transcript ([ADR 0021](../decisions/0021-the-sessions-map.md)). Optional: absent reads empty and an empty map is not written |

### 2.4 Identifiers

| entity | form | scope |
|---|---|---|
| task | `TSK01`, child `TSK03.1` | project |
| smaller task | `ITM01` | project |
| batch | `BAT01` (§ 10a) | project |
| acceptance criterion | `ACCEPT-01` | task |
| step | `STP-01` | task |
| question | `QST-01` | task |
| finding | `FIND-01` | task |
| comment | `CMT-01` | task |
| note | `NOTE-01` | task |
| review round | `n`, 0.. — `0` is the self pre-screen, and the count the budget carries is of **external** rounds, numbered `1..` | task |

Ids are allocated by **scanning what exists**, never from a count of files: the
highest plain `TSK` number in the folder plus one, zero-padded to two digits.
A deleted task must not hand its id to a new one. Child ids (`TSK03.1`) are
not plain numbers and are skipped by the scan.

### 2.5 Mutability

| Section | Mutability | Written by |
|---|---|---|
| `intent`, `scope`, `acceptance_criteria` | **Frozen at approval.** A change ⇒ a child task | planner, pre-approval |
| `acceptance_criteria[].evidence` | Append-only | builder |
| `acceptance_criteria[].status` | Derived from the latest evidence; the stored value mirrors it | builder (mirrors), domain (derives) |
| `steps` | Mutable, always. A different path is recorded, not hidden | builder |
| `status`, `status_since` | Written by transitions only | domain |
| `claim` | Written by the claim operations: `take`, `renew`, `release` (§ 3.6) | builder |
| `review` | Append-only for rounds and findings; `verdict` moves | reviewer; the builder files its self round in `executing` and `remediating` ([ADR 0017](../decisions/0017-review-record.md)) |
| `notes` | Append-only | any role |
| `sessions` | Written once per session, by that session's first write on the task ([ADR 0021](../decisions/0021-the-sessions-map.md)) | any agent in a session |
| `questions` | Append-only. Asked by any role; answered by the planner (ruling 2026-11-23) | any role asks; planner answers |
| `meta` | Mutable. `priority` stays open after approval (not on a done or cancelled task) and is journaled; `effort` and `tags` are pre-approval | planner |
| `overlays` | Mutable, each with a reason, a `by` and an `at` | any actor |

Who writes each section is the ownership table in
[roles.md](../roles/roles.md#ownership-by-section), held as code in
`crates/core/src/ownership.rs`.

## 3. The lifecycle

### 3.1 States

Eight, one canonical status at a time. Overlays are orthogonal and are not
states.

| State | Meaning |
|---|---|
| `draft` | Being written. Intent may be incomplete |
| `groomed` | Outcome, criteria and out-of-scope written; open questions still allowed |
| `approved` | **Locked.** Every criterion covered, every step has a `done_when`. The frozen sections are frozen until unapproved before work starts |
| `executing` | Claimed and being implemented. Steps may be revised |
| `code-review` | Work done, criteria proven or failed with a reason, evidence attached, self-review filed |
| `remediating` | External findings open; being fixed |
| `needs-human` | The autonomous review budget is spent and work is still outstanding. A human decides |
| `done` | Reviewed clean. Terminal until reopened |

`done` is the only terminal state, and it is not final: a planner may reopen it.

### 3.2 Transitions

```mermaid
stateDiagram-v2
    direction TB

    [*] --> draft : create

    draft --> groomed : groom<br/>intent.outcome_present · criteria.present · criteria.verified · scope.out_of_scope_declared
    groomed --> approved : approve<br/>the groom gates · questions.resolved · criteria.covered · steps.done_when_present
    approved --> groomed : unapprove<br/>claim.held · human.instructed
    approved --> executing : start<br/>overlay.clear · task.claimed (claiming session) · dependencies.satisfied
    executing --> code-review : finish<br/>steps.settled · evidence.attached · criteria.proven · self_round.filed · task.claimed
    code-review --> done : pass_review<br/>review.verdict_ok · review.no_open_findings · review.within_budget · review.criteria_not_failed · review.independent · review.round_current · review.round_owner
    code-review --> done : settle<br/>review.round_left · review.round_current · review.findings_exist · review.finding_high
    code-review --> remediating : request_changes<br/>review.verdict_changes_needed · review.findings_exist · review.budget_left · review.independent · review.round_current · review.round_owner
    remediating --> code-review : re_review<br/>review.findings_closed · remediation.session_distinct
    code-review --> needs-human : escalate<br/>review.verdict_changes_needed · review.budget_exhausted · review.independent · review.round_current · review.round_owner
    needs-human --> executing : resume_work<br/>human.instructed · no finding open
    needs-human --> remediating : resume_work<br/>human.instructed · findings open
    done --> executing : reopen

    note right of remediating
      The review loop.
      Findings open → remediate →
      findings closed → back to code-review.
    end note

    note right of needs-human
      The budget is spent.
      The task does not review
      itself into completion.
    end note
```

Each edge is labelled with the event and the gates that guard it. The gates are
defined once, in [§ 3.3](#33-gates).

| from → to | event | role | must hold |
|---|---|---|---|
| — → `draft` | create | planner | a title |
| `draft` → `groomed` | `groom` | planner | `intent.outcome` set, ≥1 acceptance criterion, ≥1 `out_of_scope` entry, every criterion with a `verification` |
| `groomed` → `approved` | `approve` | planner, or a human (ADR 0024) | the groom gates again, no open questions, every criterion covered by a step, every step has `done_when` — **the step rules do not apply to a small task** (`kind` `bug` or `feature`) |
| `approved` → `groomed` | `unapprove` | planner | no live claim; a human instructed it |
| `approved` → `executing` | `start` | builder, claim holder | not blocked or deferred, task claimed in the claiming session, dependencies satisfied |
| `executing` → `code-review` | `finish` | builder, claim holder | all steps settled, every criterion proven, failed with a reason, or deferred; evidence attached to every criterion not deferred, its latest entry filed since the claim was taken; ≥1 `self` round filed since the claim; acting in the claiming session — **a small task has no steps to settle** |
| `code-review` → `done` | `pass_review` | reviewer | verdict `ok`, no open findings, within the external-round budget, the latest external round is current and filed by this session, and this session is neither the planning nor the executing session |
| `code-review` → `done` | `settle` | orchestrator | the external rounds of `max_rounds` are filed, the latest is current, ≥1 finding is open, and every open finding is `low` or `medium` (ADR 0025) |
| `code-review` → `remediating` | `request_changes` | reviewer | verdict `changes-needed`, ≥1 finding opened, budget not exhausted, the latest external round is current and filed by this session, and this session is neither the planning nor the executing session |
| `remediating` → `code-review` | `re_review` | builder | all open findings fixed, and the remediation session differs from the execution session |
| `code-review` → `needs-human` | `escalate` | reviewer | 5 external rounds exhausted and still `changes-needed`, the latest external round is current and filed by this session, and this session is neither the planning nor the executing session |
| `needs-human` → `executing` | `resume_work` | planner | a human instructed it; no finding is open |
| `needs-human` → `remediating` | `resume_work` | planner | a human instructed it; a finding is open (ruling A7, 2026-11-29) |
| `done` → `executing` | `reopen` | planner | a human instructed it |

**A task never completes itself out of repeated review.** After five autonomous
external rounds with work still outstanding, the loop stops and the task
escalates to `needs-human`. The alternative — a sixth round — is the task
grading its own homework.

**The last round is settled, not reopened.** With the budget spent, the
orchestrator may turn the open findings into follow-up items and take the task
to `done` (ADR 0025). A high finding is not settled: it escalates to the human.

**A cancelled task refuses every event, overlays included.** `overlays.cancelled` is terminal
by overlay: there is no un-cancel event, because a cancelled task is a record
of a decision, not a state to be walked back from.

### 3.3 Gates

One table, one definition each. The gates live in `crates/core/src/lifecycle.rs`;
the transitions run them internally, so a transition and its guards cannot be
applied apart. `check()` runs every gate of an event and returns each one that
fails; a refused transition carries that whole list ([ADR 0014](../decisions/0014-output-and-errors.md)).

| Gate | Checks | Applies to |
|---|---|---|
| `intent.outcome_present` | `intent.outcome` is non-empty | `groom`, `approve` |
| `criteria.present` | ≥1 acceptance criterion | `groom`, `approve` |
| `criteria.verified` | every criterion has a non-empty `verification` | `groom`, `approve` |
| `scope.out_of_scope_declared` | ≥1 `scope.out_of_scope` entry | `groom`, `approve` |
| `questions.resolved` | no open question | `approve` |
| `criteria.covered` | every criterion has ≥1 covering step | `approve` |
| `steps.done_when_present` | every step has a non-empty `done_when` | `approve` |
| `task.claimed` | a claim exists and `claim.by` is the acting builder; at `start`, its lease is live; at `start` and `finish`, the acting session is `claim.session` ([ADR 0020](../decisions/0020-claims-and-leases.md)) | `start`, `finish` |
| `dependencies.satisfied` | every `depends_on` task is `done` | `start` |
| `steps.settled` | every step is `done` or `skipped` | `finish` |
| `evidence.attached` | every criterion not deferred carries ≥1 evidence entry, its latest filed at or after the claim's `at` ([ADR 0017](../decisions/0017-review-record.md)) | `finish` |
| `criteria.proven` | every criterion is `passed`, `failed` **with a `failure_reason`**, or `deferred` **with a `deferral`** | `finish` |
| `self_round.filed` | ≥1 round of kind `self` filed at or after the claim's `at` ([ADR 0017](../decisions/0017-review-record.md)) | `finish` |
| `review.verdict_ok` | `review.verdict` is `ok` | `pass_review` |
| `review.verdict_changes_needed` | `review.verdict` is `changes-needed` | `request_changes`, `escalate` |
| `review.no_open_findings` | no open finding | `pass_review` |
| `review.findings_exist` | ≥1 open finding | `request_changes`, `settle` |
| `review.findings_closed` | no open finding | `re_review` |
| `review.within_budget` | external rounds ≤ `max_rounds` | `pass_review` |
| `review.criteria_not_failed` | no criterion's effective status is `failed` (a failed criterion is a high finding, never a pass) | `pass_review` |
| `review.budget_left` | external rounds < `max_rounds` | `request_changes` |
| `review.budget_exhausted` | external rounds ≥ `max_rounds` | `escalate` |
| `review.round_left` | the external rounds of `max_rounds` are filed | `settle` |
| `review.finding_high` | no open finding is `high` | `settle` |
| `review.round_current` | the latest external round was filed at or after the task's `status_since` (its entry into `code-review`) | `pass_review`, `request_changes`, `escalate`, `settle` |
| `review.round_owner` | the acting session is the one that filed the latest external round | `pass_review`, `request_changes`, `escalate` |
| `review.independent` | the acting session is neither `planned_by` nor `claim.session`, and the task's `sessions` map records no write of it as a builder's; all the sessions read are recorded ([ADR 0021](../decisions/0021-the-sessions-map.md)) | `pass_review`, `request_changes`, `escalate` |
| `remediation.session_distinct` | the acting session is not `claim.session`; both are recorded | `re_review` |
| `overlay.reason_present` | a non-empty reason | `block`, `defer`, `cancel` |
| `claim.status` | the task is `approved` (a take) | `claim take`, `claimable` |
| `claim.held` | no live claim (the holder renews its own) | `claim take`, `claimable`; `claim take` in `executing`; `unapprove` |
| `overlay.clear` | no `blocked`, `deferred` or `cancelled` overlay | `claim take`, `claimable`, `start`; `claim take` in `executing` (`blocked` only) |

The claim gates are the operation's, not an edge's: a refused take names each
failing one. See § 3.6.

**The budget is asymmetric on purpose.** `pass_review` accepts exactly
`max_rounds`; `request_changes` needs one round left. So the fifth
`changes-needed` round cannot cycle: the moves left are the reviewer's
`escalate`, or the orchestrator's `settle` when no high finding is open
(ADR 0025).

**Dependencies are checked, not assumed.** `dependencies.satisfied` needs the
store — a check that cannot be performed is a refusal, not a pass.

**Sessions are checked, not assumed.** A session-boundary gate needs both
sessions recorded. A session that is not recorded is a refusal, not a pass.

**A finish's records are its claim's.** A reopen or resume releases the claim
([ADR 0020](../decisions/0020-claims-and-leases.md)), so the next builder takes
a new one after the earlier execution's records; a takeover in `executing`
takes one too. Evidence or a self round stamped before the claim the finish
rests on is an earlier execution's work, and it proves nothing at `finish`.

**The groom gates run again at approval.** Approval freezes the groomed
sections ([ADR 0013](../decisions/0013-intent-verbs.md)), and the content verbs
still write them while the task is groomed: `approve` re-checks the content
gates, so it cannot freeze a task that proves nothing.

### 3.4 Overlays

Overlays ride alongside the status and are not edges on the lifecycle graph.
Any actor may set one; a reason is always required.

| Overlay | Fields | Notes |
|---|---|---|
| `blocked` | `reason`, `by`, `at` | Something outside the task's control stops it. A blocked task can be half-executed |
| `deferred` | `reason`, `by`, `at` | Parked on purpose. Re-openable |
| `cancelled` | `reason`, `by`, `at` | Terminal by overlay. Refuses every transition |

### 3.5 Session boundaries

Four rules, each enforced as a gate:

| Rule | Gate |
|---|---|
| The session that **planned** a task never **reviews** it | `review.independent` |
| The session that **executed** a task never **reviews** it | `review.independent` |
| The session that **built or remediated** a task never **reviews** it | `review.independent` |
| The session that **executed** a task never **remediates** its findings | `remediation.session_distinct` |

The task records the planning session in `planned_by`, or a human's actor id
when a human approved it ([ADR 0024](../decisions/0024-batches.md)); the claim
records the execution session in `claim.session`. A remediation runs in a
builder session apart from the claim's, so the claim cannot name it: the task's
`sessions` map records every session that wrote, with its role
([ADR 0021](../decisions/0021-the-sessions-map.md)), and a session the map
records as a builder's — the execution's or a remediation's — cannot review the
task. A reviewer is ideally a different *model*, not only a different session —
the diversity is what surfaces uncorrelated bugs.

### 3.6 Claims

A claim changes no status, so it is an operation, not an event
([ADR 0020](../decisions/0020-claims-and-leases.md)). Its holder is a builder
in a session; its lease is an RFC 3339 instant.

- **Claimable** (the queue's one rule): `approved`, no `blocked`, `deferred`
  or `cancelled` overlay, every `depends_on` task `done`, and no live claim.
  An expired claim does not hold the task.
- **Live**: the lease has not passed. An empty lease never expires; the
  operation always writes one.

| Operation | Who | Allowed when | Writes |
|---|---|---|---|
| `take` | builder, in a session | claimable; or `executing` with no claim or an expired lease, and no `blocked` overlay (takeover) | `claim {by, session, at, lease_expires_at}`, lease 2 h by default |
| `renew` | the holder: same actor, same session | `approved` or `executing`, claim present | `lease_expires_at` |
| `release` | the holder | `approved` or `executing`; a reason | removes the claim |

- A takeover replaces `by` and `session`. The new session is the execution
  session from then on: it may not remediate, the old one may.
- The holder of an expired claim renews before `start`; `start` refuses an
  expired lease. An expired claim with no taker still belongs to its holder,
  so `finish` checks the holder and session, not the lease. A `finish` by
  anyone else is refused `claim.not_holder` (talita: exit 5, naming the holder),
  not with the gates.
- A claim stays through `code-review`, `remediating` and `done`, and is not
  renewed there.
- `resume` into `executing` and `reopen` remove the claim, whatever its lease,
  and the rows holding the task are released. The task is then taken over, as
  an `executing` task with no claim ([ADR 0020](../decisions/0020-claims-and-leases.md),
  amended 2026-11-24).
- `unapprove` refuses a live claim (`claim.held`) and releases an expired one,
  back to `groomed`. A claim is a builder about to start; the brief does not
  change under it ([ADR 0022](../decisions/0022-unapprove-before-work.md)).
- A `resume` into `remediating` (a finding is open, A7) keeps the claim: it
  names the executing session the remediation must differ from. No builder
  takes a `remediating` task.

## 4. Review

### 4.1 Rounds

Two kinds, and they are not interchangeable.

| kind | who | counts against the budget |
|---|---|---|
| `self` | the builder, on its own work, before handing it over | no |
| `external` | an independent agent, not the executing session | yes |

A `self` round is a **pre-screen**, not the verdict: it catches the obvious
before a second agent spends a round on it. The builder may file a `self`
round, but only a `reviewer` may move the task out of `code-review` — the
`pass_review` and `request_changes` events are reviewer-only.

Each external round carries a `focus`: round 1 is the full review, and from
round 2 the focus is `fixes`, the diff since the last external round and its
regressions (ADR 0025, amended 2026-12-14). Successive external rounds
therefore do not open fresh work on code the first full review passed.

| field | values |
|---|---|
| `n` | the round number |
| `kind` | `self` \| `external` |
| `focus` | `spec-compliance` \| `edge-cases` \| `security` \| `empirical` \| `design` \| `fixes` |
| `reviewer` | who reviewed: the actor id |
| `session` | the session that filed the round, or null on a file written before the field existed ([ADR 0017](../decisions/0017-review-record.md)) |
| `verdict` | `ok` \| `changes-needed` |
| `at` | timestamp |
| `notes` | free text |
| `findings[]` | the finding ids opened in this round |

`review.verdict` is the **latest** round's verdict. It is what the gates read.

`fixes` is the focus of external rounds from 2 on: the reviewer reads the diff
since the last external round and its regressions. A defect in that diff or a
regression is a finding at any severity; findings outside it follow § 4.2.

### 4.2 Findings

| field | values |
|---|---|
| `id` | `FIND-01` |
| `severity` | `low` \| `medium` \| `high` |
| `status` | `open` \| `fixed` \| `dismissed` |
| `description` | what is wrong |
| `created` | timestamp |
| `resolved` | timestamp |
| `resolution` | what was done, or why it was dismissed |
| `comments[]` | `{id, author, body, at}` — the discussion under the finding |

The reviewer opens findings; the builder resolves them. A finding that is
`fixed` records **what** was fixed; a finding that is `dismissed` records **why**
it is not worth fixing. The outcome is written once — the second writer is
refused, because a dismissal that overwrote a fix would erase the record of
the work that was done. A finding the orchestrator settles at the last round is
`fixed` with resolution `item ITMnn`: the work it names became an item
(ADR 0025). A new low or medium finding outside a `fixes` round's diff is not
filed as a finding: it is recorded in the round's `notes` as an observation and
becomes an item once the follow-up adds the orchestrator's item write; until
then it stays in the notes (ADR 0025, amended 2026-12-14). A high finding stays
a finding, and the reviewer's to escalate.

### 4.3 The round budget

`review.max_rounds` is `5` and counts **external** rounds. For an external round
the round in flight counts, so a budget read while a round is open shows that
round spent; at a self stage it counts the external rounds filed. Self-review
is a pre-screen and never consumes the budget ([ADR 0018](../decisions/0018-runtime-and-journal-writers.md)).

Five external rounds with work still outstanding and the task is `needs-human`.
The loop is bounded so that a task cannot be approved by the same kind of
agent indefinitely.

### 4.4 Hand-backs

`review.re_reviews[]` is the dated record of each return to review. `task
re-review` appends one entry in the same write as the move, so a `code-review`
task after an external round shows whether it was remediated, and when.

```json
{ "at": "2026-11-11T17:30Z", "after_round": 1, "by": "runner-02", "session": "session-runner-02-remediation-1" }
```

| field | rule |
|---|---|
| `at` | when the task went back to `code-review` |
| `after_round` | the external round whose findings were worked |
| `by`, `session` | the remediating actor and session. The session is the one `remediation.session_distinct` checks: it differs from `claim.session` |

Append-only: one entry per hand-back, oldest first. Each entry's `at` is the
latest move into `code-review`.

## 5. Evidence

Evidence is attached to a criterion and is the only thing that proves it.

```json
{ "command": "cargo test --workspace", "exit_code": 0, "summary": "10 passed; 0 failed",
  "at": "2026-11-10T12:00Z", "by": "runner-01", "session": "session-runner-01", "manual": false }
```

| rule | detail |
|---|---|
| **Attached, never prose** | `{command, exit_code, summary, at, by, session, manual}` |
| **Append-only** | Re-running appends. It never overwrites |
| **Exit code is the truth** | `exit 0` is a pass; any other exit code is a failure; no exit code at all is `unproven` |
| **Status is derived** | A criterion's status is the outcome of its **latest** evidence: `passed` \| `failed` \| `unproven`. No evidence ⇒ the stored `status` stands (`pending`) |
| **A failure needs a reason** | `failure_reason` is required when a criterion is `failed`; `criteria.proven` refuses a failure without one |
| **A manual override is evidence** | An agent may override a derived status, and the override is recorded as an evidence entry with `manual: true`. A bypass is **explicit debt**, never a silent one. Refused on a criterion a command has passed: the command's proof stands |
| **Evidence is per criterion** | The command proves one thing; it does not prove the next criterion |

A command that printed nothing is summarized by what it did, `exit <code>`, so
`exit 0` with no output reads `passed`.

## 6. Steps and criteria

**Acceptance criteria are the outcomes.** What must be true, and how it is
verified.

| field | meaning |
|---|---|
| `id` | `ACCEPT-01` |
| `description` | what must be true |
| `verification` | a shell command that exits 0 and prints a line when the criterion holds. **Not prose** |
| `status` | derived: `pending` \| `passed` \| `failed` \| `unproven` \| `deferred` |
| `evidence[]` | append-only |
| `deferral` | `{reason, follow_up}` — required when the criterion is deferred |
| `failure_reason` | why it failed, when it did. Cleared when the criterion passes |

**Steps are the actions that get there.**

| field | meaning |
|---|---|
| `id` | `STP-01` |
| `order` | position |
| `action` | what to do |
| `done_when` | **Observable** — how you will know it worked |
| `files[]` | where. A hint, not a contract |
| `status` | `pending` \| `in-progress` \| `done` \| `skipped` \| `failed` |
| `covers[]` | the acceptance criteria ids this step advances |
| `depends_on[]` | other step ids |
| `deviation` | set when the step was done differently than described, with why |

A `failed` step is not settled: `done` is refused on it. It is retried
(`in-progress`, then `done`) or skipped with a deviation.

Steps are **guidance, not a blueprint**. The builder may add, split or drop
steps while executing; what changed goes on the step as `deviation`, where it
stays as part of the record.

The rule of thumb: a criterion is what must be true, a step is one way of
making it true, and `covers[]` is the line between them.

## 7. Scope-down visibility

Partial scope is legitimate. Hidden scope is not.

```json
"deferral": { "reason": "needs an upstream API change", "follow_up": "TSK03" }
```

A deferred criterion does not block completion — `criteria.proven` accepts it —
but it stays visible in raul and on the task. The work that was not done is
recorded, with a reason and a pointer to where it went.

## 8. Notes and questions

**Notes** (`NOTE-nn`) carry what the execution learned — the part that is not a
step and not a finding, but that the next task of the same shape should not
have to rediscover. Any role may write one.

**Questions** (`QST-nn`) carry what is still undecided. An open question blocks
approval (`questions.resolved`); a resolved one keeps its answer and, when a
human decided it, the human's name in `instructed_by`.

## 9. Immutability after approval

Once approved, `intent`, `scope` and the acceptance criteria are **frozen**.
The execution approach stays open: steps, evidence, findings, notes and rounds
keep changing.

**Approval can be withdrawn before work starts.** `task unapprove` moves an
approved task with no live claim back to `groomed`, clears `planned_by` and
makes the frozen sections writable again; the task is approved anew. Once a
builder has claimed and started it, the child task is the only route
([ADR 0022](../decisions/0022-unapprove-before-work.md)).

**Priority is not frozen.** It is the human's run order, so
`task prioritize` changes it after approval while the task is not `done` and
not cancelled, and the change is journaled with the old and new value.

**A refinement is not a silent edit.** It becomes a child task — `TSK03.1` —
with its own brief, criteria, evidence and review. The parent keeps the record
of the intent it was approved against, and the child carries the change.

### 9.1 Why there is no content fingerprint

An obvious alternative is to hash the frozen sections at approval and reject
any later change. We deliberately do not.

| | fingerprint | child task |
|---|---|---|
| What it catches | a silent edit to a frozen section | nothing on its own — it *prevents* the edit by giving it another home |
| What it costs | a digest to compute, store, compare and invalidate; a hash that must be re-derived by every reader, and a plan that a rename or a field reordering can invalidate | a child id in the parent, and a task file |
| What it can tell a reader | "this file was tampered with" | "this is what the task became" — the *refinement*, not the suspicion |
| Failure mode | a false accusation: a task nobody edited is refused because the digest moved | an extra task, which is visible and cheap |

The trail the fingerprint was meant to preserve is carried by the **child-task
path** instead: the parent's frozen sections stay frozen, the change is a
first-class artifact with its own lifecycle, and the link between them is a
pair of ids a human can read. A suspicion is not a trail.

The cost of the choice is stated plainly: an out-of-band edit to a frozen
section is **not detected by the tool**. It is caught by review, and the
child-task path is the sanctioned way to make the change.

## 10. Subtasks

`TSK03.1` is a **full task**: its own status, criteria, steps, evidence,
review and findings. It is not a checklist item on the parent.

| rule | |
|---|---|
| The parent lists the child in `children[]` | |
| The child names the parent in `parent` | |
| Progress is **derived** from the children's statuses | never stored, never aggregated automatically |
| The parent is not blocked by an open child | a refinement is not a debt of the original |

## 10a. Batches

A **batch** is an ordered package of tasks, run as one
([ADR 0024](../decisions/0024-batches.md)): the run order planning ends in,
written down once and checked by talita. It has no approval and no content of
its own; its members carry the briefs and the gates.

### 10a.1 The file

`coding-crew/batches/BAT01-<slug>.json`, one batch per file, written by
talita alone (§ 11).

| field | rule |
|---|---|
| `schema_version` | as a task's |
| `id` | `BAT01`, `BAT02`…; from a scan of `batches/`, never reused |
| `title`, `slug` | as a task's: one line; a retitle renames the file |
| `tasks[]` | task ids, in run order; each once |
| `created`, `updated` | RFC 3339 stamps; `updated` moves on every write |
| `overlays.cancelled` | `{reason, by, at}`, as a task's overlay (§ 3.4). The only overlay a batch takes |

```json
{
  "schema_version": 1,
  "id": "BAT01",
  "title": "The Batches tab",
  "slug": "the-batches-tab",
  "tasks": ["TSK40", "TSK41", "TSK43"],
  "created": "2026-12-02T09:00:00Z",
  "updated": "2026-12-02T09:20:00Z",
  "overlays": {}
}
```

### 10a.2 The derived status

Never stored. Derived from the members' task statuses and overlays and the
batch's overlay alone, never from the runtime record. The first that holds;
every batch matches exactly one:

| status | when |
|---|---|
| `cancelled` | the overlay is set |
| `done` | every member is `done` |
| `running` | a member is in flight: `approved` with a live claim, or `executing`, `code-review` or `remediating` |
| `stuck` | a member is blocked, deferred or cancelled, or in `needs-human` |
| `draft` | a member is `draft` or `groomed` |
| `ready` | every member not done is `approved` |

The rows are total: past the first four, each member not done is `draft`,
`groomed` or unclaimed `approved`, so `draft` or `ready` holds.
Claimability is the queue's, not the status's. A batch with no member is
`draft`, ahead of `done`. The count beside it, `2 of 5 done`, is the
members `done` of `tasks[]`. The rule is core's, so talita, raul and hugo
cannot disagree. The status is the members', not the run's: a stuck member
does not stop a run over the batch, whose independent members go on (§ 10a.4).

### 10a.3 The rules

Checked by talita on every batch write, and by `task depend` on a member of
an open batch. A refused write writes nothing.

| rule | | refusal |
|---|---|---|
| **Order** | every member comes after each member it depends on. A dependency outside the batch must be `done`, or a member of an earlier batch (lower id) that is not cancelled | `batch.order` |
| **One open batch** | a task is a member of at most one batch that is neither done nor cancelled | `batch.member_open` |
| **Members** | `draft`, `groomed` or `approved` tasks may be added; a started, done or cancelled one may not. A started member is removed only once it is stuck, done or released and on the human's word (`--instructed-by <human>`; § 10a.4); an in-flight member is refused | `batch.member_status` |

A cancelled batch refuses every later write (`batch.cancelled`), as a
cancelled task does.

### 10a.4 Members that move on

| member | the batch |
|---|---|
| starts | stays a member; it leaves only on the human's word (`batch remove --instructed-by`; ADR 0024 amended 2026-12-14) and once it is stuck, done or released. An in-flight member — one a crew row holds or a live claim covers — is refused (`batch.member_status`) even with the human's word; without `--instructed-by` it is refused too |
| is removed | leaves the batch once it is stuck, done or released (an in-flight member — one a crew row holds or a live claim covers — is refused at removal); its task record stays. A started member leaves only on the human's word (`--instructed-by <human>`; ADR 0024 amended 2026-12-14). `batch remove` writes the batch file and the journal only (ADR 0018). In an open run the orchestrator drops its marked queue row (`talita queue drop <TSK>`) only when no crew row holds the task, no live claim covers it, and its status is not `executing`, `code-review` or `remediating` — done and skipped rows included; a marked row in flight stays, and W6 waits on it as any task in flight, the exception to the queue's every-task rule (ADR 0018 amended 2026-12-14) — so the queue keeps no row naming a batch the task has left once the row is dropped and the batch row no longer counts it or reads `stuck` from it (§ 11.2). `queue show` and `run show` mark a row whose `batch` no longer holds the task `batch_left: true`, computed on read and never stored; a batch file that does not parse makes both reads refuse `store.unreadable` (7), remedy `git checkout -- <path>`, rows unmarked. The orchestrator drops it on its next pass when idle, and names a removed member in the report when its row was done or skipped. A stopped run's record is left as the run stopped it, and the next `run start` writes a fresh record |
| is done | counts toward `n of m done`; when every member is, the batch is `done` |
| is cancelled, blocked or deferred, or in `needs-human` | stays a member; the batch reads `stuck` once no member is in flight (§ 10a.2), until the overlay clears (`unblock`, `undefer`), a `needs-human` member is resumed (`resume`: `needs-human` → `executing`), or the member is removed. A cancelled member leaves only by removal: `resume` and `reopen` refuse it (`task.cancelled`). An unstarted member is removed freely; a started one needs the human's word (`--instructed-by`) and must not be in flight (a crew row holds it or a live claim covers it) |
| is stuck in a run | the orchestrator skips it like a skipped dependent, names it in the report, and runs the batch's independent members in order; a member that waits on it is skipped in the chain. The batch still reads `stuck`, and the run goes on (ADR 0024 amended 2026-12-14) |

## 11. Storage

```
<project>/coding-crew/work/
  TSK01-<slug>.json     # a task
  ITM01-<slug>.json     # a smaller task — see smaller-tasks.md
<project>/coding-crew/batches/
  BAT01-<slug>.json     # a batch — § 10a
```

One folder holds every work unit. The id prefix says which is which
([ADR 0002](../decisions/0002-work-folder.md)). Batches sit in `batches/`, beside
`work/`: a batch is not a work unit, and in `work/` it would be read as one.
The folder is optional — a project without one has no batches. The rules below
hold for a batch file as for a task file; its ids come from a scan of
`batches/`. No central store: the data
lives in the project it describes, next to the code it is about.

| rule | |
|---|---|
| **One file per artifact** | one task per file |
| **The folder is the index** | there is no summary file and no manifest. Listing is reading the directory |
| **JSON, one object per file** | pretty-printed, one trailing newline |
| **Atomic writes** | the writer writes `<file>.json.tmp`, syncs it, and renames it over the target. A crash leaves the old file intact. The journal and the runtime record follow the same rule |
| **One lock per project** | every write holds `coding-crew/.talita.lock` (`flock`) across its read, check and write. Reads take no lock. A writer waits 10 s, then refuses. The OS frees it if the writer dies ([ADR 0016](../decisions/0016-concurrency.md)) |
| **The file name is `<id>-<slug>.json`** | a rename writes a new file; the writer removes the old one, so one id never has two files. A reader that finds two keeps the higher `revision`; `Store::duplicate_ids` lists the id |
| **Ids come from a scan** | the highest `TSK` number present plus one, taken under the lock. Never `len()+1` |
| **Ids sort by number** | `TSK99` comes before `TSK100`; a child follows its parent. Text order is never used |
| **The reader is tolerant of a broken file** | a file that does not parse is skipped, not fatal — one corrupt file does not hide the folder |

The store is **discovered**, not configured: from any path, walk up until a
`coding-crew` folder appears. `CODING_CREW_CEILING_DIRECTORIES` bounds the
walk: a colon-separated list of folders, as `GIT_CEILING_DIRECTORIES` is. A
folder it names is still checked for a `coding-crew/`; the walk never goes
above it, so a project above the ceiling is not found. Unset or empty means no
ceiling. The nearest-project rule of [ADR 0010](../decisions/0010-project-boundary.md)
is untouched: the ceiling is a second stop above it, for a caller that owns its
search — the tests, whose temp projects sit under whatever a machine happens
to have above its temp folder.

### 11.1 The journal

```
<project>/coding-crew/
  activity.json         # the journal
  work/
    TSK01-<slug>.json   # a task
```

The journal sits beside `work/`, not inside it: the work folder holds one file
per work unit, and a journal in there would be read as a task. It is optional —
a project without one has no journal, not a broken one.

The file is one object with an `events` array, oldest first.

| field | rule |
|---|---|
| `at` | when it happened, RFC 3339 |
| `kind` | one of the kinds below |
| `task` | the task id it happened to — `TSK01`. A batch event names its member here, or carries no `task` when it names none |
| `batch` | optional; the batch id a batch event happened to — `BAT01` (§ 10a) |
| `by` | who did it: the actor's role or kind — `planner`, `builder`, `reviewer`, `human`, `orchestrator` |
| `model` | optional; the model that ran it, when the call named one |
| `harness` | optional; the harness that ran it, when the call named one |
| `session` | optional; the acting agent's session, when the actor is an agent. A human's event carries none (ADR 0015) |
| `native` | optional; the harness's own session id, when the call named one ([ADR 0021](../decisions/0021-the-sessions-map.md)) |
| `note` | optional, one line of free text |

The kinds are settled by [ADR 0018](../decisions/0018-runtime-and-journal-writers.md).
talita writes the journal, as a side effect of each verb.

| kind | what happened |
|---|---|
| `created` | a task was created |
| `groomed` | a planner wrote the task's intent, scope and criteria; or a human sent an approved, unstarted task back to grooming (`unapprove`) |
| `approved` | a task left the human lane and became claimable |
| `claimed` | an agent took a task |
| `released` | a claim was released, or the task cancelled while claimed |
| `started` | the builder began executing the claimed task |
| `round_filed` | a review round was filed, self or external |
| `review_requested` | a builder sent the work to review |
| `finding_raised` | a reviewer raised a finding |
| `finding_resolved` | a builder fixed or dismissed a finding |
| `item_raised` | an item was raised from a finding the orchestrator settled |
| `settled` | the last review round's low and medium findings became items and the task is done |
| `changes_requested` | a reviewer sent the work back with `changes-needed` |
| `remediated` | a builder answered a finding and sent the work back |
| `escalated` | the work needs a human again |
| `completed` | the task is done |
| `resumed` | a `needs-human` task went back to work, instructed by a human |
| `reopened` | a `done` task went back to work |
| `blocked` · `unblocked` | the blocked overlay was set or cleared |
| `deferred` · `undeferred` | the deferred overlay was set or cleared |
| `cancelled` | the cancelled overlay was set |
| `commented` | someone left a note on the task, or a priority changed after approval |
| `batch_created` | a batch was created; no `task` |
| `batch_retitled` | a batch's title changed; no `task` |
| `batch_added` · `batch_removed` | a task joined or left a batch; one event per member, `task` set; a started member's removal carries `instructed by <human>` in the note |
| `batch_moved` | a member moved in the batch's order; `task` set, the note names its new place |
| `batch_cancelled` | the batch's cancelled overlay was set; no `task` |

Each task event names a task and covers a step the lifecycle already has; the
kinds add no state. The `batch_*` kinds name a batch and cover its writes
(§ 10a).

### 11.2 The runtime record

```
<project>/coding-crew/
  activity.json         # the journal
  runtime.json          # the flow's runtime
  work/
    TSK01-<slug>.json   # a task
```

The runtime record sits beside the journal, outside `work/`, for the journal's
reason. talita is its only writer (ADR 0018). Its types live in
`crates/core/src/runtime.rs`, so the writer and the reader share them.

The file is one object.

| field | rule |
|---|---|
| `started_at` | when this run began, RFC 3339 |
| `updated_at` | the record's last write, RFC 3339; absent on a record written before the field |
| `crew` | one entry per agent of the flow |
| `queue` | the run's tasks in queue order: an `id`, a `status`, a `claimable` and `overlays` each, and the `batch` id when the row came from a batch (`run start --batch`), never a task's title, note or intent. A held task and a done one are in it, except the marked row of a batch member the human removed from its batch, which the orchestrator drops (`queue drop`; § 10a.4; ADR 0018 amended 2026-12-14) only when no crew row holds the task, no live claim covers it, and its status is not `executing`, `code-review` or `remediating`; a marked row in flight stays and W6 waits on it as any task in flight; the pane draws the waiting ones, and offers the waiting ones that are `claimable` |
| `round` | the task in flight: the `task`, the `stage` (`self` or `external`), the round's `number`, and `earlier`, the rounds before it on the same task, oldest first |
| `earlier` | each finished round: its `number` and the `raised` findings its review raised, open or since resolved |
| `budget` | the rounds the task in flight has used, as `spent` (the round in flight counts), of its round limit `total` |
| `findings` | the task in flight's open findings, as a count |
| `severities` | the task in flight's open findings by `high`, `medium` and `low`, when the writer holds them; they sum to `findings` |
| `stamp` | whether the automation `runs`, and `why` when it does not |

The flow is sequential: while a task is in flight the builder and the reviewer
both hold it. The builder is `idle` between its rounds, and the reviewer is
`reviewing` while its review runs.

A crew entry:

| field | rule |
|---|---|
| `role` | `orchestrator`, `builder` or `reviewer` |
| `model` | the model the agent runs |
| `actor` | the actor id it acts as in task files, when known. A task verb finds the caller's row by it. hugo does not read it |
| `holds` | the task it holds, or none |
| `since` | when it took it, RFC 3339 |
| `state` | `idle`, `executing`, `reviewing` or `blocked`. A blocked agent holds its task and cannot go on; it is not working |

The crew's size is a **composition**, not a number: the crew is the roles
present. Three agents are one per role and the reviewer reviews; an
orchestrator and a builder, so the orchestrator reviews; the orchestrator
alone, which builds and reviews, so the orchestrator reviews. A record with no
orchestrator has the human reviewing; the configuration cannot produce that
crew, since the orchestrator is always present. Interactive mode has no record:
the agent reviews in a separate session with role reviewer
(`session new --as <agent> --role reviewer`), independence compares sessions,
and the human approves and may reopen (ruled 2026-11-29). The rule is
`runtime::composition`, derived from the roles, and the pane paints it in
words. A crew with more than one agent in a
role has no rule that says who reviews; it is named as what it is, never as
one per role. A held task belongs to the crew, not the queue.

The queue is the run's, not the unclaimed work's alone: a writer lists the
tasks in the order the run takes them, so the pane can show what waits and how
much is done. A mark in hugo lasts the session only; nothing about it reaches the record.

The record mixes two kinds of fields. `started_at`, the `stamp` and the crew
rows are the run's; the queue's `status`, `claimable` and `overlays`, the `round`, the
`budget`, the `findings` and the `severities` are derived from the task files.
talita recomputes the derived fields on every write while the record exists,
a task verb's included, so no `claimable` is older than the last write:

- `queue[].status` is the task file's status; `queue[].claimable` is the
  claim rule of [§ 3.6](#36-claims) applied to it.
- `queue[].overlays` is the task file's overlays, `{}` when none is set.
- `queue[].batch` is written, not derived: `run start --batch` sets it on
  each member's row, and no verb changes it on a surviving row. A row without
  it is a loose task. `batch remove` writes the batch file and the journal only
  (ADR 0018), and refuses an in-flight member — one a crew row holds or a live
  claim covers — at removal time, until it is stuck, done or released; while a
  run is open the orchestrator drops the removed member's marked queue row
  (`talita queue drop <TSK>`) only when no crew row holds the task, no live
  claim covers it, and its status is not `executing`, `code-review` or
  `remediating`; a marked row in flight stays and W6 waits on it as any task
  in flight, so the queue keeps no row naming a batch the task has left once
  the row is dropped (§ 10a.4; ADR 0024 amended 2026-12-14). `queue show` and
  `run show` mark a row whose `batch` no longer lists its task
  `batch_left: true`, computed on read from
  the batch files and never stored; a batch file that does not parse makes
  both reads refuse `store.unreadable` (7), remedy `git checkout -- <path>`,
  rows unmarked. A stopped run's record keeps the row as the run stopped it,
  and the next `run start` writes a fresh record.
- `round` is present while a crew row holds a task: that task, its `stage` —
  `external` while a row is `reviewing` it (a reviewer's, or an orchestrator's
  under `crew assign --review`) or the task is `remediating`, and `self` otherwise — its `number` — the external rounds
  filed plus one for `external`, `0` for `self` — and `earlier`, the external
  rounds filed on it, oldest first, with the findings each raised.
- `budget.spent` is the round in flight's `number` for `external` — the round
  in flight counts — and the external rounds filed for `self`; `total` is the
  task's `review.max_rounds`. Self rounds never consume the budget.
- `findings` and `severities` are the task in flight's open findings.

With no task in flight there is no `round`, the budget is
`{spent: 0, total: 0}`, `findings` is 0 and `severities` is absent. The task in
flight is the first crew row, in crew order, that holds a task.

**Stale.** The record's last write is its `updated_at`, and `run show` reports
the record stale when the time since it passes the longest lease the crew
holds: a held task's claim's `lease_expires_at` minus its `at`. An expired
lease still counts; a record with no `updated_at`, or with no held lease, is
never stale, and one whose `updated_at` does not parse is stale, as a claim's
malformed lease is expired.

The record is optional like the journal: a project without one has no runtime,
not a broken one.

### 11.3 The configuration (provisional)

```
~/.config/coding-crew/
  config.toml           # the flow's configuration
  config.json           # the old shape: not read any more
```

The configuration sits on the tool's side, under `~/.config/coding-crew/`,
because it is policy rather than work. It is **provisional**: the flow has not
written one yet, and the format may change when it does. Its types live in
`crates/core/src/config.rs`, so the writer and the reader share them.

The format is **TOML**, because the configuration is the one file a human
edits, and a comment is how a configuration explains itself. The defaults hugo
writes carry a short note beside each part. The records — the journal and the
runtime record — are machine-written and stay JSON.

The file is one TOML document. When it is absent, hugo or raul writes the
defaults into the home it creates on demand. A configuration that parses is used as it is, and a file that reads but holds what the flow does not run is named with a warning (below). A
configuration that does not parse is named with its error, and the defaults are
shown beside it, so the human sees both what is wrong and what the tool would
use; the file is never replaced. The old `config.json` is not read: when one is
found beside the configuration, hugo says so and converts nothing.

| field | rule |
|---|---|
| `agents` | the crew: one table per role, each with its harness, model and effort |
| `round_limit` | the build-and-fix cycles a task gets: five |
| `order` | the flow's steps, in the order they run |
| `[raul]` | raul's own settings: the palette and the icons |
| `[raul.tasks]` | the order the Tasks tab opens in |

The TOML shape:

```toml
# The build-and-fix cycles a task gets.
round_limit = 5

# The crew: one table per role. The orchestrator is always present; a builder
# and a reviewer are optional. Each names its harness, model and effort.
[agents.orchestrator]
harness = "claude"
model = "claude-opus-5-5"
effort = "medium"

[agents.builder]
harness = "claude"
model = "claude-haiku-5-5"
effort = "high"

[agents.reviewer]
harness = "claude"
model = "claude-opus-5-5"
effort = "medium"

# The order the flow follows: one step per entry, in the order they run.
[[order]]
step = "groom"
role = "planner"
gates = [{ from = "groomed", to = "approved" }]

# raul's own settings: theme is dark, nord, catppuccin, dracula,
# light, latte, alucard or terminal; icons is nerd or unicode.
# raul reads them at startup.
[raul]
theme = "dark"
icons = "nerd"

# The order the Tasks tab opens in: the key it sorts by, and whether it
# runs backwards.
[raul.tasks]
sort = "id"
reverse = false
```

An agent's table is named by its role. The table holds no `name` and no
`role` key:

| table | rule |
|---|---|
| `[agents.orchestrator]` | always present: the orchestrator runs the loop |
| `[agents.builder]` | writes the code; optional |
| `[agents.reviewer]` | reviews the code; optional |

The crew is the roles present. Three tables are one per role, and the reviewer
reviews. Two are the orchestrator and the builder, and the orchestrator
reviews. One is the orchestrator alone, which builds and reviews. Two tables
of one role are unreadable: the file holds one table per role.

A file that reads but holds what the flow does not run is **used as it is and
named**: a warning on hugo's sidebar and on raul's Settings, one line each, on
the warning slot. Two cases:

- a table `[agents.<name>]` whose name is no role of the crew is not read, and
  the warning names the table;
- a crew of roles the flow does not run (the orchestrator and the reviewer, with
  no builder) loads, and the warning names the crew.

Nothing is dropped silently. A file with no orchestrator, or a harness the table
does not hold, is still unreadable.

Each agent table holds:

| field | rule |
|---|---|
| `harness` | the harness it runs in: `claude` · `opencode` · `pi`, the names of the harness table in `crates/core/src/harness.rs` |
| `model` | the model it runs, as its harness names it — `claude-haiku-5-5`, `opencode-go/glm-5.3` |
| `effort` | the effort it runs at, one of its model's levels; absent, it is not yet picked and hugo will not start until it is, unless its model takes none. For a model its harness does not list, it may be any level the harness knows, a typed word, or `""` — none: started with no effort flag |

The harness table holds, for each harness, its program, the agent kind herdr
starts it as, how its models are listed, and how a model and an effort become
the arguments that start it. The levels belong to the model, not the harness,
and come from the same listing: `claude` holds a curated table, with five
levels for Opus, Sonnet and Fable and three for Haiku; `opencode` reads
`opencode api model.list --param types=chat`, whose variants are the levels;
`pi` reads `pi --list-models`, a table whose model ids are `provider/model`
and whose `thinking` column says whether the model thinks: a model that thinks
takes pi's levels, `off` through `max`, and one that does not takes `off`
alone. A model that lists no level takes no effort. Nothing else is a harness.

A file written before the crew was one table per role has an `[[agents]]`
array, each entry naming its `role`. An old role word is refused: `talita project migrate` renames it. The shape still loads.
An older file has one `[harness]` table for all of them and a model that
carries its effort as `#effort`: an agent with no `harness` takes the old
table's `tool`, and the `#effort` is split off into `effort`. Nothing is
rewritten until a save. A save that changes an agent writes the crew as tables,
and keeps the rest of the file as it was.

An order step:

| field | rule |
|---|---|
| `step` | the step's name — `groom`, `build` |
| `role` | the role that does it: `planner`, `builder` or `reviewer` |
| `gates` | the transitions it passes: each a `from` and a `to` status |

raul's table:

| table | field | rule |
|---|---|---|
| `[raul]` | `theme` | the palette: `dark` · `nord` · `catppuccin` · `dracula` · `terminal`; default `dark` |
| `[raul]` | `icons` | the icon set: `nerd` · `unicode`; default `nerd` |
| `[raul.tasks]` | `sort` | the key: `id` · `created` · `updated` · `status` · `priority` · `effort`; default `id` |
| `[raul.tasks]` | `reverse` | `true` · `false`; default `false` |

An absent key, or an absent table, means its default, so a file written before
`[raul]` loads unchanged. A save writes only the values that changed: a file
without `[raul]` is not rewritten to add it. For `theme` and `icons` the order
is a flag, then the environment (`CODING_CREW_ICONS`, icons only), then the
file, then the default.

The defaults are the project's own flow: the builder on `claude-haiku-5-5` at
`high`, the reviewer and the orchestrator on `claude-opus-5-5` at `medium`, all
in the `claude` harness; five build-and-fix cycles; and the order
[roles.md](../roles/roles.md#the-order) records. A test reads that table, and
the two role configs name their agents only: the models are the defaults'
alone, pinned by their own test.

**hugo's picks are the session's.** hugo picks each agent's harness, model and
effort in its sidebar, and its crew-size selector picks which roles the crew
runs. The picks last the session and are never written to this file: the file's
values are the defaults, and raul's Settings edits them. The models offered are
the ones the agent's harness lists, so no pick can name a model that does not
exist. See [hugo's design record](../hugo/design-record.md#ruling-2026-11-22-hugos-picks-are-session-only).

## 12. Derived, never stored

| view | derived from |
|---|---|
| criterion status | the criterion's latest evidence |
| review state | `open-findings` · `pending-review` · `clean` — from the rounds and the findings, by the rule below |
| lanes | the human lane and the agent lane — from the status; the overlays narrow the human lane to Needs you ([screens.md](../tui/screens.md)) (see [vocabulary.md](../vocabulary.md#the-lanes-are-derived)) |
| board views | the lanes, grouped and sorted |
| children progress | the children's own statuses |
| batch status | its members' statuses and overlays and its own overlay — § 10a.2 |
| readiness to claim | would `start` be accepted right now, and if not, which gate refuses it — `overlay.clear` among them, from the claim's own rule (§ 3.3) |
| who reviews | the crew's roles — § 11.2: a reviewer, else the orchestrator, else the human; with no record (interactive mode), the agent in its own reviewer session |

The review state is the first of these that holds, and absent when none does:

- `open-findings`: a finding is open, whatever the status.
- `pending-review`: the task is in `code-review`, and no external round is filed since it entered `code-review`.
- `clean`: the latest external round is filed, and no finding is open.

A task with none of these is not in review.

A stored lane is a lane that can disagree with the status it was derived from.
These are views, and they are recomputed on read.

## 13. Worked examples

`mock-data/coding-crew/work/` holds one task per lifecycle stage, plus the
edge cases. Every fixture satisfies the gates of the phase it is in.

The table names the **role** of a fixture, not its id: the generator renumbers
when it changes, so an id in a doc is a fact that goes stale.

| fixture | what it shows |
|---|---|
| a draft task | title only |
| a blocked task | a `blocked` overlay with a reason, a `by` and an `at` |
| an approved task | criteria covered by steps, every step with a `done_when` |
| an approved task whose dependencies are done | **claimable** — the one thing an agent could take right now |
| an executing task | claimed with a lease, evidence attached, a `deviation` on the step, a note |
| a task with a deferred criterion | the criterion's `status` `deferred`, with a `deferral` and a `follow_up`; the task is `executing` |
| a task in code review | a `self` round (`ok`) then an `external` round (`changes-needed`) with findings still open |
| a task in remediation | a `self` round (`ok`) then an `external` round (`changes-needed`) |
| a task needing a human | five external rounds spent, work still outstanding |
| a done task | verdict `ok`, no open findings |
| a child task | `parent` set, still `draft` |

The fixture graph has no cycles and every `depends_on` points at a task that
exists. Edges may point forwards or backwards in id order: the claim gate is
what makes a wait real. `dependencies.satisfied` requires every dependency to
be `done` before an `approved` task can start, so a task past `approved` waits
only on done work, and the `done` set is closed under its own waits-on edges.
An `approved` task may still wait on unfinished work — that is what holds it.
The approved task whose dependencies are done can be claimed.

`crates/core/tests/mock_data.rs` loads the set and checks that it covers every
phase and keeps every gate.

## 13a. Where the screens are

The TUI's screens are specified in [tui/screens.md](../tui/screens.md): the
window, the tabs, the detail pane, the derived views. The state of the
work is talita's: the tasks, items and batches in `coding-crew/`.

## 14. What this doc is not

| | |
|---|---|
| **Not talita's command surface** | that is [talita/commands.md](../talita/commands.md) |
| **Not raul's screens** | the tabs, the columns and the key bindings are not defined yet |
| **Not the smaller-task model** | that is [smaller-tasks.md](smaller-tasks.md) |
| **Not the role model** | that is [roles/roles.md](../roles/roles.md) |
| **Not a settled project config** | the configuration is provisional — § 11.3 |
| **Not autopilot** | the orchestrator role exists; what it drives does not |

## 15. Known gaps

**Not defined yet:**

- autopilot
- the configuration's writer — the configuration is provisional (§ 11.3)

talita's operation surface is [talita/commands.md](../talita/commands.md); the
journal and the runtime record are talita's to write (ADR 0018).

**Specified here, now in `crates/core`:**

| what | where |
|---|---|
| `kind` and `promoted_from` on the task | `crates/core/src/task.rs` — `TaskKind`, `Task::is_small_task` |
| the small-task step exemption | `crates/core/src/lifecycle.rs` — `criteria.covered`, `steps.done_when_present` and `steps.settled` are skipped for a small task |
| the claim lease | `Claim::lease_expired` compares RFC 3339 instants; an empty lease never expires, a valid lease expires at or after its instant, and a malformed nonempty lease is treated as expired. The `approved → executing` gate refuses an expired lease; an expired claim is claimable by others, and its holder renews before `start` (§ 3.6) |
| the claim operations and the claimable rule | `crates/core/src/claim.rs` — `take`, `renew`, `release`, `claimable`; § 3.6 |
| the section ownership table | `crates/core/src/ownership.rs` — `owner`, `authorize`; a section with no owner refuses every writer. `status` has none |
| the stored criterion status | `AcceptanceCriterion::push_evidence` and `set_deferral` write the mirror from the derived status (ADR 0019) |
| the rename cleanup | `ProjectLock::save` and `save_item` remove the file the id had under an older name |
| the project lock | `crates/core/src/store.rs` — `Store::lock` returns a `ProjectLock`, which holds the writes. Only it writes a caller's record; `Store::create`, `create_item` and `promote_item` take the lock themselves. A journal read with unreadable events is not rewritten (`StoreError::JournalUnreadable`) |
| the journal and runtime writers | `crates/core/src/store.rs` — `ProjectLock::write_activity`, `write_runtime`; atomic, under the lock |
| the work folder path | the store reads `coding-crew/work/`, as [ADR 0002](../decisions/0002-work-folder.md) decides; [ADR 0010](../decisions/0010-project-boundary.md) stops discovery at the nearest project's `coding-crew/` folder; `CODING_CREW_CEILING_DIRECTORIES` stops it above the folders it names (§ 11) |
| smaller tasks (`ITM*`) | `crates/core/src/item.rs` — shaping, dismissal, promotion; `Store::promote_item` writes the item first |
| the schema additions: `revision`, `review.re_reviews[]`, `Round.session`, `Evidence.manual`, `Question.instructed_by`, crew `actor`, the record's `updated_at`, the journal kinds and its `model`, `harness` and `native`, the task's `sessions` map | `crates/core/src/task.rs`, `runtime.rs`, `activity.rs`. Optional on read; each is written by the verb that owns it: `revision` by every task write, `review.re_reviews[]` by `task re-review`, `Round.session` by `round file`, `Evidence.manual` by `evidence override`, `Question.instructed_by` by `question answer --instructed-by`, the crew's `actor` by `crew join`, the record's `updated_at` by every runtime write, the journal's kinds, `model`, `harness`, `session` and `native` by the task verb that appends them, and `sessions` by every task write, once per session |
