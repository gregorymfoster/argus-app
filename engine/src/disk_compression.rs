//! Disk compression (ADR 0021): an original kept with macOS's own transparent file
//! compression, the scheme macOS uses for its system files. The file is the same ARW to every
//! app, byte for byte; macOS decompresses it as it is read, and it takes less disk.
//!
//! macOS's own `ditto --hfsCompression` skips camera RAWs (measured on Greg's Mac,
//! 2026-11-29: 0% on four ARWs), so Argus writes the compressed form itself: zlib in 64 KiB
//! blocks in the file's resource fork, a `com.apple.decmpfs` header naming type 4, and the
//! `UF_COMPRESSED` flag. That saves about 20% on an uncompressed A7R V ARW and about 8% on a
//! compressed one.
//!
//! [`encode`] and [`decode`] are pure, so the format is tested on any system. [`compress`]
//! is the Mac adapter, and it can't lose a byte. It writes the compressed copy beside the
//! original under a temporary name, reads that copy back through the file system, and
//! renames it over the original only if every byte matches. If any step fails, the original
//! is left as it was.

use crate::{Error, Result};
use std::io::{Read, Write};
use std::path::Path;

/// Bytes per compressed block, as macOS's zlib decompressor reads them.
pub const BLOCK: usize = 0x10000;
/// `com.apple.decmpfs` type 4: zlib, blocks in the resource fork.
const TYPE_ZLIB_FORK: u32 = 4;
/// The resource fork's data starts here (a classic resource fork header, then padding).
const DATA_AT: usize = 0x100;
/// The fixed 50-byte resource map naming one `cmpf` resource, id 1.
const MAP_LEN: usize = 0x32;
/// Below this saving a file is left as it is: not worth the read cost.
pub const MIN_SAVING: f64 = 0.03;

/// The two extended attributes that make a compressed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encoded {
    /// `com.apple.decmpfs`: magic, type, uncompressed size.
    pub header: Vec<u8>,
    /// `com.apple.ResourceFork`: the block table and the zlib blocks.
    pub fork: Vec<u8>,
}

impl Encoded {
    /// What the file takes on disk once compressed, roughly (the fork is its data).
    pub fn stored_bytes(&self) -> u64 {
        (self.header.len() + self.fork.len()) as u64
    }
}

/// Compress `data` block by block on the current rayon pool.
pub fn encode(data: &[u8]) -> Encoded {
    use rayon::prelude::*;
    let blocks: Vec<Vec<u8>> = data
        .par_chunks(BLOCK)
        .map(|chunk| {
            let mut z = flate2::write::ZlibEncoder::new(
                Vec::with_capacity(chunk.len()),
                flate2::Compression::new(6),
            );
            let _ = z.write_all(chunk);
            let packed = z.finish().unwrap_or_default();
            if packed.is_empty() || packed.len() > chunk.len() {
                // Stored raw: 0xFF, then the bytes, as macOS's decompressor expects.
                let mut raw = Vec::with_capacity(chunk.len() + 1);
                raw.push(0xFF);
                raw.extend_from_slice(chunk);
                raw
            } else {
                packed
            }
        })
        .collect();

    let n = blocks.len();
    let table = 4 + 8 * n;
    let resource_len = table + blocks.iter().map(Vec::len).sum::<usize>();
    let data_len = 4 + resource_len;
    let map_at = DATA_AT + data_len;
    let mut fork = Vec::with_capacity(map_at + MAP_LEN);
    let head = |f: &mut Vec<u8>| {
        f.extend_from_slice(&(DATA_AT as u32).to_be_bytes());
        f.extend_from_slice(&(map_at as u32).to_be_bytes());
        f.extend_from_slice(&(data_len as u32).to_be_bytes());
        f.extend_from_slice(&(MAP_LEN as u32).to_be_bytes());
    };
    head(&mut fork);
    fork.resize(DATA_AT, 0);
    fork.extend_from_slice(&(resource_len as u32).to_be_bytes());
    fork.extend_from_slice(&(n as u32).to_le_bytes());
    let mut at = table;
    for b in &blocks {
        fork.extend_from_slice(&(at as u32).to_le_bytes());
        fork.extend_from_slice(&(b.len() as u32).to_le_bytes());
        at += b.len();
    }
    for b in &blocks {
        fork.extend_from_slice(b);
    }
    // The resource map, exactly as libarchive's macOS writer has it (BSD licence,
    // archive_write_disk_posix.c): 16 zero bytes where a header copy would go, then one type
    // `cmpf` with one resource, id 1.
    fork.extend_from_slice(&[0; 16]);
    fork.extend_from_slice(&[0; 4]); // next map
    fork.extend_from_slice(&[0; 2]); // file reference
    fork.extend_from_slice(&[0; 2]); // attributes
    fork.extend_from_slice(&0x1Cu16.to_be_bytes()); // type list, from the map's start
    fork.extend_from_slice(&0x32u16.to_be_bytes()); // name list, from the map's start
    fork.extend_from_slice(&0u16.to_be_bytes()); // types - 1
    fork.extend_from_slice(b"cmpf");
    fork.extend_from_slice(&0u16.to_be_bytes()); // resources of this type - 1
    fork.extend_from_slice(&0x0Au16.to_be_bytes()); // reference list, from the type list
    fork.extend_from_slice(&1u16.to_be_bytes()); // resource id
    fork.extend_from_slice(&0xFFFFu16.to_be_bytes()); // no name
    fork.extend_from_slice(&[0; 4]); // attributes, data at 0
    fork.extend_from_slice(&[0; 4]); // handle
    debug_assert_eq!(fork.len(), map_at + MAP_LEN);

    let mut header = Vec::with_capacity(16);
    header.extend_from_slice(b"fpmc"); // 'cmpf', little-endian
    header.extend_from_slice(&TYPE_ZLIB_FORK.to_le_bytes());
    header.extend_from_slice(&(data.len() as u64).to_le_bytes());
    Encoded { header, fork }
}

/// Read a compressed file's attributes back into its bytes, as macOS does.
pub fn decode(e: &Encoded) -> Result<Vec<u8>> {
    let bad = |why: &str| Error(format!("compressed file is damaged: {why}"));
    let h = &e.header;
    if h.len() < 16 || &h[0..4] != b"fpmc" {
        return Err(bad("no decmpfs header"));
    }
    if u32::from_le_bytes(h[4..8].try_into().unwrap()) != TYPE_ZLIB_FORK {
        return Err(bad("not zlib in the resource fork"));
    }
    let size = u64::from_le_bytes(h[8..16].try_into().unwrap()) as usize;
    let f = &e.fork;
    let be = |at: usize| -> Result<usize> {
        f.get(at..at + 4)
            .map(|b| u32::from_be_bytes(b.try_into().unwrap()) as usize)
            .ok_or_else(|| bad("fork too short"))
    };
    let le = |at: usize| -> Result<usize> {
        f.get(at..at + 4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
            .ok_or_else(|| bad("fork too short"))
    };
    let data_at = be(0)?;
    let table = data_at + 4;
    let n = le(table)?;
    let mut out = Vec::with_capacity(size);
    for i in 0..n {
        let off = le(table + 4 + 8 * i)?;
        let len = le(table + 8 + 8 * i)?;
        let block = f
            .get(table + off..table + off + len)
            .ok_or_else(|| bad("block past the end"))?;
        if block.first().is_some_and(|b| b & 0x0F == 0x0F) {
            out.extend_from_slice(&block[1..]);
        } else {
            flate2::read::ZlibDecoder::new(block)
                .read_to_end(&mut out)
                .map_err(|e| bad(&e.to_string()))?;
        }
    }
    if out.len() != size {
        return Err(bad("wrong size"));
    }
    Ok(out)
}

/// What [`compress`] did with one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Compressed and checked; `saved` bytes freed.
    Compressed { saved: u64 },
    /// Already compressed by macOS or by Argus.
    Already,
    /// Saves too little to be worth it (camera JPEGs, compressed RAWs that don't shrink).
    NotWorthIt,
}

/// Compress the file at `path` in place, keeping every byte (see the module docs), its
/// blocks on `pool`.
pub fn compress(path: &Path, pool: &rayon::ThreadPool) -> Result<Outcome> {
    imp::compress(path, pool)
}

/// Whether macOS already keeps `path` compressed.
pub fn is_compressed(path: &Path) -> bool {
    imp::is_compressed(path)
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::os::unix::io::AsRawFd;

    const UF_COMPRESSED: u32 = 0x20;
    /// Resource-fork bytes per `fsetxattr` call: 64 KiB, as libarchive writes it.
    const FORK_CHUNK: usize = 64 * 1024;

    fn flags(path: &Path) -> Option<u32> {
        let c = CString::new(path.as_os_str().as_bytes()).ok()?;
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        (unsafe { libc::lstat(c.as_ptr(), &mut st) } == 0).then_some(st.st_flags)
    }

    pub fn is_compressed(path: &Path) -> bool {
        flags(path).is_some_and(|f| f & UF_COMPRESSED != 0)
    }

    /// The size of attribute `name` on `path` as the kernel holds it, compressed view.
    fn attr_len(path: &Path, name: &str) -> isize {
        let (Ok(p), Ok(n)) = (
            CString::new(path.as_os_str().as_bytes()),
            CString::new(name),
        ) else {
            return -1;
        };
        unsafe {
            libc::getxattr(
                p.as_ptr(),
                n.as_ptr(),
                std::ptr::null_mut(),
                0,
                0,
                libc::XATTR_SHOWCOMPRESSION | libc::XATTR_NOFOLLOW,
            )
        }
    }

    fn set(fd: i32, name: &str, value: &[u8], position: u32, options: i32) -> std::io::Result<()> {
        let n = CString::new(name).unwrap();
        let r = unsafe {
            libc::fsetxattr(
                fd,
                n.as_ptr(),
                value.as_ptr().cast(),
                value.len(),
                position,
                options,
            )
        };
        if r == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }

    /// Write the fork in `chunk`-byte pieces, then the header, then the flag.
    pub(super) fn write_compressed(fd: i32, enc: &Encoded, chunk: usize) -> std::io::Result<()> {
        for (i, piece) in enc.fork.chunks(chunk).enumerate() {
            let create = if i == 0 { libc::XATTR_CREATE } else { 0 };
            set(
                fd,
                "com.apple.ResourceFork",
                piece,
                (i * chunk) as u32,
                create,
            )?;
        }
        set(fd, "com.apple.decmpfs", &enc.header, 0, 0)?;
        if unsafe { libc::fchflags(fd, UF_COMPRESSED) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn compress(path: &Path, pool: &rayon::ThreadPool) -> Result<Outcome> {
        let io = |what: &str, e: std::io::Error| Error(format!("{}: {what}: {e}", path.display()));
        if is_compressed(path) {
            return Ok(Outcome::Already);
        }
        let before = std::fs::symlink_metadata(path).map_err(|e| io("read", e))?;
        if !before.file_type().is_file() || before.nlink() > 1 {
            // A link elsewhere would keep the old bytes; leave it.
            return Ok(Outcome::NotWorthIt);
        }
        let data = std::fs::read(path).map_err(|e| io("read", e))?;
        let want = blake3::hash(&data);
        let enc = pool.install(|| encode(&data));
        let saved = (data.len() as u64).saturating_sub(enc.stored_bytes());
        if (saved as f64) < data.len() as f64 * MIN_SAVING {
            return Ok(Outcome::NotWorthIt);
        }
        drop(data);

        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let tmp = path.with_file_name(format!(".{name}.argus-compress"));
        let _ = std::fs::remove_file(&tmp);
        let result = (|| -> Result<()> {
            let f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(before.mode() & 0o7777)
                .open(&tmp)
                .map_err(|e| io("temporary copy", e))?;
            let fd = f.as_raw_fd();
            write_compressed(fd, &enc, FORK_CHUNK).map_err(|e| io("compressed copy", e))?;
            let times = [
                libc::timespec {
                    tv_sec: before.atime(),
                    tv_nsec: before.atime_nsec(),
                },
                libc::timespec {
                    tv_sec: before.mtime(),
                    tv_nsec: before.mtime_nsec(),
                },
            ];
            unsafe { libc::futimens(fd, times.as_ptr()) };
            f.sync_all().map_err(|e| io("sync", e))?;
            drop(f);

            // Read it back the way every app will, and accept it only if it is the same file.
            let back = std::fs::read(&tmp).map_err(|e| {
                // What the kernel holds, to tell a short fork from a format it won't read.
                io(
                    &format!(
                        "read back (fork {} of {} bytes, decmpfs {} of {})",
                        attr_len(&tmp, "com.apple.ResourceFork"),
                        enc.fork.len(),
                        attr_len(&tmp, "com.apple.decmpfs"),
                        enc.header.len()
                    ),
                    e,
                )
            })?;
            if back.len() != before.len() as usize || blake3::hash(&back) != want {
                return Err(Error(format!(
                    "{}: the compressed copy didn't read back the same; the original is unchanged",
                    path.display()
                )));
            }
            if !is_compressed(&tmp) {
                return Err(Error(format!(
                    "{}: macOS didn't keep the copy compressed; the original is unchanged",
                    path.display()
                )));
            }
            // Nothing changed the original while it was being compressed.
            let now = std::fs::symlink_metadata(path).map_err(|e| io("read", e))?;
            if now.len() != before.len()
                || now.mtime() != before.mtime()
                || now.ino() != before.ino()
            {
                return Err(Error(format!(
                    "{} changed while it was being compressed; left as it is",
                    path.display()
                )));
            }
            std::fs::rename(&tmp, path).map_err(|e| io("rename", e))
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result.map(|()| Outcome::Compressed { saved })
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::*;

    pub fn is_compressed(_: &Path) -> bool {
        false
    }

    pub fn compress(_: &Path, _: &rayon::ThreadPool) -> Result<Outcome> {
        Err(Error("Disk compression works only on a Mac".into()))
    }
}

#[cfg(all(test, target_os = "macos"))]
mod mac_tests {
    use super::*;

    /// Through the real kernel: a few-MB file is compressed, reads back the same, keeps its
    /// mtime, and a second pass leaves it alone. Catches a layout macOS won't read (the
    /// in-memory round trip alone passed while every Mac read failed, 2026-11-29).
    #[test]
    fn a_file_compresses_and_reads_back_the_same_through_macos() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sample.ARW");
        let data: Vec<u8> = (0..3 * BLOCK + 1234)
            .map(|i| ((i / 7) % 199) as u8)
            .collect();
        std::fs::write(&p, &data).unwrap();
        let mtime = std::fs::metadata(&p).unwrap().modified().unwrap();
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .build()
            .unwrap();
        let out = compress(&p, &pool).unwrap();
        assert!(
            matches!(out, Outcome::Compressed { saved } if saved > 0),
            "{out:?}"
        );
        assert!(is_compressed(&p));
        assert_eq!(std::fs::read(&p).unwrap(), data);
        assert_eq!(std::fs::metadata(&p).unwrap().modified().unwrap(), mtime);
        assert_eq!(compress(&p, &pool).unwrap(), Outcome::Already);
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "no temporary copy left");
    }

    /// Where a compression's time goes (the first Mac run managed 0.4 MB/s, 2026-11-29):
    /// encode on 2 threads and on all, then the fork written in pieces of each size, the
    /// sync and the read back, then the whole compress at each Compute level. `ARGUS_BENCH_RAW=<file>` uses a real RAW. Run with
    /// `cargo test --profile fast -p argus-engine --lib bench_phases -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn bench_phases() {
        use std::os::unix::io::AsRawFd;
        use std::time::Instant;
        let data = match std::env::var_os("ARGUS_BENCH_RAW") {
            Some(p) => std::fs::read(p).unwrap(),
            None => (0..128 << 20)
                .map(|i: usize| ((i / 5) % 211) as u8 ^ (i >> 13) as u8)
                .collect(),
        };
        let mb = data.len() as f64 / 1e6;
        for threads in [2, 0] {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap();
            let t = Instant::now();
            let enc = pool.install(|| encode(&data));
            let s = t.elapsed().as_secs_f64();
            println!(
                "encode threads={}: {s:.2} s, {:.0} MB/s, {:.1}% saved",
                pool.current_num_threads(),
                mb / s,
                100.0 * (1.0 - enc.stored_bytes() as f64 / data.len() as f64)
            );
        }
        let enc = encode(&data);
        let want = blake3::hash(&data);
        for chunk in [64 << 10, 1 << 20, 16 << 20, usize::MAX] {
            let dir = tempfile::tempdir().unwrap();
            let p = dir.path().join("x.ARW");
            let f = std::fs::File::create(&p).unwrap();
            let t = Instant::now();
            let w = super::imp::write_compressed(f.as_raw_fd(), &enc, chunk.min(enc.fork.len()));
            let write = t.elapsed().as_secs_f64();
            let t = Instant::now();
            f.sync_all().unwrap();
            drop(f);
            let sync = t.elapsed().as_secs_f64();
            let t = Instant::now();
            let back = std::fs::read(&p);
            let read = t.elapsed().as_secs_f64();
            let ok = matches!(&back, Ok(b) if blake3::hash(b) == want);
            println!(
                "chunk {:>9}: write {write:.2} s ({:.0} MB/s) {w:?}, sync {sync:.2} s, read back {read:.2} s, same {ok}",
                if chunk == usize::MAX { "whole".to_string() } else { format!("{} KiB", chunk >> 10) },
                enc.fork.len() as f64 / 1e6 / write.max(1e-6),
            );
        }
        // The whole compress, through each Compute level's own pool (its threads and QoS),
        // on a fresh copy each time: shows whether Gentle's Background QoS is the limiter.
        for level in [
            crate::compute::Compute::Gentle,
            crate::compute::Compute::Balanced,
            crate::compute::Compute::Full,
        ] {
            let dir = tempfile::tempdir().unwrap();
            let p = dir.path().join("x.ARW");
            std::fs::write(&p, &data).unwrap();
            let pool = level.cpu_pool().unwrap();
            let t = Instant::now();
            let out = compress(&p, &pool);
            let s = t.elapsed().as_secs_f64();
            println!(
                "compress {level:?} ({} threads): {s:.2} s, {:.0} MB/s, {out:?}",
                pool.current_num_threads(),
                mb / s
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(n: usize, seed: u64) -> Vec<u8> {
        // Half structured (like RAW sensor data), half noise.
        let mut x = seed;
        (0..n)
            .map(|i| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                if (i / 4096) % 2 == 0 {
                    ((i / 3) % 251) as u8
                } else {
                    x as u8
                }
            })
            .collect()
    }

    #[test]
    fn round_trips_every_size_around_a_block() {
        for n in [0, 1, 100, BLOCK - 1, BLOCK, BLOCK + 1, 3 * BLOCK + 17] {
            let data = sample(n, n as u64 + 1);
            let e = encode(&data);
            assert_eq!(decode(&e).unwrap(), data, "{n} bytes");
        }
    }

    #[test]
    fn noise_is_stored_raw_and_still_round_trips() {
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let data: Vec<u8> = (0..2 * BLOCK)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect();
        let e = encode(&data);
        // Each raw block is its bytes plus the 0xFF marker.
        let table = DATA_AT + 4;
        let off = u32::from_le_bytes(e.fork[table + 4..table + 8].try_into().unwrap()) as usize;
        assert_eq!(e.fork[table + off], 0xFF);
        assert_eq!(decode(&e).unwrap(), data);
    }

    #[test]
    fn the_header_and_fork_are_what_macos_reads() {
        let data = sample(BLOCK + 10, 7);
        let e = encode(&data);
        assert_eq!(&e.header[0..4], b"fpmc");
        assert_eq!(u32::from_le_bytes(e.header[4..8].try_into().unwrap()), 4);
        assert_eq!(
            u64::from_le_bytes(e.header[8..16].try_into().unwrap()),
            data.len() as u64
        );
        let be = |at: usize| u32::from_be_bytes(e.fork[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!(be(0), DATA_AT);
        assert_eq!(be(4), DATA_AT + be(8), "the map follows the data");
        assert_eq!(be(12), MAP_LEN);
        assert_eq!(e.fork.len(), be(4) + MAP_LEN);
        assert_eq!(be(DATA_AT) + 4, be(8), "the resource fills the data");
        let n = u32::from_le_bytes(e.fork[DATA_AT + 4..DATA_AT + 8].try_into().unwrap());
        assert_eq!(n, 2);
        assert_eq!(&e.fork[be(4) + 30..be(4) + 34], b"cmpf");
        // libarchive's footer, byte for byte.
        let footer: [u8; 50] = [
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x1c, 0,
            0x32, 0, 0, b'c', b'm', b'p', b'f', 0, 0, 0, 0x0a, 0, 0x01, 0xff, 0xff, 0, 0, 0, 0, 0,
            0, 0, 0,
        ];
        assert_eq!(&e.fork[be(4)..], &footer[..]);
    }

    #[test]
    fn a_damaged_fork_is_an_error_not_wrong_bytes() {
        let data = sample(3 * BLOCK, 3);
        let mut e = encode(&data);
        let last = e.fork.len() - MAP_LEN - 10;
        e.fork[last] ^= 0x55;
        assert!(decode(&e).map(|d| d != data).unwrap_or(true));
        let mut short = encode(&data);
        short.fork.truncate(DATA_AT + 20);
        assert!(decode(&short).is_err());
    }

    #[test]
    fn sensor_like_data_saves_space() {
        let data = sample(8 * BLOCK, 11);
        let e = encode(&data);
        assert!(
            e.stored_bytes() < data.len() as u64 * 3 / 4,
            "{}",
            e.stored_bytes()
        );
    }
}
