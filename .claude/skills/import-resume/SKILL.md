---
name: import-resume
description: TLA+ model of an Import that copies originals into the Library, killed at any step and resumed (copy through a temp file, rename, Photo rows committed in ready batches). Use before and after changing library/import.rs copy_verified, its commit loop, or the import resume path, and to read a broken rule from `scripts/formal`.
---

# Import resume, model-checked

`formal/ImportRun.tla` models an Import with Copy on (originals into `originals/<Shoot>/`), killed up to twice and resumed the way `resume_run` does: same Shoot, same copy folder, temporary files cleared, every file of the card walked again, files whose hash has a committed Photo row skipped. Photo rows go in one transaction per batch of ready results (`gather`, at most 16), so a kill loses the uncommitted ones while their copies stay. Created 2026-11-06 under the routine in `docs/formal.md`.

## Run it

```sh
scripts/formal                                         # every model; ~3 s
scripts/formal --trace ImportRun-copy OneCopyEach      # shortest path to a broken rule
scripts/formal --mutations                             # every rule catches its bug
scripts/formal --stale                                 # covered code changed since the sync commit
```

## The rules

Config `ImportRun-copy`: 2 files, names up to `-3`, up to 2 kills. Config `ImportRun-damaged`: 3 files, one `Damaged` (fails `rawcheck::sniff` before any copy), one `LateFail` (copied, then fails to develop: its copy is removed), one good; up to 2 kills.

| Rule | In words | Harm if broken |
| --- | --- | --- |
| `OneCopyEach` | Each original is copied into the Library once | DSC1.ARW and DSC1-2.ARW, twice the disk |
| `RowHasCopy` | A saved Photo points at a copy that is there | A Photo with no original |
| `AllImportedWhenDone` | A finished Import brought in every good file | Silent gaps |
| `EveryFileAccountedForWhenDone` | Each file became a Photo or is in the report's `failed` | A Photo lost without a word |
| `NoPhotoOfABadFile` | A file that can't be read never becomes a Photo | A Photo with no picture |
| `NoStrayCopyWhenDone` | Every copy left belongs to a saved Photo | Orphan originals eating disk |
| `NoTmpWhenDone` | No `.argus-tmp` left | Hidden junk |

## Finding, fixed 2026-11-06

A kill after a copy was renamed into place but before its row was committed (formerly up to 500 ms, now a batch of ready results) left the copy with no row; the resumed Import copied it again as `-2` and the first copy stayed, unreferenced. Reproduced by `resume::an_import_killed_after_a_copy_but_before_its_row_was_saved_does_not_copy_it_twice`. Fix: `copy_verified` reuses a file already under the name (or its `-N` names) with the same size and content hash. The old behaviour is a mutation in `formal/ImportRun.mutations`.

## Finding, fixed 2026-11-07

Greg's Menara card: 16 ARWs read as scrambled blocks (the card's file table pointed at the wrong clusters). They passed the old header check (it let non-TIFF data through), were copied, then failed to develop; the copies stayed in `originals/` unreferenced, the split card's second Shoot was deleted for being empty, and `start_import` kept only the last Shoot's report, which the app never showed. Fixes: `rawcheck::sniff` before the copy, `try_process` removes a copy whose Photo fails, `start_import` reports every Shoot's failures, `scan_folder` flags `damaged`. Reproduced by `commands::a_card_with_damaged_files_says_so_and_leaves_nothing_behind` and `library::damaged_files_fail_without_leaving_copies`; the three old behaviours are mutations.

## When you change the covered code

Same steps as the `export-resume` skill: `--stale`, mirror the change in the model (one action = one syscall or one statement; a transaction commit is its own step), `scripts/formal`, a mutation for each new rule, then move `sync:`.

## What it does not cover

Imports without Copy (rows only); the card going away mid-Import (the `card` pause); two Imports into one Shoot at once; "Add to" an existing Shoot (`into_shoot`: the same steps into its folder, tested in `library::import_adds_to_an_existing_shoot`); RAW+JPEG pairs (the JPEG travels with its RAW the same way); the same content twice on one card (deduped by hash in `seen`); previews.

## Coverage record

2027-01-01. A Run counts the files read so far, in the transaction that commits their Photos, and the report names the Shoots that hold the duplicates. The copy, commit and resume steps are the same.

2026-12-30. Gathering a batch moved out of the commit loop into `gather`, unchanged. The copy, commit and resume steps are the same.

2026-12-16. The RAW check reads the TIFF header in one block and still uses checked reads for later tags. The same failures stop the copy. Import registers Suggestions after the Photo rows land. The copy and resume steps are unchanged.

2026-12-14. The owned Auto step after Import passes no external revision map. The copy, verification and resume steps are unchanged.

model: ImportRun
sync: f9374d331ecb842dbee786936c60e8260b12e740

- covers: engine/src/library/import.rs
- covers: engine/src/tools/import.rs
- covers: engine/src/jobs/resume.rs
- covers: engine/src/rawcheck.rs

Functions: `library::import::{copy_verified, clear_tmp, originals_dir}`, `Library::import` (the commit loop and resume), `tools::import::import_files` with `resume_run` (the `import_folder` tool, the Queue's `resume_run` and `argus import` all call it).

2026-12-16. Open Photos records the selected files in the existing Import Run. It reads originals in place and looks up Photo IDs after the batches commit. Copy, cleanup and resume steps are unchanged.
