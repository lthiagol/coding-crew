# hugo — screens

hugo is the TUI for the flow (**H**uman-guided **U**nified **G**overnance &
**O**rchestration). It reads the runtime and shows it. It starts the
orchestrator, which runs the loop, and it writes nothing but its own
configuration.

The interface was chosen in [design-record.md](design-record.md): one sidebar
for the configuration and one main pane for what is running, with no tabs. The
reading is **the crew leads**. The main pane has one other mode, the audit:
`h` draws the journal's runs in place of the flow's blocks, within the same
sidebar and pane ([the audit mode](#the-audit-mode)).

## The window

The screen below is the mock's 100-by-40 render: the pinned screen in
`crates/hugo/tests/snapshots/screen-100.txt`.

```text
 󰚩 hugo (0000000) · mock-data                                                             󰑮 running
╭─ 󰒓 configuration ────────────╮╭─ 󰑮 flow ─────────────────────────────────────────────────────────╮
│ AGENTS ──────────────────────││╭─ 󰚩 crew ───────────────────────────────────────────────────────╮│
│ 󰚩 orchestrator               │││the session's crew, and what each agent holds                   ││
│   harness claude             │││role           model            task  held state                ││
│   model   claude-opus-5-5    │││󰚩 orchestrator claude-opus-5-5  —     —    driving              ││
│   effort  medium             │││󰖷 builder      claude-haiku-5-5 TSK14 󰥔 8d idle                 ││
│ 󰖷 builder                    │││󰈈 reviewer     claude-opus-5-5  TSK14 󰥔 7d ⠋ reviewing          ││
│▌  harness claude             │││one per role · the reviewer reviews                             ││
│   model   claude-haiku-5-5   ││╰────────────────────────────────────────────────────────────────╯│
│   effort  high               ││╭─ 󰚇 queue ──────────────────────────────────────────────────────╮│
│ 󰈈 reviewer                   │││the run's tasks, in order                                       ││
│   harness claude             │││2 of 6 done · 1 running                                         ││
│   model   claude-opus-5-5    │││   TSK22  The terminal column table is generated from its…  done││
│   effort  medium             │││   TSK25  The settings announcement names its hidden grou…  done││
│ MUX ─────────────────────────│││   TSK14  The Needs you row cu…  running · review · round 2 of 5││
│   mux     auto               │││ [ ] TSK29  The fixtures keep their gates  queued               ││
│ ROUNDS ──────────────────────│││   TSK07  The review nests under its rou…  queued  not claimable││
│ 5 build-and-fix rounds       │││   TSK31  The review state says a task awaits…  waiting · review││
│ ORDER ───────────────────────││╰────────────────────────────────────────────────────────────────╯│
│ 1 groom · planner            ││╭─ 󰈈 round ──────────────────────────────────────────────────────╮│
│   groomed → approved         │││where the task in flight is in its build/review loop            ││
│ 2 build · builder            │││build → self-review → ⠋ 󰈈 review → remediate → re-review → done ││
│   approved → executing       │││TSK14 · external  round 1 󰄬 build · 󰄬 review 3 findings         ││
│ 3 self-review · builder      │││› round 2 󰄬 build · ⠋ review                                    ││
│   executing → code-review    ││╰────────────────────────────────────────────────────────────────╯│
│ 4 review · reviewer          ││╭─ 󰥔 budget ─────────────────────────────────────────────────────╮│
│   code-review → done         │││build/review rounds used of the limit                           ││
│   code-review → remediating  │││rounds ████░░░░░░ 2 of 5                                        ││
│   code-review → needs-human  ││╰────────────────────────────────────────────────────────────────╯│
│ 5 remediate · builder        ││╭─ 󰅚 findings ───────────────────────────────────────────────────╮│
│   remediating → code-review  │││the task in flight's open findings, by severity                 ││
│ 6 re-review · reviewer       │││1 open finding · 1 high · 0 medium · 0 low                      ││
│   code-review → done         ││╰────────────────────────────────────────────────────────────────╯│
│                              ││                                                                  │
│                              ││                                                                  │
│                              ││󰑮 running since 2026-11-05T14:30Z                                 │
╰──────────────────────────────╯╰──────────────────────────────────────────────────────────────────╯
────────────────────────────────────────────────────────────────────────────────────────────────────
            enter choose · r reload · c crew size · h audit · tab queue · ? help · q quit
```

| part | behaviour |
|---|---|
| title line | the tool's icon and name, `hugo`, the commit the build came from in parentheses — its seven characters, or `unknown` when the build had no checkout to name; `--version` prints the whole stamp, `+dirty` when the tree had changes — then a dim `·` and the project's folder when one is found, and on the right edge the pill saying whether the automation runs. A terminal too narrow for a part drops the part whole: the commit goes first, then the pill, then the folder is cut from the front, and the name is the last to go — a part that has gone stays gone as the window narrows, and a window too narrow for the name shows no title rather than a cut of the name |
| sidebar | the configuration, on the left: each agent with its harness, model and effort, the mux the orchestrator is started through, the review-round limit and the order, in that order. The agents group has a cursor on each agent's harness, model and effort, and the mux group on its kind: `↑ k` and `↓ j` move it, and `enter` on one of those rows opens its choice. An agent is named by its role, its table's name: a name or role is read-only, and nothing in the sidebar edits it. The sidebar shows the session's crew, and marks what the session changed from the file — see [the configuration](#the-configuration). `r` reads the file again and starts the session over from it |
| main pane | what is running: the crew, the queue, the round, the budget and the findings, with the stamp at its foot |
| footer | the keys that work, centred under a thin rule — never a key that does nothing. The window's keys are `enter choose` (on a row that opens a choice), `r reload`, `c crew size`, `h audit` ([the audit mode](#the-audit-mode)), `tab queue` (when a claimable task waits) and `s start` (when it can act: [starting the orchestrator](#starting-the-orchestrator)) or `s retry` (after a failed catalogue read, when `s` reads it again), then `? help · q quit`; `ctrl-c quit` works too, unnamed. While the queue has the keys its keys are `space mark`, `a mark all`, `+ - order` (before a run, with two or more queued tasks), `s start` or `s retry` (when it can act or retries) and `tab configuration`, then `? help · q quit`. [Picking the queue](#picking-the-queue) says what they do. While a choice is open its keys are `esc close`, `enter pick` (when the cursor's row can be picked), then `? help · q quit`; while the id input is open its keys are `esc back`, `enter pick` and `ctrl-c quit`, and every other key types; while the crew-size selector is open its keys are `esc close`, `enter pick`, then `? help · q quit`. While the audit has the pane its keys are `enter` on a run's row, `o` on an agent's row and `h flow`, then `? help · q quit` ([the audit mode](#the-audit-mode)). The movement keys are in the help, not the footer. A narrow footer drops whole keys and ends in `+N keys`, as raul's does |
| choice | the choice of the row under the cursor, titled with what it picks (`builder model`, `mux`): a small list with a cursor of its own. A harness lists the table's three; a model lists the harness's models, with `type an id…` last; an effort lists the levels of the agent's model; the mux lists the three kinds a configuration may name. `enter` picks it for the session, `esc` closes without picking |
| crew-size selector | `c` opens the three crew sizes, over the window. See [the crew size](#the-configuration) |
| help | `?` opens the keys, in the sidebar, over the choice and over the selector; any key closes it and gives the choice back |
| tab bar | none: the flow has one screen, not a set of tabs |

The two empty states are painted on `text.dim`, as raul's empty states are.
The main pane says `nothing is running` when no run is live and talita lists
no task to queue ([the runtime record](#the-runtime-record)); the sidebar says `no configuration yet` when there is no home to hold
one.

The footer takes a second row only while the window has nine rows or more: a
shorter window keeps one, so the pane keeps its own lines, and the keys give
way as a narrow footer's do.

## The main pane

The blocks are read in this order; the crew leads.

| order | block | shows |
|---|---|---|
| 1 | `crew` | a table under a header, one row per role and one per other agent of the record: its icon and role, the model it runs, the task it holds (or `—`), the hold, and its state; then the composition, in words while the run runs. Drawn alone, a row says `holds …` in words instead |
| 2 | `queue` | **the automation's queue**: the run's tasks, in order, an id, a title and a status each — never a note or an intent. A batch is one row ([batches in the queue](#batches-in-the-queue)). A tally line counts the run: `2 of 5 done · 1 running`. The stack stays until a new run starts |
| 3 | `round` | **the flow**, then a timeline of the task in flight: each round's build and review, and the findings each review raised; `no review in flight` when there is none |
| 4 | `budget` | the rounds the task in flight has used, of its limit, as a bar and the numbers. With no task in flight the record holds no limit: the budget reads the configured review-round limit, `0 of 5`, never `0 of 0` |
| 5 | `findings` | the task in flight's open findings, as a count, and by severity when the record holds them |
| 6 | stamp | at the foot: whether the automation runs, **and why** when it does not |

**The crew lists every role, and its size is a composition, not a number.**
The pane lists the three roles, always, in the crew's order: the orchestrator,
the builder and the reviewer. A role the crew size leaves out is `not used`; a
role the crew has with no agent now is `absent`; otherwise the row shows the
agent's live state and the task it holds. The orchestrator reads `driving`
while the run is on, but only where it has no live state of its own: no agent
in the record, or an idle one. A working orchestrator keeps its own state —
`executing`, `reviewing` or `blocked` — and the spinner with it.

The three roles lead, one row each. Every other agent the record holds gets a
row of its own after them: a second agent in a role, and an agent in a role the
crew leaves out. So every task the queue shows running has a crew row that
names it, whatever the session's crew is.

Who reviews comes from the session's crew size, not from the agents present:
all three roles, and it is one per role and the reviewer reviews; the
orchestrator and the builder, and the orchestrator reviews; the orchestrator
alone, and the orchestrator builds and reviews. The pane says who reviews in
words, one form to a size:

- all three roles: `one per role · the reviewer reviews`
- the orchestrator and the builder: `the orchestrator reviews`
- the orchestrator alone: `the orchestrator builds and reviews`
- a record with neither an orchestrator nor a reviewer: `the human reviews`

It never prints a bare count of agents. A crew with more than one agent in a
role has no such rule: the pane says `more than one agent per role` rather than
claiming a rule the crew does not follow. The roles are the configuration's: a
role between tasks is still part of the crew, so a three-role run reads one per
role while only the builder works. The record's agents compose with them, in
the roles the crew has: a role the record holds more agents in than the crew
has agents for has more than one agent in it. A role the crew leaves out is not
in the crew, and the agent the record holds in it does not make it one: it is
drawn, but it does not compose, so the crew keeps the size it has. A record
read with no configuration to name a crew reads its own roles.

**A run that is over claims no crew size.** After `run stop` the composition
line is not drawn: the crew it left is not a size the run has now. The rows stay,
each as the record holds it: a role with no agent now reads `absent`, and the
stamp says `not running: <why>`.

**A blocked agent is named on the warning slot.** Its state is `blocked` on
`semantic.warn`, under the theme's blocked icon. It holds its task and is not
working, so it carries no spinner.

**A held task is the crew's and the queue's.** Its agent's row names it, and
its queue row reads `running`, whatever its status says.

**Every block opens with a caption.** Each block's first line is a dim line
that says what the block counts, and it is the block's own words, not a
count:

| block | caption |
|---|---|
| `crew` | the session's crew, and what each agent holds |
| `queue` | the run's tasks, in order |
| `round` | where the task in flight is in its build/review loop |
| `budget` | build/review rounds used of the limit |
| `findings` | the task in flight's open findings, by severity |

**The round opens with the flow.** The strip is the order's build/review loop
on one line — `build → self-review → review → remediate → re-review → done` —
and the step in flight is marked with the icon of the role that holds it and
the spinner: `⠋ 󰈈 review`. The rest of the flow is dim.

The step in flight is the one the task in flight's status names: `executing`
is the build, `code-review` the review, `remediating` the fix. Which of the
order's steps that is, the order's gates say: the step that reaches
`executing` is the build, the one whose gates leave `code-review` is the
review, and the one that leaves `remediating` is the fix. An order that names
its steps otherwise is marked by its gates too; an order whose gates say
nothing of the sort falls back to the step's own name. A status that names no
step — a task waiting for a human — and no task in flight at all leave the
flow as it is, with nothing marked.

The step in flight is one of the steps the strip draws: the gates are read
from the loop's first step on, where the strip starts, so a step before the
loop is never the one marked. It is marked by its place in the order, so an
order that names two of its steps the same marks one of them, and one step is
in flight at a time.

The step names are the order's own — the ones the sidebar lists — taken from
the configuration the session runs; a session with no configuration reads the
project's own order. The steps before the build are the grooming, and the
strip does not draw them. The strip shows **no round count**: the queue's row
keeps it, and the same fact is painted once.

At narrow widths the names are cut, never wrapped: every step keeps its place
on the line, and the cut is marked with `…`. A pane too narrow to leave a
column for every name draws no strip at all — the round section opens with
the timeline. The wide strip:

```text
build → self-review → ⠋ 󰈈 review → remediate → re-review → done
```

and the same strip at the main pane's 38 columns, where the names share the
columns that are left:

```text
bu… → se… → ⠋ 󰈈 rev… → re… → re… → do…
```

The flow is drawn as a diagram in [flow.md](flow.md).

**The round is a timeline.** It names the task in flight and its stage, then
each round in order: its build and its review, and the findings each review
raised. The build is under way, the spinner (`⠋ build`), until the task
reaches `code-review` — the builder executing, a fix remediating, or the
task still to be built — and done, `✓ build`, from `code-review` on: in
`code-review`, in `needs-human` and in `done`. A task the queue holds no row
for keeps the built glyph, `✓ build`: there is no row to read the build from.
The review is `✓ review` with the findings it raised when it is finished, the
spinner (`⠋ review`) while it is under way once the build is done, and
waiting as `○ review` before that. The icons are the theme's table. The
timeline is one line while it fits, and one round to a line once it does not,
a round after the first led by `›`:

```text
TSK14 · external
round 1 ✓ build · ✓ review 3 findings
› round 2 ⠋ build · ○ review
```

Once the task is in `code-review`, the same round reads
`✓ build · ⠋ review`, or `✓ build · ○ review` while the reviewer waits; a
task in `needs-human` or in `done` reads `✓ build · ○ review`.

**The same fact is painted once.** A count appears once: the queue's tally is
the run's tasks, and the round's task is named as the review, not counted
again.

The queue's row is an id, the task's title and a status, one of five words. The
title is talita's, from `task list`, and is the queue's label, not task content:
notes, intent and criteria stay raul's. It follows the id, cut with `…` to the
columns the row leaves. The title gives way first: it is the first thing a
narrow row cuts. A running task row takes a short form before anything is cut:
the stage and the round, `review · 2/5` in place of `running · review · round 2
of 5`, and its stage alone when it has no round in flight. When the id and the
word do not fit even then, the word is cut with `…` and the title is left out;
the id is kept. A task talita names no title for, or a row too narrow for
one, shows no title.

| status | row reads |
|---|---|
| queued | `queued`: approved and waiting |
| running | `running · build`, or `running · review` in code review; with the task in flight, ` · round 2 of 5` after it. A row too narrow for that reads the short form, `review · 2/5`. A held task is running whatever its status |
| waiting | `waiting · review`: in code review with no agent holding it. It is not counted as running, and is picked as any claimable task |
| done | `done` |
| stuck | `stuck · cancelled` when cancelled, else `stuck · needs-human`, or `stuck · blocked` (`deferred`) when an overlay holds it |

A queued task that waits on earlier queued tasks reads `waits on TSK20` in
place of `queued`, and is picked as any claimable task. A queued task the
record does not call claimable is drawn dim, with `not
claimable` after its status, and it takes no mark and no cursor. The tally under
the caption counts the run: `1 of 4 done · 1 running · 1 stuck`, the done tasks
first and the running and stuck ones after when there are any. The budget's count names its set:
`rounds ████░░░░░░ 2 of 5`, the rounds the task in flight has used of its own
limit. The findings' count names the task in flight's set: `1 open finding`, or
`17 open findings` for more. When the record holds the breakdown, it follows
on the same count: `· 1 high · 0 medium · 0 low`, each count in its
severity's slot — `high` on `semantic.error`, `medium` on `semantic.warn`,
`low` on `semantic.info`. A narrow pane wraps the breakdown under the count
rather than cutting it.

The stamp is a line: `󰑮 running since 2026-11-09T08:30Z` on `semantic.ok` when
the automation runs, `󰏤 not running: <why>` on `semantic.warn` when it does
not. A stop with no reason still says a word: `not running: no reason given`.

**The crew is a table.** A dim header names its columns — `role model task
held state` — and the columns are as wide as their widest cell, so the rows
line up under it while the table fits the pane. A working agent carries the
spinner's frame before its state; an idle one is dim, the row and its state
alike, and so are a row that is `absent` and one that is `not used`. The
orchestrator's `driving` is the agent slot's, like a working agent's state; it
stands in only for an orchestrator with no live state of its own, so a working
one carries the spinner's frame before its own state. The spinner turns on the
loop's tick: every 120 milliseconds while an
agent works, once a second otherwise. A render shows the first frame, so a
pinned screen does not move. Where the table does not fit, the header goes and
each row is drawn alone, with its task and hold in words: `holds TSK10 · held
10d`, or `holds nothing`. The rows take one form, the widest every row fits:
one line each, else two, else three; the cells are one space apart, and every
line under the agent is indented two columns. No fact is dropped with the
width. The model is the model's own name; the provider belongs to the
configuration the sidebar shows. An `absent` role shows the model its
configuration gives it, and `—` for the task and the hold; a `not used` role
shows `—` for all three.

The hold is a length, not a clock reading: `󰥔 10d`, from the record's `since`
and the frame's one instant. It is written in whole days, hours or minutes; a
hold that is under a minute says `󰥔 under a minute` rather than `0m`. A row
with no hold shows `—`. The pane reads the clock once per frame, in `main.rs`,
and every module below it takes the instant it is given.

A block that does not fit the pane is left out whole, and one line says
`not shown:` with each block's name **and what it held**: `crew (5 hidden)`,
the way the row tabs name the rows they hide. The boxes go before the words;
the stamp is the last fact to give way.

## The configuration

The sidebar is the configuration: what the human governs. It shows four
groups, in this order:

| order | group | shows |
|---|---|---|
| 1 | `AGENTS` | one entry per agent: its role's icon and role, then the harness it runs in, the model it runs and its effort, on the rows under it |
| 2 | `MUX` | the multiplexer `s` starts the orchestrator through: one row, `mux` and the kind in force |
| 3 | `ROUNDS` | the build-and-fix cycles a task gets, and the set the count counts |
| 4 | `ORDER` | the numbered steps, each with the gates it passes |

The configuration is **provisional**: the flow has not written one yet, and the
format may change when it does. Its shape is
[tasks/task-model.md § 11.3](../tasks/task-model.md#113-the-configuration-provisional).
A file that reads but holds what the flow does not run — a table of a name that
is no role, or a crew the flow does not run — is used as it is, and the sidebar
names each warning on its own line above the groups, on the warning slot. An
agent whose model's levels the catalogue could not answer gets one
`<role>: model levels unknown` line there too.

The configuration file is `~/.config/coding-crew/config.toml`, and its format
is **TOML**: it is the one file a human edits, and a comment is how a
configuration explains itself, so the defaults hugo writes carry a short note
beside each part. raul's Settings edits the same file. When the file is
absent, hugo writes the defaults — the project's own flow: the builder on
`claude-haiku-5-5` at `high`, the reviewer and the orchestrator on
`claude-opus-5-5` at `medium`, every agent in the `claude` harness; five
build-and-fix cycles; and the order [roles/roles.md](../roles/roles.md#the-order)
records. Each agent names its own harness, model and effort; the harnesses
are the table's three, `claude`, `opencode` and `pi`, and nothing else is one.
The `[mux]` table names the multiplexer `s` starts the orchestrator through:
`kind = "auto" | "herdr" | "rex"`, `auto` by default.

The old `config.json` is **not read** any more, and it is never converted: the
format is provisional and a conversion would guess. When one sits beside the
configuration, the sidebar says so — `config.json is not read` — rather than
ignoring it silently.

The sidebar acts in two small ways. `r` reloads the configuration: the file is
read again, the session starts over from it — the picks made this session are
dropped — and the sidebar shows it at once, so a hand-edited file takes effect
without a restart. A command harness's catalogue is read beside the window at
launch and again on `r`, so its models' levels are known before `s` is asked: a
model its listing says takes no level is no false effort gap. Until the read
answers — it is bounded, as the choice's is — `s` refuses with `reading the
crew's catalogs: try s again`; a read that fails is named in the refusal that
follows, `builder's harness catalog cannot be read:` and the tool's reason —
a JSON error's code and message (after any prefix) when the text is one, otherwise
its first line, cut to a few hundred characters — rather than leaving the
levels silently unknown. That refusal also says `reading the crew's catalogs
again: try s again`: `s` reads the failed catalogues again, so the retry is
where the keys already are, with no `r`, which would drop the picks and marks
of this session. Reloading is not
starting the tool: the runtime record is already read on every redraw, so the
reload touches the configuration only. A file that does not parse after a
reload is handled as it is at startup — the file and the error are named, the
file is left alone, and the defaults are shown beside it — and a reload with no
configuration file writes the defaults.

Every agent is configured from hugo. The cursor moves over each agent's
harness, model and effort, and `enter` opens that row's choice: the builder's
and the reviewer's rows open theirs as the orchestrator's does. A pick applies
at once, **for the session**: it is drawn and used on the spot, and nothing is
written to the file. `esc` closes a choice without picking anything. The title
of a choice is the agent and the field, as `builder model`.

**The file's values are the session's defaults.** The session starts from the
file as it is at launch, and a pick is a difference from it. raul's Settings
edits the file's values, and a hand edit does too; a session that has picked a
value keeps its pick until the session ends or `r` starts it over.

**The session tag.** The sidebar draws the session's crew, and marks what
differs from the file: an agent with a value that differs carries a dim
`session` after its name, and the key of each field that differs is strong.
An agent the file does not have is tagged the same way. The `AGENTS` group
carries `session` too when the session's crew has other roles than the file's.

**The crew size.** `c` opens the crew-size selector: three lines, one per size,
each drawn as the roles it has and the roles it leaves out, then its hint.

```text
 󰚩○○ single agent
 󰚩󰖷○ orchestrator also reviews
 󰚩󰖷󰈈 one agent per role
```

The roles are the icons of the sidebar: the orchestrator, the builder and the
reviewer; an empty circle stands for a role the size leaves out. The unicode
set draws the same roles with its own glyphs, as the sidebar does. The cursor
starts on the size in force, `↑ k` and `↓ j` move it, `enter` picks it for the
session and `esc` closes it. A crew no size names (an orchestrator and a
reviewer, say) has no size in force: no size is painted, and `enter` does
nothing until `↑` or `↓` moves the cursor (a `↑` on the first size is no move). The orchestrator is always
there, so the sizes are one, two and three roles, not a count.

A size takes the roles it has and leaves the rest off the session's crew. A
role that is left off keeps its values, so a role the crew takes back comes
with them; a role the session never had comes with the file's values, else the
defaults'. The crew's composition is still the one the main pane states: one
per role · the reviewer reviews, the orchestrator reviews, or the orchestrator
builds and reviews.

**The harness choice.** The list is the table's three harnesses. A harness the
machine does not have is listed dim as `not installed` and cannot be picked.
Picking another harness reads that harness's catalogue first, bounded as below,
and then switches the agent. The model stays only when the new harness lists
it; otherwise it is cleared, and the row says `pick a model` on the warning
slot. The effort stays when the model takes it; otherwise it is cleared, since
an effort is a level of a model. Nothing is carried over silently. A catalogue
that cannot be read refuses the switch, and the choice names why.

**The model choice.** The list is the harness's own list: `claude` lists its models
from the table, `opencode` reads its server's `model.list`, and `pi` reads the
table `pi --list-models` prints. It is derived
when the harness is first read,
never written out by hand. A pick that takes a model the new level list lacks
clears the effort: a model change keeps only the levels the new model takes. The last entry, `type an id…`, opens an inline
input. A typed id is checked by its shape — one word or `provider/model`, no
whitespace, no `#variant` — and not against the list; one that is not shaped
so says `not a model id` on the input's line. While the input is open
every key is text but `ctrl-c`, and `esc` returns to the list. The read is
bounded: the choice opens at once and says `reading the model catalog` while
the tool runs, and the window keeps drawing and taking its keys meanwhile. A
tool that takes longer than 5 seconds is given up, and one that is missing or
fails names its error in the choice — `the model catalog cannot be read` and
the reason — so no key waits on a harness tool. The reason leads the line and
the tool follows it, cut to its name, so a long path cannot push the reason out
of the popup. The choice still lists `type an id…` under the reason, so a model
can be typed in by hand.

**The effort choice.** The list is the levels of the agent's model, lowest
first, with the level in force under the cursor. The levels come from the model,
not the harness: `claude`'s Opus, Sonnet and Fable take five, Haiku three;
`opencode`'s are its variants; `pi`'s are its thinking levels — `off`,
`minimal`, `low`, `medium`, `high`, `xhigh` and `max` — and a model its row
says does not think takes `off` alone.
An agent with no effort says `pick an effort` on the warning slot, and `s`
refuses until one is picked — unless the model's listing says it takes no
level, which is read beside the window at launch and on `r` (and `s` refuses
while that read is in flight), so a no-level model is no gap. An effort its
model does not take shows in the
warning colour, and `s` refuses it too. A model that takes no level shows `—`
and needs none. With no model the choice says `pick a model first`. A model the catalogue
does not list has no levels of its own, so its list is the harness's levels, then
`none` (start with no effort flag, stored as an empty `effort`), then `type a
level…`, an inline input that takes one word, unchecked; any of them completes the
effort.

**The mux choice.** The mux row is the last row the cursor moves over, after
every agent's effort. `enter` opens its choice, titled `mux`: the three kinds a
configuration may name — `auto`, `herdr` and `rex` — with the kind in force
under the cursor. `auto` takes the one mux that hosts hugo; `herdr` and `rex`
name one. A pick applies at once, **for the session**, as an agent's pick does:
nothing is written to the file, and a reload with `r` takes the file's kind
back. The group's title carries `session` and the row's key is strong while
the kind in force is not the file's.

Nothing else on the sidebar is changed from the screen. `s` starts the
orchestrator over the session's crew, through the mux the session's kind
chooses; the loop it runs is the orchestrator's.

**Nothing is dropped without a word.** A row too wide for the pane is cut with
the theme's marker — the provider and the model's own name are on rows of their
own, so the model is whole at the sidebar's 32 columns. A group that does not
fit the height is left out whole, and one line under the groups says
`not shown:` with each group's name and how much it held: `ORDER (14 hidden)`.

A configuration file that is there but cannot be read is not the empty state:
the sidebar says `configuration is unreadable`, names the error first and the
file after it — so a long home folder cannot push the reason out of the pane —
and paints the error on the failure slot. Under them it shows the defaults,
named by `using the defaults:`, so the human sees both what is wrong and what
the tool would use. hugo only writes the defaults over an absent file, never
over one a human has edited.

## Picking the queue

With no live run the queue is talita's approved, claimable tasks, after the stack a
stopped record keeps
([the runtime record](#the-runtime-record)); it is picked the same way.
The claimable tasks are pickable. `tab` moves the keys from the configuration to
the queue, and back: it moves only when the queue has a claimable task. A queued
task that is not claimable is drawn and not picked: the cursor passes over it,
`space` and `a` do not mark it, and a click on it does nothing. While the queue
has the keys:

| key | does |
|---|---|
| `↑ k` and `↓ j` | move the queue's cursor over the claimable tasks, and no further |
| `space` | marks the task under the cursor, or unmarks it |
| `a` | marks every claimable task, or unmarks them all when they are all marked |
| `+` and `-` | move the task under the cursor one place up or down the run order, the cursor with it — before a run only |
| `s` | starts the orchestrator over the marked tasks, or over the whole queue when none is marked — see [starting the orchestrator](#starting-the-orchestrator) |
| `tab` | gives the keys back to the configuration |

The cursor's row carries the cursor bar and a marked task carries `[x]`; the
sidebar's cursor is not drawn while the queue has the keys. The configuration's
keys do nothing while the queue has them. The marks are the session's: a
reload with `r` drops them, and nothing is written to the record or the file.

The run order starts as the rows are drawn; a move swaps two rows. `+` on the first row and
`-` on the last do nothing; a task never moves above one it waits on — the note
reads `TSK21 waits on TSK20: it runs after`. During a live run the keys do
nothing. The order holds until the run starts, marked and unmarked tasks alike,
and is written nowhere: not the configuration, not talita. A reload with `r`
drops it, back to talita's order, and so does a successful start: a live run
draws its stack. A task that joins later goes first when in flight,
last otherwise, and each waiting task still runs after the tasks it waits on.

`s` hands a waiting task over after the tasks it waits on. A waiting task
marked without one of them starts nothing: the note reads
`TSK21 waits on TSK20: mark it too`. In-flight work is handed over whatever its
dependencies say.

## Batches in the queue

A batch ([ADR 0024](../decisions/0024-batches.md), TM § 10a) is **one queue
row**: its id, its title and its derived status with a count, `BAT01  The
Batches tab  ready · 0 of 3 done`. The seam holds: the title is talita's
label, as a task's is, and no member's content is drawn — no member's title,
note or intent; while it runs the row names the member in flight by its id
alone.

hugo runs `talita --project <root> batch list` beside `task list` on every
refresh, before and during a run, on the same bounded call and the same
two-second cap; it gives the batches' titles and statuses. The open
batches (`draft`, `ready`, `running`, `stuck`) are rows, ahead of the loose tasks, in id
order; a task that is a member of one is drawn only inside its batch's row,
never as its own. While a run is open, a batch whose members are in the run's
queue reads `running`, even between members when talita's derived status still
says `ready` (ADR 0024 keeps the runtime record out of talita's rule; hugo
reads `stamp.runs` and the batch in the queue itself). A stopped or stale run
keeps the batch line `queued · n of m done`; a batch's own row reads talita's
derived status. A `ready` batch is picked as a claimable task is; so is a `running` one
while no live run exists (a stopped run left a member in flight), its status
still reading `running`: `s` starts the run over its members not done, so the
member left in flight resumes, and talita's claim gates refuse a member
another session holds live. A `draft` or `stuck` batch is drawn dim, with its
status, and takes no mark and no cursor. A batch list talita refuses or cannot give leaves the batches out and
says so on the note: `talita batch list:` and the error's reason: a JSON error's code and message (after any prefix) when the text is one,
otherwise its first line, cut to a few hundred characters. The tasks are still queued.

A run's batch row takes its count from talita's list, done batches included,
so `done · 10 of 10 done` reads talita's count even when the record queues
only some of the batch's members (a batch run over two runs). The queue's
own members count only when talita does not list the batch.

| key | on a batch row |
|---|---|
| `space` | marks the batch whole: its members are queued in its order |
| `a` | marks it with every claimable row |
| `+` and `-` | move the batch whole, one row up or down; a member never leaves its batch, nor its batch's order |
| `s` | the prompt names the batch, so the orchestrator opens the run with `talita run start --batch BAT01`, a marked batch's flag in its row's place among the `--task` flags |

During a run the record's rows that carry the same `batch` id are drawn as
that batch's one row, in the place of its first member:

| state | row reads |
|---|---|
| a member in flight | `running · TSK41 · review · 1 of 3 done`: the member's id, its stage as a task row's, then the batch's count |
| none in flight, some waiting | when talita derives ready: `running · 1 of 3 done` while the run is open, so the batch runs between members too; `queued · 1 of 3 done` once the run is stopped or stale. A draft or stuck batch keeps `queued · n of m done` |
| every member done | `done · 3 of 3 done` |
| a member stuck | `stuck · TSK41 · needs-human`, as a task row's stuck word. The run stopped on it; the rest of the batch stays queued |
| a member waiting for a reviewer | `waiting · TSK41 · review · 1 of 3 done`, as a task row's waiting word, then the batch's count. A stuck member still reads first |

The tally counts tasks, a batch's members among them: `1 of 4 done` with a
batch of three and one loose task. The title gives way first, then the
member's stage. When the id and the word do not fit either, the word is cut with
`…` and the title and the stage are left out; the id is kept.

Before a run, at the queue's 64 columns (the 100-column window):

```text
the run's tasks, in order
0 of 6 done
▌[x] BAT01  The Batches tab           ready · 0 of 3 done
    BAT02  The batch queue row        draft · 0 of 2 done
 [ ] TSK29  The fixtures keep their gates  queued
```

During the run:

```text
the run's tasks, in order
2 of 5 done · 1 running
   TSK22  The terminal column table is generated from its…  done
   BAT01  The Batches t…  running · TSK41 · review · 1 of 3 done
 [ ] TSK29  The fixtures keep their gates  queued
```

At the queue's 36 columns (the 40-column window) the title gives way, then the
word is cut:

```text
   BAT01  running · TSK41 · 1 of 3 …
 [ ] TSK29  The fixtures ke…  queued
```

## The audit mode

`h` draws the audit in the main pane, in place of the flow's blocks: **past
runs from the journal**, each expanding to its agents, and one key that opens
an agent's session again. It is a mode of the pane, not a tab: the sidebar
stays, the pane keeps its box, and `h` (or `esc`) gives the flow back. The
design is [audit.md](audit.md).

```text
╭─ 󰥔 audit ────────────────────────────────────────────────────────╮
│past runs, newest first                                           │
│▌▾ run enk2ab · 3 agents · 2026-12-12                             │
│   orchestrator  TSK15  claude                                    │
│   claude-opus-5-5 · 2f0c1111-2222-4333-8444-555566667777         │
│   builder  TSK15  opencode                                       │
│   opencode-go/deepseek-v4.1-flash · ses_alpha                    │
│   reviewer  TSK15  pi                                            │
│   minimax/MiniMax-M3 · pi-probe-1                                │
│ ▸ run m92c1e · 1 agent · 2026-12-11                              │
│                                                                  │
│↓ 1 more                                                          │
╰──────────────────────────────────────────────────────────────────╯
```

The pane opens with the caption `past runs, newest first`, then one row per
run, the newest first: `run <tag> · <n> agents · <day>`. A run is one run tag
of the orchestrator's naming rule; the newest run opens the first time the list
answers. An opened run's agents follow it, in the crew's role order: two lines
each, its role, task and harness, then its model and the harness's own session
id. The rows are read through `talita journal show`, and a session is opened
only after `talita task show` names it; a journal talita refuses says
`talita cannot list the runs` and the reason, and a journal with no run says
`no run is recorded`.

| key | on | does |
|---|---|---|
| `↑ k` and `↓ j` | any row | move the cursor over the runs and the opened agents |
| `enter` | a run's row | open or close the run; an agent's row is its run's |
| `o` | an agent's row | open the session's tab and start its harness on the harness table's resume command |
| `h` and `esc` | | give the flow back |
| `?` | | the help |
| `q` | | quit |

The cursor's row leads the pane and the rows after it follow; a list longer
than the pane closes with a dim `↓ <n> more`, and one the cursor has moved past
opens with `↑ <n> more`. A line too wide for the pane is cut with `…`. The
mouse moves the cursor over the list as the wheel does, and a second click on
a run's row opens or closes it, as `enter` does.

`o` builds the command from the **harness table**: `claude --resume <id>`,
`opencode -s <id>`, `pi --session <id>`. The tab is opened through the mux in
force (`hugo mux tab open --label resume-<actor> --cwd <project>`) and starts
the harness on that command; hugo prompts nothing, and the human takes the tab.
The call runs beside the window: the note says `opening the session…`, then
`session opened in tab <id>`, or `the session did not open: <reason>`. Outside
both muxes it says `start needs herdr or rex`, and a row that is no resumable
session says `pick an agent to resume`. The footer names `enter` on a run's row
and `o` on an agent's row, never a key that cannot act.

## The runtime record

hugo reads the nearest project's `coding-crew/runtime.json`, discovered from
the current directory by the store's own project boundary. The record sits
beside the journal; its shape and its provisional state are in
[tasks/task-model.md § 11.2](../tasks/task-model.md#112-the-runtime-record-provisional).

The record's queue is the run's tasks in queue order, each with its status and
its `claimable` flag. The pane draws every one of them as a row, and picks those
that are claimable and held by no agent. A live run's rows are the record's: each
keeps the status the record saved. A stopped or stale record's rows take their
status and overlays from the `task list` hugo reads beside them
([Before a run](#before-a-run)): a row the list still names reads its state
there, and a row it no longer names keeps the status the record saved.
The round, the budget and the findings are the task in flight's. The record is
the flow's: hugo reads it, and writes nothing. A project
without a record shows the named empty state `nothing is running`. A record
that cannot be read is not that state: the pane says
`the runtime record cannot be read`, names the file and the error, and paints
the error on the failure slot, as raul names a file it cannot read.

### Before a run

A run is live when the record's stamp runs and `talita run show` does not call
it stale. With no live run and no record the queue is talita's: hugo runs `talita --project <root> task list` through the
bounded call and queues the **resumable in-flight tasks first**, then the
approved tasks it calls claimable, with the approved tasks that wait on them.
A task waits when it is approved, carries no blocking overlay, and each of its
unmet dependencies (its `depends_on` in the same answer, not `done`) is
queued; one with a dependency outside the queue stays out. Each block is in
urgency order (urgent,
high, normal, low), then id by number: hugo reads each queued task's priority
from the same `task list` answer (its `priority` field), with no `task show`
call. A waiting task is moved after the tasks it waits on. The resumable work is
a task `executing` with no live claim, a task in `code-review`, or one in
`remediating`, and none of them carrying a blocking overlay. hugo owns that
queue: it hands the in-flight tasks to the new run in the prompt, ahead of the
approved ones, so the skill does not queue them itself. hugo still reads no
task file. A stopped or stale record keeps its stack, its crew and its stamp, but
not its holds: a run that is over holds nothing, and a dead run's hold must not
hide a task talita offers. Every stack row the same `task list` names takes its
status and its overlays from it, so a task finished or blocked since the run
stopped reads its own state; a row the list no longer names keeps the status the
record saved. A stack row talita offers takes its row's place; a row it does not
offer is not claimable, so the next run picks exactly talita's offer. The offer's
other tasks follow the stack. The stack stays
until a new run starts. A stale one is stamped
`not running: the run's record is stale`; with no record the stamp says
`no run is open`. No record and no task to queue is `nothing is running`.
While hugo has no project it looks for one again on the tick and on `r`, so a
project created after hugo opened is found. A talita that is not on PATH or
fails is named: `talita cannot list the tasks to queue`, then `talita task
list:` and the error, and nothing is queued, so `tab` and `s` stay off. talita
is asked at most every two seconds. Once a live run exists, its record is the
queue again, and its rows take their titles from the same list read, so talita
is asked at most every two seconds during a run too; beside it only `batch
list` is made, for the batches' titles and statuses.

## Starting the orchestrator

`s` starts the orchestrator. hugo opens a tab in the mux the session's kind
chooses — herdr or rex ([ADR 0027](../decisions/0027-the-multiplexer.md)) — in
the current workspace, starts the agent the orchestrator row names, on that
row's harness and model, and prompts it to run `talita --skill orchestrator`
over the queue's tasks, in order. The tab's environment carries the session's
crew, in `HUGO_CREW`, so the skill prints the crew the session runs, the
orchestrator's talita identity: `TALITA_ACTOR`, `TALITA_ROLE` and a
`TALITA_SESSION` hugo mints at each `s` (ADR 0015) — `HUGO_MUX`, the name
of the mux hugo chose — and hugo's own `PATH`, whichever mux opens the tab, so
the agents' `hugo` and `talita` resolve as they did for hugo. One mux per run:
the verbs read `HUGO_MUX`, so a setting changed mid-run does not move the run.
The loop is the orchestrator's: hugo starts it and does not run it.

`HUGO_CREW` is one line of JSON: an object with `agents` (the crew's agents,
in order), `round_limit`, `order` (the steps, in order) and `raul`, each as the
configuration holds it. Text that is not a configuration is no
crew, and the skill reads the file instead. The variable is named for what it
holds: the crew, not an actor's session (ADR 0015).

The queue `s` starts is the claimable work no agent holds, in talita's offer
order — the in-flight tasks first, then the rest by their place in the offer
(urgent first); before a run the pickable rows are drawn in that order, the
other rows in their stack places, while a live run keeps the stack's order. The
orchestrator opens the run with them (S1). `+` or `-` swaps two rows and
nothing else; the rows then draw that order and `s` hands over in it: the
prompt names the tasks in that order.
When some of it is marked, `s` hands over the marked tasks alone, in the same
order; otherwise the whole queue. A task an agent holds is that agent's, so no
second orchestrator is given it. The footer names `s start`
only when it can act: the session's kind chooses a mux that hosts hugo, the
queue has work, the configuration can be read, every agent has a harness the
machine has, model and effort, the crew's catalogues have answered, no start is
in flight, `hugo` on PATH is this hugo, and `talita` is on PATH. Where a
catalogue read failed and `s` would read it again, the footer names `s retry`
instead: the same keys, the same state.

| state | what `s` does |
|---|---|
| outside both muxes (neither `HERDR_ENV=1` nor `REX_BLOCK` is set) | starts nothing: `start needs herdr or rex` |
| both muxes host hugo and the kind is `auto` | starts nothing, and the notice is the choice's own refusal: `herdr and rex both host hugo, and [mux] kind is auto: set [mux] kind to herdr or rex` |
| the kind names a mux that does not host hugo | starts nothing, and the notice names the setting: `[mux] kind is rex, and rex does not host hugo` |
| the queue is empty | starts nothing: `the queue is empty` |
| tasks wait, none claimable | starts nothing: `no waiting task is claimable` |
| an agent has no harness, model or effort | starts nothing: `the orchestrator did not start:` and the gaps, named — `builder has no model` — on the failure slot |
| an agent's harness is not installed | starts nothing: `the orchestrator did not start:` and `builder's harness is not installed`, on the failure slot. The machine is asked before anything is claimed or started |
| a command harness's catalogue is being read | starts nothing: `reading the crew's catalogs: try s again`. The read is bounded, so the notice is too |
| a command harness's catalogue could not be read | starts nothing: `the orchestrator did not start:` and `builder's harness catalog cannot be read: <reason>`, on the failure slot, then `reading the crew's catalogs again: try s again`. The reason is a JSON error's code and message (after any prefix) when the text is one, otherwise the tool's first line, cut to a few hundred characters. `s` reads the failed catalogues again beside the window, so the retry does not need `r`, which would drop this session's picks and marks |
| the mux already names an orchestrator | starts nothing: `an orchestrator is already running in <mux>` |
| `hugo` is not on PATH | starts nothing: `the orchestrator did not start:` and `hugo is not on PATH: add <folder> to PATH`, on the failure slot. `<folder>` is the one holding the running hugo |
| another `hugo` comes first on PATH | starts nothing: `the orchestrator did not start:` and `another hugo comes first on PATH (<path>): put <folder> ahead of it`, on the failure slot |
| the running `hugo` was replaced on disk and another `hugo` is on PATH (a `brew upgrade`) | starts nothing: `the orchestrator did not start:` and `hugo was upgraded: restart it`, on the failure slot. The folder the old binary ran in is gone, so none is named |
| the running `hugo` is gone and no `hugo` is on PATH | starts nothing: `the orchestrator did not start:` and `hugo was removed: install it again`, on the failure slot. There is none to restart |
| `talita` is not on PATH | starts nothing: `the orchestrator did not start:` and `talita is not on PATH: add the folder holding talita to PATH`, on the failure slot |
| starting | `starting the orchestrator…`, dim. The mux's calls run beside the window, which keeps drawing and taking keys |
| started | `orchestrator started in tab <id>`, on `semantic.ok` |
| failed | `the orchestrator did not start:`, the mux's reason, then the tab and, when it may name the orchestrator, the prompt to send by hand, on the failure slot. It reads reason first, is wrapped whole, and the reason is a JSON error's code and message (after any prefix) when the mux's text is one, otherwise its first line, cut to a few hundred characters, as a failed read's is |

A start confirms the prompt: the mux returns once the orchestrator is seen
working or blocked. A prompt that fails for any reason other than `agent_blocked` (a
timeout, a stall) counts as taken when the orchestrator is then working, blocked
or done; a blocked orchestrator counts as started, so it is not sent the prompt
again. A prompt the mux rejects as `agent_blocked` was never delivered, even when the
orchestrator is blocked: the start fails. A prompt the orchestrator left idle is
sent once more; a prompt still not taken fails the start, and the error names the
tab and carries the prompt to send by hand.

The note takes as many rows as its words need, above the footer's rule, while a
start has something to say; the panes give up their rows before the note does.
A failed start reads the mux's reason first, then the tab it left open and the
prompt to send by hand — and the note is wrapped whole rather than cut at the
window's edge, so the prompt can be read and sent. The reason is the mux's own
words only as far as a JSON error's code and message (after any prefix) when the text is one, otherwise
its first line, cut to a few hundred characters with `…`,
as a failed catalogue read's is: a mux that fails with a command's log names what
went wrong, not the log, so the note stays a few rows however much the command
printed. A window too short even for that keeps the note's last rows, under a
dim line that says its start is cut, so the prompt by hand is the rows that
stay. The last thing a start said stays until the next start.

`q` and `ctrl-c` quit from anywhere. While a start is in flight, `q` says
`waiting for the start to finish: hugo quits after it` and the window quits
when the start answers: a start that named an orchestrator and has not prompted
it is not left behind. A start that fails is not quitted: the note is drawn, and
the window waits for the user's own `q`, so the reason and the prompt by hand are
read before it goes.

## Mouse

The mouse works where the keys do. The wheel scrolls what is under the
pointer, three rows a notch, and a burst of notches costs one redraw.

| gesture | does |
|---|---|
| wheel over the sidebar | moves the agents' cursor, and takes the focus as a click does |
| wheel over the queue | moves the queue's cursor, and takes the focus |
| click a sidebar row | moves the cursor to that field; a second click on it opens its choice, as `enter` does |
| click a queue row | moves the queue's cursor to it and takes the focus; a second click on it marks the task, as `space` does |
| click a choice or crew-size entry | moves the picker to it; a second click picks it, as `enter` does |

The sidebar takes no clicks where the window drops it, below 80 columns. A
click outside these regions does nothing, and while the help or the id input
holds the keys the pointer waits. Most terminals keep their own text selection
for a drag held with shift.

## The layout

The sidebar is 32 columns wide, its border included. At 80 columns and wider
the window holds both panes side by side: the sidebar on the left and the
main pane, at least 48 columns, taking the rest.

Below 80 columns the sidebar is dropped whole — it is never squeezed, and the
main pane is never squeezed to keep it. The main pane then takes the whole
window, and the drop is **announced**: the line above the panes reads

```text
 sidebar not shown: configuration (it needs 80 columns)
```

The line is secondary text, and it names what is not shown. Where the full
line does not fit, the short form `sidebar not shown: configuration` still
names it; where even that does not fit, the line is cut and the cut is
marked. The drop is never silent.

A window too short for the whole frame gives up its title and its footer
first, then the panes' boxes: the fact that the sidebar is not shown is the
last line to give way, and a pane without room for a box keeps its words.
The same degradation is raul's: the words matter more than the chrome.

## The configuration home

The configuration lives in `~/.config/coding-crew/`. When the folder is not
there, hugo creates it — the tool creates its home rather than failing. When
`config.toml` is not there, it writes the defaults, comments included. A
machine with no home folder has nowhere for hugo to write: the shell still
runs, and the sidebar says `no configuration yet`.

The configuration is read at launch, and `r` reads it again without a
restart. hugo writes nothing there from the screen: its picks last the session,
and the file keeps its comments and its values. `s` starts the orchestrator
without writing anything.

The records are not part of this file and do not follow it: the journal and
the runtime record are machine-written, so they stay JSON.

## The render mode

```sh
hugo --render --plain [--width N] [--height N] [--icons nerd|unicode] [--audit]
```

prints the screen as plain UTF-8 and exits 0, the same contract raul has, so
the screens can be pinned byte for byte. A render draws at the fixed instant
`2026-11-19T09:00:00Z`, not the wall clock, so a pinned screen never moves
with the day. It reads the project as the window does — the runtime record,
and `talita` on `PATH` for the queue, the titles, the waits and the batches,
the same bounded calls ([the runtime record](#the-runtime-record)) — the
configuration home it was launched under, which it reads at launch as the
window does ([the configuration home](#the-configuration-home)), the working
directory it is launched from, which names the project on the title line as the
window's does, and the icon set it draws with, `--icons nerd|unicode` or
`CODING_CREW_ICONS` — so its bytes are the project's, the configuration's,
talita's answer's, the working directory's, the icon set's and the build's:
the same bytes on every run of the same project, from the same working
directory, under the same configuration, with the same answer and the same
icon set. The title line names the commit the binary came from, so two builds
of one checkout differ there; the pinned screens mask it, `0000000` where the
header draws its seven characters, and the window's own test names the real
one. The build script stamps it, watching the checkout's git state — `HEAD`,
the ref it names, the packed refs and the index — and the crate's and the
workspace's sources and manifests, so a commit, a staged change or an edit to
them re-stamps the build, `+dirty` while the tree has changes. The script drops
the git environment a shell exports, so the stamp names the checkout that holds
the crate. The flag is the whole tree's and the watch is not: an edit outside
those paths, to a document or an example, does not rerun the script, so a
build that only such an edit precedes keeps the stamp of its last run. Run
from a subfolder, the title line names the project by its whole path rather
than by the folder's name, and another icon set draws other glyphs: both
change the bytes. A talita that cannot answer is named on the note, as it is
in the window.
`--width` and `--height` are bounded to 1 up to 1000 and default to
100 by 40. `--theme` chooses one of the shared presets — `dark`, `nord`,
`catppuccin`, `dracula`, `terminal` — and changes the paint, never the
words. `--audit` draws the window in [the audit mode](#the-audit-mode), so the
mode's screens are swept like the flow's.

The pinned screens are `crates/hugo/tests/snapshots/screen-40.txt`,
`screen-60.txt` and `screen-100.txt`. They are rendered from `mock-data/`,
against a home whose configuration the tool wrote, so they carry the mock
runtime record and the default configuration. The mock run is a queue of five
tasks: two done, one in flight in round 2 with the reviewer working and the
builder holding it too, and two waiting. Round 1 of the task in flight raised
three findings, one high and two medium; two are resolved, so the one high is
still open — the task's own fixture holds that finding.

## The skills

```sh
talita --skill
talita --skill orchestrator|builder|reviewer|planner
```

`--skill` prints text and exits; no window is set up. A bare `--skill` lists
the four roles. The planner prints its text alone, with no crew: it plans
before any run. Every other role prints that role's skill, opened by a **crew** section
built from the crew in force: the session's, when the orchestrator's tab sets
`HUGO_CREW`, else the file's. Each agent's role, harness, model and effort
with the arguments and environment that start it, and the review-round limit,
are named; a role the crew leaves out is named `none`. A configuration that cannot be read prints the defaults and says so in
one line. The texts live in `crates/talita/skills/` and are embedded with
`include_str!`. `--skill` does not combine with `--render`.
