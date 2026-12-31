//! The text editors drawn in place over the viewport.

use super::super::*;

impl OpenCADStudio {
    /// In-place MText editor (toolbar + text area), anchored at the
    /// insertion-point click.
    pub(super) fn push_text_editors<'a>(
        &'a self,
        mut viewport_stack: iced::widget::Stack<'a, Message>,
        i: usize,
        tab: &'a DocumentTab,
    ) -> iced::widget::Stack<'a, Message> {
        let canvas = tab.scene.selection.borrow().view.vp_size;
        // The editor's modal would swallow the clicks of a pick that
        // the Field dialog started from it, so it waits meanwhile.
        if let (Some(ed), Some(cell)) =
            (self.mtext_editor.as_ref(), self.table_cell_canvas())
        {
            viewport_stack =
                viewport_stack.push(overlay::table_cell_editor_overlay(
                    ed,
                    cell,
                    canvas,
                    self.display_options.field_display,
                ));
        }
        if let Some(ed) = self
            .mtext_editor
            .as_ref()
            .filter(|_| tab.active_cmd.is_none() && self.table_edit_ui.table_cell_editor.is_none())
        {
            let styles: Vec<String> = tab
                .scene
                .session.document
                .text_styles
                .iter()
                // A shape file's style has no name of its own.
                .filter(|s| !s.is_shape_file && !s.name.is_empty())
                .map(|s| s.name.clone())
                .collect();
            if let Some(frame) = mtext_editor_frame(tab, ed, canvas) {
                viewport_stack = viewport_stack
                    .push(overlay::mtext_inplace_overlay(
                        ed,
                        styles,
                        frame,
                        canvas,
                        overlay::InplaceShown {
                            toolbar: self.mtext_toolbar_shown(),
                            toolbar_setting_on: self.prefs.mtext_toolbar == 1,
                            fields: self.display_options.field_display,
                        },
                        command_line_inset_for_tab(self, i),
                    ));
            } else {
                viewport_stack = viewport_stack.push(mtext_editor_overlay(
                    ed,
                    styles,
                    self.modal_frame.modal_offset,
                    self.modal_frame.modal_resize,
                    self.modal_frame.modal_content_size,
                    self.display_options.field_display,
                ));
            }
        }
        if let Some(ed) = &self.text_inline {
            viewport_stack = viewport_stack.push(text_inline_overlay(ed, canvas));
        }
        viewport_stack
    }
}

/// Where the in-place editor's text lies on screen; `None` when its axes
/// have no area there.
fn mtext_editor_frame(
    tab: &DocumentTab,
    ed: &crate::app::mtext_editor::MTextEditorState,
    canvas: (f32, f32),
) -> Option<crate::app::table_cell_edit::CellCanvas> {
    let (camera, bounds) =
        tab.scene.viewport_edit_frame(canvas).unwrap_or_else(|| {
            (
                tab.scene.view_state.camera.borrow().clone(),
                tab.scene.active_model_tile_bounds(canvas.0, canvas.1),
            )
        });
    let project = |p| {
        camera
            .project(p, bounds)
            .map(|p| iced::Point::new(p.x + bounds.x, p.y + bounds.y))
    };
    let origin = project(ed.pos)?;
    let [mut x, mut y] = [
        project(ed.pos + ed.axes[0])? - origin,
        project(ed.pos + ed.axes[1])? - origin,
    ];
    if (x.x * y.y - x.y * y.x).abs() < 1e-8 {
        return None;
    }
    // Not WYSIWYG (MTEXTFIXED 2): a text too small to read
    // is shown at a readable size, and level.
    if !crate::app::mtext_prefs::prefs().wysiwyg {
        (x, y) = overlay::level_on_screen(x, y);
        let shown = x.x.hypot(x.y) * ed.text_height() as f32;
        if shown < overlay::MTEXT_READABLE_BELOW_PX {
            let k = overlay::MTEXT_READABLE_PX / shown.max(1e-9);
            x *= k;
            y *= k;
        }
    }
    let angle = overlay::editor_angle(ed);
    let (sin, cos) = angle.sin_cos();
    let width = (ed.frame_width() as f32).max(0.001);
    let (top, bottom) = ed.frame_extent();
    let growth = ed.box_growth();
    let left = if growth == 2.0 {
        -width * 0.5
    } else if growth < 0.0 {
        -width
    } else {
        0.0
    };
    let point = |u: f32, v: f32| {
        origin + x * (u * cos - v * sin) + y * (u * sin + v * cos)
    };
    Some(crate::app::table_cell_edit::CellCanvas {
        origin,
        x,
        y,
        height: ed.height_value() as f32,
        fill: None,
        corners: [
            point(left, top),
            point(left + width, top),
            point(left + width, bottom),
            point(left, bottom),
        ],
    })
}
