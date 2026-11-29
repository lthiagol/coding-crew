# coding-crew — orchestration state

Updated 2026-11-29.
Branch `main`, remote `https://github.com/lthiagol/coding-crew.git`.
The gate is `make check` (`make ci` is an alias): `cargo fmt --all -- --check`,
`cargo clippy --all-targets -- -D warnings`, `cargo test --workspace`,
`bash scripts/test-pty-sweep.sh`.

**What is built is in [`DONE.md`](DONE.md).** This file is the live state: what
is open, what is next, and what has been decided.

---

## SCOPE

Two TUIs: **raul** for the work, **hugo** for the flow. The Autopilot tab is
gone from raul; the automation's questions live in hugo, which is one sidebar
for configuration and one main pane for what is running, with no tabs. Its
configuration is centralized under `~/.config/coding-crew/`, and that folder is
created on demand when it does not exist.

**talita is built** (the human, 2026-11-23): T5, T6, T7, T8, T9, T10, T11,
T12, T13 and T14 of `docs/talita/roadmap.md` are closed. T8 (claim) and T9
(steps at work and evidence) have the word too (the human, 2026-11-23):
they come before the dogfood, which needs claims and evidence. T14 (docs and
skills) has the word as well: the docs and the flow skills speak talita's
grammar, and a test pins them to it.
Then agents dogfood it into a sandbox project under `examples/`, which
replaces random fixtures in `mock-data/`.

`crates/core` is shared and stays editable.

---

## HOW TO RESUME

1. Read `AGENTS.md`, then `docs/`.
2. Read this file, and `docs/plan.md` — the plan holds the small units with
   their done-when lines, the grooming, and the open questions.
3. Read the last review's rulings — they are durable, in the design record for
   the unit that was reviewed.
4. Pick the first open item you can finish.
5. Run `make check` before you claim anything is done.
6. Update this file when the item is closed, and move its record to
   `DONE.md`.

The build loop is the global skill `herdr-crew` (`~/.claude/skills/herdr-crew/SKILL.md`): Haiku builders fresh per job, one Opus reviewer cleared per unit, round files in the session scratchpad. `flow/` is not read by it.

Round files do not survive the machine; copy what matters into this file or the design record before a unit closes.

The hugo proposals' rulings are in `docs/hugo/design-record.md`, and the
defects the review found are in the known-issues block of
`docs/hugo/tui-proposals/index.html`.

### Where the last session stopped (2026-11-24, evening)

- `main` holds this session's work, pushed: DF3–DF6, F1, F2, O1, O2
  (O2a, O2b, O2c). `make check` green after each merge. The worktree
  `../coding-crew-cc2` (branch `cc2/followups`) is merged into `main` and can
  be removed.
- Crew: Haiku builders (effort high), Opus reviewer (effort medium), herdr-crew
  slug `cc` on `main`, `cc2` in the worktree for parallel units.
- O2 is built and ran live (L5, then L5a's fixes and a clean re-run); see `DONE.md`.
- hugo's config holds the opencode trio for L5; the human's own is
  `~/.config/coding-crew/config.toml.bak-2026-11-24`.
- Waiting on the human: DF, this repository on its own `coding-crew/`; unit
  101 waits for the `v0.1.0` tag. Ask; don't pick.
- 2026-11-29: unit F (`docs/talita/flow.md`) and TH1–TH6 closed; see `DONE.md`.
  Next: DF, on an installed release. Pushed to `origin/main` (`154e359`).
- 2026-11-27: units A (journal `session`) and B (agent names by a rule)
  closed by the claude-crew subagents; see `DONE.md`. The agent-id follow-up
  is closed by B.
- Lesson: a Haiku builder hit a permission prompt on a Python heredoc editing
  the Makefile (the classifier misread `$$` as `rm`); auto mode allowed it in
  time. When `unit.sh` stops on a blocked builder that then finishes, resume
  the review over its report rather than spawning a new builder.

---

## THE OPEN UNITS

Queued in `docs/plan.md`, in order. Units 0–100, 63b and 70b are closed; their
record is in `DONE.md`. Nothing is in flight; the tree is clean. The crew
wound down at 13:55 on 2026-11-23 for the weekly limits reset. The talita
queue (T5 → T6 → T7 → T10 → T11 → T13, then the `examples/` dogfood) stopped
after T6: T5 and T6 are closed. Since then the opencode crew (deepseek-v4.1-flash builder, glm-5.3
reviewer, slug `oc`) fixed the macOS catalogue failure and built T7. The long-path sweep is closed. T13 is closed too: a MiniMax orchestrator on branch
`mm/talita` (a trial of an opencode orchestrator) ran the opencode crew again — deepseek-v4.1-flash builder,
glm-5.3 reviewer, slug `mm` — and the review was clean in one round. T10 is closed too, on the same branch and the same crew, one clean round. T11 is closed as well: the journal writer, two rounds — the review found the two-file window a failed journal write leaves, now on the record in ADR 0018, and the cancel row of `commands.md`. T8 is closed: the claims, one clean round; the crew-row side effects wait for T12. T9 is closed too: the steps at work and the evidence, two rounds — the review found the override on a deferred criterion, masked by the deferral, and a stale `--expect-revision` checked only after the command had run. The dogfood run is closed too: two sandbox projects under `examples/`, written by talita alone, and `examples/DOGFOOD.md` with nine entries. Unit T11a is closed: `task approve --instructed-by` writes the human's name into the `approved` note, and the fifth round's escalation is ruled intended (2026-11-23). Unit DF1 is closed too: the six `examples/DOGFOOD.md` entries of the run — the finish and escalate remedies, the human's route, `task list --overlay`, the readiness's `overlay.clear`, and `project init`'s identity — are fixed. Unit DF2 is closed as well: `question answer --instructed-by` writes the human on the question's own `instructed_by`, and every journal event carries the call's optional `--model`/`--harness` (their envs too); the sandboxes' journals and task files are untouched. All nine `examples/DOGFOOD.md` entries are closed: six fixed by DF1, one by T11a, one ruled intended, one closed by DF2's ruling on the actor. T12 is closed too: the runtime writer — `run`, `crew` and `queue` write `runtime.json`, every talita write recomputes its derived fields, the task verbs make their crew rows certain, and the record talita writes for the mock's state is the mock's record, field for field (only the run's `started_at` and the rows' `since` are this run's). Unit T12a is closed too: the record's last write is its own optional `updated_at` — talita stamps it on every write of the record, `run show` measures staleness from it against the longest lease the crew holds, a record without it is never stale, and the mock carries it through the generator. T14 is closed too: the skill docs and the flow skills speak talita's noun–verb grammar, the drift table's doc-fix rows are closed, and a test pins the docs to the grammar. On 2026-11-24 the second dogfood run (DF3) and its fixes (DF4–DF6), the follow-ups F1 and F2, and O1 and O2 closed; their record is in `DONE.md`. L5 passed the same day, after L5a. Next: DF. Unit 101 waits for the human's `v0.1.0` tag.

| phase | units | needs |
|---|---|---|
| 1 · cleanup | ~~95 hugo on PATH~~ · ~~96 docs drift~~ · ~~97 consistency~~ · ~~98 test hardening~~ · ~~99 rulings in the UI~~ | nothing; ready |
| 2 · distribution | ~~100 version and releases~~ · 101 Homebrew formulae | 101 needs a first tag. The taps exist: `lthiagol/homebrew-tap`, `lthiagol/homebrew-dev`; the `homebrew` project skill publishes to them |
| 3 · talita | ~~T5–T14~~ | closed |
| 3 · the orchestrator | ~~O1 its job, designed~~ · ~~O2 its job, built~~ · ~~L5 live~~ | nothing |
| 3 · hardening | ~~TH1–TH6 talita before dogfooding~~ | closed |
| 3 · review fixes | 24 findings CR-R, CR-T, CR-C, CR-H (§ Code review findings) | CR-T4 needs a ruling |
| 3 · dogfooding | DF this repository on its own `coding-crew/` | TH1–TH6, CR high/med |
| 4 · live checks | L1–L4 in `docs/plan.md` § Live checks | a human, a machine or a font |

Units in one phase that touch different crates can run in parallel worktrees:
96 (docs, theme comments, generator note) and 97 (core, raul, engine) do not
overlap; 98 and 99 both touch raul and run after them. Deferred: the light
themes and a theme file on disk (`docs/plan.md` § Deferred).

---

## CODE REVIEW FINDINGS (2026-11-29, before DF)

Whole-crate review, Opus high, one reviewer per crate; `crates/engine`
(vendored) skipped, `crates/theme` clean. Each finding was reproduced or
checked in the code. Fix high and medium before DF; low as possible.

### raul
- **CR-R1 [high]** `crates/raul/src/path.rs:1516` — `wrap` slices `rest` by a `head` that dropped control chars → panic off a char boundary. A title of BEL + 100 `é` crashes the Path tab. Fix: walk `rest`'s own offsets or strip control chars; add a test.
- **CR-R2 [med]** `path.rs:1042,1143-1149` — layout measures with `text_width` (ignores ESC/BEL), the check with `Line::width()` → a title with an OSC sequence hides BLOCKED and every later branch. Fix: one measure, or strip control chars once.
- **CR-R3 [med]** `data.rs:91-121`, `app.rs:622-635` — duplicate ids are all kept; the model says keep the higher revision (as `Store::list`). Two rows, cursor stuck, stale copy feeds dependencies. Fix: core's rule; the test `duplicate_ids_keep_the_file_name_order` asserts the bug.
- **CR-R4 [med]** ids sorted as text (TSK100 before TSK11): `tasks.rs:145,159`, `sort.rs:41,49`, `data.rs:236`, `path.rs:347`. Fix: `store::by_number`.
- **CR-R5 [med]** `backlog.rs:670-688,739-745` — one long title drops id/kind/state from its whole group. Fix: keep the id, cut the title.
- **CR-R6 [low]** `app.rs:1284-1305,1319` — filter line counts chars, not columns (CJK overflows); private copy of theme's `tail_to`. Fix: use `tail_to`/`text_width`.
- **CR-R7 [low]** `data.rs:79-82` — an unreadable work folder reads as "no work folder". Fix: report the error.

### talita
- **CR-T1 [med]** `crates/talita/src/lifecycle.rs:487,509` — `task resume`/`reopen` store the raw `--reason` (`@file`, `@-`) instead of the text read. Fix: pass `required_text(...)`'s result; test `@`.
- **CR-T2 [med]** `parts.rs:181-190` — `criterion defer --follow-up` accepts the task itself → every criterion deferred onto itself, `finish` with no evidence. Fix: refuse `follow_up == task.id`, `input.invalid`.
- **CR-T3 [med]** `evidence.rs:47-77`, core `bounded.rs:84,117` — a command that exits but leaves a background child holding stdout is reported `evidence.timeout` after the full bound. Fix: keep the exit code once the child exits; stop reading after a short grace.
- **CR-T4 [med, ruling]** `task.rs:236-262` vs core `lifecycle.rs:332-352` — `task show` says start is refused on a blocked/deferred task (`overlay.clear`), `task start` accepts it. Recommended: add the overlay check to core's start gates.
- **CR-T5 [low]** core `bounded.rs:70-72` — on timeout only `sh` dies; `cargo` and its children keep running. Fix: own process group, kill the group.
- **CR-T6 [low]** `lifecycle.rs:46` — every move reads dependency files; a damaged dependency refuses `block`/`cancel` with `store.unreadable`. Fix: read them for `Start` only.
- **CR-T7 [low]** `review.rs:283-299` — `finding open` skips `check_round_current`; after `re-review` a finding can land on the old round. Fix: run the check.
- **CR-T8 [low]** `item.rs:191` — `item list` returns a bare array (ADR 0014) and silently skips unreadable items. Fix: `{items, unreadable}`, document in commands.md.

### core
- **CR-C1 [med]** `crates/core/src/store.rs:572-581` — `promote_item` saves the item `promoted_to = TSKnn` before the task; a failed task write strands the item and `next_id` reuses TSKnn. Fix: restore the item on failure (or reserve promoted ids in `next_id`).
- **CR-C2 [low]** `store.rs:266-281,335-349` — `load` ignores a damaged copy when another copy of the id parses; `save` then deletes it via `remove_other_copies`. Breaks TH5a. Fix: refuse `TaskUnreadable`, or skip cleanup while any copy is unreadable.
- **CR-C3 [low]** `config.rs:235-239` — absent-check before the lock, defaults written without re-check → a second raul can overwrite the first's saved settings. Fix: re-check under the lock or `create_new`.

### hugo
- **CR-H1 [med]** `crates/hugo/src/app.rs:2292-2295` — round timeline counts review only on a `reviewer` row; in 1–2-agent crews the orchestrator reviews → `○ review` beside `⠋ reviewing`. Fix: any role in `Reviewing`; test.
- **CR-H2 [med]** `app.rs:1595-1599` — the orchestrator's tab env lacks `TALITA_MODEL`/`TALITA_HARNESS` (skill.rs:162-165 and orchestrator.md:20-21 require them) → its journal events have no model/harness. Fix: push both in `launch_request`; test.
- **CR-H3 [low]** `pick.rs:29-41` — `gaps` misses an effort the model does not take (`max` on haiku). Fix: gap when levels are known and the effort is absent.
- **CR-H4 [low]** `app.rs:1521-1527` — `can_start` treats an unreadable config as no gaps → footer shows `s start` that fails. Fix: require a session.
- **CR-H5 [low]** `launch.rs:196-211` — pane id read with `?` before `after` exists; the error does not name the open tab. Fix: build `after` right after `tab_id`.
- **CR-H6 [low]** `launch.rs:179-251` — no test runs the real `Herdr` launcher (resend-once, `after_tab`, `agent_not_found`). Fix: scripted fake `herdr` on PATH, as `catalog::scratch_tool`.

---

## DECISIONS OF RECORD

- **Harden talita before DF** (2026-11-29, the human). talita is the blocker
  if it breaks; hugo and raul can be worked around. Units TH1–TH6 in
  `docs/plan.md` § Before dogfooding, with the audit's rulings (A7, A1, A2,
  schema) there. `docs/talita/flow.md` is the day-to-day flow, W1–W26; its
  rulings: interactive review is the agent in a reviewer session; `reopen`
  keeps `--instructed-by`; hugo's orchestrator is `orchestrator`; each fix job
  is a fresh builder; a task cancelled mid-run releases only its builders;
  no takeover note without a holder.
- **Handoffs are traced by session; agents are named by a rule**
  (2026-11-27, the human). A handoff is a journaled task transition between
  agents, not a mid-session resume. Every journal event carries the acting
  agent's `session` (ADR 0018, superseding in part the 2026-11-23 actor
  ruling). The orchestrator picks its agents' names by the rule in its skill:
  tied to the run, unique in herdr and the crew. Units A and B, `DONE.md`.
- **The orchestrator's job is accepted** (2026-11-24, the human). Every
  recommendation of `docs/hugo/orchestrator.md` § Open questions, Q1–Q14:
  the orchestrator commits one task at `done`; a job is done when its file is
  in and the status agrees; agents are briefed by `hugo --skill <role>` plus a
  brief path; the orchestrator stops writing `TODO.md`; the orchestrator's row
  takes the review state (`crew assign --review`) and ADR 0005 follows the crew
  rule; the task's `max_rounds` binds; hugo mints the orchestrator's session;
  `task resume` and `task reopen` release the claim (a resume into
  `remediating` keeps it, 2026-11-29); a lost reviewer is
  re-prompted, else the run stops; after `needs-human` the run continues;
  the pane stays up after a run; `make install` ships talita; the gate runs
  three times; the next orchestrator stops a dead run.
- **The review state** (2026-11-24, the human): `open-findings` when any
  finding is open; `pending-review` in `code-review` with no external round
  filed since entering it; `clean` when the latest external round is filed and
  none is open; none otherwise. `task-model.md` § 12.
- **Work and evidence** (2026-11-24, the human, the second dogfood run): a
  failed step is retried with `step begin` before `step done`; `evidence
  override` on a criterion its command already proves is refused; `task groom`
  refuses a criterion with no verification.

- **Staleness is the record's `updated_at` against the longest lease**
  (2026-11-23, the human). `run show` calls the record stale when the time
  since its last write — the record's own optional `updated_at`, stamped by
  talita on every write — passes the length of the longest lease the crew
  holds. The file's modification time plays no part: the record lives in the
  project's folder, so a clone or a copy would make a dead run look fresh. The
  lease's length is the claim's `lease_expires_at` minus its `at`; a lease that
  has already expired still counts (the crashed case), and a record with no
  `updated_at`, or with no held lease, is never stale. `run start` writes a new
  record (ADR 0018).
- **The review budget's last round escalates** (2026-11-23, the human). When
  the budget is spent, the last round escalates to a human with its findings
  open; that is the intended behaviour, not a defect. `examples/DOGFOOD.md`
  keeps the rule; no code change.
- **`project init` needs no identity** (2026-11-23, the human). It creates
  `coding-crew/work/` and writes no task and no journal, so there is nothing
  to attribute. It is the one write that needs none; ADR 0015 names the
  exception.
- **The actor is not recorded** (2026-11-23, the human). The journal's `by`
  stays the role word; the role and the model are what matter, and the harness
  is an extra. Every event carries an optional `model` and `harness`, from
  `--model`/`--harness` or `TALITA_MODEL`/`TALITA_HARNESS`, flag over env
  (ADR 0018).
- **A question's answer names its human** (2026-11-23, the human). The name
  lives on the question's own `instructed_by`, because questions are not
  journaled: `question answer --instructed-by` writes it. The journal's note
  stays the home for `approve`, `resume` and `reopen` (ADR 0015).
- **talita's design is accepted** (2026-11-22, the human). `docs/talita/` and
  ADRs 0012–0020; `docs/talita/roadmap.md` holds the build order, units
  T1–T14. T1–T4 are built in core (units 84–87), with no talita code. T5
  onward waits on the human's word.
- **Grooming of 2026-11-23** (the human). The order is cleanup (95–99), then
  distribution (100–101), then talita (T5–T12) and the orchestrator's job (O1,
  O2), then dogfooding (DF). Every recommended ruling was taken:
  `ProjectLock::save` keeps `&mut Task`; transitions alone write `status`;
  `questions` splits into ask (any role) and answer (the creator) at T6; a
  takeover is refused while an `executing` task is blocked; ADR 0018 is
  followed (`approved` and `remediated` as it words them); the footer marks
  dropped chips `+N keys`; the `?` overlay is specified and shows a scroll
  indicator; raul's Settings shows a missing `harness` or `effort` as an empty
  row that can be set; an odd crew paints no size; the journal keeps refusing
  writes over unreadable events; raul's event icons, `orchestrator-01` and
  `needs.rs:338` stand. Distribution is a tagged release plus Homebrew formulae built from source: `coding-crew` in `lthiagol/homebrew-tap`, `coding-crew-dev` in `lthiagol/homebrew-dev`, published by `.claude/skills/homebrew`.

- **hugo is found on PATH** (2026-11-23, the human). Agents run `hugo
  --skill <role>`, so `hugo` must be on PATH; Homebrew is the install that
  gives it. A source build is told which folder to add, and `s` refuses to
  start without it. Unit 95. It replaces the live test's follow-up, which asked
  for hugo's own path in the prompt.

- **The crew is the roles present** (2026-11-22, unit 70). Three agents are one
  per role; two are the orchestrator and the builder, and the orchestrator
  reviews; one is the orchestrator alone, which builds and reviews. The
  orchestrator is always present.
- **27 roles, ruled by the human 2026-11-22.** The document's palette grows
  from eighteen roles to twenty-seven: the eighteen, eight syntax roles for
  the code's tokens — `document.syntax.keyword`, `.string`, `.number`,
  `.function`, `.type`, `.comment`, `.variable` and `.tag` — and
  `document.quote`, a block quote's bar and text, from the human's coloured
  design of the same day. The count of 2026-11-21 is superseded. The
  apartness rules hold for the new roles too, except that list depths 1 and 2
  may share a hue with a heading or an alert (2026-11-22, amending the rule in
  palettes.md); depth 3 keeps it.
- **The document gets eighteen roles of its own** (2026-11-21). Not leaf's
  thirty-six — our chrome palette is deliberately quiet, and the document
  should not fight it. Eighteen is the number the human chose; the syntax
  roles and the quote role of 2026-11-22 make it twenty-seven.
- **A row's second line** (2026-11-21): the review state on Needs you and Path,
  the item's own body on Backlog. Those are the facts a human decides on, and
  all of them are already in the model. **The mechanism is settled per tab:**
  the review state is a compact **suffix** on the row, not a second line — a
  second line would move the Path tree's row arithmetic, and a Path row that
  grows a line changes what the tab counts. The **Backlog's body is a second
  line**, dim and indented to where the row's title starts, cut by the theme
  crate's shared `cut_to` so a cut body ends in the tab's own `…`; a row with
  a body is two lines everywhere the tab counts, and a row is drawn in both
  its lines or in neither.
- **The state file is a Markdown pair** (2026-11-21): `TODO.md` for the live
  state, `DONE.md` for the archive. The archive no longer lives in the live
  file.
- **raul draws task content; hugo draws tasks only as items of a queue.** The
  seam is the data.
- **Done tasks are counted on Path, listed on Tasks** (2026-11-22, the human's
  ruling). Path ends with a FINISHED row that counts the done tasks; the Tasks
  tab is their home. Closes the open question on done tasks. Unit 77.
- **Store discovery accepts any folder named `coding-crew`** (2026-11-22, the
  human, review F4). Kept as is. A checkout of this repository is discovered as
  a project; the limit is recorded in ADR 0010. A marker would fix it, and waits
  for a writer.
- **A round is numbered by the model, unpadded** (2026-11-21). The review
  heading reads `Round 1`, not `Round 01`. The self pre-screen is round 0, and
  padding it would render "Round 00"; the model's own number is what the
  record holds. The human's sketch wrote "Round 01" to show the nesting, and
  the number was its example. Ruled on the SPEC review's reading of the
  kickoff; a one-line change and its pins would overrule it.
- **An absent effort is a gap** (2026-11-22, unit 65 review). An agent with no
  `effort` is not yet picked: `s` refuses to start over it, and the sidebar
  says `pick an effort` on the warning slot. `task-model.md` and `screens.md`
  say so. This replaces the earlier note that an absent effort runs on the
  harness's default.
- **Recessed surfaces** (2026-11-22, unit 67). The human ruled hugo's sidebar
  surface a step darker than the base, not lighter, so the 3:1 floor holds in
  every colour preset. The surface is the base mixed 30% toward black; the
  selected tint is the surface mixed 10% toward the accent.
- **Builder choices confirmed** (2026-11-22, the human, triage). Kept as built:
  - Settings' step-role picker lists `creator`.
  - The old `[harness]` table stays in the file; a save leaves it.
  - Effort is cleared, not reset.
  - A typed model's `none` is stored as `effort = ""`.
  - A bare base with levels starts bare only by typing its id and `none`.
  - Model and effort reads run on the screen (5 s bound, cached); background only if it bites.
  - cursor-agent and opencode efforts are checked late.
  - Haiku's curated levels for the `claude` harness: `low`, `medium`, `high`.
  - opencode's levels from `opencode api --standalone model.list`; parsers pinned on captured output.
  - The detail pane's scroll keys are in the `?` overlay.
  - Settings' footer keeps one row; `enter` stays in `?`.
  - The Path fork's column is 1.
  - Palette rules 2 and 9 keep their amended wording.
  - `let` and `u32` share one colour.
  - The Catppuccin heading and important alert stay; they clear the floor.
  - `priority:medium` stays an alias for `normal`.
  - The filter's count gives way at 40 columns.
  - All five filter choices stay.
  - The config guard stays before the write.
  - Settings preview: the flag wins.
  - `ctrl-c` quits at once from Settings.
  - `r` drops the session's picks; the file is the restart point.
  - The footer names `c crew size`.
  - The session tag sits on the agent's name row.
  - Captions cut at 40 columns.
  - The builder's unit 72 choices stand.
  - The wheel moves the cursor, not a free viewport.
  - Mouse choices stand.
  - Comment depth 3; width floor 16.
  - The round heading wraps at 40 columns.
  - Item document and Settings colour choices stand.
  - FINISHED hides silently with the cursor above it: option (a). Its colours stand. A Path with only done tasks shows the FINISHED row.
  - To unit 82: effort offers `type a level…` after a failed read; the `?` popup grows to its content; `r` in Settings asks when unsaved, as `q` does.
  - To unit 82, spec notes: the priority row (`screens.md:188`) becomes `urgent · high · normal · low`; the filter's AND rule and the `/ filter` chip go in `screens.md`; a resized list's whole rewrite goes in `screens.md` § Settings; `HUGO_SESSION` goes in `docs/hugo/`.
  - Open, no unit: strike "Not ruled" at `docs/hugo/design-record.md:265`.
- **Triage rulings** (2026-11-22, the human). The recommended option of each:
  - Config read: hard errors stay for no orchestrator and unknown harness; unknown `[agents.<name>]` tables and odd crews load with a sidebar warning. → unit 81.
  - Inline tables and dotted keys stay text. → no change. (The ruling also asks for an "edit by hand" note on the line; no unit carries it.)
  - Fixture replay: add `session` to `Round` when the review writer lands. → with the review writer.
  - Flow files: drop the model pin, agent name only; hugo's defaults pin elsewhere. → unit 81.
  - The engine's dim on line numbers stays. → no change.
  - Plain identifiers keep `document.code`. → no change.
  - TOML: add a grammar (`two-face` or a bundled `.sublime-syntax`). → unit 83.
  - Blocked state: `AgentState::Blocked` in core and `semantic.warn` in hugo, now. → unit 81.
  - Round 1's findings: add via `mock-data/generate.py`, accepting snapshot churn. → unit 83.
  - The queue offers only claimable tasks; one claimable waiting task in the mock. → unit 81.
  - Settings table headers and comments are inert. → unit 82.

---

## THE FOLLOW-UPS

- 2026-11-29 · unknown fields nested inside a task (criteria, steps, …) are
  still dropped on save; only top-level fields and journal/runtime rows keep
  theirs (TH5b). A newer schema bumps `schema_version`, which is refused.
- 2026-11-29 · the subagents' Write tool refuses report files in the round
  folder ("subagents return findings as text"); some fall back to a Bash
  heredoc, some do not. Fix in the claude-crew skill or its agent definitions.
- 2026-11-23 · the fixtures hold no code-review task before its first
  external round (unit 92's follow-up, placed in T10). T10 covers that state
  in talita's own tests; the mock still holds no such task, because it
  changes the fixture count and raul's and hugo's pins. Add it when one of
  them must read the state.

Grooming on 2026-11-23 placed every earlier follow-up: the buildable ones
are in units 96–99 of `docs/plan.md`, the talita-bound ones in the units of
`docs/talita/roadmap.md` they belong to, the live checks in `docs/plan.md`
§ Live checks, and the rest are archived in `DONE.md` § Follow-ups closed by
grooming. A new follow-up goes here, dated, until it is placed.

---

## WHAT WAITS ON THE FLOW

- **The orchestrator's job** is built (O2): hugo starts the orchestrator with
  its talita session, the shipped skills run the loop of
  `docs/hugo/orchestrator.md`, and talita writes the journal and
  `runtime.json`. It drove a task live on 2026-11-24 (L5).

**Waits on a live run:** L1–L5 in `docs/plan.md` § Live checks.

**Where the flow's files live** is settled, decided 2026-11-21 and recorded in
`docs/decisions/0011-flow-files.md`: the project's role configs move to
`coding-crew/flow/` when the project is managed, `.orchestration.json` stays at
the repository root because the global skill reads it there, the findings live
inside the task rather than in `/tmp`, and the task folder replaces this file as
the orchestrator's memory. The move waits for the writers. The role configs
name no model since unit 81; the model defaults live in `crates/core/src/config.rs`
(pinned by core's own test) and in the constants of `mock-data/generate.py`,
which no test pins.

**Deferred by the human:** the light themes — our `light` preset and the light
variants of the families (Catppuccin Latte, Dracula Alucard, Nord Light).
**Out of scope:** talita's own verbs, until it is asked for explicitly.

---

## LESSONS THAT STILL BIND

- **A builder must never ask interactively** (2026-11-22). A Haiku builder
  opened a question dialog nobody watched, and the loop kept dispatching
  rounds past it. herdr-crew's builder rules now say: decide
  within the docs, or leave it and put the question in the report; and the
  loop stops when a builder is blocked.
- **A builder cannot `git checkout`** under auto mode — the classifier treats
  it as destructive. A revert the reviewer asks for is the orchestrator's to
  run, after checking the diff holds only that round's work.

- **Stage by name.** Never `git add -A`, never `git add .` — a blanket stage
  sweeps another agent's in-flight work into the commit. It happened twice.
- Close tabs by tab id, only your slug's; wait on files via `await.sh`, never a hand-timed close.
- Round files live in the session's round folder (scratchpad) and do not survive the machine.
- `await.sh` reports a blocked agent (exit 2) and prints its pane.
- Watch the disk: prune sweep output between units.
- The builder is Claude Haiku (effort high), the reviewer Claude Opus (effort medium), via herdr-crew.
