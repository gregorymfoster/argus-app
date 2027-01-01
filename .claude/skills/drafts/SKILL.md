---
name: drafts
description: TLA+ model of Drafts (an AI editor's named edits beside a Photo's saved edit, committed or undone while the person edits too). Use before and after changing library/drafts.rs, the drafts table, or save_draft and commit_drafts, and to read a broken rule from `scripts/formal`.
---

# Drafts, model-checked

`formal/Drafts.tla` models one Photo with two Drafts. The assistant starts, saves, commits and undoes in any order, with slow work between starting and saving, while the person may save an edit of their own at any moment. Created 2026-12-30 with the feature, under the routine in `docs/formal.md`.

## Run it

```sh
scripts/formal                                         # every model
scripts/formal --trace Drafts-two PersonsEditKept      # shortest path to a broken rule
scripts/formal --mutations                             # every rule catches its bug
```

## The rules

Config `Drafts-two`: two Drafts, up to six edits by either side.

| Rule | In words | Harm if broken |
| --- | --- | --- |
| `PersonsEditKept` | A commit never replaces a person's edit that the Draft wasn't started from | The person's work disappears under the assistant's (Undo still has it, but nobody told them) |
| `SwitchingWorks` | While the person makes no new edit, any Draft can be committed after another was committed or undone | "Try B instead" fails for no reason the person can see |

Each Draft keeps `bases`: the hashes of the saved edits it may replace. They are read with the starting Recipe in one snapshot, before the slow work (Auto, a Spot's source). A commit adds its own edit to the bases of every Draft that was fresh a moment before, never to a stale one. A save that overlaps a commit or an undo may be refused; that is safe, and the Draft is made again.

## When you change the covered code

Same steps as the `export-resume` skill: `--stale`, mirror the change in the model (one action = one transaction), `scripts/formal`, a mutation for each new rule, then move `sync:`.

## What it does not cover

Two Photos in one commit (each is checked in the same transaction, which stops at the first stale one); Suggestions made from Drafts, which follow the Suggestion rules; `drop_drafts`.

## Coverage record

2027-01-01. A commit also lets the Photo's open Suggestions follow it (`takes_follow`): each that could be accepted a moment ago may replace the new edit too. That is Commit's rule for the other Drafts, so a Suggestion is one more name in the model. One commit saves one Draft per Photo; several may be offered side by side, which writes no Version.

model: Drafts
sync: f9374d331ecb842dbee786936c60e8260b12e740

- covers: engine/src/library/drafts.rs

Functions: `Library::{draft_start, save_draft, commit_drafts}`, and `save_drafts` in `engine/src/tools/drafts.rs`.
