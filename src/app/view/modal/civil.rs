//! The surface, corridor and conformance dialogs: titles and contents.

use super::{automatic_flow, sized_flow};
use crate::app::{Message, ModalKind as K, OpenCADStudio};
use iced::Element;

impl OpenCADStudio {
    /// Title of the surface, corridor and conformance dialog `kind`.
    pub(super) fn civil_dialog_title(&self, kind: K) -> String {
        match kind {
            K::ConformSurface => crate::t!("Surface Conformance").into_owned(),
            K::SurfaceElevations => crate::t!("Elevation Colors").into_owned(),
            K::ShrinkWrap => crate::t!("Shrink Wrap").into_owned(),
            K::CompositeSurface => crate::t!("Create Composite Surface").into_owned(),
            K::CutFillMap => crate::t!("Cut/Fill Map").into_owned(),
            K::SurfaceOffset => crate::t!("Offset Surface").into_owned(),
            K::ExtendGrade => crate::t!("Extend Grade").into_owned(),
            K::AlignmentReport => crate::t!("Alignment Report").into_owned(),
            K::ChangeElevation => crate::t!("Change Elevation").into_owned(),
            K::CorridorProperties => crate::t!("Corridor Properties").into_owned(),
            K::CorridorSection => crate::t!("Corridor Section").into_owned(),
            K::SectionSheets => crate::t!("Section Sheets").into_owned(),
            K::SectionVolumes => crate::t!("Section Volumes").into_owned(),
            K::ConformString => crate::t!("String Conformance").into_owned(),
            K::McExport => crate::t!("Machine Control Export").into_owned(),
            K::ConformPoint => crate::t!("Point Conformance").into_owned(),
            K::ConformDrainage => crate::t!("Drainage Conformance").into_owned(),
            K::PartsList => crate::t!("Edit Parts List").into_owned(),
            K::PlanSheets => crate::t!("Plan Sheets").into_owned(),
            K::SurfaceDetail => crate::t!("Surface Detail").into_owned(),
            K::SurfaceList if self.surface_list.as_ref().is_some_and(|s| s.clouds.is_some()) => crate::t!("Select Point Cloud").into_owned(),
            K::SurfaceList => crate::t!("Select a Surface").into_owned(),
            K::CreateSurface => crate::t!("Create Surface").into_owned(),
            K::CorridorSurfaces => crate::t!("Create Corridor Surfaces").into_owned(),
            K::CropSurface => crate::t!("Create Cropped Surface").into_owned(),
            _ => String::new(),
        }
    }

    /// Content of the surface, corridor and conformance dialog `kind`, `None` when it has nothing to show.
    pub(super) fn civil_dialog_content<'s>(
        &'s self,
        kind: K,
        ex: iced::Vector,
    ) -> Option<Element<'s, Message>> {
        Some(match kind {
            K::ConformSurface => {
                let state = self.dialogs.conform_surface_dialog.as_ref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::conform_surface::view_window(state, flow)
                })
            }
            K::SurfaceElevations => {
                let state = self.dialogs.surface_elevations_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::surface_elevations::view_window(state, flow))
            }
            K::ShrinkWrap => {
                let state = self.dialogs.shrink_wrap_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::shrink_wrap::view_window(state, flow))
            }
            K::CompositeSurface => {
                let state = self.dialogs.composite_surface_dialog.as_ref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::composite_surface::view_window(state, flow)
                })
            }
            K::CutFillMap => {
                let state = self.dialogs.cutfill_map_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::cutfill_map::view_window(state, flow))
            }
            K::SurfaceOffset => {
                let state = self.dialogs.surface_offset_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::surface_offset::view_window(state, flow))
            }
            K::ExtendGrade => {
                let state = self.dialogs.extend_grade_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::extend_grade::view_window(state, flow))
            }
            K::AlignmentReport => {
                let state = self.dialogs.alignment_report_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::alignment_report::view_window(state, flow))
            }
            K::ChangeElevation => {
                let state = self.dialogs.change_elevation_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::change_elevation::view_window(state, flow))
            }
            K::CorridorProperties => {
                let state = self.dialogs.corridor_properties_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::corridor_properties::view_window(state, flow))
            }
            K::CorridorSection => {
                let state = self.dialogs.corridor_section_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::corridor_section::view_window(state, flow))
            }
            K::SectionSheets => {
                let state = self.dialogs.section_sheets_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::section_sheets::view_window(state, flow))
            }
            K::SectionVolumes => {
                let state = self.dialogs.section_volumes_dialog.as_ref()?;
                automatic_flow(ex, |flow| crate::ui::window::section_volumes::view_window(state, flow))
            }
            K::ConformString => {
                let state = self.dialogs.conform_string_dialog.as_ref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::conform_string::view_window(state, flow)
                })
            }
            K::McExport => {
                let state = self.dialogs.mc_export_dialog.as_ref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::mc_export::view_window(state, flow)
                })
            }
            K::ConformPoint => {
                let state = self.dialogs.conform_point_dialog.as_ref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::conform_point::view_window(state, flow)
                })
            }
            K::ConformDrainage => {
                let state = self.dialogs.conform_drainage_dialog.as_ref()?;
                automatic_flow(ex, |flow| {
                    crate::ui::window::conform_drainage::view_window(state, flow)
                })
            }
            K::PartsList => {
                let dialog = self.dialogs.parts_list.as_ref()?;
                sized_flow(ex, 820, 560, |flow| {
                    crate::ui::window::parts_list::view(&dialog.state, flow)
                })
            }
            K::PlanSheets => {
                let dialog = self.dialogs.plan_sheets.as_ref()?;
                sized_flow(ex, 460, 700, |flow| {
                    crate::ui::window::plan_sheets::view(&dialog.state, flow)
                })
            }
            K::SurfaceDetail => {
                let state = self.surface_detail.as_ref()?;
                sized_flow(ex, 460, 300, |flow| crate::ui::window::surface_detail::view(state, flow))
            }
            K::SurfaceList => {
                let state = self.surface_list.as_ref()?;
                let height = 224 + 32 * state.names.len().min(8) as u16;
                sized_flow(ex, 380, height, |flow| crate::ui::window::surface_list::view(state, flow))
            }
            K::CreateSurface => {
                let state = self.dialogs.surface_dialogs.create.as_ref()?;
                sized_flow(ex, 560, 640, |flow| crate::ui::window::surface_dialogs::view_create(state, flow))
            }
            K::CorridorSurfaces => {
                let state = self.dialogs.surface_dialogs.corridor.as_ref()?;
                sized_flow(ex, 520, 380, |flow| crate::ui::window::surface_dialogs::view_corridor(state, flow))
            }
            K::CropSurface => {
                let state = self.dialogs.surface_dialogs.crop.as_ref()?;
                sized_flow(ex, 560, 560, |flow| crate::ui::window::surface_dialogs::view_crop(state, flow))
            }
            _ => return None,
        })
    }
}
