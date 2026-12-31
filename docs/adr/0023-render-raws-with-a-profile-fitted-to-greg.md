# 23. RAWs render through a profile fitted to Greg's own Lightroom edits

Status: accepted (Greg's card, 2026-12-30: "Build it, switch every photo").

## Context

Greg finds Lightroom's colour, Auto and smoothness better (2026-12-30). With his exact Lightroom slider values Argus's picture was 11.5 dE from his finished JPEG, further than many RAWs with no edit at all (`docs/research/lightroom-gap.md`). The old rendering had one hand-set `Look`, a plain matrix per camera, tone per channel (so tone moved hues) and Temp and Tint as made-up gains. Its sliders shared Lightroom's names, not their meaning, so his settings, his habits and any preset from Lightroom landed wrong.

## Decision

`engine/src/develop` renders a RAW the way Lightroom's published model describes, with every number fitted to Greg's own pairs of RAW and finished edit (`bench/raw_profile.py`, written to `profile.json`):

- **White balance is physics.** Temp and Tint move the light along and across the Planckian locus and become gains through the camera's own colour matrix. No table per camera, so a camera the fit never saw works too.
- **One camera is fitted, the A7R V.** Any other is first turned into it: its own two matrices (daylight and tungsten, mixed by the light as the DNG specification does) say what the A7R V would have recorded there. That beats a matrix fitted on a camera's own few photos.
- **Brightness once per pixel.** Highlights and Shadows act by a pixel's surroundings (a guided filter on a 192-pixel copy of the whole frame), then one curve holds the profile's contrast and the tone sliders. The curve bends a little to how bright the photo was as shot.
- **Colour from one table.** At its new brightness a colour goes through one 3D table that holds the profile's colours and every colour panel of the Recipe. A colour that nears the brightest the screen can show in its hue is held back there, darker and paler, so a red bulb stays red instead of clipping to orange.
- **A rendered picture (JPEG) uses the same steps** with the profile undone first, so no edits leaves it as it was and a slider feels the same on both.

- **Colour noise goes and sharpness comes back before the sliders.** Lightroom starts every RAW at Color noise 25 and Sharpening 40 and Greg leaves both alone (19 of 20 edits), so both are part of the rendering (`develop/capture.rs`), once per image. Argus's own Detail sliders still start at 0 and add to that.
- **Lens corrections start off**, as in his Lightroom (1,937 of 1,942 edits since 2023). They lift the corners by about 5 L*, so a corrected picture can't match his. The exception is a DNG whose maker wrote corrections into it (a Leica Q's lens is designed around them): those always run, as in Lightroom, and so does the file's BaselineExposure (`engine/src/dng.rs`).

Every photo moves to it at once, the ones edited before the switch too. Their old slider values can't stay: on the new rendering Auto's old values land 15.2 from his edits and about 9.5 L* too dark. So a background job writes each edited photo a new Version. One only Auto had touched gets the new Auto. The others get sliders fitted so the photo keeps the look it had (2.9 dE away on 40 photos, 5.3 at worst; about 13 with the old values).

How the move works (`engine/src/convert.rs`, `formal/Convert.tla`):

- Opening an older Library marks every saved Version, draft and Look as made on the old rendering, once, in the schema step. Which photos wait is read from those marks, never from a list, so a quit costs only the photo in hand.
- The job never overwrites: it adds a Version, and only right after the one it read. It leaves the photo on screen alone and gets it later.
- Putting an old Version back brings its mark along, so that photo is moved again.
- A Preset the person saved keeps its values, except Temp, which is halved: there is no photo to fit it to. Open Suggestions are dropped, since they were judged on the old picture.
- What Argus learned from the person's edits starts over from edits finished on this rendering.

Until Greg says he no longer wants a way back, the old rendering stays in the engine and a Recipe says which of the two its values were made for (`"process": 1` for the old one, no mark for today's). So an old Version in History looks exactly as it did, a photo the job hasn't reached yet doesn't jump, and a job killed halfway leaves nothing mismatched. No person picks it and nothing new is made on the old one.

## Considered and rejected

- **Adobe's own camera profiles.** Best match in theory; their licence doesn't let Argus ship them.
- **A neural network from RAW to picture.** Would need far more pairs, can't promise that a slider moves smoothly, and is slow per slider step.
- **Starting the Detail sliders at 25 and 40 instead.** Every screen, Preset and saved Recipe would need to know a default that isn't 0, and photos edited before the switch would need new values.
- **Keeping the old rendering for photos already edited, for good.** Two engines to keep right, and Greg chose against it. It stays only as the way back.
- **Converting slider by slider with a formula.** The two renderings share slider names, not meanings, and what a value does depends on the photo. Fitting each photo to its own old picture needs no formula.

## Consequences

- The fit rests on 69 photos, nearly all from the A7R V, with Highlights around -65 and Shadows around +50. Far from there the sliders follow plain shapes that tests keep monotone. More pairs with unusual sliders would help more than a bigger model.
- `bench/raw_profile.py` and the engine hold the same functions twice (JAX to fit, Rust to draw). `develop::matches_the_fit` fails when they part.
- Everything learned on the old rendering (Auto, the Edit head, Shoot match, built-in Presets) was fitted again for the switch, and each Library's own learning starts over.
- When the way back goes, so do `develop/switch.rs`, `convert.rs`, the old Look and Finish, `formal/Convert.tla`, the old goldens and the `process` mark.
