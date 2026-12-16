# Architecture ledger: Argus

Kept by the `foster-improve-arch` skill. Each review lives in `docs/arch/<date>/review.md` with its `scan.json`. Earlier reviews in another format: `docs/agents/architecture-audit-2026-10-22.md`, `docs/agents/architecture-review-2026-11-02.md`.

## Rules we hold

| Rule | Since | Checked by |
|---|---|---|
| Only `data/backend.ts` and `data/shell.ts` import `@tauri-apps` | 2026-11-02 | `seam-lint` in `justfile` |
| `docs/mcp.md` lists every tool and no other | 2026-12-04 | `tools::the_mcp_doc_lists_every_tool_and_no_other` |
| Recoverable failures are recognised by `Error::kind()`, never by matching our own message text | 2026-12-04 | review |
| Domain modules never call `crate::tools` ("seams point down") | 2026-11-02 | `seam-lint` in `justfile` (since 2026-12-04) |
| Screens don't branch on `LIVE`: the live/demo choice lives in `data/` and `store/library.tsx` | 2026-12-05 | `live-branches` ratchet in `justfile` (151 on 2026-12-05, still 151 on 2026-12-12) |
| Every file, folder, Shoot and Keyword name is built by `engine::naming` | 2026-10-18 | review |
| New capabilities are tools, never MCP-only or UI-only | 2026-10-17 | review |

## House rulings

| Ruling | Since | In their words |
|---|---|---|
| A person's `edit` keeps unknown Recipe fields (`Recipe::other` carries UI-owned fields such as `presets`) | 2026-11-02 | Rejected in the 2026-11-02 review; don't re-suggest |

## Proposals

| # | Proposal | Raised | Status | Note |
|---|---|---|---|---|
| 1 | Make "seams point down" a check, and move the six leaks down | 2026-12-04 | done | 73d542c2d lint, d42f276f3 moves; Greg 2026-12-04: "do the suggestions" |
| 2 | Give the screens one Library adapter, chosen once | 2026-12-04 | in progress | Greg kept demo mode (card, 2026-12-04). Every write (flags, stars, edits, Undo, Suggestions accept, History restore) goes through `store/library.tsx`'s dispatch; the Queue and People reads moved to `data/`. The rest are reads, held by the `live-branches` ratchet (162 to 151) and moved as screens are touched |
| 3 | Give errors a kind for the cases callers branch on | 2026-12-04 | done | 716ed3a9f errorText(), f315bef23 ErrorKind (Stopped, DiskFull, ReplyCutShort); outside services' errors are still read where they arrive |
| 4 | Split `shots.mjs` and `live.mjs` by screen | 2026-12-04 | done | f6ab07184 shots/ split; live.mjs kept whole (its steps run in order on one Library) |
| 5 | Write the MCP tool table from the tool specs | 2026-12-04 | done | 1ffc88f3e added 7 missing tools, 32a83f40d test keeps table and specs in step (table stays hand-written) |
| 6 | One model seam instead of two | 2026-12-04 | done | 585a79593 chat into providers/; model cull kept (Greg 2026-12-05 "continue", recommended option); each backend has one transport (`Ollama::post`, `Claude::send`, `ClaudeCode::run`) shared by the cull and `Chat`. The two traits stay apart: the cull streams with a stall watchdog |
| 7 | Give "where is this Photo's original?" one answer (`Library::original`, `ErrorKind::OriginalInDrive`) | 2026-12-12 | done | 506cc37cd `Photo::original()` -> Here/InDrive/Missing, `Photo.in_drive` in the photos JSON; Greg 2026-12-12: "do it" (all six) |
| 8 | Make a Queue job kind one typed value (`enum Kind`) | 2026-12-12 | in progress | 8f8f0577c `jobs::Kind`, the five kind lists built from it. Next: label, priority and run as Kind methods, and a JobCtx |
| 9 | Move Import out of `data/live.ts` into `data/import.ts` | 2026-12-12 | done | 2d98054c0 (live.ts 906 to 664 lines) |
| 10 | Run an Export in the engine, as an Import already runs (one loop for first run and resume) | 2026-12-12 | done | The window and Queue both call `run_export`. The Run freezes edits and settings, claims each file and records delivery before it finishes. Two Mac comparisons of six RAWs gave identical JPEGs. See `engine/tests/resume.rs`. |
| 11 | Give the open Shoot a home of its own (`data/shoot.ts`), out of the `data/dummy.ts` globals | 2026-12-12 | done | 46ec5fa01 every change to the open Shoot goes through `data/shoot.ts`; `dummy.ts` became `demo.ts` |
| 12 | Give the live checks one "the app is idle" signal | 2026-12-12 | in progress | 6558f2e67 `window.__argusIdle()`, `settle` waits on it. Next: drop `live.mjs`'s fixed pauses flow by flow once the Mac's push gate has run with it |

## Scoreboard

| Date | Cycles (components / files) | Wrong-way deps | Hidden couplings | Changes touching 3+ | Exposure | Largest file |
|---|---|---|---|---|---|---|
| 2026-12-04 | 1 / 7 | 13 | 17 | 20% | 38% | 1,872 (`prototype/scripts/shots.mjs`) |
| 2026-12-12 | 1 / 8 | 13 | 16 | 20% | 37% | 1,507 (`engine/src/cull.rs`) |
