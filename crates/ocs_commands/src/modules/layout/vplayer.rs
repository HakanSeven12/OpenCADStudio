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
//   > Enter                    → exit
//
// Layer names are case-insensitive. Several names, separated by spaces or
// commas, and the wildcards `*` and `?` are accepted; a name with spaces goes
// in double quotes.
// Colour override values are accepted as names (ByLayer, ByBlock, Red, ...),
// indices 1-255 or an R,G,B triple — the same syntax as CHPROP COLOR.

use crate::t;
use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdResult, VpOverrideChannel};
use crate::scene::model::wire_model::WireModel;
use crate::command::result::DocumentEdit;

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

pub struct VplayerCommand {
    vp_handle: Handle,
}

impl VplayerCommand {
    pub fn new(vp_handle: Handle) -> Self {
        Self { vp_handle }
    }
}

impl CadCommand for VplayerCommand {
    fn name(&self) -> &'static str {
        "VPLAYER"
    }

    fn prompt(&self) -> String {
        t!("VPLAYER  F|T <layer>  |  COLOR|LINETYPE|LINEWEIGHT|ALPHA <layer> <value>  |  Enter = Exit").into_owned()
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let text = text.trim();
        if text.is_empty() {
            return Some(CmdResult::Cancel);
        }

        let tokens = split_quoted(text);
        if tokens.is_empty() {
            return None;
        }

        let op = tokens[0].to_uppercase();
        let channel = match op.as_str() {
            "COLOR" | "COL" | "COLOUR" => Some(VpOverrideChannel::Color),
            "LINETYPE" | "LT" | "LTYPE" => Some(VpOverrideChannel::Linetype),
            "LINEWEIGHT" | "LW" | "LWEIGHT" => Some(VpOverrideChannel::Lineweight),
            "TRANSPARENCY" | "ALPHA" | "A" => Some(VpOverrideChannel::Alpha),
            _ => None,
        };
        if let Some(channel) = channel {
            // Property override syntax: <COLOR|LINETYPE|LINEWEIGHT|ALPHA> [ALL] <layer> <value...>
            let (all_viewports, layer_start) = if tokens
                .get(1)
                .map(|s| s.to_uppercase().as_str() == "ALL")
                .unwrap_or(false)
            {
                (true, 2)
            } else {
                (false, 1)
            };
            let layer = tokens.get(layer_start)?.to_string();
            let value = tokens
                .get(layer_start + 1..)
                .map(|tail| tail.join(" "))
                .unwrap_or_default();
            if value.trim().is_empty() {
                return None;
            }
            let vp_handle = if all_viewports {
                document::Handle::NULL
            } else {
                self.vp_handle
            };
            return Some(CmdResult::Edit(DocumentEdit::VpLayerOverride {
                vp_handle,
                layer,
                channel,
                value,
            }));
        }

        // Check for ALL keyword: "F ALL layer1 layer2" or "T ALL layer1"
        let (all_viewports, layer_start) = if tokens
            .get(1)
            .map(|s| s.to_uppercase().as_str() == "ALL")
            .unwrap_or(false)
        {
            (true, 2)
        } else {
            (false, 1)
        };

        let layer_names = tokens[layer_start..].to_vec();

        if layer_names.is_empty() {
            return None; // no layer name given — ignore and re-prompt
        }

        // Handle::NULL signals "apply to all viewports" in cmd_result.rs
        let vp_handle = if all_viewports {
            document::Handle::NULL
        } else {
            self.vp_handle
        };

        match op.as_str() {
            "F" | "FREEZE" => Some(CmdResult::Edit(DocumentEdit::VpLayerUpdate {
                vp_handle,
                freeze: layer_names,
                thaw: vec![],
            })),
            "T" | "THAW" => Some(CmdResult::Edit(DocumentEdit::VpLayerUpdate {
                vp_handle,
                freeze: vec![],
                thaw: layer_names,
            })),
            _ => None, // unknown op — ignore
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_mouse_move(&mut self, _pt: DVec3) -> Option<WireModel> {
        None
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["VPLAYER"]
}); // VplayerCommand
