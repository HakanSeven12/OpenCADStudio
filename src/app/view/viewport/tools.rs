//! The panels and toolbars along the edges of the viewport.

use super::super::*;

impl OpenCADStudio {
    /// HATCH's settings, the edited block's action bars and the widgets of
    /// the Test Block window.
    pub(super) fn push_block_and_hatch_panels<'a>(
        &'a self,
        mut viewport_stack: iced::widget::Stack<'a, Message>,
        i: usize,
        tab: &'a DocumentTab,
        is_paper: bool,
    ) -> iced::widget::Stack<'a, Message> {
        // HATCH's settings float at the drawing's top left (HPDLGMODE,
        // or seTtings).
        if self.hatch_panel_visible() {
            if let Some(settings) = self.running_hatch_settings() {
                let layers = self.hatch_layer_names();
                let defaults = self.hatch_defaults(&settings);
                // It fits between its top and the command line.
                let top = 40.0;
                let max_height = tab.scene.selection.borrow().view.vp_size.1
                    - top
                    - command_line_inset_for_tab(self, i)
                    - 8.0;
                // Pick origin is for a new hatch: HATCHEDIT has its own Origin.
                let pick_origin = tab.active_cmd.as_ref().is_some_and(|command| {
                    command.hatch_panel().is_some_and(|c| c.hatch_panel_edit().is_none())
                });
                viewport_stack = viewport_stack.push(position_canvas_overlay(
                    iced::Point::new(12.0, top),
                    crate::ui::window::hatch_panel::view(
                        settings,
                        &self.hatch_ui.hatch_drafts,
                        defaults,
                        layers,
                        max_height,
                        pick_origin,
                    ),
                ));
            }
        }
        let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
        let bar_bounds = tab.scene.active_model_tile_bounds(vw, vh);
        let bar_color = crate::ui::overlay::authoring::AuthoringVisualOptions::new(
            &self.prefs.block_editor,
            &tab.scene.session.document,
            crosshair_background(tab, is_paper),
        )
        .action;
        for (group, point, offset, width) in self.action_bar_layout(bar_bounds) {
            let bar = crate::ui::window::block_action_bars::view(
                group,
                tab.selected_authoring,
                offset,
                width,
                tab.active_cmd.is_none(),
                bar_color,
            );
            viewport_stack = viewport_stack.push(position_canvas_overlay(point, bar));
        }
        // The Test Block window keeps the definition's current
        // visibility state and lookup row on screen.
        if tab.block_test.is_some() {
            if let Some(widgets) = self.test_block_widgets(i) {
                let height = test_block_widgets_height(&widgets);
                if height > 0.0 {
                    let min_x = bar_bounds.x + 4.0;
                    let max_x = (bar_bounds.x + bar_bounds.width - TEST_WIDGET_PANEL_W - 4.0)
                        .max(min_x);
                    let x = (bar_bounds.x + (bar_bounds.width - TEST_WIDGET_PANEL_W) * 0.5)
                        .clamp(min_x, max_x);
                    let y = bar_bounds.y + bar_bounds.height
                        - height
                        - command_line_inset_for_tab(self, i)
                        - 8.0;
                    viewport_stack = viewport_stack.push(position_canvas_overlay(
                        iced::Point::new(x, y),
                        test_block_widgets_panel(&widgets),
                    ));
                }
            }
        }
        viewport_stack
    }

    /// The toolbars on the right edge, and those of the review and count modes.
    pub(super) fn push_side_toolbars<'a>(
        &'a self,
        mut viewport_stack: iced::widget::Stack<'a, Message>,
        tab: &'a DocumentTab,
        is_paper: bool,
    ) -> iced::widget::Stack<'a, Message> {
        if let Some(tb) = self.selection_tools(tab) {
            viewport_stack = viewport_stack.push(tb);
        } else if is_paper && !tab.is_start && self.paper_toolbar_shown() {
            if let Some(tb) =
                crate::ui::side_toolbar::view(&crate::modules::layout::paper_space_tools())
            {
                viewport_stack = viewport_stack.push(tb);
            }
        }

        // In-place block edit (REFEDIT): right-edge toolbar with Save / Discard
        // so the edit can be finished by clicking. (#136)
        if let (Some(session), false) = (tab.refedit_session.as_ref(), tab.is_start) {
            use crate::modules::draw::modify::refedit::{refedit_set_tools, refedit_tools};
            let set_tools = refedit_set_tools();
            let close_tools = refedit_tools();
            let header = crate::ui::side_toolbar::refedit_header(
                &session.block_name,
                refedit_working_set_count(session, tab),
            );
            if let Some(tb) = crate::ui::side_toolbar::view_sections(
                Some(header),
                &[&set_tools, &close_tools],
                &|_| false,
            ) {
                viewport_stack = viewport_stack.push(tb);
            }
        }

        // BEDIT block editor: right-edge Save Block / Discard toolbar (#261).
        if tab.active_block_edit.is_some() && !tab.is_start {
            if let Some(tb) = crate::ui::side_toolbar::view(
                &crate::modules::draw::modify::block_edit::block_edit_tools(),
            ) {
                viewport_stack = viewport_stack.push(tb);
            }
        }

        // Geometry Cleanup review mode: its toolbar over the drawing.
        if self.palettes.geometry_cleanup.review_shown && !tab.is_start {
            viewport_stack = viewport_stack.push(
                crate::ui::window::geometry_cleanup::review_toolbar(&self.palettes.geometry_cleanup),
            );
        }

        // Count mode: a blue frame round the drawing and the count toolbar.
        if let (Some(mode), false) = (tab.count.as_ref(), tab.is_start) {
            viewport_stack = viewport_stack.push(crate::ui::window::count_palette::border());
            viewport_stack = viewport_stack.push(crate::ui::window::count_palette::toolbar(
                mode,
                &tab.scene.session.document,
            ));
        }
        viewport_stack
    }

    /// Selection actions: with only PDF underlays or only xrefs
    /// selected, their tools take the right edge (over the paper-space
    /// tools, which come back when the selection changes).
    /// ponytail: one right-edge toolbar at a time; stack them if both
    /// are ever needed together.
    fn selection_tools<'a>(&'a self, tab: &'a DocumentTab) -> Option<Element<'a, Message>> {
        if tab.is_start {
            None
        } else if tab.scene.session.table_cells_handle().is_some() {
            if !self.panels_shown.show_table_cell_panel {
                None
            } else {
                let tools = crate::ui::ribbon::table_cell_tools();
                let align = crate::ui::ribbon::table_cell_alignments();
                // Rows and columns side by side: above | left,
                // below | right, delete rows | delete columns.
                let rows_cols: Vec<_> = [0, 3, 1, 4, 2, 5]
                    .iter()
                    .map(|&i| tools[i].clone())
                    .collect();
                // Rows and columns, merging and locking, the nine
                // alignments three to a row, formats, inserts, linked
                // data and the cell's text, two to a row: a panel in the
                // hatch panel's style.
                crate::ui::side_toolbar::view_panel(
                    "Table Cell",
                    &[
                        ("Rows and Columns", &rows_cols[..], 2),
                        ("Merge and Lock", &tools[6..9], 2),
                        ("Alignment", &align[..], 3),
                        ("Format", &tools[9..12], 2),
                        ("Insert", &tools[12..16], 2),
                        ("Data", &tools[16..], 2),
                    ],
                )
            }
        } else if self.ribbon.xref_context() {
            crate::ui::side_toolbar::view(&crate::ui::ribbon::xref_tools())
        } else if let Some(shown) = self.ribbon.point_cloud_context() {
            crate::ui::side_toolbar::view_with_active(
                &crate::ui::ribbon::point_cloud_tools(),
                &move |id| id == "_PCCROPSHOW" && shown,
            )
        } else if let Some(ctx) = self.ribbon.underlay_context() {
            let ctx = ctx.clone();
            crate::ui::side_toolbar::view_with_active(
                &crate::ui::ribbon::pdf_underlay_tools(ctx.kind),
                &move |id| match id {
                    "_PDFULMONO" => ctx.monochrome,
                    "_PDFULSHOW" => ctx.shown,
                    "_PDFULSNAP" => ctx.snap,
                    _ => false,
                },
            )
        } else {
            None
        }
    }
}
