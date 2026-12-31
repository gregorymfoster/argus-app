//! A sanity check of a TIFF-based RAW's headers (ARW, DNG, NEF, CR2) before rawler reads it.
//!
//! rawler 0.8 allocates every header entry's values straight from the count the file claims
//! (`vec![0; count]` in `Entry::parse`). One corrupt byte in a header can claim gigabytes,
//! and a failed allocation aborts the whole process, which `catch_unwind` can't stop: in the
//! app, where the engine runs in-process, one bad file on a card would take Argus down. So
//! the IFDs rawler walks are read here first, and a file with an entry larger than the file
//! itself, or an IFD running past its end, fails as that one Photo with a plain error.

use crate::{Error, Result};
use std::fs::File;
use std::path::Path;

/// IFDs walked at most, so a looping or exploding chain of offsets can't stall the check.
const MAX_IFDS: usize = 64;

/// Bytes per value of each TIFF field type (unknown types count as one byte each).
fn type_size(t: u16) -> u64 {
    match t {
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        5 | 10 | 12 | 16..=18 => 8,
        _ => 1,
    }
}

struct Reader {
    file: File,
    head: Vec<u8>,
    len: u64,
    le: bool,
}

impl Reader {
    fn bytes<const N: usize>(&self, at: u64) -> Option<[u8; N]> {
        use std::os::unix::fs::FileExt;
        if let Some(bytes) = self.head.get(at as usize..at as usize + N) {
            return bytes.try_into().ok();
        }
        let mut b = [0u8; N];
        (at + N as u64 <= self.len && self.file.read_exact_at(&mut b, at).is_ok()).then_some(b)
    }
    fn u16(&self, at: u64) -> Option<u16> {
        let b = self.bytes::<2>(at)?;
        Some(if self.le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    }
    /// The `i`th value of the SHORT or LONG entry at `e` (`count` values).
    fn value(&self, e: u64, i: u64) -> Option<u64> {
        let (typ, count) = (self.u16(e + 2)?, self.u32(e + 4)? as u64);
        let size = match typ {
            3 => 2,
            4 => 4,
            _ => return None,
        };
        if i >= count {
            return None;
        }
        let at = if count * size <= 4 {
            e + 8
        } else {
            self.u32(e + 8)? as u64
        } + i * size;
        match size {
            2 => self.u16(at).map(u64::from),
            _ => self.u32(at).map(u64::from),
        }
    }
    /// The furthest byte the strips (or tiles) of `offsets` and `counts` reach. Reads at most
    /// the first 4096 of them: a RAW keeps its mosaic in a handful.
    fn strips_end(&self, offsets: u64, counts: u64) -> u64 {
        let n = self.u32(offsets + 4).unwrap_or(0).min(4096) as u64;
        (0..n)
            .filter_map(|i| Some(self.value(offsets, i)? + self.value(counts, i)?))
            .max()
            .unwrap_or(0)
    }
    fn u32(&self, at: u64) -> Option<u32> {
        let b = self.bytes::<4>(at)?;
        Some(if self.le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    }
}

/// Whether a photo file starts the way its kind always does: a TIFF header for the
/// TIFF-based RAWs (ARW, CR2, NEF, DNG, ORF, RW2), `ftyp` for CR3, Fuji's tag for RAF, and
/// the JPEG start marker. A file that doesn't is damaged, usually written badly to the card
/// (Greg's 2026-11-06 card had 16 ARWs of scrambled clusters), and fails here, before
/// Import copies it, instead of later as "can't decode" with a copy left behind.
pub fn sniff(path: &Path, head: &[u8]) -> Result<()> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let ok = match ext.as_str() {
        "arw" | "cr2" | "nef" | "dng" | "orf" | "rw2" => {
            head.starts_with(b"II") || head.starts_with(b"MM")
        }
        "cr3" => head.get(4..8) == Some(b"ftyp"),
        "raf" => head.starts_with(b"FUJIFILM"),
        "jpg" | "jpeg" => head.starts_with(&[0xFF, 0xD8]),
        _ => true,
    };
    match ok {
        true => Ok(()),
        false if head.is_empty() => Err(Error(
            "damaged file: it's empty (0 bytes), likely a copy that didn't finish (check it on the camera)".into(),
        )),
        false => Err(Error(format!(
            "damaged file: its first bytes aren't a valid {} header (check it on the camera)",
            ext.to_ascii_uppercase()
        ))),
    }
}

/// Ok when the file isn't TIFF-based (rawler's other readers are not this one's business)
/// or every IFD rawler would walk fits inside the file.
pub fn check(path: &Path) -> Result<()> {
    let file = File::open(path).map_err(|e| Error(format!("read {}: {e}", path.display())))?;
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    // TIFF tags sit together. Do one read for the usual header instead of
    // hundreds of 2 and 4 byte preads on compressed originals. Later IFDs
    // and boundary-straddling values still use the checked positional read.
    use std::os::unix::fs::FileExt;
    let mut head = vec![0u8; len.min(65536) as usize];
    if file.read_exact_at(&mut head, 0).is_err() {
        head.clear();
    }
    let mut r = Reader {
        file,
        head,
        len,
        le: true,
    };
    let le = match r.bytes::<2>(0) {
        Some(m) if &m == b"II" => true,
        Some(m) if &m == b"MM" => false,
        _ => return Ok(()),
    };
    r.le = le;
    let corrupt = |what: String| Err(Error(format!("Damaged RAW file: {what}")));
    // Where the image data ends, by the strips and tiles every IFD points at. A file shorter
    // than that was cut off, usually a copy that didn't finish (2026-11-30 stress card:
    // rawler said "decompress_16le(): buffer too short (42168832 < 85120000)").
    let mut data_end = 0u64;
    let mut stack = vec![r.u32(4).unwrap_or(0) as u64];
    let mut seen = Vec::new();
    while let Some(ifd) = stack.pop() {
        if ifd == 0 || seen.contains(&ifd) {
            continue;
        }
        if seen.len() >= MAX_IFDS {
            return corrupt(format!("more than {MAX_IFDS} header blocks"));
        }
        seen.push(ifd);
        let Some(n) = r.u16(ifd) else {
            return corrupt(format!(
                "a header block at {ifd} lies past the end ({len} bytes)"
            ));
        };
        if ifd + 2 + n as u64 * 12 > len {
            return corrupt(format!(
                "a header block at {ifd} runs past the end ({len} bytes)"
            ));
        }
        for i in 0..n as u64 {
            let e = ifd + 2 + i * 12;
            let (Some(tag), Some(typ), Some(count)) = (r.u16(e), r.u16(e + 2), r.u32(e + 4)) else {
                return corrupt(format!("a header entry at {e} is cut short"));
            };
            let bytes = count as u64 * type_size(typ);
            if bytes > len {
                return corrupt(format!(
                    "tag {tag:#06x} claims {bytes} bytes in a {len}-byte file"
                ));
            }
            if matches!(tag, 0x0111 | 0x0144) {
                let counts = (0..n as u64)
                    .map(|j| ifd + 2 + j * 12)
                    .find(|&c| r.u16(c) == Some(tag + 6));
                if let Some(c) = counts {
                    data_end = data_end.max(r.strips_end(e, c));
                }
            }
            // The IFDs rawler follows: SubIFDs, Exif, GPS and Interoperability.
            if matches!(tag, 0x014A | 0x8769 | 0x8825 | 0xA005) || typ == 13 {
                let at = if bytes <= 4 {
                    e + 8
                } else {
                    r.u32(e + 8).unwrap_or(0) as u64
                };
                for k in 0..count.min(MAX_IFDS as u32) as u64 {
                    stack.extend(r.u32(at + k * 4).map(u64::from));
                }
            }
        }
        stack.extend(r.u32(ifd + 2 + n as u64 * 12).map(u64::from));
    }
    if data_end > len {
        return Err(Error(format!(
            "damaged file: it ends early ({} of {} MB), likely a copy that didn't finish (check it on the camera)",
            len / 1_000_000,
            data_end.div_ceil(1_000_000)
        )));
    }
    Ok(())
}
