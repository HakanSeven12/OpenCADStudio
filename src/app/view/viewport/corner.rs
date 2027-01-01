//! The controls in the corners of the active viewport: the render-mode bar
//! and the ViewCube with its UCS picker.

use super::super::*;

impl OpenCADStudio {
    /// Model-space render-mode picker, top-left. Sits ABOVE the
    /// viewport mouse_area so clicks inside its bounds reach it
    /// instead of the shader behind it; `opaque` stops them bubbling
    /// further. Outside the chip the Fill container is transparent so
    /// viewport drawing / selection is unaffected. In a paper layout
    /// the active viewport gets its own picker (below) instead.
    pub(super) fn push_model_view_bar<'a>(
        &'a self,
        viewport_stack: iced::widget::Stack<'a, Message>,
        tab: &'a DocumentTab,
    ) -> iced::widget::Stack<'a, Message> {
        let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
        let rect = tab.scene.active_model_tile_bounds(vw, vh);
        // Unified control chip: split buttons + render-mode picker +
        // grid / grid-snap toggles, for the active Model tile.
        let style_name = named_visual_style(&tab.scene, tab.render_mode);
        let bar = viewport_controls(
            ViewportBar {
                render_mode: tab.render_mode,
                show_grid: self.panels_shown.show_grid,
                snap_on: self.snapper.grid_snap(),
                include_split: true,
                tile_count: tab.scene.view_state.model_tiles.borrow().len(),
                render_mode_menu_open: self.render_menu.render_mode_menu_open,
                render_mode_preview: self.render_menu.render_mode_preview,
                style_name,
                hover_outline: (
                    self.theme.model_space.viewport_hover_highlight,
                    self.theme.model_space.viewport_hover_opacity,
                ),
            },
        );
        // Adaptive: DensitySwap measures the bar's real width every frame
        // (reported into `render_bar_w`, which the ViewCube reads to decide
        // overlap) and swaps it for an empty spacer only when it no longer
        // fits the tile. The fixed-width container bounds that fit decision
        // to the tile, not the whole canvas.
        let adaptive: Element<'_, Message> = DensitySwap::new(vec![
            iced::widget::opaque(bar),
            Space::new()
                .width(iced::Length::Fixed(0.0))
                .height(iced::Length::Fixed(0.0))
                .into(),
        ])
        .report_width0(self.render_menu.render_bar_w.clone())
        .report_width0(tab.scene.model_pane_min_reporter())
        .into();
        // Pin the bar to the active model tile's top-left corner so it
        // follows the active panel in a tiled layout.
        // It sits `VP_INSET` in from the tile's corner; the fit
        // decision gets the width left after that inset.
        let bar_layer = iced::widget::pin(
            container(adaptive)
                .width(iced::Length::Fixed((rect.width - VP_INSET).max(1.0))),
        )
        .position(iced::Point::new(
            rect.x.max(0.0) + VP_INSET,
            rect.y.max(0.0) + VP_INSET,
        ));
        viewport_stack.push(bar_layer)
    }

    /// Active paper-space viewport overlays: a render-mode picker in
    /// its top-left corner and a ViewCube hit area in its top-right,
    /// both layered ABOVE the viewport mouse_area so they receive
    /// clicks (the shader viewport sits below it). Positioned with
    /// leading Spaces sized to the viewport's screen rectangle.
    pub(super) fn push_active_viewport_frame<'a>(
        &'a self,
        mut viewport_stack: iced::widget::Stack<'a, Message>,
        tab: &'a DocumentTab,
        viewcube_visible: bool,
    ) -> iced::widget::Stack<'a, Message> {
        let Some((active_vp, rect)) = tab.scene.session.active_viewport.and_then(|h| {
            let (cw, ch) = tab.scene.selection.borrow().view.vp_size;
            tab.scene
                .viewport_screen_rect(h, (cw, ch))
                .map(|rect| (h, rect))
        }) else {
            return viewport_stack;
        };
        // Clip the outline to the visible canvas. Clamping only the origin
        // (max(0.0)) while keeping the full width/height shifted the whole
        // outline inward when the viewport ran off the top/left edge, so
        // its drawn border no longer matched the real viewport — clicks
        // that looked outside landed in (and activated) another viewport.
        let (cw, ch) = tab.scene.selection.borrow().view.vp_size;
        let x = rect.x.max(0.0);
        let y = rect.y.max(0.0);
        let vw = ((rect.x + rect.width).min(cw) - x).max(1.0);
        let vh = ((rect.y + rect.height).min(ch) - y).max(1.0);
        // Highlight the active viewport with a 2-px border so its
        // boundary is always visible over the GPU shader.
        const VP_BORDER: Color = Color {
            r: 0.18,
            g: 0.52,
            b: 0.95,
            a: 1.0,
        };
        let border_frame = container(
            Space::new()
                .width(iced::Length::Fixed(vw))
                .height(iced::Length::Fixed(vh)),
        )
        .style(move |_: &Theme| container::Style {
            border: iced::Border {
                color: VP_BORDER,
                width: 2.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        });
        let border_layer = iced::widget::pin(border_frame).position(iced::Point::new(x, y));
        viewport_stack = viewport_stack.push(border_layer);

        if self.prefs.show_viewport_controls {
            let vp_mode = tab
                .scene
                .session.active_viewport_render_mode()
                .unwrap_or(document::entities::ViewportRenderMode::Wireframe2D);
            // Adaptive (same as model): the picker measures its real width into
            // `render_bar_w` and swaps to an empty spacer only when the viewport
            // can't hold it; the ViewCube reads that width to decide overlap.
            let bar = viewport_controls(
                ViewportBar {
                    render_mode: vp_mode,
                    show_grid: self.panels_shown.show_grid,
                    snap_on: self.snapper.grid_snap(),
                    include_split: false,
                    tile_count: 0,
                    render_mode_menu_open: self.render_menu.render_mode_menu_open,
                    render_mode_preview: self.render_menu.render_mode_preview,
                    style_name: named_visual_style(&tab.scene, vp_mode),
                    hover_outline: (false, 0),
                },
            );
            let adaptive: Element<'_, Message> = DensitySwap::new(vec![
                iced::widget::opaque(bar),
                Space::new()
                    .width(iced::Length::Fixed(0.0))
                    .height(iced::Length::Fixed(0.0))
                    .into(),
            ])
            .report_width0(self.render_menu.render_bar_w.clone())
            .into();
            let picker_layer = iced::widget::pin(
                container(adaptive)
                    .width(iced::Length::Fixed((rect.width - VP_INSET).max(1.0))),
            )
            .position(iced::Point::new(x + VP_INSET, y + VP_INSET));
            viewport_stack = viewport_stack.push(picker_layer);
        }

        // Hide the ViewCube first — before the render bar — when they collide.
        if viewcube_visible {
            let cube_x = (rect.x + rect.width - VIEWCUBE_HIT_SIZE - VIEWCUBE_PAD).max(0.0);
            let cube_y = (rect.y + VIEWCUBE_PAD).max(0.0);

            let controls = iced::widget::pin(viewcube_nav_controls(Some(active_vp), None))
                .position(iced::Point::new(cube_x, cube_y));
            viewport_stack = viewport_stack.push(controls);

            let ucs_current = tab
                .active_ucs
                .as_ref()
                .map(|u| u.name.clone())
                .unwrap_or_default();
            // Epoch-memoised (#34): Arc clone per frame, rebuilt only
            // after a UCS-table bump.
            let ucs_names = tab.scene.cached_ucs_names();
            let picker = iced::widget::pin(iced::widget::opaque(viewcube_ucs_picker(
                ucs_current,
                ucs_names,
            )))
            .position(iced::Point::new(
                cube_x + VIEWCUBE_HIT_SIZE * 0.5 - UCS_PICKER_W * 0.5,
                cube_y + VIEWCUBE_HIT_SIZE + 10.0,
            ));
            viewport_stack = viewport_stack.push(picker);
        }
        viewport_stack
    }

    /// The ViewCube of the active model tile and the UCS picker under it.
    pub(super) fn push_model_viewcube<'a>(
        &'a self,
        mut viewport_stack: iced::widget::Stack<'a, Message>,
        i: usize,
        tab: &'a DocumentTab,
    ) -> iced::widget::Stack<'a, Message> {
        // Place the ViewCube hit area in the active model tile's top-right
        // corner so it tracks the active panel in a tiled layout. The hit
        // test in update.rs already maps clicks through the active tile.
        let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
        let rect = tab.scene.active_model_tile_bounds(vw, vh);
        // A single tile is the whole canvas: the corner widgets are then
        // aligned by the layout, not pinned at a pixel position taken from
        // `vp_size`, which is measured after this view is built and can be
        // a transient value for the frame a dialog closes.
        let whole_canvas = viewcube::tile_is_whole_canvas(rect, (vw, vh));
        let (controls_pad, picker_pad) = viewcube::corner_paddings();
        let cube_x = (rect.x + rect.width - VIEWCUBE_HIT_SIZE - VIEWCUBE_PAD).max(0.0);
        let cube_y = (rect.y + VIEWCUBE_PAD).max(0.0);

        // Cube hit area + nav controls (home / roll / nudge) as one layer.
        if whole_canvas {
            viewport_stack = viewport_stack.push(viewcube::top_right_layer(
                viewcube_nav_controls(None, Some(self.plan_lock_on(i))),
                controls_pad,
            ));
        } else {
            let controls =
                iced::widget::pin(viewcube_nav_controls(None, Some(self.plan_lock_on(i))))
                    .position(iced::Point::new(cube_x, cube_y));
            viewport_stack = viewport_stack.push(controls);
        }

        // WCS / named-UCS selector under the cube.
        let ucs_current = tab
            .active_ucs
            .as_ref()
            .map(|u| u.name.clone())
            .unwrap_or_default();
        // Epoch-memoised (#34): Arc clone per frame, rebuilt only
        // after a UCS-table bump.
        let ucs_names = tab.scene.cached_ucs_names();
        let picker = iced::widget::opaque(viewcube_ucs_picker(ucs_current, ucs_names));
        if whole_canvas {
            viewport_stack =
                viewport_stack.push(viewcube::top_right_layer(picker, picker_pad));
        } else {
            viewport_stack =
                viewport_stack.push(iced::widget::pin(picker).position(iced::Point::new(
                    cube_x + VIEWCUBE_HIT_SIZE * 0.5 - UCS_PICKER_W * 0.5,
                    cube_y + VIEWCUBE_HIT_SIZE + 10.0,
                )));
        }
        viewport_stack
    }
}
