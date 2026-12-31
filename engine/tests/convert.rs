//! Photos edited on the rendering before today's move to it one by one (ADR 0023): the look
//! stays, the old Version stays, and nobody's edit is written over (formal/Convert.tla).

use argus_engine::auto::MEASURE_EDGE;
use argus_engine::library::{Author, ImportOptions, Library, Look, PhotoFilter, PhotoId};
use argus_engine::recipe::Recipe;
use argus_engine::render::render_photo;
use argus_engine::tools::Tools;
use argus_engine::{convert, fit, jobs};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

const LONG: Duration = Duration::from_secs(600);

/// A plain scene: a sky over a warm ground, `gain` bright.
fn write_scene(path: &Path, gain: f32) {
    let (w, h) = (480usize, 320usize);
    let mut data = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let rgb = if v < 0.45 {
                [110.0 + 60.0 * u, 140.0 + 50.0 * u, 200.0]
            } else {
                [60.0 + 120.0 * u, 50.0 + 90.0 * u, 30.0 + 60.0 * v]
            };
            data.extend(rgb.map(|c| (c * gain).clamp(0.0, 255.0) as u8));
        }
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    jpeg_encoder::Encoder::new_file(path, 92)
        .unwrap()
        .encode(&data, w as u16, h as u16, jpeg_encoder::ColorType::Rgb)
        .unwrap();
}

struct Old {
    _tmp: tempfile::TempDir,
    card: PathBuf,
    root: PathBuf,
    ids: Vec<PhotoId>,
}

/// A Library as Argus left it before the new rendering (schema v21) with `n` Photos, edited
/// by `edit`, then opened by this Argus.
fn upgraded(n: usize, edit: impl Fn(&mut Library, &[PhotoId])) -> (Old, Library) {
    let tmp = tempfile::tempdir().unwrap();
    let (card, root) = (tmp.path().join("card"), tmp.path().join("library"));
    for i in 0..n {
        write_scene(&card.join(format!("{i}.jpg")), 1.0 - 0.15 * i as f32);
    }
    let mut lib = Library::open(&root).unwrap();
    let copy = ImportOptions::default();
    lib.import(&card, &copy).unwrap();
    let photos = lib.list_photos(&PhotoFilter::default()).unwrap();
    let ids: Vec<PhotoId> = photos.iter().map(|p| p.id).collect();
    edit(&mut lib, &ids);
    drop(lib);
    let db = rusqlite::Connection::open(root.join("library.db")).unwrap();
    db.pragma_update(None, "user_version", 21).unwrap();
    drop(db);
    let lib = Library::open(&root).unwrap();
    (
        Old {
            _tmp: tmp,
            card,
            root,
            ids,
        },
        lib,
    )
}

fn by_hand() -> Value {
    json!({
        "schema": 1, "look": null, "correction": {},
        "global": { "exposure": 0.4, "contrast": 12, "shadows": 35, "temp": 14, "clarity": 10,
                    "hsl": { "blue": { "sat": -20.0 } } },
        "local": [],
        "crop": { "x": 0.1, "y": 0.0, "w": 0.8, "h": 0.9 },
    })
}

fn person(lib: &mut Library, id: PhotoId, recipe: &Value) {
    lib.write_recipe(id, recipe, Author::Person, None).unwrap();
}

fn mark(v: &Value) -> &Value {
    &v["global"]["process"]
}

fn look(lib: &Library, id: PhotoId, recipe: &Value) -> Vec<[f32; 3]> {
    let photo = lib.find_photo(id).unwrap();
    let r = Recipe::from_value(recipe).unwrap();
    fit::blocks(&render_photo(&photo, &r, Some(MEASURE_EDGE), None).unwrap())
}

fn quiet(_: usize, _: usize) {}

#[test]
fn a_photo_edited_by_hand_moves_and_keeps_its_look_and_its_old_version() {
    let (_l, mut lib) = upgraded(1, |lib, ids| person(lib, ids[0], &by_hand()));
    let id = lib.list_photos(&PhotoFilter::default()).unwrap()[0].id;
    let before = lib.read_recipe(id).unwrap().unwrap();
    assert_eq!(mark(&before.recipe), 1, "the upgrade marked it");
    assert_eq!(lib.to_convert().unwrap(), [id]);

    let report = convert::run(&mut lib, LONG, &quiet).unwrap();
    assert_eq!((report.converted, report.done), (1, true), "{report:?}");
    let versions = lib.versions(id).unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0].recipe, before.recipe, "the old one stays");
    let new = &versions[1];
    assert_eq!(new.author, Author::Person, "it is still the person's edit");
    assert!(mark(&new.recipe).is_null());
    let crop = |v: &Value| Recipe::from_value(v).unwrap().crop;
    assert_eq!(crop(&new.recipe), crop(&before.recipe));
    assert_eq!(new.recipe["global"]["hsl"], before.recipe["global"]["hsl"]);
    assert_eq!(new.recipe["global"]["lensCorrections"], "camera");

    let was = look(&lib, id, &before.recipe);
    let mut unmoved = before.recipe.clone();
    unmoved["global"].as_object_mut().unwrap().remove("process");
    let as_is = fit::distance(&look(&lib, id, &unmoved), &was);
    let now = fit::distance(&look(&lib, id, &new.recipe), &was);
    assert!(
        now < 2.5 && now < as_is / 2.0,
        "moved {now:.2}, its old values as they are {as_is:.2}"
    );

    // Nothing more to do, until the old Version is put back from History: it moves the same.
    assert_eq!(convert::run(&mut lib, LONG, &quiet).unwrap().converted, 0);
    person(&mut lib, id, &before.recipe);
    assert_eq!(convert::run(&mut lib, LONG, &quiet).unwrap().converted, 1);
    assert_eq!(lib.read_recipe(id).unwrap().unwrap().recipe, new.recipe);
}

#[test]
fn the_upgrade_marks_only_what_draws_by_the_rendering_and_auto_photos_get_todays_auto() {
    let (l, mut lib) = upgraded(3, |lib, ids| {
        person(
            lib,
            ids[0],
            &json!({ "global": {}, "crop": { "x": 0.1, "y": 0.1, "w": 0.8, "h": 0.8 } }),
        );
        let batch = lib.begin_batch(Author::Ai, "Auto on 3 Photos").unwrap();
        let auto = json!({ "global": { "exposure": 0.9, "highlights": -20, "clarity": 8 } });
        lib.write_recipe(ids[1], &auto, Author::Ai, Some(batch))
            .unwrap();
    });
    let recipe = |lib: &Library, i: usize| lib.read_recipe(l.ids[i]).unwrap().map(|v| v.recipe);
    assert!(mark(&recipe(&lib, 0).unwrap()).is_null(), "only cropped");
    assert_eq!(lib.to_convert().unwrap(), [l.ids[1]]);

    assert_eq!(convert::run(&mut lib, LONG, &quiet).unwrap().converted, 1);
    let new = lib.read_recipe(l.ids[1]).unwrap().unwrap();
    let tools = Tools::new(l.root.clone());
    let args = json!({ "photo_ids": [l.ids[1]] });
    tools.call("auto_edit", args).unwrap();
    let auto = lib.read_recipe(l.ids[1]).unwrap().unwrap();
    assert_eq!(new.recipe["global"], auto.recipe["global"]);
    assert_eq!(new.recipe["global"]["clarity"], 8.0, "the rest is kept");
    assert!(recipe(&lib, 2).is_none(), "never edited, nothing to move");
}

#[test]
fn an_edit_made_meanwhile_wins_and_a_photo_whose_original_is_away_waits() {
    let (l, mut lib) = upgraded(2, |lib, ids| {
        ids.iter().for_each(|&id| person(lib, id, &by_hand()));
    });
    let [a, b] = l.ids[..] else { unreachable!() };
    // The job read Version 1 of `a`, then the person moved a slider.
    let mut theirs = lib.read_recipe(a).unwrap().unwrap().recipe;
    theirs["global"]["exposure"] = json!(1.2);
    person(&mut lib, a, &theirs);
    let late = Recipe::default();
    assert!(!lib.save_converted(a, 1, &late).unwrap());
    assert_eq!(lib.read_recipe(a).unwrap().unwrap().recipe, theirs);
    assert_eq!(lib.versions(a).unwrap().len(), 2);

    // `b` is on a drive that isn't plugged in.
    let original = PathBuf::from(&lib.find_photo(b).unwrap().path);
    let away = l.card.join("away.jpg");
    std::fs::rename(&original, &away).unwrap();
    assert_eq!(
        lib.to_convert().unwrap(),
        [a],
        "from their edit, not over it"
    );
    assert_eq!(convert::run(&mut lib, LONG, &quiet).unwrap().converted, 1);
    assert!(!jobs::queue_due_conversion(&mut lib).unwrap());
    std::fs::rename(&away, &original).unwrap();
    // The one on screen waits too, until another is.
    lib.set_setting("focused_photo", &json!(b)).unwrap();
    assert!(lib.to_convert().unwrap().is_empty());
    lib.set_setting("focused_photo", &json!(a)).unwrap();
    assert!(jobs::queue_due_conversion(&mut lib).unwrap());
    assert_eq!(lib.to_convert().unwrap(), [b]);
}

#[test]
fn a_photo_that_follows_an_old_look_moves_too_and_takes_the_look_with_it() {
    let (l, mut lib) = upgraded(1, |lib, ids| {
        let look = Look {
            id: "warm".into(),
            name: "Warm".into(),
            adjust: Recipe::from_value(&by_hand()).unwrap().global,
        };
        let shoot = lib.find_photo(ids[0]).unwrap().shoot_id;
        lib.save_look(shoot, &look, None).unwrap();
        person(lib, ids[0], &json!({ "global": {}, "look": "warm" }));
    });
    let id = l.ids[0];
    let photo = lib.find_photo(id).unwrap();
    let old = lib.current_recipe(id).unwrap();
    let was = lib.with_look(&photo, &old).unwrap().to_value();
    assert_eq!(mark(&was), 1);
    assert!(!lib.finished_on_todays(&photo).unwrap());
    assert_eq!(convert::run(&mut lib, LONG, &quiet).unwrap().converted, 1);
    let new = lib.read_recipe(id).unwrap().unwrap().recipe;
    assert!(new["look"].is_null() && mark(&new).is_null(), "{new}");
    assert!(fit::distance(&look(&lib, id, &new), &look(&lib, id, &was)) < 2.5);

    // It is a conversion, not something the person finished on today's rendering, until they
    // work on it.
    assert!(!lib.finished_on_todays(&photo).unwrap());
    person(&mut lib, id, &new);
    assert!(lib.finished_on_todays(&photo).unwrap());
}

#[test]
fn what_was_logged_and_saved_beside_the_edits_is_carried_over() {
    let preset = json!({
        "id": "yours-mine", "name": "Mine", "group": "Yours", "why": "", "groups": ["wb"],
        "global": { "temp": 20, "exposure": 0.5 },
        "local": [{ "name": "Sky", "mask": { "kind": "sky" }, "adjust": { "temp": -8 } }],
    });
    let plain = json!({ "id": "yours-bw", "name": "B&W", "group": "Yours", "why": "",
                        "groups": ["color"], "global": { "saturation": -100 } });
    let (l, lib) = upgraded(1, |lib, ids| {
        person(lib, ids[0], &by_hand());
        lib.set_setting("presets.yours", &json!([preset, plain]))
            .unwrap();
    });
    let logged = lib.usage_events(Some(l.ids[0])).unwrap();
    let edit = logged.iter().find(|e| e.kind == "recipe").unwrap();
    assert_eq!(mark(&edit.data["recipe"]), 1);
    let yours = argus_engine::presets::yours(&lib).unwrap();
    assert_eq!(yours.len(), 2, "each still reads as a Preset");
    assert_eq!(
        yours[0].global,
        Some(json!({ "temp": 10.0, "exposure": 0.5 }))
    );
    assert_eq!(yours[0].local[0].adjust, json!({ "temp": -4.0 }));
    assert_eq!(yours[1].global, Some(json!({ "saturation": -100 })));
}
