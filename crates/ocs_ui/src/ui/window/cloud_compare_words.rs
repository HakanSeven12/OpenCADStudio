//! What the Compare Cloud with Surface window says, in the user's language.

use crate::modules::civil::cloud_align::run::Stage;
use crate::modules::civil::cloud_compare::legend::share;
use crate::modules::civil::cloud_compare::run::{Extreme, Numbers, Objects, Painted};
use crate::modules::civil::cloud_compare::objects::{kind, short, Chosen, Listed};
use crate::modules::civil::cloud_compare::settings::{Field, Wrong};
use crate::modules::civil::cutfill::bands::Side;
use ocs_cloud_align::compare::{Way, Why};

/// A number without the zeros nobody typed.
pub fn plain(value: f64, places: usize) -> String {
    let text = format!("{value:.places$}");
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_string() } else { text }
}

/// A count of points, its thousands apart.
pub fn count(n: usize) -> String {
    let digits = n.to_string();
    let first = digits.len() % 3;
    let groups = digits.as_bytes()[first..].chunks(3).map(|g| String::from_utf8_lossy(g).into_owned());
    let head = (first > 0).then(|| digits[..first].to_string());
    head.into_iter().chain(groups).collect::<Vec<_>>().join("\u{a0}")
}

/// The usual name of a LAS class; the others are the user's to name.
pub fn usual_class(class: u8) -> Option<String> {
    Some(match class {
        0 => crate::tr!("cloud-compare", "class-0"),
        1 => crate::tr!("cloud-compare", "class-1"),
        2 => crate::tr!("cloud-compare", "class-2"),
        3 => crate::tr!("cloud-compare", "class-3"),
        4 => crate::tr!("cloud-compare", "class-4"),
        5 => crate::tr!("cloud-compare", "class-5"),
        6 => crate::tr!("cloud-compare", "class-6"),
        7 => crate::tr!("cloud-compare", "class-7"),
        9 => crate::tr!("cloud-compare", "class-9"),
        10 => crate::tr!("cloud-compare", "class-10"),
        11 => crate::tr!("cloud-compare", "class-11"),
        17 => crate::tr!("cloud-compare", "class-17"),
        18 => crate::tr!("cloud-compare", "class-18"),
        _ => return None,
    })
}

pub fn stage_text(stage: Stage) -> String {
    match stage {
        Stage::Reading => crate::tr!("cloud-compare", "stage-reading"),
        Stage::Preparing => crate::tr!("cloud-compare", "stage-preparing"),
        _ => crate::tr!("cloud-compare", "stage-measuring"),
    }
}

/// `objects` here and below: the cloud is compared with IFC objects.
pub fn way_text(way: Way, objects: bool) -> String {
    match way {
        Way::Square if objects => crate::tr!("cloud-compare", "way-nearest"),
        Way::Square => crate::tr!("cloud-compare", "way-square"),
        Way::AlongNormal => crate::tr!("cloud-compare", "way-normal"),
        Way::Height => crate::tr!("cloud-compare", "way-height"),
    }
}

pub fn way_hint(way: Way, objects: bool) -> String {
    match way {
        Way::Square if objects => crate::tr!("cloud-compare", "way-nearest-hint"),
        Way::Height if objects => crate::tr!("cloud-compare", "way-height-objects-hint"),
        Way::Square => crate::tr!("cloud-compare", "way-square-hint"),
        Way::AlongNormal => crate::tr!("cloud-compare", "way-normal-hint"),
        Way::Height => crate::tr!("cloud-compare", "way-height-hint"),
    }
}

pub fn side_text(side: Side, objects: bool) -> String {
    match side {
        Side::Cut if objects => crate::tr!("cloud-compare", "side-outside"),
        Side::Fill if objects => crate::tr!("cloud-compare", "side-inside"),
        Side::Cut => crate::tr!("cloud-compare", "side-above"),
        Side::Within => crate::tr!("cloud-compare", "side-within"),
        Side::Fill => crate::tr!("cloud-compare", "side-below"),
    }
}

pub fn field_text(field: Field, objects: bool) -> String {
    match field {
        Field::ToleranceAbove if objects => crate::tr!("cloud-compare", "field-tolerance-outside"),
        Field::ToleranceBelow if objects => crate::tr!("cloud-compare", "field-tolerance-inside"),
        Field::LimitsAbove if objects => crate::tr!("cloud-compare", "field-limits-outside"),
        Field::LimitsBelow if objects => crate::tr!("cloud-compare", "field-limits-inside"),
        Field::Most => crate::tr!("cloud-compare", "field-most"),
        Field::Angle => crate::tr!("cloud-compare", "field-angle"),
        Field::Radius => crate::tr!("cloud-compare", "field-radius"),
        Field::Spacing => crate::tr!("cloud-compare", "field-spacing"),
        Field::MeanRadius => crate::tr!("cloud-compare", "field-mean-radius"),
        Field::LeastPlaces => crate::tr!("cloud-compare", "field-places"),
        Field::Thickness => crate::tr!("cloud-compare", "field-thickness"),
        Field::Breadth => crate::tr!("cloud-compare", "field-breadth"),
        Field::ToleranceAbove => crate::tr!("cloud-compare", "field-tolerance-above"),
        Field::ToleranceBelow => crate::tr!("cloud-compare", "field-tolerance-below"),
        Field::LimitsAbove => crate::tr!("cloud-compare", "field-limits-above"),
        Field::LimitsBelow => crate::tr!("cloud-compare", "field-limits-below"),
        Field::Step => crate::tr!("cloud-compare", "field-step"),
        Field::Decimals => crate::tr!("cloud-compare", "field-decimals"),
        Field::TextHeight => crate::tr!("cloud-compare", "field-text-height"),
    }
}

pub fn wrong_text(wrong: Wrong, objects: bool) -> String {
    let field_text = |field: Field| field_text(field, objects);
    match wrong {
        Wrong::Missing(field) => crate::tr!("cloud-compare", "wrong-missing", field = field_text(field)),
        Wrong::Number(field) => crate::tr!("cloud-compare", "wrong-number", field = field_text(field)),
        Wrong::Limits(field) => crate::tr!("cloud-compare", "wrong-limits", field = field_text(field)),
        Wrong::TooMany(field) => crate::tr!("cloud-compare", "wrong-many", field = field_text(field)),
        Wrong::SmallStep => crate::tr!("cloud-compare", "wrong-step"),
        Wrong::Crowded(field) => crate::tr!("cloud-compare", "wrong-crowded", field = field_text(field)),
    }
}

pub fn left_text(why: Why, n: usize, objects: bool) -> String {
    let n = count(n);
    match why {
        Why::Outside if objects => crate::tr!("cloud-compare", "left-no-object", count = n),
        Why::LooksAway if objects => crate::tr!("cloud-compare", "left-face-away", count = n),
        Why::NotShown => crate::tr!("cloud-compare", "left-hidden", count = n),
        Why::Far => crate::tr!("cloud-compare", "left-far", count = n),
        Why::Outside => crate::tr!("cloud-compare", "left-outside", count = n),
        Why::TooFew => crate::tr!("cloud-compare", "left-few", count = n),
        Why::NotFlat => crate::tr!("cloud-compare", "left-not-flat", count = n),
        Why::OnALine => crate::tr!("cloud-compare", "left-line", count = n),
        Why::LooksAway => crate::tr!("cloud-compare", "left-away", count = n),
    }
}

/// The points without a distance, a line for each reason there is.
pub fn left_lines(left: &[usize; Why::ALL.len()], objects: bool) -> Vec<String> {
    Why::ALL.into_iter().zip(left).filter(|(_, n)| **n > 0).map(|(why, n)| left_text(why, *n, objects)).collect()
}

/// The numbers of a comparison, a line each.
pub fn number_lines(p: &Painted, n: &Numbers) -> Vec<String> {
    let unit = p.unit();
    let with = |distance: f64| format!("{} {unit}", p.text(distance));
    let place = |e: &Extreme| e.at.map(|v| format!("{v:.3}")).join(", ");
    let spread = with(n.spread);
    let mut lines = vec![
        crate::tr!("cloud-compare", "measured", count = count(n.count), share = share(p.sides()[1], n.count)),
        crate::tr!("cloud-compare", "mean", mean = with(n.mean), spread = spread.trim_start_matches('+')),
    ];
    if p.objects {
        let [outside, inside] = n.farthest();
        lines.extend(outside.map(|e| crate::tr!("cloud-compare", "farthest-outside", distance = with(e.distance), at = place(&e))));
        lines.extend(inside.map(|e| crate::tr!("cloud-compare", "farthest-inside", distance = with(e.distance), at = place(&e))));
    } else {
        lines.push(crate::tr!("cloud-compare", "highest", distance = with(n.highest.distance), at = place(&n.highest)));
        lines.push(crate::tr!("cloud-compare", "lowest", distance = with(n.lowest.distance), at = place(&n.lowest)));
    }
    lines
}

/// The most objects the window lists; the report has them all.
const MOST_OBJECTS: usize = 30;

/// A line for each object, the one with the least within the tolerance first
/// and those not scanned last.
pub fn object_lines(p: &Painted, of: &Objects) -> Vec<String> {
    let unit = p.unit();
    let mut scanned: Vec<(f64, String)> = Vec::new();
    let mut rest = Vec::new();
    for ((o, n), within) in of.each().zip(&p.within) {
        let name = object_name(&o.object);
        match n {
            Some(n) => {
                let said = crate::tr!("cloud-compare", "object-line", name = name, mean = format!("{} {unit}", p.text(n.mean)), share = share(*within, n.count), count = count(n.count));
                scanned.push((*within as f64 / n.count as f64, said));
            }
            None if o.empty => rest.push(crate::tr!("cloud-compare", "object-no-body", name = name)),
            None => rest.push(crate::tr!("cloud-compare", "object-not-scanned", name = name)),
        }
    }
    scanned.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut lines: Vec<String> = scanned.into_iter().map(|s| s.1).chain(rest).collect();
    let more = lines.len().saturating_sub(MOST_OBJECTS);
    lines.truncate(MOST_OBJECTS);
    if more > 0 {
        lines.push(crate::tr!("cloud-compare", "objects-rest", count = more as i64));
    }
    lines
}

/// What there is to know of the faces measured to.
pub fn object_warnings(p: &Painted, of: &Objects) -> Vec<String> {
    let all = &of.ready.objects;
    let count_of = |is: &dyn Fn(&Chosen) -> bool| all.iter().filter(|o| is(o)).count() as i64;
    let small = |metres: f64| if p.request.millimetres { format!("{:.1} mm", metres * 1000.0) } else { format!("{metres:.4} m") };
    let mut said = Vec::new();
    let open = count_of(&|o| !o.closed && !o.empty);
    if open > 0 {
        said.push(crate::tr!("cloud-compare", "warn-open", count = open));
    }
    let unsure = count_of(&|o| o.unsure > 0);
    if unsure > 0 {
        said.push(crate::tr!("cloud-compare", "warn-buried", count = unsure));
    }
    let doubt = count_of(&|o| o.doubt.is_some());
    if doubt > 0 {
        said.push(crate::tr!("cloud-compare", "warn-doubt", count = doubt));
    }
    let gap = all.iter().map(|o| o.gap).fold(0.0, f64::max);
    if gap > 0.0 {
        said.push(crate::tr!("cloud-compare", "warn-gap", gap = small(gap)));
    }
    let guess = all.iter().map(|o| o.guess).fold(0.0, f64::max);
    if guess > 0.0 {
        said.push(crate::tr!("cloud-compare", "warn-guess", count = count_of(&|o| o.guess > 0.0), gap = small(guess)));
    }
    if of.ready.missing > 0 {
        said.push(crate::tr!("cloud-compare", "warn-missing", count = of.ready.missing as i64));
    }
    said
}

/// An object in a list: its name, its type and its storey.
pub fn object_name(o: &Listed) -> String {
    let name = if o.name.trim().is_empty() { format!("#{}", o.step_id) } else { o.name.clone() };
    let storey = if o.storey.trim().is_empty() { String::new() } else { format!(", {}", o.storey) };
    format!("{name} ({}{storey})", short(kind(o)))
}
