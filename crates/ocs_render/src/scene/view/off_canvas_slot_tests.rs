//! A layout viewport that a zoom or a pan of the sheet leaves off the canvas
//! is out of every frame (`viewport_data_for` drops it), so its GPU slot goes
//! idle. It comes back with the next zoom or pan: while the device is healthy
//! its slot keeps what the viewport draws with and gives back only its render
//! targets.
//!
//! The GPU tests prepare frames as the paper canvas does, without drawing
//! them. The GPU error count is process-wide and any change of it makes a
//! frame release idle slots after two frames: run them alone,
//! `cargo test -p ocs_render --lib off_canvas -- --ignored --test-threads=1`.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use document::entities::{Insert, Line, Viewport, ViewportRenderMode};
use document::tables::Layer;
use document::types::Vector3;
use document::{EntityType, Handle};
use iced::futures::executor::block_on;
use iced::wgpu;

use super::Primitive;
use crate::scene::pipeline::{gpu_errors_seen, MultiPipeline, Pipeline};
use crate::scene::Scene;

/// The canvas every frame is built for, at a device scale of 1.
const CANVAS: iced::Rectangle = iced::Rectangle {
    x: 0.0,
    y: 0.0,
    width: 800.0,
    height: 400.0,
};

/// More rendered frames than the 64 after which `release_idle_slots` lets a
/// slot nobody draws go.
const PAST_THE_IDLE_LIMIT: usize = 70;

fn line_on(layer: &str, y: f64) -> EntityType {
    let mut line = Line::from_points(Vector3::new(0.0, y, 0.0), Vector3::new(1.0, y, 0.0));
    line.common.layer = layer.to_string();
    EntityType::Line(line)
}

/// A 40 x 40 viewport of the sheet centred on (`x`, 0) that shows 4 units of
/// the model around (0.5, 0.5) and freezes `frozen`.
fn viewport_at(scene: &mut Scene, x: f64, frozen: Vec<Handle>) -> Handle {
    let mut viewport = Viewport::new();
    viewport.center = Vector3::new(x, 0.0, 0.0);
    viewport.width = 40.0;
    viewport.height = 40.0;
    viewport.view_target = Vector3::new(0.5, 0.5, 0.0);
    viewport.view_height = 4.0;
    viewport.frozen_layers = frozen;
    scene.add_entity(EntityType::Viewport(Box::new(viewport)))
}

/// A sheet with two viewports side by side, centred on x = -30 and x = 30,
/// over a model of two lines. Both show the same view, so the right one draws
/// the wire arena the left one's slot builds and owns none. Returns the right
/// one.
fn two_viewports_side_by_side() -> (Scene, Handle) {
    let mut scene = Scene::new();
    scene.add_entity(line_on("0", 0.0));
    scene.add_entity(line_on("0", 1.0));
    scene
        .session
        .document
        .add_layout("Sheet")
        .expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    viewport_at(&mut scene, -30.0, Vec::new());
    let right = viewport_at(&mut scene, 30.0, Vec::new());
    (scene, right)
}

/// A sheet over a model that holds a reference on REF to a block drawing a
/// line on GREEN and one on layer 0, three references to a block drawn on
/// layer 0 alone (a definition referenced more than once is drawn instanced,
/// from the block uploads), and a line on a locked layer. A locked layer's
/// objects leave the base the viewports share for each one's overlay, so both
/// viewports draw that base: the left one as it is, the right one freezing
/// GREEN, with block, circle and ellipse uploads of its own that leave out
/// what it freezes. Returns the right one.
fn a_plain_and_a_freezing_viewport() -> (Scene, Handle) {
    let mut scene = Scene::new();
    for name in ["REF", "GREEN", "LOCKED"] {
        let mut layer = Layer::new(name);
        layer.handle = scene.session.document.allocate_handle();
        layer.flags.locked = name == "LOCKED";
        scene.session.document.layers.add(layer).unwrap();
    }
    let green = scene.session.document.layers.get("GREEN").unwrap().handle;
    scene
        .define_block_from_owned_entities(
            vec![line_on("GREEN", 0.0), line_on("0", 1.0)],
            "INNER",
            glam::DVec3::ZERO,
        )
        .expect("the definition is created");
    let mut placed = Insert::new("INNER", Vector3::ZERO);
    placed.common.layer = "REF".into();
    scene.add_entity(EntityType::Insert(Box::new(placed)));
    scene
        .define_block_from_owned_entities(
            vec![line_on("0", 0.0), line_on("0", 0.25)],
            "PLAIN",
            glam::DVec3::ZERO,
        )
        .expect("the definition is created");
    for x in [0.0, 0.5, 1.0] {
        scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "PLAIN",
            Vector3::new(x, 1.5, 0.0),
        ))));
    }
    scene.add_entity(line_on("LOCKED", -1.0));
    scene
        .session
        .document
        .add_layout("Sheet")
        .expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    viewport_at(&mut scene, -30.0, Vec::new());
    let freezing = viewport_at(&mut scene, 30.0, vec![green]);
    (scene, freezing)
}

/// The whole sheet on the canvas: paper -60..60 x -30..30 over 800 x 400 px,
/// 6.7 px a unit. The viewports (x -50..-10 and 10..50, y -20..20) both show,
/// each on 267 x 267 px.
fn show_both(scene: &Scene) {
    scene.view_state.camera.borrow_mut().fit_to_bounds(
        glam::Vec3::new(-60.0, -30.0, 0.0),
        glam::Vec3::new(60.0, 30.0, 0.0),
        2.0,
    );
}

/// Zoomed in on the left viewport: paper -50..-10 x -10..10 over the canvas,
/// 20 px a unit around x = -30. The left viewport spans the canvas; the right
/// one starts at x = (10 + 30 + 20) / 40 * 800 = 1200 px, 400 px past the
/// canvas' right edge (`viewport_screen_rect`), so `viewport_data_for` leaves
/// it out of the frame.
fn zoom_to_left(scene: &Scene) {
    scene.view_state.camera.borrow_mut().fit_to_bounds(
        glam::Vec3::new(-50.0, -10.0, 0.0),
        glam::Vec3::new(-10.0, 10.0, 0.0),
        2.0,
    );
}

/// The key of `viewport`'s GPU slot, as the frame's `ViewportData` carries it.
fn slot_key(scene: &Scene, viewport: Handle) -> u64 {
    let instance = scene
        .active_viewports(CANVAS.width, CANVAS.height, ViewportRenderMode::Wireframe2D)
        .into_iter()
        .find(|instance| instance.handle == viewport && !instance.paper_sheet)
        .expect("the viewport is on the sheet");
    scene.render_instance_id(&instance)
}

/// One frame of the current layout, as the canvas builds it.
fn build_frame(scene: &Scene) -> Primitive {
    scene.build_viewports(
        CANVAS,
        ViewportRenderMode::Wireframe2D,
        None,
        false,
        false,
        [1.0; 4],
    )
}

/// A device, the viewport slots the canvas keeps on it, and a validation
/// scope over everything done on it.
struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: MultiPipeline,
    validation: wgpu::ErrorScopeGuard,
    errors_at_start: usize,
}

impl Gpu {
    fn new() -> Self {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("GPU adapter");
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .expect("GPU device");
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut pipeline =
            MultiPipeline::new_headless(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);
        // `new_headless` starts from no error, and the count is process-wide:
        // one an earlier test left would make every frame recover from it,
        // and a recovering frame lets idle slots go after two frames.
        let errors_at_start = gpu_errors_seen();
        pipeline.gpu_error_epoch = errors_at_start;
        Self {
            device,
            queue,
            pipeline,
            validation,
            errors_at_start,
        }
    }

    /// Build and prepare one frame, and count it as drawn, as `render_inner`
    /// does: the slot clock counts drawn frames.
    fn frame(&mut self, scene: &Scene) -> Primitive {
        let primitive = build_frame(scene);
        primitive.prepare_inner(
            &mut self.pipeline,
            &self.device,
            &self.queue,
            &CANVAS,
            iced::Size::new(800, 400),
            1.0,
            false,
        );
        self.pipeline.frame_rendered.store(true, Ordering::Relaxed);
        self.queue.submit([]);
        primitive
    }

    fn finish(self) {
        self.queue.submit([]);
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        assert!(
            block_on(self.validation.pop()).is_none(),
            "GPU validation failed"
        );
        assert_eq!(
            gpu_errors_seen(),
            self.errors_at_start,
            "another device of this process reported errors meanwhile: run these tests alone"
        );
    }
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_viewport_zoomed_off_the_sheet_keeps_what_it_draws_with() {
    let mut gpu = Gpu::new();
    let (mut scene, right) = two_viewports_side_by_side();
    let key = slot_key(&scene, right);

    show_both(&scene);
    for _ in 0..2 {
        assert_eq!(
            gpu.frame(&scene).viewports.len(),
            3,
            "the sheet and the two viewports"
        );
    }
    let slot = gpu.pipeline.slot_by_instance[&key];
    let shown = &gpu.pipeline.inners[slot];
    // It draws the arena of the left viewport's slot and owns none: on main no
    // seat among the idle slots kept for their arena holds it.
    assert!(
        shown.wire_borrowed,
        "the right viewport draws the left one's wire arena"
    );
    let text = shown
        .cached_text_source
        .clone()
        .expect("the right viewport's text was uploaded");
    let arena = shown.cached_arena_id;
    assert_ne!(
        arena,
        u64::MAX,
        "the right viewport's wires follow the arena's content"
    );

    zoom_to_left(&scene);
    for frame in 0..PAST_THE_IDLE_LIMIT {
        assert_eq!(
            gpu.frame(&scene).viewports.len(),
            2,
            "zoomed frame {frame}: the sheet and the left viewport only"
        );
    }
    // The viewport keeps its slot (on main as well: a release leaves the
    // slot's key alone)...
    assert_eq!(gpu.pipeline.slot_by_instance.get(&key), Some(&slot));
    let off = &gpu.pipeline.inners[slot];
    assert_eq!(off.slot_id, key);
    // ...and what it draws with. On main the 64th zoomed frame released the
    // whole slot (`release_heavy_resources`), whose `forget_cached_keys`
    // dropped these: the next zoom out rebuilt all of it.
    assert!(
        off.cached_text_source
            .as_ref()
            .is_some_and(|kept| Arc::ptr_eq(kept, &text)),
        "the text the right viewport uploaded is still its slot's"
    );
    assert!(
        off.cached_hatch_source.is_some(),
        "the slot still knows the fills it uploaded"
    );
    assert_eq!(
        off.cached_arena_id, arena,
        "the slot still draws the left viewport's arena"
    );

    // Back on the canvas at the very placement it last drew at, it draws again
    // instead of blitting the empty texture its targets came back as.
    show_both(&scene);
    assert_eq!(
        gpu.frame(&scene).viewports.len(),
        3,
        "the sheet and the two viewports"
    );
    let back = &gpu.pipeline.inners[slot];
    assert!(
        !back.skip_geometry,
        "a slot that gave back its targets draws its next frame"
    );
    assert_ne!(back.render_sig, u64::MAX);
    assert!(
        !back.gpu_wires.is_empty(),
        "its draw ranges over the left viewport's arena are culled again"
    );

    // Control: with the Model on screen no layout leaves the viewport off the
    // canvas, and its idle slot goes after 64 frames, as on main.
    scene.set_current_layout("Model".to_string());
    for _ in 0..PAST_THE_IDLE_LIMIT {
        gpu.frame(&scene);
    }
    assert!(
        gpu.pipeline.inners[slot].cached_text_source.is_none(),
        "a slot that no layout on screen leaves off the canvas is released whole"
    );
    gpu.finish();
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_viewport_freezing_a_layer_keeps_its_own_block_uploads_off_the_sheet() {
    let mut gpu = Gpu::new();
    let (scene, freezing) = a_plain_and_a_freezing_viewport();
    let key = slot_key(&scene, freezing);

    show_both(&scene);
    gpu.frame(&scene);
    let (content, overlay) = {
        let frame = gpu.frame(&scene);
        assert_eq!(frame.viewports.len(), 3, "the sheet and the two viewports");
        let data = frame
            .viewports
            .iter()
            .find(|viewport| viewport.instance_id == key)
            .expect("the right viewport is in the frame");
        let base = data
            .arena_base
            .as_ref()
            .expect("the viewports draw a shared base: the locked line is in each one's overlay");
        assert!(
            base.hidden.is_some(),
            "the right viewport leaves GREEN out of the base"
        );
        (data.wire_content_id, base.overlay_id)
    };
    let slot = gpu.pipeline.slot_by_instance[&key];
    let shown = &gpu.pipeline.inners[slot];
    // It draws the base arena of the left viewport's slot and owns none (on
    // main no seat holds it), but its block uploads are its own.
    assert!(
        shown.wire_borrowed,
        "the right viewport draws the left one's base arena"
    );
    assert!(
        shown.analytic_own,
        "the right viewport's block uploads are its own"
    );
    assert!(
        !shown.gpu_block_wires.is_empty(),
        "the block referenced three times is drawn instanced"
    );
    assert_eq!(shown.overlay_id, overlay);
    let blocks = Arc::clone(&shown.gpu_block_wires);
    let analytic_key = shown.analytic_key;
    // On main the 64th zoomed frame releases the whole slot: its block uploads
    // become an empty list (`release_heavy_resources`), `analytic_own` is
    // cleared and `analytic_key` and `overlay_id` forgotten (u64::MAX, by
    // `forget_cached_keys`), so the next zoom out builds them again.
    let kept = |inner: &Pipeline, when: &str| {
        assert!(
            Arc::ptr_eq(&inner.gpu_block_wires, &blocks),
            "{when}: the right viewport's own block uploads are kept"
        );
        assert!(inner.analytic_own, "{when}: and still known as its own");
        assert_eq!(
            inner.analytic_key, analytic_key,
            "{when}: with the key they were built for"
        );
        assert_eq!(inner.overlay_id, overlay, "{when}: as is its overlay");
    };

    zoom_to_left(&scene);
    for frame in 0..PAST_THE_IDLE_LIMIT {
        assert_eq!(
            gpu.frame(&scene).viewports.len(),
            2,
            "zoomed frame {frame}: the sheet and the left viewport only"
        );
    }
    kept(&gpu.pipeline.inners[slot], "off the canvas");

    show_both(&scene);
    {
        let frame = gpu.frame(&scene);
        let data = frame
            .viewports
            .iter()
            .find(|viewport| viewport.instance_id == key)
            .expect("the right viewport is back in the frame");
        // The scene still holds the view's own set and the same base: what the
        // slot kept is what the viewport draws.
        assert_eq!(
            data.wire_content_id, content,
            "the scene kept the right viewport's own wires"
        );
        assert_eq!(
            data.arena_base.as_ref().map(|base| base.overlay_id),
            Some(overlay)
        );
    }
    kept(&gpu.pipeline.inners[slot], "back on the canvas");
    gpu.finish();
}

/// A frame of a layout names, by the key of their GPU slots, the content
/// viewports it leaves off the canvas: the slots that keep their uploads.
#[test]
fn a_frame_names_the_viewports_it_leaves_off_the_canvas() {
    let (mut scene, right) = two_viewports_side_by_side();
    let key = slot_key(&scene, right);
    let frame_of = |scene: &Scene| {
        let frame = build_frame(scene);
        (frame.viewports.len(), frame.off_canvas.clone())
    };

    show_both(&scene);
    assert_eq!(
        frame_of(&scene),
        (3, Vec::new()),
        "the sheet and both viewports, none left off"
    );

    zoom_to_left(&scene);
    assert_eq!(
        frame_of(&scene),
        (2, vec![key]),
        "the sheet and the left viewport; the right one is left off"
    );

    // The Model shows no layout viewport to leave off.
    scene.set_current_layout("Model".to_string());
    let (_, off_canvas) = frame_of(&scene);
    assert!(off_canvas.is_empty(), "{off_canvas:x?}");
}

/// Zoomed in on the right viewport: paper 10..50 x -10..10 over the canvas.
/// The left viewport ends at x = (-10 - 10) * 20 = -400 px, off the canvas.
fn zoom_to_right(scene: &Scene) {
    scene.view_state.camera.borrow_mut().fit_to_bounds(
        glam::Vec3::new(10.0, -10.0, 0.0),
        glam::Vec3::new(50.0, 10.0, 0.0),
        2.0,
    );
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_viewport_off_the_sheet_that_hands_its_arena_over_keeps_no_range_over_it() {
    let mut gpu = Gpu::new();
    let (mut scene, freezing) = a_plain_and_a_freezing_viewport();
    // A model line to erase later, added before any frame is drawn.
    scene.set_current_layout("Model".to_string());
    let erased = scene.add_entity(line_on("0", 3.0));
    scene.set_current_layout("Sheet".to_string());
    let plain = scene
        .active_viewports(CANVAS.width, CANVAS.height, ViewportRenderMode::Wireframe2D)
        .into_iter()
        .find(|instance| !instance.paper_sheet && instance.handle != freezing)
        .expect("the plain viewport is on the sheet")
        .handle;
    let (owner_key, borrower_key) = (slot_key(&scene, plain), slot_key(&scene, freezing));

    show_both(&scene);
    gpu.frame(&scene);
    gpu.frame(&scene);
    let owner = gpu.pipeline.slot_by_instance[&owner_key];
    let borrower = gpu.pipeline.slot_by_instance[&borrower_key];
    assert!(
        gpu.pipeline.inners[borrower].wire_borrowed,
        "the freezing viewport draws the plain one's base arena"
    );

    // Zoomed in on the freezing viewport, it goes on drawing that arena from
    // the plain viewport's slot, which keeps it off the canvas.
    zoom_to_right(&scene);
    for _ in 0..PAST_THE_IDLE_LIMIT {
        gpu.frame(&scene);
    }
    assert!(
        gpu.pipeline.inners[owner].wire_arena.is_some(),
        "the plain viewport's slot keeps its arena"
    );

    // An edit patches the base: the freezing viewport's slot takes the arena
    // over from the slot no frame draws, and patches it forward.
    scene.erase_entities(&[erased]);
    gpu.frame(&scene);
    let taken = &gpu.pipeline.inners[borrower];
    assert!(
        taken.wire_arena.is_some() && !taken.wire_borrowed,
        "the freezing viewport's slot owns the arena now"
    );
    let donor = &gpu.pipeline.inners[owner];
    assert!(donor.wire_arena.is_none(), "the arena was handed over");
    // Its ranges over that arena would keep it on the device as long as the
    // plain viewport stays off the canvas, after the new owner rebuilds it.
    assert!(
        donor.gpu_wires.is_empty(),
        "the slot that handed its arena over keeps no range over it"
    );
    gpu.finish();
}

#[test]
#[ignore = "requires a GPU adapter"]
fn after_an_edit_a_viewport_off_the_sheet_goes_as_before() {
    let mut gpu = Gpu::new();
    let (mut scene, right) = two_viewports_side_by_side();
    // A model line to erase later, added before any frame is drawn.
    scene.set_current_layout("Model".to_string());
    let erased = scene.add_entity(line_on("0", 3.0));
    scene.set_current_layout("Sheet".to_string());
    let key = slot_key(&scene, right);

    show_both(&scene);
    gpu.frame(&scene);
    gpu.frame(&scene);
    let slot = gpu.pipeline.slot_by_instance[&key];
    zoom_to_left(&scene);
    for _ in 0..PAST_THE_IDLE_LIMIT {
        gpu.frame(&scene);
    }
    assert!(
        gpu.pipeline.inners[slot].cached_text_source.is_some(),
        "off the canvas, the right viewport keeps its uploads"
    );

    // After an edit, whose changes it would rebuild when it comes back anyway,
    // it goes 64 frames later, as when it was on no layout.
    scene.erase_entities(&[erased]);
    for _ in 0..PAST_THE_IDLE_LIMIT {
        gpu.frame(&scene);
    }
    assert!(
        gpu.pipeline.inners[slot].cached_text_source.is_none(),
        "after an edit, a viewport off the canvas gives its uploads back"
    );
    gpu.finish();
}

/// The instances of block text bake the draw depth of the reference that
/// places it. An edit of a plain text leaves them; a new draw order
/// (HATCHTOBACK names only the hatches as edited) moves the depth of
/// references nobody edited.
#[test]
#[ignore = "requires a GPU adapter"]
fn block_text_is_uploaded_again_when_the_draw_order_is_new() {
    let text = |value: &str| {
        let mut text = document::entities::Text::with_value(value, Vector3::ZERO);
        text.height = 1.0;
        text
    };
    let mut scene = Scene::new();
    scene
        .define_block_from_owned_entities(
            vec![EntityType::Text(Box::new(text("in a block")))],
            "NOTE",
            glam::DVec3::ZERO,
        )
        .expect("the definition is created");
    for x in [0.0, 20.0] {
        scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "NOTE",
            Vector3::new(x, 5.0, 0.0),
        ))));
    }
    let plain = scene.add_entity(EntityType::Text(Box::new(text("plain"))));
    let line = scene.add_entity(line_on("0", 0.0));
    let mut gpu = Gpu::new();
    let mut uploaded = |scene: &Scene| {
        gpu.frame(scene);
        gpu.pipeline
            .inners
            .iter()
            .find_map(|slot| slot.block_text_instances())
            .expect("the block text is uploaded")
    };
    let before = uploaded(&scene);

    let mut edited = text("edited");
    edited.common = scene
        .session
        .document
        .get_entity(plain)
        .unwrap()
        .common()
        .clone();
    scene.update_entity(EntityType::Text(Box::new(edited)));
    assert!(
        uploaded(&scene) == before,
        "a plain text places no block text"
    );

    let mut order =
        document::objects::SortEntitiesTable::for_block(scene.model_space_block_handle());
    order.handle = scene.session.document.allocate_handle();
    order.add_entry(line, Handle::new(1));
    scene.session.document.objects.insert(
        order.handle,
        document::objects::ObjectType::SortEntitiesTable(order),
    );
    scene.bump_entities(&[(line, crate::scene::ChangeKind::Modified)]);
    scene.invalidate_draw_depth();
    assert!(
        uploaded(&scene) != before,
        "the references draw at other depths"
    );
}
