//! `-LINETYPE` Create, Rename and Delete, and the rules of the shared linetype
//! service behind them.
use super::purge::{purge_pass, KINDS, LINETYPES};
use super::*;
use crate::scene::linetype_service as service;
use document::entities::multileader::{LeaderLine, LeaderRoot};
use document::entities::{AttributeEntity, Insert, Line, LwPolyline, LwVertex, MultiLeader, Table};
use document::objects::{MLineStyle, MLineStyleElement, MultiLeaderStyle, ObjectType};
use document::tables::{BlockRecord, Layer, LineType};
use document::types::{Handle, Vector2, Vector3};
use document::{Document, EntityType};
use std::collections::HashSet;

/// Asymmetric on purpose: every element differs, and a dot sits mid-pattern.
const CREATE_FENCE: &str = r#"-LINETYPE CREATE FENCE "Fence line" 1.5,-0.25,0,-0.75"#;

fn fresh() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

fn with_fence() -> OpenCADStudio {
    let mut app = fresh();
    run(&mut app, CREATE_FENCE);
    assert!(doc(&app).line_types.contains("FENCE"), "{}", output(&app));
    app
}

fn run(app: &mut OpenCADStudio, line: &str) {
    let _ = app.run_command_line(line);
}

fn doc(app: &OpenCADStudio) -> &Document {
    &app.tabs[app.active_tab].scene.session.document
}

fn doc_mut(app: &mut OpenCADStudio) -> &mut Document {
    let i = app.active_tab;
    &mut app.tabs[i].scene.session.document
}

fn output(app: &OpenCADStudio) -> String {
    app.command_line
        .history
        .iter()
        .map(|entry| entry.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn lengths(app: &OpenCADStudio, name: &str) -> Vec<f64> {
    doc(app)
        .line_types
        .get(name)
        .unwrap_or_else(|| panic!("{name} missing"))
        .elements
        .iter()
        .map(|element| element.length)
        .collect()
}

fn undo_depth(app: &OpenCADStudio) -> usize {
    app.tabs[app.active_tab].history.undo_stack.len()
}

fn add_line(app: &mut OpenCADStudio, linetype: &str) -> Handle {
    let mut line = Line::from_points(Vector3::ZERO, Vector3::new(10.0, 4.0, 0.0));
    line.common.linetype = linetype.to_string();
    doc_mut(app).add_entity(EntityType::Line(line)).unwrap()
}

fn add_layer(app: &mut OpenCADStudio, name: &str, linetype: &str) {
    let mut layer = Layer::new(name);
    layer.handle = doc_mut(app).allocate_handle();
    layer.line_type = linetype.to_string();
    doc_mut(app).layers.add(layer).unwrap();
}

/// A block definition whose only content is a line in `linetype`.
fn add_block_content(app: &mut OpenCADStudio, linetype: &str) -> Handle {
    let owner = doc_mut(app).allocate_handle();
    let mut block = BlockRecord::new("HOLDER");
    block.handle = owner;
    doc_mut(app).block_records.add(block).unwrap();
    let mut line = Line::from_points(Vector3::ZERO, Vector3::new(3.0, 7.0, 0.0));
    line.common.owner_handle = owner;
    line.common.linetype = linetype.to_string();
    doc_mut(app).add_entity(EntityType::Line(line)).unwrap()
}

/// An insert whose attribute is the only thing in `linetype`.
fn add_attribute(app: &mut OpenCADStudio, linetype: &str) -> Handle {
    let mut attribute = AttributeEntity::new("TAG".into(), "VALUE".into());
    attribute.common.linetype = linetype.to_string();
    let mut insert = Insert::new("HOLDER", Vector3::ZERO);
    insert.attributes.push(attribute);
    doc_mut(app).add_entity(EntityType::Insert(Box::new(insert))).unwrap()
}

fn attribute_linetype(app: &OpenCADStudio, handle: Handle) -> String {
    match doc(app).get_entity(handle) {
        Some(EntityType::Insert(insert)) => insert.attributes[0].common.linetype.clone(),
        other => panic!("not an insert: {other:?}"),
    }
}

fn add_mline_style(app: &mut OpenCADStudio, linetype: &str) -> Handle {
    let handle = doc_mut(app).allocate_handle();
    let mut style = MLineStyle::new("TWIN");
    style.handle = handle;
    let mut element = MLineStyleElement::new(0.5);
    element.linetype = linetype.to_string();
    style.elements.push(element);
    doc_mut(app)
        .objects
        .insert(handle, ObjectType::MLineStyle(style));
    handle
}

/// Gives `layer` the linetype FENCE in a new viewport only.
fn override_in_viewport(app: &mut OpenCADStudio, layer: &str) -> Handle {
    use document::objects::{KnownXRecordKind, XRecordValue};
    let fence = fence_handle(app);
    let doc = doc_mut(app);
    let viewport = document::entities::Viewport::new();
    let viewport = doc
        .add_entity(EntityType::Viewport(Box::new(viewport)))
        .unwrap();
    let layer = doc.layers.get(layer).unwrap().handle;
    assert!(doc.set_layer_viewport_override(
        layer,
        KnownXRecordKind::LayerViewportLinetypeOverride,
        viewport,
        XRecordValue::Handle(fence),
    ));
    viewport
}

fn mline_style_linetype(app: &OpenCADStudio, handle: Handle) -> String {
    match doc(app).objects.get(&handle) {
        Some(ObjectType::MLineStyle(style)) => style.elements[0].linetype.clone(),
        other => panic!("not a multiline style: {other:?}"),
    }
}

fn entity_linetype(app: &OpenCADStudio, handle: Handle) -> String {
    doc(app)
        .get_entity(handle)
        .expect("entity")
        .common()
        .linetype
        .clone()
}

fn fence_handle(app: &OpenCADStudio) -> Handle {
    doc(app).line_types.get("FENCE").unwrap().handle
}

fn purgeable(app: &OpenCADStudio) -> Vec<String> {
    let mut wanted = [false; KINDS];
    wanted[LINETYPES] = true;
    purge_pass(doc(app), &[], wanted, "")[LINETYPES].clone()
}

// ── Create ───────────────────────────────────────────────────────────────

#[test]
fn create_keeps_an_asymmetric_pattern_exactly() {
    let mut app = fresh();
    run(
        &mut app,
        r#"-LINETYPE CREATE "My Fence" "Fence line" 1.5,-0.25,0,-0.75"#,
    );
    let linetype = doc(&app).line_types.get("My Fence").unwrap_or_else(|| panic!("{}", output(&app)));
    assert_eq!(linetype.name, "My Fence", "the typed spelling is kept");
    assert_eq!(linetype.description, "Fence line");
    assert_eq!(linetype.pattern_length, 2.5);
    assert!(!linetype.handle.is_null());
    assert_eq!(lengths(&app, "My Fence"), vec![1.5, -0.25, 0.0, -0.75]);
    assert!(app.tabs[app.active_tab].dirty);
}

#[test]
fn create_without_a_description_takes_the_pattern_as_the_last_word() {
    let mut app = fresh();
    run(&mut app, "-LINETYPE CREATE PLAIN 2,-1");
    assert_eq!(lengths(&app, "PLAIN"), vec![2.0, -1.0]);
    assert_eq!(doc(&app).line_types.get("PLAIN").unwrap().description, "");
}

#[test]
fn create_refuses_bad_input_and_takes_no_undo_step() {
    let thirteen = ["1,-1"; 7].join(",");
    let twelve_ok = ["1,-1"; 6].join(",");
    let refused: Vec<(String, &str)> = vec![
        (r#"-LINETYPE CREATE "" 1,-1"#.into(), "empty name"),
        (r#"-LINETYPE CREATE "A,B" 1,-1"#.into(), "comma"),
        (r#"-LINETYPE CREATE "A|B" 1,-1"#.into(), "bar"),
        ("-LINETYPE CREATE fence 1,-1".into(), "other case of FENCE"),
        ("-LINETYPE CREATE DASHED 1,-1".into(), "catalog name"),
        ("-LINETYPE CREATE ByLayer 1,-1".into(), "built-in"),
        ("-LINETYPE CREATE X1 1".into(), "one element"),
        (format!("-LINETYPE CREATE X2 {thirteen}"), "thirteen"),
        ("-LINETYPE CREATE X3 1,2".into(), "no gap"),
        ("-LINETYPE CREATE X4 -1,1".into(), "leading gap"),
        ("-LINETYPE CREATE X5 1,NaN".into(), "NaN"),
        ("-LINETYPE CREATE X6 1,-inf".into(), "infinite"),
        ("-LINETYPE CREATE X7 1,-10000000".into(), "too long"),
        ("-LINETYPE CREATE X8 1,abc".into(), "not a number"),
    ];
    let mut app = with_fence();
    let dashed_before = doc(&app).line_types.contains("DASHED");
    for (line, label) in refused {
        let count = doc(&app).line_types.len();
        let depth = undo_depth(&app);
        run(&mut app, &line);
        assert_eq!(doc(&app).line_types.len(), count, "{label}: {line}");
        assert_eq!(undo_depth(&app), depth, "{label}: undo step");
    }
    assert_eq!(
        doc(&app).line_types.contains("DASHED"),
        dashed_before,
        "a refused catalog name does not load the catalog"
    );
    assert_eq!(lengths(&app, "FENCE"), vec![1.5, -0.25, 0.0, -0.75]);
    run(&mut app, &format!("-LINETYPE CREATE TWELVE {twelve_ok}"));
    assert_eq!(lengths(&app, "TWELVE").len(), 12, "twelve is the limit");
}

// ── Rendering ────────────────────────────────────────────────────────────

fn tessellate(
    document: &Document,
    entity: EntityType,
) -> crate::scene::model::wire_model::WireModel {
    let mut wires: Vec<_> = crate::scene::tessellate_entity(
        document,
        &HashSet::default(),
        None,
        [0.0, 0.0, 0.0, 1.0],
        1.0,
        None,
        &entity,
        None,
        None,
        None,
        None,
        &HashSet::default(),
        Default::default(),
    )
    .into_iter()
    .filter(|wire| !wire.snap_only && wire.pattern_length() > 0.0)
    .collect();
    assert_eq!(wires.len(), 1, "one dashed wire expected");
    wires.remove(0)
}

fn document_with(pattern: &[f64]) -> Document {
    let mut document = Document::new();
    let linetype = service::plan_create(&document, "MY-FENCE", "", pattern).unwrap();
    service::apply_create(&mut document, linetype).unwrap();
    document
}

/// Every length differs, so a reversed or shifted pattern cannot pass.
const LAYOUT_PATTERN: [f64; 4] = [1.5, -0.25, 0.5, -0.75];

/// The drawn stretches of a dashed `wire`, as distances along it, per segment
/// of the plot's run layout: what the screen and the plot both cut.
fn drawn_spans(wire: &crate::scene::model::wire_model::WireModel) -> Vec<[f32; 2]> {
    let step = |a: [f32; 3], b: [f32; 3]| {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    };
    let total: f32 = wire.points.windows(2).map(|p| step(p[0], p[1])).sum();
    let mut spans: Vec<[f32; 2]> = Vec::new();
    let mut at = 0.0_f32;
    for segment in wire.points.windows(2) {
        let length = step(segment[0], segment[1]);
        for range in crate::output::pdf_export::dash_ranges(
            at,
            at + length,
            total,
            wire.pattern_length(),
            &wire.pattern(),
            0.0,
        ) {
            let span = [at + range[0] * length, at + range[1] * length];
            match spans.last_mut() {
                Some(last) if (last[1] - span[0]).abs() < 1e-3 => last[1] = span[1],
                _ => spans.push(span),
            }
        }
        at += length;
    }
    spans
}

/// A 7.5 run of the 3.0 period: A alignment puts a full dash at each end.
fn assert_layout(spans: &[[f32; 2]]) {
    let want = [
        [0.0, 1.5],
        [1.75, 2.25],
        [3.0, 4.5],
        [4.75, 5.25],
        [6.0, 7.5],
    ];
    assert_eq!(spans.len(), want.len(), "{spans:?}");
    for (span, want) in spans.iter().zip(want) {
        assert!((span[0] - want[0]).abs() < 1e-3, "{spans:?}");
        assert!((span[1] - want[1]).abs() < 1e-3, "{spans:?}");
    }
}

#[test]
fn a_created_linetype_lays_out_along_an_angled_line() {
    let document = document_with(&LAYOUT_PATTERN);
    let (sin, cos) = 30.0_f64.to_radians().sin_cos();
    let mut line = Line::from_points(
        Vector3::new(4.0, -3.0, 0.0),
        Vector3::new(4.0 + 7.5 * cos, -3.0 + 7.5 * sin, 0.0),
    );
    line.common.linetype = "MY-FENCE".into();
    let wire = tessellate(&document, EntityType::Line(line));
    assert_eq!(wire.pattern_length(), 3.0);
    assert_eq!(&wire.pattern()[..4], &[1.5, -0.25, 0.5, -0.75]);
    let (first, last) = (wire.points[0], *wire.points.last().unwrap());
    assert!(((last[1] - first[1]) / (last[0] - first[0]) - (sin / cos) as f32).abs() < 1e-4);
    assert_layout(&drawn_spans(&wire));
}

#[test]
fn a_created_linetype_walks_around_a_polyline_corner() {
    let document = document_with(&LAYOUT_PATTERN);
    // 3.7 up at 30 degrees, then 3.8 down at 45: the corner falls inside the
    // second long dash (3.0 to 4.5), which must carry across it unbroken.
    let (sin, cos) = 30.0_f64.to_radians().sin_cos();
    let corner = (3.7 * cos, 3.7 * sin);
    let run = 3.8 * std::f64::consts::FRAC_1_SQRT_2;
    let mut polyline = LwPolyline {
        vertices: [(0.0, 0.0), corner, (corner.0 + run, corner.1 - run)]
            .iter()
            .map(|&(x, y)| LwVertex::new(Vector2::new(x, y)))
            .collect(),
        plinegen: true,
        ..Default::default()
    };
    polyline.common.linetype = "MY-FENCE".into();
    let wire = tessellate(&document, EntityType::LwPolyline(polyline));
    assert_eq!(wire.points.len(), 3, "the corner stays a vertex");
    assert_layout(&drawn_spans(&wire));
}

#[test]
fn a_dot_reaches_the_renderer_in_its_slot() {
    let document = document_with(&[1.5, -0.25, 0.0, -0.75]);
    let mut line = Line::from_points(Vector3::ZERO, Vector3::new(5.0, 3.0, 0.0));
    line.common.linetype = "MY-FENCE".into();
    let wire = tessellate(&document, EntityType::Line(line));
    assert_eq!(wire.pattern_length(), 2.5);
    assert_eq!(&wire.pattern()[..4], &[1.5, -0.25, 0.0, -0.75]);
}

// ── Rename ───────────────────────────────────────────────────────────────

#[test]
fn rename_follows_every_named_reference_and_keeps_the_handle() {
    let mut app = with_fence();
    let entity = add_line(&mut app, "FENCE");
    let nested = add_block_content(&mut app, "fence");
    let insert = add_attribute(&mut app, "FENCE");
    let mline = add_mline_style(&mut app, "FENCE");
    add_layer(&mut app, "WALLS", "FENCE");
    doc_mut(&mut app).capture_layer_state("SAVED", "");
    doc_mut(&mut app).header.current_linetype_name = "FENCE".into();
    let handle = doc(&app).line_types.get("FENCE").unwrap().handle;
    doc_mut(&mut app)
        .dim_styles
        .iter_mut()
        .next()
        .expect("a dimension style")
        .dimltex1_handle = handle;

    run(&mut app, r#"-LINETYPE RENAME FENCE "Site Fence""#);

    assert!(!doc(&app).line_types.contains("FENCE"), "{}", output(&app));
    let renamed = doc(&app).line_types.get("Site Fence").expect("renamed");
    assert_eq!(renamed.handle, handle);
    assert_eq!(entity_linetype(&app, entity), "Site Fence");
    assert_eq!(entity_linetype(&app, nested), "Site Fence", "block content");
    assert_eq!(attribute_linetype(&app, insert), "Site Fence");
    assert_eq!(mline_style_linetype(&app, mline), "Site Fence");
    assert_eq!(
        doc(&app).layers.get("WALLS").unwrap().line_type,
        "Site Fence"
    );
    assert_eq!(doc(&app).header.current_linetype_name, "Site Fence");
    let state = doc(&app).layer_state("SAVED").expect("state");
    let row = state
        .layers
        .iter()
        .find(|l| l.layer_name == "WALLS")
        .unwrap();
    assert_eq!(row.line_type, "Site Fence", "saved layer state");
    assert_eq!(
        doc(&app).dim_styles.iter().next().unwrap().dimltex1_handle,
        handle,
        "a reference by handle needs no update"
    );
}

#[test]
fn rename_refuses_protected_and_taken_names() {
    let mut app = with_fence();
    run(&mut app, "-LINETYPE CREATE OTHER 1,-1");
    let mut bound = LineType::new("XR|DASH");
    bound.handle = doc_mut(&mut app).allocate_handle();
    bound.xref_dependent = true;
    doc_mut(&mut app).line_types.add(bound).unwrap();
    for line in [
        "-LINETYPE RENAME ByLayer NEW1",
        "-LINETYPE RENAME ByBlock NEW2",
        "-LINETYPE RENAME Continuous NEW3",
        r#"-LINETYPE RENAME "XR|DASH" NEW4"#,
        "-LINETYPE RENAME FENCE other",
        "-LINETYPE RENAME FENCE DASHED",
        "-LINETYPE RENAME FENCE ByBlock",
        r#"-LINETYPE RENAME FENCE "A,B""#,
        "-LINETYPE RENAME MISSING NEW5",
    ] {
        let depth = undo_depth(&app);
        run(&mut app, line);
        assert_eq!(undo_depth(&app), depth, "{line}");
        assert!(doc(&app).line_types.contains("FENCE"), "{line}");
        assert!(doc(&app).line_types.contains("OTHER"), "{line}");
        assert!(doc(&app).line_types.contains("XR|DASH"), "{line}");
    }
    assert!(!doc(&app).line_types.contains("NEW1"));
}

#[test]
fn a_change_of_case_is_a_rename() {
    let mut app = with_fence();
    run(&mut app, "-LINETYPE RENAME FENCE Fence");
    assert_eq!(doc(&app).line_types.get("FENCE").unwrap().name, "Fence");
}

#[test]
fn the_rename_command_also_reaches_attributes() {
    let mut app = with_fence();
    let insert = add_attribute(&mut app, "FENCE");
    run(&mut app, "RENAME LINETYPE FENCE POSTS");
    assert_eq!(
        attribute_linetype(&app, insert),
        "POSTS",
        "{}",
        output(&app)
    );
}

#[test]
fn rename_keeps_quoted_names_with_spaces_whole() {
    let mut app = with_fence();
    run(&mut app, r#"RENAME LINETYPE FENCE "Fence posts""#);
    assert!(
        doc(&app).line_types.contains("Fence posts"),
        "{}",
        output(&app)
    );
    run(&mut app, r#"RENAME LINETYPE "Fence posts" POSTS"#);
    assert!(doc(&app).line_types.contains("POSTS"), "{}", output(&app));
}

#[test]
fn stepped_rename_accepts_a_name_with_spaces() {
    let mut app = with_fence();
    run(&mut app, "-RENAME");
    for answer in ["LINETYPE", "FENCE", "Fence posts"] {
        let _ = app.feed_command(crate::command::StepInput::Text(answer.into()));
    }
    assert!(
        doc(&app).line_types.contains("Fence posts"),
        "{}",
        output(&app)
    );
}

// ── Delete ───────────────────────────────────────────────────────────────

fn assert_delete_refused(app: &mut OpenCADStudio, label: &str) {
    let depth = undo_depth(app);
    run(app, "-LINETYPE DELETE FENCE");
    assert!(doc(app).line_types.contains("FENCE"), "{label}");
    assert_eq!(undo_depth(app), depth, "{label}: undo step");
    assert!(output(app).contains("PURGE"), "{label}: {}", output(app));
    assert!(
        !purgeable(app).iter().any(|name| name == "FENCE"),
        "{label}: PURGE agrees"
    );
}

#[test]
fn delete_refuses_each_kind_of_use() {
    type Setup = fn(&mut OpenCADStudio);
    let uses: [(&str, Setup); 13] = [
        ("entity", |app| {
            add_line(app, "FENCE");
        }),
        ("entity in another case", |app| {
            add_line(app, "fence");
        }),
        ("layer", |app| add_layer(app, "WALLS", "FENCE")),
        ("layer in one viewport", |app| {
            override_in_viewport(app, "0");
        }),
        ("block content", |app| {
            add_block_content(app, "FENCE");
        }),
        ("attribute only", |app| {
            add_attribute(app, "FENCE");
        }),
        ("current", |app| {
            doc_mut(app).header.current_linetype_name = "FENCE".into();
        }),
        ("dimension style", |app| {
            let handle = doc(app).line_types.get("FENCE").unwrap().handle;
            doc_mut(app)
                .dim_styles
                .iter_mut()
                .next()
                .expect("a dimension style")
                .dimltex2_handle = handle;
        }),
        ("multiline style", |app| {
            add_mline_style(app, "FENCE");
        }),
        ("multileader", |app| {
            let mut leader = MultiLeader::new();
            leader.line_type_handle = Some(fence_handle(app));
            let entity = EntityType::MultiLeader(Box::new(leader));
            doc_mut(app).add_entity(entity).unwrap();
        }),
        ("multileader leader line", |app| {
            let mut root = LeaderRoot::default();
            let line = LeaderLine {
                line_type_handle: Some(fence_handle(app)),
                ..Default::default()
            };
            root.lines.push(line);
            let mut leader = MultiLeader::new();
            leader.context.leader_roots.push(root);
            let entity = EntityType::MultiLeader(Box::new(leader));
            doc_mut(app).add_entity(entity).unwrap();
        }),
        ("multileader style", |app| {
            let handle = doc_mut(app).allocate_handle();
            let mut style = MultiLeaderStyle::new("CALLOUT");
            style.handle = handle;
            style.line_type_handle = Some(fence_handle(app));
            doc_mut(app)
                .objects
                .insert(handle, ObjectType::MultiLeaderStyle(Box::new(style)));
        }),
        ("table cell border", |app| {
            let mut table = Table::new(Vector3::ZERO, 2, 2);
            table.rows[1].cells[1]
                .style
                .get_or_insert_with(Default::default)
                .left_border
                .line_type_handle = Some(fence_handle(app));
            let entity = EntityType::Table(Box::new(table));
            doc_mut(app).add_entity(entity).unwrap();
        }),
    ];
    for (label, setup) in uses {
        let mut app = with_fence();
        setup(&mut app);
        assert_delete_refused(&mut app, label);
    }
}

#[test]
fn delete_refuses_a_linetype_a_saved_layer_state_restores() {
    let mut app = with_fence();
    add_layer(&mut app, "WALLS", "FENCE");
    doc_mut(&mut app).capture_layer_state("SAVED", "");
    doc_mut(&mut app).layers.get_mut("WALLS").unwrap().line_type = "Continuous".into();
    assert_delete_refused(&mut app, "layer state");
}

#[test]
fn delete_refuses_builtins_and_xref_linetypes() {
    let mut app = fresh();
    let mut bound = LineType::new("XR|DASH");
    bound.handle = doc_mut(&mut app).allocate_handle();
    bound.xref_dependent = true;
    doc_mut(&mut app).line_types.add(bound).unwrap();
    run(&mut app, r#"-LINETYPE DELETE "XR|DASH""#);
    assert!(doc(&app).line_types.contains("XR|DASH"));
    for builtin in ["ByLayer", "ByBlock", "Continuous"] {
        assert!(
            matches!(
                service::plan_delete(doc(&app), builtin),
                Err(service::LinetypeError::Protected(_) | service::LinetypeError::NotFound(_))
            ),
            "{builtin}"
        );
    }
}

/// A layer still draws with the linetype a viewport gives it after a PURGE;
/// when the layer goes, the linetype goes with it.
#[test]
fn purge_keeps_a_linetype_as_long_as_a_layer_has_it_in_a_viewport() {
    use ocs_model::display::linetype_style::layer_linetype_name_for_viewport;
    let mut app = with_fence();
    let viewport = override_in_viewport(&mut app, "0");
    run(&mut app, "PURGE ALL");
    let shown = layer_linetype_name_for_viewport(doc(&app), "0", Some(viewport));
    assert_eq!(shown, "FENCE");

    let mut app = with_fence();
    add_layer(&mut app, "UNUSED", "Continuous");
    override_in_viewport(&mut app, "UNUSED");
    run(&mut app, "PURGE ALL");
    assert!(!doc(&app).layers.contains("UNUSED"), "{}", output(&app));
    assert!(!doc(&app).line_types.contains("FENCE"), "{}", output(&app));
}

#[test]
fn an_unused_linetype_can_be_deleted_and_purge_agrees() {
    let mut app = with_fence();
    assert!(purgeable(&app).iter().any(|name| name == "FENCE"));
    run(&mut app, "-LINETYPE DELETE fence");
    assert!(!doc(&app).line_types.contains("FENCE"), "{}", output(&app));
}

// ── Undo ─────────────────────────────────────────────────────────────────

#[test]
fn create_undoes_in_one_step() {
    let mut app = fresh();
    let depth = undo_depth(&app);
    run(&mut app, CREATE_FENCE);
    app.finish_pending_history(app.active_tab);
    assert_eq!(undo_depth(&app), depth + 1);
    app.undo_steps(1);
    assert!(!doc(&app).line_types.contains("FENCE"));
}

#[test]
fn rename_undoes_in_one_step_and_restores_references() {
    let mut app = with_fence();
    let entity = add_line(&mut app, "FENCE");
    let insert = add_attribute(&mut app, "FENCE");
    let mline = add_mline_style(&mut app, "FENCE");
    add_layer(&mut app, "WALLS", "FENCE");
    doc_mut(&mut app).capture_layer_state("SAVED", "");
    app.finish_pending_history(app.active_tab);
    let depth = undo_depth(&app);
    run(&mut app, "-LINETYPE RENAME FENCE POSTS");
    app.finish_pending_history(app.active_tab);
    assert_eq!(undo_depth(&app), depth + 1);
    app.undo_steps(1);
    assert!(doc(&app).line_types.contains("FENCE"));
    assert!(!doc(&app).line_types.contains("POSTS"));
    assert_eq!(entity_linetype(&app, entity), "FENCE");
    assert_eq!(attribute_linetype(&app, insert), "FENCE");
    assert_eq!(mline_style_linetype(&app, mline), "FENCE");
    assert_eq!(doc(&app).layers.get("WALLS").unwrap().line_type, "FENCE");
    let state = doc(&app).layer_state("SAVED").expect("state");
    let row = state
        .layers
        .iter()
        .find(|l| l.layer_name == "WALLS")
        .unwrap();
    assert_eq!(row.line_type, "FENCE", "saved layer state");
}

#[test]
fn delete_undoes_in_one_step() {
    let mut app = with_fence();
    app.finish_pending_history(app.active_tab);
    let depth = undo_depth(&app);
    run(&mut app, "-LINETYPE DELETE FENCE");
    app.finish_pending_history(app.active_tab);
    assert_eq!(undo_depth(&app), depth + 1);
    app.undo_steps(1);
    assert_eq!(lengths(&app, "FENCE"), vec![1.5, -0.25, 0.0, -0.75]);
}

// ── New objects ──────────────────────────────────────────────────────────

/// Through the messages the command line sends when the user presses Enter.
fn typed(app: &mut OpenCADStudio, line: &str) {
    let _ = app.update(Message::CommandInput(line.to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

fn drawn_after(app: &mut OpenCADStudio, known: usize) -> String {
    typed(app, "LINE");
    typed(app, "0,0");
    typed(app, "@20<30");
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    let entity = doc(app).entities().nth(known).expect("the line was drawn");
    entity.common().linetype.clone()
}

#[test]
fn the_first_line_after_set_takes_the_new_linetype() {
    let mut app = with_fence();
    app.tabs[app.active_tab].is_start = false;
    assert!(
        app.ribbon
            .available_linetypes
            .iter()
            .any(|item| item.name == "FENCE"),
        "the ribbon lists a new linetype"
    );
    typed(&mut app, "-LINETYPE SET FENCE");
    assert_eq!(app.ribbon.active_linetype, "FENCE");
    assert_eq!(drawn_after(&mut app, 0), "FENCE");
    typed(&mut app, "LINETYPE SET ByLayer");
    assert_eq!(app.ribbon.active_linetype, "ByLayer");
}

#[test]
fn renaming_the_current_linetype_keeps_new_lines_on_it() {
    let mut app = with_fence();
    app.tabs[app.active_tab].is_start = false;
    typed(&mut app, "-LINETYPE SET FENCE");
    typed(&mut app, "-LINETYPE RENAME FENCE POSTS");
    assert_eq!(app.ribbon.active_linetype, "POSTS");
    assert_eq!(drawn_after(&mut app, 0), "POSTS");
}

// ── Scripts and the existing options ─────────────────────────────────────

fn script(app: &mut OpenCADStudio, line: &str) {
    let _ = app.update(Message::Script(ScriptMsg::Line(line.into())));
}

#[test]
fn quoted_names_work_from_a_script() {
    let mut app = fresh();
    script(
        &mut app,
        r#"-LINETYPE CREATE "My Fence" "A fence, two words" 1.5,-0.25"#,
    );
    assert_eq!(
        doc(&app)
            .line_types
            .get("My Fence")
            .unwrap_or_else(|| panic!("{}", output(&app)))
            .description,
        "A fence, two words"
    );
    script(&mut app, r#"-LINETYPE SET "My Fence""#);
    assert_eq!(doc(&app).header.current_linetype_name, "My Fence");
    script(&mut app, "-LINETYPE SET Continuous");
    script(&mut app, r#"-LINETYPE RENAME "My Fence" "Your Fence""#);
    assert!(doc(&app).line_types.contains("Your Fence"));
    script(&mut app, r#"-LINETYPE DELETE "Your Fence""#);
    assert!(
        !doc(&app).line_types.contains("Your Fence"),
        "{}",
        output(&app)
    );
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
}

#[test]
fn the_bare_command_prompts_for_each_value() {
    let mut app = fresh();
    for answer in ["-LINETYPE", "C", "ASKED", "", "2,-1"] {
        script(&mut app, answer);
    }
    assert_eq!(lengths(&app, "ASKED"), vec![2.0, -1.0], "{}", output(&app));
    assert_eq!(doc(&app).line_types.get("ASKED").unwrap().description, "");
    for answer in ["-LINETYPE", "R", "ASKED", "ANSWERED"] {
        script(&mut app, answer);
    }
    assert!(
        doc(&app).line_types.contains("ANSWERED"),
        "{}",
        output(&app)
    );
    for answer in ["-LINETYPE", "D", "ANSWERED"] {
        script(&mut app, answer);
    }
    assert!(
        !doc(&app).line_types.contains("ANSWERED"),
        "{}",
        output(&app)
    );
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
}

#[test]
fn list_set_and_load_keep_working() {
    let mut app = with_fence();
    run(&mut app, "-LINETYPE LIST");
    assert!(
        output(&app).contains("FENCE (Fence line)"),
        "{}",
        output(&app)
    );
    run(&mut app, "LINETYPE LIST");
    run(&mut app, "LINETYPE SET FENCE");
    assert_eq!(doc(&app).header.current_linetype_name, "FENCE");
    run(&mut app, "-LINETYPE SET ByLayer");
    assert_eq!(doc(&app).header.current_linetype_name, "ByLayer");
    let before = output(&app);
    run(&mut app, "-LINETYPE LOAD");
    assert!(
        !output(&app)[before.len()..].contains("Usage"),
        "{}",
        output(&app)
    );
}

/// A `.lin` file with two linetypes the bundled library does not have.
fn lin_file(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("zz.lin");
    std::fs::write(&path, "*ZIGA,Zig a\nA,2,-1\n*ZIGB,Zig b\nA,3,-1,0,-1\n").unwrap();
    path
}

#[test]
fn load_takes_names_and_a_file_without_a_dialog() {
    let dir = tempfile::tempdir().unwrap();
    let path = lin_file(dir.path());
    let mut app = fresh();
    let depth = undo_depth(&app);
    run(&mut app, &format!("-LINETYPE LOAD ZIGA \"{}\"", path.display()));
    app.finish_pending_history(app.active_tab);
    let lt = doc(&app).line_types.get("ZIGA").expect("ZIGA loaded");
    assert_eq!(lt.description, "Zig a");
    assert!(!doc(&app).line_types.contains("ZIGB"), "only the named one");
    assert_eq!(undo_depth(&app), depth + 1, "one undo step");
    assert!(app.tabs[app.active_tab].active_cmd.is_none(), "no dialog waits");

    // A wildcard, a name loaded already, a name the file lacks.
    let before = output(&app).len();
    run(&mut app, &format!("-LINETYPE LOAD ZIG*,NOPE \"{}\"", path.display()));
    assert!(doc(&app).line_types.contains("ZIGB"), "{}", output(&app));
    let said = output(&app)[before..].to_string();
    assert!(said.contains("\"ZIGA\" is already loaded"), "{said}");
    assert!(said.contains("\"NOPE\" not found"), "{said}");
}

#[test]
fn load_reads_the_library_when_the_file_is_not_found() {
    let mut app = fresh();
    let name = crate::io::linetypes::source_entries(&crate::io::linetypes::catalog_source())
        .into_iter()
        .map(|(name, _, _)| name)
        .find(|name| !doc(&app).line_types.contains(name))
        .expect("a library linetype the new drawing lacks");
    run(&mut app, &format!("-LINETYPE LOAD {name} no-such-file.lin"));
    assert!(doc(&app).line_types.contains(&name), "{}", output(&app));
    assert!(output(&app).contains("not found; using the program's linetype library"));
}

#[test]
fn stepped_load_asks_for_the_names_and_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = lin_file(dir.path());
    let mut app = fresh();
    run(&mut app, "-LINETYPE");
    for answer in ["_L", "ZIGB", &path.display().to_string()] {
        let _ = app.feed_command(crate::command::StepInput::Text(answer.into()));
    }
    assert!(doc(&app).line_types.contains("ZIGB"), "{}", output(&app));
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
}

#[test]
fn a_lowercase_command_line_works() {
    let mut app = fresh();
    run(&mut app, "-linetype create lower 1,-1");
    assert!(doc(&app).line_types.contains("lower"), "{}", output(&app));
    run(&mut app, "-linetype");
    assert!(
        app.tabs[app.active_tab].active_cmd.is_some(),
        "the prompts start"
    );
}

#[test]
fn a_wrong_argument_count_prints_the_usage() {
    let mut app = fresh();
    run(&mut app, "-LINETYPE RENAME ONLY");
    assert!(
        output(&app).contains("Usage: -LINETYPE"),
        "{}",
        output(&app)
    );
}

#[test]
fn split_quoted_keeps_quoted_runs_together() {
    assert_eq!(
        dash::split_quoted(r#"CREATE "My Fence" "" 1,-1"#),
        vec!["CREATE", "My Fence", "", "1,-1"]
    );
    assert_eq!(dash::split_quoted("  A   B "), vec!["A", "B"]);
    assert!(dash::split_quoted("").is_empty());
}

// ── Linetype files ───────────────────────────────────────────────────────

use super::linetype_library_lock as library_lock;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::ScriptMsg;

fn file_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ocs lin cmd {tag} {}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn loaded_from(path: &std::path::Path) -> Document {
    let mut document = Document::new();
    let text = std::fs::read_to_string(path).unwrap();
    crate::catalog::linetypes::populate_document_from_source(&mut document, &text, None);
    document
}

#[test]
fn an_exported_linetype_draws_the_same_after_loading() {
    let mut app = fresh();
    run(&mut app, "-LINETYPE CREATE MY-FENCE 1.5,-0.25,0.5,-0.75");
    let dir = file_dir("export");
    // A path with spaces, and no extension: .lin is added.
    let path = dir.join("my fence");
    run(
        &mut app,
        &format!(r#"-LINETYPE EXPORT MY-FENCE "{}""#, path.display()),
    );
    let written = dir.join("my fence.lin");
    assert!(written.is_file(), "{}", output(&app));
    assert!(
        output(&app).contains("Wrote 1 linetype(s)"),
        "{}",
        output(&app)
    );
    let document = loaded_from(&written);
    assert_eq!(
        document.line_types.get("MY-FENCE").unwrap().pattern_length,
        3.0
    );

    let (sin, cos) = 30.0_f64.to_radians().sin_cos();
    let corner = (3.7 * cos, 3.7 * sin);
    let run_out = 3.8 * std::f64::consts::FRAC_1_SQRT_2;
    let mut polyline = LwPolyline {
        vertices: [(0.0, 0.0), corner, (corner.0 + run_out, corner.1 - run_out)]
            .iter()
            .map(|&(x, y)| LwVertex::new(Vector2::new(x, y)))
            .collect(),
        plinegen: true,
        ..Default::default()
    };
    polyline.common.linetype = "MY-FENCE".into();
    let wire = tessellate(&document, EntityType::LwPolyline(polyline));
    assert_layout(&drawn_spans(&wire));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn export_selects_by_name_list_and_wildcard() {
    let mut app = with_fence();
    run(&mut app, "-LINETYPE CREATE FARM 2,-1");
    run(&mut app, "-LINETYPE CREATE POSTS 3,-1");
    let dir = file_dir("select");
    let names = |path: &std::path::Path| -> Vec<String> {
        let mut found: Vec<String> = loaded_from(path)
            .line_types
            .iter()
            .filter(|linetype| !linetype.elements.is_empty())
            .map(|linetype| linetype.name.clone())
            .collect();
        found.sort();
        found
    };
    let list = dir.join("list.lin");
    run(
        &mut app,
        &format!(r#"-LINETYPE EXPORT "fence,POSTS" "{}""#, list.display()),
    );
    assert_eq!(names(&list), vec!["FENCE", "POSTS"], "{}", output(&app));
    let wild = dir.join("wild.lin");
    run(
        &mut app,
        &format!(r#"-LINETYPE EXPORT F* "{}""#, wild.display()),
    );
    let found = names(&wild);
    assert!(found.contains(&"FENCE".to_owned()) && found.contains(&"FARM".to_owned()));
    assert!(!found.contains(&"POSTS".to_owned()));
    let all = dir.join("all.lin");
    run(
        &mut app,
        &format!(r#"-LINETYPE EXPORT * "{}""#, all.display()),
    );
    assert!(
        names(&all).contains(&"POSTS".to_owned()),
        "{}",
        output(&app)
    );
    assert!(output(&app).contains("Skipped"), "{}", output(&app));
    assert!(output(&app).contains("Continuous"), "{}", output(&app));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn export_to_a_bad_place_writes_nothing() {
    let mut app = with_fence();
    let dir = file_dir("bad");
    let missing = dir.join("no such folder").join("out.lin");
    run(
        &mut app,
        &format!(r#"-LINETYPE EXPORT FENCE "{}""#, missing.display()),
    );
    assert!(!missing.exists());
    assert!(output(&app).contains("could not write"), "{}", output(&app));
    let none = dir.join("none.lin");
    run(
        &mut app,
        &format!(r#"-LINETYPE EXPORT NOSUCH "{}""#, none.display()),
    );
    assert!(!none.exists(), "no matching linetype, no file");
    assert!(
        output(&app).contains("none of the named"),
        "{}",
        output(&app)
    );
    let leftovers: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_long_description_is_kept_with_a_warning() {
    let mut app = fresh();
    let long = "A description well past the forty-seven characters other programs allow";
    run(
        &mut app,
        &format!(r#"-LINETYPE CREATE WORDY "{long}" 1,-1"#),
    );
    let dir = file_dir("long");
    let path = dir.join("wordy.lin");
    run(
        &mut app,
        &format!(r#"-LINETYPE EXPORT WORDY "{}""#, path.display()),
    );
    assert!(
        output(&app).contains("Warning: other programs may refuse WORDY"),
        "{}",
        output(&app)
    );
    assert_eq!(
        loaded_from(&path)
            .line_types
            .get("WORDY")
            .unwrap()
            .description,
        long
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_export_prompts_ask_for_names_and_a_file() {
    let mut app = with_fence();
    // A prompt answer ends at a space; the one-line form takes quoted paths.
    let path = std::env::temp_dir().join(format!("ocs-lin-asked-{}.lin", std::process::id()));
    for answer in ["-LINETYPE", "E", "FENCE", path.to_str().unwrap()] {
        script(&mut app, answer);
    }
    assert!(path.is_file(), "{}", output(&app));
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_saved_linetype_is_offered_at_once_and_a_reload_removes_it() {
    let _guard = library_lock();
    let library = crate::catalog::linetypes::writer::library_path().unwrap();
    let _ = std::fs::remove_file(&library);
    crate::catalog::linetypes::refresh_catalog();

    let mut app = fresh();
    run(&mut app, "-LINETYPE CREATE ZZ-SAVED 7,-2,1,-3");
    assert!(!crate::catalog::linetypes::catalog_has("ZZ-SAVED"));
    run(&mut app, "-LINETYPE SAVE ZZ-SAVED");
    assert!(
        output(&app).contains("saved to your library"),
        "{}",
        output(&app)
    );
    assert!(
        crate::catalog::linetypes::catalog_has("ZZ-SAVED"),
        "no restart needed"
    );

    let mut other = Document::new();
    assert!(crate::catalog::linetypes::catalog_missing_from(&other)
        .iter()
        .any(|(name, _)| name == "ZZ-SAVED"));
    assert!(crate::catalog::linetypes::ensure_catalog_linetype(
        &mut other, "ZZ-SAVED"
    ));
    assert_eq!(
        other.line_types.get("ZZ-SAVED").unwrap().pattern_length,
        13.0
    );

    // The drawing's own definition does not follow the library.
    std::fs::remove_file(&library).unwrap();
    run(&mut app, "-LINETYPE RELOAD");
    assert!(output(&app).contains("reloaded"), "{}", output(&app));
    assert!(!crate::catalog::linetypes::catalog_has("ZZ-SAVED"));
    assert_eq!(lengths(&app, "ZZ-SAVED"), vec![7.0, -2.0, 1.0, -3.0]);
}

#[test]
fn a_reload_reads_new_files_and_the_bundled_definition_wins_a_clash() {
    let _guard = library_lock();
    let library = crate::catalog::linetypes::writer::library_path().unwrap();
    let folder = library.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&folder).unwrap();
    let dropped = folder.join("zz-dropped.lin");
    std::fs::write(
        &dropped,
        "*ZZ-DROPPED,New\nA,4,-1\n*DASHED,Hijack\nA,99,-99\n",
    )
    .unwrap();

    let mut app = fresh();
    let bundled = Document::new();
    let mut before = bundled.clone();
    crate::catalog::linetypes::populate_document(&mut before);
    let dashed = before.line_types.get("DASHED").unwrap().pattern_length;

    run(&mut app, "-LINETYPE RELOAD");
    assert!(crate::catalog::linetypes::catalog_has("ZZ-DROPPED"));
    let mut after = Document::new();
    crate::catalog::linetypes::populate_document(&mut after);
    assert_eq!(
        after.line_types.get("DASHED").unwrap().pattern_length,
        dashed
    );
    assert!(
        app.ribbon
            .available_linetypes
            .iter()
            .any(|item| item.name == "ZZ-DROPPED"),
        "the picker lists it"
    );

    std::fs::remove_file(&dropped).unwrap();
    crate::catalog::linetypes::refresh_catalog();
    assert!(!crate::catalog::linetypes::catalog_has("ZZ-DROPPED"));
}

#[test]
fn saving_refuses_a_catalog_name_and_reports_what_cannot_be_written() {
    let _guard = library_lock();
    let library = crate::catalog::linetypes::writer::library_path().unwrap();
    let _ = std::fs::remove_file(&library);
    let mut app = fresh();
    doc_mut(&mut app)
        .line_types
        .get_mut("DASHED")
        .expect("catalog loaded");
    run(&mut app, "-LINETYPE SAVE DASHED");
    assert!(output(&app).contains("already defines"), "{}", output(&app));
    run(&mut app, "-LINETYPE SAVE Continuous");
    assert!(output(&app).contains("cannot be saved"), "{}", output(&app));
    run(&mut app, "-LINETYPE SAVE NOSUCH");
    assert!(output(&app).contains("does not exist"), "{}", output(&app));
    assert!(!library.exists());
}

#[test]
fn deferred_catalog_linetype_loads_and_undoes_cleanly_for_ribbon_and_layer() {
    struct CatalogTempFile(std::path::PathBuf);
    impl Drop for CatalogTempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
            crate::catalog::linetypes::refresh_catalog();
        }
    }

    let _guard = library_lock();
    let mut app = fresh();
    let i = app.active_tab;
    let library = crate::catalog::linetypes::writer::library_path().unwrap();
    let folder = library.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&folder).unwrap();
    let dropped = folder.join("zz-undo-cat.lin");
    let _cleanup = CatalogTempFile(dropped.clone());
    std::fs::write(&dropped, "*ZZ-UNDO-CAT,Undo test\nA,4,-1\n").unwrap();
    crate::catalog::linetypes::refresh_catalog();
    assert!(crate::catalog::linetypes::catalog_has("ZZ-UNDO-CAT"));
    assert!(doc(&app).line_types.get("ZZ-UNDO-CAT").is_none());
    let prev_celtype = doc(&app).header.current_linetype_name.clone();
    let prev_celtype_handle = doc(&app).header.current_linetype_handle;

    let _ = app.update(crate::app::Message::Ribbon(crate::ui::ribbon::RibbonMsg::LinetypeChanged(
        "ZZ-UNDO-CAT".to_string(),
    )));
    assert!(
        doc(&app).line_types.get("ZZ-UNDO-CAT").is_some(),
        "ribbon pick must load catalog linetype into the document"
    );
    assert_eq!(doc(&app).header.current_linetype_name, "ZZ-UNDO-CAT");

    app.undo_active_tab();
    assert!(
        doc(&app).line_types.get("ZZ-UNDO-CAT").is_none(),
        "UNDO after RibbonLinetypeChanged must remove the auto-loaded catalog linetype"
    );
    assert_eq!(doc(&app).header.current_linetype_name, prev_celtype);
    assert_eq!(
        doc(&app).header.current_linetype_handle,
        prev_celtype_handle
    );

    app.sync_layer_panel(i);
    let idx = app.tabs[i]
        .layers
        .layers
        .iter()
        .position(|l| l.name == "0")
        .expect("layer 0 exists");
    app.tabs[i].layers.selected = Some(idx);
    app.tabs[i].layers.selected_multi.clear();
    let prev_layer_lt = doc(&app).layers.get("0").unwrap().line_type.clone();

    let prev_layerp_len = app.tabs[i].layer_previous.len();
    let _ = app.update(crate::app::Message::Layer(crate::ui::window::layers::LayerMsg::LinetypeSet(
        "ZZ-UNDO-CAT".to_string(),
    )));
    assert!(
        doc(&app).line_types.get("ZZ-UNDO-CAT").is_some(),
        "layer linetype pick must load catalog linetype into the document"
    );
    assert_eq!(doc(&app).layers.get("0").unwrap().line_type, "ZZ-UNDO-CAT");
    assert_eq!(
        app.tabs[i].layer_previous.len(),
        prev_layerp_len + 1,
        "catalog LayerLinetypeSet must also record a LAYERP snapshot"
    );

    app.undo_active_tab();
    assert!(
        doc(&app).line_types.get("ZZ-UNDO-CAT").is_none(),
        "UNDO after LayerLinetypeSet must remove the auto-loaded catalog linetype"
    );
    assert_eq!(doc(&app).layers.get("0").unwrap().line_type, prev_layer_lt);
}

