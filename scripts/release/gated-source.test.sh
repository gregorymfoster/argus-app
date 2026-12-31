#!/usr/bin/env bash
# gated-source, `ui-gate --verify` and source-check.sh together, against a throwaway remote: a release
# builds the commit its ui-gate stamp checked when prototype/ or engine/ moved on after it, and
# nothing else.
set -euo pipefail
unset RELEASE_COMMIT
HERE="$(cd "$(dirname "$0")" && pwd)"
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.com GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.com

git init -q --bare -b main "$T/remote.git"
git clone -q "$T/remote.git" "$T/mac" 2>/dev/null
cd "$T/mac"
git checkout -q -b main
A=apps/mac/argus
mkdir -p $A/prototype $A/engine $A/cli $A/release $A/docs/release-notes $A/scripts/release packages/ts
cp "$HERE/gated-source" "$HERE/source-check.sh" $A/scripts/release/
cp "$HERE/../ui-gate" $A/scripts/
echo 1 > $A/prototype/p; echo 1 > $A/engine/e; echo 1 > $A/cli/c; echo 1 > packages/ts/t
git add -A && git commit -q -m first && git push -q origin main 2>/dev/null

commit() { git add -A && git commit -q -m "$1" && git push -q origin main 2>/dev/null; git rev-parse HEAD; }
# What scripts/ui-gate writes when it passes at HEAD.
stamp_here() {
  { echo "# stamp"; echo "prototype $(git rev-parse HEAD:$A/prototype)"; echo "engine $(git rev-parse HEAD:$A/engine)"
    echo "passed 2026-12-31 10:24 ET at $(git rev-parse HEAD)"; }
}
fails=0
check() { # check WHAT WANT GOT
  if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1 (wanted $2, got $3)"; fails=1; fi
}
# Runs the release's first steps the way the watcher does, at request $1. Prints the commit it would build,
# then whether ui-gate --verify and source-check.sh accept it.
release_at() {
  git checkout -q --detach "$1"
  (cd $A && RELEASE_COMMIT=$1 scripts/release/gated-source "${2:-9.9.9}" >/dev/null)
  git rev-parse HEAD
  if (cd $A && RELEASE_COMMIT=$1 scripts/ui-gate --verify >/dev/null 2>&1); then echo verify-ok; else echo verify-refused; fi
  git fetch -q origin main
  if RELEASE_COMMIT=$1 bash $A/scripts/release/source-check.sh >/dev/null 2>&1; then echo source-ok; else echo source-refused; fi
}

# 1. Nothing landed during the gate: the request itself is built.
gated=$(git rev-parse HEAD)
stamp_here > $A/release/ui-gate.txt; echo "- notes" > $A/docs/release-notes/9.9.9.md
request=$(commit "release 9.9.9")
check "request matches its stamp: built as is" "$request verify-ok source-ok" "$(release_at "$request" | xargs)"

# 2. An engine push lands during the gate: the stamped commit is built, notes come along.
git checkout -q main && git reset -q --hard origin/main
echo 5 >> $A/prototype/p; commit "the change the gate checks, so the gated commit's own stamp is stale" >/dev/null
gated=$(git rev-parse HEAD)
stamp_here > $T/stamp
echo 2 >> $A/engine/e; commit "another thread's engine change" >/dev/null
echo 3 >> $A/cli/c; commit "another thread's cli change" >/dev/null
cp $T/stamp $A/release/ui-gate.txt; echo "- more" > $A/docs/release-notes/9.9.10.md
request=$(commit "release 9.9.10")
got=$(release_at "$request" 9.9.10 | xargs)
check "engine moved after the gate: the gated commit is built" "$gated verify-ok source-ok" "$got"
check "the request's notes come along" "- more" "$(cat $A/docs/release-notes/9.9.10.md 2>/dev/null)"
(cd $A && RELEASE_COMMIT=$request scripts/release/gated-source 9.9.10 >/dev/null)
check "a second run (ship, then release-candidate) stays on the gated commit" "$gated" "$(git rev-parse HEAD)"
rm -f $A/docs/release-notes/9.9.10.md

# 3. A stamp whose trees its named commit doesn't have: nothing switches and the release refuses.
git checkout -q main && git reset -q --hard origin/main
{ grep -v '^engine ' $T/stamp; echo "engine $(git rev-parse HEAD:$A/cli)"; } > $A/release/ui-gate.txt
request=$(commit "release with a stamp that matches nothing")
check "stamp matches no commit: refused" "$request verify-refused source-ok" "$(release_at "$request" | xargs)"

# 4. A stamp naming a commit off the request's history: refused.
git checkout -q main && git reset -q --hard origin/main
side=$(git commit-tree "HEAD^{tree}" -m side)
{ grep -v '^passed' $T/stamp; echo "passed 2026-12-31 10:24 ET at $side"; } > $A/release/ui-gate.txt
request=$(commit "release stamped off history")
check "stamped commit off the history: refused" "$request verify-refused source-ok" "$(release_at "$request" | xargs)"

# 5. A stamped commit from before gated-source existed: left alone, refused as before.
git checkout -q main && git reset -q --hard origin/main
git rm -q $A/scripts/release/gated-source && commit "pretend gated-source didn't exist yet" >/dev/null
old=$(git rev-parse HEAD); old_stamp=$(stamp_here)
git checkout -q "$request" -- $A/scripts/release/gated-source && commit "gated-source again" >/dev/null
echo 4 >> $A/engine/e; commit "engine change" >/dev/null
echo "$old_stamp" > $A/release/ui-gate.txt
request=$(commit "release stamped on an old commit")
check "stamped commit predates gated-source: refused" "$request verify-refused source-ok" "$(release_at "$request" | xargs)"

# 6. source-check alone: an older commit the stamp doesn't name is refused.
git checkout -q main && git reset -q --hard origin/main
request=$(git rev-parse HEAD)
git checkout -q --detach "$gated"
if RELEASE_COMMIT=$request bash $A/scripts/release/source-check.sh >/dev/null 2>&1; then got=ok; else got=refused; fi
check "source-check: an older commit the stamp doesn't name" refused "$got"
exit $fails
