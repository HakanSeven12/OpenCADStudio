//! BVSTATE, BVHIDE and BVSHOW: the visibility states of the block open in
//! the Block Editor (see `scene::block_visibility`).

use crate::app::{Message, OpenCADStudio};
use crate::scene::block_visibility as visibility;
use document::{Document, EntityType, Handle};
use iced::Task;
use crate::command::result::DocumentEdit;
use crate::command::CadCommand;
use crate::modules::draw::modify::bvstate::{BvStateCommand, SEP};

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["BVMODE"]));

/// Writes the answers to the base-point prompt's options into the placed
/// parameter; the first refusal is the answer.
fn write_distance_parameter_options(
    document: &mut Document,
    definition: Handle,
    parameter: Handle,
    kind: crate::scene::block_distance_parameter::Kind,
    options: &crate::modules::block_editor::distance_parameter::Options,
) -> Option<&'static str> {
    use crate::scene::block_authoring::metadata;
    let labels = matches!(
        kind,
        crate::scene::block_distance_parameter::Kind::Linear
            | crate::scene::block_distance_parameter::Kind::Polar
            | crate::scene::block_distance_parameter::Kind::XY
    );
    let parameter_name = options.name.as_deref().filter(|_| labels);
    let parameter_name = parameter_name
        .map(|value| metadata::set_parameter_name(document, definition, parameter, value));
    let description = options.description.as_deref().map(|value| {
        metadata::set_text(
            document,
            definition,
            parameter,
            metadata::Field::Description,
            value,
        )
    });
    let distance_label = options
        .distance_label
        .as_deref()
        .filter(|_| kind != crate::scene::block_distance_parameter::Kind::XY);
    let distance_label = distance_label.map(|value| {
        metadata::set_text(
            document,
            definition,
            parameter,
            metadata::Field::Name,
            value,
        )
    });
    let horizontal_label = options
        .horizontal_label
        .as_deref()
        .filter(|_| kind == crate::scene::block_distance_parameter::Kind::XY);
    let horizontal_label = horizontal_label.map(|value| {
        metadata::set_text(
            document,
            definition,
            parameter,
            metadata::Field::Name,
            value,
        )
    });
    let vertical_label = options
        .vertical_label
        .as_deref()
        .filter(|_| kind == crate::scene::block_distance_parameter::Kind::XY);
    let vertical_label = vertical_label.map(|value| {
        metadata::set_text(
            document,
            definition,
            parameter,
            metadata::Field::SecondaryName,
            value,
        )
    });
    let angle_label = options
        .angle_label
        .as_deref()
        .filter(|_| kind == crate::scene::block_distance_parameter::Kind::Polar);
    let angle_label = angle_label.map(|value| {
        metadata::set_text(
            document,
            definition,
            parameter,
            metadata::Field::SecondaryName,
            value,
        )
    });
    let chain = options
        .chain
        .map(|value| metadata::set_chain(document, definition, parameter, value));
    let palette = options
        .palette
        .map(|value| metadata::set_visible(document, definition, parameter, value));
    parameter_name
        .into_iter()
        .chain(description)
        .chain(distance_label)
        .chain(angle_label)
        .chain(horizontal_label)
        .chain(vertical_label)
        .chain(chain)
        .chain(palette)
        .find_map(Result::err)
}

impl OpenCADStudio {
    pub(in crate::app) fn handle_place_block_orientation_parameter(
        &mut self,
        result: crate::command::CmdResult,
    ) -> Task<Message> {
        let crate::command::CmdResult::Edit(DocumentEdit::PlaceBlockOrientationParameter {
            document_id,
            definition,
            kind,
            perpendicular,
            base,
            end,
            reference,
            label_offset,
            grips,
            options,
        }) = result
        else {
            unreachable!()
        };
        let i = self.active_tab;
        if self.tabs[i].id != document_id
            || self.tabs[i]
                .active_block_edit_session()
                .map(|s| s.br_handle)
                != Some(definition)
        {
            self.command_line.push_error(
                crate::t!("The parameter's Block Editor session is no longer active.").as_ref(),
            );
            return Task::none();
        }
        let vector = |p: glam::DVec3| document::types::Vector3::new(p.x, p.y, p.z);
        if let Some(error) = self.parameter_placement_error(kind.name()).or_else(|| {
            crate::scene::block_orientation_parameter::points_error(
                kind,
                vector(base),
                vector(end),
                vector(reference),
            )
        }) {
            self.command_line.push_error(crate::t!(error).as_ref());
            return Task::none();
        }
        if perpendicular && kind != crate::scene::block_orientation_parameter::Kind::Alignment {
            self.command_line.push_error(
                crate::t!("Alignment type is only available for Alignment parameters.").as_ref(),
            );
            return Task::none();
        }
        self.push_undo_snapshot(i, format!("{} parameter", kind.name()));
        let created = crate::scene::block_orientation_parameter::create_with_label(
            &mut self.tabs[i].scene.session.document,
            definition,
            kind,
            crate::scene::block_orientation_parameter::ParameterPoints {
                base: vector(base),
                end: vector(end),
                reference: vector(reference),
            },
            label_offset,
            options
                .value_set
                .as_ref()
                .filter(|_| kind == crate::scene::block_orientation_parameter::Kind::Rotation),
        );
        let parameter = match created {
            Ok(parameter) => parameter,
            Err(error) => return self.parameter_not_placed(i, error),
        };
        let grip_error = grips
            .filter(|_| kind == crate::scene::block_orientation_parameter::Kind::Rotation)
            .filter(|count| *count != 1)
            .and_then(|count| {
                crate::scene::block_grips::config::set(
                    &mut self.tabs[i].scene.session.document,
                    definition,
                    parameter,
                    Some(count),
                )
                .err()
            });
        // A new Alignment parameter is Perpendicular; Tangent is the
        // explicit choice, so the type chosen is always written.
        let alignment_error = if kind == crate::scene::block_orientation_parameter::Kind::Alignment
        {
            crate::scene::block_orientation_parameter::set_alignment_type(
                &mut self.tabs[i].scene.session.document,
                definition,
                parameter,
                perpendicular,
            )
            .err()
        } else {
            None
        };
        let option_error = {
            use crate::scene::block_authoring::metadata;
            use crate::scene::block_orientation_parameter::Kind;
            let document = &mut self.tabs[i].scene.session.document;
            let description = options.description.as_deref().map(|value| {
                metadata::set_text(
                    document,
                    definition,
                    parameter,
                    metadata::Field::Description,
                    value,
                )
            });
            let named = matches!(kind, Kind::Rotation | Kind::Flip);
            let parameter_name =
                options.name.as_deref().filter(|_| named).map(|value| {
                    metadata::set_parameter_name(document, definition, parameter, value)
                });
            let label = options.label.as_deref().filter(|_| named).map(|value| {
                metadata::set_text(
                    document,
                    definition,
                    parameter,
                    metadata::Field::Name,
                    value,
                )
            });
            let chain = options
                .chain
                .map(|value| metadata::set_chain(document, definition, parameter, value));
            let palette = options
                .palette
                .map(|value| metadata::set_visible(document, definition, parameter, value));
            parameter_name
                .into_iter()
                .chain(label)
                .chain(description)
                .chain(chain)
                .chain(palette)
                .find_map(Result::err)
        };
        if let Some(error) = grip_error.or(alignment_error).or(option_error) {
            self.command_line.push_error(crate::t!(error).as_ref());
        }
        self.tabs[i].scene.bump_block_definition(definition);
        self.tabs[i].dirty = true;
        self.tabs[i].active_cmd = None;
        self.tabs[i].scene.clear_preview_wire();
        self.finish_pending_history(i);
        self.refresh_properties();
        self.command_line
            .push_output(crate::tf!("{} parameter placed.", crate::t!(kind.name())).as_ref());
        self.finish_parameter_set_placement(i, parameter)
    }

    /// Says why a parameter was not placed. What the attempt already wrote,
    /// if anything, stays one undo step.
    fn parameter_not_placed(&mut self, i: usize, error: &'static str) -> Task<Message> {
        self.command_line.push_error(crate::t!(error).as_ref());
        self.finish_pending_history(i);
        Task::none()
    }

    pub(in crate::app) fn handle_place_block_distance_parameter(
        &mut self,
        result: crate::command::CmdResult,
    ) -> Task<Message> {
        let crate::command::CmdResult::Edit(DocumentEdit::PlaceBlockDistanceParameter {
            document_id,
            definition,
            kind,
            base,
            end,
            label,
            grips,
            options,
        }) = result
        else {
            unreachable!()
        };
        let i = self.active_tab;
        if self.tabs[i].id != document_id
            || self.tabs[i]
                .active_block_edit_session()
                .map(|s| s.br_handle)
                != Some(definition)
        {
            self.command_line.push_error(
                crate::t!("The parameter's Block Editor session is no longer active.").as_ref(),
            );
            return Task::none();
        }
        let vector = |p: glam::DVec3| document::types::Vector3::new(p.x, p.y, p.z);
        if let Some(error) = self.parameter_placement_error(kind.name()).or_else(|| {
            crate::scene::block_distance_parameter::points_error(
                kind,
                vector(base),
                vector(end),
                vector(label),
            )
        }) {
            self.command_line.push_error(crate::t!(error).as_ref());
            return Task::none();
        }
        self.push_undo_snapshot(i, format!("{} parameter", kind.name()));
        let created = crate::scene::block_distance_parameter::create_with(
            &mut self.tabs[i].scene.session.document,
            definition,
            kind,
            crate::scene::block_distance_parameter::ParameterPoints {
                base: vector(base),
                end: vector(end),
                label: vector(label),
            },
            options
                .base_location
                .filter(|_| kind == crate::scene::block_distance_parameter::Kind::Linear),
            options
                .value_set
                .as_ref()
                .filter(|_| kind == crate::scene::block_distance_parameter::Kind::Linear),
        );
        let parameter = match created {
            Ok(parameter) => parameter,
            Err(error) => return self.parameter_not_placed(i, error),
        };
        let value_sets = match kind {
            crate::scene::block_distance_parameter::Kind::Linear => Ok(()),
            crate::scene::block_distance_parameter::Kind::Polar => {
                crate::scene::block_distance_parameter::set_polar_value_sets(
                    &mut self.tabs[i].scene.session.document,
                    parameter,
                    options.value_set.as_ref(),
                    options.angle_value_set.as_ref(),
                )
            }
            crate::scene::block_distance_parameter::Kind::XY => {
                crate::scene::block_distance_parameter::set_xy_value_sets(
                    &mut self.tabs[i].scene.session.document,
                    parameter,
                    options.value_set.as_ref(),
                    options.vertical_value_set.as_ref(),
                )
            }
        };
        let grip_error = grips
            .filter(|_| {
                matches!(
                    kind,
                    crate::scene::block_distance_parameter::Kind::Linear
                        | crate::scene::block_distance_parameter::Kind::XY
                )
            })
            .filter(|count| *count != 1)
            .and_then(|count| {
                crate::scene::block_grips::config::set(
                    &mut self.tabs[i].scene.session.document,
                    definition,
                    parameter,
                    Some(count),
                )
                .err()
            });
        let option_error = write_distance_parameter_options(
            &mut self.tabs[i].scene.session.document,
            definition,
            parameter,
            kind,
            &options,
        );
        if let Some(error) = value_sets.err().or(grip_error).or(option_error) {
            self.command_line.push_error(crate::t!(error).as_ref());
        }
        self.tabs[i].scene.bump_block_definition(definition);
        self.tabs[i].dirty = true;
        self.tabs[i].active_cmd = None;
        self.tabs[i].scene.clear_preview_wire();
        self.finish_pending_history(i);
        self.refresh_properties();
        self.command_line
            .push_output(crate::tf!("{} parameter placed.", crate::t!(kind.name())).as_ref());
        self.finish_parameter_set_placement(i, parameter)
    }

    pub(in crate::app) fn point_parameter_placement_error(&self) -> Option<&'static str> {
        self.parameter_placement_error("POINT")
    }

    pub(in crate::app) fn parameter_placement_error(&self, kind: &str) -> Option<&'static str> {
        let tab = &self.tabs[self.active_tab];
        let Some(session) = tab.active_block_edit_session() else {
            return Some("Open a block in the Block Editor before placing a parameter.");
        };
        match kind.to_ascii_uppercase().as_str() {
            "BASEPOINT" | "BASE" | "B" => crate::scene::block_basepoint::placement_error(
                &tab.scene.session.document,
                session.br_handle,
            ),
            "LOOKUP" => {
                crate::scene::block_lookup::placement_error(&tab.scene.session.document, session.br_handle)
            }
            "POINT" | "O" => crate::scene::block_point_parameter::placement_error(
                &tab.scene.session.document,
                session.br_handle,
            ),
            "" => None,
            "LINEAR" | "L" | "POLAR" | "PO" | "P" | "XY" | "X" => {
                crate::scene::block_distance_parameter::placement_error(
                    &tab.scene.session.document,
                    session.br_handle,
                )
            }
            "VISIBILITY" | "V" => {
                visibility::placement_error(&tab.scene.session.document, session.br_handle)
            }
            other => match crate::scene::block_orientation_parameter::Kind::parse(other) {
                Some(kind) => crate::scene::block_orientation_parameter::placement_error(
                    &tab.scene.session.document,
                    session.br_handle,
                    kind,
                ),
                None => Some("Invalid option keyword."),
            },
        }
    }

    pub(in crate::app) fn handle_place_block_point_parameter(
        &mut self,
        result: crate::command::CmdResult,
    ) -> Task<Message> {
        let crate::command::CmdResult::Edit(DocumentEdit::PlaceBlockPointParameter {
            document_id,
            definition,
            location,
            label,
            options,
        }) = result
        else {
            unreachable!()
        };
        let i = self.active_tab;
        if self.tabs[i].id != document_id
            || self.tabs[i]
                .active_block_edit_session()
                .map(|session| session.br_handle)
                != Some(definition)
        {
            self.command_line.push_error(
                crate::t!("The parameter's Block Editor session is no longer active.").as_ref(),
            );
            return Task::none();
        }
        if let Some(error) = self.point_parameter_placement_error() {
            self.command_line.push_error(crate::t!(error).as_ref());
            return Task::none();
        }
        if !location.is_finite() || !label.is_finite() {
            self.command_line
                .push_error(crate::t!("Specify finite parameter and label locations.").as_ref());
            return Task::none();
        }
        self.push_undo_snapshot(i, "Point parameter");
        let created = crate::scene::block_point_parameter::create(
            &mut self.tabs[i].scene.session.document,
            definition,
            document::types::Vector3::new(location.x, location.y, location.z),
            document::types::Vector3::new(label.x, label.y, label.z),
        );
        let parameter = match created {
            Ok(parameter) => parameter,
            Err(error) => return self.parameter_not_placed(i, error),
        };
        let option_error = {
            use crate::scene::block_authoring::metadata;
            let document = &mut self.tabs[i].scene.session.document;
            let name = options
                .name
                .map(|value| metadata::set_parameter_name(document, definition, parameter, &value));
            let description = options.description.map(|value| {
                metadata::set_text(
                    document,
                    definition,
                    parameter,
                    metadata::Field::Description,
                    &value,
                )
            });
            let label = options.label.map(|value| {
                metadata::set_text(
                    document,
                    definition,
                    parameter,
                    metadata::Field::Name,
                    &value,
                )
            });
            let chain = options
                .chain
                .map(|value| metadata::set_chain(document, definition, parameter, value));
            let palette = options
                .palette
                .map(|value| metadata::set_visible(document, definition, parameter, value));
            name.into_iter()
                .chain(description)
                .chain(label)
                .chain(chain)
                .chain(palette)
                .find_map(Result::err)
        };
        if let Some(error) = option_error {
            self.command_line.push_error(crate::t!(error).as_ref());
        }
        self.tabs[i].scene.bump_block_definition(definition);
        self.tabs[i].dirty = true;
        self.tabs[i].active_cmd = None;
        self.tabs[i].scene.clear_preview_wire();
        self.finish_pending_history(i);
        self.refresh_properties();
        self.command_line
            .push_output(crate::t!("Point parameter placed.").as_ref());
        self.finish_parameter_set_placement(i, parameter)
    }

    pub(in crate::app) fn visibility_placement_error(&self) -> Option<&'static str> {
        let tab = &self.tabs[self.active_tab];
        let Some(session) = tab.active_block_edit_session() else {
            return Some("Open a block in the Block Editor before placing a parameter.");
        };
        visibility::placement_error(&tab.scene.session.document, session.br_handle)
    }

    pub(in crate::app) fn handle_place_block_visibility_parameter(
        &mut self,
        document_id: u64,
        definition: Handle,
        location: glam::DVec3,
    ) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].id != document_id
            || self.tabs[i]
                .active_block_edit_session()
                .map(|session| session.br_handle)
                != Some(definition)
        {
            self.command_line.push_error(
                crate::t!("The parameter's Block Editor session is no longer active.").as_ref(),
            );
            return Task::none();
        }
        if let Some(error) = self.visibility_placement_error() {
            self.command_line.push_error(crate::t!(error).as_ref());
            return Task::none();
        }
        if !location.is_finite() {
            self.command_line
                .push_error(crate::t!("Specify a finite parameter location.").as_ref());
            return Task::none();
        }
        self.push_undo_snapshot(i, "Visibility parameter");
        let document = &mut self.tabs[i].scene.session.document;
        let created = visibility::create(
            document,
            definition,
            document::types::Vector3::new(location.x, location.y, location.z),
        );
        let Some(parameter) = created else {
            return self.parameter_not_placed(i, "The parameter is unavailable.");
        };
        self.tabs[i].scene.bump_block_definition(definition);
        self.tabs[i].dirty = true;
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.finish_pending_history(i);
        self.refresh_properties();
        self.command_line.push_output(
            crate::t!("Visibility parameter placed. Use BVSTATE to manage its states.").as_ref(),
        );
        self.finish_parameter_set_placement(i, parameter)
    }

    /// The block open in the Block Editor, or an error naming `command`.
    fn visibility_block(&mut self, i: usize, command: &str) -> Option<Handle> {
        let block = self.tabs[i]
            .active_block_edit_session()
            .map(|session| session.br_handle);
        if block.is_none() {
            self.command_line.push_error(
                crate::tf!(
                    "{}: open the block in the Block Editor first (BEDIT).",
                    command
                )
                .as_ref(),
            );
        }
        block
    }

    /// The block's visibility parameter, made when it has none: its grip
    /// sits on the block's base point.
    fn visibility_parameter(&mut self, i: usize, block: Handle) -> Option<Handle> {
        let document = &mut self.tabs[i].scene.session.document;
        let base = document
            .block_records
            .iter()
            .find(|record| record.handle == block)
            .and_then(
                |record| match document.get_entity(record.block_entity_handle) {
                    Some(EntityType::Block(begin)) => Some(begin.base_point),
                    _ => None,
                },
            )
            .unwrap_or(document::types::Vector3::ZERO);
        visibility::create(document, block, base)
    }

    /// The state the block shows in the editor.
    pub(in crate::app) fn visibility_current(&self, i: usize, block: Handle) -> usize {
        let scene = &self.tabs[i].scene;
        scene
            .session.visibility.visibility_states
            .get(&block)
            .copied()
            .filter(|index| {
                visibility::parameter(&scene.session.document, block)
                    .is_some_and(|parameter| *index < parameter.states.len())
            })
            .unwrap_or_else(|| {
                visibility::parameter(&scene.session.document, block).map_or(0, |parameter| {
                    visibility::shown_state(&scene.session.document, parameter.handle)
                })
            })
    }

    pub(in crate::app) fn show_visibility_state(
        &mut self,
        i: usize,
        block: Handle,
        parameter: Handle,
        state: usize,
    ) {
        let changed = visibility::apply_state_changes(&mut self.tabs[i].scene.session.document, parameter, state);
        self.tabs[i].scene.session.visibility.visibility_states.insert(block, state);
        let delta: Vec<(Handle, crate::scene::ChangeKind)> = changed
            .into_iter()
            .map(|h| (h, crate::scene::ChangeKind::Modified))
            .collect();
        self.tabs[i]
            .scene
            .bump_entities_with_block_deps(&delta, &[block], &[], false);
        self.tabs[i].dirty = true;
        if let Some(name) =
            visibility::state_names(&self.tabs[i].scene.session.document, parameter).get(state)
        {
            self.command_line
                .push_output(crate::tf!("Current visibility state: {}", name).as_ref());
        }
    }

    /// BVSTATE, BVHIDE and BVSHOW refuse a block whose visibility
    /// parameter cannot be placed; reports why and answers `true`.
    fn bv_placement_refused(&mut self, i: usize) -> bool {
        let Some(block) = self.tabs[i]
            .active_block_edit_session()
            .map(|session| session.br_handle)
        else {
            return false;
        };
        if visibility::parameter(&self.tabs[i].scene.session.document, block).is_some() {
            return false;
        }
        match visibility::placement_error(&self.tabs[i].scene.session.document, block) {
            Some(error) => {
                self.command_line.push_error(crate::t!(error).as_ref());
                true
            }
            None => false,
        }
    }

    pub(super) fn dispatch_bvisibility(&mut self, cmd: &str, _i: usize) -> Option<Task<Message>> {
        let variable = cmd.strip_prefix("SETVAR ").unwrap_or(cmd);
        if let Some(value) = variable
            .strip_prefix("BVMODE")
            .filter(|rest| rest.is_empty() || rest.starts_with(' '))
        {
            let value = value.trim();
            // Inline command probing may have opened the bare variable prompt.
            if !value.is_empty() && self.pending.pending_setvar.as_deref() == Some("BVMODE") {
                self.pending.pending_setvar = None;
            }
            match value {
                "" => {
                    self.command_line.push_output(
                        crate::tf!(
                            "BVMODE: enter 0 (hide) or 1 (show dimmed) <{}>:",
                            u8::from(self.block_dialogs.block_visibility_mode)
                        )
                        .as_ref(),
                    );
                    self.pending.pending_setvar = Some("BVMODE".into());
                }
                "TOGGLE" => {
                    self.block_dialogs.block_visibility_mode = !self.block_dialogs.block_visibility_mode;
                    self.sync_block_visibility_display();
                }
                value @ ("0" | "1") => {
                    self.block_dialogs.block_visibility_mode = value == "1";
                    self.sync_block_visibility_display();
                    self.command_line
                        .push_output(crate::tf!("BVMODE = {}", value).as_ref());
                }
                _ => self
                    .command_line
                    .push_error(crate::t!("BVMODE: only 0 or 1 is allowed.").as_ref()),
            }
            return Some(Task::none());
        }
        None
    }

    pub(in crate::app) fn finish_parameter_set_placement(
        &mut self,
        i: usize,
        parameter: Handle,
    ) -> Task<Message> {
        match self.tabs[i].pending_parameter_set_follow_up.take() {
            Some(follow_up @ ("XY_MOVE_BOX_SET" | "XY_STRETCH_BOX_SET")) => {
                let kind = if follow_up == "XY_MOVE_BOX_SET" {
                    crate::scene::block_actions::Kind::Move
                } else {
                    crate::scene::block_actions::Kind::Stretch
                };
                self.tabs[i].pending_xy_box_set = Some((parameter, kind, 0));
                self.start_xy_box_set_action(parameter, kind, 0)
            }
            Some(follow_up @ ("MOVE_PAIR" | "STRETCH_PAIR")) => {
                let kind = if follow_up == "MOVE_PAIR" {
                    crate::scene::block_actions::Kind::Move
                } else {
                    crate::scene::block_actions::Kind::Stretch
                };
                self.tabs[i].pending_action_pair = Some((parameter, kind, 0));
                self.start_parameter_pair_action(parameter, kind, 0)
            }
            Some("BLOOKUPTABLE") => {
                // The row asks for its table editor directly: the command of
                // the same name is the one the action-bar preference refuses,
                // so routing through it would leave the row inert. It opens the
                // table of the parameter the row just placed, not whichever one
                // the definition happens to list first.
                let definition = self.tabs[i]
                    .active_block_edit_session()
                    .map(|session| session.br_handle);
                let name = definition
                    .and_then(|definition| {
                        crate::scene::block_lookup::parameters(
                            &self.tabs[i].scene.session.document,
                            definition,
                        )
                        .into_iter()
                        .find(|(handle, _)| *handle == parameter)
                        .map(|(_, parameter)| parameter.lookup_name.clone())
                    })
                    .unwrap_or_default();
                self.open_lookup_table(&name)
            }
            Some(command) if command.starts_with("BACTION ") => self
                .start_block_action_for_parameter(
                    command.trim_start_matches("BACTION "),
                    parameter,
                ),
            Some(command) => self.dispatch_command(command),
            None => Task::none(),
        }
    }
}

fn start_bparameterset_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let label = crate::app::commands::words_after_verb(cmd);
    let Some(set) = crate::modules::block_editor::parameter_set::get(label) else {
        app.command_line
            .push_error(crate::t!("This Parameter Set is not supported yet.").as_ref());
        return Some(Task::none());
    };
    // Starting a row replaces whatever the previous row left
    // half-done; a follow-up from an earlier run must not fire
    // against this one's parameter.
    app.tabs[i].pending_parameter_set_follow_up = None;
    let already_authored = set.parameter == "VISIBILITY"
        && app.tabs[i]
            .active_block_edit_session()
            .is_some_and(|session| {
                visibility::parameter(&app.tabs[i].scene.session.document, session.br_handle)
                    .is_some()
            });
    if already_authored {
        // A row on a definition that already has the parameter is a
        // request to edit it, not a placement that failed: the
        // states dialog is where its states are managed.
        return Some(app.dispatch_command(set.follow_up));
    }
    if let Some(error) = app.parameter_placement_error(set.parameter) {
        app.command_line.push_error(crate::t!(error).as_ref());
        return Some(Task::none());
    }
    app.tabs[i].pending_parameter_set_follow_up = Some(set.follow_up);
    // A box or pair set places its parameter before it knows
    // whether the operator will finish the action steps, so the
    // definition as it stands is kept until the set ends.
    app.tabs[i].pending_set_snapshot = matches!(
        set.follow_up,
        "XY_MOVE_BOX_SET" | "XY_STRETCH_BOX_SET" | "MOVE_PAIR" | "STRETCH_PAIR"
    )
    .then(|| Box::new((app.tabs[i].scene.session.document.clone(), app.tabs[i].dirty)));
    Some(app.dispatch_command(&format!("BPARAMETER {}", set.parameter)))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["BPARAMETERSET"],
    start_bparameterset_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "BPARAMETERSET ",
    start: start_bparameterset_args,
});

fn start_bactionbar_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    Some(app.start_action_bar_command(crate::app::commands::words_after_verb(cmd)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BACTIONBAR"],
    start_bactionbar_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "BACTIONBAR ",
    start: start_bactionbar_args,
});

fn start_blookuptable_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    Some(app.open_lookup_table(crate::app::commands::words_after_verb(cmd)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BLOOKUPTABLE"],
    start_blookuptable_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "BLOOKUPTABLE ",
    start: start_blookuptable_args,
});

fn start_bparameter_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let Some(block) = app.visibility_block(i, "BPARAMETER") else {
        return Some(Task::none());
    };
    let parameter_type = crate::app::commands::words_after_verb(cmd);
    if let Some(kind) =
        crate::modules::block_editor::single_parameter::Kind::parse(parameter_type)
    {
        let command =
            crate::modules::block_editor::single_parameter::SingleParameterCommand::new(
                app.tabs[i].id,
                block,
                kind,
            )
            .with_default_name(crate::scene::block_lookup::next_name(
                &app.tabs[i].scene.session.document,
                block,
            ));
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        return Some(Task::none());
    }
    if let Some(kind) =
        crate::scene::block_orientation_parameter::Kind::parse(parameter_type)
    {
        let mut command = crate::modules::block_editor::orientation_parameter::OrientationParameterCommand::new(app.tabs[i].id,block,kind);
        if kind == crate::scene::block_orientation_parameter::Kind::Rotation {
            let name = crate::scene::block_authoring::metadata::next_parameter_name(
                &app.tabs[i].scene.session.document,
                block,
                kind.name(),
            )
            .unwrap_or_else(|_| kind.name().to_owned());
            // The label question shows the plain word; the created
            // parameter takes the name the prompt offered.
            command = command.with_name(name).with_label("Angle".to_owned());
        } else if kind == crate::scene::block_orientation_parameter::Kind::Flip {
            // Scene creation always names a Flip parameter `Flip`,
            // so the prompt default must not be numbered.
            let label =
                crate::scene::block_orientation_parameter::next_flip_state_label(
                    &app.tabs[i].scene.session.document,
                    block,
                );
            command = command.with_name("Flip".to_owned()).with_label(label);
        }
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        return Some(Task::none());
    }
    if let Some(kind) =
        crate::scene::block_distance_parameter::Kind::parse(parameter_type)
    {
        let mut command = crate::modules::block_editor::distance_parameter::DistanceParameterCommand::new(app.tabs[i].id, block, kind);
        let name = crate::scene::block_authoring::metadata::next_parameter_name(
            &app.tabs[i].scene.session.document,
            block,
            kind.name(),
        )
        .unwrap_or_else(|_| kind.name().to_owned());
        command = command.with_name(name);
        command = match kind {
            crate::scene::block_distance_parameter::Kind::Polar => {
                let [distance, angle] =
                    crate::scene::block_distance_parameter::next_polar_labels(
                        &app.tabs[i].scene.session.document,
                        block,
                    );
                command.with_labels(distance, angle)
            }
            crate::scene::block_distance_parameter::Kind::Linear => {
                // A Linear parameter asks for one label only.
                let distance =
                    crate::scene::block_distance_parameter::next_distance_label(
                        &app.tabs[i].scene.session.document,
                        block,
                    );
                command.with_labels(distance, String::new())
            }
            crate::scene::block_distance_parameter::Kind::XY => {
                let [horizontal, vertical] =
                    crate::scene::block_distance_parameter::next_xy_labels(
                        &app.tabs[i].scene.session.document,
                        block,
                    );
                command.with_xy_labels(horizontal, vertical)
            }
        };
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        return Some(Task::none());
    }
    if parameter_type.eq_ignore_ascii_case("POINT")
        || parameter_type.eq_ignore_ascii_case("O")
    {
        let command =
            crate::modules::block_editor::point_parameter::PointParameterCommand::new(
                app.tabs[i].id,
                block,
            )
            .with_defaults(
                "Point".to_owned(),
                crate::scene::block_point_parameter::next_position_name(
                    &app.tabs[i].scene.session.document,
                    block,
                ),
            );
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        return Some(Task::none());
    }
    if !parameter_type.is_empty()
        && !parameter_type.eq_ignore_ascii_case("VISIBILITY")
        && !parameter_type.eq_ignore_ascii_case("V")
    {
        app.command_line
            .push_rejection(crate::t!("Invalid option keyword.").as_ref());
        return Some(Task::none());
    }
    let command = crate::modules::block_editor::visibility_parameter::VisibilityParameterCommand::new(app.tabs[i].id, block, parameter_type.is_empty());
    app.command_line.push_info(&command.prompt());
    app.command_line.set_step_options(command.options());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BPARAMETER"],
    start_bparameter_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "BPARAMETER ",
    start: start_bparameter_args,
});

fn start_resetblock(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    Some(app.reset_selected_block_references(cmd == "RESETBLOCK APPLY"))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["RESETBLOCK", "RESETBLOCK APPLY"],
    start_resetblock
));

fn start_bvstate_dialog(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    if let Some(context) = app.block_visibility_context() {
        return Some(app.handle_block_visibility(
            crate::ui::window::block_visibility::Action::Open(context.target),
        ));
    }
    app.command_line.push_error(
        crate::t!("Place a Visibility parameter in the Block Editor first.").as_ref(),
    );
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BVSTATE DIALOG"],
    start_bvstate_dialog
));

fn start_bvstate(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.bv_placement_refused(i) {
        return Some(Task::none());
    }
    // Outside the Block Editor, visibility_block has said why: the command
    // is handled, so no "Unknown command" follows.
    let Some(block) = app.visibility_block(i, "BVSTATE") else {
        return Some(Task::none());
    };
    let document = &app.tabs[i].scene.session.document;
    let names = visibility::parameter(document, block)
        .map(|parameter| visibility::state_names(document, parameter.handle))
        .unwrap_or_else(|| vec!["VisibilityState0".to_string()]);
    let current = app.visibility_current(i, block);
    if let Some(name) = names.get(current) {
        app.command_line
            .push_output(crate::tf!("Current visibility state: {}", name).as_ref());
    }
    let command = BvStateCommand::new(names, current);
    app.command_line.push_info(&command.prompt());
    app.command_line.set_step_options(command.options());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BVSTATE"],
    start_bvstate
));

fn start_bvhide_2(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    if app.bv_placement_refused(i) {
        return Some(Task::none());
    }
    // As in BVSTATE: the refusal is the answer.
    if app.visibility_block(i, cmd).is_none() {
        return Some(Task::none());
    }
    let hide = cmd == "BVHIDE";
    let pending = if hide { "_BVHIDE" } else { "_BVSHOW" };
    if !app.tabs[i].scene.session.selection_set.selected.is_empty() {
        return Some(app.dispatch_command(pending));
    }
    let prompt = if hide {
        "Select objects to hide:"
    } else {
        "Select objects to make visible:"
    };
    use crate::modules::draw::select::SelectObjectsCommand;
    let command = SelectObjectsCommand::with_prompt(cmd, pending, prompt);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BVHIDE", "BVSHOW"],
    start_bvhide_2
));

fn start_bvhide(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    if app.bv_placement_refused(i) {
        return Some(Task::none());
    }
    // As in BVSTATE: the refusal is the answer.
    let Some(block) = app.visibility_block(i, &cmd[1..]) else {
        return Some(Task::none());
    };
    let handles: Vec<Handle> = app.tabs[i]
        .scene
        .selected_handles_in_order()
        .into_iter()
        .filter(|handle| {
            app.tabs[i]
                .scene
                .session.document
                .get_entity(*handle)
                .is_some_and(|entity| entity.common().owner_handle == block)
        })
        .collect();
    app.push_undo_snapshot(i, &cmd[1..]);
    let parameter = app.visibility_parameter(i, block)?;
    let current = app.visibility_current(i, block);
    visibility::set_visible(
        &mut app.tabs[i].scene.session.document,
        parameter,
        current,
        &handles,
        cmd == "_BVSHOW",
    );
    app.tabs[i].scene.session.deselect_all();
    app.show_visibility_state(i, block, parameter, current);
    app.tabs[i].active_cmd = None;
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_BVHIDE", "_BVSHOW"],
    start_bvhide
));

fn start_bvstate_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    if app.bv_placement_refused(i) {
        return Some(Task::none());
    }
    // Outside the Block Editor, visibility_block has said why: the command
    // is handled, so no "Unknown command" follows.
    let Some(block) = app.visibility_block(i, "BVSTATE") else {
        return Some(Task::none());
    };
    let fields: Vec<&str> = cmd.split(SEP).skip(1).collect();
    app.push_undo_snapshot(i, "BVSTATE");
    let parameter = app.visibility_parameter(i, block)?;
    let current = app.visibility_current(i, block);
    let document = &mut app.tabs[i].scene.session.document;
    let index = |document: &Document, name: &str| {
        visibility::state_names(document, parameter)
            .iter()
            .position(|candidate| candidate.eq_ignore_ascii_case(name))
    };
    let shown = match fields.as_slice() {
        ["NEW", name] => visibility::add_state(document, parameter, name, current),
        ["NEW", name, choice] => {
            let mode = if choice.eq_ignore_ascii_case("SHOW") {
                visibility::NewStateVisibility::Show
            } else if choice.eq_ignore_ascii_case("HIDE") {
                visibility::NewStateVisibility::Hide
            } else {
                visibility::NewStateVisibility::Keep
            };
            visibility::add_state_with(document, block, parameter, name, current, mode)
        }
        ["SET", name] => index(document, name),
        ["RENAME", from, to] => {
            if let Some(state) = index(document, from) {
                visibility::rename_state(document, parameter, state, to);
            }
            Some(current)
        }
        ["DELETE", name] => index(document, name).map(|state| {
            visibility::delete_state(document, parameter, state);
            let count = visibility::state_names(document, parameter).len();
            if current == state || current >= count {
                0
            } else if current > state {
                current - 1
            } else {
                current
            }
        }),
        _ => None,
    };
    app.show_visibility_state(i, block, parameter, shown.unwrap_or(current));
    app.tabs[i].active_cmd = None;
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_BVSTATE",
    start: start_bvstate_args,
});

fn start_bactionset(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.start_block_action_set())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BACTIONSET"],
    start_bactionset
));

fn start_bassociate(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.start_block_action_association())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BASSOCIATE"],
    start_bassociate
));

fn start_baction_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    Some(
        app.start_block_action(if cmd == "BARRAY" || cmd.starts_with("BARRAY ") {
            "ARRAY"
        } else {
            cmd.split_once(' ').map_or("", |(_, args)| args.trim())
        }),
    )
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BACTION", "BACTIONTOOL", "BARRAY"],
    start_baction_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "BACTION ",
    start: start_baction_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "BACTIONTOOL ",
    start: start_baction_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "BARRAY ",
    start: start_baction_args,
});

fn start_bpropertiestable_args(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.open_block_properties_table())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BTABLE", "BPROPERTIESTABLE"],
    start_bpropertiestable_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "BPROPERTIESTABLE ",
    start: start_bpropertiestable_args,
});

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 200,
    dispatch: |app, cmd, i| app.dispatch_bvisibility(cmd, i),
});
