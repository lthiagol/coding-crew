# The orchestrator's job

Accepted, unit O1, 2026-11-24: the human took every recommendation of § Open questions. O2 builds from it:
talita's side is built (O2a: Q5, Q8, Q12), hugo's identity (O2b: Q7), and the shipped skills
(`crates/talita/skills/`, O2c) follow this loop.

Sources: [roles](../roles/roles.md), [task model](../tasks/task-model.md) §§ 3–4
and 11.2, [talita commands](../talita/commands.md), [mux verbs](mux.md), ADRs
[0011](../decisions/0011-flow-files.md), [0015](../decisions/0015-identity.md),
[0017](../decisions/0017-review-record.md),
[0018](../decisions/0018-runtime-and-journal-writers.md),
[0020](../decisions/0020-claims-and-leases.md),
[0027](../decisions/0027-the-multiplexer.md), [screens](screens.md#starting-the-orchestrator).

## What the agent gets

- `s` opens a tab through the mux it chose ([mux.md](mux.md); herdr and rex are
  its backends), carrying `HUGO_MUX` so the run's verbs keep answering it, puts
  the session's crew in `HUGO_CREW` (agents with
  harness, model and effort; `round_limit`; `order`; `raul`), and prompts:
  "You are the orchestrator for this session. Run `talita --skill orchestrator`:
  it prints your crew and the orchestrator's skill. That skill is your role and
  your instructions until the run ends. Project: <path>. Work, in order: <ids>."
- `talita --skill orchestrator` prints the crew: each agent's start kind, args and
  env, and `none` for a role the crew leaves out. Each agent's env also carries
  `TALITA_MODEL=<model>`, `TALITA_HARNESS=<harness>` and
  `TALITA_NATIVE_SESSION=@native-id@`, so its talita events name the model,
  harness and transcript they ran on; the orchestrator substitutes the id it
  minted for the token (§ Identity). A harness with no session flag prints
  `native: no session flag` instead. Then the skill.
- hugo claims nothing, runs no round and writes no record. The loop below is the
  orchestrator's.

## The skills

`talita --skill` lists them; `talita --skill <role>` prints one.

| skill | for |
|---|---|
| `talita --skill orchestrator` | runs the build, review and fix loop |
| `talita --skill builder` | builds one job, and fixes what a review found |
| `talita --skill reviewer` | reviews the change |
| `talita --skill planner` | plans the work with the human, before it starts; talita role `planner`. Prints no crew: it never approves, claims or dispatches |

## Identity

- hugo mints the orchestrator's session at `s` (Q7, built in O2b) and puts
  `TALITA_ACTOR=orchestrator`, `TALITA_ROLE=orchestrator` and `TALITA_SESSION` in
  its tab. Every talita call carries them, as env or flags.
- **`crew join --role` names the crew's role** (`builder`, `reviewer`,
  `orchestrator`), not the caller's. The caller's role comes from `TALITA_ROLE`.
  Do not pass the caller's role as `--role` on a `crew` call.
- Each agent gets its identity in its tab: `hugo mux tab open --label <name> --cwd <dir> --env TALITA_ACTOR=… --env TALITA_ROLE=… --env TALITA_SESSION=…`
  (herdr-crew's `crew_tab` in `lib.sh` takes these). The orchestrator also passes
  each start env line `talita --skill` printed as `--env`, `TALITA_MODEL`,
  `TALITA_HARNESS` and `TALITA_NATIVE_SESSION` among them, so the agent's talita
  events carry its model, harness and transcript. An agent never types a session:
  its skill takes `TALITA_SESSION` and `TALITA_NATIVE_SESSION` from that env. The
  orchestrator captures the session it mints (`S=$(talita session new … | jq -er .data.session)`; a refusal stops the block)
  and passes `"$S"` to the claim, the start and the tab.
- **A fresh session per act that needs one**, so the session gates hold by
  construction: a build job, a fix job, and each act of the orchestrator in the
  one-agent crew. The reviewer is not per act: one session files every round and
  gives every verdict for the run (the table below), and a replacement takes the
  next one.
- **The harness's own session id**, minted per agent and handed over before its
  tab opens (ADR 0021, TSK33). hugo mints the orchestrator's own at `s`, in its
  start args and its tab's `TALITA_NATIVE_SESSION`. The orchestrator mints each
  agent's with `hugo --native-id --harness <h>`, substitutes the printed id for
  `@native-id@` in the crew's start args and start env, and passes `--model`,
  `--harness` and `--native-session` on every `session new`, `crew join`,
  `claim take` and `task start` it runs for that agent. That is D-F13: the first
  write of a session records its identity, so the builder's claim must name the
  builder's model, harness and id, not the orchestrator's, or the builder's own
  first write is refused `identity.conflict`. A harness with no session flag
  has no id to mint: its id is read from `hugo mux agent get <name>`
  after the start and put in the agent's brief, whose calls carry it by flag.
- Actor ids: the mux agent's name, by the rule in § Names (`k3f9ds-b-tsk04-0`,
  `k3f9ds-r`). A builder job is a new actor, because `crew join` refuses an id it already holds.

| agent | mints | lives |
|---|---|---|
| builder, build job | `session new --as <b> --role builder` | one job |
| builder, fix job | `session new --as <b> --role builder` | one job; differs from the claim's session by construction |
| reviewer | `session new --as <r> --role reviewer` | the run; one session files every round and gives every verdict, until a replacement takes the next suffix |
| orchestrator, reviewing (2- and 1-agent crews) | `session new --as orchestrator --role reviewer` | the run; its review verbs carry `--role reviewer --session` by flag, with the session kept in the round folder (`reviewer-session`), as the review verbs need the reviewer role |

### Names

Mux agent names share one namespace across projects and runs (`hugo mux agent get`
and `agent start` take no workspace), task ids restart per project, and the mux takes only
`[a-z][a-z0-9_-]{0,31}`. So the orchestrator names each agent by a rule, which its
skill holds:

- One name per agent it starts, used everywhere for it: the mux label and agent name,
  `TALITA_ACTOR`, `talita session new --as`, and the `crew` verbs. The orchestrator's
  own actor id stays `orchestrator` (hugo mints its session); the rule does not rename it.
- Run tag: the last 6 characters of the orchestrator's `TALITA_SESSION`, taken once
  at run start. Hugo's session is minted with a letter in that seat, so the tag
  starts with a letter; a digit from an older session maps to the letter it stands
  for (`2`→`a` … `7`→`f`).
- Builder `<tag>-b-<tsk>-<k>`; reviewer `<tag>-r`. The task id is lowercased and
  every character the mux refuses becomes `-`, its `.` included: `k3f9ds-b-tsk03-1-0`.
  A task id too long for the 32-character limit is shortened to fit. `k` starts at 0
  for each task; each fix job, retry or takeover takes the next.
- Free before use: `hugo mux agent list` before `talita session new --as`. A name is
  taken if the mux lists it, the crew holds it (its rows in `talita run show`), or this
  run has used it; the agent takes the next suffix (`-2`, `-3`, …). A replacement
  reviewer takes the next suffix too.
- The 1-agent crew starts no mux agent: the same pattern, and no mux check. The
  crew check and the suffix rule still apply.

The round folder's files are named by two counters, and they never mix:

- `k`, the builder job number per task, from 0: the build job is `0`; each fix job, retry or takeover takes the next. It names `brief<k>.md` and `report<k>.md`.
- `r`, the external review round: the external rounds filed + 1, read from `talita round show TSK04` — the rounds of kind `external`; a self round does not count. It names `review-brief<r>.md`, `review<r>.md` and `round<r>.json`, the round's tree snapshot in `$(git rev-parse --git-dir)/crew-baselines/TSK04.tree<r>`, and from round 2 the fixes diff `fixes<r>.diff`.

No single counter serves both: a builder job's brief is `brief<k>.md`, a review brief is `review-brief<r>.md`.

The examples use the tag `k3f9ds`.

## The crew

| agents | builds | reviews | crew rows the orchestrator joins |
|---|---|---|---|
| 3 (one per role) | builder | reviewer | orchestrator; reviewer once per run; a builder per job |
| 2 (orchestrator and builder) | builder | orchestrator, as reviewer (Q5) | orchestrator; builder per job. The orchestrator's row reviews |
| 1 (orchestrator alone) | a builder actor per job, acted for by the orchestrator | the orchestrator, acted for by itself | orchestrator; a builder row per job. The orchestrator's row reviews |

A role the crew leaves out is `none`, and the orchestrator does that part itself.

In the 1-agent crew no mux agent is started for either role. The orchestrator
acts under each role's identity by flag, one fresh session per act:
- Build job: `talita session new --as k3f9ds-b-tsk04-0 --role builder`; `talita crew join
  k3f9ds-b-tsk04-0 --role builder --model <m>`; the builder's calls with
  `--as k3f9ds-b-tsk04-0 --role builder --session "$S"` (`S` from its `session new`); `crew leave` at S5.
  A fix job is `k3f9ds-b-tsk04-1`, and so on: `crew join` refuses an id it already holds.
- Review: the orchestrator's row, `crew assign <orchestrator> TSK04 --review` (Q5, built in O2a).
  Its review verbs carry `--role reviewer --session` by flag, with the session from
  `talita session new --as orchestrator --role reviewer`, kept in the round folder, once per run. The pane
  shows the stage the same way as in the 3- and 2-agent crews.

Row side effects (ADR 0018, `runtime.rs`): `claim take` holds the task and sets
the row executing; `task finish`, `task re-review` and an external `round file`
set it idle and keep the hold; `task pass-review` and `task escalate` release
every row holding the task. A reviewer row, or the orchestrator's row under
`crew assign --review`, is `reviewing` only after `crew assign`.

## The loop

Each step names who acts, the talita calls, what the pane shows from
`runtime.json`, and where it stops.

### S0 Preflight — orchestrator

- `hugo mux check`, once: it answers the mux the verbs talk to and whether it
  hosts the caller; a refusal, or `hosted: false`: stop and say so. Read
  `AGENTS.md`; the tasks and batches are the record.
- `talita project show`. Not managed: stop; the human runs `talita project init`.
- `talita run show`. `run.absent` (exit 3, a fresh project) or `runs: false`:
  go on; a record that does not run is never stopped, `stale: true` or not,
  since `run start` replaces it whole.
  `runs: true`, `stale: false`: a run is live. Another orchestrator is an agent
  named `orchestrator` whose pane is not the caller's own — the one `hugo mux
  check` answered (`data.pane`) — hugo names every orchestrator `orchestrator`,
  so the mux lists the caller too, and the caller's own pane is never the
  second orchestrator. One is named: stop, touching nothing; the
  run is its own (§ Stopping). It names none but the caller's own pane: the run's
  orchestrator is gone, so `talita run stop --why "previous orchestrator gone"` (Q14), then S1.
  A record with no held lease is never stale.
- `stale: true`: `talita run stop --why "previous run stale"`, then S1.

### S1 Open the run — orchestrator

- `talita run start --task TSK04 --task TSK07` — the tasks hugo handed over, in order.
  Before a run, hugo's queue is `talita task list`'s approved, claimable tasks
  and the approved ones that wait on them (screens.md § Before a run), so a
  fresh project can be started.
  It starts with an empty crew: a dead run's rows and holds go; its claims stay in the task files.
- `talita crew join orchestrator --role orchestrator --model <m>` (the actor is hugo's `TALITA_ACTOR`).
- Pane: queue waiting, orchestrator idle, stamp running.

### S2 Pick — orchestrator

- A held task first. A task held by § A gate red on HEAD is `done` and off the
  queue, and its baseline file is still in the git dir. For each `TSK04.txt` in
  `$(git rev-parse --git-dir)/crew-baselines/` whose `talita task show` says
  `done`:
  - If its last note reads `held:`: re-run the gate, then S7 Pass and commit,
    which settles it and deletes the file. A red gate is attributed again (§ A
    gate red on HEAD). Then Pick again.
  - If not, its Pass commit may have landed, and the file is stale or unclear. Stop
    the run for the human, touching nothing: `talita run stop --why "stale baseline
    for TSK04"`, and name it in the report.
- `talita queue show`: an item whose `overlays` hold `blocked`, `deferred` or
  `cancelled` is skipped, whatever its status, and named in the report. An in-flight
  item (status `executing`, `code-review` or `remediating`) with no such overlay
  comes first, in queue order; resume it (§ Resume). Otherwise take the first item
  with `claimable: true`. A task not claimable whose unmet `depends_on`
  (`talita task list`) are all tasks of this run waits on them: it is taken, in
  queue order, once each of them is `done`, and skipped, named in the report,
  when one of them is stuck or was itself skipped this run, so a skip carries
  down a chain. Any other task that is not claimable is skipped,
  not waited for. `claimable` is `approved`-only, so an in-flight task never shows it.
  The waiting lives in this Pick and in hugo only: the record keeps such a task
  `claimable: false`.
- `talita task show TSK04`: read the criteria (the done-when), the steps and the scope.
  On a first start, `review.max_rounds` must equal the round limit (Q6). A task
  found in flight is not skipped for it: `resume` and `reopen` grant the rounds
  the review needs, so a live task's budget may sit past the limit.
- None claimable and nothing in flight: stop (see § Stopping). Each task still
  waiting is named in the report as skipped, with the task it waited on.

### Resume — orchestrator

Reached from S2 for an in-flight task, left by a dead or earlier orchestrator.
`talita task show TSK07` gives the status; `talita round show TSK07` gives the
rounds filed so far.

- `executing`: `talita claim show TSK07`. A resumed or reopened task has no claim
  (Q8, built in O2a), so `claim show` reports none. A live lease: the builder may
  still run; wait for the lease to pass, as § When it goes wrong says. Absent or
  expired: ask the mux about the claim's builder before the takeover. No claim at
  all names no builder, so there is nothing to ask. An expired one names one, and
  it may be alive: `hugo mux agent get "<claim.by>"`, then one action per answer,
  each the builder row of § When it goes wrong:
  - `agent.not_found`: gone; the takeover below, with a new builder under the
    next job number `k` (§ Names).
  - listed `working`: it holds the job; poll `hugo mux agent get "<claim.by>"` and
    `talita task show TSK07`: the task leaving `executing` ends the job —
    `code-review`: go on at S5. No REPORT is waited on: this run never briefed it.
  - listed `idle` or `gone` while the task is still `executing`: dead. Prompt it
    once, as S4 prompts, with a fresh `brief<k>.md` — the next job number `k` —
    naming its own `REPORT=<round>/TSK07/report<k>.md`. Taken, `working`: wait as
    above. Still `idle` or `gone` with the task still `executing`:
    `talita crew leave "<claim.by>"`, then the takeover below.
  - listed `blocked`: `talita run stop --why "<agent> blocked"` and ask the
    human; never answer the prompt. An earlier run's builder has no row in the
    record `run start` wrote, so stalling it is refused `crew.unknown`. The mux
    answering any other error: `talita run stop --why "hugo mux agent get failed for <claim.by>"`
    and ask the human.
  - A crew with no builder (the orchestrator built in its own pane, S4): no
    mux check; Resume goes on as the builder.
  - A `crew.unknown` refusal from that `talita crew leave` is not a stop: a
    builder of an earlier run has no row in the record `run start` wrote. The
    mux check itself decides.

  Take over only while `talita task show TSK07` still reads `executing`: any
  other status is its own branch above. Then the takeover, as S4: a new builder
  session and `talita claim take TSK07 --lease 2h` under that builder's identity
  (`--as`, `--role builder`, `--session "$S"`). Skip `task start`; continue at the
  first step not done. The baseline is the file S4 wrote
  (`$(git rev-parse --git-dir)/crew-baselines/TSK07.txt`), not a fresh
  `git status --porcelain`: a fresh list reads the task's own work as other work,
  and the exit then leaves it in the tree or out of the commit. Absent — a fresh
  clone, or a task whose work was reverted and its baseline deleted (S7's every
  other exit) — take a fresh baseline first, then apply its saved patch, if it
  has one; nothing there is TSK07's earlier work.
- A saved patch, `$(git rev-parse --git-dir)/crew-baselines/TSK07.patch`, is the
  work an escalation reverted (S7's every other exit). A task with one applies it
  with `git apply --3way` before the next job, so it continues from the work its
  rounds reviewed, not from HEAD. The apply runs only while the patched paths are
  clean in the tree —
  `git status --porcelain -- $(git apply --numstat <patch> | cut -f3-)` lists
  nothing. A patched path that is not clean, or a patch that does not apply and
  leaves the paths as they were, stops the run and asks the human, touching
  nothing else: `talita run stop --why "TSK07's patch does not apply"`, with the
  patch named in the report. Never force it. The order after the apply is the
  guard: read its exit status and check for unmerged paths with
  `git ls-files -u -- <patched paths>` (or
  `git diff --name-only --diff-filter=U -- <patched paths>`) before anything
  else, because `git reset -q --` clears the unmerged index stages and a check
  after it reports nothing.
  - Landed, the apply exited 0 and no path is unmerged: unstage the patched
    paths, `git reset -q -- $(git apply --numstat <patch> | cut -f3-)`, which
    leaves the worktree alone. `git apply --3way` implies `--index`, so the
    restore stages every patched path, and the exit's revert reads the index and
    writes the task's content back instead of HEAD's. The patch is deleted as
    soon as it lands too: the work is in the tree then, and a later S6 must not
    put it back over the resumed builder's work.
  - Conflicted, it exited non-zero or any path is unmerged: `git apply --3way`
    is not atomic when HEAD moved under a patched path, and writes conflict
    markers into the file, leaves the index unmerged and exits 1, so undo the
    restore before stopping: `git checkout HEAD -- <path>` for each patched path
    HEAD holds, `rm -r --` each path the patch created that HEAD lacks
    (`git cat-file -e HEAD:<path>` says which), then
    `git reset -q -- <patched paths>` to clear the unmerged index. The patch
    stays, the work is not in the tree, and a later resume tries it again.
    Never the reverse: unstaging first clears the stages the check reads, and
    the undo then wipes the tree.
- `code-review`, no external round filed for this build: S5 from the next round.
  An external round filed without a verdict verb: the session that filed it gives the
  verdict (`review.round_owner`). Re-prompt that reviewer if its pane lives;
  else Q9: a replacement files a fresh round, which spends budget, and gives the
  verdict on it (the ruling of 2026-11-30). If the dead round was the budget's
  last, no fresh round can be filed: the replacement escalates, and S8 follows.
- `remediating`: S6 with a fresh fix builder, then S5 with the next external round, `r+1`.

### S3 Brief — orchestrator

- Two counters, never one (§ Names). A builder job `k` writes `<round>/TSK04/brief<k>.md`: the task id, the files it may touch, the
  decisions already made, and `REPORT=<round>/TSK04/report<k>.md`. The criteria come
  from `talita task show`, not from the brief.
- An external review round `r` writes `<round>/TSK04/review-brief<r>.md`: the `REPORT` of the last builder job —
  `REPORT=<round>/TSK04/report<k>.md` of the highest `k` this task ran — plus
  `OUTFILE=<round>/TSK04/review<r>.md`, `INPUT=<round>/TSK04/round<r>.json` and `FOCUS`, and from round 2
  `FIXES=<round>/TSK04/fixes<r>.diff`, the fixes diff the round reads. A task resumed straight into Review,
  with no builder job in this run, names no REPORT and says so in the brief.
- Before its brief, each external round `r` snapshots the tree into
  `$(git rev-parse --git-dir)/crew-baselines/TSK04.tree<r>`, beside the task's
  baseline rather than in the round folder, without touching the tree or the
  clone's own index: a temporary index reads HEAD and adds the working tree, and
  the tree id is written down. From round 2 the round's tree is diffed against
  the previous round's snapshot (`TSK04.tree<r-1>`) into
  `<round>/TSK04/fixes<r>.diff`, the fixes diff the brief names at `FIXES`; the
  shared clone stays uncommitted until S7, so `git diff` there returns the whole
  change from HEAD at every round. If the previous round's snapshot is missing
  even there — a fresh clone holds no baseline either — stop the run for the
  human (`talita run stop --why "TSK04's tree snapshot for round <r-1> is
  missing"`) and name it in the report; never brief a fixes round without its
  fixes diff.
- Focus: round 1 is `spec-compliance`, the full review of the whole change; from
  round 2 the brief names `FOCUS=fixes` and the diff since the last external round
  — the remediation the previous round asked for — and its regressions. A new low
  or medium defect outside that diff is recorded in the round's `notes` as an
  observation, not as a finding, in this shape:
  `observation (low|medium): where; defect; scenario; fix`. A new high defect is
  filed as a finding wherever it is, and escalated as before.

### S4 Build — builder

Orchestrator:
- Take the task's baseline first: `git status --porcelain`, written to
  `$(git rev-parse --git-dir)/crew-baselines/TSK04.txt`. The paths it lists are
  not TSK04's work (S7). It lives in the git dir, beside the tree and outside
  `git status`'s list, because the round folder is scratch and a later run does
  not reuse it; a takeover reads this file (§ Resume), and it is deleted when the
  task settles (S7).
- First `hugo mux agent list`: the name must not be listed, and the crew must not hold it (§ Names).
- Mint the builder's native id: `NATIVE=$(hugo --native-id --harness <h>)` (§ Identity).
- `S=$(talita session new --as k3f9ds-b-tsk04-0 --role builder --model <m> --harness <h> --native-session "$NATIVE" | jq -er .data.session) || { echo "session new refused"; exit 1; }`,
  then `talita crew join k3f9ds-b-tsk04-0 --role builder --model <m> --harness <h> --native-session "$NATIVE"`.
- Claim and start under the builder's identity, in its session `"$S"`:
  `talita claim take TSK04 --lease 2h --as k3f9ds-b-tsk04-0 --role builder --session "$S" --model <m> --harness <h> --native-session "$NATIVE"`,
  then `talita task start TSK04` with the same flags.
  `talita task show TSK04` must read `executing` before the tab opens.
- Open the agent's tab with its env, `@native-id@` replaced by `$NATIVE` and `TALITA_SESSION="$S"` (see Identity; `spawn.sh` cannot carry it, § From herdr-crew):
  `hugo mux tab open --label <name> --cwd <dir> --env …`, then `hugo mux agent start <name> --harness <h> --pane <p> -- <args>`, then
  `hugo mux agent prompt <name> "Run talita --skill builder and follow it. Brief: <path>."`
  with `--until working --until blocked --timeout <ms>`: the prompt is taken when the agent
  is seen `working` or `blocked`, and a prompt the agent left `idle` is sent
  once more by the verb itself, while its budget lasts. A `prompt.timeout`
  answer means the prompt did not reach it: send the same prompt once more.
  Left `idle` again, or a refusal `agent.blocked`, means the agent never took
  the job and is dead (§ When it goes wrong).
  The tab's id — the one `tab open` answers as `.data.tab` — is written where
  the tab opens, one line, in `<round>/TSK04/builder-tab<k>`: the file names
  the tab while the tab is up, and is emptied when the tab closes.
- The mux check, after the start and before the prompt: `$NATIVE`, the id hugo
  minted for the builder before its tab opened, is the builder's native id for a
  harness started with a session flag, and it is authoritative (ADR 0027 decision
  5). `$MUX` is the native id `hugo mux agent get <name>` answers for the pane,
  empty when the mux answers none — as an opencode pane does. They are compared
  only when the mux answers one: a non-empty `$MUX` that differs from `$NATIVE` is
  a mismatch, never written — it is journaled (`talita note add`), named to the
  human in the report, and the run goes on. An empty `$MUX` is not a fault:
  nothing is noted and nothing stops. With no minted id (a harness with no session
  flag) there is nothing to compare, and `$MUX` is then the builder's native id.
  `$RECORD` (`talita task show TSK04`, `.data.task.sessions[$S].native`, written by
  the claim) is a record diagnostic: a capture that finds nothing notes it in its
  own branch and the block goes on.

Builder (`talita --skill builder` holds these):
- `talita task show TSK04` and `talita claim show TSK04`: the claim names its own
  actor and session and the task reads `executing`; otherwise it stops and says why
  in its REPORT
- `talita step begin TSK04 STP-01`, then `talita step done TSK04 STP-01` (or `skip`/`fail` with `--deviation`)
- `talita evidence run TSK04 ACCEPT-01` for each criterion
- `talita note add TSK04 --body "…"`
- `talita round file TSK04 --kind self --focus <f> --verdict ok|changes-needed`
- `talita task finish TSK04`, then its REPORT, then one reply line.

Orchestrator: wait for the job to end in either of two ways: the task leaves
`executing` (`talita task show TSK04`; `code-review` means the build is done, S5
for the next step, and any other status means the builder refused, stopped
short, or a gate refused its finish: read REPORT and go to § When it goes
wrong), or
`<round>/TSK04/report<k>.md` exists while the task is still `executing` (this
ends the wait at once, with no grace: the builder stopped short, § When it goes
wrong). The wait has no cap while the task is `executing`, and re-arms on
expiry while the agent is `working`.
After the status moves, wait out the **REPORT grace**: up to about 5 minutes for
`<round>/TSK04/report<k>.md`, read when it comes. When the 5 minutes run out
with no REPORT, go on: `talita note add TSK04 --body "<agent> left no REPORT"`,
and name it in the report. The grace follows only a status change; a REPORT
that came first needs none.
Poll `hugo mux agent get` as the skill's Build says: an agent
`blocked` stalls and stops the run, and is never answered; an agent gone from
`hugo mux agent list`, or
`idle`/`gone` with no REPORT after one re-prompt, is dead: journal it and ask the
human, then take § When it goes wrong. Each poll also reads `talita queue show`: an
`overlays.cancelled` on the task is the cancel row, with or without a REPORT.
Close the builder's tab, read from its file `<round>/TSK04/builder-tab<k>`,
only after REPORT exists or the grace has run out:
`hugo mux tab close <tab>`. The file is emptied when the close succeeds, so
the files that still name a tab at S9 are the tabs that are still up.

Pane: building, `crew` builder executing with TSK04 held, round self `0`, budget `0 of 5`.
After finish: builder idle, still holding.

### S5 Review — reviewer

Orchestrator:
- Once per run, after `hugo mux agent list` shows `k3f9ds-r` free and the crew holds no
  such row: mint its native id (`NATIVE=$(hugo --native-id --harness <h>)`),
  `talita session new --as k3f9ds-r --role reviewer --model <m> --harness <h> --native-session "$NATIVE"`, then
  `talita crew join k3f9ds-r --role reviewer --model <m> --harness <h> --native-session "$NATIVE"`; open its tab
  (`hugo mux tab open`) with the agent's env (`@native-id@` replaced by `$NATIVE`) and
  start it (`hugo mux agent start k3f9ds-r --harness <h> --pane <p> -- <args>`); its first round's prompt is the per-round prompt below.
  Its name goes in `<round>/reviewer-name`, its session in `<round>/reviewer-session`
  and its minted native id in `<round>/reviewer-native` (an empty id for a harness
  with no session flag). Its tab id — the one `tab open` answers as `.data.tab` —
  goes in `<round>/reviewer-tab`, written where the tab opens; a replacement
  reviewer, under the next suffix (`k3f9ds-r-2`, § Names), writes
  `<round>/reviewer-tab-2`, so the first reviewer's tab id is not overwritten and
  S9 closes both.
  Between tasks, `/clear` the reviewer, as herdr-crew does; its session stays.
  The `/clear` is sent with `--until idle`, then the orchestrator waits (about 30 s)
  for the pane's native id to move: under rex it moves a few seconds later. The
  moved id replaces the minted one in `<round>/reviewer-native` and is the
  reviewer's from then on; an id that does not move is journaled and the run goes on.
  In the 2- and 1-agent crews there is no reviewer agent: the orchestrator reviews
  under the reviewer role by flag, with its own review session (see Identity),
  and every review call carries its own `--model`, `--harness` and
  `--native-session` (`TALITA_*`) besides `--role reviewer --session` (the session in the round folder).
- Each round: `talita crew assign k3f9ds-r TSK04` (in the 2- and 1-agent crews,
  `talita crew assign orchestrator TSK04 --review`), then `talita crew leave k3f9ds-b-tsk04-0`
  (the build row is no longer needed; the review row now holds the task), then the full
  prompt `Run talita --skill reviewer and follow it. Task: TSK04. Brief: <round>/TSK04/review-brief<r>.md.`,
  sent as S4's prompt is (`--until working --until blocked --timeout <ms>`, the
  same prompt once more on a `prompt.timeout`). The prompt
  goes out every round — the first, each later round, and each one
  after a `/clear` — not only when the reviewer starts: its context carries no later
  round's brief, and a `/clear` empties it. In the 2- and 1-agent crews the
  orchestrator reviews in its own pane, so there is no prompt to send.
  A dead reviewer is `talita crew leave`d before its replacement joins: a row
  that still reviews keeps the runtime counting a round in flight, so the budget
  reads one high (D-F7).

Reviewer:
- `talita task show TSK04`, then the diff: round 1 reads the whole change via
  `git diff` and `git status`; a `fixes` round reads the fixes diff the brief
  names at `FIXES`, not `git diff` or `git status`, which return the whole
  uncommitted change from HEAD. Writes `review<r>.md` (the OUTFILE, in
  scratch) and `round<r>.json` (the input).
- Never resets the shared clone: `git stash`, `git checkout -- <path>`,
  `git restore`, `git reset` and `git clean` are forbidden in the reviewer's own
  work, because the clone holds the run's records (`coding-crew/`) and the
  build's uncommitted diff. To show a test fails without the change it uses a
  throwaway worktree at HEAD — `git worktree add <tmp> HEAD` with `<tmp>`
  outside the clone, copy in only the new or changed tests, run them there, then
  `git worktree remove <tmp>`.
- Budget: `talita round show TSK04` (the external rounds filed) against
  `review.max_rounds` in `task show`; the runtime's `budget` counts the round in
  flight, so it reads one high while any row reviews.
- `talita round file TSK04 --input <path>/round<r>.json` — `kind: external`, the
  focus, the verdict, and `findings[]` with a `ref` each.
- Exactly one verdict, except the budget's last round:
  - `talita task pass-review TSK04` — `ok`, no open findings → S7.
  - `talita task request-changes TSK04` — `changes-needed`, budget left → S6.
  - `talita task escalate TSK04` — `changes-needed`, a high finding open → S8.
- When the last-round predicate (in the wait below) holds, a `changes-needed`
  verdict at the budget's last round gets no transition: the reviewer files the
  round and its verdict, and reports back. The orchestrator settles it with
  `talita task settle TSK04`, which turns each open finding into an item and
  closes the task (`done`, S7); the items are
  named in the report. The record is the proof, not the OUTFILE: a reviewer gone
  after its last round file is settled the same way when the
  predicate holds. Never over a reviewer still
  `working`: it re-arms the wait.
- When the budget is spent no round can be filed. A replacement whose dead
  predecessor filed the last round escalates when a high finding is open
  (`talita task escalate TSK04` → S8); with the predicate holding the
  orchestrator settles as above and no replacement is sent.
- Focus: round 1 is `spec-compliance`, the full review of the whole change; from
  round 2 the focus is `fixes` — the fixes diff the brief names at `FIXES` and its
  regressions — and the verdict rests on that fixes diff alone. A new low or
  medium defect outside that diff goes in the round's `notes` as an observation
  (`observation (low|medium): where; defect; scenario; fix`), not as a finding; a
  high one is filed as a finding and escalated as before. The repeated-focus
  warning stays a warning: a `fixes` round repeats the previous external round's
  focus by design.

Orchestrator: wait for the OUTFILE and for the status to move (`done`,
`remediating` or `needs-human`), or for the last round's report back, by S4's
wait rule.

The wait is over and the status has not moved to `done`, `remediating` or
`needs-human`: read `talita round show TSK04` and `hugo mux agent list`. A reviewer
still `working` re-arms the wait, even when the last round is filed. Settle on
the record only once it has reported back or is gone (`crew leave`d, or out of
`hugo mux agent list`): the last-round predicate holds — the budget's last
external round is filed in this `code-review`, and the task's open findings
(every open finding, an earlier round's included) are low or medium, at least
one. When the predicate holds, the last round's outcome is the orchestrator's
to settle, as S5 says,
OUTFILE or not. An OUTFILE
with no `VERDICT` line after that last round file is settled only when the last-round predicate
holds and the reviewer replied `last-round`, the reply for a call refused at the
spent budget, with no high finding in the refused call's input: the verdict call
itself — `request-changes` or `pass-review` — or any call whose remedy is
`talita task escalate` (a `round file`, say). That is not a refusal of the
review, settle it, and the refusal row does not apply. An OUTFILE naming
`escalate` is not a refused call — `escalate` passes every gate at the spent
budget — and is not settled here. A refusal naming `task.cancelled` is the
cancel row whatever round was filed. A reply of `refused` — `finding dismiss`, a
harness permission prompt — keeps the refusal row's stop, to the human.
The reply word reaches the orchestrator where the reviewer's final message does;
in the 3-agent crew the reply stays in the reviewer's pane and `hugo mux` gives
only a state, so it reads which call the OUTFILE names instead: the verdict call
or a call whose remedy is `talita task escalate` reads as `last-round`, `finding
dismiss` or a permission prompt as `refused`.
Otherwise read the record: in the 3-agent crew, a filed external round without a
verdict verb is the Reviewer-gone-after-round-file row; no external round filed is the
Reviewer-gone-before-round-file row.

- The mux check, 3-agent, before each review (the `/clear` before a later
  task keeps `$S` but may leave the reviewer's pane another id): `$NATIVE`, the id
  hugo minted for the reviewer, read back from `<round>/reviewer-native`, is its
  native id for a harness started with a session flag, and it is authoritative
  (ADR 0027 decision 5). `$MUX` is the native id `hugo mux agent get` answers for
  the reviewer (`<round>/reviewer-name`) now, and none is not a fault: nothing is
  noted and nothing stops the dispatch — an opencode pane answers none under either
  mux. When the mux does answer one, it is compared with `$NATIVE`: a `$MUX` that
  differs is a mismatch, never written — it is journaled (`talita note add`), named
  to the human in the report, and the review goes on. With no minted id there is
  nothing to compare, and `$MUX` is then the reviewer's native id.
  `$RECORD` is `.data.task.sessions[$S].native`, the id the record holds for `$S`.
  The round's calls carry the id the check settles on, and the review brief names
  it, so the reviewer passes it (`--native-session`) on every call:
  - no entry in the map: `$NATIVE`, the minted id, so the reviewer's first write
    on the task records it; with no minted id, `$MUX` when the mux answers one and
    nothing when it answers none — neither is a stop;
  - an entry whose `native` is empty: stop the dispatch for the human and journal
    it — a write naming an id the map does not hold is refused `identity.conflict`,
    so neither id can be carried. The mux answering no id is not what stops it:
    the record holding none is;
  - an entry whose `native` is not empty: `$RECORD`, the id the map holds.
- A replacement reviewer is a new session: its name, session and minted native id
  are written to `<round>/reviewer-name`, `<round>/reviewer-session` and
  `<round>/reviewer-native` as the first one's were, and they are read the same way
  before each of its reviews.

Pane: `crew assign` → reviewer reviewing, round external `r`, budget `r of 5`
(the round in flight counts). After `round file`, the reviewer is idle and the
round reads `self` until the next assignment, while the budget still counts it.

### S6 Fix — fresh builder

Orchestrator: the baseline — S4's file when it is there, and a fresh
`git status --porcelain` written to
`$(git rev-parse --git-dir)/crew-baselines/TSK04.txt` when the settle at S7
deleted it (the task's code is reverted by then, so the list is other work
alone) — taken before the tab opens. Then, when the task has one, apply its saved
patch, `$(git rev-parse --git-dir)/crew-baselines/TSK04.patch`, with
`git apply --3way`,
so the fix works on the reviewed code and not on HEAD. The order after the apply
is Resume's, and it matters: the apply runs only while the patched paths are
clean in the tree, and a patch that does not apply stops the run and asks the
human. Read the apply's exit status and run `git ls-files -u -- <patched paths>`
before any unstage — `git reset -q --` clears the unmerged index stages, so a
check after it reports nothing. Only when the apply exited 0 and no path is
unmerged does it land. Unstage the restored paths as soon as it lands, as Resume
says, so the exit that settles the fix reverts from HEAD and not from the staged
content. Delete the patch as soon as it lands: the fix builder's work follows
it, and no later S6 may re-apply it over that work. A failed apply is not atomic
either: when it exited non-zero or any path is unmerged, undo a conflicted
restore before stopping — `git checkout HEAD --` the patched paths HEAD holds,
`rm -r --` the paths the patch created that HEAD lacks,
`git reset -q --` the patched paths — keeping the patch and naming it in the
report. All of it comes before the fix builder's tab opens.
Mint the fix builder's own native id
(`NATIVE=$(hugo --native-id --harness <h>)`),
`talita session new --as k3f9ds-b-tsk04-1 --role builder --model <m> --harness <h> --native-session "$NATIVE"`,
`talita crew join k3f9ds-b-tsk04-1 --role builder --model <m> --harness <h> --native-session "$NATIVE"`,
`talita crew assign k3f9ds-b-tsk04-1 TSK04`, the tab with env (`@native-id@` replaced by `$NATIVE`), and the prompt
`Run talita --skill builder and follow it. Brief: <path>.` with `brief<k+1>.md` (`REPORT=<round>/TSK04/report<k+1>.md`). The fix builder's tab id goes to
`<round>/TSK04/builder-tab<k+1>`, as S4's does. The findings are on the task: `talita task show TSK04`.
A fix job takes no claim: it stays with the execution session, and `claim take`
refuses a `remediating` task (`claim.status`). So `talita task show TSK04` must read
`remediating` before the tab opens.
Builder:
- `talita task show TSK04` reads `remediating`; `talita claim show TSK04` is the
  execution session's claim, not the fix session's
- per finding: `talita finding resolve TSK04 FIND-01 --resolution "…"`, or
  `talita finding dismiss TSK04 FIND-01 --reason "…"`
- `talita evidence run TSK04 ACCEPT-nn` for each criterion the fix touches
- `talita task re-review TSK04` (refused if the session is the claim's)
- REPORT, one reply line.

Orchestrator: wait for the job's end by S4's wait rule, with `remediating` for
`executing`, the REPORT grace included. A REPORT while still remediating ends the
wait with no grace: the fix-builder stop-short row of § When it goes wrong (no
claim release). Status `code-review` means the fix is done; any other status
means a refusal: read REPORT and go to § When it goes wrong. Close the tab, read
from its file `<round>/TSK04/builder-tab<k+1>` (S4), only after REPORT exists or
the grace has run out; `talita crew leave k3f9ds-b-tsk04-1`;
back to S5 with the next external round, `r+1` (the review row is assigned there).

Pane: `remediating` shows the external stage, numbered for the next round; the
findings count falls as they close.

### S7 Pass and commit — orchestrator

Every exit leaves the tree clean (D-F4). The orchestrator does it, because a
builder cannot `git checkout` under auto mode (`AGENTS.md`, the lessons).

- The task's paths: those `git status --porcelain` lists now and did not in the
  baseline file S4 wrote. Other work the baseline held is not TSK04's: it stays
  in the tree, uncommitted, and the report names it.
- An absent baseline is a defect — S4, S6 and § Resume take one on every path —
  and the boundary cannot be drawn without it: settle TSK04's task file and the
  two records alone, revert nothing, name the other work in the report, and stop
  for the human.
- Pass: status `done`; the pass released every row holding TSK04. Run the gate
  `AGENTS.md` names — the commit's claim (Q13). A failure is attributed first
  (below). One in the task's own diff is the failed exit below, and then the run
  stops (§ Stopping). For a held TSK04 (S2), journal `talita note add TSK04 --body
  "committed after hold"` before the commit, so the commit carries it. `git add --
  <paths>`, then `git commit -m "<subject>" -m "<body names TSK04>" -- <paths>`,
  conventional, by name (Q1): the task's paths, its task file
  `coding-crew/work/TSK04-*.json` and the two records
  `coding-crew/activity.json` + `coding-crew/runtime.json`. No `git add -A`; no
  `commit.sh`, which the project lacks. Once the commit succeeds, delete the
  baseline file, `$(git rev-parse --git-dir)/crew-baselines/TSK04.txt`, before the
  push: a committed task never keeps one. Delete the saved patch and the task's
  tree snapshots too
  (`$(git rev-parse --git-dir)/crew-baselines/TSK04.patch` and
  `rm -f -- "$(git rev-parse --git-dir)/crew-baselines/TSK04.tree"*`): the task
  is settled, and its work is in the commit. Then `git push` (TSK11): a refused
  push is reported, never forced, and stops the run.
- Every other exit — `needs-human`, cancelled, blocked (`task block`) or failed
  (the gate above): save TSK04's code first, so a resume continues from it instead
  of rebuilding from HEAD. The patch holds the code paths alone: TSK04's paths
  less its task file `coding-crew/work/TSK04-*.json` and the two records
  `coding-crew/activity.json` + `coding-crew/runtime.json`, whose own commit
  rewrites them, so they never match the index when the patch is applied later.
  Write the diff to a temp file and replace TSK04's patch only when the diff is
  non-empty and names the code paths; an exit after a restore, with no new code,
  keeps the earlier patch. `git add --intent-to-add -- <paths>` for each path the
  task created, `git diff --binary HEAD -- <paths> >
  "$(git rev-parse --git-dir)/crew-baselines/TSK04.patch.tmp"`, then `git reset -- <paths>`
  for those created paths — the intent-to-add is how a created file enters the
  diff, and the patch holds the tracked diff and the created files. It lives
  beside the baseline file, and the report names it and its path, and says when
  the earlier patch was kept. Then commit
  TSK04's task file and the two records on their own,
  as a `chore:` commit naming the exit, and revert its code by name, from HEAD:
  `git checkout HEAD -- <paths>` for each tracked path it changed or deleted (a
  restored task has its patched paths staged, and a plain `git checkout -- <path>`
  writes the staged content back, failing outright where the deletion is staged),
  `rm -r -- <paths>` for each directory it created — `git status --porcelain`
  marks one with a trailing `/`, and `rm` alone refuses a directory — and
  `rm -- <paths>` for each file it created. What the baseline held is left
  untouched. An absent baseline is the same defect: commit the task file and the
  two records alone, revert nothing, name it in the report, and stop. The
  baseline file is deleted once the code is reverted, as Pass deletes it. The
  patch stays: a `needs-human`, blocked or failed task may be resumed, and
  Resume or S6 puts it back once, deleting it when the apply succeeds. The tree
  snapshots stay too for a resumed task's later rounds. A cancelled task
  settles, so delete its patch too, and its tree snapshots
  (`$(git rev-parse --git-dir)/crew-baselines/TSK04.patch` and
  `rm -f -- "$(git rev-parse --git-dir)/crew-baselines/TSK04.tree"*`).
- Back to S2.

**A gate red on HEAD.** A gate failure may have a cause outside the task. The
orchestrator checks HEAD without the task's diff, in a clean worktree
(`git worktree add --detach <dir> HEAD`, then `git worktree remove --force
<dir>`), so the task's tree is untouched. If the gate passes there, the failure
is the task's: the failed exit above. If it fails there, it is outside the task,
and the breaking commit is named.

- Trivial (docs or test-pinned text only, no code under `crates/*/src`, a few
  lines, and paths that overlap neither TSK04's paths nor the baseline's other
  work): re-check HEAD for a fix already landed; if there is none, repair it and
  commit the repair alone, by name, as a `docs:` or `chore:` commit naming the
  breaking commit. Journal a note on TSK04 (`talita note add`), then re-run the
  gate with the task's diff.
- Serious (anything else, including a repair whose paths overlap TSK04's paths or
  the baseline's other work): commit nothing and revert nothing. Leave TSK04's
  diff and baseline in the tree, uncommitted, and settle nothing. Journal a note on
  TSK04 (`talita note add`), its body starting `held:` and naming the held check and
  the breaking commit. Hold the
  run: stop it with a reason naming TSK04 and the held check, and put a question to
  the human in the report, naming the failing check and the breaking commit. The
  human's answer resumes S7 Pass and commit: the next run's S2 Pick finishes TSK04
  first.

Pane: the done count rises.

### S8 Needs a human — orchestrator

- Status `needs-human`: the reviewer escalated a high finding at the last round
  of the budget. Write the reason in the report, and name the saved patch and its
  path (S7's every other exit), so the human knows the reviewed work is kept. Do
  not request changes; the escalation is the reviewer's.
- Commit TSK04's task file and the two records, and revert its code: S7's rule
  for every other exit.
- Back to S2 for the next claimable task (Q10), unless TSK04 is a batch
  member: a failed member stops the run (§ Stopping).
- The human resumes or reopens from a planner session, not from the orchestrator:
  `talita task resume TSK04 --instructed-by <human> --reason "…" [--grant-rounds <n>]`
  or `talita task reopen TSK04 --instructed-by <human> --reason "…"`. A resume
  with an open finding lands in `remediating`: § Resume's `remediating` bullet
  is what follows. Otherwise it lands in `executing`, and Q8 covers what happens
  next.

### S9 Stop — orchestrator

- No claimable task left: `talita run stop --why "queue done"` (or the reason).
  A failed batch member stops it early (§ Stopping).
- Report to the human; for a run opened with `--batch`, each batch and `<n> of
  <m> done`. Commit the record the stop wrote, by name, as its own
  `chore:` commit (see § Stopping). Then `hugo mux tab close` closes every tab the
  run opened that is still up — each reviewer's, from `<round>/reviewer-tab` (the
  first reviewer's) and `<round>/reviewer-tab-2` (a replacement's own file),
  written where its tab opened (S5), first; a builder's or fix builder's, from
  `<round>/TSK04/builder-tab<k>` written where its tab opened (S4) and emptied
  when its tab closed, so the files still naming a tab are the ones whose job
  died, was blocked or refused; and its own, from `<round>/orchestrator-tab`
  written at S0 from `hugo mux check`'s `data.tab`, last (Q11, amended by
  TSK33). Each id is read back from its file, never a variable a step held
  earlier, and a file whose tab closed is emptied. A null own tab is journalled
  on the task in hand and named in the report; a stop that picked no task has no
  note to write, and names the null tab in the report alone. The native id
  keeps each transcript reachable.

## When it goes wrong

| event | seen by | the orchestrator | talita state |
|---|---|---|---|
| builder blocks (a dialog, a permission prompt) | `hugo mux agent get` says `blocked` | `talita crew stall <b>`; `talita run stop --why "<b> blocked"`; ask the human. Never answer the prompt | claim live; no takeover until the lease passes |
| builder dies, lease live | gone from `hugo mux agent list`, or `idle`/`gone` with no REPORT after one re-prompt | wait for `talita claim show TSK04` to pass `lease_expires_at`; then the next row | executing, claim held |
| builder dies, lease passed | `claim show` not live | `talita crew leave <dead>`; S4 with a new session: `talita claim take TSK04 --lease 2h` under that builder's identity, and no `task start` (it is executing). Continue at the first step not done | executing; takeover moves the execution session |
| reviewer blocks | `hugo mux agent get` says `blocked` | the one rule, as for the builder: `talita crew stall <r>`; `talita run stop --why "<r> blocked"`; ask the human. Never answer the prompt | no round filed |
| reviewer gone before `round file` | gone from `hugo mux agent list`, or `idle`/`gone` with no OUTFILE after one re-prompt | `talita crew leave <dead>` first, then a new reviewer session under the next suffix (`k3f9ds-r-2`, § Names), `crew join`, and S5; the replacement writes its own tab file (`<round>/reviewer-tab-2`), so the dead reviewer's tab id is not overwritten and S9 closes both | no round filed; re-filing is allowed |
| reviewer gone after `round file`, before its verdict | gone from `hugo mux agent list` | read the record: if the last-round predicate (S5's wait) holds, the orchestrator settles it (S5) and no replacement is sent; a high finding open there, or left by an earlier round, goes to the replacement's escalation and S8. Otherwise re-prompt it if its pane lives; else `talita crew leave <dead>`, a replacement under the next suffix, `crew join`, and S5: it files a fresh round, which spends budget, and gives the verdict (Q9, ruled 2026-11-30); if that round was the budget's last, no fresh round can be filed, so the replacement escalates and S8 follows; the replacement writes its own tab file, so the dead reviewer's tab id is not overwritten and S9 closes both | code-review; the old round is replaced by the replacement's |
| task blocked or deferred, or a dependency not done | `queue` shows `claimable: false` | skip it in order; name it in the report | unchanged |
| builder refuses for a reason the docs settle | REPORT says so | `talita claim release TSK04` under the builder's identity and `talita crew leave` it; `talita task block TSK04 --reason "…"` so it is not picked again; commit its task file and the two records and revert its code (S7); continue | blocked overlay; claim released |
| builder REPORTs while still executing (`task finish` refused) | `talita task show` reads `executing` after REPORT (the wait ended on REPORT, with no grace) | do not wait out the lease: `talita claim release TSK04` under the builder's identity, `talita crew leave` it, close its tab, read from its file (S4). If REPORT names what is left and nothing is open, take over with a new builder (the next job number `k`; `session new`, `crew join`, `claim take`; no `task start`); else `talita run stop --why "TSK04 stopped short"` and ask the human | executing; claim released |
| fix builder REPORTs while still remediating (`task re-review` refused) | `talita task show` reads `remediating` after REPORT (the wait ended on REPORT, with no grace) | a fix holds no claim, so release none and take none: `talita crew leave <fix-builder>`, close its tab, read from its file (S4). Read REPORT: if it names a cause a new fix job can mend, S6 again with the next job number `k` (`crew assign`, no `claim take`); else `talita run stop --why "TSK04 stopped short"` and ask the human | remediating; no claim changed |
| reviewer refused a call (OUTFILE has no VERDICT line; the reply is `last-round` or `refused`) | OUTFILE and the reply; 3-agent, the call the OUTFILE names (S5's wait) | `task.cancelled`: the cancel row, whatever round was filed. A `last-round` reply, a refusal at the spent budget — the verdict call itself (`request-changes`, `pass-review`), or any call whose remedy is `talita task escalate` (a `round file`, say): when the last-round predicate (S5's wait) holds and no high finding is in the refused call's input, settle it (S5); with a high finding open on the task or in the refused call's input, leave it to the reviewer's escalation (S8); with the predicate not holding otherwise (no round filed since the task entered code-review, or no finding open), it is this row's stop. An OUTFILE naming `escalate` is not a refused call — `escalate` passes every gate at the spent budget — and is this row's stop. A `refused` reply — `finding dismiss`, a permission prompt — is this row: `talita run stop --why "<r> refused"` and ask the human. Never force it | code-review |
| orchestrator died: `runs: true`, `stale: false`, no agent named `orchestrator` in a pane other than the caller's own | `run show` at S0 | `run stop --why "previous orchestrator gone"`, S1, then § Resume for in-flight tasks. Q14 | record cleared; claims stay in the task files |
| task cancelled mid-run | the builder's REPORT names `task.cancelled`, or `queue show` carries `overlays.cancelled` | `talita crew leave` each builder the orchestrator started for it, and close their tabs, each read from its file (S4); the cancel already cleared the holds, and the run's reviewer and the orchestrator's own row stay; commit its task file and the two records and revert its code (S7); `talita queue drop TSK04`; the next task | cancelled overlay; rows released |
| a talita refusal | the envelope's `error.gates` and `error.remedy` | act on the remedy if it is the orchestrator's; otherwise stop. Do not force it | unchanged |

## Stopping

The run stops (S9) when no task is claimable. It stops early when a builder or a
reviewer is blocked (the loop does not dispatch past an unanswered dialog, as
herdr-crew's rule has it), when the gate fails at S7, when `talita project show`
finds no project, or when a batch member fails (S1): each of these
runs `talita run stop --why "<reason>"` and reports to the human.
Two early cases stop the turn only, reporting to the human and touching nothing:
`run start` refuses an active run, and another orchestrator is running it — an
agent named `orchestrator` in a pane other than the caller's own (S0). That run
belongs to the other orchestrator: no `talita run stop`, no commit of the
records, and no tab closed. `needs-human` does not stop the run (Q10),
except for a batch member. A member of a batch the run was opened with
(`--batch`) fails when it leaves the batch `stuck`: escalated (`needs-human`,
the round limit spent), or blocked, deferred or cancelled mid-run. A failed member stops
the run with `talita run stop --why "<BAT>: <TSK> failed (<reason>)"`, and the
rest of the batch stays queued (ADR 0024). A `stuck` batch takes no mark: the
human first frees the member from a planner session (`talita task resume`, as in
S8, `talita task unblock <TSK>` for a blocked member, or `talita task undefer
<TSK>` for a deferred one), then marks the batch again in hugo. A
member cancelled mid-run cannot come back: the human cancels the batch
(`talita batch cancel <BAT> --reason "…"`) and plans a new batch with the
members not done. The report names each batch and `<n> of <m> done`.

Every stop that ran `talita run stop` ends by committing the record it wrote, in a final
`chore:` commit, by name: `coding-crew/activity.json` and `coding-crew/runtime.json`
(ruling, 2026-11-24). Skip it when git reports nothing to commit. Then every tab
the run opened that is still up is closed (`hugo mux tab close`) — each
reviewer's, from `<round>/reviewer-tab` (the first reviewer's) and
`<round>/reviewer-tab-2` (a replacement's own file), written where its tab
opened, first; a builder's or fix builder's, from `<round>/TSK04/builder-tab<k>`
written where its tab opened (S4) and emptied when its tab closed, so the files
still naming a tab are the ones whose job died, was blocked or refused; and the
orchestrator's own, from `<round>/orchestrator-tab` written at S0 from `hugo mux
check`'s `data.tab`, last. Each id is read back from its file, never a variable a
step held earlier, and a file whose tab closed is emptied. A null own tab is
journalled on the task in hand and named in the report; a stop that picked no
task has no note to write, and names the null tab in the report alone (TSK33,
amending Q11).

## From herdr-crew to O2

herdr-crew's scripts are read, not edited. Each step maps to one of: kept as it
is, replaced by a talita call or a hugo action, or dropped.

| herdr-crew | in O2 |
|---|---|
| `SKILL.md`: herdr check, `herdr --skill` | kept |
| `init.sh`, `crew.env` | replaced: `HUGO_CREW` is the crew; `CREW_ROUNDS` is the task's `review.max_rounds` (Q6); `CREW_IDLE_LIMIT`, `CREW_WORKSPACE`, `CREW_TRAILER` stay as the round folder's settings |
| `builder-rules.md`, `delta-rules.md` | replaced by `talita --skill builder` and `--skill reviewer`, which hold the rules. Project rules stay in `AGENTS.md` |
| `templates/job.md` | the brief: task id, paths, REPORT. Criteria come from `talita task show` |
| `start-reviewer.sh` | replaced: `session new`, `crew join` once per run, the tab (`hugo mux tab open`) with the crew's env, `hugo mux agent start` |
| `unit.sh`: `/clear` the reviewer | kept, between tasks |
| `unit.sh`: `build` → `spawn.sh` | replaced by S4's start and prompt: `hugo mux tab open` with the job's `TALITA_*` env, `hugo mux agent start`, `hugo mux agent prompt` with the skill prompt, then the wait on `hugo mux agent get`. The talita session and `crew join` before it, `crew leave` after (S5, S6) |
| `unit.sh`: `review` → prompt, `await.sh`, `VERDICT` | kept as the prompt and the wait, by the skill's Build rule; the verdict is the task's status (Q2) |
| `unit.sh`: `verdict()` grep of `VERDICT:` | replaced: the status and `talita round show TSK04 <r>`. The OUTFILE's line stays for the human |
| `unit.sh`: `NO_PROGRESS` (same findings, same tree) | kept as a rule: the same finding descriptions on an unchanged tree, from `round show` and the tree digest |
| `unit.sh`: the `CREW_ROUNDS` loop and fix briefs | replaced by S4–S6; the findings are `FIND-nn` on the task |
| `unit.sh`: setting old files aside on re-run | dropped: the rounds are the task's record (ADR 0011) |
| `await.sh` | replaced: the prompt waits in the verb (`--until working --until blocked`), and the poll of `hugo mux agent get` re-prompts once (blocked, idle, gone), as the skill's Build says. Done means the file and the status (Q2) |
| `spawn.sh` | replaced. It passes the static `BUILDER_ENV` from `crew.env` and a fixed prompt, so it cannot carry a job's `TALITA_*` or the skill prompt. Not edited; the step is S4 |
| `changed.sh`, `commit.sh` | replaced: the orchestrator lists the paths with `git status` and commits by name with plain git at S7. The project has no `scripts/commit.sh` |
| `lib.sh` (`crew_tab`, `crew_status`, `crew_owner`, `crew_tree_state`) | kept |
| `templates/full-review.md` | kept outside the loop: a whole-project review has no task |
| round folder: `review<r>.md`, `report<k>.md`, `log` | kept as scratch. Findings and verdicts live in the task (ADR 0011). The folder does not survive the machine; the task's baseline and round tree snapshots are not here, they live in the git dir (§ S3, § S4) |

## Choices made here

- The orchestrator claims and starts a build, and takes over a resume, under the
  builder's identity, before its tab opens: a builder cannot begin on an
  unclaimed task (TSK06).
- Sequential: one task in flight, one build at a time (herdr-crew's rule).
- The reviewer keeps one session for the run; the builder gets a fresh one per job.
- Focus: round 1 is the full review (`spec-compliance`); from round 2 the focus
  is `fixes`, the diff since the last external round and its regressions, so a
  repeat is a warning in talita, not a refusal.
- The builder runs the gate as evidence; the reviewer runs it once (`delta-rules`).

## Open questions

**Ruled 2026-11-27 by the human: agent names follow a rule, unique in the mux and tied to the run (§ Names).**

**Ruled 2026-11-24 by the human: every recommended option.** Q1 A · Q2 C · Q3 A ·
Q4 A · Q5 C (built in O2a), and ADR 0005's line amended to the
crew rule (the orchestrator reviews in the two- and one-agent crews) · Q6 A ·
Q7 B · Q8 A · Q9 A then B · Q10 A · Q11 A · Q12 A · Q13 A · Q14 A. The text
below keeps the options as they were weighed.

**Q1 — Who commits, and on which branch?**
- (A) **Orchestrator**: one commit per task at `done`, on the checked-out branch, by name (`commit.sh`). *Recommended.*
- (B) Builder: contradicts the builder's rule of never committing.
- (C) talita or hugo: talita does not touch git; hugo writes nothing.

**Q2 — How does the orchestrator learn a job is done?**
- (A) The REPORT file alone (`await.sh` today).
- (B) The task's status alone, polled.
- (C) **Both**: the file, then the status it must show (`code-review` after a build; `done`, `remediating` or `needs-human` after a review). *Recommended.* The status is the record; the file says why.

**Q3 — Are the agents briefed by `talita --skill <role>` alone?**
No: the skill has no task id, no REPORT or OUTFILE path. Options:
- (A) **Prompt: "Run `talita --skill <role>` and follow it. Brief: <path>."** The brief holds the ids and paths; the content comes from talita. *Recommended.*
- (B) Paste the brief into the prompt.
- (C) Keep herdr-crew's per-project rules files.

**Q4 — How does `TODO.md` give way to the task folder?**
- (A) **Now (O2)**: the orchestrator stops writing `TODO.md`; the tasks are the run's memory; `TODO.md` stays the human's notes. *Recommended for O2.*
- (B) At DF: the plan rows become tasks and `TODO.md` is retired (ADR 0011). *Taken 2026-12-03: `TODO.md` and `docs/plan.md` retired; talita's tasks, items and batches hold the state.*

**Q5 — Does the orchestrator review in the 2- and 1-agent crews?**
Three things conflict. ADR 0005 says the orchestrator "does not execute, review or approve". The crew rule (task model § 11.2, unit 70) says it reviews. talita's review verbs need the `reviewer` role (`role.wrong` otherwise), and a row the orchestrator holds in `executing` never shows an external round (`runtime.rs:157`).
- (A) A reviewer row with its own actor and session, on the orchestrator's model. The rounds are right; the pane counts an extra row and says "one per role" for a two-agent crew.
- (B) The orchestrator row only. The pane never shows the review stage.
- (C) **A talita change**: `crew assign` takes a review state for an orchestrator row. Needs talita's word. *Recommended.* Until then, (A). The human also rules whether ADR 0005's line is amended.

**Q6 — Which round limit binds?**
hugo's `round_limit` is 5 and the task's `review.max_rounds` is 5; only `--grant-rounds` raises the task's, and nothing sets it at create.
- (A) **The task's value binds. The orchestrator refuses to start a task whose `max_rounds` differs from `round_limit`, and names both.** *Recommended.*
- (B) talita sets `max_rounds` at create (a new flag; talita's word).

**Q7 — Who mints the orchestrator's session?**
- (A) The orchestrator, at S0, and prefixes every call. Today's skill.
- (B) **hugo, at `s`**: `session new` writes nothing, and the id goes into the tab's env. The agent never handles it. Needs a hugo change in O2 and a line in ADR 0015. *Recommended.*

**Q8 — What happens to a resumed or reopened task?**
It returns to `executing` with its old claim. Neither the queue nor a takeover picks it up: claimable is `approved`-only, and a takeover needs an expired lease. A resume within two hours of the take is stuck.
- (A) **`task resume` and `task reopen` release the claim**, so the next run takes the task fresh. A core gate change, an ADR 0020 amendment. *Recommended.*
- (B) The queue offers executing tasks with an expired lease as takeovers.
- (C) The human starts a new run with the task.

**Q9 — The reviewer is gone between `round file` and its verdict.**
Only the session that filed the round may give the verdict (`review.round_owner`). A replacement cannot move the task.
- (A) **Re-prompt the same reviewer if its pane lives.** *Recommended first.*
- (B) **Stop for the human** if it does not. *Recommended second.*
- (C) A talita verb to re-file under a new session: a talita change, later.

TSK19 (2026-11-30) amends the ruling, on the human's word: a replacement
reviewer may file a fresh round and give the verdict; that round spends budget
like any other. (C) is built, as that fresh round. The dead reviewer is
`talita crew leave`d before the replacement joins, so no row keeps a round in
flight and the budget does not read one high.

**Q10 — After `needs-human`, stop the run or continue?**
The shipped skill moves on; the design's words say "stop for the human".
- (A) **Continue with the next claimable task.** The escalated task waits, and its dependents stay unclaimable. A blocked agent still stops the run. *Recommended.*
- (B) Stop the run at the escalation.

**Q11 — The orchestrator's pane after the run stops.**
herdr names the orchestrator, so `s` refuses while its pane is up.
- (A) **The pane stays up; the human closes the tab to start again.** *Recommended.*
- (B) The orchestrator closes its own tab at `run stop`; the report is then gone from view.

TSK33 (2026-11-30) amends the ruling: the pane is closed at the stop, after the
report and the stop record's commit, because the native session id keeps the
transcript reachable — the report is not lost with the pane.

**Q12 — Is `talita` on PATH?**
The skills call `talita`. `make install` installs hugo and raul, not talita.
- (A) **Add talita to `make install`, with a PATH note as hugo's has.** *Recommended.* A Makefile change; the human's word, or O2's.
- (B) Leave it to the human's own install.

**Q13 — Who runs the gate, and what if it fails after `done`?**
The builder runs it as evidence, the reviewer once, the orchestrator again before the commit. A failure after `done` has no talita path back without the human (`reopen`).
- (A) **Keep the three runs; a failure at S7 stops the run for the human.** *Recommended.*
- (B) Run the gate only at S7.

**Q14 — Who clears a run whose orchestrator died?**
A record with no held lease is never stale (`stale()` in `crates/talita/src/runtime.rs`;
ADR 0018), and `run stop` is the orchestrator's act. A dead run with no holds
therefore blocks every later `s` until someone clears it.
- (A) **The next orchestrator, at S0, when herdr names no agent `orchestrator` in a
  pane other than `HERDR_PANE_ID`: `run stop --why "previous orchestrator gone"`.** *Recommended.* The human's path is
  to close the old tab and press `s`.
- (B) A talita change: a record with no held lease goes stale after a fixed time.
  Amends ADR 0018 and its stale rule; talita's word.
