//! What a 3-D face hides on the screen: what a solid in its place hides. Six
//! objects lie in a row on the ground, each with its left half in the shadow of a
//! face or a solid that hangs over it, or lies on it, or under it.

use super::tests::request;
use super::*;
use crate::scene::model::point_cloud::las::{TestFile, TestPoint};
use rstest::rstest;

const OBJECTS: [&str; 6] = ["line", "solid", "fill", "picture", "text", "cloud"];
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

/// What is drawn next goes on a new layer of this colour and transparency.
fn draw_in(app: &mut OpenCADStudio, color: u8, transparency: u8) {
    let layer = format!("L{color}_{transparency}");
    run(
        app,
        &format!("-LAYER M {layer} C {color} {layer} TR {transparency} {layer} "),
    );
}

/// A file of this test in the temporary folder.
fn temporary(name: &str) -> String {
    let path = std::env::temp_dir().join(format!("ocs-face-hiding-{}-{name}", std::process::id()));
    path.display().to_string()
}

/// The objects at level 0: each fills the middle of a square of 20 units.
fn objects_in_a_row(name: &str) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    ask(&mut app, json!({"op": "new"}));
    draw_in(&mut app, 4, 0);
    run(&mut app, "LINE 1,1,0 19,19,0 ");
    draw_in(&mut app, 3, 0);
    run(&mut app, "BOX 26,6,0 34,14,0.5 ");
    let square = json!([[42, 2], [58, 2], [58, 18], [42, 18]]);
    let fill = json!({"type": "Hatch", "solid": true, "color": 2, "boundary": square});
    ask(
        &mut app,
        json!({"op": "entities_create", "entities": [fill]}),
    );

    let picture = temporary(&format!("{name}.png"));
    let pixels = image::RgbImage::from_pixel(8, 8, image::Rgb([230, 60, 200]));
    pixels.save(&picture).expect("the picture is written");
    ask(
        &mut app,
        json!({"op": "start", "cmd": format!("IMAGEATTACH \"{picture}\"")}),
    );
    for corner in [[62, 2, 0], [78, 2, 0]] {
        ask(
            &mut app,
            json!({"op": "input", "kind": "point", "point": corner}),
        );
    }
    draw_in(&mut app, 5, 0);
    run(&mut app, "TEXT 82,6 9 0 HH ");

    let steps = || (0..=160).map(|step| step * 100);
    let points = steps().flat_map(|x| {
        steps().map(move |y| TestPoint {
            at: [102_000 + x, 2_000 + y, 0],
            class: 2,
            rgb: [60, 220, 90],
            ..Default::default()
        })
    });
    let cloud = TestFile::new(2, 3, points.collect()).write(&format!("face-hiding-{name}.las"));
    let attach = format!("-POINTCLOUDATTACH \"{}\"", cloud.display());
    let mut asked = ask(&mut app, json!({"op": "start", "cmd": attach}));
    while asked["state"]["command"].is_object() {
        asked = ask(&mut app, json!({"op": "input", "kind": "enter"}));
    }
    draw_in(&mut app, 1, 0);
    app
}

/// Something red over the left half of each object, at `level`.
fn cover(app: &mut OpenCADStudio, with: &str, level: f64) {
    let face = |x: f64| {
        let corners = [[0.0, 0.0], [10.0, 0.0], [10.0, 20.0], [0.0, 20.0]];
        let corners = corners.map(|[dx, y]| format!("{},{y},{level}", x + dx));
        format!("3DFACE {}  ", corners.join(" "))
    };
    if with == "block" {
        run(app, &face(0.0));
        // The faces are gone into the block, which stays in their place.
        run(app, "-BLOCK COVER 0,0,0 L  ");
    }
    for column in 0..OBJECTS.len() {
        let x = 20.0 * column as f64;
        match with {
            "face" => run(app, &face(x)),
            "block" if column > 0 => run(app, &format!("-INSERT COVER {x},0,0 1 1 0 ")),
            "solid" => {
                let end = [x + 10.0, 20.0, level + if level < 0.0 { -0.2 } else { 0.2 }];
                run(
                    app,
                    &format!("BOX {x},0,{level} {},{},{} ", end[0], end[1], end[2]),
                );
            }
            _ => {}
        }
    }
}

/// The Model tab from above between `x0`, `y0` and `x1`, `y1`, as the window
/// draws it.
fn seen(app: &mut OpenCADStudio, name: &str, bounds: [i32; 4], scale: f64) -> image::RgbImage {
    let path = temporary(&format!("{name}.png"));
    let width = f64::from(bounds[2] - bounds[0]) * scale;
    let capture = json!({
        "op": "capture", "path": path, "layout": "Model", "renderer": "gpu",
        "bounds": bounds, "max_dimension": width as u32,
    });
    ask(app, capture);
    let picture = image::open(&path).expect("the capture").to_rgb8();
    let _ = std::fs::remove_file(&path);
    picture
}

/// How much of each object shows in its covered half: the pixels that are
/// not the cover, over those of the half beside it. `None` where the style
/// does not draw the object at all.
fn shown(app: &mut OpenCADStudio, name: &str, style: &str) -> [Option<f64>; 6] {
    run(app, &format!("VSCURRENT {style}"));
    let picture = seen(app, &format!("{name}-{style}"), [-2, -2, 122, 22], SCALE);
    let pixel = |x: f64, y: f64| {
        *picture.get_pixel(((x + 2.0) * SCALE) as u32, ((22.0 - y) * SCALE) as u32)
    };
    let inked = |from: f64, plain: image::Rgb<u8>| {
        let steps = |from: f64, units: f64| {
            (0..(units * SCALE) as u32).map(move |step| from + (f64::from(step) + 0.5) / SCALE)
        };
        steps(from, 8.0)
            .flat_map(|x| steps(2.0, 16.0).map(move |y| (x, y)))
            .filter(|&(x, y)| {
                let at = pixel(x, y);
                (0..3).any(|k| at[k].abs_diff(plain[k]) > 40)
            })
            .count()
    };
    let background = pixel(-1.0, -1.0);
    std::array::from_fn(|column| {
        let x = 20.0 * column as f64;
        let beside = inked(x + 11.0, background);
        // The cover shows its own colour at its border.
        let covered = inked(x + 1.0, pixel(x + 5.0, 0.5));
        (beside > 0).then(|| covered as f64 / beside as f64)
    })
}

fn no_gpu() -> bool {
    let missing = !super::offscreen_gpu::gpu_available();
    if missing {
        eprintln!("no GPU: nothing is drawn, nothing to check");
    }
    missing
}

/// A face hides whatever is behind it, far or close: draw order lifts what is
/// flat towards the viewer, by more than the distance to a face just over it.
/// It hides as much as a solid does.
#[rstest]
#[case::a_solid("solid")]
#[case::a_face("face")]
#[case::a_face_in_a_block("block")]
fn what_is_behind_a_face_stays_hidden(#[case] cover_with: &str) {
    if no_gpu() {
        return;
    }
    for level in [50.0, 1.0] {
        let name = format!("behind-{cover_with}-{level}");
        let mut app = objects_in_a_row(&name);
        cover(&mut app, cover_with, level);
        for style in ["HIDDENLINE", "GOURAUDSHADED"] {
            for (object, share) in OBJECTS.iter().zip(shown(&mut app, &name, style)) {
                // A hidden-line view has no fills.
                assert_eq!(share.is_none(), *object == "fill" && style == "HIDDENLINE");
                assert!(
                    share.unwrap_or(0.0) < 0.01,
                    "{:.0} % of the {object} shows through a {cover_with} {level} over it, {style}",
                    share.unwrap_or(0.0) * 100.0
                );
            }
        }
    }
}

/// What lies on a face or over it is not behind it.
#[rstest]
#[case::on_the_face(0.0)]
#[case::over_the_face(-1.0)]
fn what_lies_on_a_face_or_over_it_shows(#[case] level: f64) {
    if no_gpu() {
        return;
    }
    let name = format!("over{level}");
    let mut app = objects_in_a_row(&name);
    cover(&mut app, "face", level);
    for style in ["HIDDENLINE", "GOURAUDSHADED"] {
        for (object, share) in OBJECTS.iter().zip(shown(&mut app, &name, style)) {
            assert!(
                share.is_none_or(|share| share > 0.4),
                "{share:?} of the {object} shows over a face at {level}, {style}"
            );
        }
    }
}

/// A see-through face shows what is behind it in a shaded view, and hides it
/// in a hidden-line one, as a see-through solid does.
#[rstest]
#[case::a_solid("solid")]
#[case::a_face("face")]
#[case::a_face_in_a_block("block")]
fn what_is_behind_a_see_through_face_shows(#[case] cover_with: &str) {
    if no_gpu() {
        return;
    }
    let name = format!("glass-{cover_with}");
    let mut app = objects_in_a_row(&name);
    draw_in(&mut app, 1, 50);
    cover(&mut app, cover_with, 50.0);
    for (object, share) in OBJECTS.iter().zip(shown(&mut app, &name, "GOURAUDSHADED")) {
        assert!(
            share.is_some_and(|share| share > 0.4),
            "{share:?} of the {object} shows through a see-through {cover_with}"
        );
    }
    for (object, share) in OBJECTS.iter().zip(shown(&mut app, &name, "HIDDENLINE")) {
        assert!(
            share.is_none_or(|share| share < 0.01),
            "{share:?} of the {object} shows in a hidden-line view"
        );
    }
}

/// A see-through solid in front of a face tints it, as it tints an opaque solid.
#[test]
fn a_see_through_solid_shows_in_front_of_a_face() {
    if no_gpu() {
        return;
    }
    let mut app = OpenCADStudio::new_for_test();
    ask(&mut app, json!({"op": "new"}));
    run(&mut app, "3DFACE 0,0,0 20,0,0 20,20,0 0,20,0  ");
    draw_in(&mut app, 5, 50);
    run(&mut app, "BOX 5,5,5 15,15,8 ");
    run(&mut app, "VSCURRENT GOURAUDSHADED");
    let picture = seen(&mut app, "tint", [0, 0, 20, 20], SCALE);
    let [red, _, blue] = picture.get_pixel(100, 100).0;
    assert!(
        blue > red.saturating_add(30),
        "{red} red and {blue} blue behind blue glass"
    );
    let [red, _, blue] = picture.get_pixel(20, 20).0;
    assert!(red.abs_diff(blue) < 5, "the bare face is grey");
}

/// Faces and solids meet along a border with nothing between them: a pixel the
/// border crosses holds their two colours, and none of the dark background.
#[rstest]
#[case::a_solid_over_a_face("CYLINDER 20,20,5 10 1 ")]
#[case::a_face_over_a_face("3DFACE 20,8,5 32,17,5 23,31,5 9,22,5  ")]
fn no_background_shows_along_the_border_of_what_is_over_a_face(#[case] over: &str) {
    if no_gpu() {
        return;
    }
    let mut app = OpenCADStudio::new_for_test();
    ask(&mut app, json!({"op": "new"}));
    run(&mut app, "3DFACE 0,0,0 40,0,0 40,40,0 0,40,0  ");
    run(&mut app, over);
    run(&mut app, "VSCURRENT GOURAUDSHADED");
    let name = format!("border-{}", over.len());
    let picture = seen(&mut app, &name, [0, 0, 40, 40], 20.0);
    let (width, height) = picture.dimensions();
    let inside = |edge: u32, at: u32| (8..edge - 8).contains(&at);
    let tones: Vec<u8> = picture
        .enumerate_pixels()
        .filter(|(x, y, _)| inside(width, *x) && inside(height, *y))
        .map(|(_, _, pixel)| pixel[0])
        .collect();
    let face = picture.get_pixel(width / 40, height / 40)[0];
    let darkest = tones.iter().min().copied().expect("pixels");
    assert!(face > 80, "the face is drawn, {face}");
    assert!(
        darkest + 2 >= face,
        "a pixel of {darkest} in a face of {face}"
    );
}
