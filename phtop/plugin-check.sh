#!/bin/sh
# Plays what a person does with the plugin, in a ph of its own with a made-up home: ph's own test tools start it and type the keys.
# plugin-check.sh FOLDER_OF_PH_S_REPOSITORY [WORKFLOW], plugin.wf if none is said
set -e
PH_SRC=$1
HERE=$(cd "$(dirname "$0")/.." && pwd)
for f in target/release/ph target/tools/release/runner target/tools/release/phfake; do
  [ -x "$PH_SRC/$f" ] || { echo "not built: $f in ph's repository"; exit 1; }
done
mkdir -p "$HERE/tmp"
W=$(mktemp -d "$HERE/tmp/plugin-XXXXXX")  # a new one each time, so nothing has to be deleted
mkdir "$W/workflows"
sed "s|@REPO@|$HERE|g" "$HERE/phtop/${2:-plugin.wf}" > "$W/workflows/guard.wf"
cd "$PH_SRC"
PH_RUNNER_TMP=$W/runner PH_BIN=$PH_SRC/target/release/ph PATH=$PH_SRC/target/tools/release:$PATH \
  target/tools/release/runner run --daemon-cmd "$PH_SRC/target/release/ph daemon {sock} {state} {log} {restore}" \
  --workflows "$W/workflows" --jobs 1 --all yes --json "$W/result.json"
