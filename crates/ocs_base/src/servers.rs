//! Which servers the app may contact for the files that a drawing names.
//!
//! A drawing can name a network path (`\\server\share\a.png`) or a web address.
//! Opening such a path tells the server that the drawing is open, and on
//! Windows it sends the user's sign-in to a file server (#4852). So each
//! place that opens a path from a drawing asks [`allowed`] first. The app asks
//! the user once the drawing is open.
//!
//! An answer is for a server, not for a drawing: decoded images, underlays and
//! scans are shared by all open drawings.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};

#[derive(Default)]
struct Servers {
    /// Allowed until the app closes.
    session: BTreeSet<String>,
    /// Allowed in the settings.
    saved: BTreeSet<String>,
}

fn servers() -> MutexGuard<'static, Servers> {
    static SERVERS: OnceLock<Mutex<Servers>> = OnceLock::new();
    SERVERS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

/// Whether the app may open `raw`, a path or web address from a drawing. A
/// local path always may.
pub fn allowed(raw: &str) -> bool {
    server_of(raw).is_none_or(|server| {
        let servers = servers();
        servers.session.contains(&server) || servers.saved.contains(&server)
    })
}

/// Allows servers until the app closes.
pub fn allow(list: impl IntoIterator<Item = String>) {
    servers().session.extend(list);
}

/// Allows the server of a file that the user chose: opening it is the user's
/// own act.
pub fn allow_chosen(path: &Path) {
    allow(server_of(&path.to_string_lossy()));
}

/// The servers that the settings allow.
pub fn set_saved(list: impl IntoIterator<Item = String>) {
    servers().saved = list
        .into_iter()
        .map(|server| server.trim().to_lowercase())
        .filter(|server| !server.is_empty())
        .collect();
}

/// The server that opening `raw` contacts: `\\name` for a network path, the
/// host name for a web address. `None` for a local path.
pub fn server_of(raw: &str) -> Option<String> {
    web_server(raw).or_else(|| network_paths().then(|| network_server(raw)).flatten())
}

/// Only Windows opens network paths by their name.
fn network_paths() -> bool {
    cfg!(windows)
}

fn web_server(raw: &str) -> Option<String> {
    let (scheme, rest) = raw.trim().split_once(':')?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let rest = rest.trim_start_matches(['/', '\\']);
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or(rest);
    // A name and password can stand before the host: `http://user@host/`.
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(v6),
        None => host.split(':').next().unwrap_or(host),
    };
    Some(name.to_lowercase())
}

/// The server of a Windows network path. Windows takes both slashes, and it
/// has longer forms for the same path: `\\?\UNC\server\share`.
fn network_server(raw: &str) -> Option<String> {
    let path = raw.trim().replace('/', "\\");
    let device = ["\\\\?\\", "\\\\.\\", "\\??\\"]
        .iter()
        .find_map(|prefix| path.strip_prefix(prefix));
    let name = |text: &str| text.split('\\').next().unwrap_or(text).to_lowercase();
    let Some(rest) = device else {
        let rest = path.strip_prefix("\\\\")?.trim_start_matches('\\');
        return Some(format!("\\\\{}", name(rest)));
    };
    let first = name(rest);
    let mut letters = first.chars();
    let drive = letters.next().is_some_and(|c| c.is_ascii_alphabetic()) && letters.as_str() == ":";
    // `\\.\C:\..\UNC\server` starts at a drive and still leads to a server.
    let climbs = rest.split('\\').any(|part| part.trim_end() == "..");
    if (drive || first.starts_with("volume{")) && !climbs {
        return None;
    }
    if first == "unc" {
        let rest = rest[first.len()..].trim_start_matches('\\');
        return Some(format!("\\\\{}", name(rest)));
    }
    // Any other device name can also lead to the network, so it is asked
    // about under its own name.
    Some(format!("\\\\?\\{first}"))
}
