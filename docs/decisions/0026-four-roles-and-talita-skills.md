# 0026. Four roles, one name each; talita serves the skills

- **Status:** ✅ accepted
- **Date:** 2026-12-04
- **Deciders:** coding-crew (the human, 2026-12-04)
- **Amends:** the role words of [0004](0004-lighter-gates.md) to [0025](0025-the-orchestrator-settles-the-last-round.md) wherever they name a role as a current rule. Each of those ADRs carries an **Amended by** line; the rules they state hold with the new words.

## Context

Two roles had two names. The grooming role was `creator` in the task model.
The builder was `runner` in task files and the journal, and `builder` in the
flow and the runtime record. ADR 0012 accepted both builder words on input and
kept each file's own. Every reader had to carry the mapping.

The skills had a second split. The four skills (planner, orchestrator, builder,
reviewer) were served by hugo, so an agent outside hugo had no path to its
skill, and hugo's `--skill` was a second command beside talita's.

## Decision

1. **Four roles, one name each.** `planner` (was `creator`), `orchestrator`,
   `builder` (was `runner`, with no alias) and `reviewer`. The command line
   takes these four and `human`. A stored file or flow configuration that
   still holds an old word is refused, with `talita project migrate` as the
   remedy.
2. **Skills by role come from talita.** `talita --skill <role>` prints the
   skill; the four skills live in `crates/talita/skills`. hugo has no
   `--skill`: it starts the orchestrator with `talita --skill orchestrator`, and
   refuses to start when `talita` is not on PATH.

### The migration

`talita project migrate` renames the stored role values, `creator` → `planner`
and `runner` → `builder`, in the task, item and batch files, the batches and
the runtime record, and in the `order` and `agents` roles of the configuration,
with comments kept. It runs under the store lock, changes nothing on a second
run, and writes no journal event. Actor ids, `by`, `author`, session ids and the
journal stay as written.

## Consequences

### Positive

- One word per role in the files, the flow, the docs and the command line.
- Each skill is reached the same way, from talita, whatever hugo is doing.

### Negative

- Stored files and configurations need one `talita project migrate` run.
- Session ids and journal `by` values written before the change keep the old
  words. They are records; the migration does not rewrite them.
- The theme keys `role.runner` and the icon key `role_runner` keep the old word.
  They are keys in users' theme files, not role words.

### Follow-up

- ADRs before 0026, `DONE.md` and released `CHANGELOG.md` sections keep their
  old words; they are the record.
- The environment name `HUGO_CREW` is unchanged.
