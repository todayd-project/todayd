#!/usr/bin/env bash
# Builds a signed release of the Android app and installs it on the phone
# plugged in by USB. An update keeps the phone's journals and pairing.
# Usage: scripts/android-release.sh [--no-install]
# The key and how it is kept: docs/areas/android.md, "Release builds".
set -euo pipefail
cd "$(dirname "$0")/.."

key=~/.config/todayd/android/keystore.properties
if [[ ! -f $key ]]; then
  echo "No release key at $key: restore it from its backup (docs/areas/android.md)." >&2
  exit 1
fi

mise exec -- pnpm tauri android build --apk --target aarch64
apk=src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk
echo "Built $apk"
[[ ${1:-} == --no-install ]] && exit 0

adb=${ADB:-$HOME/Android/Sdk/platform-tools/adb}
"$adb" install -r "$apk"
# Android stops an app started within seconds of its install.
sleep 12
"$adb" shell monkey -p dev.todayd.app -c android.intent.category.LAUNCHER 1 >/dev/null
