# Performance: what an open Argus costs

Greg (2026-10-20): outside AI jobs and rendering, the app should be as light as it can be. This page holds the measurements, the rules that came out of them, and the ideas not done yet with what they'd buy.

## Measuring

`just perf` (cloud session only, it reads `/proc`) builds the UI and the CLI, imports the sample RAWs, copies their rows up to 1,000 Photos with their own preview files, and drives the built UI against `argus serve` in Chromium. It reports:

- startup: page load to the first thumbnail, and the JS, CSS and fonts shipped
- idle: engine calls, KB, React commits and CPU (bridge and page) per minute with the grid open, then the same with the window hidden
- scroll: the whole grid a screen at a time, each screen's thumbnails loaded before the next, then page CPU, image bytes, page memory and JS heap

`--profile` adds the page's top functions while scrolling, `--diff a.json b.json` compares two runs. Headless Chromium paints in software, so absolute CPU numbers run high next to WebKit on the Mac's GPU; compare runs with each other, not with the Mac. For the engine alone, run `argus serve` on a Library and read its CPU time and voluntary context switches (wakeups) from `/proc/<pid>/task/*/stat` and `status` a minute apart.

## Recheck, 2026-12-01

Five `just perf` runs, medians (spread). Before is main at 7fcf515b with the harness fix (queued previews cancelled, so idle means idle); after slows the Stacks watcher to every 15 s while no analyze job is queued or running.

| | 2026-10-20 | before | after |
|---|---|---|---|
| Idle engine calls / min | 53 | 96 (96-98) | 80 (80-80) |
| Idle page CPU / min | 420 ms | 380 ms (290-430) | 300 ms (290-340) |
| Hidden window: calls, page CPU / min | 0, 10 ms | 0, 0 ms | |
| Scroll 1,000 Photos: page CPU | 10.8 s | 6.05 s (5.66-6.73) | |
| Scroll: image bytes fetched | 25 MB | 24.7 MB | |
| Bundle JS | 886 KB | 1,819 KB | |

Then job lists moved off timers (`useJobs`: they load when the progress call's `jobs_rev` moves). Five runs: idle engine calls 64 a minute (64-65), `list_jobs` 0 (was 32 before the Stacks change, 16 after it); page CPU 380 ms (340-420), inside this harness's run-to-run spread. Then `prepare_status` too (`useQueued`: on queue changes, every 3 s only while a Prepare runs). Five runs, 2026-12-02: idle engine calls 45 a minute (45-46), page CPU 280 ms (260-310), bridge CPU 40 ms (30-60, was 60-80). What's left idle: `progress` 19 a minute, `list_suggestions` 12, the meter 6, `eye_flags` 4.

Calls grew 53 to 96 since October as features added polls; `list_jobs` alone is 32 a minute from three pollers (AI status, Preset ranking, the Stacks watcher). Push instead of poll (below) is still the real fix. The bundle doubled and Vite warns about chunks over 500 kB; splitting rarely used screens (Settings, Review, Export) is the next candidate.

## Results, 2026-10-20

Before is main at b398224, after is the commit that added this page. 1,000 Photos, grid open, 60 s each.

| | before | after |
|---|---|---|
| Idle engine calls / min | 90 | 53 |
| Idle JSON / min | 133 KB (up to 350 KB as the meter's history filled) | 19 KB |
| Idle React commits / min | 85 | 6 |
| Idle page CPU / min | 1,930 ms | 420 ms |
| Hidden window: calls, page CPU / min | 90, 1,550 ms | 0, 10 ms |
| `argus serve` alone, idle CPU / wakeups per min | 90 ms / 300 | 20 ms / 30 |
| Scroll 1,000 Photos: page CPU | 21.9 s (32 s with every tile loading in turn) | 10.8 s |
| Scroll: image bytes fetched | 195 MB | 25 MB |
| Scroll: page memory after | 1,074 MB | 709 MB |

What made the difference, biggest first:

1. Grid thumbnails. Tiles loaded the 1,600 to 2,048 px previews; at the default tile size the screen shows about 260 px. `previews/thumbs/<preview>` is the preview at 480 px, made by the engine on first request (`library_file`, so `argus://` and `argus serve` both get it) and remade when the preview changes. It's cache: Clear cache removes it. Tiles bigger than 480 device pixels still load the preview.
2. No `backdrop-filter` on grid tiles. Every tile had three hidden flag buttons and a verdict chip with a blur, each its own compositing layer.
3. Real preview URLs set at once instead of one `requestIdleCallback` (and one React commit, layout and paint) per tile.
4. Shared polls (`prototype/src/data/poll.ts`): one request per command and arguments however many components show it, none while the window is hidden, and a re-render only when the answer changed. `queue_status` folded into `progress`.
5. The Resource meter's sidebar line asks every 10 s for 90 points without marking itself as watched, so the engine samples every 10 s instead of 2 s; the panel asks every 2 s only while open.
6. The Queue worker sleeps parked instead of waking every 200 ms, and on an empty queue checks one `EXISTS` query instead of opening the Library three times and reading power and heat.
7. `eye_flags` reads one query for the Shoot instead of one per Photo (10 ms to under 1 ms at 1,000 Photos).
8. Memoised grid tiles. A P or X re-rendered every tile on screen with its context menu and tooltips; now only the tiles whose flag, stars or selection changed do. Flagging 30 Photos in a row: 1,480 ms of script down to 540 ms (about 50 to 18 ms a keypress in the cloud). Tile handlers go through the screen's latest state (`act` in Cull.tsx) and the context menu is built when it opens, so a tile that skipped a render never acts on an old selection.

## Edit sliders: drag-to-pixel, 2026-11-09

Greg (2026-11-09): moving the Color mixer Hue slider, the photo lagged behind. Every change re-rendered the full 1536 px edit view, one render at a time; with Clarity, Texture and Sharpening on, that render alone is 190 to 250 ms in the cloud (60 ms without them), so the photo updated two or three times a second.

Now every change first renders a **Drag preview** at 768 px (since 2026-12-31 at 1536 px when the machine keeps up, see below; `useLiveRender` in `prototype/src/data/liveEdit.ts`), shrunk from the 1536 px image already in memory (`Demosaiced::downsized`, ~3 ms, no second RAW decode), and the full render replaces it 120 ms after the change rests (`SETTLE_MS`). The two run in separate lanes and a render older than what's on screen is dropped. Opening a Photo goes straight to the full render.

`just drag-latency` measures it: real pointer drags on the orange Hue slider in Chromium against `argus serve`, each frame timed from the pointer move that made its value to its pixels on screen, 5 drags x 2 sample RAWs per Recipe. Playwright only delivers ~12 to 20 moves a second on the 4-core cloud box, so frames/s is capped by the input rate there. Cloud, 2026-11-09, median of 10 drags (min to max of the per-drag medians):

| | before | after |
|---|---|---|
| Plain Recipe: frame age | 234 ms (215 to 266) | 129 ms (120 to 140) |
| Plain Recipe: photo updates / s | 8 (7 to 9) | 15 (14 to 17) |
| Greg's look + Clarity, Texture, Sharpening: frame age | 487 ms (439 to 556) | 193 ms (172 to 208) |
| Same: photo updates / s | 3 (2 to 3) | 9 (8 to 10) |
| Look: let go to the sharp render | 529 ms (331 to 746) | 529 ms (445 to 575) |
| Plain: let go to the sharp render | 178 ms (119 to 284) | 261 ms (224 to 321) |

The limiter during a drag is now the browser side (data URL transfer and JPEG decode) plus the engine's effects at 768 px. Letting go costs one 120 ms rest more for cheap Recipes. Not yet measured on the Mac (WebKit, M4 Max).

## Edit sliders on a denoised Photo, 2026-12-12

Greg (2026-12-12): dragging sliders was slow to show the change. On any Photo with AI Denoise on (Auto Denoise gives every noisy RAW an Amount), every render read the Denoise base from disk again: reading a base touches its modified time (the LRU mark for `denoise::evict`), and the render cache keyed on that time, so the next render missed. A 61 MP base is ~370 MB of deflated u16. On top, the 768 px Drag preview failed outright on those Photos (a 768x513 preview shrunk from a 1536x1025 render against a base that came to 768x512), so only the full render after the rest ever showed.

Now a base is cached by inode (a base is only replaced by a rename), and `denoise::fit` resamples a one-pixel rounding difference. `denoise::slider_renders_read_the_denoise_base_once` (engine tests) asserts one base read for a drag of full and Drag preview renders. Cloud, 42 MP A7R II RAW, Denoise 60, per render: before 1,343 to 1,514 ms (every render, previews failing), after 18 to 26 ms for a Drag preview and 77 to 84 ms full; the first render on open still reads the base (~1.5 s). Not yet seen on the Mac.

## Sharp at Fit on Retina, 2026-12-30

Edit never drew more than 1536 px at Fit, while a full-screen window on a Retina laptop shows the photo about 2,240 (14-inch) to 2,670 (16-inch) device pixels wide, so every photo looked soft until zoomed. Now the zoomed view's render (`render_detail`) also runs at Fit, capped at 3072 px, 220 ms after the Recipe rests; a cropped Photo asks for a bigger frame, since the engine crops after it renders. With AI Denoise on it waits for the half-size base instead of asking for one. The Loupe keeps its preview at Fit so a cull never waits on renders.

`just drag-latency` now runs at 2x (`--scale`). Cloud, one A7R V RAW, 5 drags each, median (range):

| | before | after |
|---|---|---|
| Plain: frame age while dragging | 88 ms (85-100) | 89 ms (88-94) |
| Greg's look and effects: frame age | 85 ms (84-91) | 84 ms (84-91) |
| Plain: let go to the 1536 px render | 208 ms (197-227) | 210 ms (179-223) |
| Greg's look and effects: the same | 220 ms (188-232) | 257 ms (213-285) |

The engine takes about 140 ms for the 3072 px frame, or 575 ms with Clarity, Texture and Sharpening (cloud, 4 cores). Not timed on the Mac.

## What a slider step does twice, 2026-12-31

The new rendering (0.1.43) made a step dearer, and Greg finds Lightroom smoother. Four things were done again on every step, and none needed to be:

- A JPEG, PNG or HEIC was read from disk and shrunk again: 435 ms at 24 MP. `render::picture` keeps the last three, up to 3072 px. The key is the file's size, time and inode, as for a RAW.
- The colour table (33 x 67 x 67 colours through the profile and the colour panels) was built again though exposure, tone and white balance don't change it. `develop::TABLES` keeps the last eight. A table is built from its key alone (`Made`), so it can't be out of date.
- Reading the light (`signals::light`) and writing the JPEG ran on one core. The JPEG is now made in strips joined by restart markers, with the same pixels.
- Clarity blurred each plane by turning the image on its side and back, and blurred its own guide twice. Clarity, Texture and Sharpening now share one plane of luma.

One `render_photo` or `render_detail` call through `argus serve`, A7R V RAW, 4-core cloud box, median of 7, in ms ("look" is Greg's usual look plus Clarity, Texture and Sharpening):

| | 768 px | 1536 px | 3072 px |
|---|---|---|---|
| Plain, Hue: before | 33 | 68 | 205 |
| Plain, Hue: after | 26 | 46 | 128 |
| Plain, Exposure: after | 17 | 33 | 97 |
| Look, Hue: before | 59 | 189 | 602 |
| Look, Hue: after | 52 | 120 | 387 |
| Look, Exposure: after | 32 | 97 | 340 |
| 24 MP JPEG, Exposure: before | 435 | 566 | not timed |
| 24 MP JPEG, Exposure: after | 19 | 51 | 157 |

The Drag preview is now as sharp as the view when the machine keeps up (`domain/dragEdge.ts`: the quickest of the last three renders under 33 ms), and then letting go has nothing left to wait for. The cloud box never keeps up, so its drags stay at 768 px. `just drag-latency` there, one RAW, 5 drags each: a frame's age went from 128 to 112 ms plain and 184 to 108 ms with the look, and letting go to sharp from about 250 to 173 ms and 630 to 188 ms. The harness now splits an age into waiting for the frame before, the engine, and the page's own decode and paint (25, 50 and 34 ms). With the limit lifted by hand, every drag after its first frame was drawn at 1536 px.

On Greg's Mac (2026-12-31, WebKit, load under 6, one A7R V RAW, median of 3 drags) an age is 36 ms plain (wait 3, engine 11, page 21; p90 41) and 47 with the look (7, 19, 16; p90 56), at 45 updates a second drawn at 1536 px, and sharp 4 and 27 ms after letting go. The harness served the development page until that day, which read 47 and 58: its updates take 14 ms where the shipped page takes 4 (cloud). What is left of the page's share is React 4, the JPEG 6 and waiting for the screen 8, so a GPU live view would save little and isn't planned.

The same run found what the cloud box had hidden: opening a photo took 43 ms on the Mac where the old rendering took 30, and previews 52 against 39, while four cloud cores showed no difference. The colour noise measure (`capture.rs`, `Noise::of`) ran on one core with fifteen waiting. On every core it takes 7 ms here instead of 19, and the pictures are the same. The Mac then opened a photo in 37 ms and drew previews in 46 (medians of three). The rest is the noise cleaning itself (`capture::quiet`, a quarter of an open), which the old rendering didn't have. Reading its rows in place instead of copying them gained nothing, and measuring the noise on a quarter of the samples gained 1 ms and changed 1 value in 100 by 1 of 255, so neither was kept.

## Rules

- Poll through `usePoll` or `whileShown`, never a bare `setInterval`: they pause while the window is hidden and skip unchanged answers.
- Answers that follow the queue (`list_jobs`, `prepare_status`) load through `useQueued`/`useJobs` (`data/jobs.ts`), never on their own timer: they load again when the progress call's `jobs_rev` moves.
- Grid-sized images use `size="tile"` on `PhotoView` (the 480 px thumbnail). Large views keep `thumb` or `full`.
- No `backdrop-filter` or CSS `filter` on anything repeated per tile. An identity filter is left off the `<img>`.
- A command a screen calls for a whole Shoot does one query, not one per Photo.
- A new step in opening or drawing a photo is timed on the Mac too (`just speed`, same RAWs as its baseline): four cloud cores hide a step that runs on one, sixteen don't.
- Anything that re-renders the Edit photo on every change goes through `useLiveRender`, so drags get the Drag preview; what a step makes that the slider doesn't change is kept in a `Recent` (`engine/src/recent.rs`); measure with `just drag-latency` before and after.
- Grid tiles stay memoised: pass data props that keep their identity (no fresh objects or arrays per render) and route handlers through `act`.

## Not done yet, with what they'd buy

- Push instead of poll. The engine could bump a change counter on every write and send a Tauri event (or one cheap `changes` call); `list_suggestions`, `list_jobs` and `eye_flags` would then load only when something changed. Saves the remaining ~50 idle calls a minute (about 40 ms of engine CPU and most of the page's 420 ms).
- The rest of a flag's cost is the Cull screen itself recomputing counts, star filters and the visible list over every Photo of the Shoot on each change (about 18 ms a keypress at 1,000 Photos in the cloud). Moving those into the store, updated per change, would make a flag cost the same at 100 or 5,000 Photos.
- One Library connection per process. Each command opens SQLite, sets pragmas and checks the schema (0.47 ms, about 70% of a cheap call like `list_jobs`). A pooled connection would halve idle engine time; it needs care around `migrate` and long writers (ADR 0009).
- Code splitting. The UI ships 886 KB of JS in one chunk; Edit, Look, Settings and the Agent panel could load on first use. Startup is already under a second from local files, so this mostly saves parse time and memory.
- Smaller `photos` rows. 546 bytes per Photo (1,000 Photos: 546 KB, 11 ms); dropping fields the grid doesn't read would trim All photos on big Libraries.

## Mac review check, December 12, 2026

Run `node scripts/review.mjs` in `prototype` with a fast CLI built. It uses two disposable Shoots, a simulated clipboard and a second client. It checks the order of a pair returned from a 95-Photo selection, a concurrent save, History preview and handle placement in WebKit. The handle check uses a 600 px box at 150% zoom, all four turns and a 7° straighten.

For the RAW benchmark, use `node scripts/drag-latency.mjs --browser webkit --raws DIR --recipe FILE --card DIR --drags 10`. Use two RAWs with the test frame first in filename order. Pass a folder containing its Denoise base with `--bases DIR` to exercise the cache. The output under `out/perf` includes process RSS for the engine only. The card imports once, so only drags during that interval see contention.

To compare Export, I used six 61 MP RAWs, five plain and one cropped with four Masks and a full Denoise base. I rendered the same 1600 px JPEGs with two concurrent per-Photo calls and with the engine loop, alternating order after a warm-up. The old call pattern took 1.46 and 2.63 seconds. The engine loop took 1.74 and 1.95 seconds. Every filename and byte matched. Two trials tell us little about sustained throughput. A separate cold run without full bases was stopped during Denoise and is excluded.

The first Import fix released SQLite between batches, but under parallel tests a stream of small JPEGs kept reacquiring the writer. Foreground Queue and Verdict write pairs hit 493 ms at the 95th percentile. Import now publishes the first Photo and then gathers up to 16 arrivals for at most 16 ms outside SQLite. In a focused 110-JPEG run, the first Photo appeared after 9 ms and Import finished in 95 ms. The slowest of eight foreground pairs took 0.5 ms. This is a small synthetic sample. Two tests hold the behaviour without timing it: `a_card_that_stops_mid_import_leaves_the_library_writable` and `a_batch_is_bounded_and_leaves_the_writer_free_before_it`.
