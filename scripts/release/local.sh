#!/usr/bin/env bash
# Builds and publishes an Argus release from Greg's Mac, free (no GitHub Actions minutes).
# Usage, from the repo root on main: scripts/release/local.sh 0.2.0   (or: just release-local 0.2.0)
# Two halves, so a build can be checked before anyone says go: `--build-only` stops before
# publishing, and `--publish-only` publishes that exact build later (main may have moved on).
# Needs the update-signing key from scripts/release/setup.sh in ~/.tauri and a logged-in gh.
# ARGUS_BUILD_PRIORITY picks how hard the build leans on the Mac (see docs/agents/build-speed.md):
#   gentle (default)  utility QoS + nice: uses the performance cores but yields to whatever Greg is doing
#   background        background QoS: efficiency cores only, the old default, several times slower
#   full              no limits, for when Greg is away or says go
# See docs/release.md.
set -euo pipefail

VERSION="${1:-}"
MODE="${2:-all}"
case "$MODE" in all|--build-only|--publish-only) ;; *) echo "usage: $0 X.Y.Z [--build-only|--publish-only]" >&2; exit 1;; esac
VERSION="${VERSION#v}"
TAG="v$VERSION"
RELEASE_REPO=${RELEASE_REPO:-gregorymfoster/argus-releases}
PLATFORM=darwin-aarch64
KEY="$HOME/.tauri/argus-updater.key"

die() { echo "release: $*" >&2; exit 1; }
step() { echo; echo "== $* ($(date +%H:%M:%S))"; }

echo "$VERSION" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$' || die "usage: $0 X.Y.Z"
[ "$(uname -s)" = Darwin ] || die "builds the Mac app, so run it on the Mac"
cd "$(dirname "$0")/../.."  # Argus root inside Hydra
[ -f "$KEY" ] && [ -f "$KEY.password" ] && [ -f "$KEY.pub" ] || die "no signing key in ~/.tauri: run scripts/release/setup.sh once"
# Only publishing needs gh. A --build-only run without it still builds (the version checks below
# then wait for --publish-only), so a lapsed gh login doesn't stall the build (v0.1.4, 2026-10-20).
GH=1
gh auth status >/dev/null 2>&1 || GH=
[ -n "$GH" ] || [ "$MODE" = --build-only ] || die "run 'gh auth login' first"

OUT="out/release/$TAG"
if [ "$MODE" = --publish-only ]; then
  # Publish exactly what --build-only built and was checked, even if main has moved on since.
  SHA=$(cat "$OUT/built-from" 2>/dev/null) || die "no build of $TAG; run with --build-only first"
else
step "Checking the source is main as pushed"
git fetch -q origin main
[ -z "$(git status --porcelain --untracked-files=no)" ] || die "uncommitted changes; commit or stash them first"
# Pushed, and nothing newer for Argus on main: other Hydra projects may have pushed since.
why=$(scripts/release/source-check.sh) || die "$why"
SHA=$(git rev-parse HEAD)
# The public notes are written by hand, so a release without them stops here, before the build.
[ -f "docs/release-notes/$VERSION.md" ] || die "write docs/release-notes/$VERSION.md first: what's new, for people who use the app (see docs/release.md)"
fi
if [ -z "$GH" ]; then
  echo "release: gh isn't logged in, so the published-version checks wait for --publish-only"
  latest=
elif [ "$(gh release view "$TAG" --repo "$RELEASE_REPO" --json isDraft -q .isDraft 2>/dev/null)" = true ]; then
  # A draft is what an earlier publish left when an upload failed (0.1.44, 2026-12-31): finish it.
  echo "release: $TAG is a draft from an earlier try; publishing fills it in"
  latest=$(gh release view --repo "$RELEASE_REPO" --json tagName -q .tagName 2>/dev/null || true)
elif gh release view "$TAG" --repo "$RELEASE_REPO" >/dev/null 2>&1; then die "$TAG is already published"
else latest=$(gh release view --repo "$RELEASE_REPO" --json tagName -q .tagName 2>/dev/null || true)
fi
if [ -n "$latest" ]; then
  newest=$(printf '%s\n%s\n' "${latest#v}" "$VERSION" | sort -V | tail -n1)
  [ "$newest" = "$VERSION" ] && [ "${latest#v}" != "$VERSION" ] || die "$TAG isn't newer than $latest; installed copies would ignore it"
fi
name="Argus_${VERSION}_aarch64"

if [ "$MODE" != --publish-only ]; then
case "${ARGUS_BUILD_PRIORITY:-gentle}" in
  gentle) PRIO=(taskpolicy -c utility nice -n 10) ;;
  background) PRIO=(taskpolicy -b nice -n 10) ;;
  full) PRIO=() ;;
  *) die "ARGUS_BUILD_PRIORITY must be gentle, background or full" ;;
esac
step "Building Argus $VERSION (${ARGUS_BUILD_PRIORITY:-gentle} priority)"
rm -rf "$OUT" && mkdir -p "$OUT"
# Sign with Greg's Developer ID (scripts/release/signing-setup.sh), so every release has the same
# identity (his Team ID) and Keychain's Always Allow for "Argus Google Drive" carries over. An
# ad-hoc signature ("-") names only this build's code hash: macOS then asks after each update.
SIGN_ID="${ARGUS_SIGNING_IDENTITY:-$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: .*\)"$/\1/p' | head -n1)}"
if [ -z "$SIGN_ID" ]; then
  echo "release: WARNING no Developer ID certificate; signing ad-hoc, so macOS will ask for the Google Drive Keychain item again. See docs/release.md, Signing." >&2
  SIGN_ID=-
fi
# Tauri notarizes by itself when these are set; local.sh notarizes the .dmg with notarytool instead.
unset APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_PATH APPLE_CERTIFICATE
node -e '
  const [v, k, e, id] = process.argv.slice(1);
  console.log(JSON.stringify({ version: v,
    bundle: { resources: { "../target/release/argus": "bin/argus" }, createUpdaterArtifacts: true, macOS: { signingIdentity: id } },
    plugins: { updater: { pubkey: k, endpoints: [e] } } }));' \
  "$VERSION" "$(cat "$KEY.pub")" "https://github.com/$RELEASE_REPO/releases/latest/download/latest.json" "$SIGN_ID" \
  > "$OUT/release.conf.json"
export TAURI_SIGNING_PRIVATE_KEY="$KEY"
TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(cat "$KEY.password")"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD
# Argus's one public Google OAuth client for Drive backup (ADR 0020), built into the engine
# with option_env!. Google's downloaded client JSON stays on this Mac and never in the repo or
# the public mirror. Without it the build still ships; Settings then says Drive sign-in is off.
OAUTH="$HOME/.config/argus/google-oauth.json"
if [ -f "$OAUTH" ]; then
  ARGUS_GOOGLE_DRIVE_CLIENT_ID="$(node -e 'const j=require(process.argv[1]); console.log((j.installed||j).client_id)' "$OAUTH")"
  ARGUS_GOOGLE_DRIVE_CLIENT_SECRET="$(node -e 'const j=require(process.argv[1]); console.log((j.installed||j).client_secret)' "$OAUTH")"
  export ARGUS_GOOGLE_DRIVE_CLIENT_ID ARGUS_GOOGLE_DRIVE_CLIENT_SECRET
else
  echo "release: no $OAUTH, so this build has no Google Drive sign-in" >&2
fi
# Bundle the same engine and protocol as the window, including on a clean Mac.
export ARGUS_RELEASE_VERSION="$VERSION"
"${PRIO[@]}" cargo build --locked --release -p argus-cli
[ "$(target/release/argus --version)" = "argus $VERSION" ] || die "helper version mismatch"
# Tauri signs only the app's own executable; the helper rides along as a resource, and
# notarization rejects any executable not signed with the Developer ID, hardened, timestamped.
if [ "$SIGN_ID" != - ]; then
  codesign --force --options runtime --timestamp -s "$SIGN_ID" target/release/argus || die "couldn't sign the helper"
fi
# npm ci wipes and reinstalls node_modules; skip it when the lockfile hasn't changed since.
scripts/cached app-npm --in app/package.json --in app/package-lock.json --out app/node_modules \
  -- sh -c 'cd app && npm ci --no-audit --no-fund'
# CI=true makes Tauri's bundle_dmg skip its Finder AppleScript (--skip-jenkins). That script
# mounts the .dmg and lays out its window in Finder, which popped an "Argus" disk window up on
# Greg's screen during every release (Greg, 2026-10-19). The .dmg still has Argus.app, the
# Applications link and the volume icon; only the icon positions are left to Finder.
# hdiutil sometimes fails with "Resource busy" while making the .dmg (often Finder holding that
# window open); the Rust build is cached after the first attempt, so a retry only re-bundles.
for attempt in 1 2 3; do
  if (cd app && CI=true ${PRIO[@]+"${PRIO[@]}"} npx tauri build --bundles app,dmg --config "../$OUT/release.conf.json"); then break; fi
  [ "$attempt" = 3 ] && die "build failed three times"
  echo "bundling failed (attempt $attempt), retrying"; sleep 10
done
unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD

step "Collecting the release files"
bundle=app/target/release/bundle
# The identity Keychain remembers: one certificate for every release, not this build's hash.
codesign --verify --deep --strict "$bundle/macos/Argus.app" || die "Argus.app's signature doesn't verify"
req=$(codesign -d -r- "$bundle/macos/Argus.app" 2>&1)
if [ "$SIGN_ID" != - ]; then
  case "$req" in *'identifier "com.gregorymfoster.argus"'*'certificate leaf[subject.OU]'*) ;;
    *) die "Argus.app isn't signed by \"$SIGN_ID\": $req" ;; esac
fi
scripts/timeout 90 uv run --script scripts/release/check-helper.py \
  "$bundle/macos/Argus.app/Contents/Resources/bin/argus" "$VERSION"
tarball=$(ls "$bundle"/macos/*.app.tar.gz | head -n1)
[ -f "$tarball.sig" ] || die "updater signature missing; is the signing key right?"
cp "$(ls "$bundle"/dmg/*.dmg | head -n1)" "$OUT/$name.dmg"
# Notarize the first-install .dmg so Gatekeeper opens it without "Open Anyway" (ADR 0004).
# Updates come through the updater, aren't quarantined, and don't need it.
if [ "$SIGN_ID" != - ]; then
  codesign --force --timestamp -s "$SIGN_ID" "$OUT/$name.dmg"
  # The same App Store Connect API key Recap's release notarizes with (apps/mac/recap/Scripts/release.sh).
  ASC_KEY_ID="${ASC_KEY_ID:-}"
  ASC_ISSUER="${ASC_ISSUER:-}"
  ASC_KEY_PATH="${ASC_KEY_PATH:-$HOME/.appstoreconnect/private_keys/AuthKey_$ASC_KEY_ID.p8}"
  [ -f "$ASC_KEY_PATH" ] || die "no App Store Connect API key at $ASC_KEY_PATH, needed to notarize"
  step "Notarizing the .dmg (usually a few minutes)"
  scripts/timeout 1800 xcrun notarytool submit "$OUT/$name.dmg" \
    --key "$ASC_KEY_PATH" --key-id "$ASC_KEY_ID" --issuer "$ASC_ISSUER" --wait > "$OUT/notarize.log" 2>&1 || true
  cat "$OUT/notarize.log"
  grep -q "status: Accepted" "$OUT/notarize.log" || die "notarization failed; see $OUT/notarize.log"
  xcrun stapler staple "$OUT/$name.dmg" || die "couldn't staple the notarization ticket"
fi
cp "$tarball" "$OUT/$name.app.tar.gz"
node scripts/release/latest-json.mjs --version "$VERSION" --repo "$RELEASE_REPO" --tag "$TAG" \
  --platform "$PLATFORM" --bundle "$name.app.tar.gz" --sig "$tarball.sig" --notes "Argus $VERSION" \
  > "$OUT/latest.json"
scripts/release/notes.sh "$VERSION" "$name.dmg" "$(shasum -a 256 "$OUT/$name.dmg" | cut -d" " -f1)" > "$OUT/notes.md"
echo "$SHA" > "$OUT/built-from"
scripts/release/stamp-install.sh "$VERSION" "$OUT/$name.dmg" "$SHA" > "$OUT/install.sh"
chmod +x "$OUT/install.sh"   # the release doc runs it straight from out/ (0.1.32: Permission denied)
ls -la "$OUT"
fi
if [ "$MODE" = --build-only ]; then echo "Built $TAG in $OUT (app: app/target/release/bundle/macos/Argus.app); publish with --publish-only"; exit 0; fi

# The one-command installer, stamped with this release's .dmg, checksum and default model, so
# it installs exactly what this release ships. Made here too for builds older than it.
if [ ! -f "$OUT/install.sh" ]; then
  scripts/release/stamp-install.sh "$VERSION" "$OUT/$name.dmg" "$SHA" > "$OUT/install.sh.tmp"
  mv "$OUT/install.sh.tmp" "$OUT/install.sh"
fi

step "Publishing $TAG to $RELEASE_REPO"
# As a draft first, then each file on its own with a time limit and three tries, then public only once
# all four are there. One `gh release create` with every file died on "HTTP 408: Upload body timed out"
# for the .dmg after 5:23 and failed 0.1.44's whole 42-minute run (2026-12-31). Installed copies read
# releases/latest, which skips drafts, so they never see a half-uploaded release.
if [ "$(gh release view "$TAG" --repo "$RELEASE_REPO" --json isDraft -q .isDraft 2>/dev/null)" != true ]; then
  gh release create "$TAG" --repo "$RELEASE_REPO" --draft --title "Argus $VERSION" --notes-file "$OUT/notes.md"
fi
for file in "$OUT/$name.dmg" "$OUT/$name.app.tar.gz" "$OUT/latest.json" "$OUT/install.sh"; do
  for attempt in 1 2 3; do
    echo "uploading $(basename "$file") ($(du -h "$file" | cut -f1), try $attempt)"
    if scripts/timeout 600 gh release upload "$TAG" "$file" --repo "$RELEASE_REPO" --clobber; then break; fi
    [ "$attempt" = 3 ] && die "couldn't upload $(basename "$file") after 3 tries; $TAG stays a draft, and a rerun finishes it"
    sleep 15   # sleep-ok: a pause before another upload over the network, not a wait on a condition
  done
done
want=$(for file in "$name.dmg" "$name.app.tar.gz" latest.json install.sh; do echo "$file $(wc -c < "$OUT/$file" | tr -d ' ')"; done | sort)
got=$(gh release view "$TAG" --repo "$RELEASE_REPO" --json assets -q '.assets[] | "\(.name) \(.size)"' | sort)
[ "$want" = "$got" ] || die "the draft's files don't match the build (want: $want; got: $got); $TAG stays a draft"
gh release edit "$TAG" --repo "$RELEASE_REPO" --notes-file "$OUT/notes.md" --draft=false --latest
# Tag the source commit argus/vX.Y.Z in Hydra through the API, so this needs no git push credentials.
"$(git rev-parse --show-toplevel)/tools/release/tag-source.sh" argus "$VERSION" "$SHA" \
  || echo "warning: couldn't tag Hydra as argus/$TAG; the release is published anyway"
scripts/release/dress.sh "$TAG" || echo "warning: couldn't label the release page; run scripts/release/dress.sh $TAG"

step "Checking what installed copies will see"
sleep 5
got=$(curl -fsSL "https://github.com/$RELEASE_REPO/releases/latest/download/latest.json" | node -e \
  'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>console.log(JSON.parse(s).version))')
[ "$got" = "$VERSION" ] || die "latest.json says $got, expected $VERSION"
echo "Published: https://github.com/$RELEASE_REPO/releases/tag/$TAG"
