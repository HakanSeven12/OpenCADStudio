use super::*;
use document::entities::DimensionLinear;

#[test]
fn minsert_too_large_to_materialize_is_left_intact() {
    let mut doc = Document::new();
    let mut block = document::tables::BlockRecord::new("B1");
    block.handle = doc.allocate_handle();
    doc.block_records.add(block).unwrap();
    let mut insert = document::entities::Insert::new("B1", Vector3::new(0.0, 0.0, 0.0));
    insert.row_count = u16::MAX;
    insert.column_count = u16::MAX;
    assert!(explode_entity(&EntityType::Insert(Box::new(insert)), &doc).is_empty());
}

/// BURST makes a text of a constant attribute. The definition starts where
/// its tag does; the value, where saving works out.
#[test]
fn a_burst_constant_attribute_does_not_start_where_its_tag_did() {
    use document::entities::attribute_definition::HorizontalAlignment;
    let mut doc = Document::new();
    let at = Vector3::new(5.0, 5.0, 0.0);
    let mut number = AttributeDefinition::new("NUMBER".into(), String::new(), "7".into());
    number.flags.constant = true;
    number.horizontal_alignment = HorizontalAlignment::Center;
    number.alignment_point = at;
    number.insertion_point = Vector3::new(1.0, 5.0, 0.0);
    crate::entities::doc_edit::define_block_raw_doc(
        &mut doc,
        "BUBBLE",
        Vector3::ZERO,
        &[EntityType::AttributeDefinition(Box::new(number))],
    );
    let insert = EntityType::Insert(Box::new(document::entities::Insert::new("BUBBLE", Vector3::ZERO)));
    let burst = plan_burst(&[(Handle::new(1), &insert)], &doc);
    let [EntityType::Text(text)] = burst[0].1.as_slice() else {
        panic!("one text: {burst:?}");
    };
    assert_eq!(text.value, "7");
    assert_eq!((text.alignment_point, text.insertion_point), (Some(at), at));
}

/// A table comes apart into what it draws: its grid and its texts, turned and
/// placed with it, with or without a picture block.
#[test]
fn a_table_explodes_into_its_lines_and_texts() {
    let mut doc = Document::new();
    let mut table = document::entities::Table::new(Vector3::new(100.0, 50.0, 0.0), 2, 2);
    table.horizontal_direction = Vector3::new(0.0, 1.0, 0.0);
    table.common.layer = "0".into();
    table.common.color = document::types::Color::from_index(3);
    for (row, column, text) in [(0, 0, "A"), (0, 1, "B"), (1, 0, "C")] {
        table.set_cell_text(row, column, text);
    }
    let width: f64 = table.columns.iter().map(|column| column.width).sum();
    let height: f64 = table.rows.iter().map(|row| row.height).sum();
    let handle = doc.add_entity(EntityType::Table(Box::new(table))).unwrap();
    let check = |doc: &Document, case: &str| {
        let pieces = explode_entity(doc.get_entity(handle).unwrap(), doc);
        let mut texts: Vec<_> = pieces
            .iter()
            .filter_map(|piece| match piece {
                EntityType::MText(text) => Some(text.value.as_str()),
                _ => None,
            })
            .collect();
        texts.sort_unstable();
        assert_eq!(texts, ["A", "B", "C"], "{case}");
        let ends: Vec<Vector3> = pieces
            .iter()
            .filter_map(|piece| match piece {
                EntityType::Line(line) => Some([line.start, line.end]),
                _ => None,
            })
            .flatten()
            .collect();
        // Three lines each way, and not the unseen point of the picture.
        assert_eq!(ends.len(), 12, "{case}");
        // Turned a quarter: its columns run up and its rows to the right.
        let span = |of: fn(&Vector3) -> f64| {
            let values = ends.iter().map(of);
            (values.clone().fold(f64::MAX, f64::min), values.fold(f64::MIN, f64::max))
        };
        let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() + (a.1 - b.1).abs() < 1e-9;
        assert!(near(span(|p| p.x), (100.0, 100.0 + height)), "{case}");
        assert!(near(span(|p| p.y), (50.0, 50.0 + width)), "{case}");
        for piece in &pieces {
            assert_eq!(piece.common().color, document::types::Color::from_index(3), "{case}");
            assert!(piece.common().handle.is_null(), "{case}");
        }
    };
    let blocks = doc.block_records.iter().count();
    check(&doc, "from its cells");
    assert_eq!(doc.block_records.iter().count(), blocks);
    assert!(doc.build_table_block(handle, Vec::new()).is_some());
    check(&doc, "from its picture");
}

/// A pattern hatch explodes into its pattern lines on the hatch plane,
/// inside the boundary; a solid fill does not explode.
#[test]
fn pattern_hatch_explodes_to_clipped_lines() {
    use document::entities::hatch::{BoundaryEdge, BoundaryPath, HatchPatternLine, LineEdge};
    use document::types::Vector2;
    let mut path = BoundaryPath::new();
    for (s, e) in [((0.0, 0.0), (10.0, 0.0)), ((10.0, 0.0), (10.0, 10.0))]
        .into_iter()
        .chain([((10.0, 10.0), (0.0, 10.0)), ((0.0, 10.0), (0.0, 0.0))])
    {
        path.edges.push(BoundaryEdge::Line(LineEdge {
            start: Vector2::new(s.0, s.1),
            end: Vector2::new(e.0, e.1),
        }));
    }
    let mut hatch = document::entities::Hatch::new();
    hatch.paths.push(path);
    hatch.elevation = 3.0;
    hatch.common.layer = "HATCH".into();
    let doc = Document::new();
    assert!(explode_entity(&EntityType::Hatch(Box::new(hatch.clone())), &doc).is_empty());

    hatch.is_solid = false;
    hatch.pattern.name = "ANSI31".into();
    hatch.pattern.lines = vec![HatchPatternLine {
        angle: std::f64::consts::FRAC_PI_4,
        base_point: Vector2::new(0.0, 0.0),
        offset: Vector2::new(-1.0, 1.0),
        dash_lengths: vec![],
    }];
    let pieces = explode_entity(&EntityType::Hatch(Box::new(hatch)), &doc);
    assert!(pieces.len() > 5);
    for piece in &pieces {
        let EntityType::Line(line) = piece else {
            panic!("hatch exploded into a non-line");
        };
        assert_eq!(line.common.layer, "HATCH");
        for p in [line.start, line.end] {
            assert!((p.z - 3.0).abs() < 1e-9);
            assert!((-1e-6..=10.0 + 1e-6).contains(&p.x));
            assert!((-1e-6..=10.0 + 1e-6).contains(&p.y));
        }
    }
}

/// Two loops side by side, the second starting on the first one's edge
/// (an outer-style fill split along a shared edge): both halves keep
/// their pattern lines.
#[test]
fn pattern_hatch_of_touching_loops_explodes_both_loops() {
    use document::entities::hatch::{
        BoundaryEdge, BoundaryPath, HatchPatternLine, HatchStyleType, LineEdge,
    };
    use document::types::Vector2;
    let square = |y0: f64| {
        let mut path = BoundaryPath::new();
        let corners = [(0.0, y0), (10.0, y0), (10.0, y0 + 10.0), (0.0, y0 + 10.0)];
        for i in 0..4 {
            let (s, e) = (corners[i], corners[(i + 1) % 4]);
            path.edges.push(BoundaryEdge::Line(LineEdge {
                start: Vector2::new(s.0, s.1),
                end: Vector2::new(e.0, e.1),
            }));
        }
        path
    };
    let mut hatch = document::entities::Hatch::new();
    hatch.paths = vec![square(0.0), square(10.0)];
    hatch.style = HatchStyleType::Outer;
    hatch.is_solid = false;
    hatch.pattern.name = "LINES".into();
    hatch.pattern.lines = vec![HatchPatternLine {
        angle: 0.0,
        base_point: Vector2::new(0.0, 0.5),
        offset: Vector2::new(0.0, 1.0),
        dash_lengths: vec![],
    }];
    let pieces = explode_entity(&EntityType::Hatch(Box::new(hatch)), &Document::new());
    let ys: Vec<f64> = pieces
        .iter()
        .map(|piece| match piece {
            EntityType::Line(line) => line.start.y,
            _ => panic!("hatch exploded into a non-line"),
        })
        .collect();
    let upper = ys.iter().filter(|y| **y > 10.0).count();
    let lower = ys.iter().filter(|y| **y < 10.0).count();
    assert_eq!((lower, upper), (10, 10), "{ys:?}");
}

/// A reference standing at an angle in an unevenly scaled block: no block reference
/// has that skewed shape, so its objects come out, where they were drawn. At a
/// right angle, or in an even scale, it stays a reference.
#[test]
fn a_nested_block_skewed_by_the_outer_one_explodes_into_its_objects() {
    use document::entities::{Insert, Line};
    let mut doc = Document::new();
    let line = |x: f64, y: f64| {
        EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(x, y, 0.0)))
    };
    let raw = crate::entities::doc_edit::define_block_raw_doc;
    raw(&mut doc, "INNER", Vector3::ZERO, &[line(5.0, 0.0), line(0.0, 3.0)]);
    // One level more: the skew reaches a reference that is itself level.
    let level = EntityType::Insert(Box::new(Insert::new("INNER", Vector3::ZERO)));
    raw(&mut doc, "MIDDLE", Vector3::ZERO, &[level]);
    let ends = |block: &str, turn: f64, scale: f64, columns: u16, doc: &mut Document| {
        let mut nested = Insert::new(block, Vector3::new(3.0, 2.0, 0.0));
        nested.rotation = turn.to_radians();
        nested.column_count = columns;
        nested.column_spacing = 10.0;
        let name = format!("OUTER-{block}-{turn}-{scale}-{columns}");
        raw(doc, &name, Vector3::ZERO, &[EntityType::Insert(Box::new(nested))]);
        let mut outer = Insert::new(&name, Vector3::ZERO);
        outer.set_x_scale(2.0);
        outer.set_y_scale(scale);
        outer.set_z_scale(scale);
        let pieces = explode_entity(&EntityType::Insert(Box::new(outer)), doc);
        pieces
            .iter()
            .map(|piece| match piece {
                EntityType::Line(line) => Some((line.start, line.end)),
                EntityType::Insert(_) => None,
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>()
    };
    let (sin, cos) = 30f64.to_radians().sin_cos();
    // Where the outer block, twice as wide, shows a point of the nested one.
    let shown = |x: f64, y: f64| {
        Vector3::new(2.0 * (3.0 + x * cos - y * sin), 2.0 + x * sin + y * cos, 0.0)
    };
    for block in ["INNER", "MIDDLE"] {
        let got = ends(block, 30.0, 1.0, 2, &mut doc);
        let want = [(0.0, 5.0, 0.0), (0.0, 0.0, 3.0), (10.0, 15.0, 0.0), (10.0, 10.0, 3.0)]
            .map(|(from, x, y)| (shown(from, 0.0), shown(x, y)));
        assert_eq!(got.len(), want.len(), "{block}: {got:?}");
        for (got, want) in got.iter().zip(want) {
            let (start, end) = got.expect("a line");
            assert!(
                start.distance(&want.0) < 1e-9 && end.distance(&want.1) < 1e-9,
                "{block}: {got:?}, drawn at {want:?}"
            );
        }
        assert_eq!(ends(block, 90.0, 1.0, 1, &mut doc), [None], "at a right angle");
        assert_eq!(ends(block, 30.0, 2.0, 1, &mut doc), [None], "in an even scale");
    }
}

/// The attribute values of such a reference stay, as text; a block that may not be
/// exploded stays a reference.
#[test]
fn a_skewed_nested_block_keeps_its_attribute_values() {
    use document::entities::Insert;
    let mut doc = Document::new();
    let raw = crate::entities::doc_edit::define_block_raw_doc;
    let tag = AttributeDefinition::new("NUMBER".into(), String::new(), "?".into());
    raw(&mut doc, "INNER", Vector3::ZERO, &[EntityType::AttributeDefinition(Box::new(tag))]);
    let mut nested = Insert::new("INNER", Vector3::ZERO);
    nested.rotation = 0.5;
    nested.attributes.push(AttributeEntity::new("NUMBER".into(), "7".into()));
    raw(&mut doc, "OUTER", Vector3::ZERO, &[EntityType::Insert(Box::new(nested))]);
    let mut outer = Insert::new("OUTER", Vector3::ZERO);
    outer.set_x_scale(2.0);
    let outer = EntityType::Insert(Box::new(outer));
    let pieces = explode_entity(&outer, &doc);
    let [EntityType::Text(text)] = pieces.as_slice() else {
        panic!("one text: {pieces:?}");
    };
    assert_eq!(text.value, "7");
    doc.block_records.get_mut("INNER").unwrap().explodable = false;
    assert!(matches!(explode_entity(&outer, &doc).as_slice(), [EntityType::Insert(_)]));
}

/// EXPLODE resolves ByBlock transparency and linetype on the children it
/// produces, the same way the render path does, so an exploded entity does
/// not keep a ByBlock sentinel that nothing downstream resolves.
#[test]
fn explode_resolves_byblock_transparency_and_linetype() {
    let mut doc = Document::new();

    let mut block = BlockRecord::new("BYBLOCK_STYLE");
    block.handle = doc.allocate_handle();

    let mut child = document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    );
    child.common.color = document::types::Color::ByBlock;
    child.common.transparency = document::types::Transparency::ByBlock;
    child.common.linetype = "ByBlock".to_string();
    let child_handle = doc.add_entity(EntityType::Line(child)).unwrap();
    block.entity_handles.push(child_handle);
    doc.block_records.add(block).unwrap();

    let mut insert =
        document::entities::Insert::new("BYBLOCK_STYLE", Vector3::new(0.0, 0.0, 0.0));
    insert.common.color = document::types::Color::from_index(1);
    insert.common.transparency = document::types::Transparency::new(96);
    insert.common.linetype = "DASHED".to_string();

    let out = explode_entity(&EntityType::Insert(Box::new(insert)), &doc);
    assert_eq!(out.len(), 1, "the block's one child should come out");

    let c = out[0].common();
    assert_eq!(c.color, document::types::Color::from_index(1));
    assert_eq!(
        c.transparency,
        document::types::Transparency::new(96),
        "ByBlock transparency should take the insert's value"
    );
    assert_eq!(
        c.linetype, "DASHED",
        "ByBlock linetype should take the insert's linetype"
    );
}

/// A child that already names its own transparency/linetype keeps them;
/// only the ByBlock sentinel is replaced.
#[test]
fn explode_keeps_explicit_child_transparency_and_linetype() {
    let mut doc = Document::new();

    let mut block = BlockRecord::new("EXPLICIT_STYLE");
    block.handle = doc.allocate_handle();

    let mut child = document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    );
    child.common.transparency = document::types::Transparency::new(25);
    child.common.linetype = "CONTINUOUS".to_string();
    let child_handle = doc.add_entity(EntityType::Line(child)).unwrap();
    block.entity_handles.push(child_handle);
    doc.block_records.add(block).unwrap();

    let mut insert =
        document::entities::Insert::new("EXPLICIT_STYLE", Vector3::new(0.0, 0.0, 0.0));
    insert.common.transparency = document::types::Transparency::new(96);
    insert.common.linetype = "DASHED".to_string();

    let out = explode_entity(&EntityType::Insert(Box::new(insert)), &doc);
    assert_eq!(out.len(), 1);

    let c = out[0].common();
    assert_eq!(
        c.transparency,
        document::types::Transparency::new(25),
        "an explicit child transparency must survive"
    );
    assert_eq!(
        c.linetype, "CONTINUOUS",
        "an explicit child linetype must survive"
    );
}

/// The flag, not an empty definition, decides: the same block with one
/// line inside explodes when `explodable` is set and stays whole when it
/// is cleared.
#[test]
fn unexplodable_block_is_not_exploded() {
    fn explode_once(explodable: bool) -> Vec<EntityType> {
        let mut doc = Document::new();
        let mut block = document::tables::BlockRecord::new("NO_EXPLODE");
        block.handle = doc.allocate_handle();
        block.explodable = explodable;
        let child = doc
            .add_entity(EntityType::Line(document::entities::Line::from_points(
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(10.0, 0.0, 0.0),
            )))
            .unwrap();
        block.entity_handles.push(child);
        doc.block_records.add(block).unwrap();

        let insert = document::entities::Insert::new("NO_EXPLODE", Vector3::new(0.0, 0.0, 0.0));
        explode_entity(&EntityType::Insert(Box::new(insert)), &doc)
    }

    assert_eq!(
        explode_once(true).len(),
        1,
        "the definition holds one line, so an explodable block has something to give"
    );
    assert!(
        explode_once(false).is_empty(),
        "clearing the flag is what stops the explosion"
    );
}

/// A dimension created without a geometry block gets a real `*D` block on
/// bake, its `block_name` resolves to that block, and a second bake is a
/// no-op (already has a valid block).
#[test]
fn bakes_block_for_blockless_dimension_and_is_idempotent() {
    let mut doc = Document::new();

    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    d.definition_point = Vector3::new(0.0, 5.0, 0.0);
    d.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
    // block_name is left empty — exactly what OCS-created dimensions carry.
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .unwrap();

    bake_dimension_blocks(&mut doc);

    let block_name = match doc.get_entity(handle) {
        Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
        _ => panic!("dimension missing"),
    };
    assert!(!block_name.trim().is_empty(), "block_name should be set");
    assert!(
        doc.block_records.get(&block_name).is_some(),
        "baked block must exist in the block table"
    );

    // Second pass must not create another block for the same dimension.
    let before = doc.block_records.len();
    bake_dimension_blocks(&mut doc);
    assert_eq!(
        doc.block_records.len(),
        before,
        "a dimension that already owns a block must not be re-baked"
    );
}

/// An annotative dimension's saved picture is drawn at its scale (text =
/// DIMTXT × 100 at 1:100, in any drawing units), and a picture saved at
/// 1:1 by an earlier version is not drawn: the dimension is rebuilt
/// (#2457, #2542).
#[test]
fn annotative_dimension_picture_follows_its_scale() {
    let mut doc = Document::new();
    doc.header.insertion_units = 6; // metres
    let mut style = document::tables::DimStyle::new("ANNO");
    style.annotative = true;
    style.dimscale = 0.0;
    style.dimtxt = 2.5;
    doc.dim_styles.add(style).unwrap();
    let scale = doc.allocate_handle();
    let mut scale_object = document::objects::Scale::new("1:100", 1.0, 100.0);
    scale_object.handle = scale;
    doc.objects.insert(scale, document::objects::ObjectType::Scale(scale_object));
    doc.header.current_annotation_scale = "1:100".into();

    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    d.definition_point = Vector3::new(0.0, 5.0, 0.0);
    d.base.style_name = "ANNO".into();
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .unwrap();
    crate::scene::annotative::set_entity_annotative(&mut doc, handle, true);
    assert!(crate::entities::annotative::create_annotation_context(&mut doc, handle, scale));

    bake_dimension_blocks(&mut doc);
    let block = match doc.get_entity(handle) {
        Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
        _ => panic!("dimension missing"),
    };
    let text_height = |doc: &Document| {
        let record = doc.block_records.get(&block).unwrap();
        record
            .entity_handles
            .iter()
            .find_map(|h| match doc.get_entity(*h) {
                Some(EntityType::Text(t)) => Some(t.height),
                Some(EntityType::MText(t)) => Some(t.height),
                _ => None,
            })
            .unwrap()
    };
    assert!((text_height(&doc) - 250.0).abs() < 1e-6, "picture text {}", text_height(&doc));
    let entity = doc.get_entity(handle).unwrap().clone();
    let drawn = |doc: &Document| {
        crate::entities::block_ref::entity_render_block_uses(doc, &entity, 100.0)
            .iter()
            .any(|u| u.active)
    };
    assert!(drawn(&doc), "a picture at its scale is drawn");

    // A picture saved at 1:1 (text 2.5) is rebuilt instead.
    let record = doc.block_records.get(&block).unwrap().clone();
    for h in &record.entity_handles {
        match doc.get_entity_mut(*h) {
            Some(EntityType::Text(t)) => t.height = 2.5,
            Some(EntityType::MText(t)) => t.height = 2.5,
            _ => {}
        }
    }
    assert!(!drawn(&doc), "a picture at 1:1 is not drawn");
}

/// A dimension with a scale representation drawn by a block nothing else
/// names, as a second annotation scale of a saved drawing has.
fn dimension_with_represented_block(doc: &mut Document) -> Handle {
    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    d.definition_point = Vector3::new(0.0, 5.0, 0.0);
    d.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .unwrap();
    bake_dimension_blocks(doc);

    let block = doc.allocate_handle();
    let mut record = document::tables::BlockRecord::new("*D2");
    record.handle = block;
    doc.block_records.add(record).unwrap();

    let scale = doc.allocate_handle();
    let mut scale_object = document::objects::Scale::new("1:100", 1.0, 100.0);
    scale_object.handle = scale;
    doc.objects
        .insert(scale, document::objects::ObjectType::Scale(scale_object));
    assert!(crate::entities::annotative::create_annotation_context(
        doc, handle, scale
    ));
    for object in doc.objects.values_mut() {
        if let document::objects::ObjectType::ObjectContextData(leaf) = object {
            if let document::objects::ObjectContextKind::Dim(context) = &mut leaf.kind {
                if leaf.scale == scale {
                    context.block = block;
                }
            }
        }
    }
    handle
}

#[test]
fn baking_keeps_the_block_of_a_scale_representation() {
    let mut doc = Document::new();
    dimension_with_represented_block(&mut doc);
    bake_dimension_blocks(&mut doc);
    assert!(doc.block_records.get("*D2").is_some());
}

#[test]
fn a_saved_scale_representation_names_its_block() {
    let mut doc = Document::new();
    dimension_with_represented_block(&mut doc);
    let bytes = crate::io::save_to_bytes(&doc, "dxf", doc.version).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let names: Vec<&str> = (1..lines.len())
        .filter(|&at| lines[at].ends_with("OBJECTCONTEXTDATA_CLASS") && lines[at - 1] == "0")
        .filter_map(|start| {
            (start + 1..lines.len() - 1)
                .step_by(2)
                .take_while(|&code| lines[code] != "0")
                .find(|&code| lines[code] == "2")
                .map(|code| lines[code + 1])
        })
        .collect();
    assert!(names.contains(&"*D2"), "{names:?}");
}

#[test]
fn baking_still_drops_a_dimension_block_nothing_refers_to() {
    let mut doc = Document::new();
    dimension_with_represented_block(&mut doc);
    let mut record = document::tables::BlockRecord::new("*D3");
    record.handle = doc.allocate_handle();
    doc.block_records.add(record).unwrap();
    bake_dimension_blocks(&mut doc);
    assert!(doc.block_records.get("*D3").is_none());
}

#[test]
fn a_baked_dimension_block_ends_after_its_body() {
    let mut doc = Document::new();
    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    d.definition_point = Vector3::new(0.0, 5.0, 0.0);
    d.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .unwrap();

    bake_dimension_blocks(&mut doc);

    let block_name = match doc.get_entity(handle) {
        Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
        _ => panic!("dimension missing"),
    };
    let record = doc
        .block_records
        .get(&block_name)
        .expect("the baked block exists");
    let marker = record.block_entity_handle.value();
    let end = record.block_end_handle.value();
    let body: Vec<_> = record
        .entity_handles
        .iter()
        .map(|handle| handle.value())
        .collect();
    assert!(
        body.iter().all(|handle| *handle > marker),
        "body handles follow the BLOCK marker: {body:?}"
    );
    assert!(
        end > *body.iter().max().expect("the baked block has geometry"),
        "the ENDBLK handle follows the body: marker {marker}, body {body:?}, end {end}"
    );
}

/// Baking a blockless dimension resets its group-12 insertion point to the
/// origin. OCS's commands seed it with the text anchor; left non-zero, a
/// reader that positions the absolute-WCS block by that point draws the
/// dimension shifted. Regression test for #181.
#[test]
fn bake_zeroes_insertion_point() {
    let mut doc = Document::new();

    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    d.definition_point = Vector3::new(0.0, 5.0, 0.0);
    d.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
    // Exactly what OCS-created dimensions carry: insertion == text anchor.
    d.base.insertion_point = d.base.text_middle_point;
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .unwrap();

    bake_dimension_blocks(&mut doc);

    let ins = match doc.get_entity(handle) {
        Some(EntityType::Dimension(d)) => d.base().insertion_point,
        _ => panic!("dimension missing"),
    };
    assert_eq!(
        ins,
        Vector3::new(0.0, 0.0, 0.0),
        "baked dimension must carry a zero insertion point (#181)"
    );
}

/// Invalidating a baked dimension removes its `*D` block record AND the
/// sub-entities it owned (no orphans), and clears `block_name` so the next
/// save re-bakes a fresh block. Guards the stale-export fix for #181.
#[test]
fn invalidate_removes_block_and_leaves_no_orphan() {
    let mut doc = Document::new();

    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    d.definition_point = Vector3::new(0.0, 5.0, 0.0);
    d.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .unwrap();

    bake_dimension_blocks(&mut doc);
    let block_name = match doc.get_entity(handle) {
        Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
        _ => panic!("dimension missing"),
    };
    assert!(!block_name.trim().is_empty());
    let owned: Vec<Handle> = doc
        .block_records
        .get(&block_name)
        .unwrap()
        .entity_handles
        .clone();
    assert!(!owned.is_empty(), "baked block should own sub-entities");

    invalidate_dim_block(&mut doc, handle);

    // block_name cleared → the dimension is pending again.
    match doc.get_entity(handle) {
        Some(EntityType::Dimension(d)) => {
            assert!(
                d.base().block_name.trim().is_empty(),
                "block_name must be cleared"
            );
        }
        _ => panic!("dimension missing"),
    }
    // Block record gone.
    assert!(
        doc.block_records.get(&block_name).is_none(),
        "stale block record must be removed"
    );
    // No orphaned sub-entities left behind.
    for h in owned {
        assert!(
            doc.get_entity(h).is_none(),
            "sub-entity {h:?} of the dropped block leaked"
        );
    }

    // A fresh bake re-creates a block, so the round-trip stays valid.
    bake_dimension_blocks(&mut doc);
    let rebaked = match doc.get_entity(handle) {
        Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
        _ => panic!("dimension missing"),
    };
    assert!(
        !rebaked.trim().is_empty(),
        "re-bake must assign a new block"
    );
}

// Collect the line segments baked into the dimension's `*D` block.
fn baked_segments(doc: &Document, block_name: &str) -> Vec<(Vector3, Vector3)> {
    let rec = doc.block_records.get(block_name).expect("block record");
    doc.entities()
        .filter_map(|e| match e {
            EntityType::Line(l) if l.common.owner_handle == rec.handle => {
                Some((l.start, l.end))
            }
            _ => None,
        })
        .collect()
}

// A horizontal (rotation = 0) linear dimension whose two measured points sit
// at *different* heights must still bake a level dimension line — both
// extension origins project onto the same line. Regression test for #181,
// where a shared offset tilted the dimension line.
#[test]
fn dimension_line_pieces_join_only_where_nothing_breaks_them() {
    let p = |x: f32, y: f32| [x, y, 0.0];
    // Halves built toward the middle, from each end.
    assert_eq!(
        super::dimension::join_collinear(vec![(p(0.0, 3.0), p(5.0, 3.0)), (p(10.0, 3.0), p(5.0, 3.0))]),
        vec![(p(0.0, 3.0), p(10.0, 3.0))]
    );
    // A gap left for the text stays.
    let gap = vec![(p(0.0, 3.0), p(4.0, 3.0)), (p(6.0, 3.0), p(10.0, 3.0))];
    assert_eq!(super::dimension::join_collinear(gap.clone()), gap);
    // A corner, as at a jog, stays.
    let corner = vec![(p(0.0, 0.0), p(5.0, 0.0)), (p(5.0, 0.0), p(6.0, 1.0))];
    assert_eq!(super::dimension::join_collinear(corner.clone()), corner);
}

#[test]
fn linear_dim_line_stays_level_over_sloped_points() {
    let mut doc = Document::new();
    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 5.0, 0.0));
    d.rotation = 0.0;
    d.definition_point = Vector3::new(0.0, 8.0, 0.0);
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .unwrap();
    bake_dimension_blocks(&mut doc);
    let name = match doc.get_entity(handle) {
        Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
        _ => panic!("dimension missing"),
    };
    // The dimension line is the level pieces (text centred on it, as
    // DIMTAD 0 puts it, leaves a gap): together they span both x extents
    // at the definition-point level (y = 8).
    let pieces: Vec<_> = baked_segments(&doc, &name)
        .into_iter()
        .filter(|(a, b)| (a.y - b.y).abs() < 1e-6)
        .collect();
    let lo = pieces.iter().map(|(a, b)| a.x.min(b.x)).fold(f64::INFINITY, f64::min);
    let hi = pieces.iter().map(|(a, b)| a.x.max(b.x)).fold(f64::NEG_INFINITY, f64::max);
    assert!(lo.abs() < 1e-6 && (hi - 10.0).abs() < 1e-6, "dimension line segment from 0 to 10, got {pieces:?}");
    assert!(
        pieces.iter().all(|(a, _)| (a.y - 8.0).abs() < 1e-6),
        "dimension line must be level at y=8, got {pieces:?}"
    );
}

// A linear dimension bakes closed FILLED arrowheads (SOLID entities), not
// generic open strokes — so a saved+reloaded dim keeps the style's arrow
// type. (Default style: DIMTSZ=0 -> arrows, two of them.)
#[test]
fn linear_dim_bakes_filled_arrowheads() {
    let mut doc = Document::new();
    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    d.definition_point = Vector3::new(0.0, 5.0, 0.0);
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .unwrap();
    bake_dimension_blocks(&mut doc);
    let name = match doc.get_entity(handle) {
        Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
        _ => panic!("dimension missing"),
    };
    let rec = doc.block_records.get(&name).expect("block");
    let solids = doc
        .entities()
        .filter(|e| matches!(e, EntityType::Solid(s) if s.common.owner_handle == rec.handle))
        .count();
    assert_eq!(
        solids, 2,
        "expected 2 filled (SOLID) arrowheads, got {solids}"
    );
}

/// The deviations of DIMTOL are in the saved picture, as they are on
/// screen, from the style and from an override (#5854).
#[test]
fn a_tolerance_is_baked_beside_the_measurement() {
    use document::xdata::XDataValue::{Integer16, Real};
    for overridden in [false, true] {
        let mut doc = Document::new();
        let mut dim = document::entities::DimensionLinear::new(
            Vector3::ZERO,
            Vector3::new(40.0, 0.0, 0.0),
        );
        dim.definition_point = Vector3::new(40.0, 10.0, 0.0);
        dim.base.text_middle_point = Vector3::new(20.0, 10.0, 0.0);
        dim.base.actual_measurement = 40.0;
        if overridden {
            for (code, value) in [(71, Integer16(1)), (47, Real(0.0)), (48, Real(0.03))] {
                crate::entities::dim_override::set_on_common(
                    &mut dim.base.common,
                    code,
                    Some(value),
                );
            }
        } else {
            let name = dim.base.style_name.clone();
            let style = doc.dim_styles.get_mut(&name).expect("the dimension's style");
            (style.dimtol, style.dimtp, style.dimtm) = (true, 0.0, 0.03);
        }
        let texts: Vec<String> = explode_dimension(&Dimension::Linear(dim), &doc)
            .into_iter()
            .filter_map(|entity| match entity {
                EntityType::Text(text) => Some(text.value),
                EntityType::MText(text) => Some(text.value.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(texts.len(), 2, "{texts:?}");
        assert!(texts[0].starts_with("\\A1;40") && texts[1].contains("03"), "{texts:?}");
    }
}

// An angular dimension must bake its swept ARC (not just two rays), else a
// saved+reloaded angular dim collapses to a V. The block should carry the
// two extension lines and a true arc, whatever chords the layout has.
#[test]
fn angular_dim_bakes_an_arc() {
    use document::entities::DimensionAngular3Pt;
    let mut doc = Document::new();
    let mut d = DimensionAngular3Pt::new(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
        Vector3::new(0.0, 10.0, 0.0),
    );
    d.definition_point = Vector3::new(5.0, 5.0, 0.0); // arc location
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Angular3Pt(d))))
        .unwrap();
    bake_dimension_blocks(&mut doc);
    let name = match doc.get_entity(handle) {
        Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
        _ => panic!("dimension missing"),
    };
    let rec = doc.block_records.get(&name).expect("block");
    let arcs: Vec<_> = doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Arc(arc) if arc.common.owner_handle == rec.handle => Some(arc),
            _ => None,
        })
        .collect();
    assert!(!arcs.is_empty());
    for arc in arcs {
        assert_eq!((arc.center, arc.radius), (Vector3::ZERO, 50.0_f64.sqrt()));
        assert!(arc.start_angle > 0.0 && arc.end_angle < std::f64::consts::FRAC_PI_2);
    }
    assert!(baked_segments(&doc, &name).len() <= 2, "chords left in the block");
}

#[test]
fn two_line_angular_limits_survive_dxf_save_and_reopen() {
    let mut doc = Document::new();
    let style = doc.dim_styles.get_mut("Standard").unwrap();
    style.dimlim = true;
    style.dimtp = 1.0;
    style.dimtm = 2.0;
    style.dimadec = 0;
    style.dimtad = 0;
    style.dimtix = true;
    style.dimtxt = 0.4;
    style.dimasz = 0.2;
    style.dimexo = 0.25;
    style.dimexe = 0.75;
    let vertex = Vector3::new(1_000_000.125, 4_000_000.375, 0.0);
    let on_ray = |degrees: f64, radius: f64| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        vertex + Vector3::new(radius * cos, radius * sin, 0.0)
    };
    let mut angular = document::entities::DimensionAngular2Ln::new(
        vertex,
        on_ray(0.0, 2.0),
        on_ray(45.0, 3.0),
    );
    angular.base.definition_point = angular.definition_point;
    angular.dimension_arc = on_ray(22.5, 8.0);
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Angular2Ln(
            angular,
        ))))
        .unwrap();
    let file = tempfile::Builder::new()
        .suffix(".dxf")
        .tempfile()
        .unwrap()
        .into_temp_path();
    crate::io::save_as_version(&doc, &file, document::DxfVersion::AC1024).unwrap();
    let loaded = crate::io::load_file(&file).unwrap();
    let Some(EntityType::Dimension(dim)) = loaded.get_entity(handle) else {
        panic!("missing reopened angular dimension");
    };
    let block = &dim.base().block_name;
    let owner = loaded.block_records.get(block).unwrap().handle;
    let parts = || {
        loaded
            .entities()
            .filter(|e| e.common().owner_handle == owner)
    };
    assert_eq!(
        parts()
            .filter(|e| matches!(e, EntityType::Solid(_)))
            .count(),
        2
    );
    let label = parts()
        .find_map(|e| match e {
            EntityType::MText(t) => Some(t),
            _ => None,
        })
        .expect("stacked limits");
    assert!(
        label.value.contains("46") && label.value.contains("43") && label.value.contains("\\S")
    );
    assert!(
        label.insertion_point.distance(&on_ray(22.5, 8.0)) < 1e-4,
        "label drifted from the middle of its arc"
    );
    let lines = baked_segments(&loaded, block);
    for (angle, length) in [(0.0, 2.0), (45.0, 3.0)] {
        assert!(
            lines
                .iter()
                .any(|(a, b)| a.distance(&on_ray(angle, length + 0.25)) < 1e-4
                    && b.distance(&on_ray(angle, 8.75)) < 1e-4),
            "missing extension gap or overhang at {angle} degrees"
        );
    }
    // The arc remains on both sides of the text, with a gap at its centre.
    let mut arcs: Vec<_> = parts()
        .filter_map(|e| match e {
            EntityType::Arc(a) => Some((a.start_angle.to_degrees(), a.end_angle.to_degrees(), a)),
            _ => None,
        })
        .collect();
    arcs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let [(from, gap, first), (resume, to, _)] = arcs[..] else {
        panic!("one arc on each side of the label: {arcs:?}");
    };
    assert!(first.center.distance(&vertex) < 1e-9 && (first.radius - 8.0).abs() < 1e-9);
    // It ends where the arrows begin.
    assert!(from > 0.1 && to < 44.9, "{from} {to}");
    for edge in [gap, resume] {
        assert!(on_ray(edge, 8.0).distance(&label.insertion_point) > 0.15, "arc crosses the limits");
    }
    assert!(gap < 22.5 && resume > 22.5);
    // The points it was made from, on the layer that does not plot.
    let points: Vec<_> = parts().filter(|e| matches!(e, EntityType::Point(_))).collect();
    assert!(points.len() >= 4 && points.iter().all(|p| p.common().layer == "Defpoints"));
    assert!(loaded.layers.get("Defpoints").is_some_and(|layer| !layer.is_plottable));
}

#[test]
fn two_line_angular_covered_side_preserves_other_extension_linetype() {
    let mut doc = Document::new();
    let mut linetype = document::tables::LineType::new("SecondExtension");
    linetype.handle = doc.allocate_handle();
    let style_handle = linetype.handle;
    doc.line_types.add(linetype).unwrap();
    let style = doc.dim_styles.get_mut("Standard").unwrap();
    style.dimltex2_handle = style_handle;
    style.dimexo = 0.25;
    style.dimexe = 0.5;
    let mut angular = document::entities::DimensionAngular2Ln::new(
        Vector3::ZERO,
        Vector3::new(10.0, 0.0, 0.0),
        Vector3::new(0.0, 2.0, 0.0),
    );
    angular.dimension_arc = Vector3::new(3.0, 4.0, 0.0);
    let parts = explode_dimension(&Dimension::Angular2Ln(angular), &doc);
    let lines: Vec<_> = parts
        .iter()
        .filter_map(|part| match part {
            EntityType::Line(line) => Some(line),
            _ => None,
        })
        .collect();
    // The arc at radius five crosses the horizontal measured segment.
    assert!(!lines.iter().any(|line| line.start.y.abs() < 1e-5
        && line.end.y.abs() < 1e-5
        && line.start.distance(&line.end) > 1.0));
    let extension = lines
        .iter()
        .find(|line| {
            line.start.distance(&Vector3::new(0.0, 2.25, 0.0)) < 1e-5
                && line.end.distance(&Vector3::new(0.0, 5.5, 0.0)) < 1e-5
        })
        .unwrap();
    assert_eq!(extension.common.linetype_handle, Some(style_handle));
}

#[test]
fn moved_diameter_leader_survives_dxf_save_and_reopen() {
    let mut doc = Document::new();
    let style = doc.dim_styles.get_mut("Standard").unwrap();
    style.dimtmove = 1;
    style.dimtofl = false;
    style.dimtoh = true;
    style.dimtad = 0;
    style.dimasz = 0.15;
    style.dimtxt = 0.1;
    let tip = Vector3::new(1.0, 0.0, 0.0);
    let elbow = Vector3::new(3.0, 2.0, 0.0);
    let mut d = document::entities::DimensionDiameter::new(tip, Vector3::new(-1.0, 0.0, 0.0));
    d.base.text_user_positioned = true;
    d.base.text_middle_point = elbow;
    d.leader_length = 0.0;
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Diameter(d))))
        .unwrap();

    let path =
        std::env::temp_dir().join(format!("ocs_diameter_leader_{}.dxf", std::process::id()));
    crate::io::save_as_version(&doc, &path, document::DxfVersion::AC1024).expect("save DXF");
    let loaded = crate::io::load_file(&path).expect("reopen DXF");
    let _ = std::fs::remove_file(path);
    let Some(EntityType::Dimension(d)) = loaded.get_entity(handle) else {
        panic!("diameter dimension missing after reopen");
    };
    let block = &d.base().block_name;
    // The filled arrow also has outline strokes, all within one arrow length of the tip.
    let lines: Vec<_> = baked_segments(&loaded, block).into_iter()
        .filter(|(a, b)| a.distance(&tip) > 0.2 || b.distance(&tip) > 0.2)
        .collect();
    let has_segment = |start: Vector3, end: Vector3| {
        lines
            .iter()
            .any(|(a, b)| a.distance(&start) < 1e-5 && b.distance(&end) < 1e-5)
    };
    assert!(
        has_segment(tip, elbow),
        "missing rim-to-elbow leader: {lines:?}"
    );
    assert!(
        has_segment(elbow, Vector3::new(3.15, 2.0, 0.0)),
        "missing horizontal landing"
    );
    assert_eq!(lines.len(), 2, "unexpected chord, stub or duplicate leader");
    let owner = loaded.block_records.get(block).unwrap().handle;
    let arrows = loaded
        .entities()
        .filter(|e| matches!(e, EntityType::Solid(s) if s.common.owner_handle == owner));
    assert_eq!(arrows.count(), 1, "only the near side gets an arrow");
}

/// A drawing with imperial dimension sizes and horizontal, centred text.
fn imperial_dimension_document() -> Document {
    let mut doc = Document::new();
    let style = doc.dim_styles.get_mut("Standard").unwrap();
    style.dimasz = 0.18;
    style.dimtxt = 0.18;
    style.dimgap = 0.09;
    style.dimtih = true;
    style.dimtoh = true;
    style.dimtad = 0;
    style.dimdec = 2;
    doc
}

/// Saves `doc` as DXF, reopens it and returns the line segments and the
/// arrowhead centroids of the picture saved for dimension `handle`.
fn reopened_picture(
    doc: &Document,
    handle: Handle,
    name: &str,
) -> (Vec<(Vector3, Vector3)>, Vec<Vector3>) {
    let path = std::env::temp_dir().join(format!("ocs_{name}_{}.dxf", std::process::id()));
    crate::io::save_as_version(doc, &path, document::DxfVersion::AC1024).expect("save DXF");
    let loaded = crate::io::load_file(&path).expect("reopen DXF");
    let _ = std::fs::remove_file(path);
    let Some(EntityType::Dimension(d)) = loaded.get_entity(handle) else {
        panic!("dimension missing after reopen");
    };
    let block = &d.base().block_name;
    let owner = loaded.block_records.get(block).expect("picture block").handle;
    let arrows = loaded
        .entities()
        .filter_map(|e| match e {
            EntityType::Solid(s) if s.common.owner_handle == owner => Some(Vector3::new(
                (s.first_corner.x + s.second_corner.x + s.third_corner.x) / 3.0,
                (s.first_corner.y + s.second_corner.y + s.third_corner.y) / 3.0,
                0.0,
            )),
            _ => None,
        })
        .collect();
    (baked_segments(&loaded, block), arrows)
}

#[test]
fn radius_leader_outside_the_arc_survives_dxf_save_and_reopen() {
    let mut doc = imperial_dimension_document();
    let center = Vector3::new(0.0, 0.0, 0.0);
    let rim = Vector3::new(2.0_f64.sqrt(), 2.0_f64.sqrt(), 0.0);
    let mut d = document::entities::DimensionRadius::new(center, rim);
    d.base.text_user_positioned = true;
    d.base.text_middle_point = Vector3::new(4.0, 3.0, 0.0);
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Radius(d))))
        .unwrap();

    let (lines, arrows) = reopened_picture(&doc, handle, "radius_leader");
    assert!(
        !lines
            .iter()
            .any(|(a, b)| a.distance(&center) < 1e-5 || b.distance(&center) < 1e-5),
        "text outside the arc leaves no line to the centre: {lines:?}"
    );
    assert_eq!(arrows.len(), 1);
    assert!(
        arrows[0].distance(&center) > 2.0,
        "the arrowhead's body is outside the arc, toward the text: {arrows:?}"
    );
    assert!(
        lines.iter().any(|(a, b)| {
            (a.y - b.y).abs() < 1e-5 && (a.x - b.x).abs() > 0.1 && a.distance(&rim) > 0.5
        }),
        "missing the horizontal landing at the text: {lines:?}"
    );
}

#[test]
fn linear_arrows_outside_the_text_survive_dxf_save_and_reopen() {
    let mut doc = imperial_dimension_document();
    // Room for the text or for the arrowheads between the extension
    // lines, not for both.
    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(0.8, 0.0, 0.0));
    d.definition_point = Vector3::new(0.0, 1.0, 0.0);
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .unwrap();

    let (_, arrows) = reopened_picture(&doc, handle, "linear_arrows");
    assert_eq!(arrows.len(), 2);
    assert!(
        arrows.iter().all(|arrow| arrow.x < 0.0 || arrow.x > 0.8),
        "the arrowheads stay outside the extension lines: {arrows:?}"
    );
}

/// Whether the arrowheads fit goes by the width the text is drawn with, not
/// by its number of characters (#4367).
#[test]
fn linear_arrows_stay_inside_beside_a_narrow_text() {
    let mut doc = imperial_dimension_document();
    doc.text_styles.get_mut("Standard").unwrap().width_factor = 0.3;
    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0));
    d.definition_point = Vector3::new(0.0, 1.0, 0.0);
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .unwrap();

    let (_, arrows) = reopened_picture(&doc, handle, "linear_narrow_text");
    assert_eq!(arrows.len(), 2);
    assert!(
        arrows.iter().all(|arrow| arrow.x > 0.0 && arrow.x < 1.0),
        "the arrowheads stay between the extension lines: {arrows:?}"
    );
}

/// A tick block with a stroke in a colour of its own keeps that colour on
/// the screen, in the plot pen and in the saved picture (#4367).
#[test]
fn a_dimension_arrow_block_keeps_the_colours_of_its_members() {
    use document::types::Color;
    let mut doc = imperial_dimension_document();
    let stroke = |colour, x: f64, y: f64| {
        let mut line = LineEnt::from_coords(-x, -y, 0.0, x, y, 0.0);
        line.common.color = colour;
        EntityType::Line(line)
    };
    crate::entities::doc_edit::define_block_raw_doc(
        &mut doc,
        "TICK",
        Vector3::ZERO,
        &[stroke(Color::Index(6), 0.25, 0.25), stroke(Color::ByBlock, 0.0, 0.5)],
    );
    let tick = doc.block_records.get("TICK").unwrap().handle;
    doc.dim_styles.get_mut("Standard").unwrap().dimblk = tick;
    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(9.0, 0.0, 0.0));
    d.definition_point = Vector3::new(0.0, 1.0, 0.0);
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .unwrap();

    let entity = doc.get_entity(handle).unwrap().clone();
    let wires = crate::scene::convert::tess::tessellate_entity(
        &doc,
        &Default::default(),
        None,
        [0.0, 0.0, 0.0, 1.0],
        1.0,
        None,
        &entity,
        None,
        None,
        None,
        None,
        &Default::default(),
        Default::default(),
    );
    let own: Vec<_> = wires.iter().filter(|wire| wire.aci == 6).collect();
    assert_eq!(own.len(), 2, "one stroke at each end in its own pen");
    assert!(own.iter().all(|wire| wire.color[..3] == [1.0, 0.0, 1.0]));

    let EntityType::Dimension(dimension) = &entity else { unreachable!() };
    let pieces = explode_dimension(dimension, &doc);
    let slanted: Vec<_> = pieces
        .iter()
        .filter_map(|piece| match piece {
            EntityType::Line(line) if (line.end.x - line.start.x).abs() > 1e-6
                && (line.end.y - line.start.y).abs() > 1e-6 => Some(line.common.color),
            _ => None,
        })
        .collect();
    assert_eq!(slanted, [Color::Index(6); 2]);
}

#[test]
fn linear_line_to_text_beside_it_survives_dxf_save_and_reopen() {
    let mut doc = imperial_dimension_document();
    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(0.8, 0.0, 0.0));
    d.definition_point = Vector3::new(0.0, 1.0, 0.0);
    d.base.text_user_positioned = true;
    d.base.text_middle_point = Vector3::new(2.0, 1.0, 0.0);
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .unwrap();

    let (lines, _) = reopened_picture(&doc, handle, "linear_text_beside");
    let second_extension = Vector3::new(0.8, 1.0, 0.0);
    assert!(
        lines.iter().any(|(a, b)| {
            a.distance(&second_extension) < 1e-5 && (b.y - 1.0).abs() < 1e-5 && b.x > 1.3
        }),
        "the dimension line runs on from the extension line to the text: {lines:?}"
    );
}

/// Whether every arrowhead lies outside the angle from the X axis to
/// `degrees`, about the origin.
fn arrowheads_outside_the_angle(arrows: &[Vector3], degrees: f64) -> bool {
    arrows.iter().all(|arrow| {
        let angle = arrow.y.atan2(arrow.x).to_degrees();
        angle < 0.0 || angle > degrees
    })
}

#[test]
fn three_point_angular_arrows_outside_a_narrow_angle_survive_dxf_save_and_reopen() {
    use document::entities::DimensionAngular3Pt;
    let mut doc = imperial_dimension_document();
    // A 10 degree arc of radius 1 is shorter than its two arrowheads.
    let (sin, cos) = 10.0_f64.to_radians().sin_cos();
    let mut d = DimensionAngular3Pt::new(
        Vector3::ZERO,
        Vector3::new(1.0, 0.0, 0.0),
        Vector3::new(cos, sin, 0.0),
    );
    let (sin, cos) = 5.0_f64.to_radians().sin_cos();
    d.definition_point = Vector3::new(cos, sin, 0.0);
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Angular3Pt(d))))
        .unwrap();

    let (_, arrows) = reopened_picture(&doc, handle, "angular_arrows");
    assert_eq!(arrows.len(), 2);
    assert!(
        arrowheads_outside_the_angle(&arrows, 10.0),
        "the arrowheads stay outside the angle: {arrows:?}"
    );
}

#[test]
fn arc_length_arrows_outside_a_short_arc_survive_dxf_save_and_reopen() {
    let mut doc = imperial_dimension_document();
    let (sin, cos) = 10.0_f64.to_radians().sin_cos();
    let (mid_sin, mid_cos) = 5.0_f64.to_radians().sin_cos();
    let d = document::entities::DimensionArc {
        center_point: Vector3::ZERO,
        first_extension_point: Vector3::new(1.0, 0.0, 0.0),
        second_extension_point: Vector3::new(cos, sin, 0.0),
        definition_point: Vector3::new(1.2 * mid_cos, 1.2 * mid_sin, 0.0),
        arc_start_parameter: 0.0,
        arc_end_parameter: 10.0_f64.to_radians(),
        ..Default::default()
    };
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Arc(d))))
        .unwrap();

    let (_, arrows) = reopened_picture(&doc, handle, "arc_length_arrows");
    assert_eq!(arrows.len(), 2);
    assert!(
        arrowheads_outside_the_angle(&arrows, 10.0),
        "the arrowheads stay outside the arc: {arrows:?}"
    );
}

#[test]
fn linear_jog_survives_dxf_save_and_reopen() {
    use document::xdata::{ExtendedDataRecord, XDataValue};
    let mut doc = imperial_dimension_document();
    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(6.0, 0.0, 0.0));
    d.definition_point = Vector3::new(0.0, 1.0, 0.0);
    let mut jog = ExtendedDataRecord::new("ACAD_DSTYLE_DIMJAG_POSITION");
    for value in [
        XDataValue::Integer16(387),
        XDataValue::Integer16(3),
        XDataValue::Integer16(389),
        XDataValue::Point3D(Vector3::new(1.0, 1.0, 0.0)),
    ] {
        jog.add_value(value);
    }
    d.base.common.extended_data.add_record(jog);
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .unwrap();

    let (lines, _) = reopened_picture(&doc, handle, "linear_jog");
    assert!(
        lines.iter().any(|(a, b)| {
            (a.x - b.x).abs() > 1e-3 && (a.y - b.y).abs() > 1e-3 && a.x > 0.3 && a.x < 1.7
        }),
        "the jog's slanted stroke is in the dimension line: {lines:?}"
    );
}

// Diameter endpoints stay equidistant from the circle center.
#[test]
fn diameter_dim_bakes_through_center() {
    use document::entities::DimensionDiameter;
    let mut doc = Document::new();
    let center = Vector3::new(3.0, 4.0, 0.0);
    let edge = Vector3::new(8.0, 4.0, 0.0); // radius 5 along +x
    let far = Vector3::new(-2.0, 4.0, 0.0);
    let mut d = DimensionDiameter::new(edge, far);
    d.base.text_middle_point = Vector3::new(3.0, 9.0, 0.0);
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Diameter(d))))
        .unwrap();
    bake_dimension_blocks(&mut doc);
    let name = match doc.get_entity(handle) {
        Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
        _ => panic!("dimension missing"),
    };
    // Each suppressible half must join an endpoint to the circle centre.
    let segments = baked_segments(&doc, &name);
    let connects = |expected: Vector3| {
        segments.iter().any(|(a, b)| {
            let near = |p: &Vector3, q: &Vector3| {
                (p.x - q.x).abs() < 1e-6 && (p.y - q.y).abs() < 1e-6 && (p.z - q.z).abs() < 1e-6
            };
            (near(a, &expected) && near(b, &center)) || (near(b, &expected) && near(a, &center))
        })
    };
    assert!(connects(edge), "near diameter half missing");
    assert!(connects(far), "far diameter half missing");
}

// A rotated linear dimension uses `rotation` directly (radians). Before the
// fix `to_radians()` shrank a 90° dim to ~1.57°, baking a nearly-horizontal
// line instead of a vertical one.
#[test]
fn rotated_linear_dim_bakes_at_its_angle() {
    let mut doc = Document::new();
    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(0.0, 10.0, 0.0));
    d.rotation = std::f64::consts::FRAC_PI_2; // 90°, vertical dimension line
    d.definition_point = Vector3::new(8.0, 0.0, 0.0);
    let handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .unwrap();
    bake_dimension_blocks(&mut doc);
    let name = match doc.get_entity(handle) {
        Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
        _ => panic!("dimension missing"),
    };
    // The dimension line's vertical pieces (DIMTAD 0 leaves a gap for
    // the text) span both y extents and stand at x = 8.
    let pieces: Vec<_> = baked_segments(&doc, &name)
        .into_iter()
        .filter(|(a, b)| (a.x - b.x).abs() < 1e-6)
        .collect();
    let lo = pieces.iter().map(|(a, b)| a.y.min(b.y)).fold(f64::INFINITY, f64::min);
    let hi = pieces.iter().map(|(a, b)| a.y.max(b.y)).fold(f64::NEG_INFINITY, f64::max);
    assert!(lo.abs() < 1e-6 && (hi - 10.0).abs() < 1e-6, "dimension line segment from 0 to 10, got {pieces:?}");
    assert!(
        pieces.iter().all(|(a, _)| (a.x - 8.0).abs() < 1e-6),
        "dimension line must be vertical at x=8, got {pieces:?}"
    );
}

// EXPLODE replaces the polyline with fresh Line/Arc entities; each piece
// must carry the source thickness instead of resetting to 0 (#916).
#[test]
fn explode_keeps_lwpolyline_thickness() {
    use document::entities::LwVertex;
    use document::types::Vector2;

    let mut pl = LwPolyline::new();
    // One straight span + one bulged span, so the result holds a Line and
    // an Arc and both paths through the rebuild are covered.
    let mut v1 = LwVertex::new(Vector2::new(0.0, 0.0));
    v1.bulge = 1.0; // semicircle to the next vertex
    pl.vertices = vec![
        v1,
        LwVertex::new(Vector2::new(10.0, 0.0)),
        LwVertex::new(Vector2::new(20.0, 0.0)),
    ];
    pl.thickness = 4.0;

    let pieces = explode_polyline_segments(&EntityType::LwPolyline(pl));
    assert!(pieces.len() >= 2, "expected a line and an arc piece");
    for piece in &pieces {
        match piece {
            EntityType::Line(l) => assert!(
                (l.thickness - 4.0).abs() < 1e-12,
                "exploded line must keep thickness, got {}",
                l.thickness
            ),
            EntityType::Arc(a) => assert!(
                (a.thickness - 4.0).abs() < 1e-12,
                "exploded arc must keep thickness, got {}",
                a.thickness
            ),
            other => panic!("unexpected piece type: {other:?}"),
        }
    }
}

#[test]
fn a_mesh_explodes_into_the_faces_it_draws() {
    use document::entities::{Face3D, Mesh, MeshFace, PolygonMeshEntity, PolygonMeshVertex};

    let doc = Document::new();
    let faces = |entity: EntityType| -> Vec<Face3D> {
        explode_entity(&entity, &doc)
            .into_iter()
            .map(|piece| match piece {
                EntityType::Face3D(face) => *face,
                other => panic!("unexpected piece type: {other:?}"),
            })
            .collect()
    };
    let at = |x: f64, y: f64| Vector3::new(x, y, 1.0);

    // A square beside an L of six corners.
    let mut mesh = Mesh::new();
    mesh.common.layer = "Roof".into();
    mesh.common.handle = Handle::new(0x99);
    mesh.vertices = vec![
        at(0.0, 0.0),
        at(4.0, 0.0),
        at(4.0, 4.0),
        at(0.0, 4.0),
        at(8.0, 0.0),
        at(8.0, 2.0),
        at(6.0, 2.0),
        at(6.0, 4.0),
    ];
    mesh.faces = vec![
        MeshFace::quad(0, 1, 2, 3),
        MeshFace::new(vec![1, 4, 5, 6, 7, 2]),
    ];
    let pieces = faces(EntityType::Mesh(Box::new(mesh.clone())));
    assert_eq!(pieces.len(), 5, "one quad and the four triangles of the L");
    assert!(pieces
        .iter()
        .all(|face| face.common.layer == "Roof" && face.common.handle.is_null()));
    assert_eq!(pieces[0].third_corner, at(4.0, 4.0));
    assert_eq!(pieces[0].invisible_edges.bits(), 0);
    // Three inner edges, each hidden on the two triangles beside it.
    let hidden: u32 = pieces[1..]
        .iter()
        .map(|face| face.invisible_edges.bits().count_ones())
        .sum();
    assert_eq!(hidden, 6);
    let area: f64 = pieces[1..]
        .iter()
        .map(|face| {
            let (a, b, c) = (face.first_corner, face.second_corner, face.third_corner);
            ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() / 2.0
        })
        .sum();
    assert!((area - 12.0).abs() < 1e-9, "{area}");

    // Smoothed once, every face splits into one quad per corner.
    mesh.subdivision_level = 1;
    assert_eq!(faces(EntityType::Mesh(Box::new(mesh))).len(), 10);

    let mut grid = PolygonMeshEntity::new();
    (grid.m_vertex_count, grid.n_vertex_count) = (3, 2);
    grid.vertices = (0..6)
        .map(|k| PolygonMeshVertex {
            location: at((k / 2) as f64, (k % 2) as f64),
            ..PolygonMeshVertex::new()
        })
        .collect();
    assert_eq!(faces(EntityType::PolygonMesh(grid)).len(), 2);
}

#[test]
fn a_polyface_mesh_keeps_its_colours_and_hidden_edges_when_exploded() {
    use document::entities::{PolyfaceFace, PolyfaceMesh, PolyfaceVertex};
    use document::types::Color;

    let mut mesh = PolyfaceMesh::new();
    mesh.vertices = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]
        .map(|(x, y)| PolyfaceVertex::new(Vector3::new(x, y, 0.0)))
        .to_vec();
    let face = |indices: [i16; 4]| {
        let mut face = PolyfaceFace::triangle(0, 0, 0);
        [face.index1, face.index2, face.index3, face.index4] = indices;
        face
    };
    mesh.faces = vec![
        face([1, 2, -3, 0]),
        face([-1, 2, 3, 4]),
        face([1, 3, 0, 0]),
        face([4, 0, 0, 0]),
    ];
    mesh.faces[0].color = Some(Color::Index(3));
    let pieces = explode_entity(&EntityType::PolyfaceMesh(Box::new(mesh)), &Document::new());
    let [EntityType::Face3D(triangle), EntityType::Face3D(quad), EntityType::Line(line), EntityType::Point(point)] =
        pieces.as_slice()
    else {
        panic!("{pieces:?}");
    };
    assert_eq!(triangle.common.color, Color::Index(3));
    assert_eq!(quad.common.color, Color::ByLayer);
    // The edge from the third corner back to the first.
    assert!(triangle.invisible_edges.is_fourth_invisible());
    assert!(quad.invisible_edges.is_first_invisible());
    assert_eq!(quad.invisible_edges.bits().count_ones(), 1);
    assert_eq!(line.end, Vector3::new(4.0, 4.0, 0.0));
    assert_eq!(point.location, Vector3::new(0.0, 4.0, 0.0));
}

#[test]
fn explode_keeps_polyline2d_extrusion() {
    use document::entities::Vertex2D;

    let mut pl = Polyline2D::new();
    pl.vertices = vec![
        Vertex2D::new(Vector3::new(0.0, 0.0, 0.0)),
        Vertex2D::new(Vector3::new(10.0, 0.0, 0.0)),
    ];
    pl.elevation = 2.0;
    pl.thickness = -4.0;
    pl.normal = Vector3::new(1.0, 0.0, 0.0);

    let pieces = explode_polyline_segments(&EntityType::Polyline2D(Box::new(pl)));
    let Some(EntityType::Line(line)) = pieces.first() else {
        panic!("expected one line");
    };
    assert_eq!(pieces.len(), 1);
    assert_eq!(line.normal, Vector3::new(1.0, 0.0, 0.0));
    assert!((line.thickness + 4.0).abs() < 1e-12);
    assert!((line.start.x - 2.0).abs() < 1e-12);
    assert!((line.end.x - 2.0).abs() < 1e-12);
}

/// The curve alone goes to pieces, not the frame that shapes it.
#[test]
fn exploding_a_spline_fit_polyline_leaves_its_frame_out() {
    use document::entities::{Polyline3D, Vertex2D, Vertex3DPolyline};

    let corners = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 5.0], [0.0, 10.0, 5.0]];
    for closed in [false, true] {
        let mut flat = Polyline2D::new();
        flat.vertices = corners
            .iter()
            .map(|c| Vertex2D::new(Vector3::new(c[0], c[1], 0.0)))
            .collect();
        flat.flags.set_closed(closed);
        assert!(crate::entities::polyline::spline_fit_polyline2d(&mut flat, 3, 8));

        let mut spatial = Polyline3D::new();
        spatial.vertices = corners
            .iter()
            .map(|c| Vertex3DPolyline::from_xyz(c[0], c[1], c[2]))
            .collect();
        spatial.flags.closed = closed;
        crate::entities::traits::PropertyEditable::apply_geom_prop(
            &mut spatial,
            "pl3_smooth",
            "Cubic",
        );
        assert!(spatial.flags.spline_fit);

        let samples = |count: usize| count - corners.len() - usize::from(!closed);
        let expected = [samples(flat.vertices.len()), samples(spatial.vertices.len())];
        let entities =
            [EntityType::Polyline2D(Box::new(flat)), EntityType::Polyline3D(Box::new(spatial))];
        for (entity, expected) in entities.iter().zip(expected) {
            // As TRIM takes it apart, and as EXPLODE does.
            for pieces in
                [explode_polyline_segments(entity), explode_entity(entity, &Document::new())]
            {
                assert_eq!(pieces.len(), expected, "closed {closed}: {}", pieces.len());
                for piece in &pieces {
                    let EntityType::Line(line) = piece else {
                        panic!("expected lines");
                    };
                    let length = (line.end - line.start).length();
                    assert!(length > 1e-9 && length < 5.0, "closed {closed}: {length}");
                }
            }
        }
    }
}

// RED (TDD): a real DIMLINEAR must survive save -> reload with its baked
// *D geometry intact and a clean handle graph (no duplicates, no dangling
// owners). Headless codec round-trip, no GUI needed.
#[test]
fn dimlinear_survives_save_reload_with_baked_geometry() {
    let mut failures = Vec::new();
    for ext in ["dxf", "dwg"] {
        let mut doc = Document::new();
        let mut d =
            DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        d.definition_point = Vector3::new(0.0, 5.0, 0.0);
        d.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
        doc.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();

        let path =
            std::env::temp_dir().join(format!("ocs_dim_rt_{}.{ext}", std::process::id()));
        crate::io::save_as_version(&doc, &path, document::DxfVersion::AC1032).expect("save");
        let loaded = crate::io::load_file(&path).expect("load");
        let _ = std::fs::remove_file(&path);

        let mut seen = std::collections::HashSet::new();
        for e in loaded.entities() {
            if !seen.insert(e.common().handle) {
                failures.push(format!("{ext}: duplicate handle {:?}", e.common().handle));
            }
        }
        let dims: Vec<_> = loaded
            .entities()
            .filter_map(|e| match e {
                EntityType::Dimension(d) => Some(d.clone()),
                _ => None,
            })
            .collect();
        if dims.len() != 1 {
            failures.push(format!("{ext}: dimension entity lost"));
            continue;
        }
        let block_name = dims[0].base().block_name.clone();
        if block_name.trim().is_empty() {
            failures.push(format!("{ext}: dimension came back blockless"));
            continue;
        }
        let Some(rec) = loaded.block_records.get(&block_name) else {
            failures.push(format!("{ext}: *D block {block_name} missing after reload"));
            continue;
        };
        let owned: Vec<Handle> = {
            let mut h = rec.entity_handles.clone();
            h.push(rec.block_entity_handle);
            h.push(rec.block_end_handle);
            h
        };
        if rec.entity_handles.is_empty() {
            failures.push(format!("{ext}: baked block has no sub-entities"));
        }
        for h in &owned {
            if h.is_null() || loaded.get_entity(*h).is_none() {
                failures.push(format!(
                    "{ext}: dangling handle {h:?} in baked block {block_name}"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "round-trip failures:\n{}",
        failures.join("\n")
    );
}

/// No extension dictionary may be referenced by more than one entity.
/// Shared xdict ownership fails file validation as
/// "Extension dictionary <H> Cannot access".
fn assert_no_shared_xdicts(doc: &Document) {
    use std::collections::HashMap;
    let mut owners: HashMap<document::Handle, usize> = HashMap::new();
    for entity in doc.entities() {
        if let Some(xd) = entity.common().xdictionary_handle {
            if !xd.is_null() {
                *owners.entry(xd).or_default() += 1;
            }
        }
    }
    let shared: Vec<_> = owners
        .iter()
        .filter(|(_, &n)| n > 1)
        .map(|(h, n)| format!("{h:?} x{n}"))
        .collect();
    assert!(
        shared.is_empty(),
        "shared extension dictionaries: {}",
        shared.join(", ")
    );
}

/// Baked dimension children must not share the dimension's extension
/// dictionary. `dim_common` used to clone the dimension's full common
/// block (including `xdictionary_handle`) onto every baked child, so an
/// R2000 save of a drawing with N such children failed audit
/// with exactly N "Cannot access" errors.
#[test]
fn baked_children_do_not_share_dimension_xdict() {
    let mut doc = Document::new();

    // Made-up dictionary object for the dimension to own.
    let dict_handle = doc.allocate_handle();
    let mut dict = document::objects::Dictionary::new();
    dict.handle = dict_handle;
    doc.objects
        .insert(dict_handle, document::objects::ObjectType::Dictionary(dict));

    // Blockless dimension carrying that dictionary, as a file-read
    // dimension with an extension dictionary would.
    let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    d.definition_point = Vector3::new(0.0, 5.0, 0.0);
    d.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
    d.base.common.xdictionary_handle = Some(dict_handle);
    let dim_handle = doc
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .unwrap();

    bake_dimension_blocks(&mut doc);

    let block_name = match doc.get_entity(dim_handle) {
        Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
        _ => panic!("dimension missing"),
    };
    let owned: Vec<Handle> = doc
        .block_records
        .get(&block_name)
        .unwrap()
        .entity_handles
        .clone();
    assert!(
        !owned.is_empty(),
        "baked block should own sub-entities for the invariant to mean anything"
    );
    // (a) no shared dictionary anywhere in the document.
    assert_no_shared_xdicts(&doc);
    // (b) the dimension keeps its dictionary.
    match doc.get_entity(dim_handle) {
        Some(EntityType::Dimension(d)) => assert_eq!(
            d.base().common.xdictionary_handle,
            Some(dict_handle),
            "the dimension must keep its own dictionary"
        ),
        _ => panic!("dimension missing"),
    }
    // (c) the baked children carry none.
    for h in &owned {
        match doc.get_entity(*h) {
            Some(e) => assert!(
                e.common().xdictionary_handle.is_none(),
                "baked child {h:?} must not carry an extension dictionary"
            ),
            None => panic!("baked child {h:?} missing"),
        }
    }
}

fn explode_test_leader(arrow_enabled: bool) -> document::entities::Leader {
    let mut leader = document::entities::Leader::new();
    leader.vertices = vec![Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 5.0, 0.0)];
    leader.path_type = document::entities::LeaderPathType::StraightLine;
    leader.creation_type = document::entities::LeaderCreationType::NoAnnotation;
    leader.hookline_enabled = false;
    leader.arrow_enabled = arrow_enabled;
    leader.text_height = 1.0;
    leader
}

#[test]
fn leader_explode_default_arrow_keeps_path_and_solid_at_first_vertex() {
    let leader = explode_test_leader(true);
    let pieces = explode_entity(&EntityType::Leader(Box::new(leader.clone())), &Document::new());
    assert_eq!(pieces.len(), 2, "one path and one filled arrowhead");
    let EntityType::Line(path) = &pieces[0] else {
        panic!("expected leader path")
    };
    assert_eq!(path.start, leader.vertices[0]);
    assert_eq!(path.end, leader.vertices[1]);
    let EntityType::Solid(arrow) = &pieces[1] else {
        panic!("expected filled arrow")
    };
    assert_eq!(arrow.first_corner, leader.vertices[0]);
    for corner in [arrow.second_corner, arrow.third_corner] {
        let (dx, dy) = (corner.x - path.start.x, corner.y - path.start.y);
        assert!(dx * 10.0 + dy * 5.0 > 0.0, "arrow body must face the path");
    }
    assert_ne!(arrow.second_corner, arrow.third_corner);
}

#[test]
fn leader_explode_arrow_off_keeps_only_path_and_attributes() {
    let mut leader = explode_test_leader(false);
    leader.common.layer = "LEADERS".into();
    leader.common.color = document::types::Color::from_index(3);
    leader.common.linetype = "DASHED".into();
    leader.common.line_weight = document::types::LineWeight::from_value(35);
    let pieces = explode_entity(&EntityType::Leader(Box::new(leader.clone())), &Document::new());
    assert_eq!(pieces.len(), 1);
    let EntityType::Line(path) = &pieces[0] else {
        panic!("expected leader path")
    };
    assert_eq!(path.start, leader.vertices[0]);
    assert_eq!(path.end, leader.vertices[1]);
    assert_eq!(path.common.handle, Handle::NULL);
    assert_eq!(path.common.layer, leader.common.layer);
    assert_eq!(path.common.color, leader.common.color);
    assert_eq!(path.common.linetype, leader.common.linetype);
    assert_eq!(path.common.line_weight, leader.common.line_weight);
}

#[test]
fn leader_explode_hookline_and_dimstyle_overrides_match_render() {
    use crate::entities::dim_override as dov;
    use document::xdata::XDataValue;
    let mut leader = explode_test_leader(false);
    leader.hookline_enabled = true;
    for (code, value) in [
        (dov::DIMASZ, XDataValue::Real(2.0)),
        (dov::DIMSCALE, XDataValue::Real(1.0)),
        (dov::DIMCLRD, XDataValue::Integer16(1)),
        (dov::DIMLWD, XDataValue::Integer16(50)),
    ] {
        dov::set_on_common(&mut leader.common, code, Some(value));
    }
    let pieces = explode_entity(&EntityType::Leader(Box::new(leader)), &Document::new());
    assert_eq!(pieces.len(), 2);
    let EntityType::Line(hook) = &pieces[1] else {
        panic!("expected hookline")
    };
    assert_eq!(hook.start, Vector3::new(10.0, 5.0, 0.0));
    assert_eq!(hook.end, Vector3::new(12.0, 5.0, 0.0));
    for piece in pieces {
        assert_eq!(piece.common().color, document::types::Color::from_index(1));
        assert_eq!(
            piece.common().line_weight,
            document::types::LineWeight::from_value(50)
        );
    }
}

#[test]
fn multileader_explode_leader_type_none_keeps_only_content() {
    // A leader of type None draws only its content, so that is all it
    // explodes into: no arrowhead and no landing.
    let mut ml = explode_test_multileader();
    ml.path_type = document::entities::MultiLeaderPathType::Invisible;
    let pieces = explode_entity(&EntityType::MultiLeader(Box::new(ml)), &Document::new());
    assert_eq!(pieces.len(), 1, "{pieces:?}");
    assert!(matches!(pieces[0], EntityType::MText(_)));
}

#[test]
fn multileader_explode_mtext_keeps_path_landing_arrow_and_content() {
    use document::entities::mtext::AttachmentPoint;
    let ml = explode_test_multileader();
    let pieces = explode_entity(
        &EntityType::MultiLeader(Box::new(ml.clone())),
        &Document::new(),
    );
    assert_eq!(pieces.len(), 4, "path, landing, filled arrow and MTEXT");
    let lines: Vec<_> = pieces
        .iter()
        .filter_map(|e| match e {
            EntityType::Line(line) => Some((line.start, line.end)),
            _ => None,
        })
        .collect();
    assert_eq!(
        lines,
        vec![
            (Vector3::ZERO, Vector3::new(10.0, 5.0, 0.0)),
            (Vector3::new(10.0, 5.0, 0.0), Vector3::new(12.0, 5.0, 0.0)),
        ]
    );
    let arrow = pieces
        .iter()
        .find_map(|e| match e {
            EntityType::Solid(solid) => Some(solid),
            _ => None,
        })
        .expect("closed filled arrow must become a SOLID");
    assert_eq!(arrow.first_corner, Vector3::ZERO);
    assert_ne!(arrow.second_corner, arrow.third_corner);
    for corner in [arrow.second_corner, arrow.third_corner] {
        assert!(corner.x * 10.0 + corner.y * 5.0 > 0.0);
    }
    let text = pieces
        .iter()
        .find_map(|e| match e {
            EntityType::MText(text) => Some(text),
            _ => None,
        })
        .expect("content must remain MTEXT");
    assert_eq!(text.value, ml.context.text_string);
    assert_eq!(text.insertion_point, ml.context.text_location);
    assert_eq!(text.height, ml.context.text_height);
    assert_eq!(text.rectangle_width, ml.context.text_width);
    assert_eq!(text.attachment_point, AttachmentPoint::TopLeft);
    for piece in &pieces {
        assert_eq!(piece.common().layer, ml.common.layer);
        assert_eq!(piece.common().color, ml.common.color);
        assert_eq!(piece.common().line_weight, ml.common.line_weight);
        assert_eq!(piece.common().handle, Handle::NULL);
    }
}

fn explode_test_multileader() -> document::entities::MultiLeader {
    use document::entities::multileader::TextAttachmentPointType;
    let mut ml = document::entities::MultiLeader::with_text(
        "note",
        Vector3::new(13.0, 6.0, 0.0),
        vec![Vector3::ZERO],
    );
    ml.common.layer = "MLEADERS".into();
    ml.common.color = document::types::Color::from_index(3);
    ml.common.line_weight = document::types::LineWeight::from_value(35);
    ml.context.text_height = 2.0;
    ml.context.text_width = 20.0;
    ml.context.text_attachment_point = TextAttachmentPointType::TopLeft;
    ml.context.arrowhead_size = 2.0;
    let root = &mut ml.context.leader_roots[0];
    root.connection_point = Vector3::new(10.0, 5.0, 0.0);
    root.direction = Vector3::new(1.0, 0.0, 0.0);
    root.landing_distance = 2.0;
    // A context with a plane of its own keeps its text where it is stored.
    ml.context.base_point = Vector3::new(10.0, 5.0, 0.0);
    ml
}

/// The line under the text comes along in the leader's colour, and a
/// leader whose landing is off ends where it is drawn to, at the end of it.
#[test]
fn multileader_explode_keeps_the_line_under_its_text() {
    let mut ml = explode_test_multileader();
    ml.context.arrowhead_size = 0.0;
    ml.context.text_left_attachment = document::entities::TextAttachmentType::BottomLine;
    ml.line_color = document::types::Color::from_index(1);
    ml.enable_dogleg = false;
    let lines = |ml: &document::entities::MultiLeader| -> Vec<_> {
        let label = EntityType::MultiLeader(Box::new(ml.clone()));
        explode_entity(&label, &Document::new())
            .into_iter()
            .filter_map(|piece| match piece {
                EntityType::Line(line) => Some(line),
                _ => None,
            })
            .collect()
    };
    let end = Vector3::new(12.0, 5.0, 0.0);
    let [leader, under] = &lines(&ml)[..] else {
        panic!("a leader and a line under its text");
    };
    assert_eq!((leader.start, leader.end), (Vector3::ZERO, end));
    assert_eq!((under.start, under.end.y, under.common.color), (end, 5.0, ml.line_color));
    assert!(under.end.x > ml.context.text_location.x, "it goes on to the text's far side");
    ml.text_frame = true;
    assert_eq!(lines(&ml).len(), 1, "a framed text has no line under it");
}

/// A label comes out of a block that has a base point of its own without the
/// plane it did not have, and out of a mirrored one it is still read, by its
/// landing.
#[test]
fn a_label_out_of_a_block_goes_by_its_landing() {
    use crate::entities::multileader_text::{reading_angle, settle, stands_by_its_landing};
    let mut document = Document::new();
    let mut ml = explode_test_multileader();
    ml.context.text_direction = Vector3::new(1.0, 0.0, 0.0);
    settle(&mut ml, &document);
    let mut block = document::tables::BlockRecord::new("NOTES");
    block.handle = document.allocate_handle();
    block.base_point = Vector3::new(100.0, 50.0, 0.0);
    let owner = block.handle;
    document.block_records.add(block).unwrap();
    let mut bare = ml.clone();
    bare.context.base_point = Vector3::ZERO;
    for mut label in [ml, bare] {
        label.common.owner_handle = owner;
        document.add_entity(EntityType::MultiLeader(Box::new(label))).unwrap();
    }
    for (x, y, column) in [(1.0, 1.0, 0), (-1.0, 1.0, 2), (1.0, -1.0, 0), (-2.0, -2.0, 0)] {
        let mut insert = document::entities::Insert::new("NOTES", Vector3::ZERO);
        insert.set_x_scale(x);
        insert.set_y_scale(y);
        let labels: Vec<_> = explode_entity(&EntityType::Insert(Box::new(insert)), &document)
            .into_iter()
            .filter_map(|piece| match piece {
                EntityType::MultiLeader(label) => Some(label),
                _ => None,
            })
            .collect();
        assert_eq!(labels.len(), 2);
        assert_ne!(labels[0].context.base_point, Vector3::ZERO);
        assert_eq!(labels[1].context.base_point, Vector3::ZERO, "it goes by its landing");
        for label in &labels {
            let point = label.context.text_attachment_point;
            assert_eq!(crate::entities::multileader::attachment_column(point), column);
            assert!(stands_by_its_landing(label, &document), "{x} by {y}");
            // Turned over both ways it is turned round, not mirrored.
            let upright = reading_angle(label).cos() > 0.0;
            assert_eq!(upright, x * y < 0.0 || x > 0.0, "{x} by {y}");
        }
    }
}

#[test]
fn multileader_explode_arrow_off_keeps_lines_and_mtext_attributes() {
    let doc = Document::new();
    let mut ml = explode_test_multileader();
    ml.context.arrowhead_size = 0.0;
    ml.line_color = document::types::Color::from_rgb(12, 34, 56);
    ml.line_weight = document::types::LineWeight::from_value(50);
    ml.common.linetype = "DASHED".into();
    let style = doc.text_styles.iter().next().expect("default text style");
    ml.context.text_style_handle = Some(style.handle);
    let style_name = style.name.clone();
    ml.context.text_direction = Vector3::new(0.0, 1.0, 0.0);
    let pieces = explode_entity(&EntityType::MultiLeader(Box::new(ml.clone())), &doc);
    assert_eq!(pieces.len(), 3, "two LINEs and MTEXT even without an arrow");
    assert!(!pieces.iter().any(|e| matches!(e, EntityType::Solid(_))));
    assert_eq!(
        pieces
            .iter()
            .filter(|e| matches!(e, EntityType::Line(_)))
            .count(),
        2
    );
    for piece in &pieces {
        match piece {
            EntityType::Line(line) => {
                assert_eq!(line.common.color, ml.line_color);
                assert_eq!(line.common.line_weight, ml.line_weight);
                assert_eq!(line.common.linetype, "Continuous");
            }
            EntityType::MText(text) => {
                assert_eq!(text.value, "note");
                assert_eq!(text.insertion_point, ml.context.text_location);
                assert_eq!(text.rotation, std::f64::consts::FRAC_PI_2);
                assert_eq!(
                    text.attachment_point,
                    document::entities::mtext::AttachmentPoint::TopLeft
                );
                assert_eq!(text.style, style_name);
                assert_eq!(text.common.color, ml.common.color);
            }
            _ => panic!("unexpected replacement"),
        }
    }
}

#[test]
fn multileader_explode_followup_multiple_roots_and_lines() {
    let mut ml = explode_test_multileader();
    ml.context.arrowhead_size = 6.0;
    let mut root = ml.context.leader_roots[0].clone();
    root.connection_point = Vector3::new(10.0, 0.0, 0.0);
    root.lines[0].points = vec![Vector3::ZERO];
    let mut extra = root.lines[0].clone();
    extra.points = vec![Vector3::new(0.0, -10.0, 0.0)];
    root.lines.push(extra);
    let mut other = root.clone();
    // This path coincides with the first arrow's upper edge; it is still a LINE.
    other.connection_point = Vector3::new(6.0, 1.0, 0.0);
    other.lines[1].points = vec![Vector3::new(0.0, 10.0, 0.0)];
    ml.context.leader_roots = vec![root, other];
    let pieces = explode_entity(
        &EntityType::MultiLeader(Box::new(ml.clone())),
        &Document::new(),
    );
    let lines: Vec<_> = pieces
        .iter()
        .filter_map(|e| match e {
            EntityType::Line(l) => Some((l.start, l.end)),
            _ => None,
        })
        .collect();
    for root in &ml.context.leader_roots {
        for line in &root.lines {
            assert!(
                lines.contains(&(line.points[0], root.connection_point)),
                "missing leader path"
            );
        }
        assert!(
            lines.contains(&(
                root.connection_point,
                root.connection_point + Vector3::new(2.0, 0.0, 0.0)
            )),
            "missing landing"
        );
    }
    assert_eq!(lines.len(), 6);
    assert_eq!(
        pieces
            .iter()
            .filter(|e| matches!(e, EntityType::Solid(_)))
            .count(),
        4
    );
    assert_eq!(
        pieces
            .iter()
            .filter(|e| matches!(e, EntityType::MText(_)))
            .count(),
        1
    );
}

#[test]
fn multileader_explode_followup_block_attributes() {
    use document::entities::{multileader::BlockAttribute, AttributeDefinition};
    let mut doc = Document::new();
    let mut style = doc.text_styles.iter().next().unwrap().clone();
    style.name = "LABEL_STYLE".into();
    style.handle = doc.allocate_handle();
    doc.text_styles.add(style).unwrap();
    let mut record = BlockRecord::new("LABEL");
    record.handle = doc.allocate_handle();
    record.base_point = Vector3::new(1.0, 2.0, 0.0);
    for tag in ["ID", "TYPE"] {
        let mut definition = AttributeDefinition::simple(tag);
        definition.insertion_point = Vector3::new(2.0, 2.0, 0.0);
        definition.height = 3.0;
        definition.text_style = "LABEL_STYLE".into();
        let handle = doc
            .add_entity(EntityType::AttributeDefinition(Box::new(definition)))
            .unwrap();
        record.entity_handles.push(handle);
    }
    let mut ml = explode_test_multileader();
    ml.content_type = document::entities::LeaderContentType::Block;
    ml.context.has_block_contents = true;
    ml.block_content_handle = Some(record.handle);
    ml.context.block_content_location = Vector3::new(20.0, 10.0, 0.0);
    ml.block_connection_type = document::entities::BlockContentConnectionType::BasePoint;
    ml.block_scale = Vector3::new(2.0, 2.0, 2.0);
    ml.context.block_content_scale = ml.block_scale;
    ml.context.block_rotation = std::f64::consts::FRAC_PI_2;
    let mut value = BlockAttribute::new("stored ID");
    value.attribute_definition_handle = Some(record.entity_handles[0]);
    let mut indexed = BlockAttribute::new("stored TYPE");
    indexed.index = 1;
    ml.block_attributes = vec![indexed, value];
    doc.block_records.add(record).unwrap();
    let pieces = explode_entity(&EntityType::MultiLeader(Box::new(ml)), &doc);
    let insert = pieces
        .iter()
        .find_map(|e| match e {
            EntityType::Insert(i) => Some(i),
            _ => None,
        })
        .expect("block content must become an INSERT");
    assert_eq!(insert.block_name, "LABEL");
    assert_eq!(insert.insert_point, Vector3::new(20.0, 10.0, 0.0));
    assert_eq!(insert.x_scale(), 2.0);
    assert_eq!(insert.rotation, std::f64::consts::FRAC_PI_2);
    assert_eq!(insert.attributes.len(), 2);
    for (attribute, tag, value) in [
        (&insert.attributes[0], "ID", "stored ID"),
        (&insert.attributes[1], "TYPE", "stored TYPE"),
    ] {
        assert_eq!(attribute.tag, tag);
        assert_eq!(attribute.value, value);
        assert_eq!(attribute.text_style, "LABEL_STYLE");
        assert!((attribute.height - 6.0).abs() < 1e-9);
        assert!((attribute.rotation - insert.rotation).abs() < 1e-9);
        assert!((attribute.insertion_point - Vector3::new(20.0, 12.0, 0.0)).length() < 1e-9);
    }
}

#[test]
fn multileader_explode_followup_text_frame() {
    let mut ml = explode_test_multileader();
    ml.text_frame = true;
    ml.context.landing_gap = 1.0;
    let pieces = explode_entity(&EntityType::MultiLeader(Box::new(ml)), &Document::new());
    let text = pieces
        .iter()
        .find_map(|e| match e {
            EntityType::MText(t) => Some(t),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        text.background_fill_flags, 0,
        "the frame stays out of the MTEXT"
    );
    let frame = pieces
        .iter()
        .find_map(|e| match e {
            EntityType::LwPolyline(p) => Some(p),
            _ => None,
        })
        .expect("the frame becomes its own polyline");
    assert_eq!(frame.vertices.len(), 5);
    assert_eq!(frame.vertices[0].location, frame.vertices[4].location);
    let (p0, p2) = (frame.vertices[0].location, frame.vertices[2].location);
    let above = p0.y - text.insertion_point.y;
    assert!(
        (0.9..=1.0 + 1e-9).contains(&above),
        "frame top is the landing gap above the text: {above}"
    );
    assert!(p0.x < text.insertion_point.x && p2.x > text.insertion_point.x && p2.y < p0.y);
}

#[test]
fn multileader_displayed_frame_matches_exploded_frame() {
    use crate::scene::convert::multileader_tess::MultiLeaderTess;
    let doc = Document::new();
    let mut ml = explode_test_multileader();
    ml.text_frame = true;
    ml.context.landing_gap = 1.0;
    // The mask border offset must not move the frame.
    ml.context.background_mask_fill_on = true;
    ml.context.background_scale_factor = 1.5;
    let wires = ml.tessellate(
        &doc,
        Handle::NULL,
        crate::scene::convert::tessellate::WireDraw::new([1.0; 4], [0.0, 0.0, 0.0, 1.0]),
        Default::default(),
    );
    let bounds = |pts: &mut dyn Iterator<Item = [f64; 2]>| {
        pts.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, [x, y]| {
            [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
        })
    };
    let shown = wires
        .iter()
        .filter(|w| {
            let p = &w.geom.points;
            p.len() == 5 && p[0] == p[4]
        })
        .map(|w| bounds(&mut w.geom.points.iter().map(|p| [p[0] as f64, p[1] as f64])))
        .collect::<Vec<_>>();
    assert_eq!(shown.len(), 1, "one closed frame among the display wires");
    let pieces = explode_entity(&EntityType::MultiLeader(Box::new(ml)), &doc);
    let frame = pieces
        .iter()
        .find_map(|e| match e {
            EntityType::LwPolyline(p) => Some(p),
            _ => None,
        })
        .expect("the frame explodes into a polyline");
    let exploded = bounds(&mut frame.vertices.iter().map(|v| [v.location.x, v.location.y]));
    for (a, b) in shown[0].iter().zip(exploded) {
        assert!(
            (a - b).abs() < 1e-3,
            "displayed frame {:?} stands where EXPLODE leaves it {exploded:?}",
            shown[0]
        );
    }
}

#[test]
fn multileader_explode_followup_annotation_scale() {
    for annotative in [false, true] {
        let mut ml = explode_test_multileader();
        ml.enable_annotation_scale = annotative;
        ml.scale_factor = 30.0;
        ml.context.scale_factor = 4.0;
        ml.extend_leader_to_text = true;
        ml.context.landing_gap = 1.0;
        ml.context.text_location.x = 20.0;
        ml.context.text_height = 0.0;
        ml.text_height = 2.0;
        let pieces = explode_entity(&EntityType::MultiLeader(Box::new(ml)), &Document::new());
        let text = pieces
            .iter()
            .find_map(|e| match e {
                EntityType::MText(t) => Some(t),
                _ => None,
            })
            .unwrap();
        assert_eq!(text.height, if annotative { 8.0 } else { 60.0 });
        assert_eq!(text.insertion_point, Vector3::new(20.0, 6.0, 0.0));
        assert_eq!(text.rectangle_width, 20.0);
        let arrow = pieces
            .iter()
            .find_map(|e| match e {
                EntityType::Solid(s) => Some(s),
                _ => None,
            })
            .unwrap();
        let base = (arrow.second_corner + arrow.third_corner) * 0.5;
        assert!(
            (base.length() - 2.0).abs() < 1e-5,
            "resolved arrow size must not change"
        );
        assert!(
            pieces.iter().any(|e| matches!(e, EntityType::Line(l)
            if l.start == Vector3::new(12.0, 5.0, 0.0)
            && l.end == Vector3::new(19.0, 5.0, 0.0))),
            "landing gap must stay resolved"
        );
    }
}

#[test]
fn multileader_explode_replacements_erase_only_replaced_source() {
    let mut scene = crate::scene::Scene::new();
    let ml = scene.add_entity(EntityType::MultiLeader(
        Box::new(explode_test_multileader()),
    ));
    let untouched = scene.add_entity(EntityType::MText(Box::new(
        document::entities::MText::with_value("unselected", Vector3::new(100.0, 100.0, 0.0)),
    )));
    let unsupported = scene.add_entity(EntityType::Line(LineEnt::new()));
    let handles = [ml, unsupported];
    let selected: Vec<_> = handles
        .iter()
        .map(|h| (*h, scene.session.document.get_entity(*h).unwrap()))
        .collect();
    let replacements = plan_explode(&selected, &scene.session.document);
    assert_eq!(replacements.len(), 1);
    assert_eq!(replacements[0].0, ml);
    assert_eq!(apply_explode_replacements(&mut scene, replacements), 1);
    assert!(scene.session.document.get_entity(ml).is_none());
    assert!(scene.session.document.get_entity(untouched).is_some());
    assert!(scene.session.document.get_entity(unsupported).is_some());
    assert_eq!(
        scene
            .session.document
            .entities()
            .filter(|e| matches!(e, EntityType::MText(text) if text.value == "note"))
            .count(),
        1
    );
}

#[test]
fn leader_explode_replacements_preserve_unexploded_linked_entities() {
    for (explode_leader, explode_annotation) in [(true, true), (true, false), (false, true)] {
        let mut scene = crate::scene::Scene::new();
        let mut mtext = document::entities::MText::new();
        mtext.value = "note".into();
        let annotation = scene.add_entity(EntityType::MText(Box::new(mtext)));
        let mut leader = explode_test_leader(true);
        leader.annotation_handle = annotation;
        let leader_handle = scene.add_entity(EntityType::Leader(Box::new(leader)));
        // This linked leader is also selected but cannot produce any pieces.
        let mut empty = document::entities::Leader::new();
        empty.vertices.clear();
        empty.annotation_handle = annotation;
        let empty_handle = scene.add_entity(EntityType::Leader(Box::new(empty)));
        let mut handles = vec![empty_handle];
        if explode_leader {
            handles.push(leader_handle);
        }
        if explode_annotation {
            handles.push(annotation);
        }
        let selected: Vec<_> = handles
            .iter()
            .map(|&h| (h, scene.session.document.get_entity(h).unwrap()))
            .collect();
        let replacements = plan_explode(&selected, &scene.session.document);
        assert_eq!(
            replacements.len(),
            explode_leader as usize + explode_annotation as usize
        );
        apply_explode_replacements(&mut scene, replacements);
        assert_eq!(
            scene.session.document.get_entity(leader_handle).is_none(),
            explode_leader
        );
        assert_eq!(
            scene.session.document.get_entity(annotation).is_none(),
            explode_annotation
        );
        assert!(scene.session.document.get_entity(empty_handle).is_some());
        let entities: Vec<_> = scene.session.document.entities().collect();
        assert_eq!(
            entities
                .iter()
                .filter(|e| matches!(e, EntityType::Line(_)))
                .count(),
            explode_leader as usize
        );
        assert_eq!(
            entities
                .iter()
                .filter(|e| matches!(e, EntityType::Solid(_)))
                .count(),
            explode_leader as usize
        );
        let notes: Vec<_> = entities
            .iter()
            .filter_map(|e| match e {
                EntityType::Text(text) => Some(text.value.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            notes,
            if explode_annotation {
                vec!["note"]
            } else {
                vec![]
            }
        );
    }
}
