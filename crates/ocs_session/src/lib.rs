//! Open CAD Studio's drawing session: the document being edited and where
//! in it the user works (the current layout and the entered viewport). The
//! scene renders a session and the commands edit one; the session itself
//! knows nothing of either.

use document::{Document, Handle};

/// The drawing session: the document, the layout and viewport being worked in,
/// and whether the layer table changed under the UI.
pub struct Session {
    /// The CAD document — single source of truth for all entities.
    pub document: Document,
    /// Set when an entity creation or update automatically registers a novel
    /// layer into the document layer table, signalling the UI to refresh.
    pub layer_table_dirty: bool,
    /// Active layout name — "Model" or a paper space layout name.
    pub current_layout: String,
    /// The viewport that is currently "entered" (MSPACE mode).
    /// `None` = paper space editing (PSPACE). Only meaningful when
    /// `current_layout != "Model"`.
    pub active_viewport: Option<Handle>,
}

impl Session {
    pub fn new() -> Self {
        Self {
            document: Document::new(),
            layer_table_dirty: false,
            current_layout: "Model".to_string(),
            active_viewport: None,
        }
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}
