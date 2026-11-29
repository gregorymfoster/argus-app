# Card recovery runbook

When a Card hands back damaged files (scan shows `damaged`, a Photo has the `integrity`
Fact, or the person says photos are missing). Worked out on Greg's 2026-11-06 card in about
an hour; this gets it to minutes. Never write to the card, never format it, and tell the
person not to put it back in the camera (the camera rewrites `PRIVATE/DATABASE.BIN`).

1. **Debug log first** (`~/Library/Logs/Argus/debug.jsonl`): `thumbnail` and `import_folder`
   calls show when each file was first read and what failed. A file that was already bad on
   its first read (seconds after mount, before any Import) was not damaged by Argus.
2. **Is the file's header a photo's?** `xxd -l 4 FILE`: ARW/NEF/DNG start `4949 2a00`, JPEG
   `ffd8`. `argus tool check_raw '{"path":"FILE"}'` finds a RAW whose tail is noise or another
   photo.
3. **Raw read of the card** (needs the person's password and Full Disk Access, which this app's
   own processes don't get: `osascript ... with administrator privileges` fails with EPERM, so
   give the person the command for Terminal.app). Unmount first: `diskutil unmount /dev/diskNs1`.
   ```
   sudo /usr/bin/python3 -I scripts/card-recover /dev/rdiskNs1 OUTDIR $(id -u) FIRST LAST
   ```
   It reads the exFAT directory (`DCIM/100MSDCF`) and writes each file from FIRST to LAST (DSC
   numbers) twice: read contiguously from its first cluster (how cameras write) and by its FAT
   chain, plus `report.json` (first cluster, NoFatChain flag, whether the chain is contiguous).
4. **Read the result.** If the contiguous copy is a good photo, the file table was the fault:
   import from OUTDIR. If both copies match the bad file, the blocks themselves hold other data:
   the card's controller lost the writes (2026-11-06: the blocks held December 2025 photos).
   Software can't get those frames back; only a chip-off lab can, so the card must stay as it is.
5. **Carve what is there.** Old frames often survive in those blocks: split the recovered
   region at every cluster that starts with a TIFF header (`II*\0\x08\0\0\0` at a 256 KB
   boundary) and decode each piece (`argus import DIR --library SCRATCH --in-place` renders
   them, so a bad one fails loudly). Show the person a contact sheet before calling anything
   recovered.

Tell the person plainly what can and can't be recovered, and retire the card.
