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
| `hugo mux agent list` | none | `{ "agents": [ … ] }` — every agent the mux names, in the mux's own order; an agent it cannot name is not listed, because hugo addresses agents by name |
| `hugo mux agent get <name>` | `<name>`: the agent's name in the mux | `{ "agent": { … } }` — the agent the mux names |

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
| 1 | `internal` | the mux call failed; the message is the mux's own words | `hugo mux check` |
| 2 | `usage.invalid` | the words name no verb | `hugo mux check`, `hugo mux agent list` or `hugo mux agent get <name>` |
| 2 | `input.invalid` | `HUGO_MUX` names something that is not a mux, or both muxes host the caller and `HUGO_MUX` names neither | set `HUGO_MUX` to the mux the run uses |
| 3 | `mux.absent` | no mux hosts the caller and `HUGO_MUX` names none | run the verbs from a tab hugo opened, or set `HUGO_MUX=herdr` |
| 3 | `agent.not_found` | the mux names no such agent | `hugo mux agent list` |
| 4 | `mux.unsupported` | the mux named is rex, which has no backend yet | run the orchestrator from a herdr tab, so `HUGO_MUX=herdr` |

A remedy never names the call that was just refused.

## What is not here yet

`hugo mux tab open`, `hugo mux agent start`, `hugo mux agent prompt` and
`hugo mux tab close` are the next verbs (ADR 0027, decision 2); the rex backend
follows them.
