//! The block, attribute and reference dialogs: titles and contents.

use super::sized_flow;
use crate::app::{Message, ModalKind as K, OpenCADStudio};
use iced::Element;

impl OpenCADStudio {
    /// Title of the block, attribute and reference dialog `kind`.
    pub(super) fn block_dialog_title(&self, kind: K) -> String {
        match kind {
            K::BlockEditorSettings => crate::t!("Block Editor Settings").into_owned(),
            K::BlockCycleOrder => crate::t!("Grip Cycle Order").into_owned(),
            K::BlockDefinition => crate::t!("Block Definition").into_owned(),
            K::BlockEditPicker => crate::t!("Edit Block Definition").into_owned(),
            K::BlockLookup => crate::t!("Property Lookup Table").into_owned(),
            K::BlockPropertiesTable => crate::t!("Block Properties Table").into_owned(),
            K::BlockVisibility => crate::t!("Visibility States").into_owned(),
            K::BlockSaveAs => crate::t!("Save Block As").into_owned(),
            K::WriteBlock => crate::t!("Write Block").into_owned(),
            K::AttDef => crate::t!("Attribute Definition").into_owned(),
            K::InsertAttributes => crate::t!("Edit Attributes").into_owned(),
            K::AttMan => crate::t!("Block Attribute Manager").into_owned(),
            K::AttDefEdit => crate::t!("Edit Attribute Definition").into_owned(),
            K::AttributeEditor => crate::tr!("modal", "attribute-editor"),
            K::RefEdit => crate::tr!("ref-edit", "dialog-title"),
            K::XrefAttach => crate::t!("Attach External Reference").into_owned(),
            _ => String::new(),
        }
    }

    /// Content of the block, attribute and reference dialog `kind`, `None` when it has nothing to show.
    pub(super) fn block_dialog_content<'s>(
        &'s self,
        kind: K,
        ex: iced::Vector,
    ) -> Option<Element<'s, Message>> {
        Some(match kind {
            K::BlockEditorSettings => {
                crate::ui::window::block_editor_settings::view_window(
                    self.block_dialogs.block_editor_settings.as_ref()?,
                )
            }
            K::BlockCycleOrder => {
                crate::ui::window::block_cycle_order::view_window(self.block_dialogs.block_cycle_order.as_ref()?)
            }
            K::BlockDefinition => {
                let state = self.block_dialogs.block_definition.as_ref()?;
                sized_flow(ex, 600, 560, |flow| {
                    crate::ui::window::block_definition::view_window(state, flow)
                })
            }
            K::BlockEditPicker => {
                let state = self.block_dialogs.block_edit_picker.as_ref()?;
                sized_flow(ex, 540, 380, |flow| {
                    crate::ui::window::block_edit_picker::view(state, flow)
                })
            }
            K::BlockLookup => {
                let state = self.block_dialogs.block_lookup.as_ref()?;
                sized_flow(ex, 940, 600, |flow| {
                    crate::ui::window::block_lookup::view(state, flow)
                })
            }
            K::BlockPropertiesTable => {
                let state = self.block_dialogs.block_properties_table.as_ref()?;
                sized_flow(ex, 940, 600, |flow| {
                    crate::ui::window::block_properties_table::view(state, flow)
                })
            }
            K::BlockVisibility => {
                let state = self.block_dialogs.block_visibility.as_ref()?;
                sized_flow(ex, 580, 470, |flow| {
                    crate::ui::window::block_visibility::view(state, flow)
                })
            }
            K::BlockSaveAs => {
                let state = self.block_dialogs.block_save_as.as_ref()?;
                sized_flow(ex, 430, 370, |flow| {
                    crate::ui::window::block_save_as::view(state, flow)
                })
            }
            K::WriteBlock => {
                let state = self.dialogs.wblock.as_ref()?;
                sized_flow(ex, 440, 395, |flow| {
                    crate::ui::window::wblock::view_window(state, flow)
                })
            }
            K::AttDef => {
                let state = self.attribute_dialogs.attdef_dialog.as_ref()?;
                sized_flow(ex, 720, 520, |flow| {
                    crate::ui::window::attdef_dialog::view(state, flow)
                })
            }
            K::InsertAttributes => {
                let state = self.attribute_dialogs.insert_attr_dialog.as_ref()?;
                sized_flow(ex, 500, 740, |flow| {
                    crate::ui::window::insert_attr_dialog::view(state, flow)
                })
            }
            K::AttMan => {
                let state = self.attribute_dialogs.attman.as_ref()?;
                sized_flow(ex, 880, 660, |flow| {
                    crate::ui::window::attman_dialog::view(state, flow)
                })
            }
            K::AttDefEdit => {
                let state = self.attribute_dialogs.attdef_edit.as_ref()?;
                sized_flow(ex, 460, 220, |flow| {
                    crate::ui::window::attdef_dialog::view_edit(state, flow)
                })
            }
            K::AttributeEditor => self.attribute_editor_content(ex),
            K::RefEdit => {
                let state = self.dialogs.refedit_dialog.as_ref()?;
                sized_flow(ex, 560, 470, |flow| {
                    crate::ui::window::refedit_dialog::view(state, flow)
                })
            }
            K::XrefAttach => {
                let state = self.xref_ui.xref_attach.as_ref()?;
                let height = if state.details { 520 } else { 450 };
                sized_flow(ex, 740, height, |flow| {
                    crate::ui::window::xref_attach::view_window(state, flow)
                })
            }
            _ => return None,
        })
    }

    /// Dialog content: Attribute Editor.
    fn attribute_editor_content<'s>(&'s self, ex: iced::Vector) -> Element<'s, Message> {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let layers: Vec<String> = doc.layers.iter().map(|l| l.name.clone()).collect();
        // ByBlock and ByLayer, then the loaded linetypes.
        let mut linetypes: Vec<String> = vec!["ByBlock".to_string(), "ByLayer".to_string()];
        linetypes.extend(
            doc.line_types
                .iter()
                .map(|lt| lt.name.clone())
                .filter(|n| {
                    !n.is_empty()
                        && !n.eq_ignore_ascii_case("ByLayer")
                        && !n.eq_ignore_ascii_case("ByBlock")
                }),
        );
        let styles: Vec<String> = doc
            .text_styles
            .iter()
            .map(|s| s.name.trim().to_string())
            .filter(|n| !n.is_empty())
            .collect();
        // Shown, not edited: an attribute plots by its layer.
        let plot_style = "ByLayer".to_string();
        let pending = self.attr_editor_pending();
        sized_flow(ex, 640, 560, |flow| {
            crate::ui::window::attribute_editor::view_window(
                crate::ui::window::attribute_editor::AttrEditorView {
                    block: &self.attribute_editor.attr_editor_block,
                    rows: &self.attribute_editor.attr_editor_rows,
                    selected: self.attribute_editor.attr_editor_selected,
                    tab: self.attribute_editor.attr_editor_tab,
                    layers: layers.clone(),
                    linetypes: linetypes.clone(),
                    styles: styles.clone(),
                    plot_style: plot_style.clone(),
                    pending,
                    error: self.attribute_editor.attr_editor_error.as_deref(),
                    asking: self.attribute_editor.attr_editor_asking,
                },
                flow,
            )
        })
    }
}
