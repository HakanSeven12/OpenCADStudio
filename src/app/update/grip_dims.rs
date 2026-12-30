//! The dimensions Dynamic Input shows on a hot grip (DYNDIGRIP, DYNDIVIS):
//! the straight segments that end at the grip, each with its resulting
//! length, length change, angle and angle change. An arc's grips are measured
//! in `grip_arc_dims`.

use super::dynamic::{eval_dynamic_angle, eval_dynamic_length};
use crate::app::tab_document::{DynComponent, DynFieldEntry};
use crate::app::OpenCADStudio;
use crate::command::{DynGuide, DynRole};
use crate::scene::pick::grip::{GripEdit, GripEditMode};

/// DYNDIGRIP's bits, in the order Tab steps through the dimensions. The last
/// one is for arcs only.
const GRIP_ROLES: [(u8, DynRole); 5] = [
    (2, DynRole::LengthChange),
    (1, DynRole::Distance),
    (4, DynRole::Angle),
    (8, DynRole::AngleChange),
    (16, DynRole::Radius),
];

/// The two dimensions of a pair that a typed value cannot hold at once: a
/// length and its change, an angle and its change.
fn rival(role: DynRole) -> Option<DynRole> {
    match role {
        DynRole::LengthChange => Some(DynRole::Distance),
        DynRole::Distance => Some(DynRole::LengthChange),
        DynRole::AngleChange => Some(DynRole::Angle),
        DynRole::Angle => Some(DynRole::AngleChange),
        _ => None,
    }
}

/// `angle` as the short way round, from -180° (excluded) to 180°.
pub(super) fn short_angle(angle: f64) -> f64 {
    let turned = angle.rem_euclid(std::f64::consts::TAU);
    if turned > std::f64::consts::PI {
        turned - std::f64::consts::TAU
    } else {
        turned
    }
}

/// A change with the rounding left over at the original place taken as 0.
pub(super) fn clean_zero(change: f64) -> f64 {
    if change.abs() < 1e-9 {
        0.0
    } else {
        change
    }
}

/// How far the cursor drifts from a grip, or from its segment, before it
/// says which way a typed value goes, in screen pixels.
const DRIFT_PX: f64 = 10.0;

/// A typed length change. Without a sign it goes the way the cursor changes
/// the length (`toward`), so a shorter segment needs no minus; with one it is
/// taken as typed.
pub(super) fn change_toward(text: &str, change: f64, toward: f64) -> f64 {
    if toward == 0.0 || text.trim_start().starts_with(['-', '+']) {
        change
    } else {
        change.abs().copysign(toward)
    }
}

/// Whether DYNDIVIS shows the box at `position` of a segment while the box
/// at `active` has the focus: that one alone (0), the two of its pair (1) or
/// all of them (2).
fn box_visible(visible: u8, position: usize, active: usize) -> bool {
    match visible {
        0 => position == active,
        1 => position / 2 == active / 2,
        _ => true,
    }
}

impl OpenCADStudio {
    /// The dimensions DYNDIGRIP turns on for the hot grip, in Tab order.
    fn grip_dimension_roles(&self, i: usize) -> Vec<DynRole> {
        let arc = self.grip_arc(i);
        GRIP_ROLES
            .iter()
            .filter(|(bit, _)| self.prefs.dyn_grip_dimensions & bit != 0)
            .map(|(_, role)| *role)
            .filter(|role| match &arc {
                Some(arc) => arc.shows(*role),
                None => *role != DynRole::Radius,
            })
            .collect()
    }

    /// The boxes of a hot radius grip: how much the radius or the diameter
    /// changes (DYNDIGRIP 2), then the one it gets.
    pub(super) fn grip_size_roles(&self, i: usize, size: DynRole) -> Vec<DynRole> {
        let change = self.dyn_dimension_input()
            && self.prefs.dyn_grip_dimensions & 2 != 0
            && self.grip_radius_change(i, glam::DVec3::ZERO).is_some();
        change
            .then_some(DynRole::LengthChange)
            .into_iter()
            .chain([size])
            .collect()
    }

    /// The radius a hot radius grip had when it was picked up, and how much
    /// `point` changes it.
    fn grip_radius_change(&self, i: usize, point: glam::DVec3) -> Option<(f64, f64)> {
        let grip = self.tabs[i].active_grip.as_ref()?;
        if grip.mode != GripEditMode::Radius {
            return None;
        }
        // The first move of the mouse keeps the original; until then the
        // drawing still has it.
        let original = self
            .grip_edit
            .grip_originals
            .iter()
            .find_map(|(handle, entity)| (*handle == grip.handle).then_some(entity))
            .or_else(|| self.tabs[i].scene.session.document.get_entity(grip.handle))?;
        let radius = |at| {
            crate::scene::view::dispatch::grip_menu_point_value(
                original,
                grip.grip_id,
                crate::scene::model::object::GripMenuAction::Radius,
                at,
            )
        };
        let had = radius(grip.origin_world)?;
        Some((had, radius(point).unwrap_or(had) - had))
    }

    /// `DRIFT_PX` in drawing units.
    fn grip_drift(&self, i: usize) -> f64 {
        self.tabs[i].scene.camera_world_per_pixel().unwrap_or(0.0) * DRIFT_PX
    }

    /// What the cursor changes a length by, 0 while it is still at the grip.
    pub(super) fn grip_cursor_change(&self, i: usize, change: f64) -> f64 {
        let tab = &self.tabs[i];
        let moved = tab
            .active_grip
            .as_ref()
            .map_or(0.0, |grip| grip.origin_world.distance(tab.last_cursor_world));
        if moved <= self.grip_drift(i) { 0.0 } else { clean_zero(change) }
    }

    /// The radius for a change typed at a hot radius grip, `None` when the
    /// typed value is no change.
    pub(super) fn typed_radius_change(&self, i: usize, change: f64) -> Option<f64> {
        let typed = self.tabs[i].dyn_fields.iter().find(|field| field.locked())?;
        (typed.role == DynRole::LengthChange)
            .then(|| self.grip_radius_change(i, self.tabs[i].last_cursor_world))?
            .map(|(had, by_cursor)| {
                let toward = self.grip_cursor_change(i, by_cursor);
                had + change_toward(typed.buffer.as_deref().unwrap_or_default(), change, toward)
            })
    }

    /// The hot grip, when it is one that Dynamic Input can dimension: a
    /// single one being stretched, with DYNMODE's dimension input on.
    pub(super) fn measurable_grip(&self, i: usize) -> Option<&GripEdit> {
        self.tabs[i].active_grip.as_ref().filter(|grip| {
            grip.mode == GripEditMode::Stretch
                && grip.rectangle_frame.is_none()
                && grip.targets.len() == 1
                && self.dyn_dimension_input()
        })
    }

    /// The fixed ends of the straight segments that end at the hot grip: the
    /// other end of a LINE, or the vertices before and after a polyline's.
    ///
    /// Empty for any other grip (middle grip, several hot grips, centre lines
    /// and centre marks, whose grips sit elsewhere), for a segment that
    /// leaves the UCS plane, where a length and an angle in the plane don't
    /// describe it, and when DYNMODE turns the dimensions off.
    fn grip_segments(&self, i: usize) -> Vec<glam::DVec3> {
        let Some(grip) = self.measurable_grip(i) else {
            return Vec::new();
        };
        // The grabbed point follows the cursor during the drag; the other
        // ends have not moved.
        let ends = match self.tabs[i].scene.session.document.get_entity(grip.handle) {
            Some(document::EntityType::Line(line)) if grip.grip_id <= 1 => {
                let xdata = &line.common.extended_data;
                if document::entities::CenterLineAssociation::read(xdata).is_some()
                    || document::entities::CenterMarkAssociation::read(xdata).is_some()
                {
                    return Vec::new();
                }
                let fixed = if grip.grip_id == 0 {
                    line.end
                } else {
                    line.start
                };
                vec![glam::DVec3::new(fixed.x, fixed.y, fixed.z)]
            }
            Some(document::EntityType::LwPolyline(pline)) => {
                polyline_neighbours(pline, grip.grip_id)
            }
            _ => return Vec::new(),
        };
        let xf = self.tabs[i].ucs_xform();
        ends.into_iter()
            .filter(|fixed| {
                let along = xf.vec_to_ucs(grip.origin_world - *fixed);
                let length = along.length();
                length > 1e-12 && along.z.abs() <= length * 1e-9
            })
            .collect()
    }

    /// How many segments the hot grip is dimensioned by; an arc counts as one.
    fn grip_measure_count(&self, i: usize) -> usize {
        match self.grip_arc(i) {
            Some(_) => 1,
            None => self.grip_segments(i).len(),
        }
    }

    /// Whether the boxes are the dimensions of the hot grip's segments, not
    /// the X and Y a comma turned them into.
    pub(in crate::app) fn grip_dimensions_shown(&self, i: usize) -> bool {
        let fields = &self.tabs[i].dyn_fields;
        !fields.is_empty()
            && fields
                .iter()
                .all(|field| GRIP_ROLES.iter().any(|(_, role)| *role == field.role))
            && !self.grip_dimension_roles(i).is_empty()
            && self.grip_measure_count(i) > 0
    }

    /// The segment the boxes in focus belong to: its fixed end, or the centre
    /// of an arc.
    pub(in crate::app) fn grip_dimension_anchor(&self, i: usize) -> Option<glam::DVec3> {
        if !self.grip_dimensions_shown(i) {
            return None;
        }
        if let Some(centre) = self.grip_arc_centre(i) {
            return Some(centre);
        }
        let tab = &self.tabs[i];
        let segment = tab.dyn_fields.get(tab.dyn_active)?.segment;
        self.grip_segments(i).get(segment).copied()
    }

    /// Set the boxes, the guide and the anchor for the hot grip's segments.
    /// False when it has none.
    pub(super) fn sync_grip_dimensions(&mut self, i: usize) -> bool {
        let segments = self.grip_measure_count(i);
        let roles = self.grip_dimension_roles(i);
        if segments == 0 || roles.is_empty() {
            return false;
        }
        let guide = match self.grip_arc(i) {
            Some(_) => DynGuide::ArcDim,
            None => DynGuide::PolarDim,
        };
        let wanted: Vec<(usize, DynRole)> = (0..segments)
            .flat_map(|segment| roles.iter().map(move |role| (segment, *role)))
            .collect();
        let tab = &mut self.tabs[i];
        if !tab
            .dyn_fields
            .iter()
            .map(|field| (field.segment, field.role))
            .eq(wanted.iter().copied())
        {
            tab.dyn_fields = wanted
                .into_iter()
                .map(|(segment, role)| DynFieldEntry {
                    segment,
                    ..DynFieldEntry::from_role(role)
                })
                .collect();
            tab.dyn_active = 0;
        }
        tab.dyn_guide = guide;
        tab.dyn_ref = None;
        self.tabs[i].dyn_anchor = self.grip_dimension_anchor(i);
        true
    }

    /// After Tab: the guide and the boxes move to the segment now in focus.
    pub(super) fn follow_grip_dimension_focus(&mut self, i: usize) {
        if self.grip_dimensions_shown(i) {
            self.tabs[i].dyn_anchor = self.grip_dimension_anchor(i);
            self.reproject_dyn_guide(i);
        }
    }

    /// Whether the box at `index` shows. A hot grip shows the dimensions of
    /// one segment, as many at once as DYNDIVIS says, and a typed one always:
    /// it holds the grip. Every other step shows all its boxes.
    pub(in crate::app) fn dyn_box_visible(&self, i: usize, index: usize) -> bool {
        if !self.grip_dimensions_shown(i) {
            let tab = &self.tabs[i];
            // A radius and its change are the two of one pair.
            return self.prefs.dyn_grip_visible != 0
                || index == tab.dyn_active
                || self.grip_radius_change(i, glam::DVec3::ZERO).is_none()
                || tab.dyn_fields.get(index).is_none_or(|field| field.locked());
        }
        let tab = &self.tabs[i];
        let (Some(field), Some(focus)) = (
            tab.dyn_fields.get(index),
            tab.dyn_fields.get(tab.dyn_active),
        ) else {
            return true;
        };
        let per_segment = self.grip_dimension_roles(i).len().max(1);
        field.segment == focus.segment
            && (field.locked()
                || box_visible(
                    self.prefs.dyn_grip_visible,
                    index % per_segment,
                    tab.dyn_active % per_segment,
                ))
    }

    /// What an untyped box of a hot grip shows for the cursor at `cursor`;
    /// `None` for the boxes that read as they do in every polar entry.
    pub(in crate::app) fn grip_dimension_text(
        &self,
        i: usize,
        role: DynRole,
        cursor: glam::DVec3,
    ) -> Option<String> {
        use crate::entities::common::{format_angle, format_length};
        if let (DynRole::LengthChange, Some((_, change))) =
            (role, self.grip_radius_change(i, cursor))
        {
            let diameter = self.grip_edit.grip_pending.as_ref().is_some_and(|p| p.diameter);
            return Some(format_length(clean_zero(if diameter { change * 2.0 } else { change })));
        }
        if let Some(arc) = self.grip_arc(i) {
            return self
                .grip_dimensions_shown(i)
                .then(|| self.grip_arc_text(i, &arc, role, cursor))?;
        }
        let tab = &self.tabs[i];
        let (origin, fixed) = (tab.active_grip.as_ref()?.origin_world, tab.dyn_anchor?);
        match role {
            DynRole::LengthChange => Some(format_length(clean_zero(
                cursor.distance(fixed) - origin.distance(fixed),
            ))),
            DynRole::AngleChange => {
                let xf = tab.ucs_xform();
                let angle = |point: glam::DVec3| {
                    let along = xf.vec_to_ucs(point - fixed);
                    along.y.atan2(along.x)
                };
                Some(format_angle(clean_zero(short_angle(
                    angle(cursor) - angle(origin),
                ))))
            }
            _ => None,
        }
    }

    /// The way a segment runs from its fixed end while only its length is
    /// typed: toward the cursor, as at every other point. Close to the segment
    /// it keeps its own direction, for the cursor drifts a little after the
    /// click that picked the grip up and when it is pulled along the segment.
    fn grip_direction(&self, i: usize, fixed: glam::DVec3, origin: glam::DVec3) -> Option<glam::DVec3> {
        let xf = self.tabs[i].ucs_xform();
        let own = (origin - fixed).try_normalize()?;
        let mut to_cursor = xf.vec_to_ucs(self.tabs[i].last_cursor_world - fixed);
        to_cursor.z = 0.0;
        let to_cursor = xf.vec_to_wcs(to_cursor);
        let along = to_cursor.dot(own);
        if along >= 0.0 && (to_cursor - own * along).length() <= self.grip_drift(i).max(1e-9) {
            return Some(own);
        }
        to_cursor.try_normalize().or(Some(own))
    }

    /// Where the hot grip goes for what is typed in its boxes. A typed length
    /// alone keeps the direction of `grip_direction`, a typed angle alone the
    /// cursor's length.
    pub(super) fn grip_dimension_point(&self, i: usize) -> Option<glam::DVec3> {
        if self.grip_arc(i).is_some() {
            return self.grip_arc_target(i);
        }
        let tab = &self.tabs[i];
        let segment = tab
            .dyn_fields
            .iter()
            .find(|field| field.locked())
            .or_else(|| tab.dyn_fields.get(tab.dyn_active))?
            .segment;
        let fixed = *self.grip_segments(i).get(segment)?;
        let origin = tab.active_grip.as_ref()?.origin_world;
        let typed = |role: DynRole| {
            tab.dyn_fields
                .iter()
                .find(|field| field.segment == segment && field.role == role)
                .and_then(|field| field.buffer.as_deref())
        };
        let cursor = tab.last_cursor_world;
        let length = typed(DynRole::LengthChange)
            .and_then(|text| Some((text, eval_dynamic_length(text)?)))
            .map(|(text, change)| {
                let had = fixed.distance(origin);
                let toward = self.grip_cursor_change(i, fixed.distance(cursor) - had);
                had + change_toward(text, change, toward)
            })
            .or_else(|| typed(DynRole::Distance).and_then(eval_dynamic_length));
        let xf = tab.ucs_xform();
        let along = xf.vec_to_ucs(origin - fixed);
        let angle = typed(DynRole::AngleChange)
            .and_then(eval_dynamic_angle)
            .map(|change| along.y.atan2(along.x) + change)
            .or_else(|| {
                let text = typed(DynRole::Angle)?;
                let value = eval_dynamic_angle(text)?;
                // As for every polar entry: a bare angle takes the cursor's
                // side.
                Some(if text.trim().starts_with(['-', '+']) {
                    value
                } else {
                    value.abs().copysign(xf.vec_to_ucs(cursor - fixed).y)
                })
            });
        match (length, angle) {
            (None, None) => Some(cursor),
            (Some(length), None) => Some(fixed + self.grip_direction(i, fixed, origin)? * length),
            (length, Some(angle)) => {
                let length = length.unwrap_or_else(|| fixed.distance(cursor));
                let (sin, cos) = angle.sin_cos();
                Some(fixed + xf.vec_to_wcs(glam::DVec3::new(cos, sin, 0.0) * length))
            }
        }
    }

    /// A length and its change say the same thing, and so do an angle and
    /// its change: typing one frees the other. Typing in one segment of a
    /// polyline frees what was typed for the other one. On an arc all four say
    /// where its end is, and only the radius goes with one of them.
    pub(super) fn release_rival_dimensions(&mut self, i: usize, typed: usize) {
        if !self.grip_dimensions_shown(i) {
            if self.grip_radius_change(i, glam::DVec3::ZERO).is_some() {
                // The radius and its change.
                for (index, field) in self.tabs[i].dyn_fields.iter_mut().enumerate() {
                    if index != typed {
                        field.buffer = None;
                    }
                }
            }
            return;
        }
        let arc = self.grip_arc(i).is_some();
        let fields = &mut self.tabs[i].dyn_fields;
        let (segment, role) = (fields[typed].segment, fields[typed].role);
        for field in fields.iter_mut() {
            let frees = if arc {
                field.role != role && field.role != DynRole::Radius && role != DynRole::Radius
            } else {
                field.segment != segment || Some(field.role) == rival(role)
            };
            if frees {
                field.buffer = None;
            }
        }
    }

    /// A comma after a typed length makes it the X of an offset measured from
    /// the grip, not from the segment's other end. False for other boxes.
    pub(super) fn grip_dimension_comma(&mut self, i: usize, active: usize) -> bool {
        if !self.grip_dimensions_shown(i)
            || self.tabs[i].dyn_fields[active].component != DynComponent::Distance
        {
            return false;
        }
        let tab = &mut self.tabs[i];
        let mut x = DynFieldEntry::new(DynComponent::X);
        x.buffer = tab.dyn_fields[active].buffer.clone();
        tab.dyn_fields = vec![x, DynFieldEntry::new(DynComponent::Y)];
        tab.dyn_active = 1;
        tab.dyn_anchor = tab.active_grip.as_ref().map(|grip| grip.origin_world);
        true
    }
}

/// The vertices joined to vertex `at` by a straight segment, the one before
/// it first. Empty for a segment grip, a revision cloud (its grips move the
/// whole path) and a polyline drawn on a tilted plane.
fn polyline_neighbours(pline: &document::entities::LwPolyline, at: usize) -> Vec<glam::DVec3> {
    let count = pline.vertices.len();
    if at >= count
        || pline.normal.z < 1.0 - 1e-9
        || crate::entities::lwpolyline::is_revision_cloud(pline)
    {
        return Vec::new();
    }
    let before = match at {
        0 if pline.is_closed => Some(count - 1),
        0 => None,
        _ => Some(at - 1),
    };
    let after = match at + 1 {
        next if next < count => Some(next),
        _ if pline.is_closed => Some(0),
        _ => None,
    };
    // A segment's bulge is stored on the vertex it starts at.
    let straight = |start: usize| pline.vertices[start].bulge.abs() < 1e-12;
    let before = before.filter(|start| *start != at && straight(*start));
    let after = after.filter(|end| *end != at && straight(at));
    before
        .into_iter()
        .chain(after)
        .map(|vertex| {
            let point = &pline.vertices[vertex].location;
            glam::DVec3::new(point.x, point.y, pline.elevation)
        })
        .collect()
}
