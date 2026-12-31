# Argus task runner. See docs/commands.md (AGENTS.md "Commands" has the short version).

default:
    @just --list

# Long steps run under scripts/progress: heartbeat every 60 s, a stall watchdog, logs and a one-line
# status per step in out/logs/. `just status` shows them all (what agents check, at most every 5 min).
status:
    @scripts/progress status

# What the Rust checks depend on: `scripts/cached` skips clippy and tests when none of it changed since they last passed (docs-only changes, re-runs after a failed push). ARGUS_NO_CACHE=1 forces them.
rust_inputs := "--in Cargo.toml --in Cargo.lock --in engine --in cli --in fixtures --in docs/mcp.md --stat fixtures/raw --stat fixtures/raw-a7rv --stat fixtures/bench-raw --key 'rustc -vV' --key 'env | grep -e ^ARGUS_ -e ^RUSTFLAGS | sort'"

# Format, lint and test everything (incl. golden images), plus lock-lint (no lock held across rayon work, docs/agents/concurrency.md).
# Uses the `fast` profile (release speed, no LTO): a one-file engine edit rebuilds in seconds, not minutes.
check:
    @scripts/cloud-ensure
    scripts/progress fmt -- cargo fmt --all -- --check
    scripts/cached clippy {{rust_inputs}} -- scripts/progress clippy -- cargo clippy --workspace --all-targets --profile fast -- -D warnings
    scripts/cached test {{rust_inputs}} --in scripts/test-parallel -- scripts/progress test -- scripts/test-parallel --workspace --profile fast
    # The helper an AI app starts, by hand-written protocol: the guide comes first, every schema is valid.
    scripts/cached check-helper {{rust_inputs}} --in scripts/release/check-helper.py -- sh -c 'cargo build -q --profile fast -p argus-cli && uv run -q --script scripts/release/check-helper.py target/fast/argus "$(target/fast/argus --version | cut -d" " -f2)"'
    scripts/cached install-sh --in scripts/release/install.sh --in scripts/release/install.test.sh --in scripts/release/stamp-install.sh -- scripts/release/install.test.sh
    scripts/cached release-source --in scripts/release/source-check.sh --in scripts/release/source-check.test.sh --in scripts/release/gated-source --in scripts/release/gated-source.test.sh --in scripts/ui-gate --in scripts/release/local.sh --in scripts/release/publish.test.sh -- sh -c 'scripts/release/source-check.test.sh && scripts/release/gated-source.test.sh && scripts/release/publish.test.sh'
    # TLA+ models (docs/formal.md): every rule holds and each catches its mutation; reruns only when formal/ changes, then flags covered code past its sync commit.
    scripts/cached formal --in formal --in scripts/formal -- sh -c 'scripts/formal && scripts/formal --mutations'
    @scripts/formal --stale
    scripts/cached lock-lint --in engine/src --in cli/src --in app/src --in scripts/lock-lint.py -- python3 scripts/lock-lint.py
    # The UI's TypeScript, so a broken type in prototype/ fails the push and not the release build (~9 s, skipped when prototype/ is unchanged).
    scripts/cached prototype-npm --in prototype/package.json --in prototype/package-lock.json --out prototype/node_modules -- sh -c 'cd prototype && npm install --no-audit --no-fund --silent'
    # Lightroom's XMP settings as Recipe units (its Tint was read as an offset until 2026-12-30).
    scripts/cached crs --in bench/crs.py -- python3 -m doctest bench/crs.py
    scripts/cached typecheck --in prototype/src --in prototype/tsconfig.json --in prototype/package-lock.json --in prototype/vite.config.ts -- sh -c 'cd prototype && npx tsc -b'
    @sh -c 'bad=$(grep -rl "@tauri-apps" prototype/src | grep -vE "prototype/src/data/(backend|shell)[.]ts$"); [ -z "$bad" ] || { echo "seam-lint: only data/backend.ts (engine) and data/shell.ts (app shell) may import @tauri-apps: $bad"; exit 1; }'
    # Seams point down (AGENTS.md): only the layers above the tool layer may name crate::tools. Domain modules get what they share from the Library or each other.
    @sh -c 'bad=$(grep -rlE "crate::tools\b" engine/src --include=*.rs | grep -vE "^engine/src/(tools/|jobs/|commands[.]rs|libraries[.]rs|suggest[.]rs|usage[.]rs)"); [ -z "$bad" ] || { echo "seam-lint: domain modules must not call crate::tools (the tool layer sits on top of them; move what they need down): $bad"; exit 1; }'
    # What Usage reports may send (ADR 0018): reads never become events and free text never leaves.
    scripts/cached analytics-events --in prototype/src/analytics --in prototype/scripts/analytics-events.test.mjs -- node --test prototype/scripts/analytics-events.test.mjs
    # Moments are named by capture time: the clock parser and its fallback.
    scripts/cached finish --in prototype/src/domain/moments.ts --in prototype/scripts/finish.test.mjs -- node --test prototype/scripts/finish.test.mjs
    scripts/cached moment-time --in prototype/src/data/momentTime.ts --in prototype/scripts/moment-time.test.mjs -- node --test prototype/scripts/moment-time.test.mjs
    scripts/cached meter-share --in prototype/src/data/meterShare.ts --in prototype/scripts/meter-share.test.mjs -- node --test prototype/scripts/meter-share.test.mjs
    # Same-named Shoots keep their places in the sidebar whichever one is open.
    scripts/cached shoot-order --in prototype/src/domain/shootOrder.ts --in prototype/scripts/shoot-order.test.mjs -- node --test prototype/scripts/shoot-order.test.mjs
    scripts/cached loupe-back --in prototype/src/domain/loupeBack.ts --in prototype/scripts/loupe-back.test.mjs -- node --test prototype/scripts/loupe-back.test.mjs
    # A drag is drawn sharp when this Mac keeps up, small when it does not.
    scripts/cached drag-edge --in prototype/src/domain/dragEdge.ts --in prototype/scripts/drag-edge.test.mjs -- node --test prototype/scripts/drag-edge.test.mjs
    # The Edit view asks for the pixels the screen shows, at Fit too (soft on Retina until 2026-12-30).
    scripts/cached frame-edge --in prototype/src/domain/frameEdge.ts --in prototype/scripts/frame-edge.test.mjs -- node --test prototype/scripts/frame-edge.test.mjs
    # The Library write queue: in order, and a write that never finishes says so.
    scripts/cached write-queue --in prototype/src/data/writeQueue.ts --in prototype/scripts/write-queue.test.mjs -- node --test prototype/scripts/write-queue.test.mjs
    # Settings' "When heavy AI runs": each answer reads back as itself from any settings.
    scripts/cached when-ai --in prototype/src/settings/whenAi.ts --in prototype/scripts/when-ai.test.mjs -- node --test prototype/scripts/when-ai.test.mjs
    # Check scripts' temp folders go away however the script ends (28 GB leaked by 2026-12-02).
    scripts/cached scratch --in prototype/scripts -- node --test prototype/scripts/scratch.test.mjs
    # Screens don't branch on LIVE (architecture review 2026-12-04, proposal 2): the live/demo choice lives in data/ and store/. A ratchet: the count may only go down; lower the number in the file when it does.
    @sh -c 'n=$(grep -rwo LIVE prototype/src/screens prototype/src/ui prototype/src/settings prototype/src/App.tsx | wc -l); max=$(cat prototype/scripts/live-branches-max.txt); if [ "$n" -gt "$max" ]; then echo "live-branches: $n LIVE mentions in screens, ui and settings, over $max. Put the live/demo choice in a data/ function or store/library.tsx dispatch instead."; exit 1; elif [ "$n" -lt "$max" ]; then echo "live-branches: $n, under $max; lower prototype/scripts/live-branches-max.txt"; fi'
    scripts/cached design-lint --in prototype/src --in prototype/scripts/design-lint.mjs --in prototype/scripts/design-lint-baseline.json -- node prototype/scripts/design-lint.mjs
    @scripts/progress slower
    @scripts/pstack-update --warn
    @ls fixtures/raw/*.ARW >/dev/null 2>&1 || echo "warning: fixtures/raw is empty, so golden and RAW tests were SKIPPED (see AGENTS.md for getting the RAWs)"

# Move the pstack plugin pin in .claude/settings.json to its latest tag (`just check` warns when one is out).
pstack-update:
    scripts/pstack-update --bump

# Render a RAW to out/<stem>.jpg (JPEG q90 by default) and print timings. e.g. `just render fixtures/raw/DSC03945.ARW --long-edge 2048`
render file *args:
    scripts/progress build-cli -- cargo build --profile fast -p argus-cli
    ./target/fast/argus render {{file}} {{args}}

# Prototype against a real Library: bridge + Vite smoke test with screenshots. e.g. `just live ~/tmp/argus-lib`, or one flow in ~20 s: `just live ~/tmp/argus-lib --only zoom,flags`
live library *args:
    scripts/progress build-cli -- cargo build --profile fast -p argus-cli
    cd prototype && ../scripts/progress live -- npm run live {{library}} {{args}}

# Crawl every main screen on a real Library with no model running: fails on page errors, console errors and engine calls that error. Shots in prototype/out/shots/explore-*.png.
explore library:
    scripts/progress build-cli -- cargo build --profile fast -p argus-cli
    cd prototype && PW_CHROMIUM="${PW_CHROMIUM:-$(ls -d /opt/pw-browsers/chromium-*/chrome-linux64/chrome 2>/dev/null | tail -1)}" ../scripts/progress explore -- node scripts/explore.mjs {{library}}

# Keyboard fuzz on a real Library: seeded flag, star, move, Undo and Redo keys as fast as a person mashing them, then checks the Library agrees (undo all = start, redo all = end). e.g. `just fuzz ~/tmp/argus-lib 7 300`. Shots in prototype/out/shots/fuzz-*.png.
fuzz library seed="1" steps="300":
    scripts/progress build-cli -- cargo build --profile fast -p argus-cli
    cd prototype && PW_CHROMIUM="${PW_CHROMIUM:-$(ls -d /opt/pw-browsers/chromium-*/chrome-linux64/chrome 2>/dev/null | tail -1)}" ../scripts/progress fuzz -- node scripts/fuzz.mjs {{library}} {{seed}} {{steps}}

# Dummy-data screenshots of every screen, then a pixel diff against the blessed set (cloud only: Linux Chromium baselines in /mnt/project-files/baselines/shots). e.g. `just shots cull`
shots *filters:
    cd prototype && ../scripts/progress shots -- node scripts/shots.mjs {{filters}}
    cd prototype && node scripts/shot-diff.mjs

# Accept the current shots as the baselines (all, or names containing these words).
shots-bless *names:
    cd prototype && node scripts/shot-diff.mjs --bless {{names}}

# Every main screen at Greg's window widths (1280 and 1500 px, and 1280 at 125% zoom), demo data: fails when a header or footer wraps or clips. Shots in prototype/out/shots/layout-*.png.
layout:
    cd prototype && ../scripts/progress layout -- node scripts/layout.mjs

# The heavy UI checks a release requires (cloud, ~8 min, in two waves): `just layout`, every shot and smoke flow with the layout and stall checks, `shoot-look-check`, `framing-check`, `ask-check` and `mac-e2e` in Chromium. A step that passed on the same app code is skipped on a rerun. On green it writes release/ui-gate.txt for this commit's prototype/ and engine/; commit and land it. `just release-candidate` refuses without a matching stamp.
ui-gate:
    scripts/progress ui-gate --stall 1200 -- scripts/ui-gate

# Import from a fake card of the sample RAWs against the real engine (mock local model): source and New/All menus, time and space, the grid filling while it imports, and the width check on the real Library.
import-check:
    scripts/progress build-cli -- cargo build --profile fast -p argus-cli
    cd prototype && ../scripts/progress import-check -- node scripts/import-check.mjs

# Apply look to Shoot against the real engine: the offer after a hand edit, the popover drawing every frame, Apply as one Undo, then Crop like this.
shoot-look-check:
    scripts/progress build-cli -- cargo build --profile fast -p argus-cli
    cd prototype && ../scripts/progress shoot-look-check -- node scripts/shoot-look-check.mjs

# Paste, Sync and Auto through the Apply popover against a real engine: drawn first, hand edits left out, untick, Return, one Undo, Esc.
apply-edit-check:
    scripts/progress build-cli -- cargo build --profile fast -p argus-cli
    cd prototype && ../scripts/progress apply-edit-check -- node scripts/apply-edit-check.mjs

# A job for an AI app against a real engine, both sides: styles offered and chosen, the first three checked with a fix, saved, Undo all.
ask-check:
    scripts/progress build-cli -- cargo build --profile fast -p argus-cli
    cd prototype && ../scripts/progress ask-check -- node scripts/ask-check.mjs

# Does a new Claude chat with only the connector (no skill, settings or tools of its own) do a whole job from one sentence? Needs Claude Code signed in; spends plan allowance. Run after changing the guide or a tool's description.
fresh-chat *args:
    scripts/progress build-cli -- cargo build --profile fast -p argus-cli
    scripts/fresh-chat {{args}}

# What does ChatGPT's own engine (Codex) make of Argus: the guide, pictures, what it asks the person? A script plays the model: no account, no tokens, 2 s. Needs a Codex program (ChatGPT.app has one). Run after changing the MCP server or a tool's hints.
codex-check:
    scripts/progress build-cli -- cargo build --profile fast -p argus-cli
    scripts/codex-check

# Crop & straighten against a real engine on Greg's edits: proposals, untick, Apply, the hand crop kept, one Undo.
framing-check:
    scripts/progress build-cli -- cargo build --profile fast -p argus-cli
    cd prototype && ../scripts/progress framing-check -- node scripts/framing-check.mjs

# Motion that answers the person (flag stamp, key echo, ticking counts, grid-Loupe zoom, gliding sliders,
# Import pop-in, Reduce motion off) through the real UI; `--clips DIR` also records a webm per moment.
motion-check *args:
    cd prototype && ../scripts/progress motion-check -- node scripts/motion-check.mjs {{args}}

# Drag-to-pixel latency of an Edit slider (Color mixer Hue) against the real engine in Chromium: frame age, photo updates per second while dragging, and time to the sharp render after letting go, for a plain Recipe and Greg's usual look. Writes prototype/out/perf/drag-<label>.json. See docs/agents/performance.md.
drag-latency *args:
    scripts/progress build-cli -- cargo build --profile fast -p argus-cli
    cd prototype && npm run build >/dev/null && ../scripts/progress drag-latency -- node scripts/drag-latency.mjs {{args}}

# How light the open app is (Linux/cloud only): startup, bundle, idle engine calls, React renders and CPU (visible and hidden), and memory after scrolling a 1,000-Photo grid. Writes prototype/out/perf/<label>.json; compare two with `node prototype/scripts/perf.mjs --diff a.json b.json`. See docs/agents/performance.md.
perf *args:
    scripts/progress build-cli -- cargo build --profile fast -p argus-cli
    cd prototype && npm run build >/dev/null && ../scripts/progress perf -- node scripts/perf.mjs {{args}}

# Time decode, Import, previews and Edit re-renders on the sample RAWs and compare with bench/speed-baseline.json (fails on a >30% slowdown). `just speed --save` records this machine's baseline.
speed *args:
    scripts/progress build-cli -- cargo build --profile fast -p argus-cli
    scripts/progress speed -- ./target/fast/argus speed fixtures/raw fixtures/raw-a7rv {{args}}

# Re-accept golden references after a deliberate pipeline change. View the PNGs before committing!
bless:
    ARGUS_BLESS=1 scripts/progress bless -- cargo test --profile fast --test engine golden::
    git status --short fixtures/golden fixtures/develop

# Gut-check Argus against Greg's past Lightroom picks and edits (fixtures/bench). Runs the AI cull: heavy, prefer overnight. e.g. `just bench --shoot 2024-10-19`, `just bench --no-model`
bench *args:
    scripts/progress build-cli -- cargo build --profile fast -p argus-cli
    scripts/progress bench --stall 3600 -- python3 bench/score.py {{args}}

# Before/after report of an edit bench run: `just bench-report add out/bench/<time>.json` (bench-report skill)
bench-report *args:
    python3 bench/report.py {{args}}

# Run the desktop app in dev mode (hot-reloading UI). Library: $ARGUS_LIBRARY or ~/Pictures/Argus/library.
app:
    cd app && npm install --no-audit --no-fund && npx tauri dev

# Drive the real desktop app end to end over WebDriver (Linux + Xvfb; needs tauri-driver and webkit2gtk-driver). Screens land in out/shots/app-*.png.
app-e2e:
    scripts/cached app-npm-install --in app/package.json --in app/package-lock.json --out app/node_modules -- sh -c 'cd app && npm install --no-audit --no-fund'
    cd app && ../scripts/progress app-e2e --stall 1200 -- npm run e2e

# The first part of app-e2e only (Import from a card, grid previews, one flag written to the Library), for iterating; run the full app-e2e before landing.
app-e2e-quick:
    scripts/cached app-npm-install --in app/package.json --in app/package-lock.json --out app/node_modules -- sh -c 'cd app && npm install --no-audit --no-fund'
    cd app && ../scripts/progress app-e2e-quick --stall 1200 -- npm run e2e:quick

# Install what app-e2e needs in a fresh Linux cloud container (WebKit, Xvfb, tauri-driver) and warm the app build. About 6 minutes.
app-e2e-setup:
    # tauri-driver: the cargo-quickinstall prebuilt (what cargo-binstall uses) takes seconds; compiling it takes 1-2 min.
    command -v tauri-driver >/dev/null || (mkdir -p ~/.cargo/bin && curl -fsSL --max-time 60 https://github.com/cargo-bins/cargo-quickinstall/releases/download/tauri-driver-2.1.0/tauri-driver-2.1.0-x86_64-unknown-linux-gnu.tar.gz | tar -xz -C ~/.cargo/bin tauri-driver) || scripts/progress install-tauri-driver -- cargo install tauri-driver --locked
    command -v WebKitWebDriver >/dev/null || scripts/progress install-webkit -- sh -c 'apt-get update -q && apt-get install -y -q libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev xvfb webkit2gtk-driver'
    # Warm the app's debug build: cold it's minutes, warm a rebuild is ~15 s, the checks ~30 s.
    cd app && ../scripts/progress app-build-debug --stall 1800 -- sh -c 'npm install --no-audit --no-fund && npx tauri build --debug --no-bundle'

# Build Argus on this Mac and publish it as an auto-updating release (free; see docs/release.md). e.g. `just release-local 0.2.0`; `--build-only` stops before publishing, `--publish-only` then ships that build
release-local version *mode:
    scripts/progress release --stall 3600 -- scripts/release/local.sh {{version}} {{mode}}

# Everything before publishing, as one unattended job on the Mac: `just check`, then `just mac-e2e`, then the release build (one after the other since 2026-11-30: side by side, the build starved the e2e; the UI's npm install and Vite build run first so neither repeats them). Saves the agent round trip (up to a 5 min poll) between steps and the e2e's minute. Publish afterwards with `just release-local X.Y.Z --publish-only`, or use `just ship`.
release-candidate version:
    #!/usr/bin/env bash
    set -euo pipefail
    # Build the commit the ui-gate checked when other threads pushed prototype/ or engine/ after it (2026-12-31).
    scripts/release/gated-source {{version}}
    # Build everything with the release's version and Drive client, so the release reuses this check's engine build.
    . scripts/release/build-env {{version}}
    # The UI checks the Mac can't run must have passed on exactly this UI and engine (scripts/ui-gate).
    scripts/ui-gate --verify
    just check
    scripts/cached prototype-npm --in prototype/package.json --in prototype/package-lock.json --out prototype/node_modules -- sh -c 'cd prototype && npm install --no-audit --no-fund --silent'
    # Same command as app/tauri.conf.json's beforeBuildCommand, so the release build then skips it.
    (cd prototype && ../scripts/cached prototype-build --in prototype --out prototype/dist/index.html -- sh -c 'npm install --no-audit --no-fund && npm run build')
    mkdir -p out/logs
    # mac-e2e first, then the release build: side by side, the cold release build's CPU and SSD
    # writes failed six 0.1.28 runs (2026-11-30) on races that 19 runs without it never showed.
    # mac-e2e builds its fast CLI before it starts, so it never serves a half-built binary.
    if just mac-e2e > out/logs/rc-mac-e2e.out 2>&1; then echo "mac-e2e passed"; else tail -n 30 out/logs/rc-mac-e2e.out; echo "release-candidate: mac-e2e failed (out/logs/rc-mac-e2e.out), so don't publish {{version}}" >&2; exit 1; fi
    just release-local {{version}} --build-only
    scripts/progress slower
    echo "release-candidate: {{version}} is built and checked; publish with just release-local {{version}} --publish-only"

# Release in one go (Greg, 2026-10-20: one "ship it" covers build and publish): release-candidate, then publish, then a dry run of the stamped installer this release uploaded. Publishing is public, so run it only on Greg's word. The public-export sync stays a separate, looked-at step.
ship version:
    #!/usr/bin/env bash
    set -euo pipefail
    out=out/release/v{{version}}
    scripts/release/gated-source {{version}}
    # A rerun after a failed publish (0.1.44's upload timed out, 2026-12-31) publishes the build it
    # already checked when the Argus source is the same, instead of 40 minutes of rebuilding.
    if [ -f "$out/built-from" ] && [ -f "$out/install.sh" ] && git diff --quiet "$(cat "$out/built-from")" HEAD -- . ../../../packages/ts 2>/dev/null; then
      echo "ship: $out was built and checked from this same source ($(cut -c1-12 "$out/built-from")), so publishing it without rebuilding"
    else
      just release-candidate {{version}}
    fi
    just release-local {{version}} --publish-only
    bash "$out/install.sh" --dry-run --no-open

# The Mac check, with no screen control: real engine + the app's UI headless in WebKit (Import from a fake RAW+JPEG card, Esc, ⌘, Settings › Library, grid, flags, AI cull, Agent edit, Undo). Builds at gentle priority (Greg, 2026-10-20). MAC_E2E_LIBRARY=<dir> also opens that Library read-only. e.g. `just mac-e2e`
mac-e2e *raws:
    scripts/progress build-cli -- {{ if os() == "macos" { "taskpolicy -c utility nice -n 10" } else { "" } }} cargo build --profile fast -p argus-cli
    scripts/cached prototype-npm --in prototype/package.json --in prototype/package-lock.json --out prototype/node_modules -- sh -c 'cd prototype && npm install --no-audit --no-fund --silent'
    {{ if os() == "macos" { "cd prototype && npx playwright install webkit" } else { "true" } }}
    cd prototype && ../scripts/progress mac-e2e -- ../scripts/timeout 900 node scripts/mac-e2e.mjs {{raws}}

# Native menu bar check on the Mac: launches Argus.app on a throwaway Library and clicks its menus through System Events (needs Accessibility for the terminal, once). e.g. `just mac-menus`
mac-menus *args:
    scripts/progress build-cli -- {{ if os() == "macos" { "taskpolicy -c utility nice -n 10" } else { "" } }} cargo build --profile fast -p argus-cli
    scripts/progress mac-menus -- scripts/timeout 300 scripts/mac-menu-check {{args}}

# Rebase onto origin/main, run `just check`, push to main (retries; works from any branch). LAND_SKIP_CHECK=1 for docs-only changes.
land:
    scripts/land
