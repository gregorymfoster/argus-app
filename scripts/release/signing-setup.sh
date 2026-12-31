#!/usr/bin/env bash
# One-time, on Greg's Mac, in Terminal, after Apple approves the Developer Program membership
# and Xcode has made a "Developer ID Application" certificate (docs/release.md, "Signing"):
#   apps/mac/argus/scripts/release/signing-setup.sh
# 1. Finds the Developer ID certificate and signs a scratch file with it, so macOS asks now,
#    while Greg is at the keyboard, whether codesign may use the key: click Always Allow. The
#    release watcher signs unattended and would otherwise hang on that prompt.
# Notarization needs nothing here: it uses the App Store Connect API key Recap's release uses.
# Why Developer ID (Greg, 2026-12-30): ad-hoc builds are identified by their exact code hash, so
# the Keychain treated each release as a new app and kept asking for "Argus Google Drive".
# Safe to re-run.
set -euo pipefail

die() { echo "signing-setup: $*" >&2; exit 1; }
[ "$(uname -s)" = Darwin ] || die "run this on the Mac"

id=$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: .*\)"$/\1/p' | head -n1)
[ -n "$id" ] || die "no \"Developer ID Application\" certificate yet. In Xcode: Settings › Accounts › your team › Manage Certificates › + › Developer ID Application"
team=$(echo "$id" | sed -n 's/.*(\([A-Z0-9]*\))$/\1/p')
echo "Found: $id"

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cp /usr/bin/true "$dir/argus-signing-test"
echo "Test-signing a scratch file. If macOS asks about codesign and your key, enter your password and click Always Allow."
codesign --force --options runtime --timestamp -s "$id" "$dir/argus-signing-test" \
  || die "codesign failed; see above"
codesign --verify --strict "$dir/argus-signing-test"
echo "Signing works."


echo
echo "Done. The next Argus release is signed with your Developer ID and notarized. When that"
echo "build first opens, macOS asks once more for \"Argus Google Drive\": enter your password"
echo "and click Always Allow. Later updates keep the same identity, so it won't ask again."
