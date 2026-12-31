//! REFEDIT, -REFEDIT, REFSET and REFCLOSE: in-place editing of a block
//! reference or an external reference, with the reference's prompts and
//! messages. The session itself lives in `DocumentTab::refedit_session`.

use crate::app::{Message, OpenCADStudio};
use crate::modules::draw::modify::refedit::{
    apply_insert_inverse_transform, apply_insert_transform, level_hits, nesting_chain,
    rename_symbols, ChainLevel, RefCloseCommand, RefEditNames, RefEditOptionsCommand,
    RefEditPickCommand, RefEditSession, RefSetCommand, SymbolKind, NOT_CHECKED_OUT,
};
use crate::ui::window::refedit_dialog::{RefEditDialogMsg, RefEditDialogState, RefEditLevel};
use document::{EntityType, Handle};
use iced::Task;
use std::collections::{HashMap, HashSet};

mod arcs;
mod axes;
mod dimensions;
#[cfg(test)]
mod hatch_tests;
mod hatches;
#[cfg(test)]
mod polyline_tests;
#[cfg(test)]
mod rotated_tests;

fn display_refedit_members(scene: &mut crate::scene::Scene, session: &RefEditSession) {
    if axes::unequal_axes(&session.forward) {
        scene.set_refedit_placements(
            session.forward,
            session.inverse,
            session
                .initial_copies
                .iter()
                .map(|(&work, (src, copy))| (work, *src, std::sync::Arc::clone(copy))),
        );
    }
}

/// `** Command not allowed, NAME already checked out for editing **`
fn already_checked_out(name: &str) -> String {
    crate::tf!(
        "** Command not allowed, {} already checked out for editing **",
        name
    )
    .into_owned()
}

/// Follows the stored `path` of definition-owned references: each one that is
/// still there joins `chain`, and the last becomes `level`.
fn follow_reference_path(
    document: &document::Document,
    path: &[Handle],
    level: &mut crate::modules::draw::modify::refedit::ChainLevel,
    chain: &mut Vec<crate::modules::draw::modify::refedit::ChainLevel>,
) {
    for &handle in path {
        let Some(EntityType::Insert(inner)) = document.get_entity(handle) else {
            break;
        };
        let base = crate::scene::render_graph::block_base_point(document, &inner.block_name);
        let local = crate::scene::render_graph::insert_transform_with_base(inner, base);
        *level = crate::modules::draw::modify::refedit::ChainLevel {
            insert: handle,
            block_name: inner.block_name.clone(),
            forward: local.then(&level.forward),
        };
        chain.push(level.clone());
    }
}

/// The named records the captured objects bring along.
fn dependent_symbols(deps: &crate::app::ClipboardDeps) -> Vec<(SymbolKind, String)> {
    deps.layers
        .iter()
        .map(|r| (SymbolKind::Layer, r.name.clone()))
        .chain(
            deps.linetypes
                .iter()
                .map(|r| (SymbolKind::Linetype, r.name.clone())),
        )
        .chain(
            deps.text_styles
                .iter()
                .map(|r| (SymbolKind::TextStyle, r.name.clone())),
        )
        .chain(
            deps.blocks
                .iter()
                .map(|b| (SymbolKind::Block, b.name.clone())),
        )
        .collect()
}

/// A copy of the working set's object `h` as a member of the definition: under
/// the reference's own names and in the definition's space.
fn member_for_definition(
    scene: &mut crate::scene::Scene,
    session: &mut RefEditSession,
    h: Handle,
) -> Option<EntityType> {
    use crate::modules::draw::modify::explode::normalize_entity_for_block;
    let mut entity = scene.session.document.get_entity(h)?.clone();
    // Back to the reference's own dependent names.
    rename_symbols(&mut entity, &|kind, name| {
        session.names.original(kind, name).map(str::to_string)
    });
    if let EntityType::Dimension(dim) = &mut entity {
        dimensions::checkin(scene, dim, session);
    } else if axes::needs_frame(&session.forward) {
        // Even an unedited circle or a styled annotation can
        // lose information under unequal scales or a reflection.
        let doc = &scene.session.document;
        let original = session
            .initial_copies
            .get(&h)
            .and_then(|(src, initial)| Some((doc.get_entity(*src)?, initial.as_ref())));
        if let Some((source, _)) =
            original.filter(|(_, initial)| doc.get_entity(h) == Some(*initial))
        {
            entity.clone_from(source);
            entity.common_mut().handle = h;
        } else if matches!(entity, EntityType::Hatch(_)) {
            hatches::checkin(scene, &mut entity, original, &session.inverse);
        } else {
            axes::transform(&mut entity, &session.inverse);
            arcs::restore(&mut entity, original.map(|(source, _)| source));
        }
    } else {
        apply_insert_inverse_transform(&mut entity, session);
    }
    let mut entity = normalize_entity_for_block(entity);
    entity.common_mut().owner_handle = session.br_handle;
    Some(entity)
}

impl OpenCADStudio {
    /// Block references and xrefs of the current space.
    fn refedit_references(&self, i: usize) -> HashSet<Handle> {
        let space = self.tabs[i].scene.current_layout_block_handle_pub();
        self.tabs[i]
            .scene
            .session.document
            .entities()
            .filter(|e| matches!(e, EntityType::Insert(_)) && e.common().owner_handle == space)
            .map(|e| e.common().handle)
            .collect()
    }

    fn start_refedit(&mut self, i: usize, command_line: bool) -> Task<Message> {
        if let Some(session) = &self.tabs[i].refedit_session {
            let message = already_checked_out(&session.block_name);
            self.command_line.push_error(&message);
            return Task::none();
        }
        // A preselected reference needs no scan of the other definitions.
        let scene = &self.tabs[i].scene;
        if let [(handle, EntityType::Insert(insert))] = scene.selected_entities().as_slice() {
            if insert.common.owner_handle == scene.current_layout_block_handle_pub() {
                self.refedit_picked(i, &format!("{}:{}", command_line as u8, handle.value()));
                return Task::none();
            }
        }
        use crate::command::CadCommand;
        let command = RefEditPickCommand::new(command_line, self.refedit_references(i));
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
        Task::none()
    }

    /// `cli:handle[:x:y:z]` — the reference was picked (at the point).
    fn refedit_picked(&mut self, i: usize, args: &str) {
        let parts: Vec<&str> = args.split(':').collect();
        let command_line = parts.first() == Some(&"1");
        let Some(top) = parts
            .get(1)
            .and_then(|v| v.parse::<u64>().ok())
            .map(Handle::new)
        else {
            return;
        };
        let point = (parts.len() >= 5)
            .then(|| {
                Some(glam::DVec3::new(
                    parts[2].parse().ok()?,
                    parts[3].parse().ok()?,
                    parts[4].parse().ok()?,
                ))
            })
            .flatten();
        self.tabs[i].scene.session.deselect_all();
        let chain = nesting_chain(&self.tabs[i].scene.session.document, top, point);
        if chain.is_empty() {
            self.command_line
                .push_error(crate::t!("Object is not a valid reference").as_ref());
            return;
        }
        if command_line {
            let hits = chain
                .iter()
                .map(|level| level_hits(&self.tabs[i].scene.session.document, level))
                .collect();
            let command = RefEditOptionsCommand::new(
                top,
                chain,
                hits,
                self.prefs.refedit.lock,
                self.prefs.refedit.unique_names,
            );
            use crate::command::CadCommand;
            self.command_line.push_info(&command.prompt());
            self.tabs[i].active_cmd = Some(Box::new(command));
        } else {
            self.open_refedit_dialog(i, top, chain);
        }
    }

    /// The Edit Reference dialog over the picked chain: the innermost level
    /// chosen, the remembered settings.
    fn open_refedit_dialog(&mut self, i: usize, top: Handle, chain: Vec<ChainLevel>) {
        let scene = &self.tabs[i].scene;
        let document = &scene.session.document;
        let levels = chain
            .iter()
            .map(|level| {
                let record = document.block_records.get(&level.block_name);
                RefEditLevel {
                    insert: level.insert,
                    name: level.block_name.clone(),
                    preview: Default::default(),
                    has_attdefs: record.is_some_and(|br| {
                        br.entity_handles.iter().any(|h| {
                            matches!(
                                document.get_entity(*h),
                                Some(EntityType::AttributeDefinition(_))
                            )
                        })
                    }),
                    xref_path: record
                        .filter(|br| br.flags.is_xref || br.flags.is_xref_overlay)
                        .map(|br| br.xref_path.clone())
                        .filter(|p| !p.is_empty()),
                }
            })
            .collect::<Vec<_>>();
        if let Some(level) = levels.last() {
            level.preview.fill_with(|| scene.block_preview_wires(&level.name));
        }
        let options = &self.prefs.refedit;
        self.dialogs.refedit_dialog = Some(RefEditDialogState {
            top,
            level: levels.len().saturating_sub(1),
            levels,
            chain,
            nested: options.nested,
            attributes: options.attributes,
            lock: options.lock,
            unique: options.unique_names,
        });
        self.active_modal = Some(crate::app::ModalKind::RefEdit);
    }

    pub(in crate::app) fn update_refedit_dialog(
        &mut self,
        message: RefEditDialogMsg,
    ) -> Task<Message> {
        let Some(state) = self.dialogs.refedit_dialog.as_mut() else {
            return Task::none();
        };
        match message {
            RefEditDialogMsg::Level(level) => {
                state.level = level.min(state.levels.len().saturating_sub(1));
                if let Some(level) = state.levels.get(state.level) {
                    let scene = &self.tabs[self.active_tab].scene;
                    level.preview.fill_with(|| scene.block_preview_wires(&level.name));
                }
            }
            RefEditDialogMsg::Nested(on) => state.nested = on,
            RefEditDialogMsg::Attributes(on) => state.attributes = on,
            RefEditDialogMsg::Lock(on) => state.lock = on,
            RefEditDialogMsg::Unique(on) => state.unique = on,
            RefEditDialogMsg::Help => {
                self.command_line
                    .push_info(&crate::tr!("ref-edit", "dialog-help"));
            }
            RefEditDialogMsg::Ok => {
                let Some(state) = self.dialogs.refedit_dialog.take() else {
                    return Task::none();
                };
                self.close_active_modal();
                let attributes = state.attributes && state.attributes_enabled();
                self.prefs.refedit = crate::app::settings::RefEditOptions {
                    unique_names: state.unique,
                    attributes: state.attributes,
                    lock: state.lock,
                    nested: state.nested,
                };
                let i = self.active_tab;
                if state.nested {
                    let hits = state
                        .chain
                        .iter()
                        .map(|level| level_hits(&self.tabs[i].scene.session.document, level))
                        .collect();
                    let command = RefEditOptionsCommand::nested_pick(
                        state.top,
                        state.chain,
                        hits,
                        state.level,
                        attributes,
                        state.lock,
                        state.unique,
                    );
                    use crate::command::CadCommand;
                    self.command_line.push_info(&command.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(command));
                } else {
                    let last = state.level.min(state.chain.len().saturating_sub(1));
                    let path: Vec<String> = state.chain[1..=last]
                        .iter()
                        .map(|l| l.insert.value().to_string())
                        .collect();
                    return self.dispatch_command(&format!(
                        "REFEDIT_BEGIN:{}:{}:{}::{}:{}:1",
                        state.top.value(),
                        path.join(","),
                        attributes as u8,
                        state.lock as u8,
                        state.unique as u8
                    ));
                }
            }
        }
        Task::none()
    }

    /// `top[:path[:attributes[:nested]]]` — open the session.
    fn begin_refedit(&mut self, i: usize, args: &str) {
        let mut parts = args.split(':');
        let Some(top) = parts
            .next()
            .and_then(|v| v.parse::<u64>().ok())
            .map(Handle::new)
        else {
            return;
        };
        let handles = |s: Option<&str>| -> Vec<Handle> {
            s.unwrap_or("")
                .split(',')
                .filter_map(|v| v.parse::<u64>().ok())
                .map(Handle::new)
                .collect()
        };
        let path = handles(parts.next());
        let attributes = parts.next() == Some("1");
        let nested = handles(parts.next());
        let lock = parts.next().map_or(self.prefs.refedit.lock, |v| v == "1");
        let unique = parts
            .next()
            .map_or(self.prefs.refedit.unique_names, |v| v == "1");
        // Opened from the Reference Edit dialog (REFEDIT, not -REFEDIT).
        let from_dialog = parts.next() == Some("1");
        if self.tabs[i].refedit_session.is_some() || self.reject_locked_edit(i, top) {
            return;
        }
        let document = &self.tabs[i].scene.session.document;
        let mut chain = nesting_chain(document, top, None);
        let Some(mut level) = chain.last().cloned() else {
            self.command_line
                .push_error(crate::t!("Object is not a valid reference").as_ref());
            return;
        };
        follow_reference_path(document, &path, &mut level, &mut chain);
        // An external reference's dependent names (`XREF|NAME`) of the
        // outermost xref in the chain.
        let xref_prefix = chain.iter().find_map(|l| {
            document
                .block_records
                .get(&l.block_name)
                .filter(|br| br.flags.is_xref || br.flags.is_xref_overlay)
                .map(|br| format!("{}|", br.name))
        });
        let Some(br) = document.block_records.get(&level.block_name) else {
            return;
        };
        let br_handle = br.handle;
        let xref_path = (br.flags.is_xref || br.flags.is_xref_overlay)
            .then(|| br.xref_path.clone())
            .filter(|p| !p.is_empty());
        let extracted: Vec<Handle> = br
            .entity_handles
            .iter()
            .copied()
            .filter(|h| match document.get_entity(*h) {
                Some(EntityType::Block(_) | EntityType::BlockEnd(_)) | None => false,
                Some(EntityType::AttributeDefinition(_)) => attributes,
                Some(_) => nested.is_empty() || nested.contains(h),
            })
            .collect();
        let Some(inverse) =
            crate::modules::draw::modify::refedit::inverse_placement(&level.forward)
        else {
            return;
        };
        let copies: Vec<EntityType> = extracted
            .iter()
            .filter_map(|h| document.get_entity(*h).cloned())
            .collect();
        let mut session = RefEditSession {
            block_name: level.block_name.clone(),
            br_handle,
            temp_handles: Vec::new(),
            extracted,
            initial_copies: Default::default(),
            added: HashSet::new(),
            removed: HashSet::new(),
            forward: level.forward,
            inverse,
            // Everything allocated from here on is part of the session.
            handle_watermark: document.next_handle().max(document.header.handle_seed),
            xref_path,
            lock,
            hidden_insert: (chain.len() == 1).then(|| chain[0].insert),
            names: RefEditNames::default(),
        };
        self.push_undo_snapshot(i, "REFEDIT");
        let mut copies = match xref_prefix {
            Some(prefix) => {
                let (copies, names) = self.refedit_host_names(i, copies, &prefix, unique);
                session.names = names;
                copies
            }
            None => copies,
        };
        for entity in &mut copies {
            if let EntityType::Dimension(dim) = entity {
                dimensions::checkout(&mut self.tabs[i].scene, dim, &mut session);
            } else if axes::needs_frame(&session.forward) {
                axes::transform(entity, &session.forward);
            } else {
                apply_insert_transform(entity, &session);
            }
            entity.common_mut().handle = Handle::NULL;
            entity.common_mut().owner_handle = Handle::NULL;
        }
        // Publish one geometry change for the working set. add_entities keeps
        // the handles in input order, paired with the original definition.
        session.temp_handles = self.tabs[i].scene.add_entities(copies);
        hatches::relink(&mut self.tabs[i].scene, &session, None);
        dimensions::remember_copies(&self.tabs[i].scene.session.document, &mut session);
        display_refedit_members(&mut self.tabs[i].scene, &session);
        let keep = session.temp_handles.iter().copied().collect();
        let blocks = session
            .names
            .created
            .iter()
            .filter(|(kind, _)| *kind == SymbolKind::Block)
            .map(|(_, name)| name.clone())
            .collect();
        self.tabs[i].scene.set_refedit_hidden(session.hidden_insert);
        self.tabs[i].scene.begin_refedit_display(keep, blocks);
        self.tabs[i].refedit_session = Some(Box::new(session));
        self.tabs[i].refedit_closed.clear();
        self.tabs[i].scene.session.visibility.refedit_lock = lock;
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].dirty = true;
        if from_dialog {
            match nested.len() {
                0 => {}
                1 => self
                    .command_line
                    .push_output(crate::t!("1 item selected").as_ref()),
                n => self
                    .command_line
                    .push_output(crate::tf!("{} items selected", n).as_ref()),
            }
            self.command_line.push_output(
                crate::t!("Use REFCLOSE or the Refedit toolbar to end reference editing session.")
                    .as_ref(),
            );
        }
        // No active command — the definition's objects are edited freely
        // (move, grips, draw, erase…) until REFCLOSE.
        self.tabs[i].active_cmd = None;
    }

    /// REFSET Add / Remove on the current selection.
    fn apply_refset(&mut self, i: usize, add: bool) {
        let Some(mut session) = self.tabs[i].refedit_session.take() else {
            self.command_line
                .push_error(crate::t!(NOT_CHECKED_OUT).as_ref());
            return;
        };
        let picked: Vec<Handle> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        let mut moved = 0usize;
        for h in picked {
            let inside = session.in_working_set(h);
            if add && !inside {
                session.removed.remove(&h);
                if !session.in_working_set(h) {
                    session.added.insert(h);
                }
                moved += 1;
            } else if !add && inside {
                session.added.remove(&h);
                if session.in_working_set(h) {
                    session.removed.insert(h);
                }
                moved += 1;
            }
        }
        let keep: rustc_hash::FxHashSet<Handle> = self.tabs[i]
            .scene
            .session.document
            .entities()
            .map(|e| e.common().handle)
            .filter(|h| session.in_working_set(*h))
            .collect();
        self.tabs[i].refedit_session = Some(session);
        self.tabs[i].scene.set_refedit_keep(Some(keep));
        self.tabs[i].scene.session.deselect_all();
        self.command_line.push_output(&if add {
            crate::tf!("{} Added to working set", moved).into_owned()
        } else {
            crate::tf!("{} Removed from working set", moved).into_owned()
        });
    }

    /// How many references a saved session updated, and that `name` was redefined.
    fn report_redefinition(&mut self, name: &str, is_xref: bool, instances: usize, reloaded: bool) {
        let updated = match (is_xref, instances) {
            (true, 1) => crate::t!("1 xref instance updated").into_owned(),
            (true, n) => crate::tf!("{} xref instances updated", n).into_owned(),
            (false, 1) => crate::t!("1 block instance updated").into_owned(),
            (false, n) => crate::tf!("{} block instances updated", n).into_owned(),
        };
        self.command_line.push_output(&updated);
        self.command_line.push_output(&if reloaded {
            crate::tf!("{} redefined and reloaded.", name).into_owned()
        } else {
            crate::tf!("{} redefined.", name).into_owned()
        });
    }

    /// How many objects a saved session added to and removed from `name`.
    fn report_refset_changes(&mut self, name: &str, added_count: usize, removed_count: usize) {
        match added_count {
            0 => {}
            1 => self
                .command_line
                .push_output(crate::tf!("1 object added to {}", name).as_ref()),
            n => self
                .command_line
                .push_output(crate::tf!("{} objects added to {}", n, name).as_ref()),
        }
        match removed_count {
            0 => {}
            1 => self
                .command_line
                .push_output(crate::tf!("1 object removed from {}", name).as_ref()),
            n => self
                .command_line
                .push_output(crate::tf!("{} objects removed from {}", n, name).as_ref()),
        }
    }

    /// REFCLOSE Save (`save`) or Discard.
    fn close_refedit(&mut self, i: usize, save: bool) {
        let Some(mut session) = self.tabs[i].refedit_session.take() else {
            self.command_line
                .push_error(crate::t!(NOT_CHECKED_OUT).as_ref());
            return;
        };
        self.push_undo_snapshot(i, "REFCLOSE");
        // The working set is erased below, whatever the lock thinks of it: an
        // object a command made without joining the kept set must still leave
        // the host space (#5389).
        self.tabs[i].scene.session.visibility.refedit_lock = false;
        self.command_line
            .push_output(crate::t!("Regenerating model.").as_ref());
        let space = self.tabs[i].scene.current_layout_block_handle_pub();
        // The working set: the copies still in it, everything created in this
        // space during the session (#423) and the host objects added with
        // REFSET — less what REFSET removed.
        let created = self.tabs[i]
            .scene
            .session.document
            .entities()
            .filter(|e| {
                let c = e.common();
                c.owner_handle == space && c.handle.value() >= session.handle_watermark
            })
            .map(|e| e.common().handle);
        if !save {
            // The copies and new objects go; host objects added with REFSET
            // stay where they are, and copies moved out with REFSET Remove
            // stay in the host.
            let drop: Vec<Handle> = created
                .filter(|h| !session.removed.contains(h) && !session.added.contains(h))
                .collect();
            self.tabs[i].scene.erase_entities(&drop);
            let _ = self.finish_refedit_close(i, *session, false);
            self.tabs[i].scene.discard_refedit_display();
            return;
        }

        // Keep document order when sending the members back to the file.
        // REFSET may have included a handle already present in the drawing.
        let mut seen = HashSet::new();
        let working: Vec<Handle> = created
            .chain(session.added.iter().copied())
            .filter(|h| session.in_working_set(*h) && seen.insert(*h))
            .collect();
        let originals: HashSet<Handle> = session.temp_handles.iter().copied().collect();
        // A FOLLOWLINE path names the original definition member. Keep its
        // identity through checkout, replacement, and the paste into the DWG.
        let track_sources = session.xref_path.is_some()
            && self.tabs[i].scene.session.document.app_ids.contains(crate::entities::follow_line::APP);
        let mut origins = HashMap::new();
        if track_sources {
            origins.extend(session.temp_handles.iter().copied().zip(session.extracted.iter().copied()));
        }
        let added_count = working.iter().filter(|h| !originals.contains(h)).count();
        let removed_count =
            session.extracted.len() - working.iter().filter(|h| originals.contains(h)).count();
        // Objects drawn in the session, or added with REFSET, keep their
        // annotation-scale representations in world space; the checked-out
        // copies share their originals', already in the definition's own
        // space. The first must come into it with the object, or an
        // annotative dimension drawn in place draws its scale's copy far
        // from the block (#5414).
        // ponytail: a COPY of a checked-out copy carries shared local
        // representations moved by the copy; clone them at REFEDIT to cover it.
        let scene = &mut self.tabs[i].scene;
        let edited: Vec<(EntityType, bool)> = working
            .iter()
            .filter_map(|h| {
                let world_contexts = !originals.contains(h);
                let entity = member_for_definition(scene, &mut session, *h)?;
                Some((entity, world_contexts))
            })
            .collect();
        self.tabs[i].scene.erase_entities(&working);
        // The extracted definition objects are replaced; the rest stay.
        // Remove the old body in one pass over owned objects. The document
        // also unlists the removed handles from their block records.
        self.tabs[i]
            .scene
            .session
            .document
            .remove_entities(session.extracted.iter().copied());
        let to_local = crate::command::EntityTransform::Affine(session.inverse);
        let mut saved = Vec::with_capacity(edited.len());
        for (mut entity, world_contexts) in edited {
            let copy = std::mem::replace(&mut entity.common_mut().handle, Handle::NULL);
            let document = &mut self.tabs[i].scene.session.document;
            if let Ok(handle) = document.add_entity(entity) {
                saved.push((copy, handle));
                if let Some(origin) = origins.remove(&copy) {
                    origins.insert(handle, origin);
                }
                if world_contexts {
                    crate::scene::annotative::transform_annotation_contexts(
                        document, handle, &to_local,
                    );
                }
            }
        }
        hatches::relink(&mut self.tabs[i].scene, &session, Some(&saved));
        crate::scene::Scene::sync_attribute_flag(
            &mut self.tabs[i].scene.session.document,
            &session.block_name,
        );
        let instances = self.tabs[i]
            .scene
            .session.document
            .entities()
            .filter(|e| {
                matches!(e, EntityType::Insert(ins)
                    if ins.block_name.eq_ignore_ascii_case(&session.block_name))
            })
            .count();
        let name = session.block_name.clone();
        self.report_refset_changes(&name, added_count, removed_count);
        let reloaded = match &session.xref_path {
            // The file gets the whole new definition: the objects that were
            // not checked out stay in it as well as the edited ones.
            Some(raw) => match self.write_back_xref(i, &session, raw, &origins) {
                Ok(()) => true,
                Err(error) => {
                    self.command_line.push_error(&error);
                    false
                }
            },
            None => false,
        };
        // The definition body was replaced — and an xref reload merged a fresh
        // one — so its terminator belongs after the new body.
        if let Err(error) = self.tabs[i]
            .scene
            .reterminate_block_definition(&session.block_name)
        {
            self.command_line.push_error(&error);
        }
        self.report_redefinition(&name, session.xref_path.is_some(), instances, reloaded);
        let redraw = self.finish_refedit_close(i, *session, reloaded);
        self.tabs[i].scene.set_refedit_keep(None);
        self.tabs[i].scene.rebuild_after_refedit(redraw);
    }

    fn finish_refedit_close(
        &mut self,
        i: usize,
        session: RefEditSession,
        reloaded: bool,
    ) -> Option<crate::scene::block_service::RefeditRedraw> {
        let xref = reloaded.then_some(session.block_name.as_str());
        let redraw = self.drop_refedit_names(i, &session.names, xref);
        self.tabs[i].refedit_closed.push(session);
        self.tabs[i].scene.clear_refedit_placements();
        self.tabs[i].scene.session.visibility.refedit_lock = false;
        self.tabs[i].scene.set_refedit_hidden(None);
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].dirty = true;
        redraw
    }

    /// Write the edited definition into the referenced drawing and reload it.
    fn write_back_xref(
        &mut self,
        i: usize,
        session: &RefEditSession,
        raw: &str,
        origins: &HashMap<Handle, Handle>,
    ) -> Result<(), String> {
        use crate::entities::follow_line;
        let followers = follow_line::followers(&self.tabs[i].scene.session.document);
        let mut members = Vec::new();
        let mut edited: Vec<EntityType> = self.tabs[i]
            .scene
            .session.document
            .entities()
            .filter(|entity| entity.common().owner_handle == session.br_handle)
            // The paste kernel needs the old handles to reconnect the
            // copied boundaries. It clears them as it allocates the copies.
            .cloned()
            .inspect(|entity| {
                if !followers.is_empty() {
                    let handle = entity.common().handle;
                    members.push(origins.get(&handle).copied().unwrap_or(handle));
                }
            })
            .collect();
        let base_dir = self.tabs[i]
            .current_path
            .as_ref()
            .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
            .unwrap_or_default();
        let path = crate::io::xref::resolve_path(raw, &base_dir)
            .ok_or_else(|| format!("\"{raw}\" cannot be found."))?;
        let mut source = crate::io::load_file(&path)?;
        let prefix = format!("{}|", session.block_name);
        // Dependencies come from the host (where they carry the xref prefix)
        // and go back under their own names.
        let mut deps =
            crate::app::ClipboardDeps::capture(&self.tabs[i].scene.session.document, &edited);
        restore_xref_names(&prefix, &mut edited, &mut deps);
        for entity in &mut edited {
            entity.common_mut().owner_handle = Handle::NULL;
        }
        let model: Vec<Handle> = source
            .model_space_entities()
            .map(|e| e.common().handle)
            .collect();
        source.remove_entities(model);
        let (pasted, _) = crate::app::command_driver::clipboard::paste_entities_kernel(
            &mut source,
            &edited,
            &deps,
            None,
            crate::app::command_driver::clipboard::PasteSpace::Model,
        );
        if self.prefs.backup_on_save {
            crate::io::write_backup(&path);
        }
        crate::io::save(&source, &path)?;
        // The pasted objects may have new handles in the source DWG. Update
        // this host's paths before the reload looks them up. Removed members
        // have no mapping and must never be rebound by position or geometry.
        let mut changed = Vec::new();
        if !followers.is_empty() {
            let saved: HashMap<_, _> = members.into_iter().zip(pasted).collect();
            let doc = &mut self.tabs[i].scene.session.document;
            for h in followers {
                let Some(mut follow) = follow_line::of(doc, h) else { continue };
                let mut affected = false;
                for step in &mut follow.path {
                    if let (Some(_), Some(&next)) = (step.in_reference, saved.get(&step.object)) {
                        step.in_reference = Some(next);
                        affected = true;
                    }
                }
                if affected {
                    follow_line::set(doc, h, Some(&follow));
                    changed.push((follow.root, crate::scene::ChangeKind::Modified));
                }
            }
        }
        let keys: rustc_hash::FxHashSet<Handle> = [session.br_handle].into_iter().collect();
        self.tabs[i]
            .xref_stat_cache
            .0
            .remove(&session.br_handle.value());
        let xref_session = self.tabs[i].ifccad_session.clone();
        let results = crate::io::xref::resolve_xrefs_for_keys_in_session(
            &mut self.tabs[i].scene.session.document,
            &base_dir,
            &keys,
            xref_session.as_ref(),
        );
        use crate::io::xref::XrefStatus;
        if results.iter().any(|info| {
            info.name.eq_ignore_ascii_case(&session.block_name)
                && matches!(info.status, XrefStatus::Loaded | XrefStatus::Recovered)
        }) {
            if !changed.is_empty() {
                self.tabs[i].scene.bump_entities(&changed);
            }
            Ok(())
        } else {
            Err(format!("Saved \"{raw}\", but could not reload it."))
        }
    }

    /// Undo of REFCLOSE checks the reference out again; undo of REFEDIT ends
    /// the session (their redo does the reverse).
    pub(in crate::app) fn refedit_after_history_step(&mut self, i: usize, label: &str, undo: bool) {
        match (label, undo) {
            ("REFCLOSE", true) | ("REFEDIT", false) => {
                let reopened = if undo {
                    self.tabs[i].refedit_closed.pop()
                } else {
                    self.tabs[i].refedit_reopen.pop()
                };
                if let Some(session) = reopened {
                    let keep: rustc_hash::FxHashSet<Handle> = self.tabs[i]
                        .scene
                        .session.document
                        .entities()
                        .map(|e| e.common().handle)
                        .filter(|h| session.in_working_set(*h))
                        .collect();
                    self.tabs[i].scene.session.visibility.refedit_lock = session.lock;
                    display_refedit_members(&mut self.tabs[i].scene, &session);
                    self.tabs[i].scene.set_refedit_hidden(session.hidden_insert);
                    self.tabs[i].refedit_session = Some(Box::new(session));
                    self.tabs[i].scene.set_refedit_keep(Some(keep));
                }
            }
            ("REFCLOSE", false) | ("REFEDIT", true) => {
                if let Some(session) = self.tabs[i].refedit_session.take() {
                    if undo {
                        self.tabs[i].refedit_reopen.push(*session);
                    } else {
                        self.tabs[i].refedit_closed.push(*session);
                    }
                    self.tabs[i].scene.session.visibility.refedit_lock = false;
                    self.tabs[i].scene.clear_refedit_placements();
                    self.tabs[i].scene.set_refedit_keep(None);
                    self.tabs[i].scene.set_refedit_hidden(None);
                }
            }
            _ => {}
        }
    }

    /// The working set's objects of an external reference under host names:
    /// `XREF|NAME` becomes `$N$NAME` (the first free N) with records of its
    /// own when `unique`, else `NAME`, sharing a host record of that name when
    /// one exists. Missing records are copied from the reference's.
    fn refedit_host_names(
        &mut self,
        i: usize,
        mut copies: Vec<EntityType>,
        prefix: &str,
        unique: bool,
    ) -> (Vec<EntityType>, RefEditNames) {
        let document = &mut self.tabs[i].scene.session.document;
        let deps = crate::app::ClipboardDeps::capture(document, &copies);
        let strip = |name: &str| -> Option<String> {
            (name.len() > prefix.len()
                && name.is_char_boundary(prefix.len())
                && name[..prefix.len()].eq_ignore_ascii_case(prefix))
            .then(|| name[prefix.len()..].to_string())
        };
        let exists = |document: &document::Document, kind: SymbolKind, name: &str| match kind {
            SymbolKind::Layer => document.layers.contains(name),
            SymbolKind::Linetype => document.line_types.contains(name),
            SymbolKind::TextStyle => document.text_styles.contains(name),
            SymbolKind::Block => document.block_records.get(name).is_some(),
        };
        let mut names = RefEditNames::default();
        for (kind, original) in dependent_symbols(&deps) {
            let Some(base) = strip(&original) else {
                continue;
            };
            let taken = |names: &RefEditNames, candidate: &str| {
                exists(document, kind, candidate)
                    || names
                        .renamed
                        .iter()
                        .any(|(k, used, _)| *k == kind && used.eq_ignore_ascii_case(candidate))
            };
            // Layer 0 is the host's own in every drawing.
            let used = if kind == SymbolKind::Layer && base == "0" {
                base
            } else if unique {
                let mut n = 0u32;
                loop {
                    let candidate = format!("${n}${base}");
                    if !taken(&names, &candidate) {
                        break candidate;
                    }
                    n += 1;
                }
            } else {
                base
            };
            if !exists(document, kind, &used)
                && !names
                    .created
                    .iter()
                    .any(|(k, n)| *k == kind && n.eq_ignore_ascii_case(&used))
            {
                names.created.push((kind, used.clone()));
            }
            names.renamed.push((kind, used, original));
        }
        let used_for = |kind: SymbolKind, name: &str| {
            names
                .renamed
                .iter()
                .find(|(k, _, original)| *k == kind && original.eq_ignore_ascii_case(name))
                .map(|(_, used, _)| used.clone())
        };
        let created = |kind: SymbolKind, name: &str| -> Option<String> {
            used_for(kind, name).filter(|used| {
                names
                    .created
                    .iter()
                    .any(|(k, n)| *k == kind && n.eq_ignore_ascii_case(used))
            })
        };
        for record in &deps.layers {
            if let Some(used) = created(SymbolKind::Layer, &record.name) {
                let mut copy = record.clone();
                copy.name = used;
                copy.flags.xref_dependent = false;
                copy.xref_block_record_handle = Handle::NULL;
                if let Some(linetype) = used_for(SymbolKind::Linetype, &copy.line_type) {
                    copy.line_type = linetype;
                }
                copy.handle = document.allocate_handle();
                let _ = document.layers.add(copy);
            }
        }
        for record in &deps.linetypes {
            if let Some(used) = created(SymbolKind::Linetype, &record.name) {
                let mut copy = record.clone();
                copy.name = used;
                copy.xref_dependent = false;
                copy.xref_block_record_handle = Handle::NULL;
                copy.handle = document.allocate_handle();
                let _ = document.line_types.add(copy);
            }
        }
        for record in &deps.text_styles {
            if let Some(used) = created(SymbolKind::TextStyle, &record.name) {
                let mut copy = record.clone();
                copy.name = used;
                copy.xref_dependent = false;
                copy.xref_block_record_handle = Handle::NULL;
                copy.handle = document.allocate_handle();
                let _ = document.text_styles.add(copy);
            }
        }
        let rename = |kind: SymbolKind, name: &str| used_for(kind, name);
        let blocks: Vec<crate::app::BlockDef> = deps
            .blocks
            .iter()
            .filter_map(|def| {
                let used = created(SymbolKind::Block, &def.name)?;
                let mut entities = def.entities.clone();
                for entity in &mut entities {
                    rename_symbols(entity, &rename);
                }
                Some(crate::app::BlockDef {
                    name: used,
                    entities,
                    ..def.clone()
                })
            })
            .collect();
        use crate::app::command_driver::clipboard::{eed_app_map, merge_app_ids, remap_eed_apps};
        merge_app_ids(document, &deps);
        let apps = eed_app_map(document, &deps);
        crate::app::command_driver::clipboard::merge_block_defs(
            document,
            &blocks,
            &apps,
            &Default::default(),
            &deps.toolset,
        );
        for entity in &mut copies {
            rename_symbols(entity, &rename);
            remap_eed_apps(entity, &apps);
        }
        (copies, names)
    }

    /// Removes the host records made for a session that nothing uses any more.
    fn drop_refedit_names(
        &mut self,
        i: usize,
        names: &RefEditNames,
        reloaded: Option<&str>,
    ) -> Option<crate::scene::block_service::RefeditRedraw> {
        let scene = &mut self.tabs[i].scene;
        let created: HashSet<_> = names
            .created
            .iter()
            .filter(|(kind, _)| *kind == SymbolKind::Block)
            .map(|(_, name)| name.as_str())
            .collect();
        let redraw = crate::scene::block_service::purge_refedit_blocks(scene, &created, reloaded);
        if names.created.iter().all(|(kind, _)| *kind == SymbolKind::Block) {
            return redraw;
        }
        // Only the surviving entities can still need the other host names.
        // Unique checkout names all start with '$'. Reject unrelated names
        // before allocating case-folded strings for a large host drawing.
        let unique = names.created.iter().all(|(_, name)| name.starts_with('$'));
        let candidate = |name: &str| !unique || name.starts_with('$');
        let document = &mut scene.session.document;
        let mut layers = rustc_hash::FxHashSet::default();
        let mut linetypes = rustc_hash::FxHashSet::default();
        let mut styles = rustc_hash::FxHashSet::default();
        for entity in document.entities() {
            let common = entity.common();
            if candidate(&common.layer) {
                layers.insert(common.layer.to_ascii_uppercase());
            }
            if candidate(&common.linetype) {
                linetypes.insert(common.linetype.to_ascii_uppercase());
            }
            let style = match entity {
                EntityType::Text(t) => &t.style,
                EntityType::MText(t) => &t.style,
                EntityType::AttributeDefinition(a) => &a.text_style,
                _ => continue,
            };
            if candidate(style) {
                styles.insert(style.to_ascii_uppercase());
            }
        }
        for (kind, name) in names.created.iter().rev() {
            let key = name.to_ascii_uppercase();
            match kind {
                SymbolKind::Layer if !layers.contains(&key) => {
                    document.layers.remove(name);
                }
                // A linetype may also be used by a layer.
                SymbolKind::Linetype if !linetypes.contains(&key)
                    && !document.layers.iter().any(|l| l.line_type.eq_ignore_ascii_case(name)) =>
                {
                    document.line_types.remove(name);
                }
                SymbolKind::TextStyle if !styles.contains(&key) => {
                    document.text_styles.remove(name);
                }
                _ => {}
            }
        }
        redraw
    }
}

fn start_refedit_picked_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.refedit_picked(i, &cmd["REFEDIT_PICKED:".len()..]);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "REFEDIT_PICKED:",
    start: start_refedit_picked_args,
});

fn start_refedit_begin_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.begin_refedit(i, &cmd["REFEDIT_BEGIN:".len()..]);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "REFEDIT_BEGIN:",
    start: start_refedit_begin_args,
});

fn start_refset_apply_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.apply_refset(i, cmd.ends_with("ADD"));
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "REFSET_APPLY:",
    start: start_refset_apply_args,
});

fn start_refclose(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].refedit_session.is_none() {
        app.command_line
            .push_error(crate::t!(NOT_CHECKED_OUT).as_ref());
        return Some(Task::none());
    }
    let command = RefCloseCommand::new();
    use crate::command::CadCommand;
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REFCLOSE"],
    start_refclose
));

fn start_refclose_save(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.close_refedit(i, true);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["REFCLOSE_SAVE"],
    start_refclose_save
));

fn start_refclose_discard(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.close_refedit(i, false);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["REFCLOSE_DISCARD"],
    start_refclose_discard
));

fn start_refset(app: &mut OpenCADStudio, i: usize, command: RefSetCommand) -> Option<Task<Message>> {
    if app.tabs[i].refedit_session.is_none() {
        app.command_line
            .push_error(crate::t!(NOT_CHECKED_OUT).as_ref());
        return Some(Task::none());
    }
    app.command_line.push_info(
        crate::t!(
            "Transfer objects between the RefEdit working set and host drawing..."
        )
        .as_ref(),
    );
    use crate::command::CadCommand;
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REFSET"],
    |app, _, i| start_refset(app, i, RefSetCommand::new())
));
// The side toolbar's Add / Remove go straight to the selection.
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["REFSET_ADD"],
    |app, _, i| start_refset(app, i, RefSetCommand::selecting(true))
));
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["REFSET_REMOVE"],
    |app, _, i| start_refset(app, i, RefSetCommand::selecting(false))
));

fn start_refedit_2(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    Some(app.start_refedit(i, cmd == "-REFEDIT"))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REFEDIT", "-REFEDIT"],
    start_refedit_2
));

/// Undo exactly one level of xref import. A style in the source drawing
/// may already carry the same prefix (including a nested reference).
fn restore_xref_names(
    prefix: &str,
    edited: &mut [EntityType],
    deps: &mut crate::app::ClipboardDeps,
) {
    let strip = |name: &mut String| {
        if name.len() > prefix.len()
            && name
                .get(..prefix.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
        {
            name.drain(..prefix.len());
        }
    };
    for layer in &mut deps.layers {
        strip(&mut layer.name);
    }
    for linetype in &mut deps.linetypes {
        strip(&mut linetype.name);
    }
    for style in &mut deps.text_styles {
        strip(&mut style.name);
    }
    for style in &mut deps.dim_styles {
        strip(&mut style.name);
    }
    for name in deps.dim_style_refs.values_mut() {
        strip(name);
    }
    let restore = |entity: &mut EntityType, keep_picture_key: bool| {
        let common = entity.common_mut();
        strip(&mut common.layer);
        strip(&mut common.linetype);
        common.layer_handle = None;
        common.linetype_handle = None;
        match entity {
            EntityType::Insert(insert) => {
                strip(&mut insert.block_name);
                // ATTRIB records travel inside their INSERT. A qualified
                // style such as Site|Title is unknown in the source DWG.
                for a in &mut insert.attributes {
                    strip(&mut a.common.layer);
                    strip(&mut a.common.linetype);
                    a.common.layer_handle = None;
                    a.common.linetype_handle = None;
                    strip(&mut a.text_style);
                    if let Some(m) = &mut a.embedded_mtext {
                        strip(&mut m.style);
                    }
                }
            }
            EntityType::Text(text) => strip(&mut text.style),
            EntityType::MText(text) => strip(&mut text.style),
            EntityType::AttributeDefinition(a) => {
                strip(&mut a.text_style);
                if let Some(m) = &mut a.embedded_mtext {
                    strip(&mut m.style);
                }
            }
            EntityType::AttributeEntity(a) => {
                strip(&mut a.text_style);
                if let Some(m) = &mut a.embedded_mtext {
                    strip(&mut m.style);
                }
            }
            EntityType::Dimension(dim) => {
                strip(&mut dim.base_mut().style_name);
                if !keep_picture_key {
                    strip(&mut dim.base_mut().block_name);
                }
            }
            EntityType::Leader(l) => strip(&mut l.dimension_style),
            EntityType::Tolerance(t) => strip(&mut t.dimension_style_name),
            _ => {}
        }
    };
    // The paste kernel looks up a top-level dimension's picture by this
    // key and allocates its final anonymous name in the destination DWG.
    // Removing the prefix here would merge an untouched X|*D7 with a
    // different *D7 just allocated for an edited or newly drawn dimension.
    let pictures: HashSet<_> = deps
        .dim_blocks
        .iter()
        .filter(|block| !block.entities.is_empty())
        .map(|block| block.name.to_ascii_uppercase())
        .collect();
    for entity in edited {
        let captured = matches!(entity, EntityType::Dimension(dim)
            if pictures.contains(&dim.base().block_name.to_ascii_uppercase()));
        restore(entity, captured);
    }
    for block in &mut deps.blocks {
        strip(&mut block.name);
    }
    for block in deps.blocks.iter_mut().chain(&mut deps.dim_blocks) {
        for member in &mut block.entities {
            restore(member, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{Insert, Line};
    use document::types::Vector3;

    #[test]
    fn refedit_full_xref_keeps_host_and_other_inserts_visible_with_or_without_lock() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let line = || EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::UNIT_X));
        scene.define_block_raw("Site", Vector3::ZERO, vec![line()]);
        let record = scene
            .session
            .document
            .block_records
            .get_mut("Site")
            .unwrap();
        record.flags.is_xref = true;
        record.xref_path = "Site.dwg".into();
        let top = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "Site",
            Vector3::ZERO,
        ))));
        let neighbour = scene.add_entity(line());
        let other = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "Site",
            Vector3::UNIT_X,
        ))));
        let already_hidden = scene.add_entity(line());
        scene
            .session
            .visibility
            .object_isolation
            .hidden
            .insert(already_hidden);
        for lock in [true, false] {
            app.begin_refedit(i, &format!("{}::0::{}", top.value(), lock as u8));
            let tab = &mut app.tabs[i];
            let copy = tab.refedit_session.as_ref().unwrap().temp_handles[0];
            let visibility = &tab.scene.session.visibility;
            assert_eq!(visibility.refedit_lock, lock);
            assert_eq!(visibility.refedit_hidden, Some(top));
            let keep = visibility.refedit_keep.as_ref().unwrap();
            assert!(keep.contains(&copy));
            for background in [neighbour, other] {
                assert!(!keep.contains(&background));
                assert!(!tab.scene.entity_temporarily_hidden(background));
            }
            assert!(tab.scene.entity_temporarily_hidden(already_hidden));
            assert!(!tab.scene.entity_temporarily_hidden(copy));
            let extra = tab.scene.add_entity(line());
            assert!(!tab.scene.entity_temporarily_hidden(extra));
            app.close_refedit(i, false);
            let scene = &app.tabs[i].scene;
            assert!(!scene.entity_temporarily_hidden(top));
            assert!(!scene.entity_temporarily_hidden(neighbour));
            assert!(!scene.entity_temporarily_hidden(other));
            assert!(scene.entity_temporarily_hidden(already_hidden));
        }
    }

    #[test]
    fn refclose_keeps_distinct_pictures_with_the_same_anonymous_suffix() {
        use crate::app::command_driver::clipboard::{paste_entities_kernel, PasteSpace};
        use document::entities::{Dimension, DimensionAligned, Text};

        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let cases = [("Site|*D7", "3500"), ("*D7", "15600")];
        let mut edited = cases.map(|(key, value)| {
            let mut label = Text::new();
            label.value = value.into();
            label.style = "Site|Detail".into();
            scene.define_block_raw(key, Vector3::ZERO, vec![EntityType::Text(Box::new(label))]);
            let mut dim = DimensionAligned::new(Vector3::ZERO, Vector3::UNIT_X);
            dim.base.block_name = key.into();
            EntityType::Dimension(Box::new(Dimension::Aligned(dim)))
        });
        let mut deps = crate::app::ClipboardDeps::capture(&scene.session.document, &edited);
        restore_xref_names("Site|", &mut edited, &mut deps);
        let mut dst = document::Document::new();
        let (handles, _) = paste_entities_kernel(&mut dst, &edited, &deps, None, PasteSpace::Model);
        assert_eq!(handles.len(), cases.len());
        for (h, (_, expected)) in handles.into_iter().zip(cases) {
            let EntityType::Dimension(dim) = dst.get_entity(h).unwrap() else {
                panic!("expected saved dimension");
            };
            let name = &dim.base().block_name;
            assert!(name.starts_with("*D"));
            let EntityType::Text(text) = dst.entities_in_block(name).next().unwrap() else {
                panic!("expected picture text");
            };
            assert_eq!(text.value, expected);
            assert_eq!(text.style, "Detail");
        }
    }

    #[test]
    fn refclose_restores_block_attribute_style_in_source_drawing() {
        use document::entities::{AttributeEntity, Insert, MText};
        let mut block = Insert::new("Site|Station", Vector3::ZERO);
        let mut attr = AttributeEntity::new("ID".into(), "34+835.24".into());
        attr.common.layer = "Site|Labels".into();
        attr.text_style = "Site|Title".into();
        let mut label = MText::new();
        label.style = "Site|Paragraph".into();
        attr.embedded_mtext = Some(Box::new(label));
        block.attributes.push(attr);
        let mut entities = [EntityType::Insert(Box::new(block))];
        let mut deps = crate::app::ClipboardDeps::default();
        restore_xref_names("Site|", &mut entities, &mut deps);
        let EntityType::Insert(block) = &entities[0] else {
            unreachable!()
        };
        assert_eq!(block.block_name, "Station");
        let attr = &block.attributes[0];
        assert_eq!(attr.common.layer, "Labels");
        assert_eq!(attr.text_style, "Title");
        assert_eq!(attr.embedded_mtext.as_ref().unwrap().style, "Paragraph");
    }

    #[test]
    fn refclose_restores_dimension_names_without_stripping_a_source_prefix() {
        use document::entities::{Dimension, DimensionAligned};
        let mut dim = DimensionAligned::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
        dim.base.style_name = "Site|Site|Measure".into();
        dim.base.block_name = "SITE|*D3".into();
        let mut entities = [EntityType::Dimension(Box::new(Dimension::Aligned(dim)))];
        let mut deps = crate::app::ClipboardDeps::default();
        deps.dim_styles
            .push(document::tables::DimStyle::new("Site|Site|Measure"));
        deps.dim_style_refs
            .insert(Handle::NULL, "Other|Label".into());
        restore_xref_names("Site|", &mut entities, &mut deps);
        let EntityType::Dimension(dim) = &entities[0] else {
            unreachable!()
        };
        assert_eq!(dim.base().style_name, "Site|Measure");
        assert_eq!(dim.base().block_name, "*D3");
        assert_eq!(deps.dim_styles[0].name, "Site|Measure");
        assert_eq!(deps.dim_style_refs[&Handle::NULL], "Other|Label");
    }

    #[test]
    fn refclose_removes_unused_parents_and_preserves_a_retained_child_and_layer() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let mut names = RefEditNames::default();
        for layer in ["Host", "Temp"] {
            scene.session.document.layers.add(document::tables::Layer::new(layer)).unwrap();
            names.created.push((SymbolKind::Layer, layer.into()));
        }
        let insert = |name| EntityType::Insert(Box::new(Insert::new(name, Vector3::ZERO)));
        for (name, layer) in [("Kept", "Host"), ("Unused", "Temp")] {
            let mut line = Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
            line.common.layer = layer.into();
            scene.define_block_raw(name, Vector3::ZERO, vec![EntityType::Line(line)]);
            names.created.push((SymbolKind::Block, name.into()));
        }
        scene.define_block_raw("Parent", Vector3::ZERO, vec![insert("Kept"), insert("Unused")]);
        // Put the parent first to exercise cleanup independent of import order.
        names.created.insert(0, (SymbolKind::Block, "Parent".into()));
        scene.define_block_raw("Existing", Vector3::ZERO, vec![insert("Kept")]);
        let retained = scene.add_entity(insert("Kept"));

        let _ = app.drop_refedit_names(i, &names, None);
        let doc = &app.tabs[i].scene.session.document;
        assert!(doc.get_entity(retained).is_some());
        assert!(doc.block_records.get("Existing").is_some());
        assert!(doc.block_records.get("Kept").is_some());
        assert!(doc.layers.contains("Host"));
        assert!(doc.block_records.get("Parent").is_none());
        assert!(doc.block_records.get("Unused").is_none());
        assert!(!doc.layers.contains("Temp"));
    }

    #[test]
    fn refclose_discard_keeps_copies_removed_by_refset_and_their_blocks() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let line = || EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0)));
        let insert = |name| EntityType::Insert(Box::new(Insert::new(name, Vector3::ZERO)));
        scene.define_block_raw("Site|Post", Vector3::ZERO, vec![line()]);
        scene.define_block_raw("Site", Vector3::ZERO, vec![line(), insert("Site|Post")]);
        let record = scene.session.document.block_records.get_mut("Site").unwrap();
        record.flags.is_xref = true;
        record.xref_path = "Site.dwg".into();
        let top = scene.add_entity(insert("Site"));
        let _ = scene.entity_wires_arc();
        scene.select_entity(top, true);
        let _ = app.run_command_line("REFEDIT");
        let _ = app.update_refedit_dialog(RefEditDialogMsg::Nested(false));
        let _ = app.update_refedit_dialog(RefEditDialogMsg::Ok);
        app.finish_pending_history(i);

        let copies = app.tabs[i].refedit_session.as_ref().unwrap().temp_handles.clone();
        app.tabs[i].scene.select_entity(copies[1], true);
        app.apply_refset(i, false);
        let extra = app.tabs[i].scene.add_entity(line());
        let _ = app.tabs[i].scene.entity_wires_arc();
        app.close_refedit(i, false);

        let scene = &app.tabs[i].scene;
        let doc = &scene.session.document;
        assert!(doc.get_entity(top).is_some());
        assert!(doc.get_entity(copies[0]).is_none());
        assert!(doc.get_entity(extra).is_none());
        assert!(matches!(doc.get_entity(copies[1]), Some(EntityType::Insert(ins))
            if ins.block_name == "$0$Post"));
        assert!(doc.block_records.get("$0$Post").is_some());
        assert!(scene.session.visibility.refedit_hidden.is_none());
        assert!(scene.session.visibility.refedit_keep.is_none());
    }

    #[test]
    fn whole_xref_checkout_keeps_member_order_and_undo_restores_the_reference() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let line = || EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0)));
        scene.define_block_raw("Site|Post", Vector3::ZERO, vec![line()]);
        scene.define_block_raw(
            "Site",
            Vector3::ZERO,
            vec![line(), EntityType::Insert(Box::new(Insert::new("Site|Post", Vector3::ZERO)))],
        );
        let record = scene.session.document.block_records.get_mut("Site").unwrap();
        record.flags.is_xref = true;
        record.xref_path = "Site.dwg".into();
        let pos = Vector3::new(8.0, 3.0, 0.0);
        let top = scene.add_entity(EntityType::Insert(Box::new(Insert::new("Site", pos))));
        let _ = scene.entity_wires_arc();
        scene.select_entity(top, true);

        let _ = app.run_command_line("REFEDIT");
        let _ = app.update_refedit_dialog(RefEditDialogMsg::Nested(false));
        let _ = app.update_refedit_dialog(RefEditDialogMsg::Ok);
        app.finish_pending_history(i);

        let session = app.tabs[i].refedit_session.as_ref().unwrap();
        assert_eq!(session.block_name, "Site");
        assert_eq!(session.extracted.len(), 2);
        let copies = session.temp_handles.clone();
        assert_eq!(copies.len(), 2);
        let scene = &app.tabs[i].scene;
        let visibility = &scene.session.visibility;
        assert_eq!(visibility.refedit_hidden, Some(top));
        assert_eq!(visibility.refedit_keep, Some(copies.iter().copied().collect()));
        assert!(visibility.refedit_lock);
        let doc = &scene.session.document;
        assert!(matches!(doc.get_entity(copies[0]), Some(EntityType::Line(l)) if l.start == pos));
        assert!(matches!(doc.get_entity(copies[1]), Some(EntityType::Insert(ins))
            if ins.block_name == "$0$Post" && ins.insert_point == pos));
        assert!(doc.block_records.get("$0$Post").is_some());

        app.undo_active_tab();
        let scene = &app.tabs[i].scene;
        assert!(app.tabs[i].refedit_session.is_none());
        assert!(scene.session.visibility.refedit_hidden.is_none());
        assert!(scene.session.visibility.refedit_keep.is_none());
        assert!(scene.session.document.get_entity(top).is_some());
        assert!(copies.iter().all(|h| scene.session.document.get_entity(*h).is_none()));
        assert!(scene.session.document.block_records.get("$0$Post").is_none());
    }
}
