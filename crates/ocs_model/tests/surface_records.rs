// Moved from acadrust (MPL-2.0), classes/civil/create/{paste,grid}.rs tests; this file stays under MPL-2.0.
//! Surface records the codec writes from what the surface engine
//! (`ocs_tin`) builds: pastes, composites and volume surfaces. The codec's
//! own tests run without an engine, so these run here.

use document::acadrust::classes::civil::*;
use document::acadrust::entities::{EntityType, ExtendedEntityData};
use document::acadrust::io::dwg::{DwgReader, DwgWriter};
use document::acadrust::types::{DxfVersion, Handle, Vector2, Vector3};
use document::acadrust::CadDocument;

/// An empty drawing of the current version, the surface engine set.
fn drawing() -> CadDocument {
    ocs_model::entities::civil::use_surface_engine();
    let mut doc = CadDocument::new();
    doc.version = DxfVersion::AC1032;
    doc
}

mod paste {
    use super::*;


    /// A square from `(x0, y0)` to `(x1, y1)` (two triangles), at `z(x, y)`.
    fn square(doc: &mut CadDocument, name: &str, (x0, y0): (f64, f64), (x1, y1): (f64, f64), z: impl Fn(f64, f64) -> f64) -> Handle {
        let v = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| Vector3::new(x, y, z(x, y)));
        add_tin_surface_from_triangles(doc, name, &v, &[[0, 1, 2], [0, 2, 3]], &[false; 2], None).unwrap()
    }
    fn paste(doc: &CadDocument, h: Handle) -> TinDefinition {
        TinDefinition { operation: TinOperation::PasteSurface, id: [0; 16], texts: vec![name(doc, h)], sources: vec![h.value()] }
    }
    fn name(doc: &CadDocument, h: Handle) -> String {
        let Some(EntityType::Extended(x)) = doc.get_entity(h) else { panic!("no surface") };
        let ExtendedEntityData::Civil(a) = &x.data else { panic!("not a surface") };
        a.surface_name().unwrap_or_default()
    }
    /// A surface of the base's points with `pasted` pasted onto it, then
    /// `more` definitions.
    fn pasted_onto(doc: &mut CadDocument, points: &[Vector3], pasted: &[Handle], more: &[TinDefinition]) -> Handle {
        let mut defs = vec![TinDefinition { operation: TinOperation::AddPoints(points.to_vec()), id: [0; 16], texts: Vec::new(), sources: Vec::new() }];
        defs.extend(pasted.iter().map(|h| paste(doc, *h)));
        defs.extend(more.iter().cloned());
        add_tin_surface_with(doc, "P", &defs, false, None).unwrap()
    }
    fn grid_points((x0, y0): (f64, f64), (x1, y1): (f64, f64), n: usize, z: impl Fn(f64, f64) -> f64) -> Vec<Vector3> {
        (0..=n)
            .flat_map(|i| (0..=n).map(move |j| (x0 + (x1 - x0) * i as f64 / n as f64, y0 + (y1 - y0) * j as f64 / n as f64)))
            .map(|(x, y)| Vector3::new(x, y, z(x, y)))
            .collect()
    }
    fn drawn(doc: &CadDocument, h: Handle) -> Vec<[Vector3; 3]> {
        let Some(EntityType::Extended(x)) = doc.get_entity(h) else { panic!("no surface") };
        let ExtendedEntityData::Civil(a) = &x.data else { panic!("not a surface") };
        a.tin_surface().unwrap().visible_triangles().collect()
    }
    /// Elevation of drawn triangles at a plan point; `None` off them.
    fn elevation(tris: &[[Vector3; 3]], x: f64, y: f64) -> Option<f64> {
        tris.iter().find_map(|[a, b, c]| {
            let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
            let l1 = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / d;
            let l2 = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / d;
            let l3 = 1.0 - l1 - l2;
            (l1 >= -1e-9 && l2 >= -1e-9 && l3 >= -1e-9).then(|| l1 * a.z + l2 * b.z + l3 * c.z)
        })
    }
    fn plan_area(tris: &[[Vector3; 3]]) -> f64 {
        tris.iter().map(|[a, b, c]| ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)) / 2.0).sum()
    }
    /// The plan distance from `(x, y)` to the rectangle `lo`-`hi` (0 inside).
    fn off(x: f64, y: f64, lo: (f64, f64), hi: (f64, f64)) -> f64 {
        (x - x.clamp(lo.0, hi.0)).hypot(y - y.clamp(lo.1, hi.1))
    }
    /// Checks the drawn triangles on a fine grid over `lo`-`hi`: `expected`
    /// gives the elevation (None = no surface), or `Some(NAN)` for points in
    /// the 1 mm wall, which only need to be between `wall.0` and `wall.1`.
    fn assert_matches(tris: &[[Vector3; 3]], lo: (f64, f64), hi: (f64, f64), wall: (f64, f64), expected: impl Fn(f64, f64) -> Option<f64>) {
        for [a, b, c] in tris {
            assert!((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x) > 0.0, "a clockwise or flat triangle");
        }
        let n = 120;
        for i in 0..=n {
            for j in 0..=n {
                let (x, y) = (lo.0 + (hi.0 - lo.0) * i as f64 / n as f64, lo.1 + (hi.1 - lo.1) * j as f64 / n as f64);
                match (elevation(tris, x, y), expected(x, y)) {
                    (Some(z), Some(e)) if e.is_nan() => assert!(z >= wall.0.min(wall.1) - 1e-9 && z <= wall.0.max(wall.1) + 1e-9, "at ({x}, {y}): {z} not in the wall"),
                    (Some(z), Some(e)) => assert!((z - e).abs() < 1e-7, "at ({x}, {y}): {z}, expected {e}"),
                    (None, None) => {}
                    (got, e) => panic!("at ({x}, {y}): {got:?}, expected {e:?}"),
                }
            }
        }
    }
    /// A square at 5 pasted onto a sloping plane: inside the square, 5;
    /// 2 mm or more outside it, the plane; between, the wall.
    #[test]
    fn a_pasted_square_replaces_the_plane_inside_it() {
        let mut doc = drawing();
        let base = |x: f64, _: f64| 1.0 + 0.1 * x;
        let sq = square(&mut doc, "SQ", (3.0, 3.0), (7.0, 7.0), |_, _| 5.0);
        let h = pasted_onto(&mut doc, &grid_points((0.0, 0.0), (10.0, 10.0), 10, base), &[sq], &[]);
        let tris = drawn(&doc, h);
        let (lo, hi) = ((3.0, 3.0), (7.0, 7.0));
        assert_matches(&tris, (0.0, 0.0), (10.0, 10.0), (1.0, 5.0), |x, y| match off(x, y, lo, hi) {
            0.0 => Some(5.0),
            d if d >= 0.002 => Some(base(x, y)),
            _ => Some(f64::NAN),
        });
        assert!((plan_area(&tris) - 100.0).abs() < 1e-6);
    }
    /// A pasted ring: the ring replaces the plane; in its hole, where the
    /// pasted surface has no triangles, the plane is kept.
    #[test]
    fn a_paste_with_a_hole_keeps_the_base_in_the_hole() {
        let mut doc = drawing();
        let v: Vec<Vector3> = [(2.0, 2.0), (8.0, 2.0), (8.0, 8.0), (2.0, 8.0), (4.0, 4.0), (6.0, 4.0), (6.0, 6.0), (4.0, 6.0)].iter().map(|(x, y)| Vector3::new(*x, *y, 5.0)).collect();
        let t = [[0, 1, 5], [0, 5, 4], [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7]];
        let ring = add_tin_surface_from_triangles(&mut doc, "RING", &v, &t, &[false; 8], None).unwrap();
        let h = pasted_onto(&mut doc, &grid_points((0.0, 0.0), (10.0, 10.0), 10, |_, _| 0.0), &[ring], &[]);
        let tris = drawn(&doc, h);
        assert_matches(&tris, (0.0, 0.0), (10.0, 10.0), (0.0, 5.0), |x, y| {
            let (outer, hole) = (off(x, y, (2.0, 2.0), (8.0, 8.0)), off(x, y, (4.0, 4.0), (6.0, 6.0)));
            // How far inside the hole's edge.
            let inside_hole = (x - 4.0).min(6.0 - x).min(y - 4.0).min(6.0 - y);
            if outer == 0.0 && (hole > 0.0 || inside_hole == 0.0) {
                Some(5.0)
            } else if outer >= 0.002 || inside_hole >= 0.002 {
                Some(0.0)
            } else {
                Some(f64::NAN)
            }
        });
        assert!((plan_area(&tris) - 100.0).abs() < 1e-6);
    }
    /// A paste partly outside the base: the result covers both, the pasted
    /// surface wherever it is, the base elsewhere, nothing outside both.
    #[test]
    fn a_paste_partly_outside_the_base_extends_it() {
        let mut doc = drawing();
        let sq = square(&mut doc, "SQ", (8.0, 3.0), (12.0, 7.0), |_, _| 5.0);
        let h = pasted_onto(&mut doc, &grid_points((0.0, 0.0), (10.0, 10.0), 10, |_, _| 0.0), &[sq], &[]);
        let tris = drawn(&doc, h);
        assert_matches(&tris, (-1.0, -1.0), (13.0, 11.0), (0.0, 5.0), |x, y| {
            let (base, pasted) = (off(x, y, (0.0, 0.0), (10.0, 10.0)), off(x, y, (8.0, 3.0), (12.0, 7.0)));
            if pasted == 0.0 {
                Some(5.0)
            } else if base > 0.0 {
                None
            } else if pasted >= 0.002 {
                Some(0.0)
            } else {
                Some(f64::NAN)
            }
        });
        assert!((plan_area(&tris) - (100.0 + 8.0)).abs() < 1e-6);
    }
    /// The wall is 1 mm wide and straight: the pasted surface's elevation on
    /// its edge, the base's 1 mm outside, halfway between at 0.5 mm (to the
    /// grid: the wall's foot is rounded to 0.06 micrometres).
    #[test]
    fn the_wall_at_the_paste_edge_is_1_mm_wide() {
        let mut doc = drawing();
        let sq = square(&mut doc, "SQ", (3.0, 3.0), (7.0, 7.0), |_, _| 1.0);
        let h = pasted_onto(&mut doc, &grid_points((0.0, 0.0), (10.0, 10.0), 10, |_, _| 0.0), &[sq], &[]);
        let tris = drawn(&doc, h);
        for (x, z) in [(7.0, 1.0), (7.00025, 0.75), (7.0005, 0.5), (7.001, 0.0), (7.0011, 0.0), (6.9999, 1.0)] {
            let got = elevation(&tris, x, 5.0).unwrap();
            assert!((got - z).abs() < 1e-4, "at x = {x}: {got}, expected {z}");
        }
    }
    /// In a millimetre drawing the wall is still 1 mm: 1 drawing unit.
    #[test]
    fn the_wall_is_1_mm_in_a_millimetre_drawing() {
        let mut doc = drawing();
        doc.header.insertion_units = 4;
        let sq = square(&mut doc, "SQ", (3000.0, 3000.0), (7000.0, 7000.0), |_, _| 1000.0);
        let h = pasted_onto(&mut doc, &grid_points((0.0, 0.0), (10_000.0, 10_000.0), 10, |_, _| 0.0), &[sq], &[]);
        let tris = drawn(&doc, h);
        for (x, z) in [(7000.0, 1000.0), (7000.5, 500.0), (7001.0, 0.0), (7002.0, 0.0)] {
            let got = elevation(&tris, x, 5000.0).unwrap();
            assert!((got - z).abs() < 0.1, "at x = {x}: {got}, expected {z}");
        }
    }
    /// Definitions after the paste apply to the pasted result.
    #[test]
    fn a_definition_after_the_paste_applies_to_the_result() {
        let mut doc = drawing();
        let sq = square(&mut doc, "SQ", (3.0, 3.0), (7.0, 7.0), |_, _| 5.0);
        let raise = TinDefinition { operation: TinOperation::Raise(2.0), id: [0; 16], texts: Vec::new(), sources: Vec::new() };
        let h = pasted_onto(&mut doc, &grid_points((0.0, 0.0), (10.0, 10.0), 10, |_, _| 0.0), &[sq], &[raise]);
        let tris = drawn(&doc, h);
        assert!((elevation(&tris, 5.0, 5.0).unwrap() - 7.0).abs() < 1e-9);
        assert!((elevation(&tris, 1.0, 1.0).unwrap() - 2.0).abs() < 1e-9);
    }
    /// A surface with a paste definition round trips through DWG: the
    /// definition (its pasted surface's name and handle) and the pasted
    /// triangulation.
    #[test]
    fn a_surface_with_a_paste_round_trips() {
        use document::acadrust::io::dwg::{DwgReader, DwgWriter};
        let mut doc = drawing();
        let sq = square(&mut doc, "SQ", (3.0, 3.0), (7.0, 7.0), |_, _| 5.0);
        let h = pasted_onto(&mut doc, &grid_points((0.0, 0.0), (10.0, 10.0), 10, |_, _| 0.0), &[sq], &[]);
        let path = std::env::temp_dir().join(format!("surface-paste-{}.dwg", std::process::id()));
        DwgWriter::write_to_file(&path, &doc).unwrap();
        let back = DwgReader::from_file(&path).unwrap().read().unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(drawn(&back, h), drawn(&doc, h));
        let Some(EntityType::Extended(x)) = back.get_entity(h) else { panic!() };
        let ExtendedEntityData::Civil(a) = &x.data else { panic!() };
        let (defs, _) = a.tin_definitions().unwrap();
        assert_eq!(defs[1].operation, TinOperation::PasteSurface);
        assert_eq!(defs[1].sources, vec![sq.value()]);
        assert_eq!(defs[1].texts, vec!["SQ".to_string()]);
        assert!((elevation(&drawn(&back, h), 5.0, 5.0).unwrap() - 5.0).abs() < 1e-9);
    }
    fn points_def(points: Vec<Vector3>) -> TinDefinition {
        TinDefinition { operation: TinOperation::AddPoints(points), id: [0; 16], texts: Vec::new(), sources: Vec::new() }
    }
    /// The test stack: original ground (a sloping plane over 0-10), a
    /// stripping square over 2-8 at -0.3 and a pickup square over 4-6 at 1,
    /// the two squares as point surfaces, so they can change.
    fn stack(doc: &mut CadDocument) -> (Handle, Handle, Handle) {
        let og = add_tin_surface(doc, "OG", &grid_points((0.0, 0.0), (10.0, 10.0), 10, |x, _| 0.1 * x), None).unwrap();
        let strip = add_tin_surface(doc, "STRIP", &grid_points((2.0, 2.0), (8.0, 8.0), 1, |_, _| -0.3), None).unwrap();
        let pick = add_tin_surface(doc, "PICKUP", &grid_points((4.0, 4.0), (6.0, 6.0), 1, |_, _| 1.0), None).unwrap();
        (og, strip, pick)
    }
    /// The stack's expected elevation with the pickup at `top`, and the
    /// wall's bounds: the last member wherever it is, with a wall within
    /// 2 mm outside the edges of the ones above.
    fn expected_stack(top: f64, strip: f64) -> impl Fn(f64, f64) -> Option<f64> {
        move |x, y| {
            let (s, p) = (off(x, y, (2.0, 2.0), (8.0, 8.0)), off(x, y, (4.0, 4.0), (6.0, 6.0)));
            if p == 0.0 {
                Some(top)
            } else if s == 0.0 && p >= 0.002 {
                Some(strip)
            } else if s >= 0.002 {
                Some(0.1 * x)
            } else {
                Some(f64::NAN)
            }
        }
    }
    /// Original ground, then stripping, then today's pickup: the last
    /// member wins wherever it has triangles, the ones before it elsewhere.
    #[test]
    fn a_composite_keeps_the_last_member_wherever_it_is() {
        let mut doc = drawing();
        let (og, strip, pick) = stack(&mut doc);
        let h = add_tin_surface_composite(&mut doc, "COMPOSITE", &[og, strip, pick], None).unwrap();
        let tris = drawn(&doc, h);
        assert_matches(&tris, (0.0, 0.0), (10.0, 10.0), (-0.3, 1.0), expected_stack(1.0, -0.3));
        assert!((plan_area(&tris) - 100.0).abs() < 1e-6);
        let Some(EntityType::Extended(x)) = doc.get_entity(h) else { panic!() };
        let ExtendedEntityData::Civil(a) = &x.data else { panic!() };
        let (defs, auto) = a.tin_definitions().unwrap();
        assert!(auto, "a composite rebuilds itself when a member changes");
        assert_eq!(defs.iter().map(|d| (d.operation.clone(), d.sources.clone(), d.texts.clone())).collect::<Vec<_>>(), [(og, "OG"), (strip, "STRIP"), (pick, "PICKUP")].map(|(h, n)| (TinOperation::PasteSurface, vec![h.value()], vec![n.to_string()])).to_vec());
    }
    /// The order matters: the stripping given last covers the pickup.
    #[test]
    fn the_order_of_the_members_matters() {
        let mut doc = drawing();
        let (og, strip, pick) = stack(&mut doc);
        let h = add_tin_surface_composite(&mut doc, "COMPOSITE", &[og, pick, strip], None).unwrap();
        let tris = drawn(&doc, h);
        assert!((elevation(&tris, 5.0, 5.0).unwrap() + 0.3).abs() < 1e-9);
        assert!((elevation(&tris, 1.0, 5.0).unwrap() - 0.1).abs() < 1e-9);
    }
    /// A member changes (the pickup is surveyed again, 1 m higher): the
    /// composite keeps its stored triangles until it is rebuilt, then
    /// follows the member, keeping its name and layer.
    #[test]
    fn a_composite_rebuilds_when_a_member_changes() {
        let mut doc = drawing();
        let (og, strip, pick) = stack(&mut doc);
        let h = add_tin_surface_composite(&mut doc, "COMPOSITE", &[og, strip, pick], None).unwrap();
        set_tin_surface_definitions(&mut doc, pick, &[points_def(grid_points((4.0, 4.0), (6.0, 6.0), 1, |_, _| 2.0))], false).unwrap();
        assert!((elevation(&drawn(&doc, pick), 5.0, 5.0).unwrap() - 2.0).abs() < 1e-9);
        assert!((elevation(&drawn(&doc, h), 5.0, 5.0).unwrap() - 1.0).abs() < 1e-9);
        assert_eq!(rebuild_surfaces_pasting(&mut doc, pick).unwrap(), vec![h]);
        assert_matches(&drawn(&doc, h), (0.0, 0.0), (10.0, 10.0), (-0.3, 2.0), expected_stack(2.0, -0.3));
        assert_eq!(name(&doc, h), "COMPOSITE");
        let Some(EntityType::Extended(x)) = doc.get_entity(h) else { panic!() };
        assert_eq!(x.common.layer, "0");
    }
    /// Today's pickup is added on top of the stack.
    #[test]
    fn a_member_is_added_on_top() {
        let mut doc = drawing();
        let (og, strip, pick) = stack(&mut doc);
        let h = add_tin_surface_composite(&mut doc, "COMPOSITE", &[og, strip], None).unwrap();
        assert!((elevation(&drawn(&doc, h), 5.0, 5.0).unwrap() + 0.3).abs() < 1e-9);
        let defs = [og, strip, pick].map(|m| paste(&doc, m));
        set_tin_surface_definitions(&mut doc, h, &defs, true).unwrap();
        assert_matches(&drawn(&doc, h), (0.0, 0.0), (10.0, 10.0), (-0.3, 1.0), expected_stack(1.0, -0.3));
    }
    /// A composite pasting a composite: a change to the inner one's member
    /// rebuilds the inner one, then the outer one.
    #[test]
    fn a_composite_of_composites_rebuilds_in_order() {
        let mut doc = drawing();
        let (og, strip, pick) = stack(&mut doc);
        let inner = add_tin_surface_composite(&mut doc, "INNER", &[og, strip], None).unwrap();
        let outer = add_tin_surface_composite(&mut doc, "OUTER", &[inner, pick], None).unwrap();
        set_tin_surface_definitions(&mut doc, strip, &[points_def(grid_points((2.0, 2.0), (8.0, 8.0), 1, |_, _| -0.5))], false).unwrap();
        assert_eq!(rebuild_surfaces_pasting(&mut doc, strip).unwrap(), vec![inner, outer]);
        assert_matches(&drawn(&doc, outer), (0.0, 0.0), (10.0, 10.0), (-0.5, 1.0), expected_stack(1.0, -0.5));
    }
    /// Surfaces that would paste each other, a member given twice, no
    /// members, or a member that is not a surface: refused.
    #[test]
    fn bad_composites_are_refused() {
        let mut doc = drawing();
        let (og, strip, _) = stack(&mut doc);
        let nothing = doc.allocate_handle();
        add_tin_surface_composite(&mut doc, "C", &[], None).unwrap_err();
        add_tin_surface_composite(&mut doc, "C", &[og, og], None).unwrap_err();
        add_tin_surface_composite(&mut doc, "C", &[og, nothing], None).unwrap_err();
        let inner = add_tin_surface_composite(&mut doc, "INNER", &[og, strip], None).unwrap();
        let outer = add_tin_surface_composite(&mut doc, "OUTER", &[inner], None).unwrap();
        let before = drawn(&doc, inner);
        let cycle = [paste(&doc, og), paste(&doc, outer)];
        assert!(set_tin_surface_definitions(&mut doc, inner, &cycle, true).is_err());
        let itself = [paste(&doc, inner)];
        assert!(set_tin_surface_definitions(&mut doc, inner, &itself, true).is_err());
        assert_eq!(drawn(&doc, inner), before);
    }
    /// A surface that does not rebuild itself is left as it is.
    #[test]
    fn a_surface_without_auto_rebuild_is_left_as_it_is() {
        let mut doc = drawing();
        let (og, _, pick) = stack(&mut doc);
        let defs = [paste(&doc, og), paste(&doc, pick)];
        let fixed = add_tin_surface_with(&mut doc, "FIXED", &defs, false, None).unwrap();
        let auto = add_tin_surface_with(&mut doc, "AUTO", &defs, true, None).unwrap();
        set_tin_surface_definitions(&mut doc, pick, &[points_def(grid_points((4.0, 4.0), (6.0, 6.0), 1, |_, _| 2.0))], false).unwrap();
        assert_eq!(rebuild_surfaces_pasting(&mut doc, pick).unwrap(), vec![auto]);
        assert!((elevation(&drawn(&doc, fixed), 5.0, 5.0).unwrap() - 1.0).abs() < 1e-9);
        assert!((elevation(&drawn(&doc, auto), 5.0, 5.0).unwrap() - 2.0).abs() < 1e-9);
    }
    /// A surface whose triangles are stored, not built (a snapshot, as
    /// from a LandXML file), cannot be rebuilt; it can still be a member.
    #[test]
    fn a_surface_of_stored_triangles_is_not_rebuilt() {
        let mut doc = drawing();
        let sq = square(&mut doc, "SQ", (3.0, 3.0), (7.0, 7.0), |_, _| 5.0);
        assert!(rebuild_tin_surface(&mut doc, sq).is_err());
        let (og, _, _) = stack(&mut doc);
        let h = add_tin_surface_composite(&mut doc, "C", &[og, sq], None).unwrap();
        rebuild_tin_surface(&mut doc, h).unwrap();
        assert!((elevation(&drawn(&doc, h), 5.0, 5.0).unwrap() - 5.0).abs() < 1e-9);
    }
    /// A composite round trips through DWG, and the read drawing rebuilds
    /// it to the same triangles.
    #[test]
    fn a_composite_round_trips_and_rebuilds_after_reading() {
        use document::acadrust::io::dwg::{DwgReader, DwgWriter};
        let mut doc = drawing();
        let (og, strip, pick) = stack(&mut doc);
        let h = add_tin_surface_composite(&mut doc, "COMPOSITE", &[og, strip, pick], None).unwrap();
        let path = std::env::temp_dir().join(format!("surface-composite-{}.dwg", std::process::id()));
        DwgWriter::write_to_file(&path, &doc).unwrap();
        let mut back = DwgReader::from_file(&path).unwrap().read().unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(drawn(&back, h), drawn(&doc, h));
        rebuild_tin_surface(&mut back, h).unwrap();
        assert_eq!(drawn(&back, h), drawn(&doc, h));
        assert_eq!(name(&back, h), "COMPOSITE");
    }
}

mod volume {
    use super::*;


    fn reread(doc: &CadDocument) -> CadDocument {
        let path = std::env::temp_dir().join(format!("surface-grid-{}-{:?}.dwg", std::process::id(), std::thread::current().id()));
        DwgWriter::write_to_file(&path, doc).unwrap();
        let back = DwgReader::from_file(&path).unwrap().read().unwrap();
        std::fs::remove_file(&path).unwrap();
        back
    }
    fn arch(doc: &CadDocument, h: Handle) -> document::acadrust::classes::arch::ToolsetEntity {
        let Some(EntityType::Extended(x)) = doc.get_entity(h) else { panic!() };
        let ExtendedEntityData::Civil(a) = &x.data else { panic!() };
        a.clone()
    }
    fn props(name: &str) -> SurfaceProperties {
        SurfaceProperties { name: name.into(), description: "D".into(), ..SurfaceProperties::default() }
    }
    #[test]
    fn volumes_take_the_difference() {
        let mut doc = drawing();
        let square = |z: f64| [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0), (20.0, 20.0)].map(|(x, y)| Vector3::new(x, y, z + x / 10.0));
        let base = add_tin_surface(&mut doc, "B", &square(0.0), None).unwrap();
        let comparison = add_tin_surface(&mut doc, "C", &square(5.0), None).unwrap();
        add_grid_volume_surface(&mut doc, &props("V"), base, base, Vector2::new(10.0, 10.0), 0.0, (1.0, 1.0)).unwrap_err();
        let grid = add_grid_volume_surface(&mut doc, &props("GV"), base, comparison, Vector2::new(10.0, 10.0), 0.0, (1.2, 0.9)).unwrap();
        let tin = add_tin_volume_surface(&mut doc, &props("TV"), base, comparison, (1.0, 1.0)).unwrap();
        let back = reread(&doc);
        let g = arch(&back, grid).grid_surface().unwrap();
        // A 5 x 5 node grid over the 40 x 40 square, each node 5 above.
        assert_eq!((g.first_column, g.first_row, g.columns.len(), g.rows), (0, 0, 5, 5));
        assert_eq!(g.nodes().count(), 25);
        assert!(g.nodes().all(|p| (p.z - 5.0).abs() < 1e-9));
        let (defs, _) = arch(&back, grid).tin_definitions().unwrap();
        assert_eq!(defs[0].sources, vec![comparison.value(), base.value()]);
        assert!(matches!(defs[0].operation, TinOperation::GridVolume { cut_factor: 1.2, fill_factor: 0.9, .. }));
        let t = arch(&back, tin);
        assert_eq!(t.surface_name().as_deref(), Some("TV"));
        let tin = t.tin_surface().unwrap();
        assert_eq!(tin.visible_triangles().count(), 4);
        assert!(tin.visible_triangles().flatten().all(|p| (p.z - 5.0).abs() < 1e-9));
    }
    /// A surface of the given counter-clockwise triangles, all drawn.
    fn from_triangles(doc: &mut CadDocument, name: &str, v: &[Vector3], t: &[[usize; 3]]) -> Handle {
        add_tin_surface_from_triangles(doc, name, v, t, &vec![false; t.len()], None).unwrap()
    }
    /// Cut and fill (both positive) of a volume surface's drawn triangles,
    /// as Open CAD Studio sums them: each triangle a prism of its depths,
    /// split along its zero line where they change sign.
    fn cut_fill(triangles: impl Iterator<Item = [Vector3; 3]>) -> (f64, f64) {
        let (mut cut, mut fill) = (0.0, 0.0);
        for [p, q, r] in triangles {
            let area = ((q.x - p.x) * (r.y - p.y) - (r.x - p.x) * (q.y - p.y)).abs() / 2.0;
            let d = [p.z, q.z, r.z];
            let total = area * (d[0] + d[1] + d[2]) / 3.0;
            let corner = |i: usize| {
                let (a, b, c) = (d[i], d[(i + 1) % 3], d[(i + 2) % 3]);
                area * a.powi(3) / (3.0 * (a - b) * (a - c))
            };
            let above = match d.iter().filter(|z| **z > 0.0).count() {
                0 => 0.0,
                1 => corner(d.iter().position(|z| *z > 0.0).unwrap()),
                2 => total - corner(d.iter().position(|z| *z <= 0.0).unwrap()),
                _ => total,
            };
            fill += above;
            cut += above - total;
        }
        (cut, fill)
    }
    /// An L-shaped base (20 x 10 with 10 x 10 on top of its left half) and
    /// a square comparison from (-5, -5) to (15, 15) overlap in an L of
    /// 200 m²: 150 below y = 10 and 50 above. Both slope with y alike, and
    /// the comparison is x - 5 above the base, so the depth is x - 5 and
    /// the cut and fill are exact: below y = 10, 10 x 12.5 cut (x < 5) and
    /// 10 x 50 fill; above it, 5 x 12.5 of each.
    #[test]
    fn an_l_shaped_overlap_cuts_and_fills_exactly() {
        let mut doc = drawing();
        let lb = |x: f64, y: f64| Vector3::new(x, y, 100.0 + 0.1 * y);
        let l = [(0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0), (10.0, 20.0), (0.0, 20.0), (0.0, 10.0)].map(|(x, y)| lb(x, y));
        let base = from_triangles(&mut doc, "L", &l, &[[0, 1, 4], [0, 4, 7], [1, 2, 3], [1, 3, 4], [7, 4, 5], [7, 5, 6]]);
        let sq = |x: f64, y: f64| Vector3::new(x, y, 100.0 + 0.1 * y + x - 5.0);
        let s = [(-5.0, -5.0), (15.0, -5.0), (15.0, 15.0), (-5.0, 15.0), (3.0, 7.0)].map(|(x, y)| sq(x, y));
        let comparison = from_triangles(&mut doc, "S", &s, &[[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]]);
        let h = add_tin_volume_surface(&mut doc, &props("V"), base, comparison, (1.0, 1.0)).unwrap();
        let tin = arch(&reread(&doc), h).tin_surface().unwrap();
        let drawn: Vec<_> = tin.visible_triangles().collect();
        let area: f64 = drawn.iter().map(|[a, b, c]| ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)) / 2.0).sum();
        assert!((area - 200.0).abs() < 1e-6, "overlap area {area}");
        assert!(drawn.iter().flatten().all(|p| (p.z - (p.x - 5.0)).abs() < 1e-6), "a depth is not comparison - base");
        let (cut, fill) = cut_fill(drawn.into_iter());
        assert!((cut - 187.5).abs() < 1e-6, "cut {cut}");
        assert!((fill - 562.5).abs() < 1e-6, "fill {fill}");
    }
    /// Where the boundary tests run: near the origin, and at survey
    /// coordinates (easting 500,000 m, northing 6,000,000 m).
    const PLACES: [(f64, f64); 2] = [(0.0, 0.0), (500_000.0, 6_000_000.0)];
    /// A base plane at 100 m over the square (0, 0)-(100, 100) and a
    /// comparison over (-20, -20)-(80, 120) whose depth over the base is
    /// (x - 50) / 10, both local to `at`, so the overlap is x 0..80 and
    /// y 0..100. Over a rectangle the cut is the area left of x = 50 times
    /// the mean depth there, and the fill the same right of it.
    fn planes(doc: &mut CadDocument, at: (f64, f64)) -> (Handle, Handle) {
        let p = |x: f64, y: f64, z: f64| Vector3::new(at.0 + x, at.1 + y, z);
        let base = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)].map(|(x, y)| p(x, y, 100.0));
        let base = from_triangles(doc, "B", &base, &[[0, 1, 2], [0, 2, 3]]);
        let d = |x: f64| 100.0 + (x - 50.0) / 10.0;
        let comparison = [(-20.0, -20.0), (80.0, -20.0), (80.0, 120.0), (-20.0, 120.0), (30.0, 37.0)].map(|(x, y)| p(x, y, d(x)));
        let comparison = from_triangles(doc, "C", &comparison, &[[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]]);
        (base, comparison)
    }
    /// A closed polyline through the local points `corners`, in their
    /// order (either way round).
    fn outline(doc: &mut CadDocument, at: (f64, f64), corners: &[(f64, f64)]) -> Handle {
        let mut line = document::acadrust::entities::LwPolyline::new();
        line.is_closed = true;
        for (x, y) in corners {
            line.vertices.push(document::acadrust::entities::LwVertex::from_coords(at.0 + x, at.1 + y));
        }
        doc.add_entity(EntityType::LwPolyline(line)).unwrap()
    }
    fn rectangle(doc: &mut CadDocument, at: (f64, f64), (x0, y0): (f64, f64), (x1, y1): (f64, f64)) -> Handle {
        outline(doc, at, &[(x0, y0), (x1, y0), (x1, y1), (x0, y1)])
    }
    fn boundary(boundary_type: TinBoundaryType, lines: &[Handle], name: &str) -> VolumeBoundary {
        VolumeBoundary { boundary_type, lines: lines.to_vec(), mid_ordinate: 1.0, name: name.into() }
    }
    /// The drawn area, cut and fill of a volume surface read back from DWG,
    /// its depths checked against (x - 50) / 10 (local to `at`).
    fn measured(doc: &CadDocument, h: Handle, at: (f64, f64)) -> (f64, f64, f64) {
        let tin = arch(&reread(doc), h).tin_surface().unwrap();
        let drawn: Vec<_> = tin.visible_triangles().collect();
        let area: f64 = drawn.iter().map(|[a, b, c]| ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)) / 2.0).sum();
        assert!(drawn.iter().flatten().all(|p| (p.z - (p.x - at.0 - 50.0) / 10.0).abs() < 1e-6), "a depth is not comparison - base at {at:?}");
        let (cut, fill) = cut_fill(drawn.into_iter());
        (area, cut, fill)
    }
    fn close(what: &str, got: f64, want: f64, at: (f64, f64)) {
        assert!((got - want).abs() < 1e-5, "{what} {got}, expected {want}, at {at:?}");
    }
    /// A rectangle x 20..70, y 20..60 inside the overlap: 2,000 m², cut
    /// 30 x 40 x 1.5 = 1,800 m³ left of x = 50 and fill 20 x 40 x 1 =
    /// 800 m³ right of it. Drawn clockwise: the direction does not matter.
    #[test]
    fn a_boundary_inside_the_overlap_limits_the_volume() {
        for at in PLACES {
            let mut doc = drawing();
            let (base, comparison) = planes(&mut doc, at);
            let lot = outline(&mut doc, at, &[(20.0, 20.0), (20.0, 60.0), (70.0, 60.0), (70.0, 20.0)]);
            let h = add_tin_volume_surface_bounded(&mut doc, &props("V"), base, comparison, (1.0, 1.0), &[boundary(TinBoundaryType::Outer, &[lot], "Lot 1")]).unwrap();
            let (area, cut, fill) = measured(&doc, h, at);
            close("area", area, 2000.0, at);
            close("cut", cut, 1800.0, at);
            close("fill", fill, 800.0, at);
        }
    }
    /// A rectangle x 40..120, y -10..50 crosses the overlap's edges (the
    /// comparison ends at x = 80, the base at y = 0): only the common part
    /// x 40..80, y 0..50 counts, 2,000 m², cut 10 x 50 x 0.5 = 250 m³ and
    /// fill 30 x 50 x 1.5 = 2,250 m³.
    #[test]
    fn a_boundary_across_the_overlap_edge_keeps_the_common_part() {
        for at in PLACES {
            let mut doc = drawing();
            let (base, comparison) = planes(&mut doc, at);
            let lot = rectangle(&mut doc, at, (40.0, -10.0), (120.0, 50.0));
            let h = add_tin_volume_surface_bounded(&mut doc, &props("V"), base, comparison, (1.0, 1.0), &[boundary(TinBoundaryType::Outer, &[lot], "Lot 1")]).unwrap();
            let (area, cut, fill) = measured(&doc, h, at);
            close("area", area, 2000.0, at);
            close("cut", cut, 250.0, at);
            close("fill", fill, 2250.0, at);
        }
    }
    /// An outline x 10..70, y 10..90 with a hole x 55..65, y 40..60: the
    /// outline's 4,800 m² has cut 40 x 80 x 2 = 6,400 m³ and fill
    /// 20 x 80 x 1 = 1,600 m³; the hole takes 200 m² and 10 x 20 x 1 =
    /// 200 m³ of fill out.
    #[test]
    fn a_hole_in_the_boundary_is_left_out() {
        for at in PLACES {
            let mut doc = drawing();
            let (base, comparison) = planes(&mut doc, at);
            let lot = rectangle(&mut doc, at, (10.0, 10.0), (70.0, 90.0));
            let pit = rectangle(&mut doc, at, (55.0, 40.0), (65.0, 60.0));
            let limits = [boundary(TinBoundaryType::Outer, &[lot], "Lot 1"), boundary(TinBoundaryType::Hide, &[pit], "Pit")];
            let h = add_tin_volume_surface_bounded(&mut doc, &props("V"), base, comparison, (1.0, 1.0), &limits).unwrap();
            let (area, cut, fill) = measured(&doc, h, at);
            close("area", area, 4600.0, at);
            close("cut", cut, 6400.0, at);
            close("fill", fill, 1400.0, at);
        }
    }
    /// Applied in order, as the reference application applies them: a show boundary inside
    /// the hole (x 58..62, y 45..55) brings that part back, 40 m² and
    /// 4 x 10 x 1 = 40 m³ of fill.
    #[test]
    fn a_show_boundary_brings_part_of_a_hole_back() {
        for at in PLACES {
            let mut doc = drawing();
            let (base, comparison) = planes(&mut doc, at);
            let lot = rectangle(&mut doc, at, (10.0, 10.0), (70.0, 90.0));
            let pit = rectangle(&mut doc, at, (55.0, 40.0), (65.0, 60.0));
            let ramp = rectangle(&mut doc, at, (58.0, 45.0), (62.0, 55.0));
            let limits = [boundary(TinBoundaryType::Outer, &[lot], "Lot 1"), boundary(TinBoundaryType::Hide, &[pit], "Pit"), boundary(TinBoundaryType::Show, &[ramp], "Ramp")];
            let h = add_tin_volume_surface_bounded(&mut doc, &props("V"), base, comparison, (1.0, 1.0), &limits).unwrap();
            let (area, cut, fill) = measured(&doc, h, at);
            close("area", area, 4640.0, at);
            close("cut", cut, 6400.0, at);
            close("fill", fill, 1440.0, at);
        }
    }
    /// The boundaries are stored as the reference application stores them: after the volume
    /// definition, one boundary definition each, non-destructive (cut
    /// along the line), linking its polylines; they read back from DWG.
    #[test]
    fn volume_boundaries_round_trip() {
        for at in PLACES {
            let mut doc = drawing();
            let (base, comparison) = planes(&mut doc, at);
            let lot = rectangle(&mut doc, at, (10.0, 10.0), (70.0, 90.0));
            let pit = rectangle(&mut doc, at, (55.0, 40.0), (65.0, 60.0));
            let limits = [boundary(TinBoundaryType::Outer, &[lot], "Lot 1"), boundary(TinBoundaryType::Hide, &[pit], "Pit")];
            let h = add_tin_volume_surface_bounded(&mut doc, &props("V"), base, comparison, (1.2, 0.9), &limits).unwrap();
            let a = arch(&reread(&doc), h);
            assert_eq!(a.surface_name().as_deref(), Some("V"));
            let (defs, _) = a.tin_definitions().unwrap();
            assert_eq!(defs.len(), 3);
            assert!(matches!(defs[0].operation, TinOperation::TinVolume { cut_factor: 1.2, fill_factor: 0.9 }));
            assert_eq!(defs[0].sources, vec![comparison.value(), base.value()]);
            let held = |boundary_type| TinOperation::Boundary { boundary_type, non_destructive: true, lines: TinLines { objects: 1, polylines: vec![], mid_ordinate: 1.0, maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 } };
            assert_eq!(defs[1].operation, held(TinBoundaryType::Outer));
            assert_eq!((defs[1].texts.clone(), defs[1].sources.clone()), (vec!["Lot 1".to_string()], vec![lot.value()]));
            assert_eq!(defs[2].operation, held(TinBoundaryType::Hide));
            assert_eq!((defs[2].texts.clone(), defs[2].sources.clone()), (vec!["Pit".to_string()], vec![pit.value()]));
        }
    }
    /// Two lots in one outer boundary both count; without a boundary the
    /// whole overlap does.
    #[test]
    fn two_outlines_in_one_boundary_both_count() {
        for at in PLACES {
            let mut doc = drawing();
            let (base, comparison) = planes(&mut doc, at);
            let west = rectangle(&mut doc, at, (10.0, 10.0), (30.0, 30.0));
            let east = rectangle(&mut doc, at, (60.0, 10.0), (70.0, 30.0));
            let h = add_tin_volume_surface_bounded(&mut doc, &props("V"), base, comparison, (1.0, 1.0), &[boundary(TinBoundaryType::Outer, &[west, east], "Lots")]).unwrap();
            let (area, cut, fill) = measured(&doc, h, at);
            // West: 20 x 20 x 3 cut; east: 10 x 20 x 1.5 fill.
            close("area", area, 600.0, at);
            close("cut", cut, 1200.0, at);
            close("fill", fill, 300.0, at);
            let all = add_tin_volume_surface_bounded(&mut doc, &props("A"), base, comparison, (1.0, 1.0), &[]).unwrap();
            let (area, cut, fill) = measured(&doc, all, at);
            // The overlap x 0..80, y 0..100: 50 x 100 x 2.5 cut, 30 x 100 x 1.5 fill.
            close("area", area, 8000.0, at);
            close("cut", cut, 12500.0, at);
            close("fill", fill, 4500.0, at);
        }
    }
    /// Refused: an open polyline, a polyline crossing itself, a data clip,
    /// a boundary that leaves nothing of the overlap, a boundary without
    /// lines.
    #[test]
    fn unusable_volume_boundaries_are_refused() {
        for at in PLACES {
            let mut doc = drawing();
            let (base, comparison) = planes(&mut doc, at);
            let mut open = document::acadrust::entities::LwPolyline::new();
            for (x, y) in [(10.0, 10.0), (50.0, 10.0), (50.0, 50.0)] {
                open.vertices.push(document::acadrust::entities::LwVertex::from_coords(at.0 + x, at.1 + y));
            }
            let open = doc.add_entity(EntityType::LwPolyline(open)).unwrap();
            let bow = outline(&mut doc, at, &[(10.0, 10.0), (50.0, 50.0), (50.0, 10.0), (10.0, 50.0)]);
            let away = rectangle(&mut doc, at, (200.0, 200.0), (250.0, 250.0));
            let lot = rectangle(&mut doc, at, (10.0, 10.0), (50.0, 50.0));
            for (limit, why) in [
                (boundary(TinBoundaryType::Outer, &[open], "Open"), "does not close"),
                (boundary(TinBoundaryType::Outer, &[bow], "Bow"), "crosses itself"),
                (boundary(TinBoundaryType::DataClip, &[lot], "Clip"), "data clip"),
                (boundary(TinBoundaryType::Outer, &[away], "Away"), "leave nothing"),
                (boundary(TinBoundaryType::Outer, &[], "None"), "needs a closed"),
            ] {
                let name = limit.name.clone();
                let refused = add_tin_volume_surface_bounded(&mut doc, &props("V"), base, comparison, (1.0, 1.0), &[limit]).map(|_| ()).unwrap_err().to_string();
                assert!(refused.contains(why), "{name} at {at:?}: {refused}");
            }
        }
    }
    /// A grid of `n` x `n` points `step` apart, turned by `angle` about
    /// `at`, as two triangles per cell.
    fn synthetic(n: usize, step: f64, angle: f64, at: (f64, f64), z: impl Fn(f64, f64) -> f64) -> (Vec<Vector3>, Vec<[usize; 3]>) {
        let (s, c) = angle.sin_cos();
        let mut v = Vec::with_capacity(n * n);
        for j in 0..n {
            for i in 0..n {
                let (u, w) = (i as f64 * step, j as f64 * step);
                let (x, y) = (at.0 + u * c - w * s, at.1 + u * s + w * c);
                v.push(Vector3::new(x, y, z(x, y)));
            }
        }
        let mut t = Vec::with_capacity(2 * (n - 1) * (n - 1));
        for j in 0..n - 1 {
            for i in 0..n - 1 {
                let k = j * n + i;
                t.push([k, k + 1, k + n + 1]);
                t.push([k, k + n + 1, k + n]);
            }
        }
        (v, t)
    }
    /// Two surfaces of about 100,000 triangles each, one turned against the
    /// other, give their volume surfaces in seconds. An unoptimised test
    /// build is many times slower, so there the surfaces have a quarter of
    /// the triangles, and a looser limit.
    #[test]
    fn large_volume_surfaces_take_seconds() {
        let (n, limit) = if cfg!(debug_assertions) { (113, 15.0) } else { (225, 5.0) };
        let mut doc = drawing();
        let (v, t) = synthetic(n, 1.0, 0.0, (500_000.0, 7_000_000.0), |x, y| 20.0 + 0.01 * x.sin() * 30.0 + 0.2 * (y * 0.13).cos());
        let base = from_triangles(&mut doc, "B", &v, &t);
        let (v, t) = synthetic(n * 215 / 225, 1.05, 0.3, (500_000.0 + n as f64 * 0.18, 6_999_980.0), |x, y| 20.5 + 0.3 * (x * 0.07).sin() * (y * 0.05).cos());
        let comparison = from_triangles(&mut doc, "C", &v, &t);
        let started = std::time::Instant::now();
        let h = add_tin_volume_surface(&mut doc, &props("V"), base, comparison, (1.0, 1.0)).unwrap();
        let tin_time = started.elapsed().as_secs_f64();
        assert!(arch(&doc, h).tin_surface().unwrap().visible_triangles().count() > n * n * 2);
        let started = std::time::Instant::now();
        add_grid_volume_surface(&mut doc, &props("G"), base, comparison, Vector2::new(1.0, 1.0), 0.0, (1.0, 1.0)).unwrap();
        let grid_time = started.elapsed().as_secs_f64();
        assert!(tin_time < limit && grid_time < limit, "TIN volume {tin_time:.1} s, grid volume {grid_time:.1} s");
    }
}

mod tin {
    use super::*;

    #[test]
    fn definitions_round_trip_and_shape_the_triangulation() {
        let mut doc = drawing();
        let grid: Vec<Vector3> = (0..5).flat_map(|i| (0..5).map(move |j| Vector3::new(i as f64 * 25.0, j as f64 * 25.0, 10.0 + i as f64 + j as f64))).collect();
        let lines = |pl: Vec<Vector3>| TinLines { objects: 0, polylines: vec![pl], mid_ordinate: 1.0, maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 };
        let def = |operation, texts: &[&str]| TinDefinition { operation, id: [0; 16], texts: texts.iter().map(|t| t.to_string()).collect(), sources: Vec::new() };
        let (a, b) = (Vector3::new(10.0, 40.0, 30.0), Vector3::new(90.0, 55.0, 30.0));
        let mut defs = vec![
            def(TinOperation::AddPoints(grid), &[]),
            def(TinOperation::Breaklines(TinBreaklineType::Standard, lines(vec![a, b])), &["B1"]),
            def(TinOperation::Boundary { boundary_type: TinBoundaryType::Hide, non_destructive: false, lines: lines(vec![Vector3::new(70.0, -5.0, 0.0), Vector3::new(105.0, -5.0, 0.0), Vector3::new(105.0, 30.0, 0.0), Vector3::new(70.0, 30.0, 0.0), Vector3::new(70.0, -5.0, 0.0)]) }, &["H1"]),
            def(TinOperation::DeleteVertex(Vector2::new(25.0, 75.0)), &[]),
            def(TinOperation::Raise(2.0), &[]),
        ];
        // A caller's id is kept; an all-zero one gets a new id.
        defs[0].id = [7; 16];
        // Texts must match the kinds.
        add_tin_surface_with(&mut doc, "S", &defs[1..2].iter().map(|d| TinDefinition { texts: Vec::new(), ..d.clone() }).collect::<Vec<_>>(), false, None).unwrap_err();
        let h = add_tin_surface_with(&mut doc, "S", &defs, true, None).unwrap();
        let path = std::env::temp_dir().join(format!("surface-tin-defs-{}.dwg", std::process::id()));
        DwgWriter::write_to_file(&path, &doc).unwrap();
        let back = DwgReader::from_file(&path).unwrap().read().unwrap();
        std::fs::remove_file(&path).unwrap();
        let Some(document::acadrust::entities::EntityType::Extended(x)) = back.get_entity(h) else { panic!() };
        let document::acadrust::entities::ExtendedEntityData::Civil(r) = &x.data else { panic!() };
        let (read, auto) = r.tin_definitions().unwrap();
        assert!(auto);
        assert_eq!(read.iter().map(|d| (&d.operation, &d.texts)).collect::<Vec<_>>(), defs.iter().map(|d| (&d.operation, &d.texts)).collect::<Vec<_>>());
        assert_eq!(read[0].id, [7; 16]);
        assert_ne!(read[1].id, [0; 16]);
        let tin = r.tin_surface().unwrap();
        // The breakline is an edge, raised with everything; the deleted
        // vertex is gone; the hide boundary hides the cell it holds.
        let at = |p: Vector3| tin.vertices.iter().position(|v| v.position.x == p.x && v.position.y == p.y).unwrap() as u32;
        let (ia, ib) = (at(a), at(b));
        assert_eq!(tin.vertices[ia as usize].position.z, 32.0);
        assert!(tin.triangles.iter().any(|t| t.is_visible() && t.vertices.contains(&ia) && t.vertices.contains(&ib)));
        assert!(!tin.vertices.iter().any(|v| v.position.x == 25.0 && v.position.y == 75.0));
        assert!(!tin.visible_triangles().any(|t| t.iter().all(|p| p.x >= 75.0 && p.y <= 25.0)));
    }
}

mod tin_definitions {
    use super::*;
    use document::acadrust::classes::arch::ToolsetEntity;
    use document::acadrust::entities::{LwPolyline, LwVertex};

    mod rt_data {
        use super::*;

        pub fn rt_data_drawing() -> CadDocument {
            super::super::drawing()
        }

        pub fn rt_data_roundtrip(doc: &CadDocument) -> CadDocument {
            static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("ocs-rt-data-{}-{n}.dwg", std::process::id()));
            DwgWriter::write_to_file(&path, doc).expect("write the scratch DWG");
            let back = DwgReader::from_file(&path).expect("reopen the scratch DWG").read().expect("parse the scratch DWG");
            std::fs::remove_file(&path).unwrap();
            back
        }

        pub fn rt_data_entities<'a>(doc: &'a CadDocument, dxf_name: &str) -> Vec<(Handle, &'a ToolsetEntity)> {
            doc.entities()
                .filter_map(|e| match e {
                    EntityType::Extended(x) => match &x.data {
                        ExtendedEntityData::Civil(d) if d.dxf_name == dxf_name => Some((x.common.handle, d)),
                        _ => None,
                    },
                    _ => None,
                })
                .collect()
        }
    }

    fn captured_surface(doc: &mut CadDocument) -> (Handle, Handle) {
        let mut numbers = Vec::new();
        for i in 0..4u32 {
            for j in 0..4u32 {
                let n = 16 * i + j + 1;
                add_cogo_point(&mut *doc, Some(n), Vector3::new(i as f64 * 100.0, j as f64 * 100.0, 100.0 + i as f64 * 1.5 + j as f64 * 2.5), Some("TINUPD"), None, None).unwrap();
                numbers.push(n);
            }
        }
        let group = add_point_group(doc, "TINPTS", None, &numbers).unwrap();
        let definitions = vec![TinDefinition { operation: TinOperation::PointGroup, id: [0; 16], texts: vec!["TINPTS".into()], sources: vec![group.value()] }];
        let surface = add_tin_surface_with(doc, "TINUPD", &definitions, false, None).unwrap();
        (surface, group)
    }

    fn polyline(doc: &mut CadDocument, points: &[(f64, f64)], closed: bool) -> Handle {
        let mut line = LwPolyline::new();
        line.is_closed = closed;
        for (x, y) in points {
            line.vertices.push(LwVertex::from_coords(*x, *y));
        }
        doc.add_entity(EntityType::LwPolyline(line)).expect("add polyline")
    }

    fn surface_of(doc: &CadDocument) -> (Handle, Vec<TinDefinition>, document::acadrust::classes::civil::TinSurface) {
        let (handle, data) = rt_data::rt_data_entities(doc, "AECC_TIN_SURFACE").into_iter().next().expect("one surface");
        let (defs, _) = data.tin_definitions().expect("definitions read back");
        (handle, defs, data.tin_surface().expect("mesh reads back"))
    }

    #[test]
    fn definitions_survive_operation_by_operation() {
        let mut doc = rt_data::rt_data_drawing();
        // A 5x5 grid of points, a breakline across it, an outer boundary
        // around everything, an added vertex, an elevation edit, a raise.
        let grid: Vec<Vector3> = (0..5)
            .flat_map(|i| (0..5).map(move |j| Vector3::new(i as f64 * 25.0, j as f64 * 25.0, 10.0 + i as f64 + j as f64)))
            .collect();
        let lines = |pl: Vec<Vector3>| TinLines { objects: 0, polylines: vec![pl], mid_ordinate: 1.5, maximum_distance: 2.0, weeding_distance: 0.25, weeding_angle: 0.1 };
        let definitions = vec![
            TinDefinition { operation: TinOperation::AddPoints(grid.clone()), id: [0; 16], texts: vec![], sources: vec![] },
            TinDefinition {
                operation: TinOperation::Breaklines(TinBreaklineType::Standard, lines(vec![Vector3::new(0.0, 50.0, 12.0), Vector3::new(100.0, 50.0, 14.0)])),
                id: [0; 16],
                texts: vec!["BL1".into()],
                sources: vec![],
            },
            TinDefinition {
                operation: TinOperation::Boundary {
                    boundary_type: TinBoundaryType::Outer,
                    non_destructive: false,
                    lines: lines(vec![Vector3::new(-10.0, -10.0, 0.0), Vector3::new(110.0, -10.0, 0.0), Vector3::new(110.0, 110.0, 0.0), Vector3::new(-10.0, 110.0, 0.0), Vector3::new(-10.0, -10.0, 0.0)]),
                },
                id: [0; 16],
                texts: vec!["BND".into()],
                sources: vec![],
            },
            TinDefinition { operation: TinOperation::AddVertex(Vector3::new(50.0, 75.0, 33.0)), id: [0; 16], texts: vec![], sources: vec![] },
            TinDefinition { operation: TinOperation::Raise(5.0), id: [0; 16], texts: vec![], sources: vec![] },
            TinDefinition { operation: TinOperation::VertexElevation(Vector3::new(0.0, 0.0, 99.5)), id: [0; 16], texts: vec![], sources: vec![] },
        ];
        add_tin_surface_with(&mut doc, "S", &definitions, true, None).unwrap();

        let back = rt_data::rt_data_roundtrip(&doc);
        let data = rt_data::rt_data_entities(&back, "AECC_TIN_SURFACE").into_iter().next().unwrap().1;
        let (defs, auto_rebuild) = data.tin_definitions().expect("definitions read back");
        assert!(auto_rebuild, "the auto-rebuild flag reads back");
        assert_eq!(defs.len(), 6, "one definition per operation");
        for (got, want) in defs.iter().zip(&definitions) {
            assert_eq!(got.operation, want.operation, "operation in order");
            assert_eq!(got.texts, want.texts, "texts in order");
            assert_eq!(got.sources, want.sources);
            assert_eq!(got.id.len(), 16);
        }
        // The breakline's line parameters survive with the bounds as written.
        match &defs[1].operation {
            TinOperation::Breaklines(kind, l) => {
                assert_eq!(kind, &TinBreaklineType::Standard);
                assert_eq!(l.objects, 0);
                assert_eq!(l.polylines, vec![vec![Vector3::new(0.0, 50.0, 12.0), Vector3::new(100.0, 50.0, 14.0)]]);
                assert_eq!(l.mid_ordinate, 1.5);
                assert_eq!(l.maximum_distance, 2.0);
                assert_eq!(l.weeding_distance, 0.25);
                assert_eq!(l.weeding_angle, 0.1);
            }
            other => panic!("definition 2 is {other:?}"),
        }
        match &defs[2].operation {
            TinOperation::Boundary { boundary_type, non_destructive, lines } => {
                assert_eq!(boundary_type, &TinBoundaryType::Outer);
                assert!(!non_destructive);
                assert_eq!(lines.polylines.len(), 1);
            }
            other => panic!("definition 3 is {other:?}"),
        }

        // The triangulation shows the definitions' effect: the added vertex is
        // there, the edited point's elevation is the edit, and the raise
        // lifted every other vertex by 5.
        let tin = data.tin_surface().expect("the triangulation reads back");
        assert!(tin.vertices.iter().any(|v| v.position == Vector3::new(50.0, 75.0, 38.0)), "the added vertex, raised with the rest");
        let raised = |z: f64| z + 5.0;
        for p in &grid {
            // A point at a vertex's plan position replaces its elevation: the
            // added vertex sits on the grid point (50, 75).
            let want_z = if p.x == 50.0 && p.y == 75.0 {
                38.0
            } else if p.x == 0.0 && p.y == 0.0 {
                99.5
            } else if p.x == 100.0 && p.y == 50.0 {
                // The breakline ends on this grid point; a point at a
                // vertex's plan position replaces its elevation (14, raised).
                19.0
            } else {
                raised(p.z)
            };
            assert!(
                tin.vertices.iter().any(|v| v.position.x == p.x && v.position.y == p.y && v.position.z == want_z),
                "grid point ({}, {}) at elevation {want_z}",
                p.x,
                p.y
            );
        }
        // The outer boundary lies outside every data point: a triangle whose
        // every vertex is inside it stays visible (the corner triangles reach
        // outside and are hidden by it).
        let inside = |p: &Vector3| (-10.0..=110.0).contains(&p.x) && (-10.0..=110.0).contains(&p.y);
        let corner = |i: u32| tin.vertices[i as usize].flags & 0x8440 != 0;
        for t in &tin.triangles {
            let all_in = t.vertices.iter().all(|&v| !corner(v) && inside(&tin.vertices[v as usize].position));
            assert_eq!(t.is_visible(), all_in, "triangle {:?} visibility", t.vertices);
        }
    }

    #[test]
    fn a_hide_boundary_hides_the_triangles_inside_it() {
        let mut doc = rt_data::rt_data_drawing();
        let grid: Vec<Vector3> = (0..5)
            .flat_map(|i| (0..5).map(move |j| Vector3::new(i as f64 * 25.0, j as f64 * 25.0, i as f64 + j as f64)))
            .collect();
        let box_lines = TinLines { objects: 0, polylines: vec![vec![Vector3::new(20.0, 20.0, 0.0), Vector3::new(80.0, 20.0, 0.0), Vector3::new(80.0, 80.0, 0.0), Vector3::new(20.0, 80.0, 0.0), Vector3::new(20.0, 20.0, 0.0)]], mid_ordinate: 0.0, maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 };
        let definitions = vec![
            TinDefinition { operation: TinOperation::AddPoints(grid.clone()), id: [0; 16], texts: vec![], sources: vec![] },
            TinDefinition { operation: TinOperation::Boundary { boundary_type: TinBoundaryType::Hide, non_destructive: false, lines: box_lines }, id: [0; 16], texts: vec!["HIDE".into()], sources: vec![] },
        ];
        add_tin_surface_with(&mut doc, "S", &definitions, false, None).unwrap();

        let back = rt_data::rt_data_roundtrip(&doc);
        let data = rt_data::rt_data_entities(&back, "AECC_TIN_SURFACE").into_iter().next().unwrap().1;
        let tin = data.tin_surface().unwrap();
        // Documented rules: a triangle that uses a corner is hidden anyway,
        // and a destructive hide boundary hides the triangles whose every
        // vertex lies inside it.
        let inside = |p: &Vector3| (20.0..=80.0).contains(&p.x) && (20.0..=80.0).contains(&p.y);
        let want_hidden: Vec<[u32; 3]> = tin
            .triangles
            .iter()
            .filter(|t| {
                t.vertices.iter().any(|&v| tin.vertices[v as usize].flags & 0x8440 != 0)
                    || t.vertices.iter().all(|&v| inside(&tin.vertices[v as usize].position))
            })
            .map(|t| t.vertices)
            .collect();
        assert!(!want_hidden.is_empty(), "the box covers the central triangles");
        for t in &tin.triangles {
            assert_eq!(t.is_visible(), !want_hidden.contains(&t.vertices), "triangle {:?} visibility", t.vertices);
        }
    }

    #[test]
    fn an_added_boundary_updates_a_built_surface() {
        let mut doc = rt_data::rt_data_drawing();
        let (surface, group) = captured_surface(&mut doc);
        let box_handle = polyline(&mut doc, &[(50.0, 50.0), (250.0, 50.0), (250.0, 250.0), (50.0, 250.0)], true);
        add_tin_surface_boundary(&mut doc, surface, TinBoundaryType::Outer, false, &[box_handle], 1.0, "Boundary1").unwrap();

        let back = rt_data::rt_data_roundtrip(&doc);
        let (read_surface, defs, tin) = surface_of(&back);
        // the record keeps its handle; both operations read back in order,
        // the point group untouched (identifier aside, which is fresh anyway)
        assert_eq!(read_surface, surface);
        assert_eq!(defs.len(), 2);
        assert_eq!(defs[0].operation, TinOperation::PointGroup);
        assert_eq!(defs[0].texts, vec!["TINPTS".to_string()]);
        assert_eq!(defs[0].sources, vec![group.value()]);
        assert_eq!(defs[1].operation, TinOperation::Boundary { boundary_type: TinBoundaryType::Outer, non_destructive: false, lines: TinLines { objects: 1, polylines: vec![], mid_ordinate: 1.0, maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 } });
        assert_eq!(defs[1].texts, vec!["Boundary1".to_string()]);
        assert_eq!(defs[1].sources, vec![box_handle.value()]);
        // the rebuilt mesh: the stored database keeps every triangle and the
        // destructive outer boundary leaves the two in the boundary's middle
        // cell drawn (the capture's live counts: 4 points, 2 triangles)
        assert_eq!(tin.vertices.len(), 20);
        let visible: Vec<[Vector3; 3]> = tin.visible_triangles().collect();
        assert_eq!(visible.len(), 2);
        for tri in &visible {
            for p in tri {
                assert!((50.0..=250.0).contains(&p.x) && (50.0..=250.0).contains(&p.y), "triangle corner {p:?} outside the boundary");
            }
        }
    }
}
