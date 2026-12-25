#!/usr/bin/env bash
# Makes a build of the iPhone app for TestFlight and the App Store, on a Mac
# with Xcode signed in to the developer's team. Each step is asked for by itself:
#
#   scripts/ios-release.sh build     builds and checks the commit checked out; sends nothing
#   scripts/ios-release.sh check     has Apple look over what `build` made, without keeping it
#   scripts/ios-release.sh upload    sends what `build` made to App Store Connect, after a yes typed here
#
# `build --try` signs it for the team's own phones instead and takes the tree as it is: to try the rest;
# what it makes can't be sent.
#
# What `build` leaves in target/ios-release/<version>-<build>/: Todayd.ipa, and COMMIT.
#
# The version is the workspace's (Cargo.toml; `scripts/mac-release.sh bump`). The build is the number of
# commits behind the one built: App Store Connect takes a build of a version once, and each commit's is higher.
#
# Needs, on this Mac and never in the repository (~/.config/todayd/ios/release.env, or the environment):
#   APPLE_DEVELOPMENT_TEAM   the team's ID
#   APPLE_API_KEY            for `check` and `upload`: the ID of an App Store Connect API key, whose file is
#                            ~/.appstoreconnect/private_keys/AuthKey_<ID>.p8
#   APPLE_API_ISSUER         for `check` and `upload`: the key's issuer ID
# docs/epics/beta-ios.md, "Releases", has the first time's steps.
set -euo pipefail
cd "$(dirname "$0")/.."

ENV_FILE=~/.config/todayd/ios/release.env
PROJECT=src-tauri/gen/apple
IPA=$PROJECT/build/arm64/Todayd.ipa
OUT=target/ios-release

die() { echo "ios-release: $*" >&2; exit 1; }
say() { echo "== $*"; }
version() { sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1; }
number() { git rev-list --count HEAD; }
plist() { /usr/libexec/PlistBuddy -c "Print :$2" "$1/Info.plist"; }

if [[ -f $ENV_FILE ]]; then set -a; . "$ENV_FILE"; set +a; fi

build() {
  local method=app-store-connect
  case ${1:-} in
    "") [[ -z $(git status --porcelain) ]] || die "the tree has changes: commit them first" ;;
    --try) method=debugging ;;
    *) die "build takes only --try" ;;
  esac
  [[ $(uname -s) == Darwin ]] || die "only a Mac builds for an iPhone"
  [[ -n ${APPLE_DEVELOPMENT_TEAM:-} ]] || die "no APPLE_DEVELOPMENT_TEAM (in $ENV_FILE)"
  # Tauri writes the team and the version into the Xcode project: put back after, so nothing of one's own may be in it.
  [[ -z $(git status --porcelain -- "$PROJECT") ]] || die "$PROJECT has changes: commit them first"
  local v n; v=$(version); n=$(number)

  say "Todayd $v, build $n"
  trap 'git checkout --quiet -- "$PROJECT"' EXIT
  rm -f "$IPA"
  # The build leaves the Mac usable: low priority, four jobs.
  # Without the upload's key, which Tauri would take as the one to sign with: Xcode's account signs.
  env -u APPLE_API_KEY -u APPLE_API_ISSUER CARGO_BUILD_JOBS=4 nice -n 19 mise exec -- pnpm tauri ios build --ci --target aarch64 --export-method "$method" \
    --config "{\"version\":\"$v\",\"bundle\":{\"iOS\":{\"bundleVersion\":\"$n\"}}}"
  [[ -f $IPA ]] || die "the build left no $IPA"

  say "Looking it over"
  local seen; seen=$(mktemp -d)
  unzip -q "$IPA" -d "$seen"
  local app=$seen/Payload/Todayd.app
  [[ $(plist "$app" CFBundleShortVersionString) == "$v" ]] || die "the app says it is $(plist "$app" CFBundleShortVersionString), not $v"
  [[ $(plist "$app" CFBundleVersion) == "$n" ]] || die "the app says it is build $(plist "$app" CFBundleVersion), not $n"
  [[ -f $app/PrivacyInfo.xcprivacy ]] || die "the app has no privacy manifest: App Store Connect refuses it"
  codesign --verify --deep --strict "$app"
  local dir=$OUT/$v-$n
  rm -rf "$dir"; mkdir -p "$dir"
  cp "$IPA" "$dir/"
  git rev-parse HEAD > "$dir/COMMIT"
  if [[ $method == debugging ]]; then
    touch "$dir/NOT-FOR-APPLE"
    say "$dir/Todayd.ipa, for the team's own phones: not to be sent."
  else
    say "$dir/Todayd.ipa. Nothing was sent. Next: scripts/ios-release.sh check, then upload"
  fi
  rm -rf "$seen"
}

# The build made of the commit checked out, and what sending it needs.
made() {
  dir=$OUT/$(version)-$(number)
  [[ -f $dir/Todayd.ipa && $(cat "$dir/COMMIT") == "$(git rev-parse HEAD)" ]] || die "no build of this commit: scripts/ios-release.sh build"
  [[ ! -e $dir/NOT-FOR-APPLE ]] || die "that build was made with --try: build again without it"
  [[ -n ${APPLE_API_KEY:-} && -n ${APPLE_API_ISSUER:-} ]] || die "no APPLE_API_KEY and APPLE_API_ISSUER (in $ENV_FILE)"
}

apple() { xcrun altool "$1" -f "$dir/Todayd.ipa" --type ios --api-key "$APPLE_API_KEY" --api-issuer "$APPLE_API_ISSUER"; }

check() {
  made
  apple --validate-app
}

upload() {
  made
  local yes
  read -r -p "Send $dir/Todayd.ipa to App Store Connect? A build can't be taken back, only expired. Type yes: " yes || true
  [[ $yes == yes ]] || die "not sent"
  apple --upload-app
  say "Sent. It shows under TestFlight in App Store Connect once Apple has processed it."
}

case ${1:-} in
  build) build "${2:-}" ;;
  check) check ;;
  upload) upload ;;
  *) sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//'; exit 1 ;;
esac
