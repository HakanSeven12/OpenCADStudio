//! Proxy entity graphics — the cached vector preview an application stores
//! alongside a custom entity so viewers without its object enabler can still
//! draw something (e.g. an architecture door/wall, or an ACAD_TABLE, arrives
//! as an `Unknown` entity we cannot interpret, but it ships this preview).
//!
//! Blob grammar (all little-endian):
//! ```text
//! u32 total_size        (== blob length)
//! u32 record_count
//! record_count × {
//!     u32 record_size   (bytes, including this 8-byte header)
//!     u32 record_type
//!     u8[record_size-8] data
//! }
//! ```
//! Strings are NUL-terminated (8-bit or UTF-16LE) and padded to 4 bytes.
//!
//! Records decoded here:
//! * geometry — 2 circle (centre, radius, normal); 3 circle through 3 points;
//!   4 arc (centre, radius, normal, start vector, sweep, arc type); 5 arc
//!   through 3 points (+ arc type); 6 poly-line / 7 poly-gon (`u32 n`,
//!   `[f64;3]×n`); 9 shell (`u32 n` verts, then `u32` face-list length and
//!   `[i32 count, u32 idx…]` faces, a negative count marking a hole, then
//!   `u32` edge flags; flag 0x40 alone is a `u32` visibility per edge, 0
//!   hidden, in face-list order); 32 a
//!   poly-line followed by its normal; 33 an embedded LWPOLYLINE (`u32` byte
//!   count, then the entity's bit-coded body: flags, width, elevation,
//!   thickness, normal, points, bulges, vertex ids, widths).
//! * text — 10 / 36: position, normal, direction, height, width factor,
//!   oblique, then an 8-bit (10) or UTF-16 (36) string; 11 / 38: position,
//!   normal, direction, string, two longs, height, width factor, oblique,
//!   tracking, five style flags, (38 only: four font longs and a typeface),
//!   then the font file name.
//! * traits — 14 colour (ACI: 0 ByBlock, 256 ByLayer); 16 layer (index into
//!   the layer table); 18 linetype (index into the linetype table, 32767
//!   ByLayer, 32766 ByBlock); 20 fill (1 always, 2 never); 22 colour (encoded:
//!   0xC2 true colour / 0xC3 ACI / 0xC0 ByLayer / 0xC1 ByBlock); 23
//!   lineweight (0.01 mm); 29 push a 4×4 model transform (composed onto the
//!   current one); 31 pop it.

use glam::{DMat4, DVec3};
use std::sync::Arc;

/// The colour a preview primitive draws in, from its colour traits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProxyColor {
    /// The colour of the primitive's layer (see [`ProxyStyle::layer`]).
    ByLayer,
    /// The proxy entity's own colour.
    ByBlock,
    /// A specific colour index (1..=255).
    Aci(u8),
    /// A specific true colour.
    Rgb(u8, u8, u8),
}

/// The sub-entity traits in force when a primitive was emitted. Until a
/// trait record says otherwise they are the proxy entity's own (ByBlock).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProxyStyle {
    pub color: ProxyColor,
    /// Index into the layer table; `None` = the proxy entity's own layer.
    pub layer: Option<u32>,
    /// Index into the linetype table (ByLayer / ByBlock entries excluded);
    /// [`LT_BYLAYER`] / [`LT_BYBLOCK`] inherit.
    pub linetype: u32,
    /// Lineweight, 0.01 mm units; negative = inherit the entity's.
    pub lineweight: i16,
}

pub const LT_BYLAYER: u32 = 32767;
pub const LT_BYBLOCK: u32 = 32766;

impl Default for ProxyStyle {
    fn default() -> Self {
        Self {
            color: ProxyColor::ByBlock,
            layer: None,
            linetype: LT_BYBLOCK,
            lineweight: -1,
        }
    }
}

/// A poly-line lifted from a proxy-graphics blob, in world coordinates. Arcs,
/// circles, closed poly-gons and shell faces are pre-flattened into points.
///
/// The points are `Arc`-shared: a civil surface's edge set (megabytes, cached
/// by the record it decoded from) moves from the cache to the wire pipeline
/// as a refcount bump instead of a full copy, and the wire grouping reads it
/// in place. Most polylines have the buffer to themselves.
pub struct ProxyPolyline {
    pub points: Arc<Vec<[f64; 3]>>,
    pub style: ProxyStyle,
}

/// A marker drawn at a size of its own: [`MARKER`] around `at`,
/// scaled to `size`.
pub struct ProxyMarker {
    pub at: [f64; 3],
    pub size: MarkerSize,
    pub style: ProxyStyle,
}

/// How big a marker draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MarkerSize {
    /// Across, in percent of the viewport's height, whatever the zoom.
    Screen(f32),
    /// Across, in drawing units.
    World(f64),
}

/// The marker's line, one unit across, centred on the origin: a square
/// with its diagonals, in one stroke.
pub const MARKER: [[f64; 2]; 8] = [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5], [-0.5, -0.5], [0.5, 0.5], [0.5, -0.5], [-0.5, 0.5]];

/// A filled area (fill trait on), as world-space triangles (3 points each).
pub struct ProxyFill {
    pub tris: Vec<[f64; 3]>,
    pub style: ProxyStyle,
}

/// A single-line text label from a proxy-graphics blob, in world coordinates.
pub struct ProxyText {
    pub position: [f64; 3],
    pub height: f64,
    pub rotation: f64,
    pub width_factor: f64,
    pub oblique: f64,
    pub text: String,
    /// The font file the record names; may be empty.
    pub font: String,
    /// The TrueType face the record names, if it names one.
    pub typeface: Option<ProxyTypeface>,
    pub style: ProxyStyle,
    /// Where `position` sits on the text, as fractions of its width and
    /// height: `[0, 0]` is the baseline start, `[1, 0.5]` middle right.
    pub align: [f64; 2],
}

/// The TrueType face of a [`ProxyText`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyTypeface {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
}

impl ProxyText {
    /// The font the label draws with: the one a text style of `document`
    /// naming the same typeface and font file draws with.
    pub fn font_name(&self, document: &document::Document) -> String {
        use crate::entities::text_support::{
            resolve_text_style_record, TTF_FLAG_BOLD, TTF_FLAG_ITALIC,
        };
        let mut style = document::tables::TextStyle::new("Standard");
        style.font_file = self.font.clone();
        if let Some(face) = &self.typeface {
            style.true_type_font = face.family.clone();
            for (on, flag) in [(face.bold, TTF_FLAG_BOLD), (face.italic, TTF_FLAG_ITALIC)] {
                if on {
                    style.true_type_font_flags |= flag;
                }
            }
        }
        resolve_text_style_record(&style, document).font_name
    }
}

/// Everything a preview decodes to.
#[derive(Default)]
pub struct Decoded {
    pub polylines: Vec<ProxyPolyline>,
    pub fills: Vec<ProxyFill>,
    pub texts: Vec<ProxyText>,
    pub markers: Vec<ProxyMarker>,
}

impl Decoded {
    pub fn is_empty(&self) -> bool {
        self.polylines.is_empty() && self.fills.is_empty() && self.texts.is_empty() && self.markers.is_empty()
    }
}

const REC_CIRCLE: u32 = 2;
const REC_CIRCLE_3P: u32 = 3;
const REC_ARC: u32 = 4;
const REC_ARC_3P: u32 = 5;
const REC_POLYLINE: u32 = 6;
const REC_POLYGON: u32 = 7;
const REC_SHELL: u32 = 9;
const REC_TEXT: u32 = 10;
const REC_TEXT2: u32 = 11;
const REC_COLOR: u32 = 14;
const REC_LAYER: u32 = 16;
const REC_LINETYPE: u32 = 18;
const REC_FILL: u32 = 20;
const REC_COLOR_ENC: u32 = 22;
const REC_LINEWEIGHT: u32 = 23;
const REC_PUSH_MATRIX: u32 = 29;
const REC_PUSH_MATRIX2: u32 = 30;
const REC_POP_MATRIX: u32 = 31;
const REC_POLYLINE_N: u32 = 32;
const REC_LWPOLYLINE: u32 = 33;
const REC_TEXT_UNICODE: u32 = 36;
const REC_TEXT2_UNICODE: u32 = 38;

/// Fill trait value meaning "fill closed primitives".
const FILL_ALWAYS: u32 = 1;
/// Shell edge-data flag: one `u32` visibility per edge.
const EDGE_VISIBILITIES: u32 = 0x40;

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn f64_at(b: &[u8], o: usize) -> Option<f64> {
    let v = b
        .get(o..o + 8)
        .map(|s| f64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))?;
    (v.is_finite() && v.abs() < 1e12).then_some(v)
}

fn pt3_at(b: &[u8], o: usize) -> Option<DVec3> {
    Some(DVec3::new(
        f64_at(b, o)?,
        f64_at(b, o + 8)?,
        f64_at(b, o + 16)?,
    ))
}

fn align4(o: usize) -> usize {
    (o + 3) & !3
}

/// A NUL-terminated, 4-byte-padded string at `data[o..]`; returns it and the
/// offset after the padding.
fn padded_string(data: &[u8], o: usize, unicode: bool) -> Option<(String, usize)> {
    let raw = data.get(o..)?;
    if unicode {
        let units: Vec<u16> = raw
            .as_chunks::<2>().0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&u| u != 0)
            .collect();
        let end = o + units.len() * 2 + 2;
        Some((String::from_utf16_lossy(&units), align4(end)))
    } else {
        let n = raw.iter().position(|&b| b == 0)?;
        Some((
            String::from_utf8_lossy(&raw[..n]).into_owned(),
            align4(o + n + 1),
        ))
    }
}

fn color_from_aci(v: u32) -> ProxyColor {
    match v {
        0 => ProxyColor::ByBlock,
        1..=255 => ProxyColor::Aci(v as u8),
        _ => ProxyColor::ByLayer,
    }
}

fn color_from_encoded(v: u32) -> ProxyColor {
    match v >> 24 {
        0xC2 => ProxyColor::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8),
        0xC1 => ProxyColor::ByBlock,
        0xC3 => color_from_aci(v & 0xFF),
        _ => ProxyColor::ByLayer,
    }
}

/// Decoder state: the traits and model transform in force.
struct State {
    out: Decoded,
    style: ProxyStyle,
    fill: bool,
    xform: DMat4,
    stack: Vec<DMat4>,
}

impl State {
    /// Transform a local run to world and emit it as one poly-line; a closed
    /// run under the fill trait is emitted as a filled area too.
    fn push(&mut self, local: Vec<DVec3>, closed: bool) {
        if local.len() < 2 {
            return;
        }
        let mut pts = self.world(&local);
        if closed {
            self.push_fill(&pts);
        }
        if closed {
            pts.push(pts[0]);
        }
        self.out.polylines.push(ProxyPolyline {
            points: Arc::new(pts),
            style: self.style,
        });
    }

    fn world(&self, local: &[DVec3]) -> Vec<[f64; 3]> {
        local
            .iter()
            .map(|&p| self.xform.transform_point3(p).to_array())
            .collect()
    }

    /// A closed run under the fill trait as a filled area.
    fn push_fill(&mut self, pts: &[[f64; 3]]) {
        if self.fill && pts.len() >= 3 {
            let tris = crate::entities::mesh::triangulate_planar(pts);
            if !tris.is_empty() {
                self.out.fills.push(ProxyFill {
                    tris,
                    style: self.style,
                });
            }
        }
    }

    /// A shell face: filled under the fill trait, outlined by its visible
    /// edges only (edge `k` runs from vertex `k` to the next).
    fn push_face(&mut self, local: Vec<DVec3>, visible: Option<Vec<bool>>) {
        let Some(visible) = visible.filter(|v| v.iter().any(|shown| !shown)) else {
            return self.push(local, true);
        };
        let pts = self.world(&local);
        self.push_fill(&pts);
        for (k, _) in visible.iter().enumerate().filter(|(_, shown)| **shown) {
            self.out.polylines.push(ProxyPolyline {
                points: Arc::new(vec![pts[k], pts[(k + 1) % pts.len()]]),
                style: self.style,
            });
        }
    }

    fn push_text(&mut self, mut t: ProxyText, dir: DVec3) {
        let dir = if dir.length_squared() > 0.0 {
            dir.normalize()
        } else {
            DVec3::X
        };
        let world_dir = self.xform.transform_vector3(dir);
        t.position = self
            .xform
            .transform_point3(DVec3::from(t.position))
            .to_array();
        t.height *= world_dir.length();
        t.rotation = world_dir.y.atan2(world_dir.x);
        t.style = self.style;
        if !t.text.trim().is_empty() && t.height.is_finite() && t.height > 0.0 {
            self.out.texts.push(t);
        }
    }
}

/// Decode every geometry / text record in a proxy-graphics `blob` into
/// world-space primitives. Returns an empty result when the blob is absent,
/// malformed, or carries nothing this decoder models — never invented shapes.
pub fn decode(blob: &[u8]) -> Decoded {
    let mut st = State {
        out: Decoded::default(),
        style: ProxyStyle::default(),
        fill: false,
        xform: DMat4::IDENTITY,
        stack: Vec::new(),
    };
    let total = match u32_at(blob, 0) {
        Some(t) => t as usize,
        None => return st.out,
    };
    if total > blob.len() || total < 8 {
        return st.out;
    }
    let count = u32_at(blob, 4).unwrap_or(0);
    if count > 1_000_000 {
        return st.out;
    }

    let mut pos = 8usize;
    for _ in 0..count {
        let (Some(rsize), Some(rtype)) = (u32_at(blob, pos), u32_at(blob, pos + 4)) else {
            break;
        };
        let rsize = rsize as usize;
        if rsize < 8 || pos + rsize > total {
            break;
        }
        let d = &blob[pos + 8..pos + rsize];
        let word = u32_at(d, 0);
        match rtype {
            REC_COLOR => {
                if let Some(c) = word {
                    st.style.color = color_from_aci(c);
                }
            }
            REC_COLOR_ENC => {
                if let Some(c) = word {
                    st.style.color = color_from_encoded(c);
                }
            }
            REC_LAYER => st.style.layer = word.or(st.style.layer),
            REC_LINETYPE => st.style.linetype = word.unwrap_or(st.style.linetype),
            REC_FILL => st.fill = word == Some(FILL_ALWAYS),
            REC_LINEWEIGHT => {
                if let Some(w) = word {
                    st.style.lineweight = w as i32 as i16;
                }
            }
            REC_PUSH_MATRIX => {
                // 4×4 row-major, composed onto the current model transform.
                let vals: Option<Vec<f64>> = (0..16).map(|k| f64_at(d, 8 * k)).collect();
                let m = vals.map_or(DMat4::IDENTITY, |v| {
                    let a: [f64; 16] = v.try_into().unwrap_or([0.0; 16]);
                    DMat4::from_cols_array(&a).transpose()
                });
                st.stack.push(st.xform);
                st.xform *= m;
            }
            // ponytail: the second push form's payload is undocumented and
            // unseen in samples; keep the stack balanced for its pop.
            REC_PUSH_MATRIX2 => st.stack.push(st.xform),
            REC_POP_MATRIX => st.xform = st.stack.pop().unwrap_or(DMat4::IDENTITY),
            REC_POLYLINE | REC_POLYGON | REC_POLYLINE_N => {
                if let Some(pts) = decode_points(d) {
                    st.push(pts, rtype == REC_POLYGON);
                }
            }
            REC_SHELL => {
                for (face, visible) in decode_shell(d) {
                    st.push_face(face, visible);
                }
            }
            REC_CIRCLE => {
                if let (Some(c), Some(r), Some(n)) = (pt3_at(d, 0), f64_at(d, 24), pt3_at(d, 32)) {
                    if let Some(pts) = arc_points(c, r, n, None, std::f64::consts::TAU) {
                        st.push(pts, true);
                    }
                }
            }
            REC_CIRCLE_3P => {
                if let Some((c, r, n, _, _)) = three_point_circle(d) {
                    if let Some(pts) = arc_points(c, r, n, None, std::f64::consts::TAU) {
                        st.push(pts, true);
                    }
                }
            }
            REC_ARC | REC_ARC_3P => {
                let arc = if rtype == REC_ARC {
                    (|| {
                        let (c, r, n) = (pt3_at(d, 0)?, f64_at(d, 24)?, pt3_at(d, 32)?);
                        Some((c, r, n, pt3_at(d, 56)?, f64_at(d, 80)?, u32_at(d, 88)))
                    })()
                } else {
                    three_point_circle(d).map(|(c, r, n, s, w)| (c, r, n, s, w, u32_at(d, 72)))
                };
                if let Some((c, r, n, start, sweep, kind)) = arc {
                    if let Some(mut pts) = arc_points(c, r, n, Some(start), sweep) {
                        // Arc type: 0 open arc, 1 sector (pie), 2 chord.
                        let closed = matches!(kind, Some(1) | Some(2));
                        if kind == Some(1) {
                            pts.push(c);
                        }
                        st.push(pts, closed);
                    }
                }
            }
            REC_LWPOLYLINE => {
                if let Some((pts, closed)) = decode_lwpolyline(d) {
                    st.push(pts, closed);
                }
            }
            REC_TEXT | REC_TEXT_UNICODE => {
                if let Some((t, dir)) = decode_text(d, rtype == REC_TEXT_UNICODE) {
                    st.push_text(t, dir);
                }
            }
            REC_TEXT2 | REC_TEXT2_UNICODE => {
                if let Some((t, dir)) = decode_text2(d, rtype == REC_TEXT2_UNICODE) {
                    st.push_text(t, dir);
                }
            }
            // Any other record is an unmodelled trait; `rsize` skips it.
            _ => {}
        }
        pos += rsize;
    }
    st.out
}

/// The blob [`decode`] reads `dec` back from, for viewers that draw an object
/// from its preview. Texts start at their position (their `align` is not
/// written) and a marker of screen size, which no record can say, is left
/// out. `None` when it is more than a preview may hold.
pub fn encode(dec: &Decoded) -> Option<Vec<u8>> {
    use document::entities::{CheckedProxyGraphicRecord, CheckedProxyGraphics, ProxyGraphicCommand as C, ProxyStyledUnicodeText};
    use document::types::Vector3;
    let point = |p: &[f64; 3]| Vector3::new(p[0], p[1], p[2]);
    // Nothing takes a layer trait back: what is on the object's own layer
    // comes before what names another.
    let mut own: Vec<(ProxyStyle, C)> = Vec::new();
    let mut other: Vec<(ProxyStyle, C)> = Vec::new();
    let mut put = |style: ProxyStyle, c: C| if style.layer.is_none() { own.push((style, c)) } else { other.push((style, c)) };
    for fill in &dec.fills {
        let n = u32::try_from(fill.tris.len() / 3 * 3).ok()?;
        let faces = (0..n as i32).step_by(3).flat_map(|k| [3, k, k + 1, k + 2]).collect();
        // Every edge hidden; no trait of a face or a vertex.
        let mut traits = EDGE_VISIBILITIES.to_le_bytes().to_vec();
        traits.resize(4 + n as usize * 4 + 8, 0);
        put(fill.style, C::Shell { vertices: fill.tris[..n as usize].iter().map(point).collect(), face_list: faces, traits });
    }
    for line in dec.polylines.iter().filter(|l| l.points.len() > 1) {
        put(line.style, C::Polyline(line.points.iter().map(point).collect()));
    }
    for m in &dec.markers {
        if let MarkerSize::World(size) = m.size {
            put(m.style, C::Polyline(MARKER.iter().map(|[x, y]| Vector3::new(m.at[0] + x * size, m.at[1] + y * size, m.at[2])).collect()));
        }
    }
    for t in &dec.texts {
        put(
            t.style,
            C::StyledUnicodeText(Box::new(ProxyStyledUnicodeText {
                position: point(&t.position),
                normal: Vector3::new(0.0, 0.0, 1.0),
                direction: Vector3::new(t.rotation.cos(), t.rotation.sin(), 0.0),
                text: t.text.clone(),
                declared_length: -1,
                processing_mode: 0,
                height: t.height,
                width_factor: if t.width_factor > 0.0 { t.width_factor } else { 1.0 },
                oblique_angle: t.oblique,
                tracking: 1.0,
                text_flags: [false; 5],
                bold: t.typeface.as_ref().is_some_and(|f| f.bold),
                italic: t.typeface.as_ref().is_some_and(|f| f.italic),
                charset: 0,
                pitch_family: 0,
                family: t.typeface.as_ref().map(|f| f.family.clone()).unwrap_or_default(),
                font_file: t.font.clone(),
                big_font_file: String::new(),
            })),
        );
    }
    let mut records = vec![C::Fill(true)];
    let mut now = ProxyStyle::default();
    for (style, c) in own.into_iter().chain(other) {
        if style.color != now.color {
            records.push(match style.color {
                ProxyColor::ByBlock => C::ColorIndex(0),
                ProxyColor::ByLayer => C::ColorIndex(256),
                ProxyColor::Aci(v) => C::ColorIndex(v.into()),
                ProxyColor::Rgb(r, g, b) => C::EncodedColor(u32::from_be_bytes([0xC2, r, g, b])),
            });
        }
        if let Some(layer) = style.layer.filter(|_| style.layer != now.layer) {
            records.push(C::LayerIndex(layer));
        }
        if style.linetype != now.linetype {
            records.push(C::LineTypeIndex(style.linetype));
        }
        if style.lineweight != now.lineweight {
            records.push(C::LineWeight(style.lineweight.into()));
        }
        now = style;
        records.push(c);
    }
    CheckedProxyGraphics { records: records.into_iter().map(CheckedProxyGraphicRecord::Command).collect() }.encode_checked().ok()
}

/// Read `[u32 n, [f64;3]×n]`.
fn decode_points(d: &[u8]) -> Option<Vec<DVec3>> {
    let n = u32_at(d, 0)? as usize;
    if n < 2 || 4 + n * 24 > d.len() {
        return None;
    }
    (0..n).map(|i| pt3_at(d, 4 + i * 24)).collect()
}

/// Read a shell record and return each face (holes included) as a vertex run,
/// with its edges' visibility when the record carries it.
fn decode_shell(d: &[u8]) -> Vec<(Vec<DVec3>, Option<Vec<bool>>)> {
    let mut faces = Vec::new();
    let Some(n) = u32_at(d, 0).map(|n| n as usize) else {
        return faces;
    };
    if n < 2 || 4 + n * 24 + 4 > d.len() {
        return faces;
    }
    let Some(verts) = (0..n)
        .map(|i| pt3_at(d, 4 + i * 24))
        .collect::<Option<Vec<_>>>()
    else {
        return faces;
    };
    let mut fp = 4 + n * 24;
    let entries = u32_at(d, fp).unwrap_or(0) as usize;
    fp += 4;
    let mut read = 0;
    let mut runs = Vec::new();
    while read < entries {
        // A negative count marks a hole loop; it is drawn all the same.
        let Some(fc) = u32_at(d, fp).map(|c| (c as i32).unsigned_abs() as usize) else {
            break;
        };
        if fc > n || fp + 4 + fc * 4 > d.len() {
            break;
        }
        let face: Option<Vec<DVec3>> = (0..fc)
            .map(|k| u32_at(d, fp + 4 + k * 4).and_then(|i| verts.get(i as usize).copied()))
            .collect();
        match face {
            Some(face) => runs.push(face),
            None => break,
        }
        read += 1 + fc;
        fp += 4 + fc * 4;
    }
    // Edge data follows a complete face list. Only a visibility array on its
    // own is read: the other edge arrays' sizes are not modelled.
    let edges: usize = runs.iter().map(Vec::len).sum();
    let visible: Option<Vec<bool>> = (read == entries
        && u32_at(d, fp) == Some(EDGE_VISIBILITIES))
    .then(|| (0..edges).map(|k| u32_at(d, fp + 4 + k * 4).map(|v| v != 0)).collect())
    .flatten();
    let mut next = 0;
    for face in runs {
        let shown = visible.as_ref().map(|v| v[next..next + face.len()].to_vec());
        next += face.len();
        faces.push((face, shown));
    }
    faces
}

/// Centre, radius, normal, start vector and sweep of the circle through the
/// three points at `d` (sweep runs from the first point through the second
/// to the third).
fn three_point_circle(d: &[u8]) -> Option<(DVec3, f64, DVec3, DVec3, f64)> {
    let (p1, p2, p3) = (pt3_at(d, 0)?, pt3_at(d, 24)?, pt3_at(d, 48)?);
    let (a, b) = (p1 - p3, p2 - p3);
    let axb = a.cross(b);
    if axb.length_squared() < 1e-24 {
        return None;
    }
    let c = p3
        + (b * a.length_squared() - a * b.length_squared()).cross(axb)
            / (2.0 * axb.length_squared());
    let n = (p2 - p1).cross(p3 - p2).normalize();
    let u = (p1 - c).normalize();
    let w = p3 - c;
    let mut sweep = w.dot(n.cross(u)).atan2(w.dot(u));
    if sweep <= 0.0 {
        sweep += std::f64::consts::TAU;
    }
    Some((c, (p1 - c).length(), n, p1 - c, sweep))
}

/// Flatten an arc in the plane of `normal` (counter-clockwise about it) into
/// points; `start` is the direction of the first point (any in-plane
/// direction for a full circle).
fn arc_points(
    center: DVec3,
    radius: f64,
    normal: DVec3,
    start: Option<DVec3>,
    sweep: f64,
) -> Option<Vec<DVec3>> {
    if radius <= 0.0 || radius > 1e9 || !sweep.is_finite() || normal.length_squared() == 0.0 {
        return None;
    }
    let n = normal.normalize();
    let u = start
        .map(|s| s - n * s.dot(n))
        .filter(|s| s.length_squared() > 0.0)
        .unwrap_or_else(|| n.any_orthonormal_vector())
        .normalize();
    let v = n.cross(u);
    let closed = sweep.abs() >= std::f64::consts::TAU - 1e-9;
    // Steps short enough that a chord strays at most a thousandth of a unit
    // from the arc, between 64 and 512 steps a turn: a large-radius arc in a
    // display cache (an alignment curve) otherwise shows its chords.
    let tau = std::f64::consts::TAU;
    let step = (2.0 * (1.0 - (1e-3 / radius).min(1.0)).acos()).clamp(tau / 512.0, tau / 64.0);
    let segs = ((sweep.abs() / step).ceil() as usize).clamp(2, 512);
    // A full circle is closed by the caller; don't repeat its first point.
    let last = if closed { segs - 1 } else { segs };
    Some(
        (0..=last)
            .map(|i| {
                let a = sweep * (i as f64 / segs as f64);
                center + (u * a.cos() + v * a.sin()) * radius
            })
            .collect(),
    )
}

/// Decode an embedded LWPOLYLINE body into its (local) vertex run, arc
/// segments flattened, and whether it is closed. Widths are not drawn.
fn decode_lwpolyline(d: &[u8]) -> Option<(Vec<DVec3>, bool)> {
    use document::io::dwg::dwg_stream_readers::bit_reader::DwgBitReader;
    use document::io::dwg::dwg_version::DwgVersion;
    let body = d.get(4..)?.to_vec();
    let max_items = body.len() * 4;
    let mut r = DwgBitReader::new(body, DwgVersion::AC24, document::types::DxfVersion::AC1032);
    let flags = r.read_bit_short() as u16;
    if flags & 4 != 0 {
        r.read_bit_double(); // constant width
    }
    let elevation = if flags & 8 != 0 {
        r.read_bit_double()
    } else {
        0.0
    };
    if flags & 2 != 0 {
        r.read_bit_double(); // thickness
    }
    let normal = if flags & 1 != 0 {
        let n = r.read_3bit_double();
        DVec3::new(n.x, n.y, n.z)
    } else {
        DVec3::Z
    };
    let count = |v: i32| (0..=max_items as i32).contains(&v).then_some(v as usize);
    let n_points = count(r.read_bit_long())?;
    let n_bulges = if flags & 16 != 0 {
        count(r.read_bit_long())?
    } else {
        0
    };
    let n_ids = if flags & 1024 != 0 {
        count(r.read_bit_long())?
    } else {
        0
    };
    if flags & 32 != 0 {
        count(r.read_bit_long())?; // widths follow the ids; unused
    }
    if n_points < 2 {
        return None;
    }
    let mut pts = vec![[r.read_raw_double(), r.read_raw_double()]];
    for i in 1..n_points {
        let [px, py] = pts[i - 1];
        pts.push([
            r.read_bit_double_with_default(px),
            r.read_bit_double_with_default(py),
        ]);
    }
    let bulges: Vec<f64> = (0..n_bulges).map(|_| r.read_bit_double()).collect();
    for _ in 0..n_ids {
        r.read_bit_long();
    }
    if r.check_error().is_err() || pts.iter().flatten().any(|v| !v.is_finite()) {
        return None;
    }
    let closed = flags & 512 != 0;
    let mut run: Vec<[f64; 2]> = Vec::with_capacity(n_points);
    for (i, &p) in pts.iter().enumerate() {
        run.push(p);
        let Some(&next) = pts.get(i + 1).or(closed.then_some(&pts[0])) else {
            break;
        };
        let bulge = bulges.get(i).copied().unwrap_or(0.0);
        if let Some(arc) = crate::entities::common::BulgeArc::from_bulge(p, next, bulge) {
            let samples = arc.tessellate_angle(std::f64::consts::PI / 32.0);
            run.extend_from_slice(&samples[1..samples.len() - 1]);
        }
    }
    let n = normal.normalize_or(DVec3::Z);
    let ((ax, ay, az), (bx, by, bz)) = crate::entities::transform::ocs_axes((n.x, n.y, n.z));
    let (ox, oy) = (DVec3::new(ax, ay, az), DVec3::new(bx, by, bz));
    let local = run
        .into_iter()
        .map(|[x, y]| ox * x + oy * y + n * elevation)
        .collect();
    Some((local, closed))
}

/// Decode a 10 / 36 text record: position, normal, direction, height, width
/// factor, oblique, then the padded string. Returns the label (local space)
/// and its direction.
fn decode_text(d: &[u8], unicode: bool) -> Option<(ProxyText, DVec3)> {
    let position = pt3_at(d, 0)?;
    let dir = pt3_at(d, 48)?;
    let (height, width_factor, oblique) = (f64_at(d, 72)?, f64_at(d, 80)?, f64_at(d, 88)?);
    let (text, _) = padded_string(d, 96, unicode)?;
    Some((
        ProxyText {
            position: position.to_array(),
            height,
            rotation: 0.0,
            width_factor,
            oblique,
            text,
            font: String::new(),
            typeface: None,
            style: ProxyStyle::default(),
            align: [0.0, 0.0],
        },
        dir,
    ))
}

/// Decode an 11 / 38 styled text record (see the module docs for the layout).
fn decode_text2(d: &[u8], unicode: bool) -> Option<(ProxyText, DVec3)> {
    let position = pt3_at(d, 0)?;
    let dir = pt3_at(d, 48)?;
    let (text, mut o) = padded_string(d, 72, unicode)?;
    o += 8; // string length, raw flag
    let (height, width_factor, oblique) = (f64_at(d, o)?, f64_at(d, o + 8)?, f64_at(d, o + 16)?);
    o += 32 + 20; // tracking, then backwards/upside-down/vertical/underline/overline
    let mut typeface = None;
    if unicode {
        let flag = |at: usize| u32_at(d, at).is_some_and(|v| v != 0);
        let (bold, italic) = (flag(o), flag(o + 4));
        o += 16; // bold, italic, charset, pitch
        if let Some((family, next)) = padded_string(d, o, true) {
            o = next;
            typeface = (!family.trim().is_empty()).then_some(ProxyTypeface {
                family,
                bold,
                italic,
            });
        }
    }
    let font = padded_string(d, o, unicode)
        .map(|(f, _)| f)
        .unwrap_or_default();
    Some((
        ProxyText {
            position: position.to_array(),
            height,
            rotation: 0.0,
            width_factor,
            oblique,
            text,
            font,
            typeface,
            style: ProxyStyle::default(),
            align: [0.0, 0.0],
        },
        dir,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real 140-byte preview of an Autodesk Raster Design embedded raster
    /// image: a single type-6 poly-line, its frame closed back to the origin.
    #[test]
    fn decodes_the_raster_design_image_frame() {
        let hex = "8C00000001000000840000000600000005000000\
                   000000000000000000000000000000000000000000000000\
                   DEF97E6A1C422E3D3DDF4F8D976E8B400000000000000000\
                   6BBC749398A092403DDF4F8D976E8B400000000000000000\
                   6BBC7493 98A09240 0000000000000000 0000000000000000\
                   000000000000000000000000000000000000000000000000";
        let blob: Vec<u8> = hex
            .split_whitespace()
            .collect::<String>()
            .as_bytes()
            .chunks(2)
            .map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap())
            .collect();
        assert_eq!(blob.len(), 140);
        let dec = decode(&blob);
        assert_eq!(dec.polylines.len(), 1);
        assert_eq!(dec.polylines[0].points.len(), 5);
        assert!((dec.polylines[0].points[2][0] - 1192.1490).abs() < 1e-3);
        assert!((dec.polylines[0].points[2][1] - 877.8240).abs() < 1e-3);
    }

    /// A placeholder preview's class-name label (unicode text record 36).
    #[test]
    fn decodes_the_placeholder_label() {
        let mut rec = Vec::new();
        for v in [2.0, 3.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.05, 1.0, 0.0] {
            rec.extend_from_slice(&f64::to_le_bytes(v));
        }
        for u in "AecDbWall".encode_utf16().chain([0, 0, 0]) {
            rec.extend_from_slice(&u.to_le_bytes());
        }
        let size = (8 + rec.len()) as u32;
        let mut blob = Vec::new();
        for v in [8 + size, 1, size, REC_TEXT_UNICODE] {
            blob.extend_from_slice(&v.to_le_bytes());
        }
        blob.extend_from_slice(&rec);
        let dec = decode(&blob);
        assert_eq!(dec.texts.len(), 1);
        assert_eq!(dec.texts[0].text, "AecDbWall");
        assert_eq!(dec.texts[0].position, [2.0, 3.0, 0.0]);
        assert!((dec.texts[0].height - 0.05).abs() < 1e-12);
    }

    /// Frame `(type, data)` records as a blob.
    fn blob(records: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let body: Vec<u8> = records
            .iter()
            .flat_map(|(t, d)| {
                let mut r = ((8 + d.len()) as u32).to_le_bytes().to_vec();
                r.extend_from_slice(&t.to_le_bytes());
                r.extend_from_slice(d);
                r
            })
            .collect();
        let mut b = ((8 + body.len()) as u32).to_le_bytes().to_vec();
        b.extend_from_slice(&(records.len() as u32).to_le_bytes());
        b.extend(body);
        b
    }

    fn f64s(v: &[f64]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_le_bytes()).collect()
    }

    fn line(a: [f64; 3], b: [f64; 3]) -> Vec<u8> {
        let mut d = 2u32.to_le_bytes().to_vec();
        d.extend(f64s(&a));
        d.extend(f64s(&b));
        d
    }

    fn translate(x: f64) -> Vec<u8> {
        f64s(&[
            1., 0., 0., x, 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ])
    }

    /// Pushes compose onto the current transform; a pop restores the outer one.
    #[test]
    fn matrix_stack_composes_and_pops() {
        let seg = line([0.0; 3], [1.0, 0.0, 0.0]);
        let dec = decode(&blob(&[
            (REC_PUSH_MATRIX, translate(10.0)),
            (REC_PUSH_MATRIX, translate(5.0)),
            (REC_POLYLINE, seg.clone()),
            (REC_POP_MATRIX, vec![]),
            (REC_POLYLINE, seg.clone()),
            (REC_POP_MATRIX, vec![]),
            (REC_POLYLINE, seg),
        ]));
        let starts: Vec<f64> = dec.polylines.iter().map(|p| p.points[0][0]).collect();
        assert_eq!(starts, [15.0, 10.0, 0.0]);
    }

    /// Colour / layer / linetype traits stick to the primitives that follow.
    #[test]
    fn sub_entity_traits_apply_to_following_primitives() {
        let seg = line([0.0; 3], [1.0, 0.0, 0.0]);
        let word = |v: u32| v.to_le_bytes().to_vec();
        let dec = decode(&blob(&[
            (REC_POLYLINE, seg.clone()),
            (REC_LAYER, word(8)),
            (REC_LINETYPE, word(LT_BYLAYER)),
            (REC_COLOR, word(256)),
            (REC_POLYLINE, seg.clone()),
            (REC_COLOR_ENC, word(0xC2FF_8000)),
            (REC_POLYLINE, seg),
        ]));
        let styles: Vec<ProxyStyle> = dec.polylines.iter().map(|p| p.style).collect();
        assert_eq!(styles[0], ProxyStyle::default());
        assert_eq!(styles[1].color, ProxyColor::ByLayer);
        assert_eq!((styles[1].layer, styles[1].linetype), (Some(8), LT_BYLAYER));
        assert_eq!(styles[2].color, ProxyColor::Rgb(255, 128, 0));
    }

    /// Circle, centre arc and 3-point arc land on the circle; a filled
    /// polygon also yields fill triangles.
    #[test]
    fn decodes_circles_arcs_and_fills() {
        let on_circle = |p: &ProxyPolyline, r: f64| {
            p.points
                .iter()
                .all(|q| ((q[0] * q[0] + q[1] * q[1]).sqrt() - r).abs() < 1e-9)
        };
        let mut arc = f64s(&[0., 0., 0., 2., 0., 0., 1., 1., 0., 0., std::f64::consts::PI]);
        arc.extend(0u32.to_le_bytes());
        let mut arc3 = f64s(&[3., 0., 0., 0., 3., 0., -3., 0., 0.]);
        arc3.extend(0u32.to_le_bytes());
        let mut square = 4u32.to_le_bytes().to_vec();
        square.extend(f64s(&[0., 0., 0., 1., 0., 0., 1., 1., 0., 0., 1., 0.]));
        let dec = decode(&blob(&[
            (REC_CIRCLE, f64s(&[0., 0., 0., 1., 0., 0., 1.])),
            (REC_ARC, arc),
            (REC_ARC_3P, arc3),
            (REC_FILL, FILL_ALWAYS.to_le_bytes().to_vec()),
            (REC_POLYGON, square),
        ]));
        assert!(on_circle(&dec.polylines[0], 1.0));
        let first = dec.polylines[0].points[0];
        assert_eq!(dec.polylines[0].points.last(), Some(&first));
        let arc = &dec.polylines[1];
        assert!(on_circle(arc, 2.0));
        assert!((arc.points.last().unwrap()[0] + 2.0).abs() < 1e-9);
        assert!(arc.points.iter().all(|q| q[1] >= -1e-9));
        let arc3 = &dec.polylines[2];
        assert!(on_circle(arc3, 3.0));
        assert!((arc3.points.last().unwrap()[0] + 3.0).abs() < 1e-9);
        assert!(arc3.points.iter().all(|q| q[1] >= -1e-9));
        assert_eq!(dec.fills.len(), 1);
        assert_eq!(dec.fills[0].tris.len(), 6);
    }

    /// A large-radius arc keeps its chords close to the curve.
    #[test]
    fn large_arcs_are_finely_divided() {
        let mut arc = f64s(&[0., 0., 0., 1000., 0., 0., 1., 1., 0., 0., 0.25]);
        arc.extend(0u32.to_le_bytes());
        let dec = decode(&blob(&[(REC_ARC, arc)]));
        let pts = &dec.polylines[0].points;
        let worst = pts
            .windows(2)
            .map(|w| {
                let (mx, my) = ((w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0);
                1000.0 - (mx * mx + my * my).sqrt()
            })
            .fold(0.0, f64::max);
        assert!(worst < 0.02, "chord strays {worst}");
    }

    /// A styled unicode label: height comes from its own field, not the
    /// (unit) direction vector, and the font name follows the typeface.
    #[test]
    fn decodes_styled_unicode_text() {
        let utf16 = |s: &str| {
            let mut b: Vec<u8> = s
                .encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect();
            b.resize((b.len() + 3) & !3, 0);
            b
        };
        let mut d = f64s(&[5., 6., 0., 0., 0., 1., 1., 0., 0.]);
        d.extend(utf16("D1"));
        d.extend([0u8; 8]);
        d.extend(f64s(&[0.118, 0.9, 0.0, 1.0]));
        d.extend([0u8; 20]);
        d.extend([1u32, 0, 0, 34].into_iter().flat_map(u32::to_le_bytes));
        d.extend(utf16("Arial Narrow"));
        d.extend(utf16("ARIALN.TTF"));
        d.extend(utf16(""));
        let dec = decode(&blob(&[(REC_TEXT2_UNICODE, d)]));
        let t = &dec.texts[0];
        assert_eq!((t.text.as_str(), t.font.as_str()), ("D1", "ARIALN.TTF"));
        let face = ProxyTypeface {
            family: "Arial Narrow".into(),
            bold: true,
            italic: false,
        };
        assert_eq!(t.typeface, Some(face));
        assert_eq!(t.position, [5.0, 6.0, 0.0]);
        assert!((t.height - 0.118).abs() < 1e-12 && (t.width_factor - 0.9).abs() < 1e-12);
    }

    /// A label's font is the one a text style naming it draws with: the
    /// typeface over the file, in its bold face when asked for; a stroke font
    /// for an SHX file or none at all.
    #[test]
    fn a_label_resolves_its_font_as_a_text_style_does() {
        use crate::text::{font_face::Face, sysfont};
        let document = document::Document::new();
        let font = |file: &str, typeface: Option<(&str, bool)>| {
            let mut record = f64s(&[0., 0., 0., 0., 0., 1., 1., 0., 0., 1., 1., 0.]);
            record.extend([b'A', 0, 0, 0]);
            let mut text = decode(&blob(&[(REC_TEXT_UNICODE, record)])).texts.remove(0);
            text.font = file.into();
            text.typeface = typeface.map(|(family, bold)| ProxyTypeface {
                family: family.into(),
                bold,
                italic: false,
            });
            text.font_name(&document)
        };
        for file in ["", "txt.shx", "romans"] {
            assert!(
                matches!(Face::resolve(&font(file, None)), Face::Lff(_)),
                "{file}"
            );
        }
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fonts/latin.ttf"
        ))
        .expect("bundled web font");
        let (family, _) =
            sysfont::register_font_file("ProxyFont-Test.ttf", &bytes).expect("a face");
        assert_eq!(font("", Some((&family, false))), family);
        assert_eq!(font("txt.shx", Some((&family, false))), family);
        assert_eq!(font("ProxyFont-Test.ttf", None), family);
        let families = sysfont::families();
        let Some(bold) = families
            .iter()
            .find_map(|f| sysfont::styled_family(f, true, false))
        else {
            eprintln!("no family with a bold face installed; skipping");
            return;
        };
        assert_eq!(font("", Some((sysfont::split_style(&bold).0, true))), bold);
    }

    /// An embedded LWPOLYLINE: closed, one bulged (semicircle) segment.
    #[test]
    fn decodes_embedded_lwpolyline_with_bulge() {
        use document::io::dwg::dwg_stream_writers::bit_writer::DwgBitWriter;
        use document::io::dwg::dwg_version::DwgVersion;
        let mut w = DwgBitWriter::new(DwgVersion::AC24, document::types::DxfVersion::AC1032);
        w.write_bit_short(512 | 16 | 8); // closed, has bulges, elevation
        w.write_bit_double(2.0);
        w.write_bit_long(2);
        w.write_bit_long(2);
        w.write_raw_double(0.0);
        w.write_raw_double(0.0);
        // (value, default): the default is the previous vertex.
        w.write_bit_double_with_default(4.0, 0.0);
        w.write_bit_double_with_default(0.0, 0.0);
        w.write_bit_double(1.0);
        w.write_bit_double(0.0);
        let body = w.into_bytes();
        let mut d = (body.len() as u32).to_le_bytes().to_vec();
        d.extend(body);
        let dec = decode(&blob(&[(REC_LWPOLYLINE, d)]));
        let pts = &dec.polylines[0].points;
        assert!(pts.len() > 4 && pts.iter().all(|p| p[2] == 2.0));
        assert_eq!(pts.first(), pts.last());
        // Bulge 1 from (0,0) to (4,0): a semicircle of radius 2 about (2,0).
        assert!(pts.iter().any(|p| (p[1].abs() - 2.0).abs() < 1e-9));
    }

    /// A wall fill stored as a two-triangle shell draws only the edges marked
    /// visible, not its triangles (discussion #1734).
    #[test]
    fn shell_draws_only_visible_edges() {
        let u32s = |v: &[u32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        let mut d = u32s(&[4]);
        d.extend(f64s(&[0., 0., 0., 1., 0., 0., 1., 1., 0., 0., 1., 0.]));
        d.extend(u32s(&[8, 3, 0, 1, 2, 3, 0, 2, 3]));
        d.extend(u32s(&[EDGE_VISIBILITIES, 1, 1, 0, 0, 1, 1, 0, 0, 0]));
        let dec = decode(&blob(&[(REC_SHELL, d)]));
        assert_eq!(dec.polylines.len(), 4);
        assert!(dec.polylines.iter().all(|p| p.points.len() == 2));
    }

    /// What a preview draws is read back from the blob written of it.
    #[test]
    fn an_encoded_preview_decodes_to_the_same() {
        let other = ProxyStyle { color: ProxyColor::Rgb(10, 20, 30), layer: Some(2), linetype: 4, lineweight: 35 };
        let red = ProxyStyle { color: ProxyColor::Aci(1), ..ProxyStyle::default() };
        let line = |x: f64, style| ProxyPolyline { points: Arc::new(vec![[x, 0.0, 0.0], [x, 5.0, 1.5]]), style };
        let text = ProxyText {
            position: [1.0, 2.0, 3.0], height: 2.5, rotation: 0.5, width_factor: 0.8, oblique: 0.1,
            text: "0+100,00 Ação".into(), font: "arial.ttf".into(),
            typeface: Some(ProxyTypeface { family: "Arial".into(), bold: true, italic: false }), style: other, align: [0.0, 0.0],
        };
        let was = Decoded {
            polylines: vec![line(1.0, other), line(2.0, ProxyStyle::default()), line(3.0, red)],
            fills: vec![ProxyFill { tris: vec![[0.0; 3], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0], [9.0, 9.0, 0.0], [8.0, 9.0, 0.0], [8.0, 7.0, 0.0]], style: red }],
            texts: vec![text],
            markers: vec![ProxyMarker { at: [1.0, 1.0, 0.0], size: MarkerSize::Screen(2.0), style: red }],
        };
        let back = decode(&encode(&was).unwrap());
        // Those on the object's own layer first.
        let lines: Vec<_> = back.polylines.iter().map(|l| (l.points[0][0], l.points.len(), l.style)).collect();
        assert_eq!(lines, [(2.0, 2, ProxyStyle::default()), (3.0, 2, red), (1.0, 2, other)]);
        let area = |f: &[ProxyFill]| f.iter().flat_map(|f| f.tris.chunks(3)).map(|t| ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1])).abs() / 2.0).sum::<f64>();
        assert!((area(&back.fills) - area(&was.fills)).abs() < 1e-9 && back.fills.iter().all(|f| f.style == red));
        let (t, w) = (&back.texts[0], &was.texts[0]);
        assert_eq!((t.position, t.height, &t.text, &t.font, &t.typeface, t.style), (w.position, w.height, &w.text, &w.font, &w.typeface, w.style));
        assert!((t.rotation - w.rotation).abs() < 1e-12 && t.width_factor == w.width_factor && t.oblique == w.oblique);
        assert!(crate::entities::bounds::civil_drawn_cache(&encode(&was).unwrap()));
    }

    #[test]
    fn rejects_anything_it_does_not_model() {
        assert!(decode(&[]).polylines.is_empty());
        assert!(decode(&[0u8; 140]).polylines.is_empty());
        let mut b = vec![0u8; 140];
        b[0] = 140;
        assert!(decode(&b).polylines.is_empty());
    }
}
