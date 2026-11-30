//! What `Session` answers and changes that moved from the scene's
//! `entity.rs`: it reads and writes only the session.

use crate::*;


impl Session {
    pub fn ensure_app_id(&mut self, name: &str) {
        if name.trim().is_empty() || self.document.app_ids.contains(name) {
            return;
        }
        let mut app_id = document::tables::AppId::new(name);
        app_id.handle = self.document.allocate_handle();
        let _ = self.document.app_ids.add(app_id);
    }
}
