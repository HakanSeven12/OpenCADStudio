//! The application as the REST front door serves it.

use super::OpenCADStudio;
use crate::rest::RestHost;

impl RestHost for OpenCADStudio {
    fn automation_op(&mut self, request: &str) -> serde_json::Value {
        OpenCADStudio::automation_op(self, request)
    }

    fn pump_plugin_requests(&mut self) {
        OpenCADStudio::pump_plugin_requests(self);
    }
}

/// The headless REST channel on loopback (`--http` without files).
pub fn serve_rest(port: u16, read_only: bool) {
    crate::rest::serve(OpenCADStudio::new_headless(read_only), port);
}

/// Loopback REST channel hosted by the GUI process: `OpenCADStudio.exe
/// "<file>" --http <port>` boots the editor with a bridge that forwards
/// requests into the live app (see `app::control::http_bridge`), so a client
/// can read what the person at the screen selected.
pub fn set_gui_http_port(port: u16) {
    super::control::http_bridge::set_gui_http_port(port);
}
