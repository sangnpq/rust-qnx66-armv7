#!/usr/bin/env bash
# Build checks/std-tests for BB10 and run it on the Q10.
# Usage: scripts/run-std-tests.sh [filter | --inline | --list]
exec "$(dirname "$0")/run-check-q10.sh" std-tests "$@"
