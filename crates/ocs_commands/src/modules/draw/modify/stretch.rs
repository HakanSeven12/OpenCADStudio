// Stretch tool — ribbon definition + interactive command.
//
// Command:  STRETCH (SS)
//   Workflow:
//     1. Pick first corner of the crossing window (right-to-left = crossing).
//     2. Pick second corner.
//     3. Pick base point.
//     4. Pick new point → stretches only vertices inside the crossing window.
//
//   Entity behaviour:
//     Line        : move start if inside, move end if inside, move both if both inside.
//     LwPolyline  : move each vertex independently.
//     Polyline/P2D: move each vertex independently.
//     Arc         : ends inside move; a lone end keeps the arc's height.
//     Circle      : move the whole entity if its center is inside the window.
//     Insert      : move the whole entity if its insertion point is inside.
//     Spline      : control and fit points inside move.
//     MLine, Solid, 3D face, leaders: vertices or corners inside move.
//     Ray, XLine, table, tolerance, image, underlay, shape: moved whole by
//                   the one point that holds them.
//     All others  : left as they are.

use crate::entities::polyline::{
    is_spline_sample2d, is_spline_sample3d, refit_spline_polyline2d, refit_spline_polyline3d,
};
use crate::t;
use document::Handle;
use glam::DVec3;

pub use crate::command::{
    CompiledStretchAreas, StretchArea, StretchKeyword, StretchSelection,
    MAX_STRETCH_POLYGON_POINTS,
};
use crate::command::{
    CadCommand, CmdOption, CmdResult, EntityTransform, SelectionPath, WorkingPlane,
};
use crate::command::result::{DocumentEdit, HostRequest};
use crate::entities::transform::{plan_stretch, StretchPlan};
use crate::scene::model::wire_model::WireModel;
use crate::entities::transform::StretchExclusion;
pub(crate) use crate::entities::curve::{held_bulge, stretch_arc_endpoints};

// ── Stretching one entity ──────────────────────────────────────────────────

/// Stretch `entity` by `delta`: the points of it that lie in one of the
/// crossing `windows` (world XY) move, the rest stay. Arcs and polyline arc
/// segments keep their height (sagitta) as the chord under them changes.
/// Returns whether anything moved.
pub fn stretch_entity(
    entity: &mut document::EntityType,
    windows: &[(DVec3, DVec3)],
    delta: DVec3,
) -> bool {
    let areas: Vec<StretchArea> = windows
        .iter()
        .map(|&(min, max)| StretchArea::box_world(min, max))
        .collect();
    stretch_entity_in_areas_except(entity, Handle::NULL, &areas, &[], delta)
}

/// Whether `point` of `handle` was taken out of the stretch set with Shift.
pub fn is_excluded(excluded: &[(Handle, DVec3)], handle: Handle, point: DVec3) -> bool {
    excluded.iter().any(|(owner, removed)| {
        *owner == handle
            && (removed.x - point.x).abs() <= 1e-9
            && (removed.y - point.y).abs() <= 1e-9
            && (removed.z - point.z).abs() <= 1e-9
    })
}

/// Stretch `entity` by `delta` for vertices lying inside any [`StretchArea`]
/// of `areas`, leaving points listed in `excluded` in place.
pub fn stretch_entity_in_areas_except(
    entity: &mut document::EntityType,
    handle: Handle,
    areas: &[StretchArea],
    excluded: &[(Handle, DVec3)],
    delta: DVec3,
) -> bool {
    let compiled = CompiledStretchAreas::new(areas);
    stretch_entity_with_predicate(entity, handle, &|pt| compiled.contains(pt), excluded, delta)
}

/// Stretch `entity` by `delta` using an arbitrary 3D containment predicate
/// `contains` (combined with `excluded`). Used both by area stretching and by
/// whole-selected entities that still carry per-vertex Shift exclusions.
pub fn stretch_entity_with_predicate(
    entity: &mut document::EntityType,
    handle: Handle,
    contains: &dyn Fn(DVec3) -> bool,
    excluded: &[(Handle, DVec3)],
    delta: DVec3,
) -> bool {
    // Some objects store their points in their own plane: those are tested
    // where they show, and moved by `delta` as that plane sees it.
    let plane = crate::entities::transform::stored_plane(entity);
    let delta = match plane {
        Some(normal) => {
            let world = (delta.x, delta.y, delta.z);
            crate::entities::transform::wcs_point_to_ocs(world, normal).into()
        }
        None => delta,
    };
    let in_area = |pt: DVec3| {
        let pt = match plane {
            Some(normal) => {
                crate::entities::transform::ocs_point_to_wcs((pt.x, pt.y, pt.z), normal).into()
            }
            None => pt,
        };
        contains(pt) && !is_excluded(excluded, handle, pt)
    };
    let in_win = |x: f64, y: f64| in_area(DVec3::new(x, y, 0.0));
    let (dx, dy, dz) = (delta.x, delta.y, delta.z);
    let mut stretched = false;
    match entity {
        document::EntityType::Line(l) => {
            let s_in = in_area(DVec3::new(l.start.x, l.start.y, l.start.z));
            let e_in = in_area(DVec3::new(l.end.x, l.end.y, l.end.z));
            if s_in {
                l.start.x += dx;
                l.start.y += dy;
                l.start.z += dz;
                stretched = true;
            }
            if e_in {
                l.end.x += dx;
                l.end.y += dy;
                l.end.z += dz;
                stretched = true;
            }
        }
        document::EntityType::LwPolyline(p) => {
            // On a side plane the vertices stay in its coordinates, see `plane`.
            let mut world =
                crate::entities::curve::lwpolyline_world_xy(p).unwrap_or_else(|| p.clone());
            let elev = world.elevation;
            let before: Vec<[f64; 2]> = world
                .vertices
                .iter()
                .map(|v| [v.location.x, v.location.y])
                .collect();
            for v in &mut world.vertices {
                if in_area(DVec3::new(v.location.x, v.location.y, elev)) {
                    v.location.x += dx;
                    v.location.y += dy;
                    stretched = true;
                }
            }
            if stretched {
                let after: Vec<[f64; 2]> = world
                    .vertices
                    .iter()
                    .map(|v| [v.location.x, v.location.y])
                    .collect();
                let closed = world.is_closed;
                for (k, v) in world.vertices.iter_mut().enumerate() {
                    v.bulge = held_bulge(v.bulge, &before, &after, k, closed);
                }
                *p = world;
            }
        }
        document::EntityType::Polyline2D(p) => {
            let before: Vec<[f64; 2]> = p
                .vertices
                .iter()
                .map(|v| [v.location.x, v.location.y])
                .collect();
            let height = p.elevation;
            for v in &mut p.vertices {
                // The samples of a spline fit follow its frame, below.
                if !is_spline_sample2d(v)
                    && in_area(DVec3::new(v.location.x, v.location.y, height))
                {
                    v.location.x += dx;
                    v.location.y += dy;
                    stretched = true;
                }
            }
            if stretched {
                let after: Vec<[f64; 2]> = p
                    .vertices
                    .iter()
                    .map(|v| [v.location.x, v.location.y])
                    .collect();
                let closed = p.is_closed();
                for (k, v) in p.vertices.iter_mut().enumerate() {
                    v.bulge = held_bulge(v.bulge, &before, &after, k, closed);
                }
                refit_spline_polyline2d(p);
            }
        }
        document::EntityType::Polyline(p) => {
            for v in &mut p.vertices {
                if in_area(DVec3::new(v.location.x, v.location.y, v.location.z)) {
                    v.location.x += dx;
                    v.location.y += dy;
                    stretched = true;
                }
            }
        }
        document::EntityType::Arc(a) => stretched = stretch_arc(a, &in_area, delta),
        document::EntityType::Circle(c) => {
            if in_area(DVec3::new(c.center.x, c.center.y, c.center.z)) {
                c.center.x += dx;
                c.center.y += dy;
                c.center.z += dz;
                stretched = true;
            }
        }
        document::EntityType::Ellipse(e) => {
            if in_area(DVec3::new(e.center.x, e.center.y, e.center.z)) {
                e.center.x += dx;
                e.center.y += dy;
                e.center.z += dz;
                stretched = true;
            }
        }
        document::EntityType::Insert(ins) => {
            let p = ins.insert_point;
            if in_area(DVec3::new(p.x, p.y, p.z)) {
                ins.insert_point.x += dx;
                ins.insert_point.y += dy;
                ins.insert_point.z += dz;
                stretched = true;
            }
        }
        document::EntityType::Text(t) => {
            use document::entities::{TextHorizontalAlignment as HA, TextVerticalAlignment as VA};
            let shift = |p: &mut document::types::Vector3| {
                p.x += dx;
                p.y += dy;
                p.z += dz;
            };
            let justified = !matches!(
                (t.horizontal_alignment, t.vertical_alignment),
                (HA::Left, VA::Baseline)
            );
            match t.alignment_point.as_mut() {
                // Aligned and Fit text runs between its two points: each
                // stretches on its own.
                Some(a) if matches!(t.horizontal_alignment, HA::Aligned | HA::Fit) => {
                    if in_area(DVec3::new(
                        t.insertion_point.x,
                        t.insertion_point.y,
                        t.insertion_point.z,
                    )) {
                        shift(&mut t.insertion_point);
                        stretched = true;
                    }
                    if in_area(DVec3::new(a.x, a.y, a.z)) {
                        shift(a);
                        stretched = true;
                    }
                }
                // Other justified text is placed by its alignment point; the
                // first point moves with it.
                Some(a) if justified => {
                    if in_area(DVec3::new(a.x, a.y, a.z)) {
                        shift(a);
                        shift(&mut t.insertion_point);
                        stretched = true;
                    }
                }
                _ => {
                    if in_area(DVec3::new(
                        t.insertion_point.x,
                        t.insertion_point.y,
                        t.insertion_point.z,
                    )) {
                        shift(&mut t.insertion_point);
                        stretched = true;
                    }
                }
            }
        }
        document::EntityType::MText(t) => {
            if in_area(DVec3::new(
                t.insertion_point.x,
                t.insertion_point.y,
                t.insertion_point.z,
            )) {
                t.insertion_point.x += dx;
                t.insertion_point.y += dy;
                t.insertion_point.z += dz;
                stretched = true;
            }
        }
        document::EntityType::Viewport(vp) => {
            stretched = crate::entities::viewport::stretch_with(vp, &in_area, delta);
        }
        document::EntityType::Dimension(dim) => {
            use document::entities::Dimension;
            // Move every definition point that falls inside the
            // area — the same points the grips expose — then
            // refresh the stored measurement so the value tracks
            // the stretched geometry.
            let mv = |p: &mut document::types::Vector3| {
                if in_area(DVec3::new(p.x, p.y, p.z)) {
                    p.x += dx;
                    p.y += dy;
                    p.z += dz;
                    true
                } else {
                    false
                }
            };
            match &mut **dim {
                Dimension::Linear(d) => {
                    stretched |= mv(&mut d.first_point);
                    stretched |= mv(&mut d.second_point);
                    stretched |= mv(&mut d.definition_point);
                }
                Dimension::Aligned(d) => {
                    stretched |= mv(&mut d.first_point);
                    stretched |= mv(&mut d.second_point);
                    stretched |= mv(&mut d.definition_point);
                }
                Dimension::Radius(d) => {
                    stretched |= mv(&mut d.angle_vertex);
                    stretched |= mv(&mut d.definition_point);
                }
                Dimension::Diameter(d) => {
                    stretched |= mv(&mut d.angle_vertex);
                    stretched |= mv(&mut d.definition_point);
                }
                Dimension::Angular2Ln(d) => {
                    stretched |= mv(&mut d.angle_vertex);
                    stretched |= mv(&mut d.first_point);
                    stretched |= mv(&mut d.second_point);
                    stretched |= mv(&mut d.definition_point);
                }
                Dimension::Angular3Pt(d) => {
                    stretched |= mv(&mut d.angle_vertex);
                    stretched |= mv(&mut d.first_point);
                    stretched |= mv(&mut d.second_point);
                    stretched |= mv(&mut d.definition_point);
                }
                Dimension::Ordinate(d) => {
                    stretched |= mv(&mut d.feature_location);
                    stretched |= mv(&mut d.leader_endpoint);
                }
                Dimension::Arc(d) => {
                    stretched |= mv(&mut d.definition_point);
                    stretched |= mv(&mut d.first_extension_point);
                    stretched |= mv(&mut d.second_extension_point);
                    stretched |= mv(&mut d.center_point);
                    if d.has_leader {
                        stretched |= mv(&mut d.first_leader_point);
                        stretched |= mv(&mut d.second_leader_point);
                    }
                }
                Dimension::LargeRadial(d) => {
                    stretched |= mv(&mut d.definition_point);
                    stretched |= mv(&mut d.chord_point);
                    stretched |= mv(&mut d.override_center);
                    stretched |= mv(&mut d.jog_point);
                }
            }
            // Pinned text follows too; the zero sentinel means
            // "auto placement" and must not be captured by an
            // area that happens to cover the origin.
            let t = dim.base().text_middle_point;
            if t.x * t.x + t.y * t.y + t.z * t.z > 1e-16 {
                let mut t = t;
                if mv(&mut t) {
                    dim.base_mut().text_middle_point = t;
                    stretched = true;
                }
            }
            if stretched {
                // The common part keeps its own copy of the point; continued
                // and baseline dimensions start from that one.
                dim.base_mut().definition_point =
                    crate::entities::dimension::dimension_definition_point(dim);
                dim.base_mut().actual_measurement = dim.stored_measurement();
            }
        }
        document::EntityType::Polyline3D(p) => {
            for v in &mut p.vertices {
                if !is_spline_sample3d(v)
                    && in_area(DVec3::new(v.position.x, v.position.y, v.position.z))
                {
                    v.position.x += dx;
                    v.position.y += dy;
                    v.position.z += dz;
                    stretched = true;
                }
            }
            if stretched {
                refit_spline_polyline3d(p);
            }
        }
        // The control and fit points in the area move; the rest stay.
        document::EntityType::Spline(s) => {
            for p in s.control_points.iter_mut().chain(s.fit_points.iter_mut()) {
                if in_area(DVec3::new(p.x, p.y, p.z)) {
                    p.x += dx;
                    p.y += dy;
                    p.z += dz;
                    stretched = true;
                }
            }
        }
        document::EntityType::Wipeout(w) => {
            let z = w.insertion_point.z;
            let in_wipeout = |x: f64, y: f64| in_area(DVec3::new(x, y, z));
            let _ = in_win;
            stretched = crate::entities::raster_image::stretch_wipeout(w, &in_wipeout, delta);
        }
        document::EntityType::Point(p) => {
            if in_area(DVec3::new(p.location.x, p.location.y, p.location.z)) {
                p.location.x += dx;
                p.location.y += dy;
                p.location.z += dz;
                stretched = true;
            }
        }
        // Non-associative hatches expose their boundary vertices as grips;
        // stretch exactly those. Associative hatches follow their source
        // geometry and are deliberately left alone.
        document::EntityType::Hatch(hatch) => {
            let ids: Vec<usize> = crate::entities::hatch::stretch_boundary_vertices(hatch)
                .into_iter()
                .filter(|(_, world)| in_area(*world))
                .map(|(id, _)| id)
                .collect();
            stretched = crate::entities::hatch::translate_boundary_vertices(hatch, &ids, delta);
        }
        document::EntityType::Leader(leader) => {
            for v in &mut leader.vertices {
                if in_area(DVec3::new(v.x, v.y, v.z)) {
                    v.x += dx;
                    v.y += dy;
                    v.z += dz;
                    stretched = true;
                }
            }
            if stretched {
                leader.common.graphic_data = None;
            }
        }
        _ => stretched = stretch_by_grips(entity, &in_area, delta),
    }
    stretched
}

/// Stretch an object by the grips in the area, or move it when all of them,
/// or the one point that holds it, are.
fn stretch_by_grips(
    entity: &mut document::EntityType,
    in_area: &dyn Fn(DVec3) -> bool,
    delta: DVec3,
) -> bool {
    use crate::entities::transform::{stretch_anchor, stretch_grips};

    let grips = stretch_grips(entity);
    let mut moving: Vec<_> = grips.iter().filter(|(_, at)| in_area(*at)).copied().collect();
    if stretch_anchor(entity).is_some_and(in_area)
        || (!moving.is_empty() && moving.len() == grips.len())
    {
        let step = crate::entities::transform::EntityTransform::Translate(delta);
        crate::entities::dispatch::apply_transform(entity, &step);
        return true;
    }
    if matches!(entity, document::EntityType::MLine(_)) {
        // The foremost first: a vertex that lands on one still to move would
        // leave a segment without direction.
        moving.sort_by(|a, b| b.1.dot(delta).total_cmp(&a.1.dot(delta)));
    }
    for (id, _) in &moving {
        let step = crate::entities::object::GripApply::Translate(delta);
        crate::entities::dispatch::apply_grip(entity, *id, step);
    }
    !moving.is_empty()
}

/// Stretch an arc by its ends: both in the area move it whole; one moves
/// that end while the arc keeps its height over the new chord.
fn stretch_arc(
    arc: &mut document::entities::Arc,
    in_area: &dyn Fn(DVec3) -> bool,
    delta: DVec3,
) -> bool {
    let (start, finish) = (arc.start_point_wcs(), arc.end_point_wcs());
    stretch_arc_endpoints(
        arc,
        in_area(DVec3::new(start.x, start.y, start.z)),
        in_area(DVec3::new(finish.x, finish.y, finish.z)),
        delta,
    )
}

// ── Ribbon definition ──────────────────────────────────────────────────────

// ── Command implementation ─────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StretchSelectKind {
    Window,
    Crossing,
    Box,
    Fence,
    WPolygon,
    CPolygon,
}

#[derive(Clone, Debug, PartialEq)]
struct SelectMode {
    kind: StretchSelectKind,
    pts: Vec<DVec3>,
}

impl SelectMode {
    fn new(kind: StretchSelectKind) -> Self {
        Self {
            kind,
            pts: Vec::new(),
        }
    }

    fn from_keyword(text: &str) -> Option<Self> {
        let word = text.trim().trim_start_matches('_').to_ascii_lowercase();
        let kind = match word.as_str() {
            "w" | "window" => StretchSelectKind::Window,
            "c" | "crossing" => StretchSelectKind::Crossing,
            "box" => StretchSelectKind::Box,
            "f" | "fence" => StretchSelectKind::Fence,
            "wp" | "wpolygon" => StretchSelectKind::WPolygon,
            "cp" | "cpolygon" => StretchSelectKind::CPolygon,
            _ => return None,
        };
        Some(Self::new(kind))
    }

    fn path_from_keyword(text: &str) -> Option<Self> {
        Self::from_keyword(text).filter(|mode| mode.is_path())
    }

    fn is_box(&self) -> bool {
        matches!(
            self.kind,
            StretchSelectKind::Window | StretchSelectKind::Crossing | StretchSelectKind::Box
        )
    }

    fn is_path(&self) -> bool {
        matches!(
            self.kind,
            StretchSelectKind::Fence | StretchSelectKind::WPolygon | StretchSelectKind::CPolygon
        )
    }

    fn push(&mut self, pt: DVec3) -> bool {
        if pt.is_finite() && self.pts.len() < MAX_STRETCH_POLYGON_POINTS {
            self.pts.push(pt);
        }
        self.is_box() && self.pts.len() >= 2
    }
}

enum Step {
    /// Waiting for first corner, object pick, or selection keyword.
    Select,
    /// Waiting for opposite corner of an implied box (direction decides
    /// Crossing vs Window), or `Fence` / `WPolygon` / `CPolygon`.
    BoxCorner2 { first: DVec3, subtract: bool },
    /// Explicit selection mode (`C`, `W`, `BOX`, `CP`, `WP`, `F`).
    Mode(SelectMode),
    /// Selection is complete; waiting for the displacement base point.
    Base,
    /// Waiting for the displacement vector directly.
    Displacement,
    /// Waiting for the displacement target.
    Target { base: DVec3 },
}

pub struct StretchCommand {
    handles: Vec<Handle>,
    /// Subset of `handles` selected without an area (move whole).
    whole: Vec<Handle>,
    wire_models: Vec<WireModel>,
    /// Independent box or polygon stretch areas accumulated during selection.
    areas: Vec<StretchArea>,
    excluded_points: Vec<StretchExclusion>,
    /// Objects taken out with Shift+click; later selections keep them out.
    removed: Vec<Handle>,
    /// Remove mode (`R`) vs Add mode (`A`).
    removing: bool,
    /// The objects the drag really changes. Resolved on the first preview,
    /// once the areas and whole set are final. (#1989)
    moving: Option<Vec<Handle>>,
    remove_release_pending: bool,
    shift_down: bool,
    plane: WorkingPlane,
    step: Step,
}

impl StretchCommand {
    pub fn new(handles: Vec<Handle>, wire_models: Vec<WireModel>) -> Self {
        if !handles.is_empty() {
            Self::preselected_with_areas(handles, wire_models, Vec::new())
        } else {
            Self {
                handles,
                whole: Vec::new(),
                wire_models,
                areas: Vec::new(),
                excluded_points: Vec::new(),
                removed: Vec::new(),
                removing: false,
                moving: None,
                remove_release_pending: false,
                shift_down: false,
                plane: WorkingPlane::default(),
                step: Step::Select,
            }
        }
    }

    /// A selection made before the command: `areas` marks what moves, so the
    /// command goes straight to the base point. If `areas` is empty, the entire
    /// selection bounds are used so all preselected entities move rigidly.
    pub fn preselected_with_areas(
        handles: Vec<Handle>,
        wire_models: Vec<WireModel>,
        areas: Vec<StretchArea>,
    ) -> Self {
        // No crossing window means the preselection moves rigidly. Record that
        // as `whole` up front instead of synthesizing a bounds box later at
        // Enter: the host highlights `whole` entities immediately, so the
        // highlight and the eventual move agree after any round-trip.
        let whole = if areas.is_empty() {
            handles.clone()
        } else {
            Vec::new()
        };
        Self {
            handles,
            whole,
            wire_models,
            areas,
            excluded_points: Vec::new(),
            removed: Vec::new(),
            removing: false,
            moving: None,
            remove_release_pending: false,
            shift_down: false,
            plane: WorkingPlane::default(),
            step: Step::Base,
        }
    }

    /// Backwards-compatible wrapper for preselected `(min, max)` crossing windows.
    pub fn preselected_with_windows(
        handles: Vec<Handle>,
        wire_models: Vec<WireModel>,
        windows: Vec<(DVec3, DVec3)>,
    ) -> Self {
        let areas = windows
            .into_iter()
            .map(|(min, max)| StretchArea::box_world(min, max))
            .collect();
        Self::preselected_with_areas(handles, wire_models, areas)
    }

    /// A selection made by a crossing window before the command: that window
    /// marks what moves, so the command goes straight to the base point.
    pub fn preselected(
        handles: Vec<Handle>,
        wire_models: Vec<WireModel>,
        window: (DVec3, DVec3),
    ) -> Self {
        Self::preselected_with_windows(handles, wire_models, vec![window])
    }

    /// Continue gathering selections after the host has resolved the latest
    /// box, polygon, fence, or object pick.
    pub fn with_areas(
        handles: Vec<Handle>,
        whole: Vec<Handle>,
        wire_models: Vec<WireModel>,
        areas: Vec<StretchArea>,
        excluded_points: Vec<StretchExclusion>,
    ) -> Self {
        Self {
            handles,
            whole,
            wire_models,
            areas,
            excluded_points,
            removed: Vec::new(),
            removing: false,
            moving: None,
            remove_release_pending: false,
            shift_down: false,
            plane: WorkingPlane::default(),
            step: Step::Select,
        }
    }

    /// Continue gathering crossing windows after the host has resolved the
    /// entities touched by the latest window.
    pub fn with_windows(
        handles: Vec<Handle>,
        wire_models: Vec<WireModel>,
        windows: Vec<(DVec3, DVec3)>,
        excluded_points: Vec<StretchExclusion>,
    ) -> Self {
        let areas = windows
            .into_iter()
            .map(|(min, max)| StretchArea::box_world(min, max))
            .collect();
        Self::with_areas(handles, Vec::new(), wire_models, areas, excluded_points)
    }

    /// Carry the objects already removed with Shift+click into the next
    /// collection step.
    pub fn with_removed(mut self, removed: Vec<Handle>) -> Self {
        self.removed = removed;
        self
    }

    /// Preserve Add/Remove mode across host selection round-trips.
    pub fn with_removing(mut self, removing: bool) -> Self {
        self.removing = removing;
        self
    }

    fn emit_stretch_window(
        &self,
        areas: Vec<StretchArea>,
        subtract_area: Option<StretchArea>,
        pending_selection: Option<StretchSelection>,
    ) -> CmdResult {
        use crate::command::{StretchAction, StretchSelectionState};
        let action = match (subtract_area, pending_selection) {
            (Some(sub), _) => Some(StretchAction::Subtract(sub)),
            (None, Some(sel)) => Some(StretchAction::Resolve(sel)),
            (None, None) => None,
        };
        CmdResult::Request(HostRequest::StretchWindow {
            state: StretchSelectionState {
                handles: self.handles.clone(),
                whole: self.whole.clone(),
                areas,
                excluded_points: self.excluded_points.clone(),
                removed_handles: self.removed.clone(),
                removing: self.removing,
            },
            action,
        })
    }

    fn emit_stretch_entities(&self, delta: DVec3) -> CmdResult {
        CmdResult::Edit(DocumentEdit::StretchEntities {
            handles: self.handles.clone(),
            whole: self.whole.clone(),
            areas: self.areas.clone(),
            excluded_points: self.excluded_points.clone(),
            delta,
        })
    }

    fn finish_mode(&mut self, mode: SelectMode) -> CmdResult {
        match (mode.kind, mode.pts.as_slice()) {
            (StretchSelectKind::Window | StretchSelectKind::Crossing, [a, b, ..]) => {
                let crossing = mode.kind == StretchSelectKind::Crossing;
                let mut areas = self.areas.clone();
                if !self.removing {
                    areas.push(StretchArea::box_on_plane(*a, *b, self.plane));
                }
                self.emit_stretch_window(
                    areas,
                    None,
                    Some(StretchSelection::Box {
                        a: *a,
                        b: *b,
                        plane: self.plane,
                        crossing,
                        removing: self.removing,
                    }),
                )
            }
            (StretchSelectKind::Box, [a, b, ..]) => {
                let crossing = self.plane.to_local(*b).x < self.plane.to_local(*a).x;
                let mut areas = self.areas.clone();
                if !self.removing {
                    areas.push(StretchArea::box_on_plane(*a, *b, self.plane));
                }
                self.emit_stretch_window(
                    areas,
                    None,
                    Some(StretchSelection::Box {
                        a: *a,
                        b: *b,
                        plane: self.plane,
                        crossing,
                        removing: self.removing,
                    }),
                )
            }
            (StretchSelectKind::Fence, pts) if pts.len() >= 2 => self.emit_stretch_window(
                self.areas.clone(),
                None,
                Some(StretchSelection::Fence {
                    points: pts.to_vec(),
                    removing: self.removing,
                }),
            ),
            (StretchSelectKind::WPolygon | StretchSelectKind::CPolygon, pts) if pts.len() >= 3 => {
                let crossing = mode.kind == StretchSelectKind::CPolygon;
                let mut areas = self.areas.clone();
                if !self.removing {
                    if let Ok(area) = StretchArea::try_polygon_on_plane(pts, self.plane) {
                        areas.push(area);
                    }
                }
                self.emit_stretch_window(
                    areas,
                    None,
                    Some(StretchSelection::Polygon {
                        points: pts.to_vec(),
                        plane: self.plane,
                        crossing,
                        removing: self.removing,
                    }),
                )
            }
            // Too few points (1-point fence or <3-point polygon): drop the mode.
            _ => {
                self.step = Step::Select;
                CmdResult::NeedPoint
            }
        }
    }

    fn handle_select_keyword(&mut self, text: &str) -> Option<CmdResult> {
        if let Some(mode) = SelectMode::from_keyword(text) {
            self.step = Step::Mode(mode);
            return Some(CmdResult::NeedPoint);
        }
        let word = text.trim().trim_start_matches('_').to_ascii_lowercase();
        match word.as_str() {
            "r" | "remove" => {
                self.removing = true;
                Some(CmdResult::NeedPoint)
            }
            "a" | "add" => {
                self.removing = false;
                Some(CmdResult::NeedPoint)
            }
            "all" => Some(self.emit_stretch_window(
                self.areas.clone(),
                None,
                Some(StretchSelection::Keyword {
                    keyword: StretchKeyword::All,
                    removing: self.removing,
                }),
            )),
            "l" | "last" => Some(self.emit_stretch_window(
                self.areas.clone(),
                None,
                Some(StretchSelection::Keyword {
                    keyword: StretchKeyword::Last,
                    removing: self.removing,
                }),
            )),
            "p" | "previous" => Some(self.emit_stretch_window(
                self.areas.clone(),
                None,
                Some(StretchSelection::Keyword {
                    keyword: StretchKeyword::Previous,
                    removing: self.removing,
                }),
            )),
            _ => None,
        }
    }

    fn entity_moves(&self, handle: Handle, entity: &document::EntityType) -> bool {
        // One authoritative plan: the same answer the host uses for highlights
        // and for the commit. No clone-and-probe duplicate decision.
        let whole: std::collections::HashSet<Handle> = self.whole.iter().copied().collect();
        let areas = CompiledStretchAreas::new(&self.areas);
        plan_stretch(entity, handle, &areas, &whole, &self.excluded_points).moves_any()
    }
}

impl StretchCommand {
    /// Shared tail for both drag entry points. Works in full world 3D so a
    /// tilted UCS keeps its Z and the area matches the marquee the user drew.
    fn finish_drag_selection(
        &mut self,
        fence: Vec<DVec3>,
        window: Option<(DVec3, DVec3)>,
        crossing: bool,
    ) -> Option<CmdResult> {
        if !matches!(self.step, Step::Select) {
            return None;
        }
        if let Some((a, b)) = window {
            let mut areas = self.areas.clone();
            if !self.removing {
                match StretchArea::try_box_on_plane(a, b, self.plane) {
                    Ok(area) => areas.push(area),
                    Err(err) => return Some(CmdResult::ReportError(err.message())),
                }
            }
            return Some(self.emit_stretch_window(
                areas,
                None,
                Some(StretchSelection::Box {
                    a,
                    b,
                    plane: self.plane,
                    crossing,
                    removing: self.removing,
                }),
            ));
        }
        let mut points = fence;
        if points.len() > 3 && points.first() == points.last() {
            points.pop();
        }
        // Reject rather than silently truncate: a truncated lasso is not the
        // polygon the user drew. One validator enforces the cap everywhere.
        if let Err(err) = crate::entities::transform::validate_stretch_path(&points) {
            return Some(CmdResult::ReportError(err.message()));
        }
        let mut areas = self.areas.clone();
        if !self.removing {
            if let Ok(area) = StretchArea::try_polygon_on_plane(&points, self.plane) {
                areas.push(area);
            }
        }
        Some(self.emit_stretch_window(
            areas,
            None,
            Some(StretchSelection::Polygon {
                points,
                plane: self.plane,
                crossing,
                removing: self.removing,
            }),
        ))
    }
}

impl CadCommand for StretchCommand {
    fn name(&self) -> &'static str {
        "STRETCH"
    }
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }
    fn prompt(&self) -> String {
        match &self.step {
            Step::Select => {
                if self.removing {
                    t!("STRETCH  Remove objects:").into_owned()
                } else if self.areas.is_empty() && self.handles.is_empty() {
                    t!("STRETCH  Specify first corner of crossing window:").into_owned()
                } else if self.areas.is_empty() {
                    // Preselected objects: show the count, matching the catalog
                    // key rather than the generic "another window" prompt.
                    t!(
                        "STRETCH  Specify first corner of crossing window  [%{count} objects]:",
                        count = self.handles.len()
                    )
                    .into_owned()
                } else {
                    t!(
                        "STRETCH  Specify first corner of another crossing window, or press Enter to continue:"
                    )
                    .into_owned()
                }
            }
            Step::BoxCorner2 {
                subtract: false, ..
            } => {
                format!("STRETCH  {}", crate::command::box_corner_prompt())
            }
            Step::BoxCorner2 { subtract: true, .. } => {
                t!("STRETCH  Specify opposite corner:").into_owned()
            }
            Step::Mode(mode) => match (mode.kind, mode.pts.is_empty()) {
                (StretchSelectKind::Window, true) => {
                    t!("STRETCH  Window: specify first corner:").into_owned()
                }
                (StretchSelectKind::Crossing, true) => {
                    t!("STRETCH  Crossing: specify first corner:").into_owned()
                }
                (StretchSelectKind::Box, true) => t!("STRETCH  Specify first corner:").into_owned(),
                (StretchSelectKind::Box, false) if !self.removing => {
                    format!("STRETCH  {}", crate::command::box_corner_prompt())
                }
                (
                    StretchSelectKind::Window
                    | StretchSelectKind::Crossing
                    | StretchSelectKind::Box,
                    false,
                ) => t!("STRETCH  Specify opposite corner:").into_owned(),
                (StretchSelectKind::Fence, true) => {
                    t!("STRETCH  Specify first fence point:").into_owned()
                }
                (StretchSelectKind::WPolygon | StretchSelectKind::CPolygon, true) => {
                    t!("STRETCH  Specify first polygon point:").into_owned()
                }
                (
                    StretchSelectKind::Fence
                    | StretchSelectKind::WPolygon
                    | StretchSelectKind::CPolygon,
                    false,
                ) => {
                    let label = match mode.kind {
                        StretchSelectKind::Fence => t!("Fence"),
                        StretchSelectKind::CPolygon => t!("Crossing polygon"),
                        StretchSelectKind::WPolygon => t!("Window polygon"),
                        _ => unreachable!(),
                    };
                    t!(
                        "%{mode}: pick points (%{count} placed, Enter to apply):",
                        mode = label,
                        count = mode.pts.len()
                    )
                    .into_owned()
                }
            },
            Step::Base => t!("STRETCH  Specify base point:").into_owned(),
            Step::Displacement => t!("STRETCH  Specify displacement:").into_owned(),
            Step::Target { base } => {
                let bx = crate::entities::prompt_values::length(base.x);
                // The catalog key keeps its old `bz` name; the value is the Y.
                let bz = crate::entities::prompt_values::length(base.y);
                t!(
                    "STRETCH  Specify new point  [base %{bx},%{bz}]:",
                    bx = bx,
                    bz = bz
                )
                .into_owned()
            }
        }
    }
    fn options(&self) -> Vec<CmdOption> {
        match &self.step {
            Step::Select => vec![
                CmdOption::new(t!("Window").as_ref(), "W"),
                CmdOption::new(t!("Crossing").as_ref(), "C"),
                CmdOption::new(t!("Fence").as_ref(), "F"),
                CmdOption::new(t!("WPolygon").as_ref(), "WP"),
                CmdOption::new(t!("CPolygon").as_ref(), "CP"),
                CmdOption::new(t!("Box").as_ref(), "BOX"),
                CmdOption::new(t!("All").as_ref(), "ALL"),
                CmdOption::new(t!("Add").as_ref(), "A"),
                CmdOption::new(t!("Remove").as_ref(), "R"),
                CmdOption::new(t!("Previous").as_ref(), "P"),
                CmdOption::new(t!("Last").as_ref(), "L"),
            ],
            Step::BoxCorner2 {
                subtract: false, ..
            } => crate::command::box_corner_options(),
            Step::Mode(mode)
                if mode.kind == StretchSelectKind::Box && mode.pts.len() == 1 && !self.removing =>
            {
                crate::command::box_corner_options()
            }
            Step::Mode(mode) if mode.is_path() && !mode.pts.is_empty() => {
                vec![CmdOption::new(t!("Undo").as_ref(), "U")]
            }
            Step::Base => vec![CmdOption::new(t!("Displacement").as_ref(), "D")],
            Step::Target { .. } => vec![CmdOption::enter("Use first point as displacement")],
            _ => Vec::new(),
        }
    }
    fn wants_text_input(&self) -> bool {
        matches!(
            self.step,
            Step::Select | Step::BoxCorner2 { .. } | Step::Mode(_) | Step::Base
        )
    }
    fn point_step_accepts_keywords(&self) -> bool {
        matches!(
            self.step,
            Step::Select | Step::BoxCorner2 { .. } | Step::Mode(_) | Step::Base
        )
    }
    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, Step::Select)
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if !matches!(self.step, Step::Select) || handle.is_null() {
            return CmdResult::NeedPoint;
        }
        self.emit_stretch_window(
            self.areas.clone(),
            None,
            Some(StretchSelection::Handles {
                handles: vec![handle],
                whole: true,
                removing: self.removing,
            }),
        )
    }
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        match &mut self.step {
            Step::Select => self.handle_select_keyword(text),
            Step::BoxCorner2 {
                first,
                subtract: false,
            } => {
                let mut mode = SelectMode::path_from_keyword(text)?;
                mode.push(*first);
                self.step = Step::Mode(mode);
                Some(CmdResult::NeedPoint)
            }
            Step::Mode(mode) => {
                let word = text.trim().trim_start_matches('_').to_ascii_lowercase();
                if mode.is_path() && matches!(word.as_str(), "u" | "undo") {
                    mode.pts.pop();
                    return Some(CmdResult::NeedPoint);
                }
                if mode.kind == StretchSelectKind::Box && mode.pts.len() == 1 && !self.removing {
                    if let Some(mut path_mode) = SelectMode::path_from_keyword(text) {
                        if let Some(&first) = mode.pts.first() {
                            path_mode.push(first);
                        }
                        self.step = Step::Mode(path_mode);
                        return Some(CmdResult::NeedPoint);
                    }
                }
                if mode.pts.is_empty() {
                    return self.handle_select_keyword(text);
                }
                None
            }
            Step::Base => {
                let word = text.trim().trim_start_matches('_').to_ascii_lowercase();
                if matches!(word.as_str(), "d" | "displacement") {
                    self.step = Step::Displacement;
                    Some(CmdResult::NeedPoint)
                } else {
                    None
                }
            }
            _ => None,
        }
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match &mut self.step {
            Step::Select => {
                // Remember Shift at the FIRST corner. The user can release it
                // while choosing the second corner without turning subtraction
                // into an ordinary additive window.
                let subtract = self.shift_down
                    && !self.removing
                    && (!self.areas.is_empty() || !self.whole.is_empty());
                self.step = Step::BoxCorner2 {
                    first: pt,
                    subtract,
                };
                CmdResult::NeedPoint
            }

            Step::BoxCorner2 { first, subtract } => {
                let first = *first;
                let subtract = *subtract;
                let crossing = self.plane.to_local(pt).x < self.plane.to_local(first).x;
                if subtract {
                    // Shift+window takes the objects it selects out of the
                    // set (crossing: those it touches), as Remove does.
                    return self.emit_stretch_window(
                        self.areas.clone(),
                        None,
                        Some(StretchSelection::Box {
                            a: first,
                            b: pt,
                            plane: self.plane,
                            crossing,
                            removing: true,
                        }),
                    );
                }
                let mut areas = self.areas.clone();
                if !self.removing {
                    areas.push(StretchArea::box_on_plane(first, pt, self.plane));
                }
                self.emit_stretch_window(
                    areas,
                    None,
                    Some(StretchSelection::Box {
                        a: first,
                        b: pt,
                        plane: self.plane,
                        crossing,
                        removing: self.removing,
                    }),
                )
            }

            Step::Mode(mode) => {
                if mode.push(pt) {
                    let completed = mode.clone();
                    self.finish_mode(completed)
                } else {
                    CmdResult::NeedPoint
                }
            }

            Step::Base => {
                self.step = Step::Target { base: pt };
                CmdResult::NeedPoint
            }

            Step::Displacement => self.emit_stretch_entities(pt),

            Step::Target { base } => {
                let base = *base;
                self.emit_stretch_entities(pt - base)
            }
        }
    }
    fn on_enter(&mut self) -> CmdResult {
        match std::mem::replace(&mut self.step, Step::Select) {
            Step::Select => {
                // Preselection without a crossing window is already recorded
                // as `whole` by `preselected_with_areas`. Enter must not change
                // the plan here, or entities the host just unhighlighted would
                // move anyway.
                if !self.handles.is_empty() && (!self.areas.is_empty() || !self.whole.is_empty()) {
                    self.step = Step::Base;
                    return CmdResult::NeedPoint;
                }
                CmdResult::Cancel
            }
            Step::BoxCorner2 { .. } => {
                self.step = Step::Select;
                CmdResult::NeedPoint
            }
            Step::Mode(mode) => self.finish_mode(mode),
            Step::Base => {
                self.step = Step::Displacement;
                CmdResult::NeedPoint
            }
            Step::Displacement => CmdResult::Cancel,
            Step::Target { base } => self.emit_stretch_entities(base),
        }
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn drag_selection(&self) -> Option<&dyn crate::command::DragSelection> {
        Some(self)
    }

    fn drag_selection_mut(&mut self) -> Option<&mut dyn crate::command::DragSelection> {
        Some(self)
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn stretch_edit(&self) -> Option<&dyn crate::command::StretchEdit> {
        Some(self)
    }

    fn stretch_edit_mut(&mut self) -> Option<&mut dyn crate::command::StretchEdit> {
        Some(self)
    }

    fn preview_extras(&self) -> Option<&dyn crate::command::PreviewExtras> {
        Some(self)
    }

    fn preview_extras_mut(&mut self) -> Option<&mut dyn crate::command::PreviewExtras> {
        Some(self)
    }

    fn modifier_keys_mut(&mut self) -> Option<&mut dyn crate::command::ModifierKeys> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        match &self.step {
            // The selection box marquee is drawn by the host (via
            // window_first_corner) so it matches a normal box selection. (#291)
            Step::BoxCorner2 { .. } => vec![],
            Step::Mode(mode) if mode.is_box() => vec![],
            Step::Mode(mode) if mode.is_path() && !mode.pts.is_empty() => {
                let closed = mode.kind != StretchSelectKind::Fence;
                let dashed = mode.kind != StretchSelectKind::WPolygon;
                vec![crate::modules::draw::fence::preview_path_3d_styled(
                    &mode.pts,
                    pt,
                    closed,
                    "stretch_select_path",
                    dashed,
                )]
            }
            // STRETCH hides the original resident geometry. Draw a pale,
            // stationary ghost from its snapshot *behind* the moving geometry.
            // Do not replace the snapshot itself: it remains the snap source.
            Step::Target { base } => {
                let mut wires = self.stationary_ghost_wires();
                wires.push(WireModel::solid_f64(
                    "rubber_band".into(),
                    vec![[base.x, base.y, base.z], [pt.x, pt.y, pt.z]],
                    WireModel::CYAN,
                    false,
                ));
                wires
            }
            Step::Displacement => {
                let mut wires = self.stationary_ghost_wires();
                wires.push(WireModel::solid_f64(
                    "rubber_band".into(),
                    vec![[0.0, 0.0, 0.0], [pt.x, pt.y, pt.z]],
                    WireModel::CYAN,
                    false,
                ));
                wires
            }
            _ => vec![],
        }
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }
}

impl crate::command::EntityPickOptions for StretchCommand {
    fn entity_pick_accepts_points(&self) -> bool {
        matches!(self.step, Step::Select)
    }
}

impl crate::command::DragSelection for StretchCommand {
    fn accepts_drag_selection(&self) -> bool {
        matches!(self.step, Step::Select)
    }
    fn on_drag_selection(
        &mut self,
        fence: &[[f64; 2]],
        window: Option<([f64; 2], [f64; 2])>,
        crossing: bool,
    ) -> Option<CmdResult> {
        let lift = |point: [f64; 2]| self.plane.to_world(DVec3::new(point[0], point[1], 0.0));
        let fence = fence.iter().copied().map(lift).collect();
        let window = window.map(|(a, b)| (lift(a), lift(b)));
        self.finish_drag_selection(fence, window, crossing)
    }
    fn on_drag_selection_3d(
        &mut self,
        fence: &[DVec3],
        window: Option<(DVec3, DVec3)>,
        crossing: bool,
        _plane: WorkingPlane,
    ) -> Option<CmdResult> {
        self.finish_drag_selection(fence.to_vec(), window, crossing)
    }
    fn window_corner_pick(&self) -> bool {
        // The two selection corners are free points; Ortho/Polar must not
        // pin the opposite corner to an axis or the window becomes a line (#291).
        match &self.step {
            Step::Select | Step::BoxCorner2 { .. } => true,
            Step::Mode(mode) => mode.is_box(),
            _ => false,
        }
    }
    fn selects_by_window(&self) -> bool {
        // Selection steps pick what stretches; dynamic input has nothing to
        // enter there (#657).
        matches!(
            self.step,
            Step::Select | Step::BoxCorner2 { .. } | Step::Mode(_)
        )
    }
    fn window_first_corner(&self) -> Option<DVec3> {
        // Expose the first corner so the host draws a filled marquee to the
        // cursor, matching a normal box selection instead of a bare outline.
        match &self.step {
            Step::BoxCorner2 { first, .. } => Some(*first),
            Step::Mode(mode) if mode.is_box() => mode.pts.first().copied(),
            _ => None,
        }
    }
    fn window_is_crossing(&self, cursor: DVec3) -> bool {
        match &self.step {
            Step::BoxCorner2 { first, subtract } => {
                *subtract || self.plane.to_local(cursor).x < self.plane.to_local(*first).x
            }
            Step::Mode(mode) => match mode.kind {
                StretchSelectKind::Window => false,
                StretchSelectKind::Crossing => true,
                StretchSelectKind::Box => mode.pts.first().is_some_and(|first| {
                    self.plane.to_local(cursor).x < self.plane.to_local(*first).x
                }),
                _ => true,
            },
            _ => true,
        }
    }
}

impl crate::command::SelectionOptions for StretchCommand {
    fn selection_path(&self) -> Option<SelectionPath> {
        let Step::Mode(mode) = &self.step else {
            return None;
        };
        if !mode.is_path() {
            return None;
        }
        Some(SelectionPath {
            points: mode.pts.iter().map(|p| [p.x, p.y]).collect(),
            points_3d: mode.pts.clone(),
            closed: mode.kind != StretchSelectKind::Fence,
            crossing: mode.kind != StretchSelectKind::WPolygon,
            implied: false,
        })
    }
}

impl crate::command::PointStepDetails for StretchCommand {
    /// The points that select are the bare cursor: object snap would pull
    /// them onto the objects being selected (#6291).
    fn wants_raw_point(&self) -> bool {
        crate::command::DragSelection::selects_by_window(self)
    }
    fn picks_base_point(&self) -> bool {
        matches!(self.step, Step::Base)
    }
    fn takes_displacement(&self) -> bool {
        matches!(self.step, Step::Displacement)
    }
    fn first_point_as_displacement(&self) -> Option<DVec3> {
        match self.step {
            Step::Target { base } => Some(base),
            _ => None,
        }
    }
}

impl crate::command::ModifierKeys for StretchCommand {
    fn set_shift(&mut self, shift: bool) {
        self.shift_down = shift;
    }
}

impl crate::command::StretchEdit for StretchCommand {
    fn remove_stretch_point(&mut self, handle: Handle, point: Option<i32>) -> bool {
        if !matches!(self.step, Step::Select) || !self.handles.contains(&handle) {
            return false;
        }
        // The host resolves the clicked grip to the entity's stable point id;
        // storing the id (not the world position) keeps coincident vertices
        // distinct and cannot drift.
        let Some(point) = point else {
            return false;
        };
        let exclusion = StretchExclusion::new(handle, point);
        if !self.excluded_points.contains(&exclusion) {
            self.excluded_points.push(exclusion);
        }
        self.remove_release_pending = true;
        true
    }
    fn remove_stretch_entity(&mut self, handle: Handle) -> bool {
        if !matches!(self.step, Step::Select) || !self.handles.contains(&handle) {
            return false;
        }
        self.handles.retain(|owned| *owned != handle);
        self.whole.retain(|owned| *owned != handle);
        self.wire_models
            .retain(|wire| crate::scene::Scene::handle_from_wire_name(&wire.name) != Some(handle));
        self.excluded_points.retain(|excluded| excluded.handle != handle);
        if !self.removed.contains(&handle) {
            self.removed.push(handle);
        }
        self.remove_release_pending = true;
        true
    }
    fn consume_stretch_remove_release(&mut self) -> bool {
        std::mem::take(&mut self.remove_release_pending)
    }

    fn preview_original_snap_wires(&self) -> &[WireModel] {
        if matches!(self.step, Step::Target { .. } | Step::Displacement) {
            &self.wire_models
        } else {
            &[]
        }
    }
}

impl crate::command::PreviewExtras for StretchCommand {
    fn preview_entities(
        &mut self,
        document: &document::Document,
        pt: DVec3,
    ) -> Vec<document::EntityType> {
        // The base-point step already has the final areas and whole set:
        // resolve what moves there, so the drag starts with only those objects hidden.
        if matches!(
            self.step,
            Step::Base | Step::Displacement | Step::Target { .. }
        ) && self.moving.is_none()
        {
            let moving: Vec<Handle> = self
                .handles
                .iter()
                .copied()
                .filter(|handle| {
                    document
                        .get_entity(*handle)
                        .is_some_and(|entity| self.entity_moves(*handle, entity))
                })
                .collect();
            self.wire_models.retain(|wire| {
                crate::scene::Scene::handle_from_wire_name(&wire.name)
                    .is_some_and(|handle| moving.contains(&handle))
            });
            self.moving = Some(moving);
        }
        let delta = match &self.step {
            Step::Target { base } => pt - *base,
            Step::Displacement => pt,
            _ => return Vec::new(),
        };
        let whole: std::collections::HashSet<Handle> = self.whole.iter().copied().collect();
        let areas = CompiledStretchAreas::new(&self.areas);
        self.moving
            .iter()
            .flatten()
            .take(500)
            .filter_map(|handle| document.get_entity(*handle).map(|entity| (*handle, entity)))
            .map(|(handle, entity)| {
                let mut entity = entity.clone();
                let plan = plan_stretch(&entity, handle, &areas, &whole, &self.excluded_points);
                match &plan {
                    StretchPlan::Untouched => {}
                    StretchPlan::Translate => {
                        crate::entities::dispatch::apply_transform(
                            &mut entity,
                            &EntityTransform::Translate(delta),
                        );
                    }
                    StretchPlan::Vertices(_) => {
                        stretch_entity_with_predicate(
                            &mut entity,
                            handle,
                            &|point| plan.moves_point(point),
                            &[],
                            delta,
                        );
                    }
                }
                entity
            })
            .collect()
    }
    fn preview_hidden_handles(&self) -> &[Handle] {
        match self.step {
            Step::Target { .. } | Step::Displacement => {
                self.moving.as_deref().unwrap_or(&self.handles)
            }
            _ => &[],
        }
    }

}

impl StretchCommand {
    fn stationary_ghost_wires(&self) -> Vec<WireModel> {
        self.wire_models
            .iter()
            .filter(|wire| wire.display_visible)
            .cloned()
            .map(|mut wire| {
                wire.selected = false;
                wire.color = [0.67, 0.79, 0.84, wire.color[3] * 0.38];
                wire.aci = 0;
                wire.reference_only = true;
                wire.plot_visible = false;
                wire
            })
            .collect()
    }
}

#[cfg(test)]
mod shift_stretch_tests {
    use super::*;
    use crate::command::{DragSelection, ModifierKeys, PreviewExtras, StretchEdit};
    use crate::command::{StretchAction, StretchAreaError, StretchSelectionState};
    use document::entities::Line;
    use document::types::Vector3;

    #[test]
    fn shift_window_removes_the_objects_it_selects_without_adding_a_crossing_window() {
        let original = vec![(DVec3::ZERO, DVec3::new(20.0, 20.0, 0.0))];
        let expected_areas = vec![StretchArea::box_world(
            DVec3::ZERO,
            DVec3::new(20.0, 20.0, 0.0),
        )];
        let mut cmd = StretchCommand::with_windows(vec![Handle::NULL], vec![], original, vec![]);
        // The first corner latches removal: releasing Shift before the
        // second click must not turn it back into an additive selection.
        cmd.set_shift(true);
        assert!(matches!(
            cmd.on_point(DVec3::new(12.0, 15.0, 0.0)),
            CmdResult::NeedPoint
        ));
        cmd.set_shift(false);
        // Right to left: a crossing window, which takes out what it touches
        // (#4522: objects reaching past it leave the set whole).
        match cmd.on_point(DVec3::new(5.0, 7.0, 0.0)) {
            CmdResult::Request(HostRequest::StretchWindow {
                state: StretchSelectionState { areas, .. },
                action:
                    Some(StretchAction::Resolve(StretchSelection::Box {
                        crossing: true,
                        removing: true,
                        ..
                    })),
            }) => assert_eq!(areas, expected_areas),
            _ => panic!("Shift selection must remove the objects it selects"),
        }
    }

    /// A polyline drawn on a wall moves its corners within that wall.
    #[test]
    fn a_polyline_on_a_side_plane_stretches_in_that_plane() {
        use document::entities::{LwPolyline, LwVertex};
        use document::types::{Vector2, Vector3};

        let mut polyline = LwPolyline::new();
        // Its plane is the one at Y = -7, with X along X and Y along Z.
        polyline.normal = Vector3::new(0.0, -1.0, 0.0);
        polyline.elevation = 7.0;
        polyline.is_closed = true;
        polyline.vertices = [(0.0, 0.0), (30.0, 0.0), (30.0, 20.0), (0.0, 20.0)]
            .iter()
            .map(|&(x, y)| LwVertex::new(Vector2::new(x, y)))
            .collect();
        let mut entity = document::EntityType::LwPolyline(polyline);
        let top = |point: DVec3| point.z > 10.0 && (point.y + 7.0).abs() < 1e-9;
        let delta = DVec3::new(2.0, 0.0, 5.0);
        assert!(stretch_entity_with_predicate(&mut entity, Handle::new(1), &top, &[], delta));
        let document::EntityType::LwPolyline(polyline) = entity else {
            panic!("still a polyline");
        };
        assert_eq!((polyline.normal.y, polyline.elevation), (-1.0, 7.0));
        let expected = [(0.0, 0.0), (30.0, 0.0), (32.0, 25.0), (2.0, 25.0)];
        for (vertex, (x, y)) in polyline.vertices.iter().zip(expected) {
            let at = vertex.location;
            assert!((at.x - x).abs() < 1e-9 && (at.y - y).abs() < 1e-9, "{at:?}");
        }
    }

    /// An object facing down stores mirrored coordinates: it stretches where
    /// it shows, by the distance given.
    #[test]
    fn objects_facing_down_stretch_like_those_facing_up() {
        use crate::entities::transform::{plan_stretch, stretchable_points, StretchPlan};
        use document::entities::hatch::{BoundaryEdge, BoundaryPath, PolylineEdge};
        use document::entities::{Circle, Hatch, Insert, Polyline2D, Text, Vertex2D};

        // Each has one point at x = 10 as it shows.
        let objects = |side: f64| {
            let normal = Vector3::new(0.0, 0.0, side);
            let at = |x: f64, y: f64| Vector3::new(side * x, y, 0.0);
            let mut circle = Circle::from_center_radius(at(10.0, 0.0), 2.0);
            circle.normal = normal;
            let mut text = Text::with_value("T", at(10.0, 5.0));
            text.normal = normal;
            let mut insert = Insert::new("B", at(10.0, 10.0));
            insert.normal = normal;
            let mut polyline = Polyline2D::new();
            polyline.normal = normal;
            for x in [0.0, 10.0] {
                polyline.vertices.push(Vertex2D::new(at(x, 15.0)));
            }
            let mut hatch = Hatch::new();
            hatch.is_solid = true;
            hatch.normal = normal;
            let mut path = BoundaryPath::external();
            path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
                [(0.0, 20.0), (10.0, 20.0), (0.0, 25.0)]
                    .map(|(x, y)| document::types::Vector2::new(side * x, y))
                    .to_vec(),
                true,
            )));
            hatch.paths.push(path);
            [
                document::EntityType::Circle(circle),
                document::EntityType::Text(Box::new(text)),
                document::EntityType::Insert(Box::new(insert)),
                document::EntityType::Polyline2D(Box::new(polyline)),
                document::EntityType::Hatch(Box::new(hatch)),
            ]
        };
        let shown = |entity: &document::EntityType| -> Vec<[i64; 2]> {
            let points = stretchable_points(entity);
            let round = |v: f64| (v * 1e6).round() as i64;
            points
                .iter()
                .map(|p| [round(p.world.x), round(p.world.y)])
                .collect()
        };
        let window = (DVec3::new(8.0, -5.0, 0.0), DVec3::new(12.0, 30.0, 0.0));
        let area = StretchArea::box_world(window.0, window.1);
        let compiled = CompiledStretchAreas::new(std::slice::from_ref(&area));
        let delta = DVec3::new(4.0, 1.0, 0.0);
        for (mut up, mut down) in objects(1.0).into_iter().zip(objects(-1.0)) {
            let before = shown(&up);
            assert_eq!(shown(&down), before);
            let plan = plan_stretch(&down, Handle::NULL, &compiled, &Default::default(), &[]);
            assert!(matches!(&plan, StretchPlan::Vertices(points) if points.len() == 1));
            assert!(stretch_entity(&mut up, &[window], delta));
            assert!(stretch_entity(&mut down, &[window], delta));
            assert_ne!(shown(&up), before);
            assert_eq!(shown(&down), shown(&up));
        }
    }

    /// What stretches by its corners or vertices, and what moves as a whole with
    /// the one point that holds it.
    #[test]
    fn a_window_stretches_multilines_solids_leaders_and_construction_lines() {
        use crate::entities::transform::stretchable_points;
        use document::entities::{
            AttributeDefinition, Face3D, Leader, MLine, MultiLeader, RasterImage, Ray, Shape,
            Solid, Table, Tolerance, XLine,
        };
        use document::EntityType as E;

        let at = |x: f64, y: f64| Vector3::new(x, y, 0.0);
        let shown = |entity: &E| -> Vec<[i64; 2]> {
            let round = |v: f64| (v * 1e6).round() as i64;
            let points = stretchable_points(entity).into_iter();
            points.map(|p| [round(p.world.x), round(p.world.y)]).collect()
        };
        let mut leader = Leader::new();
        leader.vertices = vec![at(0.0, 0.0), at(5.0, 5.0), at(10.0, 5.0)];
        let mut table = Table::default();
        table.insertion_point = at(10.0, 0.0);
        let mut image = RasterImage::new("p.png", Vector3::ZERO, 10.0, 10.0);
        image.insertion_point = at(10.0, 0.0);
        let mut shape = Shape::default();
        shape.normal = Vector3::new(0.0, 0.0, -1.0);
        shape.insertion_point = at(-10.0, 0.0);
        let mut definition = AttributeDefinition::new("A".into(), "A".into(), "1".into());
        definition.insertion_point = at(10.0, 0.0);
        let tag = MultiLeader::with_text("T", at(10.0, 5.0), vec![at(0.0, 0.0), at(5.0, 5.0)]);
        let objects = [
            (E::MLine(Box::new(MLine::from_points(&[at(0.0, 0.0), at(10.0, 0.0)]))), 1),
            (
                E::Solid(Box::new(Solid::new(at(0.0, 0.0), at(10.0, 0.0), at(0.0, 5.0), at(10.0, 5.0)))),
                2,
            ),
            (
                E::Solid(Box::new(Solid::triangle(at(0.0, 0.0), at(0.0, 5.0), at(10.0, 0.0)))),
                2,
            ),
            (
                E::Face3D(Box::new(Face3D::triangle(at(0.0, 0.0), at(0.0, 5.0), at(10.0, 0.0)))),
                1,
            ),
            (E::Leader(Box::new(leader)), 1),
            (E::MultiLeader(Box::new(tag)), 1),
            (E::Ray(Ray::new(at(10.0, 0.0), Vector3::UNIT_X)), 1),
            (E::XLine(XLine::new(at(10.0, 0.0), Vector3::UNIT_Y)), 1),
            (E::Tolerance(Box::new(Tolerance::with_text(at(10.0, 0.0), "t"))), 1),
            (E::Table(Box::new(table)), 1),
            (E::RasterImage(Box::new(image)), 1),
            (E::Shape(Box::new(shape)), 1),
            (E::AttributeDefinition(Box::new(definition)), 1),
        ];
        let window = (DVec3::new(8.0, -5.0, 0.0), DVec3::new(12.0, 30.0, 0.0));
        let step = [10_000_000, 1_000_000];
        for (entity, moving) in objects {
            let before = shown(&entity);
            let inside = |p: &[i64; 2]| (8_000_000..=12_000_000).contains(&p[0]);
            assert_eq!(before.iter().filter(|p| inside(p)).count(), moving, "{entity:?}");
            let mut after = entity.clone();
            assert!(stretch_entity(&mut after, &[window], DVec3::new(10.0, 1.0, 0.0)), "{entity:?}");
            let expected: Vec<_> = before
                .iter()
                .map(|p| if inside(p) { [p[0] + step[0], p[1] + step[1]] } else { *p })
                .collect();
            assert_eq!(shown(&after), expected, "{entity:?}");
            let missed = (DVec3::new(50.0, 50.0, 0.0), DVec3::new(60.0, 60.0, 0.0));
            assert!(!stretch_entity(&mut after, &[missed], DVec3::X));
        }
    }

    /// A vertex that lands where the next one was does not flatten the multiline.
    #[test]
    fn a_multiline_keeps_its_width_when_vertices_change_places() {
        use document::entities::MLine;

        let points = [0.0, 10.0, 20.0].map(|x| Vector3::new(x, 0.0, 0.0));
        let line = document::EntityType::MLine(Box::new(MLine::from_points(&points)));
        let mut stretched = line.clone();
        let window = (DVec3::new(5.0, -5.0, 0.0), DVec3::new(25.0, 5.0, 0.0));
        assert!(stretch_entity(&mut stretched, &[window], DVec3::new(10.0, 0.0, 0.0)));
        let (document::EntityType::MLine(line), document::EntityType::MLine(stretched)) =
            (line, stretched)
        else {
            unreachable!()
        };
        for (old, new) in line.vertices.iter().zip(&stretched.vertices) {
            assert_eq!(old.direction, new.direction);
            assert_eq!(old.miter, new.miter);
            let offsets = |vertex: &document::entities::MLineVertex| {
                vertex.segments.iter().map(|s| s.parameters.clone()).collect::<Vec<_>>()
            };
            assert_eq!(offsets(old), offsets(new));
        }
    }

    #[test]
    fn normal_window_still_adds_to_the_stretch_selection() {
        let original = vec![(DVec3::ZERO, DVec3::new(20.0, 20.0, 0.0))];
        let expected_first = StretchArea::box_world(DVec3::ZERO, DVec3::new(20.0, 20.0, 0.0));
        let mut cmd = StretchCommand::with_windows(vec![], vec![], original, vec![]);
        assert!(matches!(
            cmd.on_point(DVec3::new(24.0, 4.0, 0.0)),
            CmdResult::NeedPoint
        ));
        match cmd.on_point(DVec3::new(30.0, 10.0, 0.0)) {
            CmdResult::Request(HostRequest::StretchWindow {
                state: StretchSelectionState { areas, .. },
                ..
            }) => {
                assert_eq!(areas.len(), 2);
                assert_eq!(areas[0], expected_first);
            }
            _ => panic!("Ordinary STRETCH crossing window must still add"),
        }
    }

    #[test]
    fn excluded_endpoint_stays_fixed_while_other_endpoint_stretches() {
        let mut entity = document::EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        ));
        let window = [(DVec3::new(-1.0, -1.0, -1.0), DVec3::new(11.0, 1.0, 1.0))];
        let handle = Handle::new(7);
        let excluded = [(handle, DVec3::ZERO)];
        assert!(stretch_entity_in_areas_except(
            &mut entity,
            handle,
            &[StretchArea::box_world(window[0].0, window[0].1)],
            &excluded,
            DVec3::new(5.0, 0.0, 0.0),
        ));
        let document::EntityType::Line(line) = entity else {
            panic!("line expected")
        };
        assert_eq!(line.start, Vector3::new(0.0, 0.0, 0.0));
        assert_eq!(line.end, Vector3::new(15.0, 0.0, 0.0));
    }

    #[test]
    fn shift_removed_object_leaves_the_stretch_and_stays_out() {
        let (kept, removed) = (Handle::new(41), Handle::new(42));
        let window = (DVec3::new(-1.0, -1.0, -1.0), DVec3::new(11.0, 1.0, 1.0));
        let mut cmd =
            StretchCommand::with_windows(vec![kept, removed], vec![], vec![window], Vec::new());

        assert!(!cmd.remove_stretch_entity(Handle::new(43)));
        assert!(cmd.remove_stretch_entity(removed));
        assert!(cmd.consume_stretch_remove_release());

        // A further window must report the object so the host can keep it out.
        assert!(matches!(
            cmd.on_point(DVec3::new(20.0, 0.0, 0.0)),
            CmdResult::NeedPoint
        ));
        // Only the first corner stage removes objects.
        assert!(!cmd.remove_stretch_entity(kept));
        let CmdResult::Request(HostRequest::StretchWindow {
            state: StretchSelectionState { handles, removed_handles, .. },
            ..
        }) = cmd.on_point(DVec3::new(30.0, 5.0, 0.0))
        else {
            panic!("expected a crossing window")
        };
        assert_eq!(handles, vec![kept]);
        assert_eq!(removed_handles, vec![removed]);
    }

    #[test]
    fn shift_removed_viewport_corners_stay_in_place() {
        let handle = Handle::new(7);
        let mut viewport = document::entities::Viewport::default();
        viewport.center = Vector3::new(10.0, 10.0, 0.0);
        viewport.width = 20.0;
        viewport.height = 20.0;
        viewport.view_height = 20.0;
        let window = (DVec3::new(15.0, -1.0, -1.0), DVec3::new(25.0, 25.0, 1.0));

        // Both right corners excluded: nothing is left to stretch.
        let mut entity = document::EntityType::Viewport(Box::new(viewport.clone()));
        let excluded = vec![
            (handle, DVec3::new(20.0, 0.0, 0.0)),
            (handle, DVec3::new(20.0, 20.0, 0.0)),
        ];
        assert!(!stretch_entity_in_areas_except(
            &mut entity,
            handle,
            &[StretchArea::box_world(window.0, window.1)],
            &excluded,
            DVec3::new(5.0, 0.0, 0.0),
        ));
        let document::EntityType::Viewport(unchanged) = &entity else {
            panic!("viewport")
        };
        assert_eq!(unchanged.width, 20.0);

        // Without exclusions the same window widens it.
        let mut entity = document::EntityType::Viewport(Box::new(viewport));
        assert!(stretch_entity_in_areas_except(
            &mut entity,
            handle,
            &[StretchArea::box_world(window.0, window.1)],
            &[],
            DVec3::new(5.0, 0.0, 0.0),
        ));
        let document::EntityType::Viewport(widened) = &entity else {
            panic!("viewport")
        };
        assert_eq!(widened.width, 25.0);
    }

    #[test]
    fn shift_removed_point_survives_command_to_commit() {
        let handle = Handle::new(42);
        let window = (DVec3::new(-1.0, -1.0, -1.0), DVec3::new(11.0, 1.0, 1.0));
        let mut cmd = StretchCommand::with_windows(vec![handle], vec![], vec![window], Vec::new());
        assert!(cmd.remove_stretch_point(handle, Some(0)));
        assert!(cmd.consume_stretch_remove_release());
        assert!(!cmd.consume_stretch_remove_release());
        assert!(matches!(cmd.on_enter(), CmdResult::NeedPoint));
        assert!(matches!(cmd.on_point(DVec3::ZERO), CmdResult::NeedPoint));
        let CmdResult::Edit(DocumentEdit::StretchEntities {
            excluded_points, ..
        }) = cmd.on_point(DVec3::new(5.0, 0.0, 0.0))
        else {
            panic!("expected STRETCH result")
        };
        assert_eq!(excluded_points, vec![StretchExclusion::new(handle, 0)]);
    }

    #[test]
    fn only_objects_the_drag_moves_are_hidden() {
        let mut document = document::Document::new();
        let mut add = |a: Vector3, b: Vector3| {
            let line = document::EntityType::Line(Line::from_points(a, b));
            document.add_entity(line).unwrap()
        };
        // One end inside the window, and a line merely passing through it.
        let moved = add(Vector3::new(5.0, 5.0, 0.0), Vector3::new(50.0, 5.0, 0.0));
        let crossing = add(Vector3::new(-20.0, 2.0, 0.0), Vector3::new(30.0, 2.0, 0.0));
        let window = (DVec3::new(0.0, 0.0, -1.0), DVec3::new(10.0, 10.0, 1.0));
        let mut cmd =
            StretchCommand::with_windows(vec![moved, crossing], vec![], vec![window], vec![]);
        assert!(matches!(cmd.on_enter(), CmdResult::NeedPoint));
        assert!(matches!(cmd.on_point(DVec3::ZERO), CmdResult::NeedPoint));
        let preview = cmd.preview_entities(&document, DVec3::new(0.0, 3.0, 0.0));
        assert_eq!(preview.len(), 1);
        assert_eq!(cmd.preview_hidden_handles(), &[moved]);
    }

    #[test]
    fn preselected_with_crossing_window_goes_straight_to_base_point() {
        let handle = Handle::new(10);
        let window = (DVec3::new(5.0, -1.0, -1.0), DVec3::new(15.0, 1.0, 1.0));
        let mut cmd = StretchCommand::preselected(vec![handle], vec![], window);
        assert_eq!(cmd.prompt(), "STRETCH  Specify base point:");
        assert!(matches!(
            cmd.on_point(DVec3::new(10.0, 0.0, 0.0)),
            CmdResult::NeedPoint
        ));
        assert!(cmd.prompt().starts_with("STRETCH  Specify new point"));
        let result = cmd.on_point(DVec3::new(15.0, 0.0, 0.0));
        let CmdResult::Edit(DocumentEdit::StretchEntities {
            handles,
            areas,
            delta,
            ..
        }) = result
        else {
            panic!("expected StretchEntities");
        };
        assert_eq!(handles, vec![handle]);
        assert_eq!(areas, vec![StretchArea::box_world(window.0, window.1)]);
        assert_eq!(delta, DVec3::new(5.0, 0.0, 0.0));
    }

    #[test]
    fn preselected_without_windows_moves_the_whole_selection() {
        let handle = Handle::new(20);
        let wire = WireModel::solid_f64(
            "test".into(),
            vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
            WireModel::WHITE,
            false,
        );
        let mut cmd = StretchCommand::new(vec![handle], vec![wire]);
        assert_eq!(cmd.prompt(), "STRETCH  Specify base point:");
        assert!(matches!(
            cmd.on_point(DVec3::new(0.0, 0.0, 0.0)),
            CmdResult::NeedPoint
        ));
        let result = cmd.on_point(DVec3::new(5.0, 5.0, 0.0));
        let CmdResult::Edit(DocumentEdit::StretchEntities {
            handles,
            whole,
            delta,
            ..
        }) = result
        else {
            panic!("expected StretchEntities");
        };
        assert_eq!(handles, vec![handle]);
        // Rigid preselection is recorded up front as `whole`; no synthetic
        // bounds box is left for Enter to invent later.
        assert_eq!(whole, vec![handle]);
        assert_eq!(delta, DVec3::new(5.0, 5.0, 0.0));
    }

    #[test]
    fn empty_selection_starts_in_crossing_window_step() {
        let cmd = StretchCommand::new(vec![], vec![]);
        assert_eq!(
            cmd.prompt(),
            "STRETCH  Specify first corner of crossing window:"
        );
    }

    #[test]
    fn cp_and_wp_polygons_mark_polygon_areas_and_stretch_only_contained_vertices() {
        for (kw, expect_crossing) in [("CP", true), ("WP", false)] {
            let mut cmd = StretchCommand::new(vec![], vec![]);
            assert!(matches!(cmd.on_text_input(kw), Some(CmdResult::NeedPoint)));
            for pt in [
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(10.0, 0.0, 0.0),
                DVec3::new(5.0, 8.0, 0.0),
            ] {
                assert!(matches!(cmd.on_point(pt), CmdResult::NeedPoint));
            }
            let CmdResult::Request(HostRequest::StretchWindow {
                state: StretchSelectionState { areas, .. },
                action: Some(StretchAction::Resolve(StretchSelection::Polygon {
                    points, crossing, removing, ..
                })),
            }) = cmd.on_enter()
            else {
                panic!("expected StretchWindow for {kw}");
            };
            assert_eq!(crossing, expect_crossing);
            assert!(!removing);
            assert_eq!(points.len(), 3);
            assert_eq!(areas.len(), 1);
            assert!(areas[0].is_polygon());

            // Triangle polygon contains (5, 3) and excludes (1, 7) and (9, 7).
            let mut entity = document::EntityType::Line(Line::from_points(
                Vector3::new(5.0, 3.0, 0.0),
                Vector3::new(9.0, 7.0, 0.0),
            ));
            assert!(stretch_entity_in_areas_except(
                &mut entity,
                Handle::new(1),
                &areas,
                &[],
                DVec3::new(2.0, 0.0, 0.0),
            ));
            let document::EntityType::Line(line) = entity else {
                panic!("line");
            };
            assert_eq!(line.start, Vector3::new(7.0, 3.0, 0.0));
            assert_eq!(line.end, Vector3::new(9.0, 7.0, 0.0));
        }
    }

    #[test]
    fn fence_marks_no_area_and_whole_handles_translate_whole() {
        let mut cmd = StretchCommand::new(vec![], vec![]);
        assert!(matches!(cmd.on_text_input("F"), Some(CmdResult::NeedPoint)));
        assert!(matches!(cmd.on_point(DVec3::new(0.0, 0.0, 0.0)), CmdResult::NeedPoint));
        assert!(matches!(cmd.on_point(DVec3::new(10.0, 0.0, 0.0)), CmdResult::NeedPoint));
        let CmdResult::Request(HostRequest::StretchWindow {
                state: StretchSelectionState { areas, .. },
                action: Some(StretchAction::Resolve(StretchSelection::Fence { points, removing })),
            }) = cmd.on_enter()
        else {
            panic!("expected StretchWindow for Fence");
        };
        assert!(areas.is_empty(), "fence must mark no stretch area");
        assert!(!removing);
        assert_eq!(points.len(), 2);

        // A command with a whole handle advances straight from Select -> Base -> Target.
        let handle = Handle::new(55);
        let mut cmd =
            StretchCommand::with_areas(vec![handle], vec![handle], vec![], vec![], vec![]);
        assert!(matches!(cmd.on_enter(), CmdResult::NeedPoint));
        assert!(matches!(cmd.on_point(DVec3::ZERO), CmdResult::NeedPoint));
        let CmdResult::Edit(DocumentEdit::StretchEntities {
            handles,
            whole,
            areas,
            delta,
            ..
        }) = cmd.on_point(DVec3::new(4.0, 2.0, 0.0))
        else {
            panic!("expected StretchEntities");
        };
        assert_eq!(handles, vec![handle]);
        assert_eq!(whole, vec![handle]);
        assert!(areas.is_empty());
        assert_eq!(delta, DVec3::new(4.0, 2.0, 0.0));
    }

    #[test]
    fn box_and_implied_direction_determine_crossing_vs_window() {
        // Implied right-to-left => crossing = true; left-to-right => crossing = false.
        for (a, b, expect_crossing) in [
            (DVec3::new(10.0, 0.0, 0.0), DVec3::new(0.0, 10.0, 0.0), true),
            (
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(10.0, 10.0, 0.0),
                false,
            ),
        ] {
            let mut cmd = StretchCommand::new(vec![], vec![]);
            assert!(matches!(cmd.on_point(a), CmdResult::NeedPoint));
            assert_eq!(cmd.window_is_crossing(b), expect_crossing);
            let CmdResult::Request(HostRequest::StretchWindow {
                action: Some(StretchAction::Resolve(StretchSelection::Box { crossing, .. })),
                ..
            }) = cmd.on_point(b)
            else {
                panic!("expected StretchWindow");
            };
            assert_eq!(crossing, expect_crossing);
        }

        // Explicit BOX follows direction; C forces crossing; W forces window.
        for (kw, a, b, expect_crossing) in [
            (
                "BOX",
                DVec3::new(10.0, 0.0, 0.0),
                DVec3::new(0.0, 10.0, 0.0),
                true,
            ),
            (
                "BOX",
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(10.0, 10.0, 0.0),
                false,
            ),
            (
                "C",
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(10.0, 10.0, 0.0),
                true,
            ),
            (
                "W",
                DVec3::new(10.0, 0.0, 0.0),
                DVec3::new(0.0, 10.0, 0.0),
                false,
            ),
        ] {
            let mut cmd = StretchCommand::new(vec![], vec![]);
            assert!(matches!(cmd.on_text_input(kw), Some(CmdResult::NeedPoint)));
            assert!(matches!(cmd.on_point(a), CmdResult::NeedPoint));
            assert_eq!(cmd.window_is_crossing(b), expect_crossing);
            let CmdResult::Request(HostRequest::StretchWindow {
                action: Some(StretchAction::Resolve(StretchSelection::Box { crossing, .. })),
                ..
            }) = cmd.on_point(b)
            else {
                panic!("expected StretchWindow");
            };
            assert_eq!(crossing, expect_crossing);
        }
    }

    #[test]
    fn add_remove_toggles_removing_and_suppresses_area_addition() {
        let existing = StretchArea::box_world(DVec3::ZERO, DVec3::new(5.0, 5.0, 0.0));
        let mut cmd = StretchCommand::with_areas(
            vec![Handle::new(1)],
            vec![],
            vec![],
            vec![existing.clone()],
            vec![],
        );
        assert!(matches!(cmd.on_text_input("R"), Some(CmdResult::NeedPoint)));
        assert_eq!(cmd.prompt(), "STRETCH  Remove objects:");
        assert!(matches!(
            cmd.on_text_input("CP"),
            Some(CmdResult::NeedPoint)
        ));
        for pt in [
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(10.0, 0.0, 0.0),
            DVec3::new(10.0, 10.0, 0.0),
        ] {
            assert!(matches!(cmd.on_point(pt), CmdResult::NeedPoint));
        }
        let CmdResult::Request(HostRequest::StretchWindow {
            state: StretchSelectionState { areas, removing, .. },
            action: Some(StretchAction::Resolve(StretchSelection::Polygon { removing: sel_rem, .. })),
        }) = cmd.on_enter()
        else {
            panic!("expected StretchWindow");
        };
        assert!(removing);
        assert!(sel_rem);
        assert_eq!(
            areas,
            vec![existing],
            "removing must not add a stretch area"
        );

        assert!(matches!(cmd.on_text_input("A"), Some(CmdResult::NeedPoint)));
        assert!(!cmd.removing);
    }

    #[test]
    fn polygon_and_fence_preview_wires_and_bounds() {
        // Polygon closes back to first point; Fence stays open to cursor.
        let mut poly = StretchCommand::new(vec![], vec![]);
        assert!(matches!(
            poly.on_text_input("WP"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            poly.on_point(DVec3::new(0.0, 0.0, 0.0)),
            CmdResult::NeedPoint
        ));
        assert!(matches!(
            poly.on_point(DVec3::new(10.0, 0.0, 0.0)),
            CmdResult::NeedPoint
        ));
        let wires = poly.on_preview_wires(DVec3::new(5.0, 5.0, 0.0));
        assert_eq!(wires.len(), 1);
        assert_eq!(
            wires[0].points,
            vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [5.0, 5.0, 0.0],
                [0.0, 0.0, 0.0],
            ]
        );
        assert_eq!(wires[0].pattern_length(), 0.0, "WP preview is solid");

        let mut fence = StretchCommand::new(vec![], vec![]);
        assert!(matches!(
            fence.on_text_input("F"),
            Some(CmdResult::NeedPoint)
        ));
        assert!(matches!(
            fence.on_point(DVec3::new(0.0, 0.0, 0.0)),
            CmdResult::NeedPoint
        ));
        assert!(matches!(
            fence.on_point(DVec3::new(10.0, 0.0, 0.0)),
            CmdResult::NeedPoint
        ));
        let wires = fence.on_preview_wires(DVec3::new(5.0, 5.0, 0.0));
        assert_eq!(wires.len(), 1);
        assert_eq!(
            wires[0].points,
            vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [5.0, 5.0, 0.0]]
        );
        assert!(wires[0].pattern_length() > 0.0, "Fence preview is dashed");

        // Polygon point count is bounded to MAX_STRETCH_POLYGON_POINTS: an
        // over-long path is rejected rather than silently truncated.
        let mut huge: Vec<DVec3> = (0..MAX_STRETCH_POLYGON_POINTS + 50)
            .map(|k| DVec3::new(k as f64, 0.0, 0.0))
            .collect();
        huge.push(DVec3::new(f64::NAN, 0.0, 0.0));
        assert_eq!(
            StretchArea::polygon_world(&huge),
            Err(StretchAreaError::TooManyPoints {
                count: MAX_STRETCH_POLYGON_POINTS + 51,
                max: MAX_STRETCH_POLYGON_POINTS,
            })
        );
    }

    #[test]
    fn ucs_plane_polygon_contains_in_working_plane() {
        // Plane at z = 10, X = +Y, Y = -X (90° rotated in XY, lifted in Z).
        let plane = WorkingPlane::new(DVec3::new(100.0, 200.0, 10.0), DVec3::Y, DVec3::NEG_X);
        let p0 = plane.to_world(DVec3::new(0.0, 0.0, 0.0));
        let p1 = plane.to_world(DVec3::new(10.0, 0.0, 0.0));
        let p2 = plane.to_world(DVec3::new(10.0, 10.0, 0.0));
        let p3 = plane.to_world(DVec3::new(0.0, 10.0, 0.0));
        let area = StretchArea::try_polygon_on_plane(&[p0, p1, p2, p3], plane).unwrap();
        assert!(area.contains(plane.to_world(DVec3::new(5.0, 5.0, 0.0))));
        assert!(!area.contains(plane.to_world(DVec3::new(15.0, 5.0, 0.0))));
    }

    #[test]
    fn an_insert_is_tested_at_its_wcs_insertion_point() {
        // The insertion point is stored in the block's OCS. A window drawn
        // around what the user sees (WCS) must still catch it.
        let mut insert = document::entities::Insert::new("B", Vector3::new(1.0, 2.0, 3.0));
        insert.normal = Vector3::new(0.0, 1.0, 0.0);
        let handle = Handle::new(9);
        let (wx, wy, wz) =
            crate::entities::transform::ocs_point_to_wcs((1.0, 2.0, 3.0), (0.0, 1.0, 0.0));
        assert_ne!(
            (wx, wy, wz),
            (1.0, 2.0, 3.0),
            "the test needs an offset normal"
        );
        let area = StretchArea::box_world(
            DVec3::new(wx - 1.0, wy - 1.0, wz - 1.0),
            DVec3::new(wx + 1.0, wy + 1.0, wz + 1.0),
        );
        let mut entity = document::EntityType::Insert(Box::new(insert));
        assert!(stretch_entity_in_areas_except(
            &mut entity,
            handle,
            &[area],
            &[],
            DVec3::new(5.0, 0.0, 0.0),
        ));
        let document::EntityType::Insert(insert) = &entity else {
            panic!("insert")
        };
        let p = insert.insert_point;
        let shown = crate::entities::transform::ocs_point_to_wcs((p.x, p.y, p.z), (0.0, 1.0, 0.0));
        assert_eq!(shown, (wx + 5.0, wy, wz));
    }

    #[test]
    fn a_non_associative_hatch_stretches_its_boundary_vertices() {
        use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge};
        use document::types::Vector2;

        let mut hatch = Hatch::new();
        hatch.is_solid = true;
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]
                .into_iter()
                .map(|p| Vector2::new(p[0], p[1]))
                .collect(),
            true,
        )));
        hatch.paths.push(path);
        let mut entity = document::EntityType::Hatch(Box::new(hatch));

        // Window over the two right-hand boundary vertices.
        let area = StretchArea::box_world(DVec3::new(5.0, -1.0, 0.0), DVec3::new(15.0, 11.0, 0.0));
        assert!(stretch_entity_in_areas_except(
            &mut entity,
            Handle::new(1),
            &[area],
            &[],
            DVec3::new(2.0, 0.0, 0.0),
        ));
        let document::EntityType::Hatch(hatch) = &entity else {
            panic!("hatch")
        };
        let xs: Vec<f64> = crate::entities::hatch::stretch_boundary_vertices(hatch)
            .into_iter()
            .map(|(_, point)| point.x)
            .collect();
        assert_eq!(xs, vec![0.0, 12.0, 12.0, 0.0]);
    }

    #[test]
    fn drag_box_both_directions_and_3d_lasso_preserve_plane_and_reject_oversize() {
        // Drag box in crossing and window directions: both record a plane box
        // area and forward `crossing` to the host selection query.
        for crossing in [true, false] {
            let mut cmd = StretchCommand::new(vec![], vec![]);
            let a = DVec3::new(0.0, 0.0, 0.0);
            let b = DVec3::new(10.0, 10.0, 0.0);
            let Some(CmdResult::Request(HostRequest::StretchWindow {
                state: StretchSelectionState { areas, .. },
                action:
                    Some(StretchAction::Resolve(StretchSelection::Box {
                        crossing: got_crossing,
                        ..
                    })),
            })) = cmd.on_drag_selection_3d(&[a, b], Some((a, b)), crossing, WorkingPlane::default())
            else {
                panic!("expected StretchWindow for drag box (crossing={crossing})");
            };
            assert_eq!(got_crossing, crossing);
            assert_eq!(areas.len(), 1);
            assert!(areas[0].is_box());
        }

        // Tilted UCS 3D drag lasso retains Z through `on_drag_selection_3d`.
        let angle = std::f64::consts::FRAC_PI_4;
        let tilted = WorkingPlane::new(
            DVec3::new(0.0, 0.0, 5.0),
            DVec3::X,
            DVec3::new(0.0, angle.cos(), angle.sin()),
        );
        let mut cmd = StretchCommand::new(vec![], vec![]);
        cmd.set_working_plane(tilted);
        let lasso = vec![
            tilted.to_world(DVec3::new(0.0, 0.0, 0.0)),
            tilted.to_world(DVec3::new(10.0, 0.0, 0.0)),
            tilted.to_world(DVec3::new(10.0, 10.0, 0.0)),
            tilted.to_world(DVec3::new(0.0, 10.0, 0.0)),
        ];
        let Some(CmdResult::Request(HostRequest::StretchWindow {
            state: StretchSelectionState { areas, .. },
            action: Some(StretchAction::Resolve(StretchSelection::Polygon { points, .. })),
        })) = cmd.on_drag_selection_3d(&lasso, None, true, tilted)
        else {
            panic!("expected StretchWindow for 3D drag lasso");
        };
        assert_eq!(areas.len(), 1);
        assert!(areas[0].is_polygon());
        assert_eq!(points, lasso);
        assert!(areas[0].contains(tilted.to_world(DVec3::new(5.0, 5.0, 0.0))));
        assert!(!areas[0].contains(tilted.to_world(DVec3::new(15.0, 5.0, 0.0))));

        // Oversize drag lasso (> MAX_STRETCH_POLYGON_POINTS) is rejected rather
        // than truncated.
        let mut oversize = StretchCommand::new(vec![], vec![]);
        let too_many: Vec<DVec3> = (0..=MAX_STRETCH_POLYGON_POINTS)
            .map(|k| DVec3::new(k as f64, 0.0, 0.0))
            .collect();
        let result =
            oversize.on_drag_selection_3d(&too_many, None, true, WorkingPlane::default());
        assert!(
            matches!(result, Some(CmdResult::ReportError(_))),
            "oversize drag lasso must return ReportError"
        );
    }
}

#[cfg(test)]
mod wipeout_stretch_tests {
    use super::*;
    use document::entities::{Wipeout, WipeoutClipType};
    use document::types::{Vector2, Vector3};

    fn corners(w: &Wipeout) -> Vec<(f64, f64)> {
        let mut points: Vec<(f64, f64)> = w
            .world_boundary_vertices()
            .iter()
            .map(|p| ((p.x * 1e6).round() / 1e6, (p.y * 1e6).round() / 1e6))
            .collect();
        if points.len() > 3 && points.first() == points.last() {
            points.pop();
        }
        points
    }

    fn stretched(w: &Wipeout, window: (DVec3, DVec3), delta: DVec3) -> Option<Wipeout> {
        let mut entity = document::EntityType::Wipeout(Box::new(w.clone()));
        if !stretch_entity(&mut entity, &[window], delta) {
            return None;
        }
        match entity {
            document::EntityType::Wipeout(w) => Some(*w),
            _ => None,
        }
    }

    #[test]
    fn a_crossing_window_over_one_side_stretches_a_rectangular_wipeout() {
        let w = Wipeout::rectangular(Vector3::new(0.0, 0.0, 0.0), 4.0, 2.0);
        let window = (DVec3::new(3.0, -1.0, 0.0), DVec3::new(5.0, 3.0, 0.0));
        let w = stretched(&w, window, DVec3::new(2.0, 0.0, 0.0)).expect("the right side moves");
        let mut got = corners(&w);
        got.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(got, vec![(0.0, 0.0), (0.0, 2.0), (6.0, 0.0), (6.0, 2.0)]);
    }

    #[test]
    fn one_corner_of_a_polygonal_wipeout_moves_alone() {
        let mut w = Wipeout::rectangular(Vector3::new(0.0, 0.0, 0.0), 4.0, 4.0);
        w.clip_type = WipeoutClipType::Polygonal;
        // Triangle (0,0) (4,0) (0,4), closed by repeating the first corner.
        w.clip_boundary_vertices = vec![
            Vector2::new(-0.5, 0.5),
            Vector2::new(0.5, 0.5),
            Vector2::new(-0.5, -0.5),
            Vector2::new(-0.5, 0.5),
        ];
        assert_eq!(corners(&w), vec![(0.0, 0.0), (4.0, 0.0), (0.0, 4.0)]);
        let window = (DVec3::new(3.0, -1.0, 0.0), DVec3::new(5.0, 1.0, 0.0));
        let w = stretched(&w, window, DVec3::new(1.0, 1.0, 0.0)).expect("one corner moves");
        assert_eq!(corners(&w), vec![(0.0, 0.0), (5.0, 1.0), (0.0, 4.0)]);
        assert_eq!(w.clip_boundary_vertices.len(), 4, "still closed");
    }

    #[test]
    fn a_wipeout_inside_the_window_moves_whole_and_one_outside_stays() {
        let w = Wipeout::rectangular(Vector3::new(0.0, 0.0, 0.0), 4.0, 2.0);
        let all = (DVec3::new(-1.0, -1.0, 0.0), DVec3::new(5.0, 3.0, 0.0));
        let moved = stretched(&w, all, DVec3::new(1.0, 2.0, 0.0)).expect("moves whole");
        assert_eq!(moved.insertion_point, Vector3::new(1.0, 2.0, 0.0));
        assert_eq!(moved.clip_type, WipeoutClipType::Rectangular);
        let away = (DVec3::new(10.0, 10.0, 0.0), DVec3::new(12.0, 12.0, 0.0));
        assert!(stretched(&w, away, DVec3::new(1.0, 0.0, 0.0)).is_none());
    }
}

#[cfg(test)]
#[path = "stretch_prompt_units_tests.rs"]
mod stretch_prompt_units_tests;

#[cfg(test)]
mod spline_fit_tests {
    use super::*;
    use crate::entities::polyline::spline_fit_polyline2d;
    use crate::entities::traits::PropertyEditable;
    use document::entities::{Polyline2D, Polyline3D, Vertex2D, Vertex3DPolyline};
    use document::types::Vector3;
    use document::EntityType;

    /// Both kinds of spline-fit polyline over a frame `width` wide.
    fn fitted(width: f64) -> [EntityType; 2] {
        let frame = [[0.0, 0.0, 0.0], [width, 0.0, 0.0], [width, 10.0, 5.0], [0.0, 10.0, 5.0]];
        let mut flat = Polyline2D::new();
        flat.vertices =
            frame.iter().map(|c| Vertex2D::new(Vector3::new(c[0], c[1], 0.0))).collect();
        assert!(spline_fit_polyline2d(&mut flat, 3, 8));
        let mut spatial = Polyline3D::new();
        spatial.vertices =
            frame.iter().map(|c| Vertex3DPolyline::from_xyz(c[0], c[1], c[2])).collect();
        spatial.apply_geom_prop("pl3_smooth", "Cubic");
        assert!(spatial.flags.spline_fit);
        [EntityType::Polyline2D(Box::new(flat)), EntityType::Polyline3D(Box::new(spatial))]
    }

    fn points(entity: &EntityType) -> Vec<Vector3> {
        match entity {
            EntityType::Polyline2D(p) => p.vertices.iter().map(|v| v.location).collect(),
            EntityType::Polyline3D(p) => p.vertices.iter().map(|v| v.position).collect(),
            _ => unreachable!(),
        }
    }

    /// The curve is that of the stretched frame, not of its own points moved.
    #[test]
    fn a_spline_fit_polyline_follows_its_stretched_frame() {
        for (mut entity, wanted) in fitted(10.0).into_iter().zip(fitted(15.0)) {
            let moved = stretch_entity_with_predicate(
                &mut entity,
                Handle::NULL,
                &|p| p.x > 5.0,
                &[],
                DVec3::new(5.0, 0.0, 0.0),
            );
            assert!(moved);
            let (got, wanted) = (points(&entity), points(&wanted));
            assert_eq!(got.len(), wanted.len());
            for (a, b) in got.iter().zip(&wanted) {
                assert!((*a - *b).length() < 1e-9, "{a:?} {b:?}");
            }
        }
    }

    /// An area around a piece of the curve holds nothing of the frame.
    #[test]
    fn an_area_on_the_curve_alone_stretches_nothing() {
        for mut entity in fitted(10.0) {
            let before = points(&entity);
            let inside = |p: DVec3| p.x > 5.0 && p.y > 2.0 && p.y < 8.0;
            assert!(before.iter().any(|p| inside(DVec3::new(p.x, p.y, p.z))));
            let delta = DVec3::new(5.0, 0.0, 0.0);
            assert!(!stretch_entity_with_predicate(&mut entity, Handle::NULL, &inside, &[], delta));
            assert_eq!(points(&entity), before);
        }
    }
}
