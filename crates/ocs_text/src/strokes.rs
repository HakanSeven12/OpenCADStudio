//! What a laid-out text draws: groups of glyph runs and lines, each at its own
//! place.

use std::borrow::Cow;

/// One group of glyph strokes with its world-space origin stored in f64.
/// Strokes are in glyph-local space (origin = [0,0]) so that the large
/// world offset can be subtracted with f64 precision in tessellate.rs.
///
/// `color`, when set, overrides the entity colour for just this group — used
/// by MTEXT inline `\C` / `\c` per-run colour. Strokes sharing the same
/// (color, None) override are merged into one WireModel downstream; runs with
/// distinct colours emit their own WireModel.
pub struct TextStroke {
    pub shape: TextShape,
    pub origin: [f64; 2],
    pub color: Option<[f32; 3]>,
    /// The group is a `\C256;` (ByLayer) run: `color` is the entity layer's
    /// colour. Inside a block, a member on layer 0 takes the colour of the
    /// block reference's layer instead, which the block cache gives it.
    pub by_layer: bool,
    pub plane: Option<TextPlane>,
}

pub type Stroke = Vec<[f32; 2]>;

/// What a text group draws.
pub enum TextShape {
    /// Glyphs, drawn from the glyph atlas as SDF quads (see
    /// `scene::text::glyph_quads`). Heights are raw (pre annotation-scale), as
    /// those of `Lines`: both paths apply the annotation scale themselves.
    Run(GlyphRun),
    /// Lines that are no glyphs: an underline, a fraction's bar, a frame.
    Lines(Vec<Stroke>),
}

impl TextStroke {
    pub fn run(&self) -> Option<&GlyphRun> {
        match &self.shape {
            TextShape::Run(run) => Some(run),
            TextShape::Lines(_) => None,
        }
    }

    /// The group's strokes and fill triangles, those of its glyphs for a run.
    ///
    /// The drawing shows a run from the glyph atlas, so its outlines are traced
    /// only where they are asked for: a text in a script whose letters join,
    /// an exploded text, a text's extents.
    pub fn outlines(&self) -> (Cow<'_, [Stroke]>, Vec<[f32; 2]>) {
        let run = match &self.shape {
            TextShape::Run(run) => run,
            TextShape::Lines(lines) => return (Cow::Borrowed(lines), Vec::new()),
        };
        let (strokes, fill_tris) = crate::lff::tessellate_text_run(
            [0.0, 0.0],
            run.height,
            run.rotation,
            run.width_factor,
            run.oblique,
            run.tracking,
            &run.font,
            &run.text,
        );
        (Cow::Owned(strokes), fill_tris)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TextPlane {
    pub origin: [f64; 3],
    pub scale_origin: [f64; 3],
    pub x_axis: [f64; 3],
    pub y_axis: [f64; 3],
}

/// The plane a run lies in when its entity's normal is not the drawing's
/// Z axis: the run's origin (in the entity's object coordinates, at
/// elevation `z`) and the object system's X and Y axes, in world space.
/// `None` for a run in the XY plane, which is drawn as it is.
pub fn ocs_text_plane(
    normal: document::types::Vector3,
    origin: [f64; 2],
    z: f64,
) -> Option<TextPlane> {
    if normal.x.abs() < 1e-12 && normal.y.abs() < 1e-12 && normal.z > 0.0 {
        return None;
    }
    let m = document::types::Matrix3::arbitrary_axis(normal);
    let world = |v: document::types::Vector3| {
        let w = m * v;
        [w.x, w.y, w.z]
    };
    let at = world(document::types::Vector3::new(origin[0], origin[1], z));
    Some(TextPlane {
        origin: at,
        scale_origin: at,
        x_axis: world(document::types::Vector3::new(1.0, 0.0, 0.0)),
        y_axis: world(document::types::Vector3::new(0.0, 1.0, 0.0)),
    })
}

/// Per-run text-layout inputs needed to reproduce a run as SDF glyph quads.
#[derive(Clone, Debug)]
pub struct GlyphRun {
    pub text: String,
    pub font: String,
    /// Raw height in drawing units (annotation scale applied later).
    pub height: f32,
    pub rotation: f32,
    pub width_factor: f32,
    pub oblique: f32,
    pub tracking: f32,
    /// Bold run — the SDF glyph bakes with a wider pen (thicker strokes).
    pub bold: bool,
    /// The run's inline colour when given as an index (`\C`), which the
    /// stroke colour alone cannot tell from a true colour.
    pub aci: Option<u8>,
}
