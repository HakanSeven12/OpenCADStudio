//! The dimensions of an arc's hot end (DYNDIGRIP): its length, the length
//! change, the angle of the end from the centre, the angle change and the
//! radius. Its middle grip has the radius alone.
//!
//! Dragged freely, an end takes the arc through its other end, the middle it
//! had and the cursor. A typed radius keeps the circle on the other end and
//! that middle; a typed length or angle alone keeps the circle the arc had.
//! The middle grip keeps both ends, for the cursor and for a typed radius.

use super::dynamic::{eval_dynamic_angle, eval_dynamic_length};
use super::grip_dims::{change_toward, clean_zero, short_angle};
use crate::app::OpenCADStudio;
use crate::command::DynRole;
use document::{EntityType, Handle};
use glam::{DVec2, DVec3};
use std::f64::consts::TAU;

/// An arc seen from its fixed end, in the UCS plane.
#[derive(Clone, Copy, Debug)]
struct Run {
    centre: DVec2,
    radius: f64,
    /// Where the fixed end sits, from the centre.
    from: f64,
    /// 1 when the arc runs counterclockwise to the hot end, else -1.
    turn: f64,
    sweep: f64,
}

impl Run {
    /// The arc from `fixed` through `middle` to `end`.
    fn through(fixed: DVec2, middle: DVec2, end: DVec2) -> Option<Self> {
        let fit = ocs_geom::geom2d::arc_through_points(
            fixed.to_array(),
            middle.to_array(),
            end.to_array(),
        )?;
        let centre = DVec2::from_array(fit.centre);
        let turn = (middle - fixed).perp_dot(end - fixed).signum();
        Some(Self {
            centre,
            radius: fit.radius,
            from: (fixed - centre).to_angle(),
            turn,
            sweep: 0.0,
        })
        .map(|run| run.ending_at((end - centre).to_angle()))
    }

    /// The same circle, run up to the angle `to`.
    fn ending_at(self, to: f64) -> Self {
        let sweep = (self.turn * (to - self.from)).rem_euclid(TAU);
        Self { sweep, ..self }
    }

    fn point(&self, sweep: f64) -> DVec2 {
        self.centre + DVec2::from_angle(self.from + self.turn * sweep) * self.radius
    }

    fn length(&self) -> f64 {
        self.radius * self.sweep
    }

    /// The angle of the hot end from the centre.
    fn end_angle(&self) -> f64 {
        self.from + self.turn * self.sweep
    }
}

/// The hot end or middle of an arc: the arc it had when it was picked up.
pub(super) struct ArcGrip {
    /// The end that stays; the start when the middle is hot.
    fixed: DVec2,
    middle: DVec2,
    end: DVec2,
    /// The middle is hot, not `end`.
    middle_hot: bool,
    had: Run,
    /// The height of the arc over the UCS plane.
    height: f64,
}

/// What is typed in the boxes of an arc's grip.
#[derive(Default)]
struct Typed {
    radius: Option<f64>,
    length: Option<f64>,
    /// The angle of the end from the centre, and whether its sign is typed.
    angle: Option<(f64, bool)>,
}

impl ArcGrip {
    /// None for the centre grip and for an arc out of the UCS plane.
    fn new(
        arc: &document::entities::Arc,
        grip_id: usize,
        to_ucs: impl Fn(DVec3) -> DVec3,
    ) -> Option<Self> {
        let (fixed, end) = match grip_id {
            1 => (1.0, 0.0),
            2 | 3 => (0.0, 1.0),
            _ => return None,
        };
        let curve = crate::entities::curve::arc_curve(arc);
        let at = |t: f64| to_ucs(DVec3::from_array(curve.point_at(t)));
        let (fixed, middle, end) = (at(fixed), at(0.5), at(end));
        let level = |point: DVec3| (point.z - fixed.z).abs() <= arc.radius * 1e-9;
        if !level(middle) || !level(end) {
            return None;
        }
        Some(Self {
            fixed: fixed.truncate(),
            middle: middle.truncate(),
            end: end.truncate(),
            middle_hot: grip_id == 3,
            had: Run::through(fixed.truncate(), middle.truncate(), end.truncate())?,
            height: fixed.z,
        })
    }

    /// Whether `role` measures the hot grip.
    pub(super) fn shows(&self, role: DynRole) -> bool {
        !self.middle_hot || role == DynRole::Radius
    }

    /// The arc for the cursor alone.
    fn dragged(&self, cursor: DVec2) -> Option<Run> {
        if self.middle_hot {
            Run::through(self.fixed, cursor, self.end)
        } else {
            Run::through(self.fixed, self.middle, cursor)
        }
    }

    /// The circle of radius `radius` on the two points that stay, on the side
    /// of `like`'s.
    fn circle(&self, radius: f64, like: Run) -> Option<Run> {
        let kept = if self.middle_hot {
            self.end
        } else {
            self.middle
        };
        let chord = kept - self.fixed;
        let half = chord.length() * 0.5;
        let rise = radius * radius - half * half;
        if radius <= 0.0 || rise < 0.0 {
            return None;
        }
        let foot = (self.fixed + kept) * 0.5;
        let across = chord.perp().try_normalize()?;
        let side = (like.centre - foot).dot(across);
        // From a half circle, the shorter arc.
        let side = if side.abs() < like.radius * 1e-9 {
            like.turn
        } else {
            side
        };
        let centre = foot + across * rise.sqrt().copysign(side);
        Some(Run {
            centre,
            radius,
            from: (self.fixed - centre).to_angle(),
            ..like
        })
    }

    /// The arc for what is typed, the cursor deciding the rest. None when no
    /// arc fits.
    fn resolve(&self, typed: &Typed, cursor: DVec2) -> Option<Run> {
        let dragged = self.dragged(cursor);
        let circle = match typed.radius {
            Some(radius) => self.circle(radius, dragged.unwrap_or(self.had))?,
            None if typed.length.is_none() && typed.angle.is_none() => return dragged,
            None => self.had,
        };
        if self.middle_hot {
            return Some(circle.ending_at((self.end - circle.centre).to_angle()));
        }
        let run = match (typed.length, typed.angle) {
            (Some(length), _) => Run {
                sweep: length / circle.radius,
                ..circle
            },
            (None, Some((angle, true))) => circle.ending_at(angle),
            // As for every polar entry: a bare angle takes the cursor's side.
            (None, Some((angle, false))) => {
                circle.ending_at(angle.abs().copysign(cursor.y - circle.centre.y))
            }
            (None, None) => {
                let run = circle.ending_at((cursor - circle.centre).to_angle());
                let middle = circle.ending_at((self.middle - circle.centre).to_angle());
                if run.sweep >= middle.sweep {
                    run
                } else {
                    // The arc keeps running over its middle.
                    Run {
                        turn: -run.turn,
                        sweep: TAU - run.sweep,
                        ..run
                    }
                }
            }
        };
        (run.sweep > 1e-9 && run.sweep < TAU - 1e-9).then_some(run)
    }
}

impl OpenCADStudio {
    /// The hot end or middle of an arc, when it can be dimensioned.
    pub(super) fn grip_arc(&self, i: usize) -> Option<ArcGrip> {
        let grip = self.measurable_grip(i)?;
        // The end follows the cursor during the drag: read the arc it had.
        let picked_up = self
            .grip_edit
            .grip_originals
            .iter()
            .find(|(handle, _)| *handle == grip.handle)
            .map(|(_, entity)| entity);
        let document = &self.tabs[i].scene.session.document;
        let EntityType::Arc(arc) = picked_up.or_else(|| document.get_entity(grip.handle))? else {
            return None;
        };
        let xf = self.tabs[i].ucs_xform();
        ArcGrip::new(arc, grip.grip_id, |point| xf.to_ucs(point))
    }

    /// The arc for the cursor at `cursor` and what is typed.
    fn grip_arc_run(&self, i: usize, arc: &ArcGrip, cursor: DVec3) -> Option<Run> {
        let cursor = self.tabs[i].ucs_xform().to_ucs(cursor).truncate();
        let text = |role: DynRole| {
            let fields = &self.tabs[i].dyn_fields;
            let field = fields.iter().find(|field| field.role == role)?;
            field.buffer.as_deref()
        };
        let length = |role| text(role).and_then(eval_dynamic_length);
        let typed = Typed {
            radius: length(DynRole::Radius),
            length: length(DynRole::LengthChange)
                .map(|change| {
                    let had = arc.had.length();
                    let by_cursor = arc.resolve(&Typed::default(), cursor).map_or(0.0, |run| run.length() - had);
                    let toward = self.grip_cursor_change(i, by_cursor);
                    had + change_toward(text(DynRole::LengthChange).unwrap_or_default(), change, toward)
                })
                .or_else(|| length(DynRole::Distance)),
            angle: text(DynRole::AngleChange)
                .and_then(eval_dynamic_angle)
                .map(|change| (arc.had.end_angle() + change, true))
                .or_else(|| {
                    let entry = text(DynRole::Angle)?;
                    let signed = entry.trim().starts_with(['-', '+']);
                    Some((eval_dynamic_angle(entry)?, signed))
                }),
        };
        arc.resolve(&typed, cursor)
    }

    fn grip_arc_point(&self, i: usize, arc: &ArcGrip, point: DVec2) -> DVec3 {
        self.tabs[i].ucs_xform().to_wcs(point.extend(arc.height))
    }

    /// The centre of the arc for the cursor, which its angle and its radius
    /// are measured from.
    pub(super) fn grip_arc_centre(&self, i: usize) -> Option<DVec3> {
        let arc = self.grip_arc(i)?;
        let run = self
            .grip_arc_run(i, &arc, self.tabs[i].last_cursor_world)
            .unwrap_or(arc.had);
        Some(self.grip_arc_point(i, &arc, run.centre))
    }

    /// Where the hot grip goes for what is typed.
    pub(super) fn grip_arc_target(&self, i: usize) -> Option<DVec3> {
        let arc = self.grip_arc(i)?;
        let run = self.grip_arc_run(i, &arc, self.tabs[i].last_cursor_world)?;
        let along = if arc.middle_hot { 0.5 } else { 1.0 };
        Some(self.grip_arc_point(i, &arc, run.point(run.sweep * along)))
    }

    /// The middle of the arc for the cursor, where the box of its length sits.
    pub(in crate::app) fn grip_arc_middle(&self, i: usize) -> Option<DVec3> {
        if !self.grip_dimensions_shown(i) {
            return None;
        }
        let arc = self.grip_arc(i)?;
        let run = self.grip_arc_run(i, &arc, self.tabs[i].last_cursor_world)?;
        Some(self.grip_arc_point(i, &arc, run.point(run.sweep * 0.5)))
    }

    /// What an untyped box of an arc's grip shows for the cursor.
    pub(super) fn grip_arc_text(
        &self,
        i: usize,
        arc: &ArcGrip,
        role: DynRole,
        cursor: DVec3,
    ) -> Option<String> {
        use crate::entities::common::{format_angle, format_length};
        let run = self.grip_arc_run(i, arc, cursor).unwrap_or(arc.had);
        let turned = short_angle(run.end_angle() - arc.had.end_angle());
        Some(match role {
            DynRole::LengthChange => format_length(clean_zero(run.length() - arc.had.length())),
            DynRole::Distance => format_length(run.length()),
            DynRole::Angle => format_angle(short_angle(run.end_angle()).abs()),
            DynRole::AngleChange => format_angle(clean_zero(turned)),
            DynRole::Radius => format_length(run.radius),
            _ => return None,
        })
    }

    /// Rebuild an arc from the one it was when its point grip was picked up,
    /// with the grip at `point`. A typed length can end short of the middle
    /// it had, so what is typed places the middle too. False when `handle`
    /// is no arc.
    pub(super) fn refit_picked_arc(
        &mut self,
        i: usize,
        handle: Handle,
        mut edits: Vec<(usize, DVec3)>,
    ) -> bool {
        let typed = self.tabs[i].dyn_fields.iter().any(|field| field.locked());
        if typed && edits.iter().all(|(grip_id, _)| *grip_id != 3) {
            edits.extend(self.grip_arc_middle(i).map(|middle| (3, middle)));
        }
        let picked_up = self
            .grip_edit
            .grip_originals
            .iter()
            .find(|(original, _)| *original == handle);
        let document = &mut self.tabs[i].scene.session.document;
        match (picked_up, document.get_entity_mut(handle)) {
            (Some((_, original)), Some(current)) => {
                crate::scene::view::dispatch::refit_arc_grips(current, original, &edits).is_some()
            }
            _ => false,
        }
    }
}
