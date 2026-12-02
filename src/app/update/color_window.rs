//! How the application handles `ColorWindowMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::ColorWindowMsg;

impl OpenCADStudio {
    pub(super) fn update_color_window(&mut self, msg: ColorWindowMsg) -> Task<Message> {
        match msg {
            ColorWindowMsg::OpenColorWindow(target, color) => {
                if matches!(
                    target,
                    crate::app::ColorPickTarget::GraphicAttributesLine
                        | crate::app::ColorPickTarget::GraphicAttributesSolid
                ) {
                    self.palettes.graphic_attributes.open_menu = None;
                }
                let (current, varies, name) = self.color_picker_current(&target, color);
                let mut picker = crate::ui::color_select::ColorPicker::new(target, current, varies);
                if !matches!(picker.target, crate::app::ColorPickTarget::Interface(_)) {
                    self.read_color_books();
                    let by_layer = self.color_picker_layer_color(&picker.target);
                    let tab = &self.tabs[self.active_tab];
                    picker = picker.with_drawing(
                        crate::ui::color_select::drawing_colors::collect(&tab.scene.session.document),
                        &tab.recent_colors,
                        std::sync::Arc::clone(&self.colors.color_books),
                        name,
                        by_layer,
                    );
                }
                self.colors.color_picker = Some(picker);
                self.modal_frame.modal_offset = iced::Vector::ZERO;
                self.style_dialogs.dsd.open_list = None;
                self.mleader_style_dialog.mls_color_open = None;
                self.table_style_dialog.ts_color_open = None;
                self.ribbon.close_dropdown();

                let i = self.active_tab;
                self.tabs[i].properties.color_picker_open = false;
                self.tabs[i].properties.open_color_field = None;
                self.tabs[i].layers.color_picker_row = None;

                Task::none()
            }
            ColorWindowMsg::CloseColorPicker => {
                self.colors.color_picker = None;
                Task::none()
            }
            ColorWindowMsg::ColorWindowPick(color, name) => {
                // Interface colours are not drawing colours: keep them out of
                // the recent list.
                if !matches!(
                    self.colors.color_picker.as_ref().map(|picker| &picker.target),
                    Some(crate::app::ColorPickTarget::Interface(_))
                ) {
                    self.note_recent_color(color);
                }
                self.on_color_window_pick(color, name)
            }
            ColorWindowMsg::ColorBookLoaded(Ok(book)) => {
                // A book loaded again replaces the earlier copy.
                let index = crate::ui::color_select::book::add_or_replace(
                    std::sync::Arc::make_mut(&mut self.colors.color_books),
                    book,
                );
                if let Some(picker) = self.colors.color_picker.as_mut() {
                    picker.show_book(std::sync::Arc::clone(&self.colors.color_books), index);
                }
                Task::none()
            }
            ColorWindowMsg::ColorBookLoaded(Err(error)) => {
                if let Some(picker) = self.colors.color_picker.as_mut().filter(|_| error != "Cancelled") {
                    picker.set_status(error);
                }
                Task::none()
            }
        }
    }
}
