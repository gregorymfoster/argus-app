//! A RAW whose sensor data stops being a photo partway down (a failing card, Greg's
//! 2026-11-06 DSC08299) is caught by `integrity`, and nothing a real photo does trips it.

use argus_engine::integrity::check_mosaic;
use argus_engine::library::{ImportOptions, Library};
use std::path::Path;

const W: usize = 640;
const H: usize = 960;
const WHITE: f32 = 16383.0;

/// A smooth 14-bit scene with a little noise and a hard-edged bright window: a photo.
fn scene() -> Vec<u16> {
    let mut m = vec![0u16; W * H];
    let mut seed = 7u32;
    for y in 0..H {
        for x in 0..W {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 24) as f32 / 255.0 * 60.0;
            let window = (200..320).contains(&x) && (300..420).contains(&y);
            let v = if window {
                WHITE
            } else {
                1500.0 + 3000.0 * (x as f32 / W as f32) + 2000.0 * (y as f32 / H as f32) + noise
            };
            m[y * W + x] = v.min(WHITE) as u16;
        }
    }
    m
}

fn check(m: &[u16]) -> Option<argus_engine::integrity::Damage> {
    check_mosaic(m, W, (0, 0, W, H), 512.0, WHITE)
}

#[test]
fn a_whole_photo_is_not_damaged() {
    assert_eq!(
        check(&scene()),
        None,
        "a blown window and a gradient are a photo"
    );
}

#[test]
fn noise_partway_down_is_damage_from_there() {
    let mut m = scene();
    let mut seed = 1u32;
    for v in &mut m[W * (H * 6 / 10)..] {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        *v = (seed >> 16) as u16; // another file's bytes read as samples: full 16-bit range
    }
    let d = check(&m).expect("noise tail");
    assert!(
        (d.from - 0.6).abs() < 0.05 && (d.share - 0.4).abs() < 0.05,
        "{d:?}"
    );
}

#[test]
fn another_photo_spliced_in_is_damage_from_the_seam() {
    let mut m = scene();
    let other: Vec<u16> = scene().iter().rev().map(|v| v / 3 + 4000).collect();
    let cut = W * (H / 2);
    m[cut..].copy_from_slice(&other[cut..]);
    let d = check(&m).expect("a seam");
    assert!((d.from - 0.5).abs() < 0.02, "{d:?}");
}

#[test]
fn one_busy_band_is_not_damage() {
    // Fine detail across a few rows (a fence, a sweater pattern) is a photo, not a card fault.
    let mut m = scene();
    for y in 500..510 {
        for x in 0..W {
            m[y * W + x] = if (x / 2 + y / 2) % 2 == 0 { 2000 } else { 6000 };
        }
    }
    assert_eq!(check(&m), None);
}

/// Through the pipeline: a real A7R V RAW with its tail swapped for another frame's bytes, as
/// the card did, imports as a Photo, its damage recorded and listed. Skips without fixtures.
#[test]
fn import_records_a_damaged_raw() {
    let fx = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/raw-a7rv");
    let (Ok(a), Ok(b)) = (
        std::fs::read(fx.join("DSC08006.ARW")),
        std::fs::read(fx.join("DSC08009.ARW")),
    ) else {
        eprintln!("integrity: no fixtures/raw-a7rv, skipping");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let card = tmp.path().join("card");
    std::fs::create_dir_all(&card).unwrap();
    let cut = a.len() * 6 / 10 / 262_144 * 262_144;
    let mut hurt = a[..cut].to_vec();
    hurt.extend_from_slice(&b[cut..a.len().min(b.len())]);
    hurt.resize(a.len(), 0);
    std::fs::write(card.join("DSC09999.ARW"), &hurt).unwrap();
    std::fs::write(card.join("DSC08006.ARW"), &a).unwrap();
    let mut lib = Library::open(&tmp.path().join("lib")).unwrap();
    let r = lib
        .import(
            &card,
            &ImportOptions {
                camera_previews: false,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!((r.imported, r.damaged), (2, 1), "{r:?}");
    let damaged = lib.damaged_photos(r.shoot_id).unwrap();
    assert_eq!(damaged.len(), 1);
    assert_eq!(damaged[0].file_name, "DSC09999.ARW");
    assert!((damaged[0].damage.from - 0.58).abs() < 0.08, "{damaged:?}");
}
