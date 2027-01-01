//! Resolved Mask planes kept between renders, so moving a Layer's slider doesn't find its
//! Mask again. An AI Mask costs about 60 ms at 1,536 px and a select Mask on a person about
//! 190 ms (2026-12-31, cloud box); a hit costs a lookup.
//!
//! A plane depends only on the Mask, the base render it is drawn on (its luma guide and, for
//! colour Masks, its colours) and the Photo's analysis, so the key hashes exactly those. A
//! global slider changes the base render and so misses, as it must. Planes are computed
//! outside the lock; the lock is only held to look up or insert (docs/agents/concurrency.md).

use super::{Canvas, Mask};
use crate::Result;
use std::sync::{Arc, Mutex, OnceLock};

/// Bytes of planes kept: about 40 Layers at 1,536 px, or 6 at full size on a 61 MP frame.
const BUDGET: usize = 256 << 20;

/// What a Canvas's planes depend on, hashed once per render.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stamp {
    size: (usize, usize),
    guide: [u8; 32],
    rgb: Option<[u8; 32]>,
    analysis: Option<[u8; 32]>,
    /// Whether the analysis carried its depth map: a depth Mask made without it is a guess.
    depth: bool,
}

fn hash_f32(v: &[f32]) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    for c in v.chunks(4096) {
        let bytes: Vec<u8> = c.iter().flat_map(|x| x.to_le_bytes()).collect();
        h.update(&bytes);
    }
    *h.finalize().as_bytes()
}

/// What a Photo's analysis is, hashed: the same Photo gives the same key whatever its
/// sliders, so per-Photo work (SAM's embeddings) is kept across edits.
pub fn analysis_key(a: &super::Analysis) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    for s in a.seg.iter().chain([&a.sky]) {
        h.update(&hash_f32(s));
    }
    h.update(format!("{:?}", a.faces).as_bytes());
    *h.finalize().as_bytes()
}

/// [`hash_f32`] for callers outside this file.
pub fn key_of(v: &[f32]) -> [u8; 32] {
    hash_f32(v)
}

impl Stamp {
    pub fn of(c: &Canvas) -> Stamp {
        Stamp {
            size: (c.width, c.height),
            guide: hash_f32(c.guide),
            rgb: c.rgb.map(hash_f32),
            analysis: c.analysis.map(analysis_key),
            depth: c.analysis.is_some_and(|a| a.depth.is_some()),
        }
    }
}

type Entry = (Stamp, String, Arc<Vec<f32>>);

fn store() -> &'static Mutex<Vec<Entry>> {
    static S: OnceLock<Mutex<Vec<Entry>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Vec::new()))
}

fn key(m: &Mask) -> String {
    serde_json::to_string(m).unwrap_or_default()
}

/// The Mask's plane on this Canvas, from the cache when this exact plane was made before.
pub fn plane(c: &Canvas, stamp: &Stamp, m: &Mask) -> Result<Arc<Vec<f32>>> {
    let k = key(m);
    {
        let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = s.iter().position(|(st, mk, _)| st == stamp && *mk == k) {
            // Most recent last, so the oldest goes first.
            let e = s.remove(i);
            let p = e.2.clone();
            s.push(e);
            return Ok(p);
        }
    }
    let p = Arc::new(c.plane(m)?);
    let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
    s.push((*stamp, k, p.clone()));
    let mut bytes: usize = s.iter().map(|e| e.2.len() * 4).sum();
    while bytes > BUDGET && s.len() > 1 {
        bytes -= s.remove(0).2.len() * 4;
    }
    Ok(p)
}

/// How many planes are kept, for tests.
pub fn len() -> usize {
    store().lock().unwrap_or_else(|e| e.into_inner()).len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::masks::{Point, Shape};

    #[test]
    fn a_plane_is_reused_until_the_base_render_changes() {
        let (w, h) = (64, 48);
        let rgb: Vec<f32> = (0..w * h * 3).map(|i| (i % 97) as f32 / 97.0).collect();
        let guide: Vec<f32> = rgb.chunks(3).map(|p| p[1]).collect();
        fn canvas<'a>(g: &'a [f32], rgb: &'a [f32], w: usize, h: usize) -> Canvas<'a> {
            Canvas {
                width: w,
                height: h,
                guide: g,
                rgb: Some(rgb),
                analysis: None,
            }
        }
        let m = Mask::new(Shape::Color {
            points: vec![Point { x: 0.3, y: 0.4 }],
            range: 0.5,
        });
        let c = canvas(&guide, &rgb, w, h);
        let s = Stamp::of(&c);
        let a = plane(&c, &s, &m).unwrap();
        let b = plane(&c, &s, &m).unwrap();
        assert!(
            Arc::ptr_eq(&a, &b),
            "the same Mask on the same render is a hit"
        );
        assert_eq!(*a, c.plane(&m).unwrap(), "and equals a fresh one");

        let brighter: Vec<f32> = guide.iter().map(|v| v * 0.9).collect();
        let c2 = canvas(&brighter, &rgb, w, h);
        let s2 = Stamp::of(&c2);
        assert_ne!(s, s2);
        assert!(
            !Arc::ptr_eq(&a, &plane(&c2, &s2, &m).unwrap()),
            "a changed render misses"
        );
        let other = Mask::new(Shape::Color {
            points: vec![Point { x: 0.6, y: 0.4 }],
            range: 0.5,
        });
        assert!(
            !Arc::ptr_eq(&a, &plane(&c, &s, &other).unwrap()),
            "another Mask misses"
        );
    }
}
