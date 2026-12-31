//! JUSTIFYTEXT, SCALETEXT and TEXTALIGN: text moved, rescaled or lined up
//! without the glyphs jumping.
//!
//! Each works on the box a TEXT or MTEXT occupies ([`TextFrame`]): a TEXT has
//! the points its justifications place it by; an MTEXT spans its widest line,
//! from the top of its first one to the lowest point of the last.

use std::sync::Mutex;

use document::entities::{
    AttachmentPoint, TextHorizontalAlignment as HA, TextVerticalAlignment as VA,
};
use document::types::Vector3;
use document::{Document, EntityType, Handle};
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::entities::mtext_plane::{leveled, on_the_level};
use crate::entities::multileader_plane::{dvec, vector};
use crate::entities::single_line::PlacedLine;
use crate::entities::transform::WorkingPlane;

// ── Justification codes ────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Justify {
    Left,
    Align,
    Fit,
    Center,
    Middle,
    Right,
    TL,
    TC,
    TR,
    ML,
    MC,
    MR,
    BL,
    BC,
    BR,
}

const JUSTIFY_ALL: [Justify; 15] = [
    Justify::Left,
    Justify::Align,
    Justify::Fit,
    Justify::Center,
    Justify::Middle,
    Justify::Right,
    Justify::TL,
    Justify::TC,
    Justify::TR,
    Justify::ML,
    Justify::MC,
    Justify::MR,
    Justify::BL,
    Justify::BC,
    Justify::BR,
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Baseline,
    Top,
    Mid,
    Bottom,
    /// Middle (72 = 4): the centre of the strokes.
    Ink,
}

impl Justify {
    pub fn label(self) -> &'static str {
        match self {
            Justify::Left => "Left",
            Justify::Align => "Align",
            Justify::Fit => "Fit",
            Justify::Center => "Center",
            Justify::Middle => "Middle",
            Justify::Right => "Right",
            Justify::TL => "TL",
            Justify::TC => "TC",
            Justify::TR => "TR",
            Justify::ML => "ML",
            Justify::MC => "MC",
            Justify::MR => "MR",
            Justify::BL => "BL",
            Justify::BC => "BC",
            Justify::BR => "BR",
        }
    }

    /// The option typed (`_` / `.` prefixes and case ignored; the word
    /// options take their first letter).
    pub fn parse(word: &str) -> Option<Self> {
        let word = keyword(word);
        if word.is_empty() {
            return None;
        }
        let by_word = |full: &str| full.starts_with(word.as_str());
        Some(match word.as_str() {
            "TL" => Justify::TL,
            "TC" => Justify::TC,
            "TR" => Justify::TR,
            "ML" => Justify::ML,
            "MC" => Justify::MC,
            "MR" => Justify::MR,
            "BL" => Justify::BL,
            "BC" => Justify::BC,
            "BR" => Justify::BR,
            _ if by_word("LEFT") => Justify::Left,
            _ if by_word("ALIGN") => Justify::Align,
            _ if by_word("FIT") => Justify::Fit,
            _ if by_word("CENTER") => Justify::Center,
            _ if by_word("MIDDLE") => Justify::Middle,
            _ if by_word("RIGHT") => Justify::Right,
            _ => return None,
        })
    }

    fn column(self) -> f64 {
        match self {
            Justify::Center | Justify::Middle | Justify::TC | Justify::MC | Justify::BC => 0.5,
            Justify::Right | Justify::TR | Justify::MR | Justify::BR => 1.0,
            _ => 0.0,
        }
    }

    fn row(self) -> Row {
        match self {
            Justify::Left | Justify::Align | Justify::Fit | Justify::Center | Justify::Right => {
                Row::Baseline
            }
            Justify::Middle => Row::Ink,
            Justify::TL | Justify::TC | Justify::TR => Row::Top,
            Justify::ML | Justify::MC | Justify::MR => Row::Mid,
            Justify::BL | Justify::BC | Justify::BR => Row::Bottom,
        }
    }

    pub fn of_text(h: HA, v: VA) -> Self {
        match (h, v) {
            (HA::Aligned, _) => Justify::Align,
            (HA::Fit, _) => Justify::Fit,
            (HA::Middle, _) => Justify::Middle,
            (HA::Left, VA::Baseline) => Justify::Left,
            (HA::Center, VA::Baseline) => Justify::Center,
            (HA::Right, VA::Baseline) => Justify::Right,
            (HA::Left, VA::Top) => Justify::TL,
            (HA::Center, VA::Top) => Justify::TC,
            (HA::Right, VA::Top) => Justify::TR,
            (HA::Left, VA::Middle) => Justify::ML,
            (HA::Center, VA::Middle) => Justify::MC,
            (HA::Right, VA::Middle) => Justify::MR,
            (HA::Left, VA::Bottom) => Justify::BL,
            (HA::Center, VA::Bottom) => Justify::BC,
            (HA::Right, VA::Bottom) => Justify::BR,
        }
    }

    fn to_text(self) -> (HA, VA) {
        match self {
            Justify::Left => (HA::Left, VA::Baseline),
            Justify::Align => (HA::Aligned, VA::Baseline),
            Justify::Fit => (HA::Fit, VA::Baseline),
            Justify::Center => (HA::Center, VA::Baseline),
            Justify::Middle => (HA::Middle, VA::Baseline),
            Justify::Right => (HA::Right, VA::Baseline),
            Justify::TL => (HA::Left, VA::Top),
            Justify::TC => (HA::Center, VA::Top),
            Justify::TR => (HA::Right, VA::Top),
            Justify::ML => (HA::Left, VA::Middle),
            Justify::MC => (HA::Center, VA::Middle),
            Justify::MR => (HA::Right, VA::Middle),
            Justify::BL => (HA::Left, VA::Bottom),
            Justify::BC => (HA::Center, VA::Bottom),
            Justify::BR => (HA::Right, VA::Bottom),
        }
    }

    /// An MTEXT has no baseline codes: Left, Align and Fit take its bottom
    /// left, Center and Right its bottom centre and right, Middle its centre
    /// (measured).
    fn attachment(self) -> AttachmentPoint {
        use AttachmentPoint as A;
        match self {
            Justify::Left | Justify::Align | Justify::Fit | Justify::BL => A::BottomLeft,
            Justify::Center | Justify::BC => A::BottomCenter,
            Justify::Right | Justify::BR => A::BottomRight,
            Justify::Middle | Justify::MC => A::MiddleCenter,
            Justify::TL => A::TopLeft,
            Justify::TC => A::TopCenter,
            Justify::TR => A::TopRight,
            Justify::ML => A::MiddleLeft,
            Justify::MR => A::MiddleRight,
        }
    }

    fn of_attachment(a: AttachmentPoint) -> Self {
        use AttachmentPoint as A;
        match a {
            A::TopLeft => Justify::TL,
            A::TopCenter => Justify::TC,
            A::TopRight => Justify::TR,
            A::MiddleLeft => Justify::ML,
            A::MiddleCenter => Justify::MC,
            A::MiddleRight => Justify::MR,
            A::BottomLeft => Justify::BL,
            A::BottomCenter => Justify::BC,
            A::BottomRight => Justify::BR,
        }
    }
}

fn keyword(text: &str) -> String {
    text.trim()
        .trim_start_matches(['_', '.'])
        .to_ascii_uppercase()
}

pub fn hex(handles: &[Handle]) -> String {
    handles
        .iter()
        .map(|h| format!("{:X}", h.value()))
        .collect::<Vec<_>>()
        .join(",")
}

pub fn parse_handles(text: &str) -> Vec<Handle> {
    text.split(',')
        .filter_map(|s| u64::from_str_radix(s.trim(), 16).ok().map(Handle::new))
        .collect()
}

/// TEXT and MTEXT, the objects the three commands select.
pub fn is_text(entity: &EntityType) -> bool {
    matches!(entity, EntityType::Text(_) | EntityType::MText(_))
}

// ── The box a text occupies ────────────────────────────────────────────────

/// The box of a TEXT or an MTEXT, in its object coordinates.
pub enum TextFrame {
    /// A TEXT: the points its justifications go by.
    Line(PlacedLine),
    /// An MTEXT, in its own frame: x along the baseline, y up.
    Block {
        origin: [f64; 2],
        rotation: f64,
        left: f64,
        right: f64,
        bottom: f64,
        top: f64,
    },
}

impl TextFrame {
    pub fn of(entity: &EntityType, doc: &Document) -> Option<Self> {
        match entity {
            EntityType::Text(t) => Some(Self::Line(
                crate::entities::text::text_run_placement_at_scale(t, doc, 1.0),
            )),
            EntityType::MText(m) => {
                let level = leveled(m);
                let m = level.as_ref().map_or(&**m, |(level, _)| level);
                let [left, bottom, right, top] =
                    crate::entities::mtext::layout_of(m, doc, false).block.map(f64::from);
                Some(Self::Block {
                    origin: [m.insertion_point.x, m.insertion_point.y],
                    rotation: m.rotation,
                    left,
                    right,
                    bottom,
                    top,
                })
            }
            _ => None,
        }
    }

    /// The point justification `j` puts on this box. Align and Fit go by the far
    /// end of a TEXT's baseline.
    pub fn anchor(&self, j: Justify) -> [f64; 2] {
        match *self {
            Self::Line(ref line) => {
                let (horizontal, vertical) = j.to_text();
                line.anchor([horizontal as i16, vertical as i16])
            }
            Self::Block {
                origin,
                rotation,
                left,
                right,
                bottom,
                top,
            } => {
                let x = left + (right - left) * j.column();
                let y = match j.row() {
                    Row::Baseline | Row::Bottom => bottom,
                    Row::Mid | Row::Ink => (top + bottom) / 2.0,
                    Row::Top => top,
                };
                let (s, c) = rotation.sin_cos();
                [origin[0] + x * c - y * s, origin[1] + x * s + y * c]
            }
        }
    }
}

fn v3(p: [f64; 2], z: f64) -> Vector3 {
    Vector3::new(p[0], p[1], z)
}

/// The justification the object has now.
pub fn current_justification(entity: &EntityType) -> Option<Justify> {
    match entity {
        EntityType::Text(t) => Some(Justify::of_text(
            t.horizontal_alignment,
            t.vertical_alignment,
        )),
        EntityType::MText(m) => Some(Justify::of_attachment(m.attachment_point)),
        _ => None,
    }
}

/// MATCHPROP's text justification (finding 197): a TEXT takes the source
/// TEXT's alignment (72/73), an MTEXT the source MTEXT's attachment point
/// (71), re-anchored the way JUSTIFYTEXT does so the glyphs stay where they
/// are. Needs the document to measure the text, so it runs after
/// [`crate::entities::match_props::match_properties_kernel`]; `None` when
/// nothing changes. Not in the preview: the glyphs stay where they are.
pub fn match_text_justification(
    src: &document::EntityType,
    dst: &document::EntityType,
    doc: &document::Document,
    opts: &crate::entities::match_props::MatchOpts,
) -> Option<document::EntityType> {
    use document::EntityType as E;
    if !opts.has(crate::entities::match_props::MatchOpts::TEXT)
        || !matches!(
            (src, dst),
            (E::Text(_), E::Text(_)) | (E::MText(_), E::MText(_))
        )
    {
        return None;
    }
    let j = current_justification(src)?;
    if current_justification(dst) == Some(j) {
        return None;
    }
    justified(dst, doc, j)
}

/// `entity` justified by `j` with its glyphs where they were.
pub fn justified(entity: &EntityType, doc: &Document, j: Justify) -> Option<EntityType> {
    let frame = TextFrame::of(entity, doc)?;
    let mut out = entity.clone();
    match &mut out {
        EntityType::Text(t) => {
            let z = t.insertion_point.z;
            let (h, v) = j.to_text();
            // What its two points made of an Align or Fit text becomes its own.
            if let TextFrame::Line(placed) = &frame {
                let line = crate::entities::text::text_line(t);
                if line.has_two_points() {
                    let style = crate::entities::text_support::resolve_text_style(&t.style, doc);
                    let rotation = line.direction(&style);
                    t.rotation = rotation;
                    // Align fits the letters by their height, Fit by their width.
                    match current_justification(entity) {
                        Some(Justify::Align) => t.height = f64::from(placed.height),
                        _ => t.width_factor = f64::from(placed.width_factor.abs()),
                    }
                }
            }
            t.horizontal_alignment = h;
            t.vertical_alignment = v;
            t.insertion_point = v3(frame.anchor(Justify::Left), z);
            t.alignment_point = (j != Justify::Left).then(|| v3(frame.anchor(j), z));
        }
        EntityType::MText(m) => on_the_level(m, |m| {
            let attachment = j.attachment();
            m.insertion_point = v3(
                frame.anchor(Justify::of_attachment(attachment)),
                m.insertion_point.z,
            );
            m.attachment_point = attachment;
        }),
        _ => return None,
    }
    Some(out)
}

/// `entity` scaled by `factor` about the point justification `base` puts on
/// it (its own justification point when `None`). An MTEXT's boundary width
/// scales with it.
pub fn scaled(
    entity: &EntityType,
    doc: &Document,
    base: Option<Justify>,
    factor: f64,
) -> Option<EntityType> {
    let frame = TextFrame::of(entity, doc)?;
    let a = frame.anchor(match base.or_else(|| current_justification(entity))? {
        // Between two points: about the first.
        Justify::Align | Justify::Fit => Justify::Left,
        j => j,
    });
    let about = |p: Vector3| {
        Vector3::new(
            a[0] + (p.x - a[0]) * factor,
            a[1] + (p.y - a[1]) * factor,
            p.z,
        )
    };
    let mut out = entity.clone();
    match &mut out {
        EntityType::Text(t) => {
            t.height *= factor;
            t.insertion_point = about(t.insertion_point);
            t.alignment_point = t.alignment_point.map(about);
        }
        EntityType::MText(m) => on_the_level(m, |m| {
            m.height *= factor;
            m.rectangle_width *= factor;
            m.rectangle_height = m.rectangle_height.map(|h| h * factor);
            crate::entities::mtext_columns::scale_columns(&mut m.column_data, factor);
            m.insertion_point = about(m.insertion_point);
        }),
        _ => return None,
    }
    Some(out)
}

/// Where a point of the box of a text is in the drawing.
pub fn in_the_drawing(entity: &EntityType, [x, y]: [f64; 2]) -> Option<[f64; 2]> {
    let (normal, z) = match entity {
        EntityType::Text(t) => (t.normal, t.insertion_point.z),
        EntityType::MText(m) => {
            let level = leveled(m).map(|(level, _)| level.insertion_point);
            (m.normal, level.unwrap_or(m.insertion_point).z)
        }
        _ => return None,
    };
    let at = WorkingPlane::of_normal(dvec(normal)).to_world(DVec3::new(x, y, z));
    Some([at.x, at.y])
}

/// `entity` moved by `delta` across the drawing.
pub fn moved(entity: &EntityType, delta: [f64; 2]) -> Option<EntityType> {
    let delta = DVec3::new(delta[0], delta[1], 0.0);
    let mut out = entity.clone();
    match &mut out {
        EntityType::Text(t) => {
            // A TEXT stores its points in its object coordinates.
            let delta = WorkingPlane::of_normal(dvec(t.normal)).vector_to_local(delta);
            for point in std::iter::once(&mut t.insertion_point).chain(&mut t.alignment_point) {
                *point = vector(dvec(*point) + delta);
            }
        }
        EntityType::MText(m) => m.insertion_point = vector(dvec(m.insertion_point) + delta),
        _ => return None,
    }
    Some(out)
}

pub fn text_height(entity: &EntityType) -> Option<f64> {
    match entity {
        EntityType::Text(t) => Some(t.height),
        EntityType::MText(m) => Some(m.height),
        _ => None,
    }
}

// ── Remembered settings ────────────────────────────────────────────────────

/// SCALETEXT's base point option; JUSTIFYTEXT shares the last one chosen.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BaseOption {
    Existing,
    At(Justify),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spacing {
    Distribute,
    Set,
    CurrentVertical,
    CurrentHorizontal,
}

struct Settings {
    last_option: Option<BaseOption>,
    scale_height: Option<f64>,
    scale_factor: f64,
    align: Justify,
    spacing: Spacing,
    set_spacing: f64,
}

ocs_base::per_thread! {

    static SETTINGS: Mutex<Settings> = Mutex::new(Settings {
    last_option: None,
    scale_height: None,
    scale_factor: 2.0,
    align: Justify::Left,
    spacing: Spacing::CurrentVertical,
    set_spacing: 0.0,
});

}

fn settings() -> std::sync::MutexGuard<'static, Settings> {
    SETTINGS.with(|value| *value).lock().unwrap_or_else(|e| e.into_inner())
}

/// TEXTALIGN's alignment option.
pub fn text_align_setting() -> Justify {
    settings().align
}

fn invalid_keyword() -> CmdResult {
    CmdResult::ReportError(crate::tr!("text-edit", "invalid-keyword"))
}

fn positive_error() -> CmdResult {
    CmdResult::ReportError(crate::tr!("text-edit", "positive"))
}

fn number(text: &str) -> Option<f64> {
    crate::entities::common::parse_typed_length(text.trim()).filter(|v| v.is_finite())
}

fn options(labels: &[&'static str]) -> Vec<CmdOption> {
    labels
        .iter()
        .map(|label| {
            let keyword: String = label.chars().filter(|c| c.is_ascii_uppercase()).collect();
            let keyword = if keyword.is_empty() {
                label.to_string()
            } else {
                keyword
            };
            CmdOption::new(label, &keyword)
        })
        .collect()
}

// ── JUSTIFYTEXT ────────────────────────────────────────────────────────────

/// `Enter a justification option` for the selected text.
pub struct JustifyTextCommand {
    handles: Vec<Handle>,
    retry: bool,
}

impl JustifyTextCommand {
    pub fn new(handles: Vec<Handle>) -> Self {
        Self {
            handles,
            retry: false,
        }
    }

    fn default_option() -> Justify {
        match settings().last_option {
            Some(BaseOption::At(j)) => j,
            _ => Justify::Left,
        }
    }

    fn apply(&mut self, j: Justify) -> CmdResult {
        settings().last_option = Some(BaseOption::At(j));
        CmdResult::Dispatch(format!(
            "_JUSTIFYTEXTAPPLY {} {}",
            j.label(),
            hex(&self.handles)
        ))
    }
}

impl CadCommand for JustifyTextCommand {
    fn name(&self) -> &'static str {
        "JUSTIFYTEXT"
    }

    fn prompt(&self) -> String {
        let options = crate::tr!(
            "text-edit",
            "justify-options",
            default = Self::default_option().label()
        );
        if self.retry {
            options
        } else {
            format!("{}\n{}", crate::tr!("text-edit", "justify-title"), options)
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        JUSTIFY_ALL
            .iter()
            .map(|j| CmdOption::new(j.label(), j.label()))
            .collect()
    }

    fn input_kind(&self) -> InputKind {
        InputKind::SingleToken
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if text.trim().is_empty() {
            return Some(self.on_enter());
        }
        match Justify::parse(text) {
            Some(j) => Some(self.apply(j)),
            None => {
                self.retry = true;
                Some(invalid_keyword())
            }
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        let j = Self::default_option();
        self.apply(j)
    }
}

// ── SCALETEXT ──────────────────────────────────────────────────────────────

const SCALE_BASES: [Justify; 13] = [
    Justify::Left,
    Justify::Center,
    Justify::Middle,
    Justify::Right,
    Justify::TL,
    Justify::TC,
    Justify::TR,
    Justify::ML,
    Justify::MC,
    Justify::MR,
    Justify::BL,
    Justify::BC,
    Justify::BR,
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScaleStep {
    Base,
    Height,
    Paper,
    Match,
    Factor,
    RefLength,
    RefSecond,
    NewLength,
}

/// SCALETEXT for the selected text: base point option, then the new height
/// (model or paper), the height of another text or a scale factor.
pub struct ScaleTextCommand {
    handles: Vec<Handle>,
    step: ScaleStep,
    retry: bool,
    base: BaseOption,
    default_height: f64,
    ref_first: Option<DVec3>,
    ref_length: f64,
}

impl ScaleTextCommand {
    /// `text_size` is TEXTSIZE, the first height offered.
    pub fn new(handles: Vec<Handle>, text_size: f64) -> Self {
        let default_height = settings().scale_height.unwrap_or(text_size);
        Self {
            handles,
            step: ScaleStep::Base,
            retry: false,
            base: Self::default_base(),
            default_height,
            ref_first: None,
            ref_length: 1.0,
        }
    }

    fn default_base() -> BaseOption {
        match settings().last_option {
            Some(BaseOption::At(j)) if SCALE_BASES.contains(&j) => BaseOption::At(j),
            _ => BaseOption::Existing,
        }
    }

    fn base_label(base: BaseOption) -> &'static str {
        match base {
            BaseOption::Existing => "Existing",
            BaseOption::At(j) => j.label(),
        }
    }

    fn base_arg(&self) -> &'static str {
        Self::base_label(self.base)
    }

    fn finish(&self, mode: &str, value: f64) -> CmdResult {
        CmdResult::Dispatch(format!(
            "_SCALETEXTAPPLY {} {} {} {}",
            self.base_arg(),
            mode,
            value,
            hex(&self.handles)
        ))
    }

    fn set_height(&mut self, height: f64) -> CmdResult {
        settings().scale_height = Some(height);
        self.finish("H", height)
    }

    fn set_factor(&mut self, factor: f64) -> CmdResult {
        settings().scale_factor = factor;
        self.finish("S", factor)
    }
}

impl CadCommand for ScaleTextCommand {
    fn name(&self) -> &'static str {
        "SCALETEXT"
    }

    fn prompt(&self) -> String {
        match self.step {
            ScaleStep::Base => {
                let options = crate::tr!(
                    "text-edit",
                    "scale-base-options",
                    default = Self::base_label(Self::default_base())
                );
                if self.retry {
                    options
                } else {
                    format!(
                        "{}\n{}",
                        crate::tr!("text-edit", "scale-base-title"),
                        options
                    )
                }
            }
            ScaleStep::Height => crate::tr!(
                "text-edit",
                "scale-height",
                default = crate::entities::prompt_values::length(self.default_height)
            ),
            ScaleStep::Paper => crate::tr!(
                "text-edit",
                "scale-paper-height",
                default = crate::entities::prompt_values::length(self.default_height)
            ),
            ScaleStep::Match => crate::tr!("text-edit", "scale-match"),
            ScaleStep::Factor => crate::tr!(
                "text-edit",
                "scale-factor",
                default = crate::entities::prompt_values::decimal(settings().scale_factor)
            ),
            ScaleStep::RefLength => crate::tr!(
                "text-edit",
                "scale-reference",
                default = crate::entities::prompt_values::length(self.ref_length)
            ),
            ScaleStep::RefSecond => crate::tr!("text-edit", "second-point"),
            ScaleStep::NewLength => crate::tr!("text-edit", "scale-new-length"),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            ScaleStep::Base => std::iter::once(CmdOption::new("Existing", "E"))
                .chain(
                    SCALE_BASES
                        .iter()
                        .map(|j| CmdOption::new(j.label(), j.label())),
                )
                .collect(),
            ScaleStep::Height => options(&["Paper height", "Match object", "Scale factor"]),
            ScaleStep::Factor => options(&["Reference"]),
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            ScaleStep::Base => InputKind::SingleToken,
            _ => InputKind::Point,
        }
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn point_step_accepts_keywords(&self) -> bool {
        true
    }

    fn needs_entity_pick(&self) -> bool {
        self.step == ScaleStep::Match
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if self.step != ScaleStep::Match || handle.is_null() {
            return CmdResult::NeedPoint;
        }
        CmdResult::Dispatch(format!(
            "_SCALETEXTAPPLY {} M {:X} {}",
            self.base_arg(),
            handle.value(),
            hex(&self.handles)
        ))
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let word = keyword(text);
        if word.is_empty() {
            return Some(self.on_enter());
        }
        Some(match self.step {
            ScaleStep::Base => {
                let base = if "EXISTING".starts_with(word.as_str()) {
                    Some(BaseOption::Existing)
                } else {
                    Justify::parse(&word)
                        .filter(|j| SCALE_BASES.contains(j))
                        .map(BaseOption::At)
                };
                match base {
                    Some(base) => {
                        self.base = base;
                        settings().last_option = Some(base);
                        self.step = ScaleStep::Height;
                        CmdResult::NeedPoint
                    }
                    None => {
                        self.retry = true;
                        invalid_keyword()
                    }
                }
            }
            ScaleStep::Height | ScaleStep::Paper => match number(text) {
                Some(v) if v > 0.0 => {
                    if self.step == ScaleStep::Paper {
                        settings().scale_height = Some(v);
                        self.finish("P", v)
                    } else {
                        self.set_height(v)
                    }
                }
                Some(_) => positive_error(),
                None if self.step == ScaleStep::Height && "PAPER".starts_with(word.as_str()) => {
                    self.step = ScaleStep::Paper;
                    CmdResult::NeedPoint
                }
                None if self.step == ScaleStep::Height && "MATCH".starts_with(word.as_str()) => {
                    self.step = ScaleStep::Match;
                    CmdResult::NeedPoint
                }
                None if self.step == ScaleStep::Height && "SCALE".starts_with(word.as_str()) => {
                    self.step = ScaleStep::Factor;
                    CmdResult::NeedPoint
                }
                None => CmdResult::ReportError(crate::tr!("text-edit", "numeric-distance")),
            },
            ScaleStep::Factor => match number(text) {
                Some(v) if v > 0.0 => self.set_factor(v),
                Some(_) => positive_error(),
                None if "REFERENCE".starts_with(word.as_str()) => {
                    self.step = ScaleStep::RefLength;
                    CmdResult::NeedPoint
                }
                None => CmdResult::ReportError(crate::tr!("text-edit", "numeric-distance")),
            },
            ScaleStep::RefLength => match number(text) {
                Some(v) if v > 0.0 => {
                    self.ref_length = v;
                    self.step = ScaleStep::NewLength;
                    CmdResult::NeedPoint
                }
                Some(_) => positive_error(),
                None => CmdResult::ReportError(crate::tr!("text-edit", "numeric-distance")),
            },
            ScaleStep::NewLength => match number(text) {
                Some(v) if v > 0.0 => self.set_factor(v / self.ref_length),
                Some(_) => positive_error(),
                None => CmdResult::ReportError(crate::tr!("text-edit", "numeric-distance")),
            },
            ScaleStep::Match | ScaleStep::RefSecond => return None,
        })
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            ScaleStep::RefLength => {
                self.ref_first = Some(pt);
                self.step = ScaleStep::RefSecond;
                CmdResult::NeedPoint
            }
            ScaleStep::RefSecond => {
                let length = self.ref_first.map_or(0.0, |p| p.distance(pt));
                if length <= 1e-12 {
                    return positive_error();
                }
                self.ref_length = length;
                self.step = ScaleStep::NewLength;
                CmdResult::NeedPoint
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            ScaleStep::Base => {
                let base = Self::default_base();
                self.base = base;
                settings().last_option = Some(base);
                self.step = ScaleStep::Height;
                CmdResult::NeedPoint
            }
            ScaleStep::Height => self.set_height(self.default_height),
            ScaleStep::Paper => self.finish("P", self.default_height),
            ScaleStep::Factor => {
                let factor = settings().scale_factor;
                self.set_factor(factor)
            }
            ScaleStep::RefLength => {
                self.step = ScaleStep::NewLength;
                CmdResult::NeedPoint
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }
}

impl crate::command::EntityPickOptions for ScaleTextCommand {
    fn entity_pick_highlights_hover(&self) -> bool {
        self.step == ScaleStep::Match
    }
}

impl crate::command::DynamicInput for ScaleTextCommand {
    // The heights, the factor and the reference lengths are typed numbers:
    // one value box, committed as text, not an X/Y point.
    fn dyn_field(&self) -> crate::command::DynField {
        match self.step {
            ScaleStep::Height
            | ScaleStep::Paper
            | ScaleStep::Factor
            | ScaleStep::RefLength
            | ScaleStep::NewLength => crate::command::DynField::Scalar,
            _ => crate::command::DynField::Point,
        }
    }
    fn dyn_commit_as_text(&self) -> bool {
        self.dyn_field() == crate::command::DynField::Scalar
    }
}

/// A value the way the prompts show a default (no trailing zeros).
pub fn fmt_number(value: f64) -> String {
    let text = format!("{value:.6}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-0" {
        "0".to_string()
    } else {
        text.to_string()
    }
}

// ── TEXTALIGN ──────────────────────────────────────────────────────────────

const ALIGN_OPTIONS: [Justify; 12] = [
    Justify::Left,
    Justify::Center,
    Justify::Right,
    Justify::TL,
    Justify::TC,
    Justify::TR,
    Justify::ML,
    Justify::MC,
    Justify::MR,
    Justify::BL,
    Justify::BC,
    Justify::BR,
];

/// The corner of each text TEXTALIGN lines up: Left, Center and Right work
/// on the top of the box (measured with Left).
pub fn align_anchor(align: Justify) -> Justify {
    match align {
        Justify::Left => Justify::TL,
        Justify::Center => Justify::TC,
        Justify::Right => Justify::TR,
        other => other,
    }
}

fn spacing_label(spacing: Spacing, value: f64) -> String {
    match spacing {
        Spacing::Distribute => crate::tr!("text-edit", "spacing-distribute"),
        Spacing::Set => crate::tr!(
            "text-edit",
            "spacing-set",
            value = crate::entities::prompt_values::length(value)
        ),
        Spacing::CurrentVertical => crate::tr!("text-edit", "spacing-vertical"),
        Spacing::CurrentHorizontal => crate::tr!("text-edit", "spacing-horizontal"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AlignStep {
    Select,
    Alignment,
    Options,
    SetSpacing,
    Target,
    FirstPoint,
    SecondPoint,
    SecondOptions,
    SecondSetSpacing,
}

/// TEXTALIGN: line the selected text up on a text or along two points.
pub struct TextAlignCommand {
    step: AlignStep,
    handles: Vec<Handle>,
    target: Option<Handle>,
    first: Option<DVec3>,
}

impl TextAlignCommand {
    pub fn new() -> Self {
        Self {
            step: AlignStep::Select,
            handles: Vec::new(),
            target: None,
            first: None,
        }
    }

    /// `Current settings: Align = Left, Spacing Mode = Current Vertical`.
    pub fn current_settings() -> String {
        let s = settings();
        crate::tr!(
            "text-edit",
            "align-settings",
            align = s.align.label(),
            spacing = spacing_label(s.spacing, s.set_spacing)
        )
    }

    fn spacing_mode() -> String {
        let s = settings();
        crate::tr!(
            "text-edit",
            "align-spacing-mode",
            spacing = spacing_label(s.spacing, s.set_spacing)
        )
    }

    fn back_to_select(&mut self) -> CmdResult {
        self.step = AlignStep::Select;
        CmdResult::ReportMeasurement(Self::current_settings())
    }

    fn finish(&mut self, second: DVec3) -> CmdResult {
        let first = self.first.map(|p| [p.x, p.y]);
        let request = serde_json::json!({
            "handles": hex(&self.handles),
            "target": self.target.map(|h| format!("{:X}", h.value())),
            "first": first,
            "second": [second.x, second.y],
        });
        CmdResult::Dispatch(format!("_TEXTALIGNAPPLY {request}"))
    }

    /// The spacing option typed at `Enter an option`.
    fn spacing_option(word: &str) -> Option<Spacing> {
        if word.is_empty() {
            return None;
        }
        Some(match word {
            _ if "DISTRIBUTE".starts_with(word) => Spacing::Distribute,
            _ if "SET".starts_with(word) || "SET SPACING".starts_with(word) => Spacing::Set,
            _ if "VERTICAL".starts_with(word) || "CURRENT VERTICAL".starts_with(word) => {
                Spacing::CurrentVertical
            }
            _ if "HORIZONTAL".starts_with(word) || "CURRENT HORIZONTAL".starts_with(word) => {
                Spacing::CurrentHorizontal
            }
            _ => return None,
        })
    }

    fn after_options(&mut self) -> CmdResult {
        if self.step == AlignStep::SecondOptions || self.step == AlignStep::SecondSetSpacing {
            self.step = AlignStep::SecondPoint;
            return CmdResult::ReportMeasurement(Self::spacing_mode());
        }
        self.back_to_select()
    }
}

impl Default for TextAlignCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl CadCommand for TextAlignCommand {
    fn name(&self) -> &'static str {
        "TEXTALIGN"
    }

    fn prompt(&self) -> String {
        match self.step {
            AlignStep::Select => crate::tr!("text-edit", "align-select"),
            AlignStep::Alignment => crate::tr!(
                "text-edit",
                "align-direction",
                default = settings().align.label()
            ),
            AlignStep::Options | AlignStep::SecondOptions => {
                let s = settings();
                let default = match s.spacing {
                    Spacing::Distribute => "Distribute",
                    Spacing::Set => "Set spacing",
                    Spacing::CurrentVertical => "current Vertical",
                    Spacing::CurrentHorizontal => "current Horizontal",
                };
                crate::tr!("text-edit", "align-options", default = default)
            }
            AlignStep::SetSpacing | AlignStep::SecondSetSpacing => crate::tr!(
                "text-edit",
                "align-set-spacing",
                default = crate::entities::prompt_values::length(settings().set_spacing)
            ),
            AlignStep::Target => crate::tr!("text-edit", "align-target"),
            AlignStep::FirstPoint => crate::tr!("text-edit", "align-first-point"),
            AlignStep::SecondPoint => crate::tr!("text-edit", "align-second-point"),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            AlignStep::Select => vec![
                CmdOption::new("alIgnment", "I"),
                CmdOption::new("Options", "O"),
            ],
            AlignStep::Alignment => ALIGN_OPTIONS
                .iter()
                .map(|j| CmdOption::new(j.label(), j.label()))
                .collect(),
            AlignStep::Options | AlignStep::SecondOptions => vec![
                CmdOption::new("Distribute", "D"),
                CmdOption::new("Set spacing", "S"),
                CmdOption::new("current Vertical", "V"),
                CmdOption::new("current Horizontal", "H"),
            ],
            AlignStep::Target => vec![CmdOption::new("Point", "P")],
            AlignStep::SecondPoint => vec![CmdOption::new("Options", "O")],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            AlignStep::Alignment | AlignStep::Options | AlignStep::SecondOptions => {
                InputKind::SingleToken
            }
            _ => InputKind::Point,
        }
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn point_step_accepts_keywords(&self) -> bool {
        true
    }

    fn needs_entity_pick(&self) -> bool {
        self.step == AlignStep::Target
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if self.step != AlignStep::Target || handle.is_null() {
            return CmdResult::NeedPoint;
        }
        self.target = Some(handle);
        self.step = AlignStep::SecondPoint;
        CmdResult::ReportMeasurement(Self::spacing_mode())
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let word = keyword(text);
        if word.is_empty() {
            return Some(self.on_enter());
        }
        Some(match self.step {
            AlignStep::Select => match word.as_str() {
                "I" | "ALIGNMENT" => {
                    self.step = AlignStep::Alignment;
                    CmdResult::NeedPoint
                }
                _ if "OPTIONS".starts_with(word.as_str()) => {
                    self.step = AlignStep::Options;
                    CmdResult::NeedPoint
                }
                _ => return None,
            },
            AlignStep::Alignment => {
                match Justify::parse(&word).filter(|j| ALIGN_OPTIONS.contains(j)) {
                    Some(j) => {
                        settings().align = j;
                        self.back_to_select()
                    }
                    None => invalid_keyword(),
                }
            }
            AlignStep::Options | AlignStep::SecondOptions => match Self::spacing_option(&word) {
                Some(Spacing::Set) => {
                    self.step = if self.step == AlignStep::Options {
                        AlignStep::SetSpacing
                    } else {
                        AlignStep::SecondSetSpacing
                    };
                    CmdResult::NeedPoint
                }
                Some(spacing) => {
                    settings().spacing = spacing;
                    self.after_options()
                }
                None => invalid_keyword(),
            },
            AlignStep::SetSpacing | AlignStep::SecondSetSpacing => match number(text) {
                Some(v) if v >= 0.0 => {
                    let mut s = settings();
                    s.spacing = Spacing::Set;
                    s.set_spacing = v;
                    drop(s);
                    self.after_options()
                }
                _ => CmdResult::ReportError(crate::tr!("text-edit", "numeric-distance")),
            },
            AlignStep::Target if "POINT".starts_with(word.as_str()) => {
                self.step = AlignStep::FirstPoint;
                CmdResult::NeedPoint
            }
            AlignStep::SecondPoint if "OPTIONS".starts_with(word.as_str()) => {
                self.step = AlignStep::SecondOptions;
                CmdResult::NeedPoint
            }
            _ => return None,
        })
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            AlignStep::FirstPoint => {
                self.first = Some(pt);
                self.step = AlignStep::SecondPoint;
                CmdResult::ReportMeasurement(Self::spacing_mode())
            }
            AlignStep::SecondPoint => self.finish(pt),
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            AlignStep::Select if self.handles.is_empty() => CmdResult::Cancel,
            AlignStep::Select => {
                self.step = AlignStep::Target;
                CmdResult::NeedPoint
            }
            AlignStep::Alignment => self.back_to_select(),
            AlignStep::Options | AlignStep::SecondOptions => self.after_options(),
            AlignStep::SetSpacing | AlignStep::SecondSetSpacing => {
                settings().spacing = Spacing::Set;
                self.after_options()
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for TextAlignCommand {
    fn is_selection_gathering(&self) -> bool {
        self.step == AlignStep::Select
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        if self.step == AlignStep::Select {
            self.handles = handles;
        }
        CmdResult::NeedPoint
    }
}

impl crate::command::EntityPickOptions for TextAlignCommand {
    fn entity_pick_highlights_hover(&self) -> bool {
        self.step == AlignStep::Target
    }
}

impl crate::command::SelectionOptions for TextAlignCommand {
    fn selection_entity_filter(&self) -> Option<fn(&EntityType) -> bool> {
        Some(is_text)
    }
}

/// Where TEXTALIGN puts each anchor, in the order of `anchors` (each the
/// anchor point and the box's width and height): along the line from
/// `first` towards `second`.
pub fn align_positions(
    anchors: &[([f64; 2], f64, f64)],
    first: [f64; 2],
    second: [f64; 2],
) -> Vec<[f64; 2]> {
    let s = settings();
    let (spacing, gap) = (s.spacing, s.set_spacing);
    drop(s);
    let d = [second[0] - first[0], second[1] - first[1]];
    let len = d[0].hypot(d[1]);
    let u = if len > 1e-12 {
        [d[0] / len, d[1] / len]
    } else {
        [0.0, -1.0]
    };
    let project = |p: [f64; 2]| {
        let t = (p[0] - first[0]) * u[0] + (p[1] - first[1]) * u[1];
        [first[0] + u[0] * t, first[1] + u[1] * t]
    };
    // The texts in their order along the line.
    let mut order: Vec<usize> = (0..anchors.len()).collect();
    let along = |p: [f64; 2]| (p[0] - first[0]) * u[0] + (p[1] - first[1]) * u[1];
    order.sort_by(|&a, &b| along(anchors[a].0).total_cmp(&along(anchors[b].0)));
    let mut out = vec![[0.0; 2]; anchors.len()];
    match spacing {
        Spacing::CurrentVertical | Spacing::CurrentHorizontal => {
            for (k, (p, _, _)) in anchors.iter().enumerate() {
                out[k] = if spacing == Spacing::CurrentVertical && d[1].abs() > 1e-12 {
                    [first[0] + d[0] * (p[1] - first[1]) / d[1], p[1]]
                } else if spacing == Spacing::CurrentHorizontal && d[0].abs() > 1e-12 {
                    [p[0], first[1] + d[1] * (p[0] - first[0]) / d[0]]
                } else {
                    project(*p)
                };
            }
        }
        Spacing::Distribute => {
            let n = order.len();
            for (rank, &k) in order.iter().enumerate() {
                let t = if n > 1 {
                    rank as f64 / (n - 1) as f64
                } else {
                    0.0
                };
                out[k] = [first[0] + d[0] * t, first[1] + d[1] * t];
            }
        }
        Spacing::Set => {
            // Each box follows the previous one with `gap` between them,
            // measured across the boxes along the line's main axis.
            let vertical = u[1].abs() >= u[0].abs();
            let mut at = first;
            for &k in &order {
                out[k] = at;
                let (_, w, h) = anchors[k];
                let step = if vertical {
                    (h + gap) / u[1].abs()
                } else {
                    (w + gap) / u[0].abs()
                };
                at = [at[0] + u[0] * step, at[1] + u[1] * step];
            }
        }
    }
    out
}

/// The box size TEXTALIGN spaces by: a TEXT counts from its baseline up
/// (measured: 2 high text 4 apart steps by 6).
pub fn frame_size(frame: &TextFrame) -> (f64, f64) {
    match *frame {
        TextFrame::Line(ref line) => (line.line.advance as f64, line.height as f64),
        TextFrame::Block {
            left,
            right,
            bottom,
            top,
            ..
        } => (right - left, top - bottom),
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["JUSTIFYTEXT", "SCALETEXT", "TEXTALIGN"]
});

#[cfg(test)]
#[path = "text_edit_prompt_units_tests.rs"]
mod text_edit_prompt_units_tests;

#[cfg(test)]
mod paragraph_tests {
    use super::*;
    use document::entities::{AttachmentPoint, MText};

    /// Its lines hang below the baseline, stand higher than the others or part
    /// into columns: whatever its attachment, they stay where they are.
    #[test]
    fn a_paragraph_keeps_its_place_when_it_is_justified() {
        let document = Document::new();
        let at = |entity: &EntityType| -> Vec<[f64; 2]> {
            let EntityType::MText(m) = entity else {
                unreachable!()
            };
            let layout = crate::entities::mtext::layout_of(m, &document, false);
            assert!(layout.strokes.iter().all(|stroke| !stroke.outlines().0.is_empty()));
            layout.strokes.iter().map(|stroke| stroke.origin).collect()
        };
        for value in ["AB\\Pgj", "{\\H3x;A}\\PB\\Pg", "A\\NB"] {
            let mut m = MText::with_value(value, Vector3::new(5.0, 7.0, 0.0));
            m.height = 2.0;
            m.attachment_point = AttachmentPoint::TopLeft;
            m.column_data.column_type = 2;
            m.column_data.width = 30.0;
            m.column_data.gutter = 4.0;
            m.column_data.column_count = 2;
            let text = EntityType::MText(Box::new(m));
            let before = at(&text);
            for j in [Justify::ML, Justify::BL, Justify::TL] {
                let after = at(&justified(&text, &document, j).unwrap());
                assert!(before.len() > 1 && before.len() == after.len());
                for (a, b) in before.iter().zip(after) {
                    let off = (a[0] - b[0]).hypot(a[1] - b[1]);
                    assert!(off < 1e-4, "{value} {j:?}: {a:?} went to {b:?}");
                }
            }
        }
    }

    /// An Align or Fit text takes the direction, height and width its two points
    /// gave it along when it is justified another way.
    #[test]
    fn a_fitted_text_stays_as_it_is_drawn_when_it_is_justified() {
        let document = Document::new();
        let look = |entity: &EntityType| match TextFrame::of(entity, &document).unwrap() {
            TextFrame::Line(line) => {
                let corner = line.anchor([2, 3]);
                [line.origin[0], line.origin[1], corner[0], corner[1]]
            }
            _ => unreachable!(),
        };
        for justification in [Justify::Align, Justify::Fit] {
            let mut t = document::entities::Text::with_value("AB", Vector3::new(5.0, 7.0, 0.0));
            t.height = 2.0;
            t.rotation = 0.7;
            (t.horizontal_alignment, t.vertical_alignment) = justification.to_text();
            t.alignment_point = Some(Vector3::new(5.0, 27.0, 0.0));
            let text = EntityType::Text(Box::new(t));
            for j in [Justify::Left, Justify::TR, Justify::MC] {
                let after = justified(&text, &document, j).unwrap();
                for (a, b) in look(&text).iter().zip(look(&after)) {
                    assert!((a - b).abs() < 1e-3, "{justification:?} {j:?}: {a} became {b}");
                }
                let EntityType::Text(after) = after else {
                    unreachable!()
                };
                assert!((after.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
            }
        }
    }

    /// TEXTALIGN goes by the drawing, whichever way a text is read: its anchor comes
    /// to the point it is sent to. One seen from behind went to the other side.
    #[test]
    fn a_text_is_moved_across_the_drawing() {
        let document = Document::new();
        let mut line = document::entities::Text::with_value("AB", Vector3::new(5.0, 7.0, 0.0));
        line.height = 2.0;
        let lines = MText::with_value("AB\\PC", Vector3::new(5.0, 7.0, 0.0));
        let behind = WorkingPlane::new(DVec3::new(300.0, 0.0, 2.0), DVec3::NEG_X, DVec3::Y);
        let wall = WorkingPlane::new(DVec3::new(3.0, 4.0, 5.0), DVec3::NEG_Y, DVec3::Z);
        for plane in [WorkingPlane::default(), behind, wall] {
            for text in [EntityType::Text(Box::new(line.clone())), EntityType::MText(Box::new(lines.clone()))] {
                let text = plane.place_entity(text);
                let anchor = |text: &EntityType| {
                    let frame = TextFrame::of(text, &document).unwrap();
                    in_the_drawing(text, frame.anchor(Justify::TL)).unwrap()
                };
                let from = anchor(&text);
                let to = anchor(&moved(&text, [250.0 - from[0], 40.0 - from[1]]).unwrap());
                assert!((to[0] - 250.0).hypot(to[1] - 40.0) < 1e-6, "{}: {to:?}", plane.z);
            }
        }
    }

    /// In an elevation it is justified and scaled as on the level.
    #[test]
    fn a_paragraph_of_an_elevation_is_edited_in_its_plane() {
        use crate::entities::mtext_plane::reading_direction;
        let document = Document::new();
        let mut m = MText::with_value("AB\\Pgj", Vector3::new(5.0, 7.0, 0.0));
        (m.height, m.rotation) = (2.0, 0.4);
        let level = EntityType::MText(Box::new(m));
        let plane = WorkingPlane::new(DVec3::new(3.0, 4.0, 5.0), DVec3::NEG_Y, DVec3::Z);
        type Edit<'a> = &'a dyn Fn(&EntityType) -> Option<EntityType>;
        let edits: [(&str, Edit); 2] = [
            ("justified", &|text| justified(text, &document, Justify::BR)),
            ("scaled", &|text| scaled(text, &document, Some(Justify::MC), 1.5)),
        ];
        for (name, edit) in edits {
            let want = plane.place_entity(edit(&level).unwrap());
            let got = edit(&plane.place_entity(level.clone())).unwrap();
            let (EntityType::MText(got), EntityType::MText(want)) = (got, want) else {
                panic!("still a paragraph")
            };
            let off = (got.insertion_point - want.insertion_point).length();
            assert!(off < 1e-5, "{name}: {:?}, not {:?}", got.insertion_point, want.insertion_point);
            assert!((reading_direction(&got) - reading_direction(&want)).length() < 1e-9, "{name}");
            assert!((got.normal - want.normal).length() < 1e-9, "{name}");
            assert_eq!(got.attachment_point, want.attachment_point, "{name}");
            assert!((got.height - want.height).abs() < 1e-9, "{name}");
        }
    }
}
