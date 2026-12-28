//! What the Compare Cloud with Surface window says, in the user's language.

use crate::modules::civil::cloud_align::run::Stage;
use crate::modules::civil::cloud_compare::legend::share;
use crate::modules::civil::cloud_compare::run::{Extreme, Numbers, Painted};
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
        _ => crate::tr!("cloud-compare", "stage-measuring"),
    }
}

pub fn way_text(way: Way) -> String {
    match way {
        Way::Square => crate::tr!("cloud-compare", "way-square"),
        Way::AlongNormal => crate::tr!("cloud-compare", "way-normal"),
        Way::Height => crate::tr!("cloud-compare", "way-height"),
    }
}

pub fn way_hint(way: Way) -> String {
    match way {
        Way::Square => crate::tr!("cloud-compare", "way-square-hint"),
        Way::AlongNormal => crate::tr!("cloud-compare", "way-normal-hint"),
        Way::Height => crate::tr!("cloud-compare", "way-height-hint"),
    }
}

pub fn side_text(side: Side) -> String {
    match side {
        Side::Cut => crate::tr!("cloud-compare", "side-above"),
        Side::Within => crate::tr!("cloud-compare", "side-within"),
        Side::Fill => crate::tr!("cloud-compare", "side-below"),
    }
}

pub fn field_text(field: Field) -> String {
    match field {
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

pub fn wrong_text(wrong: Wrong) -> String {
    match wrong {
        Wrong::Missing(field) => crate::tr!("cloud-compare", "wrong-missing", field = field_text(field)),
        Wrong::Number(field) => crate::tr!("cloud-compare", "wrong-number", field = field_text(field)),
        Wrong::Limits(field) => crate::tr!("cloud-compare", "wrong-limits", field = field_text(field)),
        Wrong::TooMany(field) => crate::tr!("cloud-compare", "wrong-many", field = field_text(field)),
        Wrong::SmallStep => crate::tr!("cloud-compare", "wrong-step"),
        Wrong::Crowded(field) => crate::tr!("cloud-compare", "wrong-crowded", field = field_text(field)),
    }
}

pub fn left_text(why: Why, n: usize) -> String {
    let n = count(n);
    match why {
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
pub fn left_lines(left: &[usize; Why::ALL.len()]) -> Vec<String> {
    Why::ALL.into_iter().zip(left).filter(|(_, n)| **n > 0).map(|(why, n)| left_text(why, *n)).collect()
}

/// The numbers of a comparison, a line each.
pub fn number_lines(p: &Painted, n: &Numbers) -> Vec<String> {
    let unit = p.unit();
    let with = |distance: f64| format!("{} {unit}", p.text(distance));
    let place = |e: &Extreme| e.at.map(|v| format!("{v:.3}")).join(", ");
    let spread = with(n.spread);
    vec![
        crate::tr!("cloud-compare", "measured", count = count(n.count), share = share(p.sides()[1], n.count)),
        crate::tr!("cloud-compare", "mean", mean = with(n.mean), spread = spread.trim_start_matches('+')),
        crate::tr!("cloud-compare", "highest", distance = with(n.highest.distance), at = place(&n.highest)),
        crate::tr!("cloud-compare", "lowest", distance = with(n.lowest.distance), at = place(&n.lowest)),
    ]
}
