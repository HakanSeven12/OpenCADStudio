//! What PLANSHEETS does to a layout: the page of a sheet, and the viewport
//! that shows its part of the plan. Paper distances are millimetres; a
//! layout's own unit (inches, or a page setup the user changed) is applied
//! here.

use document::entities::{AttachmentPoint, Line, MText, ViewportStatusFlags};
use document::objects::{Layout, ObjectType, PlotPaperUnits, PlotRotation, ScaledType};
use document::tables::Layer;
use document::types::{LineWeight, Vector3};
use document::{EntityType, Handle};
use glam::{DVec2, Vec2Swizzles};

use super::Scene;
use crate::catalog::paper_catalog::{self, PaperSize, PaperUnits};

mod key_plan;
pub use key_plan::KeyPlan;

/// The layers of the match lines and of their labels: turned off, they hide.
const LAYER_LINES: &str = "PLAN-SHEET-LINES";
const LAYER_TEXT: &str = "PLAN-SHEET-TEXT";
/// The linetype of the match lines, and the length on the paper of one repeat.
const MATCH_LINETYPE: &str = "PHANTOM2";
const MATCH_REPEAT: f64 = 32.0;

/// A match line of a sheet with its label, in millimetres from the lower left
/// corner of the paper.
#[derive(Clone, Copy, Debug)]
pub struct SheetMatchLine {
    pub ends: [DVec2; 2],
    /// The middle of the label.
    pub label: DVec2,
    pub label_height: f64,
    /// The label runs up the sheet.
    pub upright: bool,
}

/// The part of a plan one sheet shows.
#[derive(Clone, Copy, Debug)]
pub struct SheetView<'a> {
    /// The middle of the viewport, from the lower left corner of the paper.
    pub centre: DVec2,
    /// The viewport's size on the paper.
    pub size: DVec2,
    /// The middle of what it shows, in the world.
    pub target: DVec2,
    pub twist: f64,
    /// Millimetres of paper for one drawing unit.
    pub factor: f64,
    /// The scale as it was typed or listed.
    pub scale: &'a str,
}

/// The page of `layout` as it is seen, in millimetres.
pub(super) fn page(layout: &Layout) -> DVec2 {
    let page = DVec2::new(layout.paper_width, layout.paper_height);
    // 1 and 3 are a quarter turn.
    if layout.plot_rotation % 2 == 1 {
        page.yx()
    } else {
        page
    }
}

impl Scene {
    pub(super) fn paper_layout(&self, name: &str) -> Option<&Layout> {
        self.session
            .document
            .objects
            .values()
            .find_map(|object| match object {
                ObjectType::Layout(layout) if layout.name == name => Some(&**layout),
                _ => None,
            })
    }

    /// The units of `layout` in a millimetre of paper, and the lower left
    /// corner of its paper.
    pub(super) fn paper_frame(layout: &Layout) -> (f64, DVec2) {
        let (x0, y0) = Self::layout_sheet(layout).map_or((0.0, 0.0), |(min, _)| min);
        (Self::layout_unit_factor(layout), DVec2::new(x0, y0))
    }

    /// The page of layout `name` as it is seen, in millimetres; none when it
    /// was never set up.
    pub fn layout_page_mm(&self, name: &str) -> Option<DVec2> {
        let page = page(self.paper_layout(name)?);
        (page.min_element() > 1.0).then_some(page)
    }

    /// Gives layout `name` a page of `paper` millimetres, plotted 1:1. A page
    /// that has that size already is left as it is, with the printer and the
    /// margins the user chose.
    pub fn set_sheet_page(&mut self, name: &str, paper: DVec2, new: bool) {
        self.write_sheet_page(name, paper, new, false);
    }

    /// Gives layout `name`, which is in use, a page of `paper` millimetres.
    /// Its units and its plot scale stay, so what is on it keeps its size.
    pub fn resize_sheet_page(&mut self, name: &str, paper: DVec2) {
        self.write_sheet_page(name, paper, false, true);
    }

    fn write_sheet_page(&mut self, name: &str, paper: DVec2, new: bool, keep: bool) {
        let inches = self.session.prefers_imperial_scales() == Some(true);
        let plot_style = self.layout_setup.new_layout_plot_style.clone();
        let Some(layout) =
            self.session
                .document
                .objects
                .values_mut()
                .find_map(|object| match object {
                    ObjectType::Layout(layout) if layout.name == name => Some(layout),
                    _ => None,
                })
        else {
            return;
        };
        if new {
            super::apply_default_page_setup(layout, &plot_style);
        } else if page(layout).abs_diff_eq(paper, 0.01) {
            return;
        }
        let inches = if keep {
            layout.plot_paper_units == PlotPaperUnits::Inches.to_code()
        } else {
            inches
        };
        let units = if inches {
            PaperUnits::Inches
        } else {
            PaperUnits::Millimeters
        };
        // The medium is stored upright, turned a quarter for a wide page.
        let upright = DVec2::new(paper.min_element(), paper.max_element());
        (layout.paper_width, layout.paper_height) = (upright.x, upright.y);
        layout.plot_rotation = if paper.x > paper.y {
            PlotRotation::Degrees90.to_code()
        } else {
            PlotRotation::None.to_code()
        };
        layout.paper_size = paper_catalog::match_dimensions_mm(upright.x, upright.y)
            .filter(|known| {
                let (w, h) = known.portrait_mm();
                DVec2::new(w, h).abs_diff_eq(upright, 0.01)
            })
            .cloned()
            .unwrap_or_else(|| {
                PaperSize::custom(units.from_mm(upright.x), units.from_mm(upright.y), units)
            })
            .canonical
            .into_owned();
        if !keep {
            layout.plot_paper_units = if inches {
                PlotPaperUnits::Inches.to_code()
            } else {
                PlotPaperUnits::Millimeters.to_code()
            };
            layout.plot_scale_type = ScaledType::OneToOne.to_code();
            layout.plot_flags.use_standard_scale = true;
            (layout.plot_scale_numerator, layout.plot_scale_denominator) = (1.0, 1.0);
            layout.plot_scale_factor = 1.0;
        }
        let (w, h) = (paper * Self::layout_unit_factor(layout)).into();
        layout.min_limits = (0.0, 0.0);
        layout.max_limits = (w, h);
        layout.min_extents = (0.0, 0.0, 0.0);
        layout.max_extents = (w, h, 0.0);
        layout.raw_plot_settings_codes = None;
        self.ensure_sheet_viewport(name);
        self.fit_layout_sheet(name);
        // Its first opening has nothing left to set up.
        self.layout_setup.unopened_layouts.remove(name);
        self.caches.paper_viewport_cache.borrow_mut().remove(name);
        self.caches
            .paper_sheet_render_cache
            .borrow_mut()
            .remove(name);
        self.invalidate_display_plot_style();
        self.bump_layout_epoch();
    }

    /// Makes `viewport` on layout `name`, or a new one when there is none,
    /// show `view` at its exact scale, and locks it. A viewport made again
    /// keeps its handle, so its frozen layers and overrides stay.
    pub fn place_sheet_viewport(
        &mut self,
        name: &str,
        viewport: Option<Handle>,
        view: &SheetView,
    ) -> Option<Handle> {
        let layout = self.paper_layout(name)?;
        let (unit, origin) = Self::paper_frame(layout);
        let size = view.size * unit;
        let centre = origin + view.centre * unit;
        let handle = match viewport {
            Some(handle) => handle,
            None => {
                let mut vp = document::entities::Viewport::new();
                // The layout is new: 1 is its own sheet viewport.
                vp.id = 2;
                vp.status = ViewportStatusFlags::default_on();
                crate::entities::layout_sheet::show_ucs_icon_at_origin(&mut vp);
                self.session
                    .document
                    .add_entity_to_layout(EntityType::Viewport(Box::new(vp)), name)
                    .ok()?
            }
        };
        let EntityType::Viewport(vp) = self.session.document.get_entity_mut(handle)? else {
            return None;
        };
        vp.center = Vector3::new(centre.x, centre.y, 0.0);
        (vp.width, vp.height) = (size.x, size.y);
        vp.view_target = Vector3::new(view.target.x, view.target.y, 0.0);
        vp.view_center = Vector3::ZERO;
        vp.view_direction = Vector3::new(0.0, 0.0, 1.0);
        vp.twist_angle = view.twist;
        vp.status.perspective = false;
        // A locked viewport takes no scale.
        vp.status.locked = false;
        let factor = view.factor * unit;
        // A listed scale brings its annotation scale along, also in a drawing
        // that has no scale list of its own yet.
        let listed = self
            .mview_scales()
            .into_iter()
            .any(|(name, listed)| name == view.scale && (listed - factor).abs() <= 1e-9 * factor);
        if !(listed
            && self
                .set_viewport_scale_named_for(handle, view.scale)
                .is_some())
        {
            self.set_viewport_scale_factor_for(handle, factor);
            self.link_nearest_annotation_scale(handle);
        }
        if let Some(EntityType::Viewport(vp)) = self.session.document.get_entity_mut(handle) {
            vp.status.locked = true;
        }
        Some(handle)
    }

    /// The two layers of the match lines. One that is in the drawing stays as
    /// the user set it.
    pub fn ensure_match_line_layers(&mut self) {
        crate::catalog::linetypes::ensure_catalog_linetype(
            &mut self.session.document,
            MATCH_LINETYPE,
        );
        if self.ensure_sheet_layer(LAYER_LINES) {
            if let Some(layer) = self.session.document.layers.get_mut(LAYER_LINES) {
                layer.line_type = MATCH_LINETYPE.to_string();
                layer.line_weight = LineWeight::Value(50);
            }
        }
        self.ensure_sheet_layer(LAYER_TEXT);
    }

    /// Whether layer `name` is new.
    pub(super) fn ensure_sheet_layer(&mut self, name: &str) -> bool {
        if self.session.document.layers.contains(name) {
            return false;
        }
        let mut layer = Layer::new(name);
        layer.handle = self.session.document.allocate_handle();
        let _ = self.session.document.layers.add(layer);
        self.session.layer_table_dirty = true;
        true
    }

    /// Makes `template` the text of `host`, with the name of `layout` as a
    /// field at `%<\_FldIdx 0>%`.
    fn set_layout_name_field(&mut self, host: Handle, template: &str, layout: &str) {
        let Some(handle) = self.paper_layout(layout).map(|layout| layout.handle) else {
            return;
        };
        let mut field =
            document::fields::NewField::new(r"\AcObjProp Object(%<\_ObjIdx 0>%).Name", layout);
        field.objects = vec![handle];
        self.session
            .document
            .set_text_field(host, template, vec![field]);
    }

    /// Draws `line` on layout `name`. `label` is its text, with
    /// `%<\_FldIdx 0>%` where the name of layout `other` goes: a field, so a
    /// new name of that layout shows there too.
    pub fn draw_match_line(
        &mut self,
        name: &str,
        line: &SheetMatchLine,
        label: &str,
        other: &str,
    ) -> Vec<Handle> {
        let Some(layout) = self.paper_layout(name) else {
            return Vec::new();
        };
        let block = layout.block_record;
        let (unit, origin) = Self::paper_frame(layout);
        let place = |p: DVec2| {
            let p = origin + p * unit;
            Vector3::new(p.x, p.y, 0.0)
        };

        let mut drawn = Line::from_points(place(line.ends[0]), place(line.ends[1]));
        drawn.common.layer = LAYER_LINES.to_string();
        drawn.common.owner_handle = block;
        // The dashes have their length on the paper at any LTSCALE.
        let document = &self.session.document;
        let repeat = document
            .line_types
            .get(MATCH_LINETYPE)
            .map_or(0.0, |linetype| linetype.pattern_length)
            * document.header.linetype_scale;
        if repeat > 0.0 {
            drawn.common.linetype_scale = MATCH_REPEAT * unit / repeat;
        }

        let mut text = MText::with_value(String::new(), place(line.label))
            .with_height(line.label_height * unit)
            .with_width(0.0);
        text.common.layer = LAYER_TEXT.to_string();
        text.common.owner_handle = block;
        text.attachment_point = AttachmentPoint::MiddleCenter;
        if line.upright {
            text.rotation = std::f64::consts::FRAC_PI_2;
        }
        // A mask in the colour of the paper: the plan is under the label.
        text.background_fill_flags = 3;
        text.background_scale = 1.25;

        let handles = self.add_entities(vec![
            EntityType::Line(drawn),
            EntityType::MText(Box::new(text)),
        ]);
        self.set_layout_name_field(handles[1], label, other);
        handles
    }

    /// A scale that is not listed has no annotation scale of its own: a link
    /// the viewport kept from the scale before goes to the nearest one, which
    /// is what a viewport without a link shows.
    fn link_nearest_annotation_scale(&mut self, viewport: Handle) {
        if self
            .session
            .document
            .viewport_annotation_scale(viewport)
            .is_none()
        {
            return;
        }
        let Some(factor) = self.viewport_effective_scale(viewport) else {
            return;
        };
        let nearest = self
            .scale_objects()
            .filter(|(_, scale)| !scale.is_temporary)
            .map(|(handle, scale)| (handle, (self.effective_scale_factor(scale) - factor).abs()))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((scale, _)) = nearest {
            self.session
                .document
                .set_viewport_annotation_scale(viewport, scale);
        }
    }
}
