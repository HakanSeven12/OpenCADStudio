//! What `Session` answers and changes that moved from the scene's
//! `reveal.rs`: it reads and writes only the session.

use crate::*;


impl Session {
    /// True when `handle` is a revealed member. Tests the empty set first, so
    /// the checks that call it cost nothing while nothing is revealed.
    pub fn is_revealed(&self, handle: Handle) -> bool {
        let revealed = &self.visibility.revealed;
        !revealed.is_empty() && revealed.contains(&handle)
    }
}
