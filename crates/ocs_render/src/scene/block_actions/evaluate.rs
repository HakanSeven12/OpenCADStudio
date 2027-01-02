//! Runs a block's actions for the values its parameters hold: every action in
//! its order over the definition's members, and what they leave published.

use super::*;

/// An action ready to run: its parameter, the frame it acts on and what it does.
pub(super) type Prepared = (Parameter, DVec3, DVec3, crate::entities::transform::EntityTransform);

#[derive(Default)]
pub(super) struct Evaluation<'a> {
    pub(super) rebuild: bool,
    pub(super) discard_on_error: bool,
    pub(super) bases: Option<&'a std::collections::BTreeMap<Handle, DVec3>>,
    pub(super) action_bases: Option<&'a std::collections::BTreeMap<Handle, DVec3>>,
    pub(super) base_changed: bool,
    pub(super) previous_bases: Option<&'a std::collections::BTreeMap<Handle, DVec3>>,
    pub(super) previous_graph: Option<&'a Document>,
    pub(super) previous_values: Option<&'a std::collections::BTreeMap<Handle, DVec3>>,
    pub(super) migrated_inputs: Option<&'a std::collections::BTreeMap<Handle, instance::ParameterFrame>>,
    pub(super) requested: Option<&'a std::collections::BTreeSet<Handle>>,
    pub(super) resolved_frames: Option<&'a mut std::collections::BTreeMap<Handle, instance::ParameterFrame>>,
    pub(super) resolved_active: Option<&'a mut std::collections::BTreeMap<Handle, instance::ParameterFrame>>,
    pub(super) frames: Option<&'a std::collections::BTreeMap<Handle, instance::ParameterFrame>>,
    pub(super) managed_flip: Option<Handle>,
    pub(super) managed_flips: &'a [Handle],
}

/// The frames one parameter's new input is evaluated with, and where the
/// frames it leaves are put.
pub struct FramedInput<'a> {
    pub frames: &'a std::collections::BTreeMap<Handle, instance::ParameterFrame>,
    pub action_bases: &'a std::collections::BTreeMap<Handle, DVec3>,
    pub base_changed: bool,
    pub previous_frames: &'a std::collections::BTreeMap<Handle, instance::ParameterFrame>,
    pub resolved_frames: &'a mut std::collections::BTreeMap<Handle, instance::ParameterFrame>,
    pub resolved_active: &'a mut std::collections::BTreeMap<Handle, instance::ParameterFrame>,
    pub managed_flip: Option<Handle>,
    pub managed_flips: &'a [Handle],
}

/// Evaluates a private draft. The caller must discard the draft on error.
pub fn evaluate_framed(
    doc: &mut Document,
    baseline: &Document,
    definition: Handle,
    parameter: Handle,
    input: Value,
    framed: FramedInput<'_>,
) -> Result<bool, &'static str> {
    let FramedInput {
        frames,
        action_bases,
        base_changed,
        previous_frames,
        resolved_frames,
        resolved_active,
        managed_flip,
        managed_flips,
    } = framed;
    let bases = frames
        .iter()
        .map(|(handle, frame)| (*handle, frame.base))
        .collect();
    let previous_bases = previous_frames
        .iter()
        .map(|(handle, frame)| (*handle, frame.base))
        .collect();
    let previous_values = previous_frames
        .iter()
        .map(|(handle, frame)| (*handle, frame.end))
        .collect();
    evaluate_impl(
        doc,
        baseline,
        definition,
        parameter,
        input,
        Evaluation {
            bases: Some(&bases),
            action_bases: Some(action_bases),
            previous_bases: Some(&previous_bases),
            previous_values: Some(&previous_values),
            base_changed,
            resolved_frames: Some(resolved_frames),
            resolved_active: Some(resolved_active),
            frames: Some(frames),
            managed_flip,
            managed_flips,
            discard_on_error: true,
            rebuild: false,
            ..Evaluation::default()
        },
    )
}

/// One reference of a dynamic block: its drawing, its definition and the
/// INSERT itself.
#[derive(Clone, Copy)]
pub struct ReferenceSite<'a> {
    pub doc: &'a Document,
    pub definition: Handle,
    pub insert: Handle,
}

/// Effective input before a bulk update, with the graph that produced it.
#[derive(Clone, Copy)]
pub struct RebuildInputs<'a> {
    pub document: &'a Document,
    pub frames: &'a std::collections::BTreeMap<Handle, instance::ParameterFrame>,
    pub values: &'a std::collections::BTreeMap<Handle, DVec3>,
    pub requested: &'a std::collections::BTreeSet<Handle>,
    pub migrated_inputs: Option<&'a std::collections::BTreeMap<Handle, instance::ParameterFrame>>,
}

pub fn rebuild_framed(
    doc: &mut Document,
    baseline: &Document,
    definition: Handle,
    frames: &std::collections::BTreeMap<Handle, instance::ParameterFrame>,
    action_bases: Option<&std::collections::BTreeMap<Handle, DVec3>>,
    previous: Option<RebuildInputs<'_>>,
) -> Result<std::collections::BTreeMap<Handle, instance::ParameterFrame>, &'static str> {
    rebuild_framed_with_flips(
        doc,
        baseline,
        definition,
        frames,
        action_bases,
        previous,
        ManagedFlips::default(),
    )
}

/// The Flip actions their own graph runs during a rebuild, and where the
/// frames the running ones leave are put.
#[derive(Default)]
pub(super) struct ManagedFlips<'a> {
    pub(super) actions: &'a [Handle],
    pub(super) resolved_active:
        Option<&'a mut std::collections::BTreeMap<Handle, instance::ParameterFrame>>,
}

pub(super) fn rebuild_framed_with_flips(
    doc: &mut Document,
    baseline: &Document,
    definition: Handle,
    frames: &std::collections::BTreeMap<Handle, instance::ParameterFrame>,
    action_bases: Option<&std::collections::BTreeMap<Handle, DVec3>>,
    previous: Option<RebuildInputs<'_>>,
    flips: ManagedFlips<'_>,
) -> Result<std::collections::BTreeMap<Handle, instance::ParameterFrame>, &'static str> {
    let Some(p) = all_parameters(baseline, definition).into_iter().next() else {
        return Ok(std::collections::BTreeMap::new());
    };
    let bases = frames
        .iter()
        .map(|(handle, frame)| (*handle, frame.base))
        .collect();
    let previous_bases = previous.map(|p| p.frames.iter().map(|(h, f)| (*h, f.base)).collect());
    let mut resolved_frames = std::collections::BTreeMap::new();
    evaluate_impl(
        doc,
        baseline,
        definition,
        p.handle,
        value(doc, &p)?,
        Evaluation {
            bases: Some(&bases),
            action_bases,
            frames: Some(frames),
            rebuild: true,
            discard_on_error: false,
            base_changed: false,
            previous_bases: previous_bases.as_ref().or(Some(&bases)),
            previous_graph: previous.map(|p| p.document),
            previous_values: previous.map(|p| p.values),
            migrated_inputs: previous.and_then(|p| p.migrated_inputs),
            requested: previous.map(|p| p.requested),
            resolved_frames: Some(&mut resolved_frames),
            resolved_active: flips.resolved_active,
            managed_flip: None,
            managed_flips: flips.actions,
        },
    )?;
    Ok(resolved_frames)
}

pub(super) fn evaluate_impl(
    doc: &mut Document,
    baseline: &Document,
    definition: Handle,
    parameter: Handle,
    input: Value,
    mut evaluation: Evaluation<'_>,
) -> Result<bool, &'static str> {
    let force = evaluation.rebuild;
    let p = placed_parameter(baseline, definition, parameter, evaluation.bases)?;
    let input = settled_input(baseline, definition, &p, input, force)?;
    let chain = chains::Graph::new(baseline, definition)?;
    let previous = value(doc, &p)?;
    if !force
        && !evaluation.base_changed
        && match (previous, input) {
            (Value::Flip(a), Value::Flip(b)) => a == b,
            (Value::Point(a), Value::Point(b)) => a.distance(b) < 1e-10,
            _ => false,
        }
    {
        return Ok(false);
    }
    let previous_chain =
        chains::Graph::new(evaluation.previous_graph.unwrap_or(baseline), definition)?;
    let mut autonomous = previous_chain.autonomous(
        doc,
        evaluation.previous_values,
        evaluation.previous_bases.or(evaluation.bases),
    )?;
    if let Some(migrated) = evaluation.migrated_inputs {
        autonomous.extend(migrated.iter().map(|(handle, frame)| (*handle, *frame)));
    }
    let previous_endpoints = chain.previous_endpoints(doc, evaluation.previous_values);
    // Reference and test edits already own a private draft. All other callers
    // still get an atomic change to their input document.
    let mut staged_copy = (!evaluation.discard_on_error).then(|| doc.clone());
    let staged = staged_copy.as_mut().unwrap_or(doc);
    set_value(staged, &p, input)?;
    let requested = if let Some(requested) = evaluation.requested {
        requested.clone()
    } else if force {
        std::collections::BTreeSet::new()
    } else {
        std::collections::BTreeSet::from([parameter])
    };
    let detached_points =
        detach_points(staged, baseline, definition, &chain, &previous_chain, &autonomous)?;
    let mut active_frames = detached_points
        .iter()
        .map(|(parameter, frame)| (parameter.handle, *frame))
        .collect();
    let chain_values = chain.resolve(
        staged,
        &requested,
        &autonomous,
        &previous_endpoints,
        evaluation.bases,
        &mut active_frames,
    )?;
    if let Some(resolved) = evaluation.resolved_active.as_deref_mut() {
        resolved.extend(
            active_frames
                .iter()
                .map(|(handle, frame)| (*handle, *frame)),
        );
    }
    let baseline_members = authoring::members(baseline, definition)
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    drop_extra_members(staged, definition, &baseline_members);
    let all = actions(baseline, definition);
    let (mut order, successors) = action_schedule(baseline, definition, &all)?;
    flip_graph::order_linked_scales(
        baseline,
        definition,
        &all,
        evaluation.managed_flips,
        &mut order,
    );
    let ordered_arrays = array::Sequence::new(&all, &successors);
    let mut resolved_frames = evaluation.resolved_frames.take();
    let run = ActionRun {
        baseline,
        definition,
        evaluation: &evaluation,
        opposed: opposed_scale_parameters(baseline, &all),
        polar_partners: polar_partners(baseline, &all, &order),
        all,
        order,
        active_frames,
    };
    let mut effects = Effects {
        remaining_array_entities: array::MAX_GENERATED_ENTITIES,
        ..Effects::default()
    };
    for action_idx in run.prepare_order() {
        run.prepare(staged, action_idx, &mut effects)?;
    }
    let parameters_now = all_parameters(baseline, definition);
    run.mark_polar_carried(&parameters_now, &mut effects.carried_whole);
    run.move_carried_axes(&parameters_now, parameter, &mut effects)?;
    run.move_basepoint(staged, &effects)?;
    ordered_arrays.reserve_nested(
        &run.all,
        &run.order,
        &effects.geometric_targets,
        &effects.array_plans,
        &mut effects.remaining_array_entities,
    )?;
    run.evaluate_members(staged, &baseline_members, ordered_arrays, &effects)?;

    let carried_frames = run.carried_frames(
        staged,
        &parameters_now,
        parameter,
        resolved_frames.as_deref(),
        &effects,
    )?;
    for (p, frame) in carried_frames.into_iter().chain(detached_points) {
        if !p.flip {
            set_value(staged, &p, Value::Point(frame.end))?;
        }
        if let Some(frames) = resolved_frames.as_deref_mut() {
            frames.insert(p.handle, frame);
        }
    }
    for (handle, frame) in chain_values {
        if let Some(frames) = resolved_frames.as_deref_mut() {
            frames.insert(handle, frame);
        }
        let p = chain.parameter(handle);
        if !p.flip {
            set_value(staged, p, Value::Point(frame.end))?;
        }
    }
    if let Some(staged) = staged_copy {
        *doc = staged;
    }
    Ok(true)
}

/// The parameter to evaluate, standing at the base `bases` give it.
fn placed_parameter(
    baseline: &Document,
    definition: Handle,
    parameter: Handle,
    bases: Option<&std::collections::BTreeMap<Handle, DVec3>>,
) -> Result<Parameter, &'static str> {
    let base_for = |p: &Parameter| {
        bases
            .and_then(|bases| bases.get(&p.handle))
            .copied()
            .unwrap_or(p.base)
    };
    if authoring::graph(baseline, definition)?.is_none() {
        return Err("The block authoring graph is unavailable.");
    }
    let mut p = all_parameters(baseline, definition)
        .into_iter()
        .find(|p| p.handle == parameter)
        .ok_or("The block parameter is unavailable.")?;
    let base = base_for(&p);
    if !base.is_finite() || (base.z - p.base.z).abs() > 1e-8 {
        return Err("Specify a finite parameter base in the definition plane.");
    }
    p.end += base - p.base;
    p.base = base;
    Ok(p)
}

/// The input of parameter `p` as its value set, its properties table and its
/// kind let it stand. `force` rebuilds saved values, which stay as they are.
fn settled_input(
    baseline: &Document,
    definition: Handle,
    p: &Parameter,
    input: Value,
    force: bool,
) -> Result<Value, &'static str> {
    Ok(match input {
        Value::Frame { .. } => {
            return Err("Evaluate complete parameter frames in a reference context.")
        }
        Value::Flip(_) if !p.flip => return Err("Select a Flip parameter."),
        Value::Point(_) if p.flip => return Err("Use the Flip grip to toggle its state."),
        Value::Point(mut position) => {
            if !position.is_finite() {
                return Err("Specify a finite parameter position.");
            }
            position.z = p.end.z;
            if !force {
                position = constrain_parameter_position(baseline, p, position)?;
            }
            if p.linear {
                let axis = (p.end - p.base).normalize();
                let length = (position - p.base).dot(axis);
                if length < 1e-9 {
                    return Err("Specify a positive parameter length.");
                }
                let mut snapped_length = length;
                if !force {
                    if let Some(table) = crate::scene::block_properties_table::table(baseline, definition)?
                    {
                        if table.must_match
                            && table.columns.iter().any(|column| {
                                column.handle == p.handle
                                    && column
                                        .connection_name
                                        .eq_ignore_ascii_case("UpdatedDistance")
                            })
                        {
                            let values = table
                                .columns
                                .iter()
                                .position(|column| {
                                    column.handle == p.handle
                                        && column
                                            .connection_name
                                            .eq_ignore_ascii_case("UpdatedDistance")
                                })
                                .map(|i| {
                                    table
                                        .rows
                                        .iter()
                                        .filter_map(|r| r.get(i).copied())
                                        .collect::<Vec<_>>()
                                })
                                .unwrap_or_default();
                            if let Some(nearest) = values.iter().copied().min_by(|a, b| {
                                (a - length)
                                    .abs()
                                    .total_cmp(&(b - length).abs())
                                    .then_with(|| a.total_cmp(b))
                            }) {
                                snapped_length = nearest;
                            }
                        }
                    }
                }
                position = p.base + axis * snapped_length;
            }
            if p.rotation {
                let delta = position - p.base;
                if delta.length() < 1e-9 {
                    return Err("Specify a rotation direction away from the parameter base.");
                }
                let mut angle = delta.y.atan2(delta.x);
                if !force {
                    if let Some(table) = crate::scene::block_properties_table::table(baseline, definition)?
                    {
                        if table.must_match {
                            if let Some(col) = table.columns.iter().position(|column| {
                                column.handle == p.handle
                                    && column.connection_name.eq_ignore_ascii_case("UpdatedAngle")
                            }) {
                                if let Some(nearest) = table
                                    .rows
                                    .iter()
                                    .filter_map(|row| row.get(col).copied())
                                    .min_by(|a, b| {
                                        angle_distance(*a, angle)
                                            .total_cmp(&angle_distance(*b, angle))
                                            .then_with(|| a.total_cmp(b))
                                    })
                                {
                                    angle = nearest;
                                }
                            }
                        }
                    }
                }
                position =
                    p.base + DVec3::new(angle.cos(), angle.sin(), 0.0) * p.end.distance(p.base);
            }
            Value::Point(position)
        }
        value => value,
    })
}

/// Put the parameters the chain moved before this edit, and no longer moves,
/// where it left them.
fn detach_points(
    staged: &mut Document,
    baseline: &Document,
    definition: Handle,
    chain: &chains::Graph,
    previous_chain: &chains::Graph,
    autonomous: &std::collections::BTreeMap<Handle, instance::ParameterFrame>,
) -> Result<Vec<(Parameter, instance::ParameterFrame)>, &'static str> {
    let mut detached_points = Vec::new();
    for p in previous_chain
        .receivers()
        .filter(|p| !chain.contains(p.handle))
    {
        if let Some(current) = all_parameters(baseline, definition)
            .into_iter()
            .find(|q| q.handle == p.handle && (q.point || q.linear || q.flip))
        {
            let frame = autonomous[&p.handle];
            if !current.flip {
                set_value(staged, &current, Value::Point(frame.end))?;
            }
            detached_points.push((current, frame));
        }
    }
    Ok(detached_points)
}

/// Take out of `staged` the members the definition does not have.
fn drop_extra_members(
    staged: &mut Document,
    definition: Handle,
    baseline_members: &std::collections::BTreeSet<Handle>,
) {
    let extra_handles = staged
        .entities()
        .filter(|e| {
            e.common().owner_handle == definition && !baseline_members.contains(&e.common().handle)
        })
        .map(|e| e.common().handle)
        .collect::<Vec<_>>();
    for h in extra_handles {
        staged.remove_entity(h);
    }
    if let Some(record) = staged
        .block_records
        .iter_mut()
        .find(|b| b.handle == definition)
    {
        record.entity_handles.retain(|h| {
            baseline_members.contains(h)
                || *h == record.block_entity_handle
                || *h == record.block_end_handle
        });
    }
}

/// The parameters with a dependent Scale action and Stretch actions that move
/// both ways.
fn opposed_scale_parameters(
    baseline: &Document,
    all: &[Action],
) -> std::collections::BTreeSet<i32> {
    let mut directions = std::collections::BTreeMap::new();
    for (handle, _, kind, owner) in all {
        if *kind != Kind::Stretch {
            continue;
        }
        if let Some(ObjectType::DynamicBlock(o)) = baseline.objects.get(handle) {
            if let DynamicBlockData::StretchAction(s) = &o.data {
                let (sin, cos) = s.offsets.angle_offset.sin_cos();
                if sin.abs() < 1e-9 {
                    *directions.entry(*owner).or_insert(0u8) |= if cos < 0.0 { 1 } else { 2 };
                }
            }
        }
    }
    all.iter()
        .filter(|(h, _, kind, owner)| {
            *kind == Kind::Scale && directions.get(owner) == Some(&3)
                && options::base(baseline, *h).is_some_and(|b| b.dependent)
        })
        .map(|a| a.3)
        .collect()
}

/// The grip a Polar Stretch action moves.
fn polar_key(baseline: &Document, action: Handle) -> Option<XyKeyPoint> {
    match baseline.objects.get(&action) {
        Some(ObjectType::DynamicBlock(object)) => match &object.data {
            DynamicBlockData::PolarStretchAction(polar) => stretch::polar_key_point(polar).ok(),
            _ => None,
        },
        _ => None,
    }
}

/// Polar Stretch actions on the two grips of one parameter that carry
/// shared objects, in the order they run (#3570).
fn polar_partners(
    baseline: &Document,
    all: &[Action],
    order: &[usize],
) -> std::collections::BTreeMap<Handle, stretch::PolarPartner> {
    let mut polar_partners = std::collections::BTreeMap::new();
    for (position, &index) in order.iter().enumerate() {
        let (action, binding, kind, id) = all[index];
        if kind != Kind::PolarStretch {
            continue;
        }
        let key = polar_key(baseline, action);
        let partner = |&i: &usize| {
            let (other, other_binding, kind, other_id) = all[i];
            kind == Kind::PolarStretch
                && other_id == id
                && polar_key(baseline, other) != key
                && other_binding
                    .dependencies
                    .iter()
                    .any(|h| binding.dependencies.contains(h))
        };
        let partner = if order[..position].iter().any(partner) {
            stretch::PolarPartner::Moved
        } else if order[position + 1..].iter().any(partner) {
            stretch::PolarPartner::Stays
        } else {
            stretch::PolarPartner::Follows
        };
        polar_partners.insert(action, partner);
    }
    polar_partners
}

/// An action of a definition, as [`actions`] lists it.
type Action<'a> = (Handle, &'a BlockAction, Kind, i32);

/// The actions of a definition that run for one evaluation, and what they read.
struct ActionRun<'a> {
    baseline: &'a Document,
    definition: Handle,
    evaluation: &'a Evaluation<'a>,
    all: Vec<Action<'a>>,
    /// The order the actions run in, as indexes into `all`.
    order: Vec<usize>,
    opposed: std::collections::BTreeSet<i32>,
    polar_partners: std::collections::BTreeMap<Handle, stretch::PolarPartner>,
    active_frames: std::collections::BTreeMap<Handle, instance::ParameterFrame>,
}

/// What the actions do, gathered before any member changes.
#[derive(Default)]
struct Effects {
    affected: std::collections::BTreeSet<Handle>,
    stretch_origins: std::collections::BTreeMap<Handle, DVec3>,
    geometric_targets: std::collections::BTreeMap<Handle, Vec<Handle>>,
    prepared: std::collections::BTreeMap<Handle, Prepared>,
    array_plans: std::collections::BTreeMap<Handle, array::Plan>,
    remaining_array_entities: usize,
    /// Frame offsets transported onto each parameter by earlier Stretch
    /// actions' `codes` bindings: (base point, end point) displacements.
    transported: std::collections::BTreeMap<Handle, (DVec3, DVec3)>,
    /// Parameters a Stretch carries whole (both frame points).
    carried_whole: std::collections::BTreeSet<Handle>,
}

/// What the array actions share while they publish their copies.
struct Arrays {
    ordered: array::Sequence,
    tags: Option<array::Tags>,
    preexisting: Vec<(std::mem::Discriminant<EntityType>, document::types::BoundingBox3D)>,
}

impl ActionRun<'_> {
    fn base_for(&self, p: &Parameter) -> DVec3 {
        self.active_frames
            .get(&p.handle)
            .map(|f| f.base)
            .or_else(|| {
                self.evaluation
                    .bases
                    .and_then(|bases| bases.get(&p.handle))
                    .copied()
            })
            .unwrap_or(p.base)
    }

    /// A Stretch action's secondary (`codes`) bindings transport another
    /// parameter's frame points by this action's delta, so that parameter's
    /// own actions must be prepared after it. Prepare in schedule order
    /// extended with those edges (stable by schedule position; cyclic
    /// leftovers keep schedule order for single-pass evaluation).
    fn prepare_order(&self) -> Vec<usize> {
        let (baseline, definition, all) = (self.baseline, self.definition, &self.all);
        let position: std::collections::BTreeMap<usize, usize> =
            self.order.iter().copied().enumerate().map(|(i, x)| (x, i)).collect();
        let mut edges: std::collections::BTreeMap<usize, Vec<usize>> =
            std::collections::BTreeMap::new();
        let mut indegree = vec![0usize; all.len()];
        let mut seen_edges = std::collections::BTreeSet::new();
        for (i, (handle, _, kind, _)) in all.iter().enumerate() {
            if *kind != Kind::Stretch {
                continue;
            }
            let Some(ObjectType::DynamicBlock(o)) = baseline.objects.get(handle) else {
                continue;
            };
            let DynamicBlockData::StretchAction(s) = &o.data else {
                continue;
            };
            for (code, _, _) in stretch_transports(baseline, definition, s, all[i].3) {
                for (j, (_, _, _, owner_id)) in all.iter().enumerate() {
                    if j != i && *owner_id == code && seen_edges.insert((i, j)) {
                        edges.entry(i).or_default().push(j);
                        indegree[j] += 1;
                    }
                }
            }
        }
        let key = |i: usize| (*position.get(&i).unwrap_or(&i), i);
        let mut ready: std::collections::BTreeSet<(usize, usize)> = (0..all.len())
            .filter(|&i| indegree[i] == 0)
            .map(key)
            .collect();
        let mut out = Vec::with_capacity(all.len());
        while let Some(&k) = ready.iter().next() {
            ready.remove(&k);
            let i = k.1;
            out.push(i);
            if let Some(js) = edges.get(&i) {
                for &j in js {
                    indegree[j] -= 1;
                    if indegree[j] == 0 {
                        ready.insert(key(j));
                    }
                }
            }
        }
        if out.len() == all.len() {
            out
        } else {
            self.order.clone()
        }
    }

    /// Work out what action `action_idx` does, and to which members.
    fn prepare(
        &self,
        staged: &Document,
        action_idx: usize,
        effects: &mut Effects,
    ) -> Result<(), &'static str> {
        let (baseline, definition) = (self.baseline, self.definition);
        let (action_handle, a, kind, id) = &self.all[action_idx];
        self.validate_stretch(*action_handle, *kind)?;
        let dependencies = self.dependencies(staged, action_idx);
        let geometric = targets::geometry(baseline, definition, *kind, *id, &dependencies)?;
        effects.affected.extend(geometric.iter().copied());
        let target_count = geometric.len();
        effects.geometric_targets.insert(*action_handle, geometric);
        if *kind == Kind::Array {
            let plan = self.array_plan(
                staged,
                action_idx,
                target_count,
                &mut effects.remaining_array_entities,
            )?;
            effects.array_plans.insert(*action_handle, plan);
            return Ok(());
        }
        if a.dependencies.is_empty() {
            return Ok(());
        }
        let q = parameters(baseline, definition, *kind)
            .into_iter()
            .find(|p| p.id == *id)
            .ok_or("An action has an unsupported parameter binding.")?;
        if !supported_parameter(baseline, q.handle) {
            return Err("This parameter uses value constraints not supported yet.");
        }
        let (q_ctx, own_base, own_end) = self.own_change(staged, &q, action_idx, effects);
        let ObjectType::DynamicBlock(action_object) = &baseline.objects[action_handle] else {
            unreachable!()
        };
        let transform =
            self.transform(staged, &q, (&q_ctx, own_base, own_end), action_object, *kind)?;
        match &action_object.data {
            DynamicBlockData::MoveAction(m)
                if action_move_delta(&q_ctx, own_base, own_end, &m.connections).is_none() =>
            {
                return Err("This Move action uses options not supported yet.");
            }
            DynamicBlockData::FlipAction(_)
            | DynamicBlockData::RotateAction(_)
            | DynamicBlockData::ScaleAction(_)
                if grip_roles::scalar_mask(&q, &action_object.data) == Some(0) =>
            {
                return Err(match &action_object.data {
                    DynamicBlockData::FlipAction(_) => {
                        "This Flip action uses options not supported yet."
                    }
                    DynamicBlockData::RotateAction(_) => {
                        "This Rotate action uses options not supported yet."
                    }
                    _ => "This Scale action uses options not supported yet.",
                });
            }
            _ => {}
        }
        if *kind == Kind::PolarStretch {
            let (old_length, new_length) =
                (q_ctx.end.distance(q_ctx.base), own_end.distance(own_base));
            if !old_length.is_finite()
                || !new_length.is_finite()
                || old_length <= 1e-9
                || new_length <= 1e-9
            {
                return Err("The Polar parameter needs a nonzero distance.");
            }
        }
        if *kind == Kind::Stretch {
            if let crate::entities::transform::EntityTransform::Translate(delta) = &transform {
                if let DynamicBlockData::StretchAction(s) = &action_object.data {
                    self.transport(s, *id, *delta, effects);
                }
            }
        }
        effects
            .prepared
            .insert(*action_handle, (q_ctx, own_base, own_end, transform));
        Ok(())
    }

    /// Whether a Stretch or Polar Stretch action holds what it needs to run.
    fn validate_stretch(&self, action_handle: Handle, kind: Kind) -> Result<(), &'static str> {
        let (baseline, definition) = (self.baseline, self.definition);
        if kind == Kind::Stretch {
            let ObjectType::DynamicBlock(o) = &baseline.objects[&action_handle] else {
                unreachable!()
            };
            let DynamicBlockData::StretchAction(s) = &o.data else {
                unreachable!()
            };
            stretch::validate(baseline, definition, s)?;
        } else if kind == Kind::PolarStretch {
            let ObjectType::DynamicBlock(o) = &baseline.objects[&action_handle] else {
                unreachable!()
            };
            let DynamicBlockData::PolarStretchAction(s) = &o.data else {
                unreachable!()
            };
            stretch::validate_polar(baseline, definition, s)?;
        }
        Ok(())
    }

    /// The targets an action transforms.
    fn dependencies(
        &self,
        staged: &Document,
        action_idx: usize,
    ) -> std::borrow::Cow<'_, [Handle]> {
        let (baseline, definition, evaluation) = (self.baseline, self.definition, self.evaluation);
        let (action_handle, a, kind, id) = &self.all[action_idx];
        // An inactive Flip has no effect on its targets. Retained drawings may
        // include action/parameter dependencies we cannot transform yet; do not
        // let those inactive links prevent another parameter from evaluating.
        let inactive_flip = *kind == Kind::Flip
            && parameters(baseline, definition, *kind)
                .into_iter()
                .find(|p| p.id == *id)
                .is_some_and(|p| value(staged, &p) == Ok(Value::Flip(false)));
        if inactive_flip
            || evaluation.managed_flip == Some(*action_handle)
            || evaluation.managed_flips.contains(action_handle)
        {
            a.dependencies
                .iter()
                .copied()
                .filter(|h| baseline.get_entity(*h).is_some())
                .collect::<Vec<_>>()
                .into()
        } else {
            a.dependencies.as_slice().into()
        }
    }

    /// The copies an Array action makes of `target_count` members.
    fn array_plan(
        &self,
        staged: &Document,
        action_idx: usize,
        target_count: usize,
        remaining_array_entities: &mut usize,
    ) -> Result<array::Plan, &'static str> {
        let (baseline, definition) = (self.baseline, self.definition);
        let (action_handle, _, _, id) = &self.all[action_idx];
        let ObjectType::DynamicBlock(object) = &baseline.objects[action_handle] else {
            unreachable!()
        };
        let DynamicBlockData::ArrayAction(arr) = &object.data else {
            unreachable!()
        };
        let q = parameters(baseline, definition, Kind::Array)
            .into_iter()
            .find(|p| p.id == *id)
            .ok_or("An action has an unsupported parameter binding.")?;
        if !supported_parameter(baseline, q.handle) {
            return Err("This parameter uses value constraints not supported yet.");
        }
        if arr.column_offset <= 1e-6
            || !arr.column_offset.is_finite()
            || (q.xy && (arr.row_offset <= 1e-6 || !arr.row_offset.is_finite()))
            || grip_roles::scalar_mask(&q, &object.data) == Some(0)
        {
            return Err("This Array action uses options not supported yet.");
        }
        array::Plan::new(
            &q,
            self.base_for(&q),
            current(staged, &q),
            arr,
            target_count,
            remaining_array_entities,
        )
    }

    /// The change of parameter `q` that an action answers to: the frame it is
    /// measured against, and the base and end it takes there.
    fn own_change(
        &self,
        staged: &Document,
        q: &Parameter,
        action_idx: usize,
        effects: &mut Effects,
    ) -> (Parameter, DVec3, DVec3) {
        let (baseline, definition, all) = (self.baseline, self.definition, &self.all);
        let (_, a, kind, id) = &all[action_idx];
        let end = current(staged, q);
        let base = self.base_for(q);
        // When earlier Stretch actions transported this parameter's frame
        // through their `codes` bindings, measure this action's delta
        // against the transported frame: the staged frame's own shape
        // change only. The same applies to a codes-targeted parameter
        // whose cached frame is a pure translation of the definition
        // frame (the transport already baked into the file cache), even
        // when the transporting action runs later in schedule order.
        // Parameters without incoming transports keep the plain
        // definition-relative delta.
        // Opposed stretches sharing a scale pivot act on the change in
        // span. Rotating the base translation with each stretch would
        // shear members selected by more than one of those actions.
        let shared_pivot = q.linear && *kind == Kind::Stretch && self.opposed.contains(id);
        if shared_pivot {
            for target in &a.dependencies {
                effects.stretch_origins.insert(*target, base - q.base);
            }
        }
        let codes_target = all.iter().any(|(h, _, k, source)| {
            *k == Kind::Stretch
                && matches!(
                    baseline.objects.get(h),
                    Some(ObjectType::DynamicBlock(o)) if matches!(
                        &o.data,
                        DynamicBlockData::StretchAction(s)
                            if stretch_transports(baseline, definition, s, *source)
                                .iter()
                                .any(|(code, _, _)| *code == q.id)
                    )
                )
        });
        let transported_off = effects.transported.get(&q.handle).copied().unwrap_or_default();
        // Chain Actions: a parameter an earlier Stretch carried fires its
        // own actions with that movement (#5344); without it, they act on
        // the parameter's own change only.
        let chained = (transported_off.0 != DVec3::ZERO || transported_off.1 != DVec3::ZERO)
            && chains_actions(baseline, q.handle);
        if chained {
            let own_base = base + transported_off.0;
            (q.clone(), own_base, own_base + (end - base) + transported_off.1 - transported_off.0)
        } else if transported_off.0 != DVec3::ZERO
            || transported_off.1 != DVec3::ZERO
            || shared_pivot
            || codes_target
        {
            let mut c = q.clone();
            c.base += transported_off.0;
            c.end += transported_off.1;
            let own_base = c.base;
            let own_end = own_base + (end - base);
            (c, own_base, own_end)
        } else {
            (q.clone(), base, end)
        }
    }

    /// What an action does to a member, for the change of `q` it answers to.
    fn transform(
        &self,
        staged: &Document,
        q: &Parameter,
        (q_ctx, own_base, own_end): (&Parameter, DVec3, DVec3),
        action_object: &document::objects::DynamicBlockObject,
        kind: Kind,
    ) -> Result<crate::entities::transform::EntityTransform, &'static str> {
        let baseline = self.baseline;
        let action_handle = &action_object.handle;
        let move_translation = match &action_object.data {
            DynamicBlockData::MoveAction(move_action) => Some(
                action_move_delta(q_ctx, own_base, own_end, &move_action.connections)
                    .map(|delta| options::displacement(&move_action.offsets, delta))
                    .transpose()?,
            ),
            _ => None,
        };
        Ok(match kind {
            Kind::Move => crate::entities::transform::EntityTransform::Translate(
                move_translation
                    .flatten()
                    .ok_or("This Move action uses unsupported parameter connections.")?,
            ),
            Kind::Stretch => {
                let DynamicBlockData::StretchAction(action) = &action_object.data else {
                    unreachable!()
                };
                let delta = action_move_delta(q_ctx, own_base, own_end, &action.connections)
                    .ok_or("This Stretch action uses unsupported parameter connections.")?;
                crate::entities::transform::EntityTransform::Translate(options::displacement(
                    &action.offsets,
                    delta,
                )?)
            }
            Kind::PolarStretch => {
                crate::entities::transform::EntityTransform::Translate(own_end - q_ctx.end)
            }
            Kind::Rotate => {
                let a = own_end - own_base;
                let b = q_ctx.end - q_ctx.base;
                crate::entities::transform::EntityTransform::Rotate {
                    center: options::pivot(
                        options::base(baseline, *action_handle)
                            .ok_or("The Rotate action base is unavailable.")?,
                        q_ctx.base,
                    )?,
                    axis: DVec3::Z,
                    angle_rad: a.y.atan2(a.x) - b.y.atan2(b.x),
                }
            }
            Kind::Flip => {
                if value(staged, q)? == Value::Flip(false) {
                    crate::entities::transform::EntityTransform::Translate(DVec3::ZERO)
                } else {
                    let (p1, p2) = if let Some(frame) = self.active_frames
                        .get(&q.handle)
                        .or_else(|| self.evaluation.frames.and_then(|f| f.get(&q.handle)))
                    {
                        (frame.base, frame.end)
                    } else {
                        (q_ctx.base, q_ctx.end)
                    };
                    crate::entities::transform::EntityTransform::Mirror {
                        p1,
                        p2,
                        working_normal: DVec3::Z,
                    }
                }
            }
            Kind::Scale => {
                let factor = own_end.distance(own_base) / q_ctx.end.distance(q_ctx.base);
                if !factor.is_finite() || factor < 1e-9 {
                    return Err("Specify a positive scale distance.");
                }
                crate::entities::transform::EntityTransform::Scale {
                    center: options::pivot(
                        options::base(baseline, *action_handle)
                            .ok_or("The Scale action base is unavailable.")?,
                        q_ctx.base,
                    )?,
                    factor,
                }
            }
            Kind::Array => unreachable!(),
        })
    }

    /// Secondary Stretch bindings (`codes`) carry this action's delta
    /// onto another parameter's frame points (0 = base, 1 = end), so
    /// that parameter's own actions measure against the transported
    /// frame instead of double-counting this movement.
    fn transport(
        &self,
        action: &BlockStretchAction,
        source: i32,
        delta: DVec3,
        effects: &mut Effects,
    ) {
        let (baseline, definition) = (self.baseline, self.definition);
        let params = all_parameters(baseline, definition);
        for (code, base, end) in stretch_transports(baseline, definition, action, source) {
            let Some(tp) = params.iter().find(|p| p.id == code) else {
                continue;
            };
            let entry = effects.transported.entry(tp.handle).or_default();
            if base {
                entry.0 += delta;
            }
            if end {
                entry.1 += delta;
            }
            if base && end {
                effects.carried_whole.insert(tp.handle);
            }
        }
    }

    /// Add the parameters a Polar Stretch carries whole.
    fn mark_polar_carried(
        &self,
        parameters_now: &[Parameter],
        carried_whole: &mut std::collections::BTreeSet<Handle>,
    ) {
        for &index in &self.order {
            let (action, _, kind, _) = self.all[index];
            if kind != Kind::PolarStretch {
                continue;
            }
            if let Some(ObjectType::DynamicBlock(object)) = self.baseline.objects.get(&action) {
                if let DynamicBlockData::PolarStretchAction(polar) = &object.data {
                    for code in &polar.codes {
                        if code.indexes.contains(&0) && code.indexes.contains(&1) {
                            if let Some(p) = parameters_now.iter().find(|p| p.id == code.code) {
                                carried_whole.insert(p.handle);
                            }
                        }
                    }
                }
            }
        }
    }

    /// Where the carrying actions put the definition base of a parameter they
    /// carry whole, and by how much a carrying Polar Stretch turns it now.
    fn carried_base(&self, p: &Parameter, effects: &Effects) -> Result<(DVec3, f64), &'static str> {
        let (baseline, definition, evaluation) = (self.baseline, self.definition, self.evaluation);
        // The definition base goes through the carrying actions in the
        // order they run; the frame's span turns by what each carrying Polar
        // Stretch turns now, against the turn it had before this edit.
        let mut base = p.base;
        let mut turn = 0.;
        for &index in &self.order {
            let (action, _, kind, source) = self.all[index];
            let Some((q, own_base, own_end, transform)) = effects.prepared.get(&action) else {
                continue;
            };
            let Some(ObjectType::DynamicBlock(object)) = baseline.objects.get(&action) else {
                continue;
            };
            match &object.data {
                DynamicBlockData::StretchAction(s) if kind == Kind::Stretch => {
                    let holds = stretch_transports(baseline, definition, s, source)
                        .iter()
                        .any(|(code, base, _)| *code == p.id && *base);
                    if let (true, crate::entities::transform::EntityTransform::Translate(d)) =
                        (holds, transform)
                    {
                        base += *d;
                    }
                }
                DynamicBlockData::PolarStretchAction(polar)
                    if kind == Kind::PolarStretch
                        && polar.codes.iter().any(|c| c.code == p.id) =>
                {
                    base = stretch::polar_point(
                        polar,
                        p.id,
                        base,
                        q.base,
                        q.end,
                        *own_base,
                        *own_end,
                        self.polar_partners[&action],
                    )?;
                    let before = match (
                        evaluation.previous_bases.and_then(|b| b.get(&q.handle)),
                        evaluation.previous_values.and_then(|v| v.get(&q.handle)),
                    ) {
                        (Some(b), Some(e)) => *e - *b,
                        _ => q.end - q.base,
                    };
                    let after = *own_end - *own_base;
                    turn += before.cross(after).z.atan2(before.dot(after));
                }
                _ => {}
            }
        }
        // Opposed stretches sharing a scale pivot also shift what they carry
        // by their pivot's move (`stretch_origins`), the parameter included.
        base += effects
            .stretch_origins
            .get(&p.handle)
            .copied()
            .unwrap_or_default();
        Ok((base, turn))
    }

    /// A Flip whose axis another action carries reflects across the axis where
    /// this edit puts it. The saved frame still has it where the last edit
    /// left it, and members went to the wrong side of the move (#5309).
    fn move_carried_axes(
        &self,
        parameters_now: &[Parameter],
        parameter: Handle,
        effects: &mut Effects,
    ) -> Result<(), &'static str> {
        for p in parameters_now.iter().filter(|p| {
            p.flip
                && p.handle != parameter
                && effects.carried_whole.contains(&p.handle)
                && !self.active_frames.contains_key(&p.handle)
        }) {
            let Some(frame) = self.evaluation.frames.and_then(|frames| frames.get(&p.handle)) else {
                continue;
            };
            let (base, turn) = self.carried_base(p, effects)?;
            let end = base + glam::DQuat::from_rotation_z(turn) * (frame.end - frame.base);
            for (_, _, _, transform) in effects
                .prepared
                .values_mut()
                .filter(|(q, ..)| q.handle == p.handle)
            {
                if let crate::entities::transform::EntityTransform::Mirror { p1, p2, .. } = transform {
                    (*p1, *p2) = (base, end);
                }
            }
        }
        Ok(())
    }

    /// Move the block's base point with the actions that carry it.
    fn move_basepoint(&self, staged: &mut Document, effects: &Effects) -> Result<(), &'static str> {
        let (baseline, definition) = (self.baseline, self.definition);
        let Some((handle, baseline_point)) =
            crate::scene::block_basepoint::parameter(baseline, definition)
        else {
            return Ok(());
        };
        let node = baseline_point.parameter.parameter.element.eval.node_id;
        let mut point = v(baseline_point.point);
        for &index in &self.order {
            let (action, binding, kind, _) = self.all[index];
            if !matches!(kind, Kind::Stretch | Kind::Flip | Kind::PolarStretch)
                || !binding.dependencies.contains(&handle)
                || !binding.action_ids.contains(&node)
            {
                continue;
            }
            // A Stretch carries the base point when it binds it explicitly
            // with a (node, [0]) secondary binding, or when its frame holds
            // the point, as it moves any selected object it holds whole.
            // Reference files may list the parameter in dependencies and
            // action_ids with the point outside the frame; it stays put then.
            if kind == Kind::Stretch {
                let bound = matches!(
                    baseline.objects.get(&action),
                    Some(ObjectType::DynamicBlock(o)) if matches!(
                        &o.data,
                        DynamicBlockData::StretchAction(s)
                            if s.codes.iter().any(|c| c.code == node && c.indexes == [0])
                                || stretch::frame_holds(s, v(baseline_point.point))
                    )
                );
                if !bound {
                    continue;
                }
            }
            let (q, base, end, transform) = &effects.prepared[&action];
            if kind == Kind::PolarStretch {
                let Some(ObjectType::DynamicBlock(object)) = baseline.objects.get(&action) else {
                    unreachable!()
                };
                let DynamicBlockData::PolarStretchAction(polar) = &object.data else {
                    unreachable!()
                };
                point = stretch::polar_point(
                    polar,
                    node,
                    point,
                    q.base,
                    q.end,
                    *base,
                    *end,
                    self.polar_partners[&action],
                )?;
                continue;
            }
            match transform {
                crate::entities::transform::EntityTransform::Translate(delta) => point += *delta,
                crate::entities::transform::EntityTransform::Mirror {
                    p1,
                    p2,
                    working_normal,
                } => {
                    point =
                        crate::entities::transform::reflected_point(point, *p1, *p2, *working_normal);
                }
                _ => unreachable!(),
            }
        }
        let Some(ObjectType::DynamicBlock(object)) = staged.objects.get_mut(&handle) else {
            unreachable!()
        };
        let DynamicBlockData::BasePointParameter(basepoint) = &mut object.data else {
            unreachable!()
        };
        if !point.is_finite() {
            return Err("The parameter value produces non-finite geometry.");
        }
        basepoint.point = native(point);
        Ok(())
    }

    /// Run one action on `entity`.
    fn apply(
        &self,
        entity: &mut EntityType,
        action_handle: Handle,
        kind: Kind,
        effects: &Effects,
    ) -> Result<(), &'static str> {
        let baseline = self.baseline;
        let (q, base, end, transform) = &effects.prepared[&action_handle];
        let (base, end) = (*base, *end);
        let ObjectType::DynamicBlock(object) = &baseline.objects[&action_handle] else {
            unreachable!()
        };
        let handle = entity.common().handle;
        let whole_hatch = |frame: &[document::types::Vector2]| {
            baseline.get_entity(handle).is_some_and(|e| stretch::holds_whole_hatch(e, frame))
        };
        match &object.data {
            DynamicBlockData::StretchAction(action) => {
                let crate::entities::transform::EntityTransform::Translate(delta) = transform
                else {
                    unreachable!()
                };
                if whole_hatch(&action.points) {
                    stretch::translate(entity, *delta);
                } else {
                    stretch::apply(entity, action, *delta)?;
                }
            }
            DynamicBlockData::PolarStretchAction(action) => {
                if action.connections.iter().any(|c| c.code != q.id) {
                    return Err("This Polar Stretch action uses a different parameter binding.");
                }
                // Such a hatch is bound by its first corner alone. Without a
                // binding it follows whole: a ring left one of its circles
                // behind (#4965).
                let mut action = std::borrow::Cow::Borrowed(action);
                if whole_hatch(&action.points) {
                    action.to_mut().bindings.retain(|b| b.handle != handle);
                }
                stretch::apply_polar_frame(
                    entity,
                    &action,
                    q.base,
                    q.end,
                    base,
                    end,
                    self.polar_partners[&action_handle],
                )?;
            }
            DynamicBlockData::RotateAction(rotation) if rotation.action.dependent => {
                self.rotate_about_carried_center(entity, action_handle, q, transform, effects);
            }
            // A Flip puts text where the mirror puts its box but keeps it
            // reading the right way, as MIRROR does with MIRRTEXT off (#4965).
            DynamicBlockData::FlipAction(_)
                if matches!(
                    transform,
                    crate::entities::transform::EntityTransform::Mirror { .. }
                ) && !baseline.header.mirror_text =>
            {
                self.flip_with_readable_text(entity, transform);
            }
            _ => crate::entities::dispatch::apply_transform(entity, transform),
        }
        if matches!(kind, Kind::Rotate | Kind::Scale)
            && options::base(baseline, action_handle).is_some_and(|action| action.dependent)
        {
            let translation = if kind == Kind::Scale {
                self.scale_base_shift(action_handle, effects)?
            } else {
                base - q.base
            };
            crate::entities::dispatch::apply_transform(
                entity,
                &crate::entities::transform::EntityTransform::Translate(translation),
            );
        }
        let bounds = entity.as_entity().bounding_box();
        if !v(bounds.min).is_finite() || !v(bounds.max).is_finite() {
            return Err("The parameter value produces non-finite geometry.");
        }
        Ok(())
    }

    /// A preceding Move may have translated both this entity and
    /// the rotation parameter. Rotate around the carried center.
    fn rotate_about_carried_center(
        &self,
        entity: &mut EntityType,
        action_handle: Handle,
        q: &Parameter,
        transform: &crate::entities::transform::EntityTransform,
        effects: &Effects,
    ) {
        let mut carried = DVec3::ZERO;
        for &index in &self.order {
            let (handle, action, kind, _) = self.all[index];
            if handle == action_handle {
                break;
            }
            if kind == Kind::Move
                && action.dependencies.contains(&entity.common().handle)
                && (action.dependencies.contains(&q.handle)
                    || action.dependencies.contains(&q.grip))
            {
                if let Some((_, _, _, crate::entities::transform::EntityTransform::Translate(d))) =
                    effects.prepared.get(&handle)
                {
                    carried += *d;
                }
            }
        }
        let mut moved = transform.clone();
        if let crate::entities::transform::EntityTransform::Rotate { center, .. } = &mut moved {
            *center += carried;
        }
        crate::entities::dispatch::apply_transform(entity, &moved);
    }

    fn flip_with_readable_text(
        &self,
        entity: &mut EntityType,
        transform: &crate::entities::transform::EntityTransform,
    ) {
        let baseline = self.baseline;
        let orient = match entity {
            EntityType::AttributeDefinition(a) => {
                let mut shown = a.clone();
                // A definition is measured by its tag.
                if let Some(text) = reference_text(&a.tag) {
                    shown.tag = text;
                }
                ocs_session::copy_entities::capture_text_orient(
                    &EntityType::AttributeDefinition(shown),
                    baseline,
                )
            }
            _ => ocs_session::copy_entities::capture_text_orient(entity, baseline),
        };
        crate::entities::dispatch::apply_transform(entity, transform);
        if let Some(orient) = orient {
            ocs_session::copy_entities::restore_text_orient(entity, &orient, transform);
        }
    }

    /// How far the base of a dependent Scale action has moved from where the
    /// definition has it.
    fn scale_base_shift(
        &self,
        action_handle: Handle,
        effects: &Effects,
    ) -> Result<DVec3, &'static str> {
        let (baseline, definition, evaluation) = (self.baseline, self.definition, self.evaluation);
        let (q, base, _, transform) = &effects.prepared[&action_handle];
        let base = *base;
        let action_opt = options::base(baseline, action_handle)
            .ok_or("The action base is unavailable.")?;
        let pivot_def = options::pivot(action_opt, q.base)?;
        let action_base = evaluation
            .action_bases
            .and_then(|m| m.get(&action_handle))
            .copied()
            .unwrap_or(base + (pivot_def - q.base));
        let mut translation = action_base - pivot_def;
        // A Move action that also drives this parameter's frame
        // (its action_ids list the parameter node) transports the
        // pivot base in this same evaluation and applies its own
        // translate to the entity; the cached base already
        // includes that transport at cache time, so subtract the
        // previous-frame delta and add back the part a driver
        // scheduled before this Scale still needs.
        let factor = match transform {
            crate::entities::transform::EntityTransform::Scale { factor, .. } => *factor,
            _ => 1.0,
        };
        let scale_pos = self
            .order
            .iter()
            .position(|&i| self.all[i].0 == action_handle);
        for (other_idx, (other_handle, other_action, other_kind, other_owner)) in
            self.all.iter().enumerate()
        {
            if *other_handle == action_handle
                || *other_kind != Kind::Move
                || *other_owner == q.id
            {
                continue;
            }
            if !other_action.action_ids.contains(&q.id) {
                continue;
            }
            let Some((driver_q, _, _, driver_transform)) =
                effects.prepared.get(other_handle)
            else {
                continue;
            };
            let crate::entities::transform::EntityTransform::Translate(delta) =
                driver_transform
            else {
                continue;
            };
            let prev_delta = evaluation
                .previous_values
                .and_then(|values| {
                    all_parameters(baseline, definition)
                        .iter()
                        .find(|p| p.id == *other_owner)
                        .and_then(|driver| values.get(&driver.handle))
                        .map(|prev_end| *prev_end - driver_q.end)
                })
                .unwrap_or(*delta);
            translation -= prev_delta;
            let before = self
                .order
                .iter()
                .position(|&i| i == other_idx)
                .zip(scale_pos)
                .is_some_and(|(o, s)| o < s);
            if before {
                translation += *delta * (1.0 - factor);
            }
        }
        Ok(translation)
    }

    /// Run the actions on every member they reach, and publish the result.
    fn evaluate_members(
        &self,
        staged: &mut Document,
        baseline_members: &std::collections::BTreeSet<Handle>,
        ordered_arrays: array::Sequence,
        effects: &Effects,
    ) -> Result<(), &'static str> {
        let (baseline, definition) = (self.baseline, self.definition);
        let mut arrays = Arrays {
            ordered: ordered_arrays,
            tags: (!effects.array_plans.is_empty()).then(|| array::Tags::new(staged, definition)),
            // Definition members present before this evaluation, for array
            // publishing to skip copies the authoring CAD already materialized.
            preexisting: baseline_members
                .iter()
                .filter_map(|h| baseline.get_entity(*h))
                .map(|e| {
                    (
                        std::mem::discriminant(e),
                        e.as_entity().bounding_box(),
                    )
                })
                .collect(),
        };
        let solved_constraints =
            solve_block_constraint_parameters(baseline, definition, staged, self.evaluation.bases)?;
        for (h, mut solved_entity) in solved_constraints.iter().map(|(h, e)| (*h, e.clone())) {
            if !effects.affected.contains(&h) {
                if let Some(existing) = staged.get_entity_mut(h) {
                    solved_entity.common_mut().invisible = existing.common().invisible;
                    *existing = solved_entity;
                }
            }
        }
        for &h in &effects.affected {
            let entity = solved_constraints
                .get(&h)
                .cloned()
                .or_else(|| baseline.get_entity(h).cloned())
                .ok_or("An action target is unavailable.")?;
            self.evaluate_member(staged, h, entity, effects, &mut arrays)?;
        }
        self.publish_unchained_arrays(staged, effects, &mut arrays)
    }

    /// Run every action on member `h`, `entity` as the definition has it, and
    /// publish it with its array copies.
    fn evaluate_member(
        &self,
        staged: &mut Document,
        h: Handle,
        mut entity: EntityType,
        effects: &Effects,
        arrays: &mut Arrays,
    ) -> Result<(), &'static str> {
        // State flags may have changed through the existing visibility grip.
        if let Some(e) = staged.get_entity(h) {
            entity.common_mut().invisible = e.common().invisible;
        }
        let source_id = authoring::element_id(&entity).map_or(h.value(), |id| id as u64);
        let mut copies: Vec<array::Copy> = Vec::new();
        for &index in &self.order {
            let (action_handle, a, kind, _) = self.all[index];
            // An associative Hatch follows a stretched boundary object even
            // when the action does not list the hatch itself.
            let associated = kind == Kind::Stretch
                && matches!(&entity, EntityType::Hatch(hatch)
                    if hatch.paths.iter().any(|path| {
                        path.boundary_handles
                            .iter()
                            .any(|handle| a.dependencies.contains(handle))
                    }));
            if !a.dependencies.contains(&h) && !associated {
                continue;
            }
            if !supported_for(kind, &entity) {
                return Err("This action contains an unsupported object type.");
            }
            if kind == Kind::Array {
                if !arrays.ordered.contains(index)
                    || !effects.geometric_targets[&action_handle].contains(&h)
                {
                    continue;
                }
                let tags = arrays.tags.as_mut().ok_or("An array target is unavailable.")?;
                let parents: Vec<_> = copies
                    .iter()
                    .enumerate()
                    .filter(|(_, copy)| arrays.ordered.follows(copy.producer, index))
                    .map(|(i, _)| i)
                    .collect();
                for (cell, delta) in effects.array_plans[&action_handle].displacements() {
                    copies.push(array::Copy {
                        entity: array::displaced(&entity, delta)?,
                        producer: index,
                        id: tags.ordered(source_id, action_handle, cell),
                    });
                    for &parent in &parents {
                        let copy = &copies[parent];
                        let generated = array::Copy {
                            entity: array::displaced(&copy.entity, delta)?,
                            producer: index,
                            id: tags.ordered(copy.id as u64, action_handle, cell),
                        };
                        copies.push(generated);
                    }
                }
            } else {
                self.apply(&mut entity, action_handle, kind, effects)?;
                for copy in copies
                    .iter_mut()
                    .filter(|copy| arrays.ordered.follows(copy.producer, index))
                {
                    self.apply(&mut copy.entity, action_handle, kind, effects)?;
                }
            }
        }
        if let Some(delta) = effects.stretch_origins.get(&h) {
            crate::entities::dispatch::apply_transform(
                &mut entity,
                &crate::entities::transform::EntityTransform::Translate(*delta),
            );
        }
        *staged
            .get_entity_mut(h)
            .ok_or("An action target was removed.")? = entity;
        for copy in copies {
            array::publish(
                staged,
                self.definition,
                copy.entity,
                Some(copy.id),
                &arrays.preexisting,
            )?;
        }
        Ok(())
    }

    /// Publish the copies of the arrays no other action follows.
    fn publish_unchained_arrays(
        &self,
        staged: &mut Document,
        effects: &Effects,
        arrays: &mut Arrays,
    ) -> Result<(), &'static str> {
        for (index, (action_handle, _, kind, _)) in self.all.iter().enumerate() {
            if *kind != Kind::Array || arrays.ordered.contains(index) {
                continue;
            }
            for (cell, delta) in effects.array_plans[action_handle].displacements() {
                for target in &effects.geometric_targets[action_handle] {
                    let source = staged
                        .get_entity(*target)
                        .ok_or("An array target is unavailable.")?;
                    let copy = array::displaced(source, delta)?;
                    let id = arrays
                        .tags
                        .as_mut()
                        .ok_or("An array target is unavailable.")?
                        .legacy(source, *action_handle, cell);
                    array::publish(staged, self.definition, copy, id, &arrays.preexisting)?;
                }
            }
        }
        Ok(())
    }

    /// A parameter carried whole by Stretch or Polar Stretch bindings keeps
    /// its own shape and sits where those actions put its definition frame,
    /// as they put the geometry they measure; publish that frame, or its
    /// grips stay behind. That holds for every kind a selection can carry: a
    /// Polar arm, a Rotation or a Flip axis moves along with the Point that
    /// stretches it, and turns with the Polar arm that carries it (#4965).
    fn carried_frames(
        &self,
        staged: &Document,
        parameters_now: &[Parameter],
        parameter: Handle,
        resolved_frames: Option<&std::collections::BTreeMap<Handle, instance::ParameterFrame>>,
        effects: &Effects,
    ) -> Result<Vec<(Parameter, instance::ParameterFrame)>, &'static str> {
        let mut carried_frames = Vec::new();
        for handle in &effects.carried_whole {
            if *handle == parameter
                || resolved_frames.is_some_and(|frames| frames.contains_key(handle))
            {
                continue;
            }
            let Some(p) = parameters_now
                .iter()
                .find(|p| p.handle == *handle && !p.point)
                .cloned()
            else {
                continue;
            };
            let (base, turn) = self.carried_base(&p, effects)?;
            // A Rotation or Flip frame keeps the shape it has now, turned only
            // with the arm that carries it: its angle or axis is its own value.
            let span = if p.rotation || p.flip {
                let Some(frame) = self.evaluation.frames.and_then(|frames| frames.get(handle)) else {
                    continue;
                };
                frame.end - frame.base
            } else {
                current(staged, &p) - self.base_for(&p)
            };
            let span = glam::DQuat::from_rotation_z(turn) * span;
            carried_frames.push((p, instance::ParameterFrame { base, end: base + span }));
        }
        Ok(carried_frames)
    }
}
