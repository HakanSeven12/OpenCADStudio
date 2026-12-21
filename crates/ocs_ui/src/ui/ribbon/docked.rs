//! Ribbon panels docked as toolbars beside the drawing
//! (`RibbonLayout::docked`): one column at its left or right edge, one row
//! above or below it.

use iced::widget::{button, column, container, row, tooltip, Space};
use iced::{Background, Border, Element, Length, Point, Theme};

use super::extras;
use super::layout::{DockedToolbar, ToolbarEdge};
use super::Ribbon;
use crate::ui::message::Message;
use crate::ui::messages::PanelsMsg;
use crate::modules::{ModuleEvent, RibbonGroup, RibbonItem, ToolDef};

/// How near the window's side a floating panel is dropped to dock there.
pub(super) const DOCK_DROP_MARGIN: f32 = 24.0;

/// The id the drawing area reports its bounds under; a panel dropped near
/// its top or bottom edge docks there.
pub const VIEWPORT_BOUNDS_ID: &str = "viewport-capture-bounds";

/// The id a docked toolbar reports its bounds under.
fn docked_id(key: &str) -> String {
    format!("ribbon-docked:{key}")
}

/// The id the arrow that opens a docked toolbar's extra tools reports its
/// bounds under.
pub(super) fn more_id(key: &str) -> String {
    format!("ribbon-docked-more:{key}")
}

/// Thickness of the arrow of a dropdown and of the extra tools.
const ARROW: f32 = 12.0;

/// An arrow that opens the dropdown or slide-out `open`, reporting its
/// bounds as `anchor`: beside its button in a row, under it in a column.
fn arrow_button<'a>(
    anchor: String,
    open: &'static str,
    label: String,
    across: bool,
    tip: tooltip::Position,
) -> Element<'a, Message> {
    let (width, height) = if across { (ARROW, 28.0) } else { (28.0, ARROW) };
    let arrow = button(container(crate::ui::icons::dropdown_arrow()).center(Length::Fill))
        .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
            open.to_string(),
        )))
        .style(|theme: &Theme, status| super::widgets::tool_btn_style(theme, false, status))
        .width(width)
        .height(height)
        .padding(1);
    let arrow = crate::ui::wrap_bar::PosReport::owned(anchor, arrow);
    crate::ui::kit::tooltip(arrow, label, tip)
}

/// The buttons of `group` in one column: its tools, a dropdown as its
/// current item with the dropdown's id, without the combos that need a
/// ribbon's width.
fn column_tools(
    group: &RibbonGroup,
    last_cmd: &rustc_hash::FxHashMap<&'static str, &'static str>,
) -> Vec<(ToolDef, Option<&'static str>)> {
    let mut tools = Vec::new();
    for item in &group.tools {
        match item {
            RibbonItem::Tool(t) | RibbonItem::LabeledTool(t) | RibbonItem::LargeTool(t) => {
                tools.push((t.clone(), None))
            }
            RibbonItem::Dropdown {
                id, items, default, ..
            }
            | RibbonItem::LabeledDropdown {
                id, items, default, ..
            }
            | RibbonItem::LargeDropdown {
                id, items, default, ..
            } => {
                let face = last_cmd.get(id).copied().unwrap_or(*default);
                if let Some(&(cmd, label, icon)) = items
                    .iter()
                    .find(|(cmd, ..)| *cmd == face)
                    .or(items.first())
                {
                    tools.push((
                        ToolDef {
                            id: cmd,
                            label,
                            icon,
                            event: ModuleEvent::Command(cmd.to_string()),
                        },
                        (items.len() > 1).then_some(*id),
                    ));
                }
            }
            RibbonItem::ToolGrid { columns } | RibbonItem::StyleComboGroup { rows: columns, .. } => {
                tools.extend(columns.iter().flatten().map(|t| (t.clone(), None)))
            }
            RibbonItem::LayerComboGroup { row2, row3 } => {
                tools.extend(row2.iter().chain(row3).map(|t| (t.clone(), None)))
            }
            RibbonItem::PropertiesGroup { match_prop } => {
                tools.push((match_prop.clone(), None))
            }
        }
    }
    tools
}

impl Ribbon {
    /// The docked toolbars with their group, in `layout.docked` order. One
    /// whose tab or group is gone is left out.
    pub(super) fn docked_groups(&self) -> Vec<(&RibbonGroup, &DockedToolbar)> {
        self.layout
            .docked
            .iter()
            .filter_map(|toolbar| {
                let index = self
                    .modules
                    .iter()
                    .position(|module| module.id() == toolbar.module_id)?;
                let group = self.ordered_groups(index).into_iter().find(|group| {
                    extras::panel_key(&toolbar.module_id, group.title) == toolbar.key
                })?;
                Some((group, toolbar))
            })
            .collect()
    }

    /// Whether the panel `key` shows as a docked toolbar.
    pub(super) fn is_docked(&self, key: &str) -> bool {
        self.docked_groups()
            .iter()
            .any(|(_, toolbar)| toolbar.key == key)
    }

    /// Whether the dropdown `id` belongs to a docked toolbar.
    pub(super) fn docked_dropdown(&self, id: &str) -> bool {
        self.docked_groups().iter().any(|(group, _)| {
            column_tools(group, &self.last_cmd)
                .iter()
                .any(|(_, dropdown)| *dropdown == Some(id))
        })
    }

    /// Dock panel `title` of tab `module` at `edge`, out of its ribbon row
    /// and out of the floating layer. Whether anything changed.
    pub fn dock_toolbar(&mut self, module: &str, title: &str, edge: ToolbarEdge) -> bool {
        let Some(index) = self.modules.iter().position(|m| m.id() == module) else {
            return false;
        };
        let known = self
            .ordered_groups(index)
            .iter()
            .any(|group| group.title == title);
        if !known || self.is_contextual(module) {
            return false;
        }
        let key = extras::panel_key(module, title);
        let was_floating = self.dock_floating(&key);
        if let Some(toolbar) = self.layout.docked.iter_mut().find(|t| t.key == key) {
            let moved = toolbar.edge != edge;
            toolbar.edge = edge;
            return moved || was_floating;
        }
        self.layout.docked.push(DockedToolbar {
            key,
            module_id: module.to_string(),
            edge,
        });
        true
    }

    /// Take docked toolbar `key` off its edge; whether it was docked.
    pub(super) fn undock_toolbar(&mut self, key: &str) -> bool {
        let before = self.layout.docked.len();
        self.layout.docked.retain(|toolbar| toolbar.key != key);
        self.layout.docked.len() != before
    }

    /// Float docked toolbar `key` beside the place it was docked.
    pub(super) fn float_docked(&mut self, key: &str) -> bool {
        let Some(toolbar) = self.layout.docked.iter().find(|t| t.key == key).cloned() else {
            return false;
        };
        let (x, y) = crate::ui::wrap_bar::recent_bounds(&docked_id(key)).map_or(
            (60.0, 120.0),
            |b| match toolbar.edge {
                ToolbarEdge::Left => (b.x + b.width + 8.0, b.y),
                ToolbarEdge::Right => (b.x - 268.0, b.y),
                ToolbarEdge::Top => (b.x, b.y + b.height + 8.0),
                ToolbarEdge::Bottom => (b.x, b.y - 160.0),
            },
        );
        self.undock_toolbar(key);
        let title = key.split_once('/').map_or(key, |(_, title)| title).to_string();
        self.float_panel(&toolbar.module_id, &title, x.max(0.0), y.max(0.0));
        true
    }

    /// The edge a floating panel dropped at `at` docks on, if any.
    pub(super) fn drop_edge(&self, at: Point) -> Option<ToolbarEdge> {
        if at.x <= DOCK_DROP_MARGIN {
            Some(ToolbarEdge::Left)
        } else if at.x >= self.win_w - DOCK_DROP_MARGIN {
            Some(ToolbarEdge::Right)
        } else {
            let drawing = crate::ui::wrap_bar::recent_bounds(VIEWPORT_BOUNDS_ID)?;
            if !(drawing.x..=drawing.x + drawing.width).contains(&at.x) {
                None
            } else if (at.y - drawing.y).abs() <= DOCK_DROP_MARGIN {
                Some(ToolbarEdge::Top)
            } else if (at.y - (drawing.y + drawing.height)).abs() <= DOCK_DROP_MARGIN {
                Some(ToolbarEdge::Bottom)
            } else {
                None
            }
        }
    }

    /// The toolbars docked at `edge`, one under the other in one band, each a
    /// column of buttons under a grip that floats it again. `None` when
    /// none is docked there.
    pub fn docked_toolbars(&self, edge: ToolbarEdge) -> Option<Element<'_, Message>> {
        let tip = match edge {
            ToolbarEdge::Left => tooltip::Position::Right,
            ToolbarEdge::Right => tooltip::Position::Left,
            ToolbarEdge::Top => tooltip::Position::Bottom,
            ToolbarEdge::Bottom => tooltip::Position::Top,
        };
        let across = matches!(edge, ToolbarEdge::Top | ToolbarEdge::Bottom);
        let bars: Vec<Element<'_, Message>> = self
            .docked_groups()
            .into_iter()
            .filter(|(_, toolbar)| toolbar.edge == edge)
            .map(|(group, toolbar)| {
                let grip = if across {
                    button(Space::new().width(4.0).height(Length::Fill))
                        .padding([4, 3])
                        .height(Length::Fill)
                } else {
                    button(Space::new().width(Length::Fill).height(4.0))
                        .padding([3, 4])
                        .width(Length::Fill)
                };
                let grip = grip
                    .on_press(Message::RibbonFloat(super::FloatMsg::Undock(
                        toolbar.key.clone(),
                    )))
                    .style(|theme: &Theme, status| {
                        let palette = theme.palette();
                        let hovered =
                            matches!(status, button::Status::Hovered | button::Status::Pressed);
                        button::Style {
                            background: Some(Background::Color(if hovered {
                                palette.primary.weak.color
                            } else {
                                palette.background.strong.color
                            })),
                            border: Border {
                                radius: 2.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        }
                    });
                let grip = tooltip(
                    grip,
                    container(iced::widget::text(crate::t!(group.title).into_owned()).size(11))
                        .padding([2, 6])
                        .style(container::bordered_box),
                    tip,
                );
                let mut buttons: Vec<Element<'_, Message>> = Vec::new();
                for (tool, dropdown) in column_tools(group, &self.last_cmd) {
                    let face = crate::ui::side_toolbar::compact_button(&tool, tip);
                    buttons.push(match dropdown {
                        None => face,
                        Some(id) => {
                            let label = crate::ui::popup::view_direction_popup::tool_label(tool.id, tool.label).into_owned();
                            let arrow = arrow_button(id.to_string(), id, label, across, tip);
                            if across {
                                row![face, arrow].into()
                            } else {
                                column![face, arrow].into()
                            }
                        }
                    });
                }
                // The tools the ribbon has under the panel's title.
                if let Some(panel) = super::draw_panel::panel_for_group(&toolbar.key) {
                    buttons.push(arrow_button(
                        more_id(&toolbar.key),
                        panel.id,
                        crate::t!(group.title).into_owned(),
                        across,
                        tip,
                    ));
                }
                let bar: Element<'_, Message> = if across {
                    row![grip].extend(buttons).spacing(2).height(32.0).into()
                } else {
                    column![grip].extend(buttons).spacing(2).width(32.0).into()
                };
                crate::ui::wrap_bar::PosReport::owned(docked_id(&toolbar.key), bar).into()
            })
            .collect();
        if bars.is_empty() {
            return None;
        }
        // Toolbars that do not fit beside each other go on a second row.
        // ponytail: a column taller than the window is cut off.
        let band: Element<'_, Message> = if across {
            iced::widget::row(bars).spacing(6).wrap().into()
        } else {
            iced::widget::column(bars).spacing(6).into()
        };
        let (width, height) = if across {
            (Length::Fill, Length::Shrink)
        } else {
            (Length::Shrink, Length::Fill)
        };
        Some(
            container(band)
                .padding(2)
                .width(width)
                .height(height)
                .clip(true)
                .style(|theme: &Theme| container::Style {
                    background: Some(Background::Color(theme.palette().background.weak.color)),
                    ..Default::default()
                })
                .into(),
        )
    }
}

/// `content` (`width` wide) beside the arrow at `anchor`: under it, or over
/// it in the lower part of the window, and inside the window's sides.
pub(super) fn place_at_arrow<'a>(
    content: Element<'a, Message>,
    anchor: iced::Rectangle,
    width: f32,
    win: (f32, f32),
) -> Element<'a, Message> {
    let over = anchor.center_y() > win.1 * 2.0 / 3.0;
    let left = anchor.x.min(win.0 - width - 2.0).max(0.0);
    let content = container(content)
        .width(Length::Fill)
        .height(Length::Fill);
    if over {
        content
            .align_bottom(Length::Fill)
            .padding(iced::Padding {
                left,
                bottom: (win.1 - anchor.y).max(0.0),
                ..iced::Padding::ZERO
            })
            .into()
    } else {
        content
            .padding(iced::Padding {
                left,
                top: anchor.y + anchor.height,
                ..iced::Padding::ZERO
            })
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced_test::Simulator;

    fn docked(edge: ToolbarEdge) -> Ribbon {
        let mut ribbon = Ribbon::new();
        assert!(ribbon.dock_toolbar("draw", "Modify", edge));
        ribbon
    }

    #[test]
    fn a_docked_dropdown_keeps_its_other_tools() {
        let ribbon = docked(ToolbarEdge::Top);
        let groups = ribbon.docked_groups();
        let dropdowns: Vec<_> = column_tools(groups[0].0, &ribbon.last_cmd)
            .into_iter()
            .filter_map(|(_, dropdown)| dropdown)
            .collect();
        assert_eq!(dropdowns.len(), 3, "trim, fillet and array: {dropdowns:?}");

        // Each has an arrow on screen, and so have the panel's extra tools.
        let mut ui = Simulator::new(ribbon.docked_toolbars(ToolbarEdge::Top).unwrap());
        for x in (0..700).step_by(4) {
            ui.point_at(Point::new(x as f32, 18.0));
            ui.simulate(iced_test::simulator::click());
        }
        let toggled: std::collections::HashSet<String> = ui
            .into_messages()
            .filter_map(|message| match message {
                Message::Panels(PanelsMsg::ToggleRibbonDropdown(id)) => Some(id),
                _ => None,
            })
            .collect();
        for id in dropdowns.iter().copied().chain([extras::MODIFY_ID]) {
            assert!(toggled.contains(id), "no arrow opens {id}: {toggled:?}");
        }
    }

    fn overlay<'a>(ribbon: &'a Ribbon) -> Simulator<'a, Message> {
        Simulator::with_size(
            Default::default(),
            (1024.0, 768.0),
            ribbon
                .dropdown_overlay(&[], &[], (1024., 768.), false, &[], &[], 0, &[])
                .expect("the list is on screen"),
        )
    }

    fn arrow_at(id: &str, y: f32) {
        crate::ui::wrap_bar::set_drawn_bounds(
            id,
            iced::Rectangle::new(Point::new(300.0, y), iced::Size::new(12.0, 28.0)),
        );
    }

    #[test]
    fn a_docked_list_opens_at_its_arrow_from_any_tab() {
        let mut ribbon = docked(ToolbarEdge::Top);
        ribbon.active = ribbon
            .modules
            .iter()
            .position(|module| module.id() == "insert")
            .unwrap();
        let id = ribbon
            .docked_groups()
            .iter()
            .flat_map(|(group, _)| column_tools(group, &ribbon.last_cmd))
            .find(|(tool, _)| tool.id == "TRIM")
            .and_then(|(_, dropdown)| dropdown)
            .unwrap();
        ribbon.toggle_dropdown(id);
        for (y, over) in [(100.0, false), (700.0, true)] {
            arrow_at(id, y);
            let mut ui = overlay(&ribbon);
            let label = crate::t!("Extend").into_owned();
            let row = ui.find(label.as_str()).unwrap().bounds();
            assert_eq!(row.y < y, over, "row at {row:?} for an arrow at {y}");
            ui.click(label.as_str()).unwrap();
            assert!(ui.into_messages().any(|message| matches!(
                message,
                Message::DropdownSelectItem { cmd: "EXTEND", .. }
            )));
        }
    }

    #[test]
    fn a_docked_toolbar_opens_its_extra_tools_even_when_pinned_before() {
        let mut ribbon = docked(ToolbarEdge::Top);
        ribbon.layout.pinned_slideouts.insert("draw/Modify".into());
        ribbon.toggle_dropdown(extras::MODIFY_ID);
        arrow_at(&more_id("draw/Modify"), 100.0);
        let mut ui = overlay(&ribbon);
        for y in (128..260).step_by(6) {
            for x in (300..520).step_by(6) {
                ui.point_at(Point::new(x as f32, y as f32));
                ui.simulate(iced_test::simulator::click());
            }
        }
        let picked: std::collections::HashSet<&str> = ui
            .into_messages()
            .filter_map(|message| match message {
                Message::DropdownSelectItem { cmd, .. } => Some(cmd),
                _ => None,
            })
            .collect();
        for command in ["LENGTHEN", "PEDIT", "BREAK", "JOIN", "REVERSE", "DRAWORDER_FRONT"] {
            assert!(picked.contains(command), "{command} is missing: {picked:?}");
        }
    }
}
