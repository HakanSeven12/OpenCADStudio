//! Vector edges over a shaded viewport's plot raster.
//!
//! A shaded viewport plots as an image the GPU renders off screen (in tiles).
//! The edges of its solids are drawn over that image as vectors, kept only
//! where the depth of the same render shows them: every edge is sampled at
//! sub-pixel steps, each sample is projected with the camera the viewport is
//! rendered with, and compared with the mesh depth of the pixels around it.
//! The visible runs are joined into polylines and thinned to a chord on the
//! sheet, so the vectors match the image without a second hidden-line pass.

use crate::scene::model::mesh_model::MeshLodSet;
use crate::scene::view::camera::Camera;
use document::Handle;
use glam::{DMat4, DVec3, DVec4};

/// Longest step between two samples of an edge, in raster pixels.
const SAMPLE_STEP_PX: f64 = 0.5;
/// Most samples one viewport takes; past it the step grows.
const MAX_SAMPLES: f64 = 2.0e7;
/// How far behind the depth of the pixels around it a sample may lie and
/// still show, in raster pixels of the model at that point: the faces an
/// edge bounds meet it within a pixel or two of slope and chord.
const DEPTH_TOLERANCE_PX: f64 = 2.0;

/// The edges of one plotted object in a viewport.
#[derive(Debug, Clone)]
pub struct PlotEdgeSource {
    pub handle: Handle,
    /// Absolute WCS segments as `a, b, NaN` triples.
    pub points: Vec<[f64; 3]>,
    pub color: [f32; 4],
    pub line_weight: f32,
    pub plot_visible: bool,
    pub effective_layer: Option<std::sync::Arc<str>>,
}

/// What [`crate::scene::Scene::shaded_plot_edges`] finds for a viewport.
#[derive(Clone)]
pub struct ShadedPlotEdges {
    pub camera: Camera,
    pub sources: Vec<PlotEdgeSource>,
    /// The viewport's clip boundary on the sheet, when it has one.
    pub clip: Option<Vec<[f64; 2]>>,
}

/// The colour a shaded viewport's edges plot in: the screen's rule for the
/// edges of a solid (its edge colour, else its own, through the visual
/// style), and where the style gives no colour of its own, a dark shade of
/// the body's, since an edge in the body's own colour vanishes over its
/// shaded faces.
pub fn plot_edge_color(set: &MeshLodSet) -> [f32; 4] {
    /// Share of a body's colour its edges keep over its shaded faces.
    const EDGE_SHADE: f32 = 0.3;
    let body = set.display_color().unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let base = set.edge_color.unwrap_or(body);
    match set.visual_style.as_ref() {
        Some(style) if style.edge_color.is_some() => style.edge_color(base),
        style => {
            let [r, g, b, a] = base;
            let opacity = style.map_or(1.0, |style| style.edge_opacity);
            [r * EDGE_SHADE, g * EDGE_SHADE, b * EDGE_SHADE, a * opacity]
        }
    }
}

impl crate::scene::Scene {
    /// The camera a paper viewport renders with, the edges of the solids it
    /// shows (the meshes its render draws, its hidden layers left out),
    /// coloured as a shaded viewport plots them, and its clip boundary on
    /// the sheet when it is not a plain rectangle.
    pub fn shaded_plot_edges(&self, viewport: Handle) -> Option<ShadedPlotEdges> {
        use document::EntityType;
        let Some(EntityType::Viewport(entity)) = self.session.document.get_entity(viewport) else {
            return None;
        };
        let clip = crate::entities::viewport::is_clipped(entity)
            .then(|| {
                self.clip_boundary_polygon(entity.clip_boundary_handle, entity.center.z as f32)
                    .into_iter()
                    .map(|[x, y, _]| [f64::from(x), f64::from(y)])
                    .collect::<Vec<_>>()
            })
            .filter(|ring| ring.len() >= 3);
        let camera = self.camera_for_viewport(viewport)?;
        let hidden = self.viewport_hidden_handles(viewport);
        let meshes = self.meshes_for_viewport(viewport, &hidden);
        let view = (camera.rotation * glam::Vec3::Z).as_dvec3().to_array();
        // A mesh without edges of its own shows on screen every triangle
        // edge; drawn at a lineweight those run together, so it plots the
        // edges that draw its shape.
        let edgeless = crate::scene::project::EdgelessMesh::Features {
            eye: matches!(
                camera.projection,
                crate::scene::view::camera::Projection::Perspective
            )
            .then(|| camera.eye().to_array()),
        };
        let mut sources = Vec::new();
        for set in meshes.iter() {
            let Some(handle) = set.entity_handle() else {
                continue;
            };
            let points = crate::scene::project::mesh_set_edge_points(set, view, edgeless);
            if points.is_empty() {
                continue;
            }
            let entity = self.session.document.get_entity(handle);
            let line_weight = entity.map_or(0.0, |entity| {
                crate::scene::view::render::render_style_for_viewport(
                    &self.session.document,
                    entity,
                    Some(viewport),
                )
                .3
            });
            let plot_visible = entity.is_none_or(|entity| {
                self.session
                    .document
                    .layers
                    .get(&entity.common().layer)
                    .is_none_or(|layer| layer.is_plottable)
            });
            sources.push(PlotEdgeSource {
                handle,
                points,
                color: plot_edge_color(set),
                line_weight,
                plot_visible,
                effective_layer: set.effective_layer.clone(),
            });
        }
        Some(ShadedPlotEdges {
            camera,
            sources,
            clip,
        })
    }
}

/// Maps model points onto the viewport's plot raster, the way the GPU
/// renders it: the viewport's camera over its whole paper rectangle.
#[derive(Debug, Clone)]
pub struct EdgeProjection {
    view_proj: DMat4,
    eye: DVec3,
    perspective: bool,
    /// Unit vector from the target towards the eye.
    toward_eye: DVec3,
    /// The viewport's paper rectangle `[min_x, min_y, max_x, max_y]`.
    rect: [f64; 4],
    /// Raster pixels per paper unit.
    per_unit: f64,
    /// Paper y of the raster's top row.
    top: f64,
}

/// A model point on the raster: its pixel position (from the raster's
/// top-left corner) and its depth as the GPU stores it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RasterPoint {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl EdgeProjection {
    /// The projection of `camera` (the viewport's own, as the render uses
    /// it) onto the paper rectangle `rect`, rasterized at `per_unit` pixels
    /// per paper unit with row 0 at paper y `top`.
    pub fn new(camera: &Camera, rect: [f64; 4], per_unit: f64, top: f64) -> Self {
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: (rect[2] - rect[0]).max(1e-9) as f32,
            height: (rect[3] - rect[1]).max(1e-9) as f32,
        };
        let toward_eye = (camera.rotation * glam::Vec3::Z)
            .as_dvec3()
            .normalize_or(DVec3::Z);
        Self {
            view_proj: camera.view_proj_rte(bounds).as_dmat4(),
            eye: camera.eye(),
            perspective: matches!(
                camera.projection,
                crate::scene::view::camera::Projection::Perspective
            ),
            toward_eye,
            rect,
            per_unit,
            top,
        }
    }

    /// An explicit projection, for tests.
    #[cfg(test)]
    pub(crate) fn from_parts(
        view_proj: DMat4,
        eye: DVec3,
        rect: [f64; 4],
        per_unit: f64,
        top: f64,
    ) -> Self {
        Self {
            view_proj,
            eye,
            perspective: false,
            toward_eye: DVec3::Z,
            rect,
            per_unit,
            top,
        }
    }

    fn clip(&self, p: DVec3) -> DVec4 {
        self.view_proj * (p - self.eye).extend(1.0)
    }

    /// `p` on the raster, or `None` when it lies outside the viewport's
    /// frustum (beside it, or before or past its near and far planes).
    pub fn project(&self, p: DVec3) -> Option<RasterPoint> {
        let (at, ndc) = self.raster_ndc(p)?;
        (ndc.x.abs() <= 1.0 && ndc.y.abs() <= 1.0 && (0.0..=1.0).contains(&ndc.z)).then_some(at)
    }

    /// `p` on the raster wherever it falls, with its normalized device
    /// coordinates; `None` behind the eye.
    fn raster_ndc(&self, p: DVec3) -> Option<(RasterPoint, DVec3)> {
        let clip = self.clip(p);
        if !(clip.w > 1e-12) {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        let paper_x = self.rect[0] + (ndc.x + 1.0) * 0.5 * (self.rect[2] - self.rect[0]);
        let paper_y = self.rect[1] + (ndc.y + 1.0) * 0.5 * (self.rect[3] - self.rect[1]);
        let at = RasterPoint {
            x: (paper_x - self.rect[0]) * self.per_unit,
            y: (self.top - paper_y) * self.per_unit,
            z: ndc.z,
        };
        (at.x.is_finite() && at.y.is_finite() && at.z.is_finite()).then_some((at, ndc))
    }

    /// The paper point of a raster position.
    pub fn paper(&self, x: f64, y: f64) -> [f64; 2] {
        [
            self.rect[0] + x / self.per_unit,
            self.top - y / self.per_unit,
        ]
    }

    /// Depth a point at `p` may lie behind its pixels and still show: how
    /// much nearer the eye `DEPTH_TOLERANCE_PX` raster pixels of model at
    /// `p` would bring it.
    fn depth_tolerance(&self, p: DVec3, at: RasterPoint, model_per_px: f64) -> f64 {
        let toward = if self.perspective {
            (self.eye - p).normalize_or(self.toward_eye)
        } else {
            self.toward_eye
        };
        let nearer = self.clip(p + toward * (DEPTH_TOLERANCE_PX * model_per_px));
        if nearer.w > 1e-12 {
            (at.z - nearer.z / nearer.w).abs()
        } else {
            0.0
        }
    }
}

/// One tile of the mesh depth a render left: `width` × `height` texels
/// (`stride` floats a row), whose texel (0, 0) is raster pixel `origin`.
#[derive(Debug, Clone, Copy)]
pub struct DepthTile<'a> {
    pub depth: &'a [f32],
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub origin: [i64; 2],
}

impl DepthTile<'_> {
    /// The farthest depth of the (up to) 2 × 2 texels whose centres
    /// surround raster point `(x, y)`, or `None` when the texel under it is
    /// not in this tile. A point on a face lies between texel centres of
    /// that face (or of what lies beyond its edge), so the farthest of them
    /// is never nearer than the face at the point; a point behind a face
    /// that covers all four is hidden.
    fn farthest_around(&self, x: f64, y: f64) -> Option<f32> {
        let (w, h) = (i64::from(self.width), i64::from(self.height));
        let under = [
            x.floor() as i64 - self.origin[0],
            y.floor() as i64 - self.origin[1],
        ];
        if under[0] < 0 || under[1] < 0 || under[0] >= w || under[1] >= h {
            return None;
        }
        let u0 = (x - 0.5).floor() as i64 - self.origin[0];
        let v0 = (y - 0.5).floor() as i64 - self.origin[1];
        let mut far = f32::NEG_INFINITY;
        for v in (v0.max(0))..=((v0 + 1).min(h - 1)) {
            let row = v as usize * self.stride as usize;
            for u in (u0.max(0))..=((u0 + 1).min(w - 1)) {
                if let Some(&d) = self.depth.get(row + u as usize) {
                    far = far.max(d);
                }
            }
        }
        far.is_finite().then_some(far)
    }
}

#[derive(Debug, Clone, Copy)]
struct Sample {
    /// Parameter along its segment.
    t: f64,
    x: f32,
    y: f32,
    z: f32,
    tolerance: f32,
    /// Projected inside the frustum at all.
    framed: bool,
    visible: bool,
}

#[derive(Debug, Clone)]
struct SampledSegment {
    source: usize,
    a: DVec3,
    b: DVec3,
    samples: std::ops::Range<usize>,
}

/// The sampled edges of one viewport, waiting for the depth tiles of its
/// render ([`Self::resolve_tile`]) before they become polylines.
#[derive(Debug, Clone)]
pub struct EdgeVisibility {
    projection: EdgeProjection,
    segments: Vec<SampledSegment>,
    samples: Vec<Sample>,
}

impl EdgeVisibility {
    /// Sample every segment of `sources` along the raster.
    pub fn new(projection: EdgeProjection, sources: &[PlotEdgeSource]) -> Self {
        let mut pairs: Vec<(usize, DVec3, DVec3, f64)> = Vec::new();
        let mut total = 0.0;
        for (index, source) in sources.iter().enumerate() {
            for triple in source.points.chunks_exact(3) {
                let (a, b) = (DVec3::from_array(triple[0]), DVec3::from_array(triple[1]));
                if !a.is_finite() || !b.is_finite() || a == b {
                    continue;
                }
                // Its length on the raster, from whichever ends are framed;
                // an edge leaving the frustum is measured to its midpoint.
                let ends = [
                    projection.project(a),
                    projection.project((a + b) * 0.5),
                    projection.project(b),
                ];
                let length = match ends {
                    [Some(p), _, Some(q)] => (p.x - q.x).hypot(p.y - q.y),
                    [Some(p), Some(m), None] | [None, Some(m), Some(p)] => {
                        2.0 * (p.x - m.x).hypot(p.y - m.y)
                    }
                    // Both ends off the frame: sample it coarsely, the frame
                    // may still cut through it.
                    _ => {
                        let span = (b - a).length();
                        let model_per_px =
                            model_per_pixel(&projection, (a + b) * 0.5).unwrap_or(span);
                        span / model_per_px.max(1e-12)
                    }
                };
                let length = if length.is_finite() { length } else { 0.0 };
                total += length;
                pairs.push((index, a, b, length));
            }
        }
        let step = SAMPLE_STEP_PX.max(total / MAX_SAMPLES);
        let mut segments = Vec::with_capacity(pairs.len());
        let mut samples = Vec::new();
        for (source, a, b, length) in pairs {
            let count = ((length / step).ceil() as usize).clamp(1, 1 << 20);
            let model_per_px = model_per_pixel(&projection, (a + b) * 0.5).unwrap_or(0.0);
            let start = samples.len();
            for i in 0..=count {
                let t = i as f64 / count as f64;
                let p = a + (b - a) * t;
                let sample = match projection.project(p) {
                    Some(at) => Sample {
                        t,
                        x: at.x as f32,
                        y: at.y as f32,
                        z: at.z as f32,
                        tolerance: projection.depth_tolerance(p, at, model_per_px) as f32,
                        framed: true,
                        visible: false,
                    },
                    None => Sample {
                        t,
                        x: f32::NAN,
                        y: f32::NAN,
                        z: f32::NAN,
                        tolerance: 0.0,
                        framed: false,
                        visible: false,
                    },
                };
                samples.push(sample);
            }
            segments.push(SampledSegment {
                source,
                a,
                b,
                samples: start..samples.len(),
            });
        }
        Self {
            projection,
            segments,
            samples,
        }
    }

    /// How many samples were taken.
    pub fn sample_count(&self) -> usize {
        self.samples.len()
    }

    /// Leave out the samples within `band` raster pixels of the raster's
    /// sides (`width` × `height` pixels), which the plot paints over to hide
    /// the viewport's screen border.
    pub fn inset(&mut self, width: f64, height: f64, band: f64) {
        for sample in self.samples.iter_mut().filter(|s| s.framed) {
            let (x, y) = (f64::from(sample.x), f64::from(sample.y));
            if x < band || y < band || x > width - band || y > height - band {
                sample.framed = false;
                sample.visible = false;
            }
        }
    }

    /// Leave out the samples outside `ring`, a viewport's clip boundary on
    /// the sheet, as its render leaves out what lies there.
    pub fn clip_to(&mut self, ring: &[[f64; 2]]) {
        if ring.len() < 3 {
            return;
        }
        for sample in self.samples.iter_mut().filter(|s| s.framed) {
            let p = self
                .projection
                .paper(f64::from(sample.x), f64::from(sample.y));
            if !inside_ring(ring, p) {
                sample.framed = false;
                sample.visible = false;
            }
        }
    }

    /// Mark the samples that fall in `tile` and are not behind its depth.
    pub fn resolve_tile(&mut self, tile: &DepthTile<'_>) {
        for sample in self.samples.iter_mut().filter(|s| s.framed) {
            if let Some(far) = tile.farthest_around(f64::from(sample.x), f64::from(sample.y)) {
                // Depth32Float near 1 resolves 6e-8: a few of its steps are
                // the least tolerance worth having.
                let ulps = 4.0 * f32::EPSILON * sample.z.abs().max(f32::MIN_POSITIVE);
                sample.visible = sample.z <= far + sample.tolerance.max(ulps);
            }
        }
    }

    /// The visible parts of the edges as paper polylines, one list per
    /// source (indexed as `sources` was): pieces whose ends meet within
    /// `join` paper units are joined, and every polyline is thinned to a
    /// chord of `chord` paper units.
    pub fn polylines(&self, source_count: usize, join: f64, chord: f64) -> Vec<Vec<Vec<[f64; 2]>>> {
        let mut pieces: Vec<Vec<[[f64; 2]; 2]>> = vec![Vec::new(); source_count];
        for segment in &self.segments {
            let samples = &self.samples[segment.samples.clone()];
            let mut visible: Vec<bool> = samples.iter().map(|s| s.visible).collect();
            close_runs(&mut visible);
            let mut i = 0;
            while i < visible.len() {
                if !visible[i] {
                    i += 1;
                    continue;
                }
                let start = i;
                while i + 1 < visible.len() && visible[i + 1] {
                    i += 1;
                }
                let end = i;
                i += 1;
                // A lone sample is a speck under a pixel.
                if end == start {
                    continue;
                }
                // The run reaches halfway to the hidden neighbours.
                let t0 = if start == 0 {
                    0.0
                } else {
                    0.5 * (samples[start - 1].t + samples[start].t)
                };
                let t1 = if end + 1 == samples.len() {
                    1.0
                } else {
                    0.5 * (samples[end].t + samples[end + 1].t)
                };
                let at = |t: f64| {
                    let p = segment.a + (segment.b - segment.a) * t;
                    self.projection
                        .project(p)
                        .map(|r| self.projection.paper(r.x, r.y))
                };
                // An end past the frame falls back on the last framed sample.
                let p0 = at(t0).or_else(|| at(samples[start].t));
                let p1 = at(t1).or_else(|| at(samples[end].t));
                if let (Some(p0), Some(p1)) = (p0, p1) {
                    if let Some(list) = pieces.get_mut(segment.source) {
                        list.push([p0, p1]);
                    }
                }
            }
        }
        pieces
            .into_iter()
            .map(|list| {
                join_pieces(list, join)
                    .into_iter()
                    .map(|line| simplify(&line, chord))
                    .filter(|line| line.len() >= 2)
                    .collect()
            })
            .collect()
    }
}

/// Even-odd test of `p` against the closed `ring`.
fn inside_ring(ring: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut inside = false;
    let mut j = ring.len() - 1;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[j]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Model units one raster pixel spans at `p`.
fn model_per_pixel(projection: &EdgeProjection, p: DVec3) -> Option<f64> {
    let (at, _) = projection.raster_ndc(p)?;
    // Any direction across the view: of the two world axes, the one least
    // along it, made square to it.
    let view = projection.toward_eye;
    let across = if view.x.abs() < 0.9 {
        DVec3::X
    } else {
        DVec3::Y
    };
    let across = (across - view * across.dot(view)).normalize_or(DVec3::X);
    let probe = 1.0_f64.max(p.length() * 1e-9);
    let (moved, _) = projection.raster_ndc(p + across * probe)?;
    let px = (moved.x - at.x).hypot(moved.y - at.y);
    (px > 1e-12).then(|| probe / px)
}

/// Fill hidden gaps of one sample inside a visible run (a pixel of noise in
/// the depth), so a line does not break for it.
fn close_runs(visible: &mut [bool]) {
    for i in 1..visible.len().saturating_sub(1) {
        if !visible[i] && visible[i - 1] && visible[i + 1] {
            visible[i] = true;
        }
    }
}

/// Join two-point pieces whose ends meet within `tolerance` into polylines.
fn join_pieces(pieces: Vec<[[f64; 2]; 2]>, tolerance: f64) -> Vec<Vec<[f64; 2]>> {
    use std::collections::HashMap;
    let tolerance = tolerance.max(1e-12);
    let key = |p: [f64; 2]| {
        (
            (p[0] / tolerance).round() as i64,
            (p[1] / tolerance).round() as i64,
        )
    };
    let mut ends: HashMap<(i64, i64), Vec<(usize, usize)>> = HashMap::new();
    for (index, piece) in pieces.iter().enumerate() {
        for end in 0..2 {
            ends.entry(key(piece[end])).or_default().push((index, end));
        }
    }
    let mut used = vec![false; pieces.len()];
    let mut lines = Vec::new();
    // The free end of a piece at `point`, other than `index`.
    let next = |point: [f64; 2], used: &[bool]| -> Option<(usize, usize)> {
        ends.get(&key(point))?
            .iter()
            .copied()
            .find(|&(other, _)| !used[other])
    };
    for start in 0..pieces.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let mut line: std::collections::VecDeque<[f64; 2]> =
            pieces[start].iter().copied().collect();
        // Forward from the back, then backward from the front.
        while let Some((index, end)) = next(*line.back().unwrap(), &used) {
            used[index] = true;
            line.push_back(pieces[index][1 - end]);
        }
        while let Some((index, end)) = next(*line.front().unwrap(), &used) {
            used[index] = true;
            line.push_front(pieces[index][1 - end]);
        }
        lines.push(line.into_iter().collect());
    }
    lines
}

/// Douglas–Peucker: drop the points of `line` within `chord` of the chord
/// between the points kept around them.
fn simplify(line: &[[f64; 2]], chord: f64) -> Vec<[f64; 2]> {
    if line.len() <= 2 || !(chord > 0.0) {
        return line.to_vec();
    }
    let mut keep = vec![false; line.len()];
    keep[0] = true;
    keep[line.len() - 1] = true;
    let mut stack = vec![(0usize, line.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (pa, pb) = (line[a], line[b]);
        let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
        let length = dx.hypot(dy);
        let mut worst = (0.0, a);
        for (i, p) in line.iter().enumerate().take(b).skip(a + 1) {
            let distance = if length > 1e-15 {
                ((p[0] - pa[0]) * dy - (p[1] - pa[1]) * dx).abs() / length
            } else {
                (p[0] - pa[0]).hypot(p[1] - pa[1])
            };
            if distance > worst.0 {
                worst = (distance, i);
            }
        }
        if worst.0 > chord {
            keep[worst.1] = true;
            stack.push((a, worst.1));
            stack.push((worst.1, b));
        }
    }
    line.iter()
        .zip(keep)
        .filter_map(|(p, kept)| kept.then_some(*p))
        .collect()
}

#[cfg(test)]
#[path = "plot_edges_tests.rs"]
mod tests;
