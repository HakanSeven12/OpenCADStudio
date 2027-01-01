// The interactive front-ends of commands that work inline: they ask for the
// arguments step by step and dispatch the finished command line.

use super::*;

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
    /// The answer that is the opposite corner of a rectangle.
    corner_at: Option<usize>,
}

impl ScriptPromptCommand {
    pub fn new(name: &'static str, flow: PromptFlow) -> Self {
        Self {
            name,
            answers: Vec::new(),
            flow,
            raw_from: usize::MAX,
            corner_at: None,
        }
    }

    /// Take the answers from number `from` on as typed (names with spaces,
    /// `255,128,0`).
    pub fn raw_from(mut self, from: usize) -> Self {
        self.raw_from = from;
        self
    }

    /// Answer number `at` is the opposite corner of a rectangle: Ortho and
    /// Polar leave it free.
    pub fn corner_at(mut self, at: usize) -> Self {
        self.corner_at = Some(at);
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

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for ScriptPromptCommand {
    fn picks_rectangle_corner(&self) -> bool {
        self.corner_at == Some(self.answers.len())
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

/// A TCOUNT start or increment: a whole number, negative allowed, arithmetic
/// allowed (`=10*5`).
fn tcount_number(text: &str) -> Option<i64> {
    crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Count)
        .ok()
        .map(|n| n as i64)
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
