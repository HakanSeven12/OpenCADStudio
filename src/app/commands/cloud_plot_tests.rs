//! The points of a cloud in a plot. A view that shows them on the screen plots
//! them too, at their place and under the lines of the drawing. The cloud is
//! made up, at the coordinates of a survey: four patches of 2 m, each of its own
//! colour and level, at the corners of a square of 20 m. The drawing has a short
//! line through the middle of each, drawn before the cloud came.

use super::las_attach_tests::{attach, E, N};
use super::test_support::new_app;
use super::*;
use crate::app::control::gpu_available;
use crate::output::pdf_export::PlotContent;
use crate::scene::model::point_cloud::las::{TestFile, TestPoint};
use crate::scene::model::point_cloud::{test_held_lock, test_hold_thinned};
use document::entities::ViewportRenderMode::{self, *};
use document::types::Vector3;
use document::EntityType;
use glam::{DVec2, DVec3};

/// The middle of each patch from the corner of the survey, and its colour.
const PATCHES: [([f64; 3], [u8; 3]); 4] = [
    ([2.0, 2.0, 50.0], [200, 40, 40]),
    ([22.0, 2.0, 53.0], [40, 170, 60]),
    ([22.0, 22.0, 57.0], [50, 60, 210]),
    ([2.0, 22.0, 61.0], [210, 160, 30]),
];
const PHOTO: [u8; 3] = [90, 90, 90];

fn cloud_file(name: &str) -> std::path::PathBuf {
    let steps = || (-40..=40).map(|step| f64::from(step) * 0.025);
    let mut points = Vec::new();
    for ([x, y, z], rgb) in PATCHES {
        for (dx, dy) in steps().flat_map(|dx| steps().map(move |dy| (dx, dy))) {
            points.push(TestPoint {
                at: [x + dx, y + dy, z].map(|v| (v * 1000.0).round() as i32),
                class: 2,
                rgb: rgb.map(u16::from),
                ..Default::default()
            });
        }
    }
    let mut file = TestFile::new(2, 3, points);
    file.offset = [E, N, 0.0];
    file.write(&format!("plot-{name}.las"))
}

fn middle(patch: usize) -> DVec3 {
    DVec3::from(PATCHES[patch].0) + DVec3::new(E, N, 0.0)
}

fn vector(at: DVec3) -> Vector3 {
    Vector3::new(at.x, at.y, at.z)
}

fn scene(app: &mut OpenCADStudio) -> &mut crate::scene::Scene {
    &mut app.tabs[app.active_tab].scene
}

/// Runs a command. Another test may have let go of the cloud meanwhile.
fn run(app: &mut OpenCADStudio, line: &str) {
    super::las_attach_tests::run(app, line);
    app.finish_cloud_reads();
}

/// A drawing with the lines and what `more` adds, and then the cloud.
fn survey_with(name: &str, more: impl FnOnce(&mut OpenCADStudio)) -> (OpenCADStudio, [Handle; 4]) {
    let mut app = new_app();
    let lines = std::array::from_fn(|patch| {
        let half = DVec3::new(0.1, 0.0, 0.0);
        let ends = [middle(patch) - half, middle(patch) + half].map(vector);
        let line = document::entities::Line::from_points(ends[0], ends[1]);
        scene(&mut app).add_entity(EntityType::Line(line))
    });
    more(&mut app);
    attach(&mut app, "-POINTCLOUDATTACH", &cloud_file(name));
    scene(&mut app).selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let _ = app.on_plot_dialog_open();
    (app, lines)
}

fn survey(name: &str) -> (OpenCADStudio, [Handle; 4]) {
    survey_with(name, |_| {})
}

/// A box of 6 m by 6 m under or over a patch, 1 m high.
fn add_box(app: &mut OpenCADStudio, patch: usize, level: f64) {
    let half = DVec3::new(3.0, 3.0, 0.0);
    let (from, to) = (middle(patch) - half, middle(patch) + half);
    run(
        app,
        &format!(
            "BOX {},{},{level} {},{},{} ",
            from.x,
            from.y,
            to.x,
            to.y,
            level + 1.0
        ),
    );
    let solids = scene(app).session.document.entities();
    assert!(
        solids
            .filter(|entity| matches!(entity, EntityType::Solid3D(_)))
            .count()
            > 0
    );
}

fn show_sheet(app: &mut OpenCADStudio) {
    let switch = crate::ui::messages::LayoutMsg::Switch("Layout1".into());
    let _ = app.update(Message::Layout(switch));
}

/// The one viewport of Layout1, on the survey seen from `from`.
fn viewport(app: &mut OpenCADStudio, mode: ViewportRenderMode, from: DVec3) -> Handle {
    show_sheet(app);
    let scene = scene(app);
    let viewports: Vec<Handle> = scene
        .session
        .document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Viewport(viewport) if viewport.id > 1 => Some(viewport.common.handle),
            _ => None,
        })
        .collect();
    let [handle] = viewports[..] else {
        panic!("{viewports:?}")
    };
    let Some(EntityType::Viewport(viewport)) = scene.session.document.get_entity_mut(handle) else {
        unreachable!()
    };
    (viewport.width, viewport.height) = (160.0, 120.0);
    viewport.view_target = vector(DVec3::new(E + 12.0, N + 12.0, 55.0));
    viewport.view_center = Vector3::ZERO;
    viewport.view_direction = vector(from.normalize());
    viewport.view_height = 36.0;
    viewport.render_mode = mode;
    viewport.shade_plot_mode = 0;
    scene.notify_viewport_changed(handle);
    scene.bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
    app.finish_cloud_reads();
    handle
}

/// Where a plot draws the middle of a line, and its place in the draw order.
fn line_in(content: &PlotContent, line: Handle) -> (DVec2, f32) {
    let name = line.value().to_string();
    let wire = content
        .wires
        .iter()
        .find(|wire| wire.name == name)
        .expect("the line");
    let ends: Vec<DVec2> = (0..wire.points.len())
        .map(|k| {
            let low = wire.points_low.get(k).unwrap_or([0.0; 3]);
            let along = |axis: usize| f64::from(wire.points[k][axis]) + f64::from(low[axis]);
            DVec2::new(along(0), along(1))
        })
        .filter(|end| end.is_finite())
        .collect();
    (
        ends.iter().sum::<DVec2>() / ends.len() as f64,
        wire.draw_depth,
    )
}

/// Where a plan draws the middle of each patch. The line in the first may be hidden
/// under a face: the patches are the corners of a square.
fn patches_in(content: &PlotContent, lines: &[Handle; 4]) -> [DVec2; 4] {
    let [b, c, d] = [1, 2, 3].map(|patch| line_in(content, lines[patch]).0);
    [b + d - c, b, c, d]
}

/// Whether a plot has a line at all.
fn plots(content: &PlotContent, line: Handle) -> bool {
    let name = line.value().to_string();
    content.wires.iter().any(|wire| wire.name == name)
}

/// What the pictures of a plot show at a place of its content, in the order they
/// are drawn: the colour, and their place in the draw order.
fn pictures_at(content: &PlotContent, at: DVec2) -> Vec<([u8; 3], f32)> {
    let holds = |ring: &Vec<[f64; 2]>| {
        let sides = ring.iter().zip(ring.iter().cycle().skip(1));
        let crossed = sides.filter(|(a, b)| {
            (a[1] > at.y) != (b[1] > at.y)
                && at.x < a[0] + (at.y - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        });
        crossed.count() % 2 == 1
    };
    let mut found = Vec::new();
    for plot in content
        .images
        .iter()
        .filter(|plot| plot.clips.iter().all(holds))
    {
        let image = &plot.image;
        let corner = |k: usize| {
            let along = |axis: usize| {
                f64::from(image.corners[k][axis]) + f64::from(image.corners_low[k][axis])
            };
            DVec2::new(along(0), along(1))
        };
        let (from, along, up) = (corner(0), corner(1) - corner(0), corner(3) - corner(0));
        let (u, v) = (
            (at - from).dot(along) / along.length_squared(),
            (at - from).dot(up) / up.length_squared(),
        );
        let (width, height) = (i64::from(image.width), i64::from(image.height));
        let (col, row) = (
            (u * width as f64) as i64,
            ((1.0 - v) * height as f64) as i64,
        );
        // The points lie a few pixels apart.
        let around = (row - 15..=row + 15).flat_map(|y| (col - 15..=col + 15).map(move |x| (x, y)));
        let pixel = |(x, y): &(i64, i64)| {
            let at = (y * width + x) as usize * 4;
            let pixel = &image.pixels[at..at + 4];
            (pixel[3] >= 128).then(|| [pixel[0], pixel[1], pixel[2]])
        };
        let nearest = around
            .filter(|(x, y)| (0..width).contains(x) && (0..height).contains(y))
            .filter(|at| pixel(at).is_some())
            .min_by_key(|(x, y)| (x - col).pow(2) + (y - row).pow(2));
        found.extend(
            nearest
                .and_then(|at| pixel(&at))
                .map(|rgb| (rgb, image.draw_depth)),
        );
    }
    found
}

fn alike(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3)
}

/// Whether what is drawn last at a place are the points of `patch`. In a shaded
/// viewport their colour comes mixed with the paper between them.
fn shows(seen: &[([u8; 3], f32)], patch: usize) -> bool {
    let away = |a: [u8; 3], b: [u8; 3]| -> u32 {
        a.iter()
            .zip(b)
            .map(|(a, b)| u32::from(a.abs_diff(b)).pow(2))
            .sum()
    };
    let known = PATCHES.iter().map(|(_, rgb)| *rgb).chain([PHOTO, [255; 3]]);
    seen.last().is_some_and(|(rgb, _)| {
        let nearest = known
            .enumerate()
            .min_by_key(|(_, known)| away(*rgb, *known));
        nearest.is_some_and(|(k, _)| k == patch)
    })
}

/// Every patch is plotted where the line through it is, in its colour and under
/// the line, and the middle of the square is left clear.
fn check(content: &PlotContent, lines: &[Handle; 4], of: &str) {
    let mut centre = DVec2::ZERO;
    for (patch, line) in lines.iter().enumerate() {
        let (at, order) = line_in(content, *line);
        let seen = pictures_at(content, at);
        assert!(shows(&seen, patch), "{of}, patch {patch} at {at}: {seen:?}");
        assert!(
            seen.iter().all(|(_, under)| *under < order),
            "{of}, patch {patch}: over its line"
        );
        centre += at / 4.0;
    }
    let seen = pictures_at(content, centre);
    assert!(seen.is_empty(), "{of}, no points: {seen:?}");
}

const ABOVE: DVec3 = DVec3::Z;
const ASIDE: DVec3 = DVec3::new(-1.0, -2.0, 1.5);

/// A viewport that is plotted as lines had no points in its plot.
#[test]
fn a_viewport_plotted_as_lines_has_its_points_under_them() {
    if !gpu_available() {
        return;
    }
    let (mut app, lines) = survey("sheet");
    for mode in [Wireframe3D, HiddenLine] {
        for from in [ABOVE, ASIDE] {
            viewport(&mut app, mode, from);
            let page = app.layout_plot_page_for("Layout");
            check(&page.content, &lines, &format!("{mode:?} from {from}"));
        }
    }
    // The 2D wireframe shows no points on the screen either.
    viewport(&mut app, Wireframe2D, ABOVE);
    assert!(app.layout_plot_page_for("Layout").content.images.is_empty());
}

/// The sheet saved as a picture file, which goes by way of the SVG, has them too.
#[test]
fn a_picture_file_of_a_sheet_has_its_points() {
    if !gpu_available() {
        return;
    }
    let (mut app, lines) = survey("picture");
    viewport(&mut app, Wireframe3D, ABOVE);
    let page = app.layout_plot_page_for("Layout");
    let (width, height) = ((page.paper_w * 8.0) as u32, (page.paper_h * 8.0) as u32);
    let picture = crate::app::update::file::raster_page_rgba(&page, width, height).expect("pixels");
    for (patch, line) in lines.iter().enumerate() {
        let (at, _) = line_in(&page.content, *line);
        let on_page = (at + DVec2::new(page.offset_x, page.offset_y)) * f64::from(page.scale) * 8.0;
        // Beside the line, which lies over the middle of the patch.
        let pixel = picture.get_pixel(on_page.x as u32, height - on_page.y as u32 - 8);
        let [r, g, b, _] = pixel.0;
        assert!(
            shows(&[([r, g, b], 0.0)], patch),
            "patch {patch}: {pixel:?}"
        );
    }
}

/// The plot goes by the style the viewport plots in, not the one it shows.
#[test]
fn the_shade_plot_of_a_viewport_says_whether_its_points_plot() {
    if !gpu_available() {
        return;
    }
    let (mut app, lines) = survey("shade-plot");
    let handle = viewport(&mut app, Wireframe2D, ABOVE);
    let mut plotted = |mode: i16| {
        let scene = scene(&mut app);
        if let Some(EntityType::Viewport(viewport)) = scene.session.document.get_entity_mut(handle)
        {
            viewport.shade_plot_mode = mode;
        }
        app.layout_plot_page_for("Layout").content
    };
    check(&plotted(2), &lines, "Hidden");
    check(&plotted(3), &lines, "Rendered");
    assert!(plotted(1).images.is_empty(), "Wireframe");
}

/// A window of a sheet plots every viewport as lines, the shaded ones too.
#[test]
fn a_window_of_a_sheet_has_the_points_of_its_viewports() {
    if !gpu_available() {
        return;
    }
    let (mut app, lines) = survey("sheet-window");
    for mode in [Wireframe3D, GouraudShaded] {
        let handle = viewport(&mut app, mode, ABOVE);
        let Some(EntityType::Viewport(shown)) = scene(&mut app).session.document.get_entity(handle)
        else {
            unreachable!()
        };
        let (x, y) = (shown.center.x, shown.center.y);
        let page = app
            .area_plot_job((x - 90.0, y - 70.0, x + 90.0, y + 70.0))
            .expect("a page");
        check(&page.content, &lines, &format!("{mode:?}"));
    }
}

/// The Model tab had no points in its plots, whatever its style and its view.
#[test]
fn the_model_tab_plots_its_points_as_it_shows_them() {
    if !gpu_available() {
        return;
    }
    let (mut app, lines) = survey("model");
    for style in ["WIREFRAME3D", "HIDDENLINE", "GOURAUDSHADED"] {
        run(&mut app, &format!("VSCURRENT {style}"));
        for view in [
            "VIEW TOP",
            "turned",
            "VIEW SWISO",
            "PERSPECTIVE 1",
            "PERSPECTIVE 0",
        ] {
            match view {
                "turned" => {
                    let turn = glam::Quat::from_rotation_z(0.5);
                    scene(&mut app).view_state.camera.borrow_mut().rotation = turn;
                }
                _ => run(&mut app, view),
            }
            run(&mut app, "ZOOM E");
            let pages = [app.extents_plot_job(), app.display_plot_job()];
            for (page, area) in pages.into_iter().zip(["extents", "display"]) {
                let page = page.expect("a page");
                check(&page.content, &lines, &format!("{style}, {view}, {area}"));
            }
        }
    }
    run(&mut app, "VSCURRENT WIREFRAME2D");
    assert!(app
        .extents_plot_job()
        .expect("a page")
        .content
        .images
        .is_empty());
}

/// A window plots the points inside it, as sharp as the plot asks for.
#[test]
fn a_window_of_the_model_plots_its_points_at_the_resolution_of_the_plot() {
    if !gpu_available() {
        return;
    }
    let (mut app, lines) = survey("window");
    run(&mut app, "VSCURRENT WIREFRAME3D");
    let at = middle(1);
    app.plot_ui.plot_dialog.fit_to_paper = true;
    let window = (at.x - 1.5, at.y - 1.5, at.x + 1.5, at.y + 1.5);
    let page = app.area_plot_job(window).expect("a page");
    let (place, _) = line_in(&page.content, lines[1]);
    assert!(shows(&pictures_at(&page.content, place), 1));
    let image = &page.content.images[0].image;
    let across = f64::from(image.corners[1][0] - image.corners[0][0]);
    let dpi = f64::from(image.width) / (across * f64::from(page.scale) / 25.4);
    assert!((250.0..320.0).contains(&dpi), "{dpi} dpi");
    let (left, below) = (
        f64::from(image.corners[0][0]),
        f64::from(image.corners[0][1]),
    );
    assert!(
        left > window.0 - 0.1 && below > window.1 - 0.1,
        "beyond the window: {left} {below}"
    );
}

/// Seen from the side, a model with a cloud alone had no extents: "plot area is
/// empty". Lines beside a cloud set them without it, and cut it.
#[test]
fn the_extents_of_a_view_from_the_side_reach_the_cloud() {
    if !gpu_available() {
        return;
    }
    let (mut app, lines) = survey("extents");
    scene(&mut app).erase_entities(&lines[1..]);
    for style in ["WIREFRAME3D", "GOURAUDSHADED"] {
        run(&mut app, &format!("VSCURRENT {style}"));
        for view in ["VIEW SWISO", "PERSPECTIVE 1", "PERSPECTIVE 0"] {
            run(&mut app, view);
            run(&mut app, "ZOOM E");
            let page = app.extents_plot_job().expect("a page");
            let (x, y, width, height) = page.clip.expect("a window");
            let through = app.model_plot_view();
            let from = through
                .camera
                .as_ref()
                .map_or(DVec2::ZERO, |to| through.place(to.target));
            for patch in 0..4 {
                let at = through.place(middle(patch)) - from;
                assert!(
                    shows(&pictures_at(&page.content, at), patch),
                    "{style}, {view}: {patch}"
                );
                let on_page = at + DVec2::new(page.offset_x, page.offset_y);
                let to = on_page - DVec2::new(x.into(), y.into());
                let size = DVec2::new(width.into(), height.into());
                assert!(
                    to.min_element() > 0.0 && to.cmplt(size).all(),
                    "{view}: {patch} cut off"
                );
            }
        }
    }
    scene(&mut app).erase_entities(&lines[..1]);
    assert!(app.extents_plot_job().is_some(), "the cloud alone");
    // Nothing of it plots in the 2D wireframe.
    run(&mut app, "VSCURRENT WIREFRAME2D");
    assert!(app.extents_plot_job().is_none());
}

/// Points behind a solid stay hidden where the style hides them, and those in
/// front of one lie over its faces.
#[test]
fn a_solid_hides_the_points_behind_it_and_none_before_it() {
    if !gpu_available() {
        return;
    }
    let (mut app, lines) = survey_with("solids", |app| {
        add_box(app, 0, 70.0);
        add_box(app, 1, 45.0);
    });
    let check_solids = |content: &PlotContent, hides: bool, of: &str| {
        let places = patches_in(content, &lines);
        let at = |patch: usize| pictures_at(content, places[patch]);
        assert_eq!(shows(&at(0), 0), !hides, "{of}, under a box: {:?}", at(0));
        assert_eq!(plots(content, lines[0]), !hides, "{of}, the line under a box");
        assert!(shows(&at(1), 1), "{of}, over a box: {:?}", at(1));
        assert!(shows(&at(2), 2), "{of}, beside the boxes: {:?}", at(2));
        let faces = content
            .wires
            .iter()
            .filter(|wire| !wire.fill_tris.is_empty());
        if let Some(face) = faces.map(|wire| wire.draw_depth).reduce(f32::max) {
            let (_, order) = *at(1).last().expect("the points");
            assert!(
                order >= face,
                "{of}: the face at {face} covers the points at {order}"
            );
        }
        // The first lines of the drawing come before the solids. Where there is no
        // solid the points keep under them.
        let (_, order) = line_in(content, lines[2]);
        assert!(
            at(2).iter().all(|(_, under)| *under < order),
            "{of}: over a line"
        );
    };
    run(&mut app, "VIEW TOP");
    for (style, hides) in [
        ("WIREFRAME3D", false),
        ("HIDDENLINE", true),
        ("GOURAUDSHADED", true),
    ] {
        run(&mut app, &format!("VSCURRENT {style}"));
        let page = app.extents_plot_job().expect("a page");
        check_solids(&page.content, hides, style);
    }
    for (mode, hides) in [(Wireframe3D, false), (HiddenLine, true)] {
        viewport(&mut app, mode, ABOVE);
        check_solids(
            &app.layout_plot_page_for("Layout").content,
            hides,
            &format!("{mode:?}"),
        );
    }
}

/// The same of 3D faces, also in a block. One that is seen through hides nothing.
#[test]
fn a_3d_face_hides_the_points_behind_it_and_none_before_it() {
    if !gpu_available() {
        return;
    }
    for in_block in [false, true] {
        let (mut app, lines) = survey_with(&format!("faces-{in_block}"), |app| {
            let faces =
                [(0, 70.0, 0), (1, 45.0, 0), (3, 75.0, 128)].map(|(patch, level, clear)| {
                    let corner = |x: f64, y: f64| {
                        vector(middle(patch).with_z(level) + DVec3::new(x * 3.0, y * 3.0, 0.0))
                    };
                    let mut face = document::entities::Face3D::new(
                        corner(-1.0, -1.0),
                        corner(1.0, -1.0),
                        corner(1.0, 1.0),
                        corner(-1.0, 1.0),
                    );
                    face.common.transparency = document::types::Transparency::new(clear);
                    EntityType::Face3D(Box::new(face))
                });
            let scene = scene(app);
            if in_block {
                let document = &mut scene.session.document;
                let origin = Vector3::ZERO;
                crate::entities::doc_edit::define_block_raw_doc(document, "FACES", origin, &faces);
                let block = document::entities::Insert::new("FACES", origin);
                scene.add_entity(EntityType::Insert(Box::new(block)));
            } else {
                faces.into_iter().for_each(|face| {
                    scene.add_entity(face);
                });
            }
        });
        run(&mut app, "VIEW TOP");
        let mut contents = Vec::new();
        for style in ["HIDDENLINE", "GOURAUDSHADED"] {
            run(&mut app, &format!("VSCURRENT {style}"));
            contents.push(app.extents_plot_job().expect("a page").content);
        }
        viewport(&mut app, HiddenLine, ABOVE);
        contents.push(app.layout_plot_page_for("Layout").content);
        for (content, of) in contents
            .iter()
            .zip(["hidden", "shaded", "a hidden viewport"])
        {
            let of = format!("{of}, in a block: {in_block}");
            let places = patches_in(content, &lines);
            let at = |patch: usize| pictures_at(content, places[patch]);
            assert!(!shows(&at(0), 0), "{of}, under a face: {:?}", at(0));
            assert!(!plots(content, lines[0]), "{of}, the line under a face");
            assert!(
                shows(&at(1), 1) && shows(&at(2), 2),
                "{of}: {:?} {:?}",
                at(1),
                at(2)
            );
            let faces = content
                .wires
                .iter()
                .filter(|wire| !wire.fill_tris.is_empty());
            let depths: Vec<f32> = faces.map(|wire| wire.draw_depth).collect();
            let (first, last) = depths
                .iter()
                .fold((f32::MAX, f32::MIN), |(first, last), depth| {
                    (first.min(*depth), last.max(*depth))
                });
            assert!(
                at(1).last().is_some_and(|(_, order)| *order >= last),
                "{of}: under its face"
            );
            assert!(
                shows(&at(3), 3) && at(3).iter().all(|(_, under)| *under < first),
                "{of}, under a face that is seen through: {:?}",
                at(3)
            );
            let (_, order) = line_in(content, lines[2]);
            assert!(
                at(2).iter().all(|(_, under)| *under < order),
                "{of}: over a line"
            );
        }
    }
}

/// A photo under the points came over them in the plot, whose order goes by what
/// was drawn first. One over them hides them, as on the screen.
#[test]
fn a_photo_hides_only_the_points_under_it() {
    if !gpu_available() {
        return;
    }
    for (level, hides) in [(0.0, false), (100.0, true)] {
        let (mut app, lines) = survey_with(&format!("photo-{level}"), |app| {
            let photo = std::env::temp_dir().join(format!("ocs-plot-{}.png", std::process::id()));
            image::RgbImage::from_pixel(8, 8, image::Rgb(PHOTO))
                .save(&photo)
                .unwrap();
            let at = middle(0) - DVec3::new(4.0, 4.0, 0.0);
            let photo = document::entities::RasterImage::new(
                &photo.to_string_lossy(),
                Vector3::new(at.x, at.y, level),
                8.0,
                8.0,
            );
            scene(app).add_entity(EntityType::RasterImage(Box::new(photo)));
        });
        run(&mut app, "VSCURRENT WIREFRAME3D");
        run(&mut app, "VIEW TOP");
        let mut contents = vec![app.extents_plot_job().expect("a page").content];
        viewport(&mut app, Wireframe3D, ABOVE);
        contents.push(app.layout_plot_page_for("Layout").content);
        for content in contents {
            let at = |patch: usize| pictures_at(&content, line_in(&content, lines[patch]).0);
            assert!(
                at(0).iter().any(|(rgb, _)| alike(*rgb, PHOTO)),
                "no photo: {:?}",
                at(0)
            );
            assert_eq!(shows(&at(0), 0), !hides, "photo at {level}: {:?}", at(0));
            // Away from the photo the points keep under the lines before it.
            let (_, order) = line_in(&content, lines[2]);
            assert!(shows(&at(2), 2));
            assert!(
                at(2).iter().all(|(_, under)| *under < order),
                "over a line: {:?}",
                at(2)
            );
        }
    }
}

/// What the plot leaves out: a cloud on a layer that does not plot, one on a
/// layer frozen in the viewport and one the view of the model hides.
#[test]
fn a_cloud_that_does_not_plot_or_show_leaves_no_points() {
    if !gpu_available() {
        return;
    }
    let (mut app, _) = survey_with("layers", |app| {
        run(app, "-LAYER M SURVEY ");
    });
    run(&mut app, "VSCURRENT WIREFRAME3D");
    let pictures =
        |app: &OpenCADStudio| app.extents_plot_job().expect("a page").content.images.len();
    assert_eq!(pictures(&app), 1);
    let cloud = crate::ui::window::pc_manager::clouds(&scene(&mut app).session.document, &[]);
    let hidden = std::collections::BTreeSet::from([cloud[0].handle]);
    scene(&mut app).set_hidden_clouds_of(0, hidden);
    assert_eq!(pictures(&app), 0, "hidden in the view");
    scene(&mut app).set_hidden_clouds_of(0, Default::default());

    let handle = viewport(&mut app, Wireframe3D, ABOVE);
    let sheet = |app: &OpenCADStudio| app.layout_plot_page_for("Layout").content.images.len();
    assert_eq!(sheet(&app), 1);
    let layer = scene(&mut app)
        .session
        .document
        .layers
        .get("SURVEY")
        .expect("the layer")
        .handle;
    for frozen in [vec![layer], Vec::new()] {
        let left = usize::from(frozen.is_empty());
        if let Some(EntityType::Viewport(viewport)) =
            scene(&mut app).session.document.get_entity_mut(handle)
        {
            viewport.frozen_layers = frozen;
        }
        scene(&mut app).notify_viewport_changed(handle);
        assert_eq!(sheet(&app), left, "frozen in the viewport");
    }
    run(&mut app, "-LAYER P N SURVEY ");
    assert_eq!(sheet(&app), 0, "on a layer that does not plot");
}

/// A drawing plotted as soon as it was open had no points: they were still being
/// read, and a plot has no later frame.
#[test]
fn a_plot_waits_for_a_cloud_that_is_being_read() {
    if !gpu_available() {
        return;
    }
    let (mut app, _) = survey("read");
    let handle = viewport(&mut app, GouraudShaded, ABOVE);
    let folder = tempfile::tempdir().expect("a temporary folder");
    let path = folder
        .path()
        .join("survey.dwg")
        .to_string_lossy()
        .into_owned();
    let ask = |app: &mut OpenCADStudio, op: &str| {
        let done = app.automation_op(&serde_json::json!({"op": op, "path": path}).to_string());
        assert_eq!(done["ok"], true, "{op}: {done}");
    };
    ask(&mut app, "save");
    // A newer file of the cloud, which nothing has read yet.
    cloud_file("read");
    let mut app = OpenCADStudio::new_for_test();
    ask(&mut app, "open");
    show_sheet(&mut app);
    app.before_plot();
    let Some(EntityType::Viewport(shown)) = scene(&mut app).session.document.get_entity(handle)
    else {
        unreachable!()
    };
    let (centre, scale) = (DVec2::new(shown.center.x, shown.center.y), 120.0 / 36.0);
    let content = app.layout_plot_page_for("Layout").content;
    for patch in 0..4 {
        let away = middle(patch).truncate() - DVec2::new(E + 12.0, N + 12.0);
        let seen = pictures_at(&content, centre + away * scale);
        assert!(shows(&seen, patch), "patch {patch}: {seen:?}");
    }
}

/// A cloud of a large file has some of its points, and a view that comes close asks
/// for the others. A plot is drawn once, so it waits for them.
#[test]
fn a_plot_has_the_points_that_a_large_cloud_left_out() {
    if !gpu_available() {
        return;
    }
    let _held = test_held_lock();
    let (mut app, _) = survey("thinned");
    run(&mut app, "VSCURRENT WIREFRAME3D");
    run(&mut app, "VIEW TOP");
    let covered = |app: &OpenCADStudio| {
        let content = app.extents_plot_job().expect("a page").content;
        let pixels = content.images[0].image.pixels.as_chunks::<4>().0.iter();
        pixels.filter(|pixel| pixel[3] > 0).count()
    };
    let whole = covered(&app);
    let path = std::env::temp_dir().join(format!("ocs-{}-plot-thinned.las", std::process::id()));
    test_hold_thinned(&path, 900).expect("a cloud");
    app.redraw_read_clouds(app.active_tab);
    assert_eq!(covered(&app), whole, "one of every thirty points is held");
    point_cloud::release(&path);
}

/// Each frame of a batch plot has the points inside it.
#[test]
fn the_frames_of_a_batch_plot_have_their_points() {
    if !gpu_available() {
        return;
    }
    let (mut app, lines) = survey("frames");
    run(&mut app, "VSCURRENT WIREFRAME3D");
    run(&mut app, "VIEW TOP");
    for patch in [0, 2] {
        let half = DVec3::new(3.0, 2.0, 0.0);
        app.finish_multiplot_window_pick(Some((middle(patch) - half, middle(patch) + half)));
    }
    // From a sheet as well, which is there again afterwards.
    for sheet in [false, true] {
        if sheet {
            show_sheet(&mut app);
        }
        let layout = scene(&mut app).session.current_layout.clone();
        let (pages, ..) = app.build_multiplot_pages().expect("the pages");
        for (page, patch) in pages.iter().zip([0, 2]) {
            let (at, order) = line_in(&page.content, lines[patch]);
            let seen = pictures_at(&page.content, at);
            assert!(
                shows(&seen, patch) && seen[0].1 < order,
                "{layout}, frame of patch {patch}: {seen:?}"
            );
        }
        assert_eq!(scene(&mut app).session.current_layout, layout);
    }
}
