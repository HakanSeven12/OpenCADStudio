//! The points of a cloud in a plot that draws their view as lines. A cloud has no
//! lines: the GPU draws its points alone, on nothing, at the resolution the plot
//! asks for, and the picture takes its place among what the plot draws.

use crate::output::pdf_export::PlotContent;
use crate::scene::model::image_model::ImageModel;
use crate::scene::view::render::{PlottedView, ViewPart};
use crate::scene::{PlotImage, Scene};
use glam::DVec2;

/// The points lie under the drawing, as the ground it is made on.
const BENEATH: f32 = -1.0;

/// A view in the content of a plot.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(in crate::app) struct ViewInPlot {
    pub view: PlottedView,
    /// What all of the view takes, `[min_x, min_y, max_x, max_y]` in its own axes.
    pub full: [f64; 4],
    /// The part of it to plot.
    pub shown: [f64; 4],
    /// How far its axes are turned in the content, in radians.
    pub turn: f64,
}

/// What the GPU drew of a view: its pixels, from the top row down, and where
/// their upper left corner lies in the axes of the view.
struct Picture {
    size: [usize; 2],
    rgba: Vec<u8>,
    corner: DVec2,
    per_unit: f64,
}

/// Whether plots can have the points of clouds: only the GPU draws them.
pub(in crate::app) fn plots_points() -> bool {
    #[cfg(target_arch = "wasm32")]
    return false;
    #[cfg(not(target_arch = "wasm32"))]
    super::offscreen_gpu::gpu_available()
}

/// The viewports of the current sheet that a plot draws as lines, all but `skip`,
/// as far as they show in `window`.
pub(in crate::app) fn viewports_in_plot(
    scene: &Scene,
    mode: Option<document::entities::ViewportRenderMode>,
    skip: &[document::Handle],
    window: Option<[f64; 4]>,
) -> Vec<ViewInPlot> {
    let within = window.unwrap_or([f64::MIN, f64::MIN, f64::MAX, f64::MAX]);
    scene
        .viewports_plotted_as_lines(mode, skip)
        .into_iter()
        .map(|(view, full)| ViewInPlot {
            view,
            full,
            shown: common(full, within),
            turn: 0.0,
        })
        .collect()
}

/// Lays the points that `views` show in the content of a plot, `per_unit` pixels a
/// unit. They come over the pictures and the 3D faces of their view, which hide
/// those behind them on their own, and under all the rest: no line, text or fill
/// of the drawing is lost under a cloud. `first` tells which group of the content
/// holds the model.
pub(in crate::app) fn lay_points(
    scene: &Scene,
    content: &mut PlotContent,
    views: &[ViewInPlot],
    per_unit: f64,
    first: bool,
) {
    let split = content.group_splits.images.min(content.images.len());
    let wires = content.group_splits.wires.min(content.wires.len());
    let (images, wires) = match first {
        true => (&content.images[..split], &content.wires[..wires]),
        false => (&content.images[split..], &content.wires[wires..]),
    };
    let faces = wires
        .iter()
        .filter(|wire| wire.fill_is_3d && !wire.fill_tris.is_empty());
    let faces = faces.map(|wire| wire.draw_depth).reduce(f32::max);
    let mut laid = Vec::new();
    for view in views {
        let Some(mut points) = view.drawn(scene, ViewPart::Points, per_unit) else {
            continue;
        };
        laid.extend(points.laid(view.turn, BENEATH, None));
        laid.extend(
            images
                .iter()
                .filter_map(|photo| points.laid(view.turn, photo.image.draw_depth, Some(photo))),
        );
        // A solid plots its faces in the shaded styles alone.
        let solids = view.view.mode != document::entities::ViewportRenderMode::HiddenLine;
        let over = faces.and_then(|order| {
            Some((
                order,
                view.drawn(scene, ViewPart::Faces { solids }, per_unit)?,
            ))
        });
        if let Some((order, faces)) = over {
            for (point, face) in points
                .rgba
                .as_chunks_mut::<4>().0.iter_mut()
                .zip(faces.rgba.as_chunks::<4>().0)
            {
                if face[3] < 255 {
                    point[3] = 0;
                }
            }
            laid.extend(points.laid(view.turn, order, None));
        }
    }
    if first {
        content.group_splits.images = split + laid.len();
        content.images.splice(split..split, laid);
    } else {
        content.images.extend(laid);
    }
}

fn common(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ]
}

impl ViewInPlot {
    /// `part` of the view. `None` where it has none of it, and when the GPU fails.
    fn drawn(&self, scene: &Scene, part: ViewPart, per_unit: f64) -> Option<Picture> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (scene, part, per_unit);
            None
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            use super::offscreen_capture::{SHADED_PLOT_MAX_SIDE, SHADED_PLOT_TILE};
            use crate::par::prelude::*;
            let [x0, y0, x1, y1] = self.shown;
            let (width, height) = (x1 - x0, y1 - y0);
            if !(width > 0.0 && height > 0.0) || !super::offscreen_gpu::gpu_available() {
                return None;
            }
            let per_unit = per_unit.min(SHADED_PLOT_MAX_SIDE / width.max(height));
            let size = [width, height].map(|side| (side * per_unit).ceil().max(1.0) as u32);
            let corner = DVec2::new(x0, y0 + f64::from(size[1]) / per_unit);
            // The whole view from the corner of the picture, in pixels.
            let full = [
                (self.full[0] - corner.x) * per_unit,
                (corner.y - self.full[3]) * per_unit,
                (self.full[2] - self.full[0]) * per_unit,
                (self.full[3] - self.full[1]) * per_unit,
            ];
            let mut rgba = Vec::new();
            let row_bytes = size[0] as usize * 4;
            for row in (0..size[1]).step_by(SHADED_PLOT_TILE as usize) {
                for col in (0..size[0]).step_by(SHADED_PLOT_TILE as usize) {
                    let tile = [
                        SHADED_PLOT_TILE.min(size[0] - col),
                        SHADED_PLOT_TILE.min(size[1] - row),
                    ];
                    let whole = iced::Rectangle {
                        x: (full[0] - f64::from(col)) as f32,
                        y: (full[1] - f64::from(row)) as f32,
                        width: full[2] as f32,
                        height: full[3] as f32,
                    };
                    let Some(primitive) = scene.plotted_view_part(&self.view, part, whole, tile)
                    else {
                        continue;
                    };
                    let drawn = super::offscreen_gpu::render_primitive_rgba(
                        primitive, tile[0], tile[1], [0.0; 4],
                    );
                    let drawn = match drawn {
                        Ok(drawn) => drawn.image.into_raw(),
                        Err(error) => {
                            log::warn!("the points of a plotted view failed: {error}");
                            return None;
                        }
                    };
                    rgba.resize(row_bytes * size[1] as usize, 0u8);
                    for (y, line) in drawn.chunks_exact(tile[0] as usize * 4).enumerate() {
                        let at = (row as usize + y) * row_bytes + col as usize * 4;
                        rgba[at..at + line.len()].copy_from_slice(line);
                    }
                }
            }
            // The colours come mixed with the nothing around them.
            rgba.par_chunks_mut(row_bytes).for_each(|row| {
                for pixel in row
                    .as_chunks_mut::<4>().0.iter_mut()
                    .filter(|pixel| (1..255).contains(&pixel[3]))
                {
                    let cover = u32::from(pixel[3]);
                    for channel in &mut pixel[..3] {
                        *channel = (u32::from(*channel) * 255 / cover).min(255) as u8;
                    }
                }
            });
            let size = size.map(|side| side as usize);
            (!rgba.is_empty()).then_some(Picture {
                size,
                rgba,
                corner,
                per_unit,
            })
        }
    }
}

impl Picture {
    /// The picture as far as it shows something, in the order of a plot; `on` a
    /// photo, only where that lies. `turn` is that of its axes in the content.
    fn laid(&self, turn: f64, order: f32, on: Option<&PlotImage>) -> Option<PlotImage> {
        let (across, up) = (DVec2::from_angle(turn), DVec2::from_angle(turn).perp());
        let mut clips = Vec::new();
        let [mut left, mut top, mut right, mut bottom] = [0, 0, self.size[0], self.size[1]];
        if let Some(photo) = on {
            let ring: Vec<[f64; 2]> = (0..4)
                .map(|k| {
                    let (high, low) = (photo.image.corners[k], photo.image.corners_low[k]);
                    [0, 1].map(|axis| f64::from(high[axis]) + f64::from(low[axis]))
                })
                .collect();
            let pixels = ring.iter().map(|corner| {
                let corner = DVec2::from(*corner);
                let along = DVec2::new(corner.dot(across), corner.dot(up));
                DVec2::new(along.x - self.corner.x, self.corner.y - along.y) * self.per_unit
            });
            let (from, to) = pixels.fold((DVec2::MAX, DVec2::MIN), |(from, to), at| {
                (from.min(at), to.max(at))
            });
            let within = |at: f64, side: usize| at.clamp(0.0, side as f64) as usize;
            (left, top) = (
                within(from.x.floor(), right),
                within(from.y.floor(), bottom),
            );
            (right, bottom) = (within(to.x.ceil(), right), within(to.y.ceil(), bottom));
            clips.extend(photo.clips.iter().cloned());
            clips.push(ring);
        }
        // What is left without the clear pixels around it.
        let row = |y: usize| {
            let start = (y * self.size[0] + left) * 4;
            &self.rgba[start..start + (right.max(left) - left) * 4]
        };
        let (mut span, mut lines) = ((usize::MAX, 0), (usize::MAX, 0));
        for y in top..bottom {
            let covered = |pixel: &[u8; 4]| pixel[3] > 0;
            let line = row(y);
            if let Some(start) = line.as_chunks::<4>().0.iter().position(covered) {
                let end = line.as_chunks::<4>().0.iter().rposition(covered).unwrap_or(start);
                span = (span.0.min(start), span.1.max(end + 1));
                lines = (lines.0.min(y), y + 1);
            }
        }
        if lines.0 >= lines.1 {
            return None;
        }
        let mut pixels = Vec::with_capacity((span.1 - span.0) * (lines.1 - lines.0) * 4);
        for y in lines.0..lines.1 {
            pixels.extend_from_slice(&row(y)[span.0 * 4..span.1 * 4]);
        }
        fill_clear_pixels(&mut pixels);
        let (width, height) = ((span.1 - span.0) as f64, (lines.1 - lines.0) as f64);
        let start = DVec2::new((left + span.0) as f64, -(lines.1 as f64));
        let corner = |x: f64, y: f64| {
            let along = self.corner + (start + DVec2::new(x, y)) / self.per_unit;
            (across * along.x + up * along.y).to_array()
        };
        let corners = [(0.0, 0.0), (width, 0.0), (width, height), (0.0, height)];
        let mut image = ImageModel::from_rgba_quad(
            pixels,
            width as u32,
            height as u32,
            corners.map(|(x, y)| corner(x, y)),
        )?;
        image.use_alpha = true;
        image.draw_depth = order;
        Some(PlotImage {
            image,
            clips,
            raster_fade: 0,
            region_adjustments: None,
            underlay_page: None,
        })
    }
}

/// Gives every clear pixel the colour of the one before it. They do not show, but
/// a picture that is reduced or compressed mixes them with their neighbours.
fn fill_clear_pixels(rgba: &mut [u8]) {
    let first = rgba.as_chunks::<4>().0.iter().find(|pixel| pixel[3] > 0);
    let mut last = first.map_or([0; 3], |pixel| [pixel[0], pixel[1], pixel[2]]);
    for pixel in rgba.as_chunks_mut::<4>().0 {
        match pixel[3] {
            0 => pixel[..3].copy_from_slice(&last),
            _ => last = [pixel[0], pixel[1], pixel[2]],
        }
    }
}
