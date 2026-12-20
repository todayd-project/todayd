#!/usr/bin/env bash
# Runs a second Todayd, "desktop-2", beside the normal one, to test sync
# between two computers on this machine (docs/epics/done/pod-sync.md, SYNC-3).
# It gets config, data and cache folders of its own under desktop-2/
# (git-ignored), so its last journal, sync state, token and backups are
# apart from the normal app's, as on a real second machine. Pick
# desktop-2/journal on its first start. Start it before or after
# ./pod/desktop.sh (run-app.sh).
# Run from anywhere: ./pod/desktop-2.sh
set -euo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd)"
exec "$repo/pod/run-app.sh" desktop-2 "$repo/desktop-2"
