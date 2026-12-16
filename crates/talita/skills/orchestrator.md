# Skill: orchestrator

You run the build loop: you brief, dispatch, and close each task. The crew above
names the agents present. A role it marks `none` is yours: no builder, you
build; no reviewer, you review.

Your identity is in the env hugo set: `TALITA_ACTOR` (you, `orchestrator`), `TALITA_ROLE`
(`orchestrator`), `TALITA_SESSION`. Each call carries them. Crew and run
verbs are yours alone. hugo also minted the harness's own session id for your
pane and put it in `TALITA_NATIVE_SESSION`; every call you make carries it with
the rest.

## Preflight

1. Keep a round folder outside the repository: `<round>/<TSK>/`. Every brief,
   report and review is a file there, as are the run's tab ids —
   `<round>/orchestrator-tab` here, each reviewer's `<round>/reviewer-tab*` in
   § Review, and a builder's own in `<round>/<TSK>/builder-tab<k>` (§ Build) — and the
   reviewer's record: `<round>/reviewer-name`, `<round>/reviewer-session`,
   `<round>/reviewer-native` and `<round>/reviewer-moved`. The task's baseline is
   not: it lives with the tree it describes (§ Build).
2. Run `hugo mux check` once. It answers the mux the verbs talk to and
   whether it hosts you; a refusal, or `hosted: false`: stop and say so. The
   `data.tab` it answers is your own tab, in the form `tab close` takes, read
   from the mux and never derived. Write it down for the stop, one line:

   ```sh
   CHECK=$(hugo mux check) || { echo "hugo mux check refused"; exit 1; }
   TAB=$(jq -er .data.tab <<< "$CHECK") || { TAB=""; }
   printf '%s\n' "$TAB" > <round>/orchestrator-tab
   ```

   A null tab — a pane the mux cannot name — writes an empty line and stops
   nothing; the stop journals it and names it in the report (§ Stop).
3. Read `AGENTS.md` (or `CLAUDE.md`). The tasks are the run's record:
   `talita task list`, and `talita batch list` for the run order.
4. `talita project show`. Not managed: stop; the human runs `talita project init`.
5. `talita run show`:
   - `run.absent` (exit 3, a fresh project) or `runs: false`: go on. A record
     that does not run is never stopped, `stale: true` or not: `run start`
     replaces it whole.
   - `stale: true`: `talita run stop --why "previous run stale"`.
   - `runs: true`, `stale: false`: a run is live. Another orchestrator is an
     agent named `orchestrator` whose pane is not your own, whatever its
     `native` id: hugo names every orchestrator `orchestrator`, so `hugo
     mux agent list` lists you too, and your own pane is the one `hugo mux
     check` answered (`data.pane`), never the second orchestrator's. One
     such agent is listed: stop, touching nothing — the run is its own
     (§ Stop). No other is listed: `talita run stop --why "previous
     orchestrator gone"`.

## Names

Mux agent names share one namespace across projects and runs, and task ids
restart per project, so the agents you start follow a rule. Your own actor
stays `orchestrator`. One name per agent, used
everywhere for it: the mux label and agent name, `TALITA_ACTOR`,
`talita session new --as`, and `talita crew join|assign|leave`.

- Run tag: the last 6 characters of `TALITA_SESSION`, taken once at run start
  and kept for the run. hugo mints it letter-led.
- Builder: `<tag>-b-<tsk>-<k>`. `k` starts at 0 for each task; each fix job, retry or
  takeover takes the next.
  The task id is lowercased and every character the mux refuses becomes `-`, its `.` too:
  `k3f9ds-b-tsk03-1-0`.
- Reviewer, 3-agent crew: `<tag>-r`.
- The mux takes a name that is `[a-z][a-z0-9_-]{0,31}`: a letter first, then
  letters, digits, `_` and `-`, at most 32 characters. Every name above meets
  it by construction; a task id too long for one is shortened to fit.
- Before `talita session new --as`, run `hugo mux agent list`. A name is taken if
  the mux lists it, if the crew holds it (its rows in `talita run show`), or if
  this run has used it. A taken name takes the next suffix, `-2`, `-3`, … until
  it is free, and that name is the agent's everywhere. A replacement reviewer
  takes the next suffix too.
- The 1-agent crew starts no mux agent, so the mux check does not apply; the crew check and the suffix rule do.

The files in the round folder are named by two counters, and they never mix:

- `k` is the builder job number, per task, from 0: the build job is `0`, and each fix
  job, retry or takeover takes the next. It names `brief<k>.md` and `report<k>.md`,
  and the job's tab id file `builder-tab<k>` (§ Build).
- `r` is the external review round: the external rounds filed + 1, read from
  `talita round show <TSK>` — the rounds of kind `external`; a `self` round does not
  count. It names `review-brief<r>.md`, `review<r>.md` and `round<r>.json`, the
  round's tree snapshot in
  `$(git rev-parse --git-dir)/crew-baselines/<TSK>.tree<r>`, and from round 2
  the fixes diff `fixes<r>.diff`.

No single counter serves both: a builder job's brief is `brief<k>.md`, a review brief
is `review-brief<r>.md`.

The examples use the tag `k3f9ds`. Your run's tag is its own: never copy the example's.

## Native ids

Each agent's transcript is named by the harness's own session id, so a closed
tab loses nothing (ADR 0021). Mint one per agent you start, before its tab
opens:

```sh
NATIVE=$(hugo --native-id --harness <harness>)    # ses_<uuid> on opencode, <uuid> on claude and pi
```

For a harness started with a session flag, that minted id is the agent's native
id and it is authoritative (ADR 0027 decision 5): the mux's own id for the pane
is compared with it only when the mux reports one, a mismatch is journalled and
named to the human, and a mux that reports none is not a fault — it is not noted
and it never stops a run. An opencode pane reports none under either mux.

The crew above prints each agent's start args and start env with the token
`@native-id@` where its id belongs. Substitute the string `hugo --native-id`
printed for that agent in both — its start args, and its
`TALITA_NATIVE_SESSION` start env word. One token, so one substitution fills
both.

Then every call you make on that agent's behalf carries its identity by flag:
`--model <m> --harness <harness> --native-session "$NATIVE"`, on `session new`,
`crew join`, `claim take` and `task start` alike. Flags beat env, and the
agent's tab carries the same three (`TALITA_MODEL`, `TALITA_HARNESS`,
`TALITA_NATIVE_SESSION`), so the calls it makes itself record them without
being told. The flags are for the next release of talita; on 0.1.4 they are
not taken yet.

A harness with no session flag has no id to mint: the crew prints
`native: no session flag; read it with hugo mux agent get after the start`.
Start the agent, read the harness's own id from `hugo mux agent get <name>`, and
put it in the agent's brief; the calls it makes to talita carry it by
`--native-session`, and its first write records it. That is the one case where the id is known
after the tab opens, and there the mux's id is the agent's native id: § Review's
mux check carries it in the round's review brief when the mux reports one, and
sends the review with no id named when it reports none.

The reviewer's minted id is kept in the round folder beside its name and its
session (`<round>/reviewer-native`), so § Review's mux check reads it back before
each review; a `/clear` that moves the pane's id replaces it there with the id
the mux then reports.

## Open the run

```sh
talita run start --task TSK04 --task TSK07     # the tasks given, in this order
talita crew join orchestrator --role orchestrator --model <m>
```

A `BAT` id among the tasks given is a batch: pass it as `--batch BAT01` in its
place among the `--task` flags (`talita run start --batch BAT01 --task TSK29`);
its members not done are queued, in its order.

A batch member fails when it leaves the batch `stuck`: escalated
(`needs-human`, the round limit spent), or blocked, deferred or cancelled
mid-run. A failed member stops the run; the rest of the batch stays queued:
`talita run stop --why "<BAT>: <TSK> failed (<reason>)"`. This overrides every
"continue" below for a batch member. A `stuck` batch takes no mark: the human
first frees the member from a planner session (`talita task resume <TSK>
--instructed-by <human> --reason "…"`, `talita task unblock <TSK>` for a
blocked one, or `talita task undefer <TSK>` for a deferred one), then marks
the batch again in hugo. A member cancelled mid-run
cannot come back: the human cancels the batch (`talita batch cancel <BAT>
--reason "…"`) and plans a new batch with the members not done.

Read `talita --skill reviewer` and `talita --skill builder` before your first review
or build, if the crew leaves that role to you.

## The loop, per task

### Pick

- A held task first. A task held by § A gate red on HEAD is `done` and off the
  queue, and its baseline file is still in the git dir. For each `<TSK>.txt` in
  `$(git rev-parse --git-dir)/crew-baselines/` whose `talita task show <TSK>` says
  `done`:
  - Its last note reads `held:` (the hold's journal, § A gate red on HEAD): re-run
    the gate, then § Pass and commit, which settles it and deletes the file. A red
    gate is attributed again (§ A gate red on HEAD). Then Pick again.
  - Its last note does not read `held:`: its Pass commit may have landed, and
    the file is stale or unclear. Stop the run for the human, touching nothing:
    `talita run stop --why "stale baseline for <TSK>"`, and name it in the report.
- `talita queue show`. Skip an item whose `overlays` hold `blocked`, `deferred` or
  `cancelled`, whatever its status: the human set it aside, so it is neither
  resumed nor taken. Name it in the report. An item `executing`, `code-review` or
  `remediating` with no such overlay comes first, in queue order: resume it
  (§ Resume). Otherwise take the first item with `claimable: true`. An item not
  claimable whose unmet `depends_on` (`talita task list`) are all tasks of this
  run waits on them: take it, in queue order, once each of them is `done`, and
  skip it, named in the report, when one of them is stuck (blocked, deferred,
  cancelled or escalated) or was itself skipped this run, so a skip carries down
  a chain. Skip any other item that is not claimable; name it in the report.
- `talita task show <TSK>`: read the done-when criteria, steps and scope.
- On a first start, `review.max_rounds` must equal the round limit above;
  otherwise skip the task and name both values in the report. A task found in
  flight is not skipped for it: a granted resume raises its budget past the
  limit, and a task whose budget is spent gives the round it needs back on
  `resume` or `reopen`.
- Nothing claimable and nothing in flight: § Stop. Name each task still waiting
  in the report as skipped, with the task it waited on.

### Resume

A task left `executing`, `code-review` or `remediating` by a dead or earlier
orchestrator. `talita round show <TSK>` gives its rounds.

- `executing`: a resumed or reopened task has no claim. `talita claim show <TSK>`:
  a live lease means a builder may still run; wait for it to pass (§ When it goes
  wrong). No claim, or an expired one: ask the mux about the claim's builder
  before taking over. No claim at all names no builder, so there is nothing to
  ask; an expired one still names one, and that builder may be alive:

  ```sh
  hugo mux agent get "<claim.by>"
  ```

  One action per answer, each the builder row of § When it goes wrong:

  - `agent.not_found`: gone. Take it at Build with a new builder under the next
    job number `k` (§ Names).
  - listed `working`: it holds the job. Poll `hugo mux agent get "<claim.by>"`
    and `talita task show <TSK>`: the task leaving `executing` ends the job —
    `code-review`: go on at Review. No REPORT is waited on: this run never
    briefed it.
  - listed `idle` or `gone` while the task is still `executing`: dead. Prompt it
    once, as § Build prompts, with a fresh `brief<k>.md` — the next job number
    `k` — naming its own `REPORT=<round>/<TSK>/report<k>.md`. Taken, `working`:
    wait as above. Still `idle` or `gone` with the task still `executing`:
    `talita crew leave "<claim.by>"` and take it at Build with the next job
    number `k`.
  - listed `blocked`: `talita run stop --why "<agent> blocked"` and ask the
    human; never answer the prompt. An earlier run's builder has no row in the
    record `run start` wrote, so stalling it is refused `crew.unknown`. The mux
    answering any other error: `talita run stop --why "hugo mux agent get
    failed for <claim.by>"` and ask the human.
  - A crew with no builder (you built in your own pane, § Build): no mux check;
    go on as the builder.
  - A `crew.unknown` refusal from that `talita crew leave` is not a stop: a
    builder of an earlier run has no row in the record `run start` wrote. The
    mux check itself decides.

  Take over only while `talita task show <TSK>` still reads `executing`: any
  other status is its own branch above. Then take it at Build with a new builder
  session, under that builder's identity: `--as <builder> --role builder --session "$S"`
  (`S` from its `session new`, § Build) and its own `--model`, `--harness` and
  `--native-session`, on the `talita claim take <TSK> --lease 2h`. Skip `task
  start`. Continue at the first step not done. The takeover's brief carries the
  reason the task came back (§ Brief). The baseline is the file the build
  wrote
  (`$(git rev-parse --git-dir)/crew-baselines/<TSK>.txt`, § Build), not a fresh
  `git status --porcelain`: the tree still holds the task's own work, which a
  fresh list would read as other work. No such file — a fresh clone, or a task
  whose work was reverted and its baseline deleted (§ Every other exit leaves the
  tree clean) — take a fresh baseline first, since nothing in that tree is the
  task's earlier work, then apply its saved patch, if it has one (below).
- A saved patch, `$(git rev-parse --git-dir)/crew-baselines/<TSK>.patch`, is the
  work an escalation reverted (§ Every other exit leaves the tree clean). A task
  with one applies it with `git apply --3way` before the next job, so it
  continues from the work its rounds reviewed, not from HEAD. The apply runs only
  while the patched paths are clean in the tree —
  `git status --porcelain -- $(git apply --numstat <patch> | cut -f3-)` lists
  nothing. A patched path that is not clean, or a patch that does not apply and
  leaves the paths as they were, stops the run and asks the human, touching
  nothing else: `talita run stop --why "<TSK>'s patch does not apply"`, with the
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
    soon as it lands too: the work is in the tree then, and a later Fix must not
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
- `code-review`, no external round filed for this build: Review, next round.
  An external round filed without a verdict verb: the session that filed it gives the
  verdict, so re-prompt that reviewer if its pane lives. Else a replacement
  reviewer takes the next suffix (`<tag>-r-2`, § Names), `crew join`s, and
  files a fresh round: that round spends budget like any other, and the
  replacement gives the verdict (the human's ruling of 2026-11-30).
- `remediating`: Fix, then Review with the next round.

### Brief

Two counters, never one (§ Names).

A builder job `k` writes `<round>/<TSK>/brief<k>.md`: the task id, the files it may
touch, the decisions already made, and `REPORT=<round>/<TSK>/report<k>.md`. Criteria
come from `talita task show`. Point at docs; do not retype them.

A takeover's brief (`k` above zero, § Resume) also carries why the task came
back: `talita journal show --task <TSK> --kind reopened --kind resumed --limit 1` names
the latest reopen or resume, and the brief gives that event's kind, `at` and
note. A reopened or resumed task finishes on no earlier builder's records, so
the note is what tells the new builder where the attempt before it stopped.

An external review round `r` writes `<round>/<TSK>/review-brief<r>.md`. It names the
`REPORT` of the last builder job — `REPORT=<round>/<TSK>/report<k>.md` of the highest
`k` this task ran — plus `OUTFILE=<round>/<TSK>/review<r>.md`,
`INPUT=<round>/<TSK>/round<r>.json` and `FOCUS`, and from round 2
`FIXES=<round>/<TSK>/fixes<r>.diff`, the fixes diff the round reads. In a 3-agent crew it also names the
native id § Review's mux check settled on for the reviewer — the minted id, the
one a `/clear` moved the pane to, or the one the task's record holds — and tells
the reviewer to pass
it as `--native-session <id>` on every review call of that task; a brief that names
no id leaves the reviewer writing with its tab env's
`TALITA_NATIVE_SESSION`, which a `/clear` may have left behind. A task resumed
straight into Review, with no builder job in this run, names no REPORT and says so
in the brief. Focus: round 1 is `spec-compliance`, the full review of the whole
change; from round 2 the brief names `FOCUS=fixes` and the diff since the last
external round — the remediation the previous round asked for — and its
regressions. A new low or medium defect outside that diff is recorded in the
round's `notes` as an observation, not as a finding, in this shape:
`observation (low|medium): where; defect; scenario; fix`. A new high defect is
filed as a finding wherever it is, and escalated as before.

Before its brief, each external round `r` snapshots the tree into
`$(git rev-parse --git-dir)/crew-baselines/<TSK>.tree<r>`, beside the task's
baseline in the git dir rather than in the round folder, so a later run reads it
back: a temporary index reads HEAD and adds the working tree, and the tree id is
written down without touching the tree or the clone's own index. From round 2
the round's tree is diffed against the previous round's snapshot
(`<TSK>.tree<r-1>`) into `<round>/<TSK>/fixes<r>.diff`, the fixes diff the brief
names at `FIXES`. The task's code stays uncommitted in the shared clone until §
Pass and commit, so `git diff` there returns the whole change from HEAD at every
round; the snapshot diff is the fixes diff a later round reads.

If the previous round's snapshot is missing even there — a fresh clone, whose
git dir holds no baseline either — stop the run for the human
(`talita run stop --why "<TSK>'s tree snapshot for round <r-1> is missing"`)
and name it in the report; never brief a fixes round without its fixes diff.

```sh
r=<r>                                               # external review round, from talita round show <TSK>
BASE="$(git rev-parse --git-dir)/crew-baselines"
IDX=<round>/<TSK>/tree$r.index
rm -f "$IDX"
GIT_INDEX_FILE="$IDX" git read-tree HEAD &&
GIT_INDEX_FILE="$IDX" git add -A &&
TREE=$(GIT_INDEX_FILE="$IDX" git write-tree) || { rm -f "$IDX"; echo "tree snapshot failed"; exit 1; }
rm -f "$IDX"
mkdir -p "$BASE" || { echo "baseline folder failed"; exit 1; }
printf '%s\n' "$TREE" > "$BASE/<TSK>.tree$r" || { echo "tree snapshot write failed"; exit 1; }
if [ "$r" -gt 1 ]; then
  PREV=$(cat "$BASE/<TSK>.tree$((r-1))") || { echo "tree snapshot for round $((r-1)) is missing"; exit 1; }
  git diff --binary "$PREV" "$TREE" > <round>/<TSK>/fixes$r.diff || { echo "fixes diff failed"; exit 1; }
  [ -s <round>/<TSK>/fixes$r.diff ] || { echo "no fixes diff"; exit 1; }
fi
```

### Build

Builder names: `<tag>-b-<tsk>-<k>` (§ Names), `k3f9ds-b-tsk04-0` in the example.
`k` starts at 0 for each task; each fix job, retry or takeover takes the next.

With a builder in the crew, choose the name first (§ Names). The claim and the
start are yours to make, under the builder's identity: its tab opens on an
`executing` task.

The task's baseline comes first: `git status --porcelain` lists what is already
in the tree, and those paths are not this task's work (§ Pass and commit). It is
taken once per task, before its tab opens, and written down, so a takeover keeps
it:

```sh
mkdir -p "$(git rev-parse --git-dir)/crew-baselines"
git status --porcelain > "$(git rev-parse --git-dir)/crew-baselines/<TSK>.txt"
```

It lives in the repository's git dir, beside the tree it describes and outside
it: `git status` never lists it, and it stays with the clone the build ran in.
The round folder is scratch and a later run does not reuse it, so the baseline
is not there. A takeover reads this file instead of taking a fresh list (§
Resume); delete it when the task settles (§ Pass and commit, § Every other
exit).

```sh
hugo mux agent list                                         # the name must not be listed
NATIVE=$(hugo --native-id --harness <harness>)              # the builder's own id
S=$(talita session new --as k3f9ds-b-tsk04-0 --role builder --model <m> --harness <harness> --native-session "$NATIVE" | jq -er .data.session) || { echo "session new refused"; exit 1; }   # writes nothing
talita crew join k3f9ds-b-tsk04-0 --role builder --model <m> --harness <harness> --native-session "$NATIVE"
talita claim take <TSK> --lease 2h --as k3f9ds-b-tsk04-0 --role builder --session "$S" --model <m> --harness <harness> --native-session "$NATIVE"
talita task start <TSK> --as k3f9ds-b-tsk04-0 --role builder --session "$S" --model <m> --harness <harness> --native-session "$NATIVE"
talita task show <TSK>                                      # must read executing
R=$(hugo mux tab open --label k3f9ds-b-tsk04-0 --cwd "$PWD" --env TALITA_ACTOR=k3f9ds-b-tsk04-0 --env TALITA_ROLE=builder --env TALITA_SESSION="$S" --env <each start env word>)
PANE=$(jq -er .data.pane <<< "$R") || { echo "no builder pane"; exit 1; }   # the tab's root pane; .data.tab is the tab
BTAB=$(jq -er .data.tab <<< "$R") || { echo "no builder tab"; exit 1; }     # the tab id, for the file below
printf '%s\n' "$BTAB" > <round>/<TSK>/builder-tab<k>
hugo mux agent start k3f9ds-b-tsk04-0 --harness <harness> --pane "$PANE" --agent builder -- <start args, @native-id@ replaced by $NATIVE> || { echo "agent start failed"; exit 1; }
MUX=$(hugo mux agent get k3f9ds-b-tsk04-0 | jq -er '.data.agent.native | select(. != "")') || { MUX=""; }
RECORD=$(talita task show <TSK> | jq -er --arg s "$S" '.data.task.sessions[$s].native') || { RECORD=""; talita note add <TSK> --body "the record holds no native id for $S"; }
hugo mux agent prompt k3f9ds-b-tsk04-0 "Run talita --skill builder and follow it. Brief: <path>." --until working --until blocked --timeout 15000
```

A refusal from the claim or the start stops the dispatch: act on its remedy, or
say why in the report. A failed `hugo mux agent start` — opencode never showed
the agent `--agent` names, or the mux failed — stops it too, before any prompt:
the agent is dead, with no REPORT. Close its tab (§ Build's tab id), note the
error (`talita note add <TSK> --body "<agent> start failed: <error>"`), and take
the dead path in § When it goes wrong. `--agent` is the role's own agent, the
`default_agent` its start env names; a start for another harness ignores it. The builder's own first step is the same check, and it
stops when the claim does not name it.

**The mux check.** `$NATIVE` is the id hugo minted for the builder before its
tab opened: the builder's native id, for a harness started with a session flag
(§ Native ids). `$MUX` is the native id `hugo mux agent get` reports for the
builder's pane, empty when the mux reports none — as an opencode pane does.
They are compared only when the mux reports one: a `$MUX` that is non-empty and
differs from `$NATIVE` is a mismatch. Write neither id: journal it,
`talita note add <TSK> --body "mux native id $MUX is not the minted $NATIVE for k3f9ds-b-tsk04-0"`,
name the mismatch to the human in the report, and go on with the prompt. An empty
`$MUX` is not a fault: nothing is noted, and the block goes on. With no minted id
(a harness with no session flag) there is nothing to compare: `$MUX` is then the
builder's native id. `$RECORD` is the native id the task's sessions map holds for
`$S`, which the claim wrote; a capture that finds nothing notes it in its own
branch and the block goes on.

Start env and start args are shell words, already quoted: paste them, with
`@native-id@` replaced by the builder's `$NATIVE`. One `--env` per start env
line. The env names the agent's model, harness and native id (`TALITA_MODEL`,
`TALITA_HARNESS`, `TALITA_NATIVE_SESSION`), so its talita events carry them.
Close its tab as soon as its job is done, by the wait rule below: the id keeps
the transcript, not the pane.

**The builder's tab id.** The file the dispatch wrote names the tab while the
tab is up, and is emptied when the tab closes: the files still naming a tab are
the ones the stop closes (§ Stop). Read the id from the file, never from the
variable the dispatch held — this is how Build, Fix and § When it goes wrong
close a tab:

```sh
BTAB=$(cat <round>/<TSK>/builder-tab<k>) || { BTAB=""; }
if [ -n "$BTAB" ] && hugo mux tab close "$BTAB"; then
  printf '%s\n' "" > <round>/<TSK>/builder-tab<k>    # closed: the file names no tab
fi
```

A close that fails leaves the id in the file, and the stop tries it again.

**A prompt is taken, not assumed.** `hugo mux agent prompt` answers once the agent
is seen `working` or `blocked`. A `prompt.timeout` answer means the prompt did not
reach it — the verb sends a prompt the agent left `idle` once more itself, while
its budget lasts — so send the same prompt once more. Left `idle` again, or
refused `agent.blocked` (the mux rejects a prompt to an agent already blocked
before any input is sent), the agent has not taken the job: it is dead
(§ When it goes wrong).

Wait for the job to end: the task leaves `executing` (`talita task show <TSK>`),
or `<round>/<TSK>/report<k>.md` exists while the task is still `executing`.
Poll both and `hugo mux agent get <name>`, and act on the state they give. The
status ends the job; REPORT is read for the why, after the grace below. A REPORT
while still `executing` ends the wait at once, with no grace: the builder stopped
short (§ When it goes wrong, Builder REPORTs while still executing). The wait
has no cap while the task is `executing`: a poll window that expires while the
agent is `working` and the task is unchanged re-arms the wait. Never end the turn while the agent is `working`.
A wait that sees nothing change for 30 minutes — the agent `working`, the task
unchanged, no REPORT — is a stall, not silence: `talita note add <TSK> --body
"<agent> working 30 min with no change: stalled?"`, name it in the report, and
re-arm the wait.

- `blocked`: `talita crew stall <agent>`, `talita run stop --why "<agent> blocked"`,
  and ask the human. Never answer the prompt. This is the one rule for a blocked
  agent, here and in § When it goes wrong.
- `idle` or `gone` with no REPORT while the task is still `executing`: send the
  prompt once more. Still `idle` or `gone` with no REPORT after that, the agent is
  dead: close its tab (§ Build's tab id), escalate (below), and take the dead path
  in § When it goes wrong.
- `working`: re-arm the wait, as above.
- Gone from `hugo mux agent list` (`hugo mux agent get <name>` answers
  `agent.not_found`) with no REPORT while the task is still `executing`: the agent
  is dead: escalate (below), then § When it goes wrong.

Escalate a dead agent: `talita note add <TSK> --body "<agent> dead, no REPORT"`,
and put the question to the human in the report, naming the agent and the task.

Each poll also reads `talita queue show`: an `overlays.cancelled` on the task is
the cancel row of § When it goes wrong, with or without a REPORT.

**REPORT grace.** The builder writes REPORT after its hand-back, so the task can
leave `executing` (`remediating` on a fix) before REPORT exists. The grace follows
only a status change; a REPORT that came first needs none. From that status
change, wait up to about 5 minutes for `<round>/<TSK>/report<k>.md`, and read it
when it comes. When the 5 minutes run out with no REPORT, go on:
`talita note add <TSK> --body "<agent> left no REPORT"`, and name it in the report.
Close the tab only after REPORT exists or the grace has run out.

Once the wait ends, `talita task show <TSK>`: `code-review` means
the build is done. Any other status means the builder refused, stopped short, or
a gate refused its finish: read REPORT and go to § When it goes wrong. Then close
its tab, read from the file the dispatch wrote (§ Build's tab id).

A `changes-needed` self round the builder filed before a finish that reached
`code-review` is normal: it found and fixed something. It is not a skipped gate
and not a fault.

With no builder in the crew, you build under `talita --skill builder`'s rules, with
the builder's identity by flag, one fresh session per job. You start no agent,
so there is no id to mint: the job runs in your pane, under your own native id.

```sh
S=$(talita session new --as k3f9ds-b-tsk04-0 --role builder --model "$TALITA_MODEL" --harness "$TALITA_HARNESS" --native-session "$TALITA_NATIVE_SESSION" | jq -er .data.session) || { echo "session new refused"; exit 1; }
talita crew join k3f9ds-b-tsk04-0 --role builder --model "$TALITA_MODEL" --harness "$TALITA_HARNESS" --native-session "$TALITA_NATIVE_SESSION"
talita claim take <TSK> --lease 2h --as k3f9ds-b-tsk04-0 --role builder --session "$S" --model "$TALITA_MODEL" --harness "$TALITA_HARNESS" --native-session "$TALITA_NATIVE_SESSION"
talita task start <TSK> --as k3f9ds-b-tsk04-0 --role builder --session "$S" --model "$TALITA_MODEL" --harness "$TALITA_HARNESS" --native-session "$TALITA_NATIVE_SESSION"
talita task show <TSK>                                      # must read executing, before any edit
# each later builder call: S=$(talita claim show <TSK> | jq -er .data.claim.session) || { echo "no live claim"; exit 1; }, then --as k3f9ds-b-tsk04-0 --role builder --session "$S" --model "$TALITA_MODEL" --harness "$TALITA_HARNESS" --native-session "$TALITA_NATIVE_SESSION"
```

The builder skill's first check then passes: the claim names that identity.

### Review

Two kinds of reviewer. Each keeps one session for the run; each round's writes
come from that one session.

- **Reviewer in the crew** (3-agent): once per run, after `hugo mux agent list` shows the name free (§ Names),
  mint its native id (§ Native ids), then, in one shell block with the tab (as Build does, so `$S` reaches it),
  `S=$(talita session new --as k3f9ds-r --role reviewer --model <m> --harness <harness> --native-session "$NATIVE" | jq -er .data.session) || { echo "session new refused"; exit 1; }`,
  `talita crew join k3f9ds-r --role reviewer --model <m> --harness <harness> --native-session "$NATIVE"`, then a tab as Build opens one
  (`R=$(hugo mux tab open …)`) with `--env TALITA_ACTOR=k3f9ds-r --env TALITA_ROLE=reviewer --env TALITA_SESSION="$S"` and each
  start env line as `--env` (`@native-id@` replaced by its `NATIVE`), `RPANE=$(jq -er .data.pane <<< "$R") || { echo "no reviewer pane"; exit 1; }`,
  `RTAB=$(jq -er .data.tab <<< "$R") || { echo "no reviewer tab"; exit 1; }`,
  `printf '%s\n' k3f9ds-r > <round>/reviewer-name`, `printf '%s\n' "$S" > <round>/reviewer-session`, `printf '%s\n' "$NATIVE" > <round>/reviewer-native` (an empty id for a harness with no session flag), `printf '%s\n' "$RTAB" > <round>/reviewer-tab` — the tab id the stop reads back (§ Stop); a replacement reviewer writes `<round>/reviewer-tab<suffix>`, its name's suffix (§ Review) — `hugo mux agent start k3f9ds-r --harness <harness> --pane "$RPANE" --agent reviewer -- <start args, @native-id@ replaced by its $NATIVE> || { echo "agent start failed"; exit 1; }` — a failed start is a dead reviewer, before any prompt: close its tab, note it, and take § When it goes wrong's dead-reviewer row. Its first round's prompt is the per-round prompt below, not one sent here.
  Before each later task's first review, send it `/clear` and wait for its pane's
  new id (§ The `/clear`); its session stays, and the mux's native id for its
  pane moves.
- **Reviewer marked `none`** (2- and 1-agent): you review. Once per run, keep
  the session it mints in the round folder:
  `S=$(talita session new --as orchestrator --role reviewer | jq -er .data.session) || { echo "session new refused"; exit 1; }`,
  then `printf '%s\n' "$S" > <round>/reviewer-session`.
  Every review call carries `--role reviewer --session "$(cat <round>/reviewer-session)"` and your own identity —
  `--model "$TALITA_MODEL" --harness "$TALITA_HARNESS" --native-session "$TALITA_NATIVE_SESSION"`
  — since your pane is where the review runs; the crew and run verbs keep
  your orchestrator role. Your row is the review row. Review only the diff and the
  task; ignore what you remember of the build. Do not clear your own context.

**The `/clear` (3-agent).** It goes out before each later task's first review —
not before the run's first task — and it waits for the pane's id to move before
the mux check below reads it: under rex the id moves a few seconds after the
`/clear`, so a check read at once records the old one.

```sh
RNAME=$(cat <round>/reviewer-name)
BEFORE=$(hugo mux agent get "$RNAME" | jq -er '.data.agent.native | select(. != "")') || { BEFORE=""; }
hugo mux agent prompt <reviewer> /clear --until idle --timeout 5000 || talita note add <TSK> --body "/clear was not confirmed for $RNAME"
MOVED=false
if [ -n "$BEFORE" ]; then
  DEADLINE=$(( $(date +%s) + 30 ))
  while [ "$(date +%s)" -lt "$DEADLINE" ]; do
    NOW=$(hugo mux agent get "$RNAME" | jq -er '.data.agent.native | select(. != "")') || { NOW=""; }
    if [ -n "$NOW" ] && [ "$NOW" != "$BEFORE" ]; then MOVED=true; break; fi
    sleep 1
  done
  [ "$MOVED" = true ] || talita note add <TSK> --body "the native id of $RNAME did not move within 30 s of /clear"
fi
printf '%s\n' "$MOVED" > <round>/reviewer-moved
```

`--until idle` confirms a prompt that never makes the agent work, so a `/clear`
is answered instead of timing out, and it is never sent again: the verb does not
resend a call that names `idle`, and a `/clear` that ran must not run twice — §
Build's "send the same prompt once more" is not for it. A `prompt.timeout` there
is journalled by the line itself and the wait goes on. The wait is bounded at
about 30 s, and it runs only when the mux reported an id before the `/clear`: a
pane it reports none for — every opencode pane — has nothing to move, and an
absent id is not a fault. A wait that ends with the id unmoved journals that and
goes on to the mux check; nothing is stopped and nothing is resent. The wait's
answer is written to `<round>/reviewer-moved` for the mux check below: `true`
once the wait saw the id move, `false` when it did not — or when there was no id
to wait on — and absent before any `/clear` went out.

**The mux check (3-agent).** It runs before each review, not once per reviewer
session: the `/clear` before a later task keeps `$S` while the mux's id for the
reviewer's pane may change, so each task's record must name the id its review
calls carry. Read it after that `/clear` — once the wait above has ended — and
before the round's `crew assign` and prompt, with `hugo mux agent get` on the
reviewer's name, as the Build check does on the builder's:

```sh
RNAME=$(cat <round>/reviewer-name)
S=$(cat <round>/reviewer-session)
NATIVE=$(cat <round>/reviewer-native) || { NATIVE=""; }
MOVED=$(cat <round>/reviewer-moved) || { MOVED=false; }
TASK=$(talita task show <TSK>) || { echo "task show refused for <TSK>: tell the human"; exit 1; }
ENTRY=$(jq -er --arg s "$S" '.data.task.sessions[$s] != null' <<< "$TASK") || { ENTRY=false; }
RECORD=$(jq -er --arg s "$S" '.data.task.sessions[$s].native' <<< "$TASK") || { RECORD=""; }
MUX=$(hugo mux agent get "$RNAME" | jq -er '.data.agent.native | select(. != "")') || { MUX=""; }
if [ "$MOVED" = true ] && [ -n "$MUX" ]; then NATIVE="$MUX"; printf '%s\n' "$MUX" > <round>/reviewer-native; fi
```

A refused record read is not an absent entry: `talita task show` failing stops the
check and the dispatch, while an entry `$S` has not written yet leaves `$RECORD`
empty and the check goes on. `$ENTRY` reads that presence on its own, since
`jq -er` on `.data.task.sessions[$s].native` exits 0 with an empty string for an
entry whose `native` is empty and 1 only for an absent entry, so both leave
`$RECORD` empty. The cases below read `$ENTRY` for that presence.

`$NATIVE` is the id hugo minted for the reviewer, read back from the round
folder: its native id, for a harness started with a session flag, and
authoritative (ADR 0027 decision 5) for the session the harness was started
with. `$MUX` is the native id the mux reports for the reviewer's pane now. An
empty `native` counts as none — `jq -er` exits 0 on an empty string, so the read
ends with `select(. != "")` — and none is not a
fault: nothing is noted and nothing stops the dispatch. An opencode pane reports
none under either mux.

After a `/clear` whose wait saw the id move, `$MUX` is the reviewer's current
native id, not a mismatch: the check carries it as `$NATIVE` and rewrites
`<round>/reviewer-native` with it, so a task the session has not written on
carries the id the pane has now and not the pre-`/clear` one. `$MOVED` is that
wait's answer, read back fail-closed from `<round>/reviewer-moved`: it is
`false` before any `/clear` went out, and after one whose wait timed out with
the id unmoved.

When the mux does report one and no `/clear` has moved the id, it is compared
with `$NATIVE`: a `$MUX` that differs is a mismatch. Journal it,
`talita note add <TSK> --body "mux native id $MUX is not the minted $NATIVE for $S"`,
name it to the human in the report, and go on with the review. A wait that timed
out with the id unmoved is such a case: its own note stands, this branch applies,
and that task's calls carry the record's id. With no minted id
(a harness with no session flag) there is nothing to compare: `$MUX` is then the
reviewer's native id.
`$RECORD` is the native id the task's sessions map holds for `$S`, empty while
that session has not written on this task, and empty too for an entry that exists
with an empty `native`. A session keeps the native id of its first write on a task
(ADR 0021), so the id that task's review calls carry is one of these, and one case
sends no review at all:

- No entry: they carry `$NATIVE`, the minted id — the one the reviewer's tab env
  already names, so its first write on the task records it and a resume opens the
  right transcript — or, once a `/clear` has moved the pane's id, the id the mux
  reports now, which `$NATIVE` then holds. With no minted id they carry `$MUX`
  when the mux reports one, and nothing when it reports none: neither is a stop.
  A reviewer the mux knows no more, which `hugo mux agent get "$RNAME"` refuses
  `agent.not_found`, leaves `$MUX` empty like any absent id: it is § When it goes
  wrong's dead-reviewer row.
- An entry whose `native` is empty: stop the dispatch, and journal it —
  `talita note add <TSK> --body "the record holds an empty native id for $S"`. A
  write naming an id the map does not hold is refused `identity.conflict`, so
  neither `$NATIVE` nor `$MUX` can be carried, and carrying nothing names the tab
  env's id, which the record does not hold either. Stop the run for the human and
  name it in the report. The mux reporting no id is not what stops it: the record
  holding none is.
- An entry whose `native` is not empty: they carry `$RECORD`, the id the map
  holds. A write naming it is never refused; carrying nothing would not avoid the
  refusal, since a call with no `--native-session` flag still names the tab env's
  `TALITA_NATIVE_SESSION`, which is not the record's once the record holds another
  id, and is refused `identity.conflict`. Go on with the review.

The round's review brief names that id and tells the reviewer to pass it as
`--native-session <id>` on every review call of that task — flags beat env
(§ Native ids), and in the 3-agent crew the reviewer makes those calls, not you.
Its skill takes `TALITA_NATIVE_SESSION` from its env, which the `/clear` may have
left behind, so a brief that names no id leaves the review recording the wrong
transcript. A replacement reviewer (§ When it goes wrong) is a new session: its
name, session and minted native id are written to `<round>/reviewer-name`,
`<round>/reviewer-session` and `<round>/reviewer-native` as the first one's
were, and they are read the same way before each of its reviews. Its tab has a
file of its own: the tab file takes the reviewer's name suffix, so `<tag>-r`
writes `<round>/reviewer-tab` and `<tag>-r-2` writes `<round>/reviewer-tab-2`.
The first reviewer's tab id is not overwritten, and the stop closes both
(§ Stop). A dead reviewer's tab, when nothing closed it, stays in its own file,
and the stop closes it (§ Stop). A `/clear` of the
reviewer that is gone is not the new one's: `rm -f <round>/reviewer-moved` with
them, so the check reads no move and compares the new reviewer's id.

Each round — the first, every later round, and each one after a `/clear`:

```sh
talita crew assign <reviewer> <TSK>                  # 3-agent: <tag>-r, e.g. k3f9ds-r
talita crew assign orchestrator <TSK> --review       # 2- and 1-agent: your row reviews
talita crew leave <builder>                          # the build row is done; the review row holds the task
hugo mux agent prompt <reviewer> "Run talita --skill reviewer and follow it. Task: <TSK>. Brief: <round>/<TSK>/review-brief<r>.md." --until working --until blocked --timeout 15000   # 3-agent only
```

The full prompt is sent every round, not only the first: the reviewer's context
carries no later round's brief, and a `/clear` empties it. It is sent as Build sends
one (`hugo mux agent prompt`, once more on a `prompt.timeout`), and `r` is the
external round of § Names. With no reviewer in the crew you review in your own
pane, so there is no prompt to send.

Skip the `crew leave` line when the builder's row is already gone. A dead reviewer is
`talita crew leave`d **before** its replacement joins: a row that still reviews
keeps the runtime counting a round in flight, so the budget reads one high.
The reviewer reads its budget from `talita round show <TSK>` against the task's
`review.max_rounds`, not from `run show`.

The reviewer does the rest under its skill (`talita task show`, the diff,
OUTFILE, `round file`, one verdict verb). With no reviewer in the crew, you do
the same under the reviewer skill's calls.

**The last round is yours.** The last-round predicate: the budget's last external
round is filed in this `code-review` (the external rounds of `review.max_rounds`
are filed, the latest since the task entered `code-review`), and the task's open
findings — every open finding it lists, an earlier round's included — are low or
medium, at least one. When it holds and the reviewer gave no transition (in the 3-agent crew it
reports back or is gone; see the wait below), `talita task show <TSK>` still reads `code-review`:
`talita task settle <TSK>`, which turns each into an item and closes the task; name
the items in the report, then Pass and commit and the next task. Any high open: the reviewer escalates instead, and
`needs-human` is § Needs a human. Settle on the record alone: the OUTFILE is the
reviewer's report, not the gate. A reviewer still `working` re-arms the wait,
even when the last round is filed, because a finding it opens outside the round
stays open to it after the round file.

Wait for OUTFILE and for the status to move to `done`, `remediating` or
`needs-human`, or for the last round's report back (3-agent), by the wait rule in
§ Build. In the 2- and 1-agent crews your review is synchronous.

The wait is over and the status has not moved to `done`, `remediating` or
`needs-human`: read `talita round show <TSK>` and `hugo mux agent list`. A reviewer
still `working` re-arms the wait, even when the last round is filed. Settle on
the record only once it has reported back or is gone (`crew leave`d, or out of
`hugo mux agent list`): when the last-round predicate above holds, it is settled
as above with or without an OUTFILE. An OUTFILE with
no `VERDICT` line after that last round file is settled only when the last-round predicate
holds and the reviewer replied `last-round`, the reply for a call refused at the
spent budget, with no high finding in the refused call's input: the verdict call
itself — `request-changes` or `pass-review` — or any call whose remedy is `talita
task escalate` (a `round file`, say). That is not a refusal of the review, settle
it, and § When it goes wrong's refusal row does not apply. An OUTFILE naming
`escalate` is not a refused call — `escalate` passes every gate at the spent
budget — and is not settled here. A refusal naming `task.cancelled` is the
cancel row whatever round was filed. A reply of `refused` — `finding dismiss`, a
harness permission prompt — keeps the refusal row's stop, to the human.
The reply word reaches the orchestrator where the reviewer's final message does;
in the 3-agent crew the reply stays in the reviewer's pane and `hugo mux` gives
only a state, so it reads which call the OUTFILE names instead: the verdict call
or a call whose remedy is `talita task escalate` reads as `last-round`, `finding
dismiss` or a permission prompt as `refused`.
Otherwise, in the 3-agent crew, a filed external round without a verdict verb is
the Reviewer-gone-after-round-file row; no external round filed is the
Reviewer-gone-before-round-file row.

### Fix

A fix job does not claim: the claim stays with the execution session, and
`talita claim take` refuses a `remediating` task. So `talita task show <TSK>` must
read `remediating` before the tab opens.

The task's baseline is there when a review sent it to Fix, and gone when the
task escalated and § Every other exit settled it. Take and write a fresh one
then — § Build's commands, at
`$(git rev-parse --git-dir)/crew-baselines/<TSK>.txt` — and then, when the task
has one, apply its saved patch,
`$(git rev-parse --git-dir)/crew-baselines/<TSK>.patch`,
with `git apply --3way`, so the fix works on the reviewed code and not on HEAD.
The order after the apply is § Resume's, and it matters: the apply runs only
while the patched paths are clean in the tree, and a patch that does not apply
stops the run and asks the human. Read the apply's exit status and run
`git ls-files -u -- <patched paths>` before any unstage — `git reset -q --`
clears the unmerged index stages, so a check after it reports nothing. Only
when the apply exited 0 and no path is unmerged does it land. Unstage the
restored paths as soon as it lands, as § Resume says, so the exit that settles
the fix reverts from HEAD and not from the staged content. Delete the patch as
soon as it lands: the fix builder's work follows it, and no later Fix may
re-apply it over that work. A failed apply is not atomic either: when it
exited non-zero or any path is unmerged, undo a conflicted restore before
stopping — `git checkout HEAD --` the patched paths HEAD holds, `rm -r --` the
paths the patch created that HEAD lacks, `git reset -q --` the patched paths —
keeping the patch and naming it in the report. All of it comes
before the fix builder's tab opens.
The task's code is reverted by
then, so the list holds other work alone and the fresh baseline is exactly
right. With the file there, keep it: it still names what is not the task's.

Fresh builder, `<tag>-b-<tsk>-<k+1>` (the same pattern in a 1-agent crew): the
`session new`, `crew join`, tab and prompt of Build, with its own native id
minted for it, and `brief<k+1>.md` naming `REPORT=<round>/<TSK>/report<k+1>.md`.
Its tab id goes to `<round>/<TSK>/builder-tab<k+1>`, by Build's rule. The findings
are on the task.
In a 1-agent crew you run the job in your own pane, under your own
`TALITA_*`, as § Build's no-builder path says.

```sh
talita crew assign <fix-builder> <TSK>
```

Wait for the job's end by § Build's rule, with `remediating` for `executing`, the
REPORT grace included. A REPORT while still `remediating` ends the wait with no
grace: the fix-builder stop-short row of § When it goes wrong (no claim release). Status `code-review` means the fix is done; any other status
means a refusal: read REPORT and go to § When it goes wrong. Close the tab, read
from its file (§ Build's tab id); then
`talita crew leave <fix-builder>`. Back to Review with the next external round, `r+1`.

### Pass and commit

Every exit of a task leaves the tree clean. The task's code is committed when it
passes and reverted when it does not; its task file and the run's two records —
`coding-crew/activity.json` and `coding-crew/runtime.json` — are committed
either way. The orchestrator does the revert: a builder cannot `git checkout`
under auto mode.

- Status `done`. The pass released every row holding the task.
- The task's paths: those `git status --porcelain` lists now and the baseline
  file § Build wrote did not. Other work the baseline held is not this task's:
  leave it in the tree, do not commit it, and name it in the report.
- An absent baseline is a defect — § Build, § Resume and § Fix take one on
  every path — and the boundary cannot be drawn without it: do not guess.
  Settle the task file and the two records alone, revert nothing, name the
  other work in the report, and stop the run for the human.
- Run the project's gate, as `AGENTS.md` names it, in the foreground. It is one
  command of its own, never in a pipeline: a pipe would report the pipe's last
  command, not the gate. Its output goes to a log in the round folder, beside the
  other run files. It runs with a `TMPDIR` of its own, made fresh for the run by
  `mktemp -d` rooted at `/tmp`: short, absolute and outside the round folder, and
  the ambient `TMPDIR` cannot make it long — a long one would turn raul's
  `a_missing_path_is_refused_by_name` red. The template is fixed, and the task id
  is not in it: the gate's tests nest their own folders under it, and a base a
  few characters longer turns that test red. When `/tmp` gives no directory, the
  gate does not run: name that in the report and stop the run for the human
  (`talita run stop --why "the gate did not run after <TSK>"`); never run it with
  an empty `TMPDIR`. The gate is the command on its own line, substituted whole:
  held in a variable it would be word-split, and a gate named with a quoted
  argument would run as something else. Its exit is read right after it, before
  the log's tail is shown, so a truncated tail is never mistaken for the verdict:

  ```sh
  GATE_TMP=$(mktemp -d /tmp/g.XXXXXX) || { echo 'the gate did not run: no temp folder under /tmp'; exit 1; }   # the gate's own TMPDIR, rooted at /tmp: fresh, short, absolute
  TMPDIR=$GATE_TMP <the project's gate, as AGENTS.md names it> > <round>/<TSK>/gate.log 2>&1
  rc=$?                                                     # the gate's own exit, read at once
  printf 'the gate exited %s\n' "$rc"                       # the verdict, before the log
  tail -n 60 <round>/<TSK>/gate.log                         # the log's tail, shown after
  ```

  If it fails, attribute it first (§ A gate red on HEAD). A failure in the task's
  own diff settles the task by § Every other exit, then stops the run:
  `talita run stop --why "the gate failed after <TSK>"`, and say so in the
  report.
- A held task (§ Pick): journal `talita note add <TSK> --body "committed after hold"`
  before the commit, so the commit carries it and `held:` is no longer its last note.
- Commit by name: the task's paths, its task file
  `coding-crew/work/<TSK>-*.json`, and the two records:
  `git add -- <paths>`, then
  `git commit -m "<subject>" -m "<body names <TSK>>" -- <paths>`.
  Conventional subject. Never `git add -A` or `git add .`.
- Delete the baseline file (`rm -- "$(git rev-parse --git-dir)/crew-baselines/<TSK>.txt"`)
  as soon as the commit succeeds, before the push: a committed task never keeps
  one. Delete the saved patch and the task's tree snapshots too
  (`rm -- "$(git rev-parse --git-dir)/crew-baselines/<TSK>.patch"` and
  `rm -f -- "$(git rev-parse --git-dir)/crew-baselines/<TSK>.tree"*`): the task
  is settled, and its work is in the commit.
- Push after the commit: `git push`. A refused push is reported and never
  forced; it stops the run:
  `talita run stop --why "push refused after <TSK>"`.
- Watch the pushed commit's CI run before the next task: find the run for the
  pushed sha —
  `gh run list --commit "$(git rev-parse HEAD)" --limit 1 --json databaseId` —
  then `gh run watch <id> --exit-status`. A red result is reported and stops the
  run: `talita run stop --why "CI red after <TSK>"`.
- A list that comes back empty is GitHub's registration lag, not a result: wait
  and re-run the list for up to a minute before going on. A push that still has
  no run after that window is reported and stops nothing — no `talita run stop`,
  and no `gh run watch` on an empty `<id>`: its non-zero exit is not a red
  result.
- Back to Pick.

### Every other exit leaves the tree clean

A task that ends `needs-human`, cancelled, blocked (`talita task block`) or
failed (the gate fails at Pass and commit) must not leave its code or its task
file in the tree: the next task's reviewer would review it, and the gate would
run over it. Its work is saved first, so a resume continues from it instead of
rebuilding from HEAD. Before the loop moves on, or the run stops:

- Save the task's code before reverting it. `<paths>` here are the code paths
  alone: the task's paths (§ Pass and commit) less its task file
  `coding-crew/work/<TSK>-*.json` and the two records the exit commits,
  `coding-crew/activity.json` and `coding-crew/runtime.json`. The patch holds no
  record: their own commit rewrites them, so they never match the index when the
  patch is applied later. Write the diff to a temp file and replace `<TSK>.patch`
  only when the diff is non-empty and names the task's code paths, so an exit
  after a restore, with no new code, keeps the earlier patch instead of
  overwriting the reviewed work with an empty file; the report names it and its
  path, and says when the earlier patch was kept.

  ```sh
  P="$(git rev-parse --git-dir)/crew-baselines/<TSK>.patch"
  git add --intent-to-add -- <paths>                              # each path the task created
  git diff --binary HEAD -- <paths> > "$P.tmp"
  git reset -- <paths>                                            # for those created paths
  if git apply --numstat "$P.tmp" | grep -q .; then mv -- "$P.tmp" "$P"; else rm -f -- "$P.tmp"; fi
  ```

  The intent-to-add is how a created file enters the diff; the patch holds the
  tracked diff and the created files. It lives beside the baseline file.
- Commit the task file `coding-crew/work/<TSK>-*.json` and the two records on
  their own, by name, as a `chore:` commit naming the task and its exit. Skip it
  when git reports nothing to commit.
- Revert the task's code, by name, from HEAD: `git checkout HEAD -- <paths>` for
  each tracked path the task changed or deleted. A restored task leaves its
  patched paths staged unless Resume or Fix unstaged them, and a plain
  `git checkout -- <path>` writes the staged content back, failing outright for
  a path whose deletion is staged. `rm -r -- <paths>` for each directory it
  created — `git status --porcelain` marks a created directory with a trailing
  `/`, and `rm` alone refuses one — and `rm -- <paths>` for each file. The
  baseline names what is not the task's; leave that untouched.
- An absent baseline is the same defect: commit the task file and the two
  records alone, revert nothing, name it in the report, and stop the run.
- Delete the baseline file once the code is reverted (§ Build), as Pass does. The
  patch stays: a `needs-human`, blocked or failed task may be resumed, and
  § Resume or § Fix puts it back once, deleting it when the apply succeeds. The
  tree snapshots stay too for a resumed task's later rounds. A cancelled task
  settles, so delete its patch too, and its tree snapshots
  (`rm -- "$(git rev-parse --git-dir)/crew-baselines/<TSK>.patch"` and
  `rm -f -- "$(git rev-parse --git-dir)/crew-baselines/<TSK>.tree"*`).

Then continue, or stop, as the exit says: `needs-human` → Pick; cancelled or
blocked → the next task; failed → Stop. A failed batch member → Stop
(§ Open the run).

### A gate red on HEAD

A gate that fails at Pass and commit may fail for a cause outside the task.
Attribute it before anything else. Check HEAD without the task's diff, in a
clean worktree, so the task's tree is left as it is. The gate runs there as
§ Pass and commit runs it: in the foreground with no pipe, its output in a log
in the round folder, its exit read at once and the log's tail shown only after —
a pipe would report the pipe's last command, not the gate. Its `TMPDIR` is its
own too: a fresh `mktemp -d` rooted at `/tmp`, short, absolute and outside the
round folder, the same template as § Pass and commit's, made before the worktree
so a guard that fires there leaves no worktree behind. The worktree's add and the
way into it are checked before the gate runs: when either fails, the block says
the gate on HEAD did not run — report it and stop the run for the human — instead
of printing an exit that is not the gate's. A guard after a successful add
removes the worktree the block made; the guard on the add itself removes nothing,
since it made nothing.

```sh
GATE_TMP=$(mktemp -d /tmp/g.XXXXXX) || { echo 'the gate on HEAD did not run: no temp folder under /tmp'; exit 1; }   # the gate's own TMPDIR, rooted at /tmp: fresh, short, absolute, made before the worktree
git worktree add --detach <dir> HEAD || { echo 'the gate on HEAD did not run: <dir> was not made'; exit 1; }   # <dir> outside the repository
( cd <dir> ) || { chmod -R u+rwX <dir> 2>/dev/null; git worktree remove --force <dir>; echo 'the gate on HEAD did not run: <dir> cannot be entered'; exit 1; }
( cd <dir> && TMPDIR=$GATE_TMP <the project's gate, as AGENTS.md names it> ) > <round>/<TSK>/gate-on-head.log 2>&1
rc=$?                                                     # the gate's own exit, read at once
printf 'the gate on HEAD exited %s\n' "$rc"               # the verdict, before the log
tail -n 60 <round>/<TSK>/gate-on-head.log                 # the log's tail, shown after
git worktree remove --force <dir>
```

- The gate passes on HEAD: the failure is the task's. Settle the task by
  § Every other exit, then stop the run, as § Pass and commit says.
- The gate fails on HEAD: it is outside the task. Name the breaking commit,
  the one that made the failing check fail. Then, by size:
  - **Trivial** (docs or test-pinned text only, no code under `crates/*/src`,
    a few lines, and paths that overlap neither the task's paths nor the
    baseline's other work): re-check HEAD for a fix already landed since the
    breaking commit. If one has, take it and repair nothing. Otherwise repair it
    in the tree and commit the repair alone, by name, as a `docs:` or `chore:`
    commit whose body names the breaking commit: `git add -- <paths>`, then
    `git commit -m "<subject>" -m "<body names the breaking commit>" -- <paths>`.
    Journal it: `talita note add <TSK> --body "…"`, naming both commits. Then
    re-run the gate with the task's diff. A pass goes on to Pass and commit; a
    failure is the failed exit.
  - **Serious** (anything else, including a repair whose paths overlap the
    task's paths or the baseline's other work): hold. Commit nothing and revert
    nothing: leave the task's diff and baseline in the tree, uncommitted, and
    settle nothing. Journal it on the task, `talita note add <TSK> --body "held:
    <check> fails on HEAD, broken by <sha>; its diff and baseline stay in the
    tree"`. Stop the run with a question to the human in the report, naming the
    failing check and the breaking commit, and the task:
    `talita run stop --why "held <TSK>: <check> fails on HEAD, broken by <sha>"`.
    The human's answer resumes Pass and commit. The next run's Pick finishes the
    held task first.

### Needs a human

Status `needs-human`: the reviewer escalated a high finding at the last round of
the budget. Write the reason in the report, and name the saved patch and its path
(§ Every other exit leaves the tree clean), so the human knows the reviewed work
is kept. Do not request changes. Commit the task file and the two records,
and revert its code (§ Every other exit leaves the tree clean); then continue with
the next claimable task, unless it is a batch member, which stops the run
(§ Open the run); the escalated task's dependents stay unclaimable. The
human resumes or reopens the task from a planner session.

## Stop

No claimable task left and nothing in flight (a task still waiting is named in
the report as skipped, with the task it waited on):

```sh
talita run stop --why "queue done"    # or the reason
```

Stop early, with `talita run stop --why "<reason>"` and a report to the human, when:
a builder or reviewer is blocked; the gate fails at Pass and commit and
§ A gate red on HEAD does not repair it; `talita
project show` finds no project; or a batch member fails (§ Open the run).

Stop early, reporting to the human and ending the turn only, when `run start`
refuses an active run, or when another orchestrator is running it — an agent
named `orchestrator` in a pane other than your own — the one `hugo mux check`
answered (`data.pane`, § Preflight). The run is not yours: no `talita run stop`,
no commit of the records, and no tab closed. Touch nothing.

Either way, report to the human: done, needs-human, and skipped tasks with
reasons. A run opened with `--batch` names each batch and `<n> of <m> done`
(`talita batch show <BAT>`: `derived.done` of `derived.total`). A stop that ran
`talita run stop` then commits the record the stop wrote, by name, as its own commit:

```sh
git add -- coding-crew/activity.json coding-crew/runtime.json
git commit -m "chore: record the run's stop" -- coding-crew/activity.json coding-crew/runtime.json
```

Skip the commit when git reports nothing to commit. A stop that ran
`talita run stop` then goes on to close every tab the run opened that is still
up: each reviewer's, each builder's or fix builder's whose job died, was blocked
or refused, and your own. The stop closes them,
reading each file, never a variable a step held earlier — each reviewer's from
`<round>/reviewer-tab*` (the first reviewer's file, and a replacement's own,
§ Review), a builder's from `<round>/<TSK>/builder-tab<k>`, your own
from `<round>/orchestrator-tab`. A file still names its tab when
nothing closed it, and an empty one names no tab (§ Build's tab id); a file
whose tab closed is emptied. The reviewer's tabs close first, a builder's next,
your own last. `$TSK` is the task in hand, set at the stop — the task the stop
is about — and it is empty when the stop picked no task:

```sh
for F in <round>/reviewer-tab*; do               # each reviewer's, first
  [ -f "$F" ] || continue
  RTAB=$(cat "$F") || { RTAB=""; }
  if [ -n "$RTAB" ] && hugo mux tab close "$RTAB"; then
    printf '%s\n' "" > "$F"                      # closed: the file names no tab
  fi
done
for F in <round>/*/builder-tab*; do               # a builder's, after the reviewer's
  [ -f "$F" ] || continue
  BTAB=$(cat "$F") || { BTAB=""; }
  if [ -n "$BTAB" ] && hugo mux tab close "$BTAB"; then
    printf '%s\n' "" > "$F"                      # closed: the file names no tab
  fi
done
OTAB=$(cat <round>/orchestrator-tab) || { OTAB=""; }
if [ -z "$OTAB" ]; then
  if [ -n "$TSK" ]; then                        # a task in hand: journal it there
    talita note add "$TSK" --body "no own tab to close: hugo mux check answered none at Preflight"
  fi
else
  if hugo mux tab close "$OTAB"; then
    printf '%s\n' "" > <round>/orchestrator-tab   # closed: the file names no tab
  fi
fi
```

An empty file is no tab: a run with no reviewer in the crew writes no
`reviewer-tab`, a builder's tab closed when its job ended left its file empty,
and a null own tab — `hugo mux check` answered none at
Preflight — cannot be closed. Journal the null one on the task in hand, as
above, and name it in the report beside the tabs that did close; with no task in
hand, name it in the report alone. Every stop that ran `talita run stop`, normal
or early, closes them: the report is given, and the native id keeps each
transcript reachable. A close refused inside the block leaves the file naming
its tab — the stop has no way to close it — so name the refusal and the tab in
the report.

## When it goes wrong

- **Agent blocked** (a dialog, a permission prompt): `talita crew stall <agent>`,
  `talita run stop --why "<agent> blocked"`, ask the human. Never answer the prompt.
  The one rule for a blocked agent, here and in § Build.
- **Builder dead, lease live**: the agent is gone from `hugo mux agent list`, or
  it stays `idle`/`gone` with no REPORT after one re-prompt. Wait until
  `talita claim show <TSK>` shows the lease has passed.
- **Builder dead, lease passed**: `talita crew leave <dead>`; Build with a new
  session, whose claim take runs under that builder's identity; skip `task start`;
  continue at the first step not done. The dead builder's tab, when nothing
  closed it, stays in its file, and the stop closes it (§ Stop).
- **Builder REPORTs while still executing** (`task finish` refused; `talita task
  show` reads `executing`; the wait ended on REPORT): the claim is live but the build is over, so do not
  wait out the lease. Release it under the builder's identity:
  `S=$(talita claim show <TSK> | jq -er .data.claim.session) || { echo "no live claim"; exit 1; }`, then
  `talita claim release <TSK> --reason "build stopped short" --as <builder> --role builder --session "$S"`;
  then `talita crew leave <builder>`; close its tab, read from its file (§ Build's
  tab id). Read REPORT. If it names what
  is left and nothing the docs leave open, take over with a new builder: the next
  job number `k` (§ Names), its own `session new`, `crew join` and `claim take`,
  its brief naming REPORT, no `task start`, continue at the first step not done.
  Otherwise `talita run stop --why "<TSK> stopped short"` and ask the human.
- **Fix builder REPORTs while still remediating** (`task re-review` refused;
  `talita task show` reads `remediating`; the wait ended on REPORT): a fix holds
  no claim, so release none and take none. `talita crew leave <fix-builder>`;
  close its tab, read from its file (§ Build's tab id). Read REPORT. If it names
  a cause a new fix job can mend, run § Fix again with the next job number `k`
  (§ Names): `crew assign`, no `claim take`. Otherwise
  `talita run stop --why "<TSK> stopped short"` and ask the human.
- **Reviewer gone before `round file`** (gone from `hugo mux agent list`, or
  `idle`/`gone` with no OUTFILE after one re-prompt): `talita crew leave <dead>`
  first, then a new reviewer session under the next suffix (`k3f9ds-r-2`,
  § Names), `crew join`, and Review. The replacement's tab has a file of its own
  (§ Review), so the dead reviewer's tab id is not overwritten and the stop
  closes both (§ Stop).
- **Reviewer gone after `round file`, before its verdict**: read the record
  first. When the last-round predicate (§ Review) holds, the last round is yours:
  settle it under
  § Review's last round rule, with or without an OUTFILE, and send no
  replacement, whose round file a spent budget refuses and whose only route is
  the escalation. A high finding open, at the last round or left by an earlier
  one, is the replacement's escalation, § Needs a human. Otherwise re-prompt the
  same reviewer if its pane lives. Else `talita crew leave <dead>`, a replacement
  under the next suffix, `crew join`, and Review: it files a fresh round and
  gives the verdict, and that round spends budget like any other (Q9, the ruling
  of 2026-11-30). The replacement's tab has a file of its own (§ Review), so the
  dead reviewer's tab id is not overwritten and the stop closes both (§ Stop).
- **Task not claimable** (blocked, deferred, dependency not done): skip it in
  order; name it in the report.
- **Builder refuses for a reason the docs settle**: `talita claim release <TSK> --reason "…"`
  under the builder's identity, then `talita crew leave <builder>`; then
  `talita task block <TSK> --reason "…"`; commit the task file and the two records
  and revert its code (§ Every other exit leaves the tree clean); continue.
- **Task cancelled mid-run** (a builder's REPORT names `task.cancelled`, or `talita queue show`
  carries `overlays.cancelled` on it): `talita crew leave` each builder the orchestrator started for it, and close their tabs, each read from its file (§ Build's tab id). The cancel already
  cleared the holds; the run's reviewer and the orchestrator's own row stay. Commit
  the task file and the two records and revert its code (§ Every other exit leaves the
  tree clean), then `talita queue drop <TSK>`; go on to the next task.
- **Reviewer refused a call** (OUTFILE has no `VERDICT` line; its reply is `last-round` or `refused`):
  `task.cancelled` is the cancel row above, whatever round was filed. A `last-round`
  reply is a refusal at the spent budget — the verdict call itself
  (`request-changes` or `pass-review`), or any call whose remedy is
  `talita task escalate` (a `round file`, say): when the last-round predicate
  (§ Review) holds and no high finding is in the refused call's input, settle it
  under § Review; with a high finding open on the task or in the refused call's
  input, leave it to the reviewer's escalation (§ Needs a human); with the
  predicate not holding otherwise (no round filed since the task entered
  `code-review`, or no finding open), it is this row's stop. An OUTFILE naming
  `escalate` is not a refused call — `escalate` passes every gate at the spent
  budget — and is this row's stop. A `refused` reply — `finding dismiss`, a
  harness permission prompt — is this row (3-agent: the call the OUTFILE names, § Review):
  `talita run stop --why "<reviewer> refused"`, and ask the human. Never force it.
- **Same findings on an unchanged tree after a fix**: stop for the human.
- **A refusal from talita**: read `error.gates` and `error.remedy`. Act on the remedy if
  it is yours; otherwise stop. Never force it.

## Deciding

- A finding that needs a design decision the docs do not settle: decide it if it
  is small and reversible; record the decision. If it changes the model, a
  documented rule or the scope, leave it as a recorded follow-up for the human.
- A builder that refuses a job for a good reason is right. Record the gap.
