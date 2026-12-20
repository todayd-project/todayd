#!/usr/bin/env bash
# Starts one of the two Todayd apps for sync tests (desktop.sh, desktop-2.sh),
# whichever starts first. Usage: run-app.sh <name> [home]
#
# With `home`, the app gets config, data and cache folders of its own there,
# as on a second machine; without it, this computer's usual ones.
#
# The first app runs `pnpm tauri dev`, which starts the dev server the page
# comes from (port 1420), builds the Rust and rebuilds it on changes. The
# second runs the binary that built, against that dev server. Closing the
# first stops the dev server, so close the second first.
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
name="$1"
home="${2:-}"
app="$repo/target/debug/todayd"

if ! curl -s -o /dev/null http://127.0.0.1:7531/health; then
  echo "Note: the pod isn't answering on 127.0.0.1:7531 (start it with ./pod/start.sh)."
fi

env=()
if [[ -n "$home" ]]; then
  mkdir -p "$home/journal" "$home/config" "$home/data" "$home/cache"
  echo "$name: config in $home/config; on its first start, open the folder $home/journal"
  env=(XDG_CONFIG_HOME="$home/config" XDG_DATA_HOME="$home/data" XDG_CACHE_HOME="$home/cache")
fi

cd "$repo"
if curl -s -o /dev/null http://localhost:1420/; then
  if [[ ! -x "$app" ]]; then
    echo "The dev server is up but $app isn't built yet: wait for the first app's build to finish." >&2
    exit 1
  fi
  echo "$name: the other app's dev server is running; starting the built app beside it."
  exec env "${env[@]}" "$app"
fi
echo "$name: starting \`pnpm tauri dev\`."
exec env "${env[@]}" mise exec -- pnpm tauri dev
