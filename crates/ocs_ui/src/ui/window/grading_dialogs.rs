//! The Grading menu's windows and pallets: Create Grading Group, Select
//! Grading Group, Select Surface, Grading layer, Select a Criteria Set,
//! Grading Criteria and Auto-Balance Volumes, the Grading Creation Tools
//! pallet and the Grading Volume Tools pallet.

use iced::widget::{Space, button, column, container, pick_list, row, scrollable, text, text_input, tooltip};
use iced::{Background, Border, Element, Fill, Length, Theme};

use crate::modules::civil::grading_tools::{Criteria, CriteriaTarget, Slope, OVERLAPS};
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button, field_style};
use crate::ui::window::parcel_dialogs::{Multiline, StyleField, StyleRow, STYLE_COLORS, STYLE_LINEWEIGHTS};
use crate::ui::window::pdf_dialogs::card;
use crate::ui::window::surface_dialogs::{NameStep, ObjectLayerStep};

macro_rules! icon {
    ($path:literal) => {
        include_bytes!(concat!("../../../../../assets/icons/", $path, ".svg"))
    };
}

static GROUP_ICON: &[u8] = icon!("civil/gradinggroup");
static GRADING_ICON: &[u8] = icon!("civil/grading");
static INFILL_ICON: &[u8] = icon!("civil/gradinginfill");
static SURFACE_ICON: &[u8] = icon!("civil/surface");
static LAYER_ICON: &[u8] = icon!("layers/panel");
static SET_ICON: &[u8] = icon!("ui/list");
static EDIT_ICON: &[u8] = icon!("ui/pencil");
static DELETE_ICON: &[u8] = icon!("ui/trash");
static VOLUME_ICON: &[u8] = icon!("civil/surfaces/boundedvolume");
static DETACH_ICON: &[u8] = icon!("civil/surfaces/grading");
static EDITOR_ICON: &[u8] = icon!("table");
static ELEVATION_ICON: &[u8] = icon!("civil/editfeatureline");
static GROUP_PROPS_ICON: &[u8] = icon!("ui/gear");
static PROPS_ICON: &[u8] = icon!("properties");
static EXPAND_ICON: &[u8] = icon!("civil/parcel/expand");
static COLLAPSE_ICON: &[u8] = icon!("civil/parcel/collapse");
static PICK_ICON: &[u8] = icon!("blocks/select_objects");
static RAISE_ICON: &[u8] = icon!("ui/up");
static LOWER_ICON: &[u8] = icon!("ui/down");
static BALANCE_ICON: &[u8] = icon!("ui/swap");
static NEW_ICON: &[u8] = icon!("ui/plus");
static ZOOM_ICON: &[u8] = icon!("zoom_ext");
static FLATTEN_ICON: &[u8] = icon!("ui/minus");
static REVERSE_ICON: &[u8] = icon!("ui/refresh");
static BREAKS_ICON: &[u8] = icon!("ui/eye");
static UNSELECT_ICON: &[u8] = icon!("ui/close");
static PROFILE_ICON: &[u8] = icon!("civil/profile");
static FOLD_OPEN_ICON: &[u8] = icon!("ui/tri_down");
static FOLD_SHUT_ICON: &[u8] = icon!("ui/tri_right");
static COPY_ICON: &[u8] = icon!("ui/copy");
static RAISE_LOWER_ICON: &[u8] = icon!("ui/resize");
static INCREMENT_ICON: &[u8] = icon!("ui/pencil");
static LOCK_ICON: &[u8] = icon!("ui/view_lock");
static UNLOCK_ICON: &[u8] = icon!("ui/view_unlock");
static CARET_ICON: &[u8] = icon!("ui/tri_down");
static DETAIL_ICON: &[u8] = icon!("ui/search");

/// Which slope a criteria row is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    One,
    Cut,
    Fill,
}

/// A criteria row that takes a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamKey {
    Value,
    Format(Which),
    Slope(Which),
    Search,
    Overlap,
}

/// The split buttons of the pallet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradingMenu {
    Criteria,
    Create,
    Edit,
    More,
}

/// The items of a split button's list: (button id, label).
pub fn menu_items(menu: GradingMenu) -> &'static [(&'static str, &'static str)] {
    match menu {
        GradingMenu::Criteria => &[
            ("CRITERIANEW", "Create New"),
            ("CRITERIACOPY", "Copy Current Selection"),
            ("CRITERIAEDIT", "Edit Current Selection"),
            ("CRITERIAPICK", "Pick from Drawing"),
        ],
        GradingMenu::Create => &[
            ("CREATE", "Create Grading"),
            ("COPYCREATE", "Copy Create Grading"),
            ("TRANSITION", "Create Transition"),
            ("INFILL", "Create Infill"),
        ],
        GradingMenu::Edit => &[("EDIT", "Edit Grading"), ("DELETE", "Delete Grading"), ("CHANGEGROUP", "Change Grading Group")],
        GradingMenu::More => &[("VOLUME", "Grading Volume Tools"), ("DETACHED", "Create Detached Surface")],
    }
}

/// A folding section of Grading Properties (`Props*`) and Grading Group
/// Properties (`Group*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fold {
    PropsDescription,
    PropsStyles,
    PropsGeneral,
    GroupDescription,
    GroupSurface,
    GroupBase,
    GroupUses,
}

/// Which folding sections are open; kept for the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Folds(u8);

impl Default for Folds {
    /// The descriptions and the group's uses start shut.
    fn default() -> Self {
        let mut f = Folds(0);
        for k in [Fold::PropsStyles, Fold::PropsGeneral, Fold::GroupSurface, Fold::GroupBase] {
            f.toggle(k);
        }
        f
    }
}

impl Folds {
    pub fn open(self, f: Fold) -> bool {
        self.0 & (1 << f as u8) != 0
    }

    pub fn toggle(&mut self, f: Fold) {
        self.0 ^= 1 << f as u8;
    }
}

/// What a style list's edit menu does (measured: Create New, Copy Current
/// Selection, Edit Current Selection, Pick from Drawing); its button shows
/// the last one used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StyleAct {
    New,
    Copy,
    #[default]
    Edit,
    Pick,
}

impl StyleAct {
    pub const ALL: [StyleAct; 4] = [StyleAct::New, StyleAct::Copy, StyleAct::Edit, StyleAct::Pick];

    fn label(self) -> &'static str {
        match self {
            StyleAct::New => "Create New...",
            StyleAct::Copy => "Copy Current Selection...",
            StyleAct::Edit => "Edit Current Selection...",
            StyleAct::Pick => "Pick from Drawing",
        }
    }

    fn icon(self) -> &'static [u8] {
        match self {
            StyleAct::New => NEW_ICON,
            StyleAct::Copy => COPY_ICON,
            StyleAct::Edit => EDIT_ICON,
            StyleAct::Pick => PICK_ICON,
        }
    }
}

/// The label of a pallet button id.
pub fn button_label(id: &str) -> String {
    let label = match id {
        "GROUP" => "Set the Grading Group",
        "SURFACE" => "Set the Target Surface",
        "LAYER" => "Set the Grading Layers",
        "SET" => "Select a Criteria Set",
        "EDITOR" => "Grading Editor",
        "ELEVEDITOR" => "Grading Elevation Editor",
        "GROUPPROPS" => "Grading Group Properties",
        "PROPS" => "Grading Properties",
        "EXPAND" => "Expand the toolbar",
        "SELECTION" => "Select gradings",
        _ => {
            return [GradingMenu::Criteria, GradingMenu::Create, GradingMenu::Edit, GradingMenu::More]
                .iter()
                .flat_map(|m| menu_items(*m).iter())
                .find(|(b, _)| *b == id)
                .map(|(_, l)| t!(*l).into_owned())
                .unwrap_or_else(|| id.to_string());
        }
    };
    t!(label).into_owned()
}

/// The Grading Creation Tools pallet: open, the open list and the item
/// each split button's face runs.
#[derive(Debug, Clone, Default)]
pub struct GradingTools {
    pub open: bool,
    pub menu: Option<GradingMenu>,
    pub create: usize,
    pub edit: usize,
    pub more: usize,
    /// The style list whose menu is open (0: the style, 1: cut, 2: fill).
    pub style_menu: Option<u8>,
    /// The style list a Pick from Drawing is for.
    pub style_pick: Option<u8>,
    /// The content's height and the room it has, as last measured.
    pub fit: (f32, f32),
    /// Each style list's last action, its button's face (measured: per
    /// list, Edit again when the lists are shown anew).
    pub style_last: [StyleAct; 3],
}

/// The pallet's state of one drawing.
#[derive(Debug, Clone)]
pub struct GradingDoc {
    /// The current grading group and target surface (records).
    pub group: Option<u64>,
    pub surface: Option<u64>,
    pub layer: String,
    /// The criteria sets (name, criteria) and the current set and criteria.
    pub sets: Vec<(String, Vec<Criteria>)>,
    pub set: usize,
    pub criteria: usize,
    pub expanded: bool,
    /// The styles chosen for the next gradings (the style, cut, fill);
    /// `None`: the drawing's defaults.
    pub styles: [Option<String>; 3],
    /// The infills' style (measured: asked on the drawing's first infill).
    pub infill_style: Option<String>,
    /// Values typed in the grid that do not read yet.
    pub edits: Vec<(ParamKey, String)>,
    /// The drawing's linear precision and unit mark.
    pub precision: usize,
    pub unit: &'static str,
}

impl GradingDoc {
    pub fn current(&self) -> Option<&Criteria> {
        self.sets.get(self.set).and_then(|s| s.1.get(self.criteria))
    }

    pub fn current_mut(&mut self) -> Option<&mut Criteria> {
        self.sets.get_mut(self.set).and_then(|s| s.1.get_mut(self.criteria))
    }
}

/// The names the pallets show: the group, the target surface and the
/// grading styles of the drawing (one style; cut and fill).
#[derive(Debug, Clone, Default)]
pub struct ToolNames {
    pub group: String,
    pub surface: String,
    pub style: String,
    pub cut_style: String,
    pub fill_style: String,
    /// The drawing's grading styles.
    pub styles: Vec<String>,
}

/// The Grading Volume Tools pallet.
#[derive(Debug, Clone)]
pub struct VolumeTools {
    pub open: bool,
    pub expanded: bool,
    /// Selection instead of Entire Group.
    pub selection: bool,
    pub step: String,
    /// Cut, Fill, Net, Description; newest first.
    pub history: Vec<[String; 4]>,
    /// Selection's footprints.
    pub selected: Vec<u64>,
}

impl Default for VolumeTools {
    fn default() -> Self {
        VolumeTools { open: false, expanded: false, selection: false, step: String::new(), history: Vec::new(), selected: Vec::new() }
    }
}

/// Create Grading Group.
#[derive(Debug, Clone)]
pub struct CreateGroupWindow {
    pub name: String,
    pub number_style: usize,
    pub start: u64,
    pub increment: u64,
    pub name_step: Option<NameStep>,
    pub description: Multiline,
    pub auto_surface: bool,
    pub use_group_name: bool,
    /// The drawing's surface styles by name.
    pub styles: Vec<(String, u64)>,
    pub style: usize,
    pub spacing: String,
    pub angle: String,
    pub base_on: bool,
    /// The drawing's TIN surfaces by name.
    pub surfaces: Vec<(String, u64)>,
    pub base: usize,
    pub error: Option<String>,
    /// 0 Information, 1 Surface and volume.
    pub tab: usize,
    /// Whether the surface style's edit menu is open, and its last action.
    pub style_menu: bool,
    pub style_last: StyleAct,
}

/// Select Grading Group of the pallet: sites with their groups (name,
/// record, description).
#[derive(Debug, Clone)]
pub struct SelectGroupWindow {
    pub sites: Vec<(String, Vec<(String, u64, String)>)>,
    pub site: usize,
    pub group: usize,
}

/// Select Surface: the drawing's TIN surfaces (name, record, description).
#[derive(Debug, Clone)]
pub struct SelectSurfaceWindow {
    pub surfaces: Vec<(String, u64, String)>,
    pub surface: usize,
}

/// The grading layer and its Object Layer step.
#[derive(Debug, Clone)]
pub struct LayerWindow {
    pub layer: String,
    pub step: Option<ObjectLayerStep>,
}

/// The infills' style: the drawing's grading styles and the one picked.
#[derive(Debug, Clone)]
pub struct InfillStyleWindow {
    pub styles: Vec<String>,
    pub style: usize,
    /// Whether the style's edit menu is open, and its last action.
    pub menu: bool,
    pub last: StyleAct,
}

/// Select a Criteria Set.
#[derive(Debug, Clone)]
pub struct CriteriaSetWindow {
    pub sets: Vec<String>,
    pub set: usize,
}

/// Select a Grading Criteria: Create Transition's criteria for the end
/// (the sets with their criteria's names, the set and criteria chosen).
#[derive(Debug, Clone)]
pub struct EndCriteriaWindow {
    pub sets: Vec<(String, Vec<String>)>,
    pub set: usize,
    pub criteria: usize,
}

/// Grading Criteria - <name>: a working copy of the criteria.
#[derive(Debug, Clone)]
pub struct CriteriaWindow {
    pub criteria: Criteria,
    /// Made by Create New or Copy Current Selection: OK adds it to the set.
    pub new: bool,
    pub edits: Vec<(ParamKey, String)>,
    pub precision: usize,
    pub unit: &'static str,
    pub error: Option<String>,
}

/// Auto-Balance Volumes.
#[derive(Debug, Clone)]
pub struct AutoBalanceWindow {
    pub required: String,
    pub error: Option<String>,
}

/// Grading Properties: the grading's group (the drawing's groups: name,
/// record, description), its cut and fill styles and what it is made with.
#[derive(Debug, Clone)]
pub struct GradingPropsWindow {
    pub grading: u64,
    pub groups: Vec<(String, u64, String)>,
    pub group: usize,
    /// The drawing's grading styles.
    pub styles: Vec<String>,
    pub cut_style: usize,
    pub fill_style: usize,
    pub criteria: String,
    pub set: String,
    pub error: Option<String>,
    pub folds: Folds,
    /// The style list whose edit menu is open (`true`: the fill style) and
    /// each list's last action (cut, fill).
    pub style_menu: Option<bool>,
    pub style_last: [StyleAct; 2],
}

/// The center marker's size types, by their stored number.
pub const MARKER_SIZES: [&str; 3] = ["Percentage of Screen", "Plotted Size", "Fixed Size"];
/// A grading style's components, in plan and in model (measured).
pub const GRADING_COMPONENTS: [&str; 6] = ["Center Marker", "Daylight Line", "Projection Lines", "Internal Edges", "Solid Shading", "Slope Pattern"];

/// A grading style while it is made (Create New, Copy Current Selection)
/// or edited (Edit Current Selection): Information, Center Marker, Slope
/// Patterns, Display and Summary.
#[derive(Debug, Clone)]
pub struct GradingStyleWindow {
    /// The style edited, or the one a new style or a copy starts from.
    pub source: u64,
    pub act: StyleAct,
    /// The list the window came from (`true`: the fill style).
    pub fill: bool,
    /// Opened from the pallet's style list `k` (0: the style, 1: cut, 2:
    /// fill): OK makes it that list's style.
    pub tools: Option<u8>,
    /// The name the title shows: the one the window opened with.
    pub title: String,
    pub tab: usize,
    pub name: String,
    pub description: Multiline,
    pub created_by: String,
    pub created: String,
    pub modified_by: String,
    pub modified: String,
    /// 0 percentage of screen, 1 plotted size, 2 fixed size.
    pub size_type: usize,
    /// Each size type's value as shown ("2%", "41.67mm", "10.000m").
    pub sizes: [String; 3],
    pub slope_pattern: bool,
    /// The drawing's slope pattern styles and the one picked.
    pub patterns: Vec<(String, u64)>,
    pub pattern: usize,
    pub slope_range: bool,
    pub slope_min: String,
    pub slope_max: String,
    /// The Display page's view direction: 0 plan, 1 model.
    pub view: usize,
    /// The components by view direction.
    pub rows: Vec<Vec<StyleRow>>,
    pub layers: Vec<String>,
    /// The layers' colours, for the Color cells of rows by layer.
    pub layer_colors: Vec<(String, (u8, u8, u8))>,
    pub linetypes: Vec<String>,
    pub error: Option<String>,
}

/// Style Detail of a grading style list: each style's Information and a
/// preview in its plan colours.
#[derive(Debug, Clone)]
pub struct GradingStyleDetailWindow {
    pub names: Vec<String>,
    /// Description, created by, date created, last modified by, date
    /// modified.
    pub infos: Vec<[String; 5]>,
    /// Each style's plan components: shown, and their colour (`None`: the
    /// ink colour).
    pub looks: Vec<Vec<(bool, Option<(u8, u8, u8)>)>>,
    pub current: usize,
    /// 0 Information, 1 Preview.
    pub tab: usize,
}

/// An edit of the grading style window or of Style Detail.
#[derive(Debug, Clone)]
pub enum StyleMsg {
    Tab(usize),
    Name(String),
    Description(iced::widget::text_editor::Action),
    /// Summary's Description, Created By and marker sizes.
    DescriptionText(String),
    CreatedBy(String),
    SizeType(String),
    Size(String),
    SizeAt(usize, String),
    SlopePattern(bool),
    Pattern(String),
    SlopeRange(bool),
    Min(String),
    Max(String),
    View(String),
    Visible(usize, bool),
    Field(usize, StyleField, String),
    Apply,
    /// Style Detail: the style shown, the page.
    Detail(String),
    DetailTab(usize),
}

/// Grading Group Properties of group `group`: its information (the
/// description written to the group's record; the name not: the codec
/// keeps no writer for it), its automatic surface and volume base surface, and what its gradings
/// use.
#[derive(Debug, Clone)]
pub struct GroupPropsWindow {
    pub group: u64,
    pub tab: usize,
    pub name: String,
    pub description: String,
    /// The automatic surface's name, when the group has one.
    pub surface: Option<String>,
    pub spacing: String,
    pub angle: String,
    pub base_on: bool,
    /// The drawing's TIN surfaces by name.
    pub surfaces: Vec<(String, u64)>,
    pub base: usize,
    pub gradings: usize,
    pub criteria: Vec<(String, usize)>,
    pub targets: Vec<String>,
    pub styles: Vec<(String, usize)>,
    /// The undo depth when the window opened: Cancel takes back what it
    /// made (measured: a surface made from it goes with Cancel).
    pub undo_depth: usize,
    pub error: Option<String>,
    pub folds: Folds,
}

/// The Grading Editor pallet: the grading shown and its values (as a
/// criteria), the target surface and the drawing's surfaces.
#[derive(Debug, Clone, Default)]
pub struct GradingEditor {
    pub open: bool,
    pub grading: Option<u64>,
    pub values: Option<Criteria>,
    pub surface: String,
    pub surfaces: Vec<String>,
    pub edits: Vec<(ParamKey, String)>,
    pub precision: usize,
    pub unit: &'static str,
}

/// One row of the Grading Elevation Editor.
#[derive(Debug, Clone, PartialEq)]
pub struct ElevationRow {
    pub station: String,
    pub elevation: String,
    pub length: String,
    pub grade_back: String,
    pub grade_ahead: String,
    /// The elevation over the Relative to surface (blank off it, or with
    /// no surface chosen).
    pub relative: String,
    /// An elevation point (not a PI).
    pub elevation_point: bool,
    /// The feature line's vertex the row is; `None` where a grading turns
    /// between cut and fill (measured: listed read only).
    pub vertex: Option<usize>,
    /// Its station and elevation, and the Relative to surface's elevation
    /// under it (the profile's values).
    pub s: f64,
    pub z: f64,
    pub surface: Option<f64>,
}

/// The Grading Elevation Editor pallet: the feature line shown, the rows
/// picked, the increment and the rows typed into that do not read yet.
#[derive(Debug, Clone, Default)]
pub struct ElevationEditor {
    pub open: bool,
    /// Its marks are on the drawing (the drawing's temporary graphics).
    pub marked: bool,
    /// The drawing's geometry epoch the marks were drawn at: an edit made
    /// anywhere else (undo, redo, a grip) draws them again.
    pub marks_epoch: u64,
    pub feature: Option<u64>,
    pub selected: Vec<usize>,
    pub increment: String,
    pub breaks_only: bool,
    pub edits: Vec<(usize, String)>,
    /// Set Increment: the increment box takes typing (measured: it does
    /// not at first).
    pub increment_on: bool,
    /// Raise/Lower: the box shows the elevation of the first row the
    /// rows worked on and takes the new one.
    pub raise_lower: Option<String>,
    /// Relative to surface (`None`: <none>, measured as the start).
    pub relative: Option<u64>,
    /// Flatten's last choice (measured: kept): constant grade, else
    /// constant elevation.
    pub flatten_grade: bool,
    /// The grade being typed: its row, ahead (else back) and the text.
    pub grade_edit: Option<(usize, bool, String)>,
}

/// The window shown (the one over another closes back to it).
#[derive(Debug, Clone)]
pub enum GradingWindow {
    CreateGroup(CreateGroupWindow),
    SelectGroup(SelectGroupWindow),
    SelectSurface(SelectSurfaceWindow),
    Layer(LayerWindow),
    CriteriaSet(CriteriaSetWindow),
    InfillStyle(InfillStyleWindow),
    EndCriteria(EndCriteriaWindow),
    Criteria(CriteriaWindow),
    AutoBalance(AutoBalanceWindow),
    GradingProps(GradingPropsWindow),
    GroupProps(GroupPropsWindow),
    /// The Grading Elevation Editor's Flatten (`true`: Constant Grade).
    Flatten(bool),
    /// The Grading Elevation Editor's Insert Elevation Point.
    InsertPoint(InsertPointWindow),
    /// The Grading Elevation Editor's Elevations from Surface.
    FromSurface(FromSurfaceWindow),
    /// A grading style made or edited from a style list.
    Style(Box<GradingStyleWindow>),
    StyleDetail(GradingStyleDetailWindow),
}

/// Insert PVI: the station and elevation of the point inserted (measured:
/// the picked point's station and the elevation there).
#[derive(Debug, Clone)]
pub struct InsertPointWindow {
    pub station: String,
    pub elevation: String,
    pub error: Option<String>,
}

/// Set Elevations from Surface: the surface (the drawing's TIN surfaces:
/// name, record), grade breaks where the line crosses its triangles and
/// a height over it.
#[derive(Debug, Clone)]
pub struct FromSurfaceWindow {
    pub surfaces: Vec<(String, u64)>,
    pub surface: usize,
    pub breaks: bool,
    pub relative: bool,
    pub height: String,
    pub error: Option<String>,
}

impl GradingWindow {
    pub fn title(&self) -> String {
        match self {
            GradingWindow::CreateGroup(w) if w.name_step.is_some() => t!("Name Template").into_owned(),
            GradingWindow::CreateGroup(_) => t!("Create Grading Group").into_owned(),
            GradingWindow::SelectGroup(_) => t!("Select Grading Group").into_owned(),
            GradingWindow::SelectSurface(_) => t!("Select Surface").into_owned(),
            GradingWindow::Layer(w) if w.step.as_ref().is_some_and(|s| s.list.is_some()) => t!("Layer Selection").into_owned(),
            GradingWindow::Layer(w) if w.step.is_some() => t!("Object Layer").into_owned(),
            GradingWindow::Layer(_) => t!("Grading layer").into_owned(),
            GradingWindow::CriteriaSet(_) => t!("Select a Criteria Set").into_owned(),
            GradingWindow::InfillStyle(_) => t!("Grading Style").into_owned(),
            GradingWindow::EndCriteria(_) => t!("Select a Grading Criteria").into_owned(),
            GradingWindow::Criteria(w) => crate::tf!("Grading Criteria - {}", w.criteria.name).into_owned(),
            GradingWindow::AutoBalance(_) => t!("Auto-Balance Volumes").into_owned(),
            GradingWindow::GradingProps(_) => t!("Grading Properties").into_owned(),
            GradingWindow::GroupProps(w) => crate::tf!("Grading Group Properties - {}", w.name).into_owned(),
            GradingWindow::Flatten(_) => t!("Flatten").into_owned(),
            GradingWindow::InsertPoint(_) => t!("Insert PVI").into_owned(),
            GradingWindow::FromSurface(_) => t!("Set Elevations from Surface").into_owned(),
            GradingWindow::Style(w) => crate::tf!("Grading Style - {}", w.title).into_owned(),
            GradingWindow::StyleDetail(_) => t!("Style Detail").into_owned(),
        }
    }

    /// The window's size (width, height).
    pub fn size(&self) -> (u16, u16) {
        match self {
            GradingWindow::CreateGroup(w) if w.name_step.is_some() => (460, 440),
            // These three size to their content (open sections, menus);
            // the height is only a bound.
            GradingWindow::CreateGroup(_) => (560, 900),
            GradingWindow::GradingProps(_) => (460, 900),
            GradingWindow::GroupProps(_) => (480, 900),
            GradingWindow::Layer(w) if w.step.as_ref().is_some_and(|s| s.list.is_some()) => (640, 480),
            GradingWindow::Layer(w) if w.step.is_some() => (440, 420),
            GradingWindow::Layer(_) => (400, 230),
            GradingWindow::SelectGroup(_) => (420, 400),
            GradingWindow::SelectSurface(_) => (400, 330),
            GradingWindow::CriteriaSet(_) => (380, 260),
            GradingWindow::InfillStyle(_) => (400, 380),
            GradingWindow::EndCriteria(_) => (380, 320),
            GradingWindow::Criteria(_) => (560, 640),
            GradingWindow::AutoBalance(_) => (380, 230),
            GradingWindow::Flatten(_) => (380, 260),
            GradingWindow::InsertPoint(_) => (380, 280),
            GradingWindow::FromSurface(_) => (420, 380),
            GradingWindow::Style(_) => (800, 560),
            GradingWindow::StyleDetail(_) => (460, 560),
        }
    }
}

#[derive(Debug, Clone)]
pub enum GradingDialogMsg {
    /// A pallet button (`GROUP`, `SURFACE`, …, a list item's id).
    Button(&'static str),
    /// The editors' tab picked: the Grading Editor (`true`) or the
    /// Grading Elevation Editor.
    EditorTab(bool),
    Menu(GradingMenu),
    MenuPick(GradingMenu, usize),
    /// The criteria list's pick (by name).
    PickCriteria(String),
    /// The pallet's grid: a value typed or chosen, a lock.
    Param(ParamKey, String),
    Lock(ParamKey, bool),
    // Create Grading Group
    Name(String),
    OpenName,
    Description(iced::widget::text_editor::Action),
    DescriptionText(String),
    AutoSurface(bool),
    UseGroupName(bool),
    Style(String),
    Spacing(String),
    Angle(String),
    BaseOn(bool),
    Base(String),
    // Select Grading Group / Select Surface
    Site(String),
    Group(String),
    PickSite,
    PickGroup,
    CreateGroup,
    Surface(String),
    PickSurface,
    // Grading layer
    Layer(String),
    OpenLayer,
    // Select a Criteria Set
    Set(String),
    /// The infills' style picked.
    InfillStyle(String),
    // Select a Grading Criteria (the set is `Set`)
    EndCriteria(String),
    // Grading Criteria
    CriteriaName(String),
    CriteriaDescription(String),
    CriteriaParam(ParamKey, String),
    CriteriaLock(ParamKey, bool),
    // Auto-Balance Volumes
    Required(String),
    // Grading Volume Tools
    Selection(bool),
    Step(String),
    CutStyle(String),
    FillStyle(String),
    /// Grading Properties' Select a Grading.
    SelectGrading,
    /// The pallet's style lists (0: the style, 1: cut, 2: fill): a style
    /// chosen, the menu opened or shut, a menu action.
    ToolStyle(u8, String),
    ToolStyleMenu(Option<u8>),
    ToolStyleAct(u8, StyleAct),
    /// The pallet's content (`false`) or its room (`true`) measured: the
    /// pallet's height fits the content.
    ToolsMeasured(bool, f32),
    /// A style list's Pick from Drawing (`true`: the fill style).
    PickStyle(bool),
    Apply,
    EditorParam(ParamKey, String),
    EditorSurface(String),
    Elevation(ElevationMsg),
    // Flatten / Insert PVI / Set Elevations from Surface
    FlattenGrade(bool),
    InsertStation(String),
    InsertElevation(String),
    SurfaceBreaks(bool),
    SurfaceRelative(bool),
    SurfaceHeight(String),
    /// Create Grading Group's page.
    Tab(usize),
    Fold(Fold),
    /// A style list's edit menu opened or shut (Grading Properties: `Some`
    /// the list, `true` the fill style; Create Grading Group: the surface
    /// style).
    StyleMenu(Option<bool>),
    /// A style list's edit menu item (Grading Properties: `true` the fill
    /// style; Create Grading Group: the surface style).
    StyleAct(bool, StyleAct),
    /// A style list's Style Detail (`true`: the fill style).
    StyleDetail(bool),
    GradingStyle(StyleMsg),
    Ok,
    DismissError,
    Help(&'static str),
}

/// The Grading Elevation Editor's controls.
#[derive(Debug, Clone)]
pub enum ElevationMsg {
    Select,
    Zoom,
    /// A row picked or unpicked.
    Row(usize),
    /// A row's elevation typed.
    Value(usize, String),
    /// Raise (`true`) or lower the rows picked by the increment.
    Step(bool),
    Increment(String),
    Flatten,
    Delete,
    FromSurface,
    Reverse,
    Breaks(bool),
    Unselect,
    QuickProfile,
    /// Raise/Lower: the box takes the rows' new elevation.
    RaiseLower,
    RaiseLowerText(String),
    /// The typed elevation applied (Enter in the box).
    RaiseLowerApply,
    SetIncrement,
    Insert,
    /// Relative to surface chosen by name (`<none>` for none).
    Relative(String),
    PickRelative,
    /// A row's grade typed (ahead, else back), then applied (Enter):
    /// measured, the point ahead (behind) takes the elevation the grade
    /// gives; with rows picked, each picked row's in turn.
    Grade(usize, bool, String),
    GradeApply(usize, bool),
}

fn msg(m: GradingDialogMsg) -> Message {
    Message::GradingDialog(m)
}

fn small<'a>(s: impl Into<String>) -> iced::widget::Text<'a> {
    text(s.into()).size(11)
}

/// A list's arrow (split buttons, chips): centred in its button.
fn caret<'a>() -> Element<'a, Message> {
    container(crate::ui::icons::themed(CARET_ICON, 8.0)).center_y(Length::Fixed(14.0)).into()
}

/// A value's lock: open while unlocked, closed and accented while locked;
/// `on` is None where the lock is only shown.
fn lock_button<'a>(locked: bool, on: Option<GradingDialogMsg>) -> Element<'a, Message> {
    tooltip(
        button(crate::ui::icons::themed(if locked { LOCK_ICON } else { UNLOCK_ICON }, 12.0)).on_press_maybe(on.map(msg)).style(button_style(locked)).padding([4, 6]),
        container(small(t!("Lock").into_owned())).padding(4).style(container::rounded_box),
        tooltip::Position::Bottom,
    )
    .into()
}

fn labelled<'a>(label: String, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    row![small(label).style(muted_style).width(Length::Fixed(130.0)), content.into()].spacing(8).align_y(iced::Center).into()
}

fn field<'a>(value: &str, on: Option<fn(String) -> GradingDialogMsg>) -> Element<'a, Message> {
    let mut input = text_input("", value).size(11).padding([4, 8]).width(Fill).style(field_style);
    if let Some(on) = on {
        input = input.on_input(move |s| msg(on(s)));
    }
    input.into()
}

fn choice<'a>(current: String, options: Vec<String>, on: Option<fn(String) -> GradingDialogMsg>) -> Element<'a, Message> {
    let list = pick_list(Some(current), options, |s: &String| s.clone()).text_size(11).padding([4, 8]).width(Fill);
    match on {
        Some(on) => list.on_select(move |s| msg(on(s))).into(),
        None => list.into(),
    }
}

fn icon_button<'a>(icon: &'static [u8], m: Option<GradingDialogMsg>) -> Element<'a, Message> {
    button(crate::ui::icons::themed(icon, 13.0)).on_press_maybe(m.map(msg)).style(button_style(false)).padding([3, 7]).into()
}

fn read_only<'a>(value: String) -> Element<'a, Message> {
    container(small(value)).padding([4, 8]).width(Fill).style(crate::ui::window::pdf_dialogs::well_style).into()
}

fn error_band<'a>(error: &Option<String>) -> Option<Element<'a, Message>> {
    let error = error.clone()?;
    Some(
        container(
            row![
                small(error),
                Space::new().width(Fill),
                button(crate::ui::icons::themed(crate::ui::icons::CLOSE, 10.0)).on_press(msg(GradingDialogMsg::DismissError)).style(button_style(false)).padding([1, 6]),
            ]
            .spacing(8)
            .align_y(iced::Center),
        )
        .padding([6, 10])
        .width(Fill)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().danger.base.color.scale_alpha(0.18))),
            border: Border { radius: 4.0.into(), ..Default::default() },
            ..Default::default()
        })
        .into(),
    )
}

fn footer<'a>(help: &'static str, ok: Option<Message>) -> Element<'a, Message> {
    row![
        button(text("?").size(12)).on_press(msg(GradingDialogMsg::Help(help))).style(button_style(false)).padding([5, 11]),
        Space::new().width(Fill),
        dialog_button(t!("Cancel"), Message::CloseModal, false),
        crate::ui::style::form::dialog_button_styled_opt(
            t!("OK"),
            crate::ui::style::form::on_enter_maybe(ok),
            button::primary
        ),
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}

/// A heading with a round badge.
fn heading<'a>(icon: &'static [u8], title: String, line: String) -> Element<'a, Message> {
    let badge = container(crate::ui::icons::themed(icon, 18.0))
        .width(34)
        .height(34)
        .center_x(34)
        .center_y(34)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().primary.base.color.scale_alpha(0.13))),
            border: Border { radius: 17.0.into(), ..Default::default() },
            ..Default::default()
        });
    row![
        badge,
        column![
            text(title).size(13).font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT }),
            small(line).style(muted_style),
        ]
        .spacing(3),
    ]
    .spacing(10)
    .align_y(iced::Center)
    .into()
}

/// The window on top.
pub fn view_window<'a>(w: &'a GradingWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    let body: Element<'a, Message> = match w {
        GradingWindow::CreateGroup(w) => {
            if let Some(step) = &w.name_step {
                return crate::ui::window::surface_dialogs::view_name(step, sizing);
            }
            view_create_group(w, sizing.height)
        }
        GradingWindow::SelectGroup(w) => view_select_group(w, sizing.height),
        GradingWindow::SelectSurface(w) => view_select_surface(w, sizing.height),
        GradingWindow::Layer(w) => {
            if let Some(step) = &w.step {
                return match &step.list {
                    Some(list) => crate::ui::window::surface_dialogs::view_layer_list(list, sizing),
                    None => crate::ui::window::surface_dialogs::view_object_layer(step, sizing),
                };
            }
            view_layer(w, sizing.height)
        }
        GradingWindow::CriteriaSet(w) => view_set(w, sizing.height),
        GradingWindow::InfillStyle(w) => view_infill_style(w, sizing.height),
        GradingWindow::EndCriteria(w) => view_end_criteria(w, sizing.height),
        GradingWindow::Criteria(w) => view_criteria(w, sizing.height),
        GradingWindow::AutoBalance(w) => view_balance(w, sizing.height),
        GradingWindow::GradingProps(w) => view_grading_props(w, sizing.height),
        GradingWindow::GroupProps(w) => view_group_props(w, sizing.height),
        GradingWindow::Flatten(grade) => view_flatten(*grade, sizing.height),
        GradingWindow::InsertPoint(w) => view_insert_point(w, sizing.height),
        GradingWindow::FromSurface(w) => view_from_surface(w, sizing.height),
        GradingWindow::Style(w) => view_style(w, sizing.height),
        GradingWindow::StyleDetail(w) => view_style_detail(w, sizing.height),
    };
    column![body].padding([10, 12]).width(sizing.width).height(sizing.height).into()
}

fn view_create_group(w: &CreateGroupWindow, h: Length) -> Element<'_, Message> {
    let auto = w.auto_surface;
    let style = w.styles.get(w.style).map(|s| s.0.clone()).unwrap_or_default();
    let base = w.surfaces.get(w.base).map(|s| s.0.clone()).unwrap_or_default();
    let number = |value: &str, on: fn(String) -> GradingDialogMsg, kind: crate::entities::entry::EntryKind| -> Element<'_, Message> {
        let input = text_input("", value).size(11).padding([4, 8]).width(Fill);
        match auto {
            // The angle is shown with its degree mark, "3.0000 (d)".
            true => crate::ui::style::panel_look::number_checked(input.on_input(move |s| msg(on(s))), value.trim().trim_end_matches("(d)"), kind, field_style),
            false => input.style(field_style).into(),
        }
    };
    let tabs = crate::ui::kit::tabs(vec![(t!("Information").into_owned(), msg(GradingDialogMsg::Tab(0))), (t!("Surface and volume").into_owned(), msg(GradingDialogMsg::Tab(1)))], w.tab);
    let page: Element<'_, Message> = match w.tab {
        0 => card(
            t!("Information").into_owned(),
            column![
                stacked(
                    t!("Name").into_owned(),
                    row![field(&w.name, Some(GradingDialogMsg::Name)), button(text("…").size(11)).on_press(msg(GradingDialogMsg::OpenName)).style(button_style(false)).padding([3, 9])]
                        .spacing(6)
                        .align_y(iced::Center),
                ),
                stacked(
                    t!("Description").into_owned(),
                    iced::widget::text_editor(&w.description.0).size(11).padding([4, 8]).height(Length::Fixed(110.0)).on_action(|a| msg(GradingDialogMsg::Description(a))),
                ),
            ]
            .spacing(8),
        ),
        _ => {
            // Measured: only Copy Current Selection is written for a
            // surface style here; the other items wait for a surface style
            // window.
            let enabled = [StyleAct::Copy, StyleAct::Pick];
            let menu = style_split(w.style_last, &enabled, |a| GradingDialogMsg::StyleAct(false, a), auto.then(|| GradingDialogMsg::StyleMenu(if w.style_menu { None } else { Some(false) })), w.style_menu);
            let mut surface = column![
                crate::ui::kit::form::check(t!("Create").into_owned(), auto, Some(msg(GradingDialogMsg::AutoSurface(!auto)))),
                crate::ui::kit::form::check(t!("Use the group name").into_owned(), w.use_group_name, auto.then(|| msg(GradingDialogMsg::UseGroupName(!w.use_group_name)))),
                stacked(
                    t!("Surface style").into_owned(),
                    row![choice(style, w.styles.iter().map(|s| s.0.clone()).collect(), auto.then_some(GradingDialogMsg::Style as fn(String) -> GradingDialogMsg)), menu].spacing(6).align_y(iced::Center),
                ),
            ]
            .spacing(8);
            if w.style_menu && auto {
                surface = surface.push(style_menu(&enabled, w.style_last, |a| GradingDialogMsg::StyleAct(false, a)));
            }
            let surface = surface.push(
                row![
                    stacked(t!("Spacing").into_owned(), number(&w.spacing, GradingDialogMsg::Spacing, crate::entities::entry::LENGTH)),
                    stacked(t!("Angle").into_owned(), number(&w.angle, GradingDialogMsg::Angle, crate::entities::entry::EntryKind::Angle)),
                ]
                .spacing(8),
            );
            let volume = column![
                crate::ui::kit::form::check(t!("Volume base surface").into_owned(), w.base_on, auto.then(|| msg(GradingDialogMsg::BaseOn(!w.base_on)))),
                stacked(
                    t!("Base surface").into_owned(),
                    row![
                        choice(base, w.surfaces.iter().map(|s| s.0.clone()).collect(), (auto && w.base_on).then_some(GradingDialogMsg::Base as fn(String) -> GradingDialogMsg)),
                        icon_button(PICK_ICON, (auto && w.base_on).then_some(GradingDialogMsg::PickSurface)),
                    ]
                    .spacing(6)
                    .align_y(iced::Center),
                ),
                small(t!("The group's volumes are measured against this surface.").into_owned()).style(muted_style),
            ]
            .spacing(8);
            crate::ui::window::pdf_dialogs::card_row(vec![(Some(t!("Automatic surface").into_owned()), surface.into()), (Some(t!("Volume").into_owned()), volume.into())], 10.0)
        }
    };
    let mut body = column![heading(GROUP_ICON, t!("Create Grading Group").into_owned(), t!("Name and description; the surface and volume settings are on the second page.").into_owned()), tabs, page].spacing(10);
    if let Some(band) = error_band(&w.error) {
        body = body.push(band);
    }
    column![scrollable(body).height(h), footer("group", Some(msg(GradingDialogMsg::Ok)))].spacing(10).into()
}

/// A label over its control.
fn stacked<'a>(label: String, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    column![small(label).style(muted_style), content.into()].spacing(4).width(Fill).into()
}

/// A label with its value at the far end, read only.
fn value_row<'a>(label: String, value: String) -> Element<'a, Message> {
    row![small(label).style(muted_style).width(Fill), small(value)].spacing(8).into()
}

/// A card that folds: its title (and `summary` at the far end) opens and
/// shuts it.
fn fold<'a>(title: String, summary: String, f: Fold, folds: Folds, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let open = folds.open(f);
    let head = button(
        row![
            crate::ui::icons::themed(if open { FOLD_OPEN_ICON } else { FOLD_SHUT_ICON }, 9.0),
            text(title.to_uppercase()).size(10).style(crate::ui::window::pdf_dialogs::accent_text),
            Space::new().width(Fill),
            small(summary).style(muted_style),
        ]
        .spacing(6)
        .align_y(iced::Center),
    )
    .on_press(msg(GradingDialogMsg::Fold(f)))
    .style(button::text)
    .padding(0)
    .width(Fill);
    let mut col = column![head].spacing(8);
    if open {
        col = col.push(content.into());
    }
    container(col).padding([10, 12]).width(Fill).style(crate::ui::window::pdf_dialogs::card_style).into()
}

/// A style list's split button (every style list uses it): the face
/// runs the last action used and shows its icon (measured: Edit Current
/// Selection at first), the arrow opens the menu.
fn style_split<'a>(last: StyleAct, enabled: &[StyleAct], act: impl Fn(StyleAct) -> GradingDialogMsg, arrow: Option<GradingDialogMsg>, open: bool) -> Element<'a, Message> {
    let face = (arrow.is_some() && enabled.contains(&last)).then(|| msg(act(last)));
    row![
        tooltip(
            button(crate::ui::icons::themed(last.icon(), 12.0)).on_press_maybe(face).style(button_style(false)).padding([4, 6]),
            container(small(t!(last.label()).into_owned())).padding(4).style(container::rounded_box),
            tooltip::Position::Bottom,
        ),
        button(caret()).on_press_maybe(arrow.map(msg)).style(button_style(open)).padding([4, 4]),
    ]
    .spacing(1)
    .align_y(iced::Center)
    .into()
}

/// A style list's menu: the actions not in `enabled` shown off, the last
/// one used checked (measured).
fn style_menu<'a>(enabled: &[StyleAct], last: StyleAct, act: impl Fn(StyleAct) -> GradingDialogMsg) -> Element<'a, Message> {
    let items = StyleAct::ALL.iter().map(|a| {
        let on = enabled.contains(a);
        let mark = if *a == last { "✓ " } else { "   " };
        // An item it cannot do yet is greyed out.
        let label = small(format!("{mark}{}", t!(a.label())));
        button(if on { label } else { label.style(muted_style) })
            .on_press_maybe(on.then(|| msg(act(*a))))
            .style(button_style(false))
            .width(Fill)
            .padding([4, 10])
            .into()
    });
    container(column(items).spacing(2)).padding(4).width(Fill).style(container::rounded_box).into()
}

/// The first line of `text`, or "empty".
fn first_line(text: &str) -> String {
    match text.lines().next().map(str::trim).filter(|l| !l.is_empty()) {
        Some(l) if text.trim().lines().count() > 1 => format!("{l} …"),
        Some(l) => l.to_string(),
        None => t!("empty").into_owned(),
    }
}

fn gstyle(m: StyleMsg) -> GradingDialogMsg {
    GradingDialogMsg::GradingStyle(m)
}

/// A grading style's window: its pages as tabs, each page as cards.
fn view_style(w: &GradingStyleWindow, h: Length) -> Element<'_, Message> {
    let tabs = crate::ui::kit::tabs(
        ["Information", "Center Marker", "Slope Patterns", "Display", "Summary"].iter().enumerate().map(|(k, l)| (t!(*l).into_owned(), msg(gstyle(StyleMsg::Tab(k))))).collect(),
        w.tab,
    );
    let sizes: Vec<String> = MARKER_SIZES.iter().map(|s| t!(*s).into_owned()).collect();
    let page: Element<'_, Message> = match w.tab {
        1 => card(
            t!("Marker size").into_owned(),
            column![
                row![
                    stacked(t!("Size type").into_owned(), pick_list(Some(sizes[w.size_type.min(2)].clone()), sizes.clone(), |s: &String| s.clone()).on_select(|s| msg(gstyle(StyleMsg::SizeType(s)))).text_size(11).padding([4, 8]).width(Fill)),
                    stacked(t!("Size").into_owned(), text_input("", &w.sizes[w.size_type.min(2)]).size(11).padding([4, 8]).width(Fill).style(field_style).on_input(|s| msg(gstyle(StyleMsg::Size(s))))),
                ]
                .spacing(10),
                small(t!("The marker shows at the grading's centre.").into_owned()).style(muted_style),
            ]
            .spacing(8),
        ),
        2 => {
            let on = w.slope_pattern;
            let range = on && w.slope_range;
            let slope = |v: &str, f: fn(String) -> StyleMsg| -> Element<'_, Message> {
                let input = text_input("", v).size(11).padding([4, 8]).width(Fill).style(field_style);
                if range { input.on_input(move |s| msg(gstyle(f(s)))).into() } else { input.into() }
            };
            let pattern = pick_list(w.patterns.get(w.pattern).map(|p| p.0.clone()), w.patterns.iter().map(|p| p.0.clone()).collect::<Vec<_>>(), |s: &String| s.clone()).text_size(11).padding([4, 8]).width(Fill);
            let pattern: Element<'_, Message> = if on { pattern.on_select(|s| msg(gstyle(StyleMsg::Pattern(s)))).into() } else { pattern.into() };
            crate::ui::window::pdf_dialogs::card_row(
                vec![
                    (Some(t!("Slope pattern").into_owned()), column![crate::ui::kit::form::check(t!("Draw slope patterns").into_owned(), on, Some(msg(gstyle(StyleMsg::SlopePattern(!on))))), stacked(t!("Pattern style").into_owned(), pattern)].spacing(8).into()),
                    (
                        Some(t!("Slope range").into_owned()),
                        column![
                            crate::ui::kit::form::check(t!("Only between these slopes").into_owned(), w.slope_range, on.then(|| msg(gstyle(StyleMsg::SlopeRange(!w.slope_range))))),
                            row![stacked(t!("Minimum").into_owned(), slope(&w.slope_min, StyleMsg::Min)), stacked(t!("Maximum").into_owned(), slope(&w.slope_max, StyleMsg::Max))].spacing(8),
                        ]
                        .spacing(8)
                        .into(),
                    ),
                ],
                10.0,
            )
        }
        3 => {
            let views: Vec<String> = ["Plan", "Model"].iter().map(|v| t!(*v).into_owned()).collect();
            let fp = Length::FillPortion;
            let cols: [(&str, Length); 8] = [("Component", fp(3)), ("Visible", Length::Fixed(52.0)), ("Layer", fp(3)), ("Color", fp(3)), ("Linetype", fp(3)), ("LT Scale", fp(2)), ("Lineweight", fp(2)), ("Plot Style", fp(2))];
            // The colour a row draws in: its layer's by layer, black by
            // block, else the colour itself.
            let swatch = |r: &StyleRow| -> Element<'_, Message> {
                let k = STYLE_COLORS.iter().position(|n| t!(*n) == r.color.as_str() || *n == r.color).unwrap_or(0);
                let rgb = match k {
                    0 => w.layer_colors.iter().find(|l| l.0 == r.layer).map_or((255, 255, 255), |l| l.1),
                    1 => (0, 0, 0),
                    k => crate::ui::color_select::math::aci_rgb((k - 1) as u8).unwrap_or((255, 255, 255)),
                };
                container(Space::new())
                    .width(Length::Fixed(10.0))
                    .height(Length::Fixed(10.0))
                    .style(move |t: &Theme| container::Style {
                        background: Some(Background::Color(iced::Color::from_rgb8(rgb.0, rgb.1, rgb.2))),
                        border: Border { color: t.palette().background.strong.color, width: 1.0, radius: 2.0.into() },
                        ..container::Style::default()
                    })
                    .into()
            };
            let pick = |current: &str, options: Vec<String>, k: usize, f: StyleField| -> Element<'_, Message> {
                pick_list(Some(current.to_string()), options, |s: &String| s.clone()).on_select(move |s| msg(gstyle(StyleMsg::Field(k, f, s)))).text_size(10).padding([2, 4]).width(Fill).into()
            };
            let head = iced::widget::Row::with_children(cols.iter().map(|(l, wd)| container(small(t!(*l).into_owned()).style(muted_style)).width(*wd).into())).spacing(6);
            let mut table = column![head].spacing(4);
            for (k, r) in w.rows.get(w.view).map_or(&[][..], |r| r.as_slice()).iter().enumerate() {
                let cells: Vec<Element<'_, Message>> = vec![
                    crate::ui::kit::one_line(small(t!(r.component.as_str()).into_owned())).into(),
                    iced::widget::toggler(r.visible).on_toggle(move |b| msg(gstyle(StyleMsg::Visible(k, b)))).size(14.0).into(),
                    pick(&r.layer, w.layers.clone(), k, StyleField::Layer),
                    row![swatch(r), pick(&r.color, STYLE_COLORS.iter().map(|c| t!(*c).into_owned()).collect(), k, StyleField::Color)].spacing(4).align_y(iced::Center).into(),
                    pick(&r.linetype, w.linetypes.clone(), k, StyleField::Linetype),
                    text_input("", &r.scale).size(10).padding([2, 4]).width(Fill).style(field_style).on_input(move |s| msg(gstyle(StyleMsg::Field(k, StyleField::Scale, s)))).into(),
                    pick(&r.lineweight, STYLE_LINEWEIGHTS.iter().map(|c| t!(*c).into_owned()).collect(), k, StyleField::Lineweight),
                    // Measured: shown, not editable.
                    small(t!("ByLayer").into_owned()).style(muted_style).into(),
                ];
                table = table.push(iced::widget::Row::with_children(cells.into_iter().zip(cols.iter()).map(|(c, (_, wd))| container(c).width(*wd).into())).spacing(6).align_y(iced::Center));
            }
            column![
                labelled(t!("View direction").into_owned(), pick_list(views.get(w.view).cloned(), views.clone(), |s: &String| s.clone()).on_select(|s| msg(gstyle(StyleMsg::View(s)))).text_size(11).padding([4, 8]).width(Length::Fixed(180.0))),
                card(t!("Components").into_owned(), table),
            ]
            .spacing(10)
            .into()
        }
        4 => {
            // Measured: the name, description, creator and marker rows are
            // edited here too; the dates and the last modifier are not.
            let edit = |l: &'static str, v: &str, f: Box<dyn Fn(String) -> StyleMsg>| -> Element<'_, Message> {
                labelled(t!(l).into_owned(), text_input("", v).size(11).padding([3, 8]).width(Fill).style(field_style).on_input(move |s| msg(gstyle(f(s)))))
            };
            let description = w.description.text();
            column![
                card(
                    t!("Information").into_owned(),
                    column![
                        edit("Name", &w.name, Box::new(StyleMsg::Name)),
                        edit("Description", &description, Box::new(StyleMsg::DescriptionText)),
                        edit("Created by", &w.created_by, Box::new(StyleMsg::CreatedBy)),
                        value_row(t!("Date created").into_owned(), w.created.clone()),
                        value_row(t!("Last modified by").into_owned(), w.modified_by.clone()),
                        value_row(t!("Date modified").into_owned(), w.modified.clone()),
                    ]
                    .spacing(5),
                ),
                card(
                    t!("Marker").into_owned(),
                    column![
                        labelled(t!("Size type").into_owned(), pick_list(Some(sizes[w.size_type.min(2)].clone()), sizes.clone(), |s: &String| s.clone()).on_select(|s| msg(gstyle(StyleMsg::SizeType(s)))).text_size(11).padding([3, 8]).width(Fill)),
                        edit("Percentage of Screen", &w.sizes[0], Box::new(|s| StyleMsg::SizeAt(0, s))),
                        edit("Plotted Size", &w.sizes[1], Box::new(|s| StyleMsg::SizeAt(1, s))),
                        edit("Fixed Size", &w.sizes[2], Box::new(|s| StyleMsg::SizeAt(2, s))),
                    ]
                    .spacing(5),
                ),
                // Measured: the group shows no rows.
                card(t!("Slope Pattern Style").into_owned(), Space::new().height(Length::Fixed(0.0))),
            ]
            .spacing(10)
            .into()
        }
        _ => column![
            card(
                t!("Information").into_owned(),
                column![
                    stacked(t!("Name").into_owned(), field(&w.name, Some((|s| gstyle(StyleMsg::Name(s))) as fn(String) -> GradingDialogMsg))),
                    stacked(t!("Description").into_owned(), iced::widget::text_editor(&w.description.0).size(11).padding([4, 8]).height(Length::Fixed(90.0)).on_action(|a| msg(gstyle(StyleMsg::Description(a))))),
                ]
                .spacing(8),
            ),
            card(
                t!("Record history").into_owned(),
                column![
                    value_row(t!("Created by").into_owned(), format!("{} · {}", w.created_by, w.created)),
                    value_row(t!("Last modified by").into_owned(), format!("{} · {}", w.modified_by, w.modified)),
                ]
                .spacing(5),
            ),
        ]
        .spacing(10)
        .into(),
    };
    let mut body = column![heading(GRADING_ICON, w.name.clone(), t!("How gradings of this style draw.").into_owned()), tabs, page].spacing(10);
    if let Some(band) = error_band(&w.error) {
        body = body.push(band);
    }
    let footer = row![
        button(text("?").size(12)).on_press(msg(GradingDialogMsg::Help("grading_style"))).style(button_style(false)).padding([5, 11]),
        Space::new().width(Fill),
        dialog_button(t!("Apply"), msg(gstyle(StyleMsg::Apply)), false),
        dialog_button(t!("Cancel"), Message::CloseModal, false),
        crate::ui::style::form::dialog_button_styled_opt(
            t!("OK"),
            Some(crate::ui::style::form::on_enter(msg(GradingDialogMsg::Ok))),
            button::primary
        ),
    ]
    .spacing(6)
    .align_y(iced::Center);
    column![scrollable(body).height(h), footer].spacing(10).into()
}

/// Style Detail: the list's styles, the one shown's Information or its
/// preview.
fn view_style_detail(w: &GradingStyleDetailWindow, h: Length) -> Element<'_, Message> {
    let tabs = crate::ui::kit::tabs(vec![(t!("Information").into_owned(), msg(gstyle(StyleMsg::DetailTab(0)))), (t!("Preview").into_owned(), msg(gstyle(StyleMsg::DetailTab(1))))], w.tab);
    let page: Element<'_, Message> = match w.tab {
        1 => container(iced::widget::canvas(GradingLook(w.looks.get(w.current).cloned().unwrap_or_default())).width(Fill).height(Length::Fixed(200.0)))
            .padding(6)
            .width(Fill)
            .style(crate::ui::window::pdf_dialogs::well_style)
            .into(),
        _ => {
            let info = w.infos.get(w.current).cloned().unwrap_or_default();
            card(
                t!("Information").into_owned(),
                column![
                    stacked(t!("Description").into_owned(), read_only(info[0].clone())),
                    value_row(t!("Created by").into_owned(), format!("{} · {}", info[1], info[2])),
                    value_row(t!("Last modified by").into_owned(), format!("{} · {}", info[3], info[4])),
                ]
                .spacing(8),
            )
        }
    };
    let body = column![
        heading(GRADING_ICON, t!("Style Detail").into_owned(), t!("The list's styles, one at a time.").into_owned()),
        row![
            stacked(t!("Style").into_owned(), choice(w.names.get(w.current).cloned().unwrap_or_default(), w.names.clone(), Some((|s| gstyle(StyleMsg::Detail(s))) as fn(String) -> GradingDialogMsg))),
            stacked(t!("Preview").into_owned(), read_only(t!("Grading Style").into_owned())),
        ]
        .spacing(10),
        tabs,
        // Both pages take the preview's height, so the window keeps its
        // size from one to the other.
        container(page).height(Length::Fixed(214.0)),
    ]
    .spacing(10);
    let footer = row![
        button(text("?").size(12)).on_press(msg(GradingDialogMsg::Help("style_detail"))).style(button_style(false)).padding([5, 11]),
        Space::new().width(Fill),
        dialog_button(t!("Cancel"), Message::CloseModal, false),
        crate::ui::style::form::dialog_button_styled_opt(
            t!("OK"),
            Some(crate::ui::style::form::on_enter(msg(GradingDialogMsg::Ok))),
            button::primary
        ),
    ]
    .spacing(6)
    .align_y(iced::Center);
    column![scrollable(body).height(h), footer].spacing(10).into()
}

/// A grading drawn in a style's plan colours: a footprint, its daylight
/// line around it, projection lines at the corners, the centre marker.
struct GradingLook(Vec<(bool, Option<(u8, u8, u8)>)>);

impl iced::widget::canvas::Program<Message> for GradingLook {
    type State = ();

    fn draw(&self, _: &(), renderer: &iced::Renderer, theme: &Theme, bounds: iced::Rectangle, _: iced::mouse::Cursor) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, Path, Stroke};
        use iced::Point;
        let mut frame = Frame::new(renderer, bounds.size());
        let ink = theme.palette().background.base.text;
        let part = |k: usize| self.0.get(k).filter(|c| c.0).map(|c| c.1.map_or(ink, |(r, g, b)| iced::Color::from_rgb8(r, g, b)));
        let (cx, cy) = (bounds.width / 2.0, bounds.height / 2.0);
        let s = (bounds.width.min(bounds.height) * 0.42).max(10.0);
        let square = |half: f32| Path::rectangle(Point::new(cx - half, cy - half), iced::Size::new(2.0 * half, 2.0 * half));
        let (inner, outer) = (s * 0.45, s);
        if let Some(c) = part(4) {
            frame.fill(&Path::new(|b| {
                b.rectangle(Point::new(cx - outer, cy - outer), iced::Size::new(2.0 * outer, 2.0 * outer));
            }), c.scale_alpha(0.12));
        }
        frame.stroke(&square(inner), Stroke::default().with_color(ink.scale_alpha(0.7)).with_width(1.2));
        if let Some(c) = part(1) {
            frame.stroke(&square(outer), Stroke::default().with_color(c).with_width(1.6));
        }
        if let Some(c) = part(2) {
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                frame.stroke(&Path::line(Point::new(cx + dx * inner, cy + dy * inner), Point::new(cx + dx * outer, cy + dy * outer)), Stroke::default().with_color(c).with_width(1.0));
            }
        }
        if let Some(c) = part(5) {
            // Slope ticks along each side, long and short in turn.
            for k in 1..8 {
                let t = -inner + 2.0 * inner * k as f32 / 8.0;
                let reach = if k % 2 == 0 { outer } else { (inner + outer) / 2.0 };
                for (a, b) in [((t, -inner), (t, -reach)), ((t, inner), (t, reach)), ((-inner, t), (-reach, t)), ((inner, t), (reach, t))] {
                    frame.stroke(&Path::line(Point::new(cx + a.0, cy + a.1), Point::new(cx + b.0, cy + b.1)), Stroke::default().with_color(c.scale_alpha(0.8)).with_width(0.8));
                }
            }
        }
        if let Some(c) = part(0) {
            frame.stroke(&Path::circle(Point::new(cx, cy), 4.0), Stroke::default().with_color(c).with_width(1.4));
        }
        vec![frame.into_geometry()]
    }
}

fn view_select_group(w: &SelectGroupWindow, h: Length) -> Element<'_, Message> {
    let site = w.sites.get(w.site);
    let group = site.and_then(|s| s.1.get(w.group));
    let sites: Vec<String> = w.sites.iter().map(|s| s.0.clone()).collect();
    let groups: Vec<String> = site.map(|s| s.1.iter().map(|g| g.0.clone()).collect()).unwrap_or_default();
    let body = column![
        heading(GROUP_ICON, t!("Select Grading Group").into_owned(), t!("New gradings join the group picked.").into_owned()),
        card(
            t!("Grading group").into_owned(),
            column![
                labelled(
                    t!("Site name").into_owned(),
                    row![choice(site.map(|s| s.0.clone()).unwrap_or_default(), sites, Some(GradingDialogMsg::Site)), icon_button(PICK_ICON, Some(GradingDialogMsg::PickSite))]
                        .spacing(6)
                        .align_y(iced::Center),
                ),
                labelled(
                    t!("Group name").into_owned(),
                    row![
                        choice(group.map(|g| g.0.clone()).unwrap_or_default(), groups, Some(GradingDialogMsg::Group)),
                        icon_button(PICK_ICON, Some(GradingDialogMsg::PickGroup)),
                        crate::ui::kit::tooltip(icon_button(NEW_ICON, Some(GradingDialogMsg::CreateGroup)), t!("Create a grading group").into_owned(), crate::ui::kit::TipPosition::Bottom),
                    ]
                    .spacing(6)
                    .align_y(iced::Center),
                ),
            ]
            .spacing(6),
        ),
        card(t!("Description").into_owned(), read_only(group.map(|g| g.2.clone()).unwrap_or_default())),
    ]
    .spacing(10);
    column![body, Space::new().height(h), footer("select_group", group.map(|_| msg(GradingDialogMsg::Ok)))].spacing(10).into()
}

fn view_select_surface(w: &SelectSurfaceWindow, h: Length) -> Element<'_, Message> {
    let picked = w.surfaces.get(w.surface);
    let body = column![
        heading(SURFACE_ICON, t!("Select Surface").into_owned(), t!("Gradings to a surface run to this one.").into_owned()),
        card(
            t!("Surface").into_owned(),
            row![choice(picked.map(|s| s.0.clone()).unwrap_or_default(), w.surfaces.iter().map(|s| s.0.clone()).collect(), Some(GradingDialogMsg::Surface)), icon_button(PICK_ICON, Some(GradingDialogMsg::PickSurface))]
                .spacing(6)
                .align_y(iced::Center),
        ),
        card(t!("Description").into_owned(), read_only(picked.map(|s| s.2.clone()).unwrap_or_default())),
    ]
    .spacing(10);
    column![body, Space::new().height(h), footer("surface", picked.map(|_| msg(GradingDialogMsg::Ok)))].spacing(10).into()
}

fn view_layer(w: &LayerWindow, h: Length) -> Element<'_, Message> {
    let body = column![
        heading(LAYER_ICON, t!("Grading layer").into_owned(), t!("New gradings and infills are drawn on this layer.").into_owned()),
        card(t!("Grading layer").into_owned(), row![field(&w.layer, Some(GradingDialogMsg::Layer)), icon_button(LAYER_ICON, Some(GradingDialogMsg::OpenLayer))].spacing(6).align_y(iced::Center)),
    ]
    .spacing(10);
    column![body, Space::new().height(h), footer("layer", Some(msg(GradingDialogMsg::Ok)))].spacing(10).into()
}

fn view_flatten<'a>(grade: bool, h: Length) -> Element<'a, Message> {
    let body = column![
        heading(FLATTEN_ICON, t!("Flatten").into_owned(), t!("The rows picked, or the whole line when none is, are flattened.").into_owned()),
        card(
            t!("Flatten").into_owned(),
            column![
                crate::ui::kit::form::check(t!("Constant Elevation").into_owned(), !grade, Some(msg(GradingDialogMsg::FlattenGrade(false)))),
                crate::ui::kit::form::check(t!("Constant Grade").into_owned(), grade, Some(msg(GradingDialogMsg::FlattenGrade(true)))),
            ]
            .spacing(6),
        ),
    ]
    .spacing(10);
    column![body, Space::new().height(h), footer("flatten", Some(msg(GradingDialogMsg::Ok)))].spacing(10).into()
}

fn view_insert_point(w: &InsertPointWindow, h: Length) -> Element<'_, Message> {
    let mut body = column![
        heading(NEW_ICON, t!("Insert PVI").into_owned(), t!("An elevation point is inserted at the station.").into_owned()),
        card(
            t!("Elevation point").into_owned(),
            column![labelled(t!("Station").into_owned(), field(&w.station, Some(GradingDialogMsg::InsertStation))), labelled(t!("Elevation").into_owned(), field(&w.elevation, Some(GradingDialogMsg::InsertElevation)))].spacing(6),
        ),
    ]
    .spacing(10);
    if let Some(band) = error_band(&w.error) {
        body = body.push(band);
    }
    column![body, Space::new().height(h), footer("insert_point", Some(msg(GradingDialogMsg::Ok)))].spacing(10).into()
}

fn view_from_surface(w: &FromSurfaceWindow, h: Length) -> Element<'_, Message> {
    let surface = w.surfaces.get(w.surface).map(|s| s.0.clone()).unwrap_or_default();
    let mut body = column![
        heading(SURFACE_ICON, t!("Set Elevations from Surface").into_owned(), t!("The rows picked, or the whole line when none is, take the surface's elevations.").into_owned()),
        card(t!("Surface").into_owned(), row![choice(surface, w.surfaces.iter().map(|s| s.0.clone()).collect(), Some(GradingDialogMsg::Surface)), icon_button(PICK_ICON, Some(GradingDialogMsg::PickSurface))].spacing(6).align_y(iced::Center)),
        card(
            t!("Options").into_owned(),
            column![
                crate::ui::kit::form::check(t!("Insert intermediate grade break points").into_owned(), w.breaks, Some(msg(GradingDialogMsg::SurfaceBreaks(!w.breaks)))),
                row![
                    crate::ui::kit::form::check(t!("Relative elevation to surface").into_owned(), w.relative, Some(msg(GradingDialogMsg::SurfaceRelative(!w.relative)))),
                    field(&w.height, w.relative.then_some(GradingDialogMsg::SurfaceHeight as fn(String) -> GradingDialogMsg)),
                ]
                .spacing(8)
                .align_y(iced::Center),
            ]
            .spacing(6),
        ),
    ]
    .spacing(10);
    if let Some(band) = error_band(&w.error) {
        body = body.push(band);
    }
    column![body, Space::new().height(h), footer("from_surface", (!w.surfaces.is_empty()).then(|| msg(GradingDialogMsg::Ok)))].spacing(10).into()
}

fn view_set(w: &CriteriaSetWindow, h: Length) -> Element<'_, Message> {
    let body = column![
        heading(SET_ICON, t!("Select a Criteria Set").into_owned(), t!("The pallet's criteria list shows the set's criteria.").into_owned()),
        card(t!("Criteria set").into_owned(), choice(w.sets.get(w.set).cloned().unwrap_or_default(), w.sets.clone(), Some(GradingDialogMsg::Set))),
    ]
    .spacing(10);
    column![body, Space::new().height(h), footer("set", Some(msg(GradingDialogMsg::Ok)))].spacing(10).into()
}

fn view_infill_style(w: &InfillStyleWindow, h: Length) -> Element<'_, Message> {
    let body = column![
        heading(INFILL_ICON, t!("Grading Style").into_owned(), t!("Infills in this drawing take the style picked.").into_owned()),
        card(
            t!("Style").into_owned(),
            row![
                choice(w.styles.get(w.style).cloned().unwrap_or_default(), w.styles.clone(), Some(GradingDialogMsg::InfillStyle)),
                style_split(w.last, &StyleAct::ALL, |a| GradingDialogMsg::StyleAct(false, a), Some(GradingDialogMsg::StyleMenu((!w.menu).then_some(false))), w.menu),
            ]
            .spacing(6)
            .align_y(iced::Center),
        ),
    ]
    .spacing(10);
    let body = if w.menu { body.push(style_menu(&StyleAct::ALL, w.last, |a| GradingDialogMsg::StyleAct(false, a))) } else { body };
    column![body, Space::new().height(h), footer("infill_style", (!w.styles.is_empty()).then(|| msg(GradingDialogMsg::Ok)))].spacing(10).into()
}

fn view_end_criteria(w: &EndCriteriaWindow, h: Length) -> Element<'_, Message> {
    let sets: Vec<String> = w.sets.iter().map(|s| s.0.clone()).collect();
    let names = w.sets.get(w.set).map(|s| s.1.clone()).unwrap_or_default();
    let body = column![
        heading(SET_ICON, t!("Select a Grading Criteria").into_owned(), t!("The transition's end takes this criteria's values.").into_owned()),
        card(t!("Criteria set").into_owned(), choice(sets.get(w.set).cloned().unwrap_or_default(), sets, Some(GradingDialogMsg::Set))),
        card(t!("Criteria").into_owned(), choice(names.get(w.criteria).cloned().unwrap_or_default(), names, Some(GradingDialogMsg::EndCriteria))),
    ]
    .spacing(10);
    column![body, Space::new().height(h), footer("end_criteria", Some(msg(GradingDialogMsg::Ok)))].spacing(10).into()
}

fn view_balance(w: &AutoBalanceWindow, h: Length) -> Element<'_, Message> {
    let mut body = column![
        heading(BALANCE_ICON, t!("Auto-Balance Volumes").into_owned(), t!("The group is raised or lowered until fill less cut is the volume required.").into_owned()),
        card(t!("Required volume").into_owned(), field(&w.required, Some(GradingDialogMsg::Required))),
    ]
    .spacing(10);
    if let Some(band) = error_band(&w.error) {
        body = body.push(band);
    }
    column![body, Space::new().height(h), footer("balance", Some(msg(GradingDialogMsg::Ok)))].spacing(10).into()
}

/// One row of a criteria grid.
enum GridRow {
    Group(&'static str),
    Item { label: &'static str, key: Option<ParamKey>, value: String, choices: Vec<&'static str>, locked: Option<bool> },
}

/// The criteria's rows, grouped (the target and projection rows have no
/// lock).
fn grid_rows(c: &Criteria, precision: usize, unit: &str) -> Vec<GridRow> {
    let length = |v: f64| format!("{v:.precision$}{unit}");
    let item = |label, key, value, choices: Vec<&'static str>, locked| GridRow::Item { label, key, value, choices, locked };
    let formats = vec!["Grade", "Slope"];
    let slope_rows = |out: &mut Vec<GridRow>, group, which: Which, s: Slope| {
        out.push(GridRow::Group(group));
        out.push(item("Format", Some(ParamKey::Format(which)), s.format().to_string(), formats.clone(), Some(s.format_locked)));
        out.push(item(if s.grade { "Grade" } else { "Slope" }, Some(ParamKey::Slope(which)), s.text(), Vec::new(), Some(s.value_locked)));
    };
    let mut out = vec![GridRow::Group("Grading Method"), item("Target", None, c.target.label().to_string(), Vec::new(), None)];
    match c.target {
        CriteriaTarget::Distance => out.push(item("Distance", Some(ParamKey::Value), length(c.value), Vec::new(), Some(c.value_locked))),
        CriteriaTarget::Elevation => out.push(item("Elevation", Some(ParamKey::Value), length(c.value), Vec::new(), Some(c.value_locked))),
        CriteriaTarget::RelativeElevation => out.push(item("Relative Elevation", Some(ParamKey::Value), length(c.value), Vec::new(), Some(c.value_locked))),
        CriteriaTarget::Surface => {}
    }
    out.push(item("Projection", None, if c.target.cut_fill() { "Cut/Fill Slope" } else { "Slope" }.to_string(), Vec::new(), None));
    if c.target == CriteriaTarget::Surface {
        out.push(item("Search Order", Some(ParamKey::Search), if c.cut_first { "Cut first" } else { "Fill first" }.to_string(), vec!["Cut first", "Fill first"], Some(c.search_locked)));
    }
    match c.target.cut_fill() {
        true => {
            slope_rows(&mut out, "Cut Slope Projection (up)", Which::Cut, c.cut);
            slope_rows(&mut out, "Fill Slope Projection (down)", Which::Fill, c.fill);
        }
        false => slope_rows(&mut out, "Slope Projection", Which::One, c.slope),
    }
    out.push(GridRow::Group("Conflict Resolution"));
    out.push(item("Interior Corner Overlap", Some(ParamKey::Overlap), OVERLAPS.get(c.overlap).copied().unwrap_or(OVERLAPS[0]).to_string(), OVERLAPS.to_vec(), Some(c.overlap_locked)));
    out
}

/// Sets the value of `key` from `text` (typed, or a choice's label as
/// shown or in English); `false` while the text does not read.
pub fn set_param(c: &mut Criteria, key: ParamKey, text: &str) -> bool {
    let is = |label: &str| text == label || text == t!(label).as_ref();
    match key {
        ParamKey::Value => match crate::entities::common::parse_typed_length(text).filter(|v| v.is_finite() && (c.target != CriteriaTarget::Distance || *v > 0.0)) {
            Some(v) => {
                c.value = v;
                true
            }
            None => false,
        },
        ParamKey::Format(which) => {
            let s = match which {
                Which::One => &mut c.slope,
                Which::Cut => &mut c.cut,
                Which::Fill => &mut c.fill,
            };
            match (is("Grade"), is("Slope")) {
                (true, _) => s.grade = true,
                (_, true) => s.grade = false,
                _ => return false,
            }
            true
        }
        ParamKey::Slope(which) => {
            let s = match which {
                Which::One => &mut c.slope,
                Which::Cut => &mut c.cut,
                Which::Fill => &mut c.fill,
            };
            match Slope::read(text, s.grade, false) {
                Some(r) => {
                    s.ratio = r;
                    true
                }
                None => false,
            }
        }
        ParamKey::Search => match (is("Cut first"), is("Fill first")) {
            (true, _) => {
                c.cut_first = true;
                true
            }
            (_, true) => {
                c.cut_first = false;
                true
            }
            _ => false,
        },
        ParamKey::Overlap => match OVERLAPS.iter().position(|o| is(o)) {
            Some(k) => {
                c.overlap = k;
                true
            }
            None => false,
        },
    }
}

/// Locks or frees the value of `key`.
pub fn set_lock(c: &mut Criteria, key: ParamKey, on: bool) {
    match key {
        ParamKey::Value => c.value_locked = on,
        ParamKey::Format(Which::One) => c.slope.format_locked = on,
        ParamKey::Format(Which::Cut) => c.cut.format_locked = on,
        ParamKey::Format(Which::Fill) => c.fill.format_locked = on,
        ParamKey::Slope(Which::One) => c.slope.value_locked = on,
        ParamKey::Slope(Which::Cut) => c.cut.value_locked = on,
        ParamKey::Slope(Which::Fill) => c.fill.value_locked = on,
        ParamKey::Search => c.search_locked = on,
        ParamKey::Overlap => c.overlap_locked = on,
    }
}

/// The Parameter | Value | Lock grid; `value` and `lock` make the edit
/// messages (the pallet's or the criteria window's).
fn criteria_grid<'a>(
    c: &Criteria,
    edits: &[(ParamKey, String)],
    precision: usize,
    unit: &str,
    value: fn(ParamKey, String) -> GradingDialogMsg,
    lock: Option<fn(ParamKey, bool) -> GradingDialogMsg>,
    mut after_target: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let bold = iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT };
    let mut grid = column![row![
        small(t!("Parameter").into_owned()).style(muted_style).width(Fill),
        small(t!("Value").into_owned()).style(muted_style).width(Length::Fixed(170.0)),
        small(t!("Lock").into_owned()).style(muted_style).width(Length::Fixed(36.0)),
    ]
    .spacing(8)]
    .spacing(3);
    for r in grid_rows(c, precision, unit) {
        match r {
            GridRow::Group(g) => grid = grid.push(text(t!(g).into_owned()).size(11).font(bold)),
            GridRow::Item { label, key, value: shown, choices, locked } => {
                let cell: Element<'a, Message> = match key {
                    None => small(t!(shown.as_str()).into_owned()).width(Length::Fixed(170.0)).into(),
                    Some(k) if !choices.is_empty() => pick_list(Some(t!(shown.as_str()).into_owned()), choices.iter().map(|o| t!(*o).into_owned()).collect::<Vec<_>>(), |s: &String| s.clone())
                        .on_select(move |s| msg(value(k, s)))
                        .text_size(11)
                        .padding([2, 6])
                        .width(Length::Fixed(170.0))
                        .into(),
                    Some(k) => {
                        let typed = edits.iter().find(|(e, _)| *e == k).map_or(shown, |(_, t)| t.clone());
                        text_input("", &typed).on_input(move |s| msg(value(k, s))).size(11).padding([2, 6]).width(Length::Fixed(170.0)).style(field_style).into()
                    }
                };
                let lock_cell: Element<'a, Message> = match (key, locked, lock) {
                    (Some(k), Some(on), Some(lock)) => container(lock_button(on, Some(lock(k, !on)))).width(Length::Fixed(36.0)).center_x(Length::Fixed(36.0)).into(),
                    // A grading's values: the criteria's locks shown only.
                    (Some(_), Some(on), None) => container(lock_button(on, None)).width(Length::Fixed(36.0)).center_x(Length::Fixed(36.0)).into(),
                    _ => Space::new().width(Length::Fixed(36.0)).into(),
                };
                grid = grid.push(
                    row![small(t!(label).into_owned()).width(Fill), cell, lock_cell]
                        .spacing(8)
                        .align_y(iced::Center)
                        .padding(iced::Padding { left: 12.0, ..iced::Padding::ZERO }),
                );
                if label == "Target" {
                    if let Some(row) = after_target.take() {
                        grid = grid.push(row);
                    }
                }
            }
        }
    }
    grid.into()
}

fn view_criteria(w: &CriteriaWindow, h: Length) -> Element<'_, Message> {
    let c = &w.criteria;
    let session = c.record.is_none();
    let info = column![
        labelled(t!("Name").into_owned(), field(&c.name, session.then_some(GradingDialogMsg::CriteriaName as fn(String) -> GradingDialogMsg))),
        labelled(t!("Description").into_owned(), field(&c.description, Some(GradingDialogMsg::CriteriaDescription))),
        labelled(t!("Created by").into_owned(), read_only(c.created_by.clone())),
        labelled(t!("Date created").into_owned(), read_only(c.created.clone())),
        labelled(t!("Last modified by").into_owned(), read_only(c.modified_by.clone())),
        labelled(t!("Date modified").into_owned(), read_only(c.modified.clone())),
    ]
    .spacing(6);
    let mut body = column![
        heading(GRADING_ICON, crate::tf!("Grading Criteria - {}", c.name).into_owned(), t!("What the grading projects to and how; a locked value is not asked while grading.").into_owned()),
        card(t!("Information").into_owned(), info),
        card(t!("Criteria").into_owned(), criteria_grid(c, &w.edits, w.precision, w.unit, GradingDialogMsg::CriteriaParam, Some(GradingDialogMsg::CriteriaLock), None)),
    ]
    .spacing(10);
    if let Some(band) = error_band(&w.error) {
        body = body.push(band);
    }
    column![scrollable(body).height(h), footer("criteria", Some(msg(GradingDialogMsg::Ok)))].spacing(10).into()
}

/// One toolbar button: its icon, tooltip and message.
fn tool_button<'a>(icon: &'static [u8], tip: String, m: Option<GradingDialogMsg>, on: bool) -> Element<'a, Message> {
    tooltip(
        button(crate::ui::icons::themed(icon, 16.0)).on_press_maybe(m.map(msg)).style(button_style(on)).padding([4, 6]),
        container(small(tip)).padding(4).style(container::rounded_box),
        tooltip::Position::Bottom,
    )
    .into()
}

/// A split button: the face runs its current item, the arrow opens the list.
fn split<'a>(open: Option<GradingMenu>, menu: GradingMenu, current: usize, icon: &'static [u8]) -> Element<'a, Message> {
    let (id, tip) = menu_items(menu)[current.min(menu_items(menu).len() - 1)];
    row![
        tool_button(icon, t!(tip).into_owned(), Some(GradingDialogMsg::Button(id)), false),
        button(caret()).on_press(msg(GradingDialogMsg::Menu(menu))).style(button_style(open == Some(menu))).padding([4, 3]),
    ]
    .spacing(0)
    .into()
}

fn bar<'a>() -> Element<'a, Message> {
    container(Space::new().width(1).height(20))
        .style(|th: &Theme| container::Style {
            background: Some(Background::Color(th.palette().background.strong.color)),
            ..Default::default()
        })
        .into()
}

/// The open list under the toolbar.
fn menu_list<'a>(menu: GradingMenu, picked: Option<usize>) -> Element<'a, Message> {
    let items: Vec<Element<'a, Message>> = menu_items(menu)
        .iter()
        .enumerate()
        .map(|(k, (_, label))| {
            let mark = if Some(k) == picked { "✓ " } else { "   " };
            button(small(format!("{mark}{}", t!(*label)))).on_press(msg(GradingDialogMsg::MenuPick(menu, k))).style(button_style(false)).width(Fill).padding([3, 8]).into()
        })
        .collect();
    container(iced::widget::Column::with_children(items).spacing(1)).padding(3).width(Length::Fixed(260.0)).style(crate::ui::window::pdf_dialogs::well_style).into()
}

/// A chip of the pallet's top line: its icon, a muted label, the value
/// and a menu mark; it opens what the button `id` opens.
fn chip<'a>(icon: &'static [u8], label: String, value: String, id: &'static str) -> Element<'a, Message> {
    let bold = iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT };
    tooltip(
        button(row![crate::ui::icons::themed(icon, 14.0), small(label).style(muted_style), text(value).size(11).font(bold), caret()].spacing(6).align_y(iced::Center))
            .on_press(msg(GradingDialogMsg::Button(id)))
            .style(button_style(false))
            .padding([5, 10]),
        container(small(button_label(id))).padding(4).style(container::rounded_box),
        tooltip::Position::Bottom,
    )
    .into()
}

/// The pallet's main split button: the face names and runs its current
/// item (accented), the arrow opens the list.
fn main_split<'a>(menu: GradingMenu, current: usize, icon: &'static [u8]) -> Element<'a, Message> {
    let bold = iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT };
    let (id, label) = menu_items(menu)[current.min(menu_items(menu).len() - 1)];
    row![
        button(row![crate::ui::icons::themed(icon, 16.0), text(t!(label).into_owned()).size(12).font(bold)].spacing(6).align_y(iced::Center))
            .on_press(msg(GradingDialogMsg::Button(id)))
            .style(button_style(true))
            .padding([4, 10]),
        button(caret()).on_press(msg(GradingDialogMsg::Menu(menu))).style(button_style(true)).padding([4, 5]),
    ]
    .spacing(1)
    .into()
}

/// One of the expanded pallet's cards: a heading (and a coloured top edge
/// for cut and fill) over its rows.
fn tool_card<'a>(title: String, edge: Option<iced::Color>, portion: u16, rows: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let bold = iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT };
    let body = container(column![text(title.to_uppercase()).size(11).font(bold).style(|th: &Theme| iced::widget::text::Style { color: Some(th.palette().primary.base.color) })].extend(rows).spacing(6))
        .padding(8)
        .width(Fill)
        .style(crate::ui::window::pdf_dialogs::well_style);
    match edge {
        Some(color) => column![container(Space::new().height(2)).width(Fill).style(move |_: &Theme| container::Style { background: Some(Background::Color(color)), ..Default::default() }), body].width(Length::FillPortion(portion)).into(),
        None => container(body).width(Length::FillPortion(portion)).into(),
    }
}

/// A card row: its label, its value (a field, a list or text) and a lock
/// button when the value can be locked (accented while locked).
fn tool_row<'a>(label: &'static str, label_w: f32, key: Option<ParamKey>, shown: String, choices: &[&'static str], locked: Option<bool>, edits: &[(ParamKey, String)]) -> Element<'a, Message> {
    let value: Element<'a, Message> = match key {
        None => small(t!(shown.as_str()).into_owned()).width(Fill).into(),
        Some(k) if !choices.is_empty() => pick_list(Some(t!(shown.as_str()).into_owned()), choices.iter().map(|o| t!(*o).into_owned()).collect::<Vec<_>>(), |s: &String| s.clone())
            .on_select(move |s| msg(GradingDialogMsg::Param(k, s)))
            .text_size(11)
            .padding([3, 6])
            .width(Fill)
            .into(),
        Some(k) => {
            let typed = edits.iter().find(|(e, _)| *e == k).map_or(shown, |(_, t)| t.clone());
            text_input("", &typed).on_input(move |s| msg(GradingDialogMsg::Param(k, s))).size(11).padding([3, 6]).width(Fill).style(field_style).into()
        }
    };
    let lock: Element<'a, Message> = match (key, locked) {
        (Some(k), Some(on)) => lock_button(on, Some(GradingDialogMsg::Lock(k, !on))),
        _ => Space::new().width(Length::Fixed(26.0)).into(),
    };
    row![small(t!(label).into_owned()).style(muted_style).width(Length::Fixed(label_w)), value, lock].spacing(6).align_y(iced::Center).into()
}

/// A card's style row: the list and its split button (0: the style, 1:
/// cut, 2: fill).
fn tool_style_row<'a>(state: &GradingTools, names: &ToolNames, k: u8, current: String, label_w: f32) -> Element<'a, Message> {
    let open = state.style_menu == Some(k);
    let list = pick_list(Some(current), names.styles.clone(), |s: &String| s.clone()).on_select(move |s| msg(GradingDialogMsg::ToolStyle(k, s))).text_size(11).padding([3, 6]).width(Fill);
    let mut c = column![row![
        small(t!("Style").into_owned()).style(muted_style).width(Length::Fixed(label_w)),
        list,
        style_split(state.style_last[usize::from(k.min(2))], &StyleAct::ALL, move |a| GradingDialogMsg::ToolStyleAct(k, a), Some(GradingDialogMsg::ToolStyleMenu(if open { None } else { Some(k) })), open),
    ]
    .spacing(6)
    .align_y(iced::Center)]
    .spacing(4);
    if open {
        c = c.push(style_menu(&StyleAct::ALL, state.style_last[usize::from(k.min(2))], move |a| GradingDialogMsg::ToolStyleAct(k, a)));
    }
    c.into()
}

/// The pallet: a line of chips (group, surface, layer), the tools and,
/// expanded, the criteria's cards (method, then cut and fill, or the one
/// slope) with their styles.
pub fn view_tools<'a>(state: &'a GradingTools, doc: &GradingDoc, names: &ToolNames) -> Element<'a, Message> {
    let create_icon = if state.create == 3 { INFILL_ICON } else { GRADING_ICON };
    let edit_icon = match state.edit {
        1 => DELETE_ICON,
        2 => GROUP_ICON,
        _ => EDIT_ICON,
    };
    let more_icon = if state.more == 1 { DETACH_ICON } else { VOLUME_ICON };
    let criteria: Vec<String> = doc.sets.get(doc.set).map(|s| s.1.iter().map(|c| c.name.clone()).collect()).unwrap_or_default();
    let current = doc.current().map(|c| c.name.clone()).unwrap_or_default();
    let tip = |id: &str| button_label(id);
    let chips = row![
        chip(GROUP_ICON, t!("Group").into_owned(), names.group.clone(), "GROUP"),
        chip(SURFACE_ICON, t!("Surface").into_owned(), names.surface.clone(), "SURFACE"),
        chip(LAYER_ICON, t!("Layer").into_owned(), doc.layer.clone(), "LAYER"),
    ]
    .spacing(6)
    .wrap()
    .vertical_spacing(6);
    let expand = tool_button(
        if doc.expanded { COLLAPSE_ICON } else { EXPAND_ICON },
        if doc.expanded { t!("Collapse the toolbar").into_owned() } else { t!("Expand the toolbar").into_owned() },
        Some(GradingDialogMsg::Button("EXPAND")),
        doc.expanded,
    );
    let top = row![container(chips).width(Fill), expand].spacing(6).align_y(iced::alignment::Vertical::Top);
    // Groups that stay whole when the line wraps.
    let criteria_tools = row![
        tool_button(SET_ICON, tip("SET"), Some(GradingDialogMsg::Button("SET")), false),
        container(pick_list(Some(current), criteria, |s: &String| s.clone()).on_select(|s| msg(GradingDialogMsg::PickCriteria(s))).text_size(11).padding([4, 6]).width(Fill)).width(Length::Fixed(210.0)),
        split(state.menu, GradingMenu::Criteria, 2, EDIT_ICON),
    ]
    .spacing(3)
    .align_y(iced::Center);
    let grading_tools = row![
        main_split(GradingMenu::Create, state.create, create_icon),
        split(state.menu, GradingMenu::Edit, state.edit, edit_icon),
        split(state.menu, GradingMenu::More, state.more, more_icon),
    ]
    .spacing(3)
    .align_y(iced::Center);
    let windows = row![
        tool_button(EDITOR_ICON, tip("EDITOR"), Some(GradingDialogMsg::Button("EDITOR")), false),
        tool_button(ELEVATION_ICON, tip("ELEVEDITOR"), Some(GradingDialogMsg::Button("ELEVEDITOR")), false),
        tool_button(GROUP_PROPS_ICON, tip("GROUPPROPS"), Some(GradingDialogMsg::Button("GROUPPROPS")), false),
        tool_button(PROPS_ICON, tip("PROPS"), Some(GradingDialogMsg::Button("PROPS")), false),
    ]
    .spacing(3)
    .align_y(iced::Center);
    let tools = row![criteria_tools, bar(), grading_tools, bar(), windows].spacing(8).align_y(iced::Center).wrap().vertical_spacing(6);
    let mut col: iced::widget::Column<'a, Message> = column![top, tools].spacing(8);
    if let Some(menu) = state.menu {
        let picked = match menu {
            GradingMenu::Criteria => None,
            GradingMenu::Create => Some(state.create),
            GradingMenu::Edit => Some(state.edit),
            GradingMenu::More => Some(state.more),
        };
        col = col.push(menu_list(menu, picked));
    }
    if let Some(c) = doc.current().filter(|_| doc.expanded) {
        col = col.push(criteria_cards(state, doc, names, c));
    }
    container(col).padding(iced::Padding { top: 6.0, right: 8.0, bottom: 8.0, left: 6.0 }).width(Fill).into()
}

/// The expanded pallet's cards (every row of the criteria's grid).
fn criteria_cards<'a>(state: &GradingTools, doc: &GradingDoc, names: &ToolNames, c: &Criteria) -> Element<'a, Message> {
    let mut method = Vec::new();
    let mut slopes: Vec<(String, Option<iced::Color>, Vec<Element<'a, Message>>)> = Vec::new();
    let rows = grid_rows(c, doc.precision, doc.unit);
    let is_slope = |g: Option<&str>| matches!(g, Some("Cut Slope Projection (up)" | "Fill Slope Projection (down)" | "Slope Projection"));
    // A card's labels take its longest one's width (the slope cards share
    // one, so cut and fill line up).
    let (mut method_w, mut slope_w) = (0, t!("Style").chars().count());
    let mut heading: Option<&'static str> = None;
    for r in &rows {
        match r {
            GridRow::Group(g) => heading = Some(*g),
            GridRow::Item { label, .. } if is_slope(heading) => slope_w = slope_w.max(t!(*label).chars().count()),
            GridRow::Item { label, .. } => method_w = method_w.max(t!(*label).chars().count()),
        }
    }
    let px = |n: usize| n as f32 * 6.0 + 8.0;
    let (method_w, slope_w) = (px(method_w), px(slope_w));
    heading = None;
    for r in rows {
        match r {
            GridRow::Group(g) => heading = Some(g),
            GridRow::Item { label, key, value, choices, locked } => {
                let row = tool_row(label, if is_slope(heading) { slope_w } else { method_w }, key, value, &choices, locked, &doc.edits);
                match heading {
                    Some(g @ ("Cut Slope Projection (up)" | "Fill Slope Projection (down)" | "Slope Projection")) => {
                        if slopes.last().is_none_or(|s| s.0 != t!(g).as_ref()) {
                            let edge = match g {
                                "Cut Slope Projection (up)" => Some(iced::Color::from_rgb8(0xE0, 0x55, 0x55)),
                                "Fill Slope Projection (down)" => Some(iced::Color::from_rgb8(0x4C, 0xAF, 0x50)),
                                _ => None,
                            };
                            slopes.push((t!(g).into_owned(), edge, Vec::new()));
                        }
                        if let Some(s) = slopes.last_mut() {
                            s.2.push(row);
                        }
                    }
                    _ => method.push(row),
                }
            }
        }
    }
    // Each slope card ends with its style list.
    let style = |k: u8| match k {
        1 => names.cut_style.clone(),
        2 => names.fill_style.clone(),
        _ => names.style.clone(),
    };
    let ks: &[u8] = if slopes.len() == 2 { &[1, 2] } else { &[0] };
    // The method card's values are the longest (its lists' items).
    let mut cards = vec![tool_card(t!("Grading Method").into_owned(), None, 4, method)];
    for (s, k) in slopes.into_iter().zip(ks) {
        let (title, edge, mut rows) = s;
        rows.push(tool_style_row(state, names, *k, style(*k), slope_w));
        cards.push(tool_card(title, edge, 3, rows));
    }
    iced::widget::Row::with_children(cards).spacing(8).align_y(iced::alignment::Vertical::Top).into()
}

/// The Grading Creation Tools pallet with its title bar; its content is
/// measured so the pallet's height fits it.
pub fn view_tools_panel<'a>(state: &'a GradingTools, doc: &GradingDoc, names: &ToolNames, width: f32, chrome: crate::ui::dock::Chrome) -> Element<'a, Message> {
    let title_bar = crate::ui::dock::title_bar(crate::ui::dock::PanelId::GradingTools, t!("Grading Creation Tools").into_owned(), chrome);
    // The content is laid out unbounded (its own height) in the room the
    // pallet gives it; both are measured.
    let content = iced::widget::sensor(view_tools(state, doc, names)).on_resize(|s| msg(GradingDialogMsg::ToolsMeasured(false, s.height)));
    let hidden = iced::widget::scrollable::Scrollbar::new().width(0.0).scroller_width(0.0);
    // (In a column: the scrollable's room is a floor for its child.)
    let room = iced::widget::sensor(iced::widget::scrollable(column![content]).direction(iced::widget::scrollable::Direction::Vertical(hidden)).height(Fill))
        .on_resize(|s| msg(GradingDialogMsg::ToolsMeasured(true, s.height)));
    crate::ui::kit::palette(title_bar, column![room], width)
}

/// The Grading Volume Tools pallet with its title bar.
pub fn view_volume_panel<'a>(state: &'a VolumeTools, group: String, width: f32, chrome: crate::ui::dock::Chrome) -> Element<'a, Message> {
    let title_bar = crate::ui::dock::title_bar(crate::ui::dock::PanelId::GradingVolumeTools, t!("Grading Volume Tools").into_owned(), chrome);
    let whole = !state.selection;
    let scope = row![
        button(small(t!("Entire Group").into_owned())).on_press(msg(GradingDialogMsg::Selection(false))).style(button_style(!state.selection)).padding([4, 8]),
        button(small(t!("Selection").into_owned())).on_press(msg(GradingDialogMsg::Selection(true))).style(button_style(state.selection)).padding([4, 8]),
        tool_button(PICK_ICON, button_label("SELECTION"), state.selection.then_some(GradingDialogMsg::Button("SELECTION")), false),
    ]
    .spacing(2)
    .align_y(iced::Center);
    let tools = row![
        tool_button(GROUP_ICON, button_label("GROUP"), Some(GradingDialogMsg::Button("VGROUP")), false),
        tool_button(GROUP_PROPS_ICON, button_label("GROUPPROPS"), Some(GradingDialogMsg::Button("GROUPPROPS")), false),
        bar(),
        scope,
        bar(),
        // Measured: Selection leaves Raise/Lower, the step and Auto-Balance
        // disabled (a selection made does not enable them).
        tool_button(RAISE_ICON, t!("Raise the grading group").into_owned(), whole.then_some(GradingDialogMsg::Button("RAISE")), false),
        tool_button(LOWER_ICON, t!("Lower the grading group").into_owned(), whole.then_some(GradingDialogMsg::Button("LOWER")), false),
        text_input("", &state.step).on_input_maybe(whole.then_some(|s| msg(GradingDialogMsg::Step(s)))).size(11).padding([3, 6]).width(Length::Fixed(80.0)).style(field_style),
        tool_button(BALANCE_ICON, t!("Auto-Balance").into_owned(), whole.then_some(GradingDialogMsg::Button("BALANCE")), false),
        bar(),
        tool_button(
            if state.expanded { COLLAPSE_ICON } else { EXPAND_ICON },
            if state.expanded { t!("Collapse the toolbar").into_owned() } else { t!("Expand the toolbar").into_owned() },
            Some(GradingDialogMsg::Button("VEXPAND")),
            false,
        ),
    ]
    .spacing(3)
    .align_y(iced::Center);
    let mut col: iced::widget::Column<'a, Message> = column![tools].spacing(6);
    // The group's volumes now (the newest history row), shown collapsed too.
    let now: [String; 4] = state.history.first().cloned().unwrap_or_default();
    let [cut_now, fill_now, net_now, _] = now;
    let value = |label: String, v: String| column![small(label).style(muted_style), small(v)].spacing(2).width(Fill);
    col = col.push(
        container(row![value(crate::tr!("grading-cmd", "gr-volume-cut"), cut_now), value(t!("Fill").into_owned(), fill_now), value(t!("Net").into_owned(), net_now)].spacing(8))
            .padding(6)
            .width(Fill)
            .style(crate::ui::window::pdf_dialogs::well_style),
    );
    if state.expanded {
        // The row number first: 1 is the newest, on top.
        let cols = |number: String, cells: [String; 4], muted: bool| {
            let cell = |s: String, w: Length| {
                let t = small(s);
                container(if muted { t.style(muted_style) } else { t }).width(w)
            };
            let [a, b, c, d] = cells;
            row![cell(number, Length::Fixed(22.0)), cell(a, Length::FillPortion(2)), cell(b, Length::FillPortion(2)), cell(c, Length::FillPortion(3)), cell(d, Length::FillPortion(3))].spacing(8)
        };
        let mut table = column![cols(String::new(), [crate::tr!("grading-cmd", "gr-volume-cut"), t!("Fill").into_owned(), t!("Net").into_owned(), t!("Description").into_owned()], true)].spacing(3);
        for (n, h) in state.history.iter().enumerate() {
            table = table.push(cols((n + 1).to_string(), h.clone(), false));
        }
        col = col.push(card(t!("History").into_owned(), scrollable(table).height(Length::Fixed(160.0))));
    }
    col = col.push(container(small(crate::tf!("Group: {}", group).into_owned()).style(muted_style)).padding([2, 4]).width(Fill));
    crate::ui::kit::palette(title_bar, scrollable(container(col).padding(6).width(Fill)).height(Fill), width)
}

fn view_grading_props(w: &GradingPropsWindow, h: Length) -> Element<'_, Message> {
    let group = w.groups.get(w.group);
    let styles = w.styles.clone();
    let description = group.map(|g| g.2.clone()).unwrap_or_default();
    let list = |fill: bool, label: String, current: usize, on: fn(String) -> GradingDialogMsg| -> Element<'_, Message> {
        let open = w.style_menu == Some(fill);
        let mut c = column![stacked(
            label,
            row![
                choice(w.styles.get(current).cloned().unwrap_or_default(), styles.clone(), Some(on)),
                style_split(w.style_last[usize::from(fill)], &StyleAct::ALL, move |a| GradingDialogMsg::StyleAct(fill, a), Some(GradingDialogMsg::StyleMenu(if open { None } else { Some(fill) })), open),
                crate::ui::kit::tooltip(icon_button(DETAIL_ICON, Some(GradingDialogMsg::StyleDetail(fill))), t!("Style Detail").into_owned(), crate::ui::kit::TipPosition::Bottom),
            ]
            .spacing(6)
            .align_y(iced::Center),
        )]
        .spacing(4);
        if open {
            c = c.push(style_menu(&StyleAct::ALL, w.style_last[usize::from(fill)], move |a| GradingDialogMsg::StyleAct(fill, a)));
        }
        c.into()
    };
    let mut body = column![
        stacked(
            t!("Grading group").into_owned(),
            row![choice(group.map(|g| g.0.clone()).unwrap_or_default(), w.groups.iter().map(|g| g.0.clone()).collect(), Some(GradingDialogMsg::Group)), icon_button(PICK_ICON, Some(GradingDialogMsg::PickGroup))]
                .spacing(6)
                .align_y(iced::Center),
        ),
        fold(t!("Description").into_owned(), if w.folds.open(Fold::PropsDescription) { String::new() } else { first_line(&description) }, Fold::PropsDescription, w.folds, read_only(description.clone())),
        fold(
            t!("Styles").into_owned(),
            String::new(),
            Fold::PropsStyles,
            w.folds,
            column![list(false, t!("Cut style").into_owned(), w.cut_style, GradingDialogMsg::CutStyle), list(true, t!("Fill style").into_owned(), w.fill_style, GradingDialogMsg::FillStyle)].spacing(8),
        ),
        fold(
            t!("General").into_owned(),
            String::new(),
            Fold::PropsGeneral,
            w.folds,
            column![
                value_row(t!("Grading type").into_owned(), t!("Criteria").into_owned()),
                value_row(t!("Criteria").into_owned(), w.criteria.clone()),
                value_row(t!("Criteria set").into_owned(), w.set.clone()),
            ]
            .spacing(6),
        ),
    ]
    .spacing(10);
    if let Some(band) = error_band(&w.error) {
        body = body.push(band);
    }
    let pick = button(row![crate::ui::icons::themed(PICK_ICON, 12.0), small(t!("Select").into_owned())].spacing(6).align_y(iced::Center))
        .on_press(msg(GradingDialogMsg::SelectGrading))
        .style(button_style(false))
        .padding([5, 10]);
    let footer = row![
        button(text("?").size(12)).on_press(msg(GradingDialogMsg::Help("grading_props"))).style(button_style(false)).padding([5, 11]),
        pick,
        Space::new().width(Fill),
        dialog_button(t!("Cancel"), Message::CloseModal, false),
        crate::ui::style::form::dialog_button_styled_opt(
            t!("OK"),
            Some(crate::ui::style::form::on_enter(msg(GradingDialogMsg::Ok))),
            button::primary
        ),
    ]
    .spacing(6)
    .align_y(iced::Center);
    column![scrollable(body).height(h), footer].spacing(10).into()
}

fn view_group_props(w: &GroupPropsWindow, h: Length) -> Element<'_, Message> {
    let has_surface = w.surface.is_some();
    let count = |rows: &[(String, usize)]| -> Element<'_, Message> {
        let mut c = column![].spacing(3);
        for (name, n) in rows {
            c = c.push(value_row(name.clone(), n.to_string()));
        }
        if rows.is_empty() {
            c = c.push(small(t!("None").into_owned()).style(muted_style));
        }
        c.into()
    };
    let surface = column![
        crate::ui::kit::form::check(t!("Automatic surface creation").into_owned(), has_surface, Some(msg(GradingDialogMsg::AutoSurface(!has_surface)))),
        row![
            stacked(t!("Tessellation spacing").into_owned(), field(&w.spacing, has_surface.then_some(GradingDialogMsg::Spacing as fn(String) -> GradingDialogMsg))),
            stacked(t!("Tessellation angle").into_owned(), field(&w.angle, has_surface.then_some(GradingDialogMsg::Angle as fn(String) -> GradingDialogMsg))),
        ]
        .spacing(8),
    ]
    .spacing(8);
    let base_name = w.surfaces.get(w.base).map(|s| s.0.clone()).unwrap_or_default();
    let base = row![
        container(crate::ui::kit::form::check(String::new(), w.base_on, Some(msg(GradingDialogMsg::BaseOn(!w.base_on))))).width(Length::Fixed(30.0)),
        choice(base_name.clone(), w.surfaces.iter().map(|s| s.0.clone()).collect(), w.base_on.then_some(GradingDialogMsg::Base as fn(String) -> GradingDialogMsg)),
        icon_button(PICK_ICON, w.base_on.then_some(GradingDialogMsg::PickSurface)),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let uses = column![
        value_row(t!("Gradings").into_owned(), w.gradings.to_string()),
        text(t!("Criteria used").into_owned()).size(11),
        count(&w.criteria),
        text(t!("Target surfaces").into_owned()).size(11),
        // Measured: the target surfaces are listed without a count.
        column(w.targets.iter().map(|t| small(t.clone()).style(muted_style).into())).spacing(2),
        text(t!("Styles used").into_owned()).size(11),
        count(&w.styles),
    ]
    .spacing(4);
    let summary = crate::tf!("{} gradings · {} criteria · {} styles", w.gradings, w.criteria.len(), w.styles.len()).into_owned();
    let mut body = column![
        stacked(t!("Name").into_owned(), field(&w.name, None)),
        fold(t!("Description").into_owned(), if w.folds.open(Fold::GroupDescription) { String::new() } else { first_line(&w.description) }, Fold::GroupDescription, w.folds, field(&w.description, Some(GradingDialogMsg::DescriptionText))),
        fold(t!("Automatic surface").into_owned(), w.surface.clone().unwrap_or_default(), Fold::GroupSurface, w.folds, surface),
        fold(t!("Volume base surface").into_owned(), if w.base_on { base_name } else { String::new() }, Fold::GroupBase, w.folds, base),
        fold(t!("Uses").into_owned(), summary, Fold::GroupUses, w.folds, uses),
    ]
    .spacing(10);
    if let Some(band) = error_band(&w.error) {
        body = body.push(band);
    }
    let footer = row![
        button(text("?").size(12)).on_press(msg(GradingDialogMsg::Help("group_props"))).style(button_style(false)).padding([5, 11]),
        Space::new().width(Fill),
        dialog_button(t!("Cancel"), Message::CloseModal, false),
        dialog_button(t!("Apply"), msg(GradingDialogMsg::Apply), false),
        crate::ui::style::form::dialog_button_styled_opt(
            t!("OK"),
            Some(crate::ui::style::form::on_enter(msg(GradingDialogMsg::Ok))),
            button::primary
        ),
    ]
    .spacing(6)
    .align_y(iced::Center);
    column![scrollable(body).height(h), footer].spacing(10).into()
}

/// The Grading Editor pallet: the grading's values, typed in place.
/// The editors' tabs when both are open: they share one floating panel,
/// the one not shown kept as its tab (measured).
fn editor_tabs<'a>(both: bool, grading_editor: bool) -> Option<Element<'a, Message>> {
    both.then(|| {
        crate::ui::kit::tabs(
            vec![(t!("Grading Editor").into_owned(), msg(GradingDialogMsg::EditorTab(true))), (t!("Grading Elevation Editor").into_owned(), msg(GradingDialogMsg::EditorTab(false)))],
            usize::from(!grading_editor),
        )
    })
}

pub fn view_editor_panel<'a>(state: &'a GradingEditor, both: bool, width: f32, chrome: crate::ui::dock::Chrome) -> Element<'a, Message> {
    let title_bar = crate::ui::dock::title_bar(crate::ui::dock::PanelId::GradingEditor, t!("Grading Editor").into_owned(), chrome);
    let mut col = column![].push(editor_tabs(both, true)).push(row![
        tool_button(PICK_ICON, t!("Select a Grading").into_owned(), Some(GradingDialogMsg::Button("EDITOR")), false),
        small(crate::tf!("Criteria: {}", state.values.as_ref().map(|c| c.name.clone()).unwrap_or_default()).into_owned()).style(muted_style),
    ]
    .spacing(8)
    .align_y(iced::Center))
    .spacing(8);
    match &state.values {
        Some(c) => {
            // Measured: the grading's surface is the row after Target.
            let surface = (c.target == CriteriaTarget::Surface).then(|| {
                row![
                    small(t!("Surface").into_owned()).width(Fill),
                    container(choice(state.surface.clone(), state.surfaces.clone(), Some(GradingDialogMsg::EditorSurface))).width(Length::Fixed(170.0)),
                    Space::new().width(Length::Fixed(36.0)),
                ]
                .spacing(8)
                .align_y(iced::Center)
                .padding(iced::Padding { left: 12.0, ..iced::Padding::ZERO })
                .into()
            });
            col = col.push(criteria_grid(c, &state.edits, state.precision, state.unit, GradingDialogMsg::EditorParam, None, surface));
        }
        None => col = col.push(small(t!("No grading is selected.").into_owned()).style(muted_style)),
    }
    crate::ui::kit::palette(title_bar, scrollable(container(col).padding(6).width(Fill)).height(Fill), width)
}

fn relative_msg(s: String) -> GradingDialogMsg {
    GradingDialogMsg::Elevation(ElevationMsg::Relative(s))
}

/// A row's kind: a PI, an elevation point, or a point the line is cut
/// at (a cut/fill turn or a grading's split; read only).
#[derive(Debug, Clone, Copy, PartialEq)]
enum PointKind {
    Corner,
    Point,
    Turn,
}

fn point_kind(r: &ElevationRow) -> PointKind {
    match (r.vertex, r.elevation_point) {
        (None, _) => PointKind::Turn,
        (Some(_), true) => PointKind::Point,
        (Some(_), false) => PointKind::Corner,
    }
}

const CORNER_COLOR: iced::Color = iced::Color::from_rgb(0.30, 0.78, 0.42);
const POINT_COLOR: iced::Color = iced::Color::from_rgb(0.36, 0.70, 0.95);
const RISE_COLOR: iced::Color = iced::Color::from_rgb(0.42, 0.80, 0.50);
const FALL_COLOR: iced::Color = iced::Color::from_rgb(0.95, 0.52, 0.45);

/// A kind's mark at `c` (radius `r`): a diamond for a PI, a ring for an
/// elevation point, a faint ring for a turn; filled when `on`.
fn draw_mark(frame: &mut iced::widget::canvas::Frame, kind: PointKind, c: iced::Point, r: f32, on: bool, faint: iced::Color) {
    use iced::widget::canvas::{Path, Stroke};
    let (path, color) = match kind {
        PointKind::Corner => (
            Path::new(|p| {
                p.move_to(iced::Point::new(c.x, c.y - r));
                p.line_to(iced::Point::new(c.x + r, c.y));
                p.line_to(iced::Point::new(c.x, c.y + r));
                p.line_to(iced::Point::new(c.x - r, c.y));
                p.close();
            }),
            CORNER_COLOR,
        ),
        PointKind::Point => (Path::circle(c, r * 0.8), POINT_COLOR),
        PointKind::Turn => (Path::circle(c, r * 0.7), faint),
    };
    if on {
        frame.fill(&path, color.scale_alpha(0.45));
    }
    frame.stroke(&path, Stroke::default().with_color(color).with_width(1.5));
}

/// A table row's kind mark.
struct MarkCanvas(PointKind);

impl iced::widget::canvas::Program<Message> for MarkCanvas {
    type State = ();

    fn draw(&self, _: &(), renderer: &iced::Renderer, theme: &Theme, bounds: iced::Rectangle, _: iced::mouse::Cursor) -> Vec<iced::widget::canvas::Geometry> {
        let mut frame = iced::widget::canvas::Frame::new(renderer, bounds.size());
        let faint = theme.palette().background.base.text.scale_alpha(0.45);
        let c = frame.center();
        draw_mark(&mut frame, self.0, c, 5.0, false, faint);
        vec![frame.into_geometry()]
    }
}

fn mark<'a>(kind: PointKind) -> Element<'a, Message> {
    iced::widget::canvas(MarkCanvas(kind)).width(Length::Fixed(14.0)).height(Length::Fixed(14.0)).into()
}

/// A step of about a quarter of `range` (1, 2 or 5 times a power of ten).
fn nice_step(range: f64) -> f64 {
    let raw = (range / 4.0).max(1e-9);
    let p = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 5.0, 10.0].iter().map(|m| m * p).find(|s| *s >= raw).unwrap_or(10.0 * p)
}

/// The profile: station across, elevation up; each row's mark, the picked
/// ones marked, and the Relative to surface faint under it.
struct ProfileChart {
    /// Station, elevation, kind, picked, vertex.
    points: Vec<(f64, f64, PointKind, bool, Option<usize>)>,
    surface: Vec<(f64, f64)>,
}

/// The chart's inner margins: left (elevations), right, top, bottom
/// (stations).
const CHART_PAD: (f32, f32, f32, f32) = (52.0, 28.0, 10.0, 20.0);

impl ProfileChart {
    /// The station and elevation ranges drawn (a flat or single run keeps
    /// a sane height).
    fn ranges(&self) -> Option<((f64, f64), (f64, f64))> {
        let s0 = self.points.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
        let s1 = self.points.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
        let zs = self.points.iter().map(|p| p.1).chain(self.surface.iter().map(|p| p.1));
        let (z0, z1) = zs.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), z| (a.min(z), b.max(z)));
        if !s0.is_finite() || !z0.is_finite() {
            return None;
        }
        let pad = ((z1 - z0) * 0.12).max(0.5);
        Some(((s0, if s1 - s0 < 1e-9 { s0 + 1.0 } else { s1 }), (z0 - pad, z1 + pad)))
    }

    fn to_screen(&self, b: iced::Size, s: f64, z: f64) -> Option<iced::Point> {
        let ((s0, s1), (z0, z1)) = self.ranges()?;
        let (l, r, t, bt) = CHART_PAD;
        let w = (b.width - l - r).max(1.0);
        let h = (b.height - t - bt).max(1.0);
        Some(iced::Point::new(l + ((s - s0) / (s1 - s0)) as f32 * w, t + ((z1 - z) / (z1 - z0)) as f32 * h))
    }
}

/// A station as the editor writes it (0+040, 0+043.57).
fn chart_station(s: f64) -> String {
    let km = (s / 1000.0).floor();
    let text = format!("{km:.0}+{:06.2}", s - km * 1000.0);
    text.strip_suffix(".00").map(str::to_string).unwrap_or(text)
}

impl iced::widget::canvas::Program<Message> for ProfileChart {
    type State = ();

    fn update(&self, _: &mut (), event: &iced::widget::canvas::Event, bounds: iced::Rectangle, cursor: iced::mouse::Cursor) -> Option<iced::widget::Action<Message>> {
        let iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)) = event else { return None };
        let at = cursor.position_in(bounds)?;
        // A click on a point picks its row.
        let k = self
            .points
            .iter()
            .filter_map(|p| Some((p.4?, self.to_screen(bounds.size(), p.0, p.1)?)))
            .map(|(k, q)| (k, q.distance(at)))
            .filter(|x| x.1 <= 9.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))?
            .0;
        Some(iced::widget::Action::publish(msg(GradingDialogMsg::Elevation(ElevationMsg::Row(k)))).and_capture())
    }

    fn draw(&self, _: &(), renderer: &iced::Renderer, theme: &Theme, bounds: iced::Rectangle, _: iced::mouse::Cursor) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, LineDash, Path, Stroke, Text};
        let mut frame = Frame::new(renderer, bounds.size());
        let ink = theme.palette().background.base.text;
        let faint = ink.scale_alpha(0.45);
        let accent = theme.palette().primary.base.color;
        let size = bounds.size();
        let Some(((s0, _), (z0, z1))) = self.ranges() else { return vec![frame.into_geometry()] };
        let (l, r, t, bt) = CHART_PAD;
        let at = |s: f64, z: f64| self.to_screen(size, s, z).unwrap_or(iced::Point::ORIGIN);
        let label = |frame: &mut Frame, content: String, position: iced::Point, align_x: iced::alignment::Horizontal| {
            frame.fill_text(Text { content, position, color: faint, size: 10.0.into(), align_x: align_x.into(), align_y: iced::alignment::Vertical::Center, ..Text::default() });
        };
        // The elevation grid.
        let step = nice_step(z1 - z0);
        let digits = if step < 1.0 { (-step.log10().floor()) as usize } else { 0 };
        let mut z = (z0 / step).ceil() * step;
        while z <= z1 + 1e-9 {
            let y = at(s0, z).y;
            frame.stroke(&Path::line(iced::Point::new(l, y), iced::Point::new(size.width - r, y)), Stroke::default().with_color(ink.scale_alpha(0.10)).with_width(1.0));
            label(&mut frame, format!("{z:.digits$}"), iced::Point::new(l - 12.0, y), iced::alignment::Horizontal::Right);
            z += step;
        }
        // The PIs' stations under them, where they fit.
        let mut last = f32::NEG_INFINITY;
        for p in self.points.iter().filter(|p| p.2 == PointKind::Corner) {
            let x = at(p.0, z0).x;
            if x - last >= 50.0 {
                label(&mut frame, chart_station(p.0), iced::Point::new(x, size.height - bt * 0.5), iced::alignment::Horizontal::Center);
                last = x;
            }
        }
        let polyline = |pts: &[(f64, f64)]| {
            Path::new(|b| {
                if let Some(first) = pts.first() {
                    b.move_to(at(first.0, first.1));
                }
                for q in pts.iter().skip(1) {
                    b.line_to(at(q.0, q.1));
                }
            })
        };
        // The surface, faint and dashed.
        if self.surface.len() > 1 {
            frame.stroke(&polyline(&self.surface), Stroke { line_dash: LineDash { segments: &[4.0, 3.0], offset: 0 }, ..Stroke::default().with_color(faint).with_width(1.0) });
        }
        // The picked rows' stations.
        for p in self.points.iter().filter(|p| p.3) {
            let x = at(p.0, z0).x;
            frame.stroke(&Path::line(iced::Point::new(x, t), iced::Point::new(x, size.height - bt)), Stroke { line_dash: LineDash { segments: &[3.0, 3.0], offset: 0 }, ..Stroke::default().with_color(accent).with_width(1.0) });
        }
        let line: Vec<(f64, f64)> = self.points.iter().map(|p| (p.0, p.1)).collect();
        if line.len() > 1 {
            frame.stroke(&polyline(&line), Stroke::default().with_color(ink.scale_alpha(0.85)).with_width(1.5));
        }
        for p in &self.points {
            draw_mark(&mut frame, p.2, at(p.0, p.1), if p.2 == PointKind::Corner { 5.5 } else { 4.5 }, p.3, faint);
        }
        vec![frame.into_geometry()]
    }
}

/// A grade cell: typed (Enter applies), its direction shown by an arrow
/// and a colour (neither at 0.00%).
fn grade_cell<'a>(state: &ElevationEditor, row: usize, ahead: bool, shown: String) -> Element<'a, Message> {
    if shown.is_empty() {
        return Space::new().width(Length::FillPortion(3)).into();
    }
    let typed = state.grade_edit.as_ref().filter(|g| g.0 == row && g.1 == ahead).map_or(shown.clone(), |g| g.2.clone());
    let value: f64 = shown.trim_end_matches('%').trim().parse().unwrap_or(0.0);
    let color = if value > 1e-9 {
        Some(RISE_COLOR)
    } else if value < -1e-9 {
        Some(FALL_COLOR)
    } else {
        None
    };
    let arrow: Element<'a, Message> = match color {
        Some(c) => crate::ui::icons::tinted(if value > 0.0 { RAISE_ICON } else { LOWER_ICON }, 10.0, move |_: &Theme| c),
        None => Space::new().width(Length::Fixed(10.0)).into(),
    };
    let input = text_input("", &typed)
        .on_input(move |s| msg(GradingDialogMsg::Elevation(ElevationMsg::Grade(row, ahead, s))))
        .on_submit(msg(GradingDialogMsg::Elevation(ElevationMsg::GradeApply(row, ahead))))
        .size(11)
        .padding([2, 6])
        .width(Fill)
        .style(move |theme: &Theme, status| {
            let mut style = field_style(theme, status);
            if let Some(c) = color {
                style.value = c;
            }
            style
        });
    row![arrow, input].spacing(4).align_y(iced::Center).width(Length::FillPortion(3)).into()
}

/// The Grading Elevation Editor pallet over the feature's `rows`;
/// `surfaces` are the drawing's TIN surfaces for Relative to surface,
/// `relative` the one chosen (`<none>`): the tabs and the line's tools,
/// the profile, the elevation tools, the rows and a legend.
pub fn view_elevations_panel<'a>(state: &'a ElevationEditor, both: bool, rows: Vec<ElevationRow>, surfaces: Vec<String>, relative: String, width: f32, chrome: crate::ui::dock::Chrome) -> Element<'a, Message> {
    use ElevationMsg as E;
    let title_bar = crate::ui::dock::title_bar(crate::ui::dock::PanelId::GradingElevationEditor, t!("Grading Elevation Editor").into_owned(), chrome);
    let e = |m: ElevationMsg| GradingDialogMsg::Elevation(m);
    // Measured: every control works with no row picked (on every row).
    let shown = state.feature.is_some();
    let on = |m: ElevationMsg| shown.then(|| e(m));
    let mut options = vec![t!("<none>").into_owned()];
    options.extend(surfaces);
    let tabs: Element<'a, Message> = match editor_tabs(both, false) {
        Some(tabs) => container(tabs).width(Length::Fixed(320.0)).into(),
        None => Space::new().into(),
    };
    let top = row![
        tabs,
        Space::new().width(Fill),
        tool_button(PICK_ICON, t!("Select a feature line, lot line or survey figure").into_owned(), Some(e(E::Select)), false),
        tool_button(ZOOM_ICON, t!("Zoom to").into_owned(), on(E::Zoom), false),
        tool_button(PROFILE_ICON, t!("Quick Profile").into_owned(), on(E::QuickProfile), false),
        bar(),
        small(t!("Relative to surface").into_owned()).style(muted_style),
        container(choice(relative, options, Some(relative_msg as fn(String) -> GradingDialogMsg))).width(Length::Fixed(170.0)),
        icon_button(PICK_ICON, Some(e(E::PickRelative))),
    ]
    .spacing(4)
    .align_y(iced::Center);
    // The rest is laid out for the room it has: the profile takes a part
    // of it (less when the pallet is short), the rows scroll in the rest.
    let body = iced::widget::responsive(move |size| elevation_body(state, rows.clone(), size.height));
    let col = column![top, body].spacing(6);
    crate::ui::kit::palette(title_bar, container(col).padding(6).width(Fill).height(Fill), width)
}

/// The heights of the Grading Elevation Editor's parts around its rows,
/// and of a row. A row is its elevation box (11-point text, 1.3 line, 2
/// above and below) in a button with 2 above and below: its natural height.
const ELEVATION_TOOLS_H: f32 = 24.0;
const ELEVATION_LEGEND_H: f32 = 18.0;
const ELEVATION_HEADER_H: f32 = 19.0;
const ELEVATION_ROW_H: f32 = 22.3;
/// Room kept right of the rows for the list's scroll bar.
const ELEVATION_SCROLL_PAD: f32 = crate::ui::style::kit_metrics::SCROLLBAR_W + 4.0;

/// The profile's height in the Grading Elevation Editor's body `height`
/// high over `rows` rows: its share of the body, less what the rows need
/// to show whole (down to its least); when they cannot all show, the part
/// row left over goes to it, so the list ends on a whole row.
fn elevation_chart_height(height: f32, rows: usize) -> f32 {
    let fixed = ELEVATION_TOOLS_H + ELEVATION_LEGEND_H + 3.0 * 6.0 + 2.0 * 4.0 + ELEVATION_HEADER_H + 4.0;
    let pitch = ELEVATION_ROW_H + 1.0;
    let need = rows as f32 * pitch - 1.0;
    let chart = ((height - 150.0) * 0.45).clamp(60.0, 180.0);
    if height - chart - fixed >= need {
        return chart;
    }
    if height - 60.0 - fixed >= need {
        return height - fixed - need;
    }
    let table = height - 60.0 - fixed;
    let fit = ((table + 1.0) / pitch).floor();
    if fit >= 1.0 { 60.0 + table + 1.0 - fit * pitch } else { 60.0 }
}

/// The Grading Elevation Editor under its top line, `height` high.
fn elevation_body<'a>(state: &'a ElevationEditor, rows: Vec<ElevationRow>, height: f32) -> Element<'a, Message> {
    use ElevationMsg as E;
    let e = |m: ElevationMsg| GradingDialogMsg::Elevation(m);
    let shown = state.feature.is_some();
    let on = |m: ElevationMsg| shown.then(|| e(m));
    // The box: the new elevation under Raise/Lower, else the increment
    // (typed only after Set Increment).
    let boxed: Element<'a, Message> = match &state.raise_lower {
        Some(z) => text_input("", z).on_input(move |s| msg(e(E::RaiseLowerText(s)))).on_submit(msg(e(E::RaiseLowerApply))).size(11).padding([3, 6]).width(Length::Fixed(80.0)).style(field_style).into(),
        None => {
            let input = text_input("", &state.increment).size(11).padding([3, 6]).width(Length::Fixed(80.0)).style(field_style);
            match state.increment_on {
                true => input.on_input(move |s| msg(e(E::Increment(s)))).into(),
                false => input.into(),
            }
        }
    };
    let tools = row![
        tool_button(RAISE_LOWER_ICON, t!("Raise/Lower").into_owned(), on(E::RaiseLower), state.raise_lower.is_some()),
        tool_button(LOWER_ICON, t!("Lower incrementally").into_owned(), on(E::Step(false)), false),
        boxed,
        tool_button(RAISE_ICON, t!("Raise incrementally").into_owned(), on(E::Step(true)), false),
        tool_button(INCREMENT_ICON, t!("Set Increment").into_owned(), on(E::SetIncrement), state.increment_on),
        tool_button(FLATTEN_ICON, t!("Flatten grade or elevations").into_owned(), on(E::Flatten), false),
        bar(),
        tool_button(NEW_ICON, t!("Insert elevation point").into_owned(), on(E::Insert), false),
        tool_button(DELETE_ICON, t!("Delete elevation point").into_owned(), on(E::Delete), false),
        tool_button(SURFACE_ICON, t!("Elevations from surface").into_owned(), on(E::FromSurface), false),
        tool_button(REVERSE_ICON, t!("Reverse the direction").into_owned(), on(E::Reverse), false),
        Space::new().width(Fill),
        tool_button(BREAKS_ICON, t!("Show grade breaks only").into_owned(), Some(e(E::Breaks(!state.breaks_only))), state.breaks_only),
        tool_button(UNSELECT_ICON, t!("Unselect all rows").into_owned(), Some(e(E::Unselect)), false),
    ]
    .spacing(3)
    .align_y(iced::Center);
    let tools = container(tools).height(Length::Fixed(ELEVATION_TOOLS_H)).align_y(iced::Center);
    let shown_rows = rows.iter().enumerate().filter(|(n, r)| !(state.breaks_only && !r.elevation_point && r.grade_back == r.grade_ahead && *n != 0)).count();
    let picked = |r: &ElevationRow| r.vertex.is_some_and(|k| state.selected.contains(&k));
    let chart = ProfileChart {
        points: rows.iter().map(|r| (r.s, r.z, point_kind(r), picked(r), r.vertex)).collect(),
        surface: rows.iter().filter_map(|r| Some((r.s, r.surface?))).collect(),
    };
    let chart_h = elevation_chart_height(height, shown_rows);
    let chart = container(iced::widget::canvas(chart).width(Fill).height(Fill)).height(Length::Fixed(chart_h)).padding(4).style(crate::ui::window::pdf_dialogs::well_style);
    let with_relative = state.relative.is_some();
    let head = |s: &'static str, p: u16| small(t!(s).into_owned()).style(muted_style).width(Length::FillPortion(p));
    let mut header = row![Space::new().width(Length::Fixed(14.0)), head("Station", 3), head("Elevation (actual)", 3)].spacing(8);
    if with_relative {
        header = header.push(head("Elevation (relative)", 3));
    }
    let header = header.push(head("Length", 2)).push(head("Grade back", 3)).push(head("Grade ahead", 3));
    let mut table = column![].spacing(1).padding(iced::Padding { right: ELEVATION_SCROLL_PAD, ..iced::Padding::ZERO });
    let count = rows.iter().filter(|r| picked(r)).count();
    for (n, r) in rows.into_iter().enumerate() {
        if state.breaks_only && !r.elevation_point && r.grade_back == r.grade_ahead && n != 0 {
            continue;
        }
        let kind = point_kind(&r);
        let on_row = picked(&r);
        let elevation: Element<'a, Message> = match r.vertex {
            Some(k) => {
                let typed = state.edits.iter().find(|x| x.0 == k).map_or(r.elevation.clone(), |x| x.1.clone());
                text_input("", &typed).on_input(move |s| msg(e(E::Value(k, s)))).size(11).padding([2, 6]).width(Length::FillPortion(3)).style(field_style).into()
            }
            // A cut/fill turn: its elevation read only (measured).
            None => container(small(r.elevation.clone()).style(muted_style)).padding([2, 6]).width(Length::FillPortion(3)).into(),
        };
        let station = small(r.station.clone()).width(Length::FillPortion(3));
        let station = if kind == PointKind::Turn { station.style(muted_style) } else { station };
        let mut line = row![mark(kind), station, elevation].spacing(8).align_y(iced::Center);
        if with_relative {
            line = line.push(small(r.relative.clone()).width(Length::FillPortion(3)));
        }
        let line = line
            .push(small(r.length.clone()).style(muted_style).width(Length::FillPortion(2)))
            .push(grade_cell(state, n, false, r.grade_back.clone()))
            .push(grade_cell(state, n, true, r.grade_ahead.clone()));
        // A click on a row picks it (a turn is not picked).
        let line: Element<'a, Message> = match r.vertex {
            Some(k) => button(line).on_press(msg(e(E::Row(k)))).style(move |_: &Theme, st| crate::ui::style::panel_look::row_style(on_row, st)).padding([2, 6]).width(Fill).height(Length::Fixed(ELEVATION_ROW_H)).into(),
            None => container(line).padding([2, 6]).width(Fill).height(Length::Fixed(ELEVATION_ROW_H)).align_y(iced::Center).into(),
        };
        table = table.push(line);
    }
    let legend = row![
        mark(PointKind::Corner),
        small(t!("Corner").into_owned()),
        mark(PointKind::Point),
        small(t!("Elevation point").into_owned()),
        mark(PointKind::Turn),
        small(t!("Cut/fill turn (elevation read only)").into_owned()).style(muted_style),
        Space::new().width(Fill),
        small(crate::tf!("{} rows selected", count).into_owned()).style(muted_style),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let legend = container(legend).height(Length::Fixed(ELEVATION_LEGEND_H)).align_y(iced::Center);
    let rows_card = container(column![container(header).padding(iced::Padding { top: 2.0, bottom: 2.0, left: 6.0, right: 6.0 + ELEVATION_SCROLL_PAD }).height(Length::Fixed(ELEVATION_HEADER_H)).align_y(iced::Center), scrollable(table).height(Fill)].spacing(4)).height(Fill).padding(4).style(crate::ui::window::pdf_dialogs::well_style);
    column![chart, tools, rows_card, legend].spacing(6).into()
}


