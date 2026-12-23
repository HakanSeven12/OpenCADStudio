use super::*;

#[test]
fn a_plugin_image_of_a_region_decoded_format_takes_the_decoders_size() {
    ocs_model::media::region_decoder::PatternDecoder::install();
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);

    let image = |path: &str| {
        EntityType::RasterImage(document::entities::RasterImage::new(
            path,
            document::types::Vector3::new(0.0, 0.0, 0.0),
            1.0,
            1.0,
        ))
    };
    let handles = host.add_entities(vec![
        image("orthophoto-40x20.pattern"),
        image("nothing_reads_this.unknown"),
    ]);

    assert!(handles[1].is_null(), "an unreadable reference stays refused");
    let Some(EntityType::RasterImage(added)) = host.document().get_entity(handles[0]) else {
        panic!("the decoded image was refused");
    };
    assert_eq!((added.size.x, added.size.y), (40.0, 20.0));
    let definition = added.definition_handle.expect("an image definition");
    assert!(matches!(
        host.document().objects.get(&definition),
        Some(document::objects::ObjectType::ImageDefinition(d)) if d.file_name == "orthophoto-40x20.pattern"
    ));
}

#[test]
fn add_entities_batch_assigns_handles_and_publishes_once() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);

    let pts: Vec<EntityType> = (0..5)
        .map(|i| {
            EntityType::Point(Point::at(document::types::Vector3::new(
                i as f64, i as f64, 0.0,
            )))
        })
        .collect();
    let handles = host.add_entities(pts);

    assert_eq!(handles.len(), 5);
    assert!(handles.iter().all(|h| !h.is_null()));
    // Each handle is unique.
    let mut set = std::collections::HashSet::new();
    for h in &handles {
        assert!(set.insert(h.value()));
    }
    // All entities are in the document.
    for h in &handles {
        assert!(host.document().get_entity(*h).is_some());
    }
}

#[test]
fn update_entity_replaces_in_place_preserving_handle() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let h = host.add_entity(EntityType::Point(Point::at(document::types::Vector3::new(
        1.0, 1.0, 0.0,
    ))));
    let epoch_before = host.app.tabs[0].scene.epochs.geometry_epoch;

    // Edit a snapshot copy (as a plugin would) and commit it.
    let mut edited = host.document().get_entity(h).unwrap().clone();
    edited.common_mut().layer = "PLUGIN_EDIT".to_string();
    assert!(host.update_entity(edited));

    // Same handle, edit applied, geometry re-tessellated.
    let got = host
        .document()
        .get_entity(h)
        .expect("entity kept its handle");
    assert_eq!(got.common().layer, "PLUGIN_EDIT");
    assert_ne!(
        host.app.tabs[0].scene.epochs.geometry_epoch, epoch_before,
        "update should bump geometry"
    );

    // Updating an unknown handle fails and changes nothing.
    let mut ghost = Point::new();
    ghost.common.handle = Handle::new(999_999);
    assert!(!host.update_entity(EntityType::Point(ghost)));
}

fn reference_test_line(end_x: f64, y: f64, handle: Handle) -> EntityType {
    let mut line = document::entities::Line::from_points(
        document::types::Vector3::new(0.0, y, 0.0),
        document::types::Vector3::new(end_x, y, 0.0),
    );
    line.common.handle = handle;
    EntityType::Line(line)
}

#[test]
fn reference_only_refusals_record_no_undo_step() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    // Marking an absent entity refuses.
    assert!(host.set_reference_only(Handle::new(999_999), true).is_err());
    let handle = host.add_entity(reference_test_line(10.0, 0.0, Handle::NULL));
    // A locked layer is as unwritable for the designation as for every
    // other plugin write.
    host.app.tabs[0]
        .scene
        .session.document
        .layers
        .get_mut("0")
        .map(|layer| layer.lock());
    assert!(host.set_reference_only(handle, true).is_err());
    host.app.tabs[0]
        .scene
        .session.document
        .layers
        .get_mut("0")
        .map(|layer| layer.unlock());
    assert!(
        !host.app.tabs[0].scene.session.is_reference_only(handle),
        "refusals must not partially apply the designation"
    );
    assert_eq!(
        host.app.tabs[0].history.undo_stack.len(),
        0,
        "refusals record no undo step"
    );
    // An idempotent re-mark succeeds without recording another step.
    host.set_reference_only(handle, true).unwrap();
    assert_eq!(host.app.tabs[0].history.undo_stack.len(), 1);
    host.set_reference_only(handle, true).unwrap();
    assert_eq!(
        host.app.tabs[0].history.undo_stack.len(),
        1,
        "an idempotent re-mark records no undo step"
    );
}

#[test]
fn reference_only_designation_composes_undo_like_entity_writes() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let handle = host.add_entity(reference_test_line(10.0, 0.0, Handle::NULL));
    // A scope-less designation is one undo step of its own.
    host.set_reference_only(handle, true).unwrap();
    host.set_reference_only(handle, false).unwrap();
    assert_eq!(host.app.tabs[0].history.undo_stack.len(), 2);

    // Undo reverts the unmark, redo re-applies it.
    drop(host);
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert!(host.app.tabs[0].scene.session.is_reference_only(handle));
    drop(host);
    app.redo_steps(1);
    let mut host = HostSession::new(&mut app, 0);
    assert!(!host.app.tabs[0].scene.session.is_reference_only(handle));

    // Inside a plugin-opened push_undo scope the designation joins the
    // scope: an entity write plus two markings is ONE step under the
    // plugin's label.
    host.push_undo("PLUGIN: refresh");
    let preview = host.add_entity(EntityType::Point(Point::at(document::types::Vector3::new(
        3.0, 0.0, 0.0,
    ))));
    host.set_reference_only(preview, true).unwrap();
    host.set_reference_only(handle, true).unwrap();
    drop(host);
    app.finish_pending_history(0);
    assert_eq!(app.tabs[0].history.undo_stack.len(), 3);
    assert_eq!(app.tabs[0].history.undo_stack[2].label(), "PLUGIN: refresh");

    // Undoing the plugin operation reverts it whole.
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert!(
        host.app.tabs[0]
            .scene
            .session.document
            .get_entity(preview)
            .is_none(),
        "undoing the scope removed the entity created inside it"
    );
    assert!(
        !host.app.tabs[0].scene.session.is_reference_only(handle),
        "undoing the scope restored the designation's prior state"
    );
}

#[test]
fn reference_only_designation_is_not_written_to_dwg_or_dxf() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let handle = host.add_entity(reference_test_line(10.0, 0.0, Handle::NULL));
    host.set_reference_only(handle, true).unwrap();
    // The designation lives in the scene's in-memory set only.
    assert!(host.app.tabs[0].scene.session.is_reference_only(handle));

    // The host writes nothing of its own into the document: no APPID
    // registration, no marker XDATA on the designated entity.
    assert!(host.document().app_ids.get("OCS").is_none());
    assert!(
        host.document()
            .get_entity(handle)
            .expect("designated entity")
            .common()
            .extended_data
            .get_record("OCS")
            .is_none()
    );

    let contains_marker =
        |bytes: &[u8]| bytes.windows(15).any(|window| window == b"REFERENCE_ONLY");

    // DWG: the marker string appears nowhere in the saved bytes, and a
    // reopened file carries neither the host APPID nor the marker record.
    let dwg = document::DwgWriter::write_to_vec(host.document()).unwrap();
    assert!(
        !contains_marker(&dwg),
        "DWG save must not contain the designation marker"
    );
    let reloaded = crate::io::load_bytes("reference-only.dwg", dwg).unwrap();
    assert!(reloaded.app_ids.get("OCS").is_none());
    assert!(
        reloaded
            .get_entity(handle)
            .expect("the line survives the round trip")
            .common()
            .extended_data
            .get_record("OCS")
            .is_none()
    );
    assert!(
        !contains_marker(&document::DwgWriter::write_to_vec(&reloaded).unwrap()),
        "a re-save of the reopened file stays marker-free"
    );

    // DXF: same contract for the text format.
    let dxf = document::DxfWriter::new(host.document())
        .write_to_vec()
        .unwrap();
    assert!(
        !contains_marker(&dxf),
        "DXF save must not contain the designation marker"
    );
    let reloaded = crate::io::load_bytes("reference-only.dxf", dxf).unwrap();
    assert!(reloaded.app_ids.get("OCS").is_none());
    assert!(
        reloaded
            .get_entity(handle)
            .expect("the line survives the round trip")
            .common()
            .extended_data
            .get_record("OCS")
            .is_none()
    );
}

#[test]
fn erasing_a_designated_entity_undoes_designation_with_it() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let handle = host.add_entity(reference_test_line(10.0, 0.0, Handle::NULL));
    host.set_reference_only(handle, true).unwrap();

    // The plugin erase path removes a designated entity inside a scope:
    // entity and set entry leave together.
    host.push_undo("PLUGIN: replace the underlying model");
    host.remove_entity(handle);
    drop(host);
    app.finish_pending_history(0);
    let host = HostSession::new(&mut app, 0);
    assert!(host.app.tabs[0].scene.session.document.get_entity(handle).is_none());
    assert!(!host.app.tabs[0].scene.session.is_reference_only(handle));
    drop(host);

    // Undoing the erase restores the entity AND its designation: the set
    // mutation rode the scope as an explicit designation channel.
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert!(
        host.app.tabs[0].scene.session.document.get_entity(handle).is_some(),
        "undo restored the erased entity"
    );
    assert!(
        host.app.tabs[0].scene.session.is_reference_only(handle),
        "undo restored the designation together with its entity"
    );
}

#[test]
fn user_paths_refuse_and_plugin_paths_write_reference_only_entities() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let handle = host.add_entity(reference_test_line(10.0, 0.0, Handle::NULL));
    host.set_reference_only(handle, true).unwrap();
    let plain = host.add_entity(reference_test_line(10.0, 5.0, Handle::NULL));

    // Grips: the reference-only entity contributes none; the editable one
    // keeps its own.
    host.set_selection(&[handle]).unwrap();
    host.app.refresh_selected_grips();
    assert!(
        host.app.tabs[0].selected_grips.is_empty(),
        "reference-only entities contribute no grips"
    );
    host.set_selection(&[plain]).unwrap();
    host.app.refresh_selected_grips();
    assert!(!host.app.tabs[0].selected_grips.is_empty());

    // The user in-place update refuses; the user batch skips only the
    // reference-only member; the plugin-owned variants write through.
    assert!(
        !host.app.tabs[0]
            .scene
            .update_entity(reference_test_line(20.0, 0.0, handle))
    );
    let applied = host.app.tabs[0].scene.update_entities(vec![
        reference_test_line(20.0, 0.0, handle),
        reference_test_line(20.0, 5.0, plain),
    ]);
    assert_eq!(
        applied, 1,
        "the user batch applies only the editable entity"
    );
    let end_x = |scene: &crate::scene::Scene, h: Handle| match scene.session.document.get_entity(h) {
        Some(EntityType::Line(line)) => line.end.x,
        _ => panic!("entity {h:?} must be a line"),
    };
    let scene = &host.app.tabs[0].scene;
    assert_eq!(
        end_x(scene, handle),
        10.0,
        "the user paths refused the write"
    );
    assert_eq!(end_x(scene, plain), 20.0);
    // The plugin-owned variant writes through. A real plugin refresh
    // clones the live entity (designation included), edits it, and
    // replaces it — so model that flow instead of a bare synthetic.
    let mut moved = match host.app.tabs[0].scene.session.document.get_entity(handle) {
        Some(entity) => entity.clone(),
        _ => unreachable!("the entity exists"),
    };
    if let EntityType::Line(line) = &mut moved {
        line.end.x = 30.0;
    }
    assert!(host.app.tabs[0].scene.update_entity_plugin(moved));
    let scene = &host.app.tabs[0].scene;
    assert_eq!(
        end_x(scene, handle),
        30.0,
        "the plugin-owned update writes through"
    );
    assert!(
        scene.session.is_reference_only(handle),
        "a refresh-style plugin write preserves the designation"
    );

    // User erase skips reference-only entities; the plugin erase path
    // removes them.
    host.app.tabs[0].scene.erase_entities(&[handle]);
    assert!(
        host.app.tabs[0].scene.session.document.get_entity(handle).is_some(),
        "user erase skips reference-only entities"
    );
    host.app.tabs[0].scene.erase_entities_plugin(&[handle]);
    assert!(
        host.app.tabs[0].scene.session.document.get_entity(handle).is_none(),
        "the plugin erase path removes reference-only entities"
    );
    assert!(host.app.tabs[0].scene.session.document.get_entity(plain).is_some());
}

#[test]
fn select_all_visible_skips_reference_only_entities() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let handle = host.add_entity(reference_test_line(10.0, 0.0, Handle::NULL));
    host.set_reference_only(handle, true).unwrap();
    let plain = host.add_entity(reference_test_line(10.0, 5.0, Handle::NULL));

    assert_eq!(host.app.tabs[0].scene.select_all_visible(), 1);
    let selected = host.app.tabs[0].scene.selected_handles_in_order();
    assert_eq!(selected, vec![plain]);
}

#[test]
fn add_and_update_auto_register_novel_layers_with_real_handles() {
    // A plugin adds/edits an entity naming a layer no LAYER command ever
    // created. The layer must gain a real table entry (non-null handle) so
    // it survives a DWG save instead of collapsing to layer 0 (#252, #67).
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);

    assert!(!host.document().layers.contains("PLUGIN-LAYER"));
    let mut pt = Point::at(document::types::Vector3::new(3.0, 3.0, 0.0));
    pt.common.layer = "PLUGIN-LAYER".to_string();
    host.add_entity(EntityType::Point(pt));

    let layer = host
        .document()
        .layers
        .get("PLUGIN-LAYER")
        .expect("novel layer auto-registered on add_entity");
    assert!(
        !layer.handle.is_null(),
        "auto-registered layer must carry a real handle (#67)"
    );

    // Adding again on the same (now-existing) layer must not duplicate or
    // error — the always-present default "0" is likewise never re-created.
    let count_before = host.document().layers.len();
    host.add_entity(EntityType::Point(Point::new())); // default layer "0"
    let mut pt2 = Point::new();
    pt2.common.layer = "PLUGIN-LAYER".to_string();
    host.add_entity(EntityType::Point(pt2));
    assert_eq!(host.document().layers.len(), count_before);

    // Retargeting an entity to a novel layer via update_entity registers it.
    let h = host.add_entity(EntityType::Point(Point::new()));
    let mut edited = host.document().get_entity(h).unwrap().clone();
    edited.common_mut().layer = "EDIT-LAYER".to_string();
    assert!(host.update_entity(edited));
    assert!(host.document().layers.contains("EDIT-LAYER"));
}

#[test]
fn remove_entity_deletes_and_clears_caches() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let h = host.add_entity(EntityType::Point(Point::at(document::types::Vector3::new(
        2.0, 2.0, 0.0,
    ))));
    assert!(host.document().get_entity(h).is_some());

    assert!(host.remove_entity(h));
    assert!(host.document().get_entity(h).is_none());
    assert!(!host.app.tabs[0].scene.models.hatches.contains_key(&h));
    assert!(!host.app.tabs[0].scene.models.meshes.contains_key(&h));

    // Removing an already-gone handle reports false.
    assert!(!host.remove_entity(h));
}

#[test]
fn update_entity_refreshes_selected_grips() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let handle = {
        let mut host = HostSession::new(&mut app, 0);
        let mut line = document::entities::Line::new();
        line.start = document::types::Vector3::new(1.0, 1.0, 0.0);
        line.end = document::types::Vector3::new(3.0, 1.0, 0.0);
        let handle = host.add_entity(EntityType::Line(line));
        host.set_selection(&[handle]).unwrap();
        handle
    };
    // A real selection event rebuilt the grip cache the way the app's
    // own paths do.
    app.refresh_selected_grips();
    assert_eq!(app.tabs[0].selected_grips.len(), 3);
    assert_eq!(
        app.tabs[0]
            .selected_grips
            .iter()
            .map(|grip| grip.world)
            .collect::<Vec<_>>(),
        vec![
            glam::DVec3::new(1.0, 1.0, 0.0),
            glam::DVec3::new(3.0, 1.0, 0.0),
            glam::DVec3::new(2.0, 1.0, 0.0),
        ]
    );
    {
        let mut host = HostSession::new(&mut app, 0);
        let mut edited = host.document().get_entity(handle).cloned().unwrap();
        if let EntityType::Line(line) = &mut edited {
            line.start = document::types::Vector3::new(101.0, 1.0, 0.0);
            line.end = document::types::Vector3::new(103.0, 1.0, 0.0);
        }
        assert!(host.update_entity(edited));
    }
    // The cached grip markers must sit on the refreshed geometry, not at
    // their pre-edit positions.
    assert_eq!(
        app.tabs[0]
            .selected_grips
            .iter()
            .map(|grip| grip.world)
            .collect::<Vec<_>>(),
        vec![
            glam::DVec3::new(101.0, 1.0, 0.0),
            glam::DVec3::new(103.0, 1.0, 0.0),
            glam::DVec3::new(102.0, 1.0, 0.0),
        ]
    );
}

#[test]
fn update_entities_transaction_refreshes_selected_grips() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let handle = {
        let mut host = HostSession::new(&mut app, 0);
        let mut line = document::entities::Line::new();
        line.start = document::types::Vector3::new(0.0, 0.0, 0.0);
        line.end = document::types::Vector3::new(2.0, 0.0, 0.0);
        let handle = host.add_entity(EntityType::Line(line));
        host.set_selection(&[handle]).unwrap();
        handle
    };
    app.refresh_selected_grips();
    assert_eq!(app.tabs[0].selected_grips.len(), 3);
    {
        let mut host = HostSession::new(&mut app, 0);
        let mut edited = host.document().get_entity(handle).cloned().unwrap();
        if let EntityType::Line(line) = &mut edited {
            line.start = document::types::Vector3::new(50.0, 0.0, 0.0);
            line.end = document::types::Vector3::new(52.0, 0.0, 0.0);
        }
        host.update_entities_transaction("Move line", vec![edited])
            .unwrap();
    }
    app.finish_pending_history(0);
    assert_eq!(
        app.tabs[0]
            .selected_grips
            .iter()
            .map(|grip| grip.world)
            .collect::<Vec<_>>(),
        vec![
            glam::DVec3::new(50.0, 0.0, 0.0),
            glam::DVec3::new(52.0, 0.0, 0.0),
            glam::DVec3::new(51.0, 0.0, 0.0),
        ]
    );
}

#[test]
fn remove_entity_clears_selected_grips_of_removed_entity() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let handle = {
        let mut host = HostSession::new(&mut app, 0);
        let mut line = document::entities::Line::new();
        line.start = document::types::Vector3::new(1.0, 1.0, 0.0);
        line.end = document::types::Vector3::new(3.0, 1.0, 0.0);
        let handle = host.add_entity(EntityType::Line(line));
        host.set_selection(&[handle]).unwrap();
        handle
    };
    app.refresh_selected_grips();
    assert_eq!(app.tabs[0].selected_grips.len(), 3);
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(host.remove_entity(handle));
    }
    // Erase deselects the handle; the grip cache must drop the markers
    // of the removed entity instead of keeping them until the next
    // selection event.
    assert!(app.tabs[0].selected_grips.is_empty());
}

#[test]
fn update_entity_without_selection_keeps_grip_cache_empty() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let handle = {
        let mut host = HostSession::new(&mut app, 0);
        let mut line = document::entities::Line::new();
        line.start = document::types::Vector3::new(1.0, 1.0, 0.0);
        line.end = document::types::Vector3::new(3.0, 1.0, 0.0);
        host.add_entity(EntityType::Line(line))
    };
    app.refresh_selected_grips();
    assert!(app.tabs[0].selected_grips.is_empty());
    {
        let mut host = HostSession::new(&mut app, 0);
        let mut edited = host.document().get_entity(handle).cloned().unwrap();
        if let EntityType::Line(line) = &mut edited {
            line.start = document::types::Vector3::new(10.0, 1.0, 0.0);
        }
        // Still succeeds; nothing was selected, so no panic, no phantom
        // grips.
        assert!(host.update_entity(edited));
    }
    assert!(app.tabs[0].selected_grips.is_empty());
}

#[test]
fn background_tab_update_leaves_active_grips_untouched() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let _handle = {
        let mut host = HostSession::new(&mut app, 0);
        let mut line = document::entities::Line::new();
        line.start = document::types::Vector3::new(1.0, 1.0, 0.0);
        line.end = document::types::Vector3::new(3.0, 1.0, 0.0);
        let handle = host.add_entity(EntityType::Line(line));
        host.set_selection(&[handle]).unwrap();
        handle
    };
    app.refresh_selected_grips();
    assert_eq!(app.tabs[0].selected_grips.len(), 3);
    // Mark one cached grip so an accidental refresh (which would rebuild
    // it from the active tab's unchanged scene) is observable.
    app.tabs[0].selected_grips[0].world = glam::DVec3::new(999.0, 999.0, 0.0);
    // A second document tab is background while tab 0 stays active.
    app.push_test_document();
    assert_eq!(app.active_tab, 0);
    {
        let mut host = HostSession::new(&mut app, 1);
        let mut line = document::entities::Line::new();
        line.start = document::types::Vector3::new(100.0, 100.0, 0.0);
        line.end = document::types::Vector3::new(102.0, 100.0, 0.0);
        let background = host.add_entity(EntityType::Line(line));
        host.set_selection(&[background]).unwrap();
        let mut edited = host.document().get_entity(background).cloned().unwrap();
        if let EntityType::Line(line) = &mut edited {
            line.start = document::types::Vector3::new(200.0, 100.0, 0.0);
        }
        assert!(host.update_entity(edited));
    }
    // The background-tab session neither refreshed nor disturbed the
    // active tab's cached grips.
    assert_eq!(
        app.tabs[0].selected_grips[0].world,
        glam::DVec3::new(999.0, 999.0, 0.0)
    );
    assert_eq!(app.tabs[0].selected_grips.len(), 3);
}

/// A script names a catalogue pattern; the host gives the hatch its lines.
#[test]
fn a_scripted_hatch_gets_the_lines_of_its_pattern() {
    use document::entities::{Hatch, HatchPattern, HatchPatternType};
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let named = |name: &str| {
        let mut hatch = Hatch::new();
        hatch.is_solid = false;
        hatch.pattern_type = HatchPatternType::Predefined;
        hatch.pattern = HatchPattern::new(name);
        hatch.pattern_scale = 2.0;
        hatch
    };
    let read = |host: &HostSession<'_>, handle: Handle| match host.document().get_entity(handle) {
        Some(EntityType::Hatch(hatch)) => (**hatch).clone(),
        _ => panic!("no hatch"),
    };

    let handle = host.add_entity(EntityType::Hatch(Box::new(named("ansi31"))));
    let hatch = read(&host, handle);
    assert_eq!(hatch.pattern.name, "ANSI31");
    assert_eq!(hatch.pattern.lines.len(), 1);
    let offset = hatch.pattern.lines[0].offset;
    assert!((offset.x.hypot(offset.y) - 6.35).abs() < 1e-4, "{offset:?}");

    // Another name, again without lines.
    let mut edited = hatch.clone();
    edited.pattern = HatchPattern::new("ANSI32");
    assert!(host.update_entity(EntityType::Hatch(Box::new(edited.clone()))));
    assert_eq!(read(&host, handle).pattern.lines.len(), 2);

    // A name nobody knows is refused, unless it brings its own lines.
    edited.pattern = HatchPattern::new("NO_SUCH_PATTERN");
    assert!(!host.update_entity(EntityType::Hatch(Box::new(edited.clone()))));
    assert!(host
        .add_entity(EntityType::Hatch(Box::new(named("NO_SUCH_PATTERN"))))
        .is_null());
    edited.pattern.lines = hatch.pattern.lines.clone();
    assert!(host.update_entity(EntityType::Hatch(Box::new(edited))));
    assert_eq!(read(&host, handle).pattern.lines, hatch.pattern.lines);
}

/// A script makes a hatch first and gives it its boundary afterwards, in the drawing and in a block.
#[test]
fn a_scripted_hatch_may_wait_for_its_boundary() {
    use document::entities::{Hatch, HatchPattern};
    use ocs_plugin_api::host::TableOperation as Op;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let mut hatch = Hatch::new();
    hatch.is_solid = false;
    hatch.is_associative = true;
    hatch.pattern = HatchPattern::new("ANSI31");
    let named = |name: &str| {
        let mut hatch = hatch.clone();
        hatch.pattern = HatchPattern::new(name);
        EntityType::Hatch(Box::new(hatch))
    };

    let handle = host.add_entity(named("ANSI31"));
    let Some(EntityType::Hatch(made)) = host.document().get_entity(handle).cloned() else {
        panic!("no hatch")
    };
    let mut scaled = made.clone();
    scaled.set_pattern_scale(3.0);
    assert!(host.update_entity(EntityType::Hatch(scaled)));

    let line = host.add_entity(EntityType::Line(Line::default()));
    host.table_operation(Op::BlockCreate {
        name: "Panel".into(),
        entities: vec![line],
        base_point: [0.0; 3],
        erase_originals: false,
        description: None,
    })
    .unwrap();
    let add = |name: &str| Op::BlockEntityAdd {
        block: "Panel".into(),
        entity: named(name),
    };
    assert!(host.table_operation(add("NO_SUCH_PATTERN")).is_err());
    host.table_operation(add("ANSI31")).unwrap();
    let lines: Vec<usize> = host
        .document()
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Hatch(hatch) if hatch.common.handle != handle => {
                Some(hatch.pattern.lines.len())
            }
            _ => None,
        })
        .collect();
    assert_eq!(lines, [1]);
}

#[test]
fn update_entities_batch_applies_valid_skips_unknown_and_locked_with_single_bump() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);

    let locked_layer = host.add_layer(ocs_plugin_api::host::LayerConfig {
        name: "LOCKED_BATCH".to_string(),
        locked: Some(true),
        ..Default::default()
    });
    assert!(locked_layer.is_some());

    let h1 = host.add_entity(EntityType::Point(Point::at(document::types::Vector3::new(
        1.0, 0.0, 0.0,
    ))));
    let h2 = host.add_entity(EntityType::Point(Point::at(document::types::Vector3::new(
        2.0, 0.0, 0.0,
    ))));
    // Temporarily unlock to place an entity on LOCKED_BATCH, then lock again.
    assert!(host.modify_layer(ocs_plugin_api::host::LayerConfig {
        name: "LOCKED_BATCH".to_string(),
        locked: Some(false),
        ..Default::default()
    }));
    let mut on_locked = Point::at(document::types::Vector3::new(3.0, 0.0, 0.0));
    on_locked.common.layer = "LOCKED_BATCH".to_string();
    let h_locked = host.add_entity(EntityType::Point(on_locked));
    assert!(host.modify_layer(ocs_plugin_api::host::LayerConfig {
        name: "LOCKED_BATCH".to_string(),
        locked: Some(true),
        ..Default::default()
    }));

    let mut e1 = host.document().get_entity(h1).unwrap().clone();
    if let EntityType::Point(p) = &mut e1 {
        p.location.x = 11.0;
    }
    let mut e2 = host.document().get_entity(h2).unwrap().clone();
    if let EntityType::Point(p) = &mut e2 {
        p.location.x = 22.0;
    }
    let mut e_locked = host.document().get_entity(h_locked).unwrap().clone();
    if let EntityType::Point(p) = &mut e_locked {
        p.location.x = 33.0;
    }
    let mut ghost = Point::new();
    ghost.common.handle = Handle::new(999_999);

    let epoch_before = host.app.tabs[0].scene.epochs.geometry_epoch;
    let outcomes = host.update_entities(vec![e1, EntityType::Point(ghost), e_locked, e2]);
    assert_eq!(outcomes, vec![true, false, false, true]);
    // The epoch counter is process-wide, so parallel tests move it too:
    // only that the batch bumped it is checked here.
    assert!(
        host.app.tabs[0].scene.epochs.geometry_epoch > epoch_before,
        "update_entities should publish a geometry bump for the batch"
    );
    match host.document().get_entity(h1).unwrap() {
        EntityType::Point(p) => assert_eq!(p.location.x, 11.0),
        other => panic!("unexpected {other:?}"),
    }
    match host.document().get_entity(h2).unwrap() {
        EntityType::Point(p) => assert_eq!(p.location.x, 22.0),
        other => panic!("unexpected {other:?}"),
    }
    match host.document().get_entity(h_locked).unwrap() {
        EntityType::Point(p) => assert_eq!(p.location.x, 3.0),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn remove_entities_batch_erases_valid_skips_locked_and_duplicates() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);

    let h1 = host.add_entity(EntityType::Point(Point::at(document::types::Vector3::new(
        1.0, 0.0, 0.0,
    ))));
    let h2 = host.add_entity(EntityType::Point(Point::at(document::types::Vector3::new(
        2.0, 0.0, 0.0,
    ))));
    assert!(host.add_layer(ocs_plugin_api::host::LayerConfig {
        name: "LOCKED_DEL".to_string(),
        locked: Some(false),
        ..Default::default()
    }).is_some());
    let mut locked_pt = Point::at(document::types::Vector3::new(3.0, 0.0, 0.0));
    locked_pt.common.layer = "LOCKED_DEL".to_string();
    let h_locked = host.add_entity(EntityType::Point(locked_pt));
    assert!(host.modify_layer(ocs_plugin_api::host::LayerConfig {
        name: "LOCKED_DEL".to_string(),
        locked: Some(true),
        ..Default::default()
    }));

    let outcomes = host.remove_entities(vec![h1, Handle::new(999_999), h1, h_locked, h2]);
    assert_eq!(outcomes, vec![true, false, false, false, true]);
    assert!(host.document().get_entity(h1).is_none());
    assert!(host.document().get_entity(h2).is_none());
    assert!(host.document().get_entity(h_locked).is_some());
}

/// A script sets an OLE frame's upper-left and lower-right corners; the
/// upper-right and lower-left ones live in the frame header, which scripts
/// cannot write, and other programs place the picture from all four (#4641).
#[test]
fn a_scripted_ole_frame_move_keeps_its_header_corners_on_the_frame() {
    use document::entities::{Ole2Frame, OleFrameEnvelope};
    use document::types::Vector3;
    let header_corners = |entity: &EntityType| match entity {
        EntityType::Ole2Frame(ole) => match &ole.envelope {
            OleFrameEnvelope::Geometry {
                upper_right,
                lower_left,
                ..
            } => (*upper_right, *lower_left),
            other => panic!("frame header lost: {other:?}"),
        },
        other => panic!("expected the OLE frame, got {other:?}"),
    };
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let mut ole = Ole2Frame::new();
    ole.upper_left_corner = Vector3::new(10.0, 50.0, 0.0);
    ole.lower_right_corner = Vector3::new(50.0, 20.0, 0.0);
    ole.envelope = OleFrameEnvelope::Geometry {
        marker: 0x5581,
        upper_right: Vector3::new(50.0, 50.0, 0.0),
        lower_left: Vector3::new(10.0, 20.0, 0.0),
        extension_records: Vec::new(),
    };
    let handle = host.add_entity(EntityType::Ole2Frame(Box::new(ole)));
    assert!(!handle.is_null());

    // One frame edit through the direct route, one through a transaction.
    let edit = |host: &HostSession<'_>, dx: f64, width: f64| {
        let mut edited = host.document().get_entity(handle).unwrap().clone();
        let EntityType::Ole2Frame(ole) = &mut edited else {
            unreachable!()
        };
        ole.upper_left_corner.x += dx;
        ole.lower_right_corner.x = ole.upper_left_corner.x + width;
        edited
    };
    let moved = edit(&host, 5.0, 40.0);
    assert!(host.update_entity(moved));
    assert_eq!(
        header_corners(host.document().get_entity(handle).unwrap()),
        (Vector3::new(55.0, 50.0, 0.0), Vector3::new(15.0, 20.0, 0.0))
    );
    let widened = edit(&host, 0.0, 60.0);
    host.update_entities_transaction("Widen", vec![widened])
        .expect("transaction");
    assert_eq!(
        header_corners(host.document().get_entity(handle).unwrap()),
        (Vector3::new(75.0, 50.0, 0.0), Vector3::new(15.0, 20.0, 0.0))
    );
}

#[test]
fn joining_group_undoes_and_redoes_erase_and_both_repairs_together() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let handles = [1., 2., 3.].map(|x| host.add_entity(reference_test_line(x, 0., Handle::NULL)));
    host.begin_undo_group("erase");
    assert!(host.remove_entity(handles[0]));
    let tab = host.tab_id();
    let version = host.geometry_epoch();
    host.end_undo_group();

    // The host published the erase before the pending group landed.
    for &handle in &handles[1..] {
        ocs_plugin_api::host::HostApi::begin_undo_group_joining_for_plugin(
            &mut host, "repair", "close gap", tab, version,
        );
        assert!(crate::plugin::writes::op_group_owned_by("repair", &host));
        ocs_plugin_api::host::HostApi::close_plugin_undo_groups(&mut host, "other");
        assert!(host.undo_group_open());
        assert!(host.remove_entity(handle));
        ocs_plugin_api::host::HostApi::end_undo_group(&mut host);
    }
    drop(host);
    app.undo_steps(1);
    assert!(handles.iter().all(|&h| app.tabs[0].scene.session.document.get_entity(h).is_some()));
    app.redo_steps(1);
    assert!(handles.iter().all(|&h| app.tabs[0].scene.session.document.get_entity(h).is_none()));
}

#[test]
fn joining_group_requires_the_original_tab_version_and_adjacent_run() {
    for case in ["other tab", "unknown", "command", "replayed", "expired", "empty"] {
        let mut app = OpenCADStudio::new_for_test();
        app.tabs[0].is_start = false;
        let mut host = HostSession::new(&mut app, 0);
        let [a, b, c] = [1., 2., 3.].map(|x| host.add_entity(reference_test_line(x, 0., Handle::NULL)));
        host.begin_undo_group("erase");
        assert!(host.remove_entity(a));
        host.end_undo_group();
        let tab = host.tab_id();
        let version = host.geometry_epoch();
        let history = &mut host.app.tabs[0].history;
        // Simulate the built-in message boundary, after the entry landed.
        history.remember_delta_run(version);
        if case == "expired" {
            for next in 1..=8 {
                history.remember_delta_run(version + next);
            }
        }
        if case == "replayed" {
            host.app.undo_steps(1);
            host.app.redo_steps(1);
            let history = &mut host.app.tabs[0].history;
            history.remember_delta_run(version + 1);
            assert!(history.delta_run(version + 1).is_none());
        }
        if case == "command" || case == "empty" {
            host.begin_undo_group("intervening");
            assert!(host.remove_entity(b));
            host.end_undo_group();
        }
        let depth = host.undo_stack_len();
        host.begin_undo_group_joining(
            "repair",
            tab.wrapping_add(u64::from(case == "other tab")),
            if case == "unknown" { u64::MAX } else { version },
        );
        if case != "empty" {
            assert!(host.remove_entity(c));
        }
        host.end_undo_group();
        assert_eq!(host.undo_stack_len(), depth + usize::from(case != "empty"));
        drop(host);
        app.undo_steps(1);
        let doc = &app.tabs[0].scene.session.document;
        assert!(doc.get_entity(a).is_none(), "{case}");
        assert_eq!(doc.get_entity(b).is_none(), case == "command", "{case}");
        assert!(doc.get_entity(c).is_some(), "{case}");
    }
}

#[test]
fn joining_group_dispatch_rejects_foreign_begin_and_end() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest as Request, PluginResponse as Reply};
    use ocs_plugin_api::ipc::server::handle_plugin_request;

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let tab_id = host.tab_id();
    // The caller's identity comes from the connection, never from the payload.
    let dispatch = |host: &mut HostSession<'_>, caller: &str, request: Request| {
        let bytes = bincode::serialize(&request).unwrap();
        handle_plugin_request(host, caller, bincode::deserialize(&bytes).unwrap(), &mut |_| {}, true)
    };
    let join = || Request::BeginUndoGroupJoining {
        label: "repair".into(),
        tab_id,
        version: u64::MAX,
    };
    assert!(matches!(dispatch(&mut host, "owner", join()), Reply::Ok));
    for request in [
        join(),
        Request::BeginUndoGroup { label: "other".into() },
        Request::EndUndoGroup,
    ] {
        assert!(matches!(dispatch(&mut host, "other", request), Reply::Error(_)));
        assert!(crate::plugin::writes::op_group_owned_by("owner", &host));
    }
    assert!(matches!(dispatch(&mut host, "owner", Request::EndUndoGroup), Reply::Ok));
    assert!(!host.undo_group_open());
    assert!(matches!(dispatch(&mut host, "other", join()), Reply::Ok));
    ocs_plugin_api::host::HostApi::close_plugin_undo_groups(&mut host, "other");
    assert!(!host.undo_group_open());
}
