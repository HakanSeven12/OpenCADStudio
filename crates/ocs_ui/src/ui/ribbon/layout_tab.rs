//! The "Layout" tab's live parts: which of its switches are on, set by the
//! app after every update. The panels' buttons come from `modules::layout`.

use std::cell::Cell;

/// What the tab shows of the current layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LayoutTab {
    /// The picked viewports (all of the layout's with none picked) are locked.
    pub locked: bool,
    /// A viewport is maximized (VPMAX).
    pub maximized: bool,
    /// The cursor works in the model, through a viewport.
    pub in_viewport: bool,
}

thread_local! {
    static STATE: Cell<Option<LayoutTab>> = const { Cell::new(None) };
}

/// Hand the tab the current layout's state (None in model space).
pub fn set(state: Option<LayoutTab>) {
    STATE.with(|cell| cell.set(state));
}

/// Whether the tool `id` shows as on.
pub fn lit(id: &str) -> bool {
    let Some(state) = STATE.with(Cell::get) else {
        return false;
    };
    match id {
        "_LAYOUTTAB LOCK" => state.locked,
        "_LAYOUTTAB MAXIMIZE" => state.maximized,
        "MSPACE" => state.in_viewport,
        "PSPACE" => !state.in_viewport,
        _ => false,
    }
}
