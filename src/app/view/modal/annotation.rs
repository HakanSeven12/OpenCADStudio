//! The text, table, field and hatch dialogs: titles and contents.

use super::sized_flow;
use crate::app::{Message, ModalKind as K, OpenCADStudio};
use iced::Element;

impl OpenCADStudio {
    /// Title of the text, table, field and hatch dialog `kind`.
    pub(super) fn annotation_dialog_title(&self, kind: K) -> String {
        match kind {
            K::DimInspect => crate::tr!("dim-inspect", "title"),
            K::TableCellBorders => crate::tr!("table-cells", "borders-title"),
            K::TableCellContents => crate::tr!("table-cells", "contents-title"),
            K::TableCellBlock => crate::tr!("table-cells", "block-title"),
            K::TableCellWarning => crate::tr!("table-cells", "warning-title"),
            K::TableCellEntry => crate::tr!("table-cells", "entry-title"),
            K::TableCellFormat => crate::tr!("table-cells", "format-title"),
            K::MTextDialog => {
                use crate::ui::window::mtext_dialogs::MTextDialog as D;
                crate::t!(match self.mtext_ui.mtext_dialog {
                    Some(D::Paragraph(_)) => "Paragraph",
                    Some(D::Columns(_)) => "Column Settings",
                    Some(D::Mask(_)) => "Background Mask",
                    Some(D::Charset(_)) => "Character Set",
                    Some(D::StyleChange(_)) => "Text Style Change",
                    Some(D::Dictionaries(_)) => "Dictionaries",
                    Some(D::SpellSettings(_)) => "Check Spelling Settings",
                    Some(D::Highlight(_)) => "Text Highlight Color",
                    Some(D::Stack(_)) => "Stack Properties",
                    Some(D::AutoStack(_)) => "AutoStack Properties",
                    Some(D::ListsToggle(_)) => "Bullets and Lists",
                    _ => "Find and Replace",
                })
                .into_owned()
            }
            K::AnnotationScalePrompt => crate::tr!("anno-scale-prompt", "title"),
            K::Spell => crate::ui::window::spell_dialog::title(),
            K::Txt2MtxtSettings => crate::tr!("txt2mtxt", "title"),
            K::MatchPropSettings => crate::tr!("matchprop-settings", "title"),
            K::Field => crate::t!("Field").into_owned(),
            K::GeometricTolerance => crate::t!("Geometric Tolerance").into_owned(),
            K::InsertTable => crate::t!("Insert Table").into_owned(),
            K::DataLinkManager => crate::t!("Data Link Manager").into_owned(),
            K::DataExtraction => crate::t!("Data Extraction Wizard").into_owned(),
            K::DataExtractionUnsaved => {
                crate::t!("Data Extraction - Unsaved Drawing").into_owned()
            }
            K::ExtractionOutdated => crate::tr!("extraction-outdated", "title"),
            K::HatchBoundaryWarning => crate::tr!("hatch-warning", "title"),
            K::Hyperlink if self.hyperlink_dialog.hyperlink_options.edit => {
                crate::tr!("hyperlink-dialog", "title-edit")
            }
            K::Hyperlink => crate::tr!("hyperlink-dialog", "title-insert"),
            _ => String::new(),
        }
    }

    /// Content of the text, table, field and hatch dialog `kind`, `None` when it has nothing to show.
    pub(super) fn annotation_dialog_content<'s>(
        &'s self,
        kind: K,
        ex: iced::Vector,
    ) -> Option<Element<'s, Message>> {
        Some(match kind {
            K::DimInspect => {
                let state = self.dialogs.dim_inspect_dialog.as_ref()?;
                sized_flow(ex, 480, 470, |flow| {
                    crate::ui::window::dim_inspect_dialog::view(state, flow)
                })
            }
            K::TableCellBorders => {
                let state = self.table_edit_ui.table_cell_borders.as_ref()?;
                sized_flow(ex, 470, 420, |flow| {
                    crate::ui::window::table_cell_dialog::view_borders(state, flow)
                })
            }
            K::TableCellContents => {
                let state = self.table_edit_ui.table_cell_contents.as_ref()?;
                sized_flow(ex, 440, 400, |flow| {
                    crate::ui::window::table_cell_dialog::view_contents(state, flow)
                })
            }
            K::TableCellBlock => {
                let state = self.table_edit_ui.table_cell_block.as_ref()?;
                sized_flow(ex, 470, 330, |flow| {
                    crate::ui::window::table_cell_dialog::view_block(state, flow)
                })
            }
            K::TableCellWarning => {
                let (_, cells) = self.table_edit_ui.table_cell_warning.as_ref()?;
                sized_flow(ex, 460, 230, |flow| {
                    crate::ui::window::table_cell_dialog::view_warning(cells, flow)
                })
            }
            K::TableCellEntry => {
                let entry = self.table_edit_ui.table_cell_entry.as_ref()?;
                sized_flow(ex, 460, 300, |flow| {
                    crate::ui::window::table_cell_dialog::view_entry(
                        entry.cell_name(),
                        &entry.text,
                        flow,
                    )
                })
            }
            K::TableCellFormat => {
                let state = self.table_edit_ui.table_cell_format.as_ref()?;
                let badges = crate::app::commands::table_cells::format_badges(
                    &self.tabs[self.active_tab].scene.session.document,
                    state,
                );
                sized_flow(ex, 720, 470, |flow| {
                    crate::ui::window::table_cell_dialog::view_format(state, badges.clone(), flow)
                })
            }
            K::MTextDialog => self.mtext_dialog_content(ex)?,
            K::AnnotationScalePrompt => {
                let state = self.anno_scale.anno_scale_prompt.as_ref()?;
                sized_flow(ex, 440, 250, |flow| {
                    crate::ui::window::anno_scale_prompt::view(state, flow)
                })
            }
            K::Spell => {
                let state = self.spell.as_ref()?;
                sized_flow(ex, 600, 620, |flow| {
                    crate::ui::window::spell_dialog::view(state, flow)
                })
            }
            K::Txt2MtxtSettings => {
                let settings = self.dialogs.txt2mtxt_dialog.as_ref()?;
                sized_flow(ex, 600, 470, |flow| {
                    crate::ui::window::pdf_dialogs::view_txt2mtxt_settings(settings, flow)
                })
            }
            K::MatchPropSettings => {
                let state = self.dialogs.matchprop_dialog.as_ref()?;
                sized_flow(ex, 560, 520, |flow| {
                    crate::ui::window::pdf_dialogs::view_matchprop_settings(state, flow)
                })
            }
            K::Field => {
                let state = self.field_dialogs.field_dialog.as_ref()?;
                // An operand picker also shows the formula it goes into.
                let h = if state.parent_formula.is_some() { 730 } else { 660 };
                sized_flow(ex, 760, h, |flow| {
                    crate::ui::window::field_dialog::view(state, flow)
                })
            }
            K::GeometricTolerance => {
                let state = self.dialogs.geometric_tolerance.as_ref()?;
                sized_flow(ex, 670, 530, |flow| {
                    crate::ui::window::geometric_tolerance::view_window(state, flow)
                })
            }
            K::InsertTable => sized_flow(ex, 860, 560, |flow| {
                crate::ui::window::annotation_data::table_insert_view(&self.table_edit_ui.table_insert, flow)
            }),
            K::DataLinkManager => sized_flow(ex, 760, 560, |flow| {
                crate::ui::window::annotation_data::data_link_view(&self.data_links.data_link_manager, flow)
            }),
            K::DataExtraction => sized_flow(ex, 780, 570, |flow| {
                crate::ui::window::annotation_data::data_extraction_view(
                    &self.data_links.data_extraction,
                    flow,
                )
            }),
            K::DataExtractionUnsaved => sized_flow(ex, 440, 200, |flow| {
                crate::ui::window::annotation_data::data_extraction_unsaved_view(flow)
            }),
            K::ExtractionOutdated => {
                let prompt = self.extraction.extraction_outdated.as_ref()?;
                let first = prompt.tables.first()?;
                let position = prompt.count - prompt.tables.len() + 1;
                sized_flow(ex, 480, 250, |flow| {
                    crate::ui::window::extraction_outdated::view(
                        &first.settings,
                        position,
                        prompt.count,
                        flow,
                    )
                })
            }
            K::HatchBoundaryWarning => {
                let state = self.hatch_ui.hatch_boundary_warning.as_ref()?;
                let height = if state.details { 300 } else { 230 }
                    + if state.gaps_marked.is_some() { 24 } else { 0 };
                sized_flow(ex, 480, height, |flow| {
                    crate::ui::window::hatch_dialogs::view_warning(state, flow)
                })
            }
            K::Hyperlink => sized_flow(ex, 520, 380, |flow| {
                crate::ui::window::hyperlink_dialog::view(
                    &self.hyperlink_dialog.hyperlink_editor_url,
                    &self.hyperlink_dialog.hyperlink_editor_description,
                    self.hyperlink_dialog.hyperlink_editor_mixed,
                    &self.hyperlink_dialog.hyperlink_options,
                    flow,
                )
            }),
            _ => return None,
        })
    }

    /// Dialog content: the open MText editor dialog.
    fn mtext_dialog_content<'s>(&'s self, ex: iced::Vector) -> Option<Element<'s, Message>> {
        use crate::ui::window::mtext_dialogs::{self as w, MTextDialog as D};
        use crate::ui::window::mtext_tool_dialogs as t;
        Some(match self.mtext_ui.mtext_dialog.as_ref()? {
            D::Paragraph(d) => sized_flow(ex, 640, 560, |flow| w::view_paragraph(d, flow)),
            D::Columns(d) => sized_flow(ex, 520, 330, |flow| w::view_columns(d, flow)),
            D::Mask(d) => sized_flow(ex, 440, 300, |flow| w::view_mask(d, flow)),
            D::Find(d) => sized_flow(ex, 560, 440, |flow| w::view_find(d, flow)),
            D::Charset(d) => sized_flow(ex, 340, 420, |_| t::view_charset(d)),
            D::StyleChange(d) => sized_flow(ex, 470, 220, |_| t::view_style_change(d)),
            D::Dictionaries(d) => sized_flow(ex, 450, if d.manage { 660 } else { 480 }, |_| {
                t::view_dictionaries(d)
            }),
            D::SpellSettings(d) => sized_flow(ex, 410, 320, |_| t::view_spell_settings(d)),
            D::Highlight(d) => sized_flow(ex, 370, 260, |_| t::view_highlight(d)),
            D::Stack(d) => sized_flow(ex, 530, 400, |_| t::view_stack(d)),
            D::AutoStack(d) => sized_flow(ex, 450, 330, |_| t::view_autostack(d)),
            D::ListsToggle(d) => sized_flow(ex, 470, 220, |_| t::view_lists_toggle(d)),
        })
    }
}
