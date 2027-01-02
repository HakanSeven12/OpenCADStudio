//! Reading a `.cuix`: a zip with a customization file cut into parts, one
//! per root (`Header.cui`, `MenuGroup.cui`, `RibbonRoot.cui`, …). The parts
//! are put together as the one `CustSection` a `.cui` holds and read as
//! such. Only read: OCS keeps its copy as a `.cui`.
//!
//! The file comes from elsewhere, so nothing in it is written to disk, only
//! the parts named below are unpacked, and never more than a `.cui` may
//! hold.

use std::io::Read as _;

use super::xml::{self, CuiError};
use super::{store, CuiFile};

/// The part with the `CustSection` and its `Header`.
const HEADER: &str = "Header.cui";
/// The part with the group's name and its commands.
const MENU_GROUP: &str = "MenuGroup.cui";
/// The part that goes in the `Header`.
const WORKSPACES: &str = "WorkspaceRoot.cui";
/// The part with the LISP files, in the `Header` too.
const LISP_FILES: &str = "LSPFiles.cui";
/// How the other parts, which go in the `MenuRoot`, end.
const ROOT: &str = "Root.cui";

/// Whether `bytes` are a `.cuix` (a zip) rather than a `.cui`.
pub fn is_cuix(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
}

/// Read a `.cuix`.
pub fn read(bytes: &[u8]) -> Result<CuiFile, CuiError> {
    read_within(bytes, store::MAX_PARTIAL_BYTES)
}

/// [`read`], unpacking at most `limit` bytes.
fn read_within(bytes: &[u8], limit: usize) -> Result<CuiFile, CuiError> {
    let parts = unpack(bytes, limit)?;
    let joined = join(&parts)?;
    xml::read(&joined.text).map_err(|err| joined.at_part(err))
}

fn error(part: &str, message: impl Into<String>) -> CuiError {
    CuiError {
        part: part.to_string(),
        line: 0,
        message: message.into(),
    }
}

/// A part: its name and its text.
struct Part {
    name: String,
    text: String,
}

/// The parts of the zip `bytes`, in its order.
fn unpack(bytes: &[u8], limit: usize) -> Result<Vec<Part>, CuiError> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| error("", e.to_string()))?;
    let mut left = limit;
    let mut parts: Vec<Part> = Vec::new();
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|e| error("", e.to_string()))?;
        let name = entry
            .name()
            .map_err(|e| error("", e.to_string()))?
            .trim_start_matches('/')
            .to_string();
        let known =
            [HEADER, MENU_GROUP, LISP_FILES].contains(&name.as_str()) || name.ends_with(ROOT);
        if !known || parts.iter().any(|p| p.name == name) {
            continue;
        }
        // Counted as it unpacks: the size the zip states may be wrong.
        let mut data = Vec::new();
        entry
            .take(left as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|e| error(&name, e.to_string()))?;
        if data.len() > left {
            return Err(error("", store::too_large()));
        }
        left -= data.len();
        let text = String::from_utf8(data).map_err(|e| error(&name, e.to_string()))?;
        let text = text.trim_start_matches('\u{feff}').to_string();
        parts.push(Part { name, text });
    }
    Ok(parts)
}

/// The parts as one text, and where each came from.
#[derive(Default)]
struct Joined {
    text: String,
    /// The line of `text` a piece starts on, its part and its line there,
    /// in order.
    pieces: Vec<(u32, String, u32)>,
    line: u32,
}

impl Joined {
    fn push(&mut self, part: &str, line: u32, text: &str) {
        self.pieces.push((self.line, part.to_string(), line));
        self.text.push_str(text);
        self.text.push('\n');
        self.line += text.matches('\n').count() as u32 + 1;
    }

    /// `err` in the joined text as an error in the part it is in.
    fn at_part(&self, mut err: CuiError) -> CuiError {
        // Lines count from 1, pieces from 0.
        let Some(line) = err.line.checked_sub(1) else {
            return err;
        };
        if let Some((start, part, at)) = self.pieces.iter().rev().find(|(s, ..)| *s <= line) {
            err.line = at + (line - start);
            err.part = part.clone();
        }
        err
    }
}

/// `parts` in the places a `.cui` has them.
fn join(parts: &[Part]) -> Result<Joined, CuiError> {
    let part = |name: &str| parts.iter().find(|p| p.name == name);
    let mut out = Joined::default();
    let wrap = |out: &mut Joined, text: &str| out.push("", 0, text);
    wrap(
        &mut out,
        "<CustSection xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\">",
    );
    // What the header part holds, and the workspaces in a header of their
    // own: a file may have several.
    if let Some(header) = part(HEADER) {
        let doc = parse(header)?;
        for child in doc.root_element().children().filter(|c| c.is_element()) {
            push_node(&mut out, header, &doc, child.range());
        }
    }
    for root in [WORKSPACES, LISP_FILES].into_iter().filter_map(part) {
        wrap(&mut out, "<Header>");
        push_root(&mut out, root)?;
        wrap(&mut out, "</Header>");
    }
    let group = part(MENU_GROUP)
        .ok_or_else(|| error("", format!("not a customization file: no {MENU_GROUP}")))?;
    let doc = parse(group)?;
    let range = doc.root_element().range();
    let raw = &group.text[range.clone()];
    // The other parts go before its end tag.
    let (body, end) = match raw.strip_suffix("/>") {
        Some(start) => (format!("{start}>"), format!("</{}>", tag(&doc))),
        None => {
            let at = raw.rfind("</").unwrap_or(raw.len());
            (raw[..at].to_string(), raw[at..].to_string())
        }
    };
    out.push(MENU_GROUP, line_at(&doc, range.start), &body);
    wrap(&mut out, "<MenuRoot>");
    for root in parts
        .iter()
        .filter(|p| p.name.ends_with(ROOT) && p.name != WORKSPACES)
    {
        push_root(&mut out, root)?;
    }
    wrap(&mut out, "</MenuRoot>");
    wrap(&mut out, &end);
    wrap(&mut out, "</CustSection>");
    Ok(out)
}

/// A part's XML; an error names the part.
fn parse(part: &Part) -> Result<roxmltree::Document<'_>, CuiError> {
    xml::parse(&part.text).map_err(|err| CuiError {
        part: part.name.clone(),
        ..err
    })
}

fn tag<'a>(doc: &'a roxmltree::Document<'_>) -> &'a str {
    doc.root_element().tag_name().name()
}

fn line_at(doc: &roxmltree::Document<'_>, pos: usize) -> u32 {
    doc.text_pos_at(pos).row
}

/// Add a whole part: its root element, without the lines above it.
fn push_root(out: &mut Joined, part: &Part) -> Result<(), CuiError> {
    let doc = parse(part)?;
    push_node(out, part, &doc, doc.root_element().range());
    Ok(())
}

fn push_node(
    out: &mut Joined,
    part: &Part,
    doc: &roxmltree::Document<'_>,
    range: std::ops::Range<usize>,
) {
    let line = line_at(doc, range.start);
    out.push(&part.name, line, &part.text[range]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    const GROUP: &str = "<?xml version=\"1.0\"?>\n<!-- a note -->\n<MenuGroup Name=\"ACME\">\n\
         <MacroGroup Name=\"Draw\"><MenuMacro UID=\"acLine\"><Macro><Name>Line</Name>\
         <Command>^c^c_line</Command></Macro></MenuMacro></MacroGroup>\n</MenuGroup>";
    const HEAD: &str = "<?xml version=\"1.0\"?><CustSection><FileVersion MajorVersion=\"0\"/>\
         <Header><CommonConfiguration/></Header></CustSection>";
    const SPACES: &str = "<WorkspaceRoot><Workspace UID=\"ws\"><Name>Mine</Name></Workspace>\
         </WorkspaceRoot>";
    const BARS: &str = "<ToolbarRoot><Toolbar UID=\"tb\"><Alias>TB</Alias><Name>Bar</Name>\
         <ToolbarButton><MenuItem><MacroRef MenuMacroID=\"acLine\"/></MenuItem></ToolbarButton>\
         </Toolbar></ToolbarRoot>";

    fn cuix(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, text) in parts {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .expect("a part");
            zip.write_all(text.as_bytes()).expect("its text");
        }
        zip.finish().expect("the zip").into_inner()
    }

    /// The parts read as the `.cui` that holds the same.
    #[test]
    fn the_parts_read_as_one_file() {
        let bom = format!("\u{feff}{SPACES}");
        let bytes = cuix(&[
            ("ToolbarRoot.cui", BARS),
            ("[Content_Types].xml", "not read"),
            (HEADER, HEAD),
            (WORKSPACES, &bom),
            (MENU_GROUP, GROUP),
        ]);
        assert!(is_cuix(&bytes) && !is_cuix(HEAD.as_bytes()));
        let group = &GROUP[GROUP.find("<MenuGroup").unwrap()..];
        let whole = format!(
            "<CustSection><Header><CommonConfiguration/>{SPACES}</Header>{}</CustSection>",
            group.replace(
                "</MenuGroup>",
                &format!("<MenuRoot>{BARS}</MenuRoot></MenuGroup>")
            )
        );
        let file = read(&bytes).expect("reads");
        assert_eq!(file, xml::read(&whole).expect("the same as a .cui"));
        assert_eq!((file.commands.len(), file.toolbars.len()), (1, 1));
        assert_eq!(file.workspaces[0].name, "Mine");
    }

    /// The list of LISP files is a part of its own.
    #[test]
    fn the_lisp_files_are_read() {
        let list = "<LSPFiles><LSPFile>C:\\Lisp\\one.lsp</LSPFile>\
             <LSPFile OcsLoad=\"0\">two.lsp</LSPFile></LSPFiles>";
        let bytes = cuix(&[(HEADER, HEAD), (MENU_GROUP, GROUP), (LISP_FILES, list)]);
        let file = read(&bytes).expect("reads");
        let files: Vec<_> = file
            .lisp_files
            .iter()
            .map(|f| (f.path.as_str(), f.load))
            .collect();
        assert_eq!(files, [("C:\\Lisp\\one.lsp", true), ("two.lsp", false)]);
        // And kept in the `.cui` OCS writes of it.
        let again = xml::read(&xml::write(&file)).expect("reads again");
        assert_eq!(again.lisp_files, file.lisp_files);
    }

    /// A zip that unpacks past the limit, or is no customization file, is
    /// refused.
    #[test]
    fn what_is_too_large_or_something_else_is_refused() {
        let bytes = cuix(&[(HEADER, HEAD), (MENU_GROUP, GROUP)]);
        let whole = HEAD.len() + GROUP.len();
        assert!(read_within(&bytes, whole).is_ok());
        let err = read_within(&bytes, whole - 1).expect_err("too large");
        assert_eq!(err.message, store::too_large());

        let err = read(&cuix(&[("photo.txt", "hello")])).expect_err("no parts");
        assert!(err.to_string().contains(MENU_GROUP), "{err}");
        assert!(read(b"PK\x03\x04 cut off").is_err());
    }

    /// An error names the part and the line in it.
    #[test]
    fn an_error_names_its_part() {
        let broken = "<ToolbarRoot>\n<Toolbar>\n</ToolbarRoot>";
        let err = read(&cuix(&[(MENU_GROUP, GROUP), ("ToolbarRoot.cui", broken)]))
            .expect_err("unbalanced");
        assert_eq!(err.part, "ToolbarRoot.cui");

        let no_id =
            "<!-- a note -->\n<ToolbarRoot>\n<Toolbar><Name>x</Name></Toolbar>\n</ToolbarRoot>";
        let err = read(&cuix(&[(MENU_GROUP, GROUP), ("ToolbarRoot.cui", no_id)]))
            .expect_err("a toolbar needs an id");
        assert_eq!((err.part.as_str(), err.line), ("ToolbarRoot.cui", 3));
        assert!(err.to_string().starts_with("ToolbarRoot.cui, line 3: "));
    }
}
