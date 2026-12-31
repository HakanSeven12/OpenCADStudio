// VPLAYER — per-viewport layer freeze/thaw/overrides command.
//
// Usage (command line):
//   VPLAYER
//   > F <layer_name>           → freeze layer in active viewport
//   > T <layer_name>           → thaw layer in active viewport
//   > F ALL <layer_name>       → freeze layer in ALL viewports
//   > T ALL <layer_name>       → thaw layer in ALL viewports
//   > COLOR <layer> <color>    → per-viewport colour override
//   > LINETYPE <layer> <name>  → per-viewport linetype override
//   > LINEWEIGHT <layer> <mm>  → per-viewport lineweight override
//   > TRANSPARENCY <layer> <n> → per-viewport alpha override (0-90, by %)
//   > R <layer_name>           → back to the layer's setting for new viewports
//   > ?                        → list the layers frozen in a viewport
//   > Enter                    → exit
//
// An option without its arguments asks for them, and then for the viewports:
// all, picked ones, the current one or all but that. On the sheet itself,
// with no viewport active, a one-line option asks for the viewports too.
//
// Layer names are case-insensitive. Several names, separated by spaces or
// commas, and the wildcards `*` and `?` are accepted; a name with spaces goes
// in double quotes.
// Colour override values are accepted as names (ByLayer, ByBlock, Red, ...),
// indices 1-255 or an R,G,B triple — the same syntax as CHPROP COLOR.

use crate::t;
use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind, VpOverrideChannel};
use crate::scene::model::wire_model::WireModel;
use crate::command::result::{DocumentEdit, VpLayerAction};

/// Split at spaces, except inside double quotes.
fn split_quoted(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut token = String::new();
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !token.is_empty() {
                    tokens.push(std::mem::take(&mut token));
                }
            }
            c => token.push(c),
        }
    }
    if !token.is_empty() {
        tokens.push(token);
    }
    tokens
}

/// Which question a VPLAYER option typed without its arguments is at.
enum Step {
    Option,
    /// The layer names for the chosen option.
    Layers(VpLayerAction),
    /// The value of a property override, before its layers.
    Value(VpOverrideChannel),
    /// The viewports to change, with everything else answered.
    Viewports(VpLayerAction, Vec<String>),
    /// Viewports picked on the sheet for it, until Enter.
    Pick(VpLayerAction, Vec<String>, Vec<Handle>),
    /// A viewport picked on the sheet to list its frozen layers.
    List,
}

pub struct VplayerCommand {
    /// The viewport being worked in; none on the sheet itself.
    active: Option<Handle>,
    /// The viewports of the layout, for All and Except current.
    layout: Vec<Handle>,
    step: Step,
}

impl VplayerCommand {
    pub fn new(vp_handle: Handle) -> Self {
        Self { active: Some(vp_handle), layout: Vec::new(), step: Step::Option }
    }

    /// Started on a layout: `active` is the viewport being worked in, if any.
    pub fn on_layout(active: Option<Handle>, layout: Vec<Handle>) -> Self {
        Self { active, layout, step: Step::Option }
    }

    /// Everything but the viewports is answered.
    fn ask_viewports(&mut self, action: VpLayerAction, layers: Vec<String>) -> CmdResult {
        self.step = Step::Viewports(action, layers);
        CmdResult::NeedPoint
    }

    /// The edit, back at the option prompt.
    fn finish(&mut self, viewports: Vec<Handle>) -> CmdResult {
        match std::mem::replace(&mut self.step, Step::Option) {
            Step::Viewports(action, layers) | Step::Pick(action, layers, _) => {
                CmdResult::Edit(DocumentEdit::VpLayers { viewports, action, layers })
            }
            _ => CmdResult::NeedPoint,
        }
    }

    /// An option word: with its arguments on the same line it acts at once in
    /// the current viewport (or `ALL`), without them it asks.
    fn option(&mut self, text: &str) -> Option<CmdResult> {
        let tokens = split_quoted(text);
        let op = tokens.first()?.trim_start_matches('_').to_uppercase();
        if op == "?" {
            return Some(match self.active {
                Some(viewport) => CmdResult::Edit(DocumentEdit::ListVpLayers(viewport)),
                None => {
                    self.step = Step::List;
                    CmdResult::NeedPoint
                }
            });
        }
        let channel = match op.as_str() {
            "COLOR" | "COL" | "COLOUR" | "C" => Some(VpOverrideChannel::Color),
            "LINETYPE" | "LT" | "LTYPE" | "L" => Some(VpOverrideChannel::Linetype),
            "LINEWEIGHT" | "LW" | "LWEIGHT" => Some(VpOverrideChannel::Lineweight),
            "TRANSPARENCY" | "ALPHA" | "A" | "TR" => Some(VpOverrideChannel::Alpha),
            _ => None,
        };
        let action = match op.as_str() {
            "F" | "FREEZE" => Some(VpLayerAction::Freeze),
            "T" | "THAW" => Some(VpLayerAction::Thaw),
            "R" | "RESET" => Some(VpLayerAction::Reset),
            _ => None,
        };
        let all = tokens.get(1).is_some_and(|word| word.eq_ignore_ascii_case("ALL"));
        let rest = &tokens[if all { 2 } else { 1 }..];
        // Handle::NULL stands for every viewport of the layout.
        let target = if all { Some(Handle::NULL) } else { self.active };

        if let Some(channel) = channel {
            let Some((layer, value)) = rest.split_first() else {
                if all {
                    return None;
                }
                self.step = Step::Value(channel);
                return Some(CmdResult::NeedPoint);
            };
            let value = value.join(" ");
            if value.trim().is_empty() {
                return None;
            }
            return Some(match target {
                Some(vp_handle) => CmdResult::Edit(DocumentEdit::VpLayerOverride {
                    vp_handle,
                    layer: layer.clone(),
                    channel,
                    value,
                }),
                None => self.ask_viewports(VpLayerAction::Override(channel, value), vec![layer.clone()]),
            });
        }
        let action = action?;
        if rest.is_empty() {
            if all {
                return None;
            }
            self.step = Step::Layers(action);
            return Some(CmdResult::NeedPoint);
        }
        let layers = rest.to_vec();
        let Some(vp_handle) = target else {
            return Some(self.ask_viewports(action, layers));
        };
        Some(CmdResult::Edit(match action {
            VpLayerAction::Freeze => DocumentEdit::VpLayerUpdate { vp_handle, freeze: layers, thaw: vec![] },
            VpLayerAction::Thaw => DocumentEdit::VpLayerUpdate { vp_handle, freeze: vec![], thaw: layers },
            action => DocumentEdit::VpLayers {
                viewports: if vp_handle.is_null() { self.layout.clone() } else { vec![vp_handle] },
                action,
                layers,
            },
        }))
    }
}

impl CadCommand for VplayerCommand {
    fn name(&self) -> &'static str {
        "VPLAYER"
    }

    fn prompt(&self) -> String {
        match &self.step {
            Step::Option => t!("VPLAYER  Enter an option, or F|T|R <layer>, or COLOR|LINETYPE|LINEWEIGHT|ALPHA <layer> <value>  |  Enter = Exit:"),
            Step::Value(_) => t!("VPLAYER  Enter the new value:"),
            Step::Layers(VpLayerAction::Freeze) => t!("VPLAYER  Enter layer name(s) to freeze:"),
            Step::Layers(VpLayerAction::Thaw) => t!("VPLAYER  Enter layer name(s) to thaw:"),
            Step::Layers(VpLayerAction::Reset) => t!("VPLAYER  Enter layer name(s) to reset <*>:"),
            Step::Layers(_) => t!("VPLAYER  Enter layer name(s) to change:"),
            Step::Viewports(..) if self.active.is_some() => {
                t!("VPLAYER  Specify viewports [All/Select/Current/eXcept current] <Current>:")
            }
            Step::Viewports(..) => t!("VPLAYER  Specify viewports [All/Select] <All>:"),
            Step::Pick(..) => t!("VPLAYER  Select viewports, Enter to finish:"),
            Step::List => t!("VPLAYER  Select a viewport:"),
        }
        .into_owned()
    }

    fn options(&self) -> Vec<CmdOption> {
        match &self.step {
            Step::Option => vec![
                CmdOption::new("?", "?"),
                CmdOption::new("Color", "COLOR"),
                CmdOption::new("Linetype", "LINETYPE"),
                CmdOption::new("Lineweight", "LINEWEIGHT"),
                CmdOption::new("Transparency", "TRANSPARENCY"),
                CmdOption::new("Freeze", "F"),
                CmdOption::new("Thaw", "T"),
                CmdOption::new("Reset", "R"),
            ],
            Step::Viewports(..) => {
                let mut options = vec![CmdOption::new("All", "A"), CmdOption::new("Select", "S")];
                if self.active.is_some() {
                    options.push(CmdOption::new("Current", "C"));
                    options.push(CmdOption::new("Except current", "X"));
                }
                options
            }
            _ => Vec::new(),
        }
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, Step::Pick(..) | Step::List)
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if !self.layout.contains(&handle) {
            return CmdResult::ReportError(t!("VPLAYER: that object is not a viewport.").into_owned());
        }
        match &mut self.step {
            Step::Pick(_, _, picked) => {
                if !picked.contains(&handle) {
                    picked.push(handle);
                }
                CmdResult::NeedPoint
            }
            Step::List => {
                self.step = Step::Option;
                CmdResult::Edit(DocumentEdit::ListVpLayers(handle))
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn input_kind(&self) -> InputKind {
        InputKind::FreeText
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let text = text.trim();
        if text.is_empty() {
            return Some(self.on_enter());
        }
        match &self.step {
            Step::Option => self.option(text),
            Step::Value(channel) => {
                self.step = Step::Layers(VpLayerAction::Override(*channel, text.to_string()));
                Some(CmdResult::NeedPoint)
            }
            Step::Layers(action) => {
                let action = action.clone();
                Some(self.ask_viewports(action, split_quoted(text)))
            }
            Step::Viewports(..) => {
                let word = text.trim_start_matches('_').to_uppercase();
                let active = self.active;
                let viewports = match (word.as_str(), active) {
                    ("A" | "ALL", _) => self.layout.clone(),
                    ("C" | "CURRENT", Some(active)) => vec![active],
                    ("X" | "EXCEPT" | "EXCEPT CURRENT", Some(active)) => {
                        self.layout.iter().copied().filter(|handle| *handle != active).collect()
                    }
                    ("S" | "SELECT", _) => {
                        if let Step::Viewports(action, layers) = std::mem::replace(&mut self.step, Step::Option) {
                            self.step = Step::Pick(action, layers, Vec::new());
                        }
                        return Some(CmdResult::NeedPoint);
                    }
                    _ => return None,
                };
                Some(self.finish(viewports))
            }
            Step::Pick(..) | Step::List => None,
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        match &self.step {
            Step::Option => CmdResult::Cancel,
            Step::Layers(VpLayerAction::Reset) => self.ask_viewports(VpLayerAction::Reset, vec!["*".into()]),
            Step::Viewports(..) => {
                let viewports = self.active.map_or_else(|| self.layout.clone(), |active| vec![active]);
                self.finish(viewports)
            }
            Step::Pick(_, _, picked) if !picked.is_empty() => {
                let picked = picked.clone();
                self.finish(picked)
            }
            _ => {
                self.step = Step::Option;
                CmdResult::NeedPoint
            }
        }
    }

    fn on_mouse_move(&mut self, _pt: DVec3) -> Option<WireModel> {
        None
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["VPLAYER"]
}); // VplayerCommand
