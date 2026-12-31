use super::*;
use crate::entities::transform::EntityTransform;
use document::entities::{Circle, Line};

fn circle(scene: &mut crate::scene::Scene) -> Handle {
    scene.add_entity(EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 2.0)))
}

fn rectangular(scene: &mut crate::scene::Scene) -> Handle {
    let source = circle(scene);
    let spec = AssocArraySpec::Rectangular {
            levels: 1,
            level_spacing: 1.0,
        columns: 3,
        rows: 2,
        column_spacing: 20.0,
        row_spacing: 30.0,
    };
    create_from_spec(scene, &[source], DVec3::ZERO, &spec).unwrap()
}

fn copy_by(scene: &mut crate::scene::Scene, handles: &[Handle], by: DVec3) -> Vec<Handle> {
    scene.copy_entities(handles, &EntityTransform::Translate(by))
}

fn block_members(document: &Document, block: Handle) -> Vec<Handle> {
    document
        .block_records
        .iter()
        .find(|record| record.handle == block)
        .map(|record| record.entity_handles.clone())
        .unwrap_or_default()
}

/// Where the items of the array referenced by `insert` sit in the world,
/// in thousandths.
fn world_items(document: &Document, insert: Handle) -> Vec<(i64, i64)> {
    let array = array_of_insert(document, insert).unwrap();
    let Some(EntityType::Insert(reference)) = document.get_entity(insert) else {
        panic!("array reference");
    };
    let to_world = crate::scene::render_graph::insert_transform(document, reference);
    let mut items: Vec<(i64, i64)> = block_members(document, array.array_block)
        .into_iter()
        .filter_map(|handle| match document.get_entity(handle) {
            Some(EntityType::Insert(item)) => {
                let p = to_world.apply(item.insert_point);
                Some(((p.x * 1000.0).round() as i64, (p.y * 1000.0).round() as i64))
            }
            _ => None,
        })
        .collect();
    items.sort();
    items
}

fn shifted(items: &[(i64, i64)], dx: i64, dy: i64) -> Vec<(i64, i64)> {
    let mut items: Vec<_> = items.iter().map(|(x, y)| (x + dx, y + dy)).collect();
    items.sort();
    items
}

fn assert_block_dependency_reactors(document: &Document, insert: Handle) {
    let array = array_of_insert(document, insert).unwrap();
    let action = action(document, array.action).unwrap();
    for (block, write) in [(array.array_block, true), (array.source_block, false)] {
        let dependency_handle = action
            .dependencies
            .iter()
            .find_map(|link| {
                let dep = dependency(document, link.dependency)?;
                (dep.dependent_on == block && dep.is_write_dependency == write)
                    .then_some(link.dependency)
            })
            .expect("block dependency");
        assert!(document.object_reactors(block).contains(&dependency_handle));
    }
}

#[test]
fn a_copied_array_is_an_array_of_its_own() {
    let mut scene = crate::scene::Scene::new();
    let insert = rectangular(&mut scene);
    let before = world_items(&scene.session.document, insert);
    let copy = copy_by(&mut scene, &[insert], DVec3::new(200.0, 0.0, 0.0))[0];

    let document = &scene.session.document;
    let original = array_of_insert(document, insert).unwrap();
    let copied = array_of_insert(document, copy).expect("the copy is an array");
    assert_ne!(copied.action, original.action);
    assert_ne!(copied.body, original.body);
    assert_ne!(copied.array_block, original.array_block);
    assert_ne!(copied.source_block, original.source_block);
    assert_eq!(world_items(document, copy), shifted(&before, 200_000, 0));
    assert_eq!(world_items(document, insert), before);
    assert_block_dependency_reactors(document, copy);
    let Some(EntityType::Insert(reference)) = document.get_entity(copy) else {
        panic!("copy reference");
    };
    assert!(!reference.common.reactors.is_empty());
    assert!(reference.common.reactors.iter().all(|reactor| {
        dependency(document, *reactor).is_some_and(|dependency| dependency.dependent_on == copy)
    }));
    let indexes: Vec<i32> = [original.action, copied.action]
        .iter()
        .map(|handle| action(document, *handle).unwrap().action_index)
        .collect();
    assert_ne!(indexes[0], indexes[1]);
}

/// An array of block references that carry attributes (a labelled
/// part, say) is copied as an array of its own too, its attributes
/// owned by the copied references.
#[test]
fn a_copied_array_of_attributed_blocks_is_an_array_of_its_own() {
    use document::entities::{AttributeEntity, Insert};
    use document::types::Vector3;
    let mut scene = crate::scene::Scene::new();
    scene.define_block_raw(
        "PART",
        Vector3::ZERO,
        vec![EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 2.0))],
    );
    let source = scene.add_entity(EntityType::Insert(Box::new(Insert::new("PART", Vector3::ZERO))));
    for (tag, value) in [("NO", "1"), ("TYPE", "A")] {
        let mut att = AttributeEntity::new(tag.into(), value.into());
        att.common.handle = scene.session.document.allocate_handle();
        att.common.owner_handle = source;
        let Some(EntityType::Insert(insert)) = scene.session.document.get_entity_mut(source) else {
            unreachable!();
        };
        insert.attributes.push(att);
    }
    let spec = AssocArraySpec::Rectangular {
            levels: 1,
            level_spacing: 1.0,
        columns: 3,
        rows: 2,
        column_spacing: 20.0,
        row_spacing: 30.0,
    };
    let insert = create_from_spec(&mut scene, &[source], DVec3::ZERO, &spec).unwrap();
    let before = world_items(&scene.session.document, insert);
    let copy = copy_by(&mut scene, &[insert], DVec3::new(200.0, 0.0, 0.0))[0];

    let document = &scene.session.document;
    let original = array_of_insert(document, insert).unwrap();
    let copied = array_of_insert(document, copy).expect("the copy is an array");
    assert_ne!(copied.action, original.action);
    assert_ne!(copied.source_block, original.source_block);
    assert_eq!(world_items(document, copy), shifted(&before, 200_000, 0));
    let attributes = |block: Handle| -> Vec<(Handle, Handle, Handle, String)> {
        block_members(document, block)
            .into_iter()
            .filter_map(|member| match document.get_entity(member) {
                Some(EntityType::Insert(reference)) => Some(
                    reference
                        .attributes
                        .iter()
                        .map(|a| {
                            (
                                member,
                                a.common.handle,
                                a.common.owner_handle,
                                a.value.clone(),
                            )
                        })
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .flatten()
            .collect()
    };
    let (old, new) = (
        attributes(original.source_block),
        attributes(copied.source_block),
    );
    assert_eq!(new.len(), 2, "both attributes travel: {new:?}");
    assert_eq!(
        new.iter().map(|a| a.3.as_str()).collect::<Vec<_>>(),
        old.iter().map(|a| a.3.as_str()).collect::<Vec<_>>()
    );
    for (member, handle, owner, _) in &new {
        assert_eq!(owner, member, "owned by the copied reference");
        assert!(old.iter().all(|a| a.1 != *handle), "a handle of its own");
    }
}

#[test]
fn editing_either_array_leaves_the_other_alone() {
    let mut scene = crate::scene::Scene::new();
    let insert = rectangular(&mut scene);
    let copy = copy_by(&mut scene, &[insert], DVec3::new(200.0, 0.0, 0.0))[0];
    let original_items = world_items(&scene.session.document, insert);
    let copied = array_of_insert(&scene.session.document, copy).unwrap();
    update(&mut scene, &copied, &[("Items", 5.0)]).unwrap();
    assert_eq!(world_items(&scene.session.document, copy).len(), 10);
    assert_eq!(world_items(&scene.session.document, insert), original_items);

    let copied_items = world_items(&scene.session.document, copy);
    let original = array_of_insert(&scene.session.document, insert).unwrap();
    update(&mut scene, &original, &[("Rows", 3.0)]).unwrap();
    assert_eq!(world_items(&scene.session.document, insert).len(), 9);
    assert_eq!(world_items(&scene.session.document, copy), copied_items);
}

#[test]
fn single_item_edits_last_through_count_changes_and_reset() {
    let mut scene = crate::scene::Scene::new();
    let insert = rectangular(&mut scene);
    let array = array_of_insert(&scene.session.document, insert).unwrap();
    assert_eq!(world_items(&scene.session.document, insert).len(), 6);
    let corner = nearest_item(&scene.session.document, &array, DVec3::ZERO).unwrap();
    let next = nearest_item(&scene.session.document, &array, DVec3::new(20.0, 0.0, 0.0)).unwrap();
    edit_item(&mut scene, &array, corner, ItemEdit::Erase).unwrap();
    edit_item(
        &mut scene,
        &array,
        next,
        ItemEdit::Move(DVec3::new(0.0, 5.0, 0.0)),
    )
    .unwrap();
    let edited = world_items(&scene.session.document, insert);
    assert_eq!(edited.len(), 5);
    assert!(!edited.contains(&(0, 0)) && edited.contains(&(20_000, 5_000)));
    // The edits are stored with the array, so they come back from DWG.
    let bytes = document::DwgWriter::write_to_vec(&scene.session.document).unwrap();
    let mut reopened = crate::scene::Scene::new();
    reopened.session.document = document::DwgReader::from_stream(std::io::Cursor::new(bytes))
        .read()
        .unwrap();
    let again = array_of_insert(&reopened.session.document, insert).unwrap();
    update(&mut reopened, &again, &[]).unwrap();
    assert_eq!(world_items(&reopened.session.document, insert), edited);
    // A new column keeps both edits.
    update(&mut scene, &array, &[("Items", 4.0)]).unwrap();
    let wider = world_items(&scene.session.document, insert);
    assert_eq!(wider.len(), 7);
    assert!(!wider.contains(&(0, 0)) && wider.contains(&(20_000, 5_000)));
    reset_items(&mut scene, &array).unwrap();
    let reset = world_items(&scene.session.document, insert);
    assert_eq!(reset.len(), 8);
    assert!(reset.contains(&(0, 0)) && reset.contains(&(20_000, 0)));
}

/// The items are listed column by column, each row of it and each level
/// of that; polar arrays go item by item (#6467).
#[test]
fn array_items_are_listed_column_by_column() {
    let mut params = rectangular_params(2, 2, 10.0, 10.0);
    assert!(set_param_value(&mut params, "Levels", 2.0));
    assert!(set_param_value(&mut params, "LevelSpacing", 5.0));
    let order = |items: Vec<[i32; 3]>| {
        assert_eq!(items.len(), 8);
        assert!(items.windows(2).all(|pair| pair[0] < pair[1]), "{items:?}");
    };
    let rectangular = rectangular_items(&params, DVec3::X, DVec3::Z);
    order(rectangular.iter().map(|(location, _)| *location).collect());
    assert_eq!(rectangular[1].1, DVec3::new(0.0, 0.0, 5.0));
    order(polar_items(&params, DVec3::ZERO, DVec3::Z).into_iter().map(|item| item.0).collect());
    let path = EntityType::Line(document::entities::Line::from_points(
        document::types::Vector3::ZERO,
        document::types::Vector3::new(100.0, 0.0, 0.0),
    ));
    order(path_items(&params, &path).into_iter().map(|item| item.0).collect());
}

/// The items the array names as replaced, each with the lists that hold it.
fn listed(document: &Document, array: &AssocArray) -> Vec<([i32; 3], Handle)> {
    let items = &super::body(document, array.body).unwrap().items;
    let named: Vec<_> =
        items.iter().filter(|item| item.flags & ITEM_LISTED != 0).map(|item| (item.location, item.second_handle.unwrap())).collect();
    for list in named.iter().map(|(_, list)| *list) {
        let Some(ObjectType::Associative(object)) = document.objects.get(&list) else { panic!("no list") };
        let AssociativeData::ArrayModifyActionBody(modify) = &object.data else { panic!("another record") };
        let expected: Vec<[i32; 3]> = named.iter().filter(|(_, known)| *known == list).map(|(at, _)| *at).collect();
        assert_eq!(modify.item_locations, expected);
        let own: Vec<_> = items.iter().filter(|item| item.second_handle == Some(list)).cloned().collect();
        assert_eq!(modify.body.items, own);
        assert!(own.iter().all(|item| document.get_entity(item.first_handle.unwrap()).is_some()));
    }
    named
}

/// REPlace writes the action AutoCAD's Reset needs, linked as in
/// AutoCAD's own file: the network owns it, it writes the array's block
/// and reads the one shown, and the dependencies on one block are chained.
/// It follows the counts, a copy has its own, and Reset takes it out
/// (#6467).
#[test]
fn replaced_items_are_listed_as_autocad_lists_them() {
    let mut scene = crate::scene::Scene::new();
    let insert = rectangular(&mut scene);
    let array = array_of_insert(&scene.session.document, insert).unwrap();
    let place = |scene: &crate::scene::Scene, x: f64| {
        nearest_item(&scene.session.document, &array, DVec3::new(x, 0.0, 0.0)).unwrap()
    };
    let (first, second) = (place(&scene, 0.0), place(&scene, 20.0));
    let other = circle(&mut scene);
    let base = DVec3::new(3.0, 4.0, 0.0);
    replace_items(&mut scene, &array, &[other], base, &[first, second]).unwrap();

    let check = |document: &Document, array: &AssocArray, count: usize| {
        let named = listed(document, array);
        assert_eq!(named.len(), count);
        let list = named[0].1;
        let (handle, _, action) = replacements(document).find(|(_, known, _)| *known == list).expect("its action");
        assert!(!orphaned_array_action(document, handle));
        let Some(ObjectType::Associative(object)) = document.objects.get(&action.owning_network) else { panic!() };
        let AssociativeData::Network(network) = &object.data else { panic!() };
        assert!(network.actions.iter().any(|link| link.is_owned && link.dependency == handle));
        let links: Vec<_> = dependencies(document, action).collect();
        assert_eq!(links.len(), 2);
        let (writes, reads) = (links[0].1, links[1].1);
        assert!(writes.is_read_dependency && writes.is_write_dependency && writes.dependent_on == array.array_block);
        assert!(reads.is_read_dependency && !reads.is_write_dependency && reads.dependent_on != array.source_block);
        let previous = dependency(document, writes.read_dependency).expect("the array's own dependency");
        assert_eq!((previous.dependent_on, previous.node), (array.array_block, links[0].0));
        for (link, on) in &links {
            assert!(document.object_reactors(on.dependent_on).contains(link));
        }
        let Some(ObjectType::Associative(object)) = document.objects.get(&action.owned_parameters[0]) else { panic!() };
        let AssociativeData::VertexActionParam(point) = &object.data else { panic!() };
        assert_eq!((point.point.x, point.point.y), (base.x, base.y));
        list
    };
    let list = check(&scene.session.document, &array, 2);

    // Saving rebuilds the networks around the actions.
    scene.sync_native_parametric_graph();
    assert_eq!(check(&scene.session.document, &array, 2), list);
    for dxf in [false, true] {
        let saved = &scene.session.document;
        let read = if dxf {
            let bytes = document::DxfWriter::new(saved).write_to_vec().unwrap();
            document::DxfReader::from_reader(std::io::Cursor::new(bytes)).unwrap().read().unwrap()
        } else {
            let bytes = document::DwgWriter::write_to_vec(saved).unwrap();
            document::DwgReader::from_stream(std::io::Cursor::new(bytes)).read().unwrap()
        };
        check(&read, &array_of_insert(&read, insert).unwrap(), 2);
    }

    update(&mut scene, &array, &[("Items", 5.0)]).unwrap();
    assert_eq!(check(&scene.session.document, &array, 2), list);
    let copy = copy_by(&mut scene, &[insert], DVec3::new(200.0, 0.0, 0.0))[0];
    let copied = array_of_insert(&scene.session.document, copy).unwrap();
    assert_ne!(check(&scene.session.document, &copied, 2), list);
    assert_eq!(check(&scene.session.document, &array, 2), list);

    // Replaced again by something else, an item leaves its list.
    replace_items(&mut scene, &array, &[other], base, &[second]).unwrap();
    let named = listed(&scene.session.document, &array);
    assert!(named.len() == 2 && named[0].1 != named[1].1);
    reset_items(&mut scene, &array).unwrap();
    assert!(listed(&scene.session.document, &array).is_empty());
    assert_eq!(replacements(&scene.session.document).count(), 1, "the copy's");
    check(&scene.session.document, &copied, 2);
    let own = dependency(&scene.session.document, action(&scene.session.document, array.action).unwrap().dependencies[0].dependency);
    assert!(own.unwrap().node.is_null());
}

/// A mark without its list, as an older build left it, gets a new list as
/// soon as the array is edited.
#[test]
fn a_lost_list_of_replaced_items_is_made_again() {
    let mut scene = crate::scene::Scene::new();
    let insert = rectangular(&mut scene);
    let array = array_of_insert(&scene.session.document, insert).unwrap();
    let place = nearest_item(&scene.session.document, &array, DVec3::ZERO).unwrap();
    let other = circle(&mut scene);
    replace_items(&mut scene, &array, &[other], DVec3::ZERO, &[place]).unwrap();
    let (owner, list, _) = replacements(&scene.session.document).next().unwrap();
    let network = action(&scene.session.document, array.action).unwrap().owning_network;
    remove_replacement(&mut scene.session.document, network, owner);
    update(&mut scene, &array, &[("Items", 5.0)]).unwrap();
    let named = listed(&scene.session.document, &array);
    assert!(named.len() == 1 && named[0].0 == place && named[0].1 != list);
}

#[test]
fn a_copied_array_has_its_own_source_objects() {
    let mut scene = crate::scene::Scene::new();
    let insert = rectangular(&mut scene);
    let copy = copy_by(&mut scene, &[insert], DVec3::new(200.0, 0.0, 0.0))[0];
    let original = array_of_insert(&scene.session.document, insert).unwrap();
    let copied = array_of_insert(&scene.session.document, copy).unwrap();
    let ours = block_members(&scene.session.document, copied.source_block);
    let theirs = block_members(&scene.session.document, original.source_block);
    assert_eq!(ours.len(), 1);
    assert!(ours.iter().all(|handle| !theirs.contains(handle)));
    let Some(EntityType::Circle(mut member)) = scene.session.document.get_entity(ours[0]).cloned()
    else {
        panic!("copied source circle");
    };
    member.radius = 7.0;
    scene.update_entity(EntityType::Circle(member));
    let Some(EntityType::Circle(source)) = scene.session.document.get_entity(theirs[0]) else {
        panic!("original source circle");
    };
    assert_eq!(source.radius, 2.0);
}

#[test]
fn a_copied_polar_array_keeps_its_items_and_parameters() {
    let mut scene = crate::scene::Scene::new();
    let source = scene.add_entity(EntityType::Circle(Circle::from_coords(50.0, 0.0, 0.0, 2.0)));
    let spec = AssocArraySpec::Polar {
        center: DVec3::ZERO,
        items: 6,
        fill_angle: std::f64::consts::TAU,
    };
    let insert = create_from_spec(&mut scene, &[source], DVec3::ZERO, &spec).unwrap();
    let before = world_items(&scene.session.document, insert);
    let copy = copy_by(&mut scene, &[insert], DVec3::new(0.0, 300.0, 0.0))[0];
    assert_eq!(
        world_items(&scene.session.document, copy),
        shifted(&before, 0, 300_000)
    );
    let copied = array_of_insert(&scene.session.document, copy).unwrap();
    assert_eq!(copied.kind, ArrayKind::Polar);
    update(&mut scene, &copied, &[("Items", 8.0)]).unwrap();
    assert_eq!(world_items(&scene.session.document, copy).len(), 8);
    assert_eq!(world_items(&scene.session.document, insert), before);
}

#[test]
fn a_path_array_copied_with_its_path_follows_the_copied_path() {
    let mut scene = crate::scene::Scene::new();
    let source = circle(&mut scene);
    let path = scene.add_entity(EntityType::Line(Line::from_coords(
        0.0, 0.0, 0.0, 100.0, 0.0, 0.0,
    )));
    let spec = AssocArraySpec::Path {
        path,
        items: 5,
        spacing: 25.0,
        divide: false,
        reversed: false,
    };
    let insert = create_from_spec(&mut scene, &[source], DVec3::ZERO, &spec).unwrap();
    let before = world_items(&scene.session.document, insert);
    let copies = copy_by(&mut scene, &[path, insert], DVec3::new(0.0, 50.0, 0.0));
    let copy = copies
        .iter()
        .copied()
        .find(|handle| array_of_insert(&scene.session.document, *handle).is_some())
        .expect("the copy is an array");
    let copied_path = copies.iter().copied().find(|h| *h != copy).unwrap();
    let copied = array_of_insert(&scene.session.document, copy).unwrap();
    assert_eq!(
        path_entity(&scene.session.document, &copied).map(|(handle, _)| handle),
        Some(copied_path)
    );
    assert_eq!(
        world_items(&scene.session.document, copy),
        shifted(&before, 0, 50_000)
    );
    // Placed again, the copy stays on its own path.
    update(&mut scene, &copied, &[]).unwrap();
    assert_eq!(
        world_items(&scene.session.document, copy),
        shifted(&before, 0, 50_000)
    );
    assert_eq!(world_items(&scene.session.document, insert), before);
}

#[test]
fn a_path_array_copied_without_its_path_keeps_the_path_as_a_stored_curve() {
    let mut scene = crate::scene::Scene::new();
    let source = circle(&mut scene);
    let path = scene.add_entity(EntityType::Line(Line::from_coords(
        0.0, 0.0, 0.0, 100.0, 0.0, 0.0,
    )));
    let spec = AssocArraySpec::Path {
        path,
        items: 5,
        spacing: 25.0,
        divide: false,
        reversed: false,
    };
    let insert = create_from_spec(&mut scene, &[source], DVec3::ZERO, &spec).unwrap();
    let before = world_items(&scene.session.document, insert);
    let path_reactors = scene
        .session.document
        .get_entity(path)
        .unwrap()
        .common()
        .reactors
        .clone();
    let copy = copy_by(&mut scene, &[insert], DVec3::new(0.0, 50.0, 0.0))[0];

    let document = &scene.session.document;
    let copied = array_of_insert(document, copy).expect("the copy is an array");
    assert_eq!(world_items(document, copy), shifted(&before, 0, 50_000));
    // No dependency of the copy watches the original path.
    let copied_action = action(document, copied.action).unwrap();
    assert!(copied_action.dependencies.iter().all(|link| {
        dependency(document, link.dependency)
            .is_some_and(|dependency| dependency.dependent_on != path)
    }));
    assert_eq!(
        document.get_entity(path).unwrap().common().reactors,
        path_reactors
    );
    assert!(path_entity(document, &copied).is_none());
    // Its RowProfile keeps the path's curve in the body's frame.
    let profile = copied_action
        .owned_parameters
        .iter()
        .find_map(|handle| match document.objects.get(handle) {
            Some(ObjectType::Associative(object)) => match &object.data {
                AssociativeData::EdgeActionParam(edge) => Some(edge.clone()),
                _ => None,
            },
            _ => None,
        })
        .expect("row profile");
    assert!(profile.single_dependency.dependency.is_null());
    let points: Vec<(i64, i64)> = profile
        .curve
        .iter()
        .filter_map(|value| match value {
            document::objects::AssocCurveValue::Point(p) => {
                Some(((p.x * 1000.0).round() as i64, (p.y * 1000.0).round() as i64))
            }
            _ => None,
        })
        .collect();
    assert_eq!(points, vec![(0, 0), (100_000, 0)]);
    // The original still follows its path.
    let original = array_of_insert(document, insert).unwrap();
    assert_eq!(
        path_entity(document, &original).map(|(handle, _)| handle),
        Some(path)
    );
}

#[test]
fn copying_an_array_keeps_undo_on_a_full_snapshot() {
    let mut scene = crate::scene::Scene::new();
    let insert = rectangular(&mut scene);
    scene.begin_undo_recording();
    copy_by(&mut scene, &[insert], DVec3::new(200.0, 0.0, 0.0));
    assert!(scene.session.take_undo_recording().unwrap().is_poisoned());
}
