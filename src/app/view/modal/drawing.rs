//! The selection, editing and drawing-wide dialogs: titles and contents.

use super::{automatic_flow, sized_flow};
use crate::app::{Message, ModalKind as K, OpenCADStudio};
use iced::Element;

impl OpenCADStudio {
    /// Title of the selection, editing and drawing-wide dialog `kind`.
    pub(super) fn drawing_dialog_title(&self, kind: K) -> String {
        match kind {
            K::Filter => self.filter_tool_title(),
            K::QuickSelect => super::super::qselect_tool_title(self.selection_ui.transparent_select.as_deref()),
            K::SelectSimilarSettings => crate::tr!("select-similar", "title"),
            K::CountInvalidArea => crate::t!("Count - Invalid Area").into_owned(),
            K::NamedParameters => crate::t!("Named Parameters").into_owned(),
            K::ArrayClassic => crate::t!("Array").into_owned(),
            K::Overkill => crate::t!("Delete Duplicate Objects").into_owned(),
            K::GeometryCleanupSettings => crate::t!("Geometry Cleanup Settings").into_owned(),
            K::FindReplace => crate::tr!("modal", "find-replace"),
            K::DrawingUnits => crate::t!("Drawing Units").into_owned(),
            K::DrawingProperties => crate::tr!("dwgprops-dialog", "title"),
            K::GeographicLocation => {
                crate::tr!("geographic-location-dialog", "title")
            }
            K::ViewTemplates => crate::t!("View Templates").into_owned(),
            K::ViewBackground => format!(
                "{} — {}",
                crate::tr!("view-background", "title"),
                self.dialogs.view_background
                    .as_ref()
                    .map_or("", |s| s.view.as_str())
            ),
            K::ReviewNote => crate::tr!("review-note-dialog", "title"),
            K::Purge => crate::tr!("purge-dialog", "title"),
            K::Rename => crate::tr!("rename-dialog", "title"),
            _ => String::new(),
        }
    }

    /// Content of the selection, editing and drawing-wide dialog `kind`, `None` when it has nothing to show.
    pub(super) fn drawing_dialog_content<'s>(
        &'s self,
        kind: K,
        ex: iced::Vector,
    ) -> Option<Element<'s, Message>> {
        Some(match kind {
            K::Filter => {
                self.filter_tool_content(self.dialogs.filter_dialog.as_ref()?, ex)
            }
            K::QuickSelect => {
                let state = self.dialogs.qselect.as_ref()?;
                super::super::qselect_tool_content(
                    state,
                    self.selection_ui.transparent_select.as_deref(),
                    self.set_target_row(state.target, state.result, &state.set_name),
                    ex,
                )
            }
            K::SelectSimilarSettings => {
                crate::ui::window::select_similar::view_window(self.dialogs.select_similar_settings?)
            }
            K::CountInvalidArea => sized_flow(ex, 520, 260, |flow| {
                crate::ui::window::count_palette::invalid_area_view(&self.palettes.count_palette, flow)
            }),
            K::NamedParameters => {
                let scene = &self.tabs[self.active_tab].scene;
                sized_flow(ex, 820, 520, |flow| {
                    crate::ui::window::named_parameters::view_window(
                        &self.named_parameter_editor_rows,
                        self.named_parameter_editor_error.as_deref(),
                        scene,
                        flow,
                    )
                })
            }
            K::ArrayClassic => {
                let state = self.dialogs.array_classic.as_ref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::array_classic::view_window(
                        state,
                        crate::modules::draw::modify::array::MAX_ARRAY_ITEMS,
                        flow,
                    )
                })
            }
            K::Overkill => {
                let state = self.dialogs.overkill_dialog.as_ref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::overkill::view_window(state, flow)
                })
            }
            K::GeometryCleanupSettings => {
                let dialog = self.palettes.geometry_cleanup.dialog.as_ref()?;
                let rescan = self.geometry_cleanup_scan_here(self.active_tab).is_some();
                automatic_flow(ex, |flow| {
                    crate::ui::window::geometry_cleanup_settings::view_window(dialog, rescan, flow)
                })
            }
            K::FindReplace => automatic_flow(ex, |flow| {
                crate::ui::window::find_replace::view_window(&self.dialogs.find_replace, flow)
            }),
            K::DrawingUnits => {
                let state = self.dialogs.drawing_units.as_ref()?;
                // The two format groups sit side by side: narrower than that
                // they squeeze their lists, so the width does not go below
                // it; lower than the header, a few rows and the buttons, the
                // settings would have no room to scroll in. (#5083)
                let build = |flow| crate::ui::window::drawing_units::view_window(state, flow);
                crate::ui::modal::intrinsic_with_min(
                    build(crate::ui::modal::ModalSizing::INTRINSIC),
                    build(crate::ui::modal::ModalSizing::FILL),
                    iced::Size::new(640.0, 540.0),
                    ex,
                    iced::Size::new(640.0, 280.0),
                )
            }
            K::DrawingProperties => {
                let state = self.dialogs.drawing_properties.as_ref()?;
                sized_flow(ex, 560, 440, |flow| {
                    crate::ui::window::drawing_properties::view(state, flow)
                })
            }
            K::GeographicLocation => {
                let state = self.dialogs.geographic_location.as_ref()?;
                sized_flow(ex, 600, 250, |flow| {
                    crate::ui::window::geographic_location::view(state, flow)
                })
            }
            K::ViewTemplates => {
                let dialog = self.dialogs.view_templates.as_ref()?;
                sized_flow(ex, 860, 600, |flow| {
                    crate::ui::window::view_templates::view(&dialog.state, flow)
                })
            }
            K::ViewBackground => {
                let state = self.dialogs.view_background.as_ref()?;
                sized_flow(ex, 420, 560, |flow| {
                    crate::ui::window::pdf_dialogs::view_background(state, flow)
                })
            }
            K::ReviewNote => {
                let state = self.dialogs.review_note.as_ref()?;
                sized_flow(ex, 520, 460, |flow| {
                    crate::ui::window::review_note::view(state, flow)
                })
            }
            K::Purge => {
                let state = self.dialogs.purge_dialog.as_ref()?;
                sized_flow(ex, 460, 520, |flow| {
                    crate::ui::window::purge::view(state, flow)
                })
            }
            K::Rename => {
                let state = self.dialogs.rename_dialog.as_ref()?;
                sized_flow(ex, 520, 420, |flow| {
                    crate::ui::window::rename::view(state, flow)
                })
            }
            _ => return None,
        })
    }
}
