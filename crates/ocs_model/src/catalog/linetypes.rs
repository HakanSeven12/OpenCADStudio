//! OpenCADStudio linetype catalog — loaded from `assets/linetypes/OpenCADStudio.lin`.
//!
//! Call [`populate_document`] to add all standard linetypes to a new document.
//! Linetypes that already exist in the document are skipped.
//!
//! [`complex_lt`] returns the complex segment catalog for CPU-side rendering.

use rustc_hash::FxHashMap as HashMap;
use std::sync::{Arc, RwLock};

use document::tables::linetype::{LineType, LineTypeComplexContent, LineTypeElement};
use document::{Document, TableEntry};

pub mod writer;

// ── Complex linetype types ────────────────────────────────────────────────

/// How a complex linetype element's rotation is measured (`.lin` `R=`,
/// `A=`, `U=`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LtRotation {
    /// Relative to the line direction.
    #[default]
    Relative,
    /// Relative to the world X axis, whatever the line direction.
    Absolute,
    /// Relative to the line, turned half a turn where it would read upside
    /// down.
    Upright,
}

impl LtRotation {
    fn of(data: &document::tables::linetype::LineTypeComplexData) -> Self {
        if data.upright {
            Self::Upright
        } else if data.absolute_rotation {
            Self::Absolute
        } else {
            Self::Relative
        }
    }
}

/// One element in a complex linetype pattern.
#[derive(Clone, Debug)]
pub enum LtSegment {
    /// Draw a dash of this length (world units).
    Dash(f32),
    /// Skip a gap of this length (world units).
    Space(f32),
    /// Draw a dot (zero-length element, rendered as a tiny mark).
    Dot,
    /// Draw a shape at the current pen position.
    Shape {
        /// Shape name (`.lin` catalog reference; empty for document shapes).
        name: String,
        /// Resolved .SHX shape-file path ("" when none resolved — the LFF
        /// substitute set is the fallback for catalog names).
        shx_file: String,
        /// Shape number inside the file (0 = look up by name).
        number: u16,
        /// X offset along the linetype direction (can be negative).
        x: f32,
        /// Y offset perpendicular to the linetype direction.
        y: f32,
        /// Scale factor applied to the CXF coordinates.
        scale: f32,
        /// Optional rotation in degrees (0 = along the line).
        rot_deg: f32,
        /// What `rot_deg` is measured from.
        rot_mode: LtRotation,
    },
    /// Draw a text string at the current pen position.
    Text {
        /// The string to render.
        text: String,
        /// Text style / font name.
        style: String,
        /// X offset along the linetype direction.
        x: f32,
        /// Y offset perpendicular to the linetype direction.
        y: f32,
        /// Height scale factor.
        scale: f32,
        /// Rotation in degrees (0 = along the line).
        rot_deg: f32,
        /// What `rot_deg` is measured from.
        rot_mode: LtRotation,
    },
}

/// A complex linetype — ordered elements for one pattern repeat.
#[derive(Clone, Debug)]
pub struct ComplexLt {
    pub segments: Vec<LtSegment>,
}

/// Everything read from the bundled and the user's `.lin` files. Replaced as
/// one piece by [`refresh_catalog`], so a reader never sees half of a reload.
struct Catalog {
    source: String,
    complex: HashMap<String, ComplexLt>,
    /// (name, description), the first definition of a name only.
    entries: Vec<(String, String)>,
}

impl Catalog {
    fn from_source(source: String) -> Self {
        let complex = parse_complex(&source);
        let mut seen = std::collections::HashSet::new();
        let entries = parse(&source)
            .into_iter()
            .filter(|lt| seen.insert(lt.name.to_ascii_uppercase()))
            .map(|lt| (lt.name, lt.description))
            .collect();
        Self {
            source,
            complex,
            entries,
        }
    }

    /// The bundled linetypes followed by the user's own `.lin` files.
    fn load() -> Self {
        Self::from_source(format!(
            "{LIN_SOURCE}\n{}",
            crate::catalog::patterns::user_definitions("linetypes", "lin")
        ))
    }
}

static CATALOG: RwLock<Option<Arc<Catalog>>> = RwLock::new(None);

fn catalog() -> Arc<Catalog> {
    let current = CATALOG
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    current.unwrap_or_else(|| {
        let loaded = Arc::new(Catalog::load());
        CATALOG
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get_or_insert(loaded)
            .clone()
    })
}

/// Read the user's `.lin` files again. A drawing keeps the definitions it
/// already holds; only what it would load next changes.
pub fn refresh_catalog() {
    let loaded = Arc::new(Catalog::load());
    *CATALOG
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(loaded);
}

/// Look up a complex linetype by name (case-insensitive).
/// Returns `None` for simple (dash-only) linetypes or unknown names.
pub fn complex_lt(name: &str) -> Option<ComplexLt> {
    catalog().complex.get(&name.to_ascii_uppercase()).cloned()
}

// Block members can resolve the same xref linetype hundreds of thousands
// of times. Use the table index, but preserve the old ASCII comparison
// (the table folds more than ASCII) and tolerate an in-place rename.
fn drawing_linetype<'a>(document: &'a Document, name: &str) -> Option<&'a LineType> {
    let matches = |lt: &&LineType| lt.name.eq_ignore_ascii_case(name);
    document
        .line_types
        .get(name)
        .filter(matches)
        .or_else(|| document.line_types.iter().find(matches))
}

/// Build the full segment list — dashes, spaces, dots **and** embedded
/// text / shape — for a linetype defined in the loaded **document**, whether it
/// is simple or complex.
///
/// Returns `None` when the linetype is missing or continuous (no pattern). Used
/// by the MLINE renderer: every element is CPU-dashed by the same walker so the
/// parallel lines (and any embedded text) stay in phase with each other. Ordinary
/// entities keep the cheaper shader dash for simple linetypes; see
/// [`document_complex_lt`] / [`resolve_complex_lt`].
pub fn document_lt_segments(document: &Document, name: &str) -> Option<ComplexLt> {
    segments_for(document, drawing_linetype(document, name)?)
}

fn segments_for(document: &Document, lt: &LineType) -> Option<ComplexLt> {
    let mut segments: Vec<LtSegment> = Vec::with_capacity(lt.elements.len() + 1);
    let mut has_length = false;
    for e in &lt.elements {
        // Emit the dash / space for this element FIRST, then any embedded
        // text / shape — the pen advances across the element's length before the
        // glyph is placed, so the text lands at the element's *end* (inside the
        // gap), matching the `.lin` token order (`dash, -space, ["TEXT"], …`) and
        // AutoCAD's placement. Putting the text first drops it onto the preceding
        // dash, so the dash strikes through the glyphs.
        let len = e.length as f32;
        if len > 1e-9 {
            segments.push(LtSegment::Dash(len));
            has_length = true;
        } else if len < -1e-9 {
            segments.push(LtSegment::Space(-len));
            has_length = true;
        } else if e.complex.is_none() {
            // A zero-length *non-complex* element is a dot; a zero-length complex
            // element only contributes its text/shape (pushed below).
            segments.push(LtSegment::Dot);
            has_length = true;
        }

        if let Some(c) = &e.complex {
            match &c.content {
                LineTypeComplexContent::Text { text } => {
                    let style_name = document
                        .text_styles
                        .iter()
                        .find(|s| s.handle == c.style_handle)
                        .map(|s| s.name.as_str())
                        .unwrap_or("");
                    let font =
                        crate::entities::text_support::resolve_text_style(style_name, document)
                            .font_name;
                    let scale = c.scale as f32;
                    segments.push(LtSegment::Text {
                        text: text.clone(),
                        style: font,
                        x: c.offset[0] as f32,
                        y: c.offset[1] as f32,
                        scale: if scale.abs() < 1e-6 { 1.0 } else { scale },
                        // DWG stores the element rotation in RADIANS; the
                        // segment field carries degrees (the `.lin` unit).
                        rot_deg: (c.rotation as f32).to_degrees(),
                        rot_mode: LtRotation::of(c),
                    });
                }
                LineTypeComplexContent::Shape { shape_number } => {
                    // Resolve the style's shape file with the shared path
                    // fallbacks (as stored / next to the drawing) so the real
                    // SHX glyph draws; unresolved files simply skip.
                    let font = document
                        .text_styles
                        .iter()
                        .find(|s| s.handle == c.style_handle)
                        .map(|s| s.font_file.trim().to_string())
                        .unwrap_or_default();
                    if *shape_number <= 0 {
                        continue;
                    }
                    let base = document
                        .source_path
                        .as_deref()
                        .map(std::path::Path::new)
                        .and_then(|p| p.parent());
                    let resolved = (!font.is_empty())
                        .then(|| find_shape_file(&font, base))
                        .flatten();
                    // The standard ltypeshp.shx numbers (and the bundled
                    // catalog's own) map to the LFF substitute shapes, so the
                    // glyph still draws when the shape file isn't on disk
                    // (the usual case — traded drawings rarely ship their .shx).
                    let sub_name = bundled_shape_name(&font, *shape_number).unwrap_or("");
                    if resolved.is_none() && sub_name.is_empty() {
                        continue;
                    }
                    let scale = c.scale as f32;
                    segments.push(LtSegment::Shape {
                        name: sub_name.to_string(),
                        shx_file: resolved.unwrap_or_default(),
                        number: *shape_number as u16,
                        x: c.offset[0] as f32,
                        y: c.offset[1] as f32,
                        scale: if scale.abs() < 1e-6 { 1.0 } else { scale },
                        rot_deg: (c.rotation as f32).to_degrees(),
                        rot_mode: LtRotation::of(c),
                    });
                }
            }
        }
    }

    // No dash/space/dot means "continuous" — let the caller draw a solid line.
    if !has_length {
        return None;
    }
    Some(ComplexLt { segments })
}

/// Complex (embedded text/shape) segments for a **document** linetype, or `None`
/// when it is simple (dash-only) — simple dashes are handled by the ordinary
/// `resolve_pattern` shader path, so ordinary entities don't pay the CPU-dash
/// cost. This is the gate used by [`resolve_complex_lt`].
pub fn document_complex_lt(document: &Document, name: &str) -> Option<ComplexLt> {
    complex_for(document, drawing_linetype(document, name)?)
}

fn complex_for(document: &Document, lt: &LineType) -> Option<ComplexLt> {
    if !has_real_complex(lt) {
        return None;
    }
    segments_for(document, lt)
}

/// Treat a linetype as complex only when an element carries *renderable*
/// embedded content — a non-empty text string, or a shape backed by a shape
/// file. Some DWGs store dash elements with a placeholder `complex` (shape
/// #0, null style handle, zero scale) that draws nothing; routing those
/// through the CPU complex-linetype path needlessly skips the normal dash
/// shader — and with it the "A"-type endpoint alignment. Fall through to the
/// ordinary `resolve_pattern` path for them.
fn has_real_complex(lt: &LineType) -> bool {
    lt.elements.iter().any(|e| {
        e.complex.as_ref().is_some_and(|cx| match &cx.content {
            LineTypeComplexContent::Text { text } => !text.trim().is_empty(),
            LineTypeComplexContent::Shape { .. } => !cx.style_handle.is_null(),
        })
    })
}

/// Whether the drawing's linetype table holds a complex linetype.
pub fn defines_complex_lt(document: &Document) -> bool {
    document.line_types.iter().any(has_real_complex)
}

/// Resolve a complex linetype honouring "**document first, bundled catalog
/// second**": if the drawing defines the linetype, its own definition wins
/// (embedded text/shape, or `None` when the drawing's version is simple); only a
/// linetype absent from the drawing falls back to the bundled `.lin` catalog.
pub fn resolve_complex_lt(document: &Document, name: &str) -> Option<ComplexLt> {
    match drawing_linetype(document, name) {
        Some(lt) => complex_for(document, lt),
        None => complex_lt(name),
    }
}

const LIN_SOURCE: &str = include_str!("../../../../assets/linetypes/OpenCADStudio.lin");

// ── Imperial drawings ─────────────────────────────────────────────────────

/// The dash lengths of each linetype of the bundled file, by upper-case name.
fn bundled_lengths() -> &'static HashMap<String, Vec<f64>> {
    static LENGTHS: std::sync::OnceLock<HashMap<String, Vec<f64>>> = std::sync::OnceLock::new();
    LENGTHS.get_or_init(|| {
        parse(LIN_SOURCE)
            .into_iter()
            .map(|lt| {
                let lengths = lt.elements.iter().map(|e| e.length).collect();
                (lt.name.to_ascii_uppercase(), lengths)
            })
            .collect()
    })
}

/// What the sizes of `lt` are multiplied by when it goes into `doc`. The
/// bundled file is metric. A drawing with MEASUREMENT 0 (imperial) takes its
/// linetypes in inches, 1/25.4 the size, as the imperial linetype file of
/// the Reference Application holds them. The ISO linetypes are millimetre
/// linetypes in both files and keep their size, and so does a definition
/// that is not the bundled file's (a user's own `.lin`).
pub fn unit_factor(doc: &Document, lt: &LineType) -> f64 {
    let upper = lt.name.to_ascii_uppercase();
    let iso = upper.starts_with("ISO") || upper.starts_with("ACAD_ISO");
    let bundled = bundled_lengths().get(&upper).is_some_and(|lengths| {
        lengths.len() == lt.elements.len()
            && lengths
                .iter()
                .zip(&lt.elements)
                .all(|(a, e)| *a == e.length)
    });
    if doc.header.measurement == 0 && !iso && bundled {
        1.0 / 25.4
    } else {
        1.0
    }
}

/// `value` times `factor`, to six places when it changes: 6.35 mm is
/// 0.25 inch, not the 0.24999999999999997 the product gives. Six places
/// also survive a `.lin` round trip, whose shapes and text read as `f32`.
fn scaled(value: f64, factor: f64) -> f64 {
    if factor == 1.0 {
        value
    } else {
        (value * factor * 1e6).round() / 1e6
    }
}

/// `lt` with its dashes and pattern length multiplied by `factor`.
fn scale_lengths(lt: &mut LineType, factor: f64) {
    for element in &mut lt.elements {
        element.length = scaled(element.length, factor);
    }
    lt.pattern_length = scaled(lt.pattern_length, factor);
}

// ── Pattern art extraction ────────────────────────────────────────────────

/// Extract the ASCII-art portion of a LIN description.
///
/// LIN descriptions look like `"Dashed __ __ __ __"` or `"ISO dot . . . ."`.
/// This function returns the trailing pattern string (e.g. `"__ __ __ __"`).
pub fn extract_pattern(desc: &str) -> String {
    // Patterns that use dashes start with `__`.
    if let Some(pos) = desc.find("__") {
        let start = desc[..pos].rfind(' ').map(|p| p + 1).unwrap_or(0);
        return desc[start..].trim().to_string();
    }
    // Dot-only patterns: look for `. .` sequence.
    if let Some(pos) = desc.find(". .") {
        let start = desc[..pos].rfind(' ').map(|p| p + 1).unwrap_or(0);
        return desc[start..].trim().to_string();
    }
    // Fallback: return the whole description.
    desc.trim().to_string()
}

// ── Public API ────────────────────────────────────────────────────────────

/// Add the standard OpenCADStudio linetypes to `doc`, skipping existing ones.
/// Linetypes drawing a shape only the bundled substitutes define (see
/// [`is_own_shape`]) stay out: a new drawing would name a shape file no other
/// reader can supply. The pickers still offer them ([`catalog_missing_from`]).
pub fn populate_document(doc: &mut Document) {
    let source = &catalog().source;
    let complex = parse_complex(source);
    populate_matching(doc, source, None, |name| {
        complex
            .get(&name.to_ascii_uppercase())
            .is_none_or(|lt| {
                !lt.segments.iter().any(|seg| {
                    matches!(seg, LtSegment::Shape { name, shx_file, .. }
                        if is_own_shape(shx_file, name))
                })
            })
    });
}

/// Whether `name` in shape file `file` is one of the bundled shapes whose
/// file or number exists only in this application (everything in
/// [`BUNDLED_SHAPES`] but the standard `ltypeshp` 130–134).
fn is_own_shape(file: &str, name: &str) -> bool {
    let stem = shape_file_stem(file);
    BUNDLED_SHAPES.iter().any(|(f, shape, number)| {
        *f == stem && shape.eq_ignore_ascii_case(name) && !(*f == "ltypeshp" && *number <= 134)
    })
}

/// Repair the catalog linetypes `doc` already has (see
/// [`populate_document_from_source`]) without adding any: an opened drawing
/// keeps exactly its own linetypes, so a purged one stays purged.
pub fn repair_document(doc: &mut Document) {
    populate_matching(doc, &catalog().source, None, |_| false);
}

/// The catalog linetypes `doc` does not have, as (name, description): what a
/// picker offers beside the drawing's own. Picking one loads it with
/// [`ensure_catalog_linetype`].
pub fn catalog_missing_from(doc: &Document) -> Vec<(String, String)> {
    catalog()
        .entries
        .iter()
        .filter(|(name, _)| !doc.line_types.contains(name))
        .cloned()
        .collect()
}

/// Whether the catalog defines a linetype called `name`.
pub fn catalog_has(name: &str) -> bool {
    catalog()
        .entries
        .iter()
        .any(|(candidate, _)| candidate.eq_ignore_ascii_case(name))
}

/// Load catalog linetype `name` into `doc` when the drawing lacks it.
/// Returns whether it was added.
pub fn ensure_catalog_linetype(doc: &mut Document, name: &str) -> bool {
    !doc.line_types.contains(name)
        && populate_matching(doc, &catalog().source, None, |candidate| {
            candidate.eq_ignore_ascii_case(name)
        }) > 0
}

/// The program's linetype definitions (the bundled ones and the user's own
/// `.lin` files), as a `.lin` source.
pub fn catalog_source() -> String {
    catalog().source.clone()
}

/// The linetypes a `.lin` source defines, in file order, the first
/// definition of a name only: name, description and dash lengths.
pub fn source_entries(source: &str) -> Vec<(String, String, Vec<f64>)> {
    let mut seen = std::collections::HashSet::new();
    parse(source)
        .into_iter()
        .filter(|lt| seen.insert(lt.name.to_ascii_uppercase()))
        .map(|lt| {
            let lengths = lt.elements.iter().map(|e| e.length).collect();
            (lt.name, lt.description, lengths)
        })
        .collect()
}

/// Add the linetypes `names` of a `.lin` source the drawing does not have
/// yet (see [`populate_document_from_source`]). Returns how many were added.
pub fn populate_document_named(
    doc: &mut Document,
    source: &str,
    lin_dir: Option<&std::path::Path>,
    names: &[String],
) -> usize {
    populate_matching(doc, source, lin_dir, |candidate| {
        names
            .iter()
            .any(|name| name.eq_ignore_ascii_case(candidate))
    })
}

/// Read the linetypes `names` the drawing has again from a `.lin` source:
/// their description and pattern become the source's, their handle and
/// name stay. Returns how many were read.
pub fn reload_document_named(
    doc: &mut Document,
    source: &str,
    lin_dir: Option<&std::path::Path>,
    names: &[String],
) -> usize {
    if names.is_empty() {
        return 0;
    }
    let complex = parse_complex(source);
    let mut seen = std::collections::HashSet::new();
    let mut reloaded = 0;
    for mut lt in parse(source) {
        // The first definition of a name is the one offered.
        if !seen.insert(lt.name.to_ascii_uppercase())
            || !names.iter().any(|name| name.eq_ignore_ascii_case(&lt.name))
            || doc.line_types.get(&lt.name).is_none()
        {
            continue;
        }
        let factor = unit_factor(doc, &lt);
        scale_lengths(&mut lt, factor);
        if let Some(elements) = complex
            .get(&lt.name.to_ascii_uppercase())
            .and_then(|s| complex_elements(doc, s, &lt.elements, lin_dir, factor))
        {
            lt.elements = elements;
        }
        if let Some(existing) = doc.line_types.get_mut(&lt.name) {
            existing.description = lt.description;
            existing.elements = lt.elements;
            existing.pattern_length = lt.pattern_length;
            existing.alignment = lt.alignment;
            reloaded += 1;
        }
    }
    reloaded
}

/// Add the linetypes of a caller-supplied `.lin` source, embedded shapes and
/// text included, so the drawing draws them and a saved file carries them.
/// Returns the number of definitions newly registered in the drawing.
/// `lin_dir` is the folder the `.lin` came from: the shape files it names
/// are looked for there.
///
/// A linetype the drawing already has keeps its own definition, with one
/// repair: a copy stripped to its dashes (as this loader used to add them,
/// and so saved) gets its shapes and text back when its dashes match the
/// source's exactly.
pub fn populate_document_from_source(
    doc: &mut Document,
    source: &str,
    lin_dir: Option<&std::path::Path>,
) -> usize {
    populate_matching(doc, source, lin_dir, |_| true)
}

/// [`populate_document_from_source`], adding only the missing linetypes
/// `add` accepts by name; existing ones are repaired either way.
fn populate_matching(
    doc: &mut Document,
    source: &str,
    lin_dir: Option<&std::path::Path>,
    add: impl Fn(&str) -> bool,
) -> usize {
    let complex = parse_complex(source);
    let mut added = 0;
    for mut lt in parse(source) {
        let segments = complex.get(&lt.name.to_ascii_uppercase());
        let factor = unit_factor(doc, &lt);
        scale_lengths(&mut lt, factor);
        if let Some(existing) = doc.line_types.get(&lt.name) {
            let stripped =
                segments.is_some()
                    && !existing.is_complex()
                    && existing.elements.len() == lt.elements.len()
                    && existing.elements.iter().zip(&lt.elements).all(|(a, b)| {
                        (a.length - b.length).abs() <= 1e-9 * b.length.abs().max(1.0)
                    });
            if stripped {
                if let Some(elements) =
                    segments.and_then(|s| complex_elements(doc, s, &lt.elements, lin_dir, factor))
                {
                    if let Some(existing) = doc.line_types.get_mut(&lt.name) {
                        existing.elements = elements;
                    }
                }
            }
            continue;
        }
        if !add(&lt.name) {
            continue;
        }
        if let Some(elements) =
            segments.and_then(|s| complex_elements(doc, s, &lt.elements, lin_dir, factor))
        {
            lt.elements = elements;
        }
        lt.set_handle(doc.allocate_handle());
        doc.line_types.add(lt).ok();
        added += 1;
    }
    added
}

/// A catalog value as the decimal it was written as: 2.54 stays 2.54, not
/// the 2.5399999618… an `f32` widens to.
fn decimal(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(value as f64)
}

pub use crate::text::shape_files::is_bundled_shape_file;
pub use crate::text::shape_files::{
    bundled_shape_name, find_shape_file, shape_file_stem, BUNDLED_SHAPES,
};

/// The drawing's shape-file STYLE for `file`, added when missing (an empty
/// name, as shape files are stored).
fn shape_file_style(doc: &mut Document, file: &str) -> document::Handle {
    if let Some(style) = doc
        .text_styles
        .iter()
        .find(|s| s.is_shape_file && s.font_file.eq_ignore_ascii_case(file))
    {
        return style.handle;
    }
    let mut style = document::tables::TextStyle::new("");
    style.handle = doc.allocate_handle();
    style.is_shape_file = true;
    style.font_file = file.to_string();
    let handle = style.handle;
    doc.text_styles.add_allow_duplicate(style);
    handle
}

/// Document elements for catalog segments: each shape or text rides on the
/// element before it, as in the `.lin` token order. `None` when a piece
/// cannot be stored (an unknown shape or text style), so the caller keeps
/// the plain dashes rather than a half-built pattern.
///
/// The lengths come from `plain` — the same pattern parsed at full
/// precision, already at the drawing's size — rather than the catalog's
/// `f32` segments; the shapes' and texts' scales and offsets take `factor`
/// (see [`unit_factor`]). A shape the
/// bundled substitutes don't cover is looked up by name in its shape file
/// (see [`find_shape_file`]), and the style keeps the path it was found at.
fn complex_elements(
    doc: &mut Document,
    lt: &ComplexLt,
    plain: &[LineTypeElement],
    lin_dir: Option<&std::path::Path>,
    factor: f64,
) -> Option<Vec<LineTypeElement>> {
    use document::tables::linetype::LineTypeComplexData;
    let mut out: Vec<LineTypeElement> = Vec::new();
    let mut lengths = plain.iter();
    for segment in &lt.segments {
        let complex = match segment {
            LtSegment::Dash(_) | LtSegment::Space(_) | LtSegment::Dot => {
                out.push(lengths.next()?.clone());
                continue;
            }
            LtSegment::Shape {
                name,
                shx_file,
                x,
                y,
                scale,
                rot_deg,
                rot_mode,
                ..
            } => {
                let stem = shape_file_stem(shx_file);
                let bundled = BUNDLED_SHAPES
                    .iter()
                    .find(|(file, shape, _)| *file == stem && shape.eq_ignore_ascii_case(name));
                let (number, file) = match bundled {
                    Some(&(_, _, number)) => (number, shx_file.clone()),
                    None => {
                        let path = find_shape_file(shx_file, lin_dir)?;
                        let number = crate::text::shx::shape_number(&path, name)?;
                        (i16::try_from(number).ok()?, path)
                    }
                };
                LineTypeComplexData {
                    content: LineTypeComplexContent::Shape {
                        shape_number: number,
                    },
                    style_handle: shape_file_style(doc, &file),
                    scale: scaled(decimal(*scale), factor),
                    rotation: decimal(*rot_deg).to_radians(),
                    absolute_rotation: *rot_mode == LtRotation::Absolute,
                    upright: *rot_mode == LtRotation::Upright,
                    source_flags: 0,
                    offset: [scaled(decimal(*x), factor), scaled(decimal(*y), factor)],
                }
            }
            LtSegment::Text {
                text,
                style,
                x,
                y,
                scale,
                rot_deg,
                rot_mode,
            } => LineTypeComplexData {
                content: LineTypeComplexContent::Text { text: text.clone() },
                style_handle: doc
                    .text_styles
                    .iter()
                    .find(|s| !s.is_shape_file && s.name.eq_ignore_ascii_case(style))?
                    .handle,
                scale: scaled(decimal(*scale), factor),
                rotation: decimal(*rot_deg).to_radians(),
                absolute_rotation: *rot_mode == LtRotation::Absolute,
                upright: *rot_mode == LtRotation::Upright,
                source_flags: 0,
                offset: [scaled(decimal(*x), factor), scaled(decimal(*y), factor)],
            },
        };
        out.last_mut()?.complex = Some(complex);
    }
    (lengths.next().is_none()).then_some(out)
}

// ── Parser ────────────────────────────────────────────────────────────────

/// Parse a `.lin` file and return all simple linetypes found.
fn parse(src: &str) -> Vec<LineType> {
    let mut result = Vec::new();
    let mut current: Option<(String, String)> = None; // (name, description)

    for raw in src.lines() {
        let line = raw.trim();

        // Skip comments and blank lines.
        if line.is_empty() || line.starts_with(";;") {
            continue;
        }

        if let Some(rest) = line.strip_prefix('*') {
            // New pattern header: *NAME[,Description]. The description is
            // optional, and the comma goes with it.
            let (name, desc) = rest.split_once(',').unwrap_or((rest, ""));
            current = Some((name.trim().to_string(), desc.trim().to_string()));
        } else if line.to_ascii_uppercase().starts_with('A') {
            // Element line: A,v1,v2,...
            let Some((name, desc)) = current.take() else {
                continue;
            };

            let after_a = match line[1..].trim_start().strip_prefix(',') {
                Some(s) => s,
                None => continue,
            };

            let elements = parse_elements(after_a);
            let pattern_length: f64 = elements.iter().map(|e| e.length.abs()).sum();

            let mut lt = LineType::new(&name);
            lt.description = desc;
            lt.pattern_length = pattern_length;
            for e in elements {
                lt.add_element(e);
            }
            result.push(lt);
        }
    }

    result
}

/// Parse the comma-separated element values after `A,`.
/// Complex elements `[...]` are skipped; only plain numbers are used.
fn parse_elements(s: &str) -> Vec<LineTypeElement> {
    let mut elements = Vec::new();
    let mut chars = s.chars().peekable();
    let mut token = String::new();

    while let Some(&c) = chars.peek() {
        if c == '[' {
            // Skip entire complex element including nested brackets.
            let mut depth = 0usize;
            for ch in chars.by_ref() {
                if ch == '[' {
                    depth += 1;
                } else if ch == ']' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
            // Consume trailing comma if present.
            if chars.peek() == Some(&',') {
                chars.next();
            }
            continue;
        }

        if c == ',' {
            chars.next();
            push_element(&token, &mut elements);
            token.clear();
        } else {
            token.push(c);
            chars.next();
        }
    }
    push_element(&token, &mut elements);

    elements
}

fn push_element(token: &str, out: &mut Vec<LineTypeElement>) {
    let t = token.trim();
    if t.is_empty() {
        return;
    }
    if let Ok(v) = t.parse::<f64>() {
        let elem = if v > 0.0 {
            LineTypeElement::dash(v)
        } else if v < 0.0 {
            LineTypeElement::space(v.abs())
        } else {
            LineTypeElement::dot()
        };
        out.push(elem);
    }
}

// ── Complex linetype parser ───────────────────────────────────────────────

/// Parse the LIN source and return a catalog of complex linetypes.
/// A linetype is "complex" when its A-line contains at least one `[SHAPE,...]`
/// element.  Simple (dash-only) linetypes are excluded.
fn parse_complex(src: &str) -> HashMap<String, ComplexLt> {
    let mut catalog: HashMap<String, ComplexLt> = HashMap::default();
    let mut current: Option<(String, String)> = None; // (name, description)

    for raw in src.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(";;") {
            continue;
        }

        if let Some(rest) = line.strip_prefix('*') {
            let (name, desc) = rest.split_once(',').unwrap_or((rest, ""));
            current = Some((name.trim().to_string(), desc.trim().to_string()));
        } else if line.to_ascii_uppercase().starts_with('A') {
            let Some((name, _desc)) = current.take() else {
                continue;
            };

            let after_a = match line[1..].trim_start().strip_prefix(',') {
                Some(s) => s,
                None => continue,
            };

            // Only collect linetypes that contain a shape element.
            if !after_a.contains('[') {
                continue;
            }

            let segments = parse_complex_elements(after_a);
            if segments.is_empty() {
                continue;
            }

            // A name defined twice keeps its first definition, as the
            // drawing does (see `populate_matching`).
            catalog
                .entry(name.to_ascii_uppercase())
                .or_insert(ComplexLt { segments });
        }
    }
    catalog
}

/// Parse complex A-line elements into `LtSegment`s.
/// Shape elements: `[SHAPENAME,fontfile,x=v,y=v,s=v,r=v]`
/// Text elements:  `["TEXT",font,...]` — skipped (returns no segment).
fn parse_complex_elements(s: &str) -> Vec<LtSegment> {
    let mut segs = Vec::new();
    let mut chars = s.chars().peekable();
    let mut token = String::new();

    while let Some(&c) = chars.peek() {
        if c == '[' {
            // Flush any pending numeric token.
            push_lt_segment(&token, &mut segs);
            token.clear();

            // Read the entire bracketed element.
            let mut depth = 0usize;
            let mut inner = String::new();
            for ch in chars.by_ref() {
                if ch == '[' {
                    depth += 1;
                    if depth > 1 {
                        inner.push(ch);
                    }
                } else if ch == ']' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    inner.push(ch);
                } else {
                    inner.push(ch);
                }
            }
            // Consume trailing comma.
            if chars.peek() == Some(&',') {
                chars.next();
            }

            if let Some(seg) = parse_shape_element(&inner) {
                segs.push(seg);
            }
        } else if c == ',' {
            chars.next();
            push_lt_segment(&token, &mut segs);
            token.clear();
        } else {
            token.push(c);
            chars.next();
        }
    }
    push_lt_segment(&token, &mut segs);
    segs
}

/// Parse a bracketed linetype element.
/// Handles both shape (`SHAPENAME,...`) and text (`"string",...`) elements.
fn parse_shape_element(inner: &str) -> Option<LtSegment> {
    let inner = inner.trim();
    if inner.starts_with('"') {
        return parse_text_element(inner);
    }

    let mut parts = inner.split(',');
    let name = parts.next()?.trim().to_string();
    if name.is_empty() {
        return None;
    }

    let mut x = 0.0f32;
    let mut y = 0.0f32;
    let mut scale = 1.0f32;
    let mut rot_deg = 0.0f32;
    let mut rot_mode = LtRotation::Relative;
    let mut shx_file = String::new();

    for part in parts {
        let p = part.trim();
        if let Some(v) = p.strip_prefix("x=").or_else(|| p.strip_prefix("X=")) {
            x = v.parse().unwrap_or(0.0);
        } else if let Some(v) = p.strip_prefix("y=").or_else(|| p.strip_prefix("Y=")) {
            y = v.parse().unwrap_or(0.0);
        } else if let Some(v) = p.strip_prefix("s=").or_else(|| p.strip_prefix("S=")) {
            scale = v.parse().unwrap_or(1.0);
        } else if let Some((mode, v)) = rotation_field(p) {
            rot_mode = mode;
            rot_deg = v;
        } else if p.to_ascii_lowercase().ends_with(".shx") {
            // `[NAME,ltypeshp.shx,…]` — the shape file reference.
            shx_file = p.to_string();
        }
    }

    Some(LtSegment::Shape {
        name,
        shx_file,
        number: 0,
        x,
        y,
        scale,
        rot_deg,
        rot_mode,
    })
}

/// A `R=` / `A=` / `U=` rotation field: its mode and angle in degrees.
fn rotation_field(part: &str) -> Option<(LtRotation, f32)> {
    let (key, value) = part.split_once('=')?;
    let mode = match key.trim() {
        "r" | "R" => LtRotation::Relative,
        "a" | "A" => LtRotation::Absolute,
        "u" | "U" => LtRotation::Upright,
        _ => return None,
    };
    Some((mode, value.trim().parse().unwrap_or(0.0)))
}

/// Parse `"TEXT",STYLE,x=v,y=v,s=v,r=v` into an `LtSegment::Text`.
fn parse_text_element(inner: &str) -> Option<LtSegment> {
    // Find the closing quote.
    let rest = inner.strip_prefix('"')?;
    let end = rest.find('"')?;
    let text = rest[..end].to_string();
    let after = rest[end + 1..].trim().trim_start_matches(',');

    let mut parts = after.split(',');
    let style = parts
        .next()
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let style = if style.is_empty() {
        "Standard".to_string()
    } else {
        style
    };

    let mut x = 0.0f32;
    let mut y = 0.0f32;
    let mut scale = 1.0f32;
    let mut rot_deg = 0.0f32;
    let mut rot_mode = LtRotation::Relative;

    for part in parts {
        let p = part.trim();
        if let Some(v) = p.strip_prefix("x=").or_else(|| p.strip_prefix("X=")) {
            x = v.parse().unwrap_or(0.0);
        } else if let Some(v) = p.strip_prefix("y=").or_else(|| p.strip_prefix("Y=")) {
            y = v.parse().unwrap_or(0.0);
        } else if let Some(v) = p.strip_prefix("s=").or_else(|| p.strip_prefix("S=")) {
            scale = v.parse().unwrap_or(1.0);
        } else if let Some((mode, v)) = rotation_field(p) {
            rot_mode = mode;
            rot_deg = v;
        }
    }

    Some(LtSegment::Text {
        text,
        style,
        x,
        y,
        scale,
        rot_deg,
        rot_mode,
    })
}

fn push_lt_segment(token: &str, out: &mut Vec<LtSegment>) {
    let t = token.trim();
    if t.is_empty() {
        return;
    }
    if let Ok(v) = t.parse::<f32>() {
        let seg = if v > 0.0 {
            LtSegment::Dash(v)
        } else if v < 0.0 {
            LtSegment::Space(v.abs())
        } else {
            LtSegment::Dot
        };
        out.push(seg);
    }
}

#[cfg(test)]
mod header_tests {
    use super::{parse, populate_document_from_source};
    use document::Document;

    #[test]
    fn a_simple_drawing_linetype_masks_the_complex_catalog_entry() {
        let mut doc = Document::new();
        assert!(super::resolve_complex_lt(&doc, "gas_line").is_some());
        populate_document_from_source(&mut doc, "*GAS_LINE,local\nA,2,-1\n", None);
        assert!(super::resolve_complex_lt(&doc, "Gas_Line").is_none());
        assert!(super::document_lt_segments(&doc, "gas_line").is_some());
        doc.line_types.get_mut("GAS_LINE").unwrap().name = "Site|Łuk".into();
        assert!(super::resolve_complex_lt(&doc, "GAS_LINE").is_some());
        assert!(super::document_lt_segments(&doc, "site|ŁUK").is_some());
        assert!(super::document_lt_segments(&doc, "site|łuk").is_none());
    }

    /// A `.lin` header's description is optional, and without one the comma
    /// goes too: `*PLAIN` followed by its `A,` line is a whole definition.
    #[test]
    fn a_linetype_without_a_description_is_loaded() {
        let mut doc = Document::new();
        let added = populate_document_from_source(&mut doc, "*PLAIN\nA,.5,-.25\n", None);
        assert_eq!(added, 1, "the definition was dropped");
        assert!(doc.line_types.contains("PLAIN"));

        let types = parse("*PLAIN\nA,.5,-.25\n");
        assert_eq!(types[0].description, "");
        let lengths: Vec<f64> = types[0].elements.iter().map(|e| e.length).collect();
        assert_eq!(lengths, vec![0.5, -0.25]);
    }

    /// A header with a description still splits at the first comma.
    #[test]
    fn a_description_after_the_comma_is_kept() {
        let types = parse("*DASHED,Dashed __ __\nA,.5,-.25\n");
        assert_eq!(types[0].name, "DASHED");
        assert_eq!(types[0].description, "Dashed __ __");
    }
}

#[cfg(test)]
mod rotation_tests {
    use super::{parse_text_element, LtRotation, LtSegment};

    #[test]
    fn rotation_fields_keep_their_mode() {
        for (field, mode, deg) in [
            ("R=10", LtRotation::Relative, 10.0),
            ("a=45", LtRotation::Absolute, 45.0),
            ("U=0.0", LtRotation::Upright, 0.0),
        ] {
            let inner = format!("\"GAS\",STANDARD,S=.1,{field},X=-0.1,Y=-.05");
            let Some(LtSegment::Text {
                rot_mode, rot_deg, ..
            }) = parse_text_element(&inner)
            else {
                panic!("{inner} did not parse");
            };
            assert_eq!((rot_mode, rot_deg), (mode, deg), "{inner}");
        }
    }
}

#[cfg(test)]
mod shape_file_tests {
    use super::{document_complex_lt, populate_document_from_source, LtSegment};
    use document::tables::linetype::{
        LineType, LineTypeComplexContent, LineTypeComplexData, LineTypeElement,
    };
    use document::tables::TextStyle;
    use document::Document;

    /// A `.lin` shape from its own shape file (not one of the bundled
    /// substitutes) loads with the shape it names, the file found next to
    /// the `.lin` whatever its letter case (#1982).
    #[test]
    fn a_shape_from_the_lin_folder_is_loaded() {
        let dir = std::env::temp_dir().join(format!("ocs-lin-shx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // `shapes 1.0`: first, last, count, then (number, length) and the
        // data — NUL-terminated name, one unit vector east, end.
        let mut shx = b"shapes 1.0\r\n\x1a".to_vec();
        for word in [7u16, 7, 1, 7, 7] {
            shx.extend_from_slice(&word.to_le_bytes());
        }
        shx.extend_from_slice(b"TICK\0\x10\0");
        std::fs::write(dir.join("tst.shx"), shx).unwrap();

        let mut doc = Document::new();
        let source = "*TICKS,ticks\nA,1,[TICK,TST.SHX,s=.5],-1\n";
        populate_document_from_source(&mut doc, source, Some(&dir));
        let lt = document_complex_lt(&doc, "TICKS").expect("the shape was dropped");
        let shape = lt.segments.iter().find_map(|s| match s {
            LtSegment::Shape {
                number, shx_file, ..
            } => Some((*number, shx_file.clone())),
            _ => None,
        });
        let _ = std::fs::remove_dir_all(&dir);
        let (number, file) = shape.expect("no shape segment");
        assert_eq!(number, 7);
        assert!(file.to_ascii_lowercase().ends_with("tst.shx"), "{file}");
    }

    /// A document linetype uses the same case-insensitive sibling lookup as a
    /// `.lin` catalog (#2804's `NLCS.SHX` reference and `NLCS.shx` file).
    #[test]
    fn a_document_shape_is_found_next_to_the_drawing_in_any_letter_case() {
        let dir = std::env::temp_dir().join(format!("ocs-dwg-lt-shx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("NLCS.shx"), b"shape file").unwrap();

        let mut doc = Document::new();
        doc.source_path = Some(dir.join("drawing.dwg").to_string_lossy().into_owned());
        let mut style = TextStyle::new("");
        style.handle = doc.allocate_handle();
        style.is_shape_file = true;
        style.font_file = "NLCS.SHX".into();
        let style_handle = style.handle;
        doc.text_styles.add(style).unwrap();
        let mut lt = LineType::new("XX-WERKGRENS");
        lt.handle = doc.allocate_handle();
        lt.add_element(LineTypeElement {
            length: 0.0,
            complex: Some(LineTypeComplexData {
                content: LineTypeComplexContent::Shape { shape_number: 137 },
                style_handle,
                scale: 0.5,
                ..Default::default()
            }),
        });
        lt.add_element(LineTypeElement::space(30.0));
        doc.line_types.add(lt).unwrap();

        let lt = document_complex_lt(&doc, "XX-WERKGRENS").expect("complex linetype");
        let file = lt.segments.iter().find_map(|segment| match segment {
            LtSegment::Shape { shx_file, .. } => Some(shx_file.clone()),
            _ => None,
        });
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            file.as_ref()
                .is_some_and(|file| file.to_ascii_lowercase().ends_with("nlcs.shx")),
            "{file:?}"
        );
    }
}
