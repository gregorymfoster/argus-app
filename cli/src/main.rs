use argus_engine::ai_apps::{self, AiApp, Places};
use argus_engine::compute::Compute;
use argus_engine::library::{Library, PhotoFilter, Verdict};
use argus_engine::recipe::Recipe;
use argus_engine::tools::Tools;
use argus_engine::{decode, develop, embedded_preview, jpeg_dimensions, DevelopOptions, RgbImage};
mod catalog;
mod edit_fit;
mod find;
mod fit;
mod handover;
mod mcp;
mod serve;
mod slow;
mod speed;

use clap::{Parser, Subcommand};
use std::{
    io::BufWriter,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Instant,
};

#[derive(Parser)]
#[command(
    name = "argus",
    version = argus_engine::VERSION,
    about = "Argus engine CLI: render RAWs and drive a Library headlessly"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List tool names, optionally matching a phrase.
    Tools {
        #[arg(long)]
        query: Option<String>,
    },
    /// Show the full instructions and JSON input schema for one tool.
    Describe { name: String },
    /// Check the Library, build, Queue and unfinished Runs without starting a worker.
    Doctor {
        #[arg(long)]
        library: PathBuf,
        #[arg(long)]
        shoot: Option<i64>,
    },
    /// Propose a straighten and crop for image files (JPEG, PNG) with no Library, one line of
    /// JSON each: the scene-gated turn, the plain line detector's, and the crop rectangle on
    /// the unturned frame. A bench and debug tool (bench/straighten_bench.py, crop_bench.py).
    Frame {
        #[arg(required = true, num_args = 1..)]
        files: Vec<PathBuf>,
        /// Long edge to read at (default 1024).
        #[arg(long, default_value_t = 1024)]
        long_edge: u32,
    },
    /// Decode + develop a RAW to JPEG (q90) or PNG, chosen by the --out extension. Prints one line of JSON timings.
    Render {
        file: PathBuf,
        /// Output path; .jpg/.jpeg -> JPEG q90, .png -> PNG. Default: out/<stem>.jpg
        #[arg(long)]
        out: Option<PathBuf>,
        /// Downsize so the longest edge is at most N pixels.
        #[arg(long)]
        long_edge: Option<usize>,
        /// Recipe JSON file to apply (see engine/src/recipe.rs).
        #[arg(long)]
        recipe: Option<PathBuf>,
        /// Settings on top of --recipe, e.g. `--set exposure=0.3,temp=-10,hsl.blue.sat=-20`.
        #[arg(long, value_delimiter = ',')]
        set: Vec<String>,
    },
    /// Save an undoable batch of slider changes against reviewed Recipe revisions.
    Edit {
        /// JSON revisions from review_selection.
        #[arg(long)]
        expected: String,
        #[arg(long)]
        library: PathBuf,
        /// Photo ids, then setting=value pairs.
        #[arg(required = true, num_args = 1..)]
        args: Vec<String>,
        /// Add the values to the current ones instead of replacing them.
        #[arg(long)]
        relative: bool,
    },
    /// Export Photos into a folder (never overwrites): JPEG or TIFF with their edits, or
    /// `--format original` for the untouched original plus an XMP sidecar for Lightroom.
    Export {
        /// JSON revisions returned by review_selection.
        #[arg(long)]
        expected: String,
        #[arg(required = true)]
        ids: Vec<i64>,
        #[arg(long)]
        library: PathBuf,
        #[arg(long)]
        to: PathBuf,
        /// jpeg (default), tiff or original
        #[arg(long)]
        format: Option<String>,
        #[arg(long)]
        long_edge: Option<usize>,
        #[arg(long)]
        quality: Option<u8>,
        /// shoot (default: 2026-10-18_Boat-Trip_DSC08005), sequence or original
        #[arg(long)]
        naming: Option<String>,
    },
    /// Call any tool-layer tool (as the UI and MCP do), or an app command such as
    /// `suggest_name` (as `argus serve` does), with JSON arguments. Prints JSON
    /// parts; JPEG parts are written to --out (numbered when there are several).
    /// e.g. `argus tool render_photo '{"photo_id":3}' --library L --out out/p3.jpg`
    Tool {
        name: String,
        #[arg(default_value = "{}")]
        args: String,
        #[arg(long)]
        library: PathBuf,
        #[arg(long, default_value = "out/tool.jpg")]
        out: PathBuf,
    },
    /// Extract the camera's largest embedded JPEG unchanged.
    Preview {
        file: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Dev tool for bench/edit_head.py: per-case features, Auto, a fitted Recipe and dE of
    /// given Recipes against the person's own edits (see cli/src/edit_fit.rs).
    EditFit {
        /// Job JSON: {"cases": [{"id", "raw", "target"}], "fit": bool, "recipes": {...}, "save_dir"}
        job: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Dev tool for bench/raw_profile.py: each RAW's small linear copy, upright, as the engine
    /// develops it, one JSON line per file ("rgb" is base64 of little-endian f32).
    RawThumb {
        files: Vec<PathBuf>,
        /// Lens corrections, as a Recipe's `lensCorrections`: camera, on or off.
        #[arg(long, default_value = "camera")]
        lens: String,
    },
    /// Dev tool: fit the default Look to the camera's embedded JPEGs (see cli/src/fit.rs).
    FitLook {
        #[arg(long, default_value = "fixtures/raw")]
        raw_dir: PathBuf,
        #[arg(long, default_value = "out/fit")]
        out_dir: PathBuf,
        /// Skip the search and just evaluate: exposure_ev,shoulder_knee,shadow_lift,contrast,saturation
        #[arg(long, value_delimiter = ',')]
        eval: Option<Vec<f32>>,
    },
    /// Import a folder (recursively) into a Library as one new Shoot. Originals are only read.
    Import {
        folder: PathBuf,
        /// Library folder (created if missing).
        #[arg(long)]
        library: PathBuf,
        /// Shoot name; defaults to the folder's name.
        #[arg(long)]
        shoot: Option<String>,
        /// Preview size; defaults to the Library's Settings.
        #[arg(long)]
        preview_long_edge: Option<usize>,
        /// Copy the originals into the Library (the default for a memory Card).
        #[arg(long)]
        copy: bool,
        /// Read the originals where they are, even from a Card.
        #[arg(long, conflicts_with = "copy")]
        in_place: bool,
        /// Photos decoded at once (caps peak memory; each still develops on every core).
        #[arg(long, default_value_t = 4)]
        max_in_flight: usize,
        /// For RAW+JPEG frames, skip the camera's JPEG (by default it's kept with the RAW).
        #[arg(long)]
        raw_only: bool,
        /// Stop once RAWs show the camera's embedded preview, leaving Argus's own render to
        /// later (`argus previews`). By default Import renders them before it returns.
        #[arg(long)]
        camera_previews: bool,
        /// CPU share for rendering previews: gentle, balanced or full.
        /// Default: $ARGUS_COMPUTE or gentle.
        #[arg(long)]
        compute: Option<Compute>,
    },
    /// Time decode, Import, previews and Edit re-renders on sample RAWs (per Photo, plus an
    /// estimate for a 266-photo card) and compare with bench/speed-baseline.json. Exits 1
    /// on a regression. `just speed` runs it on fixtures/raw and fixtures/raw-a7rv.
    Speed {
        /// Folders of sample .ARW files.
        folders: Vec<PathBuf>,
        #[arg(long, default_value = "bench/speed-baseline.json")]
        baseline: PathBuf,
        /// Record these numbers as this machine's baseline.
        #[arg(long)]
        save: bool,
    },
    /// Time AI Denoise on a RAW without a Library: denoise a centre crop of about `--tiles`
    /// model tiles at full resolution, print seconds per tile and the projected time for the
    /// whole frame as JSON, and write the crop before, at Amount 50 and at 100 to `--out`. `--tiles 0`
    /// denoises the whole frame.
    Denoise {
        file: PathBuf,
        #[arg(long, default_value_t = 48)]
        tiles: usize,
        /// Where the model runs: auto (Core ML on the Mac, else the CPU), cpu or coreml.
        #[arg(long, default_value = "auto")]
        backend: String,
        /// Also run the crop on the CPU, the reference, and report its time and how far the
        /// two results differ (checks the Core ML model on a Mac).
        #[arg(long)]
        compare: bool,
        /// CPU share: gentle, balanced or full. Default: $ARGUS_COMPUTE or gentle.
        #[arg(long)]
        compute: Option<Compute>,
        #[arg(long, default_value = "out/denoise")]
        out: PathBuf,
        /// Only measure the RAW's sensor noise and print the Amount Auto Denoise would set
        /// (at the frame's own exposure), without running the model.
        #[arg(long)]
        noise_only: bool,
        /// Centre of the crop as fractions of the frame before rotation, e.g. `0.46,0.4`
        /// (default the middle).
        #[arg(long)]
        center: Option<String>,
    },
    /// Replace camera previews with Argus's own render (what Import leaves with
    /// --camera-previews, or the app builds in the background). Prints JSON.
    Previews {
        #[arg(long)]
        library: PathBuf,
        #[arg(long)]
        shoot: Option<i64>,
        /// CPU share: gentle, balanced or full. Default: $ARGUS_COMPUTE or gentle.
        #[arg(long)]
        compute: Option<Compute>,
    },
    /// List Shoots, or Photos (as JSON) when --shoot or --verdict is given or with --photos.
    List {
        #[arg(long)]
        library: PathBuf,
        #[arg(long)]
        shoot: Option<i64>,
        /// pick, reject or unflagged
        #[arg(long)]
        verdict: Option<Verdict>,
        #[arg(long)]
        photos: bool,
        /// Only Photos with at least this many stars.
        #[arg(long)]
        min_stars: Option<u8>,
        /// The Shoot's Best Photos, best first (needs --shoot, else the newest Shoot).
        #[arg(long)]
        best: bool,
    },
    /// AI cull a whole Shoot (Shoot context): Verdicts with reasons, star Ratings, Stacks and
    /// the Shoot's Best Photos. Person flags and stars are kept. The Technical check runs from sharpness rules by default (seconds); --check model adds a model's opinion: ollama (default, local), claude-code (your Claude plan), claude-api.
    Cull {
        /// The model for --check model: ollama | claude-code | claude-api (default:
        /// $ARGUS_PROVIDER or ollama); rules is the same as --check rules.
        #[arg(long)]
        provider: Option<String>,
        /// Who looks for technically broken frames: rules (default, from sharpness, seconds)
        /// or model (a second opinion that also catches shut eyes; Qwen takes ~40 min a card).
        /// Default: $ARGUS_CULL_CHECK or rules.
        #[arg(long)]
        check: Option<argus_engine::cull::Check>,
        #[arg(long)]
        library: PathBuf,
        /// Shoot id; defaults to the newest Shoot.
        #[arg(long)]
        shoot: Option<i64>,
        /// How much of the Mac a local model may take: gentle (default, for while you work),
        /// balanced, or full (overnight). Default: $ARGUS_COMPUTE or gentle.
        #[arg(long)]
        compute: Option<Compute>,
    },
    /// Work through the background queue (Suggestions, "apply to the rest", culls) by the
    /// app's rules: on battery, while the Mac runs hot or before overnight, held jobs wait.
    /// With --once, stop when nothing more may run now, else keep watching until stopped.
    /// --drain stops when the queue is empty.
    Work {
        #[arg(long)]
        library: PathBuf,
        #[arg(long)]
        once: bool,
        /// Run every queued job now, ignoring the holds (benches and scripts).
        #[arg(long)]
        drain: bool,
        /// Override the queue's Compute level for this run.
        #[arg(long)]
        compute: Option<Compute>,
    },
    /// Back up the Library's database into its backups/ folder now (the app also makes one
    /// a day), or with --list show the backups there.
    Backup {
        #[arg(long)]
        library: PathBuf,
        #[arg(long)]
        list: bool,
    },
    /// Put a backup (a name from `argus backup --list`) back as the Library's database. The
    /// current state is backed up first, so this can be undone the same way.
    Restore {
        name: String,
        #[arg(long)]
        library: PathBuf,
    },
    /// Serve a Library over HTTP on 127.0.0.1 for the UI in a browser (dev bridge, ADR 0005).
    Serve {
        #[arg(long)]
        library: PathBuf,
        #[arg(long, default_value_t = 7878)]
        port: u16,
    },
    /// Serve the Library's tools over MCP on stdio, for Claude Desktop, Claude Code and other
    /// MCP clients (see docs/mcp.md). Without --library, serves whichever one Argus has open.
    Mcp {
        /// Advertise a small working set with on-demand tool discovery.
        #[arg(long)]
        compact: bool,
        #[arg(long)]
        library: Option<PathBuf>,
    },
    /// Set Argus up in the Claude or ChatGPT app on this Mac, as Settings › AI apps does.
    /// Without an app, show which are set up.
    Connect {
        #[arg(value_parser = ["claude", "chatgpt"])]
        app: Option<String>,
    },
    /// Show or change the Rules AI apps must keep to in this Library, as in Settings › AI apps.
    Rules {
        #[arg(long)]
        library: PathBuf,
        /// Refuse added background blur (Lens Blur).
        #[arg(long, value_parser = on_off, action = clap::ArgAction::Set)]
        no_added_blur: Option<bool>,
        /// Smallest long edge of an exported file, in pixels; 0 for no limit.
        #[arg(long)]
        min_long_edge: Option<usize>,
        /// Save a Draft only after inspect_edit has looked at it.
        #[arg(long, value_parser = on_off, action = clap::ArgAction::Set)]
        inspect_first: Option<bool>,
        /// Refuse to save a Draft that makes someone look cut out of the picture.
        #[arg(long, value_parser = on_off, action = clap::ArgAction::Set)]
        no_cut_outs: Option<bool>,
        /// In a job handed to an AI app, save nothing until you've chosen a style.
        #[arg(long, value_parser = on_off, action = clap::ArgAction::Set)]
        ask_style: Option<bool>,
        /// Keep an AI app's Draft only with a plan: what leads, the light, what goes quiet.
        #[arg(long, value_parser = on_off, action = clap::ArgAction::Set)]
        plan_first: Option<bool>,
        /// In a job handed to an AI app, save more than 5 Photos only after you say yes to finished ones.
        #[arg(long, value_parser = on_off, action = clap::ArgAction::Set)]
        samples_first: Option<bool>,
        /// Keep an AI app's Draft only once a second AI, shown it fresh, said keep.
        #[arg(long, value_parser = on_off, action = clap::ArgAction::Set)]
        fresh_review: Option<bool>,
    },
    /// Set a Verdict (pick, reject, unflagged) on Photos by id, as the AI (or --person).
    Flag {
        verdict: Verdict,
        #[arg(required = true)]
        ids: Vec<i64>,
        #[arg(long)]
        library: PathBuf,
        #[arg(long)]
        reason: Option<String>,
        /// Keep accepting the old spelling. AI authorship is the default.
        #[arg(long, hide = true, conflicts_with = "person")]
        ai: bool,
        /// Record a choice you made yourself.
        #[arg(long)]
        person: bool,
    },
    /// Set a star Rating (0-5, Lightroom stars; 0 clears it) on Photos.
    Rate {
        stars: u8,
        #[arg(required = true)]
        ids: Vec<i64>,
        #[arg(long)]
        library: PathBuf,
        /// Keep accepting the old spelling. AI authorship is the default.
        #[arg(long, hide = true, conflicts_with = "person")]
        ai: bool,
        /// Record a choice you made yourself.
        #[arg(long)]
        person: bool,
    },
}

fn ms(t: Instant) -> f64 {
    (t.elapsed().as_secs_f64() * 1000.0 * 10.0).round() / 10.0
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    match cli.cmd {
        Cmd::Render {
            file,
            out,
            long_edge,
            recipe,
            set,
        } => {
            let mut r = match recipe {
                Some(p) => {
                    Recipe::from_value(&serde_json::from_str(&std::fs::read_to_string(p)?)?)?
                }
                None => Recipe::default(),
            };
            for kv in &set {
                let (k, v) = parse_setting(kv)?;
                r.set(k, v, false)?;
            }
            let out = out.unwrap_or_else(|| {
                PathBuf::from("out")
                    .join(file.file_stem().unwrap_or_default())
                    .with_extension("jpg")
            });
            if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir)?;
            }
            // Masks, Spots and the Light sliders need the app's whole render path.
            if r.needs_masks() || !r.spots.is_empty() {
                let t0 = Instant::now();
                let photo = argus_engine::library::Photo::loose(&file);
                let img = argus_engine::render::render_photo(&photo, &r, long_edge, None)?;
                write_image(&out, &img)?;
                println!(
                    "{}",
                    serde_line(&file, img.width, img.height, &[("total_ms", ms(t0))])
                );
                return Ok(());
            }
            let t0 = Instant::now();
            let raw = decode(&file)?.made_for(&r);
            let decode_ms = ms(t0);
            let t1 = Instant::now();
            let post = r.render_adjust();
            let mut img = develop(
                &raw,
                &DevelopOptions {
                    long_edge,
                    recipe: r,
                    ..Default::default()
                },
            );
            argus_engine::effects::post_crop(&mut img, &post);
            let develop_ms = ms(t1);
            let t2 = Instant::now();
            write_image(&out, &img)?;
            let encode_ms = ms(t2);
            println!(
                "{}",
                serde_line(
                    &file,
                    img.width,
                    img.height,
                    &[
                        ("decode_ms", decode_ms),
                        ("develop_ms", develop_ms),
                        ("encode_ms", encode_ms),
                        ("total_ms", ms(t0))
                    ]
                )
            );
            eprintln!(
                "camera: {} {}  sensor {}x{}  crop {:?}",
                raw.make, raw.model, raw.sensor_width, raw.sensor_height, raw.crop
            );
        }
        Cmd::Preview { file, out } => {
            let jpg = embedded_preview(&file)?;
            std::fs::write(&out, &jpg)?;
            let (w, h) = jpeg_dimensions(&jpg).unwrap_or((0, 0));
            println!(
                "{{\"file\":{:?},\"width\":{w},\"height\":{h},\"bytes\":{}}}",
                file.display().to_string(),
                jpg.len()
            );
        }
        Cmd::EditFit { job, out } => {
            let job: edit_fit::Job = serde_json::from_str(&std::fs::read_to_string(job)?)?;
            let rows = edit_fit::run(job);
            std::fs::write(&out, serde_json::to_string(&rows)?)?;
        }
        Cmd::RawThumb { files, lens } => {
            use base64::Engine as _;
            let mut recipe = Recipe::default();
            recipe.set_value("lensCorrections", &lens.into(), false)?;
            for file in files {
                let raw = argus_engine::decode(&file)?;
                let thumb = argus_engine::lens::Lens::new(raw.lens.clone())
                    .corrected_thumb(&argus_engine::develop::thumb_of_raw(&raw), &recipe.global)
                    .oriented(raw.orientation);
                let bytes: Vec<u8> = thumb.rgb.iter().flat_map(|v| v.to_le_bytes()).collect();
                let line = serde_json::json!({
                    "file": file, "camera": raw.model, "wb": raw.wb, "xyz_to_cam": raw.xyz_to_cam, "tungsten": raw.tungsten,
                    "width": thumb.width, "height": thumb.height,
                    "rgb": base64::engine::general_purpose::STANDARD.encode(bytes),
                });
                println!("{line}");
            }
        }
        Cmd::FitLook {
            raw_dir,
            out_dir,
            eval,
        } => {
            let look = eval.map(|v| {
                assert_eq!(v.len(), 5, "--eval needs 5 values");
                argus_engine::pipeline::Look {
                    exposure_ev: v[0],
                    shoulder_knee: v[1],
                    shadow_lift: v[2],
                    contrast: v[3],
                    saturation: v[4],
                    tone: argus_engine::pipeline::ToneSliders::NONE,
                }
            });
            fit::run(&raw_dir, &out_dir, look)?;
        }
        Cmd::Import {
            folder,
            library,
            shoot,
            preview_long_edge,
            copy,
            in_place,
            max_in_flight,
            raw_only,
            camera_previews,
            compute,
        } => {
            let mut lib = Library::open(&library)?;
            // The same Import as the app's: a resumable Run, then the work that follows
            // queued for the app's Queue (Analyzers, Backup places).
            let request = argus_engine::tools::ImportRequest {
                folder: folder.to_string_lossy().into_owned(),
                shoot_name: shoot,
                raw_only,
                copy: Some(copy || (!in_place && argus_engine::library::is_on_card(&folder))),
                preview_long_edge,
                max_in_flight: Some(max_in_flight),
                ..Default::default()
            };
            let report = match argus_engine::tools::import_files(&mut lib, request)? {
                argus_engine::tools::ImportOutcome::Imported(r) => r,
                argus_engine::tools::ImportOutcome::WaitingForCard { .. } => {
                    return Err("the folder is not connected".into())
                }
            };
            let mut out = serde_json::to_value(&report)?;
            if let (false, Some(id)) = (camera_previews, report.shoot_id) {
                let compute = compute.unwrap_or_else(Compute::from_env);
                let previews = lib.render_previews(Some(id), compute, &|_, _| {})?;
                out["previews"] = serde_json::to_value(previews)?;
            }
            println!("{out}");
        }
        Cmd::Frame { files, long_edge } => {
            use argus_engine::framing::{self, level};
            let show = |l: level::Level| match l {
                level::Level::Turn(a) => serde_json::json!(a),
                level::Level::Level => serde_json::json!(0.0),
                level::Level::Unsure => serde_json::Value::Null,
            };
            for f in files {
                let im = image::open(&f)?.thumbnail(long_edge, long_edge).to_rgb8();
                let img = argus_engine::RgbImage {
                    width: im.width() as usize,
                    height: im.height() as usize,
                    data: im.into_raw(),
                };
                let t = std::time::Instant::now();
                let scene = framing::scene(&img)?;
                let lean = level::measure(&img, Some(&scene));
                let gated = lean.level;
                let ms = t.elapsed().as_millis() as u64;
                let plain = level::find(&img, None);
                let crop = framing::crop_rect(&img)?
                    .map(|r| serde_json::json!({ "x": r.x, "y": r.y, "w": r.w, "h": r.h }));
                let mut row = serde_json::json!({ "file": f, "turn": show(gated), "plain": show(plain), "crop": crop, "keystone": lean.keystone, "ms": ms });
                // Bench only: ARGUS_LEVEL_GATES="g1|g2" scores other gate settings on the same scene.
                if let Ok(list) = std::env::var("ARGUS_LEVEL_GATES") {
                    for (k, g) in list.split('|').enumerate() {
                        let g: level::Gates = g.parse()?;
                        row[format!("g{k}")] = show(level::find_with(&img, Some(&scene), &g));
                    }
                }
                println!("{row}");
            }
        }
        Cmd::Speed {
            folders,
            baseline,
            save,
        } => {
            if !speed::run(&folders, &baseline, save)? {
                eprintln!("speed: slower than the baseline (see regressions)");
                std::process::exit(1);
            }
        }
        Cmd::Denoise {
            file,
            tiles,
            backend,
            compare,
            compute,
            out,
            noise_only,
            center,
        } => denoise_time(
            &file,
            tiles,
            &backend,
            compare,
            compute.unwrap_or_else(Compute::from_env),
            &out,
            noise_only,
            center.as_deref(),
        )?,
        Cmd::Previews {
            library,
            shoot,
            compute,
        } => {
            let lib = Library::open(&library)?;
            let compute = compute.unwrap_or_else(Compute::from_env);
            let report = lib.render_previews(shoot, compute, &|done, total| {
                eprintln!("previews {done}/{total}");
            })?;
            println!("{}", serde_json::to_string(&report)?);
        }
        Cmd::List {
            library,
            shoot,
            verdict,
            photos,
            min_stars,
            best,
        } => {
            let lib = Library::open(&library)?;
            if best {
                let args = serde_json::json!({ "shoot_id": shoot });
                print_parts(
                    Tools::new(&library).call("best_photos", args)?,
                    Path::new(""),
                )?;
            } else if photos || shoot.is_some() || verdict.is_some() || min_stars.is_some() {
                let mut list = lib.list_photos(&PhotoFilter { shoot, verdict })?;
                list.retain(|p| p.stars >= min_stars.unwrap_or(0));
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else {
                println!("{}", serde_json::to_string_pretty(&lib.shoots()?)?);
            }
        }
        Cmd::Backup { library, list } => {
            let lib = Library::open(&library)?;
            if list {
                println!("{}", serde_json::to_string_pretty(&lib.backups()?)?);
            } else {
                println!("{}", serde_json::json!({ "backup": lib.backup_now()? }));
            }
        }
        Cmd::Restore { name, library } => {
            let before = Library::open(&library)?.restore_backup(&name)?;
            println!(
                "{}",
                serde_json::json!({ "restored": name, "previous_state": before })
            );
        }
        Cmd::Serve { library, port } => serve::run(&library, port)?,
        Cmd::Tools { query } => println!(
            "{}",
            match query {
                Some(q) => find::answer(&q, &argus_engine::tools::agent::specs()),
                None => argus_engine::tools::agent::specs()
                    .iter()
                    .map(|s| s.name)
                    .collect(),
            }
        ),
        Cmd::Describe { name } => println!("{}", catalog::describe(&name)?),
        Cmd::Doctor { library, shoot } => {
            print_parts(
                Tools::new(&library)
                    .call_agent("agent_status", serde_json::json!({"shoot_id":shoot}))?,
                Path::new(""),
            )?;
        }
        Cmd::Mcp { library, compact } => mcp::run(library.as_deref(), compact)?,
        Cmd::Connect { app } => {
            let out = match app.as_deref() {
                None => Places::of_this_mac().status(),
                Some("claude") => ai_apps::connect(AiApp::Claude)?,
                Some(_) => ai_apps::connect(AiApp::Chatgpt)?,
            };
            println!("{out}");
        }
        Cmd::Rules {
            library,
            no_added_blur,
            min_long_edge,
            inspect_first,
            no_cut_outs,
            ask_style,
            plan_first,
            samples_first,
            fresh_review,
        } => {
            if !Library::is_library(&library) {
                return Err(format!("No existing Argus Library at {}", library.display()).into());
            }
            let lib = Library::open(&library)?;
            let mut rules = lib.rules()?;
            rules.no_added_blur = no_added_blur.unwrap_or(rules.no_added_blur);
            rules.inspect_first = inspect_first.unwrap_or(rules.inspect_first);
            rules.no_cut_outs = no_cut_outs.unwrap_or(rules.no_cut_outs);
            rules.ask_style = ask_style.unwrap_or(rules.ask_style);
            rules.plan_first = plan_first.unwrap_or(rules.plan_first);
            rules.samples_first = samples_first.unwrap_or(rules.samples_first);
            rules.fresh_review = fresh_review.unwrap_or(rules.fresh_review);
            if let Some(edge) = min_long_edge {
                rules.min_long_edge = (edge > 0).then_some(edge);
            }
            lib.set_rules(&rules)?;
            println!("{}", serde_json::to_string(&rules)?);
        }
        Cmd::Edit {
            library,
            args,
            expected,
            relative,
        } => {
            let (ids, settings): (Vec<&String>, Vec<&String>) =
                args.iter().partition(|a| a.parse::<i64>().is_ok());
            let ids: Vec<i64> = ids.iter().map(|a| a.parse().unwrap()).collect();
            let mut set = serde_json::Map::new();
            for kv in settings {
                let (k, v) = parse_setting(kv)?;
                set.insert(k.to_string(), serde_json::json!(v));
            }
            let expected: serde_json::Value = serde_json::from_str(&expected)?;
            let args = serde_json::json!({ "photo_ids": ids, "set": set, "relative": relative,"expected":expected });
            print_parts(
                Tools::new(&library).call_agent("edit_recipe", args)?,
                Path::new(""),
            )?;
        }
        Cmd::Export {
            expected,
            ids,
            library,
            to,
            format,
            long_edge,
            quality,
            naming,
        } => {
            let args = serde_json::json!({ "photo_ids": ids, "expected":serde_json::from_str::<serde_json::Value>(&expected)?, "folder": std::path::absolute(&to)?,
                "format": format, "long_edge": long_edge, "quality": quality, "naming": naming });
            print_parts(
                Tools::new(&library).call_agent("export_photos", args)?,
                Path::new(""),
            )?;
        }
        Cmd::Tool {
            name,
            args,
            library,
            out,
        } => {
            let args: serde_json::Value = serde_json::from_str(&args)?;
            // An explicit first Import can create a new Library, just like
            // `argus import`. Other agent calls require an existing Library.
            if name == "import_folder" && !Library::is_library(&library) {
                Library::open(&library)?;
            }
            let tools = Tools::new(&library);
            if Tools::specs().iter().any(|s| s.name == name) {
                print_parts(tools.call_agent(&name, args)?, &out)?;
            } else if name == "render_detail" {
                if !Library::is_library(&library) {
                    return Err("Open an existing Library first.".into());
                }
                print_parts(tools.render_detail(args)?, &out)?;
            } else {
                // The app's own commands (suggest_name, thumbnail, ...), as `argus serve` runs them.
                if matches!(name.as_str(), "as_person" | "flag" | "rate" | "edit") {
                    return Err(
                        "Use set_verdict, set_rating or edit_recipe with the agent interface."
                            .into(),
                    );
                }
                let mut v = argus_engine::commands::dispatch(&tools, &name, args)?;
                let mut images = Vec::new();
                extract_images(&mut v, &mut images)?;
                print_parts(images, &out)?;
                println!("{v}");
            }
        }
        Cmd::Cull {
            library,
            shoot,
            provider,
            check,
            compute,
        } => {
            let mut lib = Library::open(&library)?;
            let shoot = match shoot {
                Some(s) => s,
                None => lib
                    .shoots()?
                    .last()
                    .map(|s| s.id)
                    .ok_or("the Library has no Shoots")?,
            };
            let provider = argus_engine::cull::cull_provider(check, provider.as_deref(), |name| {
                argus_engine::providers::provider(name, compute)
            })?;
            let t = Instant::now();
            let report = argus_engine::cull::cull_shoot_with(
                &mut lib,
                shoot,
                provider.as_ref(),
                argus_engine::cull::max_per_request(),
                &|p| eprintln!("{}", p.line()),
            )?;
            let mut v = serde_json::to_value(&report)?;
            v["total_ms"] = serde_json::json!(ms(t));
            println!("{v}");
        }
        Cmd::Work {
            library,
            once,
            drain,
            compute,
        } => {
            use argus_engine::jobs::{Rounds, Tick, TickOptions};
            let tools = Tools::new(&library);
            Library::open(&library)?.requeue_stale_jobs()?;
            let pause = || std::thread::sleep(std::time::Duration::from_secs(2));
            let mut rounds = Rounds::default();
            let opts = TickOptions {
                drain,
                compute,
                ..Default::default()
            };
            loop {
                match rounds.tick(&tools, opts)? {
                    Tick::Ran { job, .. } => println!("{}", serde_json::to_string(&job)?),
                    Tick::Wait(why) if once => {
                        eprintln!("argus work: {why}; nothing started (--drain runs anyway)");
                        break;
                    }
                    // --drain runs everything now, so an empty pick means the queue is done.
                    Tick::Held | Tick::Empty if once || drain => {
                        let left = Library::open(&library)?.queue_summary()?.queued;
                        if left > 0 {
                            eprintln!(
                                "argus work: {left} queued jobs wait for overnight, the charger \
                                 or Run now, as in the app (--drain runs them now)"
                            );
                        }
                        break;
                    }
                    Tick::Wait(_) | Tick::Held | Tick::Empty => pause(),
                }
            }
        }
        Cmd::Flag {
            verdict,
            ids,
            library,
            reason,
            person,
            ..
        } => {
            let args = serde_json::json!({"verdict":verdict,"photo_ids":ids,"reason":reason,"as":if person{"person"}else{"ai"}});
            // Only the explicit --person shortcut may record a personal decision.
            let tools = Tools::new(&library);
            let parts = if person {
                tools.call("set_verdict", args)?
            } else {
                tools.call_agent("set_verdict", args)?
            };
            print_parts(parts, Path::new(""))?;
        }
        Cmd::Rate {
            stars,
            ids,
            library,
            person,
            ..
        } => {
            let args = serde_json::json!({"stars":stars,"photo_ids":ids,"as":if person{"person"}else{"ai"}});
            // Only the explicit --person shortcut may record a personal decision.
            let tools = Tools::new(&library);
            let parts = if person {
                tools.call("set_rating", args)?
            } else {
                tools.call_agent("set_rating", args)?
            };
            print_parts(parts, Path::new(""))?;
        }
    }
    Ok(())
}

/// `key=value` with a numeric value.
fn on_off(v: &str) -> Result<bool, String> {
    match v {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err("on or off".into()),
    }
}

fn parse_setting(kv: &str) -> Result<(&str, f64), Box<dyn std::error::Error>> {
    let (k, v) = kv
        .split_once('=')
        .ok_or_else(|| format!("expected setting=value, got {kv:?}"))?;
    let v: f64 = v
        .trim_start_matches('+')
        .parse()
        .map_err(|_| format!("{k}: {v:?} is not a number"))?;
    Ok((k.trim(), v))
}

// App commands can return JPEGs deep in a list of frames. Keep them off stdout.
fn extract_images(
    v: &mut serde_json::Value,
    images: &mut Vec<argus_engine::tools::Part>,
) -> Result<(), Box<dyn std::error::Error>> {
    use base64::Engine as _;
    use serde_json::Value;
    match v {
        Value::Object(o) => {
            for value in o.values_mut() {
                extract_images(value, images)?;
            }
        }
        Value::Array(a) => {
            for value in a {
                extract_images(value, images)?;
            }
        }
        Value::String(s) => {
            if let Some(data) = s.strip_prefix("data:image/jpeg;base64,") {
                let bytes = base64::engine::general_purpose::STANDARD.decode(data)?;
                *v = serde_json::json!({"image_index":images.len()});
                images.push(argus_engine::tools::Part::Jpeg(bytes));
            }
        }
        _ => {}
    }
    Ok(())
}

/// Print a tool's JSON parts; write JPEG parts to `out` (`out-2.jpg`, ... when several).
fn print_parts(
    parts: Vec<argus_engine::tools::Part>,
    out: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    use argus_engine::tools::Part;
    let mut n = 0;
    for p in parts {
        match p {
            Part::Json(v) => println!("{v}"),
            Part::Jpeg(bytes) => {
                n += 1;
                let path = if n == 1 {
                    out.to_path_buf()
                } else {
                    let stem = out.file_stem().unwrap_or_default().to_string_lossy();
                    out.with_file_name(format!("{stem}-{n}.jpg"))
                };
                if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
                    std::fs::create_dir_all(dir)?;
                }
                std::fs::write(&path, bytes)?;
                eprintln!("wrote {}", path.display());
            }
        }
    }
    Ok(())
}

const JPEG_QUALITY: u8 = 90;

/// Encode by extension: .jpg/.jpeg -> JPEG (quality 90), anything else -> PNG.
fn write_image(out: &Path, img: &RgbImage) -> Result<(), Box<dyn std::error::Error>> {
    let ext = out
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "jpg" || ext == "jpeg" {
        let mut enc = jpeg_encoder::Encoder::new_file(out, JPEG_QUALITY)?;
        enc.set_sampling_factor(jpeg_encoder::SamplingFactor::F_2_2); // 4:2:0, as cameras do
        enc.encode(
            &img.data,
            img.width as u16,
            img.height as u16,
            jpeg_encoder::ColorType::Rgb,
        )?;
    } else {
        let mut enc = png::Encoder::new(
            BufWriter::new(std::fs::File::create(out)?),
            img.width as u32,
            img.height as u32,
        );
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut w = enc.write_header()?;
        w.write_image_data(&img.data)?;
        w.finish()?;
    }
    Ok(())
}

fn serde_line(file: &std::path::Path, w: usize, h: usize, t: &[(&str, f64)]) -> String {
    let mut s = format!(
        "{{\"file\":{:?},\"width\":{w},\"height\":{h}",
        file.display().to_string()
    );
    for (k, v) in t {
        s += &format!(",\"{k}\":{v}");
    }
    s + "}"
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    // Long-running commands keep a Debug log and Resource meter beside the app's
    // (~/Library/Logs/Argus on a Mac; elsewhere only when ARGUS_LOG_DIR says where).
    let long = matches!(
        cli.cmd,
        Cmd::Serve { .. }
            | Cmd::Mcp { .. }
            | Cmd::Cull { .. }
            | Cmd::Work { .. }
            | Cmd::Tool { .. }
            | Cmd::Import { .. }
            | Cmd::Previews { .. }
    );
    if long && (cfg!(target_os = "macos") || std::env::var_os("ARGUS_LOG_DIR").is_some()) {
        if let Some(dir) = argus_engine::logs::default_dir() {
            let cmd = std::env::args().nth(1).unwrap_or_default();
            argus_engine::logs::start_debug(&dir, &format!("argus {cmd}"));
        }
    }
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `argus denoise`: see [`Cmd::Denoise`].
#[allow(clippy::too_many_arguments)]
fn denoise_time(
    file: &Path,
    tiles: usize,
    backend: &str,
    compare: bool,
    compute: Compute,
    out: &Path,
    noise_only: bool,
    center: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    use argus_engine::denoise::{self, Backend};
    use argus_engine::pipeline;
    let backend = match backend {
        "auto" => Backend::best(),
        "cpu" => Backend::Cpu,
        "coreml" => Backend::CoreMl,
        other => return Err(format!("--backend {other}: auto, cpu or coreml").into()),
    };
    let raw = decode(file)?;
    let noise = argus_engine::noise::measure(&raw);
    let visible = argus_engine::noise::visible(&noise, 0.0);
    if noise_only {
        println!(
            "{}",
            serde_json::json!({
                "file": file,
                "noise": noise,
                "visible": (visible * 1000.0).round() / 1000.0,
                "auto_amount": argus_engine::noise::auto_amount(visible),
            })
        );
        return Ok(());
    }
    let (w, h) = raw.crop_size();
    let full = pipeline::demosaic_bilinear(&pipeline::normalize_white_balance(&raw), w, h, raw.cfa);
    // A centre crop about `tiles` tiles big (TILE - OVERLAP apart), or the whole frame.
    let side = if tiles == 0 {
        w.max(h)
    } else {
        ((tiles as f64).sqrt() * (denoise::TILE - denoise::OVERLAP) as f64) as usize
    };
    let (cw, ch) = (side.min(w), side.min(h));
    let (fx, fy) = match center.map(|c| c.split_once(',')) {
        None => (0.5, 0.5),
        Some(Some((x, y))) => (x.trim().parse::<f64>()?, y.trim().parse::<f64>()?),
        Some(None) => return Err("--center takes x,y fractions, e.g. 0.46,0.4".into()),
    };
    let place = |f: f64, n: usize, c: usize| {
        ((f.clamp(0.0, 1.0) * n as f64) as usize)
            .saturating_sub(c / 2)
            .min(n - c)
    };
    let (x0, y0) = (place(fx, w, cw), place(fy, h, ch));
    let mut crop = Vec::with_capacity(cw * ch * 3);
    for y in y0..y0 + ch {
        crop.extend_from_slice(&full[(y * w + x0) * 3..(y * w + x0 + cw) * 3]);
    }
    drop(full);
    let pool = compute.cpu_pool()?;
    let run = |backend: Backend| {
        let started = std::time::Instant::now();
        pool.install(|| {
            denoise::denoise_on(backend, &crop, cw, ch, &|done, total| {
                println!("::progress {done}/{total} tiles ({})", backend.name())
            })
        })
        .map(|den| (den, started.elapsed().as_secs_f64()))
    };
    let (den, secs) = run(backend)?;
    // The CPU result is the reference: how far this backend's base strays from it, in
    // linear 0..1 values (an 8-bit sRGB step in the mid-tones is about 0.002).
    let vs_cpu = if compare && backend != Backend::Cpu {
        let (cpu, cpu_secs) = run(Backend::Cpu)?;
        let diffs: Vec<f32> = den.iter().zip(&cpu).map(|(a, b)| (a - b).abs()).collect();
        let mut sorted = diffs.clone();
        sorted.sort_by(f32::total_cmp);
        serde_json::json!({
            "cpu_seconds": (cpu_secs * 10.0).round() / 10.0,
            "speedup": (cpu_secs / secs * 10.0).round() / 10.0,
            "mean_diff": diffs.iter().map(|&d| d as f64).sum::<f64>() / diffs.len().max(1) as f64,
            "p999_diff": sorted.get(sorted.len() * 999 / 1000).copied().unwrap_or(0.0),
            "max_diff": sorted.last().copied().unwrap_or(0.0),
        })
    } else {
        serde_json::Value::Null
    };
    let per_tile = secs / denoise::tiles(cw, ch) as f64;
    std::fs::create_dir_all(out)?;
    let stem = file
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let mut half = crop.clone();
    denoise::blend(&mut half, &den, denoise::weight(50.0));
    let auto = argus_engine::noise::auto_amount(visible);
    let mut auto_img = crop.clone();
    denoise::blend(&mut auto_img, &den, denoise::weight(auto));
    let auto_name = format!("auto{auto}");
    for (name, rgb) in [
        ("before", crop),
        ("amount50", half),
        (auto_name.as_str(), auto_img),
        ("after", den),
    ] {
        let d = argus_engine::Demosaiced {
            width: cw,
            height: ch,
            rgb,
            camera: raw.camera(),
            thumb: Default::default(),
            window: argus_engine::develop::WHOLE,
            orientation: raw.orientation,
            scale: 1.0,
            lens: Default::default(),
        };
        let img = d.finish(&pipeline::Look::DEFAULT, &Recipe::default(), None);
        std::fs::write(
            out.join(format!("{stem}_{name}.jpg")),
            argus_engine::render::encode_jpeg(&img, 92)?,
        )?;
    }
    println!(
        "{}",
        serde_json::json!({
            "file": file,
            "size": [w, h],
            "crop": [cw, ch],
            "tiles": denoise::tiles(cw, ch),
            "seconds": (secs * 10.0).round() / 10.0,
            "seconds_per_tile": (per_tile * 1000.0).round() / 1000.0,
            "backend": backend.name(),
            "units": std::env::var("ARGUS_COREML_UNITS").unwrap_or_else(|_| "all".into()),
            "threads": pool.current_num_threads(),
            "compute": format!("{compute:?}").to_lowercase(),
            "vs_cpu": vs_cpu,
            "whole_frame_tiles": denoise::tiles(w, h),
            "noise": noise,
            "visible": (visible * 1000.0).round() / 1000.0,
            "auto_amount": auto,
            "whole_frame_minutes": (per_tile * denoise::tiles(w, h) as f64 / 6.0).round() / 10.0,
        })
    );
    Ok(())
}
