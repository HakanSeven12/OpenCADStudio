//! One solve of a constraint scope: its rows, what an edit holds still while it
//! runs, and the entities it moves.

use super::write_back::solved_entity;
use super::*;

/// A scope to solve, and what the edit that calls for it holds.
pub(in crate::scene) struct SolveRequest<'a> {
    pub(in crate::scene) document: &'a document::Document,
    pub(in crate::scene) drawing_params: &'a ParameterTable,
    /// The scope's own parameters, read in place of the drawing's when it has any.
    pub(in crate::scene) local_parameters: &'a ParameterTable,
    /// The already-filtered view of the scope's constraints to solve (callers
    /// pass the full set on commit, or just the connected component during a
    /// grip-drag preview) — no cloning of the set is needed.
    pub(in crate::scene) constraints: &'a [&'a ParametricConstraint],
    pub(in crate::scene) driven_refs: &'a [ParametricRef],
    pub(in crate::scene) retain_size: bool,
    pub(in crate::scene) retain_lengths: bool,
    pub(in crate::scene) retained_before: &'a HashMap<Handle, std::sync::Arc<EntityType>>,
    pub(in crate::scene) initial_fixed_refs: &'a [ParametricRef],
    pub(in crate::scene) originals: &'a HashMap<Handle, std::sync::Arc<EntityType>>,
    /// `false` on the per-move preview path, which discards DOF/conflict
    /// results anyway; it then skips the `diagnose`/`classify_redundant` work
    /// (one extra dogleg solve per redundant constraint) and returns an empty
    /// diagnostic result.
    pub(in crate::scene) diagnostics: bool,
}

/// What a solve gives back.
pub(in crate::scene) struct SolvedScope {
    pub(in crate::scene) entities: Vec<(Handle, EntityType)>,
    pub(in crate::scene) dof: usize,
    pub(in crate::scene) conflicts: Vec<(ConstraintId, RedundancyKind)>,
    /// Whether the scope's own constraints hold after the solve.
    pub(in crate::scene) satisfied: bool,
}

/// A line a relation holds along one axis.
#[derive(Clone, Copy)]
struct AxisLine {
    reference: ParametricRef,
    line: GLine,
    vertical: bool,
}

struct ScopeSolve<'a> {
    request: &'a SolveRequest<'a>,
    params: &'a ParameterTable,
    /// Drawing order for the solve itself; the request's (insertion) order is
    /// what the post-solve smooth/concentric passes see, matching what they
    /// saw when they took the whole set directly.
    constraints: Vec<&'a ParametricConstraint>,
    symmetric: Vec<&'a ParametricConstraint>,
    fixed_refs: Vec<ParametricRef>,
    driven_refs: Vec<ParametricRef>,
    sketch: Sketch<'a>,
    /// Map partition-local kernel rows back to persistent constraint IDs by Rc identity.
    owner: Vec<(Rc<dyn Constraint>, ConstraintId)>,
    /// What stays exactly where it stands during the solve.
    anchors: Vec<ParametricRef>,
}

/// Solve the scope through the kernel and return changed geometry plus diagnostics.
/// Failed solves still return DOF/conflicts, but never write back geometry.
/// Returns `None` when no supported geometry or smooth constraint can be built.
pub(in crate::scene) fn solve_scope(request: &SolveRequest) -> Option<SolvedScope> {
    let mut scope = ScopeSolve::new(request);
    let line_axes = if request.retain_lengths {
        HashMap::new()
    } else {
        constrained_line_axes(&scope.constraints)
    };
    scope.add_user_rows(&line_axes);
    scope.pin_first_picks();

    let has_smooth = scope
        .constraints
        .iter()
        .any(|constraint| constraint.enabled && constraint.kind == ConstraintKind::Smooth);
    let has_spatial_concentric = scope.constraints.iter().any(|constraint| {
        constraint.enabled
            && constraint.kind == ConstraintKind::Concentric
            && !refs_share_supported_plane(request.document, &constraint.refs)
            && concentric_refs_share_plane(request.document, &constraint.refs)
    });
    if scope.sketch.cache.is_empty() && !has_smooth && !has_spatial_concentric {
        return None;
    }

    scope.choose_anchors();
    let equal_followers = scope.follow_equal_sizes();
    let self_sized: HashSet<Handle> =
        scope.constraints.iter().filter_map(|c| entity_sized_by(c)).collect();
    if !request.retain_lengths {
        let axis_lines = scope.axis_lines(line_axes);
        let retained_axes = scope.keep_far_sides(&axis_lines, &self_sized);
        scope.keep_on_axes(&axis_lines, &retained_axes);
        scope.hold_far_ends(&axis_lines, &self_sized);
    }
    if request.retain_size {
        scope.retain_sizes(&equal_followers, &self_sized);
    }

    // Arc rules (the doc comment of `parametric_solve`): keep every registered arc's
    // `start`/`end` points consistent with its center/radius/angle,
    // unconditionally — the kernel adds these the moment an arc
    // exists, not only when some `ParametricConstraint` happens to reference
    // its endpoint. Not tracked in `owner`: these are solver-internal
    // bookkeeping, never redundant with anything a user-facing constraint
    // could name, so there's no `ConstraintId` for them to report against.
    status::add_intrinsic_arc_rules(&mut scope.sketch.sys, &scope.sketch.cache);
    scope.keep_ellipse_shapes();
    scope.keep_text_baselines();
    scope.pin_anchors();

    let partitions = scope.sketch.sys.partition();
    // Fixpoint guarantee: a transaction whose resulting document state
    // satisfies every constraint of the scope within the solver's own
    // convergence tolerance is a fixpoint of any correct iterative solver.
    // The solve such a write triggers must be a no-op — never a
    // re-projection of the written state onto a different (e.g. the
    // retained pre-edit) valid configuration, which is how a
    // two-valued tangency could displace a consistent write by the
    // distance between its two solutions. Only the scope's own rows
    // (`owner` — the rows compiled from the scope's parametric
    // constraints) decide this: the temporary pins, size/length
    // retentions and Equal-follow datums below are the solver's
    // instrumentation for genuinely violated interactive solves, and a
    // state whose rows are all zero needs none of them. Smooth and
    // out-of-plane Concentric refine outside this 2D system (they run in
    // the result phase after it), so scopes carrying them keep their
    // current flow exactly. The gate is route-independent (no caller-route
    // conjuncts): a state whose user rows are all zero is a fixpoint of any
    // iterative solver and holds for every write route — the plugin's
    // transactions included — while the ONE live exception is an actively
    // driven drag (`driven_refs` non-empty): the grip re-alignment the
    // implied-axis machinery owes the cursor must still run even when the
    // written state satisfies every user constraint, because the machinery
    // - not the rows - carries the drag semantics there.
    let scope_is_a_fixpoint = !has_smooth
        && !has_spatial_concentric
        && scope.driven_refs.is_empty()
        && scope
            .owner
            .iter()
            .all(|(constraint, _)| constraint.error(scope.sketch.sys.store()).abs() <= FIXPOINT_TOLF);
    if !scope_is_a_fixpoint {
        for sub in &partitions {
            if solve_dl(sub, scope.sketch.sys.store_mut()) == SolveStatus::Failed {
                solve_lm(sub, scope.sketch.sys.store_mut());
            }
        }
    }
    // DOF/conflict diagnostics feed only the commit path, which stores them
    // on the set for the status badges; the grip-drag preview discards them,
    // so `diagnostics == false` skips `diagnose` entirely — and with it
    // `classify_redundant`, which runs one full extra dogleg solve per
    // redundant constraint.
    let (dof, conflicts) = if request.diagnostics {
        scope.diagnose(&partitions)
    } else {
        (0, Vec::new())
    };

    let satisfied = scope
        .owner
        .iter()
        .all(|(constraint, _)| constraint.error(scope.sketch.sys.store()).abs() <= SATISFIED_TOL);
    let store = scope.sketch.sys.store();
    let mut entities = Vec::new();
    for (&handle, geom) in &scope.sketch.cache {
        let Some(entity) = request.document.get_entity(handle) else {
            continue;
        };
        entities.extend(solved_entity(entity, geom, store).map(|entity| (handle, entity)));
    }
    apply_smooth_constraints(request.document, request.constraints, &mut entities);
    apply_spatial_concentric_constraints(
        request.document,
        request.constraints,
        &scope.driven_refs,
        request.initial_fixed_refs,
        &mut entities,
    );
    Some(SolvedScope { entities, dof, conflicts, satisfied })
}

/// The entity whose size a driving dimension between its own ends gives.
fn entity_sized_by(c: &ParametricConstraint) -> Option<Handle> {
    let entity = c.refs.first()?.entity;
    (c.enabled
        && c.driving_param.is_some()
        && matches!(
            c.kind,
            ConstraintKind::Distance
                | ConstraintKind::DistanceX
                | ConstraintKind::DistanceY
                | ConstraintKind::DistanceDirected
        )
        && c.refs.len() >= 2
        && c.refs.iter().all(|r| r.entity == entity && r.marker.is_some()))
    .then_some(entity)
}

/// Whether the axes of its two lines say all that `c`, a parallel or a
/// perpendicular relation, does.
fn implied_by_axes(
    sketch: &mut Sketch,
    c: &ParametricConstraint,
    line_axes: &HashMap<ParametricRef, bool>,
) -> bool {
    c.enabled
        && matches!(
            c.kind,
            ConstraintKind::Parallel | ConstraintKind::Perpendicular
        )
        && c.refs.len() == 2
        && c.refs.iter().all(|r| line_axes.contains_key(r))
        && (line_axes[&c.refs[0]] ^ line_axes[&c.refs[1]])
            == (c.kind == ConstraintKind::Perpendicular)
        && refs_share_supported_plane(sketch.document, &c.refs)
        && c.refs.iter().all(|reference| {
            match sketch.geometry(*reference) {
                Some(EntityGeom::Line(_)) => true,
                Some(geometry @ EntityGeom::Polyline { .. }) => reference
                    .segment_index()
                    .and_then(|index| geometry.line_segment(index))
                    .is_some(),
                _ => false,
            }
        })
}

/// The end two objects share by a coincidence, for the tangency `c` of the two.
fn shared_end(
    constraints: &[&ParametricConstraint],
    c: &ParametricConstraint,
) -> Option<ParametricRef> {
    (c.kind == ConstraintKind::Tangent
        && c.refs.len() == 2
        && c.refs[0].entity != c.refs[1].entity
        && c.refs.iter().all(|r| r.marker.is_none()))
    .then(|| {
        constraints.iter().find_map(|connection| {
            (connection.enabled
                && connection.kind == ConstraintKind::Coincident
                && connection.refs.len() == 2
                && connection
                    .refs
                    .iter()
                    .all(|r| matches!(r.marker, Some(0 | 1)))
                && c.refs
                    .iter()
                    .all(|r| connection.refs.iter().any(|p| p.entity == r.entity)))
            .then(|| connection.refs[0])
        })
    })
    .flatten()
}

/// Every point the coincidences in `coincident` hold together with `point`.
fn coincident_group(point: GPoint, coincident: &[(GPoint, GPoint)]) -> Vec<GPoint> {
    let mut points = vec![point];
    let mut cursor = 0;
    while cursor < points.len() {
        for (a, b) in coincident {
            let next = if points[cursor] == *a {
                Some(*b)
            } else if points[cursor] == *b {
                Some(*a)
            } else {
                None
            };
            if let Some(next) = next.filter(|next| !points.contains(next)) {
                points.push(next);
            }
        }
        cursor += 1;
    }
    points
}

/// Where a transformed entity with a relation to an axis stays put.
///
/// A transformed entity with a Horizontal/Vertical relation keeps
/// only its end point where the transform put it; the rest re-aligns
/// to the axis at the retained length (a rotated vertical line stays
/// vertical below its moved end, as in the reference) instead of the
/// whole-entity pin contradicting the axis and failing the solve.
fn axis_pin(
    constraints: &[&ParametricConstraint],
    reference: ParametricRef,
) -> Option<ParametricRef> {
    reference
        .marker
        .is_none()
        .then(|| {
            constraints.iter().find_map(|c| {
                (c.enabled
                    && matches!(
                        c.kind,
                        ConstraintKind::Horizontal | ConstraintKind::Vertical
                    ))
                .then(|| c.refs.iter().find(|r| r.entity == reference.entity))
                .flatten()
                .map(|r| match r.directional_axis() {
                    Some(DirectionalAxis::TextBaseline) => {
                        ParametricRef::point(r.entity, 0)
                    }
                    Some(_) => ParametricRef::center(r.entity),
                    None => ParametricRef::point(
                        r.entity,
                        r.segment_index().map_or(1, |index| index as i32 + 1),
                    ),
                })
            })
        })
        .flatten()
}

impl<'a> ScopeSolve<'a> {
    fn new(request: &'a SolveRequest<'a>) -> Self {
        let constraints = constraints_in_drawing_order(request.document, request.constraints);
        // A persistent Fixed outranks any edit: a point it holds is never a
        // driven grip / STRETCH anchor, and a moved entity it holds gets no
        // temporary whole-entity pin — the Fixed one, targeting the retained
        // original, pulls it back instead (a MOVE leaves a fixed object, or the
        // fixed points of a partly fixed one, where they were).
        let fixed_refs: Vec<ParametricRef> = constraints
            .iter()
            .filter(|c| c.enabled && c.kind == ConstraintKind::Fixed)
            .filter_map(|c| c.refs.first().copied())
            .collect();
        let held_by_fixed = |r: &ParametricRef| {
            fixed_refs.iter().any(|f| {
                f.entity == r.entity
                    && (f.marker.is_none()
                        || f.marker == r.marker
                        || f.segment_index().is_some_and(|index| {
                            matches!(r.marker, Some(marker)
                                if marker == index as i32 || marker == index as i32 + 1)
                        }))
            })
        };
        // A moved entity a Fixed holds only in part gets no temporary pin and
        // no size retention, so its free points simply stay where the
        // edit put them while the fixed ones pull their own coordinates back —
        // a MOVE on a line with one fixed end stretches the line instead of
        // sliding it — and any other constraint on it reconciles the rest.
        let driven_refs: Vec<ParametricRef> = request
            .driven_refs
            .iter()
            .copied()
            .filter(|r| !held_by_fixed(r))
            .collect();
        let symmetric = constraints
            .iter()
            .filter(|constraint| {
                constraint.enabled
                    && constraint.kind == ConstraintKind::Symmetric
                    && constraint.refs.len() == 3
            })
            .copied()
            .collect::<Vec<_>>();
        Self {
            request,
            params: if request.local_parameters.is_empty() {
                request.drawing_params
            } else {
                request.local_parameters
            },
            constraints,
            symmetric,
            fixed_refs,
            driven_refs,
            sketch: Sketch::new(request.document),
            owner: Vec::new(),
            anchors: Vec::new(),
        }
    }

    fn fixed_touches(&self, handle: Handle) -> bool {
        self.fixed_refs.iter().any(|f| f.entity == handle)
    }

    /// The equations of the scope's own constraints.
    fn add_user_rows(&mut self, line_axes: &HashMap<ParametricRef, bool>) {
        for c in &self.constraints {
            if implied_by_axes(&mut self.sketch, c, line_axes) {
                // The implied axis equations replace normalized angle equations,
                // which become ill-conditioned when a dragged edge crosses zero.
                continue;
            }
            let inputs = BuildInputs {
                params: self.params,
                tangent_side: retained_tangent_side(
                    self.request.document,
                    self.request.retained_before,
                    c,
                ),
                tangent_point: shared_end(&self.constraints, c),
                originals: Some(self.request.originals),
            };
            for constraint in self.sketch.equations(c, &inputs) {
                // The row→id map backs the fixpoint gate and
                // `diagnose`/`classify_redundant`; the gate decides whether to
                // solve at all, so it needs every user row even when the
                // diagnostics themselves are not collected.
                self.owner.push((constraint.clone(), c.id));
                self.sketch.sys.add_constraint(constraint);
            }
        }
    }

    /// Ordered two-object constraints use the first pick as a reference for
    /// their initial placement. Temporary Fixed equations stay out of `owner`
    /// and the persistent native graph. Symmetric references are handled as
    /// exact driven anchors, so they are excluded from this approximate
    /// equality-equation path.
    fn pin_first_picks(&mut self) {
        let temporary_fixed_refs = self
            .request
            .initial_fixed_refs
            .iter()
            .copied()
            .filter(|reference| {
                !self
                    .symmetric
                    .iter()
                    .any(|constraint| constraint.refs.contains(reference))
            })
            .collect::<Vec<_>>();
        for reference in temporary_fixed_refs {
            if self.fixed_touches(reference.entity) {
                continue;
            }
            let axis_pin = axis_pin(&self.constraints, reference);
            // A transformed entity whose own end points a driving dimension
            // measures keeps only its second constraint point where the transform
            // put it; the dimension pulls the first end back to its value (a line
            // scaled 2x about its start keeps its d1 by moving that start), as in
            // the reference.
            let dimension_pin = (reference.marker.is_none() && axis_pin.is_none())
                .then(|| {
                    self.constraints
                        .iter()
                        .find(|c| entity_sized_by(c) == Some(reference.entity))
                        .map(|c| c.refs[1])
                })
                .flatten();
            let pinned = axis_pin.or(dimension_pin).unwrap_or(reference);
            // The re-aligned entity keeps the length the transform gave it (a
            // scaled vertical line stays scaled), not its pre-edit length.
            if axis_pin.is_some() {
                self.keep_transformed_length(reference);
            }
            let temporary = ParametricConstraint {
                id: ConstraintId::MAX,
                kind: ConstraintKind::Fixed,
                refs: vec![pinned],
                driving_param: None,
                enabled: true,
                native_origin: None,
                rigid_points: Vec::new(),
                distance_direction_type: distance_direction_type::UNDIRECTED,
                distance_direction: None,
                axis_direction: None,
                angle_sector: angle_sector::PARALLEL_COUNTERCLOCKWISE,
            };
            for constraint in self.sketch.equations(&temporary, &BuildInputs::of(self.params)) {
                self.sketch.sys.add_constraint(constraint);
            }
        }
    }

    fn keep_transformed_length(&mut self, reference: ParametricRef) {
        let segment = reference.segment_index().or_else(|| {
            self.constraints.iter().find_map(|c| {
                c.refs
                    .iter()
                    .find(|r| r.entity == reference.entity)
                    .and_then(|r| r.segment_index())
            })
        });
        let line = self.sketch.geometry(reference).and_then(|geometry| match (&geometry, segment) {
            (EntityGeom::Polyline { .. }, Some(index)) => geometry.line_segment(index),
            (EntityGeom::Line(line) | EntityGeom::Ray(line) | EntityGeom::XLine(line), _) => {
                Some(*line)
            }
            _ => None,
        });
        if let Some(line) = line {
            let length = self.sketch.length(line);
            retain_segment_length(&mut self.sketch.sys, line, length, length);
        }
    }

    fn choose_anchors(&mut self) {
        self.anchors = self.driven_refs.clone();
        for constraint in &self.symmetric {
            if let Some(axis) = constraint.refs.get(2).copied() {
                if !self.anchors.contains(&axis) {
                    self.anchors.push(axis);
                }
            }
            for reference in self.request.initial_fixed_refs {
                if constraint.refs[..2].contains(reference) && !self.anchors.contains(reference) {
                    self.anchors.push(*reference);
                }
            }
        }
    }

    /// Equal: the side that is not being edited follows the other's length
    /// or radius the way the reference does it — its start (a circle its
    /// center) and direction stay and only its end moves — so its size is
    /// not retained, its other points are held and its direction is
    /// kept while the edit lasts. A chain of Equal relations follows along.
    fn follow_equal_sizes(&mut self) -> Vec<ParametricRef> {
        let edited = |handle: Handle| {
            self.driven_refs
                .iter()
                .any(|reference| reference.entity == handle)
                || self
                    .request
                    .initial_fixed_refs
                    .iter()
                    .any(|reference| reference.entity == handle)
        };
        let equal_refs: Vec<(ParametricRef, ParametricRef)> = self
            .constraints
            .iter()
            .filter(|c| c.enabled && c.kind == ConstraintKind::Equal)
            .filter_map(|c| match c.refs.as_slice() {
                [a, b] => Some((*a, *b)),
                _ => None,
            })
            .collect();
        let equal_entities: Vec<(Handle, Handle)> = equal_refs
            .iter()
            .map(|(a, b)| (a.entity, b.entity))
            .collect();
        let mut moving: HashSet<Handle> = self
            .sketch
            .cache
            .keys()
            .copied()
            .filter(|handle| edited(*handle))
            .collect();
        let equal_followers: Vec<ParametricRef> =
            propagate_in_sweep_order(&equal_entities, &mut moving)
                .into_iter()
                .map(|(index, second)| {
                    let (a, b) = equal_refs[index];
                    if second {
                        b
                    } else {
                        a
                    }
                })
                .collect();
        for follower in &equal_followers {
            let Some(geometry) = self.sketch.geometry(*follower) else {
                continue;
            };
            let mut hold = |anchor: ParametricRef| {
                if !self.anchors.contains(&anchor) {
                    self.anchors.push(anchor);
                }
            };
            let line = match &geometry {
                EntityGeom::Line(line) => Some(*line),
                EntityGeom::Polyline { .. } => follower
                    .segment_index()
                    .and_then(|index| geometry.line_segment(index)),
                _ => None,
            };
            match &geometry {
                EntityGeom::Circle(_) | EntityGeom::Arc(_) => {
                    hold(ParametricRef::center(follower.entity));
                }
                EntityGeom::Line(_) => hold(ParametricRef::point(follower.entity, 0)),
                EntityGeom::Polyline { points, .. } => {
                    let moving_vertex = follower
                        .segment_index()
                        .map(|index| (index + 1) % points.len().max(1));
                    for index in (0..points.len()).filter(|index| Some(*index) != moving_vertex) {
                        hold(ParametricRef::point(follower.entity, index as i32));
                    }
                }
                _ => {}
            }
            if let Some(line) = line {
                let [dx, dy] = self.sketch.span(line);
                if dx.hypot(dy) > f64::EPSILON {
                    let datum = GLine {
                        p1: self.sketch.driven_point(0.0, 0.0),
                        p2: self.sketch.driven_point(dx, dy),
                    };
                    let parallel = ParallelConstraint::new(self.sketch.sys.store(), line, datum);
                    self.sketch.add(parallel);
                }
            }
        }
        equal_followers
    }

    /// The lines relations hold along an axis, in drawing order.
    fn axis_lines(&self, line_axes: HashMap<ParametricRef, bool>) -> Vec<AxisLine> {
        let mut axis_lines: Vec<_> = line_axes
            .into_iter()
            .filter_map(|(reference, vertical)| {
                let geometry = self.sketch.cache.get(&reference.entity)?;
                let line = match geometry {
                    EntityGeom::Line(line) => *line,
                    EntityGeom::Polyline { .. } => {
                        geometry.line_segment(reference.segment_index()?)?
                    }
                    _ => return None,
                };
                Some(AxisLine { reference, line, vertical })
            })
            .collect();
        axis_lines.sort_by_key(|axis| {
            (axis.reference.entity.value(), axis.reference.segment_index())
        });
        axis_lines
    }

    /// Hold the side of a line on an axis that lies away from a dragged point.
    /// Returns the axes along which the lines keep their lengths.
    fn keep_far_sides(
        &mut self,
        axis_lines: &[AxisLine],
        self_sized: &HashSet<Handle>,
    ) -> HashSet<bool> {
        let request = self.request;
        let driven_points: Vec<_> = self
            .driven_refs
            .iter()
            .filter_map(|reference| self.sketch.point(*reference))
            .collect();
        let coincident: Vec<_> = self
            .constraints
            .iter()
            .filter(|c| c.enabled && c.kind == ConstraintKind::Coincident)
            .filter_map(|c| {
                let [a, b] = c.refs.as_slice() else {
                    return None;
                };
                Some((self.sketch.point(*a)?, self.sketch.point(*b)?))
            })
            .collect();
        let perpendicular: Vec<_> = self
            .constraints
            .iter()
            .filter(|c| c.enabled && c.kind == ConstraintKind::Perpendicular && c.refs.len() == 2)
            .collect();
        let mut retained_axes = HashSet::new();
        for point in &driven_points {
            let group = coincident_group(*point, &coincident);
            let incident: Vec<_> = axis_lines
                .iter()
                .filter(|AxisLine { line, .. }| group.contains(&line.p1) || group.contains(&line.p2))
                .collect();
            if incident.is_empty() {
                continue;
            }
            let common_corner = perpendicular.iter().any(|c| {
                c.refs
                    .iter()
                    .all(|reference| incident.iter().any(|axis| axis.reference == *reference))
            });
            if common_corner && request.retain_size {
                // The shared right-angle corner carries its two legs together.
                retained_axes.extend([false, true]);
                continue;
            }
            let free_legs: Vec<_> = incident
                .iter()
                .copied()
                .filter(|axis| perpendicular.iter().any(|c| c.refs.contains(&axis.reference)))
                .collect();
            let editable = if free_legs.is_empty() {
                &incident
            } else {
                &free_legs
            };
            retained_axes.extend(
                [false, true]
                    .into_iter()
                    .filter(|axis| !editable.iter().any(|line| line.vertical == *axis)),
            );
            for AxisLine { reference, line, vertical } in editable.iter().copied() {
                let opposite = if group.contains(&line.p1) {
                    line.p2
                } else {
                    line.p1
                };
                // A driving size between the line's own ends owns that span;
                // pinning the far end's along-edge coordinate would fight it.
                if !driven_points.contains(&opposite) && !self_sized.contains(&reference.entity) {
                    let parameter = if *vertical { opposite.y } else { opposite.x };
                    // Only the along-edge coordinate stays fixed. The normal
                    // coordinate follows the grabbed point through the kernel.
                    if let Some(original) = request.retained_before.get(&reference.entity) {
                        let points = crate::scene::dimension_assoc::source_points(original);
                        let start = reference.segment_index().unwrap_or(0);
                        let index = if opposite == line.p1 {
                            start
                        } else {
                            (start + 1) % points.len().max(1)
                        };
                        if let Some(point) = points.get(index) {
                            self.sketch
                                .sys
                                .store_mut()
                                .set(parameter, if *vertical { point.y } else { point.x });
                        }
                    }
                    self.sketch.sys.store_mut().set_driven(parameter, true);
                }
            }
        }
        retained_axes
    }

    fn keep_on_axes(&mut self, axis_lines: &[AxisLine], retained_axes: &HashSet<bool>) {
        for AxisLine { reference, line, vertical } in axis_lines {
            // These implied linear equations remain defined even while an
            // edge crosses zero length; cross-product equations do not.
            let (a, b) = if *vertical {
                (line.p1.x, line.p2.x)
            } else {
                (line.p1.y, line.p2.y)
            };
            self.sketch.add(Equal::new(a, b, 1.0));
            let paired_edge_is_dragged = self.constraints.iter().any(|c| {
                c.enabled
                    && c.kind == ConstraintKind::Parallel
                    && c.refs.contains(reference)
                    && c.refs
                        .iter()
                        .any(|other| other != reference && self.driven_refs.contains(other))
            });
            if paired_edge_is_dragged && !self.driven_refs.contains(reference) {
                // Moving a whole edge changes its separation from the opposite
                // parallel edge, whose normal coordinate remains the reference.
                if let Some(original) = self.request.retained_before.get(&reference.entity) {
                    let points = crate::scene::dimension_assoc::source_points(original);
                    if let Some(point) = points.get(reference.segment_index().unwrap_or(0)) {
                        self.sketch
                            .sys
                            .store_mut()
                            .set(a, if *vertical { point.x } else { point.y });
                        self.sketch.sys.store_mut().set_driven(a, true);
                    }
                }
            }
            if self.request.retain_size && retained_axes.contains(vertical) {
                let Some(original) = self.request.retained_before.get(&reference.entity) else {
                    continue;
                };
                let points = crate::scene::dimension_assoc::source_points(original);
                let index = reference.segment_index().unwrap_or(0);
                let (Some(a), Some(b)) = (
                    points.get(index),
                    points.get(index + 1).or_else(|| points.first()),
                ) else {
                    continue;
                };
                let (a_param, b_param, delta) = if *vertical {
                    (line.p1.y, line.p2.y, b.y - a.y)
                } else {
                    (line.p1.x, line.p2.x, b.x - a.x)
                };
                let target = self.sketch.sys.add_param(delta, true);
                self.sketch.add(Difference::new(a_param, b_param, target));
            }
        }
    }

    fn hold_far_ends(&mut self, axis_lines: &[AxisLine], self_sized: &HashSet<Handle>) {
        for reference in &self.driven_refs {
            let Some(marker @ (0 | 1)) = reference.marker else {
                continue;
            };
            if matches!(
                self.request.document.get_entity(reference.entity),
                Some(EntityType::Line(_))
            ) && !axis_lines
                .iter()
                .any(|axis| axis.reference.entity == reference.entity)
            {
                let opposite = ParametricRef::point(reference.entity, 1 - marker);
                let both_ends_grabbed = self.driven_refs.iter().any(|other| {
                    other.entity == reference.entity
                        && matches!(other.marker, Some(marker) if Some(marker) != reference.marker)
                });
                // A driving size relation owns the span between the line's
                // ends, so a single grab gives way: the far end stays put and
                // the grabbed end is pulled back onto the dimension. A grab
                // that names both ends keeps them exact.
                if self_sized.contains(&reference.entity) && !both_ends_grabbed {
                    self.anchors.retain(|anchor| anchor != reference);
                }
                if !self.anchors.contains(&opposite) {
                    self.anchors.push(opposite);
                }
            }
        }
    }

    /// Grip edits retain radii while connected lines resize to meet their
    /// endpoints. Other edits can retain line lengths as well.
    fn retain_sizes(&mut self, equal_followers: &[ParametricRef], self_sized: &HashSet<Handle>) {
        let retained_before = self.request.retained_before;
        let follower_entities: HashSet<Handle> = equal_followers
            .iter()
            .map(|follower| follower.entity)
            .collect();
        for (handle, geom) in &self.sketch.cache {
            // A Fixed entity's size is whatever its pins say: whole → all
            // pinned anyway, partial → the reference lets it resize (MOVE
            // on a one-end-fixed line shortens it).
            if self.fixed_touches(*handle)
                || self
                    .request
                    .initial_fixed_refs
                    .iter()
                    .any(|reference| reference.entity == *handle && reference.marker.is_none())
                || self.symmetric.iter().any(|constraint| {
                    constraint
                        .refs
                        .get(2)
                        .is_some_and(|axis| axis.entity == *handle)
                })
                || follower_entities.contains(handle)
                || self_sized.contains(handle)
            {
                continue;
            }
            match geom {
                EntityGeom::Line(line) | EntityGeom::TextLine(line)
                    if self.request.retain_lengths =>
                {
                    let current_length = self.sketch.length(*line);
                    let length = retained_before
                        .get(handle)
                        .and_then(|entity| retained_line_length(entity, None))
                        .unwrap_or(current_length);
                    retain_segment_length(&mut self.sketch.sys, *line, current_length, length);
                }
                EntityGeom::Polyline { points, closed, .. } if self.request.retain_lengths => {
                    for index in 0..points.len() {
                        let Some(a) = points.get(index).copied() else {
                            continue;
                        };
                        let b = if let Some(point) = points.get(index + 1).copied() {
                            Some(point)
                        } else if *closed {
                            points.first().copied()
                        } else {
                            None
                        };
                        let Some(b) = b else { continue };
                        let edge = GLine { p1: a, p2: b };
                        let current_length = self.sketch.length(edge);
                        let length = retained_before
                            .get(handle)
                            .and_then(|entity| retained_line_length(entity, Some(index)))
                            .unwrap_or(current_length);
                        retain_segment_length(&mut self.sketch.sys, edge, current_length, length);
                    }
                }
                EntityGeom::Circle(circle) => {
                    let radius = retained_before
                        .get(handle)
                        .and_then(|entity| retained_radius(entity))
                        .unwrap_or_else(|| self.sketch.sys.store().get(circle.rad));
                    let target = self.sketch.sys.add_param(radius, true);
                    self.sketch.sys.add_constraint(Rc::new(Equal::new(circle.rad, target, 1.0)));
                }
                EntityGeom::Arc(arc) => {
                    let radius = retained_before
                        .get(handle)
                        .and_then(|entity| retained_radius(entity))
                        .unwrap_or_else(|| self.sketch.sys.store().get(arc.circle.rad));
                    let target = self.sketch.sys.add_param(radius, true);
                    self.sketch
                        .sys
                        .add_constraint(Rc::new(Equal::new(arc.circle.rad, target, 1.0)));
                }
                EntityGeom::Ellipse(ellipse) => {
                    let (focus_distance, minor_radius) = {
                        let store = self.sketch.sys.store();
                        let dx = store.get(ellipse.focus1.x) - store.get(ellipse.center.x);
                        let dy = store.get(ellipse.focus1.y) - store.get(ellipse.center.y);
                        ((dx * dx + dy * dy).sqrt(), store.get(ellipse.radmin))
                    };
                    let focus_target = self.sketch.sys.add_param(focus_distance, true);
                    let minor_target = self.sketch.sys.add_param(minor_radius, true);
                    self.sketch.sys.add_constraint(Rc::new(P2PDistance::new(
                        ellipse.center,
                        ellipse.focus1,
                        focus_target,
                    )));
                    self.sketch
                        .sys
                        .add_constraint(Rc::new(Equal::new(ellipse.radmin, minor_target, 1.0)));
                }
                _ => {}
            }
        }
    }

    /// Ellipse rules (same motivation as arc rules, different mechanism):
    /// `ocs_constraints::geo::Ellipse` stores `focus1` as an absolute point, not an
    /// offset from `center`. If some constraint (e.g. Concentric) pulls only
    /// on `center` and nothing references `focus1`/`radmin`, the solver
    /// correctly leaves `focus1`'s *absolute* coordinates untouched — but
    /// `center` moved and `focus1` didn't, so the derived vector
    /// `focus1 - center` (which is what `major_axis` direction/length and
    /// `minor_axis_ratio` are actually computed from on write-back) changes
    /// anyway, making the ellipse appear to rotate and reshape even though
    /// no shape parameter was itself pulled on. Most ellipse relations keep
    /// that vector exact. A directional axis relation instead preserves its
    /// length while allowing the vector to rotate into the requested angle.
    fn keep_ellipse_shapes(&mut self) {
        for (handle, geom) in &self.sketch.cache {
            let EntityGeom::Ellipse(el) = geom else {
                continue;
            };
            let symmetric = self.constraints.iter().any(|constraint| {
                constraint.enabled
                    && constraint.kind == ConstraintKind::Symmetric
                    && constraint.refs.get(..2).is_some_and(|references| {
                        references
                            .iter()
                            .any(|reference| reference.entity == *handle && reference.marker.is_none())
                    })
            });
            if symmetric {
                continue;
            }
            let (cx, cy, fx, fy) = {
                let store = self.sketch.sys.store();
                (
                    store.get(el.center.x),
                    store.get(el.center.y),
                    store.get(el.focus1.x),
                    store.get(el.focus1.y),
                )
            };
            let directional = self.turns(*handle, |axis| axis.is_some());
            if directional && !self.request.retain_size {
                let distance = self.sketch.sys.add_param((fx - cx).hypot(fy - cy), true);
                self.sketch
                    .sys
                    .add_constraint(Rc::new(P2PDistance::new(el.center, el.focus1, distance)));
                let minor_value = self.sketch.sys.store().get(el.radmin);
                let minor = self.sketch.sys.add_param(minor_value, true);
                self.sketch.sys.add_constraint(Rc::new(Equal::new(el.radmin, minor, 1.0)));
            } else if !directional {
                let dx = self.sketch.sys.add_param(fx - cx, true);
                let dy = self.sketch.sys.add_param(fy - cy, true);
                self.sketch
                    .sys
                    .add_constraint(Rc::new(Difference::new(el.center.x, el.focus1.x, dx)));
                self.sketch
                    .sys
                    .add_constraint(Rc::new(Difference::new(el.center.y, el.focus1.y, dy)));
            }
        }
    }

    /// Text keeps its displayed baseline rigid during ordinary point edits.
    /// A perpendicular baseline reference keeps only the span length so the
    /// command can rotate the text about its insertion point.
    fn keep_text_baselines(&mut self) {
        for (handle, geom) in &self.sketch.cache {
            let EntityGeom::TextLine(line) = geom else {
                continue;
            };
            let (x1, y1, x2, y2) = {
                let store = self.sketch.sys.store();
                (
                    store.get(line.p1.x),
                    store.get(line.p1.y),
                    store.get(line.p2.x),
                    store.get(line.p2.y),
                )
            };
            let directional = self.turns(*handle, |axis| {
                matches!(axis, Some(DirectionalAxis::TextBaseline))
            });
            if directional && !self.request.retain_size {
                let length = (x2 - x1).hypot(y2 - y1);
                retain_segment_length(&mut self.sketch.sys, *line, length, length);
            } else if !directional {
                let dx = self.sketch.sys.add_param(x2 - x1, true);
                let dy = self.sketch.sys.add_param(y2 - y1, true);
                self.sketch.sys.add_constraint(Rc::new(Difference::new(line.p1.x, line.p2.x, dx)));
                self.sketch.sys.add_constraint(Rc::new(Difference::new(line.p1.y, line.p2.y, dy)));
            }
        }
    }

    /// Whether a relation gives the direction of an axis of `handle` that `axis` accepts.
    fn turns(&self, handle: Handle, axis: impl Fn(Option<DirectionalAxis>) -> bool) -> bool {
        self.constraints.iter().any(|constraint| {
            constraint.enabled
                && matches!(
                    constraint.kind,
                    ConstraintKind::Horizontal
                        | ConstraintKind::Vertical
                        | ConstraintKind::Perpendicular
                )
                && constraint.refs.iter().any(|reference| {
                    reference.entity == handle && axis(reference.directional_axis())
                })
        })
    }

    /// Temporarily make each requested anchor a fixed kernel input. Marking the
    /// geometry parameters as driven keeps them exact and out of the solver's
    /// free-variable list; an approximate equality equation would still allow
    /// visible drift after repeated grip frames.
    fn pin_anchors(&mut self) {
        for reference in &self.anchors {
            if !self.constraints.iter().any(|constraint| {
                constraint
                    .refs
                    .iter()
                    .any(|item| item.entity == reference.entity)
            }) {
                continue;
            }
            for parameter in self.sketch.anchor_params(*reference) {
                self.sketch.sys.store_mut().set_driven(parameter, true);
            }
        }
    }

    /// The degrees of freedom left, and the constraints that say the same or
    /// contradict each other.
    fn diagnose(&self, partitions: &[SubSystem]) -> (usize, Vec<(ConstraintId, RedundancyKind)>) {
        // `System::partition` only includes parameters referenced by a
        // constraint, so an otherwise registered but unconstrained coordinate (e.g. a
        // line's X after only a Horizontal constraint pins its Ys) is invisible
        // to `diagnose` entirely, undercounting DOF. Every such untouched free
        // param is unconstrained on its own, i.e. exactly 1 DOF each — added
        // back here rather than fixed in `ocs_constraints::diagnosis`, which correctly
        // has no opinion on params outside the `SubSystem` it was handed.
        let total_free: usize = self
            .sketch
            .cache
            .values()
            .map(|g| match g {
                EntityGeom::Point(_) => 2,
                EntityGeom::TextLine(_)
                | EntityGeom::Line(_)
                | EntityGeom::Ray(_)
                | EntityGeom::XLine(_) => 4,
                EntityGeom::Polyline { points, arcs, .. } => {
                    points.len() * 2 + arcs.iter().flatten().count() * 5
                }
                EntityGeom::Circle(_) => 3,
                // Raw param count (center×2, rad, start×2, end×2, both
                // angles) — same "raw, not netted against its own
                // constraints" convention as every other arm here. The four
                // arc-rules `CurveValue` constraints (always present, added
                // just above) already reduce this to 5 *effective* DOF through
                // the normal `touched_free`/`diag.dof` accounting below, the
                // same way any other constraint would.
                EntityGeom::Arc(_) => 9,
                EntityGeom::Ellipse(_) => 5,
                EntityGeom::Spline { curve, .. } => curve.poles.len() * 2,
            })
            .sum();
        let touched_free: usize = partitions.iter().map(|s| s.p_size()).sum();
        let mut dof = total_free.saturating_sub(touched_free);
        let mut conflicts: Vec<(ConstraintId, RedundancyKind)> = Vec::new();
        for sub in partitions {
            let diag = ocs_constraints::diagnosis::diagnose(sub, self.sketch.sys.store());
            dof += diag.dof;
            if diag.redundant.is_empty() {
                continue;
            }
            let mut seen = HashSet::new();
            let reportable: Vec<_> = diag
                .redundant
                .iter()
                .copied()
                .filter(|row| {
                    self.owner
                        .iter()
                        .find(|(rc, _)| Rc::ptr_eq(rc, &sub.constraints()[*row]))
                        .is_some_and(|(_, id)| seen.insert(*id))
                })
                .collect();
            let store = self.sketch.sys.store();
            for (row, kind) in
                ocs_constraints::diagnosis::classify_redundant(sub, store, &reportable)
            {
                let row_constraint = &sub.constraints()[row];
                if let Some(&(_, id)) =
                    self.owner.iter().find(|(rc, _)| Rc::ptr_eq(rc, row_constraint))
                {
                    conflicts.push((id, kind));
                }
            }
        }
        (dof, conflicts)
    }
}
