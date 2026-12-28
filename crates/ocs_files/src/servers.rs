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
    /// The settings allow every server.
    all: bool,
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
    server_of(raw).is_none_or(|server| allowed_server(&server))
}

/// Whether the user allowed `server`, in the form that [`server_of`] gives.
pub fn allowed_server(server: &str) -> bool {
    let servers = servers();
    servers.all || servers.session.contains(server) || servers.saved.contains(server)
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

/// The servers that the settings allow; `all` allows every one.
pub fn set_saved(list: impl IntoIterator<Item = String>, all: bool) {
    let mut servers = servers();
    servers.all = all;
    servers.saved = list
        .into_iter()
        .map(|server| server.trim().to_lowercase())
        .filter(|server| !server.is_empty())
        .collect();
}

/// Takes back an [`allow`].
pub fn forget(server: &str) {
    servers().session.remove(server);
}

/// The server that a user means by `text`, in the form that the list holds: a
/// network path or a web address, with or without the part after the server.
pub fn entry(text: &str) -> Option<String> {
    let server = web_server(text).or_else(|| network_server(text))?;
    let name = server.trim_start_matches('\\');
    (!name.is_empty() && !name.starts_with(['?', '.'])).then_some(server)
}

/// The server that opening `raw` contacts: `\\name` for a network path, the
/// host name for a web address. `None` for a local path.
pub fn server_of(raw: &str) -> Option<String> {
    web_server(raw).or_else(|| network_paths().then(|| network_server(raw)).flatten())
}

/// Only Windows opens network paths by their name.
#[cfg(not(feature = "test-isolation"))]
fn network_paths() -> bool {
    cfg!(windows)
}

#[cfg(feature = "test-isolation")]
fn network_paths() -> bool {
    cfg!(windows) || for_tests::ON.load(std::sync::atomic::Ordering::Relaxed)
}

/// A network path to a real local file, for tests.
#[cfg(feature = "test-isolation")]
pub mod for_tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    pub(super) static ON: AtomicBool = AtomicBool::new(false);

    /// The network form of a folder. Its server is not allowed at first, and
    /// one test at a time has it.
    pub struct Share {
        root: String,
        _only_one: MutexGuard<'static, ()>,
    }

    impl Share {
        /// On Windows, `\\127.0.0.1\C$` is the machine's own drive C (the name
        /// `localhost` would become a local path in a file address). `None`
        /// when the machine does not share it. Elsewhere `//tmp` is the
        /// local folder `/tmp`.
        pub fn of(folder: &Path) -> Option<Self> {
            static ONE: Mutex<()> = Mutex::new(());
            let only_one = ONE.lock().unwrap_or_else(|error| error.into_inner());
            let folder = folder.to_string_lossy();
            let root = match folder.split_once(':') {
                Some((drive, rest)) if cfg!(windows) => format!(r"\\127.0.0.1\{drive}${rest}"),
                _ => format!("/{folder}"),
            };
            if !Path::new(&root).is_dir() {
                // CI hides what a passing test prints, so there a skipped test
                // would look like a passed one.
                assert!(
                    std::env::var_os("GITHUB_ACTIONS").is_none(),
                    "{root} cannot be opened: the network path tests did not run"
                );
                eprintln!("{root} cannot be opened: this test needs it");
                return None;
            }
            ON.store(true, Ordering::Relaxed);
            let share = Self {
                root,
                _only_one: only_one,
            };
            forget(&share.server());
            Some(share)
        }

        pub fn path(&self, file: &str) -> String {
            let slash = if cfg!(windows) { '\\' } else { '/' };
            format!("{}{slash}{file}", self.root)
        }

        pub fn server(&self) -> String {
            network_server(&self.root).expect("a network path")
        }

        pub fn allow(&self) {
            allow([self.server()]);
        }
    }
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
    // Every form starts with a slash. A local path leaves here without a
    // copy: a text asks about its font file at each letter.
    let raw = raw.trim();
    if !raw.starts_with(['/', '\\']) {
        return None;
    }
    let path = raw.replace('/', "\\");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_paths_give_their_server_in_every_form() {
        for raw in [
            r"\\Srv\share\a.png",
            "//srv/share/a.png",
            r"\/srv\share\a.png",
            r"/\srv/share/a.png",
            r" \\srv\share\a.png",
            r"\\?\UNC\srv\share\a.png",
            r"\\.\unc\srv\share\a.png",
            "//?/UNC/srv/share/a.png",
            r"\??\UNC\srv\share\a.png",
            r"\\?\UNC\\srv\share\a.png",
        ] {
            assert_eq!(network_server(raw).as_deref(), Some(r"\\srv"), "{raw}");
        }
        assert_eq!(
            network_server(r"\\srv@SSL\dav\a.png").as_deref(),
            Some(r"\\srv@ssl")
        );
        for raw in [
            r"\\.\C:\..\UNC\srv\share\a.png",
            "//?/C:/../UNC/srv/share/a.png",
            r"\\.\Volume{0f1a}\..\UNC\srv\share\a.png",
        ] {
            assert!(network_server(raw).is_some(), "{raw} is not local");
        }
        assert_eq!(
            network_server(r"\\?\GLOBALROOT\Device\Mup\srv\share\a.png").as_deref(),
            Some(r"\\?\globalroot")
        );
    }

    #[test]
    fn local_paths_have_no_server() {
        for raw in [
            "",
            "a.png",
            r".\images\a.png",
            r"..\a.png",
            r"C:\drawings\a.png",
            "Z:/mapped/a.png",
            r"\folder\a.png",
            "/Users/x/a.png",
            r"\\?\C:\drawings\a.png",
            r"\\.\c:\drawings\a.png",
            r"\\?\Volume{0f1a}\a.png",
        ] {
            assert_eq!(network_server(raw), None, "{raw}");
            assert_eq!(web_server(raw), None, "{raw}");
        }
    }

    #[test]
    fn web_addresses_give_their_host() {
        for raw in [
            "http://example.com/a.png",
            "HTTPS://Example.com:8443/a.png?x=1",
            "https://good.org@example.com/a.png",
            "https://good.org:pw@example.com",
            r"https:\\example.com\a.png",
            " http://example.com#good.org",
        ] {
            assert_eq!(web_server(raw).as_deref(), Some("example.com"), "{raw}");
        }
        assert_eq!(web_server("http://[::1]:80/a").as_deref(), Some("::1"));
        assert_eq!(web_server("file://example.com/a.png"), None);
    }

    #[test]
    fn a_server_is_refused_until_the_user_or_the_settings_allow_it() {
        let url = "http://refused-until-allowed.test/a.png";
        let host = "refused-until-allowed.test".to_string();
        assert!(!allowed(url));
        allow([host]);
        assert!(allowed(url));
        assert!(allowed("a.png"), "a local path needs no answer");

        // The settings, in the same test: "all servers" holds for the whole
        // process, so beside this one the first check above would fail.
        let url = "https://saved.test/a.png";
        set_saved([" Saved.test ".to_string(), String::new()], false);
        assert!(allowed(url));
        set_saved([], false);
        assert!(!allowed(url));
        set_saved([], true);
        assert!(allowed("https://any.test/a.png"), "all servers");
        set_saved([], false);
        assert!(!allowed("https://any.test/a.png"));
    }

    #[test]
    fn a_typed_server_takes_the_form_of_the_list() {
        for (typed, entry_of) in [
            (r"\\Files", Some(r"\\files")),
            ("//files/plans/a.dwg", Some(r"\\files")),
            ("https://Example.com/plans", Some("example.com")),
            ("http://example.com:8080", Some("example.com")),
            ("", None),
            ("files", None),
            (r"C:\plans", None),
            (r"\\", None),
            ("https://", None),
            (r"\\?\GLOBALROOT\x", None),
        ] {
            assert_eq!(entry(typed).as_deref(), entry_of, "{typed}");
        }
    }

    #[test]
    fn network_paths_are_only_asked_about_on_windows() {
        // Elsewhere `\\server\share` is a file name and contacts nothing.
        assert_eq!(server_of(r"\\srv\share\a.png").is_some(), cfg!(windows));
    }
}
