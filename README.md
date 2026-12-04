# coding-crew

An agentic todo list with superpowers. From planning to execution, there's a
crew member ready to help.

**Meet the crew**, three interfaces:

- `talita` · **TALITA**
  - **T**ask **A**dministration, **L**ifecycle & **I**nteraction **T**erminal
    **A**pplication. The CLI tool, made for agents: with her, agents create,
    groom and move tasks as ordered.
- `raul` · **RAUL**
  - **R**eview, **A**ssess, **U**nderstand & **L**earn. The TUI for the work: the
    human's dashboard for what's going on.
- `hugo` · **HUGO**
  - **H**uman-guided **U**nified **G**overnance **&** **O**rchestration. The TUI
    for the flow, where the magic happens: pick the crew, set the order, start the run.

Plan a **batch** — approved tasks in run order, made with talita or from
raul's Batches tab — and hugo runs it as one queue row.

## Screenshots

hugo running a task through the crew:

![hugo during a run](docs/images/hugo-run.png)

raul's Overview, Path and Tasks:

![raul Overview](docs/images/raul-overview.png)
![raul Path](docs/images/raul-path.png)
![raul Tasks](docs/images/raul-tasks.png)

Also: [Needs you](docs/images/raul-needs-you.png) ·
[Backlog](docs/images/raul-backlog.png) ·
Batches ·
[Settings](docs/images/raul-settings.png).

## Status

Early, and dogfooded: this repository's own work lives in `coding-crew/`.
**talita** writes tasks, items and batches; **raul** shows the work and runs
talita for the human's acts (planning batches, approving); **hugo** runs the
flow. The design is in [docs/](docs/).

| doc | what |
|---|---|
| [docs/tasks/task-model.md](docs/tasks/task-model.md) | the unit of work: format, ids, statuses, transitions, review, evidence |
| [docs/roles/roles.md](docs/roles/roles.md) | actors, roles, ownership, session boundaries |
| [docs/talita/commands.md](docs/talita/commands.md) | talita's verbs, batches included |
| [docs/decisions/0024-batches.md](docs/decisions/0024-batches.md) | batches: an ordered package of tasks, run as one |
| [mock-data/](mock-data/) | one task per lifecycle stage, plus edge cases |

## Layout

```
crates/
  core/    # shared model   (coding-crew-core)
  engine/  # markdown engine (coding-crew-engine)
  theme/   # the slots and the presets (coding-crew-theme)
  talita/  # CLI tool       (coding-crew-talita, binary talita)
  raul/    # TUI for the work (coding-crew-raul, binary raul)
  hugo/    # TUI for the flow (coding-crew-hugo, binary hugo)
```

Tasks live in a managed project's own `coding-crew/` folder:

```
<project>/coding-crew/work/TSK01-<slug>.json
<project>/coding-crew/batches/BAT01-<slug>.json
```

## Install

```sh
brew install lthiagol/tap/coding-crew
```

This puts `talita`, `raul` and `hugo` on PATH.

## Build from source

```sh
make install
```

`make install` installs `talita`, `hugo` and `raul` with `cargo install`, then prints the
folder to add to PATH. Agents run `talita --skill <role>`, so `talita` must resolve
to this build; hugo's `s` refuses to start the orchestrator otherwise.

## Font

The recommended font is
[OpenMono Nerd](https://github.com/anomalyco/openmono/releases/tag/v1.001)
1.001. The nerd icon set, the default, is built for it. Install its Regular
face, then set the terminal's font to `OpenMono Nerd`. The release's
`OpenMonoAll.zip` holds it at `OpenMonoNerd-1.001/ttf/OpenMonoNerd-Regular.ttf`.

- macOS: open the `.ttf` and install it in Font Book.
- Linux: copy it to `~/.local/share/fonts/` and run `fc-cache -f`.

Over SSH the font is the local terminal's: install it on the machine whose
terminal you look at, not on the host that runs the TUIs.

For any other font, use the unicode set, the UTF-8 fallback: `--icons unicode`
or `CODING_CREW_ICONS=unicode`.

## Develop

Rust is pinned via `rust-toolchain.toml` (stable, minimal profile, with
`rustfmt` and `clippy`).

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

### Make targets

| target | what |
|---|---|
| `make help` | list targets |
| `make check` | the gate: fmt, clippy, tests |
| `make build` | build the workspace |
| `make build-raul` | build raul only |
| `make build-talita` | build talita only |
| `make build-release` | release binaries |
| `make install` | install hugo and raul from this checkout, and name the folder to add to PATH |
| `make raul` | run raul |
| `make test` | tests |
| `make fmt` / `make fmt-check` | format / check formatting |
| `make lint` | clippy with warnings as errors |
| `make doc` | API docs |
| `make clean` | remove build artifacts |
| `make disk` | report the build environment's disk use (read-only) |
| `make disk-clean` | remove the incremental caches under the target dir, and the stale test leftovers in the temp folder |

Cutting a release: [docs/release.md](docs/release.md).

## License

MIT OR Apache-2.0. See [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE).
