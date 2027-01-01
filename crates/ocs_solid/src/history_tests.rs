//! Solids rebuilt from the records of how they were made, against volumes worked out by hand.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use document::entities::acis::types::SatDocument;
use document::entities::{AcisData, Arc, Circle, Ellipse, EmbeddedEntity, Line, LwPolyline, LwVertex, Point, Region, Spline, Wire};
use document::objects::*;
use document::types::{Vector2, Vector3};
use ocs_geom::space::Plane;

use crate::history::*;
use crate::model::{self, Brep};
use crate::sweep::{SpatialProfile, SweepRefusal};

const IDENTITY: [f64; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

fn base() -> SolidHistoryNodeBase {
    SolidHistoryNodeBase::new(1)
}

fn v(p: [f64; 3]) -> Vector3 {
    Vector3::new(p[0], p[1], p[2])
}

fn near(got: f64, want: f64) {
    assert!((got - want).abs() <= 1e-5 * want.abs().max(1.0), "{got}, not {want}");
}

/// The volume of a sound solid.
fn solid(body: &Brep) -> f64 {
    assert!(model::is_solid(body), "not a solid");
    assert_eq!(model::check(body), Vec::<String>::new());
    model::volume(body).unwrap()
}

fn at(got: [f64; 3], want: [f64; 3]) {
    assert!((0..3).all(|k| (got[k] - want[k]).abs() < 1e-4), "{got:?}, not {want:?}");
}

/// A polyline at height `z`, each corner with its bulge.
fn polyline(points: &[[f64; 3]], closed: bool, z: f64) -> EmbeddedEntity {
    let mut out = LwPolyline::new();
    out.vertices = points.iter().map(|p| LwVertex::with_bulge(Vector2::new(p[0], p[1]), p[2])).collect();
    out.is_closed = closed;
    out.elevation = z;
    EmbeddedEntity::LwPolyline(out)
}

/// A square of side `side` about the z axis at height `z`.
fn square(side: f64, z: f64) -> EmbeddedEntity {
    let h = side / 2.0;
    polyline(&[[-h, -h, 0.0], [h, -h, 0.0], [h, h, 0.0], [-h, h, 0.0]], true, z)
}

fn circle(centre: [f64; 3], radius: f64) -> EmbeddedEntity {
    EmbeddedEntity::Circle(Circle::from_center_radius(v(centre), radius))
}

fn line(from: [f64; 3], to: [f64; 3]) -> EmbeddedEntity {
    EmbeddedEntity::Line(Line::from_points(v(from), v(to)))
}

/// A polyline in space, as the drawing keeps one: a wire body.
fn wire(points: &[[f64; 3]], closed: bool) -> EmbeddedEntity {
    let mut document = SatDocument::new();
    crate::append_polyline_wire(points, closed, &mut document).unwrap();
    EmbeddedEntity::Body { type_code: 0, acis_data: AcisData::from_sat_document(&document) }
}

#[test]
fn primitives_are_rebuilt_about_their_own_frames() {
    let cases: Vec<(SolidHistoryOperation, f64)> = vec![
        (SolidHistoryOperation::Wedge(Box::new(SolidHistoryBox { base: base(), length: 4.0, width: 5.0, height: 6.0, ..Default::default() })), 60.0),
        (SolidHistoryOperation::Sphere(Box::new(SolidHistorySphere { base: base(), radius: 3.0, ..Default::default() })), 36.0 * PI),
        (
            SolidHistoryOperation::Cylinder(Box::new(SolidHistoryCylinder { base: base(), height: 10.0, major_radius: 7.0, minor_radius: 4.0, x_radius: 7.0, ..Default::default() })),
            280.0 * PI,
        ),
        (
            SolidHistoryOperation::Cone(Box::new(SolidHistoryCone { base: base(), height: 12.0, base_x_radius: 10.0, base_y_radius: 5.0, top_radius: 4.0, ..Default::default() })),
            312.0 * PI,
        ),
        (SolidHistoryOperation::Pyramid(Box::new(SolidHistoryPyramid { base: base(), height: 9.0, sides: 4, radius: 10.0, top_radius: 0.0, ..Default::default() })), 600.0),
        (SolidHistoryOperation::Torus(Box::new(SolidHistoryTorus { base: base(), major_radius: 20.0, minor_radius: 5.0, ..Default::default() })), 1000.0 * PI * PI),
    ];
    for (operation, volume) in &cases {
        near(solid(&rebuild_body(operation).unwrap_or_else(|e| panic!("{operation:?}: {e}"))), *volume);
    }
    // A box's frame is at its middle, and is placed by the record's own matrix.
    let mut placed = SolidHistoryBox { base: base(), length: 4.0, width: 6.0, height: 8.0, ..Default::default() };
    placed.base.transform[12..15].copy_from_slice(&[10.0, 20.0, 30.0]);
    let (low, high) = model::bounds(&rebuild_body(&SolidHistoryOperation::Box(Box::new(placed.clone()))).unwrap()).unwrap();
    at(low, [8.0, 17.0, 26.0]);
    at(high, [12.0, 23.0, 34.0]);
    placed.base.transform[15] = 0.0;
    assert_eq!(rebuild_body(&SolidHistoryOperation::Box(Box::new(placed))).unwrap_err(), HistoryRebuildError::InvalidTransform);
    assert_eq!(rebuild_body(&SolidHistoryOperation::Unknown).unwrap_err(), HistoryRebuildError::Unsupported);
    let flat = SolidHistoryCylinder { base: base(), height: 10.0, ..Default::default() };
    assert_eq!(rebuild_body(&SolidHistoryOperation::Cylinder(Box::new(flat))).unwrap_err(), HistoryRebuildError::InvalidParameters);
}

fn extrusion(profile: EmbeddedEntity, direction: [f64; 3]) -> SolidHistorySweep {
    SolidHistorySweep {
        base: base(),
        direction: v(direction),
        sweep_entity: Some(profile),
        scale_factor: 1.0,
        sweep_entity_transform: IDENTITY,
        path_entity_transform: IDENTITY,
        ..Default::default()
    }
}

fn extruded(value: &SolidHistorySweep) -> Result<Brep, HistoryRebuildError> {
    rebuild_body(&SolidHistoryOperation::Extrusion(Box::new(value.clone())))
}

#[test]
fn profiles_of_every_kind_are_extruded() {
    // Ten by four with a half circle on its right end.
    let bulged = polyline(&[[0.0, 0.0, 0.0], [10.0, 0.0, 1.0], [10.0, 4.0, 0.0], [0.0, 4.0, 0.0]], true, 2.0);
    let body = extruded(&extrusion(bulged, [0.0, 0.0, 5.0])).unwrap();
    near(solid(&body), (40.0 + 2.0 * PI) * 5.0);
    let (low, high) = model::bounds(&body).unwrap();
    at(low, [0.0, 0.0, 2.0]);
    at(high, [12.0, 4.0, 7.0]);

    near(solid(&extruded(&extrusion(circle([1.0, 2.0, 0.0], 3.0), [0.0, 0.0, -5.0])).unwrap()), 45.0 * PI);
    let oval = Ellipse::from_center_axes(v([1.0, 2.0, 3.0]), v([0.0, 6.0, 0.0]), 0.5);
    near(solid(&extruded(&extrusion(EmbeddedEntity::Ellipse(oval), [0.0, 0.0, 2.0])).unwrap()), 36.0 * PI);
    // Leant over, the volume is the area times the height alone.
    near(solid(&extruded(&extrusion(square(10.0, 0.0), [3.0, 0.0, 4.0])).unwrap()), 400.0);
    // Tapered inward a fifth: eight by eight at the end.
    let taper = SolidHistorySweep { draft_angle: 0.2f64.atan(), ..extrusion(square(10.0, 0.0), [0.0, 0.0, 5.0]) };
    near(solid(&extruded(&taper).unwrap()), 5.0 / 3.0 * (100.0 + 80.0 + 64.0));
    // A profile doubled by its own matrix.
    let mut doubled = extrusion(square(10.0, 0.0), [0.0, 0.0, 5.0]);
    for k in [0, 5, 10] {
        doubled.sweep_entity_transform[k] = 2.0;
    }
    near(solid(&extruded(&doubled).unwrap()), 2000.0);
    doubled.sweep_entity_transform[0] = 1.0;
    assert_eq!(extruded(&doubled).unwrap_err(), HistoryRebuildError::InvalidTransform);

    let open = extrusion(polyline(&[[0.0; 3], [10.0, 0.0, 0.0], [10.0, 5.0, 0.0]], false, 0.0), [0.0, 0.0, 2.0]);
    assert_eq!(extruded(&open).unwrap_err(), HistoryRebuildError::InvalidParameters);
    let sheet = rebuild_extrusion_with_mode(&open, true).unwrap();
    assert!(!model::is_solid(&sheet));
    near(model::mass_properties(&sheet).unwrap().area, 30.0);
    assert_eq!(extruded(&SolidHistorySweep { twist_angle: 0.1, ..extrusion(square(1.0, 0.0), [0.0, 0.0, 1.0]) }).unwrap_err(), HistoryRebuildError::Unsupported);
}

#[test]
fn a_region_is_extruded_with_its_hole() {
    let outer = model::planar_region(
        Plane::XY,
        &[
            {
                let c = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
                (0..4).map(|i| ocs_geom::geom2d::Curve::Line(ocs_geom::geom2d::Line { start: c[i], end: c[(i + 1) % 4] })).collect()
            },
            vec![ocs_geom::geom2d::Curve::Circle(ocs_geom::geom2d::Circle { centre: [5.0, 5.0], radius: 2.0 })],
        ],
    )
    .unwrap();
    let mut document = SatDocument::new();
    crate::append(&outer, &mut document).unwrap();
    let mut region = Region::new();
    region.acis_data = AcisData::from_sat_document(&document);
    near(solid(&extruded(&extrusion(EmbeddedEntity::Region(region), [0.0, 0.0, 5.0])).unwrap()), (100.0 - 4.0 * PI) * 5.0);

    // One known only by its wires, standing on edge.
    let mut drawn = Region::new();
    drawn.wires = vec![Wire::from_points([[0.0, 1.0, 0.0], [4.0, 1.0, 0.0], [4.0, 1.0, 3.0], [0.0, 1.0, 3.0], [0.0, 1.0, 0.0]].map(v).to_vec())];
    near(solid(&extruded(&extrusion(EmbeddedEntity::Region(drawn.clone()), [0.0, 2.0, 0.0])).unwrap()), 24.0);
    drawn.wires[0].points[2].y = 1.5;
    assert_eq!(extruded(&extrusion(EmbeddedEntity::Region(drawn), [0.0, 2.0, 0.0])).unwrap_err(), HistoryRebuildError::InvalidParameters);
}

#[test]
fn a_profile_is_turned_about_an_axis_from_its_start_angle() {
    // Five to seven from the y axis, three high.
    let profile = polyline(&[[5.0, 0.0, 0.0], [7.0, 0.0, 0.0], [7.0, 3.0, 0.0], [5.0, 3.0, 0.0]], true, 0.0);
    let turned = |angle: f64, start: f64| SolidHistoryRevolve {
        base: base(),
        direction: v([0.0, 1.0, 0.0]),
        revolve_angle: angle,
        start_angle: start,
        flag_290: true,
        sweep_entity: Some(profile.clone()),
        ..Default::default()
    };
    let rebuild = |value: SolidHistoryRevolve| rebuild_body(&SolidHistoryOperation::Revolve(Box::new(value)));
    near(solid(&rebuild(turned(TAU, 0.0)).unwrap()), PI * 24.0 * 3.0);
    // A quarter about +y carries +x to -z; started a quarter on, it runs from there to -x.
    let first = rebuild(turned(FRAC_PI_2, 0.0)).unwrap();
    near(solid(&first), PI * 6.0 * 3.0);
    at(model::bounds(&first).unwrap().0, [0.0, 0.0, -7.0]);
    let second = rebuild(turned(FRAC_PI_2, FRAC_PI_2)).unwrap();
    let (low, high) = model::bounds(&second).unwrap();
    at(low, [-7.0, 0.0, -7.0]);
    at(high, [0.0, 3.0, 0.0]);
    let back = rebuild(turned(-FRAC_PI_2, 0.0)).unwrap();
    near(solid(&back), PI * 6.0 * 3.0);
    at(model::bounds(&back).unwrap().1, [7.0, 3.0, 7.0]);
    assert_eq!(rebuild(turned(0.0, 0.0)).unwrap_err(), HistoryRebuildError::Unsupported);
    assert_eq!(rebuild(SolidHistoryRevolve { direction: v([0.0; 3]), ..turned(1.0, 0.0) }).unwrap_err(), HistoryRebuildError::InvalidParameters);
}

fn loft(sections: Vec<EmbeddedEntity>, parameters: SolidHistoryLoftParameters) -> SolidHistoryLoft {
    SolidHistoryLoft { base: base(), cross_sections: sections, parameters: Some(parameters), ..Default::default() }
}

#[test]
fn sections_are_lofted_ruled_smooth_and_to_a_point() {
    let ruled = SolidHistoryLoftParameters { normals: 0, ..Default::default() };
    let frustum = 9.0 / 3.0 * (100.0 + 40.0 + 16.0);
    let value = loft(vec![square(10.0, 0.0), square(4.0, 9.0)], ruled.clone());
    near(solid(&rebuild_loft_with_options(&value).unwrap()), frustum);
    near(solid(&rebuild_body(&SolidHistoryOperation::Loft(Box::new(value))).unwrap()), frustum);
    let tip = EmbeddedEntity::Point(Point::at(v([0.0, 0.0, 9.0])));
    near(solid(&rebuild_loft_with_options(&loft(vec![square(10.0, 0.0), tip.clone()], ruled.clone())).unwrap()), 300.0);
    // Leaving both ends square, between equal sections: a prism.
    let straight = SolidHistoryLoftParameters { normals: 4, ..Default::default() };
    near(solid(&rebuild_loft_with_options(&loft(vec![square(10.0, 0.0), square(10.0, 9.0)], straight)).unwrap()), 900.0);
    // As a surface it is open at both ends.
    let open = rebuild_loft_with_options(&loft(vec![square(10.0, 0.0), square(10.0, 9.0)], SolidHistoryLoftParameters { surface: true, ..ruled.clone() })).unwrap();
    assert!(!model::is_solid(&open));
    near(model::mass_properties(&open).unwrap().area, 360.0);

    // Along a path, and guided by a rail: the same cylinder.
    let discs = || vec![circle([0.0; 3], 2.0), circle([0.0, 0.0, 10.0], 2.0)];
    let along = SolidHistoryLoftParameters { path_entity: Some(line([0.0; 3], [0.0, 0.0, 10.0])), ..Default::default() };
    near(solid(&rebuild_loft_with_options(&loft(discs(), along)).unwrap()), 40.0 * PI);

    let between = loft(vec![square(4.0, 0.0), tip.clone(), square(4.0, 20.0)], ruled.clone());
    assert!(rebuild_loft_with_options(&between).unwrap_err().contains("first and last"));
    assert!(rebuild_loft_with_options(&loft(vec![tip.clone(), tip], ruled.clone())).unwrap_err().contains("two points"));
    assert!(rebuild_loft_with_options(&loft(vec![square(4.0, 0.0)], ruled)).unwrap_err().contains("at least two"));
}

#[test]
fn edges_picked_one_by_one_are_joined_into_a_section() {
    let side = |h: f64, z: f64| {
        let c = [[-h, -h, z], [h, -h, z], [h, h, z], [-h, h, z]];
        // Out of order, one drawn backwards.
        vec![line(c[0], c[1]), line(c[2], c[3]), line(c[2], c[1]), line(c[3], c[0])]
    };
    let grouped = |counts: Vec<usize>| SolidHistoryLoftParameters { normals: 0, section_counts: counts, ..Default::default() };
    let sections = [side(5.0, 0.0), side(2.0, 9.0)].concat();
    near(solid(&rebuild_loft_with_options(&loft(sections.clone(), grouped(vec![4, 4]))).unwrap()), 468.0);
    for counts in [vec![4, 3], vec![8, 0], vec![4, 4, 4]] {
        assert!(rebuild_loft_with_options(&loft(sections.clone(), grouped(counts))).unwrap_err().contains("grouping"));
    }
    let Ok(LoftSection::Profile { closed, wires, .. }) = loft_section_geometry(&side(5.0, 3.0)[..3]) else { panic!("a chain") };
    assert_eq!((closed, wires[0].len()), (false, 3));
    let refused = |entities: &[EmbeddedEntity]| loft_section_geometry(entities).unwrap_err();
    assert!(refused(&[]).contains("Select a curve"));
    assert!(refused(&[line([0.0; 3], [1.0, 0.0, 0.0]), line([5.0, 1.0, 0.0], [6.0, 1.0, 0.0])]).contains("connected chain"));
    let out = [line([0.0; 3], [1.0, 0.0, 0.0]), line([1.0, 0.0, 0.0], [1.0, 1.0, 0.0]), line([1.0, 1.0, 0.0], [1.0, 1.0, 5.0])];
    assert!(refused(&out).contains("coplanar"));
    assert!(refused(&[circle([0.0; 3], 1.0), line([0.0; 3], [1.0, 0.0, 0.0])]).contains("open edges"));
}

/// `profile` swept along `path`, stood square on its start by its own origin.
fn sweep(profile: EmbeddedEntity, path: EmbeddedEntity) -> SolidHistorySweep {
    SolidHistorySweep { path_entity: Some(path), align_option: 1, has_align_start: true, ..extrusion(profile, [0.0, 0.0, 1.0]) }
}

fn swept(value: &SolidHistorySweep) -> Result<Brep, HistoryRebuildError> {
    rebuild_body(&SolidHistoryOperation::Sweep(Box::new(value.clone())))
}

#[test]
fn a_disc_is_swept_along_lines_arcs_and_corners() {
    let disc = || circle([0.0; 3], 1.0);
    let straight = sweep(disc(), line([5.0, 0.0, 0.0], [15.0, 0.0, 0.0]));
    let body = swept(&straight).unwrap();
    near(solid(&body), 10.0 * PI);
    let (low, high) = model::bounds(&body).unwrap();
    at(low, [5.0, -1.0, -1.0]);
    at(high, [15.0, 1.0, 1.0]);
    near(sweep_history_path_length(&straight).unwrap(), 10.0);
    at(sweep_history_reference_point(&straight).unwrap(), [5.0, 0.0, 0.0]);
    let (profile, path) = sweep_history_placements(&straight).unwrap();
    at(profile.point([0.0; 3]), [5.0, 0.0, 0.0]);
    at(path.point([1.0, 2.0, 3.0]), [1.0, 2.0, 3.0]);
    assert_eq!(sweep_history_path_has_corner(&straight), Some(false));

    // By Pappus the area times the way its middle goes; a mitre keeps that.
    let mut bend = Arc::new();
    (bend.radius, bend.start_angle, bend.end_angle) = (10.0, 0.0, FRAC_PI_2);
    let round = sweep(disc(), EmbeddedEntity::Arc(bend));
    near(solid(&swept(&round).unwrap()), 5.0 * PI * PI);
    near(sweep_history_path_length(&round).unwrap(), 5.0 * PI);
    let cornered = sweep(disc(), polyline(&[[0.0; 3], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]], false, 0.0));
    near(solid(&swept(&cornered).unwrap()), 20.0 * PI);
    assert_eq!(sweep_history_path_has_corner(&cornered), Some(true));
    let spatial = sweep(disc(), wire(&[[0.0; 3], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0], [10.0, 10.0, 10.0]], false));
    near(solid(&swept(&spatial).unwrap()), 30.0 * PI);
    near(sweep_history_path_length(&spatial).unwrap(), 30.0);
    let ring = sweep(disc(), wire(&[[0.0; 3], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0], [0.0, 10.0, 0.0]], true));
    near(sweep_history_path_length(&ring).unwrap(), 40.0);

    // The record's own matrix doubles everything.
    let mut doubled = straight;
    for k in [0, 5, 10] {
        doubled.base.transform[k] = 2.0;
    }
    near(solid(&swept(&doubled).unwrap()), 80.0 * PI);
    near(sweep_history_path_length(&doubled).unwrap(), 20.0);
}

#[test]
fn a_sweep_twists_and_scales_only_where_there_is_no_corner() {
    let straight = || line([0.0; 3], [0.0, 0.0, 9.0]);
    let twisted = SolidHistorySweep { twist_angle: FRAC_PI_2, ..sweep(square(2.0, 0.0), straight()) };
    let volume = solid(&swept(&twisted).unwrap());
    assert!((volume - 36.0).abs() < 0.04, "{volume}");
    // To a fifth by two fifths of itself: a frustum of a pyramid.
    let scaled = SolidHistorySweep { scale_factor: 0.4, ..sweep(square(10.0, 0.0), straight()) };
    let volume = solid(&swept(&scaled).unwrap());
    assert!((volume - 468.0).abs() < 0.05, "{volume}");
    let corner = || polyline(&[[0.0; 3], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]], false, 0.0);
    let refused = SolidHistorySweep { twist_angle: 1.0, ..sweep(square(2.0, 0.0), corner()) };
    assert_eq!(sweep_history_refusal(&refused), Some(SweepRefusal::Twist));
    let error = swept(&refused).unwrap_err();
    assert_eq!(error, HistoryRebuildError::Refused(SweepRefusal::Twist));
    assert!(error.to_string().contains("Twist"));
    assert_eq!(swept(&SolidHistorySweep { scale_factor: 0.5, ..sweep(square(2.0, 0.0), corner()) }).unwrap_err(), HistoryRebuildError::Refused(SweepRefusal::Scale));
    assert_eq!(swept(&SolidHistorySweep { scale_factor: 0.0, ..sweep(square(2.0, 0.0), straight()) }).unwrap_err(), HistoryRebuildError::InvalidParameters);
    assert_eq!(swept(&SolidHistorySweep { miter_option: 9, ..sweep(square(2.0, 0.0), straight()) }).unwrap_err(), HistoryRebuildError::Unsupported);

    // An older record: the profile stays where it is, and a draft tapers it along the line.
    let older = SolidHistorySweep { align_option: 0, has_align_start: false, draft_angle: 0.2f64.atan(), ..sweep(square(10.0, 0.0), line([0.0; 3], [0.0, 0.0, 5.0])) };
    near(solid(&swept(&older).unwrap()), 5.0 / 3.0 * (100.0 + 80.0 + 64.0));
    let plain = SolidHistorySweep { draft_angle: 0.0, ..older };
    let body = swept(&plain).unwrap();
    near(solid(&body), 500.0);
    at(model::bounds(&body).unwrap().0, [-5.0, -5.0, 0.0]);
}

#[test]
fn splines_are_paths_and_profiles() {
    // Three points in a line: a straight path fourteen long.
    let fitted = Spline::from_fit_points([[0.0; 3], [0.0, 0.0, 6.0], [0.0, 0.0, 14.0]].map(v).to_vec());
    let path = sweep(circle([0.0; 3], 1.0), EmbeddedEntity::Spline(fitted));
    near(sweep_history_path_length(&path).unwrap(), 14.0);
    near(solid(&swept(&path).unwrap()), 14.0 * PI);
    let polygon = Spline::from_control_points(1, [[0.0; 3], [3.0, 4.0, 0.0], [3.0, 4.0, 12.0]].map(v).to_vec());
    near(sweep_history_path_length(&sweep(circle([0.0; 3], 1.0), EmbeddedEntity::Spline(polygon))).unwrap(), 17.0);

    // A profile that leaves its plane is swept as a surface.
    let twisted = [[0.0; 3], [2.0, 0.0, 0.0], [2.0, 2.0, 1.0], [0.0, 2.0, 0.0]];
    let Some(SpatialProfile::Polyline { points, closed }) = sweep_spatial_profile(&wire(&twisted, true), IDENTITY) else { panic!("it is spatial") };
    assert_eq!((points.len(), closed), (4, true));
    let flat = [[0.0; 3], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0]];
    assert!(sweep_spatial_profile(&wire(&flat, true), IDENTITY).is_none());
    // The flat one goes the ordinary way.
    near(solid(&extruded(&extrusion(wire(&flat, true), [0.0, 0.0, 3.0])).unwrap()), 12.0);
}

#[test]
fn edge_steps_follow_the_body_they_were_taken_on() {
    let cube = SolidHistoryOperation::Box(Box::new(SolidHistoryBox { base: base(), length: 10.0, width: 10.0, height: 10.0, ..Default::default() }));
    let body = rebuild_body(&cube).unwrap();
    let edge = model::nearest_edge(&body, [-5.0, -5.0, 0.0]).unwrap() as i32;
    let front = model::face_at_point(&body, [0.0, -5.0, 0.0], 1e-6).unwrap() as i32;
    let fillet = |edges: Vec<i32>, radii: Vec<f64>| SolidHistoryOperation::Fillet(Box::new(SolidHistoryFillet { base: base(), edges, radii, ..Default::default() }));
    let chamfer = |base_face: i32| {
        SolidHistoryOperation::Chamfer(Box::new(SolidHistoryChamfer { base: base(), base_distance: 2.0, other_distance: 3.0, edges: vec![edge], base_face, ..Default::default() }))
    };
    near(solid(&rebuild_history(&[cube.clone(), fillet(vec![edge], vec![2.0])]).unwrap()), 1000.0 - (4.0 - PI) * 10.0);
    // Two opposite edges, a radius each.
    let across = model::nearest_edge(&body, [5.0, 5.0, 0.0]).unwrap() as i32;
    let two = rebuild_history(&[cube.clone(), fillet(vec![edge, across], vec![2.0, 1.0])]).unwrap();
    near(solid(&two), 1000.0 - (4.0 - PI) * 10.0 - (1.0 - PI / 4.0) * 10.0);
    near(solid(&rebuild_history(&[cube.clone(), chamfer(front)]).unwrap()), 970.0);

    let refused = |step: SolidHistoryOperation| rebuild_history(&[cube.clone(), step]).unwrap_err();
    assert_eq!(refused(fillet(vec![99], vec![2.0])), HistoryRebuildError::InvalidParameters);
    assert_eq!(refused(fillet(vec![-1], vec![2.0])), HistoryRebuildError::InvalidParameters);
    assert_eq!(refused(fillet(vec![edge], vec![])), HistoryRebuildError::InvalidParameters);
    assert_eq!(refused(chamfer(6)), HistoryRebuildError::InvalidParameters);
    assert!(matches!(refused(fillet(vec![edge], vec![50.0])), HistoryRebuildError::Modelling(_)), "wider than the box");
    assert_eq!(refused(cube.clone()), HistoryRebuildError::Unsupported);
    assert_eq!(rebuild_history(&[]).unwrap_err(), HistoryRebuildError::InvalidParameters);
}

#[test]
fn a_kept_body_is_read_from_its_acis_data() {
    let mut document = SatDocument::new();
    crate::append(&model::make_cylinder([0.0; 3], 5.0, 10.0).unwrap(), &mut document).unwrap();
    let mut kept = SolidHistoryBrep { base: base(), acis_data: AcisData::from_sat_document(&document), ..Default::default() };
    kept.base.transform[14] = 7.0;
    let body = rebuild_body(&SolidHistoryOperation::Brep(Box::new(kept.clone()))).unwrap();
    near(solid(&body), 250.0 * PI);
    near(model::bounds(&body).unwrap().0[2], 7.0);
    kept.acis_data = AcisData::new();
    assert_eq!(rebuild_body(&SolidHistoryOperation::Brep(Box::new(kept))).unwrap_err(), HistoryRebuildError::InvalidBrep);
}
