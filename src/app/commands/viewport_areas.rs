//! VPAREAS: the Model tab outlines the part of the model that each layout
//! viewport shows, with the layout's name and the viewport's scale. A
//! double-click on an outline opens its layout (`release_viewport_pointer`).

use super::*;

impl OpenCADStudio {
    /// VPAREAS, a profile setting every drawing's scene follows.
    pub(crate) fn set_viewport_areas(&mut self, on: bool) {
        self.prefs.viewport_areas = on;
        for tab in &mut self.tabs {
            tab.scene.display_settings.viewport_areas = on;
        }
    }

    /// What the menus gray out and check now: VPAREAS is checked when it is
    /// on, and grayed out when it is off and the current drawing has no
    /// viewport area to show. A checked row stays enabled, so the check can
    /// always be cleared from the menu. The View menu's Show Annotative
    /// Objects has its choice checked too.
    pub(crate) fn menu_state(&self) -> crate::ui::menu_bar::MenuState {
        let mut state = crate::ui::menu_bar::MenuState::default();
        // Window > Lock Location: what LOCKUI locks now (it is suspended
        // when negative).
        state.checked.extend(match self.prefs.lockui.max(0) & 5 {
            1 => Some("LOCKUI;1"),
            4 => Some("LOCKUI;4"),
            5 => Some("LOCKUI;5"),
            _ => None,
        });
        let tab = &self.tabs[self.active_tab];
        if !tab.is_start {
            state.checked.push(if tab.scene.annotation_all_visible() {
                "ANNOALLVISIBLE;1"
            } else {
                "ANNOALLVISIBLE;0"
            });
        }
        if self.prefs.viewport_areas {
            state.checked.push("VPAREAS");
            return state;
        }
        if tab.is_start || tab.scene.viewport_areas().is_empty() {
            state.disabled.push("VPAREAS");
        }
        state
    }

    /// The second click of a double-click on empty space over a viewport
    /// area's outline or label: clear the selection window the first click
    /// armed and open the layout. An object under the cursor keeps the
    /// double-click for its editor.
    pub(in crate::app) fn double_click_viewport_area_on_empty(
        &mut self,
        i: usize,
        p: iced::Point,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        bounds: iced::Rectangle,
    ) -> Option<Task<Message>> {
        let tab = &self.tabs[i];
        if !tab.scene.display_settings.viewport_areas
            || !self.prefs.pick_first
            || tab.active_cmd.is_some()
            || tab.scene.session.current_layout != "Model"
            || !self.is_second_model_click(p, iced::time::Instant::now())
            || self
                .selection_object_under(i, p, bounds, edit_cam)
                .is_some()
        {
            return None;
        }
        let task = self.double_click_viewport_area(i, p, edit_cam, bounds)?;
        self.point_input.last_vp_click_time = None;
        {
            let mut sel = self.tabs[i].scene.selection.borrow_mut();
            sel.clear_left_selection_gesture();
            sel.input.click_window_first_press = false;
        }
        self.tabs[i].scene.set_box_hover_highlights(&[]);
        Some(task)
    }

    /// A double-click in the Model tab on a viewport area's outline or
    /// label opens its layout. Called after the object editors, so a
    /// double-click on an object over an outline still edits the object.
    /// The switch goes as its own message, the one the layout tabs send.
    pub(in crate::app) fn double_click_viewport_area(
        &mut self,
        i: usize,
        p: iced::Point,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        bounds: iced::Rectangle,
    ) -> Option<Task<Message>> {
        if !self.tabs[i].scene.display_settings.viewport_areas {
            return None;
        }
        let aperture = crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box);
        let at = self.cursor_model_point(i, edit_cam, p, bounds);
        let beside =
            self.cursor_model_point(i, edit_cam, iced::Point::new(p.x + aperture, p.y), bounds);
        let tolerance = (beside - at).truncate().length();
        let layout = self.tabs[i]
            .scene
            .viewport_area_at(at.truncate(), tolerance)?;
        Some(Task::done(Message::Layout(
            crate::ui::messages::LayoutMsg::Switch(layout),
        )))
    }
}

/// VPAREAS: switch the outlines on or off. With nothing to show the
/// setting still changes, for the next drawing that has viewports.
fn start_vpareas(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    let on = !app.prefs.viewport_areas;
    app.set_viewport_areas(on);
    app.save_config();
    let state = if on {
        crate::t!("VPAREAS: on.")
    } else {
        crate::t!("VPAREAS: off.")
    };
    app.command_line.push_output(state.as_ref());
    if app.tabs[i].scene.viewport_areas().is_empty() {
        app.command_line
            .push_output(crate::t!("No layout viewport has an area to show.").as_ref());
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPAREAS"],
    start_vpareas
));

// The menus offer only the commands this list names (`menu_bar::built_in`).
inventory::submit!(crate::command::CommandRegistration {
    names: &["VPAREAS"]
});
