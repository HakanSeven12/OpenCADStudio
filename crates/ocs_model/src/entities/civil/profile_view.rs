//! Profile views and their bands, with the sample lines they share the
//! graph with.

use super::*;

/// Station/elevation label properties Civil 3D writes for profile views.
pub(super) const ELEVATION: u32 = 33_652_743;
/// Elevations of a data band's first and second profile.
pub(super) const EG_ELEVATION: u32 = 33_661_044;
pub(super) const FG_ELEVATION: u32 = 33_661_045;

/// Each sample line as a perpendicular across the parent alignment.
pub(super) fn sample_lines(
    data: &ToolsetEntity,
    document: &document::Document,
) -> Option<Vec<(f64, Vector2, Vector2)>> {
    let alignment = data
        .decode()
        .handles
        .iter()
        .find_map(|h| arch_of(document, *h, CivilKind::Alignment))?;
    let lines = data.sample_lines()?;
    let start = alignment.alignment_start_station().unwrap_or(0.0);
    let runs = alignment.alignment_polylines();
    let run = runs.first()?;
    Some(
        lines
            .stations
            .iter()
            .filter_map(|station| {
                let (p, d) = point_at(run, station - start)?;
                let n = Vector2::new(-d.y, d.x);
                Some((*station, p + n * lines.left, p - n * lines.right))
            })
            .collect(),
    )
}

pub(super) fn sample_line_points(data: &ToolsetEntity, document: &document::Document) -> Option<Vec<[f64; 3]>> {
    Some(chains(
        sample_lines(data, document)?
            .into_iter()
            .map(|(_, a, b)| vec![[a.x, a.y, 0.0], [b.x, b.y, 0.0]]),
    ))
}

/// A band's place under its profile view.
pub(super) struct BandSlot<'a> {
    pub(super) style: &'a ToolsetObject,
    /// The band's first and second profile, with their handles.
    pub(super) profiles: Vec<(u64, &'a ToolsetEntity)>,
    pub(super) top: f64,
    pub(super) height: f64,
}

fn is_band_style(name: &str) -> bool {
    name.starts_with("AECC_PROFILE_VIEW_") && name.ends_with("_BAND_STYLE")
}

/// The band a band label group labels. A view written from Civil 3D 2018
/// on lists its band label groups first in its references, in band order;
/// an older view lists none, and its only band is the group's. Each band
/// is then `style, null, alignment, profile 1, profile 2` among the view's
/// references. Bands hang below the view, each below the one before.
// ponytail: no gap between bands (none in the drawings seen); read the
// view's per-band gap once a drawing sets one.
pub(super) fn band_slot<'a>(document: &'a document::Document, view: &'a ToolsetEntity, group: u64) -> Option<BandSlot<'a>> {
    let handles = view.decode().handles;
    let bands: Vec<usize> = (0..handles.len())
        .filter(|&i| object_arch(document, handles[i]).is_some_and(|o| is_band_style(&o.dxf_name)))
        .collect();
    let index = match handles.iter().position(|h| *h == group) {
        Some(i) => i,
        None if bands.len() == 1 => 0,
        None => return None,
    };
    let scale = drawing_scale(document);
    let frame = view.profile_view_frame()?;
    let mut top = frame.origin.y;
    for (k, &at) in bands.iter().enumerate() {
        let style = object_arch(document, handles[at])?;
        let height = style.band_height().unwrap_or(0.0) * scale;
        if k == index {
            let profiles = handles
                .get(at + 3..at + 5)?
                .iter()
                .filter_map(|h| Some((*h, arch_of(document, *h, CivilKind::Profile)?)))
                .collect();
            return Some(BandSlot { style, profiles, top, height });
        }
        top -= height;
    }
    None
}

/// Label styles of a band style, one per band label kind.
pub(super) fn band_collectors(document: &document::Document, band: &ToolsetObject) -> Vec<LabelStyle> {
    band.decode()
        .handles
        .iter()
        .filter_map(|h| object_arch(document, *h))
        .filter(|o| o.dxf_name == "AECC_LABEL_COLLECTOR_STYLE")
        .map(|o| collector(document, o))
        .collect()
}

/// A data band's texts at `x`, each hanging from the band's top, middle or
/// bottom.
pub(super) fn band_texts(
    out: &mut Decoded,
    document: &document::Document,
    style: &LabelStyle,
    x: f64,
    top: f64,
    height: f64,
    value: &dyn Fn(u32, &[u32]) -> Option<String>,
) {
    for text in &style.components {
        // An anchor the style does not store reads as the band's middle.
        let y = match text.anchor_point {
            Some(1) | None => top - height / 2.0,
            Some(2) => top - height,
            _ => top,
        };
        let single = LabelStyle {
            layer: style.layer,
            components: vec![text.clone()],
            colors: Vec::new(),
            ticks: Vec::new(),
            lines: Vec::new(),
            shown_lines: 0,
            font: style.font.clone(),
        };
        place(out, document, &single, Vector2::new(x, y), 0.0, value);
    }
}

/// Horizontal geometry band fields: a piece's length, radius and start
/// station.
pub(super) const PIECE_LENGTH: u32 = 33_607_936;
pub(super) const PIECE_RADIUS: u32 = 33_608_069;
pub(super) const PIECE_START_STATION: u32 = 33_607_937;
/// Reference text field: the referenced profile's elevation at the label.
pub(super) const REFERENCE_PROFILE_ELEVATION: u32 = 33_618_432;
/// Reference text field: the referenced profile's grade at the label.
pub(super) const REFERENCE_PROFILE_GRADE: u32 = 33_618_433;
/// Vertical geometry band field: a tangent's horizontal length.
pub(super) const TANGENT_LENGTH: u32 = 33_616_386;

/// Grade at a station on station/elevation runs: the segment's ahead of
/// it.
pub(super) fn grade_at(runs: &[Vec<Vector2>], station: f64) -> Option<f64> {
    runs.iter().find_map(|run| {
        run.windows(2).find_map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            (a.x <= station && station < b.x).then(|| (b.y - a.y) / (b.x - a.x))
        })
    })
}

/// Elevation of a station on station/elevation runs.
pub(super) fn elevation_at(runs: &[Vec<Vector2>], station: f64) -> Option<f64> {
    // A station a rounding past a run's end still reads its end.
    const SLACK: f64 = 1e-7;
    runs.iter().find_map(|run| {
        run.windows(2).find_map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            (a.x - SLACK <= station && station <= b.x + SLACK && b.x > a.x)
                .then(|| a.y + (b.y - a.y) * (station.clamp(a.x, b.x) - a.x) / (b.x - a.x))
        })
    })
}

/// Profile view style components (`ProfileViewDisplayStyleType`, in
/// record order): per axis the line, its major and minor annotation and
/// ticks; then the grid.
const VIEW_TITLE: usize = 0;
const VIEW_LEFT: usize = 1;
const VIEW_RIGHT: usize = 7;
const VIEW_TOP: usize = 13;
const VIEW_BOTTOM: usize = 19;
const VIEW_GRID_HORIZONTAL_MAJOR: usize = 25;
const VIEW_GRID_HORIZONTAL_MINOR: usize = 26;
const VIEW_GRID_VERTICAL_MAJOR: usize = 27;
const VIEW_GRID_VERTICAL_MINOR: usize = 28;
const VIEW_GRID_GEOMETRY_POINTS: usize = 29;
/// A mass haul view has an axis more, at volume 0, ahead of its grid.
const VIEW_MIDDLE: usize = 25;
const AXIS_COMPONENTS: usize = 6;
/// Offsets from an axis's line component to its other components.
const AXIS_TITLE: usize = 1;
const AXIS_MAJOR_ANNOTATION: usize = 2;
const AXIS_MINOR_ANNOTATION: usize = 3;
const AXIS_MAJOR_TICKS: usize = 4;
const AXIS_MINOR_TICKS: usize = 5;

/// Profile style components in profile views: a leading record, then
/// `ProfileDisplayStyleProfileType` in value order.
const PROFILE_LINE: usize = 1;
const PROFILE_CURVE: usize = 2;
const PROFILE_SYMMETRICAL_PARABOLA: usize = 3;
const PROFILE_ASYMMETRICAL_PARABOLA: usize = 4;
const PROFILE_LINE_EXTENSIONS: usize = 6;
/// Data band style: ticks at the band's major stations.
pub(super) const BAND_MAJOR_TICKS: usize = 3;

/// Multiples of `step` from `from` to `to`, both ends included.
fn multiples(from: f64, to: f64, step: f64) -> Vec<f64> {
    if step.is_nan() || step <= 0.0 || to < from {
        return Vec::new();
    }
    let eps = 1e-9 * step.max(1.0);
    let first = (from / step - eps).ceil() as i64;
    let last = (to / step + eps).floor() as i64;
    (first..=last.min(first + 10_000)).map(|i| i as f64 * step).collect()
}

/// Writes the lines of a title upwards from its foot. `height` is its text
/// height; with `column` 0 it starts there, with 1 it ends there.
fn write_title(document: &document::Document, out: &mut Decoded, style: ProxyStyle, lines: Vec<String>, [x, y]: [f64; 2], (height, rotation, column): (f64, f64, f64)) {
    let mut lines: Vec<String> = lines.into_iter().map(|line| line.trim_end().to_string()).collect();
    // Blank lines at its end do not lift it.
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    let foot = Vector2::new(x, y);
    let up = Vector2::new(-rotation.sin(), rotation.cos());
    for (above, text) in lines.into_iter().rev().enumerate().filter(|(_, line)| !line.trim().is_empty()) {
        let p = foot + up * (height * LINE_SPACING * above as f64);
        out.texts.push(ProxyText {
            position: [p.x, p.y, 0.0],
            height,
            rotation,
            width_factor: 1.0,
            oblique: 0.0,
            text: text.trim().to_string(),
            font: label_font(document),
            typeface: None,
            style,
            align: [column, 0.0],
        });
    }
}

/// The grid of a view: its elevations at the intervals of the `left` axis,
/// its stations at those of the `bottom` one.
fn view_grid(out: &mut Decoded, style: &dyn Fn(usize) -> Option<ProxyStyle>, (s0, s1, e0, e1): (f64, f64, f64, f64), at: &dyn Fn(f64, f64) -> [f64; 3], left: ViewAxis, bottom: ViewAxis) {
    for elevation in multiples(e0, e1, left.major_interval) {
        styled(out, style(VIEW_GRID_HORIZONTAL_MAJOR), vec![at(s0, elevation), at(s1, elevation)]);
    }
    for elevation in multiples(e0, e1, left.minor_interval) {
        styled(out, style(VIEW_GRID_HORIZONTAL_MINOR), vec![at(s0, elevation), at(s1, elevation)]);
    }
    for station in multiples(s0, s1, bottom.major_interval) {
        styled(out, style(VIEW_GRID_VERTICAL_MAJOR), vec![at(station, e0), at(station, e1)]);
    }
    for station in multiples(s0, s1, bottom.minor_interval) {
        styled(out, style(VIEW_GRID_VERTICAL_MINOR), vec![at(station, e0), at(station, e1)]);
    }
}

/// What the view of a profile or a section is drawn over.
pub(super) struct GraphPlace<'a> {
    /// The lowest and highest station or offset, then elevation.
    pub(super) range: (f64, f64, f64, f64),
    /// Where a station and an elevation are drawn.
    pub(super) at: &'a dyn Fn(f64, f64) -> [f64; 3],
    /// Where a vertical line of its own runs.
    pub(super) marks: &'a [f64],
}

/// The frame, the grid and the axes of the view of a profile or a section:
/// `shown` is what its horizontal axes read for a value, and `field` what a
/// field of its titles reads.
pub(super) fn graph(
    document: &document::Document,
    view_style: Option<&ToolsetObject>,
    GraphPlace { range: (s0, s1, e0, e1), at, marks }: GraphPlace,
    shown: &dyn Fn(f64) -> f64,
    field: &dyn Fn(u32, &[u32]) -> Option<String>,
    out: &mut Decoded,
) {
    let components = view_style.map(|s| s.display_components(|h| document.layers.iter().any(|l| l.handle.value() == h)));
    let style = |index| component(document, components.as_deref(), index);
    let scale = drawing_scale(document);
    let mass_haul = view_style.filter(|s| s.dxf_name == "AECC_MASS_HAUL_VIEW_STYLE");
    let grid = if mass_haul.is_some() { AXIS_COMPONENTS } else { 0 };
    let middle = mass_haul.filter(|_| (e0..=e1).contains(&0.0));
    if middle.is_some() {
        styled(out, style(VIEW_MIDDLE), vec![at(s0, 0.0), at(s1, 0.0)]);
    }
    let middle = middle.and_then(|s| s.mass_haul_middle_axis());
    styled(out, style(VIEW_LEFT), vec![at(s0, e0), at(s0, e1)]);
    styled(out, style(VIEW_RIGHT), vec![at(s1, e0), at(s1, e1)]);
    styled(out, style(VIEW_TOP), vec![at(s0, e1), at(s1, e1)]);
    styled(out, style(VIEW_BOTTOM), vec![at(s0, e0), at(s1, e0)]);
    for &along in marks {
        if (s0..=s1).contains(&along) {
            styled(out, style(grid + VIEW_GRID_GEOMETRY_POINTS), vec![at(along, e0), at(along, e1)]);
        }
    }
    // What a label of the style reads, the value of an axis in its own field.
    let written = |label: &str, axis: Option<f64>| -> Option<Vec<String>> {
        let content = parse_format(label);
        written_lines(&content, &|property, options| match axis {
            Some(value) => Some(LabelPart::format_value(options, value)),
            None => field(property, options),
        })
    };
    let texts = view_style.and_then(|s| s.view_texts());
    // A title stands on its place, moved by its offset.
    let mut title = |index: usize, label: &str, [x, y, _]: [f64; 3], offset: [f64; 2], (height, rotation, column): (f64, f64, f64)| {
        let Some((style, lines)) = style(index).zip(written(label, None)) else { return };
        write_title(document, out, style, lines, [x + offset[0] * scale, y + offset[1] * scale], (height * scale, rotation, column));
    };
    if let Some((name, axes)) = &texts {
        let part = |low: f64, high: f64, place: i32| low + (high - low) * f64::from(place.clamp(0, 2)) / 2.0;
        // Top, bottom, left, right; along the first two it starts at the
        // left, along the others at the top.
        let (along, up, column) = match name.location {
            0 | 1 => (part(s0, s1, name.justification), if name.location == 0 { e1 } else { e0 }, f64::from(name.justification.clamp(0, 2)) / 2.0),
            side => (if side == 2 { s0 } else { s1 }, part(e1, e0, name.justification), if side == 2 { 1.0 } else { 0.0 }),
        };
        title(VIEW_TITLE, &name.text, at(along, up), name.offset, (name.text_height, 0.0, column));
        // ponytail: measured with titles at the middle of their axis; one at
        // an end is centred on that end as well.
        for (axis, line, station) in [(&axes[0], VIEW_LEFT, Some(s0)), (&axes[1], VIEW_RIGHT, Some(s1)), (&axes[2], VIEW_TOP, None), (&axes[3], VIEW_BOTTOM, None)] {
            let name = &axis.title;
            let place = match station {
                Some(station) => at(station, part(e0, e1, name.location)),
                None => at(part(s1, s0, name.location), if line == VIEW_TOP { e1 } else { e0 }),
            };
            title(line + AXIS_TITLE, &name.text, place, name.offset, (name.text_height, name.rotation, 0.5));
        }
        if let Some(name) = middle.as_ref().map(|axis| &axis.title) {
            let place = at(part(s1, s0, name.location), 0.0);
            title(VIEW_MIDDLE + AXIS_TITLE, &name.text, place, name.offset, (name.text_height, name.rotation, 0.5));
        }
    }
    if let Some(axes) = view_style.and_then(|s| s.profile_view_axes()) {
        view_grid(out, &|index| style(grid + index), (s0, s1, e0, e1), at, axes.left, axes.bottom);
        let labels = |side: usize| texts.as_ref().map(|(_, axes)| [&axes[side].minor.label, &axes[side].major.label]);
        // (labels, axis, line component, ticks run along stations, fixed
        // value, outward direction, text alignment)
        let sides = [
            (labels(0), axes.left, VIEW_LEFT, false, s0, Vector2::new(-1.0, 0.0), [1.0, 0.5]),
            (labels(1), axes.right, VIEW_RIGHT, false, s1, Vector2::new(1.0, 0.0), [0.0, 0.5]),
            (labels(2), axes.top, VIEW_TOP, true, e1, Vector2::new(0.0, 1.0), [0.5, 0.0]),
            (labels(3), axes.bottom, VIEW_BOTTOM, true, e0, Vector2::new(0.0, -1.0), [0.5, 1.0]),
        ];
        let middle = middle.as_ref().map(|m| {
            let axis = ViewAxis {
                major_interval: m.major.interval,
                minor_interval: m.minor.interval,
                major_tick_size: m.major.size,
                minor_tick_size: m.minor.size,
                major_text_height: m.major.text_height,
                minor_text_height: m.minor.text_height,
            };
            (Some([&m.minor.label, &m.major.label]), axis, VIEW_MIDDLE, true, 0.0, Vector2::new(0.0, -1.0), [0.5, 1.0])
        });
        for (labels, axis, line, along_stations, fixed, outward, align) in sides.into_iter().chain(middle) {
            let (from, to) = if along_stations { (s0, s1) } else { (e0, e1) };
            let point = |v: f64| {
                let [x, y, _] = if along_stations { at(v, fixed) } else { at(fixed, v) };
                Vector2::new(x, y)
            };
            for (which, (interval, size, height, ticks, annotation)) in [
                (axis.minor_interval, axis.minor_tick_size, axis.minor_text_height, AXIS_MINOR_TICKS, AXIS_MINOR_ANNOTATION),
                (axis.major_interval, axis.major_tick_size, axis.major_text_height, AXIS_MAJOR_TICKS, AXIS_MAJOR_ANNOTATION),
            ]
            .into_iter()
            .enumerate()
            {
                let half = size * scale / 2.0;
                let mut values: Vec<(f64, bool)> = multiples(from, to, interval).into_iter().map(|v| (v, true)).collect();
                // A station axis also labels the view's first and last
                // station, without a tick of its own.
                if along_stations && annotation == AXIS_MAJOR_ANNOTATION {
                    for end in [from, to] {
                        if !values.iter().any(|(v, _)| (v - end).abs() < 1e-6) {
                            values.push((end, false));
                        }
                    }
                }
                for (value, tick) in values {
                    let p = point(value);
                    let (a, b) = (p - outward * half, p + outward * half);
                    if tick {
                        styled(out, style(line + ticks), vec![[a.x, a.y, 0.0], [b.x, b.y, 0.0]]);
                    }
                    if let Some(text_style) = style(line + annotation) {
                        out.texts.push(ProxyText {
                            position: [b.x, b.y, 0.0],
                            height: height * scale,
                            rotation: 0.0,
                            width_factor: 1.0,
                            oblique: 0.0,
                            text: labels
                                .and_then(|labels| written(labels[which], Some(if along_stations { shown(value) } else { value })))
                                .map(|lines| lines.join(" "))
                                .unwrap_or_default(),
                            font: label_font(document),
                            typeface: None,
                            style: text_style,
                            align,
                        });
                    }
                }
            }
        }
    }
}

/// Axes, ticks, annotation, grid and profiles of a profile view, each
/// styled by its component; profiles by the style the view gives them.
pub(super) fn profile_view(data: &ToolsetEntity, document: &document::Document, out: &mut Decoded) -> Option<()> {
    let frame = data.profile_view_frame()?;
    let handles = data.decode().handles;
    let view_style = handles
        .iter()
        .filter_map(|h| object_arch(document, *h))
        .find(|o| o.dxf_name == "AECC_PROFILE_VIEW_STYLE");
    let alignment = handles.iter().find_map(|h| arch_of(document, *h, CivilKind::Alignment));
    // A vertical line at every geometry point of the view's alignment.
    let marks: Vec<f64> = alignment
        .into_iter()
        .flat_map(|alignment| {
            let start = alignment.alignment_start_station().unwrap_or(0.0);
            alignment.alignment_geometry_points().into_iter().map(move |point| start + point.distance)
        })
        .collect();
    let at = |station: f64, elevation: f64| {
        let p = frame.to_drawing(station, elevation);
        [p.x, p.y, 0.0]
    };
    let range = (frame.station_min, frame.station_max, frame.elevation_min, frame.elevation_max);
    let shown = shown_stations(alignment_among(document, &handles));
    let field = views::profile_field(&frame, &handles, document);
    graph(document, view_style, GraphPlace { range, at: &at, marks: &marks }, &shown, &field, out);
    // The view lists each profile, followed by the style it draws that
    // profile with; without one the profile's own style applies.
    // The view's bands list profiles again; each profile draws once.
    let mut drawn: Vec<u64> = Vec::new();
    for (index, handle) in handles.iter().enumerate() {
        let Some(profile) = profile_entity(document, *handle) else {
            continue;
        };
        if drawn.contains(handle) {
            continue;
        }
        drawn.push(*handle);
        let given = handles
            .get(index + 1)
            .and_then(|h| object_arch(document, *h))
            .filter(|o| o.dxf_name == "AECC_PROFILE_STYLE")
            .map(|o| o.display_components(|h| document.layers.iter().any(|l| l.handle.value() == h)));
        let profile_components =
            given.or_else(|| profile
                .decode()
                .handles
                .iter()
                .filter_map(|h| object_arch(document, *h))
                .find(|o| o.dxf_name == "AECC_PROFILE_STYLE")
                .map(|o| o.display_components(|h| document.layers.iter().any(|l| l.handle.value() == h))));
        // A profile that follows a surface: the ground as it is now, open
        // where the surface is missing.
        if let Some(ground) = ground::live_ground(document, *handle) {
            let ground_style = component(document, profile_components.as_deref(), PROFILE_LINE);
            for run in ground {
                let run: Vec<[f64; 2]> = run.iter().map(|p| [p.x, p.y]).collect();
                for part in views::between(&run, frame.station_min, frame.station_max) {
                    styled(out, ground_style, part.into_iter().map(|[station, elevation]| at(station, elevation)).collect());
                }
            }
            continue;
        }
        for (piece, run) in profile.profile_pieces() {
            let index = match piece {
                ProfilePiece::Tangent => PROFILE_LINE,
                ProfilePiece::Circular => PROFILE_CURVE,
                ProfilePiece::Parabola => PROFILE_SYMMETRICAL_PARABOLA,
                ProfilePiece::AsymmetricParabola => PROFILE_ASYMMETRICAL_PARABOLA,
            };
            let piece_style = component(document, profile_components.as_deref(), index);
            for clipped in clip_to_view(&frame, &run) {
                styled(out, piece_style, clipped);
            }
        }
        // Tangents carried on to the PVI over each vertical curve.
        let extension_style = component(document, profile_components.as_deref(), PROFILE_LINE_EXTENSIONS);
        for w in profile.profile_pvis().windows(3) {
            let (a, pvi, b) = (w[0].point, w[1], w[2].point);
            let half = pvi.curve_length / 2.0;
            if half <= 0.0 {
                continue;
            }
            let p = pvi.point;
            let grade = |q: Vector2| (p.y - q.y) / (p.x - q.x);
            let run = [
                Vector2::new(p.x - half, p.y - grade(a) * half),
                p,
                Vector2::new(p.x + half, p.y + grade(b) * half),
            ];
            for clipped in clip_to_view(&frame, &run) {
                styled(out, extension_style, clipped);
            }
        }
    }
    views::parts_in_profile(&frame, &handles, document, out);
    Some(())
}
