#!/usr/bin/env bash
# Runs Todayd as this computer's normal app, with its usual config in
# ~/.config/dev.todayd.app. For a sync test, run ./pod/desktop-2.sh beside
# it, in either order (run-app.sh).
# Run from anywhere: ./pod/desktop.sh
set -euo pipefail
exec "$(dirname "$0")/run-app.sh" desktop
