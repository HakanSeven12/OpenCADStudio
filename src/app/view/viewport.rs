//! The CAD viewport of one document tab: the drawing, the grid and the
//! layers of controls over it.

use super::*;

mod corner;
mod cursor_layers;
mod dyn_input;
mod editors;
mod popups;
mod selection;
mod tools;

impl OpenCADStudio {
    /// Builds the full interactive CAD viewport stack (GPU shaders, grid,
    /// overlays, viewcube, controls, menus) for document tab `i`. Shared
    /// between the main window and detached peer document windows.
    pub(super) fn build_document_viewport<'a>(
        &'a self,
        i: usize,
        mark: &dyn Fn(&'static str),
    ) -> iced::widget::Stack<'a, Message> {
        let tab = &self.tabs[i];
        seed_drawing_formats(tab);
        let thumbnail_capture_clean = self.thumbnail_capture_clean;
        let is_paper = tab.scene.session.current_layout != "Model";
        // Adaptive corner widgets: the ViewCube shows only while the active
        // viewport is wide enough to hold it *beside* the render-mode bar, whose
        // real width is measured each frame by its `DensitySwap` and read back
        // here (from the previous frame). This drives the GPU cube (via the pane
        // flag), the ViewCube nav/UCS widgets, and the hover hit-test alike, so
        // they never overlap. The bar itself hides independently (its own
        // DensitySwap) only when it no longer fits at all.
        let active_vp_w = active_viewport_width(tab, is_paper);
        let viewcube_visible = !thumbnail_capture_clean && self.viewcube_visible_in(tab, active_vp_w);
        tab.scene.view_state.viewcube_on_world.set(!self.prefs.viewcube_follows_ucs);
        // Start tab: render welcome page in place of the viewport.
        // Surrounding chrome (tab bar, status bar) stays; the welcome widget
        // returned here also flags the rest of `view` to skip drawing-only
        // overlays via `tab.is_start`.
        // Unified GPU widget for both layouts. A paper layout renders through
        // the same shader as model space: a full-canvas top-locked "sheet"
        // viewport draws the layout's own geometry (white sheet + entities +
        // borders) and the floating content viewports blit on top.
        mark("viewport_3d");
        let viewport_3d = self.drawing_layer(tab, is_paper, viewcube_visible);

        // Per-pane input layer: a pane_grid of transparent mouse_areas matching
        // the shader pane_grid (same `model_panes` → identical layout). Layered
        // above the crosshair overlay so it actually receives mouse events, and
        // it owns the divider resize. Only built for the Model layout.
        mark("model_input");
        let model_input_layer: Option<Element<'_, Message>> =
            if is_paper || tab.is_start || self.layout_ui.layout_settling {
                None
            } else {
                Some(pane_input_layer(tab))
            };

        mark("grid");
        let grid_overlay = if self.layout_ui.layout_settling || tab.is_start {
            Space::new().into()
        } else {
            self.grid_layer(tab, is_paper)
        };

        mark("selection_overlay");
        let selection_overlay = if self.layout_ui.layout_settling || tab.is_start {
            Space::new().into()
        } else {
            self.selection_overlay_layer(i, tab, is_paper, viewcube_visible)
        };

        mark("viewport_mouse");
        let viewport_mouse = paper_pick_surface(tab, is_paper);
        let (desk_color, bg_color) = self.canvas_backdrop(tab, is_paper);
        let dyn_input_overlay = self.dynamic_input_layer(i, tab);

        mark("viewport_stack");
        let mut viewport_stack = if tab.is_start || self.layout_ui.layout_settling {
            // Start tab: only the welcome widget over a flat background.
            // Skip every drawing-only overlay (selection markers, snap info,
            // mouse-area capturing draw clicks, viewcube, nav toolbar, …).
            stack![container(viewport_3d)
                .style(move |_: &Theme| container::Style {
                    background: Some(Background::Color(bg_color)),
                    ..Default::default()
                })
                .width(Fill)
                .height(Fill)]
            .width(Fill)
            .height(Fill)
        } else if thumbnail_capture_clean {
            let capture_bg = if is_paper { desk_color } else { bg_color };
            stack![backdrop(capture_bg), viewport_3d]
            .width(Fill)
            .height(Fill)
        } else if is_paper {
            // Keep the grid above the opaque GPU sheet and below interaction UI.
            stack![
                backdrop(desk_color),
                viewport_3d,
                grid_overlay,
                selection_overlay,
                viewport_mouse,
            ]
            .width(Fill)
            .height(Fill)
        } else {
            stack![
                backdrop(bg_color),
                viewport_3d,
                grid_overlay,
                selection_overlay,
            ]
            .width(Fill)
            .height(Fill)
        };

        if !thumbnail_capture_clean && !self.layout_ui.layout_settling {
            if let Some(pivot) = self.spacemouse_pivot_overlay() {
                viewport_stack = viewport_stack.push(pivot);
            }
            // Per-pane input pane_grid goes ABOVE the crosshair overlay so it
            // receives mouse events (the overlay's `Hidden` cursor would otherwise
            // starve any layer beneath it). The controls bar is pushed on top of it.
            if let Some(input) = model_input_layer {
                viewport_stack = viewport_stack.push(input);
            }

            if let Some(notice) = tab.scene.live_map_notice() {
                viewport_stack = viewport_stack.push(crate::app::live_map::notice(notice, command_line_inset_for_tab(self, i)));
            }
            viewport_stack =
                self.push_corner_controls(viewport_stack, i, tab, is_paper, viewcube_visible, mark);
            if let Some(dyn_ol) = dyn_input_overlay {
                if !tab.is_start {
                    viewport_stack = viewport_stack.push(dyn_ol);
                }
            }
            viewport_stack = self.push_panels(viewport_stack, i, tab, is_paper, mark);
        }

        if self.panels_shown.show_node_graph && !tab.is_start {
            let sections = self.graph_all_sections(i);
            viewport_stack = viewport_stack.push(tab.graph.view(
                sections,
                self.prefs.node_graph_links,
                tab.active_cmd.is_some(),
            ));
        }
        viewport_stack
    }

    /// The drawing itself, or the page that stands in for it.
    fn drawing_layer<'a>(
        &'a self,
        tab: &'a DocumentTab,
        is_paper: bool,
        viewcube_visible: bool,
    ) -> Element<'a, Message> {
        let theme_text = self.theme.active_theme.palette().background.base.text;
        let viewcube_text_color = [theme_text.r, theme_text.g, theme_text.b, theme_text.a];
        let viewport_render_mode = self.viewport_render_mode(tab, is_paper);
        if self.layout_ui.layout_settling && !tab.is_start {
            settling_notice(tab, is_paper)
        } else if tab.is_start {
            self.start_tab_page()
        } else if is_paper {
            shader(ViewportPane::model(
                &tab.scene,
                viewcube_visible,
                !self.thumbnail_capture_clean,
                viewport_render_mode,
                viewcube_text_color,
            ))
            .width(Fill)
            .height(Fill)
            .into()
        } else {
            model_panes(
                tab,
                viewcube_visible,
                !self.thumbnail_capture_clean,
                viewport_render_mode,
                viewcube_text_color,
            )
        }
    }

    /// The render-mode bar and the ViewCube of the active viewport.
    fn push_corner_controls<'a>(
        &'a self,
        mut viewport_stack: iced::widget::Stack<'a, Message>,
        i: usize,
        tab: &'a DocumentTab,
        is_paper: bool,
        viewcube_visible: bool,
        mark: &dyn Fn(&'static str),
    ) -> iced::widget::Stack<'a, Message> {
        if !is_paper && !tab.is_start && self.prefs.show_viewport_controls {
            viewport_stack = self.push_model_view_bar(viewport_stack, tab);
        }
        mark("active_vp_rect");
        if is_paper && !tab.is_start {
            viewport_stack = self.push_active_viewport_frame(viewport_stack, tab, viewcube_visible);
        }
        if viewcube_visible && !is_paper {
            viewport_stack = self.push_model_viewcube(viewport_stack, i, tab);
        }
        viewport_stack
    }

    /// The panels, toolbars, menus and text editors over the drawing.
    fn push_panels<'a>(
        &'a self,
        mut viewport_stack: iced::widget::Stack<'a, Message>,
        i: usize,
        tab: &'a DocumentTab,
        is_paper: bool,
        mark: &dyn Fn(&'static str),
    ) -> iced::widget::Stack<'a, Message> {
        viewport_stack = self.push_block_and_hatch_panels(viewport_stack, i, tab, is_paper);
        viewport_stack = self.push_grip_menus(viewport_stack, i, tab);
        viewport_stack = self.push_side_toolbars(viewport_stack, tab, is_paper);
        mark("chrome");
        viewport_stack = self.push_cursor_panels(viewport_stack, i, tab);
        viewport_stack = self.push_cursor_menus(viewport_stack, i, tab);
        if !tab.is_start {
            viewport_stack = self.push_text_editors(viewport_stack, i, tab);
        }
        viewport_stack
    }

    /// The visual style the viewport draws with.
    fn viewport_render_mode(
        &self,
        tab: &DocumentTab,
        is_paper: bool,
    ) -> document::entities::ViewportRenderMode {
        let committed_render_mode = if is_paper {
            tab.scene
                .session.active_viewport_render_mode()
                .unwrap_or(tab.render_mode)
        } else {
            tab.render_mode
        };
        // Gallery hover is a non-destructive live preview: only the shader's
        // input changes. Dismissal restores the committed mode, while clicking
        // a row follows the normal SetRenderMode path and persists it.
        if self.render_menu.render_mode_menu_open {
            self.render_menu.render_mode_preview.unwrap_or(committed_render_mode)
        } else {
            committed_render_mode
        }
    }

    /// The Start page, which also gets the drawing shaders ready.
    fn start_tab_page(&self) -> Element<'_, Message> {
        let page = start_page_view(
            StartPage {
                patrons: &self.start_feeds.patrons,
                videos: &self.start_feeds.videos,
                videos_loading: self.start_feeds.videos_loading,
                video_thumbs: &self.start_feeds.video_thumbs,
                discussions: &self.start_feeds.discussions,
                discussions_loading: self.start_feeds.discussions_loading,
                recents: &self.recent.recent_files,
                pinned: self.recent.recent_pinned,
                thumbs: &self.recent_thumbs,
                recent_limit: self.recent.recent_limit,
                recent_limit_input: &self.recent.recent_limit_input,
                recent_view: self.recent.recent_view,
                action_width_out: self.start_page.start_action_w.clone(),
                active: self.start_page.start_section,
                templates: self.start_page.start_templates.as_deref(),
                shown: StartPanels {
                    recent: self.prefs.start_recent,
                    recent_centre: self.prefs.start_recent_centre,
                    tutorials: self.prefs.start_tutorials,
                    discussions: self.prefs.start_discussions,
                },
            },
        );
        if crate::scene::pipeline::viewport_pipeline_initialized() {
            stack![
                page,
                shader(crate::scene::view::viewport_pane::ReleaseClosedViewports)
                    .width(1)
                    .height(1),
            ]
            .into()
        } else {
            // Gets the first drawing's shaders ready meanwhile.
            #[cfg(not(target_arch = "wasm32"))]
            let page = stack![page, shader(crate::scene::pipeline::warm::WarmViewports).width(1).height(1)].into();
            page
        }
    }

    /// The grid of every view on screen.
    fn grid_layer<'a>(&'a self, tab: &'a DocumentTab, is_paper: bool) -> Element<'a, Message> {
        let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
        let model_basis = {
            let (o, ux, uy, uz) = tab.ucs_xform().axes();
            let (ux, uy, uz) = crate::app::helpers::drafting_axes(
                ux,
                uy,
                uz,
                self.prefs.isometric_drafting,
                self.prefs.iso_plane,
                self.prefs.snap_angle_deg,
            );
            (o, (ux.as_vec3(), uy.as_vec3(), uz.as_vec3()))
        };
        // The first paper frame spends seconds in this block and `grid`
        // alone cannot say which part. Reported only when it costs
        // something, so ordinary frames stay quiet.
        let t_grid = crate::perf::enabled().then(iced::time::Instant::now);
        let views = tab.scene.grid_views(vw, vh);
        let views_ms = crate::perf::elapsed_ms(t_grid);
        let view_count = views.len();
        let t_params = crate::perf::enabled().then(iced::time::Instant::now);
        let grid: Vec<crate::ui::overlay::GridParams> = views
            .into_iter()
            .map(|(bounds, cam, handle, spacing)| {
                let (origin, mut axes): (glam::DVec3, _) = if is_paper {
                    match tab.ucs_from_viewport(handle) {
                        Some(u) => {
                            let (o, ux, uy, uz) = crate::app::helpers::UcsXform::from_ucs(&u).axes();
                            (o, (ux.as_vec3(), uy.as_vec3(), uz.as_vec3()))
                        }
                        None => (
                            glam::DVec3::ZERO,
                            (glam::Vec3::X, glam::Vec3::Y, glam::Vec3::Z),
                        ),
                    }
                } else {
                    model_basis
                };
                if is_paper {
                    let (ux, uy, uz) = crate::app::helpers::drafting_axes(
                        axes.0.as_dvec3(),
                        axes.1.as_dvec3(),
                        axes.2.as_dvec3(),
                        self.prefs.isometric_drafting,
                        self.prefs.iso_plane,
                        self.prefs.snap_angle_deg,
                    );
                    axes = (ux.as_vec3(), uy.as_vec3(), uz.as_vec3());
                }
                // BUG FIX: the display step used to ignore GRIDUNIT entirely
                // (hardcoded 1.0 base). It now resizes from the DSettings
                // grid spacing, and honors "Display grid beyond Limits".
                let (step_x, step_y) = crate::ui::overlay::compute_grid_steps(
                    spacing.grid[0] as f32,
                    spacing.grid[1] as f32,
                    cam.distance,
                    cam.fov_y,
                    bounds,
                    self.prefs.grid_adaptive,
                );
                let limits = if self.prefs.grid_beyond_limits {
                    None
                } else {
                    tab.scene.grid_limits_for_viewport(handle)
                };
                crate::ui::overlay::GridParams {
                    view_rot: cam.view_proj_rte(bounds),
                    eye: cam.eye(),
                    bounds,
                    step_x,
                    step_y,
                    major_every: spacing.major_every,
                    fade: crate::ui::overlay::grid_fade(
                        (step_x, step_y),
                        cam.distance,
                        cam.fov_y,
                        bounds,
                        self.prefs.grid_adaptive,
                    ),
                    origin,
                    axes,
                    limits,
                }
            })
            .collect();
        let params_ms = crate::perf::elapsed_ms(t_params);
        let t_bg = crate::perf::enabled().then(iced::time::Instant::now);
        let in_block_editor = tab.active_block_edit_session().is_some();
        let bg = crosshair_background(tab, is_paper);
        let bg_ms = crate::perf::elapsed_ms(t_bg);
        if views_ms + params_ms + bg_ms >= 1.0 {
            crate::perf_record!(
                "[perf] grid-detail views={views_ms:.1}ms params={params_ms:.1}ms \
bg={bg_ms:.1}ms n={view_count}"
            );
        }
        let bg_lum = 0.299 * bg[0] + 0.587 * bg[1] + 0.114 * bg[2];
        let grid_style = crate::ui::overlay::GridStyle {
            opacity: if in_block_editor {
                38
            } else {
                self.theme.model_space.grid_opacity
            },
            major_opacity: if in_block_editor {
                crate::ui::overlay::GridStyle::major_opacity_following(38)
            } else {
                self.theme.model_space.resolve_grid_major_opacity()
            },
            axis_opacity: self.theme.model_space.grid_axis_opacity,
            bg_luminance: bg_lum,
            color: if in_block_editor {
                [0.27, 0.48, 0.91]
            } else {
                [0.80, 0.80, 0.80]
            },
            axes: self.prefs.grid_axes,
        };
        // Wipeouts hide the model-space grid (the grid is an
        // overlay above the GPU scene, so it is cut around them instead).
        let masks = (!is_paper && !grid.is_empty()).then(|| tab.scene.wipeout_models_arc());
        crate::ui::overlay::grid_overlay_masked(grid, grid_style, masks)
    }

    /// The desk around a sheet and the colour behind the drawing.
    fn canvas_backdrop(&self, tab: &DocumentTab, is_paper: bool) -> (Color, Color) {
        let desk_bg = self.theme.model_space.resolve_desk_bg();
        let desk_color = Color {
            r: desk_bg[0],
            g: desk_bg[1],
            b: desk_bg[2],
            a: desk_bg[3],
        };
        let bg_color = if tab.active_block_edit_session().is_some() {
            Color {
                r: 0.62,
                g: 0.62,
                b: 0.62,
                a: 1.0,
            }
        } else if is_paper {
            desk_color
        } else {
            let c = tab.scene.view_state.bg_color;
            Color {
                r: c[0],
                g: c[1],
                b: c[2],
                a: c[3],
            }
        };
        (desk_color, bg_color)
    }
}

/// The flat colour behind the drawing.
fn backdrop<'a>(color: Color) -> iced::widget::Container<'a, Message> {
    container(Space::new())
        .style(move |_: &Theme| container::Style {
            background: Some(Background::Color(color)),
            ..Default::default()
        })
        .width(Fill)
        .height(Fill)
}

/// Hands the drawing's units and colours to the widgets that format with them.
fn seed_drawing_formats(tab: &DocumentTab) {
    // Dynamic input is built before the status bar and properties panel,
    // so seed its shared formatter here rather than relying on either of
    // those later views to have done it for this drawing/thread.
    crate::entities::common::set_unit_context(
        crate::entities::common::UnitContext::from_header(&tab.scene.session.document.header),
    );
    crate::ui::properties::set_light_canvas(crate::ui::style::common::canvas_is_light(
        tab.scene.current_bg(),
    ));
    crate::ui::color_select::set_recent_colors(&tab.recent_colors);
}

/// The screen width of the viewport the corner widgets sit in.
fn active_viewport_width(tab: &DocumentTab, is_paper: bool) -> f32 {
    if is_paper {
        tab.scene
            .session.active_viewport
            .and_then(|h| {
                let (cw, ch) = tab.scene.selection.borrow().view.vp_size;
                tab.scene.viewport_screen_rect(h, (cw, ch))
            })
            .map(|r| r.width)
            .unwrap_or(f32::INFINITY)
    } else {
        let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
        tab.scene.active_model_tile_bounds(vw, vh).width
    }
}

/// What stands in for the drawing while a layout is prepared.
fn settling_notice(tab: &DocumentTab, is_paper: bool) -> Element<'_, Message> {
    // Omit the shader and drafting overlays for the notice frame.
    let bg = crosshair_background(tab, is_paper);
    let lum = 0.299 * bg[0] + 0.587 * bg[1] + 0.114 * bg[2];
    let ink = if lum > 0.5 {
        Color::from_rgba(0.0, 0.0, 0.0, 0.55)
    } else {
        Color::from_rgba(1.0, 1.0, 1.0, 0.55)
    };
    container(
        text(crate::tr!("viewport", "preparing-layout"))
            .size(15)
            .color(ink),
    )
    .width(Fill)
    .height(Fill)
    .center_x(Fill)
    .center_y(Fill)
    .style(move |_| container::Style {
        background: Some(Color::from_rgba(bg[0], bg[1], bg[2], bg[3]).into()),
        ..container::Style::default()
    })
    .into()
}

/// The Model layout's drawing, one shader widget per pane.
fn model_panes(
    tab: &DocumentTab,
    show_viewcube: bool,
    show_interaction: bool,
    render_mode: document::entities::ViewportRenderMode,
    viewcube_text_color: [f32; 4],
) -> Element<'_, Message> {
    // Model space: a pane_grid of per-pane shader widgets (rendering
    // only). The input mouse_areas live in a SECOND, identical pane_grid
    // layered ABOVE the crosshair overlay (`pane_input_layer`) —
    // they must sit above the selection overlay, whose `Hidden` cursor
    // interaction otherwise "levitates" the cursor and starves any layer
    // beneath it of mouse events. A separate eventless `responsive`
    // Space captures the area size to keep `vp_size` / tile rects
    // current (building the pane_grid inside `responsive` resets the
    // mouse_areas' hover state and drops their move events).
    let scene = &tab.scene;
    let size_probe: Element<'_, Message> = responsive(move |size| {
        {
            let mut sel = scene.selection.borrow_mut();
            sel.view.vp_size = (size.width, size.height);
        }
        scene.sync_tiles_from_panes(size.width, size.height);
        Space::new().width(Fill).height(Fill)
    })
    .into();
    let shaders =
        pane_grid::PaneGrid::new(&scene.view_state.model_panes, move |_pane, &idx, _maximized| {
            pane_grid::Content::new(
                shader(ViewportPane::for_pane(
                    scene,
                    show_viewcube,
                    show_interaction,
                    render_mode,
                    idx,
                    viewcube_text_color,
                ))
                .width(Fill)
                .height(Fill),
            )
        })
        .width(Fill)
        .height(Fill)
        .min_size(scene.model_pane_min_px())
        .spacing(crate::scene::TILE_DIVIDER_PX);
    stack![size_probe, shaders].width(Fill).height(Fill).into()
}

/// The transparent mouse areas over the panes of the Model layout.
fn pane_input_layer(tab: &DocumentTab) -> Element<'_, Message> {
    let scene = &tab.scene;
    pane_grid::PaneGrid::new(&scene.view_state.model_panes, |_pane, &idx, _maximized| {
        pane_grid::Content::new(pane_mouse_area(idx))
    })
    .width(Fill)
    .height(Fill)
    .min_size(scene.model_pane_min_px())
    .spacing(crate::scene::TILE_DIVIDER_PX)
    .on_resize(crate::scene::TILE_RESIZE_LEEWAY_PX, |v0| Message::Pane(PaneMsg::Resized(v0)))
    .into()
}

/// The surface that takes the pointer over a paper layout.
fn paper_pick_surface(tab: &DocumentTab, is_paper: bool) -> Element<'_, Message> {
    mouse_area(container(
        iced::widget::canvas(ViewportPickSurface {
            follow_selection: {
                let sel = tab.scene.selection.borrow();
                sel.gesture.box_anchor.is_some() || sel.gesture.poly_active
            },
            paper: is_paper,
        })
        .width(Fill)
        .height(Fill),
    ))
    // Moves come from the canvas (mouse and touch) in event order.
    // Left mouse presses are captured by the canvas with their exact
    // event-time position. MouseArea::on_press has no coordinate, so
    // queued cursor moves could otherwise make quick clicks use a stale
    // snap position. Touch presses still use this fallback.
    .on_press(Message::Viewport(ViewportMsg::LeftPress))
    .on_release(Message::Viewport(ViewportMsg::LeftRelease))
    .on_right_press(Message::Viewport(ViewportMsg::RightPress))
    .on_right_release(Message::Viewport(ViewportMsg::RightRelease))
    .on_middle_press(Message::Viewport(ViewportMsg::MiddlePress))
    .on_middle_release(Message::Viewport(ViewportMsg::MiddleRelease))
    .on_scroll(|v0| Message::Viewport(ViewportMsg::Scroll(v0)))
    .on_exit(Message::Viewport(ViewportMsg::Exit))
    .into()
}
