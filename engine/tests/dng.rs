//! What a DNG asks for before any slider (engine/src/dng.rs), on DNGs written here: no Leica
//! file is among the samples.

use argus_engine::recipe::Recipe;
use argus_engine::{decode, develop, DevelopOptions, RgbImage};
use std::path::PathBuf;

const W: usize = 192;
const H: usize = 128;

/// One entry of a little-endian TIFF: tag, type, count, bytes.
type Entry = (u16, u16, u32, Vec<u8>);

fn shorts(tag: u16, v: &[u16]) -> Entry {
    let bytes = v.iter().flat_map(|v| v.to_le_bytes()).collect();
    (tag, 3, v.len() as u32, bytes)
}

fn longs(tag: u16, v: &[u32]) -> Entry {
    let bytes = v.iter().flat_map(|v| v.to_le_bytes()).collect();
    (tag, 4, v.len() as u32, bytes)
}

fn signed(tag: u16, v: &[f64]) -> Entry {
    let parts = |v: &f64| [(v * 10000.0).round() as i32, 10000];
    let bytes = v.iter().flat_map(parts).flat_map(i32::to_le_bytes);
    (tag, 10, v.len() as u32, bytes.collect())
}

/// A camera's DNG: a flat `grey` (share of full scale) with one bright line from top to
/// bottom at `line`, and `more` tags.
fn dng(name: &str, grey: f64, line: usize, more: Vec<Entry>) -> PathBuf {
    let pixels: Vec<u8> = (0..W * H)
        .flat_map(|i| {
            let on = (i % W).abs_diff(line) < 2;
            (((if on { 0.9 } else { grey }) * 16000.0) as u16).to_le_bytes()
        })
        .collect();
    let ascii = |tag, s: &str| (tag, 2, s.len() as u32 + 1, [s.as_bytes(), &[0]].concat());
    let mut tags = vec![
        longs(254, &[0]),
        longs(256, &[W as u32]),
        longs(257, &[H as u32]),
        shorts(258, &[16]),
        shorts(259, &[1]),
        shorts(262, &[32803]),
        ascii(271, "Leica Camera AG"),
        ascii(272, "LEICA Q9"),
        longs(273, &[8]),
        shorts(277, &[1]),
        longs(278, &[H as u32]),
        longs(279, &[pixels.len() as u32]),
        shorts(33421, &[2, 2]),
        (33422, 1, 4, vec![0, 1, 1, 2]),
        (50706, 1, 4, vec![1, 4, 0, 0]),
        shorts(50714, &[0]),
        shorts(50717, &[16000]),
        signed(
            50721,
            &[
                0.82, -0.2976, -0.0719, -0.4296, 1.2053, 0.2532, -0.0429, 0.1282, 0.5774,
            ],
        ),
        shorts(50778, &[21]),
    ];
    tags.extend(more);
    tags.sort_by_key(|t| t.0);
    let ifd = 8 + pixels.len();
    let mut out = [b"II*\0".as_slice(), &(ifd as u32).to_le_bytes(), &pixels].concat();
    let mut extra = Vec::new();
    out.extend((tags.len() as u16).to_le_bytes());
    let after = ifd + 2 + tags.len() * 12 + 4;
    for (tag, kind, count, mut bytes) in tags {
        out.extend(tag.to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(count.to_le_bytes());
        if bytes.len() <= 4 {
            bytes.resize(4, 0);
            out.extend(bytes);
        } else {
            out.extend(((after + extra.len()) as u32).to_le_bytes());
            bytes.resize(bytes.len().next_multiple_of(2), 0);
            extra.extend(bytes);
        }
    }
    out.extend([0; 4]);
    out.extend(extra);
    let path = std::env::temp_dir().join(format!("argus-{name}-{}.dng", std::process::id()));
    std::fs::write(&path, out).unwrap();
    path
}

/// Opcode list 3: big-endian, each opcode with its id, version, flags and parameters.
fn opcodes(list: &[(u32, Vec<u8>)]) -> Entry {
    let mut b = (list.len() as u32).to_be_bytes().to_vec();
    for (id, params) in list {
        for v in [*id, 0x0103_0000, 0, params.len() as u32] {
            b.extend(v.to_be_bytes());
        }
        b.extend(params);
    }
    (51022, 7, b.len() as u32, b)
}

fn doubles(v: &[f64]) -> Vec<u8> {
    v.iter().flat_map(|v| v.to_be_bytes()).collect()
}

fn render(path: &PathBuf, recipe: serde_json::Value) -> RgbImage {
    let recipe: Recipe = serde_json::from_value(serde_json::json!({ "global": recipe })).unwrap();
    let raw = decode(path).unwrap();
    std::fs::remove_file(path).unwrap();
    let opts = DevelopOptions {
        recipe,
        ..Default::default()
    };
    develop(&raw, &opts)
}

fn green(img: &RgbImage, x: usize, y: usize) -> f64 {
    img.data[(y * img.width + x) * 3 + 1] as f64
}

#[test]
fn a_dngs_own_exposure_counts_like_the_slider() {
    let at = |name: &str, tag: Option<f64>, recipe| {
        let more = tag
            .map(|stops| signed(50730, &[stops]))
            .into_iter()
            .collect();
        let img = render(&dng(name, 0.05, 40, more), recipe);
        green(&img, W / 2, H / 2)
    };
    let plain = || serde_json::json!({});
    let none = at("b0", None, plain());
    assert_eq!(
        at("b1", Some(0.0), plain()),
        none,
        "a file that says nothing"
    );
    // The tone also bends to how bright the photo is before any slider, so not to the level.
    let one = at("b2", Some(1.0), plain());
    let slider = at("b3", None, serde_json::json!({ "exposure": 1.0 }));
    assert!(one > none + 25.0, "{none} then {one}");
    assert!((one - slider).abs() < 10.0, "{one}, by the slider {slider}");
}

#[test]
fn a_dngs_built_in_lens_corrections_always_run() {
    // Barrel: a corner samples 8% nearer the centre. The light falls to 1 / 1.8 there.
    let warp = [
        1u32.to_be_bytes().to_vec(),
        doubles(&[1.0, -0.08, 0.0, 0.0, 0.0, 0.0, 0.5, 0.5]),
    ];
    let fade = doubles(&[0.8, 0.0, 0.0, 0.0, 0.0, 0.5, 0.5]);
    let list = || opcodes(&[(3, fade.clone()), (1, warp.concat())]);
    let bright = |img: &RgbImage, y: usize| {
        (0..W / 3)
            .max_by(|a, b| green(img, *a, y).total_cmp(&green(img, *b, y)))
            .unwrap()
    };
    let bent = render(&dng("l0", 0.05, 24, vec![]), serde_json::json!({}));
    assert_eq!(bright(&bent, 2).abs_diff(bright(&bent, H / 2)), 0);
    for (name, lens) in [("l1", "off"), ("l2", "camera"), ("l3", "on")] {
        let recipe = serde_json::json!({ "lensCorrections": lens });
        let img = render(&dng(name, 0.05, 24, vec![list()]), recipe);
        // The straight line on the sensor was bent in the world: it moves out, the more so
        // toward the corners.
        let (corner, middle) = (bright(&img, 2), bright(&img, H / 2));
        assert!(corner < middle && middle < 24, "{lens}: {corner}, {middle}");
        let (edge, centre) = (green(&img, W - 3, H - 3), green(&img, W / 2, H / 2));
        assert!(edge > centre + 20.0, "{lens}: {edge} over {centre}");
        let before = green(&bent, W / 2, H / 2);
        assert!(
            (centre - before).abs() < 6.0,
            "{lens}: {before} to {centre}"
        );
    }
}
