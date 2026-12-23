//! The reports.
//!
//! The geometry report is plain text or comma separated values. The set-out
//! table can be had in the same two forms. The decimals are the caller's to
//! choose: nothing here is fixed for one project.

use ocs_survey::alignment_in::Alignment;
use super::chainage::{format_station, Chainages};
use super::horizontal::{self, Horizontal};
use super::round::{format_number, pad_left, pad_right};
use super::setout::{self, SetoutSpec, SetoutTable};
use super::vertical::{self, VerticalProfile};
use std::fmt;

/// How a report is to be written.
#[derive(Clone, Debug, PartialEq)]
pub struct ReportOptions {
    /// The decimals for lengths, coordinates and levels.
    pub decimals: usize,
    /// The decimals for the seconds of a bearing.
    pub bearing_decimals: usize,
    /// The set-out to include. None leaves the set-out out.
    pub setout: Option<SetoutSpec>,
}

/// What can go wrong when a report is asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// The alignment could not be worked out.
    Horizontal(horizontal::Error),
    /// A profile could not be worked out.
    Vertical(vertical::Error),
    /// The set-out could not be worked out.
    Setout(setout::Error),
    /// The profile named in the request is not in the alignment.
    NoProfile(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Horizontal(error) => write!(f, "{error}"),
            Error::Vertical(error) => write!(f, "{error}"),
            Error::Setout(error) => write!(f, "{error}"),
            Error::NoProfile(name) => write!(f, "there is no profile called {name}"),
        }
    }
}

impl std::error::Error for Error {}

/// The geometry report as plain text.
pub fn geometry_text(alignment: &Alignment, options: &ReportOptions) -> Result<String, Error> {
    let horizontal = horizontal::build(alignment).map_err(Error::Horizontal)?;
    let profiles = build_profiles(alignment)?;
    let mut out = String::new();
    out.push_str(&header(alignment, &horizontal, options));
    out.push_str(&equation_table(&horizontal, options));
    out.push_str(&element_table(&horizontal, options));
    out.push_str(&corner_table(&horizontal, options));
    out.push_str(&key_point_table(&horizontal, options));
    for profile in &profiles {
        out.push_str(&profile_tables(profile, &horizontal.chainages, options));
    }
    Ok(out)
}

/// The geometry report as comma separated values.
pub fn geometry_csv(alignment: &Alignment, options: &ReportOptions) -> Result<String, Error> {
    let horizontal = horizontal::build(alignment).map_err(Error::Horizontal)?;
    let profiles = build_profiles(alignment)?;
    let mut out = String::new();
    out.push_str(&csv_table(
        "chainage equations",
        &[
            "along",
            "before",
            "after",
            "direction",
        ],
        &equation_rows(&horizontal, options),
    ));
    out.push_str(&csv_table(
        "horizontal elements",
        &[
            "element",
            "type",
            "start chainage",
            "end chainage",
            "start east",
            "start north",
            "end east",
            "end north",
            "bearing in",
            "bearing out",
            "length",
            "radius",
            "side",
        ],
        &element_rows(&horizontal, options),
    ));
    out.push_str(&csv_table(
        "corners",
        &[
            "corner",
            "east",
            "north",
            "deflection",
            "side",
            "tangent in",
            "tangent out",
            "radius",
            "shift",
            "parameter A",
            "spiral in",
            "spiral out",
            "arc length",
        ],
        &corner_rows(&horizontal, options),
    ));
    out.push_str(&csv_table(
        "key points",
        &["name", "description", "chainage", "east", "north"],
        &key_point_rows(&horizontal, options),
    ));
    for profile in &profiles {
        out.push_str(&csv_table(
            "profile grades",
            &[
                "profile",
                "start chainage",
                "end chainage",
                "start level",
                "end level",
                "grade percent",
            ],
            &grade_rows(profile, &horizontal.chainages, options),
        ));
        out.push_str(&csv_table(
            "vertical curves",
            &[
                "profile",
                "type",
                "pvi chainage",
                "pvi level",
                "start chainage",
                "end chainage",
                "start level",
                "end level",
                "length",
                "K value",
                "grade in",
                "grade out",
                "high or low chainage",
                "high or low level",
            ],
            &curve_rows(profile, &horizontal.chainages, options),
        ));
    }
    Ok(out)
}

/// The set-out table as plain text.
pub fn setout_text(alignment: &Alignment, options: &ReportOptions) -> Result<String, Error> {
    let table = build_setout(alignment, options)?;
    Ok(setout_table_text(&table, options))
}

/// The set-out table as comma separated values.
pub fn setout_csv(alignment: &Alignment, options: &ReportOptions) -> Result<String, Error> {
    let table = build_setout(alignment, options)?;
    Ok(csv_table(
        "set out",
        &[
            "chainage",
            "along",
            "point",
            "offset",
            "east",
            "north",
            "level",
            "bearing",
            "radius",
        ],
        &setout_rows(&table, options),
    ))
}

/// Works out the set-out table of an alignment.
pub fn build_setout(alignment: &Alignment, options: &ReportOptions) -> Result<SetoutTable, Error> {
    let spec = options
        .setout
        .as_ref()
        .ok_or(Error::NoProfile("none given".to_string()))?;
    let horizontal = horizontal::build(alignment).map_err(Error::Horizontal)?;
    let profile = match &spec.profile {
        None => None,
        Some(name) => Some(
            alignment
                .profiles
                .iter()
                .find(|p| &p.name == name)
                .ok_or_else(|| Error::NoProfile(name.clone()))
                .and_then(|p| vertical::build(p).map_err(Error::Vertical))?,
        ),
    };
    setout::build(&horizontal, profile.as_ref(), spec).map_err(Error::Setout)
}

/// The vertical profiles of an alignment.
fn build_profiles(alignment: &Alignment) -> Result<Vec<VerticalProfile>, Error> {
    let mut profiles: Vec<VerticalProfile> = Vec::new();
    for profile in &alignment.profiles {
        profiles.push(vertical::build(profile).map_err(Error::Vertical)?);
    }
    Ok(profiles)
}

/// The head of the report.
fn header(
    alignment: &Alignment,
    horizontal: &Horizontal,
    options: &ReportOptions,
) -> String {
    let mut out = String::new();
    out.push_str("ALIGNMENT
");
    out.push_str(&format!("Name: {}\n", alignment.name));
    out.push_str(&format!(
        "Start chainage: {}\n",
        format_number(alignment.start_chainage, options.decimals)
    ));
    out.push_str(&format!(
        "Length along: {}\n",
        format_number(horizontal.length, options.decimals)
    ));
    out.push_str(&format!(
        "Start: E {} N {}\n",
        format_number(horizontal.start[0], options.decimals),
        format_number(horizontal.start[1], options.decimals)
    ));
    out.push_str(&format!(
        "End:   E {} N {}\n",
        format_number(horizontal.end[0], options.decimals),
        format_number(horizontal.end[1], options.decimals)
    ));
    out.push('\n');
    out
}

/// The chainage equations.
fn equation_table(horizontal: &Horizontal, options: &ReportOptions) -> String {
    let rows = equation_rows(horizontal, options);
    if rows.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    out.push_str("CHAINAGE EQUATIONS\n");
    out.push_str(&text_table(
        &["Along", "Before", "After", "Direction"],
        &rows,
    ));
    out.push('\n');
    out
}

/// The horizontal elements.
fn element_table(horizontal: &Horizontal, options: &ReportOptions) -> String {
    let mut out = String::new();
    out.push_str("HORIZONTAL ELEMENTS\n");
    out.push_str(&text_table(
        &[
            "No",
            "Type",
            "Start Ch",
            "End Ch",
            "Start E",
            "Start N",
            "End E",
            "End N",
            "Bearing in",
            "Bearing out",
            "Length",
            "Radius",
            "Side",
        ],
        &element_rows(horizontal, options),
    ));
    out.push('\n');
    out
}

/// The corners.
fn corner_table(horizontal: &Horizontal, options: &ReportOptions) -> String {
    let mut out = String::new();
    out.push_str("CORNERS\n");
    out.push_str(&text_table(
        &[
            "No",
            "East",
            "North",
            "Deflection",
            "Side",
            "Tangent in",
            "Tangent out",
            "Radius",
            "Shift",
            "A",
            "Spiral in",
            "Spiral out",
            "Arc length",
        ],
        &corner_rows(horizontal, options),
    ));
    out.push('\n');
    out
}

/// The key points of the horizontal alignment.
fn key_point_table(horizontal: &Horizontal, options: &ReportOptions) -> String {
    let mut out = String::new();
    out.push_str("KEY POINTS\n");
    out.push_str(&text_table(
        &["Name", "Description", "Chainage", "East", "North"],
        &key_point_rows(horizontal, options),
    ));
    out.push('\n');
    out
}

/// The grades and the vertical curves of a profile.
fn profile_tables(profile: &VerticalProfile, chainages: &Chainages, options: &ReportOptions) -> String {
    let mut out = String::new();
    out.push_str(&format!("PROFILE {}\n", profile.name));
    out.push_str("Grades\n");
    out.push_str(&text_table(
        &[
            "Profile",
            "Start Ch",
            "End Ch",
            "Start Level",
            "End Level",
            "Grade %",
        ],
        &grade_rows(profile, chainages, options),
    ));
    out.push('\n');
    out.push_str("Vertical curves\n");
    out.push_str(&text_table(
        &[
            "Profile",
            "Type",
            "PVI Ch",
            "PVI Level",
            "Start Ch",
            "End Ch",
            "Start Level",
            "End Level",
            "Length",
            "K",
            "Grade in",
            "Grade out",
            "High/Low Ch",
            "High/Low Level",
        ],
        &curve_rows(profile, chainages, options),
    ));
    out.push('\n');
    out
}

/// The set-out table as plain text.
fn setout_table_text(table: &SetoutTable, options: &ReportOptions) -> String {
    let mut out = String::new();
    out.push_str("SET OUT\n");
    out.push_str(&text_table(
        &[
            "Chainage",
            "Along",
            "Point",
            "Offset",
            "East",
            "North",
            "Level",
            "Bearing",
            "Radius",
        ],
        &setout_rows(table, options),
    ));
    out.push('\n');
    out
}

/// The chainage equations as rows of text.
fn equation_rows(horizontal: &Horizontal, options: &ReportOptions) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for equation in &horizontal.chainages.equations {
        rows.push(vec![
            format_number(equation.along, options.decimals),
            format_station(equation.before, options.decimals),
            format_station(equation.after, options.decimals),
            if equation.increasing {
                "up".to_string()
            } else {
                "down".to_string()
            },
        ]);
    }
    rows
}

/// The horizontal elements as rows of text.
fn element_rows(horizontal: &Horizontal, options: &ReportOptions) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for (index, element) in horizontal.elements.iter().enumerate() {
        let kind = match element.kind {
            horizontal::ElementKind::Straight => "straight",
            horizontal::ElementKind::Arc(_) => "arc",
            horizontal::ElementKind::Spiral(_) => "spiral",
        };
        rows.push(vec![
            (index + 1).to_string(),
            kind.to_string(),
            format_number(element.chainage_start, options.decimals),
            format_number(element.chainage_end, options.decimals),
            format_number(element.start[0], options.decimals),
            format_number(element.start[1], options.decimals),
            format_number(element.end[0], options.decimals),
            format_number(element.end[1], options.decimals),
            super::angle::format_bearing(element.bearing_in, options.bearing_decimals),
            super::angle::format_bearing(element.bearing_out, options.bearing_decimals),
            format_number(element.length, options.decimals),
            match element.radius() {
                Some(radius) => format_number(radius, options.decimals),
                None => String::new(),
            },
            match element.side() {
                horizontal::Side::Left => "left".to_string(),
                horizontal::Side::Right => "right".to_string(),
                horizontal::Side::None => String::new(),
            },
        ]);
    }
    rows
}

/// The corners as rows of text.
fn corner_rows(horizontal: &Horizontal, options: &ReportOptions) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for (index, corner) in horizontal.corners.iter().enumerate() {
        let kind = match corner.kind {
            horizontal::CornerKind::Sharp => "sharp",
            horizontal::CornerKind::Arc => "arc",
            horizontal::CornerKind::Spiral => "spiral-arc-spiral",
            horizontal::CornerKind::ArcToNext => "arc to next",
        };
        rows.push(vec![
            format!("{} {}", index + 1, kind),
            format_number(corner.vertex[0], options.decimals),
            format_number(corner.vertex[1], options.decimals),
            super::angle::format_angle(corner.deflection, options.bearing_decimals),
            match corner.side {
                horizontal::Side::Left => "left".to_string(),
                horizontal::Side::Right => "right".to_string(),
                horizontal::Side::None => String::new(),
            },
            match corner.tangent_in {
                Some(value) => format_number(value, options.decimals),
                None => String::new(),
            },
            match corner.tangent_out {
                Some(value) => format_number(value, options.decimals),
                None => String::new(),
            },
            match corner.radius {
                Some(value) => format_number(value, options.decimals),
                None => String::new(),
            },
            match corner.shift {
                Some(value) => format_number(value, options.decimals),
                None => String::new(),
            },
            match corner.spiral {
                Some(spiral) => format_number(spiral.parameter_a, options.decimals),
                None => String::new(),
            },
            match corner.spiral {
                Some(spiral) => format_number(spiral.length, options.decimals),
                None => String::new(),
            },
            match corner.spiral {
                Some(spiral) => format_number(spiral.radius, options.decimals),
                None => String::new(),
            },
            match corner.arc_length {
                Some(value) => format_number(value, options.decimals),
                None => String::new(),
            },
        ]);
    }
    rows
}

/// The key points as rows of text.
fn key_point_rows(horizontal: &Horizontal, options: &ReportOptions) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for point in &horizontal.key_points {
        rows.push(vec![
            point.name.clone(),
            point.description.clone(),
            format_number(point.chainage, options.decimals),
            format_number(point.easting, options.decimals),
            format_number(point.northing, options.decimals),
        ]);
    }
    rows
}

/// The grades of a profile as rows of text.
fn grade_rows(profile: &VerticalProfile, chainages: &Chainages, options: &ReportOptions) -> Vec<Vec<String>> {
    let shown = |c: f64| format_number(chainages.chainage_of_profile(c), options.decimals);
    let mut rows: Vec<Vec<String>> = Vec::new();
    for grade in &profile.grades {
        rows.push(vec![
            profile.name.clone(),
            shown(grade.start_chainage),
            shown(grade.end_chainage),
            format_number(grade.level_start, options.decimals),
            format_number(grade.level_end, options.decimals),
            format_number(grade.percent, options.decimals),
        ]);
    }
    rows
}

/// The vertical curves of a profile as rows of text.
fn curve_rows(profile: &VerticalProfile, chainages: &Chainages, options: &ReportOptions) -> Vec<Vec<String>> {
    let shown = |c: f64| format_number(chainages.chainage_of_profile(c), options.decimals);
    let mut rows: Vec<Vec<String>> = Vec::new();
    for curve in &profile.curves {
        let kind = match curve.kind {
            vertical::CurveKind::Parabolic => "parabolic",
            vertical::CurveKind::Asymmetric => "asymmetric parabolic",
            vertical::CurveKind::Circular => "circular",
        };
        rows.push(vec![
            profile.name.clone(),
            kind.to_string(),
            shown(curve.pvi_chainage),
            format_number(curve.pvi_level, options.decimals),
            shown(curve.start_chainage),
            shown(curve.end_chainage),
            format_number(curve.level_start, options.decimals),
            format_number(curve.level_end, options.decimals),
            format_number(curve.length, options.decimals),
            match curve.k_value {
                Some(value) => format_number(value, options.decimals),
                None => String::new(),
            },
            format_number(curve.grade_in, options.decimals),
            format_number(curve.grade_out, options.decimals),
            match curve.extreme {
                Some(extreme) => shown(extreme.chainage),
                None => String::new(),
            },
            match curve.extreme {
                Some(extreme) => format_number(extreme.level, options.decimals),
                None => String::new(),
            },
        ]);
    }
    rows
}

/// The set-out table as rows of text.
fn setout_rows(table: &SetoutTable, options: &ReportOptions) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for station in &table.stations {
        for (number, point) in station.points.iter().enumerate() {
            let name = match (station.key_points.is_empty(), number) {
                (false, 0) => station.key_points.join(" / "),
                (false, _) => String::new(),
                (true, 0) => "centre".to_string(),
                (true, _) => String::new(),
            };
            rows.push(vec![
                format_number(station.chainage, options.decimals),
                format_number(station.along, options.decimals),
                name,
                format_number(point.offset, options.decimals),
                format_number(point.easting, options.decimals),
                format_number(point.northing, options.decimals),
                match point.level {
                    Some(level) => format_number(level, options.decimals),
                    None => String::new(),
                },
                super::angle::format_bearing(point.bearing, options.bearing_decimals),
                match point.radius {
                    Some(radius) => format_number(radius, options.decimals),
                    None => String::new(),
                },
            ]);
        }
    }
    rows
}

/// A table of text, with the columns as wide as they need to be.
fn text_table(headers: &[&str], rows: &[Vec<String>]) -> String {
    let mut widths: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
    for row in rows {
        for (index, cell) in row.iter().enumerate() {
            if index < widths.len() && cell.chars().count() > widths[index] {
                widths[index] = cell.chars().count();
            }
        }
    }
    let mut out = String::new();
    let mut line: Vec<String> = Vec::new();
    for (index, header) in headers.iter().enumerate() {
        line.push(pad_right(header, widths[index]));
    }
    out.push_str(line.join(" | ").trim_end());
    out.push('\n');
    for row in rows {
        let mut cells: Vec<String> = Vec::new();
        for (index, cell) in row.iter().enumerate() {
            let width = widths.get(index).copied().unwrap_or(0);
            cells.push(pad_left(cell, width));
        }
        out.push_str(cells.join(" | ").trim_end());
        out.push('\n');
    }
    out
}

/// A table of comma separated values.
fn csv_table(name: &str, headers: &[&str], rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {name}\n"));
    out.push_str(&headers.join(","));
    out.push('\n');
    for row in rows {
        let cells: Vec<String> = row
            .iter()
            .map(|cell| {
                if cell.contains(',') || cell.contains('"') {
                    format!("\"{}\"", cell.replace('"', "\"\""))
                } else {
                    cell.clone()
                }
            })
            .collect();
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    out.push('\n');
    out
}
