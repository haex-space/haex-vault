#!/usr/bin/env bash
# Prints memory, swap and free disk every 15 seconds until it is stopped. A hosted runner that runs
# out of memory ends with "The runner has received a shutdown signal" and says nothing about why; the
# last lines of the log then show what was short, and the largest process shows what used it.
#
#   scripts/ci/log-resources.sh &
#   trap "kill $! 2>/dev/null || true" EXIT
set -euo pipefail

while sleep 15; do
  echo "[resources] $(free -m | awk 'NR==2 {print "mem used=" $3 "M avail=" $7 "M"}') $(free -m | awk 'NR==3 {print "swap used=" $3 "M"}') disk free=$(df -m / | awk 'NR==2 {print $4}')M top=$(ps -eo rss=,comm= --sort=-rss | awk 'NR==1 {print $2 " " int($1/1024) "M"}')"
done
