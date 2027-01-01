//! `dynamic` arms and helpers, split out of the original `update.rs` (#mechanical decomposition).

#![allow(unused_imports)]
use super::util::*;
use super::format_size;
use crate::app::helpers::{parse_coord, ucs_rotate_vec, ucs_to_wcs, ucs_z_axis, CoordKind};
use crate::app::{Message, OpenCADStudio, POLY_START_DELAY_MS};
use crate::modules::ModuleEvent;
use crate::scene::model::object::GripApply;
use crate::scene::pick::grip::{find_hit_grip, find_hit_grip_paper, find_hit_grip_rte, GripEdit};
use crate::scene::{
    self, hover_id, CubeRegion, Scene, VIEWCUBE_DRAW_PX, VIEWCUBE_PAD, VIEWCUBE_PX,
};
use crate::ui::PropertiesPanel;
use document::types::Color as AcadColor;
use document::{EntityType as AcadEntityType, Handle};
use iced::time::Instant;
use iced::{mouse, Point, Task};
use crate::ui::command_line::CommandLineMsg;

/// The dynamic input angle box: an angular size in radians, in the drawing's
/// angle unit unless the text names one (`45d30'`, `50g`, `0.5rad`).
pub(super) fn eval_dynamic_angle(text: &str) -> Option<f64> {
    crate::entities::common::parse_typed_angle(text)
}

/// A dynamic input length box (distance, X, Y, Z, width, height): a length
/// in drawing units, unit names and arithmetic included (`2m`, `6'`).
pub(super) fn eval_dynamic_length(text: &str) -> Option<f64> {
    crate::entities::common::parse_typed_length(text)
}

/// A typed angle is shown unsigned (0..180); give it the sign of the
/// cursor's current side so an entry made below the X axis sweeps
/// downward to match the arc instead of mirroring up. An EXPLICIT
/// `-`/`+` prefix keeps its literal sign though — "-30" must mean
/// −30° (= 330°) regardless of where the cursor sits (#417).
/// Untyped → live.
fn dyn_angle(field: &crate::app::tab_document::DynFieldEntry, live_a: f64, dy: f64) -> f64 {
    let raw = field.buffer.as_deref().map(str::trim);
    let explicit_sign = raw.is_some_and(|s| s.starts_with('-') || s.starts_with('+'));
    match raw.and_then(eval_dynamic_angle) {
        Some(v) if explicit_sign => v,
        Some(mag) => mag.abs().copysign(dy),
        None => live_a,
    }
}

impl OpenCADStudio {
    pub(in crate::app) fn active_distance_ray(
        &self,
        i: usize,
    ) -> Option<(glam::DVec3, glam::DVec3)> {
        // FROM measures from its base toward the constrained cursor, not
        // from an OTRACK / Extension endpoint elsewhere in the drawing.
        if let Some(base) = self.tabs[i]
            .active_cmd
            .as_ref()
            .filter(|c| c.name() == "FROM")
            .and_then(|c| c.point_step_details().and_then(|cap| cap.resolved_anchor()))
        {
            return self.keys.angle_override.map(|dir| (base, dir));
        }
        // A typed `<angle` locks the way from the last point.
        let base = self.point_input.last_point.or_else(|| self.pending_anchor(i));
        if let (Some(dir), Some(base)) = (self.keys.angle_override, base) {
            return Some((base, dir));
        }
        // OTRACK already exposes its acquired world-space ray.
        if let Some((base, dir)) = self.otrack.otrack_active {
            return Some((base, dir));
        }

        // Extension measures along the ray its guide is drawn on. The snap
        // carries the acquired endpoint that guide starts from, so read the ray
        // off that rather than searching the tracking set again — a second
        // search can disagree with the guide the user is looking at, and the
        // acquisition it needs may already have aged out of the set.
        let snap = self.tabs[i].snap_result?;
        if snap.snap_type != crate::snap::SnapType::Extension {
            return None;
        }
        let origin = snap.extension_origin?;
        // The snap sits beyond its endpoint by construction, so the outward
        // direction is simply the way from one to the other.
        let dir = snap.world - origin;
        Some((origin, dir.try_normalize()?))
    }

    /// Rebuild the active tab's dynamic-input field set to match what the
    /// command is currently asking for. Called on cursor move and after
    /// command-state changes. The field set only changes shape when the
    /// command's `dyn_field()` or the presence of a base point changes;
    /// existing typed buffers survive an unchanged shape.
    pub(in crate::app) fn sync_dyn_fields(&mut self) {
        use crate::app::tab_document::{DynComponent, DynFieldEntry};
        let i = self.active_tab;

        if !self.prefs.dyn_input {
            self.clear_dyn_fields(i);
            return;
        }

        // A normal 2D grip stretch behaves like a point-placement step:
        // distance and angle are measured from the grip's original position.
        // Lengthen uses the same overlay machinery, but it only needs the
        // distance field: the entity itself determines the endpoint direction
        // (or arc sweep), so an angle entry would be misleading.
        //
        // Grip editing is not an `active_cmd`, so handle it before the normal
        // command-only path below.
        let grip_input = self.grip_dyn_input(i);
        if let Some((origin, scalar_role)) = grip_input {
            self.sync_grip_dyn_fields(i, origin, scalar_role);
            return;
        }

        if self.tabs[i].active_cmd.is_none() {
            self.clear_dyn_fields(i);
            return;
        }
        // A command may describe its step explicitly via `dyn_spec()` — that
        // takes full control of the boxes, guide and anchor. Otherwise fall
        // back to the legacy `dyn_field()` shaping below.
        if let Some(spec) = self.tabs[i].active_cmd.as_ref().and_then(|c| c.dynamic_input().and_then(|c| c.dyn_spec())) {
            self.apply_dyn_spec(i, spec);
            return;
        }
        let field = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.dynamic_input().map_or(crate::command::DynField::Point, |c| c.dyn_field()))
            .unwrap_or(crate::command::DynField::Point);
        // A text-input step reads a single scalar. The overlay shows one box
        // the user types into (or, when the command supplies a live value,
        // sets by moving the cursor); on commit the host routes it to
        // `on_text_input` instead of `on_point`. A distance prompt keeps the
        // `Distance` box (so a perpendicular-distance live value reads
        // naturally); everything else uses the typed-only `Scalar` box.
        let wants_text = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.input_kind().wants_text())
            .unwrap_or(false);
        // A point step that also accepts keyword letters (PLINE A/L/C…) keeps
        // its polar boxes: only letters reach the command line, digits stay
        // coordinates. So such a step is NOT treated as a text-only prompt.
        let point_keywords = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.point_step_accepts_keywords())
            .unwrap_or(false);
        let wants_text = wants_text && !point_keywords;
        // A step that hit-tests for an object (entity / structure pick) has no
        // coordinate to enter — clicks select, they don't place a point. Show
        // no coordinate box so the cursor stays clean and typed option keywords
        // (e.g. FILLET's "R") reach the command line instead of an X/Y field.
        let picks_object = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| {
                c.needs_entity_pick() || c.object_point_pick().is_some_and(|c| c.needs_structure_point_pick()) || c.drag_selection().is_some_and(|c| c.selects_by_window())
            })
            .unwrap_or(false);
        let default = self.default_dyn_components(i, field, wants_text, picks_object);
        // Multiple shapes can satisfy the same command request — e.g. a
        // `Point` is happy with either `[Distance, Angle]` (polar) or
        // `[X, Y]` / `[X, Y, Z]` (cartesian). If the user already
        // reshaped via `,` (see #35) the existing set is still a valid
        // Point configuration and must not be reverted on every mouse
        // move.
        let current: Vec<DynComponent> = self.tabs[i]
            .dyn_fields
            .iter()
            .map(|f| f.component)
            .collect();
        // Only treat a cartesian / polar variant as "good enough to keep"
        // when the user explicitly reshaped via `,`. Otherwise we follow
        // the command's default so e.g. clicking the first point of LINE
        // flips a stale `[X, Y]` (from before there was a base) over to
        // the polar `[Distance, Angle]` the prompt actually wants.
        let current_is_acceptable = if self.dyn_ui.dyn_user_reshaped && !wants_text && !picks_object {
            match field {
                crate::command::DynField::Distance => {
                    matches!(current.as_slice(), [DynComponent::Distance])
                }
                crate::command::DynField::Angle => {
                    matches!(current.as_slice(), [DynComponent::Angle])
                }
                crate::command::DynField::Scalar => {
                    matches!(current.as_slice(), [DynComponent::Scalar])
                }
                crate::command::DynField::Point => matches!(
                    current.as_slice(),
                    [DynComponent::Distance, DynComponent::Angle]
                        | [DynComponent::X, DynComponent::Y]
                        | [DynComponent::X, DynComponent::Y, DynComponent::Z]
                ),
            }
        } else {
            current == default
        };
        if !current_is_acceptable {
            self.tabs[i].dyn_fields = default.into_iter().map(DynFieldEntry::new).collect();
            self.tabs[i].dyn_active = 0;
        }
        // Derive the guide + anchor for the legacy field set so the overlay
        // draws the right construction without each command opting in.
        let comps: Vec<DynComponent> = self.tabs[i]
            .dyn_fields
            .iter()
            .map(|f| f.component)
            .collect();
        // Preserve the usual coordinate, tracking and comma-entry modes.
        // Only a polar continuation needs the offset chord dimension.
        let continuing = self.tabs[i].active_cmd.as_ref().is_some_and(|c| c.name() == "ARC_CONT");
        self.tabs[i].dyn_guide = match comps.as_slice() {
            [DynComponent::Distance, DynComponent::Angle] if continuing => {
                crate::command::DynGuide::ArcContinuation
            }
            [DynComponent::Distance, DynComponent::Angle] | [DynComponent::Angle] => {
                crate::command::DynGuide::Polar
            }
            [DynComponent::Distance] => crate::command::DynGuide::Radius,
            _ => crate::command::DynGuide::None,
        };
        self.tabs[i].dyn_anchor = self.point_input.last_point;
        self.tabs[i].dyn_ref = if continuing {
            let axis = self.tabs[i].ucs_xform().axes().1;
            self.point_input.last_point.map(|p| p + axis)
        } else {
            None
        };
    }

    fn clear_dyn_fields(&mut self, i: usize) {
        self.tabs[i].dyn_fields.clear();
        self.tabs[i].dyn_active = 0;
        self.tabs[i].dyn_anchor = None;
        self.tabs[i].dyn_ref = None;
    }

    /// Where a dragged grip measures from, and the one value it takes when it
    /// does not move freely.
    fn grip_dyn_input(&self, i: usize) -> Option<(glam::DVec3, Option<crate::command::DynRole>)> {
        let grip_input = self.tabs[i]
            .active_grip
            .as_ref()
            .map(|grip| match grip.mode {
                crate::scene::pick::grip::GripEditMode::Stretch => (grip.origin_world, None),
                crate::scene::pick::grip::GripEditMode::Lengthen => {
                    (grip.origin_world, Some(crate::command::DynRole::Distance))
                }
                crate::scene::pick::grip::GripEditMode::Radius => {
                    let diameter =
                        self.grip_edit.grip_pending.as_ref().is_some_and(|pending| pending.diameter);
                    let role = if diameter {
                        crate::command::DynRole::Diameter
                    } else {
                        crate::command::DynRole::Radius
                    };
                    (grip.origin_world, Some(role))
                }
                crate::scene::pick::grip::GripEditMode::ArcLength => {
                    (grip.origin_world, Some(crate::command::DynRole::Distance))
                }
                crate::scene::pick::grip::GripEditMode::RectangleWidth => {
                    (grip.origin_world, Some(crate::command::DynRole::Width))
                }
                crate::scene::pick::grip::GripEditMode::RectangleHeight => {
                    (grip.origin_world, Some(crate::command::DynRole::Height))
                }
                crate::scene::pick::grip::GripEditMode::MoveParallel => {
                    (grip.origin_world, Some(crate::command::DynRole::Distance))
                }
                crate::scene::pick::grip::GripEditMode::HatchAngle => {
                    (grip.origin_world, Some(crate::command::DynRole::Angle))
                }
                crate::scene::pick::grip::GripEditMode::HatchScale => {
                    (grip.origin_world, Some(crate::command::DynRole::Factor))
                }
                crate::scene::pick::grip::GripEditMode::RectangleResize => {
                    (grip.origin_world, None)
                }
            });
        // A plugin grip drags like a native stretch grip.
        #[cfg(not(target_arch = "wasm32"))]
        let grip_input = grip_input.or_else(|| {
            self.tabs[i]
                .active_plugin_grip
                .as_ref()
                .map(|grip| (grip.origin_world, None))
        });
        grip_input
    }

    /// The boxes of a grip drag from `origin`.
    fn sync_grip_dyn_fields(
        &mut self,
        i: usize,
        origin: glam::DVec3,
        scalar_role: Option<crate::command::DynRole>,
    ) {
        use crate::app::tab_document::DynFieldEntry;
        let rectangle_frame = self.tabs[i]
            .active_grip
            .as_ref()
            .and_then(|grip| grip.rectangle_frame);
        // The end of a line, a polyline's vertex: DYNDIGRIP's dimensions.
        if self.sync_grip_dimensions(i) {
            // The guide starts at this grip's anchor right away, not where
            // the last guide began until the mouse moves.
            self.reproject_dyn_guide(i);
            return;
        }
        let wanted_roles: Vec<crate::command::DynRole> = if rectangle_frame.is_some() {
            vec![
                crate::command::DynRole::Width,
                crate::command::DynRole::Height,
            ]
        } else {
            scalar_role.map_or_else(
                || {
                    vec![
                        crate::command::DynRole::Distance,
                        crate::command::DynRole::Angle,
                    ]
                },
                |role| match role {
                    crate::command::DynRole::Radius | crate::command::DynRole::Diameter => {
                        self.grip_size_roles(i, role)
                    }
                    _ => vec![role],
                },
            )
        };
        let current: Vec<crate::command::DynRole> = self.tabs[i]
            .dyn_fields
            .iter()
            .map(|field| field.role)
            .collect();

        if current != wanted_roles {
            self.tabs[i].dyn_fields = wanted_roles
                .iter()
                .copied()
                .map(DynFieldEntry::from_role)
                .collect();
            self.tabs[i].dyn_active = 0;
        }

        self.tabs[i].dyn_guide = if rectangle_frame.is_some() {
            crate::command::DynGuide::RectSides
        } else if scalar_role.is_some() {
            crate::command::DynGuide::Radius
        } else {
            crate::command::DynGuide::Polar
        };
        self.tabs[i].dyn_anchor = rectangle_frame
            .map(|frame| frame.0)
            .or(Some(origin));
        self.tabs[i].dyn_ref = None;
        self.reproject_dyn_guide(i);
    }

    /// The boxes a step that asks for `field` shows on its own.
    fn default_dyn_components(
        &self,
        i: usize,
        field: crate::command::DynField,
        wants_text: bool,
        picks_object: bool,
    ) -> Vec<crate::app::tab_document::DynComponent> {
        use crate::app::tab_document::DynComponent;
        let has_base = self.point_input.last_point.is_some();
        // While aligned to an OTRACK ray, the point step reads a single
        // distance along the ray (issue #69) — show one Distance box.
        let guided_dist = self.active_distance_ray(i).is_some()
            && !wants_text
            && matches!(field, crate::command::DynField::Point);
        match field {
            _ if guided_dist => vec![DynComponent::Distance],
            crate::command::DynField::Distance => vec![DynComponent::Distance],
            crate::command::DynField::Angle => vec![DynComponent::Angle],
            crate::command::DynField::Scalar => vec![DynComponent::Scalar],
            // A text prompt with the default `Point` field reads free text /
            // a name / a keyword (which may itself contain digits) from the
            // command line — show no scalar box, so digits reach the command
            // line instead of being captured into a dyn buffer.
            crate::command::DynField::Point if wants_text || picks_object => vec![],
            // A second point: dimension input when it is on, else pointer
            // input in its format for second points.
            crate::command::DynField::Point
                if has_base && (self.dyn_dimension_input() || !self.prefs.dyn_pointer_cartesian) =>
            {
                if self.dyn_dimension_input() || self.dyn_pointer_input() {
                    vec![DynComponent::Distance, DynComponent::Angle]
                } else {
                    vec![]
                }
            }
            crate::command::DynField::Point if self.dyn_pointer_input() => {
                vec![DynComponent::X, DynComponent::Y]
            }
            crate::command::DynField::Point => vec![],
        }
    }

    /// Apply an explicit per-step [`DynSpec`](crate::command::DynSpec): rebuild
    /// the boxes from its roles (preserving typed buffers when the role set is
    /// unchanged), and set the guide + anchor.
    pub(in crate::app) fn apply_dyn_spec(&mut self, i: usize, spec: crate::command::DynSpec) {
        use crate::app::tab_document::DynFieldEntry;
        let new_roles: Vec<crate::command::DynRole> = spec.fields.iter().map(|f| f.role).collect();
        let cur_roles: Vec<crate::command::DynRole> =
            self.tabs[i].dyn_fields.iter().map(|f| f.role).collect();
        let extended_by_comma =
            self.dyn_ui.dyn_user_reshaped && cur_roles.starts_with(&new_roles);
        if cur_roles != new_roles && !extended_by_comma {
            self.tabs[i].dyn_fields = spec
                .fields
                .iter()
                .map(|f| DynFieldEntry::from_role(f.role))
                .collect();
            self.tabs[i].dyn_active = 0;
        }
        self.tabs[i].dyn_guide = spec.guide;
        self.tabs[i].dyn_anchor = match spec.anchor {
            crate::command::DynAnchor::LastPoint => self.point_input.last_point,
            crate::command::DynAnchor::Point(p) => Some(p),
        };
        self.tabs[i].dyn_ref = spec.ref_point;
    }

    // Track cursor dwell over a selected entity's grip. Sets
    // `grip_hover` while the cursor sits within `GRIP_THRESHOLD_PX` of
    // a grip and opens `grip_popup` once the dwell exceeds the
    // threshold. Cursor drift clears both.
    // After the active Model tile changes, mirror its stored visual style
    // into the tab so the picker shows it and the tile renders with it
    // (the active tile draws with the tab's live render mode).

    /// Resolve the world point implied by the current dynamic-input field
    /// values. Locked fields use their typed buffer; the rest fall back to
    /// the live cursor-derived value. Returns `None` when the field set
    /// isn't one we know how to turn into a point.
    /// Hand the active command the current full-precision coordinate frame.
    pub(in crate::app) fn push_ucs_to_cmd(&mut self, i: usize) {
        let plane = if self.tabs[i].editing_model_space() {
            self.tabs[i].ucs_xform().working_plane()
        } else {
            crate::command::WorkingPlane::default()
        };
        if let Some(c) = self.tabs[i].active_cmd.as_mut() {
            c.set_working_plane(plane);
        }
    }

    /// Push the live Ctrl state into tab `i`'s active command before it builds a
    /// preview/commit (arc-direction flip on `ARC_CONT`, etc.).
    pub(in crate::app) fn push_ctrl_to_cmd(&mut self, i: usize) {
        let ctrl = self.keys.ctrl_down;
        if let Some(c) = self.tabs[i].active_cmd.as_mut() {
            if let Some(c) = c.modifier_keys_mut() { c.set_ctrl(ctrl) }
        }
    }

    /// Tells the running command which modifier keys are held.
    pub(in crate::app) fn push_modifier_keys_to_cmd(&mut self, i: usize) {
        if let Some(command) = self.tabs[i].active_cmd.as_mut() {
            if let Some(c) = command.modifier_keys_mut() { c.set_ctrl(self.keys.ctrl_down) }
            if let Some(c) = command.modifier_keys_mut() { c.set_shift(self.keys.shift_down) }
        }
    }

    /// Cache the endpoint + exit tangent of a just-committed line/arc so a
    /// following `ARC_CONT` starts tangentially from where drawing ended. Set to
    /// `None` for any other entity kind. Uses `last_point` (the final pick) to
    /// pick the endpoint the pen actually finished on.
    pub(in crate::app) fn update_cont_anchor(&mut self, entity: &document::EntityType) {
        // ARC_CONT resolves its endpoint even when a scripted point bypasses
        // the cursor and last_point still contains the start of this arc.
        let last = self.tabs[self.active_tab]
            .active_cmd
            .as_ref()
            .filter(|cmd| cmd.name() == "ARC_CONT")
            .and_then(|cmd| cmd.point_step_details()?.resolved_anchor())
            .or(self.point_input.last_point);
        self.point_input.cont_anchor = crate::modules::draw::draw::arc::continue_anchor(entity, last);
    }

    /// The value of a dynamic input box: what was typed, or the live one.
    fn dyn_value(&self, field: &crate::app::tab_document::DynFieldEntry, live: f64) -> f64 {
        // Buffer value parsed as f32 (de-scaled by the role so a typed diameter
        // becomes a radius), or the supplied geometric live value. Width/Height
        // are shown unsigned, so a typed value normally takes the sign of the
        // cursor's delta on that axis (`live` is the signed delta in the
        // cartesian arms). But once the user separates the two values with `,`
        // — e.g. the rectangle opposite corner entered as "50,50" — the entry
        // is a cartesian coordinate pair, not cursor-signed W/H dimensions, so
        // the typed sign must stay literal. `,` is the only thing that sets
        // `dyn_user_reshaped`, so it cleanly distinguishes comma-cartesian entry
        // from Tab-separated dimension entry (#269).
        let comma_cartesian = self.dyn_ui.dyn_user_reshaped;
        match field
            .buffer
            .as_deref()
            .and_then(eval_dynamic_length)
            .map(|v| v / field.role.value_scale() as f64)
        {
            Some(v) => {
                if matches!(
                    field.role,
                    crate::command::DynRole::Width | crate::command::DynRole::Height
                ) && !comma_cartesian
                {
                    v.abs().copysign(live)
                } else {
                    v
                }
            }
            None => live,
        }
    }

    pub(in crate::app) fn dyn_resolve_point(&self) -> Option<glam::DVec3> {
        use crate::app::tab_document::DynComponent;
        let i = self.active_tab;
        let fields = &self.tabs[i].dyn_fields;
        if fields.is_empty() {
            return None;
        }
        if self.grip_dimensions_shown(i) {
            return self.grip_dimension_point(i);
        }
        let w = self.tabs[i].last_cursor_world;
        let base = self.tabs[i]
            .dyn_anchor
            .or(self.point_input.last_point)
            .unwrap_or(glam::DVec3::ZERO);
        let comma_cartesian = self.dyn_ui.dyn_user_reshaped;
        let val = |idx: usize, live: f64| -> f64 { self.dyn_value(&fields[idx], live) };
        // Work in the active UCS frame: the cursor delta from the base is
        // rotated into UCS, so typed cartesian/polar values are interpreted in
        // the user's coordinate system and mapped back to world on return.
        // (The delta is offset-invariant, so only the rotation matters.)
        let xf = self.tabs[i].ucs_xform();
        let d_ucs = xf.vec_to_ucs(w - base);
        let w_ucs = xf.to_ucs(w);
        let dx = d_ucs.x;
        let dy = d_ucs.y;
        let dz = d_ucs.z;
        let live_d = (dx * dx + dy * dy).sqrt();
        let along_z = dz.abs() > 0.0 && live_d <= dz.abs() * 1e-6;
        let live_a = dy.atan2(dx); // radians, in the UCS plane
        let angle_rad = |idx: usize| -> f64 { dyn_angle(&fields[idx], live_a, dy) };
        let comps: Vec<DynComponent> = fields.iter().map(|f| f.component).collect();
        // A rotated rectangle step: W/H measure along the rectangle's own axes.
        if self.tabs[i].active_grip.is_none()
            && !comma_cartesian
            && comps == [DynComponent::X, DynComponent::Y]
        {
            if let Some((corner, width_axis, height_axis)) = self.tabs[i].dyn_rect_frame() {
                let delta = w - corner;
                let width = val(0, delta.dot(width_axis));
                let height = val(1, delta.dot(height_axis));
                return Some(corner + width_axis * width + height_axis * height);
            }
        }
        // Perpendicular offset: a single distance measured square to the
        // reference line (anchor → dyn_ref). The committed point lies on the
        // perpendicular through the anchor at that offset; the command projects
        // it. Untyped tracks the cursor's signed offset; typed takes the
        // cursor's side.
        if let (Some(ref_pt), [DynComponent::Distance]) = (self.tabs[i].dyn_ref, comps.as_slice()) {
            let axis = (ref_pt - base).normalize_or_zero();
            let perp = glam::DVec3::new(-axis.y, axis.x, 0.0);
            let signed = (w - base).dot(perp);
            let typed = fields[0].buffer.as_deref().and_then(eval_dynamic_length);
            let h = match typed {
                Some(v) => v.abs().copysign(signed),
                None => signed,
            };
            return Some(base + perp * h);
        }
        // DYN-on defaults to RELATIVE coordinates when a base point is set
        // (see #26 / #35). The live cartesian fallback is the cursor
        // position relative to base; typed values are relative deltas.
        let has_base = self.point_input.last_point.is_some();
        let relative = has_base && !self.dyn_ui.dyn_coord_absolute;
        // Relative result: base + the typed UCS-frame offset mapped to world.
        let rel = |off_ucs: glam::DVec3| base + xf.vec_to_wcs(off_ucs);
        match comps.as_slice() {
            // A width on its own runs along X from the anchor, or towards the
            // step's reference point (a box's width is square to its length).
            [DynComponent::X] if self.tabs[i].active_grip.is_none() => {
                let along_x = xf.vec_to_wcs(glam::DVec3::X);
                let axis = self.tabs[i].dyn_ref.map_or(along_x, |to| (to - base).normalize_or(along_x));
                Some(base + axis * val(0, (w - base).dot(axis)))
            }
            [DynComponent::X, DynComponent::Y] if relative => {
                Some(rel(glam::DVec3::new(val(0, dx), val(1, dy), 0.0)))
            }
            [DynComponent::X, DynComponent::Y] if self.dyn_ui.dyn_coord_wcs => {
                Some(glam::DVec3::new(val(0, w.x), val(1, w.y), 0.0))
            }
            [DynComponent::X, DynComponent::Y] => {
                Some(xf.to_wcs(glam::DVec3::new(val(0, w_ucs.x), val(1, w_ucs.y), 0.0)))
            }
            [DynComponent::X, DynComponent::Y, DynComponent::Z] if relative => {
                Some(rel(glam::DVec3::new(val(0, dx), val(1, dy), val(2, dz))))
            }
            [DynComponent::X, DynComponent::Y, DynComponent::Z] if self.dyn_ui.dyn_coord_wcs => {
                Some(glam::DVec3::new(val(0, w.x), val(1, w.y), val(2, w.z)))
            }
            [DynComponent::X, DynComponent::Y, DynComponent::Z] => Some(xf.to_wcs(
                glam::DVec3::new(val(0, w_ucs.x), val(1, w_ucs.y), val(2, w_ucs.z)),
            )),
            // Tracking straight up or down (#2796): the cursor has no
            // direction in the plane, so a typed distance goes along Z.
            [DynComponent::Distance, DynComponent::Angle]
                if along_z && fields[1].buffer.is_none() =>
            {
                Some(rel(glam::DVec3::Z * val(0, dz.abs()).copysign(dz)))
            }
            [DynComponent::Distance] if along_z => {
                Some(rel(glam::DVec3::Z * val(0, dz.abs()).copysign(dz)))
            }
            [DynComponent::Distance, DynComponent::Angle] => {
                let d = val(0, live_d);
                let a = angle_rad(1);
                Some(rel(glam::DVec3::new(d * a.cos(), d * a.sin(), 0.0)))
            }
            [DynComponent::Distance] => {
                // Keep the cursor's direction (in UCS), override the magnitude.
                let dir = glam::DVec3::new(dx, dy, 0.0).normalize_or(glam::DVec3::X);
                Some(rel(dir * val(0, live_d)))
            }
            [DynComponent::Angle] if self.tabs[i].dyn_guide == crate::command::DynGuide::ArcSweep => {
                // The locked ray is relative to the start radius.
                // With no typed angle, leave the cursor in its actual direction.
                let axis = xf.vec_to_ucs(self.tabs[i].dyn_ref? - base);
                let Some(a) = fields[0].buffer.as_deref().and_then(eval_dynamic_angle) else {
                    return Some(w);
                };
                let a = if self.keys.ctrl_down { -a } else { a };
                let (sin, cos) = (axis.y.atan2(axis.x) + a).sin_cos();
                Some(rel(glam::DVec3::new(live_d * cos, live_d * sin, 0.0)))
            }
            [DynComponent::Angle] => {
                // Standalone angle (e.g. ROTATE): the typed value is an
                // absolute CCW angle in the UCS plane, not a cursor-signed
                // magnitude — keep it literal. Only the polar Distance+Angle
                // pair uses the cursor-signed `angle_rad`.
                // A step that reads it unsigned from a direction of its own (an
                // elliptical arc's axis) shows it from there.
                let from = self.tabs[i].dyn_ref.filter(|_| {
                    let polar = self.tabs[i].dyn_guide == crate::command::DynGuide::Polar;
                    let command = self.tabs[i].active_cmd.as_ref();
                    polar && command.and_then(|c| c.dynamic_input()).is_some_and(|c| !c.dyn_auto_sign_angle())
                });
                let from = from.map_or(0.0, |to| {
                    let to = xf.vec_to_ucs(to - base);
                    to.y.atan2(to.x)
                });
                let a = fields[0]
                    .buffer
                    .as_deref()
                    .and_then(eval_dynamic_angle)
                    .map_or(live_a, |typed| from + typed);
                Some(rel(glam::DVec3::new(
                    live_d * a.cos(),
                    live_d * a.sin(),
                    0.0,
                )))
            }
            _ => None,
        }
    }

    /// Handle `,` while a dynamic-input field set is showing. Locks the
    /// current field's buffer if it has one, then either advances within
    /// the existing field set or reshapes it: a polar `[Distance, Angle]`
    /// configuration becomes cartesian `[X(buf), Y]`, and a cartesian
    /// `[X, Y]` configuration extends to `[X, Y, Z]`. Default fallthrough
    /// is "advance to next field", matching `Tab`. See #35.
    pub(in crate::app) fn dyn_comma_advance(&mut self) {
        use crate::app::tab_document::{DynComponent, DynFieldEntry};
        let i = self.active_tab;
        if self.tabs[i].dyn_fields.is_empty() {
            return;
        }
        // The user picked a shape — `sync_dyn_fields` preserves it until
        // the next commit / command-start clears the flag.
        self.dyn_ui.dyn_user_reshaped = true;
        let active = self.tabs[i]
            .dyn_active
            .min(self.tabs[i].dyn_fields.len() - 1);
        if self.grip_dimension_comma(i, active) {
            return;
        }
        let comps: Vec<DynComponent> = self.tabs[i]
            .dyn_fields
            .iter()
            .map(|f| f.component)
            .collect();
        let cur_buf = self.tabs[i].dyn_fields[active].buffer.clone();
        match (comps.as_slice(), active) {
            // First polar field — `,` switches to cartesian, locking the
            // typed value as X.
            ([DynComponent::Distance, DynComponent::Angle], 0) | ([DynComponent::Distance], 0) => {
                let mut x_field = DynFieldEntry::new(DynComponent::X);
                x_field.buffer = cur_buf;
                self.tabs[i].dyn_fields = vec![x_field, DynFieldEntry::new(DynComponent::Y)];
                self.tabs[i].dyn_active = 1;
            }
            // A width on its own: `,` goes on to the corner's Y.
            ([DynComponent::X], 0)
                if self.tabs[i].active_grip.is_none() && self.tabs[i].dyn_ref.is_none() =>
            {
                self.tabs[i].dyn_fields.push(DynFieldEntry::new(DynComponent::Y));
                self.tabs[i].dyn_active = 1;
            }
            // Already cartesian X (first field) — just advance to Y.
            ([DynComponent::X, DynComponent::Y], 0)
            | ([DynComponent::X, DynComponent::Y, DynComponent::Z], 0) => {
                self.tabs[i].dyn_active = 1;
            }
            // Cartesian Y — extend to 3-D by appending Z.
            ([DynComponent::X, DynComponent::Y], 1) => {
                self.tabs[i]
                    .dyn_fields
                    .push(DynFieldEntry::new(DynComponent::Z));
                self.tabs[i].dyn_active = 2;
            }
            // Cartesian Y in the 3-D set — advance to Z.
            ([DynComponent::X, DynComponent::Y, DynComponent::Z], 1) => {
                self.tabs[i].dyn_active = 2;
            }
            // Z, Angle, or any singleton: nothing further to advance to.
            _ => {}
        }
    }

    /// `<` after a typed distance: the polar pair, with the typed value as
    /// the distance and the angle box next, so `@100<45` Enter places the
    /// point at once (#5086). False when no distance was typed: `<45` alone
    /// stays an angle override.
    pub(in crate::app) fn dyn_angle_advance(&mut self) -> bool {
        use crate::app::tab_document::{DynComponent, DynFieldEntry};
        let i = self.active_tab;
        if self.tabs[i].dyn_fields.is_empty() {
            return false;
        }
        let active = self.tabs[i]
            .dyn_active
            .min(self.tabs[i].dyn_fields.len() - 1);
        let Some(typed) = self.tabs[i].dyn_fields[active].buffer.clone() else {
            return false;
        };
        let comps: Vec<DynComponent> = self.tabs[i]
            .dyn_fields
            .iter()
            .map(|f| f.component)
            .collect();
        let rest_untyped = self.tabs[i].dyn_fields[1..]
            .iter()
            .all(|f| f.buffer.is_none());
        match (comps.as_slice(), active) {
            ([DynComponent::Distance, DynComponent::Angle], 0) => {
                self.tabs[i].dyn_active = 1;
            }
            ([DynComponent::X, DynComponent::Y], 0)
            | ([DynComponent::X, DynComponent::Y, DynComponent::Z], 0)
                if rest_untyped =>
            {
                let mut distance = DynFieldEntry::new(DynComponent::Distance);
                distance.buffer = Some(typed);
                self.tabs[i].dyn_fields = vec![distance, DynFieldEntry::new(DynComponent::Angle)];
                self.tabs[i].dyn_active = 1;
            }
            _ => return false,
        }
        self.dyn_ui.dyn_user_reshaped = true;
        true
    }

    /// DYNPIVIS 0: a pointer input tooltip stays hidden until a coordinate is
    /// typed. Pointer input is a coordinate set, or the polar pair standing
    /// in for dimension input when that is off.
    pub(in crate::app) fn dyn_pointer_tooltip_hidden(&self, i: usize) -> bool {
        use crate::app::tab_document::DynComponent;
        let fields = &self.tabs[i].dyn_fields;
        if !self.prefs.dyn_pointer_on_type
            || fields.is_empty()
            || fields.iter().any(|field| field.buffer.is_some())
        {
            return false;
        }
        let comps: Vec<DynComponent> = fields.iter().map(|field| field.component).collect();
        comps
            .iter()
            .all(|c| matches!(c, DynComponent::X | DynComponent::Y | DynComponent::Z))
            || (!self.dyn_dimension_input()
                && comps == [DynComponent::Distance, DynComponent::Angle])
    }

    /// Whether the current dynamic field set represents a point coordinate
    /// that can be switched with `@` / `#`.
    pub(in crate::app) fn dyn_has_coordinate_fields(&self, i: usize) -> bool {
        use crate::app::tab_document::DynComponent;
        let comps: Vec<DynComponent> = self.tabs[i]
            .dyn_fields
            .iter()
            .map(|field| field.component)
            .collect();
        comps.iter().any(|component| {
            matches!(
                component,
                DynComponent::X | DynComponent::Y | DynComponent::Z
            )
        }) || comps == [DynComponent::Distance, DynComponent::Angle]
            || self.grip_dimensions_shown(i)
    }

    /// Switch the current dynamic point entry between relative (`@`) and
    /// absolute (`#`) UCS coordinates. Polar fields become cartesian because
    /// the selected mode applies to coordinate components, not distance/angle.
    pub(in crate::app) fn dyn_set_coordinate_mode(&mut self, absolute: bool) {
        use crate::app::tab_document::{DynComponent, DynFieldEntry};
        let i = self.active_tab;
        self.dyn_ui.dyn_coord_absolute = absolute;

        let comps: Vec<DynComponent> = self.tabs[i]
            .dyn_fields
            .iter()
            .map(|field| field.component)
            .collect();
        if matches!(
            comps.as_slice(),
            [DynComponent::Distance, DynComponent::Angle]
        ) {
            let first_buffer = self.tabs[i].dyn_fields[0].buffer.clone();
            let mut x = DynFieldEntry::new(DynComponent::X);
            x.buffer = first_buffer;
            self.tabs[i].dyn_fields = vec![x, DynFieldEntry::new(DynComponent::Y)];
            self.tabs[i].dyn_active = usize::from(self.tabs[i].dyn_fields[0].locked());
        }

        self.dyn_ui.dyn_user_reshaped = true;
        self.sync_dyn_fields();
    }

    /// If dynamic input has at least one locked (typed) field, resolve the
    /// implied point, feed it to the active command as a point pick, reset
    /// the field buffers, and return the resulting task. Returns `None`
    /// when there is nothing typed, so the caller falls back to its normal
    /// Enter handling.
    /// Give a bare typed angle the sign of the cursor's side relative to the
    /// step's reference direction, so a commit-as-text angle rotates/sweeps the
    /// way the cursor is dragging. Only applies to steps with an `Angle` field;
    /// an explicit `+`/`-` is left untouched. Returns the (possibly re-signed)
    /// text to feed `on_text_input`.
    pub(in crate::app) fn dyn_sign_angle_text(&self, i: usize, text: String) -> String {
        let has_angle = self.tabs[i]
            .dyn_fields
            .iter()
            .any(|f| f.role == crate::command::DynRole::Angle);
        let t = text.trim();
        if !has_angle || t.is_empty() || t.starts_with('-') || t.starts_with('+') {
            return text;
        }
        // Any angle the box reads, unit text too (`45d30'` reaches here as
        // typed, since the early step leaves unit text to the reader).
        // A bearing (`N45dE`) or a function (`sin(30)`) carries its own
        // direction and takes no sign in front.
        if t.starts_with(|c: char| c.is_ascii_alphabetic())
            || crate::entities::common::parse_angle(t).is_none()
        {
            return text;
        }
        let anchor = self.tabs[i]
            .dyn_anchor
            .or(self.point_input.last_point)
            .unwrap_or(glam::DVec3::ZERO);
        let cur = self.tabs[i].last_cursor_world;
        let a_cur = (cur.y - anchor.y).atan2(cur.x - anchor.x);
        let a_ref = self.tabs[i]
            .dyn_ref
            .map(|r| (r.y - anchor.y).atan2(r.x - anchor.x))
            .unwrap_or(0.0);
        let mut d = a_cur - a_ref;
        while d > std::f64::consts::PI {
            d -= std::f64::consts::TAU;
        }
        while d <= -std::f64::consts::PI {
            d += std::f64::consts::TAU;
        }
        if d < 0.0 {
            // A sum (`30d+15d`) is signed as a whole; a single value stays
            // bare for the steps that read it with `parse::<f64>`.
            if t.contains(['+', '-', '*', '/', '^']) {
                format!("-({t})")
            } else {
                format!("-{t}")
            }
        } else {
            text
        }
    }

    pub(in crate::app) fn try_dyn_commit(&mut self) -> Option<Task<Message>> {
        let i = self.active_tab;
        let typed = self.tabs[i].dyn_fields.iter().any(|f| f.locked());
        // `@` with no values after it is the last point itself.
        let last_point_alone = !typed && self.dyn_ui.dyn_at_typed;
        if !self.prefs.dyn_input
            || self.tabs[i].active_cmd.is_none()
            || self.tabs[i].dyn_fields.is_empty()
            || !(typed || last_point_alone)
        {
            return None;
        }
        // A step whose own answer is a number takes one typed alone into the
        // first box as that; a second value, `@`, `#` or a typed `<angle`
        // makes it a point.
        let number_alone = self.keys.angle_override.is_none()
            && !self.dyn_ui.dyn_user_reshaped
            && !self.dyn_ui.dyn_coord_wcs
            && self.dyn_ui.dyn_coord_absolute == self.prefs.dyn_pointer_absolute
            && self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|c| c.point_step_reads_number())
            && self.tabs[i]
                .dyn_fields
                .iter()
                .enumerate()
                .all(|(n, f)| f.buffer.is_some() == (n == 0));
        // OTRACK and Extension both allow a typed scalar to act as a
        // distance measured along the active reference ray, unless the box
        // shown asks for a width on its own.
        let roles: Vec<_> = self.tabs[i].dyn_fields.iter().map(|f| f.role).collect();
        let asks_for_width = roles[0] == crate::command::DynRole::Width
            && !roles.contains(&crate::command::DynRole::Height);
        if let Some((base, dir)) = self
            .active_distance_ray(i)
            .filter(|_| !asks_for_width && !number_alone)
        {
            // A point step that also takes keywords (RECT's first corner,
            // PLINE) still reads the scalar as a distance along the ray, as
            // the Distance box shown for it promises (#4832).
            let wants_text = self.tabs[i]
                .active_cmd
                .as_ref()
                .map(|c| c.input_kind().wants_text() && !c.point_step_accepts_keywords())
                .unwrap_or(false);
            if !wants_text {
                if let Some(text) = self.tabs[i]
                    .dyn_fields
                    .iter()
                    .find_map(|f| f.buffer.clone())
                {
                    if let Some(dist) = eval_dynamic_length(&text) {
                        let pt = base + dir * dist;
                        if !self.command_point_allowed(i, pt) {
                            return Some(Task::none());
                        }
                        self.point_input.last_point = Some(pt);
                        for f in self.tabs[i].dyn_fields.iter_mut() {
                            f.buffer = None;
                        }
                        self.tabs[i].dyn_active = 0;
                        self.dyn_ui.dyn_user_reshaped = false;
                        self.dyn_ui.dyn_coord_absolute = self.prefs.dyn_pointer_absolute;
                        self.dyn_ui.dyn_coord_wcs = false;
                        self.dyn_ui.dyn_at_typed = false;
                        self.sync_dyn_fields();
                        self.reset_tracking_after_point();
                        self.snapper.clear_override();
                        self.snapper.remember_distance_reference(dir);
                        self.push_ucs_to_cmd(i);
                        let result = self.tabs[i].active_cmd.as_mut().map(|c| c.on_point(pt));
                        let task = result.map(|r| self.apply_cmd_result(r))?;
                        self.cursor_back_from_typed_point(i);
                        self.refresh_active_cmd_preview(i);
                        return Some(task);
                    }
                }
            }
        }
        // A text-input step reads its single box as a string and commits via
        // `on_text_input` (a count, radius, distance) rather than resolving a
        // point. Only the typed buffer matters here — a mouse-driven live
        // value commits through the viewport click, not Enter.
        // A point-with-keywords step (PLINE) commits a typed distance/angle as
        // a point, not as text, so it is excluded here.
        let wants_text = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| {
                (c.input_kind().wants_text() && !c.point_step_accepts_keywords())
                    || c.dynamic_input().is_some_and(|c| c.dyn_commit_as_text())
            })
            .unwrap_or(false);
        if (wants_text && !last_point_alone) || number_alone {
            return Some(self.commit_dyn_text(i, number_alone));
        }
        let pt = if last_point_alone {
            self.relative_input_base(i)?
        } else {
            self.dyn_resolve_point()?
        };
        if !self.command_point_allowed(i, pt) {
            return Some(Task::none());
        }
        self.point_input.last_point = Some(pt);
        self.dyn_ui.dyn_user_reshaped = false;
        self.dyn_ui.dyn_coord_absolute = self.prefs.dyn_pointer_absolute;
        self.dyn_ui.dyn_coord_wcs = false;
        self.dyn_ui.dyn_at_typed = false;
        self.sync_dyn_fields();
        self.reset_tracking_after_point();
        self.snapper.clear_override();
        self.push_ucs_to_cmd(i);
        let result = self.tabs[i].active_cmd.as_mut().map(|c| c.on_point(pt));
        for f in self.tabs[i].dyn_fields.iter_mut() {
            f.buffer = None;
        }
        self.tabs[i].dyn_active = 0;
        let task = result.map(|r| self.apply_cmd_result(r))?;
        // Match the command-line path: refresh the rubber-band preview
        // so the next segment immediately starts from the new
        // last_point even though no mouse-move fires after a typed
        // coordinate. See #32.
        self.cursor_back_from_typed_point(i);
        self.refresh_active_cmd_preview(i);
        Some(task)
    }

    /// Gives the typed box to a step that reads text or a number.
    fn commit_dyn_text(&mut self, i: usize, number_alone: bool) -> Task<Message> {
        let text = self.tabs[i]
            .dyn_fields
            .iter()
            .find_map(|f| f.buffer.clone())
            .unwrap_or_default();
        // As at the command line, the step's reader evaluates the text.
        let text = text.trim().to_string();
        // Shared rule: a bare angle typed into a commit-as-text step takes
        // the sign of the cursor's side relative to the reference, so the
        // committed direction matches the drag (the box shows magnitude
        // only). Commands receive an already-signed string.
        let auto_sign = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|command| command.dynamic_input().is_none_or(|c| c.dyn_auto_sign_angle()))
            .unwrap_or(true);
        let text = if auto_sign && !number_alone {
            self.dyn_sign_angle_text(i, text)
        } else {
            text
        };
        let result = self.tabs[i]
            .active_cmd
            .as_mut()
            .and_then(|c| c.on_text_input(&text));
        for f in self.tabs[i].dyn_fields.iter_mut() {
            f.buffer = None;
        }
        self.tabs[i].dyn_active = 0;
        self.sync_dyn_fields();
        let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
        if let Some(p) = prompt {
            self.command_line.push_info(&p);
        }
        self.refresh_active_cmd_preview(i);
        match result {
            Some(r) => self.apply_cmd_result(r),
            None => self.focus_cmd_input(),
        }
    }

    /// While a point is typed, the preview reads the typed point as the
    /// cursor; once it is taken, the next segment runs to the mouse again,
    /// not to the point just typed (#2456), with Ortho / Polar from the new
    /// last point as a mouse move would draw it: a further distance typed
    /// without moving the mouse keeps the drafted direction (#3519).
    fn cursor_back_from_typed_point(&mut self, i: usize) {
        if i < self.tabs.len() && self.tabs[i].dyn_fields.iter().all(|f| f.buffer.is_none()) {
            let screen = self.tabs[i].last_cursor_screen;
            self.tabs[i].last_cursor_world = self.drafted_cursor_at(i, screen);
        }
    }

    // Mutable access to the currently selected table style.

    /// Point modifiers keep their parked command's live wires and source hide-set.
    pub(in crate::app) fn point_modifier_preview(
        &mut self,
        i: usize,
        cursor: glam::DVec3,
        tangent: Option<crate::command::TangentObject>,
    ) -> Option<(Vec<crate::scene::WireModel>, Vec<document::Handle>)> {
        let tab = &mut self.tabs[i];
        let modifier = tab.active_cmd.as_ref()?;
        if !matches!(modifier.name(), "FROM" | "MTP" | "POINTFILTER" | "TRACKING") {
            return None;
        }
        tab.suspended_cmd.as_ref()?;
        // These read-only host previews inspect active_cmd. Restore the slots
        // before invoking any command hooks; no input is dispatched to the parent.
        std::mem::swap(&mut tab.active_cmd, &mut tab.suspended_cmd);
        let parameter_preview = self.block_parameter_geometry_preview(i, cursor);
        let dimension_preview = if parameter_preview.is_none() {
            self.dimension_preview_wires(i, cursor)
        } else {
            None
        };
        let tab = &mut self.tabs[i];
        std::mem::swap(&mut tab.active_cmd, &mut tab.suspended_cmd);
        let modifier = tab.active_cmd.as_mut()?;
        let parent = tab.suspended_cmd.as_mut()?;
        // Use the modifier's incoming cursor, never its base or returned point.
        let (mut wires, mut hidden) = if let Some(preview) = parameter_preview {
            tab.scene.set_command_preview_hatches(preview.hatches);
            (preview.wires, preview.hidden)
        } else if let Some(wires) = dimension_preview {
            (wires, parent.preview_extras().map_or(&[][..], |c| c.preview_hidden_handles()).to_vec())
        } else {
            let mut wires = crate::command::preview_with_tangent(&mut **parent, cursor, tangent);
            wires.extend(parent.preview_extras().map_or(vec![], |c| c.persistent_preview_wires()));
            if !parent.preview_extras().is_some_and(|c| c.preview_wires_replace_entities()) {
                let entities = parent.preview_extras_mut().map_or(Vec::new(), |c| c.preview_entities(&tab.scene.session.document, cursor));
                wires.extend(tab.scene.wires_for_entities(&entities));
            }
            (wires, parent.preview_extras().map_or(&[][..], |c| c.preview_hidden_handles()).to_vec())
        };
        hidden.extend_from_slice(modifier.preview_extras().map_or(&[][..], |c| c.preview_hidden_handles()));
        // Draw construction guides after the parent's ghosts and rubber band.
        wires.extend(crate::command::preview_with_tangent(&mut **modifier, cursor, tangent));
        Some((wires, hidden))
    }

    /// Re-run the active command's preview hook against the current
    /// cursor world position. Keyboard-driven point commits (typed
    /// coordinates in the command line or dynamic input) don't fire a
    /// mouse-move event, so without this the rubber-band preview keeps
    /// dangling from the previous `last_point` until the user actually
    /// moves the mouse. See #32.
    pub(in crate::app) fn refresh_active_cmd_preview(&mut self, i: usize) {
        self.refresh_command_point_pick_context(i);
        let perf_preview = crate::perf::enabled();
        let preview_started = perf_preview.then(Instant::now);
        if self.tabs[i].active_cmd.is_none() {
            return;
        }
        // Re-resolve through the locked dyn fields first so a freshly typed
        // value reshapes the preview immediately, without waiting for the
        // next mouse move (#356). Idempotent for the polar/cartesian arms, so
        // feeding the already-resolved cursor back in is stable.
        if self.tabs[i].dyn_fields.iter().any(|f| f.buffer.is_some()) {
            if let Some(r) = self.dyn_resolve_point() {
                self.tabs[i].last_cursor_world = r;
            }
        }
        let cur = self.tabs[i].last_cursor_world;
        let compute_started = perf_preview.then(Instant::now);
        let tab = &mut self.tabs[i];
        // Selection-hover previews are maintained by the viewport move path.
        // A generic command refresh (for example SnapDwellTick) has no hovered
        // entity and would replace MATCHPROP's persistent source glow with an
        // empty rubber-band. Preserve the current overlay; seed the source glow
        // only if phase 2 began before any move had produced one.
        let selection_hover_preview = tab
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.selection_options().is_some_and(|c| c.selection_hover_preview_enabled()));
        if selection_hover_preview {
            if tab.scene.previews.preview_wires.is_empty() {
                if let Some(preview) = tab
                    .active_cmd
                    .as_ref()
                    .and_then(|command| command.selection_options().and_then(|c| c.selection_hover_preview(&tab.scene, None)))
                {
                    tab.scene.set_command_preview_hidden(&preview.hidden);
                    tab.scene.set_command_preview_hatches(preview.hatches);
                    tab.scene.set_preview_wires(preview.wires);
                }
            }
            return;
        }
        let parameter_preview = self.block_parameter_geometry_preview(i, cur);
        let mut parameter_hidden = None;
        let mut previews = if let Some((wires, hidden)) = self.point_modifier_preview(i, cur, None)
        {
            parameter_hidden = Some(hidden);
            wires
        } else if let Some(preview) = parameter_preview {
            self.tabs[i]
                .scene
                .set_command_preview_hatches(preview.hatches);
            parameter_hidden = Some(preview.hidden);
            preview.wires
        } else if let Some(wires) = self.dimension_preview_wires(i, cur) {
            wires
        } else if self.tabs[i].scene.session.document.header.drag_mode == 0 {
            // DRAGMODE 0: nothing is dragged, only the rubber band from the
            // last point follows the cursor (#5051). What a command keeps
            // highlighted is not dragged.
            let kept = self.tabs[i]
                .active_cmd
                .as_ref()
                .and_then(|command| command.preview_extras())
                .map_or(vec![], |c| c.persistent_preview_wires());
            self.point_input
                .last_point
                .map(|base| {
                    crate::scene::WireModel::solid_f64(
                        "__drag_band__".into(),
                        vec![base.to_array(), cur.to_array()],
                        [0.8, 0.8, 0.8, 0.8],
                        false,
                    )
                })
                .into_iter()
                .chain(kept)
                .collect()
        } else {
            let tab = &mut self.tabs[i];
            tab.active_cmd
                .as_mut()
                .map(|c| {
                    if let Some(world_per_pixel) = tab.scene.world_per_pixel() {
                        if let Some(c) = c.pointer_path_mut() { c.set_world_per_pixel(f64::from(world_per_pixel)) }
                    }
                    let mut wires = c.on_preview_wires(cur);
                    wires.extend(c.preview_extras().map_or(vec![], |c| c.persistent_preview_wires()));
                    if !c.preview_extras().is_some_and(|c| c.preview_wires_replace_entities()) {
                        let entities = c.preview_extras_mut().map_or(Vec::new(), |c| c.preview_entities(&tab.scene.session.document, cur));
                        wires.extend(tab.scene.wires_for_entities(&entities));
                    }
                    wires
                })
                .unwrap_or_default()
        };
        if self.prefs.polar {
            if let Some(guide) = self.point_input.last_point.and_then(|base| {
                crate::app::helpers::polar_guide(
                    base,
                    cur,
                    self.prefs.polar_increment_deg,
                    self.polar_start(i).unwrap_or(0.0),
                    &self.tabs[i].ucs_xform(),
                )
            }) {
                previews.push(guide);
            }
        }
        self.tint_creation_preview(i, &mut previews);
        let preview_count = previews.len();
        let compute_ms = crate::perf::elapsed_ms(compute_started);
        let preview_hidden = parameter_hidden.unwrap_or_else(|| {
            self.tabs[i]
                .active_cmd
                .as_ref()
                .map(|command| command.preview_extras().map_or(&[][..], |c| c.preview_hidden_handles()).to_vec())
                .unwrap_or_default()
        });
        self.tabs[i]
            .scene
            .set_command_preview_hidden(&preview_hidden);
        self.tabs[i].scene.set_preview_wires(previews);
        let total_ms = crate::perf::elapsed_ms(preview_started);
        if total_ms >= 1.0 || compute_ms >= 1.0 {
            crate::perf_record!(
                "[perf] command-preview total={total_ms:.2}ms compute={compute_ms:.2}ms wires={preview_count}",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::eval_dynamic_angle;
    use crate::app::OpenCADStudio;
    use crate::command::{CadCommand, CmdResult, FromPointCommand};
    use crate::entities::common::{set_unit_context, unit_context};
    use crate::scene::WireModel;
    use glam::DVec3;

    /// #2796: tracking straight up, a typed distance goes along +Z, not
    /// off into the plane in whatever direction the cursor's noise points.
    #[test]
    fn a_typed_distance_tracking_along_z_goes_along_z() {
        use crate::app::tab_document::{DynComponent, DynFieldEntry};
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.point_input.last_point = Some(DVec3::new(1.0, 2.0, 3.0));
        app.tabs[i].last_cursor_world = DVec3::new(1.0, 2.0, 13.0);
        for comps in [
            vec![DynComponent::Distance, DynComponent::Angle],
            vec![DynComponent::Distance],
        ] {
            app.tabs[i].dyn_fields = comps.into_iter().map(DynFieldEntry::new).collect();
            app.tabs[i].dyn_fields[0].buffer = Some("5".into());
            assert_eq!(app.dyn_resolve_point(), Some(DVec3::new(1.0, 2.0, 8.0)));
        }
    }

    /// #3641: in the tooltip a second point's `x,y` is relative, and a
    /// leading `*` makes it absolute (world) instead.
    #[test]
    fn a_typed_star_makes_the_tooltip_point_absolute() {
        use crate::app::Message;
        use crate::command::StepInput;
        for (typed, end) in [
            ("5,7", DVec3::new(15.0, 17.0, 0.0)),
            ("*5,7", DVec3::new(5.0, 7.0, 0.0)),
        ] {
            let mut app = OpenCADStudio::new_for_test();
            let _ = app.automation_op(r#"{"op":"new"}"#);
            app.prefs.dyn_input = true;
            let i = app.active_tab;
            let _ = app.run_command_line("LINE");
            let _ = app.feed_command(StepInput::Point(DVec3::new(10.0, 10.0, 0.0)));
            app.point_input.last_point = Some(DVec3::new(10.0, 10.0, 0.0));
            app.tabs[i].last_cursor_world = DVec3::new(30.0, 10.0, 0.0);
            app.sync_dyn_fields();
            for c in typed.chars() {
                let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::AppendChar(c.to_string())));
            }
            let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
            let line = app.tabs[i]
                .scene
                .session.document
                .entities()
                .find_map(|e| match e {
                    document::EntityType::Line(l) => Some(l.end),
                    _ => None,
                })
                .expect("a line");
            assert_eq!(DVec3::new(line.x, line.y, line.z), end, "{typed}");
        }
    }

    #[test]
    fn point_modifiers_keep_move_and_line_previews_at_the_incoming_cursor() {
        for moving in [false, true] {
            for from in [false, true] {
                let mut app = OpenCADStudio::new_for_test();
                let _ = app.automation_op(r#"{"op":"new"}"#);
                let i = app.active_tab;
                let source = WireModel::solid_f64(
                    "source".into(),
                    vec![[1.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
                    WireModel::WHITE,
                    false,
                );
                let mut parent: Box<dyn CadCommand> = if moving {
                    Box::new(crate::modules::draw::modify::translate::MoveCommand::new(
                        vec![],
                        vec![source],
                    ))
                } else {
                    Box::new(crate::modules::draw::draw::line::LineCommand::new())
                };
                parent.on_point(DVec3::ZERO);
                app.tabs[i].active_cmd = Some(parent);
                if from {
                    app.start_from_modifier(i);
                } else {
                    app.start_mtp_modifier(i);
                }
                for second_step in [false, true] {
                    if second_step {
                        app.tabs[i]
                            .active_cmd
                            .as_mut()
                            .unwrap()
                            .on_point(DVec3::new(3.0, 7.0, 0.0));
                    }
                    for cursor in [DVec3::new(10.0, 20.0, 0.0), DVec3::new(40.0, 50.0, 0.0)] {
                        let expected = app.tabs[i]
                            .suspended_cmd
                            .as_mut()
                            .unwrap()
                            .on_preview_wires(cursor);
                        app.tabs[i].last_cursor_world = cursor;
                        app.refresh_active_cmd_preview(i);
                        let actual = &app.tabs[i].scene.previews.preview_wires;
                        assert!(actual.len() >= expected.len());
                        for (wire, expected) in actual.iter().zip(&expected) {
                            assert_eq!(wire.points, expected.points);
                            assert_eq!(wire.color, expected.color);
                        }
                        assert!(!expected.is_empty());
                        assert_eq!(
                            actual.len(),
                            expected.len()
                                + if second_step {
                                    if from {
                                        1
                                    } else {
                                        2
                                    }
                                } else {
                                    0
                                }
                        );
                        if from && second_step {
                            let guide = actual.last().unwrap();
                            assert_eq!(guide.name, "from_guide");
                            assert!(guide.pattern_length() > 0.0 && guide.pattern()[1] < 0.0);
                        }
                    }
                }
            }
        }
    }

    /// While a point filter asks for its two points, LINE's rubber band
    /// still follows the cursor.
    #[test]
    fn point_filter_keeps_the_line_preview_at_the_cursor() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut line: Box<dyn CadCommand> =
            Box::new(crate::modules::draw::draw::line::LineCommand::new());
        line.on_point(DVec3::new(2.0, 3.0, 0.0));
        app.tabs[i].active_cmd = Some(line);
        app.start_point_filter_modifier(i, crate::command::PointFilter::parse(".X").unwrap());
        for first_point_given in [false, true] {
            if first_point_given {
                app.tabs[i]
                    .active_cmd
                    .as_mut()
                    .unwrap()
                    .on_point(DVec3::new(30.0, 7.0, 0.0));
            }
            for cursor in [DVec3::new(10.0, 20.0, 0.0), DVec3::new(40.0, 50.0, 0.0)] {
                let expected = app.tabs[i]
                    .suspended_cmd
                    .as_mut()
                    .unwrap()
                    .on_preview_wires(cursor);
                assert!(!expected.is_empty());
                app.tabs[i].last_cursor_world = cursor;
                app.refresh_active_cmd_preview(i);
                let actual = &app.tabs[i].scene.previews.preview_wires;
                assert_eq!(actual.len(), expected.len());
                for (wire, expected) in actual.iter().zip(&expected) {
                    assert_eq!(wire.points, expected.points);
                }
            }
        }
    }

    #[test]
    fn point_modifier_preserves_stationary_ghost_persistence_and_hidden_sources() {
        struct Parent {
            hidden: [document::Handle; 1],
        }
        impl CadCommand for Parent {
            fn name(&self) -> &'static str {
                "test_parent"
            }
            fn prompt(&self) -> String {
                String::new()
            }
            fn on_point(&mut self, _: DVec3) -> CmdResult {
                CmdResult::NeedPoint
            }
            fn on_enter(&mut self) -> CmdResult {
                CmdResult::Cancel
            }

            fn preview_extras(&self) -> Option<&dyn crate::command::PreviewExtras> {
                Some(self)
            }

            fn preview_extras_mut(&mut self) -> Option<&mut dyn crate::command::PreviewExtras> {
                Some(self)
            }
        }

        impl crate::command::PreviewExtras for Parent {
            fn preview_hidden_handles(&self) -> &[document::Handle] {
                &self.hidden
            }
            fn persistent_preview_wires(&self) -> Vec<WireModel> {
                vec![WireModel::solid_f64(
                    "shadow".into(),
                    vec![[0.0; 3], [1.0; 3]],
                    [0.67, 0.79, 0.84, 0.38],
                    false,
                )]
            }
            fn preview_entities(
                &mut self,
                _: &document::Document,
                pt: DVec3,
            ) -> Vec<document::EntityType> {
                vec![document::EntityType::Line(document::Line::from_points(
                    document::types::Vector3::ZERO,
                    document::types::Vector3::new(pt.x, pt.y, pt.z),
                ))]
            }
        }
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].suspended_cmd = Some(Box::new(Parent {
            hidden: [document::Handle::new(123)],
        }));
        app.tabs[i].active_cmd = Some(Box::new(FromPointCommand::new(None)));
        app.tabs[i].last_cursor_world = DVec3::new(10.0, 20.0, 0.0);
        let (_, hidden) = app
            .point_modifier_preview(i, DVec3::new(10.0, 20.0, 0.0), None)
            .unwrap();
        assert_eq!(hidden, vec![document::Handle::new(123)]);
        app.refresh_active_cmd_preview(i);
        let scene = &app.tabs[i].scene;
        assert_eq!(scene.previews.preview_wires.len(), 2);
        assert_eq!(scene.previews.preview_wires[0].name, "shadow");
        assert_eq!(scene.previews.preview_wires[0].color, [0.67, 0.79, 0.84, 0.38]);
    }

    /// What follows the cursor is the dimension the constraint
    /// gets, and it stays while the value is asked.
    #[test]
    fn a_dimensional_constraint_is_shown_while_it_is_placed() {
        use crate::command::StepInput;
        use crate::scene::parametric_constraints::ParametricRef;
        use document::entities::{Circle, Line};
        use document::EntityType;
        let shown = |entity: &EntityType| {
            let EntityType::Dimension(dimension) = entity else {
                panic!("{entity:?}")
            };
            let base = dimension.base();
            (
                base.text.clone(),
                // Rounded: the constraint solver works the point out again.
                [base.definition_point.x, base.definition_point.y].map(|c| format!("{c:.6}")),
                crate::entities::dim_override::pairs(&base.common.extended_data)
                    .into_iter()
                    .map(|pair| format!("{pair:?}"))
                    .collect::<std::collections::BTreeSet<_>>(),
            )
        };
        for (command, text) in [
            ("DCLINEAR", "d1=50"),
            ("DCHORIZONTAL", "d1=100"),
            ("DCALIGNED", "d1=111.8034"),
            ("DCANGULAR", "ang1=90"),
            ("DCRADIUS", "rad1=20"),
            ("DCDIAMETER", "dia1=40"),
        ] {
            let mut app = OpenCADStudio::new_for_test();
            let _ = app.automation_op(r#"{"op":"new"}"#);
            let i = app.active_tab;
            let scene = &mut app.tabs[i].scene;
            scene.set_render_pixel_scale(1000.0, 800.0);
            let circle = scene.add_entity(EntityType::Circle(Circle::from_coords(
                300.0, 0.0, 0.0, 20.0,
            )));
            let line = scene.add_entity(EntityType::Line(Line::from_coords(
                0.0, 0.0, 0.0, 100.0, 50.0, 0.0,
            )));
            let across = scene.add_entity(EntityType::Line(Line::from_coords(
                0.0, 0.0, 0.0, -50.0, 100.0, 0.0,
            )));
            let _ = app.run_command_line(command);
            let mut at = DVec3::new(140.0, 25.0, 0.0);
            let acquire = |app: &mut OpenCADStudio, handle, marker, point| {
                let active = app.tabs[i].active_cmd.as_mut().unwrap();
                active
                    .constraint_pick_mut()
                    .unwrap()
                    .accept_constraint_point(ParametricRef::point(handle, marker), point);
            };
            match command {
                "DCANGULAR" => {
                    at = DVec3::new(20.0, 60.0, 0.0);
                    let _ = app.feed_command(StepInput::Enter);
                    acquire(&mut app, line, 0, DVec3::ZERO);
                    acquire(&mut app, line, 1, DVec3::new(100.0, 50.0, 0.0));
                    acquire(&mut app, across, 1, DVec3::new(-50.0, 100.0, 0.0));
                }
                "DCRADIUS" | "DCDIAMETER" => {
                    at = DVec3::new(330.0, 10.0, 0.0);
                    let entity = app.tabs[i]
                        .scene
                        .session
                        .document
                        .get_entity(circle)
                        .cloned();
                    let active = app.tabs[i].active_cmd.as_mut().unwrap();
                    active
                        .pick_injection_mut()
                        .unwrap()
                        .inject_picked_entity(entity.unwrap());
                    active.on_entity_pick(circle, DVec3::new(320.0, 0.0, 0.0));
                }
                _ => {
                    acquire(&mut app, line, 0, DVec3::ZERO);
                    acquire(&mut app, line, 1, DVec3::new(100.0, 50.0, 0.0));
                }
            }
            let preview = app
                .dimension_preview_entities(i, at)
                .unwrap_or_else(|| panic!("{command} shows nothing"));
            let preview = shown(&preview[0]);
            assert_eq!(preview.0, text, "{command}");
            assert!(!app.dimension_preview_wires(i, at).unwrap().is_empty());

            let _ = app.feed_command(StepInput::Point(at));
            let elsewhere = at + DVec3::new(9.0, 9.0, 0.0);
            let waiting = app.dimension_preview_entities(i, elsewhere).unwrap();
            assert_eq!(shown(&waiting[0]), preview, "{command}");

            let _ = app.feed_command(StepInput::Enter);
            assert!(app.tabs[i].active_cmd.is_none(), "{command}");
            let made: Vec<_> = app.tabs[i]
                .scene
                .session
                .document
                .entities()
                .filter(|entity| matches!(entity, EntityType::Dimension(_)))
                .collect();
            assert_eq!(shown(made[0]), preview, "{command}");
        }
    }

    const DIMENSIONAL_CONSTRAINTS: [&str; 6] = [
        "DCLINEAR",
        "DCHORIZONTAL",
        "DCALIGNED",
        "DCANGULAR",
        "DCRADIUS",
        "DCDIAMETER",
    ];

    /// A drawing with a circle and two lines from the origin for the
    /// dimensional constraint tests: (app, tab, [circle, line, across]).
    fn constraint_drawing() -> (OpenCADStudio, usize, [document::Handle; 3]) {
        use document::entities::{Circle, Line};
        use document::EntityType;
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        scene.set_render_pixel_scale(1000.0, 800.0);
        let circle = scene.add_entity(EntityType::Circle(Circle::from_coords(
            300.0, 0.0, 0.0, 20.0,
        )));
        let line = scene.add_entity(EntityType::Line(Line::from_coords(
            0.0, 0.0, 0.0, 100.0, 50.0, 0.0,
        )));
        let across = scene.add_entity(EntityType::Line(Line::from_coords(
            0.0, 0.0, 0.0, -50.0, 100.0, 0.0,
        )));
        (app, i, [circle, line, across])
    }

    /// Starts `command` and gives it its points or object, up to the
    /// dimension line location; returns a location for it.
    fn constraint_up_to_location(
        app: &mut OpenCADStudio,
        i: usize,
        command: &str,
        [circle, line, across]: [document::Handle; 3],
    ) -> DVec3 {
        use crate::command::StepInput;
        use crate::scene::parametric_constraints::ParametricRef;
        let acquire = |app: &mut OpenCADStudio, handle, marker, point| {
            let active = app.tabs[i].active_cmd.as_mut().unwrap();
            active
                .constraint_pick_mut()
                .unwrap()
                .accept_constraint_point(ParametricRef::point(handle, marker), point);
        };
        let _ = app.run_command_line(command);
        match command {
            "DCANGULAR" => {
                let _ = app.feed_command(StepInput::Enter);
                acquire(app, line, 0, DVec3::ZERO);
                acquire(app, line, 1, DVec3::new(100.0, 50.0, 0.0));
                acquire(app, across, 1, DVec3::new(-50.0, 100.0, 0.0));
                DVec3::new(20.0, 60.0, 0.0)
            }
            "DCRADIUS" | "DCDIAMETER" => {
                let entity = app.tabs[i]
                    .scene
                    .session
                    .document
                    .get_entity(circle)
                    .cloned();
                let active = app.tabs[i].active_cmd.as_mut().unwrap();
                active
                    .pick_injection_mut()
                    .unwrap()
                    .inject_picked_entity(entity.unwrap());
                active.on_entity_pick(circle, DVec3::new(320.0, 0.0, 0.0));
                DVec3::new(330.0, 10.0, 0.0)
            }
            _ => {
                acquire(app, line, 0, DVec3::ZERO);
                acquire(app, line, 1, DVec3::new(100.0, 50.0, 0.0));
                DVec3::new(140.0, 25.0, 0.0)
            }
        }
    }

    fn dimensions_in(app: &OpenCADStudio, i: usize) -> usize {
        app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter(|entity| matches!(entity, document::EntityType::Dimension(_)))
            .count()
    }

    /// The dimension that followed the cursor goes when the constraint is
    /// made, and when the same constraint is refused as already there:
    /// otherwise it stays on screen beside the real one.
    #[test]
    fn a_placed_dimensional_constraint_leaves_no_preview() {
        use crate::command::StepInput;
        for command in DIMENSIONAL_CONSTRAINTS {
            let (mut app, i, objects) = constraint_drawing();
            // The second time the same constraint is refused.
            for outcome in ["made", "refused"] {
                let at = constraint_up_to_location(&mut app, i, command, objects);
                let _ = app.feed_command(StepInput::Point(at));
                app.tabs[i].last_cursor_world = at;
                app.refresh_active_cmd_preview(i);
                let previews = &app.tabs[i].scene.previews;
                assert!(!previews.preview_wires.is_empty(), "{command} {outcome}");

                let _ = app.feed_command(StepInput::Enter);
                assert!(app.tabs[i].active_cmd.is_none(), "{command} {outcome}");
                let previews = &app.tabs[i].scene.previews;
                assert!(previews.preview_wires.is_empty(), "{command} {outcome}");
                assert!(previews.preview_text.is_empty(), "{command} {outcome}");
                assert_eq!(dimensions_in(&app, i), 1, "{command} {outcome}");
            }
        }
    }

    /// Once the dimension is placed, its value is asked like a normal
    /// dimension's text: no distance and angle boxes from the placing click
    /// (typed digits go to the value), and a click takes the value shown.
    #[test]
    fn a_placed_dimensional_constraint_asks_only_its_value() {
        use crate::command::StepInput;
        for command in DIMENSIONAL_CONSTRAINTS {
            let (mut app, i, objects) = constraint_drawing();
            app.prefs.dyn_input = true;
            let at = constraint_up_to_location(&mut app, i, command, objects);
            let _ = app.feed_command(StepInput::Point(at));
            app.point_input.last_point = Some(at);
            app.sync_dyn_fields();
            assert!(app.tabs[i].dyn_fields.is_empty(), "{command}");
            assert!(app.tabs[i].active_cmd.is_some(), "{command}");

            let _ = app.feed_command(StepInput::Point(at + DVec3::new(40.0, -30.0, 0.0)));
            assert!(app.tabs[i].active_cmd.is_none(), "{command}");
            assert_eq!(dimensions_in(&app, i), 1, "{command}");
        }
    }

    #[test]
    fn from_keeps_the_hosts_styled_dimension_preview() {
        use crate::command::StepInput;
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let _ = app.run_command_line("DIMLINEAR");
        let _ = app.feed_command(StepInput::Point(DVec3::ZERO));
        let _ = app.feed_command(StepInput::Point(DVec3::new(10.0, 0.0, 0.0)));
        app.tabs[i].last_cursor_world = DVec3::new(10.0, 20.0, 0.0);
        let expected = app
            .dimension_preview_wires(i, app.tabs[i].last_cursor_world)
            .unwrap();
        assert!(!expected.is_empty());
        app.start_from_modifier(i);
        let actual = &app.tabs[i].scene.previews.preview_wires;
        assert_eq!(actual.len(), expected.len());
        for (wire, expected) in actual.iter().zip(&expected) {
            // NaN points are polyline breaks; compare them by bits.
            let bits = |points: &[[f32; 3]]| -> Vec<[u32; 3]> {
                points.iter().map(|p| p.map(f32::to_bits)).collect()
            };
            assert_eq!(bits(&wire.points), bits(&expected.points));
        }
    }

    #[test]
    fn from_keeps_stretchs_existing_pale_stationary_shadow() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let handle =
            app.tabs[i]
                .scene
                .add_entity(document::EntityType::Line(document::Line::from_points(
                    document::types::Vector3::ZERO,
                    document::types::Vector3::new(2.0, 0.0, 0.0),
                )));
        let source = app.tabs[i].scene.wire_models_for(&[handle]);
        let mut parent = crate::modules::draw::modify::stretch::StretchCommand::preselected(
            vec![handle],
            source,
            (DVec3::splat(-1.0), DVec3::splat(3.0)),
        );
        parent.on_point(DVec3::ZERO);
        app.tabs[i].active_cmd = Some(Box::new(parent));
        app.start_from_modifier(i);
        let (wires, hidden) = app
            .point_modifier_preview(i, DVec3::new(10.0, 20.0, 0.0), None)
            .unwrap();
        assert_eq!(hidden, vec![handle]);
        assert!(!wires.is_empty());
        app.tabs[i].last_cursor_world = DVec3::new(10.0, 20.0, 0.0);
        app.refresh_active_cmd_preview(i);
        let shadow = app.tabs[i]
            .scene
            .previews.preview_wires
            .iter()
            .find(|wire| wire.reference_only)
            .unwrap();
        assert_eq!(shadow.color, [0.67, 0.79, 0.84, 0.38]);
        assert_eq!(shadow.points[0], [0.0; 3]);
        assert_eq!(shadow.points[1], [2.0, 0.0, 0.0]);
    }

    #[test]
    fn dynamic_angle_expressions_follow_drawing_units() {
        let previous = unit_context();
        let mut context = previous;

        context.aunits = 2;
        set_unit_context(context);
        assert!(
            (eval_dynamic_angle("2 * 50").unwrap() - std::f64::consts::FRAC_PI_2).abs() < 1e-12
        );

        context.aunits = 3;
        set_unit_context(context);
        assert!(
            (eval_dynamic_angle("1.5707963267948966").unwrap() - std::f64::consts::FRAC_PI_2).abs()
                < 1e-12
        );

        set_unit_context(previous);
    }
}
