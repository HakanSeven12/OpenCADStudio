//! The report of a comparison, as text and as CSV with the same tables. In
//! English, as the conformance reports are.

use std::collections::BTreeMap;

use ocs_cloud_align::compare::{Way, Why};
use ocs_survey::conform::{csv, text, Align, Column, Report};

use super::objects::{kind, short, Chosen};
use super::legend::{classes_text, share, side_text, way_text};
use super::run::{Distances, Extreme, Objects, Outcome, Painted};
use ocs_cloud_align::bodies::TOUCH;
use super::settings::{class_text, usual_name};

/// What the head of the report says beside the numbers.
#[derive(Clone, Debug, Default)]
pub struct Header {
    pub date: String,
    pub drawing: String,
    /// The surface, the IFC file or the cloud changed after the comparison.
    pub outdated: bool,
    /// The user's names of classes.
    pub names: BTreeMap<u8, String>,
}

pub fn why_text(why: Why, objects: bool) -> &'static str {
    match why {
        Why::Outside if objects => "no object in that direction",
        Why::LooksAway if objects => "the face there looks another way",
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
    let objects = painted.objects;
    let mut header: Vec<(String, String)> = Vec::new();
    let mut say = |name: &str, value: String| header.push((name.to_string(), value));
    say("Date", head.date.clone());
    say("Drawing", head.drawing.clone());
    say("Point cloud", outcome.view.name.clone());
    match d.design.objects() {
        None => say("Surface", d.design.title()),
        Some(o) => {
            say("IFC file", o.files.join(", "));
            say("IFC objects", o.ready.objects.len().to_string());
        }
    }
    let compared = match (outcome.classes.is_empty(), &outcome.only) {
        (true, None) => "all: the cloud has no classes, so cars and plants are in it".to_string(),
        (true, Some(only)) => {
            let only: Vec<String> = only.iter().map(|c| class_text(*c, &head.names)).collect();
            format!("all: {} was chosen, but the cloud has no classes", only.join(", "))
        }
        _ => classes_text(outcome, &head.names).unwrap_or_else(|| "all".to_string()),
    };
    say("Classes compared", compared);
    say("Measured", way_text(o.way, objects).to_string());
    say("Greatest distance", format!("{} m", plain(o.most)));
    say("Tolerance", format!("{} {}, {} {}, in {unit}", painted.text(painted.request.tolerance_down), if objects { "outside" } else { "above" }, painted.text(-painted.request.tolerance_up), if objects { "inside" } else { "below" }));
    if let Some(angle) = o.facing {
        say(if objects { "Face may look away by" } else { "Surface may look away by" }, format!("{} degrees", plain(angle.to_degrees())));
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
        row(if objects { "Outside by more than the tolerance" } else { "Above the tolerance" }, above.to_string(), "", None);
        row(if objects { "Inside by more than the tolerance" } else { "Below the tolerance" }, below.to_string(), "", None);
        row("Mean", painted.text(n.mean), unit, None);
        row("Spread (standard deviation)", painted.text(n.spread).trim_start_matches('+').to_string(), unit, None);
        if objects {
            for (what, far) in ["Farthest outside", "Farthest inside"].into_iter().zip(n.farthest()) {
                match far {
                    Some(far) => row(what, painted.text(far.distance), unit, Some(far)),
                    None => row(what, "none".to_string(), "", None),
                }
            }
        } else {
            row("Highest above", painted.text(n.highest.distance), unit, Some(n.highest));
            row("Lowest below", painted.text(n.lowest.distance), unit, Some(n.lowest));
        }
    }
    let signs = if objects {
        "Plus: the cloud is outside the object, so there is too much material. Minus: it is inside, so material is missing. Shares are of the points measured."
    } else {
        "Plus: the cloud is above the surface. Minus: it is below. Shares are of the points measured."
    };
    let mut notes = vec![signs.to_string()];
    if let Some(of) = d.design.objects() {
        notes.extend(object_notes(of, d, painted));
    }
    if outcome.in_file > outcome.points as u64 {
        notes.push(format!("From a part of the points: {} of the {} in the file were read.", outcome.points, outcome.in_file));
    }
    if head.outdated {
        notes.push(format!("OUT OF DATE: the {} or the point cloud was changed after this comparison.", if objects { "IFC file" } else { "surface" }));
    }
    let column = |name: &str, align| Column::new(name, align);
    Report {
        title: if objects { "Point cloud compared with IFC objects" } else { "Point cloud compared with a surface" }.into(),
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
        vec![r.text, side_text(r.side, painted.objects).to_string(), format!("{red:02X}{green:02X}{blue:02X}"), points, part]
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

/// What the user has to know of the faces that were measured to.
fn object_notes(of: &Objects, d: &Distances, painted: &Painted) -> Vec<String> {
    let mut notes = Vec::new();
    let all = &of.ready.objects;
    let names = |some: Vec<&Chosen>| -> String {
        const MOST: usize = 20;
        let more = some.len().saturating_sub(MOST);
        let mut said: Vec<String> = some.iter().take(MOST).map(|o| called(o)).collect();
        if more > 0 {
            said.push(format!("and {more} more"));
        }
        said.join("; ")
    };
    let which = |is: &dyn Fn(&Chosen) -> bool| all.iter().filter(|o| is(o)).collect::<Vec<_>>();
    // one more place than the distances: these are small beside them
    let small = |metres: f64| if painted.request.millimetres { format!("{:.1} mm", metres * 1000.0) } else { format!("{metres:.4} m") };
    if d.options.facing.is_none() {
        notes.push("Normals were not used: the front and the back of a thin object cannot be told apart, and a point goes to the nearest face.".to_string());
    }
    if d.options.way == Way::Height {
        notes.push("Height differences say nothing of walls and other upright faces.".to_string());
    }
    let buried: f64 = all.iter().map(|o| o.buried).sum();
    if buried > 0.0 {
        notes.push(format!("Left out: {buried:.2} square metres of faces that lie on or in another of the chosen objects, or less than {} from it. Nobody can scan them.", small(TOUCH)));
    }
    let open = which(&|o| !o.closed && !o.empty);
    if !open.is_empty() {
        notes.push(format!("NOT CLOSED, so without an inside: {}. Plus and minus are by the side their faces look to, and faces buried in them are not left out.", names(open)));
    }
    let unsure = which(&|o| o.unsure > 0);
    if !unsure.is_empty() {
        notes.push(format!("BURIED FACES MAY BE LEFT IN, there is too much on them to tell: {}.", names(unsure)));
    }
    let doubt = which(&|o| o.doubt.is_some());
    if !doubt.is_empty() {
        notes.push(format!("SHAPE IN DOUBT, an opening or a part may not be as the file means it: {}.", names(doubt)));
    }
    let gap = all.iter().map(|o| o.gap).fold(0.0, f64::max);
    if gap > 0.0 {
        notes.push(format!("Round faces are measured as flat pieces: they are at most {} off the true curve.", small(gap)));
    }
    let guess = all.iter().map(|o| o.guess).fold(0.0, f64::max);
    if guess > 0.0 {
        notes.push(format!("LOOK ROUND, but the file does not say their radius: {}. If they are, the flat pieces are up to about {} off the true curve.", names(which(&|o| o.guess > 0.0)), small(guess)));
    }
    let empty = which(&|o| o.empty);
    if !empty.is_empty() {
        notes.push(format!("NO BODY in the file, so not compared: {}.", names(empty)));
    }
    if of.ready.missing > 0 {
        notes.push(format!("{} of the objects chosen one by one are not in the file any more.", of.ready.missing));
    }
    notes
}

/// An object in the words of the notes.
fn called(o: &Chosen) -> String {
    let name = if o.object.name.trim().is_empty() { format!("#{}", o.object.step_id) } else { o.object.name.clone() };
    format!("{} {name}", short(kind(&o.object)))
}

/// A row for each object, those of one type together.
fn objects_table(of: &Objects, painted: &Painted) -> Report {
    let mut order: Vec<usize> = (0..of.numbers.len()).collect();
    order.sort_by_key(|k| {
        let o = &of.ready.objects[*k];
        (o.file.clone(), kind(&o.object).to_string(), o.object.storey.clone(), o.object.name.clone(), o.object.step_id)
    });
    let row = |k: usize| {
        let o = &of.ready.objects[k];
        let mut row = vec![o.object.name.clone(), short(kind(&o.object)).to_string(), o.object.storey.clone()];
        match &of.numbers[k] {
            Some(n) => {
                let [outside, inside] = n.farthest().map(|far| far.map_or_else(String::new, |far| painted.text(far.distance)));
                row.extend([
                    n.count.to_string(),
                    share(painted.within[k], n.count),
                    painted.text(n.mean),
                    painted.text(n.spread).trim_start_matches('+').to_string(),
                    outside,
                    inside,
                    String::new(),
                ]);
            }
            None => {
                row.push("0".to_string());
                row.extend(std::iter::repeat_n(String::new(), 5));
                row.push(if o.empty { "no body in the file" } else { "not scanned" }.to_string());
            }
        }
        row.push(o.object.global_id.clone().unwrap_or_else(|| format!("#{}", o.object.step_id)));
        if of.files.len() > 1 {
            row.push(o.file.clone());
        }
        row
    };
    let unit = painted.unit();
    let mut columns = vec![
        Column::new("Name", Align::Left),
        Column::new("Type", Align::Left),
        Column::new("Storey", Align::Left),
        Column::new("Points", Align::Right),
        Column::new("Within %", Align::Right),
        Column::new(&format!("Mean ({unit})"), Align::Right),
        Column::new(&format!("Spread ({unit})"), Align::Right),
        Column::new(&format!("Farthest outside ({unit})"), Align::Right),
        Column::new(&format!("Farthest inside ({unit})"), Align::Right),
        Column::new("Remark", Align::Left),
        Column::new("GlobalId", Align::Left),
    ];
    if of.files.len() > 1 {
        columns.push(Column::new("File", Align::Left));
    }
    Report { title: "Objects".into(), columns, rows: order.into_iter().map(row).collect(), ..Default::default() }
}

fn left_out(d: &Distances) -> Report {
    // those past the limit and past the rim are said also when there are none
    let objects = d.design.objects().is_some();
    let always = |why: Why| matches!(why, Why::Far) || (why == Why::Outside && !(objects && d.options.way == Way::Square));
    let text = |why: Why| match why {
        Why::Far => format!("{} of {} m", why_text(why, objects), plain(d.options.most)),
        _ => why_text(why, objects).to_string(),
    };
    let rows = Why::ALL.into_iter().zip(d.left).filter(|(why, n)| *n > 0 || always(*why)).map(|(why, n)| vec![text(why), n.to_string()]);
    Report { title: "Points without a distance".into(), columns: vec![Column::new("Why", Align::Left), Column::new("Points", Align::Right)], rows: rows.collect(), ..Default::default() }
}

/// The report as text, and its tables as CSV under each other.
pub fn write(outcome: &Outcome, distances: &Distances, painted: &Painted, head: &Header) -> (String, String) {
    let mut parts = vec![summary(outcome, distances, painted, head)];
    parts.extend(distances.design.objects().map(|of| objects_table(of, painted)));
    parts.push(colours(distances, painted));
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
