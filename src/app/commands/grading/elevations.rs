//! The Grading Elevation Editor: the elevation points of a feature line.

use super::*;

/// The station along the line nearest plan point `p` and the line's
/// elevation there (`vertices` with their stations).
fn elevation_station_at(vertices: &[(f64, c3d::FeatureLineVertex)], p: [f64; 2]) -> Option<(f64, f64)> {
    let mut best: Option<(f64, f64, f64)> = None;
    for w in vertices.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        let run = b.0 - a.0;
        if run <= 1e-12 {
            continue;
        }
        // The fraction along the segment of the nearest point (arcs by
        // their sweep).
        let f = segment_fraction(&a.1, &b.1, p);
        let q = segment_split(&a.1, &b.1, f).0;
        let d = (q[0] - p[0]).hypot(q[1] - p[1]);
        if best.is_none_or(|x| d < x.0) {
            best = Some((d, a.0 + run * f, a.1.point.z + (b.1.point.z - a.1.point.z) * f));
        }
    }
    best.map(|b| (b.1, b.2))
}

/// The fraction along segment `a`→`b` nearest plan point `p`.
fn segment_fraction(a: &c3d::FeatureLineVertex, b: &c3d::FeatureLineVertex, p: [f64; 2]) -> f64 {
    let (ax, ay, bx, by) = (a.point.x, a.point.y, b.point.x, b.point.y);
    let sweep = 4.0 * a.bulge.atan();
    if sweep.abs() < 1e-12 {
        let (dx, dy) = (bx - ax, by - ay);
        let len = dx * dx + dy * dy;
        return if len < 1e-24 { 0.0 } else { (((p[0] - ax) * dx + (p[1] - ay) * dy) / len).clamp(0.0, 1.0) };
    }
    let (c, _) = arc_centre(a, b);
    let start = (ay - c[1]).atan2(ax - c[0]);
    let mut t = (p[1] - c[1]).atan2(p[0] - c[0]) - start;
    // Turned the way the arc runs, in [0, 2π).
    t = (t * sweep.signum()).rem_euclid(std::f64::consts::TAU);
    let f = t / sweep.abs();
    if f <= 1.0 {
        f
    } else if (f - 1.0) * sweep.abs() < std::f64::consts::TAU - t {
        1.0
    } else {
        0.0
    }
}

/// The centre and radius of the arc on segment `a`→`b`.
fn arc_centre(a: &c3d::FeatureLineVertex, b: &c3d::FeatureLineVertex) -> ([f64; 2], f64) {
    let (dx, dy) = (b.point.x - a.point.x, b.point.y - a.point.y);
    let chord = dx.hypot(dy);
    let sweep = 4.0 * a.bulge.atan();
    let r = chord / (2.0 * (sweep / 2.0).sin());
    let h = r * (sweep / 2.0).cos();
    let (mx, my) = ((a.point.x + b.point.x) / 2.0, (a.point.y + b.point.y) / 2.0);
    // The centre lies left of the chord for a counter-clockwise arc.
    ([mx - dy / chord * h, my + dx / chord * h], r.abs())
}

/// The plan point at fraction `f` along segment `a`→`b` and the bulges of
/// the two segments it splits the segment into.
fn segment_split(a: &c3d::FeatureLineVertex, b: &c3d::FeatureLineVertex, f: f64) -> ([f64; 2], f64, f64) {
    let sweep = 4.0 * a.bulge.atan();
    if sweep.abs() < 1e-12 {
        return ([a.point.x + (b.point.x - a.point.x) * f, a.point.y + (b.point.y - a.point.y) * f], 0.0, 0.0);
    }
    let (c, r) = arc_centre(a, b);
    let t = (a.point.y - c[1]).atan2(a.point.x - c[0]) + sweep * f;
    ([c[0] + r * t.cos(), c[1] + r * t.sin()], (sweep * f / 4.0).tan(), (sweep * (1.0 - f) / 4.0).tan())
}

impl OpenCADStudio {
    /// GRADINGELEVEDITOR: "Select object:" (measured), then the pallet.
    pub(in crate::app) fn start_elevation_editor(&mut self) {
        let i = self.active_tab;
        self.run_grading_command(i, Box::new(GradingPickCommand::new("elevations")));
    }

    /// The Grading Elevation Editor over feature line `feature`.
    pub(super) fn open_elevation_editor(&mut self, feature: Handle) {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        if c3d::feature_line_vertices(doc, feature).is_none() {
            return self.command_line.push_error(&crate::t!("The object is not a feature line whose elevations can be edited."));
        }
        // Measured: 1.000m to start with.
        let one = self.length_text(1.0);
        let e = &mut self.dialogs.grading_dialogs.elevations;
        e.open = true;
        e.feature = Some(feature.value());
        e.selected.clear();
        e.edits.clear();
        e.raise_lower = None;
        if e.increment.is_empty() {
            e.increment = one;
        }
        self.show_grading_editor(PanelId::GradingElevationEditor);
        self.elevation_marks();
    }

    /// The feature's vertices with their stations along it.
    fn elevation_vertices(&self) -> Option<(Handle, Vec<(f64, c3d::FeatureLineVertex)>)> {
        let feature = Handle::new(self.dialogs.grading_dialogs.elevations.feature?);
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let vertices = c3d::feature_line_vertices(doc, feature)?;
        let mut station = 0.0;
        let mut out = Vec::with_capacity(vertices.len());
        for (k, v) in vertices.iter().enumerate() {
            if k > 0 {
                let a = &vertices[k - 1];
                let chord = (v.point.x - a.point.x).hypot(v.point.y - a.point.y);
                let sweep = 4.0 * a.bulge.atan();
                station += if sweep.abs() > 1e-12 { chord * sweep / (2.0 * (sweep / 2.0).sin()) } else { chord };
            }
            out.push((station, *v));
        }
        Some((feature, out))
    }

    /// The editor's points by station: the vertices (their index), then
    /// where its gradings turn between cut and fill (no index; measured
    /// read only).
    fn elevation_stations(&self) -> Vec<(f64, c3d::FeatureLineVertex, Option<usize>)> {
        let Some((feature, vertices)) = self.elevation_vertices() else { return Vec::new() };
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let mut v: Vec<(f64, c3d::FeatureLineVertex, Option<usize>)> = vertices.iter().enumerate().map(|(k, x)| (x.0, x.1, Some(k))).collect();
        // Measured: a point a grading split the line at lists read-only,
        // with an elevation point's mark.
        for (x, _) in v.iter_mut().zip(c3d::feature_line_breaks(doc, feature).unwrap_or_default()).filter(|(_, b)| *b) {
            x.1.elevation_point = true;
            x.2 = None;
        }
        for (station, z) in grading::cut_fill_points(doc, feature) {
            let Some(at) = v.iter().position(|x| x.0 > station) else { continue };
            if (v[at].0 - station).abs() < 1e-6 || at == 0 || (station - v[at - 1].0).abs() < 1e-6 {
                continue;
            }
            let a = &v[at - 1].1;
            let t = (station - v[at - 1].0) / (v[at].0 - v[at - 1].0);
            let point = document::types::Vector3::new(a.point.x + t * (v[at].1.point.x - a.point.x), a.point.y + t * (v[at].1.point.y - a.point.y), z);
            v.insert(at, (station, c3d::FeatureLineVertex { point, bulge: 0.0, elevation_point: true }, None));
        }
        v
    }

    /// The edited feature's points marked on the drawing while the editor
    /// is open (measured: a large mark on each PI, a small one on each
    /// elevation point and cut/fill turn; the marks themselves are drawn
    /// the OpenCAD way). Drawn for the current zoom, again at each zoom.
    pub(crate) fn elevation_marks(&mut self) {
        let i = self.active_tab;
        let e = &self.dialogs.grading_dialogs.elevations;
        let mut v = if e.open { self.elevation_stations() } else { Vec::new() };
        // Measured: with rows picked only their points keep a mark; with
        // none picked every point has one.
        if !e.selected.is_empty() {
            v.retain(|x| x.2.is_some_and(|k| e.selected.contains(&k)));
        }
        if v.is_empty() {
            if std::mem::take(&mut self.dialogs.grading_dialogs.elevations.marked) {
                self.tabs[i].scene.set_temp_graphics(Vec::new());
            }
            return;
        }
        let wpp = self.tabs[i].scene.camera_world_per_pixel().unwrap_or(0.0) / f64::from(crate::ui::icons::pixel_scale());
        if wpp <= 0.0 {
            return;
        }
        let ents: Vec<document::EntityType> = v
            .iter()
            .map(|(_, x, _)| {
                let (c, pi) = (x.point, !x.elevation_point);
                let r = if pi { 8.0 } else { 4.0 } * wpp;
                let mut p = document::entities::LwPolyline::new();
                p.is_closed = true;
                p.elevation = c.z;
                p.common.color = document::types::Color::Index(if pi { 3 } else { 8 });
                // A PI: a diamond; an elevation point: a circle.
                p.vertices = if pi {
                    [(r, 0.0), (0.0, r), (-r, 0.0), (0.0, -r)].iter().map(|d| document::entities::LwVertex::new(document::types::Vector2::new(c.x + d.0, c.y + d.1))).collect()
                } else {
                    [r, -r]
                        .iter()
                        .map(|d| {
                            let mut w = document::entities::LwVertex::new(document::types::Vector2::new(c.x + d, c.y));
                            w.bulge = 1.0;
                            w
                        })
                        .collect()
                };
                document::EntityType::LwPolyline(p)
            })
            .collect();
        let wires = self.tabs[i].scene.wires_for_entities(&ents);
        self.tabs[i].scene.set_temp_graphics(wires);
        let e = &mut self.dialogs.grading_dialogs.elevations;
        e.marked = true;
        e.marks_epoch = self.tabs[i].scene.epochs.geometry_epoch;
    }

    /// The Grading Elevation Editor's rows.
    pub(super) fn elevation_rows(&self) -> Vec<ElevationRow> {
        let v = self.elevation_stations();
        if v.is_empty() {
            return Vec::new();
        }
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let p = usize::try_from(doc.header.linear_unit_precision).unwrap_or(3).min(8);
        let unit = unit_of(doc);
        // The elevation over the Relative to surface.
        let relative: Vec<Option<f64>> = match self.dialogs.grading_dialogs.elevations.relative {
            Some(s) => grading::surface_elevations(doc, Handle::new(s), &v.iter().map(|x| [x.1.point.x, x.1.point.y]).collect::<Vec<_>>()),
            None => Vec::new(),
        };
        let grade = |a: &(f64, c3d::FeatureLineVertex, Option<usize>), b: &(f64, c3d::FeatureLineVertex, Option<usize>)| {
            let run = (b.0 - a.0).abs();
            if run.abs() < 1e-12 { String::new() } else { format!("{:.2}%", (b.1.point.z - a.1.point.z) / run * 100.0) }
        };
        (0..v.len())
            .map(|k| ElevationRow {
                // Measured: the editor's stations carry no unit.
                station: crate::modules::civil::grading_tools::station_text(v[k].0, unit).trim_end_matches(unit).to_string(),
                elevation: format!("{:.p$}{unit}", v[k].1.point.z),
                // Measured: the length of the segment ahead, on its first
                // row; the grade back is looking back (falling ahead reads
                // rising back).
                length: v.get(k + 1).map(|n| format!("{:.p$}{unit}", n.0 - v[k].0)).unwrap_or_default(),
                grade_back: if k == 0 { String::new() } else { grade(&v[k], &v[k - 1]) },
                grade_ahead: v.get(k + 1).map(|n| grade(&v[k], n)).unwrap_or_default(),
                relative: relative.get(k).copied().flatten().map(|s| format!("{:.p$}{unit}", v[k].1.point.z - s)).unwrap_or_default(),
                elevation_point: v[k].1.elevation_point,
                vertex: v[k].2,
                s: v[k].0,
                z: v[k].1.point.z,
                surface: relative.get(k).copied().flatten(),
            })
            .collect()
    }

    /// The feature's vertices replaced by `vertices`; its gradings follow.
    fn elevation_write(&mut self, feature: Handle, vertices: &[c3d::FeatureLineVertex]) {
        let i = self.active_tab;
        self.push_undo_snapshot(i, "GRADINGELEVEDITOR");
        let doc = &mut self.tabs[i].scene.session.document;
        let result = grading::set_line_vertices(doc, feature, vertices);
        match result {
            Ok(()) => {
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                self.grading_modified();
            }
            Err(e) => {
                // Refused: the drawing is as it was, whatever step failed,
                // and the editor says why in its own words (the writer's
                // reason is not shown).
                self.discard_last_undo_entry(i);
                let text = match e.contains("the site is graded") {
                    true => "This feature line's site is graded: changing it would rebuild its gradings, which is not supported yet. The change was not made.",
                    false => "This feature line's site keeps gradings that cannot be written again yet. The change was not made.",
                };
                self.command_line.push_error(&crate::t!(text));
                self.elevation_notice(text);
            }
        }
    }

    /// The rows a control works on: the rows picked, every row when none
    /// is (measured).
    fn elevation_targets(&self, count: usize) -> Vec<usize> {
        let mut picked: Vec<usize> = self.dialogs.grading_dialogs.elevations.selected.iter().copied().filter(|k| *k < count).collect();
        picked.sort_unstable();
        picked.dedup();
        if picked.is_empty() {
            picked = (0..count).collect();
        }
        picked
    }

    /// The editor's message box (titled like the reference's notices).
    fn elevation_notice(&mut self, text: &str) {
        self.palettes.traverse_notice = Some(("Grading Elevation Editor", crate::t!(text).into_owned(), 1));
        self.active_modal = Some(ModalKind::TraverseNotice);
    }

    /// A Grading Elevation Editor control.
    pub(super) fn on_elevation_editor(&mut self, m: ElevationMsg) {
        let e = &mut self.dialogs.grading_dialogs.elevations;
        match m {
            ElevationMsg::Select => return self.start_elevation_editor(),
            ElevationMsg::Row(k) => {
                match e.selected.iter().position(|x| *x == k) {
                    Some(at) => {
                        e.selected.remove(at);
                    }
                    None => e.selected.push(k),
                }
                e.raise_lower = None;
                return;
            }
            ElevationMsg::Increment(s) => return e.increment = s,
            ElevationMsg::Breaks(on) => return e.breaks_only = on,
            ElevationMsg::Unselect => {
                e.raise_lower = None;
                return e.selected.clear();
            }
            // Measured: Set Increment lets the increment be typed.
            ElevationMsg::SetIncrement => {
                e.raise_lower = None;
                return e.increment_on = !e.increment_on;
            }
            ElevationMsg::RaiseLowerText(s) => {
                if let Some(z) = e.raise_lower.as_mut() {
                    *z = s;
                }
                return;
            }
            ElevationMsg::Relative(name) => {
                let doc = &self.tabs[self.active_tab].scene.session.document;
                let surface = tin_surfaces(doc).into_iter().find(|s| s.0 == name).map(|s| s.1);
                return self.dialogs.grading_dialogs.elevations.relative = surface;
            }
            // Measured: "Select Surface:".
            ElevationMsg::PickRelative => return self.grading_pick_start("relsurface"),
            ElevationMsg::Grade(row, ahead, text) => return e.grade_edit = Some((row, ahead, text)),
            ElevationMsg::GradeApply(row, ahead) => return self.elevation_grade(row, ahead),
            _ => {}
        }
        let Some((feature, v)) = self.elevation_vertices() else { return };
        let mut vertices: Vec<c3d::FeatureLineVertex> = v.iter().map(|x| x.1).collect();
        let targets = self.elevation_targets(v.len());
        let number = |s: &str| s.trim().trim_end_matches(|c: char| c.is_alphabetic()).trim().parse::<f64>().ok();
        match m {
            ElevationMsg::Zoom => {
                let i = self.active_tab;
                self.tabs[i].scene.zoom_to_entities(&[feature]);
                return;
            }
            // Measured: the Create Quick Profiles step for the line shown,
            // with no prompt.
            ElevationMsg::QuickProfile => {
                let i = self.active_tab;
                return self.quick_profile_picked(i, &format!("O {:X}", feature.value()));
            }
            // Measured: the box shows the first row's elevation and takes
            // the new one.
            ElevationMsg::RaiseLower => {
                let first = targets.first().map(|k| v[*k].1.point.z);
                let text = first.map(|z| self.length_text(z));
                let e = &mut self.dialogs.grading_dialogs.elevations;
                e.raise_lower = match e.raise_lower {
                    Some(_) => None,
                    None => text,
                };
                return;
            }
            // The rows move by the difference the typed elevation makes on
            // the first of them (one row: it takes the elevation typed).
            ElevationMsg::RaiseLowerApply => {
                let e = &mut self.dialogs.grading_dialogs.elevations;
                let Some(z) = e.raise_lower.as_deref().and_then(number) else { return };
                let Some(first) = targets.first() else { return };
                let by = z - v[*first].1.point.z;
                for k in &targets {
                    vertices[*k].point.z += by;
                }
                e.raise_lower = Some(format!("{z:.3}"));
            }
            ElevationMsg::Value(k, text) => {
                let e = &mut self.dialogs.grading_dialogs.elevations;
                e.edits.retain(|x| x.0 != k);
                match (number(&text), vertices.get_mut(k)) {
                    (Some(z), Some(v)) => v.point.z = z,
                    _ => return e.edits.push((k, text)),
                }
            }
            ElevationMsg::Step(up) => {
                let Some(step) = number(&self.dialogs.grading_dialogs.elevations.increment) else { return };
                for k in &targets {
                    vertices[*k].point.z += if up { step } else { -step };
                }
            }
            // Measured: one row picked is refused; else the Flatten window.
            ElevationMsg::Flatten => {
                if targets.len() < 2 {
                    return self.elevation_notice("You must select two or more rows to flatten, or clear the selection to flatten the entire feature line.");
                }
                let grade = self.dialogs.grading_dialogs.elevations.flatten_grade;
                return self.grading_window(GradingWindow::Flatten(grade));
            }
            // Measured: "Specify point:", then Insert PVI.
            ElevationMsg::Insert => return self.grading_pick_start("elevpoint"),
            ElevationMsg::Delete => {
                let e = &mut self.dialogs.grading_dialogs.elevations;
                let mut picked: Vec<usize> = e.selected.iter().copied().filter(|k| vertices.get(*k).is_some_and(|v| v.elevation_point)).collect();
                if picked.is_empty() {
                    return self.elevation_notice("You must highlight an intermediate elevation point in the editor to delete.");
                }
                picked.sort_unstable();
                for k in picked.iter().rev() {
                    vertices.remove(*k);
                }
                e.selected.clear();
            }
            ElevationMsg::FromSurface => {
                let doc = &self.tabs[self.active_tab].scene.session.document;
                let surfaces: Vec<(String, u64)> = tin_surfaces(doc).into_iter().map(|s| (s.0, s.1)).collect();
                let wanted = self.dialogs.grading_dialogs.elevations.relative.or(self.dialogs.grading_dialogs.docs.get(&self.tabs[self.active_tab].id).and_then(|d| d.surface));
                let surface = surfaces.iter().position(|s| Some(s.1) == wanted).unwrap_or(0);
                let height = self.length_text(0.0);
                // Measured: from the editor the grade breaks start off.
                return self.grading_window(GradingWindow::FromSurface(FromSurfaceWindow { surfaces, surface, breaks: false, relative: false, height, error: None }));
            }
            ElevationMsg::Reverse => {
                vertices.reverse();
                // A segment's bulge sits on its start: it moves one back and
                // turns the other way.
                let bulges: Vec<f64> = vertices.iter().map(|v| v.bulge).collect();
                let n = vertices.len();
                for k in 0..n {
                    vertices[k].bulge = if k + 1 < n { -bulges[k + 1] } else { 0.0 };
                }
                self.dialogs.grading_dialogs.elevations.selected.clear();
            }
            _ => return,
        }
        self.elevation_write(feature, &vertices);
    }

    /// A grade typed into row `row` (ahead, else back): the next (previous)
    /// point that takes an elevation gets the one the grade gives from the
    /// row; with that row among two or more picked, each picked row's in
    /// turn, each from the elevation the one before gave it (measured).
    fn elevation_grade(&mut self, row: usize, ahead: bool) {
        let typed = self.dialogs.grading_dialogs.elevations.grade_edit.take().filter(|g| g.0 == row && g.1 == ahead);
        let Some(g) = typed.and_then(|g| g.2.trim().trim_end_matches('%').trim().parse::<f64>().ok()) else { return };
        let Some((feature, v)) = self.elevation_vertices() else { return };
        let stations = self.elevation_stations();
        let selected = &self.dialogs.grading_dialogs.elevations.selected;
        let chained = stations.get(row).and_then(|x| x.2).is_some_and(|k| selected.len() > 1 && selected.contains(&k));
        let mut rows: Vec<usize> = match chained {
            true => (0..stations.len()).filter(|j| stations[*j].2.is_some_and(|k| selected.contains(&k))).collect(),
            false => vec![row],
        };
        if !ahead {
            rows.reverse();
        }
        let mut z: Vec<f64> = stations.iter().map(|x| x.1.point.z).collect();
        let mut vertices: Vec<c3d::FeatureLineVertex> = v.iter().map(|x| x.1).collect();
        for r in rows {
            let next = match ahead {
                true => (r + 1..stations.len()).find(|j| stations[*j].2.is_some()),
                false => (0..r).rev().find(|j| stations[*j].2.is_some()),
            };
            let Some(j) = next else { continue };
            z[j] = z[r] + g / 100.0 * (stations[j].0 - stations[r].0).abs();
            if let Some(k) = stations[j].2.filter(|k| *k < vertices.len()) {
                vertices[k].point.z = z[j];
            }
        }
        self.elevation_write(feature, &vertices);
    }

    /// Flatten's OK: the rows worked on at the first row's elevation, or
    /// on one grade from the first to the last (measured).
    pub(super) fn elevation_flatten(&mut self, grade: bool) {
        let Some((feature, v)) = self.elevation_vertices() else { return };
        let targets = self.elevation_targets(v.len());
        let (Some(&a), Some(&b)) = (targets.first(), targets.last()) else { return };
        let mut vertices: Vec<c3d::FeatureLineVertex> = v.iter().map(|x| x.1).collect();
        let (sa, sb, za, zb) = (v[a].0, v[b].0, v[a].1.point.z, v[b].1.point.z);
        for k in &targets {
            vertices[*k].point.z = match grade {
                true if (sb - sa).abs() > 1e-12 => za + (zb - za) * (v[*k].0 - sa) / (sb - sa),
                _ => za,
            };
        }
        self.elevation_write(feature, &vertices);
    }

    /// The point picked for Insert Elevation Point: Insert PVI opens with
    /// its station along the line and the line's elevation there.
    pub(super) fn elevation_insert_at(&mut self, x: f64, y: f64) {
        let Some((_, v)) = self.elevation_vertices() else { return };
        let Some((station, z)) = elevation_station_at(&v, [x, y]) else { return };
        let unit = unit_of(&self.tabs[self.active_tab].scene.session.document);
        let station = crate::modules::civil::grading_tools::station_text(station, unit).trim_end_matches(unit).to_string();
        let elevation = self.length_text(z);
        self.grading_window(GradingWindow::InsertPoint(InsertPointWindow { station, elevation, error: None }));
    }

    /// Insert PVI's OK: an elevation point at the station typed.
    pub(super) fn elevation_insert_ok(&mut self, w: &InsertPointWindow) {
        let Some((feature, v)) = self.elevation_vertices() else { return };
        let unit = unit_of(&self.tabs[self.active_tab].scene.session.document);
        let number = |s: &str| s.trim().trim_end_matches(|c: char| c.is_alphabetic()).trim().parse::<f64>().ok();
        let station = crate::modules::civil::grading_tools::read_station(&w.station, unit);
        let end = v.last().map_or(0.0, |x| x.0);
        let inside = station.filter(|s| *s > 1e-9 && *s < end - 1e-9 && !v.iter().any(|x| (x.0 - s).abs() < 1e-9));
        let (Some(station), Some(z)) = (inside, number(&w.elevation)) else {
            if let Some(GradingWindow::InsertPoint(x)) = self.dialogs.grading_dialogs.windows.last_mut() {
                x.error = Some(crate::t!("The station must be on the line, between its points.").into_owned());
            }
            return;
        };
        let mut vertices: Vec<c3d::FeatureLineVertex> = v.iter().map(|x| x.1).collect();
        let k = v.iter().rposition(|x| x.0 < station).unwrap_or(0);
        let f = (station - v[k].0) / (v[k + 1].0 - v[k].0);
        let (p, b1, b2) = segment_split(&v[k].1, &v[k + 1].1, f);
        vertices[k].bulge = b1;
        vertices.insert(k + 1, c3d::FeatureLineVertex { point: document::types::Vector3::new(p[0], p[1], z), bulge: b2, elevation_point: true });
        self.grading_pop();
        self.elevation_write(feature, &vertices);
    }

    /// Set Elevations from Surface's OK: the rows worked on take the
    /// surface's elevations (raised by the height when relative), and
    /// with grade breaks the straight segments between them get an
    /// elevation point where they cross the surface's triangles.
    pub(super) fn elevation_from_surface_ok(&mut self, w: &FromSurfaceWindow) {
        let Some((feature, v)) = self.elevation_vertices() else { return };
        let Some(surface) = w.surfaces.get(w.surface).map(|s| Handle::new(s.1)) else { return };
        let number = |s: &str| s.trim().trim_end_matches(|c: char| c.is_alphabetic()).trim().parse::<f64>().ok();
        let height = match w.relative {
            true => match number(&w.height) {
                Some(h) => h,
                None => {
                    if let Some(GradingWindow::FromSurface(x)) = self.dialogs.grading_dialogs.windows.last_mut() {
                        x.error = Some(crate::t!("Enter a number.").into_owned());
                    }
                    return;
                }
            },
            false => 0.0,
        };
        let targets = self.elevation_targets(v.len());
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let mut vertices: Vec<c3d::FeatureLineVertex> = v.iter().map(|x| x.1).collect();
        let points: Vec<[f64; 2]> = targets.iter().map(|k| [v[*k].1.point.x, v[*k].1.point.y]).collect();
        for (k, z) in targets.iter().zip(grading::surface_elevations(doc, surface, &points)) {
            if let Some(z) = z {
                vertices[*k].point.z = z + height;
            }
        }
        if w.breaks {
            let edges = grading::surface_edges(doc, surface);
            let mut out = Vec::with_capacity(vertices.len());
            for k in 0..vertices.len() {
                let a = vertices[k];
                out.push(a);
                let Some(b) = vertices.get(k + 1) else { continue };
                // Only between rows worked on, along straight segments.
                if a.bulge.abs() > 1e-12 || !targets.contains(&k) || !targets.contains(&(k + 1)) {
                    continue;
                }
                let (u, d) = ([a.point.x, a.point.y], [b.point.x - a.point.x, b.point.y - a.point.y]);
                let mut cuts: Vec<f64> = edges
                    .iter()
                    .filter_map(|(m, n)| {
                        let e = [n[0] - m[0], n[1] - m[1]];
                        let den = d[0] * e[1] - d[1] * e[0];
                        if den.abs() < 1e-12 {
                            return None;
                        }
                        let w = [m[0] - u[0], m[1] - u[1]];
                        let f = (w[0] * e[1] - w[1] * e[0]) / den;
                        let g = (w[0] * d[1] - w[1] * d[0]) / den;
                        (f > 1e-6 && f < 1.0 - 1e-6 && (-1e-9..=1.0 + 1e-9).contains(&g)).then_some(f)
                    })
                    .collect();
                cuts.sort_by(f64::total_cmp);
                cuts.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
                let at: Vec<[f64; 2]> = cuts.iter().map(|f| [u[0] + d[0] * f, u[1] + d[1] * f]).collect();
                for (p, z) in at.iter().zip(grading::surface_elevations(doc, surface, &at)) {
                    out.push(c3d::FeatureLineVertex { point: document::types::Vector3::new(p[0], p[1], z.map_or(a.point.z, |z| z + height)), bulge: 0.0, elevation_point: true });
                }
            }
            vertices = out;
        }
        self.dialogs.grading_dialogs.elevations.selected.clear();
        self.grading_pop();
        self.elevation_write(feature, &vertices);
    }
}
