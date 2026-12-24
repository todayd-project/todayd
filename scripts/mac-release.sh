#!/usr/bin/env bash
# Makes a release of the Mac app that installed apps update to (src-tauri/src/update.rs),
# on the Mac that holds the keys. Three steps, each asked for by itself:
#
#   scripts/mac-release.sh bump <version>    the version, in Cargo.toml, Cargo.lock and package.json; commit it
#   scripts/mac-release.sh build             builds, notarises, signs and rehearses the release of the commit checked out
#   scripts/mac-release.sh publish [notes]   publishes what `build` made as a GitHub release (notes: a file; else GitHub's)
#
# `build --no-notary` skips Apple's notarisation, to try the rest; what it makes can't be published.
#
# What `build` leaves in target/mac-release/<version>/:
#   Todayd_<version>_aarch64.dmg          the first install
#   Todayd_<version>_aarch64.app.tar.gz   what an installed app updates from, with its signature in latest.json
#   latest.json                           what an installed app reads: the version, the archive, the signature
#   SHA256SUMS
#
# The order matters. The app is notarised and stapled first; the archive and the disk image are made from
# that stapled app, and only then is the archive signed with the update key. Tauri's own archive is made
# during its build, before any notarisation, and its disk image step fails without a desktop session:
# neither is used.
#
# The rehearsal, before anything can be published: an older build of the same commit, pointed at this
# folder, must refuse a manifest that names another version than the one signed, and then update itself
# to the release with `--update`, in the same folder (the Dock keeps an app by its folder), and come out
# with the same signature as the release's app.
#
# Needs, on this Mac and never in the repository:
#   APPLE_SIGNING_IDENTITY                  a Developer ID Application identity (mise.local.toml)
#   ~/.config/todayd/updater/todayd.key     the update-signing key (`pnpm tauri signer generate -w <path>`)
#   keychain item `todayd-updater-key`      that key's password
#   keychain profile `todayd-notary`        `xcrun notarytool store-credentials todayd-notary`
set -euo pipefail
cd "$(dirname "$0")/.."

REPO=todayd-project/todayd
KEY=~/.config/todayd/updater/todayd.key
KEY_ITEM=todayd-updater-key
NOTARY=todayd-notary
PORT=47531

die() { echo "mac-release: $*" >&2; exit 1; }
say() { echo "== $*"; }
# Builds leave the Mac usable: low priority, four jobs.
build() { CARGO_BUILD_JOBS=4 nice -n 19 mise exec -- pnpm tauri build --bundles app "$@"; }
version() { sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1; }
plist_version() { /usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$1/Contents/Info.plist"; }
requirement() { codesign -d -r- "$1" 2>&1 | sed -n 's/^designated => //p'; }
clean_tree() { [[ -z $(git status --porcelain) ]] || die "the tree has changes: commit them first"; }

bump() {
  local to=${1:-}
  [[ $to =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "usage: mac-release.sh bump <version like 0.2.0>"
  local from; from=$(version)
  [[ $from != "$to" ]] || die "the version is $to already"
  sed -i '' "s/^version = \"$from\"$/version = \"$to\"/" Cargo.toml
  sed -i '' "s/^  \"version\": \"$from\",$/  \"version\": \"$to\",/" package.json
  # The workspace's own crates in Cargo.lock, and nothing else in it.
  mise exec -- cargo update --workspace --offline --quiet
  [[ $(version) == "$to" ]] && grep -q "\"version\": \"$to\"" package.json || die "the version was not found where it is written"
  say "$from -> $to in Cargo.toml, Cargo.lock and package.json. Commit it, then: scripts/mac-release.sh build"
}

notarise() { # <file to send> <what to staple>
  xcrun notarytool submit "$1" --keychain-profile "$NOTARY" --wait
  xcrun stapler staple "$2"
}

# What an app reads at its endpoint, naming the archive at <url> as <version>.
manifest() { # <version> <url> <signature file>
  python3 - "$@" <<'EOF'
import datetime, json, sys
version, url, sig = sys.argv[1:]
print(json.dumps({
    "version": version,
    "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "platforms": {"darwin-aarch64": {"url": url, "signature": open(sig).read().strip()}},
}, indent=2))
EOF
}

rehearse() { # <out dir> <version> <archive name> <old app>
  local out=$1 v=$2 archive=$3 old=$4 served; served=$(mktemp -d)
  cp "$out/$archive" "$served/"
  (cd "$served" && exec python3 -m http.server "$PORT" --bind 127.0.0.1 >/dev/null 2>&1) &
  local server=$!
  trap "kill $server 2>/dev/null || true; rm -rf '$served'" RETURN
  sleep 1
  local bin="$old/Contents/MacOS/todayd" url="http://127.0.0.1:$PORT/$archive"

  say "Rehearsal: a manifest naming another version than the one signed is refused"
  manifest 99.0.0 "$url" "$out/$archive.sig" > "$served/latest.json"
  if "$bin" --update; then die "the old app took an archive signed for $v as 99.0.0"; fi
  [[ $(plist_version "$old") == 0.0.1 ]] || die "the old app was changed by a refused update"

  say "Rehearsal: the old app updates itself to $v"
  manifest "$v" "$url" "$out/$archive.sig" > "$served/latest.json"
  local folder; folder=$(stat -f %i "$old")
  "$bin" --update || die "the old app did not update"
  [[ $(stat -f %i "$old") == "$folder" ]] || die "the update put a new folder in the app's place: the Dock would show the app twice (update.rs, mac)"
  [[ $(plist_version "$old") == "$v" ]] || die "the old app is $(plist_version "$old") after its update, not $v"
  codesign --verify --deep --strict "$old" || die "the updated app's signature is broken"
  [[ $(requirement "$old") == "$(requirement "$out/Todayd.app")" ]] || die "the updated app's signature names another signer than the release's: the keychain would ask again"
  if [[ ! -e $out/NOT-NOTARISED ]]; then
    xcrun stapler validate "$old" || die "the updated app has no notarisation ticket"
    spctl -a -t exec -vv "$old" || die "Gatekeeper refuses the updated app"
  fi
}

build_release() {
  local notary=1
  [[ ${1:-} == --no-notary ]] && notary=0
  [[ $(uname -sm) == "Darwin arm64" ]] || die "a Mac with Apple silicon builds this release"
  # A try without notarisation is of the tree as it is; a release is of a commit.
  if ((notary)); then clean_tree; fi
  local v; v=$(version)
  local identity; identity=$(mise exec -- printenv APPLE_SIGNING_IDENTITY || true)
  [[ $identity == "Developer ID Application:"* ]] || die "APPLE_SIGNING_IDENTITY names no Developer ID Application identity (mise.local.toml)"
  [[ -f $KEY ]] || die "no update-signing key at $KEY: restore it from its backup"
  security find-generic-password -s "$KEY_ITEM" >/dev/null 2>&1 || die "no keychain item $KEY_ITEM with the update key's password"
  if ((notary)); then
    xcrun notarytool history --keychain-profile "$NOTARY" >/dev/null 2>&1 || die "no keychain profile $NOTARY: xcrun notarytool store-credentials $NOTARY"
  fi
  if ((notary)) && gh release view "v$v" --repo "$REPO" >/dev/null 2>&1; then die "v$v is released already: scripts/mac-release.sh bump <version>"; fi

  local out=target/mac-release/$v app=target/release/bundle/macos/Todayd.app
  local archive=Todayd_${v}_aarch64.app.tar.gz dmg=Todayd_${v}_aarch64.dmg
  rm -rf "$out"; mkdir -p "$out/old"

  say "The older build for the rehearsal: this commit as 0.0.1, reading its updates from this Mac"
  build --config "{\"version\":\"0.0.1\",\"plugins\":{\"updater\":{\"endpoints\":[\"http://127.0.0.1:$PORT/latest.json\"],\"dangerousInsecureTransportProtocol\":true}}}"
  ditto "$app" "$out/old/Todayd.app"
  [[ $(plist_version "$out/old/Todayd.app") == 0.0.1 ]] || die "the older build is not 0.0.1"

  say "Todayd $v"
  build
  ditto "$app" "$out/Todayd.app"
  app=$out/Todayd.app
  [[ $(plist_version "$app") == "$v" ]] || die "the app built is $(plist_version "$app"), not $v"
  codesign --verify --deep --strict "$app"

  if ((notary)); then
    say "Notarising the app"
    ditto -c -k --keepParent "$app" "$out/Todayd.zip"
    notarise "$out/Todayd.zip" "$app"
    rm "$out/Todayd.zip"
    spctl -a -t exec -vv "$app"
  else
    touch "$out/NOT-NOTARISED"
  fi

  say "The update's archive, signed with the update key for $v"
  COPYFILE_DISABLE=1 tar -czf "$out/$archive" -C "$out" Todayd.app
  TAURI_SIGNING_PRIVATE_KEY_PASSWORD=$(security find-generic-password -s "$KEY_ITEM" -w) \
    mise exec -- pnpm tauri signer sign -f "$KEY" --app-version "$v" "$out/$archive" >/dev/null
  [[ -s $out/$archive.sig ]] || die "the archive was not signed"

  say "The disk image"
  local stage; stage=$(mktemp -d)
  ditto "$app" "$stage/Todayd.app"
  ln -s /Applications "$stage/Applications"
  hdiutil create -quiet -volname Todayd -srcfolder "$stage" -format UDZO "$out/$dmg"
  rm -rf "$stage"
  codesign --timestamp -s "$identity" "$out/$dmg"
  if ((notary)); then notarise "$out/$dmg" "$out/$dmg"; fi

  manifest "$v" "https://github.com/$REPO/releases/download/v$v/$archive" "$out/$archive.sig" > "$out/latest.json"
  (cd "$out" && shasum -a 256 "$dmg" "$archive" > SHA256SUMS)
  git rev-parse HEAD > "$out/COMMIT"

  rehearse "$out" "$v" "$archive" "$out/old/Todayd.app"
  rm -rf "$out/old"
  say "Todayd $v is in $out, rehearsed."
  if ((notary)); then echo "Publish it with: scripts/mac-release.sh publish"; else echo "Not notarised: not to be published."; fi
}

publish() {
  local notes=${1:-} v; v=$(version)
  local out=target/mac-release/$v
  [[ -f $out/latest.json ]] || die "no release of $v was built: scripts/mac-release.sh build"
  [[ ! -e $out/NOT-NOTARISED ]] || die "$v was built without notarisation"
  clean_tree
  local commit; commit=$(cat "$out/COMMIT")
  [[ $(git rev-parse HEAD) == "$commit" ]] || die "$v was built from $commit, not the commit checked out: build again"
  git fetch --quiet origin main
  git merge-base --is-ancestor "$commit" origin/main || die "$commit is not on GitHub's main: push it first"
  local how=(--generate-notes)
  [[ -z $notes ]] || how=(--notes-file "$notes")
  # A full release, not a pre-release: releases/latest, which installed apps read, skips those.
  gh release create "v$v" --repo "$REPO" --target "$commit" --title "Todayd $v" --latest "${how[@]}" \
    "$out/Todayd_${v}_aarch64.dmg" "$out/Todayd_${v}_aarch64.app.tar.gz" "$out/latest.json" "$out/SHA256SUMS"
  say "Published. Installed apps find it at https://github.com/$REPO/releases/latest/download/latest.json"
}

case ${1:-} in
  bump) bump "${2:-}" ;;
  build) build_release "${2:-}" ;;
  publish) publish "${2:-}" ;;
  *) sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'; exit 1 ;;
esac
