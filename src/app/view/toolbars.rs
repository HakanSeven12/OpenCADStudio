//! The toolbar bands around the drawing area: top, bottom, left and right,
//! outside the docked palettes.

use iced::widget::{column, row};
use iced::{Element, Length};

use crate::app::OpenCADStudio;
use crate::ui::message::Message;
use crate::ui::toolbars::band::{band, Ctx};
use crate::ui::toolbars::{floating, Gesture, Side};

impl OpenCADStudio {
    /// `center` (the drawing, with its tabs and the command line) with the
    /// docked toolbar bands round it, inside the docked pallets: the top
    /// and bottom bands run its full width, the side bands between them.
    pub(in crate::app) fn with_toolbar_bands<'a>(
        &'a self,
        center: Element<'a, Message>,
    ) -> Element<'a, Message> {
        let layout = self.toolbar_layout();
        // The area the bands sit in, bands included, for drops: a drop is
        // measured from the window's edge, so a pointer over a band lands
        // in it. Reported even with no band.
        // One shape with or without bands (an empty space where a band is
        // not), so the drawing area keeps its place in the widget tree and
        // its state (the command line's focus) when a band comes or goes.
        let none = || -> Element<'a, Message> { iced::widget::Space::new().into() };
        let framed = |[top, left, right, bottom]: [Option<Element<'a, Message>>; 4],
                      center: Element<'a, Message>|
         -> Element<'a, Message> {
            let middle = row![
                left.unwrap_or_else(none),
                center,
                right.unwrap_or_else(none)
            ]
            .width(Length::Fill)
            .height(Length::Fill);
            let stack = column![
                top.unwrap_or_else(none),
                middle,
                bottom.unwrap_or_else(none)
            ]
            .width(Length::Fill)
            .height(Length::Fill);
            crate::ui::wrap_bar::PosReport::owned(crate::ui::toolbars::AREA_ID.to_string(), stack)
                .into()
        };
        if !self.toolbars_visible() || layout.shown.is_empty() {
            return framed([None, None, None, None], center);
        }
        let controls =
            |kind, width, alias: &str, vertical| self.toolbar_control(kind, width, alias, vertical);
        let ctx = self.toolbar_ctx(&layout, &controls);
        // The bands run along the drawing area, inside the docked pallets;
        // the side bands between the top and bottom ones, as a drop
        // measures them.
        let room = crate::ui::wrap_bar::recent_bounds(crate::ui::toolbars::AREA_ID).unwrap_or(
            iced::Rectangle::new(
                iced::Point::ORIGIN,
                iced::Size::new(self.win_size.0, self.win_size.1),
            ),
        );
        let width = room.width;
        let lengths = crate::ui::toolbars::band::lengths(ctx.cui, ctx.size);
        let spans = layout.band_spans(
            room,
            crate::ui::style::toolbar_metrics::row_thickness(ctx.size),
            ctx.held_rows,
            &lengths,
        );
        let side_len = spans[Side::Left.index()].1;
        framed(
            [
                band(&ctx, Side::Top, width),
                band(&ctx, Side::Left, side_len),
                band(&ctx, Side::Right, side_len),
                band(&ctx, Side::Bottom, width),
            ],
            center,
        )
    }

    /// What the toolbar views read.
    fn toolbar_ctx<'a, 'l>(
        &'a self,
        layout: &'l crate::ui::toolbars::ToolbarLayout,
        controls: &'l crate::ui::toolbars::controls::ControlView<'a>,
    ) -> Ctx<'a, 'l>
    where
        'a: 'l,
    {
        Ctx {
            cui: self.cui.resolved(),
            layout,
            size: self.toolbar_button_size(),
            flyout_last: &self.prefs.flyout_last,
            tint: self
                .toolbars_ui
                .gesture
                .as_ref()
                .and_then(|g| g.dock_side()),
            controls,
            held_rows: self
                .toolbars_ui
                .gesture
                .as_ref()
                .map_or([0; 4], |g| g.held_rows()),
            busy_flyout: self.busy_flyout(),
        }
    }

    /// The flyout button held down, else the one whose list is open.
    fn busy_flyout(&self) -> Option<&crate::ui::toolbars::FlyoutKey> {
        let ui = &self.toolbars_ui;
        ui.hold
            .as_ref()
            .map(|hold| &hold.key)
            .or(ui.open_flyout.as_ref())
    }

    /// The floating toolbars over the drawing and the palettes; while one is
    /// moved or reshaped, a layer over all of them that follows the pointer.
    pub(in crate::app) fn toolbar_float_layer(&self) -> Element<'_, Message> {
        let empty = || iced::widget::Space::new().width(0).height(0).into();
        let gesture = self.toolbars_ui.gesture.as_ref().map(|gesture| {
            floating::gesture_layer(match gesture {
                Gesture::Drag { .. } => iced::mouse::Interaction::Grabbing,
                Gesture::Resize {
                    edge: crate::ui::toolbars::Edge::Right,
                    ..
                } => iced::mouse::Interaction::ResizingHorizontally,
                Gesture::Resize { .. } => iced::mouse::Interaction::ResizingVertically,
            })
        });
        if !self.toolbars_visible() {
            return empty();
        }
        let layout = self.toolbar_layout();
        let controls =
            |kind, width, alias: &str, vertical| self.toolbar_control(kind, width, alias, vertical);
        let ctx = self.toolbar_ctx(&layout, &controls);
        let window = iced::Rectangle::new(
            iced::Point::ORIGIN,
            iced::Size::new(self.win_size.0, self.win_size.1),
        );
        let mut layers: Vec<Element<'_, Message>> = Vec::new();
        layers.extend(floating::layer(&ctx, window));
        layers.extend(self.open_flyout_layer(&layout));
        if let Some(menu) = &self.toolbars_ui.menu {
            let items = crate::ui::toolbars::menu::items(
                crate::ui::toolbars::menu::groups(self.cui.resolved(), &self.cui.partial_groups()),
                &layout,
                &self.toolbar_menu_state(),
                menu.toolbar.clone(),
                &menu.open,
                crate::ui::kit::menu::rows_within(self.win_size.1),
            );
            layers.push(crate::ui::toolbars::menu::popup(
                items,
                menu.at,
                iced::Size::new(self.win_size.0, self.win_size.1),
            ));
        }
        layers.extend(gesture);
        match layers.len() {
            0 => empty(),
            1 => layers.remove(0),
            _ => iced::widget::stack(layers)
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
        }
    }

    /// The open flyout: its tools as a strip against its button, across
    /// the toolbar's direction, over a layer that closes it on a press
    /// elsewhere.
    fn open_flyout_layer(
        &self,
        layout: &crate::ui::toolbars::ToolbarLayout,
    ) -> Option<Element<'_, Message>> {
        use crate::ui::cui::ToolbarItem;
        use crate::ui::toolbars::{Msg, Placement};
        let key = self.toolbars_ui.open_flyout.as_ref()?;
        let cui = self.cui.resolved();
        let flyout = cui
            .toolbar(&key.toolbar)?
            .items
            .iter()
            .find_map(|item| match item {
                ToolbarItem::Flyout(flyout) if flyout.id == key.flyout => Some(flyout),
                _ => None,
            })?;
        let at = crate::ui::wrap_bar::recent_bounds(&key.bounds_id())?;
        let size = self.toolbar_button_size();
        let side = match layout.placement(&key.toolbar) {
            Some(Placement::Docked { side, .. }) => side,
            // A floating toolbar runs across: the strip drops down.
            _ => Side::Top,
        };
        // Across the toolbar: a strip across beside a side toolbar, a strip
        // down under (or above) a top or bottom one.
        let horizontal = !side.horizontal();
        let strip = crate::ui::toolbars::button::flyout_strip(cui, key, flyout, size, horizontal)?;
        let count = cui.toolbar(&flyout.target).map_or(0, |target| {
            target
                .items
                .iter()
                .filter(|item| matches!(item, ToolbarItem::Tool(_)))
                .count()
        });
        let border = crate::ui::style::toolbar_metrics::FLOAT_BORDER;
        let run = count as f32 * crate::ui::style::toolbar_metrics::button(size) + 2.0 * border;
        let (x, y) = flyout_strip_at(side, at, run, border);
        let dismiss = iced::widget::mouse_area(
            iced::widget::Space::new()
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .on_press(Message::Toolbars(Msg::FlyoutClose))
        .on_right_press(Message::Toolbars(Msg::FlyoutClose));
        Some(
            iced::widget::stack![
                dismiss,
                iced::widget::pin(strip)
                    .x(x)
                    .y(y)
                    .width(Length::Fill)
                    .height(Length::Fill),
            ]
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
        )
    }

    /// Control `kind` of toolbar `alias`: the ribbon's list, or a button
    /// opening it when `vertical`.
    pub(super) fn toolbar_control(
        &self,
        kind: crate::ui::cui::ControlKind,
        width: Option<u16>,
        alias: &str,
        vertical: bool,
    ) -> Element<'_, Message> {
        use crate::ui::toolbars::controls::ribbon_list;
        let size = self.toolbar_button_size();
        let control_len = |kind, size, vertical| {
            crate::ui::toolbars::controls::control_len(kind, width, size, vertical)
        };
        match ribbon_list(kind) {
            Some(list) => {
                let width = control_len(kind, size, vertical);
                iced::widget::container(self.ribbon.toolbar_list(list, alias, width, vertical))
                    .center_y(Length::Fixed(crate::ui::style::toolbar_metrics::button(
                        size,
                    )))
                    .into()
            }
            None => {
                use crate::ui::cui::ControlKind;
                let tab = &self.tabs[self.active_tab];
                let element = match kind {
                    ControlKind::UndoList => {
                        self.ribbon
                            .toolbar_history(true, alias, tab.history.undo_stack.len())
                    }
                    ControlKind::RedoList => {
                        self.ribbon
                            .toolbar_history(false, alias, tab.history.redo_stack.len())
                    }
                    ControlKind::SwitchWindows | ControlKind::UserInterface => {
                        iced::widget::Space::new().width(0).height(0).into()
                    }
                    // The text find and height boxes, the text layer list and
                    // the xref fading row: the ribbon's own widgets.
                    ControlKind::TextFind | ControlKind::TextHeight | ControlKind::XrefFade
                        if !vertical =>
                    {
                        self.ribbon
                            .control_widget(kind, control_len(kind, size, false))
                            .unwrap_or_else(|| iced::widget::Space::new().into())
                    }
                    _ => {
                        let id = crate::ui::toolbars::controls::control_id(kind, alias);
                        let open = self.toolbars_ui.open_list.as_deref() == Some(id.as_str());
                        let list = self.toolbar_list_control(kind, id, open);
                        crate::ui::toolbars::controls::list_control(
                            list,
                            open,
                            control_len(kind, size, false),
                            vertical,
                            size,
                        )
                    }
                };
                iced::widget::container(element)
                    .center_y(Length::Fixed(crate::ui::style::toolbar_metrics::button(
                        size,
                    )))
                    .into()
            }
        }
    }

    /// The lists the app fills from the drawing for the Quick Access Toolbar
    /// and the ribbon's panels, as a toolbar's, each with whether it is open.
    pub(in crate::app) fn qat_app_lists(
        &self,
    ) -> Vec<(crate::ui::toolbars::controls::ListControl, bool)> {
        use crate::ui::toolbars::controls::{ribbon_app_list_id, RIBBON_APP_LISTS};
        let ribbon = RIBBON_APP_LISTS.iter().map(|(kind, _)| {
            let id = ribbon_app_list_id(*kind);
            let open = self.toolbars_ui.open_list.as_deref() == Some(id.as_str());
            (self.toolbar_list_control(*kind, id, open), open)
        });
        self.ribbon
            .qat_app_kinds()
            .into_iter()
            .map(|(kind, id)| {
                let open = self.toolbars_ui.open_list.as_deref() == Some(id.as_str());
                (self.toolbar_list_control(kind, id, open), open)
            })
            .chain(ribbon)
            .collect()
    }

    /// What a toolbar's own list control `kind` (id `id`) shows, and while
    /// `open`, what it offers.
    pub(in crate::app) fn toolbar_list_control(
        &self,
        kind: crate::ui::cui::ControlKind,
        id: String,
        open: bool,
    ) -> crate::ui::toolbars::controls::ListControl {
        use crate::ui::cui::ControlKind;
        use crate::ui::toolbars::controls::ListControl;
        let tab = &self.tabs[self.active_tab];
        let doc = &tab.scene.session.document;
        // Only an open list reads its items.
        let offer = |items: &dyn Fn() -> Vec<(String, String)>| {
            if open {
                items()
            } else {
                Vec::new()
            }
        };
        match kind {
            ControlKind::NamedView => ListControl {
                id,
                shown: crate::tr!("toolbar", "control-named-view"),
                items: offer(&|| {
                    named_rows(
                        doc.views.iter().map(|view| view.name.clone()).collect(),
                        "-VIEW >RESTORE ",
                    )
                }),
                current: None,
                icon: crate::ui::command_table::command_icon("VIEW"),
                tip: crate::tr!("toolbar", "control-named-view"),
                enabled: true,
            },
            ControlKind::Ucs => self.ucs_list(id, open),
            ControlKind::SwitchWindows => self.windows_list(id, open),
            ControlKind::Workspace => {
                let current = self.workspace_name();
                let workspaces = &self.cui.resolved().workspaces;
                ListControl {
                    id,
                    shown: crate::ui::cui::workspace_title(&current),
                    items: offer(&|| {
                        workspaces
                            .iter()
                            .map(|w| {
                                (
                                    crate::ui::cui::workspace_title(&w.name),
                                    format!("WSCURRENT {}", w.name),
                                )
                            })
                            .collect()
                    }),
                    current: workspaces
                        .iter()
                        .position(|w| w.name.eq_ignore_ascii_case(&current)),
                    icon: crate::ui::icons::builtin_icon("ui/layout_toolbar"),
                    tip: crate::tr!("toolbar", "control-workspace"),
                    enabled: true,
                }
            }
            ControlKind::ViewportScale => {
                let in_layout = tab.scene.session.current_layout != "Model"
                    && tab.scene.session.active_viewport.is_some();
                ListControl {
                    id,
                    shown: crate::tr!("toolbar", "control-viewport-scale"),
                    items: offer(&viewport_scales),
                    current: None,
                    icon: crate::ui::command_table::command_icon("ZOOM WINDOW"),
                    tip: crate::tr!("toolbar", "control-viewport-scale"),
                    enabled: in_layout,
                }
            }
            ControlKind::VisualStyle => {
                use crate::modules::view::visual_style::VISUAL_STYLES;
                let mode = tab.scene.active_model_tile_render_mode();
                let current = VISUAL_STYLES.iter().position(|style| style.mode == mode);
                ListControl {
                    id,
                    shown: crate::t!(crate::modules::view::visual_style::label_for(mode))
                        .into_owned(),
                    items: offer(&|| {
                        VISUAL_STYLES
                            .iter()
                            .map(|style| {
                                (
                                    crate::t!(style.label).into_owned(),
                                    style.command.to_string(),
                                )
                            })
                            .collect()
                    }),
                    current,
                    icon: current.and_then(|k| match VISUAL_STYLES[k].icon {
                        crate::modules::IconKind::Svg(bytes) => Some(bytes),
                        _ => None,
                    }),
                    tip: crate::tr!("toolbar", "control-visual-style"),
                    enabled: true,
                }
            }
            // Plot styles follow the colour (colour-dependent plot style
            // tables): the control shows that, greyed.
            _ => ListControl {
                id,
                shown: crate::tr!("toolbar", "control-plot-style-by-color"),
                tip: crate::tr!("toolbar", "control-plot-style-follows-color"),
                enabled: false,
                ..ListControl::default()
            },
        }
    }

    /// The saved UCSs, after World, with the one in use.
    fn ucs_list(&self, id: String, open: bool) -> crate::ui::toolbars::controls::ListControl {
        let tab = &self.tabs[self.active_tab];
        let doc = &tab.scene.session.document;
        let world = crate::t!("World").into_owned();
        let mut items = Vec::new();
        if open {
            items.push((world.clone(), "UCS WORLD".to_string()));
            items.extend(named_rows(
                doc.ucss.iter().map(|ucs| ucs.name.clone()).collect(),
                "UCS ",
            ));
        }
        // The saved UCS in use; one that was moved or turned since
        // has no name of its own.
        let saved = tab.active_ucs.as_ref().and_then(|active| {
            doc.ucss
                .get(&active.name)
                .filter(|saved| same_ucs(active, saved))
                .map(|saved| saved.name.clone())
        });
        let current = match (&tab.active_ucs, &saved) {
            (None, _) => Some(0),
            (Some(_), Some(name)) => items
                .iter()
                .skip(1)
                .position(|(label, _)| label == name)
                .map(|at| at + 1),
            (Some(_), None) => None,
        };
        crate::ui::toolbars::controls::ListControl {
            id,
            shown: match &tab.active_ucs {
                None => world,
                Some(_) => saved.unwrap_or_else(|| crate::t!("Unnamed").into_owned()),
            },
            items,
            current,
            icon: crate::ui::icons::builtin_icon("ucs_icon"),
            tip: crate::tr!("toolbar", "control-ucs"),
            enabled: true,
        }
    }

    /// The open drawings, each by its place among the tabs
    /// (`Msg::ListPick`).
    fn windows_list(&self, id: String, open: bool) -> crate::ui::toolbars::controls::ListControl {
        let drawings = || {
            let tabs = self.tabs.iter().enumerate();
            tabs.filter(|(_, tab)| !tab.is_start)
        };
        let items = if open {
            drawings()
                .map(|(at, tab)| (tab.tab_display_name(), at.to_string()))
                .collect()
        } else {
            Vec::new()
        };
        crate::ui::toolbars::controls::ListControl {
            id,
            shown: self.tabs[self.active_tab].tab_display_name(),
            items,
            current: drawings().position(|(at, _)| at == self.active_tab),
            icon: None,
            tip: crate::tr!("ribbon-menu", "switch-windows"),
            enabled: true,
        }
    }
}

/// A row for each of `names`, A to Z, that runs `prefix` and the name; a
/// name from an attached drawing is left out.
fn named_rows(mut names: Vec<String>, prefix: &str) -> Vec<(String, String)> {
    names.retain(|name| !name.is_empty() && !name.contains('|'));
    names.sort_by_key(|name| name.to_lowercase());
    names
        .into_iter()
        .map(|name| (name.clone(), format!("{prefix}{name}")))
        .collect()
}

/// Whether two UCSs have the same origin and axes.
fn same_ucs(one: &document::tables::Ucs, other: &document::tables::Ucs) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0);
    [
        (one.origin, other.origin),
        (one.x_axis, other.x_axis),
        (one.y_axis, other.y_axis),
    ]
    .iter()
    .all(|(a, b)| near(a.x, b.x) && near(a.y, b.y) && near(a.z, b.z))
}

/// The viewport scales a toolbar's list offers, each with the zoom that
/// sets it.
fn viewport_scales() -> Vec<(String, String)> {
    [1u32, 2, 5, 10, 20, 25, 50, 100, 200, 250, 500, 1000]
        .iter()
        .map(|n| (format!("1:{n}"), format!("ZOOM {}XP", 1.0 / f64::from(*n))))
        .chain(
            [2u32, 5, 10]
                .iter()
                .map(|n| (format!("{n}:1"), format!("ZOOM {n}XP"))),
        )
        .collect()
}

/// Where an open flyout's strip (`run` px long) goes against its button at
/// `at`, on a toolbar docked at `side` (floating: `Side::Top`): to the right
/// of a left toolbar, to the left of a right one, under a top one and above
/// a bottom one, its first tool lined up with the button.
pub(in crate::app) fn flyout_strip_at(
    side: Side,
    at: iced::Rectangle,
    run: f32,
    border: f32,
) -> (f32, f32) {
    match side {
        Side::Left => (at.x + at.width, at.y - border),
        Side::Right => (at.x - run, at.y - border),
        Side::Top => (at.x - border, at.y + at.height),
        Side::Bottom => (at.x - border, at.y - run),
    }
}
impl OpenCADStudio {
    /// What the toolbars' right-click menu shows besides the toolbars: the
    /// palettes, the workspaces and the bars.
    pub(in crate::app) fn toolbar_menu_state(&self) -> crate::ui::toolbars::menu::MenuState {
        use crate::ui::dock::PanelId;
        let edit_session = self
            .tabs
            .get(self.active_tab)
            .is_some_and(|tab| tab.active_block_edit_session().is_some());
        let panels = PanelId::ALL
            .iter()
            .filter(|p| {
                !matches!(**p, PanelId::AuthoringPalettes | PanelId::ParametersManager)
                    || edit_session
            })
            .map(|p| {
                (
                    crate::t!(p.title()).into_owned(),
                    *p,
                    self.dock_panel_visible(*p),
                )
            })
            .collect();
        let workspaces = self.cui.resolved().switch_items();
        crate::ui::toolbars::menu::MenuState {
            panels,
            workspaces,
            workspace: self.workspace_name(),
            menu_bar: self.prefs.show_menu_bar,
            status_bar: !self.prefs.status_bar_hidden,
            size: self.toolbar_button_size(),
            lockui: self.prefs.lockui,
        }
    }
}
