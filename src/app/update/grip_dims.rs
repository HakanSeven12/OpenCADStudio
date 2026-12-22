//! The dimensions Dynamic Input shows on a hot grip (DYNDIGRIP, DYNDIVIS):
//! the straight segments that end at the grip, each with its resulting
//! length, length change, angle and angle change.

use super::dynamic::{eval_dynamic_angle, eval_dynamic_length};
use crate::app::tab_document::{DynComponent, DynFieldEntry};
use crate::app::OpenCADStudio;
use crate::command::DynRole;
use crate::scene::pick::grip::GripEditMode;

/// DYNDIGRIP's bits, in the order Tab steps through the dimensions. Bit 16,
/// the radius of an arc, has no box yet.
const GRIP_ROLES: [(u8, DynRole); 4] = [
    (2, DynRole::LengthChange),
    (1, DynRole::Distance),
    (4, DynRole::Angle),
    (8, DynRole::AngleChange),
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
fn short_angle(angle: f64) -> f64 {
    let turned = angle.rem_euclid(std::f64::consts::TAU);
    if turned > std::f64::consts::PI {
        turned - std::f64::consts::TAU
    } else {
        turned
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
    /// The dimensions DYNDIGRIP turns on, in Tab order.
    fn grip_dimension_roles(&self) -> Vec<DynRole> {
        GRIP_ROLES
            .iter()
            .filter(|(bit, _)| self.prefs.dyn_grip_dimensions & bit != 0)
            .map(|(_, role)| *role)
            .collect()
    }

    /// The fixed ends of the straight segments that end at the hot grip: the
    /// other end of a LINE, or the vertices before and after a polyline's.
    ///
    /// Empty for any other grip (middle grip, several hot grips, centre lines
    /// and centre marks, whose grips sit elsewhere), for a segment that
    /// leaves the UCS plane, where a length and an angle in the plane don't
    /// describe it, and when DYNMODE or DYNDIGRIP turns the dimensions off.
    fn grip_segments(&self, i: usize) -> Vec<glam::DVec3> {
        let Some(grip) = self.tabs[i].active_grip.as_ref() else {
            return Vec::new();
        };
        if grip.mode != GripEditMode::Stretch
            || grip.rectangle_frame.is_some()
            || grip.targets.len() != 1
            || !self.dyn_dimension_input()
            || self.grip_dimension_roles().is_empty()
        {
            return Vec::new();
        }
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

    /// Whether the boxes are the dimensions of the hot grip's segments, not
    /// the X and Y a comma turned them into.
    pub(in crate::app) fn grip_dimensions_shown(&self, i: usize) -> bool {
        let fields = &self.tabs[i].dyn_fields;
        !fields.is_empty()
            && fields.iter().all(|field| rival(field.role).is_some())
            && !self.grip_segments(i).is_empty()
    }

    /// The segment the boxes in focus belong to: its fixed end.
    pub(in crate::app) fn grip_dimension_anchor(&self, i: usize) -> Option<glam::DVec3> {
        if !self.grip_dimensions_shown(i) {
            return None;
        }
        let tab = &self.tabs[i];
        let segment = tab.dyn_fields.get(tab.dyn_active)?.segment;
        self.grip_segments(i).get(segment).copied()
    }

    /// Set the boxes, the guide and the anchor for the hot grip's segments.
    /// False when it has none.
    pub(super) fn sync_grip_dimensions(&mut self, i: usize) -> bool {
        let segments = self.grip_segments(i).len();
        if segments == 0 {
            return false;
        }
        let roles = self.grip_dimension_roles();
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
        tab.dyn_guide = crate::command::DynGuide::PolarDim;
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
            return true;
        }
        let tab = &self.tabs[i];
        let (Some(field), Some(focus)) = (
            tab.dyn_fields.get(index),
            tab.dyn_fields.get(tab.dyn_active),
        ) else {
            return true;
        };
        let per_segment = self.grip_dimension_roles().len().max(1);
        field.segment == focus.segment
            && (field.locked()
                || box_visible(
                    self.prefs.dyn_grip_visible,
                    index % per_segment,
                    tab.dyn_active % per_segment,
                ))
    }

    /// What an untyped length change or angle change box shows for the
    /// cursor at `cursor`; `None` for the other boxes.
    pub(in crate::app) fn grip_change_text(
        &self,
        i: usize,
        role: DynRole,
        cursor: glam::DVec3,
    ) -> Option<String> {
        use crate::entities::common::{format_angle, format_length};
        // Rounding left over at the original place is 0.
        let clean = |change: f64| if change.abs() < 1e-9 { 0.0 } else { change };
        let tab = &self.tabs[i];
        let (origin, fixed) = (tab.active_grip.as_ref()?.origin_world, tab.dyn_anchor?);
        match role {
            DynRole::LengthChange => Some(format_length(clean(
                cursor.distance(fixed) - origin.distance(fixed),
            ))),
            DynRole::AngleChange => {
                let xf = tab.ucs_xform();
                let angle = |point: glam::DVec3| {
                    let along = xf.vec_to_ucs(point - fixed);
                    along.y.atan2(along.x)
                };
                Some(format_angle(clean(short_angle(
                    angle(cursor) - angle(origin),
                ))))
            }
            _ => None,
        }
    }

    /// Where the hot grip goes for what is typed in its boxes. A typed length
    /// alone keeps the segment's own direction: the cursor drifts a little
    /// after the click that picked the grip up. A typed angle alone keeps the
    /// cursor's length.
    pub(super) fn grip_dimension_point(&self, i: usize) -> Option<glam::DVec3> {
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
            .and_then(eval_dynamic_length)
            .map(|change| fixed.distance(origin) + change)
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
            (Some(length), None) => Some(fixed + (origin - fixed).try_normalize()? * length),
            (length, Some(angle)) => {
                let length = length.unwrap_or_else(|| fixed.distance(cursor));
                let (sin, cos) = angle.sin_cos();
                Some(fixed + xf.vec_to_wcs(glam::DVec3::new(cos, sin, 0.0) * length))
            }
        }
    }

    /// A length and its change say the same thing, and so do an angle and
    /// its change: typing one frees the other. Typing in one segment of a
    /// polyline frees what was typed for the other one.
    pub(super) fn release_rival_dimensions(&mut self, i: usize, typed: usize) {
        if !self.grip_dimensions_shown(i) {
            return;
        }
        let fields = &mut self.tabs[i].dyn_fields;
        let (segment, other) = (fields[typed].segment, rival(fields[typed].role));
        for field in fields.iter_mut() {
            if field.segment != segment || Some(field.role) == other {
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
