//! SECTIONSHEETS's command line (the panel builds the same line) and what
//! it draws: the cross sections along an alignment on sheets of paper, one
//! layout per sheet, numbered "SHEET 3 OF 26" (`super::sections::sheet`).
//!
//! `SECTIONSHEETS ALIGNMENT "<name>"
//! SURFACE "<name>" COLOUR <n> [LABEL "<row name>"] [DRAWN YES|NO] [ROW YES|NO] [CORNERS YES|NO]
//! [STRINGS YES|NO] [STRINGLAYERS "<layer,layer>"] [SURFACE ..]
//! [STRINGTEXT NAME|DESCRIPTION STRINGPLACE TABLE|SECTION STRINGCOLUMNS NO|YES|ONLY [STRINGCHECK <d>]]
//! [PIPES YES|NO] [BODIES YES|NO] [SERVICE "<layer,layer>" DIAMETER <d> LEVEL TOP|CENTRE|INVERT ..]
//! [FROM "<surface>" TO "<surface>"] [CROSSFALL "<surface>" STEEP <%> SLOPEDECIMALS <n>]
//! (INTERVAL <d> [START <ch>] [END <ch>] | GROUP "<sample line group>")
//! [KEYPOINTS YES|NO] [EXTRA <ch,ch,..>] [GAP <d>] [LEFT <d>] [RIGHT <d>]
//! SCALE <n> EXAGGERATION <n> COLUMNS <n> CENTRE <mm> [TABLE <d>] [MERGE <d>]
//! DECIMALS <n> TEXT <mm> DATUM <d> PAPER <w>,<h> MARGIN <mm> TITLEHEIGHT <mm>
//! [TITLE "<text>"] [NOTE "<text>"] [NOTEAT <ch> "<text>" ..] [BLOCK "<title block>"]
//! [FIRST <n>] [TOTAL <n>] [NAME "<set>"]`
//!
//! `SECTIONSHEETS REBUILD "<set>"` makes the set again with the settings it
//! was made with, kept in the drawing on the sheets themselves.
//! `SECTIONSHEETS CANCEL` stops a set being worked out in the background
//! (when IFC objects and bodies are cut).
//!
//! Every size is typed: what is needed and not typed is said. The sheets are
//! layouts named `<set> 01`, `<set> 02` .., each holding its sections drawn
//! on the paper itself, so the usual Print and Publish commands print them,
//! all in one PDF.

use document::entities::{Insert, LwPolyline, Text, TextHorizontalAlignment};
use document::types::{Color, Vector2, Vector3};
use document::EntityType;

use super::conform::{number, words};
use super::section_volumes::{list, not_negative, positive, yes, Request as Stations, Stations as From};
use super::sections::job::Pair;
use super::sections::sheet::layout::Sheet;
use super::sections::sheet::marks::Said;
use super::sections::sheet::{Align, Kind, Spec, StringColumns, StringPlace, StringText, Strings, Style};

pub const NAME: &str = "SECTIONSHEETS";

/// The XDATA application that marks what a run drew.
pub const APP: &str = "OCS_SECTIONSHEETS";

pub const LAYER_FRAME: &str = "SECTION-SHEET-FRAME";
pub const LAYER_LINES: &str = "SECTION-SHEET-LINES";
pub const LAYER_TABLE: &str = "SECTION-SHEET-TABLE";
pub const LAYER_TEXT: &str = "SECTION-SHEET-TEXT";
pub const LAYER_CROSSINGS: &str = "SECTION-SHEET-CROSSINGS";

/// The most sheets a run makes.
pub const MOST_SHEETS: usize = 2_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// The alignment, the stations and the widths, as SECTIONVOLUMES reads
    /// them; its pair is the cut and fill row's.
    pub stations: Stations,
    pub spec: Spec,
    pub title: String,
    pub block: Option<String>,
    /// A note under the section at each of these chainages (as read on
    /// the alignment).
    pub notes: Vec<(f64, String)>,
    /// The pipes of the drawing's pipe networks are drawn where they cross.
    pub pipes: bool,
    /// The IFC objects and the bodies of the drawing are drawn where they
    /// cross.
    pub bodies: bool,
    /// Lines on layers drawn as round services.
    pub services: Vec<Service>,
}

/// Lines on `layers` drawn as services `diameter` across, their level the
/// service's `level`: top, centre or invert.
#[derive(Clone, Debug, PartialEq)]
pub struct Service {
    pub layers: Vec<String>,
    pub diameter: f64,
    pub level: Said,
}

fn said_word(s: Said) -> &'static str {
    match s {
        Said::Top => "TOP",
        Said::Centre => "CENTRE",
        Said::Invert => "INVERT",
    }
}

/// `a,b,c` as names, blanks left out.
pub fn names(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|n| !n.is_empty()).map(str::to_string).collect()
}

/// What the command line asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Make(Box<Request>),
    Rebuild(String),
    /// Stop the set being worked out.
    Cancel,
}

impl Request {
    /// The set's name: its layouts are named after it.
    pub fn set_name(&self) -> String {
        self.stations.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| format!("{} sheets", self.stations.alignment))
    }

    /// The surfaces to cut, each once.
    pub fn surfaces(&self) -> Vec<String> {
        self.spec.styles.iter().map(|s| s.name.clone()).collect()
    }

    /// The command line that makes this request (what the panel runs, and
    /// what is kept for REBUILD).
    pub fn line(&self) -> String {
        let quote = |s: &str| format!("\"{s}\"");
        let yn = |b: bool| if b { "YES" } else { "NO" };
        let r = &self.stations;
        let s = &self.spec;
        let mut out = vec![NAME.to_string(), "ALIGNMENT".into(), quote(&r.alignment)];
        for st in &s.styles {
            let mut surface = format!("SURFACE {} COLOUR {}", quote(&st.name), st.colour);
            if let Some(label) = st.label.as_ref().filter(|l| !l.trim().is_empty()) {
                surface.push_str(&format!(" LABEL {}", quote(label)));
            }
            surface.push_str(&format!(" DRAWN {} ROW {} CORNERS {}", yn(st.drawn), yn(st.row), yn(st.corners)));
            if st.strings {
                surface.push_str(" STRINGS YES");
            }
            if !st.string_layers.is_empty() {
                surface.push_str(&format!(" STRINGLAYERS {}", quote(&st.string_layers.join(","))));
            }
            out.push(surface);
        }
        if let Some(st) = &s.strings {
            let text = match st.text {
                StringText::Name => "NAME",
                StringText::Description => "DESCRIPTION",
            };
            let place = match st.place {
                StringPlace::Table => "TABLE",
                StringPlace::Section => "SECTION",
            };
            let columns = match st.columns {
                StringColumns::No => "NO",
                StringColumns::Yes => "YES",
                StringColumns::Only => "ONLY",
            };
            out.push(format!("STRINGTEXT {text} STRINGPLACE {place} STRINGCOLUMNS {columns}"));
            out.extend(st.check.map(|c| format!("STRINGCHECK {c}")));
        }
        if self.pipes {
            out.push("PIPES YES".into());
        }
        if self.bodies {
            out.push("BODIES YES".into());
        }
        for sv in &self.services {
            out.push(format!("SERVICE {} DIAMETER {} LEVEL {}", quote(&sv.layers.join(",")), sv.diameter, said_word(sv.level)));
        }
        if let Some((base, design)) = &s.pair {
            out.push(format!("FROM {} TO {}", quote(base), quote(design)));
        }
        if let Some(c) = &s.crossfall {
            out.push(format!("CROSSFALL {} STEEP {} SLOPEDECIMALS {}", quote(c), s.steep, s.slope_decimals));
        }
        match &r.stations {
            From::Interval { interval, start, end } => {
                out.push(format!("INTERVAL {interval}"));
                out.extend(start.map(|v| format!("START {v}")));
                out.extend(end.map(|v| format!("END {v}")));
            }
            From::Group(g) => out.push(format!("GROUP {}", quote(g))),
        }
        out.push(format!("KEYPOINTS {}", yn(r.key_points)));
        if !r.extra.is_empty() {
            out.push(format!("EXTRA {}", r.extra.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")));
        }
        if r.gap > 0.0 {
            out.push(format!("GAP {}", r.gap));
        }
        out.extend(r.left.map(|v| format!("LEFT {v}")));
        out.extend(r.right.map(|v| format!("RIGHT {v}")));
        out.push(format!("SCALE {} EXAGGERATION {} COLUMNS {} CENTRE {}", s.scale, s.exaggeration, s.columns, s.centre));
        out.extend(s.interval.map(|v| format!("TABLE {v}")));
        if s.merge > 0.0 {
            out.push(format!("MERGE {}", s.merge));
        }
        out.push(format!("DECIMALS {} TEXT {} DATUM {}", s.decimals, s.text, s.datum_step));
        out.push(format!("PAPER {},{} MARGIN {} TITLEHEIGHT {}", s.paper[0], s.paper[1], s.margin, s.title_height));
        if !self.title.is_empty() {
            out.push(format!("TITLE {}", quote(&self.title)));
        }
        if !s.note.is_empty() {
            out.push(format!("NOTE {}", quote(&s.note)));
        }
        for (at, text) in &self.notes {
            out.push(format!("NOTEAT {at} {}", quote(text)));
        }
        out.extend(self.block.as_ref().map(|b| format!("BLOCK {}", quote(b))));
        out.push(format!("FIRST {}", s.first));
        out.extend(s.total.map(|t| format!("TOTAL {t}")));
        out.extend(r.name.as_ref().map(|n| format!("NAME {}", quote(n))));
        out.join(" ")
    }
}

fn whole(keyword: &str, text: &str) -> Result<usize, String> {
    text.trim().parse().map_err(|_| format!("{keyword} is a whole number, not \"{text}\"."))
}

/// Reads a SECTIONSHEETS line (its first word the command).
pub fn parse(command_text: &str) -> Result<Command, String> {
    let mut rest = words(command_text)?.into_iter().skip(1).peekable();
    if rest.peek().is_some_and(|w| w.eq_ignore_ascii_case("CANCEL")) {
        rest.next();
        if rest.next().is_some() {
            return Err("CANCEL takes nothing more.".into());
        }
        return Ok(Command::Cancel);
    }
    if rest.peek().is_some_and(|w| w.eq_ignore_ascii_case("REBUILD")) {
        rest.next();
        let name = rest.next().ok_or("REBUILD names the set of sheets.")?;
        if rest.next().is_some() {
            return Err("REBUILD takes only the name of the set.".into());
        }
        return Ok(Command::Rebuild(name));
    }
    let mut given = Given::default();
    while let Some(keyword) = rest.next() {
        given.take(&keyword, &mut rest)?;
    }
    given.finish()
}

/// The last of `list`, which the option `key` says more of; refused before
/// the first `what`.
fn current<'a, T>(list: &'a mut [T], key: &str, what: &str) -> Result<&'a mut T, String> {
    list.last_mut().ok_or_else(|| format!("{key} follows its {what}."))
}

/// The options of a SECTIONSHEETS line, as far as they are read.
#[derive(Default)]
struct Given {
    alignment: Option<String>,
    /// The surfaces, each with whether its colour was given.
    styles: Vec<(Style, bool)>,
    from: Option<String>,
    pair: Option<(String, String)>,
    crossfall: Option<String>,
    interval: Option<f64>,
    start: Option<f64>,
    end: Option<f64>,
    group: Option<String>,
    key_points: bool,
    extra: Vec<f64>,
    gap: f64,
    left: Option<f64>,
    right: Option<f64>,
    scale: Option<f64>,
    exaggeration: Option<f64>,
    columns: Option<usize>,
    centre: Option<f64>,
    table: Option<f64>,
    merge: f64,
    decimals: Option<usize>,
    slope_decimals: Option<usize>,
    text: Option<f64>,
    datum: Option<f64>,
    steep: Option<f64>,
    paper: Option<[f64; 2]>,
    margin: Option<f64>,
    title_height: Option<f64>,
    title: String,
    block: Option<String>,
    first: Option<usize>,
    total: Option<usize>,
    name: Option<String>,
    note: String,
    notes: Vec<(f64, String)>,
    pipes: bool,
    bodies: bool,
    /// Layers, diameter and level of each service.
    services: Vec<(Vec<String>, Option<f64>, Option<Said>)>,
    string_text: Option<StringText>,
    string_place: Option<StringPlace>,
    string_columns: Option<StringColumns>,
    string_check: Option<f64>,
}

impl Given {
    /// Takes the option `keyword` with its value (and what follows it) off `rest`.
    fn take(&mut self, keyword: &str, rest: &mut dyn Iterator<Item = String>) -> Result<(), String> {
        let key = keyword.to_ascii_uppercase();
        let value = rest.next().ok_or_else(|| format!("{key} needs a value."))?;
        match key.as_str() {
            "ALIGNMENT" => self.alignment = Some(value),
            "SURFACE" => {
                self.styles.push((Style { name: value, colour: 0, drawn: true, row: true, ..Style::default() }, false));
            }
            "COLOUR" | "COLOR" => {
                let (style, coloured) = current(&mut self.styles, &key, "SURFACE")?;
                let c: i16 = value.trim().parse().ok().filter(|c| (1..=255).contains(c)).ok_or("COLOUR is a colour number from 1 to 255.")?;
                style.colour = c;
                *coloured = true;
            }
            "DRAWN" => {
                let (style, _) = current(&mut self.styles, &key, "SURFACE")?;
                style.drawn = yes(&key, &value)?;
            }
            "ROW" => {
                let (style, _) = current(&mut self.styles, &key, "SURFACE")?;
                style.row = yes(&key, &value)?;
            }
            "CORNERS" => {
                let (style, _) = current(&mut self.styles, &key, "SURFACE")?;
                style.corners = yes(&key, &value)?;
            }
            "LABEL" => {
                let (style, _) = current(&mut self.styles, &key, "SURFACE")?;
                style.label = Some(value).filter(|l| !l.trim().is_empty());
            }
            "STRINGS" => {
                let (style, _) = current(&mut self.styles, &key, "SURFACE")?;
                style.strings = yes(&key, &value)?;
            }
            "STRINGLAYERS" => {
                let (style, _) = current(&mut self.styles, &key, "SURFACE")?;
                style.string_layers = names(&value);
            }
            "STRINGTEXT" => {
                self.string_text = Some(match value.to_ascii_uppercase().as_str() {
                    "NAME" => StringText::Name,
                    "DESCRIPTION" => StringText::Description,
                    _ => return Err("STRINGTEXT is NAME or DESCRIPTION.".into()),
                })
            }
            "STRINGPLACE" => {
                self.string_place = Some(match value.to_ascii_uppercase().as_str() {
                    "TABLE" => StringPlace::Table,
                    "SECTION" => StringPlace::Section,
                    _ => return Err("STRINGPLACE is TABLE or SECTION.".into()),
                })
            }
            "STRINGCOLUMNS" => {
                self.string_columns = Some(match value.to_ascii_uppercase().as_str() {
                    "NO" => StringColumns::No,
                    "YES" => StringColumns::Yes,
                    "ONLY" => StringColumns::Only,
                    _ => return Err("STRINGCOLUMNS is NO, YES or ONLY.".into()),
                })
            }
            "STRINGCHECK" => self.string_check = Some(positive(&key, &value)?),
            "PIPES" => self.pipes = yes(&key, &value)?,
            "BODIES" => self.bodies = yes(&key, &value)?,
            "SERVICE" => {
                let layers = names(&value);
                if layers.is_empty() {
                    return Err("SERVICE names the layers of its lines.".into());
                }
                self.services.push((layers, None, None));
            }
            "DIAMETER" => {
                let (_, diameter, _) = current(&mut self.services, &key, "SERVICE")?;
                *diameter = Some(positive(&key, &value)?);
            }
            "LEVEL" => {
                let (_, _, level) = current(&mut self.services, &key, "SERVICE")?;
                *level = Some(match value.to_ascii_uppercase().as_str() {
                    "TOP" => Said::Top,
                    "CENTRE" | "CENTER" => Said::Centre,
                    "INVERT" => Said::Invert,
                    _ => return Err("LEVEL is TOP, CENTRE or INVERT: which level of the service its line gives.".into()),
                });
            }
            "NOTE" => self.note = value,
            "NOTEAT" => {
                let at = number(&key, &value)?;
                let text = rest.next().ok_or("NOTEAT is a chainage and its note.")?;
                self.notes.push((at, text));
            }
            "FROM" if self.from.is_none() && self.pair.is_none() => self.from = Some(value),
            "FROM" => return Err("One FROM .. TO pair gives the cut and fill row.".into()),
            "TO" => self.pair = Some((self.from.take().ok_or("TO follows its FROM.")?, value)),
            "CROSSFALL" => self.crossfall = Some(value),
            "STEEP" => self.steep = Some(positive(&key, &value)?),
            "SLOPEDECIMALS" => self.slope_decimals = Some(value.trim().parse().ok().filter(|d| *d <= 6).ok_or("SLOPEDECIMALS is 0 to 6.")?),
            "INTERVAL" => self.interval = Some(positive(&key, &value)?),
            "START" => self.start = Some(number(&key, &value)?),
            "END" => self.end = Some(number(&key, &value)?),
            "GROUP" => self.group = Some(value),
            "KEYPOINTS" => self.key_points = yes(&key, &value)?,
            "EXTRA" => self.extra = list(&key, &value)?,
            "GAP" => self.gap = not_negative(&key, &value)?,
            "LEFT" => self.left = Some(not_negative(&key, &value)?),
            "RIGHT" => self.right = Some(not_negative(&key, &value)?),
            "SCALE" => self.scale = Some(positive(&key, &value)?),
            "EXAGGERATION" => self.exaggeration = Some(positive(&key, &value)?),
            "COLUMNS" => self.columns = Some(whole(&key, &value)?).filter(|c| *c > 0).map(Some).ok_or("COLUMNS is 1 or more.")?,
            "CENTRE" | "CENTER" => self.centre = Some(not_negative(&key, &value)?),
            "TABLE" => self.table = Some(positive(&key, &value)?),
            "MERGE" => self.merge = not_negative(&key, &value)?,
            "DECIMALS" => self.decimals = Some(value.trim().parse().ok().filter(|d| *d <= 6).ok_or("DECIMALS is 0 to 6.")?),
            "TEXT" => self.text = Some(positive(&key, &value)?),
            "DATUM" => self.datum = Some(positive(&key, &value)?),
            "PAPER" => {
                self.paper = Some(match list(&key, &value)?[..] {
                    [w, h] if w > 0.0 && h > 0.0 => [w, h],
                    _ => return Err("PAPER is width,height in millimetres.".into()),
                })
            }
            "MARGIN" => self.margin = Some(not_negative(&key, &value)?),
            "TITLEHEIGHT" => self.title_height = Some(not_negative(&key, &value)?),
            "TITLE" => self.title = value,
            "BLOCK" => self.block = Some(value),
            "FIRST" => self.first = Some(whole(&key, &value)?).filter(|f| *f > 0).map(Some).ok_or("FIRST is 1 or more.")?,
            "TOTAL" => self.total = Some(whole(&key, &value)?),
            "NAME" => self.name = Some(value),
            _ => return Err(format!("Unknown option \"{keyword}\".")),
        }
        Ok(())
    }

    /// The run the options ask for, or what is missing.
    fn finish(self) -> Result<Command, String> {
        let Given {
            alignment, styles, from, pair, crossfall, interval, start, end, group, key_points, extra, gap, left, right,
            scale, exaggeration, columns, centre, table, merge, decimals, slope_decimals, text, datum, steep, paper, margin,
            title_height, title, block, first, total, name, note, notes, pipes, bodies,
            services, string_text, string_place, string_columns, string_check,
        } = self;
        let alignment = alignment.ok_or("Name the ALIGNMENT.")?;
        if styles.is_empty() {
            return Err("Name each SURFACE to draw, with its COLOUR.".into());
        }
        if let Some((style, _)) = styles.iter().find(|(_, coloured)| !coloured) {
            return Err(format!("Give surface \"{}\" its COLOUR.", style.name));
        }
        let styles: Vec<Style> = styles.into_iter().map(|(style, _)| style).collect();
        if from.is_some() {
            return Err("FROM is followed by its TO.".into());
        }
        let stations = match (interval, group) {
            (Some(interval), None) => From::Interval { interval, start, end },
            (None, Some(group)) if start.is_none() && end.is_none() => From::Group(group),
            (None, Some(_)) => return Err("A sample line group gives the stations: START and END go with INTERVAL.".into()),
            (Some(_), Some(_)) => return Err("Give INTERVAL or GROUP, not both.".into()),
            (None, None) => return Err("Give the INTERVAL between sections, or a sample line GROUP.".into()),
        };
        if matches!(stations, From::Interval { .. }) && (left.is_none() || right.is_none()) {
            return Err("LEFT and RIGHT are the section widths.".into());
        }
        let need = |v: Option<f64>, what: &str| v.ok_or_else(|| what.to_string());
        let (steep, slope_decimals) = match crossfall {
            Some(_) => (need(steep, "STEEP is the crossfall, in percent, past which it is written 1:x.")?, slope_decimals.ok_or("SLOPEDECIMALS is how many decimals a crossfall shows.")?),
            None => (steep.unwrap_or(f64::INFINITY), slope_decimals.unwrap_or(0)),
        };
        let strings = if styles.iter().any(Style::has_strings) {
            Some(Strings {
                text: string_text.ok_or("STRINGTEXT says whether a string is written by its NAME or DESCRIPTION.")?,
                place: string_place.ok_or("STRINGPLACE says where a string's text goes: TABLE or SECTION.")?,
                columns: string_columns.ok_or("STRINGCOLUMNS says whether the table has a column at each string: NO, YES or ONLY.")?,
                check: string_check,
            })
        } else if string_text.is_some() || string_place.is_some() || string_columns.is_some() || string_check.is_some() {
            return Err("The string settings go with a surface that has strings: STRINGS YES or STRINGLAYERS.".into());
        } else {
            None
        };
        let services = services
            .into_iter()
            .map(|(layers, diameter, level)| {
                let named = layers.join(",");
                Ok(Service {
                    diameter: diameter.ok_or_else(|| format!("Give SERVICE \"{named}\" its DIAMETER."))?,
                    level: level.ok_or_else(|| format!("Give SERVICE \"{named}\" its LEVEL: TOP, CENTRE or INVERT, as its lines give it."))?,
                    layers,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let at_strings = strings.as_ref().is_some_and(|s| s.columns != StringColumns::No);
        if table.is_none() && !styles.iter().any(|s| s.corners) && !at_strings {
            return Err("Give the table's columns: TABLE <offset interval>, CORNERS YES on a surface, or both.".into());
        }
        let spec = Spec {
            paper: paper.ok_or("PAPER is the sheet's width,height in millimetres.")?,
            margin: need(margin, "MARGIN is the space round the border, in millimetres.")?,
            title_height: need(title_height, "TITLEHEIGHT is the height kept for the title block, in millimetres.")?,
            scale: need(scale, "SCALE is the horizontal scale (200 for 1:200).")?,
            exaggeration: need(exaggeration, "EXAGGERATION is how many times levels are drawn larger than offsets.")?,
            columns: columns.ok_or("COLUMNS is how many columns of sections a sheet has.")?,
            centre: need(centre, "CENTRE is the centre line's distance from a column's left side, in millimetres.")?,
            interval: table,
            merge,
            decimals: decimals.ok_or("DECIMALS is how many decimals levels and offsets show.")?,
            slope_decimals,
            text: need(text, "TEXT is the text height, in millimetres.")?,
            datum_step: need(datum, "DATUM is the step the datum level is rounded down to.")?,
            steep,
            styles,
            pair: pair.clone(),
            crossfall,
            first: first.unwrap_or(1),
            total,
            note,
            strings,
        };
        spec.check()?;
        let pairs = pair.map(|(base, design)| vec![Pair { base, design }]).unwrap_or_default();
        let decimals = spec.decimals;
        let stations = Stations { alignment, pairs, stations, key_points, extra, gap, left, right, curve: false, decimals, name, table: None, csv: None, report_only: false };
        Ok(Command::Make(Box::new(Request { stations, spec, title, block, notes, pipes, bodies, services })))
    }
}

/// The name of sheet `number` of `set`, numbered so the names sort.
pub fn layout_name(set: &str, number: usize, last: usize) -> String {
    let width = last.to_string().len().max(2);
    format!("{set} {number:0width$}")
}

fn layer(kind: Kind) -> &'static str {
    match kind {
        Kind::Border | Kind::Title => LAYER_FRAME,
        Kind::Surface | Kind::Datum => LAYER_LINES,
        Kind::Drop | Kind::Table => LAYER_TABLE,
        Kind::Crossing => LAYER_CROSSINGS,
    }
}

/// The sheet's lines and texts as entities in paper millimetres, on their
/// layers, in their colours.
pub fn entities(sheet: &Sheet) -> Vec<EntityType> {
    let mut out = Vec::with_capacity(sheet.paths.len() + sheet.labels.len());
    for p in &sheet.paths {
        let mut pl = LwPolyline::from_points(p.points.iter().map(|q| Vector2::new(q[0], q[1])).collect());
        pl.common.layer = layer(p.kind).to_string();
        if let Some(c) = p.colour {
            pl.common.color = Color::from_index(c);
        }
        out.push(EntityType::LwPolyline(pl));
    }
    for l in &sheet.labels {
        let at = Vector3::new(l.at[0], l.at[1], 0.0);
        let mut t = Text::with_value(&l.text, at).with_height(l.height).with_rotation(l.rotation);
        t.common.layer = LAYER_TEXT.to_string();
        if let Some(c) = l.colour {
            t.common.color = Color::from_index(c);
        }
        match l.align {
            Align::Left => {}
            Align::Centre => {
                t.horizontal_alignment = TextHorizontalAlignment::Center;
                t.alignment_point = Some(at);
            }
            Align::Right => {
                t.horizontal_alignment = TextHorizontalAlignment::Right;
                t.alignment_point = Some(at);
            }
        }
        out.push(EntityType::Text(Box::new(t)));
    }
    out
}

/// The user's title block, its corner at the border's bottom left.
pub fn title_block(block: &str, margin: f64) -> Insert {
    let mut insert = Insert::new(block, Vector3::new(margin, margin, 0.0));
    insert.common.layer = LAYER_FRAME.to_string();
    insert
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "SECTIONSHEETS ALIGNMENT \"MC01\" SURFACE \"Ground\" COLOUR 3 SURFACE \"Design\" COLOUR 1 ROW YES CORNERS YES SURFACE \"Subgrade\" COLOUR 5 DRAWN NO FROM \"Ground\" TO \"Design\" CROSSFALL \"Design\" STEEP 20 SLOPEDECIMALS 1 INTERVAL 20 START 0 END 200 KEYPOINTS YES EXTRA 55 LEFT 20 RIGHT 20 SCALE 200 EXAGGERATION 2 COLUMNS 2 CENTRE 100 TABLE 5 MERGE 0.1 DECIMALS 3 TEXT 2 DATUM 1 PAPER 420,297 MARGIN 10 TITLEHEIGHT 20 TITLE \"Made-up road cross sections\" BLOCK \"Title A3\" FIRST 3 TOTAL 40 NAME \"XS\"";

    #[test]
    fn a_typed_line_reads_back_as_it_is_kept() {
        let Command::Make(r) = parse(LINE).unwrap() else { panic!("a request") };
        assert_eq!(r.spec.styles.len(), 3);
        assert_eq!((r.spec.styles[2].colour, r.spec.styles[2].drawn, r.spec.styles[2].row), (5, false, true));
        assert!(r.spec.styles[1].corners && !r.spec.styles[0].corners);
        assert_eq!(r.spec.merge, 0.1);
        assert_eq!(r.spec.pair, Some(("Ground".into(), "Design".into())));
        assert_eq!(r.stations.pairs, [Pair { base: "Ground".into(), design: "Design".into() }]);
        assert_eq!((r.spec.first, r.spec.total, r.spec.paper), (3, Some(40), [420.0, 297.0]));
        assert_eq!(r.set_name(), "XS");
        assert_eq!(parse(&r.line()).unwrap(), Command::Make(r.clone()));
        assert_eq!(parse("SECTIONSHEETS REBUILD \"XS\"").unwrap(), Command::Rebuild("XS".into()));
    }

    #[test]
    fn what_is_needed_and_missing_is_said() {
        let without = |word: &str| {
            let mut w = words(LINE).unwrap();
            let k = w.iter().position(|x| x == word).unwrap();
            w.drain(k..k + 2);
            parse(&w.iter().map(|x| if x.contains(' ') || x.is_empty() { format!("\"{x}\"") } else { x.clone() }).collect::<Vec<_>>().join(" "))
        };
        for needed in ["ALIGNMENT", "INTERVAL", "LEFT", "SCALE", "EXAGGERATION", "COLUMNS", "CENTRE", "DECIMALS", "TEXT", "DATUM", "PAPER", "MARGIN", "TITLEHEIGHT", "STEEP", "SLOPEDECIMALS"] {
            let e = without(needed).unwrap_err();
            assert!(e.contains(needed), "{needed}: {e}");
        }
        assert!(without("COLOUR").unwrap_err().contains("Ground"));
        assert!(parse("SECTIONSHEETS REBUILD").is_err());
    }

    const MORE: &str = " LABEL \"Natural surface\" STRINGS NO STRINGLAYERS \"KERB, FENCE\" STRINGTEXT DESCRIPTION STRINGPLACE SECTION STRINGCOLUMNS YES STRINGCHECK 0.05 PIPES YES BODIES YES SERVICE \"GAS,WATER\" DIAMETER 0.1 LEVEL TOP SERVICE \"POWER\" DIAMETER 0.05 LEVEL INVERT NOTE \"Levels on the made-up datum\" NOTEAT 55 \"Culvert\" NOTEAT 120.5 \"Driveway left\"";

    /// LINE with MORE put after its first surface.
    fn more() -> String {
        LINE.replacen("COLOUR 3", &format!("COLOUR 3{MORE}"), 1)
    }

    #[test]
    fn descriptions_strings_and_crossings_read_back_as_kept() {
        let Command::Make(r) = parse(&more()).unwrap() else { panic!("a request") };
        let ground = &r.spec.styles[0];
        assert_eq!((ground.shown(), ground.strings, ground.string_layers.clone()), ("Natural surface", false, vec!["KERB".to_string(), "FENCE".to_string()]));
        assert_eq!(r.spec.styles[1].shown(), "Design");
        assert_eq!(r.spec.strings, Some(Strings { text: StringText::Description, place: StringPlace::Section, columns: StringColumns::Yes, check: Some(0.05) }));
        assert!(r.pipes && r.bodies);
        assert_eq!(r.services, vec![
            Service { layers: vec!["GAS".into(), "WATER".into()], diameter: 0.1, level: Said::Top },
            Service { layers: vec!["POWER".into()], diameter: 0.05, level: Said::Invert },
        ]);
        assert_eq!(r.spec.note, "Levels on the made-up datum");
        assert_eq!(r.notes, vec![(55.0, "Culvert".to_string()), (120.5, "Driveway left".to_string())]);
        assert_eq!(parse(&r.line()).unwrap(), Command::Make(r.clone()));
        // A line of the first part is written back word for word as it was.
        let Command::Make(old) = parse(LINE).unwrap() else { panic!() };
        assert!(!old.line().contains("STRING") && !old.line().contains("NOTE") && !old.line().contains("PIPES") && !old.line().contains("LABEL"), "{}", old.line());
        assert!(old.spec.strings.is_none() && !old.pipes && !old.bodies && old.services.is_empty() && old.notes.is_empty());
    }

    #[test]
    fn string_and_service_settings_that_are_missing_are_said() {
        let e = parse(&more().replace(" STRINGPLACE SECTION", "")).unwrap_err();
        assert!(e.contains("STRINGPLACE"), "{e}");
        let e = parse(&more().replace(" STRINGTEXT DESCRIPTION", "")).unwrap_err();
        assert!(e.contains("STRINGTEXT"), "{e}");
        let e = parse(&more().replace(" STRINGCOLUMNS YES", "")).unwrap_err();
        assert!(e.contains("STRINGCOLUMNS"), "{e}");
        let e = parse(&more().replace(" STRINGLAYERS \"KERB, FENCE\"", "")).unwrap_err();
        assert!(e.contains("STRINGS YES"), "settings without strings: {e}");
        let e = parse(&more().replace(" LEVEL TOP", "")).unwrap_err();
        assert!(e.contains("GAS,WATER") && e.contains("LEVEL"), "never assumed: {e}");
        let e = parse(&more().replace(" DIAMETER 0.05", "")).unwrap_err();
        assert!(e.contains("POWER") && e.contains("DIAMETER"), "{e}");
        assert!(parse(&more().replace("LEVEL INVERT", "LEVEL MIDDLE")).is_err());
        assert!(parse(&format!("{LINE} DIAMETER 0.1")).unwrap_err().contains("SERVICE"));
        // Columns only at strings, without an interval or corners.
        let only = more().replace("STRINGCOLUMNS YES", "STRINGCOLUMNS ONLY").replace(" TABLE 5", "").replace("CORNERS YES", "CORNERS NO");
        assert!(parse(&only).is_ok(), "{:?}", parse(&only));
    }

    #[test]
    fn layouts_sort_by_their_names() {
        assert_eq!(layout_name("XS", 3, 26), "XS 03");
        assert_eq!(layout_name("XS", 7, 120), "XS 007");
    }
}
