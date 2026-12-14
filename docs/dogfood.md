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
| 17 | run b4ilrr (TSK19, 20, 22) | TSK20 was claimed under the literal session `…-REPLACE`; talita accepted it | TSK41 |
| 18 | TSK19 run | a self round said changes-needed with no findings, and finish went through | TSK42 |
| 19 | TSK19 run | a README commit outside the run broke the gate; the orchestrator asked, then committed a duplicate repair | TSK43 (the human: repair if trivial, hold if serious) |
| 20 | every run | the orchestrator waits on a capped polling loop; a build longer than the cap leaves it idle with nothing to wake it | TSK44 |
| 21 | raul screenshots | Tasks shows cancelled tasks as approved; Path files a dependency wait under BLOCKED | TSK45 |
| 22 | hugo queue | a task that depends on another queued task (TSK21 on TSK20) cannot be marked | TSK46 |
| 23 | herdr | a just-started agent loses its name for a moment (`gone`, then back), so watchers by name see false exits | logged; herdr |
| 24 | TSK20, TSK22 reviews | reviewers end their turn with `make check` in a background shell, or write their round file before filing it | TSK21 |
| 25 | TSK48 review | a failed `jq` capture in the draft would make the session the literal `null`, and talita would claim under it (repeats DF 17) | TSK48 (`7cdfd75`): captures use `jq -er` and stop the block |
| 26 | TSK46 review | the draft's stop rule would never stop: a task waiting on a skipped dependency would keep the run waiting forever (high) | TSK46 (`db2ea0d`) |
| 27 | hugo queue | hugo ran one `talita task show` per candidate task, held down by a 30 s cache, because `task list` carried no priority or `depends_on` | TSK51 (`aeb54e7`) |
| 28 | grooming TSK47-50 | criteria written as prose ('read both', 'make check green') are not commands: `evidence run` exits non-zero on them, and each finish needed a criterion explain by hand | TSK53 (`db503f3`) |
| 29 | TSK51 finish | a verification that prints nothing recorded no summary, so the criterion read failed at exit 0 and finish was refused | TSK56 (`aa184df`): `evidence run` fills the summary; docs in TSK87 (`86164c5`) |
| 30 | conflict audit (`96e7126`) | the audit cancelled TSK41 and TSK42, but both still read `executing` with a cancelled overlay | open: ITM18 (a cancelled task shows its old status); TSK41 and TSK42 replaced by TSK48 and TSK49 |
