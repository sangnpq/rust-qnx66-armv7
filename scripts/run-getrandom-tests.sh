#!/usr/bin/env bash
# Build checks/getrandom-tests (getrandom 0.2 / 0.3 / 0.4 and rand 0.9) and run it on the Q10.
# Usage: scripts/run-getrandom-tests.sh [filter | --list]
exec "$(dirname "$0")/run-check-q10.sh" getrandom-tests "$@"
