# Argus over MCP

The Mac app, CLI and MCP server share one Library and one editing engine. The helper speaks stdio to the client that started it. It opens no network port. The client can send tool results, including previews, to its model provider. Choose a client you trust with the Photos and the Library.

## Connect Claude or ChatGPT

The person's own app does the thinking, on the plan they already pay for. Argus calls no model and holds no key.

- **Claude for Mac:** `argus connect claude` writes a desktop extension, `Argus.mcpb`. Open it and press Install in Claude. The extension only starts the helper inside `Argus.app`, so it never needs an update.
- **ChatGPT for Mac and Codex:** `argus connect chatgpt` adds Argus to `~/.codex/config.toml`, which both read, and leaves the rest of the file as it was. Quit the app and open it again. The app offers Argus in its Codex and Work chats only. A plain chat can't reach a program on the Mac ([openai/codex #38162](https://github.com/openai/codex/issues/38162), still open 2026-12-30), and Hand to AI opens a Codex chat.

`argus connect` alone says which are on this Mac, which are set up and when each last started the helper. The code is `engine/src/ai_apps.rs`.

The helper is `/Applications/Argus.app/Contents/Resources/bin/argus`. Any other MCP client can start it as `argus mcp`, for example `claude mcp add argus -- /Applications/Argus.app/Contents/Resources/bin/argus mcp`. It serves the Library open in Argus. When the person opens another one, the next call says so and nothing runs there until the client asks for `start_here`, because Photo ids mean other Photos in it. `--library DIR` stays on one Library instead.

An AI app keeps its helper for as long as it's open. When Argus updates meanwhile, the helper starts the new version's and passes every call on to it (`cli/src/handover.rs`), unless that would upgrade the Library under the Argus from before the update: then it goes on itself until the person restarts Argus. The next call asks for `start_here` again, so the AI reads the new guide. The person never restarts the AI app.

With `--compact` the client sees the tools for a typical Shoot and three ways to reach the rest. Ask `find_tools` with a `query` in plain words, such as `crop tighter`, or the exact `name` of a tool such as `import_folder`. The search (`cli/src/find.rs`) weighs each word by itself, returns the eight best with their opening sentence, and gives every name when no word matches. Read its schema. Pass `{name, arguments}` to `read_tool` for a read or `run_tool` for a write. Omit `--compact` to list every tool up front. From the shell, use `argus tools --query mask`, `argus describe add_mask` and `argus tool NAME JSON --library "$library" --out preview.jpg`. JPEGs go to files or MCP image parts.

The Mac app runs the Queue. To run queued work with the app closed, set `ARGUS_QUEUE=on` for the helper. This can also start pending deliveries. If Claude doesn't show Argus, look at `~/Library/Logs/Claude/mcp-server-argus.log`: the helper writes a line there when it starts, and its errors.

## What the app knows without a skill

Connecting is all the person does. `start_here` returns the guide (`engine/src/guide.md`): how to agree on the Photos, cull, choose a style together, edit each frame, check it at 100%, work in Layers, and export. It comes with the Brief if there is one, the Rules, the newest Shoots and the styles the person chose before.

A tool result carries it because nothing else reaches every app. Claude's own app drops a server's `instructions` ([claude-ai-mcp #93](https://github.com/anthropics/claude-ai-mcp/issues/93), still open 2026-12-30), Claude Code cuts them and every tool description at 2,048 characters, and Codex 0.180.0 shows its model about the first 250 of `instructions` and finds the tools by search. So the helper refuses every other tool until `start_here` has been called, and again after 20 quiet minutes, because Claude's app keeps one helper for all its chats. Change how the AI apps work by editing the guide, not a prompt somewhere else.

## What the person is asked to approve

An AI app decides from each tool's hints whether to ask before a call. ChatGPT asks about every write that is destructive or open to the outside, and takes a missing hint as yes, so `hints` in `cli/src/mcp.rs` answers both for every tool. A Draft, a style question or a saved edit runs without a prompt: it stays in the Library, the Rules hold it, and Undo takes it back. Writing files, sending Photos anywhere, `undo_batch` and `run_tool` still ask.

ChatGPT speaks the 2026-07-28 protocol, which has no handshake, so who is calling is read from each request. ChatGPT also shows its model only about 48,000 characters of one reply and drops the middle of a longer one without a word; Claude's apps stop at about 150,000 characters, and at 1 MB with pictures. `reply` in `cli/src/mcp.rs` fits every answer to the app that asked: a longer read is refused and says how to ask for less, as `list_photos` with `limit` and `offset`, and pictures that are too big together are saved smaller (`board::fit_answer`). Claude's app gives up on a call after 4 minutes and ChatGPT after 5, so a call that takes more than 100 seconds (a big Export) answers "still working" with how far it is, carries on, and `read_tool` with the same tool and arguments waits for its answer (`cli/src/slow.rs`). Waiting goes through `read_tool` because ChatGPT asks the person before each `run_export`. `just codex-check` plays a short job through the real Codex program in about 2 seconds, without an account.

## A job in Argus

A **Brief** is what the person handed over: these Photos, this kind of edit, this note. They start one with **Hand to AI**, which opens Claude or ChatGPT with a message ready to send, or the app starts one with `start_brief` after they agree in a chat. While it's open, the Status bar shows how far the app has got and the last things it did, with Pause and Undo all. The default job is the **whole flow** (Greg, 2027-01-01): it ends by exporting every saved Photo, without a question, as the Brief's Delivery says (`brief.export` in `start_here`: the person's folder and photo apps, full size, JPEG under 15 MB). Hand to AI passes the person's Export settings; `start_brief` uses their last Export's folder, or `~/Pictures/Argus/Exports`, with Apple Photos, unless given `export: false`. It runs headless too (Greg, 2027-01-01: "make it so ai can drive the whole thing headless"): the app shows the Drafts in the chat as well, and when the person answers there it passes their reply on with `answer_from_chat` (their words verbatim, shown in Argus's steps), which the `ask_style` and `samples_first` Rules count like a tap. Deliveries to photo apps still wait for the window's Queue.

An **Ask** is the app putting Drafts in front of them. `ask_person` shows up to 4 edits of up to 6 Photos full size in Argus, brings the window forward if the person is still in the AI app, and returns at once; `read_answer` waits up to 50 seconds for the answer. The Ask keeps the Recipes as they were, so the answer is about what they saw (`formal/Asks.tla`). The code is `engine/src/library/briefs.rs` and `engine/src/tools/briefs.rs`.

## The person's Rules

What an AI app may do in a Library is up to the person, not the prompt. Argus holds every call that comes through `call_agent` (MCP and the CLI's agent commands) to the Library's Rules, and never the person's own window. The code is `engine/src/library/rules.rs`; `agent_status` shows them as `rules`.

| Rule | Starts | What happens |
| --- | --- | --- |
| `no_added_blur` | on | An edit, Draft or Suggestion with more Lens Blur than the saved edit has is refused. Keeping the person's blur, turning it down and Undo are fine |
| `min_long_edge` | off | Exports get it as `min_long_edge`: every file is at least that long after cropping, enlarged if need be (`enlarged` in the reply). A smaller size is refused unless `allow_small` is true, for when the person asked for one |
| `inspect_first` | on | `commit_drafts` with `apply` saves nothing until `inspect_edit` has looked at each Draft as it is |
| `no_cut_outs` | on | `commit_drafts` with `apply` refuses a Draft where `inspect_edit` found someone cut out of the picture: a local adjustment that stops at their outline and lights them apart from what is beside them (`cut_out`) |
| `ask_style` | on | In a Brief, no edit is saved until the person has chosen a style from an Ask. `start_brief` with `choose_for_them` is for when they said to choose for them |
| `plan_first` | on | `save_draft` keeps a new Draft only with a Plan: what leads, where the light comes from, what goes quiet, how it should feel, and optionally the frame's middle lightness and a Reference. `plan` is shared by the Draft's Photos, `plans` gives a hero its own. Refining a Draft keeps its Plan; `inspect_edit` and `read_light` check the edit against it (`plan_check`) |
| `fresh_review` | off | `commit_drafts` with `apply` saves a Draft only once `review_edits` has shown it, as it is, to a second AI that said keep. Off until it earns trust (**Proposed**, 2027-01-01) |
| `samples_first` | on | In a Brief, `commit_drafts` with `apply` saves no more than 5 of its Photos (counting those the AI app already saved there) until the person has answered an Ask with one edit on finished Photos with yes |

The person changes them with `argus rules --library DIR --min-long-edge 8000` (`0` for no limit; `--no-added-blur on|off`, `--inspect-first on|off`, `--no-cut-outs on|off`, `--ask-style on|off`, `--plan-first on|off`, `--samples-first on|off`, `--fresh-review on|off`). No tool can. An assistant with a shell must not either, unless they ask.

## Finish a Shoot

1. Import the folder or choose a Shoot from `list_shoots`. Page through `get_contact_sheet`. Compact legends give the column names once in `fields` and common values in `shared`. The number on each tile is its Photo id.
2. Call `cull_batch` with one decision per Photo. Save its batch ID and revision map for Undo. A person’s flags and stars take precedence. Check which decisions Argus skipped. Argus’s own cull keeps your flags and stars, even when it runs after you (Prepare’s cull often does).
3. For a look that needs more than sliders, work in Drafts: `save_draft` keeps named edits beside many Photos at once, starting from a Preset if you give one, `render_proofs` compares them on one image, and `inspect_edit` with `photo_ids` checks a few Photos per call and lists the ones `left`. Look at any with findings by `photo_id`, then `commit_drafts`. `agent_status` with `shoot_id` counts Picks drafted, inspected, saved and exported.
4. Call `review_selection` with `picks_of` set to the Shoot ID. Keep the returned selection and revisions. Try `render_photo` with `set`, for example `{"photo_id":7,"set":{"exposure":0.3},"compare":true,"original":true}`. This puts the original, saved edit and draft side by side with matching framing. Add a zero-based `face` or a `region` for a native detail crop. Check `denoise.state` before judging noise. Pending means the denoised picture wasn't made yet when Argus rendered the preview. Argus starts on it then, ahead of its background work, so the next look has it. See `denoise_status` for the actual job.
5. Pass revisions as `expected` to `propose_edits`. Stage a review or apply the batch within the scope the person approved. On a conflict, render the proposed Recipe beside the latest edit before deciding what to keep. Review again after a change. A short selection is a snapshot, so its ID will go stale.
6. With Argus closed, use `work_shoot` to check the Queue. Use `action: "wait"` to watch a worker or `"next"` for local work on this Shoot. Check `ran`, holds and failures. Repeat while ready or recoverable. Use `job_ids` for a subset. Setting `now: true` skips the idle delay. Delivery stays separate.
7. Review the final Picks. Pass `photo_ids`, `picks_of`, `selection`, `expected` and `export` to `export_plan` and then inside `start_run.args` with `kind: "export"`. A new or missing Pick stops the Run before it freezes. To deliberately include a person’s Reject, review explicit IDs and set `allow_rejected: true`. After approval the Run keeps its files and edits even if someone changes the Picks.
8. Call `run_export`, then `export_plan` with `verify: true`. Check for missing or changed files. Use `inspect_export` with the receipt digest and the same Export settings to see the actual output. Receipts require Usage recording. Use `save_handoff` with the current selection, Shoot ID and optional skipped IDs and Export settings. A new session can read the checkpoint in `agent_status` with `shoot_id`. Recheck files before relying on a previous verification.

To pick up the work yourself, open the Shoot, press ⌘K and choose **Take over remaining Picks**. That opens Picks with a pending assistant draft or no saved edit. Use **Review assistant edits** in the grid to apply just the changes you want.

## Review a selection together

1. In the grid, select the frames in view or open Picks. Press ⌘K and choose **Copy selection for assistant** or **Copy Picks for assistant**. The first command uses the selected frames in grid order. In Edit it copies the open Photo. An unsaved conflict blocks copying.
2. Pass the copied text as `selection` to `get_contact_sheet`. Use `edited: true` and pages 1 through 4 for 95 Picks. The legend marks unavailable edits. Compare similar Picks within each Stack and leave the flags alone until the person decides.
3. To send back two frames, call `review_selection` with their `photo_ids`, the numbers on their tiles. Copy the returned selection and choose **Open selection from clipboard** in ⌘K. A pair opens in Survey. A single Photo opens in Edit.
4. For a tone comparison, call `render_photo` once with `version: 3` and once with `version: 53`, both with `framing_version: 53`. Omit the framing override to compare compositions. A linked Look uses today's settings.

For different adjustments on each Photo, use `propose_edits` after reviewing the selection. Omit the Photos you want to leave alone. By default, the person can check the draft in the Library grid, untick individual Photos and apply the rest together. If the person asks you to apply the edits now, pass `apply: true`. Save the returned `batch_id` and `revisions` for `undo_batch`.

Pass the `revisions` object from `review_selection` as `expected` on Recipe and Mask changes. Use the new revisions returned with the batch ID for Undo. If another client changes the Photo, show the proposed Recipe with `render_photo` and compare the latest saved version before applying a change. Repeating a relative edit with a fresh revision can apply it twice.

For Export, include `expected` alongside `photo_ids` and `export` in `start_run.args`. Call `run_export` with that Run ID. File completion and delivery are separate. If the destination stops responding, compare the files in `list_jobs` under `args.uncertain` with the destination before using `reconcile_delivery`. Pass that entire list as `uncertain` and the paths that arrived as `accepted`. In the app, open Work (⌘5) and mark the files that arrived. An empty accepted list sends the whole uncertain chunk again.

## The tools

| Tool | What it does |
| --- | --- |
| `start_here` | The guide to working in Argus, with the Brief, Rules, newest Shoots and past choices. First in every conversation |
| `agent_status` / `save_handoff` | Check the connected Library, build, worker, unfinished Runs, the settings of the `last_export` and remaining edits. `picks_without_recorded_export` lists Picks with no logged Export, or returns null when Usage is off. Verify current files separately with `export_plan`. Save the most recent review and optional file verification for this Shoot. |
| `cull_batch` | Apply per-Photo Verdicts, reasons and stars as one undoable batch. |
| `denoise_status` | Check the available base and any Denoise job for this Photo. |
| `compare_faces` | Everyone's face across a burst on one board: a strip per Photo, the same person at the same place in each, with expression, shut eyes and focus. |
| `apply_preview` / `shoot_look_preview` / `framing_preview` | Try batch settings, a hero match or Crop and straighten without saving. |
| `inspect_export` | Read and verify the exported JPEG, HEIC or TIFF and inspect the file or a native crop. |
| `work_shoot` | Check, wait for or run local jobs scoped to one Shoot. |
| `list_shoots` | Shoots in the Library, with Photo counts |
| `rename_shoot` | Rename a Shoot by the naming rules; its originals folder follows |
| `move_photos` | Move Photos to another Shoot or a new one (also how a Shoot is split); copied originals follow, an emptied Shoot is removed |
| `merge_shoots` | Combine Shoots into one (Lightroom's Merge): every Photo keeps its flags, stars, edits, Keywords and history, Looks come along, originals stay on disk where they are |
| `list_photos` | Photos in capture order with Verdict, reason and Stack; filter by Shoot or Verdict |
| `find_cards` | Memory cards mounted on this Mac (volumes with a `DCIM` folder) |
| `scan_folder` | The photos in a folder or on a Card without importing them, each marked if the Library already has it (same name, size and capture time); a RAW+JPEG frame is one Photo, the RAW; `shoots` proposes a Shoot per outing (a new one after an hour's gap) |
| `open_photos` | Open selected files or the photos directly in a folder in place. Pass absolute `paths`. Returns `photo_ids` including matches already in the Library, their common source `folder` if any, and `failed`. Use Import for Cards. |
| `import_folder` | Import a folder, or just the chosen `files` in it, as one new Shoot. A RAW+JPEG frame is one Photo (the RAW, with its JPEG kept beside it, or skipped with `raw_only`) (dedupes, never writes to originals) |
| `estimate_import` | How much disk an Import would take before running it: the originals' size, whether they'd be copied into the Library, the estimated previews, the total and the free space. Reads file sizes only |
| `library_storage` | Where the Library folder is and what each part takes on disk (originals inside and outside it, previews, cache, database, Backups), how many originals are missing, and the free space |
| `compress_originals` | Keep the Library's RAW originals compressed on disk, byte for byte the same files (ADR 0021; Mac only, on the Queue) |
| `backup_places` | The Library's Backup places (copies on another disk or in the Google Drive or iCloud Drive folder): connected, free space, Photos in each copy and waiting, history; plus how many Photos have two copies elsewhere |
| `find_backup_places` | Folders on this Mac that would make good Backup places: cloud app folders, iCloud Drive and connected disks |
| `estimate_backup` | How big a first backup to a folder, or to a signed-in Google account's Drive (`google_drive_account`), would be, whether it fits, and roughly how long it takes to write or upload |
| `add_backup_place` / `update_backup_place` / `remove_backup_place` | Set up, change or stop a Backup place (its copy is never deleted); `google_drive_account` makes it a Google Drive place (ADR 0020) |
| `run_backup` | Queue a backup now (`id`, or every connected place; `shoot_id` for one Shoot; `verify` to re-read the copy) |
| `free_up_space` / `download_originals` | Queue removing originals whose Google Drive copy checks out against Drive now, or bringing them back checked against the Photo's hash (`photo_ids` or `shoot_id`; ADR 0022) |
| `set_keep_originals` / `touch_original` | Which originals stay on the Mac (all, the most recently used up to a size, or previews only; the rest freed in the background), and mark one as used now |
| `cloud_originals` | Originals kept only in Google Drive: count, disk freed, Photo ids, and how many more could be freed now |
| `library_settings` | Read or change the Library's settings: `preview_long_edge` and `preview_quality` for the previews Import makes |
| `rebuild_previews` | Re-make every Photo's preview at the current `library_settings` (about a second per RAW) |
| `clear_cache` | Delete what the Library can rebuild (its cache and unused previews); returns the bytes freed |
| `find_missing_originals` / `relink_originals` | List Photos whose original can't be found, or find them under a folder (name, size, then content hash) and point the Library at them, changing nothing in that folder |
| `check_raw` | Decode a RAW (on a Card, in a folder, or a Photo) and check its sensor data is one photo all the way down; `damage` says where a failing card's corruption starts |
| `damaged_photos` | Photos whose RAW data turns to noise or another photo partway down (found while rendering previews, or by `check_raw`), usually a sign of a failing Card |
| `get_preview` | One Photo's details plus a JPEG (1024 px by default, 1536 at most) |
| `review_selection` | Copy or reopen ordered Photos in this Library. Pass fewer `photo_ids` for a smaller selection to open in Survey. |
| `get_contact_sheet` | Up to 30 Photos per page. Use one Shoot, an ordered list of Photo IDs or a selection. Each legend entry gives the selection number, filename, Shoot, Photo ID, Version and preview source. |
| `set_verdict` | One Verdict on many Photos. Recorded as the AI's by default, and the person's own flags are kept |
| `set_rating` | One star Rating (0-5) on many Photos. Recorded as the AI's by default, and the person's own stars are kept |
| `read_tags` | Each Photo's caption and Keywords (hierarchical, under a Facet), each marked as the person's or an AI suggestion not yet kept |
| `set_keywords` | Add (kept at once), remove (an AI suggestion is remembered as dismissed), `accept` or `accept_all` Keywords on many Photos |
| `set_caption` | Set the caption (IPTC Description) of many Photos; empty removes it |
| `list_keywords` | Keywords in use across the Library, most used first, with a `prefix` for autocomplete |
| `search_photos` | Find Photos by words across the Library: every word must match a Keyword (kept first, then AI suggestions), caption, file name or Shoot name. With the SigLIP model in the models folder (`engine/src/meaning.rs`) it also finds Photos that look like the words, marked `looks like` in `matched` |
| `meaning_model` | Whether search by meaning is installed (407 MB model in the models folder); `download: true` queues the one-time download (job `download_model`: resumes, checks each file's sha256, then analyses the Library) |
| `list_albums` / `save_album` / `edit_album` / `delete_album` | Albums: saved searches in the sidebar that find their Photos again each time |
| `list_people` / `get_person` | The People view: named people with their Photos, groups of unnamed faces that look like one person (with the named person each looks most like), and one person's Photos plus faces that might be them. Grouping runs locally (SFace) and never names anyone |
| `name_faces` / `not_person` / `hide_faces` / `rename_person` | Name faces only with a name the person gave (each Photo keeps `People|<name>`), say a face isn't someone, hide strangers, rename or merge people |
| `read_faces` | Queue the face models for Photos whose faces aren't read yet |
| `tag_photos` | The AI suggests a caption and Keywords per Photo (one model call each, never People); background job unless `wait` |
| `best_photos` | A Shoot's Best Photos from the last cull, best first, minus any the person rejected |
| `list_stacks` / `set_stacks` | Read or replace a Shoot's Stacks, best frame first |
| `stack_bursts` | Join a Shoot's bursts (alike frames seconds apart, from the embedding Fact) into its Stacks |
| `cull_shoot` | Run Argus's own Provider over a Shoot (Ollama by default, Gentle compute): Verdicts, stars, Stacks and Best Photos in one pass |
| `rerate_shoot` | Learn as you cull: refresh a culled Shoot's AI stars from the person's Picks and Rejects so far (not an undo step), and return the Keepers first `order` (every Photo but the Rejects, likeliest keeper first) |
| `read_light` | What an edit's light does, measured on its render (`engine/src/light_read.rs`): the frame's middle and brightest L*, the share near white, tone spread, color strength and how many colors, each face's lightness and the side its light comes from, and `rivals`, areas brighter than every face. With a Reference (or a Plan naming one), the `gaps` to it and whole-frame settings `toward` it; with a Draft, its `plan_check` |
| `add_reference` / `list_references` / `show_reference` / `remove_reference` | References: pictures the person loves, copied into the Library's `references/` and measured into Targets, the range their light and color span (`engine/src/references.rs`). Never trained on, never a Preset |
| `review_edits` | Fresh eyes (`engine/src/critic.rs`): renders up to 4 Photos' edits at full size and shows each, under a blind name, as the whole frame (1024 px) and a 100% close up of the biggest face with room around it, to a second AI (`claude -p` on the person's plan) with Greg's taste in `engine/src/critic.md`. Returns keep or redo, what reads as edited and the fix, kept per exact edit for `fresh_review` |
| `fit_reference` | Whole-frame settings that bring each Photo into a Reference's range, measured on two renders per Photo, as a relative `set` for `save_draft`; what's left in `gaps_left` is the Plan's to do with wide falloffs |
| `read_recipe` / `write_recipe` | Read a Photo's Recipe, or save one as a new Version on many Photos in one batch |
| `propose_edits` | Send the revisions from `review_selection` as `expected` and one entry per Photo in `edits`. Each entry needs `photo_id` and `set`. You can add `note` and `relative`. Argus stages Suggestions unless you pass `apply: true` at the person’s request. One stale revision stops the whole batch. |
| `save_draft` | Keep named edits beside Photos without changing the saved edit: settings, local adjustments with Masks and Spots, many Photos per call, branched `from` `saved`, `original`, `auto` or another Draft, with a `preset` put on first if given. They last across sessions. A Photo it can't be made on is listed under `failed` and the rest are kept |
| `list_drafts` / `drop_drafts` | Drafts on Photos or in a Shoot, with whether each was inspected and whether the saved edit changed since; or forget them |
| `render_proofs` | One labelled image comparing edits side by side: a row per Photo, a column per edit, the whole frame or the same `face` or `region` in every cell, with light measurements per cell. `not_shown` lists the Photos for the next call, `failed` the ones that can't be shown and why |
| `inspect_edit` | One edit up close: the frame before and after, faces at 100% and each suspicious spot, with findings (people who look cut out, seams, halos, smoothed skin, lifted noise, new clipping) and measurements per face and local adjustment. With `photo_ids`, a quicker look at up to eight: each frame and its worst spot, findings only, and the ones `left` for the next call |
| `start_brief` | Tell Argus which Photos the app is about to edit, so the person sees progress and can pause it or undo everything |
| `ask_person` / `read_answer` | Show Drafts to the person in Argus to choose a style or check finished Photos, then wait for their answer. `alike` names pairs that look nearly the same |
| `answer_from_chat` | The person answered an `ask_person` in the chat instead of in Argus: their reply word for word, and what they chose. Counts like their tap; Argus shows their words |
| `commit_drafts` | Turn Drafts into Suggestions to review in Argus, several on one Photo side by side under their names, or with `apply: true` save one per Photo as one undoable batch. Each Version keeps its Draft's name in History. Refuses when the person edited a Photo since, or while the `inspect_first` Rule is on and a Draft hasn't been inspected, or while `no_cut_outs` is on and someone in it looks cut out |
| `edit_recipe` | Change a few settings (exposure, temp, tint, contrast, highlights, shadows, whites, blacks, vibrance, saturation, `hsl.<colour>.<hue\|sat\|lum>`, and the retouch amounts `skin`, `evenTone`, `evenLight`, `eyes`, `teeth` and `correction.face`) on many Photos as one batch, absolute or relative |
| `auto_edit` | Lightroom's Auto on `photo_ids` or every Photo of `shoot_id`, as one batch: exposure, tone and vibrance from a small render of each Photo (well under a second each, no language model), white balance as shot; the rest of the Recipe is kept |
| `learn_edit_head` | Learn this Library's own Edit head from every RAW the person has exported, on top of the one Argus ships; Auto uses it on RAWs |
| `white_balance` | Lightroom's white balance menu (`as_shot`, `auto`, `daylight` and the rest) and eyedropper (`at`, a neutral point) on many Photos as one batch |
| `list_presets` / `apply_preset` | The Presets panel: the person's own (group Yours) and the built-in groups; apply one to many Photos at an Amount (0-200%) as one batch, or `remove` it |
| `save_preset` / `delete_preset` | Lightroom's Create Preset from one Photo's settings groups, rename one, or delete one of the person's own |
| `rank_presets` | The suggested Preset order for a Shoot, cached; queued in the background unless `wait`. No model unless `provider` names one: the Presets nearest each Photo's Auto develop lead |
| `analyze_photo` | What the local Mask models see: faces (numbered left to right, with boxes) and how much of the frame is people, skin, hair and sky |
| `add_mask` | Add a local adjustment (slider deltas inside a Mask: `subject`, `background`, `faces` with optional `face`, `skin`, `hair`, `sky`, `brush`, `linear`, `radial`) to many Photos as one batch |
| `edit_mask` / `remove_mask` | Change or remove one local adjustment by its id |
| `add_spot` / `edit_spot` / `remove_spot` | Lightroom's Heal and Clone: cover a small circle (blemish, stray hair, dust) with pixels from elsewhere in the Photo, on many Photos as one batch; Argus picks the source unless `from` is given. Move, resize, re-source or remove one by id |
| `find_blemishes` | Passing marks on each close face (a spot, a red bump) as `add_spot` arguments to heal; moles, freckles and scars are never proposed |
| `pick_spot_source` | Where Argus would copy from for a Spot, without changing anything (the Edit screen's Heal tool) |
| `view_mask` | See where a Mask lands, tinted over the render, with the share of the frame it covers |
| `layer_stats` | Per Layer, top first: the share of the frame its Mask covers, and lightness, warmth, tint, chroma and clipping under it before the Layers and after the stack (Deep mode) |
| `deep_models` | Whether Deep mode's selection models are installed (SAM 2.1 for click and box, OWLv2 for words; 403 MB in the models folder); without them select Masks follow colour edges and words Masks know only the built-in kinds. `download: true` queues the one-time download (job `download_model` with `model: "deep"`) |
| `match_layer` | Carry one Layer to other Photos and solve its Exposure and Temp per Photo so lightness and warmth under its Mask match the source; flags Photos where the Mask found nothing |
| `view_depth` | Lens Blur's depth map, the focal range in use, a depth histogram, and the range around a point |
| `render_photo` | See a Photo with its edits, rendered from the original (or try a draft Recipe without saving it) |
| `list_versions` | A Photo's Recipe history: every Version with who made it and its batch label |
| `undo_batch` | MCP requires the explicit batch ID and expected revisions. A later Recipe, Verdict or Rating on a target can block Undo. |
| `list_looks` / `set_look` | Read a Shoot's Looks, or create or tune one (sliders as in `edit_recipe`) and put Photos under it; a new Look goes on the Picks |
| `sync_to_look` | Lightroom's Sync: fold one Photo's own sliders into its Shoot's Look |
| `paste_settings` | Lightroom's Copy/Paste and Sync settings: groups of one Photo's settings onto others, one batch |
| `propose_framing` | Crop & straighten, read only: each Photo's proposed straighten (0.7° to 3.5°, only with a horizon or architecture to go by) and, with `crop: true`, a punch-in on loose people; Photos already cropped are kept |
| `apply_framing` | Writes those proposals as one batch, only the crop changes; Photos already cropped are skipped |
| `rotate_photos` | Lightroom's Rotate Left / Right (⌘[ ⌘]): quarter turns (`by`, + clockwise) on many Photos, one batch; the crop turns with the picture and export follows |
| `apply_shoot_look` | Edit's Apply look to Shoot: the hero's saved edit onto the ticked Photos of its Shoot, each a Shoot match to its own light (no model call), one batch; hand edits skipped, crops and spots kept |
| `remove_look` | Take a Look off every Photo under it (the Look is kept, so undo puts it back) |
| `export_plan` | Pass `photo_ids`, `expected` and `export` from a proposed Run. Add `verify: true` to compare prior files and get the ordered `changes`. Each entry in `receipts` lists a verified file, its Photo, recorded revision, current revision, size and BLAKE3 digest. Older records may lack the original revision. For a partial Export, put those IDs in `start_run.args.photo_ids` and the full reviewed order in `args.sequence_ids`. |
| `export_photos` | Write edited JPEGs to a folder, never overwriting |
| `send_to_photos` | Send exported files to the person's photo app in the background: Apple Photos on this Mac, or Google Photos once connected in Settings › Export, into an album named after the Shoot by default |
| `add_to_apple_photos` | Import exported files into Apple Photos on this Mac, optionally into an album (macOS asks once to let Argus control Photos) |
| `reconcile_delivery` | After checking the destination, confirm which files from an interrupted delivery arrived. Only the remainder goes back into the Queue. |
| `run_export` | Write or resume an approved Export, check its progress or stop it. Delivery jobs are separate. |
| `start_run` / `finish_run` / `list_runs` | Start an Export with its saved edits and settings. Give the Run ID to `run_export`. Older clients can still finish their own Runs. |
| `crop.*` settings | `edit_recipe` also straightens (`crop.angle`, degrees) and crops (`crop.x/y/w/h`, fractions of the straightened frame, never empty corners) |
| `suggest_edits` | Queue Suggestions (2-3 whole edits each) for one Photo, a list, or a Shoot (rejects skipped, Picks first). With no `provider`, or `ollama`, no model is asked: takes start from Auto, the Edit head and each character's look (ADR 0019) |
| `match_to_photo` | "Apply this look to the rest": the Hero Photo's style becomes a Look, the others get 2 matched Suggestions under it (on a RAW the first is the Shoot match, worked out from the Shoot's hand edits without a model call) |
| `pre_edit_shoot` | Edit as you cull: a Shoot match Suggestion for each Pick and likely keeper (4★ and up) the person hasn't edited, from the Shoot's hand edits, in the background with no model call. Runs by itself after each hand edit of a RAW and as the stars refresh. `every: true` is Lock look: every frame that is not a Reject, answered Shoot matches worked out again |
| `offer_crop` | Crop like this: offer a Photo's crop as a Suggestion to the frames of its Shoot with the same shape shot within 2 minutes (inside their Shoot match when one is waiting). Runs by itself after each hand crop; a Photo without a crop takes its open offers back. Accepting one changes only the crop |
| `suggest_heroes` | Which Photos of a Shoot to edit by hand first so the Shoot match learns the most: the most typical frame for one, the least-uncertainty set for more, counting the ones already edited (research lab E6/E11). Restrict the search with `photo_ids` and use `preview_only: true` to rank from previews on this Mac. |
| `list_suggestions` / `get_suggestion` | Open Suggestions for a Photo or Shoot (title, why, whole Recipe), or one with its preview JPEG |
| `accept_suggestion` / `dismiss_suggestion` | The person's call: accepting saves a new Version; `suggestion_ids` accepts one take on each of several Photos in one batch |
| `enqueue_job` / `list_jobs` / `cancel_job` / `reorder_jobs` | The Queue directly: kinds `suggest`, `suggest_shoot`, `match_hero`, `cull_shoot` (alias `rate_shoot`), `check_shoot`, `tag_photos`, `analyze`, `rank_presets`, `learn_edits`, `denoise`, `render_previews` (`jobs::KINDS`); asking twice returns the queued job; an AI app gets the newest 20 jobs with long lists counted ("307 items"), `limit` for more; `reorder_jobs` sets the waiting order (the open Photo's work stays first) |
| `suggestions_progress` | A Photo's takes on their way: the queued or running `suggest` job, its stage (Queued, Model thinking, Review round k of n, Saving Suggestions), how many takes, what runs before it and `eta_s` until they land; the Edit strip's New Suggestions bar. A cancelled job stops at its next step and saves nothing |
| `queue_status` / `set_queue` / `retry_failed` | What's running, queued, done today and failed, a rough ETA, `jobs_rev` (moves whenever a job is added, starts, ends, is cancelled or retried; the UI loads `list_jobs` only then), and the Queue's Compute level, pause and idle boost. The UI also calls it `progress`. `retry_failed` re-queues failed jobs |
| `prepare_shoot` | Prepare a Shoot (Import does this by itself): its heavy AI work runs now at Full, ahead of other Shoots, keeping the Mac awake; `stop` lifts it, `gentle` carries on at the Queue's pace |
| `prepare_status` | How Prepare stands: the Shoots preparing, their keepers, state and ETA, and each stage (Previews, Faces, Stacks and AI flags, Edits, Denoise, Keywords) with its progress |
| `finish_shoot` | Finish a Shoot: queue its captions and Keywords and a backup to every connected Backup place, run now at Full like Prepare (Exports are separate) |
| `usage_log` | The usage log kept in this Library (ADR 0014): counts, one Photo's events with `photo_id`, `recording` on or off, `clear` |
| `export_usage_bench` | Write the usage log as bench cases for `python3 bench/score.py --bench <folder>` |
| `style_profile` | How the person usually corrects the AI's takes before exporting, learned from the usage log; fresh Suggestions add these moves |

A client that can see images (Claude can) usually culls by itself with `get_contact_sheet`, `get_preview`, `set_verdict` and `set_stacks`, which is quick and uses the subscription. `cull_shoot` hands the job to the local model instead, which can take many minutes and works the Mac.

Tool failures (an unknown Photo, a bad argument) come back as tool errors with a plain message, so the model can correct itself.

## The Queue

The Mac app runs queued work. The MCP helper only runs work you request through `work_shoot` unless you enable the general worker with `ARGUS_QUEUE=on`. Background AI work (`engine/src/jobs.rs`, ADR 0016) lives in the Library's `jobs` table, so a quit loses nothing: the next start puts a job left running back in the queue. The app and `argus serve` each run one worker (`ARGUS_QUEUE=off` turns it off); `argus work --library <dir> [--once] [--compute C]` runs one from the shell with the same holds as the app (battery, heat, idle and overnight waits, pause); `--drain` runs every queued job now, for benches and scripts. Highest priority first: the Photo open in Loupe or Edit 100 (run at Full), the next few in its filmstrip 70, previews after an Import 60, whole-Shoot fan-outs and culls 50, "apply to the rest" 40, Picks 20, others 10. The UI's `focus_photo` command {photo_id, next_ids} moves those up. A Library move waits until no job is running. The worker rests between jobs by Compute level (Gentle 5 s, Balanced 2 s) and goes to Full by itself after the Mac has been idle `idle_boost_min` minutes (3 by default). On battery only the open Photo's jobs run, and no boost to Full, unless `run_on_battery` or `run_anyway` (until next plugged in) is set; `ARGUS_POWER=battery|ac` fakes the power source. `retry_failed` re-queues failed jobs. Suggestions are one model request per Photo (`engine/src/suggest.rs`), sent to Ollama with `think: false` (`ARGUS_OLLAMA_THINK=1` lets Qwen think first; every request logs its prompt and output tokens and times to stderr as `argus ollama: ...`), with previews saved under `cache/suggestions/`; other threads enqueue with `enqueue_job` (`import_folder` with `cull` on queues `check_shoot` (the rules cull; `cull_shoot` when the model checks), then `suggest_shoot` and `tag_photos`, and the Analyzers queue `analyze`).

## Adding a tool

Add its spec and its match arm to the area file in `engine/src/tools/` it belongs to (or a new area listed in `AREAS` in `tools/mod.rs`), calling a Library or engine function rather than putting logic there, and add a case to `engine/tests/tools.rs`. The MCP server picks it up with no change. `cli/tests/mcp.rs` checks the stdio round trip with a real MCP client.

## Not yet

ChatGPT needs the server over HTTPS (spec, Headless). That means a streamable-HTTP mode for `argus mcp` plus a tunnel, and it needs its own spike. The Recipe's slider units are documented in `engine/src/recipe.rs`.
