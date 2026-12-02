//! How the application handles `AttrMsg`, the messages of `crate::ui::window::attribute_editor`.

use super::*;
use crate::ui::window::attribute_editor::AttrMsg;
use crate::ui::messages::ColorWindowMsg;

impl OpenCADStudio {
    pub(super) fn update_attr(&mut self, msg: AttrMsg) -> Task<Message> {
        match msg {
            AttrMsg::EditorOpen(handle) => {
                self.open_attribute_editor(handle);
                Task::none()
            }
            AttrMsg::EditorTab(t) => {
                self.attribute_editor.attr_editor_tab = t;
                Task::none()
            }
            AttrMsg::EditorSelect(idx) => {
                if idx < self.attribute_editor.attr_editor_rows.len() {
                    self.attribute_editor.attr_editor_selected = idx;
                }
                Task::none()
            }
            AttrMsg::EditorInput { idx, value } => {
                if let Some(r) = self.attribute_editor.attr_editor_rows.get_mut(idx) {
                    r.value = value;
                    // Retyping a picked field drops it.
                    if r.field.take().is_some() {
                        r.field_changed = false;
                    }
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorTextStyle(s) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.text_style = s;
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorJustify(label) => {
                if let Some((h, v)) =
                    crate::ui::window::attribute_editor::justify_from_label(&label)
                {
                    if let Some(r) = self.attr_row_selected_mut() {
                        r.h_align = h;
                        r.v_align = v;
                    }
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorHeight(s) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.height = s;
                }
                self.attribute_editor.attr_editor_editing =
                    Some(crate::ui::window::attribute_editor::AttrField::Height);
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorRotation(s) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.rotation = s;
                }
                self.attribute_editor.attr_editor_editing =
                    Some(crate::ui::window::attribute_editor::AttrField::Rotation);
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorWidth(s) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.width_factor = s;
                }
                self.attribute_editor.attr_editor_editing =
                    Some(crate::ui::window::attribute_editor::AttrField::Width);
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorOblique(s) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.oblique = s;
                }
                self.attribute_editor.attr_editor_editing =
                    Some(crate::ui::window::attribute_editor::AttrField::Oblique);
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorBackwards(b) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.backwards = b;
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorUpsideDown(b) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.upside_down = b;
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorLayer(s) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.layer = s;
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorLinetype(s) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.linetype = if s == "ByLayer" { String::new() } else { s };
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorColor(label) => {
                if label == crate::ui::window::attribute_editor::SELECT_COLOR {
                    let current = self
                        .attribute_editor.attr_editor_rows
                        .get(self.attribute_editor.attr_editor_selected)
                        .map(|r| r.color)
                        .unwrap_or(document::types::Color::ByLayer);
                    return self.update(Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
                        crate::app::ColorPickTarget::AttrEditor,
                        current,
                    )));
                }
                if let Some(c) = crate::ui::window::attribute_editor::color_from_label(&label) {
                    if let Some(r) = self.attr_row_selected_mut() {
                        r.color = c;
                    }
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorLineweight(lw) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.line_weight = lw;
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorApply
            | AttrMsg::EditorOk
            | AttrMsg::EditorCancel
            | AttrMsg::EditorHelp
            | AttrMsg::EditorSelectBlock
            | AttrMsg::EditorAnswer(_)
            | AttrMsg::EditorDismissError
            | AttrMsg::EditorEditValue
            | AttrMsg::EditorInsertField
            | AttrMsg::EditorBoundary(_)
            | AttrMsg::EditorAnnotative(_)
            | AttrMsg::EditorColorValue(_) => self.on_attr_editor_msg(Message::Attr(msg)),
        }
    }
}
