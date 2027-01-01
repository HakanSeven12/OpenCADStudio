use super::rings::MAX_PIECES;
use super::*;

/// An infill keeps its group, outline and style. One kept before it had a
/// style reads with none, and a record's layer after the style is not one.
#[test]
fn an_infill_keeps_its_style_with_its_outline() {
    let at = |x: f64, y: f64| Vector3::new(x, y, 3.0);
    let infill = Infill { group: Handle::new(0x2A), boundary: vec![at(0.0, 0.0), at(5.0, 0.0), at(5.0, 5.0)], style: "Pad".into() };
    let read = |values: Vec<XDataValue>| {
        let mut entity = EntityType::Insert(Box::new(document::entities::Insert::new("A", Vector3::ZERO)));
        let mut data = document::xdata::ExtendedDataRecord::new(GRADING_APP);
        values.into_iter().for_each(|v| data.add_value(v));
        entity.common_mut().extended_data.add_record(data);
        infill_of(&entity).unwrap()
    };
    let mut values = infill_values(&infill);
    assert_eq!(read(values.clone()), infill);
    values.push(XDataValue::String("C-GRAD".into()));
    assert_eq!(read(values.clone()), infill);
    values.truncate(5);
    assert_eq!(read(values), Infill { style: String::new(), ..infill });
}

/// A group made in its site keeps its surfaces in its own record: turned
/// off, the automatic surface leaves it and the base stays.
#[test]
fn a_groups_record_takes_and_gives_back_its_surface() {
    ocs_model::entities::civil::use_surface_engine();
    let mut document = Document::new();
    let site = c3d::add_site(&mut document, "Site 1", "").unwrap();
    let group = c3d::create::add_grading_group_in_site(&mut document, "Pad", site).unwrap();
    let corners = [Vector3::new(0.0, 0.0, 1.0), Vector3::new(10.0, 0.0, 2.0), Vector3::new(0.0, 10.0, 3.0)];
    let [own, base] = ["Pad (1)", "Ground"].map(|n| c3d::create::add_tin_surface(&mut document, n, &corners, None).unwrap());
    assert_eq!(group_surfaces(&document, group), (None, None));
    set_group_surfaces(&mut document, group, Some(own), Some(base), TESSELLATION).unwrap();
    assert_eq!(group_surfaces(&document, group), (Some(own), Some(base)));
    assert!(document.entities().all(|e| values_of(e).is_none()), "no link beside the record");
    // The caller erases the surface through the drawing on screen.
    assert_eq!(clear_group_surface(&mut document, group, Some(base), true), Ok(Some(own)));
    assert_eq!(group_surfaces(&document, group), (None, Some(base)));
    assert!(document.get_entity(own).is_some());
    // On again: another surface, before the base.
    let next = c3d::create::add_tin_surface(&mut document, "Pad (2)", &corners, None).unwrap();
    set_group_surfaces(&mut document, group, Some(next), Some(base), TESSELLATION).unwrap();
    assert_eq!(group_surfaces(&document, group), (Some(next), Some(base)));
}

/// Detached from its group (#6259), the surface keeps its faces, and it
/// is built from its own definitions from then on: of an open footprint
/// alone, with a closed one, and with more definitions than 31.
#[test]
fn a_detached_surface_keeps_its_faces() {
    ocs_model::entities::civil::use_surface_engine();
    for pads in [0, 1, 6] {
        let mut document = Document::new();
        let site = c3d::add_site(&mut document, "Site 1", "").unwrap();
        let group = c3d::create::add_grading_group_in_site(&mut document, "Pad", site).unwrap();
        let corners = [Vector3::new(0.0, 0.0, 1.0), Vector3::new(10.0, 0.0, 2.0), Vector3::new(0.0, 10.0, 3.0)];
        let surface = c3d::create::add_tin_surface(&mut document, "Pad (1)", &corners, None).unwrap();
        let mut footprints = vec![vec![Vector3::new(0.0, -50.0, 5.0), Vector3::new(30.0, -50.0, 6.0), Vector3::new(45.0, -40.0, 6.0)]];
        for k in 0..pads {
            let x = 60.0 * f64::from(k);
            let ring = [(0.0, 0.0), (20.0, 0.0), (20.0, 15.0), (0.0, 15.0), (0.0, 0.0)];
            footprints.push(ring.map(|(dx, dy)| Vector3::new(x + dx, dy, 10.0)).to_vec());
        }
        for (k, points) in footprints.iter().enumerate() {
            let footprint = c3d::add_feature_line(&mut document, site, &format!("F{k}"), points, None).unwrap();
            let spec = Spec { target: Target::Distance(8.0), cut_grade: 0.5, fill_grade: 0.5, grade: -0.5, side: Side::Right, range: None };
            let link = Link { footprint, group, criteria: "Grade to Distance".into(), spec, grades: [false; 3], styles: Default::default(), anchor: None, kept: None };
            create(&mut document, link, "0").unwrap();
        }
        set_group_surfaces(&mut document, group, Some(surface), None, TESSELLATION).unwrap();
        let faces = |document: &Document| {
            let tin = document.get_entity(surface).and_then(tie::arch).and_then(|a| a.tin_surface()).unwrap();
            let shown = tin.triangles.iter().filter(|t| t.is_visible());
            shown.map(|t| t.vertices.map(|v| tin.vertices[v as usize].position)).collect::<Vec<_>>()
        };
        let area = |faces: &[[Vector3; 3]]| {
            let twice = |[a, b, c]: &[Vector3; 3]| ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs();
            faces.iter().map(twice).sum::<f64>() / 2.0
        };
        let before = faces(&document);
        assert!(before.len() > 3, "{pads}: {}", before.len());
        // Three points well inside each face.
        let inside: Vec<Vector3> = before.iter().flat_map(|&[a, b, c]| [a, b, c].map(|p| (a + b + c) * 0.2 + p * 0.4)).collect();
        assert_eq!(clear_group_surface(&mut document, group, None, false), Ok(Some(surface)));
        assert_eq!(faces(&document), before, "{pads} pads");
        let (definitions, auto) = document.get_entity(surface).and_then(tie::arch).and_then(|a| a.tin_definitions()).unwrap();
        // Built again from its definitions, a face of four points on one
        // circle may be cut along either diagonal: the ground is the same.
        c3d::set_tin_surface_definitions(&mut document, surface, &definitions, auto).unwrap();
        let after = faces(&document);
        assert!((area(&after) - area(&before)).abs() < 1e-6, "{pads} pads: {} {}", area(&after), area(&before));
        let plan: Vec<[f64; 2]> = inside.iter().map(|p| [p.x, p.y]).collect();
        for (p, z) in inside.iter().zip(surface_elevations(&document, surface, &plan)) {
            assert!(z.is_some_and(|z| (z - p.z).abs() < 1e-6), "{pads} pads: {p:?} {z:?}");
        }
        assert!(auto);
        assert_eq!(group_surfaces(&document, group).0, None);
        assert!(pads < 6 || definitions.len() > 31, "{}", definitions.len());
    }
}

/// A save gives a group without a site the drawing's one site, and
/// leaves it alone when there are two and nothing tells which.
#[test]
fn a_save_gives_a_group_the_drawings_only_site() {
    let site_of = |document: &Document, group: Handle| match document.objects.get(&group) {
        Some(document::objects::ObjectType::Civil(a)) => match a.grading_group() {
            Some(c3d::GradingGroupRecord::Group(g)) => g.parcel,
            _ => panic!("not a group"),
        },
        _ => panic!("not a civil record"),
    };
    for two in [false, true] {
        let mut document = Document::new();
        let site = c3d::add_site(&mut document, "Site 1", "").unwrap();
        if two {
            c3d::add_site(&mut document, "Site 2", "").unwrap();
        }
        let group = c3d::create::add_grading_group_named(&mut document, "Old").unwrap();
        write_real_gradings(&mut document);
        assert_eq!(site_of(&document, group), (!two).then_some(site.value()));
    }
}

/// A drawing without the infill's grading style keeps the infill as it is.
#[test]
fn an_infill_without_its_style_in_the_drawing_stays_a_block() {
    let mut document = Document::new();
    let group = c3d::create::add_grading_group_named(&mut document, "Group").unwrap();
    let at = |x: f64, y: f64| Vector3::new(x, y, 3.0);
    let infill = Infill { group, boundary: vec![at(0.0, 0.0), at(5.0, 0.0), at(5.0, 5.0)], style: "Pad".into() };
    let handle = place_infill(&mut document, &infill, "0").unwrap();
    assert_eq!(count_left_as_blocks(|| write_real_gradings(&mut document)).1, 1);
    assert_eq!(document.get_entity(handle).and_then(infill_of), Some(infill));
    // A write nobody counted, as an autosave's, adds nothing to the next.
    write_real_gradings(&mut document);
    assert_eq!(count_left_as_blocks(|| ()).1, 0);
    adopt_real_gradings(&mut document);
    assert!(document.get_entity(handle).is_some());
}

/// A quarter turn to the left round the origin and one back to the
/// right: on the circle, rising evenly, both ends kept once.
#[test]
fn the_arcs_of_a_face_ring_are_points_along_them() {
    let quarter = (std::f64::consts::FRAC_PI_2 / 4.0).tan();
    for (from, to, bulge) in [([2.0, 0.0, 1.0], [0.0, 2.0, 3.0], quarter), ([0.0, 2.0, 1.0], [2.0, 0.0, 3.0], -quarter)] {
        let points = ring_points(&[(from, bulge), (to, 0.0), ([0.0, 0.0, 0.0], 0.0), (from, 0.0)], 0.0, None);
        assert_eq!(points.len(), 29 + 3);
        assert!(points[..=29].iter().all(|p| (p.x.hypot(p.y) - 2.0).abs() < 1e-9 && p.x > -1e-9 && p.y > -1e-9));
        assert!(points[..=29].windows(2).all(|w| (w[1].z - w[0].z - 2.0 / 29.0).abs() < 1e-9));
        assert_eq!([points[29].x, points[29].y, points[29].z], to);
    }
}

/// A group's angle comes from the file: one next to nothing stays within
/// bounds.
#[test]
fn an_angle_next_to_nothing_cuts_no_endless_arc() {
    let ring = [([2.0, 0.0, 0.0], 1.0), ([-2.0, 0.0, 0.0], 0.0), ([0.0, 0.0, 0.0], 0.0)];
    assert!(ring_points_by(&ring, &[&ring], 0.0, 1e-300, None).len() <= MAX_PIECES as usize + 3);
}

/// Straight sides in even pieces, as many whole spacings as they hold;
/// the elevation runs evenly.
#[test]
fn the_straight_sides_of_a_face_ring_are_cut_by_the_spacing() {
    for (length, pieces) in [(25.0, 2), (20.0, 2), (50.0, 5), (9.0, 1)] {
        let points = ring_points(&[([0.0, 0.0, 0.0], 0.0), ([length, 0.0, 10.0], 0.0)], 10.0, None);
        assert_eq!(points.len(), pieces + 1);
        assert!(points.iter().all(|p| (p.z - p.x * 10.0 / length).abs() < 1e-9));
    }
}

/// A footprint through a roof (its ridge at x 10, 5 high): crossed on a
/// slope, right at the ridge's edge, and not where it only touches or
/// where the surface has a hole.
#[test]
fn a_footprint_crosses_its_surface_where_it_passes_through() {
    let v = |x: f64, y: f64, z: f64| ocs_tin::Vector3::new(x, y, z);
    let vertices = vec![v(0.0, -5.0, 0.0), v(10.0, -5.0, 5.0), v(20.0, -5.0, 0.0), v(0.0, 5.0, 0.0), v(10.0, 5.0, 5.0), v(20.0, 5.0, 0.0)];
    let triangles = vec![[0, 1, 4], [0, 4, 3], [1, 2, 5], [1, 5, 4]];
    let found = |points: &[[f64; 2]], drawn: &[bool], range| {
        let line: Vec<Vector3> = points.iter().map(|p| Vector3::new(p[0], 0.0, p[1])).collect();
        let cut = ocs_tin::TriangleCut::new(vertices.clone(), triangles.clone(), drawn).unwrap();
        crossings(&cut, &tie::segments(&line).0, range).into_iter().map(|(c, z)| ((c * 1e6).round() / 1e6, (z * 1e6).round() / 1e6)).collect::<Vec<_>>()
    };
    let whole = [true; 4];
    // Level at 2: through both slopes, x 4 and x 16.
    assert_eq!(found(&[[1.0, 2.0], [19.0, 2.0]], &whole, None), [(3.0, 2.0), (15.0, 2.0)]);
    assert_eq!(found(&[[1.0, 2.0], [19.0, 2.0]], &whole, Some((0.0, 10.0))), [(3.0, 2.0)]);
    // Through the ridge itself, and through a slope at a vertex of its own.
    assert_eq!(found(&[[0.0, 12.0], [20.0, -2.0]], &whole, None), [(10.0, 5.0)]);
    assert_eq!(found(&[[5.0, 0.0], [10.0, 5.0], [15.0, 10.0]], &whole, None), [(5.0, 5.0)]);
    // Only touching the ridge, or on the other side beyond a hole.
    assert!(found(&[[0.0, 5.0], [20.0, 5.0]], &whole, None).is_empty());
    assert!(found(&[[1.0, 2.0], [10.0, 2.0]], &[false, false, true, true], None).is_empty());
}

/// A record a grading is shown for comes back seen on save, whether the
/// grading still stands or went some other way; a copy of the grading is a
/// grading of its own and stays.
#[test]
fn a_record_shown_as_a_grading_is_saved_seen() {
    for removed in [false, true] {
        let mut document = Document::new();
        let site = c3d::add_site(&mut document, "Site 1", "").unwrap();
        let group = c3d::create::add_grading_group_in_site(&mut document, "Pad", site).unwrap();
        let points = [Vector3::new(0.0, 0.0, 5.0), Vector3::new(30.0, 0.0, 6.0)];
        let footprint = c3d::add_feature_line(&mut document, site, "F", &points, None).unwrap();
        // Two lines stand for the record and its daylight's feature line.
        let [grading, daylight] = [1.0, 2.0].map(|y| {
            let line = document::entities::Line::from_points(Vector3::new(0.0, y, 0.0), Vector3::new(9.0, y, 0.0));
            document.add_entity(EntityType::Line(line)).unwrap()
        });
        let spec = Spec { target: Target::Distance(8.0), cut_grade: 0.5, fill_grade: 0.5, grade: -0.5, side: Side::Right, range: None };
        let kept = c3d::create::GradingHandles { copy: Handle::NULL, grading, lines: vec![daylight] };
        let link = Link { footprint, group, criteria: "Grade to Distance".into(), spec, grades: [false; 3], styles: Default::default(), anchor: None, kept: Some(kept) };
        show_records(&mut document, vec![(link, "0".into())]);
        let hidden = |document: &Document| [grading, daylight].map(|h| document.get_entity(h).unwrap().common().invisible);
        assert_eq!(hidden(&document), [true, true]);
        let shown = members_of(&document, group)[0];
        assert!(kept_as_record(&document, shown));
        assert_eq!(delete(&mut document, shown), Err(KEPT_REFUSAL.into()));
        let mut copy = document.get_entity(shown).unwrap().clone();
        copy.common_mut().handle = Handle::NULL;
        let copy = document.add_entity(copy).unwrap();
        assert!(!kept_as_record(&document, copy));
        if removed {
            document.remove_entity(shown);
        }
        write_grading_records(&mut document);
        assert_eq!(hidden(&document), [false, false]);
        assert!(document.entities().all(|e| shown_as(e).is_none()) && !document.app_ids.contains(SHOWN_APP));
        assert_eq!(members_of(&document, group), [copy]);
        assert_eq!(document.get_entity(copy).and_then(link_of).unwrap().kept, None);
        let Some(EntityType::Insert(insert)) = document.get_entity(copy) else { panic!("not a reference") };
        assert!(document.block_records.get(&insert.block_name).is_some_and(|b| !b.entity_handles.is_empty()));
    }
}
