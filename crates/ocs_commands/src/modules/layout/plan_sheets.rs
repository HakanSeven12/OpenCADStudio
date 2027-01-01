// PLANSHEETS — splits a plan too large for one sheet over several layouts.
//
// PLANSHEETS opens a window with the settings, and -PLANSHEETS asks for them:
//
//   Specify first corner of the plan area or [Change]:
//   Specify opposite corner:
//   Enter paper size (width,height or a name such as A3) or [Turn] <420,297 mm>:
//   Enter scale, such as 1:75:
//   Enter margin on the paper, or left,right,top,bottom <10 mm>:
//   Enter overlap of the views on the paper <10 mm>:
//   6 sheets (3 across, 2 down). Enter a name for the set <Plan>:
//
// The paper and the scale are given and the number of sheets follows from
// them. Change asks the same for a set made before, over its own area.
// Neighbours share a match line in the middle of their overlap.

use glam::{DVec2, DVec3, Vec2Swizzles};

use super::mview::read_scale;
pub use crate::command::requests::{
    PlanSheetsRequest as Request, PlanSheetsSettings as Settings, SheetMargins as Margins,
    SheetTitleBlock as TitleBlock,
};
use crate::command::result::HostRequest;
use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::scene::model::wire_model::WireModel;
use crate::scene::plan_sheets::KeyPlan;
use crate::{t, tf};
use ocs_model::catalog::paper_catalog::{self, Orientation, PaperUnits};

pub const NAME: &str = "PLANSHEETS";
/// What brings the settings window back after its area was picked, with the
/// middle, the size and the turn of it, or was not.
pub const AREA_PICKED: &str = "PLANSHEETS_AREA_PICKED ";
pub const AREA_CANCELLED: &str = "PLANSHEETS_AREA_CANCELLED";

/// The most sheets a run makes: a mistyped scale must not fill the drawing.
pub const MOST_SHEETS: usize = 500;

impl Margins {
    pub fn all(margin: f64) -> Self {
        Self::from([margin; 4])
    }

    /// Left, right, top and bottom.
    pub fn sides(self) -> [f64; 4] {
        [self.left, self.right, self.top, self.bottom]
    }

    /// What they leave of `paper`.
    fn room(self, paper: DVec2) -> DVec2 {
        paper - DVec2::new(self.left + self.right, self.top + self.bottom)
    }

    /// The middle of the room they leave on `paper`, from its lower left
    /// corner.
    pub fn middle(self, paper: DVec2) -> DVec2 {
        DVec2::new(self.left, self.bottom) + self.room(paper) / 2.0
    }
}

impl From<[f64; 4]> for Margins {
    fn from([left, right, top, bottom]: [f64; 4]) -> Self {
        Self {
            left,
            right,
            top,
            bottom,
        }
    }
}

/// The sheets a plan takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub columns: usize,
    pub rows: usize,
    /// The viewport on each sheet, in millimetres.
    pub view: DVec2,
    /// What each sheet shows the middle of, in the world: along the top row
    /// from the left, then the row below it.
    pub centres: Vec<DVec2>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GridError {
    NoRoom,
    /// The number of sheets it would take.
    TooMany(f64),
}

impl GridError {
    pub fn message(self) -> String {
        match self {
            Self::NoRoom => t!(
                "PLANSHEETS: the margins and the overlap leave no room for a view on this paper."
            )
            .into_owned(),
            Self::TooMany(count) => tf!(
                "PLANSHEETS: this takes {} sheets and the most is {}. Use a smaller scale or a larger paper.",
                format!("{count:.0}"),
                MOST_SHEETS
            )
            .into_owned(),
        }
    }
}

impl Settings {
    /// The sheets that cover the area, centred on it.
    pub fn grid(&self) -> Result<Grid, GridError> {
        let view = self.margins.room(self.paper);
        let step = view - DVec2::splat(self.overlap);
        // Also refuses NaN.
        if !(view.min_element() >= 1.0 && step.min_element() >= 1.0) {
            return Err(GridError::NoRoom);
        }
        let area = self.size * self.factor;
        // An area that fits to a rounding error takes no further sheet.
        let count =
            |area: f64, view: f64, step: f64| 1.0 + ((area - view) / step - 1e-6).ceil().max(0.0);
        let (columns, rows) = (count(area.x, view.x, step.x), count(area.y, view.y, step.y));
        let total = columns * rows;
        if total.is_nan() || total > MOST_SHEETS as f64 {
            return Err(GridError::TooMany(total));
        }
        let step = step / self.factor;
        let to_world = DVec2::from_angle(-self.twist);
        let (columns, rows) = (columns as usize, rows as usize);
        let centres = (0..rows)
            .flat_map(|row| (0..columns).map(move |column| (row, column)))
            .map(|(row, column)| {
                let across = column as f64 - (columns - 1) as f64 / 2.0;
                let up = (rows - 1) as f64 / 2.0 - row as f64;
                self.centre + to_world.rotate(DVec2::new(across * step.x, up * step.y))
            })
            .collect();
        Ok(Grid {
            columns,
            rows,
            view,
            centres,
        })
    }
}

/// The height of a "continued on" label on the paper, and the room left
/// around it, in millimetres.
pub const LABEL_HEIGHT: f64 = 3.0;
const LABEL_GAP: f64 = 1.5;

/// Where a sheet ends and a neighbour goes on. Millimetres on the paper,
/// from its lower left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MatchLine {
    pub ends: [DVec2; 2],
    /// The middle of its label.
    pub label: DVec2,
    /// It runs up the sheet, and its label with it.
    pub upright: bool,
    /// The sheet that goes on there, counted from 0.
    pub other: usize,
}

impl Settings {
    /// The match lines of sheet `index` of `grid`, one for each neighbour.
    /// They are in the middle of the overlap, so both sheets mark the same
    /// line of the plan, and they stop at each other.
    pub fn match_lines(&self, grid: &Grid, index: usize) -> Vec<MatchLine> {
        let (row, column) = (index / grid.columns, index % grid.columns);
        let edge = grid.view / 2.0;
        let cut = edge - DVec2::splat(self.overlap / 2.0);
        // Left, right, down, up.
        let others = [
            (column > 0).then(|| index - 1),
            (column + 1 < grid.columns).then(|| index + 1),
            (row + 1 < grid.rows).then(|| index + grid.columns),
            (row > 0).then(|| index - grid.columns),
        ];
        let reach = |side: usize| {
            let along = if side < 2 { 0 } else { 1 };
            if others[side].is_some() {
                cut[along]
            } else {
                edge[along]
            }
        };
        // The label goes outside its line, where the neighbour shows the plan
        // too, or inside when the paper ends too soon.
        let out = LABEL_GAP + LABEL_HEIGHT / 2.0;
        let Margins {
            left,
            right,
            top,
            bottom,
        } = self.margins;
        let margins = [left, right, bottom, top];
        let middle = self.margins.middle(self.paper);
        others
            .into_iter()
            .enumerate()
            .filter_map(|(side, other)| {
                let upright = side < 2;
                let sign = if side % 2 == 0 { -1.0 } else { 1.0 };
                let (at, low, high) = if upright {
                    (cut.x, -reach(2), reach(3))
                } else {
                    (cut.y, -reach(0), reach(1))
                };
                let point = |across: f64, along: f64| {
                    let p = DVec2::new(sign * across, along);
                    middle + if upright { p } else { p.yx() }
                };
                let out = if self.overlap / 2.0 + margins[side] >= 2.0 * out {
                    out
                } else {
                    -out
                };
                Some(MatchLine {
                    ends: [point(at, low), point(at, high)],
                    label: point(at + out, (low + high) / 2.0),
                    upright,
                    other: other?,
                })
            })
            .collect()
    }
}

/// The long side of a sheet on the key plan, the most of the view the key plan
/// takes each way, and the room around it, in millimetres.
const KEY_CELL: f64 = 12.0;
const KEY_SHARE: f64 = 0.25;
const KEY_GAP: f64 = 3.0;
/// A sheet smaller than this on the key plan cannot be told from the next one.
const KEY_LEAST: f64 = 1.0;
/// The room around a name in its cell, and the heights it can have.
const KEY_TEXT_GAP: f64 = 1.0;
const KEY_TEXT: [f64; 5] = [2.5, 2.0, 1.8, 1.5, 1.25];

impl Settings {
    /// The key plan of `grid`, whose layouts are `names`: in the upper right
    /// corner of the view, inside the match lines. None for one sheet, and for
    /// so many in a row that they cannot be told apart.
    pub fn key_plan(&self, grid: &Grid, names: &[String]) -> Option<KeyPlan> {
        if grid.centres.len() < 2 {
            return None;
        }
        let step = grid.view - DVec2::splat(self.overlap);
        let count = DVec2::new(grid.columns as f64, grid.rows as f64);
        // The cells meet at the match lines, and the outer ones go on to the
        // edge of their view.
        let whole = step * count + DVec2::splat(self.overlap);
        let size =
            (KEY_CELL / step.max_element()).min((grid.view * KEY_SHARE / whole).min_element());
        if (step * size).min_element() < KEY_LEAST {
            return None;
        }
        let edge = |at: usize, count: usize, step: f64| {
            let outer = if at == 0 {
                0.0
            } else if at == count {
                self.overlap
            } else {
                self.overlap / 2.0
            };
            at as f64 * step + outer
        };
        let cells: Vec<[DVec2; 2]> = (0..grid.centres.len())
            .map(|index| {
                let column = index % grid.columns;
                let up = grid.rows - 1 - index / grid.columns;
                let corner = |right: usize, above: usize| {
                    let at = DVec2::new(
                        edge(column + right, grid.columns, step.x),
                        edge(up + above, grid.rows, step.y),
                    );
                    (at - whole) * size
                };
                [corner(0, 0), corner(1, 1)]
            })
            .collect();
        let text_height = KEY_TEXT.into_iter().find(|height| {
            cells.iter().zip(names).all(|([min, max], name)| {
                name_fits(
                    name,
                    *max - *min - DVec2::splat(2.0 * KEY_TEXT_GAP),
                    *height,
                )
            })
        });
        Some(KeyPlan {
            corner: self.margins.middle(self.paper) + grid.view / 2.0
                - DVec2::splat(self.overlap / 2.0 + KEY_GAP),
            cells,
            text_height,
            text_gap: KEY_TEXT_GAP,
        })
    }
}

/// Whether `name` fits in `room`, broken between its words. A letter is taken
/// as wide as it is high, which is more than most fonts need.
fn name_fits(name: &str, room: DVec2, height: f64) -> bool {
    let width = |word: &str| -> f64 {
        word.chars()
            .map(|c| if c >= '\u{2E80}' { 1.5 } else { 1.0 })
            .sum::<f64>()
            * height
    };
    let (mut lines, mut used) = (1.0, 0.0);
    for word in name.split_whitespace() {
        let word = width(word);
        if word > room.x {
            return false;
        }
        if used > 0.0 && used + height + word > room.x {
            lines += 1.0;
            used = word;
        } else {
            used += word + if used > 0.0 { height } else { 0.0 };
        }
    }
    // Lines are 5/3 of the height apart.
    height * (1.0 + (lines - 1.0) * 5.0 / 3.0) <= room.y
}

/// The name of the layout of sheet `number` of `set`, numbered so the names
/// sort.
pub fn layout_name(set: &str, number: usize, last: usize) -> String {
    let width = last.to_string().len().max(2);
    format!("{set} {number:0width$}")
}

/// A paper as it is seen, in millimetres, and the unit its distances are typed
/// and shown in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paper {
    pub size: DVec2,
    pub units: PaperUnits,
}

impl Paper {
    /// A paper of `size` in the unit of its paper size, whatever a page setup
    /// says, or in `otherwise` when it is of no catalogue.
    pub fn new(size: DVec2, otherwise: PaperUnits) -> Self {
        let known = paper_catalog::match_dimensions_mm(size.x, size.y);
        Self {
            size,
            units: known.map_or(otherwise, |paper| paper.units),
        }
    }
}

/// The margin and the overlap of a new set: 10 mm, or half an inch.
pub fn usual_gap(units: PaperUnits) -> f64 {
    match units {
        PaperUnits::Millimeters => 10.0,
        PaperUnits::Inches => 12.7,
    }
}

/// `mm` on a paper in `to` that was in `from`: the usual gap becomes the usual
/// one there, and any other stays as long as it is.
pub fn gap_in(mm: f64, from: PaperUnits, to: PaperUnits) -> f64 {
    if (mm - usual_gap(from)).abs() < 1e-6 {
        usual_gap(to)
    } else {
        mm
    }
}

/// A paper distance as it can be typed back.
pub fn shown(units: PaperUnits, mm: f64) -> String {
    let value = format!("{:.4}", units.from_mm(mm));
    value
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

fn shown_with_unit(units: PaperUnits, mm: f64) -> String {
    format!("{} {}", shown(units, mm), units.short_label())
}

/// Margins as they can be typed back, with the unit.
fn shown_margins(units: PaperUnits, margins: Margins) -> String {
    if margins == Margins::all(margins.left) {
        return shown_with_unit(units, margins.left);
    }
    let sides = margins.sides().map(|side| shown(units, side)).join(",");
    format!("{sides} {}", units.short_label())
}

/// A typed paper distance, in millimetres.
pub fn read_distance(units: PaperUnits, text: &str) -> Option<f64> {
    units
        .read(text.trim())
        .map(|value| units.to_mm(value))
        .filter(|value| *value >= 0.0)
}

/// The margins `text` asks for: one for all sides, or the left, right, top and
/// bottom one.
fn read_margins(units: PaperUnits, text: &str) -> Option<Margins> {
    if let Some(margin) = read_distance(units, text) {
        return Some(Margins::all(margin));
    }
    let sides: Vec<f64> = text
        .split(',')
        .map(|side| read_distance(units, side))
        .collect::<Option<_>>()?;
    <[f64; 4]>::try_from(sides).ok().map(Margins::from)
}

/// What the command needs of the drawing.
#[derive(Clone, Debug, Default)]
pub struct Drawing {
    /// The sets made before.
    pub sets: Vec<(String, Settings)>,
    /// The page of each layout.
    pub pages: Vec<(String, Paper)>,
    /// The listed scales, as (name, paper units per drawing unit).
    pub scales: Vec<(String, f64)>,
    /// Paper units in one drawing unit, for a typed `1:75`.
    pub sheet_unit: f64,
    /// The drawing is in inches or feet, so a new paper is in inches.
    pub inches: bool,
    /// The turn of the plan view the corners are picked in.
    pub twist: f64,
    /// The view templates of the drawing.
    pub view_templates: Vec<ViewTemplate>,
}

/// A view template that the viewports of a set can follow.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewTemplate {
    pub id: i64,
    pub name: String,
    pub scale: Option<String>,
}

impl Drawing {
    /// What a new set starts with. It has no area and no scale yet.
    pub fn new_settings(&self) -> Settings {
        let landscape = |paper: &paper_catalog::PaperSize| Paper {
            size: paper.sheet_mm(Orientation::Landscape).into(),
            units: paper.units,
        };
        let default = landscape(paper_catalog::default_paper());
        let page = self.pages.first().map_or(default, |(_, page)| *page);
        // The program gives every new layout this page, so in a drawing in
        // inches it is not a paper that the user chose.
        let paper = if self.inches && page.size.abs_diff_eq(default.size, 0.01) {
            paper_catalog::resolve("Letter").map_or(page, |letter| landscape(&letter))
        } else {
            page
        };
        let gap = usual_gap(paper.units);
        Settings {
            centre: DVec2::ZERO,
            size: DVec2::ZERO,
            twist: self.twist,
            paper: paper.size,
            margins: Margins::all(gap),
            overlap: gap,
            scale: String::new(),
            factor: 0.0,
            view_template: None,
            title_block: None,
        }
    }

    /// The unit of the drawing, which its scales are in.
    fn own_units(&self) -> PaperUnits {
        if self.inches {
            PaperUnits::Inches
        } else {
            PaperUnits::Millimeters
        }
    }

    /// The unit of the paper of `settings`: that of the paper size, or for a
    /// size of no catalogue that of a layout with such a page.
    pub fn units_of(&self, settings: &Settings) -> PaperUnits {
        let page = self
            .pages
            .iter()
            .find(|(_, page)| page.size.abs_diff_eq(settings.paper, 0.01));
        let otherwise = page.map_or_else(|| self.own_units(), |(_, page)| page.units);
        Paper::new(settings.paper, otherwise).units
    }

    /// The paper `text` asks for: a width and a height, the name of a layout
    /// to take the page of, or the name of a paper, turned as `shown`. Plain
    /// numbers are in the unit of `shown`.
    pub fn read_paper(&self, text: &str, shown: Paper) -> Option<Paper> {
        if let Some((_, page)) = self
            .pages
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(text))
        {
            return Some(*page);
        }
        if let Some(paper) = paper_catalog::resolve(text) {
            let orientation = if shown.size.x < shown.size.y {
                Orientation::Portrait
            } else {
                Orientation::Landscape
            };
            return Some(Paper {
                size: paper.sheet_mm(orientation).into(),
                units: paper.units,
            });
        }
        let (w, h) = text
            .split_once(',')
            .or_else(|| text.split_once(['x', 'X']))?;
        let read = |text| read_distance(shown.units, text).filter(|value| *value > 0.0);
        Some(Paper {
            size: DVec2::new(read(w)?, read(h)?),
            units: PaperUnits::named_in(w)
                .or_else(|| PaperUnits::named_in(h))
                .unwrap_or(shown.units),
        })
    }

    /// The first unused name of `Plan`, `Plan 2` ..
    pub fn default_name(&self) -> String {
        let taken = |set: &str| {
            let first = format!("{set} 01");
            self.set_named(set).is_some()
                || self
                    .pages
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(&first))
        };
        let plan = t!("Plan").into_owned();
        if !taken(&plan) {
            return plan;
        }
        (2..)
            .map(|n| format!("{plan} {n}"))
            .find(|name| !taken(name))
            .unwrap_or(plan)
    }

    pub fn set_named(&self, name: &str) -> Option<&(String, Settings)> {
        self.sets
            .iter()
            .find(|(set, _)| set.eq_ignore_ascii_case(name))
    }

    /// The scale `text` asks for, as its name and the millimetres of paper for
    /// one drawing unit.
    pub fn read_scale(&self, text: &str) -> Option<(String, f64)> {
        read_scale(text, &self.scales, self.sheet_unit)
            .map(|(label, factor, _)| (label, self.own_units().to_mm(factor)))
    }

    /// Why a new set cannot have the name `name`.
    pub fn name_problem(&self, name: &str) -> Option<String> {
        if name.contains(|c: char| c.is_control() || "<>/\\\":;?*|,=`".contains(c)) {
            return Some(
                tf!("PLANSHEETS: \"{}\" cannot be part of a layout name.", name).into_owned(),
            );
        }
        self.set_named(name).map(|(set, _)| {
            tf!(
                "PLANSHEETS: there is a set named \"{}\" already. Use another name, or the Change option.",
                set
            )
            .into_owned()
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    First,
    Second,
    ChooseSet,
    Paper,
    Scale,
    Margin,
    Overlap,
    Name,
}

pub struct PlanSheetsCommand {
    drawing: Drawing,
    step: Step,
    first: DVec3,
    settings: Settings,
    /// The unit of the chosen paper.
    units: PaperUnits,
    /// The set being changed.
    changing: Option<String>,
    area_only: bool,
}

impl PlanSheetsCommand {
    pub fn new(drawing: Drawing) -> Self {
        let settings = drawing.new_settings();
        Self {
            units: drawing.units_of(&settings),
            drawing,
            step: Step::First,
            first: DVec3::ZERO,
            settings,
            changing: None,
            area_only: false,
        }
    }

    /// Asks for the two corners only, for the settings window, and hands them
    /// back with [`AREA_PICKED`] or [`AREA_CANCELLED`].
    pub fn pick_area(twist: f64) -> Self {
        Self {
            area_only: true,
            ..Self::new(Drawing {
                twist,
                ..Drawing::default()
            })
        }
    }

    fn read_paper(&self, text: &str) -> Option<Paper> {
        let shown = Paper {
            size: self.settings.paper,
            units: self.units,
        };
        self.drawing.read_paper(text, shown)
    }

    /// Goes on with `paper` and its unit. A set made before keeps its margins
    /// and its overlap.
    fn take_paper(&mut self, paper: Paper) {
        let from = std::mem::replace(&mut self.units, paper.units);
        self.settings.paper = paper.size;
        if self.changing.is_none() {
            let gap = |mm| gap_in(mm, from, paper.units);
            self.settings.margins = self.settings.margins.sides().map(gap).into();
            self.settings.overlap = gap(self.settings.overlap);
        }
    }

    fn shown_paper(&self) -> String {
        let paper = self.settings.paper;
        format!(
            "{},{}",
            shown(self.units, paper.x),
            shown_with_unit(self.units, paper.y)
        )
    }

    fn next(&mut self, step: Step) -> CmdResult {
        self.step = step;
        CmdResult::NeedPoint
    }

    fn choose_set(&mut self, name: &str) -> CmdResult {
        let Some((set, settings)) = self.drawing.set_named(name).cloned() else {
            return CmdResult::ReportError(
                tf!("PLANSHEETS: there is no set of sheets named \"{}\".", name).into_owned(),
            );
        };
        self.changing = Some(set);
        self.units = self.drawing.units_of(&settings);
        self.settings = settings;
        self.next(Step::Paper)
    }

    fn finish(&self, set: String) -> CmdResult {
        CmdResult::Request(HostRequest::PlanSheets(Box::new(Request {
            set,
            settings: self.settings.clone(),
            change: self.changing.is_some(),
        })))
    }

    /// The overlap is answered: the sheets are known.
    fn after_overlap(&mut self) -> CmdResult {
        if let Err(error) = self.settings.grid() {
            // The paper, the scale and the distances decide it together.
            self.step = Step::Paper;
            return CmdResult::ReportError(error.message());
        }
        match self.changing.clone() {
            Some(set) => self.finish(set),
            None => self.next(Step::Name),
        }
    }

    fn name_set(&self, name: &str) -> CmdResult {
        if let Some(problem) = self.drawing.name_problem(name) {
            return CmdResult::ReportError(problem);
        }
        self.finish(name.to_string())
    }

    /// The area between two corners of a box drawn square to the screen.
    fn take_area(&mut self, second: DVec3) -> bool {
        let span = (second - self.first).truncate();
        let size = DVec2::from_angle(self.settings.twist).rotate(span).abs();
        if size.min_element() < 1e-6 {
            return false;
        }
        self.settings.size = size;
        self.settings.centre = (self.first + second).truncate() / 2.0;
        true
    }

    /// The corners of a box of `size` about `centre`, closed.
    fn outline(&self, centre: DVec2, size: DVec2) -> impl Iterator<Item = [f64; 3]> + use<> {
        let to_world = DVec2::from_angle(-self.settings.twist);
        let half = size / 2.0;
        [
            (-1.0, -1.0),
            (1.0, -1.0),
            (1.0, 1.0),
            (-1.0, 1.0),
            (-1.0, -1.0),
        ]
        .into_iter()
        .map(move |(x, y)| {
            let p = centre + to_world.rotate(DVec2::new(x, y) * half);
            [p.x, p.y, 0.0]
        })
    }
}

impl CadCommand for PlanSheetsCommand {
    fn name(&self) -> &'static str {
        NAME
    }

    fn prompt(&self) -> String {
        match self.step {
            Step::First if self.drawing.sets.is_empty() => {
                t!("PLANSHEETS  Specify first corner of the plan area:").into_owned()
            }
            Step::First => {
                t!("PLANSHEETS  Specify first corner of the plan area or [Change]:").into_owned()
            }
            Step::Second => t!("PLANSHEETS  Specify opposite corner:").into_owned(),
            Step::ChooseSet => {
                let first = self.drawing.sets.first().map_or("", |(set, _)| set);
                tf!(
                    "PLANSHEETS  Enter the name of the set to change <{}>:",
                    first
                )
                .into_owned()
            }
            Step::Paper => tf!(
                "PLANSHEETS  Enter paper size (width,height or a name such as A3) or [Turn] <{}>:",
                self.shown_paper()
            )
            .into_owned(),
            Step::Scale if self.settings.scale.is_empty() => {
                t!("PLANSHEETS  Enter scale, such as 1:75:").into_owned()
            }
            Step::Scale => tf!(
                "PLANSHEETS  Enter scale, such as 1:75 <{}>:",
                self.settings.scale
            )
            .into_owned(),
            Step::Margin => tf!(
                "PLANSHEETS  Enter margin on the paper, or left,right,top,bottom <{}>:",
                shown_margins(self.units, self.settings.margins)
            )
            .into_owned(),
            Step::Overlap => tf!(
                "PLANSHEETS  Enter overlap of the views on the paper <{}>:",
                shown_with_unit(self.units, self.settings.overlap)
            )
            .into_owned(),
            Step::Name => {
                let (columns, rows) = self
                    .settings
                    .grid()
                    .map_or((0, 0), |grid| (grid.columns, grid.rows));
                tf!(
                    "PLANSHEETS  Sheets: {} ({} across, {} down). Enter a name for the set <{}>:",
                    columns * rows,
                    columns,
                    rows,
                    self.drawing.default_name()
                )
                .into_owned()
            }
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        let named = |name: &String| CmdOption::new(name, name);
        match self.step {
            Step::First if !self.drawing.sets.is_empty() => {
                vec![CmdOption::new(t!("Change").as_ref(), "C")]
            }
            Step::ChooseSet => self
                .drawing
                .sets
                .iter()
                .map(|(set, _)| named(set))
                .collect(),
            Step::Paper => vec![CmdOption::new(t!("Turn").as_ref(), "T")],
            Step::Scale => self
                .drawing
                .scales
                .iter()
                .map(|(name, _)| named(name))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::First if !self.drawing.sets.is_empty() => InputKind::SingleToken,
            Step::First | Step::Second => InputKind::Point,
            _ => InputKind::FreeText,
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        self.step == Step::First && !self.drawing.sets.is_empty()
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            Step::First => {
                self.first = pt;
                self.next(Step::Second)
            }
            Step::Second => {
                if !self.take_area(pt) {
                    return CmdResult::NeedPoint;
                }
                if self.area_only {
                    let Settings {
                        centre,
                        size,
                        twist,
                        ..
                    } = &self.settings;
                    return CmdResult::Dispatch(format!(
                        "{AREA_PICKED}{} {} {} {} {twist}",
                        centre.x, centre.y, size.x, size.y
                    ));
                }
                self.next(Step::Paper)
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        if self.area_only {
            CmdResult::Dispatch(AREA_CANCELLED.to_string())
        } else {
            CmdResult::Cancel
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            _ if self.area_only => self.on_escape(),
            Step::First | Step::Second => CmdResult::Cancel,
            Step::ChooseSet => match self.drawing.sets.first().cloned() {
                Some((set, _)) => self.choose_set(&set),
                None => CmdResult::Cancel,
            },
            Step::Paper => self.next(Step::Scale),
            // There is no scale to go on with until one is typed.
            Step::Scale if self.settings.scale.is_empty() => CmdResult::NeedPoint,
            Step::Scale => self.next(Step::Margin),
            Step::Margin => self.next(Step::Overlap),
            Step::Overlap => self.after_overlap(),
            Step::Name => self.finish(self.drawing.default_name()),
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let text = text.trim();
        let word = text.trim_start_matches('_').to_ascii_uppercase();
        if text.is_empty() {
            return Some(self.on_enter());
        }
        let not_a_distance = || {
            CmdResult::ReportError(
                tf!("PLANSHEETS: \"{}\" is not a distance on the paper.", text).into_owned(),
            )
        };
        Some(match self.step {
            Step::First if matches!(word.as_str(), "C" | "CHANGE") => {
                if self.drawing.sets.is_empty() {
                    return None;
                }
                self.next(Step::ChooseSet)
            }
            Step::First | Step::Second => return None,
            Step::ChooseSet => self.choose_set(text),
            Step::Paper if matches!(word.as_str(), "T" | "TURN") => {
                self.settings.paper = self.settings.paper.yx();
                CmdResult::NeedPoint
            }
            Step::Paper => match self.read_paper(text) {
                Some(paper) => {
                    self.take_paper(paper);
                    self.next(Step::Scale)
                }
                None => CmdResult::ReportError(
                    tf!("PLANSHEETS: \"{}\" is not a paper size.", text).into_owned(),
                ),
            },
            Step::Scale => match self.drawing.read_scale(text) {
                Some((label, factor)) => {
                    self.settings.scale = label;
                    self.settings.factor = factor;
                    self.next(Step::Margin)
                }
                None => CmdResult::ReportError(
                    tf!("PLANSHEETS: \"{}\" is not a scale.", text).into_owned(),
                ),
            },
            Step::Margin => match read_margins(self.units, text) {
                Some(margins) => {
                    self.settings.margins = margins;
                    self.next(Step::Overlap)
                }
                None => not_a_distance(),
            },
            Step::Overlap => match read_distance(self.units, text) {
                Some(overlap) => {
                    self.settings.overlap = overlap;
                    self.after_overlap()
                }
                None => not_a_distance(),
            },
            Step::Name => self.name_set(text),
        })
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        let points: Vec<[f64; 3]> = match self.step {
            Step::First | Step::ChooseSet => return None,
            Step::Second => {
                if !self.take_area(pt) {
                    return None;
                }
                self.outline(self.settings.centre, self.settings.size)
                    .collect()
            }
            // The sheets, as soon as the scale tells how large they are.
            Step::Margin | Step::Overlap | Step::Name if self.settings.grid().is_ok() => {
                let grid = self.settings.grid().ok()?;
                let size = grid.view / self.settings.factor;
                let mut points = Vec::new();
                for centre in grid.centres {
                    // One closed loop per sheet, NaN between them.
                    if !points.is_empty() {
                        points.push([f64::NAN; 3]);
                    }
                    points.extend(self.outline(centre, size));
                }
                points
            }
            _ => self
                .outline(self.settings.centre, self.settings.size)
                .collect(),
        };
        Some(WireModel::solid_f64(
            "plan_sheets_preview".to_string(),
            points,
            WireModel::CYAN,
            false,
        ))
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for PlanSheetsCommand {
    fn picks_rectangle_corner(&self) -> bool {
        matches!(self.step, Step::Second)
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["PLANSHEETS", "-PLANSHEETS"]
}); // PlanSheetsCommand

#[cfg(test)]
#[path = "plan_sheets_tests.rs"]
mod tests;
