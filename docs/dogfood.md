# Dogfooding log

coding-crew runs on its own repository from the installed release (DF,
started 2026-11-29). One line per finding: where it showed, and where it went.
The sandbox runs before this are in `examples/DOGFOOD.md`.

| # | found | finding | went to |
|---|---|---|---|
| 1 | `talita project init` | the lock file `coding-crew/.talita.lock` was not ignored and got committed | GI `d6ab6d6`, v0.1.1 |
| 2 | hugo, fresh project | hugo's queue came only from `runtime.json`, which only the orchestrator writes after `s`: `tab` and `s` did nothing | HQ `e6fab65`, v0.1.1 |
| 3 | TSK01 run | the opencode builder edited code for ~13 min before claiming the task; it stayed `approved` | TSK06 |
| 4 | raul, TSK01 run | a task queued in a run but not yet claimed looks like any approved task | TSK10 |
| 5 | raul Path, hugo queue | an urgent task sorts last: nothing orders by priority | TSK07 |
| 6 | raul Tasks | the tab does not say which sort is in force | TSK08 |
| 7 | `talita task prioritize` | priority is frozen at approval; TSK05 could not be raised | TSK09 |
| 8 | homebrew skill | `sync.sh` cloned the taps over SSH, which this machine cannot | fixed: clones over HTTPS |
| 9 | `talita task list` | rows carry no priority, so a reader cannot order by it | noted in TSK07 |
| 10 | TSK01 run | the orchestrator's commit took the journal events of tasks created meanwhile, not their files | logged; harmless |
| 11 | TSK01 run | the orchestrator commits but never pushes; the human pushed | TSK11 |
| 12 | brew upgrade | the formula builds three times with one codegen unit and LTO: 6 minutes on 4 cores | the formula: one build on every core (pending the tap push); bottles are the human's |
| 13 | creating TSK10, TSK11 | every talita write re-stamps `runtime.json`'s `updated_at`, even a creator's while no run is live, so grooming dirties the tree | ruled intended (the human, 2026-11-30) |
| 14 | starting TSK06 | after a normal stop the orchestrator leaves its pane up, and hugo refuses `s` while herdr names it; the human closed the tab by hand | open: a task |
| 15 | promoting ITM01, ITM02 | `item promote` seeds ACCEPT-01 from the item's title with no verification, so `task groom` refuses until it is revised | open |
| 16 | folding the full review into TSK14 | approval freezes content and nothing sends an unstarted task back: a change found after approval needs cancel-and-recreate | TSK14 replaced by TSK33; TSK34 |
