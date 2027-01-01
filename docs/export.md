# Export

How Export works and why its defaults are what they are. Code: `engine/src/export.rs` (the `export_photos` and `add_to_apple_photos` tools), `engine/src/icc.rs`, `engine/src/watermark.rs`, UI in `prototype/src/screens/ExportMode.tsx` over `prototype/src/ui/Export.tsx` (Export mode, ⌘E; the Export dialog was retired 2026-11-29).

## Returning to an Export

In one window, Edit remembers the order, exclusions and place in the Export grid. Return with ⌘4, ⌘E or either Export button. Choose All Picks to start again. Leaving Edit or Export for another mode ends the review.

For a folder Export, **Check for changes** reads the previous outputs and checks their contents against the local usage log. It also compares the source, resolved Recipe, metadata, output settings and sequence position. A missing or altered file goes back on the list. **Export changes** checks again and keeps the original sequence numbers. A name collision still produces a new copy. The regular Export button always writes the full included set.

Argus needs a recorded Export from this version or later to skip a file. Clearing the usage log removes that history. Original plus XMP and deliveries to Apple Photos or Google Photos always use the full included set.

An sRGB Export saves a small JPEG before sharpening and watermarking. The grid and Contact sheet can reuse it after the RAW leaves the Mac or the Denoise cache turns over. It follows the source and resolved Recipe. A new edit invalidates it. Small resized outputs under 800 px and Display P3 exports skip this step. Clear cache removes these previews.

## Size and Denoise (2026-12-21)

Long edge, Short edge and Megapixels measure the delivered file, after Crop, Straighten and Rotate, as in Lightroom: the engine develops the whole frame big enough that the crop comes out at the size asked (`export::edges`). Before this a half-width crop asked for at 2048 px came out about 1,365 px.

A sized export of a Photo with Denoise runs the model only on the image it renders (`denoise::for_export`): about 54 tiles for a 2048 px export of a 61 MP frame instead of the full base's 1,080. It uses a cached base instead when one covers that size (the full one, the half one, or the view one up to 1,536 px). Full-size exports still make or read the full base. Shrunk this far, mild noise needs little Denoise and heavy noise cleans up about as well as the full base shrunk (`view_size_base_quality` in `engine/tests/denoise.rs`, 2026-12-14).

## Recommended preset (Greg, 2027-01-01)

**JPEG at full size, as good as fits under 15 MB, sRGB, no output sharpening.** Greg: "targeting 10-15mb while keeping quality and size as good as possible". It's the first preset, the default in the app and the default of `export_photos` (`ExportPhotos::limit_mb`), and it replaced JPEG 85.

The limit is Lightroom's Limit File Size To, for JPEG only. `render::encode_jpeg_within` finds the highest quality whose whole file, metadata included, stays under it: it tries qualities on a sample of the picture, then encodes for real and steps one quality at a time until the next one up wouldn't fit. Given with `quality`, that is the ceiling. It never goes below quality 50 and never shrinks a Photo on its own: an impossible limit fails that Photo with a sentence. Small or smooth Photos come out under 10 MB at quality 100, because there is nothing more to keep. Each exported file reports the `quality` it got.

JPEG stays the format (Greg asked, 2027-01-01): on two grainy party photos HEIC 90 matched JPEG 95 in 8 to 15% fewer bytes, too little to give up a file that opens everywhere.

## Smaller files: JPEG 85 (2026-11-02)

The Smaller files preset is the old Recommended one: JPEG 85, full size. We measured it on four A7R V frames (61 MP, 9504×6336) rendered by Argus, comparing each JPEG to a lossless TIFF of the same render:

| Quality | Size (avg) | Bytes/pixel | SSIM (luma) | PSNR |
|---|---|---|---|---|
| 75 | 3.5 MB | 0.057 | 0.970 | 44.7 dB |
| 80 | 4.1 MB | 0.069 | 0.974 | 45.2 dB |
| 85 | 5.2 MB | 0.086 | 0.977 | 45.9 dB |
| 90 | 7.2 MB | 0.120 | 0.982 | 46.9 dB |
| 95 | 12.2 MB | 0.203 | 0.987 | 48.4 dB |

Past 85 the file grows fast (85 to 90 is +39% for +1 dB, 90 to 95 is +70% for +1.5 dB) and the gain is invisible at normal viewing. At 85 a full 61 MP frame is only about 5 MB, so a small file doesn't need fewer pixels. Output sharpening is for downsized exports (the Web and Instagram presets use it); at full size it only adds halos. sRGB stays the default because it looks the same in every app; choose Display P3 for files that stay on Apple devices. Sample: n = 4 frames, one shoot, so treat the bytes/pixel as a rough guide (the Estimate learns real numbers after one export).

## Display P3

A P3 export swaps the camera matrix for camera to linear P3 (`pipeline::Primaries`), so colours past sRGB survive instead of clipping, and embeds an ICC v4 Display P3 profile (APP2) built in `icc.rs`. Checked against littlecms: sRGB red comes out as (234, 51, 35) in P3, as expected, and an A7R V render converted back to sRGB matches the sRGB export within 0.8 levels on average. JPEG and HEIC only; TIFF stays sRGB.

## Watermark

White text with a soft dark shadow in a corner, sized as a percentage of the short edge, drawn with the Mac's system font (no font files ship with Argus). Never drawn on an Original.

## Send to photo apps (Apple Photos, Google Photos)

Greg, 2026-11-02: "i also wish it could upload to my iphotos and google photos trivially." Both are a tick in Export mode's Send to section and a switch in Settings › Export (the same setting), and after an export the files go into an album named after the Shoot. Neither blocks the export: the tool `send_to_photos {to, paths, album?, shoot_id?}` queues a `send_photos` job, so the upload shows in the Status bar and Work mode with a bar, runs at the open Photo's priority (it is what the person just asked for, and network-bound), and works through at most two minutes of files per job before queueing the rest, so a big upload never holds the AI work up.

Apple Photos runs AppleScript through `osascript` (`add_to_apple_photos`, 20 files per call so the bar moves). The first run makes macOS ask to let Argus control Photos; a refusal comes back as a clear error pointing at System Settings › Privacy & Security › Automation.

Google Photos uses the Library API (`engine/src/google_photos.rs`). Google cut that API back on 2025-03-31: an app can no longer read the person's library, but the `photoslibrary.appendonly` scope still uploads, creates albums and adds to albums the app made, which is all Argus asks for. Argus never lists albums; it remembers the album it made for each name in the Library setting `google_photos_albums` and makes it again if the person deleted it. Sign-in is OAuth in the browser (loopback redirect with PKCE). No Google key ships with Argus (Greg's rule: no baked-in keys), so the person makes a free Desktop OAuth client once in their own Google Cloud project (enable the Photos Library API, External consent screen with themselves as a test user and then Publish app, because a Testing app's sign-in lapses after 7 days; then Credentials › OAuth client ID › Desktop app) and pastes the ID and secret into Settings › Export. The client and refresh token live in `~/Library/Application Support/Argus/google-photos.json` (mode 0600), not in the Library, so they never travel with a Library backup. The test (`engine/tests/google_photos.rs`) runs the whole sign-in and upload against a fake Google on a loopback port.
