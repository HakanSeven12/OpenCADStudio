//! How the application handles `TableStyleMsg`, the messages of `crate::ui::style::tablestyle`.

use super::*;
use crate::ui::style::tablestyle::TableStyleMsg;

impl OpenCADStudio {
    pub(super) fn update_table_style(&mut self, msg: TableStyleMsg) -> Task<Message> {
        match msg {
            TableStyleMsg::DialogOpen => {
                use document::objects::ObjectType;
                let i = self.active_tab;
                // The dialog opens on the current style.
                let document = &self.tabs[i].scene.session.document;
                let current = &document.header.current_table_style_name;
                let names: Vec<&String> = document
                    .objects
                    .values()
                    .filter_map(|o| match o {
                        ObjectType::TableStyle(s) => Some(&s.name),
                        _ => None,
                    })
                    .collect();
                self.table_style_manager.tablestyle_selected = names
                    .iter()
                    .find(|name| name.eq_ignore_ascii_case(current))
                    .or(names.first())
                    .map_or_else(|| "Standard".to_string(), |name| (*name).clone());
                self.table_style_manager.tablestyle_parent_table = false;
                self.table_style_dialog.ts_cards = Default::default();
                self.load_tablestyle_bufs(i);
                self.active_modal = Some(super::super::ModalKind::TableStyle);
                self.style_stage_begin();
                Task::none()
            }
            TableStyleMsg::ListInUse(on) => {
                self.table_style_manager.tablestyle_in_use_only = on;
                Task::none()
            }
            TableStyleMsg::DialogClose => {
                self.close_active_modal();
                Task::none()
            }
            TableStyleMsg::DialogSelect(name) => {
                self.stage_tablestyle_bufs();
                self.table_style_dialog.ts_cards = Default::default();
                self.table_style_manager.tablestyle_selected = name;
                let i = self.active_tab;
                self.load_tablestyle_bufs(i);
                Task::none()
            }
            TableStyleMsg::DialogTab(tab) => {
                self.table_style_manager.tablestyle_tab = tab;
                Task::none()
            }
            TableStyleMsg::DialogCompare(name) => {
                self.table_style_manager.tablestyle_compare = name;
                Task::none()
            }
            TableStyleMsg::Edit { field, value } => {
                if field == "description" {
                    self.table_style_dialog.ts_description = value;
                    // Written at once like the other fields: picking another
                    // cell style reloads the buffers from the style.
                    self.stage_tablestyle_bufs();
                }
                Task::none()
            }
            TableStyleMsg::Apply => {
                self.stage_tablestyle_bufs();
                self.style_stage_commit();
                Task::none()
            }
            TableStyleMsg::SetFlow(value) => {
                use document::objects::TableFlowDirection;
                let i = self.active_tab;
                if let Some(s) = self.tablestyle_mut(i) {
                    s.flow_direction = match value.as_str() {
                        "Up" => TableFlowDirection::Up,
                        _ => TableFlowDirection::Down,
                    };
                    s.sync_rows_from_cell_styles();
                }
                self.drop_table_style_pictures(i);
                Task::none()
            }
            TableStyleMsg::CellSelect(name) => {
                self.table_style_dialog.ts_cell = name;
                self.table_style_dialog.ts_color_open = None;
                let i = self.active_tab;
                self.load_tablestyle_bufs(i);
                Task::none()
            }
            TableStyleMsg::CellEdit { field, value } => {
                self.table_style_dialog.ts_color_open = None;
                self.on_table_cell_style_edit(field, value)
            }
            TableStyleMsg::TemplatePick => self.on_table_style_template_pick(),
            TableStyleMsg::TemplateRemove => self.on_table_style_template_remove(),
            TableStyleMsg::Toggle(field) => {
                use document::objects::ObjectType;
                let i = self.active_tab;
                let name = self.table_style_manager.tablestyle_selected.clone();
                for obj in self.tabs[i].scene.session.document.objects.values_mut() {
                    if let ObjectType::TableStyle(s) = obj {
                        if s.name == name {
                            match field {
                                "title_sup" => s.title_suppressed = !s.title_suppressed,
                                "header_sup" => s.header_suppressed = !s.header_suppressed,
                                _ => {}
                            }
                        }
                    }
                }
                Task::none()
            }
            TableStyleMsg::ToggleAnnotative => {
                use document::objects::ObjectType;
                let i = self.active_tab;
                let name = self.table_style_manager.tablestyle_selected.clone();
                for obj in self.tabs[i].scene.session.document.objects.values_mut() {
                    if let ObjectType::TableStyle(s) = obj {
                        if s.name == name {
                            s.annotative = !s.annotative;
                        }
                    }
                }
                Task::none()
            }
            TableStyleMsg::DialogNew => self.style_new(crate::app::StyleKind::Table),
            TableStyleMsg::DialogCopy => self.style_copy(crate::app::StyleKind::Table),
            TableStyleMsg::DialogDelete => {
                self.style_delete(crate::app::StyleKind::Table);
                Task::none()
            }
            TableStyleMsg::DialogSetCurrent => {
                // Staged: persists on Apply. The header field is the round-trip
                // source of truth ($CTABLESTYLE); the ribbon mirrors it.
                let i = self.active_tab;
                let name = self.table_style_manager.tablestyle_selected.clone();
                if self
                    .style_names(crate::app::StyleKind::Table)
                    .contains(&name)
                {
                    self.tabs[i].scene.session.document.header.current_table_style_name = name.clone();
                    self.ribbon.active_table_style = name.clone();
                    self.command_line
                        .push_output(crate::tf!("Current table style: {name}").as_ref());
                }
                Task::none()
            }
        }
    }
}
