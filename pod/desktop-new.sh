#!/usr/bin/env bash
# Runs a brand-new Todayd computer, to try the first start (journals epic,
# JRN-1): an empty home folder in /tmp, so the journals it makes in
# ~/Journals/ and its config stay out of yours. Each run starts afresh.
# It needs ./pod/desktop.sh running (the dev server and a built app).
# Prints a pairing code from desktop 1's pod first, to enter on its screen.
# Run from anywhere: ./pod/desktop-new.sh
set -euo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd)"
app="$repo/target/debug/todayd"
if ! curl -s -o /dev/null http://localhost:1420/ || [[ ! -x "$app" ]]; then
  echo "Start ./pod/desktop.sh first, and wait for its window." >&2
  exit 1
fi
home="$(mktemp -d -t todayd-new-XXXX)"
mkdir -p "$home/home" "$home/config" "$home/data" "$home/cache"
echo "desktop-new: home in $home/home"

# A pairing code, asked of the pod with this computer's own token.
config="${XDG_CONFIG_HOME:-$HOME/.config}/dev.todayd.app"
code="$(python3 - "$config" <<'PY' || true
import json, sys, urllib.request
config = sys.argv[1]
manifest = json.load(open(f"{config}/pod.json"))
address = manifest["pod"]["address"]
token = json.load(open(f"{config}/secrets.json"))[f"pod.token.{manifest['id']}"]
request = urllib.request.Request(f"{address}/api/v1/pairing-codes", method="POST", headers={"Authorization": f"Bearer {token}"})
print(address, json.load(urllib.request.urlopen(request))["code"])
PY
)"
if [[ -n "$code" ]]; then
  echo "desktop-new: pod ${code% *}, pairing code ${code#* } (10 minutes, once)"
else
  echo "desktop-new: no pairing code (is desktop 1 paired with a pod?); make one with todayd-pod pair"
fi

cd "$repo"
exec env HOME="$home/home" XDG_CONFIG_HOME="$home/config" XDG_DATA_HOME="$home/data" XDG_CACHE_HOME="$home/cache" "$app"
