//! What the sheet draws: annotative objects, their grips and properties.

use super::*;

/// EXPLODE breaks a multileader on the sheet as the sheet draws it, as the
/// representation of the scale the sheet stores, even with a viewport onto
/// the model at 1:50 picked along with it.
#[test]
fn a_multileader_on_the_sheet_explodes_where_the_sheet_draws_it() {
    use document::entities::multileader::TextAttachmentPointType;
    use document::entities::MultiLeader;
    use document::types::Vector3;
    use document::EntityType;

    let mut app = OpenCADStudio::new_for_test();
    let (at_1, at_50, viewport) = a_sheet_with_a_1_50_viewport(&mut app);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let document = &mut scene.session.document;
    let note = document
        .add_entity_to_layout(
            EntityType::MultiLeader(Box::new(MultiLeader::with_text(
                "NOTE",
                Vector3::new(10.0, 5.0, 0.0),
                vec![Vector3::ZERO],
            ))),
            "Layout1",
        )
        .unwrap();
    let place = |document: &mut document::Document, x: f64| {
        if let Some(EntityType::MultiLeader(leader)) = document.get_entity_mut(note) {
            leader.context.text_location.x = x;
            // With a plane of its own, and attached by the edge that faces its
            // leader, its text stays where it is stored in any font.
            leader.context.base_point = Vector3::new(10.0, 5.0, 0.0);
            leader.context.text_attachment_point = TextAttachmentPointType::TopLeft;
        }
    };
    // Its text at x = 10 at 1:1, its own representation; at x = 500 at 1:50.
    assert!(crate::scene::annotative::create_annotation_context(document, note, at_1));
    place(document, 500.0);
    assert!(crate::scene::annotative::create_annotation_context(document, note, at_50));
    place(document, 10.0);
    scene.bump_geometry();
    scene.replace_selection([viewport, note].into_iter().collect());
    let _ = app.dispatch_command("EXPLODE");

    let document = &app.tabs[i].scene.session.document;
    assert!(document.get_entity(note).is_none(), "the multileader is exploded");
    let texts: Vec<f64> = document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::MText(text) if text.value == "NOTE" => Some(text.insertion_point.x),
            _ => None,
        })
        .collect();
    assert!(
        !texts.is_empty() && texts.iter().all(|x| (x - 10.0).abs() < 1e-6),
        "its text lands where the sheet draws it, at x = 10: {texts:?}"
    );
}

/// EXPLODE and XPLODE read the scale the sheet stores as often for many
/// objects on the sheet as for one.
#[test]
fn exploding_objects_on_the_sheet_reads_its_scale_once() {
    use crate::scene::annotative::SHEET_SCALE_LOOKUPS;
    use document::entities::{LwPolyline, LwVertex};
    use document::types::Vector2;
    use document::EntityType;

    let lookups = |command: &str, count: usize| -> usize {
        let mut app = OpenCADStudio::new_for_test();
        work_on_a_sheet_storing(&mut app, "1:1", 1.0);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let polylines: Vec<_> = (0..count)
            .map(|row| {
                let y = 10.0 * row as f64;
                let mut polyline = LwPolyline::new();
                polyline.vertices = [(0.0, y), (10.0, y), (10.0, y + 5.0)]
                    .into_iter()
                    .map(|(x, y)| LwVertex::new(Vector2::new(x, y)))
                    .collect();
                scene
                    .session
                    .document
                    .add_entity_to_layout(EntityType::LwPolyline(polyline), "Layout1")
                    .unwrap()
            })
            .collect();
        scene.bump_geometry();
        scene.replace_selection(polylines.into_iter().collect());
        SHEET_SCALE_LOOKUPS.with(|lookups| lookups.set(0));
        let _ = app.run_command_line(command);
        let lookups = SHEET_SCALE_LOOKUPS.with(std::cell::Cell::get);
        assert!(
            !app.tabs[i]
                .scene
                .session
                .document
                .entities()
                .any(|entity| matches!(entity, EntityType::LwPolyline(_))),
            "{command} breaks every polyline"
        );
        lookups
    };
    for command in ["EXPLODE", "XPLODE COLOR 1"] {
        assert_eq!(
            lookups(command, 30),
            lookups(command, 1),
            "{command} reads the sheet's scale as often for 30 objects as for one"
        );
    }
}


/// The Properties palette shows a dimension on the sheet as the sheet draws it,
/// even with a viewport onto the model at 1:50 picked along with it: its text
/// where the representation of the scale the sheet stores puts it.
#[test]
fn the_properties_of_a_dimension_on_the_sheet_show_what_the_sheet_draws() {
    use crate::entities::common::parse_shown_number;
    use crate::scene::model::object::PropValue;
    use document::types::Vector3;
    use glam::DVec3;

    let mut app = OpenCADStudio::new_for_test();
    let (at_1, at_50, viewport) = a_sheet_with_a_1_50_viewport(&mut app);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let document = &mut scene.session.document;
    let dimension = document
        .add_entity_to_layout(
            crate::modules::annotate::linear_dim::linear_dimension_entity(
                DVec3::new(50.0, 50.0, 0.0),
                DVec3::new(250.0, 50.0, 0.0),
                DVec3::new(150.0, 100.0, 0.0),
                DVec3::X,
                None,
            ),
            "Layout1",
        )
        .unwrap();
    let place_text = |document: &mut document::Document, y: f64| {
        let base = document
            .get_entity_mut(dimension)
            .and_then(crate::entities::dimension::as_dimension_mut)
            .expect("the dimension")
            .base_mut();
        base.text_middle_point = Vector3::new(150.0, y, 0.0);
        base.text_user_positioned = true;
    };
    // Its text at y = 120 at 1:1, its own representation; at y = 300 at 1:50.
    place_text(document, 120.0);
    assert!(crate::scene::annotative::create_annotation_context(document, dimension, at_1));
    place_text(document, 300.0);
    assert!(crate::scene::annotative::create_annotation_context(document, dimension, at_50));
    place_text(document, 120.0);
    scene.bump_geometry();
    scene.replace_selection([viewport, dimension].into_iter().collect());
    app.refresh_properties();
    let group = app.tabs[i]
        .properties
        .selection_groups
        .iter()
        .find(|group| group.handles == [dimension])
        .cloned()
        .expect("a group of the dimension alone");
    let _ = app.update(crate::app::Message::Prop(PropMsg::SelectionGroupChanged(group)));

    let shown: Vec<Option<f64>> = app.tabs[i]
        .properties
        .sections
        .iter()
        .flat_map(|section| section.props.iter())
        .filter(|row| row.field == "text_y")
        .map(|row| match &row.value {
            PropValue::EditNumber(text, _) | PropValue::EditText(text) => parse_shown_number(text),
            _ => None,
        })
        .collect();
    assert!(
        !shown.is_empty() && shown.iter().all(|y| y.is_some_and(|y| (y - 120.0).abs() < 1e-6)),
        "the panel shows the text the sheet draws, at y = 120: {shown:?}"
    );
}


/// A new drawing worked on in Layout1's paper space, whose sheet stores 1:1
/// and holds a viewport onto the model at 1:50. Answers the 1:1 and 1:50
/// scales and that viewport.
fn a_sheet_with_a_1_50_viewport(
    app: &mut OpenCADStudio,
) -> (document::Handle, document::Handle, document::Handle) {
    use crate::scene::annotative::ensure_scale_object;
    use document::entities::Viewport;
    use document::objects::Scale;
    use document::EntityType;

    let at_1 = work_on_a_sheet_storing(app, "1:1", 1.0);
    let document = &mut app.tabs[app.active_tab].scene.session.document;
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    let mut viewport = Viewport::new();
    viewport.id = 2;
    viewport.width = 100.0;
    viewport.height = 100.0;
    viewport.view_height = 5000.0;
    let viewport = document
        .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), "Layout1")
        .unwrap();
    document.set_viewport_annotation_scale(viewport, at_50);
    (at_1, at_50, viewport)
}

/// An object on the sheet shows its grips where the sheet draws it, as the
/// representation of the scale the sheet stores, even with a viewport onto
/// the model at 1:50 picked along with it.
#[test]
fn the_grips_of_an_object_on_the_sheet_sit_where_the_sheet_draws_it() {
    use document::entities::Text;
    use document::EntityType;

    let mut app = OpenCADStudio::new_for_test();
    let (at_1, at_50, viewport) = a_sheet_with_a_1_50_viewport(&mut app);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let document = &mut scene.session.document;
    let mut note = Text::new();
    note.value = "NOTE".to_string();
    note.height = 2.5;
    let note = document
        .add_entity_to_layout(EntityType::Text(Box::new(note)), "Layout1")
        .unwrap();
    let place = |document: &mut document::Document, x: f64| {
        if let Some(EntityType::Text(text)) = document.get_entity_mut(note) {
            text.insertion_point.x = x;
        }
    };
    // At x = 0 at 1:1, its own representation; at x = 500 at 1:50.
    assert!(crate::scene::annotative::create_annotation_context(document, note, at_1));
    place(document, 500.0);
    assert!(crate::scene::annotative::create_annotation_context(document, note, at_50));
    place(document, 0.0);
    scene.bump_geometry();
    scene.replace_selection([viewport, note].into_iter().collect());

    let grips = app.entity_grips_for(i, note).expect("the note's grips");
    let at = grips
        .iter()
        .find(|grip| grip.id == 0)
        .expect("its insertion grip")
        .world;
    assert!(
        at.x.abs() < 1e-9,
        "the grip sits on the note the sheet draws, at x = 0; it sits at x = {}",
        at.x
    );
}


/// A new drawing worked on in Layout1's paper space, whose sheet stores the
/// scale `name`: one paper unit to `drawing` units. Answers that scale.
fn work_on_a_sheet_storing(app: &mut OpenCADStudio, name: &str, drawing: f64) -> document::Handle {
    use crate::scene::annotative::ensure_scale_object;
    use document::entities::Viewport;
    use document::objects::Scale;
    use document::EntityType;

    app.automation_op(r#"{"op":"new"}"#);
    let scene = &mut app.tabs[app.active_tab].scene;
    scene.set_current_layout("Layout1".to_string());
    let document = &mut scene.session.document;
    let mut sheet = Viewport::new();
    sheet.id = 1;
    sheet.width = 420.0;
    sheet.height = 297.0;
    sheet.view_height = 297.0;
    let sheet = document
        .add_entity_to_layout(EntityType::Viewport(Box::new(sheet)), "Layout1")
        .unwrap();
    ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    let scale = ensure_scale_object(document, &Scale::new(name, 1.0, drawing));
    document.set_viewport_annotation_scale(sheet, scale);
    scale
}

/// A dimension on a sheet that stores 1:100 is drawn at paper size: its text
/// grip sits on the text the sheet draws, and sliding the text along the
/// dimension line leaves the line where it is.
#[test]
fn a_dimension_on_a_1_100_sheet_keeps_its_text_grip_on_the_drawn_text() {
    use glam::{DVec2, DVec3};

    let mut app = OpenCADStudio::new_for_test();
    let at_100 = work_on_a_sheet_storing(&mut app, "1:100", 100.0);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let document = &mut scene.session.document;
    // Text above the dimension line, and a line that follows its text.
    for style in document.dim_styles.iter_mut() {
        style.dimtxt = 2.5;
        style.dimgap = 0.625;
        style.dimexe = 5.0;
        style.dimtad = 1;
        style.dimtmove = 0;
    }
    let dimension = document
        .add_entity_to_layout(
            crate::modules::annotate::linear_dim::linear_dimension_entity(
                DVec3::ZERO,
                DVec3::new(4000.0, 0.0, 0.0),
                DVec3::new(2000.0, 100.0, 0.0),
                DVec3::X,
                None,
            ),
            "Layout1",
        )
        .unwrap();
    assert!(crate::scene::annotative::create_annotation_context(document, dimension, at_100));
    // Layout1 shows every scale, so the dimension is drawn whatever scale the
    // sheet is taken to draw at.
    scene.set_annotation_all_visible(true);
    scene.bump_geometry();

    let (mut low, mut high) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
    let wires = scene.entity_wires();
    for wire in wires
        .iter()
        .filter(|wire| crate::scene::Scene::handle_from_wire_name(&wire.name) == Some(dimension))
    {
        let text = wire.text_verts.iter().map(|vertex| vertex.pos);
        for [x, y, _] in wire.points.iter().copied().chain(text) {
            if x.is_finite() && y.is_finite() {
                let point = DVec2::new(f64::from(x), f64::from(y));
                low = low.min(point);
                high = high.max(point);
            }
        }
    }
    let grip = app
        .entity_grips_for(i, dimension)
        .expect("the dimension's grips")
        .iter()
        .find(|grip| grip.id == 3)
        .expect("its text grip")
        .world;
    let at = grip.truncate();
    assert!(
        at.cmpge(low - 1.0).all() && at.cmple(high + 1.0).all(),
        "the text grip sits on the dimension the sheet draws, within {low} to {high}; it sits at {at}"
    );

    app.tabs[i].scene.apply_grip(
        dimension,
        3,
        crate::scene::GripApply::Absolute(grip + DVec3::new(50.0, 0.0, 0.0)),
    );
    let line = match app.tabs[i].scene.session.document.get_entity(dimension) {
        Some(document::EntityType::Dimension(entity)) => entity.base().definition_point.y,
        _ => panic!("the dimension"),
    };
    assert!(
        (line - 100.0).abs() < 1e-6,
        "sliding the text along the dimension line leaves the line at y = 100; it is at y = {line}"
    );
}
