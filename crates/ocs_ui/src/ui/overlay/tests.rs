use super::*;
use crate::command::{DynGuide, DynRole};

#[test]
fn full_crosshair_stops_at_the_active_paper_viewport_and_yields_to_the_arrow() {
    use canvas::Program;
    use iced::advanced::graphics::geometry::Renderer as _;
    use iced::advanced::renderer::Headless;

    let _guard = crate::ui::headless_ui_lock();
    let mut scene = crate::scene::Scene::new();
    scene.session.document.add_layout("Sheet").unwrap();
    scene.set_current_layout("Sheet".into());
    let mut viewport = document::entities::Viewport::new();
    viewport.id = 2;
    viewport.width = 80.0;
    viewport.height = 60.0;
    viewport.center = document::types::Vector3::ZERO;
    viewport.turn_on();
    let handle = scene.add_entity(document::EntityType::Viewport(Box::new(viewport)));
    scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
        glam::DVec3::new(-100., -80., 0.),
        glam::DVec3::new(100., 80., 0.),
        1.25,
    );
    let region = scene.viewport_screen_region(handle, (200., 160.)).unwrap();
    let rect = region.rect;
    let mut overlay = SelectionCanvas {
        selection: Default::default(),
        snap: Default::default(),
        snap_ext_base: Default::default(),
        snap_ext_base2: Default::default(),
        snap_ext_dir: Default::default(),
        grips: Default::default(),
        control_polygons: Default::default(),
        grip_rubber: Default::default(),
        group_boxes: Default::default(),
        grip_clip: Default::default(),
        ucs_icons: Default::default(),
        ost_points: Default::default(),
        otrack_lines: Default::default(),
        parallel_ref_marker: Default::default(),
        centre_cue: Default::default(),
        cleanup_markers: Default::default(),
        show_viewcube: Default::default(),
        dividers: Default::default(),
        pane_move_rect: Default::default(),
        pane_drop_rect: Default::default(),
        pane_hover: Default::default(),
        nav: Default::default(),
        suppressed: Default::default(),
        hover_locked: Default::default(),
        crosshair_bg: [1.0; 4],
        crosshair: CrosshairOptions {
            viewport: Some(region),
            size_percent: 100,
            pick_box: 3,
            cursor_type: CursorType::Crosshair,
            color: Some([0, 0, 0]),
            isometric: false,
            iso_plane: IsoPlane::Top,
            snap_angle_deg: 0.0,
            ucs_angles: None,
            point_mode: false,
            pick_pending: false,
            matchprop_source_pick: false,
            matchprop_pickbox: false,
            hide_arms: false,
            short_arms: false,
            snap_color: None,
            snap_size: Default::default(),
            magnet: true,
            aperture: 25.0,
        },
        show_match_brush: Default::default(),
        selection_visual: Default::default(),
        constraint_glyphs: Default::default(),
        constraint_glyph_selected: Default::default(),
        constraint_glyph_tooltip: Default::default(),
        constraint_cursor_badge: Default::default(),
        authoring_visibility: Default::default(),
        authoring_points: Default::default(),
        authoring_dimensions: Default::default(),
        authoring_visual: authoring::AuthoringVisualOptions {
            action: Color::WHITE,
            parameter: Color::WHITE,
            grip: Color::WHITE,
            grip_size: 8.0,
            text_size: 12.0,
            font: String::new(),
            horizontal: true,
        },
        authoring_feedback: Default::default(),
    };
    let backend = std::env::var("ICED_TEST_BACKEND").ok();
    let mut renderer = iced::futures::executor::block_on(iced::Renderer::new(
        Default::default(),
        backend.as_deref(),
    ))
    .expect("headless renderer");
    let bounds = iced::Rectangle::with_size(Size::new(200., 160.));
    let inside = Point::new(rect.center_x(), rect.center_y());
    let outside = Point::new(rect.x - 12., inside.y);
    let mut paint = |overlay: &SelectionCanvas, point, expected, radius: Option<f32>| {
        let cursor = mouse::Cursor::Available(point);
        let state = SelectionCanvasState::default();
        assert_eq!(overlay.mouse_interaction(&state, bounds, cursor), expected);
        iced::advanced::Renderer::reset(&mut renderer, bounds);
        for layer in overlay.draw(&state, &renderer, &Theme::Dark, bounds, cursor) {
            renderer.draw_geometry(layer);
        }
        let pixels = renderer.screenshot(Size::new(200, 160), 1.0, Color::WHITE);
        let mut ink = (0, 0);
        for (i, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            if pixel[0] < 225 {
                let p = Point::new((i % 200) as f32 + 0.5, (i / 200) as f32 + 0.5);
                if rect.expand(1.0).contains(p) && radius.is_none_or(|r| p.distance(inside) <= r + 1.) {
                    ink.0 += 1;
                } else {
                    ink.1 += 1;
                }
            }
        }
        ink
    };
    let (inner, outer) = paint(&overlay, inside, mouse::Interaction::Hidden, None);
    assert!(inner > 40, "missing crosshair");
    assert_eq!(outer, 0, "crosshair escaped the viewport");
    assert_eq!(paint(&overlay, outside, mouse::Interaction::Idle, None), (0, 0));
    // A circular VPCLIP cuts the arms before they reach the rectangular
    // extent. A point between the two outlines gets the system cursor.
    let mut circle = document::entities::Circle::new();
    circle.center = document::types::Vector3::ZERO;
    circle.radius = 24.;
    let boundary = scene.add_entity(document::EntityType::Circle(circle));
    let Some(document::EntityType::Viewport(vp)) = scene.session.document.get_entity_mut(handle) else {
        unreachable!()
    };
    vp.clip_boundary_handle = boundary;
    vp.status.non_rectangular_clipping = true;
    overlay.crosshair.viewport = scene.viewport_screen_region(handle, (200., 160.));
    let radius = Some(rect.width * 24. / 80.);
    let (inner, outer) = paint(&overlay, inside, mouse::Interaction::Hidden, radius);
    assert!(inner > 40);
    assert_eq!(outer, 0, "crosshair escaped VPCLIP");
    let corner = Point::new(rect.x + 3., rect.y + 3.);
    assert_eq!(paint(&overlay, corner, mouse::Interaction::Idle, radius), (0, 0));

    overlay.crosshair.viewport = None;
    assert!(paint(&overlay, inside, mouse::Interaction::Hidden, None).1 > 40);
}

mod dyn_guide_tests {
    use super::*;

    #[test]
    fn arc_vector_and_dimensions_use_constrained_endpoint_not_mouse() {
        use canvas::Program;
        use iced::advanced::graphics::geometry::Renderer as _;
        use iced::advanced::renderer::Headless;
        let _guard = crate::ui::headless_ui_lock();
        let backend = std::env::var("ICED_TEST_BACKEND").ok();
        let mut renderer = iced::futures::executor::block_on(iced::Renderer::new(
            Default::default(), backend.as_deref(),
        )).expect("headless renderer");
        let bounds = iced::Rectangle::with_size(Size::new(480., 360.));
        for guide in [DynGuide::ArcDirection, DynGuide::ArcContinuation] {
            let field = |role, value: &str| DynBox {
                label: String::new(), value: value.into(), active: true,
                locked: false, role, center: None,
            };
            let mut boxes = vec![field(DynRole::Angle, "90°")];
            if guide == DynGuide::ArcContinuation {
                boxes.insert(0, field(DynRole::Distance, "250.00"));
            }
            let input = DynInputCanvas {
                outline_text: true,
                cursor_screen: Point::new(102., 45.),
                guide_end: Some(Point::new(140., 50.)),
                base_screen: Some(Point::new(140., 300.)),
                ref_screen: Some(Point::new(141., 300.)),
                label_screen: None, guide, boxes,
                prompt: String::new(), tracking_hint: None, inline_completion: None,
                suggestions: Vec::new(), highlighted: 0, bottom_inset: 0.,
            };
            iced::advanced::Renderer::reset(&mut renderer, bounds);
            for layer in input.draw(&Default::default(), &renderer, &Theme::Dark,
                bounds, mouse::Cursor::Unavailable) {
                renderer.draw_geometry(layer);
            }
            let rgba = renderer.screenshot(Size::new(480, 360), 1.0, Color::BLACK);
            let ink = |x: usize, y: usize| {
                rgba[(y * 480 + x) * 4..][..3].iter().any(|v| *v > 20)
            };
            // The phantom follows x=140 even though the cursor is at x=102.
            let dashes = (65..285).filter(|&y| (138..=142).any(|x| ink(x, y))).count();
            assert!((90..210).contains(&dashes), "{guide:?}: {dashes}");
            let dim = (85..100).any(|x| ink(x, 175));
            assert_eq!(dim, guide == DynGuide::ArcContinuation);
            let angle = (306..326).any(|x| (112..134).any(|y| ink(x, y)));
            assert!(angle, "angle box at 45 degrees");
            assert!((165..380).filter(|&x| (298..303).any(|y| ink(x,y))).count() > 25);
        }
    }

    #[test]
    fn dyn_input_outlines_put_ink_inside_the_prompt_and_both_coordinates() {
        use canvas::Program;
        use iced::advanced::graphics::geometry::Renderer as _;
        use iced::advanced::renderer::Headless;

        let _guard = crate::ui::headless_ui_lock();
        let backend = std::env::var("ICED_TEST_BACKEND").ok();
        let mut renderer = iced::futures::executor::block_on(iced::Renderer::new(
            Default::default(),
            backend.as_deref(),
        ))
        .expect("headless renderer");
        let field = |role, active| DynBox {
            label: String::new(),
            value: "123.45".into(),
            active,
            locked: false,
            role,
            center: None,
        };
        let input = DynInputCanvas {
            outline_text: true,
            cursor_screen: Point::ORIGIN,
            guide_end: None,
            base_screen: None,
            ref_screen: None,
            label_screen: None,
            guide: DynGuide::None,
            boxes: vec![field(DynRole::X, true), field(DynRole::Y, false)],
            prompt: "First point".into(),
            tracking_hint: None,
            inline_completion: None,
            suggestions: Vec::new(),
            highlighted: 0,
            bottom_inset: 0.0,
        };
        let size = Size::new(160, 88);
        let bounds = iced::Rectangle::with_size(Size::new(160.0, 88.0));
        iced::advanced::Renderer::reset(&mut renderer, bounds);
        for layer in input.draw(
            &Default::default(),
            &renderer,
            &Theme::Dark,
            bounds,
            mouse::Cursor::Unavailable,
        ) {
            renderer.draw_geometry(layer);
        }
        let rgba = renderer.screenshot(size, 1.0, Color::WHITE);
        // Sample only the interior. A border around a solid fill used to
        // be all that was visible on some OpenGL drivers.
        for (x, y) in [(17, 17), (17, 50), (72, 50)] {
            let pixel = |x: usize, y: usize| &rgba[(y * 160 + x) * 4..][..3];
            let fill = pixel(x, y);
            let ink = (y..y + 13)
                .flat_map(|j| (x..x + 38).map(move |i| pixel(i, j)))
                .filter(|rgb| rgb.iter().zip(fill).any(|(a, b)| a.abs_diff(*b) > 32))
                .count();
            assert!(ink > 15, "no glyphs inside the box at {x}, {y}");
        }
    }

    /// The change of a length or an angle is marked, live and while a value
    /// is typed; the length and the angle themselves are not (#6424).
    #[test]
    fn a_change_box_carries_its_mark() {
        for (role, value, shown) in [
            (DynRole::Angle, "15°", "15°"),
            (DynRole::Distance, "20", "20"),
            (DynRole::AngleChange, "-15°", "Δ -15°"),
            (DynRole::LengthChange, "+2.", "Δ +2."),
        ] {
            let b = DynBox {
                label: role.label().to_string(),
                value: value.into(),
                active: true,
                locked: false,
                role,
                center: None,
            };
            assert_eq!(DynInputCanvas::box_content(&b), shown);
        }
    }

    /// The width and the height stand on the sides they measure, so their boxes
    /// hold the number alone, live and while a value is typed.
    #[test]
    fn a_width_or_height_box_shows_the_number_alone() {
        for (role, value) in [(DynRole::Width, "40"), (DynRole::Height, "2.")] {
            let b = DynBox {
                label: role.label().to_string(),
                value: value.into(),
                active: true,
                locked: false,
                role,
                center: None,
            };
            assert_eq!(DynInputCanvas::box_content(&b), value);
        }
    }

    /// The change of an angle and of a length are both plain numbers, one of
    /// the two in focus at a time: only the length's stands at the crosshairs.
    #[test]
    fn an_angle_change_shows_at_the_arc_and_a_length_change_at_the_crosshairs() {
        use canvas::Program;
        use iced::advanced::graphics::geometry::Renderer as _;
        use iced::advanced::renderer::Headless;

        let _guard = crate::ui::headless_ui_lock();
        let backend = std::env::var("ICED_TEST_BACKEND").ok();
        let mut renderer = iced::futures::executor::block_on(iced::Renderer::new(
            Default::default(),
            backend.as_deref(),
        ))
        .expect("headless renderer");
        let fill = Theme::Dark.palette().primary.weak.color.into_rgba8();
        let cursor = Point::new(160.0, 60.0);
        // How much of the box in focus, the last of `roles`, is beside the
        // crosshairs, and how much of it anywhere.
        for (guide, roles, at_crosshairs) in [
            (DynGuide::PolarDim, &[DynRole::Distance, DynRole::LengthChange][..], true),
            (DynGuide::PolarDim, &[DynRole::Angle, DynRole::AngleChange][..], false),
            (DynGuide::PolarDim, &[DynRole::AngleChange][..], false),
            (DynGuide::ArcDim, &[DynRole::Angle, DynRole::AngleChange][..], false),
        ] {
            let boxes = roles.iter().enumerate().map(|(n, role)| DynBox {
                label: String::new(),
                value: "0".into(),
                active: n + 1 == roles.len(),
                locked: false,
                role: *role,
                center: None,
            });
            let input = DynInputCanvas {
                outline_text: true,
                cursor_screen: cursor,
                guide_end: None,
                base_screen: Some(Point::new(80.0, 260.0)),
                ref_screen: None,
                label_screen: None,
                guide,
                boxes: boxes.collect(),
                prompt: String::new(),
                tracking_hint: None,
                inline_completion: None,
                suggestions: Vec::new(),
                highlighted: 0,
                bottom_inset: 0.0,
            };
            let bounds = iced::Rectangle::with_size(Size::new(400.0, 300.0));
            iced::advanced::Renderer::reset(&mut renderer, bounds);
            for layer in input.draw(
                &Default::default(),
                &renderer,
                &Theme::Dark,
                bounds,
                mouse::Cursor::Unavailable,
            ) {
                renderer.draw_geometry(layer);
            }
            let rgba = renderer.screenshot(Size::new(400, 300), 1.0, Color::WHITE);
            let focus: Vec<Point> = (0..400 * 300)
                .filter(|n| rgba[n * 4..][..3] == fill[..3])
                .map(|n| Point::new((n % 400) as f32, (n / 400) as f32))
                .collect();
            assert!(focus.len() > 60, "{roles:?}: the box in focus is drawn");
            let near = focus.iter().filter(|p| p.distance(cursor) < 45.0).count();
            assert_eq!(near > 0, at_crosshairs, "{guide:?} {roles:?}: {near} pixels");
        }
    }

    #[test]
    fn a_rectangle_guide_strokes_nothing_over_its_rubber_band() {
        let (base, corner, cursor) = (
            Point::new(10.0, 10.0),
            Point::new(60.0, 10.0),
            Point::new(60.0, 40.0),
        );
        assert_eq!(
            DynInputCanvas::axis_legs(DynGuide::AxisDelta, base, corner, cursor),
            Some([base, corner, cursor])
        );
        assert_eq!(
            DynInputCanvas::axis_legs(DynGuide::RectSides, base, corner, cursor),
            None
        );
    }
}

mod clip_tests {
    // Shared eye-plane projection shared by grid_segments and draw_axes (#46).
    // Behind-eye points must project to None, never to a mirrored finite point.
    #[test]
    fn project_point_rejects_behind_eye() {
        use glam::camera::rh::proj::directx;
        let eye = glam::DVec3::new(0.0, 0.0, 500.0);
        let view_rot: glam::Mat4 =
            directx::perspective(60_f32.to_radians(), 800.0 / 600.0, 0.5, 5000.0);
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        assert!(
            project_point(view_rot, eye, bounds, glam::DVec3::new(0.0, 0.0, 600.0)).is_none(),
            "behind-eye must be rejected"
        );
        assert!(
            project_point(view_rot, eye, bounds, glam::DVec3::new(0.0, 0.0, 400.0)).is_some(),
            "in-front must project"
        );
    }

    fn axes_cam() -> (glam::Mat4, glam::DVec3) {
        use glam::camera::rh::proj::directx;
        let eye = glam::DVec3::new(0.0, 0.0, 500.0);
        let view_rot: glam::Mat4 =
            directx::perspective(60_f32.to_radians(), 800.0 / 600.0, 0.5, 5000.0);
        (view_rot, eye)
    }

    /// draw_axes-level contract without a renderer: all three axes present up
    /// front, each clipped inside the frame.
    #[test]
    fn axes_segments_draws_three_when_in_front() {
        let (view_rot, eye) = axes_cam();
        let segs = super::axes_segments(
            view_rot,
            eye,
            b(),
            100.0,
            glam::DVec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
        );
        assert_eq!(segs.len(), 3, "all three axes must survive");
        for (a, c) in &segs {
            for p in [a, c] {
                assert!(
                    p.x >= -16.0 && p.x <= 816.0 && p.y >= -16.0 && p.y <= 616.0,
                    "segment must be frame-clipped, got ({}, {})",
                    p.x,
                    p.y
                );
            }
        }
    }

    /// Straddling axis (origin in front, far tip behind the eye) is skipped
    /// whole — screen-space clipping of a wrapped segment would be garbage.
    #[test]
    fn axes_segments_skips_straddling_axis() {
        let (view_rot, eye) = axes_cam();
        // Origin 100 in front; Z extent 200 puts the +Z tip 100 behind.
        let segs = super::axes_segments(
            view_rot,
            eye,
            b(),
            200.0,
            glam::DVec3::new(0.0, 0.0, 400.0),
            (Vec3::X, Vec3::Y, Vec3::Z),
        );
        assert_eq!(segs.len(), 2, "straddling Z axis must be skipped, X/Y kept");
    }

    /// Fully behind-eye origin draws nothing at all.
    #[test]
    fn axes_segments_empty_when_behind_eye() {
        let (view_rot, eye) = axes_cam();
        let segs = super::axes_segments(
            view_rot,
            eye,
            b(),
            100.0,
            glam::DVec3::new(0.0, 0.0, 600.0),
            (Vec3::X, Vec3::Y, Vec3::Z),
        );
        assert!(segs.is_empty(), "nothing projectable, nothing drawn");
    }

    /// Legacy canvas placement: a pane origin offset shifts every segment by
    /// exactly that offset (pins the historical draw_axes mapping).
    #[test]
    fn axes_segments_preserves_pane_offset() {
        let (view_rot, eye) = axes_cam();
        let plain = super::axes_segments(
            view_rot,
            eye,
            b(),
            100.0,
            glam::DVec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
        );
        let shifted_bounds = iced::Rectangle {
            x: 100.0,
            y: 50.0,
            width: 800.0,
            height: 600.0,
        };
        let shifted = super::axes_segments(
            view_rot,
            eye,
            shifted_bounds,
            100.0,
            glam::DVec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
        );
        assert_eq!(plain.len(), shifted.len());
        for ((a0, c0), (a1, c1)) in plain.iter().zip(shifted.iter()) {
            for (p0, p1, dx, dy) in [(a0, a1, 100.0, 50.0), (c0, c1, 100.0, 50.0)] {
                assert!(
                    (p1.x - p0.x - dx).abs() < 1e-3 && (p1.y - p0.y - dy).abs() < 1e-3,
                    "pane offset must carry through exactly"
                );
            }
        }
    }
    use super::*;

    fn b() -> iced::Rectangle {
        iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        }
    }

    /// The #406 shape: a guide from a point projected millions of pixels away,
    /// back to the cursor. Must survive, keep its direction, and come back short.
    #[test]
    fn clips_a_far_guide_to_a_drawable_length() {
        let far = Point::new(-5_000_000.0, -1_500_000.0);
        let cur = Point::new(400.0, 300.0);
        let (a, c) = clip_seg(far, cur, b()).expect("crosses the viewport");
        let len = ((c.x - a.x).powi(2) + (c.y - a.y).powi(2)).sqrt();
        assert!(len < 2000.0, "clipped guide still {len} px long");
        // Same direction as the original. Compare unit vectors, not a cross
        // product: at these magnitudes (800 x 1.5e6) an f32 cross carries ~1e2
        // of rounding, so only a scale-free check means anything.
        let unit = |dx: f32, dy: f32| {
            let l = (dx * dx + dy * dy).sqrt();
            (dx / l, dy / l)
        };
        let (ux, uy) = unit(cur.x - far.x, cur.y - far.y);
        let (vx, vy) = unit(c.x - a.x, c.y - a.y);
        assert!(
            (ux - vx).abs() < 1e-3 && (uy - vy).abs() < 1e-3,
            "clip changed the direction"
        );
        // The end inside the viewport is kept as-is.
        assert!((c.x - cur.x).abs() < 0.5 && (c.y - cur.y).abs() < 0.5);
    }

    #[test]
    fn keeps_a_fully_visible_segment_and_drops_a_missing_one() {
        let (a, c) = clip_seg(Point::new(10.0, 10.0), Point::new(700.0, 500.0), b()).unwrap();
        assert!((a.x - 10.0).abs() < 0.01 && (c.x - 700.0).abs() < 0.01);
        assert!(clip_seg(
            Point::new(-9000.0, -9000.0),
            Point::new(-8000.0, -8000.0),
            b()
        )
        .is_none());
    }
}

mod constraint_glyph_tests {
    use super::*;
    use crate::scene::parametric_constraints::{constraint_glyph_box, constraint_glyph_offsets};
    use std::sync::Arc;

    /// Build cache-shaped entries the same way
    /// `Scene::cached_glyph_placements` does: one offsets pass, then size +
    /// box per glyph. Keeps this test on the single source of truth instead
    /// of a local layout copy.
    fn entries_for(glyphs: &[(Point, [f32; 2], &str)]) -> Arc<[GlyphEntry]> {
        let offsets = constraint_glyph_offsets(glyphs);
        Arc::from(
            glyphs
                .iter()
                .zip(offsets)
                .enumerate()
                .map(|(i, ((anchor, outward, label), tangent_dx))| {
                    let size = crate::scene::parametric_constraints::constraint_glyph_size(label);
                    let (top_left, _) = constraint_glyph_box(*anchor, *outward, label, tangent_dx);
                    GlyphEntry {
                        id: i as u32,
                        anchor: *anchor,
                        outward: *outward,
                        label: Arc::from(*label),
                        conflicting: false,
                        hover: Arc::from([]),
                        size,
                        tangent_dx,
                        top_left,
                    }
                })
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn enlarged_glyph_box_stays_clear_of_its_geometry_anchor() {
        let anchor = Point::new(100.0, 80.0);
        let (right, size) = constraint_glyph_box(anchor, [1.0, 0.0], "⊥", 0.0);
        assert_eq!(size.height, 22.0);
        assert!((right.x - anchor.x - 6.0).abs() < 1e-6);

        let (above, size) = constraint_glyph_box(anchor, [0.0, -1.0], "↔ 25.00", 0.0);
        assert!((anchor.y - (above.y + size.height) - 6.0).abs() < 1e-6);
    }

    #[test]
    fn coincident_glyphs_are_arranged_side_by_side() {
        let anchor = Point::new(100.0, 80.0);
        let entries = entries_for(&[(anchor, [0.0, -1.0], "—"), (anchor, [0.0, -1.0], "∥")]);
        let (left, left_size) = (entries[0].top_left, entries[0].size);
        let (right, right_size) = (entries[1].top_left, entries[1].size);

        assert!((left.y - right.y).abs() < 1e-6);
        assert!((right.x - (left.x + left_size.width) - 4.0).abs() < 1e-4);
        assert!((anchor.y - (left.y + right_size.height) - 6.0).abs() < 1e-6);

        let click = Point::new(
            left.x + left_size.width * 0.5,
            left.y + left_size.height * 0.5,
        );
        assert_eq!(glyph_hit_test_entries(&entries, click), Some(0));
    }
}

mod grid_key_tests {
    use super::*;

    /// Reference `GridParams` used as the baseline for key-construction tests.
    /// Mirrors a representative Model pane: identity-ish view, eye ~3.5m back,
    /// step 80 world units, WCS, no limits. Tests mutate one field at a time
    /// off this baseline to assert that `GridKey` invalidates on every input
    /// change.
    fn baseline_params() -> GridParams {
        GridParams {
            view_rot: Mat4::from_rotation_x(0.15) * Mat4::from_rotation_y(0.05),
            eye: glam::DVec3::new(4.0, 3.5, 9.0),
            bounds: iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: 1280.0,
                height: 720.0,
            },
            step_x: 80.0,
            step_y: 80.0,
            major_every: 5,
            fade: 1.0,
            origin: glam::DVec3::new(0.0, 0.0, 0.0),
            axes: (Vec3::X, Vec3::Y, Vec3::Z),
            limits: None,
        }
    }

    /// Same `Vec<GridParams>` + same bounds + same style ⇒ keys compare equal.
    #[test]
    fn grid_key_matches_identical_params() {
        let grids = vec![baseline_params(), baseline_params()];
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 720.0,
        };
        let a = GridKey::from_grids(&grids, bounds, GridStyle::default());
        let b = GridKey::from_grids(&grids, bounds, GridStyle::default());
        assert_eq!(a, b);
    }

    /// One test, one baseline. Every change of any of the inputs must produce
    /// a key that differs from the baseline. This is the entire correctness
    /// contract for cache hit/miss — if any input is ignored, the cache serves
    /// a stale grid.
    #[test]
    fn grid_key_invalidates_on_changed_fields() {
        let baseline_bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 720.0,
        };
        let baseline_grids = vec![baseline_params()];
        let baseline_key =
            GridKey::from_grids(&baseline_grids, baseline_bounds, GridStyle::default());

        // view_rot: small extra rotation
        let mut p = baseline_params();
        p.view_rot = Mat4::from_rotation_x(0.15 + 0.01) * Mat4::from_rotation_y(0.05);
        assert_ne!(
            GridKey::from_grids(&[p], baseline_bounds, GridStyle::default()),
            baseline_key,
            "view_rot change must invalidate"
        );

        // eye: shift in z
        let mut p = baseline_params();
        p.eye = glam::DVec3::new(4.0, 3.5, 9.5);
        assert_ne!(
            GridKey::from_grids(&[p], baseline_bounds, GridStyle::default()),
            baseline_key,
            "eye change must invalidate"
        );

        // step_x: zoom in
        let mut p = baseline_params();
        p.step_x = 40.0;
        assert_ne!(
            GridKey::from_grids(&[p], baseline_bounds, GridStyle::default()),
            baseline_key,
            "step_x change must invalidate"
        );

        // step_y: non-square grid resize
        let mut p = baseline_params();
        p.step_y = 40.0;
        assert_ne!(
            GridKey::from_grids(&[p], baseline_bounds, GridStyle::default()),
            baseline_key,
            "step_y change must invalidate"
        );

        // fade: minor lines fading while zooming
        let mut p = baseline_params();
        p.fade = 0.5;
        assert_ne!(
            GridKey::from_grids(&[p], baseline_bounds, GridStyle::default()),
            baseline_key,
            "fade change must invalidate"
        );

        // major_every: major-line frequency change
        let mut p = baseline_params();
        p.major_every = 10;
        assert_ne!(
            GridKey::from_grids(&[p], baseline_bounds, GridStyle::default()),
            baseline_key,
            "major_every change must invalidate"
        );

        // origin: translate the UCS origin off-zero
        let mut p = baseline_params();
        p.origin = glam::DVec3::new(100.0, 0.0, 0.0);
        assert_ne!(
            GridKey::from_grids(&[p], baseline_bounds, GridStyle::default()),
            baseline_key,
            "origin change must invalidate"
        );

        // axes: rotate the active UCS
        let mut p = baseline_params();
        p.axes = (Vec3::Y, Vec3::X, Vec3::Z);
        assert_ne!(
            GridKey::from_grids(&[p], baseline_bounds, GridStyle::default()),
            baseline_key,
            "axes change must invalidate"
        );

        // limits: switch from None to Some
        let mut p = baseline_params();
        p.limits = Some((glam::DVec2::new(0.0, 0.0), glam::DVec2::new(100.0, 100.0)));
        assert_ne!(
            GridKey::from_grids(&[p], baseline_bounds, GridStyle::default()),
            baseline_key,
            "limits change must invalidate"
        );

        // bounds: same baseline GridParams but a different overlay bounds
        let other_bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height: 720.0,
        };
        assert_ne!(
            GridKey::from_grids(&baseline_grids, other_bounds, GridStyle::default()),
            baseline_key,
            "bounds change must invalidate"
        );

        // style opacity: change opacity
        let style = GridStyle {
            opacity: 50,
            ..GridStyle::default()
        };
        assert_ne!(
            GridKey::from_grids(&baseline_grids, baseline_bounds, style),
            baseline_key,
            "style opacity change must invalidate"
        );

        // style bg_luminance: change luminance (dark to light)
        let style = GridStyle {
            bg_luminance: 0.9,
            ..GridStyle::default()
        };
        assert_ne!(
            GridKey::from_grids(&baseline_grids, baseline_bounds, style),
            baseline_key,
            "style bg_luminance change must invalidate"
        );
    }

    /// In a 2-pane tiled layout, changing the second pane's params (with pane 1
    /// unchanged) must produce a different key — the cache cannot share geometry
    /// when any pane is dirty.
    #[test]
    fn grid_key_invalidates_when_any_pane_changes() {
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 720.0,
        };
        let pane1 = baseline_params();
        let pane2 = baseline_params();
        let both = vec![pane1, pane2];
        let baseline = GridKey::from_grids(&both, bounds, GridStyle::default());

        let mut pane2_changed = pane2;
        pane2_changed.step_x = 160.0;
        let dirty = vec![pane1, pane2_changed];
        assert_ne!(
            GridKey::from_grids(&dirty, bounds, GridStyle::default()),
            baseline,
            "second pane change must invalidate"
        );
    }

    /// Adaptive steps grow from the GRIDUNIT base (the old hardcoded 1.0 base
    /// ignored the DSettings grid spacing). Fixed mode returns the base verbatim.
    #[test]
    fn grid_steps_follow_base_and_adaptive_flag() {
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height: 720.0,
        };
        // Far zoom: 10-unit base must scale up to stay readable.
        let (sx, sy) = compute_grid_steps(10.0, 10.0, 5000.0, 0.6, bounds, true);
        assert!(sx >= 10.0 && sy >= 10.0);
        assert_eq!((sx, sy), (sx.max(10.0), sy.max(10.0)));
        // Non-uniform bases stay non-uniform.
        let (nx, ny) = compute_grid_steps(10.0, 2.0, 5000.0, 0.6, bounds, true);
        assert!(nx >= 10.0 && ny >= 2.0);
        // Fixed mode returns exactly what was typed.
        assert_eq!(
            compute_grid_steps(7.5, 2.5, 5000.0, 0.6, bounds, false),
            (7.5, 2.5)
        );
        // Degenerate input sanitizes to 1.0 instead of emptying the grid.
        assert_eq!(
            compute_grid_steps(0.0, -3.0, 5000.0, 0.6, bounds, false),
            (1.0, 1.0)
        );
    }

    /// Overflow fallback keeps each axis on its own base: an extreme zoom-out
    /// that pushes the 5x growth past 1e9 must return (bx, by), never (bx, bx).
    #[test]
    fn grid_steps_overflow_falls_back_per_axis() {
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height: 720.0,
        };
        assert_eq!(
            compute_grid_steps(10.0, 2.0, 1e15, 0.6, bounds, true),
            (10.0, 2.0)
        );
    }

    /// Non-uniform steps still produce grid geometry on both families.
    #[test]
    fn grid_segments_support_non_square_spacing() {
        // Top-down orthographic-ish view over the origin: deterministic lines.
        let view_rot = glam::camera::rh::proj::directx::orthographic(
            -400.0, 400.0, -300.0, 300.0, 0.1, 2000.0,
        ) * glam::camera::rh::view::look_at_mat4(
            Vec3::new(0.0, 0.0, 500.0),
            Vec3::ZERO,
            Vec3::Y,
        );
        let eye = glam::DVec3::new(0.0, 0.0, 500.0);
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let g = grid_segments(
            view_rot,
            eye,
            bounds,
            10.0,
            2.0,
            5,
            glam::DVec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        );
        assert!(!g.segments.is_empty(), "grid lines expected");
    }

    /// Zooming out, the minor lines are gone when the spacing changes, and no
    /// line is at half opacity for long: full well before the next change.
    #[test]
    fn minor_lines_fade_out_before_the_spacing_changes() {
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1600.0,
            height: 900.0,
        };
        let at = |distance: f32| {
            let steps = compute_grid_steps(10.0, 10.0, distance, 0.6, bounds, true);
            (steps.0, grid_fade(steps, distance, 0.6, bounds, true))
        };
        let (mut distance, mut last) = (500.0_f32, at(500.0));
        let mut changes = 0;
        while distance < 500_000.0 {
            distance *= 1.002;
            let now = at(distance);
            if now.0 > last.0 {
                changes += 1;
                assert!(last.1 < 0.01, "minor lines still at {} when they go", last.1);
                assert_eq!(now.1, 1.0, "the new minor lines start at full opacity");
            } else {
                assert!(now.1 <= last.1 && last.1 - now.1 < 0.02, "a jump in the fade");
            }
            last = now;
        }
        assert!(changes >= 3);
        // A fixed spacing never fades.
        assert_eq!(grid_fade((10.0, 10.0), 1e6, 0.6, bounds, false), 1.0);
    }

    /// Every-Nth line lands in `major_segments`, the rest in `segments`.
    #[test]
    fn grid_segments_partition_major_lines() {
        // Top-down orthographic-ish view over the origin: deterministic lines.
        let view_rot = glam::camera::rh::proj::directx::orthographic(
            -400.0, 400.0, -300.0, 300.0, 0.1, 2000.0,
        ) * glam::camera::rh::view::look_at_mat4(
            Vec3::new(0.0, 0.0, 500.0),
            Vec3::ZERO,
            Vec3::Y,
        );
        let eye = glam::DVec3::new(0.0, 0.0, 500.0);
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let g = grid_segments(
            view_rot,
            eye,
            bounds,
            10.0,
            10.0,
            5,
            glam::DVec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        );
        assert!(!g.segments.is_empty(), "minor lines expected");
        assert!(!g.major_segments.is_empty(), "major lines expected");
        // major_every = 1 disables the split: everything is minor.
        let flat = grid_segments(
            view_rot,
            eye,
            bounds,
            10.0,
            10.0,
            1,
            glam::DVec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        );
        assert!(flat.major_segments.is_empty());
        assert!(!flat.segments.is_empty());
    }
}

mod grid_segments_tests {
    use super::*;

    /// Top view: X maps 1:1 to pixels (800 px over 800 world units) and Y
    /// likewise (600 px over 600 units), so screen = (x + 400, 300 - y).
    fn top_view() -> (Mat4, glam::DVec3, iced::Rectangle) {
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let view = glam::camera::rh::proj::directx::orthographic(
            -400.0, 400.0, -300.0, 300.0, 0.1, 2000.0,
        ) * glam::camera::rh::view::look_at_mat4(
            Vec3::new(0.0, 0.0, 500.0),
            Vec3::ZERO,
            Vec3::Y,
        );
        (view, glam::DVec3::new(0.0, 0.0, 500.0), bounds)
    }

    fn projection(step_x: f32, step_y: f32, major_every: u32) -> GridProjection {
        let (view, eye, bounds) = top_view();
        GridProjection::new(
            view,
            eye,
            bounds,
            step_x,
            step_y,
            major_every,
            glam::DVec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
        )
    }

    #[test]
    fn projection_and_unprojection_round_trip_on_the_grid_plane() {
        let grid = projection(10.0, 10.0, 5);
        let world = glam::DVec3::new(10.0, -20.0, 0.0);
        let screen = grid.project(world).expect("front point");
        assert!((screen.x - 410.0).abs() < 1e-3, "{screen:?}");
        assert!((screen.y - 320.0).abs() < 1e-3, "{screen:?}");
        let (back, pixel, clip) = grid.unproject(screen.x, screen.y).expect("plane hit");
        assert!((back - world).length() < 1e-3, "{back:?}");
        assert!((pixel.x - screen.x).abs() < 1e-3 && (pixel.y - screen.y).abs() < 1e-3);
        assert!(clip.w > 0.0);
    }

    #[test]
    fn project_rejects_points_behind_a_perspective_eye() {
        let bounds = iced::Rectangle::with_size(iced::Size::new(800.0, 600.0));
        let view = glam::camera::rh::proj::directx::perspective(
            45.0_f32.to_radians(),
            4.0 / 3.0,
            0.1,
            2000.0,
        );
        let grid = GridProjection::new(
            view,
            glam::DVec3::ZERO,
            bounds,
            10.0,
            10.0,
            5,
            glam::DVec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
        );
        assert!(grid.project(glam::DVec3::new(0.0, 0.0, -100.0)).is_some());
        assert!(grid.project(glam::DVec3::new(0.0, 0.0, 100.0)).is_none());
    }

    #[test]
    fn samples_cover_the_viewport_from_the_grid_plane() {
        let grid = projection(10.0, 10.0, 5);
        let samples = grid.sample_grid_plane();
        assert_eq!(samples.len(), 25, "5x5 interior samples");
        for (screen, world, pixel) in &samples {
            assert_eq!(world.z, 0.0);
            assert!(
                (pixel.x - screen.x).abs() < 1e-2 && (pixel.y - screen.y).abs() < 1e-2,
                "{pixel:?} vs {screen:?}"
            );
            let reprojected = grid.project(*world).expect("sample world point projects");
            assert!((reprojected.x - pixel.x).abs() < 1e-2);
        }
    }

    #[test]
    fn grid_gaps_measure_the_step_of_each_family() {
        let grid = projection(10.0, 2.0, 5);
        let world = glam::DVec3::new(5.0, 5.0, 0.0);
        let pixel = grid.project(world).expect("front point");
        let (gap1, gap2) = grid.grid_gaps(pixel, world).expect("finite gaps");
        assert!((gap1 - 10.0).abs() < 1e-3, "family 0 gap {gap1}");
        assert!((gap2 - 2.0).abs() < 1e-3, "family 1 gap {gap2}");
    }

    #[test]
    fn axis_and_line_ranges_follow_the_extent_and_anchor() {
        let grid = projection(10.0, 10.0, 5);
        let hits = [
            glam::DVec3::new(10.0, -20.0, 0.0),
            glam::DVec3::new(-5.0, 30.0, 0.0),
        ];
        assert_eq!(grid.axis_range(&hits, Vec3::X), Some((-5.0, 10.0)));
        assert_eq!(grid.axis_range(&hits, Vec3::Y), Some((-20.0, 30.0)));
        assert_eq!(grid.line_range(-5.0, 35.0, 1.0, 10.0), (-1, 4));
    }

    #[test]
    fn project_line_spans_the_viewport_for_both_families() {
        let grid = projection(10.0, 10.0, 5);
        // Family 0 at value 0 is the world Y axis: screen x = 400, y = 0..600.
        let (a, b) = grid.project_line(0, 0.0).expect("line crosses viewport");
        assert!((a.x - 400.0).abs() < 1e-2 && (b.x - 400.0).abs() < 1e-2);
        assert!(a.y.min(b.y) <= 1e-2 && a.y.max(b.y) >= 600.0 - 1e-2);
        // Family 1 at value 0 is the world X axis: screen y = 300, x = 0..800.
        let (a, b) = grid.project_line(1, 0.0).expect("line crosses viewport");
        assert!((a.y - 300.0).abs() < 1e-2 && (b.y - 300.0).abs() < 1e-2);
        assert!(a.x.min(b.x) <= 1e-2 && a.x.max(b.x) >= 800.0 - 1e-2);
    }

    #[test]
    fn trim_line_keeps_a_fully_visible_line() {
        let grid = projection(10.0, 10.0, 5);
        let mut out = Vec::new();
        grid.trim_line(
            0,
            glam::Vec2::new(400.0, 0.0),
            glam::Vec2::new(400.0, 600.0),
            &mut out,
        );
        assert_eq!(out.len(), 1, "a visible line stays one segment");
        let (a, b) = out[0];
        assert!((a.x - 400.0).abs() < 1e-2 && (b.x - 400.0).abs() < 1e-2);
        assert!(a.y.min(b.y) <= 1e-2 && a.y.max(b.y) >= 600.0 - 1e-2);
    }

    /// A parallel view, looking down or orbited, spaces the lines of a family
    /// evenly: every point of a line gives the answer its middle gives, which
    /// is the only one `trim_line` asks for.
    #[test]
    fn a_parallel_view_shows_a_grid_line_whole_or_not_at_all() {
        let (_, _, bounds) = top_view();
        let proj = glam::camera::rh::proj::directx::orthographic(
            -400.0, 400.0, -300.0, 300.0, 0.1, 5000.0,
        );
        let (mut shown, mut hidden) = (0, 0);
        for from in [
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.5, -0.8, 0.6),
            Vec3::new(0.9, 0.3, 0.25),
            Vec3::new(0.1, -1.0, 0.12),
        ] {
            let eye = from.normalize() * 1000.0;
            let up = if from.x == 0.0 { Vec3::Y } else { Vec3::Z };
            // Relative to the eye, as the camera's own matrix is.
            let view = proj * glam::camera::rh::view::look_at_mat4(Vec3::ZERO, -eye, up);
            let grid = GridProjection::new(
                view,
                eye.as_dvec3(),
                bounds,
                20.0,
                20.0,
                5,
                glam::DVec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
            );
            assert_eq!(grid.row_w_norm, 0.0, "a parallel view has no vanishing point");
            for (family, value) in [(0, 0.0), (0, 60.0), (1, 0.0), (1, -40.0)] {
                let Some((p0, p1)) = grid.project_line(family, value) else {
                    continue;
                };
                let visible = |t: f32| {
                    let at = p0.lerp(p1, t);
                    let (world, p, clip) = grid.unproject(at.x, at.y).expect("on the plane");
                    grid.grid_gap(p, clip, world, family)
                        .is_some_and(|gap| gap >= MIN_HORIZON_GRID_PX)
                };
                let middle = visible(0.5);
                for i in 0..=16 {
                    assert_eq!(visible(i as f32 / 16.0), middle, "{from} {family} {i}");
                }
                let mut out = Vec::new();
                grid.trim_line(family, p0, p1, &mut out);
                if middle {
                    shown += 1;
                    let point = |p: glam::Vec2| Point::new(p.x + bounds.x, p.y + bounds.y);
                    assert_eq!(out, vec![(point(p0), point(p1))]);
                } else {
                    hidden += 1;
                    assert!(out.is_empty());
                }
            }
        }
        assert!(shown > 4 && hidden > 0, "{shown} shown, {hidden} hidden");
    }

    #[test]
    fn clip_world_line_stops_at_the_limits_rectangle() {
        let grid = projection(10.0, 10.0, 5);
        let min = glam::DVec2::new(-20.0, -15.0);
        let max = glam::DVec2::new(20.0, 15.0);
        let (a, b) = grid
            .clip_world_line(0, 0.0, min, max)
            .expect("line inside limits");
        // World x = 0 -> screen x = 400; world y = -15..15 -> screen y = 315..285.
        assert!((a.x - 400.0).abs() < 1e-2 && (b.x - 400.0).abs() < 1e-2);
        assert!((a.y.min(b.y) - 285.0).abs() < 1e-2);
        assert!((a.y.max(b.y) - 315.0).abs() < 1e-2);
        assert!(
            grid.clip_world_line(0, 100.0, min, max).is_none(),
            "a line outside the rectangle is clipped away"
        );
    }

    #[test]
    fn is_major_follows_major_every() {
        let grid = projection(10.0, 10.0, 5);
        assert!(grid.is_major(0) && grid.is_major(5) && grid.is_major(-5));
        assert!(!grid.is_major(1) && !grid.is_major(4));
        let flat = projection(10.0, 10.0, 1);
        assert!(!flat.is_major(0), "major_every < 2 disables majors");
    }

    #[test]
    fn grid_segments_is_empty_for_degenerate_input() {
        let (view, eye, _) = top_view();
        let zero = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 600.0,
        };
        let axes = (Vec3::X, Vec3::Y, Vec3::Z);
        let empty = grid_segments(
            view,
            eye,
            zero,
            10.0,
            10.0,
            5,
            glam::DVec3::ZERO,
            axes,
            None,
        );
        assert!(empty.segments.is_empty() && empty.major_segments.is_empty());
        let bounds = iced::Rectangle::with_size(iced::Size::new(800.0, 600.0));
        let nan = grid_segments(
            view,
            eye,
            bounds,
            f32::NAN,
            10.0,
            5,
            glam::DVec3::ZERO,
            axes,
            None,
        );
        assert!(nan.segments.is_empty());
    }

    #[test]
    fn grid_segments_limits_branch_stays_inside_the_rectangle() {
        let (view, eye, bounds) = top_view();
        let limits = Some((glam::DVec2::new(-20.0, -15.0), glam::DVec2::new(20.0, 15.0)));
        let g = grid_segments(
            view,
            eye,
            bounds,
            10.0,
            10.0,
            5,
            glam::DVec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            limits,
        );
        assert!(!g.segments.is_empty() || !g.major_segments.is_empty());
        for (a, b) in g.segments.iter().chain(g.major_segments.iter()) {
            for p in [a, b] {
                assert!(p.x >= 380.0 - 1e-2 && p.x <= 420.0 + 1e-2, "{p:?}");
                assert!(p.y >= 285.0 - 1e-2 && p.y <= 315.0 + 1e-2, "{p:?}");
            }
        }
        assert!(g.axis_extent > 0.0);
    }

    #[test]
    fn grid_segments_is_deterministic() {
        let (view, eye, bounds) = top_view();
        let run = || {
            grid_segments(
                view,
                eye,
                bounds,
                10.0,
                5.0,
                5,
                glam::DVec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
            )
        };
        let first = run();
        let second = run();
        assert_eq!(first.segments, second.segments);
        assert_eq!(first.major_segments, second.major_segments);
        assert_eq!(first.axis_extent, second.axis_extent);
    }
}

mod grid_canvas_state_tests {
    use super::*;

    fn params(step_x: f32) -> GridParams {
        GridParams {
            view_rot: Mat4::IDENTITY,
            eye: glam::DVec3::ZERO,
            bounds: iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: 640.0,
                height: 360.0,
            },
            step_x,
            step_y: 10.0,
            major_every: 5,
            fade: 1.0,
            origin: glam::DVec3::ZERO,
            axes: (Vec3::X, Vec3::Y, Vec3::Z),
            limits: None,
        }
    }

    fn clip(x: f32) -> iced::Rectangle {
        iced::Rectangle {
            x,
            y: 0.0,
            width: 320.0,
            height: 360.0,
        }
    }

    fn pane_key(params: &GridParams, clip: iced::Rectangle) -> GridKey {
        GridKey::from_grids(std::slice::from_ref(params), clip, GridStyle::default())
    }

    fn store(state: &GridCanvasState, index: usize, key: GridKey) {
        state.resize_panes(index + 1);
        state.panes.borrow_mut()[index] = Some(PaneCache::new(key));
    }

    /// Resizing follows the pane count: growing appends empty slots, shrinking
    /// drops the tail, and surviving entries stay cached under their index.
    #[test]
    fn resizing_tracks_the_pane_count_and_keeps_existing_entries() {
        let state = GridCanvasState::default();
        let first = pane_key(&params(10.0), clip(0.0));
        store(&state, 0, first.clone());
        state.resize_panes(3);
        assert_eq!(state.panes.borrow().len(), 3);
        assert!(state.panes.borrow()[0].is_some());
        assert!(state.panes.borrow()[1].is_none());
        state.resize_panes(1);
        assert_eq!(state.panes.borrow().len(), 1);
        assert!(state.pane_reuses(0, &first));
    }

    /// The point of the per-pane cache: a change in one tile must not
    /// invalidate the other tile's cached geometry.
    #[test]
    fn a_changed_pane_misses_while_the_other_pane_hits() {
        let state = GridCanvasState::default();
        let other = pane_key(&params(20.0), clip(320.0));
        store(&state, 0, pane_key(&params(10.0), clip(0.0)));
        store(&state, 1, other.clone());
        let changed = pane_key(&params(11.0), clip(0.0));
        assert!(!state.pane_reuses(0, &changed), "pane 0 changed");
        assert!(state.pane_reuses(1, &other), "pane 1 unchanged");
    }

    /// Style is part of every pane's key: a colour/opacity change repaints all.
    #[test]
    fn a_style_change_misses_the_pane() {
        let state = GridCanvasState::default();
        let p = params(10.0);
        store(&state, 0, pane_key(&p, clip(0.0)));
        let style = GridStyle {
            opacity: 50,
            ..GridStyle::default()
        };
        let styled = GridKey::from_grids(std::slice::from_ref(&p), clip(0.0), style);
        assert!(!state.pane_reuses(0, &styled));
    }

    /// The clip rect is part of the key, so a resize or tile-layout change
    /// cannot replay geometry that was clipped for a different rectangle.
    #[test]
    fn a_clip_change_misses_the_pane() {
        let state = GridCanvasState::default();
        let p = params(10.0);
        store(&state, 0, pane_key(&p, clip(0.0)));
        assert!(!state.pane_reuses(0, &pane_key(&p, clip(320.0))));
    }

    /// Pane identity is the vec index; after a layout change moves a pane to a
    /// different index, that slot must miss rather than replay stale geometry.
    #[test]
    fn reordered_panes_miss_instead_of_replaying_stale_geometry() {
        let state = GridCanvasState::default();
        let a = params(10.0);
        let b = params(20.0);
        store(&state, 0, pane_key(&a, clip(0.0)));
        store(&state, 1, pane_key(&b, clip(320.0)));
        assert!(!state.pane_reuses(0, &pane_key(&b, clip(0.0))));
        assert!(!state.pane_reuses(1, &pane_key(&a, clip(320.0))));
    }
}

mod selection_canvas_state_tests {
    use super::*;

    /// `should_reuse_layer` is the whole hit/miss decision: no stored key
    /// ⇒ miss, equal stored key ⇒ hit, changed stored key ⇒ miss.
    #[test]
    fn should_reuse_layer_decides_on_key_equality() {
        let bounds = iced::Rectangle::with_size(Size::new(1280.0, 720.0));
        let palette = *Theme::Dark.palette();
        let key = TrackingMarksLayerKey {
            bounds,
            palette,
            ost_points: vec![OstTrackPoint {
                screen: Point::new(10.0, 20.0),
                temporary: false,
                evicted: false,
            }],
        };
        assert!(!should_reuse_layer(None::<&TrackingMarksLayerKey>, &key));
        assert!(should_reuse_layer(Some(&key), &key));
        let moved = TrackingMarksLayerKey {
            ost_points: vec![OstTrackPoint {
                screen: Point::new(11.0, 20.0),
                temporary: false,
                evicted: false,
            }],
            ..key.clone()
        };
        assert!(!should_reuse_layer(Some(&key), &moved));
    }

    fn glyph_entry(id: u32, label: &str, x: f32) -> GlyphEntry {
        GlyphEntry {
            id,
            anchor: Point::new(x, 30.0),
            outward: [1.0, 0.0],
            label: Arc::from(label),
            conflicting: false,
            hover: Arc::from(vec![Point::new(x, 30.0)]),
            size: Size::new(28.0, 22.0),
            tangent_dx: 14.0,
            top_left: Point::new(x - 14.0, 19.0),
        }
    }

    /// The glyph layer's key must reuse across equal-but-separately-allocated
    /// memoised slices (the view rebuilds its Arcs on edits that leave every
    /// glyph in place) and invalidate whenever any key input changes.
    #[test]
    fn glyph_layer_key_reuses_equal_entries_and_invalidates_on_changes() {
        let bounds = iced::Rectangle::with_size(Size::new(800.0, 600.0));
        let palette = *Theme::Dark.palette();
        let selected = Arc::from(vec![true, false]);
        let glyphs = Arc::from(vec![glyph_entry(1, "H", 10.0), glyph_entry(2, "=", 40.0)]);
        let key = GlyphLayerKey::new(bounds, &glyphs, &selected, palette);

        // Separate Arc allocations with identical contents ⇒ reuse.
        let glyphs2 = Arc::from(vec![glyph_entry(1, "H", 10.0), glyph_entry(2, "=", 40.0)]);
        let selected2 = Arc::from(vec![true, false]);
        assert!(!Arc::ptr_eq(&glyphs, &glyphs2));
        assert_eq!(
            key,
            GlyphLayerKey::new(bounds, &glyphs2, &selected2, palette)
        );

        // Changed label ⇒ rebuild.
        let relabelled = Arc::from(vec![glyph_entry(1, "V", 10.0), glyph_entry(2, "=", 40.0)]);
        assert_ne!(
            key,
            GlyphLayerKey::new(bounds, &relabelled, &selected, palette)
        );

        // Flipped selection ring ⇒ rebuild.
        let flipped = Arc::from(vec![false, true]);
        assert_ne!(key, GlyphLayerKey::new(bounds, &glyphs, &flipped, palette));

        // Theme change ⇒ rebuild (the palette feeds pill colors).
        assert_ne!(
            key,
            GlyphLayerKey::new(bounds, &glyphs, &selected, *Theme::Light.palette())
        );

        // Widget resize ⇒ rebuild (clip bounds changed).
        let resized = iced::Rectangle::with_size(Size::new(640.0, 480.0));
        assert_ne!(
            key,
            GlyphLayerKey::new(resized, &glyphs, &selected, palette)
        );

        // A NaN anchor must not pin the layer to a permanent miss: bit-equal
        // entries compare equal even though the float itself never does.
        let nan_a = Arc::from(vec![glyph_entry(9, "F", f32::NAN)]);
        let nan_b = Arc::from(vec![glyph_entry(9, "F", f32::NAN)]);
        let nan_selected = Arc::from(vec![true]);
        assert_eq!(
            GlyphLayerKey::new(bounds, &nan_a, &nan_selected, palette),
            GlyphLayerKey::new(bounds, &nan_b, &nan_selected, palette),
        );
    }

    /// The grips layer key must invalidate when a marker's interaction flag
    /// flips — the hover fill is baked into the cached geometry.
    #[test]
    fn grip_layer_key_invalidates_on_hover_flip() {
        let make_key = |hovered: bool| GripLayerKey {
            bounds: iced::Rectangle::with_size(Size::new(1024.0, 768.0)),
            palette: *Theme::Dark.palette(),
            grips: vec![GripMarker {
                pos: Point::new(12.0, 34.0),
                shape: GripShape::Square,
                is_hot: false,
                is_hovered: hovered,
                dir: None,
                is_plugin: false,
                is_authoring: false,
                is_dynamic: false,
                is_filled: false,
            }],
            control_polygons: Vec::new(),
            grip_rubber: None,
            group_boxes: Vec::new(),
            grip_clip: None,
            selection_visual: SelectionVisualOptions::default(),
            authoring_style: AuthoringStyleKey {
                action: Color::WHITE,
                parameter: Color::WHITE,
                grip: Color::WHITE,
                grip_size: 5.0,
                text_size: 12.0,
                font: String::new(),
                horizontal: true,
            },
            feedback_clip: iced::Rectangle::default(),
            feedback_dependencies: Vec::new(),
            feedback_markers: Vec::new(),
        };
        assert_eq!(make_key(false), make_key(false));
        assert_ne!(make_key(false), make_key(true));
    }

    /// The tracking-marks layer must rebuild when a new OST point lands.
    #[test]
    fn tracking_marks_layer_key_invalidates_on_new_point() {
        let bounds = iced::Rectangle::with_size(Size::new(800.0, 600.0));
        let palette = *Theme::Dark.palette();
        let key = TrackingMarksLayerKey {
            bounds,
            palette,
            ost_points: vec![OstTrackPoint {
                screen: Point::new(5.0, 5.0),
                temporary: false,
                evicted: false,
            }],
        };
        let mut grown = key.clone();
        grown.ost_points.push(OstTrackPoint {
            screen: Point::new(6.0, 6.0),
            temporary: false,
            evicted: false,
        });
        assert_ne!(key, grown);
    }
}

mod selection_visual_color_tests {
    use super::*;

    #[test]
    fn alignment_tag_keeps_the_measured_proportions() {
        let h = 5.0;
        let corners = alignment_tag_points(Point::new(100.0, 100.0), h);
        let width = corners[1].x - corners[0].x;
        let height = corners[3].y - corners[0].y;
        assert!(
            (width / height - 0.69).abs() < 1e-6,
            "0.69 wide per unit tall"
        );
        assert!(
            ((corners[2].y - corners[0].y) / height - 0.62).abs() < 1e-6,
            "the straight sides end 62% of the way down"
        );
        assert_eq!(corners[0].y, corners[1].y, "flat top");
        assert_eq!(corners[2].y, corners[4].y, "the shoulders share one line");
        assert!(
            (corners[3].x - 100.0).abs() < 1e-6,
            "the point sits on the axis"
        );
        assert!(corners[3].y > corners[2].y, "the tag points down");
    }

    #[test]
    fn alignment_grip_is_a_filled_cyan_tag() {
        let tag = GripMarker {
            pos: Point::ORIGIN,
            shape: GripShape::Alignment,
            is_hot: false,
            is_hovered: false,
            dir: None,
            is_plugin: false,
            is_authoring: false,
            is_dynamic: false,
            is_filled: false,
        };
        let square = GripMarker {
            shape: GripShape::Square,
            ..tag.clone()
        };
        let palette = Theme::Dark.palette();
        let visual = SelectionVisualOptions {
            grip_color: 1,
            ..SelectionVisualOptions::default()
        };
        assert_eq!(
            idle_grip_color(&tag, palette, &visual),
            Color::from_rgb8(0, 191, 255),
            "the alignment tag keeps its own cyan against a custom grip colour"
        );
        assert_eq!(
            idle_grip_color(&square, palette, &visual),
            Color::from_rgb8(255, 0, 0)
        );
        assert!(paints_filled(&tag), "the tag paints solid, not hollow");
        assert!(!paints_filled(&square));
    }

    #[test]
    fn idle_plugin_square_matches_native_custom_color_and_square_paint() {
        let native = GripMarker {
            pos: Point::ORIGIN,
            shape: GripShape::Square,
            is_hot: false,
            is_hovered: false,
            dir: None,
            is_plugin: false,
            is_authoring: false,
            is_dynamic: false,
            is_filled: false,
        };
        let plugin = GripMarker {
            is_plugin: true,
            ..native.clone()
        };
        let palette = Theme::Dark.palette();
        let mut visual = SelectionVisualOptions::default();
        assert_eq!(
            idle_grip_color(&plugin, palette, &visual),
            idle_grip_color(&native, palette, &visual),
            "the default theme path is shared too"
        );

        visual.grip_color = 1;
        let native_color = idle_grip_color(&native, palette, &visual);
        let plugin_color = idle_grip_color(&plugin, palette, &visual);
        assert_eq!(plugin_color, native_color);
        assert_eq!(plugin_color, Color::from_rgb8(255, 0, 0));
        assert_ne!(plugin_color, palette.success.base.color);
        assert_eq!(plugin.shape, native.shape);
        assert_eq!(plugin.is_filled, native.is_filled);
        // Both markers therefore take the same square path and translucent
        // background fill + colored stroke branch in `draw_grip_marker`.
    }

    #[test]
    fn default_selection_colors_match_theme_palette() {
        let visual = SelectionVisualOptions::default();
        let dark_canvas = [0.0, 0.0, 0.0, 1.0];

        // Dark theme uses authentic classic CAD green and blue
        let dark_crossing = resolve_selection_base_color(true, &Theme::Dark, &visual, dark_canvas);
        let dark_window = resolve_selection_base_color(false, &Theme::Dark, &visual, dark_canvas);
        assert_eq!(dark_crossing, DEFAULT_CROSSING_COLOR);
        assert_eq!(dark_window, DEFAULT_WINDOW_COLOR);

        // Oxocarbon uses curated vibrant cyan and green
        let (oxo_crossing, oxo_window) = theme_selection_colors(&Theme::Oxocarbon);
        assert_eq!(oxo_crossing, Color::from_rgb(0.26, 0.75, 0.40));
        assert_eq!(oxo_window, Color::from_rgb(0.20, 0.69, 1.00));

        // Dracula uses iconic neon green and cyan
        let (drac_crossing, drac_window) = theme_selection_colors(&Theme::Dracula);
        assert_eq!(drac_crossing, Color::from_rgb(0.31, 0.98, 0.48));
        assert_eq!(drac_window, Color::from_rgb(0.54, 0.91, 0.99));

        // Nord uses aurora green and frost cyan
        let (nord_crossing, nord_window) = theme_selection_colors(&Theme::Nord);
        assert_eq!(nord_crossing, Color::from_rgb(0.64, 0.75, 0.55));
        assert_eq!(nord_window, Color::from_rgb(0.53, 0.75, 0.82));

        // Gruvbox Dark uses bright green and aqua
        let (gruv_crossing, gruv_window) = theme_selection_colors(&Theme::GruvboxDark);
        assert_eq!(gruv_crossing, Color::from_rgb(0.72, 0.73, 0.15));
        assert_eq!(gruv_window, Color::from_rgb(0.51, 0.65, 0.60));

        // All 22 themes must provide non-zero, full-alpha colors
        for theme in Theme::ALL {
            let (c, w) = theme_selection_colors(theme);
            assert_eq!(c.a, 1.0, "Theme {:?} crossing alpha should be 1.0", theme);
            assert_eq!(w.a, 1.0, "Theme {:?} window alpha should be 1.0", theme);
            assert!(
                c.g > 0.0,
                "Theme {:?} crossing should have green component",
                theme
            );
            assert!(
                w.b > 0.0 || w.g > 0.0,
                "Theme {:?} window should have blue/cyan component",
                theme
            );
        }
    }

    #[test]
    fn custom_aci_selection_colors_override_defaults() {
        let visual = SelectionVisualOptions {
            crossing_color: 1, // Red
            window_color: 5, // Blue
            ..SelectionVisualOptions::default()
        };
        let dark_canvas = [0.0, 0.0, 0.0, 1.0];
        let light_canvas = [1.0, 1.0, 1.0, 1.0];

        for theme in Theme::ALL {
            let crossing_dark = resolve_selection_base_color(true, theme, &visual, dark_canvas);
            let window_dark = resolve_selection_base_color(false, theme, &visual, dark_canvas);
            assert_eq!(crossing_dark, Color::from_rgb8(255, 0, 0));
            assert_eq!(window_dark, Color::from_rgb8(0, 0, 255));

            let crossing_light = resolve_selection_base_color(true, theme, &visual, light_canvas);
            let window_light = resolve_selection_base_color(false, theme, &visual, light_canvas);
            assert_eq!(crossing_light, Color::from_rgb8(255, 0, 0));
            assert_eq!(window_light, Color::from_rgb8(0, 0, 255));
        }
    }

    #[test]
    fn paper_space_on_dark_themes_uses_light_canvas_palette() {
        let visual = SelectionVisualOptions::default();
        let paper_bg = [1.0, 1.0, 1.0, 1.0];
        for theme in Theme::ALL {
            let crossing = resolve_selection_base_color(true, theme, &visual, paper_bg);
            let window = resolve_selection_base_color(false, theme, &visual, paper_bg);
            let c_lum = crate::ui::style::common::wcag_luminance(crossing);
            let w_lum = crate::ui::style::common::wcag_luminance(window);
            assert!(
                c_lum < 0.5,
                "Theme {:?} crossing on paper ({:.3}) must have luminance < 0.5",
                theme,
                c_lum
            );
            assert!(
                w_lum < 0.5,
                "Theme {:?} window on paper ({:.3}) must have luminance < 0.5",
                theme,
                w_lum
            );
        }
    }

    #[test]
    fn classic_dark_model_bg_resolves_dark_canvas_palette() {
        let visual = SelectionVisualOptions::default();
        let classic_dark = [33.0 / 255.0, 40.0 / 255.0, 48.0 / 255.0, 1.0];
        for theme in Theme::ALL {
            let crossing = resolve_selection_base_color(true, theme, &visual, classic_dark);
            let window = resolve_selection_base_color(false, theme, &visual, classic_dark);
            let (expected_crossing, expected_window) = theme_selection_colors(theme);
            assert_eq!(
                crossing, expected_crossing,
                "Theme {:?} crossing on ClassicDark should match theme pair",
                theme
            );
            assert_eq!(
                window, expected_window,
                "Theme {:?} window on ClassicDark should match theme pair",
                theme
            );
        }
    }

    #[test]
    fn custom_light_background_resolves_light_canvas_palette() {
        let visual = SelectionVisualOptions::default();
        let custom_light = [0.95, 0.95, 0.9, 1.0];
        let crossing = resolve_selection_base_color(true, &Theme::Dark, &visual, custom_light);
        let window = resolve_selection_base_color(false, &Theme::Dark, &visual, custom_light);
        assert_eq!(crossing, light_canvas_color(true, &Theme::Dark));
        assert_eq!(window, light_canvas_color(false, &Theme::Dark));
    }

    #[test]
    fn selection_fill_alpha_clamping() {
        // Dark canvas preserves user opacity directly clamped to [0.0, 1.0]
        assert_eq!(selection_fill_alpha(0.0, false), 0.0);
        assert!((selection_fill_alpha(50.0, false) - 0.5).abs() < 1e-5);
        assert_eq!(selection_fill_alpha(100.0, false), 1.0);
        assert_eq!(selection_fill_alpha(150.0, false), 1.0);

        // Light canvas applies 1.35x boost and clamps to [0.0, 0.45]
        assert_eq!(selection_fill_alpha(0.0, true), 0.0);
        assert!((selection_fill_alpha(20.0, true) - 0.27).abs() < 1e-4);
        assert!((selection_fill_alpha(50.0, true) - 0.45).abs() < 1e-5);
        assert!((selection_fill_alpha(100.0, true) - 0.45).abs() < 1e-5);
    }
}

mod grid_mask_tests {
    use super::*;

    fn square(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<Point> {
        vec![
            Point::new(x0, y0),
            Point::new(x1, y0),
            Point::new(x1, y1),
            Point::new(x0, y1),
        ]
    }

    #[test]
    fn mask_cuts_the_covered_part_of_a_segment() {
        let segs = vec![(Point::new(0.0, 5.0), Point::new(20.0, 5.0))];
        let out = mask_grid_segments(segs, &[vec![square(5.0, 0.0, 15.0, 10.0)]]);
        assert_eq!(out.len(), 2, "{out:?}");
        assert!((out[0].0.x - 0.0).abs() < 1e-4 && (out[0].1.x - 5.0).abs() < 1e-4);
        assert!((out[1].0.x - 15.0).abs() < 1e-4 && (out[1].1.x - 20.0).abs() < 1e-4);
    }

    #[test]
    fn mask_hole_and_outside_segments_stay_visible() {
        let mask = vec![square(0.0, 0.0, 20.0, 20.0), square(8.0, 8.0, 12.0, 12.0)];
        let across = (Point::new(-5.0, 10.0), Point::new(25.0, 10.0));
        let outside = (Point::new(-5.0, 30.0), Point::new(25.0, 30.0));
        let out = mask_grid_segments(vec![across, outside], &[mask]);
        let len: Vec<f32> = out.iter().map(|(a, b)| (b.x - a.x).abs()).collect();
        // -5..0, the hole 8..12, 20..25, then the untouched outside line.
        assert_eq!(len.len(), 4, "{out:?}");
        assert!((len[0] - 5.0).abs() < 1e-4);
        assert!((len[1] - 4.0).abs() < 1e-4);
        assert!((len[2] - 5.0).abs() < 1e-4);
        assert!((len[3] - 30.0).abs() < 1e-4);
    }

    /// A model-space WIPEOUT hides the grid under it: no grid
    /// segment piece may run through the wipeout's screen area.
    #[test]
    fn wipeout_hides_model_grid() {
        use crate::scene::{view::camera::Camera, Scene};
        use document::{entities::Wipeout, types::Vector2, EntityType};

        let mut scene = Scene::new();
        scene.add_entity(EntityType::Wipeout(Box::new(Wipeout::polygonal(
            &[
                Vector2::new(-5.0, -5.0),
                Vector2::new(5.0, -5.0),
                Vector2::new(5.0, 5.0),
                Vector2::new(-5.0, 5.0),
            ],
            0.0,
        ))));
        let masks = scene.wipeout_models_arc();
        assert_eq!(masks.len(), 1);

        let cam = Camera::default();
        let bounds = iced::Rectangle::with_size(Size::new(512.0, 512.0));
        let (view_rot, eye) = (cam.view_proj_rte(bounds), cam.eye());
        let grid = || {
            grid_segments(
                view_rot,
                eye,
                bounds,
                1.0,
                1.0,
                5,
                glam::DVec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
            )
        };
        let screen = project_grid_masks(&masks, view_rot, eye, bounds);
        assert_eq!(screen.len(), 1);
        // Shrink the wipeout's screen box a little so pieces that stop exactly
        // on its edge do not count as inside.
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in &screen[0][0] {
            (x0, y0, x1, y1) = (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y));
        }
        let (x0, y0, x1, y1) = (x0 + 0.5, y0 + 0.5, x1 - 0.5, y1 - 0.5);
        let crosses = |segs: &[(Point, Point)]| {
            segs.iter().any(|(a, b)| {
                (0..=20).any(|i| {
                    let t = i as f32 / 20.0;
                    let p = Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
                    p.x > x0 && p.x < x1 && p.y > y0 && p.y < y1
                })
            })
        };
        let plain = grid();
        assert!(crosses(&plain.segments), "grid must run under the wipeout");

        let masked = mask_grid_segments(grid().segments, &screen);
        let masked_major = mask_grid_segments(grid().major_segments, &screen);
        assert!(!crosses(&masked), "minor grid line drawn over the wipeout");
        assert!(
            !crosses(&masked_major),
            "major grid line drawn over the wipeout"
        );
        assert!(
            masked.len() >= plain.segments.len(),
            "lines outside must stay"
        );

        // Cull: the same wipeout moved far off screen, or shrunk under a
        // pixel, is not handed to the segment cutter at all.
        let shrink = |b: &Arc<Vec<[f32; 2]>>| {
            Arc::new(b.iter().map(|&[x, y]| [x * 1e-4, y * 1e-4]).collect())
        };
        let mut far = masks[0].clone();
        far.world_origin[0] += 10_000.0;
        if let Some(plane) = far.fill_plane.as_mut() {
            plane.origin[0] += 10_000.0;
        }
        let mut tiny = masks[0].clone();
        tiny.boundary = shrink(&tiny.boundary);
        tiny.fill_plane_boundary = tiny.fill_plane_boundary.as_ref().map(shrink);
        assert!(project_grid_masks(&[far, tiny], view_rot, eye, bounds).is_empty());
    }

    #[test]
    fn wipeout_hides_model_axes() {
        use crate::scene::{view::camera::Camera, Scene};
        use document::{entities::Wipeout, types::Vector2, EntityType};

        let mut scene = Scene::new();
        scene.add_entity(EntityType::Wipeout(Box::new(Wipeout::polygonal(
            &[
                Vector2::new(-5.0, -5.0),
                Vector2::new(5.0, -5.0),
                Vector2::new(5.0, 5.0),
                Vector2::new(-5.0, 5.0),
            ],
            0.0,
        ))));
        let masks = scene.wipeout_models_arc();
        let cam = Camera::default();
        // A pane that does not start at the canvas corner: axis segments carry
        // this offset, the masks do not.
        let bounds = iced::Rectangle::new(Point::new(100.0, 40.0), Size::new(512.0, 512.0));
        let (view_rot, eye) = (cam.view_proj_rte(bounds), cam.eye());
        let screen = project_grid_masks(&masks, view_rot, eye, bounds);
        assert_eq!(screen.len(), 1);
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in &screen[0][0] {
            (x0, y0, x1, y1) = (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y));
        }
        // Wipeout box in canvas space, shrunk so edge stops do not count.
        let (x0, y0) = (x0 + bounds.x + 0.5, y0 + bounds.y + 0.5);
        let (x1, y1) = (x1 + bounds.x - 0.5, y1 + bounds.y - 0.5);
        let crosses = |(a, b): &(Point, Point)| {
            (0..=50).any(|i| {
                let t = i as f32 / 50.0;
                let p = Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
                p.x > x0 && p.x < x1 && p.y > y0 && p.y < y1
            })
        };
        let plain = axes_segments(
            view_rot,
            eye,
            bounds,
            50.0,
            glam::DVec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
        );
        // Top view: X and Y run across the wipeout (Z is end-on or absent).
        assert!(plain.iter().filter(|s| crosses(s)).count() >= 2);

        let masked = mask_axes_segments(plain.clone(), bounds, &screen);
        assert_eq!(masked.len(), plain.len(), "one entry per axis");
        for (axis, pieces) in masked.iter().enumerate().take(2) {
            assert!(
                !pieces.is_empty(),
                "axis {axis} must stay outside the wipeout"
            );
            assert!(
                !pieces.iter().any(crosses),
                "axis {axis} drawn over the wipeout"
            );
        }
    }
}

mod divider_cursor_tests {
    use super::cursor_on_divider;
    use iced::mouse::Cursor;
    use iced::{Point, Rectangle};

    #[test]
    fn the_crosshair_gives_way_where_the_resize_arrows_show() {
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let dividers = [Rectangle {
            x: 399.0,
            y: 0.0,
            width: 2.0,
            height: 600.0,
        }];
        // The pane_grid above owns the cursor on its divider: the stack
        // levitates it for this overlay's update and withholds it from its
        // draw. Both must still find the divider, across the whole band.
        for x in [400.0, 396.0, 404.0] {
            let p = Point::new(x, 300.0);
            assert!(
                cursor_on_divider(&dividers, Cursor::Levitating(p), bounds, None),
                "x = {x}"
            );
            assert!(
                cursor_on_divider(&dividers, Cursor::Unavailable, bounds, Some(p)),
                "draw, x = {x}"
            );
        }
        let off = Point::new(380.0, 300.0);
        assert!(!cursor_on_divider(
            &dividers,
            Cursor::Available(off),
            bounds,
            Some(off)
        ));
        assert!(!cursor_on_divider(
            &dividers,
            Cursor::Unavailable,
            bounds,
            Some(off)
        ));
    }
}

mod crosshair_cursor_tests {
    use super::{crosshair_marks, CrosshairShape};
    use iced::Point;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    fn shape(sq: f32, snap_deg: f32) -> CrosshairShape {
        CrosshairShape {
            sq,
            arm: 60.0,
            base_angles: [0.0, 90.0],
            snap_deg,
        }
    }

    #[test]
    fn the_pickbox_is_centred_on_the_pointer() {
        let cp = Point::new(400.0, 300.0);
        let marks = crosshair_marks(cp, shape(7.5, 0.0), false, false, false);
        let box_rect = marks.pickbox.expect("the box is drawn");
        assert!(close(box_rect.x + box_rect.width / 2.0, cp.x));
        assert!(close(box_rect.y + box_rect.height / 2.0, cp.y));
        assert!(close(box_rect.width, 15.0));
        assert!(close(box_rect.height, 15.0));
    }

    #[test]
    fn the_arms_start_on_the_box_edge() {
        let cp = Point::new(400.0, 300.0);
        let marks = crosshair_marks(cp, shape(7.5, 0.0), false, false, false);
        let [(plus_start, plus_end), (minus_start, minus_end)] = marks.arms[0];
        assert!(close(plus_start.x, cp.x + 7.5) && close(plus_start.y, cp.y));
        assert!(close(plus_end.x, cp.x + 60.0) && close(plus_end.y, cp.y));
        assert!(close(minus_start.x, cp.x - 7.5) && close(minus_start.y, cp.y));
        assert!(close(minus_end.x, cp.x - 60.0) && close(minus_end.y, cp.y));
        let [(up_start, up_end), (down_start, down_end)] = marks.arms[1];
        assert!(close(up_start.y, cp.y - 7.5) && close(up_start.x, cp.x));
        assert!(close(up_end.y, cp.y - 60.0) && close(up_end.x, cp.x));
        assert!(close(down_start.y, cp.y + 7.5) && close(down_start.x, cp.x));
        assert!(close(down_end.y, cp.y + 60.0) && close(down_end.x, cp.x));
    }

    #[test]
    fn a_turned_crosshair_meets_the_box_corners() {
        let cp = Point::new(400.0, 300.0);
        let marks = crosshair_marks(cp, shape(7.5, 45.0), false, false, false);
        let [(start, _), _] = marks.arms[0];
        assert!(close(start.x, cp.x + 7.5), "start x {}", start.x);
        assert!(close(start.y, cp.y - 7.5), "start y {}", start.y);
    }

    #[test]
    fn point_mode_draws_a_dot_at_the_pointer_and_keeps_the_arms_clear() {
        let cp = Point::new(400.0, 300.0);
        let marks = crosshair_marks(cp, shape(0.0, 0.0), true, false, false);
        assert!(marks.pickbox.is_none(), "a point has no box");
        assert_eq!(marks.dot, Some(cp));
        let [(start, _), _] = marks.arms[0];
        assert!(close(start.x, cp.x + 9.0));
    }

    #[test]
    fn a_pending_pick_keeps_a_visible_box_and_no_arms() {
        let cp = Point::new(400.0, 300.0);
        let marks = crosshair_marks(cp, shape(0.0, 0.0), false, true, false);
        let box_rect = marks.pickbox.expect("a waiting pick keeps the box");
        assert!(close(box_rect.width, 16.0));
        assert!(close(box_rect.x + box_rect.width / 2.0, cp.x));
        assert!(marks.arms.is_empty(), "a waiting pick shows no arms");
    }

    #[test]
    fn hidden_arms_leave_only_the_box() {
        let cp = Point::new(400.0, 300.0);
        let marks = crosshair_marks(cp, shape(7.5, 0.0), false, false, true);
        assert!(marks.arms.is_empty());
        assert!(marks.pickbox.is_some());
    }
}

mod autosnap_magnet_tests {
    use super::crosshair_centre;
    use crate::snap::SnapType;
    use iced::Point;

    const POINTER: Point = Point::new(400.0, 300.0);
    const SNAP: Point = Point::new(409.0, 294.0);
    const APERTURE: f32 = 25.0;

    #[test]
    fn the_magnet_draws_the_crosshairs_on_the_snap_point() {
        for snap_type in [
            SnapType::Endpoint,
            SnapType::Extension,
            SnapType::Vertex,
            SnapType::ObjectPick,
        ] {
            assert_eq!(
                crosshair_centre(None, Some((SNAP, snap_type)), true, APERTURE, Some(POINTER)),
                Some(SNAP),
                "{snap_type:?}"
            );
        }
    }

    #[test]
    fn without_the_magnet_the_crosshairs_stay_at_the_pointer() {
        let snap = Some((SNAP, SnapType::Endpoint));
        assert_eq!(
            crosshair_centre(None, snap, false, APERTURE, Some(POINTER)),
            Some(POINTER)
        );
    }

    #[test]
    fn a_grid_snap_moves_the_crosshairs() {
        let snap = Some((SNAP, SnapType::Grid));
        assert_eq!(
            crosshair_centre(None, snap, true, APERTURE, Some(POINTER)),
            Some(SNAP)
        );
    }

    #[test]
    fn a_grid_snap_moves_the_crosshairs_with_the_magnet_off() {
        let snap = Some((SNAP, SnapType::Grid));
        assert_eq!(
            crosshair_centre(None, snap, false, APERTURE, Some(POINTER)),
            Some(SNAP)
        );
    }

    #[test]
    fn with_no_snap_marker_the_crosshairs_are_at_the_pointer() {
        assert_eq!(
            crosshair_centre(None, None, true, APERTURE, Some(POINTER)),
            Some(POINTER)
        );
    }

    #[test]
    fn the_magnet_leaves_a_marker_past_the_aperture() {
        let far = Some((Point::new(460.0, 300.0), SnapType::Endpoint));
        assert_eq!(
            crosshair_centre(None, far, true, APERTURE, Some(POINTER)),
            Some(POINTER)
        );
    }

    #[test]
    fn a_hovered_grip_keeps_the_crosshairs() {
        let grip = Point::new(395.0, 305.0);
        let snap = Some((SNAP, SnapType::Endpoint));
        assert_eq!(
            crosshair_centre(Some(grip), snap, true, APERTURE, Some(POINTER)),
            Some(grip)
        );
    }
}

mod ucs_icon_canvas_fit_tests {
    use super::{fit_ucs_icon_to_canvas, ucs_icon_anchor};
    use iced::{Point, Rectangle, Size};

    /// The view is built from a transient viewport height (a layout probe on
    /// the frame a dialog closes); the canvas the overlay is drawn into is the
    /// real one. The icon must stay at the bottom-left of the real canvas.
    #[test]
    fn the_ucs_icon_stays_bottom_left_when_the_view_was_built_from_a_transient_size() {
        let real = Size::new(1600.0, 860.0);
        let built_for = (1600.0, 90.0);
        let rect = Rectangle {
            x: 0.0,
            y: 0.0,
            width: built_for.0,
            height: built_for.1,
        };
        // Unfitted, the corner formula puts it at the top (y = 50).
        assert_eq!(ucs_icon_anchor(rect, None).unwrap().y, 50.0);
        let (fitted, origin) = fit_ucs_icon_to_canvas(built_for, real, rect, None);
        let anchor = ucs_icon_anchor(fitted, origin).unwrap();
        assert_eq!(anchor, Point::new(50.0, 810.0));
    }

    /// An origin the icon would be clipped at sends it to the corner (#4873).
    #[test]
    fn the_ucs_icon_leaves_an_origin_where_it_would_be_clipped() {
        let rect = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 400.0,
        };
        let inside = Point::new(300.0, 200.0);
        assert_eq!(ucs_icon_anchor(rect, Some(inside)), Some(inside));
        let at_edge = Some(Point::new(300.0, 398.0));
        assert_eq!(ucs_icon_anchor(rect, at_edge), Some(Point::new(50.0, 350.0)));
    }

    #[test]
    fn a_tracked_origin_scales_with_the_canvas_and_matching_sizes_change_nothing() {
        let rect = Rectangle {
            x: 100.0,
            y: 0.0,
            width: 800.0,
            height: 400.0,
        };
        let (same, _) =
            fit_ucs_icon_to_canvas((1000.0, 400.0), Size::new(1000.0, 400.0), rect, None);
        assert_eq!(same, rect);
        let (fitted, origin) = fit_ucs_icon_to_canvas(
            (1000.0, 400.0),
            Size::new(2000.0, 800.0),
            rect,
            Some(Point::new(300.0, 100.0)),
        );
        assert_eq!(
            fitted,
            Rectangle {
                x: 200.0,
                y: 0.0,
                width: 1600.0,
                height: 800.0
            }
        );
        assert_eq!(origin, Some(Point::new(600.0, 200.0)));
    }

    /// A canvas only a few pixels narrower than the one the view was built for
    /// must not drag a tracked origin sideways: the projected point keeps its
    /// offset from the viewport centre (the height did not change).
    #[test]
    fn a_tracked_origin_keeps_its_offset_from_the_centre_when_only_the_width_differs() {
        let rect = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 500.0,
        };
        let (fitted, origin) = fit_ucs_icon_to_canvas(
            (1000.0, 500.0),
            Size::new(980.0, 500.0),
            rect,
            Some(Point::new(600.0, 200.0)),
        );
        assert_eq!(fitted.width, 980.0);
        let o = origin.unwrap();
        // The centre moved from 500 to 490; the offset (+100, -50) stays.
        assert!((o.x - 590.0).abs() < 1e-3, "x = {}", o.x);
        assert!((o.y - 200.0).abs() < 1e-3, "y = {}", o.y);
    }
}
