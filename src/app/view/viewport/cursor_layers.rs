//! The cards that stay near the pointer or an object on screen.

use super::super::*;

impl OpenCADStudio {
    /// The marker menu, the review card, grip tips, measurements and
    /// Quick Properties.
    pub(super) fn push_cursor_panels<'a>(
        &'a self,
        mut viewport_stack: iced::widget::Stack<'a, Message>,
        i: usize,
        tab: &'a DocumentTab,
    ) -> iced::widget::Stack<'a, Message> {
        // Reserve the overlaid command line when placing cursor-anchored panels.
        let command_line_inset = command_line_inset_for_tab(self, i);
        if let Some((at, menu)) = self.geometry_cleanup_marker_menu(i) {
            // The menu starts on the marker's corner, so the pointer goes
            // from the marker onto it with no gap between them.
            let reach = crate::ui::window::geometry_cleanup::MARKER_REACH * 0.5;
            viewport_stack = viewport_stack.push(overlay::position_canvas_overlay_clamped(
                at,
                command_line_inset,
                iced::Vector::new(reach, reach),
                menu,
            ));
        }
        // The conversation of the one selected review note, beside it.
        if let Some((at, card)) = self.review_note_card(i) {
            viewport_stack = viewport_stack.push(overlay::position_canvas_overlay_clamped(
                at,
                command_line_inset,
                iced::Vector::new(6.0, 0.0),
                card,
            ));
        }
        if i == self.active_tab {
            if let Some((cursor, tip)) = self.hovered_dynamic_grip_tip() {
                viewport_stack =
                    viewport_stack.push(overlay::grip_tip_overlay(cursor, command_line_inset, tip));
            }
            if !tab.is_start {
                let (labels, area) = self.measurement_screen_labels(i, command_line_inset);
                if !labels.is_empty() {
                    let angles = self.measurement_screen_angles(i, command_line_inset);
                    viewport_stack = viewport_stack
                        .push(overlay::measurement_labels_overlay(labels, angles, area));
                }
                let marks = self.area_screen_marks(i, command_line_inset);
                if !marks.is_empty() {
                    viewport_stack = viewport_stack.push(overlay::area_marks_overlay(marks));
                }
                if let Some(readout) = self.measurement_readout(i) {
                    viewport_stack = viewport_stack.push(overlay::measurement_overlay(
                        readout.anchor,
                        command_line_inset,
                        readout.text,
                    ));
                }
            }
        }
        // Quick Properties: stay near the selection cursor, flipping around
        // it as needed to remain inside the visible drawing area.
        // Floating (QPLOCATION 1): where it was last dragged.
        // It steps aside once a command runs or something is typed (#2458).
        if i == self.active_tab
            && !tab.is_start
            && tab.active_cmd.is_none()
            && self.command_line.input.is_empty()
        {
            tab.seed_by_layer_color();
            let shown = self.quick_box(i);
            if let Some(panel) = shown.and_then(|shown| tab.properties.box_view(&shown)) {
                viewport_stack = viewport_stack.push(if self.prefs.quick_properties_float {
                    overlay::position_canvas_overlay_clamped(
                        self.quick_properties_pos,
                        command_line_inset,
                        iced::Vector::ZERO,
                        panel,
                    )
                } else {
                    overlay::position_box_near_cursor(
                        self.quick_properties_anchor,
                        command_line_inset,
                        f32::from(self.prefs.quick_properties_distance),
                        overlay::Side {
                            left: matches!(self.prefs.quick_properties_quadrant, 1 | 2),
                            above: matches!(self.prefs.quick_properties_quadrant, 0 | 1),
                        },
                        None,
                        Some(self.quick_properties_seen.clone()),
                        panel,
                    )
                });
            }
            if let Some(tip) = self.rollover_view(i, command_line_inset) {
                viewport_stack = viewport_stack.push(tip);
            }
        }
        viewport_stack
    }
}
