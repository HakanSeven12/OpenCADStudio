//! CONFORMDRAINAGE's command line (#4776): what its dialog writes and a
//! script types.
//!
//! `CONFORMDRAINAGE LAYER "<layer>" [GROUP "<pipe shots>"] [PITS "<design
//! pits>" PITSHOTS "<as-built pits>"] [PLAN <mm>] [ABOVE <mm>] [BELOW
//! <mm>] [GRADE <%>] [HEIGHT <d>] [SEARCH <d>] [PITPLAN <mm>] [PITLEVEL
//! <mm>] [BY "<text>"] [FILE "<report.txt>"]`. The design pipes are the
//! lines, 3D polylines and feature lines on the layer, drawn in the flow
//! direction at invert level. Without GROUP every COGO point is a pipe
//! shot; PITS and PITSHOTS are point groups, and without them no pits are
//! checked. Without a tolerance, HEIGHT or SEARCH the last values are
//! used.

use super::conform::{number, plain, quoted, words};

pub const NAME: &str = "CONFORMDRAINAGE";

/// What a CONFORMDRAINAGE line asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    /// The layer the design pipes are on.
    pub layer: Option<String>,
    /// The pipe shots' point group; none for all points.
    pub group: Option<String>,
    /// The design pits' and the as-built pits' point groups.
    pub pits: Option<String>,
    pub pit_shots: Option<String>,
    /// Millimetres.
    pub plan: Option<f64>,
    pub above: Option<f64>,
    pub below: Option<f64>,
    /// Percent.
    pub grade: Option<f64>,
    /// Drawing units above the invert the shots were taken.
    pub height: Option<f64>,
    /// Drawing units.
    pub search: Option<f64>,
    /// Millimetres.
    pub pit_plan: Option<f64>,
    pub pit_level: Option<f64>,
    pub reported_by: Option<String>,
    /// The text report's file; the CSVs go beside it.
    pub file: Option<String>,
}

const OPTIONS: &str = "LAYER, GROUP, PITS, PITSHOTS, PLAN, ABOVE, BELOW, GRADE, HEIGHT, SEARCH, PITPLAN, PITLEVEL, BY or FILE";

/// Reads a CONFORMDRAINAGE line (its first word the command).
pub fn parse(command_text: &str) -> Result<Request, String> {
    let words = words(command_text)?;
    let mut request = Request::default();
    let mut rest = words.into_iter().skip(1);
    while let Some(keyword) = rest.next() {
        let key = keyword.to_ascii_uppercase();
        let Some(value) = rest.next() else {
            return Err(format!("{key} needs a value."));
        };
        let positive = |key: &str, value: &str| -> Result<f64, String> {
            let v = number(key, value)?;
            if v < 0.0 {
                return Err(format!("{key} is 0 or more."));
            }
            Ok(v)
        };
        match key.as_str() {
            "LAYER" => request.layer = Some(value),
            "GROUP" => request.group = Some(value),
            "PITS" => request.pits = Some(value),
            "PITSHOTS" => request.pit_shots = Some(value),
            "PLAN" => request.plan = Some(positive(&key, &value)?),
            "ABOVE" => request.above = Some(positive(&key, &value)?),
            "BELOW" => request.below = Some(positive(&key, &value)?),
            "GRADE" => request.grade = Some(positive(&key, &value)?),
            "HEIGHT" => request.height = Some(number(&key, &value)?),
            "SEARCH" => {
                let v = positive(&key, &value)?;
                if v == 0.0 {
                    return Err("SEARCH is more than 0.".to_string());
                }
                request.search = Some(v)
            }
            "PITPLAN" => request.pit_plan = Some(positive(&key, &value)?),
            "PITLEVEL" => request.pit_level = Some(positive(&key, &value)?),
            "BY" => request.reported_by = Some(value),
            "FILE" => request.file = Some(value),
            _ => return Err(format!("Unknown option \"{keyword}\": {OPTIONS}.")),
        }
    }
    if request.pits.is_some() != request.pit_shots.is_some() {
        return Err("PITS and PITSHOTS go together: the design pits' and the as-built pits' point groups.".to_string());
    }
    Ok(request)
}

/// The CONFORMDRAINAGE line that asks for `request`.
pub fn command_line(request: &Request) -> String {
    let mut line = NAME.to_string();
    let mut push = |key: &str, value: String| {
        line.push(' ');
        line.push_str(key);
        line.push(' ');
        line.push_str(&value);
    };
    let names = [("LAYER", &request.layer), ("GROUP", &request.group), ("PITS", &request.pits), ("PITSHOTS", &request.pit_shots)];
    for (key, value) in names {
        if let Some(v) = value {
            push(key, quoted(v));
        }
    }
    let numbers = [
        ("PLAN", request.plan),
        ("ABOVE", request.above),
        ("BELOW", request.below),
        ("GRADE", request.grade),
        ("HEIGHT", request.height),
        ("SEARCH", request.search),
        ("PITPLAN", request.pit_plan),
        ("PITLEVEL", request.pit_level),
    ];
    for (key, value) in numbers {
        if let Some(v) = value {
            push(key, plain(v));
        }
    }
    if let Some(b) = request.reported_by.as_ref().filter(|b| !b.trim().is_empty()) {
        push("BY", quoted(b.trim()));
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
            layer: Some("DRAIN DESIGN".into()),
            group: Some("Pipe shots".into()),
            pits: Some("Design pits".into()),
            pit_shots: Some("Pit shots".into()),
            plan: Some(50.0),
            above: Some(10.0),
            below: Some(12.5),
            grade: Some(0.5),
            height: Some(0.3),
            search: Some(1.0),
            pit_plan: Some(50.0),
            pit_level: Some(10.0),
            reported_by: Some("A. Surveyor".into()),
            file: Some(r"C:\jobs\lot 1\drain.txt".into()),
        };
        let line = command_line(&request);
        assert_eq!(
            line,
            r#"CONFORMDRAINAGE LAYER "DRAIN DESIGN" GROUP "Pipe shots" PITS "Design pits" PITSHOTS "Pit shots" PLAN 50 ABOVE 10 BELOW 12.5 GRADE 0.5 HEIGHT 0.3 SEARCH 1 PITPLAN 50 PITLEVEL 10 BY "A. Surveyor" FILE "C:\jobs\lot 1\drain.txt""#
        );
        assert_eq!(parse(&line), Ok(request));
    }

    #[test]
    fn only_the_layer_is_needed() {
        let r = parse("conformdrainage layer STW").unwrap();
        assert_eq!(r.layer.as_deref(), Some("STW"));
        assert_eq!((r.plan, r.grade, r.pits), (None, None, None));
        assert_eq!(parse("CONFORMDRAINAGE"), Ok(Request::default()));
    }

    #[test]
    fn bad_lines_say_why() {
        assert!(parse("CONFORMDRAINAGE PLAN").unwrap_err().contains("needs a value"));
        assert!(parse("CONFORMDRAINAGE GRADE x").unwrap_err().contains("needs a number"));
        assert!(parse("CONFORMDRAINAGE GRADE -1").unwrap_err().contains("0 or more"));
        assert!(parse("CONFORMDRAINAGE SEARCH 0").unwrap_err().contains("more than 0"));
        assert!(parse("CONFORMDRAINAGE PITS P").unwrap_err().contains("go together"));
        assert!(parse("CONFORMDRAINAGE COLOUR red").unwrap_err().contains("Unknown option"));
    }
}
