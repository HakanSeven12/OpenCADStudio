# Third-party code

## ecw2tiff (MIT)

Native ECW attachments use the Rust decoder from [ecw2tiff](https://github.com/itamarwe/ecw2tiff).
The pinned revision provides its [license](https://github.com/itamarwe/ecw2tiff/blob/20aab5cb82c010cf23fbdd37fece1a4c97bd3b9b/LICENSE)
and [provenance statement](https://github.com/itamarwe/ecw2tiff/blob/20aab5cb82c010cf23fbdd37fece1a4c97bd3b9b/PROVENANCE.md).

## solidcore (Apache-2.0)

[solidcore](https://github.com/tangency-labs/solidcore), a Rust port of
NVIDIA's USD BRep SMLib and SM_API (Copyright (c) 2020-2026 NVIDIA
CORPORATION & AFFILIATES, Apache-2.0).

- Vendored crates `crates/step-export` and `crates/solidcore-record` (the
  Part 21 parser, STEP geometry and units readers, the neutral B-rep model and
  its ISO 10303-21 writer), with their `LICENSE` and `NOTICE`. What was copied
  and changed is in `crates/step-export/VENDORED.md`.
- `src/io/step_import.rs`: the readers for `SURFACE_OF_REVOLUTION`,
  `SURFACE_OF_LINEAR_EXTRUSION`, `OFFSET_SURFACE`, `RECTANGULAR_TRIMMED_SURFACE`,
  the Bezier, uniform and quasi-uniform B-splines (their implied knots),
  `PARABOLA`, `HYPERBOLA`, `PCURVE`, `POLY_LOOP`/`FACETED_BREP`, `VERTEX_LOOP`
  and uncertainty units follow solidcore's `solidcore-record/src/step/read.rs`
  and `units.rs`; the reader's caps follow its `p21.rs`, and the seeded panic
  fuzz test its `solidcore-step/tests/panic_fuzz.rs`.
- `src/io/step.rs`: the kernel body to STEP model adapter follows
  solidcore's `step-export/src/brep_to_model.rs`.
- `tests/fixtures/step/solidcore/*.step`: the STEP fixtures of
  `crates/solidcore-step/tests/fixtures/`, unchanged.
- `examples/step_eval.rs` writes the `eval FILE --json-out OUT` form that
  Solidcore's `bench/step/run.py` reads; no Solidcore code is copied.

## Open BIM Suite (LGPL-3.0-or-later)

[Open BIM Suite](https://github.com/OpenAEC-Foundation/open-bim-suite)
v2026.46.5, `src/drawing.rs`: the floor-plan sectioning in
`src/ifc_plan/section.rs` is adapted from it and distributed under GPL-3.0
(LGPL-3.0 section 2(b)).

## Widths of letters in fonts that are not on the computer

`assets/fonts/known_fonts.bin` says how wide each letter is in the fonts that
drawings name, so that text keeps its length when another font stands in. It has
numbers only, no outlines, read from the fonts and data below;
`assets/fonts/known_fonts.txt` says which one for every name.

- [Liberation](https://github.com/liberationfonts) 2.1.5,
  [Carlito](https://github.com/googlefonts/carlito) 1.104,
  [Selawik](https://github.com/microsoft/Selawik) 1.01,
  [Gelasio](https://github.com/SorkinType/Gelasio) 1.008,
  [Comic Relief](https://github.com/loudifier/Comic-Relief) 1.200,
  [Lato](https://www.latofonts.com) 2.015 and
  [Noto](https://github.com/notofonts) (OFL-1.1); Liberation Sans Narrow 1.07.5
  (GPL-2.0 with a font exception).
- Caladea 1.002 of 2013 (Apache-2.0), from Chromium OS.
- The Tahoma of [Wine](https://gitlab.winehq.org/wine/wine) (LGPL-2.1-or-later).
- The [URW++ base 35 fonts](https://github.com/ArtifexSoftware/urw-base35-fonts)
  (AGPL-3.0 with a font exception).
- [DejaVu](https://dejavu-fonts.github.io) 2.37 (Bitstream Vera licence) and the
  Ubuntu fonts (Ubuntu Font Licence 1.0).
- How high the capitals of some of those typefaces stand:
  [capsize](https://github.com/seek-oss/capsize) (MIT, Copyright (c) 2021 SEEK) and
  Adobe's metrics of Times and Courier, which may be used for any purpose.
- The Hershey fonts, from
  [hershey-fonts](https://github.com/kamalmostafa/hershey-fonts), whose letters most
  of the stroke fonts in `assets/fonts` have too. They may be used by anyone for any
  purpose, in any format but the one of the U.S. NTIS, with this acknowledgement:
  the Hershey Fonts were originally created by Dr. A. V. Hershey while working at
  the U. S. National Bureau of Standards. The format of the font data in that
  distribution was originally created by James Hurt, Cognition, Inc., 900 Technology
  Park Drive, Billerica, MA 01821 (mit-eddie!ci-dandelion!hurt).

The widths of the fonts for technical drawings (`isocp`, `ISOCPEUR` and others) are
those of ISO 3098, type B, for the letters of `iso3098.lff`.
