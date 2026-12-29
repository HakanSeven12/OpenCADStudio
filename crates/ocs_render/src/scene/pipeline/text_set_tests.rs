use super::*;
use crate::scene::{Camera, EntityType};
use document::entities::{Insert, Line, Text};
use document::types::{Color, Vector3};

/// Enough texts for several chunks.
const TEXTS: usize = 3000;

fn text(value: &str, x: f64, y: f64) -> EntityType {
    let mut text = Text::with_value(value, Vector3::new(x, y, 0.0));
    text.height = 1.0;
    EntityType::Text(Box::new(text))
}

fn drawing() -> (Scene, Vec<Handle>) {
    let mut scene = Scene::new();
    let handles = (0..TEXTS)
        .map(|index| {
            let (x, y) = ((index % 60) as f64 * 10.0, (index / 60) as f64 * 10.0);
            scene.add_entity(EntityType::Line(Line::from_points(
                Vector3::new(x, y, 0.0),
                Vector3::new(x + 5.0, y, 0.0),
            )));
            scene.add_entity(text(&format!("tree {index}"), x, y))
        })
        .collect();
    (scene, handles)
}

fn change(scene: &mut Scene, handle: Handle, edit: impl FnOnce(&mut Text)) {
    let Some(EntityType::Text(mut text)) = scene.session.document.get_entity(handle).cloned()
    else {
        panic!("a text");
    };
    edit(&mut text);
    scene.update_entity(EntityType::Text(text));
}

/// The text a frame of the model draws, and the same gathered from nothing.
fn drawn_and_whole(scene: &Scene) -> (Arc<TextSet>, Arc<TextSet>) {
    let wires = scene.model_tile_wires_arc(0, &Camera::default(), 1.0, 1.0);
    let content = scene.tessellation.last_model_wire_gen.get();
    let depths = scene.draw_depth_map();
    (
        scene.gather_text_verts(&wires.wires, content, 7, &depths),
        TextSet::gather(&wires.wires, None, &depths, None),
    )
}

fn assert_same_glyphs(drawn: &TextSet, whole: &TextSet, step: &str) {
    let bytes = |set: &TextSet| {
        bytemuck::cast_slice::<_, u8>(&set.vertices().copied().collect::<Vec<_>>()).to_vec()
    };
    assert!(
        bytes(drawn) == bytes(whole),
        "{step}: not the glyphs of the whole drawing in its order"
    );
}

/// Every edit of one text gathered (and uploaded) the glyphs of all texts.
#[test]
fn an_edit_of_one_text_gathers_only_its_chunk() {
    let (mut scene, handles) = drawing();
    let (mut before, whole) = drawn_and_whole(&scene);
    assert!(
        before.chunks.len() > 4,
        "several chunks to tell apart: {}",
        before.chunks.len()
    );
    assert_same_glyphs(&before, &whole, "opened");
    type Edit = Box<dyn FnOnce(&mut Scene)>;
    let (first, middle) = (handles[1], handles[TEXTS / 2]);
    let edits: Vec<(&str, Edit)> = vec![
        (
            "moved",
            Box::new(move |scene| change(scene, middle, |text| text.insertion_point.x += 0.1)),
        ),
        (
            "longer",
            Box::new(move |scene| {
                change(scene, middle, |text| {
                    text.value = "a much longer note".into()
                })
            }),
        ),
        (
            "shorter",
            Box::new(move |scene| change(scene, first, |text| text.value = "x".into())),
        ),
        (
            "no text left",
            Box::new(move |scene| change(scene, first, |text| text.value = " ".into())),
        ),
        (
            "text again",
            Box::new(move |scene| change(scene, first, |text| text.value = "back".into())),
        ),
        (
            "recoloured",
            Box::new(move |scene| {
                change(scene, middle, |text| text.common.color = Color::Index(1))
            }),
        ),
        (
            "erased",
            Box::new(move |scene| scene.erase_entities(&[middle])),
        ),
        (
            "added",
            Box::new(|scene| {
                scene.add_entity(text("new", 5.0, 5.0));
            }),
        ),
    ];
    for (step, edit) in edits {
        edit(&mut scene);
        let (after, whole) = drawn_and_whole(&scene);
        assert_same_glyphs(&after, &whole, step);
        let kept = after
            .chunks
            .iter()
            .filter(|chunk| before.chunks.iter().any(|held| Arc::ptr_eq(held, chunk)))
            .count();
        assert!(
            kept + 2 >= before.chunks.len(),
            "{step}: kept {kept} of {} chunks",
            before.chunks.len()
        );
        before = after;
    }
}

/// HATCHTOBACK names the objects it moves as edited and drops the depths: all
/// of them are assigned anew, those of texts nobody edited too.
#[test]
fn a_new_draw_order_gathers_the_texts_nobody_edited() {
    let (mut scene, _) = drawing();
    drawn_and_whole(&scene);
    put_the_last_line_at_the_back(&mut scene);
    let (drawn, whole) = drawn_and_whole(&scene);
    assert_same_glyphs(&drawn, &whole, "another object moved to the back");
}

fn put_the_last_line_at_the_back(scene: &mut Scene) {
    use document::objects::{ObjectType, SortEntitiesTable};
    let line = scene
        .session
        .document
        .entities()
        .filter(|entity| matches!(entity, EntityType::Line(_)))
        .last()
        .map(|entity| entity.common().handle)
        .expect("a line");
    let block = scene.model_space_block_handle();
    let mut order = SortEntitiesTable::for_block(block);
    order.handle = scene.session.document.allocate_handle();
    order.add_entry(line, Handle::new(1));
    scene
        .session
        .document
        .objects
        .insert(order.handle, ObjectType::SortEntitiesTable(order));
    scene.bump_entities(&[(line, crate::scene::ChangeKind::Modified)]);
    scene.invalidate_draw_depth();
}

/// Texts that grow move to the end of the wires, one after another: the end is
/// cut into chunks as it grows, and the order stays that of the wires.
#[test]
fn many_edits_keep_the_chunks_small_and_in_order() {
    let (mut scene, handles) = drawing();
    drawn_and_whole(&scene);
    for (index, &handle) in handles.iter().enumerate().step_by(2) {
        change(&mut scene, handle, |text| {
            text.value = format!("a longer note with number {index}")
        });
        scene.add_entity(text("another", index as f64, -10.0));
        if index % 100 == 0 {
            let (drawn, whole) = drawn_and_whole(&scene);
            assert_same_glyphs(&drawn, &whole, "grown");
        }
    }
    let (drawn, whole) = drawn_and_whole(&scene);
    assert_same_glyphs(&drawn, &whole, "grown");
    let largest = drawn
        .chunks
        .iter()
        .map(|chunk| chunk.vertices.len())
        .max()
        .unwrap();
    assert!(largest < 2 * CHUNK_CORNERS, "a chunk of {largest} corners");
}

/// The text of blocks is uploaded apart: an edit of a plain text leaves it.
#[test]
fn an_edit_of_a_text_leaves_the_block_text() {
    let mut scene = Scene::new();
    scene
        .define_block_from_owned_entities(
            vec![text("in a block", 0.0, 0.0)],
            "NOTE",
            glam::DVec3::ZERO,
        )
        .expect("the definition is created");
    let plain = scene.add_entity(text("plain", 0.0, 0.0));
    let reference = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
        "NOTE",
        Vector3::new(20.0, 0.0, 0.0),
    ))));
    // Without a patch the whole set is new, its block text with it.
    let block_text_changed = |scene: &Scene| {
        drop(scene.model_tile_wires_arc(0, &Camera::default(), 1.0, 1.0));
        let content = scene.tessellation.last_model_wire_gen.get();
        scene
            .model_wire_patch_for(content)
            .is_none_or(|(_, patch)| patch.text_pass_changed)
    };
    block_text_changed(&scene);
    change(&mut scene, plain, |text| text.value = "changed".into());
    assert!(
        !block_text_changed(&scene),
        "a plain text places no block text"
    );
    scene.erase_entities(&[reference]);
    assert!(
        block_text_changed(&scene),
        "the text of the block goes with its reference"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a GPU adapter"]
fn an_edit_of_one_text_uploads_only_its_chunk() {
    use super::super::text_gpu::upload_set;
    use iced::futures::executor::block_on;
    use iced::wgpu;

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let (mut scene, handles) = drawing();
    let before = upload_set(&device, &queue, &drawn_and_whole(&scene).0, &[]);
    change(&mut scene, handles[TEXTS / 2], |text| {
        text.insertion_point.x += 0.1
    });
    let after = upload_set(&device, &queue, &drawn_and_whole(&scene).0, &before);
    let made = after
        .iter()
        .zip(&before)
        .filter(|(after, before)| after.buffers[0].vertex_buffer != before.buffers[0].vertex_buffer)
        .count();
    assert_eq!(
        (after.len(), made),
        (before.len(), 1),
        "one chunk of the set is uploaded again"
    );
}
