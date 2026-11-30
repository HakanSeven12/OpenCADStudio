//! What `Session` answers and changes that moved from the scene's
//! `view/render.rs`: it reads and writes only the session.

use crate::*;


impl Session {
    /// Whether lines are drawn at their lineweights on screen. `$LWDISPLAY`
    /// decides it in model space and in every layout alike: a layout that
    /// displays plot styles takes its lineweights from the style table, but
    /// AutoCAD and DWG TrueView still draw them hairline while LWDISPLAY is
    /// off.
    pub fn lineweights_on_screen(&self) -> bool {
        self.document.header.lineweight_display
    }
}
