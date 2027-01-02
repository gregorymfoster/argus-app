# Argus

AI-native batch photo editing for the Mac. This glossary fixes the words we use for the photos, their edits and how they're judged.

## Language

**Library**:
The set of photos Argus manages together, with all their edits and judgments. On disk it is one folder the person chooses, which can move to another disk or Mac (ADR 0011).
_Avoid_: Catalog, collection, project

**Photo**:
One original image file (RAW, JPEG, HEIC, PNG or TIFF) imported into a Library. Argus never modifies it.
_Avoid_: Image, asset, picture

**Shoot**:
The Photos brought in by one Import, usually one outing. A Library holds many Shoots. Shoots can be **Combined** into one (Lightroom's Merge: select several in the sidebar, right-click): the earliest keeps its name unless renamed, every Photo keeps everything it carries, and originals stay where they are on disk (`Library::merge_shoots`).
_Avoid_: Session, event, folder; "merge" in UI copy (say Combine)

**Split**:
Where Import proposes that one card becomes two Shoots: a gap of an hour or more in capture time (a stray frame joins the nearer Shoot). The person can move or remove any Split before importing, and later move Photos between Shoots; every Photo belongs to exactly one Shoot (`engine::shoot_split`).
_Avoid_: Break, event boundary

**Shoot name**:
A Shoot's date and title with no spaces, `2026-10-18_Boat-Trip`, which is also its folder name. See docs/naming.md.
_Avoid_: Slug, folder name

**Keyword**:
A hierarchical tag on a Photo under one of five Facets (People, Places, Events, Activities, Subjects), such as `Places|Portugal|Lisbon`, written to XMP the way Lightroom does. The AI suggests them and the person confirms; the AI never adds People.
_Avoid_: Tag, label

**Person**:
Someone the person named in the People view. Faces across the Library are grouped by who they look like (on the Mac, never sent anywhere), and the person names a group once; every named face keeps the Keyword `People|<name>` on its Photo. The AI groups and asks ("Is this Maya?") but never names anyone. A face can also be hidden (a stranger, not someone to name).
_Avoid_: Contact, face tag, identity (except the `identity` Analyzer that makes the face vectors)

**Album**:
A saved search shown in the sidebar above the Shoots, like Lightroom's smart collections. It finds its Photos again each time, so it keeps up with Imports and new Keywords. A Photo can be in many Albums and stays in its Shoot.
_Avoid_: Collection, smart collection, folder

**Caption**:
One or two plain sentences on a Photo saying who, what and where, written to XMP as IPTC Description. The AI suggests one and the person keeps or rewrites it.
_Avoid_: Description (in the UI), alt text

**Open Photos**:
Choose individual files or a folder to go straight to Edit. The Library remembers each Photo and its Versions. Open Photos keeps the chosen set together for Edit and Export, even across Shoots, without changing Verdicts.

**Import**:
Bringing photos from a folder or memory card into a Library. One Import is one Run, then the work that follows it queued (previews, Analyzers, Auto, Backup places, the cull, Suggestions, Keywords, Prepare), the same from the app, the Queue and `argus import` (`tools::import::import_files`, 2026-11-08).
_Avoid_: Ingest, upload, sync

**RAW+JPEG pair**:
The two files a camera writes for one frame when it shoots RAW+JPEG. Import makes them one Photo, as Lightroom does: the RAW is the Photo and the camera's JPEG is kept beside it. "RAW only" skips the JPEG.
_Avoid_: Duplicate, sidecar

**Card**:
A camera's memory card as Argus sees it: a mounted volume with a `DCIM` folder. Import finds Cards by itself and shows which of their photos the Library already has.
_Avoid_: Disk, drive, SD

**Damaged**:
A file or Photo whose data stops being a photo: its header isn't a photo's (the card scan's `damaged`, never imported), or its RAW data turns to noise or another photo partway down (a Photo with the `integrity` Fact, badged in the grid). Usually a failing Card; Argus says so and tells the person not to format it.
_Avoid_: Corrupt, broken

**Recipe**:
The complete, versioned list of edit settings for one Photo, readable as one JSON document.
_Avoid_: Preset, develop settings, edit stack

**Version**:
One saved state of a Recipe. Every change creates a new Version, and undo returns to an earlier one.
_Avoid_: Snapshot, history entry

**Batch**:
The changes made together by one request or action (a cull, a Look change, applied Suggestions), undone together in one step.
_Avoid_: Transaction, changeset

**Sidecar**:
A copy of a Recipe written next to the original file. It is never the source of truth.
_Avoid_: XMP

**Override**:
A person changing something the AI decided, such as flipping a Verdict or moving a slider after an AI edit.
_Avoid_: Correction, feedback

**Analyzer**:
One specialist that measures something about a Photo (faces, eyes open, an embedding, sharpness), usually with a small offline model. Analyzers write Facts (ADR 0013).
_Avoid_: Plugin, detector, model (for the whole thing)

**Fact**:
What one Analyzer found about one Photo, stored in the Library and recomputed when the Analyzer or the preview changes. The cull and Suggestions read Facts.
_Avoid_: Feature, metadata, annotation

**Usage log**:
The Library's append-only record of what happened to each Photo: where it started, every AI take, what the person kept, flagged and exported. Never uploaded; benches and learning read it (docs/usage-log.md).
_Avoid_: Telemetry, analytics, history

**Usage reports**:
What the released app sends to PostHog so Greg can see how Argus is used: screens, the actions the person takes (counts and fixed words only), errors and a session replay with typed text hidden. Off in Settings › General. Never the photos themselves (ADR 0018).
_Avoid_: Telemetry, tracking

**Debug log**:
The Mac's record of how Argus ran, for tuning and fixing it: every command, Queue job and model request with its timing, and what the AI used. JSON lines in `~/Library/Logs/Argus/debug.jsonl`, rotated, never uploaded. Unlike the Usage log it is about the app, not the Photos.
_Avoid_: Telemetry, trace, analytics

**Resource meter**:
What the AI is taking from the Mac right now and since launch: CPU, memory, power and GPU for the Local model (Ollama), Claude and Argus itself. The first item in the Status bar, with a panel. The Status bar says it as one number, "AI is using 38% of the Mac" (Greg, 2026-11-29): the busier of the AI's share of every processor core and its share of the graphics chip; the panel keeps the parts.
_Avoid_: Activity monitor, stats, usage widget

**Status bar**:
The thin bar along the bottom of the window in every mode: the Resource meter and running work (Import, Export, AI cull, the Queue) on the left, the screen's own key hints in the middle, the app update on the right.
_Avoid_: Footer, activity center, tray

**Backup**:
A whole copy of a Library's database (Verdicts, Recipes, Looks), kept in the Library's `backups/` folder. Argus makes one a day and before every upgrade. Originals and previews are never in it. In the UI it is a "Database backup", to tell it from a Backup place.
_Avoid_: Snapshot, archive

**Disk compression**:
macOS's own transparent file compression, which Argus applies to the RAW originals copied into a Library (ADR 0021, `compress_originals`). Each file stays byte for byte the same ARW in every app and takes about 20% less disk when it was an uncompressed RAW. It runs after each Import and once a day in the background. Files read from elsewhere are never touched.
_Avoid_: Archive, shrink, convert

**Cloud original**:
An original kept only in a Google Drive place, its file removed from the Mac to free disk (ADR 0022). The Photo keeps its preview and everything it carries; Edit, Export and Denoise download the original back first, checked against the Photo's hash. Only originals Import copied into the Library can become one, and only after Drive confirms its copy. In the UI: "In Drive", "Free up space", "Download original".
_Avoid_: offloaded, evicted

**Backup place**:
A folder outside the Library, or the person's Google Drive, where Argus keeps a copy of it, such as an external disk, a network disk, or the Google Drive or iCloud Drive app's folder (ADR 0017). The copy has the Library's own layout and opens as a Library. Each place copies Edits only, Originals and edits, or Everything, and runs after each Import, daily, when connected, or by hand. It never deletes. Settings › Storage and backup lists the places. A place can also be the person's Google Drive itself, signed in once and uploaded through Drive's API, each file checked against Drive's MD5 (a **Google Drive place**, ADR 0020).
_Avoid_: Destination, target, sync

**Remove**:
Taking Photos or a whole Shoot out of the Library, as Lightroom's Remove does. Everything that belongs to them goes to the Library's `trash.db` for 30 days, so Undo or Restore puts them back exactly. The originals stay where they are unless the person also chooses to move them to the Trash.
_Avoid_: Delete (that word is for originals only)

**Preview**:
The JPEG Argus shows for a Photo in the grid and loupe, kept in the Library's `previews/` folder. Import first uses the camera's embedded JPEG so the grid fills fast, then Argus replaces it with its own render. A Preview can always be rebuilt from the original. An edited Photo also gets an **edited preview** (its Recipe rendered, under `previews/edited/`), kept on disk until the Recipe changes; like any cache it can be cleared.
_Avoid_: Thumbnail (except the Import dialog's quick look at files not imported yet), proxy, cache

**Drag preview**:
What the Edit screen shows while a slider (or a Mask handle, a crop, a wheel) is still moving: the Recipe rendered from the image already in memory, at the full 1536 px when this Mac draws that in time for 30 updates a second, and at 768 px otherwise. A 768 px one gives way to the full render 120 ms after the change rests. Lightroom does the same (Greg, 2026-11-09: "make the photo react in more realtime, even if only a proxy"). It is a render of the real Recipe, not an approximation (`domain/dragEdge.ts`). At rest on a Retina screen a sharper render, up to 3072 px, follows the 1536 px one (`domain/frameEdge.ts`).
_Avoid_: proxy, draft (in UI copy and docs)

**Export**:
Writing Photos out of Argus as new files (JPEG, TIFF, or the original with an XMP sidecar), named by the Shoot name and never overwriting anything. The originals stay untouched.
_Avoid_: Save, publish, render (render is what the pipeline does, at any size, for any purpose)

**Agent**:
Retired 2026-11-28 (ADR 0019): the chat panel that edited and culled through the tool layer on a large model. Don't name new code after it; say AI cull, Suggestions or the MCP server for what each does.
_Avoid_: Assistant, bot, copilot

**Provider**:
The model behind the AI jobs that use one (Keywords and Shoot names; Suggestions, Preset ranking and the cull's model check only when a cloud Provider is chosen): a local open-source model through Ollama (the default), the person's Claude subscription through the official `claude` CLI, or a cloud model on their own key (`ollama`, `claude-code`, `claude-api`; ADR 0006). `rules` is no model at all: what Suggestions and Preset ranking use locally (ADR 0019).
_Avoid_: Backend, LLM, engine

**Compute level**:
How much of the Mac a local Provider may take while it works: Gentle (the default, for when the person is at the Mac), Balanced or Full (overnight).
_Avoid_: Power mode, priority, performance

## Culling

**Cull**:
Sorting a batch of Photos into the ones worth keeping and the ones to drop. The AI suggests and the person confirms.
_Avoid_: Filter, triage, select

**Verdict**:
A Photo's cull outcome, as a Lightroom-style flag: Pick, Reject or Unflagged. The AI cull is cautious (Greg, 2026-10-20): it only proposes Reject, with a reason, for a plainly broken frame it rated 1 star, and leaves picking to the person, whose choice always overrides it. What an AI app flagged or rated stands over the AI cull too, in this cull and every later one (2027-01-01, **Proposed**, `Library::app_marks`).
_Avoid_: Maybe, status

**Rating**:
A Photo's Lightroom-style stars, 0 (unrated) to 5, set with the 0-5 keys. The AI cull suggests 1 to 5 stars for every Photo, judged against the rest of its Shoot, and the person's Rating overrides it. A Rating grades; a Verdict decides.
_Avoid_: Score, grade, stars (in code)

**Best Photos**:
The AI's ranked short list of a Shoot's strongest Photos, about one in ten and never two from one Stack, named after Lightroom's Best Photos view. The cull chooses them; Photos the person rejects drop out.
_Avoid_: Highlights, favorites, top picks

**Technical check**:
The cull's first stage: it says only whether a frame is technically broken (missed focus, shake, eyes closed, exposure beyond rescue), never which to keep (Greg, 2026-10-20). By default it is rules on sharpness against the Shoot and look-alike frames, with no model (`engine::technical`, Greg 2026-10-21); the local model can add its own rejects as a second opinion (`--check model`).
_Avoid_: QC, quality check

**Taste**:
The cull's second stage, how likely the person is to keep a frame that passed the Technical check. It comes from Facts, not the model (the main faces: smiles, and anyone who looks off; plus the Taste head, the built-in one until the person has flagged enough; a frame without a face takes the head's score in the faces' place), and sets the stars, the best frame of each Stack and the Best Photos (`engine::taste`).
_Avoid_: Aesthetics, quality score

**Doubtful frame**:
A frame the Technical check keeps but isn't sure of: soft, streaky as if shaken, or a main face's eyes shut without a laugh. A model's second opinion sees only these (`engine::technical::doubtful`).
_Avoid_: Borderline, uncertain

**Taste head**:
What the person's own Picks and Rejects teach Taste: the direction in the image embedding from the frames they reject to the frames they pick, learned afresh at every cull from their flags on other Shoots and on the Shoot itself, and from their edits on other Shoots (an edited frame counts as kept, an unedited one they didn't pick as dropped). It speaks once there are five Picks and five Rejects; the AI's own flags never count (`engine::taste::Head`). Until then the built-in Taste head, the same direction learnt from Greg's own culls, stands in (`Head::built_in`, docs/research/scene-taste.md). As the person flags, `rerate_shoot` refreshes the AI's stars from it (learn as you cull).
_Avoid_: Taste model, aesthetic model, classifier

**Taste judge**:
A model of which of two versions of the same photo the person prefers, learned from their blind picks between edits (bench only so far: `bench/taste_judge.py`). It picks among candidate edits without seeing the person's own edit. Not the Taste head, which ranks frames for the cull.
_Avoid_: Greg judge, reward model, critic

**Keepers first**:
A review order: the unflagged frames ahead of the person re-order as they flag, the likeliest keeper first by Taste (the Taste head learning from those flags), while what they have passed and the frame they are on stay put. The first pass offers one frame from each Stack before the rest. A Sort choice beside Lightroom's (`rerate_shoot` returns the `order`).
_Avoid_: Smart sort, AI order

**Signals**:
Cheap measurements of each Photo (sharpness within its Shoot, brightness, clipping) that the AI reads beside the image. Hints for its judgment, never a Verdict on their own.
_Avoid_: Scores, metrics

**Stack**:
A group of near-identical Photos (a burst or repeated shot) that get culled together, so only the best ones survive. Argus stacks bursts by itself (look-alike frames shot seconds apart, `engine::bursts`), and the AI cull joins its own Stacks to them. Cull mode (⌘2, or N on a Stack) shows one Stack at a time to keep its best frame or two, or several side by side (⇧↓), and merges Stacks the AI split (⇧M).
_Avoid_: Group, burst, cluster

**Mode**:
One of the four places the work happens, in the order of the flow (Greg, 2026-11-01: cull, then edit everything, then export), as Lightroom Classic has Library and Develop: Library (⌘1, browse freely: grid, Loupe), Cull (⌘2), Edit (⌘3, the Picks) and Export (⌘4). Every header starts with the mode switch, which names the four as words (Greg, 2026-11-29). Work (⌘5) is a screen for the heavy work, opened from the Status bar, not a step in the switch.
_Avoid_: Module, tab, step

**Moment**:
What Cull mode shows at once: one Stack (best frame first), or a short run of single frames between Stacks (up to six), so every Photo of a Shoot comes up exactly once. ↵ ends a moment and logs it to the Usage log as a choice set. A moment is named by when its first frame was shot ("2:14 PM"), not by a number (Greg, 2026-11-29); "Moment 7" shows only when a Photo has no capture time.
_Avoid_: Group, page, batch

**Round**:
One more pass of Cull mode over the keepers of the last (Greg, 2026-11-01: "I like recursive culling passes"). Pass 1 flags every Photo. Round 2 restacks the Picks into Moments and goes through them again, Z keeping and X cutting; Round 3 runs over Round 2's keepers, and so on. A cut never takes the Pick away, it only stops the Photo going further, so a Photo's Round is how far it got (R2, R3 on its tile; the Library filters by it). Stars stay the person's own.
_Avoid_: Pass 2 (in the UI), second cull, re-cull

**Moment rail**:
Cull mode's left column: the Shoot's Moments in order, with how far the cull has got.
_Avoid_: Sidebar, queue

**Picks rail**:
Edit mode's left column: the Shoot's Picks in the order to work through them. Shoot matches waiting to be accepted come first (Accept all is one Undo), then Picks with no edit yet, then the edited ones. ⌘← and ⌘→ in Edit follow it.
_Avoid_: Filmstrip, sidebar, to-do list

**Contact sheet**:
Small previews of every Photo in a Shoot, in time order, with their Stacks and signals. A model reads it so it judges each Photo against the whole Shoot.
_Avoid_: Overview, summary, context dump

## Editing

**Look**:
A shared creative style (color grade, contrast, mood) applied across a set of Photos so they read as one shoot.
_Avoid_: Preset, filter, style

**Shoot look**:
A Shoot's style, spread from a hand-edited hero to the rest of the Shoot with **Apply look** (⇧⌘A in Edit, 2026-11-01): a popover shows every frame as it will look, each matched to its own light (the Shoot match), and Apply writes it on the ticked frames as one Undo. Quick fixes and AI Masks (Brighten faces, Enhance sky) are found again in each frame; frames edited by hand, crops, spots and drawn Masks stay as they are. (Replaced Lock look and the Shoot look strip.)
_Avoid_: batch edit, sync

**Apply popover**:
The one way an edit reaches more than one Photo (Greg, 2026-11-02): a popover from the button or key that starts it draws every Photo as the edit will leave it, with a tick on each to leave it out (Photos edited by hand start left out), and Return applies the ticked ones as one Undo; Esc changes nothing. Apply look, Crop & straighten, Paste and Sync settings, Cull's Apply this edit, Auto on a selection or Shoot (with each noisy RAW's AI Denoise named), Cull's A (the first Suggestion on each), Crop like this, Sync to Look (where a Photo left out keeps how it looks now and comes off the Look) all use it; an edit on one Photo still applies at once (`ui/ApplyPopover.tsx`, engine `apply_preview`).
_Avoid_: batch dialog, review queue, Accept all

**Crop & straighten**:
The AI's straighten and crop for the frames of a Shoot, reviewed in one Edit popover (⌥⌘R) laid out like Apply look: only frames with something to fix show, each as it would look; untick to leave one out, and Apply writes the rest as one Undo that changes only the crop. A straighten (0.7° to 3.5°) only where a horizon over water or architecture shows the lean; "Straighten + crop" also punches in where the people sit loose, off by default. Frames already cropped are never touched (`engine/src/framing/`).
_Avoid_: auto crop, recompose, framing (in the UI)

**Rotate**:
Lightroom's Rotate Left and Right (⌘[ ⌘], Photo › Rotate in the menu bar, the grid's right-click menu, and the Crop panel): turns Photos a quarter at a time, the whole selection in the grid as one Undo. Non-destructive, it is `crop.turns` in the Recipe (quarter turns clockwise), applied before straighten and crop, which turn with it; every preview and export follows. A Rotate alone isn't a crop, so Crop & straighten and Crop offers still treat the Photo as uncropped (Greg's friend, 2026-11-30: "no way to rotate a photo 90deg").
_Avoid_: orientation (that's the camera's EXIF tag, applied at decode)

**Crop offer**:
"Crop like this": after the person crops a Photo by hand, the same crop offered as a Suggestion to the frames of its Shoot with the same shape shot within 2 minutes of it (or folded into a Shoot match already waiting there). Accepting one changes only the crop.
_Avoid_: recompose, auto crop

**Correction**:
A per-Photo adjustment (exposure, white balance, light on faces) that brings each frame to the same baseline under a Look.
_Avoid_: Auto fix, adjustment

**Exemplar**:
One of the person's own finished hand edits of a similar scene (nearest by embedding), shown to the model beside a fresh Suggestion so its takes lean toward the person's taste. Up to two per Photo (`engine/src/exemplars.rs`).

**Suggestion**:
A complete edit (sliders, Masks, crop and straighten) the AI proposes for one Photo, usually two or three to tab through, each with its own character (Natural, Punchy, Bright, then Moody, Black and white and Airy) under that name. It changes nothing until the person accepts it, at its Amount, which saves it as a new Version.
_Avoid_: Proposal, auto edit, preset, take or AI take (in UI copy; Greg, 2026-11-29)

**Take**:
One Suggestion as the Edit strip shows it (Take 1, 2, 3), named by its character (Natural, Punchy, Bright, Moody; `suggest.rs` CHARACTERS). The take the person accepts is the kept take, which the Usage log and the Style profile learn from.
_Avoid_: Option, variant, attempt

**AI app**:
The person's own Claude or ChatGPT (or another MCP client) editing in Argus through its connector, on the plan they already have. Argus calls no model for it. In the UI, use the app's name when it's known: "Claude suggests this" (`engine/src/ai_apps.rs`).
_Avoid_: Assistant, agent, AI editor, bot

**Rule**:
Something the person requires of every AI app in this Library, which Argus enforces instead of leaving it to a prompt: no added blur, a smallest export size, a close look before saving, the person choosing the style. Set in Settings or with `argus rules`; it never limits the person (`engine/src/library/rules.rs`).
_Avoid_: Policy, permission, guardrail, preference

**Brief**:
A job an AI app has in hand: these Photos of one Shoot, the kind of edit and the person's note. The person hands it over from Argus (**Hand to AI** in the UI) or the app starts it once they've agreed in a chat. One is open at a time; while it is, Argus shows the app's progress and can pause it or undo it all (`engine/src/library/briefs.rs`).
_Avoid_: Task, session, request, job (a job is the Queue's)

**Whole flow**:
The default Brief, when the person doesn't ask for something else (Greg, 2027-01-01): find the keepers if there are no Picks, show three styles, edit every Pick in depth, then export them at full size and top quality to their folder and Apple Photos. The last step is the Brief's **Delivery**: export settings and photo apps, never a smaller size (`engine/src/library/briefs.rs`).
_Avoid_: Pipeline, full edit, autopilot, one-click

**Ask**:
Edits an AI app puts in front of the person in Argus, full size, for one answer: a few styles to choose between, or finished Photos to check. It keeps each edit as it was shown, and a new one takes the place of one still waiting (`engine/src/library/briefs.rs`). The person answers in Argus, or in the chat, and the app passes their words on (`answer_from_chat`).
_Avoid_: Question, approval, prompt, Pick (a Pick is the flag; the person chooses a style)

**Draft**:
A named edit an AI app keeps beside a Photo's saved edit while it works ("Natural", "Editorial"): a complete Recipe, from the saved edit, the original, Auto or another Draft. It lasts across sessions and shows nowhere in the Photo until it becomes a Suggestion or the saved edit, which both keep its name, and it can't replace an edit the person made after the Draft began (`engine/src/library/drafts.rs`).
_Avoid_: Virtual copy, snapshot, branch, Take (a Take is a Suggestion the person is shown)

**Proofs**:
One labelled image that sets edits side by side, a row per Photo and a column per edit, so whoever is choosing (the person or an AI app) compares them at the same size and framing (`engine/src/board.rs`).
_Avoid_: Contact sheet (that shows a Shoot before editing), collage

**Finding**:
A place in an edit worth a second look, with where it is and what probably caused it: a person who looks cut out, a seam or halo at a Mask's edge, skin smoothed over, noise lifted out of the shadows, highlights newly blown. It is measured, not a judgment of taste (`engine/src/edit_check.rs`).
_Avoid_: Error, defect, issue, warning

**Cut-out**:
Someone who looks masked and pasted in, because a Layer that stops at their outline lights them apart from the wall or person beside them: the wall darkened right up to their hair, or a face lifted off its neck. A clean Mask edge doesn't prevent it; light in a room falls on both alike. `inspect_edit` measures it, and a Rule keeps an AI app from saving one (`engine/src/edit_check.rs`).
_Avoid_: Halo (a glow along the edge), sticker, selective edit

**Adaptive layer**:
What every fresh Suggestion starts from on top of Auto, like Lightroom's Adaptive presets: a little presence (Clarity, Texture, Dehaze) and, through the AI Masks for what the Photo has, the people lifted, the background let down a touch and a bright sky held.
_Avoid_: Base edit, auto masks

**Amount**:
How strong a Suggestion is applied, 0-150%, as on a Lightroom preset: 0 is the Photo as it is, 100 the Suggestion, and every setting moves in proportion.
_Avoid_: Strength, intensity, opacity

**Style profile**:
How the person usually finishes a take they kept, learned from the Usage log: the median change to each global slider on the Photos they exported from a kept take, shrunk while there are few. Fresh Suggestions add it on top of every take, so the AI drifts toward the person's own edits; it is empty until they have exported at least three.
_Avoid_: Preset, taste model, personal Look

**Edit head**:
What Auto sets, learned from how the person finishes their own edits: a small regression from cheap facts about the unedited Photo (brightness, clipping, colour cast) and its scene (how bright the faces, people and sky sit, and whether the light is behind them, from the Mask models) to the Basic sliders (`engine::edit_head`). Two ship, both trained on Greg's edits: one for RAWs (`bench/raw_auto.py`) and one for Photos the camera already developed, such as JPEGs (`bench/jpeg_auto.py`). Each Library then learns its own on top of the RAW one from the RAWs the person exports, counting only edits finished on today's rendering (`learn_edit_head`). The Style profile is its constant cousin, learned from kept takes.
_Avoid_: Edit model, style model, auto style

**Review round**:
One pass in which the AI looks at its own Suggestions rendered, with their light measured in numbers, and fixes each one's biggest remaining problem. Off at every Compute level since 2026-10-20, when benches saw them make takes slightly worse; a variant's `rounds` or `ARGUS_REFINE_ROUNDS` turns them on.
_Avoid_: Iteration, self-critique, refine step

**Hero Photo**:
The Photo the person edited by hand and wants the rest of the Shoot to match ("apply to the rest"). Its style becomes a Look, and every other Photo gets matched Suggestions under it.
Argus can suggest which Photos to make the heroes (tool `suggest_heroes`): the Shoot's most typical frame for one, the frames that leave the Shoot match least unsure about the rest for more.
_Avoid_: Reference image, master, source

**Shoot match**:
The first matched Suggestion of "apply to the rest" on a RAW, worked out without a model call: the style of the Hero Photo and the Shoot's other hand-edited Photos (the most alike counting most), moved for this Photo's own light and scene the way the person's edits move from frame to frame inside a Shoot (`engine::shoot_match`, fitted by `bench/raw_auto.py`). White balance goes by the light: a Photo shot in the same light as an edited one is drawn to the colour the person chose there, whatever the camera read. It sits under the hero's Look as the Photo's own Basic sliders; the model's matched take follows it. Once the person has edited a RAW of a Shoot by hand, every Pick and likely keeper they haven't edited gets one on its own in the background (a pre-edit, edit as you cull: `engine::pre_edit`), with the hero's other settings brought along as Sync brings them.
_Avoid_: Smart sync, auto sync, style transfer

**Queue**:
The AI work waiting to run in the background (Suggestions, "apply to the rest", culls), kept in the Library so it survives a quit, and worked at the Compute level. Each item in it is a job of one kind (`jobs::KINDS`, the `jobs` table, `enqueue_job`). The app works it in two **lanes**, each one job at a time: the main lane takes every kind but Denoise in priority order, and the side lane takes only Denoise, which steps aside while the language model is answering (2026-11-27, ADR 0016).
_Avoid_: Tasks, jobs list, pipeline

**Run**:
An Export or Import recorded in the Library as it goes, Photo by Photo, so closing the lid, a quit or a crash part way never loses it (Greg, 2026-11-02). A run its process left behind is finished by the Queue on the next start (`resume_run`), from the Photo it reached and each file written once; an Import whose card went away waits for the card ("Paused: card not connected"). A Queue job that fails across the Mac's sleep is queued again as "Paused while asleep". Whoever drives a run takes it with `drive_run`, which holds the Mac awake and marks the run as this process's, and ends it with one `RunEnd` (Done, Paused or Failed); a run dropped without an ending is recorded as interrupted and lets the Mac sleep (2026-11-08) (`engine::library::Run`, `LiveRun`, `start_run`, `drive_run`, `list_runs`, `jobs.interrupted`).
_Avoid_: Session, task, transfer

**Prepare**:
The heavy work for a new Shoot done up front, so the person can walk away and come back to a Shoot where nothing waits (Greg, 2026-11-02): previews, the Analyzers, the cull, then a denoised base for each noisy likely keeper. On Import, model Suggestions wait until the person Picks a Photo. They can still request Suggestions for any selection. Import starts it by itself. Its jobs go first in the Queue, skip the idle and overnight holds and run at Full while the Mac is kept awake; "Cull now" drops it to the Compute level. Keywords and the backup wait for Finish (`engine::prepare`, `prepare_shoot`, `prepare_status`).
_Avoid_: Processing, baking, ingest

**Run it all**:
The standing "do the hard work now" action (⇧⌘R): every job the Queue is holding for idle time or overnight runs now at Full, keeping the Mac awake, until the Queue is empty (`set_queue` `run_now`).
_Avoid_: Run now, force run, boost

**Finish**:
The last step of a Shoot: Keywords and a backup to every connected Backup place, run now like Run it all, beside the Export (`finish_shoot`).
_Avoid_: Wrap up, close Shoot

**Work mode**:
The full-screen mode (⌘5) for all background work, the Queue and the work running beside it (Import, Export, AI culls): Prepare's stages and when it will be ready, a timeline, what the Mac is doing, the running and waiting jobs, Run it all and Finish. The Status bar's Background work popover is its quick look.
_Avoid_: Queue screen, activity, jobs view

**Plan**:
What an AI app's edit of one Photo is for, written before any slider moves: what leads, where the light comes from, what goes quiet, how it should feel, and where the frame's middle lightness sits. Kept with its Draft; the `plan_first` Rule asks for one (`engine/src/library/drafts.rs`).

**Light reading**:
What an edit's light does, measured on its render in CIELAB lightness (L*, 0 black to 100 white): the frame's middle and brightest, the share near white, each face's lightness and light side, and rivals, areas brighter than every face (`engine/src/light_read.rs`, tool `read_light`).

**Fresh review**:
A second AI's verdict on one finished edit, keep or redo, given without the plan or the editor's reasons: it sees only the whole frame and a 100% close up of the main face and its edges. Kept per exact edit, like an inspection (`engine/src/critic.rs`, tool `review_edits`, Rule `fresh_review`).

**Reference**:
A few pictures the person loves, by a photographer or of their own, kept in the Library and measured into Targets: the range their light and color span. An AI app edits toward it Photo by Photo (`fit_reference`); it is never trained on and never becomes a Preset (`engine/src/references.rs`).

**Mask**:
A region of a Photo (subject, face, skin, hair, sky, background, chosen parts of one person, or one drawn by the person as a brush, linear or radial shape) that a local adjustment applies to. A Recipe stores how a Mask is made, never its pixels. A People Mask is Lightroom's Select People: any of face skin, body skin, eyes, teeth, hair or the whole person, for one person or everyone. A Mask can also be a range: the tones (Luminance range) or colours (Color range) of the Photo as it renders, or its distances (Depth range: far to near, from the depth map). Like Lightroom's, a Mask combines more Masks into itself as components, each one added, subtracted or intersected, and has an Amount (0 to 200%) that scales its whole local adjustment.
_Avoid_: Selection (in Deep mode each one is a Layer)

**Deep mode**:
Photoshop-level work on one Photo, entered on purpose (D, or the AI's `open_deep`) and left with Esc: the Layers panel, selection tools and retouching layers over the same Recipe Edit uses. A screen, not a different kind of edit.
_Avoid_: Advanced mode, Pro mode, Photoshop mode

**Layer**:
One entry in a Recipe's local list as Deep mode shows it: a Mask, an adjustment, and how it sits on what's under it (Blend mode, Opacity, hidden, group). Edit's Masking panel shows the same entries as Masks.
_Avoid_: Adjustment layer, local (in UI copy)

**Blend mode**:
How a Layer's result combines with what's under it: Normal, Multiply, Screen, Overlay, Soft light, Luminosity (its tones only) or Color (its colour only), as in Photoshop. Normal Layers that overlap add up in any order, as Lightroom's Masks do; the others act on the picture below them.

**Opacity**:
How much of a finished Layer shows, 0 to 100%. Different from Amount, which scales the adjustment itself (Lightroom's Mask Amount) and can go to 200%.

**Local adjustment**:
Slider changes that apply only inside one Mask, on top of the global sliders.
_Avoid_: Layer, local edit

**Spot**:
One circle of Lightroom's Heal or Clone tool: pixels copied over a small blemish, stray hair or dust speck from a source circle elsewhere in the same Photo, which Argus picks and the person can drag. Heal blends the copy into the light and colour around the spot; Clone copies it exactly. Nothing is generated, and a Spot is small (up to 15% of the long edge), so it never removes whole objects.
_Avoid_: Healing brush, patch, object removal

**Retouch**:
Natural people fixes that never move a pixel: skin smoothing, **Even tone** (blotchy colour in skin evened out, light and texture kept), **Even light** (the light and dark patches in skin evened out, as a retoucher's dodge and burn does, with pores, lines, stubble and grain kept), brighter eyes, whiter teeth and light on faces.
_Avoid_: Beautify, filter, face tune

**Prescription**:
The few techniques one Photo calls for, each with the reading behind it, a place to start and what to check after (a falloff for a window brighter than every face, Quiet for named distractions, a depth Mask for haze, retouch on a close face, Glow when backlit). read_light returns it as `prescribe`; a technique with no reading behind it is left to the style or the person.
_Avoid_: Recipe (that is the saved edit), suggestion, auto

**Blemish finder**:
Proposes Heal Spots for passing marks on a close face (a spot, a red bump), found as small round places redder and darker than the skin around them. What is only darker and brown is a mole or a freckle, part of the person, and is never proposed; nor is anything on eyes, brows, nose or lips, or a line that carries on (a crease, a beard's edge). The find_blemishes tool; it proposes, the person or AI adds.
_Avoid_: Auto retouch, skin cleanup

**Under-eye**:
Lifting the dark, often violet crescent under each eye toward the cheek below, as a retoucher's dodge does, keeping lines, pores and lashes. Each pixel is lifted only as far as it is darker than the cheek and only where its colour is the cheek's, in a soft ellipse that fades out before the lash line. A Retouch slider, 0..100 (Under eyes).
_Avoid_: Eye bags, concealer

**Upright**:
Standing up verticals that converge because the camera was tipped up at a building or down at a room, as Lightroom's Transform › Vertical does. An Optics slider in degrees, the keystone: how far the verticals at the frame's two edges lean apart, + when they meet above the frame. Auto straighten measures it from architecture on both sides of the frame, and a Prescription starts at most of it.
_Avoid_: Perspective, keystone (the measurement, not the tool), transform

**Quiet**:
Taking the shout out of what pulls the eye from the subject (a white sign, a red cup, a lit window at an edge). Each thing is pulled toward its own surroundings in light and colour, most near the frame's edges and not at all by the faces and the subject, so nothing around it darkens and there is no smudge. An Effects slider, 0..100 (Quiet distractions); read_light names what it would quiet.
_Avoid_: Declutter, remove distractions (that is Remove), burn

**Glow**:
Light spreading softly from the bright parts of a Photo into what is around them, as a diffusion filter or an Orton print does: subtle on backlight and window light, dreamy when high. Made in linear light and laid on with Screen, so it never clips. An Effects slider, 0..100. Not Halation, which is film's red fringe round lamps only.
_Avoid_: Bloom, soft focus, Orton (as a name)

**Light pools**:
A wide, warm pool of light around the faces of a Photo while the rest of the room falls darker and a little less colourful, as a lamp would light it. It spreads over about four face widths and crosses people and walls alike, so nobody looks cut out (Greg, 2027-01-01: masking around people "looks a little bit too fake"). An Effects slider, 0..100.
_Avoid_: Spotlight, subject brighten, vignette

**Face light**:
The light already falling across each face, made stronger: the lit side a little brighter and the shaded side a little darker, fading out over about a face width into hair and wall. It never adds light from a direction that wasn't there. An Effects slider, 0..100.
_Avoid_: Relight, contour, dodge and burn (that is done by hand with Masks)

**Keep skin tone**:
A slider (`keepSkin`) that gives skin-coloured pixels back their own hue and saturation, as shot, under the person's colour moves (white balance, calibration, the mixer, curves colour, grading, film), keeping the grade's lightness. A colour range, like the Color mixer on orange, so no Mask and no outline (`pipeline::keep_skin`).

**Skin match**:
Every face's skin colour moved a little towards the group's, for people lit by different lamps. Brightness and texture stay; skin far from a face changes with it. Different from **Even tone**, which evens blotches within one face. An Effects slider, 0..100.
_Avoid_: Even skin (the Quick fix), skin tone correction

**Analysis**:
What the local Mask models found in a Photo (people, skin, hair, sky, faces with their eyes and mouths), made once from its preview and cached.
_Avoid_: Detection, segmentation result

**Denoise**:
Lightroom's AI Denoise: a learned model (SCUNet) runs once over a RAW's full-size image in the background and the result is kept as the Photo's denoised base in the Library's cache. The Recipe's Denoise Amount (0-100, 0 is off) blends that base over the plain image, so the slider moves instantly once the base exists. The base comes in three sizes, because Denoise is made at the size it is looked at (Greg, 2026-12-15): the **view-size base** is the Edit view's own 1536 px image, 35 model tiles of a 61 MP frame's 1,080, made first by Prepare and when a Photo is first opened, and every view up to that size keeps taking its Denoise from it; the **half-size base** (2026-11-27, 280 tiles) is made when a zoom goes past the view size, ahead of the **full-size base**, which is made when a zoom goes past half size (behind the open Photo's work), or on an idle Mac for a Pick, and is what a 1:1 view and an export use (an export makes it when missing). Opening a Photo at Fit never makes the bigger two (2026-12-12). Until they exist a zoomed view shows the best base so far scaled up, softer. RAW only. Separate from the manual Noise reduction sliders. **Auto Denoise** is the AI setting that Amount itself: Auto, Suggestions and Shoot match give each noisy RAW the Amount its measured sensor noise calls for (none on a clean frame), and never override one the person set. An AI-set Amount's base is made when the person opens the Photo or exports it; Prepare makes the view-size base ahead for every noisy likely keeper, and a noisy Pick's base is also made ahead while the Mac is idle, so editing never waits on Denoise. Bases made ahead fill a 10 GB cache, dropping bases unread for a day to make room (2026-12-12). A base made ahead waits while the Mac is busy with other work (the Queue says "Denoise waits for a calmer Mac") and is never made on the CPU; the open Photo's Denoise always runs, and its full-size base doesn't wait for an idle Mac.
_Avoid_: Noise reduction (that's the manual sliders), enhance, clean up

**Lens Blur**:
Lightroom's Lens Blur: a fake shallow depth of field. A depth model (Depth Anything V2 Small) estimates how near each pixel is, once per Photo and only when Lens Blur is first turned on, and the render blurs whatever lies outside the focal range with a bokeh shape (Circle, Bubble, Blade or Ring), more the further from it. The focal range is the Subject's depth by default, or a Custom range picked on the depth bar or by clicking a point. Refine brushes paint what stays sharp (Focus) or goes to the background (Blur). A Recipe setting and a Settings group; it never invents pixels.
_Avoid_: Portrait mode, bokeh filter, background blur (that's a Mask with negative Sharpness)

**Film color**:
A slider that shows the finished colours as colour negative film on warm paper would: lights pale toward the paper, reds lean to gold, black and white soften, skin and brightness stay. Last of the colour steps, for the whole Photo.
_Avoid_: Film look, emulation, filter, LUT

**Halation**:
The faint red-orange glow film has around a bright light, where light comes back off the film's base. Only what is next to a lamp glows.
_Avoid_: Bloom, glow effect

**Grain**:
Film grain: small changes in how dense the picture is, strongest in the midtones, nearly gone in white and black. Its size is a share of the frame, so a Photo has the same grain on screen and in an Export.
_Avoid_: Noise (that is the camera's, and Denoise removes it)

**Auto**:
Lightroom's Auto button: Exposure, Contrast, Highlights, Shadows, Whites, Blacks, Temp, Tint and Vibrance set from what a small render of the unedited Photo shows, by the **Edit head** (deterministic, no language model). White balance stays as shot; the white balance menu's own Auto moves a cast a third of the way to grey. It replaces only those sliders and keeps the rest of the Recipe. It also adds the **Quick fixes** (the Edit panel's one-click Enhance sky, Brighten faces, Even skin and Lift shadows) that the Photo clearly needs, each at a gentle Amount (30 to 70%) read off the Photo as Auto left it: Brighten faces for faces sitting in shadow, Even skin for a face close enough for skin to show, Lift shadows for near-black shadows in a bright enough frame (Greg, 2026-11-02). Auto never adds Enhance sky: on Greg's bench edits it took skies away from how he edits them. They show as ticked chips with their Amount, one click takes one off, and a fix already on stays at its Amount (`engine::quick_fixes`).
_Avoid_: Auto-enhance, magic fix

**Settings group**:
One of the groups Copy, Paste and Sync settings move between Photos, as in Lightroom's Copy Settings dialog: White balance, Light, Color, Effects, Detail, Optics, Calibration, Retouch, Lens Blur, Masks, Spot removal and Crop (`engine/src/paste.rs`). Pasting a group replaces those settings on the target and leaves the rest of its Recipe alone.
_Avoid_: Category, section

**Profile**:
How Argus turns a RAW's light into a picture before any slider moves, and what each Light and Color slider then does: camera colour, contrast curve and colours, fitted to Greg's own Lightroom edits (`engine/src/develop/profile.json`, ADR 0023). One for every Photo; it isn't something a person picks. It is fitted on the A7R V, and every other camera is turned into that one first.
_Avoid_: Look (that's a creative style), camera profile

**Process**:
Which rendering a Recipe's values were made for (`global.process`). None means today's; 1 is the one before the Profile (until 2026-12-31), so a Version saved on it looks exactly as it did for as long as that rendering stays in Argus (ADR 0023). Never a setting a person picks.
_Avoid_: Process version, engine version

**Lens corrections**:
Distortion, vignetting and chromatic aberration fixes taken from the lens data the camera writes into each RAW (Sony ARWs; `engine/src/lens.rs`), in place of Lightroom's lens profiles. The Recipe's `lensCorrections` is Off (the default, as in Greg's Lightroom), As camera (what the camera did to its own JPEG) or On. A DNG whose maker built corrections in, such as a Leica Q's, always gets those (`engine/src/dng.rs`), as in Lightroom.
_Avoid_: Lens profile (we have no profile database)

**Preset**:
A one-click starting point from the Presets tool, as in Lightroom: a built-in set of settings in a group (Essentials, Portrait, Film, Black and white...; `engine/presets/builtin.json`), or an adaptive one that adds a Mask the engine finds by itself (Subject, Sky, People). Applied at an Amount (0 to 200%), its numbers add to the Photo's Recipe, so it stacks on Auto, and the Recipe remembers what it changed so it can come off again. Unlike a Look, it belongs to no Shoot and is copied into the Photo's Recipe. The AI suggests an order of Presets per Shoot ("Suggested for this Shoot"), a suggestion, never applied by itself. The person's own Presets (group Yours) are saved from a Photo with Create Preset (⇧⌘N): they hold the Settings groups the person ticks, set those settings instead of adding to them, and live in the Library.
_Avoid_: Filter, style
