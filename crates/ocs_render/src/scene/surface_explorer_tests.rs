//! The Surface Explorer's list, at survey coordinates (E 500 000 /
//! N 6 900 000).

use super::*;
use crate::scene::composite_surface::{create, update_switched, CompositeProperties};
use document::classes::aec::civil as c3d;
use document::types::Vector3;

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

fn scene() -> crate::scene::Scene {
    ocs_model::entities::civil::use_surface_engine();
    crate::scene::Scene::new()
}

/// A level TIN surface over the local square `(x0, y0)`-`(x1, y1)` in 2 m
/// cells.
fn surface(doc: &mut Document, name: &str, (x0, y0): (f64, f64), (x1, y1): (f64, f64), z: f64) -> Handle {
    let (nx, ny) = (((x1 - x0) / 2.0) as usize, ((y1 - y0) / 2.0) as usize);
    let vertices: Vec<Vector3> = (0..=ny)
        .flat_map(|j| (0..=nx).map(move |i| Vector3::new(E + x0 + 2.0 * i as f64, N + y0 + 2.0 * j as f64, z)))
        .collect();
    let id = |i: usize, j: usize| j * (nx + 1) + i;
    let mut triangles = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            triangles.push([id(i, j), id(i + 1, j), id(i + 1, j + 1)]);
            triangles.push([id(i, j), id(i + 1, j + 1), id(i, j + 1)]);
        }
    }
    let hidden = vec![false; triangles.len()];
    c3d::add_tin_surface_from_triangles(doc, name, &vertices, &triangles, &hidden, None).unwrap()
}

fn props(name: &str) -> CompositeProperties {
    CompositeProperties {
        name: name.into(),
        layer: "0".into(),
        ..CompositeProperties::default()
    }
}

/// Each row as `depth name` with ` (off)` for a switched-off source.
fn outline(rows: &[Row]) -> Vec<String> {
    rows.iter()
        .map(|r| format!("{}{}{}", "  ".repeat(r.depth), if r.kind.is_none() { "(deleted)" } else { &r.name }, if r.off { " (off)" } else { "" }))
        .collect()
}

/// Plain surfaces, a lowest nested in a paste composite, and a difference
/// with its base and comparison: every surface at the top by name, each
/// composite's sources under it in order.
#[test]
fn every_surface_is_listed_with_what_it_is_made_of() {
    let mut scene = scene();
    let doc = &mut scene.session.document;
    let ground = surface(doc, "Ground", (0.0, 0.0), (20.0, 20.0), 10.0);
    let design = surface(doc, "Design", (2.0, 2.0), (18.0, 18.0), 9.5);
    let dig = surface(doc, "Dig", (4.0, 4.0), (12.0, 12.0), 9.0);
    let low = create(doc, &props("Low"), Method::Lowest, &[design, dig]).unwrap();
    let top = create(doc, &props("Top"), Method::PasteInOrder, &[ground, low]).unwrap();
    let props = c3d::SurfaceProperties { name: "Cut fill".into(), description: String::new(), style: None, layer: None };
    let diff = c3d::add_tin_volume_surface(doc, &props, ground, top, (1.0, 1.0)).unwrap();
    let rows = scene.surface_tree(&mut FactsCache::default());
    assert_eq!(
        outline(&rows),
        [
            "Cut fill", "  Ground", "  Top", "    Ground", "    Low", "      Design", "      Dig",
            "Design", "Dig", "Ground", "Low", "  Design", "  Dig",
            "Top", "  Ground", "  Low", "    Design", "    Dig",
        ]
    );
    let row = |name: &str, depth: usize| rows.iter().find(|r| r.name == name && r.depth == depth).unwrap();
    assert_eq!(row("Cut fill", 0).kind, Some(Kind::Volume));
    assert_eq!((row("Ground", 1).role, row("Top", 1).role), (Role::Base, Role::Comparison));
    assert_eq!(row("Top", 0).kind, Some(Kind::Composite(Method::PasteInOrder)));
    assert_eq!(row("Low", 1).kind, Some(Kind::Composite(Method::Lowest)));
    assert_eq!((row("Low", 1).role, row("Low", 1).parent), (Role::Source(1), Some(top)));
    assert_eq!(row("Dig", 0).kind, Some(Kind::Tin));
    assert_eq!(row("Dig", 0).standing, None);
    assert!(row("Top", 0).standing.is_some());
    let _ = diff;
}

/// The numbers: a 20 m square of 2 m cells at 10 m.
#[test]
fn each_surface_has_its_numbers() {
    let mut scene = scene();
    let doc = &mut scene.session.document;
    let ground = surface(doc, "Ground", (0.0, 0.0), (20.0, 20.0), 10.0);
    let dig = surface(doc, "Dig", (4.0, 4.0), (12.0, 12.0), 9.0);
    let low = create(doc, &props("Low"), Method::Lowest, &[ground, dig]).unwrap();
    let rows = scene.surface_tree(&mut FactsCache::default());
    let facts = |h: Handle| rows.iter().find(|r| r.handle == h).unwrap().facts.unwrap();
    let g = facts(ground);
    assert_eq!(g.triangles, 200);
    assert!((g.area - 400.0).abs() < 1e-6 && g.lowest == 10.0 && g.highest == 10.0);
    let l = facts(low);
    assert!((l.area - 400.0).abs() < 1e-3, "{l:?}");
    assert!((l.lowest - 9.0).abs() < 1e-9 && (l.highest - 10.0).abs() < 1e-9);
}

/// A switched-off source is listed, marked; a deleted one is marked
/// deleted until the composite is made again; a deleted source that was
/// switched off is gone from the list.
#[test]
fn switched_off_and_deleted_sources_are_marked() {
    let mut scene = scene();
    let doc = &mut scene.session.document;
    let ground = surface(doc, "Ground", (0.0, 0.0), (20.0, 20.0), 10.0);
    let old = surface(doc, "Old", (2.0, 2.0), (18.0, 18.0), 10.5);
    let pickup = surface(doc, "Pickup", (6.0, 6.0), (14.0, 14.0), 11.0);
    let top = create(doc, &props("Top"), Method::PasteInOrder, &[ground, old, pickup]).unwrap();
    update_switched(doc, top, Method::PasteInOrder, &[ground, old, pickup], &[old]).unwrap();
    let mut cache = FactsCache::default();
    let under = |scene: &crate::scene::Scene, cache: &mut FactsCache| {
        let rows = scene.surface_tree(cache);
        outline(&rows[rows.iter().position(|r| r.name == "Top").unwrap()..])
    };
    assert_eq!(under(&scene, &mut cache), ["Top", "  Ground", "  Old (off)", "  Pickup"]);
    scene.session.document.remove_entity(pickup);
    assert_eq!(under(&scene, &mut cache), ["Top", "  Ground", "  Old (off)", "  (deleted)"]);
    scene.session.document.remove_entity(old);
    assert_eq!(under(&scene, &mut cache), ["Top", "  Ground", "  (deleted)"]);
}

/// A hundred surfaces list at once; listed again with nothing changed,
/// no surface's numbers are worked out again, and with one changed only
/// that one.
#[test]
fn a_hundred_surfaces_list_and_are_worked_out_once() {
    let mut scene = scene();
    let doc = &mut scene.session.document;
    let all: Vec<Handle> = (0..100)
        .map(|k| surface(doc, &format!("Survey {k:03}"), (0.0, 0.0), (8.0, 8.0), k as f64))
        .collect();
    let mut cache = FactsCache::default();
    let started = std::time::Instant::now();
    let rows = scene.surface_tree(&mut cache);
    assert_eq!(rows.len(), 100);
    assert_eq!(rows[0].name, "Survey 000");
    assert_eq!(rows[99].facts.unwrap().highest, 99.0);
    assert_eq!(cache.worked_out, 100);
    assert!(started.elapsed().as_secs_f64() < 5.0);
    scene.surface_tree(&mut cache);
    assert_eq!(cache.worked_out, 100);
    let doc = &mut scene.session.document;
    let higher = surface(doc, "Survey 007", (0.0, 0.0), (8.0, 8.0), 70.0);
    let mut edited = doc.get_entity(higher).unwrap().clone();
    doc.remove_entity(higher);
    edited.common_mut().handle = all[7];
    *doc.get_entity_mut(all[7]).unwrap() = edited;
    let rows = scene.surface_tree(&mut cache);
    assert_eq!(cache.worked_out, 101);
    assert_eq!(rows[7].facts.unwrap().highest, 70.0);
}
