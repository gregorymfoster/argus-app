# 0018. The released app sends usage reports to PostHog

Status: accepted (2026-11-09). The tool is **Proposed**: PostHog, the same as Argo's ADR 0018.

## Context

Greg wants every app and site to report real use so Claude can watch and improve it (Hydra root `AGENTS.md`, 2026-11-09): screens, taps, errors and session replays, in one PostHog project shared by all his apps (US cloud, project 723367), each event tagged with its app. He also said to keep all of it inside PostHog's free tier (2026-11-09). Until now Argus sent nothing anywhere: the Usage log and the Debug log stay on the Mac.

## Decision

The released Mac app sends **Usage reports** to PostHog, from the UI (`prototype/src/analytics/`), with `posthog-js` pinned exact (1.438.24). Screens never import PostHog. Greg then asked for "the maximum amount of useful data for product debugging and iteration" (2026-11-09), so it reports:

- **Actions**: each engine command the person runs is a named event (`photos_flagged`, `import_started`, `run_started`...) with its time and whether it failed (`data/backend.ts`).
- **Outcomes**: `import_finished` (found, imported, duplicates, failed, ms per Photo), `ai_cull_finished` (picks, rejects, stars, how many of the person's own flags it kept), `agent_answered` (tools used, Photos changed), `export_failed`, and `job_finished` for every background job (kind, status, run and wait seconds, resumed), found by reading the queue once a minute.
- **Errors**: every failed engine command and uncaught exception, every error toast the person sees (`error_shown`), and engine calls that ran slow or stalled.
- **Where**: route changes as `$pageview`s in glossary words (each carries the time spent on the last screen), `settings_opened`, `app_ready` with launch time, and super properties for Library and Shoot size, Provider, Compute level and app version.
- **Autocapture**: clicks, changes, submits, rage clicks and dead clicks.
- **Session replay** with the console log and network timing, every input masked and no canvas.

`events.ts` is an allowlist. Reads (photos, previews, progress polls) never send, and event properties are only counts, booleans and words from fixed sets: never a path, file, Shoot or Keyword name, caption, Agent request or key. Error messages lose paths and quoted names (`scrub`). `scripts/analytics-events.test.mjs` (in `just check`) fails if free text gets through. A replay shows the screen as it was, Shoot and file names included, but never typed text or a photo's pixels: previews are `argus://` URLs PostHog can't load.

Only the released build reports: not the browser prototype, not `just app` dev builds and not anything driven by WebDriver, so checks never spend the quota. Settings › General › "Send usage and crash reports" turns it off (on by default).

Free tier (about 1M events, 5K replays and 100K exceptions a month for all Greg's apps): events are anonymous (no person profiles), one per run for outcomes and none per exported Photo, and page-leave, heatmaps, web vitals, surveys and experiments stay off. The recorder and exception code are bundled instead of fetched.

## Consequences

- The README and the Settings row say what is sent. The Usage log and Debug log are unchanged and still never uploaded.
- Engine panics that never reach the UI (a crashed Rust thread) are not reported; failed commands are. Add a Rust-side reporter only if that gap matters.
- Errors before the UI starts (the app failing to launch) are not seen either.
- If the free tier gets tight, sample replays in the PostHog project settings before cutting events.
