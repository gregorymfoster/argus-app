//! Carrying Layers to other Photos (Paste, Sync, match_layer, the Apply popover's check).
//! Most Masks are prompts that mean the same on any Photo ("sky", "person 2"), but a click
//! selection means "what is at this spot", which on another frame can be something else.
//! [`anchor`] records what each click selection took on its own Photo, so on the next one
//! it finds the same thing or says it found nothing ([`crate::masks::select::Like`]).

use crate::library::{Library, Photo};
use crate::masks::{select::Like, Canvas, Mask, PersonPart, Shape};
use crate::recipe::Recipe;
use crate::Result;
use std::sync::Arc;

/// A Mask covering less than this share of the frame found nothing (match_layer's rule too).
pub const MISS_COVER: f64 = 0.003;

/// `photo` rendered small without Layers or crop, as Masks resolve, ready to resolve them.
pub struct Small {
    width: usize,
    height: usize,
    guide: Vec<f32>,
    rgb: Vec<f32>,
    analysis: Option<Arc<crate::masks::Analysis>>,
}

impl Small {
    pub fn of(lib: &Library, photo: &Photo, recipe: &Recipe) -> Result<Small> {
        Small::at(lib, photo, recipe, 256)
    }

    /// [`Small::of`] with `edge` pixels on the long side.
    pub fn at(lib: &Library, photo: &Photo, recipe: &Recipe, edge: usize) -> Result<Small> {
        let base = Recipe {
            local: Vec::new(),
            crop: Default::default(),
            ..recipe.clone()
        };
        let img = crate::render::render_in(lib, photo, &base, Some(edge))?;
        let rgb: Vec<f32> = img.data.iter().map(|&v| f32::from(v) / 255.0).collect();
        let guide = rgb
            .chunks(3)
            .map(|c| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2])
            .collect();
        let analysis = if recipe
            .local
            .iter()
            .any(|l| !l.hidden && l.mask.needs_analysis())
        {
            Some(crate::render::analysis_with(
                lib,
                photo,
                recipe.needs_depth(),
            )?)
        } else {
            None
        };
        Ok(Small {
            width: img.width,
            height: img.height,
            guide,
            rgb,
            analysis,
        })
    }

    pub fn plane(&self, mask: &Mask) -> Result<Vec<f32>> {
        Canvas {
            width: self.width,
            height: self.height,
            guide: &self.guide,
            rgb: Some(&self.rgb),
            analysis: self.analysis.as_deref(),
        }
        .plane(mask)
    }

    /// The identity of the face most inside `plane` (a person's selection), if readable.
    fn who(&self, plane: &[f32]) -> Option<Vec<f32>> {
        let a = self.analysis.as_ref()?;
        let at = |f: &crate::masks::Face| {
            let x = (((f.x + f.w / 2.0) * self.width as f32) as usize).min(self.width - 1);
            let y = (((f.y + f.h / 2.0) * self.height as f32) as usize).min(self.height - 1);
            plane[y * self.width + x]
        };
        let (i, f) = a
            .faces
            .iter()
            .enumerate()
            .filter(|(_, f)| at(f) > 0.5)
            .max_by(|(_, p), (_, q)| (p.w * p.h).total_cmp(&(q.w * q.h)))?;
        a.who
            .get(i)
            .cloned()
            .flatten()
            .or_else(|| crate::masks::face_vector(&self.rgb, self.width, self.height, f))
    }

    /// Whether `mask` finds nothing here (or can't be resolved, as with no such face).
    pub fn misses(&self, mask: &Mask) -> bool {
        self.plane(mask).map_or(true, |w| {
            w.iter().map(|&k| f64::from(k)).sum::<f64>() / (w.len().max(1) as f64) < MISS_COVER
        })
    }
}

/// `recipe` (of `photo`) with every click selection that doesn't know what it took yet
/// told so, ready to carry. Recipes without one come back unchanged and unrendered.
pub fn anchor(lib: &Library, photo: &Photo, recipe: &Recipe) -> Result<Recipe> {
    let unanchored = |m: &Mask| matches!(m.shape, Shape::Select { like: None, .. });
    if !recipe.local.iter().any(|l| unanchored(&l.mask)) {
        return Ok(recipe.clone());
    }
    // Big enough to read a face from.
    let small = Small::at(lib, photo, recipe, 1024)?;
    let mut out = recipe.clone();
    for l in out.local.iter_mut().filter(|l| unanchored(&l.mask)) {
        // Its own clicks, without invert or components: what was clicked on.
        let own = Mask::new(l.mask.shape.clone());
        let plane = small.plane(&own)?;
        let took = Like::of(&plane, &small.rgb, small.width).map(|mut t| {
            // Mostly people: it was a person.
            t.person = small.analysis.is_some()
                && small.plane(&everyone()).is_ok_and(|pp| {
                    let (a, b) = plane
                        .iter()
                        .zip(&pp)
                        .fold((0f32, 0f32), |(a, b), (v, q)| (a + v * q, b + v));
                    a > 0.5 * b
                });
            if t.person {
                t.who = small.who(&plane);
            }
            t
        });
        if let Shape::Select { like, .. } = &mut l.mask.shape {
            *like = took;
        }
    }
    Ok(out)
}

fn everyone() -> Mask {
    Mask::new(Shape::Person {
        person: None,
        parts: vec![PersonPart::Whole],
    })
}
