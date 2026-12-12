# 0028. pi is the third harness

- **Status:** ✅ accepted
- **Date:** 2026-12-12
- **Deciders:** coding-crew (the human, 2026-12-12)
- **Amends:** [0023](0023-two-harnesses.md) — the table holds a third harness

## Context

[0023](0023-two-harnesses.md) holds the table at two: `claude` and `opencode`,
and nothing else is a harness. pi (pi-coding-agent, 1.8.0) is installed on this
machine and answers `pi --list-models`, so the crew can name it.

pi is its own kind of tool: its model list is a table of its own, its effort is
a thinking level, and it asks nothing before a tool call. The three answers the
table needs are therefore pi's own, not another harness's:

- where the models are listed, and how the listing reads;
- what the effort is, and which levels it takes;
- how a model, an effort and a session id become the arguments that start an
  agent in it.

ADR 0027 decision 5 says a minted native id is authoritative for a harness
started with a session flag, and asks what the mux reports for a new one. The
probe below answers it for pi.

## Decision

The harness table holds `claude`, `opencode` and `pi`.

- The binary is `pi` and the herdr kind is `pi`, as each harness names its own.
- The models come from `pi --list-models`: a table whose header names its
  columns — `provider`, `model`, `context`, `max-out`, `thinking`, `images` —
  with one model per row and the provider in the first column. The model's name
  is `provider/model`, the way pi's own `--model` takes it. The `thinking`
  column says whether the model thinks: one that does takes pi's levels, one
  that does not takes `off` alone.
- The effort is `--thinking`, and the levels are `off`, `minimal`, `low`,
  `medium`, `high`, `xhigh` and `max`.
- The start is unattended: `--approve` answers the question pi would ask about
  the working folder, so the agent begins on its own. The agent's prompt
  reaches it through the mux, as it does for the other two harnesses.
- The native id is given with `--session-id <id>`: pi opens the session with
  that id, or creates it. The id is the minted uuid alone.

**What rex reports for pi.** A probe on 2026-12-12 (rex 1.0.1, pi 1.8.0)
started pi in a throwaway rex block, as the crew starts it:

```sh
pi --model minimax/MiniMax-M3.1-Flash --thinking low --approve --session-id pi-probe-1
```

One prompt was sent into the pane, and the two calls were read each second:

| call | what it answered |
|---|---|
| `program_status` | `idle` at the start, `working` while pi worked, `done` when the turn ended |
| `program_resume_records` | `{"records":[]}` — pi reports no resume record |

So rex reads pi's status unaided, as it reads claude's and opencode's: pi's
`working` is a working agent and its `done` is an idle one, as hugo's rex
backend already reads them. No `blocked` was seen: pi asks nothing before a
tool call, so a pi agent of its own accord raises no dialog. pi reports no
resume record, so — like opencode, and by ADR 0027 decision 5 — the native id
is the one hugo minted, and it is pi's own.

## Consequences

### Positive

- A crew can run on pi: the picker offers it for every role, and its models,
  its thinking levels and its session id are the tool's own.
- The catalogue keeps one format per harness, and pi's format is a table: the
  header names the columns, so the rows are read by the names and not by their
  places.

### Negative

- The table is bigger, and the catalogue has one listing format more to keep.
- A configuration that names a harness the table does not hold is refused with
  three names now: `the harnesses are claude, opencode, pi`.
- pi's models are the machine's own: the list names the providers the machine
  is signed in to, so a model id is only as good as the provider that offers
  it.
- `--approve` trusts the working folder, so the folder's own pi skills,
  settings and extensions load for the crew's agents.

### Follow-up

- pi's login and provider setup are the machine's own, and out of scope here.
- A crew job on pi is not proven by this ADR: the probe ran pi itself, not a
  build job.
- Grok Build, dropped by ADR 0023, returns as its own task when herdr's
  detection and its session flag are checked.

## Alternatives considered

| Option | Lost because |
|---|---|
| pi in print mode (`--print`): the agent works on the prompt and exits | the crew prompts its agents after the start, and again every round: a one-shot agent is gone before the reviewer is asked |
| the prompt in the start args | the table knows a model and an effort, not a prompt; the prompt is the mux's to send |
| `--no-approve` instead of `--approve` | it is unattended too, but the folder's own pi skills and settings are then ignored, and the human's project is theirs to load |
