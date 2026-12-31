//! Bodies written as ACIS text and read back: their shape, their kind and their volume stay.

use std::f64::consts::PI;

use document::entities::acis::types::SatDocument;
use solidcore_record::brep as r;

use super::{append, append_polyline_wire, lift, lift_wire, rough_box, Lifted, Unappendable};
use crate::model::{self, BooleanOp, Brep};

/// `body` through the text of a SAT file.
fn through_text(body: &Brep) -> (SatDocument, Lifted) {
    let mut document = SatDocument::new();
    let written = append(body, &mut document).expect("written");
    assert_eq!(written.records, document.record_count());
    let document = SatDocument::parse(&document.to_sat_string()).expect("SAT text");
    let (mut read, loss) = lift(&document);
    assert!(loss.is_empty(), "{loss:?}");
    assert_eq!(read.len(), 1);
    (document, read.remove(0))
}

fn near(got: f64, want: f64, relative: f64, what: &str) {
    assert!((got - want).abs() <= relative * want, "{what}: {got}, not {want}");
}

#[test]
fn every_kind_of_surface_comes_back_with_its_volume() {
    let sum = |radii: [f64; 2]| radii[0] * radii[0] + radii[0] * radii[1] + radii[1] * radii[1];
    let bodies = [
        ("box", "plane-surface", model::make_box([1.0, 2.0, 3.0], [10.0, 20.0, 30.0]), 6000.0),
        ("cylinder", "cone-surface", model::make_cylinder([1.0, 2.0, 3.0], 5.0, 10.0), 250.0 * PI),
        ("cone", "cone-surface", model::make_cone([0.0; 3], 5.0, 0.0, 12.0), 100.0 * PI),
        ("frustum", "cone-surface", model::make_cone([0.0; 3], 10.0, 4.0, 12.0), 4.0 * PI * sum([10.0, 4.0])),
        ("sphere", "sphere-surface", model::make_sphere([4.0, 0.0, 0.0], 3.0), 36.0 * PI),
        ("torus", "torus-surface", model::make_torus([0.0; 3], 20.0, 5.0), 1000.0 * PI * PI),
        ("elliptical cylinder", "ellipse-curve", model::make_elliptical_cylinder([0.0; 3], 4.0, 7.0, 10.0), 280.0 * PI),
        // Squeezed along one axis, every surface is a NURBS.
        ("elliptical frustum", "spline-surface", model::make_frustum([0.0; 3], 10.0, 5.0, 4.0, 12.0), 2.0 * PI * sum([10.0, 4.0])),
        ("wedge", "plane-surface", model::make_wedge([0.0; 3], 4.0, 5.0, 6.0), 60.0),
        ("pyramid", "plane-surface", model::make_pyramid_frustum([0.0; 3], 10.0, 5.0, 9.0, 4), 3.0 * 2.0 * sum([10.0, 5.0])),
    ];
    for (name, kind, body, volume) in bodies {
        let body = body.unwrap_or_else(|e| panic!("{name}: {e:?}"));
        near(model::volume(&body).unwrap(), volume, 1e-5, name);
        let (document, read) = through_text(&body);
        assert!(!document.records_of_type(kind).is_empty(), "{name} has no {kind}");
        assert!(model::is_solid(&read.brep), "{name}");
        assert_eq!((read.brep.faces.len(), read.brep.edges.len()), (body.faces.len(), body.edges.len()), "{name}");
        assert_eq!(read.face_records.len(), body.faces.len(), "{name}");
        near(model::volume(&read.brep).unwrap(), volume, 1e-5, name);
        // The box around its points holds the body's corners.
        let (low, high) = rough_box(&document).unwrap();
        for v in &body.vertices {
            assert!((0..3).all(|k| v.point[k] >= low[k] - 1e-6 && v.point[k] <= high[k] + 1e-6), "{name}: {v:?}");
        }
    }
}

#[test]
fn a_cavity_and_a_sheet_keep_their_kind() {
    let ball = model::make_sphere([5.0; 3], 3.0).unwrap();
    let hollow = model::boolean(&model::make_box([0.0; 3], [10.0; 3]).unwrap(), &ball, BooleanOp::Subtract).unwrap().unwrap();
    let (document, read) = through_text(&hollow);
    // One lump of two shells, not two lumps.
    assert_eq!((document.records_of_type("lump").len(), document.records_of_type("shell").len()), (1, 2));
    near(model::volume(&read.brep).unwrap(), 1000.0 - 36.0 * PI, 1e-5, "hollow box");

    let square = [[0.0; 3], [4.0, 0.0, 0.0], [4.0, 3.0, 0.0], [0.0, 3.0, 0.0]];
    let sheet = model::faceted_sheet(&square, &[vec![0, 1, 2, 3]]).unwrap();
    let (document, read) = through_text(&sheet);
    assert!(document.to_sat_string().contains("double"), "a sheet's face has two sides");
    assert!(!model::is_solid(&read.brep));
    near(model::mass_properties(&read.brep).unwrap().area, 12.0, 1e-9, "sheet");
}

/// Faces on NURBS forms go out as splines with their pcurves.
#[test]
fn spline_faces_come_back_on_their_curves() {
    let wall = model::extrude(&model::ellipse([0.0; 3], 5.0, 5.0), [0.0, 0.0, 1.0], 10.0, 0.0, false).unwrap();
    let sheet = crate::surfacing::to_nurbs_sheets(&wall).unwrap().remove(0);
    let (document, read) = through_text(&sheet);
    assert_eq!(document.records_of_type("spline-surface").len(), 1);
    assert!(!document.records_of_type("pcurve").is_empty());
    near(model::mass_properties(&read.brep).unwrap().area, 100.0 * PI, 1e-5, "wall");
}

#[test]
fn a_body_without_faces_is_not_written() {
    let mut nothing = model::make_box([0.0; 3], [1.0; 3]).unwrap();
    nothing.shells.clear();
    let mut document = SatDocument::new();
    assert_eq!(append(&nothing, &mut document), Err(Unappendable::Inconsistent));
}

#[test]
fn a_polyline_is_kept_as_a_wire_and_read_in_its_order() {
    let corners = [[0.0; 3], [10.0, 0.0, 0.0], [10.0, 5.0, 0.0], [10.0, 5.0, 7.0]];
    let read = |points: &[[f64; 3]], closed: bool| {
        let mut document = SatDocument::new();
        append_polyline_wire(points, closed, &mut document).unwrap();
        lift_wire(&SatDocument::parse(&document.to_sat_string()).unwrap()).unwrap()
    };
    let open = read(&corners, false);
    assert_eq!(open.len(), 3);
    for (span, pair) in open.iter().zip(corners.windows(2)) {
        assert_eq!((span.start, span.end, span.along_curve), (pair[0], pair[1], true));
        assert!(matches!(span.curve, r::Curve::Line { .. }));
    }
    // Closed, with its first point given again or not.
    let mut repeated = corners.to_vec();
    repeated.push(corners[0]);
    for points in [&corners[..], &repeated[..]] {
        let ring = read(points, true);
        assert_eq!(ring.len(), 4);
        assert_eq!(ring[3].end, ring[0].start);
    }
    let refused = |points: &[[f64; 3]], closed: bool| append_polyline_wire(points, closed, &mut SatDocument::new()) == Err(Unappendable::Inconsistent);
    assert!(refused(&corners[..1], false));
    assert!(refused(&corners[..2], true), "two points close nothing");
    assert!(refused(&[[0.0; 3], [f64::NAN; 3]], false));
    assert!(refused(&[[1.0; 3], [1.0; 3], [2.0; 3]], false), "a span of no length has no direction");
}
