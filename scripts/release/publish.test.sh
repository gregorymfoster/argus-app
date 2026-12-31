#!/usr/bin/env bash
# local.sh --publish-only against a fake gh: an upload that times out is tried again, a release stays a
# draft until every file is there, and a rerun finishes a leftover draft (0.1.44, 2026-12-31: one
# `gh release create` with all four files died on an HTTP 408 for the .dmg and failed the whole run).
set -euo pipefail
ARGUS="$(cd "$(dirname "$0")/../.." && pwd)"
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin" "$T/home/.tauri" "$T/gh"
touch "$T/home/.tauri/argus-updater.key" "$T/home/.tauri/argus-updater.key.password" "$T/home/.tauri/argus-updater.key.pub"
cat > "$T/bin/uname" <<'EOF'
#!/bin/sh
echo Darwin
EOF
# A fake GitHub with one release, v9.9.9, kept in $GHS: `draft` (true/false/absent) and one file per asset.
# FAIL_UPLOADS=N makes the first N uploads of the .dmg time out.
cat > "$T/bin/gh" <<'EOF'
#!/usr/bin/env bash
S=$GHS
echo "gh $*" >> "$S/calls"
case "$1 $2" in
  "auth status") exit 0 ;;
  "release view")
    if [ "${3:-}" != v9.9.9 ]; then echo v9.9.8; exit 0; fi   # the latest published release
    [ -f "$S/draft" ] || exit 1
    case "$*" in
      *isDraft*) cat "$S/draft" ;;
      *assets*) for f in "$S"/assets/*; do [ -f "$f" ] && echo "$(basename "$f") $(wc -c < "$f" | tr -d ' ')"; done ;;
    esac ;;
  "release create") [[ "$*" == *--draft* ]] || { echo "published without a draft" >&2; exit 1; }
    echo true > "$S/draft"; mkdir -p "$S/assets" ;;
  "release upload")
    [ "$(cat "$S/draft")" = true ] || exit 1
    if [[ "$4" == *.dmg ]] && [ "$(cat "$S/fails" 2>/dev/null || echo 0)" -gt 0 ]; then
      echo $(( $(cat "$S/fails") - 1 )) > "$S/fails"; echo "HTTP 408: Upload body timed out due to inactivity" >&2; exit 1
    fi
    cp "$4" "$S/assets/" ;;
  "release edit") [[ "$*" == *--draft=false* ]] && echo false > "$S/draft" ;;
  *) exit 0 ;;
esac
EOF
cat > "$T/bin/curl" <<'EOF'
#!/bin/sh
echo '{"version":"9.9.9"}'
EOF
cat > "$T/bin/sleep" <<'EOF'
#!/bin/sh
EOF
chmod +x "$T/bin/"*
OUT="$ARGUS/out/release/v9.9.9"
rm -rf "$OUT"; mkdir -p "$OUT"
for f in Argus_9.9.9_aarch64.dmg Argus_9.9.9_aarch64.app.tar.gz latest.json install.sh; do head -c 100 /dev/urandom > "$OUT/$f"; done
echo notes > "$OUT/notes.md"; git -C "$ARGUS" rev-parse HEAD > "$OUT/built-from"

fails=0
publish() { # publish FAIL_UPLOADS -> exit code
  echo "$1" > "$T/gh/fails"
  (cd "$ARGUS" && HOME="$T/home" PATH="$T/bin:$PATH" GHS="$T/gh" RELEASE_REPO=o/r \
    scripts/release/local.sh 9.9.9 --publish-only > "$T/log" 2>&1) && echo 0 || echo 1
}
check() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1 (wanted $2, got $3)"; tail -5 "$T/log"; fails=1; fi; }

check "one timed-out upload is tried again and the release goes public" 0 "$(publish 1)"
check "public with all four files" "false 4" "$(cat "$T/gh/draft") $(ls "$T/gh/assets" | wc -l | tr -d ' ')"

rm -rf "$T/gh/"*
check "three timed-out uploads fail the run" 1 "$(publish 3)"
check "and leave a draft, never a public release" true "$(cat "$T/gh/draft")"
check "a rerun finishes the draft" 0 "$(publish 0)"
check "without making a second release" 1 "$(grep -c 'release create' "$T/gh/calls")"
check "public with all four files after the rerun" "false 4" "$(cat "$T/gh/draft") $(ls "$T/gh/assets" | wc -l | tr -d ' ')"
check "a published release isn't published again" 1 "$(publish 0)"
rm -rf "$OUT"
exit $fails
