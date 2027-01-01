# Where Lightroom beats Argus on Greg's photos

2026-12-30, main at b2288e1. Greg: "I feel like Argus is still not as good as Lightroom for the colors and the editing and the smoothness and everything. The auto isn't as good." The plan he picked from: https://claude.ai/artifact/CViL1NtMBammCBhQg2T8tY. The decision is ADR 0023.

Distances are mean CIELAB dE76 over blocks between a render and his finished JPEG (`bench/score.py`). "Unseen" means days the fit never saw, five folds by day.

## The RAW rendering was the main gap

| What Argus did with his RAWs | dE |
|---|---|
| His exact Lightroom slider values, white balance matched | 11.5 |
| The best Basic sliders a search could find | 4.7 |
| His slider values through a rendering fitted to his edits, unseen days | 5.1 |
| The same drawn by Argus itself, unseen days | 5.4 |

So his edits could be reached, but not with the numbers he knows. The new rendering (`engine/src/develop`) is that fit, made small enough to ship. What mattered, in order: tone worked out once per pixel instead of per channel; the profile's hue and colourfulness by lightness and hue; a real white balance; the curve bending to how bright the photo was as shot. Rebuilding clipped highlights moved the average less than 0.1 and was left out.

Things the pairs taught:

- **White balance needs no table per camera.** The Planckian locus plus Tint along the isotherm (3,000 Tint per unit of CIE 1960 uv), taken through the camera's colour matrix, gives Lightroom's red and blue gains within 0.8% and 0.6% on 254 A7R V photos after one straight correction in mireds.
- **His Lightroom leaves lens corrections off** (1,937 of 1,942 edits since 2023). Argus's old default, As camera, lifted the corners by about 5 L* against his pictures. It is Off now.
- **RAW Tint in an XMP is absolute**, not an offset from As Shot. `bench/crs.py` had it wrong, and the "magenta tint" once read into his style was that mistake.
- **Black must not be clipped before averaging.** Half the noise near black is below it. Cutting it off lifted dark areas and turned them purple at high ISO.

## Strong colours

He judged 18 pairs without knowing which was which (2026-12-30): the new rendering 13, the old one 3, no difference 2. With his own sliders on both it won 6 of 6. The three it lost were all Auto, on dark scenes in coloured light. One was a theatre's red bulbs, drawn orange where Lightroom's are pink-red: our red ran past what a screen can show, and clipping the red alone changes its hue.

Two things fixed that. Strong colours get their own lightness by hue (reds come out darker, as in his pictures), and a colour that nears the brightest the screen can show in its hue is held back, about a quarter by darkening it and the rest by making it paler. On unseen days, counting only pixels that strong:

| | Before | Now |
|---|---|---|
| Strong reds | 10.3 | 8.5 |
| Yellows | 7.4 | 7.2 |
| Greens | 7.5 | 7.2 |
| Blues | 8.3 | 7.6 |
| Skin | 4.8 | 4.8 |
| Whole pictures | 5.2 | 5.1 |

Holding back saturated colours that are too dark for the screen as well changed nothing. Neither did leaving out the photos where he had moved HSL or Grading.

## His Auto is Lightroom's Auto

2,461 of 2,704 XMPs (91%) carry Lightroom's Auto stamp, and 69% keep its Vibrance +15. On the new rendering:

| Sliders | dE |
|---|---|
| One look for every photo, Exposure predicted from the photo | 9.1 |
| One look, his Exposure | 8.1 |
| One look, his Exposure and white balance | 5.5 |
| All his sliders | 5.3 |

Built into the engine (`bench/raw_auto.py check`, days held out, pictures drawn by Argus):

| On a RAW he edited | Today's rendering | The new one |
|---|---|---|
| Auto | 10.1 | 9.3 |
| Shoot match from one of his edits | 8.6 | 7.0 |
| Shoot match from three | 7.8 | 5.9 |
| His own sliders | 11.5 | 5.4 |

Today's Auto is scored with the Edit head Greg's app uses, on photos the head didn't learn from; without the head it is 11.9. The new Auto is closer on 45 of the 69. So Auto gains a little and hand edits gain a lot. Today's two Shoot match numbers come from an earlier bench on other photos, so read them next to the new ones, not against them.

Auto gives every RAW his usual look (Contrast 6, Highlights -65, Shadows 50, Whites 9, Blacks -14, Vibrance 15), works out Exposure from the light and the scene, and leaves the white balance as shot. A constant Exposure misses his by 0.32 EV on average and the photo's own light brings that to 0.28. That is close to all the photo gives: a flexible model of the same facts reaches 0.27. Colour doesn't move the average, but without it rooms lit by warm bulbs came out 0.15 EV too bright; with it 0.06. Image embeddings add nothing, and neither does aiming at a target brightness instead of an Exposure.

The RAW itself doesn't say more than those facts either. On the 84 bench RAWs with known settings, nothing in the sensor's own light (its histogram in stops, the middle of the frame, how much is clipped) goes with what Auto's Exposure misses (r of 0.15 at most, where chance alone gives 0.2), and two kinds of image embedding over 6,813 edits make it worse (0.28 against 0.27). What's left is his choice for that Shoot, which Shoot match reads from the photos he has edited there.

**Dark indoor photos look soft because his do** (2026-12-31). Four of his December photos at high ISO looked a little flat in the app, with lifted blacks. With the same sliders, the 15 darkest bench RAWs put the black point (5th percentile) 0.4 L* below his Lightroom picture's on average, so the rendering isn't lifting them. Auto isn't either: on the 23 darkest of 91 it lands at 5.6 L*, and so does he. From ISO 3200 up his pictures have less between black and middle than Auto's (30.7 L* against 35.7). He does set Exposure about 0.15 EV darker than Auto there (24 photos with known settings), but adding ISO to Auto doesn't bring it closer on days held out (0.303 EV either way). The 6,814 training edits don't carry ISO. Testing it on them needs their RAWs' headers from his drive; until then nothing changes.

**JPEGs have an Auto of their own.** On the new rendering Temp moves colours twice as far a step, and the white balance measured for a JPEG still counted on the old strength: Auto left camera JPEGs further from his pictures (12.4) than doing nothing (11.5), and the eyedropper swung past grey until it hit the end of the slider. The measurement now knows the rendering. And Auto on a JPEG is learned from his edits like the RAW one (`bench/jpeg_auto.py`): the bench holds the camera's JPEG and his finished picture of 139 frames, so the answers are the sliders that take one to the other. On days held out it lands 10.1 from his picture against 10.9 for no edit, closer on 86 of the 139; the best ten sliders could do is 4.9. Leaving the white balance as shot beat every rule tried. Copies made darker and brighter keep it lifting a badly exposed JPEG (0.7 EV for one stop under), at a cost of 0.04 on the good ones.

Exposure and white balance are nearly everything, and his custom white balances are per scene: 97% repeat exactly within the day. They barely follow from the photo itself: on days held out, every rule from the picture's cast and the camera's own white balance landed further from his than leaving it alone did (9.5 or more against 7.9, in Temp and Tint steps).

Inside a Shoot they do follow, from the light. He sets one colour temperature per light, as Lightroom's Kelvin slider invites, while the camera reads the same light a little differently in every frame. Copying his move keeps that wander; copying his colour takes it out. So Shoot match draws a Photo toward the colour of each edited Photo whose as-shot light is near its own (`shoot_match::balance`). On 1,978 held-out edits its Temp and Tint miss by 5.9 and 3.2 steps from one edited Photo (6.4 and 3.7 before) and by 5.2 and 2.4 from three (5.8 and 3.0). Copying the colour outright is exact for half the Photos but costs more when it's wrong, so the old guess keeps a small say. On the 20 RAWs that can be drawn the pictures come out level (7.3 to 7.2 from one, 6.0 to 6.1 from three): too few to show a step this size. Counting how close together two frames were shot adds next to nothing.

What is left (2026-12-31, the same 20 RAWs, his picture as the target): his own exact settings land 4.6 from it, Shoot match 5.9 from three edited Photos and 7.0 from one, Auto 9.1. So sliders can win 1.3 more at most, and the rest is the rendering and whatever his picture carries that no slider here covers (local Masks, for one). Swapping his own values into the match one group at a time, Exposure is worth about 0.5, the tone sliders 0.4 and white balance 0.3.

- Three corrections from the rendering before still acted after the match and are gone. They took 12 off Highlights where highlights clip (8.2 from his there, 6.7 without), took back half of his white balance under warm bulbs, and cut Vibrance there (2.2 from his, 1.1 without). `bench/raw_auto.py` never had them, so its numbers were better than the app's. The one that lifts a shaded face by up to 0.2 stops stays, and the bench has it now: it moved 5 of the 20 pictures closer and none away.
- Judging likeness by picture fingerprints (the engine's own or SigLIP) gains nothing. Judging it by how bright the scene was (aperture, shutter, ISO) brings the tone sliders 3 to 8% closer, and the pictures not at all (0.02 further, four draws each). Not built.
- The newer Sky Mask changes neither number.

## Smoothness

- Edit and the Loupe never drew more than 1,536 pixels at Fit on a screen that shows about 2,700. Fixed in 5130531.
- Colour noise reduction and sharpening start at 0 where Lightroom starts at 25 and 40. Measured on his finished pictures at 2,048 pixels, on plain areas and in three bands of fine detail:

| | Colour speckle, ISO 3200 and up (8 photos) | Finest detail, ISO 1000 and under (7 photos) |
|---|---|---|
| Argus without either step | 4.2 times Lightroom's | 0.67 of Lightroom's |
| Color noise slider at 25 | about a fifth less than that | |
| New step (`develop/capture.rs`) | 1.3 times | 0.89 |

  The old slider blurs one width, and high ISO speckle comes in blotches up to 30 pixels wide, so the new step works at five sizes and reads how much noise there is off the picture. The sharpening is what his pictures measure as: about 0.67 at one pixel wide.
- Developing one 61 MP RAW from the file, new rendering against today's (cloud box, median of 3): 0.15 s against 0.12 at 1,536 pixels, 1.9 s against 1.6 at full size. A slider step pays for none of it, except on a photo with Denoise on, which is sharpened again each step (about 0.01 s).
- The 100% view reads the noise off its own tile. On 12 photos and 144 tiles its colours were within 1% of the export's in most, 4.8% in the worst (a very dark ISO 12800 frame).
- A slider step repeated work the slider doesn't change: a 24 MP JPEG was read from disk again (435 ms, now 19), a RAW's colour table was built again (33 ms a step at drag size, now 17 for the light sliders). While dragging, the photo dropped to 768 pixels; it now stays at 1,536 when the machine draws that in 33 ms. Cloud box; his Mac draws every drag at that size, about 46 updates a second. The table is in `docs/agents/performance.md`.

## Photos already edited, Presets and Quick fixes

- **Old values don't carry over.** 53 bench RAWs with today's Auto: the same slider values on the new rendering land 13.0 from the picture Greg sees now, mostly too dark. Sliders fitted to that picture (`argus edit-fit`, ten Basic sliders) land 3.0 from it, 6.7 at worst. That is how the switch converts his edits (ADR 0023).
- **The conversion itself**, run on the same 53 in a real Library (`argus work`, 2026-12-31). The 40 set up as hand edits (fitted sliders plus Clarity, Color Mixer, Vignette, Texture, Dehaze or a linear Mask) land 2.9 from their old picture on average, median 2.7, 5.3 at worst, and 0.1 L* apart in brightness. The 13 only Auto had touched get the new Auto and change by 5.2. About 1.7 s a photo on the cloud box.
- **Presets.** All 57 drawn on four photos with both renderings. They keep their character, except that Temp comes out about twice as strong: ±100 is now ±133 mireds. Every Preset's Temp is halved at the switch, the ones he saved himself too. Their other sliders are the old rendering's values, so a Preset he made will look different.
- **Quick fixes** (`bench/quick_fixes.py`, 99 RAWs on the new Auto): Brighten faces fires on 46 and moves faces 0.24 closer to his, as on the old rendering (0.26). Even skin changes nothing dE can see. Lift shadows never fires, because Auto's Shadows is already 50. Nothing to retune.

## Other cameras

Until 2026-12-31 a camera the fit never saw got its daylight matrix and nothing else the fit had learned about colour. To see what that costs, the bench RAWs were drawn as if their own camera were unknown, with his settings and on unseen days:

| | A7R II (8) | A7R V (18, mostly indoors) |
|---|---|---|
| Its daylight matrix, as a Leica got | 8.1 | 8.8 |
| Daylight and tungsten matrices mixed by the light | 7.1 | 7.9 |
| A matrix fitted on that camera | 6.5 | 5.8 |
| Turned into the other camera first, then that one's fit | 6.0 | 6.2 to 6.3 |

So what the fit learned about colour is about Lightroom, not about one sensor. Now only the A7R V is fitted and every other camera is turned into it. The A7R V's own pictures don't change, and the A7R II, which had eight photos to learn from, comes out closer than with its own fit.

## What the last 5 points are

2026-12-31, the 69 RAWs with his own settings, compared at 48 by 32 blocks (4.67 there, with the profile fitted on all of them). Correcting each picture toward his shows what is left where:

| Corrected per photo | dE left |
|---|---|
| Nothing | 4.7 |
| Its brightness | 4.2 |
| Its whole tone curve | 3.9 |
| Its colours (one matrix and an offset) | 3.8 |
| Tone curve and colours | 2.9 |

So about 3 of the 5 points sit inside the picture: local Masks (the bench doesn't record which photos have one), Lightroom's own local tone mapping, single hues. The brightness error follows from nothing in the photo or the sliders.

One pattern did show: in flat, hazy scenes his shadows are darker than ours, in harsh ones lighter (r 0.47 with the spread of the light). The profile already bends to four numbers read off the photo. Holding that bend less tightly, or giving it the spread of the light instead of the mean, gained 0.06 to 0.08 of 5.19 on unseen days (250 steps, five folds; 90% range -0.18 to +0.02 by day for the best). Not built: nobody would see it, and it would redraw every photo he has edited.

Nor is there a pattern in where it sits. A model that saw each block's colour, its surroundings at three sizes, its place in the frame, the photo's light and all his sliders, taught on four fifths of the days, made the other fifth 0.1 to 0.3 worse, not better (closer on 35 of 69 photos, a coin toss). What is left belongs to each photo, so more fitting on these pairs won't reach it.

## Limits

The fit has 69 photos, nearly all A7R V, and none from a Leica. Greg's 187 Leica edits (January 2023) have no RAW within reach, so what a Leica DNG asks for (its own exposure and lens corrections, `engine/src/dng.rs`) is built to the DNG specification and tested on files made for the test. His Highlights sit near -65 and Shadows near +50, so the picture at zero sliders is the least certain part. His JPEGs also carry local Masks the fit doesn't know about.
