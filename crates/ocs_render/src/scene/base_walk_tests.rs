//! A reference whose block holds a member with a complex linetype is drawn
//! from the shared base like any other: only the member's walked linetype
//! follows each viewport's scale, so only that is drawn again per viewport.

use document::entities::{Insert, Line, Viewport, ViewportRenderMode};
use document::tables::linetype::{LineTypeComplexContent, LineTypeComplexData, LineTypeElement};
use document::tables::{BlockRecord, Layer, LineType, TextStyle};
use document::types::Vector3;
use document::{EntityType, Handle};

use crate::scene::model::wire_model::WireModel;
use crate::scene::view::render::{ArenaBase, Primitive};
use crate::scene::Scene;

/// Plain lines in the block, beside the one fence.
const PLAIN_LINES: u32 = 40;

/// A 1.5 dash and an "X" in a 0.02 gap: a fence.
pub(super) fn add_fence_linetype(scene: &mut Scene) {
    let document = &mut scene.session.document;
    let mut style = TextStyle::new("FENCE-TEXT");
    style.handle = document.allocate_handle();
    style.font_file = "txt.shx".to_string();
    let style_handle = style.handle;
    document.text_styles.add(style).unwrap();
    let mut fence = LineType::new("FENCE");
    fence.handle = document.allocate_handle();
    fence.add_element(LineTypeElement::dash(1.5));
    fence.add_element(LineTypeElement {
        length: -0.01,
        complex: Some(LineTypeComplexData {
            content: LineTypeComplexContent::Text { text: "X".into() },
            style_handle,
            scale: 0.25,
            offset: [-0.1, -0.125],
            source_flags: 2,
            ..Default::default()
        }),
    });
    fence.add_element(LineTypeElement::space(0.01));
    fence.pattern_length = 1.52;
    document.line_types.add(fence).unwrap();
}

pub(super) fn add_layer(scene: &mut Scene, name: &str) -> Handle {
    let document = &mut scene.session.document;
    let mut layer = Layer::new(name);
    layer.handle = document.allocate_handle();
    let handle = layer.handle;
    document.layers.add(layer).unwrap();
    handle
}

fn member(owner: Handle, y: f64, layer: &str, linetype: &str) -> EntityType {
    let mut line = Line::from_points(Vector3::new(0.0, y, 0.0), Vector3::new(100.0, y, 0.0));
    line.common.owner_handle = owner;
    line.common.layer = layer.to_string();
    line.common.linetype = linetype.to_string();
    EntityType::Line(line)
}

struct Site {
    scene: Scene,
    reference: Handle,
    viewports: Vec<Handle>,
}

/// A block of plain lines and one fence, placed once in the model, and a
/// sheet of three viewports at 1:1, 1:2 and 1:4. The last one freezes a layer
/// the block does not use.
fn site() -> Site {
    site_with(&[1.0, 2.0, 4.0], 50.0, 60.0, Some(2))
}

/// [`site`] with a viewport `size` wide at each drawing scale 1:`ratio`, their
/// centres `step` apart; the one at `frozen_at` freezes a layer the block
/// does not use.
fn site_with(ratios: &[f64], size: f64, step: f64, frozen_at: Option<usize>) -> Site {
    let mut scene = Scene::new();
    add_fence_linetype(&mut scene);
    add_layer(&mut scene, "PLAIN");
    add_layer(&mut scene, "FENCE_L");
    let other = add_layer(&mut scene, "OTHER");
    {
        let document = &mut scene.session.document;
        let mut block = BlockRecord::new("SITE");
        block.handle = document.allocate_handle();
        let owner = block.handle;
        document.block_records.add(block).unwrap();
        for index in 0..PLAIN_LINES {
            document
                .add_entity(member(owner, f64::from(index), "PLAIN", "Continuous"))
                .unwrap();
        }
        document.add_entity(member(owner, -5.0, "FENCE_L", "FENCE")).unwrap();
    }
    let reference = scene.add_entity(EntityType::Insert(Box::new(Insert::new("SITE", Vector3::ZERO))));
    let mut stray = Line::from_points(Vector3::new(0.0, 60.0, 0.0), Vector3::new(10.0, 60.0, 0.0));
    stray.common.layer = "OTHER".to_string();
    scene.add_entity(EntityType::Line(stray));

    scene.session.document.add_layout("Sheet").expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    scene.session.document.header.paper_space_linetype_scaling = true;
    let mut viewports = Vec::new();
    for (index, &ratio) in ratios.iter().enumerate() {
        scene.add_scale(&format!("1:{ratio}"), 1.0, ratio);
        let mut viewport = Viewport::new();
        viewport.center = Vector3::new(step * index as f64, 0.0, 0.0);
        viewport.width = size;
        viewport.height = size;
        viewport.view_target = Vector3::new(50.0, 20.0, 0.0);
        viewport.view_height = size * ratio;
        viewport.custom_scale = 1.0 / ratio;
        if Some(index) == frozen_at {
            viewport.frozen_layers = vec![other];
        }
        viewports.push(scene.add_entity(EntityType::Viewport(Box::new(viewport))));
    }
    Site {
        scene,
        reference,
        viewports,
    }
}

pub(super) fn frame(scene: &Scene) -> Primitive {
    scene.view_state.camera.borrow_mut().fit_to_bounds(
        glam::Vec3::new(-40.0, -40.0, 0.0),
        glam::Vec3::new(160.0, 40.0, 0.0),
        200.0 / 80.0,
    );
    scene.build_viewports(
        iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 400.0,
        },
        ViewportRenderMode::Wireframe2D,
        None,
        false,
        false,
        [1.0; 4],
    )
}

fn layer_of(wire: &WireModel) -> &str {
    wire.effective_layer().map_or("", |layer| layer.as_ref())
}

/// A wire the view shows (not the hidden path a walk keeps for snaps).
fn shown_on(wires: &[WireModel], layer: &str, reference: Handle) -> usize {
    wires
        .iter()
        .filter(|wire| {
            wire.display_visible
                && layer_of(wire) == layer
                && Scene::handle_from_wire_name(&wire.name) == Some(reference)
        })
        .count()
}

/// The arena bases of the model viewports of `primitive`.
fn arena_bases(primitive: &Primitive, count: usize) -> Vec<&ArenaBase> {
    let bases: Vec<&ArenaBase> = primitive
        .viewports
        .iter()
        .filter_map(|viewport| viewport.arena_base.as_ref())
        .collect();
    assert_eq!(bases.len(), count, "every model viewport draws from the base");
    bases
}

#[test]
fn a_reference_with_a_complex_linetype_member_stays_in_the_shared_base() {
    let Site {
        scene,
        reference,
        viewports,
    } = site();
    let primitive = frame(&scene);
    for (index, base) in arena_bases(&primitive, viewports.len()).into_iter().enumerate() {
        let wires = base.wires.upgrade().expect("the base is alive");
        assert!(
            shown_on(&wires, "PLAIN", reference) > 0,
            "viewport {index}: the base draws the reference's plain lines"
        );
        assert_eq!(
            shown_on(&wires, "FENCE_L", reference),
            0,
            "viewport {index}: the base holds no walk of the fence"
        );
        assert_eq!(
            shown_on(&base.overlay, "PLAIN", reference),
            0,
            "viewport {index}: the overlay repeats none of the plain lines"
        );
        assert!(
            shown_on(&base.overlay, "FENCE_L", reference) > 0,
            "viewport {index}: the overlay draws the fence at its own scale"
        );
    }
}

#[test]
fn each_viewport_walks_the_fence_at_its_own_scale() {
    let Site { scene, viewports, .. } = site();
    let primitive = frame(&scene);
    let walks: Vec<usize> = arena_bases(&primitive, viewports.len())
        .into_iter()
        .map(|base| base.overlay.iter().map(|wire| wire.points.len()).sum())
        .collect();
    // A larger drawing scale spaces the fence's dashes further apart: fewer
    // of them along the same line.
    assert!(walks[0] > walks[1] && walks[1] > walks[2], "{walks:?}");
}

#[test]
fn each_viewport_draws_the_fence_walked_at_its_own_scale() {
    // Six scales: the viewports' sets come out with neighbouring content
    // ids. The key of the overlay cache told those apart only above the
    // lowest bit, so two viewports shared one overlay, and the one further
    // out drew the fence walked at the other's scale: its dashes ran into
    // one line.
    let Site { scene, viewports, .. } = site_with(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 25.0, 32.0, None);
    let primitive = frame(&scene);
    let walk = |wires: &[WireModel]| -> Vec<usize> {
        wires.iter().filter(|wire| wire.follows_scale()).map(|wire| wire.points.len()).collect()
    };
    let mut checked = 0;
    for viewport in &primitive.viewports {
        let Some(base) = viewport.arena_base.as_ref() else {
            continue;
        };
        let own = viewport.wires.upgrade().expect("the viewport's set is alive");
        assert!(!walk(&own).is_empty(), "viewport {checked} walks the fence");
        assert_eq!(walk(&base.overlay), walk(&own), "viewport {checked}: the overlay's walk is not its own");
        checked += 1;
    }
    assert_eq!(checked, viewports.len(), "every model viewport draws from the base");
}

#[test]
fn a_moved_reference_keeps_its_fence_out_of_the_base() {
    let Site {
        mut scene,
        reference,
        viewports,
    } = site();
    let _ = frame(&scene);
    scene.set_current_layout("Model".to_string());
    let Some(EntityType::Insert(mut insert)) = scene.session.document.get_entity(reference).cloned() else {
        panic!("the reference");
    };
    insert.insert_point = Vector3::new(3.0, 0.0, 0.0);
    assert!(scene.update_entity(EntityType::Insert(insert)));
    scene.set_current_layout("Sheet".to_string());
    let primitive = frame(&scene);
    for (index, base) in arena_bases(&primitive, viewports.len()).into_iter().enumerate() {
        let wires = base.wires.upgrade().expect("the base is alive");
        assert_eq!(shown_on(&wires, "FENCE_L", reference), 0, "viewport {index}");
        if let Some((_, patch)) = &base.patch {
            for run in patch.runs.values() {
                assert_eq!(
                    shown_on(run, "FENCE_L", reference),
                    0,
                    "viewport {index}: the patch brings no walk into the base"
                );
            }
        }
        assert!(shown_on(&base.overlay, "FENCE_L", reference) > 0, "viewport {index}");
        assert_eq!(shown_on(&base.overlay, "PLAIN", reference), 0, "viewport {index}");
    }
}

#[test]
fn the_viewports_share_the_reference_plain_lines_with_the_base() {
    // Each viewport's set tessellates the reference again for its own scale,
    // walks and plain lines alike. The plain lines come out the same as the
    // base's: held twice, they made a sheet look heavier than the idle
    // budget, and every layout switch then dropped all the views.
    let Site {
        scene,
        reference,
        viewports,
    } = site();
    let primitive = frame(&scene);
    let base = arena_bases(&primitive, viewports.len())[0].wires.upgrade().expect("the base is alive");
    let plain = |wire: &&WireModel| {
        !wire.follows_scale()
            && layer_of(wire) == "PLAIN"
            && Scene::handle_from_wire_name(&wire.name) == Some(reference)
    };
    let base_plain: Vec<&WireModel> = base.iter().filter(plain).collect();
    assert!(!base_plain.is_empty());
    let sets = scene.tessellation.resident_wire_sets.borrow();
    let mut holders = 0;
    for (key, set) in sets.iter() {
        let set_plain: Vec<&WireModel> = set.wires.iter().filter(plain).collect();
        if set_plain.is_empty() {
            // The sheet's own set: it draws the viewports, not the model.
            continue;
        }
        holders += 1;
        assert_eq!(set_plain.len(), base_plain.len(), "set {key:x}");
        for (index, (ours, theirs)) in set_plain.iter().zip(&base_plain).enumerate() {
            assert!(
                std::sync::Arc::ptr_eq(&ours.geom, &theirs.geom),
                "set {key:x}: plain wire {index} holds a geometry of its own"
            );
        }
    }
    assert!(holders > 1, "the base and the viewports' sets draw the reference");
}

#[test]
fn the_shared_plain_lines_count_once_against_the_idle_budget() {
    let Site {
        scene,
        reference,
        viewports,
    } = site();
    let primitive = frame(&scene);
    let base = arena_bases(&primitive, viewports.len())[0].wires.upgrade().expect("the base is alive");
    let plain: usize = base
        .iter()
        .filter(|wire| {
            !wire.follows_scale()
                && layer_of(wire) == "PLAIN"
                && Scene::handle_from_wire_name(&wire.name) == Some(reference)
        })
        .map(|wire| wire.geom.estimated_bytes())
        .sum();
    // The sets that draw the reference: the base and the viewports', not the
    // sheet's own.
    let holders = scene
        .tessellation
        .resident_wire_sets
        .borrow()
        .values()
        .filter(|set| {
            set.wires
                .iter()
                .any(|wire| Scene::handle_from_wire_name(&wire.name) == Some(reference))
        })
        .count();
    let per_set = scene.retained_view_bytes();
    let once = scene.retained_view_bytes_shared_once();
    assert!(plain > 0 && holders > 1);
    assert!(
        per_set - once >= plain * (holders - 1),
        "{holders} sets hold the plain lines once: {per_set} per set, {once} once, plain {plain}"
    );
}

/// #5862: a zoom at one annotation scale walks the linetypes again and leaves
/// alone a reference that is there only for its annotative members.
#[test]
fn a_zoom_leaves_a_reference_without_walks_alone() {
    let Site {
        mut scene,
        reference,
        viewports,
    } = site_with(&[1.0], 50.0, 60.0, None);
    let layer = "NOTES_L";
    add_layer(&mut scene, layer);
    let mut text = document::entities::Text::with_value("NOTE", Vector3::new(0.0, 70.0, 0.0));
    text.height = 2.0;
    scene.define_block_raw(
        "NOTES",
        Vector3::ZERO,
        (0..3000)
            .map(|index| member(Handle::NULL, 80.0 + f64::from(index), layer, "Continuous"))
            .chain([EntityType::Text(Box::new(text))])
            .collect(),
    );
    let document = &mut scene.session.document;
    let one = crate::scene::annotative::ensure_scale_object(document, &document::objects::Scale::new("1:1", 1.0, 1.0));
    let member = document
        .entities()
        .find(|entity| matches!(entity, EntityType::Text(text) if text.value == "NOTE"))
        .unwrap()
        .common()
        .handle;
    assert!(crate::scene::annotative::create_annotation_context(document, member, one));
    let notes = document
        .add_entity(EntityType::Insert(Box::new(Insert::new("NOTES", Vector3::ZERO))))
        .unwrap();
    let viewport = viewports[0];
    document.set_viewport_annotation_scale(viewport, one);
    scene.bump_geometry();
    *scene.caches.dependency_index_cache.borrow_mut() = Some(std::sync::Arc::new(scene.rebuild_dependency_index()));
    let changes = |scene: &Scene| scene.caches.dependency_index_cache.borrow().as_ref().unwrap().annotation_wires.render_count();
    assert_eq!(changes(&scene), 2, "both references follow the scale");

    {
        // Even with every walk clipped away, the fence's reference is drawn
        // again at a new scale: it may show some there.
        let index = scene.caches.dependency_index_cache.borrow().clone().unwrap();
        assert_eq!(index.linetype_wires.renders().collect::<Vec<_>>(), [reference]);
    }

    let run = |scene: &Scene, handle: Handle| -> Vec<WireModel> {
        let set = scene.model_wires_for_viewport_arc(viewport, 0.0).wires;
        set.iter().filter(|wire| Scene::handle_from_wire_name(&wire.name) == Some(handle)).cloned().collect()
    };
    let parts = |scene: &Scene| -> Vec<u64> {
        arena_bases(&frame(scene), 1)[0].overlay_parts.iter().map(|part| part.key).collect()
    };
    let (notes_before, site_before, parts_before) = (run(&scene, notes), run(&scene, reference), parts(&scene));
    assert!(!notes_before.is_empty() && !parts_before.is_empty());
    let tessellated = scene.tessellation.resident_patch_tessellated.get();

    if let Some(EntityType::Viewport(shown)) = scene.session.document.get_entity_mut(viewport) {
        shown.view_height *= 3.0;
        shown.custom_scale /= 3.0;
    }
    let (notes_after, site_after) = (run(&scene, notes), run(&scene, reference));
    assert_eq!(scene.tessellation.resident_patch_tessellated.get() - tessellated, 1, "the fence's reference alone");
    assert!(notes_before.iter().zip(&notes_after).all(|(a, b)| std::sync::Arc::ptr_eq(&a.geom, &b.geom)));
    let walked = |run: &[WireModel]| run.iter().filter(|wire| wire.follows_scale()).map(|wire| wire.points.len()).sum::<usize>();
    assert!(walked(&site_after) < walked(&site_before), "the fence is walked at the new scale");
    // Its part of the overlay is the one on the graphics card already.
    assert!(parts(&scene).iter().any(|key| parts_before.contains(key)));

    // Back on the Model tab, nothing the viewports drew is held.
    scene.set_current_layout("Model".to_string());
    scene.discard_idle_view_caches();
    assert!(scene.caches.overlay_cache.borrow().is_empty());
    assert!(scene.tessellation.walks_ahead.borrow().is_empty());
}

/// The strokes object snaps find in an annotative hatch are its pattern at the
/// displayed scale, so a scale change has to reach them, and only while there
/// are strokes.
#[test]
fn an_annotative_hatch_follows_the_scale_while_snaps_reach_its_strokes() {
    let mut scene = Scene::new();
    let document = &mut scene.session.document;
    let one = crate::scene::annotative::ensure_scale_object(document, &document::objects::Scale::new("1:1", 1.0, 1.0));
    let hatch = document.add_entity(EntityType::Hatch(Box::new(document::entities::Hatch::new()))).unwrap();
    assert!(crate::scene::annotative::create_annotation_context(document, hatch, one));
    let follows = |scene: &Scene| scene.rebuild_dependency_index().annotation_wires.renders().any(|handle| handle == hatch);
    assert!(!follows(&scene));
    scene.display_settings.display_options.hatch_osnap = true;
    assert!(follows(&scene));
}
