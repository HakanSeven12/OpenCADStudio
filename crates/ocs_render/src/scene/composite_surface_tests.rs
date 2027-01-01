//! Composite surfaces in a drawing, at survey coordinates
//! (E 500 000 / N 6 000 000).

use super::*;
use document::types::Vector3;
use document::{DwgReader, DwgWriter};
use std::io::Cursor;

const E: f64 = 500_000.0;
const N: f64 = 6_000_000.0;

/// A drawing whose surfaces build with the OCS engine.
fn drawing() -> Document {
    ocs_model::entities::civil::use_surface_engine();
    Document::new()
}

/// A TIN surface over the local square `(x0, y0)`-`(x1, y1)` in 2 m cells
/// at `z(x, y)` (local x, y), the cells `hole(x, y)` (by their lower left
/// corner) left out.
fn surface(
    doc: &mut Document,
    name: &str,
    (x0, y0): (f64, f64),
    (x1, y1): (f64, f64),
    z: impl Fn(f64, f64) -> f64,
    hole: impl Fn(f64, f64) -> bool,
) -> Handle {
    let (nx, ny) = (((x1 - x0) / 2.0) as usize, ((y1 - y0) / 2.0) as usize);
    let at = |i: usize, j: usize| {
        let (x, y) = (x0 + 2.0 * i as f64, y0 + 2.0 * j as f64);
        Vector3::new(E + x, N + y, z(x, y))
    };
    let vertices: Vec<Vector3> = (0..=ny)
        .flat_map(|j| (0..=nx).map(move |i| (i, j)))
        .map(|(i, j)| at(i, j))
        .collect();
    let id = |i: usize, j: usize| j * (nx + 1) + i;
    let mut triangles = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            if hole(x0 + 2.0 * i as f64, y0 + 2.0 * j as f64) {
                continue;
            }
            triangles.push([id(i, j), id(i + 1, j), id(i + 1, j + 1)]);
            triangles.push([id(i, j), id(i + 1, j + 1), id(i, j + 1)]);
        }
    }
    let hidden = vec![false; triangles.len()];
    c3d::add_tin_surface_from_triangles(doc, name, &vertices, &triangles, &hidden, None).unwrap()
}

fn level(z: f64) -> impl Fn(f64, f64) -> f64 {
    move |_, _| z
}

fn no_hole(_: f64, _: f64) -> bool {
    false
}

/// The drawn triangles of the surface `h`.
fn drawn(doc: &Document, h: Handle) -> Vec<[Vector3; 3]> {
    tin_record(doc, h)
        .and_then(|a| a.tin_surface())
        .map(|t| t.visible_triangles().collect())
        .unwrap_or_default()
}

/// The surface's elevation at local `(x, y)`; `None` off it.
fn at(doc: &Document, h: Handle, x: f64, y: f64) -> Option<f64> {
    let (x, y) = (E + x, N + y);
    drawn(doc, h).iter().find_map(|[a, b, c]| {
        let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
        let l1 = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / d;
        let l2 = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / d;
        let l3 = 1.0 - l1 - l2;
        (l1 >= -1e-9 && l2 >= -1e-9 && l3 >= -1e-9).then_some(l1 * a.z + l2 * b.z + l3 * c.z)
    })
}

fn near(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-6)
}

fn props(name: &str) -> CompositeProperties {
    CompositeProperties {
        name: name.into(),
        description: "As-built today".into(),
        layer: "0".into(),
        color: Some(Color::Index(3)),
    }
}

fn round_trip(doc: &Document) -> Document {
    DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(doc).unwrap()))
        .read()
        .unwrap()
}

/// Puts a copy of surface `from` in place of surface `to` (an edit of
/// `to`), as the drawing would hold an edited surface.
fn replace(doc: &mut Document, from: Handle, to: Handle) {
    let mut edited = doc.get_entity(from).unwrap().clone();
    doc.remove_entity(from);
    edited.common_mut().handle = to;
    *doc.get_entity_mut(to).unwrap() = edited;
}

/// Ground over 0..20, and a higher pickup over 6..14 with a hole at
/// 8..10 x 8..10. Pasted in order, the later one wins where it has
/// triangles; in its hole the ground shows. The other order: the ground
/// covers the pickup everywhere.
#[test]
fn paste_in_order_the_later_surface_wins() {
    let mut doc = drawing();
    let ground = surface(
        &mut doc,
        "Ground",
        (0.0, 0.0),
        (20.0, 20.0),
        level(10.0),
        no_hole,
    );
    let pickup = surface(
        &mut doc,
        "Pickup",
        (6.0, 6.0),
        (14.0, 14.0),
        level(11.0),
        |x, y| x == 8.0 && y == 8.0,
    );
    let new = create(
        &mut doc,
        &props("New on top"),
        Method::PasteInOrder,
        &[ground, pickup],
    )
    .unwrap();
    let old = create(
        &mut doc,
        &props("Old on top"),
        Method::PasteInOrder,
        &[pickup, ground],
    )
    .unwrap();
    assert!(near(at(&doc, new, 12.0, 12.0), 11.0));
    assert!(
        near(at(&doc, new, 9.0, 9.0), 10.0),
        "the ground shows in the pickup's hole"
    );
    assert!(near(at(&doc, new, 2.0, 2.0), 10.0));
    assert!(near(at(&doc, old, 12.0, 12.0), 10.0));
    assert_eq!(
        composite_of(&doc, new),
        Some(Composite {
            method: Method::PasteInOrder,
            sources: vec![ground, pickup],
            off: vec![]
        })
    );
    assert!(
        doc.get_entity(new).is_some_and(|e| link_of(e).is_none()),
        "a paste composite keeps no XDATA"
    );
}

/// Paste in order is the drawing format's own composite: paste
/// definitions (named as the sources) with the automatic rebuild, as
/// `add_tin_surface_composite` writes them; they, the name, the
/// description, the colour and the triangles come back from a DWG.
#[test]
fn paste_definitions_round_trip_through_dwg() {
    let mut doc = drawing();
    let ground = surface(
        &mut doc,
        "Ground",
        (0.0, 0.0),
        (20.0, 20.0),
        level(10.0),
        no_hole,
    );
    let pickup = surface(
        &mut doc,
        "Pickup",
        (6.0, 6.0),
        (14.0, 14.0),
        level(11.0),
        no_hole,
    );
    let h = create(
        &mut doc,
        &props("SURVEY"),
        Method::PasteInOrder,
        &[ground, pickup],
    )
    .unwrap();
    let reference =
        c3d::add_tin_surface_composite(&mut doc, "Reference", &[ground, pickup], None).unwrap();
    let definitions =
        |doc: &Document, h: Handle| tin_record(doc, h).unwrap().tin_definitions().unwrap();
    let (ours, auto) = definitions(&doc, h);
    assert!(auto);
    let shape = |d: &[c3d::TinDefinition]| {
        d.iter()
            .map(|d| (d.operation.clone(), d.sources.clone(), d.texts.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(shape(&ours), shape(&definitions(&doc, reference).0));
    let before = drawn(&doc, h).len();
    let read = round_trip(&doc);
    let (theirs, auto) = definitions(&read, h);
    assert!(auto);
    assert_eq!(shape(&theirs), shape(&ours));
    assert_eq!(
        shape(&theirs),
        vec![
            (
                c3d::TinOperation::PasteSurface,
                vec![ground.value()],
                vec!["Ground".to_string()]
            ),
            (
                c3d::TinOperation::PasteSurface,
                vec![pickup.value()],
                vec!["Pickup".to_string()]
            )
        ]
    );
    let p = properties_of(&read, h).unwrap();
    assert_eq!(
        (p.name.as_str(), p.description.as_str()),
        ("SURVEY", "As-built today")
    );
    assert_eq!(read.get_entity(h).unwrap().common().color, Color::Index(3));
    assert_eq!(drawn(&read, h).len(), before);
    assert!(near(at(&read, h, 12.0, 12.0), 11.0) && near(at(&read, h, 2.0, 2.0), 10.0));
    assert_eq!(
        composite_of(&read, h),
        Some(Composite {
            method: Method::PasteInOrder,
            sources: vec![ground, pickup],
            off: vec![]
        })
    );
}

/// Three surfaces, each the lowest in a different place: two crossing
/// slopes and a dig. The lowest is at or below every source everywhere,
/// the highest at or above; the result is a plain TIN surface that keeps
/// its method and sources in XDATA, and both come back from a DWG.
#[test]
fn lowest_and_highest_keep_their_link_through_dwg() {
    let mut doc = drawing();
    let a = surface(
        &mut doc,
        "Design",
        (0.0, 0.0),
        (20.0, 20.0),
        |x, _| 10.0 + 0.1 * x,
        no_hole,
    );
    let b = surface(
        &mut doc,
        "Ground",
        (0.0, 0.0),
        (20.0, 20.0),
        |x, _| 12.0 - 0.1 * x,
        no_hole,
    );
    let c = surface(
        &mut doc,
        "Dig",
        (4.0, 4.0),
        (12.0, 16.0),
        |x, y| 10.2 + 0.02 * ((x - 8.0).powi(2) + (y - 10.0).powi(2)),
        no_hole,
    );
    let low = create(&mut doc, &props("Lowest"), Method::Lowest, &[a, b, c]).unwrap();
    let high = create(&mut doc, &props("Highest"), Method::Highest, &[c, b, a]).unwrap();
    let sources = [a, b, c];
    let mut winners = [false; 3];
    for i in 0..=40 {
        for j in 0..=40 {
            let (x, y) = (i as f64 * 0.5, j as f64 * 0.5);
            let zs: Vec<(usize, f64)> = sources
                .iter()
                .enumerate()
                .filter_map(|(k, s)| at(&doc, *s, x, y).map(|z| (k, z)))
                .collect();
            let lowest = zs.iter().map(|z| z.1).fold(f64::INFINITY, f64::min);
            let highest = zs.iter().map(|z| z.1).fold(f64::NEG_INFINITY, f64::max);
            assert!(near(at(&doc, low, x, y), lowest), "lowest at ({x}, {y})");
            assert!(near(at(&doc, high, x, y), highest), "highest at ({x}, {y})");
            if let Some((k, _)) = zs.iter().find(|z| (z.1 - lowest).abs() < 1e-9) {
                winners[*k] = true;
            }
        }
    }
    assert_eq!(winners, [true; 3], "each source is the lowest somewhere");
    // No source vertex below the lowest or above the highest.
    for s in sources {
        for p in drawn(&doc, s).iter().flatten() {
            assert!(at(&doc, low, p.x - E, p.y - N).unwrap() <= p.z + 1e-6);
            assert!(at(&doc, high, p.x - E, p.y - N).unwrap() >= p.z - 1e-6);
        }
    }
    assert_eq!(
        composite_of(&doc, low),
        Some(Composite {
            method: Method::Lowest,
            sources: vec![a, b, c],
            off: vec![]
        })
    );
    let read = round_trip(&doc);
    assert_eq!(
        composite_of(&read, low),
        Some(Composite {
            method: Method::Lowest,
            sources: vec![a, b, c],
            off: vec![]
        })
    );
    assert_eq!(
        composite_of(&read, high),
        Some(Composite {
            method: Method::Highest,
            sources: vec![c, b, a],
            off: vec![]
        })
    );
    assert_eq!(drawn(&read, low).len(), drawn(&doc, low).len());
    assert!(near(at(&read, low, 8.0, 10.0), 10.2) && near(at(&read, high, 0.0, 0.0), 12.0));
    let p = properties_of(&read, low).unwrap();
    assert_eq!(
        (p.name.as_str(), p.description.as_str()),
        ("Lowest", "As-built today")
    );
    // Only the drawing's own records: no paste or other definition on it.
    assert!(tin_record(&read, low)
        .unwrap()
        .tin_definitions()
        .is_none_or(|(d, auto)| !auto
            && d.iter()
                .all(|d| d.operation != c3d::TinOperation::PasteSurface)));
}

/// A source edited: the lowest is made again in place, the same handle,
/// name, description, layer, colour and link.
#[test]
fn a_lowest_is_rebuilt_in_place() {
    let mut doc = drawing();
    let ground = surface(
        &mut doc,
        "Ground",
        (0.0, 0.0),
        (20.0, 20.0),
        level(10.0),
        no_hole,
    );
    let dig = surface(
        &mut doc,
        "Dig",
        (4.0, 4.0),
        (12.0, 12.0),
        level(9.0),
        no_hole,
    );
    let low = create(
        &mut doc,
        &props("Bottom of dig"),
        Method::Lowest,
        &[ground, dig],
    )
    .unwrap();
    assert!(near(at(&doc, low, 8.0, 8.0), 9.0));
    let deeper = surface(
        &mut doc,
        "Deeper",
        (4.0, 4.0),
        (12.0, 12.0),
        level(8.5),
        no_hole,
    );
    replace(&mut doc, deeper, dig);
    let order = rebuild_order(&doc, &[dig], &[]);
    assert_eq!(
        order,
        vec![(
            low,
            Composite {
                method: Method::Lowest,
                sources: vec![ground, dig],
                off: vec![],
            }
        )]
    );
    update(&mut doc, low, Method::Lowest, &[ground, dig]).unwrap();
    assert!(near(at(&doc, low, 8.0, 8.0), 8.5));
    assert!(near(at(&doc, low, 16.0, 16.0), 10.0));
    let p = properties_of(&doc, low).unwrap();
    assert_eq!(
        (p.name.as_str(), p.description.as_str(), p.layer.as_deref()),
        ("Bottom of dig", "As-built today", Some("0"))
    );
    assert_eq!(doc.get_entity(low).unwrap().common().color, Color::Index(3));
    assert_eq!(composite_of(&doc, low).unwrap().sources, vec![ground, dig]);
    // The method changed to paste in order and back.
    update(&mut doc, low, Method::PasteInOrder, &[dig, ground]).unwrap();
    assert!(
        near(at(&doc, low, 8.0, 8.0), 10.0),
        "the ground pasted last covers the dig"
    );
    assert_eq!(
        composite_of(&doc, low).unwrap().method,
        Method::PasteInOrder
    );
    update(&mut doc, low, Method::Highest, &[dig, ground]).unwrap();
    assert!(near(at(&doc, low, 8.0, 8.0), 10.0));
    assert_eq!(composite_of(&doc, low).unwrap().method, Method::Highest);
    assert_eq!(properties_of(&doc, low).unwrap().name, "Bottom of dig");
}

/// A lowest used as a source of a paste composite: an edit of the dig
/// rebuilds the lowest first, then the paste composite. A deleted source
/// is dropped from the list.
#[test]
fn nested_composites_rebuild_in_order_and_drop_a_deleted_source() {
    let mut doc = drawing();
    let ground = surface(
        &mut doc,
        "Ground",
        (0.0, 0.0),
        (20.0, 20.0),
        level(10.0),
        no_hole,
    );
    let design = surface(
        &mut doc,
        "Design",
        (2.0, 2.0),
        (18.0, 18.0),
        level(9.5),
        no_hole,
    );
    let dig = surface(
        &mut doc,
        "Dig",
        (4.0, 4.0),
        (12.0, 12.0),
        level(9.0),
        no_hole,
    );
    let low = create(&mut doc, &props("Low"), Method::Lowest, &[design, dig]).unwrap();
    let top = create(
        &mut doc,
        &props("Top"),
        Method::PasteInOrder,
        &[ground, low],
    )
    .unwrap();
    assert!(near(at(&doc, top, 8.0, 8.0), 9.0) && near(at(&doc, top, 1.0, 1.0), 10.0));
    let order: Vec<Handle> = rebuild_order(&doc, &[dig], &[])
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    assert_eq!(order, vec![low, top]);
    // The dig deleted: the lowest is made of the design alone.
    doc.remove_entity(dig);
    let order = rebuild_order(&doc, &[], &[dig]);
    assert_eq!(
        order[0],
        (
            low,
            Composite {
                method: Method::Lowest,
                sources: vec![design],
                off: vec![],
            }
        )
    );
    for (h, c) in order {
        update(&mut doc, h, c.method, &c.sources).unwrap();
    }
    assert!(near(at(&doc, top, 8.0, 8.0), 9.5));
}

/// A composite cannot be made from itself, directly or through another;
/// no sources, a source twice, or one that is not a surface: refused.
#[test]
fn loops_and_bad_sources_are_refused() {
    let mut doc = drawing();
    let ground = surface(
        &mut doc,
        "Ground",
        (0.0, 0.0),
        (20.0, 20.0),
        level(10.0),
        no_hole,
    );
    let dig = surface(
        &mut doc,
        "Dig",
        (4.0, 4.0),
        (12.0, 12.0),
        level(9.0),
        no_hole,
    );
    let inner = create(&mut doc, &props("Inner"), Method::Lowest, &[ground, dig]).unwrap();
    let outer = create(
        &mut doc,
        &props("Outer"),
        Method::PasteInOrder,
        &[inner, ground],
    )
    .unwrap();
    assert!(
        update(&mut doc, inner, Method::Lowest, &[ground, outer]).is_err(),
        "a loop through another composite"
    );
    assert!(
        update(&mut doc, inner, Method::Lowest, &[inner]).is_err(),
        "itself"
    );
    assert!(update(&mut doc, outer, Method::PasteInOrder, &[outer, ground]).is_err());
    assert_eq!(
        composite_of(&doc, inner).unwrap().sources,
        vec![ground, dig],
        "a refused change leaves it as it was"
    );
    let count = doc.entities().count();
    assert!(create(&mut doc, &props("C"), Method::Lowest, &[]).is_err());
    assert!(create(
        &mut doc,
        &props("C"),
        Method::PasteInOrder,
        &[ground, ground]
    )
    .is_err());
    let line = doc
        .add_entity(EntityType::Line(document::entities::Line::from_points(
            Vector3::new(E, N, 0.0),
            Vector3::new(E + 1.0, N, 0.0),
        )))
        .unwrap();
    assert!(create(&mut doc, &props("C"), Method::Highest, &[ground, line]).is_err());
    assert!(
        update(&mut doc, ground, Method::Lowest, &[dig]).is_err(),
        "a plain surface is no composite"
    );
    assert_eq!(
        doc.entities().count(),
        count + 1,
        "nothing added by a refusal"
    );
    assert_eq!(Method::from_keyword("lowest"), Some(Method::Lowest));
    assert_eq!(Method::from_keyword("Paste"), Some(Method::PasteInOrder));
    assert_eq!(Method::from_keyword("middle"), None);
}

/// Puts a surface with no triangles in place of `h`'s.
fn empty(scene: &mut crate::scene::Scene, h: Handle) {
    let doc = &mut scene.session.document;
    let props = properties_of(doc, h).unwrap();
    let none = c3d::add_tin_surface_with_properties(doc, &props, &[], true).unwrap();
    replace(doc, none, h);
}

/// Without a description the surface is written once; it reads back the
/// same, and a rebuild keeps its name and empty description.
#[test]
fn a_lowest_without_a_description_reads_back() {
    let mut doc = drawing();
    let ground = surface(&mut doc, "Ground", (0.0, 0.0), (20.0, 20.0), level(10.0), no_hole);
    let dig = surface(&mut doc, "Dig", (4.0, 4.0), (12.0, 12.0), level(9.0), no_hole);
    let plain = CompositeProperties {
        description: String::new(),
        ..props("Bottom")
    };
    let low = create(&mut doc, &plain, Method::Lowest, &[ground, dig]).unwrap();
    for _ in 0..2 {
        let read = round_trip(&doc);
        assert!(near(at(&read, low, 8.0, 8.0), 9.0) && near(at(&read, low, 1.0, 1.0), 10.0));
        assert_eq!(drawn(&read, low), drawn(&doc, low));
        let kept = properties_of(&read, low).unwrap();
        assert_eq!((kept.name.as_str(), kept.description.as_str()), ("Bottom", ""));
        assert_eq!(composite_of(&read, low).unwrap().sources, vec![ground, dig]);
        update(&mut doc, low, Method::Lowest, &[ground, dig]).unwrap();
    }
}

/// The failures told of the composite "Bottom"; one of any other at most.
fn told(scene: &mut crate::scene::Scene) -> Vec<FailedRebuild> {
    let (bottom, others): (Vec<_>, Vec<_>) =
        std::mem::take(&mut scene.composite_rebuilds.notices)
            .into_iter()
            .partition(|n| n.name == "Bottom");
    assert!(others.len() <= 1, "{others:?}");
    bottom
}

/// Every method: a source left without triangles, or all of them deleted,
/// gives one message with the composite's name and leaves it as it was.
#[test]
fn a_failed_rebuild_is_told_of_once_and_changes_nothing() {
    use crate::scene::ChangeKind::{Modified, Removed};
    for method in Method::ALL {
        let mut scene = crate::scene::Scene::new();
        ocs_model::entities::civil::use_surface_engine();
        let doc = &mut scene.session.document;
        let ground = surface(doc, "Ground", (0.0, 0.0), (20.0, 20.0), level(10.0), no_hole);
        let dig = surface(doc, "Dig", (4.0, 4.0), (12.0, 12.0), level(9.0), no_hole);
        let made = create(doc, &props("Bottom"), method, &[ground, dig]).unwrap();
        let outer = create(doc, &props("Outer"), Method::PasteInOrder, &[made]).unwrap();
        let before = drawn(doc, made);
        let good = doc.get_entity(dig).unwrap().clone();
        assert_eq!(scene.composite_standing(made), Some(Standing::NotChecked));
        scene.bump_entities(&[(dig, Modified)]);
        assert_eq!(scene.composite_standing(made), Some(Standing::UpToDate));

        empty(&mut scene, dig);
        for _ in 0..2 {
            scene.bump_entities(&[(dig, Modified)]);
        }
        let notices = told(&mut scene);
        assert_eq!(notices.len(), 1, "{method:?}: {notices:?}");
        assert_eq!(notices[0].name, "Bottom");
        assert!(!notices[0].reason.is_empty());
        assert_eq!(drawn(&scene.session.document, made), before);
        assert_eq!(
            scene.composite_standing(made),
            Some(Standing::Failed(notices[0].reason.clone()))
        );
        // A paste composite is pasted from the sources' own sources, so the
        // outer one fails too when the inner is one.
        assert!(matches!(
            scene.composite_standing(outer),
            Some(Standing::Failed(_) | Standing::SourceOutOfDate(_))
        ));
        assert_eq!(scene.composite_standing(ground), None);

        // The dig put right again: up to date, and the next failure is new.
        *scene.session.document.get_entity_mut(dig).unwrap() = good;
        scene.bump_entities(&[(dig, Modified)]);
        assert!(scene.composite_rebuilds.notices.is_empty());
        assert_eq!(scene.composite_standing(made), Some(Standing::UpToDate));
        assert_eq!(scene.composite_standing(outer), Some(Standing::UpToDate));

        // Every source deleted.
        scene.session.document.remove_entity(ground);
        scene.session.document.remove_entity(dig);
        scene.bump_entities(&[(ground, Removed), (dig, Removed)]);
        let notices = told(&mut scene);
        assert_eq!(notices.len(), 1, "{method:?}: {notices:?}");
        assert_eq!(notices[0].reason, "every source surface was deleted");
        assert_eq!(drawn(&scene.session.document, made), before);
        // Saved and opened again, the drawing itself still shows it.
        let mut opened = crate::scene::Scene::new();
        opened.session.document = round_trip(&scene.session.document);
        assert_eq!(
            opened.composite_standing(made),
            Some(Standing::SourceDeleted)
        );
    }
}

/// A composite that is worked out again keeps its elevation colors,
/// measured on its new triangles.
#[test]
fn elevation_colors_follow_an_updated_composite() {
    use ocs_model::entities::civil::{elevation_ranges, set_elevation_ranges};
    for method in Method::ALL {
        let mut doc = drawing();
        let a = surface(&mut doc, "A", (0.0, 0.0), (20.0, 10.0), level(2.5), no_hole);
        let b = surface(&mut doc, "B", (40.0, 0.0), (50.0, 10.0), level(2.5), no_hole);
        let h = create(&mut doc, &props("C"), method, &[a]).unwrap();
        let ranges = [(Color::Index(1), 2.0, 3.0), (Color::Index(5), 3.0, 4.0)];
        set_elevation_ranges(&mut doc, h, &ranges).unwrap();
        update(&mut doc, h, method, &[a, b]).unwrap();
        assert_eq!(elevation_ranges(&doc, h), ranges, "{method:?}");
        let got = tin_record(&doc, h).unwrap().tin_elevation_ranges().unwrap();
        assert!((got[0].area_2d - 300.0).abs() < 1e-6 && got[1].area_2d == 0.0, "{method:?}: {got:?}");
    }
}

/// Switches `off` off in the composite `h`, the rest of its list on.
fn switch(doc: &mut Document, h: Handle, off: &[Handle]) -> Result<(), String> {
    let c = composite_of(doc, h).unwrap();
    update_switched(doc, h, c.method, &c.sources, off)
}

/// A lowest with the dig switched off is the ground alone; the dig keeps
/// its place in the list, through DWG, and comes back when switched on.
/// The last source on cannot be switched off.
#[test]
fn a_source_switched_off_keeps_its_place() {
    let mut doc = drawing();
    let ground = surface(&mut doc, "Ground", (0.0, 0.0), (20.0, 20.0), level(10.0), no_hole);
    let dig = surface(&mut doc, "Dig", (4.0, 4.0), (12.0, 12.0), level(9.0), no_hole);
    let low = create(&mut doc, &props("Bottom"), Method::Lowest, &[ground, dig]).unwrap();
    assert!(near(at(&doc, low, 8.0, 8.0), 9.0));
    switch(&mut doc, low, &[dig]).unwrap();
    assert!(near(at(&doc, low, 8.0, 8.0), 10.0), "the dig is off");
    let read = round_trip(&doc);
    for d in [&doc, &read] {
        let c = composite_of(d, low).unwrap();
        assert_eq!((c.sources, c.off), (vec![ground, dig], vec![dig]));
    }
    assert!(switch(&mut doc, low, &[ground, dig]).is_err(), "one source stays on");
    assert!(near(at(&doc, low, 8.0, 8.0), 10.0), "a refusal changes nothing");
    switch(&mut doc, low, &[]).unwrap();
    assert!(near(at(&doc, low, 8.0, 8.0), 9.0), "the dig is on again");
    assert_eq!(composite_of(&doc, low).unwrap().off, Vec::<Handle>::new());
}

/// Pasted in order, a switched-off source is left out of the paste
/// definitions, so another application reads the surface it holds; the
/// full list is kept beside them. When the definitions are changed
/// elsewhere, they win and the switched-off source is forgotten.
#[test]
fn a_paste_composite_keeps_only_the_sources_on_in_its_definitions() {
    let mut doc = drawing();
    let ground = surface(&mut doc, "Ground", (0.0, 0.0), (20.0, 20.0), level(10.0), no_hole);
    let old = surface(&mut doc, "Old", (2.0, 2.0), (18.0, 18.0), level(10.5), no_hole);
    let pickup = surface(&mut doc, "Pickup", (6.0, 6.0), (14.0, 14.0), level(11.0), no_hole);
    let top = create(&mut doc, &props("Top"), Method::PasteInOrder, &[ground, old, pickup]).unwrap();
    switch(&mut doc, top, &[old]).unwrap();
    assert!(near(at(&doc, top, 4.0, 4.0), 10.0) && near(at(&doc, top, 8.0, 8.0), 11.0));
    let pasted = |d: &Document| -> Vec<u64> {
        let (defs, auto) = tin_record(d, top).unwrap().tin_definitions().unwrap();
        assert!(auto);
        defs.iter().map(|d| d.sources[0]).collect()
    };
    let read = round_trip(&doc);
    for d in [&doc, &read] {
        assert_eq!(pasted(d), vec![ground.value(), pickup.value()]);
        let c = composite_of(d, top).unwrap();
        assert_eq!((c.method, c.sources, c.off), (Method::PasteInOrder, vec![ground, old, pickup], vec![old]));
    }
    // Switched on again: back in the definitions, in its place.
    switch(&mut doc, top, &[]).unwrap();
    assert_eq!(pasted(&doc), vec![ground.value(), old.value(), pickup.value()]);
    assert!(near(at(&doc, top, 4.0, 4.0), 10.5));
    // Off again, then the definitions changed by another application.
    switch(&mut doc, top, &[old]).unwrap();
    let defs = paste_definitions(&doc, &[pickup, ground]).unwrap();
    c3d::set_tin_surface_definitions(&mut doc, top, &defs, true).unwrap();
    let c = composite_of(&doc, top).unwrap();
    assert_eq!((c.sources, c.off), (vec![pickup, ground], vec![]));
}

/// A switched-off source changed or deleted rebuilds nothing; the others
/// still do.
#[test]
fn a_source_switched_off_does_not_rebuild_the_composite() {
    let mut doc = drawing();
    let ground = surface(&mut doc, "Ground", (0.0, 0.0), (20.0, 20.0), level(10.0), no_hole);
    let dig = surface(&mut doc, "Dig", (4.0, 4.0), (12.0, 12.0), level(9.0), no_hole);
    let low = create(&mut doc, &props("Bottom"), Method::Lowest, &[ground, dig]).unwrap();
    switch(&mut doc, low, &[dig]).unwrap();
    assert!(rebuild_order(&doc, &[dig], &[]).is_empty());
    assert_eq!(rebuild_order(&doc, &[ground], &[]).len(), 1);
    doc.remove_entity(dig);
    assert!(rebuild_order(&doc, &[], &[dig]).is_empty());
}
