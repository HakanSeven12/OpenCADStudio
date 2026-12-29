//! The settings that show and hide frames reach what is inside blocks at once. A
//! reference kept the lines it had until the next REGEN.

use super::*;
use document::entities::{Insert, RasterImage, Wipeout};
use document::types::Vector3;
use document::{EntityType, Handle};
use rstest::rstest;

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

fn run(app: &mut OpenCADStudio, line: &str) {
    let task = app.run_command_line(line);
    app.drive_headless_task(task).expect("the command");
}

fn scene(app: &mut OpenCADStudio) -> &mut crate::scene::Scene {
    &mut app.tabs[app.active_tab].scene
}

/// A frame of 20 by 10 in a block, which may be in another.
fn drawing(kind: &str, nested: bool) -> (OpenCADStudio, Handle) {
    let mut app = new_app();
    let framed = if kind == "IMAGEFRAME" {
        let name = format!("ocs-frame-{}-{nested}.png", std::process::id());
        let file = std::env::temp_dir().join(name);
        image::RgbImage::from_pixel(8, 4, image::Rgb([30, 160, 60]))
            .save(&file)
            .expect("a picture");
        let picture = RasterImage::new(&file.to_string_lossy(), Vector3::ZERO, 20.0, 10.0);
        EntityType::RasterImage(Box::new(picture))
    } else {
        EntityType::Wipeout(Box::new(Wipeout::rectangular(Vector3::ZERO, 20.0, 10.0)))
    };
    let scene = scene(&mut app);
    scene.define_block_raw("FRAMED", Vector3::ZERO, vec![framed]);
    let mut block = "FRAMED";
    if nested {
        let inner = EntityType::Insert(Box::new(Insert::new("FRAMED", Vector3::ZERO)));
        scene.define_block_raw("AROUND", Vector3::ZERO, vec![inner]);
        block = "AROUND";
    }
    let insert = Insert::new(block, Vector3::ZERO);
    let handle = scene.add_entity(EntityType::Insert(Box::new(insert)));
    scene.rebuild_derived_caches();
    (app, handle)
}

/// Whether the frame shows on the screen, and in a plot.
fn frame(app: &mut OpenCADStudio, block: Handle) -> (bool, bool) {
    let name = block.value().to_string();
    let wires = scene(app).entity_wires();
    let of_block = wires
        .iter()
        .filter(|wire| wire.name == name && wire.points.len() >= 4);
    let frames: Vec<_> = of_block
        .map(|wire| (wire.display_visible, wire.plot_visible))
        .collect();
    (
        frames.iter().any(|(shown, _)| *shown),
        frames.iter().any(|(_, plots)| *plots),
    )
}

#[rstest]
#[case::a_picture("IMAGEFRAME", false)]
#[case::a_picture_two_deep("IMAGEFRAME", true)]
#[case::a_mask("WIPEOUTFRAME", false)]
#[case::all_of_them("FRAME", false)]
fn a_frame_in_a_block_follows_its_setting_at_once(#[case] kind: &str, #[case] nested: bool) {
    let (mut app, block) = drawing(kind, nested);
    run(&mut app, &format!("{kind} 1"));
    assert_eq!(frame(&mut app, block), (true, true), "{kind} 1");
    run(&mut app, &format!("{kind} 0"));
    let hidden = frame(&mut app, block);
    assert!(!hidden.0 && !hidden.1, "{kind} 0: {hidden:?}");
    run(&mut app, &format!("{kind} 2"));
    assert_eq!(frame(&mut app, block), (true, false), "{kind} 2");
    // Undone, the frame goes back with the setting.
    run(&mut app, "U");
    let hidden = frame(&mut app, block);
    assert!(!hidden.0 && !hidden.1, "{kind} 0 again: {hidden:?}");
}
