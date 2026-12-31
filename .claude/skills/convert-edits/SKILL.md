---
name: convert-edits
description: TLA+ model of moving Photos edited on the old rendering to today's in the background (ADR 0023) while the person edits, undoes and restores Versions. Use before and after changing engine/src/library/convert.rs or engine/src/convert.rs, and to read a broken rule from `scripts/formal`.
---

# Moving edits to today's rendering, model-checked

`formal/Convert.tla` models two Photos and two processes (the app and `argus work`) moving them, killed at any moment, while the person edits, opens another Photo, undoes or puts an old Version back. Created 2026-12-31 with the feature, under the routine in `docs/formal.md`. It goes when the old rendering goes.

## Run it

```sh
scripts/formal                                       # every model
scripts/formal --trace Convert-two PersonsEditKept   # shortest path to a broken rule
scripts/formal --mutations                           # every rule catches its bug
```

## The rules

Config `Convert-two`: two Photos, two processes, up to four Versions by the person.

| Rule | In words | Harm if broken |
| --- | --- | --- |
| `PersonsEditKept` | A Photo edited while its new Version was worked out keeps that edit | A slider the person just moved jumps back |
| `MovedOnce` | A Photo already on today's rendering is never moved again | Each move is a search for a close match, so a second one drifts further from the look |
| `NoneLeftBehind` | A Photo left on the old rendering, and not on screen, can always be taken by an idle process | It stays on the old rendering for good, and breaks when that code is deleted |

The work on one Photo takes a second or so between reading its newest Version and saving. `save_converted` is one statement that adds a Version only right after the one that was read, so no lock is held in between. What waits is read from the Versions themselves (`global.process`), never from a list of what is done.

## When you change the covered code

Same steps as the `export-resume` skill: `--stale`, mirror the change in the model (one action = one transaction), `scripts/formal`, a mutation for each new rule, then move `sync:`.

## What it does not cover

How close the new Version looks (`engine/tests/convert.rs`, `docs/research/lightroom-gap.md`); a Photo whose original is away, which waits as the one on screen does; Looks, read together with the Version; the job itself, which `queue` models.

## Coverage record

model: Convert
sync: 5cf6bd124595e8ba1b3709ab1e331e033a76ea7d

- covers: engine/src/library/convert.rs
- covers: engine/src/convert.rs

Functions: `Library::{to_convert, save_converted}`, and `run` and `one` in `engine/src/convert.rs`.
