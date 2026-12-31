//! The drawing tabs: the bar, its menus and the drop-a-file cover.

use super::*;
use iced::widget::column;
use crate::ui::messages::ChromeMsg;

// ── Document tab bar ───────────────────────────────────────────────────────

/// Right-click actions for a drawing tab. `ContextMenu` owns opening,
/// cursor-relative placement, boundary clamping, and dismissal.
fn doc_tab_context_menu(
    tab_idx: usize,
    tab_id: u64,
    has_current_path: bool,
    has_other_drawings: bool,
) -> Element<'static, Message> {
    use crate::ui::kit::menu::Item;
    let mut items = vec![
        #[cfg(not(target_arch = "wasm32"))]
        Item::new(t!("Move to New Window"), Message::Tab(TabMsg::Detach(tab_id))),
        #[cfg(not(target_arch = "wasm32"))]
        Item::Separator,
        Item::new(t!("Save All"), Message::DocTab(DocTabMsg::SaveAll)),
        Item::new(t!("Close All"), Message::DocTab(DocTabMsg::CloseAll)),
        Item::new(
            t!("Close All Other Drawings"),
            Message::DocTab(DocTabMsg::CloseOthers(tab_idx)),
        )
        .enabled(has_other_drawings),
    ];
    let _ = tab_id;
    if cfg!(not(target_arch = "wasm32")) {
        items.push(Item::Separator);
        items.push(
            Item::new(
                t!("Copy Full File Path"),
                Message::DocTab(DocTabMsg::CopyFullPath(tab_idx)),
            )
            .enabled(has_current_path),
        );
        items.push(
            Item::new(
                t!("Open File Location"),
                Message::DocTab(DocTabMsg::OpenFileLocation(tab_idx)),
            )
            .enabled(has_current_path),
        );
    }
    crate::ui::kit::menu::view(items)
}

impl OpenCADStudio {
    /// The open drawings, as the Window menu lists them: tab index and name.
    fn open_drawings(&self) -> Vec<(usize, String)> {
        self.tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| !tab.is_start)
            .map(|(index, tab)| (index, tab.tab_display_name()))
            .collect()
    }

    /// What the menu bar shows: the open drawings, the command aliases, and
    /// whether the Start tab is on show.
    pub(super) fn menu_context(&self) -> crate::ui::menu_bar::MenuContext<'_> {
        crate::ui::menu_bar::MenuContext {
            drawings: self.open_drawings(),
            aliases: &self.command_line.command_aliases,
            is_start: self.tabs[self.active_tab].is_start,
            shown_toolbars: self.shown_toolbar_aliases(),
            set: &self.ribbon.menu_set,
            diesel: self.menu_diesel(),
            room: self.win_size.1,
            open: self.menus.menu_bar_open,
            marks: self.ribbon.menu_marks(),
            state: self.menu_state(),
        }
    }

    /// The toolbars on show in the current workspace (aliases).
    pub(in crate::app) fn shown_toolbar_aliases(&self) -> Vec<String> {
        self.toolbar_layout()
            .shown
            .iter()
            .map(|(alias, _)| alias.clone())
            .collect()
    }
}

/// The ☰ menu of the drawing-tab bar (also the bar's right-click menu):
/// Start, the open drawings (a check on the current one, a dot on unsaved
/// ones), then New, Open, Save All and Close All.
fn doc_tab_menu_items(
    tabs: &[DocumentTab],
    active_tab: usize,
    above_docks: bool,
) -> Vec<crate::ui::kit::menu::Item> {
    use crate::ui::kit::menu::{Item, Mark};
    let mut items = Vec::new();
    if let Some(start) = tabs.iter().position(|tab| tab.is_start) {
        items.push(
            Item::new(t!("Start"), Message::DocTab(DocTabMsg::Menu(false, Some(start))))
                .mark(Mark::Check(start == active_tab)),
        );
    }
    let drawings: Vec<_> = tabs
        .iter()
        .enumerate()
        .filter(|(_, tab)| !tab.is_start)
        .collect();
    if !drawings.is_empty() {
        items.push(Item::Separator);
    }
    for (idx, tab) in drawings {
        items.push(
            Item::new(
                tab.tab_display_name(),
                Message::DocTab(DocTabMsg::Menu(false, Some(idx))),
            )
            .mark(Mark::Check(idx == active_tab))
            .dirty(tab.dirty),
        );
    }
    items.push(Item::Separator);
    items.push(Item::new(t!("New"), Message::Tab(TabMsg::New)));
    items.push(Item::new(t!("Open"), Message::FileOpen(FileOpenMsg::OpenFile)));
    items.push(Item::new(t!("Save All"), Message::DocTab(DocTabMsg::SaveAll)));
    items.push(Item::new(t!("Close All"), Message::DocTab(DocTabMsg::CloseAll)));
    items.push(Item::Separator);
    items.push(
        Item::new(
            crate::tr!("doc-tabs", "above-palettes"),
            Message::Chrome(ChromeMsg::DocTabsAboveDocks(!above_docks)),
        )
        .mark(Mark::Check(above_docks)),
    );
    items
}

/// The layouts of drawing `idx` shown under its hovered tab: Model and its
/// paper layouts, a check on the current one; a pick switches drawing and
/// layout.
impl OpenCADStudio {
    /// The open ☰ menu of the drawing-tab bar: under the bar (and its line),
    /// its right edge on the ☰ button's, kept inside the window. A press
    /// anywhere else closes it and still reaches what is under it.
    pub(super) fn doc_tab_menu_layer(&self) -> Element<'_, Message> {
        use crate::ui::style::kit_metrics as km;
        let layer = self.doc_tabs_ui.doc_tab_menu.then_some(()).and_then(|()| {
            let bounds = crate::ui::wrap_bar::dropdown_bounds(DOC_TAB_MENU_ID)?;
            let items = doc_tab_menu_items(&self.tabs, self.active_tab, self.doc_tabs_ui.file_tabs_above_docks);
            let width = crate::ui::kit::menu::width(&items);
            let x = (bounds.x + bounds.width - width)
                .min(self.win_size.0 - width)
                .max(0.0);
            let y = bounds.y + km::TAB_H + km::TAB_LINE;
            let menu = container(crate::ui::kit::menu::view(items))
                .padding(iced::Padding::ZERO.top(y).left(x))
                .width(Fill)
                .height(Fill);
            let close = crate::ui::kit::press_first(
                Space::new().width(Fill).height(Fill),
                iced::mouse::Button::Left,
                Message::DocTab(DocTabMsg::Menu(false, None)),
            );
            Some(stack![close, menu].into())
        });
        layer.unwrap_or_else(|| Space::new().width(0).height(0).into())
    }

    /// The open layouts list of a drawing tab: under the tab bar (and its
    /// line), from the tab's left edge, kept inside the window. A press
    /// anywhere else closes it and still reaches what is under it, so a
    /// press on another tab switches to it at once.
    pub(super) fn doc_tab_layouts_layer(&self) -> Element<'_, Message> {
        use crate::ui::style::kit_metrics as km;
        let layer = self.doc_tabs_ui.doc_tab_layouts.and_then(|idx| {
            let tab = self.tabs.get(idx)?;
            let bounds = crate::ui::wrap_bar::doc_tab_on_screen(idx)?;
            let items = doc_tab_layout_items(tab, idx, idx == self.active_tab);
            let width = crate::ui::kit::menu::width(&items);
            let x = bounds.x.min(self.win_size.0 - width).max(0.0);
            let y = bounds.y + km::TAB_H + km::TAB_LINE;
            let menu = container(crate::ui::kit::menu::view(items))
                .padding(iced::Padding::ZERO.top(y).left(x))
                .width(Fill)
                .height(Fill);
            let close = crate::ui::kit::press_first(
                Space::new().width(Fill).height(Fill),
                iced::mouse::Button::Left,
                Message::DocTab(DocTabMsg::LayoutsClose),
            );
            Some(stack![close, menu].into())
        });
        layer.unwrap_or_else(|| Space::new().width(0).height(0).into())
    }
}

/// Translucent border and hint banner shown while an external file is dragged over a window.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn file_drop_overlay<'a>() -> Element<'a, Message> {
    let badge = container(text(t!("Drop file to open or insert")).size(16))
        .padding([12, 22])
        .style(|theme: &Theme| {
            let p = theme.palette();
            container::Style {
                background: Some(Background::Color(Color {
                    a: 0.94,
                    ..p.background.weak.color
                })),
                text_color: Some(p.background.weak.text),
                border: iced::Border {
                    color: p.primary.strong.color,
                    width: 2.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            }
        });
    container(badge)
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill)
        .style(|theme: &Theme| {
            let accent = theme.palette().primary.strong.color;
            container::Style {
                background: Some(Background::Color(Color { a: 0.14, ..accent })),
                border: iced::Border {
                    color: accent,
                    width: 3.0,
                    radius: 0.0.into(),
                },
                ..Default::default()
            }
        })
        .into()
}

/// Where the drawing-tab bar's ☰ button reports its bounds, so its menu
/// opens under it.
const DOC_TAB_MENU_ID: &str = "DOC_TAB_MENU";

fn doc_tab_layout_items(
    tab: &DocumentTab,
    idx: usize,
    active: bool,
) -> Vec<crate::ui::kit::menu::Item> {
    use crate::ui::kit::menu::{Item, Mark};
    tab.scene
        .cached_layout_names()
        .iter()
        .map(|name| {
            let label = if name == "Model" {
                t!("Model").into_owned()
            } else {
                name.clone()
            };
            Item::new(label, Message::DocTab(DocTabMsg::Layout(idx, name.clone())))
                .mark(Mark::Check(active && *name == tab.scene.session.current_layout))
        })
        .collect()
}

/// A flat square button of the tab bar (+, ☰, a tab's ×): lit by
/// `chrome::hover` while hovered.
pub(super) fn tab_bar_button_style(theme: &Theme, status: button::Status) -> button::Style {
    use crate::ui::style::chrome;
    button::Style {
        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
            .then(|| Background::Color(chrome::hover(theme))),
        text_color: chrome::text(theme),
        ..Default::default()
    }
}

const DOC_TABS_SCROLL_ID: &str = "DOC_TABS_SCROLL";

/// The widget id of the tab of the drawing `tab_id`.
pub(in crate::app) fn doc_tab_id(tab_id: u64) -> iced::advanced::widget::Id {
    format!("DOC_TAB_OF:{tab_id}").into()
}

/// Scrolls the drawing tabs until that of the drawing `tab_id` is in view
/// (#6154).
pub(in crate::app) fn show_doc_tab<T: 'static>(tab_id: u64) -> impl iced::advanced::widget::Operation<T> {
    crate::ui::show_in_strip::show_in_strip(DOC_TABS_SCROLL_ID.into(), doc_tab_id(tab_id))
}

/// The drawing-tab bar (variant C of the prototype): 24 px on `strip`,
/// tabs filling it — the inactive ones `tab_inactive`, the active one
/// `surface` joined to the 2 px `surface` line under the bar —
/// 1 px apart, a + after the last tab and a ☰ menu at the far right. A tab
/// shows its whole file name, a dot before it while unsaved, and always
/// the palette's close button. The Start
/// page is a home tab at the left and in the ☰ menu, which a right-click on the empty bar opens at
/// the pointer too; it also sets whether the bar runs above the palettes
/// or (by default) between them. Resting on a tab lists its drawing's
/// layouts. Tabs
/// keep their drag-to-reorder; the row wraps only when the tabs overflow.
pub(in crate::app) fn doc_tab_bar<'a>(
    tabs: &'a [DocumentTab],
    active_tab: usize,
    hovered_tab: Option<usize>,
    menu_open: bool,
    above_docks: bool,
    #[cfg(not(target_arch = "wasm32"))]
    detached_tabs: &'a std::collections::HashMap<u64, crate::app::tool_windows::WindowPlacement>,
    #[cfg(not(target_arch = "wasm32"))]
    drop_hover: Option<Option<usize>>,
) -> Element<'a, Message> {
    use crate::ui::style::{chrome, kit_metrics as km};
    let mut items: Vec<Element<'_, Message>> = Vec::new();
    let is_detached = |tab_id: u64| -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            detached_tabs.contains_key(&tab_id)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = tab_id;
            false
        }
    };
    let drag_targets: std::sync::Arc<[usize]> = tabs
        .iter()
        .enumerate()
        .filter_map(|(idx, tab)| (!tab.is_start && !is_detached(tab.id)).then_some(idx))
        .collect::<Vec<_>>()
        .into();

    // Start: a home tab pinned at the left, one click away (#3171).
    if let Some(start) = tabs.iter().position(|tab| tab.is_start) {
        items.push(start_tab_button(start, start == active_tab).into());
    }

    for (idx, tab) in tabs.iter().enumerate() {
        if tab.is_start || is_detached(tab.id) {
            continue;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if drop_hover == Some(Some(idx)) {
            items.push(drop_marker());
        }
        let has_other_drawings = tabs.iter().filter(|t| !t.is_start).count() > 1;
        items.push(drawing_tab(
            (idx, tab),
            idx == active_tab,
            hovered_tab == Some(idx),
            drag_targets.clone(),
            has_other_drawings,
        ));
    }

    #[cfg(not(target_arch = "wasm32"))]
    if drop_hover == Some(None) {
        items.push(drop_marker());
    }

    let new_btn = button(
        container(crate::ui::icons::tinted(
            crate::ui::icons::PLUS,
            km::STRIP_PLUS_ICON,
            chrome::tab_text,
        ))
        .center(Fill),
    )
    .on_press(Message::Tab(TabMsg::New))
    .width(iced::Length::Fixed(km::TAB_BUTTON_W))
    .height(iced::Length::Fixed(km::TAB_H))
    .padding(0)
    .style(tab_bar_button_style);
    items.push(new_btn.into());

    let menu_btn = button(
        container(crate::ui::icons::tinted(
            crate::ui::icons::MENU,
            km::TITLE_ICON,
            chrome::tab_text,
        ))
        .center(Fill),
    )
    .on_press(Message::DocTab(DocTabMsg::Menu(!menu_open, None)))
    .width(iced::Length::Fixed(km::TAB_BUTTON_W))
    .height(iced::Length::Fixed(km::TAB_H))
    .padding(0)
    .style(tab_bar_button_style);
    // Its menu is a layer of its own under the bar (`doc_tab_menu_layer`),
    // placed from where the button is drawn.
    let menu_btn = crate::ui::wrap_bar::PosReport::new(DOC_TAB_MENU_ID, menu_btn);

    let tabs_row = Row::with_children(items)
        .spacing(km::TAB_GAP)
        .align_y(iced::Center);
    let bar = tab_bar_row(tabs, active_tab, above_docks, tabs_row, menu_btn.into());
    #[cfg(not(target_arch = "wasm32"))]
    let dropping_here = drop_hover.is_some();
    #[cfg(target_arch = "wasm32")]
    let dropping_here = false;
    column![
        container(bar)
            .width(Fill)
            .style(move |theme: &Theme| container::Style {
                background: Some(Background::Color(if dropping_here {
                    chrome::open_panel(theme)
                } else {
                    chrome::strip(theme)
                })),
                ..Default::default()
            }),
        container(Space::new().width(Fill).height(km::TAB_LINE)).style(move |theme: &Theme| {
            container::Style {
                background: Some(Background::Color(if dropping_here {
                    theme.palette().primary.strong.color
                } else {
                    chrome::surface(theme)
                })),
                ..Default::default()
            }
        }),
    ]
    .into()
}

/// The home tab pinned at the left of the bar.
fn start_tab_button<'a>(start: usize, is_active: bool) -> button::Button<'a, Message> {
    use crate::ui::style::{chrome, kit_metrics as km};
    let home: fn(&Theme) -> Color = if is_active {
        chrome::strong
    } else {
        chrome::tab_text
    };
    button(
        container(crate::ui::icons::tinted(
            crate::ui::icons::HOME,
            km::TITLE_ICON,
            home,
        ))
        .center(Fill),
    )
    .on_press(Message::Tab(TabMsg::Switch(start)))
    .width(iced::Length::Fixed(km::TAB_BUTTON_W))
    .height(iced::Length::Fixed(km::TAB_H))
    .padding(0)
    .style(move |theme: &Theme, status| {
        let mut style = tab_bar_button_style(theme, status);
        if is_active {
            style.background = Some(Background::Color(chrome::surface(theme)));
        }
        style
    })
}

/// Where a dragged tab would land.
#[cfg(not(target_arch = "wasm32"))]
fn drop_marker<'a>() -> Element<'a, Message> {
    use crate::ui::style::kit_metrics as km;
    container(Space::new().width(3.0).height(km::TAB_H))
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(
                theme.palette().primary.strong.color,
            )),
            ..Default::default()
        })
        .into()
}

/// One drawing's tab: its name, its close button and its right-click menu.
fn drawing_tab<'a>(
    (idx, tab): (usize, &'a DocumentTab),
    is_active: bool,
    is_hovered: bool,
    drag_targets: std::sync::Arc<[usize]>,
    has_other_drawings: bool,
) -> Element<'a, Message> {
    use crate::ui::kit::menu;
    use crate::ui::style::{chrome, kit_metrics as km, text as ui_text};
    let tab_text: fn(&Theme) -> Color = if is_active {
        chrome::strong
    } else {
        chrome::tab_text
    };
    // The whole file name, always: no shortening, so no tooltip either.
    let name = tab.tab_display_name();
    let mut title = row![].spacing(km::TAB_INNER_GAP).align_y(iced::Center);
    if tab.dirty {
        title = title.push(menu::dot(km::DIRTY_DOT, tab_text));
    }
    title = title.push(
        text(name)
            .size(ui_text::UI)
            .line_height(ui_text::line())
            .wrapping(iced::widget::text::Wrapping::None),
    );
    // The row fills the tab's height so the name sits centred in it.
    let title_btn = button(title.height(Fill))
        .on_press(Message::Tab(TabMsg::Switch(idx)))
        .height(Fill)
        .padding(iced::Padding::ZERO.left(km::TAB_PAD_X))
        .style(move |theme: &Theme, _status| button::Style {
            text_color: tab_text(theme),
            ..Default::default()
        });
    let title_btn: Element<'_, Message> =
        crate::ui::wrap_bar::ReorderTab::document(idx, drag_targets, title_btn).into();
    let close: fn(&Theme) -> Color = if is_active {
        chrome::text
    } else {
        chrome::muted
    };
    // The same close button as a palette's title bar.
    let close_btn = crate::ui::dock::title_button(
        crate::ui::icons::tinted(crate::ui::icons::CLOSE, km::TITLE_ICON, close),
        Message::Tab(TabMsg::Close(tab.id)),
    );
    let tab_container = container(
        row![
            title_btn,
            Space::new().width(km::TAB_INNER_GAP),
            close_btn,
            Space::new().width(km::TOOL_GAP)
        ]
        .height(Fill)
        .align_y(iced::Center),
    )
    .height(iced::Length::Fixed(km::TAB_H))
    .style(move |theme: &Theme| container::Style {
        background: Some(Background::Color(if is_active {
            chrome::surface(theme)
        } else if is_hovered {
            chrome::open_panel(theme)
        } else {
            chrome::tab_inactive(theme)
        })),
        ..Default::default()
    });

    let has_current_path = tab.current_path.is_some();
    let tab_id = tab.id;
    // Resting on the tab lists its layouts, in a layer of its own
    // under the bar (`doc_tab_layouts_layer`). The tab shows the whole
    // file name, so it carries no tooltip.
    let tab_element: Element<'_, Message> = crate::ui::wrap_bar::PosReport::owned(
        format!("DOC_TAB:{idx}"),
        ContextMenu::new(tab_container, move || {
            doc_tab_context_menu(idx, tab_id, has_current_path, has_other_drawings)
        }),
    )
    .into();
    let tab_element = mouse_area(tab_element)
        .on_enter(Message::DocTab(DocTabMsg::Hover(Some(idx))))
        .on_exit(Message::DocTab(DocTabMsg::Hover(None)))
        // A middle click closes the tab, as in a browser.
        .on_middle_press(Message::Tab(TabMsg::Close(tab.id)));
    container(tab_element).id(doc_tab_id(tab.id)).into()
}

/// The tabs, the bar's empty part and its menu button.
fn tab_bar_row<'a>(
    tabs: &'a [DocumentTab],
    active_tab: usize,
    above_docks: bool,
    tabs_row: Row<'a, Message>,
    menu_btn: Element<'a, Message>,
) -> Row<'a, Message> {
    use crate::ui::kit::menu;
    use crate::ui::style::kit_metrics as km;
    if above_docks {
        // Across the window: the tabs wrap onto more lines when they
        // overflow (the docks start under the bar, whatever its height).
        // The empty part of the bar, after the tabs, opens the same menu at
        // the pointer; it fills what is left of the row.
        let empty = ContextMenu::new(
            container(Space::new())
                .width(Fill)
                .height(iced::Length::Fixed(km::TAB_H)),
            move || menu::view(doc_tab_menu_items(tabs, active_tab, above_docks)),
        );
        row![
            tabs_row.wrap().vertical_spacing(km::TAB_GAP),
            empty,
            menu_btn
        ]
        .align_y(iced::alignment::Vertical::Top)
    } else {
        // Between the docks: one line, its height part of the docks'
        // workspace (`dock_workspace_size`). Tabs past the end scroll
        // sideways and are all listed in the ☰ menu; switching to one
        // brings it into view (`show_doc_tab`). A right-click on the
        // bar outside a tab opens that menu at the pointer.
        // The bar's menu lies under the tabs: a right-click on a tab is taken
        // by the tab and opens only the tab's own menu.
        let empty = ContextMenu::new(
            container(Space::new())
                .width(Fill)
                .height(iced::Length::Fixed(km::TAB_H)),
            move || menu::view(doc_tab_menu_items(tabs, active_tab, above_docks)),
        );
        let tabs_row = crate::ui::wrap_bar::PosReport::scrolled(
            crate::ui::wrap_bar::DOC_TABS_SCROLLED_ID,
            tabs_row,
        );
        let strip = scrollable(tabs_row)
            .id(DOC_TABS_SCROLL_ID)
            .direction(iced::widget::scrollable::Direction::Horizontal(
                iced::widget::scrollable::Scrollbar::new()
                    .width(0.0)
                    .scroller_width(0.0),
            ))
            .width(Fill)
            .height(iced::Length::Fixed(km::TAB_H));
        row![stack![empty, strip], menu_btn].align_y(iced::alignment::Vertical::Top)
    }
}
