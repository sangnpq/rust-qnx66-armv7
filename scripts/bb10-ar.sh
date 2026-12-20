#!/usr/bin/env bash
# Archiver for cc-rs build scripts targeting armv7-unknown-nto-bb10 (AR_armv7_unknown_nto_bb10).
exec "$(dirname "$0")/bb10-tool.sh" llvm-ar "$@"
