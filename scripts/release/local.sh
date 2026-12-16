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
node -e '
  const [v, k, e] = process.argv.slice(1);
  console.log(JSON.stringify({ version: v,
    bundle: { resources: { "../target/release/argus": "bin/argus" }, createUpdaterArtifacts: true, macOS: { signingIdentity: "-" } },
    plugins: { updater: { pubkey: k, endpoints: [e] } } }));' \
  "$VERSION" "$(cat "$KEY.pub")" "https://github.com/$RELEASE_REPO/releases/latest/download/latest.json" \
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
scripts/timeout 90 uv run --isolated --with 'jsonschema==4.26.0' python scripts/release/check-helper.py \
  "$bundle/macos/Argus.app/Contents/Resources/bin/argus" "$VERSION"
tarball=$(ls "$bundle"/macos/*.app.tar.gz | head -n1)
[ -f "$tarball.sig" ] || die "updater signature missing; is the signing key right?"
cp "$(ls "$bundle"/dmg/*.dmg | head -n1)" "$OUT/$name.dmg"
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
gh release create "$TAG" --repo "$RELEASE_REPO" --title "Argus $VERSION" --notes-file "$OUT/notes.md" \
  "$OUT/$name.dmg" "$OUT/$name.app.tar.gz" "$OUT/latest.json" "$OUT/install.sh"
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
