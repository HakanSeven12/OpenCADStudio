//! How the application handles `RibbonMsg`, the messages of `crate::ui::ribbon`.

use super::*;
use crate::ui::window::layer_state_manager::LayerStateMsg;
use crate::ui::ribbon::RibbonMsg;

impl OpenCADStudio {
    pub(super) fn update_ribbon(&mut self, msg: RibbonMsg) -> Task<Message> {
        match msg {
            RibbonMsg::SelectTab(idx) => {
                if self.ribbon.click_tab(idx, iced::time::Instant::now()) {
                    self.save_config();
                }
                Task::none()
            }
            RibbonMsg::Wheel(delta) => {
                self.ribbon.on_wheel(delta, iced::time::Instant::now());
                Task::none()
            }
            RibbonMsg::Refit => {
                self.ribbon.refit();
                Task::none()
            }
            RibbonMsg::Tick => {
                self.ribbon.tick(iced::time::Instant::now());
                Task::none()
            }
            RibbonMsg::FloatPanel {
                module,
                title,
                x,
                y,
            } => {
                if self.ribbon.float_panel(module, &title, x, y) {
                    self.save_config();
                }
                Task::none()
            }
            RibbonMsg::ReorderPanels { module, titles } => {
                self.ribbon.reorder_panels(module, &titles);
                self.save_config();
                Task::none()
            }
            RibbonMsg::ToolClick { tool_id, event } => {
                // A tool clicked in a minimized ribbon's popup closes it.
                self.ribbon.close_popup();
                let sweep = self.sync_active_field_if_any();
                Task::batch(vec![sweep, self.on_ribbon_tool_click(tool_id, event)])
            }
            RibbonMsg::LayerStateRestore(name) => {
                self.ribbon.close_dropdown();
                self.layer_manager.layer_state_selected = Some(name);
                self.update(Message::LayerState(LayerStateMsg::ManagerRestore))
            }
            RibbonMsg::TextFind(value) => {
                self.ribbon.text_find = value;
                Task::none()
            }
            RibbonMsg::TextFindSubmit => {
                let search = self.ribbon.text_find.trim().to_string();
                if search.is_empty() {
                    return Task::none();
                }
                self.find_text_from_ribbon(search)
            }
            RibbonMsg::TextHeight(value) => {
                self.ribbon.text_height = value;
                self.ribbon.text_height_editing = true;
                Task::none()
            }
            RibbonMsg::TextHeightSubmit => {
                self.ribbon.text_height_editing = false;
                let i = self.active_tab;
                let typed = self.ribbon.text_height.trim().replace(',', ".");
                match typed.parse::<f64>() {
                    Ok(height) if height.is_finite() && height > 0.0 => {
                        if (self.tabs[i].scene.session.document.header.text_height - height).abs() > 1e-12 {
                            self.tabs[i].scene.session.document.header.text_height = height;
                            self.tabs[i].dirty = true;
                        }
                    }
                    _ => self
                        .command_line
                        .push_rejection(crate::t!("Cannot set TEXTSIZE to that value.").as_ref()),
                }
                self.sync_frame_dropdown();
                Task::none()
            }
            RibbonMsg::TextHeightFocus => iced::widget::operation::focus(
                iced::widget::Id::new(crate::ui::ribbon::widgets::TEXT_HEIGHT_ID),
            ),
            RibbonMsg::DimLayer(layer) => {
                self.ribbon.close_dropdown();
                let value = if layer.is_empty() {
                    ".".to_string()
                } else {
                    layer
                };
                self.dispatch_command(&format!("DIMLAYER {value}"))
            }
            RibbonMsg::MLeaderLayer(layer) => {
                self.ribbon.close_dropdown();
                let value = if layer.is_empty() {
                    ".".to_string()
                } else {
                    layer
                };
                self.dispatch_command(&format!("MLEADERLAYER {value}"))
            }
            RibbonMsg::CenterLayer(layer) => {
                self.ribbon.close_dropdown();
                let value = if layer.is_empty() {
                    ".".to_string()
                } else {
                    layer
                };
                self.dispatch_command(&format!("CENTERLAYER {value}"))
            }
            RibbonMsg::TextLayer(layer) => {
                self.ribbon.close_dropdown();
                let value = if layer.is_empty() {
                    ".".to_string()
                } else {
                    layer
                };
                self.dispatch_command(&format!("TEXTLAYER {value}"))
            }
            RibbonMsg::LayerChanged(layer) => self.on_ribbon_layer_changed(layer),
            RibbonMsg::ColorChanged(color) => self.on_ribbon_color_changed(color),
            RibbonMsg::LayerColorChanged { layer, color } => {
                self.set_ribbon_layer_color(&layer, color, None)
            }
            RibbonMsg::ColorPaletteToggle => {
                self.ribbon.prop_color_palette_open ^= true;
                Task::none()
            }
            RibbonMsg::LinetypeChanged(lt) => self.on_ribbon_linetype_changed(lt),
            RibbonMsg::LineweightChanged(lw) => self.on_ribbon_lineweight_changed(lw),
            RibbonMsg::StyleChanged { key, name } => self.on_ribbon_style_changed(key, name),
            RibbonMsg::CustomizeOpen => {
                let selected = (!self.ribbon.custom_panels().is_empty()).then_some(0);
                self.menus.ribbon_customize = Some(crate::ui::window::ribbon_customize::State {
                    selected,
                    ..Default::default()
                });
                self.active_modal = Some(crate::app::ModalKind::RibbonCustomize);
                Task::none()
            }
            RibbonMsg::VisibleChanged(shown) => {
                self.prefs.ribbon_closed = !shown;
                self.persist_settings_if_changed();
                Task::none()
            }
            RibbonMsg::CenteredChanged(centered) => {
                self.ribbon.set_centered(centered);
                self.save_config();
                Task::none()
            }
            RibbonMsg::WheelTabsChanged(on) => {
                self.ribbon.set_wheel_switches_tabs(on);
                self.save_config();
                Task::none()
            }
            RibbonMsg::LayerFilterChanged(f) => {
                self.ribbon.layer_filter = f;
                Task::none()
            }
            RibbonMsg::KeyTip(input) => self.on_keytip(input),
        }
    }
}
