# Architecture review: Argus, 2026-12-12

*Second pass the same day, with a fuller read of the code. It replaces the morning's three-proposal version: 7 to 9 stand, 10 to 12 are new.*

**Verdict.** Holding. The engine's seams are sound and every December 4 proposal held. The fuller read found two older costs the first pass missed: an Export's loop is written twice (window and engine), and the open Shoot lives in mutable globals in a file called `dummy.ts`.
**Do first.** Proposal 7, before the cloud originals UI is built on it. Then the first step of 10, which also fixes a small bug.
**Since last time.** Scoreboard flat or better against 2026-12-04: largest file 1,872 to 1,507, hidden couplings 17 to 16, exposure 38% to 37%, one more file cycle (`coreml.rs` and `coreml_cache.rs`). Proposals 1, 3, 4, 5, 6 done; 2 in progress, its ratchet unchanged at 151. Both `seam-lint` rules pass. No rule broken.
**Assumed.** Next: the cloud originals UI and its automatic policy (ADR 0022, cards pending), Export and Denoise speed, more Shoot operations. Reviewed `apps/mac/argus` on Hydra main at 3fccf57.

## Scorecard

| Lens | Rating | Evidence |
|---|---|---|
| 1. Structure follows change | Sound | 20% of changes touch 3+ components, same as last time |
| 2. Dependency direction | Sound (was Slipping) | `seam-lint` passes; no domain file names `crate::tools` |
| 3. Deep modules | Slipping (was Sound) | Open Shoot is five mutable globals read by 34 files; `live.ts` offers 72 names |
| 4. Layers earn their keep | Slipping | Export's loop exists in the window and in `jobs/resume.rs`; 151 `LIVE` mentions |
| 5. Code says what it is | Slipping | Live Photos live in `data/dummy.ts`; 65 flat files in `engine/src/` |
| 6. Errors designed away | Sound (was Weak) | `Error::kind()` used by 4 callers; the "in Google Drive" failure is text only |
| 7. Tests part of the design | Sound (was Strong) | Engine: TLA+ and fake-Drive tests. `live.mjs`: 6 commits in a month fixing waits |
| 8. Investment where the work is | Sound | Six proposals landed in two days; `shots.mjs` split |

## Proposals

Listed best first. Numbers are the ledger's, so they are out of order here.

### 7. Give "where is this Photo's original?" one answer · M · low risk

**Hurts today.** Since 213cdceaf an original is on the Mac, only in Drive, or missing. Seven places work that out themselves with their own `exists()` or cloud check (`render.rs:72`, `export.rs:376`, `library/storage.rs:271` and `:379`, `library/places.rs:680`, `library/compress.rs:130`, `tools/exports.rs:227`). Four more decode `photo.path` with no check (`denoise.rs:715`, `analyzers/noise.rs:25`, `library/facts.rs:171`, `tools/looks.rs:285`), so a cloud Photo fails there with a raw file error.
**Proposal.** One call that says where the original is; readers match on it. "In Drive" gets an error kind, so the UI's download bar reads the kind, not the message.

    enum Original { Here(PathBuf), InDrive, Missing }
    impl Library { pub fn original(&self, photo: &Photo) -> Result<Original> }
    ErrorKind::OriginalInDrive      // render, Denoise, Analyze, Export all return it

**Buys.** The cloud originals UI, the automatic free-up policy and any later state (Smart Previews) change one function, not eleven call sites.
**Instead of.** Have `render_in` download on demand so the error never exists. Hides a multi-GB download inside a render call, and the pending card decides how opening should look.
**First step.** Add `Original`, `Library::original` and the error kind; use them in `render.rs` and `export.rs` only.
**Wrong if.** Cloud originals are dropped, or Photos in Drive can never be opened at all.
*Principle: information hiding (PoSD 5); define the special case once (PoSD 10).*

### 10. Run an Export in the engine, as an Import already runs · L · medium risk

**Hurts today.** An Export's loop is written twice: the window (`ui/Export.tsx:178`) and the engine's resume (`jobs/resume.rs:66`). f2871f689 had to change both; a resumed Export still never queues `learn_edits`. The engine guesses whether the window is still exporting with a lease (`compute.rs:237`); a lapsed one made 27 Photos take 29 minutes (2af116698).
**Proposal.** One engine function runs the whole Export (lanes, full disk, learning, sending) and reports progress. The window starts it and watches, as it does with `start_import`. Resume calls the same function.

    before: window loop -> export_photos {photo_ids:[one], sequence_start, sequence_total,
                                          learn:false, run_id}      once per Photo
            resume_run  -> the same calls again, from Rust
    after:  start_export {photo_ids, settings} -> run_id           window polls `progress`
            export::run(lib, run_id)                               first run and resume
            export_photos loses learn, sequence_start, sequence_total

**Buys.** Export speed work and new rules (cloud downloads, sending) change one loop; the lease guess goes; exports from MCP and the CLI get progress and resume.
**Instead of.** Make Export a Queue job. The cleanest end state, but it changes the Queue's policy and `ExportRun.tla` together; do it after this.
**First step.** Move `resume_export`'s loop into one engine function that queues `learn_edits` when it ends, with a test in `engine/tests/resume.rs`. No window change.
**Wrong if.** The window's two lanes beat anything the engine can do itself. Measure with the export speed bench before moving the window over.
*Principle: one home for a decision (PoSD 5); pull complexity down (PoSD 8).*

### 8. Make a Queue job kind one typed value · M · low risk

**Hurts today.** A kind is a string known in six places: `KINDS` and its doc list (`jobs/mod.rs:88`), two matches in `jobs/kinds.rs` (`:46`, `:271`), four lists in `jobs/policy.rs`, and its tool. Miss a policy list and nothing fails. Runners repeat one ritual: 15 progress closures and four "queue the rest" blocks. `kinds.rs` had 12 commits in the last month.
**Proposal.** An `enum Kind` whose methods are exhaustive matches, so the compiler asks for every answer when a kind is added, and a small job context for the ritual. The database and tools keep the string names.

    enum Kind { Suggest, Backup, FreeUpSpace, DownloadOriginals, ... }
    impl Kind { fn as_str, parse, label(args), dedupe_key(args), priority(args),
                lane(), needs_model(), run(ctx) }
    struct JobCtx { fn progress(done, total); fn queue_rest() }

**Buys.** A new job kind is one enum arm that won't compile until its label, priority, lane and runner exist.
**Instead of.** A trait object per kind in a registry. More files, and still nothing forces a policy answer.
**First step.** `enum Kind` with `as_str` and `parse`; `KINDS` and the policy lists built from it. No behaviour change.
**Wrong if.** Job kinds stop being added (three arrived in the last two weeks).
*Principle: strong types (Hydra AGENTS.md); use the language to enforce the shape (CA 34).*

### 11. Give the open Shoot a home of its own · M · low risk

**Hurts today.** The live app's open Shoot (`PHOTOS`, `PHOTO_BY_ID`, `SHOOT`, `OTHER_SHOOTS`, the Stacks) is mutable globals in `data/dummy.ts`, the demo-scene file. 34 files read them. `data/live.ts` and `data/remove.ts` rewrite them in place in about 20 places, then the whole UI is remounted (`main.tsx:66`). Three shipped bugs came from that: aec595fe7, b51f241bc, 4fcef27f2.
**Proposal.** A `data/shoot.ts` that owns those values and every change to them. `dummy.ts` keeps only the demo scenes that seed it. Readers stay as they are for now.

    data/demo.ts    the demo scenes (today's dummy.ts, minus the globals)
    data/shoot.ts   PHOTOS, PHOTO_BY_ID, SHOOT, OTHER_SHOOTS, STACKS
                    replace(photos, shoot, others)  refresh(photos)
                    remove(ids)  restore(photos)
    data/live.ts    asks the engine, then calls shoot.replace(...)

**Buys.** Move, Combine, Split, Remove and Import change the open Shoot through one function each; a later "re-render without remounting" has one place to go.
**Instead of.** A reactive store now (`useSyncExternalStore`, as `data/poll.ts` does). The right end state, but it touches all 34 readers at once.
**First step.** Rename `dummy.ts` to `demo.ts` and move the globals plus `show` and `restack` into `data/shoot.ts`. Imports change; behaviour doesn't.
**Wrong if.** Shoot-level operations are finished changing. Then only the rename is worth doing.
*Principle: obscurity (PoSD 2); hide a decision in one module (PoSD 5).*

### 12. Give the live checks one "the app is idle" signal · S · low risk

**Hurts today.** `prototype/scripts/live.mjs` is the second hotspot: 21 commits in the last month, six of them fixing how a step waits. It has three waiting helpers (`settle`, `soon`, `queueIdle`, `:184` to `:200`), a `__argusWrites` probe and 18 fixed pauses. Each new step picks its own mix.
**Proposal.** The app exposes one probe that is true when no engine call is in flight, no write is queued and no Shoot is opening. `data/backend.ts` already sees every call. Checks wait on it after each action.

    window.__argusIdle(): boolean     in-flight calls 0, queued writes 0, not opening
    live.mjs:  await act();  await idle();  read

**Buys.** New live steps need no chosen pause; a slow box makes checks slower, not wrong.
**Instead of.** Keep tuning waits step by step. Six fixes in a month says that doesn't converge.
**First step.** Add the probe and call it inside `settle` before its condition loop. Remove no pause yet.
**Wrong if.** The races come from the engine's Queue changing data in the background, which the window can't see. Then `queueIdle` has to be part of the signal.
*Principle: tests get an API that hides the structure (CA 28).*

### 9. Move Import out of `data/live.ts` · S · low risk

**Hurts today.** `prototype/src/data/live.ts` offers 72 names to 64 files and changed in 46 commits this year. About 250 of its lines (305 to 600) are Import: scan types, estimates, `liveImport`, `watchImportEnd`. `Import.tsx` changed with it in 15 of its 33 commits.
**Proposal.** A `data/import.ts`, the way `data/export.ts` was cut out on 2026-11-02.
**Buys.** Import changes stop touching the file 64 others import; `live.ts` shrinks toward "ask the engine about the open Shoot".
**Instead of.** Split `live.ts` into five files in one go. Bigger win, but collides with every parallel thread.
**First step.** Move the Import types and the pure text helpers (`importDoneText`, `importFailureText`, `importSeconds`).
**Wrong if.** Import stays as quiet as the last month (3 commits to `Import.tsx`), or its progress state is tangled with the open Shoot's; then only the types and helpers move.
*Principle: gather what changes together (CA 13); narrow a wide interface (PoSD 4).*

## Keep

- The tool layer as the one way in, and as the home of use cases: `tools/exports.rs` and its neighbours hold the orchestration, and engine tests drive them. Proposal 10 keeps that.
- `data/poll.ts`: one poll per command, paused when the window is hidden, re-rendering only on change. Per-Photo facts (eyes, damaged, AI status) all ride on it; the "In Drive" badge should too.
- `store/library.tsx`'s `dispatch`: the one place where writes are optimistic, ordered and undoable.
- Rules as checks: both `seam-lint` greps, the `live-branches` ratchet and the MCP doc test still pass. Cloud originals landed with its ADR, Glossary terms, TLA+ model and fake-Drive tests in one commit.

## Leave alone

- `engine/src/cull.rs` (1,507 lines, the largest file): 1 commit in the last month, and the model cull was kept on purpose.
- `engine/src/commands.rs` (about 45 UI-only commands in one match): 4 commits in the last month, cooling.
- `library/places.rs` (1,260 lines, 5 commits): big, rarely touched, with `cloud.rs` and `drive.rs` already beside it.
- `live.mjs` stays one file (ledger 4); proposal 12 changes how it waits, not its shape.
- Text matches on Google's and Ollama's own error messages (`google_drive.rs:488`, `google_photos.rs:269`, `providers/ollama.rs:571`): they read someone else's wording where it arrives.
- The 0.1.31 release needing four tries: release-tool bugs, already fixed, and a job for a developer-experience review.

## Also considered

- Make the 28 engine modules that nothing outside the crate names crate-private. Tried in a scratch copy: the compiler then reports three dead items (`heal::find_source`, `shoot_match::Model::offset`, `paste::Group.label`); its other 23 warnings are macOS-only code. A small win. `lib.rs`'s "Public surface is deliberately tiny", above 69 public modules, wants rewording either way.
- A test that every command the UI calls exists in the engine. All 114 names do today; cheap to lock in with the next seam change.
- Generate the UI's TypeScript types from the Rust ones. A new dependency for a contract that rarely bites.
- Make every long piece of work a Queue job, Import's thread and statics (`commands.rs:519`) and Export's loop included. The bold end state of proposal 10.
- Split `denoise.rs` (1,249 lines, 49 public names) into model, cache and queueing. Last month's 10 commits did touch the three separately; worth doing the next time it grows.
- Fold the four `run_next_*` variants (11 call sites) into `run_next` with a `Claim` (open since 2026-11-02; Queue churn is low).
- Group `engine/src/`'s 65 flat files into folders, and rename `prototype/` (it is the shipped UI) to `ui/`. Both move paths under parallel threads.
- Unify Look ids (`tools/looks.rs:345` still appends `-2`). Changes new ids, so it needs a yes.
- Break the new `coreml.rs` and `coreml_cache.rs` cycle. Two files, read together anyway.

## Questions for you

1. Is editing a cloud Photo without downloading it (Smart Previews) likely in the next month or two? If so, `Original` in proposal 7 gets a fourth state from the start.
