---
name: verify
description: Prove an Argus change works without Greg. Maps each feature to the narrowest check that drives it for real, with how long it takes and where it runs. Use before calling any change done.
---

# Verify a change

ADR 0005: every change is checkable by Claude without a human. Pick the narrowest row below, run it while iterating, then `just land` once (it runs `just check`). Look at any PNG a check writes before saying a visual change worked. Long runs go through `scripts/progress`; check them with `just status`. Run cargo from the repo root without `-p argus-engine` (the unit tests are `cargo test --profile fast --lib <name>`): the engine alone resolves fewer dependency features than the workspace, so `-p` rebuilds ~90 crates, 4-5 min cold.

## Pick the check

| Changed | Narrowest proof | Time (warm) | Runs |
| --- | --- | --- | --- |
| Engine logic, a tool, a command | `cargo test --profile fast --test engine <module>::<name>` (modules in `engine/tests/`) | 5-20 s | both |
| Export or Import resume, the Queue (jobs claim, requeue, dedupe), anything a TLA+ model covers | `scripts/formal` and `--mutations` (every kill point and interleaving; the model's skill, `docs/formal.md`), then `--test engine resume::` | 11 s + 10 s | both (needs Java) |
| Pipeline, colour, a slider's look | `just render <raw> --set k=v`, then open `out/<stem>.jpg`; goldens via `--test engine golden::` | 2-10 s | both |
| Deliberate pipeline change | `bless-goldens` skill | 1 min | both |
| A Mask | `argus tool view_mask '{...}' --library L --out m.jpg`, `--test engine masks::` | 10 s | both |
| Library schema, writes, undo | `--test engine library_safety::`, `undo_looks::` | 20 s | both |
| AI cull or Agent plumbing | `live.mjs` (mock model) or `argus agent ... --provider claude-code` | 3-5 min | cloud |
| AI quality | `just bench --no-model`, `bench/score.py --only edit --case ID` | 1-10 min | cloud, Mac at night |
| A screen, a key, a flow | `just live <lib> --only <steps>` (real engine; steps: grid, flags, zoom, cancel, cull, auto, export, agent, sliders, suggest, masks, look, rename, remove, views, keywords, search, merge; `STEPS` in `prototype/scripts/live.mjs`); all steps once before landing | 10-25 s a step, 80 s all | both |
| View › Zoom, pinch, Edit › Undo routing | `just live <lib> --only zoom,flags`: dispatches `argus:zoom` / `argus:edit-menu`, the same path the Tauri menu takes, and synthetic pinch (ctrl+wheel, WebKit gesture events) | 20 s | both |
| How any screen looks (unintended visual change) | `just shots [name]`: dummy-data screens diffed against blessed baselines, diffs in `prototype/out/shots/diff/`; `just shots-bless [names]` after an intended change | 3 min all | cloud |
| The native menu bar itself | `just mac-menus`: launches Argus.app on a throwaway Library, checks menus and shortcuts, clicks Edit › Undo/Redo, Zoom, Settings | 1 min | Mac thread (Accessibility granted once) |
| Open a file or folder, edit, reopen, export twice and check originals and camera settings | Build the fast CLI, then `cd prototype && PW_BROWSER=webkit node scripts/open-photos.mjs` | 15 s | Mac |
| The guide or a tool's description, as an AI app that has never seen Argus reads it | `just fresh-chat` (a new `claude -p` with only the connector, and a script as the person; spends plan allowance) | 10-30 min | signed-in Claude Code |
| The MCP server or a tool's hints, as ChatGPT treats them | `just codex-check` (the real Codex program, a script as its model; no account) | 2 s | a Codex program (`CODEX`, or ChatGPT.app) |
| Hand to AI, an Ask, the AI app's progress, the guide | `just ask-check` (plays the app and the person against a real engine), `--test engine briefs::`, `node scripts/shots.mjs ai` | 1 min | cloud |
| Bars, labels, window widths, overlapping tiles, cut-off text, portraits, big Stacks | `just layout` (adds the `?stress=1` demo; add your state to its `STRESS` list); Import: `just import-check` | 2 min | both |
| An engine call that might hang | `node scripts/shots.mjs stalled` proves the slow/stall chain; a real hang shows as a `[stall]` console error in any check | 30 s | cloud |
| Before a release (required) | `just ui-gate`: layout, all shots and smoke flows, shoot-look-check, framing-check, ask-check, mac-e2e and fuzz, in two waves; on green commit `release/ui-gate.txt`. `release-candidate` refuses without it | ~8 min | cloud |
| Apply look to Shoot (offer, popover, Apply, Undo) | `just shoot-look-check` | ~1 min | cloud |
| Motion and empty states (flag stamp, key echo, counts, zoom, sliders, Import pop-in, Reduce motion) | `just motion-check` | ~40 s | cloud |
| Design tokens, stray styles | `npm run design-lint` (in `just check`) | 2 s | both |
| Random-input crashes | `just fuzz <lib> [seed] [steps]` | 2-5 min | both |
| Idle cost, memory | `just perf` | 5 min | cloud |
| Speed of decode, import, edits | `just speed` | 2-4 min | both |
| The packaged app binary | `just app-e2e-quick` while iterating, `just app-e2e` once before landing UI | 2 / 6 min | cloud (Xvfb) |
| On Greg's real Mac and WebKit | `just mac-e2e` (background priority) | ~10 min | Mac thread only |

## Still needs Greg's eyes

Only what no script reaches: the macOS folder picker, window chrome and traffic lights, first-launch Gatekeeper, and whether a screen looks good (the shot diff only says it changed). Batch these into one screen-control request that says why (AGENTS.md).

## When a feature has no row

Add the check first (a test at the seam, a `live.mjs` step, or a window event that mirrors a native-only input as `argus:zoom` does), then add its row here. A feature with no scripted proof is a gap to close, not a reason to ask Greg.

## Upkeep

After a change to a feature in the table, rerun its check and move this line; `/maintain-verification-skill` re-proves the whole table (outcomes: in sync, updated, bug, blocked).

Last confirmed: be9f8501f (2026-12-16). Open Photos, camera Import and Export on the Mac with the real engine and a temporary Library. Native picker and Finder drags remain manual checks.
