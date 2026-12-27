//! The report of an adjustment, as text and as CSV with the same tables. In
//! English, as the conformance reports are.

use ocs_cloud_align::adjust::{PairRefusal, PairUse};
use ocs_cloud_align::math::Vec3;
use ocs_survey::conform::{csv, text, Align, Column, Report};

use super::run::Outcome;
use super::settings::{Setting, NOT_USED, OWN};
use super::{Care, PairWord};
use crate::modules::civil::cloud_align::settings::{Unit, SETTINGS};

/// What the head of the report says beside the numbers.
#[derive(Clone, Debug, Default)]
pub struct Header {
    pub date: String,
    pub drawing: String,
    /// Whether the drawing has the clouds where this adjustment puts them.
    pub accepted: bool,
}

/// A number with so many decimals, and never "-0".
fn rounded(value: f64, decimals: usize) -> String {
    let said = format!("{value:.decimals$}");
    if said.trim_start_matches('-').chars().all(|c| c == '0' || c == '.') { said.trim_start_matches('-').to_string() } else { said }
}

fn mm(metres: f64) -> String {
    rounded(metres * 1000.0, 1)
}

/// An accuracy: never shown as nothing.
fn sd(metres: f64) -> String {
    format!("{:.1}", (metres * 1000.0).max(0.1))
}

fn degrees(radians: f64) -> String {
    rounded(radians.to_degrees(), 4)
}

fn columns(names: &[(&str, Align)]) -> Vec<Column> {
    names.iter().map(|(name, align)| Column::new(name, *align)).collect()
}

fn shift(v: Vec3) -> [String; 3] {
    v.to_array().map(mm)
}

fn word(word: PairWord) -> String {
    match word {
        PairWord::LeftOut => "left out".into(),
        PairWord::Disagrees => "DISAGREES".into(),
        PairWord::ShouldFit => "DOES NOT FIT".into(),
        PairWord::NoLink => "no link".into(),
        PairWord::HangsLoose => "hangs on nothing fixed".into(),
        PairWord::Elsewhere(away) => format!("fits better {away:.2} m away"),
        PairWord::Several(places) => format!("fits at {places} places"),
        PairWord::Loose => "loose".into(),
        PairWord::Weak => "weak".into(),
        PairWord::Unchecked => "not checked".into(),
        PairWord::Good => "good".into(),
    }
}

/// The directions nothing holds, in a few words.
fn loose(list: &[ocs_cloud_align::fine_fit::WeakDirection]) -> String {
    let one = |w: &ocs_cloud_align::fine_fit::WeakDirection| {
        let line = match w.direction.z.abs() > 0.7 * w.direction.norm() {
            true => "up".to_string(),
            false => format!("bearing {:.0}", w.bearing().to_degrees()),
        };
        if w.slide {
            format!("slides along {line} (+-{} mm)", mm(w.accuracy))
        } else {
            format!("turns about {line} (+-{} deg)", degrees(w.accuracy))
        }
    };
    list.iter().map(one).collect::<Vec<_>>().join("; ")
}

use Align::{Left as L, Right as R};

fn stations(o: &Outcome) -> Report {
    let rows = o.adjusted.stations.iter().enumerate().map(|(k, s)| {
        let fixed = o.job.members[k].body.is_none();
        let said = match () {
            () if fixed => "fixed".to_string(),
            () if !s.held => "hangs on nothing fixed, not moved".to_string(),
            () => {
                let mut said = vec![if s.checked { "checked" } else { "NOT CHECKED" }.to_string()];
                if !s.loose.is_empty() {
                    said.push(format!("LOOSE: {}", loose(&s.loose)));
                }
                if o.station_care(k) == Care::Bad {
                    said.push("LOOK AT THIS CLOUD".to_string());
                }
                said.join(", ")
            }
        };
        let [e, n, h] = shift(s.shift);
        let known = s.accuracy.map(|a| [sd(a.shift[0]), sd(a.shift[1]), sd(a.shift[2]), degrees(a.turn[2].max(1e-6))]);
        let [se, sn, sh, st] = known.unwrap_or_else(|| std::array::from_fn(|_| String::new()));
        let body = o.job.members[k].body.map_or(String::new(), |b| (b + 1).to_string());
        vec![o.name(k).to_string(), body, e, n, h, degrees(s.turn.x), degrees(s.turn.y), degrees(s.turn.z), mm(s.moved), se, sn, sh, st, said]
    });
    Report {
        title: "Clouds".into(),
        header: vec![("Moves".into(), "of the middle of the cloud, in mm; turns about east, north and up in degrees".into())],
        rows: rows.collect(),
        columns: columns(&[
            ("Cloud", L), ("Moves with", R), ("dE", R), ("dN", R), ("dH", R), ("Turn E", R), ("Turn N", R), ("Heading", R),
            ("Moved", R), ("+-E", R), ("+-N", R), ("+-H", R), ("+-Heading", R), ("State", L),
        ]),
        notes: vec!["Clouds with the same number under \"Moves with\" moved as one piece.".into()],
        ..Default::default()
    }
}

fn pairs(o: &Outcome) -> Report {
    let rows = o.adjusted.pairs.iter().map(|p| {
        let fit = &o.fits[p.fit];
        let link = fit.outcome.as_ref().ok();
        let used = match p.role {
            PairUse::Adjusted => "yes",
            PairUse::Inside => "check",
            _ => "no",
        };
        let of = |v: Option<f64>| v.map_or(String::new(), mm);
        let mut said = vec![word(o.pair_word(p))];
        if let Some(link) = link.filter(|l| !l.loose.is_empty()) {
            said.push(loose(&link.loose));
        }
        if let Err(why) = &fit.outcome {
            said.push(match why {
                PairRefusal::Fit(reason) => reason.to_string(),
                PairRefusal::StillMoving { moved, .. } => format!("had not settled, last step {} mm", mm(*moved)),
            });
        }
        vec![
            o.name(p.a).to_string(),
            o.name(p.b).to_string(),
            used.to_string(),
            of(link.map(|_| p.before)),
            of(link.map(|_| p.after)),
            of(link.map(|l| l.rms)),
            of(p.misfit.map(|m| m.rms)),
            p.misfit.map_or(String::new(), |m| format!("{:.0}", m.overlap_share * 100.0)),
            if link.is_some() { format!("{:.0}", p.checked * 100.0) } else { String::new() },
            said.join(": "),
        ]
    });
    Report {
        title: "Pairs".into(),
        header: vec![
            ("Apart".into(), "how far the pair lies from its own best fit, in mm, before and after the adjustment".into()),
            ("Misses".into(), "root mean square of the points, in mm, at the best fit of the pair alone and after".into()),
            ("Checked".into(), "how much of the pair the others check, in %".into()),
        ],
        rows: rows.collect(),
        columns: columns(&[
            ("Cloud A", L), ("Cloud B", L), ("Used", L), ("Apart before", R), ("Apart after", R), ("Misses alone", R),
            ("Misses after", R), ("Overlap %", R), ("Checked %", R), ("State", L),
        ]),
        ..Default::default()
    }
}

/// The clouds a loop goes round, in order.
pub fn round(o: &Outcome, pairs: &[usize]) -> Vec<usize> {
    let ends: Vec<[usize; 2]> = pairs.iter().map(|p| [o.adjusted.pairs[*p].a, o.adjusted.pairs[*p].b]).collect();
    let body = |s: usize| o.job.members[s].body;
    let Some(first) = ends.first() else { return Vec::new() };
    let second = ends.get(1).unwrap_or(first);
    // it leaves the first pair where the second one starts
    let mut at = if second.iter().any(|s| body(*s) == body(first[1])) { body(first[0]) } else { body(first[1]) };
    let mut out: Vec<usize> = Vec::new();
    for [a, b] in ends {
        let (from, to) = if body(a) == at { (a, b) } else { (b, a) };
        for s in [from, to] {
            if !out.contains(&s) {
                out.push(s);
            }
        }
        at = body(to);
    }
    out
}

fn loops(o: &Outcome) -> Report {
    let rows = o.adjusted.loops.iter().map(|l| {
        let names: Vec<&str> = round(o, &l.pairs).into_iter().map(|s| o.name(s)).collect();
        let [e, n, h] = shift(l.shift);
        let said = match (l.disagrees, l.loose) {
            (true, _) => "DOES NOT CLOSE",
            (false, true) => "closes; a direction is loose and not in it",
            _ => "closes",
        };
        vec![names.join(" - "), e, n, h, mm(l.shift.norm()), degrees(l.turn.z), format!("{:.1}", l.ratio), said.to_string()]
    });
    Report {
        title: "Loops".into(),
        header: vec![("Closure".into(), "in mm and degrees; Ratio: against what was to be expected, about 1 or less is good".into())],
        rows: rows.collect(),
        columns: columns(&[("Round", L), ("E", R), ("N", R), ("H", R), ("Total", R), ("Heading", R), ("Ratio", R), ("State", L)]),
        ..Default::default()
    }
}

fn targets(o: &Outcome) -> Report {
    let rows = o.job.targets.iter().zip(&o.adjusted.marks).map(|(t, m)| {
        let cloud = o.job.members.iter().position(|c| c.handle == t.cloud).map_or("", |k| o.name(k));
        let ([be, bn, bh], [ae, an, ah]) = (shift(m.before), shift(m.after));
        let used = if t.used { "yes" } else { "check" };
        let known = t.known.to_array().map(|v| format!("{v:.4}"));
        let [e, n, h] = known;
        let said = if m.disagrees { "DISAGREES" } else { "good" };
        vec![t.name.clone(), cloud.to_string(), used.into(), e, n, h, be, bn, bh, ae, an, ah, mm(m.after.norm()), said.into()]
    });
    Report {
        title: "Targets".into(),
        header: vec![("Misses".into(), "where the target lies less where it belongs, in mm".into())],
        rows: rows.collect(),
        columns: columns(&[
            ("Target", L), ("Cloud", L), ("Used", L), ("East", R), ("North", R), ("Height", R), ("Before E", R), ("Before N", R),
            ("Before H", R), ("After E", R), ("After N", R), ("After H", R), ("Total", R), ("State", L),
        ]),
        ..Default::default()
    }
}

/// The name of a setting as its words in the code.
fn plain(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn settings(o: &Outcome) -> Report {
    let row = |part: &str, name: String, setting: Setting, unit: Unit| vec![part.to_string(), plain(&name), o.job.settings.get(setting).to_string(), unit.symbol().to_string()];
    let own = OWN.iter().map(|(s, unit, _)| row("adjustment", format!("{s:?}"), Setting::Own(*s), *unit));
    let fit = SETTINGS.iter().filter(|(s, _, _)| !NOT_USED.contains(s)).map(|(s, unit, _)| row("fit of a pair", format!("{s:?}"), Setting::Fit(*s), *unit));
    Report {
        title: "Settings".into(),
        rows: own.chain(fit).collect(),
        columns: columns(&[("Part", L), ("Setting", L), ("Value", R), ("Unit", L)]),
        ..Default::default()
    }
}

/// What the adjustment says of itself in words.
pub fn remarks(o: &Outcome) -> Vec<String> {
    let mut out = Vec::new();
    let a = &o.adjusted;
    let pair = |p: &usize| format!("{} - {}", o.name(a.pairs[*p].a), o.name(a.pairs[*p].b));
    let list = |names: Vec<String>| names.join("; ");
    if o.care() == Care::Good {
        out.push("Everything agrees.".to_string());
    }
    match a.suspects.pairs.as_slice() {
        [] => {}
        [one] => out.push(format!("The likely mistake is the pair {}: without it the rest agrees.", pair(one))),
        many => out.push(format!("One of these pairs is likely wrong; the clouds do not show which: {}.", list(many.iter().map(pair).collect()))),
    }
    if !a.suspects.marks.is_empty() {
        let names = a.suspects.marks.iter().map(|m| o.job.targets[*m].name.clone()).collect();
        out.push(format!("Without one of these targets the rest agrees: {}.", list(names)));
    }
    if !a.suspects.stations.is_empty() {
        let names = a.suspects.stations.iter().map(|s| o.name(*s).to_string()).collect();
        out.push(format!("No single pair explains it. Without one of these clouds the rest agrees: {}.", list(names)));
    }
    if !a.suspects.inside.is_empty() {
        let names = a.suspects.inside.iter().map(|s| o.name(*s).to_string()).collect();
        out.push(format!("These clouds do not lie to the others of their group, or to the other fixed clouds, as their points say: {}.", list(names)));
    }
    let which = |odd: &dyn Fn(usize) -> bool| (0..a.stations.len()).filter(|s| odd(*s)).map(|s| o.name(s).to_string()).collect::<Vec<_>>();
    let unchecked = which(&|s| a.stations[s].held && !a.stations[s].checked);
    if !unchecked.is_empty() {
        out.push(format!("Not checked by a loop or a target, so a mistake there would not show: {}.", list(unchecked)));
    }
    let loose = which(&|s| !a.stations[s].loose.is_empty());
    if !loose.is_empty() {
        out.push(format!("Not held in every direction: {}.", list(loose)));
    }
    if !o.job.look_elsewhere {
        out.push("Other places where a pair fits as well were not looked for.".to_string());
    }
    out
}

/// The report as text and as CSV.
pub fn write(o: &Outcome, header: &Header) -> (String, String) {
    let a = &o.adjusted;
    let count = |role: PairUse| a.pairs.iter().filter(|p| p.role == role).count();
    let level = if o.job.level_held { "held: no cloud was tilted" } else { "free" };
    let head: Vec<(&str, String)> = vec![
        ("Date", header.date.clone()),
        ("Drawing", header.drawing.clone()),
        ("State", if header.accepted { "accepted: the clouds of the drawing lie as adjusted here" } else { "NOT accepted: the drawing does not have these places" }.into()),
        ("Clouds", format!("{}, of which {} fixed", a.stations.len(), o.job.members.iter().filter(|m| m.body.is_none()).count())),
        ("Pairs", format!("{} adjusted, {} inside groups or between fixed clouds, {} left out", count(PairUse::Adjusted), count(PairUse::Inside), count(PairUse::LeftOut))),
        ("Level", level.into()),
        ("Scale", "every cloud kept its own".into()),
        ("Measured more often than needed", format!("{:.0} times", a.redundancy)),
        ("Misses against expected", a.spread.map_or("nothing is measured twice".into(), |s| format!("{s:.2}, the accuracies have it in them when it is over 1"))),
    ];
    let title = "Adjustment of point clouds";
    let mut out = format!("{title}\n{}\n\n", "=".repeat(title.len()));
    let width = head.iter().map(|(label, _)| label.len()).max().unwrap_or(0);
    let mut table = String::new();
    for (label, value) in &head {
        out.push_str(&format!("{label:<width$} : {value}\n"));
    }
    out.push('\n');
    let remarks = remarks(o);
    for line in &remarks {
        out.push_str(&format!("* {line}\n"));
    }
    let heading = Report {
        rows: head.iter().map(|(l, v)| vec![l.to_string(), v.clone()]).chain(remarks.into_iter().map(|r| vec!["Remark".into(), r])).collect(),
        columns: columns(&[("Item", L), ("Value", L)]),
        ..Default::default()
    };
    table.push_str(&csv(&heading));
    for part in [stations(o), pairs(o), loops(o), targets(o), settings(o)] {
        if part.rows.is_empty() {
            continue;
        }
        out.push_str("\n\n");
        out.push_str(&text(&part));
        table.push_str(&format!("\r\n# {}\r\n", part.title));
        table.push_str(&csv(&part));
    }
    (out, table)
}
