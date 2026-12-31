# Argus

AI-native batch photo editing for the Mac. Read `docs/spec.md` for what we're building, `GLOSSARY.md` for the words we use, and `docs/adr/` for the decisions behind it.

## How we work

- Use the glossary's terms exactly in code, docs and conversation (Library, Photo, Shoot, Card, Recipe, Verdict, Stack, Contact sheet, Look, Correction, Mask). If a new concept appears, add it to the glossary before naming code after it.
- Follow Matt Pocock's skills (installed as the `mattpocock-skills` plugin). Use `grill-with-docs` before any non-trivial change, `codebase-design` vocabulary for module design (deep modules, small interfaces, tested at the seam), and `tdd` for implementation.
- pstack (Lauren Tan's poteto-mode, `pstack@pstack-claude` pinned in `.claude/settings.json`; `just check` warns when a newer tag is out and `just pstack-update` moves the pin) is opt-in (Greg, 2026-10-21): ignore its session-start mandate (`scripts/pstack-quiet.sh` turns it off) and call `/pstack:poteto-mode` only when Greg or a brief asks, or for a bug of unknown cause or a perf issue. Inside it, Matt Pocock's skills and this file still win, and its PR, worktree and shipping steps become `just land` to main. Worth reaching for: `bug-fix`/`perf-issue` playbooks, `blast-radius`, `benchmark-checklist`, `correct`, `unslop`; `thermos` once before a release; `arena`/`swarm`/`interrogate` only for big design calls (token-heavy).
- Record a decision as an ADR in `docs/adr/` only when it's hard to reverse, surprising without context, and the result of a real trade-off.
- Every change must be checkable by Claude without a human (ADR 0005); the `verify` skill maps each feature to its narrowest check. Prefer testing through the tool layer. Look at rendered PNGs and UI screenshots rather than assuming a visual change worked.
- Broken or outdated tests are yours to fix without asking (Greg, 2026-10-24): repair them, or delete a check that no longer tests anything real, but keep the app well tested. Never ship past a red check you could fix.
- When in doubt, follow modern Lightroom's UX flows (Greg). Simplify where there's a reason, deviate only with a strong opinion. Flag keys are Z (Pick) and X (Reject) side by side, with P still Picking and U clearing; photo zoom is tap Space or click, never Z (Greg, 2026-11-01). Never show a bare spinner when progress is knowable: use a bar with an ETA (see `docs/design.md`).
- UI is designed in Claude Design first, following `docs/design.md` (calm like Claude, keyboard-dense like Cursor, precise like Linear). Don't build a screen that hasn't been mocked up and agreed.
- `docs/design.md` is the single source of truth for the design language (Greg, 2026-10-20). Every UI change follows the `design` skill's checklist: shared primitives (`Button`, `Seg quiet`, `Kbd quiet`, `ProgressBar`), tokens not literals, and `npm run design-lint` (in `just check`), a ratchet that fails on new stray colors, radii, sizes, keycaps and spinners. A new design preference from Greg goes into `docs/design.md` in the same change.
- UX direction (Greg, 2026-10-18): a dense, keyboard-first prosumer power tool like Cursor, never bubbly with big text; when in doubt follow modern Lightroom flows and only deviate with a strong opinion. Details in `docs/design.md`.
- No sloppy bugs reaching Greg (Greg, 2026-11-02, after 0.1.17 shipped overlapping Cull tiles, a cut-off progress label and a silent Apply look hang). `just land` runs `just layout` (Greg's widths plus the `?stress=1` demo: portraits, a 40-frame Stack, long names) and every `just shots` check whenever prototype/ changed (Greg, 2026-11-02: UI breaks surface at landing, not at release), so fix what it finds; open the PNGs for the screens you touched; anything that handles many Photos is tried with 100+. A release needs `just ui-gate` green on that exact commit (`release/ui-gate.txt`, checked by `release-candidate`). Waits the person sees are never silent, and the engine never holds a lock or a one-time init across rayon work (`scripts/lock-lint.py` in `just check`; hang tests use `must_finish`): `docs/agents/concurrency.md`.
- AI apps need no skill or prompt of their own (Greg, 2026-12-30: "you just connect it and tell it to edit photos and it'll just know how to do it right"). How to edit in Argus lives in `engine/src/guide.md`, which `start_here` returns; what must always hold is a Rule the engine enforces, not a sentence there. See `docs/mcp.md`.
- Never write to original photo files.
- Formal verification is routine (Greg, 2026-11-06): TLA+ models in `formal/` (`docs/formal.md`) are checked by `scripts/formal` in `just check`. Changing code a model covers means following its skill (`export-resume`, `queue`, `import-resume`) and keeping the model in step; a new stateful feature (survives a kill, shared by threads or processes) gets a model in the same change, via pstack's `/create-formal-verification-skill`.
- Work over many Photos survives closing the lid, a quit or a crash (Greg, 2026-11-02): it is a Queue job that skips what it finished, or a Run (`engine::library::Run`) that claims each file's name before writing and resumes on the next start. Files go through a temporary name and a rename, never written in place. Kills are tested in `engine/tests/resume.rs`.
- Open source (Greg, 2026-10-19): this repo stays private (it holds his photos in `fixtures/bench`, `fixtures/golden`, `fixtures/develop` and their history). The public repo is gregorymfoster/argus-app, fed only by `scripts/public-export DIR` snapshots of main; never push this repo's history there, and add any new private path to that script's PRIVATE list.
- Cloud sessions run golden tests and the edit bench without touching Greg's Mac: `scripts/cloud-setup.sh` (SessionStart hook) copies the sample RAWs from `/mnt/project-files/fixtures/raw` (A7R II) and `raw-a7rv` (A7R V, his current camera) into `fixtures/`, installs `just` and pre-fetches crates. New sample RAWs go in both his checkout and that shared folder. Public sample-RAW sites are blocked from the cloud container.
- Greg works on the Mac that runs local models. Run heavy jobs on it (culls, model comparisons, benchmarks, release builds) only overnight or when he says go. Otherwise use `--compute gentle` and build at gentle priority, `taskpolicy -c utility nice -n 10 cargo ...` (performance cores, yields to his apps; Greg 2026-10-20), as `just mac-e2e` and releases do.
- Driving work on Greg's Mac (Remote Control) must never stall silently (Greg, 2026-10-18, after two stalls). Wrap every command that can hang in a time limit (macOS has no `timeout`: use `scripts/timeout SECONDS cmd...`, exit 124 on timeout). During any step longer than 5 minutes, the Mac session sends a progress note at least every 5 minutes: what it's doing, how far along, and the ETA. The driving session arms a check-in before each long step and acts if no note has arrived. Never queue a quick task behind a long one: interrupt, or tell Greg the order and the wait. Keep the status checklist current with the step and its ETA.
- Check Argus on Greg's Mac without screen control (Greg, 2026-10-18: no more permission prompts to test the app): `just mac-e2e` runs the real engine behind the app's UI headless in WebKit, at background priority, with screenshots in `prototype/out/shots/mac-*.png`. Ask for screen control only for checks that exist only natively (menu bar, macOS folder picker, first-launch Gatekeeper), batched into one request that says why.
- Paths never contain spaces: join words with hyphens and a date prefix with an underscore (`~/Pictures/Argus/2026-10-12_tahoe`). This covers default folders, export paths and file names Argus creates.
- Names follow pro DAM conventions (Greg, 2026-10-18): Shoots `2026-10-18_Boat-Trip`, originals keep camera names, exports `2026-10-18_Boat-Trip_DSC08005.jpg`, hierarchical Keywords like `Places|Portugal|Lisbon`. Build every file, folder, Shoot or Keyword name with `engine::naming`, never by hand; the rules are in `docs/naming.md` (ADR 0010).
- Keep code malleable: the UX will change quickly, so screens stay thin over the tool layer and are cheap to throw away. Screens don't branch on `LIVE`: the live/demo choice lives in `data/` and `store/library.tsx` (`live-branches` ratchet in `just check`).
- Seams point down: domain modules call the Library and each other, never `crate::tools` (the tool layer sits on top of them; only `commands.rs`, `libraries.rs`, `jobs/`, `suggest.rs` and `usage.rs` drive tools). `seam-lint` in `just check` enforces it. A read many modules share, like `Library::current_recipe`, `with_look` or `find_photo`, belongs on the Library. Architecture reviews and open proposals: `docs/arch/ledger.md`.
- Use existing component and UI libraries (shadcn/ui, Radix, Tailwind, cmdk, TanStack Virtual) rather than reinventing widgets.
- No pull requests. This is Greg's solo private repo: commit straight to `main` and push, without asking. Land with `just land` (rebase on origin/main, `just check`, push `HEAD:main` with retries), from whatever branch the session started on.

## Working alongside other threads

Several Claude threads push to `main` at once. These rules keep them from colliding and from burning tokens:

- Take ADR and schema-step numbers last: write the ADR as `docs/adr/NNNN-slug.md` and the migration step at the end, and pick the next free number only after `git fetch` right before landing. `just land` stops on a clash.
- Put thread-specific notes in `docs/` or a skill, not here. This file is read by every session, so keep it short and edit it in small hunks.
- Tests and builds run on `--profile fast`. Never `--release` to test; release builds are for shipping and the MCP binary (`fast` renders just as quickly, so `just render`, `live`, `bench` and `speed` use it too).
- Iterate on the narrowest check (one test, one e2e step, one render) and run `just check` once, through `just land`. Run the full `app-e2e` once before landing a UI change, not in the edit loop.
- A test that also fails on `main` goes in `docs/agents/known-failures.md` with the date and commit, so the next thread doesn't re-bisect it. Delete the line once it passes.
- Long Mac steps run as one background job that prints progress; check on it at most every 5 minutes, never in a tight poll loop. Each poll re-reads the whole conversation.
- Watch for time regressions on every test and deploy run, and fix them (Greg, 2026-11-02: "we keep accidentally regressing here"). `scripts/progress` warns `[slower] STEP` when a step passes over 20% slower than its baseline in `bench/step-times.json`; `just check`, `just ui-gate` and releases print them (`scripts/progress slower`). Find and fix the cause in the same change, or re-baseline a deliberate cost with `scripts/progress baseline STEP` and say why. Fix flaky checks; never rerun until green.
- Anything that can run over a minute (builds, tests, bench, e2e, releases, model runs) goes through `scripts/progress NAME -- cmd` (Greg, 2026-10-18): heartbeat every 60 s, ETA, a stall watchdog (exit 124) and a one-line status in `out/logs/`. Check runs with `just status` (one cheap call), never by re-reading logs. Long scripts print `::progress DONE/TOTAL label` when they know their size. Speed ideas go in `docs/agents/build-speed.md`.
- Greg keeps running notes for a future blog post about building Argus (`docs/blog/`). When work gives a notable result, good or bad, append a dated entry to `docs/blog/results-log.md` in the same change; a decision, dead end, surprise or quotable Greg moment goes in `story-log.md`. Follow each file's template; the blog thread renders the page.
- When a thread's work has landed, write what a successor needs (state, open items) into project memory in a few lines, so a follow-up can start a fresh thread instead of reusing a huge one. Send one reply per result; no second summary for the coordinator.

## Keeping this file current

These instructions maintain themselves. Whenever Greg states a preference, a rule or a decision, or you learn something a future session would otherwise have to rediscover, write it down in the same change, without being asked:

- a working rule or preference goes in this file, under "How we work" or in `docs/agents/preferences.md` for longer notes
- a domain term goes in `GLOSSARY.md`
- a hard-to-reverse decision goes in an ADR
- a repeatable procedure (release, bless goldens, add a tool) becomes a skill under `.claude/skills/`

Keep this file short and true. Delete rules that no longer hold instead of adding exceptions. `CLAUDE.md` just imports this file, so every agent reads the same rules.

## Layout

- `engine/`: Rust crate for decode, pipeline, Library, ML and the tool layer
- `cli/`: the `argus` CLI, a thin wrapper over the engine (MCP server, HTTP bridge, `speed`, `fit-look`)
- `app/`: the Tauri 2 desktop app, a thin shell over the engine. Its UI is `prototype/` (no copy): in the app, the UI talks to the engine through `engine/src/commands.rs` (every tool plus the person's own flags and edits), the same commands `argus serve` exposes. See `app/README.md`
- `fixtures/`: golden renders and `bench/` (Greg's Lightroom picks and edits); sample RAWs in `fixtures/raw/` stay out of git
- `prototype/`: the React UI. With dummy data in a browser it is the design prototype (Variants, Playwright screenshot loop); inside the app or with `?library=live` it runs on the real Library. `src/data/backend.ts` is its only seam to the engine. See `prototype/README.md` and the `prototype` skill
- `docs/`: spec and ADRs

## Commands

One line per command family here; the full reference (every flag, env var and file) is `docs/commands.md`. Read its section before using a family you haven't used this session.

- `just check` is the CI (no GitHub CI: Greg avoids Actions billing, 2026-10-18): fmt, clippy, all tests including goldens, and `design-lint`, on the `fast` profile, about 40 s after a one-line engine edit on the 4-core cloud box (test binaries run side by side; in the cloud it first fetches missing sample RAWs and turns on sccache). `scripts/cached` skips unchanged Rust (`ARGUS_NO_CACHE=1` forces it). Run it before every push (`just land` does). It warns when `fixtures/raw` is empty, because goldens then skip. One engine test: `cargo test --profile fast --test engine <module>::` from the repo root (never `-p argus-engine`: it rebuilds ~90 crates) (all of `engine/tests/` is one binary). `just bless` re-accepts goldens after a deliberate pipeline change (`bless-goldens` skill)
- Look at an edit: `just render <raw> [--set exposure=0.3]` writes `out/<stem>.jpg`; `argus tool <name> '<json>' --library <dir> [--out x.jpg]` calls any tool-layer tool, e.g. `render_photo` or `view_mask`
- Drive a Library headlessly (JSON out): `argus import|list|flag|rate|edit|export|previews|backup|restore ... --library <dir>`. A Library is one portable folder (ADR 0011). Schema changes are a step appended to `engine/src/library/migrate.rs` plus the same change in `schema.sql` (ADR 0009)
- AI: `argus cull` and `argus work` (the background Queue). The Agent chat was removed 2026-11-28 (ADR 0019). Cull takes `--provider ollama|claude-code|claude-api` (`claude-code` works in the cloud, no Mac needed); all take `--compute gentle|balanced|full`, Gentle by default (ADR 0007). A model cull or big batch on the Mac waits for overnight or Greg's go
- Tool layer: `argus mcp` (stdio, `docs/mcp.md`) and `argus serve` (HTTP `/api/<command>`, the prototype's `?library=live`) serve `engine/src/tools/` and `engine/src/commands.rs`. New capabilities go in as tools, never as MCP-only or UI-only code
- App and UI checks: `just app` (dev), `just app-e2e` and `app-e2e-quick` (cloud, Xvfb; `just app-e2e-setup` once per session), `just mac-e2e` (Greg's Mac, headless WebKit), `just layout` and `just import-check` after touching a screen's bars or Import, `just shoot-look-check` after touching the Shoot look, `just perf` (cloud) for what an open app costs
- Benches: `just bench` and `python3 bench/score.py` gut-check culls and edits against Greg's Lightroom work in `fixtures/bench/` (`bench-report` skill). `just speed` after touching decode, develop, import or render (fails on a >30% slowdown). Edit sliders re-render from a cache of demosaiced RAWs, so keep Recipe effects in stages 4+ or the cache key must grow
- Logs: the Usage log lives in each Library (ADR 0014); the Debug log is `~/Library/Logs/Argus/debug.jsonl`, summed up by `scripts/debug-log`
- Releases: always local on Greg's Mac (no GitHub Actions); his one "ship it" covers `just ship X.Y.Z` (`release` skill, `docs/release.md`). Never regenerate the update-signing key in `~/.tauri`: installed copies only trust the original

`just` may not be installed; each recipe is plain cargo underneath, see `justfile`.

For any UI work, `docs/design.md` is the design language and `.claude/skills/design/SKILL.md` is the checklist to follow.
