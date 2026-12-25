//! Made-up IFC files and solids, cut along lines with hand-worked
//! chainages and levels.
use super::*;
use crate::scene::model::solid_model;

/// A made-up IFC file: every object an extrusion, placed in a site at
/// E 500000, N 6900000, level 20 (metres).
pub(crate) struct Ifc {
    out: Vec<String>,
    site: usize,
    storey: usize,
    contained: Vec<usize>,
}

pub(crate) const SITE: [f64; 3] = [500_000.0, 6_900_000.0, 20.0];

fn f(v: f64) -> String {
    format!("{v:.6}")
}

impl Ifc {
    pub(crate) fn new() -> Self {
        let mut ifc = Ifc { out: Vec::new(), site: 0, storey: 0, contained: Vec::new() };
        let origin = ifc.add("IFCCARTESIANPOINT((0.,0.,0.))".into());
        let z = ifc.add("IFCDIRECTION((0.,0.,1.))".into());
        let x = ifc.add("IFCDIRECTION((1.,0.,0.))".into());
        let world = ifc.add(format!("IFCAXIS2PLACEMENT3D(#{origin},#{z},#{x})"));
        let context = ifc.add(format!("IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#{world},$)"));
        ifc.add(format!("IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Body','Model',*,*,*,*,#{context},$,.MODEL_VIEW.,$)"));
        let unit = ifc.add("IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)".into());
        let units = ifc.add(format!("IFCUNITASSIGNMENT((#{unit}))"));
        let project = ifc.add(format!("IFCPROJECT('{}',$,'Made-up project',$,$,$,$,(#{context}),#{units})", ifc.gid()));
        let site_at = ifc.placement(SITE, [0., 0., 1.], [1., 0., 0.]);
        ifc.site = ifc.add(format!("IFCLOCALPLACEMENT($,#{site_at})"));
        let site = ifc.add(format!("IFCSITE('{}',$,'Made-up site',$,$,#{},$,$,.ELEMENT.,$,$,$,$,$)", ifc.gid(), ifc.site));
        let storey = ifc.add(format!("IFCBUILDINGSTOREY('{}',$,'Ground',$,$,#{},$,$,.ELEMENT.,0.)", ifc.gid(), ifc.site));
        ifc.storey = storey;
        ifc.add(format!("IFCRELAGGREGATES('{}',$,$,$,#{project},(#{site}))", ifc.gid()));
        ifc.add(format!("IFCRELAGGREGATES('{}',$,$,$,#{site},(#{storey}))", ifc.gid()));
        ifc
    }

    fn add(&mut self, entity: String) -> usize {
        self.out.push(entity);
        self.out.len()
    }

    fn gid(&self) -> String {
        format!("{:0>22}", self.out.len() + 1)
    }

    fn placement(&mut self, at: [f64; 3], z: [f64; 3], x: [f64; 3]) -> usize {
        let p = self.add(format!("IFCCARTESIANPOINT(({},{},{}))", f(at[0]), f(at[1]), f(at[2])));
        let z = self.add(format!("IFCDIRECTION(({},{},{}))", f(z[0]), f(z[1]), f(z[2])));
        let x = self.add(format!("IFCDIRECTION(({},{},{}))", f(x[0]), f(x[1]), f(x[2])));
        self.add(format!("IFCAXIS2PLACEMENT3D(#{p},#{z},#{x})"))
    }

    /// `profile` (with `{}` for its 2D position) swept `depth` along the
    /// placement's z from `at`; the product is `entity` with `{}` for its
    /// placement and shape. Returns the product.
    fn extrusion(&mut self, entity: &str, profile: &str, at: [f64; 3], z: [f64; 3], x: [f64; 3], depth: f64) -> usize {
        let p2 = self.add("IFCCARTESIANPOINT((0.,0.))".into());
        let p2 = self.add(format!("IFCAXIS2PLACEMENT2D(#{p2},$)"));
        let profile = self.add(profile.replace("{}", &format!("#{p2}")));
        let position = self.placement([0., 0., 0.], [0., 0., 1.], [1., 0., 0.]);
        let dir = self.add("IFCDIRECTION((0.,0.,1.))".into());
        let solid = self.add(format!("IFCEXTRUDEDAREASOLID(#{profile},#{position},#{dir},{})", f(depth)));
        let rep = self.add(format!("IFCSHAPEREPRESENTATION(#6,'Body','SweptSolid',(#{solid}))"));
        let shape = self.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"));
        let local = self.placement(at, z, x);
        let place = self.add(format!("IFCLOCALPLACEMENT(#{},#{local})", self.site));
        let gid = self.gid();
        self.add(entity.replacen("{gid}", &gid, 1).replacen("{place}", &format!("#{place}"), 1).replacen("{shape}", &format!("#{shape}"), 1))
    }

    /// A pipe along the site's x from `x0`, `length` long, its axis at
    /// (`y`, `z`), outer radius `r`, wall `t`.
    pub(crate) fn pipe(&mut self, name: &str, x0: f64, y: f64, z: f64, length: f64, r: f64, t: f64) -> usize {
        let e = format!("IFCPIPESEGMENT('{{gid}}',$,'{name}',$,$,{{place}},{{shape}},$,.RIGIDSEGMENT.)");
        let p = format!("IFCCIRCLEHOLLOWPROFILEDEF(.AREA.,$,{{}},{},{})", f(r), f(t));
        let id = self.extrusion(&e, &p, [x0, y, z], [1., 0., 0.], [0., 0., 1.], length);
        self.contained.push(id);
        id
    }

    /// A box with walls `t` thick, `w` by `w` outside, centred on (`x`, `y`)
    /// from `z` up `h`.
    pub(crate) fn pit(&mut self, name: &str, x: f64, y: f64, z: f64, w: f64, t: f64, h: f64) -> usize {
        let e = format!("IFCDISTRIBUTIONCHAMBERELEMENT('{{gid}}',$,'{name}',$,$,{{place}},{{shape}},$,.INSPECTIONCHAMBER.)");
        let p = format!("IFCRECTANGLEHOLLOWPROFILEDEF(.AREA.,$,{{}},{},{},{},$,$)", f(w), f(w), f(t));
        let id = self.extrusion(&e, &p, [x, y, z], [0., 0., 1.], [1., 0., 0.], h);
        self.contained.push(id);
        id
    }

    /// A square opening `s` by `s` in `host`, along the site's x from `x0`
    /// for `length`, centred on (`y`, `z`).
    pub(crate) fn opening(&mut self, host: usize, x0: f64, y: f64, z: f64, length: f64, s: f64) {
        let e = "IFCOPENINGELEMENT('{gid}',$,'Opening',$,$,{place},{shape},$,.OPENING.)";
        let p = format!("IFCRECTANGLEPROFILEDEF(.AREA.,$,{{}},{},{})", f(s), f(s));
        let id = self.extrusion(e, &p, [x0, y, z], [1., 0., 0.], [0., 0., 1.], length);
        self.add(format!("IFCRELVOIDSELEMENT('{}',$,$,$,#{host},#{id})", self.gid()));
    }

    /// A slab from (`x0`, `y0`) to (`x1`, `y1`), its top at `top`, `t` thick.
    pub(crate) fn slab(&mut self, name: &str, [x0, y0]: [f64; 2], [x1, y1]: [f64; 2], top: f64, t: f64) -> usize {
        let e = format!("IFCSLAB('{{gid}}',$,'{name}',$,$,{{place}},{{shape}},$,.FLOOR.)");
        let p = format!("IFCRECTANGLEPROFILEDEF(.AREA.,$,{{}},{},{})", f(x1 - x0), f(y1 - y0));
        let id = self.extrusion(&e, &p, [(x0 + x1) / 2., (y0 + y1) / 2., top - t], [0., 0., 1.], [1., 0., 0.], t);
        self.contained.push(id);
        id
    }

    pub(crate) fn text(mut self) -> String {
        let list: Vec<String> = self.contained.iter().map(|k| format!("#{k}")).collect();
        let storey = self.storey;
        self.add(format!("IFCRELCONTAINEDINSPATIALSTRUCTURE('{}',$,$,$,({}),#{storey})", self.gid(), list.join(",")));
        let data: Vec<String> = self.out.iter().enumerate().map(|(k, e)| format!("#{}={e};", k + 1)).collect();
        format!(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ViewDefinition [ReferenceView]'),'2;1');\nFILE_NAME('made-up.ifc','2026-12-25T00:00:00',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{}\nENDSEC;\nEND-ISO-10303-21;\n",
            data.join("\n")
        )
    }
}

/// The three made-up objects: a pipe along x from 0 to 10 at level 19
/// (outer radius 0.3, wall 0.05) into a pit at x 12 (2 m square, walls 0.2,
/// level 18 to 20) whose west wall has a 0.6 m opening round the pipe, and a
/// slab from x 20 to 26, y −2 to 2, level 19.7 to 20. Site coordinates.
fn three() -> String {
    let mut ifc = Ifc::new();
    ifc.pipe("Pipe 1", 0., 0., -1., 10., 0.3, 0.05);
    let pit = ifc.pit("Pit 1", 12., 0., -2., 2., 0.2, 2.);
    ifc.opening(pit, 10.8, 0., -1., 0.6, 0.6);
    ifc.slab("Slab 1", [20., -2.], [26., 2.], 0., 0.3);
    ifc.text()
}

fn file(name: &str, text: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ocs-qp-bodies-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path
}

/// A reference placed at `at` (drawing units), turned `turn` degrees,
/// `scale` drawing units per millimetre of the block.
fn placed(at: [f64; 3], turn: f64, scale: f64) -> DMat4 {
    DMat4::from_translation(DVec3::from(at)) * DMat4::from_rotation_z(turn.to_radians()) * DMat4::from_scale(DVec3::splat(scale))
}

/// The site point (x, y) in the drawing through `m` (block in millimetres
/// of the file's own coordinates).
fn site_in(m: DMat4, x: f64, y: f64) -> [f64; 2] {
    let p = m.transform_point3(DVec3::new((SITE[0] + x) * 1000., (SITE[1] + y) * 1000., 0.));
    [p.x, p.y]
}

fn body<'a>(cut: &'a BodyCut, label: &str) -> &'a BodyOutline {
    cut.bodies.iter().find(|b| b.label == label).unwrap_or_else(|| panic!("no {label} in {:?}", cut.bodies.iter().map(|b| &b.label).collect::<Vec<_>>()))
}

/// The corners of a closed ring with four sides, as (chainage, level)
/// rounded to the millimetre, sorted.
fn corners(ring: &Ring) -> Vec<[i64; 2]> {
    assert!(ring.closed, "{ring:?}");
    let n = ring.points.len();
    let mut out: Vec<[i64; 2]> = (0..n)
        .filter(|&k| {
            let (a, b, c) = (DVec2::from(ring.points[(k + n - 1) % n]), DVec2::from(ring.points[k]), DVec2::from(ring.points[(k + 1) % n]));
            // Straight within single precision, as the IFC library gives it.
            (b - a).normalize().perp_dot((c - b).normalize()).abs() > 1e-6
        })
        .map(|k| ring.points[k].map(|v| (v * 1000.).round() as i64))
        .collect();
    out.sort_unstable();
    out
}

fn rect(c0: f64, c1: f64, z0: f64, z1: f64) -> Vec<[i64; 2]> {
    let mm = |v: f64| (v * 1000.).round() as i64;
    let mut out = vec![[mm(c0), mm(z0)], [mm(c0), mm(z1)], [mm(c1), mm(z0)], [mm(c1), mm(z1)]];
    out.sort_unstable();
    out
}

#[test]
fn pieces_join_into_outlines_with_holes_and_open_runs_stay_open() {
    let square = |s: f64, o: f64| {
        let p = [[o, o], [o + s, o], [o + s, o + s], [o, o + s]];
        (0..4).map(|k| [p[k], p[(k + 1) % 4]]).collect::<Vec<Piece>>()
    };
    let mut pieces = square(4., 0.);
    pieces.extend(square(2., 1.));
    // Out of order and turned round: still the same two outlines.
    pieces.reverse();
    pieces[1] = [pieces[1][1], pieces[1][0]];
    let rings = chain(&pieces, 1e-6);
    assert_eq!(rings.len(), 2);
    assert!(rings.iter().all(|r| r.closed && r.points.len() == 4));
    // Three sides of a square: one run, open, and no fourth side.
    let rings = chain(&square(4., 0.)[..3], 1e-6);
    assert_eq!(rings, vec![Ring { points: vec![[0., 0.], [4., 0.], [4., 4.], [0., 4.]], closed: false }]);
    // Ends a little apart are one point.
    let rings = chain(&[[[0., 0.], [1., 0.]], [[1.0000004, 0.], [1., 1.]], [[1., 1.], [0., 0.0000003]]], 1e-6);
    assert!(rings[0].closed && rings.len() == 1);
}

#[test]
fn ifc_objects_are_cut_with_their_holes_and_openings() {
    let path = file("three.ifc", &three());
    let m = placed([0., 0., 0.], 0., 0.001);
    let source = IfcSource { name: "three".into(), path: Some(path), to_drawing: m };
    let stop = AtomicBool::new(false);
    // Across the pipe at x 5, from 2 m on its south side.
    let line = [site_in(m, 5., -2.), site_in(m, 5., 2.)];
    let cut = cut(&[source.clone()], &[], &line, 1e-4, &stop).unwrap();
    assert_eq!(cut.unread, Vec::<String>::new());
    let pipe = body(&cut, "Pipe 1");
    assert_eq!(pipe.rings.len(), 2, "{:?}", pipe.rings);
    let mut radii: Vec<(f64, f64)> = pipe
        .rings
        .iter()
        .map(|r| {
            assert!(r.closed);
            let d: Vec<f64> = r.points.iter().map(|p| (p[0] - 2.).hypot(p[1] - 19.)).collect();
            (d.iter().copied().fold(f64::MAX, f64::min), d.iter().copied().fold(0., f64::max))
        })
        .collect();
    radii.sort_by(|a, b| a.1.total_cmp(&b.1));
    // On the circles, the chords no more than 2 mm inside.
    assert!(radii[0].1 <= 0.2501 && radii[0].0 >= 0.248, "{radii:?}");
    assert!(radii[1].1 <= 0.3001 && radii[1].0 >= 0.298, "{radii:?}");
    // Along the pipe and through the pit: the pit's two walls, the west one
    // in two round its opening (0.6 m, level 18.7 to 19.3).
    let line = [site_in(m, -1., 0.), site_in(m, 15., 0.)];
    let cut = super::cut(&[source], &[], &line, 1e-4, &stop).unwrap();
    let pit = body(&cut, "Pit 1");
    let mut got: Vec<Vec<[i64; 2]>> = pit.rings.iter().map(corners).collect();
    got.sort();
    let mut want = vec![rect(12., 12.2, 18., 18.7), rect(12., 12.2, 19.3, 20.), rect(13.8, 14., 18., 20.)];
    want.sort();
    assert_eq!(got, want);
    // The pipe's wall above and below its hole, the whole length.
    let pipe = body(&cut, "Pipe 1");
    assert_eq!(pipe.rings.len(), 2, "{:?}", pipe.rings);
    assert_eq!(cut.z.map(|(lo, hi)| ((lo * 1000.).round(), (hi * 1000.).round())), Some((18000., 20000.)));
}

#[test]
fn a_slab_across_a_bend_is_one_outline() {
    let path = file("slab.ifc", &three());
    let m = placed([0., 0., 0.], 0., 0.001);
    let source = IfcSource { name: "slab".into(), path: Some(path), to_drawing: m };
    // East along y 0 from x 17 to the bend at x 23, then north 5 m: in the
    // slab from chainage 3 to 8.
    let line = [site_in(m, 17., 0.), site_in(m, 23., 0.), site_in(m, 23., 5.)];
    let cut = cut(&[source], &[], &line, 1e-4, &AtomicBool::new(false)).unwrap();
    let slab = body(&cut, "Slab 1");
    assert_eq!(slab.rings.len(), 1, "{:?}", slab.rings);
    assert_eq!(corners(&slab.rings[0]), rect(3., 8., 19.7, 20.));
}

#[test]
fn a_moved_turned_scaled_and_raised_reference_cuts_where_it_is_drawn() {
    let path = file("placed.ifc", &three());
    let stop = AtomicBool::new(false);
    // A local grid: the file's E 500000 N 6900000 at drawing (100, 200),
    // turned 30 degrees, 5 m up; then twice as big.
    for scale in [1.0, 2.0] {
        let m = placed([100. - 500_000. * scale, 200. - 6_900_000. * scale, 5.], 0., 0.001 * scale);
        let m = DMat4::from_translation(DVec3::new(100., 200., 0.)) * DMat4::from_rotation_z(30f64.to_radians()) * DMat4::from_translation(DVec3::new(-100., -200., 0.)) * m;
        let source = IfcSource { name: "placed".into(), path: Some(path.clone()), to_drawing: m };
        let line = [site_in(m, -1., 0.), site_in(m, 15., 0.)];
        // The site's origin is where it was said to be.
        let o = site_in(m, 0., 0.);
        assert!((o[0] - 100.).abs() < 1e-6 && (o[1] - 200.).abs() < 1e-6, "{o:?}");
        let cut = cut(&[source], &[], &line, 1e-4, &stop).unwrap();
        let mut got: Vec<Vec<[i64; 2]>> = body(&cut, "Pit 1").rings.iter().map(corners).collect();
        got.sort();
        // Chainages scaled; levels scaled and 5 m up.
        let (c, z) = (|v: f64| v * scale, |v: f64| v * scale + 5.);
        let mut want = vec![rect(c(12.), c(12.2), z(18.), z(18.7)), rect(c(12.), c(12.2), z(19.3), z(20.)), rect(c(13.8), c(14.), z(18.), z(20.))];
        want.sort();
        assert_eq!(got, want, "scale {scale}");
    }
}

#[test]
fn a_missing_file_is_named_and_the_rest_is_cut() {
    let stop = AtomicBool::new(false);
    let gone = IfcSource { name: "gone".into(), path: None, to_drawing: DMat4::IDENTITY };
    let wall = solid_model::box_solid([5., 0., 1.], 1., 4., 2.).unwrap();
    let solid = BodySource { label: "3D solid".into(), shape: Shape::Solid(wall), low: DVec3::new(4.5, -2., 0.), high: DVec3::new(5.5, 2., 2.) };
    let cut = cut(&[gone], &[solid], &[[0., 0.], [10., 0.]], 1e-4, &stop).unwrap();
    assert_eq!(cut.unread, vec!["gone (missing)".to_string()]);
    assert_eq!(corners(&body(&cut, "3D solid").rings[0]), rect(4.5, 5.5, 0., 2.));
    // Stopped, nothing comes back.
    stop.store(true, Ordering::Relaxed);
    assert!(super::cut(&[], &[BodySource { label: String::new(), shape: Shape::Faces(Vec::new()), low: DVec3::ZERO, high: DVec3::ZERO }], &[[0., 0.], [1., 0.]], 1e-4, &stop).is_none());
}

#[test]
fn solids_and_faces_are_cut_across_a_bend_and_far_out() {
    let stop = AtomicBool::new(false);
    // A pipe solid at E 500000 N 6900000: radius 0.3 with a 0.25 hole, its
    // axis along x at level 19.
    let (e, n) = (500_000.0, 6_900_000.0);
    let outer = solid_model::cylinder_solid([0., 0., 0.], 0.3, 10.).unwrap();
    let inner = solid_model::cylinder_solid([0., 0., 0.], 0.25, 10.).unwrap();
    let tube = solid_model::boolean(solid_model::Bool::Subtract, &outer, &inner).unwrap();
    // Lying along x, then out to the survey grid.
    let tube = solid_model::placed(&tube, [0., 1., 0.], [0., 0., 1.], [1., 0., 0.], [e, n, 19.]).unwrap();
    let (low, high) = solid_model::extent(&tube).unwrap();
    let pipe = BodySource { label: "3D solid".into(), shape: Shape::Solid(tube), low: DVec3::from(low), high: DVec3::from(high) };
    let line = [[e + 2., n - 2.], [e + 2., n + 2.]];
    let started = std::time::Instant::now();
    let cut = cut(&[], &[pipe], &line, 1e-4, &stop).unwrap();
    let took = started.elapsed();
    let rings = &body(&cut, "3D solid").rings;
    assert_eq!(rings.len(), 2, "{rings:?}");
    for r in rings {
        assert!(r.closed);
        let d: Vec<f64> = r.points.iter().map(|p| (p[0] - 2.).hypot(p[1] - 19.)).collect();
        let (lo, hi) = (d.iter().copied().fold(f64::MAX, f64::min), d.iter().copied().fold(0., f64::max));
        assert!((lo - 0.25).abs() < 1e-3 && (hi - 0.25).abs() < 1e-3 || (lo - 0.3).abs() < 1e-3 && (hi - 0.3).abs() < 1e-3, "{lo} {hi}");
    }
    eprintln!("a pipe solid at E {e} N {n} cut in {took:?}");
    // A wall's faces (a box 1 by 4 by 2) across a bend at (5, 0).
    let c = |x: f64, y: f64, z: f64| DVec3::new(x, y, z);
    let v = [c(3., -0.5, 0.), c(7., -0.5, 0.), c(7., 0.5, 0.), c(3., 0.5, 0.), c(3., -0.5, 2.), c(7., -0.5, 2.), c(7., 0.5, 2.), c(3., 0.5, 2.)];
    let quads = [[0, 1, 2, 3], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]];
    let faces: Vec<[DVec3; 3]> = quads.iter().flat_map(|q| [[v[q[0]], v[q[1]], v[q[2]]], [v[q[0]], v[q[2]], v[q[3]]]]).collect();
    let wall = BodySource { label: "Wall".into(), shape: Shape::Faces(faces), low: c(3., -0.5, 0.), high: c(7., 0.5, 2.) };
    // From (5, -3) north to the bend at (5, 0), then east: in the wall from
    // chainage 2.5 to 3 + 2.
    let cut = super::cut(&[], &[wall], &[[5., -3.], [5., 0.], [10., 0.]], 1e-4, &stop).unwrap();
    let rings = &body(&cut, "Wall").rings;
    assert_eq!(rings.len(), 1, "{rings:?}");
    assert_eq!(corners(&rings[0]), rect(2.5, 5., 0., 2.));
}

/// Times a large made-up model: a street grid of 2 500 pipes, 500 pits with
/// openings and 250 slabs over 1 km by 1 km at E 500000 N 6900000, cut along
/// a line of 12 parts. Run by hand (`--ignored --nocapture`).
#[test]
#[ignore]
fn timing_a_large_model() {
    // `QP_GRID` pipes a side, 50 at first.
    let n: usize = std::env::var("QP_GRID").ok().and_then(|v| v.parse().ok()).unwrap_or(50);
    let mut ifc = Ifc::new();
    for row in 0..n {
        for col in 0..n {
            let (x, y) = (col as f64 * 20., row as f64 * 20.);
            ifc.pipe(&format!("Pipe {row}-{col}"), x, y, -1.5, 18., 0.3, 0.05);
            if (row + col) % 5 == 0 {
                let pit = ifc.pit(&format!("Pit {row}-{col}"), x + 19., y, -2.5, 1.2, 0.15, 2.5);
                ifc.opening(pit, x + 18.3, y, -1.5, 0.5, 0.7);
            }
            if (row * n + col) % 10 == 0 {
                ifc.slab(&format!("Slab {row}-{col}"), [x, y + 3.], [x + 15., y + 9.], 0., 0.25);
            }
        }
    }
    let text = ifc.text();
    let path = file("large.ifc", &text);
    eprintln!("large model: {:.1} MB", text.len() as f64 / 1e6);
    let m = placed([0., 0., 0.], 0., 0.001);
    let source = IfcSource { name: "large".into(), path: Some(path), to_drawing: m };
    // A zigzag over the grid, 12 parts.
    let line: Vec<[f64; 2]> = (0..=12).map(|k| site_in(m, 40. + k as f64 * 75. * n as f64 / 50., if k % 2 == 0 { 30. } else { 19. * n as f64 })).collect();
    let stop = AtomicBool::new(false);
    release();
    let t = std::time::Instant::now();
    let first = cut(std::slice::from_ref(&source), &[], &line, 1e-4, &stop).unwrap();
    let first_took = t.elapsed();
    let t = std::time::Instant::now();
    let again = cut(std::slice::from_ref(&source), &[], &line, 1e-4, &stop).unwrap();
    let again_took = t.elapsed();
    assert_eq!(first, again);
    let rings: usize = first.bodies.iter().map(|b| b.rings.len()).sum();
    eprintln!("read and cut: {first_took:?}; cut again (file kept): {again_took:?}; {} bodies, {rings} outlines", first.bodies.len());
    assert!(first.bodies.len() > 50, "{}", first.bodies.len());
    // One step of a cross section: 20 m of the first part, the file kept.
    let u = [line[1][0] - line[0][0], line[1][1] - line[0][1]];
    let k = 20.0 / u[0].hypot(u[1]);
    let across = [line[0], [line[0][0] + u[0] * k, line[0][1] + u[1] * k]];
    let t = std::time::Instant::now();
    let step = cut(std::slice::from_ref(&source), &[], &across, 1e-4, &stop).unwrap();
    eprintln!("a step 20 m long (file kept): {:?}; {} bodies", t.elapsed(), step.bodies.len());
}

/// The made-up objects as a file, for the application's tests.
const THREE_FIXTURE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/quick-profile/three-bodies.ifc"));

/// The fixture is what [`three`] makes (`QP_WRITE_FIXTURE=1` writes it).
#[test]
fn the_fixture_is_the_three_made_up_objects() {
    if std::env::var_os("QP_WRITE_FIXTURE").is_some() {
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/quick-profile/three-bodies.ifc"), three()).unwrap();
        return;
    }
    assert_eq!(THREE_FIXTURE.replace("\r\n", "\n"), three());
}
