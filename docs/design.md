---
name: Argus
description: A dark, quiet, keyboard-first photo culling and editing tool for the Mac. The photo is the hero, with one terracotta accent.
colors:
  bg: "#141414"
  panel: "#1B1B1A"
  canvas: "#151515"
  photo-well: "#1B1B1B"
  raised: "#222221"
  raised-2: "#262625"
  accent: "#D97757"
  accent-strong: "#F09A75"
  action-hover: "#FFAB88"
  accent-hover: "#D2694A"
  on-accent: "#21150F"
  text: "#F0EFEC"
  text-2: "#C3C1BA"
  text-3: "#A09F99"
  pick: "#8ABAFF"
  pick-bg: "#191F28"
  pick-line: "#2D4466"
  reject: "#F0716B"
  reject-bg: "#2C1615"
  reject-line: "#6A2C29"
  done: "#7FD1A8"
  shoot: "#E0AC5A"
  stack-sheet-1: "#4A4A47"
  stack-sheet-2: "#343432"
typography:
  body:
    fontFamily: "-apple-system, BlinkMacSystemFont, Geist Variable, Geist, system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: 1.4
    letterSpacing: "-0.003em"
  heading:
    fontFamily: "-apple-system, BlinkMacSystemFont, Geist Variable, Geist, system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 500
    letterSpacing: "-0.012em"
  title:
    fontFamily: "-apple-system, BlinkMacSystemFont, Geist Variable, Geist, system-ui, sans-serif"
    fontSize: "15px"
    fontWeight: 500
    letterSpacing: "-0.01em"
  secondary:
    fontFamily: "-apple-system, BlinkMacSystemFont, Geist Variable, Geist, system-ui, sans-serif"
    fontSize: "12px"
    fontWeight: 400
  caption:
    fontFamily: "-apple-system, BlinkMacSystemFont, Geist Variable, Geist, system-ui, sans-serif"
    fontSize: "11px"
    fontWeight: 400
  label:
    fontFamily: "-apple-system, BlinkMacSystemFont, Geist Variable, Geist, system-ui, sans-serif"
    fontSize: "10.5px"
    fontWeight: 400
  prose:
    fontFamily: "-apple-system, BlinkMacSystemFont, Geist Variable, Geist, system-ui, sans-serif"
    fontSize: "13.5px"
    fontWeight: 400
    lineHeight: 1.6
  mono:
    fontFamily: "Nordwand Mono, ui-monospace, SF Mono, Geist Mono Variable, Geist Mono, Menlo, monospace"
    fontSize: "11.5px"
    fontWeight: 400
    fontFeature: "tnum"
rounded:
  sm: "4px"
  md: "7px"
  lg: "8px"
  xl: "10px"
  pill: "999px"
spacing:
  unit: "4px"
  row: "28px"
---

# Design language

This file is the single source of truth for how Argus looks and feels. Code follows it: the tokens in `prototype/src/styles.css`, the primitives in `prototype/src/components/ui/` and `prototype/src/ui/kit.tsx`, and the checks in `prototype/scripts/design-lint.mjs`. If they disagree with this file, fix whichever one is wrong in the same change. Every UI change runs the checklist in the `design` skill (`.claude/skills/design/SKILL.md`).

Mockups live on the Claude Design canvas (https://claude.ai/artifact/DL71SAHY8XDUA6FgK2XxcY). A new screen is agreed there before it's built.

## Where the rules come from

Greg wants the calm of the Claude app, the density and keyboard-first feel of Cursor, and the precision of Linear. We borrow their qualities, never their branding or exact layouts. Claude gives us quiet chrome, soft near-black surfaces and one warm accent. Cursor gives us density, compact progress rows with timings, and a shortcut for everything. Linear gives us hairlines, small radii, sentence-case labels and a ⌘K palette that reaches every command.

When rules collide, they rank in this order:

1. Greg's explicit words, dated in this file. They win until he changes his mind.
2. Modern Lightroom for flows and structure (Greg, 2026-10-18). It's the tool he and most photographers know. Simplify where there's a reason, deviate only with a strong opinion, and write the opinion down here.
3. Claude's app for chrome: sidebar, headers, menus, composer, color.
4. Cursor and Linear for density, keyboard and precision.

## Character

Argus is a prosumer power tool, never a friendly, bubbly app with big text (Greg, 2026-10-18). He pushed further the same day: more information on fewer screens, less navigating, no big bubbly buttons. So each screen carries what you would otherwise go elsewhere to read. The Cull footer shows the file, EXIF and reason for the Photo under the cursor. The Loupe keeps a filmstrip of the whole Shoot and an Info panel, so moving on never means going back to the grid.

The photo is the hero. Chrome is quiet so the photo reads loudest, and nothing decorative competes with it: no gradients, no illustration (save Greg's small art in empty states, below), no color without a meaning.

Quieter wins (Greg, 2026-10-20, "keep modernizing and simplifying"). When a side-by-side with Claude shows a box, a tray, a border or a keycap that Claude doesn't have, take it out.

## Colors

**Proposed** (2026-11-17), extracted from code: frontmatter hex values come from the `:root` block of `prototype/src/styles.css`. Translucent washes, the glass fill and gradients have no single hex, so they stay in the Tokens table below.

Argus wears Claude's dark palette (Greg, 2026-10-18): near-neutral blacks with the faintest warmth, off-white text, warm grey secondary text and Claude's terracotta as the one accent. The ground right around a photo (Loupe and Edit stage, grid cells, filmstrip) is a strictly neutral grey, as in Lightroom, so nothing tints color judgment.

Terracotta marks action and focus only: the primary button, progress bars, keyboard focus, text selection, checked boxes and the chosen import source. Every other color carries one meaning and is used for nothing else. Blue (Claude's link blue) is Pick. Red is Reject. Unflagged has no color. Green is for finished states only. Amber marks the current Shoot and Best Photos.

Use a token, never a literal. Colors live once in the `:root` block of `styles.css` and reach Tailwind through `@theme` (`bg-chip`, `text-text-2`, `border-border`). A new color needs a new token here first. `design-lint` counts literals outside those blocks and fails when a file gains one.

## Typography

**Proposed** (2026-11-17), extracted from code: families and sizes come from `--sans`, `--mono` and the `body` rule in `prototype/src/styles.css`, and the allowed sizes from `prototype/scripts/design-lint.mjs`. The frontmatter lists one entry per role, at the most common size for that role.

UI text uses the Mac's own SF Pro (Greg, 2026-10-18), with bundled Geist standing in wherever SF isn't installed, such as the Linux test runs. Numbers and metadata (file names, EXIF, counts in tables, timings, slider values) use Nordwand Mono (Greg, 2026-10-20), bundled in `prototype/src/fonts/nordwand-mono/` under the SIL OFL. Fonts are bundled, never fetched. Numbers use tabular figures.

The scale is tight. Body UI text is 13px, secondary text 12 to 12.5px, captions and counts 11 to 11.5px, the smallest labels 10 to 10.5px. Headings are 13 to 15px at weight 500 with slightly tight tracking. Nothing in the chrome goes above 15px. The allowed sizes are 10, 10.5, 11, 11.5, 12, 12.5, 13, 13.5 and 15px, and `design-lint` holds the line.

## Shape, space and borders

Use 2px corners on compact grid tiles and Picks rail thumbnails, 4 to 7px for chips, buttons, menu items and rows, 8px for panels and menus, 10px for the composer, dialogs and the ⌘K palette, and 999px for pills and dots. Spacing sits on a 4px grid. Panel headers are 40px. Sidebar and list rows are `--row-h` (28px), menu and palette rows 28 to 32px. Header controls are 26 to 27px tall. Icons are `--icon` (14px) in rows and 13px in headers, from lucide.

The window is one flat surface split by hairlines (sidebar | content | the Edit or Look panel, on those screens), never floating cards with gaps. Hairlines are translucent white so one border reads the same on any surface and over photos.

Fewer borders (Greg, 2026-10-18 and 2026-10-20). Buttons, chips, kbd hints and segmented controls get no outline. Borders stay only where they carry meaning: inputs and the search field, popovers, tiles, the composer, and the panel splits. Don't wrap a group of controls in a box or tray to show they belong together; spacing does that.

## Controls

Use the shared primitives and their variants. They make the right look the default, so a screen should rarely need its own CSS for a control.

Buttons (`components/ui/button.tsx`). There is one primary action per view at most, the light clay `default` variant with dark text (Import 112 photos, Export, Accept). Actions in a header, toolbar or bar are `ghost`: no fill at rest, a `--hover` wash under the pointer. Secondary buttons in dialogs and panels are the soft `outline` variant, a `--fill` tint with no actual outline. `pick` and `reject` are only for flag actions.

Groups (`Seg` in `kit.tsx`, over `components/ui/toggle-group.tsx`). A group in a header, tab row or bar is `quiet`: no tray, and only the active item gets the `--chip` fill (white 7.5%). That is the "one chip per group" rule from Design v3. A form choice inside a panel or Settings keeps the default `tray` look, a soft tray with the chosen item raised, because there it reads as a field. Icon groups like the view switch (`.view-switch`) and the Loupe's flag row (`.flag-seg`) follow the quiet look too.

Key hints (`Kbd` in `kit.tsx`). Every common action has a shortcut and shows it somewhere, and ⌘/ (or ?) opens Settings › Shortcuts, the whole list grouped by screen, as Lightroom's Help › Keyboard Shortcuts does. Combinations use the Mac's modifier order, ⌃⌥⇧⌘ (⇧⌘C, never ⌘⇧C); `MenuKeys` sorts them for you. G goes back to the grid and D opens Edit from every view. Keycaps (a small soft cap) belong in menus, the ⌘K palette, tooltips and on a dialog's own buttons (Import ↵, Cancel esc). Everywhere else, in bars, headers, footers and hint lines, use `<Kbd quiet>`: a plain letter with no cap. In the sidebar and on the Loupe's flag row the hint fades in only on hover. Don't write a bare `<kbd>` in a screen; `design-lint` counts them.

Sidebar. Search is a hairline-outlined field, not a filled pill. Import is the first row under it, where modern Lightroom keeps its + and Claude keeps New. Rows are plain text with a muted icon, and only the selected row gets the chip. Counts stay (Lightroom shows them, and Greg wants the information) in the sans at `--text-3`. The open Shoot is marked by the chip and an amber folder. Background work, the Resource meter and Restart to update moved from the sidebar foot into the Status bar (Greg, 2026-11-01).

Standard Mac behavior always works. ⌘, opens Settings, ⌘W and ⌘Q close and quit, ⌘+ ⌘− ⌘0 zoom the app, and Esc closes any dialog. A dialog also has ✕ and Cancel, but a stray click outside never closes it.

## Feedback and motion

Never a bare spinner when progress is knowable (Greg, 2026-10-18). Card scans, imports, previews, culls, Auto, renders and exports show `ProgressBar` from `ui/Progress.tsx`, one compact row (Greg, 2026-10-21, after the cull bar wrapped): what it's doing on the left, one line and ellipsized; "3 of 266 · about 2 h 34 min left" on the right in the sans face with tabular figures (`eta()` formats it); a quiet Cancel after that wherever the work can stop (Import, Auto all, the AI cull: `cancel_task`), which turns the row into "Stopping"; and a 2px terracotta bar underneath, with a soft glint running over the filled part so a slow job still looks alive. `TaskProgress` is the same row for a running engine task (`progress` kind). The AI cull and Auto all show that row in a toast, then a toast that says what changed, with Undo (2026-11-28, when the Agent chat went). Work the person started outside the Queue (the AI cull, Auto all, Export) also shows in the Status bar, ahead of the Queue's own item. A spinner is only acceptable for a wait that has no size and lasts under a couple of seconds. `design-lint` counts spinners.

Every AI action shows as a compact step with its timing, and offers a review or an undo of exactly what it changed. AI work for the open Photo jumps ahead of background batches, and the UI names the AI by `aiName()`, never a hardcoded model.

Keywords and captions live in the Loupe's Info panel, after the Stack, as in the agreed mockup (2026-10-22). Caption is one editable box; Keywords sit in rows by Facet (People, Places, Events, Activities, Subjects), each chip showing the path under its Facet (`Portugal › Lisbon`). The AI's suggestions are dashed terracotta with a sparkle until kept: a click keeps one, × dismisses it (it won't be offered again), and Accept all (⇧↵) keeps every suggestion and the caption. K opens an add field that autocompletes from the Library's own Keywords, most used first, with "New … under <Facet>" last. People are never guessed: the faces the models found show as dashed circles to name.

Search lives in ⌘K (2026-10-22, as mocked). Typing shows the best six Photos across the Library as a strip of thumbnails with what matched, "Show all N in the grid" (⌘↵ from anywhere in the palette), matching Keywords with their counts, and "Save this search as an Album". The results open in the grid as a Library-wide view titled with the words, with "N in M Shoots" and Save as Album beside the title. Albums sit in the sidebar between Library and Shoots, only once there is one; right-click shows the search again or deletes the Album.

Toasts rise from the bottom centre just above the screen's bottom bar (the Status bar, the Loupe's flag row, the Look bar), so an Undo toast never covers the key hints.

One Status bar runs along the bottom of the window in every mode (Greg, 2026-11-01, mocked on the canvas as "One status bar in every mode"), 24px tall, like Cursor's. The left end holds an AI usage button and the current task. Import and Export take priority. Keep failures visible and leave the full list in Work. While a Shoot prepares, one "Ready 1:05 PM" item with a bar stands for the Queue and opens Work mode; when work waits for idle time it offers Run it all instead. The update sits at the right end, "Downloading 0.1.18" and then "Restart to update". A screen's own footer (file info, counts, key hints) goes in the middle through `StatusFoot`, never as a second bar; in a narrow window its hints drop from the end first. Each item opens the panel it always did (AI usage, Background work, the release notes). Status and progress for background work belong here, not in headers or the sidebar. All running work is one list (Greg, 2026-11-02: "a universal background-work-queue section"): `useRunning` in `ui/Running.tsx` feeds the Status bar, the Background work panel's Running and Work mode's Running card alike, each row with its bar, time left and Stop. Work the window runs itself (Export, Add to Apple Photos, training data) registers through `startWork`/`asWork` in `data/work.ts` instead of drawing its own progress toast; a short toast with the result when it ends ("Exported 118", Show in Finder) is fine.

The Photo stays still while you judge it. Colors and borders ease over 120ms. Popovers rise 4px over 160ms. Buttons press down 1px. The first Import batch fades in over 120ms with at most 80ms of stagger. Later batches and returning tiles appear immediately. Pending Suggestions show a dim preview and the current stage. Queued work says what it awaits and the bar holds still.

A flag answers in 150ms on the visible mark, a count shifts 2px in 140ms, and a shortcut lights for 220ms. Pressing Z on a Pick stays quiet. Sliders follow direct input immediately and glide together on Auto and Undo. The 220ms zoom between the grid and Loupe or Edit needs the same visible Photo at both ends. Another key stops it. Moving between Photos cuts directly. In Edit, holding backslash shows Before in the header. The unedited preview uses the engine's crop transform unless the person is checking the crop itself.

Finishing a whole Shoot brings the last visible Pick into a strip in 300ms. Show at most five keepers in capture order, sampling different moments first. Count the whole round, including keepers outside the strip. Edit opens the first keeper. R starts the next round. With no keepers, offer Review Shoot. A selection returns directly to the grid. Reduce Motion removes this flight, the zoom, repeating effects and entrance delays. Run `just motion-check` to check the shortcuts and motion.

The 112px glass illustrations in `ui/Empty.tsx` mark an empty Library or Shoot and a finished set. A filter that hides everything calls for a count and Show all. Clean imports and exports use the 32px tray drawn for that size. Its check confirms a local result. Each delivery job reports separately. Keep file errors visible until dismissed.

## Writing in the UI

Labels and buttons are sentence case (Import a Shoot, not Import A Shoot). Use the glossary's words exactly (Library, Photo, Shoot, Pick, Reject, Unflagged, Stack, Look, Mask, Suggestion). Say what a thing does in a few plain words, keep counts and units visible (112 photos, 3.8s, about 11 min), and skip exclamation marks and em-dashes. File, folder and Shoot names shown or created follow `docs/naming.md`.

## Design v3: quieter chrome (Greg, 2026-10-20)

Greg put the Argus sidebar and grid toolbar next to the Claude app's and asked to keep modernizing and simplifying. The gap was boxes. Argus wrapped every group in a tinted tray, gave Import and the background-work card their own bordered cards, and showed keycaps at rest. Claude's chrome has almost none of that. The rules above (one chip per group, ghost header buttons, quiet key hints, the outlined search field, Import as the first row, the flat sidebar foot) came out of that pass and now apply everywhere. In Edit, Auto and B&W are ghost buttons, while one-click fixes keep their soft fill, since an outline on each would add borders. In Import, the From and New/All pickers are borderless and Cancel is ghost beside the one terracotta Import.

## Agreed patterns

Greg chose these in the prototype on 2026-10-17 and later. They hold until he uses the real app and changes his mind, which we expect, so build them to be easy to swap.

There is no chat panel (Greg, 2026-11-28: the Agent chat was removed, ADR 0019); the AI cull is the grid toolbar's AI cull button, and the right-hand panel appears only for Edit's and the Look's controls. Import is a focused dialog, Lightroom-style: it finds the memory card by itself (or you choose a folder) and shows every photo as a grid. Photos the Library already has are unticked ("New only"). A RAW+JPEG frame is one Photo, and "RAW only" (on by default) leaves the camera's JPEG behind. The local model suggests the Shoot name, which always carries the shoot's date and has no spaces (`2026-10-18_Boat-Trip`). A card holding several outings is proposed as several Shoots (Shoot look flow, mocked and agreed 2026-10-25): a line under the header says how many, with One Shoot or Split as a quiet group; each Shoot is a group with its own editable name (the model names each from its photos) and time range, a dashed terracotta Split line with the gap and Remove sits between them, and dragging a photo onto another group moves it. The Import button says how many Shoots it makes. In the grid, right-click offers Move to Shoot (an existing Shoot or a new one) and Split Shoot here (this Photo and every later one become a new Shoot). In Edit, a hand edit brings up a quiet offer at the foot of the Edit panel, "Use this look on the rest of the Shoot?" (never a dialog over the photo; Not now hides it until the next edit). It and the header's Apply look (⇧⌘A) open one popover: the Shoot's Picks (All but Rejects one click away) as they will look, each matched to its own light and redrawn as you drag, the hero ringed in the Shoot amber, hand-edited frames dimmed and kept, frames whose light is unlike any you edited marked check light, a real bar while each frame's light is read the first time, a tick per frame to leave it out, \ for the befores, and Apply to N (↵) as one Undo. Everything on the hero goes along except what is drawn on it: Quick fixes and AI Masks (faces, people, sky, subject) are found again in each photo, detail and noise reduction carry over, while crops, spots, brushes, Linear and Radial Masks stay (Apply look, boards AL-*, Greg 2026-11-01; it replaced Apply to rest, the Shoot look strip and Lock look). Hovering an AI take previews it on the photo, like Tab, until the mouse leaves. After a hand crop, the grid gets a line "Your crop is ready for N frames around DSC…" with Accept all (one Undo), Show them and Not for these (Crop like this, canvas board SL-Crop, 2026-10-27); in Edit each offer is a take like any other, its crop shown dashed. Pressing Import opens the Shoot. The AI cull is already applied when the grid opens, so Greg scans and flips what he disagrees with rather than being walked through each Photo.

Import ticks stay quiet until you change them (Greg, 2026-11-09, after the design critique): a photo ticked as the dialog proposed shows a dim tick (`--tick-quiet`), and only a photo you ticked or unticked yourself gets the solid blue one. When a card splits into several Shoots, every Shoot gets its own name (a repeat gets -2, -3), and the tick counts sit on the split bar above the groups rather than in the first group's header. In a narrow dialog the footer drops the disk and free space first so the Import button never clips. The Library grid picks up Stacks as soon as the analyze job finds them, without a reload, so Stacks are there before the AI cull. Work mode says Prepare runs "at Full while you're away": it runs at Full until you start culling.

One screen per job (Greg, 2026-11-29, picking "Retire all three" after the design audit in `docs/agents/ux-audit-2026-11-29.md`). Argus had grown two ways to do several jobs; each now has one. Side by side is Cull's Survey: C on a Stack opens that moment in Cull, and C on a selection of two or more opens a Survey of just those frames (`#/moments/sel/<ids>`), where Z keeps, X rejects and ↵ keeps your Picks and rejects the rest, then returns to the grid; ↵ with nothing kept refuses instead of rejecting everything, and a selection is not logged as a `moment`. The Compare screen and its keys (K keep only, ↑ swap) are gone. A Shoot-wide look is Apply look (⇧⌘A) and nothing else: the Look screen, L, Sync to Look and ⇧S are gone; a Library that already has a Look can take it off from ⌘K ("Remove the Shoot's Look"). Export is Export mode: ⌘E opens it on the grid's selection, or on the Picks when nothing is selected, ⇧⌘E and the Shoot menu always on the Picks, a Photo's right-click Export on that Photo or the selection, and its header reads "3 selected" in place of "34 Picks"; the Export dialog is gone, and Export with Previous (⌥⇧⌘E) still runs without a screen. Old `#/look` and `#/compare/...` links open the grid and the selection Survey. Before adding a screen, check whether an existing one already does the job.

When returning to an edited Photo, keep Suggestions and quick fixes folded until requested. R and Tab reveal the active Suggestion. In Export, show the preset summary and keep file controls under File settings. Surface location sharing and watermarks even when the controls are closed.

Edit's panel gets to the sliders sooner (Greg, 2026-11-29): the Suggestions are one row of three with no "Your edit" tile (\ shows your edit; Esc or Dismiss leaves a Suggestion), the "Hover or Tab" line shows only until the first Suggestion is accepted, and Edit's header keeps only what reaches the whole Shoot (Apply look, Crop & straighten); Masks (O, and the Masking tool) and History live in the tool strip.

Say each thing once (Greg, 2026-12-30, picking all six of the design details review, https://claude.ai/artifact/51vQ9wiYsq5GpbeqFgVBVx). Shutter, aperture, ISO and focal length live in the Loupe's header line only, not under the histogram or in Metadata. Export's header holds Finish and Export; the size, time and free space are the Estimate panel's. A fresh Photo in Edit shows Suggestions and Quick fixes with no fold row (only a frame you already edited folds them), and Amount appears only while a Suggestion is previewed. Work is one flat sheet split by hairlines like every other screen, never cards. Every projection says "about", progress rows included (`eta()`). After the AI cull the next-step bar offers one step, Cull moment by moment, with Pick Best Photos, Keepers first, Review one by one and How the AI helps under More. In the Survey a short last row sits centred, an Unflagged frame's "Needs a flag" is plain grey text with the dashed box only on the focused frame, and the footer shows the deciding keys plus ⌘/ for the rest. C is "Side by side" wherever it is labelled. Space on this Mac asks Keep all, Up to a limit or Only previews; counting previews and caches is a tick under the limit (it was a fourth mode, Combined limit). The disk-use bar and its table are greys from brightest (originals, which can't be rebuilt) to faintest (caches), since blue, red, green and amber mean Pick, Reject, done and the Shoot. The demo's Shoots follow the naming rule (`2026-10-12_Tahoe`).

One name per thing (Greg, 2026-11-29). The AI's edits are Suggestions everywhere a person reads (never "takes" or "AI takes"; code may keep `take`), a moment is named by its time ("2:14 PM · 3 of 26") and the AI usage button shows the busier of the processor and graphics shares on hover. Click for the individual readings and history.

The AI explains itself (Greg, 2026-12-01, keeping it as built; started 2026-11-30 after a friend testing Argus found the AI "a bit hard to figure out"). The first time someone meets an AI feature, one quiet line in the next-step bar's look says what it does and offers it (`ui/Hint.tsx`; once per Mac, closed with ✕ or by doing it; Settings › AI and Compute › Show tips again). Today: the grid before a Shoot's first cull. "How the AI helps" (`ui/AiGuide.tsx`; ⌘K, that line, the cull's next-step bar and Settings › AI and Compute) is one sheet listing each AI feature with a line on what it does, where it shows, its key, and how far it got on the open Shoot, with Run now for work waiting for idle. AI copy says what is waiting and why ("2 AI jobs wait for you to step away", "AI stars learn your taste after 5 Picks and 5 Rejects · 2 and 0 so far"), and the AI's dim stars say on hover that they are its guess. A new AI feature gets a row in the sheet.

Working with Claude or ChatGPT (Greg, 2026-12-30, "Build as drawn", canvas "Hand to AI"). Hand to AI sits beside AI cull in the Library toolbar, for the Photos in view or selected: a job, a note, the Rules that hold, and one button that opens the app with the message ready. What the app asks comes up as a full screen in Argus, never a dialog: two to four styles side by side on the same three Photos (a letter chooses, ↵ uses it), then the first three finished to check (Needs a fix on a Photo opens a line to type in). The answer goes back by itself; the person never copies anything into a chat. While the app works, its item leads the Status bar with what is saved out of the total, and its panel holds the steps, the last things it did, Pause its edits and Undo all. A toast says a question is there when the person is busy in Argus; the screen opens by itself only when they come from the AI app.

One control per intent for heavy work (Greg, 2026-11-29). On Work, Pause holds it and Run it all hurries it; the Compute level left Work's header (it is in Settings › AI and Compute › Advanced and the Status bar's panel) and Stop preparing moved to ⌘K. Settings › AI and Compute asks one question, "When heavy AI runs": While I work (at the Compute level), When I step away (a few photos' Suggestions when idle and plugged in, big batches overnight), or Overnight only. Each answer sets the engine's existing switches (`src/settings/whenAi.ts`, held by `when-ai.test.mjs`), which stay under Advanced with the Compute level, idle minutes, overnight hours, battery and "the photo you're on goes first". Don't add a sixth switch: add an answer or put it under Advanced.

Modes follow the flow (Greg, 2026-11-01: "cull, then edit everything, and then export", as mocked in the canvas's Modes boards). Every header starts with the mode switch, four steps as words at every window width (Greg, 2026-11-29, picking "Four words, Work in Status bar"), Library ⌘1 (the grid and Loupe, for browsing freely), Cull ⌘2, Edit ⌘3 and Export ⌘4, with Cull and Edit showing their progress (moments done, Picks edited). Work ⌘5 is not a step of the flow, so it is not in the switch: it opens from the Status bar's Ready item, ⌘5 and ⌘K, and its own header shows the switch with no active mode. The grid's toolbar has no view icons (Space, C and D do their job); the Loupe keeps its view switch. The switch never moves between modes (Greg, 2026-11-02: "it layout shifts a ton"): every screen has a left column `--rail-w` (232px) wide, the sidebar or a rail, or else a head lead holding the screen's title (Export's Picks, Work's Shoot, the Loupe's Shoot, Edit's Picks while its rail is hidden), and the switch starts right after it. It never folds to icons (it did under 1600px until 2026-11-29: nine unlabeled icons in a row with the view switch), and the open mode uses light clay text. `just layout` fails if any button sits elsewhere on any screen. Work is the heavy work in full (Greg, 2026-11-02: "see all the graphs, work, estimates"): Prepare's "Ready at" time and its stages as one table (bar, done, spent, left; Greg, 2026-11-29, picking "Both as mocked": Stages and Where the time goes listed the same five rows), the Mac's CPU, GPU and memory, the Queue's running and waiting jobs, and Run it all whenever work waits for idle time or overnight. Run it all (⇧⌘R, anywhere) runs every waiting job now at Full and keeps the Mac awake; Show in Finder moved to ⌘R, Lightroom Classic's key. Importing a card with Suggest edits on reads "Import and prepare", starts by itself 20 s after the card is read unless the person touches the dialog or presses Esc (opening the dialog again re-arms it), and then lands in Work mode; pressed by hand it opens the grid as before. While it counts down the countdown takes the space estimate's place in the footer. Export has Finish beside Export, for the Keywords and backups that Prepare leaves to the end. Cull walks every Photo moment by moment (a Stack, or a run of up to six single frames) in a Survey with a rail of moments on the left; frames fill the space in whichever grid shows them biggest (Greg, 2026-11-01: "use as much of the screen space as possible"). Cull makes you flag every Photo (Greg, 2026-11-01: "forced me to pick or reject every photo"): Z keeps, X rejects, ↵ keeps your Picks (in a Stack, the focused frame if you kept none) and rejects the rest of the moment, then goes to the next moment with an Unflagged frame, wrapping round to any you skipped. A moment is done only when you flagged all its frames; an AI Verdict you haven't confirmed reads "AI reject" in plain grey. Four white corners show focus. A thin blue edge and a flag below the Photo mark a Pick. A Reject dims the Photo and leaves a legible red cross in the caption. The dashed “Needs a flag” label can include an AI suggestion. A Stack bigger than fits at a comparable size (frames' short side at least 240 px) comes in pages: a page bar above the frames says Page 1 of N with a dot per page (green once decided) and Previous and Next page buttons, ↵ settles the page and turns to the next, a page you finish flagging by hand turns by itself, ] and [ page without flagging, and after the last page a final look shows the Picks it collected, so you can drop some before ↵ ends the moment (Greg, 2026-11-01). The rail has a To do / All switch (T): To do lists only moments with a frame left to decide and Tab skips the finished ones (Greg, 2026-11-02). The rail's foot counts the Photos still Unflagged with Go to next, the done screen only shows once there are none, and leaving with some left says how many. Further keys: ⇧↓ adds the next moment as another row and ⇧↑ drops it (a moment with more frames than columns wraps onto more lines of its band), ⇧M merges the Stacks shown, Space opens the Loupe and Esc comes back. In Edit, ← → move through the Photos as in Lightroom's Develop (⌘← ⌘→ too); a slider dragged with the mouse lets go of focus so the arrows keep moving Photos, while a slider or field reached with the keyboard keeps them (Greg, 2026-11-01). Edit works on the Picks only: a rail of them as thumbnails two across under the same groups, the file name as its tip (Greg, 2026-11-29, picking "Both as mocked"; nobody picks a photo by camera file name; the mock's dot on each Pick not edited was dropped the same day, **Proposed**, since the group heading says it), and the filmstrip and ⌘← ⌘→ follow the Picks; D on any other Photo edits it as before. Export's Send to section ticks Apple Photos and Google Photos (Greg, 2026-11-02: "upload to my iphotos and google photos trivially"); the same switches live in Settings › Export with Google's one-time sign-in, and the uploads run in the Queue, never in a dialog. Export is its own mode (Greg chose it over a step at the end of Edit): presets and settings around every Pick that will go out, a line for unfinished ones, ⌫ to leave one out and ⌘↵ to start. Rounds (Greg, 2026-11-01: "I like recursive culling passes"): once every Photo is flagged, the finish screen offers Round 2 (R) for two or more Picks, which restacks the Picks into moments (a Stack keeps its surviving frames together) and goes through them again with the same keys, X reading Cut; Round 3 runs over Round 2's keepers. The title and rail say "Round 2", chips read Kept, Cut and "Keep or cut", ⌘2 comes back to the Round last open, and a cut stays a Pick. Library tiles wear R2, R3 (blue, visible on compact tiles) and the stars menu filters "Round N and up"; a Stack's cover is the Pick that went furthest. Every ↵ in Cull is logged as bench data (`moment`, docs/usage-log.md).

Flags follow Lightroom. Compact tiles carry a blue flag or red cross at the right of the caption. Other grid styles keep the mark in the corner. Hovering or moving the cursor onto a tile reveals Pick and Reject controls in the upper left. Flags stick (Greg, 2026-11-01): Pick on a Picked Photo or Reject on a Rejected one leaves it as it is, and only U (or Unflagged) clears. Z, X and U do the same from the keyboard (Z and X sit side by side so one hand picks and rejects; P also Picks for Lightroom muscle memory; Greg, 2026-11-01), and flagging jumps to the next Photo. Since Z is Pick, the Loupe and Edit zoom moves to Lightroom's other zoom keys: tap Space (or click) for Fit and 100%, hold Space to pan. Shift-click and ⌘-click select several Photos so one keypress flags them all. The AI's reason sits as a caption under each tile, after its stars. The AI's stars are dim with a small sparkle; the person's are solid. Keys 0 to 5 rate and move on like flags. As the person flags, the AI's stars refresh from their Picks and Rejects (learn as you cull): changed stars glow briefly, a quiet footer line counts what it learned from, and a grid sorted by Stars holds its order until Stars is chosen again, so nothing moves under the cursor (Greg, 2026-10-22). Best Photos is a grid filter with a gold award badge carrying the rank. The grid's filters (flag, stars and Rounds, AI) stay on, as Lightroom's Library filter does, until the person changes them: going to the Loupe, Edit or another mode and back, or reopening the app, keeps them (Greg, 2026-11-02: "I keep filtering on flagged, and the filter keeps unsetting"). The Loupe's filmstrip and ← → follow them, as Lightroom's filmstrip follows the Library filter; the open Photo stays until you move on, so a Pick you reject under the Picks filter drops out as you go to the next. Edit as you cull (mocked 2026-10-23, canvas boards "Edit as you cull"): Keepers first is a Sort choice after Lightroom's four, behind a separator (⇧K, and a toggle in the Loupe header). As flagging pauses, the unflagged frames ahead of the cursor re-order, likeliest keeper first; what the person passed and the frame they're on never move, flagged frames ahead keep their place, and Stacks stay together. The filmstrip marks where Up next starts in terracotta and rings the frames that just moved up. Once a RAW of the Shoot is hand-edited, its Picks and likely keepers get a Shoot match Suggestion in the background: one line under the grid header says how many are ready with Accept all (one Undo) and Show them, and in the Loupe a chip says one is waiting, \ swaps between it and the frame as it is (the frame shows as it is by default), and A accepts it.

J cycles what grid tiles show, like Lightroom's grid view styles (2026-10-22): compact (flag, Stack and stars, with the reason left to the footer and the Loupe; the default, Greg 2026-10-22), everything (adds Best Photos, Suggestions, eye marks and the reason), or the photo alone. It is remembered. The AI cull never Picks, so once it is done and nothing is Picked, one line under the grid's header offers the next step: Pick 4★ and up, Pick Best Photos, or Review one by one (the Loupe on the first unflagged frame). It goes away with the first Pick and can be closed per Shoot (Greg, 2026-10-22). Grid thumbnails change size with a trackpad pinch, the size slider in the toolbar, or = and − as in Lightroom's Grid; the Photo under the pointer stays put while it zooms. ⌘+, ⌘− and ⌘0 zoom the whole app (View menu and ⌘K), like Cursor and browsers, for text density. Right-click works on Shoots (Rename, Suggest a name, Show in Finder, Export) and on Photos; double-click or Enter renames a Shoot in place and Esc cancels. The grid's Sort menu follows Lightroom's (Capture time, Stars, Flag, File name, each with a direction; ⇧S flips between Stars, most first, and Capture time); a Stack sorts by its best frame and stays together, and the Loupe and filmstrip follow the same order. The grid has "Auto all" (⇧A, or on a selection) so a whole Shoot can get Auto before culling.

Stacks read as piles (Greg, 2026-10-21: make Stacks and expanding them clearer). A collapsed Stack shows its cover (the kept Pick, else the best frame) with two sheets peeking out above it and a count badge with a layers icon; clicking the badge or pressing S expands it. Expanded frames sit on one soft tinted band behind the tiles and number themselves (2/6), and the cover keeps the layers icon. S from any frame, the badge, or a click on the band collapses the Stack and lands on the cover, as in Lightroom. Right-click has Expand or Collapse Stack and Expand all or Collapse all Stacks. In the filmstrip each Stack's frames share a thin underline, and the open Photo's Stack is underlined in white.

For Looks, Greg tunes one Pick and syncs it, or applies a Preset. Before and after shows as split tiles. AI edits apply directly, with one undo for the whole batch. In deep edit, each Mask is a card with its own sliders.

Optics opens with Lens corrections, a three-way tray (As camera, On, Off) above Lightroom's Remove chromatic aberration checkbox, with one faint line saying where the data comes from. Off is the default (his Lightroom leaves them off, ADR 0023) and doesn't count as a change in the section's count.

No surface ever crops a photo to its frame (`.photo img` is `object-fit: contain`): grid tiles, the filmstrip, Cull mode's frames, rails and Export tiles show the whole photo letterboxed in the well, as Lightroom does. A photo shown large (Loupe, Edit, Compare, the Navigator) keeps its own shape: a portrait stands upright with the stage dark around it, and a cropped render shows at its crop, never cut to 3:2 (Greg, 2026-11-01, after heads were cut off a portrait in the Loupe). `PhotoView` sets `--ar` from the image it shows; frames size from it.

Copy, Paste and Sync settings follow Lightroom (Greg, 2026-10-21). ⇧⌘C opens Copy settings, a small dialog of Settings groups in two columns (White balance to Retouch ticked, Masks, Spot removal and Crop not, as Lightroom does) that remembers the last choice; ⇧⌘V pastes on the selection or the current Photo, ⌥⌘V pastes the previous Photo's settings with those groups, and ⇧⌘S (or the grid's right-click menu) syncs the current Photo to the rest of the selection through the same dialog. Every paste is one Undo step. A dialog's Esc only closes the dialog: screens pass `ESC_OUTSIDE_DIALOGS` to their own Esc.

The Edit panel copies Lightroom's (Greg, 2026-10-18: "just copy Lightroom for starters"). A thin tool strip down the right edge opens Edit (E), Crop (C), Heal (H), Masking (M), Presets (⇧P) and History. Edit has Auto (⇧A) and B&W (V) on top, a Profile, then the Suggestions (each with its name and reason), a Suggestion's Amount (0 to 150%) with Accept and Dismiss and what it changes, and one-click fixes that toggle (Enhance sky, Brighten faces, Even skin, Lift shadows). Auto adds the fixes a Photo clearly needs at a gentle Amount; those chips show ticked with the Amount in faint mono ("40%"), and a click takes one off (Greg, 2026-11-02). Tab and ⇧Tab step through the Suggestions from any tool and bring up Edit, R asks for new ones, and while they come a bar with the stage, ETA and Cancel sits over developing tiles. The takes used to be a strip under the photo and Looks a Recommended row here; Greg chose one place for the AI, with the photo keeping its height, and the recommended Looks moved to Presets (2026-10-22). Below come collapsible Light and Color sections in Lightroom's order and names, each with an eye that previews the photo without it, then Color mixer and Retouch, closed until opened. Only sliders the engine renders appear. Crop has aspect ratios, Straighten and a crop box dragged on the uncropped photo, plus Lightroom's Straighten tool (a button, or ⌘-drag on the photo): draw along a horizon or wall and the photo turns so it is level or plumb (2026-10-22). Masking shows Create new mask as a grid of ten in Lightroom's order (Subject, Sky, Background, People, Hair, then Brush, Linear, Radial, Color and Luminance ranges), the Photo's Masks as rows, and for a People Mask Lightroom's Select People. The selected Mask lists its components under it, indented with an Add, Subtract or Intersect icon, and Add, Subtract and Intersect sit below the rows as menus of the kinds that need no setup; a Color range starts by clicking a colour on the photo (up to five), a Luminance range shows From, To and Smoothness over a tone ramp. Amount (0 to 200) leads the selected Mask's sliders (2026-10-22). Linear and Radial Masks are placed with handles on the photo. Heal is Lightroom's Heal and Clone (2026-10-21): the photo shows uncropped, a click covers that spot from a source Argus picks, drawn as a dashed circle joined by a line, and either circle drags. Heal or Clone, Size, Feather and Opacity set the next Spot or change the selected one; [ and ] size the brush, / picks a new source, Delete removes. Hovering any Preset or fix previews it on the photo through the engine. Presets has Auto, then an Amount slider named after the Preset that's on, then "Suggested for this Shoot" (the AI's top six, with its reason on hover and Rank again; until the AI has ranked the Shoot, the Looks that suit this photo), then Lightroom-style groups collapsed except Essentials; clicking an applied Preset takes it off (2026-10-21). A + in the Presets header (⇧⌘N) is Lightroom's Create Preset: a name and the Settings groups in the Copy settings dialog's two columns (all but White balance and Masks ticked), and the person's own Presets show as a Yours group above Suggested, with Update, Rename and Delete on right-click (2026-10-22). Lens Blur is Lightroom's, as in the agreed mockup (2026-10-22): a closed section after Effects with Amount, then (once Amount is above 0) Bokeh as four icon segments (Circle, Bubble, Blade, Ring), Boost, the Focal range as Subject or Custom with a crosshair (F) to focus on a clicked point, and a depth bar: the depth histogram far to near over the depth ramp with two handles for the range, dimmed outside it. Visualize depth (⇧Z) swaps the photo for the colour depth map. Refine is Off, Focus or Blur: paint on the uncropped photo what stays sharp or goes to the background, ⌥ flips, [ and ] size the brush, Clear removes the strokes. While depth is first computed a "Finding depth" bar shows. The Navigator starts closed and remembers when the person opens it.

People follows Lightroom's People view (as mocked, 2026-10-22). A sidebar row opens a page of round face tiles: Named people first (sorted by most Photos or by name, with a Find field), then To name, one tile per group of faces that look alike. Each group has a small name field under it; typing offers people already named, ↵ names the whole group, and when a group looks like someone named the field says "Name?" with a ✓ to confirm. ⇧-click selects several groups, ⌫ hides faces that aren't worth naming, and dragging a group onto a named person merges it in. A person's page shows "Is this Maya?" faces on top (Y, N, ←→, ⇧↵ confirms all), then their Photos by Shoot, with Open in grid. Faces are only ever named by the person: the AI groups and suggests, never names.

### Applying to many Photos

One pattern for every edit that reaches more than one Photo (Greg, 2026-11-02, after using Apply look: "I love the pop-over 'Apply to all' kind of experience. I think this should be my average experience when applying edits to everything"). The button that starts it opens a popover anchored to it, never a page or a modal over the photo. The popover draws every Photo it will change as it will look, each worked out for that Photo (matched light, faces found again), with a real bar while they draw. It defaults to the Picks with All but Rejects one click away, gives each Photo a tick to leave it out, dims and keeps what the person edited by hand, and marks what deserves a look. Return applies to the ticked Photos as one Undo, Esc closes with nothing changed, and a toast confirms with Undo. Nothing is queued as takes to accept somewhere else. A quiet offer may suggest it after a related edit, but never pops up by itself. Built on one shared frame, `ui/ApplyPopover.tsx` (`ApplyBody`, `ApplyPopover` on a button, `ApplyPopoverAt` for a key or menu, which sits under the toolbar at the right): Apply look (`ui/ApplyLook.tsx`), Crop & straighten (`ui/Framing.tsx`), and Paste, Sync, Apply this edit, Auto, Cull's A, Crop like this, and Sync to Look (`ui/ApplyEdit.tsx`, tiles from the engine's `apply_preview`). While it is open the popover owns the keyboard as a dialog would, so the screen behind hears no flag or arrow keys. An edit on one Photo applies at once with no popover. A new many-Photo edit fills `ApplyBody` with its own tiles and words rather than drawing its own popover.

## Components

Use existing libraries and don't hand-roll what they already do: shadcn/ui on Radix primitives for controls and dialogs, Tailwind with the tokens below as theme variables, cmdk for the ⌘K palette, TanStack Virtual for the photo grid, Sonner for undo toasts, lucide for icons. Keep screens thin: they read state and call tool-layer verbs, so a layout can be thrown away without touching anything underneath. Grids use `size="tile"` thumbnails and no blur or filter per tile (`docs/agents/performance.md`).

## Tokens

| Token | Value | Use |
|---|---|---|
| bg | #141414 | chrome and sidebar (translucent in the Mac app) |
| panel | #1B1B1A | content: grid, side panel |
| canvas | #151515 | neutral ground behind the photo in Loupe and Edit |
| photo-well | #1B1B1B | neutral placeholder under grid and filmstrip thumbnails |
| raised | #222221 | cards, composer, the Apply popover (solid: photos are judged in it) |
| raised-2 | #262625 | raised rows |
| glass | #212120 at 82% + blur | menus, ⌘K palette, tooltips |
| border | white 6.5% | panel and card hairlines |
| border-strong | white 10% | inputs, popovers, the search field |
| border-hover | white 16% | hovered tiles, inputs, cards |
| hover / press / selected | white 4% / 7% / 6% | interaction washes over any surface |
| chip | white 7.5% | the one active item in a quiet group, the selected sidebar row |
| fill / fill-hover | white 5% / 8.5% | secondary buttons, keycaps, tray groups (no outline) |
| accent | #D97757 | Claude terracotta: progress, focus, selection |
| accent-strong / on-accent | #F09A75 / #21150F | primary button and checked box fill and its text |
| action-hover | #FFAB88 | primary button on hover with dark text |
| accent-hover | #D2694A | accent text that needs a touch more weight, such as an AI keyword chip |
| ring | #D97757 at 70% | keyboard focus |
| highlight | inset white 4%, 1px | the inner top highlight on raised surfaces |
| text | #F0EFEC | primary text |
| text-2 | #C3C1BA | secondary text |
| text-3 | #A09F99 | captions, counts, quiet key hints |
| pick | #8ABAFF | Pick |
| pick-bg / pick-line | #191F28 / #2D4466 | a Pick flag's fill and outline, and the AI author tag |
| reject | #F0716B | Reject |
| reject-bg / reject-line | #2C1615 / #6A2C29 | a Reject flag's fill and outline, and a rejected burst chip |
| done | #7FD1A8 | completed steps |
| shoot | #E0AC5A | current Shoot marker, Best Photos |
| stack-sheet-1 / -2 | #4A4A47 / #343432 | the sheets above a collapsed Stack |
| stack-band / -hover | white 9% / 14% | the band behind an expanded Stack |
| stack-line | white 40% | a Stack's underline in the filmstrip |
| depth-ramp | #1A0F47 → #FCE08C (5 stops) | Lens Blur's depth, far to near: the depth bar and Visualize depth |
| depth-out | #111111 at 62% | dims depths outside the focal range, and the histogram bars |
| refine-focus / refine-blur | white 28% / black 38% | Lens Blur Refine brush dots on the photo |
| row-h | 28px | sidebar and list rows |
| rail-w | 232px | every mode's left column; the mode switch starts after it |
| tone-0 / tone-1 | #000 / #fff | ends of a tone ramp (the Luminance range band), pure black and white in any theme |
| tick-quiet | black 55% | the quiet tick on an Import tile Argus ticked for you |
| icon | 14px | row icons (13px in headers) |
| fast / ease-out | 120ms / cubic-bezier(0.16, 1, 0.3, 1) | transitions |
| pop | layered shadow | every popover, menu, dialog, toast and tooltip |

In the Mac app the title bar is an overlay (traffic lights sit over the sidebar, headers drag the window) and the sidebar shows the system's translucent sidebar material; content stays opaque. `?chrome=mac` previews that layout in a browser. Raised surfaces get a 1px inner top highlight.

## Checking a UI change

`npm run design-lint` (also part of `just check`) fails when a file gains a color literal outside the token blocks, a radius or font size off the scales above, a bare `<kbd>`, a spinner or an em-dash in UI text. It is a ratchet over `prototype/scripts/design-lint-baseline.json`: older code keeps its count until someone cleans it, and `--update` lowers the baseline after a cleanup. `just layout` checks headers, footers and the Status bar (and the sidebar squeezed to 150 px) for wrapped or clipped labels. Labels in a bar or the sidebar never wrap: they ellipsize, and secondary bits like a version number drop out first (Greg, 2026-10-20, after Restart to update wrapped). `node prototype/scripts/design-shots.mjs OUTDIR '?chrome=mac#/cull'` takes retina shots of the window, sidebar and Cull toolbar (any route works, e.g. `#/loupe/p3`, `#/bursts`) to look at before and after.

Search by meaning is a one-time download, offered in Settings › AI and Compute › Search as a Download button that turns into a progress bar with MB and an ETA while it runs (Greg, 2026-10-22: download on first use rather than bundle it). Until it is installed, ⌘K searches by words alone.
