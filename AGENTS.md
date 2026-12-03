# AGENTS.md

Rules for agents working in this repository.

## Project

coding-crew is a task management tool for agents — a todo list with
superpowers.

- Three interfaces:
  - **talita** — the CLI tool. Agent-facing, not designed for humans.
    **T**ask **A**dministration, **L**ifecycle & **I**nteraction **T**erminal
    **A**pplication.
  - **raul** — the TUI for the work. Human-facing, for reviewing tasks and
    understanding the project's flow and status. **R**eview, **A**ssess,
    **U**nderstand & **L**earn.
  - **hugo** — the TUI for the flow. Human-facing, for configuring and
    governing the automation that runs the work. **H**uman-guided
    **U**nified **G**overnance **&** **O**rchestration.
- The seam between them is the data: raul reads the work folder, hugo reads
  the runtime. raul draws task content; hugo draws tasks only as items of a
  queue, each labelled with its title. Notes, intent and criteria stay raul's.
- In an interactive session the human and agent groom a task; once agreed, the
  agent calls talita to write it down.
- talita writes and manages tasks; raul shows them, and runs talita for the
  human to approve tasks and plan batches (ADR 0024); hugo governs the
  automation that acts on them.
- Tasks live in the managed project's own `coding-crew/` folder, alongside its
  code. No central store — each project keeps its own data.
- `coding-crew/` holds tasks, metadata, code review findings, and everything
  else the project uses to manage tasks.
- Never hand-edit files under `coding-crew/`. Use talita.
- This project dogfoods coding-crew: its tasks live in `coding-crew/`.

## Repo

- `crates/core` — shared model.
- `crates/engine` — vendored leaf markdown engine for raul's detail document.
- `crates/talita` — talita; package `coding-crew-talita`, binary `talita`.
  Off-limits until instructed.
- `coding-crew/` — this project's own data folder (dogfooding, 2026-11-29):
  tasks under `work/`, written only by talita. `coding-crew/flow/` holds the
  role configs `builder.json` and `reviewer.json`; they name the agent each
  role runs; the model lives in hugo's configuration (`[agents.<role>]`).
  See `docs/decisions/0011-flow-files.md`.
- `crates/raul` — raul; package `coding-crew-raul`, binary `raul`.
- `crates/hugo` — hugo; package `coding-crew-hugo`, binary `hugo`.
- `crates/theme` — the slots, presets and palettes both TUIs paint with.
- `mock-data/` — the fixtures, written only through `mock-data/generate.py`.
  If a finding needs data the mock data does not have, you may add or edit
  it: change the generator, regenerate with `python3 mock-data/generate.py`,
  and keep the tree reproducible — the generator must write the same bytes
  the committed fixtures hold.

```sh
make check
make raul
```

The gate is `make check`; `make ci` is an alias for it.

## Orchestration flow

- The build loop is the global skill `herdr-crew`
  (`~/.claude/skills/herdr-crew/SKILL.md`): an orchestrator briefs, fresh
  builders build, one reviewer reviews per unit, in herdr's `herdr-crew`
  workspace under the slug `cc`. `claude-crew` is its subagent sibling. Both
  work from talita: the tasks, items and batches in `coding-crew/`
  (`talita task list`, `item list`, `batch list`).
- `.orchestration.json` (prefix `cl`) belongs to the retired
  `orchestration-flow` skill; nothing reads it now.
- The project's flow files live with the project; `~/.config/coding-crew/`
  holds hugo's configuration alone. `docs/decisions/0011-flow-files.md` has
  the reasoning.

## Hugo

- hugo is the TUI for the flow. **One sidebar and one main pane, no tabs.**
- The sidebar configures the automation: the agents, the models, the harness,
  the review-round limit, and the order — the policy the flow follows.
- The main pane shows what is running: the crew, the current round, the
  budget, the findings.
- Its configuration lives under `~/.config/coding-crew/`, beside the
  project's other configuration.
- hugo's screens are designed in `docs/hugo/`.

## Upstream skills

- Four skills are used from upstream `github.com/mattpocock/skills`, pinned at
  commit `5beb35b040e3de97e54fa9e386d7e42d15c295c2`: `codebase-design`,
  `diagnosing-bugs`, `domain-modeling`, `writing-for-agents`.
- They are not installed on this machine now. This repository does not carry
  them.

## Communication

- Be concise. No verbosity in docs, code comments, commit messages, or replies.
- Prefer short, direct sentences. Skip filler, restating the request, and
  summarizing what you just did unless asked.
- Document only what a reader needs; omit obvious explanations.

## Clarification

- Avoid assumptions. If anything is unclear or a decision is needed, use the
  ask tool.
- When asking, always state your recommended option first.

## Git

- Commit messages use conventional commits: `feat:`, `fix:`, `docs:`,
  `chore:`, `refactor:`, `test:`.

## Rules of this file

- Do not edit `AGENTS.md` without explicit instruction.

## Task model

- Task structure, statuses, metadata, and lane definitions are designed in
  `docs/tasks/task-model.md`; roles in `docs/roles/roles.md`; raul's screens
  in `docs/tui/screens.md`; hugo's in `docs/hugo/`.
- Do not invent them ad hoc — follow the docs.
- The state of the work is talita's: tasks, items (the follow-ups) and
  batches (the run order) in `coding-crew/`. Read them before starting
  (`talita task list`, `item list`, `batch list`). Decisions are ADRs in
  `docs/decisions/`. `DONE.md` is the archive: what was built and how it got
  there; add a record when work closes. `TODO.md` and `docs/plan.md` are
  retired (2026-12-03); their record is in `DONE.md`.

## Naming

- The TUI for the work is called **raul**.
- The TUI for the flow is called **hugo**.
- The CLI tool is called **talita**.
- Use only the names defined here — `coding-crew` (project), `raul` (TUI for
  the work), `hugo` (TUI for the flow), `talita` (CLI tool). Do not invent
  aliases for the project, its crates, or its binaries without asking.
- A *lane* is the human lane or the agent lane, as the task model defines it.
  It is not a synonym for an interface.

## Scope

- Scope is the two TUIs: raul for the work, hugo for the flow. Do not write
  talita code until explicitly told.
- Work order: raul's screens and data flow first, then hugo's — the
  directives, then dropping the Autopilot tab from raul, then the shared
  theme crate, then hugo itself. **That order is done**: both TUIs are
  built, and hugo opens the herdr tab and starts the orchestrator. What is
  left, in order: the orchestrator's job — driving the loop rather than only
  starting it; talita, designed in `docs/talita/` with its core built
  (roadmap T1–T4), the CLI from T5 on waiting for the word; the writers of
  the journal and the runtime record, which talita is; and the follow-ups,
  kept as talita items.
- talita is written only when explicitly instructed — never automatically
  because raul looks finished or mature enough.
- `crates/core` stays editable; it is shared with raul and hugo.

## Lessons that still bind

- A builder never asks interactively: it decides within the docs, or writes
  the question in its report.
- A builder cannot `git checkout` under auto mode; a revert is the
  orchestrator's, after checking the diff holds only that round's work.
- Stage by name. Never `git add -A` or `git add .`.
- Run the gate in the foreground and read its real exit code: never through a
  pipe that hides it, never waiting with `pgrep -f "make check"` (it matches
  itself).
- Watch `/tmp`: the tests leak their temp folders (ITM06) and can exhaust its
  inodes.

