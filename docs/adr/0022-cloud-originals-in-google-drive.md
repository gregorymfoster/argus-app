# 22. Originals can live only in Google Drive, with their previews on the Mac

Status: accepted (2026-12-12). Builds on ADR 0020.

## Context

Greg's Library is about 79 GB, 73 GB of it RAW originals. Since 0.1.29 a Google Drive place keeps a checked copy of every original, but only as a copy: the Mac still holds them all. On 2026-12-08 he asked whether Argus could use Drive for storage to save disk, and on 2026-12-12 said "build that". Cloud Lightroom, which he uses, does this: originals live in the cloud, the Mac keeps previews and downloads an original when it is needed.

## Decision

A Photo's original may be a **cloud original**: its file removed from the Mac because its Google Drive place holds a copy Argus has checked. Everything else about the Photo stays (preview, Verdicts, Recipes, Keywords). Edit, Export and Denoise need the RAW, so the original downloads back first.

- **Only what Argus copied in.** An original Import copied into the Library can leave. A file the Library reads where it is belongs to the person, and Argus never removes it.
- **Checked twice before it leaves.** The place's manifest must list the file with the Photo's own blake3 and size and an MD5 from Drive, and Drive is asked again, just before, for the file's size, MD5 and bin state. The person may have binned it since the last backup.
- **Saved before it leaves, forgotten after it is back.** A `cloud_originals` row is committed before the file is removed, and deleted only after a download, hashed as it arrives and checked against the Photo's blake3, is renamed into place. Both steps run under one OS file lock per Library, so a free and a download in two processes can't interleave into an original Argus has lost track of. `formal/CloudOriginals.tla` checks this with kills at every step; three of its six mutations are the ordering or locking going wrong.
- **Automatic, like Lightroom** (Greg's card, 2026-12-12). The setting `keep_originals` is Keep all (the default), Up to a limit, or Only previews. Under a limit, reserve space for originals without a verified copy, pending Export items and the recently opened Photo. Favor the last week's Picks, then undecided frames, then Rejects, with older Shoots ordered by use. Recheck the policy and active work when a queued removal runs. Drive coverage comes from matching the manifest to the Library, including Photos already offloaded. Each download uses an exclusive temporary file, so an interrupted second client cannot publish partial bytes through the first. The Queue looks every few minutes and frees the rest in batches of 200, one job at a time. What an AI app is working on also stays: every frame but the Rejects of a Shoot it made a call about in the last 24 hours (2027-01-01, **Proposed**; `library/at_work.rs`), because it comes back to the RAWs between its looks and the person's answers, and a fetch takes minutes. Backups and frees stop after the file they are on when a download is waiting, since they share one lane. Opening a cloud original downloads it with a progress bar (Greg's second card); Smart Previews wait.
- **Drive is never changed by it.** Freeing space writes nothing to Drive. A Drive place holding cloud originals can't be removed, and backups skip them (they are already there).

Clear cache preserves the Drive manifest and transfer lock. Storage counts RAWs in `originals/` that have no catalog row separately. They stay in place and need independent review. The local originals limit excludes previews and Denoise. Background Denoise stops before using the last 2 GiB of free disk space. Within the 10 GiB cache, speculative jobs leave 1 GiB available, Picks leave 700 MiB and the next three Picks leave 400 MiB for the open Photo.

## Considered and rejected

- **Smart Previews** (an editable smaller copy of each Photo, as Lightroom keeps): instant offline edits, but a new image format and weeks of engine work. Later, if downloads on open feel slow.
- **Inferring the state from a missing file and the manifest.** A missing file has other causes (a disk away, a moved folder); an explicit row says Argus removed it.
- **A second copy required before freeing** (Drive plus a disk): safer, but most people have only Drive, and Drive keeps binned files 30 days. **Proposed**: revisit if Greg wants it.
