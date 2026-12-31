//! Renaming a Shoot through the tool layer: the name follows the naming rules, a copied
//! Shoot's originals folder moves with it, and every Photo still finds its original.

use argus_engine::commands::dispatch;
use argus_engine::library::{ImportOptions, Library, PhotoFilter};
use argus_engine::tools::Tools;
use serde_json::{json, Value};
use std::path::Path;

fn write_jpeg(path: &Path, seed: u8) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let data: Vec<u8> = (0..64 * 48 * 3)
        .map(|i| (i as u8).wrapping_mul(seed))
        .collect();
    jpeg_encoder::Encoder::new_file(path, 90)
        .unwrap()
        .encode(&data, 64, 48, jpeg_encoder::ColorType::Rgb)
        .unwrap();
}

fn import(lib: &mut Library, dir: &Path, name: &str, seeds: &[u8], copy: bool) -> i64 {
    let src = dir.join(format!("card-{name}"));
    for s in seeds {
        write_jpeg(&src.join(format!("DSC{s:05}.JPG")), *s);
    }
    let report = lib
        .import(
            &src,
            &ImportOptions {
                shoot_name: Some(name.into()),
                copy,
                ..Default::default()
            },
        )
        .unwrap();
    report.shoot_id.unwrap()
}

fn rename(tools: &Tools, shoot: i64, name: &str) -> Value {
    let parts = tools
        .call("rename_shoot", json!({ "shoot_id": shoot, "name": name }))
        .unwrap();
    match &parts[0] {
        argus_engine::tools::Part::Json(v) => v.clone(),
        _ => panic!("rename_shoot answers JSON"),
    }
}

fn paths(lib: &Library, shoot: i64) -> Vec<String> {
    lib.list_photos(&PhotoFilter {
        shoot: Some(shoot),
        verdict: None,
    })
    .unwrap()
    .into_iter()
    .map(|p| p.path)
    .collect()
}

#[test]
fn renaming_a_copied_shoot_moves_its_folder_and_keeps_its_date() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Library");
    let mut lib = Library::open(&root).unwrap();
    let shoot = import(&mut lib, dir.path(), "2026-10-10", &[3, 5], true);
    let before = paths(&lib, shoot);
    assert!(
        before.iter().all(|p| p.contains("/originals/2026-10-10/")),
        "{before:?}"
    );
    drop(lib);

    let tools = Tools::new(&root);
    let r = rename(&tools, shoot, "Boat tour");
    assert_eq!(r["name"], "2026-10-10_Boat-tour");
    assert_eq!(r["originals"], "originals/2026-10-10_Boat-tour");
    assert!(!root.join("originals/2026-10-10").exists());

    let lib = Library::open(&root).unwrap();
    let after = paths(&lib, shoot);
    assert_eq!(after.len(), 2);
    for p in &after {
        assert!(p.contains("/originals/2026-10-10_Boat-tour/"), "{p}");
        assert!(Path::new(p).is_file(), "{p} is missing");
    }
    assert_eq!(lib.shoots().unwrap()[0].name, "2026-10-10_Boat-tour");
    assert!(lib.missing_originals().unwrap().is_empty());

    // A name typed with its own date moves the Shoot to that date; a case-only change
    // renames in place rather than to `-2`.
    let r = rename(&tools, shoot, "2026-10-11 Boat Tour");
    assert_eq!(r["name"], "2026-10-11_Boat-Tour");
    let r = rename(&tools, shoot, "2026-10-11_boat-tour");
    assert_eq!(r["originals"], "originals/2026-10-11_boat-tour");
}

#[test]
fn rename_avoids_a_taken_folder_and_leaves_in_place_originals_alone() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Library");
    let mut lib = Library::open(&root).unwrap();
    let a = import(&mut lib, dir.path(), "2026-10-10_Lake", &[3], true);
    let b = import(&mut lib, dir.path(), "2026-10-10_Hike", &[5], true);
    let c = import(&mut lib, dir.path(), "2026-10-10_Town", &[7], false);
    let in_place = paths(&lib, c);
    drop(lib);

    let tools = Tools::new(&root);
    let r = rename(&tools, b, "Lake");
    assert_eq!(r["name"], "2026-10-10_Lake");
    assert_eq!(r["originals"], "originals/2026-10-10_Lake-2");

    let r = rename(&tools, c, "Old town");
    assert_eq!(r["originals"], Value::Null);
    let lib = Library::open(&root).unwrap();
    assert_eq!(paths(&lib, c), in_place);
    assert!(paths(&lib, a).iter().all(|p| Path::new(p).is_file()));
    assert!(paths(&lib, b)
        .iter()
        .all(|p| p.contains("_Lake-2/") && Path::new(p).is_file()));

    let err = tools
        .call("rename_shoot", json!({ "shoot_id": a, "name": "  " }))
        .unwrap_err();
    assert!(err.0.contains("needs a name"), "{}", err.0);
}

#[test]
fn reveal_and_suggest_name_work_on_a_shoot_through_commands() {
    use argus_engine::commands::dispatch;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Library");
    let mut lib = Library::open(&root).unwrap();
    let shoot = import(&mut lib, dir.path(), "2026-10-10", &[3, 5], true);
    let photo = lib
        .list_photos(&PhotoFilter {
            shoot: Some(shoot),
            verdict: None,
        })
        .unwrap()[0]
        .clone();
    drop(lib);
    let tools = Tools::new(&root);

    let _env = crate::env_lock();
    std::env::set_var("ARGUS_NO_REVEAL", "1");
    let r = dispatch(&tools, "reveal", json!({ "shoot_id": shoot })).unwrap();
    assert!(
        r["path"]
            .as_str()
            .unwrap()
            .ends_with("originals/2026-10-10"),
        "{r}"
    );
    assert_eq!(r["shown"], false);
    let r = dispatch(&tools, "reveal", json!({ "photo_id": photo.id })).unwrap();
    assert_eq!(r["path"], photo.path.as_str());

    // Not the Ollama provider, so it falls back to the Shoot's own date without a model.
    let r = dispatch(
        &tools,
        "suggest_name",
        json!({ "shoot_id": shoot, "provider": "claude-code" }),
    )
    .unwrap();
    assert_eq!(r["by"], "date");
    assert!(r["name"].as_str().unwrap().starts_with("20"), "{r}");
}

fn call(tools: &Tools, name: &str, args: Value) -> Value {
    match &tools.call(name, args).unwrap()[0] {
        argus_engine::tools::Part::Json(v) => v.clone(),
        _ => panic!("{name} answers JSON"),
    }
}

fn ids(lib: &Library, shoot: i64) -> Vec<i64> {
    lib.list_photos(&PhotoFilter {
        shoot: Some(shoot),
        verdict: None,
    })
    .unwrap()
    .into_iter()
    .map(|p| p.id)
    .collect()
}

#[test]
fn moving_photos_takes_their_originals_along_and_removes_an_emptied_shoot() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Library");
    let mut lib = Library::open(&root).unwrap();
    let walk = import(&mut lib, dir.path(), "2026-10-25_Walk", &[3, 5, 7], true);
    let beach = import(&mut lib, dir.path(), "2026-10-25_Beach", &[9], true);
    let stray = ids(&lib, beach);
    drop(lib);
    let tools = Tools::new(&root);

    // The Beach's one frame belongs with the Walk.
    let r = call(
        &tools,
        "move_photos",
        json!({ "photo_ids": stray, "shoot_id": walk }),
    );
    assert_eq!(r["moved"], 1);
    assert_eq!(r["removed_shoots"], json!([beach]));
    let lib = Library::open(&root).unwrap();
    assert_eq!(ids(&lib, walk).len(), 4);
    assert_eq!(lib.shoots().unwrap().len(), 1);
    for p in paths(&lib, walk) {
        assert!(p.contains("/originals/2026-10-25_Walk/"), "{p}");
        assert!(Path::new(&p).is_file(), "{p} is missing");
    }
    assert!(!root.join("originals/2026-10-25_Beach").exists());
    assert!(lib.missing_originals().unwrap().is_empty());
}

#[test]
fn splitting_a_shoot_moves_the_rest_into_a_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Library");
    let mut lib = Library::open(&root).unwrap();
    let day = import(&mut lib, dir.path(), "2026-10-25_Day", &[3, 5, 7, 9], true);
    let later = ids(&lib, day)[2..].to_vec();
    drop(lib);
    let tools = Tools::new(&root);

    let r = call(
        &tools,
        "move_photos",
        json!({ "photo_ids": later, "new_shoot_name": "Dinner" }),
    );
    let new = r["shoot_id"].as_i64().unwrap();
    assert!(r["name"].as_str().unwrap().ends_with("_Dinner"), "{r}");
    assert_eq!(r["removed_shoots"], json!([]));
    let lib = Library::open(&root).unwrap();
    assert_eq!(ids(&lib, day).len(), 2);
    assert_eq!(ids(&lib, new), later);
    for p in paths(&lib, new) {
        assert!(p.contains("_Dinner/"), "{p}");
        assert!(Path::new(&p).is_file(), "{p} is missing");
    }
    assert!(lib.missing_originals().unwrap().is_empty());

    let err = tools
        .call(
            "move_photos",
            json!({ "photo_ids": later, "shoot_id": day, "new_shoot_name": "x" }),
        )
        .unwrap_err();
    assert!(err.0.contains("not both"), "{}", err.0);
}

#[test]
fn scanning_a_card_proposes_a_shoot_per_outing() {
    use std::time::{Duration, SystemTime};
    let dir = tempfile::tempdir().unwrap();
    let card = dir.path().join("card/DCIM");
    // No EXIF, so capture time is the file's time: a morning, then three hours later.
    let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_793_000_000);
    for (i, mins) in [0u64, 10, 20, 200, 210, 220].iter().enumerate() {
        let p = card.join(format!("DSC{:05}.JPG", i + 1));
        write_jpeg(&p, i as u8 + 3);
        std::fs::File::options()
            .write(true)
            .open(&p)
            .unwrap()
            .set_modified(t0 + Duration::from_secs(mins * 60))
            .unwrap();
    }
    let root = dir.path().join("Library");
    Library::open(&root).unwrap();
    let tools = Tools::new(&root);
    let scan = call(&tools, "scan_folder", json!({ "folder": card }));
    let shoots = scan["shoots"].as_array().unwrap();
    assert_eq!(shoots.len(), 2, "{scan}");
    assert_eq!(shoots[0]["photos"], json!([0, 1, 2]));
    assert_eq!(shoots[1]["photos"], json!([3, 4, 5]));
    assert_eq!(shoots[1]["gap_before_minutes"], 180.0);
    assert_ne!(shoots[0]["name"], shoots[1]["name"]);
}

/// Everything a Photo carries that a merge must keep, and what it renders with.
fn snapshot(lib: &Library, id: i64) -> Value {
    let p = lib.find_photo(id).unwrap();
    let recipe = lib.current_recipe(id).unwrap();
    let shown = lib.with_look(&p, &recipe).unwrap();
    json!({
        "path": p.path, "verdict": p.verdict, "stars": p.stars, "stack": p.stack.is_some(),
        "tags": lib.tags(&[id]).unwrap(),
        "versions": lib.versions(id).unwrap().len(),
        "renders": serde_json::to_value(&shown.global).unwrap(),
    })
}

#[test]
fn merging_shoots_keeps_every_photo_flag_edit_keyword_and_look() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Library");
    let mut lib = Library::open(&root).unwrap();
    let walk = import(&mut lib, dir.path(), "2026-10-25_Walk", &[3, 5, 7], true);
    let beach = import(
        &mut lib,
        dir.path(),
        "2026-10-26_Beach",
        &[9, 11, 13],
        false,
    );
    let pier = import(&mut lib, dir.path(), "2026-10-26_Pier", &[15], true);
    let (w, b) = (ids(&lib, walk), ids(&lib, beach));
    lib.replace_stacks(beach, &[vec![b[0], b[1]]]).unwrap();
    lib.replace_best_photos(walk, &[w[1], w[0]]).unwrap();
    lib.replace_best_photos(beach, &[b[2]]).unwrap();
    lib.set_setting(&format!("shoot_look_locked:{beach}"), &json!(true))
        .unwrap();
    drop(lib);
    let tools = Tools::new(&root);

    // Both Shoots have a "Warm film" Look, with different sliders.
    for (shoot, photos, ev) in [(walk, &w, 0.3), (beach, &b, -0.4)] {
        call(
            &tools,
            "set_look",
            json!({ "shoot_id": shoot, "name": "Warm film", "set": { "exposure": ev }, "photo_ids": photos }),
        );
    }
    call(
        &tools,
        "edit_recipe",
        json!({ "photo_ids": [b[1]], "set": { "temp": 12 } }),
    );
    call(
        &tools,
        "set_verdict",
        json!({ "photo_ids": [b[0], w[2]], "verdict": "pick", "as": "person" }),
    );
    call(
        &tools,
        "set_keywords",
        json!({ "photo_ids": [b[2]], "add": ["Places|Beach"] }),
    );
    // A Photo removed from the Beach earlier must still come back after the merge.
    let gone = b[2];
    dispatch(&tools, "remove_photos", json!({ "photo_ids": [gone] })).unwrap();
    dispatch(&tools, "restore_removed", Value::Null).unwrap();
    dispatch(&tools, "remove_photos", json!({ "photo_ids": [b[1]] })).unwrap();

    let lib = Library::open(&root).unwrap();
    let all: Vec<i64> = [&w[..], &[b[0], b[2]], &ids(&lib, pier)[..]].concat();
    let before: Vec<Value> = all.iter().map(|&id| snapshot(&lib, id)).collect();
    let look_rows = |lib: &Library| -> usize {
        [walk, beach, pier]
            .iter()
            .map(|&s| lib.looks(s).unwrap().len())
            .sum()
    };
    let looks_before = look_rows(&lib);
    drop(lib);

    let r = call(
        &tools,
        "merge_shoots",
        json!({ "shoot_id": walk, "shoot_ids": [beach, pier], "name": "Coast" }),
    );
    assert_eq!(r["merged_shoots"], json!([beach, pier]));
    assert_eq!(r["photos"], 6, "{r}");
    assert!(r["name"].as_str().unwrap().ends_with("_Coast"), "{r}");
    assert_eq!(
        r["renamed_looks"],
        json!([["warm-film", "warm-film-2"]]),
        "{r}"
    );

    let lib = Library::open(&root).unwrap();
    assert_eq!(lib.shoots().unwrap().len(), 1);
    let mut got = ids(&lib, walk);
    let mut want = all.clone();
    got.sort();
    want.sort();
    assert_eq!(got, want);
    // Nothing a Photo carries changed, and each renders exactly as before.
    for (&id, b4) in all.iter().zip(&before) {
        assert_eq!(&snapshot(&lib, id), b4, "Photo {id}");
    }
    assert_eq!(look_rows(&lib), looks_before);
    let names: Vec<String> = lib
        .looks(walk)
        .unwrap()
        .into_iter()
        .map(|l| l.name)
        .collect();
    assert_eq!(names, ["Warm film", "Warm film (Beach)"]);
    // Best Photos are one ranking; the Stack stayed whole; the lock carried over.
    let best: Vec<(i64, i64)> = lib
        .best_photos(walk)
        .unwrap()
        .iter()
        .map(|b| (b.photo_id, b.rank))
        .collect();
    assert_eq!(best, [(w[1], 1), (b[2], 2), (w[0], 3)]);
    assert_eq!(
        lib.setting(&format!("shoot_look_locked:{walk}")).unwrap(),
        Some(json!(true))
    );
    assert!(lib.missing_originals().unwrap().is_empty());
    drop(lib);

    // The Photo removed before the merge comes back into the merged Shoot.
    dispatch(&tools, "restore_removed", Value::Null).unwrap();
    let lib = Library::open(&root).unwrap();
    assert!(ids(&lib, walk).contains(&b[1]));
    assert_eq!(
        lib.current_recipe(b[1]).unwrap().look.as_deref(),
        Some("warm-film-2")
    );
    drop(lib);

    let err = tools
        .call(
            "merge_shoots",
            json!({ "shoot_id": walk, "shoot_ids": [walk] }),
        )
        .unwrap_err();
    assert!(err.0.contains("at least one other"), "{}", err.0);
    let err = tools
        .call(
            "merge_shoots",
            json!({ "shoot_id": walk, "shoot_ids": [beach] }),
        )
        .unwrap_err();
    assert!(err.0.contains("no longer in the Library"), "{}", err.0);
}

/// An Import paused part way (a quit, a closed lid, its card gone) resumes into its Shoot.
/// Combined into another Shoot meanwhile, it must carry on there, in its own copy folder
/// (where its half-copied files wait to be adopted), not start a new Shoot (2026-11-30
/// stress test: the rest came in as "<card>-2", with 4 copied files left behind).
#[test]
fn an_import_paused_in_a_combined_shoot_resumes_into_the_combined_one() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Library");
    let mut lib = Library::open(&root).unwrap();
    let walk = import(&mut lib, dir.path(), "2026-10-25_Walk", &[3, 5], true);
    let card = import(&mut lib, dir.path(), "2026-10-26_Card", &[9], true);
    let tool = json!({ "folder": "/Volumes/CARD", "copy": true });
    let paused = lib
        .start_run(
            "import",
            "Importing CARD",
            &json!({ "tool": tool, "shoot_id": card, "copy_dir": "originals/2026-10-26_Card" }),
            0,
        )
        .unwrap();
    // An "Add to Shoot" Import names its Shoot in the request too.
    let added = lib
        .start_run(
            "import",
            "Importing CARD",
            &json!({ "tool": { "folder": "/Volumes/CARD", "shoot_id": card }, "shoot_id": card }),
            0,
        )
        .unwrap();
    drop(lib);
    let tools = Tools::new(&root);
    call(
        &tools,
        "merge_shoots",
        json!({ "shoot_id": walk, "shoot_ids": [card] }),
    );
    let lib = Library::open(&root).unwrap();
    let args = lib.run(paused).unwrap().args;
    assert_eq!(args["shoot_id"], json!(walk), "{args}");
    assert_eq!(args["copy_dir"], json!("originals/2026-10-26_Card"));
    assert_eq!(args["tool"], tool);
    let args = lib.run(added).unwrap().args;
    assert_eq!(args["shoot_id"], json!(walk), "{args}");
    assert_eq!(args["tool"]["shoot_id"], json!(walk), "{args}");
}

/// A Shoot combined right after its Import still gets its own previews and Facts: the
/// Import's queued work follows its Photos into the merged Shoot instead of being dropped
/// (2026-11-30 stress test: they kept the camera's previews and no Facts for good).
#[test]
fn work_queued_for_a_combined_shoot_follows_its_photos() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Library");
    let mut lib = Library::open(&root).unwrap();
    let walk = import(&mut lib, dir.path(), "2026-10-25_Walk", &[3, 5], true);
    let card = import(&mut lib, dir.path(), "2026-10-26_Card", &[9], true);
    for kind in ["render_previews", "analyze", "cull_shoot"] {
        argus_engine::jobs::enqueue(&mut lib, kind, &json!({ "shoot_id": card }), None, None)
            .unwrap();
    }
    drop(lib);
    let tools = Tools::new(&root);
    call(
        &tools,
        "merge_shoots",
        json!({ "shoot_id": walk, "shoot_ids": [card] }),
    );
    let lib = Library::open(&root).unwrap();
    let queued: Vec<(String, Value)> = lib
        .jobs(Some(argus_engine::library::JobStatus::Queued), None, 100)
        .unwrap()
        .into_iter()
        .map(|j| (j.kind, j.args["shoot_id"].clone()))
        .collect();
    for kind in ["render_previews", "analyze"] {
        assert!(
            queued.contains(&(kind.to_string(), json!(walk))),
            "{kind} not queued for the merged Shoot: {queued:?}"
        );
    }
    // A whole-Shoot cull is the person's call on the merged Shoot, not carried over.
    assert!(!queued.iter().any(|(k, _)| k == "cull_shoot"), "{queued:?}");
    assert!(!queued.iter().any(|(_, s)| s == &json!(card)), "{queued:?}");
}

/// Photos moved out of a Shoot whose previews and Facts are still queued get them in
/// their new Shoot: the queued work for the old one no longer covers them.
#[test]
fn work_queued_for_moved_photos_follows_them() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Library");
    let mut lib = Library::open(&root).unwrap();
    let walk = import(&mut lib, dir.path(), "2026-10-25_Walk", &[3, 5], true);
    let card = import(&mut lib, dir.path(), "2026-10-26_Card", &[9, 11], true);
    for kind in ["render_previews", "analyze"] {
        argus_engine::jobs::enqueue(&mut lib, kind, &json!({ "shoot_id": card }), None, None)
            .unwrap();
    }
    let moved = ids(&lib, card)[0];
    drop(lib);
    let tools = Tools::new(&root);
    call(
        &tools,
        "move_photos",
        json!({ "photo_ids": [moved], "shoot_id": walk }),
    );
    let lib = Library::open(&root).unwrap();
    let queued: Vec<(String, Value)> = lib
        .jobs(Some(argus_engine::library::JobStatus::Queued), None, 100)
        .unwrap()
        .into_iter()
        .map(|j| (j.kind, j.args["shoot_id"].clone()))
        .collect();
    for kind in ["render_previews", "analyze"] {
        for shoot in [walk, card] {
            assert!(
                queued.contains(&(kind.to_string(), json!(shoot))),
                "{kind} not queued for Shoot {shoot}: {queued:?}"
            );
        }
    }
}

/// A Shoot of `n` distinct small JPEGs (`first` makes them differ from other Shoots').
fn import_n(lib: &mut Library, dir: &Path, name: &str, first: u32, n: u32) -> i64 {
    let src = dir.join(format!("card-{name}-{first}"));
    for k in first..first + n {
        let path = src.join(format!("DSC{k:05}.JPG"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let data: Vec<u8> = (0..32u32 * 24 * 3)
            .map(|i| (i.wrapping_mul(k + 3) ^ (k >> 8)) as u8)
            .collect();
        jpeg_encoder::Encoder::new_file(&path, 90)
            .unwrap()
            .encode(&data, 32, 24, jpeg_encoder::ColorType::Rgb)
            .unwrap();
    }
    let report = lib
        .import(
            &src,
            &ImportOptions {
                shoot_name: Some(name.into()),
                copy: true,
                ..Default::default()
            },
        )
        .unwrap();
    report.shoot_id.unwrap()
}

#[test]
fn merging_real_sized_shoots_with_the_same_name_is_quick() {
    // Greg's Library on 2026-11-30: Shoots of 4 to 280 Photos, two both named
    // 2026-11-27_Afternoon.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Library");
    let mut lib = Library::open(&root).unwrap();
    let name = "2026-11-27_Afternoon";
    let t0 = std::time::Instant::now();
    let a = import_n(&mut lib, dir.path(), name, 0, 280);
    let imported = t0.elapsed();
    let small: Vec<i64> = (1..=5)
        .map(|k| import_n(&mut lib, dir.path(), name, k * 1000, 4))
        .collect();
    drop(lib);
    let tools = Tools::new(&root);
    // The quickest of five: a busy machine can stop any one merge for longer than the whole
    // Import took (125 ms on 2026-12-31), but a merge that does slow work is slow every time.
    let took = (1..)
        .zip(&small)
        .map(|(k, b)| {
            let t0 = std::time::Instant::now();
            let r = call(
                &tools,
                "merge_shoots",
                json!({ "shoot_id": a, "shoot_ids": [b] }),
            );
            let took = t0.elapsed();
            assert_eq!(r["photos"], 280 + 4 * k, "{r}");
            took
        })
        .min()
        .unwrap();
    eprintln!("imported in {imported:?}, merged in {took:?}");
    assert!(
        took < imported,
        "merging took {took:?} at best, importing 280 Photos {imported:?}"
    );
    let lib = Library::open(&root).unwrap();
    assert_eq!(lib.shoots().unwrap().len(), 1);
    assert!(lib.missing_originals().unwrap().is_empty());
}
