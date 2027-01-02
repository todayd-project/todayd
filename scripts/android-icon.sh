#!/bin/sh
# Android's two ready-made launcher pictures, `ic_launcher.png` and
# `ic_launcher_round.png`, from `icons/source/android-square.svg` and
# `android-round.svg`. A phone that builds its icon from the layers
# (foreground, background) doesn't use them; Android 7 and older and a few
# launchers do. `pnpm tauri icon` makes them by laying the layers on a tile,
# which leaves the background's rim, drawn for a launcher's circle, as a ring
# inside the tile. Run it after `pnpm tauri icon`. Needs `rsvg-convert`.
set -eu
cd "$(dirname "$0")/../src-tauri"
res=gen/android/app/src/main/res
for density in mdpi:48 hdpi:72 xhdpi:96 xxhdpi:144 xxxhdpi:192; do
  dir="$res/mipmap-${density%%:*}"
  rsvg-convert -w "${density##*:}" icons/source/android-square.svg -o "$dir/ic_launcher.png"
  rsvg-convert -w "${density##*:}" icons/source/android-round.svg -o "$dir/ic_launcher_round.png"
done
