#!/bin/sh
# Keeps the guard running: if it ends for any reason, it begins again after 10 seconds. ph starts this at each of its starts, since it
# is the feed of a plugin (plugin.conf), and ends it when ph ends.
cd "$(dirname "$0")" || exit 1
while :; do
  /usr/bin/python3 -B guard.py
  echo "$(date -u +%FT%TZ) the guard ended with $?, and begins again in 10 seconds" >&2
  sleep 10
done
