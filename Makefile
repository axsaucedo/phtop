# phtop: the guard of the Mac and its screen. `make` alone lists what there is.
.DEFAULT_GOAL := help
PY := /usr/bin/python3 -B
# Only for test-plugin: the folder of ph's repository, with its test tools built
PH_SRC ?= ../phactory

help: ## this list
	@grep -hE '^[a-z-]+:.*## ' $(MAKEFILE_LIST) | sed -E 's/:.*## /: /'

build: ## the screen, phtop, in target/release. About a minute the first time
	@cargo build --release --quiet

install: build ## the screen to ~/.local/bin, where the plugin and every terminal find it
	@mkdir -p "$(HOME)/.local/bin" && install -m 755 target/release/phtop "$(HOME)/.local/bin/phtop"

test-screen: build ## the rules of the screen, and the real one over programs that the check starts itself. About a minute
	@mkdir -p tmp; cargo build --release --quiet --example stand-in && cargo test --release --quiet && $(PY) phtop/screen-check.py

test-end: build ## ending in a private ph, with five programs owned by the check
	@mkdir -p tmp; cargo build --release --quiet --example stand-in && cargo test --release --quiet && $(PY) phtop/end-check.py "$(PH_SRC)"

test-key: build ## the key of the plugin opens the screen, in a ph of its own
	@sh phtop/plugin-check.sh "$(PH_SRC)" screen.wf

test: ## the rules and the files, without the waits of the whole check. Under a minute
	@mkdir -p tmp; $(PY) phtop/check.py --quick

# Inside a run of ph heavy, what judges time waits until nothing else runs on this Mac. Anywhere else it just runs.
BY_ITSELF := $(if $(HEAVY_HELD),env HEAVY_SUITE=1 ph heavy)
test-all: ## everything before a merge: the guard with the real ph heavy, a stand-in phantom and a folder of its own. 3 parts of up to 3 minutes, which also go by themselves
	@$(MAKE) --no-print-directory test
	@$(BY_ITSELF) $(MAKE) --no-print-directory -j1 test-hold test-late

test-hold: ## a run that waits, and what the phantom hears
	@mkdir -p tmp; $(PY) phtop/check.py --hold

test-late: ## a guard that is gone, a long hold, and one that is killed
	@mkdir -p tmp; $(PY) phtop/check.py --late

test-plugin: ## ph takes it in, starts it again after a restart and lets it go, in a ph of its own. About 3 minutes
	@sh phtop/plugin-check.sh "$(PH_SRC)"

lint: ## what a program can see without running it: names that don't exist, faults in the shell scripts and in the Rust
	@ruff check --quiet --no-cache --select E9,F phtop && shellcheck phtop/*.sh phtop/phtop-screen && cargo fmt --check && cargo clippy --release --all-targets --quiet -- -D warnings && echo "lint: clean"

.PHONY: help build install test-screen test-end test-key test test-hold test-late test-all test-plugin lint
