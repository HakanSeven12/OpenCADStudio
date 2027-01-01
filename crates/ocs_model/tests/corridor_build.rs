//! Rebuilds the corridors of real drawings and compares them with what the
//! host application built and stored in the same records. The drawings are
//! not in the repository: `OCS_CIVIL_CORRIDOR_DIR` names a folder of them.

use document::classes::ToolsetEntity;
use document::classes::aec::civil::CorridorSection;
use document::entities::ExtendedEntityData;
use document::{Document, EntityType};
use ocs_corridor::Subassembly;
use ocs_model::entities::civil::{engine_tin, engine_tin_of};
use ocs_model::entities::corridor::{rebuild, rebuild_drawn, Rebuilds, surface, surfaces as surface_handles, Note, Outcome, Rebuilt};

/// The application's stations are stored to about this.
const STATION: f64 = 2e-3;
/// Between a rebuilt place in the drawing and the stored one: the length of
/// an alignment is solved to about a millimetre.
const PLACE: f64 = 2e-3;
const SHAPE: f64 = 1e-6;

fn same(ours: &Subassembly, theirs: &CorridorSection, within: f64) -> bool {
    theirs.subassemblies.iter().any(|t| {
        t.subassembly == ours.key
            && t.points.len() == ours.shape.points.len()
            && t.points.iter().zip(&ours.shape.points).all(|(t, o)| {
                (t.offset - o.offset).abs() < within && (t.elevation - o.elevation).abs() < within
            })
            && t.links.len() == ours.shape.links.len()
            && t.links
                .iter()
                .zip(&ours.shape.links)
                .all(|(t, o)| t.points.iter().copied().eq(o.members.iter().copied()))
    })
}

/// The worst distance, in plan and in elevation, between the vertices of the
/// stored feature lines and the stored section points placed by the rebuilt
/// baseline.
fn placing(
    data: &ToolsetEntity,
    stored: &[CorridorSection],
    built: &Rebuilt,
) -> (usize, f64, f64) {
    let (mut count, mut plan, mut height) = (0, 0f64, 0f64);
    for (b, groups) in data.corridor_baselines().iter().enumerate() {
        let line = &built.baselines[b].baseline;
        for (station, p) in groups.iter().flatten().flatten() {
            let near = stored
                .iter()
                .filter(|t| t.baseline == b && (t.station - station).abs() < STATION)
                .flat_map(|t| t.subassemblies.iter().flat_map(|m| &m.points))
                .filter_map(|q| line.world(q.station, q.offset, q.elevation))
                .map(|w| ((w[0] - p.x).hypot(w[1] - p.y), (w[2] - p.z).abs()))
                .min_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)))
                .expect("a feature line vertex lies at a built station");
            count += 1;
            plan = plan.max(near.0);
            height = height.max(near.1);
        }
    }
    (count, plan, height)
}

/// Triangles of `ours` looked up in `theirs`: how many, the height nine in
/// ten are within, and the part of the area `theirs` has not.
fn levels(ours: &ocs_tin::Tin, theirs: &ocs_tin::Tin) -> (usize, f64, f64) {
    let at = theirs.elevations();
    let (mut off, mut area, mut bare) = (Vec::new(), 0.0, 0.0);
    for [a, b, c] in ours.drawn_triangles() {
        let own = 0.5 * ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)).abs();
        area += own;
        // The slivers of vertical faces are steeper than any place is exact.
        if own < 0.02 {
            continue;
        }
        match at.at((a.x + b.x + c.x) / 3.0, (a.y + b.y + c.y) / 3.0) {
            Some(z) => off.push((z - (a.z + b.z + c.z) / 3.0).abs()),
            None => bare += own,
        }
    }
    off.sort_by(f64::total_cmp);
    (off.len(), off.get(off.len() * 9 / 10).copied().unwrap_or(f64::MAX), bare / area)
}

#[test]
fn corridors_match_what_the_application_built() {
    let Some(dir) = std::env::var_os("OCS_CIVIL_CORRIDOR_DIR") else {
        eprintln!(
            "skipped: set OCS_CIVIL_CORRIDOR_DIR to a folder of drawings with built corridors"
        );
        return;
    };
    let (mut corridors, mut failures) = (0, Vec::new());
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path
            .extension()
            .is_none_or(|e| !e.eq_ignore_ascii_case("dwg"))
        {
            continue;
        }
        let doc = Document::from(
            document::io::dwg::DwgReader::from_file(&path)
                .unwrap()
                .read()
                .unwrap(),
        );
        let rebuilds = Rebuilds::default();
        for e in doc.entities() {
            let EntityType::Extended(x) = e else { continue };
            let ExtendedEntityData::Civil(data) = &x.data else {
                continue;
            };
            let stored = data.corridor_sections();
            if stored.is_empty() {
                continue;
            }
            corridors += 1;
            let name = format!(
                "{} {:X}",
                path.file_name().unwrap().to_string_lossy(),
                x.common.handle.value()
            );
            let built = match rebuild(&doc, data) {
                Ok(built) => built,
                Err(e) => {
                    failures.push(format!("{name}: refused, {e}"));
                    continue;
                }
            };
            let mut region = 0;
            for (b, line) in built.baselines.iter().enumerate() {
                for (r, made) in line.regions.iter().enumerate() {
                    let theirs: Vec<_> = stored
                        .iter()
                        .filter(|s| s.baseline == b && s.region == region)
                        .collect();
                    let nodes = &line.baseline.regions[r].assembly.nodes;
                    // What a target or superelevation the rebuild does not
                    // follow reaches: a subassembly and all that hangs on it.
                    let mut moved: Vec<bool> = Vec::new();
                    for n in nodes {
                        let own = built.notes.iter().any(|note| match note {
                            Note::Targets(x, y, key) | Note::Superelevation(x, y, key) => {
                                (*x, *y, *key) == (b, r, n.key)
                            }
                            _ => false,
                        });
                        moved.push(own || n.parent.is_some_and(|(p, _)| moved[p]));
                    }
                    // What follows a line or the ground is as exact as its
                    // place is.
                    let mut within: Vec<f64> = Vec::new();
                    for n in nodes {
                        let up = n.parent.map_or(SHAPE, |(p, _)| within[p]);
                        within.push(if n.fit.is_some() { PLACE } else { up });
                    }
                    let (mut found, mut spare, mut fixed, mut right, mut kept) = (0, 0, 0, 0, 0);
                    for s in &made.sections {
                        let Some(t) = theirs
                            .iter()
                            .find(|t| (t.station - s.station).abs() < STATION)
                        else {
                            // Beside the end of a target the application
                            // leaves out one of the two stations at times.
                            let beside = |t: &&CorridorSection| (t.station - s.station).abs() < 0.0035;
                            if theirs.iter().any(beside) {
                                spare += 1;
                                continue;
                            }
                            failures.push(format!(
                                "{name}: region {region} has no station {}",
                                s.station
                            ));
                            continue;
                        };
                        found += 1;
                        for ((m, moved), within) in s.subassemblies.iter().zip(&moved).zip(&within) {
                            let same = usize::from(same(m, t, *within));
                            if *moved {
                                kept += same;
                            } else {
                                fixed += 1;
                                right += same;
                                if same == 0 && fixed - right <= 4 {
                                    let their = t.subassemblies.iter().find(|x| x.subassembly == m.key);
                                    println!("  {:X} at {}: ours {}, stored {}", m.key, s.station, m.shape.points.iter().map(|p| format!("({:.4},{:.4})", p.offset, p.elevation)).collect::<String>(), their.map(|t| t.points.iter().map(|p| format!("({:.4},{:.4})", p.offset, p.elevation)).collect::<String>()).unwrap_or_default());
                                }
                            }
                        }
                    }
                    let missing: Vec<f64> = theirs.iter().map(|t| t.station).filter(|t| !made.sections.iter().any(|s| (t - s.station).abs() < STATION)).collect();
                    if !missing.is_empty() {
                        failures.push(format!("{name}: region {region} lacks the stations {missing:.3?}"));
                    }
                    println!("{name} region {region}: {found} of {} stations, {spare} more; {right} of {fixed} subassemblies out of targets' reach, {kept} of {} within", theirs.len(), found * moved.iter().filter(|m| **m).count());
                    if right != fixed {
                        failures.push(format!(
                            "{name}: region {region} differs in {} subassemblies",
                            fixed - right
                        ));
                    }
                    region += 1;
                }
            }
            let one = built.baselines.iter().all(|b| b.regions.len() == 1);
            let mut fits = built.baselines.iter().flat_map(|b| &b.baseline.regions).flat_map(|r| &r.assembly.nodes);
            if built.notes.is_empty() && one && fits.all(|n| n.fit.is_none()) {
                // Nothing changes the assembly here, and no line runs on
                // into another region: the feature lines are the stored
                // ones, vertex for vertex.
                let codes = data.corridor_point_codes();
                let mut theirs: Vec<(String, usize)> = Vec::new();
                for groups in data.corridor_baselines() {
                    for (code, runs) in groups.iter().enumerate() {
                        let code = codes.get(code).cloned().unwrap_or_default();
                        theirs.extend(runs.iter().map(|r| (code.clone(), r.len())));
                    }
                }
                let mut ours: Vec<(String, usize)> = built.drawn().lines.iter().map(|(c, p)| (c.clone(), p.len())).collect();
                theirs.sort();
                ours.sort();
                println!("{name}: feature lines {ours:?}, stored {theirs:?}");
                if ours != theirs {
                    failures.push(format!("{name}: other feature lines than the stored ones"));
                }
            }
            let surfaces = surface_handles(data);
            let stored_tins: Vec<_> = surfaces.iter().map(|h| engine_tin(&doc, *h)).collect();
            // One that cannot be followed whole keeps what the file holds.
            let kept = matches!(rebuild_drawn(&rebuilds, &doc, x.common.handle), Ok(Outcome::KeptBuilt { .. }));
            if kept != built.loses() {
                failures.push(format!("{name}: kept as built {kept}, with notes {:?}", built.notes));
            }
            for (h, theirs) in surfaces.iter().zip(stored_tins) {
                let (Some(theirs), Some((_, ours))) = (theirs, surface(&doc, *h)) else { continue };
                let (points, off, bare) = levels(&engine_tin_of(&ours), &theirs);
                println!("{name}: surface {:X}, {points} triangles, nine in ten within {off:.4}, {:.2} % of the area not in the stored one", h.value(), bare * 100.0);
                if off > 5e-3 || bare > 5e-3 {
                    failures.push(format!("{name}: surface {:X} differs: {off} in elevation, {bare} of its area", h.value()));
                }
            }
            let (count, plan, height) = placing(data, &stored, &built);
            println!("{name}: {count} feature line vertices within {plan:.1e} in plan, {height:.1e} in elevation");
            if plan > PLACE || height > 1e-6 {
                failures.push(format!(
                    "{name}: feature lines off by {plan} in plan, {height} in elevation"
                ));
            }
        }
        // Saved, the rebuilt corridors open with the sections and surfaces
        // drawn here.
        let mut saved = doc.clone();
        let written = ocs_model::entities::corridor_write::write_drawn(&mut saved);
        let bytes = document::io::dwg::DwgWriter::write_to_vec(&saved).unwrap();
        let back = Document::from(document::io::dwg::DwgReader::from_stream(std::io::Cursor::new(bytes)).read().unwrap());
        for e in doc.entities() {
            let (h, EntityType::Extended(x)) = (e.common().handle, e) else { continue };
            let ExtendedEntityData::Civil(data) = &x.data else { continue };
            if ocs_model::entities::corridor::shown(&doc, data).is_none() {
                continue;
            }
            let name = format!("{} {:X}", path.file_name().unwrap().to_string_lossy(), h.value());
            if !written.contains(&h) {
                failures.push(format!("{name}: not written"));
                continue;
            }
            let Some(EntityType::Extended(y)) = back.get_entity(h) else { panic!("{name} is not in the file") };
            let ExtendedEntityData::Civil(now) = &y.data else { panic!("{name} is not read") };
            let built = rebuild(&doc, data).unwrap();
            let made: Vec<_> = built.baselines.iter().flat_map(|b| &b.regions).flat_map(|r| &r.sections).collect();
            let stored = now.corridor_sections();
            let right = made.iter().zip(&stored).filter(|(s, t)| s.station == t.station && s.subassemblies.iter().all(|m| same(m, t, 1e-9))).count();
            println!("{name}: saved with {right} of {} sections", made.len());
            if right != made.len() || right != stored.len() || now.corridor_definition() != data.corridor_definition() {
                failures.push(format!("{name}: saved with other sections or another definition"));
            }
            for s in surface_handles(data) {
                let (Some((_, ours)), Some(theirs)) = (surface(&doc, s), engine_tin(&back, s)) else { continue };
                let (_, off, bare) = levels(&engine_tin_of(&ours), &theirs);
                if off > 1e-9 || bare > 1e-9 {
                    failures.push(format!("{name}: surface {:X} saved with other triangles", s.value()));
                }
            }
        }
    }
    assert!(corridors > 0, "no built corridor in the folder");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

mod invented {
    use super::*;
    use document::classes::aec::civil::pkt::{
        chain, new_part_name, parameter_side, point_delta, PktPackage, PktSide,
    };
    use document::classes::aec::civil::{
        add_alignment_with_curves, add_assembly, add_corridor, add_pkt_subassembly,
        add_pkt_subassembly_on, add_profile, PktSource, VertexCurve,
    };
    use document::io::dwg::{DwgReader, DwgWriter};
    use document::types::{DxfVersion, Vector2, Vector3};
    use document::CadDocument;

    /// A strip `width` wide that falls by `drop`.
    fn strip(
        name: &str,
        width: &str,
        drop: &str,
        code: &'static [&'static str],
    ) -> (PktPackage, PktSource) {
        let mut p = PktPackage::new_package(name, &new_part_name(name));
        p.parameters = vec![parameter_side(PktSide::Right)];
        (p.flowchart, p.start) = chain(vec![
            point_delta(1, "P1", None, None, "0", "0", &[]),
            point_delta(
                2,
                "P2",
                Some("P1"),
                Some(("L1", &["Top"])),
                width,
                drop,
                code,
            ),
        ]);
        let path = format!("C:\\packages\\{name}.pkt");
        let source = PktSource {
            library: format!("[ \"{}\" ]", path.replace('\\', "\\\\")),
            path,
        };
        (p, source)
    }

    /// A road of 200 with a curve in the middle, written to a drawing and
    /// read back, rebuilt with nothing but its records.
    #[test]
    fn a_corridor_no_application_built() {
        let mut doc = CadDocument::new();
        doc.version = DxfVersion::AC1032;
        let corners = [
            Vector2::new(0.0, 0.0),
            Vector2::new(100.0, 0.0),
            Vector2::new(100.0, 100.0),
        ];
        let alignment =
            add_alignment_with_curves(&mut doc, "Road", &corners, &[VertexCurve::Arc(40.0)], None)
                .unwrap();
        let length = 120.0 + 40.0 * std::f64::consts::FRAC_PI_2;
        let profile = add_profile(
            &mut doc,
            alignment,
            "Grade",
            &[
                Vector2::new(0.0, 50.0),
                Vector2::new(90.0, 53.0),
                Vector2::new(length, 50.0),
            ],
            &[30.0],
            None,
        )
        .unwrap();
        let assembly =
            add_assembly(&mut doc, "Section", Vector3::new(300.0, 0.0, 0.0), None).unwrap();
        let (lane, lane_source) = strip("Lane", "3.5", "-0.07", &["ETW"]);
        let (side, side_source) = strip("Side", "2", "-1", &["Daylight"]);
        for hand in [PktSide::Right, PktSide::Left] {
            let inner = add_pkt_subassembly(
                &mut doc,
                assembly,
                &format!("Lane {hand:?}"),
                &lane_source,
                &lane,
                hand,
                &[],
                None,
            )
            .unwrap();
            add_pkt_subassembly_on(
                &mut doc,
                inner,
                1,
                &format!("Side {hand:?}"),
                &side_source,
                &side,
                hand,
                &[],
                None,
            )
            .unwrap();
        }
        let corridor = add_corridor(
            &mut doc, "Corridor", "Baseline", "Region", alignment, profile, assembly, None,
        )
        .unwrap();

        let bytes = DwgWriter::write_to_vec(&doc).unwrap();
        let doc = Document::from(
            DwgReader::from_stream(std::io::Cursor::new(bytes))
                .read()
                .unwrap(),
        );
        let Some(EntityType::Extended(x)) = doc.get_entity(corridor) else {
            panic!("the corridor is in the drawing")
        };
        let ExtendedEntityData::Civil(data) = &x.data else {
            panic!("the corridor reads as one")
        };
        assert!(
            data.corridor_sections().is_empty(),
            "nothing is built in the file"
        );

        let built = rebuild(&doc, data).unwrap();
        assert_eq!(built.notes, []);
        let line = &built.baselines[0];
        let sections = &line.regions[0].sections;
        let at = |s: f64| {
            sections
                .iter()
                .find(|x| (x.station - s).abs() < 1e-6)
                .unwrap()
        };
        // A new region counts 25 along the alignment and 10 along the
        // vertical curve (75 to 105), and adds no geometry points.
        let want = [
            0.0, 25.0, 50.0, 75.0, 80.0, 90.0, 100.0, 125.0, 150.0, 175.0, length,
        ];
        assert_eq!(sections.len(), want.len());
        want.iter()
            .for_each(|s| assert!((at(*s).station - s).abs() < 1e-6));
        // The right side's outer point: 5.5 out and 1.07 down.
        let outer = |s: f64, side: f64| {
            let points = at(s)
                .subassemblies
                .iter()
                .flat_map(|m| &m.shape.points)
                .filter(|p| p.codes.iter().any(|c| c == "Daylight"));
            let p = points.into_iter().find(|p| p.offset * side > 0.0).unwrap();
            line.baseline.world(s, p.offset, p.elevation).unwrap()
        };
        let near = |got: [f64; 3], want: [f64; 3]| {
            assert!(
                got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-3),
                "{got:?} is not {want:?}"
            )
        };
        near(outer(0.0, 1.0), [0.0, -5.5, 48.93]);
        near(outer(0.0, -1.0), [0.0, 5.5, 48.93]);
        // 15 into the curve, whose center is at (60, 40).
        let t = 15.0f64 / 40.0;
        near(
            outer(75.0, 1.0),
            [60.0 + 45.5 * t.sin(), 40.0 - 45.5 * t.cos(), 51.43],
        );
        near(outer(length, 1.0), [105.5, 100.0, 48.93]);

        // Drawn from memory: nothing before the rebuild, the links and the
        // feature lines after it, and the records as they were.
        let draws = |doc: &Document| {
            let Some(EntityType::Extended(x)) = doc.get_entity(corridor) else { panic!("the corridor is in the drawing") };
            let ExtendedEntityData::Civil(data) = &x.data else { panic!("the corridor reads as one") };
            ocs_model::entities::civil::decoded(data, corridor.value(), doc).unwrap().polylines.len()
        };
        assert_eq!(draws(&doc), 0);
        let before = DwgWriter::write_to_vec(&doc).unwrap();
        let rebuilds = Rebuilds::default();
        assert_eq!(rebuild_drawn(&rebuilds, &doc, corridor), Ok(Outcome::Rebuilt { sections: want.len(), notes: vec![], left: vec![] }));
        let drawn = line_count(&built);
        assert_eq!(drawn, (4 * want.len(), 4));
        assert_eq!(draws(&doc), drawn.0 + drawn.1);
        assert_eq!(DwgWriter::write_to_vec(&doc).unwrap(), before, "the drawing did not change");

        // The copy a save writes holds what is drawn, and opens built.
        let mut saved = doc.clone();
        assert_eq!(ocs_model::entities::corridor_write::write_drawn(&mut saved), [corridor]);
        let bytes = DwgWriter::write_to_vec(&saved).unwrap();
        let back = Document::from(DwgReader::from_stream(std::io::Cursor::new(bytes)).read().unwrap());
        let Some(EntityType::Extended(x)) = back.get_entity(corridor) else { panic!("the corridor is in the file") };
        let ExtendedEntityData::Civil(data) = &x.data else { panic!("the corridor reads as one") };
        assert!(ocs_model::entities::corridor::is_built(data));
        let made = built.baselines[0].regions.iter().flat_map(|r| &r.sections);
        let stored = data.corridor_sections();
        assert_eq!(stored.len(), want.len());
        for (s, t) in made.zip(&stored) {
            assert_eq!(s.station, t.station);
            assert!(s.subassemblies.iter().all(|m| same(m, t, 1e-9)));
        }
        // Drawn without a rebuild, and built again to the same.
        assert!(draws(&back) > 0);
        assert_eq!(rebuild(&back, data).unwrap(), built);

        // Another profile: the result no longer holds; the old one back, it does.
        let mut edited = doc;
        let old = edited.get_entity(profile).unwrap().clone();
        let raised = [Vector2::new(0.0, 60.0), Vector2::new(length, 60.0)];
        document::classes::aec::civil::set_profile_pvis(&mut edited, profile, &raised, &[]).unwrap();
        assert_eq!(draws(&edited), 0);
        *edited.get_entity_mut(profile).unwrap() = old;
        assert_eq!(draws(&edited), drawn.0 + drawn.1);
    }

    fn line_count(built: &Rebuilt) -> (usize, usize) {
        let drawn = built.drawn();
        (drawn.links.len(), drawn.lines.len())
    }

    /// A lane whose width runs to a polyline: the edge is on it, its corner
    /// is a station, and moving it undoes what was drawn.
    #[test]
    fn a_width_runs_to_its_target() {
        let mut doc = CadDocument::new();
        doc.version = DxfVersion::AC1032;
        let straight = [Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)];
        let alignment = add_alignment_with_curves(&mut doc, "Road", &straight, &[], None).unwrap();
        let level = [Vector2::new(0.0, 50.0), Vector2::new(100.0, 50.0)];
        let profile = add_profile(&mut doc, alignment, "Grade", &level, &[], None).unwrap();
        let assembly = add_assembly(&mut doc, "Section", Vector3::new(300.0, 0.0, 0.0), None).unwrap();
        let (lane, source) = strip("Lane", "3.5", "-0.07", &["ETW"]);
        let part = add_pkt_subassembly(&mut doc, assembly, "Lane", &source, &lane, PktSide::Right, &[], None).unwrap();
        let corridor = add_corridor(&mut doc, "Corridor", "B", "R", alignment, profile, assembly, None).unwrap();
        // To the right of the road: 5 away, then widening to 8 from 40 on.
        let mut edge = document::entities::LwPolyline::new();
        for (x, y) in [(-1.0, -5.0), (40.0, -5.0), (101.0, -8.05)] {
            edge.add_point(Vector2::new(x, y));
        }
        let edge = doc.add_entity(EntityType::LwPolyline(edge)).unwrap();
        let mut doc = Document::from(doc);
        let arch = |doc: &Document| {
            let Some(EntityType::Extended(x)) = doc.get_entity(corridor) else { panic!("the corridor is in the drawing") };
            let ExtendedEntityData::Civil(data) = &x.data else { panic!("the corridor reads as one") };
            data.clone()
        };
        let target = document::classes::aec::civil::RegionTarget {
            subassembly: part.value(),
            name: "Edge".into(),
            kind: document::classes::aec::civil::TargetKind::Offset,
            objects: vec![edge.value()],
            farthest: false,
        };
        let mut definition = arch(&doc).corridor_definition().unwrap();
        assert_eq!(definition.baselines[0].regions[0].targets, []);
        document::classes::aec::civil::create::set_corridor_region_targets(&mut doc, corridor, 0, &[target]).unwrap();
        definition = arch(&doc).corridor_definition().unwrap();
        assert_eq!(definition.baselines[0].regions[0].targets.len(), 1);

        let built = rebuild(&doc, &arch(&doc)).unwrap();
        assert_eq!(built.notes, []);
        for s in &built.baselines[0].regions[0].sections {
            let points = &s.subassemblies[0].shape.points;
            let want = 5.0 + (s.station - 40.0).max(0.0) * 0.05;
            assert!((points[1].offset - want).abs() < 1e-9, "at {}: {points:?}", s.station);
            assert!((points[1].elevation + 0.02 * want).abs() < 1e-9, "the lane keeps its slope");
        }

        let drawn = |doc: &Document| ocs_model::entities::corridor::shown(doc, &arch(doc)).is_some();
        let rebuilds = Rebuilds::default();
        assert!(matches!(rebuild_drawn(&rebuilds, &doc, corridor), Ok(Outcome::Rebuilt { .. })));
        assert!(drawn(&doc));
        let Some(EntityType::LwPolyline(line)) = doc.get_entity_mut(edge) else { panic!("the edge is a polyline") };
        line.vertices[2].location.y = -9.0;
        assert!(!drawn(&doc), "the target moved");
    }

    /// A lane whose width runs to an alignment: a line, a curve and a line,
    /// one with spirals, and one that ends halfway. Editing it undoes what
    /// was drawn.
    #[test]
    fn a_width_runs_to_an_alignment() {
        use document::classes::aec::civil::create::set_alignment_elements;
        use ocs_model::entities::corridor_edit;
        let mut doc = CadDocument::new();
        doc.version = DxfVersion::AC1032;
        let straight = [Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)];
        let road = add_alignment_with_curves(&mut doc, "Road", &straight, &[], None).unwrap();
        let level = [Vector2::new(0.0, 50.0), Vector2::new(100.0, 50.0)];
        let profile = add_profile(&mut doc, road, "Grade", &level, &[], None).unwrap();
        let assembly = add_assembly(&mut doc, "Section", Vector3::new(300.0, 0.0, 0.0), None).unwrap();
        let (lane, source) = strip("Lane", "3.5", "-0.07", &["ETW"]);
        let part = add_pkt_subassembly(&mut doc, assembly, "Lane", &source, &lane, PktSide::Right, &[], None).unwrap();
        let corridor = add_corridor(&mut doc, "Corridor", "B", "R", road, profile, assembly, None).unwrap();
        // To the right of the road, 5 away, then off at 1 in 4 from `turn` on.
        let bent = |turn: f64| [Vector2::new(-20.0, -5.0), Vector2::new(turn, -5.0), Vector2::new(turn + 100.0, -30.0)];
        let ramp = add_alignment_with_curves(&mut doc, "Ramp", &bent(50.0), &[VertexCurve::Arc(60.0)], None).unwrap();
        let short = [Vector2::new(-20.0, -5.0), Vector2::new(50.0, -5.0)];
        let short = add_alignment_with_curves(&mut doc, "Short", &short, &[], None).unwrap();
        let mut doc = Document::from(doc);
        let arch = |doc: &Document| {
            let Some(EntityType::Extended(x)) = doc.get_entity(corridor) else { panic!("the corridor is in the drawing") };
            let ExtendedEntityData::Civil(data) = &x.data else { panic!("the corridor reads as one") };
            data.clone()
        };
        let follow = |doc: &mut Document, line: document::Handle| {
            let mut definition = arch(doc).corridor_definition().unwrap();
            let region = &mut definition.baselines[0].regions[0];
            region.frequency.along_tangents = 5.0;
            region.frequency.at_offset_target_geometry_points = true;
            region.targets = vec![document::classes::aec::civil::RegionTarget {
                subassembly: part.value(),
                name: "TargetHA".into(),
                kind: document::classes::aec::civil::TargetKind::Offset,
                objects: vec![line.value()],
                farthest: true,
            }];
            corridor_edit::change(doc, corridor, &definition, None).unwrap().write(doc).unwrap();
        };
        // The stations, each with the width checked, and the notes.
        let check = |doc: &Document, width: &dyn Fn(f64) -> f64, within: f64| {
            let built = rebuild(doc, &arch(doc)).unwrap();
            let mut stations = Vec::new();
            for s in &built.baselines[0].regions[0].sections {
                let edge = &s.subassemblies[0].shape.points[1];
                let want = width(s.station);
                assert!((edge.offset - want).abs() < within, "at {}: {} is not {want}", s.station, edge.offset);
                assert!((edge.elevation + 0.02 * edge.offset).abs() < 1e-9, "the lane keeps its slope");
                stations.push(s.station);
            }
            (stations, built.notes)
        };
        let has = |stations: &[f64], s: f64| stations.iter().any(|t| (t - s).abs() < 1e-3);
        let theta = 0.25f64.atan();

        // The curve starts its tangent length before the turn.
        let curved = |turn: f64| {
            let start = turn - 60.0 * (theta / 2.0).tan();
            let end = start + 60.0 * theta.sin();
            let width = move |s: f64| match s {
                s if s <= start => 5.0,
                s if s < end => 65.0 - (3600.0 - (s - start).powi(2)).sqrt(),
                s => 5.0 + (s - turn) / 4.0,
            };
            (width, [start, start + 60.0 * (theta / 2.0).sin(), end])
        };
        follow(&mut doc, ramp);
        let (width, corners) = curved(50.0);
        let (stations, notes) = check(&doc, &width, 1e-6);
        assert_eq!(notes, []);
        // Those of the curve: its ends, and its middle, which lies square to
        // the road at its own place along it.
        for s in corners {
            assert!(has(&stations, s), "{s} is not in {stations:?}");
        }
        let rebuilds = Rebuilds::default();
        let drawn = |doc: &Document| ocs_model::entities::corridor::shown(doc, &arch(doc)).is_some();
        assert!(matches!(rebuild_drawn(&rebuilds, &doc, corridor), Ok(Outcome::Rebuilt { .. })));
        assert!(drawn(&doc));
        set_alignment_elements(&mut doc, ramp, &bent(30.0), &[VertexCurve::Arc(60.0)]).unwrap();
        assert!(!drawn(&doc), "the ramp moved");
        assert_eq!(check(&doc, &curved(30.0).0, 1e-6).1, []);

        // With spirals of 30 to a curve of radius 200, by the series of the
        // clothoid. The corners in the spirals are their ends alone.
        let (l, r) = (30.0f64, 200.0f64);
        let clothoid = |s: f64| {
            let t = s * s / (2.0 * r * l);
            (s * (1.0 - t * t / 10.0 + t.powi(4) / 216.0), s * (t / 3.0 - t.powi(3) / 42.0 + t.powi(5) / 1320.0))
        };
        let (x, y) = clothoid(l);
        let half = l / (2.0 * r);
        let (aside, ahead) = (y - r * (1.0 - half.cos()), x - r * half.sin());
        let start = 60.0 - (r + aside) * (theta / 2.0).tan() - ahead;
        set_alignment_elements(&mut doc, ramp, &bent(60.0), &[VertexCurve::SpiralCurveSpiral { spiral_in: l, radius: r, spiral_out: l }]).unwrap();
        let width = |s: f64| match s - start {
            d if d <= 0.0 => 5.0,
            d if d < x => {
                let (mut a, mut b) = (0.0, l);
                for _ in 0..60 {
                    let m = (a + b) / 2.0;
                    if clothoid(m).0 < d { a = m } else { b = m }
                }
                5.0 + clothoid(a).1
            }
            d => {
                // The curve, about its center.
                let c = r + aside;
                let end = ahead + r * (theta - half).sin();
                if d <= end { 5.0 + c - (r * r - (d - ahead).powi(2)).sqrt() } else { f64::NAN }
            }
        };
        let built = rebuild(&doc, &arch(&doc)).unwrap();
        assert_eq!(built.notes, []);
        let mut seen = 0;
        for s in &built.baselines[0].regions[0].sections {
            let (edge, want) = (s.subassemblies[0].shape.points[1].offset, width(s.station));
            if want.is_finite() {
                // Between the points a spiral is given by, an arc.
                assert!((edge - want).abs() < 2e-5, "at {}: {edge} is not {want}", s.station);
                seen += usize::from(s.station > start && s.station < start + x);
            }
        }
        assert!(seen >= 5, "{seen} sections on the first spiral");
        let stations: Vec<f64> = built.baselines[0].regions[0].sections.iter().map(|s| s.station).collect();
        assert!(has(&stations, start) && has(&stations, start + x), "{stations:?}");
        assert!(stations.len() < 21 + 8, "a spiral adds its ends alone: {stations:?}");

        follow(&mut doc, short);
        let (_, notes) = check(&doc, &|s| if s <= 50.0 { 5.0 } else { 3.5 }, 1e-9);
        assert_eq!(notes, [Note::Short(0, 0, part.value())]);
    }

    /// A lane whose edge takes its level from a line: a 3D polyline that
    /// ends halfway, the same one going on, and a feature line. Raising
    /// either undoes what was drawn.
    #[test]
    fn an_edge_takes_the_level_of_its_target() {
        let mut doc = CadDocument::new();
        doc.version = DxfVersion::AC1032;
        let straight = [Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)];
        let alignment = add_alignment_with_curves(&mut doc, "Road", &straight, &[], None).unwrap();
        let level = [Vector2::new(0.0, 50.0), Vector2::new(100.0, 50.0)];
        let profile = add_profile(&mut doc, alignment, "Grade", &level, &[], None).unwrap();
        let assembly = add_assembly(&mut doc, "Section", Vector3::new(300.0, 0.0, 0.0), None).unwrap();
        let (lane, source) = strip("Lane", "3.5", "-0.07", &["ETW"]);
        let part = add_pkt_subassembly(&mut doc, assembly, "Lane", &source, &lane, PktSide::Right, &[], None).unwrap();
        let corridor = add_corridor(&mut doc, "Corridor", "B", "R", alignment, profile, assembly, None).unwrap();
        // To the right of the road, from 50 up 2 %, as far as station 50.
        let string = document::entities::Polyline3D::from_points(vec![Vector3::new(0.0, -5.0, 50.0), Vector3::new(50.0, -5.0, 51.0)]);
        let string = doc.add_entity(EntityType::Polyline3D(Box::new(string))).unwrap();
        let site = document::classes::aec::civil::create::add_site(&mut doc, "Site", "").unwrap();
        let vertices = |rise: f64| {
            let at = |x: f64, z: f64| document::classes::aec::civil::create::FeatureLineVertex { point: Vector3::new(x, -6.0, z), bulge: 0.0, elevation_point: false };
            [at(-1.0, 50.0), at(101.0, 50.0 + rise)]
        };
        let feature = document::classes::aec::civil::create::add_feature_line_vertices(&mut doc, site, "Kerb", &vertices(1.02), None).unwrap();
        let mut doc = Document::from(doc);
        let arch = |doc: &Document| {
            let Some(EntityType::Extended(x)) = doc.get_entity(corridor) else { panic!("the corridor is in the drawing") };
            let ExtendedEntityData::Civil(data) = &x.data else { panic!("the corridor reads as one") };
            data.clone()
        };
        let follow = |doc: &mut Document, line: document::Handle| {
            let target = document::classes::aec::civil::RegionTarget {
                subassembly: part.value(),
                name: "TargetVA".into(),
                kind: document::classes::aec::civil::TargetKind::Elevation,
                objects: vec![line.value()],
                farthest: true,
            };
            document::classes::aec::civil::create::set_corridor_region_targets(doc, corridor, 0, &[target]).unwrap();
        };
        let check = |doc: &Document, edge: &dyn Fn(f64) -> f64| {
            let built = rebuild(doc, &arch(doc)).unwrap();
            let sections = &built.baselines[0].regions[0].sections;
            assert!(sections.iter().any(|s| s.station < 50.0) && sections.iter().any(|s| s.station > 50.0));
            for s in sections {
                let points = &s.subassemblies[0].shape.points;
                assert!((points[1].offset - 3.5).abs() < 1e-9, "the lane keeps its width");
                assert!((points[1].elevation - edge(s.station)).abs() < 1e-9, "at {}: {points:?}", s.station);
                assert_eq!((points[0].offset, points[0].elevation), (0.0, 0.0));
            }
            built.notes
        };
        let rebuilds = Rebuilds::default();
        let drawn = |doc: &Document| ocs_model::entities::corridor::shown(doc, &arch(doc)).is_some();

        follow(&mut doc, string);
        let half = check(&doc, &|s| if s <= 50.0 { 0.02 * s } else { -0.07 });
        assert_eq!(half, [Note::Short(0, 0, part.value())]);
        let Ok(Outcome::Rebuilt { notes, .. }) = rebuild_drawn(&rebuilds, &doc, corridor) else { panic!("it is rebuilt") };
        assert_eq!(notes, half);
        assert!(drawn(&doc));
        let Some(EntityType::Polyline3D(line)) = doc.get_entity_mut(string) else { panic!("the string is a 3D polyline") };
        line.vertices[1].position.z = 50.5;
        line.add_vertex(Vector3::new(100.0, -5.0, 49.5));
        assert!(!drawn(&doc), "the string changed");
        assert_eq!(check(&doc, &|s| if s <= 50.0 { 0.01 * s } else { 0.5 - 0.02 * (s - 50.0) }), []);

        follow(&mut doc, feature);
        assert_eq!(check(&doc, &|s| 0.01 * (s + 1.0)), []);
        assert!(matches!(rebuild_drawn(&rebuilds, &doc, corridor), Ok(Outcome::Rebuilt { .. })));
        assert!(drawn(&doc));
        document::classes::aec::civil::create::set_feature_line_vertices(&mut doc, feature, &vertices(2.04)).unwrap();
        assert!(!drawn(&doc), "the feature line rose");
        assert_eq!(check(&doc, &|s| 0.02 * (s + 1.0)), []);
        document::classes::aec::civil::create::set_feature_line_vertices(&mut doc, feature, &vertices(1.02)).unwrap();
        assert!(drawn(&doc), "and is back");
    }

    /// A lane carried on at the slope between two 3D strings to its right:
    /// string A 2 off the road at 50.10 all along, string B 6 off falling
    /// from 50.18 at station 0 by 0.0016 a metre, as far as station 80. The
    /// slope from A to B is (0.08 - 0.0016 s) / 4 = 2 % - 0.04 % a metre:
    /// +2 % at 0, level at 50, -1.2 % at 80, and the edge 3.5 out is 3.5
    /// times that. Past 80 the lane keeps its own -2 %, and the rebuild says
    /// so. Editing B, or the rule, undoes what was drawn; the rule is saved
    /// with the drawing and opened again.
    #[test]
    fn a_lane_carries_on_at_the_slope_between_two_strings() {
        use ocs_model::entities::corridor::rebuild_at;
        use ocs_model::entities::corridor_crossfall::{self as crossfall, Crossfall};
        let mut doc = CadDocument::new();
        doc.version = DxfVersion::AC1032;
        let straight = [Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)];
        let alignment = add_alignment_with_curves(&mut doc, "Road", &straight, &[], None).unwrap();
        let level = [Vector2::new(0.0, 50.0), Vector2::new(100.0, 50.0)];
        let profile = add_profile(&mut doc, alignment, "Grade", &level, &[], None).unwrap();
        let assembly = add_assembly(&mut doc, "Section", Vector3::new(300.0, 0.0, 0.0), None).unwrap();
        let (lane, source) = strip("Lane", "3.5", "-0.07", &["ETW"]);
        let part = add_pkt_subassembly(&mut doc, assembly, "Lane", &source, &lane, PktSide::Right, &[], None).unwrap();
        let corridor = add_corridor(&mut doc, "Corridor", "B", "R", alignment, profile, assembly, None).unwrap();
        let string = |doc: &mut CadDocument, points: &[(f64, f64, f64)]| {
            let line = document::entities::Polyline3D::from_points(points.iter().map(|(x, y, z)| Vector3::new(*x, *y, *z)).collect());
            doc.add_entity(EntityType::Polyline3D(Box::new(line))).unwrap()
        };
        // To the right of the road is -y.
        let a = string(&mut doc, &[(-1.0, -2.0, 50.10), (101.0, -2.0, 50.10)]);
        let b = string(&mut doc, &[(0.0, -6.0, 50.18), (80.0, -6.0, 50.18 - 0.0016 * 80.0)]);
        let mut doc = Document::from(doc);
        let arch = |doc: &Document| {
            let Some(EntityType::Extended(x)) = doc.get_entity(corridor) else { panic!("the corridor is in the drawing") };
            let ExtendedEntityData::Civil(data) = &x.data else { panic!("the corridor reads as one") };
            data.clone()
        };
        let rule = |lines| Crossfall { baseline: 0, region: 0, subassembly: part.value(), lines };
        crossfall::set(&mut doc, corridor, &[rule([a.value(), b.value()])]).unwrap();
        let check = |doc: &Document, edge: &dyn Fn(f64) -> f64| {
            let built = rebuild_at(doc, corridor).unwrap();
            let sections = &built.baselines[0].regions[0].sections;
            assert!(sections.iter().any(|s| s.station < 80.0) && sections.iter().any(|s| s.station > 80.0));
            for s in sections {
                let points = &s.subassemblies[0].shape.points;
                assert!((points[1].offset - 3.5).abs() < 1e-9, "the lane keeps its width");
                assert!((points[1].elevation - edge(s.station)).abs() < 1e-9, "at {}: {points:?}", s.station);
            }
            built.notes
        };
        let carried = |s: f64| if s <= 80.0 { 3.5 * (0.02 - 0.0004 * s) } else { -0.07 };
        assert_eq!(check(&doc, &carried), [Note::Crossfall(0, 0, part.value(), Some(b.value()))]);
        // Named the other way round: the same.
        crossfall::set(&mut doc, corridor, &[rule([b.value(), a.value()])]).unwrap();
        assert_eq!(check(&doc, &carried), [Note::Crossfall(0, 0, part.value(), Some(b.value()))]);

        let rebuilds = Rebuilds::default();
        let drawn = |doc: &Document| ocs_model::entities::corridor::shown(doc, &arch(doc)).is_some();
        let Ok(Outcome::Rebuilt { notes, .. }) = rebuild_drawn(&rebuilds, &doc, corridor) else { panic!("it is rebuilt") };
        assert_eq!(notes, [Note::Crossfall(0, 0, part.value(), Some(b.value()))]);
        assert!(drawn(&doc));
        // B carried on to 100 at the same fall: the slope runs on.
        let Some(EntityType::Polyline3D(line)) = doc.get_entity_mut(b) else { panic!("B is a 3D polyline") };
        line.add_vertex(Vector3::new(101.0, -6.0, 50.18 - 0.0016 * 101.0));
        assert!(!drawn(&doc), "the string changed");
        assert_eq!(check(&doc, &|s| 3.5 * (0.02 - 0.0004 * s)), []);
        assert!(matches!(rebuild_drawn(&rebuilds, &doc, corridor), Ok(Outcome::Rebuilt { .. })));
        assert!(drawn(&doc));
        crossfall::set(&mut doc, corridor, &[]).unwrap();
        assert!(!drawn(&doc), "the rule went");
        crossfall::set(&mut doc, corridor, &[rule([b.value(), a.value()])]).unwrap();
        assert!(drawn(&doc), "and is back");

        // Saved and opened again, the rule is there and the strings are
        // still the drawing's.
        let bytes = DwgWriter::write_to_vec(&doc).unwrap();
        let back = Document::from(DwgReader::from_stream(std::io::Cursor::new(bytes)).read().unwrap());
        assert_eq!(crossfall::of_handle(&back, corridor.value()), [rule([b.value(), a.value()])]);
        assert_eq!(check(&back, &|s| 3.5 * (0.02 - 0.0004 * s)), []);
    }

    /// Survey coordinates, a left lane on a curve, and two strings that
    /// cross. The road runs east from E 500000, N 6900000; the lane is to
    /// its left (+y), 3 wide, falling 3 %. String A is 1 off at 100.00;
    /// string B starts 5 off and comes in to 1 off at station 60, and on
    /// to -3 off at 120, at 100.20 all along. Left to right A to B is
    /// (100.20 - 100.00) / (-o_B + 1): at station 0, o_B = -5, the slope
    /// left to right is 0.2 / -4 = -5 %, rising outwards to the left: +5 %.
    /// At 60 they meet: no slope, the assembly's -3 %. At 120, o_B = 3:
    /// 0.2 / 2 = +10 % left to right, falling outwards: -10 %.
    #[test]
    fn two_strings_that_cross_turn_the_slope_over() {
        use ocs_model::entities::corridor::rebuild_at;
        use ocs_model::entities::corridor_crossfall::{self as crossfall, Crossfall};
        let (e, n) = (500_000.0, 6_900_000.0);
        let mut doc = CadDocument::new();
        doc.version = DxfVersion::AC1032;
        let straight = [Vector2::new(e, n), Vector2::new(e + 120.0, n)];
        let alignment = add_alignment_with_curves(&mut doc, "Road", &straight, &[], None).unwrap();
        let level = [Vector2::new(0.0, 100.0), Vector2::new(120.0, 100.0)];
        let profile = add_profile(&mut doc, alignment, "Grade", &level, &[], None).unwrap();
        let assembly = add_assembly(&mut doc, "Section", Vector3::new(e, n - 300.0, 0.0), None).unwrap();
        let (mut lane, source) = strip("Lane", "3", "-0.09", &["ETW"]);
        lane.parameters = vec![parameter_side(PktSide::Left)];
        let part = add_pkt_subassembly(&mut doc, assembly, "Lane", &source, &lane, PktSide::Left, &[], None).unwrap();
        let corridor = add_corridor(&mut doc, "Corridor", "B", "R", alignment, profile, assembly, None).unwrap();
        let string = |doc: &mut CadDocument, points: &[(f64, f64, f64)]| {
            let line = document::entities::Polyline3D::from_points(points.iter().map(|(x, y, z)| Vector3::new(e + x, n + y, *z)).collect());
            doc.add_entity(EntityType::Polyline3D(Box::new(line))).unwrap()
        };
        let a = string(&mut doc, &[(-1.0, 1.0, 100.0), (121.0, 1.0, 100.0)]);
        let b = string(&mut doc, &[(0.0, 5.0, 100.2), (120.0, -3.0, 100.2)]);
        let mut doc = Document::from(doc);
        let rule = Crossfall { baseline: 0, region: 0, subassembly: part.value(), lines: [a.value(), b.value()] };
        crossfall::set(&mut doc, corridor, &[rule]).unwrap();
        let built = rebuild_at(&doc, corridor).unwrap();
        let sections = &built.baselines[0].regions[0].sections;
        let mut seen = 0;
        for s in sections {
            let points = &s.subassemblies[0].shape.points;
            assert!((points[1].offset + 3.0).abs() < 1e-9, "the lane is to the left, 3 wide");
            // B's offset left to right: -5 + s / 15.
            let o_b = -5.0 + s.station / 15.0;
            let want = if (o_b + 1.0).abs() < 0.1 { -0.09 } else { 3.0 * -(0.2 / (o_b + 1.0)) };
            assert!((points[1].elevation - want).abs() < 1e-6, "at {}: {points:?} not {want}", s.station);
            seen += usize::from((o_b + 1.0).abs() < 0.1);
        }
        assert!(sections.iter().any(|s| s.station == 0.0) && sections.iter().any(|s| s.station > 100.0));
        if seen > 0 {
            assert_eq!(built.notes, [Note::Crossfall(0, 0, part.value(), None)]);
        }
    }

    /// A road 100 long with one lane 3.5 wide to its right, falling 2 %, and
    /// strings A 2 right at 50.10 and B 6 right at 50.06: the corridor, the
    /// lane and the two strings.
    fn one_lane() -> (Document, document::Handle, document::Handle, [document::Handle; 2]) {
        let mut doc = CadDocument::new();
        doc.version = DxfVersion::AC1032;
        let straight = [Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)];
        let alignment = add_alignment_with_curves(&mut doc, "Road", &straight, &[], None).unwrap();
        let level = [Vector2::new(0.0, 50.0), Vector2::new(100.0, 50.0)];
        let profile = add_profile(&mut doc, alignment, "Grade", &level, &[], None).unwrap();
        let assembly = add_assembly(&mut doc, "Section", Vector3::new(300.0, 0.0, 0.0), None).unwrap();
        let (lane, source) = strip("Lane", "3.5", "-0.07", &["ETW"]);
        let part = add_pkt_subassembly(&mut doc, assembly, "Lane", &source, &lane, PktSide::Right, &[], None).unwrap();
        let corridor = add_corridor(&mut doc, "Corridor", "B", "R", alignment, profile, assembly, None).unwrap();
        let string = |doc: &mut CadDocument, y: f64, z: f64| {
            let line = document::entities::Polyline3D::from_points(vec![Vector3::new(-1.0, y, z), Vector3::new(101.0, y, z)]);
            doc.add_entity(EntityType::Polyline3D(Box::new(line))).unwrap()
        };
        let a = string(&mut doc, -2.0, 50.10);
        let b = string(&mut doc, -6.0, 50.06);
        (Document::from(doc), corridor, part, [a, b])
    }

    /// Rules kept in a version this program does not know cannot be read,
    /// so a rule added in the panel cannot be written beside them: the
    /// change is refused before anything is done, where it used to say it
    /// was done and drop the rule. Without a new rule the rest of the
    /// change goes on and the record is left as it is.
    #[test]
    fn a_rule_is_refused_beside_rules_of_a_version_not_known() {
        use document::xdata::{ExtendedDataRecord, XDataValue};
        use ocs_model::entities::corridor_crossfall::{self as crossfall, Crossfall};
        use ocs_model::entities::corridor_edit::{self, Refusal};
        let (mut doc, corridor, part, [a, b]) = one_lane();
        let mut record = ExtendedDataRecord::new(crossfall::APP);
        record.values = vec![XDataValue::Integer16(9), XDataValue::String("later".into())];
        doc.get_entity_mut(corridor).unwrap().common_mut().extended_data.upsert_record(record.clone());
        let definition = corridor_edit::definition(&doc, corridor).unwrap();
        let rule = Crossfall { baseline: 0, region: 0, subassembly: part.value(), lines: [a.value(), b.value()] };
        assert_eq!(corridor_edit::change(&doc, corridor, &definition, Some(&[rule])).err(), Some(Refusal::RulesNotKnown));
        let change = corridor_edit::change(&doc, corridor, &definition, Some(&[])).unwrap();
        change.write(&mut doc).unwrap();
        assert_eq!(doc.get_entity(corridor).unwrap().common().extended_data.get_record(crossfall::APP), Some(&record));
    }

    fn corridor_data(doc: &Document, corridor: document::Handle) -> ToolsetEntity {
        let Some(EntityType::Extended(x)) = doc.get_entity(corridor) else { panic!("the corridor is in the drawing") };
        let ExtendedEntityData::Civil(data) = &x.data else { panic!("the corridor reads as one") };
        data.clone()
    }

    /// A road of 100 with a right lane 3.5 wide, and the corridor drawn.
    fn lane_road() -> (Document, document::Handle, document::Handle) {
        let mut doc = CadDocument::new();
        doc.version = DxfVersion::AC1032;
        let straight = [Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)];
        let alignment = add_alignment_with_curves(&mut doc, "Road", &straight, &[], None).unwrap();
        let level = [Vector2::new(0.0, 50.0), Vector2::new(100.0, 50.0)];
        let profile = add_profile(&mut doc, alignment, "Grade", &level, &[], None).unwrap();
        let assembly = add_assembly(&mut doc, "Section", Vector3::new(300.0, 0.0, 0.0), None).unwrap();
        let (lane, source) = strip("Lane", "3.5", "-0.07", &["ETW"]);
        let part = add_pkt_subassembly(&mut doc, assembly, "Lane", &source, &lane, PktSide::Right, &[], None).unwrap();
        let corridor = add_corridor(&mut doc, "Corridor", "B", "R", alignment, profile, assembly, None).unwrap();
        (Document::from(doc), corridor, part)
    }

    /// A 3D polyline through `points`, on `layer`, carrying the string name
    /// `name` when there is one.
    fn string_line(doc: &mut Document, points: &[(f64, f64, f64)], layer: &str, name: Option<&str>) -> document::Handle {
        let mut line = document::entities::Polyline3D::from_points(points.iter().map(|(x, y, z)| Vector3::new(*x, *y, *z)).collect());
        line.common.layer = layer.into();
        let h = doc.add_entity(EntityType::Polyline3D(Box::new(line))).unwrap();
        if let Some(name) = name {
            ocs_model::entities::dispatch::set_entity_xdata(doc, h, "StringName", Some(vec![document::xdata::XDataValue::String(name.into())]));
        }
        h
    }

    /// The right edge of the lane at each section drawn.
    fn edges(doc: &Document, corridor: document::Handle) -> Vec<f64> {
        let built = ocs_model::entities::corridor::rebuild_at(doc, corridor).unwrap();
        built.baselines[0].regions[0].sections.iter().map(|s| s.subassemblies[0].shape.points[1].offset).collect()
    }

    /// A width target that is erased: the corridor keeps its last shape and
    /// names it; a new line with the same string name is offered, never
    /// put in by itself; two are listed with nothing chosen, one that does
    /// not reach the road with that said; the chosen one goes in as one
    /// change. A vertex moved keeps the handle: nothing is missing.
    #[test]
    fn a_target_that_goes_is_named_and_what_can_take_its_place_is_offered() {
        use document::classes::aec::civil::{RegionTarget, TargetKind};
        use ocs_model::entities::corridor_crossfall::{self as crossfall, How, Named};
        use ocs_model::entities::corridor_edit;
        use ocs_model::entities::corridor_gone::{gone, offers, picked, swap, Gone, Use};
        let (mut doc, corridor, part) = lane_road();
        let edge = string_line(&mut doc, &[(-1.0, -6.0, 50.0), (101.0, -6.0, 50.0)], "EDGES", Some("EDGE-1"));
        let mut definition = corridor_edit::definition(&doc, corridor).unwrap().as_ref().clone();
        let target = RegionTarget { subassembly: part.value(), name: "TargetHA".into(), kind: TargetKind::Offset, objects: vec![edge.value()], farthest: false };
        definition.baselines[0].regions[0].targets.push(target);
        corridor_edit::change(&doc, corridor, &definition, None).unwrap().write(&mut doc).unwrap();
        let named = |text: &str| Named { how: How::StringName, text: text.into() };
        assert_eq!(crossfall::names_of_handle(&doc, corridor.value()), [(edge.value(), named("EDGE-1"))], "the name is kept while the line is there");
        let rebuilds = Rebuilds::default();
        assert!(matches!(rebuild_drawn(&rebuilds, &doc, corridor), Ok(Outcome::Rebuilt { .. })));
        assert!(edges(&doc, corridor).iter().all(|o| (o - 6.0).abs() < 1e-9));

        // A vertex moved keeps the handle: nothing is missing.
        let Some(EntityType::Polyline3D(line)) = doc.get_entity_mut(edge) else { panic!("the edge is a 3D polyline") };
        line.vertices[1].position.y = -6.5;
        assert!(gone(&doc, corridor).is_empty());
        assert!(matches!(rebuild_drawn(&rebuilds, &doc, corridor), Ok(Outcome::Rebuilt { .. })));
        let last = ocs_model::entities::corridor::shown(&doc, &corridor_data(&doc, corridor)).expect("drawn");

        // Erased: the corridor keeps its last shape and says what went.
        doc.remove_entity(edge);
        let went = Gone { handle: edge.value(), name: Some(named("EDGE-1")), uses: vec![(0, 0, part.value(), Use::Width)] };
        assert_eq!(gone(&doc, corridor), [went.clone()]);
        let Ok(Outcome::KeptLast { gone: said }) = rebuild_drawn(&rebuilds, &doc, corridor) else { panic!("the last shape is kept") };
        assert_eq!(said, [edge.value()]);
        let kept = ocs_model::entities::corridor::shown(&doc, &corridor_data(&doc, corridor)).expect("still drawn");
        assert!(std::sync::Arc::ptr_eq(&kept, &last) || *kept == *last, "as it was drawn last");
        assert!(offers(&doc, corridor)[0].candidates.is_empty() && offers(&doc, corridor)[0].chosen.is_none(), "nothing to offer yet");

        // A new line with the same name is offered, and not put in.
        let new = string_line(&mut doc, &[(-1.0, -7.0, 50.0), (101.0, -7.0, 50.0)], "EDGES", Some("EDGE-1"));
        let offered = offers(&doc, corridor);
        assert_eq!((offered.len(), &offered[0].gone, offered[0].chosen), (1, &went, Some(new.value())));
        let c = &offered[0].candidates[0];
        assert!((c.handle, c.reaches) == (new.value(), true) && (c.length - 102.0).abs() < 1e-9 && c.start == [-1.0, -7.0, 50.0], "{c:?}");
        assert_eq!(corridor_edit::definition(&doc, corridor).unwrap().baselines[0].regions[0].targets[0].objects, [edge.value()], "never switched");

        // Two with that name: both listed, nothing chosen; one far off does
        // not reach the road.
        let far = string_line(&mut doc, &[(200.0, -7.0, 50.0), (300.0, -7.0, 50.0)], "EDGES", Some("EDGE-1"));
        let offered = offers(&doc, corridor);
        assert_eq!(offered[0].chosen, None);
        let listed: Vec<(u64, bool)> = offered[0].candidates.iter().map(|c| (c.handle, c.reaches)).collect();
        assert_eq!(listed, [(new.value(), true), (far.value(), false)]);
        // A line picked is told the same way, by any name: one far off does
        // not reach the road either.
        let other = string_line(&mut doc, &[(200.0, -9.0, 50.0), (300.0, -9.0, 50.0)], "OTHER", None);
        let reach = |line: document::Handle| picked(&doc, corridor, edge.value(), line.value()).map(|c| c.reaches);
        assert_eq!((reach(new), reach(far), reach(other)), (Some(true), Some(false), Some(false)));

        // The chosen one goes in as one change; the corridor follows it.
        let now = corridor_edit::definition(&doc, corridor).unwrap();
        let (swapped, rules) = swap(&now, &crossfall::of_handle(&doc, corridor.value()), &[(edge.value(), new.value())]);
        corridor_edit::change(&doc, corridor, &swapped, Some(&rules)).unwrap().write(&mut doc).unwrap();
        assert!(gone(&doc, corridor).is_empty());
        assert!(matches!(rebuild_drawn(&rebuilds, &doc, corridor), Ok(Outcome::Rebuilt { .. })));
        assert!(edges(&doc, corridor).iter().all(|o| (o - 7.0).abs() < 1e-9));
        assert_eq!(crossfall::names_of_handle(&doc, corridor.value()), [(new.value(), named("EDGE-1"))]);
    }

    /// A crossfall string known by its layer alone: once erased, the one
    /// line on that layer that can carry levels is offered; a text and a
    /// flat polyline on it are not lines it can take.
    #[test]
    fn a_string_known_by_its_layer_alone_is_offered_when_it_is_the_only_one_there() {
        use ocs_model::entities::corridor_crossfall::{self as crossfall, Crossfall, How, Named};
        use ocs_model::entities::corridor_edit;
        use ocs_model::entities::corridor_gone::{gone, offers, Gone, Use};
        let (mut doc, corridor, part) = lane_road();
        let a = string_line(&mut doc, &[(-1.0, -2.0, 50.1), (101.0, -2.0, 50.1)], "STRINGS-A", None);
        let b = string_line(&mut doc, &[(-1.0, -6.0, 50.2), (101.0, -6.0, 50.2)], "0", Some("EOS"));
        let rule = Crossfall { baseline: 0, region: 0, subassembly: part.value(), lines: [a.value(), b.value()] };
        let definition = corridor_edit::definition(&doc, corridor).unwrap().as_ref().clone();
        corridor_edit::change(&doc, corridor, &definition, Some(&[rule])).unwrap().write(&mut doc).unwrap();
        let layer = Named { how: How::Layer, text: "STRINGS-A".into() };
        let mut names = crossfall::names_of_handle(&doc, corridor.value());
        names.sort_by_key(|n| n.0);
        assert_eq!(names, [(a.value(), layer.clone()), (b.value(), Named { how: How::StringName, text: "EOS".into() })]);

        doc.remove_entity(a);
        assert_eq!(gone(&doc, corridor), [Gone { handle: a.value(), name: Some(layer), uses: vec![(0, 0, part.value(), Use::Crossfall)] }]);
        let mut flat = document::entities::LwPolyline::new();
        flat.add_point(Vector2::new(-1.0, -2.5));
        flat.add_point(Vector2::new(101.0, -2.5));
        flat.common.layer = "STRINGS-A".into();
        doc.add_entity(EntityType::LwPolyline(flat)).unwrap();
        let mut words = document::entities::Text::new();
        words.common.layer = "STRINGS-A".into();
        doc.add_entity(EntityType::Text(Box::new(words))).unwrap();
        assert!(offers(&doc, corridor)[0].candidates.is_empty(), "neither can carry the levels");
        let new = string_line(&mut doc, &[(-1.0, -2.2, 50.1), (101.0, -2.2, 50.1)], "STRINGS-A", None);
        assert_eq!(offers(&doc, corridor)[0].chosen, Some(new.value()));
    }

    /// A target that names no object (a null handle, as a record may hold
    /// for a target not set) is not a line that went: the corridor is still
    /// rebuilt and nothing is said to be gone.
    #[test]
    fn a_null_handle_in_a_target_is_not_a_line_gone() {
        use document::classes::aec::civil::{RegionTarget, TargetKind};
        use ocs_model::entities::corridor_edit;
        use ocs_model::entities::corridor_gone::gone;
        let (mut doc, corridor, part) = lane_road();
        let edge = string_line(&mut doc, &[(-1.0, -6.0, 50.0), (101.0, -6.0, 50.0)], "EDGES", Some("EDGE-1"));
        let mut definition = corridor_edit::definition(&doc, corridor).unwrap().as_ref().clone();
        let target = |kind, objects| RegionTarget { subassembly: part.value(), name: "T".into(), kind, objects, farthest: false };
        definition.baselines[0].regions[0].targets = vec![target(TargetKind::Offset, vec![0, edge.value()]), target(TargetKind::Elevation, vec![0])];
        corridor_edit::change(&doc, corridor, &definition, None).unwrap().write(&mut doc).unwrap();
        assert!(corridor_edit::definition(&doc, corridor).unwrap().baselines[0].regions[0].targets[1].objects.contains(&0), "the record keeps the null");
        assert_eq!(gone(&doc, corridor), []);
        assert!(matches!(rebuild_drawn(&Rebuilds::default(), &doc, corridor), Ok(Outcome::Rebuilt { .. })));
    }

    /// A target set elsewhere (another program, or before names were kept)
    /// has no name on the corridor. The copy a save writes of a corridor
    /// rebuilt here gets them, so a line replaced in a later session is
    /// still offered by its name; a corridor not rebuilt is saved as it is.
    #[test]
    fn a_save_keeps_the_names_of_the_lines_a_rebuilt_corridor_follows() {
        use document::classes::aec::civil::{set_corridor_definition, RegionTarget, TargetKind};
        use ocs_model::entities::corridor_crossfall::{self as crossfall, How, Named};
        use ocs_model::entities::corridor_edit;
        use ocs_model::entities::corridor_write::write_drawn;
        let (mut doc, corridor, part) = lane_road();
        let edge = string_line(&mut doc, &[(-1.0, -6.0, 50.0), (101.0, -6.0, 50.0)], "EDGES", Some("EDGE-1"));
        let mut definition = corridor_edit::definition(&doc, corridor).unwrap().as_ref().clone();
        definition.baselines[0].regions[0].targets.push(RegionTarget { subassembly: part.value(), name: "TargetHA".into(), kind: TargetKind::Offset, objects: vec![edge.value()], farthest: false });
        set_corridor_definition(&mut doc, corridor, &definition).unwrap();
        assert_eq!(crossfall::names_of_handle(&doc, corridor.value()), [], "set elsewhere: no names");
        let mut untouched = doc.clone();
        let xdata = |d: &Document| d.get_entity(corridor).unwrap().common().extended_data.clone();
        let before = xdata(&untouched);
        assert_eq!(write_drawn(&mut untouched), []);
        assert_eq!(xdata(&untouched), before, "not rebuilt: saved as it is");
        let rebuilds = Rebuilds::default();
        assert!(matches!(rebuild_drawn(&rebuilds, &doc, corridor), Ok(Outcome::Rebuilt { .. })));
        let mut saved = doc.clone();
        assert_eq!(write_drawn(&mut saved), [corridor]);
        assert_eq!(crossfall::names_of_handle(&saved, corridor.value()), [(edge.value(), Named { how: How::StringName, text: "EDGE-1".into() })]);
        assert_eq!(crossfall::names_of_handle(&doc, corridor.value()), [], "the drawing itself is not touched");
    }
}
