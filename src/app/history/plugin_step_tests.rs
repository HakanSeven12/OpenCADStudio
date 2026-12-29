//! Random plugin steps, undone and redone: the change list plugins get
//! against a comparison of the whole drawing before and after, and what is
//! drawn against a rebuild from nothing.

use crate::app::plugin_host::HostSession;
use crate::app::OpenCADStudio;
use document::entities::{Circle, Insert, Line, MText, Point, Solid};
use document::objects::{ObjectType, XRecordEntry};
use document::types::Vector3;
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{Document, EntityType, Handle};
use ocs_plugin_api::host::DrawOrderPlacement;
use std::collections::{BTreeMap, BTreeSet};

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % limit
    }

    fn point(&mut self) -> Vector3 {
        Vector3::new(self.below(1000) as f64, self.below(1000) as f64, 0.0)
    }
}

fn insert(at: Vector3) -> EntityType {
    let mut insert = Insert::new("PLUGIN_BLOCK", at);
    insert.common.handle = Handle::NULL;
    EntityType::Insert(Box::new(insert))
}

fn own_data(application: usize, value: usize) -> ExtendedDataRecord {
    ExtendedDataRecord {
        application_name: format!("PLUGIN{application}"),
        values: vec![XDataValue::String(format!("data {value}"))],
    }
}

fn entity(random: &mut Random) -> EntityType {
    let at = random.point();
    match random.below(6) {
        5 => EntityType::Solid(Box::new(Solid::new(
            at,
            random.point(),
            random.point(),
            random.point(),
        ))),
        0 => EntityType::Circle(Circle::from_center_radius(at, 5.0)),
        1 => EntityType::Point(Point::from_coords(at.x, at.y, at.z)),
        2 => EntityType::MText(Box::new(MText::with_value("text", at))),
        3 => insert(at),
        _ => EntityType::Line(Line::from_points(at, random.point())),
    }
}

fn moved(entity: &EntityType, random: &mut Random) -> EntityType {
    let mut entity = entity.clone();
    let to = random.point();
    match &mut entity {
        EntityType::Circle(circle) => circle.center = to,
        EntityType::Point(point) => point.location = to,
        EntityType::MText(text) => text.insertion_point = to,
        EntityType::Insert(insert) => insert.insert_point = to,
        EntityType::Solid(solid) => solid.first_corner = to,
        EntityType::Line(line) => line.end = to,
        _ => {}
    }
    entity
}

/// One step of up to six writes. Returns whether it changed something the
/// change list has no place for.
fn step(app: &mut OpenCADStudio, random: &mut Random, fixed: &[Handle], count: &mut usize) -> bool {
    let mut other = false;
    let mut host = HostSession::new(app, 0);
    host.begin_undo_group("Random step");
    for _ in 0..1 + random.below(6) {
        *count += 1;
        let handles: Vec<Handle> = host
            .document()
            .entities()
            .filter(|entity| {
                matches!(
                    entity,
                    EntityType::Circle(_)
                        | EntityType::Point(_)
                        | EntityType::MText(_)
                        | EntityType::Insert(_)
                        | EntityType::Solid(_)
                        | EntityType::Line(_)
                )
            })
            .map(|entity| entity.common().handle)
            .filter(|handle| !fixed.contains(handle))
            .collect();
        let path: &[&str] = [&["PLUGIN"][..], &["PLUGIN", "DEEP"], &["OTHER"]][random.below(3)];
        // Half of the records lie with one of three objects, the rest with the
        // drawing.
        let owner = match random.below(6) {
            at if at < 3 && at < handles.len() => handles[at],
            _ => Handle::NULL,
        };
        let name = format!("record{}", random.below(6));
        let entries = vec![XRecordEntry::string(
            1,
            format!("value {}", random.below(4)),
        )];
        match random.below(23) {
            0..=3 => {
                host.add_entity(entity(random));
            }
            4..=7 if !handles.is_empty() => {
                let handle = handles[random.below(handles.len())];
                let entity = moved(host.document().get_entity(handle).unwrap(), random);
                host.update_entity(entity);
            }
            8..=9 if handles.len() > 5 => {
                host.remove_entity(handles[random.below(handles.len())]);
            }
            10 if handles.len() > 8 => {
                let chosen = (0..3)
                    .map(|_| handles[random.below(handles.len())])
                    .collect();
                host.remove_entities(chosen);
            }
            11..=13 => {
                let _ = host.create_xrecord_of(owner, path, &name, entries);
            }
            14..=16 => {
                let _ = host.update_xrecord_of(owner, path, &name, entries);
            }
            17..=18 => {
                let _ = host.delete_xrecord_of(owner, path, &name);
            }
            19 if random.below(3) == 0 => {
                other |= host
                    .add_layer(ocs_plugin_api::host::LayerConfig {
                        name: format!("LAYER{count}"),
                        ..Default::default()
                    })
                    .is_some();
            }
            20 if handles.len() > 5 && random.below(2) == 0 => {
                let handle = handles[random.below(handles.len())];
                other |= host
                    .set_draw_order(&[handle], DrawOrderPlacement::Back)
                    .is_ok();
            }
            21..=22 if !handles.is_empty() => {
                let handle = handles[random.below(handles.len())];
                host.write_record(handle, own_data(random.below(4), random.below(4)));
            }
            _ => {}
        }
    }
    host.end_undo_group();
    other
}

fn entities(document: &Document) -> BTreeMap<Handle, EntityType> {
    let pair = |entity: &EntityType| (entity.common().handle, entity.clone());
    document.entities().map(pair).collect()
}

/// Everything but the entities, without the allocator, without members that no
/// longer exist and without the camera, none of which undo brings back exactly.
fn structure(document: &Document) -> Document {
    let mut document = document.clone();
    let present: BTreeSet<Handle> = document.entities().map(|e| e.common().handle).collect();
    for record in document.block_records.iter_mut() {
        record
            .entity_handles
            .retain(|handle| present.contains(handle));
    }
    let mut structure = document.snapshot_structure();
    for view in structure.vports.iter_mut() {
        view.view_target = Vector3::ZERO;
    }
    crate::app::block_editor::normalize_allocation(&mut structure, 1 << 40);
    structure
}

fn records(document: &Document) -> BTreeMap<Handle, ObjectType> {
    let mut records = BTreeMap::new();
    for (handle, object) in &document.objects {
        if matches!(object, ObjectType::XRecord(_)) {
            records.insert(*handle, object.clone());
        }
    }
    records
}

/// The object `record` lies with, null for the drawing.
fn owner(document: &Document, record: Handle) -> Option<Handle> {
    let mut at = match document.objects.get(&record)? {
        ObjectType::XRecord(record) => record.owner,
        _ => return None,
    };
    while let Some(ObjectType::Dictionary(dictionary)) = document.objects.get(&at) {
        at = dictionary.owner;
    }
    Some(at)
}

/// The structure without what the change list names or implies.
fn rest(document: &Document) -> Document {
    let mut rest = structure(document);
    let plugin = |object: &ObjectType| match object {
        ObjectType::Dictionary(dictionary) => {
            let root = document.header.named_objects_dict_handle;
            dictionary.handle != root
                && !dictionary.entries.iter().any(|(_, handle)| {
                    !matches!(
                        document.objects.get(handle),
                        Some(ObjectType::XRecord(_) | ObjectType::Dictionary(_))
                    )
                })
        }
        ObjectType::XRecord(_) => true,
        _ => false,
    };
    rest.objects.retain(|_, object| !plugin(object));
    for object in rest.objects.values_mut() {
        if let ObjectType::Dictionary(dictionary) = object {
            dictionary
                .entries
                .retain(|(name, _)| name != "PLUGIN" && name != "OTHER");
        }
    }
    for record in rest.block_records.iter_mut() {
        record.entity_handles.clear();
    }
    for application in 0..4 {
        rest.app_ids.remove(&format!("PLUGIN{application}"));
    }
    rest
}

/// Whether a draw order table names one of `handles`.
fn ordered(document: &Document, handles: &[Handle]) -> bool {
    document.objects.values().any(|object| {
        matches!(object, ObjectType::SortEntitiesTable(table)
            if handles.iter().any(|handle| table.contains(*handle)))
    })
}

/// The wires, the fills, and each block's entities in the order they are drawn. An
/// erased wire leaves a blank one in the wires.
fn drawn(app: &OpenCADStudio) -> (Vec<String>, Vec<String>, Vec<(Handle, Handle)>) {
    let scene = &app.tabs[0].scene;
    let wires = scene.entity_wires();
    // Resident wires share one buffer of points; only a wire's own count.
    let own = |wire: &crate::scene::WireModel| {
        let mut wire = wire.clone();
        let geom = std::sync::Arc::make_mut(&mut wire.geom);
        geom.points = geom.points.to_vec().into();
        geom.points_low = geom.points_low.iter().collect::<Vec<_>>().into();
        let extras = geom.extras.iter_mut();
        for corner in extras.flat_map(|extras| &mut extras.text_verts) {
            // A place in the shared glyph atlas, which other tests running at the
            // same time grow and reset.
            corner.uv = [0.0; 2];
        }
        if let Some(instance) = &mut wire.render_instance {
            // Counts the times the block's geometry was built.
            instance.source_id = 0;
        }
        format!("{wire:?}")
    };
    let blank = |wire: &&crate::scene::WireModel| {
        let geom = &wire.geom;
        geom.points.is_empty() && geom.extras.is_none() && wire.point_marker.is_none()
    };
    let shown = wires.iter().filter(|wire| !blank(wire));
    let mut wires: Vec<String> = shown.map(own).collect();
    wires.sort_unstable();
    let fills = scene.models.hatches.iter();
    let mut fills: Vec<String> = fills.map(|fill| format!("{fill:?}")).collect();
    fills.sort_unstable();
    let depths = scene.draw_depth_map();
    let mut order: Vec<(Handle, f32, Handle)> = scene
        .session
        .document
        .entities()
        .filter_map(|entity| {
            let common = entity.common();
            let depth = depths.get(&common.handle.value())?;
            Some((common.owner_handle, depth[0], common.handle))
        })
        .collect();
    order.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let order = order.into_iter().map(|(block, _, handle)| (block, handle));
    (wires, fills, order.collect())
}

/// Two sorted lists are equal, or the text around the first difference.
fn assert_same(shown: &[String], rebuilt: &[String], what: &str) {
    let mut pairs = shown.iter().zip(rebuilt);
    if let Some((a, b)) = pairs.find(|(a, b)| a != b) {
        let at = a.bytes().zip(b.bytes()).take_while(|(a, b)| a == b).count();
        let around =
            |text: &str| -> String { text.chars().skip(at.saturating_sub(80)).take(200).collect() };
        panic!("{what}\n  {}\n  {}", around(a), around(b));
    }
    assert_eq!(shown.len(), rebuilt.len(), "{what}");
}

fn changed<T: PartialEq>(
    before: &BTreeMap<Handle, T>,
    after: &BTreeMap<Handle, T>,
) -> [Vec<Handle>; 3] {
    let missing = |from: &BTreeMap<Handle, T>, other: &BTreeMap<Handle, T>| {
        let missing = from.keys().filter(|handle| !other.contains_key(handle));
        missing.copied().collect::<Vec<_>>()
    };
    let modified = |handle: &&Handle| {
        before
            .get(handle)
            .is_some_and(|b| after.get(handle) != Some(b))
    };
    [
        missing(after, before),
        after.keys().filter(modified).copied().collect(),
        missing(before, after),
    ]
}

fn app_with_block() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    assert_eq!(app.active_tab, 0);
    // One line: a rebuild spreads the depths of several anew when one goes.
    let line = Line::from_points(Vector3::ZERO, Vector3::new(4.0, 4.0, 0.0));
    app.tabs[0]
        .scene
        .define_block_raw("PLUGIN_BLOCK", Vector3::ZERO, vec![EntityType::Line(line)]);
    app
}

#[test]
fn random_plugin_steps_undo_and_redo_with_an_exact_change_list() {
    let runs = std::env::var("OCS_RANDOM_RUNS")
        .ok()
        .and_then(|runs| runs.parse().ok());
    let (mut exact, mut full, mut extra, mut writes) = (0, 0, 0, 0);
    for seed in 1..=runs.unwrap_or(4u64) {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut app = app_with_block();
        // The block is drawn the same way, and from the block cache, for as
        // long as two inserts of it stay.
        let mut fixed: Vec<Handle> = [1.0, 2.0]
            .map(|x| HostSession::new(&mut app, 0).add_entity(insert(Vector3::new(x, 0.0, 0.0))))
            .into();
        // What a plugin draws in answer to a step, outside every step.
        let mut loose = Vec::new();
        for _ in 0..12 {
            HostSession::new(&mut app, 0).add_entity(entity(&mut random));
        }
        app.tabs[0].scene.sync_camera_to_document();
        // The drawing after each step, and whether the step to it changed
        // more than entities and records.
        let mut states = vec![app.tabs[0].scene.session.document.clone()];
        let mut other = vec![false];
        let mut at = 0;
        for turn in 0..60 {
            let choice = random.below(10);
            if choice < 4 || (at == 0 && at + 1 == states.len()) {
                let depth = app.tabs[0].history.undo_stack.len();
                let more = step(&mut app, &mut random, &fixed, &mut writes);
                if app.tabs[0].history.undo_stack.len() == depth {
                    continue;
                }
                at += 1;
                states.truncate(at);
                other.truncate(at);
                states.push(app.tabs[0].scene.session.document.clone());
                other.push(more);
                continue;
            }
            if random.below(3) == 0 {
                let handle = HostSession::new(&mut app, 0).add_entity(entity(&mut random));
                fixed.push(handle);
                loose.push(handle);
            }
            if random.below(3) == 0 && !loose.is_empty() {
                let handle = loose[random.below(loose.len())];
                let mut host = HostSession::new(&mut app, 0);
                let entity = host.document().get_entity(handle).cloned().unwrap();
                assert!(host.remove_entity(handle));
                assert_eq!(host.add_entity(entity), handle);
            }
            if random.below(3) == 0 {
                let scene = &mut app.tabs[0].scene;
                scene.view_state.camera.borrow_mut().target.x += 1.0;
                scene.sync_camera_to_document();
            }
            let undo = at > 0 && (choice < 7 || at + 1 == states.len());
            let listed = !other[if undo { at } else { at + 1 }];
            let _ = drawn(&app);
            let _ = app.tabs[0].take_document_boundary(None, false);
            let before = app.tabs[0].scene.session.document.clone();
            if undo {
                app.undo_steps_reported(1, false);
                at -= 1;
            } else {
                app.redo_steps(1);
                at += 1;
            }
            let told = app.tabs[0].take_document_boundary(None, false);
            let after = app.tabs[0].scene.session.document.clone();
            let place = format!("seed {seed}, turn {turn}, undo {undo}");

            let in_steps = |document: &Document| {
                let mut document = document.clone();
                for handle in &loose {
                    document.remove_entity_arc(*handle);
                }
                document
            };
            let (undone, expected) = (in_steps(&after), in_steps(&states[at]));
            assert!(
                entities(&undone) == entities(&expected),
                "entities: {place}"
            );
            assert!(
                structure(&undone) == structure(&expected),
                "structure: {place}"
            );
            let incremental = drawn(&app);
            let [added, modified, deleted] = changed(&entities(&before), &entities(&after));
            let come_or_gone = [&added[..], &deleted].concat();
            let in_block = |document: &Document| {
                let block = document.block_records.get("PLUGIN_BLOCK").unwrap().handle;
                let mut entities = come_or_gone.iter().filter_map(|h| document.get_entity(*h));
                entities.any(|entity| entity.common().owner_handle == block)
            };
            let known = listed
                && !ordered(&before, &come_or_gone)
                && !in_block(&before)
                && !in_block(&after);
            assert!(!(known && told.full_refresh_required), "full: {place}");
            if told.full_refresh_required {
                full += 1;
            } else {
                exact += 1;
                assert_eq!((&told.added, &told.deleted), (&added, &deleted), "{place}");
                let (mut touched, of_objects): (Vec<Handle>, Vec<Handle>) =
                    changed(&records(&before), &records(&after))
                        .concat()
                        .into_iter()
                        .partition(|record| {
                            let owner = owner(&after, *record).or_else(|| owner(&before, *record));
                            owner.unwrap().is_null()
                        });
                let owners = of_objects.iter().map(|record| {
                    let owner = owner(&after, *record).or_else(|| owner(&before, *record));
                    owner.unwrap()
                });
                let expected: BTreeSet<Handle> = owners
                    .filter(|owner| after.get_entity(*owner).is_some() && !added.contains(owner))
                    .chain(modified)
                    .collect();
                let named: BTreeSet<Handle> = told.modified.iter().copied().collect();
                assert!(expected.is_subset(&named), "{place}");
                extra += named.len() - expected.len();
                touched.sort_unstable();
                let named: Vec<Handle> = told.records.iter().map(|(handle, _)| *handle).collect();
                assert_eq!(named, touched, "{place}");
                assert!(rest(&before) == rest(&after), "not in the list: {place}");
                assert!(!ordered(&before, &come_or_gone), "draw order: {place}");
                assert!(before.vports == after.vports, "view: {place}");
                let listed = |document: &Document, handle: &&Handle| {
                    let space = document.block_records.get("*Model_Space").unwrap();
                    space.entity_handles.contains(*handle)
                };
                let mut listed_before = loose.iter().filter(|handle| listed(&before, handle));
                assert!(
                    listed_before.all(|handle| listed(&after, &handle)),
                    "members: {place}"
                );
            }
            app.tabs[0].scene.rebuild_derived_caches();
            let rebuilt = drawn(&app);
            assert_same(&incremental.0, &rebuilt.0, &format!("wires: {place}"));
            assert_same(&incremental.1, &rebuilt.1, &format!("fills: {place}"));
            assert_eq!(incremental.2, rebuilt.2, "draw order: {place}");
        }
    }
    println!("{exact} exact, {full} full, {extra} named without a change, {writes} writes");
    assert!(exact > full && full > 0);
}

/// A record under a name the program reads itself can change what it draws, so
/// its step stays a full one.
#[test]
fn a_record_the_program_reads_takes_the_full_path() {
    for (namespace, full) in [("PLUGIN", false), ("ACAD_ENHANCEDBLOCK", true)] {
        let mut app = app_with_block();
        let handle = HostSession::new(&mut app, 0).add_entity(insert(Vector3::ZERO));
        let entries = vec![XRecordEntry::string(1, "value")];
        HostSession::new(&mut app, 0)
            .create_xrecord_of(handle, &[namespace], "record", entries)
            .unwrap();
        let _ = app.tabs[0].take_document_boundary(None, false);
        app.undo_steps_reported(1, false);
        let told = app.tabs[0].take_document_boundary(None, false);
        assert_eq!(told.full_refresh_required, full, "{namespace}");
        assert_eq!(told.modified.contains(&handle), !full, "{namespace}");
    }
}

/// A plugin step that writes a record and moves `handle` from model space to
/// the sheet. The plugin interface refuses such a move, so it is made in the
/// drawing itself.
fn move_to_sheet(app: &mut OpenCADStudio, handle: Handle) {
    let mut host = HostSession::new(app, 0);
    host.begin_undo_group("Move to the sheet");
    let _ = host.create_xrecord(&["PLUGIN"], "moved", vec![XRecordEntry::string(1, "yes")]);
    let document = &mut app.tabs[0].scene.session.document;
    let sheet = document.block_records.get("*Paper_Space").unwrap().handle;
    let entity = document.get_entity_mut(handle).unwrap();
    let model = std::mem::replace(&mut entity.common_mut().owner_handle, sheet);
    for record in document.block_records.iter_mut() {
        if record.handle == model {
            record.entity_handles.retain(|member| *member != handle);
        } else if record.handle == sheet {
            record.entity_handles.push(handle);
        }
    }
    app.tabs[0].scene.bump_geometry();
    HostSession::new(app, 0).end_undo_group();
}

/// Both member lists follow an entity that changes owner, so it never stands
/// in two of them.
#[test]
fn a_step_that_gives_an_entity_another_owner_takes_the_full_path() {
    let mut app = app_with_block();
    let handle = HostSession::new(&mut app, 0).add_entity(insert(Vector3::ZERO));
    move_to_sheet(&mut app, handle);
    let lists = |app: &OpenCADStudio| -> Vec<String> {
        let records = app.tabs[0].scene.session.document.block_records.iter();
        let holding = records.filter(|record| record.entity_handles.contains(&handle));
        holding.map(|record| record.name.to_string()).collect()
    };
    assert_eq!(lists(&app), ["*Paper_Space"]);
    let _ = app.tabs[0].take_document_boundary(None, false);

    app.undo_steps_reported(1, false);
    assert_eq!(lists(&app), ["*Model_Space"]);
    assert!(
        app.tabs[0]
            .take_document_boundary(None, false)
            .full_refresh_required
    );
    app.redo_steps(1);
    assert_eq!(lists(&app), ["*Paper_Space"]);
}

/// The block cache holds only blocks in use. The one insert of a block, back
/// after a redraw without it, is drawn from a rebuilt cache, not without the
/// draw order inside the block.
#[test]
fn undo_brings_back_the_last_insert_of_a_block_as_a_rebuild_draws_it() {
    let mut app = app_with_block();
    let handle = HostSession::new(&mut app, 0).add_entity(insert(Vector3::new(9.0, 9.0, 0.0)));
    let mut host = HostSession::new(&mut app, 0);
    host.begin_undo_group("Remove it");
    assert!(host.remove_entity(handle));
    host.create_xrecord(&["PLUGIN"], "removed", vec![XRecordEntry::string(1, "yes")])
        .unwrap();
    host.end_undo_group();
    app.tabs[0].scene.rebuild_derived_caches();
    let _ = drawn(&app);

    app.undo_steps_reported(1, false);
    let undone = drawn(&app);
    assert!(!undone.0.is_empty());
    app.tabs[0].scene.rebuild_derived_caches();
    assert_same(&undone.0, &drawn(&app).0, "wires");
}
