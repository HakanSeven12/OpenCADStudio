//! How the application handles `LayerTranslatorMsg`, the messages of `crate::ui::window::layer_translator`.

use super::*;
use crate::ui::window::layer_translator::LayerTranslatorMsg;

impl OpenCADStudio {
    pub(super) fn update_layer_translator(&mut self, msg: LayerTranslatorMsg) -> Task<Message> {
        match msg {
            // ── Layer Translator (#624) ──────────────────────────────────
            LayerTranslatorMsg::Load => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    Task::perform(crate::io::pick_layer_standard_path(), |path| match path {
                        Some(path) => Message::LayerTranslator(LayerTranslatorMsg::Loaded(path)),
                        None => Message::Noop,
                    })
                }
                // Web: read the picked file's bytes and parse them on the
                // worker right away — a name-only path has nothing behind it
                // for `load_targets` to read later.
                #[cfg(target_arch = "wasm32")]
                {
                    Task::perform(
                        async {
                            crate::io::pick_and_parse_web(
                                crate::t!("Load layer standard").as_ref(),
                                crate::t!("Drawings and standards").as_ref(),
                                &["dwg", "dws", "dwt", "dxf", "DWG", "DWS", "DWT", "DXF"],
                            )
                            .await
                            .and_then(|picked| {
                                picked.map_or(Ok(None), |(name, document)| {
                                    crate::modules::draw::layers::laytrans::targets_from_document(
                                        &document,
                                    )
                                    .map(|targets| Some((name, targets)))
                                })
                            })
                        },
                        |loaded| Message::LayerTranslator(LayerTranslatorMsg::LoadedWeb(loaded)),
                    )
                }
            }
            #[cfg(target_arch = "wasm32")]
            LayerTranslatorMsg::LoadedWeb(loaded) => {
                match loaded {
                    Ok(Some((source_file, targets))) => {
                        let state = self.layer_manager.layer_translator.get_or_insert_with(Default::default);
                        state.source_file = source_file;
                        state.targets = targets;
                        // A target set that no longer contains a mapped name
                        // would translate onto nothing.
                        let names: Vec<String> =
                            state.targets.iter().map(|t| t.name.clone()).collect();
                        state
                            .mappings
                            .retain(|m| names.iter().any(|n| n.eq_ignore_ascii_case(&m.to)));
                        state.selected_to = None;
                    }
                    Err(why) => self
                        .command_line
                        .push_error(crate::tf!("LAYTRANS: {why}.").as_ref()),
                    Ok(None) => {}
                }
                Task::none()
            }
            LayerTranslatorMsg::Loaded(path) => {
                use crate::app::commands::layer_file_reads::{LayerFileJob, LayerFiles};
                let files = LayerFiles {
                    standards: Some(path),
                    ..LayerFiles::default()
                };
                self.read_layer_files(self.active_tab, LayerFileJob::WindowStandards, files)
            }
            LayerTranslatorMsg::SelectFrom(name) => {
                if let Some(state) = self.layer_manager.layer_translator.as_mut() {
                    state.selected_from = Some(name);
                }
                Task::none()
            }
            LayerTranslatorMsg::SelectTo(name) => {
                if let Some(state) = self.layer_manager.layer_translator.as_mut() {
                    state.selected_to = Some(name);
                }
                Task::none()
            }
            LayerTranslatorMsg::Map => {
                use crate::modules::draw::layers::laytrans::Mapping;
                if let Some(state) = self.layer_manager.layer_translator.as_mut() {
                    if let (Some(from), Some(to)) =
                        (state.selected_from.take(), state.selected_to.clone())
                    {
                        state
                            .mappings
                            .retain(|m| !m.from.eq_ignore_ascii_case(&from));
                        state.mappings.push(Mapping { from, to });
                    }
                }
                Task::none()
            }
            LayerTranslatorMsg::MapSame => {
                use crate::modules::draw::layers::laytrans;
                let i = self.active_tab;
                let current = self.tabs[i].active_layer.clone();
                let sources = laytrans::source_layers(&self.tabs[i].scene, &current);
                if let Some(state) = self.layer_manager.layer_translator.as_mut() {
                    for mapping in laytrans::map_same(&sources, &state.targets) {
                        if !state
                            .mappings
                            .iter()
                            .any(|m| m.from.eq_ignore_ascii_case(&mapping.from))
                        {
                            state.mappings.push(mapping);
                        }
                    }
                }
                Task::none()
            }
            LayerTranslatorMsg::Unmap(from) => {
                if let Some(state) = self.layer_manager.layer_translator.as_mut() {
                    state.mappings.retain(|m| m.from != from);
                }
                Task::none()
            }
            LayerTranslatorMsg::ForceByLayer(value) => {
                if let Some(state) = self.layer_manager.layer_translator.as_mut() {
                    state.force_bylayer = value;
                }
                Task::none()
            }
            LayerTranslatorMsg::WriteLog(value) => {
                if let Some(state) = self.layer_manager.layer_translator.as_mut() {
                    state.write_log = value;
                }
                Task::none()
            }
            LayerTranslatorMsg::SaveMappings => Task::perform(
                crate::io::pick_layer_mapping_path(true),
                |path| match path {
                    Some(path) => Message::LayerTranslator(LayerTranslatorMsg::MappingsPath(path, true)),
                    None => Message::Noop,
                },
            ),
            LayerTranslatorMsg::LoadMappings => Task::perform(
                crate::io::pick_layer_mapping_path(false),
                |path| match path {
                    Some(path) => Message::LayerTranslator(LayerTranslatorMsg::MappingsPath(path, false)),
                    None => Message::Noop,
                },
            ),
            LayerTranslatorMsg::MappingsPath(path, save) => {
                self.layer_translator_mappings_file(&path, save)
            }
            LayerTranslatorMsg::Translate => {
                use crate::modules::draw::layers::laytrans;
                let Some(state) = self.layer_manager.layer_translator.take() else {
                    return Task::none();
                };
                self.active_modal = None;
                let i = self.active_tab;
                let current = self.tabs[i].active_layer.clone();
                self.push_undo_snapshot(i, "LAYTRANS");
                let report = laytrans::translate(
                    &mut self.tabs[i].scene,
                    &state.mappings,
                    &state.targets,
                    &current,
                    laytrans::Options {
                        force_bylayer: state.force_bylayer,
                    },
                );
                let write_log = state.write_log;
                let task = self.finish_layer_translation(i, report);
                if write_log {
                    self.write_layer_translation_log(i);
                }
                task
            }
        }
    }
}
