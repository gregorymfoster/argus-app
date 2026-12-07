#!/usr/bin/env bash
# source-check.sh against a throwaway remote: other projects' pushes pass, Argus's don't.
set -euo pipefail
# The release watcher exports RELEASE_COMMIT into the whole run (2026-12-05: 0.1.30 failed here);
# only the cases below that set it should take the watcher branch.
unset RELEASE_COMMIT
CHECK="$(cd "$(dirname "$0")" && pwd)/source-check.sh"
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.com GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.com

git init -q --bare -b main "$T/remote.git"
git clone -q "$T/remote.git" "$T/mac" 2>/dev/null
cd "$T/mac"
git checkout -q -b main
mkdir -p apps/mac/argus apps/ios/breathwork packages/ts
echo 1 > apps/mac/argus/a; echo 1 > apps/ios/breathwork/b; echo 1 > packages/ts/c
git add -A && git commit -q -m first && git push -q origin main 2>/dev/null

# Someone else's clone pushes `file` while the Mac's stays where it was.
push_elsewhere() {
  rm -rf "$T/other" && git clone -q "$T/remote.git" "$T/other"
  (cd "$T/other" && git checkout -q main && echo 2 >> "$1" && git commit -q -am "touch $1" && git push -q origin main 2>/dev/null)
  git fetch -q origin main
}
fails=0
expect() { # expect ok|refuse what
  if bash "$CHECK" >/dev/null 2>&1; then got=ok; else got=refuse; fi
  if [ "$got" = "$1" ]; then echo "ok   $2"; else echo "FAIL $2 (wanted $1, got $got)"; fails=1; fi
}

git fetch -q origin main
expect ok "HEAD at origin/main"
push_elsewhere apps/ios/breathwork/b
expect ok "another project pushed after HEAD"
push_elsewhere apps/mac/argus/a
expect refuse "Argus changed on main after HEAD"
git merge -q --ff-only origin/main
expect ok "pulled"
push_elsewhere packages/ts/c
expect refuse "the tsconfig base Argus extends changed on main"
git merge -q --ff-only origin/main
echo 3 >> apps/mac/argus/a && git commit -q -am local
expect refuse "a commit that was never pushed"

# The watcher: main moving on during the run is fine, as long as HEAD holds the request.
git fetch -q origin main && git reset -q --hard origin/main
request=$(git rev-parse HEAD)
push_elsewhere apps/mac/argus/a
RELEASE_COMMIT=$request expect ok "watcher run: Argus changed on main after its request"
RELEASE_COMMIT=$(git rev-parse origin/main) expect refuse "watcher run: HEAD lacks the request"
git checkout -q --detach HEAD && echo 4 >> apps/mac/argus/a && git commit -q -am unpushed
RELEASE_COMMIT=$request expect refuse "watcher run: a commit that was never pushed"
exit $fails
