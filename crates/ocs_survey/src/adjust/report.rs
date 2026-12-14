//! The adjustment report, laid out like Trimble Business Center's network
//! adjustment report: the settings and statistics first, then the held
//! points, the adjusted coordinates with their errors and error ellipses,
//! and every observation with its residual. Flagged observations come
//! first in their own table, each with its station, target and controller
//! record, so the bad shot can be found in the field file.
//!
//! [`text`] gives plain text, [`html`] a self-contained HTML page in which
//! every section has a "What does this mean?" explanation, hidden until
//! clicked.

use super::{Adjustment, Datum, Hold, Kind, Network, ObservationResult, Source};
use std::fmt::Write;

/// An angle as degrees, minutes and seconds (`306°23'55.9"`).
pub fn dms(radians: f64) -> String {
    let negative = radians < 0.0;
    let tenths = (radians.abs().to_degrees() * 36_000.0).round() as u64;
    let (d, rest) = (tenths / 36_000, tenths % 36_000);
    let (m, s) = (rest / 600, rest % 600);
    format!(
        "{}{d}°{m:02}'{:02}.{}\"",
        if negative { "-" } else { "" },
        s / 10,
        s % 10
    )
}

fn seconds(radians: f64) -> String {
    format!("{:.2}\"", radians.to_degrees() * 3600.0)
}

fn hold(h: Hold) -> String {
    match h {
        Hold::Free => String::new(),
        Hold::Fixed => "Fixed".into(),
        Hold::Weighted(sd) => format!("{sd:.4}"),
    }
}

fn opt(v: Option<f64>, digits: usize) -> String {
    v.map_or_else(|| "?".into(), |v| format!("{v:.digits$}"))
}

// The explanations shown on click in the HTML report.

const HELP_STATISTICS: &str = "\
<p>The adjustment finds the coordinates that fit all the observations best, giving each \
observation the weight its standard error says it deserves. These figures say how well \
everything fits together.</p>\
<p><b>Degrees of freedom</b>: how many observations there are beyond the minimum needed to \
fix the points (observations − unknowns, plus the datum defect for a free network). Only \
these extra observations can check anything: with none, there is nothing to test.</p>\
<p><b>Network reference factor</b>: √(vᵀPv / degrees of freedom), the size of the residuals \
compared with what the standard errors promised. <b>1.00 is ideal</b>. Well above 1 (say \
1.5): the observations are worse than their standard errors claim, or one is a blunder. Well \
below 1 (say 0.5): the standard errors are too pessimistic. Either way, adjust the a priori \
scalars or find the bad shot, then run again.</p>\
<p><b>Chi square test</b>: asks whether the reference factor is far enough from 1 to mean \
something, given the degrees of freedom. <b>Passed</b>: the observations agree with their \
standard errors. <b>Failed</b>: they do not; look at the observation statistics and the \
flagged observations before trusting the coordinates.</p>\
<p><b>Critical tau value</b>: the limit for a single observation's standardized residual \
(Pope's tau test, at 1% significance as in Trimble Business Center, allowing for how many observations are tested). \
An observation beyond it fails the tau test and is flagged as a probable blunder.</p>\
<p><b>Errors shown</b>: scaled by the reference factor means the coordinate errors are \
grown or shrunk by how well the network actually fitted, not just by the a priori \
standard errors.</p>";

const HELP_GROUPS: &str = "\
<p>The fit of each kind of observation on its own: horizontal directions, zenith angles, \
slope distances, GNSS vectors.</p>\
<p><b>Count</b>: how many of that kind were used. <b>Redundancy number</b>: how much of the \
network's checking they carry (their share of the degrees of freedom).</p>\
<p><b>Reference factor</b>: as the network reference factor, for this kind alone. This is \
where to tune the a priori scalars: if the distances show 1.6 and the angles 0.9, the \
distances' standard errors are too small. Raise that kind's scalar (multiply it by the \
reference factor) and adjust again, until every kind is near 1.</p>";

const HELP_CONTROL: &str = "\
<p>The points held, and how. <b>Fixed</b>: the point cannot move at all; the adjustment \
bends the observations to fit it. A number: the point is held with that standard deviation \
(m), so it can move a little if the observations insist.</p>\
<p>A <b>minimally constrained</b> (free) adjustment holds only what is needed to place the \
network (one point and one azimuth, or inner constraints): the observations are tested \
against each other alone, with no control to blame. Run it first. A <b>fully constrained</b> \
adjustment then holds all the control: if its reference factor jumps, the control does not \
fit the observations (a disturbed mark, a wrong control coordinate).</p>";

const HELP_AZIMUTH: &str = "\
<p>Bearings held. With one point held, holding the bearing to a second point fixes the \
network's rotation: the minimally constrained adjustment Trimble Business Center makes. \
The residual should be zero; the azimuth's own standard error is tiny on purpose.</p>";

const HELP_COORDINATES: &str = "\
<p>The adjusted coordinates of every point. <b>Error</b>: the standard deviation (one sigma, \
m) of that coordinate after the adjustment: about two chances in three the true value is \
within it. A fixed point has no error (it was not adjusted).</p>\
<p><b>Shift</b>: how far the adjustment moved the point from its starting (controller) \
coordinates. Large shifts on a point measured once mean the controller's coordinates were \
off; large shifts in a minimally constrained adjustment can also be the network as a whole \
moving to its datum.</p>";

const HELP_ELLIPSES: &str = "\
<p>The horizontal error of each point as an ellipse at the confidence level shown: the true \
position is inside it with that probability (95% means 19 times in 20). <b>Semi-major \
axis</b>: its longest radius, in the direction of the <b>azimuth</b> (from grid north). \
<b>Semi-minor axis</b>: its shortest. A long thin ellipse means the point is well fixed one \
way and weakly the other: typically a point seen from one side only, or along a single \
line. <b>Elevation</b>: the vertical error at the same confidence.</p>";

const HELP_FLAGGED: &str = "\
<p>The observations most likely to be blunders: their standardized residual is beyond the \
critical tau value. Use the <b>From</b>, <b>To</b> and <b>Record</b> columns (and <b>File</b>, when \
the network joins several field files) to find the \
shot in the field file (the record is the controller's record id).</p>\
<p>Look at the worst one first: a wrong target height, the wrong prism, a mis-named point, \
a knocked tripod. Fix or remove that one observation and adjust again, one at a time: a \
single blunder spreads into its neighbours' residuals, and they often clear once it is \
gone.</p>";

const HELP_OBSERVATIONS: &str = "\
<p>Every observation after the adjustment. <b>Observed</b>: the value measured (directions \
and zenith angles to face 1, distances corrected for prism constant and atmosphere). \
<b>Residual</b>: adjusted minus observed, how much the adjustment had to change it. \
<b>A priori σ</b>: the standard error it was given (instrument precision, centring and \
height errors, times the scalar).</p>\
<p><b>Standardized residual</b>: the residual divided by its own standard deviation (and by \
the reference factor), so all kinds can be compared on one scale. Up to about 2 is normal; \
beyond the critical tau value the observation is flagged.</p>\
<p>An observation that nothing else checks (a single shot to a point) always has a zero \
residual and no standardized residual: the adjustment cannot test it. Measure such points \
twice if they matter.</p>";

/// One row of the observation tables.
struct Row {
    from: String,
    to: String,
    file: String,
    record: String,
    what: String,
    observed: String,
    residual: String,
    sd: String,
    standardized: String,
    flagged: bool,
}

fn rows(network: &Network, a: &Adjustment) -> Vec<Row> {
    a.observations
        .iter()
        .map(|r: &ObservationResult| {
            let value = |x: f64| {
                if r.angular {
                    dms(x)
                } else {
                    format!("{x:.4}")
                }
            };
            let small = |x: f64| {
                if r.angular {
                    seconds(x)
                } else {
                    format!("{x:.4}")
                }
            };
            let (from, to, file, record, what) = match r.source {
                Source::Observation { index, component } => {
                    let o = &network.observations[index];
                    let what = match &o.kind {
                        Kind::Vector { .. } => {
                            format!("{} Δ{}", o.kind.label(), ["E", "N", "U"][component])
                        }
                        Kind::Angle { backsight, .. } => {
                            format!("{} from {backsight}", o.kind.label())
                        }
                        k => k.label().to_string(),
                    };
                    (
                        o.from.clone(),
                        o.to.clone(),
                        o.file.clone().unwrap_or_default(),
                        o.record.clone().unwrap_or_default(),
                        what,
                    )
                }
                Source::Control { point, component } => {
                    let name = a.points[point].name.clone();
                    (
                        name.clone(),
                        name,
                        String::new(),
                        String::new(),
                        format!("Control {}", ["east", "north", "elevation"][component]),
                    )
                }
            };
            Row {
                from,
                to,
                file,
                record,
                what,
                observed: value(r.observed),
                residual: small(r.residual),
                sd: small(r.sd),
                standardized: opt(r.tau, 2),
                flagged: r.flagged,
            }
        })
        .collect()
}

/// A section of the report: a title, an explanation, column headings and
/// rows.
struct Table {
    title: String,
    note: Option<String>,
    help: &'static str,
    head: Vec<&'static str>,
    body: Vec<Vec<String>>,
}

fn tables(network: &Network, a: &Adjustment) -> (Vec<(String, String)>, Vec<Table>) {
    let level = format!("{:.0}%", a.confidence * 100.0);
    let summary = vec![
        ("Adjustment".to_string(), a.dimension.label().to_string()),
        (
            "Datum".into(),
            match a.datum {
                Datum::Constrained => {
                    if network
                        .observations
                        .iter()
                        .any(|o| matches!(o.kind, Kind::Azimuth { .. }))
                    {
                        "held points and azimuths".into()
                    } else {
                        "held points".into()
                    }
                }
                Datum::Free { defect } => format!(
                    "minimally constrained, free network (inner constraints, defect {defect})"
                ),
            },
        ),
        ("Number of iterations".into(), a.iterations.to_string()),
        (
            "Converged".into(),
            if a.converged { "yes" } else { "NO" }.into(),
        ),
        ("Observations (equations)".into(), a.equations.to_string()),
        ("Unknowns".into(), a.unknowns.to_string()),
        ("Degrees of freedom".into(), a.dof.to_string()),
        (
            "Network reference factor".into(),
            format!("{:.2}", a.reference_factor),
        ),
        (
            format!("Chi square test ({level})"),
            match a.chi_square {
                Some(c) => format!(
                    "{} (vᵀPv {:.3}, bounds {:.3} to {:.3})",
                    if c.passed { "Passed" } else { "Failed" },
                    a.vtpv,
                    c.lower,
                    c.upper
                ),
                None => "no degrees of freedom".into(),
            },
        ),
        ("Critical tau value".into(), opt(a.tau_critical, 2)),
        (
            "Observations failing the tau test".into(),
            a.flagged().count().to_string(),
        ),
        (
            "Errors shown".into(),
            format!(
                "{} ({level} for ellipses and elevation errors, one sigma otherwise)",
                if a.scaled {
                    "scaled by the reference factor"
                } else {
                    "a priori"
                }
            ),
        ),
    ];

    let mut out = vec![Table {
        title: "Observation statistics".into(),
        note: None,
        help: HELP_GROUPS,
        head: vec!["Kind", "Count", "Redundancy number", "Reference factor"],
        body: a
            .groups
            .iter()
            .map(|g| {
                vec![
                    g.label.to_string(),
                    g.count.to_string(),
                    format!("{:.2}", g.redundancy),
                    opt(g.reference_factor, 2),
                ]
            })
            .collect(),
    }];
    out.push(Table {
        title: "Control point constraints".into(),
        note: Some("Weighted points show their standard deviation (m).".into()),
        help: HELP_CONTROL,
        head: vec!["Point", "East σ", "North σ", "Elevation σ"],
        body: a
            .points
            .iter()
            .filter(|p| p.horizontal != Hold::Free || p.vertical != Hold::Free)
            .map(|p| {
                vec![
                    p.name.clone(),
                    hold(p.horizontal),
                    hold(p.horizontal),
                    hold(p.vertical),
                ]
            })
            .collect(),
    });
    let azimuths: Vec<Vec<String>> = network
        .observations
        .iter()
        .enumerate()
        .filter_map(|(i, o)| match o.kind {
            Kind::Azimuth { value } => {
                let r = a.observations.iter().find(|r| {
                    r.source
                        == Source::Observation {
                            index: i,
                            component: 0,
                        }
                })?;
                Some(vec![
                    o.from.clone(),
                    o.to.clone(),
                    dms(value),
                    seconds(r.residual),
                    seconds(o.sd),
                ])
            }
            _ => None,
        })
        .collect();
    if !azimuths.is_empty() {
        out.push(Table {
            title: "Azimuth constraints".into(),
            note: None,
            help: HELP_AZIMUTH,
            head: vec!["From", "To", "Azimuth", "Residual", "Azimuth σ"],
            body: azimuths,
        });
    }
    out.push(Table {
        title: "Adjusted grid coordinates".into(),
        note: Some("Metres; shift is adjusted minus starting coordinates.".into()),
        help: HELP_COORDINATES,
        head: vec![
            "Point",
            "Easting",
            "Error",
            "Northing",
            "Error",
            "Elevation",
            "Error",
            "Shift E",
            "Shift N",
            "Shift Elev",
            "Constraint",
        ],
        body: a
            .points
            .iter()
            .map(|p| {
                let mut c = String::new();
                if p.horizontal != Hold::Free {
                    c.push_str("EN");
                }
                if p.vertical != Hold::Free {
                    c.push('e');
                }
                vec![
                    p.name.clone(),
                    format!("{:.4}", p.east),
                    opt(p.sd_east, 4),
                    format!("{:.4}", p.north),
                    opt(p.sd_north, 4),
                    format!("{:.4}", p.elevation),
                    opt(p.sd_elevation, 4),
                    format!("{:.4}", p.d_east),
                    format!("{:.4}", p.d_north),
                    format!("{:.4}", p.d_elevation),
                    c,
                ]
            })
            .collect(),
    });
    out.push(Table {
        title: format!("Error ellipse components ({level})"),
        note: None,
        help: HELP_ELLIPSES,
        head: vec![
            "Point",
            "Semi-major axis",
            "Semi-minor axis",
            "Azimuth",
            "Elevation",
        ],
        body: a
            .points
            .iter()
            .filter(|p| p.ellipse.is_some() || p.height_error.is_some())
            .map(|p| {
                vec![
                    p.name.clone(),
                    opt(p.ellipse.map(|e| e.semi_major), 4),
                    opt(p.ellipse.map(|e| e.semi_minor), 4),
                    p.ellipse
                        .map_or_else(|| "?".into(), |e| format!("{:.0}°", e.azimuth.to_degrees())),
                    opt(p.height_error, 4),
                ]
            })
            .collect(),
    });
    let all = rows(network, a);
    // A network joined from several field files names each record's file.
    let files = network.observations.iter().any(|o| o.file.is_some());
    let mut head = vec![
        "From",
        "To",
        "Record",
        "Observation",
        "Observed",
        "Residual",
        "A priori σ",
        "Standardized residual",
        "Flag",
    ];
    if files {
        head.insert(2, "File");
    }
    let line = |r: &Row| {
        let mut v = vec![
            r.from.clone(),
            r.to.clone(),
            r.record.clone(),
            r.what.clone(),
            r.observed.clone(),
            r.residual.clone(),
            r.sd.clone(),
            r.standardized.clone(),
            if r.flagged {
                "FAIL".into()
            } else {
                String::new()
            },
        ];
        if files {
            v.insert(2, r.file.clone());
        }
        v
    };
    out.push(Table {
        title: "Flagged observations".into(),
        note: Some(
            "Standardized residual beyond the critical tau value: probable blunders.".into(),
        ),
        help: HELP_FLAGGED,
        head: head.clone(),
        body: all.iter().filter(|r| r.flagged).map(line).collect(),
    });
    out.push(Table {
        title: "Adjusted observations".into(),
        note: Some(
            "Residual = adjusted minus observed; angles in seconds, lengths in metres.".into(),
        ),
        help: HELP_OBSERVATIONS,
        head,
        body: all.iter().map(line).collect(),
    });
    (summary, out)
}

/// The report as plain text.
pub fn text(network: &Network, a: &Adjustment) -> String {
    let (summary, tables) = tables(network, a);
    let mut s = String::from("Network Adjustment Report\n=========================\n\n");
    s.push_str("Adjustment statistics\n---------------------\n");
    let width = summary
        .iter()
        .map(|(k, _)| k.chars().count())
        .max()
        .unwrap_or(0);
    for (k, v) in &summary {
        let _ = writeln!(s, "{k:<width$}  {v}");
    }
    for t in &tables {
        let _ = write!(
            s,
            "\n{}\n{}\n",
            t.title,
            "-".repeat(t.title.chars().count())
        );
        if let Some(n) = &t.note {
            let _ = writeln!(s, "{n}");
        }
        if t.body.is_empty() {
            s.push_str("(none)\n");
            continue;
        }
        let mut widths: Vec<usize> = t.head.iter().map(|h| h.chars().count()).collect();
        for row in &t.body {
            for (w, c) in widths.iter_mut().zip(row) {
                *w = (*w).max(c.chars().count());
            }
        }
        let cells = |row: Vec<&str>| {
            row.iter()
                .zip(&widths)
                .map(|(c, w)| format!("{c:<w$}"))
                .collect::<Vec<_>>()
                .join("  ")
                .trim_end()
                .to_string()
        };
        let _ = writeln!(s, "{}", cells(t.head.clone()));
        for row in &t.body {
            let _ = writeln!(s, "{}", cells(row.iter().map(String::as_str).collect()));
        }
    }
    s
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A "What does this mean?" line that opens the explanation when clicked.
fn help(s: &mut String, text: &str) {
    let _ = writeln!(
        s,
        "<details class=\"help\"><summary>What does this mean?</summary>\
         <div>{text}</div></details>"
    );
}

/// The report as a self-contained HTML page. Each section has an
/// explanation of what it shows and what it means for the adjustment,
/// hidden until its "What does this mean?" line is clicked (no scripts).
pub fn html(network: &Network, a: &Adjustment) -> String {
    let (summary, tables) = tables(network, a);
    let mut s = String::from(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\">\
         <title>Network Adjustment Report</title><style>\
         body{font-family:sans-serif;font-size:13px;margin:2em}\
         table{border-collapse:collapse;margin-bottom:1.5em}\
         th,td{border:1px solid #bbb;padding:2px 8px;text-align:right}\
         th{background:#eee}td:first-child,th:first-child{text-align:left}         table.summary td{text-align:left}\
         tr.fail td{background:#fdd}h2{font-size:15px;margin-top:1.5em}\
         p.note{color:#555;margin:0 0 .4em}\
         details.help{margin:0 0 .6em;max-width:60em}\
         details.help summary{cursor:pointer;color:#1a5fb4}\
         details.help div{background:#f4f8fd;border-left:3px solid #1a5fb4;\
         padding:.2em 1em;margin-top:.3em}</style></head><body>\n\
         <h1>Network Adjustment Report</h1>\n<h2>Adjustment statistics</h2>\n",
    );
    help(&mut s, HELP_STATISTICS);
    s.push_str("<table class=\"summary\">\n");
    for (k, v) in &summary {
        let _ = writeln!(s, "<tr><td>{}</td><td>{}</td></tr>", escape(k), escape(v));
    }
    s.push_str("</table>\n");
    for t in &tables {
        let _ = writeln!(s, "<h2>{}</h2>", escape(&t.title));
        help(&mut s, t.help);
        if let Some(n) = &t.note {
            let _ = writeln!(s, "<p class=\"note\">{}</p>", escape(n));
        }
        if t.body.is_empty() {
            s.push_str("<p>(none)</p>\n");
            continue;
        }
        s.push_str("<table>\n<tr>");
        for h in &t.head {
            let _ = write!(s, "<th>{}</th>", escape(h));
        }
        s.push_str("</tr>\n");
        for row in &t.body {
            let fail = row.last().is_some_and(|c| c == "FAIL");
            s.push_str(if fail { "<tr class=\"fail\">" } else { "<tr>" });
            for c in row {
                let _ = write!(s, "<td>{}</td>", escape(c));
            }
            s.push_str("</tr>\n");
        }
        s.push_str("</table>\n");
    }
    s.push_str("</body></html>\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dms_rounds_to_a_tenth_of_a_second() {
        let a = (306.0 + 23.0 / 60.0 + 55.94 / 3600.0_f64).to_radians();
        assert_eq!(dms(a), "306°23'55.9\"");
        assert_eq!(dms((59.999_99_f64).to_radians()), "60°00'00.0\"");
        assert_eq!(dms(-(1.0_f64 / 3600.0).to_radians()), "-0°00'01.0\"");
    }
}
