//! A layer walk hides everything on the layers it leaves out: lines, text,
//! fills, masks, pictures and solids, drawn directly or by a block, in a
//! drawing that was on screen before the walk.

use std::collections::BTreeMap;

use document::entities::*;
use document::tables::Layer;
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};
use rustc_hash::FxHashSet;

use crate::scene::{ChangeKind, Scene};

const SHOWN: &str = "SHOWN";
const WALKED_OUT: &str = "WALKED-OUT";

fn at(x: f64, y: f64) -> Vector3 {
    Vector3::new(x, y, 0.0)
}

fn corners() -> Vec<Vector2> {
    [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]
        .into_iter()
        .map(|[x, y]| Vector2::new(x, y))
        .collect()
}

fn hatch(change: impl FnOnce(&mut Hatch)) -> EntityType {
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(corners(), true)));
    hatch.paths.push(path);
    change(&mut hatch);
    EntityType::Hatch(Box::new(hatch))
}

fn line() -> EntityType {
    EntityType::Line(Line::from_points(at(0.0, 0.0), at(4.0, 4.0)))
}

fn box_solid() -> EntityType {
    let body = crate::scene::model::solid_model::box_solid([0.0; 3], 2.0, 1.0, 1.5).expect("box");
    let sat = crate::scene::convert::acis_export::solid_to_sat(&body).expect("sat");
    let mut solid = Solid3D::new();
    solid.acis_data = AcisData::from_sat(&sat.to_sat_string());
    EntityType::Solid3D(Box::new(solid))
}

/// One object of each kind that draws without a file or a second object.
fn one_of_each_kind() -> Vec<(&'static str, EntityType)> {
    let mut polyline = LwPolyline::new();
    polyline.vertices = corners().into_iter().map(LwVertex::new).collect();
    let mut wide = polyline.clone();
    wide.constant_width = 0.5;
    let mut mesh = PolyfaceMesh::new();
    for corner in corners() {
        mesh.add_vertex(PolyfaceVertex::new(at(corner.x, corner.y)));
    }
    mesh.add_face(PolyfaceFace::quad(1, 2, 3, 4));
    let mut dimension = DimensionLinear::new(at(0.0, 0.0), at(4.0, 0.0));
    dimension.definition_point = at(4.0, 2.0);
    let mut table = Table::new(at(0.0, 4.0), 2, 2);
    table.cell_mut(0, 0).unwrap().set_text("cell");
    let mut old_polyline = Polyline2D::new();
    for corner in corners() {
        old_polyline.add_vertex(Vertex2D::new(at(corner.x, corner.y)));
    }
    let mut grid = PolygonMeshEntity::new();
    (grid.m_vertex_count, grid.n_vertex_count) = (2, 2);
    grid.vertices = [[0.0, 0.0], [4.0, 0.0], [0.0, 4.0], [4.0, 4.0]]
        .into_iter()
        .map(|[x, y]| PolygonMeshVertex::at(at(x, y)))
        .collect();
    let mut helix = Helix::new();
    helix.spline = Spline::from_control_points(3, corners().iter().map(|p| at(p.x, p.y)).collect());
    let [a, b, c, d] = [at(0.0, 0.0), at(4.0, 0.0), at(4.0, 4.0), at(0.0, 4.0)];
    vec![
        ("point", EntityType::Point(Point::at(at(1.0, 1.0)))),
        ("line", line()),
        (
            "circle",
            EntityType::Circle(Circle::from_center_radius(at(2.0, 2.0), 1.0)),
        ),
        (
            "arc",
            EntityType::Arc(Arc::from_center_radius_angles(at(2.0, 2.0), 1.0, 0.0, 2.0)),
        ),
        (
            "ellipse",
            EntityType::Ellipse(Box::new(Ellipse::from_center_axes(
                at(2.0, 2.0),
                at(2.0, 0.0),
                0.5,
            ))),
        ),
        ("polyline", EntityType::LwPolyline(polyline)),
        ("wide polyline", EntityType::LwPolyline(wide)),
        (
            "old polyline",
            EntityType::Polyline2D(Box::new(old_polyline)),
        ),
        (
            "3D polyline",
            EntityType::Polyline3D(Box::new(Polyline3D::from_points(vec![a, b, c]))),
        ),
        (
            "spline",
            EntityType::Spline(Box::new(Spline::from_control_points(3, vec![a, b, c, d]))),
        ),
        ("helix", EntityType::Helix(Box::new(helix))),
        ("ray", EntityType::Ray(Ray::new(a, at(1.0, 1.0)))),
        (
            "construction line",
            EntityType::XLine(XLine::new(a, at(1.0, 1.0))),
        ),
        (
            "multiline",
            EntityType::MLine(Box::new(MLine::from_points(&[a, b]))),
        ),
        (
            "text",
            EntityType::Text(Box::new(Text::with_value("text", a).with_height(1.0))),
        ),
        (
            "multiline text",
            EntityType::MText(Box::new(MText::with_value("text", a))),
        ),
        (
            "dimension",
            EntityType::Dimension(Box::new(Dimension::Linear(dimension))),
        ),
        (
            "leader",
            EntityType::Leader(Box::new(Leader::from_vertices(vec![a, c]))),
        ),
        (
            "multileader",
            EntityType::MultiLeader(Box::new(MultiLeader::with_text("text", c, vec![a]))),
        ),
        (
            "tolerance",
            EntityType::Tolerance(Box::new(Tolerance::with_text(a, "{\\Fgdt;j}%%v0.1"))),
        ),
        ("table", EntityType::Table(Box::new(table))),
        ("solid fill", hatch(|_| {})),
        (
            "pattern fill",
            hatch(|hatch| {
                hatch.is_solid = false;
                hatch.pattern = HatchPattern::new("ANSI31");
                hatch.pattern.lines.push(HatchPatternLine {
                    angle: std::f64::consts::FRAC_PI_4,
                    base_point: Vector2::new(0.0, 0.0),
                    offset: Vector2::new(-0.1, 0.1),
                    dash_lengths: Vec::new(),
                });
            }),
        ),
        (
            "2D solid",
            EntityType::Solid(Box::new(Solid::new(a, b, d, c))),
        ),
        (
            "3D face",
            EntityType::Face3D(Box::new(Face3D::new(a, b, c, d))),
        ),
        ("polyface mesh", EntityType::PolyfaceMesh(Box::new(mesh))),
        ("polygon mesh", EntityType::PolygonMesh(grid)),
        (
            "mesh",
            EntityType::Mesh(Box::new(Mesh::from_quads(
                vec![a, b, c, d],
                &[(0, 1, 2, 3)],
            ))),
        ),
        ("3D solid", box_solid()),
        (
            "mask",
            EntityType::Wipeout(Box::new(Wipeout::polygonal(&corners(), 0.0))),
        ),
        (
            "picture",
            EntityType::RasterImage(Box::new(RasterImage::new(
                "walk-64x32.pattern",
                a,
                64.0,
                32.0,
            ))),
        ),
    ]
}

fn on(layer: &str, mut entity: EntityType) -> EntityType {
    entity.common_mut().layer = layer.into();
    entity
}

fn scene() -> Scene {
    crate::media::region_decoder::PatternDecoder::install();
    let mut scene = Scene::new();
    for name in [SHOWN, WALKED_OUT] {
        let mut layer = Layer::new(name);
        layer.handle = scene.session.document.allocate_handle();
        scene.session.document.layers.add(layer).unwrap();
    }
    scene
}

/// A reference on `layer` to a new block that holds `member`.
fn placed(scene: &mut Scene, name: &str, member: EntityType, layer: &str) -> EntityType {
    scene
        .define_block_from_owned_entities(vec![member], name, glam::DVec3::ZERO)
        .expect("the definition is created");
    on(
        layer,
        EntityType::Insert(Box::new(Insert::new(name, Vector3::ZERO))),
    )
}

/// Shows only `layers`, as a click in the Layer Walk list does.
fn walk(scene: &mut Scene, layers: &[&str]) {
    let visible: FxHashSet<Handle> = layers
        .iter()
        .map(|name| scene.session.document.layers.get(name).unwrap().handle)
        .collect();
    scene.set_active_layer_walk(Some(visible));
}

fn frame(scene: &Scene) -> crate::scene::view::render::Primitive {
    let canvas = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width: 400.0,
        height: 300.0,
    };
    scene.build_viewports(
        canvas,
        ViewportRenderMode::Wireframe2D,
        None,
        false,
        false,
        [1.0; 4],
    )
}

/// What a frame of the current space draws, by view and kind, and how much.
fn drawn(scene: &Scene) -> Vec<(u64, &'static str, usize)> {
    use crate::scene::model::instance_model::expand_stubs;
    let frame = frame(scene);
    let mut counts = Vec::new();
    for view in &frame.viewports {
        let wires = view.wires.upgrade().expect("the scene keeps the set");
        let shown = |wires: &[crate::scene::WireModel]| {
            expand_stubs(wires)
                .iter()
                .filter(|wire| !wire.points.is_empty() || !wire.fill_tris.is_empty())
                .count()
        };
        // The text of a block drawn as an instance stays with its lines.
        let instanced = expand_stubs(&wires)
            .iter()
            .filter(|wire| wire.render_instance.is_some())
            .map(|wire| wire.text_verts.len())
            .sum::<usize>();
        let kinds = [
            ("lines", shown(&wires)),
            ("faces", shown(&view.face3d_wires)),
            ("points", view.points.rows().count()),
            ("text", view.text_verts.vertices().count() + instanced),
            ("fills", view.hatches.len()),
            ("masks", view.wipeout_hatches.len()),
            ("pictures", view.images.len()),
            ("solids", view.meshes.len()),
        ];
        counts.extend(kinds.map(|(kind, count)| (view.instance_id, kind, count)));
    }
    counts.retain(|(_, _, count)| *count > 0);
    counts
}

/// Where the walk is made.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Space {
    Model,
    Sheet,
    EnteredViewport,
}

/// A sheet with two viewports that show the model. Returns the first.
fn add_sheet(scene: &mut Scene) -> Handle {
    scene.session.document.add_layout("Sheet").unwrap();
    scene.set_current_layout("Sheet".into());
    let mut add = |x: f64| {
        let mut viewport = Viewport::new();
        viewport.center = at(x, 40.0);
        (viewport.width, viewport.height, viewport.view_height) = (80.0, 60.0, 40.0);
        scene.add_entity(EntityType::Viewport(Box::new(viewport)))
    };
    let first = add(50.0);
    add(150.0);
    scene.fit_all();
    scene.set_current_layout("Model".into());
    first
}

fn enter(scene: &mut Scene, space: Space, viewport: Handle) {
    if space != Space::Model {
        scene.set_current_layout("Sheet".into());
    }
    if space == Space::EnteredViewport {
        scene.session.active_viewport = Some(viewport);
    }
}

/// Walks away from WALKED-OUT and back with `entity` in `space`. Returns what
/// went wrong, if anything.
fn walk_out_and_back(
    mut scene: Scene,
    space: Space,
    kind: &str,
    entity: EntityType,
) -> Option<String> {
    let viewport = add_sheet(&mut scene);
    enter(&mut scene, space, viewport);
    let empty = drawn(&scene);
    // An object goes into the space shown: the model, unless it is a sheet.
    scene.session.active_viewport = None;
    if space == Space::EnteredViewport {
        scene.set_current_layout("Model".into());
    }
    scene.add_entity(entity);
    enter(&mut scene, space, viewport);
    let before = drawn(&scene);
    if before == empty {
        return Some(format!("{kind}: draws nothing, so the test shows nothing"));
    }
    walk(&mut scene, &["0", SHOWN]);
    let left = drawn(&scene);
    scene.clear_layer_walk();
    let after = drawn(&scene);
    // The other viewport of the sheet is no part of the walk.
    let views = |drawn: &[(u64, &'static str, usize)]| {
        let mut views: BTreeMap<u64, Vec<(&'static str, usize)>> = BTreeMap::new();
        for &(view, kind, count) in drawn {
            views.entry(view).or_default().push((kind, count));
        }
        views
    };
    let (empty, filled, left) = (views(&empty), views(&before), views(&left));
    let ids = || {
        filled
            .keys()
            .filter(|view| filled.get(view) != empty.get(view))
    };
    let cleared = ids()
        .filter(|view| left.get(view) == empty.get(view))
        .count();
    let untouched = ids()
        .filter(|view| left.get(view) == filled.get(view))
        .count();
    let want = (1, usize::from(space == Space::EnteredViewport));
    if (cleared, untouched) != want {
        return Some(format!("{kind}: {filled:?} became {left:?}"));
    }
    (after != before).then(|| format!("{kind}: {before:?} came back as {after:?}"))
}

fn no_faults(faults: impl Iterator<Item = String>) {
    let faults: Vec<String> = faults.collect();
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// The kinds `space` draws: a sheet draws no solids or meshes of its own.
fn kinds_drawn_in(space: Space) -> impl Iterator<Item = (&'static str, EntityType)> {
    let solids = ["polyface mesh", "mesh", "3D solid"];
    one_of_each_kind()
        .into_iter()
        .filter(move |(kind, _)| space != Space::Sheet || !solids.contains(kind))
}

fn hides_every_kind(space: Space) {
    no_faults(kinds_drawn_in(space).filter_map(|(kind, entity)| {
        walk_out_and_back(scene(), space, kind, on(WALKED_OUT, entity))
    }));
}

fn hides_every_kind_in_a_reference(space: Space) {
    no_faults(kinds_drawn_in(space).filter_map(|(kind, entity)| {
        let mut scene = scene();
        let reference = placed(&mut scene, "HOLDER", on(WALKED_OUT, entity), SHOWN);
        walk_out_and_back(scene, space, kind, reference)
    }));
}

#[test]
fn a_walk_hides_every_kind_of_object_in_the_model() {
    hides_every_kind(Space::Model);
}

#[test]
fn a_walk_hides_every_kind_of_object_on_a_sheet() {
    hides_every_kind(Space::Sheet);
}

#[test]
fn a_walk_in_a_viewport_hides_every_kind_of_object_there_only() {
    hides_every_kind(Space::EnteredViewport);
}

#[test]
fn a_walk_hides_what_a_shown_reference_draws_on_the_layers_it_leaves_out() {
    hides_every_kind_in_a_reference(Space::Model);
}

#[test]
fn a_walk_hides_what_a_shown_reference_on_a_sheet_draws_on_the_layers_it_leaves_out() {
    hides_every_kind_in_a_reference(Space::Sheet);
}

#[test]
fn a_walk_in_a_viewport_hides_what_a_shown_reference_draws_there_only() {
    hides_every_kind_in_a_reference(Space::EnteredViewport);
}

#[test]
fn a_walk_reaches_references_inside_references_and_their_attributes() {
    no_faults(
        [Space::Model, Space::Sheet, Space::EnteredViewport]
            .into_iter()
            .flat_map(|space| {
                let mut deep = scene();
                let inner = placed(&mut deep, "INNER", on(WALKED_OUT, line()), SHOWN);
                let outer = placed(&mut deep, "OUTER", inner, SHOWN);
                // The reference inside is on the layer left out, its line is not.
                let mut through = scene();
                let inner = placed(&mut through, "INNER", on(SHOWN, line()), WALKED_OUT);
                let holder = placed(&mut through, "OUTER", inner, SHOWN);
                let mut tagged = scene();
                let mut attribute = AttributeEntity::new("TAG".into(), "value".into());
                attribute.common.layer = WALKED_OUT.into();
                attribute.height = 1.0;
                let mut reference = Insert::new("EMPTY", Vector3::ZERO);
                tagged.define_block_raw("EMPTY", Vector3::ZERO, Vec::new());
                reference.attributes.push(attribute);
                [
                    walk_out_and_back(deep, space, "line two blocks deep", outer),
                    walk_out_and_back(through, space, "line through a reference", holder),
                    walk_out_and_back(
                        tagged,
                        space,
                        "attribute",
                        on(SHOWN, EntityType::Insert(Box::new(reference))),
                    ),
                ]
                .into_iter()
                .flatten()
                .map(move |fault| format!("{space:?}: {fault}"))
                .collect::<Vec<_>>()
            }),
    );
}

/// A block with a line, text and a fill on each of the two layers.
fn define_mixed_block(scene: &mut Scene) {
    let parts = [SHOWN, WALKED_OUT].into_iter().flat_map(|layer| {
        let text = EntityType::Text(Box::new(
            Text::with_value("text", at(0.0, 0.0)).with_height(1.0),
        ));
        [line(), text, hatch(|_| {})].map(|part| on(layer, part))
    });
    scene.define_block_raw("MIXED", Vector3::ZERO, parts.collect());
}

fn mixed_reference(x: f64) -> EntityType {
    on(
        SHOWN,
        EntityType::Insert(Box::new(Insert::new("MIXED", at(x, 0.0)))),
    )
}

#[test]
fn a_shown_reference_keeps_what_it_draws_on_the_shown_layers() {
    let mut scene = scene();
    define_mixed_block(&mut scene);
    scene.add_entity(mixed_reference(0.0));
    let both = drawn(&scene);
    for layer in [SHOWN, WALKED_OUT, SHOWN] {
        // The reference is on SHOWN, so nothing of it is left without that.
        walk(&mut scene, &[layer]);
        let half: Vec<_> = both
            .iter()
            .map(|&(view, kind, count)| (view, kind, count / 2))
            .collect();
        let want = if layer == SHOWN { half } else { Vec::new() };
        assert_eq!(drawn(&scene), want, "only {layer}");
    }
    scene.clear_layer_walk();
    assert_eq!(drawn(&scene), both);
}

#[test]
fn an_edit_during_a_walk_does_not_bring_back_what_it_hides() {
    let mut scene = scene();
    define_mixed_block(&mut scene);
    let reference = scene.add_entity(mixed_reference(0.0));
    drawn(&scene);
    walk(&mut scene, &[SHOWN]);
    let one = drawn(&scene);
    let patches = scene.display_work().patches;

    if let Some(EntityType::Insert(insert)) = scene.session.document.get_entity_mut(reference) {
        insert.insert_point.x = 20.0;
    }
    scene.bump_entities(&[(reference, ChangeKind::Modified)]);
    assert_eq!(drawn(&scene), one, "moved");
    assert!(
        scene.display_work().patches > patches,
        "the edit is patched into the kept wires"
    );

    scene.add_entity(mixed_reference(40.0));
    let two: Vec<_> = one
        .iter()
        .map(|&(view, kind, count)| (view, kind, count * 2))
        .collect();
    assert_eq!(drawn(&scene), two, "a second one placed");
    scene.clear_layer_walk();
    let all: Vec<_> = one
        .iter()
        .map(|&(view, kind, count)| (view, kind, count * 4))
        .collect();
    assert_eq!(drawn(&scene), all, "the walk ended");
}

#[test]
fn a_revealed_reference_draws_all_of_its_block_during_a_walk() {
    let mut scene = scene();
    define_mixed_block(&mut scene);
    let revealed = scene.add_entity(mixed_reference(0.0));
    scene.add_entity(mixed_reference(20.0));
    let counts = |scene: &Scene| {
        let drawn = drawn(scene);
        ["lines", "text"].map(|kind| {
            drawn
                .iter()
                .find(|count| count.1 == kind)
                .map_or(0, |count| count.2)
        })
    };
    let both = counts(&scene);
    assert!(both.iter().all(|count| *count > 0), "{both:?}");
    walk(&mut scene, &[SHOWN]);
    assert_eq!(counts(&scene), both.map(|count| count / 2));
    scene.set_revealed(&[revealed]);
    assert_eq!(counts(&scene), both.map(|count| count / 4 * 3));
}

#[test]
fn walking_through_many_layers_keeps_no_list_for_each() {
    let mut scene = scene();
    scene.add_entity(on(WALKED_OUT, hatch(|_| {})));
    drawn(&scene);
    let kept = |scene: &Scene| {
        let caches = &scene.caches;
        caches.hatch_cache.borrow().len()
            + caches.wipeout_cache.borrow().len()
            + caches.image_cache.borrow().len()
            + caches.mesh_cache.borrow().len()
    };
    let without = kept(&scene);
    for layers in [&["0"][..], &[SHOWN], &[WALKED_OUT], &["0", SHOWN]] {
        walk(&mut scene, layers);
        drawn(&scene);
        assert!(
            kept(&scene) <= 2 * without,
            "{} lists, {without} without a walk",
            kept(&scene)
        );
    }
}

#[test]
fn a_layer_frozen_in_a_viewport_takes_its_text_along() {
    let mut scene = scene();
    let viewport = add_sheet(&mut scene);
    let text = EntityType::Text(Box::new(
        Text::with_value("text", at(0.0, 0.0)).with_height(1.0),
    ));
    scene.add_entity(on(WALKED_OUT, text));
    scene.set_current_layout("Sheet".into());
    let texts = |scene: &Scene| {
        drawn(scene)
            .iter()
            .filter(|count| count.1 == "text")
            .count()
    };
    assert_eq!(texts(&scene), 2, "one in each viewport");
    let layer = scene
        .session
        .document
        .layers
        .get(WALKED_OUT)
        .unwrap()
        .handle;
    if let Some(EntityType::Viewport(viewport)) = scene.session.document.get_entity_mut(viewport) {
        viewport.frozen_layers.push(layer);
    }
    // As VPLAYER does.
    scene.invalidate_view_visibility();
    assert_eq!(texts(&scene), 1);
}

#[test]
fn a_shown_reference_keeps_its_parts_on_layer_0() {
    let mut scene = scene();
    // Two blocks deep as well: layer 0 takes the layer of the reference.
    let inner = placed(&mut scene, "INNER", on("0", line()), "0");
    let outer = placed(&mut scene, "OUTER", inner, SHOWN);
    scene.add_entity(outer);
    let reference = placed(&mut scene, "HOLDER", on("0", line()), SHOWN);
    scene.add_entity(reference);
    let before = drawn(&scene);
    walk(&mut scene, &[SHOWN]);
    assert_eq!(drawn(&scene), before);
}

#[test]
fn the_copies_of_a_block_are_boxed_by_what_the_walk_leaves_of_them() {
    let mut scene = scene();
    let long = EntityType::Line(Line::from_points(at(0.0, 0.0), at(1000.0, 1000.0)));
    let parts = vec![on(SHOWN, line()), on(WALKED_OUT, long)];
    scene.define_block_raw("LONG", Vector3::ZERO, parts);
    for column in 0..3 {
        let insert = Insert::new("LONG", at(f64::from(column) * 10.0, 0.0));
        scene.add_entity(on(SHOWN, EntityType::Insert(Box::new(insert))));
    }
    walk(&mut scene, &[SHOWN]);
    let wires = frame(&scene).viewports[0].wires.upgrade().unwrap();
    let copies = wires.iter().filter(|wire| wire.stub().is_some());
    let boxes: Vec<[f32; 4]> = copies.map(|wire| wire.aabb).collect();
    assert!(!boxes.is_empty(), "copies stay copies");
    for [left, _, right, _] in boxes {
        assert!((4.0..5.0).contains(&(right - left)), "{left} to {right}");
    }
}
