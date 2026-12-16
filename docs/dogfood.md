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
| 30 | conflict audit (`96e7126`) | the audit cancelled TSK41 and TSK42, but both still read `executing` with a cancelled overlay | ITM18, dismissed 2026-12-14: by design, `task list` reports the status and the overlays, and the planner and orchestrator skills read the overlays first; TSK41 and TSK42 replaced by TSK48 and TSK49 |
| 31 | BAT05 run, hugo on rex | 4 of 5 builders started on opencode's built-in `build` agent and its default model (MiniMax), not the configured builder: hugo typed the brief before opencode loaded `OPENCODE_CONFIG_CONTENT` | TSK131 (`0659c66`) |
| 32 | BAT05 run, hugo on rex | an idle opencode reviewer read `working` for 50 min (the herdr state plugin is inert outside herdr), so the orchestrator's wait for idle never fired and the run stalled twice | TSK132 (`36ee813`) |
| 33 | BAT05 run | deepseek-v4.1-flash has no `medium` level; opencode dropped `#medium` without a word and ran the default | crew config set to `high` |
| 34 | claude crew, 2026-12-13/14 | every subagent's write of its REPORT file was refused by the harness, in the scratchpad and in `target/`; reports came back as hand-back text | worked around by the orchestrator; ITM10 dismissed (the claude-crew skill lives outside this repo) |
| 35 | claude crew | the high-effort reviewer, and some others, wrote only their OUTFILE and filed no talita round | the orchestrator filed their rounds under the reviewer's identity |
| 36 | claude crew | a builder ran the gate in the background for 45 min and kept waking after its report | builder rules: the gate runs in the foreground (about 4 min) |
| 37 | TSK137 fix | `task re-review` accepted a task whose gate evidence had failed, then `evidence run` was refused in code-review, so a review round went to recording a passing gate | ITM57 |
| 38 | backlog review, 2026-12-14 | builders for TSK141 and TSK148 found that the groomed fix contradicted ADR 0020 and ADR 0018; the review had read the code but not the ADRs | TSK141 cancelled; TSK148 deferred for the human. Cause: the planner ran outside `talita --skill planner`, whose step 1 reads the ADRs; no product change (human, 2026-12-14) |
| 39 | BAT21–23 run, hugo on rex | the crew config's effort changed mid-run (builder high → max), but the orchestrator pastes the start env it read at the start | the human's word was typed into the orchestrator's pane: it read `talita --skill orchestrator` again; TSK165's builder ran at max |
| 40 | BAT21–23 run | hugo's crew pane listed 77 idle rows left by the claude crew's runtime record, hiding the queue at a narrow width | cleared by the next `run start`; hugo's layout is TSK172 |
| 41 | BAT21–24 run | TSK148, TSK164, TSK166 and TSK155 took 4–5 rounds, each finding a new defect, not a regression of the last fix; TSK155 escalated at round 5 | TSK156 (later rounds review the fixes) |
| 42 | 2026-12-14 session | a run scatters scratch over /tmp (round folders, gate temp, builders' proof builds of 400 MB+), and every hand-off is written twice (talita and brief/report/review files) | TSK171 (ADR 0029) |
| 43 | BAT24 run, 2026-12-15 | a power cut killed the orchestrator; the record still said a run was open, so hugo could not start another, and only the orchestrator role may `run stop` | ITM65; the planner stopped it under an orchestrator session, on the human's word |
| 44 | BAT24–25 run | records the planner writes during a run (items, tasks, a batch) are committed by nobody | ITM64; committed at the wrap-up |
| 45 | TSK170, TSK171, TSK173 | builders started wrong three ways: a mistyped model id, the provider's config answering HTTP 500 (opencode falls back to its default model with no error), and an empty session id from a start script the orchestrator writes anew each run | ITM66; the orchestrator now reads the pane's model line before it sends a brief, by prompt only |
| 46 | TSK170 | orchestrator, builder and reviewer shared one MiniMax plan; its usage limit stopped them and about 5 h passed before a new builder took over | the builder stays on another provider; the planner's watcher reports a usage limit |
| 47 | BAT24–25 run | the orchestrator ran its wait script in the background and slept 10–30 min beside it: 24 waits lost 186 min. Told to wait in the foreground, it reacts in under a minute | ITM67 |
| 48 | BAT24–25 run | BAT24's four docs tasks took 19 external rounds, 15 of them re-reading the whole change | the fixes-only brief from TSK168's round 2 on; TSK175, TSK176 (BAT26) |
| 49 | BAT26 run, TSK176 | the planner read the fix and ran its new step as a resumed run would: the snapshot of the round before was missing and no fallback was named | TSK176's FIND-02, fixed in the same task |
| 50 | BAT27 run | the orchestrator left the reviewer out of the crew after the first task's review, so the next task's `crew assign` was refused `crew.unknown` | the reviewer joins once per run and stays; only the build row is left |
| 51 | BAT27 run | a planner session wrote tasks, batches and items into the shared clone while the run was going: a baseline taken before they appeared cannot name them, and the fixes diff carries them | ITM70, ITM64; the run left them uncommitted and named them |
