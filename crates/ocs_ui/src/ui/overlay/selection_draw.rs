//! The parts that the selection overlay draws, layer by layer.

use super::*;

impl SelectionCanvas {
    /// The hovered viewport's outline, and a pane that is dragged to another place.
    pub(super) fn draw_pane_move(&self, frame: &mut canvas::Frame, theme: &Theme) {
        // Hovered viewport: a thin outline just inside its edges, in the
        // accent colour at the user's (low) opacity, like a tiling window
        // manager marks the window under the pointer.
        if let Some((r, alpha)) = self.pane_hover.filter(|(_, a)| *a > 0.0) {
            if self.pane_move_rect.is_none() && r.width > 4.0 && r.height > 4.0 {
                let accent = theme.palette().primary.base.color;
                let outline = canvas::Path::rectangle(
                    Point::new(r.x + 1.0, r.y + 1.0),
                    iced::Size::new(r.width - 2.0, r.height - 2.0),
                );
                frame.stroke(
                    &outline,
                    canvas::Stroke {
                        width: 2.0,
                        style: canvas::Style::Solid(Color { a: alpha, ..accent }),
                        ..Default::default()
                    },
                );
            }
        }
        if let Some(src) = self.pane_move_rect {
            let accent = theme.palette().primary.base.color;
            // Source pane: dimmed + dashed-feel outline (it has been lifted).
            let src_path = canvas::Path::rectangle(
                Point::new(src.x, src.y),
                iced::Size::new(src.width, src.height),
            );
            frame.fill(
                &src_path,
                theme.palette().background.strong.color.scale_alpha(0.28),
            );
            frame.stroke(
                &src_path,
                canvas::Stroke {
                    width: 1.5,
                    style: canvas::Style::Solid(Color { a: 0.6, ..accent }),
                    ..Default::default()
                },
            );
            // Drop target pane: bright fill + outline.
            if let Some(dst) = self.pane_drop_rect {
                let dst_path = canvas::Path::rectangle(
                    Point::new(dst.x, dst.y),
                    iced::Size::new(dst.width, dst.height),
                );
                frame.fill(&dst_path, Color { a: 0.16, ..accent });
                frame.stroke(
                    &dst_path,
                    canvas::Stroke {
                        width: 2.5,
                        style: canvas::Style::Solid(accent),
                        ..Default::default()
                    },
                );
            }
            // Ghost card dragged under the cursor — a 0.32× preview of the
            // source pane, centred on the cursor.
            if let Some(c) = self.selection.borrow().input.last_move_pos {
                let gw = (src.width * 0.32).clamp(60.0, 280.0);
                let gh = (src.height * 0.32).clamp(40.0, 200.0);
                let g = canvas::Path::rectangle(
                    Point::new(c.x - gw * 0.5, c.y - gh * 0.5),
                    iced::Size::new(gw, gh),
                );
                frame.fill(&g, Color { a: 0.30, ..accent });
                frame.stroke(
                    &g,
                    canvas::Stroke {
                        width: 2.0,
                        style: canvas::Style::Solid(Color { a: 0.95, ..accent }),
                        ..Default::default()
                    },
                );
            }
        }
    }

    /// The selection windows and the selection polygon that are being drawn.
    pub(super) fn draw_selection_gesture(&self, frame: &mut canvas::Frame, theme: &Theme) {
        // ZOOM Dynamic reuses `box_anchor` to remember where the drag began,
        // so the marquee would otherwise rubber-band across the screen while
        // the view zooms. Suppress the drawing, not the state — the anchor is
        // still re-projected as the camera moves.
        if self.nav != NavCursor::Zoom {
            if let (Some(a), Some(b)) = (
                self.selection.borrow().gesture.box_anchor,
                self.selection.borrow().gesture.box_current,
            ) {
                draw_marquee(
                    frame,
                    a,
                    b,
                    self.selection.borrow().gesture.box_crossing,
                    theme,
                    &self.selection_visual,
                    self.crosshair_bg,
                );
            }
        }
        // Preview marquee for point-picked windows (STRETCH) — same look, no pick.
        if let Some((a, b, crossing)) = self.selection.borrow().gesture.preview_box {
            draw_marquee(
                frame,
                a,
                b,
                crossing,
                theme,
                &self.selection_visual,
                self.crosshair_bg,
            );
        }

        let state = self.selection.borrow();
        if state.gesture.poly_active && state.gesture.poly_points.len() > 1 {
            let crossing = state.gesture.poly_crossing;
            let fence = state.gesture.poly_fence;
            let base = resolve_selection_base_color(
                crossing || fence,
                theme,
                &self.selection_visual,
                self.crosshair_bg,
            );
            let canvas_light = crate::ui::style::common::canvas_is_light(self.crosshair_bg);
            let start = state.gesture.poly_points[0];
            let path = canvas::Path::new(|path| {
                path.move_to(start);
                for &point in &state.gesture.poly_points[1..] {
                    path.line_to(point);
                }
                if let Some(cursor) = state.input.last_move_pos {
                    if state.gesture.poly_points.last() != Some(&cursor) {
                        path.line_to(cursor);
                    }
                }
                if !fence {
                    path.close();
                }
            });
            if !fence && self.selection_visual.area && self.selection_visual.opacity > 0 {
                let alpha =
                    selection_fill_alpha(self.selection_visual.opacity as f32, canvas_light);
                frame.fill(&path, base.scale_alpha(alpha));
            }
            let stroke_style = canvas::Stroke {
                width: 1.0,
                style: canvas::Style::Solid(base.scale_alpha(if canvas_light {
                    0.95
                } else {
                    0.90
                })),
                line_dash: if crossing || fence {
                    canvas::LineDash {
                        segments: &[4.0, 4.0],
                        offset: 0,
                    }
                } else {
                    canvas::LineDash::default()
                },
                ..Default::default()
            };
            frame.stroke(&path, stroke_style);
            if let Some(cur) = self.selection.borrow().input.last_move_pos {
                let preview = canvas::Path::new(|p| {
                    if let Some(&last) = state.gesture.poly_points.last() {
                        p.move_to(last);
                    }
                    p.line_to(cur);
                    p.line_to(start);
                });
                frame.stroke(&preview, stroke_style);
            }
        }
    }

    /// The dependency lines and markers of the block parameter that is edited.
    fn draw_authoring_feedback(&self, frame: &mut canvas::Frame) {
        frame.with_clip(self.authoring_feedback.clip, |frame| {
            let color = self.authoring_visual.parameter;
            for [a, b] in &self.authoring_feedback.dependencies {
                let line = canvas::Path::line(*a, *b);
                frame.stroke(
                    &line,
                    canvas::Stroke::default()
                        .with_color(color.scale_alpha(0.35))
                        .with_width(7.0),
                );
                frame.stroke(
                    &line,
                    canvas::Stroke::default().with_color(color).with_width(1.0),
                );
            }
            for point in &self.authoring_feedback.markers {
                let marker = canvas::Path::new(|path| {
                    path.move_to(Point::new(point.x - 3.0, point.y));
                    path.line_to(Point::new(point.x + 3.0, point.y));
                    path.move_to(Point::new(point.x, point.y - 3.0));
                    path.line_to(Point::new(point.x, point.y + 3.0));
                });
                frame.stroke(
                    &marker,
                    canvas::Stroke::default().with_color(color).with_width(1.5),
                );
            }
        });
    }

    /// The control polygons of the selected splines.
    fn draw_control_polygons(&self, frame: &mut canvas::Frame) {
        for (points, closed, dotted) in &self.control_polygons {
            if points.len() >= 2 {
                let polygon = canvas::Path::new(|builder| {
                    builder.move_to(points[0]);
                    for point in points.iter().skip(1) {
                        builder.line_to(*point);
                    }
                    if *closed {
                        builder.line_to(points[0]);
                    }
                });
                frame.stroke(
                    &polygon,
                    canvas::Stroke {
                        width: 1.0,
                        // A spline-fit polyline's frame is a grey dotted
                        // line, one-pixel dots every ~4.7 px on screen.
                        style: canvas::Style::Solid(if *dotted {
                            Color::from_rgb8(150, 154, 152)
                        } else {
                            Color::from_rgb(0.72, 0.32, 0.15)
                        }),
                        line_dash: canvas::LineDash {
                            segments: if *dotted {
                                &[1.0, 3.7]
                            } else {
                                &[4.0, 4.0]
                            },
                            offset: 0,
                        },
                        ..Default::default()
                    },
                );
            }
        }
    }

    /// The grip layer: the parameter feedback, the control polygons, the group
    /// `group_boxes`, and the grips.
    pub(super) fn draw_grips(
        &self,
        frame: &mut canvas::Frame,
        group_boxes: &[(Vec<Point>, Color)],
        theme: &Theme,
        bounds: iced::Rectangle,
    ) {
        self.draw_authoring_feedback(frame);
        let grip_bounds = self.grip_clip.unwrap_or(bounds);
        let grip_x0 = grip_bounds.x.max(0.0);
        let grip_y0 = grip_bounds.y.max(0.0);
        let grip_x1 = (grip_bounds.x + grip_bounds.width).min(bounds.width);
        let grip_y1 = (grip_bounds.y + grip_bounds.height).min(bounds.height);
        if grip_x1 > grip_x0 && grip_y1 > grip_y0 {
            let grip_clip = iced::Rectangle {
                x: grip_x0,
                y: grip_y0,
                width: grip_x1 - grip_x0,
                height: grip_y1 - grip_y0,
            };
            frame.with_clip(grip_clip, |frame| {
                self.draw_control_polygons(frame);
                if let Some((from, to)) = self.grip_rubber {
                    frame.stroke(
                        &canvas::Path::line(from, to),
                        canvas::Stroke {
                            width: 1.0,
                            style: canvas::Style::Solid(Color::from_rgb8(225, 160, 30)),
                            line_dash: canvas::LineDash {
                                segments: &[16.0, 10.0],
                                offset: 0,
                            },
                            ..Default::default()
                        },
                    );
                }
                for (corners, colour) in group_boxes {
                    if corners.len() == 4 {
                        let outline = canvas::Path::new(|builder| {
                            builder.move_to(corners[0]);
                            for corner in &corners[1..] {
                                builder.line_to(*corner);
                            }
                            builder.close();
                        });
                        frame.stroke(
                            &outline,
                            canvas::Stroke::default()
                                .with_width(1.0)
                                .with_color(*colour),
                        );
                    }
                }
                draw_move_gizmo(frame, &self.grips);
                for grip in &self.grips {
                    if !matches!(
                        grip.shape,
                        GripShape::GizmoAxis(_) | GripShape::GizmoPlane(_)
                    ) {
                        draw_grip_marker(
                            frame,
                            grip,
                            theme.palette(),
                            &self.selection_visual,
                            &self.authoring_visual,
                        );
                    }
                }
            });
        }
    }

    /// The object snap marker `snap_type` at `sp`, with its construction guides.
    pub(super) fn draw_snap_marker(
        &self,
        frame: &mut canvas::Frame,
        bounds: iced::Rectangle,
        sp: Point,
        snap_type: SnapType,
    ) {
        let (r, g, b) = if snap_type == SnapType::ObjectPick {
            (0.95_f32, 0.50, 0.08) // orange object-snap marker
        } else if let Some([r, g, b]) = self.crosshair.snap_color {
            (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
        } else if crate::ui::style::common::canvas_is_light(self.crosshair_bg) {
            (0.80, 0.45, 0.0) // dark amber: yellow vanishes on a light canvas
        } else {
            (1.0, 0.9, 0.1) // classic yellow OSNAP
        };
        let marker = Color { r, g, b, a: 1.0 };
        let stroke = canvas::Stroke {
            width: if snap_type == SnapType::ObjectPick {
                2.0
            } else {
                1.5
            },
            style: canvas::Style::Solid(marker),
            ..Default::default()
        };
        // Construction guides are canvas-space geometry, NOT snap glyphs.
        // They must be drawn before the SNAPMARKERSIZE transform below.
        // Scaling a guide around the moving snap position makes a fixed
        // acquired endpoint visibly slide as the cursor moves.
        let extension_ray = self.snap_ext_base.and_then(|base| {
            let acquired = self.snap_ext_dir.or_else(|| {
                self.otrack_lines.iter().find_map(|&(origin, tip)| {
                    let offset = (origin.x - base.x).hypot(origin.y - base.y);
                    (offset <= 2.0)
                        .then_some(Point::new(tip.x - origin.x, tip.y - origin.y))
                })
            });
            extension_guide_tip(base, sp, acquired).map(|(unit, tip)| (base, unit, tip))
        });
        let guide_dash = canvas::Stroke {
            line_dash: canvas::LineDash {
                segments: &[4.0, 4.0],
                offset: 0,
            },
            ..canvas::Stroke::default().with_color(marker).with_width(1.0)
        };
        match snap_type {
            SnapType::Extension => {
                if let Some((base, _, tip)) = extension_ray {
                    if let Some((a, b)) = clip_seg(base, tip, bounds) {
                        frame.stroke(&canvas::Path::line(a, b), guide_dash);
                    }
                }
            }
            SnapType::Intersection => {
                // Extended-intersection guide origins must also remain
                // fixed when SNAPMARKERSIZE changes.
                for base in [self.snap_ext_base, self.snap_ext_base2]
                    .into_iter()
                    .flatten()
                {
                    let dx = sp.x - base.x;
                    let dy = sp.y - base.y;
                    let len = dx.hypot(dy);
                    if len > 1e-3 {
                        let tip =
                            Point::new(sp.x + dx / len * 18.0, sp.y + dy / len * 18.0);
                        if let Some((a, b)) = clip_seg(base, tip, bounds) {
                            frame.stroke(&canvas::Path::line(a, b), guide_dash);
                        }
                    }
                }
            }
            _ => {}
        }

        // SNAPMARKERSIZE scales the glyphs drawn for the default 5 px.
        let scale = self.crosshair.snap_size.clamp(1.0, 20.0) / 5.0;
        frame.with_save(|frame| {
            frame.translate(iced::Vector::new(sp.x, sp.y));
            frame.scale(scale);
            frame.translate(iced::Vector::new(-sp.x, -sp.y));
            // Three dots stay aligned with the *same* acquired ray used by the
            // dashed guide (rather than cursor jitter).
            let ray = extension_ray.map_or(Point::new(1.0, 0.0), |(_, unit, _)| unit);
            let glyph = SnapGlyph {
                at: sp,
                marker,
                stroke,
            };
            glyph.draw(frame, snap_type, ray);
        });
    }

    /// Whether a mark round `center` stays inside the edited viewport.
    fn fits_viewport(&self, center: Point, radius: f32) -> bool {
        self.crosshair
            .viewport
            .as_ref()
            .is_none_or(|clip| clip.fits_outline(center, radius))
    }

    /// The cursor at the pointer: MATCHPROP's brush, or the crosshairs with their badges.
    fn draw_cursor(
        &self,
        frame: &mut canvas::Frame,
        bounds: iced::Rectangle,
        theme: &Theme,
        pointer: Option<Point>,
    ) {
        let region = self.crosshair.viewport.as_ref();
        let hovered_grip = self
            .grips
            .iter()
            .find(|grip| grip.is_hovered)
            .map(|grip| grip.pos)
            .filter(|&p| region.is_none_or(|clip| clip.contains(p)));

        // MATCHPROP draws a brush instead of the crosshair.
        if self.show_match_brush {
            let Some(cp) = hovered_grip.or(pointer) else {
                return;
            };
            self.draw_match_cursor(frame, cp);
        } else if self.crosshair.cursor_type == CursorType::Crosshair {
            // A stale grip or magnetic snap across the edge must not draw
            // the cursor outside the viewport or hide it from the user.
            let Some(cp) = crosshair_centre(
                hovered_grip,
                self.snap,
                self.crosshair.magnet,
                self.crosshair.aperture,
                pointer,
            )
            .filter(|&p| region.is_none_or(|clip| clip.contains(p)))
            .or(pointer) else {
                return;
            };
            let sq = if self.crosshair.point_mode {
                0.0
            } else {
                pick_box_half_px(self.crosshair.pick_box)
            };
            self.draw_crosshairs(frame, bounds, cp, sq);
            if self.hover_locked && self.fits_viewport(Point::new(cp.x + sq + 13.0, cp.y - sq - 5.0), 11.0) {
                draw_lock_badge(frame, theme, Point::new(cp.x + sq + 7.0, cp.y - sq - 13.0));
            }
            if let Some(label) = &self.constraint_cursor_badge {
                let center = Point::new(
                    cp.x + sq + if self.hover_locked { 30.0 } else { 12.0 },
                    cp.y - sq - 7.0,
                );
                if self.fits_viewport(center, 9.0) {
                    draw_constraint_badge(frame, label, center);
                }
            }
        }
    }

    /// MATCHPROP's brush or dropper at `cp`, with its pickbox.
    fn draw_match_cursor(&self, frame: &mut canvas::Frame, cp: Point) {
        // Inherit the crosshair's own colour (including a custom
        // crosshair colour) so only the shape changes, never the ink.
        let [cr, cg, cb, ca] = crosshair_rgba(self.crosshair.color, self.crosshair_bg);
        let pickbox_half = if self.crosshair.matchprop_pickbox {
            pick_box_aperture_px(self.crosshair.pick_box)
        } else {
            0.0
        };
        // The brush points into the pickbox from its upper-right
        // corner; its bristle width just meets the frame without
        // covering the box or moving the actual click point.
        let brush_gap = pickbox_half + 3.2 * std::f32::consts::FRAC_1_SQRT_2;
        let brush_tip = if self.crosshair.matchprop_pickbox {
            Point::new(cp.x + brush_gap, cp.y - brush_gap)
        } else {
            cp
        };
        let ink = Color {
            r: cr,
            g: cg,
            b: cb,
            a: ca,
        };
        if self.fits_viewport(brush_tip, 37.0) {
            match self.crosshair.match_glyph() {
                MatchCursorGlyph::SourcePick => draw_match_dropper(frame, brush_tip, ink),
                _ => draw_match_brush(frame, brush_tip),
            }
        }
        if self.crosshair.matchprop_pickbox
            && self.fits_viewport(cp, pickbox_half * std::f32::consts::SQRT_2 + 1.0)
        {
            let half = pickbox_half;
            let square = canvas::Path::rectangle(
                Point::new(cp.x - half, cp.y - half),
                Size::new(half * 2.0, half * 2.0),
            );
            if !self.crosshair.matchprop_source_pick {
                frame.fill(
                    &square,
                    Color {
                        r: 0.24,
                        g: 0.52,
                        b: 0.98,
                        a: 0.88,
                    },
                );
            }
            frame.stroke(
                &square,
                canvas::Stroke {
                    width: 1.25,
                    style: canvas::Style::Solid(Color::from_rgb(0.30, 0.55, 0.98)),
                    ..Default::default()
                },
            );
        }
    }

    /// The arms, the pickbox of half size `sq` and the dot of the crosshairs at `cp`.
    fn draw_crosshairs(
        &self,
        frame: &mut canvas::Frame,
        bounds: iced::Rectangle,
        cp: Point,
        sq: f32,
    ) {
        let region = self.crosshair.viewport.as_ref();
        let [r, g, b, a] = crosshair_rgba(self.crosshair.color, self.crosshair_bg);
        let color = Color { r, g, b, a };
        // Pending client pick: drop the arms, keep a blue pickbox —
        // the same blue as the MCP "waiting for you to pick" pill.
        let pick_pending = self.crosshair.pick_pending;
        let color = if pick_pending {
            Color::from_rgb(0.30, 0.55, 0.98)
        } else {
            color
        };
        let stroke = canvas::Stroke {
            width: if pick_pending { 1.5 } else { 1.0 },
            style: canvas::Style::Solid(color),
            ..Default::default()
        };
        let point_mode = self.crosshair.point_mode;
        let mut arm = crosshair_arm_px(bounds, self.crosshair.size_percent);
        if self.crosshair.short_arms {
            arm = arm.min(CROSSHAIR_ARM);
        }
        // The arms run along the UCS axes; SNAPANG turns the
        // crosshair in plan only.
        let (base_angles, snap_deg): ([f64; 2], f32) = if self.crosshair.isometric {
            (self.crosshair.iso_plane.angles(), self.crosshair.snap_angle_deg)
        } else if let Some((angles, plan)) = self.crosshair.ucs_angles {
            (angles, if plan { self.crosshair.snap_angle_deg } else { 0.0 })
        } else {
            ([0.0, 90.0], self.crosshair.snap_angle_deg)
        };
        // The arms stay only for the normal (non-pending) cursor: a
        // waiting pick shows the box alone, regardless of the UCS
        // rotation, so the square is unmistakable.
        let marks = crosshair_marks(
            cp,
            CrosshairShape {
                sq,
                arm,
                base_angles,
                snap_deg,
            },
            point_mode,
            pick_pending,
            self.crosshair.hide_arms,
        );
        // On whole pixels: a 1-pixel arm or box edge between two
        // pixel rows is drawn two pixels wide and fainter.
        let crisp = |p: Point| crisp_point(p, stroke.width);
        let outline = region.filter(|clip| clip.has_outline());
        let strokes = canvas::Path::new(|path| {
            let mut segment = |a, b| {
                let mut emit = |a, b| {
                    path.move_to(a);
                    path.line_to(b);
                };
                if let Some(clip) = outline {
                    clip.stroke_segments(crisp(a), crisp(b), emit);
                } else {
                    emit(crisp(a), crisp(b));
                }
            };
            for &(a, b) in marks.arms.iter().flatten() {
                segment(a, b);
            }
            if let Some(r) = marks.pickbox.filter(|_| outline.is_some()) {
                let corners = [
                    r.position(),
                    Point::new(r.x + r.width, r.y),
                    Point::new(r.x + r.width, r.y + r.height),
                    Point::new(r.x, r.y + r.height),
                ];
                for i in 0..4 {
                    segment(corners[i], corners[(i + 1) % 4]);
                }
            }
        });
        frame.stroke(&strokes, stroke);
        if let Some(dot) = marks.dot.filter(|&p| self.fits_viewport(p, 1.75)) {
            frame.fill(&canvas::Path::circle(dot, 1.75), color);
        }
        if let Some(box_rect) = marks.pickbox.filter(|_| outline.is_none()) {
            let near = crisp(box_rect.position());
            let far = crisp(Point::new(
                box_rect.x + box_rect.width,
                box_rect.y + box_rect.height,
            ));
            let square = canvas::Path::rectangle(
                near,
                Size::new(far.x - near.x, far.y - near.y),
            );
            frame.stroke(&square, stroke);
        }
    }

    /// Draw the CAD cursor. While a layout viewport is edited it comes back as a
    /// layer of its own, cut to that viewport.
    pub(super) fn draw_viewport_cursor(
        &self,
        frame: &mut canvas::Frame,
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: iced::Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Geometry> {
        let frame_bounds = iced::Rectangle::with_size(bounds.size());
        let over_viewcube = self.show_viewcube && {
            use crate::scene::{VIEWCUBE_PAD, VIEWCUBE_REGION_PX};
            cursor.position_in(bounds).is_some_and(|pos| {
                let vc_x = bounds.width - VIEWCUBE_REGION_PX - VIEWCUBE_PAD;
                let vc_y = VIEWCUBE_PAD;
                pos.x >= vc_x
                    && pos.x <= vc_x + VIEWCUBE_REGION_PX
                    && pos.y >= vc_y
                    && pos.y <= vc_y + VIEWCUBE_REGION_PX
            })
        };
        // Over a Model-tile divider the OS cursor switches to a resize
        // arrow (see `mouse_interaction`); drawing the CAD crosshair on
        // top of it would double up the visual feedback.
        let over_divider = self.divider_under(cursor, bounds);
        // Off the viewport (or under an overlay that took the pointer) the
        // cursor is the OS arrow; no crosshair or brush lingers at the last spot.
        let pointer_away = self.selection.borrow().input.pointer_away;
        let region = self.crosshair.viewport.as_ref();
        let pointer = cursor
            .position_in(bounds)
            .or_else(|| self.selection.borrow().input.last_move_pos);
        if !over_viewcube
            && !over_divider
            && !pointer_away
            && self.nav == NavCursor::None
            && !self.suppressed
        {
            match region {
                Some(clip) if pointer.is_some_and(|p| clip.contains(p)) => {
                    if let Some(visible) = clip.rect.intersection(&frame_bounds) {
                        let mut clipped = canvas::Frame::with_bounds(renderer, visible);
                        self.draw_cursor(&mut clipped, visible, theme, pointer);
                        return Some(clipped.into_geometry());
                    }
                }
                None => self.draw_cursor(frame, bounds, theme, pointer),
                _ => {}
            }
        }
        None
    }

    /// The UCS icon of each Model pane.
    pub(super) fn draw_ucs_icons(&self, frame: &mut canvas::Frame, bounds: iced::Rectangle) {
        for ucs in &self.ucs_icons {
            let (ucs_bounds, ucs_origin) = fit_ucs_icon_to_canvas(
                ucs.canvas,
                bounds.size(),
                ucs.bounds,
                ucs.origin_screen,
            );
            ucs_icon_debug(
                ucs.canvas,
                bounds.size(),
                ucs_bounds,
                ucs.view_proj,
                ucs.axes,
                ucs_origin,
            );
            draw_ucs_icon(
                frame,
                ucs.view_proj,
                ucs_bounds,
                ucs.axes,
                ucs_origin,
                ucs.hover,
                ucs.selected,
                self.crosshair_bg,
            );
        }
    }

    /// The alignment lines of Object Snap Tracking and the marks of what it acquired.
    pub(super) fn draw_tracking(&self, frame: &mut canvas::Frame, theme: &Theme, bounds: iced::Rectangle) {
        let track_color = theme.palette().primary.base.color.scale_alpha(0.7);
        // The alignment line the cursor is currently locked to — drawn at its
        // real angle from the acquired point through the lock and a little
        // beyond, dashed so it reads as a construction guide. This covers the
        // ortho (0°/90°), polar, and edge-extension cases uniformly (#219).
        for &(base, tip) in &self.otrack_lines {
            let dx = tip.x - base.x;
            let dy = tip.y - base.y;
            let len = (dx * dx + dy * dy).sqrt();
            if len > 1e-3 {
                // Extend the alignment path well past both ends along its
                // direction so it reads as a full construction line through the
                // acquired point, not a stub between the corner and the cursor
                // (#219), then clip it to the viewport ourselves: the canvas
                // clips only after tessellating, which is too late for a dash
                // pattern (see `clip_seg`).
                let (ux, uy) = (dx / len, dy / len);
                const L: f32 = 5000.0;
                let p0 = Point::new(base.x - ux * L, base.y - uy * L);
                let p1 = Point::new(tip.x + ux * L, tip.y + uy * L);
                let dash = canvas::Stroke {
                    line_dash: canvas::LineDash {
                        segments: &TRACKING_DASH_PX,
                        offset: 0,
                    },
                    ..canvas::Stroke::default()
                        .with_color(track_color)
                        .with_width(1.0)
                };
                if let Some((a, b)) = clip_seg(p0, p1, bounds) {
                    frame.stroke(&canvas::Path::line(a, b), dash);
                }
            }
        }
        // Two alignment lines hold the cursor where they cross: a thin X
        // marks the point (#6412). On an object the Intersection snap has
        // its own, heavier one there.
        let snap_marked = matches!(
            self.snap,
            Some((_, SnapType::Intersection | SnapType::ApparentIntersection))
        );
        if let Some(at) = lines_crossing(&self.otrack_lines).filter(|_| !snap_marked) {
            let r = self.crosshair.snap_size.clamp(1.0, 20.0);
            let stroke = canvas::Stroke::default()
                .with_color(theme.palette().primary.base.color)
                .with_width(1.0);
            for dy in [-r, r] {
                let ends = (Point::new(at.x - r, at.y - dy), Point::new(at.x + r, at.y + dy));
                frame.stroke(&canvas::Path::line(ends.0, ends.1), stroke);
            }
        }
        for marker in &self.cleanup_markers {
            draw_cleanup_marker(frame, *marker);
        }
        // The hovered curve's centre: the Center snap glyph with a small
        // cross, in the tracking colour, until the cursor moves away.
        if let Some(c) = self.centre_cue {
            let scale = self.crosshair.snap_size.clamp(1.0, 20.0) / 5.0;
            let stroke = canvas::Stroke::default()
                .with_color(track_color)
                .with_width(1.5);
            frame.stroke(&canvas::Path::circle(c, 5.5 * scale), stroke);
            let h = 3.0 * scale;
            frame.stroke(
                &canvas::Path::line(Point::new(c.x - h, c.y), Point::new(c.x + h, c.y)),
                stroke,
            );
            frame.stroke(
                &canvas::Path::line(Point::new(c.x, c.y - h), Point::new(c.x, c.y + h)),
                stroke,
            );
        }
        // The acquired Parallel-snap reference — a small ∥ glyph on its line so
        // the user sees which line the parallel is measured from. (#277)
        if let Some(m) = self.parallel_ref_marker {
            let stroke = canvas::Stroke::default()
                .with_color(track_color)
                .with_width(1.5);
            let r = 6.0_f32;
            let off = 3.0_f32;
            let b1 = canvas::Path::new(|b| {
                b.move_to(Point::new(m.x - r - off, m.y + r));
                b.line_to(Point::new(m.x + r - off, m.y - r));
            });
            let b2 = canvas::Path::new(|b| {
                b.move_to(Point::new(m.x - r + off, m.y + r));
                b.line_to(Point::new(m.x + r + off, m.y - r));
            });
            frame.stroke(&b1, stroke);
            frame.stroke(&b2, stroke);
        }
    }

    /// The authored block parameters: the visibility state, points and dimensions.
    pub(super) fn draw_authoring(&self, frame: &mut canvas::Frame) {
        if let Some((point, label, clip, selected)) = &self.authoring_visibility {
            frame.with_clip(*clip, |frame| {
                let style = &self.authoring_visual;
                let color = style.parameter;
                let r = style.grip_size / 2.0;
                let triangle = canvas::Path::new(|builder| {
                    builder.move_to(Point::new(point.x - r, point.y - r));
                    builder.line_to(Point::new(point.x + r, point.y - r));
                    builder.line_to(Point::new(point.x, point.y + r));
                    builder.close();
                });
                if *selected {
                    frame.stroke(
                        &canvas::Path::circle(*point, 10.0),
                        canvas::Stroke::default().with_color(color).with_width(2.0),
                    );
                }
                frame.fill(&triangle, style.grip);
                authoring::draw_label(
                    frame,
                    Point::new(point.x + 5.0, point.y - 4.0),
                    label,
                    color,
                    None,
                    0.0,
                    style,
                );
            });
        }
        for (point, label_point, label, clip, selected) in &self.authoring_points {
            frame.with_clip(*clip, |frame| {
                let style = &self.authoring_visual;
                let color = style.parameter;
                if *selected {
                    frame.stroke(
                        &canvas::Path::circle(*point, 10.0),
                        canvas::Stroke::default().with_color(color).with_width(2.0),
                    );
                }
                frame.stroke(
                    &canvas::Path::line(*point, *label_point),
                    canvas::Stroke::default().with_color(color),
                );
                frame.fill(
                    &authoring::grip_rectangle(*point, style.grip_size),
                    style.grip,
                );
                authoring::draw_label(
                    frame,
                    Point::new(label_point.x + 5.0, label_point.y - 4.0),
                    label,
                    color,
                    None,
                    0.0,
                    style,
                );
            });
        }
        for dimension in &self.authoring_dimensions {
            frame.with_clip(dimension.clip, |frame| {
                self.draw_authoring_dimension(frame, dimension);
                draw_authoring_grips(frame, dimension, &self.authoring_visual);
            });
        }
    }

    /// A block parameter shown as a dimension: its lines, arrows and labels.
    fn draw_authoring_dimension(&self, frame: &mut canvas::Frame, dimension: &AuthoringDimension) {
        let style = &self.authoring_visual;
        let color = if dimension.is_action {
            style.action
        } else {
            style.parameter
        };
        if dimension.selected {
            for point in dimension
                .base_grips
                .iter()
                .chain(dimension.lookup_grips.iter())
                .chain(dimension.round_grips.iter())
                .chain(dimension.grips.iter().map(|(point, _)| point))
            {
                frame.stroke(
                    &canvas::Path::circle(*point, 10.0),
                    canvas::Stroke::default()
                        .with_color(color)
                        .with_width(2.0),
                );
            }
        }
        for [a, b] in &dimension.lines {
            frame.stroke(
                &canvas::Path::line(*a, *b),
                canvas::Stroke::default().with_color(color),
            );
        }
        for [a, b] in &dimension.dimensions {
            let dx = b.x - a.x;
            let dy = b.y - a.y;
            let length = dx.hypot(dy).max(1.0);
            let (x, y) = (dx / length, dy / length);
            for (point, sign) in [(a, 1.0), (b, -1.0)] {
                let tip = Point::new(
                    point.x + sign * 7.0 * x,
                    point.y + sign * 7.0 * y,
                );
                let arrow = canvas::Path::new(|path| {
                    path.move_to(*point);
                    path.line_to(Point::new(
                        tip.x - 2.5 * y,
                        tip.y + 2.5 * x,
                    ));
                    path.line_to(Point::new(
                        tip.x + 2.5 * y,
                        tip.y - 2.5 * x,
                    ));
                    path.close();
                });
                frame.fill(&arrow, color);
            }
        }
        for (index, (point, label)) in dimension.labels.iter().enumerate() {
            // Keep diagonal dimension lines from crossing the label.
            let background = Color::from_rgba(
                self.crosshair_bg[0],
                self.crosshair_bg[1],
                self.crosshair_bg[2],
                self.crosshair_bg[3],
            );
            let angle = authoring::label_angle(
                &dimension.dimensions,
                index,
                style.horizontal,
            );
            authoring::draw_label(
                frame,
                Point::new(point.x + 5.0, point.y - 4.0),
                label,
                color,
                Some(background),
                angle,
                style,
            );
        }
    }

    /// The points a hovered constraint glyph acts on, and its tooltip.
    pub(super) fn draw_glyph_hover(
        &self,
        frame: &mut canvas::Frame,
        glyph: &GlyphEntry,
        theme: &Theme,
        bounds: iced::Rectangle,
    ) {
        let red = Color::from_rgb(1.0, 0.0, 0.0);
        let stroke = canvas::Stroke::default().with_color(red).with_width(1.5);
        for point in glyph.hover.iter() {
            let first = canvas::Path::line(
                Point::new(
                    point.x - CONSTRAINT_HOVER_MARKER_RADIUS,
                    point.y - CONSTRAINT_HOVER_MARKER_RADIUS,
                ),
                Point::new(
                    point.x + CONSTRAINT_HOVER_MARKER_RADIUS,
                    point.y + CONSTRAINT_HOVER_MARKER_RADIUS,
                ),
            );
            let second = canvas::Path::line(
                Point::new(
                    point.x - CONSTRAINT_HOVER_MARKER_RADIUS,
                    point.y + CONSTRAINT_HOVER_MARKER_RADIUS,
                ),
                Point::new(
                    point.x + CONSTRAINT_HOVER_MARKER_RADIUS,
                    point.y - CONSTRAINT_HOVER_MARKER_RADIUS,
                ),
            );
            frame.stroke(&first, stroke);
            frame.stroke(&second, stroke);
        }
        if let Some(label) = &self.constraint_glyph_tooltip {
            let (glyph_top_left, glyph_size) = (
                glyph.top_left,
                glyph.size,
            );
            let width = (label.chars().count() as f32 * 7.0 + 14.0).max(54.0);
            let height = 24.0;
            let left = glyph_top_left
                .x
                .clamp(2.0, (bounds.width - width - 2.0).max(2.0));
            let top = (glyph_top_left.y + glyph_size.height + 4.0)
                .clamp(2.0, (bounds.height - height - 2.0).max(2.0));
            let tooltip = canvas::Path::rounded_rectangle(
                Point::new(left, top),
                Size::new(width, height),
                4.0.into(),
            );
            frame.fill(&tooltip, theme.palette().background.strong.color);
            frame.stroke(
                &tooltip,
                canvas::Stroke::default()
                    .with_color(theme.palette().background.strong.text)
                    .with_width(1.0),
            );
            frame.fill_text(canvas::Text {
                content: label.to_string(),
                position: snap_point(Point::new(
                    left + width * 0.5,
                    top + height * 0.5,
                )),
                color: theme.palette().background.strong.text,
                size: iced::Pixels(12.0),
                align_x: iced::alignment::Horizontal::Center.into(),
                align_y: iced::alignment::Vertical::Center,
                shaping: iced::advanced::text::Shaping::Advanced,
                ..Default::default()
            });
        }
    }

    /// A small cross at each acquired tracking point.
    pub(super) fn draw_tracking_marks(&self, frame: &mut canvas::Frame, theme: &Theme) {
        let base_color = theme.palette().primary.base.color;
        for ost in &self.ost_points {
            // Temporary TT points read as a distinct colour, and
            // the point dropped by the cap fades out.
            let track_color = if ost.evicted {
                base_color.scale_alpha(0.25)
            } else if ost.temporary {
                theme.palette().warning.base.color.scale_alpha(0.9)
            } else {
                base_color.scale_alpha(0.7)
            };
            let tp = ost.screen;
            let stroke = canvas::Stroke::default()
                .with_color(track_color)
                .with_width(1.0);
            let sz = 5.0_f32;
            let h = canvas::Path::line(
                Point {
                    x: tp.x - sz,
                    y: tp.y,
                },
                Point {
                    x: tp.x + sz,
                    y: tp.y,
                },
            );
            let v = canvas::Path::line(
                Point {
                    x: tp.x,
                    y: tp.y - sz,
                },
                Point {
                    x: tp.x,
                    y: tp.y + sz,
                },
            );
            frame.stroke(&h, stroke);
            frame.stroke(&v, stroke);
        }
    }
}

/// Draws the marker of an object snap at one point.
struct SnapGlyph {
    at: Point,
    marker: Color,
    stroke: canvas::Stroke<'static>,
}

impl SnapGlyph {
    /// The point `dx`, `dy` from the snap point.
    fn point(&self, dx: f32, dy: f32) -> Point {
        Point::new(self.at.x + dx, self.at.y + dy)
    }

    /// A line through `offsets` from the snap point, back to its start when
    /// `closed`.
    fn shape(&self, offsets: &[(f32, f32)], closed: bool) -> canvas::Path {
        canvas::Path::new(|b| {
            for (k, &(dx, dy)) in offsets.iter().enumerate() {
                if k == 0 {
                    b.move_to(self.point(dx, dy));
                } else {
                    b.line_to(self.point(dx, dy));
                }
            }
            if closed {
                b.close();
            }
        })
    }

    /// A box round the snap point, `w` and `h` to each side.
    fn rectangle(&self, w: f32, h: f32) -> canvas::Path {
        canvas::Path::rectangle(self.point(-w, -h), Size::new(w * 2.0, h * 2.0))
    }

    fn circle(&self, r: f32) -> canvas::Path {
        canvas::Path::circle(self.at, r)
    }

    fn cross(&self, frame: &mut canvas::Frame, r: f32) {
        frame.stroke(&self.shape(&[(-r, -r), (r, r)], false), self.stroke);
        frame.stroke(&self.shape(&[(-r, r), (r, -r)], false), self.stroke);
    }

    /// Draw the glyph of `snap_type`; `ray` is the direction of an extension.
    fn draw(&self, frame: &mut canvas::Frame, snap_type: SnapType, ray: Point) {
        let (stroke, marker) = (self.stroke, self.marker);
        match snap_type {
            SnapType::ObjectPick => {
                // Target box + center dot (object-acquisition glyph).
                frame.stroke(&self.rectangle(7.0, 7.0), stroke);
                frame.fill(
                    &self.circle(3.0),
                    Color {
                        r: 0.95,
                        g: 0.50,
                        b: 0.08,
                        a: 0.85,
                    },
                );
            }
            SnapType::Endpoint => frame.stroke(&self.rectangle(5.0, 5.0), stroke),
            SnapType::Midpoint => frame.stroke(&self.triangle(), stroke),
            SnapType::Center => frame.stroke(&self.circle(5.5), stroke),
            SnapType::GeometricCenter => {
                // Pentagon around a centre dot: the area centroid.
                let r = 6.5_f32;
                let corners: [(f32, f32); 5] = std::array::from_fn(|k| {
                    let a = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::TAU / 5.0;
                    (r * a.cos(), r * a.sin())
                });
                frame.stroke(&self.shape(&corners, true), stroke);
                frame.fill(&self.circle(1.6), marker);
            }
            SnapType::Node => {
                // Circle with an inscribed X.
                let r = 5.5_f32;
                frame.stroke(&self.circle(r), stroke);
                self.cross(frame, r * std::f32::consts::FRAC_1_SQRT_2);
            }
            SnapType::Quadrant => frame.stroke(&self.diamond(6.0), stroke),
            // The guide is drawn unscaled by the caller; only the X glyph
            // belongs inside the SNAPMARKERSIZE transform.
            SnapType::Intersection => self.cross(frame, 5.0),
            SnapType::ApparentIntersection => {
                // X like Intersection, framed by a small square so the
                // two are visually distinguishable.
                let r = 5.0_f32;
                frame.stroke(&self.rectangle(r, r), stroke);
                self.cross(frame, r - 1.5);
            }
            SnapType::Insertion => {
                // Two overlapping rectangles (a small "tag" glyph).
                let r = 5.0_f32;
                frame.stroke(&self.rectangle(r, r * 0.5), stroke);
                frame.stroke(&self.rectangle(r * 0.5, r), stroke);
            }
            SnapType::Perpendicular => {
                // Right-angle hook in the lower-left quadrant.
                let r = 6.0_f32;
                frame.stroke(&self.shape(&[(-r, -r), (-r, r), (r, r)], false), stroke);
                frame.stroke(&self.shape(&[(-r, 0.0), (0.0, 0.0), (0.0, r)], false), stroke);
            }
            SnapType::Tangent => {
                // Circle with a tangent bar across the top.
                let r = 5.5_f32;
                frame.stroke(&self.circle(r), stroke);
                frame.stroke(&self.shape(&[(-r, -r), (r, -r)], false), stroke);
            }
            SnapType::Nearest => frame.stroke(&self.bowtie(), stroke),
            SnapType::Extension => {
                // Only the three-dot marker is scaled. The actual
                // guide and diagnostic dot are drawn in canvas space.
                for k in [-7.0_f32, 0.0, 7.0] {
                    let dot = canvas::Path::circle(self.point(ray.x * k, ray.y * k), 1.4);
                    frame.fill(&dot, marker);
                }
            }
            SnapType::Parallel => {
                // Two short parallel diagonal bars.
                let r = 6.0_f32;
                for off in [-3.0_f32, 3.0] {
                    frame.stroke(&self.shape(&[(off - r, r), (off + r, -r)], false), stroke);
                }
            }
            SnapType::Grid => {
                let arm = 4.0_f32;
                frame.stroke(&self.shape(&[(-arm, 0.0), (arm, 0.0)], false), stroke);
                frame.stroke(&self.shape(&[(0.0, -arm), (0.0, arm)], false), stroke);
            }
            // Filled square: the solid rhyme of Endpoint's hollow box.
            SnapType::Vertex => frame.fill(&self.rectangle(5.0, 5.0), marker),
            // Filled triangle: the solid rhyme of Midpoint's outline.
            SnapType::EdgeMidpoint => frame.fill(&self.triangle(), marker),
            // Filled disc: the solid rhyme of Center's outline.
            SnapType::FaceCenter => frame.fill(&self.circle(5.5), marker),
            // Filled diamond: distinct from Quadrant's outline.
            SnapType::Knot => frame.fill(&self.diamond(5.5), marker),
            SnapType::FacePerpendicular => {
                // Right-angle hook like the 2D marker, plus a filled foot
                // dot marking the face contact.
                let r = 6.0_f32;
                frame.stroke(&self.shape(&[(-r, -r), (-r, r), (r, r)], false), stroke);
                frame.fill(&self.circle(2.0), marker);
            }
            SnapType::CloudNode => {
                // A filled dot in a square: one point of the cloud.
                frame.stroke(&self.rectangle(6.0, 6.0), stroke);
                frame.fill(&self.circle(2.0), marker);
            }
            // Filled bowtie: the solid rhyme of Nearest's outline.
            SnapType::NearestFace => frame.fill(&self.bowtie(), marker),
        }
    }

    fn triangle(&self) -> canvas::Path {
        let r = 6.0_f32;
        self.shape(&[(0.0, -r), (r * 0.866, r * 0.5), (-r * 0.866, r * 0.5)], true)
    }

    fn diamond(&self, r: f32) -> canvas::Path {
        self.shape(&[(0.0, -r), (r, 0.0), (0.0, r), (-r, 0.0)], true)
    }

    /// Bowtie / hourglass — two opposed triangles meeting at the snap point.
    fn bowtie(&self) -> canvas::Path {
        let r = 5.5_f32;
        self.shape(&[(-r, -r), (r, -r), (-r, r), (r, r)], true)
    }
}

// Draw a selection marquee (green crossing / blue window) as a filled,
// stroked rectangle between two canvas points. Shared by the live
// box-selection and the preview-only window marquee (#291).
fn draw_marquee(
    frame: &mut canvas::Frame,
    a: Point,
    b: Point,
    crossing: bool,
    theme: &Theme,
    visual: &SelectionVisualOptions,
    canvas_bg: [f32; 4],
) {
    let base = resolve_selection_base_color(crossing, theme, visual, canvas_bg);
    let canvas_light = crate::ui::style::common::canvas_is_light(canvas_bg);
    // Desk-spanning marquee edge case: deliberate limitation to avoid mid-drag rectangle color splits when dragged past sheet onto desk.
    // Edges on whole pixels, so the 1-pixel outline stays one
    // pixel wide and in its own colour.
    let x0 = crisp_px(a.x.min(b.x), 1.0);
    let y0 = crisp_px(a.y.min(b.y), 1.0);
    let w = crisp_px(a.x.max(b.x), 1.0) - x0;
    let h = crisp_px(a.y.max(b.y), 1.0) - y0;
    let rect = canvas::Path::rectangle(Point::new(x0, y0), Size::new(w, h));
    if visual.area && visual.opacity > 0 {
        let alpha = selection_fill_alpha(visual.opacity as f32, canvas_light);
        let fill = base.scale_alpha(alpha);
        frame.fill(&rect, fill);
    }
    let stroke_alpha = if canvas_light { 0.95 } else { 0.90 };
    let stroke = base.scale_alpha(stroke_alpha);
    frame.stroke(
        &rect,
        canvas::Stroke {
            width: 1.0,
            style: canvas::Style::Solid(stroke),
            line_dash: if crossing {
                canvas::LineDash {
                    segments: &[4.0, 4.0],
                    offset: 0,
                }
            } else {
                canvas::LineDash::default()
            },
            ..Default::default()
        },
    );
}

/// A small padlock with its corner at `at`: the hovered object sits on a locked
/// layer (issue: locked objects are visible, snappable and selectable but not
/// editable).
fn draw_lock_badge(frame: &mut canvas::Frame, theme: &Theme, at: Point) {
    let warning = theme.palette().warning.base;
    let amber = warning.color.scale_alpha(0.98);
    let dark = warning.text;
    let Point { x: bx, y: by } = at;
    // Lock body (filled).
    let body =
        canvas::Path::rectangle(Point::new(bx, by + 6.0), Size::new(12.0, 9.0));
    frame.fill(&body, amber);
    // Shackle: an inverted-U above the body (squared so the
    // shape is unambiguous regardless of arc winding).
    let shackle = canvas::Path::new(|b| {
        b.move_to(Point::new(bx + 2.5, by + 6.0));
        b.line_to(Point::new(bx + 2.5, by + 2.5));
        b.line_to(Point::new(bx + 9.5, by + 2.5));
        b.line_to(Point::new(bx + 9.5, by + 6.0));
    });
    frame.stroke(
        &shackle,
        canvas::Stroke {
            width: 1.8,
            style: canvas::Style::Solid(amber),
            line_join: canvas::LineJoin::Round,
            ..Default::default()
        },
    );
    // Keyhole.
    let hole = canvas::Path::circle(Point::new(bx + 6.0, by + 10.5), 1.4);
    frame.fill(&hole, dark);
}

/// The badge of a constraint command beside the crosshairs.
fn draw_constraint_badge(frame: &mut canvas::Frame, label: &str, center: Point) {
    let blue = Color::from_rgb8(35, 145, 230);
    let badge = canvas::Path::circle(center, 8.5);
    frame.fill(&badge, blue);
    if label == "◎" {
        draw_concentric_constraint_glyph(frame, center, Color::WHITE);
    } else if label == "T" {
        draw_tangent_constraint_glyph(frame, center, Color::WHITE);
    } else {
        frame.fill_text(canvas::Text {
            content: label.to_owned(),
            position: snap_point(center),
            color: Color::WHITE,
            size: iced::Pixels(11.0),
            align_x: iced::alignment::Horizontal::Center.into(),
            align_y: iced::alignment::Vertical::Center,
            shaping: iced::advanced::text::Shaping::Advanced,
            ..Default::default()
        });
    }
}

/// The grips of a block parameter shown as a dimension.
fn draw_authoring_grips(
    frame: &mut canvas::Frame,
    dimension: &AuthoringDimension,
    style: &authoring::AuthoringVisualOptions,
) {
    let grip_scale = style.grip_size / 8.0;
    for point in &dimension.base_grips {
        let stroke = canvas::Stroke::default().with_color(style.grip);
        frame.stroke(
            &canvas::Path::circle(*point, 6.0 * grip_scale),
            stroke,
        );
        frame.stroke(
            &canvas::Path::line(
                Point::new(point.x - 9.0 * grip_scale, point.y),
                Point::new(point.x + 9.0 * grip_scale, point.y),
            ),
            stroke,
        );
        frame.stroke(
            &canvas::Path::line(
                Point::new(point.x, point.y - 9.0 * grip_scale),
                Point::new(point.x, point.y + 9.0 * grip_scale),
            ),
            stroke,
        );
    }
    for point in &dimension.lookup_grips {
        frame.fill(
            &canvas::Path::new(|p| {
                p.move_to(Point::new(
                    point.x - 5.0 * grip_scale,
                    point.y - 4.0 * grip_scale,
                ));
                p.line_to(Point::new(
                    point.x + 5.0 * grip_scale,
                    point.y - 4.0 * grip_scale,
                ));
                p.line_to(Point::new(
                    point.x,
                    point.y + 5.0 * grip_scale,
                ));
                p.close();
            }),
            style.grip,
        );
    }
    for point in &dimension.round_grips {
        frame.fill(
            &canvas::Path::circle(*point, 3.5 * grip_scale),
            style.grip,
        );
    }
    for (point, base) in &dimension.grips {
        let marker = if let Some(base) = base {
            let dx = point.x - base.x;
            let dy = point.y - base.y;
            let length = dx.hypot(dy).max(1.0);
            let (x, y) = (dx / length, dy / length);
            canvas::Path::new(|path| {
                path.move_to(Point::new(
                    point.x + 5.0 * x * grip_scale,
                    point.y + 5.0 * y * grip_scale,
                ));
                path.line_to(Point::new(
                    point.x - (4.0 * x + 4.0 * y) * grip_scale,
                    point.y - (4.0 * y - 4.0 * x) * grip_scale,
                ));
                path.line_to(Point::new(
                    point.x - (4.0 * x - 4.0 * y) * grip_scale,
                    point.y - (4.0 * y + 4.0 * x) * grip_scale,
                ));
                path.close();
            })
        } else {
            authoring::grip_rectangle(*point, style.grip_size)
        };
        frame.fill(&marker, style.grip);
    }
}
