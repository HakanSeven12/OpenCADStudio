//! The parcel, feature line, grading, point and traverse dialogs: titles and contents.

use super::sized_flow;
use crate::app::{Message, ModalKind as K, OpenCADStudio};
use iced::Element;

impl OpenCADStudio {
    /// Title of the parcel, feature line, grading, point and traverse dialog `kind`.
    pub(super) fn parcel_dialog_title(&self, kind: K) -> String {
        match kind {
            K::GradingGroupSelect => crate::t!("Select Grading Group").into_owned(),
            K::Grading => self.dialogs.grading_dialogs.windows.last().map_or_else(String::new, |w| w.title()),
            // The window's title follows the page it shows over Create
            // Parcels (measured: each is its own window there).
            K::ParcelCreate if self.dialogs.parcel_dialogs.create.as_ref().is_some_and(|w| w.site_props.is_some()) => {
                format!("{} - {}", crate::t!("Site Properties"), self.dialogs.parcel_dialogs.create.as_ref().and_then(|w| w.site_props.as_ref()).map_or("", |p| p.name.as_str()))
            }
            K::ParcelCreate if self.dialogs.parcel_dialogs.create.as_ref().is_some_and(|w| w.style_detail.is_some()) => crate::t!("Style Detail").into_owned(),
            K::ParcelCreate if self.dialogs.parcel_dialogs.create.as_ref().is_some_and(|w| w.marker_edit.is_some()) => {
                format!("{} - {}", crate::t!("Marker Style"), self.dialogs.parcel_dialogs.create.as_ref().and_then(|w| w.marker_edit.as_ref()).map_or("", |e| e.title.as_str()))
            }
            K::ParcelCreate if self.dialogs.parcel_dialogs.create.as_ref().and_then(|w| w.style_edit.as_ref()).and_then(|e| e.design.as_ref()).is_some_and(|d| d.template_edit.is_some()) => {
                crate::t!("Name Template").into_owned()
            }
            K::ParcelCreate if self.dialogs.parcel_dialogs.create.as_ref().is_some_and(|w| w.style_edit.is_some()) => {
                format!("{} - {}", crate::t!("Parcel Style"), self.dialogs.parcel_dialogs.create.as_ref().and_then(|w| w.style_edit.as_ref()).map_or("", |e| e.title.as_str()))
            }
            K::ParcelCreate if self.dialogs.parcel_dialogs.create.as_ref().is_some_and(|w| w.form == crate::ui::window::parcel_dialogs::ParcelForm::Layout) => crate::t!("Create Parcels - Layout").into_owned(),
            K::ParcelCreate => crate::t!("Create Parcels - From objects").into_owned(),
            K::ParcelRow => crate::t!("Create Right Of Way").into_owned(),
            K::ParcelMisc if self.dialogs.parcel_dialogs.site_edit.is_some() => {
                format!("{} - {}", crate::t!("Site Properties"), self.dialogs.parcel_dialogs.site_edit.as_ref().map_or("", |(_, p, _)| p.name.as_str()))
            }
            K::ParcelMisc if self.dialogs.parcel_dialogs.table.is_some() => crate::t!("Table Creation").into_owned(),
            K::ParcelMisc if self.dialogs.parcel_dialogs.renumber.as_ref().is_some_and(|w| w.site_only) => crate::t!("Site").into_owned(),
            K::ParcelMisc => crate::t!("Renumber/Rename Parcels").into_owned(),
            K::FeatureLineCreate => {
                let w = self.dialogs.feature_line_dialogs.create.as_ref();
                match w {
                    Some(w) if w.site_props.is_some() => format!("{} - {}", crate::t!("Site Properties"), w.site_props.as_ref().map_or("", |p| p.name.as_str())),
                    Some(w) if w.template_edit.is_some() => crate::t!("Name Template").into_owned(),
                    Some(w) if w.layer_pick => crate::t!("Layer").into_owned(),
                    Some(w) if w.assign_window.is_some() => crate::t!("Assign Elevations").into_owned(),
                    Some(w) if w.weed_window.is_some() => crate::t!("Weed Vertices").into_owned(),
                    Some(w) => crate::t!(crate::ui::window::feature_line_dialogs::title_of(w.form)).into_owned(),
                    None => String::new(),
                }
            }
            K::FeatureLineList => match self.dialogs.feature_line_dialogs.list.as_ref().map(|l| l.kind) {
                Some(crate::ui::window::feature_line_dialogs::PickKind::Alignment) => crate::t!("Select Alignment").into_owned(),
                Some(crate::ui::window::feature_line_dialogs::PickKind::Surface) => crate::t!("Select Surface").into_owned(),
                _ => crate::t!("Select Feature Line").into_owned(),
            },
            K::FeatureLineCorridor => crate::t!("Extract Corridor Feature Lines").into_owned(),
            K::CorridorPoints => crate::t!("Create COGO Points").into_owned(),
            K::PointBlocks => crate::t!("Create Blocks from COGO Points").into_owned(),
            K::BlockDuplicate => crate::t!("Point Blocks with Duplicate Point Numbers Found").into_owned(),
            K::DuplicatePoint => crate::t!("Duplicate Point Number").into_owned(),
            K::PointSettings => crate::t!("Point Creation Settings").into_owned(),
            K::PointGroup => format!(
                "{} - {}",
                crate::t!("Point Group Properties"),
                self.point_ui.point_tools.point_group.as_ref().map_or("", |s| s.name.as_str())
            ),
            K::TraverseSettings => crate::t!("Traverse Editor Settings").into_owned(),
            K::TraverseUnsaved => crate::t!("Traverse Editor").into_owned(),
            K::TraverseNotice => self.palettes.traverse_notice.as_ref().map_or_else(String::new, |n| crate::t!(n.0).into_owned()),
            K::TraverseAdjust => crate::t!("Traverse Adjustment").into_owned(),
            K::TraverseAdjustSettings => crate::t!("COGO Adjustment Settings").into_owned(),
            _ => String::new(),
        }
    }

    /// Content of the parcel, feature line, grading, point and traverse dialog `kind`, `None` when it has nothing to show.
    pub(super) fn parcel_dialog_content<'s>(
        &'s self,
        kind: K,
        ex: iced::Vector,
    ) -> Option<Element<'s, Message>> {
        Some(match kind {
            K::GradingGroupSelect => {
                let state = self.dialogs.surface_dialogs.grading.as_ref()?;
                sized_flow(ex, 420, 360, |flow| crate::ui::window::surface_dialogs::view_grading(state, flow))
            }
            K::Grading => {
                let state = self.dialogs.grading_dialogs.windows.last()?;
                let (w, h) = state.size();
                sized_flow(ex, w, h, |flow| crate::ui::window::grading_dialogs::view_window(state, flow))
            }
            K::ParcelCreate => {
                let state = self.dialogs.parcel_dialogs.create.as_ref()?;
                // The style windows over Create Parcels list their pages on
                // the left: they open wider.
                let (w, h) = if state.site_props.is_some() || state.layer_pick.is_some() {
                    (460, 560)
                } else if state.style_detail.is_some() {
                    (820, 560)
                } else if state.marker_edit.is_some() || state.style_edit.is_some() {
                    // Name Template shows in the parcel style's window.
                    (900, 640)
                } else {
                    (460, 560)
                };
                sized_flow(ex, w, h, |flow| crate::ui::window::parcel_dialogs::view_create(state, flow))
            }
            K::ParcelRow => {
                let state = self.dialogs.parcel_dialogs.row.as_ref()?;
                sized_flow(ex, 480, 400, |flow| crate::ui::window::parcel_dialogs::view_row(state, flow))
            }
            K::ParcelMisc => {
                let d = &self.dialogs.parcel_dialogs;
                if let Some((_, state, layers)) = d.site_edit.as_ref() {
                    sized_flow(ex, 460, 520, |flow| crate::ui::window::parcel_dialogs::view_site_edit(state, layers, flow))
                } else if let Some(state) = d.table.as_ref() {
                    sized_flow(ex, 440, 700, |flow| crate::ui::window::parcel_dialogs::view_parcel_table(state, flow))
                } else {
                    let state = d.renumber.as_ref()?;
                    sized_flow(ex, 420, if state.site_only { 260 } else { 380 }, |flow| crate::ui::window::parcel_dialogs::view_renumber(state, flow))
                }
            }
            K::FeatureLineCreate => {
                let state = self.dialogs.feature_line_dialogs.create.as_ref()?;
                use crate::ui::window::feature_line_dialogs::FeatureLineForm as F;
                let main = state.site_props.is_none() && state.template_edit.is_none() && !state.layer_pick && state.assign_window.is_none() && state.weed_window.is_none();
                let (w, h) = match state.form {
                    _ if state.site_props.is_some() => (460, 560),
                    // Two columns of cards; the open profile list adds its rows.
                    F::Alignment if main => (760, if state.profile_open { 470 + 34 * state.profiles.len().min(8) as u16 } else { 470 }),
                    F::Draw if main => (480, 360),
                    F::Alignment => (460, 680),
                    _ => (460, 600),
                };
                sized_flow(ex, w, h, |flow| crate::ui::window::feature_line_dialogs::view_create(state, flow))
            }
            K::FeatureLineList => {
                let state = self.dialogs.feature_line_dialogs.list.as_ref()?;
                sized_flow(ex, 440, 420, |flow| crate::ui::window::feature_line_dialogs::view_pick_list(state, flow))
            }
            K::FeatureLineCorridor => {
                let state = self.dialogs.feature_line_dialogs.corridor.as_ref()?;
                sized_flow(ex, 760, 480, |flow| crate::ui::window::feature_line_dialogs::view_corridor(state, flow))
            }
            K::CorridorPoints => {
                let state = self.point_ui.point_tools.corridor.as_ref()?;
                sized_flow(ex, 660, 620, |flow| crate::ui::window::point_tools::view_corridor(state, flow))
            }
            K::PointBlocks => {
                let state = self.point_ui.point_tools.blocks.as_ref()?;
                sized_flow(ex, 520, 560, |flow| crate::ui::window::point_tools::view_blocks(state, flow))
            }
            K::BlockDuplicate => {
                let number = self.point_ui.point_tools.block_job.as_ref()?.pending.as_ref()?.0.number;
                sized_flow(ex, 420, 260, |flow| crate::ui::window::point_tools::view_block_duplicate(number, flow))
            }
            K::DuplicatePoint => {
                let state = self.point_ui.point_tools.duplicate.as_ref()?;
                sized_flow(ex, 400, 380, |flow| crate::ui::window::point_tools::view_duplicate(state, flow))
            }
            K::PointSettings => {
                let state = self.point_ui.point_tools.settings.as_ref()?;
                sized_flow(ex, 600, 660, |flow| crate::ui::window::point_settings::view(state, flow))
            }
            K::PointGroup => {
                let state = self.point_ui.point_tools.point_group.as_ref()?;
                sized_flow(ex, 780, 560, |flow| crate::ui::window::point_group::view(state, flow))
            }
            K::TraverseSettings => {
                let state = self.palettes.traverse_settings.as_ref()?;
                sized_flow(ex, 620, 420, |flow| crate::ui::traverse_editor::view_settings(state, flow))
            }
            K::TraverseUnsaved => {
                let pending = self.palettes.traverse.pending?;
                sized_flow(ex, 780, 240, |flow| crate::ui::traverse_editor::view_unsaved(pending, flow))
            }
            K::TraverseNotice => {
                let (_, message, icon) = self.palettes.traverse_notice.as_ref()?;
                sized_flow(ex, 460, 170, |flow| crate::ui::traverse_editor::view_notice(message, *icon, flow))
            }
            K::TraverseAdjust => {
                let state = self.palettes.traverse_adjust.as_ref()?;
                sized_flow(ex, 1080, 720, |flow| crate::ui::window::traverse_adjust::view(state, flow))
            }
            K::TraverseAdjustSettings => {
                let state = self.palettes.traverse_adjust_settings.as_ref()?;
                sized_flow(ex, 560, 520, |flow| crate::ui::window::traverse_adjust::view_settings(state, flow))
            }
            _ => return None,
        })
    }
}
