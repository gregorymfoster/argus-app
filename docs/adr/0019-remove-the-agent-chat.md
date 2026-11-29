# 0019. Remove the Agent chat

Status: accepted (2026-11-28). Supersedes ADR 0008 (the Agent's JSON step protocol). The `Chat` seam it described stays, in `engine/src/chat.rs`, for the one-turn model jobs.

## Context

Argus had an Agent: a chat panel on the right of every screen where Greg typed "fix the lighting on this one" and a tool-use loop over a large local model (Qwen 3.8 27B by default) edited through the tool layer. Greg asked on 2026-11-28 whether Argus could depend on fewer models, then decided: "Let's remove the agent chat feature and therefore our dependency on the heavier models... Could we use smaller models all the way?"

The benches backed him. On the edit bench (139 cases, dE to Greg's own edits) Suggestions with no model at all (Auto + Edit head + Adaptive layer + each character's start) scored 10.34 first take and 9.59 best of three, at 2 s a Photo. On 20 paired cases a Claude take scored 10.31 and 9.17, at 23 s a Photo. Greg's own blind taps had the no-model head level with a model take, 29 to 28. The cull already used no model (rules plus the Taste head). The Agent was the one feature that needed a large model to work at all.

## Decision

- The engine's Agent (`agent.rs`, the `agent` command, `argus agent`) is gone. What it shared with the other model jobs (one model turn in, JSON out, through Ollama, Claude Code or the Claude API) moved to `engine/src/chat.rs`, which also has a `rules` provider that answers with no model.
- The right-hand panel shows only controls: Edit's sliders and the Look's. Grid, Loupe and People get the full width (Greg picked "Remove the panel" on 2026-11-28).
- The AI cull runs from the grid's toolbar button (and the Shoot's menu and ⌘K), shows its progress in a toast and in Background work, and ends with a toast that says what changed, with Undo. Auto all reports the same way. Like Lightroom.
- ⌘K searches and runs commands; it no longer forwards a request to the Agent. ⌘L is free.

## Consequences

- No feature needs a large model by itself. Greg picked qwen3-vl 2B to replace Qwen 27B and Gemma 26B (card, 2026-11-28). Suggestions and Preset ranking now use no model unless a cloud Provider is chosen: Suggestions start from Auto, the Edit head, the Adaptive layer and each character's look (`suggest::provider`), and Preset ranking puts first the Presets whose tiles land nearest the Photo's Auto develop (`preset_rank::nearest`). Only Keywords and captions and Shoot names call a local model; the default switched to the 2B on 2026-11-29 after `bench/small_models.py` on Greg's Library (ADR 0006).
- A free-form request ("make the whole Shoot warmer") now goes through the same buttons a person uses: Presets, Apply look, Sync. The MCP server still serves every tool, so Claude Desktop or Claude Code can drive a Library from a conversation, on the person's own subscription.
- Bringing chat back would mean restoring `agent.rs` from git history (commit before this ADR) and a panel to host it.
