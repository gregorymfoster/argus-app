//! Masks: where a local adjustment applies (GLOSSARY "Mask").
//!
//! A Mask in a Recipe is a description of how it is made, never a bitmap (spec, Recipe):
//!
//! | kind         | fields                                   | made from                         |
//! |--------------|------------------------------------------|-----------------------------------|
//! | `subject`    |                                          | every person (segmenter)          |
//! | `background` |                                          | everything but the people         |
//! | `faces`      | `face`? (index, left to right)           | face skin (segmenter + detector)  |
//! | `skin`       |                                          | face and body skin                |
//! | `person`     | `person`? (face index), `parts`          | chosen parts of one person or all |
//! | `hair`       |                                          | hair                              |
//! | `sky`        |                                          | sky (scene segmenter)             |
//! | `brush`      | `dots: [{x, y, r}]`, `erase`?            | hand-painted dots                 |
//! | `linear`     | `from: {x, y}`, `to: {x, y}`             | full at `from`, none at `to`      |
//! | `radial`     | `x, y, rx, ry`, `feather`? (0..1)        | an ellipse, soft edge             |
//! | `gradient`   | `side: left/right/bottom`, `extent`      | the prototype's edge gradient     |
//! | `luminance`  | `lo`, `hi` (0..1), `smooth`? (0..1)      | tones of the render in that range |
//! | `color`      | `points: [{x, y}]`, `range`? (0..1)      | colours like those at the points  |
//! | `depth`      | `lo`, `hi` (0..1), `smooth`? (0..1)      | distances in that range (1 nearest) |
//!
//! A `depth` Mask is Lightroom's Depth Range: 0 is the farthest thing in the Photo and 1 the
//! nearest (the depth map Lens Blur uses, snapped to the image's edges). Editors use it for
//! aerial perspective (far layers lighter, softer and cooler), to burn a foreground, or to
//! tone a deep room behind people without tracing anyone's outline.
//!
//! `luminance` and `color` are Lightroom's range Masks: they read the Photo as it renders
//! under the global sliders, so they follow the picture, and are mostly used to intersect
//! another Mask (sky, but only its bright part). A `color` Mask samples the render around
//! each point, so the Agent and the eyedropper pick colours the same way.
//!
//! Any Mask can carry `components`: more Masks combined into it in order, each with `op`
//! `add` (either), `subtract` (this one, minus that) or `intersect` (both), Lightroom's
//! Add, Subtract and Intersect. A component is a Mask too, so it takes `invert`.
//!
//! A `person` Mask is Lightroom's Select People: `parts` is any of `face_skin`, `body_skin`,
//! `eyes`, `teeth`, `hair` and `whole` (the whole person), combined, and `person` keeps it to
//! the one whose face has that index (as for `faces`).
//!
//! Every kind also takes `invert: true`. Coordinates are 0..1 of the upright image's width
//! (x) and height (y); `rx` is a fraction of the width, `ry` of the height, and a brush
//! dot's `r` a fraction of the long edge. AI kinds come from an [`Analysis`] of the Photo
//! (its `segment`, `sky` and `faces` Facts, ADR 0013) and are refined against the render, so
//! their edges follow the image.

pub mod cache;
pub mod models;
pub mod owl;
pub mod refine;
pub mod sam;
pub mod select;
pub mod sky;

pub use models::Face;

use crate::{Error, Result, RgbImage};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Dot {
    pub x: f64,
    pub y: f64,
    pub r: f64,
}

/// A part of a person a `person` Mask can select.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PersonPart {
    FaceSkin,
    BodySkin,
    Eyes,
    Teeth,
    Hair,
    Whole,
}

fn face_skin_only() -> Vec<PersonPart> {
    vec![PersonPart::FaceSkin]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Left,
    Right,
    Bottom,
}

fn half() -> f64 {
    0.5
}

fn no_dots(v: &[Dot]) -> bool {
    v.is_empty()
}

/// How a Mask is made. See the module docs for each kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Shape {
    Subject,
    Background,
    Faces {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<usize>,
    },
    Skin,
    Hair,
    Sky,
    Person {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        person: Option<usize>,
        #[serde(default = "face_skin_only")]
        parts: Vec<PersonPart>,
    },
    Brush {
        dots: Vec<Dot>,
        #[serde(default, skip_serializing_if = "no_dots")]
        erase: Vec<Dot>,
    },
    Linear {
        from: Point,
        to: Point,
    },
    Radial {
        x: f64,
        y: f64,
        rx: f64,
        ry: f64,
        #[serde(default = "half")]
        feather: f64,
    },
    Gradient {
        side: Side,
        extent: f64,
    },
    Luminance {
        lo: f64,
        hi: f64,
        #[serde(default = "quarter")]
        smooth: f64,
    },
    Color {
        points: Vec<Point>,
        #[serde(default = "half")]
        range: f64,
    },
    /// Lightroom's Depth Range: 0 farthest, 1 nearest.
    Depth {
        lo: f64,
        hi: f64,
        #[serde(default = "quarter")]
        smooth: f64,
    },
    /// Click and box selection ([`select`]).
    Select {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        points: Vec<select::Pick>,
        #[serde(default, rename = "box", skip_serializing_if = "Option::is_none")]
        area: Option<select::Area>,
        /// What it selected where it was made, once carried to other Photos.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        like: Option<select::Like>,
    },
    /// Select by words, e.g. "the sky" or "the bride" ([`select::from_words`]).
    Words {
        text: String,
    },
}

fn quarter() -> f64 {
    0.25
}

/// How a component joins the Mask it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Op {
    Add,
    Subtract,
    Intersect,
}

/// A Mask combined into another (Lightroom's Add, Subtract and Intersect).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Component {
    pub op: Op,
    #[serde(flatten)]
    pub mask: Mask,
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mask {
    #[serde(flatten)]
    pub shape: Shape,
    #[serde(default, skip_serializing_if = "is_false")]
    pub invert: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<Component>,
    /// Photoshop's Select and Mask, on the finished Mask (components included).
    #[serde(default, skip_serializing_if = "Edge::is_none")]
    pub edge: Edge,
}

/// Refine edge, each 0 when absent. Distances scale with the frame, so an edge refined on
/// one Photo looks the same on another of a different size.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Edge {
    /// 0..100: rounds off jagged or noisy edges.
    pub smooth: f32,
    /// -100..100: moves the edge out (positive) or in, up to 1% of the long edge.
    pub shift: f32,
    /// 0..100: softens the edge, up to 2% of the long edge.
    pub feather: f32,
}

impl Edge {
    pub fn is_none(&self) -> bool {
        self.smooth == 0.0 && self.shift == 0.0 && self.feather == 0.0
    }

    /// Smooth, then shift, then feather `p` (w x h, 0..1) in place.
    pub fn apply(&self, p: &mut Vec<f32>, w: usize, h: usize) {
        if self.is_none() {
            return;
        }
        let long = w.max(h) as f32;
        let px = |frac: f32| (frac * long).round().max(1.0) as usize;
        let smooth = self.smooth.clamp(0.0, 100.0) / 100.0;
        if smooth > 0.0 {
            // Blur away the jaggies, then pull the edge back to a clean ramp at the same place.
            // Two box passes (a tent) average away teeth up to about r across.
            let r = px(0.006 * smooth);
            let b = refine::box_blur(&refine::box_blur(p, w, h, r), w, h, r);
            let k = 0.5 - 0.3 * smooth;
            *p = b
                .par_iter()
                .map(|&v| ((v - 0.5 + k) / (2.0 * k)).clamp(0.0, 1.0))
                .map(|t| t * t * (3.0 - 2.0 * t))
                .collect();
        }
        let shift = self.shift.clamp(-100.0, 100.0) / 100.0;
        if shift != 0.0 {
            // The lightest (out) or darkest (in) weight within r: soft weights such as hair
            // keep their strength and only move, where a threshold would drop them.
            *p = refine::spread(p, w, h, px(0.01 * shift.abs()), shift > 0.0);
        }
        let feather = self.feather.clamp(0.0, 100.0) / 100.0;
        if feather > 0.0 {
            // Two box passes are close to a Gaussian.
            let r = px(0.01 * feather);
            *p = refine::box_blur(&refine::box_blur(p, w, h, r), w, h, r);
        }
    }
}

/// A simple radial can blend straight into the output. Clip conservatively:
/// the soft edge reaches 1.0001 radii and pixel centres are at x + 0.5.
pub(crate) struct Radial {
    x: f32,
    y: f32,
    rx: f32,
    ry: f32,
    feather: f32,
}

impl Radial {
    pub(crate) fn simple(mask: &Mask) -> Option<Self> {
        if mask.invert || !mask.components.is_empty() || !mask.edge.is_none() {
            return None;
        }
        let Shape::Radial {
            x,
            y,
            rx,
            ry,
            feather,
        } = mask.shape
        else {
            return None;
        };
        Some(Self {
            x: x as f32,
            y: y as f32,
            rx: rx.abs().max(1e-4) as f32,
            ry: ry.abs().max(1e-4) as f32,
            feather: feather.clamp(0.0, 1.0) as f32,
        })
    }

    pub(crate) fn bounds(
        &self,
        w: usize,
        h: usize,
    ) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        fn span(c: f32, r: f32, n: usize) -> std::ops::Range<usize> {
            let r = r * 1.0001;
            let start = (((c - r) * n as f32).floor() as usize)
                .saturating_sub(1)
                .min(n);
            let end = (((c + r) * n as f32).ceil() as usize)
                .saturating_add(1)
                .min(n);
            start..end.max(start)
        }
        (span(self.x, self.rx, w), span(self.y, self.ry, h))
    }

    pub(crate) fn weight(&self, x: usize, y: usize, w: usize, h: usize) -> f32 {
        let u = ((x as f32 + 0.5) / w as f32 - self.x) / self.rx;
        let v = ((y as f32 + 0.5) / h as f32 - self.y) / self.ry;
        1.0 - smoothstep(1.0 - self.feather, 1.0 + 1e-4, u.hypot(v))
    }
}

impl Mask {
    pub fn new(shape: Shape) -> Self {
        Mask {
            shape,
            invert: false,
            components: Vec::new(),
            edge: Edge::default(),
        }
    }

    /// True when the Mask, or any of its components, needs an [`Analysis`] of the Photo
    /// (a model or the sky finder).
    pub fn needs_analysis(&self) -> bool {
        matches!(
            self.shape,
            Shape::Subject
                | Shape::Background
                | Shape::Faces { .. }
                | Shape::Skin
                | Shape::Hair
                | Shape::Sky
                | Shape::Person { .. }
                | Shape::Words { .. }
                | Shape::Select { .. }
                | Shape::Depth { .. }
        ) || self.components.iter().any(|c| c.mask.needs_analysis())
    }

    /// True when the Mask, or any of its components, selects by distance, so its Photo's
    /// Analysis needs the depth map.
    pub fn needs_depth(&self) -> bool {
        self.all()
            .iter()
            .any(|m| matches!(m.shape, Shape::Depth { .. }))
    }

    /// Whether resolving it reads the base render's colours (Canvas::rgb). An exhaustive
    /// match, so a new kind has to say: a select Mask once rendered empty because only
    /// colour Masks asked for them.
    pub fn needs_colours(&self) -> bool {
        self.all().iter().any(|m| match m.shape {
            Shape::Color { .. } | Shape::Select { .. } | Shape::Words { .. } => true,
            Shape::Subject
            | Shape::Background
            | Shape::Faces { .. }
            | Shape::Skin
            | Shape::Hair
            | Shape::Sky
            | Shape::Person { .. }
            | Shape::Brush { .. }
            | Shape::Linear { .. }
            | Shape::Radial { .. }
            | Shape::Gradient { .. }
            | Shape::Luminance { .. }
            | Shape::Depth { .. } => false,
        })
    }

    /// Every Mask this one is made of: itself, then its components in order.
    pub fn all(&self) -> Vec<&Mask> {
        let mut out = vec![self];
        for c in &self.components {
            out.extend(c.mask.all());
        }
        out
    }

    pub fn kind(&self) -> &'static str {
        match self.shape {
            Shape::Subject => "subject",
            Shape::Background => "background",
            Shape::Faces { .. } => "faces",
            Shape::Skin => "skin",
            Shape::Hair => "hair",
            Shape::Sky => "sky",
            Shape::Person { .. } => "person",
            Shape::Brush { .. } => "brush",
            Shape::Linear { .. } => "linear",
            Shape::Radial { .. } => "radial",
            Shape::Gradient { .. } => "gradient",
            Shape::Luminance { .. } => "luminance",
            Shape::Depth { .. } => "depth",
            Shape::Color { .. } => "color",
            Shape::Select { .. } => "select",
            Shape::Words { .. } => "words",
        }
    }
}

/// What the models found in one Photo, at their own small resolutions. Everything a Mask
/// or a retouch needs, and cheap to cache.
#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    /// Segmenter probabilities per [`models::CLASSES`], each [`models::SEG_SIZE`]².
    pub seg: [Vec<f32>; 6],
    /// Sky probability, `sky_w` x `sky_h`.
    pub sky: Vec<f32>,
    pub sky_w: usize,
    pub sky_h: usize,
    pub faces: Vec<Face>,
    /// Who each of `faces` is (SFace, same order), read from the Photo's preview, where a
    /// face is big enough; small renders can't read them themselves.
    pub who: Vec<Option<Vec<f32>>>,
    /// The depth map, when Lens Blur asked for it ([`DEPTH_FACT`]).
    pub depth: Option<crate::lens_blur::Depth>,
}

/// See [`Analysis::coverage`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Coverage {
    pub people: f32,
    pub sky: f32,
    pub faces: usize,
}

/// The Facts an [`Analysis`] is made from (ADR 0013).
pub const ANALYSIS_FACTS: &[&str] = &["segment", "sky", "faces", "identity"];
/// The Fact Lens Blur adds to an [`Analysis`].
pub const DEPTH_FACT: &str = "depth";

impl Analysis {
    /// Run the models on an upright 8-bit image (any size): for renders with no Photo
    /// behind them. A Photo's Analysis comes from its Facts ([`Analysis::from_facts`]).
    pub fn of(img: &RgbImage) -> Result<Analysis> {
        let small = shrink(img, crate::analyzers::SMALL_EDGE);
        let ((seg, faces), sky) = rayon::join(
            || rayon::join(|| models::segment(&small), || models::detect_faces(&small)),
            || models::sky(&small),
        );
        let faces = faces?;
        let rgb: Vec<f32> = img.data.iter().map(|&v| f32::from(v) / 255.0).collect();
        let who = faces
            .iter()
            .map(|f| face_vector(&rgb, img.width, img.height, f))
            .collect();
        let n = models::SCENE_OUT;
        Ok(Analysis {
            seg: seg?,
            sky: sky?,
            sky_w: n,
            sky_h: n,
            faces,
            who,
            depth: None,
        })
    }

    /// Assemble from a Photo's `segment`, `sky` and `faces` Facts, and `depth` if given.
    pub fn from_facts(facts: &crate::analyzers::Facts) -> Result<Analysis> {
        use crate::analyzers::{faces, segment, sky};
        let get = |id: &str| {
            facts
                .get(id)
                .ok_or_else(|| Error(format!("no {id} Fact for the Mask analysis")))
        };
        let n = models::SCENE_OUT;
        Ok(Analysis {
            seg: segment::planes(get("segment")?)?,
            sky: sky::plane(get("sky")?)?,
            sky_w: n,
            sky_h: n,
            faces: faces::read(get("faces")?),
            who: facts
                .get("identity")
                .map(crate::analyzers::identity::vectors)
                .unwrap_or_default(),
            depth: facts
                .get(DEPTH_FACT)
                .map(crate::analyzers::depth::read)
                .transpose()?,
        })
    }

    /// A probability plane by class name, at segmenter size.
    pub fn class(&self, name: &str) -> &[f32] {
        let i = models::CLASSES
            .iter()
            .position(|c| *c == name)
            .expect("class");
        &self.seg[i]
    }

    /// How much of the frame is people and sky (0..1 each), and how many faces: enough for
    /// an editor to know which AI Masks are worth using on this Photo.
    pub fn coverage(&self) -> Coverage {
        let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
        Coverage {
            people: 1.0 - mean(self.class("background")),
            sky: mean(&self.sky),
            faces: self.faces.len(),
        }
    }

    /// Median face width as a fraction of the image width, if there are faces.
    pub fn face_width(&self) -> Option<f32> {
        let mut w: Vec<f32> = self.faces.iter().map(|f| f.w).collect();
        w.sort_by(f32::total_cmp);
        w.get(w.len() / 2).copied()
    }
}

/// Shrink so the long edge is at most `edge` (area average), keeping the aspect.
pub fn shrink(img: &RgbImage, edge: usize) -> RgbImage {
    let long = img.width.max(img.height);
    if long <= edge {
        return RgbImage {
            width: img.width,
            height: img.height,
            data: img.data.clone(),
        };
    }
    let s = edge as f32 / long as f32;
    let (w, h) = (
        ((img.width as f32 * s).round() as usize).max(1),
        ((img.height as f32 * s).round() as usize).max(1),
    );
    let planes: Vec<Vec<f32>> = (0..3)
        .map(|c| {
            let p: Vec<f32> = img
                .data
                .iter()
                .skip(c)
                .step_by(3)
                .map(|&v| v as f32)
                .collect();
            let r = ((1.0 / s) / 2.0).floor() as usize;
            refine::resize(
                &refine::box_blur(&p, img.width, img.height, r),
                img.width,
                img.height,
                w,
                h,
            )
        })
        .collect();
    let mut data = vec![0u8; w * h * 3];
    for (i, px) in data.chunks_mut(3).enumerate() {
        for c in 0..3 {
            px[c] = planes[c][i].round().clamp(0.0, 255.0) as u8;
        }
    }
    RgbImage {
        width: w,
        height: h,
        data,
    }
}

/// Where Masks are drawn: the upright render's size, its luma as the edge guide, its
/// colours for a `color` Mask, and the Analysis when an AI Mask needs one.
pub struct Canvas<'a> {
    pub width: usize,
    pub height: usize,
    /// Luma of the base render (encoded 0..1), `width` x `height`.
    pub guide: &'a [f32],
    /// The base render itself (encoded 0..1, interleaved RGB), for `color` Masks.
    pub rgb: Option<&'a [f32]>,
    pub analysis: Option<&'a Analysis>,
}

impl Canvas<'_> {
    fn analysis(&self, m: &Mask) -> Result<&Analysis> {
        self.analysis
            .ok_or_else(|| Error(format!("a {} Mask needs the Photo's analysis", m.kind())))
    }

    /// How near each pixel is (0 farthest, 1 nearest) at this Canvas's size, snapped to the
    /// render's edges: the Photo's depth map, or one estimated from the render's luma when
    /// the Photo has none (a render with no Photo behind it).
    fn depth_plane(&self) -> Result<Vec<f32>> {
        let (w, h) = (self.width, self.height);
        let depth = match self.analysis.and_then(|a| a.depth.clone()) {
            Some(d) => d,
            None => {
                let data = self
                    .guide
                    .iter()
                    .flat_map(|&l| {
                        let v = (l.clamp(0.0, 1.0) * 255.0).round() as u8;
                        [v, v, v]
                    })
                    .collect();
                let img = crate::RgbImage {
                    width: w,
                    height: h,
                    data,
                };
                crate::analyzers::depth::estimate(&shrink(&img, crate::analyzers::SMALL_EDGE))?
            }
        };
        Ok(crate::lens_blur::depth_at_size(&depth, self.guide, w, h))
    }

    /// The Mask's weight (0..1) at every pixel, its components combined in.
    pub fn plane(&self, m: &Mask) -> Result<Vec<f32>> {
        let mut p = self.shape_plane(m)?;
        for c in &m.components {
            let q = self.plane(&c.mask)?;
            p.par_iter_mut().zip(&q).for_each(|(a, &b)| {
                *a = match c.op {
                    Op::Add => a.max(b),
                    Op::Subtract => *a * (1.0 - b),
                    Op::Intersect => *a * b,
                }
            });
        }
        m.edge.apply(&mut p, self.width, self.height);
        Ok(p)
    }

    /// Person `i` whole, cut from the others by SAM: their face and chest kept, every other
    /// face left out, inside a box from their face down to the frame's bottom. Each nearby
    /// person is cut the same way and a pixel that is more theirs than `i`'s is mostly
    /// given up, so two people's Masks don't overlap. Then kept to what the segmenter calls
    /// a person, so SAM's box can't take the wall behind them.
    fn one_person(&self, a: &Analysis, i: usize, rgb: &[f32]) -> Result<Vec<f32>> {
        check_face(a, i)?;
        let (w, h) = (self.width, self.height);
        let emb = sam::embeddings(cache::analysis_key(a), rgb, w, h)?;
        let area = |f: &Face| select::Area {
            x0: f64::from((f.x - 1.3 * f.w).max(0.0)),
            y0: f64::from((f.y - 0.6 * f.h).max(0.0)),
            x1: f64::from((f.x + 2.3 * f.w).min(1.0)),
            y1: 1.0,
        };
        let cut = |j: usize| {
            let f = &a.faces[j];
            let pick = |x: f32, y: f32, keep| select::Pick {
                x: f64::from(x.clamp(0.0, 1.0)),
                y: f64::from(y.clamp(0.0, 1.0)),
                keep,
            };
            let mut picks = vec![pick(f.x + f.w / 2.0, f.y + f.h / 2.0, true)];
            if f.y + 1.8 * f.h < 1.0 {
                picks.push(pick(f.x + f.w / 2.0, f.y + 1.8 * f.h, true));
            }
            for (_, g) in a.faces.iter().enumerate().filter(|&(k, _)| k != j) {
                picks.push(pick(g.x + g.w / 2.0, g.y + g.h / 2.0, false));
            }
            sam::select(&emb, self.guide, w, h, &picks, Some(area(f)))
        };
        let mut mine = cut(i)?;
        // Only people whose box meets this one's can claim any of it.
        let me = area(&a.faces[i]);
        for j in (0..a.faces.len()).filter(|&j| j != i) {
            let o = area(&a.faces[j]);
            if o.x1 <= me.x0 || o.x0 >= me.x1 {
                continue;
            }
            let theirs = cut(j)?;
            mine.par_iter_mut().zip(&theirs).for_each(|(m, t)| {
                *m *= 1.0 - (t - *m).max(0.0);
            });
        }
        let n = models::SEG_SIZE;
        let people = refine::refine(
            &a.class("background")
                .iter()
                .map(|v| 1.0 - v)
                .collect::<Vec<_>>(),
            n,
            n,
            self.guide,
            w,
            h,
            1.5 / n as f32,
        );
        Ok(mine.iter().zip(&people).map(|(c, p)| c * p).collect())
    }

    /// What clicks and a box select here: SAM when installed, else the stand-in grow.
    fn select_plane(
        &self,
        points: &[select::Pick],
        area: Option<select::Area>,
    ) -> Result<Vec<f32>> {
        let (w, h) = (self.width, self.height);
        let rgb = self
            .rgb
            .ok_or_else(|| Error("a select Mask needs the render's colours".into()))?;
        if sam::available() {
            let key = match self.analysis {
                Some(a) => cache::analysis_key(a),
                None => cache::key_of(rgb),
            };
            let emb = sam::embeddings(key, rgb, w, h)?;
            return sam::select(&emb, self.guide, w, h, points, area);
        }
        // On a person, grow over the person segmenter's map as well as the colours, so
        // a click on a face takes the whole person (hair, beard, clothes), not one tone.
        let people = match self.analysis {
            Some(_) => Some(self.shape_plane(&Mask::new(Shape::Person {
                person: None,
                parts: vec![PersonPart::Whole],
            }))?),
            None => None,
        };
        let on_person = |x: f64, y: f64| {
            people.as_ref().is_some_and(|p| {
                let (px, py) = (
                    (x.clamp(0.0, 1.0) * (w - 1) as f64) as usize,
                    (y.clamp(0.0, 1.0) * (h - 1) as f64) as usize,
                );
                p[py * w + px] > 0.5
            })
        };
        let seeds: Vec<(f64, f64)> = match area {
            Some(a) if points.iter().all(|p| !p.keep) => {
                vec![((a.x0 + a.x1) / 2.0, (a.y0 + a.y1) / 2.0)]
            }
            _ => points
                .iter()
                .filter(|p| p.keep)
                .map(|p| (p.x, p.y))
                .collect(),
        };
        // Which people: the one whose face is nearest each click on a person, so a
        // click takes that person and not everyone touching them.
        let faces = self.analysis.map(|a| a.faces.as_slice()).unwrap_or(&[]);
        let mut picked: Vec<usize> = seeds
            .iter()
            .filter(|&&(x, y)| on_person(x, y))
            .filter_map(|&(x, y)| {
                let d = |f: &models::Face| {
                    ((f.x + f.w / 2.0) as f64 - x).hypot(((f.y + f.h / 2.0) as f64 - y) * 0.5)
                };
                (0..faces.len()).min_by(|&i, &j| d(&faces[i]).total_cmp(&d(&faces[j])))
            })
            .collect();
        picked.sort_unstable();
        picked.dedup();
        let chosen = match &people {
            Some(all) if seeds.iter().any(|&(x, y)| on_person(x, y)) => {
                Some(if picked.is_empty() {
                    all.clone()
                } else {
                    let mut out = vec![0f32; w * h];
                    for i in picked {
                        let one = self.shape_plane(&Mask::new(Shape::Person {
                            person: Some(i),
                            parts: vec![PersonPart::Whole],
                        }))?;
                        out.iter_mut().zip(one).for_each(|(o, v)| *o = o.max(v));
                    }
                    out
                })
            }
            _ => None,
        };
        match chosen.as_ref() {
            Some(pp) => {
                let mixed: Vec<f32> = rgb
                    .par_iter()
                    .enumerate()
                    .map(|(i, &c)| 0.05 * c + 0.95 * pp[i / 3])
                    .collect();
                select::grow(&mixed, self.guide, w, h, points, area)
            }
            None => select::grow(rgb, self.guide, w, h, points, area),
        }
    }

    /// A carried selection: what `here` (its clicks resolved on this Photo) took, if that
    /// looks like what it took where it was made and is the same kind (a person for a
    /// person); else, for a person, the person here who looks most like them, and for a
    /// thing, the best of single clicks over a grid off the people, tried on a small copy
    /// of the frame; else nothing, so the Layer says it missed rather than landing on
    /// whatever sits at the old spot.
    fn find_like(&self, like: &select::Like, here: Vec<f32>) -> Result<Vec<f32>> {
        const NEAR: f32 = 1.0;
        let rgb = self
            .rgb
            .ok_or_else(|| Error("a select Mask needs the render's colours".into()))?;
        let (sw, sh, guide, small) = shrink_planes(self.width, self.height, self.guide, rgb, 256);
        let c = Canvas {
            width: sw,
            height: sh,
            guide: &guide,
            rgb: Some(&small),
            analysis: self.analysis,
        };
        let whole = |i: Option<usize>| {
            Mask::new(Shape::Person {
                person: i,
                parts: vec![PersonPart::Whole],
            })
        };
        let people = match self.analysis {
            Some(_) => Some(c.shape_plane(&whole(None))?),
            None => None,
        };
        // How much of a small-frame selection is people.
        let on_people = |p: &[f32]| {
            people.as_ref().map_or(0.0, |pp| {
                let (a, b) = p
                    .iter()
                    .zip(pp)
                    .fold((0f32, 0f32), |(a, b), (v, q)| (a + v * q, b + v));
                a / b.max(1e-6)
            })
        };
        let nothing = || Ok(vec![0f32; self.width * self.height]);
        // A person known by face is found by face; anything else may stay where it is.
        if let (Some(l), None) = (select::Like::of(&here, rgb, self.width), &like.who) {
            let (_, _, small_here, _) = shrink_planes(self.width, self.height, &here, rgb, 256);
            if like.distance(&l) < NEAR && (on_people(&small_here) > 0.5) == like.person {
                return Ok(here);
            }
        }
        // The best of `tries` (small-frame selections), if near enough.
        let best_of = |tries: Vec<Result<Vec<f32>>>| -> Result<Option<usize>> {
            let mut best: Option<(f32, usize)> = None;
            for (k, p) in tries.into_iter().enumerate() {
                let p = p?;
                if !like.person && on_people(&p) > 0.5 {
                    continue;
                }
                if let Some(l) = select::Like::of(&p, &small, sw) {
                    let d = like.distance(&l);
                    if best.is_none_or(|(b, _)| d < b) {
                        best = Some((d, k));
                    }
                }
            }
            Ok(best.filter(|&(d, _)| d < NEAR).map(|(_, k)| k))
        };
        if like.person {
            let faces = self.analysis.map_or(&[][..], |a| a.faces.as_slice());
            // By face first: the person here whose face is theirs.
            if let Some(who) = &like.who {
                let best = faces
                    .iter()
                    .enumerate()
                    .filter_map(|(i, f)| {
                        let v = self.face_who(i, f, rgb)?;
                        Some((v.iter().zip(who).map(|(a, b)| a * b).sum::<f32>(), i))
                    })
                    .max_by(|a, b| a.0.total_cmp(&b.0));
                return match best {
                    Some((sim, i)) if sim >= SAME_FACE => self.shape_plane(&whole(Some(i))),
                    _ => nothing(),
                };
            }
            let faces = faces.len();
            return match best_of((0..faces).map(|i| c.shape_plane(&whole(Some(i)))).collect())? {
                Some(i) => self.shape_plane(&whole(Some(i))),
                None => nothing(),
            };
        }
        let mut spots = vec![(f64::from(like.x), f64::from(like.y))];
        for j in 0..5 {
            for i in 0..7 {
                spots.push(((i as f64 + 0.5) / 7.0, (j as f64 + 0.5) / 5.0));
            }
        }
        let click = |&(x, y): &(f64, f64)| [select::Pick { x, y, keep: true }];
        match best_of(
            spots
                .iter()
                .map(|s| c.select_plane(&click(s), None))
                .collect(),
        )? {
            Some(k) => self.select_plane(&click(&spots[k]), None),
            None => nothing(),
        }
    }

    /// One Mask's own weight, without its components.
    fn shape_plane(&self, m: &Mask) -> Result<Vec<f32>> {
        let (w, h) = (self.width, self.height);
        let n = models::SEG_SIZE;
        let ai = |coarse: Vec<f32>, cw: usize, ch: usize| {
            refine::refine(&coarse, cw, ch, self.guide, w, h, 1.5 / n as f32)
        };
        let mut p = match &m.shape {
            Shape::Subject => {
                let a = self.analysis(m)?;
                ai(
                    a.class("background").iter().map(|v| 1.0 - v).collect(),
                    n,
                    n,
                )
            }
            Shape::Background => ai(self.analysis(m)?.class("background").to_vec(), n, n),
            Shape::Skin => {
                let a = self.analysis(m)?;
                let (f, b) = (a.class("face_skin"), a.class("body_skin"));
                ai(f.iter().zip(b).map(|(x, y)| x + y).collect(), n, n)
            }
            Shape::Hair => ai(self.analysis(m)?.class("hair").to_vec(), n, n),
            Shape::Faces { face } => {
                let a = self.analysis(m)?;
                let mut coarse = a.class("face_skin").to_vec();
                if let Some(i) = face {
                    check_face(a, *i)?;
                    let gate = face_gate(&a.faces, *i, n, n);
                    coarse.iter_mut().zip(&gate).for_each(|(v, g)| *v *= g);
                }
                ai(coarse, n, n)
            }
            Shape::Sky => {
                let a = self.analysis(m)?;
                ai(a.sky.clone(), a.sky_w, a.sky_h)
            }
            Shape::Person { person, parts } => {
                let a = self.analysis(m)?;
                let gate = match person {
                    Some(i) => {
                        check_face(a, *i)?;
                        Some(face_gate(&a.faces, *i, n, n))
                    }
                    None => None,
                };
                // One whole person, with Deep mode's selection installed: SAM separates them
                // from whoever stands next to them, where the face gate can only guess.
                let sharp_whole = match (person, self.rgb) {
                    (Some(i), Some(rgb))
                        if parts.contains(&PersonPart::Whole) && sam::available() =>
                    {
                        Some(self.one_person(a, *i, rgb)?)
                    }
                    _ => None,
                };
                // Segmenter parts, combined and kept to the person, then refined together.
                let mut coarse = vec![0f32; n * n];
                for part in parts {
                    if sharp_whole.is_some() && *part == PersonPart::Whole {
                        continue;
                    }
                    let class = match part {
                        PersonPart::FaceSkin => a.class("face_skin").to_vec(),
                        PersonPart::BodySkin => a.class("body_skin").to_vec(),
                        PersonPart::Hair => a.class("hair").to_vec(),
                        PersonPart::Whole => {
                            a.class("background").iter().map(|v| 1.0 - v).collect()
                        }
                        PersonPart::Eyes | PersonPart::Teeth => continue,
                    };
                    coarse
                        .iter_mut()
                        .zip(&class)
                        .for_each(|(o, v)| *o = o.max(*v));
                }
                if let Some(g) = &gate {
                    coarse.iter_mut().zip(g).for_each(|(v, g)| *v *= g);
                }
                let mut out = if coarse.iter().any(|v| *v > 0.0) {
                    ai(coarse, n, n)
                } else {
                    vec![0f32; w * h]
                };
                // Eyes and teeth come from the face detector's landmarks, already sharp.
                let only = |i: usize| person.is_none_or(|p| p == i);
                for part in parts {
                    let plane = match part {
                        PersonPart::Eyes => self.eyes_of(only),
                        PersonPart::Teeth => self.mouths_of(only),
                        _ => continue,
                    };
                    out.iter_mut().zip(&plane).for_each(|(o, v)| *o = o.max(*v));
                }
                if let Some(s) = sharp_whole {
                    out.iter_mut().zip(&s).for_each(|(o, v)| *o = o.max(*v));
                }
                out
            }
            Shape::Brush { dots, erase } => {
                let long = w.max(h) as f32;
                let paint = |dots: &[Dot], out: &mut [f32], erase: bool| {
                    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
                        let py = y as f32 + 0.5;
                        for d in dots {
                            let (cx, cy, r) = (
                                d.x as f32 * w as f32,
                                d.y as f32 * h as f32,
                                (d.r as f32 * long).max(0.5),
                            );
                            if (py - cy).abs() > r {
                                continue;
                            }
                            let x0 = ((cx - r).floor().max(0.0)) as usize;
                            let x1 = ((cx + r).ceil() as usize).min(w);
                            for (x, o) in row.iter_mut().enumerate().take(x1).skip(x0) {
                                let dist = ((x as f32 + 0.5 - cx).hypot(py - cy)) / r;
                                // Solid to 40% of the radius, then a smooth falloff (as the prototype).
                                let v = 1.0 - smoothstep(0.4, 1.0, dist);
                                *o = if erase { *o * (1.0 - v) } else { o.max(v) };
                            }
                        }
                    });
                };
                let mut out = vec![0f32; w * h];
                paint(dots, &mut out, false);
                paint(erase, &mut out, true);
                out
            }
            Shape::Linear { from, to } => linear(w, h, *from, *to),
            Shape::Gradient { side, extent } => {
                let e = extent.clamp(0.0, 1.0);
                let (from, to) = match side {
                    Side::Left => (Point { x: 0.0, y: 0.5 }, Point { x: e, y: 0.5 }),
                    Side::Right => (Point { x: 1.0, y: 0.5 }, Point { x: 1.0 - e, y: 0.5 }),
                    Side::Bottom => (Point { x: 0.5, y: 1.0 }, Point { x: 0.5, y: 1.0 - e }),
                };
                linear(w, h, from, to)
            }
            Shape::Radial {
                x,
                y,
                rx,
                ry,
                feather,
            } => {
                let f = feather.clamp(0.0, 1.0) as f32;
                let (x, y) = (*x as f32, *y as f32);
                let (rx, ry) = (rx.abs().max(1e-4) as f32, ry.abs().max(1e-4) as f32);
                let mut out = vec![0f32; w * h];
                out.par_chunks_mut(w).enumerate().for_each(|(py, row)| {
                    let v = ((py as f32 + 0.5) / h as f32 - y) / ry;
                    for (px, o) in row.iter_mut().enumerate() {
                        let u = ((px as f32 + 0.5) / w as f32 - x) / rx;
                        let d = u.hypot(v);
                        *o = 1.0 - smoothstep(1.0 - f, 1.0 + 1e-4, d);
                    }
                });
                out
            }
            Shape::Luminance { lo, hi, smooth } => {
                let (lo, hi) = (lo.min(*hi) as f32, lo.max(*hi) as f32);
                // Smoothness widens the soft edge on both sides, as Lightroom's does.
                let s = (smooth.clamp(0.0, 1.0) as f32 * 0.25).max(1e-3);
                self.guide
                    .par_iter()
                    .map(|&l| smoothstep(lo - s, lo, l) * (1.0 - smoothstep(hi, hi + s, l)))
                    .collect()
            }
            Shape::Depth { lo, hi, smooth } => {
                let (lo, hi) = (lo.min(*hi) as f32, lo.max(*hi) as f32);
                let s = (smooth.clamp(0.0, 1.0) as f32 * 0.25).max(1e-3);
                let near = self.depth_plane()?;
                // A range that reaches an end of the scale keeps everything past it.
                let lo_w = |d: f32| {
                    if lo <= 0.0 {
                        1.0
                    } else {
                        smoothstep(lo - s, lo, d)
                    }
                };
                let hi_w = |d: f32| {
                    if hi >= 1.0 {
                        1.0
                    } else {
                        1.0 - smoothstep(hi, hi + s, d)
                    }
                };
                near.par_iter().map(|&d| lo_w(d) * hi_w(d)).collect()
            }
            Shape::Color { points, range } => {
                let rgb = self
                    .rgb
                    .ok_or_else(|| Error("a color Mask needs the render's colours".into()))?;
                let samples: Vec<[f32; 3]> =
                    points.iter().map(|p| hsl(sample(rgb, w, h, *p))).collect();
                if samples.is_empty() {
                    return Err(Error("a color Mask needs at least one point".into()));
                }
                // How far a colour may be from a sample and still count, from the Refine
                // slider: 0 keeps only near twins, 1 takes in neighbouring hues.
                let r = 0.08 + 0.4 * range.clamp(0.0, 1.0) as f32;
                rgb.par_chunks(3)
                    .map(|px| {
                        let c = hsl([px[0], px[1], px[2]]);
                        samples
                            .iter()
                            .map(|s| 1.0 - smoothstep(r * 0.5, r, color_distance(c, *s)))
                            .fold(0.0, f32::max)
                    })
                    .collect()
            }
            Shape::Select { points, area, like } => {
                let here = self.select_plane(points, *area)?;
                match like {
                    Some(l) => self.find_like(l, here)?,
                    None => here,
                }
            }
            Shape::Words { text } => match owl::plan(text)? {
                Some(shape) => self.shape_plane(&Mask::new(shape))?,
                None => {
                    let rgb = self
                        .rgb
                        .ok_or_else(|| Error("a words Mask needs the render's colours".into()))?;
                    let key = match self.analysis {
                        Some(a) => cache::analysis_key(a),
                        None => cache::key_of(rgb),
                    };
                    owl::select(key, rgb, self.guide, w, h, text)?
                }
            },
        };
        if m.invert {
            p.par_iter_mut().for_each(|v| *v = 1.0 - *v);
        }
        Ok(p)
    }

    /// Eyes (irises and whites) of every face, soft ellipses from the detector's landmarks.
    pub fn eyes(&self) -> Vec<f32> {
        self.eyes_of(|_| true)
    }

    fn eyes_of(&self, only: impl Fn(usize) -> bool) -> Vec<f32> {
        self.landmark_plane(only, |f| {
            let d = dist(f.eyes[0], f.eyes[1], self.width, self.height);
            f.eyes.iter().map(|e| (*e, 0.22 * d, 0.13 * d)).collect()
        })
    }

    /// Mouths of every face (where teeth show), from the mouth corners.
    pub fn mouths(&self) -> Vec<f32> {
        self.mouths_of(|_| true)
    }

    fn mouths_of(&self, only: impl Fn(usize) -> bool) -> Vec<f32> {
        self.landmark_plane(only, |f| {
            let d = dist(f.mouth[0], f.mouth[1], self.width, self.height);
            let c = [
                (f.mouth[0][0] + f.mouth[1][0]) / 2.0,
                (f.mouth[0][1] + f.mouth[1][1]) / 2.0,
            ];
            vec![(c, 0.5 * d, 0.22 * d)]
        })
    }

    /// Soft ellipses (centre, radius x, radius y in pixels) per face, combined by max.
    fn landmark_plane(
        &self,
        only: impl Fn(usize) -> bool,
        shapes: impl Fn(&Face) -> Vec<([f32; 2], f32, f32)>,
    ) -> Vec<f32> {
        let (w, h) = (self.width, self.height);
        let mut out = vec![0f32; w * h];
        let Some(a) = self.analysis else {
            return out;
        };
        for (_, f) in a.faces.iter().enumerate().filter(|(i, _)| only(*i)) {
            for (c, rx, ry) in shapes(f) {
                let (cx, cy) = (c[0] * w as f32, c[1] * h as f32);
                let (rx, ry) = (rx.max(1.0), ry.max(1.0));
                let y0 = (cy - ry).floor().max(0.0) as usize;
                let y1 = ((cy + ry).ceil() as usize).min(h);
                let x0 = (cx - rx).floor().max(0.0) as usize;
                let x1 = ((cx + rx).ceil() as usize).min(w);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let d = ((x as f32 + 0.5 - cx) / rx).hypot((y as f32 + 0.5 - cy) / ry);
                        let v = 1.0 - smoothstep(0.6, 1.0, d);
                        let o = &mut out[y * w + x];
                        *o = o.max(v);
                    }
                }
            }
        }
        out
    }
}

/// The render's mean colour in a small square around `p` (a few pixels at any size).
fn sample(rgb: &[f32], w: usize, h: usize, p: Point) -> [f32; 3] {
    let r = (w.max(h) / 200).max(1) as isize;
    let (cx, cy) = (
        (p.x.clamp(0.0, 1.0) * (w - 1) as f64).round() as isize,
        (p.y.clamp(0.0, 1.0) * (h - 1) as f64).round() as isize,
    );
    let mut sum = [0f32; 3];
    let mut n: f32 = 0.0;
    for y in (cy - r).max(0)..=(cy + r).min(h as isize - 1) {
        for x in (cx - r).max(0)..=(cx + r).min(w as isize - 1) {
            let i = (y as usize * w + x as usize) * 3;
            for c in 0..3 {
                sum[c] += rgb[i + c];
            }
            n += 1.0;
        }
    }
    sum.map(|v| v / n.max(1.0))
}

/// Hue (0..1 around the wheel), chroma (max minus min) and lightness (0..1) of an encoded
/// RGB colour. Chroma rather than HSL saturation, which calls a black jacket with a blue
/// cast as saturated as a blue vest.
fn hsl([r, g, b]: [f32; 3]) -> [f32; 3] {
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let l = (mx + mn) / 2.0;
    let d = mx - mn;
    if d < 1e-5 {
        return [0.0, 0.0, l];
    }
    let h = if mx == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    [h, d, l]
}

/// How unlike two colours look: hue counts as much as both are colourful (greys have no
/// hue to compare), then chroma, then lightness less, so one picked blue takes in the
/// whole sky from its bright top to its deeper middle.
fn color_distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dh = (a[0] - b[0]).abs();
    let dh = dh.min(1.0 - dh) * 2.0;
    let chroma = (a[1].min(b[1]) * 2.0).min(1.0).sqrt();
    (dh * chroma * 1.6)
        .hypot((a[1] - b[1]) * 1.5)
        .hypot((a[2] - b[2]) * 0.5)
}

fn dist(a: [f32; 2], b: [f32; 2], w: usize, h: usize) -> f32 {
    ((a[0] - b[0]) * w as f32).hypot((a[1] - b[1]) * h as f32)
}

/// Where face `i` is, at w x h: a generous box around it (ears, forehead and jaw stay in),
/// minus whatever is closer to another face, so neighbouring faces don't bleed together.
fn check_face(a: &Analysis, i: usize) -> Result<()> {
    a.faces.get(i).map(|_| ()).ok_or_else(|| {
        Error(format!(
            "no face {i}: this Photo has {} (numbered from 0, left to right)",
            a.faces.len()
        ))
    })
}

fn face_gate(faces: &[Face], i: usize, w: usize, h: usize) -> Vec<f32> {
    let f = &faces[i];
    let (x0, x1) = (f.x - 0.35 * f.w, f.x + 1.35 * f.w);
    let (y0, y1) = (f.y - 0.45 * f.h, f.y + 1.3 * f.h);
    let soft = 0.15 * f.w.max(f.h);
    // Distance to a face's centre in units of its size.
    let reach = |g: &Face, u: f32, v: f32| {
        ((u - (g.x + g.w / 2.0)) / g.w).hypot((v - (g.y + g.h / 2.0)) / g.h)
    };
    let mut out = vec![0f32; w * h];
    for (k, o) in out.iter_mut().enumerate() {
        let (u, v) = (
            ((k % w) as f32 + 0.5) / w as f32,
            ((k / w) as f32 + 0.5) / h as f32,
        );
        let mine = reach(f, u, v);
        if faces
            .iter()
            .enumerate()
            .any(|(j, g)| j != i && reach(g, u, v) < mine)
        {
            continue;
        }
        let ex = (x0 - u).max(u - x1).max(0.0);
        let ey = (y0 - v).max(v - y1).max(0.0);
        *o = 1.0 - smoothstep(0.0, soft, ex.hypot(ey));
    }
    out
}

fn linear(w: usize, h: usize, from: Point, to: Point) -> Vec<f32> {
    let (fx, fy) = ((from.x * w as f64) as f32, (from.y * h as f64) as f32);
    let (dx, dy) = (
        ((to.x - from.x) * w as f64) as f32,
        ((to.y - from.y) * h as f64) as f32,
    );
    let len2 = (dx * dx + dy * dy).max(1e-6);
    let mut out = vec![0f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let t = ((x as f32 + 0.5 - fx) * dx + (y as f32 + 0.5 - fy) * dy) / len2;
            *o = 1.0 - smoothstep(0.0, 1.0, t);
        }
    });
    out
}

pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    // A zero-width edge is a hard step; dividing would give NaN at x == e0.
    if e1 == e0 {
        return if x < e0 { 0.0 } else { 1.0 };
    }
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `guide` and `rgb` (w x h) box-averaged down to `edge` on the long side, as (w, h, guide,
/// rgb); unchanged when already that small.
fn shrink_planes(
    w: usize,
    h: usize,
    guide: &[f32],
    rgb: &[f32],
    edge: usize,
) -> (usize, usize, Vec<f32>, Vec<f32>) {
    let f = (w.max(h) as f32 / edge as f32).max(1.0);
    let (sw, sh) = (
        ((w as f32 / f) as usize).max(1),
        ((h as f32 / f) as usize).max(1),
    );
    let mut g = vec![0f32; sw * sh];
    let mut c = vec![0f32; sw * sh * 3];
    let mut n = vec![0f32; sw * sh];
    for y in 0..h {
        let sy = (y * sh / h).min(sh - 1);
        for x in 0..w {
            let k = sy * sw + (x * sw / w).min(sw - 1);
            n[k] += 1.0;
            g[k] += guide[y * w + x];
            for i in 0..3 {
                c[3 * k + i] += rgb[3 * (y * w + x) + i];
            }
        }
    }
    for k in 0..sw * sh {
        let d = n[k].max(1.0);
        g[k] /= d;
        for i in 0..3 {
            c[3 * k + i] /= d;
        }
    }
    (sw, sh, g, c)
}

/// Two faces this alike (cosine of SFace vectors) are one person; strangers score about 0,
/// one person 0.4 and above ([`crate::analyzers::identity`]).
pub const SAME_FACE: f32 = 0.35;

/// Face `f`'s identity vector read from `rgb` (w x h, 0..1); None when it is too small.
impl Canvas<'_> {
    /// Who face `i` (`f`) of the analysis is: as stored, else read from this canvas.
    pub fn face_who(&self, i: usize, f: &Face, rgb: &[f32]) -> Option<Vec<f32>> {
        self.analysis
            .and_then(|a| a.who.get(i).cloned().flatten())
            .or_else(|| face_vector(rgb, self.width, self.height, f))
    }
}

pub fn face_vector(rgb: &[f32], w: usize, h: usize, f: &Face) -> Option<Vec<f32>> {
    use crate::analyzers::identity;
    if (f.w * w as f32).max(f.h * h as f32) < identity::MIN_FACE_PX {
        return None;
    }
    let img = image::RgbImage::from_raw(
        w as u32,
        h as u32,
        rgb.iter()
            .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
            .collect(),
    )?;
    identity::embed(&img, f).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn smoothstep_with_a_zero_width_edge_is_a_step_not_nan() {
        assert_eq!(smoothstep(0.5, 0.5, 0.5), 1.0);
        assert_eq!(smoothstep(0.5, 0.5, 0.4), 0.0);
        assert_eq!(smoothstep(0.0, 1.0, 0.5), 0.5);
    }

    fn canvas(guide: &[f32], w: usize, h: usize) -> Canvas<'_> {
        Canvas {
            width: w,
            height: h,
            guide,
            rgb: None,
            analysis: None,
        }
    }

    #[test]
    fn prototype_masks_parse_and_round_trip() {
        for v in [
            json!({ "kind": "faces" }),
            json!({ "kind": "faces", "face": 1 }),
            json!({ "kind": "sky", "invert": true }),
            json!({ "kind": "gradient", "side": "left", "extent": 0.4 }),
            json!({ "kind": "brush", "dots": [{ "x": 0.5, "y": 0.5, "r": 0.1 }] }),
            json!({ "kind": "radial", "x": 0.5, "y": 0.4, "rx": 0.2, "ry": 0.3, "feather": 0.5 }),
            json!({ "kind": "linear", "from": { "x": 0.5, "y": 0.0 }, "to": { "x": 0.5, "y": 0.6 } }),
        ] {
            let m: Mask = serde_json::from_value(v.clone()).unwrap();
            assert_eq!(serde_json::to_value(&m).unwrap(), v);
        }
        assert!(serde_json::from_value::<Mask>(json!({ "kind": "teeth" })).is_err());
    }

    #[test]
    fn components_and_range_masks_parse_and_round_trip() {
        for v in [
            json!({ "kind": "luminance", "lo": 0.6, "hi": 1.0, "smooth": 0.25 }),
            json!({ "kind": "color", "points": [{ "x": 0.2, "y": 0.1 }], "range": 0.5 }),
            json!({ "kind": "sky", "components": [
                { "op": "intersect", "kind": "luminance", "lo": 0.6, "hi": 1.0, "smooth": 0.25 },
                { "op": "subtract", "kind": "radial", "x": 0.5, "y": 0.5, "rx": 0.1, "ry": 0.1, "feather": 0.5, "invert": true },
            ] }),
        ] {
            let m: Mask = serde_json::from_value(v.clone()).unwrap();
            assert_eq!(serde_json::to_value(&m).unwrap(), v);
        }
        let m: Mask = serde_json::from_value(
            json!({ "kind": "linear", "from": { "x": 0, "y": 0 }, "to": { "x": 0, "y": 1 },
                "components": [{ "op": "add", "kind": "faces" }] }),
        )
        .unwrap();
        assert!(m.needs_analysis(), "a faces component needs the analysis");
        assert_eq!(m.all().len(), 2);
    }

    #[test]
    fn components_add_subtract_and_intersect() {
        let (w, h) = (100, 10);
        let g = vec![0.5; w * h];
        let c = canvas(&g, w, h);
        // Left half (hard edge) and the middle band, as radial-free linear ramps would blur.
        let left = || {
            Mask::new(Shape::Brush {
                dots: (0..10)
                    .map(|i| Dot {
                        x: 0.05 + i as f64 * 0.04,
                        y: 0.5,
                        r: 0.06,
                    })
                    .collect(),
                erase: vec![],
            })
        };
        let middle = Mask::new(Shape::Radial {
            x: 0.5,
            y: 0.5,
            rx: 0.2,
            ry: 5.0,
            feather: 0.0,
        });
        let with = |op| Mask {
            components: vec![Component {
                op,
                mask: middle.clone(),
            }],
            ..left()
        };
        let at = |m: &Mask, x: usize| c.plane(m).unwrap()[5 * w + x];
        // x 10: only the left; x 40: both; x 65: only the middle; x 90: neither.
        assert_eq!(
            [10, 40, 65, 90].map(|x| at(&with(Op::Add), x).round()),
            [1.0, 1.0, 1.0, 0.0]
        );
        assert_eq!(
            [10, 40, 65, 90].map(|x| at(&with(Op::Subtract), x).round()),
            [1.0, 0.0, 0.0, 0.0]
        );
        assert_eq!(
            [10, 40, 65, 90].map(|x| at(&with(Op::Intersect), x).round()),
            [0.0, 1.0, 0.0, 0.0]
        );
    }

    #[test]
    fn a_depth_range_takes_the_distances_inside_it() {
        // Far at the top (0), near at the bottom (1), on a flat grey render.
        let (w, h) = (8, 101);
        let n = models::SEG_SIZE * models::SEG_SIZE;
        let a = Analysis {
            seg: std::array::from_fn(|_| vec![0.0; n]),
            sky: vec![0.0; 4],
            sky_w: 2,
            sky_h: 2,
            faces: vec![],
            who: vec![],
            depth: Some(crate::lens_blur::Depth {
                plane: (0..w * h).map(|i| (i / w) as f32 / 100.0).collect(),
                width: w,
                height: h,
            }),
        };
        let g = vec![0.5f32; w * h];
        let c = Canvas {
            width: w,
            height: h,
            guide: &g,
            rgb: None,
            analysis: Some(&a),
        };
        let far = Mask::new(Shape::Depth {
            lo: 0.0,
            hi: 0.4,
            smooth: 0.2,
        });
        assert!(far.needs_depth() && far.needs_analysis());
        let p = c.plane(&far).unwrap();
        let at = |y: usize| p[y * w + 3];
        assert!(at(0) > 0.99, "the farthest row is in: {}", at(0));
        assert!(at(30) > 0.99, "{}", at(30));
        assert!(
            at(43) > 0.0 && at(43) < 1.0,
            "a soft edge past hi: {}",
            at(43)
        );
        assert!(at(80) < 0.01, "near things are out: {}", at(80));
        // A band in the middle leaves both ends out.
        let mid = c
            .plane(&Mask::new(Shape::Depth {
                lo: 0.4,
                hi: 0.6,
                smooth: 0.0,
            }))
            .unwrap();
        assert!(mid[50 * w] > 0.99 && mid[10 * w] < 0.01 && mid[90 * w] < 0.01);
        // It round-trips as an AI app writes it.
        let m: Mask =
            serde_json::from_value(serde_json::json!({"kind": "depth", "lo": 0, "hi": 0.35}))
                .unwrap();
        assert_eq!(m.kind(), "depth");
        assert!(!Mask::new(Shape::Sky).needs_depth());
    }

    #[test]
    fn a_luminance_range_takes_the_tones_inside_it() {
        let (w, h) = (101, 1);
        let g: Vec<f32> = (0..w).map(|x| x as f32 / 100.0).collect();
        let c = canvas(&g, w, h);
        let p = c
            .plane(&Mask::new(Shape::Luminance {
                lo: 0.6,
                hi: 1.0,
                smooth: 0.2,
            }))
            .unwrap();
        assert_eq!(p[100], 1.0);
        assert_eq!(p[70], 1.0);
        assert!(
            p[57] > 0.0 && p[57] < 1.0,
            "a soft edge below lo: {}",
            p[57]
        );
        assert_eq!(p[40], 0.0);
        // What AI apps are told (tools/masks.rs): 0.06 past each end by default, none at 0.
        let reach = |smooth| {
            let m = Mask::new(Shape::Luminance {
                lo: 0.3,
                hi: 0.6,
                smooth,
            });
            let p = c.plane(&m).unwrap();
            (0..w).filter(|&x| p[x] > 0.0).count()
        };
        assert_eq!((reach(0.25), reach(0.0)), (31 + 2 * 6, 31));
        // lo and hi in either order mean the same range.
        let q = c
            .plane(&Mask::new(Shape::Luminance {
                lo: 1.0,
                hi: 0.6,
                smooth: 0.2,
            }))
            .unwrap();
        assert_eq!(p, q);
    }

    #[test]
    fn a_color_range_takes_colours_like_the_picked_one() {
        // Sky blues (light and deeper), an orange, a grey and a green, one per pixel.
        let px: [[f32; 3]; 5] = [
            [0.45, 0.65, 0.95],
            [0.25, 0.45, 0.85],
            [0.95, 0.55, 0.15],
            [0.6, 0.6, 0.6],
            [0.3, 0.7, 0.3],
        ];
        // Each colour a 20 px block, so the sample around a point stays inside one.
        let (w, h) = (100, 20);
        let rgb: Vec<f32> = (0..w * h).flat_map(|i| px[(i % w) / 20]).collect();
        let g = vec![0.5; w * h];
        let c = Canvas {
            rgb: Some(&rgb),
            ..canvas(&g, w, h)
        };
        let pick = |range| {
            let p = c
                .plane(&Mask::new(Shape::Color {
                    points: vec![Point { x: 0.1, y: 0.5 }],
                    range,
                }))
                .unwrap();
            (0..5).map(|b| p[10 * w + b * 20 + 10]).collect::<Vec<_>>()
        };
        let p = pick(0.5);
        assert!(p[0] > 0.99 && p[1] > 0.5, "both blues: {p:?}");
        assert!(
            p[2] == 0.0 && p[3] == 0.0 && p[4] == 0.0,
            "not orange, grey or green: {p:?}"
        );
        // Refine narrows it to the picked colour.
        let tight = pick(0.0);
        assert!(tight[0] > 0.99 && tight[1] < p[1], "{tight:?}");
        let none = canvas(&g, w, h).plane(&Mask::new(Shape::Color {
            points: vec![Point { x: 0.1, y: 0.5 }],
            range: 0.5,
        }));
        assert!(none.is_err(), "no render, no colours");
    }

    #[test]
    fn drawn_masks_fall_off_where_they_should() {
        let (w, h) = (100, 50);
        let g = vec![0.5; w * h];
        let c = canvas(&g, w, h);
        let at = |p: &[f32], x: usize, y: usize| p[y * w + x];

        let lin = c
            .plane(&Mask::new(Shape::Linear {
                from: Point { x: 0.0, y: 0.5 },
                to: Point { x: 0.5, y: 0.5 },
            }))
            .unwrap();
        assert!(at(&lin, 0, 25) > 0.99 && at(&lin, 25, 25) > 0.4 && at(&lin, 60, 25) == 0.0);

        let rad = c
            .plane(&Mask::new(Shape::Radial {
                x: 0.5,
                y: 0.5,
                rx: 0.2,
                ry: 0.4,
                feather: 0.3,
            }))
            .unwrap();
        assert!(at(&rad, 50, 25) == 1.0 && at(&rad, 90, 25) == 0.0 && at(&rad, 50, 2) < 0.3);

        let brush = Mask {
            components: Vec::new(),
            edge: Edge::default(),
            shape: Shape::Brush {
                dots: vec![Dot {
                    x: 0.3,
                    y: 0.5,
                    r: 0.1,
                }],
                erase: vec![Dot {
                    x: 0.35,
                    y: 0.5,
                    r: 0.03,
                }],
            },
            invert: true,
        };
        let b = c.plane(&brush).unwrap();
        assert!(at(&b, 30, 25) < 0.01, "painted, inverted");
        assert!(at(&b, 35, 25) > 0.9, "erased, inverted");
        assert!(at(&b, 80, 25) == 1.0, "outside the stroke, inverted");
    }

    #[test]
    fn ai_masks_without_analysis_say_why() {
        let g = vec![0.5; 16];
        let e = canvas(&g, 4, 4).plane(&Mask::new(Shape::Sky)).unwrap_err();
        assert!(e.0.contains("analysis"), "{}", e.0);
    }
}
