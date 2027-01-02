//! The layout tabs in the real view: a Ctrl+click and a Shift+click on them,
//! and the menu of one of several selected tabs.

use super::*;
use crate::app::ModalKind;
use iced_test::core::{mouse, shell, widget, window};
use iced_test::runtime::user_interface::{Cache, UserInterface};
use iced_test::Selector;

const SHEETS: [&str; 3] = ["North", "East", "South"];

/// The layouts of [`SHEETS`], North open.
fn sheets_app() -> OpenCADStudio {
    let mut app = dock_app();
    let _ = app.update(Message::Tab(TabMsg::New));
    app.panels_shown.show_layout_tabs = true;
    for name in SHEETS {
        let _ = app.create_layout_named(Some(name.into()));
    }
    let _ = app.update_root(Message::Layout(LayoutMsg::Switch("North".into())));
    app
}

fn press_and_release(button: mouse::Button) -> [iced::Event; 2] {
    [
        iced::Event::Mouse(mouse::Event::ButtonPressed(button)),
        iced::Event::Mouse(mouse::Event::ButtonReleased(button)),
    ]
}

fn selected(app: &OpenCADStudio) -> Vec<String> {
    let tab = &app.tabs[app.active_tab];
    tab.layout_selection.names(&tab.scene.layout_names())
}

/// The real view, kept from event to event, so a tab's menu stays open.
struct LiveView {
    renderer: iced::Renderer,
    cache: Option<Cache>,
}

impl LiveView {
    fn new() -> Self {
        Self {
            renderer: headless_renderer(),
            cache: Some(Cache::default()),
        }
    }

    /// Right clicks the tab `name`.
    fn of(app: &mut OpenCADStudio, name: &str) -> Self {
        let at = find_in_view(app, name);
        let mut menu = Self::new();
        menu.click(app, mouse::Button::Right, at);
        menu
    }

    /// What the click sends reaches the app before the view is built again.
    fn click(&mut self, app: &mut OpenCADStudio, button: mouse::Button, at: iced::Point) {
        for event in press_and_release(button) {
            self.send(app, event, at);
        }
    }

    fn send(&mut self, app: &mut OpenCADStudio, event: iced::Event, at: iced::Point) {
        {
            let mut messages = Vec::new();
            let cache = self.cache.take().unwrap();
            let mut ui =
                UserInterface::build(app.view_main(), VIEW_SIZE, cache, &mut self.renderer);
            let _ = ui.update(
                &window::Headless,
                &shell::Waker::noop(),
                &[event],
                mouse::Cursor::Available(at),
                &mut self.renderer,
                &mut messages,
            );
            self.cache = Some(ui.into_cache());
            for message in messages {
                let _ = app.update_root(message);
            }
        }
    }

    /// Where the tab `name` is. Drawn first: the tabs tell it as they draw.
    fn tab(&mut self, app: &OpenCADStudio, name: &str) -> iced::Point {
        let cache = self.cache.take().unwrap();
        let mut ui = UserInterface::build(app.view_main(), VIEW_SIZE, cache, &mut self.renderer);
        let theme = &app.theme.active_theme;
        let text_color = theme.palette().background.base.text;
        ui.draw(
            &mut self.renderer,
            theme,
            &iced_test::core::renderer::Style { text_color },
            mouse::Cursor::Unavailable,
        );
        self.cache = Some(ui.into_cache());
        let key = format!("{}:{name}", crate::ui::statusbar::LAYOUT_TAB_KEY);
        let bounds = crate::ui::wrap_bar::fresh_bounds(&key);
        bounds.unwrap_or_else(|| panic!("no tab {name}")).center()
    }

    /// Where the row `label` is, if the menu has it.
    fn row(&mut self, app: &OpenCADStudio, label: &str) -> Option<iced::Point> {
        let cache = self.cache.take().unwrap();
        let mut ui = UserInterface::build(app.view_main(), VIEW_SIZE, cache, &mut self.renderer);
        let mut find = Selector::find(label);
        ui.operate(&self.renderer, &mut widget::operation::black_box(&mut find));
        self.cache = Some(ui.into_cache());
        match widget::Operation::finish(&find) {
            widget::operation::Outcome::Some(Some(target)) => {
                target.visible_bounds().map(|bounds| bounds.center())
            }
            _ => None,
        }
    }
}

/// Which of `labels` the menu of the tab `name` shows.
fn menu_rows<'a>(app: &mut OpenCADStudio, name: &str, labels: &[&'a str]) -> Vec<&'a str> {
    let mut menu = LiveView::of(app, name);
    let shown = |label: &&str| menu.row(app, label).is_some();
    labels.iter().copied().filter(shown).collect()
}

/// North and South selected, and the row `label` of South's menu clicked.
fn choose(label: &str) -> OpenCADStudio {
    let mut app = sheets_app();
    app.keys.ctrl_down = true;
    let _ = app.update_root(Message::Layout(LayoutMsg::TabPress("South".into())));
    app.keys.ctrl_down = false;
    let mut menu = LiveView::of(&mut app, "South");
    let at = menu
        .row(&app, label)
        .unwrap_or_else(|| panic!("{label} not found"));
    menu.click(&mut app, mouse::Button::Left, at);
    app
}

fn sheets(app: &OpenCADStudio) -> Vec<String> {
    let names = app.tabs[app.active_tab].scene.layout_names();
    let ours = |name: &String| SHEETS.iter().any(|sheet| name.starts_with(sheet));
    names.into_iter().filter(ours).collect()
}

#[test]
fn clicks_on_the_tabs_select_and_open() {
    with_stack(|| {
        let mut app = sheets_app();
        let click = press_and_release(mouse::Button::Left);

        let south = find_in_view(&app, "South");
        app.keys.ctrl_down = true;
        drive_view(&mut app, south, &click);
        app.keys.ctrl_down = false;
        assert_eq!(selected(&app), ["North", "South"]);

        let east = find_in_view(&app, "East");
        app.keys.shift_down = true;
        drive_view(&mut app, east, &click);
        app.keys.shift_down = false;
        assert_eq!(selected(&app), ["East", "South"]);
        assert_eq!(
            app.tabs[app.active_tab].scene.session.current_layout,
            "North"
        );

        drive_view(&mut app, east, &click);
        assert!(selected(&app).is_empty());
        assert_eq!(
            app.tabs[app.active_tab].scene.session.current_layout,
            "East"
        );
    });
}

#[test]
fn the_menu_of_a_selected_tab_acts_on_all_of_them() {
    with_stack(|| {
        let mut app = sheets_app();
        for sheet in ["East", "South"] {
            app.keys.ctrl_down = true;
            let _ = app.update_root(Message::Layout(LayoutMsg::TabPress(sheet.into())));
        }
        app.keys.ctrl_down = false;
        let _ = app.update_root(Message::Layout(LayoutMsg::TabPress("North".into())));
        app.keys.ctrl_down = true;
        let _ = app.update_root(Message::Layout(LayoutMsg::TabPress("South".into())));
        app.keys.ctrl_down = false;
        assert_eq!(selected(&app), ["North", "South"]);

        let all = [
            "Duplicate Selected Layouts (2)",
            "Delete Selected Layouts (2)",
            "Page Setup for Selected Layouts (2)...",
            "Plot Selected Layouts (2)...",
            "Export Selected Layouts to Model (2)...",
        ];
        let rows = [&["Copy", "Duplicate", "Delete"], &all[..]].concat();
        assert_eq!(menu_rows(&mut app, "South", &rows), all);
        assert_eq!(selected(&app), ["North", "South"]);

        assert_eq!(menu_rows(&mut app, "East", &rows), ["Duplicate", "Delete"]);
        assert!(selected(&app).is_empty(), "the menu is East's alone");
    });
}

#[test]
fn each_row_does_what_it_says() {
    with_stack(|| {
        let app = choose("Delete Selected Layouts (2)");
        assert_eq!(sheets(&app), ["East"]);

        let app = choose("Duplicate Selected Layouts (2)");
        let copied = ["North", "East", "South", "North (2)", "South (2)"];
        assert_eq!(sheets(&app), copied);

        let app = choose("Plot Selected Layouts (2)...");
        assert!(app.dialog_open(ModalKind::PrintAll));
        let list = app.print_all.print_all_layouts.iter();
        let ticked: Vec<_> = list.filter(|(_, on)| *on).map(|(name, _)| name).collect();
        assert_eq!(ticked, ["North", "South"]);

        let app = choose("Page Setup for Selected Layouts (2)...");
        assert!(app.dialog_open(ModalKind::Plot));
        assert_eq!(app.page_setup_layouts(), ["North", "South"]);
        let open = &app.tabs[app.active_tab].scene.session.current_layout;
        assert_eq!(open, "South", "the one that was clicked");
    });
}

/// The page setup window says which layouts it changes, and only while they
/// are several.
#[test]
fn the_page_setup_window_names_its_layouts() {
    with_stack(|| {
        let mut app = sheets_app();
        let all = ["North", "South"].map(String::from).to_vec();
        let _ = app.update_root(Message::Layout(LayoutMsg::PageSetupMany {
            clicked: "North".into(),
            all,
        }));
        assert!(try_find_in_view(&app, "Applies to: North, South").is_some());
        let _ = app.on_plot_dialog_open();
        assert!(try_find_in_view(&app, "Applies to: North, South").is_none());
    });
}

/// A right click on Model, which cannot be selected, ends the selection too.
#[test]
fn a_right_click_on_model_clears() {
    with_stack(|| {
        let mut app = sheets_app();
        app.keys.ctrl_down = true;
        let _ = app.update_root(Message::Layout(LayoutMsg::TabPress("South".into())));
        app.keys.ctrl_down = false;
        assert_eq!(selected(&app), ["North", "South"]);
        let mut view = LiveView::new();
        let model = view.tab(&app, "Model");
        view.click(&mut app, mouse::Button::Right, model);
        assert!(selected(&app).is_empty());
    });
}

/// The hand that selects may slip: with Ctrl or Shift held no tab moves.
#[test]
fn only_a_plain_press_drags_a_tab() {
    use iced::keyboard::{self, Modifiers};
    with_stack(|| {
        for (held, moved) in [
            (Modifiers::empty(), true),
            (Modifiers::COMMAND, false),
            (Modifiers::SHIFT, false),
        ] {
            let mut app = sheets_app();
            let mut view = LiveView::new();
            let (north, south) = (view.tab(&app, "North"), view.tab(&app, "South"));
            view.send(
                &mut app,
                iced::Event::Keyboard(keyboard::Event::ModifiersChanged(held)),
                north,
            );
            let [press, release] = press_and_release(mouse::Button::Left);
            view.send(&mut app, press, north);
            let onto = iced::Event::Mouse(mouse::Event::CursorMoved { position: south });
            view.send(&mut app, onto, south);
            view.send(&mut app, release, south);
            assert_eq!(sheets(&app) != SHEETS, moved, "{held:?}");
        }
    });
}
