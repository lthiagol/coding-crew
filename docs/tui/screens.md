# raul — screens

The TUI for the work. It reads the work folder and shows it. It writes no
file itself: the Batches tab's acts are talita calls
([ADR 0024](../decisions/0024-batches.md)), and Settings writes the
configuration.

The domain is in [tasks/task-model.md](../tasks/task-model.md); the names are
in [vocabulary.md](../vocabulary.md); the roles are in
[roles/roles.md](../roles/roles.md).

## The window

```
┌─────────────────────────────────────────────────────────────────────────────┐
│ ◆ coding-crew · ~/projects/app                                              │
│ ▦ Overview ◉ Needs you 8 ⑂ Path ☑ Tasks ≡ Backlog 9 ⧉ Batches ⚙ Settings   │
│─▔▔▔▔▔▔▔▔▔▔▔▔────────────────────────────────────────────────────────────────│
│                                                                             │
│  content pane — rows of the active tab                                      │
│                                                                             │
├─────────────────────────────────────────────────────────────────────────────┤
│     enter open · o/O sort · / filter · f show closed · ? help · q quit      │
└─────────────────────────────────────────────────────────────────────────────┘
```

| part | behaviour |
|---|---|
| header | the app's icon and name, a dim `·`, then the folder the tool reads |
| tab bar | the seven tabs, each its icon and name; `Needs you` and `Backlog` carry counts as badges — `Needs you` the count of its rows, `Backlog` the count of what is still to shape: the open items and the drafts, not the promoted or dismissed ones; the active tab is bold and underlined by a `▔` on the rule under the bar; `1`–`7`, `←`/`→`, `h`/`l`, `tab`/`shift+tab` on every tab, Settings included |
| content pane | the active tab's rows; `↑`/`↓`, `j`/`k`, `pgup`/`pgdn`, `g`/`G` |
| detail pane | `enter` on a row opens the task as a full-screen overlay; `esc` returns to the tab and the selection it came from, and `enter` again reopens |
| footer | the active tab's own keys, centred under a thin rule, then `? help · q quit` — never a key that does nothing. Navigation keys are in the `?` overlay, not the footer. When the content pane has no room for the hidden-rows announcement, the footer carries that count first, and the content pane says nothing about it — the same fact is never painted twice. The count of the closed rows a fold hides is carried the same way, after it. A narrow footer drops whole keys, the context's first, and says so: its line ends in `+N keys`, N the keys it leaves out. The count takes room of its own, so a key gives way to it; the hidden-rows count gives way last |
| quit | `q` quits, and `esc` quits too — in the window. `esc` in the detail pane returns to the tab instead |

The detail pane is not a tab: it is the same task seen close up, and it opens
from any tab that has a row.

The content pane scrolls when its rows are taller than the pane. The window
follows the cursor, so moving past the last visible row moves the list; a page
key moves by the rows the pane shows, and `g`/`G` reach the first and the last
row. The cursor is never on a row the pane does not show.

## The tabs

| tab | question it answers | rows |
|---|---|---|
| Overview | what is the state of the project | counts, attention, what agents can claim, recent activity |
| Needs you | what waits on a human | tasks whose next action is the human's |
| Path | what happens next, in order | claimable, waiting, held, in flight — with the reason |
| Tasks | what tasks exist, in any state | every task file, searchable and sortable |
| Backlog | what is not a task yet | smaller tasks and draft tasks |
| Batches | what runs, in what order | each batch and its members, in run order |
| Settings | how the tool behaves | the configuration file, as a file |

The automation is not a raul tab. Its questions — the order, the queue, the
crew, whether it runs — belong to hugo; the design record is in
[docs/hugo/](../hugo/design-record.md).

### Overview

Not a list — a summary the human reads in one screen.

| block | shows |
|---|---|
| counts | tasks per status — a cancelled task is not live work and is in none of them, whatever its status, and a task a blocked or deferred overlay holds in flight is counted and named as held; smaller tasks per kind |
| needs you | the same count *Needs you* shows, with the three reasons: to approve, to review, escalated |
| claimable | how many tasks an agent could take right now |
| activity | the last few events; when there is no journal, the block says so |
| next | the first task of *Path* — what happens next |

### Needs you

The human lane: **approve**, **review**, **escalate**.

| column | shows |
|---|---|
| id | `TSK01` |
| why | `approve` · `review` · `escalated` |
| title | the task title |
| review | the review state: the findings open with their severities, then `pending review` while the task waits for a reviewer, then the external rounds spent of the budget. A task with no open finding, no review to wait for and no external round carries none |
| age | how long it has waited |

Rows: `groomed` → approve, `code-review` → review, `needs-human` → escalated.
A task with an overlay (`blocked`, `deferred`) drops out of this tab — it is
not waiting on a human.

The review state is a suffix, before the age. It is given up whole parts at a
time: the most urgent severity is named before the others, and the rounds are
what a narrow row drops first, because the severity is what the human decides
on and the rounds are context. A task in `code-review` with no external round
filed since it entered says `pending review`, so it is never read as a review
that came back clean.

### Path

Master-plan's Path tab, reproduced: a **spine** of what can run now, with
**branches** for what is waiting, and the waiting branch forked under the
dependency each task waits on.

```
 Path Tree 
 EXECUTION  ready · approved · deps met
 │
 ● TSK29   Lorem ipsum dolor sit amet
 │
 ├─ TSK09   Tempor incididunt ut labore et dolore
 │
 ╵
 ├─ AWAITING APPROVAL · 2
 │   └─ TSK04   Consectetur adipiscing elit
 ├─ WAITING · 1
 │   └─ waiting on TSK04
 │       └─ TSK07   Tempor incididunt ut labore
 ├─ BLOCKED · 2
 │   └─ TSK08   Tempor incididunt ut labore
 ├─ RUNNING · 6
 │   └─ TSK10   Tempor incididunt ut labore
 ├─ REVIEW · 3
 │   └─ TSK13   Praesentium voluptatum deleniti
 ├─ ESCALATED · 3
 │   └─ TSK19   Quaerat voluptatem consequatur
 └─ ✓ FINISHED  5 tasks finished
```

| part | rule |
|---|---|
| spine | the claimable tasks: `approved`, every dependency `done`, no overlay, no live claim — in dependency order, then urgency (urgent, high, normal, low), then id by number. The first is marked `●`: it is what happens next |
| AWAITING APPROVAL | `groomed` — waiting on the human to approve |
| WAITING | `approved`, waiting on a dependency that is not done. Forked under **the first of its dependencies that is not done**, in a group named `waiting on TSKnn`, and the row names every dependency it waits on, that one included |
| BLOCKED | `approved`, held: a `blocked` or `deferred` overlay, or a claim another session holds. A task held and waiting says both on its row |
| RUNNING | `executing` and `remediating` |
| REVIEW | `code-review` |
| ESCALATED | `needs-human` — the review budget ran out |
| FINISHED | `done` — one summary row, `N tasks finished`, dim, on the done phase's colour, after every branch. It counts the done tasks; it lists none |
| order | spine, then the branches in the order above, then FINISHED |

Rules:

- The tree holds the **live work**: the tasks that are neither `draft` nor
  `done`. Drafts are the Backlog tab's.
- A **cancelled** task is not live work, whatever its status: it leaves the
  tree and the counts. A task **blocked or deferred** stays in its branch, and
  its row names its hold: `blocked`, `deferred`, or `blocked and deferred`
  when both are set.
- A **dependency wait is not a hold**: a task that only waits on unfinished
  work sits in WAITING, forked under what it waits on; a task an overlay or a
  claim holds sits in BLOCKED, whatever it waits on. The two never share a
  word; a claim hold reads `claim held elsewhere`.
- The **finished work is counted, not listed**. FINISHED is one row, not a
  task: the cursor does not reach it, and `enter` does nothing on it. The
  Tasks tab holds the finished tasks themselves. Decided 2026-11-22.
- An empty branch is skipped. With no done task, FINISHED is skipped too.
- The status is not in the branch — it is the **colour** of the row. Ready
  rows take the theme's `ok`, blocked rows `error`, running rows `info`; the
  other branches keep the theme's phase mapping, a waiting row included — a
  task that only waits is not an error. The branch says who the next action
  belongs to.
- A row names its dependencies: `waits on TSK05, TSK06`.
- A row carries the **review state** as a suffix, before the age — the findings
  open with their severities, then `pending review` while the task waits for a
  reviewer, then the external rounds spent of the budget.
  The branch already names the phase, so the state does not repeat it. It is
  given up whole parts at a time, and the rounds are what a narrow row drops
  first.
- The tree is drawn as styled lines with a spine, and it scrolls.
- FINISHED closes the scroll and is not announced: while it is off screen,
  the window has not reached the end of the tree.
- The trunk is one column: the spine's marker and bar, the fork `╵` and the
  branch connectors `├` `└` all start in the column after the selection bar's.
  A task under a branch hangs from that branch, one column further in.

This is master-plan's shape with our statuses: its lanes were *awaiting
approval*, *blocked*, *grooming* and *review*, and it grouped the blocked
items under their first dependency too.

### Tasks

The index: **every task file**, in every status from `draft` to `done` — the
one place a finished task can be reached without knowing its id. Needs you
and Path stay the views that act; Backlog stays the view that shapes. A draft
is in both Backlog and Tasks, as itself. Decided 2026-11-22.

**The row** is the Needs you row: the status icon on its slot, the id, the
title. The right-hand column shows **the value of the sort key in force** —
the created date when sorted by creation, the priority when sorted by
priority — so the order explains itself and no fact is painted twice. Sorted
by id, the column is the status. A subtask is a row like any other, flat,
with its parent in the suffix: `↑ TSK03` (the parent icon). Subtasks are never
nested: nesting breaks under any sort but the id and under a filter.

**An overlay is named beside the status.** A task an overlay holds reads its
status with the overlay's word after it, dimmed — `approved · cancelled`,
`executing · blocked` — so a task that is over cannot be taken for one that
is moving. Every overlay the task carries is named, in the record's own order
(`blocked`, `deferred`, `cancelled`). The words belong to the status column:
sorted by another key, the column is that key's value and says nothing of the
overlay. A dependency wait is not an overlay and is never named here.

**The order.** `o` cycles the sort key — `id`, `created`, `updated`,
`status` (lifecycle order: draft → done), `priority`, `effort` — and `O`
reverses it. Ties break by id, so the order is stable. The default is `status`
ascending: the window starts in the order the file's `[raul.tasks] sort` names,
and in the status order when the file names none. Sorted by a category
(`status`, `priority`, `effort`), the rows sit under group headers in the
Backlog's style, the count a badge: `DONE  5`; a sort by id or a date is flat.
The Settings tab's sort group names the order the window starts in: the file's
`[raul.tasks] sort`. `o` and `O` change the session's order, not that row.

**Closed work is folded.** A task is closed when it is `done` or carries the
`cancelled` overlay. Closed work is folded by default, so live work is not
buried under it:

| order | what is folded |
|---|---|
| `status` | a task with the `cancelled` overlay leaves its status group for a **CANCELLED** group after **DONE**; DONE and CANCELLED start folded, each under its header: `▸ DONE  92` |
| `id`, `created`, `updated`, `priority`, `effort` | the closed rows are hidden, and a row at the foot of the pane says how many: `92 closed hidden` |

The header of a group the fold can fold is a row of the cursor: `enter` on a
folded header opens it, and on an open one folds it. A header row has its own
id, apart from the records': a task whose id reads `DONE`, or a batch whose id
reads `CLOSED`, is still its own row beside the header, and `enter` on it
opens the record rather than the group. One key — `f`, named in
the footer and in the `?` overlay — shows or hides the closed rows under any
order. The key and a folded header are **one state per tab**: opening either
shows the other. The fold lives for the session, and is not saved between
runs.

The folded header counts its rows, so the window's announcement at the foot of
a scrolled pane names a folded group only when its header is out of view too.
Under a `priority` or `effort` order a group's badge counts the rows the fold
leaves in it, and a group the fold leaves no row in draws no heading: the
closed rows are counted once, by the row at the foot.

**The pane names the sort in force.** The title carries the key and the
direction beside the tab's name — `tasks · sorted by priority ↓` — so the
order is read, not inferred from the right-hand column; `↓` is the order as
the key runs and `↑` is `O`'s reverse. The title follows `o` and `O` at once.
A narrow pane drops the words `sorted by` first and keeps the key and its
arrow (`tasks · priority ↑`); narrower still, what is left is cut and marked
with `…`. The title never runs past the border it sits in.

A date key orders by the **instant** a stamp names, not by its text:
`2026-11-02T09:00Z` comes before `2026-11-02T09:00:30Z`. Stamps that name the
same instant, and stamps that are not RFC 3339 at all, are ordered by their
text; the id still breaks the tie.

**The filter** is one line of text, not a form. `/` opens it on the row above
the footer and every key narrows the rows as it is typed; `enter` keeps it and returns
to the rows, `esc` clears it. The text is words and `key:value` tokens:

| token | matches |
|---|---|
| a plain word | the id, the title or a tag, case-insensitive, as a substring |
| `status:<s>` | the status, by name or prefix: `status:review`, `status:done` |
| `priority:<p>` | `urgent` · `high` · `normal` · `low`; `medium` is an alias for `normal` |
| `effort:<e>` | the effort: `S`, `M`, `L`… |
| `kind:<k>` | the task kind |
| `tag:<t>` | a tag, exactly |
| `claimed:yes` / `claimed:no` | whether a live claim is held: a claim whose lease has not expired |
| `parent:<id>` | the subtasks of a task |

Different keys combine with AND; the same key repeated combines with OR —
`status:review status:remediating priority:high`. Plain words are AND'd too:
each must match. The footer's `/ filter` chip opens the line. A token with an unknown key
or value is named on that row (`unknown key: colour`) and matches nothing,
rather than being ignored silently.

**A filtered list says so.** The row above the footer reads `12 of 30 · 18
filtered out` while a filter is in force, and the filter text stays visible; the window's
own announcement of rows scrolled out of view is unchanged and separate. A
filter that matches nothing is a named empty state — `no task matches` and the
filter — never a blank pane.

The order and the filter live for the session. `o` and `O` change the order
for the session only; the window starts in the order `[raul.tasks]` names in
the configuration file. The filter is not saved between runs.

### Backlog

Everything that is not a task yet, in one list — smaller tasks and draft tasks
together, so the human sees one backlog.

| column | shows |
|---|---|
| id | `ITM01` or `TSK01` |
| kind | `idea` · `bug` · `feature` · `draft` |
| title | the title |
| scope | the scope, when it is known |
| right | the value of the sort key in force — see **The order** |

Below the row, the **body** — the item's own sentence, saying what the item
is about. It is the row's **second line**, dim, indented to where the row's
title starts, so it reads as belonging to the row above it. It is the item's
own body, never a summary, and it is cut by the theme crate's shared `cut_to`,
so a body that does not fit ends in the tab's own `…` on a grapheme boundary.

An item with **no body** draws no second line at all, and its row is the row
it was. A row with a body is **two lines everywhere the tab counts** — the
window, the announcement of what it hides, and the footer's count — and a row
is drawn in both its lines or in neither.

**The order.** `o` cycles the sort key — `id`, `created`, `updated`, `kind`,
`state` — and `O` reverses it. Ties break by id, so the order is stable. The
default is `state`, ascending: the window starts in the order the file's
`[raul.backlog] sort` names, and in the state order when the file names none.
Sorted by `kind` or `state`, the rows sit under group headers in the Backlog's
style, the count a badge: `OPEN  3`, `▸ PROMOTED  1`. The kind sort keeps the
Backlog's groups — `IDEAS`, `SMALL TASKS`, `DRAFTS` — and the state sort runs
`OPEN`, `DRAFT`, `PROMOTED`, `DISMISSED`; the grouping is derived from the
kind or the state and is never stored. A sort by `id` or a date is flat. The
Settings tab's `[raul.backlog]` rows name the order the window starts in; `o`
and `O` change the session's order, not those rows.

**The right-hand column** shows the value of the sort key in force: sorted by
`id` or `state` it is the state — `open`, `draft`, `dismissed`, and a promoted
item names its task (`promoted → TSK159`); sorted by a date it is that date
(`YYYY-MM-DD`); sorted by `kind` it is the kind. A draft's state is `draft`.
A date key orders by the instant a stamp names, as on the Tasks tab, and the
id still breaks the tie.

**Closed work is folded.** An item is closed when it is promoted or dismissed.
Sorted by `state`, the `PROMOTED` and `DISMISSED` groups start folded, each
under its header — `▸ PROMOTED  1` — and those headers are rows of the cursor:
`enter` on a folded header opens it, and on an open one folds it. Under any
other order the closed rows are hidden, and a row at the foot of the pane says
how many: `2 closed hidden`. One key — `f`, named in the footer and in the `?`
overlay — shows or hides the closed rows under any order; the key and a folded
header are one state per tab, and what it shows or folds lives for the session.

**The filter** is the Tasks tab's line, on the Backlog's own rows. There is no
default filter: the tab starts with no filter and the closed work folded. `/`
opens the line on the row above the footer and every key narrows the rows as it
is typed; `enter` keeps it and returns to the rows, `esc` clears it. The text
is words and `key:value` tokens:

| token | matches |
|---|---|
| a plain word | the id, the title or the body, case-insensitive, as a substring |
| `kind:<k>` | the kind: `idea`, `bug`, `feature` or `draft` |
| `state:<s>` | the state: `open`, `promoted`, `dismissed` or `draft` |
| `tag:<t>` | a tag, exactly |
| `promoted:<TSK>` | the task an item was promoted to |

Different keys combine with AND; the same key repeated combines with OR. Plain
words are AND'd too: each must match. A token with an unknown key or value is
named on that row (`unknown key: colour`) and matches nothing, rather than
being ignored silently. A filter that names a closed state (`state:promoted` or
`state:dismissed`) shows those items even when the fold hides closed work; they
sit under their plain group heading, which the fold cannot fold while the
filter is in force. `f` does not move that overridden fold: clearing the
filter returns to the fold the tab had.

**A filtered list says so.** The row above the footer reads `12 of 59 · 47
filtered out` while a filter is in force, and the filter text stays visible. A
filter that matches nothing is a named empty state — `no item matches` and the
filter — never a blank pane. The filter lives for the session and is not saved
between runs; the Backlog badge still counts the open items and drafts alone.

**The pane names the sort in force.** The title carries the key and the
direction beside the tab's name — `backlog · sorted by state ↓` — narrowing as
the Tasks title does: `sorted by` gives way first and the key and its arrow
stay (`backlog · state ↑`), and a narrower pane cuts what is left with `…`.

`enter` on any row opens its document in the detail pane: a draft task opens
as the task it is, and a smaller task opens its own document (below).

### Batches

The run order, written down ([ADR 0024](../decisions/0024-batches.md), TM
§ 10a): each batch with its members in order and its derived status. The tab
is where the human makes the plan the run follows; hugo runs it as written.

The seventh tab, between Backlog and Settings — `⧉ Batches`, `6`, with
Settings on `7` — answers *what runs, in what order*. The rows and the acts
are built.

raul reads `coding-crew/batches/` as it reads `work/`, and derives each
batch's status with core's one rule — the members' statuses and overlays and
the batch's overlay. It reads no runtime record, so a batch between a done
member and the next unclaimed one reads `ready` here even while an open run
makes hugo draw it `running` ([ADR 0024](../decisions/0024-batches.md); hugo
reads the runtime record, raul does not). A batch file that does not
parse is named, as an unreadable task is, and the rest still renders.

**The rows.** A batch is a row — its id, its title, its status and `n of m
done` — and its members follow it, one row each, indented under it in run
order: the position, the status icon on its slot, the id, the title, the
status. Open batches first, in id order; done and cancelled ones after them
under a `CLOSED` group header, in the Backlog's style. A cancelled batch
shows its reason on a dim second line. `enter` on a member opens it in the
detail pane; on a batch row it does nothing.

**The CLOSED group is folded** the way the Tasks tab folds its closed work: it
starts folded, `▸ CLOSED  1`, and the header is a row of the cursor — `enter`
on it opens the group, and on the open header folds it. `f`, the fold's key on
the Tasks tab too, shows or hides the closed batches. A file that could not be
read is named whether the group is folded or open.

```text
BAT01  The Batches tab                       ready · 0 of 3 done
   1 ◇ TSK40  The batch record in core                  approved
   2 ◇ TSK41  talita's batch verbs                      approved
   3 ◇ TSK43  The Batches tab                           approved
BAT02  The batch queue row                   draft · 0 of 2 done
   1 ○ TSK44  hugo draws a batch as one row              groomed
   2 ○ TSK45  hugo starts a run with --batch               draft
▸ CLOSED  1
BAT03  The first plan                    cancelled · 1 of 2 done
       replanned as BAT01
```

**The acts.** Each is one talita call, made with `--role human` and `--as`
the human (`TALITA_ACTOR`, else the login name); talita checks every rule and
raul writes no file itself (ADR 0024, amending ADR 0007). Cancelling a batch
is not an act here: it is the human's word, given through an agent.

| key | on | runs |
|---|---|---|
| `n` | anywhere | `batch create --title <t>`: the title is typed on the row above the footer |
| `t` | a batch row | `batch retitle <BAT> --title <t>`, the old title in the input |
| `a` | a batch or a member | `batch add <BAT> --task <TSK>…`: the ids are typed, space-separated; on a member, `--after` it |
| `x` | a member | `batch remove <BAT> --task <TSK>` |
| `+` and `-` | a member | `batch move <BAT> <TSK> --after <TSK>` one place down, or `--after` the one two places up (`--first` to the top); the cursor goes with it |
| `A` | a groomed member | `task approve <TSK>`, after a confirmation |

An input takes the keys while it is open: `enter` runs the call, `esc`
drops it. **Approval asks first**, in the footer, since it freezes the task:
`approve TSK44? it freezes intent, scope and criteria · y approve · esc
stay`. Any other key stays.

**A refusal is talita's words.** The call's error is drawn on its own row
above the footer, on the failure slot: the message, then `→` and the remedy
when talita names one — `batch.order: TSK45 depends on TSK44, which comes
after it → talita batch move BAT02 TSK45 --after TSK44`. A call that succeeds
says what it did on `semantic.ok`, `added TSK44 to BAT02`, and the rows
redraw from disk. The line stays until the next act. A call runs beside the
window, which keeps drawing, and says `talita batch add…`, dim, on that row;
until it is back the acts are off and the footer names none of them.

**Without talita** the tab still reads: the rows are raul's own read. The
acts are off and the footer names none of them; the row above the footer
says `talita is not on PATH: the acts need it`, dim. raul looks again on `r`.

No batch yet is the named empty state `no batches yet · n new batch`. The
footer: `enter open` on a member, then `n new · t title · a add · x remove ·
+ - order · A approve`, each when it can act on the cursor's row — none on a
cancelled batch — then `? help · q quit`.

### Settings

**The configuration file, as a file.** Settings shows
`~/.config/coding-crew/config.toml` — the one configuration both tools read —
drawn the way the file reads: one `key = value` per line, in the file's own
order, each token on its document role, as the TOML grammar classes it: a
`[section]` name on `syntax.type`, a key on `syntax.tag`, a string on
`syntax.string`, a number or a boolean on `syntax.number`, a comment on
`syntax.comment`, and the `=` on the body text. The values the pane edits
take the same roles; an absent value is dim. The terminal
preset tells them apart by attribute. The pane's title
names the path, and `● modified` while there are unsaved changes. Decided
2026-11-22: the tab that "persists nothing" is overruled.

**Everything in the file is editable** — raul's own `[raul]` table and the
flow's sections (`round_limit`, each agent's `harness`, `model` and `effort`,
the order's steps' values). An agent's table is its role, so the file names no
role or name for it to edit. Rows cannot be added or removed from
raul; only values change. A comment line is not a row the cursor stops on, and
a click on a heading or a comment line selects nothing and edits nothing.
A value written as a dotted key (`tasks.sort = …`) is a stop of its own,
drawn as the file writes it, and a save keeps the dotted form. An inline table
(`tasks = { … }`) is drawn as the file writes it, on its one line, and each
value in it is a stop of its own on that line: `↑`/`↓` visit the stops in
order across lines, the cursor highlights only the value it is on, and `enter`
edits that value in place. A click on a value selects it, and a second click
edits it, as `enter` does. A save keeps the inline form.

| value | how it changes |
|---|---|
| a choice (`theme`, `icons`, a step's `role`, `harness`, `model`, `effort`, `sort`, a boolean) | `enter` opens its list: the picker hugo's choices use, with the value in force under the cursor. `↑` `↓` (`j` `k`) move over the choices, `enter` keeps the one under the cursor, `esc` restores the value the list opened on. A `harness` lists the harness table; a `model` lists its harness's models, with `type an id…` last, which opens the inline input; an `effort` lists the levels of the agent's model, and says why it has none when it has none: `takes no effort level` for a model that takes none, the read's error when the read fails, with `type a level…` as its only entry; a model the catalogue does not list has no levels of its own, so its list is the harness's levels, then `none` (start with no effort flag, stored as an empty `effort`), then `type a level…`, an inline input that takes one word, unchecked, and any of them completes the value. A model that takes no level shows its effort as a dim `—` |
| text or a number (a step's `step`, `round_limit`) | `enter` edits it inline in the line; `enter` keeps, `esc` drops |

The arrows and `h` `l` switch tabs on Settings as on every other tab: they
change no value.

**A change previews at once** — move the picker onto `nord` and the screen
repaints in Nord; `esc` puts the old choice back — and is written only by `w`.
`u` undoes the unsaved changes; `r` reloads the file from disk. Quitting with
unsaved changes asks first, in the footer: `w` save, `q` quit without saving,
`esc` stay. `r` asks the same way, with `r` reload in place of `q`; `ctrl-c`
quits at once.

**A warning is a line, not a refusal.** A file that reads but holds what the
flow does not run shows each warning on its own line above the file's lines, on
the warning slot: an `[agents.<name>]` table that is no role of the crew, and a
crew the flow does not run. The file is used as it is, and a save keeps those
tables. The warnings are [task-model § 11.3](../tasks/task-model.md#113-the-configuration-provisional)'s.

**A value is checked before it is kept.** A choice can only be one of its
choices; a number must be in its range (`round_limit` ≥ 1); a typed `model` is
one word with no `#` — its effort is the agent's own `effort`. An `effort` is one
of its model's levels once they have been read; until then the word is kept as
written. A value that fails names its reason on its own line and is not kept.

**Nothing on disk is lost.** The file is written format-preserving: the
comments, the order, the spacing and the keys raul does not know survive a
save. A list whose length changes, such as the order's steps or a step's
gates, is written whole. A file changed on disk since raul read it is not overwritten: `w` says
`the file changed on disk` and offers `r` to reload. A file that does not
parse is left alone and shown read-only with the defaults beside it — as hugo
does. Its error leads the line and the path follows it, so a long home folder
cannot push the reason out of the pane.

**The order of precedence**: a flag (`--theme`, `--icons`), then the
environment (`CODING_CREW_ICONS`), then the file, then the defaults. A value
the flag overrides says so on its line: `theme = "nord"  (overridden by
--theme dark)`. raul and hugo write the defaults — with a comment above each
part — when the file is absent: `crates/core`'s defaults with the
`[raul.tasks] sort` and `[raul.backlog] sort` keys left out. A fresh install
opens the Tasks tab in the status order and the Backlog in the state order,
while a file that names a key, `id` included, keeps its own. Settings writes
`sort` only when a key is picked.

The `[raul]` table:

| key | values | default |
|---|---|---|
| `theme` | `Preset::ALL`'s names | `dark` |
| `icons` | `nerd` · `unicode` | `nerd` |
| `[raul.tasks] sort` | `id` · `created` · `updated` · `status` · `priority` · `effort` | `status`, when the file names none |
| `[raul.tasks] reverse` | `true` · `false` | `false` |
| `[raul.backlog] sort` | `id` · `created` · `updated` · `kind` · `state` | `state`, when the file names none |
| `[raul.backlog] reverse` | `true` · `false` | `false` |

A harness or an effort the file leaves out is an empty row, `harness = ` with the note `(not in the file yet)` beside it: a cursor stop like the others, set with `enter` and saved with `w`. A file with no harness reads, so the empty row can be filled in; the flow names the gap when it starts.

The key bindings are not configuration yet; the help overlay (`?`) lists them.

## The detail pane

The task, close up — as a **document**. The record is JSON; what the human
reads is markdown, projected from that record and rendered through leaf's
engine ([ADR 0009](../decisions/0009-markdown-projection.md)).

The document carries the task's sections, in reading order:

| section | shows |
|---|---|
| header | id, title, kind, status, overlays, claim, priority, effort, tags |
| intent | outcome and problem |
| scope | in and out |
| acceptance criteria | each: description, verification, status, evidence, deferral, failure reason |
| steps | each: action, done_when, status, deviation |
| review | the budget and verdict; each round — kind, number, verdict, reviewer, focus — with its findings grouped by severity, and each finding's comments |
| questions | open and resolved |
| notes | what the execution learned |
| dependencies | what it waits on, what waits on it |
| children | child tasks and their progress |

The projection is the shape, not the wording: each of the ten sections is a
level-one heading, an item under one a level-two; the header a card: the title,
then one list item per field — id, status, kind, priority, effort, tags, claim
and each overlay; each criterion a heading with its id and status, its fields a
list, as the steps are; each review round a level-two heading with its kind,
number, verdict and reviewer, its own fields under it, and the findings it
raised after them. The findings are grouped by severity under a bold label,
most urgent first, and a group with no finding has no label. Each finding is a
list item with its id and status; its details and resolution sit under it, and
its comments one level deeper again, each comment's body under its own id. The
groups and the rounds are set apart by a blank line; a comment sits under the
finding it comments on. The verification commands are code, with a rule before
a fenced one. The evidence is quoted in a blockquote, the children are a task
list — `[x]` for a done subtask, `[ ]` for one that is not — and a dependency is
a link to its record. The
task's own free text — the intent, the criterion descriptions, the notes — is
markdown in its own right and is rendered as such; the title is a label, never
a heading and never a link, and is escaped like the other fields that must not
be interpreted.

A smaller task (`ITM`) has its own document, of three sections: the header card
— the title, then id, kind, status and scope — the body, and the history — when
it was made and last changed, the task it became, and why it was dismissed.
The history shows only what the item keeps: a live item names no task and no
reason. Its projection is `item_to_markdown`, under the same escaping rules.

Nothing in the detail pane is editable in v1. raul reads.

The pane scrolls: `↑`/`↓`, `j`/`k`, `pgup`/`pgdn`, `g`/`G` move through a
document taller than the pane. The footer is `esc close · ? help · q quit`;
`?` lists the pane's keys over it, scroll keys included. Scrolling back to the
top shows the document as the unscrolled view shows it.

The pane keeps the document it rendered, and a redraw reuses it while the
record, the width, the theme and the icon set are unchanged. Keys that are
queued together are answered before the next draw, so a burst of scrolling is
one redraw.

## The help (`?`)

`?` opens the keys that work on the screen, over it. It is drawn as a rounded
box titled `keys`, three fifths of the window wide and as tall as its lines,
or as the window is when they do not fit. Any key closes it, except the keys
below when the lines overflow.

When the lines overflow, the help scrolls: `↑`/`↓` (`j`/`k`) move a row,
`pgup`/`pgdn` a page, `g`/`G` to the top and the bottom, and the wheel three
rows a notch. The bottom border then shows the rows in view, `1–9 of 14`. A
help that fits takes no scroll and draws no count. Every line stays reachable.

## Mouse

The mouse works where the keys do. Capture is on while raul runs and off when
it exits, and on a panic.

| gesture | does |
|---|---|
| wheel | scrolls what is under the pointer, three rows a notch: the detail pane, a list tab's rows, Settings, a picker, and the `?` overlay when it overflows |
| click a tab label | switches to that tab; a bar that shows only the active tab takes no clicks |
| click a row | selects it; a second click on the selected row opens it, as `enter` does |
| click a picker entry | moves the picker to it, previewing it; a second click keeps it, as `enter` does |
| click the needs-you pill | opens the Needs you tab, as its key does |

A click outside these regions does nothing. The pointer waits while the help,
a question, or a typed filter or value holds the keys; the wheel still scrolls
an overflowing help. The regions are the ones
the last frame drew, so a click lands on what is on screen. Most terminals keep
their own text selection for a drag held with shift.

## Derived, never stored

Every view above is computed from the task files.

| view | rule |
|---|---|
| lane | human lane = `groomed`, `code-review`, `needs-human`; agent lane = `approved`, `executing`, `remediating` |
| needs you | the human lane, minus the tasks carrying an overlay |
| claimable | `approved`, no overlay, no live claim, every dependency `done` |
| blocked reason | dependency not done · overlay set · claimed by another session |
| review state | `open-findings` · `pending-review` · `clean`, the first that holds: `open-findings` a finding is open; `pending-review` in `code-review` with no external round filed since the task entered it; `clean` the latest external round is filed. None otherwise. Needs you and Path draw it as the row's review suffix: the findings, `pending review`, the rounds |
| criterion status | from the latest evidence |
| children progress | from the children's own statuses |
| next | the first claimable row of *Path* |
| batch status | TM § 10a.2: the members' statuses and overlays, the batch's overlay |

## States

| state | what raul shows |
|---|---|
| empty | "no tasks yet" in the pane, not a blank screen |
| no project | "no coding-crew folder found" with the path it looked in |
| no work folder | "this project has no work folder" with the path it looked in |
| unreadable file | the file name and the error; the rest of the list still renders. A pane too short for them all names the ones it can and says how many it left out |
| missing record | "the record \<id\> is not in the work folder" in the detail pane |
| stale | the list is read from disk on every redraw; a changed file shows up on the next redraw |

## Rendering a screen as text

`raul --render --plain` prints the current screen as plain text and exits.
It is how a prototype is captured and how a snapshot test is written — the
sketch is the tool's own output, not a drawing of it.

`--tab NAME` renders another tab — `overview`, `needs-you`, `path`,
`tasks`, `backlog`, `batches`, `settings` — in the same bounded plain render.

`scripts/pty-sweep.py` renders the Overview, Tasks and Batches at every width
from 40 to 120, writes one file per width, and fails when a line is wider than
its width. Its default folder is kept after a failure and removed after a pass.
The gate runs it. The Overview and Batches are pinned byte for byte
at 40, 60 and 100 columns in `crates/raul/tests/snapshots/`, and so is the detail pane of TSK13 at 100 columns
(`detail.txt`). The detail document reads at every width from 3 columns up: a line the engine lays
out wider than the pane is cut at its edge and marked with `…`.

## Not defined yet

- the automation's internals — not a raul tab; the design record is
  [docs/hugo/design-record.md](../hugo/design-record.md)
- the journal — *Activity* is a block in the Overview, not a tab; the event
  kinds are provisional until the writer lands
- persisted keybinds — the key bindings are not configuration yet; the help
  overlay (`?`) lists them
- the review's interaction: **raul reads**. A finding is shown, never acted on — acting on one
  needs a writer, a gate and talita's verbs, which are out of scope for now

## Mock data

raul reads `mock-data/coding-crew/work/` — one task per phase, the edge
cases, and the smaller tasks — and the journal beside it,
`mock-data/coding-crew/activity.json` — so the screens can be built against
real shapes before any data exists to manage. `make raul` points at it.
