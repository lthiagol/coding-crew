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
| `hugo mux check` | none | `{ "mux": "herdr", "hosted": true }` — the mux the verbs talk to, and whether it hosts the caller |
| `hugo mux tab open` | `--label <l>` and `--cwd <dir>`, which it must have, and `--env K=V` for each pair | `{ "tab": "w1:t3", "pane": "w1:p9" }` — the tab, and the pane an agent starts in |
| `hugo mux agent start <name>` | `<name>`: the name the mux starts the agent under; `--harness claude\|opencode`; `--pane <p>`: the pane `tab open` answered; `-- <args>`: the arguments that start the agent in its harness | `{ "name": "builder", "pane": "w1:p9", "harness": "opencode" }` |
| `hugo mux agent list` | none | `{ "agents": [ … ] }` — every agent the mux names, in the mux's own order; an agent it cannot name is not listed, because hugo addresses agents by name |
| `hugo mux agent get <name>` | `<name>`: the agent's name in the mux | `{ "agent": { … } }` — the agent the mux names |
| `hugo mux tab close <tab>` | `<tab>`: the tab's id, as `tab open` answered it | `{ "tab": "w1:t3", "closed": true }` |

A flag is `--flag <value>`, in any order, and a flag given twice takes its last
value. In `agent start` the name comes first, and everything after `--` is the
harness's own arguments, which the mux passes on as they stand; without `--`
there are none. `--harness` names a harness, and the mux starts it as its own
kind for that harness.

`hugo mux agent start` checks the name before it starts anything: a name the
mux already holds is refused with `agent.name_taken`. A mux that cannot say
whether the name is taken is not asked to start a second agent by that name —
that is `internal`, like any mux call that fails.

A tab the mux opened and then failed to answer for is left open. The
`internal` refusal names it — `tab w1:t3 is open: …` — and its remedy is
`hugo mux tab close w1:t3`.

A verb's words are read before a mux is chosen, so a call that names no call is
refused as one wherever it runs. A flag the verb does not take, a flag with no
value, a missing `--label`, `--cwd`, `--harness` or `--pane`, and a word where
none belongs are `usage.invalid`. An empty label, folder, name or pane, an
`--env` word that is not `K=V` and a harness hugo does not know are
`input.invalid`.

An agent is `{ "name", "pane", "state", "native" }`:

| field | what |
|---|---|
| `name` | the name the mux knows the agent by |
| `pane` | the pane it runs in |
| `state` | `working`, `blocked`, `idle` or `gone`; `null` when the mux says nothing hugo knows |
| `native` | the harness's own session id; `null` when the mux reports none. An empty value is none |

`gone` is the agent finished: it still has its pane. An agent the mux does not
know is not `gone` — `hugo mux agent get <name>` refuses it with
`agent.not_found`.

## Codes and exit codes

| exit | code | when | remedy |
|---:|---|---|---|
| 0 | — | the verb answered | — |
| 1 | `internal` | the mux call failed; the message is the mux's own words. A tab opened before the failure is named, and `hugo mux tab close <tab>` closes it | `hugo mux check` |
| 2 | `usage.invalid` | the words name no verb | `hugo mux check`, `hugo mux tab open`, `hugo mux agent start`, `hugo mux agent list`, `hugo mux agent get <name>` or `hugo mux tab close <tab>` |
| 2 | `usage.invalid` | a verb's words are not its arguments | `hugo --help` |
| 2 | `input.invalid` | `HUGO_MUX` names something that is not a mux, or both muxes host the caller and `HUGO_MUX` names neither | set `HUGO_MUX` to the mux the run uses |
| 2 | `input.invalid` | `--harness` names no harness, `--env` is not `K=V`, or a label, folder, name or pane is empty | `hugo --help` |
| 3 | `mux.absent` | no mux hosts the caller and `HUGO_MUX` names none | run the verbs from a tab hugo opened, or set `HUGO_MUX=herdr` |
| 3 | `agent.not_found` | the mux names no such agent | `hugo mux agent list` |
| 4 | `mux.unsupported` | the mux named is rex, which has no backend yet | run the orchestrator from a herdr tab, so `HUGO_MUX=herdr` |
| 4 | `agent.name_taken` | the mux already names an agent by that name | `hugo mux agent get <name>` |

A remedy never names the call that was just refused.

## What is not here yet

`hugo mux agent prompt` is the next verb (ADR 0027, decision 2); the rex backend
follows it.
