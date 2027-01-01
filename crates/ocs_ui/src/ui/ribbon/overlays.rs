//! The lists that open under the ribbon: dropdowns, combos and popovers.

use super::*;
use iced::widget::column;

/// What the ribbon's dropdowns show of the program and the drawing.
#[derive(Clone, Copy, Default)]
pub struct DropdownData<'a> {
    pub undo_labels: &'a [String],
    pub redo_labels: &'a [String],
    /// The window's size.
    pub win: (f32, f32),
    /// The Start tab is on show.
    pub is_start: bool,
    pub recent_colors: &'a [AcadColor],
    pub recent_files: &'a [std::path::PathBuf],
    /// How many of the recent files, from the first, are pinned.
    pub recent_pinned: usize,
    /// The open drawings: tab index, name and whether it is the current one.
    pub drawings: &'a [(usize, String, bool)],
}

/// Full-screen backdrop for an open ribbon dropdown: closes the dropdown when
/// the user clicks outside the panel. (Cursor motion leaking to the viewport
/// beneath is blocked in `on_viewport_move`, not here — iced 0.14's mouse_area
/// can only capture button presses, never CursorMoved. #227.)
pub(super) fn dropdown_backdrop<'a>(positioned: Element<'a, Message>) -> Element<'a, Message> {
    mouse_area(positioned)
        .on_press(Message::Panels(PanelsMsg::CloseRibbonDropdown))
        .into()
}

/// Position a ribbon dropdown `panel` in a full-window container just below its
/// widget, growing left or right per `align_right` (see [`Ribbon::dd_anchor`]).
pub(super) fn position_ribbon_dropdown<'a>(
    panel: Element<'a, Message>,
    align_right: bool,
    h_pad: f32,
    top: f32,
) -> Element<'a, Message> {
    let pad = Padding {
        top,
        bottom: 0.0,
        left: if align_right { 0.0 } else { h_pad },
        right: if align_right { h_pad } else { 0.0 },
    };
    let c = container(panel)
        .align_top(Fill)
        .width(Fill)
        .height(Fill)
        .padding(pad);
    let c = if align_right {
        c.align_right(Fill)
    } else {
        c.align_left(Fill)
    };
    c.into()
}

impl Ribbon {
    /// Place `panel` (`w` wide) under dropdown `id`, closing on a click
    /// outside it.
    pub fn place_dropdown<'a>(
        &self,
        id: &str,
        panel: Element<'a, Message>,
        w: f32,
        win_w: f32,
    ) -> Element<'a, Message> {
        let (align_right, h_pad, top) = self.dd_anchor(id, w, win_w);
        dropdown_backdrop(position_ribbon_dropdown(panel, align_right, h_pad, top))
    }

    /// A popover `panel` hanging under the button `id`, its right edge
    /// lined up with the button's; without the button (no title bar of the
    /// app's own), under the search box. A press outside it closes it.
    pub fn place_popover<'a>(
        &self,
        id: &str,
        panel: Element<'a, Message>,
        win_w: f32,
    ) -> Element<'a, Message> {
        let bounds = crate::ui::wrap_bar::dropdown_bounds(id)
            .or_else(|| crate::ui::wrap_bar::dropdown_bounds(TAB_ROW_SEARCH_ID));
        let (right, top) = match bounds {
            Some(b) => ((win_w - (b.x + b.width)).max(0.0), b.y + b.height),
            None => (0.0, self.tab_bar_height()),
        };
        dropdown_backdrop(position_ribbon_dropdown(panel, true, right, top))
    }

    pub fn dropdown_overlay(
        &self,
        data: DropdownData<'_>,
    ) -> Option<Element<'_, Message>> {
        let open_id = self.open_dropdown.as_deref()?;
        let overlay = |id: &str| self.overlay_for(id, data);
        let base = overlay(open_id)?;
        // A list opened inside the slide-out shows over it.
        match self.slide_list.as_deref().and_then(overlay) {
            Some(list) => Some(
                iced::widget::stack([base, list])
                    .width(iced::Fill)
                    .height(iced::Fill)
                    .into(),
            ),
            None => Some(base),
        }
    }

    /// The overlay of dropdown `open_id`.
    fn overlay_for(
        &self,
        open_id: &str,
        data: DropdownData<'_>,
    ) -> Option<Element<'_, Message>> {
        let DropdownData {
            undo_labels,
            redo_labels,
            win,
            is_start,
            recent_colors,
            recent_files,
            recent_pinned,
            drawings,
        } = data;
        if open_id == APP_MENU_ID {
            return Some(self.app_menu(recent_files, recent_pinned, win));
        }
        if let Some(menu) = self.qat_overlay(open_id, win, is_start, drawings) {
            return Some(menu);
        }
        // The minimize button belongs to the tab row, which the Start tab
        // keeps; the tools' dropdowns need a drawing.
        if open_id == minimize::MINIMIZE_MENU_ID {
            return Some(self.minimize_menu(win));
        }
        if is_start {
            return None;
        }

        if self.owns_dropdown(open_id) {
            return Some(draw_panel::overlay(self, open_id, win));
        }
        if let Some(overlay) = self.user_slide_overlay(open_id, win) {
            return Some(overlay);
        }

        let history = widgets::history_base(open_id);
        if history == UNDO_HISTORY_ID || history == REDO_HISTORY_ID {
            let is_undo = history == UNDO_HISTORY_ID;
            let labels = if is_undo { undo_labels } else { redo_labels };
            return self.history_overlay(open_id, is_undo, labels, win);
        }

        // A list on the Quick Access Toolbar opens its ribbon list's
        // dropdown, under itself.
        let list = qat::list_source(open_id).unwrap_or(open_id);

        if list == LAYER_COMBO_ID {
            return self.layer_combo_overlay(open_id, win);
        }
        if let Some(target) = open_id.strip_prefix("LAYER_COLOR:") {
            let (anchor, layer_name) = target
                .split_once(':')
                .unwrap_or((target, self.active_layer.as_str()));
            let layer = self.layer_infos.iter().find(|l| l.name == layer_name)?;
            let color = layer.stored_color;
            let panel = color_dropdown::layer_color_dropdown_panel(
                color,
                recent_colors,
                layer.name.clone(),
            );
            let (right, pad, top) = self.dd_anchor(anchor, color_dropdown::PANEL_W, win.0);
            return Some(dropdown_backdrop(position_ribbon_dropdown(
                panel, right, pad, top,
            )));
        }

        if list == widgets::DIM_LAYER_COMBO {
            return Some(self.annotation_layer_overlay(
                open_id,
                &self.dim_layer,
                |v0| Message::Ribbon(RibbonMsg::DimLayer(v0)),
                win,
            ));
        }
        if list == widgets::TEXT_LAYER_COMBO {
            return Some(self.annotation_layer_overlay(
                open_id,
                &self.text_layer,
                |v0| Message::Ribbon(RibbonMsg::TextLayer(v0)),
                win,
            ));
        }
        if list == widgets::CENTER_LAYER_COMBO {
            return Some(self.annotation_layer_overlay(
                open_id,
                &self.center_layer,
                |v0| Message::Ribbon(RibbonMsg::CenterLayer(v0)),
                win,
            ));
        }
        if list == widgets::MLEADER_LAYER_COMBO {
            return Some(self.annotation_layer_overlay(
                open_id,
                &self.mleader_layer,
                |v0| Message::Ribbon(RibbonMsg::MLeaderLayer(v0)),
                win,
            ));
        }

        if list == PROP_COLOR_ID {
            return self.prop_color_overlay(open_id, win, recent_colors);
        }
        if list == PROP_LINETYPE_ID {
            return self.prop_linetype_overlay(open_id, win);
        }
        if list == PROP_LW_ID {
            return self.prop_lw_overlay(open_id, win);
        }

        // Style combo dropdowns (annotate tab) float as overlays so the list
        // isn't clipped by the fixed ribbon-row height, the way the Draw-tab
        // dropdowns already are. (#153)
        if let Some(ov) = self.style_combo_overlay(list, open_id, win) {
            return Some(ov);
        }

        self.tool_dropdown_list(open_id, win)
    }

    /// The undo or redo history list under its split button: a press on a
    /// row undoes or redoes every step down to it.
    fn history_overlay(
        &self,
        open_id: &str,
        is_undo: bool,
        labels: &[String],
        win: (f32, f32),
    ) -> Option<Element<'_, Message>> {
        if labels.is_empty() {
            return None;
        }

        use crate::ui::dropdown_list::{DropdownList, DropdownRow};
        let rows: Vec<DropdownRow<Message>> = labels
            .iter()
            .enumerate()
            .map(|(idx, label)| {
                let step = idx + 1;
                let msg = if is_undo {
                    Message::History(HistoryMsg::UndoMany(step))
                } else {
                    Message::History(HistoryMsg::RedoMany(step))
                };
                let btn = button(text(label.clone()).size(ui_text::UI))
                    .on_press(msg.clone())
                    .style(crate::ui::kit::dropdown_row_style)
                    .width(Fill)
                    .padding([5, 10]);
                DropdownRow::item(btn, label.clone(), msg)
            })
            .collect();

        let list = DropdownList::new(rows)
            .selected(Some(0))
            .on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
        let panel = container(list)
            .style(crate::ui::kit::menu::frame_style)
            .width(Length::Fixed(170.0));

        let (align_right, h_pad, top) = self.dd_anchor(open_id, 170.0, win.0);
        let positioned = position_ribbon_dropdown(panel.into(), align_right, h_pad, top);

        Some(dropdown_backdrop(positioned))
    }

    /// Remember where the list of split button `id` draws its lines.
    pub(super) fn keep_breaks(&self, id: &'static str, breaks: &[usize]) {
        let mut kept = self.list_breaks.borrow_mut();
        if breaks.is_empty() {
            kept.remove(id);
        } else {
            kept.insert(id, breaks.to_vec());
        }
    }

    /// The items the list of split button `id` draws a line above.
    pub(super) fn breaks_of(&self, id: &str) -> Vec<usize> {
        self.list_breaks
            .borrow()
            .get(id)
            .cloned()
            .unwrap_or_default()
    }

    /// The list of the tool dropdown `open_id` of the tab on show or of a
    /// floating panel, under it.
    pub(super) fn tool_dropdown_list(
        &self,
        open_id: &str,
        win: (f32, f32),
    ) -> Option<Element<'_, Message>> {
        // The tab's panels, and the floating ones, whose dropdowns open from
        // any tab.
        let floating = self.floating_groups();
        let tools = self
            .groups_for(self.active)
            .chain(floating.iter().map(|(_, group, _)| *group))
            .flat_map(|group| &group.tools)
            .chain(self.slide_out_lists());
        let mut items_list: Option<Vec<(&'static str, &'static str, IconKind)>> = None;
        let mut dd_default = "";
        let mut dd_id: &'static str = "";

        for item in tools {
            let (id, items, default) = match item {
                RibbonItem::Dropdown {
                    id, items, default, ..
                }
                | RibbonItem::LabeledDropdown {
                    id, items, default, ..
                }
                | RibbonItem::LargeDropdown {
                    id, items, default, ..
                }
                | RibbonItem::MediumDropdown {
                    id, items, default, ..
                } => (*id, items, *default),
                _ => continue,
            };
            if id == open_id {
                items_list = Some(items.clone());
                dd_default = default;
                dd_id = id;
                break;
            }
        }
        let items = items_list?;
        // A list whose face does not follow the choice lights no item.
        let last_cmd = match dd_default {
            "" => "",
            _ if self.no_follow.borrow().contains(dd_id) => "",
            _ => self.last_cmd.get(dd_id).copied().unwrap_or(dd_default),
        };

        let (panel, panel_w) =
            dropdown_list(dd_id, &items, &self.breaks_of(dd_id), last_cmd, |cmd| {
                Message::DropdownSelectItem {
                    dropdown_id: dd_id,
                    cmd,
                }
            });
        let (align_right, h_pad, top) = self.dd_anchor(open_id, panel_w, win.0);
        Some(dropdown_backdrop(position_ribbon_dropdown(
            panel,
            align_right,
            h_pad,
            top,
        )))
    }

    /// The colour of the DIMLAYER layer, `None` for Use Current.
    pub(super) fn dim_layer_color(&self) -> Option<iced::Color> {
        self.layer_color(&self.dim_layer)
    }

    /// The colour of the CENTERLAYER layer, `None` for Use Current.
    pub(super) fn center_layer_color(&self) -> Option<iced::Color> {
        self.layer_color(&self.center_layer)
    }

    /// The colour of layer `name`, `None` for Use Current (empty).
    pub(super) fn layer_color(&self, name: &str) -> Option<iced::Color> {
        if name.is_empty() {
            return None;
        }
        self.layer_infos
            .iter()
            .find(|info| info.name.eq_ignore_ascii_case(name))
            .map(|info| info.color)
    }

    /// An Annotate layer list (`id`, Dimensions or Leaders): Use Current,
    /// then the drawing's layers; a pick sends `pick`.
    fn annotation_layer_overlay(
        &self,
        id: &str,
        current: &str,
        pick: fn(String) -> Message,
        win: (f32, f32),
    ) -> Element<'_, Message> {
        use crate::ui::dropdown_list::{DropdownList, DropdownRow};
        const W: f32 = 220.0;
        let current = current.to_string();
        let entry = |value: String, label: String, color: Option<iced::Color>| {
            let on = value.eq_ignore_ascii_case(&current);
            let swatch: Element<'_, Message> = match color {
                Some(color) => container(text(""))
                    .width(10)
                    .height(10)
                    .style(move |_: &Theme| container::Style {
                        background: Some(color.into()),
                        border: Border {
                            color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.5),
                            width: crate::ui::icons::hairline(),
                            radius: 2.0.into(),
                        },
                        ..Default::default()
                    })
                    .into(),
                None => iced::widget::Space::new().width(10).height(10).into(),
            };
            let msg = pick(value);
            let item: Element<'_, Message> = button(
                row![
                    crate::ui::icons::themed_check_cell(on),
                    swatch,
                    crate::ui::kit::one_line_middle(text(label.clone())).size(ui_text::UI)
                ]
                .spacing(6)
                .align_y(iced::Center),
            )
            .on_press(msg.clone())
            .style(crate::ui::kit::dropdown_row_style)
            .width(Fill)
            .padding([3, 8])
            .into();
            (on, DropdownRow::item(item, label, msg))
        };
        let mut initial_selected: Option<usize> = None;
        let mut rows: Vec<DropdownRow<'_, Message>> =
            Vec::with_capacity(self.layer_infos.len() + 1);
        let (on_cur, first_row) = entry(String::new(), t!("Use Current").into_owned(), None);
        if on_cur {
            initial_selected = Some(0);
        }
        rows.push(first_row);
        for info in &self.layer_infos {
            let (on, row) = entry(info.name.clone(), info.name.clone(), Some(info.color));
            if on && initial_selected.is_none() {
                initial_selected = Some(rows.len());
            }
            rows.push(row);
        }
        let list_height = ((self.layer_infos.len() + 1) as f32 * 24.0).min(260.0);
        let list =
            DropdownList::with_options(rows, Length::Fixed(list_height), Length::Fill, 1.0, 0.0)
                .selected(initial_selected)
                .on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
        let panel = container(list)
            .style(crate::ui::kit::menu::frame_style)
            .padding(2)
            .width(Length::Fixed(W));
        let (align_right, h_pad, top) = self.dd_anchor(id, W, win.0);
        dropdown_backdrop(position_ribbon_dropdown(
            panel.into(),
            align_right,
            h_pad,
            top,
        ))
    }

    /// A row of the layer list `id`: the state buttons, the name and the tick.
    fn layer_row<'a>(&'a self, id: &str, info: &'a LayerInfo) -> Element<'a, Message> {
        // Each layer icon is its own button so state toggles and colour edits
        // do not bubble up to the row's make-active handler (#133).
        let icon_btn = |bytes: &'static [u8], msg: Message| -> Element<'_, Message> {
            button(crate::ui::icons::tool(bytes, SMALL_ICON))
                .on_press(msg)
                .style(crate::ui::kit::dropdown_row_style)
                .padding([2, 4])
                .into()
        };
        let lc = info.color;
        let lv = info.visible;
        let lf = info.frozen;
        let ll = info.locked;

        let swatch = container(text(""))
            .style(move |theme: &Theme| container::Style {
                background: Some(Background::Color(lc)),
                border: Border {
                    color: chrome::border(theme),
                    width: crate::ui::icons::hairline(),
                    radius: 1.0.into(),
                },
                ..Default::default()
            })
            .width(12)
            .height(12);
        let color = button(container(swatch).center(Length::Fixed(SMALL_ICON)))
            .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(format!(
                "LAYER_COLOR:{id}:{}",
                info.name
            ))))
            .style(crate::ui::kit::dropdown_row_style)
            .padding([2, 4]);

        let vis = icon_btn(
            crate::ui::icons::layer_visible(lv),
            Message::Layer(LayerMsg::ToggleVisible(info.name.clone())),
        );
        let freeze = icon_btn(
            crate::ui::icons::layer_freeze(lf),
            Message::Layer(LayerMsg::ToggleFreeze(info.name.clone())),
        );
        let lock = icon_btn(
            crate::ui::icons::layer_lock(ll),
            Message::Layer(LayerMsg::ToggleLock(info.name.clone())),
        );
        // Freeze in the current viewport only (#1466).
        let vp_freeze = info.vp_frozen.map(|(column, frozen)| {
            icon_btn(
                crate::ui::icons::layer_vp_freeze(frozen),
                Message::Layer(LayerMsg::ToggleVpFreeze(info.name.clone(), column)),
            )
        });
        // The tick marks the drawing's current layer; the list opens on
        // the displayed one (the selection's layer).
        let checkmark: Element<'_, Message> =
            crate::ui::icons::themed_check_cell(info.name == self.current_layer);
        let label = crate::ui::kit::one_line_middle(text(&info.name)).size(ui_text::UI);

        // The label area selects the layer as active; the
        // icon buttons above handle their own toggles.
        let select = button(label)
            .on_press(Message::Ribbon(RibbonMsg::LayerChanged(info.name.clone())))
            .style(crate::ui::kit::dropdown_row_style)
            .width(Fill)
            .padding([4, 4]);

        container(
            // The tick sits after the name, so the state icons line up
            // with the closed combo's (#5080).
            row![
                row![vis, freeze].push(vp_freeze).push(lock).push(color).align_y(iced::Center),
                select,
                checkmark
            ]
            .spacing(5)
            .align_y(iced::Center),
        )
        .padding([0, 4])
        .height(LAYER_ROW_HEIGHT)
        .align_y(iced::Center)
        .into()
    }

    /// The layer list under the layer combo `id` (the ribbon's or the Quick
    /// Access Toolbar's).
    pub(super) fn layer_combo_overlay(&self, id: &str, win: (f32, f32)) -> Option<Element<'_, Message>> {
        use crate::ui::dropdown_list::{DropdownList, RowWindow};
        let filtered = !self.layer_filter.is_empty();
        let count = if filtered {
            self.layer_matches.len()
        } else {
            self.layer_infos.len()
        };
        let info_at = move |idx: usize| {
            let source = if filtered {
                self.layer_matches[idx]
            } else {
                idx
            };
            &self.layer_infos[source]
        };
        let row = |idx| {
            let info = info_at(idx);
            (info.name.as_str(), self.layer_row(id, info))
        };

        // Preserve the full scroll extent, including rows outside the visible window.
        let list_h = (count.max(1) as f32 * LAYER_ROW_HEIGHT).min(LAYER_LIST_HEIGHT);
        // Search box (#343): filters the list live as the user types.
        // ArrowUp / ArrowDown move the highlight through matches; Enter picks
        // the highlighted layer (defaulting to the first match when filtering).
        let search = iced::widget::text_input(t!("Search layers…").as_ref(), &self.layer_filter)
            .id(iced::widget::Id::new(widgets::LAYER_SEARCH_ID))
            .on_input(|v0| Message::Ribbon(RibbonMsg::LayerFilterChanged(v0)))
            .size(ui_text::UI)
            .padding([4, 6]);
        let list = DropdownList::windowed(
            RowWindow {
                count,
                row_height: LAYER_ROW_HEIGHT,
                height: list_h,
                offset: self.layer_list_offset,
            },
            &self.layer_filter,
            row,
            move |idx| Message::Ribbon(RibbonMsg::LayerChanged(info_at(idx).name.clone())),
            |offset| Message::Ribbon(RibbonMsg::LayerListScrolled(offset)),
        )
        .selected(self.layer_initial_row)
        .on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
        // Saved layer states restore with one click, as the manager's
        // Restore does.
        let states = column(self.layer_states.iter().map(|name| {
            button(crate::ui::kit::one_line_middle(text(name)).size(ui_text::UI))
                .on_press(Message::Ribbon(RibbonMsg::LayerStateRestore(name.clone())))
                .style(crate::ui::kit::dropdown_row_style)
                .width(Fill)
                .padding([4, 26])
                .into()
        }));
        let panel = container(
            column![
                container(search).padding([4, 4]),
                list,
                states,
            ]
            .spacing(2),
        )
        .style(crate::ui::kit::menu::frame_style)
        .width(Length::Fixed(300.0));

        let (align_right, h_pad, top) = self.dd_anchor(id, 300.0, win.0);
        let positioned = position_ribbon_dropdown(panel.into(), align_right, h_pad, top);

        Some(dropdown_backdrop(positioned))
    }

    /// Floating popup for a ribbon style combo (text / dimension /
    /// multileader / table style). Returns `None` when `open_id` is not a
    /// style combo. Built as an overlay — like the layer combo and the
    /// Draw-tab dropdowns — so the list grows to fit its entries instead of
    /// being clipped to the ribbon-row height. (#153)
    /// `anchor` is the combo it opens under: the ribbon's, or its copy on
    /// the Quick Access Toolbar, which opens it from any tab.
    pub(super) fn style_combo_overlay(
        &self,
        open_id: &str,
        anchor: &str,
        win: (f32, f32),
    ) -> Option<Element<'_, Message>> {
        // The style list `open_id` names, wherever it is drawn: a panel's
        // list, a toolbar's or the Quick Access Toolbar's copy.
        let found = [
            crate::ui::cui::ControlKind::TextStyle,
            crate::ui::cui::ControlKind::DimStyle,
            crate::ui::cui::ControlKind::MleaderStyle,
            crate::ui::cui::ControlKind::TableStyle,
        ]
        .into_iter()
        .filter_map(native::style_combo)
        .find(|(_, combo_id, _)| *combo_id == open_id)
        .map(|(style_key, _, manager)| (style_key, Some(manager)));
        let (style_key, manager_cmd) = found?;

        let ctx = self.style_context();
        let active = ctx.shown_for(style_key);

        use crate::ui::dropdown_list::{DropdownList, DropdownRow};
        let mut initial_selected: Option<usize> = None;
        let mut rows: Vec<DropdownRow<Message>> = ctx
            .names_for(style_key)
            .iter()
            .enumerate()
            .map(|(idx, name)| {
                let is_sel = name.eq_ignore_ascii_case(active);
                if is_sel && initial_selected.is_none() {
                    initial_selected = Some(idx);
                }
                let n = name.clone();
                let msg = Message::Ribbon(RibbonMsg::StyleChanged {
                    key: style_key,
                    name: n,
                });
                let checkmark: Element<Message> = crate::ui::icons::themed_check_cell(is_sel);
                let btn = button(
                    row![checkmark, text(name.clone()).size(ui_text::UI),]
                        .spacing(4)
                        .align_y(iced::Center),
                )
                .on_press(msg.clone())
                .style(crate::ui::kit::dropdown_row_style)
                .width(Fill)
                .padding([4, 10]);
                DropdownRow::item(btn, name.clone(), msg)
            })
            .collect();

        if let Some(mgr) = manager_cmd {
            let label = t!("Manage…").into_owned();
            let msg = Message::Command(mgr.to_string());
            rows.push(DropdownRow::item(
                button(text(label.clone()).size(ui_text::UI))
                    .on_press(msg.clone())
                    .style(crate::ui::kit::dropdown_row_style)
                    .width(Fill)
                    .padding([4, 10]),
                label,
                msg,
            ));
        }

        let list = DropdownList::new(rows)
            .selected(initial_selected)
            .on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
        let panel = container(list)
            .style(crate::ui::kit::menu::frame_style)
            .width(Length::Fixed(LARGE_W * 2.3));

        let (align_right, h_pad, top) = self.dd_anchor(anchor, LARGE_W * 2.3, win.0);
        Some(dropdown_backdrop(position_ribbon_dropdown(
            panel.into(),
            align_right,
            h_pad,
            top,
        )))
    }

    fn prop_color_overlay(
        &self,
        anchor: &str,
        win: (f32, f32),
        recent_colors: &[AcadColor],
    ) -> Option<Element<'_, Message>> {
        let panel = color_dropdown::color_dropdown_panel(
            self.active_color,
            recent_colors,
            self.active_layer_color(),
        );

        let (align_right, h_pad, top) = self.dd_anchor(anchor, color_dropdown::PANEL_W, win.0);
        Some(dropdown_backdrop(position_ribbon_dropdown(
            panel,
            align_right,
            h_pad,
            top,
        )))
    }

    fn prop_linetype_overlay(&self, anchor: &str, win: (f32, f32)) -> Option<Element<'_, Message>> {
        let active_lt = &self.active_linetype;

        let mut items: Vec<LinetypeItem> = vec![
            LinetypeItem {
                name: "ByLayer".to_string(),
                art: String::new(),
            },
            LinetypeItem {
                name: "ByBlock".to_string(),
                art: String::new(),
            },
        ];
        for lt in &self.available_linetypes {
            if lt.name != "ByLayer" && lt.name != "ByBlock" {
                items.push(lt.clone());
            }
        }

        use crate::ui::dropdown_list::{DropdownList, DropdownRow};
        let mut initial_selected: Option<usize> = None;
        let rows: Vec<DropdownRow<Message>> = items
            .into_iter()
            .enumerate()
            .map(|(idx, lt)| {
                let is_cur = lt.name == *active_lt;
                if is_cur && initial_selected.is_none() {
                    initial_selected = Some(idx);
                }
                let check: Element<'_, Message> = crate::ui::icons::themed_check_cell(is_cur);
                let disp = linetype_display_name(&lt.name);
                let name_col = text(disp.clone())
                    .size(ui_text::UI)
                    .width(Length::Fixed(90.0));
                let art_col = text(lt.art.clone()).size(9).style(muted_text_style);
                let msg = Message::Ribbon(RibbonMsg::LinetypeChanged(lt.name));
                let btn = button(
                    row![check, name_col, art_col]
                        .spacing(4)
                        .align_y(iced::Center),
                )
                .on_press(msg.clone())
                .style(crate::ui::kit::dropdown_row_style)
                .width(Fill)
                .padding([4, 6]);
                DropdownRow::item(btn, disp, msg)
            })
            .collect();

        let dd_list =
            DropdownList::with_options(rows, Length::Fixed(200.0), Length::Fill, 0.0, 0.0)
                .selected(initial_selected)
                .on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
        let list = container(dd_list)
            .style(crate::ui::kit::menu::frame_style)
            .width(Length::Fixed(220.0));

        let (align_right, h_pad, top) = self.dd_anchor(anchor, 220.0, win.0);
        Some(dropdown_backdrop(position_ribbon_dropdown(
            list.into(),
            align_right,
            h_pad,
            top,
        )))
    }

    fn prop_lw_overlay(&self, anchor: &str, win: (f32, f32)) -> Option<Element<'_, Message>> {
        use crate::ui::dropdown_list::{DropdownList, DropdownRow};
        let active_lw = self.active_lineweight;
        let mut initial_selected: Option<usize> = None;
        let rows: Vec<DropdownRow<Message>> = lw_options()
            .into_iter()
            .enumerate()
            .map(|(idx, item)| {
                let is_cur = Some(item.0) == active_lw;
                if is_cur && initial_selected.is_none() {
                    initial_selected = Some(idx);
                }
                let label = item.to_string();
                let check: Element<'_, Message> = crate::ui::icons::themed_check_cell(is_cur);
                let msg = Message::Ribbon(RibbonMsg::LineweightChanged(item.0));
                let btn = button(
                    row![check, text(label.clone()).size(ui_text::UI)]
                        .spacing(5)
                        .align_y(iced::Center),
                )
                .on_press(msg.clone())
                .style(crate::ui::kit::dropdown_row_style)
                .width(Fill)
                .padding([4, 8]);
                DropdownRow::item(btn, label, msg)
            })
            .collect();

        let list = DropdownList::new(rows)
            .selected(initial_selected)
            .on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
        let panel = container(list)
            .style(crate::ui::kit::menu::frame_style)
            .width(Length::Fixed(140.0));

        let (align_right, h_pad, top) = self.dd_anchor(anchor, 140.0, win.0);
        Some(dropdown_backdrop(position_ribbon_dropdown(
            panel.into(),
            align_right,
            h_pad,
            top,
        )))
    }
}

/// The list of the ribbon dropdown `dd_id`: each of `items` with its large
/// icon and name, `current` lit, a line above those at `breaks`. Returns
/// the list and its width, as wide as the longest name.
pub(super) fn dropdown_list<'a>(
    dd_id: &'static str,
    items: &[(&'static str, &'static str, IconKind)],
    breaks: &[usize],
    current: &str,
    pick: impl Fn(&'static str) -> Message,
) -> (Element<'a, Message>, f32) {
    use crate::ui::dropdown_list::{DropdownList, DropdownRow};
    let last_cmd = current;
    let mut rows: Vec<DropdownRow<Message>> = Vec::with_capacity(items.len() + 1);
    let mut initial_selected: Option<usize> = None;
    // Each item: its large icon and its name, the current one lit.
    for (index, (cmd, label, item_icon)) in items.iter().enumerate() {
        if index > 0 && breaks.contains(&index) {
            rows.push(DropdownRow::header(crate::ui::kit::menu::entry(
                crate::ui::kit::menu::Item::Separator,
            )));
        }
        let is_current = *cmd == last_cmd;
        let disabled = widgets::is_disabled_item(cmd);
        // A setting the item switches shows a check mark while it is on.
        let item_icon = if text_editor::lit(cmd) || hatch_tab::lit(cmd) || image_tab::lit(cmd) {
            IconKind::Glyph("✓")
        } else {
            *item_icon
        };
        let icon_el: Element<Message> = container(make_icon(item_icon, LARGE_ICON))
            .width(Length::Fixed(LARGE_ICON))
            .into();
        let translated = t!(*label).into_owned();
        let label_el = text(translated.clone())
            .size(DD_LABEL)
            .wrapping(iced::advanced::text::Wrapping::None)
            .style(move |theme: &Theme| iced::widget::text::Style {
                color: disabled.then_some(chrome::muted(theme)),
            });
        let label_el = keytips::label_anchor(
            || keytips::label_id(&keytips::item_anchor(dd_id, cmd)),
            label_el,
        );
        let msg = (!disabled).then(|| pick(cmd));
        let item = button(
            row![icon_el, label_el]
                .spacing(DD_GAP)
                .align_y(iced::Center),
        )
        .on_press_maybe(msg.clone())
        .style(move |theme: &Theme, status| {
            if is_current && !matches!(status, button::Status::Hovered) {
                crate::ui::kit::dropdown_row_style(theme, button::Status::Hovered)
            } else {
                crate::ui::kit::dropdown_row_style(theme, status)
            }
        })
        .width(Fill)
        .padding(DD_PAD);
        // An item says its name itself; one with a preview shows it beside
        // the list, under its full tooltip.
        let item: Element<Message> = if preview::plays(cmd) || preview::EllipseGuide::for_command(cmd).is_some() {
            preview::tooltip(
                item,
                widgets::tool_tip_text(&translated, cmd),
                cmd,
                crate::ui::kit::TipPosition::Right,
                metrics::TIP_GAP,
            )
        } else {
            item.into()
        };
        let anchored = keytips::anchor_with(|| keytips::item_anchor(dd_id, cmd), item);
        if let Some(msg) = msg {
            if is_current && initial_selected.is_none() {
                initial_selected = Some(rows.len());
            }
            rows.push(DropdownRow::item(anchored, translated, msg));
        } else {
            rows.push(DropdownRow::header(anchored));
        }
    }
    // As wide as the longest name, as the right-click menus are.
    let longest = items
        .iter()
        .map(|(_, label, _)| crate::ui::style::text_metrics::width(&t!(*label), DD_LABEL, false))
        .fold(0.0, f32::max);
    let panel_w = DD_PAD.left + LARGE_ICON + DD_GAP + longest + DD_PAD.right + 2.0;

    let list = DropdownList::new(rows)
        .selected(initial_selected)
        .on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
    let panel = container(list)
        .style(crate::ui::kit::menu::frame_style)
        .width(Length::Fixed(panel_w));
    (panel.into(), panel_w)
}
