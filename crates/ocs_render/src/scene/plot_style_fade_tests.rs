//! A sheet that displays its plot styles still fades what is on a locked
//! layer: the style gives the colour, and the fade is applied to that colour,
//! as on a sheet without plot styles. The style replaced the faded colour, so
//! a locked layer drew as dark as the rest.

use document::entities::{Insert, Line, MText, Viewport};
use document::tables::BlockRecord;
use document::types::{Color, Vector3};
use document::{EntityType, Handle};

use crate::scene::base_walk_tests::{add_layer, frame};
use crate::scene::cache::block_cache::{fade_toward_bg, layer_lock_fade};
use crate::scene::model::wire_model::WireModel;
use crate::scene::Scene;

/// Red lines on FREE and on LOCKED (locked), a reference of a block of one
/// layer-0 line on LOCKED, a text on LOCKED with a run of its own colour, and
/// a sheet whose viewport shows them with `monochrome.ctb` displayed.
struct Sheet {
    scene: Scene,
    free: Handle,
    locked: Handle,
    reference: Handle,
    text: Handle,
}

fn sheet(show_plot_styles: bool) -> Sheet {
    let mut scene = Scene::new();
    add_layer(&mut scene, "FREE");
    add_layer(&mut scene, "LOCKED");
    for name in ["FREE", "LOCKED"] {
        let layer = scene.session.document.layers.get_mut(name).expect("layer");
        layer.color = Color::Index(1);
        layer.flags.locked = name == "LOCKED";
    }
    let line = |scene: &mut Scene, layer: &str, y: f64| {
        let mut line = Line::from_points(Vector3::new(0.0, y, 0.0), Vector3::new(30.0, y, 0.0));
        line.common.layer = layer.to_string();
        scene.add_entity(EntityType::Line(line))
    };
    let free = line(&mut scene, "FREE", 0.0);
    let locked = line(&mut scene, "LOCKED", 5.0);
    {
        let document = &mut scene.session.document;
        let mut block = BlockRecord::new("MARK");
        block.handle = document.allocate_handle();
        let owner = block.handle;
        document.block_records.add(block).unwrap();
        let mut member = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        member.common.owner_handle = owner;
        member.common.layer = "0".to_string();
        document.add_entity(EntityType::Line(member)).unwrap();
    }
    let mut insert = Insert::new("MARK", Vector3::new(0.0, 10.0, 0.0));
    insert.common.layer = "LOCKED".to_string();
    let reference = scene.add_entity(EntityType::Insert(insert));
    let mut text = MText::with_value(r"{\C3;GREEN} RED", Vector3::new(0.0, 20.0, 0.0));
    text.height = 2.5;
    text.common.layer = "LOCKED".to_string();
    let text = scene.add_entity(EntityType::MText(Box::new(text)));

    scene.session.document.add_layout("Sheet").expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    let mut settings = scene.session.effective_plot_settings().expect("sheet settings");
    settings.current_style_sheet = crate::catalog::plot_style::MONOCHROME_PLOT_STYLE.into();
    settings.flags.show_plot_styles = show_plot_styles;
    assert!(scene.set_layout_plot_settings("Sheet", &settings));
    let mut viewport = Viewport::new();
    viewport.center = Vector3::new(20.0, 15.0, 0.0);
    viewport.width = 40.0;
    viewport.height = 40.0;
    viewport.view_target = Vector3::new(15.0, 12.0, 0.0);
    viewport.view_height = 40.0;
    viewport.custom_scale = 1.0;
    scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    Sheet { scene, free, locked, reference, text }
}

/// The colours the sheet's viewport draws for `handle`, glyphs included:
/// from its overlay when it draws one over the shared base and the object
/// is in it, else from the base, else from the viewport's own set.
fn colours(scene: &Scene, handle: Handle) -> Vec<[f32; 3]> {
    let primitive = frame(scene);
    let name = handle.value().to_string();
    let mut colours = Vec::new();
    for viewport in &primitive.viewports {
        let drawn = match &viewport.arena_base {
            Some(base) if base.overlay.iter().any(|wire| wire.name == name) => Some(std::sync::Arc::clone(&base.overlay)),
            Some(base) => base.wires.upgrade(),
            None => viewport.wires.upgrade(),
        };
        let Some(wires) = drawn else { continue };
        for wire in wires.iter().filter(|wire: &&WireModel| wire.name == name) {
            if wire.text_verts.is_empty() && !wire.points.is_empty() {
                colours.push([wire.color[0], wire.color[1], wire.color[2]]);
            }
            colours.extend(wire.text_verts.iter().map(|vertex| [vertex.color[0], vertex.color[1], vertex.color[2]]));
        }
    }
    assert!(!colours.is_empty(), "the viewport draws {name}");
    colours
}

fn rgb(color: [f32; 4]) -> [f32; 3] {
    [color[0], color[1], color[2]]
}

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 2e-3)
}

const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

#[test]
fn a_line_on_a_locked_layer_fades_the_colour_its_plot_style_gives() {
    let sheet = sheet(true);
    let paper = sheet.scene.view_state.paper_bg_color;
    let options = sheet.scene.display_settings.display_options;
    for colour in colours(&sheet.scene, sheet.free) {
        assert!(close(colour, [0.0; 3]), "monochrome draws the free line black: {colour:?}");
    }
    let faded = rgb(layer_lock_fade(BLACK, paper, options));
    for colour in colours(&sheet.scene, sheet.locked) {
        assert!(close(colour, faded), "the locked line fades the black: {colour:?}, want {faded:?}");
    }
}

#[test]
fn a_reference_on_a_locked_layer_fades_the_colour_its_plot_style_gives() {
    let sheet = sheet(true);
    let paper = sheet.scene.view_state.paper_bg_color;
    let faded = rgb(fade_toward_bg(BLACK, paper));
    for colour in colours(&sheet.scene, sheet.reference) {
        assert!(close(colour, faded), "the reference's member fades the black: {colour:?}, want {faded:?}");
    }
}

/// Every glyph fades, the run of a colour of its own as well.
#[test]
fn a_text_on_a_locked_layer_fades_every_glyph_under_its_plot_style() {
    let sheet = sheet(true);
    let paper = sheet.scene.view_state.paper_bg_color;
    let options = sheet.scene.display_settings.display_options;
    let faded = rgb(layer_lock_fade(BLACK, paper, options));
    let glyphs = colours(&sheet.scene, sheet.text);
    assert!(glyphs.iter().all(|colour| close(*colour, faded)), "every glyph fades the black: {glyphs:?}, want {faded:?}");
}

/// Without displayed plot styles the locked line keeps its faded red.
#[test]
fn a_line_on_a_locked_layer_keeps_its_faded_colour_without_plot_styles() {
    let sheet = sheet(false);
    let paper = sheet.scene.view_state.paper_bg_color;
    let options = sheet.scene.display_settings.display_options;
    let faded = rgb(layer_lock_fade([1.0, 0.0, 0.0, 1.0], paper, options));
    for colour in colours(&sheet.scene, sheet.locked) {
        assert!(close(colour, faded), "the locked line keeps its faded red: {colour:?}, want {faded:?}");
    }
}
