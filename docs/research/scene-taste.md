# Stars for photos without people (2026-11-30)

A friend testing Argus 0.1.27: "auto rating is very tailored to shots with people in them; anything without humans (landscapes, animals) is max 3." Thread "Rate photos without people fairly".

## Why

Without the person's own flags, Taste was the faces alone (`engine::taste::score`): the main faces' smile less the share that look off. A frame with no readable face scored a fixed `NO_FACES`, so every landscape tied. Ties take the middle stars, so a Shoot without people came out all 3s, and in a mixed Shoot the frames without people sat between the smiles and the awkward faces. The Taste head, which reads the whole image, only spoke after five Picks and five Rejects, which a new user never has. On the old code the new test `a_shoot_without_people_spreads_its_stars_from_two_to_five` gets 16 frames, all 3 stars.

## The no-people slice

Cloud Lightroom deletes rejects, so most of Greg's days hold only picks. `bench/scene_days.py` finds the days where frames without a face region include at least 3 he picked and 5 he didn't, and writes each day whole: 9 usable days, 1,317 frames, 450 of them with no face Argus can read, 130 of those picked (29%). Photos and features: `/mnt/project-files/argus-bench/scenes/`. The previews carry Greg's edits, as the old bench Shoots do, so a score that likes his edited look gains a little here; the clean 2026-10-10 card is the check on that.

Greg's keepers among frames without people: 40% of all his picks on these days. They matter as much as the people frames.

## What ranks them

Held out by day (a direction never ranks a day it learnt on), AUC of picks among frames without a face, per-day AUC weighted by pairs:

| Taste of a frame without people | AUC |
|---|---|
| today: level | 0.50 |
| sharpness percentile in the Shoot | 0.49 |
| exposure (mid brightness, no clipping) | 0.46 |
| Greg's pick direction, learnt on frames without people | 0.57 |
| **Greg's pick direction, learnt on all frames** | **0.61** |

Sharpness and exposure still say nothing, as on the people Shoots (they are the Technical check's job). The embedding direction from what Greg left unpicked to what he picked, the Taste head's own recipe trained on his history, is the only signal that holds, and learning it on every frame beats learning it on the 450 without people.

## What shipped

`Head::built_in()`: that direction learnt on all 11 days (the 9 scene days, 2024-08-10 and the clean 2026-10-10 card; 1,385 frames), stored in `engine/src/taste_prior.json` (`bench/scene_taste.py --export`). Taste is now always the faces and a head at equal weight: the person's own head once they have flagged enough, the built-in one until then. A frame without a face takes the head's score in the faces' place too, on the face frames' mean and spread (`taste::fill_faces`), so it reaches 5 and 2 stars as often as a face frame does.

Whole cull with no flags (the friend's case), mean AUC over days, and how often frames without people get 4 or 5 stars:

| | scene days AUC | no-people share of 4-5 stars (of picks) | people Shoots AUC | no-people share (of picks) |
|---|---|---|---|---|
| before | 0.56 | 0% (40%) | 0.56 | 0% (23%) |
| head blended, faces left level | 0.64 | 25% (40%) | 0.61 | 5% (23%) |
| **shipped: head blended, fills the faces too** | **0.63** | **39% (40%)** | **0.60** | **19% (23%)** |
| head only for frames without people | 0.62 | 38% (40%) | 0.56 | 17% (23%) |

The shipped way gives up 0.01 AUC against leaving no-face frames level in the faces term, and in return frames without people earn top stars in proportion to how often Greg keeps them. On his clean, unedited 2026-10-10 card the whole cull goes from 0.65 to 0.68; on the five people Shoots no day drops more than 0.03 (2024-10-19, 0.57 to 0.55) and 2024-08-10 rises 0.42 to 0.61.

Once the person flags five Picks and five Rejects their own head replaces the built-in one, exactly as before. For Greg's own Library that means this changes only how frames without faces are filled.

## Open

- The direction is learnt from Greg alone. Friends get his taste until their flags teach theirs; it reads composition and subject, which should travel better than his edit look, but nobody else's picks have tested it.
- Nine days is a small slice. More scene days with real culls (the gf-storage backups, unedited) would firm up both the number and the direction; rerun `scene_days.py`, `cull_features.py` and `scene_taste.py --export`.
