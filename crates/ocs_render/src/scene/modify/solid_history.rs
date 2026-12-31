//! The construction history of solids: making, joining, replaying and editing it.

use super::*;

/// A surface made again from its sources: a history step, or a body with its
/// data.
type RemadeSurface = Result<
    document::objects::SolidHistoryOperation,
    (ocs_solid::model::Brep, document::entities::SurfaceData),
>;

/// The sources and values an associative action made its surface from.
struct ReadSurface {
    kind: document::objects::AssocSurfaceActionKind,
    /// The profile, or the sections of a loft.
    handles: Vec<Handle>,
    axis: Option<Handle>,
    /// The height of an extrusion, the angle of a revolution.
    amount: f64,
    taper: f64,
}

/// What the associative surface actions of a drawing read, by surface.
#[derive(Default)]
struct SurfaceActions {
    /// The scale and twist expressions of swept surfaces.
    links: Vec<(Handle, [Option<String>; 2])>,
    /// The profile and path of swept surfaces.
    sources: Vec<(Handle, Handle, Handle)>,
    /// The sources of the extruded, revolved and lofted ones.
    others: Vec<(Handle, ReadSurface)>,
}

impl Scene {
    fn record_solid_history_before(&mut self, handle: Handle) {
        if !self.session.is_recording_undo() {
            return;
        }
        for (object_handle, object) in self.session.solid_history_objects(handle) {
            self.session.record_undo_object_before(object_handle, Some(object));
        }
    }

    pub fn create_solid_history(
        &mut self,
        handle: Handle,
        operation: document::objects::SolidHistoryOperation,
    ) -> bool {
        let Some(graph) = self.session.document.create_solid_history(handle, operation) else {
            return false;
        };
        self.session.record_undo_object_before(graph.root, None);
        for node in graph.nodes.into_iter().chain(graph.evaluation_graph) {
            self.session.record_undo_object_before(node, None);
        }
        self.sync_solid_reference_point(handle);
        true
    }

    pub fn append_solid_history(
        &mut self,
        handle: Handle,
        operation: document::objects::SolidHistoryOperation,
    ) -> bool {
        let previous: Vec<Handle> = self
            .session.document
            .solid_history_graph(handle)
            .map(|graph| {
                graph
                    .nodes
                    .into_iter()
                    .chain(graph.evaluation_graph)
                    .collect()
            })
            .unwrap_or_default();
        self.record_solid_history_before(handle);
        let Some(graph) = self.session.document.append_solid_history(handle, operation) else {
            return false;
        };
        // A history saved without an evaluation graph gets one on append.
        for node in graph.nodes.into_iter().chain(graph.evaluation_graph) {
            if !previous.contains(&node) {
                self.session.record_undo_object_before(node, None);
            }
        }
        self.sync_solid_reference_point(handle);
        true
    }

    /// Make `target`'s history the boolean steps that built it: starting from
    /// `first`'s history, each of `steps` joins a solid's history into the
    /// result so far. When `first` is `target` its own history is kept; a
    /// solid with no history starts from its body in `bodies`.
    ///
    /// False, with `target` left without a history, when one of the solids
    /// cannot carry one.
    pub fn join_boolean_histories(
        &mut self,
        target: Handle,
        first: Handle,
        steps: &[(Handle, u8)],
        bodies: &std::collections::HashMap<Handle, ocs_solid::model::Brep>,
    ) -> bool {
        let solids = std::iter::once(target)
            .chain(std::iter::once(first))
            .chain(steps.iter().map(|(handle, _)| *handle))
            .collect::<Vec<_>>();
        let solid = |handle: &Handle| {
            matches!(
                self.session.document.get_entity(*handle),
                Some(EntityType::Solid3D(_))
            )
        };
        if !solids.iter().all(solid) {
            return false;
        }
        for handle in solids.iter().skip(1) {
            if self.session.document.solid_history_graph(*handle).is_some() {
                continue;
            }
            let Some(body) = bodies.get(handle) else {
                return false;
            };
            if !self
                .create_solid_history(*handle, crate::scene::model::solid_history::brep_op(body))
            {
                return false;
            }
        }
        if first != target {
            self.delete_solid_history(target);
            if self.session.is_recording_undo() {
                let before = self.session.document.get_entity_arc(target);
                self.record_undo_before(target, before);
            }
            if !self.copy_solid_history(first, target) {
                return false;
            }
        }
        for &(tool, operation) in steps {
            if !self.merge_solid_history_boolean(target, tool, operation) {
                self.delete_solid_history(target);
                return false;
            }
        }
        true
    }

    fn merge_solid_history_boolean(&mut self, target: Handle, tool: Handle, operation: u8) -> bool {
        let previous: Vec<Handle> = [target, tool]
            .iter()
            .filter_map(|handle| self.session.document.solid_history_graph(*handle))
            .flat_map(|graph| graph.nodes.into_iter().chain(graph.evaluation_graph))
            .collect();
        self.record_solid_history_before(target);
        self.record_solid_history_before(tool);
        if self.session.is_recording_undo() {
            // The tool loses its history link; undo must give it back.
            let before = self.session.document.get_entity_arc(tool);
            self.record_undo_before(tool, before);
        }
        let Some(graph) = self
            .session.document
            .merge_solid_history_boolean(target, tool, operation)
        else {
            return false;
        };
        for node in graph.nodes.into_iter().chain(graph.evaluation_graph) {
            if !previous.contains(&node) {
                self.session.record_undo_object_before(node, None);
            }
        }
        true
    }

    pub fn sync_solid_reference_point(&mut self, handle: Handle) {
        let reference = self
            .session.document
            .solid_history_operations(handle)
            .and_then(|operations| {
                operations
                    .iter()
                    .rev()
                    .find_map(crate::scene::model::solid_history::reference_point)
            });
        let Some(reference) = reference else {
            return;
        };
        let point = document::types::Vector3::new(reference.x, reference.y, reference.z);
        match self.session.document.get_entity_mut(handle) {
            Some(EntityType::Solid3D(entity)) => entity.point_of_reference = point,
            Some(EntityType::Surface(entity)) => entity.point_of_reference = point,
            _ => {}
        }
    }

    pub(super) fn copy_solid_history(&mut self, source: Handle, target: Handle) -> bool {
        let Some(graph) = self.session.document.copy_solid_history(source, target) else {
            return false;
        };
        self.session.record_undo_object_before(graph.root, None);
        for node in graph.nodes.into_iter().chain(graph.evaluation_graph) {
            self.session.record_undo_object_before(node, None);
        }
        true
    }

    pub fn delete_solid_history(&mut self, handle: Handle) {
        if self.session.is_recording_undo() {
            // The codec also clears the entity's history handle. Capture that
            // link before deletion so undo reconnects the restored graph.
            let before = self.session.document.get_entity_arc(handle);
            self.record_undo_before(handle, before);
        }
        self.record_solid_history_before(handle);
        self.session.document.delete_solid_history(handle);
    }

    fn rebuild_history_body(
        &self,
        handle: Handle,
        operation: &document::objects::SolidHistoryOperation,
    ) -> Option<ocs_solid::model::Brep> {
        use document::objects::SolidHistoryOperation;

        match (self.session.document.get_entity(handle)?, operation) {
            (EntityType::Surface(_), SolidHistoryOperation::Extrusion(value)) => {
                ocs_solid::rebuild_extrusion_with_mode(value, true).ok()
            }
            (EntityType::Surface(_), SolidHistoryOperation::Loft(_)) => {
                ocs_solid::rebuild_body(operation).ok()
            }
            (EntityType::Solid3D(_), _) => {
                let mut tree = self.session.document.solid_history_tree(handle)?;
                tree.find_mut(operation.base()?.node_id())?.operation = operation.clone();
                ocs_solid::rebuild_history_tree(&tree).ok()
            }
            _ => None,
        }
    }

    fn history_surface_data(
        &self,
        handle: Handle,
        operation: &document::objects::SolidHistoryOperation,
    ) -> Option<Option<document::entities::SurfaceData>> {
        use document::objects::SolidHistoryOperation;

        match (self.session.document.get_entity(handle)?, operation) {
            (EntityType::Surface(_), SolidHistoryOperation::Extrusion(value)) => {
                crate::scene::model::solid_history::extrusion_surface_data(value).map(Some)
            }
            (EntityType::Surface(_), SolidHistoryOperation::Loft(value)) => {
                let EntityType::Surface(surface) =
                    crate::scene::model::loft_command_model::surface_entity(value)
                else {
                    return None;
                };
                Some(Some(surface.surface_data))
            }
            (EntityType::Solid3D(_), _) => Some(None),
            _ => None,
        }
    }

    /// Swept surfaces linked to scale/twist expressions follow the named
    /// parameters: re-evaluated and rebuilt when a value changes, as the
    /// reference keeps them associative. Returns the surfaces rebuilt.
    pub fn refresh_expression_sweeps(&mut self) -> Vec<Handle> {
        use crate::scene::model::sweep_model;
        let linked = self
            .session.document
            .entities()
            .filter_map(|entity| {
                Some((
                    entity.common().handle,
                    sweep_model::sweep_expressions(entity)?,
                ))
            })
            .collect::<Vec<_>>();
        let mut rebuilt = Vec::new();
        for (handle, [scale, twist]) in linked {
            let Some(entity) = self.session.document.get_entity(handle) else {
                continue;
            };
            let Some(mut record) = sweep_model::surface_sweep_record(entity) else {
                continue;
            };
            let evaluate = |expression: &str| {
                let mut table = self.named_parameters().clone();
                table.set("sweepExpression", expression).ok()?;
                table
                    .resolve("sweepExpression")
                    .ok()
                    .filter(|value| value.is_finite())
            };
            let mut changed = false;
            if let Some(value) = scale.as_deref().and_then(evaluate) {
                changed |= (record.scale_factor - value).abs() > 1e-12;
                record.scale_factor = value;
            }
            if let Some(value) = twist.as_deref().and_then(evaluate).map(f64::to_radians) {
                changed |= (record.twist_angle - value).abs() > 1e-12;
                record.twist_angle = value;
            }
            if !changed {
                continue;
            }
            let Ok(body) = ocs_solid::rebuild_sweep_with_mode(&record, true) else {
                continue;
            };
            let Some(document) = crate::scene::convert::acis_export::solid_to_sat(&body) else {
                continue;
            };
            let Some(display) = self.prepare_solid_model_display(handle, &body) else {
                continue;
            };
            let before = self
                .session.document
                .get_entity(handle)
                .cloned()
                .map(std::sync::Arc::new);
            self.record_undo_before(handle, before);
            if let Some(EntityType::Surface(surface)) = self.session.document.get_entity_mut(handle) {
                surface.acis_data =
                    document::entities::AcisData::from_sat(&document.to_sat_string());
                if let document::entities::SurfaceData::Swept { options, .. } =
                    &mut surface.surface_data
                {
                    options.scale_factor = record.scale_factor;
                    options.twist_angle = record.twist_angle;
                }
            }
            self.register_prepared_solid_model(handle, body, display);
            rebuilt.push(handle);
        }
        rebuilt
    }

    /// Associative swept surfaces follow edits of their profile or path:
    /// swept again from them with the options they were made with. A
    /// surface edited along with its sources keeps its own edit. Returns the
    /// surfaces rebuilt.
    pub fn refresh_associative_sweeps(
        &mut self,
        changes: &[(Handle, crate::scene::ChangeKind)],
    ) -> Vec<(Handle, crate::scene::ChangeKind)> {
        use crate::scene::model::sweep_model;
        let changed = changes
            .iter()
            .filter(|(_, kind)| !matches!(kind, crate::scene::ChangeKind::Removed))
            .map(|(handle, _)| *handle)
            .collect::<rustc_hash::FxHashSet<_>>();
        // Every edit passes through here: a drawing with no associative
        // swept surface (no application registered for them) skips the scan.
        if changed.is_empty()
            || !self
                .session.document
                .app_ids
                .contains(sweep_model::SWEEP_SOURCES_APP)
        {
            return Vec::new();
        }
        let linked = self
            .session.document
            .entities()
            .filter(|entity| matches!(entity, EntityType::Surface(_)))
            .filter_map(|entity| {
                let handle = entity.common().handle;
                let (profile, path) = sweep_model::sweep_sources(entity)?;
                (!changed.contains(&handle)
                    && (changed.contains(&profile) || changed.contains(&path)))
                .then_some((handle, profile, path))
            })
            .collect::<Vec<_>>();
        let mut rebuilt = Vec::new();
        for (handle, profile, path) in linked {
            let (Some(surface), Some(profile), Some(path)) = (
                self.session.document.get_entity(handle),
                self.session.document.get_entity(profile),
                self.session.document.get_entity(path),
            ) else {
                continue;
            };
            let Some((record, body)) = sweep_model::resweep_from_sources(surface, profile, path)
            else {
                continue;
            };
            let EntityType::Surface(fresh) = sweep_model::swept_surface_entity(&record) else {
                continue;
            };
            let Some(document) = crate::scene::convert::acis_export::solid_to_sat(&body) else {
                continue;
            };
            let Some(display) = self.prepare_solid_model_display(handle, &body) else {
                continue;
            };
            let before = self
                .session.document
                .get_entity(handle)
                .cloned()
                .map(std::sync::Arc::new);
            self.record_undo_before(handle, before);
            if let Some(EntityType::Surface(surface)) = self.session.document.get_entity_mut(handle) {
                surface.acis_data =
                    document::entities::AcisData::from_sat(&document.to_sat_string());
                surface.surface_data = fresh.surface_data;
                surface.point_of_reference = fresh.point_of_reference;
            }
            self.register_prepared_solid_model(handle, body, display);
            rebuilt.push((handle, crate::scene::ChangeKind::Modified));
        }
        rebuilt
    }

    /// Associative extruded, revolved and lofted surfaces follow edits of
    /// their sources: made again from them with the values they were made
    /// with. A surface edited along with its sources keeps its own edit.
    /// Returns the surfaces rebuilt.
    pub fn refresh_associative_surfaces(
        &mut self,
        changes: &[(Handle, crate::scene::ChangeKind)],
    ) -> Vec<(Handle, crate::scene::ChangeKind)> {
        use crate::scene::model::surface_sources::{surface_sources, SURFACE_SOURCES_APP};
        let changed = changes
            .iter()
            .filter(|(_, kind)| !matches!(kind, crate::scene::ChangeKind::Removed))
            .map(|(handle, _)| *handle)
            .collect::<rustc_hash::FxHashSet<_>>();
        if changed.is_empty() || !self.session.document.app_ids.contains(SURFACE_SOURCES_APP) {
            return Vec::new();
        }
        let linked = self
            .session.document
            .entities()
            .filter(|entity| matches!(entity, EntityType::Surface(_)))
            .filter_map(|entity| {
                let handle = entity.common().handle;
                let sources = surface_sources(entity)?;
                (!changed.contains(&handle)
                    && sources
                        .handles()
                        .iter()
                        .any(|source| changed.contains(source)))
                .then_some((handle, sources))
            })
            .collect::<Vec<_>>();
        let mut rebuilt = Vec::new();
        for (handle, sources) in linked {
            let made = self.surface_from_sources(handle, &sources);
            let before = self
                .session.document
                .get_entity(handle)
                .cloned()
                .map(std::sync::Arc::new);
            match made {
                Some(Ok(operation)) => {
                    self.record_undo_before(handle, before);
                    if self.rebuild_solid_history(handle, operation) {
                        rebuilt.push((handle, crate::scene::ChangeKind::Modified));
                    }
                }
                Some(Err((body, data))) => {
                    let Some(document) = crate::scene::convert::acis_export::solid_to_sat(&body)
                    else {
                        continue;
                    };
                    let Some(display) = self.prepare_solid_model_display(handle, &body) else {
                        continue;
                    };
                    self.record_undo_before(handle, before);
                    if let Some(EntityType::Surface(surface)) = self.session.document.get_entity_mut(handle)
                    {
                        surface.acis_data =
                            document::entities::AcisData::from_sat(&document.to_sat_string());
                        surface.surface_data = data;
                    }
                    self.register_prepared_solid_model(handle, body, display);
                    rebuilt.push((handle, crate::scene::ChangeKind::Modified));
                }
                None => {}
            }
        }
        rebuilt
    }

    /// The surface `handle` made again from its sources; None when they no
    /// longer make one.
    fn surface_from_sources(
        &self,
        handle: Handle,
        sources: &crate::scene::model::surface_sources::SurfaceSources,
    ) -> Option<RemadeSurface> {
        use crate::scene::model::surface_sources::{axis_points, SurfaceSources};
        use crate::scene::model::sweep_model;
        use document::objects::SolidHistoryOperation;
        let source = |handle: Handle| self.session.document.get_entity(handle).cloned();
        match sources {
            SurfaceSources::Extrude {
                profile,
                height,
                direction,
                taper,
            } => (|| {
                let entity = source(*profile)?;
                let (shape, _) = sweep_model::extrusion_profile_of(&entity)?;
                let direction = match direction {
                    Some(direction) => *direction,
                    None => glam::DVec3::from_array(shape.plane.normal()?) * *height,
                };
                if self.session.document.solid_history_operations(handle).is_some() {
                    return sweep_model::extrusion_history(
                        &entity,
                        None,
                        direction.to_array(),
                        *taper,
                        shape.plane.origin,
                    )
                    .map(Ok);
                }
                let body =
                    sweep_model::extruded_surface(&entity, direction.to_array(), *taper)?;
                let EntityType::Surface(fresh) =
                    crate::scene::model::sweep_model::empty_extruded_surface(
                        direction, *taper,
                    )
                else {
                    return None;
                };
                Some(Err((body, fresh.surface_data)))
            })(),
            SurfaceSources::Revolve {
                profile,
                axis,
                start,
                end,
                angle,
                start_angle,
            } => (|| {
                let entity = source(*profile)?;
                let (start, end) = axis
                    .and_then(|axis| self.session.document.get_entity(axis).and_then(axis_points))
                    .unwrap_or((*start, *end));
                let body = sweep_model::revolved_surface(
                    &entity,
                    start.to_array(),
                    end.to_array(),
                    *angle,
                    *start_angle,
                )?;
                let EntityType::Surface(fresh) =
                    crate::scene::model::sweep_model::empty_revolved_surface(
                        &entity,
                        start,
                        end,
                        *angle,
                        *start_angle,
                    )
                else {
                    return None;
                };
                Some(Err((body, fresh.surface_data)))
            })(),
            SurfaceSources::Loft { sections } => (|| {
                let operations = self.session.document.solid_history_operations(handle)?;
                let mut record =
                    operations
                        .into_iter()
                        .find_map(|operation| match operation {
                            SolidHistoryOperation::Loft(record) => Some(record),
                            _ => None,
                        })?;
                if record.cross_sections.len() != sections.len() {
                    return None;
                }
                record.cross_sections = sections
                    .iter()
                    .map(|section| {
                        source(*section)
                            .as_ref()
                            .and_then(crate::scene::model::loft_command_model::embedded_section)
                    })
                    .collect::<Option<Vec<_>>>()?;
                Some(Ok(SolidHistoryOperation::Loft(record)))
            })(),
        }
    }

    /// Swept surfaces the reference keeps associative to a scale or twist
    /// expression (an associative swept surface action whose value parameter
    /// depends on an expression variable) are linked the same way here.
    pub fn import_sweep_expression_links(&mut self) {
        let SurfaceActions { links, sources, others } = surface_actions(&self.session.document);
        for (surface, profile, path) in sources {
            let Some(entity @ EntityType::Surface(value)) = self.session.document.get_entity(surface)
            else {
                continue;
            };
            if crate::scene::model::sweep_model::sweep_sources(entity).is_some() {
                continue;
            }
            let document::entities::SurfaceData::Swept { options, .. } = &value.surface_data else {
                continue;
            };
            let linked = crate::scene::model::sweep_model::SweepOptions {
                align: options.sweep_alignment_flags == 1,
                bank: options.bank,
                ..crate::scene::model::sweep_model::SweepOptions::default()
            };
            crate::scene::model::sweep_model::link_sweep_sources(
                &mut self.session.document,
                surface,
                profile,
                path,
                &linked,
            );
        }
        for (handle, expressions) in links {
            let Some(entity) = self.session.document.get_entity(handle) else {
                continue;
            };
            if crate::scene::model::sweep_model::sweep_expressions(entity).is_some() {
                continue;
            }
            crate::scene::model::sweep_model::link_sweep_expressions(
                &mut self.session.document,
                handle,
                &expressions,
            );
        }
        // Associative extruded, revolved and lofted surfaces follow their
        // sources here too.
        use crate::scene::model::surface_sources::{link_surface_sources, surface_sources};
        for (surface, read) in others {
            let Some(entity @ EntityType::Surface(value)) = self.session.document.get_entity(surface)
            else {
                continue;
            };
            if surface_sources(entity).is_some() {
                continue;
            }
            let Some(linked) = self.sources_read(read, &value.surface_data) else {
                continue;
            };
            link_surface_sources(&mut self.session.document, surface, &linked);
        }
    }

    /// What a surface with `data` is linked to, for an action that `read` it.
    fn sources_read(
        &self,
        read: ReadSurface,
        data: &document::entities::SurfaceData,
    ) -> Option<crate::scene::model::surface_sources::SurfaceSources> {
        use crate::scene::model::surface_sources::SurfaceSources;
        use document::objects::AssocSurfaceActionKind;
        let ReadSurface { kind, handles, axis, amount, taper } = read;
        Some(match (kind, data) {
            (
                AssocSurfaceActionKind::Extruded,
                document::entities::SurfaceData::Extruded { sweep_vector, .. },
            ) => {
                let profile = handles[0];
                let along = glam::DVec3::new(sweep_vector.x, sweep_vector.y, sweep_vector.z);
                // A direction other than the profile's normal is kept.
                let normal = self
                    .session.document
                    .get_entity(profile)
                    .and_then(|entity| {
                        crate::scene::model::sweep_model::extrusion_profile_of(entity)
                    })
                    .and_then(|(shape, _)| shape.plane.normal())
                    .map(glam::DVec3::from_array);
                let direction = match normal {
                    Some(normal)
                        if (normal * amount - along).length()
                            <= 1e-9 * amount.abs().max(1.0) =>
                    {
                        None
                    }
                    _ if along.length() > 1e-12 => Some(along),
                    _ => None,
                };
                SurfaceSources::Extrude {
                    profile,
                    height: amount,
                    direction,
                    taper,
                }
            }
            (
                AssocSurfaceActionKind::Revolved,
                document::entities::SurfaceData::Revolved {
                    axis_point,
                    axis_vector,
                    start_angle,
                    ..
                },
            ) => {
                let start = glam::DVec3::new(axis_point.x, axis_point.y, axis_point.z);
                SurfaceSources::Revolve {
                    profile: handles[0],
                    axis,
                    start,
                    end: start + glam::DVec3::new(axis_vector.x, axis_vector.y, axis_vector.z),
                    angle: amount,
                    start_angle: *start_angle,
                }
            }
            (AssocSurfaceActionKind::Lofted, _) => SurfaceSources::Loft { sections: handles },
            _ => return None,
        })
    }

    pub fn rebuild_solid_history(
        &mut self,
        handle: Handle,
        operation: document::objects::SolidHistoryOperation,
    ) -> bool {
        let Some(body) = self.rebuild_history_body(handle, &operation) else {
            return false;
        };
        let Some(document) = crate::scene::convert::acis_export::solid_to_sat(&body) else {
            return false;
        };
        let Some(surface_data) = self.history_surface_data(handle, &operation) else {
            return false;
        };
        let Some(display) = self.prepare_solid_model_display(handle, &body) else {
            return false;
        };
        if matches!(
            &operation,
            document::objects::SolidHistoryOperation::Loft(_)
                | document::objects::SolidHistoryOperation::Extrusion(_)
        ) && !display.0.complete
        {
            return false;
        }
        self.record_solid_history_before(handle);
        if self
            .session.document
            .update_solid_history_step(handle, operation)
            .is_none()
        {
            return false;
        }
        match self.session.document.get_entity_mut(handle) {
            Some(EntityType::Solid3D(entity)) => entity.set_sat_document(&document),
            Some(EntityType::Surface(entity)) => {
                entity.acis_data =
                    document::entities::AcisData::from_sat(&document.to_sat_string());
                if let Some(data) = surface_data {
                    if matches!(&data, document::entities::SurfaceData::Extruded { .. }) {
                        entity.kind = document::entities::SurfaceKind::Extruded;
                    }
                    entity.surface_data = data;
                }
            }
            _ => return false,
        }
        self.register_prepared_solid_model(handle, body, display);
        self.previews.solid_history_preview_wires.remove(&handle);
        true
    }

    pub fn finalize_solid_history(&mut self, handle: Handle) -> bool {
        let Some(operation) = self.session.document.solid_history_operation(handle).cloned() else {
            return false;
        };
        let Some(body) = self.rebuild_history_body(handle, &operation) else {
            return false;
        };
        let Some(document) = crate::scene::convert::acis_export::solid_to_sat(&body) else {
            return false;
        };
        let Some(surface_data) = self.history_surface_data(handle, &operation) else {
            return false;
        };
        let Some(display) = self.prepare_solid_model_display(handle, &body) else {
            return false;
        };
        if matches!(
            &operation,
            document::objects::SolidHistoryOperation::Loft(_)
                | document::objects::SolidHistoryOperation::Extrusion(_)
        ) && !display.0.complete
        {
            return false;
        }
        match self.session.document.get_entity_mut(handle) {
            Some(EntityType::Solid3D(entity)) => entity.set_sat_document(&document),
            Some(EntityType::Surface(entity)) => {
                entity.acis_data =
                    document::entities::AcisData::from_sat(&document.to_sat_string());
                if let Some(data) = surface_data {
                    if matches!(&data, document::entities::SurfaceData::Extruded { .. }) {
                        entity.kind = document::entities::SurfaceKind::Extruded;
                    }
                    entity.surface_data = data;
                }
            }
            _ => return false,
        }
        self.register_prepared_solid_model(handle, body, display);
        self.previews.solid_history_preview_wires.remove(&handle);
        true
    }

    fn preview_solid_history(
        &mut self,
        handle: Handle,
        operation: document::objects::SolidHistoryOperation,
    ) -> bool {
        let Some(body) = self.rebuild_history_body(handle, &operation) else {
            return false;
        };
        if self.history_surface_data(handle, &operation).is_none() {
            return false;
        }
        // An operand inside a composite is a step below the active one.
        let active = self
            .session.document
            .solid_history_operation(handle)
            .and_then(|active| active.base())
            .map(|base| base.node_id());
        let updated = if operation.base().map(|base| base.node_id()) == active {
            self.session.document
                .update_solid_history(handle, operation)
                .is_some()
        } else {
            self.session.document
                .update_solid_history_step(handle, operation)
                .is_some()
        };
        if !updated {
            return false;
        }
        let (isoline_counts, planar_isolines) = match self.session.document.get_entity(handle) {
            Some(EntityType::Surface(surface)) => (
                crate::entities::solid3d::surface_isoline_counts(surface),
                crate::entities::solid3d::surface_property_state(surface).isolines,
            ),
            _ => ([0; 2], false),
        };
        self.previews.solid_history_preview_wires.insert(
            handle,
            crate::scene::model::solid_model::grip_preview_wires(
                &body,
                handle,
                isoline_counts,
                planar_isolines,
            ),
        );
        true
    }

    pub(super) fn transform_solid_history(&mut self, handle: Handle, transform: &EntityTransform) -> bool {
        let Some(mut operation) = self.session.document.solid_history_operation(handle).cloned() else {
            return false;
        };
        if !crate::scene::model::solid_history::transform_operation(&mut operation, transform) {
            return false;
        }
        if let EntityTransform::Translate(delta) = transform {
            self.record_solid_history_before(handle);
            let surface_data = match (&operation, self.session.document.get_entity(handle)) {
                (
                    document::objects::SolidHistoryOperation::Extrusion(value),
                    Some(EntityType::Surface(_)),
                ) => {
                    let Some(data) =
                        crate::scene::model::solid_history::extrusion_surface_data(value)
                    else {
                        return false;
                    };
                    Some(data)
                }
                _ => None,
            };
            if self
                .session.document
                .update_solid_history(handle, operation)
                .is_none()
            {
                return false;
            }
            if let (Some(data), Some(EntityType::Surface(entity))) =
                (surface_data, self.session.document.get_entity_mut(handle))
            {
                entity.surface_data = data;
            }
            self.translate_solid_geometry(handle, delta.to_array());
            return true;
        }
        self.rebuild_solid_history(handle, operation)
    }

    pub fn apply_solid_history_choice(&mut self, handle: Handle, field: &str, value: &str) -> bool {
        self.record_solid_history_before(handle);
        let mut created = false;
        if self.session.document.solid_history_graph(handle).is_none() {
            let create = match field {
                crate::scene::model::solid_history::PROP_HISTORY => {
                    value.eq_ignore_ascii_case("Record")
                }
                crate::scene::model::solid_history::PROP_SHOW_HISTORY
                    if self.session.document.header.show_solid_history.clamp(0, 2) == 1 =>
                {
                    value.eq_ignore_ascii_case("Yes")
                }
                _ => return false,
            };
            if !create {
                return false;
            }
            if !matches!(
                self.session.document.get_entity(handle),
                Some(EntityType::Solid3D(_))
            ) {
                return false;
            }
            self.restore_solid_models(&[handle]);
            let Some(body) = self.models.solid_models.get(&handle).cloned() else {
                return false;
            };
            if self.session.is_recording_undo() {
                let before = self.session.document.get_entity_arc(handle);
                self.record_undo_before(handle, before);
            }
            if !self.create_solid_history(
                handle,
                crate::scene::model::solid_history::brep_op(&body),
            ) {
                return false;
            }
            // A solid without a graph was displayed as History=None.
            // Preserve that object state before applying the requested
            // choice, independent of the drawing-wide SOLIDHIST setting.
            crate::scene::model::solid_history::apply_history_choice(
                &mut self.session.document,
                handle,
                crate::scene::model::solid_history::PROP_HISTORY,
                "None",
            );
            created = true;
        }
        let applied = crate::scene::model::solid_history::apply_history_choice(
            &mut self.session.document,
            handle,
            field,
            value,
        );
        if created || applied {
            self.bump_entities(&[(handle, ChangeKind::Modified)]);
        }
        created || applied
    }

    pub(super) fn apply_solid_history_grip(
        &mut self,
        handle: Handle,
        grip_id: usize,
        apply: GripApply,
    ) -> bool {
        let Some(mut operation) =
            crate::scene::model::solid_history::edit_operand(&self.session.document, handle)
                .or_else(|| self.session.document.solid_history_operation(handle).cloned())
        else {
            return false;
        };
        if grip_id == crate::scene::model::solid_history::GRIP_FILLET_RADIUS {
            let document::objects::SolidHistoryOperation::Fillet(value) = &mut operation else {
                return false;
            };
            let Some(radius) = value.radii.first().copied() else {
                return false;
            };
            self.restore_solid_models(&[handle]);
            let Some(definition) = self.models.solid_models.get(&handle).and_then(|body| {
                crate::scene::model::solid_history::fillet_radius_grip(body, radius)
            }) else {
                return false;
            };
            let Some(axis) = definition.axis else {
                return false;
            };
            let change = match apply {
                GripApply::Absolute(world) => (world - definition.world).dot(axis),
                GripApply::Translate(delta) => delta.dot(axis),
            };
            let radius = radius + change;
            if !radius.is_finite() || radius <= 1.0e-6 {
                return false;
            }
            value.radii.clear();
            value.radii.push(radius);
            return self.preview_solid_history(handle, operation);
        }
        if matches!(
            grip_id,
            crate::scene::model::solid_history::GRIP_CHAMFER_DISTANCE1
                | crate::scene::model::solid_history::GRIP_CHAMFER_DISTANCE2
        ) {
            let definitions = {
                let document::objects::SolidHistoryOperation::Chamfer(value) = &operation else {
                    return false;
                };
                crate::scene::model::solid_history::chamfer_distance_grips(
                    &self.session.document,
                    handle,
                    value,
                )
            };
            let Some(definition) = definitions.into_iter().find(|grip| grip.id == grip_id) else {
                return false;
            };
            let Some(axis) = definition.axis else {
                return false;
            };
            let change = match apply {
                GripApply::Absolute(world) => (world - definition.world).dot(axis),
                GripApply::Translate(delta) => delta.dot(axis),
            };
            let document::objects::SolidHistoryOperation::Chamfer(value) = &mut operation else {
                return false;
            };
            let distance = if grip_id == crate::scene::model::solid_history::GRIP_CHAMFER_DISTANCE1
            {
                &mut value.base_distance
            } else {
                &mut value.other_distance
            };
            *distance += change;
            if !distance.is_finite() || *distance <= 1.0e-6 {
                return false;
            }
            return self.preview_solid_history(handle, operation);
        }
        if !crate::scene::model::solid_history::apply_primitive_grip(&mut operation, grip_id, apply)
        {
            return false;
        }
        let Some(operation) = crate::scene::model::solid_history::operand_to_history(
            &self.session.document,
            handle,
            operation,
        ) else {
            return false;
        };
        self.preview_solid_history(handle, operation)
    }

    pub fn apply_solid_history_property(
        &mut self,
        handle: Handle,
        field: &str,
        value: &str,
    ) -> bool {
        let Some(mut operation) = crate::scene::model::solid_history::primitive_property_operation(
            &self.session.document,
            handle,
        ) else {
            return false;
        };
        if !crate::scene::model::solid_history::apply_primitive_property(
            &mut operation,
            field,
            value,
        ) {
            return false;
        }
        let Some(operation) = crate::scene::model::solid_history::operand_to_history(
            &self.session.document,
            handle,
            operation,
        ) else {
            return false;
        };
        self.rebuild_solid_history(handle, operation)
    }

    /// The modeler error code the reference reports when it refuses a sweep
    /// property edit (twist or scale along a path with a corner).
    pub fn solid_history_property_refusal(
        &self,
        handle: Handle,
        field: &str,
        value: &str,
    ) -> Option<u32> {
        let mut operation = crate::scene::model::solid_history::primitive_property_operation(
            &self.session.document,
            handle,
        )?;
        if !crate::scene::model::solid_history::apply_primitive_property(
            &mut operation,
            field,
            value,
        ) {
            return None;
        }
        let document::objects::SolidHistoryOperation::Sweep(record) = &operation else {
            return None;
        };
        ocs_solid::sweep_history_refusal(record)
            .map(crate::scene::model::sweep_model::sweep_refusal_code)
    }

    pub fn apply_solid_position_property(
        &mut self,
        handle: Handle,
        field: &str,
        value: &str,
        plane: crate::entities::transform::WorkingPlane,
    ) -> Option<bool> {
        let axis = match field {
            "s3d_px" | "rgn_px" | "bdy_px" | "srf_px" => 0,
            "s3d_py" | "rgn_py" | "bdy_py" | "srf_py" => 1,
            "s3d_pz" | "rgn_pz" | "bdy_pz" | "srf_pz" => 2,
            _ => return None,
        };
        let Ok(target) = value.trim().parse::<f64>() else {
            return Some(false);
        };
        if !target.is_finite() {
            return Some(false);
        }
        let Some(point) = self
            .session.document
            .get_entity(handle)
            .and_then(crate::entities::solid3d::point_of_reference)
        else {
            return Some(false);
        };
        let world = glam::DVec3::new(point.x, point.y, point.z);
        let mut local = plane.to_local(world);
        local[axis] = target;
        let delta = plane.to_world(local) - world;
        if delta.length_squared() <= f64::EPSILON {
            return Some(true);
        }
        self.transform_entities(&[handle], &EntityTransform::Translate(delta));
        Some(true)
    }

    pub fn translate_solid_geometry(&mut self, handle: Handle, delta: [f64; 3]) {
        if delta.iter().all(|value| value.abs() <= f64::EPSILON) {
            return;
        }
        let placement = ocs_solid::model::Placement { origin: delta, ..ocs_solid::model::Placement::IDENTITY };
        if let Some(body) = self.models.solid_models.get(&handle).cloned() {
            if let Ok(moved) = ocs_solid::model::placed(&body, &placement) {
                self.models.solid_models.insert(handle, moved);
            }
        }
        let Some(set) = self.models.meshes.get_mut(&handle) else {
            return;
        };
        let translate_split = |high: &mut [f32; 3], low: &mut [f32; 3]| {
            let absolute = [
                high[0] as f64 + low[0] as f64 + delta[0],
                high[1] as f64 + low[1] as f64 + delta[1],
                high[2] as f64 + low[2] as f64 + delta[2],
            ];
            *high = [absolute[0] as f32, absolute[1] as f32, absolute[2] as f32];
            *low = [
                (absolute[0] - high[0] as f64) as f32,
                (absolute[1] - high[1] as f64) as f32,
                (absolute[2] - high[2] as f64) as f32,
            ];
        };
        for lod in &mut set.lods {
            if lod.verts_low.len() != lod.verts.len() {
                lod.verts_low = vec![[0.0; 3]; lod.verts.len()];
            }
            for (high, low) in lod.verts.iter_mut().zip(lod.verts_low.iter_mut()) {
                translate_split(high, low);
            }
        }
        if set.edge_verts_low.len() != set.edge_verts.len() {
            set.edge_verts_low = vec![[0.0; 3]; set.edge_verts.len()].into();
        }
        for (high, low) in set.edge_verts.iter_mut().zip(set.edge_verts_low.iter_mut()) {
            translate_split(high, low);
        }
        for generator in &mut set.curved_gens {
            if let Some(source) = generator.source.transformed([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], delta) {
                generator.source = source;
            }
        }
        set.metrics.translate(delta);
        if let Some(snaps) = &mut set.brep_snaps {
            std::sync::Arc::make_mut(snaps).translate(delta);
        }
        set.recompute_aabb();
    }
}

fn associative_data(
    document: &Document,
    handle: Handle,
) -> Option<&document::objects::AssociativeData> {
    match document.objects.get(&handle) {
        Some(document::objects::ObjectType::Associative(object)) => Some(&object.data),
        _ => None,
    }
}

/// The scale and twist expressions of a sweep action, where they are not plain
/// numbers.
fn sweep_action_expressions(
    document: &Document,
    action: &document::objects::AssocAction,
) -> [Option<String>; 2] {
    use document::objects::AssociativeData;
    let object = |handle: Handle| associative_data(document, handle);
    let mut expressions: [Option<String>; 2] = [None, None];
    for value in &action.values {
        let slot = match value.name.as_str() {
            "ScaleFactor" => 0,
            "TwistAngle" => 1,
            _ => continue,
        };
        for variable in &value.variables {
            let Some(AssociativeData::ValueDependency(dependency)) =
                object(variable.handle)
            else {
                continue;
            };
            let Some(AssociativeData::Variable(source)) =
                object(dependency.dependency.dependent_on)
            else {
                continue;
            };
            if !source.expression.trim().is_empty()
                && source.expression.trim().parse::<f64>().is_err()
            {
                expressions[slot] = Some(source.expression.trim().to_string());
            }
        }
    }
    expressions
}

/// Read the associative surface actions of `document`.
fn surface_actions(document: &Document) -> SurfaceActions {
    use document::objects::{AssocSurfaceActionKind, AssociativeData, ObjectType};
    let object = |handle: Handle| associative_data(document, handle);
    let mut found = SurfaceActions::default();
    for item in document.objects.values() {
        let ObjectType::Associative(action) = item else {
            continue;
        };
        let AssociativeData::Action(action) = &action.data else {
            continue;
        };
        let Some(AssociativeData::SurfaceActionBody(body)) = object(action.action_body) else {
            continue;
        };
        let Some(AssociativeData::Dependency(written)) = object(body.surface_body.dependency)
        else {
            continue;
        };
        // The entities a named path parameter reads (an edge of a region
        // reads through a geometry dependency).
        let read = |name: &str| -> Vec<Handle> {
            action
                .owned_parameters
                .iter()
                .filter_map(|parameter| {
                    let Some(AssociativeData::PathActionParam(path)) = object(*parameter)
                    else {
                        return None;
                    };
                    if path.compound.action_param.name != name {
                        return None;
                    }
                    let Some(AssociativeData::EdgeActionParam(edge)) =
                        object(*path.compound.parameters.first()?)
                    else {
                        return None;
                    };
                    match object(edge.single_dependency.dependency) {
                        Some(AssociativeData::Dependency(dependency)) => {
                            Some(dependency.dependent_on)
                        }
                        Some(AssociativeData::GeomDependency(dependency)) => {
                            Some(dependency.dependency.dependent_on)
                        }
                        _ => None,
                    }
                })
                .collect()
        };
        let real = |name: &str| {
            action
                .values
                .iter()
                .find(|value| value.name == name)
                .and_then(|value| value.variables.first())
                .and_then(|variable| match variable.value.value {
                    document::objects::AssocEvalValue::Real(value) => Some(value),
                    _ => None,
                })
        };
        match body.kind {
            AssocSurfaceActionKind::Extruded => {
                if let (Some(profile), Some(height), Some(taper)) = (
                    read("ExtrudeProfile").first().copied(),
                    real("ExtrusionHeight"),
                    real("ExtrusionTaperAngle"),
                ) {
                    found.others.push((
                        written.dependent_on,
                        ReadSurface {
                            kind: body.kind,
                            handles: vec![profile],
                            axis: None,
                            amount: height,
                            taper,
                        },
                    ));
                }
                continue;
            }
            AssocSurfaceActionKind::Revolved => {
                if let (Some(profile), Some(angle)) = (
                    read("RevolveProfile").first().copied(),
                    real("RevolveAngle"),
                ) {
                    found.others.push((
                        written.dependent_on,
                        ReadSurface {
                            kind: body.kind,
                            handles: vec![profile],
                            axis: read("RevolvePath").first().copied(),
                            amount: angle,
                            taper: 0.0,
                        },
                    ));
                }
                continue;
            }
            AssocSurfaceActionKind::Lofted => {
                let sections = read("CrossSection");
                if sections.len() >= 2 {
                    let read = ReadSurface {
                        kind: body.kind,
                        handles: sections,
                        axis: None,
                        amount: 0.0,
                        taper: 0.0,
                    };
                    found.others.push((written.dependent_on, read));
                }
                continue;
            }
            AssocSurfaceActionKind::Swept => {}
            _ => continue,
        }
        let expressions = sweep_action_expressions(document, action);
        if expressions.iter().any(Option::is_some) {
            found.links.push((written.dependent_on, expressions));
        }
        // The profile and path the action reads.
        if let (Some(profile), Some(path)) = (
            read("SweepProfile").first().copied(),
            read("SweepPath").first().copied(),
        ) {
            found.sources.push((written.dependent_on, profile, path));
        }
    }
    found
}
