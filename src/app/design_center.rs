//! DESIGN CENTER: lists the named content of an open or saved drawing and
//! adds the picked items to the active one through the paste's record and
//! block merge (`merge_named_content`), so they come with what they need.

use super::{Message, OpenCADStudio};
use crate::ui::list_keys::ListKeys;
use crate::ui::window::design_center::{DesignCenterMsg, Move, Source, State, KINDS};
use document::TableEntry;
use iced::Task;

/// The items of `kind` in `doc`: no anonymous, layout or xref-dependent
/// names, and no linetypes every drawing has.
fn items(doc: &document::Document, kind: &str) -> Vec<String> {
    let names: Vec<String> = match kind {
        "BLOCK" => doc
            .block_records
            .iter()
            .filter(|br| !br.is_standard() && !br.is_layout() && !br.name.starts_with('*'))
            .map(|br| br.name.clone())
            .collect(),
        "DIMSTYLE" => doc.dim_styles.iter().map(|s| s.name.clone()).collect(),
        "LAYER" => doc.layers.iter().map(|l| l.name.clone()).collect(),
        "LAYOUT" => crate::scene::layout::sheet_layouts(doc, "*"),
        "LINETYPE" => doc
            .line_types
            .iter()
            .map(|l| l.name.clone())
            .filter(|name| {
                !["BYLAYER", "BYBLOCK", "CONTINUOUS"]
                    .iter()
                    .any(|fixed| name.eq_ignore_ascii_case(fixed))
            })
            .collect(),
        "MLEADERSTYLE" => doc
            .objects
            .values()
            .filter_map(|o| match o {
                document::objects::ObjectType::MultiLeaderStyle(s) => Some(s.name.clone()),
                _ => None,
            })
            .collect(),
        _ => doc
            .text_styles
            .iter()
            .filter(|s| !s.is_shape_file)
            .map(|s| s.name.clone())
            .collect(),
    };
    let mut names: Vec<String> = names
        .into_iter()
        .filter(|name| !name.is_empty() && !name.contains('|'))
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

/// An entity that refers to item `name` of `kind`, so the paste's capture
/// gathers the item and everything it names (a layer's linetype, a
/// dimension style's text style and arrow blocks, nested blocks …).
fn probe(doc: &document::Document, kind: &str, name: &str) -> Option<document::EntityType> {
    use document::entities::{Insert, Leader, Line, MultiLeader, Text};
    use document::EntityType as E;
    let mut entity = match kind {
        "BLOCK" => E::Insert(Box::new(Insert::new(
            name.to_string(),
            document::types::Vector3::ZERO,
        ))),
        "DIMSTYLE" => {
            let mut leader = Leader::new();
            leader.dimension_style = name.to_string();
            E::Leader(Box::new(leader))
        }
        "LAYER" => {
            let mut line = Line::new();
            line.common.linetype = doc.layers.get(name)?.line_type.clone();
            line.common.layer = name.to_string();
            return Some(E::Line(line));
        }
        "LINETYPE" => {
            let mut line = Line::new();
            line.common.linetype = name.to_string();
            E::Line(line)
        }
        "MLEADERSTYLE" => {
            let mut leader = MultiLeader::new();
            leader.style_handle = doc.objects.iter().find_map(|(&h, o)| match o {
                document::objects::ObjectType::MultiLeaderStyle(s) if s.name == name => Some(h),
                _ => None,
            });
            E::MultiLeader(Box::new(leader))
        }
        _ => {
            let mut text = Text::new();
            text.style = name.to_string();
            E::Text(Box::new(text))
        }
    };
    // Layer 0 is in every drawing, so the probe brings no other layer.
    entity.common_mut().layer = "0".to_string();
    Some(entity)
}

/// Give the drawing read from `path` another place among those read from disk,
/// which stand below the open drawings. The drawing shown stays shown.
fn design_center_move(state: &mut State, path: &std::path::Path, to: Move) {
    let is_file = |(_, s): &(String, Source)| matches!(s, Source::File(..));
    let is_it = |(_, s): &(String, Source)| matches!(s, Source::File(own, _) if own == path);
    let Some(first) = state.sources.iter().position(is_file) else {
        return;
    };
    let Some(from) = state.sources.iter().position(is_it) else {
        return;
    };
    let last = state.sources.len() - 1;
    let to = match to {
        Move::Top => first,
        Move::Up => (from - 1).max(first),
        Move::Down => (from + 1).min(last),
        Move::Bottom => last,
    };
    let moved = state.sources.remove(from);
    state.sources.insert(to, moved);
    let shown = state.source;
    state.source = if shown == from {
        to
    } else if from < shown && shown <= to {
        shown - 1
    } else if to <= shown && shown < from {
        shown + 1
    } else {
        shown
    };
    state.release_keys();
}

impl OpenCADStudio {
    pub(in crate::app) fn open_design_center(&mut self) {
        let mut sources: Vec<(String, Source)> = self
            .tabs
            .iter()
            .filter(|t| !t.is_start)
            .map(|t| (t.tab_display_name(), Source::Tab(t.id)))
            .collect();
        let active = self.tabs[self.active_tab].id;
        let source = sources
            .iter()
            .position(|(_, s)| matches!(s, Source::Tab(id) if *id == active))
            .unwrap_or(0);
        let mut source_keys = ListKeys::default();
        let mut kind_keys = ListKeys::default();
        // Drawings browsed earlier stay listed.
        if let Some(previous) = self.dialogs.design_center.take() {
            // The panel may be open already: its lists then stay scrolled and
            // do not report that again.
            source_keys.view = previous.source_keys.view;
            kind_keys.view = previous.kind_keys.view;
            sources.extend(
                previous
                    .sources
                    .into_iter()
                    .filter(|(_, s)| matches!(s, Source::File(..))),
            );
        }
        let mut state = State {
            sources,
            source,
            kind: KINDS.iter().position(|k| *k == "LAYER").unwrap_or(0),
            items: Vec::new(),
            picked: Default::default(),
            pending_load: 0,
            source_keys,
            kind_keys,
        };
        state.items = self.design_center_items(&state);
        self.dialogs.design_center = Some(state);
        // A pallet, like the other palettes (#4887): floats on its first
        // open, docks where the user put it after that.
        self.float_on_first_open(crate::ui::dock::PanelId::DesignCenter);
        self.dock_open_at_default(crate::ui::dock::PanelId::DesignCenter);
    }

    /// The open drawings listed follow the tabs: a drawing opened or closed
    /// since the Design Center opened (or a restart reopened it over the
    /// Start page) shows up or goes (#5400).
    pub(in crate::app) fn design_center_sync_tabs(&mut self) {
        let Some(state) = self.dialogs.design_center.as_ref() else {
            return;
        };
        let tabs: Vec<(String, u64)> = self
            .tabs
            .iter()
            .filter(|t| !t.is_start)
            .map(|t| (t.tab_display_name(), t.id))
            .collect();
        let listed: Vec<(&str, u64)> = state
            .sources
            .iter()
            .filter_map(|(name, s)| match s {
                Source::Tab(id) => Some((name.as_str(), *id)),
                Source::File(..) => None,
            })
            .collect();
        let same = listed.len() == tabs.len()
            && listed.iter().zip(&tabs).all(|(a, b)| a.0 == b.0 && a.1 == b.1);
        let listed = listed.len();
        if same {
            return;
        }
        let Some(mut state) = self.dialogs.design_center.take() else {
            return;
        };
        // What was shown: a drawing by its tab, or a file by its place
        // among the files.
        let shown_tab = match state.sources.get(state.source) {
            Some((_, Source::Tab(id))) => Some(*id),
            _ => None,
        };
        let shown_file = state.source.checked_sub(listed);
        let files: Vec<(String, Source)> = std::mem::take(&mut state.sources)
            .into_iter()
            .filter(|(_, s)| matches!(s, Source::File(..)))
            .collect();
        let active = self.tabs[self.active_tab].id;
        let tab_count = tabs.len();
        state.sources = tabs
            .into_iter()
            .map(|(name, id)| (name, Source::Tab(id)))
            .collect();
        state.sources.extend(files);
        let tab_at = |id: u64| {
            state
                .sources
                .iter()
                .position(|(_, s)| matches!(s, Source::Tab(t) if *t == id))
        };
        let kept = match shown_tab {
            Some(id) => tab_at(id),
            None => shown_file
                .map(|k| tab_count + k)
                .filter(|i| *i < state.sources.len()),
        };
        if kept.is_none() {
            state.picked.clear();
        }
        state.source = kept.or_else(|| tab_at(active)).unwrap_or(0);
        state.items = self.design_center_items(&state);
        self.dialogs.design_center = Some(state);
    }

    fn design_center_doc<'a>(&'a self, state: &'a State) -> Option<&'a document::Document> {
        match &state.sources.get(state.source)?.1 {
            Source::Tab(id) => self
                .tabs
                .iter()
                .find(|t| t.id == *id)
                .map(|t| &t.scene.session.document),
            Source::File(_, doc) => Some(doc),
        }
    }

    fn design_center_items(&self, state: &State) -> Vec<String> {
        self.design_center_doc(state)
            .map(|doc| items(doc, KINDS[state.kind]))
            .unwrap_or_default()
    }

    pub(in crate::app) fn on_design_center(&mut self, msg: DesignCenterMsg) -> Task<Message> {
        let Some(mut state) = self.dialogs.design_center.take() else {
            return Task::none();
        };
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut task = Task::none();
        match msg {
            DesignCenterMsg::Source(index) => {
                state.release_keys();
                state.source_keys.active = true;
                state.source = index;
                state.picked.clear();
                state.items = self.design_center_items(&state);
            }
            DesignCenterMsg::Kind(kind) => {
                state.release_keys();
                state.kind_keys.active = true;
                state.kind = kind;
                state.picked.clear();
                state.items = self.design_center_items(&state);
            }
            DesignCenterMsg::SourceListScrolled(view) => state.source_keys.view = Some(view),
            DesignCenterMsg::KindListScrolled(view) => state.kind_keys.view = Some(view),
            DesignCenterMsg::Toggle(name) => {
                state.release_keys();
                if !state.picked.remove(&name) {
                    state.picked.insert(name);
                }
            }
            DesignCenterMsg::SelectAll => state.picked = state.items.iter().cloned().collect(),
            #[cfg(target_arch = "wasm32")]
            DesignCenterMsg::Browse => {}
            #[cfg(not(target_arch = "wasm32"))]
            DesignCenterMsg::Browse => {
                task = Task::perform(
                    async {
                        match crate::sys::FileDialog::new()
                            .set_title(crate::tr!("design-center", "browse-title"))
                            .add_filter(
                                crate::t!("DWG/DXF Files").as_ref(),
                                &["dwg", "dxf", "DWG", "DXF"],
                            )
                            .pick_file()
                            .await
                        {
                            Some(h) => Ok(crate::sys::handle_path(&h)),
                            None => Err(String::new()),
                        }
                    },
                    |r| Message::DesignCenter(DesignCenterMsg::Picked(r)),
                );
            }
            DesignCenterMsg::Picked(Err(_)) => {}
            DesignCenterMsg::Picked(Ok(path)) => {
                state.pending_load = state.pending_load.wrapping_add(1);
                let ticket = state.pending_load;
                let work_path = path.clone();
                task = crate::app::update::background_task(
                    crate::t!("Design Center"),
                    move || crate::io::load_file(&work_path).map(Box::new),
                    move |result| Message::DesignCenter(DesignCenterMsg::Loaded(ticket, path, result)),
                );
            }
            DesignCenterMsg::Loaded(ticket, path, result) => {
                if ticket == state.pending_load {
                    match result {
                        Ok(doc) => {
                            let label = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| path.display().to_string());
                            // A file read again takes the place of what it held before.
                            let listed = state
                                .sources
                                .iter()
                                .position(|(_, s)| matches!(s, Source::File(p, _) if *p == path));
                            let entry = (label, Source::File(path, doc));
                            state.source = match listed {
                                Some(index) => {
                                    state.sources[index] = entry;
                                    index
                                }
                                None => {
                                    state.sources.push(entry);
                                    state.sources.len() - 1
                                }
                            };
                            state.picked.clear();
                            state.items = self.design_center_items(&state);
                        }
                        Err(e) => self.command_line.push_error(&e.to_string()),
                    }
                }
            }
            DesignCenterMsg::Remove(path) => self.design_center_remove(&mut state, Some(&path)),
            DesignCenterMsg::RemoveAll => self.design_center_remove(&mut state, None),
            DesignCenterMsg::Move(path, to) => design_center_move(&mut state, &path, to),
            DesignCenterMsg::Add => task = self.design_center_add(&state),
        }
        self.dialogs.design_center = Some(state);
        task
    }

    /// Take the drawing read from `path` off the list, or every one read from
    /// disk. When the drawing shown goes, the active one is shown.
    fn design_center_remove(&self, state: &mut State, path: Option<&std::path::Path>) {
        let goes = |source: &Source| match source {
            Source::Tab(_) => false,
            Source::File(own, _) => path.is_none_or(|path| path == own),
        };
        let shown = state.source;
        let shown_goes = state.sources.get(shown).is_some_and(|(_, s)| goes(s));
        let before = state.sources.iter().take(shown).filter(|(_, s)| goes(s)).count();
        state.sources.retain(|(_, s)| !goes(s));
        state.release_keys();
        if !shown_goes {
            state.source = shown - before;
            return;
        }
        let active = self.tabs[self.active_tab].id;
        state.source = state
            .sources
            .iter()
            .position(|(_, s)| matches!(s, Source::Tab(id) if *id == active))
            .unwrap_or(0);
        state.picked.clear();
        state.items = self.design_center_items(state);
    }

    /// Add the picked items to the active drawing; names it already has
    /// keep their definitions.
    fn design_center_add(&mut self, state: &State) -> Task<Message> {
        let i = self.active_tab;
        let kind = KINDS[state.kind];
        let Some(source) = self.design_center_doc(state) else {
            return Task::none();
        };
        if matches!(&state.sources[state.source].1, Source::Tab(id) if *id == self.tabs[i].id) {
            self.command_line
                .push_error(&crate::tr!("design-center", "same-drawing"));
            return Task::none();
        }
        if kind == "LAYOUT" {
            // Layouts come as LAYOUT Template adds them: page setup,
            // paper-space objects and what they use.
            // ponytail: an open drawing's document is cloned to lend it
            // alongside the active tab; borrow it in place if large
            // drawings make the copy noticeable.
            let source = source.clone();
            let names: Vec<String> = state.picked.iter().cloned().collect();
            return self.insert_layouts_from(&source, names);
        }
        let picked: Vec<&String> = state.picked.iter().collect();
        let probes: Vec<document::EntityType> = picked
            .iter()
            .filter_map(|name| probe(source, kind, name))
            .collect();
        let mut deps = crate::app::ClipboardDeps::capture(source, &probes);
        let target = &self.tabs[i].scene.session.document;
        ocs_session::clipboard::anonymous::free_names(target, &mut deps, &mut []);
        let existing = items(target, kind);
        let skipped = picked
            .iter()
            .filter(|name| existing.iter().any(|e| e.eq_ignore_ascii_case(name)))
            .count();

        self.push_undo_snapshot(i, "ADCENTER");
        let scene = &mut self.tabs[i].scene;
        let blocks_before = scene.session.document.block_records.len();
        crate::app::command_driver::clipboard::merge_named_content(&mut scene.session.document, &deps);
        if scene.session.document.block_records.len() > blocks_before {
            scene.populate_meshes_from_document();
            scene.bump_geometry();
        }
        self.tabs[i].dirty = true;
        self.refresh_layer_panel();
        self.refresh_properties();
        let added = picked.len() - skipped;
        self.command_line.push_info(&crate::tr!(
            "design-center",
            "added",
            added = added,
            skipped = skipped
        ));
        Task::none()
    }
}
