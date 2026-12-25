//! VPAREAS: the part of the model that each layout viewport shows, outlined
//! in the Model tab with the layout's name and the viewport's scale.

use std::sync::Arc;

use document::types::Handle;
use document::EntityType;
use glam::DVec2;

use super::{Scene, WireModel};

/// The outline and label colour: a light blue that reads on dark and light
/// backgrounds and is not a colour of the drawing's own index.
const AREA_COLOR: [f32; 4] = [0.35, 0.65, 1.0, 1.0];

/// The areas, and their wires, under the (geometry, layout) epochs they
/// were built at.
pub(super) type AreasCache = ((u64, u64), Arc<Vec<ViewportArea>>);
pub(super) type AreaWiresCache = ((u64, u64), Arc<Vec<WireModel>>);

/// One layout viewport's area in model space.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewportArea {
    /// The layout the viewport is on.
    pub layout: String,
    pub viewport: Handle,
    /// A closed ring in model XY; the first point is not repeated.
    pub outline: Vec<DVec2>,
    /// The layout name and the scale, for example `A-101  1:50`.
    pub label: String,
    /// The top-left corner of the label, inside the top-left corner of the
    /// outline's bounding box.
    pub label_at: DVec2,
    /// The label's text height in model units.
    pub label_height: f64,
}

impl ViewportArea {
    /// The label's box: the corner from `label_at`, and a width estimated
    /// from the character count (the text is not laid out for a hit test).
    fn label_box(&self) -> (DVec2, DVec2) {
        let width = self.label.chars().count() as f64 * self.label_height * 0.75;
        (
            DVec2::new(self.label_at.x, self.label_at.y - self.label_height * 1.2),
            DVec2::new(self.label_at.x + width, self.label_at.y),
        )
    }

    /// The distance from `point` to the outline or into the label box.
    fn distance_to(&self, point: DVec2) -> f64 {
        let edges = self.outline.iter().zip(self.outline.iter().cycle().skip(1));
        let to_outline = edges
            .map(|(a, b)| distance_to_segment(point, *a, *b))
            .fold(f64::INFINITY, f64::min);
        let (lo, hi) = self.label_box();
        let to_label = (lo - point).max(point - hi).max(DVec2::ZERO).length();
        to_outline.min(to_label)
    }
}

fn distance_to_segment(point: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let t = if ab.length_squared() > 0.0 {
        ((point - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (a + ab * t - point).length()
}

/// `1:50` for a paper-to-model scale of 0.02, `2:1` for 2.
pub(super) fn scale_text(scale: f64) -> String {
    if scale >= 1.0 {
        format!("{}:1", significant(scale))
    } else {
        format!("1:{}", significant(1.0 / scale))
    }
}

/// `value` to 4 significant figures, with no trailing zeros.
fn significant(value: f64) -> String {
    let decimals = (3 - value.log10().floor() as i32).max(0) as usize;
    let text = format!("{value:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

impl Scene {
    /// The area of each viewport on each paper layout that shows a plan
    /// view, in layout tab order and then in the layout's draw order. A
    /// viewport that is off, a perspective or non-plan view, and the
    /// layout's sheet have none. Built again only when the drawing or the
    /// layouts change.
    pub fn viewport_areas(&self) -> Arc<Vec<ViewportArea>> {
        let key = (self.epochs.geometry_epoch, self.epochs.layout_epoch);
        if let Some((seen, areas)) = self.caches.viewport_areas_cache.borrow().as_ref() {
            if *seen == key {
                return Arc::clone(areas);
            }
        }
        let areas = Arc::new(self.build_viewport_areas());
        *self.caches.viewport_areas_cache.borrow_mut() = Some((key, Arc::clone(&areas)));
        areas
    }

    fn build_viewport_areas(&self) -> Vec<ViewportArea> {
        let document = &self.session.document;
        let names = self.cached_layout_names();
        // (layout name, layout block, sheet viewport) of each paper layout.
        let layouts: Vec<(&str, Handle, Handle)> = names
            .iter()
            .filter(|name| name.as_str() != "Model")
            .filter_map(|name| {
                let (_, layout) = self.session.find_layout(|n| n == name)?;
                let sheet = Self::layout_sheet_viewport_handle(document, layout);
                Some((name.as_str(), self.layout_block_handle(name), sheet))
            })
            .collect();
        let is_content = |vp: &document::entities::Viewport, block: Handle, sheet: Handle| {
            let handle = vp.common.handle;
            vp.common.owner_handle == block
                && if sheet.is_valid() {
                    handle != sheet
                } else {
                    !Self::is_sheet_viewport(document, vp)
                }
        };
        // Each layout block's own list is read, as `paper_viewport_handles`
        // does. Only a missing record or a list that names a lost entity
        // sends this to a scan of the drawing, one for all such layouts. An
        // empty list is an empty layout (one never opened has no sheet yet):
        // this runs after each edit, for the View menu too, so a scan for it
        // would read every entity of a large drawing each time.
        let mut content: Vec<Vec<Handle>> = Vec::with_capacity(layouts.len());
        let mut scan = false;
        for &(_, block, sheet) in &layouts {
            let list = document
                .block_records
                .iter()
                .find(|record| record.handle == block)
                .map(|record| record.entity_handles.as_slice());
            scan |= list.is_none_or(|list| list.iter().any(|h| document.get_entity(*h).is_none()));
            content.push(
                list.unwrap_or(&[])
                    .iter()
                    .copied()
                    .filter(|h| {
                        matches!(document.get_entity(*h),
                            Some(EntityType::Viewport(vp)) if is_content(vp, block, sheet))
                    })
                    .collect(),
            );
        }
        if scan {
            for entity in document.entities() {
                let EntityType::Viewport(vp) = entity else {
                    continue;
                };
                for (n, &(_, block, sheet)) in layouts.iter().enumerate() {
                    if is_content(vp, block, sheet) && !content[n].contains(&vp.common.handle) {
                        content[n].push(vp.common.handle);
                    }
                }
            }
        }
        layouts
            .iter()
            .zip(content)
            .flat_map(|(&(name, _, _), handles)| {
                handles
                    .into_iter()
                    .filter_map(move |h| self.viewport_area(name, h))
            })
            .collect()
    }

    fn viewport_area(&self, layout: &str, handle: Handle) -> Option<ViewportArea> {
        let Some(EntityType::Viewport(vp)) = self.session.document.get_entity(handle) else {
            return None;
        };
        if !vp.is_on() {
            return None;
        }
        let frame = self
            .viewport_frame(handle)
            .filter(|frame| frame.is_plan())?;
        let mut paper: Vec<DVec2> = if crate::entities::viewport::is_clipped(vp) {
            super::project::clip_boundary_polygon_for_document(
                &self.session.document,
                vp.clip_boundary_handle,
                0.0,
            )
            .into_iter()
            .map(|p| DVec2::new(f64::from(p[0]), f64::from(p[1])))
            .collect()
        } else {
            Vec::new()
        };
        if paper.len() > 1 && (paper[0] - paper[paper.len() - 1]).length() < 1e-9 {
            paper.pop();
        }
        if paper.len() < 3 {
            let (hw, hh) = (vp.width.abs() * 0.5, vp.height.abs() * 0.5);
            let c = DVec2::new(vp.center.x, vp.center.y);
            paper = vec![
                c + DVec2::new(-hw, -hh),
                c + DVec2::new(hw, -hh),
                c + DVec2::new(hw, hh),
                c + DVec2::new(-hw, hh),
            ];
        }
        let to_model = frame.paper_to_model_matrix();
        let outline: Vec<DVec2> = paper
            .iter()
            .map(|p| to_model.transform_point2(*p))
            .collect();
        if outline.iter().any(|p| !p.is_finite()) {
            return None;
        }
        let (lo, hi) = outline.iter().fold(
            (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
            |(lo, hi), p| (lo.min(*p), hi.max(*p)),
        );
        let size = hi - lo;
        let label_height = size.x.min(size.y) / 20.0;
        if label_height <= 0.0 {
            return None;
        }
        let scale = self
            .viewport_display_scale_name(handle)
            .unwrap_or_else(|| scale_text(frame.scale));
        Some(ViewportArea {
            layout: layout.to_string(),
            viewport: handle,
            outline,
            label: format!("{layout}  {scale}"),
            label_at: DVec2::new(lo.x + label_height * 0.5, hi.y - label_height * 0.5),
            label_height,
        })
    }

    /// The layout of the viewport area whose outline or label is nearest
    /// `model`, within `tolerance` model units.
    pub fn viewport_area_at(&self, model: DVec2, tolerance: f64) -> Option<String> {
        self.viewport_areas()
            .iter()
            .map(|area| (area.distance_to(model), area))
            .filter(|(distance, _)| *distance <= tolerance)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, area)| area.layout.clone())
    }

    /// The outlines and labels of [`Self::viewport_areas`] as overlay
    /// wires for the Model view: never plotted, snapped or selected. Empty
    /// when VPAREAS is off. Built again only with the areas.
    pub(crate) fn viewport_area_wires(&self) -> Arc<Vec<WireModel>> {
        if !self.display_settings.viewport_areas {
            return Arc::new(Vec::new());
        }
        let key = (self.epochs.geometry_epoch, self.epochs.layout_epoch);
        if let Some((seen, wires)) = self.caches.viewport_area_wires_cache.borrow().as_ref() {
            if *seen == key {
                return Arc::clone(wires);
            }
        }
        let style =
            crate::entities::text_support::resolve_text_style("Standard", &self.session.document);
        let wires: Vec<WireModel> = self
            .viewport_areas()
            .iter()
            .map(|area| {
                let mut points: Vec<[f32; 3]> = area
                    .outline
                    .iter()
                    .map(|p| [p.x as f32, p.y as f32, 0.0])
                    .collect();
                points.push(points[0]);
                let mut wire = WireModel::solid(
                    format!("VPAREAS_{}", area.viewport.value()),
                    points,
                    AREA_COLOR,
                    false,
                );
                wire.plot_visible = false;
                wire.text_verts = Self::overlay_text(
                    [(area.label.as_str(), [area.label_at.x, area.label_at.y, 0.0])],
                    area.label_height as f32,
                    0.0,
                    &style,
                    (0.0, crate::entities::text_support::MTextVAnchor::Top),
                    AREA_COLOR,
                );
                wire
            })
            .collect();
        let wires = Arc::new(wires);
        *self.caches.viewport_area_wires_cache.borrow_mut() = Some((key, Arc::clone(&wires)));
        wires
    }
}
