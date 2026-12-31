//! The underlay, attach and import dialogs: titles and contents.

use super::sized_flow;
use crate::app::{Message, ModalKind as K, OpenCADStudio};
use iced::Element;
#[cfg(not(target_arch = "wasm32"))]
use super::dialog_button;
#[cfg(not(target_arch = "wasm32"))]
use crate::t;
#[cfg(not(target_arch = "wasm32"))]
use iced::widget::{button, column, container, row, text};

impl OpenCADStudio {
    /// Title of the underlay, attach and import dialog `kind`.
    pub(super) fn import_dialog_title(&self, kind: K) -> String {
        match kind {
            K::PdfAttach => match self.pdf_dialogs.pdf_attach.as_ref().map(|s| s.kind) {
                Some(document::entities::UnderlayType::Dwf) => {
                    crate::t!("Attach DWF Underlay").into_owned()
                }
                Some(document::entities::UnderlayType::Dgn) => {
                    crate::t!("Attach DGN Underlay").into_owned()
                }
                _ => crate::t!("Attach PDF Underlay").into_owned(),
            },
            K::PointCloudAttach => crate::t!("Attach Point Cloud").into_owned(),
            K::PointCloudColorMap => crate::t!("Point Cloud Color Map").into_owned(),
            K::PcSection => crate::t!("Extract Section Lines from Point Cloud").into_owned(),
            K::ImageAdjust => crate::tr!("image-adjust", "title"),
            K::PdfShxSettings => crate::tr!("pdf-shx", "title"),
            K::PdfPassword => crate::tr!("pdf-password", "title"),
            K::UnderlayLayers => crate::t!("Underlay Layers").into_owned(),
            K::PdfImportSettings => crate::t!("PDF Import Settings").into_owned(),
            K::PdfImportFile => crate::t!("Import PDF").into_owned(),
            #[cfg(not(target_arch = "wasm32"))]
            K::DocxDrop => crate::tr!("docx-drop", "title"),
            #[cfg(not(target_arch = "wasm32"))]
            K::SpreadsheetDrop => crate::tr!("spreadsheet-drop", "title"),
            K::ImportFile => crate::t!("Import File").into_owned(),
            K::TdsImport => crate::tr!("import-3ds", "title"),
            K::TdsMaterial => crate::tr!("import-3ds-alert", "title"),
            K::TdsMissingMap => crate::tr!("import-3ds", "title"),
            K::IfcPlan => crate::tr!("ifc2plan", "title"),
            K::DgnImport => crate::t!("DGN Import").into_owned(),
            _ => String::new(),
        }
    }

    /// Content of the underlay, attach and import dialog `kind`, `None` when it has nothing to show.
    pub(super) fn import_dialog_content<'s>(
        &'s self,
        kind: K,
        ex: iced::Vector,
    ) -> Option<Element<'s, Message>> {
        Some(match kind {
            K::PdfAttach => {
                let state = self.pdf_dialogs.pdf_attach.as_ref()?;
                sized_flow(ex, 880, 540, |flow| {
                    crate::ui::window::pdf_dialogs::view_attach(state, flow)
                })
            }
            K::PointCloudAttach => {
                let state = self.point_ui.point_cloud_attach.as_ref()?;
                sized_flow(ex, 880, 700, |flow| {
                    crate::ui::window::pdf_dialogs::view_point_cloud_attach(state, flow)
                })
            }
            K::PointCloudColorMap => {
                let state = self.point_ui.point_cloud_color_map.as_ref()?;
                sized_flow(ex, 760, 560, |flow| {
                    crate::ui::window::pdf_dialogs::view_point_cloud_color_map(state, flow)
                })
            }
            K::PcSection => {
                let state = self.dialogs.pc_section.as_ref()?;
                sized_flow(ex, 760, 470, |flow| {
                    crate::ui::window::pdf_dialogs::view_pc_section(state, flow)
                })
            }
            K::ImageAdjust => {
                let state = self.dialogs.image_adjust.as_ref()?;
                sized_flow(ex, 520, 560, |flow| {
                    crate::ui::window::pdf_dialogs::image_adjust(state, flow)
                })
            }
            K::PdfShxSettings => {
                let state = self.pdf_dialogs.pdf_shx_dialog.as_ref()?;
                sized_flow(ex, 780, 600, |flow| {
                    crate::ui::window::pdf_shx_dialog::view(state, flow)
                })
            }
            K::PdfPassword => {
                let state = self.pdf_dialogs.pdf_password.as_ref()?;
                sized_flow(ex, 440, 430, |flow| {
                    crate::ui::window::pdf_password_dialog::view(state, flow)
                })
            }
            K::UnderlayLayers => {
                let state = self.dialogs.underlay_layers.as_ref()?;
                sized_flow(ex, 460, 520, |flow| {
                    crate::ui::window::pdf_dialogs::view_layers(state, flow)
                })
            }
            K::PdfImportSettings => {
                let settings = self.pdf_dialogs.pdf_import_settings.as_ref()?;
                sized_flow(ex, 640, 380, |flow| {
                    crate::ui::window::pdf_dialogs::view_import_settings(settings, flow)
                })
            }
            K::PdfImportFile => {
                let state = self.pdf_dialogs.pdf_import_file.as_ref()?;
                sized_flow(ex, 960, 560, |flow| {
                    crate::ui::window::pdf_dialogs::view_import_file(state, flow)
                })
            }
            #[cfg(not(target_arch = "wasm32"))]
            K::DocxDrop => self.docx_drop_content(ex)?,
            #[cfg(not(target_arch = "wasm32"))]
            K::SpreadsheetDrop => self.spreadsheet_drop_content(ex)?,
            K::ImportFile => {
                let state = self.dialogs.import_dialogs.file.as_ref()?;
                let recent = &self.dialogs.import_dialogs.recent;
                sized_flow(ex, 960, 620, |flow| {
                    crate::ui::window::import_dialogs::view_import_file(state, recent, flow)
                })
            }
            K::TdsImport => {
                let state = self.dialogs.import_dialogs.tds.as_ref()?;
                sized_flow(ex, 860, 560, |flow| {
                    crate::ui::window::import_dialogs::view_tds_import(state, flow)
                })
            }
            K::TdsMaterial => {
                let state = self.dialogs.import_dialogs.tds_material.as_ref()?;
                sized_flow(ex, 460, 420, |flow| {
                    crate::ui::window::import_dialogs::view_tds_material(state, flow)
                })
            }
            K::TdsMissingMap => {
                let map = self.dialogs.import_dialogs.tds_maps.first()?;
                sized_flow(ex, 460, 240, |flow| {
                    crate::ui::window::import_dialogs::view_tds_map(map, flow)
                })
            }
            K::IfcPlan => {
                let state = self.dialogs.import_dialogs.ifc_plan.as_ref()?;
                sized_flow(
                    ex,
                    1140,
                    674,
                    |flow| crate::ui::window::ifc_plan::view(state, flow),
                )
            }
            K::DgnImport => {
                let state = self.dialogs.import_dialogs.dgn.as_ref()?;
                sized_flow(ex, 900, 680, |flow| {
                    crate::ui::window::import_dialogs::view_dgn_import(state, flow)
                })
            }
            _ => return None,
        })
    }

    /// A Word document dropped on the drawing: embed or import it.
    #[cfg(not(target_arch = "wasm32"))]
    fn docx_drop_content<'s>(&'s self, ex: iced::Vector) -> Option<Element<'s, Message>> {
        use crate::ui::messages::FileImportMsg;
        let state = self.dialogs.import_dialogs.docx_drop.as_ref()?;
        let name = state.path.file_name()?.to_string_lossy().into_owned();
        let can_import = crate::io::office::soffice().is_some();
        Some(sized_flow(ex, 540, 250, |flow| {
            let mut content = column![
                text(name.clone()).size(17),
                text(crate::tr!("docx-drop", "embed-detail")).size(14),
                text(crate::tr!("docx-drop", "import-detail")).size(14),
            ]
            .spacing(12);
            if !can_import {
                content = content.push(text(crate::tr!("docx-drop", "needs-office")).size(14));
            }
            let actions = row![
                dialog_button(t!("Cancel"), Message::CloseModal, button::secondary),
                button(text(crate::tr!("docx-drop", "import")).size(14))
                    .style(button::secondary)
                    .padding([7, 12])
                    .on_press_maybe(can_import.then_some(Message::FileImport(FileImportMsg::DocxDropImport))),
                dialog_button(
                    crate::tr!("docx-drop", "embed"),
                    Message::FileImport(FileImportMsg::DocxDropEmbed),
                    button::primary,
                ),
            ]
            .spacing(8);
            container(content.push(actions))
                .padding(20)
                .width(flow.width)
                .height(flow.height)
                .into()
        }))
    }

    /// A spreadsheet dropped on the drawing: embed it or make a table.
    #[cfg(not(target_arch = "wasm32"))]
    fn spreadsheet_drop_content<'s>(&'s self, ex: iced::Vector) -> Option<Element<'s, Message>> {
        use crate::ui::messages::FileImportMsg;
        let state = self.dialogs.import_dialogs.spreadsheet_drop.as_ref()?;
        let name = state.path.file_name()?.to_string_lossy().into_owned();
        Some(sized_flow(ex, 540, 230, |flow| {
            let content = column![
                text(name.clone()).size(17),
                text(crate::tr!("spreadsheet-drop", "table-detail")).size(14),
                text(crate::tr!("spreadsheet-drop", "embed-detail")).size(14),
            ]
            .spacing(12);
            let actions = row![
                dialog_button(t!("Cancel"), Message::CloseModal, button::secondary),
                dialog_button(
                    crate::tr!("spreadsheet-drop", "embed"),
                    Message::FileImport(FileImportMsg::SpreadsheetDropEmbed),
                    button::secondary,
                ),
                dialog_button(
                    crate::tr!("spreadsheet-drop", "table"),
                    Message::FileImport(FileImportMsg::SpreadsheetDropTable),
                    button::primary,
                ),
            ]
            .spacing(8);
            container(content.push(actions))
                .padding(20)
                .width(flow.width)
                .height(flow.height)
                .into()
        }))
    }
}
