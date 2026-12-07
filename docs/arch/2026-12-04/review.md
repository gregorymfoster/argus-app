# Architecture review: Argus, 2026-12-04

**Verdict.** Holding. Features still land in a few predictable places, but two old rules are eroding because nothing checks them: domain code reaches up into the tool layer again, and the UI re-implements every write twice (demo and live).
**Do first.** Turn "seams point down" into a `just check` lint, the way `seam-lint` already guards `@tauri-apps`.
**Since last time.** First review with this skill, so the scoreboard starts here. Of the 2026-11-02 review (`docs/agents/architecture-review-2026-11-02.md`): E3 (`argus work` uses `jobs::Rounds`) and E5's quadratic `Library::photo` are done. Still open: Look ids made three ways, five `run_next*` wrappers, 12 live scripts not on `harness.mjs`, 27 copies of `String(e).replace(/^Error: /, '')`. The "seams point down" rule from that review is broken in 9 domain files (proposal 1).
**Assumed.** Next changes look like the last month's: more Library operations (combine, rotate, compress, Drive backup), speed work and fewer AI models. Reviewed `apps/mac/argus` on Hydra main at 117ff1e.

## Scorecard

| Lens | Rating | Evidence |
|---|---|---|
| 1. Structure follows change | Sound | 20% of changes touch 3+ components; Combine Shoots, Drive backup each one module, one tool file, one screen |
| 2. Dependency direction | Slipping | 9 domain files import `crate::tools`; one cycle spans all 9 engine folders |
| 3. Deep modules | Sound | `Library`, `naming`, `jobs` deep; `prototype/src/data/live.ts` is a 71-export grab bag used by 63 files |
| 4. Layers earn their keep | Slipping | 160 `if (LIVE)`-style branches; demo and live paths written twice per feature |
| 5. Code says what it is | Slipping | 64 flat files in `engine/src/`; `chat.rs` is no longer a chat; `providers/mod.rs` still describes the removed Agent |
| 6. Errors designed away | Weak | One `Error(String)`; callers branch on text ("timed out", "invalid_grant", "stopped") in 8+ places |
| 7. Tests part of the design | Strong | Engine tests go through the tool layer; TLA+ models; kill tests; UI checks drive the real screens |
| 8. Investment where the work is | Sound | Hotspots get regular splits (jobs, tools, export.ts); `shots.mjs` (88 commits) still one 1,872-line file |

## Proposals

### 1. Make "seams point down" a check, and move the six leaks down · S · low risk

**Hurts today.** AGENTS.md says domain modules never call `crate::tools`, but `apply_preview.rs` calls `tools::pasted`, `synced`, `auto_from`; `tagging.rs` and `people.rs` call `tools::open_preview`/`encode_jpeg`; `jobs/resume.rs` calls `tools::import_files` (added 2026-11-08, after the rule). Prose rules rot; this one did within a week.
**Proposal.** Move the helpers to their domain homes and add a grep to `just check` next to `seam-lint`.

    tools::open_preview, encode_jpeg, draw_number  ->  preview.rs (image helpers)
    tools::pasted, synced                          ->  paste.rs / shoot_look.rs
    tools::auto_input, auto_from                   ->  auto.rs
    tools::import_files, ImportRequest             ->  library::import
    lint: only commands.rs, jobs/, libraries.rs, usage.rs, suggest.rs may name crate::tools

**Buys.** Changing a tool's arguments or JSON never breaks Auto, Paste, Keywords or resume. New domain code can't quietly lean upward.
**Instead of.** Keep the rule as prose and fix it in each review. Already failed once.
**First step.** Add the lint with today's offenders listed as an allow-list, so it only fails on new ones; then shrink the list one move per commit.
**Wrong if.** `suggest.rs` and `usage.rs` really are tools (they build `Part`s). Then they belong in `tools/`, which the lint makes visible either way.
*Principle: dependency rule (CA 22); use the language to enforce the shape (CA 34).*

### 2. Give the screens one Library adapter, chosen once · L · medium risk

**Hurts today.** The UI runs on demo data or the real engine, and screens decide which at every write: 282 mentions of `LIVE` in 57 files, 160 of them branches. `Cull.tsx` `acceptNow` dispatches `recipe/set` in the demo and calls `acceptMany` live; `Edit.tsx` has 13 such forks. Every feature is written, and must be checked, twice.
**Proposal.** One `Library` interface for screens (writes, Undo, reads, events) with a `live` and a `demo` implementation picked at startup. `store/changePhotos.ts` already does this for three verbs; grow it into the front door.

    before: screen -> if (!LIVE) dispatch(...) else live.ts call + toast + undoBatch
    after:  screen -> library.setStars(ids, n) / library.accept(takes) -> { changed, undo }
            data/library/live.ts (engine)    data/library/demo.ts (store)

**Buys.** New writes become one screen line plus one adapter method. `live.ts`'s 71 exports split along what they do. Screens stop importing `dummy.ts` (33 files today).
**Instead of.** Delete demo mode and run `shots.mjs` against `argus serve` on a fixture Library. Simpler code, but slower UI loops and no engine-free mockups; Greg's call (question 1).
**First step.** Move flags and stars (`writeCull` plus the demo dispatch) behind `library.setVerdict/setStars`; convert Cull's callers only.

*Correction (same day, while starting it): flags, stars, Recipe edits and Undo already go through one adapter, the `dispatch` in `store/library.tsx`, which checks `LIVE` once. The forks are in the verbs outside the store: Suggestions accept and dismiss, Auto, Heal, Reveal in Finder, Move and Combine, Backups, Export. The real first step is Suggestions accept (`Cull.tsx` `acceptNow` and `Edit.tsx` `accept`), which also differ today in how ⌘Z undoes them. Of the 127 `LIVE` mentions in screens, ui, settings and App.tsx, 31 only hide or disable a live-only feature.*
**Wrong if.** Demo mode is about to be dropped. Then do the deletion instead.
*Principle: define special cases out of existence (PoSD 10); a boundary where one side is hard to test (CA 23).*

### 3. Give errors a kind for the cases callers branch on · M · low risk

**Hurts today.** `engine/src/lib.rs` has one `pub struct Error(pub String)` built in 473 places. Callers then match text: `ollama.rs:579` "timed out", `google_drive.rs:484` and `google_photos.rs:266` "invalid_grant", `tagging.rs:134` and `suggest.rs:671` "output tokens without finishing", `tools/exports.rs:244` the `DISK_FULL` prefix, `ui/Progress.tsx:92` a "stopped" regex. Reword one message and recovery silently stops. The UI strips "Error: " by hand 27 times.
**Proposal.** Keep the message; add a small `ErrorKind` (`Other`, `Stopped`, `DiskFull`, `SignInExpired`, `TimedOut`, `ReplyCutShort`) that the engine sets where it knows and sends over the seam as `{ kind, message }`. The UI reads `kind` and shows `message` through one `errorText(e)`.
**Buys.** Retries, "sign in again" and "disk full" handling survive rewording; new recoverable cases need one enum arm.
**Instead of.** Per-module error enums everywhere (Hydra's rule). Right eventually, but 473 sites of churn for little gain; start with the kinds someone branches on.
**First step.** In the prototype, replace the 27 copies with `errorText(e)` from `data/live.ts`'s `aiError` (UI only, ships today).
**Wrong if.** None of those branches has misfired and none is coming; then only do the first step.
*Principle: errors are part of the interface (PoSD 10); strong types (Hydra AGENTS.md).*

### 4. Split `shots.mjs` and `live.mjs` by screen · M · low risk

**Hurts today.** `prototype/scripts/shots.mjs` is the top hotspot: 1,872 lines, 88 commits, 55 checks and 41 shots for every screen in one file. It changed in 34 of the commits that changed `Cull.tsx`. `live.mjs` (961 lines, 76 commits) is the same for live checks. Parallel threads all append to the same file.
**Proposal.** Keep the runner and helpers (`page`, `shot`, `check`, `settled`, `flagSome`) in `shots/lib.mjs`; put checks in `shots/cull.mjs`, `edit.mjs`, `import.mjs`, `settings.mjs`, `queue.mjs`. The name filter keeps working.
**Buys.** A Cull change edits `shots/cull.mjs`; rebases between threads stop colliding; a reader finds a screen's checks in one place.
**Instead of.** Move to Playwright Test files. More structure, but changes the runner, pool and `just ui-gate` timing; not needed for the win.
**First step.** Extract the helpers into `shots/lib.mjs` with no check moved; `just shots` output identical.
**Wrong if.** Checks share state across screens (the file says they must not).
*Principle: gather what changes together (CA 13).*

### 5. Write the MCP tool table from the tool specs · S · low risk

**Hurts today.** `docs/mcp.md` changed in 56 commits in three months, more than `engine/src/tools/` (48). Each tool's description lives in its `specs()` and again, reworded, in the doc's table. Nothing checks they agree.
**Proposal.** `argus mcp --list-markdown` prints the table from `Tools::specs()`; a test fails when `docs/mcp.md`'s table differs. The prose around it stays hand-written.
**Buys.** A new or renamed tool is a one-file change; the doc can't drift.
**Instead of.** A test that only checks every tool name appears in the doc. Cheaper, but keeps two descriptions.
**First step.** The test that every spec name appears in `docs/mcp.md` (catches today's drift, if any).
**Wrong if.** The doc's wording is deliberately different from what the model sees (question 2).
*Principle: one home for each piece of knowledge (PoSD 5).*

### 6. One model seam instead of two · M · low risk

**Hurts today.** Every backend is written twice: `providers/` implements `cull::Provider` (Ollama, Claude, ClaudeCode, 1,004 lines) and `chat.rs` implements `Chat` for the same three (507 lines). `providers/mod.rs` still says the Agent "drives the same clients through its own chat seam (`crate::agent`)", which was removed 2026-11-28. "Depend on fewer AI models" keeps touching both.
**Proposal.** Make `Chat` the only model client and move it into `providers/`; the model cull becomes a caller of `Chat` with its own schema, like Suggestions and Keywords. If the model cull isn't needed (question 3), delete it and `providers/`'s cull code instead.
**Buys.** A new model or backend is one impl; timeouts, token caps and logging live once.
**Instead of.** Leave both and fix the stale doc. Cheapest, keeps two of everything.
**First step.** Fix `providers/mod.rs`'s doc comment and rename `chat.rs` to `providers/chat.rs` with a re-export.
**Wrong if.** The cull's streaming (`cull_streaming`) can't be expressed through `Chat`.
*Principle: one place per decision (PoSD 5); merge what shares knowledge (PoSD 9).*

## Keep

- The tool layer as the one way in: the UI (`commands.rs`), MCP, `argus serve` and the CLI all call the same tools, and engine tests drive them. Nothing is MCP-only or UI-only.
- `backend.ts`/`shell.ts` as the only Tauri seam, enforced by `seam-lint`. Proposal 1 copies this pattern.
- `Library` owning shared rules (person-wins on Verdicts and stars, `current_recipe`, `find_photo`), `engine::naming` owning every file and Shoot name, and the TLA+ models plus kill tests for Queue, Import and Export.

## Leave alone

- `engine/src/library/places.rs` (1,245 lines, 4 commits): big but rarely touched.
- `paste.rs` and `domain/settings.ts` share the Paste groups (hidden pair, degree 1.0), but neither has changed since 2026-10-22 and each names the other.
- `pipeline.rs`, `denoise.rs`, `recipe.rs`: wide but stable (11 to 17 commits); they are the develop core.
- `styles.css` (93 commits): churn is design work, and `design-lint` already ratchets it.

## Also considered

- Group `engine/src/`'s 64 flat files into folders (`develop/`, `ai/`, `system/`, `google/`). Helps the newcomer test, but moves paths under many parallel threads; revisit after proposal 1.
- Collapse the five `run_next*` wrappers into one call taking a `Claim` (open since 2026-11-02; Queue churn is low now, so cheap whenever touched).
- Unify Look ids (`tools/looks.rs:359` still appends `-2`). Changes new ids, so it needs a yes; still open.
- Move the remaining 12 live scripts onto `harness.mjs` as each is touched.
- Break the `debug_log`/`logs`/`meter` file cycle. Small and stable.

## Questions for you

1. Is the demo-data prototype (dummy Photos in a browser, no engine) still worth keeping? It decides whether proposal 2 builds a demo adapter or deletes demo mode.
2. Is `argus mcp` still a product surface you use from Claude Desktop, or mainly a test seam? If the latter, proposal 5 can shrink the doc instead.
3. Do we still need the model cull (`--provider ollama|claude-*`), now that the default cull uses no model? If not, proposal 6 becomes a deletion.
