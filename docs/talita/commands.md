# talita — command reference

Accepted 2026-11-22. Built: `session`, `project` (T5); `task` create and content, `show` and `list`, `scope`, `criterion add|revise|remove`, `step add|revise|remove`, `question`, `note` (T6); the `task` lifecycle verbs and overlays (T7); the `claim` verbs (T8); the `step` and `criterion` work verbs and the `evidence` verbs (T9); the `round`, `finding` and `comment` verbs (T10); the journal writer and `journal show` (T11); the runtime writer, `run`, `crew` and `queue` (T12); the `item` verbs (T13); the `batch` verbs and `run start --batch` (B3). The grammar is [ADR 0012](../decisions/0012-noun-verb-grammar.md);
the output and errors [ADR 0014](../decisions/0014-output-and-errors.md);
identity [ADR 0015](../decisions/0015-identity.md). Gate names are task-model
§ 3.3's. "TM" is `docs/tasks/task-model.md`, "LC" `crates/core/src/lifecycle.rs`.

## Conventions

```
talita [global flags] <noun> <verb> <ids…> [flags]
```

| Global flag | Env | Meaning |
|---|---|---|
| `--project <path>` | `TALITA_PROJECT` | project root. Default: walk up to the nearest `coding-crew/` (ADR 0010) |
| `--as <actor>` | `TALITA_ACTOR` | actor id, e.g. `builder-1`, `luiz` |
| `--role <role>` | `TALITA_ROLE` | `planner` · `builder` · `reviewer` · `orchestrator` · `human`. The old words `creator` and `runner` are refused (`input.invalid`), the remedy naming the new word |
| `--session <id>` | `TALITA_SESSION` | the working session. Required for every agent write, and checked to have the shape `session new` mints for that call's `--as` and `--role`: otherwise `identity.invalid` (5) |
| `--model <model>` | `TALITA_MODEL` | optional. The model that runs the call; its journal events carry it |
| `--harness <harness>` | `TALITA_HARNESS` | optional. The harness that runs the call; its journal events and the task's sessions map carry it |
| `--native-session <id>` | `TALITA_NATIVE_SESSION` | optional. The harness's own session id; needs `--harness`, and no human names one. The task's sessions map and the journal's events carry it (ADR 0021) |
| `--expect-revision <n>` | — | refuse with `conflict.revision` unless the task's revision is `n` (ADR 0016); see below |

- Flags beat env. Read verbs (`show`, `list`, `journal show`, `batch show`, `batch list`) need no identity.
- `human` is not a role: it marks the actor as `kind: human` (ADR 0015).
- **Task verbs at the top level.** `re-review TSK` is `usage.invalid` (2),
  and its remedy is the noun's call: `talita task re-review <TSK>`. Every task
  verb gets the same remedy. Typed under another noun (`crew show`), the
  remedy is `talita --help`.
- **Text values.** Any text flag takes `@<path>` to read a file, `@-` for stdin.
  Text is stored verbatim (ADR 0009). A title is one line. A value that starts
  with `@@` is the literal text after it: `@@builder-2 look` stores
  `@builder-2 look`, so a value never becomes a file it did not mean.
- **`--expect-revision`.** Checked by the writes of one existing task: every
  task verb but `task create`, and the claim, scope, criterion, step,
  question, note, evidence, round, finding and comment verbs. Any other verb
  refuses it before it runs: `input.invalid` (2), remedy: drop the flag. That
  covers the reads, `task create`, and the `session`, `project`, `item`,
  `batch`, `run`, `crew`, `queue` and `journal` verbs.
- **Durations.** `30s`, `5m`, `2h`, `1d`: a whole number above zero. `0s` is
  `input.invalid` (2). So is a duration no deadline holds, such as
  `200000000000000d`.
- **Ids.** Task first, then the part: `TSK04 FIND-02`. Parts are per task:
  `ACCEPT-nn`, `STP-nn`, `QST-nn`, `NOTE-nn`, `FIND-nn`, `CMT-nn`. talita
  allocates every id; no verb takes an id for a part it creates.
- **Output.** One JSON object on stdout (ADR 0014):
  `{"ok":true,"command":"task approve","data":{…},"wrote":[…],"journal":[…]}`
  or `{"ok":false,"command":…,"error":{"code","message","gates"?,"remedy"?}}`.
- **Side effects.** A verb that writes a task also, in the same call, appends
  its journal event (the **J** column) and, when `runtime.json` exists,
  refreshes its derived fields (ADR 0018). The write also records the acting
  agent session in the task's `sessions` map, once per session (ADR 0021).
- **The sessions map.** A task's `sessions` is keyed by talita session and
  holds `{actor, role, harness, model, native}`. The first write of a session
  records its entry; a later write by the same session keeps it. A native id
  with no harness is `identity.missing` (5), and so is a human's write that
  names one — a human's event carries neither a session nor a native id; a later
  write naming a different native id for the same session is
  `identity.conflict` (5). All write nothing (ADR 0021).
- **Who.** `planner`, `builder`, `reviewer`, `orchestrator` are agent roles;
  `any` includes humans. Role-gated verbs refuse a human (`actor.not_agent`).
- **A human's decision.** A human decides; a planner agent writes it down. The
  verbs that take `--instructed-by` — `task approve`, `task unapprove`,
  `task resume`, `task reopen`, `question answer` and `batch remove` (for a
  started member) — point a refused human at that call; `--instructed-by` is
  required on `resume`, `reopen`, `unapprove` and on a started member's
  `batch remove`, optional on `approve` and `question answer`. Every other
  role-gated verb names the role that owns it.
  [ADR 0024](../decisions/0024-batches.md) opens `task approve` and the
  `batch` writes to a human (`--role human`), the calls raul makes for one. A
  human's approval sets `planned_by` to the human's actor id: it names no
  session, so `review.independent` holds for every reviewer session.
- **No identity.** `project init` is the one write that needs no identity: it
  writes no task and no journal (ADR 0015). Every other write carries it.
- **Ownership** (roles.md): intent, scope, criteria, meta = planner;
  questions: any role asks, the planner answers; steps = planner before
  approval, builder after; claim, evidence = builder; review = reviewer, except a finding's outcome = builder; notes =
  any; status = transitions only. A write outside the role's section is
  `section.not_owned`.
- **Working builder.** In `executing`: the builder holding the claim (same
  actor and session; `claim.not_holder` otherwise). In `remediating`: a builder
  whose session is not `claim.session` (`remediation.session_distinct`).
  Step, criterion, evidence and self-round verbs need the working builder.
- **Frozen.** From `approved` on, `intent`, `scope` and
  `acceptance_criteria` refuse content writes with `section.frozen`; the
  remedy is a child task (`task create --parent`). `task unapprove` returns an
  approved, unclaimed task to `groomed` and thaws them again. Deferral, failure
  reason and evidence stay writable (ADR 0013, amended by
  [ADR 0022](../decisions/0022-unapprove-before-work.md)).

Error codes and exit codes ([ADR 0014](../decisions/0014-output-and-errors.md)).
Pinned to talita's code enum by a test:

| Exit | Class | Codes |
|---:|---|---|
| 1 | internal | `internal` |
| 2 | usage or input | `usage.invalid`, `input.invalid` |
| 3 | not found | `project.not_found`, `task.not_found`, `part.not_found`, `item.not_found`, `run.absent`, `crew.unknown`, `queue.not_queued`, `batch.not_found`, `batch.not_member` |
| 4 | refused by a rule | `status.wrong`, `gate.refused`, `section.frozen`, `task.cancelled`, `review.verdict_mismatch`, `review.budget_spent`, `review.round_filed`, `finding.closed`, `question.resolved`, `claim.held`, `claim.not_claimable`, `criterion.covered`, `criterion.not_failed`, `criterion.deferred`, `depends.cycle`, `overlay.absent`, `item.not_open`, `item.is_idea`, `item.already_shaped`, `evidence.timeout`, `project.exists`, `run.active`, `crew.exists`, `batch.order`, `batch.member_open`, `batch.member_status`, `batch.cancelled` |
| 5 | identity | `identity.missing`, `identity.invalid`, `identity.conflict`, `role.wrong`, `actor.not_agent`, `section.not_owned`, `claim.not_holder` |
| 6 | conflict | `conflict.lock`, `conflict.revision` |
| 7 | damaged store | `store.unreadable` |

Common errors, on every verb: `usage.invalid` (2), `input.invalid` (2),
`project.not_found` (3), `task.not_found` (3), `part.not_found` (3),
`identity.missing` (5), `identity.invalid` (5), `identity.conflict` (5), `role.wrong` (5),
`actor.not_agent` (5),
`task.cancelled` (4), `conflict.lock` (6), `conflict.revision` (6),
`store.unreadable` (7). Per-verb errors below add to these.

Every `conflict.lock` and `store.unreadable` refusal names its remedy:

| Refusal | Remedy |
|---|---|
| `conflict.lock`: another writer holds the lock past the wait | `retry the same call` |
| `runtime.json` does not parse | `talita run refresh --rebuild` |
| a task, item or batch file, the record, or the configuration's `[[order]]` holds an old role word (`creator`, `runner`) | `talita project migrate` |
| the journal does not parse, or holds a malformed event | `talita journal repair` |
| a file talita writes over (task, item, journal, record) names a `schema_version` newer than talita knows; `journal repair` and `run refresh --rebuild` refuse it too | `upgrade talita` |
| a task or item file does not read or parse (the task or item itself, a dependency `claim take` or `task start` reads, a task `task depend` reaches from `--on`, or a queued task or its dependency the record's `claimable` reads) | `git checkout -- <path>`, the path shell-quoted: task and item files are committed |
| a batch file does not read or parse (every batch write, `task depend`, or `run start --batch` reads the batch files as a whole, since a damaged file's members would look free) | `git checkout -- <path>`, the path shell-quoted |
| `item promote` wrote the item as promoted, the task was refused, and putting the item back failed too: the item names a task that does not exist (the refusal names both causes) | `git checkout -- <item file>`, the path shell-quoted |

The damaged file's name is in the message. Repairs move damage aside to
`<file>.bad-<stamp>` beside it and delete nothing.

A newer file still reads. A file without `schema_version` reads as the
current version. Fields talita does not know — on a task, an item, the
journal and its events, the record and its crew and queue rows — are carried
through a save unchanged.

---

## project

| Verb | Synopsis | Who | Does |
|---|---|---|---|
| `init` | `project init [--path <dir>]` | any | creates `<dir>/coding-crew/work/` and `coding-crew/.gitignore` listing `.talita.lock` (never overwrites one) with no identity. Refuses `project.exists` if a `coding-crew/` is already there. Writes no task, no journal |
| `show` | `project show` | read | paths, counts by status and kind, whether journal and runtime exist, schema version. With `--project` naming a folder that holds no `coding-crew/`, `project.not_found` (3) has the remedy `talita --project <root> project show`, `<root>` the enclosing project's; `project init` is named only when no project encloses it |
| `check` | `project check` | read | parses every file; reports unreadable files, duplicate ids, `parent`/`children[]` mismatches, dangling `depends_on`, stored criterion status ≠ derived. Each unreadable file carries its `remedy`: a task or item file `git checkout -- <path>`, the journal `talita journal repair`, the record `talita run refresh --rebuild`; an old role word `talita project migrate`. Writes nothing |
| `migrate` | `project migrate` | the human or the orchestrator (`role.wrong` otherwise) | under the store lock, renames each stored `role` value `creator` → `planner`, `runner` → `builder` in the work files, batches and `runtime.json`, atomically per file, and the `[[order]]` roles of `~/.config/coding-crew/config.toml`, comments kept. Actor ids, `by`, `author`, session ids and the journal stay as written. `data`: `{migrated: {files, roles}, config: {file, roles} \| null}`. A second run changes nothing. No journal event |

No write verb creates `coding-crew/` implicitly; `project init` does.

## task

### Read

| Verb | Synopsis | Output |
|---|---|---|
| `show` | `task show <TSK>` | `{task: <file as stored>, derived: {criteria: {ACCEPT-01: "passed"…}, review_state, lane, claimable, start_readiness: {ok, gates[]}, children_progress}}` |
| `list` | `task list [--status <s>…] [--overlay blocked\|deferred\|cancelled] [--kind <k>] [--claimable] [--lane human\|agent] [--needs-you] [--tag <t>]` | `{tasks: [{id, title, status, overlays, kind, claim?, claimable, priority, depends_on}], unreadable: [{id, file, error, remedy}]}`; `priority` is `urgent\|high\|normal\|low`, `depends_on` the task ids it waits on; tasks in id order (numeric, not string); a task file that does not parse is in `unreadable`, never skipped |

Derived values are computed with core's one rule each (TM § 12), so talita
and raul cannot disagree.

`--overlay` may be given more than once; a task matches when it carries any
of the named overlays, as `--status` does. Cancellation is an overlay, not a
status: `--status cancelled` is `input.invalid`, and its remedy names
`talita task list --overlay cancelled`.

### Create and content (planner, before approval)

| Verb | Synopsis | Who | When | Writes | J |
|---|---|---|---|---|---|
| `create` | `task create --title <t> [--kind task\|bug\|feature] [--parent <TSK>]` | planner | — | new task in `draft`; id from the scan; with `--parent`, id `TSK03.n` and both `parent` and the parent's `children[]` | `created` |
| `retitle` | `task retitle <TSK> --title <t>` | planner | draft, groomed | title, slug, file rename (old file removed) | — |
| `describe` | `task describe <TSK> [--outcome <t>] [--problem <t>]` | planner | draft, groomed | `intent` | — |
| `prioritize` | `task prioritize <TSK> --priority urgent\|high\|normal\|low` | planner | draft, groomed; after approval while not done or cancelled | `meta.priority`; after approval also `NOTE-nn {priority <old> -> <new>}` | `commented`, after approval |
| `estimate` | `task estimate <TSK> --effort S\|M\|L` | planner | before `approved` | `meta.effort` | — |
| `tag` | `task tag <TSK> [--add <t>…] [--remove <t>…]` | planner | before `approved` | `meta.tags` | — |
| `depend` | `task depend <TSK> --on <TSK>…` | planner | draft, groomed, approved (unclaimed) | `depends_on`; refuses a missing task or a cycle (`depends.cycle`) | — |
| `undepend` | `task undepend <TSK> --on <TSK>…` | planner | same | `depends_on` | — |

`meta` is "mutable, pre-approval" (TM:163); talita enforces it. Priority is
the one exception: it is the human's run order, so it stays open while the
task is `approved`, `executing`, `code-review`, `remediating` or
`needs-human`, and a change there is journaled — a `NOTE-nn` in the task and a
`commented` event, both naming the old and the new value. `done` refuses it,
and a cancelled task refuses every write. `estimate` and `tag` stay
pre-approval. A small task's `kind` is set at create and not changed (inv-raul
gap 18).

### Lifecycle

One verb per core `Event`. The gates run inside core's `transition()`; talita
reports every failing gate, not only the first ([decision 6](decisions.md)).

| Verb | Synopsis | From → to | Who | Gates | Also writes | J |
|---|---|---|---|---|---|---|
| `groom` | `task groom <TSK>` | draft → groomed | planner | `intent.outcome_present` · `criteria.present` · `criteria.verified` (every criterion has a `verification`) · `scope.out_of_scope_declared` | — | `groomed` |
| `approve` | `task approve <TSK> [--instructed-by <human>]` | groomed → approved | planner; human (ADR 0024: raul calls it) | `questions.resolved` · `criteria.covered` · `steps.done_when_present` (step rules skipped for a small task) | `planned_by` = acting session (a human's actor id); freezes intent, scope, criteria | `approved` (note: `instructed by <human>`, when given) |
| `unapprove` | `task unapprove <TSK> --instructed-by <human> --reason <t>` | approved → groomed | planner | `claim.held` (no live claim) · `human.instructed` (flag present) | clears `planned_by`; removes an expired claim; crew rows holding the task released; thaws intent, scope, criteria | `groomed` (note: `instructed by <human>: <reason>`), then `released` if a claim was removed |
| `start` | `task start <TSK>` | approved → executing | builder | `overlay.clear` (not blocked or deferred) · `task.claimed` (holder, lease live) · `dependencies.satisfied` | — | `started` |
| `finish` | `task finish <TSK>` | executing → code-review | builder, claim holder (else `claim.not_holder`) | `steps.settled` · `evidence.attached` · `criteria.proven` · `self_round.filed` · `task.claimed` (new on finish) | crew: builder idle | `review_requested` |
| `pass-review` | `task pass-review <TSK>` | code-review → done | reviewer | `review.verdict_ok` · `review.no_open_findings` · `review.within_budget` · `review.criteria_not_failed` · `review.independent` · `review.round_current` (new) · `review.round_owner` (new) | crew: holds cleared; queue: done | `completed` |
| `settle` | `task settle <TSK>` | code-review → done | orchestrator | `review.round_left` (new) · `review.round_current` · `review.findings_exist` · `review.finding_high` (new) | per open finding an item (kind `bug`), the finding `fixed` with resolution `item ITMnn`; crew: holds cleared; queue: done | `item_raised` per item, then `settled` |
| `request-changes` | `task request-changes <TSK>` | code-review → remediating | reviewer | `review.verdict_changes_needed` · `review.findings_exist` · `review.budget_left` · `review.independent` · `review.round_current` · `review.round_owner` | — | `changes_requested` |
| `re-review` | `task re-review <TSK>` | remediating → code-review | builder | `review.findings_closed` · `criteria.proven` (no criterion failed) · `remediation.session_distinct` | appends `review.re_reviews[] {at, after_round, by, session}`; crew: builder idle | `remediated` |
| `escalate` | `task escalate <TSK>` | code-review → needs-human | reviewer | `review.budget_exhausted` · `review.independent` · `review.verdict_changes_needed` · `review.round_current` · `review.round_owner` (the last three skipped when the budget is spent and the entry's round is not the acting session's) | crew: holds cleared | `escalated` |
| `resume` | `task resume <TSK> --instructed-by <human> --reason <t> [--grant-rounds <n>]` | needs-human → executing; → remediating when a finding is open | planner | `human.instructed` (flag present) | `--grant-rounds` raises `review.max_rounds` by `n` ([decision 22](decisions.md)); with the budget spent and no grant, `max_rounds` rises to one past the rounds filed, so the next review has a round to file; to executing, removes any claim; to remediating, keeps it; crew rows holding the task released | `resumed`, then `released` if a claim was removed |
| `reopen` | `task reopen <TSK> --instructed-by <human> --reason <t> [--grant-rounds <n>]` | done → executing | planner | `human.instructed` | as `resume`'s grant, on the same terms; removes any claim; crew rows holding the task released | `reopened`, then `released` if a claim was removed |

`review.round_current` and `review.round_owner` are defined in
[ADR 0017](../decisions/0017-review-record.md): the latest external round was
filed at or after the task's last entry into `code-review`, and by the acting
session.

`settle` is the orchestrator's ([ADR 0025](../decisions/0025-the-orchestrator-settles-the-last-round.md)):
with the budget spent, it turns each open low or medium finding into an item and
takes the task to `done`. An item's title comes from the finding's heading, its
body names the task, the finding, the severity and the finding's text, and its
scope is the finding's `where` line. A high finding refuses it
(`review.finding_high`): the reviewer's `request-changes` while a round is left,
the escalation once the budget is spent.

With the budget spent no round can be filed by anyone, and the entry's round
belongs to the session that filed it. A reviewer that did not file it — a
replacement whose predecessor died before its verdict — has no verdict to give,
so `escalate` skips `review.verdict_changes_needed`, `review.round_current` and
`review.round_owner` and rests on the record: the human decides at
`needs-human`. A task in `code-review` with the budget spent thus always has a
route out — the entry round's verdict for its filer (`pass-review` or
`escalate`), the escalation for anyone else.
`task.claimed` on `finish` is defined in
[ADR 0020](../decisions/0020-claims-and-leases.md); `resume` and `reopen` release
the claim whatever its lease (ADR 0020, amended 2026-11-24), except a `resume`
into `remediating`, which keeps it. `human.instructed` is in
TM § 3.2 but not in LC; talita checks it as "the flag names a human".

`unapprove` withdraws an approval before work starts
([ADR 0022](../decisions/0022-unapprove-before-work.md)): the task returns to
`groomed`, its frozen sections are writable again, `planned_by` is cleared and
it must be approved again. A live claim refuses it; an expired claim is
released, as on `resume` and `reopen`. After `start` the status is `executing`
and the child task stays the route.

Errors: `status.wrong` (4), `gate.refused` (4, `gates[]` lists each failing
gate), `role.wrong` (5). A `finish` by someone other than the claim's holder,
in its session, is `claim.not_holder` (5) and names the holder; its remedy is
`talita claim show <TSK>`.

### Overlays

| Verb | Synopsis | Who | Gate | J |
|---|---|---|---|---|
| `block` | `task block <TSK> --reason <t>` | any | `overlay.reason_present` | `blocked` |
| `unblock` | `task unblock <TSK>` | any | blocked overlay present | `unblocked` |
| `defer` | `task defer <TSK> --reason <t>` | any | `overlay.reason_present` | `deferred` |
| `undefer` | `task undefer <TSK>` | any | deferred overlay present | `undeferred` |
| `cancel` | `task cancel <TSK> --reason <t>` | any | `overlay.reason_present` | `cancelled`; with a live claim also `released` |

Overlay writes set `{reason, by, at}`; `by` is the actor id. A cancelled task
refuses every later write (`task.cancelled`). Cancel releases a live claim.
Clearing an overlay that is not set: `overlay.absent` (4).

## scope

Planner, draft or groomed. Frozen after.

| Verb | Synopsis | Writes |
|---|---|---|
| `include` | `scope include <TSK> --item <t>` | appends to `scope.in_scope` |
| `exclude` | `scope exclude <TSK> --item <t>` | appends to `scope.out_of_scope` |
| `drop` | `scope drop <TSK> --in <n>` or `--out <n>` | removes entry `n` (1-based, as `show` lists them) |

## criterion

| Verb | Synopsis | Who | When | Writes |
|---|---|---|---|---|
| `add` | `criterion add <TSK> --description <t> --verification <t>` | planner | draft, groomed | new `ACCEPT-nn`, status `pending`. A verification whose first word is not on PATH, a shell builtin or keyword, or a path to no executable file, adds a warning `criterion.verification_not_command` naming the word; the write still applies |
| `revise` | `criterion revise <TSK> <ACCEPT> [--description <t>] [--verification <t>]` | planner | draft, groomed | the two fields. A criterion with no verification refuses `task groom` (`criteria.verified`); its remedy is this call. A `--verification` gets the same warning as `add` |
| `remove` | `criterion remove <TSK> <ACCEPT>` | planner | draft, groomed | removes it; refuses if a step `covers` it (`criterion.covered`) — revise the step first |
| `defer` | `criterion defer <TSK> <ACCEPT> --reason <t> --follow-up <TSK>` | working builder | executing, remediating | `deferral`, stored status `deferred`. `--follow-up` must name a task the project holds, other than `<TSK>`: a task it holds no file for is `task.not_found` (3), and `<TSK>` itself is `input.invalid` (2) |
| `undefer` | `criterion undefer <TSK> <ACCEPT>` | working builder | executing, remediating | clears `deferral`; status re-derived |
| `explain` | `criterion explain <TSK> <ACCEPT> --failure-reason <t>` | working builder | executing, remediating | `failure_reason`; refused unless the derived status is `failed` (`criterion.not_failed`) |

No verb writes a criterion's `status` directly. talita writes the stored
mirror from `effective_status()` on every evidence or deferral write (TM:158).

## step

| Verb | Synopsis | Who | When | Writes |
|---|---|---|---|---|
| `add` | `step add <TSK> --action <t> --done-when <t> [--covers <ACCEPT>…] [--files <p>…] [--after <STP>…] [--deviation <t>]` | planner before approval; working builder after | draft, groomed; executing, remediating (working builder) | new `STP-nn`, `order` last. After approval `--deviation` is required: a new step is a deviation |
| `revise` | `step revise <TSK> <STP> [same flags]` | same | same | the given fields; after approval `--deviation` required |
| `remove` | `step remove <TSK> <STP>` | planner | draft, groomed | removes. After approval use `skip`: the record stays |
| `begin` | `step begin <TSK> <STP>` | working builder | executing, remediating | `in-progress` |
| `done` | `step done <TSK> <STP> [--deviation <t>]` | working builder | executing, remediating | `done`. Refused on a `failed` step (`status.wrong`): `step begin` retries it, `step skip --deviation` settles it as skipped |
| `skip` | `step skip <TSK> <STP> --deviation <t>` | working builder | executing, remediating | `skipped`; why is required |
| `fail` | `step fail <TSK> <STP> --deviation <t>` | working builder | executing, remediating | `failed` |

Reorder: later. `--covers` and `--after` refuse unknown ids.

## question

| Verb | Synopsis | Who | Writes | J |
|---|---|---|---|---|
| `ask` | `question ask <TSK> --question <t>` | any | new `QST-nn`, `open`, `raised_by`, `raised_at` | — |
| `answer` | `question answer <TSK> <QST> --answer <t> [--instructed-by <human>]` | planner | `resolved`, `answer`, `resolved_by`, `resolved_at`, `instructed_by` (the human `--instructed-by` names; a question is not journaled). Second answer: `question.resolved` (4) | — |

Append-only (TM:163): no withdraw. A question that no longer applies is
answered with why.

## note

| Verb | Synopsis | Who | Writes | J |
|---|---|---|---|---|
| `add` | `note add <TSK> --body <t>` | any | `NOTE-nn {author, body, at}` | `commented` |

## evidence

[ADR 0019](../decisions/0019-evidence.md). The working builder, in
`executing` or `remediating`. Append-only.

| Verb | Synopsis | Does |
|---|---|---|
| `run` | `evidence run <TSK> <ACCEPT> [--timeout <dur>, default 10m] [--summary <t>]` | runs the criterion's `verification` with `sh -c` in the project root; records `command`, `exit_code`, `summary`, `at`, `by`, `session`. Summary: `--summary` if given, else the last non-empty line of output, else `exit <code>` when the command printed nothing, cut to 200 chars. Output returns the exit code, the derived status and the output's last 40 lines. The command runs in its own process group: once `sh` exits its exit code stands, and output still held by a child it left is read for a short grace, then the group is killed and what was read stands; at the timeout the whole group is killed. A SIGINT, SIGTERM or SIGHUP to talita kills the group, records nothing, and exits `128 + signo`. A run that prints nothing records `exit <code>` as its summary, so exit 0 with no output reads `passed`; there is no `evidence.summary_empty` warning any more |
| `override` | `evidence override <TSK> <ACCEPT> --reason <t>` | appends `{command: "", exit_code: 0, summary: <reason>, manual: true, …}`. The criterion reads `passed`, marked manual in raul. Refused (`status.wrong`) on a criterion whose latest command run passed: it is already proven. A later failed run lifts the refusal |

Errors: `evidence.timeout` (4; the run is still recorded, exit code absent →
`unproven`), `criterion.deferred` (4), `status.wrong` (4) on an override of a
command-proven criterion. `evidence run` on a criterion with no verification is
`input.invalid` (2), and its remedy is `criterion revise … --verification <cmd>`.

## claim

[ADR 0020](../decisions/0020-claims-and-leases.md). Builder.

| Verb | Synopsis | When | Writes | J |
|---|---|---|---|---|
| `take` | `claim take <TSK> [--lease <dur>]` | approved and claimable (no overlay, deps done, no live claim); or executing with no claim or an expired lease, and no `blocked` overlay (takeover) | `claim {by, session, at, lease_expires_at}`; default lease 2h; crew row of this actor: holds, executing | `claimed` |
| `renew` | `claim renew <TSK> [--lease <dur>]` | holder (same actor and session) | `lease_expires_at` | — |
| `release` | `claim release <TSK> --reason <t>` | holder; approved or executing | removes `claim`; crew row released | `released` |
| `show` | `claim show <TSK>` | read | the claim and whether it is live | — |

Errors: `claim.held` (4, a live claim by another), `claim.not_claimable`
(4, with the failing condition), `claim.not_holder` (5). `claim.not_holder`
names the holder in its message and its remedy is `claim show`; with no claim
at all, the remedy is `claim take`.

## round

[ADR 0017](../decisions/0017-review-record.md).

### `round file`

```
talita round file <TSK> --kind self --focus <f> --verdict ok|changes-needed [--notes <t>]
talita round file <TSK> --kind external --focus <f> --verdict ok [--notes <t>]
talita round file <TSK> --input <path|->
```

| | self | external |
|---|---|---|
| Who | working builder | reviewer |
| Status | executing, remediating | code-review |
| `n` | `0` | external rounds filed + 1 |
| Findings | none | via `--input` only |
| Budget | not counted | counted; refused past `max_rounds` (`review.budget_spent`, remedy `task escalate`); the last round escalates with its findings open (the human's ruling, 2026-11-23); a replacement whose dead predecessor filed that last round escalates too, since no round can be filed |
| One round an entry | — | the session that filed a round in this `code-review` gives its verdict instead of filing another (`review.round_filed`); a replacement reviewer in a new session files a fresh round, which spends budget (the human's ruling, 2026-11-30) |
| Session check | — | acting session ≠ `planned_by` (`review.independent`, checked at filing too) and ≠ `claim.session` |

Focus values: `spec-compliance`, `edge-cases`, `security`, `empirical`, `design`
and `fixes`. Round 1 is the full review (`spec-compliance`); from round 2 the
focus is `fixes` — the diff since the last external round and its regressions
(ADR 0025 amended 2026-12-14). A new low or medium finding outside that diff is
recorded in the round's `notes` as an observation for an item, not as a finding;
a high finding is still a finding.

A task counts its external rounds when it enters `code-review` (`review.entry_round`):
a round numbered above that count was filed in this review, one at or below it
is a verdict on an earlier one and is stale, whatever the clock's grain.

Writes the round `{n, kind, focus, reviewer: actor id, session, verdict, at,
notes, findings[]}`, allocates `FIND-nn` for each input finding with status
`open` and `created`, and sets `review.verdict` to this round's verdict.

Verdict rules, checked against the whole round before anything is written:

| Rule | Code |
|---|---|
| external `ok` with an open finding on the task | `review.verdict_mismatch` |
| external `ok` while a criterion's effective status is `failed` | `review.verdict_mismatch` |
| external `changes-needed` with no finding in the round | `review.verdict_mismatch` |
| `--focus` equal to the previous external round's | `review.focus_repeated` (warning in output, not a refusal — [decision 20](decisions.md)); the focus is `fixes` from round 2 on, so each later round repeats the previous one by design: the warning is expected and does not refuse it (ADR 0025 amended 2026-12-14) |

Input schema (`--input`), closed — unknown keys refused:

```json
{
  "kind": "external",
  "focus": "spec-compliance",
  "verdict": "changes-needed",
  "notes": "free text",
  "findings": [
    { "ref": "D1", "severity": "high", "description": "markdown: where, defect, scenario, fix" }
  ]
}
```

Output: the round, and `refs`: `{"D1": "FIND-03"}`. J: `round_filed`, plus
`finding_raised` per finding.

| Verb | Synopsis | Output |
|---|---|---|
| `show` | `round show <TSK> [<n>]` | rounds (or one), each with its findings |

## finding

| Verb | Synopsis | Who | When | Writes | J |
|---|---|---|---|---|---|
| `open` | `finding open <TSK> --severity low\|medium\|high --description <t>` | reviewer, the session that filed the latest round | code-review; latest round is external, `changes-needed`, filed since the task entered code-review (`review.round_current`, remedy `round file --input`) | `FIND-nn`, linked into the latest round's `findings[]` | `finding_raised` |
| `resolve` | `finding resolve <TSK> <FIND> --resolution <t>` | builder, session ≠ `claim.session` | remediating | `fixed`, `resolved`, `resolution` | `finding_resolved` |
| `dismiss` | `finding dismiss <TSK> <FIND> --reason <t>` | builder, session ≠ `claim.session` | remediating | `dismissed`, `resolved`, `resolution` = reason | `finding_resolved` |

Outcome written once: a second `resolve` or `dismiss` is
`finding.closed` (4). `resolve`/`dismiss` check
`remediation.session_distinct` at write time, so the executing session cannot
close its own findings and then hand them to another session to `re-review`.

## comment

| Verb | Synopsis | Who | Writes | J |
|---|---|---|---|---|
| `add` | `comment add <TSK> <FIND> --body <t>` | any agent role; human | `CMT-nn {author, body, at}` under the finding. Allowed on a closed finding | `commented` |

## item

Smaller tasks (`docs/tasks/smaller-tasks.md`). Planner, except the items
`task settle` raises (the orchestrator's, ADR 0025). Items are not
journaled themselves; an item a settled finding raises is named by an
`item_raised` event on the task (ADR 0025).

| Verb | Synopsis | When | Writes |
|---|---|---|---|
| `create` | `item create --kind idea\|feature\|bug --title <t> [--body <t>] [--scope <t>…] [--tag <t>…]` | — | new `ITM<nn>`, `open` |
| `show` / `list` | `item show <ITM>` · `item list [--status] [--kind]` | read | `item list`: `{items: [{id, title, kind, status, promoted_to}], unreadable: [{id, file, error, remedy}]}`, items in id order; an item file that does not parse is in `unreadable`, never skipped |
| `shape` | `item shape <ITM> --kind feature\|bug [--scope <t>…]` | open, kind idea | kind and scope; id unchanged |
| `dismiss` | `item dismiss <ITM> --reason <t>` | open | `dismissed`, `dismissed_reason` |
| `promote` | `item promote <ITM> [--parent <TSK>]` | open, kind feature or bug | item `promoted`, `promoted_to`; new task in `draft` with one criterion (item first, then task). With `--parent`, the task is the child `TSK<nn>.<m>`: `parent` set, the parent's `children[]` extended, and the parent refused as `task create --parent` refuses it (`task.cancelled`, `task.not_found`). Journal on the new task: `created`, note `from ITM<nn>` |

Errors: `item.not_open` (4), `item.is_idea` (4, remedy: shape it first),
`item.already_shaped` (4), `item.not_found` (3).

## batch

[ADR 0024](../decisions/0024-batches.md); the record and its rules are TM
§ 10a. Writers: a planner, or a human (`--role human`; raul calls these for
the human). Any other role is `role.wrong` (5). Every write checks the three
rules (order, one open batch, members) against the whole batch before it
writes, and a cancelled batch refuses every write (`batch.cancelled` (4)).
`--expect-revision` is refused, as on the `item` verbs.

| Verb | Synopsis | Who | Writes | J |
|---|---|---|---|---|
| `create` | `batch create --title <t> [--task <TSK>…]` | planner, human | new `BAT<nn>` from the scan of `batches/`; `tasks[]` the `--task` flags in order | `batch_created`, then `batch_added` per task |
| `retitle` | `batch retitle <BAT> --title <t>` | planner, human | title, slug, file rename (old file removed) | `batch_retitled` |
| `add` | `batch add <BAT> --task <TSK>… [--after <TSK>]` | planner, human | inserts the tasks, in the order given, after `--after` (a member), else at the end | `batch_added` per task |
| `remove` | `batch remove <BAT> --task <TSK>… [--instructed-by <human>]` | planner, human | removes the members; an unstarted member freely; a started member only once it is stuck, done or released and on the human's word (`--instructed-by <human>`); an in-flight member — one a crew row holds or a live claim covers — is refused even with the flag, else `batch.member_status`; writes the batch file and the journal only, never `runtime.json` (ADR 0018) — while a run is open the orchestrator drops a removed member's marked queue row (`talita queue drop <TSK>`) only when no crew row holds the task, no live claim covers it, and its status is not `executing`, `code-review` or `remediating` — done and skipped rows included; a marked row in flight stays, and W6 waits on it as any task in flight (ADR 0018 amended 2026-12-14); a row whose `batch` no longer lists it reads `batch_left: true` in `queue show`/`run show` (a batch file that does not parse makes both reads refuse `store.unreadable` (7), remedy `git checkout -- <path>`, rows unmarked) | `batch_removed` per task; the note `instructed by <human>` when given |
| `move` | `batch move <BAT> <TSK> --after <TSK>\|--first` | planner, human | moves one member after another member, or to the front | `batch_moved` |
| `cancel` | `batch cancel <BAT> --reason <t>` | planner, human | `overlays.cancelled {reason, by, at}`; the members are untouched and free to join another batch | `batch_cancelled` |
| `show` | `batch show <BAT>` | read | `{batch: <file as stored>, derived: {status, done, total, members: [{id, title, status, overlays, claimable}]}}` |  — |
| `list` | `batch list [--status <s>…]` | read | `{batches: [{id, title, status, done, total, tasks}], unreadable: [{id, file, error, remedy}]}`, in id order; `status` the derived one, `done` of `total` the count hugo draws | — |

Refusals, each with its remedy:

| Code | When | Remedy |
|---|---|---|
| `batch.not_found` (3) | no batch has the id | `talita batch list` |
| `batch.not_member` (3) | `--after`, `move` or `remove` names a task the batch does not hold | `talita batch show <BAT>` |
| `batch.order` (4) | a member would come before a member it depends on, or depends on a task outside the batch that is not done and in no earlier open batch; the message names both | `talita batch move <BAT> <TSK> --after <dep>`, or `talita batch add <BAT> --task <dep>` |
| `batch.member_open` (4) | the task is already a member of another open batch; the message names it | `talita batch remove <other> --task <TSK>` |
| `batch.member_status` (4) | an added task is started, done or cancelled; or a removed member is in flight (a crew row holds it or a live claim covers it), or has started and the call names no `--instructed-by` | once it is stuck, done or released, `talita batch remove <BAT> --task <TSK> --instructed-by <human>`; an in-flight member waits until stuck, done or released; none for an added task: a started member stays without the human's word, a done one is no new work |
| `batch.cancelled` (4) | the batch is cancelled | `talita batch create` |
| `store.unreadable` (7) | a batch file does not parse: every batch write, `task depend`, `run start --batch`, `queue show` and `run show` refuse, naming the file; the reads leave rows unmarked (a write refuses since its members would look free) | `git checkout -- <path>`, the path shell-quoted |

A task named in `--task` that does not
exist is `task.not_found` (3). `task depend` on a member of an open batch
also checks the order, and refuses with `batch.order` (4).

## session

| Verb | Synopsis | Output |
|---|---|---|
| `new` | `session new --as <actor> --role <role>` | `{session: "ses-<role>-<actor>-<random>", env: "TALITA_ACTOR=… TALITA_ROLE=… TALITA_SESSION=…"}`. Writes nothing |
| `show` | `session show` | the identity this call resolves to — actor, role, session, model, harness and native session — and where each part came from (flag or env) |

## run, crew, queue — the runtime record

[ADR 0018](../decisions/0018-runtime-and-journal-writers.md). Orchestrator:
a write with another agent role is `role.wrong`; a human is `actor.not_agent`.
The reads (`run show`, `queue show`) need no identity.

Written fields are set by these verbs; derived fields (queue `status`,
`claimable`, `overlays`, `round`, `budget`, `findings`, `severities`) are
recomputed from the task files on every write, a task verb's included. Every write of the
record stamps `updated_at` with the instant it uses. None of these verbs
touches a task file or the journal.

| Verb | Synopsis | Writes |
|---|---|---|
| `run start` | `run start [--task <TSK>]… [--batch <BAT>]…` | new `runtime.json`: `started_at` now, the queue from the `--task` and `--batch` flags in the order given (one id each: `--task TSK01 --task TSK02`); a `--batch` adds its members not done, in its order, each row carrying `batch: <BAT>`, an empty crew, `stamp.runs: true`. Refuses `run.active` if a record with `runs: true` exists (remedy `talita run stop --why <t>`); `task.not_found` for an unknown id; `batch.not_found` (3) for an unknown batch, `batch.cancelled` (4) for a cancelled one, `store.unreadable` (7) while any batch file does not parse (remedy `git checkout -- <path>`), and `input.invalid` (2) for a task named twice, by `--task` or through a batch |
| `run stop` | `run stop --why <t>` | `stamp {runs: false, why}`; every crew row `idle`, keeping its hold |
| `run show` | `run show` | the record, plus `stale` against its `updated_at` (read); each queue row whose `batch` no longer holds its task is marked `batch_left: true` (computed on read, never stored); a batch file that does not parse refuses `store.unreadable` (7), remedy `git checkout -- <path>`, rows unmarked |
| `run refresh` | `run refresh [--rebuild]` | recomputes every derived field and writes the record. Repair after a crash. A record that does not parse is `store.unreadable` (7), remedy `talita run refresh --rebuild`. `--rebuild` moves it to `runtime.json.bad-<stamp>` and writes a fresh one: `stamp {runs: false, why: rebuilt}`, empty crew and queue, derived fields recomputed; `data` adds `moved_aside`. The human may call `--rebuild` too (`--role human`) |
| `crew join` | `crew join <actor> --role builder\|reviewer\|orchestrator --model <m>` | new crew row `{role, model, actor, state: idle}` |
| `crew leave` | `crew leave <actor>` | removes the row |
| `crew assign` | `crew assign <actor> <TSK> [--review]` | `holds`, `since` now, state `executing` (builder, orchestrator) or `reviewing` (reviewer; orchestrator with `--review`, Q5). `--review` on a builder's row is `input.invalid` (2) |
| `crew idle` | `crew idle <actor>` | state `idle`, keeps `holds` |
| `crew stall` | `crew stall <actor>` | state `blocked` (the agent cannot go on). Word chosen so it is not read as the task overlay |
| `queue add` | `queue add <TSK>… [--before <TSK>]` | appends (or inserts) ids, each once; every id the run took stays. `--before` must name a queued task: one the project holds but the queue does not is `queue.not_queued` (3), remedy `queue add` of it; one the project does not hold is `task.not_found` (3) |
| `queue drop` | `queue drop <TSK>…` | removes the ids it holds; the rest changes nothing. The orchestrator drops a removed batch member's marked row only when no crew row holds the task, no live claim covers it, and its status is not `executing`, `code-review` or `remediating` — done and skipped rows included; a marked row in flight stays, and W6 waits on it as any task in flight (ADR 0018 amended 2026-12-14) |
| `queue show` | `queue show` | the queue with derived status, claimable and overlays (read). A row's `overlays` is its task's, as `task show` names them: `{}` when none is set. A row whose `batch` names no batch or a batch whose `tasks[]` no longer lists its task is marked `batch_left: true`, computed on read and never stored; a batch file that does not parse refuses `store.unreadable` (7), remedy `git checkout -- <path>`, rows unmarked |

Outputs: `run start|stop|refresh` and `run show` carry `{"runtime": <record>}`
(`run show` adds `"stale"`); the crew verbs `{"crew": [rows]}`; the queue verbs
`{"queue": [items]}`. A verb that writes the record names `runtime.json` in
`wrote`, and so does every task write while the record exists.

**Stale.** `run show` reports `stale: true` when the time since the record's
`updated_at` — the instant of its last write — passes the longest lease the
crew holds. A lease's length is its claim's `lease_expires_at` minus its `at`;
a lease that has already expired still counts, and a record with no `updated_at`
or no held lease is never stale. One whose `updated_at` does not parse is
stale, as a malformed lease reads expired.

Errors: `run.absent` (3), `run.active` (4), `crew.unknown` (3),
`crew.exists` (4). A record that does not parse refuses the write with
`store.unreadable` (7); a project without one has no runtime, not a broken one.
A batch file that does not parse makes `queue show` and `run show` refuse
`store.unreadable` (7), remedy `git checkout -- <path>`, rows unmarked.

## journal

Written as a side effect of task verbs (ADR 0018); `repair` is its one
write verb.

An event carries `at`, `kind`, `task`, `by` (the role word) and, when the
call named them, `model`, `harness` and `native` (the harness's own session
id); plus its `note` when the act has one. `session` is the acting agent's
session, and absent for a human (ADR 0018, ADR 0021).

An event whose `kind` is a string this build does not know is a pass-through:
the reader skips it and does not count it unreadable, and a write or `journal
repair` carries it through unchanged in place (ADR 0018, amended 2026-12-14).
An entry whose JSON text would not round-trip unchanged (duplicate keys, a
number or string this reader would re-spell) counts `unreadable`; the write
guard refuses it and `journal repair` moves it aside.

| Verb | Synopsis | Output |
|---|---|---|
| `show` | `journal show [--task <TSK>] [--since <ts>] [--kind <k>…] [--limit <n>]` | readable events, oldest first; `unreadable` count (unknown kinds are skipped, not counted) |
| `repair` | `journal repair` | the human or the orchestrator (`role.wrong` otherwise). Leaves events of an unknown kind in place; moves every malformed event (including an unknown-kind entry a rewrite would alter), and every fragment of a journal that does not parse, to `activity.json.bad-<stamp>` (`events`, `fragments`, and `original`: the whole file as it was); rewrites the journal with the readable and pass-through events in order. `kept` counts both. `data`: `{kept, moved, moved_aside?}`. A clean journal is not written |

---

## Core `Event` → command

Every `Event` in LC:86-107 maps to exactly one command.

| Event | Command | Note |
|---|---|---|
| `Groom` | `task groom` | content moved to `task describe`, `scope`, `criterion` |
| `Approve` | `task approve` | also sets `planned_by` |
| `Unapprove` | `task unapprove` | `approved` → `groomed`; also clears `planned_by` and thaws the frozen sections |
| `Start` | `task start` | |
| `Finish` | `task finish` | |
| `PassReview` | `task pass-review` | |
| `Settle` | `task settle` | the orchestrator's; the last round's low and medium findings become items (ADR 0025) |
| `RequestChanges` | `task request-changes` | |
| `ReReview` | `task re-review` | |
| `Escalate` | `task escalate` | |
| `ResumeWork` | `task resume` | **renamed**: `resume_work` → `resume`, as the skill docs already say |
| `Reopen` | `task reopen` | |
| `Block` · `Unblock` · `Defer` · `Undefer` · `Cancel` | `task block` · `unblock` · `defer` · `undefer` · `cancel` | |

No `Event` exists for: create (a `Store` call), claim (new core operation,
ADR 0020). No Event is dropped.

## Documented verbs, renamed or dropped

The flat verbs in `docs/skills/task-authoring.md:222-234` and
`docs/skills/task-review.md:215-223`:

| Skill doc | Here | Change |
|---|---|---|
| `talita create "<t>"` | `task create --title` | noun added; title is a flag |
| `talita list` / `show <id>` | `task list` / `task show` | noun added; JSON output |
| `talita groom <id> --outcome --problem --out-of-scope --criterion` | `task describe` + `scope exclude` + `criterion add` + `task groom` | **split**: one verb, one intent |
| `talita add-step` | `step add` | |
| `talita approve` | `task approve` | |
| `talita ask` / `answer` | `question ask` / `answer` | |
| `talita set-meta --priority --effort --tags` | `task prioritize` / `estimate` / `tag` | **split**: no field setter |
| `talita reopen` / `resume` | `task reopen` / `resume` | now need `--instructed-by` and `--reason` |
| `talita block` … `undefer` | `task block` … `undefer` | |
| `talita review <id> --focus --verdict --note` | `round file --kind external` | `--note` → `--notes`, the field's name |
| `talita finding <id> --severity --description` | `round file --input` or `finding open` | |
| `talita comment <id> <FIND> "<body>"` | `comment add <TSK> <FIND> --body` | |
| `talita pass-review` / `request-changes` / `escalate` | `task pass-review` / `request-changes` / `escalate` | |
