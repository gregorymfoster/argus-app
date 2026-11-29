#!/usr/bin/env bash
# One-time release setup, run on Greg's Mac from the repo root: scripts/release/setup.sh
# Creates the update-signing key (kept in ~/.tauri, never committed) and the public
# binaries-only releases repo. Releases run only on this Mac (scripts/release/local.sh): Hydra
# has no GitHub CI (Greg, 2026-11-07), so nothing is stored as Actions secrets any more.
# Safe to re-run: it reuses an existing key and skips what's already done.
set -euo pipefail

RELEASE_REPO=${RELEASE_REPO:-gregorymfoster/argus-releases}
KEY="$HOME/.tauri/argus-updater.key"
PASSWORD_FILE="$KEY.password"

command -v gh >/dev/null || { echo "Needs the GitHub CLI: brew install gh && gh auth login"; exit 1; }
gh auth status >/dev/null 2>&1 || { echo "Run 'gh auth login' first."; exit 1; }

mkdir -p "$HOME/.tauri"
if [ -f "$KEY" ]; then
  echo "Reusing the existing update-signing key at $KEY"
else
  umask 077
  openssl rand -hex 32 > "$PASSWORD_FILE"
  npx --yes @tauri-apps/cli@2 signer generate --ci -p "$(cat "$PASSWORD_FILE")" -w "$KEY" >/dev/null
  echo "Created the update-signing key at $KEY"
fi

if ! gh repo view "$RELEASE_REPO" >/dev/null 2>&1; then
  gh repo create "$RELEASE_REPO" --public --add-readme \
    --description "Downloads and auto-updates for Argus (the source is private)"
  echo "Created the public releases repo $RELEASE_REPO"
fi

echo
echo "Done. Back up $KEY and $PASSWORD_FILE (e.g. in 1Password): without them,"
echo "installed copies of Argus can never update again."
