//! The Surface Explorer pallet (SURFACEEXPLORER, #4772): every surface of
//! the drawing, each composite with its sources under it in order (nested
//! composites nested) and each difference surface with its base and
//! comparison. Per surface its triangles, plan area, lowest and highest
//! level, and how a composite stands to its sources. On a composite's
//! sources: Move Up / Move Down (Ctrl+Up / Ctrl+Down), Remove, Add, and a
//! tick to switch one off without removing it; each is one undo step. The
//! right-click menu zooms to, selects, rebuilds, shows the properties of or
//! edits the surface. The list belongs to the drawing tab in front.

use crate::scene::composite_surface::{Method, Standing};
use crate::scene::surface_explorer::{Kind, Role, Row};
use crate::ui::dock::PanelId;
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::messages::ArrowKey;
use crate::ui::style::kit_metrics as km;
use document::Handle;
use iced::widget::{button, column, container, mouse_area, pick_list, row, text, Space};
use iced::{Element, Fill};

/// The pallet's icon.
pub const ICON: &[u8] = include_bytes!("../../../../../assets/icons/civil/surfaces/explorer.svg");

/// What the right-click menu does with its row's surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    ZoomTo,
    Select,
    Rebuild,
    Properties,
    Edit,
}

/// What the pallet sends.
#[derive(Debug, Clone, PartialEq)]
pub enum SurfaceExplorerMsg {
    Select(usize),
    /// The right-click menu of a row.
    Menu(usize),
    CloseMenu,
    /// Switch the source in this row off or on.
    Toggle(usize),
    Up,
    Down,
    Remove,
    /// The surface the drop-down shows, for Add.
    Pick(String),
    Add,
    Act(usize, Action),
}

/// The pallet's state. The rows are those of the tab `tab`.
#[derive(Debug, Clone, Default)]
pub struct SurfaceExplorerPalette {
    pub show: bool,
    pub tab: u64,
    pub rows: Vec<Row>,
    /// The tab and the drawing's revision the rows were made from.
    pub made_from: Option<(u64, u64)>,
    pub selected: Option<usize>,
    /// The row whose right-click menu is open.
    pub menu: Option<usize>,
    /// Every surface of the drawing by name, for Add.
    pub surfaces: Vec<String>,
    pub pick: Option<String>,
    /// Up and Down move through the list (after a click in it).
    pub keys_active: bool,
}

/// A change to a composite's source list the pallet asks for: the app
/// writes it as one CREATECOMPOSITESURFACE EDIT line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Switch the `n`th source off (`true`) or on.
    Switch { composite: Handle, n: usize, off: bool },
    /// Move the `n`th source one place up (`true`) or down.
    Move { composite: Handle, n: usize, up: bool },
    Remove { composite: Handle, n: usize },
    Add { composite: Handle, surface: String },
}

fn msg(m: SurfaceExplorerMsg) -> Message {
    Message::SurfaceExplorer(m)
}

impl SurfaceExplorerPalette {
    /// Puts in the rows of tab `tab`, made at `revision`, keeping the
    /// selected surface selected where it still is.
    pub fn set_rows(&mut self, tab: u64, revision: u64, rows: Vec<Row>, surfaces: Vec<String>) {
        let key = |r: &Row| (r.handle, r.parent, r.depth);
        let was = self.selected.and_then(|k| self.rows.get(k)).map(key).filter(|_| self.tab == tab);
        self.selected = was.and_then(|w| rows.iter().position(|r| key(r) == w));
        if self.tab != tab || self.menu.is_some_and(|k| k >= rows.len()) {
            self.menu = None;
        }
        self.tab = tab;
        self.rows = rows;
        self.made_from = Some((tab, revision));
        if self.pick.as_ref().is_none_or(|p| !surfaces.contains(p)) {
            self.pick = surfaces.first().cloned();
        }
        self.surfaces = surfaces;
    }

    /// The composite a row is a source of, with the source's place; `None`
    /// for a row that is no composite's source.
    fn source_of(&self, k: usize) -> Option<(Handle, usize)> {
        let r = self.rows.get(k)?;
        let Role::Source(n) = r.role else { return None };
        Some((r.parent?, n))
    }

    /// How many sources the composite `parent` lists, under row `k`'s
    /// composite row.
    fn siblings(&self, k: usize) -> usize {
        let r = &self.rows[k];
        let start = (0..k).rev().find(|j| self.rows[*j].depth < r.depth).map_or(0, |j| j + 1);
        self.rows[start..]
            .iter()
            .take_while(|o| o.depth >= r.depth)
            .filter(|o| o.depth == r.depth && o.parent == r.parent)
            .count()
    }

    /// The composite the selected row is or is a source of: Add goes there.
    pub fn target(&self) -> Option<Handle> {
        let k = self.selected?;
        let r = self.rows.get(k)?;
        match (r.kind, self.source_of(k)) {
            (Some(Kind::Composite(_)), _) => Some(r.handle),
            (_, Some((composite, _))) => Some(composite),
            _ => None,
        }
    }

    /// The change a message asks for, if it is one the selection allows.
    pub fn change(&self, m: &SurfaceExplorerMsg) -> Option<Change> {
        let selected = || self.selected.and_then(|k| Some((k, self.source_of(k)?)));
        match m {
            SurfaceExplorerMsg::Toggle(k) => {
                let (composite, n) = self.source_of(*k)?;
                Some(Change::Switch { composite, n, off: !self.rows[*k].off })
            }
            SurfaceExplorerMsg::Up => {
                let (_, (composite, n)) = selected()?;
                (n > 0).then_some(Change::Move { composite, n, up: true })
            }
            SurfaceExplorerMsg::Down => {
                let (k, (composite, n)) = selected()?;
                (n + 1 < self.siblings(k)).then_some(Change::Move { composite, n, up: false })
            }
            SurfaceExplorerMsg::Remove => {
                let (k, (composite, n)) = selected()?;
                (self.siblings(k) > 1).then_some(Change::Remove { composite, n })
            }
            SurfaceExplorerMsg::Add => {
                let composite = self.target()?;
                let surface = self.pick.clone()?;
                let k = self.rows.iter().position(|r| r.handle == composite && r.kind.is_some())?;
                let taken = self.rows.iter().skip(k + 1).take_while(|r| r.depth > self.rows[k].depth);
                let listed = taken.filter(|r| r.parent == Some(composite)).any(|r| r.name == surface);
                (!listed && self.rows[k].name != surface).then_some(Change::Add { composite, surface })
            }
            _ => None,
        }
    }

    /// Applies a message that changes only the pallet.
    pub fn update(&mut self, m: SurfaceExplorerMsg) {
        match m {
            SurfaceExplorerMsg::Select(k) => {
                self.selected = (k < self.rows.len()).then_some(k);
                self.menu = None;
            }
            SurfaceExplorerMsg::Menu(k) => {
                self.selected = (k < self.rows.len()).then_some(k);
                self.menu = self.selected;
            }
            SurfaceExplorerMsg::CloseMenu | SurfaceExplorerMsg::Act(..) => self.menu = None,
            SurfaceExplorerMsg::Pick(s) => self.pick = Some(s),
            _ => {}
        }
    }

    /// Up or Down in the list (Ctrl moves a source: the app asks
    /// [`Self::change`] for that).
    pub fn arrow(&mut self, direction: ArrowKey) {
        if let Some(to) = crate::ui::list_keys::step(self.selected, self.rows.len(), 1, direction) {
            self.selected = Some(to);
            self.menu = None;
        }
    }
}

/// How a composite stands to its sources, in words.
pub fn standing_text(standing: &Standing) -> String {
    match standing {
        Standing::UpToDate => crate::t!("Up to date").into_owned(),
        Standing::NotChecked => crate::t!("Not checked in this session").into_owned(),
        Standing::SourceDeleted => crate::t!("Out of date: a source surface was deleted").into_owned(),
        Standing::SourceOutOfDate(name) => crate::tf!("Out of date: its source \"{}\" is out of date", name).into_owned(),
        Standing::Failed(reason) => crate::tf!("Out of date, the last update failed: {}", reason).into_owned(),
    }
}

/// What the row's surface is, in words.
pub fn kind_text(kind: Option<Kind>) -> String {
    match kind {
        None => crate::t!("(deleted)").into_owned(),
        Some(Kind::Tin) => crate::t!("TIN surface").into_owned(),
        Some(Kind::Grid) => crate::t!("Grid surface").into_owned(),
        Some(Kind::Volume) => crate::t!("Difference surface").into_owned(),
        Some(Kind::Composite(m)) => crate::tf!(
            "Composite: {}",
            crate::ui::window::composite_surface::method_label(m.keyword())
        )
        .into_owned(),
    }
}

/// The row's second line: its numbers, and a composite's standing.
pub fn facts_text(r: &Row) -> String {
    let mut parts = Vec::new();
    match r.facts {
        Some(f) => parts.push(
            crate::tf!(
                "{} triangles, area {}, levels {} to {}",
                f.triangles,
                format!("{:.1}", f.area),
                format!("{:.3}", f.lowest),
                format!("{:.3}", f.highest)
            )
            .into_owned(),
        ),
        None if r.kind.is_some() => parts.push(crate::t!("no triangles").into_owned()),
        None => {}
    }
    if let Some(s) = &r.standing {
        parts.push(standing_text(s));
    }
    parts.join(" · ")
}

fn row_name(r: &Row) -> String {
    let name = if r.kind.is_none() { crate::t!("(deleted)").into_owned() } else { r.name.clone() };
    match r.role {
        Role::Base => crate::tf!("Base: {}", name).into_owned(),
        Role::Comparison => crate::tf!("Comparison: {}", name).into_owned(),
        _ if r.off => crate::tf!("{} (off)", name).into_owned(),
        _ => name,
    }
}

fn menu_card<'a>(p: &SurfaceExplorerPalette, k: usize) -> Element<'a, Message> {
    let r = &p.rows[k];
    let composite = matches!(r.kind, Some(Kind::Composite(_)));
    let exists = r.kind.is_some();
    let item = |caption: std::borrow::Cow<'static, str>, action: Action, on: bool| {
        kit::text_button(caption, on.then_some(msg(SurfaceExplorerMsg::Act(k, action))), false)
    };
    let items = column![
        item(crate::t!("Zoom to"), Action::ZoomTo, exists),
        item(crate::t!("Select"), Action::Select, exists),
        item(crate::t!("Rebuild"), Action::Rebuild, composite),
        item(crate::t!("Properties"), Action::Properties, exists),
        item(crate::t!("Edit Composite Surface..."), Action::Edit, composite),
        kit::text_button(crate::t!("Close"), Some(msg(SurfaceExplorerMsg::CloseMenu)), false),
    ]
    .spacing(2);
    container(items)
        .padding(4)
        .style(crate::ui::style::panel_look::popup_style)
        .into()
}

/// The pallet in the tab `tab`.
pub fn view<'a>(p: &'a SurfaceExplorerPalette, tab: u64, width: f32, chrome: crate::ui::dock::Chrome) -> Element<'a, Message> {
    let title_bar = crate::ui::dock::title_bar(PanelId::SurfaceExplorer, crate::t!("Surface Explorer").into_owned(), chrome);
    if p.tab != tab || p.rows.is_empty() {
        return kit::palette(title_bar, kit::empty_state(crate::t!("The drawing has no surfaces.")), width);
    }
    let on = |m: SurfaceExplorerMsg| p.change(&m).map(|_| msg(m));
    let edit = p.target().and_then(|t| p.rows.iter().position(|r| r.handle == t && r.kind.is_some()));
    let tools = row![
        kit::text_button(crate::t!("Move Up"), on(SurfaceExplorerMsg::Up), false),
        kit::text_button(crate::t!("Move Down"), on(SurfaceExplorerMsg::Down), false),
        kit::text_button(crate::t!("Remove"), on(SurfaceExplorerMsg::Remove), false),
        kit::text_button(crate::t!("Edit"), edit.map(|k| msg(SurfaceExplorerMsg::Act(k, Action::Edit))), false),
    ]
    .spacing(km::TOOL_GAP)
    .align_y(iced::Center);
    let add = row![
        pick_list(p.pick.clone(), p.surfaces.clone(), |s: &String| s.clone())
            .on_select(|s| msg(SurfaceExplorerMsg::Pick(s)))
            .text_size(12)
            .width(Fill),
        kit::text_button(crate::t!("Add"), on(SurfaceExplorerMsg::Add), false),
    ]
    .spacing(km::TOOL_GAP)
    .align_y(iced::Center);
    let mut list = column![].spacing(1);
    for (k, r) in p.rows.iter().enumerate() {
        let selected = p.selected == Some(k);
        let name = text(row_name(r)).size(12);
        let name: Element<'a, Message> = if r.off { name.style(crate::ui::style::common::muted_style).into() } else { name.into() };
        let lines = column![
            row![name, Space::new().width(Fill), text(kind_text(r.kind)).size(11).style(crate::ui::style::common::muted_style)].spacing(6),
            text(facts_text(r)).size(11).style(crate::ui::style::common::muted_style),
        ]
        .spacing(1);
        let mut line = row![Space::new().width(14.0 * r.depth as f32)].spacing(4).align_y(iced::Center);
        if p.source_of(k).is_some() {
            line = line.push(
                iced::widget::checkbox(!r.off)
                    .on_toggle(move |_| msg(SurfaceExplorerMsg::Toggle(k)))
                    .size(km::FORM_CHECK),
            );
        }
        line = line.push(lines);
        let cell = button(line)
            .on_press(msg(SurfaceExplorerMsg::Select(k)))
            .padding([3, 6])
            .width(Fill)
            .style(crate::ui::style::form::button_style(selected));
        list = list.push(mouse_area(cell).on_right_press(msg(SurfaceExplorerMsg::Menu(k))));
        if p.menu == Some(k) {
            list = list.push(container(menu_card(p, k)).padding(iced::Padding::ZERO.left(14.0 * r.depth as f32 + 20.0)));
        }
    }
    let body = column![
        kit::band(tools),
        container(add).padding([4, 8]),
        container(kit::scroll_area(list)).height(Fill).padding([0, 4]),
    ];
    kit::palette(title_bar, body, width)
}

/// The method a composite row shows, for tests and the app.
pub fn method_of(r: &Row) -> Option<Method> {
    match r.kind {
        Some(Kind::Composite(m)) => Some(m),
        _ => None,
    }
}

#[cfg(test)]
#[path = "surface_explorer_tests.rs"]
mod tests;
