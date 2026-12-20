#!/bin/sh
# The Mac's icon, `src-tauri/icons/icon.icns`, from `icons/source/icon-macos.svg`:
# the app's icon drawn at Apple's size for a Mac, an 824 square in a 1024
# canvas with a clear margin. The full square of `icon.svg` showed a quarter
# larger than its neighbours in the Dock. Run it after `pnpm tauri icon`, which
# writes `icon.icns` from the full square again. Needs a Mac (`iconutil`) and
# `rsvg-convert` (`brew install librsvg`).
set -eu
cd "$(dirname "$0")/../src-tauri/icons"
set_dir="$(mktemp -d)/icon.iconset"
mkdir "$set_dir"
for size in 16 32 128 256 512; do
  rsvg-convert -w "$size" source/icon-macos.svg -o "$set_dir/icon_${size}x${size}.png"
  rsvg-convert -w "$((size * 2))" source/icon-macos.svg -o "$set_dir/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$set_dir" -o icon.icns
rm -r "$(dirname "$set_dir")"
