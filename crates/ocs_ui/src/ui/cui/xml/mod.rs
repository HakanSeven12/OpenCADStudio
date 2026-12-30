//! Reading and writing a `.cui` file, in the layout the established DWG
//! programs share (`CustSection`), so their partial files load as they are.
//!
//! ```xml
//! <CustSection xml:lang="en-US">
//!   <FileVersion MajorVersion="0" MinorVersion="6" IncrementalVersion="0" UserVersion="0"/>
//!   <Header>
//!     <WorkspaceRoot>
//!       <WorkspaceConfigRoot>…the workspaces' names…</WorkspaceConfigRoot>
//!       <Workspace UID="wsClassic" MenuBar="on" ToolButtonSize="small" OcsQatPosition="title-bar">
//!         <Name>Classic</Name>
//!         <WSPopRoot><WSPop Display="1" pUID="mnFile"/></WSPopRoot>
//!         <WSToolbarRoot><WSToolbar Display="1" pUID="tbDraw" ToolbarOrient="left" dockrow="0" dockcolumn="0"/></WSToolbarRoot>
//!         <WSRibbonRoot><WSRibbonTabSourceReference TabId="rtMyTools"/></WSRibbonRoot>
//!         <WSESWRoot><WSESW Display="no" ClassName="RIBBON"/></WSESWRoot>
//!       </Workspace>
//!     </WorkspaceRoot>
//!   </Header>
//!   <MenuGroup Name="OCS">
//!     <MacroGroup Name="Draw">
//!       <MenuMacro UID="line">
//!         <Macro><Name>Line</Name><Command>LINE</Command><HelpString>…</HelpString>
//!           <Image ID="draw/line"/><CLICommand>LINE</CLICommand></Macro>
//!       </MenuMacro>
//!     </MacroGroup>
//!     <MenuRoot>
//!       <AcceleratorRoot>…the shortcut keys menus show…</AcceleratorRoot>
//!       <PopMenuRoot>
//!         <PopMenu UID="mnFile"><Alias>POP1</Alias><Name>&amp;File</Name>
//!           <PopMenuItem><NameRef>&amp;New</NameRef><MenuItem><MacroRef MenuMacroID="qnew"/></MenuItem></PopMenuItem>
//!           <PopMenuItem IsSeparator="true"/>
//!           <PopMenuRef pUID="mnFileRecent"/>
//!         </PopMenu>
//!         <PopMenu UID="cmEdit"><Alias>CMEDIT</Alias><Name>Edit</Name>…</PopMenu>
//!       </PopMenuRoot>
//!       <ToolbarRoot>
//!         <Toolbar ToolbarOrient="left" ToolbarVisible="show" rows="1" UID="tbDraw" xval="0" yval="0">
//!           <Alias>TB_Draw</Alias><Name>Draw</Name>
//!           <ToolbarButton><MenuItem><MacroRef MenuMacroID="line"/></MenuItem></ToolbarButton>
//!           <ToolbarFlyout UseOwnIcon="false" pTargetAlias="TB_FlyCircle"><FlyoutName>Circle</FlyoutName></ToolbarFlyout>
//!           <ToolbarButton IsSeparator="true"/>
//!           <ToolbarControl Control="LayerControl"/>
//!         </Toolbar>
//!       </ToolbarRoot>
//!       <RibbonRoot>
//!         <RibbonPanelSourceCollection>…see `ribbon.rs`…</RibbonPanelSourceCollection>
//!         <RibbonTabSourceCollection>…</RibbonTabSourceCollection>
//!         <QuickAccessToolbarRoot><QuickAccessToolbar UID="QAT">…toolbar items…</QuickAccessToolbar></QuickAccessToolbarRoot>
//!       </RibbonRoot>
//!     </MenuRoot>
//!   </MenuGroup>
//! </CustSection>
//! ```
//!
//! Places (buttons, menu items) carry no id in the file: each gets one when
//! read, from where it is and the command it runs. What OCS does not use
//! (the Quad, double-click actions, docked panels, a control it lacks) is
//! kept as its source text and written back where it was.

mod class_props;
mod names;
mod props;
mod read;
mod write;

pub use names::{
    button_line, cli_command, has_command, has_other_name, is_macro, is_point_modifier,
    is_shortcut_menu_alias, macro_as_line, macro_command, macro_rows, plain_line, runs_as_macro,
    shown_line, without_cancels, without_diesel, without_key, wrapped_macro, MacroRun,
    OTHER_COMMANDS,
};
pub use write::write;

use std::fmt;
use std::fmt::Write as _;

/// The command group commands without one are filed under.
pub const CUSTOM_GROUP: &str = "Custom";

/// How deeply a customization file may nest; real files nest about a dozen
/// levels (section, group, root, menu, item, macro reference).
const MAX_XML_DEPTH: usize = 64;

/// A file that could not be read, with the line where it went wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuiError {
    /// The file inside a `.cuix` it is in; empty for a `.cui`.
    pub part: String,
    /// 1-based; 0 when the error is not tied to a line.
    pub line: u32,
    pub message: String,
}

impl fmt::Display for CuiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.part.as_str(), self.line) {
            ("", 0) => f.write_str(&self.message),
            ("", line) => write!(f, "line {line}: {}", self.message),
            (part, 0) => write!(f, "{part}: {}", self.message),
            (part, line) => write!(f, "{part}, line {line}: {}", self.message),
        }
    }
}

impl std::error::Error for CuiError {}

type Node<'a, 'input> = roxmltree::Node<'a, 'input>;

/// Read a customization file's text.
pub fn read(text: &str) -> Result<super::CuiFile, CuiError> {
    let text = text.trim_start_matches('\u{feff}');
    let doc = parse(text)?;
    let reader = Reader { doc: &doc, text };
    reader.file(doc.root_element())
}

/// The XML of `text`, refused when it nests too deeply.
pub(super) fn parse(text: &str) -> Result<roxmltree::Document<'_>, CuiError> {
    if !crate::xml_depth::within(text, MAX_XML_DEPTH) {
        return Err(CuiError {
            part: String::new(),
            line: 0,
            message: format!("the file nests deeper than {MAX_XML_DEPTH} levels"),
        });
    }
    roxmltree::Document::parse(text).map_err(|e| CuiError {
        part: String::new(),
        line: e.pos().row,
        message: e.to_string(),
    })
}

struct Reader<'a, 'input> {
    doc: &'a roxmltree::Document<'input>,
    text: &'input str,
}

impl<'a, 'input> Reader<'a, 'input> {
    fn error(&self, node: Node<'a, 'input>, message: impl Into<String>) -> CuiError {
        CuiError {
            part: String::new(),
            line: self.doc.text_pos_at(node.range().start).row,
            message: message.into(),
        }
    }

    /// The element's source text, as it is kept.
    fn raw(&self, node: Node<'a, 'input>) -> String {
        self.text[node.range()].to_string()
    }

    fn required(&self, node: Node<'a, 'input>, name: &str) -> Result<String, CuiError> {
        match node.attribute(name) {
            Some(value) if !value.trim().is_empty() => Ok(value.to_string()),
            _ => Err(self.error(
                node,
                format!("<{}> needs a \"{name}\" attribute", node.tag_name().name()),
            )),
        }
    }

    fn num_attr<T: std::str::FromStr>(
        &self,
        node: Node<'a, 'input>,
        name: &str,
        default: T,
    ) -> Result<T, CuiError> {
        match node.attribute(name) {
            None => Ok(default),
            Some(text) => text
                .trim()
                .parse()
                .map_err(|_| self.error(node, format!("\"{name}\" is not a number: {text}"))),
        }
    }
}

/// The attribute `name` of `node`, or empty.
fn attr<'a>(node: Node<'a, '_>, name: &str) -> &'a str {
    node.attribute(name).unwrap_or_default()
}

/// The text of `node`'s first child element `name`, or empty.
fn child_text(node: Node<'_, '_>, name: &str) -> String {
    node.children()
        .find(|c| c.has_tag_name(name))
        .and_then(|c| c.text())
        .unwrap_or_default()
        .to_string()
}

/// Whether an attribute says yes, as the files write it in several ways.
fn yes(text: &str) -> bool {
    matches!(
        text.trim().to_ascii_lowercase().as_str(),
        "true" | "1" | "yes" | "on" | "show"
    )
}

/// The element name a kept source text starts with.
pub(super) fn tag_of(raw: &str) -> &str {
    let rest = raw.trim_start().trim_start_matches('<');
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(rest.len());
    &rest[..end]
}

fn indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("  ");
    }
}

pub(super) fn open(out: &mut String, depth: usize, tag: &str, attrs: &[(&str, String)], empty: bool) {
    indent(out, depth);
    out.push('<');
    out.push_str(tag);
    for (name, value) in attrs {
        let _ = write!(out, " {name}=\"{}\"", escape(value));
    }
    out.push_str(if empty { "/>\n" } else { ">\n" });
}

pub(super) fn close(out: &mut String, depth: usize, tag: &str) {
    indent(out, depth);
    let _ = writeln!(out, "</{tag}>");
}

/// `<tag>text</tag>` on a line of its own.
fn text_element(out: &mut String, depth: usize, tag: &str, text: &str) {
    indent(out, depth);
    let _ = writeln!(out, "<{tag}>{}</{tag}>", escape(text));
}

/// Kept source text, each on a line of its own.
fn write_kept(out: &mut String, kept: &[String], depth: usize) {
    for raw in kept {
        indent(out, depth);
        out.push_str(raw);
        out.push('\n');
    }
}

/// Text escaped so it reads back exactly: markup characters and the
/// whitespace an attribute would otherwise lose become references, and
/// characters XML 1.0 cannot hold are dropped.
pub(super) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#9;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests;
