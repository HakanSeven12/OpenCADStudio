use super::*;
use document::entities::{Insert, Line};
use document::tables::BlockRecord;

fn add_block(document: &mut Document, name: &str) -> Handle {
    let mut block = BlockRecord::new(name);
    block.handle = document.allocate_handle();
    let handle = block.handle;
    document.block_records.add(block).unwrap();
    handle
}

fn add_owned(document: &mut Document, owner: Handle, mut entity: EntityType) {
    entity.common_mut().owner_handle = owner;
    document.add_entity(entity).unwrap();
}

/// Chain B0 → B1 → … → Bn (each block holds one INSERT of the next, the
/// last a line). Both metrics recursions guard *cycles* only, so depth n
/// reaches rayon's default 2 MiB stacks: `thread has overflowed its
/// stack` — a hard abort, not a panic. Expansion already stops at
/// `MAX_NESTING_DEPTH`; metrics must too.
#[test]
fn a_deep_insert_chain_computes_metrics_without_overflowing_the_stack() {
    const DEPTH: usize = 20_000;
    let mut document = Document::new();
    let mut prev = add_block(&mut document, "B0");
    for i in 1..=DEPTH {
        let cur = add_block(&mut document, &format!("B{i}"));
        add_owned(
            &mut document,
            prev,
            EntityType::Insert(Box::new(Insert::new(format!("B{i}"), Vector3::ZERO))),
        );
        prev = cur;
    }
    add_owned(
        &mut document,
        prev,
        EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(1.0, 0.0, 0.0),
        )),
    );
    document
        .add_entity(EntityType::Insert(Box::new(Insert::new("B0", Vector3::ZERO))))
        .unwrap();

    let cache = BlockCache::build(
        &document,
        BlockBuild::new(&crate::scene::slot_table::DrawDepthMap::default()),
    );
    assert_eq!(cache.defns.len(), DEPTH + 1);
    // The tail still carries the line's bounds through the depth cap.
    let tail = cache
        .defns
        .get(&format!("B{}", DEPTH - 1))
        .expect("tail block built");
    assert_ne!(tail.metrics.aabb_local, [0.0; 4]);
}

/// A chain well below the depth cap is aggregated end to end: the root
/// block's bounds include the deepest line, identical to the tail's.
#[test]
fn metrics_below_the_depth_cap_are_still_fully_aggregated() {
    const DEPTH: usize = 10;
    let mut document = Document::new();
    let mut prev = add_block(&mut document, "B0");
    for i in 1..=DEPTH {
        let cur = add_block(&mut document, &format!("B{i}"));
        add_owned(
            &mut document,
            prev,
            EntityType::Insert(Box::new(Insert::new(format!("B{i}"), Vector3::ZERO))),
        );
        prev = cur;
    }
    add_owned(
        &mut document,
        prev,
        EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(1.0, 0.0, 0.0),
        )),
    );
    document
        .add_entity(EntityType::Insert(Box::new(Insert::new("B0", Vector3::ZERO))))
        .unwrap();

    let cache = BlockCache::build(
        &document,
        BlockBuild::new(&crate::scene::slot_table::DrawDepthMap::default()),
    );
    let root = cache.defns.get("B0").expect("root block built");
    let tail = cache
        .defns
        .get(&format!("B{DEPTH}"))
        .expect("tail block built");
    assert_ne!(root.metrics.aabb_local, [0.0; 4]);
    assert_eq!(root.metrics.aabb_local, tail.metrics.aabb_local);
}

#[test]
fn locked_cyclic_block_document_renders_without_hanging_and_warns_once() {
    // Document built in code with pre-existing cycle:
    // A contains B, B contains A
    let mut document = Document::new();
    let blk_a = add_block(&mut document, "CYC_A");
    let blk_b = add_block(&mut document, "CYC_B");

    add_owned(
        &mut document,
        blk_a,
        EntityType::Insert(Box::new(Insert::new("CYC_B", Vector3::ZERO))),
    );
    add_owned(
        &mut document,
        blk_b,
        EntityType::Insert(Box::new(Insert::new("CYC_A", Vector3::ZERO))),
    );
    // Add a line in A so there is some actual geometry
    add_owned(
        &mut document,
        blk_a,
        EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(10.0, 0.0, 0.0),
        )),
    );

    // Model space references CYC_A
    document
        .add_entity(EntityType::Insert(Box::new(Insert::new("CYC_A", Vector3::ZERO))))
        .unwrap();

    // Building the cache computes defns and metrics without hanging
    let cache = BlockCache::build(
        &document,
        BlockBuild::new(&crate::scene::slot_table::DrawDepthMap::default()),
    );

    // Verify defns exist
    assert!(cache.defns.contains_key("CYC_A"));
    assert!(cache.defns.contains_key("CYC_B"));

    // Expanding / tessellating into wires does not hang and cuts the cycle
    let ins = Insert::new("CYC_A", Vector3::ZERO);
    let inherit_style = crate::scene::view::render::InheritStyle {
        color: [1.0, 1.0, 1.0, 1.0],
        pat_len: 1.0,
        pat: [0.0; 8],
        lw_px: 1.0,
        off: false,
    };

    let result = expand_insert(
        &document,
        &cache,
        &ins,
        Handle::new(1),
        &InsertDraw::new(
            crate::scene::convert::tess::BlockObjectStyle {
                color: [1.0, 1.0, 1.0, 1.0],
                aci: 7,
                pattern_length: 1.0,
                pattern: [0.0; 8],
                line_weight_px: 1.0,
                layer: inherit_style,
                layer_aci: 7,
                layer_plottable: true,
            },
            [0.0, 0.0, 0.0, 1.0],
        ),
    );

    assert!(result.is_some());

    // Warning was recorded once
    let warnings = cache.drain_cycle_warnings();
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0], "CYC_A");

    // Subsequent expansion does not warn again because warned set retains it
    let warnings_after = cache.drain_cycle_warnings();
    assert!(warnings_after.is_empty());
}
