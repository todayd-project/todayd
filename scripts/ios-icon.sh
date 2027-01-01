#!/bin/sh
# The iPhone's icon, in `gen/apple`'s asset catalog, from
# `icons/source/icon-ios.svg`: the desktop's drawing without its T (the Home
# Screen writes the app's name under the icon) and with square corners: iOS
# rounds them itself, and the App Store takes no transparency. `pnpm tauri
# icon` writes the desktop's drawing there, its corners filled in one flat
# colour. Run it after `pnpm tauri icon` or `pnpm tauri ios init`, which write
# their own. Needs a Mac (`sips`) and `rsvg-convert` (`brew install librsvg`).
set -eu
cd "$(dirname "$0")/../src-tauri"
out=gen/apple/Assets.xcassets/AppIcon.appiconset
tmp="$(mktemp -d)"
trap 'rm -r "$tmp"' EXIT
! grep -q 'width="1024" height="1024" rx' icons/source/icon-ios.svg || { echo "ios-icon: the corners are still round" >&2; exit 1; }
for file in "$out"/AppIcon-*.png; do
  # AppIcon-60x60@3x.png is 180 pixels; AppIcon-512@2x.png is 1024.
  size="$(basename "$file" | sed -E 's/^AppIcon-([0-9.]+).*@([0-9])x.*$/\1 * \2/')"
  pixels="$(echo "$size" | awk '{ print $1 * $3 }')"
  rsvg-convert -w "$pixels" icons/source/icon-ios.svg -o "$tmp/icon.png"
  # Through a format with no transparency and no loss.
  sips -s format bmp "$tmp/icon.png" --out "$tmp/icon.bmp" >/dev/null
  sips -s format png "$tmp/icon.bmp" --out "$file" >/dev/null
done
