# The guard of the Mac. `make` alone lists what there is.
.DEFAULT_GOAL := help
PY := /usr/bin/python3 -B
# Only for test-plugin: the folder of ph's repository, with its test tools built
PH_SRC ?= ../phactory

help: ## this list
	@grep -hE '^[a-z-]+:.*## ' $(MAKEFILE_LIST) | sed -E 's/:.*## /: /'

test: ## the rules and the files, without the waits of the whole check. Under a minute
	@mkdir -p tmp; $(PY) phtop/check.py --quick

test-all: ## everything before a merge: the guard with the real ph heavy, a stand-in phantom and a folder of its own. 3 parts of up to 3 minutes, which also go by themselves
	@$(MAKE) --no-print-directory test test-hold test-late

test-hold: ## a run that waits, and what the phantom hears
	@mkdir -p tmp; $(PY) phtop/check.py --hold

test-late: ## a guard that is gone, a long hold, and one that is killed
	@mkdir -p tmp; $(PY) phtop/check.py --late

test-plugin: ## ph takes it in, starts it again after a restart and lets it go, in a ph of its own. About 3 minutes
	@sh phtop/plugin-check.sh "$(PH_SRC)"

lint: ## what a program can see without running it: names that don't exist, and faults in the shell script
	@ruff check --quiet --no-cache --select E9,F phtop && shellcheck phtop/*.sh && echo "lint: clean"

.PHONY: help test test-hold test-late test-all test-plugin lint
