# Argus prototype

A clickable, dummy-data version of the Argus MVP, for refining the UI and flow before the real Tauri app exists. It is React + TypeScript on Vite, so its screens and domain types can seed `app/` later. Nothing here touches real photos: the 112 "photos" are painted on a canvas from a fixed seed, and the Agent is a keyword script.

## Run it

```sh
cd prototype
npm install
npm run dev        # http://localhost:5173
```

Start at Import, or jump straight in with `#/cull`, `#/loupe/p15`, `#/moments/sel/p1,p2,p3` or `#/edit/p15` (any hash other than `#/import` skips Import and starts with AI Verdicts already written).

## What's in it

- **Import**: a dialog over the grid. Card or folder, Shoot name, destination path (no spaces), then it opens the Shoot straight away and culls when previews are ready.
- **Cull grid**: Lightroom flags (`Z`/`P` `X` `U`, jump to next), hover flag buttons, right-click menu, Shift/⌘-click multi-select, filters for Picks, Rejects and Unflagged, Stacks collapsed to their best frame, Comfortable/Dense density, virtualized with TanStack Virtual.
- **Loupe**: face boxes with blink flags, signals, three flag buttons, Stack filmstrip.
- **Cull's Survey**: every moment side by side; `C` in the grid opens it on a Stack or a selection, `Z`/`X` flag and `↵` keeps your Picks and rejects the rest (Compare and the Look screen were retired 2026-11-29).
- **Suggestions** (in Edit): a strip of takes under the photo, like Lightroom's preset previews. `Tab` previews the next take on the photo (with what it changes in the panel), `↵` accepts it as a new Version, `⌫` dismisses it, `R` asks for new takes, and **Apply to the rest** (`⌘⇧A`) matches every other Photo to this one as Suggestions. Live, takes come from the engine's background Queue (`src/data/suggestions.ts`) and a chip in the header shows its progress. In the grid, tiles show how many takes are waiting and `A` accepts the first take on every selected Photo as one undo.
- **Deep edit**: Mask cards (face, sky, region, brush), global sliders, Version history, readable Recipe JSON, hold `\` for before.
- `⌘K` palette (cmdk), Export mode (`⌘E`), Sonner toasts with Undo, provider picker.

What Greg chose and why is in [DECISIONS.md](DECISIONS.md).

## Live mode (real Photos)

The prototype can run on a real Library instead of the painted dummy Shoot. Inside the desktop app (`app/`) it always does. In a browser, build one with the engine CLI, start the bridge, and open the dev server with `?library=live`:

```sh
cargo build --profile fast -p argus-cli
../target/fast/argus import ~/Pictures/some-shoot --library ~/tmp/argus-lib
../target/fast/argus serve --library ~/tmp/argus-lib     # 127.0.0.1:7878
npm run dev    # then open http://localhost:5173/?library=live#/cull
```

Vite proxies `/api` and `/previews` to the bridge. The grid shows the newest Shoot with the engine's own preview JPEGs, and every flag change (including undo) is written back to the Library. The grid toolbar's AI cull runs the real Shoot-wide cull through the bridge (`argus cull` underneath) and reloads with its Verdicts, reasons and Stacks. Import picks a real folder and opens the new Shoot, and the sidebar switches between Shoots. Edit's sliders write the Photo's Recipe through the engine, and the Edit screen reloads its History from the Library. `src/data/live.ts` is the adapter and `src/data/backend.ts` the transport (Tauri `invoke` in the app, `/api/<command>` on the bridge). `npm run live <library-dir>` is the self-test. It copies the Library to a temp folder, starts the bridge and Vite, checks the grid loads engine previews, presses flag, star and undo keys and confirms they reached the Library, runs the AI cull from the toolbar against a mock model endpoint, runs Auto all and undoes it, exports the Picks from Export mode, presses `R` for Suggestions and accepts one, adds a Sky Mask, and writes `out/shots/live-*.png` (`--only <steps>` runs a few).

## Variants

When there's an open design question, add a `Decision` in `src/store/variants.tsx` and read it with `useVariant(id)`. The amber Variants panel (`⇧V`) then appears with the options, a notes field and "Copy all feedback". It hides while the list is empty, as it is now.

## Self-test loop

```sh
npm run check      # typecheck + screenshots + smoke tests
npm run shots look # only shots whose name contains "look"
npm run dead-code  # knip: unused files, exports and dependencies (config in knip.json)
npm run preset-parity  # src/domain/presets.ts against the engine's apply_preset, every built-in Preset
```

`scripts/shots.mjs` starts Vite, drives Chromium with Playwright, writes PNGs of every screen to `out/shots/`, and runs smoke checks through the real UI (flag keys and jump-to-next, click to clear, multi-select and batch undo, the selection Survey, Agent creates Masks, no spaces in the import path). It exits non-zero on any page error or React warning.

## Share it

`npm run artifact` builds a single self-contained page at `out/argus-prototype.html` for publishing as a Claude artifact. The current one is https://claude.ai/artifact/HLjvuatNrWyscv7pDSHKPu.

## Layout

- `src/domain/`: glossary types, Looks, and `render.ts`, which turns a Recipe into CSS layers (a stand-in for the WGSL pipeline)
- `src/data/`: the seeded dummy Shoot and the canvas painter
- `src/store/`: the Library reducer (verbs mirror the tool layer: set Verdict, apply Look, sync Look, write Recipe, undo) and the Variants registry
- `src/agent/`: the scripted Agent and its panel
- `src/components/ui/`: shadcn/ui components; `src/ui/`: Argus compositions (flags, kit, overlays)
- `src/screens/`: one file per screen, kept thin so it's cheap to throw away
