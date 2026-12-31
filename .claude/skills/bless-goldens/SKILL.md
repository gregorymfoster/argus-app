---
name: bless-goldens
description: Re-accept the golden reference images after a deliberate pipeline, colour or tone change makes `golden` tests fail. Use when engine/tests/golden.rs fails and the new look is intended; do not use to silence a regression.
---

# Bless goldens

Goldens are two sets, one picture per `fixtures/raw/*.ARW`: `fixtures/develop` is today's rendering at Greg's usual sliders, and `fixtures/golden` the rendering before 2026-12-31, which older Versions keep and which should never change. The test (`engine/tests/golden.rs`) fails if any channel's MAE exceeds 1.0 (0..255 scale).

## 1. Decide: intended change or regression?

A failure prints MAE per channel and writes, for each failing Photo:

- `out/<set>/<stem>_actual.png` the new render
- `out/<set>/<stem>_diff.png` |actual - reference| x8 (bright = changed)

Look at them with the Read tool before doing anything else: `_actual.png`, `_diff.png`, and the reference `fixtures/<set>/<stem>.png`.

- **Bless** only if you changed the look on purpose (exposure, curve, white balance, colour matrix, demosaic quality) and the diff matches what you meant to change: broad and smooth for a tone/colour change, edges only for a demosaic/sharpening change, and every Photo moved the way you expect.
- **Regression** if the diff shows something you did not intend: localised blotches, colour casts, banding, shifted or rotated image, one Photo changing alone, or a "refactor" that moved MAE at all. Fix the code, do not bless. Dimension mismatches are never a reason to bless unless the output size changed on purpose.

## 2. Bless

```
just bless
```

Without `just`: `ARGUS_BLESS=1 cargo test --profile fast --test engine golden::`. Then `git status --short fixtures/develop fixtures/golden` shows which references changed (each PNG should stay under ~1.5 MB).

`new_reference_pictures_come_with_a_new_render_version` now fails: raise `export::RENDER_VERSION`, so the grid, proofs and exports drawn before are drawn again, and put the new pair in `SHOWS`. A cloud session can't push `fixtures/golden` (Git LFS); there, copy `out/develop/<stem>_actual.png` over the changed reference instead of blessing.

## 3. Verify and commit

1. View every changed PNG with the Read tool. They must be sane photos (right orientation, colour, exposure, no artefacts).
2. Run the plain test again (`cargo test --profile fast --test engine golden::`); it must pass.
3. Commit the PNGs together with the code change, and say why the look changed in the message (e.g. "Raise default exposure to 1.0 EV; goldens re-blessed, midtones ~+3 levels").
