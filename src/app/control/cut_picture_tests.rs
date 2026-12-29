//! A picture cut by a clip of its own, by the one of a block it is in, by the
//! outline of a viewport or by several of them: what is left of it on the
//! screen, and in what is drawn from the SVG of the drawing, which is an SVG
//! file, a PNG or JPG file, and a capture without a GPU.

use super::tests::request;
use super::*;
use rstest::rstest;

/// Pixels per drawing unit in the captures.
const SCALE: f64 = 10.0;

fn ask(app: &mut OpenCADStudio, what: Value) -> Value {
    let done = request(app, what.clone());
    assert_eq!(done["ok"], true, "{what}: {done}");
    done
}

fn run(app: &mut OpenCADStudio, line: &str) {
    ask(app, json!({"op": "run", "cmd": line}));
}

/// A file of this test in the temporary folder.
fn temporary(name: &str) -> String {
    let path = std::env::temp_dir().join(format!("ocs-cut-picture-{}-{name}", std::process::id()));
    path.display().to_string()
}

/// Starts `command` and answers what it asks: a word, a point, or Enter for an
/// empty word.
fn answer(app: &mut OpenCADStudio, command: &str, answers: &[Value]) {
    ask(app, json!({"op": "start", "cmd": command}));
    for answer in answers {
        let input = match answer {
            Value::Array(at) => json!({"op": "input", "kind": "point", "point": [at[0], at[1], 0]}),
            Value::String(word) if word.is_empty() => json!({"op": "input", "kind": "enter"}),
            word => json!({"op": "input", "kind": "text", "text": word}),
        };
        ask(app, input);
    }
}

fn answers(list: Value) -> Vec<Value> {
    list.as_array().expect("a list").clone()
}

fn new_drawing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    ask(&mut app, json!({"op": "new"}));
    run(&mut app, "IMAGEFRAME 0");
    run(&mut app, "XCLIPFRAME 0");
    app
}

/// A red picture over the square of 20 units that starts at `x`.
fn picture(app: &mut OpenCADStudio, name: &str, x: f64) {
    let path = temporary(&format!("{name}.png"));
    let pixels = image::RgbImage::from_pixel(16, 16, image::Rgb([220, 30, 30]));
    pixels.save(&path).expect("the picture is written");
    let corners = answers(json!([[x, 0.0], [x + 20.0, 0.0]]));
    answer(app, &format!("IMAGEATTACH \"{path}\""), &corners);
}

/// Cuts the picture at `x` with a new boundary of its own.
fn clip_picture(app: &mut OpenCADStudio, x: f64, boundary: Value) {
    let mut steps = answers(json!([[x + 20.0, 10.0], "N"]));
    steps.extend(answers(boundary));
    answer(app, "IMAGECLIP", &steps);
}

/// Puts what was drawn last in a block and cuts the block with a new boundary.
fn clip_block(app: &mut OpenCADStudio, name: &str, boundary: Value) {
    run(app, "SELECT L ");
    run(app, &format!("-BLOCK {name} 0,0 P  "));
    run(app, "SELECT L ");
    let mut steps = answers(json!(["N"]));
    steps.extend(answers(boundary));
    answer(app, "XCLIP", &steps);
}

/// The red pixels of a capture and its size in pixels.
fn red(app: &mut OpenCADStudio, name: &str, capture: Value) -> (Vec<(u32, u32)>, (u32, u32)) {
    let path = temporary(&format!("{name}-seen.png"));
    let mut capture = capture;
    (capture["op"], capture["path"]) = (json!("capture"), json!(path));
    ask(app, capture);
    let seen = image::open(&path).expect("the capture").to_rgb8();
    let _ = std::fs::remove_file(&path);
    let red = seen.enumerate_pixels().filter_map(|(x, y, pixel)| {
        let image::Rgb([r, g, b]) = *pixel;
        (r > 150 && g < 110 && b < 110).then_some((x, y))
    });
    (red.collect(), seen.dimensions())
}

/// `true` where the renderer cannot run here.
fn missing(renderer: &str) -> bool {
    let missing = renderer == "gpu" && !super::offscreen_gpu::gpu_available();
    if missing {
        eprintln!("no GPU: nothing is drawn, nothing to check");
    }
    missing
}

/// Every cut takes its part of the picture away, on the screen as in an SVG.
#[rstest]
#[case::on_the_screen("gpu")]
#[case::in_an_svg("cpu")]
fn a_cut_picture_keeps_every_cut(#[case] renderer: &str) {
    if missing(renderer) {
        return;
    }
    let mut app = new_drawing();
    let mut expected = Vec::new();
    // `part` of the picture, a square of 20 by 20, is left by its cuts.
    let mut add = |app: &mut OpenCADStudio, what: &'static str, part: f64| -> f64 {
        let x = 30.0 * expected.len() as f64;
        picture(app, &format!("{renderer}-{}", expected.len()), x);
        expected.push((what, part));
        x
    };
    add(&mut app, "whole", 1.0);
    let x = add(&mut app, "cut to a rectangle", 0.25);
    clip_picture(&mut app, x, json!(["R", [x + 5.0, 5.0], [x + 15.0, 15.0]]));
    let x = add(&mut app, "cut to a triangle", 0.5);
    clip_picture(
        &mut app,
        x,
        json!(["P", [x, 0.0], [x + 20.0, 0.0], [x, 20.0], ""]),
    );
    let x = add(&mut app, "with a rectangle cut out", 0.75);
    clip_picture(
        &mut app,
        x,
        json!(["I", "R", [x + 5.0, 5.0], [x + 15.0, 15.0]]),
    );
    let x = add(&mut app, "in a block cut to a rectangle", 0.25);
    clip_block(
        &mut app,
        "A",
        json!(["R", [x + 5.0, 5.0], [x + 15.0, 15.0]]),
    );
    let x = add(&mut app, "in a block with a rectangle cut out", 0.75);
    clip_block(
        &mut app,
        "B",
        json!(["I", "R", [x + 5.0, 5.0], [x + 15.0, 15.0]]),
    );
    let x = add(&mut app, "cut, in a cut block", 0.2);
    clip_picture(&mut app, x, json!(["R", [x, 0.0], [x + 12.0, 20.0]]));
    clip_block(
        &mut app,
        "C",
        json!(["R", [x + 8.0, -1.0], [x + 21.0, 21.0]]),
    );
    let x = add(&mut app, "in a cut block in a cut block", 0.2);
    clip_block(
        &mut app,
        "D",
        json!(["R", [x - 1.0, -1.0], [x + 12.0, 21.0]]),
    );
    clip_block(
        &mut app,
        "E",
        json!(["R", [x + 8.0, -1.0], [x + 21.0, 21.0]]),
    );

    let wide = 30.0 * expected.len() as f64;
    let capture = json!({
        "layout": "Model", "renderer": renderer,
        "bounds": [0, 0, wide, 20], "max_dimension": (wide * SCALE) as u32,
    });
    let (red, size) = red(&mut app, renderer, capture);
    assert_eq!(size, ((wide * SCALE) as u32, (20.0 * SCALE) as u32));
    for (column, (what, part)) in expected.into_iter().enumerate() {
        let from = (30.0 * SCALE) as u32 * column as u32;
        let count = red
            .iter()
            .filter(|(x, _)| (from..from + 200).contains(x))
            .count();
        let left = count as f64 / (20.0 * SCALE * 20.0 * SCALE);
        assert!(
            (left - part).abs() < 0.02,
            "{what}: {:.0} % of the picture shows and not {:.0} %, {renderer}",
            left * 100.0,
            part * 100.0
        );
    }
}

/// Copies of one cut block share their picture and not their cut: each copy cuts
/// it where it stands, and one with its clip off shows it whole.
#[rstest]
#[case::on_the_screen("gpu")]
#[case::in_an_svg("cpu")]
fn each_copy_of_a_block_has_its_own_cut(#[case] renderer: &str) {
    if missing(renderer) {
        return;
    }
    let mut app = new_drawing();
    picture(&mut app, &format!("copies-{renderer}"), 0.0);
    clip_block(&mut app, "COPIED", json!(["R", [0.0, 0.0], [10.0, 20.0]]));
    run(&mut app, "SELECT L ");
    run(&mut app, "COPY 0,0 30,0 ");
    run(&mut app, "-INSERT COPIED 60,0 1 1 0 ");
    let capture = json!({
        "layout": "Model", "renderer": renderer, "bounds": [0, 0, 90, 20], "max_dimension": 900,
    });
    let (red, _) = red(&mut app, &format!("copies-{renderer}"), capture);
    let within = |from: u32, to: u32| red.iter().filter(|(x, _)| (from..to).contains(x)).count();
    let columns = [(0, 100), (100, 300), (300, 400), (400, 600), (600, 800)];
    let found = columns.map(|(from, to)| within(from, to) as f64 / 20_000.0);
    for (found, expected) in found.iter().zip([1.0, 0.0, 1.0, 0.0, 2.0]) {
        assert!(
            (found - expected).abs() < 0.04,
            "{found} and not {expected}, {renderer}"
        );
    }
}

/// How the viewport of Layout1 looks at the model: around `target`, from the
/// direction `from`.
struct Look {
    target: [f64; 3],
    from: [f64; 3],
    perspective: bool,
}

impl Look {
    /// From the south-west, as high as it is far.
    fn at(target: [f64; 3]) -> Self {
        Self {
            target,
            from: [-1.0, -1.0, 1.0],
            perspective: false,
        }
    }
}

/// The square units of the picture that the viewport of Layout1 shows. It sees 60
/// by 60 of the model at its own size.
fn shown_on_the_sheet(app: &mut OpenCADStudio, name: &str, renderer: &str, look: &Look) -> f64 {
    let switch = crate::ui::messages::LayoutMsg::Switch("Layout1".into());
    let _ = app.update(Message::Layout(switch));
    let scene = &mut app.tabs[app.active_tab].scene;
    let viewports = scene
        .session
        .document
        .entities()
        .filter_map(|entity| match entity {
            document::EntityType::Viewport(viewport) if viewport.id > 1 => Some(viewport),
            _ => None,
        });
    let handle = viewports
        .map(|viewport| viewport.common.handle)
        .next()
        .expect("a viewport");
    let Some(document::EntityType::Viewport(viewport)) =
        scene.session.document.get_entity_mut(handle)
    else {
        unreachable!()
    };
    let vector = |[x, y, z]: [f64; 3]| document::types::Vector3::new(x, y, z);
    (viewport.width, viewport.height, viewport.view_height) = (60.0, 60.0, 60.0);
    viewport.center = vector([100.0, 100.0, 0.0]);
    viewport.view_target = vector(look.target);
    viewport.view_center = vector([0.0; 3]);
    viewport.view_direction = vector(glam::DVec3::from(look.from).normalize().to_array());
    viewport.status.perspective = look.perspective;
    viewport.lens_length = 50.0;
    scene.notify_viewport_changed(handle);
    scene.bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
    let capture = json!({
        "layout": "Layout1", "renderer": renderer,
        "bounds": [60, 60, 140, 140], "max_dimension": (80.0 * SCALE) as u32,
    });
    red(app, name, capture).0.len() as f64 / (SCALE * SCALE)
}

/// On a sheet the viewport cuts the picture too: only what both leave shows.
#[rstest]
#[case::on_the_screen("gpu")]
#[case::in_an_svg("cpu")]
fn a_picture_in_a_cut_block_stays_cut_through_a_viewport(#[case] renderer: &str) {
    if missing(renderer) {
        return;
    }
    let mut app = new_drawing();
    let name = format!("sheet-{renderer}");
    picture(&mut app, &name, 0.0);
    clip_block(
        &mut app,
        "ON_A_SHEET",
        json!(["R", [5.0, 5.0], [15.0, 15.0]]),
    );
    // The left edge of the viewport passes through the middle of the picture.
    let from_above = Look {
        from: [0.0, 0.0, 1.0],
        ..Look::at([40.0, 10.0, 0.0])
    };
    let left = shown_on_the_sheet(&mut app, &name, renderer, &from_above);
    assert!(
        (left - 50.0).abs() < 3.0,
        "{left} square units of the picture show, {renderer}"
    );
}

/// Turns the clip of the block on the Model tab off.
fn clip_off(app: &mut OpenCADStudio) {
    let switch = crate::ui::messages::LayoutMsg::Switch("Model".into());
    let _ = app.update(Message::Layout(switch));
    run(app, "SELECT L ");
    answer(app, "XCLIP", &answers(json!(["OFF"])));
}

/// The share of the picture that the clip of its block leaves on a sheet.
fn left_by_the_clip(app: &mut OpenCADStudio, name: &str, renderer: &str, look: &Look) -> f64 {
    let cut = shown_on_the_sheet(app, name, renderer, look);
    clip_off(app);
    let whole = shown_on_the_sheet(app, name, renderer, look);
    assert!(
        whole > 20.0,
        "{whole} square units of the whole picture show"
    );
    cut / whole
}

/// Seen at an angle, a block that lies at a height cuts its picture there, and
/// not where the same outline would be at level 0. So does one that slopes.
#[rstest]
#[case::level_on_the_screen("gpu", "MOVE 0,0,0 0,0,30 ", 30.0)]
#[case::level_in_an_svg("cpu", "MOVE 0,0,0 0,0,30 ", 30.0)]
#[case::sloping_on_the_screen("gpu", "ROTATE3D 0,0,0 0,20,0 -40 ", 0.0)]
#[case::sloping_in_an_svg("cpu", "ROTATE3D 0,0,0 0,20,0 -40 ", 0.0)]
fn a_cut_block_at_a_height_keeps_its_picture_from_the_side(
    #[case] renderer: &str,
    #[case] placed: &str,
    #[case] level: f64,
) {
    if missing(renderer) {
        return;
    }
    let mut app = new_drawing();
    let name = format!("height-{renderer}-{level}");
    picture(&mut app, &name, 0.0);
    clip_block(&mut app, "HIGH", json!(["R", [5.0, 5.0], [15.0, 15.0]]));
    run(&mut app, "SELECT L ");
    run(&mut app, placed);
    let left = left_by_the_clip(&mut app, &name, renderer, &Look::at([10.0, 10.0, level]));
    assert!(
        (left - 0.25).abs() < 0.03,
        "{left} of the picture shows, {renderer}"
    );
}

/// The clip of a block cuts straight down through a picture that stands upright
/// in it.
#[rstest]
#[case::on_the_screen("gpu")]
#[case::in_an_svg("cpu")]
fn an_upright_picture_is_cut_from_top_to_bottom(#[case] renderer: &str) {
    if missing(renderer) {
        return;
    }
    let mut app = new_drawing();
    let name = format!("upright-{renderer}");
    picture(&mut app, &name, 0.0);
    run(&mut app, "SELECT L ");
    run(&mut app, "ROTATE3D 0,0,0 20,0,0 90 ");
    clip_block(&mut app, "UPRIGHT", json!(["R", [5.0, -5.0], [15.0, 5.0]]));
    let left = left_by_the_clip(&mut app, &name, renderer, &Look::at([10.0, 0.0, 10.0]));
    assert!(
        (left - 0.5).abs() < 0.03,
        "{left} of the picture shows, {renderer}"
    );
}

/// In perspective, an outline that goes on behind the eye still cuts what is in
/// front of it.
#[rstest]
#[case::on_the_screen("gpu")]
#[case::in_an_svg("cpu")]
fn an_outline_that_goes_past_the_eye_cuts_the_picture(#[case] renderer: &str) {
    if missing(renderer) {
        return;
    }
    let mut app = new_drawing();
    let name = format!("eye-{renderer}");
    picture(&mut app, &name, 0.0);
    clip_block(
        &mut app,
        "WIDE",
        json!(["R", [-900.0, -900.0], [10.0, 900.0]]),
    );
    let look = Look {
        perspective: true,
        ..Look::at([10.0, 10.0, 0.0])
    };
    let left = left_by_the_clip(&mut app, &name, renderer, &look);
    assert!(
        (left - 0.5).abs() < 0.08,
        "{left} of the picture shows, {renderer}"
    );
}
