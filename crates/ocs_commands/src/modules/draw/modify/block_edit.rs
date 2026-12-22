// BEDIT — block editor as a dedicated "space" tab (issue #261).
//
// Workflow:
//   1. BEDIT: user picks an INSERT (or has one pre-selected).
//   2. A block-editor space opens: rendering, picking and new geometry are
//      scoped to the block's record, so ONLY the block's own (block-local)
//      entities are drawn — no INSERT transform, they show exactly as stored.
//   3. The user edits them with normal commands. Because they ARE the block
//      definition's entities, edits are live.
//   4. Save Block (BEDIT_SAVE): keep the edits and leave the block space.
//      Discard (BEDIT_DISCARD): restore the block to its on-entry snapshot.
//
// Unlike REFEDIT (which copies entities into model space with the INSERT
// transform and inverse-transforms them back on save), a BEDIT space edits the
// block record in place, so there is no copy-back and no transform — the space
// render filter (`current_layout_block_handle`) already draws only the block.

use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdResult};
use crate::modules::{IconKind, ModuleEvent, ToolDef};

/// Right-edge side-toolbar buttons shown while a BEDIT block-editor space is
/// active: save the block edits and leave in one click (BSAVE, which keeps
/// the editor open, stays on the ribbon and the command line), save as, or
/// close with the save prompt.
pub fn block_edit_tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            id: "BEDIT_SAVE",
            label: "Save and Close Block Editor",
            icon: IconKind::Svg(include_bytes!("../../../../../../assets/icons/mt_ok.svg")),
            event: ModuleEvent::Command("BEDIT_SAVE".to_string()),
        },
        ToolDef {
            id: "BSAVEAS",
            label: "Save Block As",
            icon: IconKind::Svg(include_bytes!("../../../../../../assets/icons/ui/save.svg")),
            event: ModuleEvent::Command("BSAVEAS".to_string()),
        },
        ToolDef {
            id: "BSAVEFILE",
            label: "Save Block to File",
            icon: IconKind::Svg(include_bytes!("../../../../../../assets/icons/blocks/insert.svg")),
            event: ModuleEvent::Command("BSAVEFILE".to_string()),
        },
        ToolDef {
            id: "BCLOSE",
            label: "Close Block Editor",
            icon: IconKind::Svg(include_bytes!("../../../../../../assets/icons/mt_cancel.svg")),
            event: ModuleEvent::Command("BCLOSE".to_string()),
        },
    ]
}

// ── Session state (held in DocumentTab) ───────────────────────────────────

/// One open BEDIT block-editor tab. Lives in `DocumentTab::block_edits`.
#[derive(Clone)]
pub struct BlockEditSession {
    /// Name of the block being edited (also the space-tab label).
    pub block_name: String,
    /// Handle of the block record whose entities are being edited.
    pub br_handle: Handle,
    /// Space to return to when the block editor closes (the layout that was
    /// active when BEDIT began).
    pub return_layout: String,
    /// Parent block tab to return to for a nested BEDIT session. `None` returns
    /// to `return_layout`.
    pub return_block: Option<String>,
    /// Camera state of the space that was active when BEDIT began, restored
    /// on Save/Discard so the view returns exactly where it was (#425).
    pub return_camera: crate::scene::view::camera::Camera,
    /// Camera owned by this block tab. Updated whenever another space tab is
    /// activated, then restored when the user returns to this block.
    pub editor_camera: crate::scene::view::camera::Camera,
    /// Transient UCS being manipulated in this block tab. On commit its full
    /// frame is baked into the definition and this returns to `None`.
    pub editor_ucs: Option<document::tables::Ucs>,
    /// Snapshot of the document prior to creating an empty new block for editing.
    /// If the session is closed without saving, this snapshot is restored so
    /// no block record remains in the block table.
    pub unpersisted_pre_document: Option<document::Document>,
}

// ── BEDIT pick command ─────────────────────────────────────────────────────

/// Step 1: wait for the user to pick a single INSERT entity to edit.
pub struct BlockEditPickCommand;

impl Default for BlockEditPickCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockEditPickCommand {
    pub fn new() -> Self {
        Self
    }
}

impl CadCommand for BlockEditPickCommand {
    fn name(&self) -> &'static str {
        "BEDIT"
    }
    fn prompt(&self) -> String {
        crate::t!("BEDIT  Select block reference to edit:").into_owned()
    }
    fn needs_entity_pick(&self) -> bool {
        true
    }
    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        // Signal the host to open the block-editor space for this INSERT.
        CmdResult::Relaunch(format!("BEDIT_BEGIN:{}", handle.value()), vec![handle])
    }
    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration { names: &["BEDIT"] }); // BlockEditPickCommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["BEDIT_SAVE"]
});
inventory::submit!(crate::command::CommandRegistration {
    names: &["BEDIT_DISCARD"]
});
inventory::submit!(crate::command::CommandRegistration {
    names: &["BSAVE", "BSAVEAS", "BSAVEFILE", "BCLOSE"]
});
inventory::submit!(crate::command::CommandRegistration {
    names: &["BTESTBLOCK", "BCLOSETESTBLOCK"]
});
