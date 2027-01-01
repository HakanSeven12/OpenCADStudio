//! Which annotative objects a layout shows when the current scale is not one of
//! theirs: Model shows them all unless the drawing says otherwise, and a paper
//! layout filters them unless that layout says otherwise: those seen through a
//! viewport by the viewport's scale, those drawn directly on the sheet by the
//! sheet's own scale.

use document::entities::Text;
use document::objects::{ObjectType, Scale};
use document::types::Vector3;
use document::{Document, EntityType, Handle};

use crate::scene::annotative::{
    annotative_offscale_for, create_annotation_context, ensure_scale_object,
};
use crate::scene::Scene;


/// The solid of a block on the sheet is picked where the sheet draws it, as
/// the representation of the scale the sheet stores, even with a viewport
/// onto the model at 1:50 picked along with the block.
#[test]
fn the_solids_of_a_block_on_the_sheet_are_picked_where_the_sheet_draws_them() {
    use document::entities::{AcisData, Insert, Solid3D};

    let body = crate::scene::model::solid_model::sphere_solid([0.0; 3], 1.0).expect("a sphere");
    let sat = crate::scene::convert::acis_export::solid_to_sat(&body).expect("its SAT");
    let mut ball = Solid3D::new();
    ball.acis_data = AcisData::from_sat(&sat.to_sat_string());
    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    scene.define_block_raw("BALL", Vector3::ZERO, vec![EntityType::Solid3D(Box::new(ball))]);
    let document = &mut scene.session.document;
    let sheet = sheet_viewport(document, &layout);
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    document.set_viewport_annotation_scale(sheet, at_1);
    let insert = document
        .add_entity_to_layout(EntityType::Insert(Box::new(Insert::new("BALL", Vector3::ZERO))), &layout)
        .unwrap();
    // At x = 0 at 1:1, its own representation; at x = 500 at 1:50.
    assert!(create_annotation_context(document, insert, at_1));
    move_insert(document, insert, 500.0);
    assert!(create_annotation_context(document, insert, at_50));
    move_insert(document, insert, 0.0);
    let viewport = content_viewport_at(document, &layout, at_50);
    scene.populate_meshes_from_document();
    scene.bump_geometry();
    scene.replace_selection([viewport, insert].into_iter().collect());

    let meshes = scene.interaction_meshes_arc();
    let bounds = meshes
        .iter()
        .find(|set| set.instance_handle == Some(insert))
        .and_then(|set| set.instance_aabb)
        .expect("the block's solid takes part in picking");
    let centre = (bounds[0] + bounds[3]) / 2.0;
    assert!(
        centre.abs() < 0.5,
        "the block's solid is picked where the sheet draws it, around x = 0; it sits around x = {centre}"
    );
}


/// The fill of a block on the sheet is picked, and tinted while selected,
/// where the sheet draws it, as the representation of the scale the sheet
/// stores, even with a viewport onto the model at 1:50 picked along with it.
#[test]
fn the_fills_of_a_block_on_the_sheet_follow_the_sheet_scale() {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, Insert, PolylineEdge};
    use document::types::Vector2;

    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(path);
    scene.define_block_raw(
        "FILLED",
        Vector3::ZERO,
        vec![EntityType::Hatch(Box::new(hatch))],
    );
    let document = &mut scene.session.document;
    let sheet = sheet_viewport(document, &layout);
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    document.set_viewport_annotation_scale(sheet, at_1);
    let insert = document
        .add_entity_to_layout(EntityType::Insert(Box::new(Insert::new("FILLED", Vector3::ZERO))), &layout)
        .unwrap();
    // At x = 0 at 1:1, its own representation; at x = 500 at 1:50.
    assert!(create_annotation_context(document, insert, at_1));
    move_insert(document, insert, 500.0);
    assert!(create_annotation_context(document, insert, at_50));
    move_insert(document, insert, 0.0);
    let viewport = content_viewport_at(document, &layout, at_50);
    scene.bump_geometry();
    scene.replace_selection([viewport, insert].into_iter().collect());

    let left = |models: &[crate::scene::HatchModel]| {
        models
            .iter()
            .flat_map(|model| {
                model
                    .boundary
                    .iter()
                    .filter(|point| point[0].is_finite())
                    .map(move |point| model.world_origin[0] + f64::from(point[0]))
            })
            .fold(f64::INFINITY, f64::min)
    };
    let fills = scene.insert_hatches_for_click();
    let picked = left(fills.get(&insert).map_or(&[][..], Vec::as_slice));
    assert!(
        picked.abs() < 1e-3,
        "the block's fill is picked where the sheet draws it, from x = 0; it starts at x = {picked}"
    );
    let tinted = left(scene.selected_insert_hatch_models(&[insert]).as_slice());
    assert!(
        tinted.abs() < 1e-3,
        "and tinted there while selected; it starts at x = {tinted}"
    );
}

/// The pattern scale on paper that Properties gives an annotative fill on the
/// sheet is the one the sheet draws it at, also with a viewport onto the
/// model at another scale picked along with it.
#[test]
fn the_pattern_scale_of_a_fill_on_the_sheet_follows_the_sheet_scale() {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge};
    use document::types::Vector2;

    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    let document = &mut scene.session.document;
    let sheet = sheet_viewport(document, &layout);
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    document.set_viewport_annotation_scale(sheet, at_1);
    let mut hatch = Hatch::new();
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(path);
    let hatch = document
        .add_entity_to_layout(EntityType::Hatch(Box::new(hatch)), &layout)
        .unwrap();
    assert!(create_annotation_context(document, hatch, at_1));
    assert!(create_annotation_context(document, hatch, at_50));
    let mut viewport = document::entities::Viewport::new();
    viewport.id = 2;
    viewport.center = Vector3::new(200.0, 150.0, 0.0);
    viewport.width = 100.0;
    viewport.height = 100.0;
    viewport.view_height = 5000.0;
    let viewport = document
        .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), &layout)
        .unwrap();
    document.set_viewport_annotation_scale(viewport, at_50);
    scene.bump_geometry();

    scene.replace_selection([hatch].into_iter().collect());
    let alone = scene.annotative_hatch_model_per_paper(hatch);
    scene.replace_selection([viewport, hatch].into_iter().collect());
    let with_viewport = scene.annotative_hatch_model_per_paper(hatch);
    assert!(alone.is_some(), "the fill on the sheet is annotative");
    assert_eq!(
        with_viewport, alone,
        "a viewport onto the model at 1:50 picked along with it leaves the fill at the scale the sheet draws it"
    );
}

/// A sheet numbered 2, as some older drawings number it, filters the objects
/// on it by the scale it stores even when its layout lists no viewport
/// numbered 1: here the viewport numbered 1 sits only in the layout's block,
/// as a copy of it does once the original is erased.
#[test]
fn a_sheet_numbered_2_filters_when_its_layout_lists_no_viewport_numbered_1() {
    let mut scene = Scene::new();
    scene.session.document.add_layout("Sheet").expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    let sheet = scene.current_layout_sheet_viewport_handle();
    let Some(EntityType::Viewport(viewport)) = scene.session.document.get_entity_mut(sheet) else {
        panic!("a new layout has its sheet viewport");
    };
    viewport.id = 2;
    let mut numbered_1 = document::entities::Viewport::new();
    numbered_1.id = 1;
    scene.add_entity(EntityType::Viewport(Box::new(numbered_1)));
    let layout_handle = scene.session.current_layout_object_handle().expect("layout object");
    let Some(ObjectType::Layout(layout)) = scene.session.document.objects.get_mut(&layout_handle)
    else {
        panic!("missing layout object");
    };
    layout.viewports = vec![sheet];

    let document = &mut scene.session.document;
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    document.set_viewport_annotation_scale(sheet, at_50);
    let note = annotative_text(document, Some("Sheet"), at_1);
    let common = document.get_entity(note).expect("the note").common();
    assert!(
        annotative_offscale_for(document, common, Some(at_1), false),
        "a note without the 1:50 the sheet stores stays hidden on it"
    );
}


/// Dragging a block on the sheet by its insertion grip puts it where the grip
/// is dropped, as the sheet draws it, even with a viewport onto the model at
/// 1:50 picked along with it.
#[test]
fn a_block_on_the_sheet_lands_where_its_grip_is_dropped() {
    use document::entities::{Insert, Line};

    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    scene.define_block_raw(
        "MARK",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 2.0, 0.0, 0.0))],
    );
    let document = &mut scene.session.document;
    let sheet = sheet_viewport(document, &layout);
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    document.set_viewport_annotation_scale(sheet, at_1);
    let insert = document
        .add_entity_to_layout(EntityType::Insert(Box::new(Insert::new("MARK", Vector3::ZERO))), &layout)
        .unwrap();
    // At x = 0 at 1:1, its own representation; at x = 500 at 1:50.
    assert!(create_annotation_context(document, insert, at_1));
    move_insert(document, insert, 500.0);
    assert!(create_annotation_context(document, insert, at_50));
    move_insert(document, insert, 0.0);
    let viewport = content_viewport_at(document, &layout, at_50);
    scene.bump_geometry();
    scene.replace_selection([viewport, insert].into_iter().collect());

    scene.apply_grip(
        insert,
        0,
        crate::scene::GripApply::Absolute(glam::DVec3::new(10.0, 0.0, 0.0)),
    );

    let document = &scene.session.document;
    let entity = document.get_entity(insert).unwrap();
    let contextual =
        crate::scene::annotative::entity_for_annotation_context(document, entity, Some(at_1));
    let EntityType::Insert(drawn) = contextual.as_ref() else {
        panic!("the block reference");
    };
    assert_eq!(
        drawn.insert_point.x, 10.0,
        "the block lands on the sheet where its grip is dropped"
    );
}


/// A viewport onto the model on `layout`, showing it at `scale`.
fn content_viewport_at(document: &mut Document, layout: &str, scale: Handle) -> Handle {
    let mut viewport = document::entities::Viewport::new();
    viewport.id = 2;
    viewport.width = 100.0;
    viewport.height = 100.0;
    viewport.view_height = 5000.0;
    let viewport = document
        .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), layout)
        .unwrap();
    document.set_viewport_annotation_scale(viewport, scale);
    viewport
}

/// Moves the block reference `insert` to `x` along the X axis.
fn move_insert(document: &mut Document, insert: Handle, x: f64) {
    if let Some(EntityType::Insert(reference)) = document.get_entity_mut(insert) {
        reference.insert_point.x = x;
    }
}

/// A grip edit on the sheet changes the representation the sheet draws, even
/// with a viewport onto the model at 1:50 picked along with the object: the
/// text's 1:50 representation stays where it was.
#[test]
fn a_grip_edit_on_the_sheet_leaves_another_scale_representation_alone() {
    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    let document = &mut scene.session.document;
    let sheet = sheet_viewport(document, &layout);
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    document.set_viewport_annotation_scale(sheet, at_1);
    // At x = 0 at 1:1, its own representation; at x = 500 at 1:50.
    let text = annotative_text(document, Some(&layout), at_1);
    move_text(document, text, 500.0);
    assert!(create_annotation_context(document, text, at_50));
    move_text(document, text, 0.0);
    let viewport = content_viewport_at(document, &layout, at_50);
    scene.bump_geometry();
    scene.replace_selection([viewport, text].into_iter().collect());

    scene.apply_grip(
        text,
        0,
        crate::scene::GripApply::Absolute(glam::DVec3::new(10.0, 0.0, 0.0)),
    );

    let at = |scale: Handle| {
        let document = &scene.session.document;
        let entity = document.get_entity(text).unwrap();
        match crate::scene::annotative::entity_for_annotation_context(document, entity, Some(scale))
            .as_ref()
        {
            EntityType::Text(text) => text.insertion_point.x,
            _ => panic!("the text"),
        }
    };
    assert_eq!(at(at_1), 10.0, "the text moves on the sheet");
    assert_eq!(at(at_50), 500.0, "its 1:50 representation stays where it was");
}


/// A fill on the sheet is picked, outlined and previewed for a grip drag where
/// the sheet draws it, as the representation of the scale the sheet stores,
/// not as the one cached while the drawing showed Model at CANNOSCALE 1:50,
/// whose 1:50 representation keeps a boundary of its own far away.
#[test]
fn a_fill_on_the_sheet_is_picked_where_the_sheet_draws_it() {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge};
    use document::objects::ObjectContextKind;
    use document::types::Vector2;

    let square = |at: f64| {
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]
                .into_iter()
                .map(|p| Vector2::new(at + p[0], at + p[1]))
                .collect(),
            true,
        )));
        path
    };
    let mut scene = scene_on(Some("Model"));
    let document = &mut scene.session.document;
    let layout = paper_layout_name(document);
    let sheet = sheet_viewport(document, &layout);
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    document.set_viewport_annotation_scale(sheet, at_1);
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    hatch.paths.push(square(0.0));
    let hatch = document
        .add_entity_to_layout(EntityType::Hatch(Box::new(hatch)), &layout)
        .unwrap();
    assert!(create_annotation_context(document, hatch, at_1));
    assert!(create_annotation_context(document, hatch, at_50));
    // Its 1:50 representation has a boundary of its own, from x = 100.
    for object in document.objects.values_mut() {
        let ObjectType::ObjectContextData(context) = object else {
            continue;
        };
        if context.scale != at_50 {
            continue;
        }
        if let ObjectContextKind::HatchScale(fill) = &mut context.kind {
            for loop_data in &mut fill.loops {
                loop_data.supports_context = false;
                loop_data.boundary = Some(square(100.0));
            }
        }
    }
    // The fills are cached while the drawing shows Model at CANNOSCALE 1:50.
    document.header.current_annotation_scale = "1:50".to_string();
    scene.populate_hatches_from_document();
    scene.set_current_layout(layout);

    assert!(
        scene
            .interaction_handles_in_world_aabb([1.0, 1.0, 3.0, 3.0])
            .contains(&hatch),
        "a click inside the fill the sheet draws picks it"
    );
    let fills = scene.visible_hatches_for_click(None);
    let fill = fills.get(&hatch).expect("the fill takes part in picking");
    let left = fill
        .boundary
        .iter()
        .filter(|point| point[0].is_finite())
        .map(|point| fill.world_origin[0] + f64::from(point[0]))
        .fold(f64::INFINITY, f64::min);
    assert!(
        left.abs() < 1e-6,
        "the fill picked is the one the sheet draws, from x = 0; it starts at x = {left}"
    );
    let outline = scene
        .fill_hover_preview_wires(hatch)
        .iter()
        .flat_map(|wire| wire.points.iter())
        .filter(|point| point[0].is_finite())
        .map(|point| point[0])
        .fold(f32::INFINITY, f32::min);
    assert!(
        outline.abs() < 1e-3,
        "its outline follows the boundary the sheet draws, from x = 0; it starts at x = {outline}"
    );

    // A grip drag previews the fill the sheet draws.
    scene.set_preview_hatches(&[hatch]);
    let previewed = scene
        .previews
        .preview_hatches
        .iter()
        .filter(|fill| fill.entity == Some(hatch))
        .flat_map(|fill| {
            fill.boundary
                .iter()
                .filter(|point| point[0].is_finite())
                .map(move |point| fill.world_origin[0] + f64::from(point[0]))
        })
        .fold(f64::INFINITY, f64::min);
    assert!(
        previewed.abs() < 1e-6,
        "a grip drag previews the fill the sheet draws, from x = 0; it starts at x = {previewed}"
    );
}


/// The QSELECT condition every object of a type meets.
fn any_of_type(name: &str) -> crate::filter::QSelectCondition {
    crate::filter::QSelectCondition {
        type_filter: Some(name.to_owned()),
        property: None,
        operator: crate::filter::QSelectOp::Any,
        value: String::new(),
    }
}

/// QSELECT and FILTER find the viewports onto the model and leave out the
/// layout's own sheet viewport, as selecting everything does.
#[test]
fn qselect_and_filter_leave_the_sheet_viewport_out() {
    use crate::filter::{QSelectMode, QSelectResult, QSelectScope};

    let mut scene = scene_on(None);
    let (sheet, content) = sheet_and_content_viewport(&mut scene);

    let found = scene.qselect_conditions(
        QSelectScope::CurrentSpace,
        &[any_of_type("Viewport")],
        QSelectMode::Include,
        QSelectResult::New,
    );
    assert_eq!(found, 1, "QSELECT finds the viewport onto the model alone");
    assert!(scene.session.selection_set.selected.contains(&content));
    assert!(
        !scene.session.selection_set.selected.contains(&sheet),
        "the sheet viewport is not picked"
    );

    let filter = crate::filter::qselect::parse_command_line("TYPE Viewport").unwrap();
    assert_eq!(
        scene.filter_matches(QSelectScope::CurrentSpace, &filter, false),
        vec![content],
        "a filter finds the viewport onto the model alone"
    );
}

/// How many times `work` went through a list of objects to leave the
/// layouts' sheet viewports out.
fn sheet_filter_passes(work: impl FnOnce()) -> usize {
    use super::layout_paper::SHEET_FILTER_PASSES;
    SHEET_FILTER_PASSES.with(|count| count.set(0));
    work();
    SHEET_FILTER_PASSES.with(std::cell::Cell::get)
}

/// QSELECT and FILTER leave the sheet viewport out without going through the
/// objects for it: Model holds none, and a layout holds its own alone.
#[test]
fn qselect_and_filter_leave_the_sheet_out_without_going_through_the_objects() {
    use crate::filter::{QSelectMode, QSelectResult, QSelectScope};
    use document::entities::Line;

    let types_total = |scene: &Scene, scope| -> usize {
        scene.qselect_type_counts(scope).iter().map(|(_, count)| count).sum()
    };

    let mut scene = Scene::new();
    for y in 0..20 {
        scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, f64::from(y), 0.0),
            Vector3::new(10.0, f64::from(y), 0.0),
        )));
    }
    let lines = crate::filter::qselect::parse_command_line("TYPE Line").unwrap();
    let passes = sheet_filter_passes(|| {
        assert_eq!(scene.qselect_candidate_count(QSelectScope::CurrentSpace), 20);
        assert_eq!(types_total(&scene, QSelectScope::CurrentSpace), 20);
        assert_eq!(scene.filter_matches(QSelectScope::CurrentSpace, &lines, false).len(), 20);
        let found = scene.qselect_conditions(
            QSelectScope::CurrentSpace,
            &[any_of_type("Line")],
            QSelectMode::Include,
            QSelectResult::New,
        );
        assert_eq!(found, 20);
    });
    assert_eq!(passes, 0, "Model holds no sheet viewport to leave out");

    let mut scene = scene_on(None);
    let (sheet, content) = sheet_and_content_viewport(&mut scene);
    let viewports = crate::filter::qselect::parse_command_line("TYPE Viewport").unwrap();
    let passes = sheet_filter_passes(|| {
        assert_eq!(
            scene.qselect_candidate_count(QSelectScope::CurrentSpace),
            1,
            "the viewport onto the model is counted, the sheet is not"
        );
        assert_eq!(types_total(&scene, QSelectScope::CurrentSpace), 1);
        assert_eq!(
            scene.filter_matches(QSelectScope::CurrentSpace, &viewports, false),
            vec![content]
        );
        scene.replace_selection([sheet, content].into_iter().collect());
        assert_eq!(
            scene.qselect_candidate_count(QSelectScope::CurrentSelection),
            1,
            "a picked sheet is not counted either"
        );
        assert_eq!(types_total(&scene, QSelectScope::CurrentSelection), 1);
    });
    assert_eq!(passes, 0, "a layout holds its own sheet viewport alone");
}

/// A paper layout's own sheet viewport and one viewport onto the model,
/// numbered 2, as a layout holds them once it has been opened.
fn sheet_and_content_viewport(scene: &mut Scene) -> (Handle, Handle) {
    let layout = scene.session.current_layout.clone();
    let sheet = sheet_viewport(&mut scene.session.document, &layout);
    let mut content = document::entities::Viewport::new();
    content.id = 2;
    content.width = 100.0;
    content.height = 100.0;
    let content = scene
        .session
        .document
        .add_entity_to_layout(EntityType::Viewport(Box::new(content)), &layout)
        .unwrap();
    scene.bump_geometry();
    (sheet, content)
}

/// The layout's own sheet viewport, picked alone, opens no viewport scale
/// list: it takes no viewport scale. A viewport onto the model picked with it
/// still opens the list.
#[test]
fn a_picked_sheet_viewport_offers_no_viewport_scale() {
    let mut scene = scene_on(None);
    let (sheet, content) = sheet_and_content_viewport(&mut scene);

    scene.replace_selection([sheet].into_iter().collect());
    assert!(
        !scene.session.has_selected_viewport(),
        "the sheet alone opens no viewport scale list"
    );

    scene.replace_selection([sheet, content].into_iter().collect());
    assert!(
        scene.session.has_selected_viewport(),
        "a viewport onto the model picked with the sheet opens it"
    );
}

fn paper_layout_name(document: &Document) -> String {
    document
        .objects
        .values()
        .find_map(|object| match object {
            ObjectType::Layout(layout) if !layout.name.eq_ignore_ascii_case("Model") => {
                Some(layout.name.clone())
            }
            _ => None,
        })
        .expect("a new drawing has a paper layout")
}

fn scene_on(layout: Option<&str>) -> Scene {
    let mut scene = Scene::new();
    scene.session.document = Document::new();
    scene.session.current_layout = match layout {
        Some(name) => name.to_string(),
        None => paper_layout_name(&scene.session.document),
    };
    scene
}

#[test]
fn model_shows_every_annotative_object_unless_the_drawing_says_otherwise() {
    let mut scene = scene_on(Some("Model"));
    assert!(scene.annotation_all_visible());
    assert!(scene.session.document.set_drawing_variable("ANNOALLVISIBLE", "0"));
    assert!(!scene.annotation_all_visible());
}

#[test]
fn a_paper_layout_filters_annotative_objects_unless_it_says_otherwise() {
    let mut scene = scene_on(None);
    assert!(!scene.annotation_all_visible());
    // The drawing's variable belongs to Model.
    assert!(scene.session.document.set_drawing_variable("ANNOALLVISIBLE", "1"));
    assert!(!scene.annotation_all_visible());
}

#[test]
fn a_paper_layout_reads_its_value_from_its_xdata() {
    use document::xdata::{ExtendedData, ExtendedDataRecord, XDataValue};

    let mut scene = scene_on(None);
    let name = scene.session.current_layout.clone();
    let layout = scene
        .session.document
        .objects
        .iter()
        .find_map(|(handle, object)| match object {
            ObjectType::Layout(layout) if layout.name == name => Some(*handle),
            _ => None,
        })
        .unwrap();
    let mut record = ExtendedDataRecord::new("AcadAnnoAV");
    record.add_value(XDataValue::Integer16(1));
    let mut xdata = ExtendedData::new();
    xdata.add_record(record);
    scene.session.document.object_xdata.insert(layout, xdata);
    assert!(scene.annotation_all_visible());
}

#[test]
fn setting_the_value_on_a_layout_survives_a_dxf_save() {
    let mut scene = scene_on(None);
    let name = scene.session.current_layout.clone();
    scene.set_annotation_all_visible(true);
    assert!(scene.annotation_all_visible());

    let bytes = crate::io::save_to_bytes(&scene.session.document, "dxf", document::DxfVersion::AC1027)
        .expect("save");
    let reopened = crate::io::load_bytes("drawing.dxf", bytes).expect("open");
    let layout = reopened
        .objects
        .iter()
        .find_map(|(handle, object)| match object {
            ObjectType::Layout(layout) if layout.name == name => Some(*handle),
            _ => None,
        })
        .unwrap();
    assert!(reopened
        .object_xdata
        .get(&layout)
        .and_then(|xdata| xdata.get_record("AcadAnnoAV"))
        .is_some());

    scene.set_annotation_all_visible(false);
    assert!(!scene.annotation_all_visible());
}

fn annotative_text(document: &mut Document, layout: Option<&str>, scale: Handle) -> Handle {
    let mut text = Text::new();
    text.value = "SO 1:50".to_string();
    text.insertion_point = Vector3::new(0.0, 0.0, 0.0);
    let entity = EntityType::Text(Box::new(text));
    let handle = match layout {
        Some(layout) => document.add_entity_to_layout(entity, layout).unwrap(),
        None => document.add_entity(entity).unwrap(),
    };
    assert!(create_annotation_context(document, handle, scale));
    handle
}

/// The layout's overall viewport, the one that keeps the sheet's own
/// annotation scale.
fn sheet_viewport(document: &mut Document, layout: &str) -> Handle {
    let mut viewport = document::entities::Viewport::new();
    viewport.id = 1;
    viewport.width = 420.0;
    viewport.height = 297.0;
    viewport.view_height = 297.0;
    document
        .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), layout)
        .unwrap()
}

#[test]
fn an_object_on_a_sheet_needs_the_sheet_scale_when_the_layout_filters() {
    let mut document = Document::new();
    let layout = paper_layout_name(&document);
    let sheet = sheet_viewport(&mut document, &layout);
    let at_50 = ensure_scale_object(&mut document, &Scale::new("1:50", 1.0, 50.0));
    let at_1 = ensure_scale_object(&mut document, &Scale::new("1:1", 1.0, 1.0));
    document.set_viewport_annotation_scale(sheet, at_1);
    let at_sheet_scale = annotative_text(&mut document, Some(&layout), at_1);
    let at_another_scale = annotative_text(&mut document, Some(&layout), at_50);
    let in_model = annotative_text(&mut document, None, at_50);

    let offscale = |handle: Handle, drawn_at: Handle, all_visible: bool| {
        let common = document.get_entity(handle).unwrap().common();
        annotative_offscale_for(&document, common, Some(drawn_at), all_visible)
    };
    assert!(!offscale(at_sheet_scale, at_1, false));
    assert!(
        offscale(at_another_scale, at_1, false),
        "an object on the sheet without the sheet's scale stays hidden"
    );
    assert!(offscale(in_model, at_1, false));
    // The sheet's own scale decides, whatever scale the caller draws at.
    assert!(!offscale(at_sheet_scale, at_50, false));
    assert!(offscale(at_another_scale, at_50, false));
    // A layout that shows every scale keeps it.
    assert!(!offscale(at_another_scale, at_1, true));
}

/// A DWG of release 2000 stores no list of a layout's viewports. Reopened, the
/// sheet still keeps an object without the sheet's scale hidden.
#[test]
fn the_sheet_still_filters_after_a_release_2000_dwg_round_trip() {
    let mut drawing = Document::new();
    let layout = paper_layout_name(&drawing);
    let sheet = sheet_viewport(&mut drawing, &layout);
    let at_1 = ensure_scale_object(&mut drawing, &Scale::new("1:1", 1.0, 1.0));
    let at_50 = ensure_scale_object(&mut drawing, &Scale::new("1:50", 1.0, 50.0));
    drawing.set_viewport_annotation_scale(sheet, at_1);
    let note = annotative_text(&mut drawing, Some(&layout), at_50);

    let bytes = crate::io::save_to_bytes(&drawing, "dwg", document::DxfVersion::AC1015)
        .expect("save as a release 2000 DWG");
    let reopened = crate::io::load_bytes("drawing.dwg", bytes).expect("open");
    assert_eq!(
        reopened.viewport_annotation_scale(sheet),
        Some(at_1),
        "the sheet's scale comes back"
    );
    assert!(
        matches!(reopened.objects.get(&at_1), Some(ObjectType::Scale(_))),
        "the sheet's scale object comes back"
    );
    assert!(
        !super::annotative::object_scale_memberships(&reopened, note).is_empty(),
        "the note's scales come back"
    );
    let common = reopened.get_entity(note).expect("the note comes back").common();
    assert!(
        annotative_offscale_for(&reopened, common, Some(at_1), false),
        "an object on the sheet without the sheet's scale stays hidden"
    );
}

/// A viewport added to a layout of a reopened release 2000 DWG, as MVIEW adds
/// one, joins the layout's list of viewports: the sheet stays its sheet, and
/// still hides an object without its scale.
#[test]
fn a_viewport_added_after_a_release_2000_dwg_round_trip_leaves_the_sheet_alone() {
    use crate::entities::layout_sheet::layout_sheet_viewport_handle;

    let mut drawing = Document::new();
    let layout = paper_layout_name(&drawing);
    let sheet = sheet_viewport(&mut drawing, &layout);
    let at_1 = ensure_scale_object(&mut drawing, &Scale::new("1:1", 1.0, 1.0));
    let at_50 = ensure_scale_object(&mut drawing, &Scale::new("1:50", 1.0, 50.0));
    drawing.set_viewport_annotation_scale(sheet, at_1);
    let note = annotative_text(&mut drawing, Some(&layout), at_50);

    let bytes = crate::io::save_to_bytes(&drawing, "dwg", document::DxfVersion::AC1015)
        .expect("save as a release 2000 DWG");
    let mut reopened = crate::io::load_bytes("drawing.dwg", bytes).expect("open");
    let mut content = document::entities::Viewport::new();
    content.id = 2;
    content.width = 100.0;
    content.height = 100.0;
    let content = reopened
        .add_entity_to_layout(EntityType::Viewport(Box::new(content)), &layout)
        .expect("a viewport onto the model");

    let listed = reopened
        .objects
        .values()
        .find_map(|object| match object {
            ObjectType::Layout(listed) if listed.name == layout => Some((**listed).clone()),
            _ => None,
        })
        .expect("the layout");
    assert_ne!(sheet, content);
    assert_eq!(
        layout_sheet_viewport_handle(&reopened, &listed),
        sheet,
        "the sheet stays the layout's sheet, not the viewport added to it"
    );
    let common = reopened.get_entity(note).expect("the note comes back").common();
    assert!(
        annotative_offscale_for(&reopened, common, Some(at_1), false),
        "the sheet still hides an object without its scale"
    );
}

/// A sheet that stores no annotation scale (as the layouts OCS creates) keeps
/// every annotative object on it, and draws at the drawing's "1:1".
#[test]
fn a_sheet_that_stores_no_scale_keeps_every_object_on_it() {
    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    let document = &mut scene.session.document;
    sheet_viewport(document, &layout);
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    let at_another_scale = annotative_text(document, Some(&layout), at_50);

    assert_eq!(scene.session.paper_annotation_scale_handle(), Some(at_1));
    let document = &scene.session.document;
    let common = document.get_entity(at_another_scale).unwrap().common();
    assert!(!annotative_offscale_for(
        document,
        common,
        Some(at_1),
        false
    ));
}

/// What the sheet draws, not only what the filter answers: its wires leave out
/// an object without the sheet's scale, and bring it back once the layout
/// shows every scale.
#[test]
fn the_sheet_draws_an_object_without_its_scale_only_when_the_layout_shows_every_scale() {
    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    let document = &mut scene.session.document;
    let sheet = sheet_viewport(document, &layout);
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    document.set_viewport_annotation_scale(sheet, at_1);
    let at_sheet_scale = annotative_text(document, Some(&layout), at_1);
    let at_another_scale = annotative_text(document, Some(&layout), at_50);
    scene.bump_geometry();

    let drawn = |scene: &Scene, handle: Handle| {
        scene
            .entity_wires()
            .iter()
            .any(|wire| Scene::handle_from_wire_name(&wire.name) == Some(handle))
    };
    assert!(drawn(&scene, at_sheet_scale));
    assert!(
        !drawn(&scene, at_another_scale),
        "the sheet draws an object without its scale"
    );
    scene.set_annotation_all_visible(true);
    assert!(
        drawn(&scene, at_another_scale),
        "showing every scale on the layout brings it back"
    );
}

/// A drawing can hold two 1:1 scales: the one its sheets store and another one
/// named "1:1". The sheet's is the one its overall viewport keeps; an object
/// with only the other one is off-scale.
#[test]
fn the_sheet_scale_is_the_one_its_overall_viewport_keeps() {
    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    let document = &mut scene.session.document;
    let sheet = sheet_viewport(document, &layout);
    let named_1_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    if let Some(ObjectType::Scale(scale)) = document.objects.get_mut(&named_1_1) {
        scale.is_unit_scale = false;
    }
    let kept = ensure_scale_object(document, &Scale::new("Full scale", 1.0, 1.0));
    document.set_viewport_annotation_scale(sheet, kept);
    // A viewport onto the model keeps a scale of its own, not the sheet's.
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    let mut content = document::entities::Viewport::new();
    content.id = 2;
    content.width = 100.0;
    content.height = 100.0;
    content.view_height = 5000.0;
    let content = document
        .add_entity_to_layout(EntityType::Viewport(Box::new(content)), &layout)
        .unwrap();
    document.set_viewport_annotation_scale(content, at_50);
    let at_kept = annotative_text(document, Some(&layout), kept);
    let at_named_1_1 = annotative_text(document, Some(&layout), named_1_1);

    let paper_scale = scene.session.paper_annotation_scale_handle();
    assert_eq!(
        paper_scale,
        Some(kept),
        "the sheet draws at the scale it keeps"
    );
    assert_eq!(scene.creation_annotation_scale_handle(), Some(kept));
    let all_visible = scene.annotation_all_visible();
    let offscale = |handle: Handle| {
        let document = &scene.session.document;
        let common = document.get_entity(handle).unwrap().common();
        annotative_offscale_for(document, common, paper_scale, all_visible)
    };
    assert!(!offscale(at_kept));
    assert!(offscale(at_named_1_1));
}

fn move_text(document: &mut Document, text: Handle, x: f64) {
    if let Some(EntityType::Text(text)) = document.get_entity_mut(text) {
        text.insertion_point.x = x;
    }
}

/// The sheet draws an annotative object as the representation of the scale the
/// sheet stores: a text whose 1:100 representation sits at x = 500 is drawn
/// there on a sheet that stores 1:100.
#[test]
fn the_sheet_draws_the_representation_of_the_scale_it_stores() {
    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    let document = &mut scene.session.document;
    let sheet = sheet_viewport(document, &layout);
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    let at_100 = ensure_scale_object(document, &Scale::new("1:100", 1.0, 100.0));
    document.set_viewport_annotation_scale(sheet, at_100);
    let text = annotative_text(document, Some(&layout), at_1);
    move_text(document, text, 500.0);
    assert!(create_annotation_context(document, text, at_100));
    move_text(document, text, 0.0);
    scene.bump_geometry();

    let left = scene
        .entity_wires()
        .iter()
        .filter(|wire| Scene::handle_from_wire_name(&wire.name) == Some(text))
        .map(|wire| wire.aabb[0])
        .fold(f32::INFINITY, f32::min);
    assert!(
        (400.0..600.0).contains(&left),
        "the sheet draws the text's 1:100 representation, at x = 500; it starts at x = {left}"
    );
}

/// The model shows an annotative object at a scale it has no representation
/// for as the one it has, in that one's size: a dimension, a leader and a
/// multileader like a text. Their grips go by the same size.
#[test]
fn an_object_without_the_displayed_scale_keeps_its_size() {
    use crate::scene::annotative::effective_annotation_scale_for;
    use document::entities::{Dimension, DimensionLinear, Leader, MultiLeader, Tolerance};

    let mut scene = scene_on(Some("Model"));
    let document = &mut scene.session.document;
    let at_10 = ensure_scale_object(document, &Scale::new("1:10", 1.0, 10.0));
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    document.header.current_annotation_scale = "1:50".into();
    let mut label = MultiLeader::with_text("A", Vector3::ZERO, vec![Vector3::ZERO]);
    label.context.scale_factor = 10.0;
    let dimension = DimensionLinear::new(Vector3::ZERO, Vector3::new(9.0, 0.0, 0.0));
    for entity in [
        EntityType::Dimension(Box::new(Dimension::Linear(dimension))),
        EntityType::Leader(Box::new(Leader::from_vertices(vec![Vector3::ZERO, Vector3::new(9.0, 9.0, 0.0)]))),
        EntityType::Tolerance(Box::new(Tolerance::with_text(Vector3::ZERO, "A"))),
        EntityType::MultiLeader(Box::new(label)),
    ] {
        let kind = entity.as_entity().entity_type();
        let handle = scene.session.document.add_entity(entity).unwrap();
        assert!(create_annotation_context(&mut scene.session.document, handle, at_10), "{kind}");
        let drawn = |scene: &Scene, displayed: f32, scale: Handle| {
            let document = &scene.session.document;
            let entity = document.get_entity(handle).unwrap();
            effective_annotation_scale_for(document, entity, displayed, Some(scale))
        };
        assert_eq!(drawn(&scene, 10.0, at_10), 10.0, "{kind}");
        assert_eq!(drawn(&scene, 50.0, at_50), 10.0, "{kind} has no 1:50");
        assert_eq!(scene.drawn_annotation_multiplier(handle), 10.0, "{kind}");
        assert!(create_annotation_context(&mut scene.session.document, handle, at_50), "{kind}");
        assert_eq!(drawn(&scene, 50.0, at_50), 50.0, "{kind}");
        assert_eq!(scene.drawn_annotation_multiplier(handle), 50.0, "{kind}");
    }
}

/// Scale edits meant for the viewports onto the model leave the sheet's own
/// viewport alone, even picked with them: the sheet keeps the scale it stores
/// and its view.
#[test]
fn a_viewport_scale_leaves_the_sheet_its_own() {
    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    let document = &mut scene.session.document;
    let sheet = sheet_viewport(document, &layout);
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    document.set_viewport_annotation_scale(sheet, at_1);
    scene.bump_geometry();

    assert_eq!(
        scene.set_viewport_scale_named_for(sheet, "1:50"),
        None,
        "a scale picked for viewports is not the sheet's"
    );
    assert!(!scene.set_viewport_scale_factor_for(sheet, 0.02));
    scene.replace_selection([sheet].into_iter().collect());
    assert_eq!(scene.set_viewport_scale_named("1:50"), None);
    assert!(!scene.sync_viewport_annotation_scale());

    let document = &scene.session.document;
    assert_eq!(
        document.viewport_annotation_scale(sheet),
        Some(at_1),
        "the sheet keeps the scale it stores"
    );
    let Some(EntityType::Viewport(viewport)) = document.get_entity(sheet) else {
        panic!("the sheet viewport");
    };
    assert_eq!(viewport.view_height, 297.0, "and its view");
}

/// A copied layout (LAYOUT Copy) and one taken from another drawing (LAYOUT
/// Template) keep the scale the source sheet stores, so they show the
/// annotative objects the source shows.
#[test]
fn a_layout_copy_keeps_the_scale_its_sheet_stores() {
    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    let document = &mut scene.session.document;
    let sheet = sheet_viewport(document, &layout);
    ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    let at_100 = ensure_scale_object(document, &Scale::new("1:100", 1.0, 100.0));
    document.set_viewport_annotation_scale(sheet, at_100);

    scene.add_layout("Copy").unwrap();
    scene.copy_layout_page(&layout, "Copy");
    scene.session.current_layout = "Copy".to_string();
    assert_eq!(
        scene.session.paper_annotation_scale_handle(),
        Some(at_100),
        "the copy's sheet keeps the scale the source sheet stores"
    );

    let mut drawing = scene_on(None);
    ensure_scale_object(
        &mut drawing.session.document,
        &Scale::new("1:1", 1.0, 1.0),
    );
    drawing.add_layout("From template").unwrap();
    drawing.copy_layout_page_from(&scene.session.document, &layout, "From template");
    drawing.session.current_layout = "From template".to_string();
    let kept = drawing
        .session
        .paper_annotation_scale_handle()
        .and_then(|handle| match drawing.session.document.objects.get(&handle) {
            Some(ObjectType::Scale(scale)) => Some((scale.name.clone(), scale.factor())),
            _ => None,
        });
    assert_eq!(
        kept,
        Some(("1:100".to_string(), 0.01)),
        "a layout from a template keeps the scale its sheet stores"
    );
}


/// A layout taken from another drawing (LAYOUT Template) into a drawing that
/// owns no scales leaves it the standard scales it offered, at its own
/// ratios: the "1:1" the template's sheet stores does not become its only
/// scale, nor bring the template's ratio.
#[test]
fn a_layout_from_a_template_leaves_the_drawing_its_standard_scales() {
    let mut template = scene_on(None);
    let layout = template.session.current_layout.clone();
    let document = &mut template.session.document;
    let sheet = sheet_viewport(document, &layout);
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    document.set_viewport_annotation_scale(sheet, at_1);

    // A drawing in metres that owns no scales: its standard "1:1" is 1 to 0.001.
    let mut drawing = scene_on(None);
    drawing.session.document.header.insertion_units = 6;
    let offered = drawing.scale_list().len();
    drawing.add_layout("From template").unwrap();
    drawing.copy_layout_page_from(&template.session.document, &layout, "From template");

    assert_eq!(
        drawing.scale_list().len(),
        offered,
        "the drawing still offers every standard scale"
    );
    assert!(drawing.set_annotation_scale_named("1:1").is_some());
    assert!(
        (drawing.display_settings.annotation_scale - 0.001).abs() < 1e-6,
        "its 1:1 keeps this drawing's ratio"
    );
}


/// A copied layout (LAYOUT Copy) and one taken from another drawing (LAYOUT
/// Template) show every scale when their source does, whether the source
/// keeps that in its xdata or in its own record.
#[test]
fn a_layout_copy_shows_every_scale_when_its_source_does() {
    use document::xdata::{ExtendedData, ExtendedDataRecord, XDataValue};

    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    let source = scene.session.current_layout_object_handle().unwrap();
    let mut record = ExtendedDataRecord::new(super::LAYOUT_ANNOTATION_VISIBILITY_APP);
    record.add_value(XDataValue::Integer16(1));
    let mut xdata = ExtendedData::new();
    xdata.add_record(record);
    scene.session.document.object_xdata.insert(source, xdata);
    assert!(scene.annotation_all_visible());

    scene.add_layout("Copy").unwrap();
    scene.copy_layout_page(&layout, "Copy");
    scene.session.current_layout = "Copy".to_string();
    assert!(
        scene.annotation_all_visible(),
        "the copy shows every scale, as its source does"
    );

    // Kept in the source layout's own record only.
    scene.session.current_layout = layout.clone();
    scene.set_annotation_all_visible(true);
    scene.session.document.object_xdata.remove(&source);
    assert!(scene.annotation_all_visible());
    let mut drawing = scene_on(None);
    drawing.add_layout("From template").unwrap();
    drawing.copy_layout_page_from(&scene.session.document, &layout, "From template");
    drawing.session.current_layout = "From template".to_string();
    assert!(
        drawing.annotation_all_visible(),
        "a layout from a template shows every scale, as its source does"
    );
}


/// LAYOUT Copy and Template take the source's sheet, not the viewport last
/// entered on it, which a save records as the layout's active one: that
/// viewport is copied as one of the layout's viewports, and the copy's own
/// sheet gets the view and the scale the source's sheet has.
#[test]
fn a_layout_copy_takes_the_sheet_not_the_viewport_last_entered() {
    fn sheet_of(scene: &Scene, name: &str) -> Handle {
        scene
            .session
            .find_layout(|layout| layout == name)
            .map(|(_, layout)| Scene::layout_sheet_viewport_handle(&scene.session.document, layout))
            .unwrap_or(Handle::NULL)
    }
    fn view_height(scene: &Scene, viewport: Handle) -> Option<f64> {
        match scene.session.document.get_entity(viewport) {
            Some(EntityType::Viewport(viewport)) => Some(viewport.view_height),
            _ => None,
        }
    }

    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    let document = &mut scene.session.document;
    let sheet = sheet_viewport(document, &layout);
    let at_100 = ensure_scale_object(document, &Scale::new("1:100", 1.0, 100.0));
    document.set_viewport_annotation_scale(sheet, at_100);
    let mut content = document::entities::Viewport::new();
    content.id = 2;
    content.width = 100.0;
    content.height = 100.0;
    content.view_height = 5000.0;
    let content = document
        .add_entity_to_layout(EntityType::Viewport(Box::new(content)), &layout)
        .unwrap();
    // Entered, then saved: the layout records it as its active viewport.
    scene.session.active_viewport = Some(content);
    scene.sync_active_viewport_to_document();
    scene.session.active_viewport = None;

    let copied = scene.layout_paper_entities(&layout);
    assert!(
        copied.contains(&content),
        "the viewport last entered is copied as one of the layout's viewports"
    );
    assert!(!copied.contains(&sheet), "the sheet is not copied as a viewport");

    scene.add_layout("Copy").unwrap();
    let copy_sheet = sheet_of(&scene, "Copy");
    scene.copy_layout_page(&layout, "Copy");
    assert_eq!(sheet_of(&scene, "Copy"), copy_sheet, "the copy keeps its own sheet");
    assert_eq!(
        view_height(&scene, copy_sheet),
        Some(297.0),
        "the copy's sheet shows what the source's sheet shows"
    );
    scene.session.current_layout = "Copy".to_string();
    assert_eq!(
        scene.session.paper_annotation_scale_handle(),
        Some(at_100),
        "the copy's sheet stores the scale the source's sheet stores"
    );

    let mut drawing = scene_on(None);
    drawing.add_layout("From template").unwrap();
    let own_sheet = sheet_of(&drawing, "From template");
    drawing.copy_layout_page_from(&scene.session.document, &layout, "From template");
    assert_eq!(
        sheet_of(&drawing, "From template"),
        own_sheet,
        "a layout from a template keeps its own sheet"
    );
    assert_eq!(
        view_height(&drawing, own_sheet),
        Some(297.0),
        "its sheet shows what the source's sheet shows"
    );
    drawing.session.current_layout = "From template".to_string();
    let kept = drawing
        .session
        .paper_annotation_scale_handle()
        .and_then(|handle| match drawing.session.document.objects.get(&handle) {
            Some(ObjectType::Scale(scale)) => Some(scale.name.clone()),
            _ => None,
        });
    assert_eq!(
        kept.as_deref(),
        Some("1:100"),
        "its sheet stores the scale the source's sheet stores"
    );
}

/// Deleting the scale a sheet stores never leaves the sheet another ratio:
/// without another 1:1 scale it stores none (and shows every annotative object
/// on it), and with "1:1" left it stores that one.
#[test]
fn deleting_the_scale_a_sheet_stores_leaves_it_a_1_1_scale() {
    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    let document = &mut scene.session.document;
    let sheet = sheet_viewport(document, &layout);
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    let at_100 = ensure_scale_object(document, &Scale::new("1:100", 1.0, 100.0));
    document.set_viewport_annotation_scale(sheet, at_50);
    assert!(scene.remove_scale("1:50"));
    assert_ne!(
        scene.session.document.viewport_annotation_scale(sheet),
        Some(at_100),
        "the sheet does not take a scale of another ratio"
    );
    assert_eq!(scene.session.document.viewport_annotation_scale(sheet), None);

    let mut scene = scene_on(None);
    let document = &mut scene.session.document;
    let sheet = sheet_viewport(document, &layout);
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    for (name, drawing) in [("1:2", 2.0), ("1:5", 5.0), ("1:10", 10.0), ("1:20", 20.0)] {
        ensure_scale_object(document, &Scale::new(name, 1.0, drawing));
    }
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    document.set_viewport_annotation_scale(sheet, at_50);
    assert!(scene.remove_scale("1:50"));
    assert_eq!(
        scene.session.document.viewport_annotation_scale(sheet),
        Some(at_1),
        "the sheet stores the drawing's 1:1"
    );
}

/// Deleting the scale a sheet stores, with no other 1:1 scale to give the
/// sheet, leaves its record no reference to the deleted scale: a DWG save
/// would write one as a pointer to an object that is gone.
#[test]
fn deleting_the_scale_a_sheet_stores_leaves_no_reference_to_it() {
    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    let document = &mut scene.session.document;
    let sheet = sheet_viewport(document, &layout);
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    document.set_viewport_annotation_scale(sheet, at_50);
    assert!(scene.remove_scale("1:50"));

    let record = scene
        .session
        .document
        .xrecord(sheet, "ASDK_XREC_ANNOTATION_SCALE_INFO")
        .expect("the sheet keeps its record");
    assert!(
        record
            .object_references
            .iter()
            .all(|reference| reference.handle != at_50),
        "the sheet's record keeps no reference to the deleted scale"
    );
}

/// Only the sheet's own viewport stores the sheet's scale, and only a scale
/// counts: Model, a layout with viewports onto the model alone (it has no
/// sheet yet) and a record naming another kind of object store none.
#[test]
fn only_the_sheet_viewport_stores_the_sheet_scale() {
    use crate::scene::annotative::sheet_annotation_scale;

    let stored = |document: &Document, name: &str| {
        let layout = document
            .objects
            .values()
            .find_map(|object| match object {
                ObjectType::Layout(layout) if layout.name == name => Some((**layout).clone()),
                _ => None,
            })
            .unwrap();
        sheet_annotation_scale(document, &layout)
    };
    let mut document = Document::new();
    let layout = paper_layout_name(&document);
    let at_50 = ensure_scale_object(&mut document, &Scale::new("1:50", 1.0, 50.0));
    let mut content = document::entities::Viewport::new();
    content.id = 2;
    content.width = 100.0;
    content.height = 100.0;
    let content = document
        .add_entity_to_layout(EntityType::Viewport(Box::new(content)), &layout)
        .unwrap();
    document.set_viewport_annotation_scale(content, at_50);
    assert_eq!(stored(&document, &layout), None);
    assert_eq!(stored(&document, "Model"), None);

    let mut document = Document::new();
    let sheet = sheet_viewport(&mut document, &layout);
    let at_50 = ensure_scale_object(&mut document, &Scale::new("1:50", 1.0, 50.0));
    document.set_viewport_annotation_scale(sheet, at_50);
    assert_eq!(stored(&document, &layout), Some(at_50));
    let not_a_scale = document.header.named_objects_dict_handle;
    document.set_viewport_annotation_scale(sheet, not_a_scale);
    assert_eq!(stored(&document, &layout), None);
}

/// A paragraph that loses the scale it was made at takes the size of the next
/// one, its column along with its box.
#[test]
fn a_paragraph_takes_its_column_to_the_scale_it_is_left_with() {
    let mut document = Document::new();
    let at_50 = ensure_scale_object(&mut document, &Scale::new("1:50", 1.0, 50.0));
    let at_100 = ensure_scale_object(&mut document, &Scale::new("1:100", 1.0, 100.0));
    let mut text = document::entities::MText::with_value("A B", Vector3::ZERO);
    text.height = 1.0;
    text.rectangle_width = 10.0;
    text.column_data.column_type = 2;
    text.column_data.column_count = 1;
    text.column_data.width = 10.0;
    text.column_data.heights = vec![4.0];
    let handle = document.add_entity(EntityType::MText(Box::new(text))).unwrap();
    for scale in [at_50, at_100] {
        assert!(create_annotation_context(&mut document, handle, scale));
    }
    assert!(crate::scene::annotative::remove_annotation_context_for_scale(
        &mut document,
        handle,
        at_50
    ));
    let Some(EntityType::MText(text)) = document.get_entity(handle) else {
        panic!("the paragraph stays");
    };
    let columns = &text.column_data;
    assert_eq!(
        (text.height, text.rectangle_width, columns.width, &columns.heights[..]),
        (2.0, 20.0, 20.0, &[8.0][..])
    );
}

/// The fills the sheet shows follow its annotative blocks: a block's solid
/// fill leaves with the block when the layout stops showing every scale, and
/// when the block loses the sheet's scale.
#[test]
fn the_sheet_fills_follow_its_annotative_blocks() {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, Insert, PolylineEdge};
    use document::types::Vector2;

    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(path);
    scene.define_block_raw(
        "FILLED",
        Vector3::ZERO,
        vec![EntityType::Hatch(Box::new(hatch))],
    );
    let document = &mut scene.session.document;
    let sheet = sheet_viewport(document, &layout);
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    document.set_viewport_annotation_scale(sheet, at_1);
    let mut place = |x: f64, scales: &[Handle]| {
        let insert = document
            .add_entity_to_layout(
                EntityType::Insert(Box::new(Insert::new("FILLED", Vector3::new(x, 10.0, 0.0)))),
                &layout,
            )
            .unwrap();
        for scale in scales {
            assert!(create_annotation_context(document, insert, *scale));
        }
        insert
    };
    place(10.0, &[at_50]);
    let both = place(50.0, &[at_50, at_1]);
    scene.set_annotation_all_visible(true);
    scene.bump_geometry();

    let fills = |scene: &Scene| scene.paper_sheet_render_models_for_view(false).0.len();
    let every_scale = fills(&scene);
    scene.set_annotation_all_visible(false);
    assert_eq!(
        fills(&scene),
        every_scale - 1,
        "the fill of a block without the sheet's scale leaves with it"
    );
    crate::scene::annotative::remove_annotation_context_for_scale(
        &mut scene.session.document,
        both,
        at_1,
    );
    scene.bump_entities(&[(both, crate::scene::ChangeKind::Modified)]);
    assert_eq!(
        fills(&scene),
        every_scale - 2,
        "a block that loses the sheet's scale takes its fill along"
    );
}

/// A reference on the sheet repointed to a block without fills (as
/// BLOCKREPLACE repoints it) takes the fill of its old block off the sheet.
#[test]
fn a_reference_repointed_to_a_block_without_fills_takes_its_fill_off_the_sheet() {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, Insert, Line, PolylineEdge};
    use document::types::Vector2;

    let mut scene = scene_on(None);
    let layout = scene.session.current_layout.clone();
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(path);
    scene.define_block_raw(
        "FILLED",
        Vector3::ZERO,
        vec![EntityType::Hatch(Box::new(hatch))],
    );
    scene.define_block_raw(
        "PLAIN",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_coords(0., 0., 0., 4., 0., 0.))],
    );
    let reference = scene
        .session
        .document
        .add_entity_to_layout(
            EntityType::Insert(Box::new(Insert::new("FILLED", Vector3::new(10.0, 10.0, 0.0)))),
            &layout,
        )
        .unwrap();
    scene.bump_geometry();

    // The sheet's own paper fill has no entity; the block's fill has one.
    let fills = |scene: &Scene| {
        scene
            .paper_sheet_render_models_for_view(false)
            .0
            .iter()
            .filter(|fill| fill.entity.is_some())
            .count()
    };
    assert_eq!(fills(&scene), 1, "the sheet shows the block's fill");
    if let Some(EntityType::Insert(insert)) = scene.session.document.get_entity_mut(reference) {
        insert.block_name = "PLAIN".to_string();
    }
    scene.bump_entities(&[(reference, crate::scene::ChangeKind::Modified)]);
    assert_eq!(
        fills(&scene),
        0,
        "a reference repointed to a block without fills takes its fill off the sheet"
    );
}

/// An evaluated reference can retain scale contexts after its named dynamic
/// definition was made non-annotative.
fn block_with_retained_context(annotative: Option<bool>) -> (Scene, Handle, Handle, Handle) {
    use document::entities::{Insert, Line, Viewport};
    use document::objects::ObjectContextKind;
    use document::xdata::{ExtendedDataRecord, XDataValue};

    let mut scene = scene_on(None);
    for name in ["CONDUCTOR", "*U1"] {
        scene.define_block_raw(
            name,
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_coords(0., 0., 0., 2., 0., 0.))],
        );
    }
    let definition = scene
        .session.document
        .block_records
        .get("CONDUCTOR")
        .unwrap()
        .handle;
    if let Some(value) = annotative {
        super::block_metadata::set_annotation_flags(&mut scene.session.document, definition, value, false);
    }
    let representation = scene.session.document.block_records.get("*U1").unwrap().handle;
    let mut app = document::tables::AppId::new("AcDbBlockRepBTag");
    app.handle = scene.session.document.allocate_handle();
    scene.session.document.app_ids.add(app).unwrap();
    let mut tag = ExtendedDataRecord::new("AcDbBlockRepBTag");
    tag.add_value(XDataValue::Integer16(1));
    tag.add_value(XDataValue::Handle(definition));
    scene.session.document.set_object_xdata_record(representation, tag);

    let stored = ensure_scale_object(&mut scene.session.document, &Scale::new("1:50", 1., 50.));
    let displayed = ensure_scale_object(&mut scene.session.document, &Scale::new("1:25", 1., 25.));
    let insert = scene
        .session.document
        .add_entity(EntityType::Insert(Box::new(Insert::new(
            "*U1",
            Vector3::new(10., 10., 0.),
        ))))
        .unwrap();
    assert!(create_annotation_context(
        &mut scene.session.document,
        insert,
        stored
    ));
    // Imported references can have context dictionaries without an entity-level
    // flag. The effective definition carries the explicit annotation state.
    crate::entities::dispatch::set_entity_xdata(&mut scene.session.document, insert, "AcadAnnotative", None);
    for object in scene.session.document.objects.values_mut() {
        if let ObjectType::ObjectContextData(context) = object {
            if let ObjectContextKind::BlkRef { insertion, .. } = &mut context.kind {
                *insertion = Vector3::new(80., 80., 0.);
            }
        }
    }

    let mut viewport = Viewport::new();
    viewport.id = 2;
    viewport.width = 100.;
    viewport.height = 100.;
    viewport.view_height = 100.;
    viewport.view_center = Vector3::new(50., 50., 0.);
    let viewport = scene
        .session.document
        .add_entity_to_layout(
            EntityType::Viewport(Box::new(viewport)),
            &scene.session.current_layout,
        )
        .unwrap();
    scene
        .session.document
        .set_viewport_annotation_scale(viewport, displayed);
    (scene, insert, viewport, displayed)
}

#[test]
fn a_non_annotative_dynamic_block_stays_visible_in_a_paper_viewport() {
    let (scene, insert, viewport, _) = block_with_retained_context(Some(false));
    assert!(!scene.annotation_all_visible());
    let wires = scene.model_wires_for_viewport_arc(viewport, 0.);
    assert!(wires
        .wires
        .iter()
        .any(|wire| Scene::handle_from_wire_name(&wire.name) == Some(insert)));
}

#[test]
fn a_non_annotative_dynamic_block_keeps_its_stored_placement() {
    let (scene, insert, _, displayed) = block_with_retained_context(Some(false));
    let entity = scene.session.document.get_entity(insert).unwrap();
    assert!(!super::annotative::is_annotative(&scene.session.document, entity));
    let placed =
        super::annotative::entity_for_annotation_context(&scene.session.document, entity, Some(displayed));
    let EntityType::Insert(placed) = placed.as_ref() else {
        panic!("expected INSERT")
    };
    assert_eq!(placed.insert_point, Vector3::new(10., 10., 0.));
}

#[test]
fn active_and_unmarked_dynamic_block_contexts_still_filter_by_scale() {
    for flag in [Some(true), None] {
        let (scene, insert, viewport, displayed) = block_with_retained_context(flag);
        let entity = scene.session.document.get_entity(insert).unwrap();
        assert!(super::annotative::is_annotative(&scene.session.document, entity));
        assert!(annotative_offscale_for(
            &scene.session.document,
            entity.common(),
            Some(displayed),
            false
        ));
        assert!(!scene
            .model_wires_for_viewport_arc(viewport, 0.)
            .wires
            .iter()
            .any(|wire| Scene::handle_from_wire_name(&wire.name) == Some(insert)));
    }
}

#[test]
fn an_explicitly_disabled_object_ignores_retained_scale_contexts() {
    use document::xdata::XDataValue;

    let mut document = Document::new();
    let stored = ensure_scale_object(&mut document, &Scale::new("1:50", 1., 50.));
    let displayed = ensure_scale_object(&mut document, &Scale::new("1:25", 1., 25.));
    let handle = annotative_text(&mut document, None, stored);
    let text = document.get_entity_mut(handle).unwrap();
    let mut record = text
        .common()
        .extended_data
        .get_record("AcadAnnotative")
        .unwrap()
        .clone();
    // Keep the dictionary intact, as files with obsolete contexts do.
    record.values[3] = XDataValue::Integer16(0);
    text.common_mut().extended_data.upsert_record(record);
    let text = document.get_entity(handle).unwrap();
    assert!(!annotative_offscale_for(
        &document,
        text.common(),
        Some(displayed),
        false
    ));
    assert!(
        super::annotative::active_object_context_for_scale(&document, handle, Some(displayed))
            .is_none()
    );
}

#[test]
fn non_annotative_dynamic_block_visibility_survives_dwg_and_dxf_roundtrips() {
    for format in ["dwg", "dxf"] {
        let (mut scene, insert, viewport, displayed) = block_with_retained_context(Some(false));
        let bytes = crate::io::save_to_bytes(&scene.session.document, format, document::DxfVersion::AC1032)
            .expect("save synthetic drawing");
        scene.session.document = crate::io::load_bytes(&format!("synthetic.{format}"), bytes)
            .expect("reopen synthetic drawing");
        let entity = scene.session.document.get_entity(insert).unwrap();
        // The obsolete data is preserved for round-trip fidelity, but has no
        // effect on display or placement while annotation scaling is off.
        assert!(!super::annotative::object_scale_memberships(&scene.session.document, insert).is_empty());
        assert!(
            !annotative_offscale_for(&scene.session.document, entity.common(), Some(displayed), false),
            "{format}: definition metadata must survive the round trip"
        );
        assert!(
            scene
                .model_wires_for_viewport_arc(viewport, 0.)
                .wires
                .iter()
                .any(|wire| Scene::handle_from_wire_name(&wire.name) == Some(insert)),
            "{format}"
        );
    }
}

#[test]
fn attributes_of_a_non_annotative_dynamic_block_ignore_obsolete_placement() {
    use document::entities::AttributeEntity;
    use document::objects::ObjectContextKind;
    use document::types::Vector2;

    let (mut scene, insert, _, displayed) = block_with_retained_context(Some(false));
    let mut attribute = AttributeEntity::new("CIRCUIT".into(), "4".into());
    attribute.insertion_point = Vector3::new(11., 12., 0.);
    attribute.alignment_point = attribute.insertion_point;
    let handle = scene
        .session.document
        .add_entity(EntityType::AttributeEntity(Box::new(attribute)))
        .unwrap();
    assert!(create_annotation_context(
        &mut scene.session.document,
        handle,
        displayed
    ));
    crate::entities::dispatch::set_entity_xdata(&mut scene.session.document, handle, "AcadAnnotative", None);
    for object in scene.session.document.objects.values_mut() {
        if let ObjectType::ObjectContextData(context) = object {
            if let ObjectContextKind::MTextAttribute(context) = &mut context.kind {
                context.insertion = Vector2::new(90., 90.);
                context.alignment = context.insertion;
            }
        }
    }
    let EntityType::AttributeEntity(mut attribute) =
        scene.session.document.get_entity(handle).unwrap().clone()
    else {
        panic!("expected ATTRIB")
    };
    scene.session.document.remove_entity(handle);
    attribute.common.owner_handle = insert;
    assert!(!super::annotative::place_attribute_for_annotation_scale(
        &scene.session.document,
        &mut attribute,
        Some(displayed),
    ));
    assert_eq!(attribute.insertion_point, Vector3::new(11., 12., 0.));
}

/// How many times `work` asked for the annotation flag of a block
/// reference's definition.
fn insert_flag_lookups(work: impl FnOnce()) -> usize {
    use crate::scene::annotative::INSERT_FLAG_LOOKUPS;
    INSERT_FLAG_LOOKUPS.with(|count| count.set(0));
    work();
    INSERT_FLAG_LOOKUPS.with(std::cell::Cell::get)
}

/// A pass over the drawing asks each block reference for its scale
/// representation. A reference that has none must not pay for the flag of
/// its definition: that lookup searches the definitions of the drawing.
#[test]
fn a_reference_with_no_scale_representation_does_not_ask_for_its_definitions_flag() {
    use crate::scene::annotative::{
        active_object_context_for_scale, entity_for_annotation_context,
    };
    use document::entities::{Insert, Line};

    let mut scene = scene_on(None);
    scene.define_block_raw(
        "PLAIN",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_coords(0., 0., 0., 2., 0., 0.))],
    );
    let insert = scene
        .session.document
        .add_entity(EntityType::Insert(Box::new(Insert::new(
            "PLAIN",
            Vector3::new(10., 10., 0.),
        ))))
        .unwrap();
    let entity = scene.session.document.get_entity(insert).unwrap();

    let lookups = insert_flag_lookups(|| {
        assert!(active_object_context_for_scale(&scene.session.document, insert, None).is_none());
        let placed = entity_for_annotation_context(&scene.session.document, entity, None);
        assert!(matches!(placed, std::borrow::Cow::Borrowed(_)));
    });
    assert_eq!(lookups, 0);
}

/// A reference that has a scale representation still asks, and the flag of
/// its definition still decides: off hides the representation, on or absent
/// keeps it.
#[test]
fn a_reference_with_a_scale_representation_still_obeys_its_definitions_flag() {
    use crate::scene::annotative::active_object_context_for_scale;

    for (flag, kept) in [(Some(false), false), (Some(true), true), (None, true)] {
        let (scene, insert, _, _) = block_with_retained_context(flag);
        let mut found = false;
        let lookups = insert_flag_lookups(|| {
            found = active_object_context_for_scale(&scene.session.document, insert, None).is_some();
        });
        assert_eq!(found, kept, "flag {flag:?}");
        assert_eq!(lookups, 1, "flag {flag:?}");
    }
}

/// ANNORESET gives every scale the point of the scale shown. A centred text
/// then starts as far from it as its letters reach at each: other programs
/// draw it from there.
#[test]
fn a_centred_text_keeps_a_start_at_each_scale_it_is_reset_to() {
    use crate::scene::annotative::reset_annotation_context_positions;
    use document::entities::TextHorizontalAlignment;
    use document::objects::ObjectContextKind;
    let mut scene = scene_on(None);
    let document = &mut scene.session.document;
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    let at = Vector3::new(100.0, 0.0, 0.0);
    let mut text = Text::with_value("AB", at).with_height(2.5);
    text.horizontal_alignment = TextHorizontalAlignment::Center;
    text.alignment_point = Some(at);
    text.insertion_point.x -= 2.0;
    let text = document.add_entity(EntityType::Text(Box::new(text))).unwrap();
    for scale in [at_1, at_50] {
        assert!(create_annotation_context(document, text, scale));
    }
    let points = |document: &Document| {
        [at_1, at_50].map(|scale| {
            let leaf = document.objects.values().find_map(|object| match object {
                ObjectType::ObjectContextData(leaf) if leaf.scale == scale => match &leaf.kind {
                    ObjectContextKind::Text {
                        insertion,
                        alignment,
                        ..
                    } => Some((insertion.x, alignment.x)),
                    _ => None,
                },
                _ => None,
            });
            leaf.expect("the text at the scale")
        })
    };
    assert_eq!(points(document), [(98.0, 100.0), (0.0, 100.0)]);

    if let Some(EntityType::Text(text)) = document.get_entity_mut(text) {
        text.insertion_point.x += 50.0;
        text.alignment_point = Some(Vector3::new(150.0, 0.0, 0.0));
    }
    assert!(reset_annotation_context_positions(document, text, Some(at_1)));
    assert_eq!(points(document), [(148.0, 150.0), (50.0, 150.0)]);
}
