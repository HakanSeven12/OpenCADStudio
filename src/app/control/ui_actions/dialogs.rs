//! The buttons every dialog has, and the warnings with their own.

use super::*;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::ExternalChangeMsg;
use crate::ui::messages::{BlockEditMsg, RecoveryMsg, SaveWarningMsg, UnsavedDialogMsg};
use crate::ui::window::wblock::WblockMsg;
use crate::ui::window::xref_manager::XrefMsg;
use crate::ui::window::block_definition::BlockDefMsg;

impl OpenCADStudio {
    /// The step of the action `name`, or `None` when it is not one of these.
    pub(super) fn ui_dialogs_action(&mut self, name: &str, req: &Value) -> Result<Option<UiStep>, Value> {
        let msg = match name {
            // With no modal dialog up, the front-most open tool dialog.
            "close_modal" => match (self.active_modal, self.tool_ui.tool_windows.last()) {
                (None, Some(tool)) => Message::ToolWindow(tool.kind, Box::new(Message::CloseModal)),
                _ => Message::CloseModal,
            },
            // The recovery prompt's Recover button; `close_modal` declines.
            "recovery_accept" => Message::Recovery(RecoveryMsg::Attempt),
            // The conversion-loss warning's choices: save with the losses it
            // lists, or drop the held-back save.
            "conversion_loss_save_anyway" => Message::SaveWarning(SaveWarningMsg::ConversionLossProceed),
            "conversion_loss_back" => Message::SaveWarning(SaveWarningMsg::ConversionLossBack),
            // The "changed outside" modal's suggested actions (D6): reload
            // the disk copy, keep the in-memory one and overwrite, save as,
            // or dismiss. Native only — the web build has no such dialog.
            #[cfg(not(target_arch = "wasm32"))]
            "external_change_reload" => Message::ExternalChange(ExternalChangeMsg::Reload),
            #[cfg(not(target_arch = "wasm32"))]
            "external_change_overwrite" => Message::ExternalChange(ExternalChangeMsg::Overwrite),
            #[cfg(not(target_arch = "wasm32"))]
            "external_change_save_as" => Message::ExternalChange(ExternalChangeMsg::SaveAs),
            #[cfg(not(target_arch = "wasm32"))]
            "external_change_cancel" => Message::ExternalChange(ExternalChangeMsg::Cancel),
            "dialog_ok" => self.ui_dialog_ok()?,
            "dialog_answer" => self.ui_dialog_answer(req)?,
            "dialog_page" if self.active_modal == Some(crate::app::ModalKind::InsertAttributes) => {
                Message::InsertAttrDialog(match string(req, "page")? {
                    "next" => crate::ui::window::insert_attr_dialog::InsertAttrMsg::Next,
                    "previous" => crate::ui::window::insert_attr_dialog::InsertAttrMsg::Previous,
                    _ => return Err(failure("invalid_value", "page is next or previous")),
                })
            }
            "dialog_page" => {
                return Err(failure("no_dialog", "The attribute form is not open"));
            }
            // The attribute form's Cancel is the plain decline of the parked
            // placement, so it is the modal closing itself.
            "dialog_cancel" if self.focus_dialog(crate::app::ModalKind::InsertAttributes) => {
                Message::CloseModal
            }
            "dialog_discard" | "dialog_cancel" => self.ui_dialog_decline(name)?,
            "dialog_inspect" => return self.ui_dialog_inspect(req).map(Some),
            _ => return Ok(None),
        };
        Ok(Some(UiStep::Send(Box::new(msg))))
    }

    /// The open dialog's OK button.
    fn ui_dialog_ok(&mut self) -> Result<Message, Value> {
        Ok(match self.active_modal {
            Some(crate::app::ModalKind::Unsaved) => Message::UnsavedDialog(UnsavedDialogMsg::Save),
            Some(crate::app::ModalKind::BlockEditChanges) => Message::BlockEdit(BlockEditMsg::ChangesSave),
            Some(crate::app::ModalKind::WriteBlock) => Message::Wblock(WblockMsg::Apply),
            Some(crate::app::ModalKind::PartsList) => {
                Message::PartsList(crate::ui::window::parts_list::PartsListMsg::Apply)
            }
            Some(crate::app::ModalKind::XrefAttach) => {
                Message::Xref(XrefMsg::Attach(crate::ui::window::xref_attach::XrefAttachMsg::Apply))
            }
            Some(crate::app::ModalKind::BlockDefinition) => Message::BlockDef(BlockDefMsg::Apply),
            Some(crate::app::ModalKind::AttDef) => {
                Message::AttdefDialog(crate::ui::window::attdef_dialog::AttdefDialogMsg::Ok)
            }
            Some(crate::app::ModalKind::AttDefEdit) => {
                Message::AttdefDialog(crate::ui::window::attdef_dialog::AttdefDialogMsg::EditOk)
            }
            Some(crate::app::ModalKind::InsertAttributes) => Message::InsertAttrDialog(
                crate::ui::window::insert_attr_dialog::InsertAttrMsg::Ok,
            ),
            Some(crate::app::ModalKind::SheetSet) => {
                Message::SheetSet(crate::ui::window::sheet_set::SheetSetMsg::Ok)
            }
            Some(crate::app::ModalKind::Field) => {
                Message::FieldDialog(crate::ui::window::field_dialog::FieldDialogMsg::Ok)
            }
            Some(crate::app::ModalKind::AttMan) => {
                Message::AttMan(crate::ui::window::attman_dialog::AttManMsg::Ok)
            }
            // The IFC plan settings' Import button: generates the plan
            // (an XATTACH attaches it). Sent through its window, as the
            // click is, so the background read answers to the window.
            Some(crate::app::ModalKind::IfcPlan) => Message::ToolWindow(
                crate::app::ModalKind::IfcPlan,
                Box::new(Message::ImportDialog(
                    crate::ui::window::import_dialogs::ImportDialogMsg::IfcPlan(
                        crate::ui::window::ifc_plan::IfcPlanMsg::Import,
                    ),
                )),
            ),
            Some(crate::app::ModalKind::Cui) => self.ui_customize_button("dialog_ok")?,
            _ => return Err(failure("no_dialog", "No dialog with an OK button is open")),
        })
    }

    /// One row of the form an attributed insertion answers in a page:
    /// a script has no command line to type the answer into.
    fn ui_dialog_answer(&mut self, req: &Value) -> Result<Message, Value> {
        let tag = string(req, "tag")?;
        let value = string(req, "value")?;
        let rows = match self.active_modal {
            Some(crate::app::ModalKind::InsertAttributes) => match self
                .attribute_dialogs.insert_attr_dialog
                .as_ref()
            {
                Some(form) => &form.rows,
                None => return Err(failure("no_dialog", "The attribute form is not open")),
            },
            _ => return Err(failure("no_dialog", "The attribute form is not open")),
        };
        // A tag names a row outright; only when none does is a tag
        // allowed to stand for the caption a row shows.
        let Some(index) = rows.iter().position(|row| row.tag == tag).or_else(|| {
            rows.iter().position(|row| {
                row.label == tag
                    || crate::ui::window::insert_attr_dialog::caption(&row.label) == tag
            })
        }) else {
            return Err(failure("unknown_tag", "tag is not a row of the open form"));
        };
        Ok(Message::InsertAttrDialog(
            crate::ui::window::insert_attr_dialog::InsertAttrMsg::Value(
                index,
                value.to_string(),
            ),
        ))
    }

    /// The open dialog's Discard or Cancel button.
    fn ui_dialog_decline(&mut self, name: &str) -> Result<Message, Value> {
        Ok(match self.active_modal {
            Some(crate::app::ModalKind::Unsaved) => {
                if name == "dialog_discard" {
                    Message::UnsavedDialog(UnsavedDialogMsg::Discard)
                } else {
                    Message::UnsavedDialog(UnsavedDialogMsg::Cancel)
                }
            }
            Some(crate::app::ModalKind::BlockEditChanges) => {
                if name == "dialog_discard" {
                    Message::BlockEdit(BlockEditMsg::ChangesDiscard)
                } else {
                    Message::BlockEdit(BlockEditMsg::ChangesCancel)
                }
            }
            Some(crate::app::ModalKind::Cui) => self.ui_customize_button(name)?,
            _ => return Err(failure("no_dialog", "No dialog with that button is open")),
        })
    }

    /// A button of the Customize window. A smaller dialog in front of the
    /// window takes the button, as it takes Enter and Esc.
    fn ui_customize_button(&self, name: &str) -> Result<Message, Value> {
        use crate::ui::window::cui_editor::{Dialog, Msg};
        let front = self
            .cui_editor
            .as_ref()
            .and_then(|state| state.dialog.as_ref());
        let msg = match (name, front) {
            ("dialog_ok", None) => Msg::Ok,
            ("dialog_ok", Some(Dialog::ConfirmClose)) => Msg::CloseAnswer(Some(true)),
            ("dialog_ok", Some(Dialog::Manage)) => Msg::ManageOk,
            // `DialogOk` closes the first two without their edit, and does
            // nothing for the last one, which asks for a click.
            (
                "dialog_ok",
                Some(Dialog::ContextMenu(_) | Dialog::Picture(_) | Dialog::PartialChanged(..)),
            ) => {
                return Err(failure(
                    "no_dialog",
                    "The dialog in front of the Customize window has no OK for automation",
                ));
            }
            ("dialog_ok", Some(_)) => Msg::DialogOk,
            // Asks first when there are changes that are not applied; while
            // it asks, it goes back to the window.
            ("dialog_cancel", None | Some(Dialog::ConfirmClose)) => Msg::Cancel,
            ("dialog_cancel", Some(_)) => Msg::Dialog(None),
            (_, None | Some(Dialog::ConfirmClose)) => Msg::CloseAnswer(Some(false)),
            (_, Some(_)) => {
                return Err(failure(
                    "no_dialog",
                    "The dialog in front of the Customize window has no Discard button",
                ));
            }
        };
        // Through its window, as the click is.
        Ok(Message::ToolWindow(
            crate::app::ModalKind::Cui,
            Box::new(Message::Cui(crate::ui::cui::Msg::Editor(Box::new(msg)))),
        ))
    }

    /// Read what an open native dialog shows (#4839): `dialog` names it
    /// as `state` lists it (`modal`, `tool_windows`), else the
    /// front-most one. The answer comes once the window was walked.
    fn ui_dialog_inspect(&mut self, req: &Value) -> Result<UiStep, Value> {
        let open: Vec<crate::app::ModalKind> = self
            .active_modal
            .into_iter()
            .chain(self.tool_ui.tool_windows.iter().rev().map(|t| t.kind))
            .collect();
        let kind = match req["dialog"].as_str() {
            Some(name) => open.into_iter().find(|k| format!("{k:?}").eq_ignore_ascii_case(name)),
            None => open.into_iter().next(),
        };
        let Some(kind) = kind else {
            return Err(failure("no_dialog", "No dialog of that name is open"));
        };
        Ok(UiStep::Done(crate::ui::modal::dialog_inspect(kind).map(move |items| {
            Message::Control(ControlMsg::DialogInspected(
                json!({"dialog":format!("{kind:?}"),"items":items}),
            ))
        })))
    }
}
