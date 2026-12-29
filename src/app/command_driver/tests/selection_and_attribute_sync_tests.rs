#[cfg(test)]
mod selection_and_attribute_sync_tests {
    use crate::app::OpenCADStudio;

    fn out_text(app: &OpenCADStudio) -> String {
        app.command_line.history_plain_text().trim().to_string()
    }

    fn new_app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app
    }

    fn add_line(app: &mut OpenCADStudio, x1: f64, y1: f64, x2: f64, y2: f64) -> document::Handle {
        use document::entities::Line;
        use document::types::Vector3;
        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;
        let line = Line::from_points(Vector3::new(x1, y1, 0.0), Vector3::new(x2, y2, 0.0));
        doc.add_entity(document::EntityType::Line(line)).unwrap()
    }

    /// M086: SELECTSIMILAR is a selection command, so it may only add objects
    /// the user can see and pick. An object on an off layer is never drawn and
    /// never hit-tested; the old path walked every top-level handle and added
    /// it anyway, so a following MOVE or ERASE silently changed geometry the
    /// user could not see.
    #[test]
    fn selectsimilar_skips_objects_on_an_off_layer() {
        let mut app = new_app();
        let i = app.active_tab;
        let visible = add_line(&mut app, 0.0, 0.0, 10.0, 0.0);
        let hidden = add_line(&mut app, 0.0, 5.0, 10.0, 5.0);

        let _ = app.run_command_line("-LAYER NEW HIDDEN");
        let _ = app.run_command_line("-LAYER OFF HIDDEN");
        app.tabs[i]
            .scene
            .session.document
            .get_entity_mut(hidden)
            .unwrap()
            .common_mut()
            .layer = "HIDDEN".to_string();

        app.tabs[i].scene.select_entities(&[visible]);
        // Type-only similarity: both objects are lines, so layer is the only
        // thing that can keep the hidden one out.
        app.prefs.select_similar_mode = 0;
        let _ = app.run_command_line("SELECTSIMILAR");

        let out = out_text(&app);
        assert!(out.contains("Select Similar: 0 added"), "{out}");
        assert!(app.tabs[i].scene.session.selection_set.selected.contains(&visible));
        assert!(
            !app.tabs[i].scene.session.selection_set.selected.contains(&hidden),
            "an object on an off layer must not be selected"
        );
    }

    /// Inside a viewport, SELECTSIMILAR looks for similar objects in the
    /// model, where the picked object is, not on the sheet around the
    /// viewport.
    #[test]
    fn selectsimilar_inside_a_viewport_looks_in_the_model() {
        use document::entities::Line;
        use document::types::Vector3;
        let mut app = new_app();
        let i = app.active_tab;
        let seed = add_line(&mut app, 0.0, 0.0, 10.0, 0.0);
        let twin = add_line(&mut app, 0.0, 5.0, 10.0, 5.0);
        let on_sheet = app.tabs[i]
            .scene
            .session.document
            .add_entity_to_layout(
                document::EntityType::Line(Line::from_points(
                    Vector3::new(20.0, 20.0, 0.0),
                    Vector3::new(40.0, 20.0, 0.0),
                )),
                "Layout1",
            )
            .unwrap();
        app.tabs[i].scene.set_current_layout("Layout1".to_string());
        app.tabs[i].scene.load_current_layout_state();
        let _ = app.run_command_line("VPORTS SINGLE");
        let _ = app.feed_active_cmd("F");
        let layout_block = app.tabs[i].scene.current_layout_block_handle_pub();
        let viewport = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Viewport(viewport)
                    if viewport.id > 1 && viewport.common.owner_handle == layout_block =>
                {
                    Some(viewport.common.handle)
                }
                _ => None,
            })
            .expect("a viewport onto the model");
        app.tabs[i].scene.session.active_viewport = Some(viewport);

        app.tabs[i].scene.select_entities(&[seed]);
        app.prefs.select_similar_mode = 0;
        let _ = app.run_command_line("SELECTSIMILAR");

        let selected = &app.tabs[i].scene.session.selection_set.selected;
        assert!(
            !selected.contains(&on_sheet),
            "the line on the sheet stays out: {}",
            out_text(&app)
        );
        assert!(
            selected.contains(&twin),
            "the other line in the model is selected: {}",
            out_text(&app)
        );
    }

    /// A field on an attribute definition is what makes its references show
    /// live text. ATTSYNC rebuilds every reference from the definitions, but
    /// it built fresh attributes without copying the definition's field, so a
    /// field added after the references were placed never reached them and a
    /// field they already had was dropped.
    #[test]
    fn attsync_copies_a_field_from_the_attribute_definition() {
        use document::entities::{AttributeDefinition, AttributeEntity, Insert};
        use document::types::Vector3;
        use document::EntityType;

        let mut app = new_app();
        let i = app.active_tab;
        app.tabs[i].scene.session.document.source_path = Some(r"C:\work\PLAN.dwg".to_string());
        app.tabs[i].scene.define_block_raw(
            "TAGGED",
            Vector3::ZERO,
            vec![EntityType::AttributeDefinition(Box::new(AttributeDefinition {
                insertion_point: Vector3::new(2.0, 2.0, 0.0),
                height: 1.0,
                ..AttributeDefinition::new("TITLE".into(), "Title".into(), String::new())
            }))],
        );
        let mut insert = Insert::new("TAGGED", Vector3::new(100.0, 100.0, 0.0));
        insert
            .attributes
            .push(AttributeEntity::new("TITLE".into(), String::new()));
        let reference = app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(insert)));
        assert!(!reference.is_null(), "the reference is placed");

        let definition = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("TAGGED")
            .expect("the definition")
            .entity_handles
            .iter()
            .copied()
            .find(|handle| {
                matches!(
                    app.tabs[i].scene.session.document.get_entity(*handle),
                    Some(EntityType::AttributeDefinition(_))
                )
            })
            .expect("the definition carries an ATTDEF");
        crate::entities::field::set_text_field(
            &mut app.tabs[i].scene.session.document,
            definition,
            Some((r#"\AcVar Filename \f "%fn6""#.to_string(), Vec::new())),
            "PLAN.dwg",
        );

        let _ = app.run_command_line("ATTSYNC TAGGED");

        let document = &app.tabs[i].scene.session.document;
        let EntityType::Insert(insert) = document.get_entity(reference).expect("reference") else {
            panic!("not an insert");
        };
        let attribute = insert
            .attributes
            .iter()
            .find(|a| a.tag == "TITLE")
            .expect("the rebuilt attribute");
        assert!(
            crate::entities::field::common_hosts_field(document, &attribute.common),
            "the rebuilt attribute must host the definition's field"
        );
        assert_eq!(
            attribute.get_value(),
            "PLAN.dwg",
            "the field is resolved for the reference"
        );
    }

    /// TITLED with the definition TITLE and one placed reference of it, whose
    /// attribute reads `typed`; the definition and the reference.
    fn titled(app: &mut OpenCADStudio) -> (document::Handle, document::Handle) {
        use document::entities::{AttributeDefinition, AttributeEntity, Insert};
        use document::types::Vector3;
        use document::EntityType;
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let title = AttributeDefinition::new("TITLE".into(), "Title".into(), String::new());
        let title = EntityType::AttributeDefinition(Box::new(title));
        scene.define_block_raw("TITLED", Vector3::ZERO, vec![title]);
        let mut insert = Insert::new("TITLED", Vector3::ZERO);
        let attribute = AttributeEntity::new("TITLE".into(), "typed".into());
        insert.attributes.push(attribute);
        let reference = scene.add_entity(EntityType::Insert(Box::new(insert)));
        let definition = scene
            .session
            .document
            .entities_in_block("TITLED")
            .find(|entity| matches!(entity, EntityType::AttributeDefinition(_)))
            .map(|entity| entity.common().handle)
            .expect("the definition");
        (definition, reference)
    }

    fn title_of(
        app: &OpenCADStudio,
        reference: document::Handle,
    ) -> document::entities::AttributeEntity {
        let document = &app.tabs[app.active_tab].scene.session.document;
        match document.get_entity(reference) {
            Some(document::EntityType::Insert(insert)) => insert.attributes[0].clone(),
            _ => panic!("not an insert"),
        }
    }

    fn set_field(app: &mut OpenCADStudio, host: document::Handle, code: &str) {
        let i = app.active_tab;
        let document = &mut app.tabs[i].scene.session.document;
        let field = Some((code.to_string(), Vec::new()));
        crate::entities::field::set_text_field(document, host, field, "----");
    }

    /// Give the drawing a new file name and update its fields, as a save does.
    fn rename_drawing(app: &mut OpenCADStudio, name: &str) {
        let i = app.active_tab;
        let document = &mut app.tabs[i].scene.session.document;
        document.source_path = Some(format!(r"C:\work\{name}.dwg"));
        crate::entities::field::update_fields(document, 32, None);
    }

    /// The old field stayed on the attribute, and its next update wrote the
    /// old value over the new one.
    #[test]
    fn attsync_replaces_the_field_an_attribute_had() {
        let mut app = new_app();
        let i = app.active_tab;
        let (definition, reference) = titled(&mut app);
        set_field(&mut app, definition, r"\AcVar Filename");
        rename_drawing(&mut app, "PLAN");
        let _ = app.run_command_line("ATTSYNC TITLED");
        assert!(title_of(&app, reference).value.contains("PLAN"));
        let fields = app.tabs[i].scene.session.document.fields.len();

        let _ = app.run_command_line("ATTSYNC TITLED");
        assert_eq!(
            app.tabs[i].scene.session.document.fields.len(),
            fields,
            "a second ATTSYNC adds no field"
        );

        set_field(&mut app, definition, r"\AcVar ctab");
        let _ = app.run_command_line("ATTSYNC TITLED");
        let title = title_of(&app, reference);
        assert_eq!(title.value, "Model");
        rename_drawing(&mut app, "OTHER");
        assert_eq!(title_of(&app, reference).value, "Model");
        let document = &app.tabs[i].scene.session.document;
        assert_eq!(document.fields.len(), fields);
        let shown = crate::entities::field::whole_text_field(document, title.common.handle);
        assert_eq!(shown.map(|(code, _)| code).as_deref(), Some(r"\AcVar ctab"));
    }

    /// A field set on one attribute alone is part of its value: ATTSYNC keeps
    /// it, and it can still be taken off.
    #[test]
    fn attsync_keeps_the_field_of_a_single_attribute() {
        let mut app = new_app();
        let i = app.active_tab;
        let (_, reference) = titled(&mut app);
        let host = title_of(&app, reference).common.handle;
        set_field(&mut app, host, r"\AcVar ctab");

        let _ = app.run_command_line("ATTSYNC TITLED");

        let title = title_of(&app, reference);
        let document = &mut app.tabs[i].scene.session.document;
        assert!(crate::entities::field::common_hosts_field(
            document,
            &title.common
        ));
        crate::entities::field::set_text_field(document, title.common.handle, None, "");
        assert!(document.fields.is_empty(), "the field can be removed");
    }

    /// The positions an attribute had at other annotation scales belong to
    /// the old definition; they do not come back with the field.
    #[test]
    fn attsync_drops_the_old_scale_positions_of_an_attribute_with_a_field() {
        use document::objects::{Dictionary, ObjectType};
        let mut app = new_app();
        let i = app.active_tab;
        let (_, reference) = titled(&mut app);
        let host = title_of(&app, reference).common.handle;
        set_field(&mut app, host, r"\AcVar ctab");
        let root = title_of(&app, reference).common.xdictionary_handle.unwrap();
        let document = &mut app.tabs[i].scene.session.document;
        let mut scales = Dictionary::new();
        scales.handle = document.allocate_handle();
        scales.owner = root;
        let manager = scales.handle;
        document
            .objects
            .insert(manager, ObjectType::Dictionary(scales));
        if let Some(ObjectType::Dictionary(dictionary)) = document.objects.get_mut(&root) {
            dictionary.add_entry("AcDbContextDataManager", manager);
        }

        let _ = app.run_command_line("ATTSYNC TITLED");

        let root = title_of(&app, reference)
            .common
            .xdictionary_handle
            .expect("the field's");
        let document = &app.tabs[i].scene.session.document;
        let Some(ObjectType::Dictionary(dictionary)) = document.objects.get(&root) else {
            panic!("no dictionary");
        };
        let names: Vec<&str> = dictionary
            .entries
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(names, ["ACAD_FIELD"]);
        assert!(!document.objects.contains_key(&manager));
    }

    /// Without a field, the old positions go with their whole dictionary.
    #[test]
    fn attsync_drops_the_dictionary_of_an_attribute_without_a_field() {
        use document::objects::{Dictionary, ObjectType};
        let mut app = new_app();
        let i = app.active_tab;
        let (_, reference) = titled(&mut app);
        let document = &mut app.tabs[i].scene.session.document;
        let mut dictionary = Dictionary::new();
        dictionary.handle = document.allocate_handle();
        let root = dictionary.handle;
        document
            .objects
            .insert(root, ObjectType::Dictionary(dictionary));
        if let Some(document::EntityType::Insert(insert)) = document.get_entity_mut(reference) {
            insert.attributes[0].common.xdictionary_handle = Some(root);
        }

        let _ = app.run_command_line("ATTSYNC TITLED");

        assert_eq!(title_of(&app, reference).common.xdictionary_handle, None);
    }
}
