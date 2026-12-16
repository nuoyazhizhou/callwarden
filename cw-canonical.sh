#!/bin/bash
# Run cw.py CLI from the canonical workspace (workspace root_path match for daemon fail-closed check).
cd /c/git_work/callwarden || exit 1
exec python cw.py "$@"
