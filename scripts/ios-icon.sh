#!/bin/sh
# The iPhone's icon, in `gen/apple`'s asset catalog, from `icons/source/icon.svg`
# with its corners left square: iOS rounds them itself, and the App Store takes
# no transparency. `pnpm tauri icon` fills the corners in another orange, which
# shows at the edge. Run it after `pnpm tauri icon` or `pnpm tauri ios init`,
# which write their own. Needs a Mac (`sips`) and `rsvg-convert` (`brew install
# librsvg`).
set -eu
cd "$(dirname "$0")/../src-tauri"
out=gen/apple/Assets.xcassets/AppIcon.appiconset
tmp="$(mktemp -d)"
trap 'rm -r "$tmp"' EXIT
sed 's/ rx="224"//' icons/source/icon.svg > "$tmp/icon.svg"
! grep -q 'width="1024" height="1024" rx' "$tmp/icon.svg" || { echo "ios-icon: the corners are still round" >&2; exit 1; }
for file in "$out"/AppIcon-*.png; do
  # AppIcon-60x60@3x.png is 180 pixels; AppIcon-512@2x.png is 1024.
  size="$(basename "$file" | sed -E 's/^AppIcon-([0-9.]+).*@([0-9])x.*$/\1 * \2/')"
  pixels="$(echo "$size" | awk '{ print $1 * $3 }')"
  rsvg-convert -w "$pixels" "$tmp/icon.svg" -o "$tmp/icon.png"
  # Through a format with no transparency and no loss.
  sips -s format bmp "$tmp/icon.png" --out "$tmp/icon.bmp" >/dev/null
  sips -s format png "$tmp/icon.bmp" --out "$file" >/dev/null
done
