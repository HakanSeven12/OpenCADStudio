//! The SECTIONSHEETS panel: the alignment and stations, the surfaces with
//! their colours, the cut and fill pair, the crossfalls, how a section is
//! drawn and the paper. It builds the same command line as typing it, so
//! what is still needed is said the same way. Make sheets makes the set (or
//! makes it again under its name); a set already in the drawing can be
//! loaded into the panel or rebuilt with its own settings.

use crate::modules::civil::section_sheets::{parse, Command, Request};
use crate::modules::civil::section_volumes::Stations;
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt};
use iced::widget::{button, checkbox, column, pick_list, row, scrollable, text, text_input};
use iced::{Element, Fill};

/// One surface's row in the panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfaceRow {
    pub name: Option<String>,
    pub colour: String,
    pub drawn: bool,
    pub row: bool,
    pub corners: bool,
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
            M::Surface(..) | M::Colour(..) | M::Drawn(..) | M::Row(..) | M::Corners(..) => {}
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
            put("DRAWN", if r.drawn { "YES" } else { "NO" });
            put("ROW", if r.row { "YES" } else { "NO" });
            put("CORNERS", if r.corners { "YES" } else { "NO" });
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
            Command::Make(r) => Ok(r),
            Command::Rebuild(_) => Err(t!("Choose the alignment.").into_owned()),
        }
    }

    /// The panel's fields filled from `request` (a set loaded from the
    /// drawing); the lists of the drawing stay.
    pub fn load(&mut self, request: &Request) {
        let s = &request.spec;
        let r = &request.stations;
        self.alignment = Some(r.alignment.clone());
        self.rows = s.styles.iter().map(|st| SurfaceRow { name: Some(st.name.clone()), colour: st.colour.to_string(), drawn: st.drawn, row: st.row, corners: st.corners }).collect();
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
    let fixed = |w: f32| match sizing.width {
        Fill => Fill,
        _ => iced::Length::Fixed(w),
    };
    let wide = fixed(260.0);
    let label = |s: &'static str| text(t!(s)).size(12).width(150);
    let field = |value: &str, on: fn(String) -> SectionSheetsMsg| text_input("", value).on_input(move |v| msg(on(v))).padding([5, 8]).size(13).width(wide);
    let line = |caption: &'static str, input: iced::widget::TextInput<'static, Message>| row![label(caption), input].spacing(8).align_y(iced::Center);
    let tick = |on: bool, caption: &'static str, set: fn(bool) -> SectionSheetsMsg| checkbox(on).label(t!(caption)).size(14).text_size(12).on_toggle(move |v| msg(set(v)));
    let choose = |caption: &'static str, chosen: Option<String>, list: Vec<String>, on: Box<dyn Fn(String) -> Message>| {
        row![label(caption), pick_list(chosen, list, |s: &String| s.clone()).on_select(on).placeholder(t!("Choose").into_owned()).text_size(12).width(wide)].spacing(8).align_y(iced::Center)
    };
    let heading = |s: &'static str| text(t!(s)).size(13);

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
    page = page.push(heading("Sections")).push(choose("Alignment", state.alignment.clone(), state.alignments.clone(), Box::new(|v| msg(M::Alignment(v)))));
    page = page.push(tick(state.use_group, "Stations from a sample line group", M::UseGroup));
    if state.use_group {
        page = page.push(choose("Sample line group", state.group.clone(), state.groups.clone(), Box::new(|v| msg(M::Group(v)))));
    } else {
        page = page.push(line("Interval", field(&state.interval, M::Interval))).push(line("Start chainage", field(&state.start, M::Start))).push(line("End chainage", field(&state.end, M::End)));
    }
    page = page
        .push(tick(state.key_points, "Also at the alignment's key points", M::KeyPoints))
        .push(line("Extra chainages", field(&state.extra, M::Extra)))
        .push(line("Smallest gap", field(&state.gap, M::Gap)))
        .push(line("Left width", field(&state.left, M::Left)))
        .push(line("Right width", field(&state.right, M::Right)));

    page = page.push(heading("Surfaces"));
    for (k, r) in state.rows.iter().enumerate() {
        let mut surface = row![
            pick_list(r.name.clone(), state.surfaces.clone(), |s: &String| s.clone()).on_select(move |v| msg(M::Surface(k, v))).placeholder(t!("Choose").into_owned()).text_size(12).width(fixed(150.0)),
            text_input(&t!("Colour"), &r.colour).on_input(move |v| msg(M::Colour(k, v))).padding([5, 8]).size(13).width(fixed(60.0)),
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
    page = page.push(tick(state.cut_fill, "Cut and fill row", M::CutFill));
    if state.cut_fill {
        page = page.push(choose("From (base)", state.base.clone(), named.clone(), Box::new(|v| msg(M::Base(v))))).push(choose("To (design)", state.design.clone(), named.clone(), Box::new(|v| msg(M::Design(v)))));
    }
    page = page.push(tick(state.crossfall, "Write crossfalls", M::Crossfall));
    if state.crossfall {
        page = page
            .push(choose("Of surface", state.crossfall_surface.clone(), named, Box::new(|v| msg(M::CrossfallSurface(v)))))
            .push(line("As 1:x past (%)", field(&state.steep, M::Steep)))
            .push(line("Crossfall decimals", field(&state.slope_decimals, M::SlopeDecimals)));
    }

    page = page
        .push(heading("Drawing"))
        .push(line("Horizontal scale 1:", field(&state.scale, M::Scale)))
        .push(line("Vertical exaggeration", field(&state.exaggeration, M::Exaggeration)))
        .push(line("Columns on a sheet", field(&state.columns, M::Columns)))
        .push(line("Centre line from column (mm)", field(&state.centre, M::Centre)))
        .push(line("Table every (offset)", field(&state.table, M::Table)))
        .push(text(t!("Corners puts a table column at each corner of that surface.")).size(11).style(muted_style))
        .push(line("Merge columns closer than", field(&state.merge, M::Merge)))
        .push(line("Decimals", field(&state.decimals, M::Decimals)))
        .push(line("Text height (mm)", field(&state.text_height, M::TextHeight)))
        .push(line("Datum rounded to", field(&state.datum, M::Datum)));

    page = page
        .push(heading("Paper"))
        .push(line("Paper width (mm)", field(&state.paper_width, M::PaperWidth)))
        .push(line("Paper height (mm)", field(&state.paper_height, M::PaperHeight)))
        .push(line("Margin (mm)", field(&state.margin, M::Margin)))
        .push(line("Title block height (mm)", field(&state.title_height, M::TitleHeight)))
        .push(line("Plan title", field(&state.title, M::Title)))
        .push(tick(state.use_block, "My own title block", M::UseBlock));
    if state.use_block {
        page = page.push(choose("Title block", state.block.clone(), state.blocks.clone(), Box::new(|v| msg(M::Block(v))))).push(text(t!("Attributes filled by tag: TITLE, SCALE, SHEET, SHEETS, CHAINAGE, DATE.")).size(11).style(muted_style));
    }
    page = page.push(line("First sheet number", field(&state.first, M::First))).push(line("Total sheets (empty: this set)", field(&state.total, M::Total))).push(line("Name of the set", field(&state.name, M::Name)));

    let request = state.request();
    if let Err(missing) = &request {
        page = page.push(text(missing.clone()).size(11).style(muted_style).width(fixed(460.0)));
    }
    if let Some(error) = &state.error {
        page = page.push(text(error.as_str()).size(11).style(text::danger).width(fixed(460.0)));
    }
    column![
        scrollable(page.padding(12)).height(Fill),
        row![
            dialog_button(t!("Close"), Message::CloseModal, false),
            dialog_button_styled_opt(t!("Make sheets"), crate::ui::style::form::on_enter_maybe(request.is_ok().then_some(msg(M::Make))), button::primary),
        ]
        .spacing(8)
        .padding(12)
        .align_y(iced::Center),
    ]
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel() -> State {
        let row = |name: &str, colour: &str| SurfaceRow { name: Some(name.into()), colour: colour.into(), drawn: true, row: true, corners: name == "Design" };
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
    }
}
