use super::*;
use crate::scene::view::render::InheritStyle;
use document::entities::{Insert, Line};
use document::tables::BlockRecord;

fn add_block(document: &mut Document, name: &str) -> Handle {
    let mut block = BlockRecord::new(name);
    block.handle = document.allocate_handle();
    let handle = block.handle;
    document.block_records.add(block).unwrap();
    handle
}

fn add_owned(document: &mut Document, owner: Handle, mut entity: EntityType) {
    entity.common_mut().owner_handle = owner;
    document.add_entity(entity).unwrap();
}

// The first instance is completely outside. Two later instances of the
// same nested prototype meet different edges, around an unrelated block
// and a curve drawn by the parent itself.
#[test]
fn clipped_nested_groups_match_the_full_walk_in_placement_order() {
    use crate::scene::pick::xclip::clip_wires;
    use document::entities::Circle;
    let mut doc = Document::new();
    let circle = |x, y, radius| EntityType::Circle(Circle::from_coords(x, y, 0.0, radius));
    let leaf = add_block(&mut doc, "LEAF");
    add_owned(&mut doc, leaf, circle(0.0, 0.0, 2.0));
    add_owned(
        &mut doc,
        leaf,
        EntityType::Line(Line::from_points(
            Vector3::new(-3.0, 0.0, 0.0),
            Vector3::new(3.0, 0.0, 0.0),
        )),
    );
    let group = add_block(&mut doc, "GROUP");
    let mut row = Insert::new("LEAF", Vector3::ZERO);
    row.column_count = 2;
    row.column_spacing = 5.0;
    add_owned(&mut doc, group, EntityType::Insert(Box::new(row)));
    let root = add_block(&mut doc, "ROOT");
    let at = |name, x, y| EntityType::Insert(Box::new(Insert::new(name, Vector3::new(x, y, 0.0))));
    add_owned(&mut doc, root, at("GROUP", -50., 2.));
    add_owned(&mut doc, root, at("LEAF", 5., 8.));
    add_owned(&mut doc, root, at("GROUP", 0., 2.));
    add_owned(&mut doc, root, circle(4.0, 4.0, 0.5));
    add_owned(&mut doc, root, at("GROUP", 9., 5.));
    // The middle of this row straddles the boundary between two runs.
    let mut row = Insert::new("LEAF", Vector3::new(-124., 3., 0.));
    row.column_count = 132;
    row.column_spacing = 2.;
    add_owned(&mut doc, root, EntityType::Insert(Box::new(row)));
    add_owned(&mut doc, root, at("LEAF", 1., 8.));
    add_owned(
        &mut doc,
        root,
        EntityType::Line(Line::from_points(
            Vector3::new(-1., -40., 0.),
            Vector3::new(1., -40., 0.),
        )),
    );
    let x = 6_000_000.125;
    let mut insert = Insert::new("ROOT", Vector3::new(x, 0., 0.));
    let handle = doc.add_entity(EntityType::Insert(Box::new(insert.clone()))).unwrap();
    let bg = [0., 0., 0., 1.];
    let cache = BlockCache::build(
        &doc,
        BlockBuild { bg_color: bg, ..BlockBuild::new(&Default::default()) },
    );
    let mut defn = Arc::clone(cache.defn("ROOT").unwrap());
    // Pad with off-clip strokes to exercise the production threshold.
    let root = Arc::make_mut(&mut defn);
    root.is_xref = true;
    assert!(root.has_nested && !root.is_prototype);
    let subs = Arc::make_mut(&mut root.subs);
    let pad = subs.last().unwrap().clone();
    subs.resize(8192, pad);
    let polygon = [[x, 0.], [x + 10., 0.], [x + 9., 10.], [x + 1., 10.]];
    for columns in [1, 2] {
        // A top-level array must place every uncut copy before clipping.
        insert.column_count = columns;
        insert.column_spacing = 4.;
        let expand = |clip: Option<&crate::scene::pick::xclip::Clip>| {
            expand_insert_with_clip(
                &doc,
                &cache,
                &defn,
                &insert,
                handle,
                [1.; 4],
                0,
                0.,
                [0.; 8],
                1.,
                InheritStyle {
                    color: [1.; 4],
                    pat_len: 0.,
                    pat: [0.; 8],
                    lw_px: 1.,
                    off: false,
                },
                0,
                true,
                true,
                1.,
                None,
                None,
                true,
                bg,
                1.,
                crate::scene::BlockScalePolicy::FromInsert,
                false,
                1.,
                Default::default(),
                clip,
            )
            .unwrap()
        };
        let mut reference = expand(None);
        clip_wires(&mut reference, &polygon);
        let clip = crate::scene::pick::xclip::Clip::on_plan(&polygon);
        let clipped = expand(Some(&clip));
        assert!(reference.len() > 5);
        assert_eq!(clipped.len(), reference.len());
        for (wire, expected) in clipped.iter().zip(&reference) {
            assert!(wire.stub().is_none() && wire.selected);
            assert_eq!(wire.name.as_str(), handle.value().to_string());
            assert_eq!(wire.depth_override(), expected.depth_override());
            assert_eq!(wire.color, expected.color);
            assert_eq!(wire.aabb, expected.aabb);
            assert_eq!(wire.key_vertices, expected.key_vertices);
            assert_eq!(wire.snap_pts.len(), expected.snap_pts.len());
            for ((p, hint), (q, kind)) in wire.snap_pts.iter().zip(&expected.snap_pts) {
                assert_eq!(p, q);
                assert_eq!(std::mem::discriminant(hint), std::mem::discriminant(kind));
            }
            assert_eq!(wire.points.len(), expected.points.len());
            for (i, p) in wire.points.iter().enumerate() {
                assert_eq!(p.map(f32::to_bits), expected.points[i].map(f32::to_bits));
                assert_eq!(wire.points_low.get(i), expected.points_low.get(i));
            }
        }
    }
}

#[test]
fn repeated_small_nested_lines_fold_into_parent_batches() {
    let mut document = Document::new();
    let leaf = add_block(&mut document, "LEAF");
    for y in 0..6 {
        add_owned(
            &mut document,
            leaf,
            EntityType::Line(Line::from_points(
                Vector3::new(0.0, y as f64, 0.0),
                Vector3::new(1.0, y as f64, 0.0),
            )),
        );
    }

    let twig = add_block(&mut document, "TWIG");
    for x in 0..5 {
        add_owned(
            &mut document,
            twig,
            EntityType::Insert(Box::new(Insert::new("LEAF", Vector3::new(x as f64 * 2.0, 0.0, 0.0)))),
        );
    }

    let root = add_block(&mut document, "ROOT");
    for x in 0..100 {
        add_owned(
            &mut document,
            root,
            EntityType::Insert(Box::new(Insert::new("TWIG", Vector3::new(x as f64 * 20.0, 0.0, 0.0)))),
        );
    }

    let root_insert = Insert::new("ROOT", Vector3::ZERO);
    let root_handle = document
        .add_entity(EntityType::Insert(Box::new(root_insert.clone())))
        .unwrap();
    let cache = BlockCache::build(
        &document,
        BlockBuild::new(&crate::scene::slot_table::DrawDepthMap::default()),
    );
    let wires = expand_insert(
        &document,
        &cache,
        &root_insert,
        root_handle,
        &InsertDraw::new(
            crate::scene::convert::tess::BlockObjectStyle {
                color: [1.0; 4],
                aci: 0,
                pattern_length: 0.0,
                pattern: [0.0; 8],
                line_weight_px: 1.0,
                layer: InheritStyle {
                    color: [1.0; 4],
                    pat_len: 0.0,
                    pat: [0.0; 8],
                    lw_px: 1.0,
                    off: false,
                },
                layer_aci: 0,
                layer_plottable: true,
            },
            [0.0, 0.0, 0.0, 1.0],
        ),
    )
    .unwrap();

    let finite_points = wires
        .iter()
        .flat_map(|wire| &wire.points)
        .filter(|point| point[0].is_finite())
        .count();
    assert_eq!(finite_points, 6_000);
    assert_eq!(wires.len(), 1);
    assert!(wires[0].render_instance.is_none());
}

/// #4559: a new XDWGFADECTL redraws a reference at the new fade. A block
/// inserted twice is expanded once and its prototype reused; the fade is
/// baked into the prototype's colours, so its key must hold the ratio.
#[test]
fn a_new_xref_fade_reaches_a_reused_reference() {
    let mut document = Document::new();
    let xref = add_block(&mut document, "XR");
    for record in document.block_records.iter_mut() {
        if record.handle == xref {
            record.flags.is_xref = true;
        }
    }
    add_owned(
        &mut document,
        xref,
        EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0))),
    );
    let insert = Insert::new("XR", Vector3::ZERO);
    let handle = document.add_entity(EntityType::Insert(Box::new(insert.clone()))).unwrap();
    document
        .add_entity(EntityType::Insert(Box::new(Insert::new("XR", Vector3::new(5.0, 0.0, 0.0)))))
        .unwrap();
    let black = [0.0, 0.0, 0.0, 1.0];
    let cache = BlockCache::build(
        &document,
        BlockBuild {
            bg_color: black,
            ..BlockBuild::new(&crate::scene::slot_table::DrawDepthMap::default())
        },
    );
    let color_at = |xref_fade: i32| {
        let display_options = DisplayOptions { xref: xref_fade, ..Default::default() };
        let wires = expand_insert(
            &document,
            &cache,
            &insert,
            handle,
            &InsertDraw {
                is_xref: true,
                display_options,
                ..InsertDraw::new(
                    crate::scene::convert::tess::BlockObjectStyle {
                        color: [1.0; 4],
                        aci: 0,
                        pattern_length: 0.0,
                        pattern: [0.0; 8],
                        line_weight_px: 1.0,
                        layer: InheritStyle { color: [1.0; 4], pat_len: 0.0, pat: [0.0; 8], lw_px: 1.0, off: false },
                        layer_aci: 0,
                        layer_plottable: true,
                    },
                    black,
                )
            },
        )
        .unwrap();
        // A reused prototype comes back as a stub holding the shared wires.
        match wires[0].stub() {
            Some(stub) => stub.prototype[0].color,
            None => wires[0].color,
        }
    };
    let half = color_at(50);
    let more = color_at(80);
    assert!(more[0] < half[0], "fade 80 is darker on black than fade 50: {more:?} vs {half:?}");
    assert_eq!(color_at(50), half);
}

/// A block arrow drawn as a tapered polyline segment (width 250 → 0, as
/// AutoCAD drawings commonly make them) kept its taper only once
/// exploded: inside an INSERT it drew as a constant 250-wide band, a
/// rectangle. A constant wide polyline batched alongside keeps its band.
#[test]
fn tapered_polyline_keeps_its_taper_inside_an_insert() {
    use document::entities::{LwPolyline, LwVertex};
    use document::types::Vector2;

    let mut document = Document::new();
    let arrow = add_block(&mut document, "FLE");
    let mut tip = LwPolyline::new();
    let mut start = LwVertex::new(Vector2::new(0.0, 0.0));
    start.start_width = 250.0;
    tip.vertices = vec![start, LwVertex::new(Vector2::new(400.0, 0.0))];
    add_owned(&mut document, arrow, EntityType::LwPolyline(tip));
    let mut shaft =
        LwPolyline::from_points(vec![Vector2::new(0.0, 500.0), Vector2::new(400.0, 500.0)]);
    shaft.constant_width = 250.0;
    add_owned(&mut document, arrow, EntityType::LwPolyline(shaft));

    // Mirrored and scaled 5×, like the drawing's nested arrows.
    let insert = Insert::new("FLE", Vector3::ZERO).with_scale(-5.0, 5.0, 1.0);
    let handle = document
        .add_entity(EntityType::Insert(Box::new(insert.clone())))
        .unwrap();
    let cache = BlockCache::build(
        &document,
        BlockBuild::new(&crate::scene::slot_table::DrawDepthMap::default()),
    );
    let wires = expand_insert(
        &document,
        &cache,
        &insert,
        handle,
        &InsertDraw::new(
            crate::scene::convert::tess::BlockObjectStyle {
                color: [1.0; 4],
                aci: 0,
                pattern_length: 0.0,
                pattern: [0.0; 8],
                line_weight_px: 1.0,
                layer: InheritStyle {
                    color: [1.0; 4],
                    pat_len: 0.0,
                    pat: [0.0; 8],
                    lw_px: 1.0,
                    off: false,
                },
                layer_aci: 0,
                layer_plottable: true,
            },
            [0.0, 0.0, 0.0, 1.0],
        ),
    )
    .unwrap();

    // Width at each finite point, keyed by its (mirrored, scaled) position.
    let widths: Vec<([f32; 2], f32)> = wires
        .iter()
        .filter(|wire| wire.world_width > 0.0)
        .flat_map(|wire| {
            wire.points
                .iter()
                .enumerate()
                .filter(|(_, p)| p[0].is_finite())
                .map(move |(index, p)| {
                    let width = wire
                        .taper_widths
                        .get(index)
                        .copied()
                        .unwrap_or(wire.world_width);
                    ([p[0], p[1]], width)
                })
        })
        .collect();
    let width_at = |x: f32, y: f32| {
        widths
            .iter()
            .find(|(p, _)| (p[0] - x).abs() < 1.0e-3 && (p[1] - y).abs() < 1.0e-3)
            .map(|(_, width)| *width)
    };
    assert_eq!(width_at(0.0, 0.0), Some(1250.0), "arrow base: 250 × 5");
    assert_eq!(width_at(-2000.0, 0.0), Some(0.0), "arrow tip tapers to 0");
    assert_eq!(width_at(0.0, 2500.0), Some(1250.0), "constant band, start");
    assert_eq!(
        width_at(-2000.0, 2500.0),
        Some(1250.0),
        "constant band, end"
    );
}

#[test]
fn transform_tangent_ellipse_arc_negative_scale_and_rotation() {
    let ellipse_geom = TangentGeom::PlanarEllipse {
        center: [10.0, 20.0, 0.0],
        major_axis: [100.0, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
        minor_axis_ratio: 0.5,
        start_param: std::f64::consts::FRAC_PI_4,
        end_param: 3.0 * std::f64::consts::FRAC_PI_4,
    };

    // Negative scale (-1, -1, 1), negative rotation -45 deg, distant translation (7000, 5000, 0)
    let t = Transform::from_scaling(Vector3::new(-1.0, -1.0, 1.0))
        .then(&Transform::from_rotation(
            Vector3::UNIT_Z,
            -std::f64::consts::FRAC_PI_4,
        ))
        .then(&Transform::from_translation(Vector3::new(
            7000.0, 5000.0, 0.0,
        )));

    let transformed =
        transform_tangent(&ellipse_geom, &t).expect("transform_tangent should succeed");
    let TangentGeom::PlanarEllipse {
        center: c,
        major_axis: m,
        normal: n,
        minor_axis_ratio: ratio,
        start_param: s,
        end_param: _e,
    } = transformed
    else {
        panic!("Expected PlanarEllipse");
    };

    // Center must be transformed
    let expected_c = t.apply(Vector3::new(10.0, 20.0, 0.0));
    assert!((c[0] - expected_c.x).abs() < 1e-9);
    assert!((c[1] - expected_c.y).abs() < 1e-9);

    // Major axis length must be 100, ratio 0.5
    let m_vec = Vector3::new(m[0], m[1], m[2]);
    assert!((m_vec.length() - 100.0).abs() < 1e-9);
    assert!((ratio - 0.5).abs() < 1e-9);
    assert!((n[2] - 1.0).abs() < 1e-9);

    // Start and end points on the curve must match mathematical transformation of original start/end
    let orig_start_pt = Vector3::new(10.0, 20.0, 0.0)
        + Vector3::new(100.0, 0.0, 0.0) * (std::f64::consts::FRAC_PI_4).cos()
        + Vector3::new(0.0, 50.0, 0.0) * (std::f64::consts::FRAC_PI_4).sin();
    let expected_start_pt = t.apply(orig_start_pt);

    let new_v = Vector3::new(n[0], n[1], n[2]).cross(&m_vec) * ratio;
    let actual_start_pt = Vector3::new(c[0], c[1], c[2]) + m_vec * s.cos() + new_v * s.sin();

    assert!(
        (actual_start_pt - expected_start_pt).length() < 1e-9,
        "Start point mismatch: expected {expected_start_pt:?}, got {actual_start_pt:?}"
    );
}
