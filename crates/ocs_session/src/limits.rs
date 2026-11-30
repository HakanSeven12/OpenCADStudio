//! What `Session` answers and changes that moved from the scene's
//! `limits.rs`: it reads and writes only the session.

use crate::*;


impl Session {
    /// The active input space is model space on the Model tab and while editing
    /// through a floating paper-space viewport (MSPACE).
    pub fn input_uses_model_space(&self) -> bool {
        self.current_layout == "Model" || self.active_viewport.is_some()
    }
}
