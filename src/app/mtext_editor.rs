// In-place MText editor: formatting toolbar + multi-line text area with a
// live viewport preview. Opened by the MTEXT command (new text) or by
// DDEDIT / double-click on an existing MText. The text area holds the raw
// MText value (plain text plus DXF inline format codes the toolbar inserts);
// the real entity is re-tessellated into the scene's preview wires on every
// change so the user sees the actual drawing result while typing.

use document::entities::mtext::AttachmentPoint;
use document::entities::mtext_format::{
    parse_mtext, MTextDocument, MTextFont, MTextParagraph, MTextSpan, ParagraphProperties,
    SpanProperties, StackingData, StackingType,
};
use document::types::Vector3;
use document::{EntityType, Handle, MText};
use glam::DVec3;
use iced::widget::text_editor;
pub use crate::ui::messages::{EditorMenu, MTextFmt, ParaAlign, ParaNumber};

use crate::ui::window::mtext_dialogs::typed;

mod entity_options;
// Lossless index of the raw MTEXT source and the source patches every
// editing command goes through.
mod raw_adapter;
mod raw_clear;
mod raw_commit;
mod raw_edit;
mod raw_field;
mod raw_geometry;
mod raw_list;
pub(crate) mod context_menu;
mod raw_paragraph_codes;
pub(crate) mod prefs;
mod raw_tools;
pub(crate) mod import_text;
mod tool_dialogs;
pub(in crate::app) use raw_tools::ClearMode;
mod ribbon;
mod dialogs;
mod raw_operations;
mod raw_span;
mod raw_stack;
mod raw_style;
mod style_from;
pub(in crate::app) use raw_edit::FormatState;
pub(in crate::app) use raw_field::locates_fields;
#[cfg(test)]
pub(in crate::app) use raw_field::operand_ranges;
pub(in crate::app) use raw_list::ListKind;
pub(in crate::app) use raw_stack::{FractionPart, Script};
pub(in crate::app) use raw_style::{sets_whole_text, ValueOrigin};
pub(in crate::app) use style_from::NEW_STYLE_NAME_ID;

/// `pick_list`-friendly wrapper for the 9 attachment points.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct JustifyChoice(pub AttachmentPoint);

impl JustifyChoice {
    pub const ALL: [JustifyChoice; 9] = [
        JustifyChoice(AttachmentPoint::TopLeft),
        JustifyChoice(AttachmentPoint::TopCenter),
        JustifyChoice(AttachmentPoint::TopRight),
        JustifyChoice(AttachmentPoint::MiddleLeft),
        JustifyChoice(AttachmentPoint::MiddleCenter),
        JustifyChoice(AttachmentPoint::MiddleRight),
        JustifyChoice(AttachmentPoint::BottomLeft),
        JustifyChoice(AttachmentPoint::BottomCenter),
        JustifyChoice(AttachmentPoint::BottomRight),
    ];
}

impl std::fmt::Display for JustifyChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self.0 {
            AttachmentPoint::TopLeft => "Top Left",
            AttachmentPoint::TopCenter => "Top Center",
            AttachmentPoint::TopRight => "Top Right",
            AttachmentPoint::MiddleLeft => "Middle Left",
            AttachmentPoint::MiddleCenter => "Middle Center",
            AttachmentPoint::MiddleRight => "Middle Right",
            AttachmentPoint::BottomLeft => "Bottom Left",
            AttachmentPoint::BottomCenter => "Bottom Center",
            AttachmentPoint::BottomRight => "Bottom Right",
        };
        f.write_str(s)
    }
}

/// Live state of the open MText editor. Absent (`None`) when no editor is up.
pub struct MTextEditorState {
    pub(super) suspends_ortho: bool,
    /// Which editor this is: each one opens with a new number, so a file
    /// read for an earlier editor does not go into this one.
    pub(super) opened: u64,
    /// World insertion point (WCS, same convention the committed entity uses).
    pub pos: DVec3,
    /// How far `pos` went since the editor opened, for the box to stay in its
    /// place under another attachment point.
    pub(super) moved: DVec3,
    /// The editable text buffer (raw value with inline codes).
    pub content: text_editor::Content,
    /// Structured mirror of `content`, parsed via document `parse_mtext` — the
    /// target authority for the editor. Phase 1: passive mirror kept in sync on
    /// every rebuild, cross-checked against the rendered glyph boxes; later
    /// phases make it the source of truth and delete the raw-string path.
    pub doc: MTextDocument,
    /// Text height, edited as a string so partial input is allowed.
    pub height: String,
    /// The height the editor opened with, saved exactly until the field is
    /// edited, never re-read from the field's rounded text.
    pub(super) height_opened: f64,
    pub(super) height_dirty: bool,
    /// Text style name (entity field).
    pub style: String,
    /// The object font: the `\f`/`\F` that opens the source ("" = the style's).
    pub font: String,
    /// Global colour ACI (256 = ByLayer) applied via a leading `\C<aci>;`.
    pub color_aci: u16,
    /// Global oblique angle and char spacing — leading `\Q`/`\T`.
    pub oblique: String,
    pub char_space: String,
    /// The width the text draws with: the style's width times the `\W` that
    /// opens the source. Kept as typed, so partial input is allowed.
    pub width: String,
    /// What the current text style supplies where the source sets nothing.
    pub object_style: raw_style::ObjectStyle,
    /// The object colour set in the editor; `None` keeps the entity's own.
    pub object_color: Option<document::types::Color>,
    /// Tessellated strokes of the current text, drawn in the editor's own
    /// preview area (NOT on the drawing canvas).
    pub preview_wires: Vec<WireModel>,
    /// Paragraph attachment / justification (entity field).
    pub attachment: AttachmentPoint,
    /// Line spacing factor (entity field).
    pub line_spacing: f64,
    /// Whether the spacing is at least the factor or exactly it (entity
    /// field of an MTEXT and of a multileader's text).
    pub line_spacing_style: document::entities::LineSpacingStyle,
    /// The spacing factor as typed while it is not a valid factor yet.
    pub line_spacing_draft: Option<String>,
    /// Object rotation in degrees, kept as typed so partial input is allowed.
    pub rotation: String,
    /// The rotation field was edited; until then the opened angle is kept
    /// exactly, never re-derived from the field's rounded degrees.
    pub(super) rotation_dirty: bool,
    /// A new text's working plane is the drawing's XY plane.
    pub(super) rotation_plane_supported: bool,
    /// The angle (radians) a text without an MTEXT original is drawn at: a
    /// multileader's label, so the editor shows it as it shows in the
    /// drawing. Zero for a new text.
    pub(super) opened_rotation: f64,
    /// The directions in the drawing that angle goes by, along the text's X and
    /// Y: those of its plane, or of the working plane a new text is written in.
    pub(super) axes: [DVec3; 2],
    /// Fixed MText box width (drawing units). The text wraps within this —
    /// it is NOT derived from the typed content, so adding characters wraps
    /// to the next line instead of stretching the box into one long line.
    pub rect_width: f64,
    /// The width was set by the MTEXT command's box (or its Width option):
    /// the editor keeps it instead of fitting its own size.
    pub keep_width: bool,
    /// A multileader's label: without a width it is edited unwrapped, as the
    /// drawing shows it, and the frame hugs the text.
    pub hug_text: bool,
    /// The box width as typed in the status bar while it is not a valid
    /// width yet; `None` shows `rect_width` itself.
    pub rect_width_draft: Option<String>,
    /// A ruler drag is under way: the whole drag is one undo step.
    pub(super) box_dragging: bool,
    pub(super) height_dragging: bool,
    pub rect_height: String,
    pub annotative: bool,
    pub column_type: i16,
    pub column_count: String,
    pub column_auto_height: bool,
    pub column_flow_reversed: bool,
    pub column_width: String,
    pub column_gutter: String,
    pub paragraph_first_indent: String,
    pub paragraph_left_indent: String,
    pub paragraph_right_indent: String,
    pub paragraph_space_before: String,
    pub paragraph_space_after: String,
    pub find_text: String,
    pub replace_text: String,
    undo: Vec<raw_commit::EditorSnapshot>,
    redo: Vec<raw_commit::EditorSnapshot>,
    /// `Some` when editing an existing entity; `None` for a fresh MText.
    pub editing: Option<Handle>,
    /// The undo run of the command that made `editing` and opened this
    /// editor as it ended: the text this editor commits joins that run.
    pub(super) joins_run: Option<u64>,
    /// When true the panel shows the rendered preview; when false the raw
    /// code/text input. Toggled so the two never stack.
    pub show_preview: bool,
    /// The colour list that is open.
    pub color_list_open: Option<crate::ui::messages::MTextColorList>,
    /// The toolbar font picker.
    pub font_picker: crate::ui::font_picker::FontPickerState,
    /// The open toolbar menu.
    pub menu: Option<EditorMenu>,
    /// The Background menu's mask while it differs from the stored one.
    pub mask_draft: Option<entity_options::MaskDraft>,
    /// The Position menu's direction while it differs from the stored one.
    pub direction: Option<document::entities::DrawingDirection>,
    /// The native FIELDs of the edited MTEXT, located in its value: the
    /// text around them is edited, their own text is not.
    pub(super) field_host: Option<raw_field::FieldHost>,
    /// The fields inside a table formula cell's shown formula, as editor
    /// cell ranges (`None` once an edit touched one), with the text they
    /// were placed in.
    pub(super) cell_operands: Vec<(
        Option<std::ops::Range<usize>>,
        crate::entities::table::FormulaOperand,
    )>,
    pub(super) cell_operands_text: String,
    /// The Fraction panel's parts while it is open.
    pub fraction: Option<raw_stack::FractionDraft>,
    /// The name typed for a new style from the selection.
    pub new_style_name: String,
    /// B / I / U / overline / S switched with nothing selected, for the
    /// next typed text. Any caret move or new selection drops it.
    pub(super) typing_format: raw_edit::TypingFormat,
    /// Per-visible-character boxes (world XY, world_offset already removed) for
    /// click-to-select in the preview, and the current selection as a visible-
    /// character range `[start, end)`.
    pub glyph_boxes: Vec<crate::entities::text_support::GlyphBox>,
    pub sel: Option<(usize, usize)>,
    /// A height / oblique / width / tracking field typed while text is
    /// selected: it styles the selection, not the whole text, so it is shown
    /// from here for as long as that selection stands (#2194).
    pub span_input: Option<((usize, usize), &'static str, String)>,
    /// Anchor offset for an in-progress drag selection.
    pub sel_anchor: usize,
    /// Text caret as a visible-character offset (0..=count). Used for typing
    /// directly into the preview.
    pub caret: usize,
    /// Blink phase — the caret is drawn only when true; reset to true on any
    /// edit/caret move so it's solid right after activity.
    pub caret_blink_on: bool,
    /// Canvas-space anchor where the toolbar + text area are drawn (the
    /// insertion-point click position).
    pub screen_anchor: iced::Point,
    /// Displacement and pointer state of the floating formatting bar.
    pub toolbar_offset: iced::Vector,
    pub toolbar_drag_last: Option<iced::Point>,
    pub toolbar_dragging: bool,
    /// The entity as it was opened, when editing an existing MText. `build_mtext`
    /// starts from this so every field the toolbar doesn't touch — columns,
    /// rotation, normal, background fill, defined height, annotative flag —
    /// survives the edit instead of resetting to `MText::default()`. `None` for
    /// a freshly created MText, which has nothing to preserve.
    pub original: Option<MText>,
    /// Tab owning the existing MTEXT hidden while its draft is displayed.
    pub(super) hidden_source_tab: Option<u64>,
    /// The ruler above the text shows (Text Editor > Options > Ruler).
    pub ruler: bool,
    /// Letters typed come in upper case (Text Editor > Tools > All CAPS).
    pub auto_caps: bool,
    /// Match is on: the formatting each pointer selection takes.
    pub matching: Option<SpanProperties>,
    /// The visible ranges of the misspelled words, and the text and
    /// dictionary they were found for.
    pub spell_marks: Vec<(usize, usize)>,
    pub(super) spell_key: String,
    /// Words Ignore All took off the marks while this text is edited.
    pub(super) spell_ignored: Vec<String>,
    /// The misspelled word the right-click menu was opened on.
    pub(super) spell_word: Option<(usize, usize)>,
    /// The tag AutoStack or an automatic list left, and whether its menu
    /// is open.
    pub smart_tag: Option<context_menu::SmartTag>,
    pub smart_tag_open: bool,
    /// The list tag's Remove ran: its Redo puts the list back.
    pub(super) list_tag_removed: bool,
    /// The right-click menu while it is open.
    pub context_menu: Option<context_menu::EditorContextMenu>,
}

impl MTextEditorState {
    pub fn new(pos: DVec3, initial: &str, height: f64, editing: Option<Handle>) -> Self {
        static OPENED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self {
            suspends_ortho: false,
            opened: OPENED.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            pos,
            content: text_editor::Content::with_text(initial),
            doc: raw_edit::parsed(initial),
            height: format!("{:.4}", height)
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string(),
            height_opened: height,
            height_dirty: false,
            style: "Standard".to_string(),
            font: String::new(),
            color_aci: 256,
            oblique: "0".to_string(),
            width: "1".to_string(),
            char_space: "0".to_string(),
            object_style: Default::default(),
            object_color: None,
            preview_wires: Vec::new(),
            show_preview: true,
            color_list_open: None,
            font_picker: Default::default(),
            menu: None,
            fraction: None,
            new_style_name: String::new(),
            field_host: None,
            cell_operands: Vec::new(),
            cell_operands_text: String::new(),
            mask_draft: None,
            direction: None,
            typing_format: Default::default(),
            glyph_boxes: Vec::new(),
            sel: None,
            span_input: None,
            sel_anchor: 0,
            caret: 0,
            caret_blink_on: true,
            attachment: AttachmentPoint::TopLeft,
            line_spacing: 1.0,
            line_spacing_style: Default::default(),
            line_spacing_draft: None,
            rotation: "0".to_string(),
            rotation_dirty: false,
            rotation_plane_supported: true,
            opened_rotation: 0.0,
            axes: [DVec3::X, DVec3::Y],
            // Default box ~20 characters wide; overwritten with the entity's
            // own width when editing an existing MText.
            rect_width: (height * 20.0).max(1.0),
            keep_width: false,
            hug_text: false,
            moved: DVec3::ZERO,
            joins_run: None,
            rect_width_draft: None,
            box_dragging: false,
            height_dragging: false,
            rect_height: "0".to_string(),
            annotative: false,
            column_type: 0,
            column_count: "2".to_string(),
            column_auto_height: false,
            column_flow_reversed: false,
            column_width: (height * 10.0).to_string(),
            column_gutter: (height * 5.0).to_string(),
            paragraph_first_indent: "0".to_string(),
            paragraph_left_indent: "0".to_string(),
            paragraph_right_indent: "0".to_string(),
            paragraph_space_before: "0".to_string(),
            paragraph_space_after: "0".to_string(),
            find_text: String::new(),
            replace_text: String::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            editing,
            screen_anchor: iced::Point::new(60.0, 90.0),
            toolbar_offset: iced::Vector::ZERO,
            toolbar_drag_last: None,
            toolbar_dragging: false,
            ruler: true,
            auto_caps: false,
            matching: None,
            spell_marks: Vec::new(),
            spell_key: String::new(),
            spell_ignored: Vec::new(),
            spell_word: None,
            smart_tag: None,
            smart_tag_open: false,
            list_tag_removed: false,
            context_menu: None,
            original: None,
            hidden_source_tab: None,
        }
    }

    /// What the `field` input shows: the value typed for the current
    /// selection, else the whole text's `base`.
    pub fn span_field<'a>(&'a self, field: &str, base: &'a str) -> &'a str {
        match &self.span_input {
            Some((sel, typed, value)) if Some(*sel) == self.sel && *typed == field => value,
            _ => base,
        }
    }

    pub fn height_value(&self) -> f64 {
        if !self.height_dirty && self.height_opened > 0.0 {
            return self.height_opened;
        }
        typed::length(&self.height)
            .filter(|h| *h > 0.0)
            .unwrap_or(0.25)
    }

    /// Pixels per drawing unit used by the editor preview. The dominant glyph
    /// height is always displayed at the same screen size; wrapping width must
    /// never participate in this calculation.
    pub(in crate::app) fn preview_scale(&self) -> f32 {
        let mut heights: Vec<f32> = self
            .glyph_boxes
            .iter()
            .filter(|b| b.xmax - b.xmin > 1e-6)
            .map(|b| b.ymax - b.ymin)
            .filter(|height| height.is_finite() && *height > 1e-6)
            .collect();
        let unit = if heights.is_empty() {
            self.height_value() as f32
        } else {
            heights.sort_by(|a, b| a.total_cmp(b));
            let (mut best_height, mut best_count, mut index) = (heights[0], 0usize, 0usize);
            while index < heights.len() {
                let mut end = index;
                while end < heights.len() && heights[end] <= heights[index] * 1.05 {
                    end += 1;
                }
                if end - index > best_count {
                    best_count = end - index;
                    best_height = heights[(index + end - 1) / 2];
                }
                index = end;
            }
            best_height
        };
        (super::view::overlay::MTEXT_PREVIEW_EM_PX / unit.max(1e-6)).clamp(1e-4, 1e6)
    }

    /// Build the MText entity from the current editor state for preview/commit.
    ///
    /// Starts from the original entity (when editing one) so fields the toolbar
    /// never exposes — columns above all, plus rotation, normal, defined height,
    /// background fill, annotative flag — round-trip untouched. Rebuilding from
    /// `MText::default()` here is what silently stripped a columnar MTEXT's
    /// columns the moment it was edited.
    pub fn build_mtext(&self) -> MText {
        let mut mt = self.original.clone().unwrap_or_default();
        mt.value = self.content.text();
        mt.insertion_point = Vector3::new(self.pos.x, self.pos.y, self.pos.z);
        mt.height = self.height_value();
        mt.rectangle_width = if self.hug_text && !self.keep_width {
            0.0
        } else {
            self.rect_width
        };
        mt.attachment_point = self.attachment;
        mt.line_spacing_factor = self.line_spacing;
        mt.line_spacing_style = self.line_spacing_style;
        mt.style = self.style.clone();
        mt.is_annotative = self.annotative;
        if let Some(color) = self.object_color {
            mt.common.color = color;
        }
        self.patch_rotation(&mut mt);
        self.apply_entity_options(&mut mt);
        let rectangle_height = typed::length(&self.rect_height).unwrap_or(0.0);
        mt.rectangle_height = (rectangle_height > 0.0).then_some(rectangle_height);
        mt.column_data.column_type = self.column_type;
        if self.column_type == 0 {
            mt.column_data.column_count = 0;
            mt.column_data.heights.clear();
        } else {
            mt.column_data.column_count = crate::entities::text_support::clamp_mtext_column_count(
                typed::count(&self.column_count)
                    .filter(|count| *count > 0)
                    .map_or(1, |count| i32::try_from(count).unwrap_or(i32::MAX)),
            );
            mt.column_data.auto_height = self.column_auto_height;
            mt.column_data.flow_reversed = self.column_flow_reversed;
            if let Some(width) = typed::length(&self.column_width) {
                if width > 0.0 {
                    mt.column_data.width = width;
                }
            }
            if let Some(gutter) = typed::length(&self.column_gutter) {
                if gutter >= 0.0 {
                    mt.column_data.gutter = gutter;
                }
            }
            // Manual columns of their own heights keep them while the column
            // settings and the box height stay as they were opened.
            let settings_kept = self.original.as_ref().is_some_and(|m| {
                m.column_data.column_type == mt.column_data.column_type
                    && m.column_data.column_count == mt.column_data.column_count
                    && m.column_data.auto_height == mt.column_data.auto_height
                    && m.rectangle_height == mt.rectangle_height
            });
            if !self.column_auto_height && rectangle_height > 0.0 && !settings_kept {
                mt.column_data.heights =
                    vec![rectangle_height; mt.column_data.column_count as usize];
            }
            // Without a width the text keeps a column only if it was given one.
            let width = mt.rectangle_width;
            let column = self.original.as_ref().map(|m| m.column_data.width);
            if width > 0.0 || column == Some(mt.column_data.width) {
                crate::entities::mtext::set_width(&mut mt, width);
            }
        }
        mt
    }
}

/// One editable unit in the MText editor's flat visible-index space — exactly
/// one per caret slot, replacing the raw-string `visible_spans` walker for
/// editing. The editor flattens its `doc` to a `Vec<Cell>`, splices/drains it
/// (trivial), and rebuilds a structured `MTextDocument`; the flat index IS the
/// caret index, so caret/selection stay verbatim.
#[derive(Clone, Debug, PartialEq)]
enum Cell {
    /// A visible character carrying its span's formatting. Tabs count as a
    /// normal char here (one slot), matching the previous caret model.
    Char(char, SpanProperties),
    /// A paragraph break, carrying the paragraph properties (alignment,
    /// indents…) of the paragraph it opens, so they survive an edit round-trip.
    /// The `bool` is `starts_column`: `true` for a `\N` column break, `false`
    /// for a plain `\P`. Without it every edit flattens `\N` to `\P` and a
    /// columnar MTEXT loses its columns on the first keystroke.
    Break(ParagraphProperties, bool),
    /// One flattened glyph of a stacking (`\S`) span, kept atomic: continuation
    /// cells (`head=false`) extend the run begun by a `head=true` one, and edits
    /// never split a run.
    Stack {
        data: StackingData,
        props: SpanProperties,
        head: bool,
    },
}

/// The flattened `num<sep>den` glyphs of a stacking span, in reading order.
fn flatten_stack(st: &StackingData) -> String {
    let sep = match st.stacking_type {
        StackingType::Limit => '^',
        StackingType::Diagonal => '#',
        StackingType::Horizontal => '/',
        StackingType::Decimal => '~',
    };
    let mut flat = st.numerator.clone();
    if !st.denominator.is_empty() {
        flat.push(sep);
        flat.push_str(&st.denominator);
    }
    flat
}

/// Flatten a document into one cell per visible slot (same order + count as the
/// layout's glyph boxes). This is the editor's caret index space. The first
/// paragraph's properties are the implicit para-0 default (see [`doc_para0`]);
/// each `Break` carries the properties of the paragraph it opens.
fn doc_to_cells(doc: &MTextDocument) -> Vec<Cell> {
    let mut cells = Vec::new();
    for (pi, para) in doc.paragraphs.iter().enumerate() {
        if pi > 0 {
            cells.push(Cell::Break(para.properties.clone(), para.starts_column));
        }
        for span in &para.spans {
            if let Some(st) = &span.stacking {
                let mut head = true;
                for _ in flatten_stack(st).chars() {
                    cells.push(Cell::Stack {
                        data: st.clone(),
                        props: span.properties.clone(),
                        head,
                    });
                    head = false;
                }
            } else {
                for ch in span.text.chars() {
                    cells.push(Cell::Char(ch, span.properties.clone()));
                }
            }
        }
    }
    cells
}

/// The first paragraph's properties (the para-0 default not carried by any
/// `Break`), or the default for an empty document.
#[cfg(test)]
fn doc_para0(doc: &MTextDocument) -> ParagraphProperties {
    doc.paragraphs
        .first()
        .map(|p| p.properties.clone())
        .unwrap_or_default()
}

/// Rebuild a document from an edited cell list. Adjacent `Char` cells with equal
/// properties coalesce into one span; a `Break` starts a new paragraph carrying
/// its stored properties; a `Stack` run's head cell re-emits the stacking span.
/// `para0` supplies the first paragraph's properties.
fn cells_to_doc(para0: &ParagraphProperties, cells: &[Cell]) -> MTextDocument {
    let mut doc = MTextDocument::new();
    doc.paragraphs.clear();
    let mut para = MTextParagraph::new();
    para.properties = para0.clone();
    for cell in cells {
        match cell {
            Cell::Break(props, starts_column) => {
                doc.paragraphs
                    .push(std::mem::replace(&mut para, MTextParagraph::new()));
                para.properties = props.clone();
                para.starts_column = *starts_column;
            }
            Cell::Char(ch, props) => match para.spans.last_mut() {
                Some(s) if s.stacking.is_none() && &s.properties == props => s.text.push(*ch),
                _ => para
                    .spans
                    .push(MTextSpan::new(ch.to_string(), props.clone())),
            },
            Cell::Stack { data, props, head } => {
                if *head {
                    let mut s = MTextSpan::new(String::new(), props.clone());
                    s.stacking = Some(data.clone());
                    para.spans.push(s);
                }
            }
        }
    }
    doc.paragraphs.push(para);
    doc
}

/// Character class for double-click word selection: a word run, a whitespace
/// run, or a paragraph break (each selects a maximal same-class run).
#[derive(PartialEq)]
enum Class {
    Word,
    Space,
    Break,
}

fn cell_class(c: &Cell) -> Class {
    match c {
        Cell::Break(..) => Class::Break,
        Cell::Char(ch, _) if ch.is_whitespace() => Class::Space,
        // A char or an atomic stacking glyph is part of a word.
        _ => Class::Word,
    }
}

/// The `[start, end)` visible range of the word at flat index `off` — the
/// maximal run of the same character class around it. Used for double-click.
fn word_range(cells: &[Cell], off: usize) -> (usize, usize) {
    let n = cells.len();
    if n == 0 {
        return (0, 0);
    }
    // Reference the cell at `off`, or the one before it when past the end.
    let idx = off.min(n - 1);
    let class = cell_class(&cells[idx]);
    if class == Class::Break {
        return (idx, idx + 1);
    }
    let mut a = idx;
    while a > 0 && cell_class(&cells[a - 1]) == class {
        a -= 1;
    }
    let mut b = idx + 1;
    while b < n && cell_class(&cells[b]) == class {
        b += 1;
    }
    (a, b)
}

// ── App-side editor driver ──────────────────────────────────────────────────

use crate::scene::convert::tessellate;
use crate::scene::model::wire_model::WireModel;
use crate::ui::messages::MTextMsg;

/// Where the caret at `caret` stands: its x, as the preview draws it (the
/// leading edge of the cell after it, or the trailing edge of the cell before
/// it), the baseline of its line and the height of that cell.
fn caret_anchor(
    boxes: &[crate::entities::text_support::GlyphBox],
    caret: usize,
) -> Option<(f32, f32, f32)> {
    boxes
        .iter()
        .find(|item| item.vis == caret)
        .map(|item| {
            (
                (if item.is_rtl { item.xmax } else { item.xmin }),
                item.baseline,
                item.ymax - item.ymin,
            )
        })
        .or_else(|| {
            caret.checked_sub(1).and_then(|previous| {
                boxes.iter().find(|item| item.vis == previous).map(|item| {
                    (
                        (if item.is_rtl { item.xmin } else { item.xmax }),
                        item.baseline,
                        item.ymax - item.ymin,
                    )
                })
            })
        })
        .or_else(|| {
            boxes.first().map(|item| {
                (
                    (if item.is_rtl { item.xmax } else { item.xmin }),
                    item.baseline,
                    item.ymax - item.ymin,
                )
            })
        })
}

/// The caret at the start (`end` false) or the end of the caret's line.
fn line_edge_caret(
    boxes: &[crate::entities::text_support::GlyphBox],
    caret: usize,
    visible_count: usize,
    end: bool,
) -> usize {
    let Some((_, anchor_y, height)) = caret_anchor(boxes, caret) else {
        return caret.min(visible_count);
    };
    let line_epsilon = (height * 0.15).max(1e-5);
    let line = boxes
        .iter()
        .filter(|item| (item.baseline - anchor_y).abs() <= line_epsilon);
    let edge = if end {
        // A zero-width slot (an empty line's start) is the caret place itself.
        line.map(|item| item.vis + usize::from(item.xmax > item.xmin))
            .max()
    } else {
        line.map(|item| item.vis).min()
    };
    edge.unwrap_or(caret).min(visible_count)
}

fn vertical_caret_target(
    boxes: &[crate::entities::text_support::GlyphBox],
    caret: usize,
    visible_count: usize,
    direction: i8,
) -> usize {
    if boxes.is_empty() || direction == 0 {
        return caret.min(visible_count);
    }
    let Some((anchor_x, anchor_y, height)) = caret_anchor(boxes, caret) else {
        return caret.min(visible_count);
    };

    let sign = f32::from(direction.signum());
    let line_epsilon = (height * 0.15).max(1e-5);
    let nearest_line = boxes
        .iter()
        .filter_map(|item| {
            let distance = (item.baseline - anchor_y) * sign;
            (distance > line_epsilon).then_some(distance)
        })
        .fold(f32::INFINITY, f32::min);
    if !nearest_line.is_finite() {
        return caret.min(visible_count);
    }

    let line_tolerance = line_epsilon.max(nearest_line * 0.15);
    let mut best = (f32::INFINITY, caret.min(visible_count));
    for item in boxes {
        let distance = (item.baseline - anchor_y) * sign;
        if (distance - nearest_line).abs() > line_tolerance {
            continue;
        }
        for (x, offset) in [(item.xmin, item.vis), (item.xmax, item.vis + 1)] {
            let score = (x - anchor_x).abs();
            if score < best.0 {
                best = (score, offset.min(visible_count));
            }
        }
    }
    best.1
}

fn seed_mtext_state(state: &mut MTextEditorState, m: &MText) {
    state.attachment = m.attachment_point;
    state.line_spacing = m.line_spacing_factor;
    state.line_spacing_style = m.line_spacing_style;
    state.opened_rotation = crate::entities::mtext_plane::reading_angle(m);
    let plane = crate::entities::mtext_plane::own_plane(m).unwrap_or_default();
    state.axes = [plane.x, plane.y];
    let degrees = format!("{:.6}", state.opened_rotation.to_degrees());
    state.rotation = degrees
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string();
    state.rect_width = crate::entities::mtext::defined_width(m);
    state.rect_height = m.rectangle_height.unwrap_or(0.0).max(0.0).to_string();
    state.annotative = m.is_annotative;
    state.column_type = m.column_data.column_type;
    state.column_count =
        crate::entities::text_support::clamp_mtext_column_count(m.column_data.column_count)
            .to_string();
    state.column_auto_height = m.column_data.auto_height;
    state.column_flow_reversed = m.column_data.flow_reversed;
    state.column_width = m.column_data.width.max(0.0).to_string();
    state.column_gutter = m.column_data.gutter.max(0.0).to_string();
    if !m.style.trim().is_empty() {
        state.style = m.style.clone();
    }
    state.original = Some(m.clone());
}

impl super::OpenCADStudio {
    pub(in crate::app) fn mtext_suspends_ortho(&self) -> bool {
        self.tabs.get(self.active_tab).and_then(|tab| tab.active_cmd.as_ref())
            .is_some_and(|command| command.name() == "MTEXT")
            || self.mtext_editor.as_ref().is_some_and(|editor| editor.suspends_ortho)
    }

    pub(in crate::app) fn effective_ortho_mode(&self) -> bool {
        self.drafting_settings.ortho_mode && !self.mtext_suspends_ortho()
    }

    /// Open the in-place editor for a new (`handle = None`) or existing MText.
    /// Open the rich MText editor for a new or existing MText / MultiLeader.
    /// The committed slot is chosen by the edited entity's type.
    pub(super) fn open_mtext_editor(
        &mut self,
        pos: DVec3,
        handle: Option<Handle>,
        initial: &str,
        height: f64,
        template: Option<MText>,
    ) {
        if handle.is_some_and(|h| self.tabs[self.active_tab].scene.is_layer_locked(h)) {
            return;
        }
        if self.mtext_editor.is_some() {
            self.mtext_cancel();
        }
        let mut state = MTextEditorState::new(pos, initial, height, handle);
        if let Some(p) = self.tabs[self.active_tab]
            .scene
            .selection
            .borrow()
            .input
            .last_move_pos
        {
            state.screen_anchor = p;
        }
        // Seed attachment / line-spacing / box width from the entity being edited.
        let has_template = template.is_some();
        if let Some(h) = handle {
            match self.tabs[self.active_tab].scene.session.document.get_entity(h) {
                Some(EntityType::MText(m)) => {
                    seed_mtext_state(&mut state, m);
                    // Native fields located in the value: the text around
                    // them becomes editable, the fields stay atomic.
                    let doc = &self.tabs[self.active_tab].scene.session.document;
                    state.field_host = raw_field::FieldHost::locate(doc, h, initial);
                }
                Some(EntityType::MultiLeader(ml)) => {
                    state.line_spacing = ml.context.line_spacing_factor;
                    state.line_spacing_style = ml.context.line_spacing_style;
                    // A multileader without a width keeps none until one is set.
                    state.keep_width = ml.context.text_width > 0.0;
                    state.hug_text = true;
                    if state.keep_width {
                        state.rect_width = ml.context.text_width;
                    }
                    state.opened_rotation = crate::entities::multileader_text::reading_angle(ml);
                    let plane = crate::entities::multileader_plane::coordinates_of(ml);
                    state.axes = [plane.x, plane.y];
                    // The box grows from where the label is drawn the way its
                    // attachment point says: a right-attached one lies to its left.
                    let doc = &self.tabs[self.active_tab].scene.session.document;
                    if let Some(text) = crate::entities::multileader_text::LeaderText::stored(ml, doc) {
                        let placed = text.placed();
                        state.pos = placed.in_the_drawing([placed.insertion[0], placed.insertion[1]]);
                    }
                    state.attachment = AttachmentPoint::from(ml.context.text_attachment_point as i16);
                }
                _ => {}
            }
        } else if let Some(m) = template {
            seed_mtext_state(&mut state, &m);
            state.keep_width = m.rectangle_width > 0.0;
        } else {
            // New MText inherits the document's current text style (STYLE),
            // not the "Standard" default. See #92.
            let cur_style = self.tabs[self.active_tab]
                .scene
                .session.document
                .header
                .current_text_style_name
                .clone();
            if !cur_style.trim().is_empty() {
                state.style = cur_style;
            }
        }
        state.seed_object_values(&self.tabs[self.active_tab].scene.session.document);
        // The Font field marks a missing font before the list is opened.
        state
            .font_picker
            .refresh(&self.tabs[self.active_tab].scene.session.document, true);
        // A rotation typed for a new text turns about the working plane's Z,
        // supported only where that is the drawing's.
        if handle.is_none() && self.tabs[self.active_tab].editing_model_space() {
            let plane = self.tabs[self.active_tab].ucs_xform().working_plane();
            state.rotation_plane_supported = plane.z.abs_diff_eq(DVec3::Z, 1e-12);
            state.axes = [plane.x, plane.y];
        }
        // Render the draft instead of the original MTEXT so the original
        // doesn't show through the translucent editor or duplicate its text.
        if let Some(h) = handle.filter(|&h| matches!(
            self.tabs[self.active_tab].scene.session.document.get_entity(h), Some(EntityType::MText(_))
        )) {
            state.hidden_source_tab = Some(self.tabs[self.active_tab].id);
            self.tabs[self.active_tab].scene.set_mtext_editor_hidden(Some(h));
        }
        self.clear_navigation_hover(self.active_tab);
        self.mtext_editor = Some(state);
        self.refresh_selected_grips();
        // Open centred at the editor's natural size: it renders through the
        // shared modal frame, which `modal_offset` positions and `modal_resize`
        // grows (both draggable, so reset on open).
        self.reset_modal_geometry();
        self.rebuild_mtext_preview();
        // The preview uses a fixed on-screen text size. Therefore the initial
        // wrap width is the drawing-unit span that exactly reaches the right
        // edge of the editor, placing both ruler and slider at their maximum.
        if handle.is_none() && !has_template {
            let initial_width = self
                .mtext_editor
                .as_ref()
                .map(|ed| super::view::overlay::MTEXT_EDITOR_WRITING_WIDTH / ed.preview_scale());
            if let (Some(ed), Some(width)) = (self.mtext_editor.as_mut(), initial_width) {
                ed.rect_width = f64::from(width.max(1e-6));
            }
            self.rebuild_mtext_preview();
        }
        // Place the caret at the end so typing works without a click first.
        let end = self.mtext_vis_count();
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.caret = end;
            ed.sel = Some((end, end));
            ed.sel_anchor = end;
        }
    }

    /// Re-tessellate the current editor text into the editor's OWN preview
    /// strokes (stored on the state, drawn in the dedicated preview area —
    /// never on the drawing canvas).
    pub(super) fn rebuild_mtext_preview(&mut self) {
        let i = self.active_tab;
        let Some(ed) = self.mtext_editor.as_ref() else {
            return;
        };
        let mut mt = ed.build_mtext();
        let editor_doc = raw_edit::editor_document(&ed.content.text());
        // A trailing empty paragraph (a fresh line after Enter) is dropped by the
        // layout's parser, so it emits no caret box there and the caret would be
        // invisible on that line. Inject a space into the PREVIEW value only
        // (never committed) so the layout lays the line out and the caret gets a
        // box on it.
        if editor_doc.paragraphs.len() > 1
            && editor_doc.paragraphs.last().is_some_and(|p| {
                p.spans
                    .iter()
                    .all(|s| s.text.is_empty() && s.stacking.is_none())
            })
        {
            let at = raw_adapter::SourceIndex::new(&mt.value).tail_boundary();
            mt.value.insert(at, ' ');
        }
        // Lay the preview out at the origin, not at the entity's real insertion.
        // The panel fits the strokes to its own box and never places them on the
        // drawing, so world position is irrelevant here — and a UTM-scale
        // insertion cast to f32 (glyph boxes) or split high/low (strokes, whose
        // low half this 2-D canvas drops) garbles every glyph through
        // catastrophic cancellation. Insertion is a pure translation, so zeroing
        // it keeps the layout's shape, wrapping and alignment identical.
        mt.insertion_point = Vector3::new(0.0, 0.0, 0.0);
        // The preview reads upright: the glyph boxes the caret and the
        // selection use are laid out unrotated, so the strokes must be too.
        mt.rotation = 0.0;
        mt.dwg_x_direction = None;
        mt.normal = Vector3::new(0.0, 0.0, 1.0);
        let entity = EntityType::MText(Box::new(mt.clone()));
        let anno = 1.0;
        // The editor shows the strokes over what is really behind it: the
        // sheet in a paper layout, the model background otherwise. A text
        // being edited, or one with a colour of its own, takes the colour the
        // drawing gives it. New text and table cells take the default ink:
        // the layer they go on is not known here.
        let scene = &self.tabs[i].scene;
        let bg = scene.current_bg();
        let contrast = tessellate::text_contrast_background(&entity, bg);
        let as_cell = self.table_edit_ui.table_cell_editor.is_some();
        let is_stored = ed.editing.is_some() && ed.original.is_some();
        let has_color = !matches!(
            mt.common.color,
            document::types::Color::ByLayer | document::types::Color::ByBlock
        );
        let ink = if !as_cell && (is_stored || has_color) {
            crate::scene::view::render::render_style_for_common_viewport(
                &scene.session.document,
                &mt.common,
                scene.session.active_viewport,
            )
            .0
        } else {
            preview_ink(contrast)
        };
        let mut wires: Vec<WireModel> = crate::entities::mtext::laid_out_as_cell_text(as_cell, || crate::entities::mtext::laid_out_for_editor(|| tessellate::tessellate(
            &self.tabs[i].scene.session.document,
            ed.editing.unwrap_or(Handle::new(1)),
            &entity,
            tessellate::WireDraw {
                anno_scale: anno,
                // Editor preview draws on a 2D canvas with no SDF shader — force the
                // glyph outline strokes so the text is visible (#308).
                force_text_strokes: true,
                display_options: self.tabs[i].scene.display_settings.display_options,
                ..tessellate::WireDraw::new(ink, bg)
            },
        )));
        // Inline colour 7 (pure white or black) swaps like it does on the
        // drawing; other colours stay as authored.
        // The text swaps against its background mask when it has one; the mask,
        // which is only a fill and comes first, keeps its own colour.
        let mask = tessellate::explicit_mtext_background(&entity)
            .and_then(|_| wires.iter().position(|wire| wire.points.is_empty()));
        for (at, wire) in wires.iter_mut().enumerate() {
            if Some(at) != mask {
                wire.color = crate::scene::view::render::adapt_to_bg(wire.color, contrast);
            }
        }
        // Per-character boxes share the preview wires' absolute coordinate frame.
        let boxes = crate::entities::mtext::laid_out_as_cell_text(as_cell, || {
            crate::entities::mtext::glyph_boxes(&mt, &self.tabs[i].scene.session.document)
        });
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.preview_wires = wires;
            ed.glyph_boxes = boxes;
            // Re-sync the structured doc from the (authoritative) content — the
            // single sync point, since every edit path ends in a rebuild. It
            // keeps a final empty paragraph, so Enter at the end keeps its line.
            ed.doc = editor_doc;
        }
    }

    pub(super) fn mtext_apply_span_number(&mut self, field: &'static str, value: String) {
        // The height is a size in the drawing's unit, the oblique angle is in
        // degrees, the width and tracking are factors.
        let number = match field {
            "height" => typed::length(&value).filter(|n| *n > 0.0),
            "width" => typed::factor(&value).filter(|n| *n > 0.0),
            "oblique" => typed::degrees(&value).filter(|n| (-85.0..=85.0).contains(n)),
            "tracking" => typed::factor(&value),
            _ => None,
        };
        let has_selection = self
            .mtext_editor
            .as_ref()
            .and_then(|editor| editor.sel)
            .is_some_and(|(start, end)| start < end);
        if field == "width" && !has_selection {
            self.mtext_object_width(value);
            return;
        }
        if matches!(field, "oblique" | "tracking") && !has_selection {
            self.mtext_object_number(field, value, number);
            return;
        }
        if let Some(ed) = self.mtext_editor.as_mut() {
            // The field shows what is typed, an empty or half-typed value
            // included, with or without a selection (#2194).
            if has_selection {
                ed.span_input = ed.sel.map(|sel| (sel, field, value));
            } else if field == "height" {
                ed.record_undo();
                ed.height = value;
                ed.height_dirty = true;
            }
        }
        match (has_selection, number) {
            (true, Some(number)) => self.raw_span_number(field, number),
            _ => self.rebuild_mtext_preview(),
        }
    }

    pub(super) fn mtext_apply_paragraph_number(&mut self, field: ParaNumber, value: String) {
        // The text stores indents and spacing in text heights: a factor. The
        // Paragraph window turns its distances into heights before it calls.
        let Some(number) = typed::factor(&value) else {
            return;
        };
        if let Some(ed) = self.mtext_editor.as_mut() {
            match field {
                ParaNumber::FirstIndent => ed.paragraph_first_indent = value,
                ParaNumber::LeftIndent => ed.paragraph_left_indent = value,
                ParaNumber::RightIndent => ed.paragraph_right_indent = value,
                ParaNumber::SpaceBefore => ed.paragraph_space_before = value,
                ParaNumber::SpaceAfter => ed.paragraph_space_after = value,
            }
        }
        // Every paragraph the selection (or the caret) touches.
        self.raw_paragraph_number(field, number);
    }

    pub(super) fn mtext_stack_selection(&mut self) {
        self.mtext_stack();
    }

    /// Superscript (or subscript) the selection: a one-sided `^` stack.
    pub(super) fn mtext_script_selection(&mut self, superscript: bool) {
        self.mtext_script(if superscript {
            Script::Super
        } else {
            Script::Sub
        });
    }

    /// Remove the character formatting of the selection, or of the whole
    /// text without one. Paragraph settings, fractions and fields stay.
    pub(super) fn mtext_clear_formatting(&mut self) {
        self.raw_clear_formatting();
    }

    pub(super) fn mtext_find_next(&mut self) {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.find_next();
        }
    }

    pub(super) fn mtext_replace_next(&mut self) {
        let replacement = self
            .mtext_editor
            .as_ref()
            .map(|editor| editor.replace_text.clone())
            .unwrap_or_default();
        let matches = self.mtext_editor.as_ref().is_some_and(|editor| {
            let Some((start, end)) = editor.sel.filter(|(start, end)| start < end) else {
                return false;
            };
            let cells = doc_to_cells(&editor.doc);
            cells_to_doc(
                &ParagraphProperties::default(),
                &cells[start.min(cells.len())..end.min(cells.len())],
            )
            .to_plain_text()
                == editor.find_text
        });
        if matches {
            self.mtext_type(&replacement);
        }
        self.mtext_find_next();
    }

    pub(super) fn mtext_replace_all(&mut self) {
        self.raw_replace_all();
    }

    /// Toggle a character format over the preview selection, on the structured
    /// span properties. The stroke-font renderer has no true bold, so Bold
    /// switches the run to the heavier "Gothic" face; Italic applies a 15°
    /// oblique; underline / overline / strike flip the stroke flags; case
    /// rewrites the glyphs. All are true ON/OFF toggles.
    pub(super) fn mtext_apply_fmt(&mut self, kind: MTextFmt) {
        if matches!(kind, MTextFmt::Uppercase | MTextFmt::Lowercase) {
            self.raw_change_case(kind == MTextFmt::Uppercase);
            return;
        }
        let face = self.format_face();
        self.raw_format(kind, &face);
    }

    /// The face a bold run without its own font is stamped with, so the
    /// bold flag has a name to ride on and still draws the same font.
    pub(super) fn format_face(&self) -> String {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        self.mtext_editor
            .as_ref()
            .map(|ed| {
                if !ed.font.trim().is_empty() {
                    ed.font.clone()
                } else {
                    // The family, not the style's bold / italic face of it.
                    style_font_family(&ed.style, doc)
                }
            })
            .unwrap_or_default()
    }

    /// Set the alignment of every paragraph the selection (or caret) touches.
    pub(super) fn mtext_apply_align(&mut self, align: ParaAlign) {
        self.raw_align(align);
    }

    // ── Caret editing directly on the preview ───────────────────────────────

    /// Insert text (or replace the current selection) at the preview caret,
    /// patching the raw source in place (a line break goes in as `\P`).
    pub(super) fn mtext_type(&mut self, s: &str) {
        if let Some(ed) = self.mtext_editor.as_mut() {
            // A list tag stays while its item is typed on (measured); a
            // paragraph break or a stack's next character takes a tag away.
            if s == "\n" || !matches!(ed.smart_tag, Some(context_menu::SmartTag::List(_))) {
                ed.smart_tag = None;
            }
            ed.smart_tag_open = false;
            ed.list_tag_removed = false;
        }
        // Enter in a list item continues the list or leaves it.
        if s == "\n" && self.mtext_list_enter() {
            return;
        }
        // A tab after a marker that opens a paragraph makes a list item.
        if s == "\t" && self.mtext_list_auto() {
            return;
        }
        // All CAPS: letters typed come in upper case.
        if self.mtext_editor.as_ref().is_some_and(|ed| ed.auto_caps) {
            self.raw_type(&s.to_uppercase(), true);
        } else {
            self.raw_type(s, true);
        }
        // AutoStack: a space after `1/2` stacks it.
        if s == " " {
            self.mtext_autostack();
        }
    }

    /// Delete the selection, or the visible character before the caret.
    pub(super) fn mtext_backspace(&mut self) {
        self.raw_delete(true);
    }

    /// Delete the selection, or the visible character at the caret.
    pub(super) fn mtext_delete(&mut self) {
        self.raw_delete(false);
    }

    /// Move the caret horizontally by `delta` visible characters.
    pub(super) fn mtext_caret_move(&mut self, delta: i32, extend_selection: bool) {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.caret_move(delta, extend_selection);
        }
    }

    /// Move the caret to the visually adjacent text line while preserving its
    /// horizontal position as closely as the laid-out glyph boxes allow.
    pub(super) fn mtext_caret_move_vertical(&mut self, direction: i8, extend_selection: bool) {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.caret_move_vertical(direction, extend_selection);
        }
    }

    /// Home / End / Page Up / Page Down in the editor: the start or end of
    /// the caret's line, or with Ctrl (and the page keys) of the whole text.
    /// Shift extends the selection. `false` when the editor is closed or the
    /// key is another one.
    pub(in crate::app) fn mtext_navigation_key(&mut self, key: &str) -> bool {
        self.mtext_editor
            .as_mut()
            .filter(|ed| ed.show_preview)
            .is_some_and(|ed| ed.navigation_key(key))
    }

    /// Tab and the formatting keys in the editor: Tab types a tab (makes a
    /// list item, or in a table cell goes to the next cell), Ctrl+B / Ctrl+I / Ctrl+U toggle bold, italic and
    /// underline. `None` when the editor is closed or the key is another one.
    pub(in crate::app) fn mtext_editing_key(
        &mut self,
        key: &str,
    ) -> Option<iced::Task<crate::app::Message>> {
        if !self.mtext_editor.as_ref().is_some_and(|ed| ed.show_preview) {
            return None;
        }
        if key == "TAB" {
            // In a table cell Tab moves on to the next cell.
            if self.table_edit_ui.table_cell_editor.is_some() {
                return None;
            }
            if let Some(task) = self.table_cell_tab(true) {
                return Some(task);
            }
            self.mtext_type("\t");
            return Some(iced::Task::none());
        }
        let fmt = match key.strip_prefix(super::shortcuts::ACCEL)?.strip_prefix('+')? {
            "B" => MTextFmt::Bold,
            "I" => MTextFmt::Italic,
            "U" => MTextFmt::Underline,
            _ => return None,
        };
        Some(self.update(crate::app::Message::MText(MTextMsg::Fmt(fmt))))
    }

    /// Visible-character count of the current text.
    pub(super) fn mtext_vis_count(&self) -> usize {
        self.mtext_editor
            .as_ref()
            .map(|ed| doc_to_cells(&ed.doc).len())
            .unwrap_or(0)
    }

    /// Select the whole editor text (Ctrl+A / triple-click).
    pub(super) fn mtext_select_all(&mut self) {
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.typing_format = Default::default();
            let n = doc_to_cells(&ed.doc).len();
            ed.sel_anchor = 0;
            ed.sel = Some((0, n));
            ed.caret = n;
            ed.caret_blink_on = true;
        }
    }

    /// Apply a font choice: to the current selection (per-run) when there is
    /// one, otherwise to the whole text via the global font. `font` is a family
    /// name or `"[Style default]"`.
    pub(super) fn mtext_apply_font(&mut self, font: &str) {
        let default = font == "[Style default]";
        // Effective name to stamp — never empty (so bold/italic survive
        // serialization): the picked font, or the resolved style font.
        let name: String = if default {
            let doc = &self.tabs[self.active_tab].scene.session.document;
            self.mtext_editor
                .as_ref()
                .map(|ed| {
                    style_font_family(&ed.style, doc)
                })
                .unwrap_or_default()
        } else {
            font.to_string()
        };
        let has_sel = self
            .mtext_editor
            .as_ref()
            .and_then(|e| e.sel)
            .is_some_and(|(a, b)| a < b);
        if has_sel {
            self.raw_selection_font(&name);
        } else {
            self.mtext_object_font(font);
        }
    }

    /// Apply a colour from the shared Properties-style picker: to the selection
    /// (per-run) when there is one, else the whole text via the global colour.
    /// Closes the picker popup.
    pub(super) fn mtext_apply_color(&mut self, color: document::types::Color) {
        use document::types::Color as C;
        let has_sel = self
            .mtext_editor
            .as_ref()
            .and_then(|e| e.sel)
            .is_some_and(|(a, b)| a < b);
        if has_sel {
            self.raw_selection_color(color);
        } else if let Some(ed) = self.mtext_editor.as_mut().filter(|ed| {
            !self.command_line_ui.command_mtext_input && !(ed.editing.is_some() && ed.original.is_none())
        }) {
            // No selection: the MTEXT's own colour, as the Properties panel
            // sets it; the text itself is not rewritten.
            ed.record_undo();
            ed.object_color = Some(color);
        } else if self.mtext_editor.is_some() {
            // A multileader's text or command-line input has no colour of
            // its own: the whole-text colour applies (ACI only; a true
            // colour with no selection falls back to ByLayer).
            self.mtext_object_color(match color {
                C::Index(i) => i as u16,
                _ => 256,
            });
        }
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.color_list_open = None;
        }
        self.rebuild_mtext_preview();
    }

    /// Select the word at visible offset `off` (double-click); on a field,
    /// open the Field dialog on it.
    pub(super) fn mtext_select_word(&mut self, off: usize) {
        if self.mtext_edit_field_at(off) {
            return;
        }
        if let Some(ed) = self.mtext_editor.as_mut() {
            ed.typing_format = Default::default();
            let cells = doc_to_cells(&ed.doc);
            let (a, b) = word_range(&cells, off);
            ed.sel_anchor = a;
            ed.sel = Some((a, b));
            ed.caret = b;
            ed.caret_blink_on = true;
        }
    }

    /// The currently selected text as plain text (for Ctrl+C), or `None` when
    /// the selection is empty. The same characters as formatted MTEXT are
    /// kept for a paste back into the editor.
    pub(super) fn mtext_selected_text(&mut self) -> Option<String> {
        let ed = self.mtext_editor.as_ref()?;
        let (a, b) = ed.sel.filter(|&(a, b)| a < b)?;
        let cells = doc_to_cells(&ed.doc);
        let slice = cells.get(a..b.min(cells.len()))?;
        let doc = cells_to_doc(&ParagraphProperties::default(), slice);
        let plain = doc.to_plain_text();
        let text = crate::entities::mtext_source::font_files_written(doc.to_mtext_string());
        self.mtext_ui.mtext_clipboard = Some((plain.clone(), text));
        Some(plain)
    }

    /// Save & Close. See [`Self::commit_mtext_draft`].
    pub(super) fn mtext_commit(&mut self) -> bool {
        self.commit_mtext_draft(false)
    }

    /// Apply: save and keep editing the saved entity, the style-manager
    /// model. A new MText is created on the first Apply and updated in
    /// place after that, so repeated Apply never leaves duplicates.
    pub(super) fn mtext_apply(&mut self) {
        self.commit_mtext_draft(true);
    }

    /// Restore only the source hidden by this editor, even after a tab change.
    pub(super) fn restore_mtext_editor_source(&mut self) {
        let tab_id = self.mtext_editor.as_mut().and_then(|ed| ed.hidden_source_tab.take());
        if let Some(tab) = tab_id.and_then(|id| self.tabs.iter_mut().find(|tab| tab.id == id)) {
            tab.scene.set_mtext_editor_hidden(None);
        }
        if tab_id.is_some() {
            self.refresh_selected_grips();
        }
    }

    /// Drop the draft only after restoring the source in its owning tab.
    pub(in crate::app) fn close_mtext_editor(&mut self) {
        self.restore_mtext_editor_source();
        self.mtext_editor = None;
    }

    /// Discard the editor without changing the drawing.
    pub(super) fn mtext_cancel(&mut self) {
        self.close_table_cell_editor();
        self.close_mtext_editor();
        self.command_line_ui.command_mtext_input = false;
        self.pending.pending_command_editor_text = None;
        self.reset_modal_geometry();
    }
}

#[cfg(test)]
mod data_tests;
#[cfg(test)]
mod field_tests;
#[cfg(test)]
mod list_tests;
#[cfg(test)]
mod justify_tests;
#[cfg(test)]
mod mleader_inline_height_tests;
#[cfg(test)]
mod options_tests;
#[cfg(test)]
mod ribbon_tests;
#[cfg(test)]
mod rotation_tests;
#[cfg(test)]
mod stack_tests;
#[cfg(test)]
mod typed_units_tests;

/// The font family of text style `style`, as a `\f` code names it. A
/// resolved .shx font is a full path: only its file name goes in, since a
/// path's separators are not allowed there.
fn style_font_family(style: &str, doc: &document::Document) -> String {
    let font = crate::entities::text_support::resolve_text_style(style, doc).font_name;
    let family = crate::scene::text::sysfont::split_style(&font).0;
    family
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(family)
        .to_string()
}

impl MTextEditorState {
    /// Find Next: selects the next match of the find text after the caret,
    /// wrapping round to the start.
    fn find_next(&mut self) {
        let needle: Vec<char> = self.find_text.chars().collect();
        if needle.is_empty() {
            return;
        }
        let cells = doc_to_cells(&self.doc);
        let chars: Vec<Option<char>> = cells
            .iter()
            .map(|cell| match cell {
                Cell::Char(ch, _) => Some(*ch),
                Cell::Break(..) => Some('\n'),
                Cell::Stack { .. } => None,
            })
            .collect();
        if needle.len() > chars.len() {
            return;
        }
        let start = self.caret.min(chars.len());
        let last_start = chars.len() - needle.len();
        let found = (start..=last_start)
            .chain(0..start.min(last_start + 1))
            .find(|index| {
                chars[*index..*index + needle.len()]
                    .iter()
                    .zip(&needle)
                    .all(|(actual, expected)| actual == &Some(*expected))
            });
        if let Some(found) = found {
            self.sel_anchor = found;
            self.sel = Some((found, found + needle.len()));
            self.caret = found + needle.len();
            self.caret_blink_on = true;
        }
    }

    fn caret_move(&mut self, delta: i32, extend_selection: bool) {
        self.typing_format = Default::default();
        let n = doc_to_cells(&self.doc).len() as i32;
        let c = if extend_selection {
            (self.caret as i32 + delta).clamp(0, n) as usize
        } else {
            match self.sel {
                Some((start, end)) if start < end && delta < 0 => start.min(n as usize),
                Some((start, end)) if start < end && delta > 0 => end.min(n as usize),
                _ => (self.caret as i32 + delta).clamp(0, n) as usize,
            }
        };
        self.caret = c;
        if extend_selection {
            self.sel = Some((self.sel_anchor.min(c), self.sel_anchor.max(c)));
        } else {
            self.sel = Some((c, c));
            self.sel_anchor = c;
        }
        self.caret_blink_on = true;
    }

    /// Moves the caret to the visually adjacent text line, keeping its
    /// horizontal position as closely as the laid-out glyph boxes allow.
    fn caret_move_vertical(&mut self, direction: i8, extend_selection: bool) {
        self.typing_format = Default::default();
        let visible_count = doc_to_cells(&self.doc).len();
        let caret = vertical_caret_target(&self.glyph_boxes, self.caret, visible_count, direction);
        self.caret = caret;
        if extend_selection {
            self.sel = Some((self.sel_anchor.min(caret), self.sel_anchor.max(caret)));
        } else {
            self.sel = Some((caret, caret));
            self.sel_anchor = caret;
        }
        self.caret_blink_on = true;
    }

    /// Home / End / Page Up / Page Down; `false` for another key.
    fn navigation_key(&mut self, key: &str) -> bool {
        let mut parts: Vec<&str> = key.split('+').collect();
        let Some(name) = parts.pop() else {
            return false;
        };
        if parts.iter().any(|part| !matches!(*part, "SHIFT" | "CTRL")) {
            return false;
        }
        let extend_selection = parts.contains(&"SHIFT");
        let whole = parts.contains(&"CTRL");
        let visible_count = doc_to_cells(&self.doc).len();
        let caret = match name {
            "PAGEUP" => 0,
            "PAGEDOWN" => visible_count,
            "HOME" if whole => 0,
            "END" if whole => visible_count,
            "HOME" | "END" => {
                line_edge_caret(&self.glyph_boxes, self.caret, visible_count, name == "END")
            }
            _ => return false,
        };
        self.typing_format = Default::default();
        self.caret = caret;
        if extend_selection {
            self.sel = Some((self.sel_anchor.min(caret), self.sel_anchor.max(caret)));
        } else {
            self.sel = Some((caret, caret));
            self.sel_anchor = caret;
        }
        self.caret_blink_on = true;
        true
    }
}

/// The default ink of the MTEXT and table-cell editor previews against the
/// background they are drawn over: black on a light sheet (as colour 7 is
/// drawn there), the editor's light grey on a dark background.
pub(crate) fn preview_ink(bg: [f32; 4]) -> [f32; 4] {
    let luminance = 0.299 * bg[0] + 0.587 * bg[1] + 0.114 * bg[2];
    if luminance > 0.5 {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        [0.92, 0.92, 0.92, 1.0]
    }
}

#[cfg(test)]
mod cell_tests {
    use super::*;
    use document::entities::mtext_format::MTextParagraphAlignment;

    fn rt(s: &str) -> String {
        let doc = parse_mtext(s, true);
        cells_to_doc(&doc_para0(&doc), &doc_to_cells(&doc)).to_mtext_string()
    }
    fn cells_of(s: &str) -> Vec<Cell> {
        doc_to_cells(&parse_mtext(s, true))
    }

    #[test]
    fn roundtrip_idempotent() {
        for s in [
            "hello",
            "a b c",
            "one\\Ptwo",
            "a\\Pb\\Pc",
            "trailing\\P",
            "a  b",
            "\\S1/2;",
        ] {
            let once = rt(s);
            let twice = rt(&once);
            assert_eq!(
                once, twice,
                "not idempotent for {s:?}: {once:?} vs {twice:?}"
            );
        }
    }

    #[test]
    fn cell_count_matches_plain() {
        assert_eq!(cells_of("ab\\Pcd").len(), 5); // a b Break c d
                                                  // parse_mtext drops the trailing empty paragraph; the app restores it in
                                                  // rebuild() (raw.ends_with("\\P")), so this pure-parse count is 2.
        assert_eq!(cells_of("ab\\P").len(), 2);
    }

    #[test]
    fn trailing_break_survives_doc_roundtrip() {
        // A trailing Break must round-trip at the DOC level (the level the ops
        // work at) even though to_mtext_string+parse would drop it.
        let cells = vec![
            Cell::Char('a', SpanProperties::default()),
            Cell::Char('b', SpanProperties::default()),
            Cell::Break(ParagraphProperties::default(), false),
        ];
        let back = doc_to_cells(&cells_to_doc(&ParagraphProperties::default(), &cells));
        assert_eq!(back, cells);
    }

    #[test]
    fn stacking_is_atomic() {
        let cells = cells_of("\\S1/2;");
        assert_eq!(cells.len(), 3);
        assert!(matches!(cells[0], Cell::Stack { head: true, .. }));
        assert!(matches!(cells[1], Cell::Stack { head: false, .. }));
        assert!(matches!(cells[2], Cell::Stack { head: false, .. }));
    }

    fn centred_para(text: &str) -> MTextParagraph {
        let mut p = MTextParagraph::new();
        p.properties.alignment = Some(MTextParagraphAlignment::Center);
        p.spans.push(MTextSpan::plain(text));
        p
    }

    #[test]
    fn paragraph_props_survive_edit() {
        // Two paragraphs, the 2nd centre-aligned; round-trip through the cell
        // model (as every edit does) must keep the alignment.
        let mut doc = MTextDocument::new();
        doc.paragraphs.clear();
        let mut p0 = MTextParagraph::new();
        p0.spans.push(MTextSpan::plain("ab"));
        doc.paragraphs.push(p0);
        doc.paragraphs.push(centred_para("cd"));
        let cells = doc_to_cells(&doc);
        let back = cells_to_doc(&doc_para0(&doc), &cells);
        assert_eq!(
            back.paragraphs[1].properties.alignment,
            Some(MTextParagraphAlignment::Center),
            "alignment must survive the cell round-trip"
        );
    }

    #[test]
    fn word_range_selection() {
        let cells = cells_of("hello world"); // h e l l o _ w o r l d
        assert_eq!(word_range(&cells, 2), (0, 5)); // inside "hello"
        assert_eq!(word_range(&cells, 8), (6, 11)); // inside "world"
        assert_eq!(word_range(&cells, 5), (5, 6)); // the space itself
        assert_eq!(word_range(&cells, 11), (6, 11)); // past end → last word
                                                     // Double-click does not cross a paragraph break.
        let c2 = cells_of("ab\\Pcd"); // a b Break c d
        assert_eq!(word_range(&c2, 0), (0, 2)); // "ab"
        assert_eq!(word_range(&c2, 2), (2, 3)); // the break alone
        assert_eq!(word_range(&c2, 3), (3, 5)); // "cd"
    }

    // Per-selection colour/font must survive the doc → to_mtext_string → parse
    // round-trip so the renderer actually sees them.
    #[test]
    fn per_run_color_and_font_persist() {
        use document::entities::mtext_format::{MTextColor, MTextFont};
        let p = SpanProperties {
            color: Some(MTextColor::Index(1)), // red
            font: Some(MTextFont::with_flags("Arial".to_string(), true, false)), // bold Arial
            ..Default::default()
        };
        let cells = vec![Cell::Char('X', p)];
        let s = cells_to_doc(&ParagraphProperties::default(), &cells).to_mtext_string();
        let back = parse_mtext(&s, true);
        let sp = &back.paragraphs[0].spans[0];
        assert_eq!(sp.properties.color, Some(MTextColor::Index(1)));
        let f = sp.properties.font.as_ref().unwrap();
        assert_eq!(f.name, "Arial");
        assert!(f.bold);
    }
}
