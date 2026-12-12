# 0023. Two harnesses — claude and opencode; the third is dropped

- **Status:** ✅ accepted
- **Date:** 2026-12-02
- **Deciders:** coding-crew (the human, 2026-12-02)
- **Amended:** 2026-12-12 (TSK05) — [0028](0028-pi-is-the-third-harness.md) adds pi as a third harness

## Context

The harness table held three tools: `claude`, `opencode` and `cursor-agent`.
The last is the one harness with no session flag. Its native id is unknown
until it starts, so hugo starts it with no id, reads the id from `herdr agent
get` afterwards, and the sessions map holds it empty. The 2026-12-02 audit of
TSK48 found that hole.

The tool has since been renamed Grok Build. Its herdr detection is unchecked,
and the human does not use it now.

## Decision

The harness table holds `claude` and `opencode`, and nothing else is a harness.

- Removed from `crates/core` (the table, the model listing, the catalogue) and
  from hugo's and raul's pickers, the skill text and the live docs.
- A configuration that names a harness the table does not hold is refused at
  load. The error names the harnesses that remain: `the harnesses are claude,
  opencode`.
- Grok Build returns as its own task when herdr's support for it is checked. It
  is then judged on its own: whether it has a session flag decides whether it
  needs the no-flag path.

[ADR 0028](0028-pi-is-the-third-harness.md) amends this: the table holds `pi`
as a third harness, and the error names the three that remain — `the harnesses
are claude, opencode, pi`.

## Consequences

### Positive

- Every harness the crew runs takes its session id on the command line, so the
  sessions map is never left empty for a harness.
- The table is smaller, and the catalogue has one listing format less to keep.

### Negative

- A machine whose files name the dropped harness no longer loads until the
  harness is changed in the file.
- The no-flag path stays in the code: the `Native` option, the skill's `native:
  no session flag` line and hugo's refusal of `--native-id` for such a harness.
  No harness in the table reaches it now. It is kept for Grok Build's return
  rather than deleted and rebuilt.

### Follow-up

- Grok Build as a harness, as its own task, once herdr's detection and its
  session flag are checked.

## Alternatives considered

| Option | Lost because |
|---|---|
| Keep it and read its id from herdr after the start | the id is unverified, and the human does not use the harness |
| Keep it, hidden behind a flag | dead code the tests must keep alive, for a harness nobody runs |
| Delete the no-flag path with it | the path is generic; a later harness with no flag would need it rebuilt |
