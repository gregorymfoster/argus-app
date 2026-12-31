# Usage log

Argus records what happens to each Photo in the Library's `usage_events` table, so benches and the Style profile can run on Greg's real use (ADR 0014). It stays in the Library and is never uploaded. Settings › General turns it off, shows counts, exports it and clears it. The same is the `usage_log` tool (`{"recording": false}`, `{"clear": true}`, `{"photo_id": 7}` for one Photo's events and History).

## Events

Each row is `(id, photo_id, kind, data, at)`, oldest first. `data` by kind:

| kind | data |
|---|---|
| `start` | `recipe` (null = never edited, the default develop), `version`. Written once, before the Photo's first other event |
| `recipe` | `version`, `author` (person/ai), `batch_id`, `label` (the batch: "Auto", "Auto on import", an Agent request, "Suggestion: Warm", "Undo: …"), `recipe` |
| `take` | a Suggestion: `source` (suggestion, or match for "apply to the rest"), `suggestion_id`, `title`, `note`, `recipe`, `reference_id`, `job_id`, `job_kind`, `job_args`, `provider`, `model`, `argus` (version), `seconds` |
| `take_accepted` | `suggestion_id`, `version`, `batch_id` |
| `take_dismissed` | `suggestion_id` |
| `agent` | `prompt`, `answer`, `batch_id`, `provider`, `model`, `argus`, `seconds`. Logged after the Recipes it wrote; they share `batch_id` |
| `verdict` | `verdict`, `author`, `reason`, `batch_id` |
| `stars` | `stars`, `author`, `batch_id` |
| `moment` | Cull mode's ↵ (one row on every frame shown, same data): `moment_id`, `kind` (stack, stacks, singles), `shown`, `stacks`, `kept`, `rejected`, `ai_best` (each Stack's best frame), `zoomed` (opened in the Loupe first), `looked` (frames that had focus, in order), `seconds`, `rest` (what a Stack's other frames became), `ai_best_shown` (the Best chip was on screen, so the keep isn't blind), `outcome` (some, none, all), `merged_from` (Stacks merged before choosing), `pass` (1 the flag pass, 2 and on a Cull Round over the Picks; missing means 1). Written by the `log_moment` command |
| `pass` | A Cull Round mark (`mark_pass`): `pass` (2+), `kept` (true, false, or null when cleared), `author`, `batch_id` |
| `export` | `recipe` (Look folded in), `path`, `format`, `long_edge`, `quality`, `naming`, `verdict`, `stars`, `destination`, `position`, `bytes`, `inputs` (BLAKE3 of render inputs and metadata), `digest` (BLAKE3 of the rendered file) |

Auto has no event of its own: it is a `recipe` event by `ai` whose label starts with "Auto".

## History

`engine::usage::history` folds one Photo's events into: `start`, `takes` (Suggestions, matches, Agent edits and Autos, each with `status` open, dismissed, accepted or applied), `kept` (index of the applied take nearest the exported Recipe, if nearer than the start), `final_recipe`, `export`, `moved` (each slider the person changed from the kept take, or the start, to the final Recipe, by dotted path) and `moved_total` (summed absolute change, mixed units, a rough size), `ai_verdict`/`ai_stars` (the AI's first) and `person_verdict`/`person_stars` (the person's last).

## Style profile

`engine::style` reads every exported History with a kept take as a correction (`moved`, keyed by the take's name) and learns the Style profile from the latest 200: for each global slider (exposure, contrast, highlights, shadows, whites, blacks, temp, tint, vibrance, saturation, clarity, texture, dehaze) the median change, where an unmoved slider counts as 0, so a slider moved on fewer than half the Photos stays out. Moves are scaled by n / (n + 4) and dropped below a small floor, and nothing is learned under 3 corrections. A take name with 5 or more corrections of its own gets its own moves. Fresh Suggestions add the moves to each take after the model's settings (matched ones don't: their reference is already the person's edit), and the prompt says so. The `style_profile` tool shows it, or learns from a `corrections` list; a variant's `style` pins it (`{}` turns it off). `bench/style_loo.py` measures it leave-one-out on the edit bench.


## The Library's own Edit head

Every export with recording on queues one `learn_edits` job ("Learning from your edits"). It runs `engine::edit_head::learn_library`: for each exported RAW, what Auto (without the head) makes of it, the facts the Edit head reads (the unedited render's light plus the scene from the Photo's Analysis), and the offset of the person's current sliders from Auto. Only edits finished on today's rendering count (ADR 0023): events from before the switch carry `process: 1`, and a Version the conversion made isn't the person's. Samples are cached by Recipe in `auto-head.json` at the Library's root, so one more export reads one Photo. The learned head starts from the one Argus ships: the person's average miss moves its intercept by n / (n + 4) of the way, as the Style profile does, and a ridge at the shipped head's strength (alpha 300) nudges its weights, so a few dozen edits barely change how it reads a scene. Auto uses the Library's head (the Edit head is on by default). The `learn_edit_head` tool runs the same thing now and returns how many edits it learned from and the average offset it adds.
## Bench export

`argus tool export_usage_bench '{"folder":"out/usage-bench"}' --library <dir>` (or Export… in Settings) writes `fixtures/bench`'s layout:

- `edit/cases.json`: one case per exported Photo still in the Library. The usual fields (`id` is `<Shoot>_<stem>`, `raw` is the original's absolute path, `greg` is the exported Recipe rendered at 640 px, `camera` is the starting Recipe rendered the same way) plus `start_recipe`, `final_recipe`, `takes`, `kept`, `moved`, `moved_total` and `export`.
- `cull/<Shoot>/labels.json` and `photos/`: every Shoot where the person flagged or starred something, all its Photos (exported at 640 px with their edits). `flag` is pick or null as in the Lightroom bench, plus `verdict` (real rejects here), `verdict_by`, `rating`, `ai_verdict` and `ai_stars`.

- `cull/<Shoot>/choices.json`: Cull mode's choice sets, one row per `moment` (above, with its `pass`: Round 2 and on are head-to-heads among Picks only) with its time `at`, `first_focus`, and `frames` ({photo_id, pos shown, file stem, wall-clock captured_at}) for keying by day: the person's own head-to-head picks among frames shown side by side.

Then `python3 bench/score.py --bench out/usage-bench` runs the usual benches on it, and `--only edit --logged` scores the logged takes themselves: the first, the best and the kept take against what Greg exported. `"images": false` writes only the JSON.
