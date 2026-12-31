use super::{BlockDraw, BlockRef, BlockWireInstance, WireConst, WireModel};

#[test]
fn deferred_parts_match_flattened_records_after_joins_and_splits() {
    use super::{
        BlockArenaBuilder, BlockGeometryRecords, BlockWireVertex, Packing, WirePipelineMode,
    };
    use std::sync::Arc;

    let build = |lod| {
        let mut arena = BlockArenaBuilder {
            mode: WirePipelineMode::IndexedStorage,
            per_segment: 1,
            max_verts: 5,
            max_consts: 3,
            max_instances: 8,
            const_stride: 256,
            chunks: Vec::new(),
            lod,
            windowed: false,
            arenas: 0,
            segments: 0,
            bytes: 0,
        };
        let mut slots = Vec::new();
        for (range, packing) in [
            (0..2, Packing::Append),
            (2..4, Packing::Join),
            (4..12, Packing::Join),
            (12..15, Packing::Append),
            (15..16, Packing::Join),
        ] {
            let geometry = Arc::new(BlockGeometryRecords {
                constant: constant(1.0),
                records: range
                    .map(|n| BlockWireVertex {
                        pos_a: [n as f32, 0.0, 0.0],
                        pos_b: [n as f32 + 1.0, 0.0, 0.0],
                        rank: n as f32,
                        ..bytemuck::Zeroable::zeroed()
                    })
                    .collect(),
            });
            slots.push(arena.push(&geometry, &[placement(1.0, 0.5)], false, packing));
        }
        (arena.chunks, slots)
    };
    let (mut flat, slots) = build(false);
    let (parts, deferred_slots) = build(true);
    assert_eq!(slots, deferred_slots);
    assert_eq!(slots[0], slots[1]);
    assert_eq!(slots[2], None);
    assert_eq!(parts.len(), 4);
    assert_eq!(flat.len(), parts.len());
    for (old, new) in flat.iter().zip(&parts) {
        assert!(new.verts.is_empty());
        assert_eq!(old.vertex_len(), new.vertex_len());
        let packed: Vec<_> = new.parts().flatten().copied().collect();
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(&packed),
            bytemuck::cast_slice::<_, u8>(&old.verts)
        );
        let a = super::BlockDrawBounds::new(old);
        let b = super::BlockDrawBounds::new(new);
        assert_eq!(a.boxes, b.boxes);
        assert_eq!(a.offsets, b.offsets);
        assert_eq!(a.boxes.len(), old.batches.len());
        assert_eq!(old.batches.len(), new.batches.len());
        for (a, b) in old.batches.iter().zip(&new.batches) {
            assert_eq!(a.first_vertex, b.first_vertex);
            assert_eq!(a.vertex_count, b.vertex_count);
            assert_eq!(a.const_offset, b.const_offset);
            assert_eq!(a.first_instance, b.first_instance);
        }
    }

    // A separate draw uploads a slice directly from the definition.
    // Give it just the second segment of the first definition.
    let chunk = &mut flat[0];
    chunk.batches.truncate(1);
    chunk.batches[0].vertex_count = 6;
    chunk.direct = Some(1..2);
    let [left, _, right, _] = super::BlockDrawBounds::new(chunk).boxes[0];
    assert!((left - 2.0).abs() < 1e-4 && (right - 3.0).abs() < 1e-4);
    chunk.instances[0].linear[0][0] = -1.0;
    assert!(super::BlockDrawBounds::new(chunk).boxes.is_empty());
    chunk.instances[0].linear = super::IDENTITY_ROWS;
    let geometry = Arc::get_mut(&mut chunk.batches[0].geometry).unwrap();
    geometry.constant.world_half_width = 1.0;
    assert!(super::BlockDrawBounds::new(chunk).boxes.is_empty());
}

/// A run is bounded where its copies stand, turned ones too.
#[test]
fn a_run_is_bounded_every_256_segments_across_batches_and_copies() {
    use super::{BlockArenaChunk, BlockDrawBounds, BlockWireVertex, PendingBlockBatch};
    let geometry = std::sync::Arc::new(super::BlockGeometryRecords {
        constant: constant(1.0),
        records: Vec::new(),
    });
    let mut chunk = BlockArenaChunk::default();
    // 150 batches of one segment, each placed twice: as it is, and turned
    // a quarter to the left and moved up by 1000.
    for n in 0..150u32 {
        chunk.verts.push(BlockWireVertex {
            pos_a: [n as f32, 0.0, 0.0],
            pos_b: [n as f32 + 1.0, 0.0, 0.0],
            ..bytemuck::Zeroable::zeroed()
        });
        let mut turned = placement(0.0, 0.5);
        turned.translation = [0.0, 1000.0, 0.0];
        turned.linear = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        chunk.instances.extend([placement(0.0, 0.5), turned]);
        chunk.batches.push(PendingBlockBatch {
            first_vertex: n * 6,
            vertex_count: 6,
            first_instance: n * 2,
            instance_count: 2,
            const_offset: 0,
            is_3d_mesh_edge: false,
            geometry: std::sync::Arc::clone(&geometry),
            parts: Vec::new(),
            plain: false,
        });
    }
    let index = BlockDrawBounds::of_runs(&chunk, std::iter::once(0..150));
    assert_eq!(index.offsets, [0, 2]);
    for (found, expected) in
        index.boxes.iter().zip([[0.0, 0.0, 128.0, 1128.0], [0.0, 0.0, 150.0, 1150.0]])
    {
        assert!(found.iter().zip(expected).all(|(a, b)| (a - b).abs() < 0.01), "{found:?}");
    }
    assert!(index.boxes[1][1] <= 0.0 && index.boxes[1][3] >= 1150.0);
}

#[test]
fn block_runs_keep_crossings_partial_tails_and_draw_order() {
    use super::{BlockDrawBounds, BlockWireVertex};
    let run = BlockDrawBounds::RUN;
    let segment = |a, b| BlockWireVertex {
        pos_a: [a, 0.0, 0.0],
        pos_b: [b, 0.0, 0.0],
        ..bytemuck::Zeroable::zeroed()
    };
    let mut lines = vec![segment(100.0, 110.0); (4 * run + 1) as usize];
    lines[run as usize] = segment(-100.0, 100.0);
    lines[2 * run as usize] = segment(0.0, 0.0);
    lines[4 * run as usize] = segment(f32::NAN, 1.0);
    let mut index = BlockDrawBounds::default();
    let mut origin = placement(6_000_000.0, 0.5);
    origin.translation_low[1] = -1.0;
    index.append(&origin, lines.iter());
    index.offsets = vec![0, index.boxes.len(), index.boxes.len()];
    let view = [5_999_999.0, -1.0, 6_000_001.0, -1.0];
    let start = 42;
    let end = start + 6 * lines.len() as u32;
    let mut draws = Vec::new();
    index.visible(0, start..end, view, |range| draws.push(range));
    assert_eq!(draws, [start + 6 * run..start + 18 * run, start + 24 * run..end]);
    draws.clear();
    // An unindexed batch (e.g. a rotated block) stays intact.
    index.visible(1, start..end, view, |range| draws.push(range));
    assert_eq!(draws.as_slice(), std::slice::from_ref(&(start..end)));
}

fn overlay_line(id: u64, segments: usize) -> WireModel {
    let mut wire = WireModel::solid(
        id.to_string(),
        (0..=segments).map(|i| [i as f32, (i % 2) as f32, 0.0]).collect(),
        [0.25, 0.5, 1.0, 0.4],
        false,
    );
    wire.render_instance = Some(Box::new(crate::scene::model::instance_model::RenderInstance {
        source_id: id,
        translation: [0.0; 3],
    }));
    wire
}

#[test]
fn window_draw_requires_the_same_geometry_and_line_style() {
    let wire = overlay_line(10, 8);
    let draw = super::OverlayDraw {
        geom: std::sync::Arc::downgrade(&wire.geom),
        geometry: std::sync::Arc::new(super::BlockGeometryRecords {
            constant: constant(0.25),
            records: Vec::new(),
        }),
        look: super::wire_look(&wire),
        bg_rule: super::bg_rule_of(&wire, wire.color),
        placements: Vec::new(),
        batches: Vec::new(),
    };
    assert!(draw.matches(&wire.clone()));
    let mut changed = wire.clone();
    changed.geom_mut().points[1][0] += 1.0;
    assert!(!draw.matches(&changed));
    let mut dashed = wire.clone();
    dashed.set_dash_pattern(2.0, [1.0, -1.0, 0., 0., 0., 0., 0., 0.]);
    assert!(!draw.matches(&dashed));
    let mut faded = wire.clone();
    faded.color[3] = 0.2;
    assert!(!draw.matches(&faded));
    let mut wide = wire.clone();
    wide.world_width = 1.0;
    assert!(!draw.matches(&wide));
}

#[test]
#[ignore = "requires a GPU adapter"]
fn overlay_windows_keep_the_heavy_draw_in_order_and_release_it_when_it_leaves() {
    use super::{BlockWireGpu, BlockWireSource, BlockWireTarget, OverlayBlocks, WirePipelineMode};
    use std::sync::Arc;
    let (device, queue) = super::super::gpu_tests::test_device();
    for (mode, use_lod) in [
        (WirePipelineMode::Packed, false),
        (WirePipelineMode::IndexedStorage, false),
        (WirePipelineMode::IndexedStorage, true),
    ] {
        let layout = super::block_const_bind_group_layout(&device, mode.uses_storage());
        let target = BlockWireTarget { const_bgl: &layout, mode };
        let a = overlay_line(1, 2);
        let b = overlay_line(2, 2 * OverlayBlocks::MIN_SEGMENTS + 1);
        let c = overlay_line(3, 3);
        let mut slot = OverlayBlocks {
            use_lod,
            ..Default::default()
        };
        let mut previous = super::PreviousOverlay::default();
        let mut upload = |source, refs: &[BlockRef<'_>], depth| {
            let mut depths = crate::scene::slot_table::DrawDepthMap::default();
            depths.insert(2, [depth, 0.01]);
            slot.begin(Some((11, source)), &mut previous);
            let (draws, _) = BlockWireGpu::from_wires_impl(
                &device,
                &queue,
                BlockWireSource { wires: refs, depth_map: &depths, color_override: None },
                target,
                None,
                false,
                slot.active(),
            );
            slot.finish_with_budget(&mut previous, 4 << 20);
            draws
        };
        let all = [BlockRef::from(&a), BlockRef::from(&b), BlockRef::from(&c)];
        let first = upload(1, &all, 0.3);
        let second = upload(1, &all[1..], 0.3);
        assert_eq!(first.len(), second.len() + 1);
        assert_eq!(first[0].vertex_count, 12);
        assert_eq!(second.last().unwrap().vertex_count, 18);
        for (old, new) in first[1..first.len() - 1].iter().zip(&second) {
            assert!(Arc::ptr_eq(&old.arena, &new.arena));
            assert_eq!((old.first_vertex, old.vertex_count), (new.first_vertex, new.vertex_count));
        }
        let depth = upload(1, &all[1..], 0.7);
        assert!(!Arc::ptr_eq(&second[0].arena, &depth[0].arena));
        assert!(Arc::ptr_eq(&second[0].geometry, &depth[0].geometry));
        let mut shifted = BlockRef::from(&b);
        shifted.delta = [6_500_000.1, 1.0, 0.0];
        let placed = upload(1, &[shifted], 0.7);
        assert!(!Arc::ptr_eq(&depth[0].arena, &placed[0].arena));
        let changed = upload(2, &[shifted], 0.7);
        assert!(!Arc::ptr_eq(&placed[0].arena, &changed[0].arena));
        let old = Arc::downgrade(&changed[0].arena);
        let records = Arc::downgrade(&changed[0].geometry);
        drop(changed);
        assert!(old.upgrade().is_some());
        upload(2, &all[..1], 0.7);
        assert!(old.upgrade().is_none());
        let back = upload(2, &[shifted], 0.7);
        assert!(Arc::ptr_eq(&records.upgrade().unwrap(), &back[0].geometry));
        drop(back);
        upload(2, &all[..1], 0.7);
        upload(2, &all[..1], 0.7);
        assert!(records.upgrade().is_none());
        let visible = upload(2, &[shifted], 0.7);
        let records = Arc::downgrade(&visible[0].geometry);
        drop(visible);
        slot.begin(Some((11, 2)), &mut previous);
        slot.finish_with_budget(&mut previous, 1 << 20);
        assert!(records.upgrade().is_none());
        queue.submit([]);
    }
}

fn placement(x: f32, depth: f32) -> BlockWireInstance {
    BlockWireInstance {
        translation: [x, 0.0, 0.0],
        translation_low: [0.0; 3],
        depth: [depth, 0.0],
        linear: super::IDENTITY_ROWS,
    }
}

fn constant(red: f32) -> WireConst {
    WireConst {
        color: [red, 1.0, 1.0, 1.0],
        ..bytemuck::Zeroable::zeroed()
    }
}

fn line_of(reference: &str) -> WireModel {
    WireModel::solid(
        reference.to_string(),
        vec![[0.0; 3], [1.0, 0.0, 0.0]],
        [1.0; 4],
        false,
    )
}

/// Whether a line drawn at `next` placements by references `next_owners`
/// with `next_constant` shares the draw of one drawn by references 1 and 2
/// at x = 0 and x = 10, depth 0.5, in white, both from base 0.
fn shares(
    next_constant: WireConst,
    next: [BlockWireInstance; 2],
    next_owners: [&str; 2],
    mesh_edge: bool,
) -> bool {
    shares_from(next_constant, next, next_owners, mesh_edge, [0.0; 3])
}

/// [`shares`] for a line whose records sit at `next_base`.
fn shares_from(
    next_constant: WireConst,
    next: [BlockWireInstance; 2],
    next_owners: [&str; 2],
    mesh_edge: bool,
    next_base: [f64; 3],
) -> bool {
    let first = [line_of("1"), line_of("2")];
    let second = next_owners.map(line_of);
    let first_members: Vec<BlockRef<'_>> = first.iter().map(Into::into).collect();
    let second_members: Vec<BlockRef<'_>> = second.iter().map(Into::into).collect();
    let white = constant(1.0);
    let at = [placement(0.0, 0.5), placement(10.0, 0.5)];
    let previous = BlockDraw {
        mesh_edge: false,
        constant: &white,
        base: [0.0; 3],
        instances: &at,
        members: &first_members,
    };
    previous.shares_draw_with(&BlockDraw {
        mesh_edge,
        constant: &next_constant,
        base: next_base,
        instances: &next,
        members: &second_members,
    })
}

/// The draw depth the shaders give a line of `rank` at `parts`.
fn drawn_at(parts: [f32; 2], rank: f32) -> f32 {
    parts[0] + rank * parts[1]
}

#[test]
fn the_lines_of_one_copy_share_its_depth_and_keep_their_order() {
    let depths = [(1, [0.2, 0.1])].into_iter().collect();
    let mut lines = [line_of("1"), line_of("1")];
    lines[0].set_depth_override(Some(0.0));
    lines[1].set_depth_override(Some(1.0));
    let parts = lines.each_ref().map(|line| {
        let line = BlockRef::from(line);
        line.depth_parts(&depths, line.rank(false))
    });
    assert_eq!(parts[0], parts[1], "one placement record for both");
    assert_eq!(drawn_at(parts[0], 0.0), 0.2);
    assert!((drawn_at(parts[1], 1.0) - 0.3).abs() < 1e-6);
}

#[test]
fn a_copy_of_another_rank_keeps_the_difference_in_its_base() {
    let depths = [(1, [0.2, 0.1])].into_iter().collect();
    let mut line = line_of("1");
    line.set_depth_override(Some(2.0));
    let line = BlockRef::from(&line);
    // Drawn with records of rank 0.5, it still lands at its own depth.
    let parts = line.depth_parts(&depths, 0.5);
    assert!((drawn_at(parts, 0.5) - 0.4).abs() < 1e-6);
    assert_eq!(line.rank(true), 0.0, "a 3D mesh edge draws at depth 0");
}

#[test]
fn a_line_of_the_same_look_at_the_same_placements_shares_the_draw() {
    let at = [placement(0.0, 0.5), placement(10.0, 0.5)];
    assert!(shares(constant(1.0), at, ["1", "2"], false));
}

#[test]
fn a_line_of_another_look_draws_on_its_own() {
    let at = [placement(0.0, 0.5), placement(10.0, 0.5)];
    assert!(!shares(constant(0.0), at, ["1", "2"], false));
    assert!(
        !shares(constant(1.0), at, ["1", "2"], true),
        "a 3D mesh edge"
    );
}

#[test]
fn a_line_at_other_placements_or_depths_draws_on_its_own() {
    assert!(!shares(
        constant(1.0),
        [placement(0.0, 0.5), placement(20.0, 0.5)],
        ["1", "2"],
        false
    ));
    assert!(
        !shares(
            constant(1.0),
            [placement(0.0, 0.5), placement(10.0, 0.6)],
            ["1", "2"],
            false
        ),
        "a line ordered apart from its block siblings"
    );
}

#[test]
fn a_line_of_other_references_draws_on_its_own() {
    // Same places, other references: a move of reference 2 would move a
    // placement reference 3 draws with.
    let at = [placement(0.0, 0.5), placement(10.0, 0.5)];
    assert!(!shares(constant(1.0), at, ["1", "3"], false));
    assert!(!shares(constant(1.0), at, ["2", "1"], false));
}

#[test]
fn a_line_whose_records_sit_elsewhere_draws_on_its_own() {
    // A nested block drawn from its own expansion: the same placements
    // now, but measured from another base they round apart after a move.
    let at = [placement(0.0, 0.5), placement(10.0, 0.5)];
    assert!(!shares_from(
        constant(1.0),
        at,
        ["1", "2"],
        false,
        [5.0, 0.0, 0.0]
    ));
}

/// Red, base, draw rank, and the placements.
type PackedLine<'a> = (f32, f64, f32, &'a [BlockWireInstance]);

/// Lines of reference "1", each given as (look, base, rank, placements),
/// as (look, base, rank) in the order `pack_order` packs them. The look
/// is the red channel of the colour, the base an x.
fn packed(lines: &[PackedLine<'_>]) -> Vec<(f32, f64, f32)> {
    let lines: Vec<_> = lines.iter().map(|&line| (line, "1", false)).collect();
    packed_as(&lines)
}

/// [`packed`] for lines each given with the reference that draws it and
/// whether it is a 3D mesh edge.
fn packed_as(
    lines: &[(PackedLine<'_>, &str, bool)],
) -> Vec<(f32, f64, f32)> {
    use crate::scene::model::instance_model::RenderInstance;
    let wires: Vec<WireModel> = lines
        .iter()
        .map(|&((_, _, rank, _), reference, _)| {
            let mut wire = line_of(reference);
            wire.set_depth_override(Some(rank));
            wire
        })
        .collect();
    let prepared: Vec<_> = lines
        .iter()
        .zip(&wires)
        .enumerate()
        .map(|(source_id, (&((look, base, ..), _, mesh_edge), wire))| {
            let geometry = super::BlockGeometryRecords {
                constant: constant(look),
                records: Vec::new(),
            };
            let base = RenderInstance {
                source_id: source_id as u64,
                translation: [base, 0.0, 0.0],
            };
            (
                mesh_edge,
                vec![BlockRef::from(wire)],
                base,
                std::sync::Arc::new(geometry),
            )
        })
        .collect();
    let placed: Vec<Vec<BlockWireInstance>> =
        lines.iter().map(|&((.., at), ..)| at.to_vec()).collect();
    super::pack_order(&prepared, &placed)
        .into_iter()
        .map(|index| {
            let ((look, base, rank, _), ..) = lines[index];
            (look, base, rank)
        })
        .collect()
}

#[test]
fn lines_go_in_the_draw_order_of_the_block() {
    let at: &[BlockWireInstance] = &[placement(0.0, 0.5), placement(10.0, 0.5)];
    // The block draws its looks in turn, and lists the line it draws
    // last first.
    assert_eq!(
        packed(&[
            (0.0, 0.0, 3.0, at),
            (1.0, 0.0, 2.0, at),
            (0.0, 0.0, 1.0, at),
            (1.0, 0.0, 0.0, at),
        ]),
        vec![
            (1.0, 0.0, 0.0),
            (0.0, 0.0, 1.0),
            (1.0, 0.0, 2.0),
            (0.0, 0.0, 3.0)
        ]
    );
}

#[test]
fn lines_of_one_look_the_block_draws_one_after_another_are_neighbours() {
    let at: &[BlockWireInstance] = &[placement(0.0, 0.5), placement(10.0, 0.5)];
    assert_eq!(
        packed(&[
            (0.0, 0.0, 2.0, at),
            (1.0, 0.0, 1.0, at),
            (0.0, 0.0, 3.0, at),
            (1.0, 0.0, 0.0, at),
        ]),
        vec![
            (1.0, 0.0, 0.0),
            (1.0, 0.0, 1.0),
            (0.0, 0.0, 2.0),
            (0.0, 0.0, 3.0)
        ]
    );
}

#[test]
fn lines_of_one_rank_go_together_by_look_and_base() {
    let at: &[BlockWireInstance] = &[placement(0.0, 0.5)];
    assert_eq!(
        packed(&[
            (1.0, 0.0, 0.0, at),
            (0.0, 0.0, 0.0, at),
            (1.0, 5.0, 0.0, at),
            (1.0, 0.0, 0.0, at),
        ]),
        vec![
            (0.0, 0.0, 0.0),
            (1.0, 0.0, 0.0),
            (1.0, 0.0, 0.0),
            (1.0, 5.0, 0.0)
        ],
        "the two lines that can share a draw are neighbours"
    );
}

#[test]
fn a_line_of_other_copies_keeps_its_place() {
    let at: &[BlockWireInstance] = &[placement(0.0, 0.5)];
    assert_eq!(
        packed_as(&[
            ((1.0, 0.0, 2.0, at), "1", false),
            ((0.0, 0.0, 1.0, at), "2", false),
            ((1.0, 0.0, 0.0, at), "1", false),
        ]),
        vec![(1.0, 0.0, 2.0), (0.0, 0.0, 1.0), (1.0, 0.0, 0.0)],
        "lines are only reordered among neighbours drawn by the same copies"
    );
}

#[test]
fn a_line_whose_placements_hold_other_depths_keeps_its_place() {
    // The second copy holds the middle line at another rank than the
    // first copy does, and keeps the difference in its base: that line's
    // rank no longer compares with the others' as their depths do.
    let at: &[BlockWireInstance] = &[placement(0.0, 0.5), placement(10.0, 0.5)];
    let apart: &[BlockWireInstance] = &[placement(0.0, 0.5), placement(10.0, 0.9)];
    assert_eq!(
        packed(&[
            (1.0, 0.0, 2.0, at),
            (0.0, 0.0, 1.0, apart),
            (1.0, 0.0, 0.0, at)
        ]),
        vec![(1.0, 0.0, 2.0), (0.0, 0.0, 1.0), (1.0, 0.0, 0.0)]
    );
}

#[test]
fn a_line_measured_from_another_base_still_goes_in_draw_order() {
    // A nested block drawn from its own expansion measures the same
    // placements from another base.
    let at: &[BlockWireInstance] = &[placement(0.0, 0.5), placement(10.0, 0.5)];
    let measured_apart: &[BlockWireInstance] = &[placement(-5.0, 0.5), placement(5.0, 0.5)];
    assert_eq!(
        packed(&[
            (1.0, 0.0, 2.0, at),
            (0.0, 5.0, 1.0, measured_apart),
            (1.0, 0.0, 0.0, at)
        ]),
        vec![(1.0, 0.0, 0.0), (0.0, 5.0, 1.0), (1.0, 0.0, 2.0)]
    );
}

#[test]
fn the_mesh_edges_of_a_stretch_go_first() {
    // A 3D mesh edge draws at depth 0, behind the lines of its block:
    // listed among them, it neither ends their stretch nor keeps its
    // place in it.
    let at: &[BlockWireInstance] = &[placement(0.0, 0.5), placement(10.0, 0.5)];
    let edge: &[BlockWireInstance] = &[placement(0.0, 0.0), placement(10.0, 0.0)];
    assert_eq!(
        packed_as(&[
            ((1.0, 0.0, 2.0, at), "1", false),
            ((0.5, 0.0, 0.0, edge), "1", true),
            ((1.0, 0.0, 0.0, at), "1", false),
            ((0.0, 0.0, 1.0, at), "1", false),
        ]),
        vec![
            (0.5, 0.0, 0.0),
            (1.0, 0.0, 0.0),
            (0.0, 0.0, 1.0),
            (1.0, 0.0, 2.0)
        ]
    );
}
