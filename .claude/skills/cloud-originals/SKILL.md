---
name: cloud-originals
description: TLA+ model of Cloud originals (originals freed from the Mac to a Google Drive place and downloaded back, by two processes, killed at any step). Use before and after changing library/places/cloud.rs, the cloud_originals table, or the free_up_space/download_originals jobs, and to read a broken rule from `scripts/formal`.
---

# Cloud originals, model-checked

`formal/CloudOriginals.tla` models one Photo whose original is freed (row, then unlink) and downloaded back (temp file, hash check, rename, then the row goes) by the app's Queue and two concurrent downloads, each killed up to twice, while the person may bin or replace the copy in Drive at any moment. Created 2026-12-12 with the feature (ADR 0022), under the routine in `docs/formal.md`.

## Run it

```sh
scripts/formal                                              # every model
scripts/formal --trace CloudOriginals-two Tracked           # shortest path to a broken rule
scripts/formal --mutations                                  # every rule catches its bug
```

## The rules

Config `CloudOriginals-two`: a free and two downloads, 2 runs each, up to 2 kills.

| Rule | In words | Harm if broken |
| --- | --- | --- |
| `Tracked` | An original not on the Mac always has its `cloud_originals` row | Argus calls it missing though Drive has it; Remove of the Drive place would strand it |
| `FreedOnlyWhenChecked` | A file is removed only after Drive said, just then, that its copy is there at the same size and MD5 | The only copy lost |
| `PutBackIsTheOriginal` | A downloaded file takes the original's place only if it has the Photo's blake3 | Edits and Exports from the wrong bytes |

The lock (`hold`, an OS file lock in `cache/cloud-originals.lock`) is what keeps `Tracked`: without it a free can unlink a file a download just renamed in, and the download then drops the row (two mutations show it).

## When you change the covered code

Same steps as the `export-resume` skill: `--stale`, mirror the change in the model (one action = one syscall or one statement), `scripts/formal`, a mutation for each new rule, then move `sync:`.

## What it does not cover

Two Photos (they share nothing but the lock); the Drive place removed while it holds cloud originals (`remove_backup_place` refuses); Remove from Library (the row moves to `trash.db` with the Photo, found by its foreign key).

## Coverage record

2027-01-01. An AI app's Shoot is in `busy_originals`, so its originals are skipped while it works, and a free stops between Photos when a download waits (`stop` in place of a time budget). Both only skip a Photo before FStart; the steps for one Photo are unchanged.

model: CloudOriginals
sync: f9374d331ecb842dbee786936c60e8260b12e740

- covers: engine/src/library/places/cloud.rs

Functions: `Library::{free_up_space, download_originals}`, `hold`.
