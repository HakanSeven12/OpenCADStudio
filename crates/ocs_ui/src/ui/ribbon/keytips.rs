//! Key tips: a lone Alt shows a code on every ribbon tab and quick-access
//! button; typing a tab's code opens it and shows the codes of its buttons.
//! A button runs, a dropdown or slide-out opens and shows the codes of its
//! items, and Esc goes back one level. The codes come from the reference
//! ribbon; buttons it has no counterpart for get none.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

use iced::advanced::layout::{self, Layout};
use iced::advanced::text::{self as advanced_text, Paragraph as _, Renderer as _};
use iced::advanced::widget::{self, Widget};
use iced::advanced::{mouse, overlay, renderer, Renderer as _};
use iced::keyboard::{self, key::Named, Key};
use iced::{
    Background, Border, Color, Element, Length, Pixels, Point, Rectangle, Renderer, Shadow, Size,
    Theme, Vector,
};

use super::{draw_panel, extras, Ribbon};
use crate::ui::message::Message;
use crate::modules::panel_extras::{
    DIMENSION_LAUNCHER, LEADER_LAUNCHER, MTED_PARAGRAPH_LAUNCHER, TABLE_LAUNCHER, TEXT_LAUNCHER,
    XREF_LAUNCHER,
};
use crate::modules::{RibbonItem, ToolDef};
use crate::ui::wrap_bar::{fresh_bounds, PosReport};
use crate::ui::window::xref_manager::XrefMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::messages::PanelsMsg;
use crate::ui::messages::HistoryMsg;

/// Key tip input, from the keyboard listener or automation.
#[derive(Debug, Clone)]
pub enum KeyTipInput {
    /// Alt was pressed and released on its own.
    AltTap,
    /// Show the tab level; `refocus` returns the focus to the command line
    /// when the tips close.
    Open {
        refocus: bool,
    },
    /// One typed character (upper case).
    Char(String),
    /// Settle a code that also starts a longer one.
    Enter,
    Escape,
    Hide,
}

/// What a typed code leads to.
pub enum KeyTipStep {
    /// Nothing matched; the key is ignored.
    Ignore,
    /// A partial code, or a tab that is now open.
    Stay,
    /// A dropdown, slide-out or collapsed panel opens; the tips stay.
    Open(Message),
    /// A command runs and the tips close.
    Run(Message),
}

#[derive(Clone)]
enum Action {
    Tab(usize),
    Open(Message),
    Run(Message),
}

/// One code shown on one widget.
pub struct Tip {
    /// The id the widget reports its bounds under.
    pub anchor: String,
    /// The table key: tool id, dropdown id, group title or command.
    pub target: std::borrow::Cow<'static, str>,
    pub code: Option<String>,
    action: Action,
}

/// Open key tips.
pub(super) struct State {
    /// Showing the tab codes rather than the open tab's buttons.
    top: bool,
    /// Codes of the levels entered so far.
    path: Vec<String>,
    /// The start of a longer code.
    typed: String,
    /// The command line had the focus when the tips opened.
    refocus: bool,
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Alt is down and nothing else was pressed since.
static ALT_ALONE: AtomicBool = AtomicBool::new(false);
/// Timestamp (ms) when a lone Alt was pressed down.
static ALT_PRESSED_AT_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Timestamp (ms) of the last window focus gain or loss.
static LAST_FOCUS_CHANGE_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Timestamp (ms) of the last command, pick, or automation operation completion.
static LAST_COMMAND_FINISH_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

thread_local! {
    /// Anchors that carried a code in the last drawn frame.
    static SHOWN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Label and panel-title widgets a code must not cover.
    static OBSTACLES: RefCell<rustc_hash::FxHashSet<String>> =
        RefCell::new(rustc_hash::FxHashSet::default());
}

/// Id of the whole ribbon (tab row and tools), for the hint bar.
const RIBBON_AREA: &str = "KEYTIP_RIBBON_AREA";
/// The xref fading switch in the Reference slide-out.
pub(super) const XREF_FADE: &str = "XREF_FADE";
/// The Text panel's text height box.
pub(super) const TEXT_HEIGHT: &str = "TEXT_HEIGHT";
const COLLAPSED_PREFIX: &str = "panel:";

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// Record `el`'s bounds under `id` while key tips show.
pub(super) fn anchor<'a>(
    id: &'static str,
    el: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    if active() {
        PosReport::new(id, el).into()
    } else {
        el.into()
    }
}

/// `anchor` under an id built only while key tips show.
pub(super) fn anchor_with<'a>(
    id: impl FnOnce() -> String,
    el: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    if active() {
        PosReport::owned(id(), el).into()
    } else {
        el.into()
    }
}

/// Record the bounds of a label or panel title under `id` while key tips
/// show, so no code is drawn over it.
pub(super) fn label_anchor<'a>(
    id: impl FnOnce() -> String,
    el: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    if !active() {
        return el.into();
    }
    let id = id();
    OBSTACLES.with(|ids| {
        ids.borrow_mut().insert(id.clone());
    });
    PosReport::owned(id, el).into()
}

/// Id of the label (or panel title) of the widget with anchor `anchor`.
pub(super) fn label_id(anchor: &str) -> String {
    format!("label:{anchor}")
}

/// Anchor id of item `cmd` in dropdown or slide-out `dropdown`.
pub(super) fn item_anchor(dropdown: &str, cmd: &str) -> String {
    format!("{dropdown}/{cmd}")
}

/// Anchor id of a quick-access button (its command can also be a tool's).
pub(super) fn quick_access_anchor(id: &str) -> String {
    if id == super::widgets::UNDO_HISTORY_ID || id == super::widgets::REDO_HISTORY_ID {
        id.to_string()
    } else {
        format!("qa:{id}")
    }
}

/// Anchor id of a collapsed panel's button.
pub(super) fn collapsed_anchor(title: &str) -> String {
    format!("{COLLAPSED_PREFIX}{title}")
}

/// Keyboard listener hook for a key press. `Some` while key tips own the
/// keyboard (the inner value is the message to send, if any).
pub fn key_pressed(
    key: &Key,
    modifiers: keyboard::Modifiers,
    repeat: bool,
) -> Option<Option<Message>> {
    let alt = matches!(key, Key::Named(Named::Alt));
    if !repeat {
        let is_lone_alt = alt && !modifiers.control() && !modifiers.shift() && !modifiers.logo();
        ALT_ALONE.store(is_lone_alt, Ordering::Relaxed);
        if is_lone_alt {
            let now_ms = now_ms();
            ALT_PRESSED_AT_MS.store(now_ms, Ordering::Relaxed);
        } else {
            ALT_PRESSED_AT_MS.store(0, Ordering::Relaxed);
        }
    }
    if !active() {
        return None;
    }
    Some(match key {
        Key::Named(Named::Escape) => Some(Message::Ribbon(RibbonMsg::KeyTip(KeyTipInput::Escape))),
        Key::Named(Named::Enter) => Some(Message::Ribbon(RibbonMsg::KeyTip(KeyTipInput::Enter))),
        Key::Character(value) if !modifiers.control() && !modifiers.alt() => value
            .chars()
            .next()
            .filter(|ch| ch.is_alphanumeric())
            // A dotted capital I (Turkish layouts) types the code letter I.
            .map(|ch| if ch == 'İ' { 'I' } else { ch })
            .map(|ch| Message::Ribbon(RibbonMsg::KeyTip(KeyTipInput::Char(ch.to_uppercase().collect())))),
        _ => None,
    })
}

/// Keyboard listener hook for a key release: a lone Alt toggles the tips.
pub fn key_released(key: &Key) -> Option<Message> {
    if matches!(key, Key::Named(Named::Alt)) && ALT_ALONE.swap(false, Ordering::Relaxed) {
        let pressed_at = ALT_PRESSED_AT_MS.swap(0, Ordering::Relaxed);
        let now_ms = now_ms();
        let last_focus = LAST_FOCUS_CHANGE_MS.load(Ordering::Relaxed);
        let last_cmd = LAST_COMMAND_FINISH_MS.load(Ordering::Relaxed);
        // Suppress Alt if focus changed or a command/debugging step finished within the last 1.2s.
        // Synthetic events, Alt-Tab window switching, and completion tails must never trigger keytips.
        if now_ms.saturating_sub(last_focus) < 1200 || now_ms.saturating_sub(last_cmd) < 1200 {
            return None;
        }
        // Key tips only open on an intentional, quick tap of lone Alt (<= 500ms).
        if pressed_at > 0 && now_ms.saturating_sub(pressed_at) <= 500 {
            return Some(Message::Ribbon(RibbonMsg::KeyTip(KeyTipInput::AltTap)));
        }
    }
    None
}

/// Milliseconds since the first call. `iced::time::Instant` also runs in the
/// browser, where `std::time::SystemTime::now` panics.
fn now_ms() -> u64 {
    static START: std::sync::OnceLock<iced::time::Instant> = std::sync::OnceLock::new();
    // Starts at 1 so that 0 keeps meaning "not set" for the timestamps.
    START
        .get_or_init(iced::time::Instant::now)
        .elapsed()
        .as_millis() as u64
        + 1
}

/// Clear any pending lone-Alt state.
pub fn clear_alt_alone() {
    ALT_ALONE.store(false, Ordering::Relaxed);
    ALT_PRESSED_AT_MS.store(0, Ordering::Relaxed);
}

/// Note that window focus changed (gained or lost), suppressing any Alt release artifacts.
pub fn note_focus_changed() {
    clear_alt_alone();
    let now_ms = now_ms();
    LAST_FOCUS_CHANGE_MS.store(now_ms, Ordering::Relaxed);
}

/// Note that a command, pick session, or automation operation finished.
pub fn note_command_finished() {
    clear_alt_alone();
    let now_ms = now_ms();
    LAST_COMMAND_FINISH_MS.store(now_ms, Ordering::Relaxed);
}

/// A pointer press ends a lone Alt.
pub fn pointer_pressed() {
    clear_alt_alone();
}

/// Codes of the ribbon tabs, by module id.
fn tab_code(module: &str) -> Option<&'static str> {
    Some(match module {
        "draw" => "H",
        "parametric" => "PA",
        "model" => "3D",
        "insert" => "IN",
        "annotate" => "AN",
        "view" => "VI",
        "manage" => "MA",
        "block_editor" => "BE",
        "text_editor" => "TE",
        "hatch_editor" => "HE",
        "image_tab" => "IM",
        "layout" => "LA",
        // The reference keeps these panels on its Home tab; here they have
        // a tab of their own, reached with C.
        "civil" => "C",
        _ => return None,
    })
}

/// Quick-access buttons with the number the reference toolbar gives the same
/// button (its 5 and 9, the web and mobile and workspace items, have no
/// counterpart here).
const QUICK_ACCESS: &[(&str, &str)] = &[
    ("QNEW", "1"),
    ("OPEN", "2"),
    ("SAVE", "3"),
    ("SAVEAS", "4"),
    ("PRINT", "6"),
    (super::widgets::UNDO_HISTORY_ID, "7"),
    (super::widgets::REDO_HISTORY_ID, "8"),
];

/// The code of each Quick Access item, in order: a built-in button on the
/// toolbar keeps its reference code (`QUICK_ACCESS`); every other item but
/// a separator takes the next code no other item has, from 1–9, then 01–09,
/// then 0A–0Z. They follow the order whenever it changes. An item past the
/// last code gets none.
pub(super) fn qat_codes(items: &[super::layout::QatItem]) -> Vec<Option<String>> {
    use super::layout::{QatBuiltin, QatItem};
    let reserved = |item: &QatItem| -> Option<&'static str> {
        let id = match item {
            QatItem::Command(cmd) => cmd.trim(),
            QatItem::Builtin(QatBuiltin::Undo) => super::widgets::UNDO_HISTORY_ID,
            QatItem::Builtin(QatBuiltin::Redo) => super::widgets::REDO_HISTORY_ID,
            _ => return None,
        };
        QUICK_ACCESS
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(id))
            .map(|(_, code)| *code)
    };
    let mut taken: Vec<String> = Vec::new();
    // The first item holding a reserved code keeps it; a repeat does not.
    let kept: Vec<Option<&'static str>> = items
        .iter()
        .map(|item| {
            let code = reserved(item).filter(|code| !taken.iter().any(|t| t == code))?;
            taken.push(code.to_string());
            Some(code)
        })
        .collect();
    let mut free = ('1'..='9')
        .map(|c| c.to_string())
        .chain(('1'..='9').map(|c| format!("0{c}")))
        .chain(('A'..='Z').map(|c| format!("0{c}")))
        .filter(|code| !taken.contains(code));
    items
        .iter()
        .zip(kept)
        .map(|(item, kept)| match (item, kept) {
            (QatItem::Separator, _) => None,
            (_, Some(code)) => Some(code.to_string()),
            _ => free.next(),
        })
        .collect()
}

/// Reference codes as (scope, target, code). In a tab's scope (its module id)
/// the target is a tool id, a dropdown id or a group title; a group title's
/// code opens the panel's slide-out or, while the panel is collapsed, its
/// flyout. In a dropdown's or slide-out's scope the target is an item's
/// command. When two buttons share a code the earlier entry runs, as the
/// reference's command for that code.
const CODES: &[(&str, &str, &str)] = &[
    // Draw (the reference Home tab).
    ("draw", "Draw", "DW"),
    ("draw", "LINE", "LI"),
    ("draw", "PLINE", "PL"),
    ("draw", "CIRCLE", "CI"),
    ("draw", "ARC", "AR"),
    ("draw", "SHAPES", "RE"),
    ("draw", "ELLIPSE", "EL"),
    ("draw", "HATCH", "HA"),
    ("SHAPES", "RECT", "RE"),
    ("SHAPES", "POLY", "PO"),
    ("HATCH", "HATCH", "HA"),
    ("HATCH", "GRADIENT", "GR"),
    ("HATCH", "BOUNDARY", "BO"),
    ("draw_extension", "SPLINE", "SF"),
    ("draw_extension", "SPLINECV", "SC"),
    ("draw_extension", "XLINE", "XL"),
    ("draw_extension", "RAY", "RA"),
    ("draw_extension", "DIVIDE", "DI"),
    ("draw_extension", "MEASURE", "ME"),
    ("draw_extension", "REGION", "RG"),
    ("draw_extension", "HELIX", "HE"),
    ("draw_extension", "DONUT", "DO"),
    ("draw_extension", "MULTIPOINT", "MP"),
    ("draw", "Modify", "MD"),
    ("draw", "MOVE", "MO"),
    ("draw", "COPY", "CO"),
    ("draw", "STRETCH", "ST"),
    ("draw", "ROTATE", "RO"),
    ("draw", "MIRROR", "MI"),
    ("draw", "SCALE", "SC"),
    ("draw", "trim_extend", "TR"),
    ("draw", "fillet_chamfer", "FI"),
    ("draw", "array_type", "AY"),
    ("draw", "ERASE", "ER"),
    ("draw", "EXPLODE", "EX"),
    ("draw", "OFFSET", "OF"),
    ("modify_extension", "SETBYLAYER", "SL"),
    ("modify_extension", "LENGTHEN", "LE"),
    ("modify_extension", "PEDIT", "EP"),
    ("modify_extension", "SPLINEDIT", "ES"),
    ("modify_extension", "HATCHEDIT", "EH"),
    ("modify_extension", "ALIGN", "AL"),
    ("modify_extension", "BREAK", "BR"),
    ("modify_extension", "BREAKATPOINT", "BP"),
    ("modify_extension", "JOIN", "JO"),
    ("modify_extension", "REVERSE", "RV"),
    ("modify_extension", "NCOPY", "CN"),
    ("modify_extension", "DRAWORDER_FRONT", "DR"),
    ("draw", "Annotation", "AN"),
    ("draw", "ANNOTATION_TEXT", "MT"),
    ("draw", "ANNOTATION_DIMENSIONS", "DI"),
    ("draw", "ANNOTATION_LEADER", "ML"),
    ("draw", "Layers", "LL"),
    ("draw", "LAYERS", "LP"),
    ("draw", "LAYER_COMBO", "LA"),
    ("draw", "LAYOFF", "LO"),
    ("draw", "LAYFRZ", "LF"),
    ("draw", "LAYLCK", "LK"),
    ("draw", "LAYMCUR", "LC"),
    ("draw", "LAYISO", "LS"),
    ("draw", "LAYWALK", "LX"),
    ("draw", "LAYON", "LN"),
    ("draw", "LAYTHW", "LW"),
    ("draw", "LAYULK", "UL"),
    ("draw", "LAYMATCH", "LM"),
    ("draw", "LAYUNISO", "LU"),
    ("draw", "LAYERSTATE", "LT"),
    ("draw", "Block", "BK"),
    ("draw", "BLOCK", "BC"),
    ("draw", "BEDIT", "BE"),
    ("draw", "ATTEDIT", "AE"),
    ("home_block_extension", "WBLOCK", "WB"),
    ("home_block_extension", "ATTDEF", "AD"),
    ("home_block_extension", "ATTMAN", "AM"),
    ("home_block_extension", "ATTSYNC", "AS"),
    ("home_block_extension", "BASE", "BA"),
    ("draw", "Properties", "PE"),
    ("draw", "PROP_LINETYPE", "PY"),
    ("draw", "PROP_LW", "PW"),
    ("draw", "PROP_TEXT_STYLE", "TS"),
    ("draw", "PROP_DIM_STYLE", "DS"),
    ("draw", "PROP_MLEADER_STYLE", "MS"),
    ("draw", "Groups", "GR"),
    ("draw", "GROUP", "GG"),
    ("draw", "UNGROUP", "GU"),
    ("draw", "GROUPEDIT", "GE"),
    ("draw", "TOGGLEGROUPS", "GS"),
    ("draw", "PASTE_MENU", "PA"),
    ("draw", "COPYCLIP", "CC"),
    ("draw", "CUTCLIP", "CX"),
    ("draw", "MEASURE_MENU", "DT"),
    // Parametric.
    ("parametric", "AUTOCONSTRAIN", "AC"),
    ("parametric", "CCONSTRAINT", "CI"),
    ("parametric", "PCONSTRAINT", "PA"),
    ("parametric", "TCONSTRAINT", "TA"),
    ("parametric", "LCONSTRAINT", "CL"),
    ("parametric", "QCONSTRAINT", "PE"),
    ("parametric", "GCSMOOTH", "SM"),
    ("parametric", "GCCONCENTRIC", "CO"),
    ("parametric", "GCHORIZONTAL", "HO"),
    ("parametric", "SYCONSTRAINT", "SY"),
    ("parametric", "FXCONSTRAINT", "FI"),
    ("parametric", "VCONSTRAINT", "VE"),
    ("parametric", "ECONSTRAINT", "EQ"),
    ("parametric", "GCVISIBILITY", "SH"),
    ("parametric", "GCSHOWALL", "SA"),
    ("parametric", "GCHIDEALL", "HA"),
    ("parametric", "Dimensional", "DM"),
    ("parametric", "DC_LINEAR_MENU", "DC"),
    ("parametric", "DCALIGNED", "AL"),
    ("parametric", "DCRADIUS", "RA"),
    ("parametric", "DCDIAMETER", "DI"),
    ("parametric", "DCANGULAR", "AN"),
    ("parametric", "DCCONVERT", "DO"),
    ("parametric", "DCVISIBILITY", "TD"),
    ("parametric", "DCSHOWALL", "SD"),
    ("parametric", "DCHIDEALL", "HD"),
    ("parametric", "DELCONSTRAINT", "DE"),
    ("parametric", "PARAMETERS", "PM"),
    ("parametric", "VISIBILITYSTATESPANELOPEN", "VS"),
    // Model (the reference Solid tab).
    ("model", "MODEL_PRIMITIVES", "SS"),
    ("MODEL_PRIMITIVES", "BOX", "BO"),
    ("MODEL_PRIMITIVES", "CYLINDER", "CY"),
    ("MODEL_PRIMITIVES", "CONE", "CO"),
    ("MODEL_PRIMITIVES", "SPHERE", "SP"),
    ("MODEL_PRIMITIVES", "PYRAMID", "PY"),
    ("MODEL_PRIMITIVES", "WEDGE", "WE"),
    ("MODEL_PRIMITIVES", "TORUS", "TO"),
    ("MODEL_PRIMITIVES", "POLYSOLID", "SR"),
    ("model", "EXTRUDE", "EX"),
    ("model", "REVOLVE", "RV"),
    ("model", "LOFT", "LO"),
    ("model", "SWEEP", "SY"),
    ("model", "PRESSPULL", "PU"),
    ("model", "UNION", "UN"),
    ("model", "SUBTRACT", "SU"),
    ("model", "INTERSECT", "IN"),
    ("model", "INTERFERE", "IF"),
    ("model", "SLICE", "SL"),
    ("model", "THICKEN", "TH"),
    ("model", "SOLIDEDIT_EDGES", "XE"),
    ("SOLIDEDIT_EDGES", "XEDGES", "XE"),
    ("SOLIDEDIT_EDGES", "IMPRINT", "IM"),
    ("SOLIDEDIT_EDGES", "SOLIDEDIT EDGE COLOR", "CE"),
    ("SOLIDEDIT_EDGES", "SOLIDEDIT EDGE COPY", "CO"),
    ("model", "SOLIDEDIT_FACES", "FE"),
    ("SOLIDEDIT_FACES", "SOLIDEDIT FACE EXTRUDE", "EF"),
    ("SOLIDEDIT_FACES", "SOLIDEDIT FACE TAPER", "TF"),
    ("SOLIDEDIT_FACES", "SOLIDEDIT FACE MOVE", "MF"),
    ("SOLIDEDIT_FACES", "SOLIDEDIT FACE COPY", "CF"),
    ("SOLIDEDIT_FACES", "SOLIDEDIT FACE OFFSET", "OF"),
    ("SOLIDEDIT_FACES", "SOLIDEDIT FACE DELETE", "DF"),
    ("SOLIDEDIT_FACES", "SOLIDEDIT FACE ROTATE", "RF"),
    ("SOLIDEDIT_FACES", "SOLIDEDIT FACE COLOR", "LF"),
    ("model", "SOLIDEDIT_BODY", "BE"),
    ("SOLIDEDIT_BODY", "SOLIDEDIT BODY SEPARATE", "SP"),
    ("SOLIDEDIT_BODY", "SOLIDEDIT BODY CLEAN", "CL"),
    ("SOLIDEDIT_BODY", "SHELL", "SH"),
    ("SOLIDEDIT_BODY", "SOLIDEDIT BODY CHECK", "CK"),
    ("model", "FILLETEDGE", "ED"),
    ("model", "CHAMFEREDGE", "CE"),
    ("model", "SECTIONPLANE", "SP"),
    ("model", "SECTION", "SN"),
    ("model", "SECTIONCULL", "SC"),
    ("model", "FLATSHOT", "FS"),
    ("model", "VIEWBASE", "VB"),
    ("model", "VIEWPROJ", "VP"),
    ("model", "VIEWSECTION", "VS"),
    ("model", "VIEWDETAIL", "VD"),
    ("model", "VIEWUPDATE", "VU"),
    // Insert.
    ("insert", "Block", "BK"),
    ("insert", "INSERT_GALLERY", "BI"),
    ("insert", "ATTEDIT_DROPDOWN", "AE"),
    ("insert", "ATTMODE_DROPDOWN", "AT"),
    ("insert", "Block Definition", "BD"),
    ("insert", "CREATE_BLOCK_DROPDOWN", "BC"),
    ("CREATE_BLOCK_DROPDOWN", "BLOCK", "BC"),
    ("CREATE_BLOCK_DROPDOWN", "WBLOCK", "WB"),
    ("insert", "ATTDEF", "AD"),
    ("insert", "ATTMAN", "AM"),
    ("insert", "BEDIT", "BE"),
    ("block_definition_extension", "BASE", "BA"),
    ("block_definition_extension", "ATTSYNC", "AS"),
    ("insert", "Reference", "RE"),
    ("insert", XREF_LAUNCHER, "XR"),
    ("insert", "XATTACH", "XA"),
    ("insert", "UNDERLAY_ATTACH", "UA"),
    ("insert", "CLIP", "CL"),
    ("insert", "ADJUST", "AJ"),
    ("insert", "UNDERLAYLAYERS", "UN"),
    ("insert", "FRAMES_DROPDOWN", "FR"),
    ("insert", "UOSNAP_DROPDOWN", "SN"),
    ("reference_extension", "REFEDIT", "ER"),
    ("reference_extension", XREF_FADE, "XF"),
    ("insert", "IMPORT_FILE", "IF"),
    ("IMPORT_FILE", "PDFIMPORT;FILE", "PI"),
    ("IMPORT_FILE", "DGNIMPORT", "DI"),
    ("IMPORT_FILE", "IMPORT", "OI"),
    ("insert", "PDFSHXTEXT", "PS"),
    ("insert", "PDFSHXTEXT_SETTINGS", "PT"),
    ("insert", "TXT2MTXT", "TM"),
    ("insert", "FIELD", "FI"),
    ("insert", "UPDATEFIELD", "UF"),
    ("insert", "INSERTOBJ", "OL"),
    ("insert", "HYPERLINK", "HY"),
    ("insert", "DATALINK", "DL"),
    ("insert", "DATALINKUPDATE", "UD"),
    ("insert", "DATALINKUPDATE_WRITE", "WD"),
    ("insert", "DATAEXTRACTION", "DX"),
    // Annotate.
    ("annotate", "Text", "TE"),
    ("annotate", "ANNOTATE_TEXT", "MT"),
    ("annotate", "TEXT_STYLE_COMBO", "TY"),
    ("annotate", TEXT_LAUNCHER, "TS"),
    ("annotate", "SPELL", "CS"),
    ("annotate", "TEXTALIGN", "TA"),
    ("annotate", "JUSTIFYTEXT", "JT"),
    ("annotate", TEXT_HEIGHT, "TH"),
    ("text_extension", "SCALETEXT", "ST"),
    ("annotate", "Dimensions", "DM"),
    ("annotate", "DIM", "DI"),
    ("annotate", "DIM_STYLE_COMBO", "DY"),
    ("annotate", "DIMBREAK", "BR"),
    ("annotate", "DIMSPACE", "SP"),
    ("annotate", "DIMJOGLINE", "DJ"),
    ("annotate", super::widgets::DIM_LAYER_COMBO, "DA"),
    ("annotate", "DIMINSPECT", "DP"),
    ("annotate", "DIMSTYLE_APPLY", "DU"),
    ("annotate", "DIMREASSOCIATE", "DR"),
    ("annotate", "ANNOTATE_DIM", "DN"),
    ("annotate", "QDIM", "QD"),
    ("annotate", "ANNOTATE_DIM_CONTINUE", "CO"),
    ("annotate", DIMENSION_LAUNCHER, "DS"),
    ("dimensions_extension", "TOLERANCE", "TO"),
    ("dimensions_extension", "DIMEDIT;O", "DE"),
    ("dimensions_extension", "DIMTEDIT_ANGLE", "DTA"),
    ("dimensions_extension", "DIMTEDIT_LEFT", "DTL"),
    ("dimensions_extension", "DIMTEDIT_CENTER", "DTC"),
    ("dimensions_extension", "DIMTEDIT_RIGHT", "DTR"),
    ("dimensions_extension", "DIMOVERRIDE", "DO"),
    ("annotate", "Centerlines", "CE"),
    ("annotate", "CENTERMARK", "CM"),
    ("annotate", "CENTERLINE", "CL"),
    (
        "centerlines_extension",
        super::widgets::CENTER_LAYER_COMBO,
        "CA",
    ),
    ("annotate", "MLEADER", "ML"),
    ("annotate", "MLEADER_STYLE_COMBO", "MY"),
    ("annotate", super::widgets::MLEADER_LAYER_COMBO, "MU"),
    ("annotate", LEADER_LAUNCHER, "MS"),
    ("annotate", "AIMLEADEREDITADD", "MAD"),
    ("annotate", "AIMLEADEREDITREMOVE", "MV"),
    ("annotate", "MLEADERALIGN", "MAL"),
    ("annotate", "MLEADERCOLLECT", "MC"),
    ("annotate", "TABLE", "TB"),
    ("annotate", "TABLE_STYLE_COMBO", "TL"),
    ("annotate", "DATALINK", "DL"),
    ("annotate", "DATALINKUPDATE", "UD"),
    ("annotate", "DATALINKUPDATE_WRITE", "WD"),
    ("annotate", TABLE_LAUNCHER, "TT"),
    ("annotate", "PARTSLIST", "PL"),
    ("annotate", "AUTOBALLOON", "AB"),
    ("annotate", "PARTSLISTEDIT", "PE"),
    ("annotate", "VIEWTITLE", "VT"),
    ("annotate", "SCALEBAR", "SB"),
    ("annotate", "WIPEOUT", "WI"),
    ("annotate", "REVCLOUD", "AC"),
    // Every Revision Cloud type is RC in the reference; typing it runs
    // the first.
    ("REVCLOUD", "REVCLOUD_RECTANGULAR", "RC"),
    ("REVCLOUD", "REVCLOUD_POLYGONAL", "RC"),
    ("REVCLOUD", "REVCLOUD_FREEHAND", "RC"),
    // The reference shows AC here too; typing it runs Revision Cloud.
    ("annotate", "ANNOTATION_CURRENT_SCALE", "AC"),
    ("annotate", "SCALELISTEDIT", "SL"),
    ("annotate", "OBJECTSCALE", "AS"),
    ("annotate", "ANNORESET", "SS"),
    // View.
    ("view", "Viewport Tools", "VT"),
    ("view", "UCSICON", "UI"),
    // The reference shows VC on Viewport Configuration and on the ViewCube;
    // typing it runs Viewport Configuration.
    ("view", "VPORTS", "VC"),
    ("view", "NAVVCUBE", "VC"),
    ("view", "PAN", "PA"),
    ("view", "3DORBIT", "OR"),
    ("view", "Model Viewports", "VP"),
    ("view", "VPORTS_NAMED", "NP"),
    ("view", "VPJOIN", "JV"),
    ("view", "VPORTS_RESTORE", "RV"),
    ("view", "Visual Style", "VY"),
    ("view", "VISUAL_STYLE", "VS"),
    ("view", "TOOLPALETTES", "TP"),
    ("view", "PROPERTIES", "PR"),
    ("view", "COUNTLIST", "CT"),
    ("view", "FILESPALETTE", "FI"),
    ("view", "SHEETSET", "SS"),
    ("view", "PLANSHEETS", "PS"),
    ("view", "FILETAB", "FT"),
    ("view", "LAYOUTTAB", "LT"),
    ("view", "HORIZONTAL", "TH"),
    ("view", "VERTICAL", "TV"),
    ("view", "CASCADE", "CA"),
    // Manage.
    ("manage", "CUI", "CU"),
    ("manage", "TOOLPALETTES", "TP"),
    ("manage", "CUIIMPORT", "IM"),
    ("manage", "CUIEXPORT", "EX"),
    ("manage", "ALIASEDIT_DROPDOWN", "EA"),
    ("ALIASEDIT_DROPDOWN", "ALIASEDIT", "EA"),
    ("manage", "FINDNONPURGEABLE", "FN"),
    ("manage", "PURGE", "PU"),
    ("manage", "OVERKILL", "OK"),
    ("manage", "AUDIT", "AU"),
    // Hatch (contextual, while a hatch is made or edited).
    ("hatch_editor", "_HATCHTAB METHOD 0", "PP"),
    ("hatch_editor", "_HATCHTAB METHOD 1", "SE"),
    ("hatch_editor", "_HATCHTAB METHOD 2", "RB"),
    ("hatch_editor", "_HATCHTAB DOUBLE", "DB"),
    ("hatch_editor", "_HATCHTAB ANNOTATIVE", "AN"),
    ("hatch_editor", "_HATCHTAB ASSOCIATIVE", "AS"),
    ("hatch_editor", "_HATCHTAB SEPARATE", "SH"),
    ("hatch_editor", "_HATCHTAB KEEP", "KB"),
    ("hatch_editor", "_HATCHTAB PANEL", "HP"),
    ("hatch_editor", "_HATCHTAB OK", "OK"),
    ("hatch_editor", "_HATCHTAB CANCEL", "CX"),
    // Image (contextual, while only raster images are selected).
    ("image_tab", "_IMAGETAB RESET", "RA"),
    ("image_tab", "_IMAGETAB CLIP", "CB"),
    ("image_tab", "_IMAGETAB UNCLIP", "RC"),
    ("image_tab", "_IMAGETAB CLIPSHOW", "SC"),
    ("image_tab", "_IMAGETAB INVERT", "IC"),
    ("image_tab", "_IMAGETAB SHOW", "SI"),
    ("image_tab", "_IMAGETAB TRANSPARENCY", "BT"),
    ("image_tab", "IMAGEFRAME_DROPDOWN", "IF"),
    ("image_tab", "EXTERNALREFERENCES", "XR"),
    // Layout (contextual, while a layout is current).
    ("layout", "LAYOUT_NEW_DROPDOWN", "NL"),
    ("LAYOUT_NEW_DROPDOWN", "LAYOUT N", "N"),
    ("LAYOUT_NEW_DROPDOWN", "LAYOUT T", "T"),
    ("layout", "PAGESETUP", "PS"),
    ("layout", "LAYOUTMANAGER", "LM"),
    ("layout", "LAYOUT_VIEWPORT_DROPDOWN", "VP"),
    ("LAYOUT_VIEWPORT_DROPDOWN", "MVIEW", "R"),
    ("LAYOUT_VIEWPORT_DROPDOWN", "_LAYOUTTAB VIEWPORT POLYGONAL", "P"),
    ("LAYOUT_VIEWPORT_DROPDOWN", "_LAYOUTTAB VIEWPORT OBJECT", "O"),
    ("LAYOUT_VIEWPORT_DROPDOWN", "_LAYOUTTAB VIEWPORT FIT", "F"),
    ("LAYOUT_VIEWPORT_DROPDOWN", "_LAYOUTTAB VIEWPORT INSERT", "I"),
    ("layout", "VPCLIP", "CL"),
    ("layout", "_LAYOUTTAB LOCK", "LK"),
    ("layout", "_LAYOUTTAB MAXIMIZE", "MX"),
    ("layout", "ALIGNSPACE", "AL"),
    ("layout", "VPSYNC", "SY"),
    ("layout", "VIEWTEMPLATE", "VT"),
    ("layout", "MSPACE", "MS"),
    ("layout", "PSPACE", "PA"),
    ("layout", "CHSPACE", "CS"),
    ("layout", "VIEWBASE", "VB"),
    ("layout", "VIEWPROJ", "VJ"),
    ("layout", "VIEWSECTION", "VS"),
    ("layout", "VIEWDETAIL", "VD"),
    ("layout", "PLOT", "PL"),
    ("layout", "PRINTALL", "PR"),
    // Block editor.
    // Text Editor (contextual, while a multiline text is edited).
    ("text_editor", "_MTED ANNOTATIVE", "AN"),
    ("text_editor", "_MTED MASK", "BM"),
    ("text_editor", "_MTED MATCH", "MP"),
    ("text_editor", "_MTED BOLD", "BO"),
    ("text_editor", "_MTED ITALIC", "IT"),
    ("text_editor", "_MTED STRIKE", "ST"),
    ("text_editor", "_MTED CLEAR", "CL"),
    ("text_editor", "_MTED UNDERLINE", "UL"),
    ("text_editor", "_MTED OVERLINE", "OL"),
    ("text_editor", "_MTED STACK", "SK"),
    ("text_editor", "_MTED SUPERSCRIPT", "PS"),
    ("text_editor", "_MTED SUBSCRIPT", "BS"),
    ("text_editor", "MTED_CASE", "MC"),
    ("text_editor", "Formatting", "FM"),
    ("text_editor", "MTED_JUSTIFY", "JU"),
    ("text_editor", "MTED_BULLETS", "BU"),
    ("text_editor", "MTED_LINESPACING", "LS"),
    ("text_editor", "Paragraph", "PG"),
    ("text_editor", MTED_PARAGRAPH_LAUNCHER, "PH"),
    ("text_editor", "_MTED COMBINE", "CP"),
    ("text_editor", "MTED_COLUMNS", "CL"),
    ("text_editor", "MTED_SYMBOL", "SY"),
    ("text_editor", "_MTED FIELD", "FI"),
    ("text_editor", "_MTED SPELL", "CS"),
    ("text_editor", "_MTED DICTIONARIES", "ED"),
    ("text_editor", "_MTED FIND", "FR"),
    ("text_editor", "Tools", "TO"),
    ("text_editor", "_MTED IMPORT", "IE"),
    ("text_editor", "_MTED AUTOCAPS", "AC"),
    ("text_editor", "MTED_MORE", "MO"),
    ("text_editor", "_MTED RULER", "RU"),
    ("text_editor", "_MTED UNDO", "UN"),
    ("text_editor", "_MTED REDO", "RE"),
    ("text_editor", "_MTED CLOSE", "MX"),
    ("block_editor", "Open and Save", "BO"),
    ("block_editor", "BEDIT", "BE"),
    ("block_editor", "BSAVE", "BS"),
    ("block_editor", "BTESTBLOCK", "TB"),
    ("block_editor", "Close", "CL"),
    ("block_editor", "BCLOSE", "BC"),
    ("draw", "Close", "TC"),
    ("draw", "BCLOSETESTBLOCK", "CT"),
    ("block_editor", "ATTDEF", "AD"),
    ("block_editor", "BAUTHORPALETTE", "AP"),
    ("block_editor", "AUTOCONSTRAIN", "AC"),
    ("block_editor", "CCONSTRAINT", "CI"),
    ("block_editor", "PCONSTRAINT", "PA"),
    ("block_editor", "TCONSTRAINT", "TA"),
    // Collinear and Concentric share CO in the reference; typing it runs
    // Collinear.
    ("block_editor", "LCONSTRAINT", "CO"),
    ("block_editor", "GCCONCENTRIC", "CO"),
    ("block_editor", "QCONSTRAINT", "PE"),
    ("block_editor", "GCSMOOTH", "SM"),
    ("block_editor", "GCHORIZONTAL", "HO"),
    ("block_editor", "SYCONSTRAINT", "SY"),
    ("block_editor", "FXCONSTRAINT", "FI"),
    ("block_editor", "VCONSTRAINT", "VE"),
    ("block_editor", "ECONSTRAINT", "EQ"),
    ("block_editor", "GCVISIBILITY", "SH"),
    ("block_editor", "GCSHOWALL", "SA"),
    ("block_editor", "GCHIDEALL", "HA"),
    ("block_editor", "DC_LINEAR_MENU", "DC"),
    ("block_editor", "DCALIGNED", "AL"),
    ("block_editor", "DCRADIUS", "RA"),
    ("block_editor", "DCDIAMETER", "DI"),
    ("block_editor", "DCANGULAR", "AN"),
    ("block_editor", "DCCONVERT", "BV"),
    ("block_editor", "DELCONSTRAINT", "DE"),
    ("block_editor", "PARAMETERS", "PM"),
    // Civil (the reference Civil Home tab's Create Ground Data panel).
    ("civil", "Create Ground Data", "GD"),
    ("civil", "CREATEPOINTS", "PI"),
    ("civil", "SURFACES_DROPDOWN", "SR"),
    // The reference Civil Home tab's Create Design panel.
    ("civil", "PARCEL_DROPDOWN", "PX"),
    ("civil", "FEATURE_LINE_DROPDOWN", "FL"),
    ("civil", "GRADING_DROPDOWN", "GA"),
];

fn code(scope: &str, target: &str) -> Option<&'static str> {
    CODES
        .iter()
        .find(|(s, t, _)| *s == scope && *t == target)
        .map(|(_, _, code)| *code)
}

fn tool_tip(scope: &str, tool: &ToolDef) -> Tip {
    Tip {
        anchor: tool.id.to_string(),
        target: tool.id.into(),
        code: code(scope, tool.id).map(str::to_string),
        action: Action::Run(Message::Ribbon(RibbonMsg::ToolClick {
            tool_id: tool.id.to_string(),
            event: tool.event.clone(),
        })),
    }
}

fn dropdown_tip(scope: &str, id: &'static str) -> Tip {
    Tip {
        anchor: id.to_string(),
        target: id.into(),
        code: code(scope, id).map(str::to_string),
        action: Action::Open(Message::Panels(PanelsMsg::ToggleRibbonDropdown(id.to_string()))),
    }
}

impl Ribbon {
    pub fn keytips_active(&self) -> bool {
        self.keytips.is_some()
    }

    pub fn show_keytips(&mut self, refocus: bool) {
        self.close_dropdown();
        self.collapsed_open = None;
        self.keytips = Some(State {
            top: true,
            path: Vec::new(),
            typed: String::new(),
            refocus,
        });
        ACTIVE.store(true, Ordering::Relaxed);
        // Bounds reported before now belong to an earlier frame.
        crate::ui::wrap_bar::end_frame();
    }

    /// Close the tips; true when the command line should get the focus back.
    pub fn hide_keytips(&mut self) -> bool {
        ACTIVE.store(false, Ordering::Relaxed);
        self.keytips.take().is_some_and(|state| state.refocus)
    }

    /// Esc: drop a partial code, close the open dropdown or flyout, or go
    /// back to the tab codes. False when the tips should close.
    pub fn keytip_escape(&mut self) -> bool {
        let dropdown_open = self.open_dropdown.is_some();
        let flyout_open = self.collapsed_open.is_some();
        let Some(state) = self.keytips.as_mut() else {
            return false;
        };
        if !state.typed.is_empty() {
            state.typed.clear();
            return true;
        }
        if state.top {
            return false;
        }
        state.path.pop();
        if dropdown_open {
            // A submenu goes back to its slide-out.
            if !self.escape_extension() {
                self.close_dropdown();
            }
        } else if flyout_open {
            self.collapsed_open = None;
        } else {
            state.top = true;
            state.path.clear();
        }
        true
    }

    /// One typed character; `None` confirms a code that is also the start of
    /// a longer one (Enter).
    pub fn keytip_type(&mut self, ch: Option<&str>) -> KeyTipStep {
        let tips = self.keytip_list();
        let Some(state) = self.keytips.as_mut() else {
            return KeyTipStep::Ignore;
        };
        let codes = || tips.iter().filter_map(|tip| tip.code.as_deref());
        let scope = if state.top {
            ""
        } else {
            self.open_dropdown
                .as_deref()
                .unwrap_or_else(|| self.modules.get(self.active).map_or("", |m| m.id()))
        };
        let rank = |tip: &Tip| {
            CODES
                .iter()
                .position(|(s, t, _)| *s == scope && *t == tip.target.as_ref())
                .unwrap_or(usize::MAX)
        };
        let exact = |typed: &str| {
            tips.iter()
                .filter(|tip| tip.code.as_deref() == Some(typed))
                .min_by_key(|tip| rank(tip))
        };
        let longer =
            |typed: &str| codes().any(|code| code.len() > typed.len() && code.starts_with(typed));
        let typed = ch.map(|ch| format!("{}{ch}", state.typed));
        let chosen = match typed {
            Some(typed) if codes().any(|code| code.starts_with(&typed)) => {
                if longer(&typed) || exact(&typed).is_none() {
                    state.typed = typed;
                    return KeyTipStep::Stay;
                }
                typed
            }
            // A key that extends no code (or Enter) settles a code that is
            // also the start of a longer one ("3" beside "3D").
            _ if exact(&state.typed).is_some() => std::mem::take(&mut state.typed),
            _ => return KeyTipStep::Ignore,
        };
        let Some(tip) = exact(&chosen) else {
            return KeyTipStep::Ignore;
        };
        state.typed.clear();
        state.path.push(chosen);
        match tip.action.clone() {
            Action::Tab(index) => {
                state.top = false;
                self.keytip_tab(index);
                KeyTipStep::Stay
            }
            Action::Open(message) => KeyTipStep::Open(message),
            Action::Run(message) => KeyTipStep::Run(message),
        }
    }

    /// The codes of the current level, with the widgets they sit on.
    pub fn keytip_list(&self) -> Vec<Tip> {
        let Some(state) = &self.keytips else {
            return Vec::new();
        };
        if state.top {
            return self.tab_tips();
        }
        if let Some(open) = self.open_dropdown.as_deref() {
            return self.item_tips(self.active, open);
        }
        self.module_tips(self.active)
    }

    fn tab_tips(&self) -> Vec<Tip> {
        let tabs = self.modules.iter().enumerate().filter(|(index, module)| {
            !self.contextual_off(module.id()) && !self.tab_hidden(*index)
        });
        let mut tips: Vec<Tip> = tabs
            .map(|(index, module)| Tip {
                anchor: format!("tab:{}", module.id()),
                target: module.id().into(),
                code: tab_code(module.id()).map(str::to_string),
                action: Action::Tab(index),
            })
            .collect();
        tips.extend(self.qat_tips());
        tips
    }

    /// The Quick Access items: the built-in buttons keep the reference's
    /// codes, every other item takes the next free one (`qat_codes`).
    pub(super) fn qat_tips(&self) -> Vec<Tip> {
        use super::layout::{QatBuiltin, QatItem};
        // A hidden toolbar has no buttons to point at.
        if self.layout.qat_hidden {
            return Vec::new();
        }
        use super::qat::{QAT_SWITCH_ID, QAT_UI_ID};
        let open = |id: &str| Action::Open(Message::Panels(PanelsMsg::ToggleRibbonDropdown(id.to_string())));
        let codes = qat_codes(&self.layout.qat);
        self.layout
            .qat
            .iter()
            .zip(codes)
            .filter_map(|(item, code)| {
                let (target, action): (std::borrow::Cow<'static, str>, Action) = match item {
                    QatItem::Command(cmd) => match self.qat_look(cmd) {
                        // A split item runs its face, as a click on it does.
                        super::qat::QatLook::Split {
                            id, items, default, ..
                        } => (
                            id.into(),
                            Action::Run(Message::MenuCommand(
                                self.qat_face_command(id, &items, default).to_string(),
                            )),
                        ),
                        // A command OCS does not have yet gets no key tip.
                        super::qat::QatLook::Plain { runs: false, .. } => return None,
                        super::qat::QatLook::Plain { .. } => (
                            cmd.clone().into(),
                            Action::Run(Message::MenuCommand(cmd.clone())),
                        ),
                    },
                    QatItem::Builtin(QatBuiltin::Undo) => (
                        super::widgets::UNDO_HISTORY_ID.into(),
                        Action::Run(Message::History(HistoryMsg::Undo)),
                    ),
                    QatItem::Builtin(QatBuiltin::Redo) => (
                        super::widgets::REDO_HISTORY_ID.into(),
                        Action::Run(Message::History(HistoryMsg::Redo)),
                    ),
                    QatItem::Builtin(QatBuiltin::SwitchWindows) => {
                        (QAT_SWITCH_ID.into(), open(QAT_SWITCH_ID))
                    }
                    QatItem::Builtin(QatBuiltin::UserInterface) => {
                        (QAT_UI_ID.into(), open(QAT_UI_ID))
                    }
                    // A list opens its dropdown.
                    QatItem::Builtin(control) => {
                        let (id, _) = super::qat::list_ids(*control)?;
                        (id.into(), open(id))
                    }
                    QatItem::Separator => return None,
                };
                Some(Tip {
                    anchor: quick_access_anchor(&target),
                    target,
                    code,
                    action,
                })
            })
            .collect()
    }

    /// Every button, dropdown, slide-out and collapsed panel of tab `index`.
    fn module_tips(&self, index: usize) -> Vec<Tip> {
        let Some(module) = self.modules.get(index) else {
            return Vec::new();
        };
        let scope = module.id();
        let mut tips = Vec::new();
        for group in self.groups_for(index) {
            for item in &group.tools {
                match item {
                    RibbonItem::Tool(tool)
                    | RibbonItem::LabeledTool(tool)
                    | RibbonItem::LargeTool(tool) => tips.push(tool_tip(scope, tool)),
                    RibbonItem::Dropdown { id, .. }
                    | RibbonItem::LabeledDropdown { id, .. }
                    | RibbonItem::LargeDropdown { id, .. } => tips.push(dropdown_tip(scope, id)),
                    RibbonItem::ToolGrid { columns } => {
                        tips.extend(columns.iter().flatten().map(|tool| tool_tip(scope, tool)))
                    }
                    RibbonItem::LayerComboGroup { row2, row3 } => {
                        tips.push(dropdown_tip(scope, super::widgets::LAYER_COMBO_ID));
                        tips.extend(row2.iter().chain(row3).map(|tool| tool_tip(scope, tool)));
                    }
                    RibbonItem::PropertiesGroup { match_prop } => {
                        tips.push(tool_tip(scope, match_prop));
                        for id in [
                            super::widgets::PROP_COLOR_ID,
                            super::widgets::PROP_LINETYPE_ID,
                            super::widgets::PROP_LW_ID,
                        ]
                        .into_iter()
                        .chain(super::widgets::PROP_STYLE_COMBOS.map(|(id, ..)| id))
                        {
                            tips.push(dropdown_tip(scope, id));
                        }
                    }
                    RibbonItem::StyleComboGroup { combo_id, rows, .. } => {
                        tips.push(dropdown_tip(scope, combo_id));
                        if *combo_id == "MLEADER_STYLE_COMBO" {
                            tips.push(dropdown_tip(scope, super::widgets::MLEADER_LAYER_COMBO));
                        }
                        tips.extend(rows.iter().flatten().map(|tool| tool_tip(scope, tool)));
                    }
                }
            }
            // The panel code opens the collapsed panel's flyout, or else the
            // panel's slide-out. Both carry it; only the drawn one shows, and
            // the form the panel had in the last frame comes first, so the
            // code runs that one.
            let collapsed = collapsed_anchor(group.title);
            let was_collapsed = crate::ui::wrap_bar::recent_bounds(&collapsed).is_some();
            let flyout = Tip {
                anchor: collapsed,
                target: group.title.into(),
                code: code(scope, group.title).map(str::to_string),
                action: Action::Open(Message::Panels(PanelsMsg::ToggleRibbonPanel(group.title.to_string()))),
            };
            let key = extras::panel_key(scope, group.title);
            // The panel's dialog launcher, with or without a slide-out.
            if let Some(panel) = extras::for_panel(&key) {
                if let Some(dialog) = panel.dialog {
                    tips.push(Tip {
                        anchor: panel.launcher.to_string(),
                        target: panel.launcher.into(),
                        code: code(scope, panel.launcher).map(str::to_string),
                        action: Action::Run(draw_panel::launcher_message(dialog)),
                    });
                }
            }
            if key == extras::panel_key("annotate", "Text") {
                tips.push(Tip {
                    anchor: TEXT_HEIGHT.to_string(),
                    target: TEXT_HEIGHT.into(),
                    code: code(scope, TEXT_HEIGHT).map(str::to_string),
                    action: Action::Run(Message::Ribbon(RibbonMsg::TextHeightFocus)),
                });
            }
            let Some(id) = draw_panel::slide_out_id(&key) else {
                tips.push(flyout);
                continue;
            };
            let slide_out = Tip {
                anchor: id.to_string(),
                target: group.title.into(),
                code: code(scope, group.title).map(str::to_string),
                action: Action::Open(Message::Panels(PanelsMsg::ToggleRibbonDropdown(id.to_string()))),
            };
            // In the open flyout the code reaches the slide-out.
            if was_collapsed && self.collapsed_open.as_deref() != Some(group.title) {
                tips.extend([flyout, slide_out]);
            } else {
                tips.extend([slide_out, flyout]);
            }
        }
        tips
    }

    /// The items of the open dropdown, slide-out or submenu `open` of tab
    /// `index`. Items the reference gives no code are numbered.
    fn item_tips(&self, index: usize, open: &str) -> Vec<Tip> {
        let mut items = draw_panel::keytip_items(open);
        if items.is_empty() {
            for item in self.groups_for(index).flat_map(|group| &group.tools) {
                if let RibbonItem::Dropdown {
                    id, items: list, ..
                }
                | RibbonItem::LabeledDropdown {
                    id, items: list, ..
                }
                | RibbonItem::LargeDropdown {
                    id, items: list, ..
                } = item
                {
                    if *id == open {
                        items = list
                            .iter()
                            .filter(|(cmd, _, _)| !super::widgets::is_disabled_item(cmd))
                            .map(|(cmd, _, _)| (*id, *cmd, false))
                            .collect();
                        break;
                    }
                }
            }
        }
        let mut tips: Vec<Tip> = items
            .into_iter()
            .enumerate()
            .map(|(position, (dropdown_id, cmd, submenu))| Tip {
                anchor: item_anchor(dropdown_id, cmd),
                target: cmd.into(),
                code: Some(
                    code(open, cmd).map_or_else(|| (position + 1).to_string(), str::to_string),
                ),
                action: if submenu {
                    Action::Open(Message::Panels(PanelsMsg::ToggleRibbonDropdown(cmd.to_string())))
                } else {
                    Action::Run(Message::DropdownSelectItem { dropdown_id, cmd })
                },
            })
            .collect();
        if open == extras::CENTERLINES_ID {
            tips.push(dropdown_tip(open, super::widgets::CENTER_LAYER_COMBO));
        }
        if open == extras::REFERENCE_ID {
            tips.push(Tip {
                anchor: item_anchor(open, XREF_FADE),
                target: XREF_FADE.into(),
                code: code(open, XREF_FADE).map(str::to_string),
                action: Action::Run(Message::Xref(XrefMsg::FadeToggle)),
            });
        }
        tips
    }

    /// Whether a button of any tab has tool id `id`.
    pub fn has_tool(&self, id: &str) -> bool {
        (0..self.modules.len()).any(|index| self.module_tips(index).iter().any(|tip| tip.target == id))
    }

    /// What clicking button `button` (its anchor or target, as the `all`
    /// state lists them, coded or not) on tab `tab` sends: a tool runs, a
    /// dropdown or panel opens. For automation.
    pub fn press_message(&self, tab: &str, button: &str) -> Option<Message> {
        let index = self.modules.iter().position(|module| module.id() == tab)?;
        let tip = self
            .module_tips(index)
            .into_iter()
            .find(|tip| tip.anchor == button || tip.target == button)?;
        match tip.action {
            Action::Run(message) | Action::Open(message) => Some(message),
            Action::Tab(_) => None,
        }
    }

    /// The state for automation: level, path, and the codes with whether
    /// their widget showed in the last frame. `all` adds every tab's buttons
    /// and their dropdown items, coded or not.
    pub fn keytips_json(&self, all: bool) -> serde_json::Value {
        use serde_json::json;
        let shown = SHOWN.with(|shown| shown.borrow().clone());
        let entry = |tip: &Tip| {
            json!({
                "code": tip.code,
                "target": tip.target,
                "anchor": tip.anchor,
                "shown": shown.contains(&tip.anchor),
            })
        };
        let mut out = match &self.keytips {
            Some(state) => json!({
                "active": true,
                "level": if state.top { "tabs" } else if self.open_dropdown.is_some() { "items" } else { "tab" },
                "tab": self.modules.get(self.active).map(|m| m.id()),
                "open": self.open_dropdown,
                "path": state.path,
                "typed": state.typed,
                "tips": self.keytip_list().iter().filter(|tip| tip.code.is_some()).map(entry).collect::<Vec<_>>(),
            }),
            None => json!({"active": false}),
        };
        if all {
            let tabs: Vec<_> = (0..self.modules.len())
                .map(|index| {
                    let buttons: Vec<_> = self
                        .module_tips(index)
                        .iter()
                        .map(|tip| {
                            let mut value = entry(tip);
                            let items = self.item_tips(index, &tip.anchor);
                            if !items.is_empty() {
                                value["items"] = items.iter().map(entry).collect();
                            }
                            value
                        })
                        .collect();
                    json!({"tab": self.modules[index].id(), "code": tab_code(self.modules[index].id()), "buttons": buttons})
                })
                .collect();
            out["all"] = json!(tabs);
        }
        out
    }

    /// The hint bar layer and the codes layer.
    pub fn keytip_layers(&self) -> Option<(Element<'_, Message>, Element<'_, Message>)> {
        let state = self.keytips.as_ref()?;
        let tips: Vec<(String, String, bool, f32)> = self
            .keytip_list()
            .into_iter()
            .filter_map(|tip| {
                let code = tip.code?;
                let dropdown = matches!(tip.action, Action::Open(Message::Panels(PanelsMsg::ToggleRibbonDropdown(_))));
                // A collapsed panel's title is centred in a wider box: its
                // text width places the code beside the words.
                let title_w = if tip.anchor.starts_with(COLLAPSED_PREFIX) {
                    text_width(&crate::t!(tip.target.as_ref()), 9.0, iced::Font::default())
                } else {
                    0.0
                };
                code.starts_with(&state.typed)
                    .then_some((tip.anchor, code, dropdown, title_w))
            })
            .collect();
        let mut path = state.path.join(" › ");
        if !state.top {
            path.push_str(" › ");
        }
        path.push_str(&state.typed);
        if path.is_empty() {
            path.push('—');
        }
        let hint = if state.top {
            crate::tr!("keytips", "hint-tabs")
        } else if self.open_dropdown.is_some() || self.collapsed_open.is_some() {
            crate::tr!("keytips", "hint-items")
        } else {
            let module = &self.modules[self.active];
            crate::tr!(
                "keytips",
                "hint-tab",
                tab = crate::i18n::ribbon_module_title(module.id(), module.title())
            )
        };
        let bar = KeyTipLayer {
            tips: Vec::new(),
            typed: 0,
            bar: Some([
                crate::tr!("keytips", "title"),
                crate::tr!("keytips", "typed", path = path),
                hint,
            ]),
        };
        let codes = KeyTipLayer {
            tips,
            typed: state.typed.chars().count(),
            bar: None,
        };
        Some((Element::new(bar), Element::new(codes)))
    }
}

/// Fills the window without taking input. With `bar` it draws the hint bar
/// (beneath open dropdowns); otherwise it draws the codes in an overlay, so
/// they sit above flyouts and dropdowns, after their widgets reported where
/// they are.
struct KeyTipLayer {
    /// (anchor, code, opens a dropdown, collapsed panel title width).
    tips: Vec<(String, String, bool, f32)>,
    /// Characters of a partial code, shown dimmed on matching tips.
    typed: usize,
    bar: Option<[String; 3]>,
}

impl Widget<Message, Theme, Renderer> for KeyTipLayer {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        _tree: &mut widget::Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        _tree: &widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        if let Some(parts) = &self.bar {
            draw_bar(renderer, theme, parts);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        _tree: &'b mut widget::Tree,
        _layout: Layout<'b>,
        _renderer: &Renderer,
        _viewport: &Rectangle,
        _translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.bar
            .is_none()
            .then(|| overlay::Element::new(Box::new(KeyTipOverlay { layer: self })))
    }
}

struct KeyTipOverlay<'b> {
    layer: &'b KeyTipLayer,
}

const PILL_H: f32 = 16.0;
const PILL_TEXT: f32 = 11.0;
const BAR_H: f32 = 24.0;
const BAR_TEXT: f32 = 12.0;

fn bold(renderer: &Renderer) -> iced::Font {
    iced::Font {
        weight: iced::font::Weight::Semibold,
        ..renderer.default_font()
    }
}

pub fn text_width(content: &str, size: f32, font: iced::Font) -> f32 {
    <Renderer as advanced_text::Renderer>::Paragraph::with_text(advanced_text::Text {
        content,
        bounds: Size::INFINITE,
        size: Pixels(size),
        line_height: advanced_text::LineHeight::default(),
        font,
        align_x: advanced_text::Alignment::Left,
        align_y: iced::alignment::Vertical::Top,
        shaping: advanced_text::Shaping::Advanced,
        wrapping: advanced_text::Wrapping::None,
        ellipsis: advanced_text::Ellipsis::None,
        // Hinting is off in the pinned iced: `iced_graphics::text::hint_factor`
        // returns `None`; follow `renderer.hint_factor()` once it is enabled.
        hint_factor: None,
    })
    .min_bounds()
    .width
}

fn draw_text(
    renderer: &mut Renderer,
    content: &str,
    at: Point,
    size: f32,
    font: iced::Font,
    color: Color,
    centered: bool,
    clip: Rectangle,
) {
    renderer.fill_text(
        advanced_text::Text {
            content: content.to_string(),
            bounds: Size::INFINITE,
            size: Pixels(size),
            line_height: advanced_text::LineHeight::default(),
            font,
            align_x: if centered {
                advanced_text::Alignment::Center
            } else {
                advanced_text::Alignment::Left
            },
            align_y: iced::alignment::Vertical::Center,
            shaping: advanced_text::Shaping::Advanced,
            wrapping: advanced_text::Wrapping::None,
            ellipsis: advanced_text::Ellipsis::None,
            // Hinting is off in the pinned iced: `iced_graphics::text::hint_factor`
            // returns `None`; follow `renderer.hint_factor()` once it is enabled.
            hint_factor: None,
        },
        crate::ui::style::text::snap_point(at),
        color,
        clip,
    );
}

/// Pill and text colours: a dark accent-edged pill on dark themes, a light
/// one on light themes.
fn colors(theme: &Theme) -> (Color, Color, Color) {
    let palette = theme.palette();
    let accent = palette.primary.base.color;
    if palette.is_dark {
        (
            Color::from_rgb8(0x0f, 0x2a, 0x36),
            accent,
            Color::from_rgb8(0x7f, 0xe0, 0xff),
        )
    } else {
        (
            Color::from_rgb8(0xe3, 0xf5, 0xfd),
            accent,
            Color::from_rgb8(0x00, 0x4a, 0x6b),
        )
    }
}

impl overlay::Overlay<Message, Theme, Renderer> for KeyTipOverlay<'_> {
    fn layout(&mut self, _renderer: &Renderer, bounds: Size) -> layout::Node {
        layout::Node::new(bounds)
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
    ) {
        let window = layout.bounds();
        let (fill, edge, ink) = colors(theme);
        let font = bold(renderer);
        let mut shown = Vec::new();
        renderer.with_layer(window, |renderer| {
            // Place every code at the first spot, nearest the reference
            // place first, that covers no label, panel title or code placed
            // before it.
            // A collapsed panel's title counts only where its words are.
            let narrow = |id: &str, rect: Rectangle| {
                let title_w = self.layer.tips.iter().find_map(|(anchor, _, _, title_w)| {
                    (*title_w > 0.0 && label_id(anchor) == id).then_some(*title_w)
                });
                match title_w {
                    Some(w) if w < rect.width => Rectangle::new(
                        Point::new(rect.center_x() - w / 2.0, rect.y),
                        Size::new(w, rect.height),
                    ),
                    _ => rect,
                }
            };
            let mut blocked: Vec<Rectangle> = OBSTACLES.with(|ids| {
                ids.borrow()
                    .iter()
                    .filter_map(|id| fresh_bounds(id).map(|rect| narrow(id, rect)))
                    .collect()
            });
            let free = |rect: &Rectangle, blocked: &[Rectangle]| {
                // Touching edges do not count.
                !blocked.iter().any(|other| {
                    other
                        .intersection(rect)
                        .is_some_and(|r| r.width > 1.0 && r.height > 1.0)
                })
            };
            let mut pills: Vec<(&String, &String, Rectangle)> = Vec::new();
            for (anchor, code, dropdown, title_w) in &self.layer.tips {
                let Some(b) = fresh_bounds(anchor) else {
                    continue;
                };
                let width = text_width(code, PILL_TEXT, font) + 10.0;
                let rects: Vec<Rectangle> = pill_candidates(anchor, b, width, *dropdown, *title_w)
                    .into_iter()
                    .map(|center| {
                        let x = (center.x - width / 2.0)
                            .clamp(window.x, (window.width - width).max(window.x));
                        let y = (center.y - PILL_H / 2.0)
                            .clamp(window.y, (window.height - PILL_H).max(window.y));
                        Rectangle::new(Point::new(x, y), Size::new(width, PILL_H))
                    })
                    .collect();
                let Some(&first) = rects.first() else {
                    continue;
                };
                let pill = rects
                    .iter()
                    .copied()
                    .find(|rect| free(rect, &blocked))
                    .unwrap_or(first);
                blocked.push(pill);
                pills.push((anchor, code, pill));
            }
            for (anchor, code, pill) in pills {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: pill,
                        border: Border {
                            color: edge,
                            width: 1.0,
                            radius: (PILL_H / 2.0).into(),
                        },
                        shadow: Shadow {
                            color: Color::BLACK.scale_alpha(0.6),
                            offset: Vector::new(0.0, 1.0),
                            blur_radius: 4.0,
                        },
                        snap: true,
                    },
                    Background::Color(fill),
                );
                // The part already typed is dimmed.
                let split = code
                    .char_indices()
                    .nth(self.layer.typed)
                    .map_or(code.len(), |(at, _)| at);
                let (done, rest) = code.split_at(split);
                let done_w = text_width(done, PILL_TEXT, font);
                let rest_w = text_width(rest, PILL_TEXT, font);
                let left = pill.center_x() - (done_w + rest_w) / 2.0;
                let clip = Rectangle {
                    width: pill.width + 2.0,
                    ..pill
                };
                if !done.is_empty() {
                    draw_text(
                        renderer,
                        done,
                        Point::new(left, pill.center_y() - 0.5),
                        PILL_TEXT,
                        font,
                        ink.scale_alpha(0.45),
                        false,
                        clip,
                    );
                }
                draw_text(
                    renderer,
                    rest,
                    Point::new(left + done_w, pill.center_y() - 0.5),
                    PILL_TEXT,
                    font,
                    ink,
                    false,
                    clip,
                );
                shown.push(anchor.clone());
            }
        });
        SHOWN.with(|cell| *cell.borrow_mut() = shown);
        crate::ui::wrap_bar::end_frame();
    }
}

/// The hint bar under the ribbon: title, the typed path and what to do next.
fn draw_bar(renderer: &mut Renderer, theme: &Theme, parts: &[String; 3]) {
    let Some(ribbon) = fresh_bounds(RIBBON_AREA) else {
        return;
    };
    let (fill, edge, ink) = colors(theme);
    let font = bold(renderer);
    // Under a minimized ribbon's open popup, which hangs below the ribbon.
    let top = fresh_bounds(super::minimize::POPUP_ID).map_or(ribbon.y + ribbon.height, |popup| {
        (popup.y + popup.height).max(ribbon.y + ribbon.height)
    });
    let bar = Rectangle::new(Point::new(ribbon.x, top), Size::new(ribbon.width, BAR_H));
    renderer.fill_quad(
        renderer::Quad {
            bounds: bar,
            border: Border::default(),
            shadow: Shadow::default(),
            snap: true,
        },
        Background::Color(fill),
    );
    renderer.fill_quad(
        renderer::Quad {
            bounds: Rectangle::new(bar.position(), Size::new(bar.width, 1.0)),
            border: Border::default(),
            shadow: Shadow::default(),
            snap: true,
        },
        Background::Color(edge),
    );
    let mut x = bar.x + 12.0;
    let y = bar.center_y();
    let regular = renderer.default_font();
    for (index, part) in parts.iter().enumerate() {
        let (part_font, color) = match index {
            0 => (font, ink),
            1 => (regular, ink),
            _ => (regular, ink.scale_alpha(0.6)),
        };
        draw_text(
            renderer,
            part,
            Point::new(x, y),
            BAR_TEXT,
            part_font,
            color,
            false,
            bar,
        );
        x += text_width(part, BAR_TEXT, part_font) + 18.0;
    }
}

/// Anchor for the whole ribbon (the hint bar sits under it).
pub(super) fn ribbon_area<'a>(el: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    anchor(RIBBON_AREA, el)
}

/// Spots for a code on its widget, nearest the reference ribbon's place
/// first: under a tab's label; with its corner at the icon's centre on
/// quick-access, small and slide-out buttons; under a large button's label or
/// on a large dropdown's arrow strip; beside a panel title (the reference
/// centres it on the title) or on the corner launcher. Menu rows of dropdown
/// lists, which the reference gives no codes, carry it at their right end.
/// Later spots move off a label: the icon's other corners, a combo box's
/// arrow, above the label, beside the widget.
fn pill_candidates(
    anchor: &str,
    b: Rectangle,
    width: f32,
    dropdown: bool,
    title_w: f32,
) -> Vec<Point> {
    let corner = |x: f32, y: f32| Point::new(x + width / 2.0, y + PILL_H / 2.0);
    let left_corner = |x: f32, y: f32| Point::new(x - width / 2.0, y + PILL_H / 2.0);
    let label = fresh_bounds(&label_id(anchor));
    if anchor.starts_with("tab:") {
        return vec![Point::new(
            b.center_x(),
            b.y + b.height - 4.0 + PILL_H / 2.0,
        )];
    }
    if anchor.starts_with("qa:")
        || anchor == super::widgets::UNDO_HISTORY_ID
        || anchor == super::widgets::REDO_HISTORY_ID
    {
        return vec![
            corner(b.x + 14.0, b.center_y()),
            Point::new(b.x + 14.0, b.center_y()),
        ];
    }
    if anchor.ends_with("_LAUNCHER") {
        return vec![
            b.center(),
            Point::new(b.x + b.width + 2.0 + width / 2.0, b.center_y()),
            Point::new(b.center_x(), b.y - 1.0 - PILL_H / 2.0),
            Point::new(b.x - 2.0 - width / 2.0, b.center_y()),
        ];
    }
    if anchor.ends_with("_extension") || anchor.starts_with(COLLAPSED_PREFIX) {
        let mut title = label.unwrap_or(b);
        if title_w > 0.0 && title_w < title.width {
            title = Rectangle::new(
                Point::new(title.center_x() - title_w / 2.0, title.y),
                Size::new(title_w, title.height),
            );
        }
        let mut spots = vec![
            Point::new(title.x + title.width + 3.0 + width / 2.0, title.center_y()),
            Point::new(title.x - 3.0 - width / 2.0, title.center_y()),
            Point::new(title.center_x(), title.y - PILL_H / 2.0 - 1.0),
        ];
        if b.height >= 40.0 {
            spots.insert(0, Point::new(b.center_x(), b.y + b.height + 1.0));
        }
        return spots;
    }
    let slide_out_item = anchor
        .split_once('/')
        .is_some_and(|(parent, _)| parent.ends_with("_extension"));
    if anchor.contains('/') && !slide_out_item && b.width >= 60.0 {
        return vec![
            Point::new(b.x + b.width - width / 2.0 - 4.0, b.center_y()),
            Point::new(b.x + width / 2.0 + 2.0, b.center_y()),
        ];
    }
    if b.height >= 40.0 {
        let label = label.unwrap_or(Rectangle::new(
            Point::new(b.x, b.y + b.height - 18.0),
            Size::new(b.width, 14.0),
        ));
        let icon = Point::new(b.center_x(), (b.y + label.y) / 2.0);
        let mut spots = Vec::new();
        if dropdown {
            // The arrow lies under the label.
            spots.push(Point::new(
                b.center_x(),
                b.y + b.height - crate::ui::style::ribbon_metrics::LARGE_ARROW_BOTTOM,
            ));
        }
        spots.extend([
            Point::new(b.center_x(), label.y + label.height + 1.0 + PILL_H / 2.0),
            corner(icon.x, icon.y),
            left_corner(icon.x, icon.y),
            Point::new(b.center_x(), label.y - 1.0 - PILL_H / 2.0),
            icon,
        ]);
        return spots;
    }
    let icon = Point::new(b.x + (b.width / 2.0).min(15.0), b.center_y());
    let mut spots = vec![corner(icon.x, icon.y), icon, left_corner(icon.x, icon.y)];
    if b.width >= 60.0 {
        // A combo box: on its arrow, at the right end.
        spots.push(Point::new(b.x + b.width - width / 2.0 - 2.0, b.center_y()));
    }
    spots.extend([
        corner(icon.x, icon.y - PILL_H),
        left_corner(icon.x, icon.y - PILL_H),
        Point::new(b.x - 2.0 - width / 2.0, b.center_y()),
        Point::new(b.x + b.width + 2.0 + width / 2.0, b.center_y()),
        Point::new(icon.x, b.y + b.height + PILL_H / 2.0 - 2.0),
    ]);
    spots
}

#[cfg(test)]
mod tests {
    use crate::ui::messages::PanelsMsg;
    use super::super::layout::{default_qat, QatBuiltin, QatItem, RibbonLayout};
    use super::{qat_codes, Ribbon};

    fn some(list: &[&str]) -> Vec<Option<String>> {
        list.iter().map(|code| Some(code.to_string())).collect()
    }

    #[test]
    fn quick_access_codes_keep_the_reference_ones_and_number_the_rest() {
        assert_eq!(
            qat_codes(&default_qat()),
            some(&["1", "2", "3", "4", "6", "7", "8"])
        );

        // Others take 5, 9, then 01... in order; a separator takes none.
        let mut items = default_qat();
        items.insert(3, QatItem::Separator);
        items.push(QatItem::Command("HATCH".into()));
        items.push(QatItem::Builtin(QatBuiltin::LayerCombo));
        items.push(QatItem::Command("ZOOM E".into()));
        let got = qat_codes(&items);
        assert_eq!(got[3], None);
        assert_eq!(got[8..], some(&["5", "9", "01"]));

        // Without Save its 3 is free for the next item.
        let items = vec![
            QatItem::Command("QNEW".into()),
            QatItem::Command("HATCH".into()),
            QatItem::Command("LINE".into()),
            QatItem::Command("CIRCLE".into()),
        ];
        assert_eq!(qat_codes(&items), some(&["1", "2", "3", "4"]));
    }

    #[test]
    fn past_nine_the_codes_go_01_to_09_then_0a_to_0z_without_repeating() {
        let many: Vec<QatItem> = (0..60)
            .map(|i| QatItem::Command(format!("CMD{i}")))
            .collect();
        let got: Vec<String> = qat_codes(&many).into_iter().flatten().collect();
        assert_eq!(got.len(), 9 + 9 + 26);
        assert_eq!(got[9], "01");
        assert_eq!(got[18], "0A");
        assert_eq!(got.last().map(String::as_str), Some("0Z"));
        let mut unique = got.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), got.len());
    }

    #[test]
    fn a_repeated_item_in_a_saved_toolbar_is_dropped_so_anchors_stay_unique() {
        let layout = RibbonLayout {
            qat: vec![
                QatItem::Command("HATCH".into()),
                QatItem::Separator,
                QatItem::Command("hatch".into()),
                QatItem::Command("LINE".into()),
                QatItem::Builtin(QatBuiltin::LayerCombo),
                QatItem::Builtin(QatBuiltin::LayerCombo),
            ],
            ..RibbonLayout::default()
        };
        let mut ribbon = Ribbon::default();
        ribbon.set_layout(layout);
        assert_eq!(
            ribbon.layout().qat,
            [
                QatItem::Command("HATCH".into()),
                QatItem::Separator,
                QatItem::Command("LINE".into()),
                QatItem::Builtin(QatBuiltin::LayerCombo),
            ]
        );
        let tips = ribbon.qat_tips();
        assert_eq!(tips.len(), 3);
        // A hidden toolbar offers no key tips.
        ribbon.layout.qat_hidden = true;
        assert!(ribbon.qat_tips().is_empty());
        ribbon.layout.qat_hidden = false;
        let mut anchors: Vec<&str> = tips.iter().map(|tip| tip.anchor.as_str()).collect();
        anchors.sort_unstable();
        anchors.dedup();
        assert_eq!(anchors.len(), tips.len());
    }

    #[test]
    fn a_toolbar_list_gets_a_key_tip_that_opens_its_list() {
        let mut ribbon = Ribbon::default();
        ribbon.set_layout(RibbonLayout {
            qat: vec![
                QatItem::Builtin(QatBuiltin::Color),
                QatItem::Builtin(QatBuiltin::CenterLayer),
            ],
            ..RibbonLayout::default()
        });
        let tips = ribbon.qat_tips();
        assert_eq!(tips.len(), 2);
        for (tip, id) in tips.iter().zip(["QAT_COLOR", "QAT_CENTER_LAYER"]) {
            assert_eq!(tip.target, id);
            assert!(matches!(
                &tip.action,
                super::Action::Open(crate::ui::message::Message::Panels(PanelsMsg::ToggleRibbonDropdown(open))) if open == id
            ));
        }
    }
}
