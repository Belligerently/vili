#!/bin/sh
# M0: run every benchmark batch in order. Warm cache only; no privileged operations.
# Usage (from the project root):  sh m0/scripts/run_all.sh
# Each batch skips cells that already have a summary.json, so it can be resumed.
set -eu
cd "$(dirname "$0")/../.."
LOG=m0/results/run.log
mkdir -p m0/results
run() {
    echo "=== $(date '+%F %T') batch: $* (power: $(pmset -g batt | head -1 | sed "s/.*'\(.*\)'.*/\1/"))" | tee -a "$LOG"
    pmset -g therm | tee -a "$LOG" >/dev/null
    caffeinate -dims python3 -I m0/scripts/bench.py "$@" 2>&1 | tee -a "$LOG"
    sleep 30   # cool-down between batches
}
python3 -I m0/scripts/bench.py env | tee -a "$LOG"
run matrix
run link
run edits
run threads
run runtime
echo "=== $(date '+%F %T') all batches done" | tee -a "$LOG"
