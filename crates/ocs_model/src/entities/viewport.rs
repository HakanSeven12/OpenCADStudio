use document::entities::{Viewport, ViewportRenderMode};

use crate::entities::common::{
    center_grip, edit_factor_prop as edit_factor, edit_prop as edit, parse_prop, ro_prop as ro,
    square_grip, PropKind,
};
use crate::entities::transform::EntityTransform;

use crate::entities::object::{GripApply, GripDef, PropSection, PropValue, Property};

// ── Standard scale options ────────────────────────────────────────────────

const STANDARD_SCALES: &[(&str, f64)] = &[
    ("1:500", 0.002),
    ("1:200", 0.005),
    ("1:100", 0.01),
    ("1:50", 0.02),
    ("1:20", 0.05),
    ("1:10", 0.1),
    ("1:5", 0.2),
    ("1:2", 0.5),
    ("1:1", 1.0),
    ("2:1", 2.0),
    ("5:1", 5.0),
    ("10:1", 10.0),
];

fn scale_label(scale: f64) -> String {
    for (label, val) in STANDARD_SCALES {
        if (scale - val).abs() < val * 0.01 {
            return label.to_string();
        }
    }
    format!("{:.6}", scale)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

// ── Render mode options ───────────────────────────────────────────────────

const RENDER_MODES: &[(&str, ViewportRenderMode)] = &[
    ("2D Wireframe", ViewportRenderMode::Wireframe2D),
    ("3D Wireframe", ViewportRenderMode::Wireframe3D),
    ("Hidden Line", ViewportRenderMode::HiddenLine),
    ("Flat Shaded", ViewportRenderMode::FlatShaded),
    ("Gouraud Shaded", ViewportRenderMode::GouraudShaded),
    (
        "Flat Shaded + Edges",
        ViewportRenderMode::FlatShadedWithEdges,
    ),
    (
        "Gouraud Shaded + Edges",
        ViewportRenderMode::GouraudShadedWithEdges,
    ),
];

// ── Shade plot mode labels ────────────────────────────────────────────────

const SHADE_PLOT_LABELS: &[&str] = &["As Displayed", "Wireframe", "Hidden", "Rendered"];

fn shade_plot_label(mode: i16) -> &'static str {
    SHADE_PLOT_LABELS
        .get(mode as usize)
        .copied()
        .unwrap_or("As Displayed")
}

fn grips(vp: &Viewport) -> Vec<GripDef> {
    let (cx, cy, cz) = (vp.center.x, vp.center.y, vp.center.z);
    let hw = vp.width / 2.0;
    let hh = vp.height / 2.0;
    vec![
        center_grip(0, glam::DVec3::new(cx, cy, cz)),
        square_grip(1, glam::DVec3::new(cx + hw, cy + hh, cz)),
        square_grip(2, glam::DVec3::new(cx - hw, cy + hh, cz)),
        square_grip(3, glam::DVec3::new(cx - hw, cy - hh, cz)),
        square_grip(4, glam::DVec3::new(cx + hw, cy - hh, cz)),
    ]
}

fn properties(vp: &Viewport) -> Vec<PropSection> {
    let scale_opts: Vec<String> = STANDARD_SCALES.iter().map(|(s, _)| s.to_string()).collect();
    let effective_scale =
        vp_effective_scale(vp.custom_scale, vp.view_height, vp.height);
    let current_scale_label = scale_label(effective_scale);

    let shade_opts: Vec<String> = SHADE_PLOT_LABELS.iter().map(|s| s.to_string()).collect();
    let current_shade = shade_plot_label(vp.shade_plot_mode).to_string();

    // A standard label is already a ratio ("10:1", "1:100"); a bare factor
    // is paper units per drawing unit.
    let annotation_scale = if effective_scale.abs() > 1e-9 {
        let label = scale_label(effective_scale);
        if label.contains(':') {
            label
        } else {
            format!("{label}:1")
        }
    } else {
        String::new()
    };

    vec![
        PropSection {
            title: "Geometry".into(),
            props: vec![
                edit("Center X", "center_x", vp.center.x),
                edit("Center Y", "center_y", vp.center.y),
                edit("Center Z", "center_z", vp.center.z),
                edit("Height", "vp_h", vp.height),
                edit("Width", "vp_w", vp.width),
            ],
        },
        PropSection {
            title: "Misc".into(),
            props: vec![
                Property {
                    label: "On".into(),
                    field: "vp_on",
                    value: PropValue::BoolToggle {
                        field: "vp_on",
                        value: vp.is_on(),
                    },
                },
                ro(
                    "Clipped",
                    "vp_clipped",
                    if is_clipped(vp) { "Yes" } else { "No" },
                ),
                Property {
                    label: "Display locked".into(),
                    field: "vp_locked",
                    value: PropValue::BoolToggle {
                        field: "vp_locked",
                        value: vp.status.locked,
                    },
                },
                ro("Annotation scale", "vp_anno_scale", annotation_scale),
                Property {
                    label: "Standard scale".into(),
                    field: "vscale_std",
                    value: PropValue::Choice {
                        selected: current_scale_label,
                        options: scale_opts,
                    },
                },
                edit_factor("Custom scale", "vscale", effective_scale),
                Property {
                    label: "UCS per viewport".into(),
                    field: "vp_ucs_per_vp",
                    value: PropValue::BoolToggle {
                        field: "vp_ucs_per_vp",
                        value: vp.ucs_per_viewport,
                    },
                },
                ro(
                    "Layer property overrides",
                    "vp_layer_overrides",
                    if vp.frozen_layers.is_empty() {
                        "No".to_string()
                    } else {
                        format!("Yes ({})", vp.frozen_layers.len())
                    },
                ),
                ro(
                    "Visual style",
                    "vp_visual_style_handle",
                    if vp.visual_style_handle.is_null() {
                        "(none)".to_string()
                    } else {
                        format!("{:X}", vp.visual_style_handle.value())
                    },
                ),
                Property {
                    label: "Shade plot".into(),
                    field: "vp_shade_plot",
                    value: PropValue::Choice {
                        selected: current_shade,
                        options: shade_opts,
                    },
                },
                ro("Linked to Sheet View", "vp_sheet_view", String::new()),
            ],
        },
        PropSection {
            title: "Clipping".into(),
            props: vec![
                Property {
                    label: "Front clip".into(),
                    field: "vp_front_clipping",
                    value: PropValue::BoolToggle {
                        field: "vp_front_clipping",
                        value: vp.status.front_clipping,
                    },
                },
                edit("Front clip offset", "vp_front_clip", vp.front_clip_z),
                Property {
                    label: "Back clip".into(),
                    field: "vp_back_clipping",
                    value: PropValue::BoolToggle {
                        field: "vp_back_clipping",
                        value: vp.status.back_clipping,
                    },
                },
                edit("Back clip offset", "vp_back_clip", vp.back_clip_z),
            ],
        },
    ]
}

fn apply_geom_prop(vp: &mut Viewport, field: &str, value: &str) {
    use document::types::Vector3;

    // Boolean / toggle fields handled first (value = "toggle" or "true"/"false").
    if apply_toggle(vp, field, value) {
        return;
    }

    // Render mode picker.
    if field == "vp_render" {
        if let Some(&(_, mode)) = RENDER_MODES.iter().find(|(label, _)| *label == value) {
            vp.render_mode = mode;
        }
        return;
    }

    // Shade plot mode picker.
    if field == "vp_shade_plot" {
        if let Some(idx) = SHADE_PLOT_LABELS.iter().position(|&s| s == value) {
            vp.shade_plot_mode = idx as i16;
        }
        return;
    }

    // Standard view direction picker.
    if field == "vp_view" {
        let dir: Option<(f64, f64, f64)> = match value {
            "Top" => Some((0.0, 0.0, 1.0)),
            "Bottom" => Some((0.0, 0.0, -1.0)),
            "Front" => Some((0.0, -1.0, 0.0)),
            "Back" => Some((0.0, 1.0, 0.0)),
            "Left" => Some((-1.0, 0.0, 0.0)),
            "Right" => Some((1.0, 0.0, 0.0)),
            "SW Isometric" => Some((-1.0, -1.0, 1.0)),
            "SE Isometric" => Some((1.0, -1.0, 1.0)),
            "NE Isometric" => Some((1.0, 1.0, 1.0)),
            "NW Isometric" => Some((-1.0, 1.0, 1.0)),
            _ => None,
        };
        if let Some((dx, dy, dz)) = dir {
            let len = (dx * dx + dy * dy + dz * dz).sqrt();
            vp.view_direction = Vector3::new(dx / len, dy / len, dz / len);
        }
        return;
    }

    // Numeric fields.
    // A lens length is in millimetres of a camera, not drawing units; a UCS
    // axis has no unit.
    let kind = match field {
        "vscale" | "vp_lens" => PropKind::Factor,
        "vp_ucs_xx" | "vp_ucs_xy" | "vp_ucs_xz" | "vp_ucs_yx" | "vp_ucs_yy" | "vp_ucs_yz" => {
            PropKind::Factor
        }
        "vp_snap_ang" | "vp_twist" => PropKind::Angle,
        _ => PropKind::Length,
    };
    let Some(v) = parse_prop(value, kind) else {
        return;
    };
    match field {
        "center_x" => vp.center.x = v,
        "center_y" => vp.center.y = v,
        "center_z" => vp.center.z = v,
        "vp_w" if v > 0.0 => vp.width = v,
        "vp_h" if v > 0.0 => {
            // A taller window shows more of the drawing, at the same scale.
            if vp.height > 1e-9 {
                vp.view_height *= v / vp.height;
            }
            vp.height = v;
        }
        "vscale" if v > 0.0 => {
            vp.custom_scale = v;
            vp.view_height = vp.height / v;
        }
        "vtgt_x" => vp.view_target.x = v,
        "vtgt_z" => vp.view_target.z = v,
        "vp_lens" if v > 0.0 => vp.lens_length = v,
        "vp_ucs_ox" => vp.ucs_origin.x = v,
        "vp_ucs_oy" => vp.ucs_origin.y = v,
        "vp_ucs_oz" => vp.ucs_origin.z = v,
        "vp_ucs_xx" => vp.ucs_x_axis.x = v,
        "vp_ucs_xy" => vp.ucs_x_axis.y = v,
        "vp_ucs_xz" => vp.ucs_x_axis.z = v,
        "vp_ucs_yx" => vp.ucs_y_axis.x = v,
        "vp_ucs_yy" => vp.ucs_y_axis.y = v,
        "vp_ucs_yz" => vp.ucs_y_axis.z = v,
        "vp_snap_bx" => vp.snap_base.x = v,
        "vp_snap_by" => vp.snap_base.y = v,
        "vp_snap_sx" if v >= 0.0 => vp.snap_spacing.x = v,
        "vp_snap_sy" if v >= 0.0 => vp.snap_spacing.y = v,
        "vp_snap_ang" => vp.snap_angle = v.to_radians(),
        "vp_twist" => vp.twist_angle = v.to_radians(),
        "vp_front_clip" => vp.front_clip_z = v,
        "vp_back_clip" => vp.back_clip_z = v,
        "vp_circle_sides" if v >= 0.0 && v <= i16::MAX as f64 => {
            vp.circle_sides = v as i16;
        }
        _ => {}
    }
}

/// The yes / no settings, `value` being the new state or "toggle": `false` when
/// `field` is none of them.
fn apply_toggle(vp: &mut Viewport, field: &str, value: &str) -> bool {
    match field {
        "vp_locked" => {
            vp.status.locked = if value == "toggle" {
                !vp.status.locked
            } else {
                value == "true"
            };
        }
        "vp_on" => {
            // turn_on/turn_off keep the explicit-off bit in step, so a
            // viewport the file marked off can be turned back on.
            let on = if value == "toggle" {
                !vp.is_on()
            } else {
                value == "true"
            };
            if on {
                vp.turn_on();
            } else {
                vp.turn_off();
            }
        }
        "vp_perspective" => {
            vp.status.perspective = if value == "toggle" {
                !vp.status.perspective
            } else {
                value == "true"
            };
        }
        "vp_hide_plot" => {
            vp.status.hide_plot = if value == "toggle" {
                !vp.status.hide_plot
            } else {
                value == "true"
            };
        }
        "vp_ucs_icon" => {
            vp.ucs_icon_visible = if value == "toggle" {
                !vp.ucs_icon_visible
            } else {
                value == "true"
            };
        }
        "vp_front_clipping" => {
            vp.status.front_clipping = if value == "toggle" {
                !vp.status.front_clipping
            } else {
                value == "true"
            };
            // The offset typed here places the plane; "at eye" ignores it.
            vp.status.front_clip_not_at_eye |= vp.status.front_clipping;
        }
        "vp_back_clipping" => {
            vp.status.back_clipping = if value == "toggle" {
                !vp.status.back_clipping
            } else {
                value == "true"
            };
        }
        "vp_ucs_per_vp" => {
            vp.ucs_per_viewport = if value == "toggle" {
                !vp.ucs_per_viewport
            } else {
                value == "true"
            };
        }
        _ => return false,
    }
    true
}

fn apply_grip(vp: &mut Viewport, grip_id: usize, apply: GripApply) {
    match (grip_id, apply) {
        (0, GripApply::Translate(d)) => {
            vp.center.x += d.x;
            vp.center.y += d.y;
            vp.center.z += d.z;
        }
        (0, GripApply::Absolute(p)) => {
            vp.center.x = p.x;
            vp.center.y = p.y;
            vp.center.z = p.z;
        }
        (1..=4, GripApply::Absolute(p)) => {
            let hw = vp.width * 0.5;
            let hh = vp.height * 0.5;
            let opposite = match grip_id {
                1 => (vp.center.x - hw, vp.center.y - hh),
                2 => (vp.center.x + hw, vp.center.y - hh),
                3 => (vp.center.x + hw, vp.center.y + hh),
                4 => (vp.center.x - hw, vp.center.y + hh),
                _ => unreachable!(),
            };
            resize_from_corners(vp, opposite, (p.x, p.y));
        }
        _ => {}
    }
}

/// Stretch a rectangular paper-space viewport by the corners captured by a
/// crossing window. Bounds that have no captured corner stay anchored.
/// A viewport clipped by its boundary object: the boundary is linked and
/// non-rectangular clipping is on. A stored boundary with clipping off draws
/// the rectangular viewport.
pub fn is_clipped(vp: &Viewport) -> bool {
    !vp.clip_boundary_handle.is_null() && vp.status.non_rectangular_clipping
}

/// The corners [`stretch`] tests against the window, at the height it tests
/// them: the points a STRETCH window can catch.
pub fn stretch_corners(vp: &Viewport) -> [glam::DVec3; 4] {
    let hw = vp.width * 0.5;
    let hh = vp.height * 0.5;
    let (left, right) = (vp.center.x - hw, vp.center.x + hw);
    let (bottom, top) = (vp.center.y - hh, vp.center.y + hh);
    [
        glam::DVec3::new(left, bottom, 0.0),
        glam::DVec3::new(right, bottom, 0.0),
        glam::DVec3::new(left, top, 0.0),
        glam::DVec3::new(right, top, 0.0),
    ]
}

pub fn stretch(
    vp: &mut Viewport,
    win_min: glam::DVec3,
    win_max: glam::DVec3,
    excluded: &dyn Fn(glam::DVec3) -> bool,
    delta: glam::DVec3,
) -> bool {
    let inside = |corner: glam::DVec3| {
        corner.x >= win_min.x
            && corner.x <= win_max.x
            && corner.y >= win_min.y
            && corner.y <= win_max.y
            && !excluded(corner)
    };
    stretch_with(vp, &inside, delta)
}

/// Stretch a viewport by any `inside` corner predicate (box or polygon).
pub fn stretch_with(
    vp: &mut Viewport,
    inside_corner: &dyn Fn(glam::DVec3) -> bool,
    delta: glam::DVec3,
) -> bool {
    let hw = vp.width * 0.5;
    let hh = vp.height * 0.5;
    let (left, right) = (vp.center.x - hw, vp.center.x + hw);
    let (bottom, top) = (vp.center.y - hh, vp.center.y + hh);
    let inside = |x: f64, y: f64| inside_corner(glam::DVec3::new(x, y, 0.0));

    let bottom_left = inside(left, bottom);
    let bottom_right = inside(right, bottom);
    let top_left = inside(left, top);
    let top_right = inside(right, top);
    if !(bottom_left || bottom_right || top_left || top_right) {
        return false;
    }

    let moved_left = if bottom_left || top_left {
        left + delta.x
    } else {
        left
    };
    let moved_right = if bottom_right || top_right {
        right + delta.x
    } else {
        right
    };
    let moved_bottom = if bottom_left || bottom_right {
        bottom + delta.y
    } else {
        bottom
    };
    let moved_top = if top_left || top_right {
        top + delta.y
    } else {
        top
    };
    resize_from_corners(vp, (moved_left, moved_bottom), (moved_right, moved_top))
}

/// Rebuild center and size from two opposite corners while preserving viewport
/// scale as its paper-space height changes. The model stays where it is on the
/// sheet: as the viewport's centre moves, its view centre moves with it.
fn resize_from_corners(vp: &mut Viewport, a: (f64, f64), b: (f64, f64)) -> bool {
    let new_width = (b.0 - a.0).abs();
    let new_height = (b.1 - a.1).abs();
    let mut changed = false;
    // Model units per sheet unit; the view centre is in display coordinates,
    // whose axes are the sheet's.
    let model_per_sheet = match vp.height > 1e-9 {
        true => vp.view_height / vp.height,
        false => 0.0,
    };

    if new_width > 0.01 {
        let new_center_x = (a.0 + b.0) * 0.5;
        changed |=
            (vp.center.x - new_center_x).abs() > 1e-12 || (vp.width - new_width).abs() > 1e-12;
        vp.view_center.x += (new_center_x - vp.center.x) * model_per_sheet;
        vp.center.x = new_center_x;
        vp.width = new_width;
    }
    if new_height > 0.01 {
        let old_height = vp.height;
        let new_center_y = (a.1 + b.1) * 0.5;
        changed |=
            (vp.center.y - new_center_y).abs() > 1e-12 || (old_height - new_height).abs() > 1e-12;
        vp.view_center.y += (new_center_y - vp.center.y) * model_per_sheet;
        vp.center.y = new_center_y;
        if old_height > 1e-9 && vp.view_height.abs() > 1e-9 {
            vp.view_height *= new_height / old_height;
        }
        vp.height = new_height;
    }

    changed
}

fn apply_transform(vp: &mut Viewport, t: &EntityTransform) {
    // Moving, scaling or rotating the frame on the sheet leaves the model view
    // where it was: target, view direction and UCS are model-space values, and
    // transforming them with the sheet point shifted the content (#3329).
    let model_view = (
        vp.view_target,
        vp.view_direction,
        vp.ucs_origin,
        vp.ucs_x_axis,
        vp.ucs_y_axis,
    );
    crate::entities::transform::apply_standard_entity_transform(vp, t, |entity, p1, p2| {
        crate::entities::transform::reflect_xy_point(
            &mut entity.center.x,
            &mut entity.center.y,
            p1,
            p2,
        );
    });
    (
        vp.view_target,
        vp.view_direction,
        vp.ucs_origin,
        vp.ucs_x_axis,
        vp.ucs_y_axis,
    ) = model_view;
}

crate::impl_entity_basics!(Viewport);

impl crate::entities::traits::FallbackTess for Viewport {
    fn fallback_geometry(&self) -> crate::display::tess_util::FallbackGeometry {
        // A clipped viewport uses its linked boundary entity as its visible
        // frame. Drawing the viewport's rectangular extents as well leaves an
        // incorrect box around polygonal/Object MVIEW results.
        if is_clipped(self) {
            return (vec![], vec![], vec![], vec![]);
        }
        let cx = self.center.x;
        let cy = self.center.y;
        let cz = self.center.z;
        let hw = self.width / 2.0;
        let hh = self.height / 2.0;
        let pts = vec![
            [cx - hw, cy - hh, cz],
            [cx + hw, cy - hh, cz],
            [cx + hw, cy + hh, cz],
            [cx - hw, cy + hh, cz],
            [cx - hw, cy - hh, cz],
        ];
        // The corners as key vertices: Endpoint snaps to each corner and
        // Midpoint to each edge, as on any closed polyline.
        (pts.clone(), vec![], vec![], pts)
    }
}

/// Resolve a viewport's paper-to-model scale ratio from its two
/// DXF-derived sources.
///
/// `view_height` is canonical. `custom_scale` is the fallback when it is
/// missing or zero.
#[inline]
pub fn vp_effective_scale(custom_scale: f64, view_height: f64, vp_height: f64) -> f64 {
    if view_height.abs() > 1e-9 {
        return vp_height / view_height;
    }
    if custom_scale.abs() > 1e-9 {
        return custom_scale;
    }
    1.0
}

/// Length dimensions store raw distances in their owning space. The displayed
/// value uses `user_lfac * viewport_compensation`; angular dimensions are exempt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeasurementScale {
    pub user_lfac: f64,
    pub viewport_compensation: f64,
}

impl MeasurementScale {
    /// OCS bookkeeping keeps user scaling separate from the changing viewport
    /// scale. Standard DIMLFAC still carries the full factor for other readers.
    pub const APP_ID: &'static str = "OCS_VIEWPORT_MEASUREMENT";

    pub fn read(data: &document::xdata::ExtendedData) -> Option<Self> {
        use document::xdata::XDataValue;
        let record = data.get_record(Self::APP_ID)?;
        let [XDataValue::Integer16(1), XDataValue::Real(user), XDataValue::Real(compensation)] =
            record.values.as_slice()
        else {
            return None;
        };
        if !user.is_finite() || *user <= 0.0 || !compensation.is_finite() || *compensation <= 0.0 {
            return None;
        }
        Some(Self {
            user_lfac: *user,
            viewport_compensation: *compensation,
        })
    }

    pub fn write_to_entity(self, entity: &mut document::EntityType) {
        use document::xdata::{ExtendedData, ExtendedDataRecord, XDataValue};
        crate::entities::dim_override::set_on_entity(
            entity,
            crate::entities::dim_override::DIMLFAC,
            Some(XDataValue::Real(-self.paper_factor())),
        );
        let common = entity.common_mut();
        let mut record = ExtendedDataRecord::new(Self::APP_ID);
        record.add_value(XDataValue::Integer16(1));
        record.add_value(XDataValue::Real(self.user_lfac));
        record.add_value(XDataValue::Real(self.viewport_compensation));
        // In the old record's place, so an unchanged scale leaves the
        // entity equal to what it was.
        let mut record = Some(record);
        let mut data = ExtendedData::new();
        for existing in common.extended_data.records() {
            if existing.application_name != Self::APP_ID {
                data.add_record(existing.clone());
            } else if let Some(record) = record.take() {
                data.add_record(record);
            }
        }
        if let Some(record) = record {
            data.add_record(record);
        }
        // Parsed records are authoritative after changing measurement data.
        common.extended_data = data;
    }

    /// Combined factor applied to a distance measured on the paper sheet.
    pub fn paper_factor(&self) -> f64 {
        self.user_lfac * self.viewport_compensation
    }

    /// Positive DIMLFAC applies everywhere; negative DIMLFAC applies only on
    /// paper. Zero means one. Saved viewport compensation is already in DIMLFAC.
    pub fn user_lfac_for_space(dimlfac: f64, paper_space: bool) -> f64 {
        if dimlfac == 0.0 {
            1.0
        } else if dimlfac > 0.0 {
            dimlfac
        } else if paper_space {
            -dimlfac
        } else {
            1.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #2821: a viewport's frame snaps at its corners and edge midpoints.
    #[test]
    fn viewport_frame_has_its_corners_as_key_vertices() {
        use crate::entities::traits::FallbackTess;
        let vp = Viewport {
            center: document::types::Vector3::new(5.0, 2.0, 0.0),
            width: 10.0,
            height: 4.0,
            ..Default::default()
        };
        let (_, _, _, key) = vp.fallback_geometry();
        assert_eq!(key.first(), Some(&[0.0, 0.0, 0.0]));
        assert!(key.contains(&[10.0, 4.0, 0.0]));
        assert_eq!(key.len(), 5, "closed: the last edge has a midpoint too");
    }

    #[test]
    fn a_typed_height_keeps_the_scale_of_the_viewport() {
        let mut vp = Viewport::new();
        vp.height = 200.0;
        vp.view_height = 50.0;
        vp.custom_scale = 4.0;
        apply_geom_prop(&mut vp, "vp_h", "120");
        assert_eq!(vp.height, 120.0);
        assert_eq!(vp.view_height, 30.0);
        apply_geom_prop(&mut vp, "vp_w", "80");
        assert_eq!(vp.view_height, 30.0);
    }

    /// D#2542: a 10× viewport read "1:10:1" as its annotation scale.
    #[test]
    fn the_fallback_annotation_scale_is_one_ratio() {
        let label = |scale: f64| {
            let mut vp = Viewport::new();
            vp.height = 100.0;
            vp.view_height = 100.0 / scale;
            vp.custom_scale = scale;
            properties(&vp)
                .into_iter()
                .flat_map(|section| section.props)
                .find(|p| p.field == "vp_anno_scale")
                .map(|p| format!("{:?}", p.value))
                .unwrap()
        };
        assert!(label(10.0).contains("\"10:1\""), "{}", label(10.0));
        assert!(label(0.01).contains("\"1:100\""), "{}", label(0.01));
        assert!(!label(10.0).contains("1:10:1"));
    }
}
