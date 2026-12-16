# 0030. `talita run next` — the record answers the orchestrator's next action

- **Status:** ✅ accepted
- **Date:** 2026-12-15
- **Deciders:** coding-crew (proposed by TSK154; accepted by the human, 2026-12-16)
- **Accepted with:** a task removed from its batch is never picked, a row an agent holds but has not claimed included (the human, 2026-12-16); the decision table is corrected under ITM68

## Context

`crates/talita/skills/orchestrator.md` is 1,100 lines. Much of it is the same
branching the orchestrator re-derives for every task: which queue row is
claimable, whether an in-flight task needs a review round, a fix job, a
takeover or a verdict, whether its claim has died, whether a dependency or a
batch member is stuck, whether the last review round settles, and when the run
stops. ITM05, the item this task came from, asks talita to answer the next
action from the record instead. The full review's flow findings sat in these
prose branches because every agent recomputed them.

Two defects are the evidence (TSK154 NOTE-03):

- On 2026-12-13/14 the hugo run stalled twice on a stale `working` state
  (TSK132). The orchestrator's wait and the records told different stories,
  and nothing named the state as stale or an in-flight claim as dead.
- In the claude-crew runs an orchestrator hand-filed a review round that was
  never recorded through talita. Nothing in the record said a task in
  `code-review` was missing its current round, so the branch that dispatches
  a review could be missed.

Both are record-distance defects. The facts are in the task, claim, round and
runtime records, but the answer lived in prose an agent executed.

The records can decide it. ADR 0014 makes output machine-first in one envelope;
ADR 0018 makes `runtime.json` and the journal written by named verbs only;
ADR 0020 defines claim liveness and takeover; ADR 0024 (amended 2026-12-14)
skips a stuck batch member and carries the skip down a chain; ADR 0025
(amended 2026-12-14) defines the last-round settle predicate. What the record
does not hold — the mux's agent states, brief and report files, round-folder
files, the git tree, baselines and patches, the reviewer's live pane — stays
in the skill.

## Decision

### A read verb that answers, not acts

`talita run next` is a `run` read verb (ADR 0012), needs no identity and no
arguments. It reads one snapshot of the record and the tool-side configuration
in force (for `round_limit`) and answers one action from the table below. It
is idempotent and deterministic for that snapshot.

**It writes nothing.** `wrote` is `[]`, `journal` is `[]`, no file is touched,
no journal kind or runtime field is added (ADR 0018). Every mutation stays with
the named verb that owns it: `claim take|release|renew`,
`task start|settle|pass-review|request-changes|escalate|block|resume|reopen`,
`queue add|drop`, `crew join|leave|assign|idle|stall`, `run start|stop|refresh`.
That keeps each write's identity, gates, lock and side effects in one place: a
`claim release` acts under the holder's identity, `task settle` under the
orchestrator's, and the journal records which agent made the move. The verb
only answers; the skill carries out the answer with the named verbs.

### Inputs

| Fact | Fields | Owner (the record that owns it) |
|---|---|---|
| run state | `runtime.json`: `stamp.runs`, `stamp.why`, `started_at`, `updated_at`; `stale` by `run show`'s rule (time since `updated_at` passes the longest lease the crew holds; no `updated_at` or no held lease is never stale; an unparseable `updated_at` is stale) | the runtime record, written by `run` verbs |
| queue and order | `runtime.json` `queue[].id` and `queue[].batch`; list order is run order | the runtime record, written by `run start` and `queue add|drop` |
| queue mirror | `queue[].status`, `claimable`, `overlays`, and `round`, `budget`, `findings`, `severities` | derived from the task files by talita (ADR 0018); a mirror, never authoritative |
| task state | `coding-crew/work/TSK*.json`: `status`, `status_since`, `overlays` (`blocked`, `deferred`, `cancelled`), `depends_on[]`, `notes[]` (the last note's body starting `held:`) | the task file |
| claim | the task's `claim {by, session, at, lease_expires_at}`; liveness by the claim rule (`lease_expires_at` against now; an empty lease never expires; a malformed stamp reads expired); an empty lease on an `executing` or `approved` task stops `record-stale` as below | the task file, written by `claim` verbs |
| review records | the task's `review.max_rounds`, `review.rounds[]` (`n`, `kind`, `focus`, `verdict`, `at`, `reviewer`, `session`, `findings[]`), `review.findings[]` (severity and open/closed state) and `review.re_reviews[]` | the task file, written by `round file`, `finding`, and `task` verbs |
| batch membership | `coding-crew/batches/BAT*.json` `tasks[]`, `overlays.cancelled`; the row's `batch`; `batch_left` computed by `run next` itself from the batch file's `tasks[]` and the row's `batch` (true only when its `batch` names a batch that is missing, or a batch whose `tasks[]` no longer lists the task; a row with no `batch` is a loose task and **a loose task is never `batch_left`**; the mark is not stored in the runtime record and `queue show`/`run show` do not add it yet) | the batch file and the runtime row |
| crew | `runtime.json` `crew[].role`, `actor`, `holds`, `since`, `state` (`idle`, `executing`, `reviewing`, `blocked`) | the runtime record, written by `crew` verbs |
| round limit | the configuration's `round_limit` (default 5), for the first-start check against the task's `review.max_rounds`; the file is `~/.config/coding-crew/config.toml` under the tool's home, read as core's `Config` in force through `coding_crew_core::crew::in_force` (the `HUGO_CREW` session crew first, then the file, the defaults when absent or unreadable), as `talita --skill` prints it | the configuration (provisional, tool-side) |

`run next`'s own rule: a task or batch file it reads that does not parse
refuses `store.unreadable` (7) with the `git checkout -- <path>` remedy. It
checks the store's unreadable lists — `Store::unreadable()` for task files and
`crate::batch::batches` (over `Store::unreadable_batches()`) for batch files —
rather than relying on an existing read, since `queue show` loads no batch
file and `run show`'s stale check ignores an unreadable task
(`store.load(id).ok()`). An unparseable runtime record refuses
`store.unreadable` (7) with `talita run refresh --rebuild`, as `run show`
does. A queue row naming no task file is `task.not_found` (3). There is no
record: `run.absent` (3), as `run show`.

### Output

The envelope is ADR 0014's, machine first:

```json
{
  "ok": true,
  "command": "run next",
  "data": {
    "action": "resume",
    "task": "TSK04",
    "phase": "takeover",
    "why": "executing with no claim; the claim was released with the task",
    "claim": null,
    "round": null,
    "stop_reason": null,
    "skipped": [
      { "task": "TSK07", "reason": "blocked", "status": "approved" },
      { "task": "TSK09", "reason": "waiting", "waited_on": ["TSK04"] }
    ]
  },
  "wrote": [],
  "journal": []
}
```

| Field | Rule |
|---|---|
| `action` | one of `pick`, `resume`, `release-claim`, `settle`, `stop`; always present |
| `task` | the task id the action concerns; `null` for a `stop` that names none |
| `phase` | for `resume`: `held`, `wait`, `takeover`, `review`, `verdict` or `fix`; otherwise `null` |
| `why` | one line naming the record facts that decided the answer; the skill copies it into its report |
| `claim` | the claim block `{by, session, at, lease_expires_at, live}` when `wait` or `release-claim` rests on it; otherwise `null` |
| `round` | `{external, max_rounds, current, verdict, open_findings: {high, medium, low}, last_round}` for `review`, `verdict` and `settle`; otherwise `null` |
| `stop_reason` | for `stop`: `empty-queue`, `queue-done`, `nothing-runnable`, `record-stale`, `run-stopped`, `agent-blocked` or `in-flight-conflict`; otherwise `null` |
| `skipped` | every queue row the decision table answers skipped for, whatever its status — a row computed `batch_left` that the table answers skipped `batch-left` (an idle one, a `done` one, and one that reaches the catch-all), or a row carrying an overlay, included; never a marked row the table answers otherwise (a marked row in flight is answered by its in-flight row; a marked row with an overlay is skipped with the overlay's reason) — with `reason` (a stable word: an overlay name, `needs-human`, `not-approved`, `waiting`, `dependency-stuck`, `dependency-skipped`, `depends-on`, `max-rounds`, `batch-left`), optional `waited_on[]` and `status`; `[]` when none |

`warnings` is the top-level list ADR 0014 defines (`{code, message}`), never a
refusal; this verb uses it for a stale mirror (`record.stale_derived`) and a
stale crew hold (`crew.stale_hold`). No new error codes are added. There is
always exactly one action: when nothing can be done the verb answers `stop`,
never an empty `data` or a `null` action.

### The decision table

The table is read in this order; the first row that holds answers. A task is
in flight when a crew row holds it, or a live claim covers it, or its status
is `executing`, `code-review` or `remediating`; the in-flight rows below
answer an in-flight task whose status they name, and a task in flight whose
status no in-flight row names is answered by the row that names its status
(`needs-human` by its own row, a `done` one by the `done` row, a marked one
by the `batch_left` row or the catch-all's `batch-left` answer). A *held
task* in the § Pick sense is the `done` task whose last note starts `held:`.

| State read | Answer | What the skill does |
|---|---|---|
| no runtime record | refusal `run.absent` (3) | same as `run show` |
| `stamp.runs: false` | `stop` `run-stopped` | there is no open run; the skill reports it and does not start work |
| `stale: true` | `stop` `record-stale` | the record's last write is older than the longest held lease (or its stamp is corrupt); stop the run and ask the human rather than pick from a stale record |
| a crew row is `blocked` | `stop` `agent-blocked`, naming the actor and its task | the one blocked-agent rule: `crew stall` is already recorded, stop the run and ask the human; never answer the prompt |
| more than one distinct task the task file shows in flight is held by crew rows, or more than one in-flight task carries a live claim that means a builder may still run (a live claim on an `executing` or `approved` task) | `stop` `in-flight-conflict`, naming the conflicting rows or claims | the flow is sequential (TM § 11.2): two distinct in-flight tasks held by crew rows, or two live builders, contradict the record, so do not guess which builder is live. **Two rows holding the same in-flight task are not a conflict** (a review row and a fix row hold one task); a hold on a task the task file does not show in flight only warns (`crew.stale_hold`), and **a claim kept on a `code-review` or `remediating` task is not evidence of a live builder**. With neither, the first in-flight row in queue order answers |
| a `done` task whose last note starts `held:` (first in task-id order if more than one) | `resume` `held` | a § A gate red on HEAD hold: re-run the gate, then § Pass and commit, which settles and deletes the baseline; a red gate is attributed again. The baseline file and git stay in the skill |
| the queue is empty | `stop` `empty-queue` | nothing to answer |
| a row has the `blocked`, `deferred` or `cancelled` overlay, whatever its status | skipped (`reason` is the overlay, `status` included); continue | the human set it aside: neither resumed nor taken; name it in the report. An in-flight row's status lets the skill run § Every other exit's clean-up |
| a row computed `batch_left` (its `batch` names a batch that is missing, or a batch whose `tasks[]` no longer lists the task; a row with no `batch` is a loose task and **a loose task is never `batch_left`**) that is idle (no crew row holds the task, no live claim covers it, and its status is not `executing`, `code-review` or `remediating`) or is `done` | not a candidate; skipped (`batch-left`) with its `status`; continue | the skill drops the marked row with `talita queue drop <TSK>` before acting on the answer (ADR 0018, ADR 0024 amended) only when it is idle, and names it in the report when it was `done` or skipped; a marked row that is not idle is never dropped and stays in the queue, answered by the row that names its status (an in-flight row, the `needs-human` row, or the catch-all's `batch-left`), and a finished `done` marked row is skipped `batch-left` and named, never `not-approved`, dropped only when it becomes idle; the idle marked row is skipped whatever its status and is never the pick |
| an `executing` or `approved` task's claim has an empty `lease_expires_at` | `stop` `record-stale`, naming the task and holder in `why` | stop the run and ask the human: the claim rule treats an empty lease as never expiring, no held lease gives the stale check a length, and no record shows the holder is gone. The human has the holder run `claim release` (or ends the run); the verb neither waits on a lease that never passes nor releases or takes over a claim it cannot show is dead |
| in flight: `executing` with no claim | `resume` `takeover` | new builder under the next job number `k`, `claim take` (a takeover, so no `task start`), continue at the first step not done; the saved patch and baseline stay § Resume |
| in flight: `executing`, claim live | `resume` `wait`, with `claim` | a builder may still run: do not disturb it; the skill's wait, mux check and § When it goes wrong's live-claim cases stay |
| in flight: `executing`, claim dead (lease passed or malformed) | `release-claim`, with `claim` | the record's claim is dead. Under ADR 0020 the orchestrator does not call `claim release` for a dead builder: the mux check stays in § Resume; when the holder is gone, `crew leave` its row (a `crew.unknown` from an earlier run is not a stop) and the new builder's `claim take` replaces the expired claim (`took over from <actor>`); a `working` holder re-arms the wait, `blocked` stops. On an `approved` task a dead claim is already ignored by `claimable` and the pick's new `claim take` replaces it |
| in flight: `approved` with a live claim | `resume` `wait`, with `claim` | a builder claimed it before `start`; wait until it starts or the lease ends; a lapsed lease makes it claimable again (`pick`) |
| in flight: `code-review`, no external round filed since `status_since` (the latest external round is not current, or there is none) | `resume` `review`, with `round` (`external`, `max_rounds`, `current: false`) | a round is a record filed whole through talita (ADR 0017); a hand-filed round file is not a round. Dispatch the next external round `r = external + 1` (W11) — the missing record is visible as a review to run, never a pass or a settle |
| in flight: `code-review`, current external round, and the ADR 0025 last-round predicate holds (the external rounds of `max_rounds` are filed; the latest is current; at least one finding is open; no open finding is `high`) | `settle`, with `round` | the orchestrator runs `talita task settle <TSK>` and names the items; the skill still waits until the reviewer has reported back or is gone, because a reviewer still `working` may open a high finding after the round file |
| in flight: `code-review`, current external round, last-round predicate does not hold | `resume` `verdict`, with `round` | the round's filer gives the verdict (`pass-review`, `request-changes`, or at a spent budget with a high finding open, `escalate`); the skill's review wait, re-prompt and replacement branches stay |
| in flight: `remediating` | `resume` `fix` | a fresh fix builder, next job number `k`, no `claim take`; the claim is kept for `remediation.session_distinct` (A7) and its lease is not a dead claim there |
| `approved`, claimable (no overlay, every `depends_on` done, no live claim), `review.max_rounds == round_limit` | `pick` (the first such row in queue order) | a fresh build: § Brief and § Build, job `k = 0`. On a first-start mismatch (`review.max_rounds` differs from `round_limit`) the row is skipped (`max-rounds`) with both values named, and the scan continues |
| `approved`, claimable, but `review.max_rounds` differs from `round_limit` | skipped (`max-rounds`), continue | name both values in the report; an in-flight task is never skipped for it, since a resume or reopen may have raised its budget |
| not claimable, its unmet `depends_on` are all tasks of this run and none is stuck or skipped | skipped (`waiting`, `waited_on`), continue | it waits on them: take it in queue order once they are `done`; the report names each waiting task with the task it waited on |
| waiting on a member of its batch | the same `waiting` row, `waited_on` naming the member (if the member is stuck or skipped, the next row applies) | batch order is queue order, not an implicit dependency: a member waits only on its unmet `depends_on`, members included. A member whose unmet dependency is another member of its batch waits for it; a batch that derives `stuck` does not stop the run or skip an independent member (ADR 0024 amended 2026-12-14) |
| a dependency is stuck (blocked, deferred, cancelled or `needs-human`) or was itself skipped this run | skipped (`dependency-stuck` or `dependency-skipped`, `waited_on` naming it), continue | the skip carries down the chain, so a task waiting on a skipped task is skipped too; name the chain in the report |
| its unmet `depends_on` include a task not `done` and not in this run | skipped (`depends-on`, `waited_on`), continue | not claimable; name it in the report |
| `needs-human` | skipped (`needs-human`), continue; dependents skip by the chain | the human decides; the run goes on with what it can run; name the reason and the saved patch in the report |
| `done`, overlay-free and not computed `batch_left` | not acted on and not skipped; it counts as done | the queue keeps it; a computed `batch_left` row is left to the `batch_left` row above |
| `draft` or `groomed`, or another row not claimable and not already named above | skipped (`batch-left` when it is computed `batch_left`, otherwise `not-approved` or its reason), continue | name it in the report; a marked row that reaches this row is answered `batch-left`, named, never `not-approved`, and is not dropped — it stays in the queue (only an idle marked row is dropped, by the `batch_left` row above) |
| nothing else runnable, no in-flight, held, settle or dead-claim action, and every row is `done` | `stop` `queue-done` with `skipped` | `talita run stop --why "queue done"`, commit the records, close tabs, report |
| nothing else runnable, but skipped or waiting rows remain | `stop` `nothing-runnable` with `skipped` | `talita run stop --why "…"`, commit the records, close tabs, and name every skipped task and what it waited on in the report |

In short: a task whose review budget is spent answers `settle` when its open
findings are low or medium (at least one) and the last round is current, and
`resume`/`verdict` when a high finding is open or the predicate does not hold;
once escalated to `needs-human` it is skipped. An empty queue answers `stop`
`empty-queue`; a queue with nothing runnable answers `stop` `nothing-runnable`
or `queue-done` with every skipped task named.

### Stale and contradictory records

The verb keeps the real defects reachable rather than assuming a tidy record.

- **The queue mirror is stale.** `runtime.json`'s derived fields are a cache;
  the task files own `status`, `overlays`, `depends_on`, `claim`, `review` and
  `notes`. When a mirror field disagrees with the task file (a hand edit, an
  old write, a crash), the task file wins and the answer carries a top-level
  warning `record.stale_derived` naming the row and field; the remedy is
  `talita run refresh` (or the next write). `run next` never picks or resumes
  from a stale mirror and never writes the refresh itself.
- **The record is stale.** `stale: true` follows ADR 0018's rule exactly: time
  since `updated_at` past the longest lease the crew holds; a corrupt
  `updated_at` is stale, while a record with no `updated_at` or no held lease
  is never stale. A stale record answers `stop` `record-stale`, so a run stuck
  behind a stale agent state becomes a visible stop for the human instead of
  an endless wait.
- **A live claim has no lease length.** On an `executing` or `approved` task, a
  claim whose `lease_expires_at` is empty never expires under the claim rule,
  and `stale` cannot see it: the stale check needs a held lease with a start
  and an end. Waiting on it is a wait that never ends (`resume` `wait` until
  "the lease has passed"), the TSK132 stall. No record shows the holder is
  gone, so `run next` answers `stop` `record-stale` naming the task and holder
  in `why` and asks the human to settle it (the holder runs `claim release`,
  or the run ends); it never answers `wait` for it, and it does not
  `release-claim` or take over a claim it cannot show is dead. On
  `code-review`, `remediating`, `needs-human` and `done` the claim is kept by
  design and the empty lease changes no answer.
- **The record is stopped or absent.** Absent is the refusal `run.absent`;
  `stamp.runs: false` answers `stop` `run-stopped`. Neither picks work.
- **The record is missing a round or the task has a hand-filed one.** The
  task file has no current external round in `code-review`, so the answer is
  `resume` `review`: the round must be filed through `talita round file`
  (ADR 0017). A round file on disk is not a record of a round and changes no
  answer.
- **A claim's lease expires where the claim is kept by design.** On
  `code-review`, `remediating`, `needs-human` and `done`, a claim persists to
  name the execution session (ADR 0020); its expiry is not a dead claim and
  never yields `release-claim` or `wait`.
- **Two tasks are in flight, or a crew row holds a task outside the queue.**
  More than one distinct task the task file shows in flight held by crew rows,
  or more than one in-flight task carrying a live claim that means a builder
  may still run (a live claim on an `executing` or `approved` task), answers
  `stop` `in-flight-conflict`. **Two rows holding the same in-flight task are
  not a conflict**: the rows count distinct in-flight tasks, not rows, so a
  review row and a fix row on one task are one task. A crew row holding a task
  the task file does not show in flight carries a `crew.stale_hold` warning,
  not a conflict; the task file still decides the action, and a `blocked` row
  still answers `stop`. **A claim kept on a `code-review` or `remediating`
  task is not evidence of a live builder**: its lease expiry is not a dead
  claim, as the bullet above says, so it is not counted. With neither — at most
  one distinct in-flight task is held by crew rows and at most one in-flight
  `executing` or `approved` task carries a live claim — the first in-flight row
  in queue order answers the in-flight rows below.
- **A task in flight has no crew row** (a fresh `run start` over an earlier
  run's tasks keeps their claims): the task file decides, and the first
  in-flight row in queue order is answered. A live claim is `wait`; a dead one
  is `release-claim`; a `remediating` task is `fix`.
- **The round limit disagrees.** On a first start, `review.max_rounds` not
  equal to the configured `round_limit` (the tool-side configuration in force,
  read as `talita --skill` reads it) skips that task with both values named
  and keeps scanning; it is never applied to a task already in flight.
- **Unreadable records.** An unparseable task or batch file refuses
  `store.unreadable` (7) with `git checkout -- <path>` — `run next`'s own rule,
  refusing from the store's unreadable lists (`Store::unreadable()` and
  `Store::unreadable_batches()` through `crate::batch::batches`), not a claim
  about `queue show` or `run show`, neither of which reads a batch file and
  whose stale check ignores an unreadable task; an unparseable runtime record
  refuses with `talita run refresh --rebuild`. No partial answer is given.

### How the orchestrator skill and the flow shrink

The ADR names the branches the verb takes over; the skill remains the record
of the run's procedures.

| Skill heading | What changes |
|---|---|
| **Preflight** | stays: round folder, `hugo mux check`, `run show` stale/live and another orchestrator are outside the record |
| **Names** | stays: mux names, job number `k`, round number `r`, files |
| **Native ids** | stays: harness session ids are minted and checked outside the record |
| **Open the run** | stays (`run start`, `crew join`). Its paragraph that a stuck batch member stops the run is superseded by ADR 0024 amended; `run next` encodes the skip rule and the skill's paragraph goes when the verb lands |
| **Pick** | replaced by `run next` and acting on its answer: the held task, overlays, in-flight vs claimable order, dependency and batch waits/skips, the `review.max_rounds` check, the skipped report list and the stop trigger all come from the verb. The skill keeps dropping idle `batch_left` rows with `queue drop` (a marked row in flight stays, answered as any task in flight), reading `talita task show` for the brief and criteria, and writing the brief |
| **Resume** | the record branches (`release-claim`, `wait`, `takeover`, `review`, `verdict`, `fix`) come from `run next`; the mux `agent get` branches, saved-patch and baseline handling, takeover job `k`, session identities and the first step not done stay |
| **Brief** | stays: briefs, the two counters, takeover reason and focus |
| **Build** | stays as procedure: the entry is `pick` (fresh, with `task start`) or `resume`/`takeover` (claim take, no `task start`); baseline, tab, dispatch, wait, REPORT grace and dead-agent branches stay |
| **Review** | the last-round predicate and the settle-vs-resume decision move to `run next` (`settle`, `resume`/`verdict`, `resume`/`review`); reviewer lifecycle, `/clear`, mux check, prompts, waits, OUTFILE/refusal branches, replacement and escalation stay, including the guard that a reviewer still `working` is never settled over |
| **Fix** | stays as procedure; its entry is `resume`/`fix`; the stop-short REPORT branch stays |
| **Pass and commit** | stays: git paths, gate, commit, push, CI, baseline and patch deletion; `resume`/`held` enters at the gate and Pass and commit |
| **Every other exit leaves the tree clean** | stays: patch save, record commit, revert, baseline/patch deletion |
| **A gate red on HEAD** | the gate, worktree, repair/hold procedure and the `held:` note stay; selecting a held task first moves to `resume`/`held`, while the baseline directory's stale-file check and its stop stay with the tree work |
| **Needs a human** | stays; `run next` names a `needs-human` task in `skipped` and skips its dependents; the report, saved patch and clean-up stay |
| **Stop** | the trigger, reason and skipped list come from `stop`; running `talita run stop --why`, committing the records, closing tabs and the report (including batch counts) stay. Early stops caused outside the record — a red gate, refused push, red CI, missing project, mux failure — stay in the skill |
| **When it goes wrong** | mux/REPORT/refusal/cancel clean-up branches stay: the mux state, report files, round folder and tree are not in the record. Record-decidable cases this ADR names (blocked crew, dead claim, conflicting in-flight holds or claims) come from `run next` |
| **Deciding** | stays: design decisions and questions for the human are not table entries |

The flow's steps in `docs/talita/flow.md`:

- **W5 Open the run** is unchanged.
- **W6 Pick and brief** splits: `run next` answers the pick, resume, skip,
  waiting, batch and stop branches; the skill writes the brief. The idle
  `batch_left` row drop stays a skill step before acting; a marked row in
  flight stays and is answered as any task in flight.
- **W7 Start the builder** is unchanged as a procedure; it runs on `pick`
  (claim and start) or `resume`/`takeover` (claim take, no `task start`), with
  `release-claim` and its mux check before a takeover of a dead claim.
- **W8 Check the claim**, **W9 Steps and evidence** and **W10 Self round and
  finish** are unchanged builder steps.
- **W11 Dispatch the review** is entered on `resume`/`review`; its calls and
  files are unchanged.
- **W12 Review round** is unchanged and reviewer-owned.
- **W13 Verdict** reads `resume`/`verdict` for the reviewer's verdict and
  `settle` for the record's last-round predicate; the reviewer's calls, the
  wait and replacement branches are unchanged.
- **W14 Fix job** is entered on `resume`/`fix`; its procedure is unchanged.
- **W15 Next round** is unchanged; the next action again comes from
  `run next`.
- **W16 Pass and commit** is unchanged; `resume`/`held` re-runs the gate then
  passes and commits.
- **W17 Stop the run** takes its trigger from `stop`; the stop calls, record
  commit, tab close and report are unchanged.
- **W18 Budget spent — reviewer escalates** is unchanged; a spent round with a
  high finding open stays `resume`/`verdict` for the reviewer's escalation, and
  a `needs-human` task is skipped on later picks.
- **W18a Budget spent, low and medium — orchestrator settles** takes its
  predicate from `settle`; `talita task settle <TSK>`, naming the items and the
  reviewer-not-working guard are unchanged.

## Alternatives considered

| Option | Lost because |
|---|---|
| Leave the branches in the skill and fix them one by one | the same prose is re-derived every task and cannot be tested (TSK132, the hand-filed round); the skill is already over 1,000 lines |
| Let `run next` perform the action as well as choose it | writes need an identity, gates, a lock and a journal actor (ADR 0014, ADR 0018); a read-and-write verb hides which session claimed or settled and cannot be called freely to ask |
| One verb per branch (`run pick`, `run takeover`, `run settle`) | more nouns/verbs and more surface to learn; one read answer with a stable action word is the smaller grammar |
| Read only the derived `runtime.json` queue | its mirror can lag or be hand-edited; the task files own the facts (ADR 0018) and the answer would repeat the stale-state defect |
| Read the mux, the git tree or the round folder too | none is in the record; mux state can be stale (TSK132) and a round file is not a round (ADR 0017). Those stay in the skill, and the verb stays deterministic and testable |
| Answer free text or a bare task id | ADR 0014 already fixes the machine-first envelope and stable words; skips, waiting reasons and warnings must be reported, not guessed |
| Let the verb release a dead claim itself or write `runtime.json` | a write without a holder identity bypasses ADR 0020's takeover rule and ADR 0018's named writers; the answer names the action and the claim, and the existing verbs write |

## Consequences

### Positive

- The orchestrator's Pick, Resume, Review/Fix entry and Stop triggers become a
  tested table over the records instead of prose re-derived per task.
- A stale record, an expired claim, a missing current round or a contradictory
  in-flight record are answered visibly — `stop`, `release-claim` or
  `resume`/`review` — instead of being smoothed over by a wait or a missed
  branch.
- The answer is machine-readable, read-only and cheap to call; every write
  still goes through its named verb, identity, gate and journal event.
- The action words and decision table are pinned in one place, so the skill
  and the flow docs can point at it instead of restating the branches.

### Negative

- Another verb and read path to keep aligned with `claim`, `round`, `batch`
  and `runtime` rules; its tests must cover each table row and the stale and
  contradictory cases.
- The mux's liveness, the reviewer-not-working guard, the tree, baselines and
  patches stay in the skill: `run next` narrows the branching but does not
  remove the skill's operational half.
- A snapshot can change after it is answered; the skill must act promptly and
  re-read (`run next` again) when a call refuses or the state moves.
- A stale mirror raises a warning the orchestrator should report; fixing it is
  still a `talita run refresh` or the next write, not this read.

### Follow-up

- Implement the read verb in `crates/talita` (`src/cli.rs` `run next`, a
  `next` read beside `run show` in `src/runtime.rs` or its own module) using
  core's claim liveness, `claimable`, review-round and batch rules rather than
  copying them, computing `batch_left` itself from the batch files
  (`crate::batch::batches`) since the record does not hold the mark and
  `queue show`/`run show` do not compute it yet; read `round_limit` from the
  configuration in force through
  `coding_crew_core::crew::in_force` (the `HUGO_CREW` crew, else
  `~/.config/coding-crew/config.toml`; the default 5 when absent or
  unreadable), as `talita --skill` does, not from a new flag or raul's
  settings; add its tests in `crates/talita/tests/next.rs` for every row
  of the decision table, the stale-mirror warning, stale/stopped/absent
  records, the hand-filed-round case, the dead-claim case, an empty-lease
  claim on an `executing` and on an `approved` task answering `stop`
  `record-stale` and naming the holder, an unreadable
  batch/task/record refusal, a configured `round_limit` mismatch and the
  default when the configuration is absent, a finished `done` row marked
  `batch_left` (and one with an overlay) reported in `skipped` with its reason
  and status, a loose row (no `batch`) never marked `batch_left` and picked
  when `approved` and claimable (**a loose task is never `batch_left`**), two
  crew rows (a review row and a fix row) holding the same in-flight task
  answered by its in-flight row rather than `stop` `in-flight-conflict` and a
  hold on a task the task file does not show in flight warned
  `crew.stale_hold` and not conflicted (**two rows holding the same in-flight
  task are not a conflict**), a live claim kept on a `code-review` or
  `remediating` task beside a live claim on an `executing` task answered by
  the first in-flight row rather than `in-flight-conflict` (**a claim kept on a
  code-review or remediating task is not evidence of a live builder**), and
  that `wrote` and `journal` are empty and `runtime.json` is untouched.
- Document `run next` in `docs/talita/commands.md` (the `run` section) with its
  output fields and error codes; update `docs/talita/flow.md` W6, W7, W11,
  W13, W14, W16, W17, W18 and W18a and `docs/hugo/orchestrator.md`'s
  S-steps to match the decision table.
- Rewrite `crates/talita/skills/orchestrator.md` Pick, Resume, Review, Fix and
  Stop around the verb's answer as the section table says, remove the stale
  "a stuck batch member stops the run" paragraph in Open the run, and pin the
  new skill text and its invariant that `run next` writes nothing in
  `crates/talita/tests/skill.rs` and `crates/talita/tests/docs.rs`.
- Add `run next` to `docs/tasks/task-model.md` § 11.2 only as the read over
  the existing record; no new runtime field, journal kind or error code is
  needed (reuse `run.absent`, `task.not_found`, `store.unreadable`).
