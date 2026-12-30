use super::point_residuals::PointResiduals;
/// Tag for pre-baked snap candidates stored inside a WireModel.
/// Kept separate from `snap::SnapType` to avoid circular module dependencies.
#[derive(Clone, Copy, Debug)]
pub enum SnapHint {
    /// Geometric center of a circle, arc, or ellipse.
    Center,
    /// Centre of one arc segment of a chain (a polyline). Snaps like
    /// `Center`, but does not make the wire count as round.
    ArcCenter,
    /// Area centroid of a closed polyline.
    GeometricCenter,
    /// Point entity location.
    Node,
    /// 0 / 90 / 180 / 270 ° point on a circle/arc (within arc span).
    Quadrant,
    /// Insertion point of text or block.
    Insertion,
    /// Midpoint of a curve that has one well-defined midpoint (an arc's
    /// arc-length centre, a spline's `t = 0.5`). Lines / polylines do
    /// not use this — their midpoints are derived from `key_vertices`.
    Midpoint,
    /// An end of a curve that is not a chain of straight segments — an arc,
    /// an elliptical arc, a spline.
    ///
    /// Such a curve cannot put its ends in `key_vertices`: consecutive
    /// entries there are taken to be joined by a straight segment, so an
    /// arc's two ends would also produce a midpoint snap out on the chord,
    /// which is not on the geometry.
    Endpoint,
    /// B-rep corner of a 3D solid. Maps to the separate 3D snap system
    /// (`SnapType::Vertex`), never to the 2D modes.
    Vertex,
    /// Centre of a 3D solid B-rep edge. Maps to the separate 3D snap system
    /// (`SnapType::EdgeMidpoint`), never to the 2D modes.
    EdgeMidpoint,
    /// Centre of a 3D solid B-rep face. Maps to the separate 3D snap system
    /// (`SnapType::FaceCenter`), never to the 2D modes.
    FaceCenter,
    /// NURBS knot location on a spline entity. Maps to the separate 3D snap
    /// system (`SnapType::Knot`), never to the 2D modes.
    Knot,
}

/// Geometric primitive used by the tangent-snap engine.
#[derive(Clone, Debug, PartialEq)]
pub enum TangentGeom {
    /// Infinite line through these two world-space points.
    Line { p1: [f32; 3], p2: [f32; 3] },
    /// Complete circle.
    Circle { center: [f32; 3], radius: f32 },
    /// Complete circle in an arbitrary world-space plane.
    PlanarCircle {
        center: [f64; 3],
        axis_x: [f64; 3],
        axis_y: [f64; 3],
        radius: f64,
    },
    /// Bounded circular arc in its world-space plane.
    Arc {
        center: [f64; 3],
        axis_x: [f64; 3],
        axis_y: [f64; 3],
        radius: f64,
        start_angle: f64,
        end_angle: f64,
    },
    /// Ellipse or elliptical arc in an arbitrary world-space plane.
    PlanarEllipse {
        center: [f64; 3],
        major_axis: [f64; 3],
        normal: [f64; 3],
        minor_axis_ratio: f64,
        start_param: f64,
        end_param: f64,
    },
}

impl TangentGeom {
    pub fn translated(&self, delta: glam::DVec3) -> Self {
        match self {
            Self::Line { p1, p2 } => Self::Line {
                p1: [
                    p1[0] + delta.x as f32,
                    p1[1] + delta.y as f32,
                    p1[2] + delta.z as f32,
                ],
                p2: [
                    p2[0] + delta.x as f32,
                    p2[1] + delta.y as f32,
                    p2[2] + delta.z as f32,
                ],
            },
            Self::Circle { center, radius } => Self::Circle {
                center: [
                    center[0] + delta.x as f32,
                    center[1] + delta.y as f32,
                    center[2] + delta.z as f32,
                ],
                radius: *radius,
            },
            Self::PlanarCircle {
                center,
                axis_x,
                axis_y,
                radius,
            } => Self::PlanarCircle {
                center: [
                    center[0] + delta.x,
                    center[1] + delta.y,
                    center[2] + delta.z,
                ],
                axis_x: *axis_x,
                axis_y: *axis_y,
                radius: *radius,
            },
            Self::Arc {
                center,
                axis_x,
                axis_y,
                radius,
                start_angle,
                end_angle,
            } => Self::Arc {
                center: [
                    center[0] + delta.x,
                    center[1] + delta.y,
                    center[2] + delta.z,
                ],
                axis_x: *axis_x,
                axis_y: *axis_y,
                radius: *radius,
                start_angle: *start_angle,
                end_angle: *end_angle,
            },
            Self::PlanarEllipse {
                center,
                major_axis,
                normal,
                minor_axis_ratio,
                start_param,
                end_param,
            } => Self::PlanarEllipse {
                center: [
                    center[0] + delta.x,
                    center[1] + delta.y,
                    center[2] + delta.z,
                ],
                major_axis: *major_axis,
                normal: *normal,
                minor_axis_ratio: *minor_axis_ratio,
                start_param: *start_param,
                end_param: *end_param,
            },
        }
    }

    pub fn rotated(&self, center: glam::DVec3, axis: glam::DVec3, angle_rad: f64) -> Self {
        let quat = glam::DQuat::from_axis_angle(axis.normalize_or(glam::DVec3::Z), angle_rad);
        let rot_pt =
            |p: [f64; 3]| (center + quat * (glam::DVec3::from_array(p) - center)).to_array();
        let rot_vec = |v: [f64; 3]| (quat * glam::DVec3::from_array(v)).to_array();
        match self {
            Self::Line { p1, p2 } => {
                let p1_d = [p1[0] as f64, p1[1] as f64, p1[2] as f64];
                let p2_d = [p2[0] as f64, p2[1] as f64, p2[2] as f64];
                let r1 = rot_pt(p1_d);
                let r2 = rot_pt(p2_d);
                Self::Line {
                    p1: [r1[0] as f32, r1[1] as f32, r1[2] as f32],
                    p2: [r2[0] as f32, r2[1] as f32, r2[2] as f32],
                }
            }
            Self::Circle { center: c, radius } => {
                let c_d = [c[0] as f64, c[1] as f64, c[2] as f64];
                let rc = rot_pt(c_d);
                Self::Circle {
                    center: [rc[0] as f32, rc[1] as f32, rc[2] as f32],
                    radius: *radius,
                }
            }
            Self::PlanarCircle {
                center: c,
                axis_x,
                axis_y,
                radius,
            } => Self::PlanarCircle {
                center: rot_pt(*c),
                axis_x: rot_vec(*axis_x),
                axis_y: rot_vec(*axis_y),
                radius: *radius,
            },
            Self::Arc {
                center: c,
                axis_x,
                axis_y,
                radius,
                start_angle,
                end_angle,
            } => Self::Arc {
                center: rot_pt(*c),
                axis_x: rot_vec(*axis_x),
                axis_y: rot_vec(*axis_y),
                radius: *radius,
                start_angle: *start_angle,
                end_angle: *end_angle,
            },
            Self::PlanarEllipse {
                center: c,
                major_axis,
                normal,
                minor_axis_ratio,
                start_param,
                end_param,
            } => Self::PlanarEllipse {
                center: rot_pt(*c),
                major_axis: rot_vec(*major_axis),
                normal: rot_vec(*normal),
                minor_axis_ratio: *minor_axis_ratio,
                start_param: *start_param,
                end_param: *end_param,
            },
        }
    }

    pub fn scaled(&self, center: glam::DVec3, factor: f64) -> Self {
        let scale_pt =
            |p: [f64; 3]| (center + (glam::DVec3::from_array(p) - center) * factor).to_array();
        match self {
            Self::Line { p1, p2 } => {
                let p1_d = [p1[0] as f64, p1[1] as f64, p1[2] as f64];
                let p2_d = [p2[0] as f64, p2[1] as f64, p2[2] as f64];
                let s1 = scale_pt(p1_d);
                let s2 = scale_pt(p2_d);
                Self::Line {
                    p1: [s1[0] as f32, s1[1] as f32, s1[2] as f32],
                    p2: [s2[0] as f32, s2[1] as f32, s2[2] as f32],
                }
            }
            Self::Circle { center: c, radius } => {
                let c_d = [c[0] as f64, c[1] as f64, c[2] as f64];
                let sc = scale_pt(c_d);
                Self::Circle {
                    center: [sc[0] as f32, sc[1] as f32, sc[2] as f32],
                    radius: *radius * factor.abs() as f32,
                }
            }
            Self::PlanarCircle {
                center: c,
                axis_x,
                axis_y,
                radius,
            } => Self::PlanarCircle {
                center: scale_pt(*c),
                axis_x: *axis_x,
                axis_y: *axis_y,
                radius: *radius * factor.abs(),
            },
            Self::Arc {
                center: c,
                axis_x,
                axis_y,
                radius,
                start_angle,
                end_angle,
            } => Self::Arc {
                center: scale_pt(*c),
                axis_x: *axis_x,
                axis_y: *axis_y,
                radius: *radius * factor.abs(),
                start_angle: *start_angle,
                end_angle: *end_angle,
            },
            Self::PlanarEllipse {
                center: c,
                major_axis,
                normal,
                minor_axis_ratio,
                start_param,
                end_param,
            } => Self::PlanarEllipse {
                center: scale_pt(*c),
                major_axis: (glam::DVec3::from_array(*major_axis) * factor.abs()).to_array(),
                normal: *normal,
                minor_axis_ratio: *minor_axis_ratio,
                start_param: *start_param,
                end_param: *end_param,
            },
        }
    }

    pub fn mirrored(&self, p1: glam::DVec3, normal: glam::DVec3) -> Self {
        let refl_pt = |p: [f64; 3]| {
            let pt = glam::DVec3::from_array(p);
            (pt - 2.0 * normal.dot(pt - p1) * normal).to_array()
        };
        let refl_vec = |v: [f64; 3]| {
            let vec = glam::DVec3::from_array(v);
            (vec - 2.0 * normal.dot(vec) * normal).to_array()
        };
        match self {
            Self::Line { p1: lp1, p2: lp2 } => {
                let p1_d = [lp1[0] as f64, lp1[1] as f64, lp1[2] as f64];
                let p2_d = [lp2[0] as f64, lp2[1] as f64, lp2[2] as f64];
                let m1 = refl_pt(p1_d);
                let m2 = refl_pt(p2_d);
                Self::Line {
                    p1: [m1[0] as f32, m1[1] as f32, m1[2] as f32],
                    p2: [m2[0] as f32, m2[1] as f32, m2[2] as f32],
                }
            }
            Self::Circle { center: c, radius } => {
                let c_d = [c[0] as f64, c[1] as f64, c[2] as f64];
                let mc = refl_pt(c_d);
                Self::Circle {
                    center: [mc[0] as f32, mc[1] as f32, mc[2] as f32],
                    radius: *radius,
                }
            }
            Self::PlanarCircle {
                center: c,
                axis_x,
                axis_y,
                radius,
            } => {
                let ax = refl_vec(*axis_x);
                let ay = refl_vec(*axis_y);
                Self::PlanarCircle {
                    center: refl_pt(*c),
                    axis_x: ax,
                    axis_y: [-ay[0], -ay[1], -ay[2]],
                    radius: *radius,
                }
            }
            Self::Arc {
                center: c,
                axis_x,
                axis_y,
                radius,
                start_angle,
                end_angle,
            } => {
                let ax = refl_vec(*axis_x);
                let ay = refl_vec(*axis_y);
                Self::Arc {
                    center: refl_pt(*c),
                    axis_x: ax,
                    axis_y: [-ay[0], -ay[1], -ay[2]],
                    radius: *radius,
                    start_angle: -end_angle,
                    end_angle: -start_angle,
                }
            }
            Self::PlanarEllipse {
                center: c,
                major_axis,
                normal: n,
                minor_axis_ratio,
                start_param,
                end_param,
            } => {
                let norm = refl_vec(*n);
                Self::PlanarEllipse {
                    center: refl_pt(*c),
                    major_axis: refl_vec(*major_axis),
                    normal: [-norm[0], -norm[1], -norm[2]],
                    minor_axis_ratio: *minor_axis_ratio,
                    start_param: *start_param,
                    end_param: *end_param,
                }
            }
        }
    }
}

/// Viewport-relative display transform for a point marker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointMarker {
    pub origin: glam::DVec3,
    pub normal: glam::DVec3,
    pub axis_x: glam::DVec3,
    pub axis_y: glam::DVec3,
    pub viewport_percent: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct PatternStationPiece {
    pub source_segment: u32,
    pub source_distances: [f32; 2],
    pub segment_distances: [f32; 2],
    pub vector: [f32; 3],
}

#[derive(Clone, Debug)]
pub struct PatternStationMap {
    pub point_segments: Vec<i32>,
    pub pieces: Vec<PatternStationPiece>,
}

pub fn pattern_station_values(data: &[f32], point_count: usize) -> Option<(&[f32], f32)> {
    (data.len() > point_count).then(|| (&data[..point_count], data[point_count]))
}

pub fn encode_pattern_stations(
    mut stations: Vec<f32>,
    source_length: f32,
    point_segments: &[i32],
    pieces: &[PatternStationPiece],
) -> Vec<f32> {
    let point_count = stations.len();
    stations.push(source_length);
    if point_segments.len() != point_count || pieces.is_empty() {
        return stations;
    }
    stations.extend(point_segments.iter().map(|segment| *segment as f32));
    for piece in pieces {
        stations.push(piece.source_segment as f32);
        stations.extend(piece.source_distances);
        stations.extend(piece.segment_distances);
        stations.extend(piece.vector);
    }
    stations
}

pub fn decode_pattern_station_map(
    data: &[f32],
    point_count: usize,
) -> Option<PatternStationMap> {
    let metadata_start = point_count.checked_mul(2)?.checked_add(1)?;
    if data.len() < metadata_start || !(data.len() - metadata_start).is_multiple_of(8) {
        return None;
    }
    let point_segments = data[point_count + 1..metadata_start]
        .iter()
        .map(|value| *value as i32)
        .collect();
    let pieces = data[metadata_start..]
        .chunks_exact(8)
        .map(|values| PatternStationPiece {
            source_segment: values[0] as u32,
            source_distances: [values[1], values[2]],
            segment_distances: [values[3], values[4]],
            vector: [values[5], values[6], values[7]],
        })
        .collect();
    Some(PatternStationMap {
        point_segments,
        pieces,
    })
}

impl PointMarker {
    pub fn resolve(self, point: glam::DVec3, view_height: f64) -> glam::DVec3 {
        let normal = self.normal.normalize_or(glam::DVec3::Z);
        let delta = point - self.origin;
        let axial = normal * delta.dot(normal);
        let scale = self.viewport_percent.max(0.0) as f64 * 0.01 * view_height.max(0.0);
        self.origin + axial + (delta - axial) * scale
    }
}

/// A 1-D entity (line, arc, polyline) represented as an ordered set of
/// world-space points rendered as a quad strip (TriangleList).
///
/// Linetype is encoded as a GPU-side dash pattern so the CPU never needs to
/// split wires into per-dash segments.  `pattern_length = 0.0` means solid.
/// Everything needed to resolve a wire's display colour against a background,
/// kept so the resolution can be redone for another background without
/// re-tessellating.
///
/// `None` — the default — means the wire did not record its inputs and a
/// resolution pass must leave it alone. Only `Batches::finalize` fills it in.
pub type BgAdapt = Option<Box<BgAdaptInputs>>;

/// One laid-out text run preserved for searchable PDF export.
///
/// `origin` is the final world-space baseline start (drawing units, f64 —
/// annotation scale and block placement already applied), `height` is the
/// world cap height (run.height × anno), `rotation` the run angle in radians.
/// `text` holds the visible characters only (DXF controls stripped, `%%`
/// specials decoded, `\P` → space — multi-line MTEXT arrives as one run per
/// visual line from the layout stage, so no re-wrapping is needed).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchableTextRun {
    pub text: String,
    pub origin: [f64; 3],
    pub height: f32,
    pub rotation: f32,
    pub color: [f32; 4],
    pub bold: bool,
    /// Style font name as laid out (`GlyphRun.font`: TTF family, LFF/SHX
    /// name, …). Lets the PDF exporter resolve the run's *actual* font and
    /// embed a subset of it, or its advances when it is a stroke font.
    pub font: String,
    /// Laid-out advance width in drawing units (pen advance incl. spacing,
    /// annotation scale applied). Drives `Tz` width-matching and run-level
    /// culling at export; scaled alongside `height` by every transform.
    pub adv_width: f32,
    /// How far the letters lean along the baseline for each unit of height
    /// (the tangent of the oblique angle, positive to the right).
    pub shear: f32,
    /// The letters are drawn mirrored: their tops point to the right of the
    /// baseline, not to its left.
    pub mirrored: bool,
}

impl SearchableTextRun {
    /// World-space origin translated by `delta` (preview drags, block moves).
    pub fn translated(&self, delta: [f64; 3]) -> Self {
        let mut out = self.clone();
        out.origin[0] += delta[0];
        out.origin[1] += delta[1];
        out.origin[2] += delta[2];
        out
    }
}

/// Clean a laid-out run's raw string into visible searchable characters.
///
/// The input is the exact string passed to `layout_glyph_quads` for the run,
/// so the extracted text cannot diverge from the laid-out glyph sequence —
/// cleaning only strips controls. Traps paid for at the format level:
/// - `\P` is a real newline → space here (runs are already per-line).
/// - Decoration toggles (`\L…\l`, `\O…\o`, `\K…\k`) and other backslash
///   controls are stripped, not searched.
/// - `\Snum^den;`/stacking → `num/den`; `\U+XXXX` → the char; `{…}` grouping
///   braces are dropped; `\M+…` paragraph controls are stripped.
/// - DXF `%%d`/`%%p`/`%%c` decode to `°`/`±`/`Ø`; `%%` + 3 digits → the char.
/// - Literal `\\` → `\`, `\~` → non-breaking space.
/// Whether the two cleaning passes below would return `raw` byte-for-byte:
/// pass 1 changes only backslash escapes, `%%` codes and braces; pass 2
/// only rewrites whitespace runs (leading/trailing dropped, runs collapsed
/// to one `' '`). Plain labels — the common case — skip both allocations.
fn searchable_text_is_plain(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            // A trailing lone backslash is copied verbatim by pass 1.
            b'\\' if i + 1 < bytes.len() => return false,
            b'{' | b'}' => return false,
            b'%' if i + 2 < bytes.len() && bytes[i + 1] == b'%' => return false,
            _ => {}
        }
    }
    let mut prev_space = true;
    for ch in raw.chars() {
        if ch.is_whitespace() {
            if prev_space || ch != ' ' {
                return false;
            }
            prev_space = true;
        } else {
            prev_space = false;
        }
    }
    // A trailing space would be popped by pass 2 (leading already excluded).
    !prev_space || raw.is_empty()
}

pub fn clean_searchable_text(raw: &str) -> String {
    if searchable_text_is_plain(raw) {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && i + 1 < bytes.len() {
            let n = bytes[i + 1];
            match n {
                b'P' | b'p' => {
                    out.push(' ');
                    i += 2;
                    continue;
                }
                b'\\' => {
                    out.push('\\');
                    i += 2;
                    continue;
                }
                b'~' => {
                    out.push('\u{a0}');
                    i += 2;
                    continue;
                }
                // Stacking: `\Snum^den;` → `num/den` (searchable fraction).
                b'S' | b's' => {
                    if let Some(semi) = raw[i + 2..].find(';') {
                        let body = &raw[i + 2..i + 2 + semi];
                        if let Some(caret) = body.find('^') {
                            out.push_str(&body[..caret]);
                            out.push('/');
                            out.push_str(&body[caret + 1..]);
                        } else {
                            out.push_str(body);
                        }
                        i += 2 + semi + 1;
                    } else {
                        i += 2;
                    }
                    continue;
                }
                // Unicode escape `\U+XXXX` (4–6 hex digits) → the char.
                // Anything else (bad length, surrogate, > U+10FFFF) leaves
                // the digits to be copied literally below — visible
                // garbage-in beats silently dropped text.
                b'U' | b'u' => {
                    let rest = &raw[i + 2..];
                    let after_plus = rest.strip_prefix('+').unwrap_or(rest);
                    let digits: String = after_plus
                        .chars()
                        .take_while(|c| c.is_ascii_hexdigit())
                        .collect();
                    let mut pushed = false;
                    if (4..=6).contains(&digits.len()) {
                        if let Ok(cp) = u32::from_str_radix(&digits, 16) {
                            if let Some(ch) = char::from_u32(cp) {
                                out.push(ch);
                                pushed = true;
                            }
                        }
                    }
                    i +=
                        2 + (rest.len() - after_plus.len()) + if pushed { digits.len() } else { 0 };
                    continue;
                }
                // Decoration / format toggles: drop both the opener and closer.
                b'L' | b'l' | b'O' | b'o' | b'K' | b'k' | b'C' | b'c' | b'F' | b'f' | b'H'
                | b'h' | b'Q' | b'q' | b'T' | b't' | b'W' | b'w' | b'A' | b'a' | b'M' | b'm' => {
                    // `\C1;`, `\Farial;` etc. run to the next `;` — skip it.
                    if let Some(semi) = raw[i + 2..].find(';') {
                        i += 2 + semi + 1;
                    } else {
                        i += 2;
                    }
                    continue;
                }
                _ => {
                    i += 1;
                    continue;
                }
            }
        } else if b == b'%' && i + 2 < bytes.len() && bytes[i + 1] == b'%' {
            let c = bytes[i + 2];
            match c {
                b'd' | b'D' => out.push('°'),
                b'p' | b'P' => out.push('±'),
                b'c' | b'C' => out.push('∅'),
                b'%' => out.push('%'),
                _ if c.is_ascii_digit()
                    && i + 4 < bytes.len()
                    && bytes[i + 3].is_ascii_digit()
                    && bytes[i + 4].is_ascii_digit() =>
                {
                    let digits = std::str::from_utf8(&bytes[i + 2..i + 5]).unwrap_or("");
                    if let Ok(code) = digits.parse::<u32>() {
                        out.push(char::from_u32(code).unwrap_or('?'));
                    } else {
                        out.push_str("%%");
                        out.push_str(digits);
                    }
                    i += 5;
                    continue;
                }
                _ if c.is_ascii() => {
                    out.push('%');
                    out.push('%');
                    out.push(c as char);
                }
                // A multi-byte character after `%%` is copied whole by the
                // next pass; one byte of it is not a char (#4728).
                _ => {
                    out.push_str("%%");
                    i += 2;
                    continue;
                }
            }
            i += 3;
            continue;
        } else if b == b'{' || b == b'}' {
            // MTEXT grouping braces: structure only, not content.
            i += 1;
            continue;
        } else {
            // Copy one UTF-8 char.
            if let Some(ch) = raw[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        }
    }
    // Collapse whitespace (MTEXT padding) but keep single spaces.
    let mut collapsed = String::with_capacity(out.len());
    let mut prev_space = true; // trim leading
    for ch in out.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                collapsed.push(' ');
                prev_space = true;
            }
        } else {
            collapsed.push(ch);
            prev_space = false;
        }
    }
    if collapsed.ends_with(' ') {
        collapsed.pop();
    }
    collapsed
}

/// The inputs `Batches::finalize` consumes when it resolves a colour.
///
/// The flags are independent — a wire can paint the background itself while
/// its glyphs still adapt — so this mirrors that code's branches rather than
/// collapsing them into one enum.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BgAdaptInputs {
    /// Colour before adaptation. Resolution always recomputes from here rather
    /// than from `WireModel::color`, so it is idempotent and safe over a set
    /// mixing memo hits with freshly tessellated wires. `adapt_to_bg` is
    /// **not** re-appliable: a near-white colour snaps to pure black on a
    /// light background, and pure black comes back pure *white* on a dark one,
    /// losing the tint.
    pub raw_color: [f32; 4],
    /// Glyph colours before adaptation, parallel to `WireModel::text_verts`.
    /// Empty when the wire has no glyphs or their colour never adapts.
    pub text_raw_colors: Vec<[f32; 4]>,
    /// Adapt against this instead of the live background: an MTEXT carrying
    /// its own background fill.
    pub contrast_bg: Option<[f32; 4]>,
    /// The wire paints the background; its colour *is* the live background.
    pub canvas_color: bool,
    /// Authored colour. The background must not touch it, glyphs included.
    pub preserve_color: bool,
}

/// How a dash pattern closes around a closed path. A closed path holds a whole
/// number of periods, each stretched to fit, where an open one keeps its period
/// and aligns its ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DashClosure {
    /// An open path, or a closed one that aligns its ends like an open one.
    #[default]
    Open,
    /// A CIRCLE or a full ELLIPSE: the pattern starts at the first point.
    Curve,
    /// A closed polyline with PLINEGEN: the pattern starts at the point holding
    /// the polyline's second vertex. Or a RAY or an XLINE, which has no ends to
    /// align: the pattern starts at the point holding its base.
    Polyline { start: u32 },
}

type WirePoint = [f32; 3];

/// Immutable resident points can borrow a range of a batch. Editing a wire
/// detaches only its own range, so other wires and selection snapshots keep
/// seeing their original coordinates.
#[derive(Clone, Debug)]
pub struct WirePoints(PointStorage);

#[derive(Clone, Debug)]
enum PointStorage {
    Owned(Vec<WirePoint>),
    Shared {
        points: std::sync::Arc<Vec<WirePoint>>,
        range: std::ops::Range<u32>,
    },
}

impl Default for WirePoints {
    fn default() -> Self {
        Vec::new().into()
    }
}

impl From<Vec<WirePoint>> for WirePoints {
    fn from(points: Vec<WirePoint>) -> Self {
        Self(PointStorage::Owned(points))
    }
}

impl FromIterator<WirePoint> for WirePoints {
    fn from_iter<T: IntoIterator<Item = WirePoint>>(points: T) -> Self {
        points.into_iter().collect::<Vec<_>>().into()
    }
}

impl WirePoints {
    pub fn as_slice(&self) -> &[WirePoint] {
        self
    }

    pub fn into_vec(self) -> Vec<WirePoint> {
        match self.0 {
            PointStorage::Owned(points) => points,
            PointStorage::Shared { points, range } => points[range.start as usize..range.end as usize].to_vec(),
        }
    }

    fn owned_mut(&mut self) -> &mut Vec<WirePoint> {
        if matches!(self.0, PointStorage::Shared { .. }) {
            self.0 = PointStorage::Owned(self.to_vec());
        }
        match &mut self.0 {
            PointStorage::Owned(points) => points,
            PointStorage::Shared { .. } => unreachable!("detached above"),
        }
    }

    pub fn push(&mut self, point: WirePoint) {
        self.owned_mut().push(point);
    }

    pub fn clear(&mut self) {
        match &mut self.0 {
            PointStorage::Owned(points) => points.clear(),
            PointStorage::Shared { .. } => *self = Self::default(),
        }
    }

    fn retained_bytes(&self) -> usize {
        let count = match &self.0 {
            PointStorage::Owned(points) => points.capacity(),
            PointStorage::Shared { range, .. } => (range.end - range.start) as usize,
        };
        count * std::mem::size_of::<WirePoint>()
    }
}

impl AsRef<[WirePoint]> for WirePoints {
    fn as_ref(&self) -> &[WirePoint] {
        self
    }
}

impl<T: AsRef<[WirePoint]>> PartialEq<T> for WirePoints {
    fn eq(&self, other: &T) -> bool {
        self.as_slice() == other.as_ref()
    }
}

impl std::ops::Deref for WirePoints {
    type Target = [WirePoint];

    fn deref(&self) -> &Self::Target {
        match &self.0 {
            PointStorage::Owned(points) => points,
            PointStorage::Shared { points, range } => &points[range.start as usize..range.end as usize],
        }
    }
}

impl std::ops::DerefMut for WirePoints {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.owned_mut()
    }
}

impl<'a> IntoIterator for &'a WirePoints {
    type Item = &'a WirePoint;
    type IntoIter = std::slice::Iter<'a, WirePoint>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut WirePoints {
    type Item = &'a mut WirePoint;
    type IntoIter = std::slice::IterMut<'a, WirePoint>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

/// The geometry a wire carries but rarely changes: point strips, snap aids,
/// filled surfaces and glyph quads a tessellation produced. Held behind one
/// `Arc` so a wire clone shares it and a write to one wire copies it first --
/// restyling a copy (the faded drag ghost, the paper dressing) stays a
/// hot-field change.
#[derive(Clone, Debug, Default)]
pub struct WireGeom {
    /// Ordered world-space positions forming a strip of quads. Each entry is
    /// the "high" half of a double-single f32 pair; [`points_low`] carries the
    /// matching residual so the shader can reconstruct the f64 source.
    pub points: WirePoints,
    /// Low-bit residual paired index-for-index with [`points`]. Empty means
    /// "all-zero residual" (interactive draw / preview wires whose coordinates
    /// don't need sub-f32 precision). Tessellation from CAD f64 fills it.
    pub points_low: PointResiduals,
    /// True polyline vertices used for Endpoint/Midpoint snap.
    /// Non-empty only for entities with distinct vertex positions (Line, LwPolyline).
    /// Empty for tessellated curves (Circle, Arc, Ellipse) which use snap_pts instead.
    pub key_vertices: Vec<[f64; 3]>,
    /// Allocated only by wires that carry snap points, curved/explicit tangents,
    /// fills, pick surfaces, plot clips, tapers, pattern stations, text, or
    /// element/solid metadata.
    pub extras: Option<Box<WireExtras>>,
}

#[derive(Clone, Debug, Default)]
pub struct WireExtras {
    /// Pre-baked snap candidates (Center, Node, Quadrant, Insertion).
    pub snap_pts: Vec<(glam::DVec3, SnapHint)>,
    /// Per-segment tangent geometry for Tangent snap.
    /// Arc entities have one entry. Straight resident wires can use their two
    /// points via `WireModel::tangent_from_points`.
    pub tangent_geoms: Vec<TangentGeom>,
    /// Paper-space clip ring for a wire projected through a nonrectangular
    /// viewport for plotting. It clips the rendered ink, including pen caps
    /// and text, without cutting the path or changing its dash phase.
    pub plot_clip: Option<std::sync::Arc<[[f64; 2]]>>,
    /// Pre-triangulated solid fill: flat vertex list, 3 per triangle (world-offset applied).
    /// Non-empty only for PolyfaceMesh / PolygonMesh entities.
    pub fill_tris: Vec<[f32; 3]>,
    /// Low residual paired with [`fill_tris`] (double-single). Empty = all-zero;
    /// tessellation from CAD f64 fills it so fills stay precise at UTM scale.
    pub fill_tris_low: Vec<[f32; 3]>,
    /// Pre-triangulated pick-only geometry: flat vertex list, 3 per triangle.
    /// Hit-testing treats these as solid; this wire's own draw never uses them.
    ///
    /// Carries the interior of things whose surface the cursor would otherwise
    /// fall through, because [`points`] only bounds them:
    ///
    /// - An entity extruded by a DXF thickness (code 39) — the swept wall
    ///   between each base segment and its extruded copy. Drawn as its four
    ///   wireframe edges, with nothing in between to pick.
    /// - A wide polyline (codes 43 / 40 / 41) — the solid band. It *is* drawn,
    ///   but by the hatch pipeline off `wide_fills`, so the wire that carries
    ///   its centreline has no fill of its own to hit-test.
    ///
    /// Separate from [`fill_tris`] because that channel reaches the GPU: a
    /// thickness wall put there would render shaded and change how every such
    /// drawing looks, and a polyline band would be drawn a second time on top
    /// of the hatch that already draws it.
    pub pick_tris: Vec<[f32; 3]>,
    /// Low residual paired with [`pick_tris`] (double-single). Empty = all-zero.
    pub pick_tris_low: Vec<[f32; 3]>,
    /// Per-point full band width (drawing units), aligned index-for-index with
    /// [`points`], for a polyline whose width VARIES (a taper). Empty = a
    /// constant band of `world_width`. The wire shader reads the two endpoint
    /// widths of each segment and interpolates, so the band tapers smoothly.
    pub taper_widths: Vec<f32>,
    /// Centreline stations and optional source-piece transform metadata.
    pub pattern_stations: Vec<f32>,
    /// SDF glyph quads for this entity's text (TEXT / MTEXT / dimension text /
    /// block-internal text). Non-empty only when SDF text is enabled and this
    /// wire carries a text run. Rides with the wire so it is cached by the
    /// tess memo, cloned on hit, and transformed by the block-expand loop
    /// exactly like `points` — no separate collector pass. The renderer
    /// gathers these across all wires into the text vertex buffer.
    /// Four original corners per SDF glyph in BL, BR, TR, TL order.
    pub text_verts: Vec<crate::display::text_vertex::TextVertex>,
    /// The ranges of `text_verts` drawn for `\C256;` (ByLayer) runs, in the
    /// entity layer's colour. On layer 0 inside a block they take the colour
    /// of the block reference's layer, which the block cache gives them.
    pub text_by_layer: Vec<std::ops::Range<usize>>,
    /// Searchable text runs for PDF export (real text, not outlines).
    ///
    /// The SDF `text_verts` above carry only tessellated quads — the source
    /// string is lost by the time the PDF exporter runs, so searchable text
    /// was impossible without re-layout. Each entry preserves one laid-out
    /// run (already positioned: MTEXT attachment/width/wrap, rotation and
    /// block placement are baked into `origin`/`rotation`/`height`), letting
    /// `output::pdf_export` emit `BT … Tj ET` with an embedded font instead of
    /// vector outlines. Empty on non-text wires; transformed alongside
    /// `text_verts` by the block-expand loop and preview clones.
    pub searchable_text: Vec<SearchableTextRun>,
    /// The wire is the strokes of a `\C256;` (ByLayer) run (shaped text,
    /// which has no glyph quads); its colour is the entity layer's.
    pub strokes_by_layer: bool,
    /// An MLINE element's linetype as its style names it, for whoever walks a
    /// complex one or inherits a ByBlock one. `None` on any other wire.
    pub element_linetype: Option<String>,
    /// An MLINE element's colour as its style names it, for whoever resolves it
    /// in a viewport or block context. `None` on any other wire.
    pub element_color: Option<document::types::Color>,
    /// The direction a planar SOLID was drawn with, in the coordinates of the
    /// space or block that holds it. The reference of a block turns the
    /// triangles and leaves this alone: the fill shows when the view looks
    /// along the solid's own direction, however its block is placed. `None`
    /// for every other fill, whose triangles tell.
    pub solid_normal: Option<[f32; 3]>,
}

impl WireExtras {
    pub fn is_empty(&self) -> bool {
        self.snap_pts.is_empty()
            && self.tangent_geoms.is_empty()
            && self.plot_clip.is_none()
            && self.fill_tris.is_empty()
            && self.fill_tris_low.is_empty()
            && self.pick_tris.is_empty()
            && self.pick_tris_low.is_empty()
            && self.taper_widths.is_empty()
            && self.pattern_stations.is_empty()
            && self.text_verts.is_empty()
            && self.text_by_layer.is_empty()
            && self.searchable_text.is_empty()
            && !self.strokes_by_layer
            && self.element_linetype.is_none()
            && self.element_color.is_none()
            && self.solid_normal.is_none()
    }

    pub fn into_optional(self) -> Option<Box<Self>> {
        (!self.is_empty()).then(|| Box::new(self))
    }
}

impl std::ops::Deref for WireGeom {
    type Target = WireExtras;

    fn deref(&self) -> &Self::Target {
        static EMPTY: WireExtras = WireExtras {
            snap_pts: Vec::new(),
            tangent_geoms: Vec::new(),
            plot_clip: None,
            fill_tris: Vec::new(),
            fill_tris_low: Vec::new(),
            pick_tris: Vec::new(),
            pick_tris_low: Vec::new(),
            taper_widths: Vec::new(),
            pattern_stations: Vec::new(),
            text_verts: Vec::new(),
            text_by_layer: Vec::new(),
            searchable_text: Vec::new(),
            strokes_by_layer: false,
            element_linetype: None,
            element_color: None,
            solid_normal: None,
        };
        self.extras.as_deref().unwrap_or(&EMPTY)
    }
}

impl std::ops::DerefMut for WireGeom {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.extras.get_or_insert_with(Default::default)
    }
}

/// A wire's name: almost always an entity handle in decimal, held inline so a
/// wire set of 100k objects is copied without 100k string allocations. A name
/// longer than the inline room (a synthetic one) is shared instead. Compares,
/// hashes and reads as the `str` it holds.
#[derive(Clone)]
pub enum WireName {
    Inline(u8, [u8; WIRE_NAME_INLINE]),
    Shared(std::sync::Arc<str>),
}

const WIRE_NAME_INLINE: usize = 22;

impl WireName {
    /// Bytes held apart from the wire itself: none when inline.
    pub fn heap_bytes(&self) -> usize {
        match self {
            Self::Inline(..) => 0,
            Self::Shared(text) => text.len(),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            // Built only from a whole `str` of at most `WIRE_NAME_INLINE` bytes.
            Self::Inline(len, bytes) => std::str::from_utf8(&bytes[..usize::from(*len)]).unwrap_or_default(),
            Self::Shared(text) => text,
        }
    }

    /// `prefix` + this name, built directly in the inline representation
    /// when it fits — no intermediate heap `String` (the preview-transform
    /// path pays one per wire per pointer move otherwise).
    pub fn prefixed(&self, prefix: &str) -> Self {
        let text = self.as_str();
        let total = prefix.len() + text.len();
        if total <= WIRE_NAME_INLINE {
            let mut bytes = [0; WIRE_NAME_INLINE];
            bytes[..prefix.len()].copy_from_slice(prefix.as_bytes());
            bytes[prefix.len()..total].copy_from_slice(text.as_bytes());
            Self::Inline(total as u8, bytes)
        } else {
            format!("{prefix}{text}").into()
        }
    }

    /// Format a decimal handle value directly into the inline representation
    /// with zero heap allocation (`u64::MAX` is 20 digits <= `WIRE_NAME_INLINE`).
    pub fn from_u64(mut value: u64) -> Self {
        let mut rev = [0u8; WIRE_NAME_INLINE];
        let mut len = 0usize;
        loop {
            rev[len] = b'0' + (value % 10) as u8;
            len += 1;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        let mut bytes = [0u8; WIRE_NAME_INLINE];
        for i in 0..len {
            bytes[i] = rev[len - 1 - i];
        }
        Self::Inline(len as u8, bytes)
    }

    pub fn from_handle(handle: document::Handle) -> Self {
        Self::from_u64(handle.value())
    }
}

impl From<document::Handle> for WireName {
    fn from(handle: document::Handle) -> Self {
        Self::from_handle(handle)
    }
}

impl Default for WireName {
    fn default() -> Self {
        Self::Inline(0, [0; WIRE_NAME_INLINE])
    }
}

impl From<&str> for WireName {
    fn from(text: &str) -> Self {
        if text.len() <= WIRE_NAME_INLINE {
            let mut bytes = [0; WIRE_NAME_INLINE];
            bytes[..text.len()].copy_from_slice(text.as_bytes());
            Self::Inline(text.len() as u8, bytes)
        } else {
            Self::Shared(text.into())
        }
    }
}

impl From<String> for WireName {
    fn from(text: String) -> Self {
        text.as_str().into()
    }
}

impl From<&String> for WireName {
    fn from(text: &String) -> Self {
        text.as_str().into()
    }
}

impl std::ops::Deref for WireName {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for WireName {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl std::borrow::Borrow<str> for WireName {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl PartialEq for WireName {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for WireName {}

impl PartialEq<str> for WireName {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for WireName {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<String> for WireName {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other.as_str()
    }
}

impl PartialEq<WireName> for str {
    fn eq(&self, other: &WireName) -> bool {
        self == other.as_str()
    }
}

impl PartialEq<WireName> for &str {
    fn eq(&self, other: &WireName) -> bool {
        *self == other.as_str()
    }
}

impl PartialEq<WireName> for String {
    fn eq(&self, other: &WireName) -> bool {
        self.as_str() == other.as_str()
    }
}

impl std::hash::Hash for WireName {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl PartialOrd for WireName {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for WireName {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.as_str().cmp(other.as_str())
    }
}

impl std::fmt::Display for WireName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::fmt::Debug for WireName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.as_str(), f)
    }
}

/// Cold per-wire style & block-placement fields, allocated only when a wire
/// carries a dash pattern, an inherited effective layer, a block member handle,
/// a nested instance stub, or a per-member depth override.
#[derive(Clone, Debug, Default)]
pub struct WireStyle {
    /// Fully resolved display/export layer for this occurrence. Block children
    /// keep their own nonzero layer or inherit the nearest nonzero INSERT layer;
    /// `None` retains the handle-based fallback for direct and synthetic wires.
    pub effective_layer: Option<std::sync::Arc<str>>,
    /// The layers, other than 0, of the block references and dimensions
    /// inside the wire's object that its line is drawn through, outermost
    /// first. A viewport freezing one of them hides the line with the rest
    /// of that reference, whatever layer the line itself is on.
    pub container_layers: Option<std::sync::Arc<[std::sync::Arc<str>]>>,
    /// Source member used to resolve named plot styles on expanded INSERT wires.
    pub block_member: Option<std::num::NonZeroU64>,
    /// Set on a wire that stands for a translated copy of a nested block
    /// expansion; its own geometry is empty (see `InstanceStub`).
    pub stub: Option<std::sync::Arc<super::instance_model::InstanceStub>>,
    /// Up to 8 pattern elements: positive = dash length, negative = gap length.
    /// Unused slots must be 0.0 (acts as end-of-pattern sentinel in shader).
    pub pattern: [f32; 8],
    /// Total length of one pattern repeat (world units). 0 = solid line.
    pub pattern_length: f32,
    /// Block-local composed draw-order offset in (-1, 1) for a wire that must
    /// order against its *siblings inside the block*.
    pub depth_override: Option<f32>,
    /// A block member's complex linetype walked at the annotation scale and
    /// viewport scale it was expanded for. The rest of the reference holds
    /// still at another scale; only these wires are drawn again.
    pub follows_scale: bool,
    /// Its text has a halo in the background's colour, so that it reads over
    /// a photo (plugin API v113).
    pub text_halo: bool,
}

impl WireStyle {
    pub fn is_empty(&self) -> bool {
        self.effective_layer.is_none()
            && self.container_layers.is_none()
            && self.block_member.is_none()
            && self.stub.is_none()
            && self.pattern_length == 0.0
            && self.pattern == [0.0; 8]
            && self.depth_override.is_none()
            && !self.follows_scale
            && !self.text_halo
    }

    pub fn into_optional(self) -> Option<std::sync::Arc<Self>> {
        (!self.is_empty()).then(|| std::sync::Arc::new(self))
    }
}

#[derive(Clone, Debug)]
pub struct WireModel {
    /// Unique identifier — the handle value as a decimal string.
    pub name: WireName,
    /// Point-marker scaling shared by the GPU, picking, and plotting paths.
    /// Boxed: four vectors (104 bytes) that only POINT wires carry, held
    /// inline by every wire of the drawing.
    pub point_marker: Option<Box<PointMarker>>,
    /// RGBA colour in [0, 1].
    pub color: [f32; 4],
    /// How `color` and `text_verts` follow the background, or `None` when this
    /// wire's colour must not be re-resolved.
    pub bg_adapt: BgAdapt,
    /// Whether this wire is currently selected.
    #[allow(dead_code)]
    pub selected: bool,
    /// Rendered line width in screen pixels (half-width = line_weight_px / 2).
    pub line_weight_px: f32,
    /// World-space band width (drawing units). Positive values create a wide
    /// polyline band that scales with zoom. Zero uses `line_weight_px` and the
    /// drawing's lineweight display setting. A negative value encodes a fixed
    /// screen-pixel width whose absolute value bypasses that display setting.
    pub world_width: f32,
    /// ACI color index (1-255).  0 means true-color or unknown (no CTB lookup).
    pub aci: u8,
    /// World-space 2-D bounding box [min_x, min_y, max_x, max_y].
    /// Set from document `bounding_box()` in `tessellate_entity()`.
    /// Preview / interim wires use `UNBOUNDED_AABB` so they are never pre-rejected
    /// by the snap world-space filter.
    pub aabb: [f32; 4],
    /// When false the linetype pattern restarts at each NaN-separated segment
    /// (DXF PLINEGEN=0).  When true the pattern runs continuously (PLINEGEN=1).
    pub plinegen: bool,
    /// DGN line-style marker. When false (every standard linetype) the dash
    /// pattern uses the normal phase: A-type end alignment for dash-first
    /// patterns, else centred. When true (DGN pipe walls) the pattern is drawn
    /// from the START vertex with continuous phase and no A-type end forcing —
    /// DGN line styles are not end-aligned.
    pub dash_from_start: bool,
    /// How the pattern closes around a closed path.
    pub dash_closure: DashClosure,
    /// Whether this wire is drawn in the normal viewport pass.
    pub display_visible: bool,
    /// Reference geometry excluded from ordinary picking, such as underlays.
    /// Hidden (`display_visible` false) it is what object snaps find; drawn,
    /// it is display only and snaps skip it too ([`Self::is_display_only`]).
    /// REGION boundary edge clicks opt in separately below.
    pub snap_only: bool,
    /// Exact decomposed REGION boundary: hidden snap geometry also eligible
    /// for edge clicks. Does not enable surface hits or other snap-only wires.
    pub region_boundary_click: bool,
    /// The resident straight tangent is exactly the two stored wire points.
    pub tangent_from_points: bool,
    /// The resident Node snap is stored implicitly in the 5-point dot geometry.
    pub node_snap_from_dot: bool,
    /// Plugin-owned reference-only source (API v9): the entity is display
    /// geometry the built-in edit paths must not pick — clicks fall through
    /// to the editable entity underneath. Rendering and snapping are
    /// unaffected.
    pub reference_only: bool,
    /// Whether this wire is included in plotted output.
    pub plot_visible: bool,
    /// `true` when [`fill_tris`] is a real 3-D surface (PolyfaceMesh /
    /// PolygonMesh face) that must render with hidden-surface depth and only in
    /// shaded modes. `false` for a flat 2-D overlay fill (SOLID arrowhead,
    /// dimension / MultiLeader text background, greek-LOD text) that draws in
    /// every view mode. The render pass can't infer this from `fill_tris_low`
    /// alone — a 2-D fill at UTM scale carries a low residual too.
    pub fill_is_3d: bool,
    /// `true` only for a planar SOLID entity's interior. Wireframe 3D omits
    /// this fill while preserving its perimeter and every other 2-D overlay.
    pub fill_is_2d_solid: bool,
    /// Shared block-render source and this placement's translation.
    pub render_instance: Option<Box<super::instance_model::RenderInstance>>,
    /// Cold dash, block-layer, stub, and depth-override fields.
    pub style: Option<std::sync::Arc<WireStyle>>,
    /// Shared cold geometry. Reads go through `Deref`; writes through
    /// `DerefMut`, which copies first when the geometry is shared.
    pub geom: std::sync::Arc<WireGeom>,
}

impl WireModel {
    pub fn has_text_geometry(&self) -> bool {
        !self.text_verts.is_empty()
            || self
                .stub()
                .is_some_and(|stub| stub.prototype.iter().any(Self::has_text_geometry))
    }

    /// Whether this wire places the text of a block, which is drawn by
    /// instance: neither a text of its own nor one of the drawing's.
    pub fn has_block_text(&self) -> bool {
        (self.render_instance.is_some() && !self.text_verts.is_empty())
            || self
                .stub()
                .is_some_and(|stub| stub.prototype.iter().any(Self::has_block_text))
    }

    #[inline]
    pub fn effective_layer(&self) -> Option<&std::sync::Arc<str>> {
        self.style.as_deref().and_then(|s| s.effective_layer.as_ref())
    }

    #[inline]
    pub fn effective_layer_str(&self) -> Option<&str> {
        self.style.as_deref().and_then(|s| s.effective_layer.as_deref())
    }

    /// See [`WireStyle::container_layers`].
    #[inline]
    pub fn container_layers(&self) -> &[std::sync::Arc<str>] {
        self.style
            .as_deref()
            .and_then(|s| s.container_layers.as_deref())
            .unwrap_or(&[])
    }

    pub fn set_effective_layer(&mut self, layer: Option<std::sync::Arc<str>>) {
        if layer.is_none() && self.style.is_none() {
            return;
        }
        self.style_mut().effective_layer = layer;
        self.compact_style();
    }

    /// See [`WireStyle::follows_scale`].
    #[inline]
    pub fn follows_scale(&self) -> bool {
        self.style.as_deref().is_some_and(|s| s.follows_scale)
    }

    /// See [`WireStyle::text_halo`].
    #[inline]
    pub fn text_halo(&self) -> bool {
        self.style.as_deref().is_some_and(|s| s.text_halo)
    }

    pub fn set_text_halo(&mut self, halo: bool) {
        if halo != self.text_halo() {
            self.style_mut().text_halo = halo;
            self.compact_style();
        }
    }

    #[inline]
    pub fn block_member(&self) -> Option<std::num::NonZeroU64> {
        self.style.as_deref().and_then(|s| s.block_member)
    }

    pub fn block_member_handle(&self) -> Option<document::Handle> {
        self.block_member().map(|id| document::Handle::new(id.get()))
    }

    pub fn set_block_member(&mut self, member: Option<std::num::NonZeroU64>) {
        if member.is_none() && self.style.is_none() {
            return;
        }
        self.style_mut().block_member = member;
        self.compact_style();
    }

    #[inline]
    pub fn stub(&self) -> Option<&std::sync::Arc<super::instance_model::InstanceStub>> {
        self.style.as_deref().and_then(|s| s.stub.as_ref())
    }

    pub fn set_stub(&mut self, stub: Option<std::sync::Arc<super::instance_model::InstanceStub>>) {
        if stub.is_none() && self.style.is_none() {
            return;
        }
        self.style_mut().stub = stub;
        self.compact_style();
    }

    #[inline]
    pub fn pattern_length(&self) -> f32 {
        self.style.as_deref().map_or(0.0, |s| s.pattern_length)
    }

    #[inline]
    pub fn pattern(&self) -> [f32; 8] {
        self.style.as_deref().map_or([0.0; 8], |s| s.pattern)
    }

    pub fn set_dash_pattern(&mut self, pattern_length: f32, pattern: [f32; 8]) {
        if pattern_length == 0.0 && pattern == [0.0; 8] {
            if self.style.is_some() {
                let s = self.style_mut();
                s.pattern_length = 0.0;
                s.pattern = [0.0; 8];
                self.compact_style();
            }
            return;
        }
        let s = self.style_mut();
        s.pattern_length = pattern_length;
        s.pattern = pattern;
    }

    pub fn scale_dash_pattern(&mut self, factor: f32) {
        if self.style.is_some() {
            let s = self.style_mut();
            s.pattern_length *= factor;
            for v in &mut s.pattern {
                *v *= factor;
            }
            self.compact_style();
        }
    }

    #[inline]
    pub fn depth_override(&self) -> Option<f32> {
        self.style.as_deref().and_then(|s| s.depth_override)
    }

    pub fn set_depth_override(&mut self, depth: Option<f32>) {
        if depth.is_none() && self.style.is_none() {
            return;
        }
        self.style_mut().depth_override = depth;
        self.compact_style();
    }

    pub fn style_mut(&mut self) -> &mut WireStyle {
        let style = self
            .style
            .get_or_insert_with(|| std::sync::Arc::new(WireStyle::default()));
        std::sync::Arc::make_mut(style)
    }

    pub fn compact_style(&mut self) {
        if self.style.as_deref().is_some_and(WireStyle::is_empty) {
            self.style = None;
        }
    }

    pub fn estimated_resident_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.name.heap_bytes()
            + self
                .point_marker
                .as_ref()
                .map_or(0, |_| std::mem::size_of::<PointMarker>())
            + self
                .render_instance
                .as_ref()
                .map_or(0, |_| std::mem::size_of::<super::instance_model::RenderInstance>())
            + self
                .style
                .as_ref()
                .map_or(0, |_| std::mem::size_of::<WireStyle>())
            + self.geom.estimated_bytes()
    }

    /// Pool short resident line and polyline paths without touching residuals
    /// or full-precision snap vertices. Small batches bound the bytes retained
    /// by a surviving range after edits or erases.
    pub fn pack_resident_points(wires: &mut [Self]) {
        for batch in wires.chunks_mut(256) {
            fn eligible(wire: &mut WireModel) -> Option<&mut WireGeom> {
                std::sync::Arc::get_mut(&mut wire.geom)
                    .filter(|geom| matches!(geom.points.0, PointStorage::Owned(_)))
                    .filter(|geom| (2..=32).contains(&geom.points.len()))
            }
            let mut length = 0;
            let mut count = 0;
            for wire in batch.iter_mut() {
                if let Some(geom) = eligible(wire) {
                    length += geom.points.len();
                    count += 1;
                }
            }
            if count >= 2 {
                let mut points = Vec::with_capacity(length);
                for geom in batch.iter_mut().filter_map(eligible) {
                    points.extend_from_slice(&geom.points);
                }
                let points = std::sync::Arc::new(points);
                let mut start = 0;
                for geom in batch.iter_mut().filter_map(eligible) {
                    let end = start + geom.points.len() as u32;
                    geom.points = WirePoints(PointStorage::Shared {
                        points: std::sync::Arc::clone(&points),
                        range: start..end,
                    });
                    start = end;
                }
            }
            let mut residuals: Vec<&mut PointResiduals> = batch
                .iter_mut()
                .filter_map(|wire| std::sync::Arc::get_mut(&mut wire.geom))
                .map(|geom| &mut geom.points_low)
                .collect();
            PointResiduals::pack_batch(&mut residuals);
        }
    }

    pub fn compact_resident_geometry(&mut self) {
        self.compact_style();
        let has_marker = self.point_marker.is_some();
        let has_stub = self.stub().is_some();
        let world_width = self.world_width;
        let mut compacted_tangent = false;
        let mut compacted_dot_snap = false;
        if let Some(geom) = std::sync::Arc::get_mut(&mut self.geom) {
            geom.points_low.compact_planar();
            if !has_marker
                && !has_stub
                && world_width <= 0.0
                && geom.points.len() == 2
                && geom.key_vertices.len() == 2
                && geom.extras.as_deref().is_some_and(|extras| {
                    extras.fill_tris.is_empty()
                        && extras.pick_tris.is_empty()
                        && extras.text_verts.is_empty()
                        && matches!(
                            extras.tangent_geoms.as_slice(),
                            [TangentGeom::Line { p1, p2 }]
                            if *p1 == geom.points[0]
                                && *p2 == geom.points[1]
                                && p1.iter().chain(p2).all(|value| value.is_finite())
                        )
                })
            {
                if let Some(extras) = geom.extras.as_deref_mut() {
                    extras.tangent_geoms = Vec::new();
                }
                compacted_tangent = true;
            }
            if !has_marker
                && !has_stub
                && geom.points.len() == 5
                && geom.key_vertices.is_empty()
                && geom.extras.as_deref().is_some_and(|extras| {
                    matches!(extras.snap_pts.as_slice(), [(p, SnapHint::Node)] if p.is_finite() && {
                        let low0 = geom.points_low.get(0).unwrap_or([0.0; 3]);
                        let low3 = geom.points_low.get(3).unwrap_or([0.0; 3]);
                        let recon = glam::DVec3::new(
                            geom.points[3][0] as f64 + low3[0] as f64,
                            geom.points[0][1] as f64 + low0[1] as f64,
                            geom.points[0][2] as f64 + low0[2] as f64,
                        );
                        let tol = 1e-9 * p.length().max(1.0);
                        recon.is_finite() && recon.distance(*p) <= tol
                    })
                })
            {
                if let Some(extras) = geom.extras.as_deref_mut() {
                    extras.snap_pts = Vec::new();
                }
                compacted_dot_snap = true;
            }
            if let Some(extras) = geom.extras.as_deref_mut() {
                if extras.text_verts.capacity() - extras.text_verts.len() >= 4 {
                    extras.text_verts.shrink_to_fit();
                }
                if extras.is_empty() {
                    geom.extras = None;
                }
            }
        }
        if compacted_tangent {
            self.tangent_from_points = true;
        }
        if compacted_dot_snap {
            self.node_snap_from_dot = true;
        }
    }

    /// Supply the straight tangent to snap queries without keeping a heap record.
    pub fn implicit_line_tangent(&self) -> Option<TangentGeom> {
        if self.tangent_from_points && self.tangent_geoms.is_empty() && self.points.len() == 2 {
            Some(TangentGeom::Line {
                p1: self.points[0],
                p2: self.points[1],
            })
        } else {
            None
        }
    }

    /// Supply the Node snap of a `RenderObject::Dot` wire without keeping a heap record.
    pub fn implicit_node_snap(&self) -> Option<glam::DVec3> {
        if self.node_snap_from_dot && self.snap_pts.is_empty() && self.points.len() == 5 {
            let low0 = self.points_low.get(0).unwrap_or([0.0; 3]);
            let low3 = self.points_low.get(3).unwrap_or([0.0; 3]);
            let point = glam::DVec3::new(
                self.points[3][0] as f64 + low3[0] as f64,
                self.points[0][1] as f64 + low0[1] as f64,
                self.points[0][2] as f64 + low0[2] as f64,
            );
            point.is_finite().then_some(point)
        } else {
            None
        }
    }

    #[inline]
    pub fn snap_point_count(&self) -> usize {
        self.snap_pts.len() + usize::from(self.implicit_node_snap().is_some())
    }

    #[inline]
    pub fn has_snap_points(&self) -> bool {
        !self.snap_pts.is_empty() || self.implicit_node_snap().is_some()
    }

    #[inline]
    pub fn snap_point_at(&self, index: usize) -> Option<(glam::DVec3, SnapHint)> {
        if let Some(&entry) = self.snap_pts.get(index) {
            Some(entry)
        } else if index == self.snap_pts.len() {
            self.implicit_node_snap().map(|p| (p, SnapHint::Node))
        } else {
            None
        }
    }

    pub fn iter_snap_points(&self) -> impl Iterator<Item = (glam::DVec3, SnapHint)> + '_ {
        self.snap_pts
            .iter()
            .copied()
            .chain(self.implicit_node_snap().map(|p| (p, SnapHint::Node)))
    }

    pub fn clear_snap_pts(&mut self) {
        self.node_snap_from_dot = false;
        if self.snap_pts.is_empty() {
            return;
        }
        let geom = self.geom_mut();
        if let Some(extras) = geom.extras.as_deref_mut() {
            extras.snap_pts.clear();
            if extras.is_empty() {
                geom.extras = None;
            }
        }
    }

    pub fn set_snap_pts(&mut self, snap_pts: Vec<(glam::DVec3, SnapHint)>) {
        self.node_snap_from_dot = false;
        if snap_pts.is_empty() {
            self.clear_snap_pts();
            return;
        }
        self.geom_mut().snap_pts = snap_pts;
    }

    pub fn clear_tangent_geometry(&mut self) {
        self.tangent_from_points = false;
        if self.tangent_geoms.is_empty() {
            return;
        }
        let geom = self.geom_mut();
        if let Some(extras) = geom.extras.as_deref_mut() {
            extras.tangent_geoms.clear();
            if extras.is_empty() {
                geom.extras = None;
            }
        }
    }

    pub fn set_tangent_geoms(&mut self, tangent_geoms: Vec<TangentGeom>) {
        self.tangent_from_points = false;
        if tangent_geoms.is_empty() {
            self.clear_tangent_geometry();
            return;
        }
        self.geom_mut().tangent_geoms = tangent_geoms;
    }

    pub const WHITE: [f32; 4] = [1.00, 1.00, 1.00, 1.0];
    pub const CYAN: [f32; 4] = [0.25, 0.85, 1.00, 1.0];
    pub const SELECTED: [f32; 4] = [0.15, 0.55, 1.00, 1.0];
    /// Default rollover (hover) highlight — orange, distinct from the blue
    /// selection. The colour in use is [`WireModel::hover`].
    pub const HOVER: [f32; 4] = [0.95, 0.55, 0.10, 1.0];

    /// The rollover (hover) highlight colour in use: the Options "Hover
    /// highlight color" ([`WireModel::set_hover`]), else [`WireModel::HOVER`].
    pub fn hover() -> [f32; 4] {
        match HOVER_RGB.load(std::sync::atomic::Ordering::Relaxed) {
            u32::MAX => Self::HOVER,
            rgb => [
                ((rgb >> 16) & 0xff) as f32 / 255.0,
                ((rgb >> 8) & 0xff) as f32 / 255.0,
                (rgb & 0xff) as f32 / 255.0,
                1.0,
            ],
        }
    }

    /// Set the hover highlight colour (`None`: back to [`WireModel::HOVER`]).
    pub fn set_hover(rgb: Option<(u8, u8, u8)>) {
        let packed = rgb.map_or(u32::MAX, |(r, g, b)| (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b));
        HOVER_RGB.store(packed, std::sync::atomic::Ordering::Relaxed);
    }
    /// What a command is about to remove (TRIM, EXTEND, EXTRIM): a red halo.
    /// The colour in use is [`WireModel::remove`].
    pub const REMOVE: [f32; 4] = [1.00, 0.18, 0.15, 1.0];

    /// The removal highlight colour in use: the Options "Trim highlight
    /// color" ([`WireModel::set_remove`]), else [`WireModel::REMOVE`].
    pub fn remove() -> [f32; 4] {
        match REMOVE_RGB.load(std::sync::atomic::Ordering::Relaxed) {
            u32::MAX => Self::REMOVE,
            rgb => [
                ((rgb >> 16) & 0xff) as f32 / 255.0,
                ((rgb >> 8) & 0xff) as f32 / 255.0,
                (rgb & 0xff) as f32 / 255.0,
                1.0,
            ],
        }
    }

    /// Sets the removal highlight colour; `None` restores the default red.
    pub fn set_remove(rgb: Option<(u8, u8, u8)>) {
        let packed = rgb.map_or(u32::MAX, |(r, g, b)| {
            (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
        });
        REMOVE_RGB.store(packed, std::sync::atomic::Ordering::Relaxed);
    }

    /// The name prefix of a halo wire: drawn only into the hover / selection
    /// halo mask, in its own colour, never as a line of its own. A command
    /// marks the object or part it points at with one, and the halo rings it
    /// while the object keeps its own look.
    pub const HALO_PREFIX: &'static str = "halo:";

    /// `points` as a halo around existing geometry, in `color` (`HOVER`,
    /// `SELECTED` or `REMOVE`).
    pub fn halo(name: &str, points: Vec<[f64; 3]>, color: [f32; 4]) -> Self {
        Self::solid_f64(format!("{}{name}", Self::HALO_PREFIX), points, color, false)
    }

    /// This wire as a halo (see [`Self::halo`]), in `color`.
    pub fn into_halo(mut self, color: [f32; 4]) -> Self {
        if !self.is_halo() {
            self.name = self.name.prefixed(Self::HALO_PREFIX);
        }
        self.color = color;
        self
    }

    pub fn is_halo(&self) -> bool {
        self.name.starts_with(Self::HALO_PREFIX)
    }

    /// Clone the style fields while assigning `name`, avoiding a throwaway
    /// heap clone of `self.name` on prototype leaf instantiation. The geometry
    /// is shared; a block placement that moves it copies it on the first write.
    pub fn clone_with_name(&self, name: &str) -> Self {
        Self {
            name: name.into(),
            point_marker: self.point_marker.clone(),
            color: self.color,
            bg_adapt: self.bg_adapt.clone(),
            selected: self.selected,
            line_weight_px: self.line_weight_px,
            world_width: self.world_width,
            aci: self.aci,
            aabb: self.aabb,
            plinegen: self.plinegen,
            dash_from_start: self.dash_from_start,
            dash_closure: self.dash_closure,
            display_visible: self.display_visible,
            snap_only: self.snap_only,
            region_boundary_click: self.region_boundary_click,
            tangent_from_points: self.tangent_from_points,
            node_snap_from_dot: self.node_snap_from_dot,
            reference_only: self.reference_only,
            plot_visible: self.plot_visible,
            fill_is_3d: self.fill_is_3d,
            fill_is_2d_solid: self.fill_is_2d_solid,
            render_instance: self.render_instance.clone(),
            style: self.style.clone(),
            geom: self.geom.clone(),
        }
    }

    /// Drawn underlay content: shown and plotted, never picked or snapped.
    pub fn is_display_only(&self) -> bool {
        self.snap_only && self.display_visible
    }
    /// A POINT's wire: the Node is its only snap; the glyph strokes are drawn
    /// but offer no endpoints or segments to snap to.
    pub fn is_node_marker(&self) -> bool {
        self.key_vertices.is_empty()
            && (self.implicit_node_snap().is_some()
                || matches!(self.snap_pts.as_slice(), [(_, SnapHint::Node)]))
    }
    /// Sentinel AABB that never rejects any snap query.
    pub const UNBOUNDED_AABB: [f32; 4] = [
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
        f32::INFINITY,
        f32::INFINITY,
    ];

    /// Double-single split: `high + low ≈ v` to ~f64 precision in two f32s.
    /// Matches the renderer's relative-to-eye reconstruction.
    #[inline]
    pub fn split_ds(v: f64) -> (f32, f32) {
        let high = v as f32;
        (high, (v - high as f64) as f32)
    }

    /// Create a solid preview wire from f64 points, filling the double-single
    /// `points_low` buffer so the line stays precise at UTM-scale coordinates.
    /// Rubber-band previews built straight from f32 absolute points jitter
    /// ~0.5 m at UTM because the wire pass is relative-to-eye and expects the
    /// low residual; this keeps the preview glued to the cursor.
    pub fn solid_f64(
        name: String,
        points: Vec<[f64; 3]>,
        color: [f32; 4],
        selected: bool,
    ) -> Self {
        Self::solid_f64_named(name.into(), points, color, selected)
    }

    pub fn solid_f64_named(
        name: WireName,
        points: Vec<[f64; 3]>,
        color: [f32; 4],
        selected: bool,
    ) -> Self {
        let mut hi = Vec::with_capacity(points.len());
        let mut lo = Vec::with_capacity(points.len());
        for [x, y, z] in points {
            let (hx, lx) = Self::split_ds(x);
            let (hy, ly) = Self::split_ds(y);
            let (hz, lz) = Self::split_ds(z);
            hi.push([hx, hy, hz]);
            lo.push([lx, ly, lz]);
        }
        let mut w = Self::solid_named(name, hi, color, selected);
        w.points_low = lo.into();
        w
    }

    pub fn set_fixed_screen_width(&mut self, width_px: f32) {
        let width_px = width_px.max(1.0);
        self.line_weight_px = width_px;
        self.world_width = -width_px;
    }

    /// Create a solid wire (no dash pattern, 1px weight).
    pub fn solid(
        name: String,
        points: Vec<[f32; 3]>,
        color: [f32; 4],
        selected: bool,
    ) -> Self {
        Self::solid_named(name.into(), points, color, selected)
    }

    /// Create a solid wire with a pre-built [`WireName`] (e.g. [`WireName::from_handle`]).
    pub fn solid_named(
        name: WireName,
        points: Vec<[f32; 3]>,
        color: [f32; 4],
        selected: bool,
    ) -> Self {
        Self {
            name,
            color,
            selected,
            geom: std::sync::Arc::new(WireGeom {
                points: points.into(),
                ..WireGeom::default()
            }),
            ..Self::default()
        }
    }

    /// Return a clone with every point translated by `delta`.
    pub fn translated(&self, delta: glam::Vec3) -> Self {
        self.translated_precise(delta.as_dvec3())
    }

    /// Keep a translation in world precision until each new vertex is split.
    pub fn translated_precise(&self, delta: glam::DVec3) -> Self {
        let mut out = self.clone();
        out.name = self.name.prefixed("preview_");
        out.color = Self::CYAN;
        out.selected = false;
        // Identity preview (first MOVE frame): keep the shared geometry
        // instead of deep-cloning every buffer via geom_mut for a +0 map.
        if delta == glam::DVec3::ZERO {
            return out;
        }
        {
            let geom = out.geom_mut();
            map_points(&mut geom.points, geom.points_low.dense_mut(), |point| {
                point + delta
            });
            // Mutate the clone's tangents in place instead of collecting a
            // fresh Vec and dropping the cloned one. Guard on extras so plain
            // wires never allocate `WireExtras`.
            if let Some(extras) = geom.extras.as_deref_mut() {
                for tg in &mut extras.tangent_geoms {
                    let moved = tg.translated(delta);
                    *tg = moved;
                }
            }
        }
        if let Some(marker) = &mut out.point_marker {
            marker.origin += delta;
        }
        {
            let (dx, dy, dz) = (delta.x, delta.y, delta.z);
            out.map_text_layout(&|p| [p[0] + dx, p[1] + dy, p[2] + dz]);
        }
        out
    }

    /// Return a preview clone with every point mapped through `map` (an
    /// INSERT-style placement: per-axis scale, rotation, translation).
    /// Tangent geometry is dropped; a preview is not snapped to.
    pub fn mapped(&self, map: impl Fn(glam::DVec3) -> glam::DVec3) -> Self {
        let mut out = self.clone();
        out.name = self.name.prefixed("preview_");
        out.color = Self::CYAN;
        out.selected = false;
        out.node_snap_from_dot = false;
        {
            let geom = out.geom_mut();
            map_points(&mut geom.points, geom.points_low.dense_mut(), &map);
        }
        if let Some(marker) = &mut out.point_marker {
            marker.origin = map(marker.origin);
        }
        if !out.text_verts.is_empty() {
            out.text_verts = map_text_verts(&self.text_verts, |x, y, z| {
                let p = map(glam::DVec3::new(x, y, z));
                (p.x, p.y, p.z)
            });
        }
        // Preview-only clone: searchable export runs are rebuilt from source
        // geometry, never carried on a rubber-band preview.
        out.clear_searchable_text();
        out.clear_tangent_geometry();
        out
    }

    /// Like [`Self::mapped`], but preserves the wire's existing color and selection state.
    pub fn mapped_preserving_style(&self, map: impl Fn(glam::DVec3) -> glam::DVec3) -> Self {
        let mut out = self.mapped(map);
        out.color = self.color;
        out.selected = self.selected;
        out
    }

    /// Return a clone with every point rotated around `center` by `angle_rad`.
    pub fn rotated(&self, center: glam::Vec3, angle_rad: f32) -> Self {
        self.rotated_about_axis(center.as_dvec3(), glam::DVec3::Z, angle_rad as f64)
    }

    /// Return a clone rotated about an arbitrary world-space axis.
    pub fn rotated_about_axis(
        &self,
        center: glam::DVec3,
        axis: glam::DVec3,
        angle_rad: f64,
    ) -> Self {
        // f64 throughout: a centre rounded to f32 far from the origin
        // (0.5 unit steps at 6.5e6) tears a small rotated shape apart.
        let axis = axis.normalize_or(glam::DVec3::Z);
        let rotation = glam::DQuat::from_axis_angle(axis, angle_rad);
        let (s, c) = angle_rad.sin_cos();
        let mut out = self.clone();
        out.name = self.name.prefixed("preview_");
        out.color = Self::CYAN;
        out.selected = false;
        // Zero-angle preview (first ROTATE frame): skip the geometry
        // remap (and its geom_mut deep clone); the marker block below
        // still runs, so marker normalisation is unchanged.
        if angle_rad != 0.0 {
            let geom = out.geom_mut();
            map_points(&mut geom.points, geom.points_low.dense_mut(), |point| {
                center + rotation * (point - center)
            });
        }
        if let Some(marker) = &mut out.point_marker {
            marker.origin = center + rotation * (marker.origin - center);
            marker.normal = (rotation * marker.normal).normalize_or(glam::DVec3::Z);
            marker.axis_x = (rotation * marker.axis_x).normalize_or(glam::DVec3::X);
            marker.axis_y = (rotation * marker.axis_y).normalize_or(glam::DVec3::Y);
        }
        if angle_rad != 0.0 && !out.text_verts.is_empty() {
            out.text_verts = map_text_verts(&self.text_verts, |x, y, z| {
                let v = glam::DVec3::new(x, y, z) - center;
                let mapped = center + v * c + axis.cross(v) * s + axis * axis.dot(v) * (1.0 - c);
                (mapped.x, mapped.y, mapped.z)
            });
        }
        if angle_rad != 0.0 {
            out.node_snap_from_dot = false;
            if !out.tangent_geoms.is_empty() {
                if let Some(extras) = out.geom_mut().extras.as_deref_mut() {
                    for tg in &mut extras.tangent_geoms {
                        let rotated = tg.rotated(center, axis, angle_rad);
                        *tg = rotated;
                    }
                }
            }
        }
        out.clear_searchable_text();
        out
    }

    /// Return a clone with every point uniformly scaled from `center` by `factor`.
    pub fn scaled(&self, center: glam::Vec3, factor: f32) -> Self {
        self.scaled_precise(center.as_dvec3(), factor as f64)
    }

    /// Uniform preview scaling without rounding a world-space base to f32.
    pub fn scaled_precise(&self, center: glam::DVec3, factor: f64) -> Self {
        let mut out = self.clone();
        out.name = self.name.prefixed("preview_");
        out.color = Self::CYAN;
        out.selected = false;
        // Identity preview (first SCALE frame): keep the shared geometry
        // (and the exact source bits) instead of deep-cloning for a ×1 map.
        if factor == 1.0 {
            out.clear_searchable_text();
            return out;
        }
        out.node_snap_from_dot = false;
        if let Some(marker) = out.point_marker.as_deref().copied() {
            let normal = marker.normal.normalize_or(glam::DVec3::Z);
            let target_origin = center + (marker.origin - center) * factor;
            {
                let geom = out.geom_mut();
                map_points(&mut geom.points, geom.points_low.dense_mut(), |point| {
                    let delta = point - marker.origin;
                    let axial = normal * delta.dot(normal);
                    target_origin + (delta - axial) + axial * factor
                });
            }
            if let Some(target) = &mut out.point_marker {
                target.origin = target_origin;
            }
        } else {
            {
                let geom = out.geom_mut();
                map_points(&mut geom.points, geom.points_low.dense_mut(), |point| {
                    center + (point - center) * factor
                });
            }
        }
        if !out.text_verts.is_empty() {
            let (cx, cy, cz) = (center.x, center.y, center.z);
            let f = factor;
            out.text_verts = map_text_verts(&self.text_verts, |x, y, z| {
                (cx + (x - cx) * f, cy + (y - cy) * f, cz + (z - cz) * f)
            });
        }
        if !out.tangent_geoms.is_empty() {
            if let Some(extras) = out.geom_mut().extras.as_deref_mut() {
                for tg in &mut extras.tangent_geoms {
                    let scaled = tg.scaled(center, factor);
                    *tg = scaled;
                }
            }
        }
        out.clear_searchable_text();
        out
    }

    /// Return a clone mirrored across the line through `p1`→`p2`.
    pub fn mirrored(&self, p1: glam::Vec3, p2: glam::Vec3) -> Self {
        self.mirrored_in_plane(p1, p2, glam::Vec3::Z)
    }

    /// Return a clone reflected through the plane containing the picked line
    /// and the supplied working-plane normal.
    pub fn mirrored_in_plane(
        &self,
        p1: glam::Vec3,
        p2: glam::Vec3,
        working_normal: glam::Vec3,
    ) -> Self {
        self.mirrored_in_plane_precise(p1.as_dvec3(), p2.as_dvec3(), working_normal.as_dvec3())
    }

    /// A short mirror axis may collapse entirely with single-precision coordinates.
    pub fn mirrored_in_plane_precise(
        &self,
        p1: glam::DVec3,
        p2: glam::DVec3,
        working_normal: glam::DVec3,
    ) -> Self {
        let plane_normal = (p2 - p1)
            .cross(working_normal.normalize_or_zero())
            .normalize_or_zero();
        let mut out = self.clone();
        out.name = self.name.prefixed("preview_");
        out.color = Self::CYAN;
        out.selected = false;
        if plane_normal.length_squared() < 1e-12 {
            return out;
        }
        {
            let geom = out.geom_mut();
            map_points(&mut geom.points, geom.points_low.dense_mut(), |point| {
                point - 2.0 * plane_normal.dot(point - p1) * plane_normal
            });
        }
        if let Some(marker) = &mut out.point_marker {
            let normal = plane_normal;
            marker.origin -= 2.0 * normal.dot(marker.origin - p1) * normal;
            marker.normal = (marker.normal - 2.0 * normal.dot(marker.normal) * normal)
                .normalize_or(glam::DVec3::Z);
            marker.axis_x = (marker.axis_x - 2.0 * normal.dot(marker.axis_x) * normal)
                .normalize_or(glam::DVec3::X);
            marker.axis_y = (marker.axis_y - 2.0 * normal.dot(marker.axis_y) * normal)
                .normalize_or(glam::DVec3::Y);
        }
        // Glyph quads reflect wholesale (true mirror) — the caller only routes
        // text through here for MIRRTEXT-on; MIRRTEXT-off relocates via
        // `translated` so glyphs stay readable.
        if !out.text_verts.is_empty() {
            let normal = plane_normal;
            out.text_verts = map_text_verts(&self.text_verts, |x, y, z| {
                let point = glam::DVec3::new(x, y, z);
                let mapped = point - 2.0 * normal.dot(point - p1) * normal;
                (mapped.x, mapped.y, mapped.z)
            });
        }
        if !self.tangent_geoms.is_empty() {
            out.tangent_geoms = self
                .tangent_geoms
                .iter()
                .map(|tg| tg.mirrored(p1, plane_normal))
                .collect();
        }
        out.node_snap_from_dot = false;
        out.clear_searchable_text();
        out
    }

    /// Total arc-length of this wire (sum of segment lengths).
    #[allow(dead_code)]
    pub fn length(&self) -> f32 {
        self.points
            .windows(2)
            .map(|w| {
                let dx = w[1][0] - w[0][0];
                let dy = w[1][1] - w[0][1];
                let dz = w[1][2] - w[0][2];
                (dx * dx + dy * dy + dz * dz).sqrt()
            })
            .sum()
    }

    /// Plot output: a circle, arc or ellipse drawn as one unbroken run, and
    /// each of a polyline's arcs (one pen-up separated run per arc), takes its
    /// points again from its geometry, fine enough that a large radius stays
    /// round on paper; a tapered arc's widths follow its points. The display
    /// set keeps few points for such curves, since the GPU draws them
    /// analytically.
    ///
    /// The chord tolerance is relative (sagitta ≤ 2e-5 of the radius), so a
    /// large radius stays round. `max_sagitta`, in the wire's own units, is
    /// what the plot can still show: a viewport passes the model length of
    /// a fraction of its paper size. A curve far smaller than the sheet then
    /// takes only the points the paper can resolve, never fewer than
    /// [`PLOT_CURVE_MIN_SEGMENTS`] a turn, instead of ~500 for a
    /// 0.1 m circle drawn 0.08 mm wide (100 000 of them made a 950 MB page).
    pub fn resample_plot_curve(&mut self, max_sagitta: Option<f64>) {
        use glam::DVec3;
        if self.tangent_geoms.is_empty()
            || self.points.len() < 2
            || self.point_marker.is_some()
            || !self.pattern_stations.is_empty()
            || !(self.taper_widths.is_empty() || self.taper_widths.len() == self.points.len())
            || matches!(self.dash_closure, DashClosure::Polyline { .. })
        {
            return;
        }
        let pen_up = |p: &[f32; 3]| p.iter().any(|v| !v.is_finite());
        let count = self.tangent_geoms.len();
        if self.points.split(pen_up).count() != count {
            return;
        }
        let runs: Vec<Option<Vec<DVec3>>> = {
            let mut start = 0;
            self.points
                .split(pen_up)
                .zip(self.tangent_geoms.iter())
                .map(|(run, geom)| {
                    let range = start..start + run.len();
                    start = range.end + 1;
                    self.resampled_run(range, geom, max_sagitta)
                })
                .collect()
        };
        if runs.iter().all(Option::is_none) {
            return;
        }
        let tapered = !self.taper_widths.is_empty();
        let mut points = Vec::new();
        let mut low = Vec::new();
        let mut widths = Vec::new();
        let mut start = 0;
        for run in runs {
            let len = self.points[start..].iter().take_while(|p| !pen_up(p)).count();
            let range = start..start + len;
            if start > 0 {
                points.push([f32::NAN; 3]);
                low.push([0.0; 3]);
                widths.push(0.0);
            }
            match run {
                Some(run) => {
                    if tapered {
                        let (from, to) =
                            (self.taper_widths[range.start], self.taper_widths[range.end - 1]);
                        let last = (run.len() - 1) as f32;
                        widths.extend((0..run.len()).map(|k| from + (to - from) * k as f32 / last));
                    }
                    for p in run {
                        let high = p.as_vec3();
                        points.push(high.to_array());
                        low.push((p - high.as_dvec3()).as_vec3().to_array());
                    }
                }
                None => {
                    if tapered {
                        widths.extend_from_slice(&self.taper_widths[range.clone()]);
                    }
                    for index in range.clone() {
                        points.push(self.points[index]);
                        low.push(self.points_low.get(index).unwrap_or([0.0; 3]));
                    }
                }
            }
            start = range.end + 1;
        }
        self.points = points.into();
        self.points_low = low.into();
        if tapered {
            self.taper_widths = widths;
        }
    }

    /// The points of one run of [`Self::resample_plot_curve`] taken again from
    /// its curve, or `None` when the run stays as it is.
    fn resampled_run(
        &self,
        run: std::ops::Range<usize>,
        geom: &TangentGeom,
        max_sagitta: Option<f64>,
    ) -> Option<Vec<glam::DVec3>> {
        use glam::DVec3;
        const MAX_POINTS: usize = 16384;
        if run.len() < 2 {
            return None;
        }
        let v = |a: [f64; 3]| DVec3::from_array(a);
        // (centre, x axis, y axis, start, end), each axis carrying its radius.
        let (c, ax, ay, t0, t1) = match *geom {
            TangentGeom::Circle { center, radius } => (
                DVec3::new(center[0] as f64, center[1] as f64, center[2] as f64),
                DVec3::X * radius as f64,
                DVec3::Y * radius as f64,
                0.0,
                std::f64::consts::TAU,
            ),
            TangentGeom::PlanarCircle {
                center,
                axis_x,
                axis_y,
                radius,
            } => (
                v(center),
                v(axis_x).normalize_or_zero() * radius,
                v(axis_y).normalize_or_zero() * radius,
                0.0,
                std::f64::consts::TAU,
            ),
            TangentGeom::Arc {
                center,
                axis_x,
                axis_y,
                radius,
                start_angle,
                end_angle,
            } => (
                v(center),
                v(axis_x).normalize_or_zero() * radius,
                v(axis_y).normalize_or_zero() * radius,
                start_angle,
                if end_angle < start_angle {
                    end_angle + std::f64::consts::TAU
                } else {
                    end_angle
                },
            ),
            TangentGeom::PlanarEllipse {
                center,
                major_axis,
                normal,
                minor_axis_ratio,
                start_param,
                end_param,
            } => {
                let major = v(major_axis);
                let minor =
                    v(normal).cross(major).normalize_or_zero() * major.length() * minor_axis_ratio;
                (
                    v(center),
                    major,
                    minor,
                    start_param,
                    if end_param < start_param {
                        end_param + std::f64::consts::TAU
                    } else {
                        end_param
                    },
                )
            }
            TangentGeom::Line { .. } => return None,
        };
        let size = ax.length().max(ay.length());
        if !(size.is_finite() && size > 0.0 && (t1 - t0).is_finite()) {
            return None;
        }
        let at = |t: f64| c + ax * t.cos() + ay * t.sin();
        let last = run.len() - 1;
        let (first_pt, last_pt) =
            (self.point_world(run.start, 1.0), self.point_world(run.end - 1, 1.0));
        let close = |a: DVec3, b: DVec3| a.distance(b) <= size * 1e-4 + 1e-9;
        // The run must be this curve, in either direction.
        let reversed = if close(first_pt, at(t0)) && close(last_pt, at(t1)) {
            false
        } else if close(first_pt, at(t1)) && close(last_pt, at(t0)) {
            true
        } else {
            return None;
        };
        let n =
            (((t1 - t0) / plot_curve_step(size, max_sagitta)).ceil() as usize).clamp(1, MAX_POINTS);
        // Without a plot tolerance the display points are only ever refined;
        // with one the curve also sheds the points the paper cannot show.
        if n == last || (n < last && max_sagitta.is_none()) {
            return None;
        }
        Some(
            (0..=n)
                .map(|k| {
                    let k = if reversed { n - k } else { k };
                    at(t0 + (t1 - t0) * k as f64 / n as f64)
                })
                .collect(),
        )
    }

    pub fn point_world(&self, index: usize, view_height: f64) -> glam::DVec3 {
        let high = self.points[index];
        let low = self.points_low.get(index).unwrap_or([0.0; 3]);
        let point = glam::DVec3::new(
            high[0] as f64 + low[0] as f64,
            high[1] as f64 + low[1] as f64,
            high[2] as f64 + low[2] as f64,
        );
        self.point_marker
            .as_deref()
            .map_or(point, |marker| marker.resolve(point, view_height))
    }
}

/// The finest angular step a plotted curve takes: 2·acos(1 − 2e-5), a
/// sagitta of 2e-5 of the radius.
const PLOT_CURVE_STEP: f64 = 0.0126;

/// The fewest segments a full turn of a plotted curve takes, however small
/// it is on paper.
pub const PLOT_CURVE_MIN_SEGMENTS: u32 = 8;

/// The angular step of a plotted curve of radius `radius`: fine enough that
/// its sagitta stays within 2e-5 of the radius and, with `max_sagitta`, no
/// finer than keeping it within `max_sagitta` needs, between
/// [`PLOT_CURVE_STEP`] and a [`PLOT_CURVE_MIN_SEGMENTS`]-gon.
pub(crate) fn plot_curve_step(radius: f64, max_sagitta: Option<f64>) -> f64 {
    let coarsest = std::f64::consts::TAU / f64::from(PLOT_CURVE_MIN_SEGMENTS);
    match max_sagitta {
        Some(sagitta) if sagitta.is_finite() && sagitta > 0.0 && radius > 0.0 => {
            let ratio = (sagitta / radius).min(1.0);
            (2.0 * (1.0 - ratio).acos()).clamp(PLOT_CURVE_STEP, coarsest)
        }
        _ => PLOT_CURVE_STEP,
    }
}

fn map_points(
    points: &mut [[f32; 3]],
    points_low: &mut Vec<[f32; 3]>,
    map: impl Fn(glam::DVec3) -> glam::DVec3,
) {
    let old_low = std::mem::take(points_low);
    points_low.reserve(points.len());
    for (index, high) in points.iter_mut().enumerate() {
        if !high[0].is_finite() || !high[1].is_finite() || !high[2].is_finite() {
            points_low.push([0.0; 3]);
            continue;
        }
        let low = old_low.get(index).copied().unwrap_or([0.0; 3]);
        let mapped = map(glam::DVec3::new(
            high[0] as f64 + low[0] as f64,
            high[1] as f64 + low[1] as f64,
            high[2] as f64 + low[2] as f64,
        ));
        let (hx, lx) = WireModel::split_ds(mapped.x);
        let (hy, ly) = WireModel::split_ds(mapped.y);
        let (hz, lz) = WireModel::split_ds(mapped.z);
        *high = [hx, hy, hz];
        points_low.push([lx, ly, lz]);
    }
}

impl WireModel {
    /// Remap every text channel geometrically in ONE call.
    ///
    /// The SDF quads and the searchable runs describe the same placed text;
    /// transforming one without the other strands invisible text away from its
    /// outlines. Every geometric remap of text (block expand, OCS→WCS, paper
    /// projection, preview drags) MUST go through here so the rule — origins
    /// via `map`, everything else read off what `map` makes of the run's
    /// baseline and height — lives in exactly one place instead of being
    /// re-implemented (and drifted) per call site.
    pub fn map_text_layout(&mut self, map: &dyn Fn([f64; 3]) -> [f64; 3]) {
        if !self.text_verts.is_empty() {
            let geom = self.geom_mut();
            geom.text_verts = map_text_verts(&geom.text_verts, |x, y, z| {
                let p = map([x, y, z]);
                (p[0], p[1], p[2])
            });
        }
        self.map_searchable_runs(map);
    }

    /// Remap only the searchable runs (origin, cap height, advance, rotation).
    /// Used where the quads need custom handling (per-vertex colour, per-quad
    /// culling) but the runs must follow the same geometry — same rule as
    /// [`Self::map_text_layout`], runs half.
    pub fn map_searchable_runs(&mut self, map: &dyn Fn([f64; 3]) -> [f64; 3]) {
        if self.searchable_text.is_empty() {
            return;
        }
        map_searchable_runs(&mut self.searchable_text, map);
    }

    fn clear_searchable_text(&mut self) {
        if self.searchable_text.is_empty() {
            return;
        }
        let geom = self.geom_mut();
        if let Some(extras) = geom.extras.as_deref_mut() {
            extras.searchable_text.clear();
            if extras.is_empty() {
                geom.extras = None;
            }
        }
    }
}

/// Remap a run slice geometrically: origins via `map`, and the size, turn,
/// lean and mirroring from what `map` makes of the run's baseline and of its
/// letters' height. So a block scaled unevenly stretches its text as it does
/// the outlines. The single rule behind [`WireModel::map_text_layout`] and
/// [`WireModel::map_searchable_runs`]; batch code (block expand) maps runs it
/// appends to shared entries through this so the geometry can never drift
/// from the method pair.
pub fn map_searchable_runs(runs: &mut [SearchableTextRun], map: &dyn Fn([f64; 3]) -> [f64; 3]) {
    use glam::DVec3;
    for run in runs {
        let origin = DVec3::from(run.origin);
        let at = DVec3::from(map(run.origin));
        run.origin = at.into();
        // Measured over the height: far from zero a shorter step loses digits.
        let step = f64::from(run.height);
        if !(step > 0.0 && step.is_finite() && at.is_finite()) {
            continue;
        }
        let (sin, cos) = f64::from(run.rotation).sin_cos();
        let along = DVec3::new(cos, sin, 0.0);
        let square = DVec3::new(-sin, cos, 0.0) * if run.mirrored { -1.0 } else { 1.0 };
        let up = square + along * f64::from(run.shear);
        let seen = |way: DVec3| (DVec3::from(map((origin + way * step).into())) - at) / step;
        let (new_along, new_up) = (seen(along), seen(up));
        let (wide, moved) = (new_along.length(), |a: DVec3, b: DVec3| (a - b).abs().max_element());
        if !(new_along.is_finite() && new_up.is_finite()) || wide < 1e-9 {
            continue;
        }
        // Only moved: what is left is rounding.
        if moved(new_along, along).max(moved(new_up, up)) < 1e-6 {
            continue;
        }
        let new_way = new_along / wide;
        let tall = new_up.reject_from_normalized(new_way).length();
        run.adv_width = (f64::from(run.adv_width) * wide) as f32;
        run.height = (step * tall) as f32;
        let flat = new_along.truncate();
        if flat.length() < 1e-6 * wide {
            continue;
        }
        run.rotation = flat.y.atan2(flat.x) as f32;
        // A run has no plane of its own: seen from the side it stays upright.
        let across = new_way.truncate().perp_dot(new_up.truncate());
        let level = new_along.z.abs() < 1e-3 * wide && new_up.z.abs() < 1e-3 * new_up.length();
        if level && tall > 1e-9 {
            run.mirrored = across < 0.0;
            run.shear = (new_up.dot(new_way) / tall) as f32;
        }
    }
}

/// Overlap of a text run's rect with an axis-aligned rect (SAT on both axes).
///
/// The run occupies `adv_width` along its baseline direction and roughly
/// `height` above (cap) plus a descender allowance below: corners span
/// `[-0.3h, +1.0h]` across the baseline. `rect` is `[x0, y0, x1, y1]`.
/// Conservative by design (it only gates searchability, never drawing).
pub fn run_rect_overlap(
    origin: [f64; 2],
    rotation: f32,
    adv_width: f64,
    height: f64,
    rect: [f64; 4],
) -> bool {
    if !adv_width.is_finite() || !height.is_finite() || adv_width <= 0.0 || height <= 0.0 {
        return true;
    }
    let (s, c) = rotation.sin_cos();
    let (dx, dy) = (c as f64, s as f64);
    let (nx, ny) = (-dy, dx);
    let corners = [
        [
            origin[0] + nx * -0.3 * height,
            origin[1] + ny * -0.3 * height,
        ],
        [
            origin[0] + dx * adv_width + nx * -0.3 * height,
            origin[1] + dy * adv_width + ny * -0.3 * height,
        ],
        [
            origin[0] + dx * adv_width + nx * height,
            origin[1] + dy * adv_width + ny * height,
        ],
        [origin[0] + nx * height, origin[1] + ny * height],
    ];
    // Separating-axis test on the OBB axes plus world x/y.
    for (ax, ay) in [(dx, dy), (nx, ny), (1.0, 0.0), (0.0, 1.0)] {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for p in &corners {
            let t = p[0] * ax + p[1] * ay;
            lo = lo.min(t);
            hi = hi.max(t);
        }
        let (mut rlo, mut rhi) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in [
            [rect[0], rect[1]],
            [rect[2], rect[1]],
            [rect[2], rect[3]],
            [rect[0], rect[3]],
        ] {
            let t = p[0] * ax + p[1] * ay;
            rlo = rlo.min(t);
            rhi = rhi.max(t);
        }
        if hi < rlo || rhi < lo {
            return false;
        }
    }
    true
}

/// Map every glyph vertex's double-single world position through `f`, re-
/// splitting the result. The preview transforms above move `points`, but SDF
/// glyph quads live in `text_verts` (absolute-world double-single) — so a text
/// ghost (MOVE / COPY / ROTATE / SCALE / STRETCH / MIRROR preview) must carry
/// these along or the dragged text renders frozen at its source (issue #316).
/// Paper-space viewport projection uses it for the same reason (issue #385).
pub fn map_text_verts(
    verts: &[crate::display::text_vertex::TextVertex],
    f: impl Fn(f64, f64, f64) -> (f64, f64, f64),
) -> Vec<crate::display::text_vertex::TextVertex> {
    use crate::display::text_vertex::split_ds;
    verts
        .iter()
        .map(|v| {
            let (nx, ny, nz) = f(
                v.pos[0] as f64 + v.pos_low[0] as f64,
                v.pos[1] as f64 + v.pos_low[1] as f64,
                v.pos[2] as f64 + v.pos_low[2] as f64,
            );
            let (xh, xl) = split_ds(nx);
            let (yh, yl) = split_ds(ny);
            let (zh, zl) = split_ds(nz);
            crate::display::text_vertex::TextVertex {
                pos: [xh, yh, zh],
                pos_low: [xl, yl, zl],
                ..*v
            }
        })
        .collect()
}

impl WireExtras {
    /// Whether `other` carries the same aids, bit for bit ([`WireGeom::same_geometry`]).
    fn same_as(&self, other: &WireExtras) -> bool {
        fn same_bytes<T: bytemuck::Pod>(a: &[T], b: &[T]) -> bool {
            bytemuck::cast_slice::<T, u8>(a) == bytemuck::cast_slice::<T, u8>(b)
        }
        // An MLINE element's colour is rare: its debug form is exact.
        fn same_debug<T: std::fmt::Debug>(a: &T, b: &T) -> bool {
            format!("{a:?}") == format!("{b:?}")
        }
        self.snap_pts.len() == other.snap_pts.len()
            && self.snap_pts.iter().zip(&other.snap_pts).all(|((a, hint_a), (b, hint_b))| {
                a.to_array().map(f64::to_bits) == b.to_array().map(f64::to_bits)
                    && std::mem::discriminant(hint_a) == std::mem::discriminant(hint_b)
            })
            && same_bytes(&self.fill_tris, &other.fill_tris)
            && same_bytes(&self.fill_tris_low, &other.fill_tris_low)
            && same_bytes(&self.pick_tris, &other.pick_tris)
            && same_bytes(&self.pick_tris_low, &other.pick_tris_low)
            && same_bytes(&self.taper_widths, &other.taper_widths)
            && same_bytes(&self.pattern_stations, &other.pattern_stations)
            && same_bytes(&self.text_verts, &other.text_verts)
            && match (&self.plot_clip, &other.plot_clip) {
                (None, None) => true,
                (Some(a), Some(b)) => same_bytes(a, b),
                _ => false,
            }
            && self.text_by_layer == other.text_by_layer
            && self.strokes_by_layer == other.strokes_by_layer
            && self.element_linetype == other.element_linetype
            && self.tangent_geoms == other.tangent_geoms
            && self.searchable_text == other.searchable_text
            && match (&self.element_color, &other.element_color) {
                (None, None) => true,
                (Some(ours), Some(theirs)) => same_debug(ours, theirs),
                _ => false,
            }
            && self.solid_normal.map(|n| n.map(f32::to_bits)) == other.solid_normal.map(|n| n.map(f32::to_bits))
    }
}

impl WireGeom {
    /// Whether `other` holds the same geometry, bit for bit: two tessellations
    /// of one object that may then share a single copy.
    pub fn same_geometry(&self, other: &WireGeom) -> bool {
        fn same_points(a: &[[f32; 3]], b: &[[f32; 3]]) -> bool {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits))
        }
        let same_extras = match (self.extras.as_deref(), other.extras.as_deref()) {
            (None, None) => true,
            (Some(ours), Some(theirs)) => ours.same_as(theirs),
            _ => false,
        };
        same_extras
            && same_points(&self.points, &other.points)
            && self.points_low.same_bits(&other.points_low, self.points.len())
            && self.key_vertices.len() == other.key_vertices.len()
            && self
                .key_vertices
                .iter()
                .zip(&other.key_vertices)
                .all(|(a, b)| a.map(f64::to_bits) == b.map(f64::to_bits))
    }

    pub fn estimated_bytes(&self) -> usize {
        fn bytes<T>(values: &Vec<T>) -> usize {
            values.capacity() * std::mem::size_of::<T>()
        }
        std::mem::size_of::<Self>()
            + self.extras.as_deref().map_or(0, |extras| {
                std::mem::size_of::<WireExtras>()
                    + bytes(&extras.snap_pts)
                    + bytes(&extras.tangent_geoms)
                    + extras.plot_clip.as_deref().map_or(0, std::mem::size_of_val)
                    + bytes(&extras.fill_tris)
                    + bytes(&extras.fill_tris_low)
                    + bytes(&extras.pick_tris)
                    + bytes(&extras.pick_tris_low)
                    + bytes(&extras.taper_widths)
                    + bytes(&extras.pattern_stations)
                    + bytes(&extras.text_verts)
                    + bytes(&extras.text_by_layer)
                    + bytes(&extras.searchable_text)
                    + extras
                        .element_linetype
                        .as_ref()
                        .map_or(0, String::capacity)
            })
            + self.points.retained_bytes()
            + self.points_low.allocated_bytes()
            + bytes(&self.key_vertices)
    }

    /// The empty geometry as a shared `Arc`: a wire built from `Default` costs
    /// one refcount bump, not an allocation, until it is written. Clones of the
    /// shared empty value detach on their first write.
    fn empty_arc() -> std::sync::Arc<WireGeom> {
        static EMPTY: std::sync::OnceLock<std::sync::Arc<WireGeom>> = std::sync::OnceLock::new();
        std::sync::Arc::clone(EMPTY.get_or_init(|| std::sync::Arc::new(WireGeom::default())))
    }
}

impl Default for WireModel {
    fn default() -> Self {
        Self {
            geom: WireGeom::empty_arc(),
            point_marker: None,
            name: String::new().into(),
            color: Self::WHITE,
            bg_adapt: None,
            selected: false,
            line_weight_px: 1.0,
            world_width: 0.0,
            aci: 0,
            aabb: Self::UNBOUNDED_AABB,
            plinegen: true,
            dash_from_start: false,
            dash_closure: DashClosure::Open,
            display_visible: true,
            snap_only: false,
            region_boundary_click: false,
            tangent_from_points: false,
            node_snap_from_dot: false,
            reference_only: false,
            plot_visible: true,
            fill_is_3d: false,
            fill_is_2d_solid: false,
            render_instance: None,
            style: None,
        }
    }
}

impl std::ops::Deref for WireModel {
    type Target = WireGeom;

    fn deref(&self) -> &WireGeom {
        &self.geom
    }
}

impl std::ops::DerefMut for WireModel {
    fn deref_mut(&mut self) -> &mut WireGeom {
        std::sync::Arc::make_mut(&mut self.geom)
    }
}

impl WireModel {
    /// The geometry as one mutable block, copied first when shared. Lets a
    /// transform borrow two of its buffers at once; `wire.points.push(..)`
    /// needs no call at all.
    pub fn geom_mut(&mut self) -> &mut WireGeom {
        std::sync::Arc::make_mut(&mut self.geom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A circle wire as the display set draws it: `display` points round a
    /// planar circle at UTM-like coordinates, closed.
    fn plotted_circle(radius: f64, display: usize) -> WireModel {
        let center = [548_000.0, 8_596_000.0, 0.0];
        let mut wire = WireModel::default();
        wire.tangent_geoms.push(TangentGeom::PlanarCircle {
            center,
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius,
        });
        let (mut points, mut low) = (Vec::new(), Vec::new());
        for k in 0..=display {
            let t = std::f64::consts::TAU * k as f64 / display as f64;
            let p = glam::DVec3::new(
                center[0] + radius * t.cos(),
                center[1] + radius * t.sin(),
                0.0,
            );
            let high = p.as_vec3();
            points.push(high.to_array());
            low.push((p - high.as_dvec3()).as_vec3().to_array());
        }
        wire.points = points.into();
        wire.points_low = low.into();
        wire
    }

    #[test]
    fn a_plotted_curve_far_below_the_paper_resolution_takes_few_points() {
        // A 0.1 m circle in a 1:2500 viewport 574 mm tall: the sagitta the
        // viewport passes is 1e-5 of 574 mm, in metres.
        let max_sagitta = 1e-5 * 574.0 / (574.0 / 1435.0);
        let mut wire = plotted_circle(0.1, 4);
        wire.resample_plot_curve(Some(max_sagitta));
        assert_eq!(wire.points.len(), PLOT_CURVE_MIN_SEGMENTS as usize + 1);
        // Drawn finer for the screen, it sheds the points the paper cannot show.
        let mut wire = plotted_circle(0.1, 48);
        wire.resample_plot_curve(Some(max_sagitta));
        assert_eq!(wire.points.len(), PLOT_CURVE_MIN_SEGMENTS as usize + 1);
        // Without the viewport's tolerance it keeps the relative one…
        let mut wire = plotted_circle(0.1, 4);
        wire.resample_plot_curve(None);
        assert!(wire.points.len() > 490, "{}", wire.points.len());
        // …and never drops a display point.
        let mut wire = plotted_circle(0.1, 600);
        wire.resample_plot_curve(None);
        assert_eq!(wire.points.len(), 601);
    }

    #[test]
    fn each_arc_of_a_polyline_is_plotted_fine_and_keeps_its_taper() {
        use std::f64::consts::PI;
        // Two arcs of 16 chords with a pen-up between them, as a polyline's
        // arcs reach the plot.
        let arc = |x: f64| TangentGeom::Arc {
            center: [x, 0.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 40.0,
            start_angle: 0.0,
            end_angle: PI,
        };
        let run = |x: f64| {
            (0..=16).map(move |i| {
                let t = PI * i as f64 / 16.0;
                [(x + 40.0 * t.cos()) as f32, (40.0 * t.sin()) as f32, 0.0]
            })
        };
        let points: Vec<[f32; 3]> =
            run(0.0).chain([[f32::NAN; 3]]).chain(run(500.0)).collect();
        let mut wire = WireModel::default();
        wire.taper_widths = (0..points.len()).map(|i| (i % 17) as f32 / 16.0).collect();
        wire.taper_widths[17] = 0.0;
        for i in 0..=16 {
            wire.taper_widths[18 + i] = 5.0 - i as f32 / 4.0;
        }
        wire.points_low = vec![[0.0; 3]; points.len()].into();
        wire.points = points.into();
        wire.set_tangent_geoms(vec![arc(0.0), arc(500.0)]);
        wire.world_width = 5.0;
        wire.resample_plot_curve(None);
        let runs: Vec<_> = wire.points.split(|p| p[0].is_nan()).collect();
        assert_eq!(runs.len(), 2);
        assert!(runs.iter().all(|run| run.len() > 200), "{}", runs[0].len());
        assert_eq!(wire.taper_widths.len(), wire.points.len());
        assert_eq!(wire.points_low.len(), wire.points.len());
        let second = runs[0].len() + 1;
        assert_eq!((wire.taper_widths[0], wire.taper_widths[second - 2]), (0.0, 1.0));
        assert_eq!(wire.taper_widths[second], 5.0);
        assert_eq!(wire.taper_widths.last(), Some(&1.0));
        let p = wire.point_world(second, 1.0);
        assert!(p.distance(glam::DVec3::new(540.0, 0.0, 0.0)) < 1e-6);
    }

    #[test]
    fn a_large_plotted_curve_keeps_its_chords_within_the_viewport_tolerance() {
        // 200 m across in the same viewport (80 mm on paper).
        let max_sagitta = 1e-5 * 574.0 / (574.0 / 1435.0);
        let mut wire = plotted_circle(100.0, 64);
        wire.resample_plot_curve(Some(max_sagitta));
        let n = wire.points.len();
        assert!(n > 64 && n < 500, "{n}");
        let center = glam::DVec3::new(548_000.0, 8_596_000.0, 0.0);
        for i in 0..n {
            let p = wire.point_world(i, 1.0);
            // Every point on the circle…
            assert!(((p - center).length() - 100.0).abs() < 1e-6);
            // …and every chord's midpoint within the sagitta of it.
            if i + 1 < n {
                let mid = (p + wire.point_world(i + 1, 1.0)) / 2.0;
                let sagitta = 100.0 - (mid - center).length();
                assert!(sagitta <= max_sagitta * (1.0 + 1e-6), "{sagitta}");
            }
        }
    }

    #[test]
    fn the_plot_curve_step_keeps_the_sagitta_and_its_bounds() {
        let coarsest = std::f64::consts::TAU / f64::from(PLOT_CURVE_MIN_SEGMENTS);
        assert_eq!(plot_curve_step(1.0, None), PLOT_CURVE_STEP);
        assert_eq!(plot_curve_step(1.0, Some(0.0)), PLOT_CURVE_STEP);
        assert_eq!(plot_curve_step(1.0, Some(f64::NAN)), PLOT_CURVE_STEP);
        assert_eq!(plot_curve_step(1.0, Some(5.0)), coarsest);
        assert_eq!(plot_curve_step(1.0, Some(1e-9)), PLOT_CURVE_STEP);
        // In between, the chord's sagitta is the tolerance.
        let step = plot_curve_step(10.0, Some(0.01));
        assert!(step > PLOT_CURVE_STEP && step < coarsest);
        let sagitta = 10.0 * (1.0 - (step / 2.0).cos());
        assert!((sagitta - 0.01).abs() < 1e-12, "{sagitta}");
    }

    #[test]
    fn the_hover_colour_follows_the_setting_and_falls_back_to_orange() {
        assert_eq!(WireModel::hover(), WireModel::HOVER);
        WireModel::set_hover(Some((255, 0, 51)));
        assert_eq!(WireModel::hover(), [1.0, 0.0, 0.2, 1.0]);
        WireModel::set_hover(None);
        assert_eq!(WireModel::hover(), WireModel::HOVER);
    }

    #[test]
    fn preview_transformations_preserve_and_update_tangent_geoms() {
        let mut wire = WireModel::default();
        wire.tangent_geoms.push(TangentGeom::PlanarCircle {
            center: [10.0, 20.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 5.0,
        });
        wire.tangent_geoms.push(TangentGeom::Arc {
            center: [10.0, 20.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 5.0,
            start_angle: 0.0,
            end_angle: std::f64::consts::FRAC_PI_2,
        });
        wire.tangent_geoms.push(TangentGeom::PlanarEllipse {
            center: [10.0, 20.0, 0.0],
            major_axis: [10.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            minor_axis_ratio: 0.5,
            start_param: 0.0,
            end_param: std::f64::consts::PI,
        });

        // Test translated
        let trans = wire.translated(glam::Vec3::new(5.0, -5.0, 1.0));
        assert_eq!(trans.tangent_geoms.len(), 3);
        if let TangentGeom::PlanarCircle { center, radius, .. } = trans.tangent_geoms[0] {
            assert!((center[0] - 15.0).abs() < 1e-5);
            assert!((center[1] - 15.0).abs() < 1e-5);
            assert!((center[2] - 1.0).abs() < 1e-5);
            assert!((radius - 5.0).abs() < 1e-5);
        } else {
            panic!("Expected PlanarCircle");
        }
        if let TangentGeom::Arc {
            center,
            radius,
            start_angle,
            end_angle,
            ..
        } = trans.tangent_geoms[1]
        {
            assert!((center[0] - 15.0).abs() < 1e-5);
            assert!((center[1] - 15.0).abs() < 1e-5);
            assert!((center[2] - 1.0).abs() < 1e-5);
            assert!((radius - 5.0).abs() < 1e-5);
            assert_eq!(start_angle, 0.0);
            assert_eq!(end_angle, std::f64::consts::FRAC_PI_2);
        } else {
            panic!("Expected Arc");
        }
        if let TangentGeom::PlanarEllipse {
            center,
            major_axis,
            minor_axis_ratio,
            ..
        } = trans.tangent_geoms[2]
        {
            assert!((center[0] - 15.0).abs() < 1e-5);
            assert!((center[1] - 15.0).abs() < 1e-5);
            assert!((center[2] - 1.0).abs() < 1e-5);
            assert_eq!(major_axis, [10.0, 0.0, 0.0]);
            assert_eq!(minor_axis_ratio, 0.5);
        } else {
            panic!("Expected PlanarEllipse");
        }

        // Test scaled
        let scaled = wire.scaled(glam::Vec3::new(10.0, 20.0, 0.0), 2.0);
        if let TangentGeom::PlanarCircle { radius, .. } = scaled.tangent_geoms[0] {
            assert!((radius - 10.0).abs() < 1e-5);
        } else {
            panic!("Expected PlanarCircle");
        }
        if let TangentGeom::Arc { radius, .. } = scaled.tangent_geoms[1] {
            assert!((radius - 10.0).abs() < 1e-5);
        } else {
            panic!("Expected Arc");
        }
        if let TangentGeom::PlanarEllipse { major_axis, .. } = scaled.tangent_geoms[2] {
            assert!((major_axis[0] - 20.0).abs() < 1e-5);
        } else {
            panic!("Expected PlanarEllipse");
        }

        // Test rotated
        let rot = wire.rotated(glam::Vec3::ZERO, std::f32::consts::FRAC_PI_2);
        if let TangentGeom::PlanarCircle {
            center,
            axis_x,
            axis_y,
            ..
        } = rot.tangent_geoms[0]
        {
            assert!((center[0] - -20.0).abs() < 1e-4);
            assert!((center[1] - 10.0).abs() < 1e-4);
            assert!((axis_x[1] - 1.0).abs() < 1e-4);
            assert!((axis_y[0] - -1.0).abs() < 1e-4);
        } else {
            panic!("Expected PlanarCircle");
        }

        // Test mirrored across Y=0 plane (normal = Y)
        let mirr = wire.mirrored(
            glam::Vec3::new(0.0, 0.0, 0.0),
            glam::Vec3::new(1.0, 0.0, 0.0),
        );
        if let TangentGeom::PlanarCircle { center, .. } = mirr.tangent_geoms[0] {
            assert!((center[0] - 10.0).abs() < 1e-4);
            assert!((center[1] - -20.0).abs() < 1e-4);
        } else {
            panic!("Expected PlanarCircle");
        }
    }

    #[test]
    fn map_text_layout_moves_quads_and_runs_together() {
        let mut wire = WireModel::default();
        wire.searchable_text.push(SearchableTextRun {
            text: "AB".into(),
            origin: [10.0, 20.0, 0.0],
            height: 5.0,
            rotation: 0.0,
            color: WireModel::WHITE,
            bold: false,
            font: "txt".into(),
            adv_width: 8.0,
            ..Default::default()
        });
        // Uniform scale ×2 about the origin plus translation: quads and runs
        // must agree afterwards (the lockstep this helper exists to enforce).
        wire.map_text_layout(&|p| [p[0] * 2.0 + 1.0, p[1] * 2.0, p[2]]);
        let run = &wire.searchable_text[0];
        assert_eq!(run.origin, [21.0, 40.0, 0.0]);
        assert!((run.height - 10.0).abs() < 1e-4);
        assert!((run.adv_width - 16.0).abs() < 1e-4);
        assert_eq!(run.rotation, 0.0);
    }

    /// What a map makes of a run agrees with what it makes of the corners of
    /// the box the run stands for: stretched, turned, sheared or mirrored.
    #[test]
    fn a_mapped_run_stands_where_its_corners_go() {
        let corners = |run: &SearchableTextRun| {
            let (sin, cos) = f64::from(run.rotation).sin_cos();
            let (wide, tall) = (f64::from(run.adv_width), f64::from(run.height));
            let side = if run.mirrored { -tall } else { tall };
            let lean = f64::from(run.shear) * tall;
            let [x, y, _] = run.origin;
            [
                [x + cos * wide, y + sin * wide],
                [x - sin * side + cos * lean, y + cos * side + sin * lean],
            ]
        };
        let maps: [[f64; 4]; 5] = [
            [1.0, 0.0, 0.0, 2.0],
            [2.0, 0.0, 0.0, 1.0],
            [-1.0, 0.0, 0.0, 1.0],
            [0.6, -1.6, 0.8, 1.2],
            [1.0, 0.0, 0.0, -3.0],
        ];
        for [a, b, c, d] in maps {
            for rotation in [0.0, 0.7, 3.0] {
                for (shear, mirrored) in [(0.0, false), (0.3, false), (0.3, true)] {
                    let map = |p: [f64; 3]| {
                        [500_000.0 + a * p[0] + b * p[1], 4_000_000.0 + c * p[0] + d * p[1], p[2]]
                    };
                    let run = SearchableTextRun {
                        origin: [3.0, 2.0, 0.0],
                        height: 2.5,
                        adv_width: 12.0,
                        rotation,
                        shear,
                        mirrored,
                        ..Default::default()
                    };
                    let mut runs = [run.clone()];
                    map_searchable_runs(&mut runs, &map);
                    for (now, before) in corners(&runs[0]).iter().zip(corners(&run)) {
                        let goal = map([before[0], before[1], 0.0]);
                        let off = (now[0] - goal[0]).hypot(now[1] - goal[1]);
                        assert!(off < 1e-4, "{off} {rotation} {shear} {mirrored} {:?}", runs[0]);
                    }
                }
            }
        }
    }

    #[test]
    fn run_rect_overlap_keeps_straddlers_drops_outsiders() {
        assert!(run_rect_overlap(
            [10.0, 20.0],
            0.0,
            8.0,
            5.0,
            [0.0, 0.0, 30.0, 30.0]
        ));
        assert!(!run_rect_overlap(
            [10.0, 20.0],
            0.0,
            8.0,
            5.0,
            [100.0, 100.0, 130.0, 130.0]
        ));
        // A 90° run crossing the rect edge still counts (origin-only culling
        // would have dropped it).
        assert!(run_rect_overlap(
            [28.0, 20.0],
            std::f32::consts::FRAC_PI_2,
            8.0,
            5.0,
            [0.0, 0.0, 30.0, 30.0]
        ));
        // Degenerate runs never cull (conservative: searchability only).
        assert!(run_rect_overlap(
            [500.0, 500.0],
            0.0,
            0.0,
            5.0,
            [0.0, 0.0, 30.0, 30.0]
        ));
    }

    #[test]
    fn cloned_wires_share_geometry_until_one_is_written() {
        let wire = WireModel::solid(
            "L1".to_string(),
            vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
            WireModel::WHITE,
            false,
        );
        let mut copy = wire.clone();
        assert_eq!(
            copy.points.as_ptr(),
            wire.points.as_ptr(),
            "a clone shares its geometry rather than copying every buffer"
        );
        assert_eq!(
            wire.clone_with_name("L2").points.as_ptr(),
            wire.points.as_ptr(),
            "a block occurrence reuses its prototype's geometry until it moves it"
        );
        // Restyling is a hot-field change: the geometry stays shared.
        copy.color = WireModel::CYAN;
        assert_eq!(copy.points.as_ptr(), wire.points.as_ptr());

        // A geometry write copies first, so the original is untouched.
        copy.points[1] = [20.0, 0.0, 0.0];
        assert_eq!(
            wire.points[1],
            [10.0, 0.0, 0.0],
            "writing the copy leaves the original alone"
        );
    }

    #[test]
    fn searchable_text_cleaning_handles_mtext_traps() {
        // `\P` is a real newline → space (runs arrive per-line).
        assert_eq!(clean_searchable_text("A\\PB"), "A B");
        // Decoration toggles are stripped, not searched.
        assert_eq!(clean_searchable_text("\\LAB\\l"), "AB");
        // DXF specials decode (incl. %%nnn codes).
        assert_eq!(clean_searchable_text("%%d"), "°");
        assert_eq!(clean_searchable_text("%%p"), "±");
        assert_eq!(clean_searchable_text("%%c"), "∅");
        assert_eq!(clean_searchable_text("%%065"), "A");
        // Stacking, unicode escapes and grouping braces.
        assert_eq!(clean_searchable_text("\\S1^2;"), "1/2");
        assert_eq!(clean_searchable_text("\\U+00E9"), "é");
        assert_eq!(clean_searchable_text("{AB}"), "AB");
        // Plain text survives verbatim (drawing codes stay searchable).
        assert_eq!(clean_searchable_text("CMa-03"), "CMa-03");
        assert_eq!(clean_searchable_text(""), "");
    }

    #[test]
    fn wire_model_and_wire_geom_stay_compact() {
        assert!(
            std::mem::size_of::<WireModel>() <= 128,
            "WireModel grew to {} B",
            std::mem::size_of::<WireModel>()
        );
        assert!(
            std::mem::size_of::<WireGeom>() <= 80,
            "WireGeom grew to {} B",
            std::mem::size_of::<WireGeom>()
        );
        assert_eq!(std::mem::size_of::<PointResiduals>(), 24);
    }

    #[test]
    fn plain_wire_and_preview_transforms_never_allocate_extras() {
        let mut wire = WireModel::solid(
            "10".to_string(),
            vec![[0.0, 0.0, 0.0], [10.0, 5.0, 0.0]],
            WireModel::WHITE,
            false,
        );
        assert!(wire.geom.extras.is_none());
        wire.compact_resident_geometry();
        assert!(wire.geom.extras.is_none());

        for transformed in [
            wire.translated(glam::Vec3::new(1.0, 2.0, 0.0)),
            wire.mapped(|p| p + glam::DVec3::new(1.0, 2.0, 0.0)),
            wire.rotated(glam::Vec3::ZERO, 0.5),
            wire.scaled(glam::Vec3::ZERO, 2.0),
            wire.mirrored(glam::Vec3::ZERO, glam::Vec3::X),
        ] {
            assert!(
                transformed.geom.extras.is_none(),
                "transform allocated WireExtras on a plain wire"
            );
        }
    }

    #[test]
    fn compact_resident_geometry_drops_cleared_extras() {
        let mut wire = WireModel::solid("11".to_string(), vec![], WireModel::WHITE, false);
        wire.taper_widths.push(1.5);
        wire.pattern_stations.push(2.0);
        wire.strokes_by_layer = true;
        assert!(wire.geom.extras.is_some());

        {
            let extras = wire.geom_mut().extras.as_deref_mut().unwrap();
            extras.taper_widths.clear();
            extras.pattern_stations.clear();
            extras.strokes_by_layer = false;
        }
        wire.compact_resident_geometry();
        assert!(wire.geom.extras.is_none());
    }

    #[test]
    fn wire_extras_round_trips_rare_fields_and_block_member() {
        let mut wire = WireModel::solid("12".to_string(), vec![], WireModel::WHITE, false);
        let base_bytes = wire.estimated_resident_bytes();
        wire.set_block_member(std::num::NonZeroU64::new(42));
        wire.set_effective_layer(Some(std::sync::Arc::from("LAYER_A")));
        wire.set_dash_pattern(10.0, [6.0, -4.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        wire.set_depth_override(Some(0.5));
        wire.element_linetype = Some("DASHED".to_string());
        wire.element_color = Some(document::types::Color::Index(3));
        wire.solid_normal = Some([0.0, 0.0, 1.0]);
        wire.taper_widths = vec![1.0, 2.0];
        wire.pattern_stations = vec![0.0, 10.0];
        wire.text_verts.push(bytemuck::Zeroable::zeroed());
        wire.searchable_text.push(SearchableTextRun::default());

        assert_eq!(wire.block_member_handle(), Some(document::Handle::new(42)));
        assert_eq!(wire.effective_layer_str(), Some("LAYER_A"));
        assert_eq!(wire.pattern_length(), 10.0);
        assert_eq!(wire.depth_override(), Some(0.5));
        assert_eq!(wire.element_linetype.as_deref(), Some("DASHED"));
        assert_eq!(wire.element_color, Some(document::types::Color::Index(3)));
        assert_eq!(wire.solid_normal, Some([0.0, 0.0, 1.0]));
        assert_eq!(wire.taper_widths, vec![1.0, 2.0]);
        assert_eq!(wire.pattern_stations, vec![0.0, 10.0]);
        assert_eq!(wire.text_verts.len(), 1);
        assert_eq!(wire.searchable_text.len(), 1);
        assert!(wire.estimated_resident_bytes() > base_bytes);

        wire.set_block_member(None);
        wire.set_effective_layer(None);
        wire.set_dash_pattern(0.0, [0.0; 8]);
        wire.set_depth_override(None);
        assert!(wire.style.is_none());
    }

    #[test]
    fn implicit_node_snap_preserves_utm_precision_and_transforms() {
        let p = glam::DVec3::new(500_000.123_456, 4_500_000.654_321, 12.789);
        let (x, xl) = WireModel::split_ds(p.x);
        let (y, yl) = WireModel::split_ds(p.y);
        let (z, zl) = WireModel::split_ds(p.z);
        let s = 0.005_f32;
        let wire = WireModel {
            name: WireName::from_u64(7),
            node_snap_from_dot: true,
            geom: std::sync::Arc::new(WireGeom {
                points: vec![
                    [x - s, y, z],
                    [x + s, y, z],
                    [f32::NAN; 3],
                    [x, y - s, z],
                    [x, y + s, z],
                ]
                .into(),
                points_low: PointResiduals::uniform_dot([xl, yl, zl]),
                ..WireGeom::default()
            }),
            ..Default::default()
        };

        assert!(wire.geom.extras.is_none());
        assert!(wire.style.is_none());
        assert_eq!(wire.points_low.allocated_bytes(), 0);
        assert!(wire.is_node_marker());
        assert_eq!(wire.snap_point_count(), 1);
        let got = wire.implicit_node_snap().unwrap();
        assert!((got - p).length() < 1e-6);

        let moved = wire.translated(glam::Vec3::new(10.0, -20.0, 3.0));
        assert!(moved.geom.extras.is_none());
        assert_eq!(
            moved.implicit_node_snap().unwrap().distance(p + glam::DVec3::new(10.0, -20.0, 3.0)) < 1e-5,
            true
        );

        for other in [
            wire.rotated(glam::Vec3::ZERO, 0.5),
            wire.scaled(glam::Vec3::ZERO, 2.0),
            wire.mirrored(glam::Vec3::ZERO, glam::Vec3::X),
            wire.mapped(|q| q + glam::DVec3::ONE),
        ] {
            assert!(!other.node_snap_from_dot);
            assert!(other.geom.extras.is_none());
        }
    }
}

/// Packed 0xRRGGBB of the hover highlight colour; `u32::MAX` = the default.
static HOVER_RGB: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

/// Packed 0xRRGGBB of the removal highlight colour; `u32::MAX` = the default.
static REMOVE_RGB: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

#[cfg(test)]
mod packed_point_tests {
    use super::*;

    #[test]
    fn resident_points_share_storage_and_detach_on_edit() {
        let points = vec![[1_000_000.125, 0.0, 0.0], [1_000_002.5, 1.0, 0.0]];
        let mut wires = [
            WireModel::solid_f64("1".into(), points.clone(), WireModel::WHITE, false),
            WireModel::solid_f64("2".into(), points, WireModel::WHITE, false),
        ];
        let original = wires[0].point_world(0, 1.0);
        WireModel::pack_resident_points(&mut wires);
        let (PointStorage::Shared { points: first, .. }, PointStorage::Shared { points: second, .. }) =
            (&wires[0].points.0, &wires[1].points.0)
        else {
            panic!("both point ranges should be packed");
        };
        assert!(std::sync::Arc::ptr_eq(first, second));
        assert_eq!(wires[0].point_world(0, 1.0), original);
        let snapshot = wires[0].clone();
        wires[0].points[0][0] += 10.0;
        assert_eq!(wires[1].point_world(0, 1.0), original);
        assert_eq!(snapshot.point_world(0, 1.0), original);
    }

    #[test]
    fn resident_points_low_residuals_share_storage_and_detach_on_edit() {
        let planar_a = vec![[1_000_000.125_001, 2_000_000.375_002, 0.0], [1_000_001.5, 2_000_001.5, 0.0]];
        let planar_b = vec![[1_000_002.250_003, 2_000_002.625_004, 0.0]];
        let xyz_a = vec![[1_000_003.125_005, 2_000_003.375_006, 3_000_000.125_007]];
        let mut wires = [
            WireModel::solid_f64("1".into(), planar_a, WireModel::WHITE, false),
            WireModel::solid_f64("2".into(), planar_b, WireModel::WHITE, false),
            WireModel::solid_f64("3".into(), xyz_a, WireModel::WHITE, false),
        ];
        let orig_0 = wires[0].point_world(0, 1.0);
        let orig_1 = wires[1].point_world(0, 1.0);
        let orig_2 = wires[2].point_world(0, 1.0);
        WireModel::pack_resident_points(&mut wires);
        assert_eq!(wires[0].point_world(0, 1.0), orig_0);
        assert_eq!(wires[1].point_world(0, 1.0), orig_1);
        assert_eq!(wires[2].point_world(0, 1.0), orig_2);
        let snapshot_0 = wires[0].clone();
        std::sync::Arc::make_mut(&mut wires[0].geom)
            .points_low
            .dense_mut()[0][0] += 0.25;
        assert_ne!(wires[0].point_world(0, 1.0), orig_0);
        assert_eq!(snapshot_0.point_world(0, 1.0), orig_0);
        assert_eq!(wires[1].point_world(0, 1.0), orig_1);
        assert_eq!(wires[2].point_world(0, 1.0), orig_2);
    }

    #[test]
    fn wire_name_from_u64_and_handle_are_inline_and_exact() {
        for value in [0_u64, 1, 42, 123_456_789, u64::MAX] {
            let name = WireName::from_u64(value);
            assert_eq!(name.heap_bytes(), 0);
            assert_eq!(name.as_str(), value.to_string());
            let from_handle = WireName::from_handle(document::Handle::new(value));
            assert_eq!(from_handle, name);
            assert_eq!(from_handle.heap_bytes(), 0);
        }
    }
}
