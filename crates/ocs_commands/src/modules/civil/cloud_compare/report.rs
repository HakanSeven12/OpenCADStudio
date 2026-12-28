//! The report of a comparison, as text and as CSV with the same tables. In
//! English, as the conformance reports are.

use std::collections::BTreeMap;

use ocs_cloud_align::compare::{Way, Why};
use ocs_survey::conform::{csv, text, Align, Column, Report};

use super::legend::{classes_text, share, side_text, way_text};
use super::run::{Distances, Extreme, Outcome, Painted};
use super::settings::{class_text, usual_name};

/// What the head of the report says beside the numbers.
#[derive(Clone, Debug, Default)]
pub struct Header {
    pub date: String,
    pub drawing: String,
    /// The surface or the cloud changed after the comparison.
    pub outdated: bool,
    /// The user's names of classes.
    pub names: BTreeMap<u8, String>,
}

pub fn why_text(why: Why) -> &'static str {
    match why {
        Why::NotShown => "not shown: cropped or hidden",
        Why::Far => "farther than the greatest distance",
        Why::Outside => "outside the surface or over a hole",
        Why::TooFew => "too few neighbours for a normal",
        Why::NotFlat => "not flat: an edge or plants",
        Why::OnALine => "neighbours on a line",
        Why::LooksAway => "the surface there looks another way",
    }
}

fn plain(v: f64) -> String {
    format!("{v:.4}").trim_end_matches('0').trim_end_matches('.').to_string()
}

fn summary(outcome: &Outcome, d: &Distances, painted: &Painted, head: &Header) -> Report {
    let unit = painted.unit();
    let o = &d.options;
    let mut header: Vec<(String, String)> = Vec::new();
    let mut say = |name: &str, value: String| header.push((name.to_string(), value));
    say("Date", head.date.clone());
    say("Drawing", head.drawing.clone());
    say("Point cloud", outcome.view.name.clone());
    say("Surface", d.surface.1.clone());
    let compared = match (outcome.classes.is_empty(), &outcome.only) {
        (true, None) => "all: the cloud has no classes, so cars and plants are in it".to_string(),
        (true, Some(only)) => {
            let only: Vec<String> = only.iter().map(|c| class_text(*c, &head.names)).collect();
            format!("all: {} was chosen, but the cloud has no classes", only.join(", "))
        }
        _ => classes_text(outcome, &head.names).unwrap_or_else(|| "all".to_string()),
    };
    say("Classes compared", compared);
    say("Measured", way_text(o.way).to_string());
    say("Greatest distance", format!("{} m", plain(o.most)));
    say("Tolerance", format!("{} above, {} below, in {unit}", painted.text(painted.request.tolerance_down), painted.text(-painted.request.tolerance_up)));
    if let Some(angle) = o.facing {
        say("Surface may look away by", format!("{} degrees", plain(angle.to_degrees())));
    }
    if let Some(n) = &o.normals {
        say("Normals", format!("radius {} m, one place every {} m, at least {} places", plain(n.radius), plain(n.spacing), n.least_places));
        say("Patches", format!("at most {}% thick, at least {}% broad", plain(n.most_thickness * 100.0), plain(n.least_breadth * 100.0)));
        if o.way == Way::AlongNormal {
            say("Mean over", format!("radius {} m", plain(n.mean_radius)));
        }
        let front = if outcome.scanner_known { "known: normals look towards it" } else { "not known: front and back cannot be told apart" };
        say("Scanner", front.to_string());
    }
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row = |name: &str, value: String, unit: &str, at: Option<Extreme>| {
        let place = at.map_or([String::new(), String::new(), String::new()], |e| e.at.map(|v| format!("{v:.3}")));
        let [e, n, h] = place;
        rows.push(vec![name.to_string(), value, unit.to_string(), e, n, h]);
    };
    row("Points in the file", outcome.in_file.to_string(), "", None);
    row("Points read", outcome.points.to_string(), "", None);
    if outcome.left_out() > 0 {
        row("Points left out by class", outcome.left_out().to_string(), "", None);
    }
    let measured = d.numbers.map_or(0, |n| n.count);
    row("Points measured", measured.to_string(), "", None);
    if let Some(n) = &d.numbers {
        let [above, within, below] = painted.sides();
        row("Within the tolerance", within.to_string(), "", None);
        row("Share within the tolerance", share(within, n.count), "%", None);
        row("Above the tolerance", above.to_string(), "", None);
        row("Below the tolerance", below.to_string(), "", None);
        row("Mean", painted.text(n.mean), unit, None);
        row("Spread (standard deviation)", painted.text(n.spread).trim_start_matches('+').to_string(), unit, None);
        row("Highest above", painted.text(n.highest.distance), unit, Some(n.highest));
        row("Lowest below", painted.text(n.lowest.distance), unit, Some(n.lowest));
    }
    let mut notes = vec!["Plus: the cloud is above the surface. Minus: it is below. Shares are of the points measured.".to_string()];
    if outcome.in_file > outcome.points as u64 {
        notes.push(format!("From a part of the points: {} of the {} in the file were read.", outcome.points, outcome.in_file));
    }
    if head.outdated {
        notes.push("OUT OF DATE: the surface or the point cloud was changed after this comparison.".to_string());
    }
    let column = |name: &str, align| Column::new(name, align);
    Report {
        title: "Point cloud compared with a surface".into(),
        header,
        columns: vec![
            column("What", Align::Left),
            column("Value", Align::Right),
            column("Unit", Align::Left),
            column("East", Align::Right),
            column("North", Align::Right),
            column("Height", Align::Right),
        ],
        rows,
        notes,
        ..Default::default()
    }
}

fn by_class(outcome: &Outcome, names: &BTreeMap<u8, String>) -> Report {
    let name = |class: u8| names.get(&class).cloned().or(usual_name(class).map(String::from)).unwrap_or_default();
    let rows = outcome.classes.iter().map(|c| vec![c.class.to_string(), name(c.class), if c.used { "yes" } else { "no" }.to_string(), c.points.to_string()]);
    let columns = [("Class", Align::Right), ("Name", Align::Left), ("Compared", Align::Left), ("Points", Align::Right)];
    Report { title: "Classes".into(), columns: columns.map(|(name, align)| Column::new(name, align)).to_vec(), rows: rows.collect(), ..Default::default() }
}

fn colours(d: &Distances, painted: &Painted) -> Report {
    let measured = d.numbers.map_or(0, |n| n.count);
    let rows = painted.rows().into_iter().map(|r| {
        let points = r.count.map_or(String::new(), |n| n.to_string());
        let part = r.count.map_or(String::new(), |n| share(n, measured));
        let [red, green, blue] = r.colour;
        vec![r.text, side_text(r.side).to_string(), format!("{red:02X}{green:02X}{blue:02X}"), points, part]
    });
    Report {
        title: "Colours".into(),
        columns: vec![
            Column::new(&format!("Distance ({})", painted.unit()), Align::Right),
            Column::new("Side", Align::Left),
            Column::new("Colour", Align::Left),
            Column::new("Points", Align::Right),
            Column::new("Share %", Align::Right),
        ],
        rows: rows.collect(),
        notes: if painted.fades() { vec!["The colours fade between these.".into()] } else { Vec::new() },
        ..Default::default()
    }
}

fn left_out(d: &Distances) -> Report {
    // those past the limit and past the rim are said also when there are none
    let always = |why: Why| matches!(why, Why::Far | Why::Outside);
    let text = |why: Why| match why {
        Why::Far => format!("{} of {} m", why_text(why), plain(d.options.most)),
        _ => why_text(why).to_string(),
    };
    let rows = Why::ALL.into_iter().zip(d.left).filter(|(why, n)| *n > 0 || always(*why)).map(|(why, n)| vec![text(why), n.to_string()]);
    Report { title: "Points without a distance".into(), columns: vec![Column::new("Why", Align::Left), Column::new("Points", Align::Right)], rows: rows.collect(), ..Default::default() }
}

/// The report as text, and its tables as CSV under each other.
pub fn write(outcome: &Outcome, distances: &Distances, painted: &Painted, head: &Header) -> (String, String) {
    let mut parts = vec![summary(outcome, distances, painted, head), colours(distances, painted)];
    if !outcome.classes.is_empty() {
        parts.push(by_class(outcome, &head.names));
    }
    parts.push(left_out(distances));
    let texts: Vec<String> = parts.iter().map(text).collect();
    // The CSV writer writes the table only: the head goes on top of it.
    let row = |name: &str, value: &str| vec![name.to_string(), value.to_string(), String::new(), String::new(), String::new(), String::new()];
    let head = parts[0].header.iter().map(|(name, value)| row(name, value));
    parts[0].rows = head.chain(parts[0].rows.clone()).chain(parts[0].notes.iter().map(|n| row("Note", n))).collect();
    let tables: Vec<String> = parts.iter().map(|p| format!("# {}\r\n{}", p.title, csv(p))).collect();
    (texts.join("\n\n"), tables.join("\r\n"))
}
