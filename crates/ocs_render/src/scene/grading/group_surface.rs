//! A grading group's surface: which one it is, its definitions, and building
//! it again from its gradings.

use super::*;

/// The settings the group's record keeps (description aside).
pub fn group_settings(document: &Document, group: Handle) -> Option<c3d::GradingGroupSettings> {
    match document.objects.get(&group) {
        Some(document::objects::ObjectType::Civil(a)) => match a.grading_group()? {
            c3d::GradingGroupRecord::Group(g) => g.settings,
            _ => None,
        },
        _ => None,
    }
}

/// The group's automatic surface and its volume base surface.
pub fn group_surfaces(document: &Document, group: Handle) -> (Option<Handle>, Option<Handle>) {
    let (mut surface, mut base, mut listed) = (None, None, None);
    for e in document.entities() {
        let Some(values) = values_of(e) else { continue };
        match values {
            [XDataValue::String(kind), XDataValue::Handle(g), XDataValue::Handle(b), ..] if kind == GROUP_SURFACE && *g == group => {
                surface = Some(e.common().handle);
                base = (*b != Handle::NULL).then_some(*b);
            }
            [XDataValue::String(kind), groups @ ..] if kind == GROUP_BASE && groups.contains(&XDataValue::Handle(group)) => {
                listed = Some(e.common().handle);
            }
            _ => {}
        }
    }
    // A group no link speaks for keeps its surfaces in its record.
    let (surface, base) = if surface.is_some() || listed.is_some() { (surface, base.or(listed)) } else { (record_surface(document, group), record_base(document, group)) };
    let base = base.filter(|b| document.get_entity(*b).is_some());
    (surface, base)
}

/// The volume base surface the group's own record keeps: the TIN surface it
/// references that is not made from its gradings.
fn record_base(document: &Document, group: Handle) -> Option<Handle> {
    let Some(document::objects::ObjectType::Civil(a)) = document.objects.get(&group) else { return None };
    let c3d::GradingGroupRecord::Group(g) = a.grading_group()? else { return None };
    let tin = |h: &Handle| document.get_entity(*h).and_then(tie::arch).is_some_and(|a| a.dxf_name == "AECC_TIN_SURFACE");
    match g.settings.as_ref().and_then(|s| s.volume_base) {
        Some(false) => return None,
        // The record's last reference is its base.
        Some(true) => return g.references.last().map(|h| Handle::new(*h)).filter(tin),
        None => {}
    }
    let own = record_surface(document, group);
    g.references
        .iter()
        .map(|h| Handle::new(*h))
        .filter(|h| Some(*h) != own)
        .find(tin)
}

/// Links `surface` to `group` as its automatic surface (and `base` as its
/// volume base surface), then builds it from the group's members.
pub fn set_group_surfaces(
    document: &mut Document,
    group: Handle,
    surface: Option<Handle>,
    base: Option<Handle>,
    tessellation: (f64, f64),
) -> Result<(), String> {
    // A group whose record keeps its automatic surface, or that no link
    // speaks for, keeps its surfaces in its own record, the automatic
    // surface made from the group (measured: turned off, it is deleted or
    // kept as a surface of its own and the base stays; turned on again, a
    // new surface).
    let own = record_surface(document, group);
    let recorded = own.filter(|_| surface.is_none());
    let linked = document.entities().filter_map(values_of).any(|v| match v {
        [XDataValue::String(k), XDataValue::Handle(g), ..] if k == GROUP_SURFACE => *g == group,
        [XDataValue::String(k), groups @ ..] if k == GROUP_BASE => groups.contains(&XDataValue::Handle(group)),
        _ => false,
    });
    let switches = group_settings(document, group).and_then(|s| s.automatic_surface).filter(|_| own.is_some() || !linked);
    let kind_on = |document: &Document, h: Handle| {
        document.get_entity(h).and_then(values_of).and_then(|v| match v.first() {
            Some(XDataValue::String(k)) => Some(k.clone()),
            _ => None,
        })
    };
    if let Some(s) = surface {
        tie::arch(document.get_entity(s).ok_or("the surface is gone")?)
            .filter(|a| a.dxf_name == "AECC_TIN_SURFACE")
            .ok_or("the surface is not a TIN surface")?;
        let (own, _) = group_surfaces(document, group);
        if kind_on(document, s).is_some() && own != Some(s) {
            return Err("the surface already belongs to another grading group".into());
        }
    }
    if let Some(b) = base {
        engine_tin(document, b).ok_or("the base is not a surface")?;
        if surface.is_none() && (recorded == Some(b) || kind_on(document, b).is_some_and(|k| k != GROUP_BASE)) {
            return Err("the base surface is the surface of a grading group".into());
        }
    }
    // Unlink what the group had: a link left behind would speak before the
    // record.
    let linked: Vec<(Handle, Vec<XDataValue>)> = document
        .entities()
        .filter_map(|e| Some((e.common().handle, values_of(e)?.to_vec())))
        .collect();
    for (h, values) in linked {
        match values.first() {
            Some(XDataValue::String(k)) if k == GROUP_SURFACE && values.get(1) == Some(&XDataValue::Handle(group)) => {
                crate::entities::dispatch::set_entity_xdata(document, h, GRADING_APP, None);
            }
            Some(XDataValue::String(k)) if k == GROUP_BASE && values.contains(&XDataValue::Handle(group)) => {
                let kept: Vec<XDataValue> = values.into_iter().filter(|v| *v != XDataValue::Handle(group)).collect();
                crate::entities::dispatch::set_entity_xdata(document, h, GRADING_APP, (kept.len() > 1).then_some(kept));
            }
            _ => {}
        }
    }
    if let Some(on) = switches {
        if let Some(s) = surface.filter(|s| Some(*s) != own) {
            c3d::create::set_tin_surface_grading_group(document, s, group).map_err(tie::refused)?;
        }
        if surface != own || on != surface.is_some() || base != record_base(document, group) {
            c3d::create::set_grading_group_surfaces(document, group, surface, base).map_err(tie::refused)?;
        }
        // A surface another one takes the place of; one only turned off is
        // the caller's to erase or keep.
        if let Some(old) = own.filter(|o| surface.is_some_and(|s| s != *o)) {
            document.remove_entity(old);
        }
        // The base is not one of the surface's definitions.
        return if surface.is_some() && surface != own { rebuild(document, group).map(|_| ()) } else { Ok(()) };
    }
    match (surface, base) {
        (Some(s), b) => {
            let values = vec![
                XDataValue::String(GROUP_SURFACE.into()),
                XDataValue::Handle(group),
                XDataValue::Handle(b.unwrap_or(Handle::NULL)),
                XDataValue::Real(tessellation.0),
                XDataValue::Real(tessellation.1),
            ];
            crate::entities::dispatch::set_entity_xdata(document, s, GRADING_APP, Some(values));
        }
        (None, Some(b)) => {
            let mut values = document
                .get_entity(b)
                .and_then(values_of)
                .map(<[XDataValue]>::to_vec)
                .unwrap_or_else(|| vec![XDataValue::String(GROUP_BASE.into())]);
            values.push(XDataValue::Handle(group));
            crate::entities::dispatch::set_entity_xdata(document, b, GRADING_APP, Some(values));
        }
        (None, None) => {}
    }
    rebuild(document, group).map(|_| ())
}

/// Takes the group's surface away, keeping its volume base surface `base`,
/// and returns the surface: for the caller to erase (`delete`), or kept as
/// a surface of its own built from the gradings' lines (a surface the
/// group's record keeps as made from the group gets the group's
/// definitions in place of its grading group one).
pub fn clear_group_surface(document: &mut Document, group: Handle, base: Option<Handle>, delete: bool) -> Result<Option<Handle>, String> {
    let (surface, _) = group_surfaces(document, group);
    if let Some(s) = surface.filter(|s| !delete && record_surface(document, group) == Some(*s)) {
        // Measured: the detached surface is still rebuilt automatically.
        let (definitions, auto) = match detached_definitions(document, group) {
            Some(d) => (d, true),
            None => (group_definitions(document, group), false),
        };
        // Measured: the triangles stay as they are (1907 before and after);
        // the definitions build them again only on a rebuild.
        let kept = document.get_entity(s).and_then(tie::arch).and_then(|a| a.tin_surface());
        c3d::set_tin_surface_definitions(document, s, &definitions, auto).map_err(tie::refused)?;
        if let Some(tin) = kept.filter(|t| !t.triangles.is_empty()) {
            c3d::create::set_tin_surface_stored_triangles(document, s, &tin).map_err(tie::refused)?;
        }
        ocs_model::entities::civil::refresh_elevation_ranges(document, s);
    }
    set_group_surfaces(document, group, None, base, TESSELLATION)?;
    Ok(surface)
}

/// The definitions of the group's surface: the surface tie's for the
/// gradings (footprints, target lines and projections as breaklines, each
/// graded area shown), then each infill's boundary as a breakline and an
/// area shown.
fn group_definitions(document: &Document, group: Handle) -> Vec<c3d::TinDefinition> {
    definitions_with(document, group, &[], Vec::new(), &[], None)
}

/// [`group_definitions`] with the gradings `records` describe (the
/// group's gradings the drawing keeps as its own records); with the
/// records' `projections`, in the form of a detached surface (see
/// [`tie::detached_definitions`]).
fn definitions_with(document: &Document, group: Handle, records: &[Link], faces: Vec<Vec<Vec<Vector3>>>, taken: &[Handle], projections: Option<Vec<tie::ProjectedString>>) -> Vec<c3d::TinDefinition> {
    let mut graded = tie::Tie::default();
    let mut infills = Vec::new();
    for link in records {
        if let Ok(g) = work_out(document, link) {
            graded.strings.extend(g.strings().strings);
        }
    }
    // A record already brought in (by its faces or worked out) is not a
    // second time as a member.
    for member in members_of(document, group).into_iter().filter(|m| !taken.contains(m)) {
        let Some(entity) = document.get_entity(member) else { continue };
        if let Some(link) = link_of(entity) {
            if let Ok(g) = work_out(document, &link) {
                graded.strings.extend(g.strings().strings);
            }
        } else if let Some(infill) = infill_of(entity) {
            let mut ring = infill.boundary;
            ring.push(ring[0]);
            infills.push(ring);
        }
    }
    // The faces the records keep go in with the tie's areas: the first
    // bounds the surface, the rest show in one boundary (a surface holds
    // 31 definitions at most).
    let detached = projections.is_some();
    let mut out = match projections {
        Some(p) => tie::detached_definitions(&graded, faces, p),
        None => tie::surface_definitions_with(&graded, faces),
    };
    let lines = |polylines: Vec<Vec<Vector3>>| c3d::TinLines {
        objects: 0,
        polylines,
        mid_ordinate: 1.0,
        maximum_distance: 0.0,
        weeding_distance: 0.0,
        weeding_angle: 0.0,
    };
    let definition = |operation, name: &str| c3d::TinDefinition {
        operation,
        id: [0; 16],
        texts: vec![name.into()],
        sources: Vec::new(),
    };
    // Looked for only when an infill takes them: every site is searched.
    let site = if infills.is_empty() { Vec::new() } else { site_lines(document, group) };
    for ring in infills {
        // The site's lines inside the area go in with its outline (measured:
        // a feature line lying inside a pad's top is a breakline of the
        // infill there and its inner end a point of it, i1).
        let mut breaklines = vec![ring.clone()];
        breaklines.extend(site.iter().filter(|s| tie::inside_ring(&ring, (s[0] + s[1]) * 0.5)).cloned());
        out.push(definition(c3d::TinOperation::Breaklines(c3d::TinBreaklineType::Standard, lines(breaklines)), if detached { "Boundary" } else { "Infill" }));
        let shown = out.iter().filter(|d| matches!(d.operation, c3d::TinOperation::Boundary { boundary_type: c3d::TinBoundaryType::Outer | c3d::TinBoundaryType::Show, .. })).count();
        let boundary_type = if shown > 0 { c3d::TinBoundaryType::Show } else { c3d::TinBoundaryType::Outer };
        // Measured, a detached surface: an infill's area is one more
        // secondary boundary.
        let name = match (detached, shown) {
            (false, _) => "Infill area".to_string(),
            (true, 0) => "Outer Boundary".into(),
            (true, k) => format!("Secondary Boundary: {}", k + 1),
        };
        out.push(definition(c3d::TinOperation::Boundary { boundary_type, non_destructive: detached, lines: lines(vec![ring]) }, &name));
    }
    if detached {
        out.iter_mut().for_each(tie::as_detached);
    }
    // Lines first: a line brought in after a boundary swaps edges of the
    // triangles it has hidden and shows them again.
    out.sort_by_key(|d| matches!(d.operation, c3d::TinOperation::Boundary { .. }));
    out
}

/// Builds the group's surface again from its members, when it has one.
pub fn rebuild_group_surface(document: &mut Document, group: Handle) -> Result<(), String> {
    rebuild(document, group).map(|_| ())
}

/// Builds the group's surface again from its members, when it has one.
/// Returns the surface.
pub(super) fn rebuild(document: &mut Document, group: Handle) -> Result<Option<Handle>, String> {
    if record_surface(document, group).is_some() {
        return rebuild_record_surface(document, group);
    }
    let (Some(surface), _) = group_surfaces(document, group) else { return Ok(None) };
    let definitions = group_definitions(document, group);
    c3d::set_tin_surface_definitions(document, surface, &definitions, false).map_err(tie::refused)?;
    ocs_model::entities::civil::refresh_elevation_ranges(document, surface);
    Ok(Some(surface))
}

/// The surface the group's own record keeps as made from its gradings
/// (its one definition is the grading group, with the group as source).
fn record_surface(document: &Document, group: Handle) -> Option<Handle> {
    let Some(document::objects::ObjectType::Civil(a)) = document.objects.get(&group) else { return None };
    let c3d::GradingGroupRecord::Group(g) = a.grading_group()? else { return None };
    g.references.iter().map(|h| Handle::new(*h)).find(|h| {
        document.get_entity(*h).and_then(tie::arch).and_then(|a| a.tin_definitions()).is_some_and(|(d, _)| {
            matches!(d.as_slice(), [c3d::TinDefinition { operation: c3d::TinOperation::GradingGroup, sources, .. }] if *sources == [group.value()])
        })
    })
}

/// Builds the surface the group's record keeps (see [`record_surface`])
/// again from all its gradings: each record by the faces it keeps, these
/// tools' own gradings worked out.
/// Left as it is, with a notice (see [`take_notice`]), when a record's
/// faces cannot be read either.
fn rebuild_record_surface(document: &mut Document, group: Handle) -> Result<Option<Handle>, String> {
    let Some(surface) = record_surface(document, group) else { return Ok(None) };
    // Read from the drawing as a save writes it: these tools' gradings as
    // records, so the faces of the records they meet are the ones they
    // leave (measured: a grading graded inside a closed footprint puts its
    // start on the footprint's face, s1, and the face's sides are cut from
    // there).
    let mut written = document.clone();
    // The infills stay references: the surface takes their areas from them.
    write_grading_records(&mut written);
    let definitions = match record_definitions(&written, group) {
        Some(d) => d,
        None => return Ok(None),
    };
    // A surface the record cannot hold leaves the grading made and the
    // surface as it was, with the reason.
    if c3d::create::set_tin_surface_triangles(document, surface, &definitions).is_err() {
        NOTICE.with(|n| *n.borrow_mut() = Some("The grading group's surface is not built again: its surface cannot hold all its faces.".into()));
        return Ok(None);
    }
    ocs_model::entities::civil::refresh_elevation_ranges(document, surface);
    Ok(Some(surface))
}

/// The definitions [`rebuild_record_surface`] builds the group's surface
/// from; `None` (with a notice) when a record's faces cannot be read and
/// it cannot be worked out either.
fn record_definitions(document: &Document, group: Handle) -> Option<Vec<c3d::TinDefinition>> {
    let RecordParts { records, faces, taken, mut order, .. } = record_parts(document, group)?;
    let mut definitions = definitions_with(document, group, &records, faces, &taken, None);
    // The faces' points go in first, in the order the application adds
    // them, so a tie between two diagonals falls as there: of four points
    // on one circle, the last one in keeps the triangle it lies on.
    let mut seen = std::collections::HashSet::new();
    order.retain(|p: &Vector3| seen.insert((p.x.to_bits(), p.y.to_bits())));
    if !order.is_empty() && !definitions.is_empty() {
        // Each added in turn (a first definition of points is triangulated
        // in one pass, which settles such ties otherwise): after a line
        // definition with no lines.
        let none = c3d::TinLines { objects: 0, polylines: Vec::new(), mid_ordinate: 1.0, maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 };
        definitions.splice(
            0..0,
            [
                c3d::TinDefinition { operation: c3d::TinOperation::Breaklines(c3d::TinBreaklineType::Standard, none), id: [0; 16], texts: vec!["Face points".into()], sources: Vec::new() },
                c3d::TinDefinition { operation: c3d::TinOperation::AddPoints(order), id: [0; 16], texts: Vec::new(), sources: Vec::new() },
            ],
        );
    }
    Some(definitions)
}

/// The definitions the group's surface keeps once it is detached from the
/// group (see [`tie::detached_definitions`]): the faces [`rebuild_record_surface`]
/// builds it from, as lines and boundaries alone. `None` as there.
fn detached_definitions(document: &Document, group: Handle) -> Option<Vec<c3d::TinDefinition>> {
    let mut written = document.clone();
    write_grading_records(&mut written);
    let RecordParts { records, faces, taken, projections, .. } = record_parts(&written, group)?;
    Some(definitions_with(&written, group, &records, faces, &taken, Some(projections)))
}

/// What a group's surface is built from: the gradings worked out
/// (`records`), each record's face rings (`faces`) and projections, the
/// gradings brought in either way (`taken`) and the faces' points in the
/// order the application adds them.
struct RecordParts {
    records: Vec<Link>,
    faces: Vec<Vec<Vec<Vector3>>>,
    taken: Vec<Handle>,
    order: Vec<Vector3>,
    projections: Vec<tie::ProjectedString>,
}

fn record_parts(document: &Document, group: Handle) -> Option<RecordParts> {
    let Some(document::objects::ObjectType::Civil(a)) = document.objects.get(&group) else { return None };
    let Some(c3d::GradingGroupRecord::Group(g)) = a.grading_group() else { return None };
    let (mut records, mut faces, mut taken) = (Vec::new(), Vec::new(), Vec::new());
    let (mut order, mut split, mut projections) = (Vec::new(), Vec::new(), Vec::new());
    let (spacing, angle) = tessellation_of(document, group);
    for h in g.references.iter().map(|h| Handle::new(*h)).filter(|h| document.get_entity(*h).and_then(tie::arch).is_some_and(|a| a.dxf_name == "AECC_GRADING")) {
        // The faces the record keeps (measured: the application builds the
        // surface from those, each side cut in even pieces near the group's
        // spacing, its arcs in short chords; a record's own daylight
        // stands, also one older than its footprint); worked out only
        // where the record gives none.
        taken.push(h);
        let rings = c3d::create::grading_face_rings(document, h);
        if let Some(rings) = rings.as_ref().filter(|r| !r.is_empty()) {
            // Two nodes and the first again bound a face only by an arc.
            let bounds = |r: &&Vec<([f64; 3], f64)>| r.len() > 3 || r.iter().any(|(_, bulge)| *bulge != 0.0);
            let frame = Frame::of(document, h);
            let kept: Vec<&Vec<([f64; 3], f64)>> = rings.iter().filter(bounds).collect();
            let all: Vec<&[([f64; 3], f64)]> = kept.iter().map(|r| r.as_slice()).collect();
            let points: Vec<Vec<Vector3>> = kept.iter().map(|r| ring_points_by(r, &all, spacing, angle, frame.as_ref())).collect();
            put_in_order(&kept, &points, frame.as_ref(), &mut order, &mut split);
            projections.push(projections_of(&points, frame.as_ref()));
            faces.push(points);
            continue;
        }
        match made_link(document, h).map(|r| r.1).filter(|l| work_out(document, l).is_ok()) {
            Some(link) => records.push(link),
            // Read, without a face of its own.
            None if rings.is_some() => {}
            None => {
                NOTICE.with(|n| *n.borrow_mut() = Some("The grading group's surface is not built again: it holds gradings these tools cannot work out.".into()));
                return None;
            }
        }
    }
    order.extend(split);
    Some(RecordParts { records, faces, taken, order, projections })
}

/// A record's projections, read from its face rings (`points`): the ones
/// its rings run along from the footprint out (its end and corner
/// projections, measured: "Legs"), and from every other point of its rings
/// off the footprint, the line square back to the footprint point there.
fn projections_of(points: &[Vec<Vector3>], frame: Option<&Frame>) -> (Vec<[Vector3; 2]>, Vec<[Vector3; 2]>) {
    let Some(frame) = frame else { return (Vec::new(), Vec::new()) };
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) <= 1e-6 * (1.0 + a[0].abs().max(a[1].abs()));
    let on = |p: &Vector3| near(frame.foot([p.x, p.y]), [p.x, p.y]);
    let same = |l: &[Vector3; 2], m: &[Vector3; 2]| near([l[0].x, l[0].y], [m[0].x, m[0].y]) && near([l[1].x, l[1].y], [m[1].x, m[1].y]);
    let mut legs: Vec<[Vector3; 2]> = Vec::new();
    for w in points.iter().flat_map(|r| r.windows(2)) {
        let leg = match (on(&w[0]), on(&w[1])) {
            (true, false) => [w[0], w[1]],
            (false, true) => [w[1], w[0]],
            _ => continue,
        };
        if !legs.iter().any(|l| same(l, &leg)) {
            legs.push(leg);
        }
    }
    let footprint: Vec<Vector3> = points.iter().flatten().copied().filter(|p| on(p)).collect();
    let mut others: Vec<[Vector3; 2]> = Vec::new();
    for d in points.iter().flatten().filter(|p| !on(p)) {
        let foot = frame.foot([d.x, d.y]);
        let Some(f) = footprint.iter().find(|f| near([f.x, f.y], foot)) else { continue };
        let line = [*f, *d];
        if !legs.iter().chain(&others).any(|l| same(l, &line)) {
            others.push(line);
        }
    }
    (legs, others)
}

/// Puts a grading's face points (`points`, of its `rings`) in the order the
/// application adds them to the group's surface (measured, i1 and s1): the
/// footprint's nodes along it, each with the daylight nodes square to it
/// (the incoming side's first); then ring by ring its other nodes and its
/// pieces along the footprint, each footprint piece before the daylight
/// piece across from it; one grading after another. A node two of its
/// rings share comes in after every grading (`split`).
// ponytail: the application adds some gradings' pieces in a later pass
// (s1: past the first 430 points), and the shared nodes' order among
// themselves is not known (v3, v4); neither is matched.
fn put_in_order(rings: &[&Vec<([f64; 3], f64)>], points: &[Vec<Vector3>], frame: Option<&Frame>, order: &mut Vec<Vector3>, split: &mut Vec<Vector3>) {
    let node = |r: &Vec<([f64; 3], f64)>, x: f64, y: f64| r.iter().any(|(q, _)| q[0] == x && q[1] == y);
    let shared = |x: f64, y: f64| rings.iter().filter(|o| node(o, x, y)).count() > 1;
    let at = |p: &[f64; 3]| Vector3::new(p[0], p[1], p[2]);
    let footprint: &[[f64; 2]] = frame.map_or(&[], |f| &f.footprint);
    // Station along the footprint and the side end a point lies square to
    // (0 none, 1 a side's end, 2 a side's start); the nearest point when
    // none is square to it.
    let lengths: Vec<f64> = footprint.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).collect();
    let total: f64 = lengths.iter().sum();
    let station = |x: f64, y: f64| -> (f64, u8, f64) {
        let (mut best, mut start) = (None::<(bool, f64, f64, u8)>, 0.0);
        for (k, w) in footprint.windows(2).enumerate() {
            let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let l = lengths[k];
            if l > 0.0 {
                let t = ((x - w[0][0]) * dx + (y - w[0][1]) * dy) / (l * l);
                let square = (-1e-9..=1.0 + 1e-9).contains(&t);
                let tc = t.clamp(0.0, 1.0);
                let d = (w[0][0] + dx * tc - x).hypot(w[0][1] + dy * tc - y);
                let end = if !square { 0 } else if tc >= 1.0 - 1e-9 { 1 } else if tc <= 1e-9 { 2 } else { 0 };
                let better = match best {
                    None => true,
                    Some((sq, bd, _, _)) => (square && !sq) || (square == sq && d < bd - 1e-9),
                };
                if better {
                    best = Some((square, d, start + l * tc, end));
                }
            }
            start += l;
        }
        best.map_or((0.0, 0, f64::INFINITY), |(_, d, s, e)| (s, e, d))
    };
    let vertex = |x: f64, y: f64| footprint.iter().any(|v| (v[0] - x).hypot(v[1] - y) < 1e-9);
    let closed = footprint.len() > 2 && footprint.first() == footprint.last();
    // The footprint's nodes with their daylight nodes.
    let mut first: Vec<(f64, u8, usize, Vector3)> = Vec::new();
    let mut taken: Vec<(f64, f64)> = Vec::new();
    for r in rings {
        for (p, _) in r.iter() {
            if taken.contains(&(p[0], p[1])) {
                continue;
            }
            if shared(p[0], p[1]) {
                taken.push((p[0], p[1]));
                split.push(at(p));
                continue;
            }
            let (s, end, d) = station(p[0], p[1]);
            let kind = if vertex(p[0], p[1]) && d < 1e-9 {
                0
            } else if end != 0 {
                end
            } else {
                continue;
            };
            // The footprint's start is its first node, not its last.
            let s = if closed && kind == 0 && (s - total).abs() < 1e-9 { 0.0 } else { s };
            taken.push((p[0], p[1]));
            first.push((s, kind, first.len(), at(p)));
        }
    }
    first.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    order.extend(first.into_iter().map(|f| f.3));
    for (r, ps) in rings.iter().zip(points) {
        for (p, _) in r.iter() {
            if !taken.contains(&(p[0], p[1])) {
                taken.push((p[0], p[1]));
                order.push(at(p));
            }
        }
        let pieces: Vec<&Vector3> = ps.iter().filter(|q| !node(r, q.x, q.y)).collect();
        if footprint.len() < 2 {
            order.extend(pieces.into_iter().copied());
            continue;
        }
        // Along the footprint from where the ring's run on it starts.
        let on = |q: &Vector3| station(q.x, q.y).2 < 1e-9;
        let mut runs: Vec<f64> = ps.iter().filter(|q| on(q)).map(|q| station(q.x, q.y).0).collect();
        runs.sort_by(f64::total_cmp);
        let begin = match (closed, runs.first(), runs.last()) {
            (true, Some(&low), Some(&high)) => {
                let mut gap = (total - high + low, low);
                for w in runs.windows(2) {
                    if w[1] - w[0] > gap.0 {
                        gap = (w[1] - w[0], w[1]);
                    }
                }
                gap.1
            }
            _ => 0.0,
        };
        let mut keyed: Vec<(f64, u8, usize, Vector3)> = pieces
            .iter()
            .enumerate()
            .map(|(i, q)| {
                let (s, _, d) = station(q.x, q.y);
                let s = if closed { (s - begin).rem_euclid(total) } else { s };
                (s, u8::from(d >= 1e-9), i, **q)
            })
            .collect();
        keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        order.extend(keyed.into_iter().map(|k| k.3));
    }
}
