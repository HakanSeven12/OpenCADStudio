use super::*;
use crate::entities::transform::EntityTransform;
use document::objects::{
    Dictionary, ObjectType, ProxyObjectReference, ProxyReferenceKind, XRecord, XRecordValue,
};
use glam::DVec3;

/// Line with an extension-dictionary tree:
/// root { SUB -> sub { DEEP -> deep }, REC -> rec("CLONE_ME") };
/// root owner and reactors both name the source entity.
#[allow(clippy::type_complexity)]
fn scene_with_xdict_tree() -> (
    Scene,
    document::Handle,
    document::Handle,
    document::Handle,
    document::Handle,
    document::Handle,
) {
    let mut scene = Scene::new();
    let root_h = scene.session.document.allocate_handle();
    let sub_h = scene.session.document.allocate_handle();
    let deep_h = scene.session.document.allocate_handle();
    let rec_h = scene.session.document.allocate_handle();

    let mut deep = XRecord::named("DEEP");
    deep.handle = deep_h;
    deep.owner = sub_h;
    deep.add_string(1, "DEEP_VALUE");
    let mut sub = Dictionary::new();
    sub.handle = sub_h;
    sub.owner = root_h;
    sub.add_entry("DEEP", deep_h);
    let mut rec = XRecord::named("REC");
    rec.handle = rec_h;
    rec.owner = root_h;
    rec.add_string(1, "CLONE_ME");
    let mut root = Dictionary::new();
    root.handle = root_h;
    root.add_entry("SUB", sub_h);
    root.add_entry("REC", rec_h);

    scene
        .session.document
        .objects
        .insert(root_h, ObjectType::Dictionary(root));
    scene
        .session.document
        .objects
        .insert(sub_h, ObjectType::Dictionary(sub));
    scene
        .session.document
        .objects
        .insert(deep_h, ObjectType::XRecord(deep));
    scene
        .session.document
        .objects
        .insert(rec_h, ObjectType::XRecord(rec));

    let mut line = document::entities::Line::new();
    line.common.xdictionary_handle = Some(root_h);
    let src = scene
        .session.document
        .add_entity(document::EntityType::Line(line))
        .expect("add source entity");
    if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&root_h) {
        d.owner = src;
        d.reactors.push(src);
    }
    (scene, src, root_h, sub_h, deep_h, rec_h)
}

/// Every object reachable from `root` through dictionary entries and
/// xdictionary links (cycle-safe).
fn tree_handles(doc: &document::Document, root: document::Handle) -> Vec<document::Handle> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    let mut seen = std::collections::BTreeSet::new();
    while let Some(h) = stack.pop() {
        if !seen.insert(h) {
            continue;
        }
        out.push(h);
        match doc.objects.get(&h) {
            Some(ObjectType::Dictionary(d)) => {
                for (_, c) in &d.entries {
                    stack.push(*c);
                }
                if let Some(xd) = d.xdictionary_handle {
                    stack.push(xd);
                }
            }
            Some(ObjectType::XRecord(x)) => {
                if let Some(xd) = x.xdictionary_handle {
                    stack.push(xd);
                }
            }
            _ => {}
        }
    }
    out.sort_unstable();
    out
}

/// Byte-for-byte image of a tree for source-unchanged assertions.
fn tree_image(
    doc: &document::Document,
    root: document::Handle,
) -> Vec<(document::Handle, ObjectType)> {
    tree_handles(doc, root)
        .into_iter()
        .map(|h| (h, doc.objects.get(&h).expect("tree object").clone()))
        .collect()
}

#[test]
fn copy_deep_clones_extension_dictionary_tree() {
    let (mut scene, src, root, _sub, _deep, rec) = scene_with_xdict_tree();
    let before = tree_image(&scene.session.document, root);

    let copies = scene.copy_entities(&[src], &EntityTransform::Translate(DVec3::ZERO));
    assert_eq!(copies.len(), 1);
    let copy = copies[0];
    assert!(!copy.is_null() && copy != src);

    let copy_root = scene
        .session.document
        .get_entity(copy)
        .expect("copy entity")
        .common()
        .xdictionary_handle
        .expect("copy must own a deep-cloned extension dictionary");
    assert_ne!(copy_root, root, "copy must not claim the source's root");

    // Structure mirrors the source shape on fresh handles.
    let copy_tree = tree_handles(&scene.session.document, copy_root);
    assert_eq!(
        copy_tree.len(),
        4,
        "cloned tree must mirror the source: {copy_tree:?}"
    );
    for h in &copy_tree {
        assert!(
            !tree_handles(&scene.session.document, root).contains(h),
            "clone must not reuse source handles"
        );
    }

    // Root wiring: owner and reactor rewritten to the copy.
    let ObjectType::Dictionary(copy_root_obj) = scene
        .session.document
        .objects
        .get(&copy_root)
        .expect("copy root object")
    else {
        panic!("copy root must be a dictionary");
    };
    assert_eq!(
        copy_root_obj.owner, copy,
        "cloned root must be owned by the copy"
    );
    assert_eq!(
        copy_root_obj.reactors,
        vec![copy],
        "reactor naming the source must be rewritten to the copy"
    );

    // Children resolve by key with preserved content.
    let sub_h = copy_root_obj.get("SUB").expect("SUB entry on copy");
    let copy_rec = copy_root_obj.get("REC").expect("REC entry on copy");
    let ObjectType::Dictionary(sub_obj) =
        scene.session.document.objects.get(&sub_h).expect("copy sub object")
    else {
        panic!("copy SUB must be a dictionary");
    };
    assert_eq!(
        sub_obj.owner, copy_root,
        "nested owner must point at the cloned parent"
    );
    let deep_h = sub_obj.get("DEEP").expect("DEEP entry on copy");
    let ObjectType::XRecord(deep_obj) = scene
        .session.document
        .objects
        .get(&deep_h)
        .expect("copy deep object")
    else {
        panic!("copy DEEP must be an XRecord");
    };
    assert_eq!(deep_obj.name, "DEEP");
    let ObjectType::XRecord(copy_rec_obj) = scene
        .session.document
        .objects
        .get(&copy_rec)
        .expect("copy REC object")
    else {
        panic!("copy REC must be an XRecord");
    };
    assert_eq!(copy_rec_obj.name, "REC");
    assert!(
        copy_rec_obj
            .entries
            .iter()
            .any(|e| matches!(&e.value, XRecordValue::String(s) if s == "CLONE_ME")),
        "cloned XRecord must carry the string content"
    );

    // Mutation independence: edit the copy, source stays untouched.
    if let Some(ObjectType::XRecord(x)) = scene.session.document.objects.get_mut(&copy_rec) {
        if let Some(e) = x
            .entries
            .iter_mut()
            .find(|e| matches!(&e.value, XRecordValue::String(s) if s == "CLONE_ME"))
        {
            e.value = XRecordValue::String("MUTATED".into());
        }
    }
    let ObjectType::XRecord(src_rec_obj) =
        scene.session.document.objects.get(&rec).expect("source REC object")
    else {
        panic!("source REC must be an XRecord");
    };
    assert!(
        src_rec_obj
            .entries
            .iter()
            .any(|e| matches!(&e.value, XRecordValue::String(s) if s == "CLONE_ME")),
        "source XRecord must be unaffected by edits on the copy"
    );

    // Source tree byte-for-byte unchanged.
    let after = tree_image(&scene.session.document, root);
    assert_eq!(
        before, after,
        "source extension-dictionary tree must be byte-for-byte unchanged"
    );
}

#[test]
fn copy_without_xdict_adds_no_objects_and_keeps_delta_undo() {
    let mut scene = Scene::new();
    let line = document::entities::Line::new();
    let src = scene
        .session.document
        .add_entity(document::EntityType::Line(line))
        .expect("add source entity");
    let objects_before = scene.session.document.objects.len();

    scene.begin_undo_recording();
    let copies = scene.copy_entities(&[src], &EntityTransform::Translate(DVec3::ZERO));
    let objects_after = scene.session.document.objects.len();

    assert_eq!(copies.len(), 1);
    assert_ne!(copies[0], src);
    assert_eq!(
        objects_before, objects_after,
        "xdict-free copy must add no document.objects entries"
    );
    let recording = scene.session.take_undo_recording().expect("recording open");
    assert!(
        !recording.poisoned,
        "xdict-free copy must stay on the delta-undo path"
    );
}

#[test]
fn copy_with_dangling_xdict_root_leaves_copy_without_one() {
    let mut scene = Scene::new();
    let missing = scene.session.document.allocate_handle();
    let mut line = document::entities::Line::new();
    line.common.xdictionary_handle = Some(missing);
    let src = scene
        .session.document
        .add_entity(document::EntityType::Line(line))
        .expect("add source entity");
    let objects_before = scene.session.document.objects.len();

    let copies = scene.copy_entities(&[src], &EntityTransform::Translate(DVec3::ZERO));

    let copy_root = scene
        .session.document
        .get_entity(copies[0])
        .expect("copy entity")
        .common()
        .xdictionary_handle;
    assert!(
        copy_root.is_none(),
        "dangling root must leave the copy without an extension dictionary, never shared"
    );
    assert_eq!(
        objects_before,
        scene.session.document.objects.len(),
        "dangling root must not invent objects"
    );
}

#[test]
fn copy_cloned_xdict_cycle_terminates_and_remaps() {
    let (mut scene, src, root, ..) = scene_with_xdict_tree();
    if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&root) {
        d.add_entry("BACK", root);
    }

    let copies = scene.copy_entities(&[src], &EntityTransform::Translate(DVec3::ZERO));
    let copy_root = scene
        .session.document
        .get_entity(copies[0])
        .expect("copy entity")
        .common()
        .xdictionary_handle
        .expect("copy dictionary");
    let ObjectType::Dictionary(d) = scene.session.document.objects.get(&copy_root).expect("dict")
    else {
        panic!("dictionary");
    };
    assert_eq!(
        d.get("BACK"),
        Some(copy_root),
        "cyclic entry must be remapped to the cloned root, consistently"
    );
    assert_eq!(
        tree_handles(&scene.session.document, copy_root).len(),
        4,
        "cycle must not duplicate the tree"
    );
}

#[test]
fn copy_keeps_references_outside_the_cloned_tree() {
    let (mut scene, src, root, ..) = scene_with_xdict_tree();
    let (_, rec) = {
        let ObjectType::Dictionary(d) = scene.session.document.objects.get(&root).expect("root") else {
            panic!("root must be a dictionary");
        };
        ((), d.get("REC").expect("REC entry"))
    };
    // An entity recorded inside the tree (e.g. a field pointing back at a
    // drawing entity) stays pointed at the original; entities are never
    // part of the object-tree clone.
    let mut other_line = document::entities::Line::new();
    other_line.common.handle = Handle::NULL;
    let other = scene
        .session.document
        .add_entity(document::EntityType::Line(other_line))
        .expect("other entity");
    // An object outside the reachable closure, referenced only through
    // the XRecord handle stream, likewise stays pointed at the original.
    let outside_h = scene.session.document.allocate_handle();
    let mut outside = Dictionary::new();
    outside.handle = outside_h;
    scene
        .session.document
        .objects
        .insert(outside_h, ObjectType::Dictionary(outside));
    if let Some(ObjectType::XRecord(x)) = scene.session.document.objects.get_mut(&rec) {
        x.add_handle(340, other);
        x.object_references.push(ProxyObjectReference {
            handle: outside_h,
            kind: ProxyReferenceKind::SoftPointer,
        });
    }

    let copies = scene.copy_entities(&[src], &EntityTransform::Translate(DVec3::ZERO));
    let copy_root = scene
        .session.document
        .get_entity(copies[0])
        .expect("copy entity")
        .common()
        .xdictionary_handle
        .expect("copy dictionary");
    let ObjectType::Dictionary(d) = scene.session.document.objects.get(&copy_root).expect("dict")
    else {
        panic!("dictionary");
    };
    let copy_rec = d.get("REC").expect("REC entry on copy");
    let ObjectType::XRecord(copy_rec_obj) =
        scene.session.document.objects.get(&copy_rec).expect("copy REC")
    else {
        panic!("copy REC must be an XRecord");
    };
    assert!(
        copy_rec_obj
            .entries
            .iter()
            .any(|e| matches!(&e.value, XRecordValue::Handle(h) if *h == other)),
        "entity references leaving the object tree must stay pointed at the original"
    );
    assert!(
        copy_rec_obj
            .object_references
            .iter()
            .any(|r| r.handle == outside_h),
        "handle-stream references leaving the source tree must stay pointed at the original"
    );
}

#[test]
fn each_copy_gets_its_own_disjoint_tree() {
    let (mut scene, src, root, ..) = scene_with_xdict_tree();
    let source_tree = tree_handles(&scene.session.document, root);
    let mut all_trees = vec![source_tree];

    for _ in 0..3 {
        let copies = scene.copy_entities(&[src], &EntityTransform::Translate(DVec3::ZERO));
        let copy_root = scene
            .session.document
            .get_entity(copies[0])
            .expect("copy entity")
            .common()
            .xdictionary_handle
            .expect("each copy must own a dictionary");
        all_trees.push(tree_handles(&scene.session.document, copy_root));
    }

    for (i, a) in all_trees.iter().enumerate() {
        for (j, b) in all_trees.iter().enumerate() {
            if i == j {
                continue;
            }
            let overlap = a.iter().any(|h| b.contains(h));
            assert!(!overlap, "tree {i} and tree {j} must be disjoint");
        }
    }
}

/// A line whose extension dictionary is a fresh single-root dictionary
/// owned by (and reactor-linked to) that line.
fn add_line_with_root(scene: &mut Scene) -> (document::Handle, document::Handle) {
    let root_h = scene.session.document.allocate_handle();
    let mut root = Dictionary::new();
    root.handle = root_h;
    scene
        .session.document
        .objects
        .insert(root_h, ObjectType::Dictionary(root));
    let mut line = document::entities::Line::new();
    line.common.xdictionary_handle = Some(root_h);
    let src = scene
        .session.document
        .add_entity(document::EntityType::Line(line))
        .expect("add line");
    if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&root_h) {
        d.owner = src;
        d.reactors.push(src);
    }
    (src, root_h)
}

fn xdict_root_of(scene: &Scene, entity: document::Handle) -> document::Handle {
    scene
        .session.document
        .get_entity(entity)
        .expect("entity")
        .common()
        .xdictionary_handle
        .expect("entity must own an extension dictionary")
}

#[test]
fn copy_entities_remaps_cross_tree_refs_between_copied_owners() {
    let mut scene = Scene::new();
    let (a, a_root) = add_line_with_root(&mut scene);
    let (b, b_root) = add_line_with_root(&mut scene);
    if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&a_root) {
        d.add_entry("XREF", b_root);
    }

    let copies = scene.copy_entities(&[a, b], &EntityTransform::Translate(DVec3::ZERO));
    assert_eq!(copies.len(), 2);
    let (a_copy, b_copy) = (copies[0], copies[1]);
    let a_copy_root = xdict_root_of(&scene, a_copy);
    let b_copy_root = xdict_root_of(&scene, b_copy);
    assert_ne!(a_copy_root, a_root);
    assert_ne!(b_copy_root, b_root);

    let Some(ObjectType::Dictionary(a_copy_d)) = scene.session.document.objects.get(&a_copy_root)
    else {
        panic!("copied root must be a dictionary");
    };
    let xref = a_copy_d
        .get("XREF")
        .expect("cross-tree entry must survive on the copy");
    assert_eq!(
        xref, b_copy_root,
        "a cross-owner ref inside the copy set must land on the sibling's clone"
    );
    assert_ne!(
        xref, b_root,
        "a cross-owner ref must never stay pointed at the source sibling"
    );
}

#[test]
fn copy_entities_remaps_cross_tree_ref_cycles_between_owners() {
    let mut scene = Scene::new();
    let (a, a_root) = add_line_with_root(&mut scene);
    let (b, b_root) = add_line_with_root(&mut scene);
    if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&a_root) {
        d.add_entry("TO_B", b_root);
    }
    if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&b_root) {
        d.add_entry("TO_A", a_root);
    }

    let copies = scene.copy_entities(&[a, b], &EntityTransform::Translate(DVec3::ZERO));
    let a_copy_root = xdict_root_of(&scene, copies[0]);
    let b_copy_root = xdict_root_of(&scene, copies[1]);
    let Some(ObjectType::Dictionary(a_copy_d)) = scene.session.document.objects.get(&a_copy_root)
    else {
        panic!("A copy root must be a dictionary");
    };
    let Some(ObjectType::Dictionary(b_copy_d)) = scene.session.document.objects.get(&b_copy_root)
    else {
        panic!("B copy root must be a dictionary");
    };
    assert_eq!(
        a_copy_d.get("TO_B"),
        Some(b_copy_root),
        "A's cross-ref must land on B's clone"
    );
    assert_eq!(
        b_copy_d.get("TO_A"),
        Some(a_copy_root),
        "B's cross-ref must land on A's clone"
    );
}

#[test]
fn copy_entities_remaps_cross_refs_to_nested_sibling_objects() {
    let mut scene = Scene::new();
    let (a, a_root) = add_line_with_root(&mut scene);
    let (b, b_root) = add_line_with_root(&mut scene);
    let b_sub = scene.session.document.allocate_handle();
    let mut sub = Dictionary::new();
    sub.handle = b_sub;
    sub.owner = b_root;
    scene
        .session.document
        .objects
        .insert(b_sub, ObjectType::Dictionary(sub));
    if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&b_root) {
        d.add_entry("SUB", b_sub);
    }
    if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&a_root) {
        d.add_entry("XREF_SUB", b_sub);
    }

    let copies = scene.copy_entities(&[a, b], &EntityTransform::Translate(DVec3::ZERO));
    let a_copy_root = xdict_root_of(&scene, copies[0]);
    let b_copy_root = xdict_root_of(&scene, copies[1]);
    let Some(ObjectType::Dictionary(b_copy_d)) = scene.session.document.objects.get(&b_copy_root)
    else {
        panic!("B copy root must be a dictionary");
    };
    let b_copy_sub = b_copy_d.get("SUB").expect("SUB entry on B's clone");
    let Some(ObjectType::Dictionary(a_copy_d)) = scene.session.document.objects.get(&a_copy_root)
    else {
        panic!("A copy root must be a dictionary");
    };
    let xref_sub = a_copy_d
        .get("XREF_SUB")
        .expect("cross-tree entry to a nested object must survive");
    assert_eq!(
        xref_sub, b_copy_sub,
        "a cross-owner ref to a nested tree object must land on that object's clone"
    );
    assert_ne!(
        xref_sub, b_sub,
        "a nested cross-ref must never stay pointed at the source object"
    );
}

#[test]
fn copy_entities_remaps_tree_refs_to_copied_entities() {
    let mut scene = Scene::new();
    let (a, a_root) = add_line_with_root(&mut scene);
    let (b, _b_root) = add_line_with_root(&mut scene);
    let rec_h = scene.session.document.allocate_handle();
    let mut rec = XRecord::named("LINK");
    rec.handle = rec_h;
    rec.owner = a_root;
    rec.add_handle(340, b);
    scene
        .session.document
        .objects
        .insert(rec_h, ObjectType::XRecord(rec));
    if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&a_root) {
        d.add_entry("LINK", rec_h);
    }

    let copies = scene.copy_entities(&[a, b], &EntityTransform::Translate(DVec3::ZERO));
    let b_copy = copies[1];
    let a_copy_root = xdict_root_of(&scene, copies[0]);
    let Some(ObjectType::Dictionary(a_copy_d)) = scene.session.document.objects.get(&a_copy_root)
    else {
        panic!("A copy root must be a dictionary");
    };
    let copy_rec_h = a_copy_d.get("LINK").expect("LINK entry on the copy");
    let Some(ObjectType::XRecord(copy_rec)) = scene.session.document.objects.get(&copy_rec_h) else {
        panic!("LINK must be an XRecord");
    };
    assert!(
        copy_rec
            .entries
            .iter()
            .any(|e| matches!(&e.value, XRecordValue::Handle(h) if *h == b_copy)),
        "a tree ref to a copied entity must land on that entity's copy"
    );
}

/// Same cross-tree structure as the both-copied test, but the sibling
/// holding the cross-ref is copied second: ownership of a shared root
/// must stay with its own entity regardless of selection order.
#[test]
fn copy_entities_remaps_cross_tree_refs_regardless_of_selection_order() {
    let mut scene = Scene::new();
    let (a, a_root) = add_line_with_root(&mut scene);
    let (b, b_root) = add_line_with_root(&mut scene);
    if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&a_root) {
        d.add_entry("XREF", b_root);
    }

    // Copies come back in ascending source-handle order regardless of
    // the order picked.
    let copies = scene.copy_entities(&[b, a], &EntityTransform::Translate(DVec3::ZERO));
    assert_eq!(copies.len(), 2);
    let (a_copy, b_copy) = (copies[0], copies[1]);
    let a_copy_root = xdict_root_of(&scene, a_copy);
    let b_copy_root = xdict_root_of(&scene, b_copy);
    let Some(ObjectType::Dictionary(a_copy_d)) = scene.session.document.objects.get(&a_copy_root)
    else {
        panic!("copied root must be a dictionary");
    };
    assert_eq!(
        a_copy_d.get("XREF"),
        Some(b_copy_root),
        "a cross-owner ref must land on the sibling's clone in any copy order"
    );
}

/// A sibling root ref'd by TWO other copied trees must stay owned by its
/// own entity: ownership clobbered to the last entity whose tree reaches
/// it would make the true owner's pass skip its own root and panic.
#[test]
fn copy_entities_shared_root_owner_survives_multiple_cross_refs() {
    let mut scene = Scene::new();
    let (a, a_root) = add_line_with_root(&mut scene);
    let (b, b_root) = add_line_with_root(&mut scene);
    let (c, c_root) = add_line_with_root(&mut scene);
    if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&a_root) {
        d.add_entry("XREF", b_root);
    }
    if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&c_root) {
        d.add_entry("XREF", b_root);
    }

    let copies = scene.copy_entities(&[a, b, c], &EntityTransform::Translate(DVec3::ZERO));
    assert_eq!(copies.len(), 3);
    let a_copy_root = xdict_root_of(&scene, copies[0]);
    let b_copy_root = xdict_root_of(&scene, copies[1]);
    let c_copy_root = xdict_root_of(&scene, copies[2]);
    let Some(ObjectType::Dictionary(a_copy_d)) = scene.session.document.objects.get(&a_copy_root)
    else {
        panic!("A copy root must be a dictionary");
    };
    let Some(ObjectType::Dictionary(c_copy_d)) = scene.session.document.objects.get(&c_copy_root)
    else {
        panic!("C copy root must be a dictionary");
    };
    assert_eq!(
        a_copy_d.get("XREF"),
        Some(b_copy_root),
        "A's cross-ref must land on B's clone"
    );
    assert_eq!(
        c_copy_d.get("XREF"),
        Some(b_copy_root),
        "C's cross-ref must land on B's clone"
    );
}

/// A ref to a tree outside the copy set must not dangle at the source:
/// the reference product deep-clones the out-of-set dictionary target
/// (measured via console probe on the drawing under test), so the copy
/// owns an isomorphic private clone.
#[test]
fn copy_entities_deep_clones_uncopied_owner_trees() {
    let mut scene = Scene::new();
    let (a, a_root) = add_line_with_root(&mut scene);
    let (_b, b_root) = add_line_with_root(&mut scene);
    let b_sub = scene.session.document.allocate_handle();
    let mut sub = Dictionary::new();
    sub.handle = b_sub;
    sub.owner = b_root;
    scene
        .session.document
        .objects
        .insert(b_sub, ObjectType::Dictionary(sub));
    if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&b_root) {
        d.add_entry("SUB", b_sub);
    }
    if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&a_root) {
        d.add_entry("XREF", b_root);
    }

    let copies = scene.copy_entities(&[a], &EntityTransform::Translate(DVec3::ZERO));
    let a_copy_root = xdict_root_of(&scene, copies[0]);
    let Some(ObjectType::Dictionary(a_copy_d)) = scene.session.document.objects.get(&a_copy_root)
    else {
        panic!("A copy root must be a dictionary");
    };
    let xref = a_copy_d
        .get("XREF")
        .expect("cross-tree entry must survive on the copy");
    assert_ne!(
        xref, b_root,
        "an out-of-set target must be deep-cloned, never kept verbatim"
    );
    assert_ne!(
        xref, b_sub,
        "the inline clone is a fresh root, not the source's nested object"
    );
    // The inline clone is isomorphic: it carries its own SUB entry.
    let Some(ObjectType::Dictionary(cloned)) = scene.session.document.objects.get(&xref) else {
        panic!("out-of-set target clone must be a dictionary");
    };
    let cloned_sub = cloned.get("SUB").expect("SUB entry on the inline clone");
    assert_ne!(
        cloned_sub, b_sub,
        "the inline clone's subtree must also be cloned, not shared"
    );
    // The source's own tree is untouched by the copy.
    let Some(ObjectType::Dictionary(b_d)) = scene.session.document.objects.get(&b_root) else {
        panic!("source B root must still exist");
    };
    assert_eq!(b_d.get("SUB"), Some(b_sub));
}
