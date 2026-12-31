// Command system — trait for interactive CAD commands.
//
// Each tool that requires user interaction (point picks, object selection,
// numeric input) implements `CadCommand`.  The active command receives
// viewport events from main.rs and returns `CmdResult` tokens that tell
// the host what to do next.

pub use crate::entities::transform::{
    CompiledStretchAreas, EntityTransform, StretchArea, StretchAreaError, WorkingPlane,
    MAX_STRETCH_POLYGON_POINTS,
};
pub use crate::snap::{DeferredPick, DimensionAssociationSource, TangentObject};

pub mod aliases;
pub mod prompt;
pub mod requests;
pub mod result;

pub use crate::scene::dimension_assoc::ReassociateTarget;
use crate::scene::model::hatch_model::HatchModel;
pub use crate::scene::model::loft_command_model::{LoftOptions, LoftSectionSelection};
pub use crate::scene::model::sweep_model::{ExtrudeMode, SweepOptions};
use crate::scene::model::wire_model::WireModel;
use crate::scene::Scene;
pub use crate::scene::{AreaPreviewRegion, AreaPreviewSource};
pub use crate::snap::PointPickContext;
use document::{EntityType, Handle};
use glam::DVec3;

/// Dash and gap, in screen pixels, of tracking and alignment lines.
pub const TRACKING_DASH_PX: [f32; 2] = [6.0, 4.0];

#[derive(Clone, Debug)]
pub enum HatchEditOperation {
    Appearance {
        color: Option<document::types::Color>,
        layer: Option<String>,
        transparency: Option<document::types::Transparency>,
    },
    Update {
        origin: Option<(f64, f64)>,
        store_origin: bool,
        disassociate: bool,
        style: Option<document::entities::HatchStyleType>,
        annotative: Option<bool>,
    },
    RecreateBoundary {
        associate: bool,
        region: bool,
    },
    BeginAssociate,
    /// Add boundaries to the hatch: by internal points, or by selecting
    /// objects first.
    PickBoundary {
        select: bool,
    },
    AssociatePaths(Vec<document::entities::BoundaryPath>),
    DrawOrderBoundary {
        above: bool,
    },
    Separate,
    AddBoundaries(Vec<Handle>),
    RemoveBoundaries(Vec<Handle>),
    DrawOrderFront,
    DrawOrderBack,
}

#[derive(Clone)]
pub struct SelectionEntity {
    pub handle: Handle,
    pub entity: EntityType,
    pub surface_area: Option<f64>,
}

/// Live preview shown while a selection-gathering command hovers a target.
#[derive(Default)]
pub struct SelectionHoverPreview {
    pub wires: Vec<WireModel>,
    pub hatches: Vec<HatchModel>,
    /// Entities the preview replaces: hidden while it shows, so the original
    /// fill does not draw through the restyled one.
    pub hidden: Vec<Handle>,
}

#[derive(Clone, Debug)]
pub enum DimensionAssociationInput {
    Infer(Option<Handle>),
    Explicit(Vec<Option<DimensionAssociationSource>>),
}

/// One unit of input to the active command's step machine.
///
/// Every input source — the GUI command line, the headless automation feeder,
/// dynamic input, the plugin API, and the viewport (clicks / picks / selection
/// / tangent) — translates its raw input into one of these and routes it
/// through `OpenCADStudio::feed_command`, so a single place drives the command
/// regardless of where the step came from.
///
/// Variants are wired up incrementally as each source is migrated onto
/// `feed_command`; `#[allow(dead_code)]` covers those not yet constructed.
#[allow(dead_code)]
#[derive(Clone)]
pub enum StepInput {
    /// A coordinate (`on_point`).
    Point(DVec3),
    /// A typed token: keyword, option letter, distance, or value
    /// (`on_text_input`).
    Text(String),
    /// An object pick (`on_entity_pick`).
    EntityPick(Handle, DVec3),
    /// A sub-structure pick — vertex / edge / face (`on_structure_pick`).
    StructurePick(Handle, DVec3),
    /// A completed selection set (`on_selection_complete`).
    SelectionComplete(Vec<Handle>),
    /// A tangent-snap target (`on_tangent_point`).
    Tangent(TangentObject, DVec3),
    /// The text / MText editor closed, with its commit flag (`on_editor_closed`).
    EditorClosed(bool),
    /// Advance / finish the current step — Enter, or Space-as-Enter (`on_enter`).
    Enter,
    /// Cancel the command (`on_escape`).
    Escape,
}

/// Generic interactive front-end for a single-value setting command (PDMODE,
/// PDSIZE, LTSCALE, CELTSCALE, …). Bare `<name>` enters this command, which
/// prompts for one value and then delegates to the existing inline
/// `<name> <value>` handler via [`CmdResult::Dispatch`]. A bare Enter delegates
/// to `<name> ` (trailing space) so the inline handler reports the current
/// value. Keeps the value math + persistence in the one inline place while
/// making the command prompt for its argument step-by-step.
pub struct ValuePromptCommand {
    name: &'static str,
    prompt: &'static str,
}

impl ValuePromptCommand {
    pub fn new(name: &'static str, prompt: &'static str) -> Self {
        Self { name, prompt }
    }
}

impl CadCommand for ValuePromptCommand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn prompt(&self) -> String {
        crate::t!(self.prompt).into_owned()
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let t = text.trim();
        if t.is_empty() {
            Some(CmdResult::Dispatch(format!("{} ", self.name)))
        } else {
            Some(CmdResult::Dispatch(format!("{} {t}", self.name)))
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        // A value command takes no point; ignore stray clicks, keep prompting.
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        // Bare Enter → report the current value via the inline handler.
        CmdResult::Dispatch(format!("{} ", self.name))
    }
}

/// One-value prompt that preserves spaces and letter casing. This is intended
/// for symbol names entered through the command line, where a space belongs to
/// the value instead of submitting the current token.
pub struct FreeTextValuePromptCommand {
    name: &'static str,
    /// A fixed prompt, or one made when the command starts (its options
    /// listed from what there is now).
    prompt: std::borrow::Cow<'static, str>,
}

impl FreeTextValuePromptCommand {
    pub fn new(name: &'static str, prompt: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            name,
            prompt: prompt.into(),
        }
    }
}

impl CadCommand for FreeTextValuePromptCommand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn prompt(&self) -> String {
        crate::t!(&self.prompt).into_owned()
    }

    fn input_kind(&self) -> InputKind {
        InputKind::FreeText
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        Some(CmdResult::Dispatch(format!(
            "{} {}",
            self.name,
            text.trim()
        )))
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Dispatch(format!("{} ", self.name))
    }
}

/// Interactive pick for `UCS FACE` and `UCS OBJECT`.
///
/// Hands the picked entity to the inline `UCS FACE <handle> <x,y,z>` /
/// `UCS OBJECT <handle>` handler via [`CmdResult::Dispatch`], so the plane
/// construction lives in one place whether the user clicked or typed the
/// arguments. For a face the click lands *on the solid's surface*
/// (`entity_pick_uses_surface_point`) and that point becomes the plane
/// origin; for an object it picks the nearer end of a line
/// or arc and a circle's X direction.
pub struct UcsPickCommand {
    /// `true` picks a solid face; `false` picks a planar entity.
    pub face: bool,
}

impl CadCommand for UcsPickCommand {
    fn name(&self) -> &'static str {
        "UCS"
    }

    fn prompt(&self) -> String {
        if self.face {
            crate::t!("UCS FACE  Select a face to draw on:").into_owned()
        } else {
            crate::t!("UCS OBJECT  Select object to align UCS:").into_owned()
        }
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_entity_pick(&mut self, handle: Handle, pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        if !self.face {
            // The pick picks the line's end, the arc's end or the circle's
            // X direction.
            return CmdResult::Dispatch(format!(
                "UCS OBJECT {:X} {},{},{}",
                handle.value(),
                pt.x,
                pt.y,
                pt.z
            ));
        }
        // Hex handle and comma-separated coordinates are what the inline
        // parser reads back. Full `{}` precision, not a rounded format: the
        // point has to stay on the face for the planar-face lookup.
        CmdResult::Dispatch(format!(
            "UCS FACE {:X} {},{},{}",
            handle.value(),
            pt.x,
            pt.y,
            pt.z
        ))
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }
}

impl crate::command::EntityPickOptions for UcsPickCommand {
    fn entity_pick_includes_fills(&self) -> bool {
        self.face
    }
    fn entity_pick_uses_surface_point(&self) -> bool {
        self.face
    }
    /// A face pick outlines the face under the cursor instead of the whole
    /// solid (`refresh_ducs_face_highlight`).
    fn entity_pick_highlights_hover(&self) -> bool {
        !self.face
    }
}

/// Interactive front-end for RENAME. Prompts for the object type (as clickable
/// buttons), then the current name, then the new name, and delegates to the
/// inline `RENAME <type> <old> <new>` handler via [`CmdResult::Dispatch`] — the
/// rename logic stays in one place while the command prompts step by step like
/// every other command instead of only working with all three arguments typed
/// on one line.
pub struct RenameCommand {
    step: RenameStep,
}

enum RenameStep {
    Type,
    Old { ty: String },
    New { ty: String, old: String },
}

impl RenameCommand {
    /// `(button label, keyword)` for the object types the inline handler can
    /// actually rename.
    const TYPES: [(&'static str, &'static str); 7] = [
        ("Layer", "LAYER"),
        ("Block", "BLOCK"),
        ("Text style", "STYLE"),
        ("Dim style", "DIMSTYLE"),
        ("Linetype", "LINETYPE"),
        ("UCS", "UCS"),
        ("View", "VIEW"),
    ];

    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self {
            step: RenameStep::Type,
        }
    }
}

impl CadCommand for RenameCommand {
    fn name(&self) -> &'static str {
        "RENAME"
    }

    fn prompt(&self) -> String {
        match &self.step {
            RenameStep::Type => crate::t!("RENAME  Select the object type to rename:").into_owned(),
            RenameStep::Old { ty } => crate::t!(
                "RENAME %{type}  Enter the current name:",
                type = ty
            )
            .into_owned(),
            RenameStep::New { ty, old } => crate::t!(
                "RENAME %{type}  Rename \"%{old}\" to:",
                type = ty,
                old = old
            )
            .into_owned(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            RenameStep::Type => Self::TYPES
                .iter()
                .map(|(label, keyword)| CmdOption::new(label, keyword))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let t = text.trim();
        if t.is_empty() {
            // Keep prompting for the current step.
            return None;
        }
        // NOTE: a consumed-but-still-prompting input must return
        // `Some(NeedPoint)` (reprint the prompt), NOT `None` — the driver
        // treats `None` as "not consumed" and offers the same text to the
        // command a second time, which would advance two steps at once.
        match &self.step {
            RenameStep::Type => {
                // Accept a known type (or a common alias); re-prompt otherwise so
                // a typo doesn't advance to a rename that can't happen.
                let canonical = match t.to_uppercase().as_str() {
                    "LAYER" | "LA" => "LAYER",
                    "BLOCK" | "B" => "BLOCK",
                    "STYLE" | "TEXTSTYLE" | "ST" | "S" => "STYLE",
                    "DIMSTYLE" | "D" => "DIMSTYLE",
                    "LINETYPE" | "LTYPE" | "LT" => "LINETYPE",
                    "UCS" | "U" => "UCS",
                    "VIEW" | "VI" | "V" => "VIEW",
                    _ => return Some(CmdResult::NeedPoint),
                };
                self.step = RenameStep::Old {
                    ty: canonical.to_string(),
                };
                Some(CmdResult::NeedPoint)
            }
            RenameStep::Old { ty } => {
                self.step = RenameStep::New {
                    ty: ty.clone(),
                    old: t.to_string(),
                };
                Some(CmdResult::NeedPoint)
            }
            RenameStep::New { ty, old } => Some(CmdResult::Dispatch(format!(
                "RENAME {ty} \"{old}\" \"{t}\""
            ))),
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        // A rename takes no point; ignore stray clicks and keep prompting.
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        // Bare Enter with nothing typed cancels, like the other prompt commands.
        CmdResult::Cancel
    }
}

inventory::submit!(crate::command::CommandStart::new(
    &["-RENAME"],
    || Box::new(RenameCommand::new())
));

/// Interactive front-end for USERI / USERR — the five integer / real user
/// registers in the drawing header. They take two inputs (which register, then
/// the value), so they prompt for the register as clickable `1`–`5` buttons and
/// then the value, and delegate to the inline `USERI <n> <value>` handler.
pub struct UserRegCommand {
    /// `"USERI"` or `"USERR"`.
    name: &'static str,
    /// Chosen register 1–5 once the first step is answered.
    slot: Option<u8>,
}

impl UserRegCommand {
    pub fn new(name: &'static str) -> Self {
        Self { name, slot: None }
    }
}

impl CadCommand for UserRegCommand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn prompt(&self) -> String {
        match self.slot {
            None => crate::t!("%{name}  which register?  [1-5]:", name = self.name).into_owned(),
            Some(n) => {
                crate::t!("%{name}%{slot}  new value:", name = self.name, slot = n).into_owned()
            }
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.slot {
            None => (1..=5)
                .map(|n| CmdOption::new(&n.to_string(), &n.to_string()))
                .collect(),
            Some(_) => Vec::new(),
        }
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let t = text.trim();
        if t.is_empty() {
            return None;
        }
        match self.slot {
            None => {
                // Accept a register 1–5; re-prompt on anything else. Consumed
                // either way (`Some(NeedPoint)`) — `None` would feed the same
                // text to the command a second time.
                if let Ok(n @ 1..=5) = t.parse::<u8>() {
                    self.slot = Some(n);
                }
                Some(CmdResult::NeedPoint)
            }
            // The inline handler validates the value (int vs real) and reports
            // usage if it doesn't parse, so just hand the whole line over.
            Some(n) => Some(CmdResult::Dispatch(format!("{} {n} {t}", self.name))),
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}

/// Generic interactive front-end for a keyword sub-verb command (ATTDISP,
/// LAYERSTATE, SCALELISTEDIT, VIEW…). Bare `<name>` enters this command, which
/// shows the sub-verbs as clickable buttons; picking one either dispatches
/// `<name> <keyword>` straight away (an action verb) or, when the verb needs an
/// argument, prompts for it and then dispatches `<name> <keyword> <value>`.
/// Delegates to the existing inline `<name> …` handler so the logic stays in
/// one place, the way [`ValuePromptCommand`] does for single values.
pub struct KeywordCommand {
    name: &'static str,
    prompt: &'static str,
    /// `(button label, keyword, value prompt)`. A `Some` value prompt means the
    /// verb takes one argument collected in a second step; `None` acts alone.
    options: Vec<(&'static str, &'static str, Option<&'static str>)>,
    /// Set once a value-taking verb is chosen: `(keyword, value prompt)`.
    pending: Option<(&'static str, &'static str)>,
    /// Keyword a bare Enter dispatches at the verb step (`<Default>` prompts,
    /// e.g. PLAN's `<Current>`). `None` = Enter cancels, as before.
    default: Option<&'static str>,
    /// Short keys standing for a keyword (`2` → `WIREFRAME2D`), matched
    /// before the keywords themselves.
    aliases: &'static [(&'static str, &'static str)],
}

impl KeywordCommand {
    /// Set the verb a bare Enter dispatches (shown as `<Default>` in prompts).
    pub fn with_default(mut self, kw: &'static str) -> Self {
        self.default = Some(kw);
        self
    }

    /// Accept short keys for keywords, as `(key, keyword)` pairs.
    pub fn with_aliases(mut self, aliases: &'static [(&'static str, &'static str)]) -> Self {
        self.aliases = aliases;
        self
    }

    pub fn new(
        name: &'static str,
        prompt: &'static str,
        options: Vec<(&'static str, &'static str, Option<&'static str>)>,
    ) -> Self {
        Self {
            name,
            prompt,
            options,
            pending: None,
            default: None,
            aliases: &[],
        }
    }
}

/// The option a typed word means: its keyword or label in full, or a start of
/// one that no other option shares.
pub fn match_cmd_option<'a>(
    options: &'a [(&'static str, &'static str, Option<&'static str>)],
    text: &str,
) -> Option<&'a (&'static str, &'static str, Option<&'static str>)> {
    let t = text.trim();
    let up = t.to_uppercase();
    if up.is_empty() {
        return None;
    }
    // 1. Exact match on keyword or label (case-insensitive)
    if let Some(opt) = options
        .iter()
        .find(|(label, k, _)| k.eq_ignore_ascii_case(&up) || label.eq_ignore_ascii_case(t))
    {
        return Some(opt);
    }
    // 2. Unambiguous prefix match on keyword or label (e.g. "A" -> "ABOVE", "L" -> "LEFT")
    let matches: Vec<_> = options
        .iter()
        .filter(|(label, k, _)| {
            k.to_uppercase().starts_with(&up) || label.to_uppercase().starts_with(&up)
        })
        .collect();
    if matches.len() == 1 {
        return Some(matches[0]);
    }
    None
}

impl CadCommand for KeywordCommand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn prompt(&self) -> String {
        match self.pending {
            Some((_, value_prompt)) => crate::t!(value_prompt).into_owned(),
            None => crate::t!(self.prompt).into_owned(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.pending {
            Some(_) => Vec::new(),
            None => self
                .options
                .iter()
                .map(|(label, keyword, _)| CmdOption::new(label, keyword))
                .collect(),
        }
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let t = text.trim();
        if t.is_empty() {
            return None;
        }
        match self.pending {
            // Second step: the argument for the already-chosen verb.
            Some((keyword, _)) => Some(CmdResult::Dispatch(format!("{} {keyword} {t}", self.name))),
            // First step: match the typed / clicked token to a sub-verb.
            // Consumed inputs that keep prompting return `Some(NeedPoint)` —
            // `None` would hand the same text to the command a second time.
            None => {
                // A leading underscore marks the English keyword, as in scripts.
                let t = t.strip_prefix('_').unwrap_or(t);
                let t = self
                    .aliases
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(t))
                    .map_or(t, |(_, keyword)| keyword);
                let Some((_, keyword, value_prompt)) = match_cmd_option(&self.options, t) else {
                    // Unknown verb — keep prompting rather than dispatch garbage.
                    return Some(CmdResult::ReportError(
                        crate::t!("Invalid option keyword.").into_owned(),
                    ));
                };
                match value_prompt {
                    Some(vp) => {
                        self.pending = Some((keyword, vp));
                        Some(CmdResult::NeedPoint)
                    }
                    None => Some(CmdResult::Dispatch(format!("{} {keyword}", self.name))),
                }
            }
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        // Bare Enter at the verb step runs the default verb when one is set.
        if self.pending.is_none() {
            if let Some(kw) = self.default {
                return CmdResult::Dispatch(format!("{} {kw}", self.name));
            }
        }
        CmdResult::Cancel
    }
}

/// Generic interactive front-end for a two-argument command (LAYMRG source +
/// target, SETVAR variable + value…). Prompts for the two values in turn and
/// dispatches `<name> <first> <second>` to the existing inline handler. A bare
/// Enter on the second value dispatches `<name> <first>` (no second token) so a
/// getter-style command (SETVAR reading a variable) still works.
pub struct TwoValuePromptCommand {
    name: &'static str,
    prompt1: &'static str,
    prompt2: &'static str,
    first: Option<String>,
}

impl TwoValuePromptCommand {
    pub fn new(name: &'static str, prompt1: &'static str, prompt2: &'static str) -> Self {
        Self {
            name,
            prompt1,
            prompt2,
            first: None,
        }
    }
}

impl CadCommand for TwoValuePromptCommand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn prompt(&self) -> String {
        match &self.first {
            None => crate::t!(self.prompt1).into_owned(),
            Some(_) => crate::t!(self.prompt2).into_owned(),
        }
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    /// MODEMACRO's value is a string with spaces in it.
    fn is_free_text_step(&self) -> bool {
        self.first
            .as_deref()
            .is_some_and(|first| first.eq_ignore_ascii_case("MODEMACRO"))
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let t = text.trim();
        match &self.first {
            None => {
                if t.is_empty() {
                    return None;
                }
                self.first = Some(t.to_string());
                // Consumed; `None` here would feed the same text back as the
                // second value and dispatch `<name> <x> <x>` in one step.
                Some(CmdResult::NeedPoint)
            }
            Some(first) => Some(CmdResult::Dispatch(if t.is_empty() {
                format!("{} {first}", self.name)
            } else {
                format!("{} {first} {t}", self.name)
            })),
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        match &self.first {
            // Enter on the second step with nothing typed = report / no-op form.
            Some(first) => CmdResult::Dispatch(format!("{} {first}", self.name)),
            None => CmdResult::Cancel,
        }
    }
}

// ── Script prompt sequences (-LAYER, -PURGE, -STYLE …) ─────────────────────

/// What a [`ScriptPromptCommand`] does next, decided from the answers so far.
pub enum PromptStep {
    /// Ask: translated prompt, the answer a bare Enter gives (`None` = Enter
    /// ends the command), and the option buttons `(label, keyword)`.
    Ask(String, Option<String>, Vec<(&'static str, &'static str)>),
    /// Every answer is in: dispatch this command line to the inline handler.
    Run(String),
    /// The last answer does not fit its prompt: drop it, say why, ask again.
    Retry(&'static str),
    /// End quietly.
    Finish,
}

/// Reads the answers of a prompt sequence in order; a flow is written as the
/// prompts it asks, and the first one without an answer yet becomes the
/// current prompt (returned as `Err`).
pub struct PromptAnswers<'a> {
    answers: &'a [String],
    pos: usize,
}

impl<'a> PromptAnswers<'a> {
    pub fn new(answers: &'a [String]) -> Self {
        Self { answers, pos: 0 }
    }

    /// Free text (a name, a list, a path).
    pub fn text(&mut self, prompt: String, default: Option<String>) -> Result<String, PromptStep> {
        let answer = self.answers.get(self.pos).cloned();
        self.pos += 1;
        answer.ok_or(PromptStep::Ask(prompt, default, Vec::new()))
    }

    /// One of `options` `(label, keyword)`: the full label or keyword, or the
    /// label's capitalised short form and anything longer (`LA`, `LAY` for
    /// `LAyers`). `default` is the keyword a bare Enter picks.
    pub fn keyword(
        &mut self,
        prompt: String,
        default: Option<&str>,
        options: &[(&'static str, &'static str)],
    ) -> Result<&'static str, PromptStep> {
        let Some(answer) = self.answers.get(self.pos) else {
            return Err(PromptStep::Ask(
                prompt,
                default.map(str::to_string),
                options.to_vec(),
            ));
        };
        self.pos += 1;
        options
            .iter()
            .find(|(label, keyword)| keyword_matches(label, keyword, answer))
            .map(|(_, keyword)| *keyword)
            .ok_or(PromptStep::Retry("Invalid option keyword."))
    }

    /// The answer as typed, at a prompt that also shows `options` as
    /// buttons (a value or a keyword, the caller tells them apart).
    pub fn answer(
        &mut self,
        prompt: String,
        default: Option<String>,
        options: &[(&'static str, &'static str)],
    ) -> Result<String, PromptStep> {
        let answer = self.answers.get(self.pos).cloned();
        self.pos += 1;
        answer.ok_or(PromptStep::Ask(prompt, default, options.to_vec()))
    }

    pub fn yes_no(&mut self, prompt: String, default: bool) -> Result<bool, PromptStep> {
        let default = if default { "Y" } else { "N" };
        Ok(self.keyword(prompt, Some(default), &[("Yes", "Y"), ("No", "N")])? == "Y")
    }

    pub fn number(&mut self, prompt: String, default: f64) -> Result<f64, PromptStep> {
        let answer = self.text(prompt, Some(default.to_string()))?;
        answer
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or(PromptStep::Retry("Invalid input."))
    }
}

/// A typed option matches its full keyword or label, or the label's
/// capitalised letters (`LA` in `LAyers`, `ST` in `textSTyles`) followed by
/// more of the same word.
/// The halo a command rings `entity` with (a first pick, a source, a
/// candidate) in `color`: `WireModel::SELECTED`, `HOVER` or `REMOVE`. `None`
/// for an object without a curve to ring.
pub fn entity_halo(entity: &EntityType, color: [f32; 4]) -> Option<WireModel> {
    let curve = crate::entities::curve::entity_curve(entity)?;
    let points = curve.tessellate(8.0);
    (points.len() >= 2).then(|| WireModel::halo(&entity.common().handle.value().to_string(), points, color))
}

/// The selection halo of a pick at `point` on `entity`: the polyline segment
/// under it, or the whole object — the part its hover ringed.
pub fn pick_halo(entity: &EntityType, point: DVec3) -> Option<WireModel> {
    let points = crate::scene::sub_select::picked_segment_points(entity, point)?;
    Some(WireModel::halo(&entity.common().handle.value().to_string(), points, WireModel::SELECTED))
}

/// The selection halo of a constraint reference on `entity`: its segment,
/// the segment holding its point, or the whole object.
pub fn reference_halo(
    entity: &EntityType,
    reference: crate::scene::parametric_constraints::ParametricRef,
) -> Option<WireModel> {
    if let Some(index) = reference.segment_index() {
        let points = crate::scene::sub_select::segment_index_points(entity, index)?;
        return Some(WireModel::halo(&entity.common().handle.value().to_string(), points, WireModel::SELECTED));
    }
    let point = reference
        .marker
        .and_then(|marker| crate::scene::parametric_constraints::resolve_point(entity, marker));
    match point {
        Some(point) => pick_halo(entity, DVec3::new(point.x, point.y, point.z)),
        None => entity_halo(entity, WireModel::SELECTED),
    }
}

pub fn keyword_matches(label: &str, keyword: &str, typed: &str) -> bool {
    let typed = typed.trim().to_uppercase();
    if typed.is_empty() {
        return false;
    }
    if typed == keyword.to_uppercase() || typed == label.to_uppercase() {
        return true;
    }
    let Some(start) = label.find(|c: char| c.is_ascii_uppercase()) else {
        return false;
    };
    let short: String = label[start..]
        .chars()
        .take_while(|c| !c.is_ascii_lowercase())
        .collect();
    typed.starts_with(&short) && label[start..].to_uppercase().starts_with(&typed)
}

pub type PromptFlow = Box<dyn Fn(&[String]) -> PromptStep + Send>;

/// The command-line form of a dialog command, the way scripts drive it: a
/// fixed sequence of prompts where each answer decides the next one. The
/// answers then dispatch to the command's existing inline handler, as
/// [`KeywordCommand`] does.
pub struct ScriptPromptCommand {
    name: &'static str,
    answers: Vec<String>,
    flow: PromptFlow,
    /// From this answer on a row is taken as typed: spaces and commas do not
    /// split it or make it a point.
    raw_from: usize,
}

impl ScriptPromptCommand {
    pub fn new(name: &'static str, flow: PromptFlow) -> Self {
        Self {
            name,
            answers: Vec::new(),
            flow,
            raw_from: usize::MAX,
        }
    }

    /// Take the answers from number `from` on as typed (names with spaces,
    /// `255,128,0`).
    pub fn raw_from(mut self, from: usize) -> Self {
        self.raw_from = from;
        self
    }

    fn answer(&mut self, text: String) -> CmdResult {
        self.answers.push(text);
        match (self.flow)(&self.answers) {
            PromptStep::Ask(..) => CmdResult::NeedPoint,
            PromptStep::Run(line) => CmdResult::Dispatch(line),
            PromptStep::Finish => CmdResult::Measurement(String::new()),
            PromptStep::Retry(why) => {
                self.answers.pop();
                CmdResult::ReportError(crate::t!(why).into_owned())
            }
        }
    }
}

impl CadCommand for ScriptPromptCommand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn prompt(&self) -> String {
        match (self.flow)(&self.answers) {
            PromptStep::Ask(prompt, ..) => prompt,
            _ => self.name.to_string(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match (self.flow)(&self.answers) {
            PromptStep::Ask(_, _, options) => options
                .iter()
                .map(|(label, keyword)| CmdOption::new(label, keyword))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn input_kind(&self) -> InputKind {
        if self.answers.len() >= self.raw_from {
            InputKind::FreeText
        } else {
            InputKind::SingleToken
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let t = text.trim();
        if t.is_empty() {
            return None;
        }
        // A leading underscore marks the English keyword, as in scripts. A
        // name taken as typed keeps it.
        let as_typed = self.input_kind().is_free_text() && self.options().is_empty();
        let t = t.strip_prefix('_').filter(|r| !r.is_empty() && !as_typed).unwrap_or(t);
        Some(self.answer(t.trim_matches('"').to_string()))
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        // A typed `x,y` arrives as a point; prompts read it back as text.
        self.answer(format!("{},{}", pt.x, pt.y))
    }

    fn on_enter(&mut self) -> CmdResult {
        match (self.flow)(&self.answers) {
            PromptStep::Ask(_, Some(default), _) => self.answer(default),
            _ => CmdResult::Measurement(String::new()),
        }
    }
}

// ── Mid between 2 points (MTP / M2P) ────────────────────────────────────────

/// Point-entry modifier that prompts for two points, draws a preview connecting line
/// with a midpoint marker, and returns the midpoint to the caller.
#[derive(Debug, Default)]
pub struct Mid2PointCommand {
    pub first_point: Option<DVec3>,
}

impl Mid2PointCommand {
    pub fn new() -> Self {
        Self { first_point: None }
    }
}

impl CadCommand for Mid2PointCommand {
    fn name(&self) -> &'static str {
        "MTP"
    }

    fn prompt(&self) -> String {
        if self.first_point.is_none() {
            crate::t!("_mtp Specify first point of mid:").into_owned()
        } else {
            crate::t!("_mtp Specify second point of mid:").into_owned()
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if let Some(first) = self.first_point {
            let mid = (first + pt) * 0.5;
            CmdResult::ReturnPoint(mid)
        } else {
            self.first_point = Some(pt);
            CmdResult::NeedPoint
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        let mut wires = Vec::new();
        if let Some(first) = self.first_point {
            // Rubber-band line connecting the first point to the cursor
            wires.push(WireModel::solid_f64(
                "mtp_rubber_band".to_string(),
                vec![[first.x, first.y, first.z], [pt.x, pt.y, pt.z]],
                WireModel::CYAN,
                false,
            ));
            // Midpoint marker (triangle glyph)
            let mid = (first + pt) * 0.5;
            let dist = (pt - first).length();
            let s = (dist * 0.02).clamp(0.5, 10.0);
            let h = s * 1.5;
            let w = s * 1.0;
            wires.push(WireModel::solid_f64(
                "mtp_mid_triangle".to_string(),
                vec![
                    [mid.x, mid.y + h * (2.0 / 3.0), mid.z],
                    [mid.x - w, mid.y - h * (1.0 / 3.0), mid.z],
                    [mid.x + w, mid.y - h * (1.0 / 3.0), mid.z],
                ],
                WireModel::CYAN,
                true,
            ));
        }
        wires
    }
}

inventory::submit!(CommandRegistration {
    names: &["MTP", "M2P"],
});

/// Point-entry modifier that returns an offset point to the parked command.
#[derive(Debug)]
pub struct FromPointCommand {
    base: Option<DVec3>,
    previous_point: Option<DVec3>,
}

impl FromPointCommand {
    pub fn new(previous_point: Option<DVec3>) -> Self {
        Self {
            base: None,
            previous_point,
        }
    }
}

impl CadCommand for FromPointCommand {
    fn name(&self) -> &'static str {
        "FROM"
    }

    fn prompt(&self) -> String {
        crate::t!(if self.base.is_none() {
            "Base point:"
        } else {
            "<Offset>:"
        })
        .into_owned()
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.base.is_some() {
            CmdResult::ReturnPoint(pt)
        } else {
            self.base = Some(pt);
            CmdResult::NeedPoint
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        let Some(base) = self.base else {
            return Vec::new();
        };
        let mut guide = WireModel::solid_f64(
            "from_guide".to_string(),
            vec![base.to_array(), pt.to_array()],
            [0.2, 0.9, 0.5, 1.0],
            false,
        );
        let [dash, gap] = TRACKING_DASH_PX;
        guide.set_dash_pattern(dash + gap, [dash, -gap, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        // The renderer converts the tracking cadence to world units per viewport.
        guide.dash_from_start = true;
        guide.set_fixed_screen_width(1.5);
        vec![guide]
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for FromPointCommand {
    fn resolved_anchor(&self) -> Option<DVec3> {
        self.base
    }
    fn modifier_restore_point(&self) -> Option<Option<DVec3>> {
        Some(self.previous_point)
    }
}

inventory::submit!(CommandRegistration { names: &["FROM"] });

/// A point filter typed at a point prompt: `.X`, `.Y`, `.Z`, `.XY`, `.XZ` or
/// `.YZ`. It names the UCS axes taken from the first point; the second point
/// gives the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointFilter {
    take: [bool; 3],
}

impl PointFilter {
    pub fn parse(token: &str) -> Option<Self> {
        let take = match token
            .trim()
            .strip_prefix('.')?
            .to_ascii_uppercase()
            .as_str()
        {
            "X" => [true, false, false],
            "Y" => [false, true, false],
            "Z" => [false, false, true],
            "XY" => [true, true, false],
            "XZ" => [true, false, true],
            "YZ" => [false, true, true],
            _ => return None,
        };
        Some(Self { take })
    }

    /// The axes taken from the first point (`taken`), or the others.
    fn axes(self, taken: bool) -> String {
        "XYZ"
            .chars()
            .zip(self.take)
            .filter_map(|(axis, take)| (take == taken).then_some(axis))
            .collect()
    }
}

/// Point-entry modifier for a point filter: asks for the point to take the
/// filtered axes from, then for the point that gives the others, and returns
/// the combined point to the parked command.
#[derive(Debug)]
pub struct PointFilterCommand {
    filter: PointFilter,
    first: Option<DVec3>,
    plane: WorkingPlane,
    previous_point: Option<DVec3>,
}

impl PointFilterCommand {
    pub fn new(filter: PointFilter, previous_point: Option<DVec3>) -> Self {
        Self {
            filter,
            first: None,
            plane: WorkingPlane::default(),
            previous_point,
        }
    }
}

impl CadCommand for PointFilterCommand {
    fn name(&self) -> &'static str {
        "POINTFILTER"
    }

    fn prompt(&self) -> String {
        if self.first.is_none() {
            let filter = format!(".{}", self.filter.axes(true));
            crate::t!("%{filter} of:", filter = filter).into_owned()
        } else {
            crate::t!("(need %{axes}):", axes = self.filter.axes(false)).into_owned()
        }
    }

    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let Some(first) = self.first else {
            self.first = Some(pt);
            return CmdResult::NeedPoint;
        };
        let (first, second) = (self.plane.to_local(first), self.plane.to_local(pt));
        let mut local = second;
        for axis in 0..3 {
            if self.filter.take[axis] {
                local[axis] = first[axis];
            }
        }
        CmdResult::ReturnPoint(self.plane.to_world(local))
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for PointFilterCommand {
    fn modifier_restore_point(&self) -> Option<Option<DVec3>> {
        Some(self.previous_point)
    }
}

/// `TK`, `TRACK` or `TRACKING` typed at a point prompt.
pub fn is_tracking_token(token: &str) -> bool {
    matches!(
        token
            .trim()
            .trim_start_matches('_')
            .to_ascii_uppercase()
            .as_str(),
        "TK" | "TRACK" | "TRACKING"
    )
}

/// `TT` typed at a point prompt: acquire one temporary object-snap tracking
/// point, then resume the parked command without placing a point.
pub fn is_temporary_tracking_token(token: &str) -> bool {
    matches!(
        token
            .trim()
            .trim_start_matches('_')
            .to_ascii_uppercase()
            .as_str(),
        "TT" | "TEMPTRACK"
    )
}

/// Point-entry modifier that acquires a single temporary tracking point.
#[derive(Debug)]
pub struct TemporaryTrackingCommand;

impl CadCommand for TemporaryTrackingCommand {
    fn name(&self) -> &'static str {
        "TEMPORARYTRACKING"
    }

    fn prompt(&self) -> String {
        crate::t!("Specify temporary OTRACK point:").into_owned()
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        CmdResult::AcquireTrackingPoint(pt)
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}

/// Point-entry modifier for tracking: a first tracking point, then any number
/// of next points, each kept on the plane axis through the previous one that
/// it lies nearest. Enter returns the last tracking point to the parked command.
#[derive(Debug)]
pub struct TrackingCommand {
    last: Option<DVec3>,
    plane: WorkingPlane,
    previous_point: Option<DVec3>,
}

impl TrackingCommand {
    pub fn new(previous_point: Option<DVec3>) -> Self {
        Self {
            last: None,
            plane: WorkingPlane::default(),
            previous_point,
        }
    }

    /// `pt` moved onto the plane X or Y axis through the last tracking point,
    /// whichever it is nearer.
    pub fn orthogonal(&self, pt: DVec3) -> DVec3 {
        let Some(last) = self.last else {
            return pt;
        };
        let (base, mut local) = (self.plane.to_local(last), self.plane.to_local(pt));
        if (local.x - base.x).abs() >= (local.y - base.y).abs() {
            local.y = base.y;
        } else {
            local.x = base.x;
        }
        local.z = base.z;
        self.plane.to_world(local)
    }
}

impl CadCommand for TrackingCommand {
    fn name(&self) -> &'static str {
        "TRACKING"
    }

    fn prompt(&self) -> String {
        crate::t!(if self.last.is_none() {
            "First tracking point:"
        } else {
            "Next point (Press ENTER to end tracking):"
        })
        .into_owned()
    }

    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        self.last = Some(self.orthogonal(pt));
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.last {
            Some(pt) => CmdResult::ReturnPoint(pt),
            None => CmdResult::Cancel,
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        let Some(last) = self.last else {
            return Vec::new();
        };
        let mut guide = WireModel::solid_f64(
            "tracking_guide".to_string(),
            vec![last.to_array(), self.orthogonal(pt).to_array()],
            [0.2, 0.9, 0.5, 1.0],
            false,
        );
        let [dash, gap] = TRACKING_DASH_PX;
        guide.set_dash_pattern(dash + gap, [dash, -gap, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        guide.dash_from_start = true;
        guide.set_fixed_screen_width(1.5);
        vec![guide]
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for TrackingCommand {
    fn resolved_anchor(&self) -> Option<DVec3> {
        self.last
    }
    fn modifier_restore_point(&self) -> Option<Option<DVec3>> {
        Some(self.previous_point)
    }
}

/// Generic interactive front-end for a keyword command that operates on the
/// current selection (CHPROP, ADJUST, XDATA, UNDERLAY, DRAWORDER…). If nothing
/// is selected when it starts it first gathers a selection (Enter confirms),
/// then shows the sub-verbs as buttons exactly like [`KeywordCommand`] and
/// dispatches `<name> <verb> [value]` to the inline handler, which reads the
/// (still-selected) set. Verbs the generic form can't express — a second value
/// (XDATA SET) or a reference pick (DRAWORDER ABOVE) — stay available by typing
/// the full argument line.
pub struct SelectThenKeywordCommand {
    name: &'static str,
    prompt: &'static str,
    options: Vec<(&'static str, &'static str, Option<&'static str>)>,
    gathering: bool,
    selected: Vec<Handle>,
    pending: Option<(&'static str, &'static str)>,
    /// Short keys standing for a keyword, as in [`KeywordCommand`].
    aliases: &'static [(&'static str, &'static str)],
    /// The verbs and values gathered so far, when the command asks for the
    /// next verb until Enter; `None` = it is over after one.
    gathered: Option<Vec<String>>,
}

impl SelectThenKeywordCommand {
    pub fn new(
        name: &'static str,
        prompt: &'static str,
        options: Vec<(&'static str, &'static str, Option<&'static str>)>,
        has_selection: bool,
    ) -> Self {
        Self {
            name,
            prompt,
            options,
            gathering: !has_selection,
            selected: Vec::new(),
            pending: None,
            aliases: &[],
            gathered: None,
        }
    }

    /// Accept short keys for keywords, as `(key, keyword)` pairs.
    pub fn with_aliases(mut self, aliases: &'static [(&'static str, &'static str)]) -> Self {
        self.aliases = aliases;
        self
    }

    /// Ask for the next verb until Enter, then dispatch them all at once as
    /// `<name> ["VERB","value",…]`. Every verb must take a value.
    pub fn asking_until_enter(mut self) -> Self {
        self.gathered = Some(Vec::new());
        self
    }

    /// Run `line` on the set this command asked for, or on what was selected
    /// before it.
    fn run_line(&mut self, line: String) -> CmdResult {
        if self.selected.is_empty() {
            CmdResult::Dispatch(line)
        } else {
            CmdResult::Relaunch(line, std::mem::take(&mut self.selected))
        }
    }
}

impl CadCommand for SelectThenKeywordCommand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn prompt(&self) -> String {
        if self.gathering {
            return crate::t!(
                "%{name}  select objects, then press Enter:",
                name = self.name
            )
            .into_owned();
        }
        match self.pending {
            Some((_, value_prompt)) => crate::t!(value_prompt).into_owned(),
            None => crate::t!(self.prompt).into_owned(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.gathering || self.pending.is_some() {
            return Vec::new();
        }
        self.options
            .iter()
            .map(|(label, keyword, _)| CmdOption::new(label, keyword))
            .collect()
    }

    fn wants_text_input(&self) -> bool {
        !self.gathering
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.gathering {
            if self.selected.is_empty() {
                return CmdResult::Cancel;
            }
            self.gathering = false;
            return CmdResult::NeedPoint;
        }
        match self.gathered.take() {
            Some(words) if !words.is_empty() => {
                let list = serde_json::to_string(&words).unwrap_or_default();
                self.run_line(format!("{} {list}", self.name))
            }
            _ => CmdResult::Cancel,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let t = text.trim();
        if t.is_empty() {
            return None;
        }
        match self.pending {
            Some((keyword, _)) => {
                if let Some(words) = &mut self.gathered {
                    words.extend([keyword.to_string(), t.to_string()]);
                    self.pending = None;
                    return Some(CmdResult::NeedPoint);
                }
                Some(self.run_line(format!("{} {keyword} {t}", self.name)))
            }
            None => {
                let t = self
                    .aliases
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(t))
                    .map_or(t, |(_, keyword)| keyword);
                let Some((_, keyword, value_prompt)) = match_cmd_option(&self.options, t) else {
                    // Unknown verb — consumed, keep prompting (`None` would
                    // feed the same text to the command a second time).
                    return Some(CmdResult::ReportError(
                        crate::t!("Invalid option keyword.").into_owned(),
                    ));
                };
                match value_prompt {
                    Some(vp) => {
                        self.pending = Some((keyword, vp));
                        Some(CmdResult::NeedPoint)
                    }
                    None => {
                        let line = format!("{} {keyword}", self.name);
                        Some(self.run_line(line))
                    }
                }
            }
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for SelectThenKeywordCommand {
    fn is_selection_gathering(&self) -> bool {
        self.gathering
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        // The normal selection system has set the scene selection; remember the
        // set so Enter knows whether anything was picked, and keep gathering.
        self.selected = handles;
        CmdResult::NeedPoint
    }
}

/// Generic interactive front-end for a single-value command that operates on
/// the current selection (HYPERLINK url, ARCTEXT text, TEXTFIT width, TCASE
/// aside…). Gathers a selection first when none is set (Enter confirms), then
/// prompts for one value and dispatches `<name> <value>` to the inline handler,
/// which reads the still-selected set. A bare Enter on the value step dispatches
/// `<name>` alone — for commands whose value is optional (TCOUNT, TEXTMASK).
pub struct SelectThenValueCommand {
    name: &'static str,
    value_prompt: &'static str,
    gathering: bool,
    selected: Vec<Handle>,
}

impl SelectThenValueCommand {
    pub fn new(name: &'static str, value_prompt: &'static str, has_selection: bool) -> Self {
        Self {
            name,
            value_prompt,
            gathering: !has_selection,
            selected: Vec::new(),
        }
    }
}

impl SelectThenValueCommand {
    /// A set gathered here goes with the line; one that was selected before
    /// stays as it is.
    fn run(&mut self, line: String) -> CmdResult {
        if self.selected.is_empty() {
            CmdResult::Dispatch(line)
        } else {
            CmdResult::Relaunch(line, std::mem::take(&mut self.selected))
        }
    }
}

impl CadCommand for SelectThenValueCommand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn prompt(&self) -> String {
        if self.gathering {
            crate::t!(
                "%{name}  select objects, then press Enter:",
                name = self.name
            )
            .into_owned()
        } else {
            crate::t!(self.value_prompt).into_owned()
        }
    }

    fn wants_text_input(&self) -> bool {
        !self.gathering
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.gathering {
            return None;
        }
        let t = text.trim();
        if t.is_empty() {
            return None;
        }
        Some(self.run(format!("{} {t}", self.name)))
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.gathering {
            if self.selected.is_empty() {
                return CmdResult::Cancel;
            }
            self.gathering = false;
            return CmdResult::NeedPoint;
        }
        // Value step, nothing typed: the no-argument form (optional value).
        self.run(format!("{} ", self.name))
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for SelectThenValueCommand {
    fn is_selection_gathering(&self) -> bool {
        self.gathering
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        self.selected = handles;
        CmdResult::NeedPoint
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TCountStep {
    Start,
    Increment,
    Placement,
}

/// Interactive front-end for TCOUNT.
///
/// After gathering the text selection it asks for:
/// 1. starting number,
/// 2. increment,
/// 3. placement mode (Overwrite / Prefix / Suffix).
///
/// The actual entity modification remains in the inline TCOUNT handler.
pub struct TCountCommand {
    gathering: bool,
    selected: Vec<Handle>,
    step: TCountStep,
    start: i64,
    increment: i64,
}

impl TCountCommand {
    pub fn new(has_selection: bool) -> Self {
        Self {
            gathering: !has_selection,
            selected: Vec::new(),
            step: TCountStep::Start,
            start: 1,
            increment: 1,
        }
    }

    fn dispatch(&self, placement: &str) -> CmdResult {
        CmdResult::Dispatch(format!(
            "TCOUNT {} {} {}",
            self.start, self.increment, placement
        ))
    }
}

impl CadCommand for TCountCommand {
    fn name(&self) -> &'static str {
        "TCOUNT"
    }

    fn prompt(&self) -> String {
        if self.gathering {
            return crate::t!("TCOUNT  select text objects, then press Enter:").into_owned();
        }

        match self.step {
            TCountStep::Start => {
                let start = self.start;
                crate::tf!("TCOUNT  starting number <{start}>:").into_owned()
            }
            TCountStep::Increment => {
                let increment = self.increment;
                crate::tf!("TCOUNT  increment <{increment}>:").into_owned()
            }
            TCountStep::Placement => {
                crate::t!("TCOUNT  placement [Overwrite/Prefix/Suffix] <Overwrite>:").into_owned()
            }
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.gathering || self.step != TCountStep::Placement {
            return Vec::new();
        }

        vec![
            CmdOption::new("Overwrite", "O"),
            CmdOption::new("Prefix", "P"),
            CmdOption::new("Suffix", "S"),
        ]
    }

    fn wants_text_input(&self) -> bool {
        !self.gathering
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.gathering {
            return None;
        }

        let t = text.trim();

        if t.is_empty() {
            return None;
        }

        match self.step {
            TCountStep::Start => {
                if let Some(value) = tcount_number(t) {
                    self.start = value;
                    self.step = TCountStep::Increment;
                }
                Some(CmdResult::NeedPoint)
            }

            TCountStep::Increment => {
                if let Some(value) = tcount_number(t) {
                    self.increment = value;
                    self.step = TCountStep::Placement;
                }
                Some(CmdResult::NeedPoint)
            }

            TCountStep::Placement => {
                let placement = match t.to_uppercase().as_str() {
                    "O" | "OVERWRITE" => "O",
                    "P" | "PREFIX" => "P",
                    "S" | "SUFFIX" => "S",
                    _ => return Some(CmdResult::NeedPoint),
                };

                Some(self.dispatch(placement))
            }
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.gathering {
            if self.selected.is_empty() {
                return CmdResult::Cancel;
            }

            self.gathering = false;
            return CmdResult::NeedPoint;
        }

        match self.step {
            TCountStep::Start => {
                self.start = 1;
                self.step = TCountStep::Increment;
                CmdResult::NeedPoint
            }

            TCountStep::Increment => {
                self.increment = 1;
                self.step = TCountStep::Placement;
                CmdResult::NeedPoint
            }

            TCountStep::Placement => self.dispatch("O"),
        }
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for TCountCommand {
    fn is_selection_gathering(&self) -> bool {
        self.gathering
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        self.selected = handles;
        CmdResult::NeedPoint
    }
}
// ── Result token ──────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExtrudeExtent {
    Height(f64),
    Direction(DVec3),
    Path(Handle),
}

/// One ordered selection used by the Coincident command.  A click can name
/// either a constraint point on an entity or the entity's whole curve.  Typed
/// coordinates have no entity handle and are resolved by the host after the
/// command returns.
#[derive(Clone, Copy, Debug)]
pub struct CoincidentPick {
    pub handle: Option<Handle>,
    pub point: DVec3,
    pub whole_curve: bool,
}

/// The two input forms accepted by the Horizontal geometric constraint.
/// Object picks are resolved while the entity snapshot is available; point
/// picks are resolved by the host against the live document so two points on
/// the same entity remain distinguishable.
#[derive(Clone, Copy, Debug)]
pub enum HorizontalConstraintSelection {
    Reference(crate::scene::parametric_constraints::ParametricRef),
    Points(CoincidentPick, CoincidentPick),
}

/// The two input forms accepted by the Symmetric geometric constraint.
/// Object picks retain their curve or segment references; point picks are
/// resolved by the host against the live document.
#[derive(Clone, Copy, Debug)]
pub enum SymmetricConstraintSelection {
    Objects(
        crate::scene::parametric_constraints::ParametricRef,
        crate::scene::parametric_constraints::ParametricRef,
    ),
    Points(CoincidentPick, CoincidentPick),
}

/// One face-selection edit made while collecting a solid shell operation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShellFaceAction {
    Remove(DVec3),
    Add(DVec3),
    RemoveAll,
    AddAll,
}

/// One face or edge pick made while collecting a solid edit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FacePick {
    Add(DVec3),
    Remove(DVec3),
    All,
}

/// What a solid edit does to the faces, edges or body it collected.
#[derive(Clone, Debug, PartialEq)]
pub enum SolidEditAction {
    ExtrudeFaces {
        height: f64,
        taper: f64,
    },
    MoveFaces {
        from: DVec3,
        to: DVec3,
    },
    RotateFaces {
        origin: DVec3,
        axis: DVec3,
        angle: f64,
    },
    OffsetFaces {
        distance: f64,
    },
    TaperFaces {
        base: DVec3,
        toward: DVec3,
        angle: f64,
    },
    DeleteFaces,
    CopyFaces {
        from: DVec3,
        to: DVec3,
    },
    ColorFaces(document::types::Color),
    CopyEdges {
        from: DVec3,
        to: DVec3,
    },
    ColorEdges(document::types::Color),
    /// A material of their own, or with none that of the object.
    MaterialFaces(Option<Handle>),
    /// Corners of a flat-faced solid moved from one place to another.
    MoveVertices(Vec<(DVec3, DVec3)>),
    Imprint {
        tool: Handle,
        delete_tool: bool,
    },
    Separate,
    Clean,
    Check,
}

/// A solid edit on one solid: the faces or edges picked on it, and what to
/// do with them.
#[derive(Clone, Debug, PartialEq)]
pub struct SolidEditRequest {
    pub handle: Handle,
    pub picks: Vec<FacePick>,
    pub action: SolidEditAction,
}

#[derive(Clone, Debug)]
pub enum DimensionEditOperation {
    Home,
    NewText(String),
    Rotate(f64),
    Oblique(f64),
    /// POWERDIM: the value with a fit or a tolerance, a prefix and a suffix,
    /// a fit's deviations worked out from each dimension's own measured size.
    Text(crate::modules::annotate::powerdim::PowerText),
}

#[derive(Clone)]
pub enum DimensionBreakOperation {
    Auto,
    /// Break where the picked objects cross.
    Objects(Vec<Handle>),
    /// Break where this one object crosses.
    Object(Handle),
    Manual(DVec3, DVec3),
    Remove,
}

/// A transient dimension built for the placement preview.
pub struct DimensionPreview {
    pub entity: EntityType,
    /// Keep the base dimension's style instead of the current one
    /// (`DIMCONTINUE` / `DIMBASELINE` with `DIMCONTINUEMODE=1`).
    pub preserve_base_style: bool,
}

impl DimensionPreview {
    pub fn current_style(entity: EntityType) -> Self {
        Self {
            entity,
            preserve_base_style: false,
        }
    }
}

/// Returned by every `CadCommand` method to tell main.rs what to do.
#[allow(dead_code)]
pub enum CmdResult {
    /// A request to the application around the drawing (`HostRequest`).
    Request(crate::command::result::HostRequest),
    /// An edit to the drawing (`DocumentEdit`).
    Edit(crate::command::result::DocumentEdit),
    /// Command is still waiting for the next point; show updated prompt.
    NeedPoint,
    /// Update the committed-segment wire (normal colour) and keep collecting points.
    InterimWire(WireModel),
    /// Update the in-progress (cyan) preview wire in the viewport.
    Preview(WireModel),
    /// Cancel: discard any preview and end the command.
    Cancel,
    /// A plugin command's step needs the drawing: the host runs
    /// `PluginCommand::run_step` with itself behind the plugin and applies
    /// what that returns. Used for out-of-process plugin commands.
    PluginStep,
    /// Cleanly end the command without reporting cancellation.
    Done,
    /// Cancel because the active drawing space changed. Cleanup is identical
    /// to `Cancel`, but the host reports the context change explicitly.
    CancelForSpaceChange,
    /// End the selection-gather phase and re-dispatch the named command
    /// with the gathered handles installed as the active scene selection.
    /// Select by a path the user picked point by point. `closed` polygons take
    /// what they enclose, or merely touch when `crossing`; an open fence takes
    /// only what it actually cuts. The host owns the hit test, so the command
    /// hands over the geometry rather than the answer. (#596)
    SelectByPath {
        path: Vec<DVec3>,
        closed: bool,
        crossing: bool,
    },
    Relaunch(String, Vec<Handle>),
    /// End the command and dispatch the given command string. Used by an
    /// interactive front-end that gathered its arguments step-by-step and
    /// delegates execution to an existing inline command handler (e.g. UCS
    /// collecting an option + value, then running `UCS Z 90`). Unlike
    /// `Relaunch` it does not touch the selection.
    Dispatch(String),
    /// End the command and run `script` as typed command-line input, one
    /// line after another (a plugin's `CommandStep::Dispatch`, e.g. the
    /// command calls of a script). A plugin command's script starts from an
    /// empty selection.
    Script(String),
    /// Print a measurement result to the command line and end the command
    /// (an empty one ends it silently).
    Measurement(String),
    /// Print a measurement result and keep the command active.
    ReportMeasurement(String),
    /// Print an input error and keep the command active.
    ReportError(String),
    /// Print an input error, then a measurement result again, and keep the
    /// command active.
    ReportErrorAndMeasurement(String, String),
    /// Print a plain message line and keep the command active.
    ReportMessage(String),
    /// Keep the command active at its updated step without printing its
    /// prompt again.
    NeedPointQuiet,
    /// Reports an error and ends the command (`Lines are parallel.`).
    CancelWithMessage(String),
    /// Print a measurement result, clear the current selection, and keep the command active.
    ReportMeasurementAndDeselect(String),
    /// Clear the current selection and keep the command active at its updated step.
    DeselectAndContinue,
    /// Requests a standard document-level undo while keeping the command active.
    UndoDocument,
    /// Return a resolved point back to a suspended parent command (e.g. MTP / M2P).
    ReturnPoint(DVec3),
    /// Acquire this point as a temporary TT tracking point, then resume the
    /// parked command without committing it as a command point.
    AcquireTrackingPoint(DVec3),
}

/// What kind of value the active command is currently asking for. Drives
/// the dynamic-input overlay so the tooltip shows the relevant quantity
/// (coordinates for a point pick, a single length for a radius/distance
/// prompt, degrees for an angle prompt).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DynField {
    /// A position — X/Y coordinates (or distance+angle relative to the
    /// last point). The default for every command step.
    #[default]
    Point,
    /// A single linear distance (radius, length, offset) measured from
    /// the last point.
    Distance,
    /// An angle, shown in degrees, measured from the last point.
    Angle,
    /// A typed scalar with no geometric meaning at the cursor — a count
    /// (number of sides / segments) or any value the command reads purely
    /// from the keyboard. Shown as a single typed box.
    Scalar,
}

// ── Per-step dynamic-input specification ───────────────────────────────────
//
// `DynField` only says "this step wants a point / distance / angle". `DynSpec`
// lets a command describe its step precisely: which value boxes to show (with
// roles + labels), what guide geometry to draw, and where it is measured from.
// A command returns `Some(DynSpec)` from `dyn_spec()` to take explicit control;
// returning `None` (the default) keeps the legacy `dyn_field()` behaviour.

/// Semantic role of a dynamic-input box. Resolution maps each role to a base
/// ordinate/distance/angle; the role additionally drives the label and any
/// value scaling (e.g. a diameter shows/accepts twice the geometric radius).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DynRole {
    X,
    Y,
    Z,
    /// Linear distance from the anchor.
    Distance,
    /// How much longer (or, negative, shorter) a line gets: its resulting
    /// length less the length it had.
    LengthChange,
    /// Angle from the anchor, degrees.
    Angle,
    /// How far a line turns, counterclockwise: its resulting angle less the
    /// angle it had.
    AngleChange,
    /// Distance shown labelled `R` (circle/arc radius).
    Radius,
    /// Distance shown labelled `⌀`; displayed/typed value is twice the radius.
    Diameter,
    /// Cartesian X-delta shown labelled `W` (rectangle width).
    Width,
    /// Cartesian Y-delta shown labelled `H` (rectangle height).
    Height,
    /// Typed-only scale factor.
    Factor,
    /// Typed-only integer count. Reserved for upcoming command migrations.
    #[allow(dead_code)]
    Count,
}

/// Shared rule for how an angle reads in the dynamic-input box: the unsigned
/// magnitude of the short signed angle, so a clockwise angle (cursor below the
/// reference axis) shows as a positive value rather than a negative or a
/// CCW 300-something. Callers keep the *signed* radian for the actual
/// computation/commit; this is display-only. `signed_rad` is the angle from
/// the reference to the cursor.
pub fn dyn_display_angle_deg(signed_rad: f32) -> f32 {
    let mut a = signed_rad % std::f32::consts::TAU;
    if a > std::f32::consts::PI {
        a -= std::f32::consts::TAU;
    }
    if a <= -std::f32::consts::PI {
        a += std::f32::consts::TAU;
    }
    a.to_degrees().abs()
}

impl DynRole {
    /// Default label shown before the value (empty = value only).
    pub fn label(self) -> &'static str {
        match self {
            DynRole::X => "X",
            DynRole::Y => "Y",
            DynRole::Z => "Z",
            DynRole::Distance | DynRole::Angle | DynRole::Factor => "",
            // Beside the length or the angle it changes, a plain number too.
            DynRole::LengthChange | DynRole::AngleChange => "\u{0394} ",
            DynRole::Radius => "R",
            DynRole::Diameter => "\u{2300}",
            DynRole::Width => "W",
            DynRole::Height => "H",
            DynRole::Count => "#",
        }
    }

    /// Multiplier between the geometric value and the displayed/typed value.
    /// A diameter box shows and accepts twice the underlying radius.
    pub fn value_scale(self) -> f32 {
        match self {
            DynRole::Diameter => 2.0,
            _ => 1.0,
        }
    }
}

/// Guide geometry the overlay draws for a step, anchored at the step's base.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DynGuide {
    /// No guide lines.
    None,
    /// +X reference line and the angle arc (polar point entry).
    Polar,
    /// As `Polar`, with the measured length drawn as a dimension offset off
    /// the line, on the side away from the arc (a line's hot end grip).
    PolarDim,
    /// As `Polar`, from the centre of an arc to its hot end, with the radius
    /// drawn between them.
    ArcDim,
    /// Dotted projections from the cursor down to the anchor's X and Y axes.
    AxisDelta,
    /// A line from the anchor to the cursor (radius / single distance).
    Radius,
    /// The two rectangle sides (width × height) from the anchor corner.
    RectSides,
    /// A line from the anchor, perpendicular to the reference line (anchor →
    /// `DynSpec::ref_point`), reaching the cursor's perpendicular offset — the
    /// measured semi-axis (ellipse minor). The value is that offset.
    Perp,
    /// Like `Perp` but drawn as a dimension: the measured segment is offset off
    /// the edge with extension lines back to its endpoints (rectangle height).
    PerpDim,
}

/// Where a step's values are measured from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DynAnchor {
    /// The previous committed point (`App::last_point`). Reserved — current
    /// specs pass the anchor explicitly via `Point`.
    #[allow(dead_code)]
    LastPoint,
    /// An explicit world point.
    Point(DVec3),
}

/// One value box in a [`DynSpec`].
#[derive(Clone, Debug)]
pub struct DynFieldSpec {
    pub role: DynRole,
    /// Label override; `None` uses the role's default label.
    #[allow(dead_code)] // dyn-spec framework field; not yet consumed
    pub label: Option<&'static str>,
}

impl DynFieldSpec {
    pub fn new(role: DynRole) -> Self {
        Self { role, label: None }
    }
}

/// A full per-step dynamic-input description.
#[derive(Clone, Debug)]
pub struct DynSpec {
    pub anchor: DynAnchor,
    pub fields: Vec<DynFieldSpec>,
    pub guide: DynGuide,
    /// Far end of a reference line through `anchor` (only used by
    /// [`DynGuide::Perp`]); `None` otherwise.
    pub ref_point: Option<DVec3>,
}

// ── Trait ─────────────────────────────────────────────────────────────────

/// An interactive CAD command that collects user input step-by-step.
/// One clickable option a command step offers. Rendered as a button next to
/// the command-line prompt; clicking it feeds `keyword` to the running command
/// exactly as if the user had typed it (routed through `on_text_input`). An
/// empty `keyword` submits the step like pressing Enter (the finish / default
/// action). Lets every bracketed `[A=arc L=line …]` prompt become buttons so
/// the option need not be typed. (#304)
#[derive(Clone, Debug)]
pub struct CmdOption {
    /// Text shown on the button, e.g. `"3P"` or `"Close"`.
    pub label: String,
    /// Token fed to the command when clicked, e.g. `"3P"`. Empty = Enter.
    pub keyword: String,
}

impl CmdOption {
    /// Button whose keyword is typed on click, e.g. `("Ttr", "TTR")`.
    pub fn new(label: &str, keyword: &str) -> Self {
        Self {
            label: crate::t!(label).into_owned(),
            keyword: keyword.to_string(),
        }
    }
    /// A "finish" button that submits the step like Enter.
    pub fn enter(label: &str) -> Self {
        Self {
            label: crate::t!(label).into_owned(),
            keyword: String::new(),
        }
    }
}

/// What a step shows: its prompt and option labels. Typed text that changed
/// it was taken by the step, even with no result to apply.
pub fn step_signature(command: &dyn CadCommand) -> (String, Vec<String>) {
    let labels = command.options().into_iter().map(|o| o.label).collect();
    (command.prompt(), labels)
}

/// The refusal a point prompt prints: the command's own message, else
/// "Point or option keyword required." where it offers keywords and
/// "Invalid point." where it does not.
pub fn point_rejection_line(command: &dyn CadCommand) -> String {
    command.point_step_details().map_or(None, |cap| cap.point_rejection()).unwrap_or_else(|| {
        if command.options().is_empty() {
            crate::t!("Invalid point.").into_owned()
        } else {
            crate::t!("Point or option keyword required.").into_owned()
        }
    })
}

/// The answer to a typed value the step read but cannot use (a radius of 0):
/// `reason` is printed and the prompt stays.
pub fn refuse_value(reason: &str) -> Option<CmdResult> {
    Some(CmdResult::ReportError(crate::t!(reason).into_owned()))
}

/// The answer to a typed count outside `min..=max`; the prompt stays.
pub fn refuse_count(min: u32, max: u32) -> Option<CmdResult> {
    let reason = crate::tf!("Requires an integer between {min} and {max}.", min = min, max = max);
    Some(CmdResult::ReportError(reason.into_owned()))
}

/// The per-viewport layer override channel VPLAYER writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VpOverrideChannel {
    Color,
    Linetype,
    Lineweight,
    Alpha,
}

/// What kind of input the command's current step expects from the command line.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum InputKind {
    /// Normal point-picking / viewport interaction or keyword options.
    /// The command line does not await dedicated text input.
    #[default]
    Point,
    /// Single-token command-line text input (option letters, numeric radius,
    /// layer name, block name, numeric angle). Space acts as a submit delimiter,
    /// characters are automatically uppercased, and expressions like `5*2`
    /// are evaluated.
    SingleToken,
    /// Free-form text prose (table cell contents, TEXT / MTEXT bodies,
    /// dimension text overrides, attribute prompt defaults). Space is a
    /// literal character, typed letter casing is preserved, math expression
    /// evaluation is bypassed, Enter finishes the edit, and Shift+Enter
    /// inserts a line break.
    FreeText,
}

impl InputKind {
    /// Returns `true` when the command is waiting for typed text input (`SingleToken` or `FreeText`).
    pub fn wants_text(self) -> bool {
        matches!(self, InputKind::SingleToken | InputKind::FreeText)
    }

    /// Returns `true` when the current prompt collects free-form prose.
    pub fn is_free_text(self) -> bool {
        self == InputKind::FreeText
    }
}

#[derive(Clone, Debug)]
pub struct CurveMarker {
    pub block: String,
    pub align: bool,
    pub plane: WorkingPlane,
}

/// One context-sensitive command-line autocomplete entry.
///
/// Normal command-name autocomplete only needs `value`. Interactive commands
/// may optionally attach CAD display metadata, allowing the shared suggestion
/// popup to render richer rows without knowing which command supplied them.
#[derive(Clone, Debug)]
pub struct CommandSuggestion {
    pub value: String,
    pub color: Option<document::types::Color>,
    pub visible: Option<bool>,
    pub frozen: Option<bool>,
    pub locked: Option<bool>,
}

impl CommandSuggestion {
    pub fn plain(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            color: None,
            visible: None,
            frozen: None,
            locked: None,
        }
    }
}

/// The path a command is picking objects with; see
/// [`CadCommand::selection_path`].
pub struct SelectionPath {
    /// Vertices placed so far, in drawing coordinates.
    pub points: Vec<DVec3>,
    /// A polygon (closed) rather than a fence.
    pub closed: bool,
    /// Also catch what crosses the edge, not only what lies inside.
    pub crossing: bool,
    /// Picked with no command running, from a clicked box.
    pub implied: bool,
}

/// A field a COGO point command asks for the point it makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointField {
    Description,
    Elevation,
}

/// State carried from the STRETCH command to the host: the gathered selection
/// plus the plane-aware areas whose enclosed vertices move.
#[derive(Clone, Debug, Default)]
pub struct StretchSelectionState {
    pub handles: Vec<Handle>,
    pub whole: Vec<Handle>,
    pub areas: Vec<StretchArea>,
    pub excluded_points: Vec<crate::entities::transform::StretchExclusion>,
    pub removed_handles: Vec<Handle>,
    pub removing: bool,
}

/// Deferred action attached to a `StretchWindow` result.
#[derive(Clone, Debug)]
pub enum StretchAction {
    /// Shift+window: exclude points inside this area from the stretch set.
    Subtract(StretchArea),
    /// Resolve a fresh selection request into the stretch set.
    Resolve(StretchSelection),
}

/// A selection request STRETCH defers to the host for resolution.
#[derive(Clone, Debug)]
pub enum StretchSelection {
    Handles {
        handles: Vec<Handle>,
        whole: bool,
        removing: bool,
    },
    Box {
        a: DVec3,
        b: DVec3,
        plane: WorkingPlane,
        crossing: bool,
        removing: bool,
    },
    Polygon {
        points: Vec<DVec3>,
        plane: WorkingPlane,
        crossing: bool,
        removing: bool,
    },
    Fence {
        points: Vec<DVec3>,
        removing: bool,
    },
    Keyword {
        keyword: StretchKeyword,
        removing: bool,
    },
}

/// Selection keywords STRETCH resolves through the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StretchKeyword {
    All,
    Last,
    Previous,
}

/// Prompt for a clicked box waiting for its opposite corner.
pub fn box_corner_prompt() -> String {
    crate::t!("Specify opposite corner or [Fence/WPolygon/CPolygon]:").into_owned()
}

/// Command-line buttons offered while a clicked box waits for its corner.
pub fn box_corner_options() -> Vec<CmdOption> {
    vec![
        CmdOption::new(crate::t!("Fence").as_ref(), "F"),
        CmdOption::new(crate::t!("WPolygon").as_ref(), "WP"),
        CmdOption::new(crate::t!("CPolygon").as_ref(), "CP"),
    ]
}

/// The name users, plugins and macros know a command by: the ways to draw a
/// circle (`CIRCLE_2P`) are all CIRCLE. Any other name stays as it is.
pub fn known_name(name: &str) -> &str {
    match name {
        "MULTIPOINT" => "POINT",
        "SPLINECV" => "SPLINE",
        "ARRAY3D" => "3DARRAY",
        "ZOOM WINDOW" => "ZOOM",
        "TABLE CELL" => "TABLEDIT",
        _ => match name.split('_').next() {
            Some("RECT") => "RECTANG",
            Some("POLY") => "POLYGON",
            Some(family @ ("ARC" | "CIRCLE" | "ELLIPSE")) => family,
            _ => name,
        },
    }
}

pub trait CadCommand: Send {
    /// What a command shows in the host's panels while it runs: the table cell it edits, the surface list, Quick Calc's pick step, the picked faces and the area preview.
    fn host_display(&self) -> Option<&dyn HostDisplay> {
        None
    }

    /// Whether what a command commits keeps its own style or layer instead of the current ones.
    fn commit_preferences(&self) -> Option<&dyn CommitPreferences> {
        None
    }

    /// NCOPY: the bind setting and the names of the symbol tables copied with nested objects.
    fn nested_copy(&self) -> Option<&dyn NestedCopy> {
        None
    }

    /// The command has taken its first point: MLEADER asks for the
    /// annotation scale then, not when it starts.
    fn has_first_point(&self) -> bool {
        false
    }

    /// The COGO point field the command asks now: the host answers it from
    /// the drawing's point creation settings when they say so, and asks the
    /// point's name before the point's first field.
    fn point_field(&self) -> Option<PointField> {
        None
    }
    /// Short name shown in the command line prompt, e.g. `"LINE"`.
    #[allow(dead_code)]
    fn name(&self) -> &'static str;
    /// The command name shown to users and reported to automation clients.
    /// Defaults to `name()`; the shared selection picker overrides it with
    /// the visible command whose object prompt it is answering.
    fn reported_name(&self) -> &str {
        self.name()
    }
    /// Current prompt string to display in the command line.
    fn prompt(&self) -> String;

    /// Clickable keyword options for the current step, rendered as buttons in
    /// the command line next to the prompt. Default: none. A command returns
    /// different options per step; clicking a button feeds its keyword through
    /// the same path as typed command-line text (`on_text_input`). (#304)
    fn options(&self) -> Vec<CmdOption> {
        Vec::new()
    }

    /// A command that searches or suggests as the command line is typed into: the live filter and its suggestions.
    fn command_line_assist(&self) -> Option<&dyn CommandLineAssist> {
        None
    }

    /// [`Self::command_line_assist`], for the steps that change the command.
    fn command_line_assist_mut(&mut self) -> Option<&mut dyn CommandLineAssist> {
        None
    }

    /// Push the active coordinate frame in full precision. Geometry commands
    /// use it for plane-local construction; inquiry and modify commands use it
    /// for local deltas, angles and transformation axes.
    fn set_working_plane(&mut self, _plane: WorkingPlane) {}

    /// A command that reads the held Ctrl and Shift keys: their state before each dispatch.
    fn modifier_keys_mut(&mut self) -> Option<&mut dyn ModifierKeys> {
        None
    }

    /// STRETCH: points and objects taken out of the stretch, and the snap wires of the original geometry.
    fn stretch_edit(&self) -> Option<&dyn StretchEdit> {
        None
    }

    /// [`Self::stretch_edit`], for the steps that change the command.
    fn stretch_edit_mut(&mut self) -> Option<&mut dyn StretchEdit> {
        None
    }

    /// An axis or plane a command holds the cursor to.
    fn cursor_constraint(&self) -> Option<&dyn CursorConstraint> {
        None
    }

    /// Mid-command Ctrl+Z: a multi-point drawing command can take the undo
    /// itself (PLINE pops its last vertex) instead of the document undo
    /// swallowing the whole in-progress object. `None` (default) lets the
    /// normal document undo run.
    fn on_undo_step(&mut self) -> Option<CmdResult> {
        None
    }

    /// Called when the user left-clicks in the viewport (point pick).
    fn on_point(&mut self, pt: DVec3) -> CmdResult;

    /// Commands that place against the scene: whether they want the point-pick context and receive it.
    fn scene_placement(&self) -> Option<&dyn ScenePlacement> {
        None
    }

    /// [`Self::scene_placement`], for the steps that change the command.
    fn scene_placement_mut(&mut self) -> Option<&mut dyn ScenePlacement> {
        None
    }

    /// Placing a block: the scene the placement measures against and the insertion anchor Ctrl cycles.
    fn insert_placement_mut(&mut self) -> Option<&mut dyn InsertPlacement> {
        None
    }

    /// Called when the user presses Enter (finalize / next option).
    fn on_enter(&mut self) -> CmdResult;

    /// Whether a bare Enter should supply the drawing's continuation point as
    /// this command's first point instead of calling [`Self::on_enter`]. Draw
    /// commands opt in only while their first point is still unset; later
    /// Enter presses retain their normal finish/cancel meaning.
    fn enter_accepts_default_start(&self) -> bool {
        false
    }

    /// Called when the user presses Escape (cancel).
    #[allow(dead_code)]
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    /// Abort because the active drawing coordinate space is about to change.
    /// Unlike `on_escape`, the default never interprets cancellation as
    /// "finish with the points collected so far" (SPLINE does that for a
    /// deliberate Escape). Commands owning a live document entity can
    /// override this to close that entity's deferred history safely.
    fn on_space_change(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    /// Dimension placement: the points acquired so far, the preview and the overlap question (DIM and the dimension commands).
    fn dimension_input(&self) -> Option<&dyn DimensionInput> {
        None
    }

    /// [`Self::dimension_input`], for the steps that change the command.
    fn dimension_input_mut(&mut self) -> Option<&mut dyn DimensionInput> {
        None
    }

    /// Needs entity hit-testing instead of point input.
    fn needs_entity_pick(&self) -> bool {
        false
    }

    /// How an entity pick takes its object: points, the last object, fills, a surface point, hover highlight and acquire previews.
    fn entity_pick_options(&self) -> Option<&dyn EntityPickOptions> {
        None
    }

    /// [`Self::entity_pick_options`], for the steps that change the command.
    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn EntityPickOptions> {
        None
    }

    /// Dimensional constraints: a point or a parallel line picked for the constraint.
    fn constraint_pick_mut(&mut self) -> Option<&mut dyn ConstraintPick> {
        None
    }

    /// PRESSPULL: the face or region pulled, the deferred hover and the result of an apply.
    fn presspull(&self) -> Option<&dyn Presspull> {
        None
    }

    /// [`Self::presspull`], for the steps that change the command.
    fn presspull_mut(&mut self) -> Option<&mut dyn Presspull> {
        None
    }

    /// Called when the text editor closes, either because the user committed or cancelled the edit.
    fn on_editor_closed(&mut self, _committed: bool) -> CmdResult {
        CmdResult::Cancel
    }

    /// Text collected in the editor: the rich text, its display height and a field to attach.
    fn text_editing(&self) -> Option<&dyn TextEditing> {
        None
    }

    /// [`Self::text_editing`], for the steps that change the command.
    fn text_editing_mut(&mut self) -> Option<&mut dyn TextEditing> {
        None
    }

    /// A command that runs a dialog: the dialog it asks for and the answers and actions it gets back.
    fn dialog_command(&self) -> Option<&dyn DialogCommand> {
        None
    }

    /// [`Self::dialog_command`], for the steps that change the command.
    fn dialog_command_mut(&mut self) -> Option<&mut dyn DialogCommand> {
        None
    }

    /// A file read the host runs for the command (PDFIMPORT, DGNIMPORT) and hands back when it ends.
    fn import_read(&self) -> Option<&dyn ImportRead> {
        None
    }

    /// [`Self::import_read`], for the steps that change the command.
    fn import_read_mut(&mut self) -> Option<&mut dyn ImportRead> {
        None
    }

    /// Called when the user clicks and `needs_entity_pick()` is true.
    /// `handle` is the nearest wire's entity handle (Handle::NULL if nothing found).
    fn on_entity_pick(&mut self, _handle: Handle, _pt: DVec3) -> CmdResult {
        CmdResult::Cancel
    }

    /// What the host tells a running command about its results once they are in the drawing: replaced and committed handles, a PEDIT applied, an undone step, a live entity's handle.
    fn document_feedback_mut(&mut self) -> Option<&mut dyn DocumentFeedback> {
        None
    }

    /// Picking a domain object by a point near it rather than by its wires (MEASUREGEOM's object mode).
    fn object_point_pick(&self) -> Option<&dyn ObjectPointPick> {
        None
    }

    /// [`Self::object_point_pick`], for the steps that change the command.
    fn object_point_pick_mut(&mut self) -> Option<&mut dyn ObjectPointPick> {
        None
    }

    /// Selection boxes and windows a command draws itself: drag boxes, empty clicks and point-picked windows (TRIM, EXTEND, STRETCH).
    fn drag_selection(&self) -> Option<&dyn DragSelection> {
        None
    }

    /// [`Self::drag_selection`], for the steps that change the command.
    fn drag_selection_mut(&mut self) -> Option<&mut dyn DragSelection> {
        None
    }

    /// What a command does with the object under the cursor while it waits: previews from it and the hovered object handed in.
    fn hover_entity(&self) -> Option<&dyn HoverEntity> {
        None
    }

    /// [`Self::hover_entity`], for the steps that change the command.
    fn hover_entity_mut(&mut self) -> Option<&mut dyn HoverEntity> {
        None
    }

    /// Previews beyond the rubber band: wires kept between steps, entities drawn as they would commit, and handles hidden meanwhile.
    fn preview_extras(&self) -> Option<&dyn PreviewExtras> {
        None
    }

    /// [`Self::preview_extras`], for the steps that change the command.
    fn preview_extras_mut(&mut self) -> Option<&mut dyn PreviewExtras> {
        None
    }

    /// Every change the command makes while it runs is one undo step: the
    /// message boundary leaves its history transaction open.
    fn groups_undo(&self) -> bool {
        false
    }

    /// A command a plugin runs out of process: which plugin and command it is, and the panel updates it sends.
    fn plugin_command(&self) -> Option<&dyn PluginCommand> {
        None
    }

    /// [`Self::plugin_command`], for the steps that change the command.
    fn plugin_command_mut(&mut self) -> Option<&mut dyn PluginCommand> {
        None
    }

    /// A live inquiry readout beside the cursor (MEASUREGEOM).
    fn live_readout(&self) -> Option<&dyn MeasurementReadout> {
        None
    }

    /// Called on every mouse-move in the viewport.
    /// Return `Some(WireModel)` to update the rubber-band preview, `None` to skip.
    fn on_mouse_move(&mut self, _pt: DVec3) -> Option<WireModel> {
        None
    }

    /// A command built from the pointer's path: every move it receives, and the view scale its fixed-size markers need.
    fn pointer_path(&self) -> Option<&dyn PointerPath> {
        None
    }

    /// [`Self::pointer_path`], for the steps that change the command.
    fn pointer_path_mut(&mut self) -> Option<&mut dyn PointerPath> {
        None
    }

    /// Called on every mouse-move; return all preview wires to show (object ghosts + rubber-band).
    /// Default: forwards to `on_mouse_move` for backwards compatibility.
    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        self.on_mouse_move(pt).into_iter().collect()
    }

    /// Tangent and deferred-tangent input: a pick on a curve the point is tangent to, and the previews it drives.
    fn tangent_input(&self) -> Option<&dyn TangentInput> {
        None
    }

    /// [`Self::tangent_input`], for the steps that change the command.
    fn tangent_input_mut(&mut self) -> Option<&mut dyn TangentInput> {
        None
    }

    /// Live preview with a tangent or deferred TAN/PER pick. Defaults to
    /// [`TangentInput::on_preview_wires_with_tangent`] when supported;
    /// PER-aware commands override.
    fn on_preview_wires_with_deferred(
        &mut self,
        pt: DVec3,
        tangent: Option<TangentObject>,
        deferred: Option<DeferredPick>,
    ) -> Vec<WireModel> {
        let resolved_tangent = tangent.or_else(|| {
            deferred
                .filter(|d| d.mode == crate::snap::DeferredMode::Tangent)
                .and_then(|d| crate::snap::deferred::tangent_object_from_curve(&d.curve, d.at))
        });
        if let Some(command) = self.tangent_input_mut() {
            return command.on_preview_wires_with_tangent(pt, resolved_tangent);
        }
        self.on_preview_wires(pt)
    }

    /// What kind of input the current step expects from the command line.
    /// Default is [`InputKind::Point`].
    fn input_kind(&self) -> InputKind {
        #[allow(deprecated)]
        if self.wants_text_input() {
            InputKind::SingleToken
        } else {
            InputKind::Point
        }
    }

    /// Returns `true` when the command is waiting for text typed in the command line.
    #[deprecated(note = "Use `input_kind().wants_text()` instead")]
    fn wants_text_input(&self) -> bool {
        false
    }

    /// Returns `true` when the current step is a point pick that *also* accepts
    /// optional keyword letters (e.g. PLINE's A/L/C/U). Such a step keeps the
    /// polar dynamic-input boxes: typed digits become coordinates while letters
    /// still reach the command line as keywords. Without this, a command that
    /// returns `wants_text_input() == true` for its keywords would suppress the
    /// dynamic-input distance/angle entirely. Default `false`.
    fn point_step_accepts_keywords(&self) -> bool {
        false
    }

    /// Returns `true` when a bare number typed at this point step is the
    /// step's own answer (a distance, an angle), read by `on_text_input`
    /// before it can become a point: not a distance along a tracking ray, nor
    /// the first coordinate box on its own. Default `false`.
    fn point_step_reads_number(&self) -> bool {
        false
    }

    /// The destination point of a right-button drag asks what to do with the
    /// selection instead of finishing the command (`HostRequest::DropMenu`).
    /// `false` when the command has no such drop.
    fn ask_on_drop(&mut self) -> bool {
        false
    }

    /// How a point step treats its input beyond the point itself: raw (unsnapped) points, why it refuses one, the anchor it resolved and the last point a cancelled modifier restores.
    fn point_step_details(&self) -> Option<&dyn PointStepDetails> {
        None
    }

    /// The settings panel SKETCH and MLINE show while they run.
    fn command_settings(&self) -> Option<&dyn CommandSettings> {
        None
    }

    /// A drawing variable the command sets while it runs (MLEADER's laYer
    /// option writes MLEADERLAYER): `(name, value)`, written to the drawing
    /// as soon as it differs from what the drawing holds.
    fn drawing_variable_update(&self) -> Option<(&'static str, String)> {
        None
    }

    /// The current step collects free-form prose from the command line:
    /// Space is a literal character, typed case is preserved, Enter
    /// finishes the edit and Shift+Enter inserts a line break.
    fn is_free_text_step(&self) -> bool {
        self.input_kind().is_free_text()
    }

    /// Called when the user submits text via the command line while `wants_text_input` is true.
    fn on_text_input(&mut self, _text: &str) -> Option<CmdResult> {
        None
    }

    /// How a selection step gathers objects: filters, what it keeps or drops, hover previews and the pick path.
    fn selection_options(&self) -> Option<&dyn SelectionOptions> {
        None
    }

    /// [`Self::selection_options`], for the steps that change the command.
    fn selection_options_mut(&mut self) -> Option<&mut dyn SelectionOptions> {
        None
    }

    /// Testing a block parameter in the Block Editor: the parameter dragged and its preview.
    fn block_parameter_test(&self) -> Option<&dyn BlockParameterTest> {
        None
    }

    /// A command that gathers a selection set and is handed it when the selection completes.
    fn selection_gathering(&self) -> Option<&dyn SelectionGathering> {
        None
    }

    /// [`Self::selection_gathering`], for the steps that change the command.
    fn selection_gathering_mut(&mut self) -> Option<&mut dyn SelectionGathering> {
        None
    }

    /// Block Editor markers a selection step picks among (parameters, actions).
    fn selection_markers(&self) -> Option<&dyn SelectionMarkers> {
        None
    }

    /// [`Self::selection_markers`], for the steps that change the command.
    fn selection_markers_mut(&mut self) -> Option<&mut dyn SelectionMarkers> {
        None
    }

    /// A command that takes the selected objects themselves once a selection completes, and whether repeated viewport picks may be gathered for it.
    fn selection_entities(&self) -> Option<&dyn SelectionEntities> {
        None
    }

    /// [`Self::selection_entities`], for the steps that change the command.
    fn selection_entities_mut(&mut self) -> Option<&mut dyn SelectionEntities> {
        None
    }

    /// The Hatch panel: the settings and previews a command shows in it while it runs (HATCH, HATCHEDIT).
    fn hatch_panel(&self) -> Option<&dyn HatchPanel> {
        None
    }

    /// [`Self::hatch_panel`], for the steps that change the command.
    fn hatch_panel_mut(&mut self) -> Option<&mut dyn HatchPanel> {
        None
    }

    /// XATTACH: the reference it attaches and its placement preview.
    fn xref_attach(&self) -> Option<&dyn XrefAttach> {
        None
    }

    /// [`Self::xref_attach`], for the steps that change the command.
    fn xref_attach_mut(&mut self) -> Option<&mut dyn XrefAttach> {
        None
    }

    /// ATTEDIT: the block reference picked and the editing mode.
    fn attribute_edit(&self) -> Option<&dyn AttributeEdit> {
        None
    }

    /// Attribute requests: an insert that asks for its attribute values before it is committed (ATTREQ).
    fn attribute_request(&self) -> Option<&dyn AttributeRequest> {
        None
    }

    /// [`Self::attribute_request`], for the steps that change the command.
    fn attribute_request_mut(&mut self) -> Option<&mut dyn AttributeRequest> {
        None
    }

    /// A section line printed once above the command's current prompt, such as
    /// the heading of a block placement's attribute pass. Default: none.
    fn prompt_heading(&self) -> Option<String> {
        None
    }

    /// Commit a picked point that may carry a tangent or deferred TAN/PER snap.
    /// The default forwards to [`TangentInput::on_point_with_tangent`] with any
    /// direct or deferred-tangent target so tangent-aware commands keep working.
    fn on_point_with_deferred(
        &mut self,
        pt: DVec3,
        tangent: Option<TangentObject>,
        deferred: Option<DeferredPick>,
    ) -> Option<CmdResult> {
        let resolved_tangent = tangent.or_else(|| {
            deferred
                .filter(|d| d.mode == crate::snap::DeferredMode::Tangent)
                .and_then(|d| crate::snap::deferred::tangent_object_from_curve(&d.curve, d.at))
        });
        self.tangent_input_mut()
            .and_then(|c| c.on_point_with_tangent(pt, resolved_tangent))
    }

    /// A point supplied by typed coordinate / direct-distance entry. `dir` is
    /// the typed polar direction and `dist` its length, when known. Commands
    /// with a deferred pick override this so `@d<a` is resolved from the
    /// direction rather than silently projected. `None` falls back to `on_point`.
    fn on_typed_point(
        &mut self,
        _pt: DVec3,
        _dir: Option<DVec3>,
        _dist: Option<f64>,
    ) -> Option<CmdResult> {
        None
    }

    /// A command handed the picked object (and the drawing it was picked in) before or after its entity pick.
    fn pick_injection(&self) -> Option<&dyn PickInjection> {
        None
    }

    /// [`Self::pick_injection`], for the steps that change the command.
    fn pick_injection_mut(&mut self) -> Option<&mut dyn PickInjection> {
        None
    }

    /// Dynamic input: what the boxes beside the cursor ask for and show at this step.
    fn dynamic_input(&self) -> Option<&dyn DynamicInput> {
        None
    }

}

/// How a point step treats its input beyond the point itself: raw (unsnapped) points, why it refuses one, the anchor it resolved and the last point a cancelled modifier restores.
/// A command without it answers `None` from [`CadCommand::point_step_details`].
pub trait PointStepDetails {
    /// The line this point prompt prints for input it cannot use: text it
    /// cannot read, or a typed object snap that found nothing there (measured:
    /// both print the prompt's own message). `None` is the plain point
    /// prompt's message, see [`point_rejection_line`].
    fn point_rejection(&self) -> Option<String> {
        None
    }
    /// The step takes the bare cursor position: an internal point picked
    /// inside an area (HATCH, BOUNDARY). Object snap, tracking and the
    /// Ortho/Polar lock would move the pick onto a nearby edge and select the
    /// neighbouring area, so the host skips them all for this step. Default
    /// `false`. (#2009)
    fn wants_raw_point(&self) -> bool {
        false
    }
    /// The step picks the base point of an edit: nothing is drawn to it, so
    /// Ortho/Polar must not line it up with the last point, which is a corner
    /// of the selection window. Object snap still applies. Default `false`.
    fn picks_base_point(&self) -> bool {
        false
    }
    /// The step asks for a displacement: a typed `x,y` is a vector along the
    /// UCS axes, which neither the UCS origin nor ELEVATION is added to.
    /// Default `false`.
    fn takes_displacement(&self) -> bool {
        false
    }
    /// The first point of the edit, where Enter at the second one takes its
    /// coordinates as the displacement. The host reads them in the UCS and
    /// feeds the second point. Default `None`.
    fn first_point_as_displacement(&self) -> Option<DVec3> {
        None
    }
    /// The step picks the opposite corner of an axis-aligned rectangle
    /// (REVCLOUD Rectangular): Ortho/Polar would pin it to an axis through
    /// the first corner and flatten the rectangle, so the host skips them.
    /// Object snap still applies. Default `false`. (#4280)
    fn picks_rectangle_corner(&self) -> bool {
        false
    }
    /// The command's current anchor (rubber-band origin) after a commit, so the
    /// host can sync `last_point` when the command replaced the picked
    /// coordinate — e.g. LINE resolving a deferred tangent to the true tangent
    /// point. `None` keeps the picked point. Only consulted after
    /// `on_point_with_tangent` handled the pick. (#274)
    fn resolved_anchor(&self) -> Option<DVec3> {
        None
    }
    /// The provisional click of a pick whose real point is not known yet
    /// (LINE's deferred TAN/PER start). While it is set the host keeps no
    /// rubber-band anchor, so labels, polar tracking and snaps do not measure
    /// from the click; typed input still starts there. (#4808)
    fn pending_anchor(&self) -> Option<DVec3> {
        None
    }
    /// The world direction the last segment drawn ended in: polar angles are
    /// measured from it when POLARMODE says so. `None` before the first one.
    fn last_segment_direction(&self) -> Option<DVec3> {
        None
    }
    /// Last point to restore when a point modifier is cancelled; outer None
    /// leaves it unchanged, while Some(None) restores an unset last point.
    fn modifier_restore_point(&self) -> Option<Option<DVec3>> {
        None
    }
}

/// A command that gathers a selection set and is handed it when the selection completes.
/// A command without it answers `None` from [`CadCommand::selection_gathering`].
pub trait SelectionGathering {
    fn is_selection_gathering(&self) -> bool {
        false
    }
    /// The set grows with every pick and Enter ends it: `on_selection_complete`
    /// is called once, at Enter, with everything selected by then. Without
    /// this it is called after every pick, and the command keeps the set.
    fn gathers_until_enter(&self) -> bool {
        false
    }
    /// Called after a selection action completes while `is_selection_gathering` is true.
    /// `handles` is the full set of currently selected entities.
    /// Return `Relaunch` to fire the pending command, or `NeedPoint` to keep gathering.
    fn on_selection_complete(&mut self, _handles: Vec<Handle>) -> CmdResult {
        CmdResult::Cancel
    }
}

/// A command handed the picked object (and the drawing it was picked in) before or after its entity pick.
/// A command without it answers `None` from [`CadCommand::pick_injection`].
pub trait PickInjection {
    /// When true, `update.rs` injects the picked entity before calling
    /// `on_entity_pick` (required when the pick handler reads injected state).
    fn inject_before_entity_pick(&self) -> bool {
        false
    }
    /// Called by update.rs to inject the cloned entity into commands
    /// that need to read/modify it (e.g. DIMTEDIT, MLEADEREDIT).
    /// Default: no-op.
    fn inject_picked_entity(&mut self, _entity: document::EntityType) {}
    /// Called after [`Self::inject_picked_entity`] for a click, with the layer
    /// the part under the cursor is drawn on. In a block reference that is
    /// the member's own layer, or for a member on layer 0 the layer of the
    /// nearest reference around it that is not on 0. Default: no-op.
    fn inject_picked_layer(&mut self, _layer: &str) {}
    /// Called right after [`Self::inject_picked_entity`] with the drawing the
    /// entity was picked in, for objects whose geometry lives elsewhere in
    /// it (a lot line's in its site). Default: no-op.
    fn inject_picked_from(&mut self, _document: &document::Document) {}
}

/// A command that takes the selected objects themselves once a selection completes, and whether repeated viewport picks may be gathered for it.
/// A command without it answers `None` from [`CadCommand::selection_entities`].
pub trait SelectionEntities {
    fn needs_selection_entities(&self) -> bool {
        false
    }
    fn inject_selection_entities(&mut self, _entities: Vec<SelectionEntity>) {}
    /// The host can gather repeated viewport picks and deliver the ordered set
    /// when the command needs it. Single-pick and custom stages still receive
    /// each completed selection.
    fn can_defer_viewport_selection(&self) -> bool {
        false
    }
}

/// A command that reads the held Ctrl and Shift keys: their state before each dispatch.
/// A command without it answers `None` from [`CadCommand::modifier_keys`].
pub trait ModifierKeys {
    /// Push the live Ctrl-key state into the command before each preview/commit
    /// dispatch. Commands that offer a Ctrl toggle (e.g. arc-direction flip on
    /// `ARC_CONT`) store it; most commands ignore it. Default no-op.
    fn set_ctrl(&mut self, _ctrl: bool) {}
    /// Push the live Shift-key state into the command before each dispatch.
    /// TRIM/EXTEND use it for the shift-select swap (Shift+click extends
    /// during TRIM and trims during EXTEND, #336). Default no-op.
    fn set_shift(&mut self, _shift: bool) {}
}

/// A command built from the pointer's path: every move it receives, and the view scale its fixed-size markers need.
/// A command without it answers `None` from [`CadCommand::pointer_path`].
pub trait PointerPath {
    /// The view's world units per screen pixel, given before the preview
    /// wires are asked for, for markers drawn at a fixed screen size.
    fn set_world_per_pixel(&mut self, _world_per_pixel: f64) {}
    /// The command builds its result from the pointer's *path*, not from
    /// where the pointer is now: every move it receives appends to a stroke.
    ///
    /// The host coalesces pointer moves — a position the cursor has already
    /// left is dropped rather than answered, because the answer would be
    /// overwritten before any frame showed it. That reasoning fails here: a
    /// dropped move is a vertex the drawing never gets, so SKETCH and
    /// freehand REVCLOUD take every one. Default `false`.
    fn samples_motion(&self) -> bool {
        false
    }
}

/// What a command shows in the host's panels while it runs: the table cell it edits, the surface list, Quick Calc's pick step, the picked faces and the area preview.
/// A command without it answers `None` from [`CadCommand::host_display`].
pub trait HostDisplay {
    /// The table cell this command edits (table, row, column): Tab and
    /// Shift+Tab move its editor to the next or previous cell.
    fn table_cell(&self) -> Option<(Handle, usize, usize)> {
        None
    }
    /// The surfaces the command asks to pick from in the surface list
    /// window (its answer comes back as the typed name).
    fn surface_list(&self) -> Option<(Vec<String>, usize)> {
        None
    }
    /// A solid edit's solid and the face picks made so far: the picked
    /// faces stay outlined until the command ends.
    fn picked_faces(&self) -> Option<(Handle, &[FacePick])> {
        None
    }
    /// The picks of `picked_faces` take edges, not faces.
    fn picks_edges(&self) -> bool {
        false
    }
    /// The step a QuickCalc pick is on (1-based), for the pallet's banner.
    fn quick_calc_step(&self) -> Option<u8> {
        None
    }
    fn area_preview_regions(&self) -> Option<Vec<AreaPreviewRegion>> {
        None
    }
    /// The centres of the regions shown (world), each with its name.
    fn area_marks(&self) -> &[(DVec3, String)] {
        &[]
    }
}

/// A command that searches or suggests as the command line is typed into: the live filter and its suggestions.
/// A command without it answers `None` from [`CadCommand::command_line_assist`].
pub trait CommandLineAssist {
    /// Live search: called on each keystroke in the command line while the
    /// command is active. Return true if the input updated internal filter
    /// and the UI should refresh (prompt/options). Used for INSERT/MINSERT
    /// incremental block name search without requiring Enter. Performance
    /// critical — implementations must use precomputed caches and partial
    /// sorting.
    fn on_live_input(&mut self, _input: &str) -> bool {
        false
    }
    /// Context-sensitive autocomplete entries for the command line while this
    /// command is active. Unlike normal command-name completion these entries
    /// may be drawing data such as layer, block or style names.
    ///
    /// Commands that do not provide contextual completion leave this empty.
    fn text_suggestions(&self, _input: &str) -> Vec<CommandSuggestion> {
        Vec::new()
    }
}

/// Previews beyond the rubber band: wires kept between steps, entities drawn as they would commit, and handles hidden meanwhile.
/// A command without it answers `None` from [`CadCommand::preview_extras`].
pub trait PreviewExtras {
    /// Preview wires that must survive generic command-preview refreshes such
    /// as snap-dwell ticks. Transient hover candidates remain supplied by
    /// `on_hover_entity` on viewport moves.
    fn persistent_preview_wires(&self) -> Vec<WireModel> {
        vec![]
    }
    /// Entities the host draws as the live preview, tessellated like the
    /// drawing's own (arcs, text, linetypes and all). Commands whose preview
    /// changes an entity's shape return edited copies of it here.
    fn preview_entities(&mut self, _document: &document::Document, _pt: DVec3) -> Vec<EntityType> {
        Vec::new()
    }
    /// True when `on_preview_wires` already supplies the transformed geometry
    /// for `preview_entities`, so the host can skip re-tessellating them.
    fn preview_wires_replace_entities(&self) -> bool {
        false
    }
    /// Source entities replaced by the current live preview. The host removes
    /// these from the resident render until the command commits or cancels.
    /// Commands such as COPY keep their sources visible and use the default.
    fn preview_hidden_handles(&self) -> &[Handle] {
        &[]
    }
    /// Objects the host highlights while this step runs, such as the
    /// members of the group being edited.
    fn highlighted_entities(&self) -> Vec<Handle> {
        Vec::new()
    }
}

/// An axis or plane a command holds the cursor to.
/// A command without it answers `None` from [`CadCommand::cursor_constraint`].
pub trait CursorConstraint {
    /// Constrain the cursor to a construction axis for this step.
    fn cursor_axis(&self) -> Option<(DVec3, DVec3)> {
        None
    }
    /// Override the model-space plane onto which viewport cursor rays are
    /// projected for this command step.
    fn cursor_plane(&self) -> Option<(DVec3, DVec3)> {
        None
    }
    /// The point ORTHO and polar tracking draw from inside `cursor_plane`;
    /// `None` leaves the plane free of them.
    fn drafting_base(&self) -> Option<DVec3> {
        None
    }
}

/// Commands that place against the scene: whether they want the point-pick context and receive it.
/// A command without it answers `None` from [`CadCommand::scene_placement`].
pub trait ScenePlacement {
    /// Opt in only while a point input selects an existing point feature.
    fn wants_point_pick_context(&self) -> bool {
        false
    }
    /// Refreshed for each point input so zoom and viewport changes are reflected.
    fn set_point_pick_context(&mut self, _context: Option<PointPickContext>) {}
}

/// What the host tells a running command about its results once they are in the drawing: replaced and committed handles, a PEDIT applied, an undone step, a live entity's handle.
/// A command without it answers `None` from [`CadCommand::document_feedback`].
pub trait DocumentFeedback {
    /// Host callback after `|v0| CmdResult::Edit(DocumentEdit::CommitLiveEntity(v0))`: records the handle the
    /// new live entity was assigned so later `UpdateLiveEntity` results can
    /// target it.
    fn set_live_handle(&mut self, _handle: Handle) {}
    /// Called after `|v0, v1| CmdResult::Edit(DocumentEdit::ReplaceEntity(v0, v1))` is applied to the document.
    /// `old` is the erased handle; `new_handles` are the handles assigned to the replacement entities.
    /// Commands that stay active across replaces should update their internal snapshots here.
    fn on_entity_replaced(&mut self, _old: Handle, _new_handles: &[Handle]) {}
    /// Called after `|v0| CmdResult::Edit(DocumentEdit::CommitEntity(v0))` / `CommitEntities` added
    /// entities while the command stays active, with the entities as stored
    /// (fresh handles). Commands that pick from a snapshot add them here so
    /// their own results can be hovered and picked next. (#673)
    fn on_entities_committed(&mut self, _entities: &[document::EntityType]) {}
    /// Batch counterpart of `on_entity_replaced` for `ReplaceManyContinue`.
    /// The default forwards each pair; commands with derived caches override
    /// it to rebuild once per batch.
    fn on_entities_replaced(&mut self, replacements: &[(Handle, Vec<Handle>)]) {
        for (old, new_handles) in replacements {
            self.on_entity_replaced(*old, new_handles);
        }
    }
    /// Called after a PEDIT operation changed its target.
    fn on_pedit_applied(&mut self) {}
    /// The host undid one document step on the command's behalf
    /// (`CmdResult::UndoDocument`) and the command stays active. Commands
    /// that cache document entities (FILLET, CHAMFER) refresh them here so
    /// the next pick sees the restored geometry. Default: no-op.
    fn on_document_undone(&mut self, _document: &document::Document) {}
}

/// Tangent and deferred-tangent input: a pick on a curve the point is tangent to, and the previews it drives.
/// A command without it answers `None` from [`CadCommand::tangent_input`].
/// A tangent pick handed to any command: its [`TangentInput`] takes it, a
/// command without one takes the point.
pub fn tangent_point(command: &mut dyn CadCommand, object: TangentObject, hit: DVec3) -> CmdResult {
    match command.tangent_input_mut() {
        Some(tangent) => tangent.on_tangent_point(object, hit),
        None => command.on_point(hit),
    }
}

/// A command's preview with a tangent under the cursor: its
/// [`TangentInput`]'s, or its plain preview.
pub fn preview_with_tangent(
    command: &mut dyn CadCommand,
    pt: DVec3,
    tangent: Option<TangentObject>,
) -> Vec<WireModel> {
    match command.tangent_input_mut() {
        Some(input) => input.on_preview_wires_with_tangent(pt, tangent),
        None => command.on_preview_wires(pt),
    }
}

/// Outcome of solving a live tangent preview on a command step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PreviewTangentState {
    /// This step does not solve a final tangent contact point yet; keep the
    /// raw Tangent snap indicator under the cursor.
    Unresolved,
    /// Solved exact tangent contact point on the visible curve; place the
    /// Tangent snap indicator at this point.
    Contact(DVec3),
    /// A tangent solve was attempted on this step, but no tangent contact
    /// exists on the visible linework; suppress the Tangent snap indicator.
    Rejected,
}

pub trait TangentInput: CadCommand {
    /// Called on every mouse-move with optional live tangent snap target under the cursor.
    /// Default: forwards to `on_preview_wires(pt)`.
    fn on_preview_wires_with_tangent(
        &mut self,
        pt: DVec3,
        _tangent: Option<TangentObject>,
    ) -> Vec<WireModel> {
        self.on_preview_wires(pt)
    }
    /// Returns `true` when the command wants object picks via Tangent snap.
    fn needs_tangent_pick(&self) -> bool {
        false
    }
    /// Called instead of `on_point` when the command needs a tangent pick
    /// and the snap system found a tangent object.
    fn on_tangent_point(&mut self, obj: TangentObject, hit: DVec3) -> CmdResult {
        let _ = obj;
        self.on_point(hit)
    }
    /// Commit a picked point that may carry a running Tangent-snap reference
    /// (the object under the cursor when Tangent won). The default ignores the
    /// tangent, so only commands that opt in see it — LINE uses it to resolve a
    /// deferred tangent-to-tangent line between two circles, which needs both
    /// objects and so can't be computed at a single pick. Returning `None`
    /// means "not handled — fall back to `on_point`". (#274)
    fn on_point_with_tangent(
        &mut self,
        _pt: DVec3,
        _tangent: Option<TangentObject>,
    ) -> Option<CmdResult> {
        None
    }
    /// Whether a Tangent snap lands on straight lines too: the command takes
    /// the touched object of a pick (`on_point_with_tangent`), not only a
    /// tangent point from the last one.
    fn tangent_to_lines(&self) -> bool {
        false
    }
    /// Whether a Perpendicular pick with no base point yet is taken as a
    /// deferred perpendicular (LINE's first point). Elsewhere it is not
    /// offered: its point would be the one under the cursor.
    fn deferred_perpendicular(&self) -> bool {
        false
    }
    /// Outcome of the latest live tangent preview: keep the raw indicator
    /// (`Unresolved`), move it to the solved contact point (`Contact`), or
    /// hide it when no tangent exists on the visible linework (`Rejected`).
    fn preview_tangent_state(&self) -> PreviewTangentState {
        PreviewTangentState::Unresolved
    }
}

/// Whether what a command commits keeps its own style or layer instead of the current ones.
/// A command without it answers `None` from [`CadCommand::commit_preferences`].
pub trait CommitPreferences {
    /// Preserve source appearance for commands that extract existing entities.
    fn preserve_commit_style(&self) -> bool {
        false
    }
    /// Keep the layer already carried by entities committed by this command
    /// instead of replacing it with the current drawing layer.
    fn preserve_commit_layer(&self) -> bool {
        false
    }
    /// Keep the colour, linetype, lineweight, linetype scale and creation
    /// styles carried by committed entities (copies of existing objects such
    /// as OFFSET results) instead of stamping the current ones. Unlike
    /// [`Self::preserve_commit_style`] it leaves the layer to
    /// [`Self::preserve_commit_layer`].
    fn preserve_commit_appearance(&self) -> bool {
        false
    }
}

/// A command that runs a dialog: the dialog it asks for and the answers and actions it gets back.
/// A command without it answers `None` from [`CadCommand::dialog_command`].
pub trait DialogCommand {
    /// Return modal dialog definition if this command requires a GUI dialog.
    fn modal_dialog(&self) -> Option<ocs_plugin_api::dialog::DialogDef> {
        None
    }
    /// Called when a modal dialog is submitted or cancelled.
    fn on_dialog_response(
        &mut self,
        _response: ocs_plugin_api::dialog::DialogResponse,
    ) -> CmdResult {
        CmdResult::Cancel
    }
    /// Called when an interactive control event occurs inside an open modal dialog.
    fn on_dialog_action(
        &mut self,
        _event: ocs_plugin_api::dialog::DialogEvent,
    ) -> ocs_plugin_api::dialog::DialogActionResponse {
        ocs_plugin_api::dialog::DialogActionResponse::None
    }
}

/// What a command does with the object under the cursor while it waits: previews from it and the hovered object handed in.
/// A command without it answers `None` from [`CadCommand::hover_entity`].
pub trait HoverEntity {
    /// Called on every mouse-move when `needs_entity_pick()` is true.
    /// Return preview wires showing the operation result under the cursor.
    /// Default: empty (no preview).
    fn on_hover_entity(&mut self, _handle: Handle, _pt: DVec3) -> Vec<WireModel> {
        vec![]
    }
    /// Request a source snapshot only when the hovered entity changes.
    /// Commands can cache geometry across mouse moves without holding a scene.
    fn wants_hover_entity(&self, _handle: Handle) -> bool {
        false
    }
    fn inject_hover_entity(&mut self, _handle: Handle, _entity: EntityType) {}
    /// The hovered object shows the dimension a pick would start
    /// ([`DimensionInput::dimension_preview`]).
    fn hover_shows_dimension(&self) -> bool {
        false
    }
}

/// How an entity pick takes its object: points, the last object, fills, a surface point, hover highlight and acquire previews.
/// A command without it answers `None` from [`CadCommand::entity_pick_options`].
pub trait EntityPickOptions {
    /// Why the current step cannot use the object `handle` of `document`:
    /// said at the pick, and the prompt asks again. `None` takes the pick.
    fn entity_pick_refusal(&self, _document: &document::Document, _handle: Handle) -> Option<String> {
        None
    }
    /// Accept typed coordinates while object picking.
    fn entity_pick_accepts_points(&self) -> bool {
        false
    }
    /// Take a typed coordinate at an object prompt as a pick at that point,
    /// as a click there would; a step that reads points itself keeps them.
    fn typed_point_picks_entity(&self) -> bool {
        !self.entity_pick_accepts_points()
    }
    /// Take `L` / `LAST` at an object prompt as a pick of the most recently
    /// created object.
    fn entity_pick_accepts_last(&self) -> bool {
        false
    }
    /// Include filled hatch / DXF SOLID regions in the entity hit-test.
    ///
    /// Most entity-pick commands operate on curve geometry and intentionally
    /// keep the cheaper wire-only path. Commands that accept fill entities
    /// override this so clicking inside a fill resolves its entity handle.
    fn entity_pick_includes_fills(&self) -> bool {
        false
    }
    /// Supply the mesh surface hit instead of the working-plane projection.
    fn entity_pick_uses_surface_point(&self) -> bool {
        false
    }
    /// Supply the picked surface or profile direction when available.
    fn set_entity_pick_direction(&mut self, _direction: Option<DVec3>) {}
    /// Render the entity under the cursor through the normal rollover
    /// highlight while this command is waiting for an entity pick.
    fn entity_pick_highlights_hover(&self) -> bool {
        false
    }
    /// Skip hover hit-testing, rollover highlighting, and object snaps while
    /// moving the pointer, resolving only on click (keeps dense XREF drawings
    /// responsive while aiming the pickbox, e.g. in `XLA`).
    fn entity_pick_skips_hover(&self) -> bool {
        false
    }
    /// Extra acquisition previews during entity pick (besides `on_hover_entity`).
    fn entity_pick_acquire_previews(&self, _scene: &Scene, _handle: Handle) -> Vec<WireModel> {
        vec![]
    }
    /// The part of an object this pick takes (a solid face or edge, a
    /// polyline segment): the hover rings that part alone, never the whole
    /// object. `None` for a pick of whole objects.
    fn entity_pick_part(&self) -> Option<crate::scene::sub_select::PartPick> {
        None
    }
    /// The parts picked so far (object, pick point, part): each keeps a
    /// selection halo on that part alone while the command runs.
    fn entity_picked_parts(&self) -> Vec<(Handle, DVec3, crate::scene::sub_select::PartPick)> {
        Vec::new()
    }
}

/// The settings panel SKETCH and MLINE show while they run.
/// A command without it answers `None` from [`CadCommand::command_settings`].
pub trait CommandSettings {
    /// Current drawing-persisted SKETCH settings.
    fn sketch_settings(&self) -> Option<(i16, f64, f64)> {
        None
    }
    /// Current drawing-persisted multiline creation settings.
    fn mline_settings(&self) -> Option<(f64, i16, String, Option<Handle>)> {
        None
    }
}

/// Dimensional constraints: a point or a parallel line picked for the constraint.
/// A command without it answers `None` from [`CadCommand::constraint_pick`].
pub trait ConstraintPick {
    /// A constraint point the host resolved for a `CheckConstraintPoint`
    /// pick, with its world position.
    fn accept_constraint_point(
        &mut self,
        _reference: crate::scene::parametric_constraints::ParametricRef,
        _point: DVec3,
    ) -> CmdResult {
        CmdResult::NeedPoint
    }
    /// The second line's ends after a `MakeParallel` solve.
    fn accept_parallel_line(
        &mut self,
        _ends: [(crate::scene::parametric_constraints::ParametricRef, DVec3); 2],
    ) -> CmdResult {
        CmdResult::NeedPoint
    }
}

/// Placing a block: the scene the placement measures against and the insertion anchor Ctrl cycles.
/// A command without it answers `None` from [`CadCommand::insert_placement`].
pub trait InsertPlacement {
    /// Refresh geometry used by scene-aware point placement before input/preview.
    fn refresh_point_pick_scene(&mut self, _scene: &Scene) {}
    /// Advance the insertion anchor on a rising Ctrl key edge.
    fn cycle_insertion_point(&mut self) -> bool {
        false
    }
}

/// Text collected in the editor: the rich text, its display height and a field to attach.
/// A command without it answers `None` from [`CadCommand::text_editing`].
pub trait TextEditing {
    /// Resume the command with collected rich text.
    fn on_editor_text(&mut self, _value: String) {}
    /// A field (code and referenced objects) to attach to the entity this
    /// command commits.
    fn text_field(&self) -> Option<(String, Vec<Handle>)> {
        None
    }
    fn on_editor_display_height(&mut self, _height: f64) {}
}

/// Selection boxes and windows a command draws itself: drag boxes, empty clicks and point-picked windows (TRIM, EXTEND, STRETCH).
/// A command without it answers `None` from [`CadCommand::drag_selection`].
pub trait DragSelection {
    /// Consume a lasso or drag-box gesture while the command is active.
    /// `fence` is the gesture boundary in drawing coordinates; `window` is
    /// present for rectangular gestures and `crossing` tells a right-to-left
    /// box from a left-to-right window. Returning `Some` prevents the normal
    /// selection system from selecting the crossed entities.
    fn on_drag_selection(
        &mut self,
        _fence: &[[f64; 2]],
        _window: Option<([f64; 2], [f64; 2])>,
        _crossing: bool,
    ) -> Option<CmdResult> {
        None
    }
    /// Opt in only for commands with useful, potentially expensive preview
    /// geometry. Normal selection and other modify commands stay untouched.
    fn drag_selection_preview_enabled(&self) -> bool {
        false
    }
    /// Live preview for a drag box or lasso, before the mouse release commits
    /// its selection. The host supplies only spatially nearby handles so an
    /// interactive preview need not scan every entity in a large DWG.
    /// Returning None retains the command's ordinary hover preview.
    fn on_drag_selection_preview(
        &mut self,
        _fence: &[[f64; 2]],
        _window: Option<([f64; 2], [f64; 2])>,
        _crossing: bool,
        _candidate_handles: &[Handle],
    ) -> Option<Vec<WireModel>> {
        None
    }
    /// An object pick that landed on nothing, at `pt`. `Some` takes the click
    /// (TRIM and EXTEND start a fence there); `None` leaves it to the drag
    /// selection box or the missed-pick message.
    fn on_empty_pick(&mut self, _pt: DVec3) -> Option<CmdResult> {
        None
    }
    /// Whether an empty click may start a two-corner selection box for this
    /// command instead of being reported as a missed entity pick.
    fn accepts_drag_selection(&self) -> bool {
        false
    }
    /// Returns `true` when the current step picks a corner of a selection
    /// *window* by point (e.g. STRETCH's crossing window). Such a pick must be a
    /// free point: applying the Ortho/Polar lock would pin the opposite corner to
    /// an axis through the first corner, collapsing the rectangle to a line and
    /// making the window unusable. The host skips the ortho/polar constraint for
    /// these steps. Default `false`. (#291)
    fn window_corner_pick(&self) -> bool {
        false
    }
    /// The step draws a window that selects objects rather than placing
    /// geometry: no coordinate boxes at the cursor. Default `false`.
    fn selects_by_window(&self) -> bool {
        false
    }
    /// The already-picked first corner of the selection window (world space)
    /// while `window_corner_pick()` is true and the opposite corner is being
    /// dragged. The host projects it and draws a filled selection marquee to the
    /// cursor, so a point-picked window (STRETCH) reads like a normal box
    /// selection. `None` before the first corner is set. (#291)
    fn window_first_corner(&self) -> Option<glam::DVec3> {
        None
    }
    /// Whether the marquee from `window_first_corner()` to `cursor` selects
    /// by crossing rather than enclosure. Default `true` keeps the historic
    /// right-to-left crossing behavior.
    fn window_is_crossing(&self, _cursor: glam::DVec3) -> bool {
        true
    }
    /// Plane-aware counterpart of [`Self::on_drag_selection`], fed the full
    /// world points the host unprojected from the marquee (Z retained). The
    /// default projects into the working plane and reuses the 2D method;
    /// commands whose selection depends on the plane override this directly.
    fn on_drag_selection_3d(
        &mut self,
        fence: &[glam::DVec3],
        window: Option<(glam::DVec3, glam::DVec3)>,
        crossing: bool,
        plane: WorkingPlane,
    ) -> Option<CmdResult> {
        let flat: Vec<[f64; 2]> = fence
            .iter()
            .map(|point| {
                let local = plane.to_local(*point);
                [local.x, local.y]
            })
            .collect();
        let window = window.map(|(a, b)| {
            let la = plane.to_local(a);
            let lb = plane.to_local(b);
            ([la.x, la.y], [lb.x, lb.y])
        });
        self.on_drag_selection(&flat, window, crossing)
    }
}

/// How a selection step gathers objects: filters, what it keeps or drops, hover previews and the pick path.
/// A command without it answers `None` from [`CadCommand::selection_options`].
pub trait SelectionOptions {
    /// Returns `true` when the command is in a selection-gathering phase.
    /// While true, viewport clicks are routed through the normal selection
    /// system (single / box / polygon) instead of the command's point-pick path.
    /// After each completed selection action the host calls `on_selection_complete`.
    /// A selection command may reveal state-hidden BEDIT members for picking.
    /// This is a display request only; the document visibility flags stay intact.
    fn reveals_hidden_block_objects(&self) -> bool {
        false
    }
    /// A Fence / WPolygon / CPolygon being picked: its placed vertices, so
    /// what the path would catch with the cursor as its next vertex can be
    /// highlighted before Enter applies it.
    fn selection_path(&self) -> Option<SelectionPath> {
        None
    }
    /// Enable a lightweight hover pick while gathering entities. Commands can
    /// return geometry restyled with their pending operation without changing
    /// the document.
    fn selection_hover_preview_enabled(&self) -> bool {
        false
    }
    fn selection_hover_preview(
        &self,
        _scene: &Scene,
        _hovered: Option<Handle>,
    ) -> Option<SelectionHoverPreview> {
        None
    }
    fn selection_forces_add(&self) -> bool {
        false
    }
    /// The command takes associative dimensions only. The host drops every
    /// other object from a completed selection, says how many it dropped, and
    /// hands the command what is left.
    fn selection_keeps_associative_dimensions(&self) -> bool {
        false
    }
    /// The kinds of object the command takes (ADJUST): the host drops the
    /// rest of each completed selection without a word.
    fn selection_entity_filter(&self) -> Option<fn(&EntityType) -> bool> {
        None
    }
    /// Whether the host says how many objects the entity filter dropped
    /// (`N were filtered out.`) instead of dropping them silently.
    fn selection_entity_filter_reports(&self) -> bool {
        false
    }
    /// The command takes block references only (XCLIP): the host drops the
    /// rest and says how many were ineligible.
    fn selection_keeps_block_references(&self) -> bool {
        false
    }
    /// The command moves, turns or resizes what it gathers: the host drops
    /// locked point clouds from each completed selection and says so.
    fn selection_drops_locked_point_clouds(&self) -> bool {
        false
    }
    /// Before each input the host says which block references carry a clip
    /// boundary.
    fn inject_clipped(&mut self, _clipped: &dyn Fn(Handle) -> bool) {}
    /// Exclude locked-layer entities from injected selection geometry.
    fn selection_entities_exclude_locked(&self) -> bool {
        false
    }
    /// Exclude locked-layer entities from interactive selection (e.g. ssget ":L").
    fn selection_rejects_locked_layers(&self) -> bool {
        false
    }
}

/// A file read the host runs for the command (PDFIMPORT, DGNIMPORT) and hands back when it ends.
/// A command without it answers `None` from [`CadCommand::import_read`].
pub trait ImportRead {
    /// The command waits for a read that it asked for (it reads no input
    /// until then): a script line or a typed line keeps its remaining
    /// answers, as at a PAUSE, and the host feeds them when the read ends.
    fn waits_for_read(&self) -> bool {
        false
    }
    /// The end of a read asked for with `|v0| CmdResult::Request(HostRequest::ReadPdfForImport(v0))`:
    /// `None` when the command does not wait for that file.
    fn on_pdf_import_read(
        &mut self,
        _path: &str,
        _read: requests::PdfPromptRead,
    ) -> Option<CmdResult> {
        None
    }
    /// The end of a read asked for with `|v0| CmdResult::Request(HostRequest::ReadDgnForImport(v0))`: the
    /// file's models or the error. `None` when the command does not wait
    /// for that file.
    fn on_dgn_import_read(
        &mut self,
        _path: &str,
        _read: Result<Vec<String>, String>,
    ) -> Option<CmdResult> {
        None
    }
}

/// NCOPY: the bind setting and the names of the symbol tables copied with nested objects.
/// A command without it answers `None` from [`CadCommand::nested_copy`].
pub trait NestedCopy {
    fn nested_copy_bind_setting(&self) -> Option<bool> {
        None
    }
    /// Symbol localization is committed together with the extracted entities.
    fn nested_copy_symbol_names(&self) -> Option<&document::nested_copy::NestedCopySymbolNames> {
        None
    }
}

/// ATTEDIT: the block reference picked and the editing mode.
/// A command without it answers `None` from [`CadCommand::attribute_edit`].
pub trait AttributeEdit {
    /// The block reference an ATTEDIT pick has resolved to, awaiting the
    /// attribute editor dialog; else None.
    fn attedit_pending_handle(&self) -> Option<document::Handle> {
        None
    }
    /// An EATTEDIT / ATTEDIT block pick: the window it opens and the block
    /// an open window is on (Select block).
    fn attedit_mode(
        &self,
    ) -> Option<(
        requests::AtteditKind,
        Option<document::Handle>,
    )> {
        None
    }
}

/// XATTACH: the reference it attaches and its placement preview.
/// A command without it answers `None` from [`CadCommand::xref_attach`].
pub trait XrefAttach {
    /// If this command is XATTACH, what it attaches and how the reference is
    /// stored. Default: None.
    fn xattach_request(&self) -> Option<requests::XrefAttachRequest> {
        None
    }
    /// The placement ghost of an XATTACH whose reference was read off the
    /// UI thread: the reference's wires and its unit scale. Default: ignored.
    fn on_xref_preview(&mut self, _wires: Vec<WireModel>, _unit: f64) {}
}

/// Picking a domain object by a point near it rather than by its wires (MEASUREGEOM's object mode).
/// A command without it answers `None` from [`CadCommand::object_point_pick`].
pub trait ObjectPointPick {
    /// Point-click pick of domain objects (wire hit-test often misses small markers).
    fn needs_structure_point_pick(&self) -> bool {
        false
    }
    /// Preview wires while hovering during object-point pick.
    fn object_pick_hover_previews(&self, _scene: &Scene, _cursor: DVec3) -> Vec<WireModel> {
        vec![]
    }
    /// Message for a click during object-point pick; an empty one passes
    /// the click to `on_point` instead.
    fn object_pick_miss_message(&self) -> &'static str {
        "No object near click."
    }
    /// Called when `needs_structure_point_pick()` is true and a structure is found near the click.
    fn on_structure_pick(&mut self, _handle: Handle, _pt: DVec3) -> CmdResult {
        CmdResult::Cancel
    }
}

/// One live measurement and the line it measures (MEASUREGEOM Quick).
#[derive(Clone, Debug, PartialEq)]
pub struct MeasurementLabel {
    /// The value in the drawing's units.
    pub text: String,
    /// World line the text sits beside.
    pub line: [DVec3; 2],
    /// The text goes on the side away from this point; `None`: above or right.
    pub away_from: Option<DVec3>,
}

/// The angle between two edges that meet, or a right angle between a measuring
/// line and the edge it reaches (MEASUREGEOM Quick).
#[derive(Clone, Debug, PartialEq)]
pub struct MeasurementAngle {
    /// The value in the drawing's angle units; `None` for a right angle, which
    /// shows as a small square.
    pub text: Option<String>,
    pub corner: DVec3,
    /// The far end of each side.
    pub ends: [DVec3; 2],
}

/// A live inquiry readout beside the cursor (MEASUREGEOM).
/// A command without it answers `None` from [`CadCommand::live_readout`].
pub trait MeasurementReadout {
    /// Opt in to transient measurement text; unrelated Measurement users keep
    /// their existing command-line-only behavior.
    fn has_measurement_readout(&self) -> bool {
        false
    }
    /// Live inquiry text at the same full-precision point as the preview.
    fn measurement_readout(&self, _cursor: DVec3) -> Option<String> {
        None
    }
    /// Live values that each sit beside their own line, in the order in which
    /// they win a place on the screen.
    fn measurement_labels(&self) -> Vec<MeasurementLabel> {
        Vec::new()
    }
    /// Angles that each sit in their own corner. A label wins a place on the
    /// screen before the value of an angle.
    fn measurement_angles(&self) -> Vec<MeasurementAngle> {
        Vec::new()
    }
    /// The cursor moved away from the last click: forget the areas picked
    /// there. Whether there were any.
    fn drop_shown_areas(&self) -> bool {
        false
    }
    /// The step shows only its labels in the drawing: its prompt stays on the
    /// command line, where it cannot cover them.
    fn hides_cursor_prompt(&self) -> bool {
        false
    }
}

/// Block Editor markers a selection step picks among (parameters, actions).
/// A command without it answers `None` from [`CadCommand::selection_markers`].
pub trait SelectionMarkers {
    /// Consume an eligible Block Editor marker click while gathering a selection.
    /// The returned name is drawing-authored and is shown as selection feedback.
    fn on_selection_marker_click(
        &mut self,
        _scene: &Scene,
        _position: iced::Point,
        _context: PointPickContext,
        _remove: bool,
        _replace: bool,
    ) -> Option<String> {
        None
    }
    /// Whether a Point marker is in this command's pending target selection.
    fn selection_marker_selected(&self, _handle: Handle) -> bool {
        false
    }
    /// Clear pending marker selections when an entity pick replaces the set.
    fn clear_selection_markers(&mut self) {}
    /// Gather eligible Block Editor markers within a viewport selection region.
    fn on_selection_marker_region(
        &mut self,
        _scene: &Scene,
        _polygon: &[iced::Point],
        _context: PointPickContext,
        _crossing: bool,
        _remove: bool,
        _replace: bool,
        _geometry_hit: bool,
    ) -> Vec<String> {
        Vec::new()
    }
}

/// Dimension placement: the points acquired so far, the preview and the overlap question (DIM and the dimension commands).
/// A command without it answers `None` from [`CadCommand::dimension_input`].
pub trait DimensionInput {
    /// Supports acquiring dimension geometry through a paper-space viewport.
    fn measures_through_viewports(&self) -> bool {
        false
    }
    /// Definition points acquired so far, in the command's working space.
    /// Used to retain references only for accepted measuring inputs.
    fn dimension_acquired_points(&self) -> Vec<DVec3> {
        Vec::new()
    }
    /// The next point places annotation rather than acquiring geometry.
    fn dimension_placement_pending(&self) -> bool {
        false
    }
    /// Dimensions the command would commit if the cursor were clicked now.
    /// `None` means this stage has no committable dimension; an empty list
    /// means the geometry is degenerate and nothing styled should be shown.
    fn dimension_preview(&self, _cursor: DVec3) -> Option<Vec<DimensionPreview>> {
        None
    }
    /// The preview is a dimensional constraint's: it draws at the size a
    /// dynamic dimension has on the screen, unless constraints are made
    /// annotational.
    fn previews_a_constraint(&self) -> bool {
        false
    }
    /// DIM asks how to handle the dimensions `new` was placed over; false
    /// when the command is at no step that asks (DIM asks at its own prompt
    /// and in its continued series, not in a baseline series).
    fn ask_dim_overlap(&mut self, _new: Handle, _others: Vec<Handle>) -> bool {
        false
    }
    /// Whether this is POWERDIM: dimensions a new one lies over step aside by
    /// themselves, and [`Self::dimension_placed`] is told of each new one.
    fn is_power_dimension(&self) -> bool {
        false
    }
    /// `new` is in the drawing as `_entity`, and the lines of the space's
    /// dimensions are now `_lines`.
    fn dimension_placed(
        &mut self,
        _new: Handle,
        _entity: &EntityType,
        _lines: Vec<crate::modules::annotate::powerdim::DimensionLine>,
    ) {
    }
}

/// PRESSPULL: the face or region pulled, the deferred hover and the result of an apply.
/// A command without it answers `None` from [`CadCommand::presspull`].
pub trait Presspull {
    /// Expensive bounded-area acquisition runs once after cursor dwell, not
    /// from every pointer event. The host supplies the same WCS surface pick
    /// used for clicks, and clears the overlay when movement resumes.
    fn entity_pick_deferred_hover(&self) -> bool {
        false
    }
    fn on_deferred_entity_hover(
        &mut self,
        _scene: &Scene,
        _handle: Option<Handle>,
        _point: DVec3,
    ) -> Vec<WireModel> {
        Vec::new()
    }
    /// Supply a resolved PRESSPULL target after an object or bounded-area pick.
    fn on_presspull_target(
        &mut self,
        _target: crate::scene::model::presspull_model::PresspullTarget,
    ) {
    }
    /// Resume PRESSPULL after an atomic apply attempt. A failed operation keeps
    /// the current targets available for another distance or selection undo.
    fn on_presspull_applied(&mut self, _success: bool) {}
}

/// STRETCH: points and objects taken out of the stretch, and the snap wires of the original geometry.
/// A command without it answers `None` from [`CadCommand::stretch_edit`].
pub trait StretchEdit {
    /// Geometry epoch and edited space for the accumulated crossing windows.
    fn stretch_window_source(&self) -> Option<(u64, u64)> {
        None
    }

    /// Remove one selected vertex in STRETCH's crossing-window collection stage.
    /// Other commands keep the normal Shift+grip behavior.
    fn remove_stretch_point(&mut self, _handle: Handle, _point: Option<i32>) -> bool {
        false
    }
    /// Remove a whole object in STRETCH's crossing-window collection stage.
    fn remove_stretch_entity(&mut self, _handle: Handle) -> bool {
        false
    }
    /// Consume the matching release after STRETCH removed a selected grip.
    fn consume_stretch_remove_release(&mut self) -> bool {
        false
    }
    /// Original, stationary wires available as discrete snap references while
    /// a command shows replacement geometry. Never includes the moving preview.
    /// The default leaves every other command's snapping unchanged.
    fn preview_original_snap_wires(&self) -> &[WireModel] {
        &[]
    }
}

/// Testing a block parameter in the Block Editor: the parameter dragged and its preview.
/// A command without it answers `None` from [`CadCommand::block_parameter_test`].
pub trait BlockParameterTest {
    /// Native parameter being edited, for read-only grip feedback. A missing
    /// reference denotes the editor's temporary Test Block reference.
    fn block_parameter_target(&self) -> Option<(Option<document::Handle>, document::Handle)> {
        None
    }
    fn block_parameter_grip_id(&self) -> Option<usize> {
        None
    }
    /// Non-mutating parameter input for the host's staged geometry preview.
    fn block_parameter_preview(&self, _cursor: DVec3, _typed: Option<&str>) -> Option<CmdResult> {
        None
    }
}

/// A command a plugin runs out of process: which plugin and command it is, and the panel updates it sends.
/// A command without it answers `None` from [`CadCommand::plugin_command`].
pub trait PluginCommand {
    /// True for plugin-owned interactive commands (`PluginInteractiveAdapter`
    /// and `PluginProcessInteractiveAdapter`) so their entity commits join an
    /// open held plugin undo group instead of splitting it.
    fn is_plugin_command(&self) -> bool {
        false
    }
    /// Pending panel updates buffered during interactive command execution.
    fn take_pending_panel_updates(
        &mut self,
    ) -> Vec<(
        String,
        std::collections::HashMap<String, ocs_plugin_api::dialog::DialogValue>,
    )> {
        Vec::new()
    }
    /// For out-of-process plugin commands, the owning plugin's manifest ID.
    fn owner_plugin_id(&self) -> Option<&str> {
        None
    }
    /// For out-of-process plugin commands, the interactive command ID in the runner.
    fn plugin_command_id(&self) -> Option<u64> {
        None
    }
    /// The point the plugin named for ortho and polar tracking to measure the
    /// next point from (API v71); `None` keeps the host's last point.
    fn drafting_base(&self) -> Option<DVec3> {
        None
    }
    /// Run the step stored when the command returned `CmdResult::PluginStep`,
    /// with `host` serving the plugin's reads and table changes meanwhile.
    #[cfg(not(target_arch = "wasm32"))]
    fn run_step(&mut self, _host: &mut dyn ocs_plugin_api::host::HostApi) -> CmdResult {
        CmdResult::Cancel
    }
    /// A control event of the command's open dialog with `host` behind it.
    /// `None` = the command has no hosted form; use `on_dialog_action`.
    #[cfg(not(target_arch = "wasm32"))]
    fn dialog_action_hosted(
        &mut self,
        _host: &mut dyn ocs_plugin_api::host::HostApi,
        _event: ocs_plugin_api::dialog::DialogEvent,
    ) -> Option<ocs_plugin_api::dialog::DialogActionResponse> {
        None
    }
}

/// A gap that Close gap repairs: the loose end of `object` at `from`, and the
/// point of `other` at `to` that it almost meets (world). Both can be the same
/// polyline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HatchGap {
    pub object: Handle,
    pub from: DVec3,
    pub other: Handle,
    pub to: DVec3,
}

/// The Hatch panel: the settings and previews a command shows in it while it runs (HATCH, HATCHEDIT).
/// A command without it answers `None` from [`CadCommand::hatch_panel`].
pub trait HatchPanel {
    fn hatch_boundary_plane(&self, _input: &StepInput) -> Option<WorkingPlane> {
        None
    }
    fn hatch_boundary_source_missing(&self, _handle: Handle) -> bool {
        false
    }
    fn add_hatch_boundary_sources(
        &mut self,
        _sources: rustc_hash::FxHashMap<Handle, crate::scene::BoundarySource>,
        _screen: bool,
    ) {}
    /// The plane that the last pick or selection found no boundary in, while
    /// the command can still move to the height of other objects: it has no
    /// area yet.
    fn hatch_missed_plane(&self) -> Option<WorkingPlane> {
        None
    }
    /// Moves to `plane`, with the objects in it as `sources`, when `input`
    /// has a boundary there; `false` leaves the command as it was.
    fn move_hatch_plane(
        &mut self,
        _plane: WorkingPlane,
        _sources: rustc_hash::FxHashMap<Handle, crate::scene::BoundarySource>,
        _input: &StepInput,
    ) -> bool {
        false
    }

    fn hatch_preview_models(&self) -> Option<Vec<crate::scene::model::hatch_model::HatchModel>> {
        None
    }
    /// HPGAPTOL as the command currently has it, so a gap tolerance changed
    /// at its prompt is kept for later boundary picks. Default `None`.
    fn hatch_gap_tolerance(&self) -> Option<f64> {
        None
    }
    /// The gaps, as two world points each, that kept the last pick or
    /// selection from a closed boundary; the host marks them.
    fn hatch_gaps(&self) -> Vec<[DVec3; 2]> {
        Vec::new()
    }
    /// The gap of [`Self::hatch_gaps`] that was zoomed to last.
    fn hatch_gap_shown(&self) -> Option<usize> {
        None
    }
    /// The gap that was zoomed to last, with the objects it is between.
    fn hatch_gap_to_close(&self) -> Option<HatchGap> {
        None
    }
    /// The plane of the boundary sources, once the command has some.
    fn hatch_source_plane(&self) -> Option<WorkingPlane> {
        None
    }
    /// The repair of a gap changed `handles` (`closed`), or was taken back:
    /// `sources` is what they are now. The command searches its area again.
    fn hatch_gap_repaired(
        &mut self,
        _handles: Vec<Handle>,
        _sources: rustc_hash::FxHashMap<Handle, crate::scene::BoundarySource>,
        _closed: bool,
    ) -> CmdResult {
        CmdResult::NeedPoint
    }
    /// HATCH / GRADIENT's boundary method and draw mode after a change at a
    /// prompt, kept for the next start. Default `None`.
    fn hatch_prefs(&self) -> Option<crate::entities::hatch::HatchPrefs> {
        None
    }
    /// HATCH's settings for the Hatch panel; `None` for other commands.
    fn hatch_settings(&self) -> Option<crate::entities::hatch::HatchSettings> {
        None
    }
    /// Settings edited in the Hatch panel.
    fn set_hatch_settings(&mut self, _settings: crate::entities::hatch::HatchSettings) {}
    /// The panel's Pick origin: ask for the point the pattern starts at.
    fn begin_hatch_origin(&mut self) -> bool {
        false
    }
    /// The panel's Inherit Properties: ask for a hatch to take the settings
    /// from. `false` when the command has no such pick (HATCHEDIT).
    fn begin_hatch_inherit(&mut self) -> bool {
        false
    }
    /// HATCHEDIT asks for boundaries to add to the hatch.
    fn picks_hatch_boundaries(&self) -> bool {
        false
    }
    /// HATCHEDIT's Add boundaries: ask for internal points, or for objects
    /// (`select`), among `sources` in the hatch's `plane`. What was picked
    /// and changed before stays.
    fn pick_hatch_boundaries(
        &mut self,
        _plane: WorkingPlane,
        _sources: rustc_hash::FxHashMap<Handle, crate::scene::BoundarySource>,
        _select: bool,
    ) {}
    /// HATCHEDIT's Remove boundaries: ask for the loops to take away.
    /// `false` when the command asks for them in another way (HATCH).
    fn begin_hatch_removal(&mut self) -> bool {
        false
    }
    /// The loops picked to be added to the hatch (#5376).
    fn hatch_added_paths(&self) -> Vec<document::entities::BoundaryPath> {
        Vec::new()
    }
    /// The picks, in WCS, that each take away the hatch's loop nearest them
    /// (#5071).
    fn hatch_removed_at(&self) -> &[[f64; 3]] {
        &[]
    }
    /// Whether HATCHEDIT has anything to write: settings of the panel, or
    /// loops added or removed.
    fn hatch_edit_changes(&self) -> bool {
        self.hatch_panel_edit()
            .is_some_and(|(_, before, after)| before != after)
            || !self.hatch_removed_at().is_empty()
            || !self.hatch_added_paths().is_empty()
    }
    /// HATCHEDIT's panel edit: the hatch, the settings the panel opened
    /// with, and the settings it shows now. Default `None`.
    fn hatch_panel_edit(
        &self,
    ) -> Option<(
        Handle,
        crate::entities::hatch::HatchSettings,
        crate::entities::hatch::HatchSettings,
    )> {
        None
    }
}

/// Attribute requests: an insert that asks for its attribute values before it is committed (ATTREQ).
/// A command without it answers `None` from [`CadCommand::attribute_request`].
pub trait AttributeRequest {
    /// Inject block attribute definitions after the INSERT point is picked.
    fn attreq_set_attdefs(
        &mut self,
        _attdefs: Vec<document::entities::AttributeDefinition>,
    ) -> Option<document::EntityType> {
        None
    }
    /// Supply the referenced block's insertion base point so the attributes
    /// the command now owns are placed through the same base-point convention
    /// as the render path. Default: no-op (no base point).
    fn attreq_set_block_base(&mut self, _base: document::types::Vector3) {}
    /// The host hands a parked block placement the drawing before the
    /// attribute questions, so it can measure the block. Default: no-op.
    fn attreq_set_document(&mut self, _document: &document::Document) {}
    /// Cancel on the attribute form keeps the defaults instead of dropping
    /// the placement. Default: false.
    fn attreq_cancel_keeps_defaults(&self) -> bool {
        false
    }
    /// The host answers this placement's attribute questions from a form, so
    /// the verify pass is not asked a second time. Default: no-op.
    fn attreq_from_dialog(&mut self) {}
    /// After the host commits an ATTREQ insert: keep the command running
    /// (repeated placement) instead of ending it.
    fn attreq_continue(&self) -> bool {
        false
    }
    /// Returns the INSERT entity built so far (pending attr fill) if this is an
    /// ATTREQ-aware INSERT command waiting for attdef injection.
    /// Called by the host after `AttreqNeeded` to commit the completed Insert.
    fn attreq_take_insert(&mut self) -> Option<document::EntityType> {
        None
    }
}

/// Dynamic input: what the boxes beside the cursor ask for and show at this step.
/// A command without it answers `None` from [`CadCommand::dynamic_input`].
pub trait DynamicInput {
    /// What the command is asking for at this step, used to label the
    /// dynamic-input overlay. Default is a point pick; commands waiting
    /// on a radius/length return `Distance` and angle prompts return
    /// `Angle`.
    fn dyn_field(&self) -> DynField {
        DynField::Point
    }
    /// When true, a value typed into the dynamic-input box for this step is
    /// committed via `on_text_input` (as a string the command parses) rather
    /// than resolved into a point. Used by steps whose typed value is a span /
    /// included angle / length the command interprets itself (e.g. ARC angle
    /// modes), while the box still previews a live value from the cursor.
    fn dyn_commit_as_text(&self) -> bool {
        false
    }
    /// Whether a bare dynamic angle inherits its sign from the world-XY
    /// cursor side. Commands with their own 3D axis semantics opt out.
    fn dyn_auto_sign_angle(&self) -> bool {
        true
    }
    /// Explicit per-step dynamic-input description. `Some(spec)` takes full
    /// control of the boxes, guide geometry and anchor for this step; `None`
    /// (the default) falls back to the legacy `dyn_field()` behaviour so
    /// commands that haven't migrated keep working unchanged.
    fn dyn_spec(&self) -> Option<DynSpec> {
        None
    }
    /// Live value for the dynamic-input scalar box, derived from the cursor
    /// world position. Lets a command drive a typed prompt by mouse — e.g.
    /// OFFSET returns the perpendicular distance from the cursor to the
    /// object being offset, so moving the cursor fills in the distance.
    /// Returns `None` when the value can only be typed (a count, or a
    /// distance with no reference yet). The string the host commits is this
    /// value formatted; the command's own `on_text_input` parses it back.
    fn dyn_live_value(&self, _cursor: DVec3) -> Option<f64> {
        None
    }
    /// Optional world-space point where the dynamic value box should be
    /// centred. The view projects it with the active camera.
    fn dyn_label_point(&self, _cursor: DVec3) -> Option<DVec3> {
        None
    }
}

// ── Autocomplete registry ─────────────────────────────────────────────────
//
// Every `impl CadCommand for Foo` module submits the names it answers to
// at compile time via `inventory::submit!`. The command-line autocomplete
// then iterates the resulting collection at runtime — no central list to
// keep in sync.
//
// Non-interactive one-shot dispatch arms (NEW, OPEN, SAVE, …) live in
// `app/commands.rs` and don't have a `CadCommand` impl; they're absent
// from autocomplete by design. Add an explicit `inventory::submit!` next
// to their dispatch arm if you want them surfaced.

pub struct CommandRegistration {
    pub names: &'static [&'static str],
}

inventory::collect!(CommandRegistration);

/// A command started by its name alone: the command line, a ribbon button
/// and a script reach it the same way. Registered next to the command
/// (`inventory::submit!`); the application starts it, shows its prompt and
/// makes it the active command.
pub struct CommandStart {
    pub names: &'static [&'static str],
    pub start: fn() -> Box<dyn CadCommand>,
    /// A step that another command or a button sends, not a command that a
    /// user types: it is not in the command-name list.
    pub internal: bool,
}

impl CommandStart {
    /// A command that a user types.
    pub const fn new(names: &'static [&'static str], start: fn() -> Box<dyn CadCommand>) -> Self {
        Self {
            names,
            start,
            internal: false,
        }
    }

    /// A step that another command or a button sends.
    pub const fn internal(
        names: &'static [&'static str],
        start: fn() -> Box<dyn CadCommand>,
    ) -> Self {
        Self {
            names,
            start,
            internal: true,
        }
    }
}

inventory::collect!(CommandStart);

/// The command started by `name` alone, if one is registered.
pub fn command_start(name: &str) -> Option<&'static CommandStart> {
    inventory::iter::<CommandStart>
        .into_iter()
        .find(|start| start.names.contains(&name))
}

/// The names of the commands that start by name alone; not all of them are
/// in [`all_registered_command_names`].
pub fn command_start_names() -> impl Iterator<Item = &'static str> {
    inventory::iter::<CommandStart>
        .into_iter()
        .flat_map(|start| start.names.iter().copied())
}

/// One-line summary of a command or system variable from its wiki page.
pub fn command_summary(name: &str) -> Option<&'static str> {
    static SUMMARIES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/command_summaries.rs"));
    let name = name.trim_start_matches(['\'', '_']).to_ascii_uppercase();
    if let Some(summary) = ocs_base::i18n::command_summary(&name) {
        return Some(summary);
    }
    SUMMARIES
        .binary_search_by(|(key, _)| (*key).cmp(name.as_str()))
        .ok()
        .map(|idx| SUMMARIES[idx].1)
}

/// All registered command names, including aliases.
pub fn all_registered_command_names() -> Vec<&'static str> {
    inventory::iter::<CommandRegistration>
        .into_iter()
        .flat_map(|r| r.names.iter().copied())
        .collect()
}

/// A TCOUNT start or increment: a whole number, negative allowed, arithmetic
/// allowed (`=10*5`).
fn tcount_number(text: &str) -> Option<i64> {
    crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Count)
        .ok()
        .map(|n| n as i64)
}

#[cfg(test)]
mod constraint_registry_tests {
    use super::*;

    /// Ensures every constraint command remains discoverable by autocomplete
    /// and command listings.
    #[test]
    fn every_constraint_command_is_in_the_autocomplete_registry() {
        let names = all_registered_command_names();
        for id in [
            "CCONSTRAINT",
            "GCCOINCIDENT",
            "GEOMCONSTRAINT",
            "EDCONSTRAINT",
            "CPCONSTRAINT",
            "MPCONSTRAINT",
            "OCCONSTRAINT",
            "GCHORIZONTAL",
            "VCONSTRAINT",
            "GCVERTICAL",
            "PCONSTRAINT",
            "QCONSTRAINT",
            "GCPERPENDICULAR",
            "ECONSTRAINT",
            "GCEQUAL",
            "TCONSTRAINT",
            "GCCONCENTRIC",
            "NRCONSTRAINT",
            "LCONSTRAINT",
            "FXCONSTRAINT",
            "GCFIX",
            "SYCONSTRAINT",
            "GCPARALLEL",
            "GCCOLLINEAR",
            "GCTANGENT",
            "GCSYMMETRIC",
            "DCONSTRAINT",
            "ACONSTRAINT",
        ] {
            assert!(
                names.contains(&id),
                "{id} is missing from the command registry"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each translated summary names a command or variable that has an
    /// English one, so a renamed page cannot leave a stale line (#3191).
    #[test]
    fn translated_summaries_name_known_commands() {
        static SUMMARIES: &[(&str, &str)] =
            include!(concat!(env!("OUT_DIR"), "/command_summaries.rs"));
        let german = include_str!("../../../../locales/de-DE/command-summaries.txt");
        let mut count = 0;
        for line in german.lines().filter(|line| !line.starts_with('#')) {
            let (name, summary) = line.split_once(" = ").expect(line);
            assert!(!summary.trim().is_empty(), "{line}");
            assert!(SUMMARIES.iter().any(|(key, _)| *key == name), "{name}");
            count += 1;
        }
        assert!(count > 1000, "{count}");
    }

    #[test]
    fn mid2point_command() {
        let mut cmd = Mid2PointCommand::new();
        assert_eq!(cmd.name(), "MTP");
        assert_eq!(cmd.prompt(), "_mtp Specify first point of mid:");

        // First point
        let res = cmd.on_point(DVec3::new(10.0, 20.0, 0.0));
        assert!(matches!(res, CmdResult::NeedPoint));
        assert_eq!(cmd.prompt(), "_mtp Specify second point of mid:");

        // Preview wires
        let wires = cmd.on_preview_wires(DVec3::new(30.0, 40.0, 0.0));
        assert!(!wires.is_empty());

        // Second point
        let res = cmd.on_point(DVec3::new(30.0, 40.0, 0.0));
        assert!(matches!(res, CmdResult::ReturnPoint(mid) if mid == DVec3::new(20.0, 30.0, 0.0)));
    }

    #[test]
    fn point_filter_parses_the_six_filters_only() {
        for token in [".X", ".y", " .Z ", ".XY", ".xz", ".YZ"] {
            assert!(PointFilter::parse(token).is_some(), "{token}");
        }
        for token in ["X", ".", ".5", ".W", ".XX", ".YX", ".XYZ", "..X", ""] {
            assert!(PointFilter::parse(token).is_none(), "{token}");
        }
    }

    /// The filtered axes come from the first point and the others from the
    /// second, both in the command's plane: a UCS turned 30° about Z, with
    /// its origin away from the WCS origin.
    #[test]
    fn point_filter_command_combines_the_points_in_its_plane() {
        let (sin, cos) = 30f64.to_radians().sin_cos();
        let plane = WorkingPlane::new(
            DVec3::new(3.0, -2.0, 1.5),
            DVec3::new(cos, sin, 0.0),
            DVec3::new(-sin, cos, 0.0),
        );
        let first = DVec3::new(1.0, 2.0, 3.0);
        let second = DVec3::new(7.0, 11.0, 13.0);
        for (filter, need, expected) in [
            (".X", "(need YZ):", DVec3::new(1.0, 11.0, 13.0)),
            (".XZ", "(need Y):", DVec3::new(1.0, 11.0, 3.0)),
            (".YZ", "(need X):", DVec3::new(7.0, 2.0, 3.0)),
        ] {
            let mut cmd = PointFilterCommand::new(PointFilter::parse(filter).unwrap(), None);
            cmd.set_working_plane(plane);
            assert_eq!(cmd.prompt(), format!("{filter} of:"));
            assert!(matches!(
                cmd.on_point(plane.to_world(first)),
                CmdResult::NeedPoint
            ));
            assert_eq!(cmd.prompt(), need);
            let CmdResult::ReturnPoint(point) = cmd.on_point(plane.to_world(second)) else {
                panic!("{filter}: no point returned");
            };
            assert!(
                plane.to_local(point).abs_diff_eq(expected, 1e-9),
                "{filter}: {:?}",
                plane.to_local(point)
            );
        }
    }

    #[test]
    fn tracking_keeps_each_point_on_an_axis_of_the_previous() {
        assert!(is_tracking_token("tk") && is_tracking_token("_TRACKING"));
        let mut cmd = TrackingCommand::new(None);
        assert!(matches!(cmd.on_enter(), CmdResult::Cancel));
        let mut cmd = TrackingCommand::new(None);
        cmd.on_point(DVec3::new(1.0, 2.0, 0.0));
        cmd.on_point(DVec3::new(11.0, 3.0, 0.0));
        cmd.on_point(DVec3::new(10.0, 7.0, 0.0));
        assert!(
            matches!(cmd.on_enter(), CmdResult::ReturnPoint(p) if p == DVec3::new(11.0, 7.0, 0.0))
        );
    }

    #[test]
    fn point_filter_cancel_restores_the_previous_point() {
        let previous = Some(DVec3::new(4.0, 5.0, 6.0));
        let mut cmd = PointFilterCommand::new(PointFilter::parse(".X").unwrap(), previous);
        assert_eq!(cmd.modifier_restore_point(), Some(previous));
        assert!(matches!(cmd.on_escape(), CmdResult::Cancel));
        assert!(matches!(cmd.on_enter(), CmdResult::Cancel));
    }

    #[test]
    fn mid2point_cancel() {
        let mut cmd = Mid2PointCommand::new();
        assert!(matches!(cmd.on_escape(), CmdResult::Cancel));
        assert!(matches!(cmd.on_enter(), CmdResult::Cancel));
    }

    #[test]
    fn mtp_registered() {
        let names = all_registered_command_names();
        assert!(names.contains(&"MTP"));
        assert!(names.contains(&"M2P"));
    }
}

#[cfg(test)]
mod typed_unit_tests {
    /// A TCOUNT start or increment is a whole number, negative allowed.
    #[test]
    fn a_tcount_number_is_whole() {
        assert_eq!(super::tcount_number("=10*5"), Some(50));
        assert_eq!(super::tcount_number("-2"), Some(-2));
        assert_eq!(super::tcount_number("2.5"), None);
    }
}
