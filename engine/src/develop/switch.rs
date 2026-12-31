//! The two renderings: today's ([`Develop`]) and the one before it ([`Finish`]), and which of
//! them a Recipe's values were made for ([`Process`]). A slider value means nothing without
//! its rendering, so the two travel together: a Version saved before the switch keeps
//! looking exactly as it did, and [`crate::convert`] moves the Photo on. Once Greg no longer
//! wants a way back, this file, `convert`, `Finish` and `Look` go, and callers use
//! [`Develop`] itself: its `row` is what they call here.

use super::{capture, Develop, Row, Scene};
use crate::pipeline::{camera_to_srgb_matrix, to8, Finish, Look, Primaries};
use crate::recipe::Adjust;
use rayon::prelude::*;
use std::borrow::Cow;

/// Which rendering a Recipe's values were made for (`global.process`, as Lightroom's process
/// version).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Process {
    /// `"process": 1`: [`Finish`].
    Old,
    /// [`Develop`].
    New,
}

impl Process {
    /// A Recipe without a mark, as every new edit is, was made for today's.
    pub fn of(adjust: &Adjust) -> Self {
        match adjust.process {
            Some(1) => Process::Old,
            _ => Process::New,
        }
    }

    pub fn is_new(self) -> bool {
        self == Process::New
    }

    /// [`capture::quiet`], a part of the new rendering.
    pub fn quiet(self, rgb: &mut [f32], w: usize, h: usize, full: bool) {
        if self.is_new() {
            capture::quiet(rgb, w, h, full);
        }
    }

    /// [`capture::crisp`], a part of the new rendering; the old one takes the image as it is.
    pub fn crisp(self, rgb: &[f32], w: usize, h: usize) -> Cow<'_, [f32]> {
        match self {
            Process::New => capture::crisp(rgb, w, h).into(),
            Process::Old => rgb.into(),
        }
    }
}

/// One Recipe on one image, by the rendering its values were made for.
pub enum Engine {
    Old(Finish),
    New(Develop),
}

impl Engine {
    pub fn new(scene: &Scene, look: &Look, adjust: &Adjust, primaries: Primaries) -> Self {
        if Process::of(adjust).is_new() {
            return Engine::New(Develop::new(scene, adjust, primaries));
        }
        let to_srgb = match &scene.camera {
            Some(c) => primaries.from_camera(camera_to_srgb_matrix(c.xyz_to_cam)),
            None => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        };
        Engine::Old(Finish::new(to_srgb, look, adjust))
    }

    /// Row `y` of an image `w` x `h`.
    pub fn row(&self, y: usize, w: usize, h: usize) -> EngineRow<'_> {
        match self {
            Engine::Old(f) => EngineRow::Old(f),
            Engine::New(d) => EngineRow::New(d.row(y, w, h)),
        }
    }

    /// A whole image, display-encoded and not yet clamped.
    pub fn image(&self, rgb: &[f32], w: usize, h: usize) -> Vec<f32> {
        let mut out = vec![0f32; rgb.len()];
        out.par_chunks_mut(w * 3)
            .zip(rgb.par_chunks(w * 3))
            .enumerate()
            .with_min_len(8)
            .for_each(|(y, (o, i))| self.row(y, w, h).each(i, o, |v| v));
        out
    }

    /// A whole image in 8 bits.
    pub fn image8(&self, rgb: &[f32], w: usize, h: usize) -> Vec<u8> {
        let mut out = vec![0u8; rgb.len()];
        out.par_chunks_mut(w * 3)
            .zip(rgb.par_chunks(w * 3))
            .enumerate()
            .with_min_len(8)
            .for_each(|(y, (o, i))| self.row(y, w, h).each(i, o, to8));
        out
    }
}

#[allow(clippy::large_enum_variant)] // one per thread, on the stack, and gone with the switch
pub enum EngineRow<'a> {
    Old(&'a Finish),
    New(Row<'a>),
}

impl EngineRow<'_> {
    #[inline]
    pub fn at(&self, x: usize, px: [f32; 3]) -> [f32; 3] {
        match self {
            EngineRow::Old(f) => f.px(px),
            EngineRow::New(r) => r.at(x, px),
        }
    }

    /// The whole row: `rgb` and `out` are the same length.
    pub fn each<T>(&self, rgb: &[f32], out: &mut [T], to: impl Fn(f32) -> T) {
        let pixels = rgb.as_chunks::<3>().0.iter();
        let out = out.as_chunks_mut::<3>().0.iter_mut();
        match self {
            EngineRow::Old(f) => pixels.zip(out).for_each(|(p, o)| *o = f.px(*p).map(&to)),
            EngineRow::New(r) => {
                const N: usize = 16;
                let (blocks, rest) = pixels.as_slice().as_chunks::<N>();
                let mut out = out;
                for (k, block) in blocks.iter().enumerate() {
                    let done = r.run(k * N, block);
                    done.iter().zip(&mut out).for_each(|(p, o)| *o = p.map(&to));
                }
                let from = blocks.len() * N;
                let rest = rest.iter().enumerate().zip(out);
                rest.for_each(|((i, p), o)| *o = r.at(from + i, *p).map(&to));
            }
        }
    }
}
