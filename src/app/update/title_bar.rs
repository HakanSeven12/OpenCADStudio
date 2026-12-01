//! The app's own title bar over the ribbon: moving, maximizing, minimizing
//! and closing the main window, and resizing it from its edges.

use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::ui::title_bar::{DoubleClick, TitleBarMsg};
use crate::ui::messages::WindowMsg;

impl OpenCADStudio {
    pub(in crate::app) fn on_title_bar(&mut self, msg: TitleBarMsg) -> Task<Message> {
        let Some(id) = self.windows.main_window else {
            return Task::none();
        };
        match msg {
            TitleBarMsg::Press => {
                self.windows.title_bar_pressed = true;
                Task::none()
            }
            // The first move of a press hands the drag to the system, which
            // also snaps the window to the screen's edges.
            TitleBarMsg::Move if self.windows.title_bar_pressed => {
                self.windows.title_bar_pressed = false;
                iced::window::drag(id)
            }
            TitleBarMsg::Move => Task::none(),
            TitleBarMsg::Release => {
                self.windows.title_bar_pressed = false;
                Task::none()
            }
            TitleBarMsg::DoubleClick => {
                self.windows.title_bar_pressed = false;
                match crate::ui::title_bar::double_click() {
                    DoubleClick::Maximize => self.on_title_bar(TitleBarMsg::ToggleMaximize),
                    DoubleClick::Minimize => iced::window::minimize(id, true),
                    DoubleClick::Nothing => Task::none(),
                }
            }
            TitleBarMsg::ToggleMaximize => {
                self.windows.title_bar_pressed = false;
                self.windows.main_maximized = !self.windows.main_maximized;
                iced::window::toggle_maximize(id)
            }
            TitleBarMsg::Minimize => iced::window::minimize(id, true),
            // As the system's ✕: unsaved drawings are asked about first.
            TitleBarMsg::Close => self.update(Message::Window(WindowMsg::CloseRequested(id))),
            TitleBarMsg::Resize(direction) => iced::window::drag_resize(id, direction),
            TitleBarMsg::Maximized(maximized) => {
                self.windows.main_maximized = maximized;
                Task::none()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::window::options::OptionsMsg;
    use crate::app::{Message, OpenCADStudio};
    use crate::ui::title_bar::TitleBarMsg;

    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.windows.main_window = Some(iced::window::Id::unique());
        // As in the app, where the ribbon reads it from `title_bar::drawn`.
        app.ribbon.set_in_title_bar(app.draws_title_bar());
        app
    }

    #[test]
    fn the_window_frame_builds_under_a_dialog_and_maximized() {
        let mut app = app();
        for maximized in [true, false] {
            app.windows.main_maximized = maximized;
            std::hint::black_box(app.view_main());
            let _ = app.update_root(Message::Options(OptionsMsg::Open));
            std::hint::black_box(app.view_main());
            let _ = app.update_root(Message::Options(OptionsMsg::CloseDiscard));
        }
        // The toolbar below the ribbon and the menus in the title bar.
        app.prefs.show_menu_bar = true;
        app.prefs.menu_bar_position = crate::app::settings::MenuBarPosition::TitleBar;
        let mut layout = app.ribbon.layout().clone();
        layout.qat_position = crate::ui::ribbon::QatPosition::BelowRibbon;
        app.ribbon.set_layout(layout);
        std::hint::black_box(app.view_main());
        // A clean screen with the menu bar keeps the title bar on top.
        app.clean_screen_saved.clean_screen = true;
        app.prefs.show_menu_bar = true;
        std::hint::black_box(app.view_main());
    }

    #[test]
    fn a_press_moves_the_window_on_its_first_move_only() {
        let mut app = app();
        let _ = app.update_root(Message::TitleBar(TitleBarMsg::Press));
        assert!(app.windows.title_bar_pressed);
        let _ = app.update_root(Message::TitleBar(TitleBarMsg::Move));
        assert!(!app.windows.title_bar_pressed, "the drag went to the system");
        // A press that ends, or leaves the bar, moves nothing later.
        let _ = app.update_root(Message::TitleBar(TitleBarMsg::Press));
        let _ = app.update_root(Message::TitleBar(TitleBarMsg::Release));
        assert!(!app.windows.title_bar_pressed);
    }

    #[test]
    fn the_maximize_button_follows_the_window() {
        let mut app = app();
        let _ = app.update_root(Message::TitleBar(TitleBarMsg::Maximized(false)));
        assert!(!app.windows.main_maximized);
        let _ = app.update_root(Message::TitleBar(TitleBarMsg::ToggleMaximize));
        assert!(app.windows.main_maximized);
    }
}
