//! A board: several renders on one image, each with a label, for a reader that gets one
//! picture per call (an assistant over MCP). Pure layout and drawing.

use crate::{watermark, Error, Result, RgbImage};
use image::{codecs::jpeg::JpegDecoder, ImageDecoder};
use std::io::Cursor;

/// Longest side of a board. Models read images up to about this size before shrinking them.
pub const MAX_EDGE: usize = 2048;
/// Largest JPEG a board may be. Claude Desktop refuses a tool result over 1 MB, and base64
/// adds a third.
pub const MAX_BYTES: usize = 700_000;
/// Smallest useful cell: below this a face is a few pixels.
pub const MIN_CELL: usize = 320;

pub(crate) const GAP: usize = 6;
pub(crate) const LABEL: usize = 24;
const GROUND: u8 = 24;

pub struct Cell {
    pub label: String,
    pub image: RgbImage,
}

/// How many cells go across and down, and the box each picture must fit in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub across: usize,
    pub down: usize,
    pub width: usize,
    pub height: usize,
}

impl Grid {
    /// The long edge a picture shaped `aspect` has when it fills a cell.
    pub fn edge(&self, aspect: f64) -> usize {
        let w = (self.width as f64).min(self.height as f64 * aspect);
        (w.max(w / aspect) as usize).max(1)
    }
}

/// The arrangement of `n` cells shaped `aspect` (width over height) that shows them
/// largest. `across` fixes the columns (one Photo per row, one edit per column).
pub fn arrange(n: usize, aspect: f64, across: Option<usize>) -> Grid {
    let n = n.max(1);
    let options = match across {
        Some(a) => a.max(1)..=a.max(1),
        None => 1..=n,
    };
    options
        .map(|across| {
            let down = n.div_ceil(across);
            Grid {
                across,
                down,
                width: MAX_EDGE.saturating_sub(GAP * (across + 1)) / across,
                height: MAX_EDGE.saturating_sub(GAP * (down + 1) + LABEL * down) / down,
            }
        })
        .max_by_key(|g| g.edge(aspect))
        .expect("at least one arrangement")
}

/// How many rows of `across` cells fit at [`MIN_CELL`] or more.
pub fn rows_that_fit(across: usize, aspect: f64) -> usize {
    (1..)
        .take_while(|&rows| arrange(rows * across, aspect, Some(across)).edge(aspect) >= MIN_CELL)
        .last()
        .unwrap_or(1)
}

/// Draw rows of cells, each label above its picture.
pub fn compose(rows: &[Vec<Cell>]) -> Result<RgbImage> {
    let across = rows.iter().map(Vec::len).max().unwrap_or(0);
    if across == 0 {
        return Err(Error("nothing to show".into()));
    }
    let columns: Vec<usize> = (0..across)
        .map(|c| {
            rows.iter()
                .filter_map(|r| r.get(c))
                .map(|c| c.image.width)
                .max()
                .unwrap_or(0)
        })
        .collect();
    let heights: Vec<usize> = rows
        .iter()
        .map(|r| r.iter().map(|c| c.image.height).max().unwrap_or(0))
        .collect();
    let width = columns.iter().sum::<usize>() + GAP * (across + 1);
    let height = heights.iter().map(|h| h + LABEL + GAP).sum::<usize>() + GAP;
    let mut out = blank(width, height);
    let mut y = GAP;
    for (row, h) in rows.iter().zip(&heights) {
        let mut x = GAP;
        for (cell, w) in row.iter().zip(&columns) {
            label(&mut out, x, y, *w, &cell.label)?;
            paste(&mut out, x, y + LABEL, &cell.image);
            x += w + GAP;
        }
        y += h + LABEL + GAP;
    }
    Ok(out)
}

/// An empty place on a board.
pub fn blank(width: usize, height: usize) -> RgbImage {
    RgbImage {
        width,
        height,
        data: vec![GROUND; width * height * 3],
    }
}

/// Two boards, one under the other.
pub fn stack(top: RgbImage, below: RgbImage) -> RgbImage {
    let (width, height) = (top.width.max(below.width), top.height + below.height);
    let mut out = blank(width, height);
    paste(&mut out, 0, 0, &top);
    paste(&mut out, 0, top.height, &below);
    out
}

/// Encode a board under [`MAX_BYTES`], giving up quality first and size last.
pub fn encode(img: RgbImage) -> Result<Vec<u8>> {
    encode_within(img, MAX_BYTES)
}

fn encode_within(mut img: RgbImage, max: usize) -> Result<Vec<u8>> {
    loop {
        for quality in [88, 80, 70, 60] {
            let jpeg = crate::render::encode_jpeg(&img, quality)?;
            if jpeg.len() <= max {
                return Ok(jpeg);
            }
        }
        if img.width.min(img.height) < 64 {
            return Err(Error("this board can't be made small enough".into()));
        }
        img = shrink(&img, img.width.max(img.height) * 4 / 5);
    }
}

/// The pictures of one answer, small enough to go out together: over [`MAX_BYTES`] in all, each
/// gives up the same share of its size, quality first. Colour profiles are kept.
pub fn fit_answer(jpegs: Vec<Vec<u8>>) -> Result<Vec<Vec<u8>>> {
    let total: usize = jpegs.iter().map(Vec::len).sum();
    if total <= MAX_BYTES {
        return Ok(jpegs);
    }
    let smaller = |jpeg: Vec<u8>| {
        let broken = |e: image::ImageError| Error(format!("picture in an answer: {e}"));
        let mut decoder = JpegDecoder::new(Cursor::new(&jpeg)).map_err(broken)?;
        let profile = decoder.icc_profile().map_err(broken)?.unwrap_or_default();
        let rgb = image::DynamicImage::from_decoder(decoder)
            .map_err(broken)?
            .into_rgb8();
        let img = RgbImage {
            width: rgb.width() as usize,
            height: rgb.height() as usize,
            data: rgb.into_raw(),
        };
        let share = jpeg.len() * MAX_BYTES / total;
        let small = encode_within(img, share.saturating_sub(profile.len()))?;
        Ok(if profile.is_empty() {
            small
        } else {
            crate::icc::with_icc(&small, &profile)
        })
    };
    jpegs.into_iter().map(smaller).collect()
}

/// `img` with its long edge at most `edge`, never larger than it is.
pub fn shrink(img: &RgbImage, edge: usize) -> RgbImage {
    let long = img.width.max(img.height);
    if long <= edge || long == 0 {
        return RgbImage {
            width: img.width,
            height: img.height,
            data: img.data.clone(),
        };
    }
    let k = edge as f64 / long as f64;
    let dim = |v: usize| ((v as f64 * k).round() as u32).max(1);
    let view: image::ImageBuffer<image::Rgb<u8>, &[u8]> =
        image::ImageBuffer::from_raw(img.width as u32, img.height as u32, &img.data[..])
            .expect("the buffer matches its size");
    let small = image::imageops::thumbnail(&view, dim(img.width), dim(img.height));
    RgbImage {
        width: small.width() as usize,
        height: small.height() as usize,
        data: small.into_raw(),
    }
}

fn paste(out: &mut RgbImage, x: usize, y: usize, img: &RgbImage) {
    for (row, line) in img.data.chunks_exact(img.width.max(1) * 3).enumerate() {
        let at = ((y + row) * out.width + x) * 3;
        out.data[at..at + line.len()].copy_from_slice(line);
    }
}

/// One line of light text on the ground, cut to the cell's width.
fn label(out: &mut RgbImage, x: usize, y: usize, width: usize, text: &str) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    let line = watermark::line(text, 17.0)?;
    let top = y + (LABEL.saturating_sub(line.height)) / 2;
    for ty in 0..line.height.min(LABEL) {
        for tx in 0..line.width.min(width) {
            let c = line.cover[ty * line.width + tx];
            let i = ((top + ty) * out.width + x + tx) * 3;
            for v in &mut out.data[i..i + 3] {
                *v = (*v as f32 * (1.0 - c) + 235.0 * c).round() as u8;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(width: usize, height: usize, v: u8) -> RgbImage {
        RgbImage {
            width,
            height,
            data: vec![v; width * height * 3],
        }
    }

    #[test]
    fn cells_are_as_large_as_the_board_allows() {
        // Two landscapes stack; three edits of one portrait sit side by side.
        assert_eq!(arrange(2, 1.5, None).across, 1);
        assert_eq!(arrange(3, 0.667, None).across, 3);
        for n in 1..=12 {
            for aspect in [0.667, 1.0, 1.5] {
                let g = arrange(n, aspect, None);
                let w = (g.edge(aspect) as f64 * aspect.min(1.0)).ceil() as usize;
                let h = (g.edge(aspect) as f64 / aspect.max(1.0)).ceil() as usize;
                assert!(g.across * (w + GAP) <= MAX_EDGE, "{n} {aspect} {g:?}");
                assert!(g.down * (h + GAP + LABEL) <= MAX_EDGE, "{n} {aspect} {g:?}");
            }
        }
    }

    #[test]
    fn rows_stop_before_the_cells_get_too_small() {
        let rows = rows_that_fit(3, 1.5);
        assert!(arrange(rows * 3, 1.5, Some(3)).edge(1.5) >= MIN_CELL);
        assert!(arrange((rows + 1) * 3, 1.5, Some(3)).edge(1.5) < MIN_CELL);
        assert!(rows_that_fit(12, 1.5) >= 1, "always at least one row");
    }

    #[test]
    fn a_board_keeps_every_pixel_of_its_cells_and_labels_them() {
        let cell = |v, label: &str| Cell {
            label: label.into(),
            image: flat(60, 40, v),
        };
        let img = compose(&[
            vec![cell(100, "7 saved"), cell(200, "7 Natural")],
            vec![cell(50, "")],
        ])
        .unwrap();
        assert_eq!(img.width, 60 * 2 + GAP * 3);
        assert_eq!(img.height, (40 + LABEL + GAP) * 2 + GAP);
        let count = |v: u8| img.data.iter().filter(|&&d| d == v).count();
        assert!(count(100) >= 60 * 40 * 3 && count(200) >= 60 * 40 * 3);
        // The label strip of the first cell has light text on it; the last cell's doesn't.
        let strip = |y0: usize, x0: usize| {
            (y0..y0 + LABEL)
                .flat_map(|y| (x0..x0 + 60).map(move |x| (x, y)))
                .filter(|(x, y)| img.data[(y * img.width + x) * 3] > 150)
                .count()
        };
        assert!(strip(GAP, GAP) > 20, "label drawn");
        assert_eq!(strip(GAP * 2 + LABEL + 40, GAP), 0, "no label asked for");
    }

    /// The hardest picture to make small.
    fn noise(width: usize, height: usize) -> RgbImage {
        let mut s = 7u32;
        let data = (0..width * height * 3)
            .map(|_| {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (s >> 24) as u8
            })
            .collect();
        RgbImage {
            width,
            height,
            data,
        }
    }

    #[test]
    fn pictures_too_big_for_one_answer_shrink_together_and_keep_their_colours() {
        let big = crate::render::encode_jpeg(&noise(1200, 800), 96).unwrap();
        let p3 = crate::icc::display_p3();
        let sent = vec![big.clone(), crate::icc::with_icc(&big, &p3)];
        assert!(big.len() > MAX_BYTES);
        let fitted = fit_answer(sent).unwrap();
        assert!(fitted.iter().map(Vec::len).sum::<usize>() <= MAX_BYTES);
        assert!(fitted[0].len() > MAX_BYTES / 4, "each keeps its share");
        let profile = |jpeg: &[u8]| {
            let mut d = JpegDecoder::new(Cursor::new(jpeg)).unwrap();
            d.icc_profile().unwrap()
        };
        assert_eq!((profile(&fitted[0]), profile(&fitted[1])), (None, Some(p3)));

        let small = vec![crate::render::encode_jpeg(&flat(60, 40, 9), 96).unwrap()];
        assert_eq!(fit_answer(small.clone()).unwrap(), small, "left alone");
    }

    #[test]
    fn a_busy_board_still_fits_the_size_limit() {
        let jpeg = encode_within(noise(800, 600), 100_000).unwrap();
        assert!(jpeg.len() <= 100_000);
        assert!(image::load_from_memory(&jpeg).is_ok());
    }
}
