//! The lines, arrows and fills a dimension or leader draws, built before any
//! of it is tessellated for the screen.

use glam::Vec3;

pub struct DimGeom {
    /// Boundary between the angular extension lines, including when either is suppressed.
    pub ext2_start: Option<usize>,
    pub ext_lines: Vec<[f32; 3]>,
    pub dim_lines: Vec<[f32; 3]>,
    /// Arrowhead / tick outlines of a dimension: drawn solid, never in the
    /// dimension line's dashes.
    pub arrow_lines: Vec<[f32; 3]>,
    pub arrow_fill: Vec<[f32; 3]>,
    /// The members of a custom arrow block that keep a colour of their own,
    /// one entry per arrowhead and colour.
    pub arrow_parts: Vec<ArrowPart>,
    /// Each closed arrowhead's tip and base, so the line it sits on can end
    /// at its base (see [`trim_lines_at_arrow_bases`]).
    pub arrow_bases: Vec<(Vec3, Vec3)>,
    /// World-space point that `ext_lines` / `dim_lines` / `arrow_lines` /
    /// `arrow_fill` were built relative to. Dimension tessellation shifts the
    /// definition data to a nearby origin so its f32 geometry keeps
    /// sub-millimetre precision at UTM scale; consumers that need world-space
    /// points (explode) add this back. Zero for leader and multileader
    /// arrowheads, whose points are already world-space f32.
    pub origin: document::types::Vector3,
}

/// The members of a custom arrow block drawn in one explicit colour.
#[derive(Clone)]
pub struct ArrowPart {
    pub color: document::types::Color,
    pub lines: Vec<[f32; 3]>,
    pub fill: Vec<[f32; 3]>,
}

#[derive(Clone)]
pub enum ArrowKind {
    None,
    Triangle {
        size: f32,
        filled: bool,
        size_mul: f32,
    },
    /// `width` is the stroke's full width: 0 draws a hairline (Oblique,
    /// DIMTSZ), more draws a filled band (Architectural tick).
    Tick {
        size: f32,
        width: f32,
    },
    Open {
        size: f32,
        half_angle: f32,
    },
    Dot {
        size: f32,
        filled: bool,
    },
    /// "Origin indicator": an open circle of diameter `size` around the tip
    /// and a stroke from the tip back along the leader. "Origin indicator 2"
    /// (`inner`) adds a circle half that size, and its stroke starts at the
    /// outer circle.
    Origin {
        size: f32,
        inner: bool,
    },
    Box_ {
        size: f32,
        filled: bool,
    },
    Datum {
        size: f32,
        filled: bool,
    },
    Custom {
        size: f32,
        /// The ByLayer and ByBlock members, in the dimension line's colour.
        lines: Vec<[f32; 3]>,
        fill: Vec<[f32; 3]>,
        /// The members with an explicit colour, which they keep.
        parts: Vec<ArrowPart>,
    },
}

pub fn add_polyline(points: &mut Vec<[f32; 3]>, polyline: &[Vec3]) {
    if polyline.len() < 2 {
        return;
    }
    if !points.is_empty() {
        points.push([f32::NAN, f32::NAN, f32::NAN]);
    }
    points.extend(polyline.iter().map(|p| [p.x, p.y, p.z]));
}

/// Ends a line where a closed arrowhead begins: a line run that starts or
/// ends at an arrow's tip and goes back through the arrow's body is cut at
/// the arrow's base, so it does not show through the arrowhead (a selected
/// arrow's fill is see-through). A run shorter than the arrow is kept.
pub fn trim_lines_at_arrow_bases(points: &mut [[f32; 3]], bases: &[(Vec3, Vec3)]) {
    if bases.is_empty() || LINES_TO_TIP.with(|keep| keep.get()) {
        return;
    }
    let n = points.len();
    let mut i = 0;
    while i < n {
        if points[i][0].is_nan() {
            i += 1;
            continue;
        }
        let start = i;
        while i < n && !points[i][0].is_nan() {
            i += 1;
        }
        let end = i - 1;
        if end > start {
            trim_run_end(points, start, start + 1, bases);
            trim_run_end(points, end, end - 1, bases);
        }
    }
    // A curve (an angular dimension's arc) comes as chords, each its own run
    // or one run of many: follow it from the tip to where it leaves the arrow.
    // More than one can leave a tip (an arc split for its text, or run on
    // past arrows drawn outside); each cut moves its points off the tip.
    for &(tip, base) in bases {
        for _ in 0..4 {
            let Some((moved, cut)) = curved_cut(points, tip, base) else { break };
            for index in moved {
                points[index] = cut.to_array();
            }
        }
    }
}

/// The cut for a curve leaving an arrow's tip into the arrow's body: it is
/// followed span by span (chords that share their ends, in one run or
/// several) to where it first gets an arrow length along the arrow. Every
/// point under the arrow moves to that crossing, so the curve starts at the
/// base. The arrowhead's own outline edges (tip to a base corner) stay.
fn curved_cut(points: &[[f32; 3]], tip: Vec3, base: Vec3) -> Option<(Vec<usize>, Vec3)> {
    let body = base - tip;
    let len = body.length();
    if len <= 1e-9 {
        return None;
    }
    let dir = body / len;
    let eps = len * 1e-3;
    let at = |i: usize| Vec3::from(points[i]);
    let near = |p: Vec3, q: Vec3| (p - q).length() <= eps;
    let spans: Vec<(usize, usize)> = (1..points.len())
        .filter(|&i| !points[i - 1][0].is_nan() && !points[i][0].is_nan())
        .map(|i| (i - 1, i))
        .collect();
    // The span leaving the tip along the arrow, close to its axis: an
    // outline edge leaves it a sixth of its length off to one side.
    let (mut from, mut to, mut used) = spans.iter().enumerate().find_map(|(k, &(i, j))| {
        let (from, to) = if near(at(i), tip) {
            (i, j)
        } else if near(at(j), tip) {
            (j, i)
        } else {
            return None;
        };
        let run = at(to) - at(from);
        let along = run.dot(dir);
        let off = (run - dir * along).length();
        let ok = run.length() > eps && along >= 0.95 * run.length() && off <= 0.12 * along;
        ok.then_some((from, to, k))
    })?;
    let mut moved = Vec::new();
    let mut before = (at(from) - tip).dot(dir);
    for _ in 0..spans.len() {
        let along = (at(to) - tip).dot(dir);
        if along < before - len * 1e-6 {
            return None;
        }
        if along >= len {
            if moved.is_empty() {
                return None; // one straight span: `trim_run_end` decides it
            }
            let (p, q) = (at(from), at(to));
            let t = ((len - before) / (along - before)).clamp(0.0, 1.0);
            let cut = p + (q - p) * t;
            if (cut - base).length() > len * 0.35 {
                return None;
            }
            moved.push(from);
            return Some((moved, cut));
        }
        moved.push(from);
        moved.push(to);
        before = along;
        let end = at(to);
        let next = spans.iter().enumerate().find_map(|(k, &(i, j))| {
            if k == used {
                return None;
            }
            if near(at(i), end) && !moved.contains(&j) {
                Some((k, i, j))
            } else if near(at(j), end) && !moved.contains(&i) {
                Some((k, j, i))
            } else {
                None
            }
        });
        let Some((k, next_from, next_to)) = next else {
            // The curve ends under the arrow (a short arc cut for its text):
            // all of it is hidden there. A short straight line on the
            // arrow's axis is kept; an arc's chord leaves the tip at an angle.
            let first = at(moved[1]) - at(moved[0]);
            let off = (first - dir * first.dot(dir)).length();
            let curved = moved.len() >= 4 || off > 1e-3 * first.length();
            return curved.then_some((moved, base));
        };
        used = k;
        from = next_from;
        to = next_to;
    }
    None
}

thread_local! {
    static LINES_TO_TIP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with leader lines drawn all the way to their arrow tips, as the
/// object stores them: explode turns the drawn lines into entities, and an
/// exploded leader keeps its full length.
pub fn with_lines_to_tip<R>(f: impl FnOnce() -> R) -> R {
    let before = LINES_TO_TIP.with(|keep| keep.replace(true));
    let out = f();
    LINES_TO_TIP.with(|keep| keep.set(before));
    out
}

/// Whether lines are being kept to their arrow tips (see [`with_lines_to_tip`]).
pub fn keeps_lines_to_tip() -> bool {
    LINES_TO_TIP.with(|keep| keep.get())
}

fn trim_run_end(points: &mut [[f32; 3]], at: usize, next: usize, bases: &[(Vec3, Vec3)]) -> bool {
    let p = Vec3::from(points[at]);
    let q = Vec3::from(points[next]);
    for &(tip, base) in bases {
        let body = base - tip;
        let len = body.length();
        if len <= 1e-9 || (p - tip).length() > len * 1e-3 {
            continue;
        }
        let run = q - p;
        let run_len = run.length();
        if run_len <= len || run.dot(body) < 0.999 * run_len * len {
            continue;
        }
        // Cut where the run crosses the arrow's back edge: a curve's chord
        // is a little off the axis and would bend at the base's middle.
        let t = (len * len / run.dot(body)).clamp(0.0, 1.0);
        let cross = p + run * t;
        let cut = if (cross - base).length() <= len * 1e-3 { base } else { cross };
        points[at] = cut.to_array();
        return true;
    }
    false
}

pub fn add_segment(points: &mut Vec<[f32; 3]>, a: Vec3, b: Vec3) {
    if !points.is_empty() {
        points.push([f32::NAN, f32::NAN, f32::NAN]);
    }
    points.push([a.x, a.y, a.z]);
    points.push([b.x, b.y, b.z]);
}

pub fn append_arrow(g: &mut DimGeom, tip: Vec3, dir: Vec3, arrow: &ArrowKind) {
    let dir = normalized_or(dir, Vec3::X);
    let perp = Vec3::new(-dir.y, dir.x, 0.0);
    match arrow {
        ArrowKind::None => {}
        ArrowKind::Triangle {
            size,
            filled,
            size_mul,
        } => {
            let size = *size * *size_mul;
            let base = tip + dir * size;
            // ~1:6 length:half-width ratio (≈9.5° half-angle) matches
            // the standard closed-filled block.
            let half_w = size / 6.0;
            let left = base + perp * half_w;
            let right = base - perp * half_w;
            add_segment(&mut g.dim_lines, tip, left);
            add_segment(&mut g.dim_lines, left, right);
            add_segment(&mut g.dim_lines, right, tip);
            if *filled {
                push_tri(&mut g.arrow_fill, tip, left, right);
            }
            g.arrow_bases.push((tip, base));
        }
        ArrowKind::Tick { size, width } => {
            // 45° oblique tick crossing the dim line at the tip; `size` is
            // the half-length used by DIMTSZ.
            let off = (dir + perp).normalize_or_zero() * *size;
            add_segment(&mut g.dim_lines, tip - off, tip + off);
            if *width > 0.0 {
                // A wide polyline's band, square at both ends.
                let side = (perp - dir).normalize_or_zero() * (*width * 0.5);
                let (a, b) = (tip - off - side, tip - off + side);
                let (c, d) = (tip + off + side, tip + off - side);
                push_tri(&mut g.arrow_fill, a, b, c);
                push_tri(&mut g.arrow_fill, a, c, d);
            }
        }
        ArrowKind::Open { size, half_angle } => {
            let base = tip + dir * *size;
            let half_w = *size * half_angle.tan();
            let left = base + perp * half_w;
            let right = base - perp * half_w;
            add_segment(&mut g.dim_lines, tip, left);
            add_segment(&mut g.dim_lines, tip, right);
        }
        ArrowKind::Dot { size, filled } => {
            let r = *size * 0.5;
            const N: usize = 16;
            let mut ring: Vec<Vec3> = Vec::with_capacity(N + 1);
            for i in 0..=N {
                let a = i as f32 * std::f32::consts::TAU / N as f32;
                ring.push(tip + Vec3::new(a.cos() * r, a.sin() * r, 0.0));
            }
            add_polyline(&mut g.dim_lines, &ring);
            if *filled {
                for i in 0..N {
                    push_tri(&mut g.arrow_fill, tip, ring[i], ring[i + 1]);
                }
            }
        }
        ArrowKind::Origin { size, inner } => {
            // The "_Origin" / "_Origin2" blocks at unit size: an open circle
            // of radius 0.5 (plus 0.25 for "_Origin2") around the tip and a
            // stroke back along the leader to 1.0, starting at the centre
            // ("_Origin") or at the outer circle ("_Origin2").
            const N: usize = 16;
            let radii: &[f32] = if *inner { &[0.5, 0.25] } else { &[0.5] };
            for &k in radii {
                let r = *size * k;
                let ring: Vec<Vec3> = (0..=N)
                    .map(|i| {
                        let a = i as f32 * std::f32::consts::TAU / N as f32;
                        tip + Vec3::new(a.cos() * r, a.sin() * r, 0.0)
                    })
                    .collect();
                add_polyline(&mut g.dim_lines, &ring);
            }
            let start = if *inner { *size * 0.5 } else { 0.0 };
            add_segment(&mut g.dim_lines, tip + dir * start, tip + dir * *size);
        }
        ArrowKind::Box_ { size, filled } => {
            let half = *size * 0.5;
            let p1 = tip - dir * half - perp * half;
            let p2 = tip + dir * half - perp * half;
            let p3 = tip + dir * half + perp * half;
            let p4 = tip - dir * half + perp * half;
            add_segment(&mut g.dim_lines, p1, p2);
            add_segment(&mut g.dim_lines, p2, p3);
            add_segment(&mut g.dim_lines, p3, p4);
            add_segment(&mut g.dim_lines, p4, p1);
            if *filled {
                push_tri(&mut g.arrow_fill, p1, p2, p3);
                push_tri(&mut g.arrow_fill, p1, p3, p4);
            }
        }
        ArrowKind::Datum { size, filled } => {
            // Right-pointing triangle with the base perpendicular to the dim
            // line at the tip and the apex along +dir.
            let half = *size * 0.5;
            let base_a = tip + perp * half;
            let base_b = tip - perp * half;
            let apex = tip + dir * *size;
            add_segment(&mut g.dim_lines, base_a, apex);
            add_segment(&mut g.dim_lines, apex, base_b);
            add_segment(&mut g.dim_lines, base_b, base_a);
            if *filled {
                push_tri(&mut g.arrow_fill, base_a, apex, base_b);
            }
        }
        ArrowKind::Custom { size, lines, fill, parts } => {
            let place = |point: &[f32; 3]| {
                (tip - dir * (point[0] * *size) - perp * (point[1] * *size)
                    + Vec3::Z * (point[2] * *size))
                    .to_array()
            };
            // A break stays a break: every coordinate of it is NaN.
            let ends_open = |points: &[[f32; 3]]| points.last().is_some_and(|p| !p[0].is_nan());
            if !lines.is_empty() && ends_open(&g.dim_lines) {
                g.dim_lines.push([f32::NAN; 3]);
            }
            g.dim_lines.extend(lines.iter().map(place));
            g.arrow_fill.extend(fill.iter().map(place));
            g.arrow_parts.extend(parts.iter().map(|part| ArrowPart {
                color: part.color,
                lines: part.lines.iter().map(place).collect(),
                fill: part.fill.iter().map(place).collect(),
            }));
        }
    }
}

/// Splits an arrowhead's strokes into the ones that only frame its fill (or,
/// for a wide tick, run down the middle of it) and the others. The first draw
/// at no lineweight: a filled arrowhead keeps its size and its sharp tip
/// however heavy the line it ends. EXPLODE takes them together: it leaves out
/// the ones the fill covers itself.
pub fn split_fill_edges(
    lines: &[[f32; 3]],
    fill: &[[f32; 3]],
) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    if keeps_lines_to_tip() {
        return (Vec::new(), lines.to_vec());
    }
    let same = |a: Vec3, b: Vec3| (a - b).abs().max_element() <= 1e-5 * (1.0 + a.abs().max_element());
    let on_fill = |a: Vec3, b: Vec3| {
        fill.as_chunks::<3>().0.iter().any(|t| {
            let t = [t[0], t[1], t[2]].map(Vec3::from_array);
            let corner = |p: Vec3| t.iter().any(|q| same(*q, p));
            corner(a) && corner(b)
        })
    };
    let edge_middle = |p: Vec3| {
        fill.as_chunks::<3>().0.iter().any(|t| {
            let t = [t[0], t[1], t[2]].map(Vec3::from_array);
            (0..3).any(|i| same((t[i] + t[(i + 1) % 3]) * 0.5, p))
        })
    };
    let (mut edges, mut others) = (Vec::new(), Vec::new());
    for run in lines.split(|p| p[0].is_nan()).filter(|run| !run.is_empty()) {
        let framed = run.len() > 1
            && run.windows(2).all(|pair| {
                let (a, b) = (Vec3::from_array(pair[0]), Vec3::from_array(pair[1]));
                on_fill(a, b) || (edge_middle(a) && edge_middle(b))
            });
        let out = if framed { &mut edges } else { &mut others };
        if !out.is_empty() {
            out.push([f32::NAN; 3]);
        }
        out.extend_from_slice(run);
    }
    (edges, others)
}

pub fn push_tri(out: &mut Vec<[f32; 3]>, a: Vec3, b: Vec3, c: Vec3) {
    out.push([a.x, a.y, a.z]);
    out.push([b.x, b.y, b.z]);
    out.push([c.x, c.y, c.z]);
}

/// Returns the text position of a dimension in DXF world-space (f64, no offset applied).
/// Used when building a synthetic Text entity so tessellate() can apply world_offset itself.
/// When the saved `text_middle_point` is zero (no explicit point was written),
/// computes a fallback from the dim geometry and applies DIMTAD/DIMGAP.
pub fn normalized_or(v: Vec3, fallback: Vec3) -> Vec3 {
    if v.length_squared() <= 1e-12 {
        fallback
    } else {
        v.normalize()
    }
}

/// Canonical block-name → arrow-kind mapping shared by the renderer and the
/// dimstyle preview so both agree on what a named arrowhead looks like.
/// Unknown / empty names fall back to the standard filled triangle.
pub fn arrow_from_block_name(name: Option<&str>, dimasz: f32) -> ArrowKind {
    name.and_then(|name| builtin_arrow_from_block_name(name, dimasz))
        .unwrap_or(ArrowKind::Triangle {
            size: dimasz,
            filled: true,
            size_mul: 1.0,
        })
}

pub fn builtin_arrow_from_block_name(name: &str, dimasz: f32) -> Option<ArrowKind> {
    // Built-in arrow block names may carry a leading underscore. Normalize it
    // before matching the canonical names.
    let n = name.trim().trim_start_matches('_').to_ascii_uppercase();
    match n.as_str() {
        "" | "CLOSEDFILLED" => Some(ArrowKind::Triangle {
            size: dimasz,
            filled: true,
            size_mul: 1.0,
        }),
        "CLOSED" | "CLOSEDBLANK" => Some(ArrowKind::Triangle {
            size: dimasz,
            filled: false,
            size_mul: 1.0,
        }),
        // `_Small` is the reference's "Dot small blank": a circle half the
        // arrow size across.
        "SMALL" => Some(ArrowKind::Dot {
            size: dimasz * 0.5,
            filled: false,
        }),
        "OPEN" => Some(ArrowKind::Open {
            size: dimasz,
            half_angle: 9.5_f32.to_radians(),
        }),
        "OPEN30" => Some(ArrowKind::Open {
            size: dimasz,
            half_angle: 15.0_f32.to_radians(),
        }),
        "OPEN90" => Some(ArrowKind::Open {
            size: dimasz,
            half_angle: 45.0_f32.to_radians(),
        }),
        "DOT" => Some(ArrowKind::Dot {
            size: dimasz,
            filled: true,
        }),
        "DOTSMALL" => Some(ArrowKind::Dot {
            size: dimasz * 0.5,
            filled: true,
        }),
        "DOTBLANK" => Some(ArrowKind::Dot {
            size: dimasz,
            filled: false,
        }),
        "DOTSMALLBLANK" => Some(ArrowKind::Dot {
            size: dimasz * 0.5,
            filled: false,
        }),
        "ORIGIN" | "ORIGININDICATOR" => Some(ArrowKind::Origin {
            size: dimasz,
            inner: false,
        }),
        "ORIGIN2" | "ORIGININDICATOR2" => Some(ArrowKind::Origin {
            size: dimasz,
            inner: true,
        }),
        // `ArrowKind::Tick` draws the stroke `size` to either side of the tip
        // (total 2·size — its `size` is a half-length, matching DIMTSZ). The
        // block's stroke runs (-0.5,-0.5)→(0.5,0.5) scaled by DIMASZ, so its
        // half-length is DIMASZ/√2, not DIMASZ/2 — halving drew every
        // oblique stroke √2 short of the file's own. (#898)
        "OBLIQUE" => Some(ArrowKind::Tick {
            size: dimasz * std::f32::consts::FRAC_1_SQRT_2,
            width: 0.0,
        }),
        // `_ArchTick` is the same stroke as an LWPOLYLINE of constant width
        // 0.15 (`_Oblique` is a LINE), so it scales to 0.15·DIMASZ.
        "ARCHTICK" => Some(ArrowKind::Tick {
            size: dimasz * std::f32::consts::FRAC_1_SQRT_2,
            width: dimasz * 0.15,
        }),
        "BOXFILLED" => Some(ArrowKind::Box_ {
            size: dimasz,
            filled: true,
        }),
        "BOXBLANK" | "BOX" => Some(ArrowKind::Box_ {
            size: dimasz,
            filled: false,
        }),
        "DATUMFILLED" | "DATUMTRIANGLEFILLED" => Some(ArrowKind::Datum {
            size: dimasz,
            filled: true,
        }),
        "DATUMBLANK" | "DATUMTRIANGLE" => Some(ArrowKind::Datum {
            size: dimasz,
            filled: false,
        }),
        "NONE" => Some(ArrowKind::None),
        _ => None,
    }
}

impl DimGeom {
    pub fn new() -> Self {
        Self {
            ext2_start: None,
            ext_lines: Vec::new(),
            dim_lines: Vec::new(),
            arrow_lines: Vec::new(),
            arrow_fill: Vec::new(),
            arrow_parts: Vec::new(),
            arrow_bases: Vec::new(),
            origin: document::types::Vector3::ZERO,
        }
    }
}

impl Default for DimGeom {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod fill_edge_tests {
    use super::*;

    fn split(arrow: &ArrowKind) -> (usize, usize) {
        let mut g = DimGeom::new();
        append_arrow(&mut g, Vec3::new(700.0, 300.0, 0.0), Vec3::new(0.8, 0.6, 0.0), arrow);
        let (edges, others) = split_fill_edges(&g.dim_lines, &g.arrow_fill);
        (edges.len(), others.len())
    }

    #[test]
    fn only_the_frame_of_a_fill_is_split_off() {
        let triangle = |filled| ArrowKind::Triangle { size: 2.5, filled, size_mul: 1.0 };
        assert_eq!(split(&triangle(true)), (8, 0));
        assert_eq!(split(&triangle(false)), (0, 8));
        assert_eq!(split(&ArrowKind::Dot { size: 2.5, filled: true }).1, 0);
        assert_eq!(split(&ArrowKind::Box_ { size: 2.5, filled: true }).1, 0);
        assert_eq!(split(&ArrowKind::Tick { size: 2.5, width: 0.4 }), (2, 0));
        assert_eq!(split(&ArrowKind::Tick { size: 2.5, width: 0.0 }), (0, 2));
        assert_eq!(with_lines_to_tip(|| split(&triangle(true))), (0, 8));
    }
}

#[cfg(test)]
mod curved_trim_tests {
    use super::*;

    /// The leader ends at the base of its arrow; the arrowhead's three
    /// outline edges keep their full length (the hover highlight draws them).
    #[test]
    fn a_filled_arrows_own_edges_are_not_trimmed() {
        for size_mul in [1.0f32, 3.0] {
            let mut g = DimGeom::new();
            let tip = Vec3::new(10.0, 0.0, 0.0);
            let dir = Vec3::new(-1.0, 0.0, 0.0);
            add_segment(&mut g.dim_lines, tip, Vec3::new(-20.0, 0.0, 0.0));
            append_arrow(&mut g, tip, dir, &ArrowKind::Triangle { size: 1.0, filled: true, size_mul });
            let before = g.dim_lines.clone();
            trim_lines_at_arrow_bases(&mut g.dim_lines, &g.arrow_bases);
            // The leader is the first run: it now starts at the base.
            let (_, base) = g.arrow_bases[0];
            assert!((Vec3::from(g.dim_lines[0]) - base).length() < 1e-4, "leader starts at the base");
            // Every arrow edge is as it was.
            // (NaN separators: compare as printed.)
            assert_eq!(format!("{:?}", &g.dim_lines[3..]), format!("{:?}", &before[3..]), "arrow outline (size_mul {size_mul})");
        }
    }

    #[test]
    fn an_arc_of_short_chords_ends_at_its_arrows_base() {
        // A quarter arc of radius 10 in 64 chords, a closed arrow of
        // length 2 at each end pointing along the arc.
        let mut pts: Vec<[f32; 3]> = (0..=64)
            .map(|i| {
                let a = i as f32 / 64.0 * std::f32::consts::FRAC_PI_2;
                [10.0 * a.cos(), 10.0 * a.sin(), 0.0]
            })
            .collect();
        let tip0 = Vec3::new(10.0, 0.0, 0.0);
        let a0 = 2.0f32 / 10.0;
        let base0 = Vec3::new(10.0 * a0.cos(), 10.0 * a0.sin(), 0.0);
        let tip1 = Vec3::new(0.0, 10.0, 0.0);
        let base1 = Vec3::new(10.0 * a0.sin(), 10.0 * a0.cos(), 0.0);
        trim_lines_at_arrow_bases(&mut pts, &[(tip0, base0), (tip1, base1)]);
        let (len0, len1) = ((base0 - tip0).length(), (base1 - tip1).length());
        for p in &pts {
            let p = Vec3::from(*p);
            assert!((p - tip0).length() >= len0 - 1e-3, "no arc inside the first arrow: {p:?}");
            assert!((p - tip1).length() >= len1 - 1e-3, "no arc inside the last arrow: {p:?}");
        }
        assert!((Vec3::from(pts[0]) - base0).length() < 0.05, "starts at the base");
        assert!((Vec3::from(pts[64]) - base1).length() < 0.05, "ends at the base");
    }
}
