# Architecture ledger: Argus

Kept by the `foster-improve-arch` skill. Each review lives in `docs/arch/<date>/review.md` with its `scan.json`. Earlier reviews in another format: `docs/agents/architecture-audit-2026-10-22.md`, `docs/agents/architecture-review-2026-11-02.md`.

## Rules we hold

| Rule | Since | Checked by |
|---|---|---|
| Only `data/backend.ts` and `data/shell.ts` import `@tauri-apps` | 2026-11-02 | `seam-lint` in `justfile` |
| `docs/mcp.md` lists every tool and no other | 2026-12-04 | `tools::the_mcp_doc_lists_every_tool_and_no_other` |
| Recoverable failures are recognised by `Error::kind()`, never by matching our own message text | 2026-12-04 | review |
| Domain modules never call `crate::tools` ("seams point down") | 2026-11-02 | `seam-lint` in `justfile` (since 2026-12-04) |
| Screens don't branch on `LIVE`: the live/demo choice lives in `data/` and `store/library.tsx` | 2026-12-05 | `live-branches` ratchet in `justfile` (151 on 2026-12-05) |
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

## Scoreboard

| Date | Cycles (components / files) | Wrong-way deps | Hidden couplings | Changes touching 3+ | Exposure | Largest file |
|---|---|---|---|---|---|---|
| 2026-12-04 | 1 / 7 | 13 | 17 | 20% | 38% | 1,872 (`prototype/scripts/shots.mjs`) |
