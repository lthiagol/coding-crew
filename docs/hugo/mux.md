# hugo's mux verbs

`hugo mux <verb>` is how the orchestrator's skill talks to the multiplexer the
run is in. The skill names neither herdr nor rex: hugo owns the verbs
([ADR 0027](../decisions/0027-the-multiplexer.md), decision 2), and a third mux
is a backend, not a skill rewrite.

The verbs are an agent's, not the human's: each prints one JSON object on
stdout, in talita's envelope ([ADR 0014](../decisions/0014-output-and-errors.md)),
for an answer and for a refusal alike, and exits with the class of its answer.
stderr carries nothing; no terminal is set up and no configuration is read.

```json
{ "ok": true, "command": "mux agent get",
  "data": { "agent": { "name": "builder", "pane": "w1:p9",
                       "state": "working", "native": "ses_1" } },
  "wrote": [], "journal": [] }
```

```json
{ "ok": false, "command": "mux agent get",
  "error": { "code": "agent.not_found",
             "message": "herdr names no agent builder",
             "remedy": "hugo mux agent list" } }
```

`wrote` and `journal` are always empty: a mux verb reads, and hugo writes
nothing under `coding-crew/`.

## Which mux answers

`HUGO_MUX` names the mux: hugo puts the kind it chose in the orchestrator's
tab, so a setting changed mid-run does not move the run (decision 3). With
`HUGO_MUX` unset the verbs use the mux hosting the caller, as `auto` picks it
(decision 1): `REX_BLOCK` set is rex, `HERDR_ENV=1` is herdr. An empty
`HUGO_MUX` is unset.

## The verbs

| verb | arguments | `data` |
|---|---|---|
| `hugo mux check` | none | `{ "mux": "herdr", "hosted": true, "pane": "w1:p2", "tab": "w1:t3" }` — the mux the verbs talk to, whether it hosts the caller, the caller's own pane, `null` when the mux names none, and the tab that holds it, in the form `tab close` takes, `null` when the mux cannot say. herdr names the pane `HERDR_PANE_ID` and reads the tab from `herdr pane get <pane>`, at `result.pane.tab_id`; rex names the pane `REX_BLOCK` and reads the tab from `rex block ls --json`. A pane id is not a tab id, so the tab is read, never derived |
| `hugo mux tab open` | `--label <l>` and `--cwd <dir>`, which it must have, and `--env K=V` for each pair | `{ "tab": "w1:t3", "pane": "w1:p9" }` — the tab, and the pane an agent starts in |
| `hugo mux agent start <name>` | `<name>`: the name the mux starts the agent under; `--harness claude\|opencode\|pi`; `--pane <p>`: the pane `tab open` answered; `--agent <a>`, optional: the harness's own agent the start is to land on (opencode's `default_agent`); `-- <args>`: the arguments that start the agent in its harness | `{ "name": "builder", "pane": "w1:p9", "harness": "opencode" }` |
| `hugo mux agent list` | none | `{ "agents": [ … ] }` — every agent the mux names, in the mux's own order; an agent it cannot name is not listed, because hugo addresses agents by name |
| `hugo mux agent get <name>` | `<name>`: the agent's name in the mux | `{ "agent": { … } }` — the agent the mux names |
| `hugo mux agent prompt <name> <text>` | `<name>`: the agent's name in the mux; `<text>`: the prompt, as one word; `--until working\|blocked\|idle` for each state that answers, which it must have; `--timeout <ms>`: how long it waits for one | `{ "name": "builder", "state": "working" }` — the agent prompted, and the state it was seen in |
| `hugo mux tab close <tab>` | `<tab>`: the tab's id, as `tab open` answered it; an id that starts with `-` is refused with `usage.invalid`, before a mux is chosen, so nothing reaches it | `{ "tab": "w1:t3", "closed": true }` |

A flag is `--flag <value>`, in any order, and a flag given twice takes its last
value. In `agent start` the name comes first, and everything after `--` is the
harness's own arguments, which the mux passes on as they stand; without `--`
there are none. `--harness` names a harness, and the mux starts it as its own
kind for that harness. In `agent prompt` the name and then the text come first,
and each `--until` names one more state that answers the call.

`hugo mux agent start` checks the name before it starts anything: a name the
mux already holds is refused with `agent.name_taken`. A mux that cannot say
whether the name is taken is not asked to start a second agent by that name —
that is `internal`, like any mux call that fails.

On rex, an opencode start answers only once opencode's footer names the agent
`--agent` gives, on any platform; without the flag, the agent
`OPENCODE_CONFIG_CONTENT` makes its default, read from the pane process's
environment (`/proc`). opencode draws its built-in `build` agent first and loads the
configuration seconds later, so a prompt sent in between ran on `build`
(TSK131). An agent still other than the configured one after 30 s is
`internal`, and the message names both. With neither (no flag, no `/proc`), the
wait covers only the first footer, which may still show `build`. herdr accepts
`--agent` and ignores it: its own start waits for the agent.

`hugo mux agent prompt` sends the prompt and answers once the agent is seen in
a state `--until` names; it follows the rules hugo's own orchestrator prompt
follows:

- A prompt the mux rejected before it sent any input never reached the agent:
  it is refused with `agent.blocked` and is not sent again, whatever state the
  agent is in.
- A prompt the mux would not send because the agent is already working is
  refused with `agent.busy`, and nothing is sent: the caller waits for the
  agent to finish, and prompts it then.
- A prompt the mux typed into the pane and could not submit stands there: it is
  refused with `internal`, and is not sent again — that would leave the text in
  the pane twice. The message is the mux's own, and names the text typed.
- A prompt the mux did not take leaves the agent idle: it is sent once more,
  while the verb's budget lasts. A first wait that spent all of `--timeout`
  leaves no time to watch a resend in: the verb answers `prompt.timeout`, not
  a prompt that goes twice and is never watched. Sending again while the
  agent is not idle would queue the prompt twice, and a call that names
  `idle` is never sent again — idle is what it waits for.
- A prompt the mux took was seen in a state `--until` names while the mux
  watched. The verb answers it with the state a later read shows, or — the
  agent having already left it, its turn short — with the first state
  `--until` names: the mux says it saw one of them, not which. Either way it
  is not `prompt.timeout`: the prompt was delivered and ran, and the caller
  would only send the work twice.
- No state `--until` names within `--timeout` milliseconds is `prompt.timeout`.
  An agent that is gone reaches no named state, so the verb does not wait for
  it. `--timeout 0` is one look at the agent.
- `--until idle` answers once the agent is seen idle *after* the send, so a
  prompt that never makes the agent work is confirmed instead of timing out:
  `hugo mux agent prompt <reviewer> /clear --until idle --timeout 5000`. Idle
  counts only once the prompt went in — the mux's own reading of the agent
  before it sends anything answers nothing — so an agent left idle by a prompt
  the mux did not take is not an answer: that is `prompt.timeout`, and such a
  prompt is never sent again. On herdr the prompt is submitted without herdr's
  own wait, which answers only once it has seen the agent working or blocked
  and would stall on a prompt that reaches neither; hugo reads the agent
  itself, every 100 ms, until a state `--until` names is seen.

An agent the mux does not know is `agent.not_found`, as it is for `agent get`.
A mux that cannot say what the agent is doing is `internal`.

The mux's own prompt call takes the verb's `--timeout` as the deadline for the
whole call, before it reads the agent or types anything: what it waits for a
named state afterwards is what is left of that deadline, and at least one look
at the agent. Each mux call it makes is bounded on its own, so a mux that
answers slowly can still carry the call past `--timeout`; what the verb adds is
its own reading of the agent until one of the named states answers.

A tab the mux opened and then failed to answer for is left open. The
`internal` refusal names it — `tab w1:t3 is open: …` — and its remedy is
`hugo mux tab close w1:t3`.

A verb's words are read before a mux is chosen, so a call that names no call is
refused as one wherever it runs. A flag the verb does not take, a flag with no
value, a missing `--label`, `--cwd`, `--harness`, `--pane`, `--until` or
`--timeout`, and a word where none belongs are `usage.invalid`. An empty label,
folder, name, text or pane, an `--env` word that is not `K=V`, a `--until` that
is not `working`, `blocked` or `idle`, a `--timeout` that is not milliseconds
and a harness hugo does not know are `input.invalid`.

An agent is `{ "name", "pane", "state", "native" }`:

| field | what |
|---|---|
| `name` | the name the mux knows the agent by |
| `pane` | the pane it runs in |
| `state` | `working`, `blocked`, `idle` or `gone`; `null` when the mux says nothing hugo knows |
| `native` | the harness's own session id; `null` when the mux reports none. An empty value is none |

`gone` is the agent not being there: herdr names no agent by that name, rex's
pane is closed or its process has exited. It is never a turn that finished. An
agent the mux does not know is not `gone` — `hugo mux agent get <name>` refuses
it with `agent.not_found`. herdr's `done` is the agent's turn ended, waiting
for input, and reads `idle`, as rex's own `done` does.

## The rex backend

In rex a tab is a *window* and a pane a *block*. `REX_BLOCK` names the
caller's block, and the session that holds it is the one the verbs act in.
How each verb maps:

| verb | what rex runs |
|---|---|
| `check` | `rex block ls --json`, for the window the caller's block stands in — the caller's tab; the pane is `REX_BLOCK`, named without a call |
| `tab open` | `rex window new <label> -c <dir> --env K=V … --focus=false --json`, which answers `.window_id` — the tab — and `.block_ids[0]` — its pane |
| `agent start` | the name check below, then `rex block ls --json` for the window the tab's block stands in, `rex api call -s <REX_BLOCK> session.set_block_label` to label that block with the agent's name, `rex api call -s <REX_BLOCK> session.set_window_label` to mark its window with `hugo:<name>`, `rex send -b <pane> '<program> <args…>'` to type the harness's line into the pane's shell, and `rex send-key -b <pane> enter` to run it |
| `agent list` | `rex block ls --json` and `rex window ls --json`, then on each block hugo marked as an agent `rex block call -b <block> process`, `rex block call -b <block> program_resume_records` and — for a pane whose process runs — `rex block call -b <block> program_status`, then `rex capture -b <block>` for a status `working` |
| `agent get` | the name check's `target.resolve`, then the pinned block's calls, as the list reads them |
| `agent prompt` | the pinned block's state, then — for an agent free to take it — `rex send -b <block> -- '<text>'` to type the text whole, `rex send-key -b <block> enter` to run it, and the block's state again until one `--until` names is seen |
| `tab close` | `rex window close <tab>` |

The name check asks rex whether the session already holds the name:
`rex api call -s <REX_BLOCK> target.resolve` with
`{"kinds":["block"],"queries":["<name>"],"scope":{"session":"<REX_BLOCK>"}}` —
the caller's block names the session both to attach to and to search, so a
label another session holds is not this one's. A name that resolves to one
block, or matches several, is taken: hugo addresses agents by name, so a
name rex cannot pin to one thing is not free. An `agent get` for a name that
matches several is refused with `internal`, for the same reason: the name
pins no one agent to read.

Reading an agent is reading its block. The pane's own process is asked
first: `process`'s `last_exit` set is the agent `gone` — the pane's program
has exited — and its status needs no reading. The resume records are asked
next, for a gone agent too: they outlive the program they resume, so the
native id is still the agent's, and it is the chosen record's — the id
after `--resume` in its command, as claude reports it. A harness that
reports no record — opencode, as the probe on TSK92 found — has no native
id from rex, and the id hugo minted for it is its native id (decision 5).
Its `program_status` id is not the session opencode runs under: on 2026-12-12
it differed from the minted `--session` id, and only while the agent worked, so
hugo never reads it as a native id. For a pane whose
process runs, the state is the root `program_status` record's: `working`,
`blocked` or `idle`, and `done` — claude's turn ended, waiting for input —
reads as `idle`, as the orchestrator's dead-agent rule treats the two alike. Any
other status hugo does not know is no state at all, not `gone`: gone is the
pane's process exited, not a turn. A `working` status is weighed against the
pane (TSK132): opencode's status stayed `working` for 50 minutes after its turn
ended, with a background shell of its own still running, so for a pane that
runs opencode (a resume record's `program`, or the foreground process's name)
hugo reads the screen (`rex capture -b <block>`), and an opencode prompt box
with no line below it holding `interrupt` — `esc interrupt`, or `esc again to
interrupt` after one esc, shown only while a turn runs — reads `idle`. Another
program's pane, or a screen that cannot be read or is not opencode's, leaves
`working`.
A block rex answers "not found" for between
the calls has gone missing: the agent is `gone`, and `agent get` for a name the
resolve matches to nothing says the same, as an agent the mux does not
know.

The label goes on the block before the harness's line is typed, so a failure
leaves an empty pane, not a running agent hugo cannot address; the `internal`
message says what stands. The kind the verb passes names the harness, and rex
starts the harness's own program with the caller's args, typed as one line,
each arg a word the shell reads back as itself.

A block rex opened by itself is labelled by rex — `shell` — and the caller's
own pane stands among them, so a label alone says nothing about who named a
block. `agent start` therefore also marks the window the tab's block stands in,
with `hugo:<name>` — the agent's name, after `hugo:` — and `agent list` reads
`rex block ls --json` beside `rex window ls --json` and keeps only the blocks
whose window carries the mark for the name they are labelled with. A plain
block, a block hugo cannot name, and a block in a window marked for another
agent are not listed, and no call asks for them; a block rex holds in no window
cannot be marked, so `agent start` refuses it and starts nothing. The mark
replaces the window's label, and `agent get` and `agent prompt` still find an
agent by its name, through the block's own label.

rex has no atomic prompt, so `agent prompt` reads the agent before it types
anything: an agent that is `working` is refused with `agent.busy` — a prompt
typed now would queue behind the one it runs, and rex cannot put it behind —
and an agent `blocked` on a dialog is refused with `agent.blocked`, as herdr
refuses it: the prompt would be typed into the dialog. A name rex pins to no
block, and a pane whose program has exited, are not typed into either. For an
agent free to take it, the text goes in whole, as one argument after `--` — so
a prompt that opens with a dash is text — and enter runs it; the probe on
TSK92 found a 4 KB prompt arrives whole through `rex send`. Enter is tried
three times, a rex call that fails for a moment giving way: an enter that never
went leaves the text standing in the pane, so the backend answers that the
prompt is typed — naming the text — and the verb refuses it with `internal`
rather than send it again. A send that failed typed nothing, and is a prompt
the mux did not take. The prompt is otherwise confirmed by state: the backend
reads the block again, every 100 ms, until it is seen in a state `--until`
names, or the verb's `--timeout` runs out — the deadline is taken when the call
begins, so the wait after the typing is what is left of it, and at least one
look at the agent. A read of the block that fails once the prompt went in says
nothing about the agent — rex failing to say for a moment — so the block is
read again until the deadline, and the timeout is answered there, naming the
read that failed: a prompt that is typed and entered is never answered as not
taken on a read that failed, which the verb would send again. Every state
`--until` names counts from the read after the typing, and only from there:
`idle` among them confirms a prompt that never makes the agent work, and the
read before anything was typed answers nothing.

`HUGO_MUX=rex` outside rex: `check` answers hosted false, no pane and no tab;
`tab open`, `agent start`, `agent list`, `agent get` and `agent prompt` refuse
with `internal` — without `REX_BLOCK` hugo cannot say which rex session to act
in — and `tab close` hands the tab's own id to rex.

## Codes and exit codes

| exit | code | when | remedy |
|---:|---|---|---|
| 0 | — | the verb answered | — |
| 1 | `internal` | the mux call failed; the message is the mux's own words. A prompt typed into the pane that could not be submitted is this too, and is not sent again. A tab opened before the failure is named, and `hugo mux tab close <tab>` closes it | `hugo mux check` |
| 2 | `usage.invalid` | the words name no verb | `hugo mux check`, `hugo mux tab open`, `hugo mux agent start`, `hugo mux agent list`, `hugo mux agent get <name>`, `hugo mux agent prompt <name> <text>` or `hugo mux tab close <tab>` |
| 2 | `usage.invalid` | a verb's words are not its arguments | `hugo --help` |
| 2 | `input.invalid` | `HUGO_MUX` names something that is not a mux, or both muxes host the caller and `HUGO_MUX` names neither | set `HUGO_MUX` to the mux the run uses |
| 2 | `input.invalid` | `--harness` names no harness, `--env` is not `K=V`, `--until` is not `working`, `blocked` or `idle`, `--timeout` is not milliseconds, or a label, folder, name, text or pane is empty | `hugo --help` |
| 3 | `mux.absent` | no mux hosts the caller and `HUGO_MUX` names none | run the verbs from a tab hugo opened, or set `HUGO_MUX=herdr` |
| 3 | `agent.not_found` | the mux names no such agent | `hugo mux agent list` |
| 4 | `agent.name_taken` | the mux already names an agent by that name | `hugo mux agent get <name>` |
| 4 | `agent.blocked` | the mux rejected the prompt before it sent any input: the agent is blocked on a dialog | `hugo mux agent get <name>` |
| 4 | `agent.busy` | the mux would not prompt an agent that is already working, and sent nothing | `hugo mux agent get <name>` |
| 4 | `prompt.timeout` | no state `--until` names was reached within `--timeout` | `hugo mux agent get <name>` |

A remedy never names the call that was just refused.

## What is not here yet

The rex backend hosts the caller, opens tabs, starts, lists and reads named
agents, prompts them and closes tabs. The `[mux]` kind in the configuration,
and `s` starting the orchestrator through the chosen mux, follow
([ADR 0027](../decisions/0027-the-multiplexer.md), decisions 1 and 2).
