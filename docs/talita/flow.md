# The day-to-day flow

One task, `TSK04`, from creation to `done`, then its branches. Each step has an
id (`W1`, `W2`, …) that scenario tests cite. Every call is in
[commands.md](commands.md); the calls into the mux are [hugo's](../hugo/mux.md);
the loop is [orchestrator.md](../hugo/orchestrator.md)
and the skills in `crates/talita/skills/`.

A handoff is a journaled task transition between agents. It is traced by the
`session` on the journal events; there is no handoff verb and no mid-session
resume.

Conventions in the step blocks:

- **Who**: role, and the session that acts (`S_c`, `S_o`, …, § 1).
- **Status**: before → after; `=` when unchanged.
- **Journal**: the event kinds appended (ADR 0018). `—` when none.
- **Runtime**: the change to `runtime.json`. While a record exists, every task
  write also recomputes its derived fields (queue `status`, `claimable`,
  `round`, `budget`, `findings`, `severities`); that is not repeated per step.
- **Files**: `task` is `coding-crew/work/TSK04-*.json`; `journal` is
  `coding-crew/activity.json`; `<round>` is the orchestrator's round folder,
  `<round>/TSK04/`, outside the repository. Two counters name its files and never
  mix: `k` is the builder job number per task, from 0 — each fix job, retry or
  takeover takes the next — and names `brief<k>.md` and `report<k>.md`; `r` is the
  external review round, the external rounds filed + 1 as `talita round show TSK04`
  lists them (kind `external`; a self round does not count), and names
  `review-brief<r>.md`, `review<r>.md` and `round<r>.json`.

## 1. Actors and identities

| Actor | Role | Session | Identity comes from | May call |
|---|---|---|---|---|
| human | none (`--role human`) | none recorded | flags, when the human calls talita at all | reads; overlays, `note add`, `question ask`, `comment add`. Never a role-gated verb (`actor.not_agent`) |
| planner | `planner` | `S_c`, one per grooming conversation | `talita session new --as <c> --role planner`; passed by flag or exported | task content, `scope`, `criterion add\|revise\|remove`, `step add\|revise\|remove` before approval, `question answer`, `task groom\|approve\|unapprove\|resume\|reopen` |
| orchestrator | `orchestrator` | `S_o`, minted by hugo at `s` | the tab's env: `TALITA_ACTOR=orchestrator`, `TALITA_ROLE=orchestrator`, `TALITA_SESSION` | `run`, `crew`, `queue`; reads; overlays; `claim take` and `task start` under a builder's identity (`--as`, `--role builder`, `--session S_b`, and the builder's `--model`, `--harness`, `--native-session`) |
| builder | `builder` | `S_b0` per build job, `S_b1`, … per fix job | `session new --as <tag>-b-tsk04-<k> --role builder` by the orchestrator, with the agent's model, harness and native id; the tab's env | `claim`, `task start\|finish\|re-review`, step work verbs, `criterion defer\|undefer\|explain`, `evidence`, self `round file`, `finding resolve\|dismiss` |
| reviewer | `reviewer` | `S_r`, one for the run | `session new --as <tag>-r --role reviewer` by the orchestrator; the tab's env | external `round file`, `finding open`, `task pass-review\|request-changes\|escalate` |
| orchestrator as reviewer (2- and 1-agent crews) | `reviewer` by flag | `S_ro`, one for the run | `session new --as orchestrator --role reviewer`; each review call carries `--role reviewer --session S_ro` | the reviewer's calls |

- Flags beat env. Reads need no identity. A write missing a part is
  `identity.missing` (5).
- **A native session id** is the harness's own: the transcript, not the talita
  session. hugo mints the orchestrator's at `s`; the orchestrator mints each
  agent's with `hugo --native-id --harness <h>` and hands it in the start args
  and the tab's `TALITA_NATIVE_SESSION`, and on every `session new`,
  `crew join`, `claim take` and `task start` it runs for that agent, with
  `--model` and `--harness`. The first write of a session records the three
  (ADR 0021), so the builder's claim must name the builder's, not the
  orchestrator's. A harness with no session flag has its id read from
  `hugo mux agent get` after the start, and the agent's brief names it.
- The gates need `S_r` ≠ `S_c` (`planned_by`) and ≠ the claim's session, and a
  fix session ≠ the claim's session. A fresh session per job makes them hold by
  construction.
- Names: `<tag>` is the last 6 characters of `S_o` (orchestrator.md § Names).
  It names only the agents the orchestrator starts; the orchestrator's own
  actor stays `orchestrator`. The examples use `k3f9ds`.
- A reviewer replaced mid-run is `crew leave`d before its replacement joins.
  The replacement is a new actor and session (`k3f9ds-r-2`, `S_r2`) with the
  next suffix; it files fresh rounds and gives their verdicts (W25).

## 2. The main path

### W1 Create — planner

- **Who**: planner, `S_c`, with the human in an interactive session.
- **Calls**: `talita session new --as <c> --role planner`, then
  `talita task create --title "<t>" [--kind task|bug|feature]`.
- **Status**: — → `draft`. **Journal**: `created`. **Runtime**: derived only.
- **Files**: writes the task. **Hands to**: planner (W2).

### W2 Groom the content — planner

- **Who**: planner, `S_c`; the human decides, the planner writes.
- **Calls**, as the conversation settles each part:
  `task describe TSK04 --outcome "…" --problem "…"`,
  `scope include|exclude TSK04 --item "…"`,
  `criterion add TSK04 --description "…" --verification "<cmd>"`,
  `step add TSK04 --action "…" --done-when "…" --covers ACCEPT-01`,
  `task prioritize|estimate|tag|depend TSK04 …`,
  `question ask TSK04 --question "…"`,
  `question answer TSK04 QST-01 --answer "…" --instructed-by <human>`.
- **Status**: `draft` =. **Journal**: — (content and questions are not journaled).
- **Files**: the task. **Hands to**: planner (W3).

### W3 Groom — planner

- **Calls**: `talita task groom TSK04`. Gates: `intent.outcome_present`,
  `criteria.present`, `criteria.verified`, `scope.out_of_scope_declared`.
- **Status**: `draft` → `groomed`. **Journal**: `groomed`. **Runtime**: derived.
- **Files**: the task. **Hands to**: the human, for approval.

### W4 Approve — human, written by the planner

- **Who**: the human decides; planner, `S_c`, calls.
- **Calls**: `talita task approve TSK04 --instructed-by <human>`. Gates:
  `questions.resolved`, `criteria.covered`, `steps.done_when_present`.
- **Status**: `groomed` → `approved`. **Journal**: `approved`, note
  `instructed by <human>`. **Runtime**: derived; `TSK04` becomes `claimable`
  if queued and its dependencies are `done`.
- **Files**: the task; sets `planned_by` = `S_c`; freezes intent, scope,
  criteria. **Hands to**: the orchestrator, through a run's queue.
- **Or in the human's own name** (ADR 0024): from raul's Batches tab, or
  `talita task approve TSK04 --as <human> --role human`, no session;
  `planned_by` = the human's actor id; journal `approved`, by `human`.

### W4a Plan a batch — planner or human

- **Calls**: `talita batch create --title <t>`; `talita batch add BAT01
  --task TSK04 TSK05` in run order; `batch move`, and `batch remove
  [--instructed-by <human>]` to change it (a started member leaves only on the
  human's word once it is stuck, done or released; an in-flight member — one a
  crew row holds or a live claim covers — is refused; ADR 0024 amended
  2026-12-14). Refused: `batch.order` (a member before its dependency),
  `batch.member_open` (already in an open batch), `batch.member_status` (an
  added started member, or a started member removed without `--instructed-by`
  or while in flight).
- **Journal**: `batch_created`, `batch_added`, `batch_removed` (note
  `instructed by <human>` for a started member), …, each carrying `batch`.
- **Files**: `coding-crew/batches/BAT01-<slug>.json`. Its status is derived
  from its members (TM § 10a). **Runtime**: none — `batch remove` writes the
  batch file and the journal, not `runtime.json` (ADR 0018); while a run is
  open the orchestrator drops a removed member's marked queue row (`talita
  queue drop <TSK>`) only when no crew row holds the task, no live claim covers
  it, and its status is not `executing`, `code-review` or `remediating` — done
  and skipped rows included; a marked row in flight stays, and W6 waits on it
  as any task in flight. `queue show`/`run show` mark the row
  `batch_left: true` until it is dropped; a batch file that does not parse
  makes both reads refuse `store.unreadable` (7), remedy
  `git checkout -- <path>`, rows unmarked (ADR 0018 amended 2026-12-14).
  **Hands to**: hugo, which queues it as one row.

### W5 Open the run — orchestrator

- **Who**: orchestrator, `S_o` (hugo started it with
  `Work, in order: TSK04`).
- **Calls**: `talita project show`; `talita run show` (`run.absent` (exit 3, a
  fresh project) or `runs: false`: go on, the record is not stopped; stale or
  live: orchestrator.md § S0 — a live run whose orchestrator is an agent named
  `orchestrator` in a pane other than the caller's own — the one `hugo mux
  check` answered — is not this caller's to touch, since hugo names every
  orchestrator `orchestrator` and the mux lists the
  caller too; it reports to the human and ends the turn, W17);
  `talita run start --task TSK04` (a batch:
  `--batch BAT01`, its members not done, in order);
  `talita crew join orchestrator --role orchestrator --model <m>`.
- **Status**: `approved` =. **Journal**: —.
- **Runtime**: new record, `runs: true`, queue `[TSK04]`, the orchestrator's
  row `idle`. **Hands to**: orchestrator (W6).

### W6 Pick and brief — orchestrator

- **Calls**: `talita queue show` (drop a row marked `batch_left: true` with
  `talita queue drop <TSK>` only when no crew row holds the task, no live claim
  covers it, and its status is not `executing`, `code-review` or `remediating`
  and read again; a marked row in flight stays and is waited on as any task in
  flight; a batch file that does not parse makes `queue show` and `run show`
  refuse `store.unreadable` (7) with the `git checkout -- <path>` remedy, rows
  unmarked; then first `executing`, `code-review` or `remediating` item, else
  first `claimable: true`);
  `talita task show TSK04`
  (criteria, steps, scope; on a first start `review.max_rounds` must equal the
  round limit — an in-flight task is not skipped for it, since a resume or a
  reopen raises its budget).
- **Status**: `approved` =. **Journal**: —. **Runtime**: —.
- **Files**: writes `<round>/brief0.md`, the builder job `k` = 0's brief (task id, files
  it may touch, decisions, `REPORT=<round>/report0.md`). **Hands to**: orchestrator (W7).

### W7 Start the builder — orchestrator

- **Calls**: `git status --porcelain` (the task's baseline at W16: the paths it
  lists are not TSK04's), written to
  `$(git rev-parse --git-dir)/crew-baselines/TSK04.txt` — in the git dir, beside
  the tree and outside `git status`, because the round folder is scratch and a
  later run does not reuse it; a takeover reads it (W21), and it is deleted when
  the task settles; `hugo mux agent list` (the name is free);
  `talita session new --as k3f9ds-b-tsk04-0 --role builder` (prints `S_b0`), with
  `--model <m> --harness <h> --native-session <N_b0>`, where
  `N_b0=$(hugo --native-id --harness <h>)`;
  `talita crew join k3f9ds-b-tsk04-0 --role builder --model <m> --harness <h> --native-session <N_b0>`;
  the claim and the start under the builder's identity:
  `talita claim take TSK04 --lease 2h --as k3f9ds-b-tsk04-0 --role builder --session S_b0 --model <m> --harness <h> --native-session <N_b0>`,
  then `talita task start TSK04` with the same flags;
  `talita task show TSK04` reads `executing`; then the tab (`hugo mux tab open`)
  with `TALITA_ACTOR`,
  `TALITA_ROLE=builder`, `TALITA_SESSION=S_b0`, `TALITA_MODEL`, `TALITA_HARNESS`
  and `TALITA_NATIVE_SESSION=N_b0` (the crew's `@native-id@` substituted),
  `hugo mux agent start`, and the prompt
  `Run talita --skill builder and follow it. Brief: <round>/brief0.md.`
  sent by `hugo mux agent prompt` (`--until working --until blocked --timeout <ms>`).
- **Status**: `approved` → `approved` (claim) → `executing`.
- **Journal**: `claimed`, then `started`.
- **Runtime**: the builder's row holds `TSK04`, `executing`; `claimable` false.
- **Files**: the task: `claim {by, session: S_b0, at, lease_expires_at}`.
  **Hands to**: builder (W8).

### W8 Check the claim — builder

- **Who**: builder, `S_b0`.
- **Calls**: `talita task show TSK04`; `talita claim show TSK04`, whose `by` and
  `session` are its own (`k3f9ds-b-tsk04-0`, `S_b0`). A mismatch: the builder
  stops, writes `report0.md` saying why, and touches nothing.
- **Status**: `executing` =. **Journal**: —. **Runtime**: —.
- **Hands to**: builder (W9).

### W9 Steps and evidence — builder

- **Calls**, per step in order: `step begin TSK04 STP-01`, then
  `step done TSK04 STP-01`, or `step skip|fail TSK04 STP-02 --deviation "…"`;
  a new step after approval is `step add … --deviation "…"`. Per criterion:
  `evidence run TSK04 ACCEPT-01` (or `evidence override … --reason`,
  `criterion defer … --reason --follow-up <TSK>`,
  `criterion explain … --failure-reason`). Long jobs: `claim renew TSK04 --lease 2h`.
  Learnings: `note add TSK04 --body "…"`.
- **Status**: `executing` =. **Journal**: `commented` per note; nothing else
  (steps and evidence are not journaled).
- **Files**: the task; the code. **Hands to**: builder (W10).

### W10 Self round and finish — builder

- **Calls**: `talita round file TSK04 --kind self --focus spec-compliance --verdict ok|changes-needed [--notes "…"]`;
  `talita task finish TSK04` (gates `steps.settled`, `evidence.attached`,
  `criteria.proven`, `self_round.filed`, `task.claimed`).
- **Verdict**: the builder's progress report on its own work, not a review. `ok`
  = nothing found; `changes-needed` = found and fixed, with a one-line note of
  what was fixed. `finish` follows either way: the round needs to exist, not say
  `ok` (ADR 0017).
- **Status**: `executing` → `code-review`.
- **Journal**: `round_filed` (note `self`), then `review_requested`.
- **Runtime**: builder row `idle`, keeps the hold.
- **Files**: the task; writes `<round>/report0.md`. **Hands to**: orchestrator.

### W11 Dispatch the review — orchestrator

- **Calls**: waits for the task to leave `executing`, then for `report0.md` for
  up to about 5 minutes; a `report0.md` while still `executing` ends the wait
  with no grace (stop-short, § 3); a missing one is noted (`talita note add TSK04 --body
  "<agent> left no REPORT"`). `talita task show TSK04` reads `code-review` (any
  other status: § 3); `hugo mux tab close <tab>` only once REPORT exists or the
  grace has run out. Once per run:
  `hugo mux agent list`, `talita session new --as k3f9ds-r --role reviewer` with
  `--model <m> --harness <h> --native-session <N_r>`
  (`S_r`; `N_r=$(hugo --native-id --harness <h>)`),
  `talita crew join k3f9ds-r --role reviewer --model <m> --harness <h> --native-session <N_r>`, the tab
  (`hugo mux tab open`) with `TALITA_SESSION=S_r` and `TALITA_NATIVE_SESSION=N_r` (`@native-id@`
  substituted), `hugo mux agent start`. Later tasks: `/clear` it, wait for idle,
  then for the pane's native id to move; the moved id is the reviewer's from then on.
  Each round: `talita crew assign k3f9ds-r TSK04`;
  `talita crew leave k3f9ds-b-tsk04-0`; then the full prompt
  `Run talita --skill reviewer and follow it. Task: TSK04. Brief: <round>/review-brief1.md.`
  The prompt is sent every round — the first, each later round, and each one after a
  `/clear` — not only when the reviewer starts: its context carries no later round's
  brief, and a `/clear` empties it.
- **Status**: `code-review` =. **Journal**: —.
- **Runtime**: reviewer row holds `TSK04`, `reviewing`; builder row removed.
- **Files**: writes `<round>/review-brief1.md`, the external round `r` = 1's brief: the
  `REPORT` of the last builder job (`REPORT=report0.md`, job `k` = 0),
  `OUTFILE=<round>/review1.md`, `INPUT=<round>/round1.json`,
  `FOCUS=spec-compliance`. A task resumed straight into Review, with no builder job in
  this run, names no REPORT and says so; it waits for none. **Hands to**: reviewer.

2- and 1-agent crews: the orchestrator reviews. Once per run
`talita session new --as orchestrator --role reviewer` (`S_ro`); each round
`talita crew assign orchestrator TSK04 --review`. W12–W13 then run with
`--role reviewer --session S_ro` and the orchestrator's own `--model`,
`--harness` and `--native-session` (`TALITA_*`) on every call.

### W12 Review round — reviewer

- **Who**: reviewer, `S_r`.
- **Calls**: `talita task show TSK04`; `git diff`, `git status`; the gate;
  then `talita round file TSK04 --input <round>/round1.json`. Optional:
  `finding open TSK04 --severity <s> --description "…"`,
  `comment add TSK04 FIND-01 --body "…"`. Budget: `talita round show TSK04`
  (the external rounds filed) against `review.max_rounds` in `task show`, not
  `run show`, whose `spent` counts the round in flight while any row reviews.
- **Clone**: `git stash`, `git checkout -- <path>`, `git restore`, `git reset`
  and `git clean` are forbidden in the reviewer's own work in the shared clone:
  it holds the run's records (`coding-crew/`) and the build's uncommitted diff.
  To show a test fails without the change, the reviewer uses a throwaway
  worktree at HEAD — `git worktree add <tmp> HEAD` with `<tmp>` outside the
  clone, copy in only the new or changed tests, run them there, then
  `git worktree remove <tmp>`.
- **Criteria**: read every criterion's `status` in `task show`: a `failed` one
  is a finding of severity `high`, naming the criterion, its `failure_reason`
  and its `verification` — never a pass. At the budget's last round it
  escalates like any high finding (W18), it is not settled (W18a).
- **Status**: `code-review` =. **Journal**: `round_filed` (note
  `external 1`, focus, verdict), `finding_raised` per finding.
- **Runtime**: reviewer row `idle`, keeps the hold; `round`, `budget`,
  `findings` refreshed.
- **Files**: writes `review1.md` (`D<n>` sections, `VERDICT:` line) and
  `round1.json`; the task gets round 1, `FIND-nn` (output `refs` maps
  `D1` → `FIND-01`). **Hands to**: reviewer (W13).

### W13 Verdict — reviewer

One of four, by the round's verdict and the budget:

| Verdict, budget | Call | Status | Journal | Runtime | Next |
|---|---|---|---|---|---|
| `ok`, no open finding, no criterion failed (`review.criteria_not_failed`) | `talita task pass-review TSK04` | `code-review` → `done` | `completed` | every row holding `TSK04` released, `idle`; queue `done` | W16 |
| `changes-needed`, budget left | `talita task request-changes TSK04` | `code-review` → `remediating` | `changes_requested` | derived | W14 |
| `changes-needed`, budget spent, a high finding open | `talita task escalate TSK04` | `code-review` → `needs-human` | `escalated` | rows released | W18 |
| `changes-needed`, budget spent, the W18a predicate holds | none: the reviewer reports back, or its verdict call is refused | stays `code-review` | `round_filed` and `finding_raised` per finding; no verdict event | reviewer `idle` | W18a |

Gates on all of them: `review.independent`, `review.round_current`,
`review.round_owner`. With the budget spent no round can be filed and the
entry's round is its filer's to give; a replacement whose dead predecessor
filed the last round escalates when a high finding is open (`talita task
escalate TSK04` → W18), and that escalation rests on the record it holds (W25).
With the W18a predicate holding, the orchestrator settles it and sends no
replacement, the record alone proving the last round, OUTFILE or not. Never
over a reviewer still `working`: it re-arms the wait.
**Hands to**: orchestrator, which waits for `review1.md` and the status.

- The wait is over and the status has not moved to `done`, `remediating` or
  `needs-human`: read `talita round show TSK04` and `hugo mux agent list`. A
  reviewer still `working` re-arms the wait, even when the last round is filed.
  Settle on the record only once it has reported back or is gone (`crew leave`d,
  or out of `hugo mux agent list`): when the W18a predicate holds, that is the
  last round and the orchestrator settles it (W18a), OUTFILE or not. An OUTFILE with
  no `VERDICT` line after that last round file is settled only when the W18a
  predicate holds and the reviewer replied `last-round`, the reply for a call
  refused at the spent budget, with no high finding in the refused call's input:
  the verdict call itself — `request-changes` or `pass-review` — or any call whose
  remedy is `talita task escalate` (a `round file`, say). That is not a refusal
  of the review, settle it, and W26's refusal route does not apply. An OUTFILE
  naming `escalate` is not a refused call — `escalate` passes every gate at the
  spent budget — and is not settled here. A refusal naming `task.cancelled` is
  the cancel row whatever round was filed. A reply of `refused` — `finding
  dismiss`, a harness permission prompt — keeps W26's refusal route's stop, to
  the human. The reply word reaches the orchestrator where the reviewer's final
  message does; in the 3-agent crew the reply stays in the reviewer's pane and
  `hugo mux` gives only a state, so it reads which call the OUTFILE names
  instead: the verdict call or a call whose remedy is `talita task escalate`
  reads as `last-round`, `finding dismiss` or a permission prompt as `refused`.
  Otherwise, in the 3-agent crew, a filed external round without a verdict verb is
  the Reviewer-gone-after-round-file row; no external round filed is the
  Reviewer-gone-before-round-file row.

### W14 Fix job — fresh builder

- **Who**: orchestrator, then builder `k3f9ds-b-tsk04-1`, `S_b1` (≠ `S_b0`).
- **Orchestrator calls**: the baseline — W7's file if it is there, a fresh
  `git status --porcelain` written to
  `$(git rev-parse --git-dir)/crew-baselines/TSK04.txt` if the settle at W16
  removed it (the task's code is reverted by then, so the list is other work
  alone), taken before the tab opens; then, when the task has one, its saved patch
  `$(git rev-parse --git-dir)/crew-baselines/TSK04.patch` applied with
  `git apply --3way`, so the fix works on the reviewed code and a patch that does
  not apply stops the run and asks the human; the apply runs only while the
  patched paths are clean in the tree. The order after the apply is W21's:
  read its exit status and run `git ls-files -u -- <patched paths>` before any
  unstage, because `git reset -q --` clears the unmerged index stages and a
  check after it reports nothing. Only when the apply exited 0 and no path is
  unmerged does it land: the restored paths are unstaged as soon as it lands
  (`git reset -q -- $(git apply --numstat <patch> | cut -f3-)`, the worktree
  untouched), and the patch is deleted as soon as it lands, so no later
  fix job re-applies it over the fix builder's work. When it exited non-zero or
  any path is unmerged, the apply is not atomic either: after every apply, as
  W21 says, undo a conflicted restore before stopping — `git checkout HEAD --`
  the patched paths HEAD holds, `rm -r --` the paths the patch created that HEAD
  lacks, `git reset -q --` the patched paths — keeping the patch and naming it
  in the report;
  `hugo mux agent list`;
  `talita session new --as k3f9ds-b-tsk04-1 --role builder` with
  `--model <m> --harness <h> --native-session <N_b1>` (`N_b1=$(hugo --native-id --harness <h>)`);
  `talita crew join k3f9ds-b-tsk04-1 --role builder --model <m> --harness <h> --native-session <N_b1>`;
  `talita crew assign k3f9ds-b-tsk04-1 TSK04`; `talita task show TSK04` reads
  `remediating` before the tab opens; tab, start, prompt with
  `<round>/brief1.md`, the fix job `k` = 1's brief (`REPORT=<round>/report1.md`).
- **Builder calls**: `talita task show TSK04` reads `remediating` and
  `talita claim show TSK04` is `S_b0`'s claim, not `S_b1`'s; per finding
  `finding resolve TSK04 FIND-01 --resolution "…"` or
  `finding dismiss TSK04 FIND-02 --reason "…"`; `evidence run TSK04 <ACCEPT>`
  for each criterion the fix touches; `talita task re-review TSK04` (gates
  `review.findings_closed`, `criteria.proven` — no criterion failed —,
  `remediation.session_distinct`). No claim: it stays
  with `S_b0`, and `claim take` refuses a `remediating` task (`claim.status`).
- **Status**: `remediating` → `code-review`.
- **Journal**: `finding_resolved` per finding, `remediated` (note
  `after round 1`).
- **Runtime**: fix row holds `TSK04`, `executing`, then `idle`.
- **Files**: the task (`review.re_reviews[]` gains `{at, after_round: 1, by,
  session: S_b1}`); the code; `report1.md`. **Hands to**: orchestrator.

### W15 Next round — orchestrator, then reviewer

- **Orchestrator**: waits for the task to leave `remediating`, then for
  `report1.md` with W11's grace (a `report1.md` while still `remediating` ends
  the wait with no grace: the fix stopped short, § 3; no claim release, `crew leave`, then Fix again with the next `k` or `run stop`), reads `code-review`, closes the tab (once REPORT
  exists or the grace has run out), `talita crew leave k3f9ds-b-tsk04-1`, writes `review-brief2.md`, the external
  round `r` = 2's brief (the `REPORT` of the last builder job, `report1.md`;
  `OUTFILE=review2.md`, `INPUT=round2.json`, `FOCUS=fixes`: the diff since the
  last external round and its regressions, for every round from 2 on — ADR 0025
  amended 2026-12-14),
  `talita crew assign k3f9ds-r TSK04`, then the full prompt again (W11).
- **Reviewer**: W12 and W13 again, round `r+1`, same `S_r`. A finding in that
  diff or a regression is filed as a finding; a new low or medium finding
  outside it is recorded in the round's notes as an observation for an item,
  not another round of work — until the follow-up adds the orchestrator's item
  write, the observation stays in the notes (ADR 0025 amended 2026-12-14); a
  high finding stays the reviewer's to escalate. A clean round may be
  `talita round file TSK04 --kind external --focus fixes --verdict ok`.
- Loop W13 → W14 → W15 until `done` (W16, or W18a when its last-round predicate
  holds) or a high finding escalates (W18).

### W16 Pass and commit — orchestrator

- **Calls**: `talita task show TSK04` reads `done`;
  `git status --porcelain` — the task's paths are those the baseline at W7 did
  not hold, plus its task file `coding-crew/work/TSK04-*.json` and
  `activity.json` + `runtime.json`; the project's gate, as `AGENTS.md` names it
  (the commit's claim); `git add -- <paths>`;
  `git commit -m "<subject>" -m "<body names TSK04>" -- <paths>`; `git push`.
  Then the baseline file W7 wrote is deleted, and a saved patch with it
  (`$(git rev-parse --git-dir)/crew-baselines/TSK04.patch`): the task is settled,
  and its work is in the commit.
- Other work in the list, which the baseline held, is not TSK04's: it stays in
  the tree, uncommitted, and the report names it.
- An absent baseline is a defect — W7, W14 and W21 take one on every path — and
  the boundary cannot be drawn without it: settle TSK04's task file and the two
  records alone, revert nothing, name the other work in the report, and stop for
  the human.
- A refused push is reported and stops the run (W17); it is never forced.
- **Every other exit** — `needs-human`, cancelled, blocked or failed (the gate
  above): the orchestrator saves TSK04's code first, so a resume continues from
  it instead of rebuilding from HEAD. The patch holds the code paths alone:
  TSK04's paths less its task file `coding-crew/work/TSK04-*.json` and the two
  records `activity.json` + `runtime.json`, whose own commit rewrites them, so
  they never match the index when the patch is applied later. The diff is written
  to a temp file and replaces TSK04's patch only when it is non-empty and names
  the code paths; an exit after a restore, with no new code, keeps the earlier
  patch. `git add --intent-to-add -- <paths>` for each path the task created,
  `git diff --binary HEAD -- <paths> >
  "$(git rev-parse --git-dir)/crew-baselines/TSK04.patch.tmp"`, then
  `git reset -- <paths>` for those created paths; the patch holds the tracked
  diff and the created files, lives beside the baseline file, and the report
  names it and its path, and says when the earlier patch was kept. It commits
  TSK04's task file and the two records on
  their own, as a `chore:` commit naming the exit, and reverts its code by name,
  from HEAD — `git checkout HEAD -- <paths>` for each tracked path it changed or
  deleted: a restored task's patched paths are staged, and a plain
  `git checkout -- <path>` writes the staged content back and fails where the
  deletion is staged — `rm -r -- <paths>` for each directory it created
  (`git status --porcelain`
  marks one with a trailing `/`; `rm` alone refuses a directory), `rm -- <paths>`
  for each file — then deletes the baseline file, so the next task starts on a
  clean tree (D-F4). What the baseline held is left untouched. An absent
  baseline is the same defect: commit the task file and the two records alone,
  revert nothing, name it in the report, and stop. The patch stays: a
  `needs-human`, blocked or failed task may be resumed, and W14 and W21 put it
  back once, deleting it when the apply succeeds. A cancelled task settles, so
  its patch is deleted too.
- **Status**: `done` =. **Journal**: —. **Runtime**: —.
- **Hands to**: orchestrator, W6 for the next task, or W17.

### W17 Stop the run — orchestrator

- **Calls**: `talita run stop --why "queue done"`; then
  `git add -- coding-crew/activity.json coding-crew/runtime.json` and
  `git commit -m "chore: record the run's stop" -- coding-crew/activity.json coding-crew/runtime.json`
  (skipped when nothing changed). Then `hugo mux tab close` for every tab the run
  opened that is still up — the reviewer's, a builder's or fix builder's whose
  job died — and its own pane last (TSK33).
- **Runtime**: `stamp {runs: false, why}`; every row `idle`, keeping its hold.
- **Hands to**: the human: a report of done, needs-human and skipped tasks,
  naming any removed batch member whose queue row the orchestrator dropped. The
  native session ids keep the transcripts reachable after the tabs are gone.
- **Two early cases stop the turn only.** When `run start` refuses an active run,
  or when another orchestrator is running it — an agent named `orchestrator` in a
  pane other than the caller's own (W5) — the run belongs to that orchestrator:
  report to the human and end the turn, with no `talita run stop`, no commit of
  the records, and no tab closed.

## 3. Branches

### W18 Budget spent — reviewer escalates

- The round just filed is the last (the external rounds equal `review.max_rounds`),
  verdict `changes-needed`, a high finding open on the task (an earlier round's
  included): W13's `talita task escalate TSK04`. Findings stay open.
- **Status**: `code-review` → `needs-human`. **Journal**: `escalated`.
  **Runtime**: every row holding `TSK04` released.
- **Orchestrator**: names the reason in its report, and the saved patch and its
  path (W16's every other exit), so the human knows the reviewed work is kept; no
  `request-changes`;
  commits TSK04's task file and the two records, and reverts its code (W16's rule
  for every other exit); continues at W6 with the next claimable task — a
  batch member is skipped like a skipped dependent, and the batch's independent
  members run (ADR 0024 amended 2026-12-14). `TSK04`'s dependents stay
  unclaimable. **Hands to**: the human.

### W18a Budget spent, low and medium — orchestrator settles

- **The predicate**: the budget's last external round is filed in this
  `code-review`, and the task's open findings — every open finding, an earlier
  round's included — are low or medium, at least one. With it holding and the
  last round's verdict `changes-needed`, the reviewer gives no transition and
  reports back, replying `last-round` for a call refused at the spent budget
  with no high finding in its input — its verdict call,
  `request-changes` or `pass-review`, or any
  call whose remedy is `talita task escalate`, a `round file` say — or it is gone
  after the round file. An OUTFILE naming `escalate` is not a refused call —
  `escalate` passes every gate at the spent budget — and is not settled here. A
  reply of `refused` keeps W26's stop (3-agent: the call the OUTFILE names, as
  above); one naming
  `task.cancelled` is W24's cancel row, whatever round was filed. **Status** stays `code-review`. Never over a reviewer still
  `working`: it re-arms the wait (W13).
- **Calls**: `talita task show TSK04` reads the open findings; `talita task
  settle TSK04` writes one item per open finding, closes each finding `fixed`
  with resolution `item ITMnn`, journals `item_raised` per item and `settled`, and
  moves the task to `done` in the same locked write. The items are named in the
  report. Then W16 Pass and commit, and W6 for the next task.
- **Status**: `code-review` → `done`. **Journal**: `item_raised` per item,
  `settled`. **Runtime**: every row holding `TSK04` released.
- Gates: `review.round_left`, `review.round_current`, `review.findings_exist`,
  `review.finding_high` (ADR 0025). A high finding is W18 instead.
- **Hands to**: W16.

### W19 Resume — human, written by a planner

- **Who**: the human decides; a planner, in a new interactive session `S_c2`.
- **Calls**: `talita task resume TSK04 --instructed-by <human> --reason "…" [--grant-rounds <n>]`.
- **Status**: `needs-human` → `executing`, or → `remediating` when a finding
  is open. **Journal**: `resumed` (note: instructed by, reason), then
  `released` if a claim was removed.
- **Runtime**: rows holding `TSK04` released. **Files**: the task: claim
  removed (kept into `remediating`); `review.max_rounds` raised by `n` when
  given, and raised to one past the rounds filed when the budget is spent and
  no grant is given: a resume keeps a round to file (TSK19).
- **Open findings** (ruled 2026-11-29, A7): when the escalation left findings
  open, `resume` returns the task to `remediating` instead and keeps the
  claim; the next job is a fix job (W14), not a takeover.
- **Hands to**: an orchestrator, through a run's queue: a fix job (W14) when
  `remediating`, a takeover (W21) when `executing`.

### W20 Reopen — human, written by a planner

- **Calls**: `talita task reopen TSK04 --instructed-by <human> --reason "…" [--grant-rounds <n>]`.
- **Status**: `done` → `executing`. **Journal**: `reopened`, then `released`
  if a claim was removed. **Runtime** and **Files**: as W19, without the
  claim's rules: the grant is the same, `--grant-rounds <n>` or the one round
  a spent budget implies (TSK19). **Hands to**: W21.

### W21 Takeover — builder, new session

- **When**: an `executing` task with no claim (after W19, W20) or an expired
  lease (W25), and no `blocked` overlay.
- **Orchestrator**: puts the task in a run (`run start --task TSK04` or
  `queue add TSK04`); `queue show` lists it first; `claim show TSK04` shows no
  live claim. Before the takeover, the mux is asked about the claim's builder: no
  claim at all names no builder, so there is nothing to ask; an expired lease
  names one, and it may be alive — `hugo mux agent get "<claim.by>"`, then one
  action per answer, each the builder row of W25:
  - `agent.not_found`: gone; the takeover below, with the next builder name
    (`<tag>-b-tsk04-<k>`, the next job number `k`).
  - listed `working`: it holds the job; poll `hugo mux agent get "<claim.by>"` and
    `talita task show TSK04`: the task leaving `executing` ends the job —
    `code-review`: go on at W11. No REPORT is waited on: this run never briefed it.
  - listed `idle` or `gone` while the task is still `executing`: dead. Prompt it
    once, as W7 prompts, with a fresh `brief<k>.md` — the next job number `k` —
    naming its own `REPORT=<round>/TSK04/report<k>.md`. Taken, `working`: wait as
    above. Still `idle` or `gone` with the task still `executing`:
    `talita crew leave "<claim.by>"`, then the takeover below. A `crew.unknown`
    refusal of that leave is not a stop: a builder of an earlier run has no row
    in the record `run start` wrote — the mux check itself decides.
  - listed `blocked`: `talita run stop --why "<b> blocked"`; the human decides;
    never answer the prompt. An earlier run's builder has no row in the record
    `run start` wrote, so stalling it is refused `crew.unknown`. The mux answering
    any other error: `talita run stop --why "hugo mux agent get failed for <claim.by>"` and
    ask the human.
  - A crew with no builder (the orchestrator built in its own pane, W7): no
    mux check; Resume goes on as the builder.

  Take over only while `talita task show TSK04` still reads `executing`: any
  other status is its own branch above. Then W7 with the next builder name and a
  new session `S_b2`: the claim take runs under that builder's identity, and
  `task start` is skipped. The
  baseline is the file W7 wrote
  (`$(git rev-parse --git-dir)/crew-baselines/TSK04.txt`), not a fresh
  `git status --porcelain`, which reads the task's own work as other work. No
  such file — a fresh clone, or a task whose work was reverted and its baseline
  deleted (the escalation at W18, the reopen at W20) — take a fresh one first,
  since nothing in that tree is TSK04's earlier work, then apply its saved patch,
  if it has one (W16's every other exit) with `git apply --3way`, so the takeover
  continues from the reviewed work. The apply runs only while the patched paths
  are clean in the tree; a patch that does not apply stops the run and asks the
  human; it is never forced. The order after the apply is the guard: read its
  exit status and check for unmerged paths with
  `git ls-files -u -- <patched paths>` before any unstage, because
  `git reset -q --` clears the unmerged index stages and a check after it
  reports nothing. Landed, the apply exited 0 and no path is unmerged: the
  restore stages every patched path, so unstage them as soon as it lands
  (`git reset -q -- $(git apply --numstat <patch> | cut -f3-)`, the worktree
  untouched) or W16's revert writes the staged content back instead of HEAD's,
  and the patch is deleted as soon as it lands. Conflicted, it exited non-zero or
  any path is unmerged: `git apply --3way` is not atomic when HEAD moved under a
  patched path — it writes conflict markers into the file, leaves the index
  unmerged and exits 1 — so undo the restore before stopping:
  `git checkout HEAD --` the patched paths HEAD holds, `rm -r --` the paths the
  patch created that HEAD lacks, `git reset -q --` the patched paths — keeping
  the patch and naming it in the report. Never the reverse: unstaging first
  clears the stages the check reads, and the undo then wipes the tree.
- **Builder calls**: W8, then W9 from the first step not done, then W10.
- **Status**: `executing` =. **Journal**: `claimed`. The note
  `took over from <actor>` is written only when a holder existed (an expired
  lease, W25); after W19 or W20 the claim was released, so the claim is plain
  (ruled 2026-11-29, Q6). **Runtime**: the row holds `TSK04`, `executing`.
- **Files**: the claim's `by` and `session` become the new ones: `S_b2` is the
  execution session and may not remediate; `S_b0` may.

### W22 Block and unblock — any actor

- **Calls**: `talita task block TSK04 --reason "…"`; later
  `talita task unblock TSK04`.
- **Status**: =, overlay `blocked` set, then cleared. **Journal**: `blocked`,
  `unblocked`. **Runtime**: `claimable` false while blocked.
- A blocked task refuses `claim take`, a takeover included. The orchestrator
  skips it in order and names it in its report; a builder that refuses for a
  reason the docs settle gets `task block` from the orchestrator, which then
  commits its task file and the two records and reverts its code (W16's rule for
  every other exit).

### W23 Defer and undefer — any actor

- **Calls**: `talita task defer TSK04 --reason "…"`; `talita task undefer TSK04`.
- **Status**: =, overlay `deferred`. **Journal**: `deferred`, `undeferred`.
  **Runtime**: `claimable` false while deferred. The orchestrator skips it.

### W24 Cancel mid-run — any actor

- **Calls**: `talita task cancel TSK04 --reason "…"`.
- **Status**: =, overlay `cancelled` (terminal). **Journal**: `cancelled`,
  then `released` with a live claim. **Runtime**: rows holding `TSK04`
  released; `claimable` false.
- Every later write on `TSK04` is `task.cancelled` (4). A running builder's
  next call is refused; it stops and says so in its report.
- **Orchestrator** (ruled 2026-11-29, Q5): `talita crew leave` each builder the
  orchestrator started for `TSK04`, and closes their tabs. The cancel already
  cleared the holds; the run's reviewer and the orchestrator's own row stay.
  It commits the task file and the two records and reverts the code (W16's rule
  for every other exit), `talita queue drop TSK04`, and continues at W6 with the
  next task. A cancelled batch member is skipped, not a stop: the batch's
  independent members run; once released, the human removes it from the batch
  on their word (`talita batch remove <BAT> --task TSK04 --instructed-by
  <human>`) when the batch should stop reading `stuck` (ADR 0024 amended
  2026-12-14).

### W25 Lease expiry — orchestrator

- **Builder blocked** (a dialog): `talita crew stall <b>`;
  `talita run stop --why "<b> blocked"`; the human decides. Row `blocked`.
- **Builder dead, lease live**: wait until `talita claim show TSK04` shows the
  lease passed. `executing`, claim held.
- **Builder dead, lease passed**: `talita crew leave <dead>`; W21.
- **Builder alive, job long**: it calls `talita claim renew TSK04 --lease 2h`
  itself (W9).
- **Reviewer gone before `round file`**: re-prompt it; else `talita crew leave`
  the dead reviewer first, then a new reviewer `k3f9ds-r-2` with a new session,
  `crew join`, W12: a row that still reviews would keep a round in flight and
  the budget would read one high.
- **Reviewer gone after `round file`, before its verdict**: re-prompt the same
  pane; else `talita crew leave` it, and a replacement `k3f9ds-r-2` with a new
  session, `crew join`, W12: it files a fresh round and gives the verdict, and
  that round spends budget like any other (ruled 2026-11-30; `review.round_owner`
  holds, because the fresh round is the replacement's). When the dead reviewer
  filed the budget's last round, no round can be filed: the replacement
  escalates instead (`talita task escalate TSK04`), and the human decides at
  `needs-human` (W18).

### W26 A refused call

The envelope is `{"ok":false,…,"error":{"code","message","gates"?,"remedy"?}}`.
Read `error.gates` and `error.remedy`; act on the remedy if it is the caller's,
else stop and report. Never edit the task file.

| Call | Code (exit) | Remedy |
|---|---|---|
| a write with no `TALITA_SESSION` and no `--session` | `identity.missing` (5) | `talita session new --as <a> --role <r>`, then the call with `--session <s>` |
| the builder calls `talita task pass-review TSK04` | `role.wrong` (5) | the role that owns it: a reviewer session |
| a human calls `talita task approve TSK04 --role human` | `actor.not_agent` (5) | a planner: `task approve TSK04 --instructed-by <human>` |
| a human calls `talita task unapprove TSK04 --role human` | `actor.not_agent` (5) | a planner: `task unapprove TSK04 --instructed-by <human> --reason <t>` |
| `task finish` from a session that is not the claim's | `claim.not_holder` (5) | `talita claim show TSK04` |
| `task re-review` from `S_b0` | `gate.refused` (4), `remediation.session_distinct` | a fix job with a new session (W14) |
| the verdict from a session other than the round's, budget left | `gate.refused` (4), `review.round_owner` | `talita round file TSK04 --input <round>` (W25) |
| the verdict from a session other than the round's, budget spent | `gate.refused` (4), `review.round_owner` | `talita task escalate TSK04` (W25) |
| `round file`, budget spent | `review.budget_spent` (4) | the entry's verdict (W13), or from a session that did not file the entry's round, `talita task escalate TSK04` (W25); with the W18a predicate holding and no high finding in the refused call's input the orchestrator settles it (W18a); a high finding open or in that input is the reviewer's escalation (W18); with the predicate not holding otherwise, W26's stop |
| `task finish` with a step unsettled | `gate.refused` (4), `steps.settled` (every failing gate listed) | settle each gate, then `finish` again |
| a content write after approval | `section.frozen` (4) | a child task: `task create --parent TSK04` |
| a write while `runtime.json` does not parse | `store.unreadable` (7) | `talita run refresh --rebuild` (orchestrator or human): the record moves to `runtime.json.bad-<stamp>`, a fresh one is written with no run active |
| a write while the journal holds a line it cannot read | `store.unreadable` (7) | `talita journal repair` (orchestrator or human): bad lines move to `activity.json.bad-<stamp>` |
| `claim take` or `task start` with a dependency's file corrupt | `store.unreadable` (7), the file named | `git checkout -- <path>` |
| `queue show` or `run show` while a batch file does not parse | `store.unreadable` (7), the file named, rows unmarked | `git checkout -- <path>` |
| any write while another holds the lock | `conflict.lock` (6) | retry the same call |

A refused write writes nothing: `runtime.json` is validated before the task
and the journal are touched.

Ruled 2026-11-29 (schema): a write over a file whose `schema_version` is
newer than talita knows is refused, `store.unreadable` (7), remedy
`upgrade talita`; nothing is written. Unknown fields are carried through a
save.

### W27 Unapprove — human, written by a planner

- **When**: the task is `approved` and has no live claim — after W4 and before
  W7 starts it. A change found in that window does not need cancel-and-recreate.
- **Who**: the human decides; a planner calls, with the human's name and the
  reason.
- **Calls**: `talita task unapprove TSK04 --instructed-by <human> --reason "…"`.
  Gates: `claim.held` (no live claim), `human.instructed`.
- **Status**: `approved` → `groomed`. **Journal**: `groomed` (note:
  instructed by, reason), then `released` if an expired claim was removed.
- **Runtime**: derived; `claimable` false; rows holding `TSK04` released.
- **Files**: the task: `planned_by` cleared; intent, scope and criteria are
  writable again. Dependents are untouched.
- **Hands to**: the planner, W2–W4: the task is groomed and approved again. A
  live claim refuses it (`claim.held`); after `start` the status is `executing`
  and the child task stays the route (TM § 9).

## 4. Interactive mode

One human and one agent; no hugo, no orchestrator, no run. The same task, the
same calls, these differences:

- **No `runtime.json`.** W5, W6, W7, W11, W17 and every `crew`/`queue` call
  drop out. Task verbs refresh a record only when one exists. Budget comes
  from `talita round show TSK04` against `review.max_rounds` in `task show`.
- **No round folder.** Briefs and reports are the conversation; the
  reviewer's round input is a file of the agent's choosing, or stdin
  (`--input -`).
- **The claim and the start.** No orchestrator makes them: the agent claims and
  starts under the builder's identity itself, before W8's check
  (`talita claim take TSK04 --lease 2h`, `talita task start TSK04`, both with
  `--role builder --session S_b0`).
- **Sessions.** The agent mints each by `session new` and passes
  `--session` on every write (or exports it in a shell that persists): `S_c`
  for W1–W4 and W19–W20 as `planner`; `S_b0` for W8–W10 as `builder`; `S_r`
  for W12–W13 as `reviewer`; `S_b1` for W14 as `builder`. The gates compare
  sessions, so each act needs its own.
- **Who reviews.** The same agent, in a separate session with role reviewer:
  `talita session new --as <agent> --role reviewer` (`S_r`). Independence
  compares sessions, so `S_r` ≠ `S_c` and ≠ `S_b0` suffice. The human approves
  the verdict and may reopen (W20). Ruled 2026-11-29, Q1.
- **The human** calls talita directly only for overlays, notes, questions and
  comments (`--role human`, no session). Every decision verb goes through the
  agent with `--instructed-by`.

## 5. Handoff map

Each edge: the call, then the role that hands off → the role that acts next.

```mermaid
stateDiagram-v2
    direction TB
    state "code-review" as code_review
    state "needs-human" as needs_human

    [*] --> draft : W1 task create (planner)
    draft --> groomed : W3 task groom (planner)
    groomed --> approved : W4 task approve (human → planner → orchestrator)
    approved --> groomed : W27 task unapprove (human → planner)
    approved --> approved : W7 claim take (orchestrator, as the builder)
    approved --> executing : W7 task start (orchestrator, as the builder)
    executing --> executing : W21 claim take, takeover (orchestrator → new builder)
    executing --> code_review : W10 task finish (builder → orchestrator → reviewer)
    code_review --> done : W13 task pass-review (reviewer → orchestrator)
    code_review --> remediating : W13 task request-changes (reviewer → orchestrator → fix builder)
    remediating --> code_review : W14 task re-review (fix builder → orchestrator → reviewer)
    code_review --> needs_human : W18 task escalate (reviewer → orchestrator → human)
    needs_human --> executing : W19 task resume (human → planner → orchestrator)
    needs_human --> remediating : W19 task resume, findings open (A7)
    done --> executing : W20 task reopen (human → planner → orchestrator)
    done --> [*] : W16 commit (orchestrator)
```

Overlays (W22–W24) ride beside any status; any actor sets them.

## 6. Open questions

Q1–Q6 were ruled by the human on 2026-11-29; the docs now agree.

- **Q1 Who reviews in interactive mode.** Ruled: the same agent, in a separate
  reviewer session; the human approves and may reopen (§ 4; task-model.md
  § 11.2 and § 12, roles.md).
- **Q2 `reopen`'s gate.** Ruled: `human.instructed`, as commands.md; the task
  model's table now says so.
- **Q3 The orchestrator's actor id.** Ruled: `orchestrator`; the run tag names
  only the agents it starts (orchestrator.md § Names, the skill).
- **Q4 The fix builder's actor in the README's full unit.** Ruled: each fix job
  is a fresh builder actor with its own `crew join` (README).
- **Q5 A task cancelled mid-run.** Ruled: W24 (orchestrator.md § When it goes
  wrong, the skill).
- **Q6 The takeover note with no prior claim.** Ruled: plain claim after
  resume or reopen; the note only when a holder existed (W21, ADR 0018).
