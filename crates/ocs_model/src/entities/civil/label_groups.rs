//! The label groups along an alignment, a profile or a parcel: what each
//! label says and where it stands.

use super::*;
use super::property as p;
use document::classes::aec::civil::Pvi;

/// Draws the labels of a label group; `None` when what they name is missing.
pub(super) fn label_group(data: &ToolsetEntity, handle: u64, document: &document::Document, out: &mut Decoded) -> Option<()> {
    let handles = data.decode().handles;
    let style = label_style(document, &handles);
    let group = LabelGroup { data, handle, document, handles, style };
    match data.dxf_name.as_str() {
        "AECC_ALIGNMENT_STATION_LABEL_GROUP" | "AECC_ALIGNMENT_MINOR_STATION_LABEL_GROUP" => group.alignment_stations(out),
        "AECC_ALIGNMENT_GEOMPOINT_LABEL_GROUP" => group.geometry_points(out),
        "AECC_SAMPLELINE_LABELING" => group.sample_lines(out),
        "AECC_STATION_ELEVATION_LABEL" => group.station_elevation(out),
        "AECC_PARCEL_SEGMENT_LABEL" => group.parcel_segment(out),
        "AECC_PROFILE_PROJECTION_LABEL" => group.projection(out),
        "AECC_PROFILEDATABAND_LABELGROUP" => group.data_band(out),
        "AECC_HORIZONTALGEOMETRYBAND_LABELGROUP" => group.horizontal_band(out),
        "AECC_VERTICALGEOMETRYBAND_LABELGROUP" => group.vertical_band(out),
        "AECC_VALIGNMENT_LINE_LABEL_GROUP" => group.profile(ProfileLabel::Tangent, out),
        "AECC_VALIGNMENT_PVI_LABEL_GROUP" => group.profile(ProfileLabel::Pvi, out),
        "AECC_VALIGNMENT_SAGCURVE_LABEL_GROUP" => group.profile(ProfileLabel::Sag, out),
        "AECC_VALIGNMENT_CRESTCURVE_LABEL_GROUP" => group.profile(ProfileLabel::Crest, out),
        _ => None,
    }
}

/// What the labels of a profile's label group stand at.
#[derive(Clone, Copy, PartialEq)]
enum ProfileLabel {
    Tangent,
    Pvi,
    Sag,
    Crest,
}

/// The middle of a straight or arc piece `(start, end, bulge)`.
fn piece_middle((a, b, bulge): (Vector2, Vector2, f64)) -> Vector2 {
    let chord = b - a;
    (a + b) * 0.5 + Vector2::new(chord.y, -chord.x) * (bulge / 2.0)
}

/// `style` with `component` alone, to place it by itself.
fn single_component(style: &LabelStyle, component: &LabelText) -> LabelStyle {
    LabelStyle {
        layer: style.layer,
        components: vec![component.clone()],
        colors: Vec::new(),
        ticks: Vec::new(),
        lines: Vec::new(),
        shown_lines: 0,
        font: style.font.clone(),
    }
}

struct LabelGroup<'a> {
    data: &'a ToolsetEntity,
    handle: u64,
    document: &'a document::Document,
    /// What the group refers to.
    handles: Vec<u64>,
    style: Option<LabelStyle>,
}

impl<'a> LabelGroup<'a> {
    fn alignment(&self) -> Option<&'a ToolsetEntity> {
        alignment_among(self.document, &self.handles)
    }

    fn profile_view(&self) -> Option<&'a ToolsetEntity> {
        self.handles.iter().find_map(|h| arch_of(self.document, *h, CivilKind::ProfileView))
    }

    /// Stations along an alignment.
    fn alignment_stations(&self, out: &mut Decoded) -> Option<()> {
        let (data, document) = (self.data, self.document);
        let alignment = self.alignment()?;
        let start = alignment.alignment_start_station().unwrap_or(0.0);
        let runs = alignment.alignment_polylines();
        let run = runs.first()?;
        let scale = drawing_scale(document);
        let shown = shown_stations(Some(alignment));
        let reference = self
            .handles
            .iter()
            .find(|h| arch_of(document, **h, CivilKind::Profile).is_some())
            .map(|h| profile_runs(document, *h))
            .unwrap_or_default();
        // The group also labels the alignment's start and end.
        let length: f64 = run.windows(2).map(|w| w[0].distance(&w[1])).sum();
        let mut stations = data.label_stations();
        for edge in [start, start + length] {
            if !stations.iter().any(|s| (s - edge).abs() < 1e-6) {
                stations.push(edge);
            }
        }
        stations.sort_by(f64::total_cmp);
        for station in stations {
            let Some((at, d)) = point_at(run, station - start) else {
                continue;
            };
            if let Some(style) = &self.style {
                for &(block, size) in &style.ticks {
                    tick(out, document, style.layer, block, at, d.y.atan2(d.x), size * scale);
                }
                let value = |property: u32, options: &[u32]| match property {
                    p::STATION => Some(LabelPart::format_value(options, shown(station))),
                    // A reference text naming a profile: its elevation here.
                    REFERENCE_PROFILE_ELEVATION => {
                        elevation_at(&reference, station).map(|v| LabelPart::format_value(options, v))
                    }
                    REFERENCE_PROFILE_GRADE => grade_at(&reference, station).map(|v| LabelPart::format_value(options, v)),
                    _ => None,
                };
                place(out, document, style, at, d.y.atan2(d.x), &value);
            }
        }
        Some(())
    }

    /// The points where the pieces of an alignment meet.
    fn geometry_points(&self, out: &mut Decoded) -> Option<()> {
        let (data, document) = (self.data, self.document);
        let alignment = self.alignment()?;
        let style = self.style.as_ref()?;
        let start = alignment.alignment_start_station().unwrap_or(0.0);
        let runs = alignment.alignment_polylines();
        let run = runs.first()?;
        let scale = drawing_scale(document);
        let masks = alignment.alignment_masked_ranges();
        let shown = shown_stations(Some(alignment));
        let name = alignment.alignment_name().unwrap_or_default();
        // The kinds the group labels: 1 the beginning, 2 the end, 3 and
        // up the points between (which are not told apart here).
        let kinds = data.label_geometry_point_kinds();
        let points = alignment.alignment_geometry_points();
        let last = points.len().saturating_sub(1);
        for (i, point) in points.into_iter().enumerate() {
            let kind = if i == 0 { 1 } else if i == last { 2 } else { 0 };
            let listed = if kind == 0 { kinds.iter().any(|k| *k >= 3) } else { kinds.contains(&kind) };
            if !kinds.is_empty() && !listed {
                continue;
            }
            if masked(start + point.distance, &masks) {
                continue;
            }
            let Some((at, d)) = point_at(run, point.distance) else {
                continue;
            };
            let heading = d.y.atan2(d.x);
            for &(block, size) in &style.ticks {
                tick(out, document, style.layer, block, at, heading, size * scale);
            }
            // A dragged label hangs at its offset, a leader back to the
            // point; otherwise from the end of the line component, in its
            // direction.
            let dragged = data.label_dragged_offset();
            let (tip, frame) = match (dragged, style.lines.first()) {
                (Some(offset), _) => {
                    let tip = at + offset;
                    styled(out, Some(label_line_style(style.layer)), vec![[at.x, at.y, 0.0], [tip.x, tip.y, 0.0]]);
                    (tip, heading)
                }
                (None, Some(&(length, angle))) => {
                    let frame = heading + angle;
                    let tip = at + Vector2::new(frame.cos(), frame.sin()) * (length * scale);
                    styled(out, Some(label_line_style(style.layer)), vec![[at.x, at.y, 0.0], [tip.x, tip.y, 0.0]]);
                    (tip, frame)
                }
                (None, None) => (at, heading),
            };
            let station = start + point.distance;
            let value = |property: u32, options: &[u32]| match property {
                p::GEOMETRY_POINT => Some(point.name.to_string()),
                p::ALIGNMENT_NAME => Some(name.clone()),
                p::STATION => Some(LabelPart::format_value(options, shown(station))),
                _ => None,
            };
            place(out, document, style, tip, frame, &value);
        }
        Some(())
    }

    /// The names of the sample lines of a group.
    fn sample_lines(&self, out: &mut Decoded) -> Option<()> {
        let document = self.document;
        let group = self
            .handles
            .iter()
            .find_map(|h| arch_of(document, *h, CivilKind::SampleLineGroup))?;
        let style = self.style.as_ref()?;
        let template = group.sample_line_name_template().unwrap_or_default();
        let shown = shown_stations(alignment_among(document, &group.decode().handles));
        for (station, left, right) in sample_lines(group, document)? {
            let name: String = template
                .iter()
                .map(|part| match part {
                    LabelPart::Text(text) => text.clone(),
                    LabelPart::Field { options, .. } => LabelPart::format_value(options, shown(station)),
                    LabelPart::NewLine => String::new(),
                })
                .collect();
            let value = |property: u32, _: &[u32]| (property == p::SAMPLE_LINE_NAME).then(|| name.clone());
            let d = right - left;
            place(out, document, style, left, d.y.atan2(d.x), &value);
        }
        Some(())
    }

    /// One point of a profile view.
    fn station_elevation(&self, out: &mut Decoded) -> Option<()> {
        let document = self.document;
        let style = self.style.as_ref()?;
        let at = self.data.label_anchor()?;
        let (frame, view) = document
            .entities()
            .filter_map(|e| match e {
                EntityType::Extended(x) => match &x.data {
                    ExtendedEntityData::Civil(view) => view.profile_view_frame().map(|f| (f, view)),
                    _ => None,
                },
                _ => None,
            })
            .find(|(f, _)| {
                let top = f.to_drawing(f.station_max, f.elevation_max);
                at.x >= f.origin.x && at.y >= f.origin.y && at.x <= top.x && at.y <= top.y
            })?;
        let shown = shown_stations(alignment_among(document, &view.decode().handles));
        let station = shown(frame.station_min + (at.x - frame.origin.x));
        let elevation = frame.elevation_min + (at.y - frame.origin.y) / frame.vertical_scale;
        let value = |property: u32, options: &[u32]| match property {
            p::STATION => Some(LabelPart::format_value(options, station)),
            ELEVATION => Some(LabelPart::format_value(options, elevation)),
            _ => None,
        };
        place(out, document, style, at, 0.0, &value);
        Some(())
    }

    /// A side of a parcel.
    fn parcel_segment(&self, out: &mut Decoded) -> Option<()> {
        let (data, document) = (self.data, self.document);
        // The label of a lot line's piece (between two of its nodes):
        // the piece whose middle is nearest the label's anchor.
        let label = data.segment_label()?;
        let at = data.parcel_segment_label_place()?.anchor;
        let run = lot_line_vertices(label.labeled, document)?;
        let (a, b, bulge) = run
            .windows(2)
            .map(|w| (w[0].point, w[1].point, w[0].bulge))
            .min_by(|x, y| piece_middle(*x).distance(&at).total_cmp(&piece_middle(*y).distance(&at)))?;
        let chord = b - a;
        let length = chord.length();
        // ponytail: an arc piece's direction at its middle is its
        // chord's; a label anchored elsewhere on an arc reads it too.
        let direction = chord.y.atan2(chord.x);
        let sweep = 4.0 * bulge.atan();
        let (style, radius, arc) = if bulge.abs() > 1e-12 {
            let radius = length / (2.0 * (sweep / 2.0).sin().abs());
            (label.label_style, radius, radius * sweep.abs())
        } else {
            (label.alt_label_style, 0.0, length)
        };
        let style = collector(document, object_arch(document, style)?);
        // A length field's unit option: 2097 feet, 2098 metres
        // (measured: the curve style's "L=724.06" on a 220.69 m arc).
        let drawing_mm = crate::entities::units::insunits_to_mm(document.header.insertion_units).unwrap_or(1000.0);
        let unit = |options: &[u32], v: f64| match () {
            _ if options.contains(&2097) => v * drawing_mm / 304.8,
            _ if options.contains(&2098) => v * drawing_mm / 1000.0,
            _ => v,
        };
        let value = |property: u32, options: &[u32]| match property {
            SEGMENT_BEARING => Some(bearing(direction, options)),
            SEGMENT_LENGTH => Some(LabelPart::format_value(options, unit(options, arc))),
            SEGMENT_RADIUS if radius > 0.0 => Some(LabelPart::format_value(options, unit(options, radius))),
            // Measured: decimal degrees ("Δ=87.21").
            SEGMENT_DELTA if radius > 0.0 => Some(LabelPart::format_value(options, sweep.abs().to_degrees())),
            _ => None,
        };
        place(out, document, &style, at, direction, &value);
        Some(())
    }

    /// An object projected into a profile view, labelled at its place in the
    /// view.
    fn projection(&self, out: &mut Decoded) -> Option<()> {
        let document = self.document;
        let style = self.style.as_ref()?;
        let at = self.data.label_anchor()?;
        let view = self.profile_view()?;
        let frame = view.profile_view_frame()?;
        let shown = shown_stations(alignment_among(document, &view.decode().handles));
        let station = shown(frame.station_min + (at.x - frame.origin.x));
        let elevation = frame.elevation_min + (at.y - frame.origin.y) / frame.vertical_scale;
        let value = |property: u32, options: &[u32]| match property {
            p::PROJECTION_STATION => Some(LabelPart::format_value(options, station)),
            p::PROJECTION_ELEVATION => Some(LabelPart::format_value(options, elevation)),
            _ => None,
        };
        place(out, document, style, at, 0.0, &value);
        Some(())
    }

    /// The station and elevation rows of a band under a profile view.
    fn data_band(&self, out: &mut Decoded) -> Option<()> {
        let document = self.document;
        let view = self.profile_view()?;
        let frame = view.profile_view_frame()?;
        let view_handles = view.decode().handles;
        let slot = band_slot(document, view, self.handle)?;
        let eg = slot.profiles.first().map(|p| profile_runs(document, p.0)).unwrap_or_default();
        let fg = slot.profiles.get(1).map(|p| profile_runs(document, p.0)).unwrap_or_default();
        let collectors = band_collectors(document, slot.style);
        let has_field = |s: &&LabelStyle, wanted: Option<u32>| {
            s.components.iter().any(|c| {
                c.content.iter().any(|part| matches!(part, LabelPart::Field { property, .. } if wanted.is_none_or(|w| *property == w)))
            })
        };
        // The station label when the band has one, else its first
        // labelled field.
        let style = collectors
            .iter()
            .find(|s| has_field(s, Some(p::STATION)))
            .or_else(|| collectors.iter().find(|s| has_field(s, None)))?;
        let (top, height) = (slot.top, slot.height);
        let band_components = slot.style.display_components(|h| document.layers.iter().any(|l| l.handle.value() == h));
        let ticks = component(document, Some(&band_components), BAND_MAJOR_TICKS);
        let shown = shown_stations(alignment_among(document, &view_handles));
        for station in self.data.label_stations() {
            let x = frame.to_drawing(station, frame.elevation_min).x;
            styled(out, ticks, vec![[x, top, 0.0], [x, top - height, 0.0]]);
            let value = |property: u32, options: &[u32]| match property {
                p::STATION => Some(LabelPart::format_value(options, shown(station))),
                EG_ELEVATION => elevation_at(&eg, station).map(|v| LabelPart::format_value(options, v)),
                FG_ELEVATION => elevation_at(&fg, station).map(|v| LabelPart::format_value(options, v)),
                _ => None,
            };
            band_texts(out, document, style, x, top, height, &value);
        }
        Some(())
    }

    /// The band that names the pieces of the alignment.
    fn horizontal_band(&self, out: &mut Decoded) -> Option<()> {
        let document = self.document;
        let view = self.profile_view()?;
        let frame = view.profile_view_frame()?;
        let view_handles = view.decode().handles;
        let slot = band_slot(document, view, self.handle)?;
        let alignment = alignment_among(document, &view_handles)?;
        let collectors = band_collectors(document, slot.style);
        let shown = shown_stations(Some(alignment));
        let mut station = alignment.alignment_start_station().unwrap_or(0.0);
        for (piece, curvature, points) in alignment.alignment_pieces_with_curvature() {
            // Band label kinds: curve, curve, spiral, title, tangent.
            // A curve's radius is the one its element was solved with.
            let radius = (curvature.abs() > 1e-12).then(|| 1.0 / curvature.abs());
            let index = match piece {
                AlignmentPiece::Curve => 0,
                AlignmentPiece::Spiral => 2,
                AlignmentPiece::Line => 4,
            };
            // A curve's chords measured along its arc.
            let length: f64 = points
                .windows(2)
                .map(|w| {
                    let chord = w[0].distance(&w[1]);
                    radius.map_or(chord, |r| 2.0 * r * (chord / (2.0 * r)).min(1.0).asin())
                })
                .sum();
            let start = station;
            station += length;
            let Some(style) = collectors.get(index) else { continue };
            let value = |property: u32, options: &[u32]| match property {
                PIECE_LENGTH => Some(LabelPart::format_value(options, length)),
                PIECE_RADIUS => radius.map(|r| LabelPart::format_value(options, r)),
                PIECE_START_STATION => Some(LabelPart::format_value(options, shown(start))),
                _ => None,
            };
            let at = |s: f64| frame.to_drawing(s, frame.elevation_min).x;
            for component in &style.components {
                // Anchored components sit at the piece's start, the rest
                // at its middle.
                let x = if component.anchor_point.is_some() { at(start) } else { at(start + length / 2.0) };
                let single = single_component(style, component);
                place(out, document, &single, Vector2::new(x, slot.top - slot.height / 2.0), 0.0, &value);
            }
        }
        Some(())
    }

    /// The band that names the tangents and curves of the profile.
    fn vertical_band(&self, out: &mut Decoded) -> Option<()> {
        let document = self.document;
        let view = self.profile_view()?;
        let frame = view.profile_view_frame()?;
        let slot = band_slot(document, view, self.handle)?;
        let collectors = band_collectors(document, slot.style);
        let pvis = slot.profiles.iter().map(|p| p.1.profile_pvis()).find(|v| v.len() >= 2)?;
        let at = |s: f64| frame.to_drawing(s, frame.elevation_min).x;
        let middle = slot.top - slot.height / 2.0;
        // Band label kinds: title, rising tangent, crest, sag, falling
        // tangent.
        for pair in pvis.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let run = b.point.x - a.point.x;
            if run <= 0.0 {
                continue;
            }
            let grade = (b.point.y - a.point.y) / run;
            let length = run - a.curve_length / 2.0 - b.curve_length / 2.0;
            let Some(style) = collectors.get(if grade >= 0.0 { 1 } else { 4 }) else { continue };
            let value = |property: u32, options: &[u32]| match property {
                TANGENT_LENGTH => Some(LabelPart::format_value(options, length)),
                p::TANGENT_GRADE => Some(LabelPart::format_value(options, grade)),
                _ => None,
            };
            let x = at(a.point.x + a.curve_length / 2.0 + length / 2.0);
            place(out, document, style, Vector2::new(x, middle), 0.0, &value);
        }
        for (i, pvi) in pvis.iter().enumerate().filter(|(_, v)| v.curve_length > 0.0) {
            let (Some(before), Some(after)) = (i.checked_sub(1).and_then(|j| pvis.get(j)), pvis.get(i + 1)) else { continue };
            let g1 = (pvi.point.y - before.point.y) / (pvi.point.x - before.point.x);
            let g2 = (after.point.y - pvi.point.y) / (after.point.x - pvi.point.x);
            let Some(style) = collectors.get(if g2 < g1 { 2 } else { 3 }) else { continue };
            let value = |property: u32, options: &[u32]| {
                (property == p::CURVE_LENGTH).then(|| LabelPart::format_value(options, pvi.curve_length))
            };
            place(out, document, style, Vector2::new(at(pvi.point.x), middle), 0.0, &value);
        }
        Some(())
    }

    /// The tangents, PVIs or curves of a profile in its view.
    fn profile(&self, kind: ProfileLabel, out: &mut Decoded) -> Option<()> {
        let document = self.document;
        let style = self.style.as_ref()?;
        let (handle, profile) = self
            .handles
            .iter()
            .find_map(|h| Some((*h, arch_of(document, *h, CivilKind::Profile)?)))?;
        let frame = self.profile_view()?.profile_view_frame()?;
        let pvis = profile.profile_pvis();
        // The group labels the elevations the profile holds: beside a
        // ground line that has moved off them they would be wrong.
        if !holds_its_ground(document, handle) {
            return None;
        }
        let shown = shown_stations(alignment_among(document, &profile.decode().handles));
        let labelled = labelled_pvis(kind, self.data, profile, &pvis);
        let labels = ProfileLabels { document, style, frame, pvis: &pvis, shown: &shown, scale: drawing_scale(document) };
        for (index, pvi) in pvis.iter().enumerate().filter(|(index, _)| labelled.contains(index)) {
            match kind {
                ProfileLabel::Tangent => labels.tangent(index, pvi, out),
                ProfileLabel::Pvi => labels.pvi(index, pvi, out),
                ProfileLabel::Sag | ProfileLabel::Crest => labels.curve(index, pvi, kind == ProfileLabel::Sag, out),
            }
        }
        Some(())
    }
}

/// The places in `pvis` a group labels: a tangent by the PVI it starts at.
/// The group names a tangent and a curve by its id.
fn labelled_pvis(kind: ProfileLabel, data: &ToolsetEntity, profile: &ToolsetEntity, pvis: &[Pvi]) -> Vec<usize> {
    let ids = data.label_entity_ids();
    let chain = profile.profile_entity_ids();
    let tangents: Vec<(i32, Option<f64>)> = chain.iter().filter(|e| !e.1).map(|e| (e.0, e.2)).collect();
    let mut curve_pvi = std::collections::HashMap::new();
    let mut seen = 0;
    for &(id, curve, _) in &chain {
        if curve {
            curve_pvi.insert(id, seen);
        } else {
            seen += 1;
        }
    }
    let pvi_records = pvi_records(data, &tangents);
    // Stations of the PVIs those records name.
    let pvi_stations: Vec<f64> = pvi_records
        .iter()
        .enumerate()
        .filter_map(|(i, record)| {
            let position = |id: i32| tangents.iter().position(|t| t.0 == id);
            let mut at: Vec<usize> = record.iter().filter_map(|id| position(*id)).collect();
            at.sort_unstable();
            match at.as_slice() {
                [0] if i == 0 => pvis.first().map(|p| p.point.x),
                [k] if *k + 1 == tangents.len() => pvis.last().map(|p| p.point.x),
                [k, ..] => tangents[*k].1.or_else(|| pvis.get(k + 1).map(|p| p.point.x)),
                [] => None,
            }
        })
        .collect();
    let labelled = |index: usize| -> bool {
        match kind {
            ProfileLabel::Tangent => tangents.get(index).is_some_and(|t| ids.contains(&t.0)),
            // Groups written without records label every PVI.
            ProfileLabel::Pvi => {
                pvi_records.is_empty() || pvis.get(index).is_some_and(|p| pvi_stations.iter().any(|s| (s - p.point.x).abs() < 1e-6))
            }
            ProfileLabel::Sag | ProfileLabel::Crest => ids.iter().any(|id| curve_pvi.get(id) == Some(&index)),
        }
    };
    (0..pvis.len()).filter(|index| labelled(*index)).collect()
}

/// The ids of the tangents each PVI label's record names: those on both
/// sides of its PVI, or the first or last tangent for the profile's start or
/// end.
fn pvi_records(data: &ToolsetEntity, tangents: &[(i32, Option<f64>)]) -> Vec<Vec<i32>> {
    let tangent_ids: Vec<i32> = tangents.iter().map(|t| t.0).collect();
    // A record's ids are followed within 140 bits by its
    // `0x00FC320C`; other values read the same way are not ids.
    const PVI_RECORD_END: i32 = 0x00FC_320C;
    let refs = data.label_entity_refs();
    let ends: Vec<usize> = refs.iter().filter(|r| r.1 == PVI_RECORD_END).map(|r| r.0).collect();
    let mut records: Vec<Vec<i32>> = Vec::new();
    let mut last_at = None;
    for &(at, id) in &refs {
        if !tangent_ids.contains(&id) || !ends.iter().any(|e| *e > at && *e - at <= 140) {
            continue;
        }
        match (records.last_mut(), last_at) {
            (Some(record), Some(prev)) if at - prev < 120 => record.push(id),
            _ => records.push(vec![id]),
        }
        last_at = Some(at);
    }
    records
}

fn grade(a: &Pvi, b: &Pvi) -> f64 {
    (b.point.y - a.point.y) / (b.point.x - a.point.x)
}

/// The labels of one profile in its view.
struct ProfileLabels<'a> {
    document: &'a document::Document,
    style: &'a LabelStyle,
    frame: ProfileViewFrame,
    pvis: &'a [Pvi],
    /// The station a raw one is shown as.
    shown: &'a dyn Fn(f64) -> f64,
    scale: f64,
}

impl ProfileLabels<'_> {
    fn grade_in(&self, index: usize) -> Option<f64> {
        let before = self.pvis.get(index.checked_sub(1)?)?;
        Some(grade(before, self.pvis.get(index)?))
    }

    fn grade_out(&self, index: usize) -> Option<f64> {
        Some(grade(self.pvis.get(index)?, self.pvis.get(index + 1)?))
    }

    fn inside(&self, q: Vector2) -> bool {
        q.x >= self.frame.station_min - 1e-6 && q.x <= self.frame.station_max + 1e-6
    }

    fn at(&self, q: Vector2) -> Vector2 {
        self.frame.to_drawing(q.x, q.y)
    }

    /// The grade of the tangent from `pvi` to the next one.
    fn tangent(&self, index: usize, pvi: &Pvi, out: &mut Decoded) {
        let (Some(next), Some(g)) = (self.pvis.get(index + 1), self.grade_out(index)) else {
            return;
        };
        // Half way along the straight part of the tangent:
        // from the end of this PVI's curve to the start of
        // the next one's.
        let mid = if g.is_finite() {
            let from = pvi.point.x + pvi.curve_length / 2.0;
            let to = next.point.x - next.curve_length / 2.0;
            let station = (from + to) / 2.0;
            Vector2::new(station, pvi.point.y + g * (station - pvi.point.x))
        } else {
            (pvi.point + next.point) * 0.5
        };
        if !self.inside(mid) {
            return;
        }
        let (a, b) = (self.at(pvi.point), self.at(next.point));
        let value = |property: u32, options: &[u32]| {
            (property == p::TANGENT_GRADE).then(|| {
                if g.is_finite() {
                    LabelPart::format_value(options, g)
                } else {
                    "Vertical".to_string()
                }
            })
        };
        place(out, self.document, self.style, self.at(mid), (b.y - a.y).atan2(b.x - a.x), &value);
    }

    fn pvi(&self, index: usize, pvi: &Pvi, out: &mut Decoded) {
        // A start or end past the view is labelled where the
        // profile crosses the view's edge.
        let edge = |point: Vector2, other: Option<&Pvi>| {
            let station = point.x.clamp(self.frame.station_min, self.frame.station_max);
            match other {
                Some(o) if station != point.x && o.point.x != point.x => {
                    Vector2::new(station, point.y + (o.point.y - point.y) * (station - point.x) / (o.point.x - point.x))
                }
                _ => point,
            }
        };
        let point = if index == 0 {
            edge(pvi.point, self.pvis.get(1))
        } else if index + 1 == self.pvis.len() {
            edge(pvi.point, index.checked_sub(1).and_then(|i| self.pvis.get(i)))
        } else {
            pvi.point
        };
        if !self.inside(point) {
            return;
        }
        let pvi = &Pvi { point, curve_length: pvi.curve_length };
        let q = self.at(pvi.point);
        let Some(&(length, angle)) = self.style.lines.first() else {
            return;
        };
        let top = q + Vector2::new(angle.cos(), angle.sin()) * (length * self.scale);
        styled(out, Some(label_line_style(self.style.layer)), vec![[q.x, q.y, 0.0], [top.x, top.y, 0.0]]);
        let value = |property: u32, options: &[u32]| match property {
            p::PVI_STATION => Some(LabelPart::format_value(options, (self.shown)(pvi.point.x))),
            p::PVI_ELEVATION => Some(LabelPart::format_value(options, pvi.point.y)),
            _ => None,
        };
        place(out, self.document, self.style, top, angle, &value);
    }

    /// The vertical curve at `pvi`, when it is a sag (`sags`) or a crest.
    fn curve(&self, index: usize, pvi: &Pvi, sags: bool, out: &mut Decoded) {
        let (Some(g0), Some(g1)) = (self.grade_in(index), self.grade_out(index)) else {
            return;
        };
        let sag = g1 > g0;
        let length = pvi.curve_length;
        if length <= 0.0 || sag != sags || !self.inside(pvi.point) {
            return;
        }
        let bvc = Vector2::new(pvi.point.x - length / 2.0, pvi.point.y - g0 * length / 2.0);
        let evc = Vector2::new(pvi.point.x + length / 2.0, pvi.point.y + g1 * length / 2.0);
        // Extreme point of the parabola, clamped to the curve.
        let t = (-g0 / (g1 - g0)).clamp(0.0, 1.0) * length;
        let extreme = Vector2::new(bvc.x + t, bvc.y + g0 * t + (g1 - g0) * t * t / (2.0 * length));
        let k = length / ((g1 - g0).abs() * 100.0);
        let value = |property: u32, options: &[u32]| {
            let v = match property {
                p::PVI_STATION => (self.shown)(pvi.point.x),
                p::PVI_ELEVATION => pvi.point.y,
                p::BVC_STATION => (self.shown)(bvc.x),
                p::BVC_ELEVATION => bvc.y,
                p::EVC_STATION => (self.shown)(evc.x),
                p::EVC_ELEVATION => evc.y,
                p::HIGH_POINT_STATION | p::LOW_POINT_STATION => (self.shown)(extreme.x),
                p::HIGH_POINT_ELEVATION | p::LOW_POINT_ELEVATION => extreme.y,
                p::K_VALUE => k,
                p::CURVE_LENGTH => length,
                _ => return None,
            };
            Some(LabelPart::format_value(options, v))
        };
        let (a, b) = (self.at(bvc), self.at(evc));
        let dy = if sag { -0.03 } else { 0.03 } * self.scale;
        // The start and end lines mark the curve's ends when
        // the style shows them.
        if self.style.shown_lines > 0 {
            for q in [a, b] {
                line(out, vec![[q.x, q.y, 0.0], [q.x, q.y + dy, 0.0]]);
            }
        }
        // A component naming the curve's start or end hangs
        // from that end's mark; the rest from the PVI.
        let names = |c: &LabelText, wanted: &[u32]| {
            c.content.iter().any(|part| matches!(part, LabelPart::Field { property, .. } if wanted.contains(property)))
        };
        for component in &self.style.components {
            let from = if names(component, &[p::BVC_STATION, p::BVC_ELEVATION]) {
                a
            } else if names(component, &[p::EVC_STATION, p::EVC_ELEVATION]) {
                b
            } else {
                self.at(pvi.point)
            };
            let single = single_component(self.style, component);
            place(out, self.document, &single, from + Vector2::new(0.0, dy), std::f64::consts::FRAC_PI_2, &value);
        }
    }
}
