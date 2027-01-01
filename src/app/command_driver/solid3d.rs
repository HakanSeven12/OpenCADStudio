use super::*;
use crate::command::result::HostRequest;
use crate::command::result::DocumentEdit;

/// What EXTRUDE does to each object of its set.
struct Extrusion {
    extent: crate::command::ExtrudeExtent,
    mode: crate::command::ExtrudeMode,
    taper_angle: f64,
    /// The path of [`crate::command::ExtrudeExtent::Path`].
    path: Option<document::EntityType>,
    ucs_z: [f64; 3],
}

impl OpenCADStudio {
    pub(super) fn handle_extrude_entities(&mut self, result: CmdResult) -> Option<Task<Message>> {
        let i = self.active_tab;
        let CmdResult::Edit(DocumentEdit::ExtrudeEntities {
            handles,
            extent,
            mode,
            taper_angle,
            color: _,
        }) = result
        else {
            unreachable!("router only routes the matching variant");
        };
        let delete_sources = self.prefs.delete_objects != 0;
        if handles.is_empty()
            || handles
                .iter()
                .any(|handle| self.reject_locked_edit(i, *handle))
        {
            self.tabs[i].active_cmd = None;
            return Some(Task::none());
        }
        use crate::command::ExtrudeExtent;
        let path = match extent {
            ExtrudeExtent::Path(handle) => self.tabs[i]
                .scene
                .session.document
                .get_entity(handle)
                .cloned()
                .map(|entity| (handle, entity)),
            _ => None,
        };
        if matches!(extent, ExtrudeExtent::Path(_)) && path.is_none() {
            self.command_line
                .push_error(crate::t!("EXTRUDE: path entity not found.").as_ref());
            self.tabs[i].active_cmd = None;
            return Some(Task::none());
        }
        let extrusion = Extrusion {
            extent,
            mode,
            taper_angle,
            path: path.map(|(_, entity)| entity),
            ucs_z: self.tabs[i].ucs_xform().axes().3.to_array(),
        };
        let pending = self.begin_undo(i, "EXTRUDE", handles.len(), true);
        let mut created_handles = Vec::new();
        let mut consumed = Vec::new();
        let mut failed = 0usize;
        for handle in &handles {
            let Some((created, associative)) = self.extrude_object(i, *handle, &extrusion) else {
                failed += 1;
                continue;
            };
            if created.is_null() {
                failed += 1;
            } else {
                created_handles.push(created);
                if delete_sources && !associative {
                    consumed.push(*handle);
                }
            }
        }
        if delete_sources && !created_handles.is_empty() {
            self.erase_solid_sources(i, consumed);
        }
        if !created_handles.is_empty() {
            self.select_created_solids(i, &created_handles);
            self.command_line.push_output(
                crate::t!(
                    "EXTRUDE: created %{created} object(s); %{failed} source(s) could not be extruded.",
                    created = created_handles.len(),
                    failed = failed
                )
                .as_ref(),
            );
            if let Some(pending) = pending {
                self.commit_undo_delta(i, pending);
            }
        } else {
            self.command_line.push_error(
                crate::t!(
                    "EXTRUDE: no selected object could be extruded with the requested options."
                )
                .as_ref(),
            );
            if let Some(pending) = pending {
                self.commit_undo_delta(i, pending);
            }
        }
        self.end_solid_command(i);
        None
    }

    /// Extrude object `handle`: the solid or surface made of it (null when it
    /// could not be drawn), and whether that surface goes on reading its
    /// profile. `None` when the object cannot be extruded this way.
    fn extrude_object(
        &mut self,
        i: usize,
        handle: Handle,
        extrusion: &Extrusion,
    ) -> Option<(Handle, bool)> {
        use crate::command::{ExtrudeExtent, ExtrudeMode};
        use crate::modules::insert::solid3d_cmds::{empty_extruded_surface, empty_solid3d};
        use crate::scene::model::sweep_model;
        let &Extrusion {
            extent,
            mode,
            taper_angle,
            ref path,
            ucs_z,
        } = extrusion;
        let path = path.as_ref();
        let entity = self.tabs[i].scene.session.document.get_entity(handle).cloned()?;
        let (profile, closed) = sweep_model::extrusion_profile_of(&entity)?;
        let direction = match extent {
            ExtrudeExtent::Height(height) => sweep_model::extrusion_axis(&entity, ucs_z)
                .map(|normal| glam::DVec3::from_array(normal) * height),
            ExtrudeExtent::Direction(direction) => Some(direction),
            ExtrudeExtent::Path(_) => None,
        };
        let path_direction = path
            .and_then(sweep_model::straight_path_direction)
            .map(glam::DVec3::from_array);
        // The creation mode controls closed profiles. Open curves
        // always create sheet surfaces.
        let creates_surface = matches!(mode, ExtrudeMode::Surface) || !closed;
        let body = match (creates_surface, path, direction) {
            (false, Some(path), _) => {
                sweep_model::extruded_along_path(&entity, path, taper_angle)
            }
            (false, None, Some(direction)) => {
                sweep_model::extruded_direction(&entity, direction.to_array(), taper_angle)
            }
            (true, None, Some(direction)) => {
                sweep_model::extruded_surface(&entity, direction.to_array(), taper_angle)
            }
            (true, Some(_), _) => path_direction.and_then(|direction| {
                sweep_model::extruded_surface(&entity, direction.to_array(), taper_angle)
            }),
            _ => None,
        };
        let body = body?;
        let mut associative = false;
        let created = if creates_surface {
            let direction = direction.or(path_direction).unwrap_or(glam::DVec3::ZERO);
            let history = path
                .is_none()
                .then(|| {
                    sweep_model::extrusion_history(
                        &entity,
                        None,
                        direction.to_array(),
                        taper_angle,
                        profile.plane.origin,
                    )
                })
                .flatten();
            let mut surface = empty_extruded_surface(direction, taper_angle);
            if let (
                Some(document::objects::SolidHistoryOperation::Extrusion(value)),
                document::EntityType::Surface(entity),
            ) = (&history, &mut surface)
            {
                if let Some(data) =
                    crate::scene::model::solid_history::extrusion_surface_data(value)
                {
                    entity.surface_data = data;
                }
            }
            let created = match history {
                Some(history) => self.add_surface_model_with_history(surface, body, history),
                None => self.add_surface_model(surface, body),
            };
            // An associative surface keeps reading its profile.
            if self.prefs.surface_associativity && path.is_none() && !created.is_null() {
                use crate::scene::model::surface_sources::{
                    link_surface_sources, SurfaceSources,
                };
                let (height, given) = match extent {
                    ExtrudeExtent::Height(height) => (height, None),
                    _ => (direction.length(), Some(direction)),
                };
                link_surface_sources(
                    &mut self.tabs[i].scene.session.document,
                    created,
                    &SurfaceSources::Extrude {
                        profile: handle,
                        height,
                        direction: given,
                        taper: taper_angle,
                    },
                );
                associative = true;
            }
            created
        } else {
            let direction = direction.unwrap_or(glam::DVec3::ZERO);
            let history = path
                .and_then(|path| {
                    sweep_model::sweep_history(&entity, path, taper_angle, profile.plane.origin)
                })
                .or_else(|| {
                    sweep_model::extrusion_history(
                        &entity,
                        None,
                        direction.to_array(),
                        taper_angle,
                        profile.plane.origin,
                    )
                })
                .unwrap_or_else(|| crate::scene::model::solid_history::brep_op(&body));
            self.add_solid_model(empty_solid3d(), body, history)
        };
        Some((created, associative))
    }

    /// Erase the objects the new solids were made of.
    fn erase_solid_sources(&mut self, i: usize, mut consumed: Vec<Handle>) {
        consumed.sort_unstable_by_key(|handle| handle.value());
        consumed.dedup();
        self.tabs[i].scene.erase_entities(&consumed);
    }

    /// The new solids are the selection the command leaves.
    fn select_created_solids(&mut self, i: usize, created: &[Handle]) {
        self.tabs[i].scene.session.deselect_all();
        for handle in created {
            self.tabs[i].scene.select_entity(*handle, true);
        }
        self.tabs[i].dirty = true;
    }

    /// End a solid command once its result stands.
    fn end_solid_command(&mut self, i: usize) {
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        self.refresh_properties();
    }

    pub(super) fn handle_thicken_entities(
        &mut self,
        handles: Vec<Handle>,
        distance: f64,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();

        if handles.is_empty() {
            self.command_line
                .push_output(crate::t!("No surfaces selected.").as_ref());
            return Some(Task::none());
        }
        if !distance.is_finite() {
            self.command_line
                .push_rejection(crate::t!("Requires numeric distance or two points.").as_ref());
            return Some(Task::none());
        }
        if distance.abs() <= f64::EPSILON {
            return Some(Task::none());
        }

        use crate::modules::insert::solid3d_cmds::empty_solid3d;
        let pending = self.begin_undo(i, "THICKEN", handles.len(), true);
        let mut created = 0usize;
        let mut failed = 0usize;
        let mut self_intersections = 0usize;
        for handle in handles {
            let Some(document::EntityType::Surface(surface)) =
                self.tabs[i].scene.session.document.get_entity(handle)
            else {
                failed += 1;
                continue;
            };
            let kernel_distance = if surface.kind == document::entities::SurfaceKind::Revolved {
                -distance
            } else {
                distance
            };
            let body = self.tabs[i]
                .scene
                .models.solid_models
                .get(&handle)
                .cloned()
                .or_else(|| crate::scene::convert::solid3d_tess::surface_record(surface));
            let Some(body) = body else {
                failed += 1;
                continue;
            };
            let solid = match ocs_solid::model::thicken(&body, kernel_distance) {
                Ok(solid) => solid,
                Err(ocs_solid::model::Error::WallFolds { .. } | ocs_solid::model::Error::WallsTouch) => {
                    failed += 1;
                    self_intersections += 1;
                    continue;
                }
                Err(_) => {
                    failed += 1;
                    continue;
                }
            };
            let history = crate::scene::model::solid_history::brep_op(&solid);
            if self
                .add_solid_model(empty_solid3d(), solid, history)
                .is_null()
            {
                failed += 1;
            } else {
                created += 1;
            }
        }

        if created > 0 {
            self.tabs[i].dirty = true;
        }
        if self_intersections > 0 {
            self.command_line.push_error(&crate::tf!(
                "{} surface(s) cannot be thickened because the offset intersects itself.",
                self_intersections
            ));
        }
        if failed > 0 {
            self.command_line.push_output(&crate::tf!(
                "THICKEN: created {} solid(s); {} surface(s) could not be thickened exactly.",
                created,
                failed
            ));
        }
        if let Some(pending) = pending {
            self.commit_undo_delta(i, pending);
        }
        self.refresh_properties();
        None
    }

    pub(super) fn handle_presspull_pick(&mut self, result: CmdResult) {
        let CmdResult::Request(HostRequest::PresspullPick {
            handle,
            point,
            offset,
            multiple: _,
        }) = result
        else {
            unreachable!("router only routes the matching variant");
        };
        self.presspull_pick(handle, point, offset);
    }

    pub(super) fn handle_presspull_apply(
        &mut self,
        targets: Vec<crate::scene::model::presspull_model::PresspullTarget>,
        distance: f64,
    ) {
        self.presspull_apply(targets, distance);
    }

    pub(super) fn handle_revolve_entities(&mut self, result: CmdResult) -> Option<Task<Message>> {
        let i = self.active_tab;
        let CmdResult::Edit(DocumentEdit::RevolveEntities {
            handles,
            axis_start,
            axis_end,
            axis_object,
            angle,
            start_angle,
            mode,
            color: _,
        }) = result
        else {
            unreachable!("router only routes the matching variant");
        };
        if handles.is_empty() {
            self.tabs[i].active_cmd = None;
            self.tabs[i].snap_result = None;
            self.tabs[i].scene.clear_preview_wire();
            self.restore_pre_cmd_tangent();
            return Some(Task::none());
        }
        let delete_sources = self.prefs.delete_objects != 0;
        use crate::command::ExtrudeMode;
        use crate::modules::insert::solid3d_cmds::{empty_revolved_surface, empty_solid3d};
        use crate::scene::model::sweep_model;
        let from = axis_start.to_array();
        let to = axis_end.to_array();
        let mut editable_handles = Vec::with_capacity(handles.len());
        let mut failed = 0usize;
        for handle in handles {
            if self.reject_locked_edit(i, handle) {
                failed += 1;
            } else {
                editable_handles.push(handle);
            }
        }
        let pending = if editable_handles.is_empty() {
            None
        } else {
            self.begin_undo(i, "REVOLVE", editable_handles.len(), true)
        };
        let mut created_handles = Vec::new();
        let mut associative_sources = Vec::new();
        let mut consumed = Vec::new();
        for handle in &editable_handles {
            let Some(entity) = self.tabs[i].scene.session.document.get_entity(*handle).cloned() else {
                failed += 1;
                continue;
            };
            let Some((_, closed)) = sweep_model::extrusion_profile_of(&entity) else {
                failed += 1;
                continue;
            };
            let creates_surface = mode == ExtrudeMode::Surface || !closed;
            let created = if creates_surface {
                let Some(body) =
                    sweep_model::revolved_surface(&entity, from, to, angle, start_angle)
                else {
                    failed += 1;
                    continue;
                };
                let created = self.add_surface_model(
                    empty_revolved_surface(&entity, axis_start, axis_end, angle, start_angle),
                    body,
                );
                // An associative surface keeps reading its profile and axis.
                if self.prefs.surface_associativity && !created.is_null() {
                    use crate::scene::model::surface_sources::{
                        link_surface_sources, SurfaceSources,
                    };
                    link_surface_sources(
                        &mut self.tabs[i].scene.session.document,
                        created,
                        &SurfaceSources::Revolve {
                            profile: *handle,
                            axis: axis_object,
                            start: axis_start,
                            end: axis_end,
                            angle,
                            start_angle,
                        },
                    );
                    associative_sources.push(*handle);
                }
                created
            } else {
                let result = sweep_model::revolve_history(&entity, from, to, angle, start_angle)
                    .and_then(|history| {
                        ocs_solid::rebuild_body(&history)
                            .ok()
                            .map(|solid| (solid, history))
                    })
                    .or_else(|| {
                        sweep_model::revolved(&entity, from, to, angle, start_angle).map(|solid| {
                            let history = crate::scene::model::solid_history::brep_op(&solid);
                            (solid, history)
                        })
                    });
                let Some((solid, history)) = result else {
                    failed += 1;
                    continue;
                };
                self.add_solid_model(empty_solid3d(), solid, history)
            };
            if created.is_null() {
                failed += 1;
            } else {
                created_handles.push(created);
                if delete_sources && !associative_sources.contains(handle) {
                    consumed.push(*handle);
                }
            }
        }
        if delete_sources && !created_handles.is_empty() {
            self.erase_solid_sources(i, consumed);
        }
        if !created_handles.is_empty() {
            self.select_created_solids(i, &created_handles);
            self.command_line.push_output(
                crate::t!(
                    "REVOLVE: created %{created} object(s); %{failed} source(s) could not be revolved.",
                    created = created_handles.len(),
                    failed = failed
                )
                .as_ref(),
            );
        } else {
            self.command_line.push_error(
                crate::t!(
                    "REVOLVE: no selected object could be revolved with the requested options."
                )
                .as_ref(),
            );
        }
        if let Some(pending) = pending {
            self.commit_undo_delta(i, pending);
        }
        self.end_solid_command(i);
        None
    }

    pub(super) fn handle_sweep_entities(&mut self, result: CmdResult) {
        let i = self.active_tab;
        let CmdResult::Edit(DocumentEdit::SweepEntities {
            handles,
            path_handle,
            mode,
            options,
            color: _,
            expressions,
        }) = result
        else {
            unreachable!("router only routes the matching variant");
        };
        use crate::modules::insert::solid3d_cmds::empty_solid3d;
        use crate::scene::model::sweep_model;
        let delete_objects = self.prefs.delete_objects;
        let delete_profiles = delete_objects != 0;
        let path = self.tabs[i].scene.session.document.get_entity(path_handle).cloned();
        let mut profiles = Vec::new();
        let mut failed = 0usize;
        for handle in handles {
            if handle == path_handle || self.reject_locked_edit(i, handle) {
                failed += 1;
                continue;
            }
            if let Some(entity) = self.tabs[i].scene.session.document.get_entity(handle).cloned() {
                profiles.push((handle, entity));
            } else {
                failed += 1;
            }
        }
        let selection = profiles
            .iter()
            .map(|(_, entity)| entity.clone())
            .collect::<Vec<_>>();
        // Group 294: a base point the user picked.
        let picked_base = options.base_point.is_some();
        let several = profiles.len() > 1;
        let picked = options;
        let options = sweep_model::sweep_selection_options(&selection, options);
        let pending = if profiles.is_empty() {
            None
        } else {
            self.begin_undo(i, "SWEEP", profiles.len(), true)
        };
        let mut created_handles = Vec::new();
        let mut consumed = Vec::new();
        // A closed profile asked to make a solid that has no flat end to close.
        let mut not_flat = false;
        for (handle, profile) in profiles {
            // A refused sweep reports the modeler error code, as the
            // reference does; another modeling failure its reason (#3536).
            let result = match path.as_ref().zip(options) {
                Some((path, options)) => {
                    swept_body(&profile, path, options, mode, picked_base, &mut not_flat)
                }
                None => Err(None),
            };
            let (body, record, surface) = match result {
                Ok(value) => value,
                Err(failure) => {
                    self.report_sweep_failure(failure);
                    failed += 1;
                    continue;
                }
            };
            // An associative surface keeps the profile and path it reads.
            let associative = surface && self.prefs.surface_associativity;
            let deletes_path =
                !associative && crate::app::delobj_deletes_auxiliary(delete_objects, surface);
            if deletes_path && self.tabs[i].scene.is_layer_locked(path_handle) {
                failed += 1;
                continue;
            }
            let created = if surface {
                let created =
                    self.add_surface_model(sweep_model::swept_surface_entity(&record), body);
                sweep_model::link_sweep_expressions(
                    &mut self.tabs[i].scene.session.document,
                    created,
                    &expressions,
                );
                if associative {
                    // A picked base point, or the one several profiles share.
                    let linked = crate::command::SweepOptions {
                        base_point: if picked_base || several {
                            options.and_then(|o| o.base_point)
                        } else {
                            None
                        },
                        ..picked
                    };
                    sweep_model::link_sweep_sources(
                        &mut self.tabs[i].scene.session.document,
                        created,
                        handle,
                        path_handle,
                        &linked,
                    );
                }
                created
            } else {
                self.add_solid_model(
                    empty_solid3d(),
                    body,
                    document::objects::SolidHistoryOperation::Sweep(Box::new(record)),
                )
            };
            if created.is_null() {
                failed += 1;
            } else {
                created_handles.push(created);
                if delete_profiles && !associative {
                    consumed.push(handle);
                }
                if deletes_path {
                    consumed.push(path_handle);
                }
            }
        }
        if !created_handles.is_empty() {
            self.erase_solid_sources(i, consumed);
            self.select_created_solids(i, &created_handles);
        }
        if failed > 0 {
            self.command_line.push_output(
                crate::tf!(
                    "Unable to sweep {failed} selected objects.",
                    failed = failed
                )
                .as_ref(),
            );
        }
        if not_flat {
            self.command_line.push_info(
                crate::t!("A profile that is not flat has no flat ends to close, so it is swept as a surface.")
                    .as_ref(),
            );
        }
        if let Some(pending) = pending {
            self.commit_undo_delta(i, pending);
        }
        self.end_solid_command(i);
    }

    /// Tell why a sweep was refused: the modeler's error code, or its reason.
    fn report_sweep_failure(&mut self, failure: Option<Result<u32, String>>) {
        if let Some(failure) = failure {
            self.command_line
                .push_output(crate::t!("Modeling Operation Error:").as_ref());
            match failure {
                Ok(code) => self.command_line.push_output(
                    crate::tf!("Error Code Number is {code}", code = code).as_ref(),
                ),
                Err(reason) => self.command_line.push_output(&reason),
            }
        }
    }

    pub(super) fn handle_loft_entities(&mut self, result: CmdResult) -> Option<Task<Message>> {
        let i = self.active_tab;
        let CmdResult::Edit(DocumentEdit::LoftEntities {
            sections,
            guides,
            path,
            mode,
            options,
            color: _,
        }) = result
        else {
            unreachable!("router only routes the matching variant");
        };
        use crate::command::LoftSectionSelection;
        use crate::modules::insert::solid3d_cmds::empty_solid3d;
        use crate::scene::model::loft_command_model;
        let mut sources = sections
            .iter()
            .flat_map(|section| match section {
                LoftSectionSelection::Entity(handle) => vec![*handle],
                LoftSectionSelection::Join(handles) => handles.clone(),
                LoftSectionSelection::Point(_) => Vec::new(),
            })
            .collect::<Vec<_>>();
        sources.sort_unstable_by_key(|handle| handle.value());
        sources.dedup();
        let delete_objects = self.prefs.delete_objects;
        let delete_sections = delete_objects != 0;
        let section_locked = delete_sections
            && sources
                .iter()
                .any(|handle| self.tabs[i].scene.is_layer_locked(*handle));
        let available = sources
            .iter()
            .chain(guides.iter())
            .copied()
            .chain(path)
            .filter_map(|handle| {
                self.tabs[i]
                    .scene
                    .session.document
                    .get_entity(handle)
                    .cloned()
                    .map(|entity| (handle, entity))
            })
            .collect::<Vec<_>>();
        let result = if section_locked {
            Err(
                "LOFT: a source is on a locked layer; disable source deletion or unlock it."
                    .to_string(),
            )
        } else {
            loft_command_model::record(&sections, &guides, path, &available, mode, options)
                .and_then(|record| {
                    ocs_solid::rebuild_loft_with_options(&record).map(|body| (body, record))
                })
        };
        match result {
            Ok((body, record)) => {
                let surface = record
                    .parameters
                    .as_ref()
                    .is_some_and(|settings| settings.surface);
                let delete_auxiliary =
                    crate::app::delobj_deletes_auxiliary(delete_objects, surface);
                if delete_auxiliary
                    && guides
                        .iter()
                        .copied()
                        .chain(path)
                        .any(|handle| self.tabs[i].scene.is_layer_locked(handle))
                {
                    self.command_line.push_error(
                        "LOFT: a source is on a locked layer; disable source deletion or unlock it.",
                    );
                    return Some(Task::none());
                }
                let dirty_before = self.tabs[i].dirty;
                let pending = self.begin_undo(i, "LOFT", 1, true);
                let (created, associative) = if surface {
                    let free = guides.is_empty() && path.is_none();
                    self.add_loft_surface(i, record, body, &sections, free)
                } else {
                    let history = document::objects::SolidHistoryOperation::Loft(Box::new(record));
                    (self.add_solid_model(empty_solid3d(), body, history), false)
                };
                if created.is_null() {
                    // The creation helper already removed its provisional
                    // result. Discard its empty undo recording as well.
                    self.tabs[i].scene.session.take_undo_recording();
                    self.tabs[i].dirty = dirty_before;
                    self.command_line.push_error(crate::t!("LOFT could not create a complete display. The source sections were preserved.").as_ref());
                    return Some(Task::none());
                } else {
                    let mut consumed = if delete_sections && !associative {
                        sources.clone()
                    } else {
                        Vec::new()
                    };
                    if delete_auxiliary {
                        consumed.extend(guides.iter().copied());
                        consumed.extend(path);
                    }
                    consumed.sort_unstable_by_key(|handle| handle.value());
                    consumed.dedup();
                    self.tabs[i].scene.erase_entities(&consumed);
                    self.tabs[i].scene.session.deselect_all();
                    self.tabs[i].scene.select_entity(created, true);
                    self.tabs[i].dirty = true;
                    let message = if surface {
                        crate::t!("LOFT: surface created.")
                    } else {
                        crate::t!("LOFT: solid created.")
                    };
                    self.command_line.push_output(message.as_ref());
                }
                if let Some(pending) = pending {
                    self.commit_undo_delta(i, pending);
                }
            }
            Err(error) => {
                self.command_line.push_error(&error);
                return Some(Task::none());
            }
        }
        self.end_solid_command(i);
        None
    }

    /// The surface of a loft with its history, and whether it goes on reading
    /// its cross `sections`; `free` when no guide or path shapes it.
    fn add_loft_surface(
        &mut self,
        i: usize,
        record: document::objects::SolidHistoryLoft,
        body: ocs_solid::model::Brep,
        sections: &[crate::command::LoftSectionSelection],
        free: bool,
    ) -> (Handle, bool) {
        use crate::command::LoftSectionSelection;
        use crate::scene::model::loft_command_model;
        let mut associative = false;
        let handle =
            self.add_surface_model(loft_command_model::surface_entity(&record), body);
        if !handle.is_null() {
            self.tabs[i].scene.create_solid_history(
                handle,
                document::objects::SolidHistoryOperation::Loft(Box::new(record)),
            );
            // An associative surface keeps reading its cross
            // sections (each section a single object).
            let single: Option<Vec<Handle>> = sections
                .iter()
                .map(|section| match section {
                    LoftSectionSelection::Entity(handle) => Some(*handle),
                    _ => None,
                })
                .collect();
            if let Some(single) = single.filter(|_| self.prefs.surface_associativity && free) {
                crate::scene::model::surface_sources::link_surface_sources(
                    &mut self.tabs[i].scene.session.document,
                    handle,
                    &crate::scene::model::surface_sources::SurfaceSources::Loft {
                        sections: single,
                    },
                );
                associative = true;
            }
        }
        (handle, associative)
    }

    pub(super) fn handle_solid_edge_blend(&mut self, result: CmdResult) -> Task<Message> {
        let i = self.active_tab;
        let CmdResult::Edit(DocumentEdit::SolidEdgeBlend {
            handle,
            edges,
            base_face,
            value,
            other_value,
            fillet,
        }) = result
        else {
            unreachable!("router only routes the matching variant");
        };
        let task = self.solid_edge_blend(handle, &edges, base_face, value, other_value, fillet);
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        task
    }

    pub(super) fn handle_solid_shell(
        &mut self,
        handle: Handle,
        actions: Vec<crate::command::ShellFaceAction>,
        distance: f64,
    ) -> Task<Message> {
        let i = self.active_tab;
        let task = self.solid_shell(handle, &actions, distance);
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        task
    }

    pub(super) fn handle_solid_edit(
        &mut self,
        request: crate::command::SolidEditRequest,
    ) -> Task<Message> {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        self.solid_edit(request)
    }

    pub(super) fn handle_extract_edges(&mut self, handles: Vec<Handle>) -> Task<Message> {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        self.extract_edges(&handles)
    }

    pub(super) fn handle_solid_subtract(
        &mut self,
        bases: Vec<Handle>,
        cutters: Vec<Handle>,
        convert_meshes: bool,
    ) -> Task<Message> {
        let i = self.active_tab;
        let task = self.solid_subtract(&bases, &cutters, convert_meshes);
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        task
    }

    pub(super) fn handle_slice_entities(
        &mut self,
        targets: Vec<Handle>,
        plane: ocs_geom::space::Plane,
        keep_point: Option<glam::DVec3>,
    ) -> Task<Message> {
        let i = self.active_tab;
        let task = self.solid_slice(&targets, plane, keep_point);
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        task
    }

    pub(super) fn handle_slice_surface_entities(
        &mut self,
        targets: Vec<Handle>,
        cutter: ocs_solid::model::Brep,
        keep_point: Option<glam::DVec3>,
    ) -> Task<Message> {
        let i = self.active_tab;
        let task = self.solid_slice_surface(&targets, cutter, keep_point);
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        task
    }
}

/// The body `profile` sweeps along `path`, its record, and whether it is a
/// surface. `not_flat` is set when a solid was asked of a closed profile that
/// has no flat end to close. A refusal carries the modeler's error code or its
/// reason, where there is one.
fn swept_body(
    profile: &document::EntityType,
    path: &document::EntityType,
    options: crate::command::SweepOptions,
    mode: crate::command::ExtrudeMode,
    picked_base: bool,
    not_flat: &mut bool,
) -> Result<
    (ocs_solid::model::Brep, document::objects::SolidHistorySweep, bool),
    Option<Result<u32, String>>,
> {
    use crate::command::ExtrudeMode;
    use crate::scene::model::sweep_model;
    if let Some(spatial) = sweep_model::spatial_profile(profile) {
        *not_flat |= mode == ExtrudeMode::Solid && spatial.outline().1;
        let record = sweep_model::spatial_sweep_record(profile, path, options)
            .map_err(|code| code.map(Ok))?;
        let body = ocs_solid::rebuild_sweep_with_mode(&record, true)
            .map_err(|error| Some(Err(error.to_string())))?;
        return Ok((body, record, true));
    }
    let mut record = sweep_model::sweep_record(profile, path, options).ok_or(None)?;
    record.flags_294_296[0] |= picked_base;
    let (_, _, closed) = ocs_solid::sweep_profile_geometry(
        record.sweep_entity.as_ref().ok_or(None)?,
        record.sweep_entity_transform,
    )
    .map_err(|_| None)?;
    let surface = mode == ExtrudeMode::Surface || !closed;
    let body =
        ocs_solid::rebuild_sweep_with_mode(&record, surface).map_err(|error| {
            match error {
                ocs_solid::HistoryRebuildError::Refused(why) => {
                    Some(Ok(sweep_model::sweep_refusal_code(why)))
                }
                other => Some(Err(other.to_string())),
            }
        })?;
    Ok((body, record, surface))
}
