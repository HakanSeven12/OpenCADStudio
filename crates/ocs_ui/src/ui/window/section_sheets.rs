//! The SECTIONSHEETS panel: the alignment and stations, the surfaces with
//! their colours, the cut and fill pair, the crossfalls, how a section is
//! drawn and the paper. It builds the same command line as typing it, so
//! what is still needed is said the same way. Make sheets makes the set (or
//! makes it again under its name); a set already in the drawing can be
//! loaded into the panel or rebuilt with its own settings.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use crate::modules::civil::section_sheets::{parse, Command, Request};
use crate::modules::civil::sections::sheet::marks::Said;
use crate::modules::civil::sections::sheet::{StringColumns, StringPlace, StringText};
use crate::modules::civil::section_volumes::Stations;
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt};
use iced::widget::{
    Checkbox, Column, Row, Text, TextInput, button, checkbox, column, pick_list, row, scrollable,
    text, text_input,
};
use iced::{Element, Fill};

/// One surface's row in the panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfaceRow {
    pub name: Option<String>,
    pub colour: String,
    pub drawn: bool,
    pub row: bool,
    pub corners: bool,
    /// What its row and the legend call it; empty for its name.
    pub label: String,
    /// Its strings are the lines its definition was built from.
    pub strings: bool,
    /// Its strings are the lines on these layers, comma between.
    pub string_layers: String,
}

/// Lines on layers drawn as services.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServiceRow {
    pub layers: String,
    pub diameter: String,
    pub level: Option<String>,
}

/// The folded groups of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Descriptions,
    Strings,
    Crossings,
}

/// A set being worked out in the background.
#[derive(Clone, Debug)]
pub struct Running {
    pub done: Arc<AtomicUsize>,
    pub total: usize,
}

/// The words the pick lists show, and what each stands for.
fn string_texts() -> Vec<(String, StringText)> {
    vec![(t!("Name").into_owned(), StringText::Name), (t!("Description").into_owned(), StringText::Description)]
}

fn string_places() -> Vec<(String, StringPlace)> {
    vec![(t!("Over the section").into_owned(), StringPlace::Section), (t!("In the table").into_owned(), StringPlace::Table)]
}

fn string_columns() -> Vec<(String, StringColumns)> {
    vec![(t!("No").into_owned(), StringColumns::No), (t!("Beside the others").into_owned(), StringColumns::Yes), (t!("Only at strings").into_owned(), StringColumns::Only)]
}

fn levels() -> Vec<(String, Said)> {
    vec![(t!("Top").into_owned(), Said::Top), (t!("Centre").into_owned(), Said::Centre), (t!("Invert").into_owned(), Said::Invert)]
}

fn words<T>(list: Vec<(String, T)>) -> Vec<String> {
    list.into_iter().map(|(w, _)| w).collect()
}

fn word_of<T: PartialEq + Copy>(list: &[(String, T)], shown: &Option<String>) -> Option<T> {
    list.iter().find(|(w, _)| Some(w) == shown.as_ref()).map(|(_, v)| *v)
}

fn shown_of<T: PartialEq + Copy>(list: &[(String, T)], value: T) -> Option<String> {
    list.iter().find(|(_, v)| *v == value).map(|(w, _)| w.clone())
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub alignments: Vec<String>,
    pub surfaces: Vec<String>,
    pub groups: Vec<String>,
    pub blocks: Vec<String>,
    /// The sets of sheets already in the drawing.
    pub sets: Vec<String>,
    pub alignment: Option<String>,
    pub rows: Vec<SurfaceRow>,
    pub cut_fill: bool,
    pub base: Option<String>,
    pub design: Option<String>,
    pub crossfall: bool,
    pub crossfall_surface: Option<String>,
    pub steep: String,
    pub slope_decimals: String,
    pub use_group: bool,
    pub group: Option<String>,
    pub interval: String,
    pub start: String,
    pub end: String,
    pub key_points: bool,
    pub extra: String,
    pub gap: String,
    pub left: String,
    pub right: String,
    pub scale: String,
    pub exaggeration: String,
    pub columns: String,
    pub centre: String,
    pub table: String,
    pub merge: String,
    pub decimals: String,
    pub text_height: String,
    pub datum: String,
    pub paper_width: String,
    pub paper_height: String,
    pub margin: String,
    pub title_height: String,
    pub title: String,
    pub use_block: bool,
    pub block: Option<String>,
    pub first: String,
    pub total: String,
    pub name: String,
    /// The set chosen to load or rebuild.
    pub set: Option<String>,
    pub error: Option<String>,
    /// The groups open.
    pub open: Vec<Group>,
    /// Written on every sheet by the title.
    pub note: String,
    /// A note under the section at a chainage: chainage, text.
    pub notes: Vec<(String, String)>,
    pub string_text: Option<String>,
    pub string_place: Option<String>,
    pub string_columns: Option<String>,
    pub string_check: String,
    pub pipes: bool,
    pub bodies: bool,
    pub services_on: bool,
    pub services: Vec<ServiceRow>,
    /// Being worked out in the background.
    pub running: Option<Running>,
}

#[derive(Debug, Clone)]
pub enum SectionSheetsMsg {
    Alignment(String),
    Surface(usize, String),
    Colour(usize, String),
    Drawn(usize, bool),
    Row(usize, bool),
    Corners(usize, bool),
    AddSurface,
    RemoveSurface(usize),
    CutFill(bool),
    Base(String),
    Design(String),
    Crossfall(bool),
    CrossfallSurface(String),
    Steep(String),
    SlopeDecimals(String),
    UseGroup(bool),
    Group(String),
    Interval(String),
    Start(String),
    End(String),
    KeyPoints(bool),
    Extra(String),
    Gap(String),
    Left(String),
    Right(String),
    Scale(String),
    Exaggeration(String),
    Columns(String),
    Centre(String),
    Table(String),
    Merge(String),
    Decimals(String),
    TextHeight(String),
    Datum(String),
    PaperWidth(String),
    PaperHeight(String),
    Margin(String),
    TitleHeight(String),
    Title(String),
    UseBlock(bool),
    Block(String),
    First(String),
    Total(String),
    Name(String),
    Set(String),
    /// Put the chosen set's settings in the panel.
    Load,
    /// Make the chosen set again with its own settings.
    Rebuild,
    /// Make the sheets the panel asks for.
    Make,
    Fold(Group),
    Label(usize, String),
    Strings(usize, bool),
    StringLayers(usize, String),
    Note(String),
    AddNote,
    RemoveNote(usize),
    NoteChainage(usize, String),
    NoteText(usize, String),
    StringText(String),
    StringPlace(String),
    StringColumns(String),
    StringCheck(String),
    Pipes(bool),
    Bodies(bool),
    Services(bool),
    AddService,
    RemoveService(usize),
    ServiceLayers(usize, String),
    ServiceDiameter(usize, String),
    ServiceLevel(usize, String),
    /// Stop the set being worked out.
    Cancel,
    /// The set being worked out has finished.
    Done(u64),
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', ""))
}

fn number(v: f64) -> String {
    v.to_string()
}

impl State {
    pub fn update(&mut self, msg: SectionSheetsMsg) {
        use SectionSheetsMsg as M;
        self.error = None;
        let at = |rows: &mut Vec<SurfaceRow>, k: usize| rows.get_mut(k).map(|_| ()).is_some();
        match msg {
            M::Alignment(v) => self.alignment = Some(v),
            M::Surface(k, v) if at(&mut self.rows, k) => self.rows[k].name = Some(v),
            M::Colour(k, v) if at(&mut self.rows, k) => self.rows[k].colour = v,
            M::Drawn(k, v) if at(&mut self.rows, k) => self.rows[k].drawn = v,
            M::Row(k, v) if at(&mut self.rows, k) => self.rows[k].row = v,
            M::Corners(k, v) if at(&mut self.rows, k) => self.rows[k].corners = v,
            M::Label(k, v) if at(&mut self.rows, k) => self.rows[k].label = v,
            M::Strings(k, v) if at(&mut self.rows, k) => self.rows[k].strings = v,
            M::StringLayers(k, v) if at(&mut self.rows, k) => self.rows[k].string_layers = v,
            M::Surface(..) | M::Colour(..) | M::Drawn(..) | M::Row(..) | M::Corners(..) | M::Label(..) | M::Strings(..) | M::StringLayers(..) => {}
            M::Fold(g) => {
                if let Some(k) = self.open.iter().position(|o| *o == g) {
                    self.open.remove(k);
                } else {
                    self.open.push(g);
                }
            }
            M::Note(v) => self.note = v,
            M::AddNote => self.notes.push((String::new(), String::new())),
            M::RemoveNote(k) if k < self.notes.len() => {
                self.notes.remove(k);
            }
            M::NoteChainage(k, v) if k < self.notes.len() => self.notes[k].0 = v,
            M::NoteText(k, v) if k < self.notes.len() => self.notes[k].1 = v,
            M::RemoveNote(_) | M::NoteChainage(..) | M::NoteText(..) => {}
            M::StringText(v) => self.string_text = Some(v),
            M::StringPlace(v) => self.string_place = Some(v),
            M::StringColumns(v) => self.string_columns = Some(v),
            M::StringCheck(v) => self.string_check = v,
            M::Pipes(v) => self.pipes = v,
            M::Bodies(v) => self.bodies = v,
            M::Services(v) => {
                self.services_on = v;
                if v && self.services.is_empty() {
                    self.services.push(ServiceRow::default());
                }
            }
            M::AddService => self.services.push(ServiceRow::default()),
            M::RemoveService(k) if k < self.services.len() => {
                self.services.remove(k);
            }
            M::ServiceLayers(k, v) if k < self.services.len() => self.services[k].layers = v,
            M::ServiceDiameter(k, v) if k < self.services.len() => self.services[k].diameter = v,
            M::ServiceLevel(k, v) if k < self.services.len() => self.services[k].level = Some(v),
            M::RemoveService(_) | M::ServiceLayers(..) | M::ServiceDiameter(..) | M::ServiceLevel(..) => {}
            M::Cancel | M::Done(_) => {}
            M::AddSurface => self.rows.push(SurfaceRow { drawn: true, row: true, ..SurfaceRow::default() }),
            M::RemoveSurface(k) if k < self.rows.len() && self.rows.len() > 1 => {
                self.rows.remove(k);
            }
            M::RemoveSurface(_) => {}
            M::CutFill(v) => self.cut_fill = v,
            M::Base(v) => self.base = Some(v),
            M::Design(v) => self.design = Some(v),
            M::Crossfall(v) => self.crossfall = v,
            M::CrossfallSurface(v) => self.crossfall_surface = Some(v),
            M::Steep(v) => self.steep = v,
            M::SlopeDecimals(v) => self.slope_decimals = v,
            M::UseGroup(v) => self.use_group = v,
            M::Group(v) => self.group = Some(v),
            M::Interval(v) => self.interval = v,
            M::Start(v) => self.start = v,
            M::End(v) => self.end = v,
            M::KeyPoints(v) => self.key_points = v,
            M::Extra(v) => self.extra = v,
            M::Gap(v) => self.gap = v,
            M::Left(v) => self.left = v,
            M::Right(v) => self.right = v,
            M::Scale(v) => self.scale = v,
            M::Exaggeration(v) => self.exaggeration = v,
            M::Columns(v) => self.columns = v,
            M::Centre(v) => self.centre = v,
            M::Table(v) => self.table = v,
            M::Merge(v) => self.merge = v,
            M::Decimals(v) => self.decimals = v,
            M::TextHeight(v) => self.text_height = v,
            M::Datum(v) => self.datum = v,
            M::PaperWidth(v) => self.paper_width = v,
            M::PaperHeight(v) => self.paper_height = v,
            M::Margin(v) => self.margin = v,
            M::TitleHeight(v) => self.title_height = v,
            M::Title(v) => self.title = v,
            M::UseBlock(v) => self.use_block = v,
            M::Block(v) => self.block = Some(v),
            M::First(v) => self.first = v,
            M::Total(v) => self.total = v,
            M::Name(v) => self.name = v,
            M::Set(v) => self.set = Some(v),
            M::Load | M::Rebuild | M::Make => {}
        }
    }

    /// The command line the fields make: each typed value under its keyword,
    /// an empty one left out so that the line says it is needed.
    pub fn line(&self) -> String {
        let mut out = vec!["SECTIONSHEETS".to_string()];
        let mut put = |key: &str, value: &str| {
            if !value.trim().is_empty() {
                out.push(format!("{key} {}", value.trim()));
            }
        };
        put("ALIGNMENT", &self.alignment.as_deref().map(quote).unwrap_or_default());
        for r in &self.rows {
            put("SURFACE", &r.name.as_deref().map(quote).unwrap_or_else(|| quote("")));
            put("COLOUR", &r.colour);
            if !r.label.trim().is_empty() {
                put("LABEL", &quote(r.label.trim()));
            }
            put("DRAWN", if r.drawn { "YES" } else { "NO" });
            put("ROW", if r.row { "YES" } else { "NO" });
            put("CORNERS", if r.corners { "YES" } else { "NO" });
            if r.strings {
                put("STRINGS", "YES");
            }
            if !r.string_layers.trim().is_empty() {
                put("STRINGLAYERS", &quote(r.string_layers.trim()));
            }
        }
        if self.rows.iter().any(|r| r.strings || !r.string_layers.trim().is_empty()) {
            let keyword = |list: &[(String, &'static str)], shown: &Option<String>| list.iter().find(|(w, _)| Some(w) == shown.as_ref()).map(|(_, k)| *k).unwrap_or("");
            let texts: Vec<(String, &'static str)> = string_texts().into_iter().zip(["NAME", "DESCRIPTION"]).map(|((w, _), k)| (w, k)).collect();
            let places: Vec<(String, &'static str)> = string_places().into_iter().zip(["SECTION", "TABLE"]).map(|((w, _), k)| (w, k)).collect();
            let columns: Vec<(String, &'static str)> = string_columns().into_iter().zip(["NO", "YES", "ONLY"]).map(|((w, _), k)| (w, k)).collect();
            put("STRINGTEXT", keyword(&texts, &self.string_text));
            put("STRINGPLACE", keyword(&places, &self.string_place));
            put("STRINGCOLUMNS", keyword(&columns, &self.string_columns));
            put("STRINGCHECK", &self.string_check);
        }
        if self.pipes {
            put("PIPES", "YES");
        }
        if self.bodies {
            put("BODIES", "YES");
        }
        if self.services_on {
            for sv in &self.services {
                put("SERVICE", &quote(sv.layers.trim()));
                put("DIAMETER", &sv.diameter);
                let level = word_of(&levels(), &sv.level).map(|l| match l {
                    Said::Top => "TOP",
                    Said::Centre => "CENTRE",
                    Said::Invert => "INVERT",
                });
                put("LEVEL", level.unwrap_or(""));
            }
        }
        if self.cut_fill {
            put("FROM", &self.base.as_deref().map(quote).unwrap_or_default());
            put("TO", &self.design.as_deref().map(quote).unwrap_or_default());
        }
        if self.crossfall {
            put("CROSSFALL", &self.crossfall_surface.as_deref().map(quote).unwrap_or_default());
            put("STEEP", &self.steep);
            put("SLOPEDECIMALS", &self.slope_decimals);
        }
        if self.use_group {
            put("GROUP", &self.group.as_deref().map(quote).unwrap_or_default());
        } else {
            put("INTERVAL", &self.interval);
            put("START", &self.start);
            put("END", &self.end);
        }
        put("KEYPOINTS", if self.key_points { "YES" } else { "NO" });
        put("EXTRA", &self.extra.replace(' ', ""));
        put("GAP", &self.gap);
        put("LEFT", &self.left);
        put("RIGHT", &self.right);
        put("SCALE", &self.scale);
        put("EXAGGERATION", &self.exaggeration);
        put("COLUMNS", &self.columns);
        put("CENTRE", &self.centre);
        put("TABLE", &self.table);
        put("MERGE", &self.merge);
        put("DECIMALS", &self.decimals);
        put("TEXT", &self.text_height);
        put("DATUM", &self.datum);
        if !self.paper_width.trim().is_empty() || !self.paper_height.trim().is_empty() {
            put("PAPER", &format!("{},{}", self.paper_width.trim(), self.paper_height.trim()));
        }
        put("MARGIN", &self.margin);
        put("TITLEHEIGHT", &self.title_height);
        if !self.title.trim().is_empty() {
            put("TITLE", &quote(&self.title));
        }
        if !self.note.trim().is_empty() {
            put("NOTE", &quote(self.note.trim()));
        }
        for (at, note) in &self.notes {
            put("NOTEAT", &format!("{} {}", at.trim(), quote(note.trim())));
        }
        if self.use_block {
            put("BLOCK", &self.block.as_deref().map(quote).unwrap_or_else(|| quote("")));
        }
        put("FIRST", &self.first);
        put("TOTAL", &self.total);
        if !self.name.trim().is_empty() {
            put("NAME", &quote(&self.name));
        }
        out.join(" ")
    }

    /// What Make sheets runs, or what is still needed.
    pub fn request(&self) -> Result<Request, String> {
        let typed = [self.title.as_str(), self.note.as_str()].into_iter().chain(self.rows.iter().map(|r| r.label.as_str())).chain(self.notes.iter().map(|n| n.1.as_str()));
        if typed.into_iter().any(|t| t.contains('"')) {
            return Err(t!("A text cannot hold a double quote (\").").into_owned());
        }
        if self.notes.iter().any(|(at, note)| at.trim().is_empty() || note.trim().is_empty()) {
            return Err(t!("Give each note its chainage and its text, or remove it.").into_owned());
        }
        if self.services_on && self.services.iter().any(|sv| sv.layers.trim().is_empty()) {
            return Err(t!("Give each service its layers, or remove it.").into_owned());
        }
        if self.rows.iter().any(|r| r.name.is_none()) {
            return Err(t!("Choose each surface, or remove its row.").into_owned());
        }
        if self.cut_fill && (self.base.is_none() || self.design.is_none()) {
            return Err(t!("Choose both surfaces of each pair.").into_owned());
        }
        // Said as the typed line says it.
        if self.crossfall && self.crossfall_surface.is_none() {
            return Err("CROSSFALL needs a value.".into());
        }
        if self.use_block && self.block.is_none() {
            return Err(t!("Choose the title block.").into_owned());
        }
        match parse(&self.line())? {
            Command::Make(r) => Ok(*r),
            _ => Err(t!("Choose the alignment.").into_owned()),
        }
    }

    /// The panel's fields filled from `request` (a set loaded from the
    /// drawing); the lists of the drawing stay.
    pub fn load(&mut self, request: &Request) {
        let s = &request.spec;
        let r = &request.stations;
        self.alignment = Some(r.alignment.clone());
        self.rows = s
            .styles
            .iter()
            .map(|st| SurfaceRow {
                name: Some(st.name.clone()),
                colour: st.colour.to_string(),
                drawn: st.drawn,
                row: st.row,
                corners: st.corners,
                label: st.label.clone().unwrap_or_default(),
                strings: st.strings,
                string_layers: st.string_layers.join(","),
            })
            .collect();
        self.note = s.note.clone();
        self.notes = request.notes.iter().map(|(at, n)| (number(*at), n.clone())).collect();
        self.string_text = s.strings.as_ref().and_then(|x| shown_of(&string_texts(), x.text));
        self.string_place = s.strings.as_ref().and_then(|x| shown_of(&string_places(), x.place));
        self.string_columns = s.strings.as_ref().and_then(|x| shown_of(&string_columns(), x.columns));
        self.string_check = s.strings.as_ref().and_then(|x| x.check).map(number).unwrap_or_default();
        self.pipes = request.pipes;
        self.bodies = request.bodies;
        self.services_on = !request.services.is_empty();
        self.services = request.services.iter().map(|sv| ServiceRow { layers: sv.layers.join(","), diameter: number(sv.diameter), level: shown_of(&levels(), sv.level) }).collect();
        // What the set uses shows.
        self.open = Vec::new();
        if !s.note.is_empty() || !request.notes.is_empty() || s.styles.iter().any(|st| st.label.is_some()) {
            self.open.push(Group::Descriptions);
        }
        if s.strings.is_some() {
            self.open.push(Group::Strings);
        }
        if request.pipes || request.bodies || !request.services.is_empty() {
            self.open.push(Group::Crossings);
        }
        self.cut_fill = s.pair.is_some();
        (self.base, self.design) = s.pair.clone().map(|(a, b)| (Some(a), Some(b))).unwrap_or((None, None));
        self.crossfall = s.crossfall.is_some();
        self.crossfall_surface = s.crossfall.clone();
        self.steep = if s.crossfall.is_some() { number(s.steep) } else { String::new() };
        self.slope_decimals = if s.crossfall.is_some() { s.slope_decimals.to_string() } else { String::new() };
        match &r.stations {
            Stations::Interval { interval, start, end } => {
                self.use_group = false;
                self.interval = number(*interval);
                self.start = start.map(number).unwrap_or_default();
                self.end = end.map(number).unwrap_or_default();
            }
            Stations::Group(g) => {
                self.use_group = true;
                self.group = Some(g.clone());
            }
        }
        self.key_points = r.key_points;
        self.extra = r.extra.iter().map(|x| number(*x)).collect::<Vec<_>>().join(",");
        self.gap = if r.gap > 0.0 { number(r.gap) } else { String::new() };
        self.left = r.left.map(number).unwrap_or_default();
        self.right = r.right.map(number).unwrap_or_default();
        self.scale = number(s.scale);
        self.exaggeration = number(s.exaggeration);
        self.columns = s.columns.to_string();
        self.centre = number(s.centre);
        self.table = s.interval.map(number).unwrap_or_default();
        self.merge = if s.merge > 0.0 { number(s.merge) } else { String::new() };
        self.decimals = s.decimals.to_string();
        self.text_height = number(s.text);
        self.datum = number(s.datum_step);
        self.paper_width = number(s.paper[0]);
        self.paper_height = number(s.paper[1]);
        self.margin = number(s.margin);
        self.title_height = number(s.title_height);
        self.title = request.title.clone();
        self.use_block = request.block.is_some();
        self.block = request.block.clone();
        self.first = s.first.to_string();
        self.total = s.total.map(|t| t.to_string()).unwrap_or_default();
        self.name = r.name.clone().unwrap_or_default();
    }
}

fn msg(m: SectionSheetsMsg) -> Message {
    Message::SectionSheets(m)
}

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    use SectionSheetsMsg as M;
    let ui = Rows {
        fill: matches!(sizing.width, Fill),
    };
    let wide = ui.wide();

    let mut page = column![].spacing(8);
    if !state.sets.is_empty() {
        page = page.push(heading("Sets in this drawing")).push(
            row![
                pick_list(state.set.clone(), state.sets.clone(), |s: &String| s.clone()).on_select(|v| msg(M::Set(v))).placeholder(t!("Choose").into_owned()).text_size(12).width(wide),
                dialog_button_styled_opt(t!("Load"), state.set.is_some().then_some(msg(M::Load)), button::secondary),
                dialog_button_styled_opt(t!("Rebuild"), state.set.is_some().then_some(msg(M::Rebuild)), button::secondary),
            ]
            .spacing(8)
            .align_y(iced::Center),
        );
    }
    page = page.push(heading("Sections")).push(ui.choose("Alignment", state.alignment.clone(), state.alignments.clone(), M::Alignment));
    page = page.push(ui.tick(state.use_group, "Stations from a sample line group", M::UseGroup));
    if state.use_group {
        page = page.push(ui.choose("Sample line group", state.group.clone(), state.groups.clone(), M::Group));
    } else {
        page = page.push(ui.line("Interval", ui.field(&state.interval, M::Interval))).push(ui.line("Start chainage", ui.field(&state.start, M::Start))).push(ui.line("End chainage", ui.field(&state.end, M::End)));
    }
    page = page
        .push(ui.tick(state.key_points, "Also at the alignment's key points", M::KeyPoints))
        .push(ui.line("Extra chainages", ui.field(&state.extra, M::Extra)))
        .push(ui.line("Smallest gap", ui.field(&state.gap, M::Gap)))
        .push(ui.line("Left width", ui.field(&state.left, M::Left)))
        .push(ui.line("Right width", ui.field(&state.right, M::Right)));

    page = page.push(heading("Surfaces"));
    for (k, r) in state.rows.iter().enumerate() {
        let mut surface = row![
            pick_list(r.name.clone(), state.surfaces.clone(), |s: &String| s.clone()).on_select(move |v| msg(M::Surface(k, v))).placeholder(t!("Choose").into_owned()).text_size(12).width(ui.fixed(150.0)),
            text_input(&t!("Colour"), &r.colour).on_input(move |v| msg(M::Colour(k, v))).padding([5, 8]).size(13).width(ui.fixed(60.0)),
            checkbox(r.drawn).label(t!("Drawn")).size(14).text_size(12).on_toggle(move |v| msg(M::Drawn(k, v))),
            checkbox(r.row).label(t!("Table row")).size(14).text_size(12).on_toggle(move |v| msg(M::Row(k, v))),
            checkbox(r.corners).label(t!("Corners")).size(14).text_size(12).on_toggle(move |v| msg(M::Corners(k, v))),
        ]
        .spacing(8)
        .align_y(iced::Center);
        if state.rows.len() > 1 {
            surface = surface.push(dialog_button(t!("Remove"), msg(M::RemoveSurface(k)), false));
        }
        page = page.push(surface);
    }
    page = page.push(row![dialog_button(t!("Add a surface"), msg(M::AddSurface), false)]).push(text(t!("Colour is a colour number from 1 to 255.")).size(11).style(muted_style));
    let named: Vec<String> = state.rows.iter().filter_map(|r| r.name.clone()).collect();
    page = page.push(ui.tick(state.cut_fill, "Cut and fill row", M::CutFill));
    if state.cut_fill {
        page = page.push(ui.choose("From (base)", state.base.clone(), named.clone(), M::Base)).push(ui.choose("To (design)", state.design.clone(), named.clone(), M::Design));
    }
    page = page.push(ui.tick(state.crossfall, "Write crossfalls", M::Crossfall));
    if state.crossfall {
        page = page
            .push(ui.choose("Of surface", state.crossfall_surface.clone(), named, M::CrossfallSurface))
            .push(ui.line("As 1:x past (%)", ui.field(&state.steep, M::Steep)))
            .push(ui.line("Crossfall decimals", ui.field(&state.slope_decimals, M::SlopeDecimals)));
    }

    // The folded groups.
    page = page.push(fold(state, Group::Descriptions, "Descriptions"));
    if state.open.contains(&Group::Descriptions) {
        page = descriptions_group(page, state, ui);
    }
    page = page.push(fold(state, Group::Strings, "Strings"));
    if state.open.contains(&Group::Strings) {
        page = strings_group(page, state, ui);
    }
    page = page.push(fold(state, Group::Crossings, "Crossings"));
    if state.open.contains(&Group::Crossings) {
        page = crossings_group(page, state, ui);
    }

    page = page
        .push(heading("Drawing"))
        .push(ui.line("Horizontal scale 1:", ui.field(&state.scale, M::Scale)))
        .push(ui.line("Vertical exaggeration", ui.field(&state.exaggeration, M::Exaggeration)))
        .push(ui.line("Columns on a sheet", ui.field(&state.columns, M::Columns)))
        .push(ui.line("Centre line from column (mm)", ui.field(&state.centre, M::Centre)))
        .push(ui.line("Table every (offset)", ui.field(&state.table, M::Table)))
        .push(text(t!("Corners puts a table column at each corner of that surface.")).size(11).style(muted_style))
        .push(ui.line("Merge columns closer than", ui.field(&state.merge, M::Merge)))
        .push(ui.line("Decimals", ui.field(&state.decimals, M::Decimals)))
        .push(ui.line("Text height (mm)", ui.field(&state.text_height, M::TextHeight)))
        .push(ui.line("Datum rounded to", ui.field(&state.datum, M::Datum)));

    page = page
        .push(heading("Paper"))
        .push(ui.line("Paper width (mm)", ui.field(&state.paper_width, M::PaperWidth)))
        .push(ui.line("Paper height (mm)", ui.field(&state.paper_height, M::PaperHeight)))
        .push(ui.line("Margin (mm)", ui.field(&state.margin, M::Margin)))
        .push(ui.line("Title block height (mm)", ui.field(&state.title_height, M::TitleHeight)))
        .push(ui.line("Plan title", ui.field(&state.title, M::Title)))
        .push(ui.tick(state.use_block, "My own title block", M::UseBlock));
    if state.use_block {
        page = page.push(ui.choose("Title block", state.block.clone(), state.blocks.clone(), M::Block)).push(text(t!("Attributes filled by tag: TITLE, SCALE, SHEET, SHEETS, CHAINAGE, DATE, NOTE.")).size(11).style(muted_style));
    }
    page = page.push(ui.line("First sheet number", ui.field(&state.first, M::First))).push(ui.line("Total sheets (empty: this set)", ui.field(&state.total, M::Total))).push(ui.line("Name of the set", ui.field(&state.name, M::Name)));

    let request = state.request();
    if let Err(missing) = &request {
        page = page.push(text(missing.clone()).size(11).style(muted_style).width(ui.fixed(460.0)));
    }
    if let Some(error) = &state.error {
        page = page.push(text(error.as_str()).size(11).style(text::danger).width(ui.fixed(460.0)));
    }
    let footer = match &state.running {
        Some(r) => row![
            text(crate::tf!("Working: {} of {} sections", r.done.load(Ordering::Relaxed).min(r.total), r.total)).size(12),
            dialog_button(t!("Cancel"), msg(M::Cancel), false),
        ],
        None => row![
            dialog_button(t!("Close"), Message::CloseModal, false),
            dialog_button_styled_opt(t!("Make sheets"), crate::ui::style::form::on_enter_maybe(request.is_ok().then_some(msg(M::Make))), button::primary),
        ],
    };
    column![scrollable(page.padding(12)).height(Fill), footer.spacing(8).padding(12).align_y(iced::Center),]
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

/// The name each surface has in the table, and the notes on the sheets.
fn descriptions_group<'a>(mut page: Column<'a, Message>, state: &'a State, ui: Rows) -> Column<'a, Message> {
    use SectionSheetsMsg as M;
    let wide = ui.wide();
    for (k, r) in state.rows.iter().enumerate() {
        let name = r.name.clone().unwrap_or_default();
        page = page.push(
            row![text(name).size(12).width(150), text_input(&t!("Row name (empty: the surface's name)"), &r.label).on_input(move |v| msg(M::Label(k, v))).padding([5, 8]).size(13).width(wide)]
                .spacing(8)
                .align_y(iced::Center),
        );
    }
    page = page.push(ui.line("Note on every sheet", ui.field(&state.note, M::Note)));
    for (k, (at, note)) in state.notes.iter().enumerate() {
        page = page.push(
            row![
                text_input(&t!("Chainage"), at).on_input(move |v| msg(M::NoteChainage(k, v))).padding([5, 8]).size(13).width(ui.fixed(90.0)),
                text_input(&t!("Note under the section"), note).on_input(move |v| msg(M::NoteText(k, v))).padding([5, 8]).size(13).width(ui.fixed(260.0)),
                dialog_button(t!("Remove"), msg(M::RemoveNote(k)), false),
            ]
            .spacing(8)
            .align_y(iced::Center),
        );
    }
    page = page.push(row![dialog_button(t!("Add a note at a chainage"), msg(M::AddNote), false)]);
    page
}

/// What is written where a surface's breaklines cross the section.
fn strings_group<'a>(mut page: Column<'a, Message>, state: &'a State, ui: Rows) -> Column<'a, Message> {
    use SectionSheetsMsg as M;
    for (k, r) in state.rows.iter().enumerate() {
        let name = r.name.clone().unwrap_or_default();
        page = page.push(
            row![
                text(name).size(12).width(150),
                checkbox(r.strings).label(t!("Its breaklines")).size(14).text_size(12).on_toggle(move |v| msg(M::Strings(k, v))),
                text_input(&t!("or lines on layers (a,b)"), &r.string_layers).on_input(move |v| msg(M::StringLayers(k, v))).padding([5, 8]).size(13).width(ui.fixed(200.0)),
            ]
            .spacing(8)
            .align_y(iced::Center),
        );
    }
    page = page
        .push(text(t!("A surface built from lines in the drawing has them as breaklines; for one of triangles only, name the layers of its lines.")).size(11).style(muted_style).width(ui.fixed(460.0)))
        .push(ui.choose("Written by", state.string_text.clone(), words(string_texts()), M::StringText))
        .push(ui.choose("Written", state.string_place.clone(), words(string_places()), M::StringPlace))
        .push(ui.choose("Table column at each", state.string_columns.clone(), words(string_columns()), M::StringColumns))
        .push(ui.line("Say when off its surface by", ui.field(&state.string_check, M::StringCheck)));
    page
}

/// Pipes, bodies and services the section cuts.
fn crossings_group<'a>(mut page: Column<'a, Message>, state: &'a State, ui: Rows) -> Column<'a, Message> {
    use SectionSheetsMsg as M;
    page = page
        .push(ui.tick(state.pipes, "Pipes of the pipe networks", M::Pipes))
        .push(ui.tick(state.bodies, "IFC objects and 3D bodies", M::Bodies))
        .push(ui.tick(state.services_on, "Services from lines on layers", M::Services));
    if state.services_on {
        for (k, sv) in state.services.iter().enumerate() {
            page = page.push(
                row![
                    text_input(&t!("Layers (a,b)"), &sv.layers).on_input(move |v| msg(M::ServiceLayers(k, v))).padding([5, 8]).size(13).width(ui.fixed(150.0)),
                    text_input(&t!("Diameter"), &sv.diameter).on_input(move |v| msg(M::ServiceDiameter(k, v))).padding([5, 8]).size(13).width(ui.fixed(80.0)),
                    pick_list(sv.level.clone(), words(levels()), |s: &String| s.clone()).on_select(move |v| msg(M::ServiceLevel(k, v))).placeholder(t!("Line is at").into_owned()).text_size(12).width(ui.fixed(110.0)),
                    dialog_button(t!("Remove"), msg(M::RemoveService(k)), false),
                ]
                .spacing(8)
                .align_y(iced::Center),
            );
        }
        page = page.push(row![dialog_button(t!("Add a service"), msg(M::AddService), false)]).push(text(t!("Say which level of the service its lines give: top, centre or invert.")).size(11).style(muted_style));
    }
    page = page.push(text(t!("Only what crosses within the section's widths. Cutting IFC objects and bodies runs in the background and can be cancelled.")).size(11).style(muted_style).width(ui.fixed(460.0)));
    page
}

/// The panel's kinds of row; `fill` gives its boxes the window's whole width.
#[derive(Clone, Copy)]
struct Rows {
    fill: bool,
}

impl Rows {
    fn fixed(self, w: f32) -> iced::Length {
        if self.fill { Fill } else { iced::Length::Fixed(w) }
    }

    fn wide(self) -> iced::Length {
        self.fixed(260.0)
    }

    fn label<'a>(self, s: &'static str) -> Text<'a> {
        text(t!(s)).size(12).width(150)
    }

    fn field<'a>(self, value: &str, on: fn(String) -> SectionSheetsMsg) -> TextInput<'a, Message> {
        text_input("", value).on_input(move |v| msg(on(v))).padding([5, 8]).size(13).width(self.wide())
    }

    fn line<'a>(self, caption: &'static str, input: TextInput<'a, Message>) -> Row<'a, Message> {
        row![self.label(caption), input].spacing(8).align_y(iced::Center)
    }

    fn tick<'a>(self, on: bool, caption: &'static str, set: fn(bool) -> SectionSheetsMsg) -> Checkbox<'a, Message> {
        checkbox(on).label(t!(caption)).size(14).text_size(12).on_toggle(move |v| msg(set(v)))
    }

    /// A caption and the list its value is picked from.
    fn choose<'a>(self, caption: &'static str, chosen: Option<String>, list: Vec<String>, on: fn(String) -> SectionSheetsMsg) -> Row<'a, Message> {
        row![self.label(caption), pick_list(chosen, list, |s: &String| s.clone()).on_select(move |v| msg(on(v))).placeholder(t!("Choose").into_owned()).text_size(12).width(self.wide())].spacing(8).align_y(iced::Center)
    }
}

fn heading<'a>(s: &'static str) -> Text<'a> {
    text(t!(s)).size(13)
}

/// The bar that folds and unfolds a group.
fn fold(state: &State, g: Group, caption: &'static str) -> Element<'static, Message> {
    crate::ui::kit::category_bar(t!(caption), !state.open.contains(&g), msg(SectionSheetsMsg::Fold(g)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel() -> State {
        let row = |name: &str, colour: &str| SurfaceRow { name: Some(name.into()), colour: colour.into(), drawn: true, row: true, corners: name == "Design", ..SurfaceRow::default() };
        State {
            alignments: vec!["Road".into()],
            alignment: Some("Road".into()),
            surfaces: vec!["Ground".into(), "Design".into()],
            rows: vec![row("Ground", "3"), row("Design", "1")],
            cut_fill: true,
            base: Some("Ground".into()),
            design: Some("Design".into()),
            interval: "20".into(),
            left: "15".into(),
            right: "15".into(),
            scale: "200".into(),
            exaggeration: "2".into(),
            columns: "2".into(),
            centre: "100".into(),
            table: "5".into(),
            decimals: "3".into(),
            text_height: "2".into(),
            datum: "1".into(),
            paper_width: "420".into(),
            paper_height: "297".into(),
            margin: "10".into(),
            title_height: "20".into(),
            first: "1".into(),
            ..State::default()
        }
    }

    #[test]
    fn make_waits_for_what_is_needed_and_says_what() {
        use SectionSheetsMsg as M;
        let s = panel();
        let r = s.request().unwrap();
        assert_eq!(r.spec.pair, Some(("Ground".into(), "Design".into())));
        for (field, missing) in [(M::Scale(String::new()), "SCALE"), (M::PaperWidth(String::new()), "PAPER"), (M::Colour(0, String::new()), "Ground"), (M::Datum(String::new()), "DATUM")] {
            let mut t = s.clone();
            t.update(field);
            assert!(t.request().unwrap_err().contains(missing), "{missing}");
        }
        let mut t = s.clone();
        t.update(M::AddSurface);
        assert!(t.request().is_err(), "the new row is empty");
        t.update(M::RemoveSurface(2));
        t.update(M::Crossfall(true));
        assert!(t.request().is_err(), "the crossfall needs its surface and steepness");
        t.update(M::CrossfallSurface("Design".into()));
        t.update(M::Steep("20".into()));
        t.update(M::SlopeDecimals("1".into()));
        assert_eq!(t.request().unwrap().spec.crossfall.as_deref(), Some("Design"));
    }

    #[test]
    fn a_set_loaded_from_the_drawing_gives_back_its_line() {
        let mut s = panel();
        s.update(SectionSheetsMsg::Title("Made-up road".into()));
        s.update(SectionSheetsMsg::Name("XS".into()));
        let r = s.request().unwrap();
        let mut other = State { surfaces: s.surfaces.clone(), ..State::default() };
        other.load(&r);
        assert_eq!(other.request().unwrap(), r);
        assert!(other.open.is_empty(), "nothing new used: the groups stay folded");
    }

    #[test]
    fn descriptions_strings_and_crossings_go_into_the_line_and_come_back() {
        use SectionSheetsMsg as M;
        let mut s = panel();
        s.update(M::Label(0, "Existing".into()));
        s.update(M::Note("Levels on the made-up datum".into()));
        s.update(M::AddNote);
        assert!(s.request().unwrap_err().contains("chainage"), "an empty note row is said");
        s.update(M::NoteChainage(0, "40".into()));
        s.update(M::NoteText(0, "Culvert".into()));
        s.update(M::Strings(1, true));
        assert!(s.request().unwrap_err().contains("STRINGTEXT"), "said as the typed line says it");
        s.update(M::StringText(t!("Description").into_owned()));
        s.update(M::StringPlace(t!("Over the section").into_owned()));
        s.update(M::StringColumns(t!("Beside the others").into_owned()));
        s.update(M::StringCheck("0.05".into()));
        s.update(M::Pipes(true));
        s.update(M::Bodies(true));
        s.update(M::Services(true));
        s.update(M::ServiceLayers(0, "GAS".into()));
        s.update(M::ServiceDiameter(0, "0.1".into()));
        assert!(s.request().unwrap_err().contains("LEVEL"), "a service's level is never assumed");
        s.update(M::ServiceLevel(0, t!("Top").into_owned()));
        let r = s.request().unwrap();
        assert_eq!(r.spec.styles[0].shown(), "Existing");
        assert_eq!(r.notes, vec![(40.0, "Culvert".to_string())]);
        assert!(r.spec.styles[1].strings && r.pipes && r.bodies);
        assert_eq!(r.services[0].level, Said::Top);
        let mut other = State { surfaces: s.surfaces.clone(), ..State::default() };
        other.load(&r);
        assert_eq!(other.request().unwrap(), r);
        assert_eq!(other.open, vec![Group::Descriptions, Group::Strings, Group::Crossings]);
        s.update(M::Title("A \"quoted\" title".into()));
        assert!(s.request().unwrap_err().contains("double quote"));
    }

    /// Pictures of the window, drawn offscreen, filled from the try-out's
    /// command line (`OCS_TRY_OUT`, written by the app's try-out test):
    /// with its groups open, and while a set is worked out.
    #[test]
    #[ignore = "writes pictures of the window"]
    fn pictures_of_the_window() {
        let dir = std::path::PathBuf::from(std::env::var_os("OCS_TRY_OUT").expect("OCS_TRY_OUT"));
        let line = std::fs::read_to_string(dir.join("command - strings and crossings.txt")).unwrap();
        let Command::Make(r) = parse(&line).unwrap() else { unreachable!() };
        let mut s = State {
            alignments: vec!["MC01".into()],
            surfaces: vec!["Design".into(), "Ground".into(), "Kerbs".into()],
            sets: vec!["MC01 XS2".into()],
            set: Some("MC01 XS2".into()),
            ..State::default()
        };
        s.load(&r);
        assert_eq!(s.request().unwrap(), *r);
        let theme = iced::Theme::Dark;
        for (name, running, height) in [("window - Section Sheets, groups open.png", false, 2350.0), ("window - Section Sheets, working.png", true, 700.0)] {
            if running {
                s.open.clear();
                s.running = Some(Running { done: Arc::new(AtomicUsize::new(12)), total: 31 });
            }
            let mut ui = iced_test::simulator::Simulator::with_size(
                iced::Settings { fonts: vec![std::borrow::Cow::Borrowed(iced_aw::ICED_AW_FONT_BYTES)], ..iced::Settings::default() },
                (640.0, height),
                view_window(&s, crate::ui::modal::ModalSizing::FILL),
            );
            let path = dir.join(name);
            let _ = std::fs::remove_file(&path);
            ui.snapshot(&theme).expect("snapshot").matches_image(&path).expect("write the picture");
        }
    }
}
