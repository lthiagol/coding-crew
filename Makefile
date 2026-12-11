# coding-crew — developer targets
#
# The gate is one command: make check
#
# make install installs talita, hugo and raul.

CARGO ?= $(shell command -v cargo 2>/dev/null || echo $(HOME)/.cargo/bin/cargo)
CARGO_TARGET_DIR ?= target
CORE_PKG := coding-crew-core
RAUL_PKG := coding-crew-raul
HUGO_PKG := coding-crew-hugo
TALITA_PKG := coding-crew-talita

.DEFAULT_GOAL := help

.PHONY: help
help: ## Show this help
	@echo "coding-crew — common targets"
	@echo ""
	@grep -E '^[a-zA-Z0-9_.-]+:.*##' $(MAKEFILE_LIST) | sort | awk 'BEGIN {FS = ":.*## "}; {printf "  \033[36m%-14s\033[0m %s\n", $$1, $$2}'

.PHONY: build build-release build-raul build-hugo build-talita
build: ## Build the workspace
	$(CARGO) build

build-release: ## Build release binaries
	$(CARGO) build --release

build-raul: ## Build raul only
	$(CARGO) build -p $(RAUL_PKG)

build-hugo: ## Build hugo only
	$(CARGO) build -p $(HUGO_PKG)

build-talita: ## Build talita only
	$(CARGO) build -p $(TALITA_PKG)

.PHONY: run raul
run raul: ## Run raul (TUI) on the mock data
	$(CARGO) run -p $(RAUL_PKG) -- mock-data/coding-crew/work

.PHONY: hugo
hugo: ## Run hugo (TUI) on its mock runtime
	$(CARGO) run -p $(HUGO_PKG)

.PHONY: install
install: ## Install talita, hugo and raul from this checkout, then name the folder to add to PATH
	$(CARGO) install --path crates/talita
	$(CARGO) install --path crates/hugo
	$(CARGO) install --path crates/raul
	@echo "add $${CARGO_INSTALL_ROOT:-$${CARGO_HOME:-$$HOME/.cargo}}/bin to PATH: agents run talita --skill <role>"

.PHONY: test test-ceiling test-scripts columns columns-write
# The packages a test run builds: the whole workspace by default.
TEST_PACKAGES ?= --workspace
# The tests build their projects under the temp folder, and a walk from one
# of them must not find a `coding-crew/` that happens to sit above TMPDIR: the
# ceiling stops every walk, in a test process and in the binaries it runs, at
# the temp folder. The physical path is named beside the logical one, for a
# temp folder behind a symlink (macOS) that a test canonicalizes.
test: ## Run the test suite in a fresh temp folder under $TMPDIR (default /tmp), removed after
	tmp=$$(mktemp -d "$${TMPDIR:-/tmp}/coding-crew-test.XXXXXX") || exit 1; \
	trap 'rm -rf "$${tmp:?}"' EXIT; \
	real=$$(cd "$$tmp" && pwd -P); \
	CODING_CREW_CEILING_DIRECTORIES="$$tmp:$$real" TMPDIR="$$tmp" $(CARGO) test $(TEST_PACKAGES); rc=$$?; \
	left=$$(find "$$tmp" -mindepth 1 -maxdepth 1); \
	if [ $$rc -eq 0 ] && [ -n "$$left" ]; then \
		echo "tests left files in the temp folder:" >&2; \
		echo "$$left" | sed 's/^/  /' >&2; rc=1; \
	fi; \
	rm -rf "$${tmp:?}"; exit $$rc

# Only the crates whose tests walk from a temp project: core's store, talita's
# CLI and hugo's runtime. raul's plain render names a whole temp path on one
# line of a fixed-width render, so it goes red under a long TMPDIR whatever the
# ceiling does; that sensitivity is not this check's to carry.
test-ceiling: ## Run the crates that walk from a temp project with a coding-crew/ folder above it, as a machine that has one would
	outer=$$(mktemp -d "$${TMPDIR:-/tmp}/cc-ceil.XXXXXX") || exit 1; \
	trap 'rm -rf "$${outer:?}"' EXIT; \
	mkdir -p "$$outer/coding-crew/work"; \
	TMPDIR="$$outer" $(MAKE) test TEST_PACKAGES="-p $(CORE_PKG) -p $(TALITA_PKG) -p $(HUGO_PKG)"; rc=$$?; \
	rm -rf "$${outer:?}"; exit $$rc

test-scripts: ## Run the shell script tests
	bash scripts/test-pty-sweep.sh
	bash scripts/test-install.sh
	bash scripts/test-disk.sh
	bash scripts/test-guard-bash.sh

.PHONY: disk disk-clean
disk: ## Report the disk use of the build environment (read-only)
	bash scripts/disk.sh report "$(CARGO_TARGET_DIR)"

disk-clean: ## Remove the incremental caches under the target dir and the stale test leftovers in the temp folder
	bash scripts/disk.sh clean "$(CARGO_TARGET_DIR)"

columns: ## Check the terminal-column table against its rules (writes nothing)
	python3 scripts/generate-terminal-columns.py --check

columns-write: ## Regenerate the terminal-column ranges from their rules (rewrites scripts/terminal-columns.txt)
	python3 scripts/generate-terminal-columns.py --write

.PHONY: sweep
sweep: build-raul ## Sweep the plain render at every width from 40 to 120: the Overview, the Tasks tab and the Batches tab, in both icon sets
	python3 scripts/pty-sweep.py --raul $(CARGO_TARGET_DIR)/debug/raul --work mock-data/coding-crew/work --icons nerd
	python3 scripts/pty-sweep.py --raul $(CARGO_TARGET_DIR)/debug/raul --work mock-data/coding-crew/work --icons unicode
	python3 scripts/pty-sweep.py --raul $(CARGO_TARGET_DIR)/debug/raul --work mock-data/coding-crew/work --tab tasks --icons nerd
	python3 scripts/pty-sweep.py --raul $(CARGO_TARGET_DIR)/debug/raul --work mock-data/coding-crew/work --tab tasks --icons unicode
	python3 scripts/pty-sweep.py --raul $(CARGO_TARGET_DIR)/debug/raul --work mock-data/coding-crew/work --tab batches --icons unicode
	python3 scripts/pty-sweep.py --raul $(CARGO_TARGET_DIR)/debug/raul --work mock-data/coding-crew/work --tab batches --icons nerd

.PHONY: commits
commits: ## Check that every commit subject in RANGE is a conventional commit (default origin/main..HEAD)
	bash scripts/check-commits.sh $${RANGE:-origin/main..HEAD}

.PHONY: fmt fmt-check
fmt: ## Format the code
	$(CARGO) fmt --all

fmt-check: ## Check formatting
	$(CARGO) fmt --all -- --check

.PHONY: lint
lint: ## Run clippy with warnings as errors
	$(CARGO) clippy --all-targets -- -D warnings

.PHONY: data
data: build-talita ## Check this project's own coding-crew/ folder through talita (writes nothing)
	@out=$$($(CARGO_TARGET_DIR)/debug/talita --project . project check) || { echo "$$out" >&2; exit 1; }; \
	case "$$out" in *'"clean":true'*) ;; *) echo "coding-crew/ is not clean:" >&2; echo "$$out" >&2; exit 1;; esac

.PHONY: check ci
check: fmt-check lint test test-scripts columns sweep data ## The gate: fmt, clippy, tests, script tests, column table, width sweep, data folder
ci: check ## Alias for check

.PHONY: doc
doc: ## Build the API docs
	$(CARGO) doc --no-deps --workspace

.PHONY: clean
clean: ## Remove build artifacts
	$(CARGO) clean
