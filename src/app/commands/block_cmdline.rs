//! Command-line Block Definition commands: -BLOCK, -WBLOCK, -BEDIT,
//! ATTSYNC, INSBASE, and the BATTMAN check for attributed blocks. The
//! interactive steps live in `modules::insert::block_cmdline`.

use crate::app::{Message, OpenCADStudio};
use crate::modules::insert::block_cmdline::{
    AttsyncCommand, BlockReplaceCommand, BlockTable, DashBeditCommand, DashBlockCommand,
    DashWblockCommand, WblockSource,
};
use iced::Task;
use crate::ui::window::wblock::WblockMsg;

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["INSBASE"]));

/// The definition `attribute` stands for, moved to the block's own space with
/// `inverse`, the inverse of its reference's placement.
fn definition_from_attribute(
    attribute: &document::entities::AttributeEntity,
    prompt: String,
    inverse: &document::types::Transform,
) -> document::entities::AttributeDefinition {
    use document::entities::AttributeDefinition;
    use document::Entity as _;

    let mut definition =
        AttributeDefinition::new(attribute.tag.clone(), prompt, attribute.value.clone());
    let mut local = attribute.clone();
    local.apply_transform(inverse);
    definition.insertion_point = local.insertion_point;
    definition.alignment_point = local.alignment_point;
    definition.height = local.height;
    definition.rotation = local.rotation;
    definition.width_factor = local.width_factor;
    definition.oblique_angle = local.oblique_angle;
    definition.text_style = local.text_style;
    definition.text_generation_flags = local.text_generation_flags;
    definition.horizontal_alignment = local.horizontal_alignment;
    definition.vertical_alignment = local.vertical_alignment;
    definition.flags = local.flags;
    definition.field_length = local.field_length;
    definition.normal = local.normal;
    definition.mtext_flag = local.mtext_flag;
    definition.is_multiline = local.is_multiline;
    definition.line_count = local.line_count;
    definition.embedded_mtext = local.embedded_mtext;
    definition.lock_position = local.lock_position;
    definition.common = local.common;
    definition
}

impl OpenCADStudio {

    fn start_block_cmdline(&mut self, i: usize, command: Box<dyn crate::command::CadCommand>) {
        self.command_line.push_info(&command.prompt());
        self.command_line.set_step_options(command.options());
        self.tabs[i].active_cmd = Some(command);
    }

    /// The insertion base of the active space (INSBASE / BASE).
    pub(in crate::app) fn current_insertion_base(&self, i: usize) -> glam::DVec3 {
        let header = &self.tabs[i].scene.session.document.header;
        let base = if self.tabs[i].scene.session.current_layout != "Model" {
            header.paper_space_insertion_base
        } else {
            header.model_space_insertion_base
        };
        glam::DVec3::new(base.x, base.y, base.z)
    }

    /// Rebuild the attributes of every editable reference of `block` from the
    /// block's attribute definitions, in their order: each attribute takes
    /// its definition's placement and text settings through the reference's
    /// transform, keeps the value it had (new ones take the default), and
    /// attributes whose definition is gone are dropped.
    pub(in crate::app) fn attsync_block(&mut self, i: usize, block: &str) {
        self.attsync_block_with(i, block, true);
    }

    /// [`Self::attsync_block`] for several blocks in one undo step.
    pub(in crate::app) fn attsync_blocks(&mut self, i: usize, blocks: &[String]) {
        if let [block] = blocks {
            return self.attsync_block(i, block);
        }
        self.push_undo_snapshot(i, "ATTSYNC");
        for block in blocks {
            self.attsync_block_with(i, block, false);
        }
    }

    /// [`Self::attsync_block`], opening its own undo step only when `undo`.
    pub(in crate::app) fn attsync_block_with(&mut self, i: usize, block: &str, undo: bool) {
        let changes = self.attsync_block_collect(i, block, undo);
        if !changes.is_empty() {
            self.tabs[i].scene.bump_entities(&changes);
            self.tabs[i].dirty = true;
        }
    }

    /// Apply attribute synchronization to unlocked references of `block` and
    /// return the modified reference handles without publishing a scene bump.
    pub(in crate::app) fn attsync_block_collect(
        &mut self,
        i: usize,
        block: &str,
        undo: bool,
    ) -> Vec<(document::Handle, crate::scene::ChangeKind)> {
        let doc = &self.tabs[i].scene.session.document;
        let attdefs = block_attribute_definitions(doc, block);
        let base = crate::scene::render_graph::block_base_point(doc, block);
        // A dynamic block's references point at their own anonymous
        // representation, so they are found through the definition.
        let def = doc.block_records.get(block).map(|br| br.handle);
        let inserts: Vec<_> = doc
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Insert(insert)
                    if (insert.block_name.eq_ignore_ascii_case(block)
                        || def.is_some()
                            && doc.dynamic_definition_for_insert(insert.common.handle) == def)
                        && !self.tabs[i].scene.is_layer_locked(insert.common.handle) =>
                {
                    Some(insert.common.handle)
                }
                _ => None,
            })
            .collect();
        if inserts.is_empty() {
            return Vec::new();
        }
        // A definition that hosts a field hands it to every reference's
        // attribute. The rebuild below creates fresh attributes, which do not
        // carry the definition's field dictionary, so the field has to be
        // copied onto each reference after its attributes exist.
        let attribute_fields = crate::entities::field::block_has_attribute_fields(doc, block);
        if undo {
            self.push_undo_snapshot(i, "ATTSYNC");
        }
        let mut changes = Vec::new();
        for handle in inserts {
            let rebuilt = self.rebuild_block_attributes(i, handle, &attdefs, base);
            let fielded = attribute_fields
                && !crate::entities::field::attach_attribute_fields(
                    &mut self.tabs[i].scene.session.document,
                    handle,
                )
                .is_empty();
            if rebuilt || fielded {
                changes.push((handle, crate::scene::ChangeKind::Modified));
            }
        }
        if !changes.is_empty() {
            self.tabs[i].dirty = true;
        }
        changes
    }

    /// Rebuild one reference's attributes from the definitions, in their
    /// order, keeping each value by tag and dropping attributes whose
    /// definition is gone. A field on an attribute is part of its value and
    /// stays with it. Returns whether the reference changed.
    fn rebuild_block_attributes(
        &mut self,
        i: usize,
        handle: document::Handle,
        attdefs: &[document::entities::AttributeDefinition],
        base: document::types::Vector3,
    ) -> bool {
        use document::Entity as _;
        let document = &self.tabs[i].scene.session.document;
        let Some(document::EntityType::Insert(ins)) = document.get_entity(handle) else {
            return false;
        };
        let holds_field = |dictionary: &document::Handle| {
            crate::scene::annotative::as_dict(document, *dictionary)
                .is_some_and(|entries| entries.get("ACAD_FIELD").is_some())
        };
        let transform = crate::scene::render_graph::insert_transform_with_base(ins, base);
        let had_end = ins.seqend_handle;
        let mut rebuilt = Vec::with_capacity(attdefs.len());
        for def in attdefs {
            let previous = ins
                .attributes
                .iter()
                .find(|a| a.tag.eq_ignore_ascii_case(&def.tag));
            let mut attribute = document::entities::AttributeEntity::from_definition(
                def,
                previous.map(|a| a.value.clone()),
            );
            attribute.apply_transform(&transform);
            attribute.common.handle = previous.map_or(document::Handle::NULL, |a| a.common.handle);
            attribute.common.owner_handle = handle;
            // The attribute keeps its handle, so a field left without this
            // dictionary would still update it and could not be removed.
            attribute.common.xdictionary_handle = previous
                .and_then(|a| a.common.xdictionary_handle)
                .filter(holds_field);
            rebuilt.push(attribute);
        }
        for attribute in &mut rebuilt {
            // The placements at other annotation scales follow the old
            // definition.
            if let Some(dictionary) = attribute.common.xdictionary_handle {
                crate::scene::annotative::remove_scale_placements(
                    &mut self.tabs[i].scene.session.document,
                    dictionary,
                );
            }
            if attribute.common.handle.is_null() {
                attribute.common.handle = self.tabs[i].scene.session.document.allocate_handle();
            }
            // The definition's own text object cannot be shared with the
            // attribute that copies it, any more than its handle can be.
            if let Some(model) = &mut attribute.embedded_mtext {
                model.common.handle = self.tabs[i].scene.session.document.allocate_handle();
                model.common.owner_handle = attribute.common.handle;
                model.common.raw_record = None;
                model.common.xdictionary_handle = None;
                model.common.reactors.clear();
            }
        }
        let end = if rebuilt.is_empty() {
            None
        } else if let Some(end) = had_end {
            Some(end)
        } else {
            Some(self.tabs[i].scene.session.document.allocate_handle())
        };
        if let Some(document::EntityType::Insert(ins)) =
            self.tabs[i].scene.session.document.get_entity_mut(handle)
        {
            ins.attributes = rebuilt;
            ins.seqend_handle = end;
            true
        } else {
            false
        }
    }

    /// ATTREDEF: make the attributes of one reference the block's attribute
    /// definitions, then synchronise every reference to them. The reference's
    /// world placement is folded back through the insert transform, so the
    /// definitions keep sitting on the geometry they were authored against.
    pub(in crate::app) fn attredef_block(&mut self, i: usize, block: &str) {
        use document::entities::{AttributeDefinition, EntityType};

        let doc = &self.tabs[i].scene.session.document;
        let Some(record) = doc
            .block_records
            .iter()
            .find(|record| record.name.eq_ignore_ascii_case(block))
        else {
            self.command_line
                .push_error(crate::tf!("ATTREDEF: no block named \"{block}\".").as_ref());
            return;
        };
        let name = record.name.clone();
        let record_handle = record.handle;
        let mut old_attdefs: Vec<document::Handle> = record
            .entity_handles
            .iter()
            .copied()
            .filter(|handle| {
                matches!(
                    doc.get_entity(*handle),
                    Some(EntityType::AttributeDefinition(_))
                )
            })
            .collect();
        let old_definitions: Vec<AttributeDefinition> = old_attdefs
            .iter()
            .filter_map(|handle| match doc.get_entity(*handle) {
                Some(EntityType::AttributeDefinition(definition)) => Some(definition.as_ref().clone()),
                _ => None,
            })
            .collect();

        // Prefer a selected reference as the template; otherwise the first
        // reference of the block is the one whose attributes are kept.
        let selected: rustc_hash::FxHashSet<_> =
            self.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        let references: Vec<document::Handle> = doc
            .entities()
            .filter_map(|entity| match entity {
                EntityType::Insert(insert) if insert.block_name.eq_ignore_ascii_case(&name) => {
                    Some(insert.common.handle)
                }
                _ => None,
            })
            .collect();
        let Some(template_handle) = references
            .iter()
            .copied()
            .find(|handle| selected.contains(handle))
            .or_else(|| references.first().copied())
        else {
            self.command_line.push_error(
                crate::tf!("ATTREDEF: no reference of \"{name}\" to redefine from.").as_ref(),
            );
            return;
        };
        let Some(EntityType::Insert(template)) = doc.get_entity(template_handle) else {
            return;
        };
        if template.attributes.is_empty() {
            self.command_line.push_error(
                crate::tf!("ATTREDEF: the reference of \"{name}\" has no attributes.").as_ref(),
            );
            return;
        }

        let base = crate::scene::render_graph::block_base_point(doc, &name);
        let transform = crate::scene::render_graph::insert_transform_with_base(template, base);
        let Some(inverse) = crate::modules::draw::modify::refedit::inverse_placement(&transform)
        else {
            self.command_line.push_error(
                crate::tf!("ATTREDEF: the reference of \"{name}\" cannot be inverted.").as_ref(),
            );
            return;
        };

        let mut definitions = Vec::with_capacity(template.attributes.len());
        for attribute in &template.attributes {
            let prompt = old_definitions
                .iter()
                .find(|definition| definition.tag.eq_ignore_ascii_case(&attribute.tag))
                .map(|definition| definition.prompt.clone())
                .unwrap_or_else(|| attribute.tag.clone());
            definitions.push(definition_from_attribute(attribute, prompt, &inverse));
        }

        self.push_undo_snapshot(i, "ATTREDEF");
        let doc = &mut self.tabs[i].scene.session.document;
        let replaced: rustc_hash::FxHashSet<document::Handle> =
            old_attdefs.iter().copied().collect();
        for handle in old_attdefs.drain(..) {
            doc.remove_entity(handle);
        }
        let mut new_handles = Vec::with_capacity(definitions.len());
        for mut definition in definitions {
            definition.common.handle = doc.allocate_handle();
            definition.common.owner_handle = record_handle;
            definition.common.raw_record = None;
            definition.common.xdictionary_handle = None;
            definition.common.reactors.clear();
            if let Some(mtext) = &mut definition.embedded_mtext {
                mtext.common.handle = doc.allocate_handle();
                mtext.common.owner_handle = definition.common.handle;
                mtext.common.raw_record = None;
                mtext.common.xdictionary_handle = None;
                mtext.common.reactors.clear();
            }
            if let Ok(handle) = doc.add_entity(EntityType::AttributeDefinition(Box::new(definition))) {
                new_handles.push(handle)
            }
        }
        if let Some(record) = doc.block_records.get_mut(&name) {
            record
                .entity_handles
                .retain(|handle| !replaced.contains(handle));
            for handle in &new_handles {
                if !record.entity_handles.contains(handle) {
                    record.entity_handles.push(*handle);
                }
            }
        }

        self.attsync_block_with(i, &name, false);
        self.tabs[i].dirty = true;
        self.command_line.push_output(
            crate::tf!(
                "ATTREDEF: redefined \"{name}\" from its reference ({} attribute(s)).",
                new_handles.len()
            )
            .as_ref(),
        );
    }

    /// BLOCKREPLACE: point every reference of `old` at `new` (or, when `only`
    /// names references, just those), then rebuild their attributes from the
    /// new definition. Values whose tag survives are kept; tags only the new
    /// block defines take their default; tags only the old block had are
    /// dropped. Returns the names of the blocks that were replaced.
    pub(in crate::app) fn blockreplace(
        &mut self,
        i: usize,
        old: &str,
        new: &str,
        only: &[document::Handle],
    ) -> Option<Vec<String>> {
        let doc = &self.tabs[i].scene.session.document;
        let old_name = if only.is_empty() {
            let Some(name) = doc
                .block_records
                .iter()
                .find(|record| record.name.eq_ignore_ascii_case(old))
                .map(|record| record.name.clone())
            else {
                self.command_line
                    .push_error(crate::tf!("BLOCKREPLACE: no block named \"{old}\".").as_ref());
                return None;
            };
            name
        } else {
            String::new()
        };
        let Some(new_name) = doc
            .block_records
            .iter()
            .find(|record| record.name.eq_ignore_ascii_case(new))
            .map(|record| record.name.clone())
        else {
            self.command_line
                .push_error(crate::tf!("BLOCKREPLACE: no block named \"{new}\".").as_ref());
            return None;
        };
        if old_name.eq_ignore_ascii_case(&new_name) {
            self.command_line.push_info(
                crate::tf!("BLOCKREPLACE: \"{new_name}\" already is the target.").as_ref(),
            );
            return None;
        }
        let shown = reference_blocks(doc);
        let targets: Vec<document::Handle> = doc
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Insert(insert)
                    if (only.is_empty() && insert.block_name.eq_ignore_ascii_case(&old_name))
                        || (only.contains(&insert.common.handle)
                            && !insert.block_name.eq_ignore_ascii_case(&new_name)) =>
                {
                    Some(insert.common.handle)
                }
                _ => None,
            })
            .collect();
        if targets.is_empty() {
            if only.is_empty() {
                self.command_line.push_info(
                    crate::tf!("BLOCKREPLACE: no references of \"{old_name}\" to replace.").as_ref(),
                );
            } else {
                self.command_line.push_info(
                    crate::tf!("BLOCKREPLACE: the selected references already use \"{new_name}\".").as_ref(),
                );
            }
            return None;
        }
        let mut old_names: Vec<String> = if only.is_empty() {
            vec![old_name]
        } else {
            targets.iter().filter_map(|handle| shown.get(handle).cloned()).collect()
        };
        old_names.sort_unstable();
        old_names.dedup();
        let attdefs = block_attribute_definitions(doc, &new_name);
        let base = crate::scene::render_graph::block_base_point(doc, &new_name);

        self.push_undo_snapshot(i, "BLOCKREPLACE");
        for handle in &targets {
            if let Some(document::EntityType::Insert(insert)) =
                self.tabs[i].scene.session.document.get_entity_mut(*handle)
            {
                insert.block_name = new_name.clone();
            }
        }
        let mut changes = Vec::with_capacity(targets.len());
        for handle in &targets {
            if self.rebuild_block_attributes(i, *handle, &attdefs, base) {
                changes.push((*handle, crate::scene::ChangeKind::Modified));
            }
        }
        self.tabs[i].scene.bump_entities(&changes);
        self.tabs[i].dirty = true;
        self.command_line.push_output(
            crate::tf!(
                "BLOCKREPLACE: {} reference(s) of \"{}\" now use \"{new_name}\".",
                targets.len(),
                old_names.join("\", \"")
            )
            .as_ref(),
        );
        Some(old_names)
    }
}

/// The attribute definitions a block record owns, in its own order.
fn block_attribute_definitions(
    doc: &document::Document,
    block: &str,
) -> Vec<document::entities::AttributeDefinition> {
    doc.block_records
        .get(block)
        .map(|record| {
            record
                .entity_handles
                .iter()
                .filter_map(|handle| doc.get_entity(*handle))
                .filter_map(|entity| match entity {
                    document::EntityType::AttributeDefinition(definition) => {
                        Some(definition.as_ref().clone())
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

inventory::submit!(crate::command::CommandStart::new(&["ATTREDEF"], || {
    Box::new(crate::command::FreeTextValuePromptCommand::new(
        "ATTREDEF",
        "ATTREDEF  Enter name of block to redefine:",
    ))
}));

fn start_block(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let preselected: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    let table = BlockTable::of(&app.tabs[i].scene.session.document);
    let units = app.tabs[i].scene.session.document.header.insertion_units;
    let command =
        DashBlockCommand::new(table, app.tabs[i].ucs_xform(), preselected, units);
    app.command_line.push_output(&command.settings_line());
    app.start_block_cmdline(i, Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["-BLOCK", "-BMAKE"],
    start_block
));

fn start_wblock(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.lifecycle.read_only {
        app.command_line.push_error(
            crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
        );
        return Some(Task::none());
    }
    let preselected: Vec<_> = app.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
    let table = BlockTable::of(&app.tabs[i].scene.session.document);
    let command = DashWblockCommand::new(table, preselected);
    app.command_line.push_output(&command.settings_line());
    let typed = command_text.starts_with("_-WBLOCKFILE");
    if crate::sys::file_dia() && !app.lifecycle.headless && !typed {
        // FILEDIA 1: the output file comes from the file dialog,
        // the rest from the command line.
        return Some(Task::done(Message::Wblock(WblockMsg::Save("-".to_string()))));
    }
    app.start_block_cmdline(i, Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["-WBLOCK", "-WB"],
    start_wblock
));

// `-WBLOCK` with the file name on the same line.
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_-WBLOCKFILE"],
    start_wblock
));

fn start_bedit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].refedit_session.is_some() {
        app.command_line.push_error(
            crate::t!("BEDIT: finish the active REFEDIT (REFCLOSE) first.").as_ref(),
        );
        return Some(Task::none());
    }
    let table = BlockTable::of(&app.tabs[i].scene.session.document);
    app.start_block_cmdline(i, Box::new(DashBeditCommand::new(table)));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["-BEDIT"],
    start_bedit
));

/// BLOCKREPLACE — retarget references of one block to another and
/// rebuild their attributes from the new definition.
fn start_blockreplace(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let doc = &app.tabs[i].scene.session.document;
    let preselected: Vec<_> = app.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
    let command = BlockReplaceCommand::new(BlockTable::of(doc), reference_blocks(doc), &preselected);
    app.command_line.push_info(&crate::command::CadCommand::prompt(&command));
    app.start_block_cmdline(i, Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BLOCKREPLACE"],
    start_blockreplace
));

fn start_insbase(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let base = app.current_insertion_base(i);
    let command = crate::modules::insert::base_point::BaseCommand::insbase(base);
    app.start_block_cmdline(i, Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["INSBASE"],
    start_insbase
));

fn start_wblockfile_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    if app.lifecycle.read_only {
        app.command_line.push_error(
            crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
        );
        return Some(Task::none());
    }
    let path = cmd["_-WBLOCKFILE ".len()..].trim().to_string();
    let preselected: Vec<_> = app.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
    let table = BlockTable::of(&app.tabs[i].scene.session.document);
    let mut command = DashWblockCommand::new(table, preselected);
    let _ = crate::command::CadCommand::on_text_input(&mut command, &path);
    app.start_block_cmdline(i, Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_-WBLOCKFILE ",
    start: start_wblockfile_args,
});

fn start_wblockwrite_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.tabs[i].active_cmd = None;
    let Ok(request) =
        serde_json::from_str::<serde_json::Value>(&cmd["_WBLOCKWRITE ".len()..])
    else {
        return Some(Task::none());
    };
    let path = std::path::PathBuf::from(request["path"].as_str().unwrap_or(""));
    let source = &request["source"];
    let source = if let Some(name) = source["block"].as_str() {
        WblockSource::Block(name.to_string())
    } else if source["drawing"].as_bool() == Some(true) {
        WblockSource::Drawing
    } else {
        let handles = source["handles"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_u64())
                    .map(document::Handle::new)
                    .collect()
            })
            .unwrap_or_default();
        let b = &source["base"];
        let base = glam::DVec3::new(
            b[0].as_f64().unwrap_or(0.0),
            b[1].as_f64().unwrap_or(0.0),
            b[2].as_f64().unwrap_or(0.0),
        );
        let mode = crate::modules::insert::block_cmdline::mode_from_code(
            source["mode"].as_u64().unwrap_or(0) as u8,
        );
        WblockSource::Objects {
            handles,
            base,
            mode,
        }
    };
    let unit = app.tabs[i].scene.session.document.header.insertion_units;
    Some(app.wblock_write(i, source, path, unit))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_WBLOCKWRITE ",
    start: start_wblockwrite_args,
});

fn start_attsyncblock_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.tabs[i].active_cmd = None;
    // Several blocks (a wildcard name) are separated by tabs and share one
    // undo step.
    let blocks: Vec<String> = cmd["_ATTSYNCBLOCK ".len()..]
        .split('\t')
        .map(|b| b.trim().to_string())
        .filter(|b| !b.is_empty())
        .collect();
    app.attsync_blocks(i, &blocks);
    app.command_line.push_output("ATTSYNC complete.");
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_ATTSYNCBLOCK ",
    start: start_attsyncblock_args,
});

fn start_attredef_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let name = cmd["ATTREDEF ".len()..].trim().to_string();
    if name.is_empty() {
        app.command_line
            .push_error(crate::t!("Usage: ATTREDEF <block name>").as_ref());
        return Some(Task::none());
    }
    app.attredef_block(i, &name);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ATTREDEF ",
    start: start_attredef_args,
});

fn start_blockreplace_apply_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.tabs[i].active_cmd = None;
    let rest = &cmd["_BLOCKREPLACE_APPLY ".len()..];
    let mut parts = rest.split('\t');
    let (Some(old), Some(new)) = (parts.next(), parts.next()) else {
        return None;
    };
    let purge = parts.next() == Some("Y");
    let only: Vec<document::Handle> = parts
        .next()
        .unwrap_or("")
        .split_whitespace()
        .filter_map(|h| u64::from_str_radix(h, 16).ok().map(document::Handle::new))
        .collect();
    let replaced = app.blockreplace(i, old.trim(), new.trim(), &only);
    if !only.is_empty() {
        app.tabs[i].scene.session.deselect_all();
    }
    let finished = app.finish_dispatch(command_text);
    if let (Some(old_names), true) = (replaced, purge) {
        // An old definition goes when nothing refers to it any more; a
        // space or comma in its name would split PURGE's name list.
        let pattern = old_names
            .iter()
            .map(|name| name.chars().map(|c| if c == ' ' || c == ',' { '?' } else { c }).collect::<String>())
            .collect::<Vec<_>>()
            .join(",");
        return Some(Task::batch([finished, app.dispatch_command(&format!("PURGE BLOCKS {pattern}"))]));
    }
    Some(finished)
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_BLOCKREPLACE_APPLY ",
    start: start_blockreplace_apply_args,
});

fn start_attman_pick_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.tabs[i].active_cmd = None;
    Some(app.attman_picked(i, cmd["_ATTMAN_PICK".len()..].trim()))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_ATTMAN_PICK"],
    start_attman_pick_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_ATTMAN_PICK ",
    start: start_attman_pick_args,
});

/// The block each reference in the drawing shows: a dynamic block's own
/// definition, not its anonymous variant.
fn reference_blocks(doc: &document::Document) -> rustc_hash::FxHashMap<document::Handle, String> {
    doc.entities()
        .filter_map(|entity| match entity {
            document::EntityType::Insert(insert) => {
                let name = doc
                    .dynamic_definition_for_insert(insert.common.handle)
                    .and_then(|h| doc.block_records.iter().find(|r| r.handle == h))
                    .map_or_else(|| insert.block_name.clone(), |r| r.name.clone());
                Some((insert.common.handle, name))
            }
            _ => None,
        })
        .collect()
}

fn start_attsync(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let doc = &app.tabs[i].scene.session.document;
    let table = BlockTable::of(doc);
    let references = reference_blocks(doc);
    app.start_block_cmdline(i, Box::new(AttsyncCommand::new(table, references)));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ATTSYNC"],
    start_attsync
));

fn start_attman_args(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    if BlockTable::of(&app.tabs[i].scene.session.document)
        .attributed
        .is_empty()
    {
        app.command_line
            .push_output("This drawing contains no attributed blocks.");
        return Some(Task::none());
    }
    let preselected = app.tabs[i].scene.selected_handles_in_order();
    Some(app.open_attman(i, &preselected))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ATTMAN", "BATTMAN"],
    start_attman_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ATTMAN ",
    start: start_attman_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "BATTMAN ",
    start: start_attman_args,
});
