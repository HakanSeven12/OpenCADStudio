//! What the Weed Point Cloud window says, in the user's language.

use ocs_cloud_align::weed::Rule;

use super::{Original, Told, Unfit};
use crate::modules::civil::cloud_align::run::Stage;
use crate::modules::civil::cloud_weed::run::Outcome;
use crate::modules::civil::cloud_weed::settings::{Field, Wrong};
use crate::modules::civil::pointcloud_class::Class;
use crate::scene::model::point_cloud::las::copy::Failed;

/// A number without the zeros nobody typed.
fn plain(value: f64, places: usize) -> String {
    let text = format!("{value:.places$}");
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_string() } else { text }
}

/// A count of points, its thousands apart.
pub(super) fn count(n: usize) -> String {
    let digits = n.to_string();
    let first = digits.len() % 3;
    let groups = digits.as_bytes()[first..].chunks(3).map(|g| String::from_utf8_lossy(g).into_owned());
    let head = (first > 0).then(|| digits[..first].to_string());
    head.into_iter().chain(groups).collect::<Vec<_>>().join("\u{a0}")
}

pub fn stage_text(stage: Stage) -> String {
    match stage {
        Stage::Reading => crate::tr!("cloud-weed", "stage-reading"),
        Stage::Preparing => crate::tr!("cloud-weed", "stage-weeding"),
        Stage::Fitting => crate::tr!("cloud-weed", "stage-writing"),
    }
}

pub fn field_text(field: Field) -> String {
    match field {
        Field::Spacing => crate::tr!("cloud-weed", "field-spacing"),
        Field::EdgeSpacing => crate::tr!("cloud-weed", "field-edge"),
        Field::Radius => crate::tr!("cloud-weed", "field-radius"),
        Field::Flat => crate::tr!("cloud-weed", "field-flat"),
    }
}

pub fn wrong_text(wrong: Wrong) -> String {
    match wrong {
        Wrong::Missing(field) => crate::tr!("cloud-weed", "wrong-missing", field = field_text(field)),
        Wrong::Number(field) => crate::tr!("cloud-weed", "wrong-number", field = field_text(field)),
        Wrong::NotFiner => crate::tr!("cloud-weed", "wrong-finer"),
    }
}

pub fn unfit_text(unfit: Unfit) -> String {
    match unfit {
        Unfit::Missing => crate::tr!("cloud-weed", "missing"),
        Unfit::NotLas => crate::tr!("cloud-weed", "not-las"),
    }
}

/// What is done with a class; with one spacing it is just weeded.
pub fn rule_text(rule: Rule, edges: bool) -> String {
    match rule {
        Rule::LeftOut => crate::tr!("cloud-weed", "rule-out"),
        _ if !edges => crate::tr!("cloud-weed", "rule-weeded"),
        Rule::Edges => crate::tr!("cloud-weed", "rule-edges"),
        Rule::Coarse => crate::tr!("cloud-weed", "rule-coarse"),
        Rule::Fine => crate::tr!("cloud-weed", "rule-fine"),
    }
}

pub fn original_text(original: Original) -> String {
    match original {
        Original::Keep => crate::tr!("cloud-weed", "original-keep"),
        Original::Hide => crate::tr!("cloud-weed", "original-hide"),
        Original::Detach => crate::tr!("cloud-weed", "original-detach"),
    }
}

/// The number of a class with its name.
pub fn class_text(class: u8) -> String {
    let name = match Class::from_u8(class) {
        Some(Class::Unclassified) => crate::t!("not classified"),
        Some(Class::Ground) => crate::t!("ground"),
        Some(Class::Low) => crate::t!("low vegetation"),
        Some(Class::Medium) => crate::t!("medium vegetation"),
        Some(Class::High) => crate::t!("high vegetation"),
        Some(Class::Building) => crate::t!("building"),
        Some(Class::LowNoise) => crate::t!("low noise"),
        Some(Class::HighNoise) => crate::t!("high noise"),
        None => return crate::tf!("class {}", class).into_owned(),
    };
    format!("{class}  {name}")
}

pub fn failed_text(why: &Failed) -> String {
    match why {
        Failed::Stopped => crate::tr!("cloud-weed", "cancelled"),
        Failed::Unread => crate::tr!("cloud-weed", "unread"),
        Failed::TooMany => crate::tr!("cloud-weed", "too-many"),
        Failed::Itself => crate::tr!("cloud-weed", "itself"),
        Failed::Exists => crate::tr!("cloud-weed", "exists"),
        Failed::Io(why) if why.kind() == std::io::ErrorKind::StorageFull => crate::tr!("cloud-weed", "disk-full"),
        Failed::Io(why) => crate::tr!("cloud-weed", "io", why = why.to_string()),
    }
}

/// A length in metres as the window shows lengths.
fn length(metres: f64, millimetres: bool) -> String {
    if millimetres { format!("{} mm", plain(metres * 1000.0, 1)) } else { format!("{} m", plain(metres, 4)) }
}

/// A share with a decimal where there is little of it.
fn share(part: usize, whole: u64) -> String {
    let share = part as f64 / whole.max(1) as f64 * 100.0;
    if share < 10.0 { format!("{share:.1}") } else { format!("{share:.0}") }
}

/// What a run came to.
pub fn told(o: &Outcome, millimetres: bool) -> Told {
    let w = &o.weeded;
    let kept = w.kept.len();
    let (mut lines, mut warnings) = (Vec::new(), Vec::new());
    if o.every {
        lines.push(crate::tr!("cloud-weed", "told-every", count = count(kept)));
        if o.classes_written {
            lines.push(crate::tr!("cloud-weed", "told-classes"));
        }
        if o.newer {
            lines.push(crate::tr!("cloud-weed", "told-newer"));
        }
        lines.push(crate::tr!("cloud-weed", "told-file", file = o.to.display().to_string()));
        if o.unseen > 0 {
            warnings.push(crate::tr!("cloud-weed", "told-unseen-kept", count = count(o.unseen)));
        }
        return Told { every: true, lines, warnings };
    }
    lines.push(crate::tr!("cloud-weed", "told-points", before = count(o.before as usize), after = count(kept), share = share(kept, o.before)));
    if let Some(closest) = w.closest {
        lines.push(crate::tr!("cloud-weed", "told-closest", closest = length(closest, millimetres)));
    }
    lines.push(match w.typical {
        Some(typical) => crate::tr!("cloud-weed", "told-typical", typical = length(typical, millimetres)),
        None => crate::tr!("cloud-weed", "told-sparse"),
    });
    if let Some((before, after)) = w.density {
        lines.push(crate::tr!("cloud-weed", "told-density", before = count(before.round() as usize), after = count(after.round() as usize)));
    }
    if w.at_edges > 0 {
        lines.push(crate::tr!("cloud-weed", "told-edges", count = count(w.at_edges), share = format!("{:.0}", w.not_flat * 100.0)));
    }
    if w.left_out > 0 {
        lines.push(crate::tr!("cloud-weed", "told-left", count = count(w.left_out)));
    }
    if o.withheld > 0 {
        lines.push(crate::tr!("cloud-weed", "told-withheld", count = count(o.withheld)));
    }
    if o.classes_written {
        lines.push(crate::tr!("cloud-weed", "told-classes"));
    }
    if o.newer {
        lines.push(crate::tr!("cloud-weed", "told-newer"));
    }
    lines.push(crate::tr!("cloud-weed", "told-file", file = o.to.display().to_string()));
    if o.unseen > 0 {
        warnings.push(crate::tr!("cloud-weed", "told-unseen", count = count(o.unseen)));
    }
    if w.not_flat > 0.5 {
        warnings.push(crate::tr!("cloud-weed", "told-not-flat"));
    }
    Told { every: false, lines, warnings }
}
