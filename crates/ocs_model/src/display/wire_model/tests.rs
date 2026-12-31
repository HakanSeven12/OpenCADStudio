use super::*;

/// A circle wire as the display set draws it: `display` points round a
/// planar circle at UTM-like coordinates, closed.
fn plotted_circle(radius: f64, display: usize) -> WireModel {
    let center = [548_000.0, 8_596_000.0, 0.0];
    let mut wire = WireModel::default();
    wire.tangent_geoms.push(TangentGeom::PlanarCircle {
        center,
        axis_x: [1.0, 0.0, 0.0],
        axis_y: [0.0, 1.0, 0.0],
        radius,
    });
    let (mut points, mut low) = (Vec::new(), Vec::new());
    for k in 0..=display {
        let t = std::f64::consts::TAU * k as f64 / display as f64;
        let p = glam::DVec3::new(
            center[0] + radius * t.cos(),
            center[1] + radius * t.sin(),
            0.0,
        );
        let high = p.as_vec3();
        points.push(high.to_array());
        low.push((p - high.as_dvec3()).as_vec3().to_array());
    }
    wire.points = points.into();
    wire.points_low = low.into();
    wire
}

#[test]
fn a_plotted_curve_far_below_the_paper_resolution_takes_few_points() {
    // A 0.1 m circle in a 1:2500 viewport 574 mm tall: the sagitta the
    // viewport passes is 1e-5 of 574 mm, in metres.
    let max_sagitta = 1e-5 * 574.0 / (574.0 / 1435.0);
    let mut wire = plotted_circle(0.1, 4);
    wire.resample_plot_curve(Some(max_sagitta));
    assert_eq!(wire.points.len(), PLOT_CURVE_MIN_SEGMENTS as usize + 1);
    // Drawn finer for the screen, it sheds the points the paper cannot show.
    let mut wire = plotted_circle(0.1, 48);
    wire.resample_plot_curve(Some(max_sagitta));
    assert_eq!(wire.points.len(), PLOT_CURVE_MIN_SEGMENTS as usize + 1);
    // Without the viewport's tolerance it keeps the relative one…
    let mut wire = plotted_circle(0.1, 4);
    wire.resample_plot_curve(None);
    assert!(wire.points.len() > 490, "{}", wire.points.len());
    // …and never drops a display point.
    let mut wire = plotted_circle(0.1, 600);
    wire.resample_plot_curve(None);
    assert_eq!(wire.points.len(), 601);
}

#[test]
fn each_arc_of_a_polyline_is_plotted_fine_and_keeps_its_taper() {
    use std::f64::consts::PI;
    // Two arcs of 16 chords with a pen-up between them, as a polyline's
    // arcs reach the plot.
    let arc = |x: f64| TangentGeom::Arc {
        center: [x, 0.0, 0.0],
        axis_x: [1.0, 0.0, 0.0],
        axis_y: [0.0, 1.0, 0.0],
        radius: 40.0,
        start_angle: 0.0,
        end_angle: PI,
    };
    let run = |x: f64| {
        (0..=16).map(move |i| {
            let t = PI * i as f64 / 16.0;
            [(x + 40.0 * t.cos()) as f32, (40.0 * t.sin()) as f32, 0.0]
        })
    };
    let points: Vec<[f32; 3]> =
        run(0.0).chain([[f32::NAN; 3]]).chain(run(500.0)).collect();
    let mut wire = WireModel {
        world_width: 5.0,
        ..Default::default()
    };
    wire.taper_widths = (0..points.len()).map(|i| (i % 17) as f32 / 16.0).collect();
    wire.taper_widths[17] = 0.0;
    for i in 0..=16 {
        wire.taper_widths[18 + i] = 5.0 - i as f32 / 4.0;
    }
    wire.points_low = vec![[0.0; 3]; points.len()].into();
    wire.points = points.into();
    wire.set_tangent_geoms(vec![arc(0.0), arc(500.0)]);
    wire.resample_plot_curve(None);
    let runs: Vec<_> = wire.points.split(|p| p[0].is_nan()).collect();
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().all(|run| run.len() > 200), "{}", runs[0].len());
    assert_eq!(wire.taper_widths.len(), wire.points.len());
    assert_eq!(wire.points_low.len(), wire.points.len());
    let second = runs[0].len() + 1;
    assert_eq!((wire.taper_widths[0], wire.taper_widths[second - 2]), (0.0, 1.0));
    assert_eq!(wire.taper_widths[second], 5.0);
    assert_eq!(wire.taper_widths.last(), Some(&1.0));
    let p = wire.point_world(second, 1.0);
    assert!(p.distance(glam::DVec3::new(540.0, 0.0, 0.0)) < 1e-6);
}

#[test]
fn a_large_plotted_curve_keeps_its_chords_within_the_viewport_tolerance() {
    // 200 m across in the same viewport (80 mm on paper).
    let max_sagitta = 1e-5 * 574.0 / (574.0 / 1435.0);
    let mut wire = plotted_circle(100.0, 64);
    wire.resample_plot_curve(Some(max_sagitta));
    let n = wire.points.len();
    assert!(n > 64 && n < 500, "{n}");
    let center = glam::DVec3::new(548_000.0, 8_596_000.0, 0.0);
    for i in 0..n {
        let p = wire.point_world(i, 1.0);
        // Every point on the circle…
        assert!(((p - center).length() - 100.0).abs() < 1e-6);
        // …and every chord's midpoint within the sagitta of it.
        if i + 1 < n {
            let mid = (p + wire.point_world(i + 1, 1.0)) / 2.0;
            let sagitta = 100.0 - (mid - center).length();
            assert!(sagitta <= max_sagitta * (1.0 + 1e-6), "{sagitta}");
        }
    }
}

#[test]
fn the_plot_curve_step_keeps_the_sagitta_and_its_bounds() {
    let coarsest = std::f64::consts::TAU / f64::from(PLOT_CURVE_MIN_SEGMENTS);
    assert_eq!(plot_curve_step(1.0, None), PLOT_CURVE_STEP);
    assert_eq!(plot_curve_step(1.0, Some(0.0)), PLOT_CURVE_STEP);
    assert_eq!(plot_curve_step(1.0, Some(f64::NAN)), PLOT_CURVE_STEP);
    assert_eq!(plot_curve_step(1.0, Some(5.0)), coarsest);
    assert_eq!(plot_curve_step(1.0, Some(1e-9)), PLOT_CURVE_STEP);
    // In between, the chord's sagitta is the tolerance.
    let step = plot_curve_step(10.0, Some(0.01));
    assert!(step > PLOT_CURVE_STEP && step < coarsest);
    let sagitta = 10.0 * (1.0 - (step / 2.0).cos());
    assert!((sagitta - 0.01).abs() < 1e-12, "{sagitta}");
}

#[test]
fn the_hover_colour_follows_the_setting_and_falls_back_to_orange() {
    assert_eq!(WireModel::hover(), WireModel::HOVER);
    WireModel::set_hover(Some((255, 0, 51)));
    assert_eq!(WireModel::hover(), [1.0, 0.0, 0.2, 1.0]);
    WireModel::set_hover(None);
    assert_eq!(WireModel::hover(), WireModel::HOVER);
}

#[test]
fn preview_transformations_preserve_and_update_tangent_geoms() {
    let mut wire = WireModel::default();
    wire.tangent_geoms.push(TangentGeom::PlanarCircle {
        center: [10.0, 20.0, 0.0],
        axis_x: [1.0, 0.0, 0.0],
        axis_y: [0.0, 1.0, 0.0],
        radius: 5.0,
    });
    wire.tangent_geoms.push(TangentGeom::Arc {
        center: [10.0, 20.0, 0.0],
        axis_x: [1.0, 0.0, 0.0],
        axis_y: [0.0, 1.0, 0.0],
        radius: 5.0,
        start_angle: 0.0,
        end_angle: std::f64::consts::FRAC_PI_2,
    });
    wire.tangent_geoms.push(TangentGeom::PlanarEllipse {
        center: [10.0, 20.0, 0.0],
        major_axis: [10.0, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
        minor_axis_ratio: 0.5,
        start_param: 0.0,
        end_param: std::f64::consts::PI,
    });

    // Test translated
    let trans = wire.translated(glam::Vec3::new(5.0, -5.0, 1.0));
    assert_eq!(trans.tangent_geoms.len(), 3);
    if let TangentGeom::PlanarCircle { center, radius, .. } = trans.tangent_geoms[0] {
        assert!((center[0] - 15.0).abs() < 1e-5);
        assert!((center[1] - 15.0).abs() < 1e-5);
        assert!((center[2] - 1.0).abs() < 1e-5);
        assert!((radius - 5.0).abs() < 1e-5);
    } else {
        panic!("Expected PlanarCircle");
    }
    if let TangentGeom::Arc {
        center,
        radius,
        start_angle,
        end_angle,
        ..
    } = trans.tangent_geoms[1]
    {
        assert!((center[0] - 15.0).abs() < 1e-5);
        assert!((center[1] - 15.0).abs() < 1e-5);
        assert!((center[2] - 1.0).abs() < 1e-5);
        assert!((radius - 5.0).abs() < 1e-5);
        assert_eq!(start_angle, 0.0);
        assert_eq!(end_angle, std::f64::consts::FRAC_PI_2);
    } else {
        panic!("Expected Arc");
    }
    if let TangentGeom::PlanarEllipse {
        center,
        major_axis,
        minor_axis_ratio,
        ..
    } = trans.tangent_geoms[2]
    {
        assert!((center[0] - 15.0).abs() < 1e-5);
        assert!((center[1] - 15.0).abs() < 1e-5);
        assert!((center[2] - 1.0).abs() < 1e-5);
        assert_eq!(major_axis, [10.0, 0.0, 0.0]);
        assert_eq!(minor_axis_ratio, 0.5);
    } else {
        panic!("Expected PlanarEllipse");
    }

    // Test scaled
    let scaled = wire.scaled(glam::Vec3::new(10.0, 20.0, 0.0), 2.0);
    if let TangentGeom::PlanarCircle { radius, .. } = scaled.tangent_geoms[0] {
        assert!((radius - 10.0).abs() < 1e-5);
    } else {
        panic!("Expected PlanarCircle");
    }
    if let TangentGeom::Arc { radius, .. } = scaled.tangent_geoms[1] {
        assert!((radius - 10.0).abs() < 1e-5);
    } else {
        panic!("Expected Arc");
    }
    if let TangentGeom::PlanarEllipse { major_axis, .. } = scaled.tangent_geoms[2] {
        assert!((major_axis[0] - 20.0).abs() < 1e-5);
    } else {
        panic!("Expected PlanarEllipse");
    }

    // Test rotated
    let rot = wire.rotated(glam::Vec3::ZERO, std::f32::consts::FRAC_PI_2);
    if let TangentGeom::PlanarCircle {
        center,
        axis_x,
        axis_y,
        ..
    } = rot.tangent_geoms[0]
    {
        assert!((center[0] - -20.0).abs() < 1e-4);
        assert!((center[1] - 10.0).abs() < 1e-4);
        assert!((axis_x[1] - 1.0).abs() < 1e-4);
        assert!((axis_y[0] - -1.0).abs() < 1e-4);
    } else {
        panic!("Expected PlanarCircle");
    }

    // Test mirrored across Y=0 plane (normal = Y)
    let mirr = wire.mirrored(
        glam::Vec3::new(0.0, 0.0, 0.0),
        glam::Vec3::new(1.0, 0.0, 0.0),
    );
    if let TangentGeom::PlanarCircle { center, .. } = mirr.tangent_geoms[0] {
        assert!((center[0] - 10.0).abs() < 1e-4);
        assert!((center[1] - -20.0).abs() < 1e-4);
    } else {
        panic!("Expected PlanarCircle");
    }
}

#[test]
fn map_text_layout_moves_quads_and_runs_together() {
    let mut wire = WireModel::default();
    wire.searchable_text.push(SearchableTextRun {
        text: "AB".into(),
        origin: [10.0, 20.0, 0.0],
        height: 5.0,
        rotation: 0.0,
        color: WireModel::WHITE,
        bold: false,
        font: "txt".into(),
        adv_width: 8.0,
        ..Default::default()
    });
    // Uniform scale ×2 about the origin plus translation: quads and runs
    // must agree afterwards (the lockstep this helper exists to enforce).
    wire.map_text_layout(&|p| [p[0] * 2.0 + 1.0, p[1] * 2.0, p[2]]);
    let run = &wire.searchable_text[0];
    assert_eq!(run.origin, [21.0, 40.0, 0.0]);
    assert!((run.height - 10.0).abs() < 1e-4);
    assert!((run.adv_width - 16.0).abs() < 1e-4);
    assert_eq!(run.rotation, 0.0);
}

/// What a map makes of a run agrees with what it makes of the corners of
/// the box the run stands for: stretched, turned, sheared or mirrored.
#[test]
fn a_mapped_run_stands_where_its_corners_go() {
    let corners = |run: &SearchableTextRun| {
        let (sin, cos) = f64::from(run.rotation).sin_cos();
        let (wide, tall) = (f64::from(run.adv_width), f64::from(run.height));
        let side = if run.mirrored { -tall } else { tall };
        let lean = f64::from(run.shear) * tall;
        let [x, y, _] = run.origin;
        [
            [x + cos * wide, y + sin * wide],
            [x - sin * side + cos * lean, y + cos * side + sin * lean],
        ]
    };
    let maps: [[f64; 4]; 5] = [
        [1.0, 0.0, 0.0, 2.0],
        [2.0, 0.0, 0.0, 1.0],
        [-1.0, 0.0, 0.0, 1.0],
        [0.6, -1.6, 0.8, 1.2],
        [1.0, 0.0, 0.0, -3.0],
    ];
    for [a, b, c, d] in maps {
        for rotation in [0.0, 0.7, 3.0] {
            for (shear, mirrored) in [(0.0, false), (0.3, false), (0.3, true)] {
                let map = |p: [f64; 3]| {
                    [500_000.0 + a * p[0] + b * p[1], 4_000_000.0 + c * p[0] + d * p[1], p[2]]
                };
                let run = SearchableTextRun {
                    origin: [3.0, 2.0, 0.0],
                    height: 2.5,
                    adv_width: 12.0,
                    rotation,
                    shear,
                    mirrored,
                    ..Default::default()
                };
                let mut runs = [run.clone()];
                map_searchable_runs(&mut runs, &map);
                for (now, before) in corners(&runs[0]).iter().zip(corners(&run)) {
                    let goal = map([before[0], before[1], 0.0]);
                    let off = (now[0] - goal[0]).hypot(now[1] - goal[1]);
                    assert!(off < 1e-4, "{off} {rotation} {shear} {mirrored} {:?}", runs[0]);
                }
            }
        }
    }
}

#[test]
fn run_rect_overlap_keeps_straddlers_drops_outsiders() {
    assert!(run_rect_overlap(
        [10.0, 20.0],
        0.0,
        8.0,
        5.0,
        [0.0, 0.0, 30.0, 30.0]
    ));
    assert!(!run_rect_overlap(
        [10.0, 20.0],
        0.0,
        8.0,
        5.0,
        [100.0, 100.0, 130.0, 130.0]
    ));
    // A 90° run crossing the rect edge still counts (origin-only culling
    // would have dropped it).
    assert!(run_rect_overlap(
        [28.0, 20.0],
        std::f32::consts::FRAC_PI_2,
        8.0,
        5.0,
        [0.0, 0.0, 30.0, 30.0]
    ));
    // Degenerate runs never cull (conservative: searchability only).
    assert!(run_rect_overlap(
        [500.0, 500.0],
        0.0,
        0.0,
        5.0,
        [0.0, 0.0, 30.0, 30.0]
    ));
}

#[test]
fn cloned_wires_share_geometry_until_one_is_written() {
    let wire = WireModel::solid(
        "L1".to_string(),
        vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
        WireModel::WHITE,
        false,
    );
    let mut copy = wire.clone();
    assert_eq!(
        copy.points.as_ptr(),
        wire.points.as_ptr(),
        "a clone shares its geometry rather than copying every buffer"
    );
    assert_eq!(
        wire.clone_with_name("L2").points.as_ptr(),
        wire.points.as_ptr(),
        "a block occurrence reuses its prototype's geometry until it moves it"
    );
    // Restyling is a hot-field change: the geometry stays shared.
    copy.color = WireModel::CYAN;
    assert_eq!(copy.points.as_ptr(), wire.points.as_ptr());

    // A geometry write copies first, so the original is untouched.
    copy.points[1] = [20.0, 0.0, 0.0];
    assert_eq!(
        wire.points[1],
        [10.0, 0.0, 0.0],
        "writing the copy leaves the original alone"
    );
}

#[test]
fn searchable_text_cleaning_handles_mtext_traps() {
    // `\P` is a real newline → space (runs arrive per-line).
    assert_eq!(clean_searchable_text("A\\PB"), "A B");
    // Decoration toggles are stripped, not searched.
    assert_eq!(clean_searchable_text("\\LAB\\l"), "AB");
    // DXF specials decode (incl. %%nnn codes).
    assert_eq!(clean_searchable_text("%%d"), "°");
    assert_eq!(clean_searchable_text("%%p"), "±");
    assert_eq!(clean_searchable_text("%%c"), "∅");
    assert_eq!(clean_searchable_text("%%065"), "A");
    // Stacking, unicode escapes and grouping braces.
    assert_eq!(clean_searchable_text("\\S1^2;"), "1/2");
    assert_eq!(clean_searchable_text("\\U+00E9"), "é");
    assert_eq!(clean_searchable_text("{AB}"), "AB");
    // Plain text survives verbatim (drawing codes stay searchable).
    assert_eq!(clean_searchable_text("CMa-03"), "CMa-03");
    assert_eq!(clean_searchable_text(""), "");
}

#[test]
fn wire_model_and_wire_geom_stay_compact() {
    assert!(
        std::mem::size_of::<WireModel>() <= 128,
        "WireModel grew to {} B",
        std::mem::size_of::<WireModel>()
    );
    assert!(
        std::mem::size_of::<WireGeom>() <= 80,
        "WireGeom grew to {} B",
        std::mem::size_of::<WireGeom>()
    );
    assert_eq!(std::mem::size_of::<PointResiduals>(), 24);
}

#[test]
fn plain_wire_and_preview_transforms_never_allocate_extras() {
    let mut wire = WireModel::solid(
        "10".to_string(),
        vec![[0.0, 0.0, 0.0], [10.0, 5.0, 0.0]],
        WireModel::WHITE,
        false,
    );
    assert!(wire.geom.extras.is_none());
    wire.compact_resident_geometry();
    assert!(wire.geom.extras.is_none());

    for transformed in [
        wire.translated(glam::Vec3::new(1.0, 2.0, 0.0)),
        wire.mapped(|p| p + glam::DVec3::new(1.0, 2.0, 0.0)),
        wire.rotated(glam::Vec3::ZERO, 0.5),
        wire.scaled(glam::Vec3::ZERO, 2.0),
        wire.mirrored(glam::Vec3::ZERO, glam::Vec3::X),
    ] {
        assert!(
            transformed.geom.extras.is_none(),
            "transform allocated WireExtras on a plain wire"
        );
    }
}

#[test]
fn compact_resident_geometry_drops_cleared_extras() {
    let mut wire = WireModel::solid("11".to_string(), vec![], WireModel::WHITE, false);
    wire.taper_widths.push(1.5);
    wire.pattern_stations.push(2.0);
    wire.strokes_by_layer = true;
    assert!(wire.geom.extras.is_some());

    {
        let extras = wire.geom_mut().extras.as_deref_mut().unwrap();
        extras.taper_widths.clear();
        extras.pattern_stations.clear();
        extras.strokes_by_layer = false;
    }
    wire.compact_resident_geometry();
    assert!(wire.geom.extras.is_none());
}

#[test]
fn wire_extras_round_trips_rare_fields_and_block_member() {
    let mut wire = WireModel::solid("12".to_string(), vec![], WireModel::WHITE, false);
    let base_bytes = wire.estimated_resident_bytes();
    wire.set_block_member(std::num::NonZeroU64::new(42));
    wire.set_effective_layer(Some(std::sync::Arc::from("LAYER_A")));
    wire.set_dash_pattern(10.0, [6.0, -4.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    wire.set_depth_override(Some(0.5));
    wire.element_linetype = Some("DASHED".to_string());
    wire.element_color = Some(document::types::Color::Index(3));
    wire.solid_normal = Some([0.0, 0.0, 1.0]);
    wire.taper_widths = vec![1.0, 2.0];
    wire.pattern_stations = vec![0.0, 10.0];
    wire.text_verts.push(bytemuck::Zeroable::zeroed());
    wire.searchable_text.push(SearchableTextRun::default());

    assert_eq!(wire.block_member_handle(), Some(document::Handle::new(42)));
    assert_eq!(wire.effective_layer_str(), Some("LAYER_A"));
    assert_eq!(wire.pattern_length(), 10.0);
    assert_eq!(wire.depth_override(), Some(0.5));
    assert_eq!(wire.element_linetype.as_deref(), Some("DASHED"));
    assert_eq!(wire.element_color, Some(document::types::Color::Index(3)));
    assert_eq!(wire.solid_normal, Some([0.0, 0.0, 1.0]));
    assert_eq!(wire.taper_widths, vec![1.0, 2.0]);
    assert_eq!(wire.pattern_stations, vec![0.0, 10.0]);
    assert_eq!(wire.text_verts.len(), 1);
    assert_eq!(wire.searchable_text.len(), 1);
    assert!(wire.estimated_resident_bytes() > base_bytes);

    wire.set_block_member(None);
    wire.set_effective_layer(None);
    wire.set_dash_pattern(0.0, [0.0; 8]);
    wire.set_depth_override(None);
    assert!(wire.style.is_none());
}

#[test]
fn implicit_node_snap_preserves_utm_precision_and_transforms() {
    let p = glam::DVec3::new(500_000.123_456, 4_500_000.654_321, 12.789);
    let (x, xl) = WireModel::split_ds(p.x);
    let (y, yl) = WireModel::split_ds(p.y);
    let (z, zl) = WireModel::split_ds(p.z);
    let s = 0.005_f32;
    let wire = WireModel {
        name: WireName::from_u64(7),
        node_snap_from_dot: true,
        geom: std::sync::Arc::new(WireGeom {
            points: vec![
                [x - s, y, z],
                [x + s, y, z],
                [f32::NAN; 3],
                [x, y - s, z],
                [x, y + s, z],
            ]
            .into(),
            points_low: PointResiduals::uniform_dot([xl, yl, zl]),
            ..WireGeom::default()
        }),
        ..Default::default()
    };

    assert!(wire.geom.extras.is_none());
    assert!(wire.style.is_none());
    assert_eq!(wire.points_low.allocated_bytes(), 0);
    assert!(wire.is_node_marker());
    assert_eq!(wire.snap_point_count(), 1);
    let got = wire.implicit_node_snap().unwrap();
    assert!((got - p).length() < 1e-6);

    let moved = wire.translated(glam::Vec3::new(10.0, -20.0, 3.0));
    assert!(moved.geom.extras.is_none());
    assert!(
        moved.implicit_node_snap().unwrap().distance(p + glam::DVec3::new(10.0, -20.0, 3.0)) < 1e-5
    );

    for other in [
        wire.rotated(glam::Vec3::ZERO, 0.5),
        wire.scaled(glam::Vec3::ZERO, 2.0),
        wire.mirrored(glam::Vec3::ZERO, glam::Vec3::X),
        wire.mapped(|q| q + glam::DVec3::ONE),
    ] {
        assert!(!other.node_snap_from_dot);
        assert!(other.geom.extras.is_none());
    }
}
