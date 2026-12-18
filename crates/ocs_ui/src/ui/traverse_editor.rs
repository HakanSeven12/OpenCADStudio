//! The civil Traverse Editor pallet (TRAVERSEEDITOR): a toolbar over a grid
//! of traverse rows. Each row is a Point, Line, Chord Arc, Radial Arc or
//! Side Shot; the grid works out each row's point as it is typed, and the
//! application draws the traverse (COGO points, one polyline, side shot
//! lines and temporary labels).

use iced::widget::{button, column, container, mouse_area, pick_list, row, scrollable, text, text_input, Space};
use iced::{Background, Border, Color, Element, Length, Padding, Theme};

use crate::modules::civil::traverse::{self as trv, AngleFormat, Cell, Row, RowError, RowResult, Side};
use crate::t;
use crate::ui::dock::{Chrome, PanelId};
use crate::ui::kit;
use crate::ui::list_keys::{ListKeys, ListView};
use crate::ui::message::Message;
use crate::ui::messages::ArrowKey;
use crate::ui::style::{chrome, kit_metrics as km};

/// What drawing the traverse draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DrawMode {
    #[default]
    PointsAndLines,
    Points,
    Lines,
}

impl DrawMode {
    pub const ALL: [DrawMode; 3] = [DrawMode::PointsAndLines, DrawMode::Points, DrawMode::Lines];
    pub fn label(self) -> &'static str {
        match self {
            DrawMode::PointsAndLines => "Points and Lines",
            DrawMode::Points => "Points",
            DrawMode::Lines => "Lines",
        }
    }
    pub fn points(self) -> bool {
        self != DrawMode::Lines
    }
    pub fn lines(self) -> bool {
        self != DrawMode::Points
    }
}

/// Where the view goes as the traverse changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ZoomMode {
    #[default]
    Extents,
    CurrentRow,
    None,
}

impl ZoomMode {
    pub const ALL: [ZoomMode; 3] = [ZoomMode::Extents, ZoomMode::CurrentRow, ZoomMode::None];
    pub fn label(self) -> &'static str {
        match self {
            ZoomMode::Extents => "Zoom Extents",
            ZoomMode::CurrentRow => "Zoom Current Row",
            ZoomMode::None => "No Zoom",
        }
    }
}

/// The toolbar's drop-down lists and the row menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    Row(usize),
}

/// What the row menu does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAction {
    InsertBefore,
    InsertAfter,
    Delete,
    MoveUp,
    MoveDown,
    Renumber,
    Copy,
    CopySelected,
}

/// What a toolbar button asks for once the editor's unsaved changes are
/// settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pending {
    New,
    Open,
    LoadFromEntity,
    Close,
}

#[derive(Debug, Clone)]
pub enum TraverseMsg {
    New,
    Open,
    LoadFromEntity,
    Save,
    SaveAs,
    Balance,
    /// Erase traverse graphics (the temporary labels).
    Erase,
    Settings,
    Help,
    /// Automation: dock the pallet along the bottom (`true`) or float it.
    Dock(bool),
    ToggleMenu(Menu),
    CloseMenu,
    Draw(DrawMode),
    Zoom(ZoomMode),
    Arcs(bool),
    Select(usize),
    /// Up or Down after a click on a row, with no cell open.
    Step(ArrowKey),
    /// Select a row and open one of its cells for editing, its text selected.
    Focus(usize, Cell),
    Edit(usize, Cell, String),
    Commit,
    SetSide(usize, Side),
    Row(usize, RowAction),
    /// Pick the occupied point of a Point row in the drawing.
    PickPoint(usize),
    /// A file picked to open.
    OpenPath(std::path::PathBuf),
    /// A file picked to save to.
    SavePath(std::path::PathBuf),
    /// A file dialog closed with nothing picked.
    Picked(Option<std::path::PathBuf>),
    /// Load Balance Tool's save dialog closed: the file saved to, or none
    /// (the traverse's own file is used).
    BalancePath(Option<std::path::PathBuf>),
    /// The rows scrolled sideways to this offset: the headings follow.
    GridScrolled(f32),
    /// The rows scrolled: sideways to this offset, and up or down.
    RowsScrolled(f32, ListView),
    /// Scroll the rows sideways to this offset, as dragging their bar does.
    ScrollGrid(f32),
}

/// The column headings' scroller, kept at the rows' sideways offset.
pub const HEADER_SCROLL: &str = "traverse-grid-headings";
/// The rows' scroller.
pub const ROWS_SCROLL: &str = "traverse-grid-rows";

/// The editor's settings (Traverse Editor Settings).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EditorSettings {
    /// Labels: automatically adjust scale to fit line length.
    pub label_auto_scale: bool,
    pub format: AngleFormat,
    /// Point conflict: overwrite the COGO point (otherwise create one).
    pub overwrite: bool,
    pub erase_on_new: bool,
    pub erase_on_open: bool,
    pub erase_on_load: bool,
    pub erase_on_close: bool,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self { label_auto_scale: true, format: AngleFormat::DecimalDms, overwrite: false, erase_on_new: false, erase_on_open: false, erase_on_load: false, erase_on_close: false }
    }
}

/// What the editor drew for a row.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Drawn {
    /// The row's COGO point.
    pub point: Option<u64>,
    /// A side shot's line.
    pub line: Option<u64>,
}

/// The pallet's state.
#[derive(Debug, Clone)]
pub struct TraverseEditor {
    pub open: bool,
    pub rows: Vec<Row>,
    pub selected: usize,
    /// The cell typed into last (committed on Enter or on leaving it).
    pub editing: Option<(usize, Cell)>,
    /// The row being typed into as it was before (put back when what is
    /// typed leaves it without a solution).
    pub before: Option<(usize, Row)>,
    pub solved: Vec<Option<RowResult>>,
    /// Each row's point as last shown (a row that stops solving keeps it).
    pub shown: Vec<Option<[f64; 2]>>,
    pub path: Option<std::path::PathBuf>,
    pub dirty: bool,
    /// Saved from the editor since it was opened, loaded or begun.
    pub saved: bool,
    pub draw: DrawMode,
    pub zoom: ZoomMode,
    pub arcs: bool,
    pub menu: Option<Menu>,
    pub status: Option<(String, bool)>,
    pub settings: EditorSettings,
    pub drawn: Vec<Drawn>,
    /// The traverse's polylines.
    pub polylines: Vec<u64>,
    pub pending: Option<Pending>,
    /// The drawing tab what was drawn belongs to.
    pub tab: Option<u64>,
    /// Up and Down in the rows.
    pub list_keys: ListKeys,
}

impl Default for TraverseEditor {
    fn default() -> Self {
        Self {
            open: false,
            rows: vec![Row { side: Side::Point, ..Default::default() }],
            selected: 0,
            editing: None,
            before: None,
            solved: Vec::new(),
            shown: Vec::new(),
            path: None,
            dirty: false,
            saved: false,
            draw: DrawMode::default(),
            zoom: ZoomMode::default(),
            arcs: true,
            menu: None,
            status: None,
            settings: EditorSettings::default(),
            drawn: Vec::new(),
            polylines: Vec::new(),
            pending: None,
            tab: None,
            list_keys: ListKeys::default(),
        }
    }
}

impl TraverseEditor {
    /// The rows with the empty row the grid always ends with.
    pub fn ensure_new_row(&mut self) {
        if self.rows.last().is_none_or(|r| !r.is_blank() || r.side == Side::Point && self.rows.len() > 1) {
            self.rows.push(Row::default());
        }
        self.drawn.resize(self.rows.len(), Drawn::default());
        self.shown.resize(self.rows.len(), None);
    }

    /// Solves the rows; `lookup` finds a drawing point by number or name.
    pub fn solve(&mut self, lookup: &dyn Fn(&str) -> Option<[f64; 2]>) {
        self.solved = trv::solve(&self.rows, self.settings.format, lookup);
        // A Chord Arc solved from radius and length keeps its chord.
        for (r, s) in self.rows.iter_mut().zip(&self.solved) {
            if let (Side::ChordArc, None, Some(Ok(s))) = (r.side, r.chord, s) {
                if r.distance.trim().is_empty() && trv::number(&r.length).is_some() {
                    r.chord = Some(s.chord);
                }
            }
        }
        self.shown.resize(self.rows.len(), None);
        self.status = None;
        for (k, r) in self.solved.iter().enumerate() {
            match r {
                Some(Ok(s)) => self.shown[k] = Some(s.end),
                Some(Err(e)) => self.status = Some((t!(e.message()).into_owned(), true)),
                None => {}
            }
        }
    }

    /// Measured: a row left without a solution once typed (radius too small,
    /// arc length too long or too short) gets a message box; the value
    /// typed stays in its cell and the traverse keeps the solution it had
    /// (`previous`: the solved rows and stations before the edit). Returns
    /// the message.
    pub fn refuse_no_solution(&mut self, previous: (Vec<Option<RowResult>>, Vec<Option<[f64; 2]>>)) -> Option<String> {
        let k = self.before.as_ref()?.0;
        if self.editing.is_some_and(|e| e.0 == k) {
            return None;
        }
        self.before.take()?;
        let message = match self.error(k)? {
            RowError::RadiusTooSmall | RowError::ArcTooLong | RowError::ArcTooShort => self.error(k)?.message(),
            _ => return None,
        };
        let (solved, shown) = previous;
        if solved.len() == self.solved.len() {
            self.solved = solved;
            self.shown = shown;
            self.status = None;
        }
        Some(message)
    }

    fn error(&self, k: usize) -> Option<&RowError> {
        self.solved.get(k).and_then(|r| r.as_ref()).and_then(|r| r.as_ref().err())
    }

    fn result(&self, k: usize) -> Option<&trv::Solved> {
        self.solved.get(k).and_then(|r| r.as_ref()).and_then(|r| r.as_ref().ok())
    }

    /// The row menu's action on row `k` (the grid's own part; drawing and
    /// the clipboard are the application's).
    pub fn row_action(&mut self, k: usize, a: RowAction) {
        let n = self.rows.len();
        match a {
            RowAction::InsertBefore if k < n => {
                self.rows.insert(k, Row::default());
                self.drawn.insert(k, Drawn::default());
                self.shown.insert(k, None);
                self.selected = k;
            }
            RowAction::InsertAfter if k < n => {
                self.rows.insert(k + 1, Row::default());
                self.drawn.insert((k + 1).min(self.drawn.len()), Drawn::default());
                self.shown.insert((k + 1).min(self.shown.len()), None);
                self.selected = k + 1;
            }
            RowAction::Delete if k + 1 < n => {
                self.rows.remove(k);
                if k < self.drawn.len() {
                    self.drawn.remove(k);
                }
                if k < self.shown.len() {
                    self.shown.remove(k);
                }
                self.selected = k.min(self.rows.len().saturating_sub(1));
            }
            RowAction::MoveUp if k > 0 && k + 1 < n => {
                self.rows.swap(k, k - 1);
                self.drawn.swap(k, k - 1);
                self.selected = k - 1;
            }
            RowAction::MoveDown if k + 2 < n => {
                self.rows.swap(k, k + 1);
                self.drawn.swap(k, k + 1);
                self.selected = k + 1;
            }
            _ => return,
        }
        self.dirty = true;
        self.ensure_new_row();
    }

    /// The rows as text, one line per row, cells tab-separated (Copy to
    /// Clipboard: all rows; Copy Selected: the selected one).
    pub fn clipboard_text(&self, only: Option<usize>) -> String {
        // Measured: the shown columns (no Arc columns with "Lines"), tab
        // separated, a line per row joined by a line feed, none after the last.
        let arcs = self.arcs;
        let keep = |i: usize| arcs || !(4..8).contains(&i);
        let head = ["Side", "Occupied Point", "Angle", "Distance", "Radial", "Radius", "Δ Angle", "Length", "North", "East", "Name", "Description"];
        let mut lines = vec![head.iter().enumerate().filter(|(i, _)| keep(*i)).map(|(_, h)| *h).collect::<Vec<_>>().join("\t")];
        for (k, r) in self.rows.iter().enumerate() {
            if only.is_some_and(|o| o != k) || (r.is_blank() && r.side != Side::Point) {
                continue;
            }
            let (n, e) = self.shown.get(k).copied().flatten().map_or((String::new(), String::new()), |p| (format!("{:.4}", p[1]), format!("{:.4}", p[0])));
            let cells = [
                r.side.name().to_string(),
                r.occupied.clone(),
                r.angle.clone(),
                r.distance.clone(),
                r.radial.clone(),
                r.radius.clone(),
                self.shown_cell(k, Cell::Delta).0,
                self.shown_cell(k, Cell::Length).0,
                n,
                e,
                r.name.clone(),
                r.description.clone(),
            ];
            lines.push(cells.iter().enumerate().filter(|(i, _)| keep(*i)).map(|(_, c)| c.as_str()).collect::<Vec<_>>().join("\t"));
        }
        lines.join("\n")
    }

    /// A cell's text and whether it was worked out (shown in italics).
    pub fn shown_cell(&self, k: usize, c: Cell) -> (String, bool) {
        let Some(r) = self.rows.get(k) else { return (String::new(), false) };
        // A later Point row shows how far it is from the station before it
        // (measured: read only, full precision).
        if r.side == Side::Point && c == Cell::Distance {
            let here = self.result(k).map(|s| s.end);
            let before = (0..k).rev().find(|j| self.rows[*j].side != Side::SideShot).and_then(|j| self.result(j)).map(|s| s.end);
            return match (here, before) {
                (Some(a), Some(b)) => (format!("{}", (a[0] - b[0]).hypot(a[1] - b[1])), true),
                _ => (String::new(), false),
            };
        }
        let typed = r.get(c).to_string();
        if !typed.trim().is_empty() || !r.side.is_arc() {
            return (typed, false);
        }
        let Some(s) = self.result(k) else { return (typed, false) };
        // A Chord Arc typed out of its solution keeps the length it had and
        // shows no Δ (measured).
        let stale = r.side == Side::ChordArc && trv::number(&r.radius).is_some_and(|v| (v.abs() - s.radius.abs()).abs() > 1e-6);
        match c {
            Cell::Delta if stale => (typed, false),
            Cell::Delta => (trv::dms_text(s.delta), true),
            Cell::Length => (format!("{:.3}", s.length), true),
            Cell::Radius if r.side == Side::ChordArc => (format!("{:.3}", s.radius), true),
            _ => (typed, false),
        }
    }
}

fn msg(m: TraverseMsg) -> Message {
    Message::Traverse(m)
}

pub const ICON_TRAVERSE: &[u8] = include_bytes!("../../../../assets/icons/civil/traverse.svg");
pub const ICON_EDITOR: &[u8] = include_bytes!("../../../../assets/icons/civil/traverse/editor.svg");
pub const ICON_ADJUST: &[u8] = include_bytes!("../../../../assets/icons/civil/traverse/adjust.svg");
const ICON_NEW: &[u8] = include_bytes!("../../../../assets/icons/ui/doc_new.svg");
const ICON_OPEN: &[u8] = include_bytes!("../../../../assets/icons/ui/folder_open.svg");
const ICON_LOAD: &[u8] = include_bytes!("../../../../assets/icons/blocks/select_objects.svg");
const ICON_SAVE: &[u8] = include_bytes!("../../../../assets/icons/ui/save.svg");
const ICON_SAVE_AS: &[u8] = include_bytes!("../../../../assets/icons/ui/file_export.svg");
const ICON_ZOOM: &[u8] = include_bytes!("../../../../assets/icons/zoom_ext.svg");
const ICON_ERASE: &[u8] = include_bytes!("../../../../assets/icons/erase.svg");
const ICON_DIRECTION: &[u8] = include_bytes!("../../../../assets/icons/civil/traverse/direction.svg");
const ICON_LABELS: &[u8] = include_bytes!("../../../../assets/icons/civil/traverse/labels.svg");
const ICON_CONFLICT: &[u8] = include_bytes!("../../../../assets/icons/civil/traverse/conflict.svg");
const ICON_HELP: &[u8] = include_bytes!("../../../../assets/icons/ui/help.svg");
const ICON_PICK: &[u8] = include_bytes!("../../../../assets/icons/ui/pick_point.svg");

/// Column widths, in grid order (row number first).
const W_NUM: f32 = 36.0;
fn width(c: Cell) -> f32 {
    match c {
        Cell::Side => 104.0,
        Cell::Occupied => 128.0,
        Cell::Angle => 100.0,
        Cell::Distance => 92.0,
        Cell::Radial => 84.0,
        Cell::Radius => 84.0,
        Cell::Delta => 92.0,
        Cell::Length => 84.0,
        Cell::Name => 72.0,
        Cell::Description => 132.0,
    }
}
const W_COORD: f32 = 104.0;
const ROW_H: f32 = 22.0;

fn caption(s: impl Into<String>) -> Element<'static, Message> {
    container(text(s.into()).size(10.5).style(|th: &Theme| iced::widget::text::Style { color: Some(chrome::muted(th)) }))
        .padding([0.0, km::CELL_PAD_X])
        .center_y(Length::Fixed(18.0))
        .into()
}

fn sep() -> Element<'static, Message> {
    container(Space::new().width(km::LINE).height(Length::Fixed(14.0)))
        .style(|th: &Theme| container::Style { background: Some(Background::Color(chrome::border(th))), ..Default::default() })
        .into()
}

fn tool<'a>(art: &'static [u8], tip: &'static str, m: TraverseMsg) -> Element<'a, Message> {
    kit::tool_button(crate::ui::icons::semantic(art, km::ROW_ICON), t!(tip).into_owned(), Some(msg(m)), false)
}

/// A thin rule across the side strip.
fn hsep() -> Element<'static, Message> {
    container(Space::new().width(Length::Fixed(km::TOOL_H - 4.0)).height(km::LINE))
        .style(|th: &Theme| container::Style { background: Some(Background::Color(chrome::border(th))), ..Default::default() })
        .into()
}

/// The file and graphics commands: a column of icons on the left.
fn side_strip<'a>(state: &'a TraverseEditor) -> Element<'a, Message> {
    let save = kit::tool_button(crate::ui::icons::semantic(ICON_SAVE, km::ROW_ICON), t!("Save").into_owned(), Some(msg(TraverseMsg::Save)), state.dirty);
    container(
        column![
            tool(ICON_NEW, "New", TraverseMsg::New),
            tool(ICON_OPEN, "Open", TraverseMsg::Open),
            tool(ICON_LOAD, "Load from entity", TraverseMsg::LoadFromEntity),
            save,
            tool(ICON_SAVE_AS, "Save As", TraverseMsg::SaveAs),
            hsep(),
            tool(ICON_ERASE, "Erase traverse graphics", TraverseMsg::Erase),
            hsep(),
            tool(ICON_ADJUST, "Traverse Adjustment", TraverseMsg::Balance),
            tool(crate::ui::icons::GEAR, "Settings", TraverseMsg::Settings),
            tool(ICON_HELP, "Help", TraverseMsg::Help),
        ]
        .spacing(4)
        .align_x(iced::Center),
    )
    .padding([km::TOOL_GAP, 4.0])
    .height(Length::Fill)
    .into()
}

/// A labelled on/off switch of the top bar.
fn switch<'a>(on: bool, label: &'static str, m: TraverseMsg) -> Element<'a, Message> {
    row![iced::widget::toggler(on).on_toggle(move |_| msg(m.clone())).size(16.0), text(t!(label).into_owned()).size(11)]
        .spacing(5)
        .align_y(iced::Center)
        .into()
}

/// The zoom choice as joined buttons.
fn zoom_segments<'a>(current: ZoomMode) -> Element<'a, Message> {
    let b = |label: &'static str, z: ZoomMode| -> Element<'a, Message> {
        button(text(t!(label).into_owned()).size(11))
            .on_press(msg(TraverseMsg::Zoom(z)))
            .style(crate::ui::style::form::button_style(z == current))
            .padding([3, 10])
            .into()
    };
    container(row![b("Row", ZoomMode::CurrentRow), b("All", ZoomMode::Extents), b("Off", ZoomMode::None)].spacing(2))
        .padding(2)
        .style(crate::ui::window::pdf_dialogs::well_style)
        .into()
}

/// The top bar: the file (name, unsaved mark, folder), what is drawn and
/// how the view follows the rows.
fn toolbar<'a>(state: &'a TraverseEditor) -> Element<'a, Message> {
    let name = state
        .path
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| t!("Untitled").into_owned());
    let folder = state.path.as_ref().and_then(|p| p.parent()).map(|p| p.display().to_string()).unwrap_or_default();
    let mut bar = row![text(name).size(12).font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::default() })].spacing(8).align_y(iced::Center);
    if state.dirty {
        bar = bar.push(
            container(text(t!("unsaved").into_owned()).size(10.5).style(|th: &Theme| iced::widget::text::Style { color: Some(chrome::warning(th)) }))
                .padding([1, 6])
                .style(|th: &Theme| container::Style {
                    background: Some(Background::Color(Color { a: 0.18, ..chrome::warning(th) })),
                    border: Border { radius: 3.0.into(), ..Default::default() },
                    ..Default::default()
                }),
        );
    }
    if !folder.is_empty() {
        bar = bar.push(text(folder).size(11).style(|th: &Theme| iced::widget::text::Style { color: Some(chrome::muted(th)) }));
    }
    // Points and lines cannot both be off.
    let points = match state.draw {
        DrawMode::PointsAndLines => DrawMode::Lines,
        DrawMode::Lines => DrawMode::PointsAndLines,
        DrawMode::Points => DrawMode::Points,
    };
    let lines = match state.draw {
        DrawMode::PointsAndLines => DrawMode::Points,
        DrawMode::Points => DrawMode::PointsAndLines,
        DrawMode::Lines => DrawMode::Lines,
    };
    bar = bar.push(Space::new().width(Length::Fill)).push(
        row![
            switch(state.draw.points(), "Points", TraverseMsg::Draw(points)),
            switch(state.draw.lines(), "Lines", TraverseMsg::Draw(lines)),
            switch(state.arcs, "Arcs", TraverseMsg::Arcs(!state.arcs)),
            sep(),
            crate::ui::icons::semantic(ICON_ZOOM, km::ROW_ICON),
            text(t!("Follow row").into_owned()).size(11),
            zoom_segments(state.zoom),
        ]
        .spacing(10)
        .align_y(iced::Center),
    );
    container(bar).padding([km::TOOL_GAP, km::GRID_INSET_L]).width(Length::Fill).into()
}

/// The two header rows: groups over the columns.
fn header<'a>(arcs: bool) -> Element<'a, Message> {
    let group = |label: &'static str, w: f32| -> Element<'a, Message> {
        container(text(t!(label).into_owned()).size(10).style(|th: &Theme| iced::widget::text::Style { color: Some(chrome::accent(th)) }))
            .width(Length::Fixed(w))
            .center_x(Length::Fixed(w))
            .padding(Padding::ZERO.top(2))
            .style(|th: &Theme| container::Style {
                border: Border { color: chrome::border(th), width: 0.0, radius: 0.0.into() },
                ..Default::default()
            })
            .into()
    };
    // "Lines" hides the Arc columns (measured); arcs still draw.
    let mut groups = row![
        Space::new().width(W_NUM + width(Cell::Side) + width(Cell::Occupied)),
        group("Point Line Chord", width(Cell::Angle) + width(Cell::Distance)),
    ];
    if arcs {
        groups = groups.push(group("Arc", width(Cell::Radial) + width(Cell::Radius) + width(Cell::Delta) + width(Cell::Length)));
    }
    let groups = groups.push(group("Coordinate", 2.0 * W_COORD)).push(group("COGO Point", width(Cell::Name) + width(Cell::Description)));
    let col = |label: &'static str, w: f32| -> Element<'a, Message> { container(caption(t!(label).into_owned())).width(Length::Fixed(w)).into() };
    let mut names = row![
        Space::new().width(W_NUM),
        col("Side", width(Cell::Side)),
        col("Occupied Point", width(Cell::Occupied)),
        col("Angle", width(Cell::Angle)),
        col("Distance", width(Cell::Distance)),
    ];
    if arcs {
        names = names.push(col("Radial", width(Cell::Radial))).push(col("Radius", width(Cell::Radius))).push(col("Δ Angle", width(Cell::Delta))).push(col("Length", width(Cell::Length)));
    }
    let names = names.extend([
        col("North", W_COORD),
        col("East", W_COORD),
        col("Name", width(Cell::Name)),
        col("Description", width(Cell::Description)),
    ]);
    container(column![groups, names])
        .style(|th: &Theme| container::Style {
            background: Some(Background::Color(chrome::surface_raised(th))),
            border: Border { color: chrome::border(th), width: 0.0, radius: 0.0.into() },
            ..Default::default()
        })
        .into()
}

fn cell_style(error: bool, worked_out: bool) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |th: &Theme, status| {
        let mut s = crate::ui::style::form::field_style(th, status);
        if error {
            s.border.color = chrome::danger(th);
            s.border.width = 1.5;
        }
        if worked_out {
            s.value = chrome::muted(th);
        }
        s
    }
}

fn readonly<'a>(value: String, w: f32, italic: bool) -> Element<'a, Message> {
    let mut t = text(value).size(11);
    if italic {
        t = t.font(iced::Font { style: iced::font::Style::Italic, ..iced::Font::DEFAULT });
    }
    container(t.style(|th: &Theme| iced::widget::text::Style { color: Some(chrome::muted(th)) }))
        .width(Length::Fixed(w))
        .padding([0.0, km::CELL_PAD_X + 2.0])
        .center_y(Length::Fixed(ROW_H))
        .into()
}

fn grid_row<'a>(state: &'a TraverseEditor, k: usize) -> Element<'a, Message> {
    let r = &state.rows[k];
    let selected = state.selected == k;
    let error = state.error(k).map(|e| e.cell());
    let num = {
        // The selected row's number has a marker before it (measured: the
        // grid marks the row there, not with a band).
        let mark = text(if selected { "\u{25B8}" } else { "" }).size(10).style(|th: &Theme| iced::widget::text::Style { color: Some(chrome::accent(th)) });
        let face = container(row![mark.width(Length::Fixed(9.0)), text((k + 1).to_string()).size(11)].align_y(iced::Center))
            .width(Length::Fixed(W_NUM - 4.0))
            .center_y(Length::Fixed(ROW_H))
            .padding([0, 2]);
        let face = mouse_area(face).on_press(msg(TraverseMsg::Select(k))).on_right_press(msg(TraverseMsg::ToggleMenu(Menu::Row(k))));
        let base: Element<'a, Message> = container(face).width(Length::Fixed(W_NUM)).into();
        if state.menu == Some(Menu::Row(k)) {
            let a = |label: &'static str, action: RowAction, on: bool| kit::menu::Item::new(t!(label).into_owned(), msg(TraverseMsg::Row(k, action))).enabled(on);
            let last = k + 1 >= state.rows.len();
            let items = vec![
                a("Insert Row Before", RowAction::InsertBefore, true),
                a("Insert Row After", RowAction::InsertAfter, true),
                a("Delete Row", RowAction::Delete, !last),
                kit::menu::Item::Separator,
                a("Move Up", RowAction::MoveUp, k > 0 && !last),
                a("Move Down", RowAction::MoveDown, k + 2 < state.rows.len()),
                kit::menu::Item::Separator,
                a("Renumber Points", RowAction::Renumber, true),
                kit::menu::Item::Separator,
                a("Copy to Clipboard", RowAction::Copy, true),
                a("Copy Selected to Clipboard", RowAction::CopySelected, true),
            ];
            let w = kit::menu::width(&items);
            iced_aw::DropDown::new(base, kit::menu::view(items), true)
                .width(Length::Fixed(w))
                .height(Length::Shrink)
                .alignment(iced_aw::drop_down::Alignment::BottomEnd)
                .on_dismiss(msg(TraverseMsg::CloseMenu))
                .into()
        } else {
            base
        }
    };
    let side = pick_list(Some(r.side.name().to_string()), Side::ALL.iter().map(|s| t!(s.name()).into_owned()).collect::<Vec<_>>(), |s: &String| s.clone())
        .on_select(move |s: String| {
            let side = Side::ALL.into_iter().find(|x| t!(x.name()) == s.as_str()).unwrap_or_default();
            msg(TraverseMsg::SetSide(k, side))
        })
        .text_size(11)
        .padding([2, 6])
        .width(Length::Fixed(width(Cell::Side) - 4.0));
    let mut line = row![num, container(side).width(Length::Fixed(width(Cell::Side))).center_y(Length::Fixed(ROW_H))].align_y(iced::Center);
    for c in [Cell::Occupied, Cell::Angle, Cell::Distance, Cell::Radial, Cell::Radius, Cell::Delta, Cell::Length] {
        if !state.arcs && matches!(c, Cell::Radial | Cell::Radius | Cell::Delta | Cell::Length) {
            continue;
        }
        if !c.editable(r.side) {
            let (value, worked) = state.shown_cell(k, c);
            line = if worked { line.push(readonly(value, width(c), true)) } else { line.push(Space::new().width(width(c))) };
            continue;
        }
        let (value, worked) = state.shown_cell(k, c);
        let typed = r.get(c).to_string();
        let computed = typed.is_empty() && worked;
        let shown = if computed { value.clone() } else { typed };
        let input = text_input(if worked { &value } else { "" }, &shown)
            .id(cell_id(k, c))
            .size(11)
            .font(if computed { iced::Font { style: iced::font::Style::Italic, ..iced::Font::DEFAULT } } else { iced::Font::DEFAULT })
            .padding([2, 4])
            .width(Length::Fill)
            .style(cell_style(error == Some(c), worked))
            .on_input(move |v| msg(TraverseMsg::Edit(k, c, v)))
            .on_submit(msg(TraverseMsg::Commit));
        let input: Element<'a, Message> = if c == Cell::Occupied {
            row![
                input,
                kit::row_tool_button(
                    crate::ui::icons::tinted(ICON_PICK, 12.0, chrome::text),
                    t!("Select a point").into_owned(),
                    Some(msg(TraverseMsg::PickPoint(k)))
                )
            ]
            .spacing(1)
            .align_y(iced::Center)
            .into()
        } else {
            input.into()
        };
        line = line.push(container(input).width(Length::Fixed(width(c))).padding([0, 1]));
    }
    let (n, e) = state.shown.get(k).copied().flatten().map_or((String::new(), String::new()), |p| (format!("{:.4}", p[1]), format!("{:.4}", p[0])));
    line = line.push(readonly(n, W_COORD, false)).push(readonly(e, W_COORD, false));
    for c in [Cell::Name, Cell::Description] {
        let input = text_input("", r.get(c))
            .id(cell_id(k, c))
            .size(11)
            .padding([2, 4])
            .width(Length::Fill)
            .style(cell_style(error == Some(c), false))
            .on_input(move |v| msg(TraverseMsg::Edit(k, c, v)))
            .on_submit(msg(TraverseMsg::Commit));
        line = line.push(container(input).width(Length::Fixed(width(c))).padding([0, 1]));
    }
    let body = mouse_area(container(line).height(Length::Fixed(ROW_H + 2.0)).center_y(Length::Fixed(ROW_H + 2.0))).on_press(msg(TraverseMsg::Select(k)));
    container(body)
        .style(move |th: &Theme| container::Style {
            background: selected.then(|| Background::Color(Color { a: 0.3, ..chrome::row_selected(th) })),
            border: Border { color: chrome::border(th), width: 0.0, radius: 0.0.into() },
            ..Default::default()
        })
        .into()
}

/// The text input of row `k`'s cell `c`.
pub fn cell_id(k: usize, c: Cell) -> iced::widget::Id {
    iced::widget::Id::from(format!("traverse-cell:{k}:{c:?}"))
}

fn grid_width(arcs: bool) -> f32 {
    let shown = |c: &Cell| arcs || !matches!(c, Cell::Radial | Cell::Radius | Cell::Delta | Cell::Length);
    W_NUM + Cell::ALL.iter().filter(|c| **c != Cell::Name && **c != Cell::Description && shown(c)).map(|c| width(*c)).sum::<f32>() + 2.0 * W_COORD + width(Cell::Name) + width(Cell::Description)
}

/// The floated pallet's first height: its toolbar, column headings, six
/// rows and the sideways scroll bar.
pub const FLOAT_HEIGHT: f32 = 236.0;

/// The pallet's width that shows the whole grid: the grid plus its title
/// strip, side tools and margins.
pub fn content_width(arcs: bool) -> f32 {
    // Side tools (with their padding), their rule and the grid's insets.
    grid_width(arcs) + km::TOOL_H + 8.0 + km::LINE + km::GRID_INSET_L + km::GRID_INSET_R
}

/// The pallet.
pub fn view(state: &TraverseEditor, width: f32, chrome_: Chrome) -> Element<'_, Message> {
    let title_bar = crate::ui::dock::title_bar(PanelId::TraverseEditor, t!("Traverse Editor").into_owned(), chrome_);
    // The rows scroll both ways with their bars on the pallet's visible
    // edges; the headings follow them sideways. Whole rows only, above the
    // sideways bar when the grid is wider than the pallet: the last row
    // shown is never cut in half.
    let wide = grid_width(state.arcs);
    let bar = if width < content_width(state.arcs) { 10.0 } else { 0.0 };
    let rows = iced::widget::responsive(move |size| {
        let mut rows = column![];
        for k in 0..state.rows.len() {
            rows = rows.push(grid_row(state, k));
        }
        let pitch = ROW_H + 2.0;
        let room = ((size.height - bar) / pitch).floor().max(1.0) * pitch;
        scrollable(rows.width(Length::Fixed(wide)))
            .id(iced::widget::Id::new(ROWS_SCROLL))
            .direction(scrollable::Direction::Both { vertical: scrollable::Scrollbar::new(), horizontal: scrollable::Scrollbar::new() })
            .on_scroll(move |v| {
                // The room over the sideways bar, where a row is in full view.
                let view = ListView {
                    height: v.bounds().height - bar,
                    ..ListView::from_viewport(v)
                };
                msg(TraverseMsg::RowsScrolled(v.absolute_offset().x, view))
            })
            // The sideways bar floats over the scroller's foot, below the rows.
            .height(Length::Fixed(room + bar))
    });
    let headings = scrollable(container(header(state.arcs)).width(Length::Fixed(wide)))
        .id(iced::widget::Id::new(HEADER_SCROLL))
        .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(0).scroller_width(0)));
    let grid = column![headings, rows].height(Length::Fill);
    let status: Element<'_, Message> = match &state.status {
        Some((s, error)) => {
            let error = *error;
            container(text(s.clone()).size(11).style(move |th: &Theme| iced::widget::text::Style { color: Some(if error { chrome::danger(th) } else { chrome::muted(th) }) }))
                .padding([2.0, km::GRID_INSET_L])
                .into()
        }
        None => Space::new().height(0).into(),
    };
    let main = column![toolbar(state), container(grid).padding(Padding::ZERO.left(km::GRID_INSET_L).top(km::TOOL_GAP)).height(Length::Fill), status];
    let body = row![side_strip(state), container(Space::new().width(km::LINE).height(Length::Fill)).style(|th: &Theme| container::Style { background: Some(Background::Color(chrome::border(th))), ..Default::default() }), main];
    kit::palette(title_bar, body, width)
}

/// The settings window's state (Traverse Editor Settings).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SettingsWindow {
    pub settings: EditorSettings,
    /// The name conflict list is open.
    pub conflict_open: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum SettingsMsg {
    AutoScale(bool),
    Format(AngleFormat),
    Overwrite(bool),
    EraseOnNew(bool),
    EraseOnOpen(bool),
    EraseOnLoad(bool),
    EraseOnClose(bool),
    ConflictList(bool),
    Ok,
    Help,
}

/// Traverse Editor Settings: labels, direction input, point conflicts and
/// when the traverse's graphics are erased.
pub fn view_settings(state: &SettingsWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    use crate::ui::style::form::{button_style, dialog_button, form_radio};
    let s = state.settings;
    let m = |x: SettingsMsg| Message::TraverseSettings(x);
    let muted = |th: &Theme| iced::widget::text::Style { color: Some(chrome::muted(th)) };
    // A card: icon and title, a muted note, its controls; the two cards of
    // a row as tall as each other.
    let card = |icon: &'static [u8], title: &'static str, note: &'static str, body: Element<'static, Message>, height: f32| -> Element<'static, Message> {
        let head = row![
            crate::ui::icons::semantic(icon, 16.0),
            text(t!(title).into_owned()).size(13).font(iced::Font { weight: iced::font::Weight::Semibold, ..iced::Font::default() }),
        ]
        .spacing(8)
        .align_y(iced::Center);
        container(column![head, text(t!(note).into_owned()).size(10.5).style(muted), Space::new().height(4), body].spacing(4))
            .padding([10, 12])
            .width(Length::Fill)
            .height(Length::Fixed(height))
            .style(crate::ui::window::pdf_dialogs::card_style)
            .into()
    };
    // The example a format reads 45.3 as.
    let example = |e: &'static str| -> Element<'static, Message> {
        container(text(e).size(10.5).font(iced::Font::MONOSPACE).style(|th: &Theme| iced::widget::text::Style { color: Some(chrome::accent(th)) }))
            .padding([2, 6])
            .style(crate::ui::window::pdf_dialogs::well_style)
            .into()
    };
    let choice = |label: String, f: AngleFormat, e: &'static str| -> Element<'static, Message> {
        row![form_radio(label, f, Some(s.format), move |v| m(SettingsMsg::Format(v))), Space::new().width(Length::Fill), example(e)].align_y(iced::Center).into()
    };
    let direction = column![
        choice(t!("Decimal dms").into_owned(), AngleFormat::DecimalDms, "45.3 = 45°30'"),
        choice(t!("Decimal").into_owned(), AngleFormat::Decimal, "45.3 = 45°18'"),
    ]
    .spacing(8);
    let labels = row![
        text(t!("Scale to line length").into_owned()).size(11),
        Space::new().width(Length::Fill),
        iced::widget::toggler(s.label_auto_scale).on_toggle(move |v| m(SettingsMsg::AutoScale(v))).size(16.0),
    ]
    .align_y(iced::Center);
    let conflict = column![
        form_radio(t!("Create a new COGO point").into_owned(), false, Some(s.overwrite), move |v| m(SettingsMsg::Overwrite(v))),
        form_radio(t!("Overwrite the existing one").into_owned(), true, Some(s.overwrite), move |v| m(SettingsMsg::Overwrite(v))),
    ]
    .spacing(8);
    let check = |label: &'static str, on: bool, f: fn(bool) -> SettingsMsg| kit::form::check(t!(label).into_owned(), on, Some(m(f(!on))));
    let erase = column![
        check("New traverse", s.erase_on_new, SettingsMsg::EraseOnNew),
        check("Another traverse is opened", s.erase_on_open, SettingsMsg::EraseOnOpen),
        check("Loaded from an entity", s.erase_on_load, SettingsMsg::EraseOnLoad),
        check("The editor closes", s.erase_on_close, SettingsMsg::EraseOnClose),
    ];
    let top = row![
        card(ICON_DIRECTION, "Direction format", "Number typed in angle cells", direction.into(), 118.0),
        card(ICON_LABELS, "Labels", "Side label size", labels.into(), 118.0),
    ]
    .spacing(10);
    let bottom = row![
        card(ICON_CONFLICT, "Point conflict", "When the number or name already exists", conflict.into(), 172.0),
        card(ICON_ERASE, "Erase graphics", "Erase the temporary graphics when", erase.into(), 172.0),
    ]
    .spacing(10);
    let footer = row![
        button(text("?").size(12)).on_press(m(SettingsMsg::Help)).style(button_style(false)).padding([5, 11]),
        Space::new().width(Length::Fill),
        dialog_button(t!("Cancel"), Message::CloseModal, false),
        dialog_button(t!("OK"), m(SettingsMsg::Ok), true),
    ]
    .spacing(6)
    .align_y(iced::Center);
    column![top, bottom, footer].spacing(10).padding([12, 12]).width(sizing.width).into()
}

/// The question unsaved changes ask before the editor loads another
/// traverse or closes.
pub fn view_unsaved(pending: Pending, sizing: crate::ui::modal::ModalSizing) -> Element<'static, Message> {
    use crate::ui::style::form::dialog_button;
    let q = |a: UnsavedAnswer| Message::TraverseUnsaved(a);
    let closing = pending == Pending::Close;
    let lead = text(t!("You have unsaved changes in this traverse. What do you want to do?").into_owned()).size(12.5);
    let choice = |title: &'static str, a: UnsavedAnswer, primary: bool| -> Element<'static, Message> {
        dialog_button(t!(title), q(a), primary).into()
    };
    let buttons: Vec<Element<'static, Message>> = if closing {
        // Measured order: save (the default), discard, keep in the editor.
        vec![choice("Save changes", UnsavedAnswer::Save, true), choice("Discard changes", UnsavedAnswer::Discard, false), choice("Keep changes in Traverse Editor", UnsavedAnswer::Cancel, false)]
    } else {
        vec![choice("Cancel", UnsavedAnswer::Cancel, false), choice("Discard changes and load new file", UnsavedAnswer::Discard, false), choice("Save changes and load new file", UnsavedAnswer::Save, true)]
    };
    // Measured at the width of its answers and message (the push to the
    // right only once laid out), so the window is no wider.
    let push = if sizing.width == Length::Fill { Length::Fill } else { Length::Shrink };
    let mut foot = row![Space::new().width(push)].spacing(6).align_y(iced::Center);
    for b in buttons {
        foot = foot.push(b);
    }
    let badge = crate::ui::icons::tinted(crate::ui::icons::WARNING, 22.0, chrome::warning);
    column![row![badge, lead].spacing(10).align_y(iced::Center), foot].spacing(16).padding([14, 14]).width(sizing.width).into()
}

/// Why Load Balance Tool did not start, with OK.
pub fn view_notice(message: &str, icon: u8, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    use crate::ui::style::form::dialog_button;
    let lead = text(t!(message).into_owned()).size(12.5);
    let push = if sizing.width == Length::Fill { Length::Fill } else { Length::Shrink };
    let foot = row![Space::new().width(push), dialog_button(t!("OK"), Message::CloseModal, true)].spacing(6).align_y(iced::Center);
    let body = match icon {
        1 => row![crate::ui::icons::tinted(crate::ui::icons::WARNING, 22.0, chrome::warning), lead],
        2 => row![crate::ui::icons::themed_primary(crate::ui::icons::INFO, 22.0), lead],
        _ => row![lead],
    };
    column![body.spacing(10).align_y(iced::Center), foot].spacing(16).padding([14, 14]).width(sizing.width).into()
}

/// An answer to the unsaved changes question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsavedAnswer {
    Save,
    Discard,
    Cancel,
}

/// The editor's drawing colour of a temporary label.
pub const LABEL_COLOR: Color = Color::WHITE;
