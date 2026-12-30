//! XCLIP of a block that does not lie on the plan: its boundary was taken from above,
//! where a panel that stands upright is a line, and nothing of the block was left. The
//! panel here is 20 wide and is cut to its middle, from 5 to 15, by a boundary drawn
//! on its own plane, or on the plan before the panel was stood up.

use super::*;
use crate::command::StepInput;
use crate::output::pdf_export::PlotContent;
use document::entities::{
    BoundaryEdge, BoundaryPath, Hatch, Insert, Line, PolylineEdge, RasterImage, Text, Wipeout,
};
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};
use glam::{DVec2, DVec3};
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

/// What is on the panel, 20 wide each: a line, a fill, a text, a mask and a picture.
fn panel() -> Vec<EntityType> {
    let at = |x: f64, y: f64| Vector3::new(x, y, 0.0);
    let corners =
        [[0.0, 4.0], [20.0, 4.0], [20.0, 8.0], [0.0, 8.0]].map(|[x, y]| Vector2::new(x, y));
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        corners.to_vec(),
        true,
    )));
    let mut hatch = Hatch::solid();
    hatch.paths.push(path);
    let mut text = Text::new();
    (text.value, text.height, text.insertion_point) = ("H".repeat(24), 1.0, at(0.0, 10.0));
    let file = std::env::temp_dir().join(format!("ocs-upright-clip-{}.png", std::process::id()));
    image::RgbImage::from_pixel(8, 8, image::Rgb([30, 160, 60]))
        .save(&file)
        .expect("a picture");
    vec![
        EntityType::Line(Line::from_points(at(0.0, 2.0), at(20.0, 2.0))),
        EntityType::Hatch(Box::new(hatch)),
        EntityType::Text(Box::new(text)),
        EntityType::Wipeout(Box::new(Wipeout::rectangular(at(0.0, 13.0), 20.0, 2.0))),
        EntityType::RasterImage(Box::new(RasterImage::new(
            &file.to_string_lossy(),
            at(0.0, 16.0),
            20.0,
            2.0,
        ))),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    /// The boundary drawn on the panel, with the work plane on it.
    OnTheFront,
    /// The same with CLIP, which asks for the object and hands it on.
    WithClip,
    /// Drawn on the plan, before the panel was stood up.
    StoodUp,
    /// Drawn on the plan, on a panel in a block that was then stood up.
    InABlock,
}

/// The panel upright on the x axis, cut, and a line 10 under it to measure from.
fn cut_panel(how: How, boundary: &str) -> (OpenCADStudio, [Handle; 2]) {
    let mut app = new_app();
    run(&mut app, "XCLIPFRAME 0");
    run(&mut app, "IMAGEFRAME 0");
    run(&mut app, "WIPEOUTFRAME 0");
    for entity in panel() {
        scene(&mut app).add_entity(entity);
    }
    run(&mut app, "SELECT ALL \"\"");
    run(&mut app, "-BLOCK PANEL 0,0,0 P \"\"");
    let on_the_front = matches!(how, How::OnTheFront | How::WithClip);
    if on_the_front {
        stand_up(&mut app);
        run(&mut app, "UCS X 90");
    }
    if how == How::WithClip {
        let panel = the_block(&mut app).common.handle;
        let _ = app.run_command_line("CLIP");
        let _ = app.feed_command(StepInput::EntityPick(panel, DVec3::ZERO));
        for word in boundary.split(' ') {
            // A click gives a point of the drawing: here on the front.
            let click = |(x, y): (&str, &str)| {
                let [x, y] = [x, y].map(|v| v.parse().expect("a number"));
                StepInput::Point(DVec3::new(x, 0.0, y))
            };
            let input = word
                .split_once(',')
                .map_or(StepInput::Text(word.into()), click);
            let _ = app.feed_command(input);
        }
        assert!(
            app.tabs[app.active_tab].active_cmd.is_none(),
            "the boundary completes CLIP"
        );
    } else {
        run(&mut app, "SELECT ALL \"\"");
        run(&mut app, &format!("XCLIP {boundary}"));
    }
    run(&mut app, "UCS W");
    if how == How::InABlock {
        run(&mut app, "SELECT ALL \"\"");
        run(&mut app, "-BLOCK WALL 0,0,0 P \"\"");
    }
    if !on_the_front {
        stand_up(&mut app);
    }
    let from = Line::from_points(
        Vector3::new(0.0, 0.0, -10.0),
        Vector3::new(20.0, 0.0, -10.0),
    );
    let mark = scene(&mut app).add_entity(EntityType::Line(from));
    let block = the_block(&mut app).common.handle;
    run(&mut app, "VIEW FRONT");
    (app, [block, mark])
}

fn the_block(app: &mut OpenCADStudio) -> &mut Insert {
    let document = &mut scene(app).session.document;
    let space = document.header.model_space_block_handle;
    let block = document.entities().find_map(|entity| match entity {
        EntityType::Insert(insert) if insert.common.owner_handle == space => {
            Some(insert.common.handle)
        }
        _ => None,
    });
    match document.get_entity_mut(block.expect("the block")) {
        Some(EntityType::Insert(insert)) => insert,
        _ => unreachable!(),
    }
}

/// Turns the block a quarter about the x axis: its y goes up.
fn stand_up(app: &mut OpenCADStudio) {
    let insert = the_block(app);
    insert.normal = Vector3::new(0.0, -1.0, 0.0);
    let handle = insert.common.handle;
    scene(app).bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
}

/// What the plot of the front has of the block, as stretches from left to right along
/// it: the line, the fill, the letters, the mask and the picture.
struct Seen {
    line: Vec<f64>,
    fill: Vec<f64>,
    letters: Vec<f64>,
    mask: Vec<f64>,
    picture: Vec<f64>,
    written: String,
}

fn ends(xs: impl Iterator<Item = f64>) -> Vec<f64> {
    let (lo, hi) = xs
        .filter(|x| x.is_finite())
        .fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
    if lo <= hi {
        vec![lo, hi]
    } else {
        Vec::new()
    }
}

fn seen(content: &PlotContent, [block, mark]: [Handle; 2]) -> Seen {
    let of = |handle: Handle| {
        let name = handle.value().to_string();
        content.wires.iter().filter(move |wire| wire.name == name)
    };
    let points = |wire: &crate::scene::WireModel| -> Vec<DVec3> {
        (0..wire.points.len())
            .map(|i| wire.point_world(i, 0.0))
            .collect()
    };
    let origin = of(mark)
        .flat_map(|wire| points(wire))
        .map(|at| at.x)
        .fold(f64::MAX, f64::min);
    let letters = of(block).flat_map(|wire| wire.text_verts.as_chunks::<4>().0.iter());
    let middle = |quad: &[crate::scene::pipeline::text_gpu::TextVertex; 4]| {
        quad.iter()
            .map(|v| f64::from(v.pos[0]) + f64::from(v.pos_low[0]))
            .sum::<f64>()
            / 4.0
            - origin
    };
    let outline = |hatches: &[crate::scene::model::hatch_model::HatchModel]| {
        let points = hatches.iter().flat_map(|hatch| {
            hatch
                .boundary
                .iter()
                .map(|at| hatch.world_origin[0] + f64::from(at[0]) - origin)
        });
        ends(points)
    };
    // A picture shows inside its triangles and every outline that cuts it.
    let picture = content.images.iter().flat_map(|plot| {
        let verts = plot.image.verts.iter();
        let xs = verts.map(|v| f64::from(v.pos[0]) + f64::from(v.pos_low[0]) - origin);
        let shown = ends(xs);
        let clips = plot
            .clips
            .iter()
            .map(|ring| ends(ring.iter().map(|at| at[0] - origin)));
        clips.fold(shown, |shown, clip| {
            vec![shown[0].max(clip[0]), shown[1].min(clip[1])]
        })
    });
    Seen {
        line: ends(
            of(block)
                .flat_map(|wire| points(wire))
                .map(|at| at.x - origin),
        ),
        fill: outline(&content.hatches),
        letters: letters.map(middle).collect(),
        mask: outline(&content.wipeouts),
        picture: ends(picture),
        written: of(block)
            .flat_map(|wire| &wire.searchable_text)
            .map(|run| run.text.as_str())
            .collect(),
    }
}

fn near(got: &[f64], want: &[f64]) -> bool {
    got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3)
}

#[rstest]
#[case::drawn_on_the_front(How::OnTheFront)]
#[case::drawn_on_the_front_with_clip(How::WithClip)]
#[case::drawn_flat_and_stood_up(How::StoodUp)]
#[case::in_a_block_stood_up(How::InABlock)]
fn an_upright_block_shows_what_its_boundary_lets(#[case] how: How) {
    let (mut app, handles) = cut_panel(how, "N R 5,0 15,30");
    let content = app.extents_plot_job().expect("a page").content;
    let seen = seen(&content, handles);
    for (what, got) in [
        ("the line", &seen.line),
        ("the fill", &seen.fill),
        ("the mask", &seen.mask),
        ("the picture", &seen.picture),
    ] {
        assert!(near(got, &[5.0, 15.0]), "{how:?}: {what}: {got:?}");
    }
    let letters = &seen.letters;
    assert!(
        letters.len() > 3 && letters.iter().all(|x| (5.0..=15.0).contains(x)),
        "{letters:?}"
    );
    // What a file with real text has of it.
    assert_eq!(seen.written, "H".repeat(letters.len()), "{how:?}");
    // On the screen its lines go by the same rule.
    let name = handles[0].value().to_string();
    let wires = scene(&mut app).entity_wires();
    let shown = wires
        .iter()
        .filter(|wire| wire.name == name && !wire.points.is_empty());
    let xs =
        ends(shown.flat_map(|wire| (0..wire.points.len()).map(|i| wire.point_world(i, 0.0).x)));
    assert!(near(&xs, &[5.0, 15.0]), "{how:?}, on the screen: {xs:?}");
}

/// Inside out: what lies in the boundary is hidden.
#[test]
fn an_upright_block_hides_what_an_inverted_boundary_covers() {
    let (app, handles) = cut_panel(How::OnTheFront, "N I R 5,0 15,30");
    let content = app.extents_plot_job().expect("a page").content;
    let seen = seen(&content, handles);
    assert!(
        near(&seen.line, &[0.0, 20.0]) && near(&seen.fill, &[0.0, 20.0]),
        "{:?}",
        seen.line
    );
    assert!(
        seen.letters.iter().all(|x| !(5.0..=15.0).contains(x)),
        "{:?}",
        seen.letters
    );
    let name = handles[0].value().to_string();
    let strokes = content.wires.iter().filter(|wire| wire.name == name);
    let points = strokes.flat_map(|wire| (0..wire.points.len()).map(|i| wire.point_world(i, 0.0)));
    assert_eq!(
        points.filter(|at| at.is_finite()).count(),
        4,
        "the line in two"
    );
}

/// The frame stands where the boundary was drawn, and so does the polyline made of it.
#[test]
fn the_frame_and_the_polyline_of_a_boundary_stand_on_its_plane() {
    let (mut app, [block, _]) = cut_panel(How::OnTheFront, "N R 5,1 15,30");
    run(&mut app, "XCLIPFRAME 1");
    let name = block.value().to_string();
    let corners = |app: &mut OpenCADStudio| -> Vec<[i64; 3]> {
        let wires = scene(app).entity_wires();
        let frame = wires
            .iter()
            .filter(|wire| wire.name == name)
            .find(|wire| wire.points.len() == 5);
        let frame = frame.expect("the frame");
        (0..4)
            .map(|i| {
                frame
                    .point_world(i, 0.0)
                    .to_array()
                    .map(|v| v.round() as i64)
            })
            .collect()
    };
    let want = [[5, 0, 1], [15, 0, 1], [15, 0, 30], [5, 0, 30]];
    assert_eq!(corners(&mut app), want);
    scene(&mut app).select_entity(block, true);
    run(&mut app, "XCLIP P");
    let document = &scene(&mut app).session.document;
    let made = document.entities().filter_map(|entity| match entity {
        EntityType::LwPolyline(polyline) => Some(polyline),
        _ => None,
    });
    let [polyline] = made.collect::<Vec<_>>()[..] else {
        panic!("one polyline");
    };
    assert!(polyline.is_closed);
    let normal = polyline.normal;
    let placed: Vec<[i64; 3]> = polyline
        .vertices
        .iter()
        .map(|vertex| {
            let at = (vertex.location.x, vertex.location.y, polyline.elevation);
            let normal = (normal.x, normal.y, normal.z);
            let (x, y, z) = crate::entities::transform::ocs_point_to_wcs(at, normal);
            [x, y, z].map(|v| v.round() as i64)
        })
        .collect();
    assert_eq!(placed, want);
}

/// On a plan turned by the user a rectangle runs along the axes it was drawn on.
#[test]
fn a_rectangle_follows_the_axes_of_the_work_plane() {
    let mut app = new_app();
    run(&mut app, "XCLIPFRAME 0");
    let at = |x: f64, y: f64| Vector3::new(x, y, 0.0);
    for k in -40..=40 {
        let y = f64::from(k) * 0.5;
        scene(&mut app).add_entity(EntityType::Line(Line::from_points(
            at(-30.0, y),
            at(30.0, y),
        )));
    }
    run(&mut app, "SELECT ALL \"\"");
    run(&mut app, "-BLOCK STRIPES 0,0,0 P \"\"");
    run(&mut app, "UCS Z 30");
    run(&mut app, "SELECT ALL \"\"");
    run(&mut app, "XCLIP N R 0,0 10,6");
    run(&mut app, "UCS W");
    let wires = scene(&mut app).entity_wires();
    let points = wires
        .iter()
        .flat_map(|wire| (0..wire.points.len()).map(|i| wire.point_world(i, 0.0)));
    let turned = DVec2::from_angle(-30.0_f64.to_radians());
    let placed: Vec<DVec2> = points
        .filter(|at| at.is_finite())
        .map(|at| turned.rotate(at.truncate()))
        .collect();
    assert!(placed.len() > 20, "{}", placed.len());
    let (lo, hi) = placed
        .iter()
        .fold((DVec2::MAX, DVec2::MIN), |(lo, hi), at| {
            (lo.min(*at), hi.max(*at))
        });
    assert!(
        lo.abs_diff_eq(DVec2::ZERO, 0.6) && lo.min_element() > -1e-3,
        "{lo}"
    );
    assert!(
        hi.abs_diff_eq(DVec2::new(10.0, 6.0), 0.6) && hi.y < 6.001 && hi.x < 10.001,
        "{hi}"
    );
}

/// Points picked on things at other heights do not tilt a boundary drawn on a plan.
#[test]
fn points_at_any_height_leave_a_boundary_on_the_plan() {
    let mut app = new_app();
    scene(&mut app).add_entity(EntityType::Line(Line::from_points(
        Vector3::ZERO,
        Vector3::new(9.0, 9.0, 0.0),
    )));
    run(&mut app, "SELECT ALL \"\"");
    run(&mut app, "-BLOCK FLAT 0,0,0 P \"\"");
    for (boundary, corners) in [
        ("N P 0,0,100 100,0,120 100,60,90 0,60,100 \"\"", 4),
        ("N Y P 0,0,100 100,0,120 100,60,90 \"\"", 3),
        ("N Y R 0,0,100 100,60,120", 2),
    ] {
        run(&mut app, "SELECT ALL \"\"");
        run(&mut app, &format!("XCLIP {boundary}"));
        let block = the_block(&mut app).common.handle;
        let document = &scene(&mut app).session.document;
        let filter = crate::scene::pick::xclip::filter_handle(document, block).expect("a clip");
        let Some(document::objects::ObjectType::SpatialFilter(filter)) =
            document.objects.get(&filter)
        else {
            panic!("a filter");
        };
        assert_eq!(
            filter.clip_bound_transform,
            document::types::Matrix4::identity(),
            "{boundary}"
        );
        let points: Vec<[f64; 2]> = filter
            .boundary_points
            .iter()
            .map(|at| [at.x, at.y])
            .collect();
        let all = [[0.0, 0.0], [100.0, 0.0], [100.0, 60.0], [0.0, 60.0]];
        let want = if corners == 2 {
            vec![all[0], all[2]]
        } else {
            all[..corners].to_vec()
        };
        assert_eq!(points, want, "{boundary}");
    }
}

/// The lines of a pattern on a panel that stands upright stay where they were once the
/// panel is cut: they were laid out from the middle of what was left.
#[test]
fn the_pattern_of_a_cut_panel_stays_in_place() {
    let lines = |cut: Option<&str>| -> Vec<f64> {
        let mut app = new_app();
        run(&mut app, "XCLIPFRAME 0");
        let corners =
            [[0.0, 0.0], [20.0, 0.0], [20.0, 12.0], [0.0, 12.0]].map(|[x, y]| Vector2::new(x, y));
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            corners.to_vec(),
            true,
        )));
        let mut hatch = Hatch::new();
        hatch.is_solid = false;
        hatch.paths.push(path);
        hatch.pattern.name = "LINES".into();
        hatch.pattern.lines = vec![document::entities::HatchPatternLine {
            angle: 0.0,
            base_point: Vector2::new(0.0, 0.3),
            offset: Vector2::new(0.0, 0.7),
            dash_lengths: Vec::new(),
        }];
        scene(&mut app).add_entity(EntityType::Hatch(Box::new(hatch)));
        run(&mut app, "SELECT ALL \"\"");
        run(&mut app, "-BLOCK PANEL 0,0,0 P \"\"");
        stand_up(&mut app);
        if let Some(boundary) = cut {
            run(&mut app, "UCS X 90");
            run(&mut app, "SELECT ALL \"\"");
            run(&mut app, &format!("XCLIP {boundary}"));
            run(&mut app, "UCS W");
        }
        // A line 10 under the panel to measure from.
        let from = Line::from_points(
            Vector3::new(0.0, 0.0, -10.0),
            Vector3::new(20.0, 0.0, -10.0),
        );
        let mark = &scene(&mut app)
            .add_entity(EntityType::Line(from))
            .value()
            .to_string();
        run(&mut app, "VIEW FRONT");
        let content = app.extents_plot_job().expect("a page").content;
        let heights = |of_the_mark: bool| {
            let wires = content
                .wires
                .iter()
                .filter(move |wire| (wire.name == *mark) == of_the_mark);
            let points =
                wires.flat_map(|wire| (0..wire.points.len()).map(|i| wire.point_world(i, 0.0)));
            points
                .filter(|at| at.is_finite())
                .map(|at| at.y)
                .collect::<Vec<f64>>()
        };
        let ground = heights(true)[0];
        let mut lines: Vec<f64> = heights(false)
            .into_iter()
            .map(|y| y - ground - 10.0)
            .collect();
        lines.sort_by(f64::total_cmp);
        lines.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        lines
    };
    let whole = lines(None);
    assert!(whole.len() > 15, "{}", whole.len());
    let left = lines(Some("N R 5,3.3 15,9.2"));
    assert!((8..=10).contains(&left.len()), "{left:?}");
    for at in left {
        assert!((3.3..=9.2).contains(&at), "{at}");
        assert!(
            whole.iter().any(|line| (line - at).abs() < 1e-3),
            "{at} is no line of {whole:?}"
        );
    }
}

/// A text cut on a plan was written whole to an SVG, past the boundary.
#[test]
fn a_text_cut_by_a_boundary_is_written_as_far_as_it_shows() {
    let mut app = new_app();
    let mut text = Text::new();
    (text.value, text.height) = ("HALF WAY ACROSS".into(), 1.0);
    scene(&mut app).add_entity(EntityType::Text(Box::new(text)));
    run(&mut app, "SELECT ALL \"\"");
    run(&mut app, "-BLOCK WORDS 0,0,0 P \"\"");
    run(&mut app, "SELECT ALL \"\"");
    run(&mut app, "XCLIP N R -1,-1 5,5");
    let content = app.extents_plot_job().expect("a page").content;
    let runs: Vec<_> = content
        .wires
        .iter()
        .flat_map(|wire| &wire.searchable_text)
        .collect();
    let letters: usize = content
        .wires
        .iter()
        .map(|wire| wire.text_verts.len() / 4)
        .sum();
    let [run] = runs[..] else {
        panic!("{runs:?}");
    };
    assert!(
        "HALF WAY ACROSS".starts_with(&run.text) && run.text.len() < 12,
        "{run:?}"
    );
    assert_eq!(
        run.text.chars().filter(|c| !c.is_whitespace()).count(),
        letters,
        "{run:?}"
    );
    assert!(run.adv_width < 6.5 && run.origin[0].abs() < 1e-6, "{run:?}");
}

/// A text in a block scaled unevenly is written as the block's explosion
/// draws it: as high, as wide and leaning as much (#6395).
#[rstest]
#[case([1.0, 2.0], 0.0)]
#[case([2.0, 1.0], 0.0)]
#[case([2.0, 2.0], 0.0)]
#[case([1.0, 1.0], 0.0)]
#[case([1.0, 2.0], 30.0)]
#[case([2.0, 1.0], 90.0)]
fn a_text_in_a_stretched_block_is_written_as_it_is_drawn(#[case] scale: [f64; 2], #[case] turn: f64) {
    let mut app = new_app();
    let mut text = Text::new();
    (text.value, text.height, text.width_factor) = ("TEST 123".into(), 2.5, 0.8);
    text.insertion_point = Vector3::new(3.0, 2.0, 0.0);
    text.rotation = turn.to_radians();
    scene(&mut app).add_entity(EntityType::Text(Box::new(text)));
    run(&mut app, "SELECT ALL \"\"");
    run(&mut app, "-BLOCK STRETCHED 0,0,0 D \"\"");
    let mut insert = Insert::new("STRETCHED".to_string(), Vector3::new(20.0, 5.0, 0.0));
    insert.set_x_scale(scale[0]);
    insert.set_y_scale(scale[1]);
    scene(&mut app).add_entity(EntityType::Insert(Box::new(insert)));
    // Where the baseline starts and ends and where a capital's top is, with
    // the foot of the same capital.
    let placed = |app: &mut OpenCADStudio| {
        let content = app.extents_plot_job().expect("a page").content;
        let runs: Vec<_> = content.wires.iter().flat_map(|wire| &wire.searchable_text).cloned().collect();
        let [run] = &runs[..] else { panic!("{runs:?}") };
        let way = DVec2::from_angle(f64::from(run.rotation));
        let (wide, tall) = (f64::from(run.adv_width), f64::from(run.height));
        let foot = DVec2::new(run.origin[0], run.origin[1]);
        let up = way.perp() * if run.mirrored { -1.0 } else { 1.0 } + way * f64::from(run.shear);
        [foot, foot + way * wide, foot + up * tall]
    };
    let block = placed(&mut app);
    let whole = the_block(&mut app).common.handle;
    scene(&mut app).select_entity(whole, true);
    run(&mut app, "EXPLODE");
    let apart = placed(&mut app);
    // A page starts where its drawing does: compare from the start of the text.
    for (a, b) in block.iter().zip(&apart) {
        let off = ((*a - block[0]) - (*b - apart[0])).length();
        assert!(off < 1e-3, "{scale:?} at {turn}: {block:?} against {apart:?}");
    }
}
