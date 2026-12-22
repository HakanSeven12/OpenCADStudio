//! CREATECOMPOSITESURFACE's command line (#4772): what its palette writes
//! and a script types.
//!
//! `CREATECOMPOSITESURFACE [EDIT "<composite>"] [NAME "<name>"]
//! [DESCRIPTION "<text>"] [LAYER "<layer>"] [COLOR <1-255|BYLAYER>]
//! [METHOD PASTE|LOWEST|HIGHEST] SOURCE "<surface>" [SOURCE "<surface>" ...]`.
//! The sources are in paste order: a later one wins where it has
//! triangles. `OFF "<surface>"` in place of `SOURCE` keeps a source in the
//! list switched off: the surface is made without it. EDIT makes an existing composite again from the sources and
//! method given (its name and description stay; without LAYER, its layer
//! and colour too). Bare, the command opens
//! its palette.

use super::conform::{quoted, words};

pub const NAME: &str = "CREATECOMPOSITESURFACE";

/// The methods, as the line writes them.
pub const METHODS: [&str; 3] = ["PASTE", "LOWEST", "HIGHEST"];

/// What a CREATECOMPOSITESURFACE line asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    /// The composite to make again; none for a new one.
    pub edit: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub layer: Option<String>,
    /// An ACI colour; none for ByLayer.
    pub color: Option<u8>,
    /// One of [`METHODS`]; none for PASTE.
    pub method: Option<String>,
    /// The source surfaces, in paste order.
    pub sources: Vec<String>,
    /// The sources (among `sources`) switched off.
    pub off: Vec<String>,
}

/// Reads a CREATECOMPOSITESURFACE line (its first word the command).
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
            "EDIT" => request.edit = Some(value),
            "NAME" => request.name = Some(value),
            "DESCRIPTION" => request.description = Some(value),
            "LAYER" => request.layer = Some(value),
            "COLOR" | "COLOUR" => {
                request.color = if value.eq_ignore_ascii_case("BYLAYER") {
                    None
                } else {
                    Some(value.trim().parse::<u8>().ok().filter(|c| *c >= 1).ok_or_else(|| format!("{key} is 1 to 255 or BYLAYER, not \"{value}\"."))?)
                }
            }
            "METHOD" => {
                let method = value.to_ascii_uppercase();
                if !METHODS.contains(&method.as_str()) {
                    return Err(format!("METHOD is PASTE, LOWEST or HIGHEST, not \"{value}\"."));
                }
                request.method = Some(method);
            }
            "SOURCE" => request.sources.push(value),
            "OFF" => {
                request.off.push(value.clone());
                request.sources.push(value);
            }
            _ => return Err(format!("Unknown option \"{keyword}\": EDIT, NAME, DESCRIPTION, LAYER, COLOR, METHOD, SOURCE or OFF.")),
        }
    }
    Ok(request)
}

/// The CREATECOMPOSITESURFACE line that asks for `request`.
pub fn command_line(request: &Request) -> String {
    let mut line = NAME.to_string();
    let mut push = |key: &str, value: String| {
        line.push(' ');
        line.push_str(key);
        line.push(' ');
        line.push_str(&value);
    };
    if let Some(e) = &request.edit {
        push("EDIT", quoted(e));
    }
    if let Some(n) = &request.name {
        push("NAME", quoted(n));
    }
    if let Some(d) = request
        .description
        .as_ref()
        .filter(|d| !d.trim().is_empty())
    {
        push("DESCRIPTION", quoted(d));
    }
    if let Some(l) = &request.layer {
        push("LAYER", quoted(l));
    }
    if let Some(c) = request.color {
        push("COLOR", c.to_string());
    }
    if let Some(m) = &request.method {
        push("METHOD", m.clone());
    }
    for s in &request.sources {
        push(if request.off.contains(s) { "OFF" } else { "SOURCE" }, quoted(s));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_reads_back() {
        let request = Request {
            edit: None,
            name: Some("Survey DTM".into()),
            description: Some("Design with today's pickup".into()),
            layer: Some("C-SURF".into()),
            color: Some(3),
            method: Some("PASTE".into()),
            sources: vec![
                "Existing ground".into(),
                "Subgrade 1".into(),
                "Pickup".into(),
            ],
            off: Vec::new(),
        };
        let line = command_line(&request);
        assert_eq!(
            line,
            r#"CREATECOMPOSITESURFACE NAME "Survey DTM" DESCRIPTION "Design with today's pickup" LAYER "C-SURF" COLOR 3 METHOD PASTE SOURCE "Existing ground" SOURCE "Subgrade 1" SOURCE "Pickup""#
        );
        assert_eq!(parse(&line), Ok(request));
        let edit = Request {
            edit: Some("Bottom".into()),
            method: Some("LOWEST".into()),
            sources: vec!["A".into()],
            ..Request::default()
        };
        assert_eq!(parse(&command_line(&edit)), Ok(edit));
    }

    /// A source switched off keeps its place in the list: OFF in place of
    /// SOURCE.
    #[test]
    fn a_source_switched_off_keeps_its_place() {
        let request = Request {
            edit: Some("Top".into()),
            sources: vec!["Ground".into(), "Old pickup".into(), "Pickup".into()],
            off: vec!["Old pickup".into()],
            ..Request::default()
        };
        let line = command_line(&request);
        assert_eq!(
            line,
            r#"CREATECOMPOSITESURFACE EDIT "Top" SOURCE "Ground" OFF "Old pickup" SOURCE "Pickup""#
        );
        assert_eq!(parse(&line), Ok(request));
        assert!(parse("CREATECOMPOSITESURFACE OFF").is_err());
    }

    #[test]
    fn bad_lines_are_refused() {
        assert_eq!(parse("CREATECOMPOSITESURFACE"), Ok(Request::default()));
        assert!(parse("CREATECOMPOSITESURFACE METHOD MIDDLE").is_err());
        assert!(parse("CREATECOMPOSITESURFACE COLOR 0").is_err());
        assert!(parse("CREATECOMPOSITESURFACE COLOR red").is_err());
        assert!(parse("CREATECOMPOSITESURFACE SOURCE").is_err());
        assert!(parse("CREATECOMPOSITESURFACE WIDTH 3").is_err());
        assert!(parse("CREATECOMPOSITESURFACE SOURCE \"A").is_err());
        assert_eq!(
            parse("createcompositesurface method lowest color bylayer source A")
                .map(|r| (r.method, r.color)),
            Ok((Some("LOWEST".into()), None))
        );
    }
}
