---
name: briefs
description: Briefs and Asks (a job handed to Claude or ChatGPT, and the edits it asks the person about), with their TLA+ model. Use before and after changing library/briefs.rs, tools/briefs.rs, the Ask screen, the guide or start_here, and to try the whole flow without an AI app.
---

# Briefs and Asks

The person hands Photos to their AI app, it works on Drafts, asks them to choose, and saves. Two processes share the Library: the window (commands in `engine/src/commands.rs`) and the helper the AI app started (`argus mcp`). `docs/mcp.md` has the flow; `engine/src/guide.md` is all the AI app is told.

## Try it without an AI app

```sh
just dev                                                        # the window, on the Library in $lib
argus tool start_brief '{"picks_of": 1, "note": "Warm"}' --library "$lib"
argus tool save_draft '{"drafts": [{"photo_ids": [1,2,3], "name": "Natural", "note": "True to the day", "set": {"exposure": 0.2}}, {"photo_ids": [1,2,3], "name": "Harbor", "note": "Cool and deep", "set": {"exposure": -0.6, "temp": -20}}]}' --library "$lib"
argus tool ask_person '{"photo_ids": [1,2,3], "edits": ["Natural", "Harbor"], "suggested": "Harbor"}' --library "$lib"
argus tool read_answer '{"ask_id": 1, "wait": 45}' --library "$lib"   # answer in the window meanwhile
```

`cd prototype && npm run dev`, then `?ai=choose|check|working|start|unread|paused|done` shows each state on demo photos. `scripts/shots/ai.mjs` takes them all and drives the smokes.

To change how the AI apps edit, change `guide.md`, then hand a few RAWs to a fresh Claude that has only this connector and read what it did:

```sh
claude -p "Edit my latest photos in Argus" --mcp-config argus.json --strict-mcp-config --allowedTools "mcp__argus__*"
```

## The model

`formal/Asks.tla` models the helper refining Drafts and asking, and the window drawing the open Ask and answering it late.

| Rule | In words | Harm if broken |
| --- | --- | --- |
| `OneOpen` | The person has one question at a time | They answer the wrong one |
| `AnswerIsAboutWhatWasShown` | What the app takes an answer to be about is what was on screen | The Shoot gets a style they never saw |
| `AnswersStand` | Nothing that comes later changes or withdraws an answer | Their choice is lost and they're asked again |

An Ask holds whole Recipes, so a Draft that moves on doesn't change it. Asking, handing over a new Brief and ending one withdraw the open Ask in the same transaction. An answer is one `UPDATE` that matches only an Ask still waiting, by the id on screen.

## When you change the covered code

Same steps as the `export-resume` skill: `--stale`, mirror the change in the model (one action = one transaction), `scripts/formal`, a mutation for each new rule, then move `sync:`.

## What it does not cover

Pausing (checked when a call starts, so one already running finishes); `note` and `fixes`, which travel with the choice; Undo all, tested in `engine/tests/briefs.rs`.

## Coverage record

2026-12-31. `last_answer` also reads the Ask's id and whether they took none of the edits. It only reads; asking and answering are unchanged.

model: Asks
sync: f9374d331ecb842dbee786936c60e8260b12e740

- covers: engine/src/library/briefs.rs

Functions: `Library::{ask, answer_ask, open_ask, start_brief, end_brief}`, and `ask_person` and `read_answer` in `engine/src/tools/briefs.rs`.
