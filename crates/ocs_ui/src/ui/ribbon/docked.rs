//! Ribbon panels docked as toolbars beside the drawing
//! (`RibbonLayout::docked`): one column at its left or right edge, one row
//! above or below it.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, tree, Widget};
use iced::advanced::{renderer, Shell};
use iced::widget::{button, column, container, row, tooltip, Space};
use iced::{mouse, Background, Border, Element, Event, Length, Point, Rectangle, Size, Theme};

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
    side: f32,
    tip: tooltip::Position,
) -> Element<'a, Message> {
    let (width, height) = if across { (ARROW, side) } else { (side, ARROW) };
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

    /// The edge whose docked toolbars `at` is on or next to.
    fn edge_under(&self, at: Point) -> Option<ToolbarEdge> {
        self.layout.docked.iter().find_map(|toolbar| {
            let b = crate::ui::wrap_bar::recent_bounds(&docked_id(&toolbar.key))?;
            let near = at.x >= b.x - 8.0
                && at.x <= b.x + b.width + 8.0
                && at.y >= b.y - 8.0
                && at.y <= b.y + b.height + 8.0;
            near.then_some(toolbar.edge)
        })
    }

    /// Docked toolbar `key` dragged by its grip and let go at `at`: on the
    /// tool area it goes back into the ribbon, at an edge it docks there in
    /// the place it was dropped, anywhere else it floats there. Whether
    /// anything changed.
    pub(super) fn drop_docked(&mut self, key: &str, at: Point) -> bool {
        let Some(index) = self.layout.docked.iter().position(|t| t.key == key) else {
            return false;
        };
        let over_ribbon = !self.closed
            && crate::ui::wrap_bar::recent_bounds(super::TOOL_AREA_ID)
                .is_some_and(|area| area.contains(at));
        if over_ribbon {
            return self.undock_toolbar(key);
        }
        let Some(edge) = self.edge_under(at).or_else(|| self.drop_edge(at)) else {
            let toolbar = self.layout.docked.remove(index);
            let title = key.split_once('/').map_or(key, |(_, title)| title).to_string();
            let (x, y) = ((at.x - 10.0).max(0.0), (at.y - 10.0).max(0.0));
            self.float_panel(&toolbar.module_id, &title, x, y);
            return true;
        };
        let mut toolbar = self.layout.docked.remove(index);
        toolbar.edge = edge;
        // Before the first toolbar of that edge whose middle is past the
        // drop point along the edge.
        let across = matches!(edge, ToolbarEdge::Top | ToolbarEdge::Bottom);
        let along = |p: Point| if across { p.x } else { p.y };
        let place = self
            .layout
            .docked
            .iter()
            .position(|other| {
                other.edge == edge
                    && crate::ui::wrap_bar::recent_bounds(&docked_id(&other.key))
                        .is_some_and(|b| along(b.center()) > along(at))
            })
            .unwrap_or(self.layout.docked.len());
        self.layout.docked.insert(place, toolbar);
        true
    }

    /// The toolbars docked at `edge`, side by side in one band (wrapping to
    /// another row or column when they do not fit), each a row or column of
    /// buttons behind a grip: a click on it floats the toolbar again, a drag
    /// moves it to another place or edge. A right click offers the toolbars.
    /// `None` when none is docked there.
    pub fn docked_toolbars(&self, edge: ToolbarEdge) -> Option<Element<'_, Message>> {
        let tip = match edge {
            ToolbarEdge::Left => tooltip::Position::Right,
            ToolbarEdge::Right => tooltip::Position::Left,
            ToolbarEdge::Top => tooltip::Position::Bottom,
            ToolbarEdge::Bottom => tooltip::Position::Top,
        };
        let across = matches!(edge, ToolbarEdge::Top | ToolbarEdge::Bottom);
        let small = self.layout.small_toolbar_buttons;
        let side = if small { 22.0 } else { 28.0 };
        let bars: Vec<Element<'_, Message>> = self
            .docked_groups()
            .into_iter()
            .filter(|(_, toolbar)| toolbar.edge == edge)
            .map(|(group, toolbar)| {
                let grip: Element<'_, Message> = if across {
                    container(Space::new().width(4.0).height(Length::Fill))
                        .padding([4, 3])
                        .height(Length::Fill)
                        .into()
                } else {
                    container(Space::new().width(Length::Fill).height(4.0))
                        .padding([3, 4])
                        .width(Length::Fill)
                        .into()
                };
                let grip = tooltip(
                    Grip {
                        child: grip,
                        key: toolbar.key.clone(),
                    },
                    container(iced::widget::text(crate::t!(group.title).into_owned()).size(11))
                        .padding([2, 6])
                        .style(container::bordered_box),
                    tip,
                );
                let mut buttons: Vec<Element<'_, Message>> = Vec::new();
                for (tool, dropdown) in column_tools(group, &self.last_cmd) {
                    let face = if small {
                        crate::ui::side_toolbar::small_button(&tool, tip)
                    } else {
                        crate::ui::side_toolbar::compact_button(&tool, tip)
                    };
                    buttons.push(match dropdown {
                        None => face,
                        Some(id) => {
                            let label = crate::ui::popup::view_direction_popup::tool_label(tool.id, tool.label).into_owned();
                            let arrow = arrow_button(id.to_string(), id, label, across, side, tip);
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
                        side,
                        tip,
                    ));
                }
                // A column taller than the drawing goes on in a second one.
                let bar: Element<'_, Message> = if across {
                    row![grip].extend(buttons).spacing(2).height(side + 4.0).into()
                } else {
                    column![
                        grip,
                        iced::widget::column(buttons).spacing(2).wrap().horizontal_spacing(2)
                    ]
                    .spacing(2)
                    .into()
                };
                crate::ui::wrap_bar::PosReport::owned(docked_id(&toolbar.key), bar).into()
            })
            .collect();
        if bars.is_empty() {
            return None;
        }
        // Toolbars that do not fit beside each other go on another row, or
        // in another column at the sides.
        let band: Element<'_, Message> = if across {
            iced::widget::row(bars).spacing(6).wrap().into()
        } else {
            iced::widget::column(bars).spacing(6).wrap().horizontal_spacing(6).into()
        };
        let (width, height) = if across {
            (Length::Fill, Length::Shrink)
        } else {
            (Length::Shrink, Length::Fill)
        };
        let band = container(band)
            .padding(2)
            .width(width)
            .height(height)
            .clip(true)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(theme.palette().background.weak.color)),
                ..Default::default()
            });
        Some(super::ribbon_menu::RightPress::for_target(
            super::ribbon_menu::MenuTarget::Toolbars(Some(edge)),
            band,
        )
        .into())
    }
}

/// A docked toolbar's grip. A click floats the toolbar beside its place; a
/// drag lets go of it where the pointer is released (`Ribbon::drop_docked`).
struct Grip<'a> {
    child: Element<'a, Message>,
    key: String,
}

/// Where the grip was pressed, and whether the pointer has moved off it.
#[derive(Default)]
struct GripPress {
    press: Option<Point>,
    moving: bool,
    hovered: bool,
}

impl Widget<Message, Theme, iced::Renderer> for Grip<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<GripPress>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(GripPress::default())
    }

    fn diff(&mut self, tree: &mut widget::Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.child));
    }

    fn size(&self) -> Size<Length> {
        self.child.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.child
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<GripPress>();
        match event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let hovered = cursor.is_over(layout.bounds());
                if hovered != state.hovered {
                    state.hovered = hovered;
                    shell.request_redraw();
                }
                if let Some(press) = state.press {
                    if !state.moving && position.distance(press) >= 4.0 {
                        state.moving = true;
                        shell.request_redraw();
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if shell.is_event_captured() {
                    return;
                }
                if let Some(at) = cursor.position_over(layout.bounds()) {
                    state.press = Some(at);
                    state.moving = false;
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if state.press.take().is_none() {
                    return;
                }
                let key = self.key.clone();
                let message = match (std::mem::take(&mut state.moving), cursor.position()) {
                    (true, Some(at)) => super::FloatMsg::DockDrop { key, at },
                    _ => super::FloatMsg::Undock(key),
                };
                shell.publish(Message::RibbonFloat(message));
                shell.capture_event();
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<GripPress>();
        if state.moving {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let state = tree.state.downcast_ref::<GripPress>();
        let palette = theme.palette();
        let lit = state.hovered || state.press.is_some();
        // The grip's bar inside its padding, as the button drew it.
        let b = layout.bounds();
        let inner = Rectangle {
            x: b.x + if b.width > b.height { 4.0 } else { 3.0 },
            y: b.y + if b.width > b.height { 3.0 } else { 4.0 },
            width: (b.width - if b.width > b.height { 8.0 } else { 6.0 }).max(0.0),
            height: (b.height - if b.width > b.height { 6.0 } else { 8.0 }).max(0.0),
        };
        renderer.fill_quad(
            renderer::Quad {
                bounds: inner,
                border: Border {
                    radius: 2.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            },
            Background::Color(if lit {
                palette.primary.weak.color
            } else {
                palette.background.strong.color
            }),
        );
    }
}

impl<'a> From<Grip<'a>> for Element<'a, Message> {
    fn from(grip: Grip<'a>) -> Self {
        Element::new(grip)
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
    fn a_dragged_grip_reorders_moves_or_floats_the_toolbar_and_the_menu_docks_one() {
        let mut ribbon = docked(ToolbarEdge::Left);
        assert!(ribbon.dock_toolbar("draw", "Draw", ToolbarEdge::Left));
        let at = |key: &str, y: f32| {
            crate::ui::wrap_bar::set_drawn_bounds(
                &docked_id(key),
                iced::Rectangle::new(Point::new(0.0, y), iced::Size::new(32.0, 200.0)),
            )
        };
        at("draw/Modify", 100.0);
        at("draw/Draw", 310.0);
        let order = |ribbon: &Ribbon| -> Vec<(String, ToolbarEdge)> {
            ribbon.layout.docked.iter().map(|t| (t.key.clone(), t.edge)).collect()
        };
        // Dropped on the top of the band: Draw goes first.
        assert!(ribbon.drop_docked("draw/Draw", Point::new(10.0, 110.0)));
        assert_eq!(order(&ribbon)[0].0, "draw/Draw");
        // Dropped at the right side of the window: docked there.
        ribbon.win_w = 1000.0;
        assert!(ribbon.drop_docked("draw/Draw", Point::new(995.0, 400.0)));
        assert!(order(&ribbon).contains(&("draw/Draw".into(), ToolbarEdge::Right)));
        // Dropped over the middle: it floats.
        assert!(ribbon.drop_docked("draw/Draw", Point::new(500.0, 400.0)));
        assert!(!ribbon.is_docked("draw/Draw"));
        assert!(ribbon.layout.floating_panel("draw", "Draw").is_some());

        // The band's right-click menu docks a panel at its edge and takes
        // it off again.
        use super::super::RibbonMenuMsg;
        let toggle = RibbonMenuMsg::ToggleToolbar {
            module: "draw",
            title: "Layers",
            edge: Some(ToolbarEdge::Left),
        };
        assert!(ribbon.on_menu(toggle.clone()));
        assert!(ribbon.is_docked("draw/Layers"));
        assert!(ribbon.on_menu(toggle));
        assert!(!ribbon.is_docked("draw/Layers"));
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
