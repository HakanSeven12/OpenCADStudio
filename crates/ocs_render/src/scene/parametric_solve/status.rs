use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Unconstrained,
    Partial,
    Full,
    Over,
    Unavailable,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unconstrained => "Unconstrained",
            Self::Partial => "Partially constrained",
            Self::Full => "Fully constrained",
            Self::Over => "Over-constrained",
            Self::Unavailable => "Unavailable",
        }
    }
    fn color_slot(self) -> Option<usize> {
        match self {
            Self::Unconstrained => Some(0),
            Self::Partial => Some(1),
            Self::Full => Some(2),
            Self::Over => Some(3),
            Self::Unavailable => None,
        }
    }
}

#[derive(Default)]
pub struct Cache {
    entry: Option<CacheEntry>,
}

struct CacheEntry {
    definition: Handle,
    epoch: u64,
    constraints: Vec<ParametricConstraint>,
    parameters: ParameterTable,
    local: ParameterTable,
    report: std::sync::Arc<HashMap<Handle, Status>>,
}

pub(in crate::scene) struct Suppress<'a>(&'a std::cell::Cell<bool>, bool);
impl Drop for Suppress<'_> {
    fn drop(&mut self) {
        self.0.set(self.1);
    }
}

impl Scene {
    pub fn constraint_shading_active(&self) -> bool {
        self.block_edit.block_constraint_status_mode
            && self.block_edit.block_edit_block.is_some()
            && !self.block_edit.constraint_status_suppressed.get()
    }

    pub(in crate::scene) fn suppress_constraint_shading(&self) -> Suppress<'_> {
        Suppress(
            &self.block_edit.constraint_status_suppressed,
            self.block_edit.constraint_status_suppressed.replace(true),
        )
    }

    fn invalidate_constraint_display(&self) {
        self.tessellation.resident_wire_sets.borrow_mut().clear();
        self.tessellation.tess_memo.borrow_mut().clear();
        self.tessellation.resident_tess_memo.borrow_mut().clear();
        self.note_resident_memo_drop();
        self.caches.block_defn_cache.borrow_mut().clear();
        self.caches.hatch_cache.borrow_mut().clear();
        self.caches.frozen_hatch_cache.borrow_mut().clear();
        self.caches.mesh_cache.borrow_mut().clear();
        self.caches.frozen_mesh_cache.borrow_mut().clear();
    }

    pub fn set_block_constraint_display(&mut self, enabled: bool, colors: [String; 4]) {
        if self.block_edit.block_constraint_status_mode != enabled
            || self.block_edit.block_constraint_status_colors != colors
        {
            self.block_edit.block_constraint_status_mode = enabled;
            self.block_edit.block_constraint_status_colors = colors;
            self.invalidate_constraint_display();
        }
    }

    pub fn block_constraint_report(
        &self,
        definition: Handle,
    ) -> std::sync::Arc<HashMap<Handle, Status>> {
        let scope = super::super::parametric_constraints::ParametricScope::Block(definition);
        let empty = super::super::parametric_constraints::ParametricConstraintSet::new(scope);
        let set = self
            .session.parametric_constraints
            .iter()
            .find(|set| set.scope == scope)
            .unwrap_or(&empty);
        {
            let cache = self.caches.constraint_status_cache.borrow();
            if let Some(entry) = &cache.entry {
                if entry.definition == definition
                    && entry.epoch == self.epochs.geometry_epoch
                    && entry.constraints == set.constraints
                    && entry.parameters == self.session.named_parameters
                    && entry.local == set.local_parameters
                {
                    return std::sync::Arc::clone(&entry.report);
                }
            }
        }
        let report = std::sync::Arc::new(analyze(&self.session.document, &self.session.named_parameters, set));
        let changed = self
            .caches.constraint_status_cache
            .borrow()
            .entry
            .as_ref()
            .is_none_or(|old| {
                old.definition != definition || old.report.as_ref() != report.as_ref()
            });
        if changed && self.constraint_shading_active() {
            self.invalidate_constraint_display();
        }
        self.caches.constraint_status_cache.borrow_mut().entry = Some(CacheEntry {
            definition,
            epoch: self.epochs.geometry_epoch,
            constraints: set.constraints.clone(),
            parameters: self.session.named_parameters.clone(),
            local: set.local_parameters.clone(),
            report: std::sync::Arc::clone(&report),
        });
        report
    }

    pub(in crate::scene) fn constraint_palette(&self) -> [[f32; 4]; 4] {
        let bg = self.current_bg();
        let foreground = if bg[0] + bg[1] + bg[2] < 1.5 {
            iced::Color::WHITE
        } else {
            iced::Color::BLACK
        };
        std::array::from_fn(|index| {
            let color = display_color(
                &self.block_edit.block_constraint_status_colors[index],
                foreground,
                foreground,
            );
            [color.r, color.g, color.b, color.a]
        })
    }

    pub(in crate::scene) fn constraint_display_color(
        &self,
        report: &HashMap<Handle, Status>,
        handle: Handle,
        palette: &[[f32; 4]; 4],
    ) -> Option<[f32; 4]> {
        let definition = self.block_edit.block_edit_block?;
        if !self.constraint_shading_active()
            || self.session.document.get_entity(handle)?.common().owner_handle != definition
        {
            return None;
        }
        report.get(&handle)?.color_slot().map(|slot| palette[slot])
    }

    pub(in crate::scene) fn shade_constraint_wires(
        &self,
        block: Handle,
        wires: &mut [super::super::WireModel],
    ) {
        if !self.constraint_shading_active() || self.block_edit.block_edit_block != Some(block) {
            return;
        }
        let report = self.block_constraint_report(block);
        let palette = self.constraint_palette();
        for wire in wires {
            if wire
                .bg_adapt
                .as_ref()
                .is_some_and(|style| style.canvas_color)
            {
                continue;
            }
            if let Some(mut color) = Self::handle_from_wire_name(&wire.name)
                .and_then(|handle| self.constraint_display_color(&report, handle, &palette))
            {
                color[3] = wire.color[3];
                wire.color = color;
                wire.bg_adapt = None;
                wire.render_instance = None;
                if !wire.text_verts.is_empty() {
                    for vertex in &mut wire.text_verts {
                        vertex.color = [color[0], color[1], color[2], vertex.color[3]];
                    }
                }
            }
        }
    }

    pub(in crate::scene) fn shade_constraint_meshes(
        &self,
        block: Handle,
        models: &mut [super::super::MeshLodSet],
    ) {
        if !self.constraint_shading_active() || self.block_edit.block_edit_block != Some(block) {
            return;
        }
        let report = self.block_constraint_report(block);
        let palette = self.constraint_palette();
        for model in models {
            let handle = model.instance_handle.or_else(|| {
                model
                    .lods
                    .first()
                    .and_then(|lod| Self::handle_from_wire_name(&lod.name))
            });
            let Some(mut color) =
                handle.and_then(|handle| self.constraint_display_color(&report, handle, &palette))
            else {
                continue;
            };
            color[3] = model.display_color().map_or(1.0, |color| color[3]);
            model.instance_color = Some(color);
            model.edge_color = Some(color);
            model.face_materials.clear();
            if let Some(material) = &mut model.material {
                material.diffuse = color;
            }
            for lod in &mut model.lods {
                lod.color = color;
                lod.triangle_colors.clear();
                lod.triangle_material_handles.clear();
            }
        }
    }

    pub fn block_constraint_entity_status(
        &self,
        definition: Handle,
        entity: Handle,
    ) -> Status {
        if self
            .session.document
            .get_entity(entity)
            .is_none_or(|e| e.common().owner_handle != definition)
        {
            return Status::Unavailable;
        }
        self.block_constraint_report(definition)
            .get(&entity)
            .copied()
            .unwrap_or(Status::Unavailable)
    }
}

fn geometry_parameters(geometry: &EntityGeom) -> Vec<ParamId> {
    let line = |line: &GLine| vec![line.p1.x, line.p1.y, line.p2.x, line.p2.y];
    let arc = |arc: &GArc| {
        vec![
            arc.circle.center.x,
            arc.circle.center.y,
            arc.circle.rad,
            arc.start.x,
            arc.start.y,
            arc.end.x,
            arc.end.y,
            arc.start_angle,
            arc.end_angle,
        ]
    };
    match geometry {
        EntityGeom::Point(point) => vec![point.x, point.y],
        EntityGeom::Line(value)
        | EntityGeom::TextLine(value)
        | EntityGeom::Ray(value)
        | EntityGeom::XLine(value) => line(value),
        EntityGeom::Circle(circle) => vec![circle.center.x, circle.center.y, circle.rad],
        EntityGeom::Arc(value) => arc(value),
        EntityGeom::Ellipse(ellipse) => vec![
            ellipse.center.x,
            ellipse.center.y,
            ellipse.focus1.x,
            ellipse.focus1.y,
            ellipse.radmin,
        ],
        EntityGeom::Polyline { points, arcs, .. } => points
            .iter()
            .flat_map(|p| [p.x, p.y])
            .chain(arcs.iter().flatten().flat_map(|segment| arc(&segment.arc)))
            .collect(),
        EntityGeom::Spline { curve, .. } => curve.poles.iter().flat_map(|p| [p.x, p.y]).collect(),
    }
}

/// The equations of a constraint set on their own, and what they say of its entities.
struct Analysis<'a> {
    sketch: Sketch<'a>,
    owners: Vec<(Rc<dyn Constraint>, &'a ParametricConstraint)>,
    unavailable: HashSet<Handle>,
    over: HashSet<Handle>,
    pinned: HashSet<ParamId>,
}

impl<'a> Analysis<'a> {
    fn add(&mut self, constraint: &'a ParametricConstraint, parameters: &ParameterTable) {
        let mut equations = self.sketch.equations(constraint, &BuildInputs::of(parameters));
        // Fixed holds the complete ellipse. The solve path also retains its
        // focus-to-center offset; include that freedom here without importing
        // the temporary shape-retention equations used during editing.
        if constraint.kind == ConstraintKind::Fixed {
            if let Some(reference) = constraint.refs.first().filter(|r| r.marker.is_none()) {
                if let Some(EntityGeom::Ellipse(ellipse)) = self.sketch.cache.get(&reference.entity) {
                    for parameter in [ellipse.focus1.x, ellipse.focus1.y] {
                        let value = self.sketch.sys.store().get(parameter);
                        let target = self.sketch.sys.add_param(value, true);
                        equations.push(Rc::new(Equal::new(parameter, target, 1.0)));
                    }
                }
            }
        }
        if equations.is_empty()
            || !refs_share_supported_plane(self.sketch.document, &constraint.refs)
        {
            self.unavailable.extend(constraint.refs.iter().map(|r| r.entity));
            return;
        }
        for equation in equations {
            self.owners.push((Rc::clone(&equation), constraint));
            self.sketch.sys.add_constraint(equation);
        }
    }

    /// A text baseline's second point is an orientation guide. Its distance is
    /// fixed by text layout, not an additional editable geometric freedom.
    fn fix_text_lengths(&mut self) {
        for geometry in self.sketch.cache.values() {
            if let EntityGeom::TextLine(line) = geometry {
                let [dx, dy] = self.sketch.span(*line);
                let length = dx.hypot(dy);
                let target = self.sketch.sys.add_param(length, true);
                self.sketch.sys.add_constraint(Rc::new(P2PDistance::new(line.p1, line.p2, target)));
            }
        }
    }

    /// Nothing can be said of the entities `partition` solves for.
    fn give_up(&mut self, partition: &SubSystem) {
        for (handle, geometry) in &self.sketch.cache {
            if geometry_parameters(geometry)
                .iter()
                .any(|p| partition.plist().contains(p))
            {
                self.unavailable.insert(*handle);
            }
        }
    }

    fn solve(&mut self, partitions: &[SubSystem]) {
        for partition in partitions {
            if !partition
                .calc_residual(self.sketch.sys.store())
                .iter()
                .all(|value| value.is_finite())
                || !partition
                    .calc_jacobi(self.sketch.sys.store())
                    .iter()
                    .all(|value| value.is_finite())
            {
                self.give_up(partition);
                continue;
            }
            if solve_dl(partition, self.sketch.sys.store_mut()) == SolveStatus::Failed {
                let _ = solve_lm(partition, self.sketch.sys.store_mut());
            }
        }
    }

    /// Find the parameters the equations of `partition` hold in place and the
    /// constraints that say more than is needed.
    fn judge(&mut self, partition: &SubSystem) {
        let matrix = partition.calc_jacobi(self.sketch.sys.store());
        if !matrix.iter().all(|value| value.is_finite()) {
            self.give_up(partition);
            return;
        }
        if matrix.nrows() != 0 && matrix.ncols() != 0 {
            let tolerance = (matrix.norm() * 1e-10).max(f64::EPSILON);
            let decomposition = matrix.svd(false, true);
            if let Some(vt) = decomposition.v_t {
                // The row-space projector fixes a coordinate only if that
                // coordinate has no component in the Jacobian's null space.
                // One SVD per partition also handles coupled entities without
                // performing a fresh rank decomposition for each object.
                for (column, parameter) in partition.plist().iter().enumerate() {
                    let projection: f64 = decomposition
                        .singular_values
                        .iter()
                        .enumerate()
                        .filter(|(_, value)| **value > tolerance)
                        .map(|(row, _)| vt[(row, column)].powi(2))
                        .sum();
                    if projection >= 1.0 - 1e-8 {
                        self.pinned.insert(*parameter);
                    }
                }
            }
        }
        let diagnosis = ocs_constraints::diagnosis::diagnose(partition, self.sketch.sys.store());
        for row in diagnosis.redundant {
            if let Some((_, owner)) = self
                .owners
                .iter()
                .find(|(equation, _)| Rc::ptr_eq(equation, &partition.constraints()[row]))
            {
                self.over.extend(owner.refs.iter().map(|r| r.entity));
            }
        }
    }

    /// Note the constraints that do not hold after the solve.
    fn note_unmet(&mut self) {
        for (equation, owner) in &self.owners {
            let error = equation.error(self.sketch.sys.store());
            if !error.is_finite() {
                self.unavailable.extend(owner.refs.iter().map(|r| r.entity));
            } else if error.abs() > 1e-6 {
                self.over.extend(owner.refs.iter().map(|r| r.entity));
            }
        }
    }
}

/// Analyze persistent equations in an isolated store, without edit-time pins,
/// write-back, or mutation of the document and constraint set.
pub fn analyze(
    document: &document::Document,
    drawing_parameters: &ParameterTable,
    set: &super::super::parametric_constraints::ParametricConstraintSet,
) -> HashMap<Handle, Status> {
    let parameters = if set.local_parameters.is_empty() {
        drawing_parameters
    } else {
        &set.local_parameters
    };
    let scope = set.scope.owner_handle(document);
    let mut result: HashMap<_, _> = document
        .entities()
        .filter(|entity| {
            entity.common().owner_handle == scope
                && !matches!(
                    entity,
                    EntityType::Block(_) | EntityType::BlockEnd(_) | EntityType::Viewport(_)
                )
        })
        .map(|entity| (entity.common().handle, Status::Unconstrained))
        .collect();
    let mut analysis = Analysis {
        sketch: Sketch::new(document),
        owners: Vec::new(),
        unavailable: HashSet::new(),
        over: HashSet::new(),
        pinned: HashSet::new(),
    };
    for constraint in set.constraints.iter().filter(|c| c.enabled) {
        for reference in &constraint.refs {
            if let Some(status) = result.get_mut(&reference.entity) {
                *status = Status::Partial;
            }
        }
        if constraint.refs.iter().any(|reference| {
            document.get_entity(reference.entity).is_none_or(|entity| {
                entity.common().owner_handle != set.scope.owner_handle(document)
            })
        }) {
            analysis.unavailable.extend(constraint.refs.iter().map(|r| r.entity));
            continue;
        }
        analysis.add(constraint, parameters);
    }
    add_intrinsic_arc_rules(&mut analysis.sketch.sys, &analysis.sketch.cache);
    analysis.fix_text_lengths();
    let partitions = analysis.sketch.sys.partition();
    analysis.solve(&partitions);
    for partition in &partitions {
        analysis.judge(partition);
    }
    analysis.note_unmet();
    let Analysis { sketch, unavailable, over, pinned, .. } = analysis;
    for (handle, geometry) in &sketch.cache {
        let params = geometry_parameters(geometry);
        if !params.is_empty()
            && params
                .iter()
                .all(|p| sketch.sys.store().is_driven(*p) || pinned.contains(p))
        {
            result.insert(*handle, Status::Full);
        }
    }
    for handle in unavailable {
        if let Some(status) = result.get_mut(&handle) {
            *status = Status::Unavailable;
        }
    }
    for handle in over {
        if let Some(status) = result.get_mut(&handle) {
            *status = Status::Over;
        }
    }
    result
}

#[cfg(test)]
mod tests;

pub(super) fn add_intrinsic_arc_rules(sys: &mut System, cache: &HashMap<Handle, EntityGeom>) {
    let add_arc_rules = |sys: &mut System, arc: GArc, sweep: Option<f64>| {
        let curve = Rc::new(arc);
        sys.add_constraint(Rc::new(CurveValue::new(
            arc.start,
            arc.start.x,
            curve.clone(),
            arc.start_angle,
        )));
        sys.add_constraint(Rc::new(CurveValue::new(
            arc.start,
            arc.start.y,
            curve.clone(),
            arc.start_angle,
        )));
        sys.add_constraint(Rc::new(CurveValue::new(
            arc.end,
            arc.end.x,
            curve.clone(),
            arc.end_angle,
        )));
        sys.add_constraint(Rc::new(CurveValue::new(
            arc.end,
            arc.end.y,
            curve,
            arc.end_angle,
        )));
        if let Some(sweep) = sweep {
            let target = sys.add_param(sweep, true);
            sys.add_constraint(Rc::new(Difference::new(
                arc.start_angle,
                arc.end_angle,
                target,
            )));
        }
    };
    for geom in cache.values() {
        match geom {
            EntityGeom::Arc(arc) => add_arc_rules(sys, *arc, None),
            EntityGeom::Polyline { arcs, .. } => {
                for segment in arcs.iter().flatten() {
                    add_arc_rules(sys, segment.arc, Some(segment.sweep));
                }
            }
            _ => {}
        }
    }
}

pub fn display_color(value: &str, by_layer: iced::Color, foreground: iced::Color) -> iced::Color {
    let Some(value) = normalize_color(value) else {
        return foreground;
    };
    match value.as_str() {
        "BYLAYER" => by_layer,
        "BYBLOCK" | "7" => foreground,
        _ if value.starts_with("RGB:") => {
            let channels: Vec<u8> = value[4..]
                .split(',')
                .filter_map(|s| s.parse().ok())
                .collect();
            iced::Color::from_rgb8(channels[0], channels[1], channels[2])
        }
        _ => document::types::aci_table::aci_to_rgb(value.parse().unwrap_or(7))
            .map(|(r, g, b)| iced::Color::from_rgb8(r, g, b))
            .unwrap_or(foreground),
    }
}

pub fn normalize_color(value: &str) -> Option<String> {
    let value = value.trim().to_ascii_uppercase();
    match value.as_str() {
        "BYLAYER" | "BYBLOCK" => Some(value),
        _ if value.starts_with("RGB:") => {
            let channels = value[4..]
                .split(',')
                .map(|v| v.trim().parse::<u8>())
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            (channels.len() == 3)
                .then(|| format!("RGB:{},{},{}", channels[0], channels[1], channels[2]))
        }
        _ => value
            .parse::<u8>()
            .ok()
            .filter(|v| *v > 0)
            .map(|v| v.to_string()),
    }
}
