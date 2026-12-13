//! MCEXPORT's command line: what its dialog writes and a script types.
//!
//! `MCEXPORT [SURFACE "<name>"|NONE]... [LAYERS "<layer>,<layer>"|ALL|NONE]
//! [NAMES ON|OFF] [TAG "<name tag>"] [FACES ON|OFF] [FILE
//! "<design.xml>"]`. SURFACE may be given more than once;
//! without it the drawing's only surface is written. LAYERS picks the
//! layers whose feature lines and 3D polylines are written (all of them
//! without it). NAMES ON writes the DXF "with string names": each line's
//! name under the name TAG; every line keeps its drawing layer either
//! way. The DXF goes beside the LandXML file. Without NAMES, TAG or FACES
//! the last values are used.

use super::conform::{quoted, words};

pub const NAME: &str = "MCEXPORT";

/// Which lines are written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Layers {
    All,
    None,
    /// The lines on these layers (compared ignoring case).
    Only(Vec<String>),
}

/// What an MCEXPORT line asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    /// Surfaces by name; `Some(vec![])` for none.
    pub surfaces: Option<Vec<String>>,
    pub layers: Option<Layers>,
    /// The DXF "with string names".
    pub names: Option<bool>,
    pub tag: Option<String>,
    /// The surfaces' triangles in the DXF.
    pub faces: Option<bool>,
    /// The LandXML file; the DXF goes beside it.
    pub file: Option<String>,
}

fn on_off(key: &str, value: &str) -> Result<bool, String> {
    match value.to_ascii_uppercase().as_str() {
        "ON" | "YES" | "Y" => Ok(true),
        "OFF" | "NO" | "N" => Ok(false),
        _ => Err(format!("{key} is ON or OFF, not \"{value}\".")),
    }
}

/// Reads an MCEXPORT line (its first word the command).
pub fn parse(command_text: &str) -> Result<Request, String> {
    let words = words(command_text)?;
    let mut request = Request::default();
    let mut rest = words.into_iter().skip(1);
    while let Some(keyword) = rest.next() {
        let key = keyword.to_ascii_uppercase();
        let Some(value) = rest.next() else {
            return Err(format!("{key} needs a value."));
        };
        match key.as_str() {
            "SURFACE" => {
                let list = request.surfaces.get_or_insert_with(Vec::new);
                if !value.eq_ignore_ascii_case("NONE") {
                    list.push(value);
                }
            }
            "LAYERS" => {
                request.layers = Some(match value.to_ascii_uppercase().as_str() {
                    "ALL" | "*" => Layers::All,
                    "NONE" => Layers::None,
                    _ => Layers::Only(value.split(',').map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()),
                })
            }
            "NAMES" => request.names = Some(on_off(&key, &value)?),
            "TAG" => request.tag = Some(value.trim().to_string()),
            "FACES" => request.faces = Some(on_off(&key, &value)?),
            "FILE" => request.file = Some(value),
            _ => return Err(format!("Unknown option \"{keyword}\": SURFACE, LAYERS, NAMES, TAG, FACES or FILE.")),
        }
    }
    Ok(request)
}

/// The MCEXPORT line that asks for `request`.
pub fn command_line(request: &Request) -> String {
    let mut line = NAME.to_string();
    let mut push = |key: &str, value: String| {
        line.push(' ');
        line.push_str(key);
        line.push(' ');
        line.push_str(&value);
    };
    match &request.surfaces {
        Some(list) if list.is_empty() => push("SURFACE", "NONE".into()),
        Some(list) => list.iter().for_each(|s| push("SURFACE", quoted(s))),
        None => {}
    }
    match &request.layers {
        Some(Layers::All) => push("LAYERS", "ALL".into()),
        Some(Layers::None) => push("LAYERS", "NONE".into()),
        Some(Layers::Only(list)) => push("LAYERS", quoted(&list.join(","))),
        None => {}
    }
    let word = |on: bool| if on { "ON" } else { "OFF" }.to_string();
    if let Some(n) = request.names {
        push("NAMES", word(n));
    }
    if let Some(t) = &request.tag {
        push("TAG", quoted(t));
    }
    if let Some(f) = request.faces {
        push("FACES", word(f));
    }
    if let Some(f) = &request.file {
        push("FILE", quoted(f));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_reads_back() {
        let request = Request {
            surfaces: Some(vec!["FSL 1".into(), "SG".into()]),
            layers: Some(Layers::Only(vec!["KERB".into(), "DRAINAGE LOT".into()])),
            names: Some(true),
            tag: Some("LineName".into()),
            faces: Some(false),
            file: Some(r"C:\jobs\lot 1\design.xml".into()),
        };
        let line = command_line(&request);
        assert_eq!(
            line,
            r#"MCEXPORT SURFACE "FSL 1" SURFACE "SG" LAYERS "KERB,DRAINAGE LOT" NAMES ON TAG "LineName" FACES OFF FILE "C:\jobs\lot 1\design.xml""#
        );
        assert_eq!(parse(&line), Ok(request));
    }

    #[test]
    fn none_and_all_read_back() {
        let request = Request { surfaces: Some(vec![]), layers: Some(Layers::All), ..Request::default() };
        assert_eq!(command_line(&request), "MCEXPORT SURFACE NONE LAYERS ALL");
        assert_eq!(parse(&command_line(&request)), Ok(request));
        assert_eq!(parse("mcexport layers none").unwrap().layers, Some(Layers::None));
        assert_eq!(parse("MCEXPORT"), Ok(Request::default()));
    }

    #[test]
    fn bad_lines_say_why() {
        assert!(parse("MCEXPORT FILE").unwrap_err().contains("needs a value"));
        assert!(parse("MCEXPORT NAMES maybe").unwrap_err().contains("ON or OFF"));
        assert!(parse("MCEXPORT DXFLAYERS NAME").unwrap_err().contains("Unknown option"), "layers are never changed");
        assert!(parse("MCEXPORT COLOUR red").unwrap_err().contains("Unknown option"));
    }
}
