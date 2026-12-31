#!/usr/bin/env bash
# Is this checkout the source an Argus release should build from? It is when HEAD is on
# origin/main (pushed) and origin/main holds nothing newer for Argus. Commits other Hydra
# projects pushed after HEAD don't count: on 2026-11-28 five Breathwork commits landed during
# 0.1.23's 36 minutes of checks, and the build refused because HEAD was no longer origin/main.
# The release watcher sets RELEASE_COMMIT to the commit whose trailer asked for the release. Then
# HEAD must hold that commit and be on origin/main, and Argus commits that land on main during the
# run don't count: on 2026-12-05 0.1.30 passed 58 minutes of checks and was then refused because
# six Argus commits had landed meanwhile. What ships is still pushed (on main) and ui-gate stamped
# (checked separately against HEAD's tree).
# Run after `git fetch origin main`. Prints why and exits 1 when it isn't.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
# What an Argus build reads: the app, and the tsconfig base its UI extends.
PATHS=(apps/mac/argus packages/ts)

git merge-base --is-ancestor HEAD origin/main || { echo "HEAD isn't on origin/main; push it, or check out main and pull first"; exit 1; }
if [ -n "${RELEASE_COMMIT:-}" ]; then
  git merge-base --is-ancestor "$RELEASE_COMMIT" HEAD && exit 0
  # Or HEAD is the older commit the request's ui-gate stamp checked (scripts/release/gated-source).
  stamp=apps/mac/argus/release/ui-gate.txt
  if git merge-base --is-ancestor HEAD "$RELEASE_COMMIT" && git cat-file -e "$RELEASE_COMMIT:$stamp" 2>/dev/null \
    && [ "$(git show "$RELEASE_COMMIT:$stamp" | grep -E '^(prototype|engine) ')" = "$(printf 'prototype %s\nengine %s' \
      "$(git rev-parse -q --verify HEAD:apps/mac/argus/prototype)" "$(git rev-parse -q --verify HEAD:apps/mac/argus/engine)")" ]; then
    exit 0
  fi
  echo "HEAD doesn't hold the release request $RELEASE_COMMIT, and isn't the commit its ui-gate stamp checked"; exit 1
fi
git diff --quiet HEAD origin/main -- "${PATHS[@]}" || { echo "origin/main has newer Argus changes than HEAD; pull first"; exit 1; }
