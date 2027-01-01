//! A viewport that takes another scale shows only the annotative objects that
//! have that scale. With ANNOAUTOSCALE on, the objects of the old scale get
//! the new one, so that they do not disappear from the sheet.

use crate::app::OpenCADStudio;
use crate::scene::annotative::{
    create_annotation_context, object_scale_memberships, set_annotative_marker,
};
use crate::ui::message::Message;
use crate::ui::messages::StatusBarMsg;
use crate::ui::properties::PropMsg;
use document::Handle;

/// A layout with one viewport at 1:50, and an annotative text in the model
/// that has the scale 1:50 only. The viewport is neither entered nor picked.
fn sheet_at_one_to_fifty(auto_scale: i8) -> (OpenCADStudio, Handle, Handle) {
    let (app, viewports, text) = sheet_with_viewports("SINGLE", auto_scale);
    assert_eq!(viewports.len(), 1);
    (app, viewports[0], text)
}

/// The same with the viewports of `VPORTS {arrangement}`.
fn sheet_with_viewports(arrangement: &str, auto_scale: i8) -> (OpenCADStudio, Vec<Handle>, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let text = app.tabs[i]
        .scene
        .add_entity(document::EntityType::Text(Box::new(
            document::entities::Text {
                value: "NOTE".into(),
                height: 2.5,
                ..Default::default()
            },
        )));
    let _ = app.run_command_line("CANNOSCALE 1:1");
    let scene = &mut app.tabs[i].scene;
    scene.set_current_layout("Layout1".into());
    scene.load_current_layout_state();
    let _ = app.run_command_line(&format!("VPORTS {arrangement}"));
    let _ = app.feed_active_cmd("F");
    app.tabs[i].scene.session.deselect_all();
    let scene = &mut app.tabs[i].scene;
    let viewports = scene.layout_viewport_handles();
    for viewport in &viewports {
        assert!(scene
            .set_viewport_scale_named_for(*viewport, "1:50")
            .is_some());
    }
    let fifty = scene.viewport_scale_handle(viewports[0]).unwrap();
    set_annotative_marker(&mut scene.session.document, text, true);
    assert!(create_annotation_context(
        &mut scene.session.document,
        text,
        fifty
    ));
    app.anno_scale.annotation_auto_scale = auto_scale;
    assert_eq!(scales_of(&app, text), ["1:50"]);
    for viewport in &viewports {
        assert_eq!(scale_of(&app, *viewport), "1:50");
    }
    (app, viewports, text)
}

fn scales_of(app: &OpenCADStudio, object: Handle) -> Vec<String> {
    let document = &app.tabs[app.active_tab].scene.session.document;
    let mut names: Vec<_> = object_scale_memberships(document, object)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    names.sort();
    names
}

fn scale_of(app: &OpenCADStudio, viewport: Handle) -> String {
    app.tabs[app.active_tab]
        .scene
        .viewport_annotation_scale_name(viewport)
        .unwrap_or_default()
}

#[test]
fn vpscale_gives_the_annotative_objects_the_new_scale() {
    let (mut app, viewport, text) = sheet_at_one_to_fifty(4);
    let _ = app.run_command_line("VPSCALE 1:100");
    assert_eq!(scale_of(&app, viewport), "1:100");
    assert_eq!(scales_of(&app, text), ["1:100", "1:50"]);
}

/// The scale and the objects go back together.
#[test]
fn one_undo_takes_back_vpscale_and_the_scale_of_the_objects() {
    let (mut app, viewport, text) = sheet_at_one_to_fifty(4);
    let _ = app.run_command_line("VPSCALE 1:100");
    assert_eq!(scales_of(&app, text).len(), 2);
    let _ = app.run_command_line("U");
    assert_eq!(scale_of(&app, viewport), "1:50");
    assert_eq!(scales_of(&app, text), ["1:50"]);
}

#[test]
fn vpscale_leaves_the_objects_alone_with_annoautoscale_off() {
    let (mut app, viewport, text) = sheet_at_one_to_fifty(-4);
    let _ = app.run_command_line("VPSCALE 1:100");
    assert_eq!(scale_of(&app, viewport), "1:100");
    assert_eq!(scales_of(&app, text), ["1:50"]);
}

/// A ratio that the list lacks scales the view only. The viewport keeps its
/// annotation scale, so that its objects still show.
#[test]
fn a_ratio_that_is_not_listed_keeps_the_annotation_scale() {
    let (mut app, viewport, text) = sheet_at_one_to_fifty(4);
    let scene = |app: &OpenCADStudio| {
        let scene = &app.tabs[app.active_tab].scene;
        (
            scene.viewport_effective_scale(viewport).unwrap(),
            scene.scale_list().len(),
        )
    };
    let (fifty, listed) = scene(&app);
    let _ = app.run_command_line("VPSCALE 1:33");
    let (factor, listed_after) = scene(&app);
    assert!(
        (factor - fifty * 50.0 / 33.0).abs() < 1.0e-9,
        "{factor} {fifty}"
    );
    assert_eq!(listed_after, listed);
    assert_eq!(scale_of(&app, viewport), "1:50");
    assert_eq!(scales_of(&app, text), ["1:50"]);
}

/// The old scale is that of the viewport, not that of the sheet round it,
/// also for a viewport that is neither entered nor picked.
#[test]
fn the_scale_menu_gives_the_objects_the_new_scale_too() {
    let (mut app, viewport, text) = sheet_at_one_to_fifty(4);
    let _ = app.update(Message::StatusBar(StatusBarMsg::SetViewportScale(
        "1:100".into(),
    )));
    assert_eq!(scale_of(&app, viewport), "1:100");
    assert_eq!(scales_of(&app, text), ["1:100", "1:50"]);
}

/// Select `viewports` and pick 1:100 as their standard scale in Properties.
fn pick_one_to_a_hundred_in_properties(app: &mut OpenCADStudio, viewports: &[Handle]) {
    let i = app.active_tab;
    for viewport in viewports {
        app.tabs[i].scene.select_entity(*viewport, false);
    }
    app.refresh_properties();
    let _ = app.update(Message::Prop(PropMsg::GeomChoiceChanged {
        field: "vscale_std",
        value: "1:100".into(),
    }));
    for viewport in viewports {
        assert_eq!(scale_of(app, *viewport), "1:100");
    }
}

#[test]
fn the_properties_panel_gives_the_objects_the_new_scale_too() {
    let (mut app, viewport, text) = sheet_at_one_to_fifty(4);
    pick_one_to_a_hundred_in_properties(&mut app, &[viewport]);
    assert_eq!(scales_of(&app, text), ["1:100", "1:50"]);
    let _ = app.run_command_line("U");
    assert_eq!(scale_of(&app, viewport), "1:50");
    assert_eq!(scales_of(&app, text), ["1:50"]);
}

#[test]
fn the_properties_panel_leaves_the_objects_alone_with_annoautoscale_off() {
    let (mut app, viewport, text) = sheet_at_one_to_fifty(-4);
    pick_one_to_a_hundred_in_properties(&mut app, &[viewport]);
    assert_eq!(scales_of(&app, text), ["1:50"]);
}

/// Mode 2 skips the layers that are frozen in the viewport that changes. An
/// object that the other viewport shows still gets the scale, whichever of
/// the two the layer is frozen in.
#[test]
fn each_viewport_of_a_selection_uses_its_own_frozen_layers() {
    for frozen_in in 0..2 {
        let (mut app, viewports, text) = sheet_with_viewports("2H", 2);
        assert_eq!(viewports.len(), 2);
        let document = &mut app.tabs[app.active_tab].scene.session.document;
        let layer = document.get_entity(text).unwrap().common().layer.clone();
        let layer = document.layers.get(&layer).unwrap().handle;
        if let Some(document::EntityType::Viewport(vp)) =
            document.get_entity_mut(viewports[frozen_in])
        {
            vp.frozen_layers.push(layer);
        }
        pick_one_to_a_hundred_in_properties(&mut app, &viewports);
        assert_eq!(scales_of(&app, text), ["1:100", "1:50"], "{frozen_in}");
    }
}

/// The user can act on "locked"; "locked or unknown" leaves them to guess.
#[test]
fn vpscale_says_that_the_viewport_is_locked() {
    let (mut app, viewport, text) = sheet_at_one_to_fifty(4);
    let i = app.active_tab;
    if let Some(document::EntityType::Viewport(vp)) =
        app.tabs[i].scene.session.document.get_entity_mut(viewport)
    {
        vp.status.locked = true;
    }
    let _ = app.run_command_line("VPSCALE 1:100");
    let error = app.command_line.last_error.clone().unwrap_or_default();
    assert!(error.contains("display is locked"), "{error}");
    assert_eq!(scale_of(&app, viewport), "1:50");
    assert_eq!(scales_of(&app, text), ["1:50"]);
}
