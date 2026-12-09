# 0027. The multiplexer — herdr or rex, behind hugo's mux verbs

- **Status:** ✅ accepted
- **Date:** 2026-12-09
- **Deciders:** coding-crew (the human, 2026-12-09)

## Context

The crew runs only under herdr. hugo's `Launcher` (`crates/hugo/src/launch.rs`)
has one implementation, herdr; `s` says "start needs herdr" anywhere else. The
orchestrator skill calls herdr directly, about 45 lines: `agent list`, `get`,
`start`, `prompt`, `tab create`, `tab close`, and the native-id check. core's
agent-name rule is herdr's (`HERDR_NAME_MAX`), and each harness names its herdr
agent kind.

rex is a second multiplexer with what the crew needs:

| need | herdr | rex |
|---|---|---|
| hosted | `HERDR_ENV=1`, `HERDR_WORKSPACE_ID` | `REX_BLOCK`, `rex whoami` |
| a labelled tab, cwd, env | `tab create` | `rex window new <label> -c <dir> --env … --focus=false` |
| start an agent | `agent start --kind` | `rex run` / `window new -- <harness args>` |
| an agent by name | `agent list`, `agent get` | block labels, `target.resolve` |
| state | herdr's hooks | `program_status` (OSC 7501): Claude Code and opencode report it unaided |
| native id | `agent_session.value` | `program_resume_records` (OSC 7577): `claude --resume <id>` |
| prompt | `agent prompt --wait --until` | `rex send`, `send-key enter`, then the state |
| alive | `agent get` | `block call process` (`last_exit`) |
| close | `tab close` | `window close` |

## Decision

1. **A mux is herdr or rex.** hugo's configuration holds
   `[mux] kind = "auto" | "herdr" | "rex"`, default `auto`, shown as a sidebar
   row. `auto` takes the one that hosts hugo: `REX_BLOCK` set is rex,
   `HERDR_ENV=1` is herdr. Both set, or neither, under `auto`: `s` refuses and
   names the setting. A kind that does not host hugo: `s` refuses and says so.
2. **hugo owns the mux verbs.** The skill calls `hugo mux <verb>` and never
   names herdr or rex. The verbs answer in JSON with codes, as talita does
   (ADR 0014):
   - `hugo mux check`: the mux, and whether it hosts the caller.
   - `hugo mux tab open --label <l> --cwd <dir> [--env K=V]…`: the tab and its pane.
   - `hugo mux agent start <name> --harness <h> --pane <p> -- <args>`.
   - `hugo mux agent list`, `hugo mux agent get <name>`: name, pane, state
     (`working`, `blocked`, `idle`, `gone`) and native id, or none.
   - `hugo mux agent prompt <name> <text> --until working|blocked --timeout <ms>`.
   - `hugo mux tab close <tab>`.
3. **One mux per run.** hugo puts the chosen kind in the orchestrator's tab as
   `HUGO_MUX`; the verbs read it, so a setting changed mid-run does not move
   the run.
4. **One name rule.** An agent name is `[a-z][a-z0-9_-]{0,31}`, which both take.
   core's constant becomes `AGENT_NAME_MAX`. On rex the name is the block's
   label, and `agent start` refuses a label the session already holds.
5. **State and native id are the mux's.** herdr reads its own; rex reads
   `program_status` and the chosen `program_resume_records` entry. A harness
   whose mux reports no id keeps today's rule: start, read it after, and note
   its absence.
6. **The seams hold.** hugo still writes nothing under `coding-crew/`; talita
   never runs a mux.

## Consequences

### Positive

- One orchestrator skill for both muxes; the mux is tested in hugo, against a
  fake herdr and a fake rex.
- A third mux is a backend, not a skill rewrite.

### Negative

- hugo gains an agent-facing command surface beside `--native-id`.
- rex has no atomic prompt: `agent prompt` sends, presses enter and confirms by
  state, so a prompt into a busy agent is the verb's to refuse.
- `HERDR_NAME_MAX` and the harness kinds are renamed in core.

### Open, to verify before the rex backend

- rex reports `working` and `blocked` while an agent runs, not only `idle`.
- opencode reports a resume record once its first prompt opens a session.
- A long prompt arrives whole through `rex send`.

### Follow-up

- The global `herdr-crew` and `claude-crew` skills live outside this repo and
  are not changed.
