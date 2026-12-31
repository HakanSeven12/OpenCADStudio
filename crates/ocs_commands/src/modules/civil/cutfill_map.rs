//! CUTFILLMAP's command line (the panel builds the same line) and what it
//! draws on a difference surface: the colour ranges, the contour lines, the
//! difference labels and the legend.
//!
//! `CUTFILLMAP FROM "<surface>" TO "<surface>" [NAME "<name>"]
//! [BOUNDARY <handle>] [SHIFT <d>] [TOLERANCE <d>|<up>,<down>] [LIMITS <l,l,..>]
//! [CUTLIMITS <l,..>] [FILLLIMITS <l,..>] [STEP <d>] [REDHIGH YES|NO]
//! [COLORS REDBLUE|MOUNTAINDEPTH|BLUEYELLOW]
//! [UNCOLOURED CUT|FILL|BOTH|NONE]
//! [CONTOUREVERY <d>] [CONTOURS <v,v,..>]
//! [GRID <east>[,<north>]] [ROTATION <degrees>]
//! [ALIGNMENT "<name>" CHAINAGE <d> (OFFSETS <o,o,..> | OFFSETEVERY <d>
//! WIDTH <d>) [START <ch>] [END <ch>]]
//! [UNIT M|MM] [DECIMALS <n>] [PLUS YES|NO] [LEVELS YES|NO]
//! [MARK CROSS|TICK|DOT|NONE] [HEIGHT <h>] [LABELCOLOUR MAP|LAYER]
//! [LEGEND YES|NO] [AT <x>,<y>] [CSV "<file.csv>"]`
//!
//! The difference is TO minus FROM: positive is fill. All distances are typed
//! in drawing units, whatever UNIT says: UNIT is how the difference is shown.
//! Areas are shown in square metres and volumes in cubic metres. Nothing has a built-in distance: what is not typed is not
//! drawn (no grid, no contours besides the zero line, no tolerance).

use super::color_schemes::{self, MOUNTAIN_DEPTH};
use super::conform::{number, words};
use super::cutfill::alignment::Alignment;
use super::cutfill::bands::{Bands, Colour, Colours, Side};
use super::cutfill::contours::{contours, Contours};
use super::cutfill::label_text::{label_text, level_text, unit_name, LengthUnit, TextSettings};
use super::cutfill::place::{along, Room, Taken};
use super::cutfill::labels::{labels_grid, labels_road, GridSettings, Label, Offsets, RoadSettings};
use super::cutfill::quantities::{quantities, Quantities};
use super::cutfill::table::{table, LabelKind};
use super::cutfill::Difference;
use crate::command::{CadCommand, CmdResult, InputKind, SelectionEntity};
use document::entities::{Circle, Line, LwPolyline, LwVertex, Polyline3D, Solid, Text, TextHorizontalAlignment, TextVerticalAlignment, Vertex3DPolyline};
use document::types::{Color, Vector2, Vector3};
use document::{EntityType, Handle};
use ocs_tin::Tin;

pub const NAME: &str = "CUTFILLMAP";

/// The XDATA application that marks a cut/fill map's surface and the objects
/// drawn for it.
pub const APP: &str = "OCS_CUTFILLMAP";

pub const LAYER_ZERO: &str = "CUTFILL-ZERO";
pub const LAYER_CONTOURS: &str = "CUTFILL-CONTOURS";
pub const LAYER_LABELS: &str = "CUTFILL-LABELS";
pub const LAYER_LEGEND: &str = "CUTFILL-LEGEND";

/// The most labels drawn: above this the drawing would be unusable.
pub const MOST_LABELS: usize = 50_000;

/// The colour steps of each side when no limits are typed.
const FADE_STEPS: usize = 20;

/// The most bands a step may give on one side: more can't be told apart, and
/// the legend grows past reading.
const MOST_STEPS: usize = 10;

/// The most typed limits on one side (a surface holds 63 colour ranges).
const MOST_LIMITS: usize = 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mark {
    #[default]
    Cross,
    Tick,
    Dot,
    None,
}

impl Mark {
    pub const ALL: [Mark; 4] = [Mark::Cross, Mark::Tick, Mark::Dot, Mark::None];

    pub fn keyword(self) -> &'static str {
        match self {
            Mark::Cross => "CROSS",
            Mark::Tick => "TICK",
            Mark::Dot => "DOT",
            Mark::None => "NONE",
        }
    }
}

/// The colours of a map. All have a middle: cut one side of it, fill the other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scheme {
    /// Cut red and fill blue (or swapped), the tolerance green.
    #[default]
    RedBlue,
    /// Cut from white down to dark blue, fill from green up to orange.
    MountainDepth,
    /// Cut down to dark blue and fill up to yellow from a middle grey, for
    /// eyes that mix up red and green.
    BlueYellow,
}

/// Where on the depth scale the cut nearest the zero takes its colour.
const PALEST: f64 = 0.2;

/// The tolerance band of the schemes that use green, or are read without it.
const GREY_BAND: Colour = Colour { red: 200, green: 200, blue: 200 };

impl Scheme {
    pub const ALL: [Scheme; 3] = [Scheme::RedBlue, Scheme::MountainDepth, Scheme::BlueYellow];

    pub fn keyword(self) -> &'static str {
        match self {
            Scheme::RedBlue => "REDBLUE",
            Scheme::MountainDepth => MOUNTAIN_DEPTH,
            Scheme::BlueYellow => "BLUEYELLOW",
        }
    }

    /// The colour of `side` at `away` from the zero (0 nearest, 1 farthest);
    /// none for red and blue, which the bands paint themselves.
    fn colour(self, side: Side, away: f64) -> Option<Color> {
        let cut = side == Side::Cut;
        match self {
            Scheme::RedBlue => None,
            // The cut starts a little into the scale: its white would be lost
            // on paper and under white labels.
            Scheme::MountainDepth => color_schemes::side_color_at(MOUNTAIN_DEPTH, if cut { color_schemes::Side::Below } else { color_schemes::Side::Above }, if cut { PALEST + (1.0 - PALEST) * away } else { away }),
            Scheme::BlueYellow => Some(color_schemes::color_at("BLUEYELLOW", false, if cut { 0.5 - away / 2.0 } else { 0.5 + away / 2.0 })),
        }
    }
}

fn parts(c: Color) -> Colour {
    match c {
        Color::Rgb { r, g, b } => Colour { red: r, green: g, blue: b },
        _ => GREY_BAND,
    }
}

/// How bright a colour looks, 0 black to 1 white (the sRGB luminance).
fn luminance(c: Colour) -> f64 {
    let linear = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * linear(c.red) + 0.7152 * linear(c.green) + 0.0722 * linear(c.blue)
}

/// How far two colours stand apart, 1 (the same) to 21 (black on white).
fn contrast(a: Colour, b: Colour) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Black or white, whichever stands out more on the least readable of
/// `bands`.
fn ink_on(bands: &[Colour]) -> Colour {
    let (black, white) = (Colour { red: 0, green: 0, blue: 0 }, Colour { red: 255, green: 255, blue: 255 });
    let worst = |ink: Colour| bands.iter().map(|b| contrast(ink, *b)).fold(f64::INFINITY, f64::min);
    if worst(black) >= worst(white) { black } else { white }
}

/// The band's own colour, darkened or lightened until it reads on the band.
fn shade(band: Colour) -> Colour {
    let ink = ink_on(&[band]);
    let mix = |a: u8, b: u8, share: f64| (f64::from(a) * (1.0 - share) + f64::from(b) * share).round() as u8;
    [0.6, 0.7, 0.8, 0.9]
        .into_iter()
        .map(|share| Colour { red: mix(band.red, ink.red, share), green: mix(band.green, ink.green, share), blue: mix(band.blue, ink.blue, share) })
        .find(|c| contrast(*c, band) >= 4.5)
        .unwrap_or(ink)
}

/// The labels beside an alignment.
#[derive(Clone, Debug, PartialEq)]
pub struct Road {
    pub alignment: String,
    pub spacing: f64,
    pub offsets: Offsets,
    /// The chainages as the distance along; none: the alignment's own ends.
    pub start: Option<f64>,
    pub end: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub from: String,
    pub to: String,
    pub name: Option<String>,
    pub boundary: Option<Handle>,
    pub shift: f64,
    /// How far within the tolerance reaches above the zero, and below it.
    pub tolerance_up: f64,
    pub tolerance_down: f64,
    pub cut_limits: Vec<f64>,
    pub fill_limits: Vec<f64>,
    /// Flat bands this far apart, counted from the zero; typed limits win.
    pub step: Option<f64>,
    /// The side gets no colour beyond the tolerance.
    pub cut_plain: bool,
    pub fill_plain: bool,
    pub colors: Scheme,
    /// Positive (final above initial) is red; else negative is (the start:
    /// cut red, fill blue).
    pub red_high: bool,
    pub contour_every: Option<f64>,
    pub contour_values: Vec<f64>,
    pub grid: Option<(f64, f64)>,
    pub rotation: f64,
    pub road: Option<Road>,
    pub millimetres: bool,
    pub decimals: Option<usize>,
    pub plus: bool,
    pub levels: bool,
    pub mark: Mark,
    pub height: Option<f64>,
    /// Labels in the colour of their class, else their layer's.
    pub map_colour: bool,
    pub legend: bool,
    pub legend_at: Option<[f64; 2]>,
    pub csv: Option<String>,
}

impl Default for Request {
    fn default() -> Request {
        Request {
            from: String::new(),
            to: String::new(),
            name: None,
            boundary: None,
            shift: 0.0,
            tolerance_up: 0.0,
            tolerance_down: 0.0,
            cut_limits: Vec::new(),
            fill_limits: Vec::new(),
            step: None,
            cut_plain: false,
            fill_plain: false,
            colors: Scheme::RedBlue,
            red_high: false,
            contour_every: None,
            contour_values: Vec::new(),
            grid: None,
            rotation: 0.0,
            road: None,
            millimetres: false,
            decimals: None,
            plus: true,
            levels: false,
            mark: Mark::Cross,
            height: None,
            map_colour: false,
            legend: true,
            legend_at: None,
            csv: None,
        }
    }
}

impl Request {
    /// Whether the side of `side` is left uncoloured.
    fn plain(&self, side: Side) -> bool {
        match side {
            Side::Cut => self.cut_plain,
            Side::Fill => self.fill_plain,
            Side::Within => false,
        }
    }

    /// Whether limits are typed.
    fn listed(&self) -> bool {
        !self.cut_limits.is_empty() || !self.fill_limits.is_empty()
    }

    /// Whether the colours fade: no limits and no step.
    fn fade(&self) -> bool {
        !self.listed() && self.step.is_none()
    }

    /// The map's name: the typed one, else "<to> - <from>".
    pub fn map_name(&self) -> String {
        match self.name.as_deref().map(str::trim) {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => format!("{} - {}", self.to, self.from),
        }
    }
}

/// The numbers of a comma separated list.
pub fn list(keyword: &str, text: &str) -> Result<Vec<f64>, String> {
    text.split(',').map(str::trim).filter(|t| !t.is_empty()).map(|t| number(keyword, t)).collect()
}

/// The limits of a list, any order, a sign or none; `wrong` is the sign of
/// the other side, which is refused.
fn limits(keyword: &str, text: &str, wrong: Option<char>) -> Result<Vec<f64>, String> {
    if let Some(sign) = wrong {
        if text.split(',').any(|t| t.trim().starts_with(sign)) {
            return Err(match sign {
                '+' => "Cut limits are below the zero: they take a minus or no sign, not a plus.",
                _ => "Fill limits are above the zero: they take a plus or no sign, not a minus.",
            }
            .into());
        }
    }
    let mut values: Vec<f64> = list(keyword, text)?.iter().map(|v| v.abs()).collect();
    values.sort_by(f64::total_cmp);
    values.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    Ok(values)
}

fn positive(keyword: &str, text: &str) -> Result<f64, String> {
    Some(number(keyword, text)?).filter(|v| *v > 0.0).ok_or_else(|| format!("{keyword} is a positive number, not \"{text}\"."))
}

pub(crate) fn yes(keyword: &str, text: &str) -> Result<bool, String> {
    match text.to_ascii_uppercase().as_str() {
        "YES" => Ok(true),
        "NO" => Ok(false),
        _ => Err(format!("{keyword} is YES or NO, not \"{text}\".")),
    }
}

/// Reads a CUTFILLMAP line (its first word the command).
pub fn parse(command_text: &str) -> Result<Request, String> {
    let mut r = Request::default();
    let mut rest = words(command_text)?.into_iter().skip(1);
    let (mut alignment, mut chainage, mut typed, mut every, mut width, mut start, mut end) = (None, None, Vec::new(), None, None, None, None);
    while let Some(keyword) = rest.next() {
        let key = keyword.to_ascii_uppercase();
        let Some(value) = rest.next() else {
            return Err(format!("{key} needs a value."));
        };
        match key.as_str() {
            "FROM" => r.from = value,
            "TO" => r.to = value,
            "NAME" => r.name = Some(value),
            "BOUNDARY" => r.boundary = Some(u64::from_str_radix(value.trim(), 16).map(Handle::new).map_err(|_| format!("BOUNDARY is an object's handle, not \"{value}\"."))?),
            "SHIFT" => r.shift = number(&key, &value)?,
            "TOLERANCE" => {
                (r.tolerance_up, r.tolerance_down) = match list(&key, &value)?[..] {
                    [both] if both >= 0.0 => (both, both),
                    [_] => return Err("TOLERANCE is not negative.".into()),
                    // Down is below the zero: its minus may be typed.
                    [up, down] if up >= 0.0 => (up, down.abs()),
                    [_, _] => return Err("The tolerance up is above the zero: it takes a plus or no sign, not a minus.".into()),
                    _ => return Err("TOLERANCE is one value, or up,down.".into()),
                }
            }
            "LIMITS" => {
                r.cut_limits = limits(&key, &value, None)?;
                r.fill_limits = r.cut_limits.clone();
            }
            "CUTLIMITS" => r.cut_limits = limits(&key, &value, Some('+'))?,
            "FILLLIMITS" => r.fill_limits = limits(&key, &value, Some('-'))?,
            "UNCOLOURED" => {
                (r.cut_plain, r.fill_plain) = match value.to_ascii_uppercase().as_str() {
                    "CUT" => (true, false),
                    "FILL" => (false, true),
                    "BOTH" => (true, true),
                    "NONE" => (false, false),
                    _ => return Err(format!("UNCOLOURED is CUT, FILL, BOTH or NONE, not \"{value}\".")),
                }
            }
            "STEP" => r.step = Some(positive(&key, &value)?),
            "COLORS" => r.colors = Scheme::ALL.into_iter().find(|s| s.keyword().eq_ignore_ascii_case(&value)).ok_or("COLORS is REDBLUE, MOUNTAINDEPTH or BLUEYELLOW.")?,
            "REDHIGH" => r.red_high = yes(&key, &value)?,
            "CONTOUREVERY" => r.contour_every = Some(positive(&key, &value)?),
            "CONTOURS" => r.contour_values = list(&key, &value)?,
            "GRID" => {
                r.grid = Some(match list(&key, &value)?[..] {
                    [a] if a > 0.0 => (a, a),
                    [a, b] if a > 0.0 && b > 0.0 => (a, b),
                    _ => return Err("GRID is a spacing, or an east and a north spacing.".into()),
                })
            }
            "ROTATION" => r.rotation = number(&key, &value)?,
            "ALIGNMENT" => alignment = Some(value),
            "CHAINAGE" => chainage = Some(positive(&key, &value)?),
            "OFFSETS" => typed = list(&key, &value)?,
            "OFFSETEVERY" => every = Some(positive(&key, &value)?),
            "WIDTH" => width = Some(number(&key, &value)?),
            "START" => start = Some(number(&key, &value)?),
            "END" => end = Some(number(&key, &value)?),
            "UNIT" => {
                r.millimetres = match value.to_ascii_uppercase().as_str() {
                    "MM" => true,
                    "M" => false,
                    _ => return Err(format!("UNIT is M or MM, not \"{value}\".")),
                }
            }
            "DECIMALS" => r.decimals = Some(value.trim().parse().ok().filter(|d| *d <= 6).ok_or("DECIMALS is 0 to 6.")?),
            "PLUS" => r.plus = yes(&key, &value)?,
            "LEVELS" => r.levels = yes(&key, &value)?,
            "MARK" => r.mark = Mark::ALL.into_iter().find(|m| m.keyword().eq_ignore_ascii_case(&value)).ok_or("MARK is CROSS, TICK, DOT or NONE.")?,
            "HEIGHT" => r.height = Some(positive(&key, &value)?),
            "LABELCOLOUR" => {
                r.map_colour = match value.to_ascii_uppercase().as_str() {
                    "MAP" => true,
                    "LAYER" => false,
                    _ => return Err(format!("LABELCOLOUR is MAP or LAYER, not \"{value}\".")),
                }
            }
            "LEGEND" => r.legend = yes(&key, &value)?,
            "AT" => {
                r.legend_at = Some(match list(&key, &value)?[..] {
                    [x, y] => [x, y],
                    _ => return Err("AT is x,y.".into()),
                })
            }
            "CSV" => r.csv = Some(value),
            _ => return Err(format!("Unknown option \"{keyword}\".")),
        }
    }
    if r.from.is_empty() || r.to.is_empty() {
        return Err("FROM and TO name the two surfaces.".into());
    }
    // A limit on its side's tolerance is the edge of the band already.
    let (down, up) = (r.tolerance_down, r.tolerance_up);
    let beyond = |l: &f64, tolerance: f64| (l - tolerance).abs() > 1e-9;
    if r.cut_limits.iter().any(|l| beyond(l, down)) || r.fill_limits.iter().any(|l| beyond(l, up)) {
        r.cut_limits.retain(|l| beyond(l, down));
        r.fill_limits.retain(|l| beyond(l, up));
    }
    if r.cut_limits.len() > MOST_LIMITS || r.fill_limits.len() > MOST_LIMITS {
        return Err(format!("At most {MOST_LIMITS} limits on a side."));
    }
    let of_road = chainage.is_some() || !typed.is_empty() || every.is_some() || width.is_some() || start.is_some() || end.is_some();
    match alignment {
        Some(alignment) => {
            let offsets = match (typed.is_empty(), every, width) {
                (false, None, None) => Offsets::List(typed),
                (true, Some(spacing), Some(width)) => Offsets::Even { spacing, width },
                _ => return Err("Give OFFSETS, or OFFSETEVERY with WIDTH.".into()),
            };
            let spacing = chainage.ok_or("CHAINAGE is the distance between the labels along the alignment.")?;
            if r.grid.is_some() {
                return Err("Give GRID or ALIGNMENT, not both.".into());
            }
            r.road = Some(Road { alignment, spacing, offsets, start, end });
        }
        None if of_road => return Err("Name the ALIGNMENT.".into()),
        None => {}
    }
    Ok(r)
}

/// What is measured on the two surfaces before anything is drawn.
#[derive(Debug)]
pub struct Measured {
    /// Final minus initial, less the milling shift.
    pub difference: Difference,
    pub initial: Tin,
    pub final_surface: Tin,
    /// The lowest and highest shifted difference.
    pub range: (f64, f64),
}

impl Measured {
    /// `difference` is final minus initial as the difference surface has it.
    pub fn new(difference: Tin, initial: Tin, final_surface: Tin, unit: f64, shift: f64) -> Result<Measured, String> {
        let difference = Difference { tin: difference, unit }.shifted(shift);
        let range = difference.triangles().iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| (l.min(p.z), h.max(p.z)));
        if range.0 > range.1 {
            return Err("The surfaces share no ground.".into());
        }
        Ok(Measured { difference, initial, final_surface, range })
    }
}

/// Surfaces `from` and `to` of `doc` and their difference, inside the
/// request's boundary.
pub fn measure(doc: &document::Document, request: &Request, from: Handle, to: Handle) -> Result<Measured, String> {
    use ocs_model::entities::civil as cv;
    if from == to {
        return Err(crate::t!("The two surfaces are the same one.").into_owned());
    }
    let tin = |h| cv::engine_tin(doc, h).ok_or_else(|| crate::t!("A source is not a surface.").into_owned());
    let (initial, final_surface) = (tin(from)?, tin(to)?);
    let unit = cv::metres_per_unit(doc);
    let boundary = match request.boundary {
        Some(h) => vec![(ocs_tin::BoundaryKind::Outer, vec![super::surface_offset::outline(doc, h)?])],
        None => Vec::new(),
    };
    let (below, above) = (cv::engine_source(doc, from)?, cv::engine_source(doc, to)?);
    let (vertices, triangles, hidden) = ocs_tin::overlay::volume_overlay(&below, &above, unit, &boundary).map_err(|e| e.0)?;
    let difference = Tin { vertices, triangles, drawn: hidden.iter().map(|h| !h).collect() };
    Measured::new(difference, initial, final_surface, unit, request.shift)
}

/// What tells two shapes of a surface apart.
pub fn fingerprint(tin: &Tin) -> String {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    for t in tin.drawn_triangles() {
        for p in t {
            (p.x.to_bits(), p.y.to_bits(), p.z.to_bits()).hash(&mut hash);
        }
    }
    format!("{:016x}", hash.finish())
}

/// The cut and fill volumes of a difference surface, by the surface engine.
pub fn cut_and_fill(tin: &Tin) -> (f64, f64) {
    let report = ocs_tin::volume::volume_report(tin.drawn_triangles());
    (report.cut, report.fill)
}

/// The limits `step` apart, counted from the zero, past the tolerance and short
/// of `most`, the largest difference on one `side`. The last band is open.
fn stepped(r: &Request, step: f64, most: f64, side: &str, tolerance: f64, unit: f64) -> Result<Vec<f64>, String> {
    // A millionth of a step: 0.6 by 0.2 is three bands, not four.
    let slack = step * 1e-6;
    let first = ((tolerance + slack) / step).floor() + 1.0;
    let last = ((most - slack) / step).ceil() - 1.0;
    if last < first || last.is_nan() || first.is_nan() {
        return Ok(Vec::new());
    }
    // The limits make one band more than there are of them.
    let bands = last - first + 2.0;
    if bands > MOST_STEPS as f64 {
        // In the display units, as the panel has them.
        let settings = r.text_settings(unit);
        let shown = unit * if r.millimetres { 1000.0 } else { 1.0 };
        let enough = most / MOST_STEPS as f64 * shown;
        // Rounded up to two figures.
        let figure = 10f64.powf(enough.log10().floor() - 1.0);
        let tidy = |v: f64| format!("{v:.11e}").parse::<f64>().unwrap_or(v);
        let enough = tidy((enough / figure - 1e-9).ceil() * figure);
        let name = unit_name(&settings);
        return Err(format!(
            "A step of {} {name} gives {bands} bands on the {side} side; at most {MOST_STEPS} a side can be told apart. Use a step of {enough} {name} or more.",
            tidy(step * shown)
        ));
    }
    Ok((0..=(last - first) as usize).map(|k| (first + k as f64) * step).collect())
}

/// The colour classes: the typed limits, or bands a step apart, or (a fade)
/// even steps to the largest difference on each side. `unit` is metres per
/// drawing unit.
pub fn bands(r: &Request, range: (f64, f64), unit: f64) -> Result<Bands, String> {
    // Typed limits lie beyond their side's tolerance; said in the display units.
    for (limits, tolerance, side, way) in [(&r.cut_limits, r.tolerance_down, "Cut", "down"), (&r.fill_limits, r.tolerance_up, "Fill", "up")] {
        if limits.iter().any(|l| *l <= tolerance) {
            let settings = r.text_settings(unit);
            let shown = tolerance * unit * if r.millimetres { 1000.0 } else { 1.0 };
            let shown = format!("{shown:.11e}").parse::<f64>().unwrap_or(shown);
            return Err(format!("{side} limits must be bigger than the tolerance {way} of {shown} {}.", unit_name(&settings)));
        }
    }
    let steps = |most: f64, tolerance: f64| -> Vec<f64> {
        let span = most - tolerance;
        if span <= 0.0 || span.is_nan() {
            return Vec::new();
        }
        (1..=FADE_STEPS).map(|k| tolerance + span * k as f64 / FADE_STEPS as f64).collect()
    };
    let (cut, fill) = match r.step {
        _ if r.listed() => (r.cut_limits.clone(), r.fill_limits.clone()),
        Some(step) => (stepped(r, step, -range.0, "cut", r.tolerance_down, unit)?, stepped(r, step, range.1, "fill", r.tolerance_up, unit)?),
        None => (steps(-range.0, r.tolerance_down), steps(range.1, r.tolerance_up)),
    };
    // The library paints cut red and fill blue.
    let colours = if r.red_high { Colours::default().swapped() } else { Colours::default() };
    let mut bands = Bands::with_tolerances(&cut, &fill, r.tolerance_down, r.tolerance_up, colours).map_err(|e| e.message().to_string())?;
    if r.colors != Scheme::RedBlue {
        bands.repaint(GREY_BAND, |side, away| r.colors.colour(side, away).map_or(GREY_BAND, parts));
    }
    Ok(bands)
}

fn colour(c: Colour) -> Color {
    Color::Rgb { r: c.red, g: c.green, b: c.blue }
}

/// The difference surface's elevation ranges: each class's colour from its
/// lower to its upper difference, on the surface's own elevations (the
/// shift put back).
pub fn colour_ranges(r: &Request, measured: &Measured, bands: &Bands) -> Vec<(Color, f64, f64)> {
    let (low, high) = measured.range;
    bands
        .classes()
        .iter()
        .filter(|c| !r.plain(c.side))
        .filter_map(|c| {
            // A flat difference still needs a range with some height.
            let pad = 1e-6;
            let (from, to) = (c.lower.max(low - pad), c.upper.min(high + pad));
            (to > from).then(|| (colour(c.colour), from + r.shift, to + r.shift))
        })
        .collect()
}

/// Everything drawn for the map, and what there is to say about it.
pub struct Drawn {
    /// Each object with its layer.
    pub entities: Vec<(&'static str, EntityType)>,
    /// Areas in square metres, volumes in cubic metres.
    pub quantities: Quantities,
    pub labels: usize,
    /// Label offsets left out on the inside of a tight curve.
    pub crossed_over: usize,
    /// Areas lying exactly at the zero, outlined rather than lined.
    pub flat_areas: usize,
    /// Point labels written over one drawn before them.
    pub overlapping: usize,
    /// The label points as CSV, when asked for.
    pub table: Option<String>,
}

fn text(value: String, at: [f64; 2], height: f64, rotation: f64, centred: bool) -> Text {
    let mut t = Text::with_value(value, Vector3::new(at[0], at[1], 0.0));
    t.height = height;
    t.rotation = rotation;
    if centred {
        t.horizontal_alignment = TextHorizontalAlignment::Center;
        t.vertical_alignment = TextVerticalAlignment::Middle;
        t.alignment_point = Some(t.insertion_point);
    }
    t
}

/// A level text that ends at `at`.
fn ending(value: String, at: [f64; 2], height: f64) -> Text {
    let mut t = text(value, at, height, 0.0, false);
    t.horizontal_alignment = TextHorizontalAlignment::Right;
    t.alignment_point = Some(t.insertion_point);
    t
}

fn polyline(points: &[[f64; 3]], closed: bool) -> EntityType {
    let mut line = Polyline3D::new();
    line.vertices = points.iter().map(|p| Vertex3DPolyline::new(Vector3::new(p[0], p[1], p[2]))).collect();
    line.flags.closed = closed;
    EntityType::Polyline3D(Box::new(line))
}

/// The zero line's width in text heights: a band that shows heavier than any
/// contour, on screen and in print, whatever the lineweight display is set to.
const ZERO_WIDTH: f64 = 0.25;

/// The wide line drawn under the zero line `points`, at their highest level.
fn band(points: &[[f64; 3]], closed: bool, height: f64) -> EntityType {
    let mut line = LwPolyline::new();
    line.vertices = points.iter().map(|p| LwVertex::new(Vector2::new(p[0], p[1]))).collect();
    line.is_closed = closed;
    line.constant_width = height * ZERO_WIDTH;
    line.elevation = points.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
    EntityType::LwPolyline(line)
}

/// The room a text of the drawing takes.
pub fn room_of(t: &Text) -> Room {
    if t.horizontal_alignment == TextHorizontalAlignment::Right {
        let width = Room::width(t.value.chars().count(), t.height);
        return Room::new([t.insertion_point.x, t.insertion_point.y], t.rotation, (-width, 0.0), (0.0, t.height));
    }
    let centred = t.alignment_point.is_some();
    Room::text(t.value.chars().count(), t.height, [t.insertion_point.x, t.insertion_point.y], t.rotation, centred)
}

/// The contour values to draw besides the zero line.
fn contour_values(r: &Request, range: (f64, f64)) -> Result<Vec<f64>, String> {
    let mut values = r.contour_values.clone();
    if let Some(every) = r.contour_every {
        let (from, to) = ((range.0 / every).ceil(), (range.1 / every).floor());
        if to - from >= 2000.0 || (to - from).is_nan() {
            return Err("That contour interval would give more than 2000 levels.".into());
        }
        let (from, to) = (from as i64, to as i64);
        values.extend((from..=to).map(|k| k as f64 * every));
    }
    values.retain(|v| v.abs() > 1e-9);
    values.sort_by(f64::total_cmp);
    values.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    Ok(values)
}

impl Request {
    pub fn text_settings(&self, unit: f64) -> TextSettings {
        TextSettings {
            metres_per_unit: unit,
            unit: if self.millimetres { LengthUnit::Millimetres } else { LengthUnit::Metres },
            decimals: self.decimals.unwrap_or(if self.millimetres { 0 } else { 3 }),
            plus: self.plus,
            level_decimals: 3,
        }
    }

    /// The label grid, its points on round coordinates.
    fn grid_settings(&self, spacing: (f64, f64)) -> GridSettings {
        GridSettings { spacing_east: spacing.0, spacing_north: spacing.1, rotation_deg: self.rotation, origin_east: 0.0, origin_north: 0.0, boundary: None }
    }

    fn road_settings(road: &Road) -> RoadSettings {
        RoadSettings {
            chainage_spacing: road.spacing,
            chainage_start: road.start.unwrap_or(f64::MIN),
            chainage_end: road.end.unwrap_or(f64::MAX),
            offsets: road.offsets.clone(),
            boundary: None,
        }
    }
}

/// The label places of `r`, and the offsets left out on tight curves.
pub fn label_places(r: &Request, measured: &Measured, line: Option<&dyn Alignment>) -> Result<(Vec<Label>, usize), String> {
    let message = |e: super::cutfill::Error| e.message().to_string();
    if let Some(spacing) = r.grid {
        return Ok((labels_grid(&measured.difference, &r.grid_settings(spacing)).map_err(message)?, 0));
    }
    let (Some(road), Some(line)) = (&r.road, line) else { return Ok((Vec::new(), 0)) };
    let placed = labels_road(&measured.difference, line, &Request::road_settings(road)).map_err(message)?;
    Ok((placed.labels, placed.crossed_over))
}

/// The value of a contour line and its points.
type ToLabel = (f64, Vec<[f64; 3]>);

/// Draws the contour lines and the edges of the flat areas, `draped` over the
/// ground; the lines to be labelled with their values, and the number of flat
/// areas at zero.
fn draw_contours(
    r: &Request,
    lines: &Contours,
    draped: &dyn Fn(&[ocs_tin::Vector3]) -> Vec<[f64; 3]>,
    height: f64,
    entities: &mut Vec<(&'static str, EntityType)>,
) -> (Vec<ToLabel>, usize) {
    let mut to_label = Vec::new();
    for contour in &lines.lines {
        let zero = contour.value == 0.0;
        let points = draped(&contour.points);
        if points.len() < 2 {
            continue;
        }
        let mut drawn = polyline(&points, false);
        if zero {
            entities.push((LAYER_ZERO, band(&points, false, height)));
        } else {
            let side = if contour.value > 0.0 { Side::Fill } else { Side::Cut };
            if !r.plain(side) {
                let red_blue = if (contour.value > 0.0) == r.red_high { colour(Colours::default().cut) } else { colour(Colours::default().fill) };
                drawn.common_mut().color = r.colors.colour(side, 1.0).unwrap_or(red_blue);
            }
        }
        entities.push((if zero { LAYER_ZERO } else { LAYER_CONTOURS }, drawn));
        if !zero {
            to_label.push((contour.value, points));
        }
    }
    let mut flat_areas = 0;
    for flat in &lines.flats {
        for area in &flat.areas {
            flat_areas += usize::from(flat.value == 0.0);
            let layer = if flat.value == 0.0 { LAYER_ZERO } else { LAYER_CONTOURS };
            for ring in std::iter::once(&area.outer).chain(&area.holes) {
                let points = draped(ring);
                if flat.value == 0.0 {
                    entities.push((layer, band(&points, true, height)));
                }
                entities.push((layer, polyline(&points, true)));
            }
        }
    }
    (to_label, flat_areas)
}

/// Draws the map's lines, labels and legend. `line` is the alignment of the
/// labels, `shown` its chainage as it is written, `height` the text height.
pub fn draw(r: &Request, measured: &Measured, bands: &Bands, line: Option<&dyn Alignment>, shown: &dyn Fn(f64) -> f64, height: f64) -> Result<Drawn, String> {
    let settings = r.text_settings(measured.difference.unit);
    let (places, crossed_over) = label_places(r, measured, line)?;
    if places.len() > MOST_LABELS {
        return Err(format!("That would give {} labels; at most {MOST_LABELS} are drawn. Use a wider spacing.", places.len()));
    }
    let mut entities: Vec<(&'static str, EntityType)> = Vec::new();

    // Contour lines, at the level of the ground: the final surface where it
    // is, else the initial one.
    let design = measured.final_surface.elevations();
    let ground = measured.initial.elevations();
    let level = |x: f64, y: f64, difference: f64| design.at(x, y).or_else(|| ground.at(x, y).map(|z| z + difference + r.shift)).unwrap_or(0.0);
    let draped = |points: &[ocs_tin::Vector3]| -> Vec<[f64; 3]> { points.iter().map(|p| [p.x, p.y, level(p.x, p.y, p.z)]).collect() };
    let mut values = contour_values(r, measured.range)?;
    values.insert(0, 0.0);
    let lines = contours(&measured.difference, &values);
    let (to_label, flat_areas) = draw_contours(r, &lines, &draped, height, &mut entities);

    // The legend first: the labels keep clear of it.
    let quantities = in_metres(quantities(&measured.difference, bands), measured.difference.unit);
    let mut key: Vec<(&'static str, EntityType)> = Vec::new();
    if r.legend {
        let at = r.legend_at.unwrap_or_else(|| {
            let b = measured.difference.bounds().unwrap_or([0.0; 4]);
            [b[2] + height * 6.0, b[3]]
        });
        legend(r, bands, &quantities, &settings, measured.range, at, height, &mut key);
    }
    let mut taken = Taken::new(height);
    for (_, e) in &key {
        if let EntityType::Text(t) = e {
            taken.add(room_of(t));
        }
    }

    // Labels.
    let mut overlapping = 0;
    let difference = measured.difference.elevations();
    // The colour of the band of a difference; none where the side is left
    // uncoloured.
    let band_of = |value: f64| -> Option<Colour> {
        let class = &bands.classes()[bands.class_of(value)];
        (!r.plain(class.side)).then_some(class.colour)
    };
    // Whether a difference lies on the edge of two bands of unlike colour.
    let two_sided = |value: f64| {
        let slack = value.abs().max(1.0) * 1e-9;
        band_of(value - slack) != band_of(value + slack)
    };
    // Black or white for a text or mark at a difference: on the edge of two
    // bands, the one that reads on both.
    let ink = |value: f64| -> Option<Colour> {
        let slack = value.abs().max(1.0) * 1e-9;
        let beside = [band_of(value - slack), band_of(value + slack)];
        beside.iter().any(Option::is_some).then(|| ink_on(&beside.into_iter().flatten().collect::<Vec<_>>()))
    };
    for place in &places {
        let Some(value) = difference.at(place.east, place.north) else { continue };
        let rotation = place.rotation_deg.to_radians();
        let (sin, cos) = rotation.sin_cos();
        let at = |u: f64, v: f64| [place.east + u * cos - v * sin, place.north + u * sin + v * cos];
        let mut mine: Vec<EntityType> = Vec::new();
        let stroke = |a: [f64; 2], b: [f64; 2]| EntityType::Line(Line::from_coords(a[0], a[1], 0.0, b[0], b[1], 0.0));
        let arm = height * 0.4;
        match r.mark {
            Mark::Cross => {
                mine.push(stroke(at(-arm, 0.0), at(arm, 0.0)));
                mine.push(stroke(at(0.0, -arm), at(0.0, arm)));
            }
            Mark::Tick => mine.push(stroke(at(0.0, -arm), at(0.0, arm))),
            Mark::Dot => mine.push(EntityType::Circle(Circle::from_coords(place.east, place.north, 0.0, height * 0.1))),
            Mark::None => {}
        }
        mine.push(EntityType::Text(Box::new(text(label_text(value, &settings), at(height * 0.3, height * 0.3), height, rotation, false))));
        if r.levels {
            if let (Some(from), Some(to)) = (ground.at(place.east, place.north), design.at(place.east, place.north)) {
                mine.push(EntityType::Text(Box::new(text(level_text(to, &settings), at(height * 0.3, -height * 1.3), height * 0.8, rotation, false))));
                mine.push(EntityType::Text(Box::new(text(level_text(from, &settings), at(height * 0.3, -height * 2.4), height * 0.8, rotation, false))));
            }
        }
        // Each mark and text to be read on the band under its middle.
        for e in &mut mine {
            let middle = match e {
                EntityType::Text(t) => room_of(t).centre(),
                _ => [place.east, place.north],
            };
            let Some(value) = difference.at(middle[0], middle[1]) else { continue };
            let written = match band_of(value) {
                // A shade of one band only where there is only the one.
                Some(_) if r.map_colour && two_sided(value) => ink(value),
                Some(band) if r.map_colour => Some(shade(band)),
                _ => ink(value),
            };
            if let Some(written) = written {
                e.common_mut().color = colour(written);
            }
        }
        // The point's own texts are laid out clear of each other; only those
        // of other points count.
        let rooms: Vec<Room> = mine.iter().filter_map(|e| if let EntityType::Text(t) = e { Some(room_of(t)) } else { None }).collect();
        overlapping += usize::from(!rooms.iter().all(|room| taken.is_free(room)));
        rooms.into_iter().for_each(|room| taken.add(room));
        if r.mark != Mark::None {
            taken.add(Room::new([place.east, place.north], rotation, (-arm, arm), (-arm, arm)));
        }
        entities.extend(mine.into_iter().map(|e| (LAYER_LABELS, e)));
    }

    // Each contour's value on its own line, where there is room for it.
    for (number, points) in &to_label {
        let value = label_text(*number, &settings);
        if let Some((centre, rotation, room)) = along(points, value.chars().count(), height, &taken) {
            taken.add(room);
            let mut written = EntityType::Text(Box::new(text(value, centre, height, rotation, true)));
            if let Some(ink) = ink(*number) {
                written.common_mut().color = colour(ink);
            }
            entities.push((LAYER_CONTOURS, written));
        }
    }
    entities.extend(key);

    let table = r.csv.as_ref().map(|_| {
        let kind = if r.road.is_some() { LabelKind::Road } else { LabelKind::Grid };
        let written: Vec<Label> = places.iter().cloned().map(|mut p| {
            p.chainage = p.chainage.map(shown);
            p
        }).collect();
        // The shift is off the difference already; the table takes it off
        // the levels' difference itself.
        table(&written, kind, &measured.initial, &measured.final_surface, r.shift, &settings)
    });
    Ok(Drawn { entities, quantities, labels: places.len(), crossed_over, flat_areas, overlapping, table })
}

/// Quantities in square and cubic drawing units as square and cubic metres.
fn in_metres(mut q: Quantities, unit: f64) -> Quantities {
    let (area, volume) = (unit * unit, unit * unit * unit);
    for class in &mut q.classes {
        class.area *= area;
        class.volume *= volume;
    }
    let t = &mut q.totals;
    t.area *= area;
    t.cut_area *= area;
    t.fill_area *= area;
    t.zero_area *= area;
    t.cut_volume *= volume;
    t.fill_volume *= volume;
    q
}

/// A box without colour, from its lower left to its upper right corner.
fn outline(low: [f64; 2], high: [f64; 2]) -> EntityType {
    let mut line = LwPolyline::new();
    line.vertices = [(low[0], low[1]), (high[0], low[1]), (high[0], high[1]), (low[0], high[1])].iter().map(|&(x, y)| LwVertex::new(Vector2::new(x, y))).collect();
    line.is_closed = true;
    EntityType::LwPolyline(line)
}

/// A row of the legend: its height on the paper, its name and where that starts,
/// its area, its volume and a note.
type LegendRow<'a> = (f64, String, f64, String, String, &'a str);

/// The colour bar with its limits, and the areas and volumes, at `at` (its
/// top left corner). A fade lists no quantity per step.
#[allow(clippy::too_many_arguments)]
fn legend(r: &Request, bands: &Bands, q: &Quantities, settings: &TextSettings, range: (f64, f64), at: [f64; 2], height: f64, out: &mut Vec<(&'static str, EntityType)>) {
    let fade = r.fade();
    let row = if fade { height * 0.6 } else { height * 2.0 };
    let width = height * 3.0;
    let mut y = at[1];
    let mut texts: Vec<EntityType> = Vec::new();
    let mut line = |y: f64, x: f64, value: String| texts.push(EntityType::Text(Box::new(text(value, [x, y], height, 0.0, false))));
    line(y, at[0], format!("{} - {}", r.to, r.from));
    y -= height * 1.8;
    line(y, at[0], format!("Difference in {}", unit_name(settings)));
    y -= height * 1.8;
    if r.shift != 0.0 {
        line(y, at[0], format!("zero at {}", label_text(r.shift, settings)));
        y -= height * 1.8;
    }
    let mut boxes = Vec::new();
    // What each row and total says, written in columns once all are known:
    // the height, the name and where it starts, the area, the volume, a note.
    let mut table: Vec<LegendRow> = Vec::new();
    let classes = bands.classes();
    // The highest differences on top.
    let shown: Vec<usize> = (0..classes.len()).rev().filter(|k| classes[*k].upper.min(range.1) > classes[*k].lower.max(range.0) || r.listed()).collect();
    let (top, floor) = (y - row, y - row * shown.len() as f64);
    for (n, k) in shown.iter().enumerate() {
        let class = &classes[*k];
        let bottom = y - row;
        let corner = |x: f64, y: f64| Vector3::new(x, y, 0.0);
        let plain = r.plain(class.side);
        if !plain {
            let mut square = Solid::new(corner(at[0], bottom), corner(at[0] + width, bottom), corner(at[0], y), corner(at[0] + width, y));
            square.common.color = colour(class.colour);
            boxes.push(EntityType::Solid(Box::new(square)));
        } else if !fade {
            boxes.push(outline([at[0], bottom], [at[0] + width, y]));
        }
        let tx = at[0] + width + height;
        if !fade {
            let (lower, upper) = (class.lower, class.upper);
            let limits = match (lower.is_finite(), upper.is_finite()) {
                (true, true) => format!("{} .. {}", label_text(lower, settings), label_text(upper, settings)),
                (false, _) => format!("< {}", label_text(upper, settings)),
                _ => format!("> {}", label_text(lower, settings)),
            };
            let measured = &q.classes[*k];
            let note = if plain { "not colored" } else { "" };
            // Within the tolerance cut and fill add up: the net keeps its sign.
            let net = class.side == Side::Within && measured.volume.abs() >= 0.005;
            let volume = if net { format!("{:+.2}", measured.volume) } else { format!("{:.2}", measured.volume.abs()) };
            table.push((bottom + height * 0.5, limits, tx, format!("{:.1} m2", measured.area), format!("{volume} m3"), note));
        } else {
            let edge = if n == 0 {
                Some(range.1)
            } else if n + 1 == shown.len() {
                Some(range.0)
            } else if class.side == Side::Within && top - bottom >= height * 1.2 && bottom - floor >= height * 1.2 {
                Some(0.0)
            } else {
                None
            };
            if let Some(v) = edge {
                line(bottom, tx, label_text(v, settings));
            }
        }
        y = bottom;
    }
    // A fade has no row a class: one empty box for the whole side.
    if fade {
        for side in [Side::Cut, Side::Fill] {
            let rows: Vec<usize> = (0..shown.len()).filter(|n| classes[shown[*n]].side == side).collect();
            if let (true, Some(first), Some(last)) = (r.plain(side), rows.first(), rows.last()) {
                let (high, low) = (top + row - row * *first as f64, top + row - row * (*last + 1) as f64);
                boxes.push(outline([at[0], low], [at[0] + width, high]));
                line((high + low) / 2.0 - height * 0.5, at[0] + width + height, "not colored".to_string());
            }
        }
    }
    y -= height * 2.0;
    let t = q.totals;
    let mut total = |name: &str, area: Option<f64>, volume: String| {
        table.push((y, name.to_string(), at[0], area.map_or(String::new(), |a| format!("{a:.1} m2")), volume, ""));
        y -= height * 1.8;
    };
    total("Cut", Some(t.cut_area), format!("{:.2} m3", t.cut_volume));
    total("Fill", Some(t.fill_area), format!("{:.2} m3", t.fill_volume));
    if t.zero_area >= 0.05 {
        total("At zero", Some(t.zero_area), String::new());
    }
    total("Net", None, format!("{:+.2} m3", t.net()));

    // Names to the left; areas and volumes end on a line each.
    let wide = |s: &str| Room::width(s.chars().count(), height);
    let widest = |of: &dyn Fn(&LegendRow) -> f64| table.iter().map(of).fold(0.0, f64::max);
    let areas = widest(&|row| row.2 + wide(&row.1)) + height + widest(&|row| wide(&row.3));
    let volumes = areas + height + widest(&|row| wide(&row.4));
    for (y, name, x, area, volume, note) in &table {
        texts.push(EntityType::Text(Box::new(text(name.clone(), [*x, *y], height, 0.0, false))));
        for (value, edge) in [(area, areas), (volume, volumes)] {
            if !value.is_empty() {
                texts.push(EntityType::Text(Box::new(ending(value.clone(), [edge, *y], height))));
            }
        }
        if !note.is_empty() {
            texts.push(EntityType::Text(Box::new(text(note.to_string(), [volumes + height, *y], height, 0.0, false))));
        }
    }
    out.extend(boxes.into_iter().chain(texts).map(|e| (LAYER_LEGEND, e)));
}

/// Hands the picked boundary back to the panel; alone, it comes back as it
/// was.
pub const PICKED: &str = "_CUTFILLMAP_PICKED";

/// The boundary the panel steps aside for, ended by Enter.
#[derive(Default)]
pub struct BoundaryPickCommand {
    picked: Option<Handle>,
}

/// Whether an object can limit a cut/fill map: a closed polyline.
pub fn is_boundary(entity: &EntityType) -> bool {
    super::surface_offset::is_outline(entity) && !matches!(entity, EntityType::Circle(_))
}

impl CadCommand for BoundaryPickCommand {
    fn name(&self) -> &'static str {
        NAME
    }

    fn prompt(&self) -> String {
        crate::t!("Select the closed boundary, then press Enter:").into_owned()
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn on_point(&mut self, _pt: glam::DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        let handle = self.picked.map(|h| format!(" {:X}", h.value())).unwrap_or_default();
        CmdResult::Dispatch(format!("{PICKED}{handle}"))
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Dispatch(PICKED.into())
    }

    fn selection_entities(&self) -> Option<&dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn selection_entities_mut(&mut self) -> Option<&mut dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for BoundaryPickCommand {
    fn is_selection_gathering(&self) -> bool {
        true
    }
    fn on_selection_complete(&mut self, _handles: Vec<Handle>) -> CmdResult {
        CmdResult::NeedPoint
    }
}

impl crate::command::SelectionEntities for BoundaryPickCommand {
    fn needs_selection_entities(&self) -> bool {
        true
    }
    fn inject_selection_entities(&mut self, entities: Vec<SelectionEntity>) {
        self.picked = entities.iter().find(|e| is_boundary(&e.entity)).map(|e| e.handle);
    }
}

#[cfg(test)]
#[path = "cutfill_map_tests.rs"]
mod tests;
