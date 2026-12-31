use super::super::*;
use crate::command::StepInput;
use document::entities::Viewport;
use document::types::Vector3;
use document::EntityType;
use glam::DVec3;

#[test]
fn a_typed_point_on_its_frame_finds_a_viewport() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    for line in ["LAYOUT S Layout1", "ERASE ALL \"\"", "MVIEW 10,10 100,100", "CIRCLE 50,50 20", "ZOOM E"] {
        let _ = app.run_command_line(line);
    }
    let clipped = |app: &OpenCADStudio| {
        let scene = &app.tabs[i].scene;
        scene
            .session
            .document
            .entities()
            .filter_map(|entity| match entity {
                // The clipped viewport takes the size of the circle.
                EntityType::Viewport(v) if (v.center.x - 55.0).abs() < 6.0 => {
                    Some(v.status.non_rectangular_clipping)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(clipped(&app), [false]);
    // Inside the frame there is no viewport to pick.
    let _ = app.run_command_line("VPCLIP 30,85 50,70");
    assert_eq!(clipped(&app), [false]);
    let _ = app.run_command_line("VPCLIP 10,50 50,70");
    assert_eq!(clipped(&app), [true]);
}

#[test]
fn a_typed_point_on_its_frame_finds_an_underlay() {
    use printpdf::{Mm, PdfDocument, PdfPage, PdfSaveOptions};
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    // A page of 10 by 8 inches.
    let mut pdf = PdfDocument::new("typed pick");
    pdf.pages.push(PdfPage::new(Mm(254.0), Mm(203.2), Vec::new()));
    let bytes = pdf.save(&PdfSaveOptions::default(), &mut Vec::new());
    let path = "memory://typed-pick.pdf";
    crate::scene::model::pdf_raster::register_source(path, std::sync::Arc::new(bytes));
    let drawing = &mut app.tabs[i].scene.session.document;
    let definition = drawing.allocate_handle();
    drawing.objects.insert(
        definition,
        document::objects::ObjectType::UnderlayDefinition(
            document::objects::UnderlayDefinition::pdf(path, "1"),
        ),
    );
    let mut underlay = document::entities::Underlay::pdf();
    underlay.definition_handle = definition;
    let handle = app.tabs[i]
        .scene
        .add_entity(EntityType::Underlay(Box::new(underlay)));
    let _ = app.run_command_line("ZOOM W -5,-5 20,20");
    let there = |app: &OpenCADStudio| {
        app.tabs[i].scene.session.document.get_entity(handle).is_some()
    };
    let _ = app.run_command_line("ERASE 5,12 \"\"");
    app.tabs[i].active_cmd = None;
    assert!(there(&app));
    let _ = app.run_command_line("ERASE 0,4 \"\"");
    assert!(!there(&app));
}

#[test]
fn vpclip_clips_a_viewport_to_a_drawn_polygon() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let handle = {
        let scene = &mut app.tabs[i].scene;
        scene.session.document.add_layout("Sheet").unwrap();
        scene.set_current_layout("Sheet".into());
        let mut viewport = Viewport::new();
        viewport.id = 2;
        viewport.center = Vector3::new(50.0, 50.0, 0.0);
        viewport.width = 100.0;
        viewport.height = 100.0;
        viewport.view_height = 1000.0;
        viewport.turn_on();
        scene.add_entity(EntityType::Viewport(Box::new(viewport)))
    };

    let _ = app.run_command_line("VPCLIP");
    assert_eq!(
        app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("VPCLIP asks for a viewport")
            .prompt(),
        "Select viewport to clip:"
    );
    let _ = app.feed_command(StepInput::EntityPick(handle, DVec3::ZERO));
    assert_eq!(
        app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("then asks for the clipping object")
            .prompt(),
        "Select clipping object or [Polygonal] <Polygonal>:"
    );
    let _ = app.feed_command(StepInput::Enter);
    assert_eq!(
        app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("Polygonal asks for the start point")
            .prompt(),
        "Specify start point:"
    );
    for point in [(10.0, 10.0), (30.0, 10.0), (30.0, 25.0), (10.0, 25.0)] {
        let _ = app.feed_command(StepInput::Point(DVec3::new(point.0, point.1, 0.0)));
    }
    let _ = app.feed_command(StepInput::Text("C".into()));

    assert!(
        app.tabs[i].active_cmd.is_none(),
        "closing the polygon completes VPCLIP"
    );
    assert!(app.command_line.last_error.is_none());
    let document::EntityType::Viewport(clipped) =
        app.tabs[i].scene.session.document.get_entity(handle).unwrap()
    else {
        panic!("the viewport remains a Viewport")
    };
    assert!(
        !clipped.clip_boundary_handle.is_null(),
        "a clip boundary entity was created"
    );
    assert!(
        clipped.status.non_rectangular_clipping,
        "the viewport is marked as non-rectangularly clipped"
    );
    assert!(
        (clipped.width - 20.0).abs() < 1e-6 && (clipped.height - 15.0).abs() < 1e-6,
        "the viewport shrank to the drawn 20x15 boundary: {}x{}",
        clipped.width,
        clipped.height
    );
}
