//! The layer, layout, plot and sheet set dialogs: titles and contents.

use super::{automatic_flow, sized_flow};
use crate::app::{Message, ModalKind as K, OpenCADStudio};
use crate::t;
use iced::widget::{container, text};
use iced::Element;

impl OpenCADStudio {
    /// Title of the layer, layout, plot and sheet set dialog `kind`.
    pub(super) fn layer_sheet_dialog_title(&self, kind: K) -> String {
        match kind {
            K::LayerImport => crate::t!("Import layers").into_owned(),
            K::LayerTranslator => crate::t!("Layer Translator").into_owned(),
            K::LayerStateManager => crate::tr!("modal", "layer-state-manager"),
            K::LayerStateEditor => crate::tr!("modal", "edit-layer-state"),
            K::Plot => crate::tr!("modal", "plot"),
            K::PlotPreview => crate::t!("Plot Preview").into_owned(),
            K::PrintAll => t!("Print All").into_owned(),
            K::MultiPlot => t!("MultiPlot — Model Space").into_owned(),
            K::LayoutManager => crate::tr!("modal", "layout-manager"),
            K::SheetSet => self
                .sheet_sets.sheet_set
                .dialog
                .as_ref()
                .map(|d| d.title())
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// Content of the layer, layout, plot and sheet set dialog `kind`, `None` when it has nothing to show.
    pub(super) fn layer_sheet_dialog_content<'s>(
        &'s self,
        kind: K,
        ex: iced::Vector,
    ) -> Option<Element<'s, Message>> {
        Some(match kind {
            K::LayerImport => {
                self.layer_import_tool_content(self.layer_manager.layer_import.as_ref()?, ex)
            }
            K::LayerTranslator => {
                use crate::modules::draw::layers::laytrans;
                let i = self.active_tab;
                let current = self.tabs[i].active_layer.clone();
                let sources = laytrans::source_layers(&self.tabs[i].scene, &current);
                let state = self.layer_manager.layer_translator.as_ref()?;
                sized_flow(ex, 760, 460, |flow| {
                    crate::ui::window::layer_translator::view_window(state, sources.clone(), flow)
                })
            }
            K::LayerStateManager => {
                let states = self.tabs[self.active_tab].scene.session.document.layer_states();
                sized_flow(ex, 720, 420, |flow| {
                    crate::ui::window::layer_state_manager::view_window(
                        states.clone(),
                        self.layer_manager.layer_state.selected.as_deref(),
                        &self.layer_manager.layer_state.name_buf,
                        &self.layer_manager.layer_state.description_buf,
                        &self.layer_manager.layer_state.filter,
                        flow,
                    )
                })
            }
            K::LayerStateEditor => self.layer_state_editor_content(ex),
            K::Plot => self.plot_modal_content(ex),
            K::PlotPreview => {
                let page = self.plot_ui.plot_preview.as_ref()?;
                sized_flow(ex, 900, 680, |flow| {
                    crate::ui::window::plot::view_preview(page, self.plot_ui.plot_preview_fit, flow)
                })
            }
            K::PrintAll => sized_flow(ex, 840, 480, |flow| {
                crate::ui::window::print_all::view_window(
                    &self.print_all,
                    self.plot_ui.plot_dialog.printer.as_deref(),
                    flow,
                )
            }),
            K::MultiPlot => sized_flow(ex, 680, 560, |flow| {
                crate::ui::window::multiplot::view_window(&self.multiplot, flow)
            }),
            K::LayoutManager => {
                let i = self.active_tab;
                let layouts = self.tabs[i].scene.layout_names();
                let current = self.tabs[i].scene.session.current_layout.clone();
                sized_flow(ex, 640, 320, |flow| {
                    crate::ui::window::layout_manager::view_window(
                        layouts.clone(),
                        &self.layout_ui.layout_manager_selected,
                        &self.layout_ui.layout_manager_rename_buf,
                        current.clone(),
                        flow,
                    )
                })
            }
            K::SheetSet => self.sheet_set_content(ex)?,
            _ => return None,
        })
    }

    /// Dialog content: the layer state editor.
    fn layer_state_editor_content<'s>(&'s self, ex: iced::Vector) -> Element<'s, Message> {
        let tab = &self.tabs[self.active_tab];
        if let Some(state) = self.layer_manager.layer_state.edit_draft.as_ref() {
            let mut linetypes: Vec<String> = tab
                .scene
                .session.document
                .line_types
                .iter()
                .map(|line_type| line_type.name.clone())
                .collect();
            for layer in &state.layers {
                if !layer.line_type.is_empty()
                    && !linetypes
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(&layer.line_type))
                {
                    linetypes.push(layer.line_type.clone());
                }
            }
            linetypes.sort_by_key(|name| name.to_lowercase());
            // Shared ownership: the build closure runs twice per frame
            // (INTRINSIC + FILL) and each row keeps its own copy, so a
            // borrow cannot work here — an Arc clone per row is a
            // refcount bump instead of N string clones (#21, cf. #34).
            let linetypes = std::sync::Arc::<[String]>::from(linetypes);
            sized_flow(ex, 1180, 560, {
                let linetypes = std::sync::Arc::clone(&linetypes);
                move |flow| {
                    crate::ui::window::layer_state_manager::view_editor(
                        state,
                        &self.layer_manager.layer_state.edit_filter,
                        self.layer_manager.layer_state.edit_color_open,
                        std::sync::Arc::clone(&linetypes),
                        flow,
                    )
                }
            })
        } else {
            automatic_flow(ex, |flow| {
                container(text(t!("The selected layer state is no longer available.")))
                    .padding(16)
                    .width(flow.width)
                    .height(flow.height)
                    .into()
            })
        }
    }

    /// Dialog content: the open sheet set window.
    fn sheet_set_content<'s>(&'s self, ex: iced::Vector) -> Option<Element<'s, Message>> {
        let (w, h) = match self.sheet_sets.sheet_set.dialog.as_ref()? {
            crate::ui::window::sheet_set::SsDialog::Wizard(_) => (720, 560),
            crate::ui::window::sheet_set::SsDialog::Properties(_) => (640, 700),
            crate::ui::window::sheet_set::SsDialog::Form(f) => match f.kind {
                crate::ui::window::sheet_set::FormKind::Rename => (560, 470),
                crate::ui::window::sheet_set::FormKind::RenameView => (520, 200),
                crate::ui::window::sheet_set::FormKind::ImportLayout => (620, 470),
                _ => (560, 420),
            },
            crate::ui::window::sheet_set::SsDialog::Confirm(..) => (460, 190),
            crate::ui::window::sheet_set::SsDialog::Template(_) => (480, 400),
            crate::ui::window::sheet_set::SsDialog::Category(_) => (480, 440),
            crate::ui::window::sheet_set::SsDialog::BlockList(_) => (540, 330),
            crate::ui::window::sheet_set::SsDialog::SelectBlock(_) => (580, 390),
        };
        Some(sized_flow(ex, w, h, |flow| {
            crate::ui::window::sheet_set::dialog_view(&self.sheet_sets.sheet_set, flow)
        }))
    }
}
