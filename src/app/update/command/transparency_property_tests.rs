use super::*;

use crate::app::{Message, OpenCADStudio};
use crate::scene::model::object::PropValue;
use crate::ui::properties::FieldKey;
use crate::ui::properties::PropMsg;

fn type_value(app: &mut OpenCADStudio, value: &str) {
    let _ = app.update(Message::Prop(PropMsg::GeomInput {
        field: "transparency",
        value: value.into(),
    }));
    let _ = app.update(Message::Prop(PropMsg::GeomCommit("transparency")));
}

#[test]
fn transparency_typed_values_and_presets_update_a_solid_hatch() {
    let mut app = OpenCADStudio::new_for_test();
    let i = app.active_tab;
    let handle = app
        .commit_entity_handle(document::EntityType::Hatch(Box::new(
            document::entities::Hatch::new(),
        )))
        .expect("solid hatch");
    app.tabs[i].scene.select_entity(handle, true);
    app.refresh_properties();

    for value in ["0", "37", "90"] {
        type_value(&mut app, value);
        let common = app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .unwrap()
            .common();
        assert_eq!(
            crate::scene::creation_style::current_transparency_label(common.transparency),
            value
        );
    }
    // A preset must replace an uncommitted custom value in both the
    // document and the displayed field, and close the menu.
    let _ = app.update(Message::Prop(PropMsg::GeomInput {
        field: "transparency",
        value: "37".into(),
    }));
    app.tabs[i].properties.edit_choice_open = Some("transparency");
    let _ = app.update(Message::Prop(PropMsg::GeomChoiceChanged {
        field: "transparency",
        value: "50".into(),
    }));
    assert!(app.tabs[i].properties.edit_choice_open.is_none());
    assert!(!app.tabs[i]
        .properties
        .edit_buf
        .contains_key(&FieldKey::Geom("transparency")));
    let property = app.tabs[i]
        .properties
        .sections
        .iter()
        .flat_map(|s| &s.props)
        .find(|p| p.field == "transparency")
        .unwrap();
    let PropValue::EditChoice { value, options } = &property.value else {
        panic!("editable transparency");
    };
    assert_eq!(value, "50");
    assert_eq!(
        options,
        &crate::scene::creation_style::transparency_options()
    );

    let before = app.tabs[i]
        .scene
        .session.document
        .get_entity(handle)
        .unwrap()
        .common()
        .transparency;
    app.undo_active_tab();
    assert_ne!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .unwrap()
            .common()
            .transparency,
        before
    );
}

#[test]
fn transparency_typing_without_selection_updates_the_creation_default() {
    let mut app = OpenCADStudio::new_for_test();
    let i = app.active_tab;
    app.refresh_properties();
    type_value(&mut app, "37");
    assert_eq!(
        crate::scene::creation_style::current_transparency_label(
            app.tabs[i].scene.session.document.current_entity_transparency()
        ),
        "37"
    );
    for invalid in ["91", "-3", "25.5", "abc"] {
        type_value(&mut app, invalid);
        assert_eq!(
            crate::scene::creation_style::current_transparency_label(
                app.tabs[i].scene.session.document.current_entity_transparency()
            ),
            "37"
        );
    }
}

fn choose_material(app: &mut OpenCADStudio, value: &str) {
    let _ = app.update(Message::Prop(PropMsg::GeomChoiceChanged {
        field: "material",
        value: value.into(),
    }));
}

fn add_material(app: &mut OpenCADStudio, name: &str) -> document::Handle {
    let i = app.active_tab;
    let document = &mut app.tabs[i].scene.session.document;
    let mut material = document::objects::Material::new();
    let handle = document.allocate_handle();
    material.handle = handle;
    material.owner = document.header.acad_material_dict_handle;
    material.name = name.into();
    document
        .objects
        .insert(handle, document::objects::ObjectType::Material(Box::new(material)));
    handle
}

/// The Material row: its value and its choices.
fn material_row(app: &OpenCADStudio) -> (String, Vec<String>) {
    app.tabs[app.active_tab]
        .properties
        .sections
        .iter()
        .flat_map(|section| &section.props)
        .find(|property| property.field == "material")
        .and_then(|property| match &property.value {
            PropValue::Choice { selected, options } => Some((selected.clone(), options.clone())),
            _ => None,
        })
        .expect("a material row")
}

#[test]
fn the_material_chosen_with_nothing_selected_goes_to_new_objects() {
    let mut app = OpenCADStudio::new_for_test();
    let i = app.active_tab;
    let oak = add_material(&mut app, "Oak");
    for (name, flags, handle) in [
        ("ByBlock", 1, None),
        ("Global", 2, None),
        ("Oak", 3, Some(oak)),
        ("ByLayer", 0, None),
    ] {
        app.refresh_properties();
        choose_material(&mut app, name);
        assert_eq!(material_row(&app).0, name);
        let line = app
            .commit_entity_handle(document::EntityType::Line(document::entities::Line::new()))
            .expect("a line");
        let common = app.tabs[i].scene.session.document.get_entity(line).unwrap().common();
        assert_eq!((common.material_flags, common.material_handle), (flags, handle), "{name}");
    }
}

#[test]
fn choosing_the_material_of_new_objects_is_undone() {
    let mut app = OpenCADStudio::new_for_test();
    app.refresh_properties();
    choose_material(&mut app, "Global");
    app.undo_active_tab();
    app.refresh_properties();
    assert_eq!(material_row(&app).0, "ByLayer");
}

#[test]
fn a_selected_object_can_get_a_material_of_the_drawing() {
    let mut app = OpenCADStudio::new_for_test();
    let i = app.active_tab;
    let oak = add_material(&mut app, "Oak");
    let line = app
        .commit_entity_handle(document::EntityType::Line(document::entities::Line::new()))
        .expect("a line");
    app.tabs[i].scene.select_entity(line, true);
    app.refresh_properties();
    assert_eq!(material_row(&app).1, ["ByLayer", "ByBlock", "Global", "Oak"]);
    choose_material(&mut app, "Oak");
    assert_eq!(material_row(&app).0, "Oak");
    let common = app.tabs[i].scene.session.document.get_entity(line).unwrap().common();
    assert_eq!((common.material_flags, common.material_handle), (3, Some(oak)));
}

/// Lines with `materials`, selected together.
fn select_lines_with(app: &mut OpenCADStudio, materials: &[Option<document::Handle>]) -> Vec<document::Handle> {
    let i = app.active_tab;
    let lines: Vec<_> = materials
        .iter()
        .map(|material| {
            let handle = app
                .commit_entity_handle(document::EntityType::Line(document::entities::Line::new()))
                .expect("a line");
            if material.is_some() {
                let entity = app.tabs[i].scene.session.document.get_entity_mut(handle).unwrap();
                entity.common_mut().material_flags = 3;
                entity.common_mut().material_handle = *material;
            }
            handle
        })
        .collect();
    for (n, line) in lines.iter().enumerate() {
        app.tabs[i].scene.select_entity(*line, n == 0);
    }
    app.refresh_properties();
    lines
}

#[test]
fn several_selected_objects_offer_the_materials_of_the_drawing() {
    let mut app = OpenCADStudio::new_for_test();
    let i = app.active_tab;
    let oak = add_material(&mut app, "Oak");
    let lines = select_lines_with(&mut app, &[None, None]);
    assert_eq!(material_row(&app), ("ByLayer".into(), ["ByLayer", "ByBlock", "Global", "Oak"].map(String::from).to_vec()));
    choose_material(&mut app, "Oak");
    assert_eq!(material_row(&app).0, "Oak");
    for line in lines {
        let common = app.tabs[i].scene.session.document.get_entity(line).unwrap().common();
        assert_eq!((common.material_flags, common.material_handle), (3, Some(oak)));
    }
}

#[test]
fn several_selected_objects_of_different_materials_show_that_they_vary() {
    let mut app = OpenCADStudio::new_for_test();
    let oak = add_material(&mut app, "Oak");
    let pine = add_material(&mut app, "Pine");
    select_lines_with(&mut app, &[Some(oak), Some(pine)]);
    assert_eq!(
        material_row(&app),
        (
            crate::entities::common::VARIES_LABEL.to_string(),
            ["ByLayer", "ByBlock", "Global", "Oak", "Pine"].map(String::from).to_vec()
        )
    );
}
