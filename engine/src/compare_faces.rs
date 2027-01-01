//! Everyone's face across a burst on one board, so the frame where they all look good shows at
//! a glance: a strip of faces per Photo, the same person in the same place in every strip.

use crate::analyzers::{self, eyes, faces, identity};
use crate::board::{self, Cell, GAP, LABEL, MAX_EDGE};
use crate::library::{Library, Photo, PhotoId};
use crate::masks::Face;
use crate::{people, Result, RgbImage};
use rayon::prelude::*;
use serde::Serialize;

/// The most Photos read in one call; the rest are `left` for the next.
const MOST: usize = 40;
/// Smaller than this and half-shut eyes can't be told from open ones.
const MIN_FACE: usize = 200;
/// Larger than this only blurs what the preview holds.
const MAX_FACE: usize = 480;
/// Faces side by side in a strip before it wraps.
const ACROSS: usize = 8;

#[derive(Debug, Serialize)]
pub struct Comparison {
    pub photos: Vec<Frame>,
    pub no_faces: Vec<PhotoId>,
    /// Asked for and not on this board.
    pub left: Vec<PhotoId>,
    #[serde(skip)]
    pub board: Option<Vec<u8>>,
}

#[derive(Debug, Serialize)]
pub struct Frame {
    pub photo_id: PhotoId,
    pub faces: Vec<Seen>,
}

#[derive(Debug, Serialize)]
pub struct Seen {
    /// As `analyze_photo` numbers them.
    pub face: usize,
    /// The letter this person has on the board. None when the face is too small to tell.
    pub person: Option<String>,
    pub look: Vec<&'static str>,
    /// Eye focus against the sharpest part of the frame: about 1 is as sharp.
    pub focus: Option<f64>,
    #[serde(skip)]
    who: Option<usize>,
    #[serde(skip)]
    at: Face,
    #[serde(skip)]
    vector: Option<Vec<f32>>,
}

pub fn compare(lib: &Library, ids: &[PhotoId]) -> Result<Comparison> {
    let asked = &ids[..ids.len().min(MOST)];
    let photos = asked
        .iter()
        .map(|&id| lib.find_photo(id))
        .collect::<Result<Vec<_>>>()?;
    let facts = analyzers::facts_for(lib, &photos, &["faces", "eyes", "identity"])?;
    let mut read: Vec<(Photo, Vec<Seen>)> = photos
        .into_iter()
        .zip(facts.iter().map(main_faces))
        .collect();

    // As many Photos as fit with every face large enough to judge, one at the least.
    let fits = (1..=read.len())
        .take_while(|&n| n == 1 || Layout::of(&read[..n]).face >= MIN_FACE)
        .last()
        .unwrap_or(0);
    read.truncate(fits);
    let layout = Layout::of(&read);
    let people = name_people(&mut read);

    let strips = read
        .par_iter()
        .filter(|(_, faces)| !faces.is_empty())
        .map(|(photo, faces)| strip(photo, faces, people, layout))
        .collect::<Result<Vec<Cell>>>()?;
    let mut strips = strips.into_iter().peekable();
    let mut rows = Vec::new();
    while strips.peek().is_some() {
        rows.push(strips.by_ref().take(layout.strips).collect());
    }
    let board = match rows.is_empty() {
        true => None,
        false => Some(board::encode(board::compose(&rows)?)?),
    };
    let (some, none): (Vec<_>, Vec<_>) = read.into_iter().partition(|(_, f)| !f.is_empty());
    Ok(Comparison {
        photos: some
            .into_iter()
            .map(|(p, faces)| Frame {
                photo_id: p.id,
                faces,
            })
            .collect(),
        no_faces: none.into_iter().map(|(p, _)| p.id).collect(),
        left: ids[fits..].to_vec(),
        board,
    })
}

/// The faces a Photo is about: at least half as large as its largest.
fn main_faces(facts: &analyzers::Facts) -> Vec<Seen> {
    let faces = faces::read(&facts["faces"]);
    let reads = eyes::read(&facts["eyes"]);
    let vectors = identity::vectors(&facts["identity"]);
    let largest = faces.iter().map(|f| f.w * f.h).fold(0.0, f32::max);
    faces
        .into_iter()
        .zip(vectors)
        .enumerate()
        .filter(|(_, (f, _))| f.w * f.h >= largest / 4.0)
        .map(|(face, (at, vector))| {
            let read = reads.iter().find(|r| r.face == face && r.read);
            Seen {
                face,
                person: None,
                look: read.map(eyes::look).unwrap_or_default(),
                focus: read.map(|r| (r.focus as f64 * 100.0).round() / 100.0),
                who: None,
                at,
                vector,
            }
        })
        .collect()
}

/// Say who is who across the Photos, counting people from the left. How many there are.
fn name_people(read: &mut [(Photo, Vec<Seen>)]) -> usize {
    let mut faces: Vec<(PhotoId, &mut Seen)> = read
        .iter_mut()
        .flat_map(|(photo, faces)| faces.iter_mut().map(|f| (photo.id, f)))
        .filter(|(_, f)| f.vector.is_some())
        .collect();
    let vectors: Vec<(PhotoId, &[f32])> = faces
        .iter()
        .filter_map(|(photo, f)| Some((*photo, f.vector.as_deref()?)))
        .collect();
    let mut groups = people::group_within(&vectors);
    let x =
        |g: &Vec<usize>| g.iter().map(|&k| faces[k].1.at.x).sum::<f32>() / g.len().max(1) as f32;
    groups.sort_by(|a, b| x(a).total_cmp(&x(b)));
    let people = groups.len();
    for (who, group) in groups.into_iter().enumerate() {
        for k in group {
            let face = &mut faces[k].1;
            face.who = Some(who);
            face.person = Some(letter(who));
        }
    }
    people
}

/// A to Z, then A2 to Z2.
fn letter(who: usize) -> String {
    let letter = (b'A' + (who % 26) as u8) as char;
    match who / 26 {
        0 => letter.to_string(),
        n => format!("{letter}{}", n + 1),
    }
}

/// Which face goes in each of `slots` places. With a place for each of the `people`, everyone
/// is at their own, then whoever has none (or whose place is taken) in what's free; with more
/// people than places, one after the other.
fn place(who: &[Option<usize>], people: usize, slots: usize) -> Vec<Option<usize>> {
    let mut at = vec![None; slots];
    if people > slots {
        let mut order: Vec<usize> = (0..who.len()).collect();
        order.sort_by_key(|&face| who[face].unwrap_or(usize::MAX));
        for (place, face) in at.iter_mut().zip(order) {
            *place = Some(face);
        }
        return at;
    }
    let mut rest = Vec::new();
    for (face, who) in who.iter().enumerate() {
        match who.filter(|&w| w < slots && at[w].is_none()) {
            Some(w) => at[w] = Some(face),
            None => rest.push(face),
        }
    }
    for face in rest {
        if let Some(free) = at.iter_mut().find(|s| s.is_none()) {
            *free = Some(face);
        }
    }
    at
}

#[derive(Debug, Clone, Copy)]
struct Layout {
    /// Faces across and down in one Photo's strip.
    wide: usize,
    tall: usize,
    /// Strips side by side.
    strips: usize,
    /// Side of a face, in pixels.
    face: usize,
}

impl Layout {
    fn of(read: &[(Photo, Vec<Seen>)]) -> Layout {
        let shown = read.iter().filter(|(_, f)| !f.is_empty()).count();
        Layout::fit(shown, read.iter().map(|(_, f)| f.len()).max().unwrap_or(0))
    }

    /// The arrangement of `photos` strips of up to `faces` that shows the faces largest.
    fn fit(photos: usize, faces: usize) -> Layout {
        let (photos, faces) = (photos.max(1), faces.max(1));
        let wide = faces.min(ACROSS);
        let tall = faces.div_ceil(wide);
        let room = MAX_EDGE - GAP;
        (1..=photos)
            .map(|strips| {
                let down = photos.div_ceil(strips);
                let across = (room / strips).saturating_sub(2 * GAP) / wide;
                let under = (room / down).saturating_sub(LABEL + 2 * GAP) / tall;
                let face = across
                    .saturating_sub(GAP)
                    .min(under.saturating_sub(LABEL + GAP))
                    .clamp(1, MAX_FACE);
                Layout {
                    wide,
                    tall,
                    strips,
                    face,
                }
            })
            .max_by_key(|l| l.face)
            .expect("at least one arrangement")
    }
}

/// One Photo's faces under its number.
fn strip(photo: &Photo, faces: &[Seen], people: usize, layout: Layout) -> Result<Cell> {
    let img = crate::render::open_preview(photo)?.to_rgb8();
    let who: Vec<Option<usize>> = faces.iter().map(|f| f.who).collect();
    let cells: Vec<Cell> = place(&who, people, layout.wide * layout.tall)
        .into_iter()
        .map(|at| match at.map(|i| &faces[i]) {
            Some(f) => Cell {
                label: format!(
                    "{}  {}",
                    f.person.as_deref().unwrap_or(""),
                    f.look.join(", ")
                ),
                image: square(people::crop_face(&img, &f.at, layout.face as u32)),
            },
            None => Cell {
                label: String::new(),
                image: board::blank(layout.face, layout.face),
            },
        })
        .collect();
    let mut cells = cells.into_iter().peekable();
    let mut rows = Vec::new();
    while cells.peek().is_some() {
        rows.push(cells.by_ref().take(layout.wide).collect());
    }
    Ok(Cell {
        label: format!("Photo {}  {}", photo.id, photo.file_name),
        image: board::compose(&rows)?,
    })
}

fn square(img: image::RgbImage) -> RgbImage {
    RgbImage {
        width: img.width() as usize,
        height: img.height() as usize,
        data: img.into_raw(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyone_keeps_their_place_from_frame_to_frame() {
        let at = |who: &[Option<usize>]| place(who, 3, 3);
        assert_eq!(at(&[Some(0), Some(1)]), [Some(0), Some(1), None]);
        // B has left the frame: C stays where C was.
        assert_eq!(at(&[Some(0), Some(2)]), [Some(0), None, Some(1)]);
        // A face too small to tell, and one person found twice.
        assert_eq!(at(&[None, Some(1), Some(1)]), [Some(0), Some(1), Some(2)]);
        // More people than places: no gaps, and the same order in every frame.
        assert_eq!(place(&[Some(7), Some(2)], 9, 3), [Some(1), Some(0), None]);
    }

    #[test]
    fn a_board_never_outgrows_the_picture_limit() {
        for photos in 1..=MOST {
            for faces in 1..=30 {
                let l = Layout::fit(photos, faces);
                let down = photos.div_ceil(l.strips);
                let strip = (
                    l.wide * (l.face + GAP) + GAP,
                    l.tall * (l.face + LABEL + GAP) + GAP,
                );
                let width = l.strips * (strip.0 + GAP) + GAP;
                let height = down * (strip.1 + LABEL + GAP) + GAP;
                assert!(l.wide * l.tall >= faces);
                assert!(
                    l.face == 1 || width.max(height) <= MAX_EDGE,
                    "{photos} Photos of {faces}: {width} by {height}, {l:?}"
                );
            }
        }
        assert_eq!(Layout::fit(1, 1).face, MAX_FACE);
    }
}
