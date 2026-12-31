//! The texts a wire draws, as FIND and the text search read them.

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

/// The character that `rest`, the text after a `\U`, names in hex digits
/// (after an optional `+`), and how many bytes of `rest` that took.
fn unicode_escape(rest: &str) -> (Option<char>, usize) {
    let after_plus = rest.strip_prefix('+').unwrap_or(rest);
    let digits = after_plus.bytes().take_while(u8::is_ascii_hexdigit).count();
    let ch = (4..=6)
        .contains(&digits)
        .then(|| u32::from_str_radix(&after_plus[..digits], 16).ok().and_then(char::from_u32))
        .flatten();
    (ch, rest.len() - after_plus.len() + if ch.is_some() { digits } else { 0 })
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
                    let (ch, read) = unicode_escape(&raw[i + 2..]);
                    out.extend(ch);
                    i += 2 + read;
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
