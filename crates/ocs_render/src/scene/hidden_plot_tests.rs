//! A view that plots in Hidden leaves out what lies behind a face, as the screen does:
//! lines, texts, hatches, masks and pictures end where the face begins, on a plan of
//! the Model tab, in any other view of it and in a viewport.

use document::entities::{
    AcisData, BoundaryEdge, BoundaryPath, Face3D, Hatch, HatchPatternLine, Insert, Line,
    LwPolyline, LwVertex, PolylineEdge, RasterImage, Solid3D, Text, Viewport, ViewportRenderMode,
    Wipeout,
};
use document::tables::linetype::LineTypeElement;
use document::tables::{Layer, LineType};
use document::types::{Transparency, Vector2, Vector3};
use document::{EntityType, Handle};
use glam::DVec3;

use crate::scene::model::hatch_model::HatchModel;
use crate::scene::model::solid_model;
use crate::scene::model::wire_model::WireModel;
use crate::scene::plot_hiding::{Hiding, Sight};
use crate::scene::project::PlotImage;
use crate::scene::Scene;

const HIDDEN: Option<ViewportRenderMode> = Some(ViewportRenderMode::HiddenLine);

/// A view whose right is the x of the drawing. The cover hides 4 to 12 of what lies on
/// the ground behind it, along the line that shows across the middle of the page.
#[derive(Clone, Copy, Debug, PartialEq)]
enum View {
    Plan,
    /// The Model tab from the front, above.
    Aslant,
    /// The same view through a viewport of a sheet.
    Sheet,
}

const VIEWS: [View; 3] = [View::Plan, View::Aslant, View::Sheet];

impl View {
    /// The y of the ground behind the middle of the cover.
    fn behind(self) -> f64 {
        if self == View::Plan {
            0.0
        } else {
            10.0
        }
    }

    fn target(self) -> DVec3 {
        DVec3::new(0.0, self.behind(), 0.0)
    }
}

#[derive(Clone, Copy, Debug)]
enum Cover {
    Solid,
    Face,
    FaceInABlock,
}

fn solid(body: Option<ocs_solid::model::Brep>) -> EntityType {
    let sat = crate::scene::convert::acis_export::solid_to_sat(&body.expect("a body"));
    let mut solid = Solid3D::new();
    solid.acis_data = AcisData::from_sat(&sat.expect("sat").to_sat_string());
    EntityType::Solid3D(Box::new(solid))
}

/// A cover 8 by 10, at a height of 10, over the middle of `[4, 12]`.
fn cover(kind: Cover) -> EntityType {
    if let Cover::Solid = kind {
        return solid(solid_model::box_solid([8.0, 0.0, 10.0], 8.0, 10.0, 0.5));
    }
    let [a, b, c, d] =
        [[4.0, -5.0], [12.0, -5.0], [12.0, 5.0], [4.0, 5.0]].map(|[x, y]| Vector3::new(x, y, 10.0));
    EntityType::Face3D(Box::new(Face3D::new(a, b, c, d)))
}

fn line(from: [f64; 3], to: [f64; 3]) -> EntityType {
    let [a, b] = [from, to].map(|[x, y, z]| Vector3::new(x, y, z));
    EntityType::Line(Line::from_points(a, b))
}

/// A drawing under a cover.
struct Drawing {
    scene: Scene,
    view: View,
}

impl Drawing {
    fn new(view: View, kind: Cover) -> Self {
        let mut scene = Scene::new();
        match kind {
            Cover::FaceInABlock => {
                scene.define_block_raw("ROOF", Vector3::ZERO, vec![cover(Cover::Face)]);
                let roof = Insert::new("ROOF", Vector3::ZERO);
                scene.add_entity(EntityType::Insert(Box::new(roof)));
            }
            _ => {
                scene.add_entity(cover(kind));
            }
        }
        Self { scene, view }
    }

    fn add(&mut self, entity: EntityType) -> Handle {
        self.scene.add_entity(entity)
    }

    /// A line on the ground from 0 to 16 behind the cover.
    fn add_line(&mut self) -> Handle {
        let y = self.view.behind();
        self.add(line([0.0, y, 0.0], [16.0, y, 0.0]))
    }

    /// Everything of the plot that is drawn as lines, and what goes with them.
    fn plot(&mut self, mode: Option<ViewportRenderMode>) -> Plot {
        self.scene.populate_meshes_from_document();
        let scene = &mut self.scene;
        match self.view {
            View::Plan => {
                let (wires, _) = scene.plot_wire_groups(mode);
                let mut fills = scene.paper_plot_hatches().as_ref().clone();
                let mut masks = scene.paper_plot_wipeouts().as_ref().clone();
                let mut images = scene.paper_plot_images();
                scene.hide_in_plan(mode, &mut fills, &mut masks, &mut images);
                Plot {
                    wires,
                    patterns: Vec::new(),
                    fills,
                    masks,
                    images,
                }
            }
            View::Aslant => {
                let mut camera = scene.view_state.camera.borrow().clone();
                camera.projection = crate::scene::view::camera::Projection::Orthographic;
                camera.rotation = glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_4);
                camera.target = self.view.target();
                let (wires, _) = scene.plot_wire_groups_seen(mode, &[], Some(&camera));
                let (patterns, fills, masks, images) = scene.tab_view_fills(&camera, mode);
                Plot {
                    wires,
                    patterns,
                    fills,
                    masks,
                    images,
                }
            }
            View::Sheet => {
                if scene.session.current_layout == "Model" {
                    scene
                        .session
                        .document
                        .add_layout("Sheet")
                        .expect("unique layout");
                    scene.set_current_layout("Sheet".to_string());
                    let mut viewport = Viewport::new();
                    (viewport.width, viewport.height) = (100.0, 100.0);
                    viewport.view_height = 100.0;
                    let target = self.view.target();
                    viewport.view_target = Vector3::new(target.x, target.y, target.z);
                    viewport.view_direction = Vector3::new(0.0, -1.0, 1.0);
                    scene.add_entity(EntityType::Viewport(Box::new(viewport)));
                }
                let (_, wires) = scene.plot_wire_groups(mode);
                let (patterns, fills, masks, images) =
                    scene.viewport_plot_fills_skipping(mode, &[]);
                Plot {
                    wires,
                    patterns,
                    fills,
                    masks,
                    images,
                }
            }
        }
    }
}

struct Plot {
    wires: Vec<WireModel>,
    patterns: Vec<(WireModel, f32)>,
    fills: Vec<HatchModel>,
    masks: Vec<HatchModel>,
    images: Vec<PlotImage>,
}

fn point(wire: &WireModel, i: usize) -> DVec3 {
    wire.point_world(i, 0.0)
}

fn strokes(wire: &WireModel) -> Vec<[DVec3; 2]> {
    let pairs = (1..wire.points.len()).map(|i| [point(wire, i - 1), point(wire, i)]);
    pairs
        .filter(|pair| pair.iter().all(|at| at.is_finite()))
        .collect()
}

fn fill_corners(wire: &WireModel) -> Vec<DVec3> {
    let low = |i: usize| wire.fill_tris_low.get(i).copied().unwrap_or([0.0; 3]);
    let corner = |(i, high): (usize, &[f32; 3])| {
        DVec3::from(high.map(f64::from)) + DVec3::from(low(i).map(f64::from))
    };
    wire.fill_tris.iter().enumerate().map(corner).collect()
}

fn area(triangles: &[DVec3]) -> f64 {
    let area =
        |t: &[DVec3; 3]| ((t[1] - t[0]).truncate().perp_dot((t[2] - t[0]).truncate())).abs() / 2.0;
    triangles.as_chunks::<3>().0.iter().map(area).sum()
}

impl Plot {
    fn of(&self, handle: Handle) -> Vec<&WireModel> {
        let name = handle.value().to_string();
        let named = |wire: &&WireModel| wire.name == name;
        self.wires
            .iter()
            .chain(self.patterns.iter().map(|(wire, _)| wire))
            .filter(named)
            .collect()
    }

    fn strokes(&self, handle: Handle) -> Vec<[DVec3; 2]> {
        self.of(handle).into_iter().flat_map(strokes).collect()
    }

    /// The stretches of x the lines of an object take.
    fn stretches(&self, handle: Handle) -> Vec<[f64; 2]> {
        stretches(self.strokes(handle))
    }
}

fn stretches(strokes: Vec<[DVec3; 2]>) -> Vec<[f64; 2]> {
    let mut parts: Vec<[f64; 2]> = strokes
        .iter()
        .map(|[a, b]| [a.x.min(b.x), a.x.max(b.x)])
        .collect();
    parts.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut joined: Vec<[f64; 2]> = Vec::new();
    for [from, to] in parts {
        match joined.last_mut() {
            Some(last) if from <= last[1] + 1e-3 => last[1] = last[1].max(to),
            _ => joined.push([from, to]),
        }
    }
    joined
}

fn near(got: &[[f64; 2]], want: &[[f64; 2]]) -> bool {
    let near = |(a, b): (&[f64; 2], &[f64; 2])| (0..2).all(|i| (a[i] - b[i]).abs() < 2e-3);
    got.len() == want.len() && got.iter().zip(want).all(near)
}

/// The line behind plotted whole, over the solid or the face before it.
#[test]
fn a_line_ends_where_the_face_before_it_begins() {
    for view in VIEWS {
        for kind in [Cover::Solid, Cover::Face, Cover::FaceInABlock] {
            let mut drawing = Drawing::new(view, kind);
            let behind = drawing.add_line();
            // On the cover, over it, and through it at its middle.
            let on = drawing.add(line([0.0, 0.0, 10.25], [16.0, 0.0, 10.25]));
            let over = drawing.add(line([0.0, 0.0, 15.0], [16.0, 0.0, 15.0]));
            let through = drawing.add(line([8.0, 0.0, 0.0], [8.0, 0.0, 20.0]));
            let plot = drawing.plot(HIDDEN);
            let of = format!("{view:?}, {kind:?}");
            let got = plot.stretches(behind);
            assert!(near(&got, &[[0.0, 4.0], [12.0, 16.0]]), "{of}: {got:?}");
            for whole in [on, over] {
                let got = plot.stretches(whole);
                assert!(near(&got, &[[0.0, 16.0]]), "{of}: {got:?}");
            }
            if view != View::Plan {
                // Seen at 45 degrees it shows before the cover from 0 to 5, and over it
                // from 10.
                let length: f64 = plot
                    .strokes(through)
                    .iter()
                    .map(|[a, b]| a.distance(*b))
                    .sum();
                assert!(
                    (length - 15.0 * 0.5_f64.sqrt()).abs() < 0.5,
                    "{of}: {length}"
                );
            }
            // The wireframe hides nothing.
            let plot = drawing.plot(Some(ViewportRenderMode::Wireframe3D));
            let got = plot.stretches(behind);
            assert!(
                near(&got, &[[0.0, 16.0]]),
                "{of}, in the wireframe: {got:?}"
            );
        }
    }
}

/// A face came out filled with its colour. It is empty, its outline goes behind
/// another as any line does, and so do the edges of a solid.
#[test]
fn a_face_is_empty_and_goes_behind_another() {
    for view in VIEWS {
        for kind in [Cover::Solid, Cover::Face, Cover::FaceInABlock] {
            let mut drawing = Drawing::new(view, kind);
            let y = view.behind();
            let corner = |x: f64, dy: f64| Vector3::new(x, y + dy, 0.0);
            let low = Face3D::new(
                corner(0.0, -1.0),
                corner(16.0, -1.0),
                corner(16.0, 1.0),
                corner(0.0, 1.0),
            );
            let low = drawing.add(EntityType::Face3D(Box::new(low)));
            // Beside it on the page.
            let beside = drawing.add(solid(solid_model::box_solid(
                [8.0, y + 3.0, 0.0],
                16.0,
                2.0,
                0.5,
            )));
            let plot = drawing.plot(HIDDEN);
            let of = format!("{view:?}, {kind:?}");
            assert!(
                plot.wires.iter().all(|wire| wire.fill_tris.is_empty()),
                "{of}: a face is filled"
            );
            for (what, handle) in [("face", low), ("solid", beside)] {
                let got = plot.stretches(handle);
                assert!(
                    near(&got, &[[0.0, 4.0], [12.0, 16.0]]),
                    "{of}, {what}: {got:?}"
                );
            }
        }
    }
}

/// What is too small to show was measured by the size of the whole drawing, or by the
/// zoom of the screen: with a solid lost far away, or in a view of all of it, tens of
/// metres were nothing.
#[test]
fn neither_a_solid_lost_far_away_nor_the_zoom_change_what_is_hidden() {
    for view in VIEWS {
        for kind in [Cover::Solid, Cover::Face] {
            let mut drawing = Drawing::new(view, kind);
            let lost = [-350_000.0, -6_300_000.0, 0.0];
            drawing.add(solid(solid_model::box_solid(lost, 1.0, 1.0, 1.0)));
            drawing.scene.view_state.camera.borrow_mut().distance = 1e7;
            let behind = drawing.add_line();
            // A plate a hundredth above a line, beside the cover.
            let y = view.behind();
            let corner = |x: f64, dy: f64| Vector3::new(x, y + dy, 0.01);
            let plate = Face3D::new(
                corner(24.0, -1.0),
                corner(32.0, -1.0),
                corner(32.0, 1.0),
                corner(24.0, 1.0),
            );
            drawing.add(EntityType::Face3D(Box::new(plate)));
            let under = drawing.add(line([20.0, y, 0.0], [36.0, y, 0.0]));
            let plot = drawing.plot(HIDDEN);
            let got = plot.stretches(behind);
            assert!(
                near(&got, &[[0.0, 4.0], [12.0, 16.0]]),
                "{view:?}, {kind:?}: {got:?}"
            );
            let got = plot.stretches(under);
            assert!(
                near(&got, &[[20.0, 24.0], [32.0, 36.0]]),
                "{view:?}, {kind:?}, a plate: {got:?}"
            );
        }
    }
}

/// A long pipe hides its own axis. How far its faces stray from it is what lies across
/// it, and not a share of its length.
#[test]
fn a_long_pipe_hides_its_axis() {
    // A face 100 long of a pipe with a radius of 1 and 24 of them.
    let turn = std::f64::consts::TAU / 24.0;
    let at = |angle: f64, x: f64| [x, angle.sin(), angle.cos()];
    let normal = |angle: f64| [0.0, angle.sin() as f32, angle.cos() as f32];
    let off = crate::scene::project::facet_sagitta(
        [at(0.0, 0.0), at(0.0, 100.0), at(turn, 100.0)],
        [normal(0.0), normal(0.0), normal(turn)],
    );
    assert!((off - (1.0 - (turn / 2.0).cos())).abs() < 1e-4, "{off}");
    for view in VIEWS {
        let mut drawing = Drawing {
            scene: Scene::new(),
            view,
        };
        let pipe = solid_model::cylinder_solid([0.0, 0.0, 0.0], 0.25, 60.0).expect("a pipe");
        let middle = solid_model::centre(&pipe).expect("its centre");
        let lying = solid_model::turned(&pipe, 1, std::f64::consts::FRAC_PI_2, middle);
        let lying = lying.and_then(|pipe| solid_model::centre(&pipe).map(|at| (pipe, at)));
        let (lying, at) = lying.expect("the pipe on its side");
        drawing.add(solid(Some(lying)));
        let axis = drawing.add(line(
            [at[0] - 40.0, at[1], at[2]],
            [at[0] + 40.0, at[1], at[2]],
        ));
        let got = drawing.plot(HIDDEN).stretches(axis);
        let want = [[-40.0, -30.0], [30.0, 40.0]].map(|ends: [f64; 2]| ends.map(|x| x + at[0]));
        assert!(near(&got, &want), "{view:?}: {got:?}");
    }
    // In a block turned a quarter.
    let mut drawing = Drawing {
        scene: Scene::new(),
        view: View::Plan,
    };
    let pipe = solid_model::cylinder_solid([0.0, 0.0, 0.0], 0.25, 60.0).expect("a pipe");
    let lying = solid_model::turned(&pipe, 1, std::f64::consts::FRAC_PI_2, [0.0; 3]);
    let at = lying
        .as_ref()
        .and_then(solid_model::centre)
        .expect("its centre");
    drawing
        .scene
        .define_block_raw("PIPE", Vector3::ZERO, vec![solid(lying)]);
    let mut turned = Insert::new("PIPE", Vector3::ZERO);
    turned.rotation = std::f64::consts::FRAC_PI_2;
    drawing.add(EntityType::Insert(Box::new(turned)));
    let axis = drawing.add(line(
        [-at[1], at[0] - 40.0, at[2]],
        [-at[1], at[0] + 40.0, at[2]],
    ));
    let shown = drawing.plot(HIDDEN).strokes(axis);
    let shown: f64 = shown.iter().map(|[a, b]| a.distance(*b)).sum();
    assert!((shown - 20.0).abs() < 0.01, "in a turned block: {shown}");
}

/// Lines drawn on a slope show whole though their places are given to the millimetre, and
/// what lies under a thin wall, long and turned, does not show through it.
#[test]
fn what_is_drawn_on_a_slope_shows_and_a_thin_wall_hides() {
    for view in VIEWS {
        let mut drawing = Drawing {
            scene: Scene::new(),
            view,
        };
        let y = view.behind();
        // A hillside that rises to the back, a metre for each two.
        let height = |x: f64, y: f64| 0.31 * x + 0.5 * y;
        let at = |x: f64, dy: f64| Vector3::new(x, y + dy, height(x, y + dy));
        for (a, b, c) in [
            (at(0.0, -4.0), at(16.0, -4.0), at(16.0, 4.0)),
            (at(0.0, -4.0), at(16.0, 4.0), at(0.0, 4.0)),
        ] {
            drawing.add(EntityType::Face3D(Box::new(Face3D::new(a, b, c, c))));
        }
        let round = |v: f64| (v * 1000.0).round() / 1000.0;
        let drawn: Vec<Handle> = (0..40)
            .map(|k| {
                let dy = -3.0 + 0.137 * f64::from(k);
                let ends = [1.003, 14.987].map(|x| [x, y + dy, height(x, y + dy)].map(round));
                drawing.add(line(ends[0], ends[1]))
            })
            .collect();
        let [whole, shown] = [
            ViewportRenderMode::Wireframe3D,
            ViewportRenderMode::HiddenLine,
        ]
        .map(|mode| {
            let plot = drawing.plot(Some(mode));
            let lengths = drawn.iter().map(|line| {
                let strokes = plot.strokes(*line);
                strokes.iter().map(|[a, b]| a.distance(*b)).sum::<f64>()
            });
            lengths.collect::<Vec<_>>()
        });
        for (whole, shown) in whole.iter().zip(&shown) {
            assert!((whole - shown).abs() < 1e-4, "{view:?}: {shown} of {whole}");
        }
    }
    // A sheet of a roof, a millimetre thick, hides what is another one under it.
    for view in VIEWS {
        let mut drawing = Drawing {
            scene: Scene::new(),
            view,
        };
        let y = view.behind();
        let sheet = solid_model::box_solid([8.0, y, 5.0], 20.0, 10.0, 0.001).expect("a sheet");
        let middle = solid_model::centre(&sheet).expect("its centre");
        let slope = 30.0_f64.to_radians();
        drawing.add(solid(solid_model::turned(&sheet, 0, slope, middle)));
        let under = |along: f64| {
            [
                middle[0] + along,
                middle[1] + 0.002 * slope.sin(),
                middle[2] - 0.002 * slope.cos(),
            ]
        };
        let under = drawing.add(line(under(-8.0), under(8.0)));
        let got = drawing.plot(HIDDEN).strokes(under);
        assert!(got.is_empty(), "{view:?}, under a sheet: {got:?}");
    }
    // A wall 100 long and a tenth thick, turned 30 degrees: from the front its back edges
    // are behind it.
    let turn = glam::DVec2::from_angle(30.0_f64.to_radians());
    let place = |along: f64, back: f64, z: f64| {
        let at = turn * along + turn.perp() * back;
        Vector3::new(at.x, at.y, z)
    };
    let mut scene = Scene::new();
    let front = [(-50.0, 0.0), (50.0, 0.0), (50.0, 3.0), (-50.0, 3.0)]
        .map(|(along, z)| place(along, 0.0, z));
    let [a, b, c, d] = front;
    scene.add_entity(EntityType::Face3D(Box::new(Face3D::new(a, b, c, d))));
    let [from, to] = [-40.0, 40.0].map(|along| place(along, 0.1, 1.5));
    let behind = scene.add_entity(EntityType::Line(Line::from_points(from, to)));
    let mut camera = scene.view_state.camera.borrow().clone();
    camera.projection = crate::scene::view::camera::Projection::Orthographic;
    camera.rotation = glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let (wires, _) = scene.plot_wire_groups_seen(HIDDEN, &[], Some(&camera));
    let name = behind.value().to_string();
    assert!(
        wires.iter().all(|wire| wire.name != name),
        "a line a tenth behind the wall shows"
    );
}

/// A line that ends with the face before it, give or take how exact a drawing is, leaves
/// no speck beside it.
#[test]
fn a_line_as_long_as_the_face_leaves_nothing_beside_it() {
    for view in VIEWS {
        for kind in [Cover::Solid, Cover::Face] {
            for (from, to) in [
                (4.0 - 1e-6, 12.0 + 1e-6),
                (6.0, 12.0 + 1e-6),
                (4.0 - 1e-6, 9.0),
            ] {
                let mut drawing = Drawing::new(view, kind);
                let y = view.behind();
                let behind = drawing.add(line([from, y, 0.0], [to, y, 0.0]));
                let got = drawing.plot(HIDDEN).strokes(behind);
                assert!(
                    got.is_empty(),
                    "{view:?}, {kind:?}, {from} to {to}: {got:?}"
                );
            }
        }
    }
}

/// A part of a circle stays as round as the whole one: on a plan it came out as the few
/// sides the screen draws it from.
#[test]
fn a_circle_partly_hidden_stays_round() {
    for view in VIEWS {
        let mut drawing = Drawing::new(view, Cover::Face);
        let middle = DVec3::new(8.0, view.behind() - 300.0, 0.0);
        let circle = document::entities::Circle::from_coords(middle.x, middle.y, 0.0, 300.0);
        let circle = drawing.add(EntityType::Circle(circle));
        let strokes = drawing.plot(HIDDEN).strokes(circle);
        // Where on the ground a point of the page is: a view from the front, above, shows
        // it lower.
        let on_the_ground = |at: DVec3| match view {
            View::Plan => at,
            _ => DVec3::new(at.x, at.y / 0.5_f64.sqrt() + view.target().y, 0.0),
        };
        for [a, b] in &strokes {
            let off = 300.0 - on_the_ground((*a + *b) / 2.0).distance(middle);
            assert!(off.abs() < 0.02, "{view:?}: {off} off the circle");
        }
        // Its top is behind the middle of the cover.
        let top = strokes
            .iter()
            .flatten()
            .filter(|at| (at.x - 8.0).abs() < 3.99 && at.y > -1.0);
        assert_eq!(top.count(), 0, "{view:?}");
    }
}

/// A wide line drawn on a wall, just before it or on a floor is not cut by it; one on the
/// floor at the foot of a wall is, up to its middle. So is one in a block, or in a block
/// within another, unless the block has lines along it that look another way.
#[test]
fn a_wide_line_shows_whole_on_the_face_it_is_drawn_on() {
    for view in [View::Aslant, View::Sheet] {
        let mut drawing = Drawing {
            scene: Scene::new(),
            view,
        };
        let y = view.behind();
        drawing.add(solid(solid_model::box_solid([8.0, y, 0.0], 20.0, 4.0, 8.0)));
        let line = |normal: Vector3, elevation: f64, at: f64| {
            let mut line = LwPolyline::new();
            line.vertices = [2.0, 14.0]
                .map(|x| LwVertex::new(Vector2::new(x, at)))
                .to_vec();
            (line.constant_width, line.normal, line.elevation) = (1.0, normal, elevation);
            EntityType::LwPolyline(line)
        };
        // On the front of the box, where x stays and y goes up, and on its top.
        let bottom = solid_model::box_solid([8.0, y, 0.0], 20.0, 4.0, 8.0)
            .and_then(|b| solid_model::centre(&b));
        let middle = bottom.expect("a centre");
        let (front, up) = (Vector3::new(0.0, -1.0, 0.0), Vector3::new(0.0, 0.0, 1.0));
        let on_the_wall = drawing.add(line(front, 2.0 - y, middle[2]));
        let before_it = drawing.add(line(front, 2.01 - y, middle[2] + 2.0));
        let on_the_floor = drawing.add(line(up, middle[2] + 4.0, y));
        let sign = vec![line(up, 0.0, 0.0)];
        drawing.scene.define_block_raw("SIGN", Vector3::ZERO, sign);
        let mut sign = Insert::new("SIGN", Vector3::new(0.0, middle[2] - 2.0, 2.0 - y));
        sign.normal = front;
        let sign = drawing.add(EntityType::Insert(Box::new(sign)));
        let foot = drawing.add(line(up, middle[2] - 4.0, y - 2.0));
        let kerb = Insert::new("SIGN", Vector3::new(0.0, y - 2.0, middle[2] - 4.0));
        let kerb = drawing.add(EntityType::Insert(Box::new(kerb)));
        // Stood up in one block, and that block stood up again: it lies flat.
        let mut upright = Insert::new("SIGN", Vector3::ZERO);
        upright.normal = front;
        let upright = vec![EntityType::Insert(Box::new(upright))];
        drawing
            .scene
            .define_block_raw("SITE", Vector3::ZERO, upright);
        let mut site = Insert::new("SITE", Vector3::new(0.0, middle[2] - 4.0, 2.0 - y));
        site.normal = front;
        let site = drawing.add(EntityType::Insert(Box::new(site)));
        let both = vec![
            line(front, 2.0 - y, middle[2]),
            line(up, middle[2] - 4.0, y - 2.0),
        ];
        drawing.scene.define_block_raw("BOTH", Vector3::ZERO, both);
        let both = Insert::new("BOTH", Vector3::ZERO);
        let both = drawing.add(EntityType::Insert(Box::new(both)));
        let plot = drawing.plot(HIDDEN);
        for (what, line) in [("line", foot), ("block", kerb), ("block in a block", site)] {
            let wires = plot.of(line);
            let left: f64 = wires.iter().map(|wire| area(&fill_corners(wire))).sum();
            assert!(
                (left - 6.0).abs() < 0.01,
                "{view:?}, {what} at the foot: {left}"
            );
        }
        for (what, line) in [
            ("wall", on_the_wall),
            ("just before it", before_it),
            ("floor", on_the_floor),
            ("block", sign),
            ("block of two", both),
        ] {
            let wires = plot.of(line);
            assert!(
                wires.iter().all(|wire| wire.fill_tris.is_empty()),
                "{view:?}, {what}: cut"
            );
            let got = plot.stretches(line);
            assert!(near(&got, &[[2.0, 14.0]]), "{view:?}, {what}: {got:?}");
        }
    }
}

/// The dashes that are left stay where the whole line has them.
#[test]
fn a_dashed_line_keeps_its_dashes_in_place() {
    for view in VIEWS {
        let mut drawing = Drawing::new(view, Cover::Face);
        let handle = drawing.add_line();
        let mut dashes = LineType::new("DASHES");
        dashes.add_element(LineTypeElement::dash(1.0));
        dashes.add_element(LineTypeElement::space(0.5));
        dashes.pattern_length = 1.5;
        let document = &mut drawing.scene.session.document;
        dashes.handle = document.allocate_handle();
        document.line_types.add(dashes).expect("linetype");
        document
            .get_entity_mut(handle)
            .expect("the line")
            .common_mut()
            .linetype = "DASHES".into();
        drawing.scene.bump_geometry();
        let plot = drawing.plot(HIDDEN);
        let got = plot.stretches(handle);
        assert!(near(&got, &[[0.0, 4.0], [12.0, 16.0]]), "{view:?}: {got:?}");
        for wire in plot.of(handle) {
            assert!(
                wire.pattern_length() > 0.0,
                "{view:?}: the linetype is gone"
            );
            let (points, stations) = (&wire.points, &wire.pattern_stations);
            assert_eq!(stations.len(), points.len() + 1, "{view:?}");
            assert!(
                (stations[points.len()] - 16.0).abs() < 1e-3,
                "{view:?}: {stations:?}"
            );
            for (i, station) in stations[..points.len()].iter().enumerate() {
                assert!(
                    (f64::from(*station) - point(wire, i).x).abs() < 1e-3,
                    "{view:?}"
                );
            }
        }
    }
}

/// Dashes too small to be any on the page plot as a whole line, cut like any other.
#[test]
fn a_line_with_dashes_too_small_for_the_page_is_cut_too() {
    let mut drawing = Drawing::new(View::Sheet, Cover::Face);
    let handle = drawing.add_line();
    let mut dashes = LineType::new("DUST");
    dashes.add_element(LineTypeElement::dash(5e-6));
    dashes.add_element(LineTypeElement::space(5e-6));
    dashes.pattern_length = 1e-5;
    let document = &mut drawing.scene.session.document;
    dashes.handle = document.allocate_handle();
    document.line_types.add(dashes).expect("linetype");
    document
        .get_entity_mut(handle)
        .expect("the line")
        .common_mut()
        .linetype = "DUST".into();
    document.header.paper_space_linetype_scaling = false;
    drawing.plot(HIDDEN);
    let views = drawing
        .scene
        .session
        .document
        .entities_mut()
        .filter_map(|entity| match entity {
            EntityType::Viewport(viewport) => Some(viewport),
            _ => None,
        });
    // At a twentieth, a whole dash is less than the plot tells apart.
    views
        .filter(|viewport| viewport.view_height == 100.0)
        .for_each(|viewport| viewport.view_height = 2000.0);
    drawing.scene.bump_geometry();
    let got = drawing.plot(HIDDEN).stretches(handle);
    assert!(near(&got, &[[0.0, 0.2], [0.6, 0.8]]), "{got:?}");
}

/// Whether the outline of a clip, one ring under the even-odd rule, holds a point.
fn holds(ring: &[[f64; 2]], [x, y]: [f64; 2]) -> bool {
    let sides = ring.iter().zip(ring.iter().cycle().skip(1));
    let crossed = sides.filter(|(a, b)| {
        (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
    });
    crossed.count() % 2 == 1
}

/// A text behind the middle of the cover shows its first and last letters, cut by the
/// edge of the face; one wholly behind it is not there, to be read either.
#[test]
fn a_text_shows_as_far_as_the_face() {
    let text = |x: f64, y: f64, words: &str| {
        let mut text = Text::new();
        text.value = words.into();
        text.insertion_point = Vector3::new(x, y - 0.5, 0.0);
        text.height = 1.0;
        EntityType::Text(Box::new(text))
    };
    for view in VIEWS {
        let mut drawing = Drawing::new(view, Cover::Solid);
        let y = view.behind();
        let long = drawing.add(text(0.0, y, "HHHHHHHHHHHHHHHHHHHH"));
        let short = drawing.add(text(7.0, y, "HH"));
        let beside = drawing.add(text(20.0, y, "HH"));
        let letters = |wires: &[&WireModel]| -> Vec<f64> {
            let quads = wires
                .iter()
                .flat_map(|wire| wire.text_verts.as_chunks::<4>().0);
            quads
                .map(|quad| {
                    quad.iter()
                        .map(|v| f64::from(v.pos[0]) + f64::from(v.pos_low[0]))
                        .sum::<f64>()
                        / 4.0
                })
                .collect()
        };
        let whole = letters(&drawing.plot(None).of(long));
        assert!(
            whole.iter().copied().fold(0.0, f64::max) > 13.0,
            "{view:?}: {whole:?}"
        );
        let plot = drawing.plot(HIDDEN);
        assert!(
            plot.of(short).is_empty(),
            "{view:?}: a text behind the solid"
        );
        assert!(
            plot.of(beside).iter().all(|wire| wire.plot_clip.is_none()),
            "{view:?}"
        );
        let left = plot.of(long);
        let shown = letters(&left);
        assert!(
            !shown.is_empty() && shown.len() < whole.len(),
            "{view:?}: {shown:?} of {whole:?}"
        );
        assert!(
            shown.iter().all(|x| !(5.0..=11.0).contains(x)),
            "{view:?}: {shown:?}"
        );
        // What is written of it are those letters.
        let runs = left.iter().flat_map(|wire| &wire.searchable_text);
        let written: Vec<usize> = runs.map(|run| run.text.len()).collect();
        assert_eq!(
            (written.len(), written.iter().sum()),
            (2, shown.len()),
            "{view:?}: {written:?}"
        );
        let clip = left
            .iter()
            .find_map(|wire| wire.plot_clip.as_deref())
            .expect("a clip");
        let middle = left
            .iter()
            .flat_map(|wire| &wire.text_verts)
            .map(|v| f64::from(v.pos[1]));
        let (count, sum) = middle.fold((0.0, 0.0), |(count, sum), y| (count + 1.0, sum + y));
        for (x, shows) in [
            (1.0, true),
            (3.9, true),
            (4.1, false),
            (8.0, false),
            (11.9, false),
            (12.1, true),
        ] {
            assert_eq!(holds(clip, [x, sum / count]), shows, "{view:?}: at {x}");
        }
    }
}

fn square(from: [f64; 2], to: [f64; 2], solid: bool) -> EntityType {
    let corners = [from, [to[0], from[1]], to, [from[0], to[1]]].map(|[x, y]| Vector2::new(x, y));
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        corners.to_vec(),
        true,
    )));
    let mut hatch = Hatch::new();
    hatch.is_solid = solid;
    hatch.paths.push(path);
    if !solid {
        hatch.pattern.name = "LINES".into();
        hatch.pattern.lines = vec![HatchPatternLine {
            angle: 0.0,
            base_point: Vector2::new(from[0], from[1] + 0.25),
            offset: Vector2::new(0.0, 0.5),
            dash_lengths: Vec::new(),
        }];
    }
    EntityType::Hatch(Box::new(hatch))
}

/// The lines of a pattern end at the face, a solid fill is not drawn in Hidden, as on
/// the screen, and a mask covers only what shows of it.
#[test]
fn hatches_and_masks_end_where_the_face_begins() {
    for view in VIEWS {
        let mut drawing = Drawing::new(view, Cover::Solid);
        let y = view.behind();
        let pattern = drawing.add(square([0.0, y - 1.0], [16.0, y + 1.0], false));
        let fill = drawing.add(square([0.0, y - 1.0], [16.0, y + 1.0], true));
        let mask = Wipeout::rectangular(Vector3::new(0.0, y - 1.0, 0.0), 16.0, 2.0);
        let mask = drawing.add(EntityType::Wipeout(Box::new(mask)));
        let plot = drawing.plot(HIDDEN);
        assert!(
            plot.fills.iter().all(|hatch| hatch.entity != Some(fill)),
            "{view:?}: filled"
        );
        let of = |hatches: &[HatchModel], handle: Handle| {
            hatches
                .iter()
                .find(|hatch| hatch.entity == Some(handle))
                .cloned()
        };
        let lines = match of(&plot.fills, pattern) {
            Some(hatch) => hatch
                .pattern_segments_for_plot()
                .into_iter()
                .map(|ends| ends.map(|[x, y]| DVec3::new(x, y, 0.0)))
                .collect(),
            None => plot
                .patterns
                .iter()
                .flat_map(|(wire, _)| strokes(wire))
                .collect(),
        };
        let got = stretches(lines);
        assert!(near(&got, &[[0.0, 4.0], [12.0, 16.0]]), "{view:?}: {got:?}");
        let mask = of(&plot.masks, mask).expect("the mask");
        let xs = mask
            .boundary
            .iter()
            .map(|at| mask.world_origin[0] + f64::from(at[0]));
        let mut xs: Vec<i64> = xs
            .filter(|x| x.is_finite())
            .map(|x| x.round() as i64)
            .collect();
        xs.sort_unstable();
        xs.dedup();
        assert_eq!(xs, [0, 4, 12, 16], "{view:?}");
        // One that is hidden whole does not plot.
        let mut drawing = Drawing::new(view, Cover::Face);
        drawing.add(square([5.0, y - 1.0], [11.0, y + 1.0], false));
        let plot = drawing.plot(HIDDEN);
        assert!(
            plot.fills.is_empty() && plot.patterns.is_empty(),
            "{view:?}"
        );
    }
}

/// The shaft of an arrow has no width, and so no area: it ends where a face begins as any
/// line does, whether that hides something of the head or not.
#[test]
fn the_shaft_of_an_arrow_ends_where_the_face_begins() {
    for view in VIEWS {
        for (head, stretches, left) in [
            (8.0, vec![[0.0, 4.0]], 2.0),
            (14.0, vec![[0.0, 4.0], [12.0, 14.0], [14.0, 16.0]], 0.0),
        ] {
            let mut drawing = Drawing::new(view, Cover::Face);
            let mut arrow = LwPolyline::new();
            arrow.vertices = [0.0, head, 16.0]
                .map(|x| LwVertex::new(Vector2::new(x, view.behind())))
                .to_vec();
            arrow.vertices[1].start_width = 2.0;
            let arrow = drawing.add(EntityType::LwPolyline(arrow));
            let plot = drawing.plot(HIDDEN);
            let [wire] = plot.of(arrow)[..] else {
                panic!("{view:?}: {} wires", plot.of(arrow).len());
            };
            let lines = wire.points.split(|at| !at[0].is_finite());
            let ends = |line: &[[f32; 3]]| {
                [line[0][0], line[line.len() - 1][0]].map(|x| (f64::from(x) * 1e3).round() / 1e3)
            };
            let ends: Vec<[f64; 2]> = lines.filter(|line| !line.is_empty()).map(ends).collect();
            assert_eq!(ends, stretches, "{view:?}, a head from {head}");
            assert_eq!(wire.taper_widths.len(), wire.points.len());
            let head = area(&fill_corners(wire));
            assert!((head - left).abs() < 0.01, "{view:?}: {head}");
        }
    }
}

/// A wide line and a picture are left as far as they show.
#[test]
fn a_wide_line_and_a_picture_end_where_the_face_begins() {
    let file = std::env::temp_dir().join(format!("ocs-hidden-plot-{}.png", std::process::id()));
    image::RgbImage::from_pixel(8, 8, image::Rgb([30, 160, 60]))
        .save(&file)
        .expect("a picture");
    for view in VIEWS {
        let mut drawing = Drawing::new(view, Cover::Face);
        let y = view.behind();
        let mut band = LwPolyline::new();
        band.vertices = [0.0, 16.0]
            .map(|x| LwVertex::new(Vector2::new(x, y)))
            .to_vec();
        band.constant_width = 1.0;
        let band = drawing.add(EntityType::LwPolyline(band));
        let at = Vector3::new(0.0, y - 1.0, 0.0);
        let picture = RasterImage::new(&file.to_string_lossy(), at, 16.0, 2.0);
        drawing.add(EntityType::RasterImage(Box::new(picture)));
        let hidden = RasterImage::new(
            &file.to_string_lossy(),
            Vector3::new(5.0, y - 1.0, 0.0),
            2.0,
            2.0,
        );
        drawing.add(EntityType::RasterImage(Box::new(hidden)));
        let plot = drawing.plot(HIDDEN);
        let [wire] = plot.of(band)[..] else {
            panic!("{view:?}: {} wires", plot.of(band).len());
        };
        let fill = fill_corners(wire);
        assert!(wire.points.is_empty(), "{view:?}: its line is drawn too");
        assert!(
            (area(&fill) - 8.0).abs() < 0.01,
            "{view:?}: {}",
            area(&fill)
        );
        assert!(
            fill.iter().all(|at| !(4.01..=11.99).contains(&at.x)),
            "{view:?}: {fill:?}"
        );
        let [picture] = &plot.images[..] else {
            panic!("{view:?}: {} pictures", plot.images.len());
        };
        let corners: Vec<DVec3> = (picture.image.verts.iter())
            .map(|v| DVec3::from(v.pos.map(f64::from)) + DVec3::from(v.pos_low.map(f64::from)))
            .collect();
        let height = if view == View::Plan {
            2.0
        } else {
            2.0 * 0.5_f64.sqrt()
        };
        assert!(
            (area(&corners) - 8.0 * height).abs() < 0.01,
            "{view:?}: {}",
            area(&corners)
        );
        for (vertex, at) in picture.image.verts.iter().zip(&corners) {
            assert!(!(4.01..=11.99).contains(&at.x), "{view:?}: {at}");
            assert!(
                (f64::from(vertex.uv[0]) - at.x / 16.0).abs() < 1e-3,
                "{view:?}: {vertex:?}"
            );
        }
    }
    let _ = std::fs::remove_file(&file);
}

/// An object that does not plot hides nothing, and neither does a face one sees
/// through; a solid one sees through hides, as on the screen.
#[test]
fn what_does_not_plot_hides_nothing() {
    for view in VIEWS {
        for (kind, clear, plots, hides) in [
            (Cover::Solid, 0, false, false),
            (Cover::Face, 0, false, false),
            (Cover::Solid, 128, true, true),
            (Cover::Face, 128, true, false),
        ] {
            let mut drawing = Drawing {
                scene: Scene::new(),
                view,
            };
            let mut layer = Layer::new("COVER");
            layer.is_plottable = plots;
            drawing
                .scene
                .session
                .document
                .layers
                .add(layer)
                .expect("layer");
            let mut cover = cover(kind);
            cover.common_mut().layer = "COVER".into();
            cover.common_mut().transparency = Transparency::new(clear);
            drawing.add(cover);
            let behind = drawing.add_line();
            let got = drawing.plot(HIDDEN).stretches(behind);
            let want: &[[f64; 2]] = if hides {
                &[[0.0, 4.0], [12.0, 16.0]]
            } else {
                &[[0.0, 16.0]]
            };
            assert!(
                near(&got, want),
                "{view:?}, {kind:?}, clear {clear}, plots {plots}: {got:?}"
            );
        }
    }
}

/// In a perspective a face hides what lies behind it from the eye, and not straight
/// behind it.
#[test]
fn a_perspective_hides_what_lies_behind_a_face_from_the_eye() {
    let mut scene = Scene::new();
    let corner = |x: f64, z: f64| Vector3::new(x, -50.0, z);
    let face = Face3D::new(
        corner(-2.0, -2.0),
        corner(2.0, -2.0),
        corner(2.0, 2.0),
        corner(-2.0, 2.0),
    );
    scene.add_entity(EntityType::Face3D(Box::new(face)));
    // Half as far from the eye it takes twice the page: 4 to each side.
    let level = scene.add_entity(line([-10.0, 0.0, 0.0], [10.0, 0.0, 0.0]));
    let far = scene.add_entity(line([-20.0, 100.0, 1.0], [20.0, 100.0, 1.0]));
    // This one comes from behind the eye, over the face.
    let past = scene.add_entity(line([0.0, -300.0, 30.0], [0.0, 0.0, 30.0]));
    scene
        .session
        .document
        .add_layout("Sheet")
        .expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    let mut viewport = Viewport::new();
    (viewport.width, viewport.height) = (200.0, 200.0);
    // An eye 100 from the target: 200 * 12 / 24.
    (viewport.view_height, viewport.lens_length) = (200.0, 12.0);
    viewport.status.perspective = true;
    viewport.view_target = Vector3::ZERO;
    viewport.view_direction = Vector3::new(0.0, -1.0, 0.0);
    scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    let (_, wires) = scene.plot_wire_groups(HIDDEN);
    let plot = Plot {
        wires,
        patterns: vec![],
        fills: vec![],
        masks: vec![],
        images: vec![],
    };
    let got = plot.stretches(level);
    assert!(near(&got, &[[-10.0, -4.0], [4.0, 10.0]]), "{got:?}");
    let got = plot.stretches(far);
    assert!(near(&got, &[[-10.0, -4.0], [4.0, 10.0]]), "{got:?}");
    let shown: f64 = plot.strokes(past).iter().map(|[a, b]| a.distance(*b)).sum();
    assert!(shown > 60.0, "what is before the eye shows: {shown}");
}

/// A fill that runs on past the eye of a perspective is cut there, where it has no place
/// on the page, before a face takes its part.
#[test]
fn a_fill_past_the_eye_is_cut_before_it() {
    let sight = Sight {
        target: DVec3::ZERO,
        middle: glam::DVec2::ZERO,
        axes: [DVec3::X, DVec3::Y, DVec3::Z],
        scale: 1.0,
        eye: Some(10.0),
        depths: [f64::NEG_INFINITY, 9.99],
        reach: Some(100.0),
    };
    let filled = |name: &str, [a, b, c, d]: [[f32; 3]; 4]| {
        let mut wire = WireModel::solid(name.into(), Vec::new(), [1.0; 4], false);
        wire.fill_tris = vec![a, b, c, a, c, d];
        wire
    };
    let mut face = filled(
        "1",
        [
            [1.0, -1.0, 1.0],
            [3.0, -1.0, 1.0],
            [3.0, 1.0, 1.0],
            [1.0, 1.0, 1.0],
        ],
    );
    face.fill_is_3d = true;
    // It rises to the left, 3 for each 1, and passes beside the eye.
    let slope = filled(
        "2",
        [
            [-4.0, -0.5, 20.0],
            [4.0, -0.5, -4.0],
            [4.0, 0.5, -4.0],
            [-4.0, 0.5, 20.0],
        ],
    );
    let no_meshes = std::iter::empty::<&std::sync::Arc<_>>();
    let hiding = Hiding::new(sight, no_meshes, false, [&face]).expect("a face");
    let mut wires = vec![slope];
    hiding.cut_wires(&mut wires, &document::Document::new());
    let corners: Vec<DVec3> = wires.iter().flat_map(fill_corners).collect();
    let (lo, hi) = corners.iter().fold((f64::MAX, f64::MIN), |(lo, hi), at| {
        (lo.min(at.x), hi.max(at.x))
    });
    // From beside the eye to where it goes under the face.
    assert!(
        (lo + 1.99 / 3.0).abs() < 1e-3 && (hi - 7.0 / 3.0).abs() < 1e-3,
        "{lo} to {hi}"
    );
    let across = (hi - lo) * 10.0_f64.sqrt();
    let sides: f64 = corners
        .as_chunks::<3>()
        .0
        .iter()
        .map(|[a, b, c]| (*b - *a).cross(*c - *a).length() / 2.0)
        .sum();
    assert!((sides - across).abs() < 0.01, "{sides} of {across}");
}

/// A long edge ended up to a sixty-fourth of its length away from the face before it.
#[test]
fn a_long_edge_ends_at_the_face_too() {
    for view in VIEWS {
        let mut drawing = Drawing::new(view, Cover::Solid);
        let y = view.behind();
        let beam = drawing.add(solid(solid_model::box_solid(
            [0.0, y, 0.0],
            2000.0,
            2.0,
            0.5,
        )));
        let got = drawing.plot(HIDDEN).stretches(beam);
        let ends: Vec<f64> = got
            .iter()
            .flatten()
            .copied()
            .filter(|x| x.abs() < 40.0)
            .collect();
        assert_eq!(ends.len(), 2, "{view:?}: {got:?}");
        assert!(
            (ends[0] - 4.0).abs() < 0.02 && (ends[1] - 12.0).abs() < 0.02,
            "{view:?}: {ends:?}"
        );
    }
}

/// A material colours the faces of a solid and not its edges, which took its colour in
/// a plot.
#[test]
fn the_edges_of_a_solid_with_a_material_keep_its_colour() {
    for view in VIEWS {
        let mut drawing = Drawing {
            scene: Scene::new(),
            view,
        };
        let document = &mut drawing.scene.session.document;
        let mut material = document::objects::Material::new();
        material.handle = document.allocate_handle();
        material.name = "Slate".into();
        material.diffuse_color.flag = 1;
        material.diffuse_color.rgb = Some(0);
        let handle = material.handle;
        document.objects.insert(
            handle,
            document::objects::ObjectType::Material(Box::new(material)),
        );
        let mut solid = cover(Cover::Solid);
        solid.common_mut().color = document::types::Color::from_index(5);
        solid.common_mut().material_flags = 3;
        solid.common_mut().material_handle = Some(handle);
        let solid = drawing.add(solid);
        for mode in [
            ViewportRenderMode::HiddenLine,
            ViewportRenderMode::Wireframe3D,
        ] {
            let plot = drawing.plot(Some(mode));
            let colors: Vec<_> = plot.of(solid).iter().map(|wire| wire.color).collect();
            assert!(
                !colors.is_empty() && colors.iter().all(|c| c[..3] == [0.0, 0.0, 1.0]),
                "{view:?}: {colors:?}"
            );
        }
    }
}
