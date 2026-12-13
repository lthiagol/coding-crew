# 0027. The multiplexer — herdr or rex, behind hugo's mux verbs

- **Status:** ✅ accepted
- **Date:** 2026-12-09
- **Deciders:** coding-crew (the human, 2026-12-09)
- **Amended:** 2026-12-10 (TSK109, the human's ruling on QST-01 on TSK92) — decision 5: a minted native id is authoritative for a harness started with a session flag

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
5. **State is the mux's; a minted native id is authoritative.** herdr reads its
   own state; rex reads `program_status`. For a harness started with a session
   flag (`claude --session-id`, `opencode --session`), the native id is the one
   hugo minted before the start. The mux's id — herdr's `agent_session.value`,
   rex's chosen `program_resume_records` entry — is compared with the minted id
   only when the mux reports one; an absent mux id never stops a run.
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

### Open points, settled by the rex probe (TSK92, 2026-12-10)

- rex reports `working` and `blocked` while an agent runs, not only `idle`:
  both harnesses were seen in both states.
- opencode reports no resume record: `program_resume_records` stayed empty
  through all three prompts, before and after, while claude reported one before
  its first prompt. An opencode agent's native id is the minted one (decision 5).
- A long prompt arrives whole through `rex send`: a 4096-character prompt
  carrying head, middle and tail markers showed all three in both agent panes.
- `program_status`'s id for an opencode pane is not the session opencode runs
  under: on 2026-12-12 it carried `ses_d8a476bdb7262a66`, and only while the
  agent worked, where the minted `--session` id — the one `opencode session
  list` shows — holds across the run. So the id `program_status` carries is not
  a native id, and hugo never reads it as one.

### Follow-up

- The global `herdr-crew` and `claude-crew` skills live outside this repo and
  are not changed.
