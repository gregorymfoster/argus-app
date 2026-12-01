# 21. Argus keeps the Library's RAW originals compressed on disk, byte for byte the same

Status: accepted (2026-11-29).

## Context

Originals are 73 of the Library's 79 GB on Greg's Mac. 461 of the 722 ARWs are Sony uncompressed RAWs, at about 130 MB each. Greg asked for "the raw compression idea too to save disk space", and on 2026-11-29 he said "do the compressing". The project rules still stand: never write to an original's content, never lose a byte, and keep every file openable by Lightroom and Finder.

macOS's transparent file compression (decmpfs, the format behind `ditto --hfsCompression`) keeps a file's bytes exactly as they were. The kernel decompresses the file as any app reads it. Measured on Greg's Mac the same day, `ditto` compressed a 50 MB text file but skipped every ARW (0% saved, with no compressed flag set). zlib in 64 KiB blocks would save about 20% on the 129 MB uncompressed ARWs and about 8% on the 64 MB compressed ones. The sample RAWs here save 4% to 43%.

## Decision

Argus writes the decmpfs form itself (`engine/src/disk_compression.rs`). That is type 4: zlib blocks in the resource fork, a `com.apple.decmpfs` header and the `UF_COMPRESSED` flag. It writes the copy to a temporary name beside the original and reads it back through the file system. It renames the copy over the original only when the bytes match by blake3, the flag is set, and the original hasn't changed since it was read. Any failure leaves the original as it was. The mtime and permissions carry over.

It runs as the `compress_originals` Queue job (tool `compress_originals`), 10 minutes at a time, with progress in MB. It compresses only RAW originals that Import copied into the Library, and Import queues it for each Shoot it copies in (on a Mac). Old RAWs get compressed without anyone asking (Greg, 2026-11-30): the Queue runs a pass over the whole Library once a day while it has a RAW to compress, so files left as they were aren't retried every few minutes. A file the Library reads where it is, on a card, a disk or anywhere of the person's, is never touched. A file that would save under 3% is left alone, and so is a hard-linked one. Backups, Drive MD5s and the Library's hashes don't change, because the bytes don't.

## Considered and rejected

- **Lossless DNG.** It saves more, about 30 GB, but it replaces the ARW with a different file and needs a DNG writer under an allowed licence. It may come back as an option.
- **Argus's own compressed format.** Lightroom and Finder couldn't open the originals any more.
- **`afsctool`.** It does this from Terminal, but it is GPL and not on the Mac. The format is small enough to write here and test as a pure function.
- **LZFSE (type 12).** It decompresses faster, but the zlib type is the best documented and already measured, so it goes first.

## Costs

Opening a compressed RAW costs the kernel's zlib decompression on top of the read, on the order of a few tenths of a second for a 130 MB file (**Proposed**: to be measured on the Mac). Reading back a compressed 129 MB RAW took 0.41-0.44 s on the M4 Max (2026-11-30). A pass takes the Compute level's share of cores, Gentle by default, but never Background QoS: there one RAW took 6.7 s against 0.9 s at Utility, and at load 100 a pass crawled at 0.4 MB/s. Utility still yields to the person's apps.
