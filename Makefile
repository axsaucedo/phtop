# The guard of the Mac. `make` alone lists what there is.
.DEFAULT_GOAL := help
PY := /usr/bin/python3 -B
# Only for test-plugin: the folder of ph's repository, with its test tools built
PH_SRC ?= ../phactory

help: ## this list
	@grep -hE '^[a-z-]+:.*## ' $(MAKEFILE_LIST) | sed -E 's/:.*## /: /'

test: ## the rules and the files, without the waits of the whole check. Under a minute
	@mkdir -p tmp; $(PY) phtop/check.py --quick

test-all: ## everything before a merge: the guard with the real ph heavy, a stand-in phantom and a folder of its own. About 4 minutes
	@mkdir -p tmp; $(PY) phtop/check.py

test-plugin: ## ph takes it in, starts it again after a restart and lets it go, in a ph of its own. About 3 minutes
	@sh phtop/plugin-check.sh "$(PH_SRC)"

lint: ## what a program can see without running it: names that don't exist, and faults in the shell script
	@ruff check --quiet --no-cache --select E9,F phtop && shellcheck phtop/*.sh && echo "lint: clean"

.PHONY: help test test-all test-plugin lint
