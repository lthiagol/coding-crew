# The audit mode

The audit is a **mode of the main pane**: `h` draws it in place of the flow's
blocks, within the same sidebar and the same main pane, and `h` (or `esc`)
gives the flow back. It is not a tab, and the sidebar stays where it is: the
configuration is still governed from it.

The audit answers the question a run leaves behind: *who worked, in which
transcript, and how do I open it again?*

## What it lists

The list is **past runs from the journal**, the newest run first. A run is one
run tag, as the orchestrator's naming rule forms it
([orchestrator.md § Names](orchestrator.md#names)): a builder's actor is
`<tag>-b-<tsk>-<k>`, a reviewer's `<tag>-r`, and the orchestrator's own session
carries the tag in its last six characters.

An act the orchestrator's identity writes keeps no tag of its own — `--as
orchestrator --role reviewer`, the 2- and 1-agent crews' review — so its
session's own tag names no run. It joins the run it acted for, read from the
task's record (`talita task show <task>`, ADR
[0021](../decisions/0021-the-sessions-map.md)): the orchestrator's own session,
or a tagged builder or reviewer of that task, names the run, and the act joins
the latest such run that began before it. Only when the task names no run — no
orchestrator session and no tagged agent, as an old record may — is the act its
own run, tagged by its session; the journal holds nothing to place it by.

Each run expands to its agents: the sessions that wrote for the run and carry a
harness session id. A session with no harness id has no transcript to open, and
is no agent of the audit. The agents are listed in the crew's role order — the
orchestrator, the builder, the reviewer — then by task and session.

```text
past runs, newest first
▌▾ run enk2ab · 3 agents · 2026-12-12
   orchestrator  TSK15  claude
   claude-opus-5-5 · 2f0c1111-2222-4333-8444-555566667777
   builder  TSK15  opencode
   opencode-go/deepseek-v4.1-flash · ses_alpha
   reviewer  TSK15  pi
   minimax/MiniMax-M3 · pi-probe-1
 ▸ run m92c1e · 1 agent · 2026-12-11
```

A run's row says its tag, its agents' count and the day of its last write. An
agent takes **two lines**: its role, task and harness, then its model and the
harness's own session id. The newest run opens the first time the list answers,
so the audit opens on a run's agents rather than on a list of tags.

At the audit's 68 columns (the 100-column window) a long model or id is cut
with `…`; the pane cuts a line, never wraps it. The session id is the task's
record, not the row's text: the resume key takes the whole one from
`task show`.

## The data

The runs are **talita's**, never the work folder's:

| what | call | gives |
|---|---|---|
| the runs and their agents | `talita journal show` | each event's role, task, harness, model, session and native id |
| the run a tagless act joins | `talita task show <task>` | the task's sessions map: its orchestrator's session, or a tagged builder's or reviewer's actor (ADR [0021](../decisions/0021-the-sessions-map.md)); read once and kept |
| the session the cursor resumes | `talita task show <task>` | the task's record of the session (ADR [0021](../decisions/0021-the-sessions-map.md)): its actor, harness and native id |

The runs are read **beside the window**, as the catalogue and the resume are:
no key waits on talita, and the last answer stands until the new one arrives.
The journal is asked again at most every two seconds while the audit is open, as
the queue is, and a task's record is read once and kept, so a refresh asks
talita for the journal alone. A task talita cannot answer is asked again at the
next refresh: its tagless acts keep their own tag, and the list still draws.
Before talita answers, the pane names the read in flight: `talita cannot list
the runs` and `talita journal show: the read is in flight`. A refusal is not the
empty state: the pane says `talita cannot list the runs` and talita's reason,
as it names a failed read elsewhere. A journal that names no run with a harness
id says `no run is recorded`.

Before a session is opened, its task is read: the tab opens only for a session
the task's map records, and the map's native id is the one the resume command
takes. A session the task does not name is not opened, and the note says so.

## The keys

| key | does |
|---|---|
| `↑ k` and `↓ j` | move the cursor over the runs and the agents of the runs opened |
| `enter` | open or close the run under the cursor; an agent's row is its run's |
| `o` | resume the session under the cursor, in a tab |
| `h` and `esc` | give the flow back |
| `?` | the keys |
| `q` | quit; `ctrl-c` quits too |

The footer names `enter` only on a run's row, and `o` only on an agent's row,
with `h flow` after them. Nothing else in the window acts while the audit has
the pane: the configuration's keys are not read.

The cursor's row leads the pane, and the rows after it follow. A list longer
than the pane keeps its head at the cursor and closes with a dim line that
counts what it does not show: `↓ 12 more` below, `↑ 3 more` above when the
cursor has moved past the first rows. A pane too short even for one row draws
that row's first lines, cut.

## The resume key

`o` opens a tab for the session and starts its harness on the resume command
the harness table holds. The command is the table's entry, never hugo's:

| harness | resumes with |
|---|---|
| `claude` | `--resume <id>` |
| `opencode` | `-s <id>` |
| `pi` | `--session <id>` |

A harness added to the table later resumes with no change here. The tab is
opened with `hugo mux tab open --label resume-<actor> --cwd <project>`, through
the mux **in force**: the session's `[mux] kind` choosing among the muxes that
host hugo, the same rule `s` uses ([ADR 0027](../decisions/0027-the-multiplexer.md)).
The label is the actor's name under the muxes' name rule, so a human tells the
resumed tab from the agent's first one. The agent starts in the tab as its
harness kind, with the resume command, and hugo prompts nothing: the tab is the
human's.

The call runs beside the window, as `s` does, so no key waits on the mux. The
note says `opening the session…` while it runs, `session opened in tab <id>`
when it answers, and `the session did not open: <reason>` — the mux's first
line, cut as a failed start's is — when it fails. Outside both muxes, `o` says
`start needs herdr or rex`, as `s` does. A row with no resumable session under
the cursor says `pick an agent to resume`.

## Out of scope

raul does not show the sessions map, and the audit edits and deletes no
transcript: it opens one.
