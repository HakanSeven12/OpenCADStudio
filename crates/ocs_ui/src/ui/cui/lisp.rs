//! The LISP files of a customization file: its list of files, and the
//! `.mnl` with the same name beside a partial file. OCS only reads them, to
//! show which commands they define; the LISP plugin runs them. Which ones it
//! may run is kept apart from the customization files, whose makers could
//! allow them otherwise: [`Trust`]. What it is to load in every drawing is
//! in a file of its own ([`load_list`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::merge::{print_of, Cui};

/// A LISP file of a customization file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LispFile {
    /// As the file names it: a whole path, or a name to look for.
    pub path: String,
    /// Off: it stays in the list, and does not load.
    pub load: bool,
}

impl LispFile {
    pub fn new(path: impl Into<String>) -> LispFile {
        LispFile {
            path: path.into(),
            load: true,
        }
    }

    pub fn is(&self, path: &str) -> bool {
        self.path.eq_ignore_ascii_case(path)
    }
}

/// The file name of `path`, written with either kind of separator.
pub fn name_of(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Where a LISP file is named.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Listed {
    /// In a customization file's list.
    File(String),
    /// The `.mnl` that goes with the customization file at this path.
    Mnl(String),
}

/// A LISP file that goes with a customization file: the user's (`None`) or
/// the partial file of that group.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Source {
    pub group: Option<String>,
    pub listed: Listed,
}

/// What was read of a [`Source`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Read {
    /// Where it is; `None` when it was not found.
    pub path: Option<String>,
    /// The print of its contents.
    pub print: String,
    /// The commands it defines, upper case, in its order.
    pub commands: Vec<String>,
}

/// The LISP files of `cui` in the order they load: the user's, then per
/// partial file its `.mnl` and its list. Each with whether it is switched
/// on, and the folder to look in.
pub fn sources(cui: &Cui) -> Vec<(Source, bool, Option<PathBuf>)> {
    let mut out = Vec::new();
    let mut add = |group: Option<&str>, listed: Listed, load: bool, folder: Option<&Path>| {
        let group = group.map(str::to_string);
        out.push((
            Source { group, listed },
            load,
            folder.map(Path::to_path_buf),
        ));
    };
    for file in &cui.user().lisp_files {
        add(None, Listed::File(file.path.clone()), file.load, None);
    }
    for partial in cui.partials() {
        let group = Some(partial.group.as_str());
        let origin = cui.origins().get(&partial.group.to_ascii_lowercase());
        let from = origin.and_then(|origin| origin.path.as_deref());
        let folder = from.and_then(|from| Path::new(from).parent());
        if let Some(from) = from {
            add(group, Listed::Mnl(from.to_string()), true, folder);
        }
        for file in &partial.lisp_files {
            add(group, Listed::File(file.path.clone()), file.load, folder);
        }
    }
    out
}

/// Read a LISP file: where it is, its print and its commands.
pub fn read(listed: &Listed, folder: Option<&Path>) -> Read {
    let found = match listed {
        Listed::File(path) => find(path, folder),
        Listed::Mnl(cui) => mnl_beside(cui),
    };
    let Some((path, bytes)) = found.and_then(|p| std::fs::read(&p).ok().map(|b| (p, b))) else {
        return Read::default();
    };
    Read {
        path: Some(path.display().to_string()),
        print: print_of(&bytes),
        commands: commands_in(&String::from_utf8_lossy(&bytes)),
    }
}

/// Where the LISP file a customization file in `folder` names `path` is: at
/// that path; else, a relative one, from `folder`; else a file of that name
/// in `folder`, or where the LISP plugin looks.
pub fn find(path: &str, folder: Option<&Path>) -> Option<PathBuf> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    // A name from a customization file may be a network path: no server is
    // contacted for it unasked.
    let there = |at: &Path| {
        (ocs_base::servers::allowed(&at.to_string_lossy()) && at.is_file())
            .then(|| at.to_path_buf())
    };
    let whole = Path::new(path);
    if whole.is_absolute() {
        if let Some(found) = there(whole) {
            return Some(found);
        }
    } else if !ocs_base::servers::allowed(path) {
        return None;
    } else if let Some(found) = folder.and_then(|folder| there(&folder.join(path))) {
        return Some(found);
    }
    let name = name_of(path);
    #[cfg(not(target_arch = "wasm32"))]
    let config = crate::config::config_dir();
    // The browser has no folders.
    #[cfg(target_arch = "wasm32")]
    let config: Option<PathBuf> = None;
    let own = |name: &str| config.as_ref().map(|dir| dir.join(name));
    [
        folder.map(Path::to_path_buf),
        own("Support"),
        own("scripts"),
    ]
    .into_iter()
    .flatten()
    .find_map(|dir| there(&dir.join(name)))
}

/// A LISP file that goes along with a customization file saved elsewhere.
#[derive(Clone, Debug)]
pub struct Copied {
    pub source: Source,
    /// Where it was found, and where its copy goes.
    pub from: String,
    pub to: PathBuf,
    /// The print of the copy; an error when there is none.
    pub print: Result<String, String>,
}

/// Copy the file at `from` to `to` and give its print. A file there with
/// other contents stays.
pub fn copy(from: &str, to: &Path) -> Result<String, String> {
    use std::io::ErrorKind;
    let bytes = std::fs::read(from).map_err(|e| e.to_string())?;
    match std::fs::read(to) {
        Ok(there) if there == bytes => {}
        Ok(_) => return Err(std::io::Error::from(ErrorKind::AlreadyExists).to_string()),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            std::fs::write(to, &bytes).map_err(|e| e.to_string())?;
        }
        Err(e) => return Err(e.to_string()),
    }
    Ok(print_of(&bytes))
}

/// The LISP files of `file` saved in another folder without those at
/// `left`: each is listed by where it is, since its name alone is not found
/// from there, or finds another file.
pub fn list_by_path(file: &mut super::CuiFile, left: &[(Source, String)]) {
    for (source, at) in left.iter().rev() {
        match &source.listed {
            Listed::File(name) => {
                if let Some(one) = file.lisp_files.iter_mut().find(|one| one.is(name)) {
                    one.path.clone_from(at);
                }
            }
            // It goes by the name of the customization file, and loads
            // before its list.
            Listed::Mnl(_) => {
                if !file.lisp_files.iter().any(|one| one.is(at)) {
                    file.lisp_files.insert(0, LispFile::new(at.clone()));
                }
            }
        }
    }
}

/// The `.mnl` with the name of the customization file `cui` in its folder,
/// whatever its case.
fn mnl_beside(cui: &str) -> Option<PathBuf> {
    if !ocs_base::servers::allowed(cui) {
        return None;
    }
    let cui = Path::new(cui);
    let stem = cui.file_stem()?.to_string_lossy().into_owned();
    let entries = std::fs::read_dir(cui.parent()?).ok()?;
    entries.flatten().map(|entry| entry.path()).find(|path| {
        let same = |part: Option<&std::ffi::OsStr>, name: &str| {
            part.is_some_and(|p| p.to_string_lossy().eq_ignore_ascii_case(name))
        };
        same(path.extension(), "mnl") && same(path.file_stem(), &stem) && path.is_file()
    })
}

/// A piece of LISP text, as far as looking for commands needs it.
#[derive(Debug, PartialEq)]
enum Token {
    Open,
    Close,
    Text(String),
    Word(String),
}

/// `text` in pieces, without its comments.
fn tokens(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ';' if chars.peek() == Some(&'|') => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '|' && c == ';' {
                        break;
                    }
                    last = c;
                }
            }
            ';' => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '"' => {
                let mut string = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => string.extend(chars.next()),
                        c => string.push(c),
                    }
                }
                out.push(Token::Text(string));
            }
            '(' => out.push(Token::Open),
            ')' => out.push(Token::Close),
            '\'' => {}
            c if c.is_whitespace() => {}
            c => {
                let mut word = c.to_string();
                while let Some(&c) = chars.peek() {
                    if c.is_whitespace() || "()'\";".contains(c) {
                        break;
                    }
                    word.push(c);
                    chars.next();
                }
                out.push(Token::Word(word));
            }
        }
    }
    out
}

/// The commands LISP `text` defines, upper case, each once: its
/// `(defun c:NAME`, and those it names in `(autoload "file" '("NAME"))`.
pub fn commands_in(text: &str) -> Vec<String> {
    let tokens = tokens(text);
    let mut out: Vec<String> = Vec::new();
    let mut add = |name: &str| {
        let name = name.trim().to_uppercase();
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    };
    for (at, pair) in tokens.windows(2).enumerate() {
        let [Token::Open, Token::Word(word)] = pair else {
            continue;
        };
        if word.eq_ignore_ascii_case("defun") || word.eq_ignore_ascii_case("defun-q") {
            if let Some(Token::Word(name)) = tokens.get(at + 2) {
                if let Some((start, name)) = name.split_once(':') {
                    if start.eq_ignore_ascii_case("c") {
                        add(name);
                    }
                }
            }
        } else if word.eq_ignore_ascii_case("autoload") {
            let mut depth = 1;
            // The file comes first, as a text or worked out; the names second.
            let mut argument = 0;
            for token in &tokens[at + 2..] {
                if depth == 1 && *token != Token::Close {
                    argument += 1;
                }
                match token {
                    Token::Open => depth += 1,
                    Token::Close => depth -= 1,
                    Token::Text(name) if argument == 2 => {
                        let bare = name.get(..2).filter(|s| s.eq_ignore_ascii_case("c:"));
                        add(bare.map_or(name.as_str(), |_| &name[2..]));
                    }
                    Token::Text(_) | Token::Word(_) => {}
                }
                if depth == 0 {
                    break;
                }
            }
        }
    }
    out
}

/// The LISP files that may run, by path: one the user added always
/// (`None`), another while its contents have the print they allowed.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Trust(BTreeMap<String, Option<String>>);

impl Trust {
    /// The file at `path` is the user's own choice.
    pub fn always(&mut self, path: &str) {
        self.0.insert(path.to_string(), None);
    }

    /// The user allows what is in the file at `path` now.
    pub fn allow(&mut self, path: &str, print: &str) {
        if self.0.get(path) != Some(&None) {
            self.0.insert(path.to_string(), Some(print.to_string()));
        }
    }

    pub fn allows(&self, path: &str, print: &str) -> bool {
        match self.0.get(path) {
            Some(None) => true,
            Some(Some(allowed)) => allowed == print,
            None => false,
        }
    }

    /// The file at `path` may not run any more; whether it might.
    pub fn forget(&mut self, path: &str) -> bool {
        self.0.remove(path).is_some()
    }

    /// Whether the user allowed it before: not allowed now, it changed.
    pub fn knows(&self, path: &str) -> bool {
        self.0.contains_key(path)
    }

    fn print(&self, path: &str) -> Option<&str> {
        self.0.get(path)?.as_deref()
    }
}

/// What the LISP plugin reads: the files to load in every drawing.
#[derive(serde::Serialize)]
struct LoadList<'a> {
    version: u32,
    files: Vec<LoadFile<'a>>,
}

#[derive(serde::Serialize)]
struct LoadFile<'a> {
    path: &'a str,
    /// The contents it may have; without it, any.
    print: Option<&'a str>,
    /// The customization file it goes with; none for the user's.
    group: Option<&'a str>,
}

/// The files of `cui` that load, each once, as the plugin reads them:
/// switched on, found and allowed. `None` when there are none.
pub fn load_list(cui: &Cui, read: &BTreeMap<Source, Read>, trust: &Trust) -> Option<String> {
    let sources = sources(cui);
    let mut files: Vec<LoadFile> = Vec::new();
    for (source, load, _) in &sources {
        let Some(read) = read.get(source).filter(|_| *load) else {
            continue;
        };
        let Some(path) = read.path.as_deref() else {
            continue;
        };
        if trust.allows(path, &read.print) && !files.iter().any(|f| f.path == path) {
            files.push(LoadFile {
                path,
                print: trust.print(path),
                group: source.group.as_deref(),
            });
        }
    }
    if files.is_empty() {
        return None;
    }
    serde_json::to_string_pretty(&LoadList { version: 1, files }).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::cui::{xml, CuiFile};

    /// Comments and texts define nothing; `autoload` does.
    #[test]
    fn the_commands_of_a_file_are_found() {
        let text = r#"
            ; (defun c:NOT1 () nil)
            ;| (defun c:NOT2 ()
               nil) |;
            (setq s "(defun c:NOT3 ()) \" (defun c:NOT4 ())")
            (DeFun C:wall (/ a) (princ))
            (defun
              c:Door() (princ))
            (defun helper () nil)
            (defun c:WALL () nil)
            (autoload "tools\\roof" '("roof" "C:gutter"))
            (autoload file '("ridge"))
            (autoload (strcat dir "eaves.lsp") (list "eaves"))
            (defun c:last () nil)"#;
        assert_eq!(
            commands_in(text),
            ["WALL", "DOOR", "ROOF", "GUTTER", "RIDGE", "EAVES", "LAST"]
        );
    }

    /// A file runs with the contents that were allowed, one the user added
    /// whatever is in it.
    #[test]
    fn a_changed_file_is_not_allowed() {
        let mut trust = Trust::default();
        assert!(!trust.allows("/a.lsp", "1") && !trust.knows("/a.lsp"));
        trust.allow("/a.lsp", "1");
        assert!(trust.allows("/a.lsp", "1") && !trust.allows("/a.lsp", "2"));
        assert!(trust.knows("/a.lsp"));
        trust.always("/own.lsp");
        trust.allow("/own.lsp", "1");
        assert!(trust.allows("/own.lsp", "2"));
        let text = serde_json::to_string(&trust).expect("written");
        assert_eq!(serde_json::from_str::<Trust>(&text).expect("read"), trust);

        // Only what is on and allowed is for the plugin to load.
        let mut off = LispFile::new("/off.lsp");
        off.load = false;
        let user = CuiFile {
            lisp_files: vec![LispFile::new("/own.lsp"), LispFile::new("/a.lsp"), off],
            ..CuiFile::default()
        };
        let cui = Cui::new(CuiFile::default(), Vec::new(), user);
        trust.always("/off.lsp");
        let read = sources(&cui)
            .into_iter()
            .map(|(source, ..)| {
                let Listed::File(path) = &source.listed else {
                    unreachable!("the user's file has no .mnl")
                };
                let read = Read {
                    path: Some(path.clone()),
                    print: "2".into(),
                    commands: Vec::new(),
                };
                (source, read)
            })
            .collect();
        let list = load_list(&cui, &read, &trust).expect("a list");
        assert!(list.contains("/own.lsp"));
        assert!(!list.contains("/a.lsp") && !list.contains("/off.lsp"));
    }

    /// The list stays through a save, a file switched off too.
    #[test]
    fn the_list_is_written_and_read() {
        let mut off = LispFile::new("C:\\Tools & more\\b.lsp");
        off.load = false;
        let file = CuiFile {
            group: "G".into(),
            lisp_files: vec![LispFile::new("a.lsp"), off],
            ..CuiFile::default()
        };
        let text = xml::write(&file);
        let back = xml::read(&text).expect("reads");
        assert_eq!(back.lisp_files, file.lisp_files);
        assert!(back.extra.is_empty());
        assert!(crate::ui::cui::store::holds_changes(&CuiFile {
            group: String::new(),
            ..back
        }));
    }

    /// A file moved with its customization file is found beside it.
    #[test]
    fn a_file_is_found_beside_its_customization_file() {
        let folder = std::env::temp_dir().join(format!("ocs-lisp-find-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("made");
        std::fs::write(folder.join("ART.lsp"), "(defun c:ART () nil)").expect("written");
        std::fs::write(folder.join("Tools.MNL"), "").expect("written");
        let beside = Some(folder.join("ART.lsp"));
        for path in ["C:\\Office\\lisp\\ART.lsp", "/gone/ART.lsp", "ART.lsp"] {
            assert_eq!(find(path, Some(&folder)), beside, "{path}");
        }
        assert_eq!(find("none.lsp", Some(&folder)), None);
        let cui = folder.join("tools.cui").display().to_string();
        assert_eq!(mnl_beside(&cui), Some(folder.join("Tools.MNL")));
        let _ = std::fs::remove_dir_all(folder);
    }
}
