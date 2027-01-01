//! Export through the tool layer: formats, names, metadata and never overwriting.

use argus_engine::tools::{Part, Tools};
use serde_json::{json, Value};
use std::io::Cursor;
use std::path::{Path, PathBuf};

/// A JPEG with camera EXIF, including a location that must never leave Argus.
fn write_jpeg_with_exif(path: &Path, seed: u8) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let data: Vec<u8> = (0..320 * 240 * 3)
        .map(|i| (i as u8).wrapping_mul(seed))
        .collect();
    let mut jpeg = Vec::new();
    jpeg_encoder::Encoder::new(&mut jpeg, 90)
        .encode(&data, 320, 240, jpeg_encoder::ColorType::Rgb)
        .unwrap();
    let ascii = |s: &str| exif::Value::Ascii(vec![s.as_bytes().to_vec()]);
    let f = |tag, value| exif::Field {
        tag,
        ifd_num: exif::In::PRIMARY,
        value,
    };
    let fields = [
        f(exif::Tag::Make, ascii("SONY")),
        f(exif::Tag::Model, ascii("ILCE-7RM5")),
        f(exif::Tag::DateTimeOriginal, ascii("2026:10:18 09:30:00")),
        f(exif::Tag::LensModel, ascii("FE 24-70mm F2.8 GM II")),
        f(exif::Tag::BodySerialNumber, ascii("1234567")),
        f(exif::Tag::GPSLatitudeRef, ascii("N")),
        f(
            exif::Tag::GPSLatitude,
            exif::Value::Rational(vec![(39, 1).into(), (5, 1).into(), (0, 1).into()]),
        ),
    ];
    let mut w = exif::experimental::Writer::new();
    for x in &fields {
        w.push_field(x);
    }
    let mut tiff = Cursor::new(Vec::new());
    w.write(&mut tiff, false).unwrap();
    let tiff = tiff.into_inner();
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
    out.extend_from_slice(&((tiff.len() + 8) as u16).to_be_bytes());
    out.extend_from_slice(b"Exif\0\0");
    out.extend_from_slice(&tiff);
    out.extend_from_slice(&jpeg[2..]);
    std::fs::write(path, out).unwrap();
}

struct Lib {
    tmp: tempfile::TempDir,
    tools: Tools,
    ids: Vec<i64>,
    src: PathBuf,
}

fn library(shoot_name: &str) -> Lib {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("card");
    for i in 0..3u8 {
        write_jpeg_with_exif(&src.join(format!("DSC0{i}.JPG")), i * 2 + 3);
    }
    let tools = Tools::new(tmp.path().join("library"));
    json1(
        &tools,
        "import_folder",
        json!({ "folder": src, "shoot_name": shoot_name }),
    );
    let ids = json1(&tools, "list_photos", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_i64().unwrap())
        .collect();
    Lib {
        tmp,
        tools,
        ids,
        src,
    }
}

fn json1(tools: &Tools, name: &str, args: Value) -> Value {
    match tools
        .call(name, args)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .remove(0)
    {
        Part::Json(v) => v,
        p => panic!("{name}: expected JSON, got {p:?}"),
    }
}

fn paths(v: &Value) -> Vec<PathBuf> {
    v["exported"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| PathBuf::from(x["path"].as_str().unwrap()))
        .collect()
}

fn names(dir: &Path) -> Vec<String> {
    let mut n: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    n.sort();
    n
}

fn read_exif(path: &Path) -> exif::Exif {
    exif::Reader::new()
        .read_from_container(&mut std::io::BufReader::new(
            std::fs::File::open(path).unwrap(),
        ))
        .unwrap()
}

/// Greg, 2027-01-01: every export as good as fits in 10 to 15 MB. The metadata counts too.
#[test]
fn a_jpeg_is_as_good_as_fits_under_its_limit() {
    let l = library("Boat trip");
    let export = |name: &str, settings: Value| {
        let mut args = json!({ "photo_ids": [l.ids[0]], "folder": l.tmp.path().join(name) });
        args.as_object_mut()
            .unwrap()
            .extend(settings.as_object().unwrap().clone());
        json1(&l.tools, "export_photos", args)
    };
    let of = |r: &Value| {
        assert_eq!(r["failed"], json!([]));
        let x = &r["exported"][0];
        (x["bytes"].as_u64().unwrap(), x["quality"].as_u64().unwrap())
    };
    let (full, q) = of(&export("default", json!({})));
    assert_eq!(q, 100, "a small Photo has room to spare under 15 MB");
    let (bytes, q) = of(&export("half", json!({ "max_mb": full as f64 / 2e6 })));
    assert!(bytes <= full / 2, "{bytes} of {full}");
    assert!((60..100).contains(&q), "{q}");
    let next = export("next", json!({ "quality": q + 1 }));
    assert!(of(&next).0 > full / 2, "one step better didn't fit");
    let r = export("tiny", json!({ "max_mb": 0.001 }));
    assert_eq!(r["exported"], json!([]));
    assert!(r["failed"][0]["error"]
        .as_str()
        .unwrap()
        .contains("can't fit"));
    assert_eq!(
        names(&l.tmp.path().join("tiny").join("2026-10-18_Boat-trip")),
        [""; 0]
    );
}

#[test]
fn jpegs_are_named_by_shoot_keep_capture_metadata_and_drop_location() {
    let l = library("Boat trip");
    let before: Vec<Vec<u8>> = l
        .ids
        .iter()
        .enumerate()
        .map(|(i, _)| std::fs::read(l.src.join(format!("DSC0{i}.JPG"))).unwrap())
        .collect();
    let out = l.tmp.path().join("Exports");
    let r = json1(
        &l.tools,
        "export_photos",
        json!({ "photo_ids": l.ids, "folder": out, "long_edge": 160, "quality": 80 }),
    );
    assert_eq!(r["failed"], json!([]));
    assert_eq!(names(&out), ["2026-10-18_Boat-trip"], "a folder per Shoot");
    assert_eq!(
        names(&out.join("2026-10-18_Boat-trip")),
        [
            "2026-10-18_Boat-trip_DSC00.jpg",
            "2026-10-18_Boat-trip_DSC01.jpg",
            "2026-10-18_Boat-trip_DSC02.jpg"
        ]
    );
    let p = &paths(&r)[0];
    let img = image::open(p).unwrap().to_rgb8();
    assert_eq!((img.width(), img.height()), (160, 120));

    let e = read_exif(p);
    let s = |t| {
        e.get_field(t, exif::In::PRIMARY)
            .map(|f| f.display_value().to_string())
    };
    assert_eq!(s(exif::Tag::Model).as_deref(), Some("\"ILCE-7RM5\""));
    assert_eq!(
        s(exif::Tag::DateTimeOriginal).as_deref(),
        Some("2026-10-18 09:30:00")
    );
    assert!(s(exif::Tag::LensModel).is_some());
    assert_eq!(
        s(exif::Tag::Orientation).as_deref(),
        Some("row 0 at top and column 0 at left")
    );
    assert!(
        s(exif::Tag::GPSLatitude).is_none(),
        "location must never be exported"
    );
    assert!(s(exif::Tag::BodySerialNumber).is_none());

    for (i, b) in before.iter().enumerate() {
        assert_eq!(
            &std::fs::read(l.src.join(format!("DSC0{i}.JPG"))).unwrap(),
            b
        );
    }
}

#[test]
fn keep_location_copies_gps_only_when_asked() {
    let l = library("Places");
    let out = l.tmp.path().join("Exports");
    let lat = |args: Value| {
        let mut a = json!({ "photo_ids": [l.ids[0]], "folder": out, "long_edge": 64 });
        a.as_object_mut()
            .unwrap()
            .extend(args.as_object().unwrap().clone());
        let r = json1(&l.tools, "export_photos", a);
        let e = read_exif(&paths(&r)[0]);
        let model = e.get_field(exif::Tag::Model, exif::In::PRIMARY).is_some();
        assert!(model, "capture metadata still travels");
        e.get_field(exif::Tag::GPSLatitude, exif::In::PRIMARY)
            .map(|f| f.display_value().to_string())
    };
    assert_eq!(lat(json!({})), None, "removed by default");
    assert_eq!(lat(json!({ "keep_location": false })), None);
    let kept = lat(json!({ "keep_location": true })).expect("location kept when asked");
    assert!(kept.starts_with("39"), "{kept}");
}

#[test]
fn exporting_again_never_overwrites_and_leaves_no_temp_files() {
    let l = library("2026-10-18_Tahoe");
    let out = l.tmp.path().join("out");
    for _ in 0..2 {
        json1(
            &l.tools,
            "export_photos",
            json!({ "photo_ids": [l.ids[0]], "folder": out, "long_edge": 64, "shoot_folder": false }),
        );
    }
    assert_eq!(
        names(&out),
        ["2026-10-18_Tahoe_DSC00-2.jpg", "2026-10-18_Tahoe_DSC00.jpg"]
    );
}

#[test]
fn sequence_names_number_across_calls_and_tiff_decodes() {
    let l = library("2026-10-18_Tahoe");
    let out = l.tmp.path().join("seq");
    // The UI exports one Photo per call, for progress: it passes the position and total.
    for (i, id) in l.ids.iter().enumerate() {
        json1(
            &l.tools,
            "export_photos",
            json!({ "photo_ids": [id], "folder": out, "format": "tiff", "naming": "sequence", "shoot_folder": false,
                    "long_edge": 100, "sequence_start": i + 1, "sequence_total": 3 }),
        );
    }
    assert_eq!(
        names(&out),
        [
            "2026-10-18_Tahoe_001.tif",
            "2026-10-18_Tahoe_002.tif",
            "2026-10-18_Tahoe_003.tif"
        ]
    );
    let img = image::open(out.join("2026-10-18_Tahoe_002.tif")).unwrap();
    assert_eq!(img.width().max(img.height()), 100);
}

#[test]
fn original_format_copies_the_file_untouched_with_an_xmp_lightroom_reads() {
    let l = library("2026-10-18_Tahoe");
    json1(
        &l.tools,
        "edit_recipe",
        json!({ "photo_ids": [l.ids[0]], "set": { "exposure": 0.5, "shadows": 40, "hsl.blue.sat": -20, "temp": 12 } }),
    );
    json1(
        &l.tools,
        "set_verdict",
        json!({ "photo_ids": [l.ids[0]], "verdict": "reject", "as": "person" }),
    );
    let out = l.tmp.path().join("lr");
    // An XMP already there (say, Lightroom's) is never replaced.
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("DSC00.xmp"), "lightroom's own").unwrap();
    let r = json1(
        &l.tools,
        "export_photos",
        json!({ "photo_ids": [l.ids[0]], "folder": out, "format": "original", "allow_rejected": true, "naming": "original", "shoot_folder": false }),
    );
    assert_eq!(names(&out), ["DSC00-2.JPG", "DSC00-2.xmp", "DSC00.xmp"]);
    assert_eq!(
        std::fs::read_to_string(out.join("DSC00.xmp")).unwrap(),
        "lightroom's own"
    );
    assert_eq!(
        std::fs::read(out.join("DSC00-2.JPG")).unwrap(),
        std::fs::read(l.src.join("DSC00.JPG")).unwrap()
    );
    assert_eq!(r["exported"][0]["sidecar"], json!(out.join("DSC00-2.xmp")));
    let xmp = std::fs::read_to_string(out.join("DSC00-2.xmp")).unwrap();
    for want in [
        "crs:Exposure2012=\"+0.50\"",
        "crs:Shadows2012=\"+40\"",
        "crs:SaturationAdjustmentBlue=\"-20\"",
        "crs:IncrementalTemperature=\"+12\"",
        "xmp:Rating=\"-1\"",
    ] {
        assert!(xmp.contains(want), "missing {want} in\n{xmp}");
    }
}

#[test]
fn a_photo_that_cant_export_is_reported_and_the_rest_still_go() {
    let l = library("2026-10-18_Tahoe");
    std::fs::rename(l.src.join("DSC01.JPG"), l.tmp.path().join("moved.JPG")).unwrap();
    let out = l.tmp.path().join("out");
    let r = json1(
        &l.tools,
        "export_photos",
        json!({ "photo_ids": l.ids, "folder": out, "long_edge": 64, "shoot_folder": false }),
    );
    assert_eq!(paths(&r).len(), 2);
    assert_eq!(r["failed"][0]["photo_id"], l.ids[1]);
    assert!(r["failed"][0]["error"]
        .as_str()
        .unwrap()
        .contains("not reachable"));
    assert_eq!(
        names(&out).len(),
        2,
        "no empty placeholder for the failed one"
    );
}

/// Lightroom's Image Sizing and Output sharpening: a short edge or megapixels on the
/// cropped Photo, never an upscale, and screen sharpening that adds edge contrast.
#[test]
fn short_edge_megapixels_and_output_sharpening() {
    let l = library("Sizes");
    let id = l.ids[0];
    let out = l.tmp.path().join("Exports");
    let export = |args: Value| {
        let mut a =
            json!({ "photo_ids": [id], "folder": out, "shoot_folder": false, "quality": 95 });
        a.as_object_mut()
            .unwrap()
            .extend(args.as_object().unwrap().clone());
        let r = json1(&l.tools, "export_photos", a);
        assert_eq!(r["failed"], json!([]), "{r}");
        let e = &r["exported"][0];
        (
            e["width"].as_u64().unwrap(),
            e["height"].as_u64().unwrap(),
            PathBuf::from(e["path"].as_str().unwrap()),
        )
    };
    let (w, h, _) = export(json!({}));
    let (sw, sh, _) = export(json!({ "short_edge": 120 }));
    assert_eq!(sw.min(sh), 120, "short edge {sw}x{sh} of {w}x{h}");
    let (mw, mh, _) = export(json!({ "megapixels": 0.02 }));
    assert!((mw * mh).abs_diff(20_000) < 600, "megapixels {mw}x{mh}");
    let (uw, uh, _) = export(json!({ "short_edge": 10_000 }));
    assert_eq!((uw, uh), (w, h), "never upscales");
    let (lw, lh, _) = export(json!({ "long_edge": 7680 }));
    assert_eq!(
        (lw, lh),
        (w, h),
        "8K long edge on a smaller Photo is full size"
    );

    // Sharpening adds detail: more difference between neighbouring pixels.
    let energy = |p: &Path| {
        let img = image::open(p).unwrap().to_luma8();
        let (w, h) = img.dimensions();
        let mut e = 0u64;
        for y in 0..h {
            for x in 1..w {
                e += (img.get_pixel(x, y)[0] as i64 - img.get_pixel(x - 1, y)[0] as i64)
                    .unsigned_abs();
            }
        }
        e
    };
    let (_, _, plain) = export(json!({ "long_edge": 160 }));
    let (_, _, sharp) = export(json!({ "long_edge": 160, "sharpen": "high" }));
    assert!(
        energy(&sharp) > energy(&plain) * 105 / 100,
        "{} vs {}",
        energy(&sharp),
        energy(&plain)
    );
}

/// Lightroom's Long Edge is the delivered file's, so a cropped, straightened or rotated
/// Photo exported at 200 px comes out 200 px on its long edge, not shrunk by the crop.
#[test]
fn a_cropped_photo_exports_at_the_size_asked() {
    let l = library("Cropped");
    let id = l.ids[0];
    let out = l.tmp.path().join("Exports");
    for (i, set) in [
        json!({ "crop.w": 0.5, "crop.x": 0.25 }),
        json!({ "crop.h": 0.4, "crop.y": 0.3 }),
        json!({ "crop.w": 0.6, "crop.h": 0.7, "crop.angle": 8.0 }),
        json!({ "crop.w": 0.5, "crop.turns": 1 }),
    ]
    .into_iter()
    .enumerate()
    {
        // Every crop field each time, so one case doesn't carry into the next.
        let mut all = json!({ "crop.x": 0.0, "crop.y": 0.0, "crop.w": 1.0, "crop.h": 1.0,
            "crop.angle": 0.0, "crop.turns": 0 });
        all.as_object_mut()
            .unwrap()
            .extend(set.as_object().unwrap().clone());
        json1(
            &l.tools,
            "edit_recipe",
            json!({ "photo_ids": [id], "set": all }),
        );
        let r = json1(
            &l.tools,
            "export_photos",
            json!({ "photo_ids": [id], "folder": out.join(i.to_string()), "long_edge": 100 }),
        );
        assert_eq!(r["failed"], json!([]), "{r}");
        let e = &r["exported"][0];
        let (w, h) = (e["width"].as_u64().unwrap(), e["height"].as_u64().unwrap());
        assert_eq!(w.max(h), 100, "crop {set}: exported {w}x{h}");
    }
}

#[test]
fn heic_is_named_heic_or_says_it_needs_a_mac() {
    let l = library("Heic");
    let out = l.tmp.path().join("Exports");
    let r = json1(
        &l.tools,
        "export_photos",
        json!({ "photo_ids": [l.ids[0]], "folder": out, "format": "heic", "long_edge": 160 }),
    );
    if cfg!(target_os = "macos") {
        assert_eq!(r["failed"], json!([]), "{r}");
        let p = PathBuf::from(r["exported"][0]["path"].as_str().unwrap());
        assert_eq!(p.extension().unwrap(), "heic");
        let head = std::fs::read(&p).unwrap();
        assert_eq!(&head[4..8], b"ftyp", "an ISO media file");
    } else {
        let err = r["failed"][0]["error"].as_str().unwrap();
        assert!(err.contains("macOS"), "{err}");
        let left: Vec<String> = std::fs::read_dir(&out)
            .map(|d| {
                d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            left.iter().all(|n| !n.ends_with(".heic")),
            "no half-made file: {left:?}"
        );
    }
}

#[test]
fn display_p3_embeds_the_profile_and_reencodes_colour() {
    let l = library("Wide");
    let out = l.tmp.path().join("Exports");
    let export = |space: &str| {
        let r = json1(
            &l.tools,
            "export_photos",
            json!({ "photo_ids": [l.ids[0]], "folder": out.join(space), "long_edge": 160,
                    "shoot_folder": false, "color_space": space }),
        );
        std::fs::read(&paths(&r)[0]).unwrap()
    };
    let srgb = export("srgb");
    let p3 = export("display_p3");
    let has_icc = |b: &[u8]| b.windows(12).any(|w| w == b"ICC_PROFILE\0");
    assert!(!has_icc(&srgb), "sRGB files carry no profile");
    assert!(has_icc(&p3), "Display P3 files carry their profile");
    let at = p3.windows(12).position(|w| w == b"ICC_PROFILE\0").unwrap() + 14;
    let icc = &p3[at..];
    let size = u32::from_be_bytes(icc[..4].try_into().unwrap()) as usize;
    assert_eq!(&icc[36..40], b"acsp");
    assert_eq!(icc[..size], argus_engine::icc::display_p3()[..]);
    // The same colours in wider primaries: P3 numbers are less saturated than sRGB's.
    let spread = |b: &[u8]| {
        let img = image::load_from_memory(b).unwrap().to_rgb8();
        img.pixels()
            .map(|p| (p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2])) as u64)
            .sum::<u64>()
    };
    assert!(
        spread(&p3) < spread(&srgb),
        "{} vs {}",
        spread(&p3),
        spread(&srgb)
    );
    // The EXIF still reads with the profile in front of it.
    let e = exif::Reader::new()
        .read_from_container(&mut std::io::Cursor::new(&p3))
        .unwrap();
    assert!(e.get_field(exif::Tag::Model, exif::In::PRIMARY).is_some());
}

#[test]
fn a_watermark_lands_in_its_corner_and_nowhere_else() {
    let l = library("Marked");
    let out = l.tmp.path().join("Exports");
    let export = |args: Value| {
        let mut a =
            json!({ "photo_ids": [l.ids[0]], "folder": out, "shoot_folder": false, "quality": 95 });
        a.as_object_mut()
            .unwrap()
            .extend(args.as_object().unwrap().clone());
        let r = json1(&l.tools, "export_photos", a);
        assert_eq!(r["failed"], json!([]), "{r}");
        image::open(&paths(&r)[0]).unwrap().to_rgb8()
    };
    let plain = export(json!({}));
    let marked =
        export(json!({ "watermark": { "text": "© Greg Foster", "size": 8, "opacity": 1.0 } }));
    let (w, h) = plain.dimensions();
    // How much each quadrant changed.
    let diff = |x0: u32, y0: u32| {
        let mut d = 0u64;
        for y in y0..y0 + h / 2 {
            for x in x0..x0 + w / 2 {
                let (a, b) = (plain.get_pixel(x, y), marked.get_pixel(x, y));
                d += (0..3)
                    .map(|c| (a[c] as i64 - b[c] as i64).unsigned_abs())
                    .sum::<u64>();
            }
        }
        d / (w as u64 * h as u64 / 4)
    };
    let br = diff(w / 2, h / 2);
    assert!(br > 3, "bottom right changed by {br}");
    for (name, d) in [("top left", diff(0, 0)), ("top right", diff(w / 2, 0))] {
        assert!(d * 4 < br, "{name} changed by {d}, bottom right {br}");
    }
}

#[test]
fn apple_photos_script_quotes_paths_and_albums() {
    let s = argus_engine::export::apple_photos_script(
        &[PathBuf::from("/x/a \"b\".jpg"), PathBuf::from("/x/c.jpg")],
        Some("2026-10-18_Boat-Trip"),
    );
    assert!(
        s.contains(r#"import {POSIX file "/x/a \"b\".jpg", POSIX file "/x/c.jpg"}"#),
        "{s}"
    );
    assert!(
        s.contains(r#"make new album named "2026-10-18_Boat-Trip""#),
        "{s}"
    );
    let none = argus_engine::export::apple_photos_script(&[PathBuf::from("/x/c.jpg")], None);
    assert!(!none.contains("album"), "{none}");
    let l = library("Photos");
    let err = l
        .tools
        .call(
            "add_to_apple_photos",
            json!({ "paths": [l.src.join("DSC00.JPG")] }),
        )
        .unwrap_err()
        .to_string();
    let why = if cfg!(target_os = "macos") {
        "Only the installed Argus"
    } else {
        "needs macOS"
    };
    assert!(err.contains(why), "{err}");
}

#[test]
fn an_export_holds_the_queue_and_learns_once_at_the_end() {
    let l = library("Held");
    let out = l.tmp.path().join("Exports");
    let learn_jobs = || {
        json1(&l.tools, "list_jobs", json!({ "kind": "learn_edits" }))
            .as_array()
            .unwrap()
            .len()
    };
    let export = |extra: Value| {
        let mut a = json!({ "photo_ids": [l.ids[0]], "folder": out, "long_edge": 64 });
        a.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json1(&l.tools, "export_photos", a);
    };
    export(json!({ "learn": false }));
    assert_eq!(learn_jobs(), 0, "no lesson between the Photos of an export");
    // The Library's own root: on macOS the temp dir resolves through /private.
    let root = l.tmp.path().join("library").canonicalize().unwrap();
    assert!(
        argus_engine::compute::exporting(&root),
        "the Queue waits while exporting"
    );
    assert!(!argus_engine::compute::exporting(
        &l.tmp.path().join("other")
    ));
    export(json!({}));
    assert_eq!(learn_jobs(), 1, "one lesson once the export is done");
}

#[test]
fn repeat_export_checks_the_delivered_bytes_and_keeps_sequence_positions() {
    let l = library("Repeat");
    let out = l.tmp.path().join("Exports");
    let opts = json!({"folder":out,"shoot_folder":false,"naming":"sequence","long_edge":160});
    let plan = || {
        json1(
            &l.tools,
            "export_plan",
            json!({"photo_ids":l.ids,"export":opts,"verify":true}),
        )
    };
    let run = |ids: Value, positions: Value| {
        let a = json1(
            &l.tools,
            "start_run",
            json!({"kind":"export","args":{
                "photo_ids":ids, "export":opts,"sequence_ids":positions
            }}),
        );
        json1(&l.tools, "run_export", json!({"run_id":a["run_id"]}))
    };
    let initial = plan();
    assert_eq!(initial["changes"], json!(l.ids));
    #[cfg(unix)]
    assert!(initial["destination_free"].is_number());
    let first = run(json!(l.ids), json!(l.ids));
    assert_eq!(first["files"].as_array().unwrap().len(), 3);
    assert_eq!(plan()["changes"], json!([]));
    let receipts = plan()["receipts"].clone();
    assert_eq!(receipts.as_array().unwrap().len(), 3);
    assert_eq!(receipts[0]["photo_id"], l.ids[0]);
    assert_eq!(receipts[0]["revision"], "0");
    assert_eq!(receipts[0]["digest"].as_str().unwrap().len(), 64);
    let reversed = json1(
        &l.tools,
        "export_plan",
        json!({
            "photo_ids":[l.ids[2],l.ids[1],l.ids[0]],"export":opts,"verify":true
        }),
    );
    assert_eq!(reversed["changes"], json!([l.ids[2], l.ids[0]]));
    let old = Path::new(first["files"][1]["path"].as_str().unwrap());
    let mut other = std::fs::read(old).unwrap();
    other[1] ^= 1;
    std::fs::write(old, &other).unwrap();
    assert_eq!(plan()["changes"], json!([l.ids[1]]));
    let second = run(plan()["changes"].clone(), json!(l.ids));
    assert_eq!(second["files"].as_array().unwrap().len(), 1);
    assert!(
        second["files"][0]["path"]
            .as_str()
            .unwrap()
            .contains("_002-2.jpg"),
        "{second}"
    );
    assert_eq!(std::fs::read(old).unwrap(), other);
    assert_eq!(plan()["changes"], json!([]));
    std::fs::remove_file(first["files"][0]["path"].as_str().unwrap()).unwrap();
    assert_eq!(plan()["changes"], json!([l.ids[0]]));
    json1(
        &l.tools,
        "set_verdict",
        json!({"photo_ids":[l.ids[2]],"verdict":"pick"}),
    );
    assert_eq!(plan()["changes"], json!([l.ids[0], l.ids[2]]));
    let mut changed = opts;
    changed["quality"] = json!(65);
    let all = json1(
        &l.tools,
        "export_plan",
        json!({"photo_ids":l.ids,"export":changed,"verify":true}),
    );
    assert_eq!(all["changes"], json!(l.ids));
    json1(&l.tools, "usage_log", json!({"recording":false}));
    let disabled = json1(
        &l.tools,
        "export_plan",
        json!({
            "photo_ids":l.ids,"export":{"folder":out,"shoot_folder":false,"naming":"sequence","long_edge":160},"verify":true
        }),
    );
    assert_eq!(disabled["recorded"], 0);
    assert_eq!(disabled["changes"], json!(l.ids));
}

#[test]
fn exported_preview_works_offline_only_for_the_rendered_recipe() {
    let l = library("Offline");
    let id = l.ids[0];
    let root = l.tools.library();
    let lib = argus_engine::library::Library::open(root).unwrap();
    let preview = || argus_engine::tools::edited_previews(&lib, &[id], 400).unwrap()[&id].clone();
    let export = json1(
        &l.tools,
        "export_photos",
        json!({"photo_ids":[id],"folder":l.tmp.path().join("delivery")}),
    );
    assert_eq!(export["failed"], json!([]));
    std::fs::remove_dir_all(&l.src).unwrap();
    let rel = preview().expect("a finished preview without the original");
    assert!(rel.contains("-proof-"));
    assert!(image::open(root.join(rel)).is_ok());
    json1(
        &l.tools,
        "edit_recipe",
        json!({"photo_ids":[id],"set":{"exposure":1.0}}),
    );
    assert!(preview().is_none(), "never show an earlier Recipe");
}
