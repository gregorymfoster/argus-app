#!/usr/bin/env bash
# Is this checkout the source an Argus release should build from? It is when HEAD is on
# origin/main (pushed) and origin/main holds nothing newer for Argus. Commits other Hydra
# projects pushed after HEAD don't count: on 2026-11-28 five Breathwork commits landed during
# 0.1.23's 36 minutes of checks, and the build refused because HEAD was no longer origin/main.
# Run after `git fetch origin main`. Prints why and exits 1 when it isn't.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
# What an Argus build reads: the app, and the tsconfig base its UI extends.
PATHS=(apps/mac/argus packages/ts)

git merge-base --is-ancestor HEAD origin/main || { echo "HEAD isn't on origin/main; push it, or check out main and pull first"; exit 1; }
git diff --quiet HEAD origin/main -- "${PATHS[@]}" || { echo "origin/main has newer Argus changes than HEAD; pull first"; exit 1; }
