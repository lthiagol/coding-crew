# Vocabulary — the decision of record

coding-crew has three interfaces, two artifact kinds, four agent roles and one set
of lifecycle states. This doc fixes the words. The reasoning behind each choice
is in [decisions/](decisions/); where a doc and an ADR differ, this doc wins.

## The rule

**The lane names the place and the views over it. Everything else — the
interfaces, the machine's records, the agents' jobs — takes plain words.**

| Layer | Vocabulary | Examples |
|---|---|---|
| The place and its views | lane | the **lane**, the human lane, the agent lane, the backlog tab, the board |
| The interfaces | plain words behind a coined name | **talita**, **raul**, **hugo** |
| The records | plain | **task**, **smaller task**, **batch**, acceptance criterion, step, **evidence**, finding, comment, note, question, **event** |
| The jobs | plain | **creator**, **builder** (the task model's **runner**), **reviewer**, **orchestrator** |
| The states | plain | `draft` `groomed` `approved` `executing` `code-review` `remediating` `needs-human` `done`; overlays `blocked` `deferred` `cancelled` |

Two consequences that are rules, not accidents:

- A row shows the state word exactly as it is stored (`code-review`). There is no
  second word for a state and no translation between what talita prints and what
  raul shows.
- **Lane** is a place and a grouping, never a state. A task sits in the human
  lane or the agent lane; it is not "in the lane" the way it is "executing".

**Evidence** is commands and exit codes, not prose. A criterion's status is
derived from its latest evidence.

## The names

| Thing | Name | Note |
|---|---|---|
| The project | **coding-crew** | *An agentic todo list with superpowers* |
| The CLI tool | **talita** | agent-facing; writes and manages tasks. **T**ask **A**dministration, **L**ifecycle & **I**nteraction **T**erminal **A**pplication |
| The TUI for the work | **raul** | human-facing; shows tasks. **R**eview, **A**ssess, **U**nderstand & **L**earn |
| The TUI for the flow | **hugo** | human-facing; governs the automation. **H**uman-guided **U**nified **G**overnance & **O**rchestration |
| The CLI binary | `talita` | package `coding-crew-talita`, crate `crates/talita` |
| The TUI binary for the work | `raul` | package `coding-crew-raul`, crate `crates/raul` |
| The TUI binary for the flow | `hugo` | package `coding-crew-hugo`, crate `crates/hugo` |
| The work folder | `coding-crew/work/` | inside each managed project, next to its code. No central store |
| A task | **task**, id `TSK01` | the unit of work. Children `TSK03.1` |
| A smaller task | **smaller task**, id `ITM01` | an idea, a bug or a small feature that is not a task yet |
| A batch | **batch**, id `BAT01`, in `coding-crew/batches/` | approved tasks in run order, run by hugo as one queue row; its status is derived from its members ([ADR 0024](decisions/0024-batches.md)). Not an *epic*: it groups by run order, not by subject |
| A criterion | acceptance criterion, id `ACCEPT-01` | |
| A step | step, id `STP-01` | |
| A question | question, id `QST-01` | |
| A finding | finding, id `FIND-01` | |
| A comment | comment, id `CMT-01` | |
| A note | note, id `NOTE-01` | |
| The journal | `coding-crew/activity.json` | one **event** per line of history, beside `work/`; the event kinds are provisional |
| The runtime record | `coding-crew/runtime.json` | the crew and what is running, beside the journal; provisional until the flow writes it |
| The configuration | `~/.config/coding-crew/config.toml` | hugo's own home: the agents, the models, the harness, the review-round limit and the order. A file a human edits, so it carries comments |
| The role configs | `flow/builder.json` · `flow/reviewer.json` | the project's own flow: the agent each role runs, its description and its model. `coding-crew/flow/` once the project is managed — see [ADR 0011](decisions/0011-flow-files.md) |
| The project prefix | `.orchestration.json` | at the repository root: the slug the global skill names every tab and agent with |

The three interfaces share one project name and take their own. `talita` names
what the agent reaches for; `raul` names the work the human reads; `hugo` names
the flow the human governs.

## The backlog: one artifact, three kinds

The work that is not a task yet is **one artifact** with a `kind`.

| | |
|---|---|
| The artifact | a **smaller task**, id `ITM01`, in `coding-crew/work/` |
| Its kinds | `idea` · `feature` · `bug` |
| Its groups in raul | **Ideas** (needs shaping) and **Small tasks** (ready to work) — **derived** from the kind, never stored |
| Its fields | title, body, scope, kind, tags, status, created, updated, promoted_to, dismissed_reason |
| Shaping | an **update**: `idea → feature\|bug`, plus scope. The id does not change |
| Promotion | **one-way**. The item records the task it became in `promoted_to` |

An **idea** is not promoted: it carries no acceptance criteria, and a task
without them can never be signed off. The refusal names the remedy — shape it
into a small task first.

One artifact because two nouns for one list is where drift comes from. The
groups the human sees need two file types to exist, and they do not.

### How the loose end becomes work

```
idea ──shaped into──▶ a small task  (kind: idea → feature|bug, plus scope)
small task ──promoted──▶ a task with ONE criterion
```

The last line matters: **a smaller task is too small to be a full task, not too
small to be guarded.** It becomes a task with a single criterion, so every gate
still applies — see [decisions/0004-lighter-gates.md](decisions/0004-lighter-gates.md).

## The lanes are derived

Lanes are **views**, never stored. A lane groups tasks by **who owns the next
action**:

| Lane | Next action belongs to |
|---|---|
| The human lane | the human — approve, decide, unblock |
| The agent lane | an agent — claim, execute, review, remediate |

A task's lane is computed from its status. The overlays narrow the human lane
to Needs you (see [screens.md](tui/screens.md)); claims do not move it. It is
never a field, because a stored lane is a lane that can disagree with the
status it was derived from.

## What is strings only

| | |
|---|---|
| raul's tab labels | the backlog tab, the lane headers — **Human lane**, **Agent lane** |
| raul's group headings | **Ideas**, **Small tasks** — derived from the kind |
| The window title | *coding-crew* |
| talita's help | `talita — the coding-crew CLI` |
| The state words | shown as stored: `code-review`, `needs-human`, `done` |
| The id prefixes | shown as stored: `TSK01`, `ITM01`, `ACCEPT-01` |

Display strings are not persisted. State words and ids are persisted **and**
shown unchanged, so there is one word per state and one spelling per id.

## The alternatives, and why they lost

| Option | Lost because |
|---|---|
| Calling the CLI "the CLI tool" and the TUIs "the TUIs" | three surfaces with no names of their own; the human has no word for the work they read or the flow they govern, and the agent has none for the tool it writes. All three are named now: **talita**, **raul** and **hugo** |
| Naming the CLI after the lane alone, and raul after a role | `talita` already says what the tool does — *Task Administration* over the task's *Lifecycle*, with *Interaction* for the conversation — and `raul` says what the human does with the work — *Review, Assess, Understand & Learn*; neither is a job. `hugo` names governance, and a role is not a surface either. Naming a surface by role would put a job where a surface belongs |
| Splitting tasks and smaller tasks into two folders | raul shows them in one backlog tab; a split on disk is a split a reader has to learn for no gain |
| Giving a smaller task a light path with no review gate | work that closes with no proof — the hole this project exists to avoid |
| Folding the kind into the task instead of a separate artifact | an idea, a bug and a task are not the same shape; folding them means either a task with empty fields or a second artifact wearing the task's name |
| Storing the lanes | a stored lane can disagree with the status it was derived from. The lanes are views |
| Giving the human a role | humans carry no role. The roles are the jobs agents do; a human is an actor of kind `human` |
