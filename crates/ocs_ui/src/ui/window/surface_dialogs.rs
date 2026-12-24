//! The windows of the Surfaces menu: Create Surface (with its Object Layer,
//! layer list and Name Template steps), Select Grading Group and Create
//! Corridor Surfaces.

use iced::widget::{Space, button, column, container, pick_list, row, scrollable, text, text_input};
use iced::{Background, Border, Element, Fill, Length, Theme};

use crate::ui::message::Message;
use crate::t;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button, field_style};
use crate::ui::window::pdf_dialogs::card;

static LAYER_ICON: &[u8] = include_bytes!("../../../../../assets/icons/layers/panel.svg");

/// The surface types Create Surface offers, in its list's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceKind {
    Tin,
    Grid,
    GridVolume,
    TinVolume,
}

impl SurfaceKind {
    pub const ALL: [SurfaceKind; 4] = [SurfaceKind::Tin, SurfaceKind::Grid, SurfaceKind::GridVolume, SurfaceKind::TinVolume];

    pub fn label(self) -> &'static str {
        match self {
            SurfaceKind::Tin => "TIN surface",
            SurfaceKind::Grid => "Grid surface",
            SurfaceKind::GridVolume => "Grid volume surface",
            SurfaceKind::TinVolume => "TIN volume surface",
        }
    }

    pub fn is_grid(self) -> bool {
        matches!(self, SurfaceKind::Grid | SurfaceKind::GridVolume)
    }

    pub fn is_volume(self) -> bool {
        matches!(self, SurfaceKind::GridVolume | SurfaceKind::TinVolume)
    }

    /// The layer a new surface of this type takes (the drawing settings'
    /// object layer, measured).
    pub fn layer(self) -> &'static str {
        if self.is_grid() { "C-TOPO-GRID" } else { "C-TOPO" }
    }
}

/// How the object layer's modifier joins the base layer's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modifier {
    None,
    Prefix,
    Suffix,
}

impl Modifier {
    pub const ALL: [Modifier; 3] = [Modifier::None, Modifier::Prefix, Modifier::Suffix];

    pub fn label(self) -> &'static str {
        match self {
            Modifier::None => "None",
            Modifier::Prefix => "Prefix",
            Modifier::Suffix => "Suffix",
        }
    }
}

/// The object layer: its base, modifier and value; `*` in the value stands
/// for the object's name.
pub fn object_layer(base: &str, modifier: Modifier, value: &str) -> String {
    match modifier {
        Modifier::None => base.to_string(),
        Modifier::Prefix => format!("{value}{base}"),
        Modifier::Suffix => format!("{base}{value}"),
    }
}

/// The number styles of the name template's counter.
pub const NUMBER_STYLES: [&str; 5] = ["1, 2, 3...", "01, 02, 03...", "001, 002, 003...", "0001, 0002, 0003...", "00001,00002, 00003..."];

/// The counter field a name template takes.
pub const NEXT_COUNTER: &str = "<[Next Counter(CP)]>";

/// The name a template gives: the counter field filled with `n` in the
/// number style `style` (0 = no padding).
pub fn template_name(template: &str, style: usize, n: u64) -> String {
    template.replace(NEXT_COUNTER, &format!("{n:0width$}", width = style + 1))
}

/// The Object Layer step.
#[derive(Debug, Clone)]
pub struct ObjectLayerStep {
    pub base: String,
    pub modifier: Modifier,
    pub value: String,
    /// The layer list while it is open: the drawing's layers and colours,
    /// the one picked and a new layer's name.
    pub list: Option<LayerList>,
}

/// A layer in Layer Selection: name, colour swatch and the columns
/// (colour, linetype, lineweight, plot style, plot).
pub type LayerRow = (String, iced::Color, [String; 5]);

#[derive(Debug, Clone)]
pub struct LayerList {
    pub layers: Vec<LayerRow>,
    pub picked: usize,
    pub new_name: String,
}

/// The Name Template step.
#[derive(Debug, Clone)]
pub struct NameStep {
    pub text: String,
    pub style: usize,
    pub start: String,
    pub increment: String,
}

/// What OK makes of the Create Surface window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Purpose {
    /// A new surface.
    Create,
    /// A static copy of a grading group's surface (the group's record).
    Detach(u64),
    /// A TIN surface from the points of the drawing's point clouds.
    PointCloud,
    /// A grading group's automatic surface (the group's record, its
    /// volume base surface and its tessellation spacing and angle in radians).
    Grading(u64, Option<u64>, f64, f64),
}

/// How Create Surface from Point Cloud weeds out the points off the ground.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloudFilter {
    PlanarAverage,
    Kriging,
    None,
    /// Only the points of the ground class (LAS class 2), when the clouds
    /// have classes (POINTCLOUDCLASSIFY).
    Ground,
}

/// What a row of Create Surface from Point Cloud takes its points from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloudArea {
    Cloud,
    Window,
    Polygon,
    Polyline,
}

impl CloudArea {
    pub fn label(self) -> &'static str {
        match self {
            CloudArea::Cloud => "Point cloud",
            CloudArea::Window => "Window area",
            CloudArea::Polygon => "Polygon area",
            CloudArea::Polyline => "Polyline area",
        }
    }
}

/// One selection of Create Surface from Point Cloud: a cloud (with its
/// name) or an area over every cloud, its points (placed), each point's
/// octree node and place in it, the distance between points it is thinned
/// to and the points that leaves.
#[derive(Debug, Clone)]
pub struct CloudRow {
    pub area: CloudArea,
    pub cloud: String,
    pub points: std::sync::Arc<Vec<[f64; 3]>>,
    /// Per point: its node (in `nodes`) and its rank among the node's
    /// points (coarse level first).
    pub ranks: std::sync::Arc<Vec<(u32, u32)>>,
    pub nodes: std::sync::Arc<Vec<crate::scene::model::point_cloud::OctreeNode>>,
    pub distance: String,
    pub kept: std::sync::Arc<Vec<[f64; 3]>>,
    /// Per point its LAS class, when its cloud has classes.
    pub classes: Option<std::sync::Arc<Vec<u8>>>,
    /// Only the ground points (class 2) are kept.
    pub ground_only: bool,
}

impl CloudRow {
    /// Measured: a selection starts at the finest spacing of its clouds,
    /// with every point it holds.
    pub fn new(area: CloudArea, cloud: String, points: Vec<[f64; 3]>, ranks: Vec<(u32, u32)>, nodes: std::sync::Arc<Vec<crate::scene::model::point_cloud::OctreeNode>>) -> Self {
        // Only the nodes its points come from: a cloud's row starts at that
        // cloud's spacing, not the finest of every cloud in the drawing.
        let mut used = vec![false; nodes.len()];
        for (node, _) in &ranks {
            if let Some(u) = used.get_mut(*node as usize) {
                *u = true;
            }
        }
        let spacing = nodes.iter().zip(&used).filter(|(n, u)| **u && !n.range.is_empty()).map(|(n, _)| n.spacing()).fold(f64::MAX, f64::min);
        let points = std::sync::Arc::new(points);
        CloudRow {
            area,
            cloud,
            kept: points.clone(),
            points,
            ranks: std::sync::Arc::new(ranks),
            nodes,
            distance: if spacing < f64::MAX { spacing.to_string() } else { String::new() },
            classes: None,
            ground_only: false,
        }
    }

    /// The row with the class of every point (one per point), when its
    /// clouds have classes.
    pub fn with_classes(mut self, classes: Option<Vec<u8>>) -> Self {
        self.classes = classes.filter(|c| c.len() == self.points.len()).map(std::sync::Arc::new);
        self
    }

    /// Keep only the ground points (class 2), or every class again.
    pub fn set_ground_only(&mut self, ground_only: bool) {
        self.ground_only = ground_only && self.classes.is_some();
        self.refilter();
    }

    /// The points kept: the ground ones when asked, thinned by the
    /// distance when one is typed.
    fn refilter(&mut self) {
        let distance = crate::entities::common::parse_typed_length(&self.distance).filter(|d| *d > 0.0);
        let keep: Option<Vec<_>> = distance.map(|d| self.nodes.iter().map(|n| n.thinned(d)).collect());
        let classes = self.classes.as_ref().filter(|_| self.ground_only);
        if keep.is_none() && classes.is_none() {
            self.kept = self.points.clone();
            return;
        }
        self.kept = std::sync::Arc::new(
            self.points
                .iter()
                .zip(self.ranks.iter())
                .enumerate()
                .filter(|(i, _)| classes.is_none_or(|c| c[*i] == 2))
                .filter(|(_, (_, (node, rank)))| keep.as_ref().is_none_or(|keep| keep.get(*node as usize).is_some_and(|keeps| keeps(*rank as usize))))
                .map(|(_, (p, _))| *p)
                .collect(),
        );
    }

    /// The distance typed: a positive number thins the points again, each
    /// octree node keeping its coarsest points.
    pub fn set_distance(&mut self, text: String) {
        // A length in the drawing's unit (`50cm`).
        // A distance that does not read leaves the points as they were.
        let reads = crate::entities::common::parse_typed_length(&text).is_some_and(|d| d > 0.0);
        self.distance = text;
        if reads {
            self.refilter();
        }
    }

    /// The share of its points the row keeps, as the reference writes it
    /// ("3.468597849312", "100").
    pub fn percentage(&self) -> String {
        let p = self.kept.len() as f64 * 100.0 / self.points.len().max(1) as f64;
        let s = format!("{p:.12}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// The selections Create Surface from Point Cloud makes the surface of,
/// and the one picked in its list.
#[derive(Debug, Clone, Default)]
pub struct CloudSelection {
    pub rows: Vec<CloudRow>,
    pub selected: Option<usize>,
}

impl CloudSelection {
    /// Every row's points; rows that overlap count (and give) theirs each
    /// (measured: the total is the rows' sum).
    pub fn points(&self) -> Vec<[f64; 3]> {
        self.rows.iter().flat_map(|r| r.kept.iter().copied()).collect()
    }
}

/// Create Surface.
#[derive(Debug, Clone)]
pub struct CreateSurfaceWindow {
    pub purpose: Purpose,
    pub kind: SurfaceKind,
    /// The types the list offers (only TIN for a detached surface).
    pub kinds: Vec<SurfaceKind>,
    pub layer: String,
    pub modifier: Modifier,
    pub modifier_value: String,
    /// Whether the layer was set by hand (it no longer follows the type).
    pub layer_set: bool,
    pub name: String,
    pub number_style: usize,
    pub start: u64,
    pub increment: u64,
    pub description: String,
    /// The drawing's surface styles by name.
    pub styles: Vec<(String, u64)>,
    pub style: usize,
    /// Render materials: ByLayer, ByBlock, then the drawing's materials.
    pub materials: Vec<(String, Option<u64>)>,
    pub material: usize,
    pub grid_x: String,
    pub grid_y: String,
    pub orientation: String,
    /// The drawing's surfaces for a volume surface's base and comparison.
    pub surfaces: Vec<(String, u64)>,
    pub base: Option<usize>,
    pub comparison: Option<usize>,
    pub cut: String,
    pub fill: String,
    pub layer_step: Option<ObjectLayerStep>,
    pub name_step: Option<NameStep>,
    /// Create Surface from Point Cloud's points and filter.
    pub cloud: CloudSelection,
    pub filter: CloudFilter,
    pub error: Option<String>,
}

/// Select Grading Group: the sites with their groups, the one picked and a
/// description.
#[derive(Debug, Clone)]
pub struct GradingGroupWindow {
    /// Site names and their groups (name, record).
    pub sites: Vec<(String, Vec<(String, u64)>)>,
    pub site: usize,
    pub group: usize,
    pub description: String,
    pub error: Option<String>,
}

/// Create Corridor Surfaces: the corridor's surfaces, each picked or not,
/// with its style and render material.
#[derive(Debug, Clone)]
pub struct CorridorSurfacesWindow {
    pub corridor: u64,
    pub corridor_name: String,
    /// Surface name, picked, style, render material, the surface entity.
    pub rows: Vec<(String, bool, String, String, u64)>,
    /// The drawing's surface styles and render materials, for the lists.
    pub styles: Vec<String>,
    pub materials: Vec<String>,
    /// The rows shown: only the picked ones, and those whose name holds
    /// `search` (any case).
    pub only_picked: bool,
    pub search: String,
    /// The list open: (row, 0 style / 1 material); row `usize::MAX` for the
    /// bulk bar.
    pub open_list: Option<(usize, u8)>,
}

/// The short name a material shows closed: its last two dotted parts
/// ("Sitework.Planting.Soil" -> "Planting.Soil").
pub fn material_short(name: &str) -> String {
    let parts: Vec<&str> = name.split('.').collect();
    parts[parts.len().saturating_sub(2)..].join(".")
}

/// Where Create Cropped Surface writes the new surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CropTarget {
    NewDrawing,
    OpenDrawing,
    ExistingDrawing,
}

impl CropTarget {
    pub const ALL: [CropTarget; 3] = [CropTarget::NewDrawing, CropTarget::OpenDrawing, CropTarget::ExistingDrawing];

    pub fn label(self) -> &'static str {
        match self {
            CropTarget::NewDrawing => "Create a new drawing",
            CropTarget::OpenDrawing => "Select an open drawing",
            CropTarget::ExistingDrawing => "Specify an existing drawing",
        }
    }
}

/// Create Cropped Surface.
#[derive(Debug, Clone)]
pub struct CropSurfaceWindow {
    /// The drawing's TIN surfaces by name.
    pub surfaces: Vec<(String, u64)>,
    pub source: Option<usize>,
    /// The crop area's outline and how it was given (Window, Polygon,
    /// Object).
    pub area: Option<(Vec<[f64; 2]>, &'static str)>,
    pub target: CropTarget,
    /// The template a new drawing starts from (the default new drawing
    /// when empty).
    pub template: String,
    pub existing_path: String,
    /// The other open drawings (name, tab) and the one picked.
    pub open: Vec<(String, usize)>,
    pub open_pick: usize,
    pub name: String,
    pub description: String,
    /// The target drawing's surface styles and layers, known once the
    /// drawing is (measured: the rows stay off until then).
    pub styles: Option<Vec<String>>,
    pub style: String,
    /// The target drawing's layers (once known) and the source drawing's,
    /// for the Layer Selection step.
    pub layers: Option<Vec<LayerRow>>,
    pub source_layers: Vec<LayerRow>,
    pub layer: String,
    /// Layer Selection, open; the list shows the source drawing's layers
    /// when `layer_from_source`.
    pub layer_list: Option<LayerList>,
    pub layer_from_source: bool,
    /// The source drawing's name (the layer source chooser).
    pub source_name: String,
    pub error: Option<String>,
}

impl CropSurfaceWindow {
    /// OK is offered once the surface, the area and the drawing are given.
    pub fn ready(&self) -> bool {
        self.source.is_some()
            && self.area.is_some()
            && !self.name.trim().is_empty()
            && match self.target {
                CropTarget::NewDrawing => true,
                CropTarget::OpenDrawing => !self.open.is_empty(),
                CropTarget::ExistingDrawing => !self.existing_path.trim().is_empty(),
            }
    }
}

#[derive(Debug, Clone)]
pub enum SurfaceDialogMsg {
    Kind(SurfaceKind),
    Filter(CloudFilter),
    /// A point cloud selection's row picked, its distance typed, a cloud or
    /// an area added, the picked row removed.
    CloudRowPick(usize),
    CloudDistance(usize, String),
    CloudAddCloud,
    CloudAddArea,
    CloudRemove,
    /// The DEM file picked for Create Surface from DEM.
    DemFile(String),
    Description(String),
    Style(String),
    Material(String),
    GridX(String),
    GridY(String),
    Orientation(String),
    Base(String),
    Comparison(String),
    Cut(String),
    Fill(String),
    Ok,
    // Object Layer
    OpenLayer,
    LayerModifier(Modifier),
    LayerValue(String),
    LayerOk,
    LayerCancel,
    OpenLayerList,
    LayerPick(usize),
    LayerNewName(String),
    LayerNew,
    LayerListOk,
    LayerListCancel,
    // Name Template
    OpenName,
    NameText(String),
    InsertCounter,
    NumberStyle(usize),
    NameStart(String),
    NameIncrement(String),
    NameOk,
    NameCancel,
    // Select Grading Group
    GradingSite(String),
    GradingGroup(String),
    GradingDescription(String),
    GradingOk,
    // Create Corridor Surfaces
    CorridorPick(usize, bool),
    CorridorAll(bool),
    CorridorFilter(bool),
    CorridorSearch(String),
    CorridorStyle(usize, String),
    CorridorMaterial(usize, String),
    CorridorBulkStyle(String),
    CorridorBulkMaterial(String),
    CorridorList(Option<(usize, u8)>),
    CorridorOk,
    // Create Cropped Surface
    CropSource(String),
    CropArea,
    CropTarget(CropTarget),
    CropTemplate(String),
    CropBrowseNew,
    CropExistingPath(String),
    CropBrowseExisting,
    CropOpen(String),
    CropName(String),
    CropDescription(String),
    CropStyle(String),
    CropLayer(String),
    CropLayerOpen,
    CropLayerSource(bool),
    CropOk,
    /// The new drawing is open: the cropped surface goes into it.
    CropIntoNew,
    DismissError,
    Help(&'static str),
}

fn msg(m: SurfaceDialogMsg) -> Message {
    Message::SurfaceDialog(m)
}

fn small(s: impl Into<String>) -> iced::widget::Text<'static> {
    text(s.into()).size(11)
}

fn labelled<'a>(label: String, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    row![small(label).style(muted_style).width(Length::Fixed(120.0)), content.into()].spacing(8).align_y(iced::Center).into()
}

/// [`field`] for a number read as `kind`: the box shows the check of the
/// shared number field.
fn number_field<'a>(
    value: &'a str,
    on: fn(String) -> SurfaceDialogMsg,
    kind: crate::entities::entry::EntryKind,
) -> Element<'a, Message> {
    crate::ui::style::panel_look::number_checked(
        text_input("", value)
            .size(11)
            .padding([4, 8])
            .width(Fill)
            .on_input(move |s| msg(on(s))),
        value,
        kind,
        field_style,
    )
}

fn field<'a>(value: &'a str, on: Option<fn(String) -> SurfaceDialogMsg>) -> Element<'a, Message> {
    let mut input = text_input("", value).size(11).padding([4, 8]).width(Fill).style(field_style);
    if let Some(on) = on {
        input = input.on_input(move |s| msg(on(s)));
    }
    input.into()
}

fn more_maybe<'a>(m: Option<SurfaceDialogMsg>) -> Element<'a, Message> {
    button(text("…").size(11)).on_press_maybe(m.map(msg)).style(button_style(false)).padding([3, 9]).into()
}

fn more<'a>(m: SurfaceDialogMsg) -> Element<'a, Message> {
    button(text("…").size(11)).on_press(msg(m)).style(button_style(false)).padding([3, 9]).into()
}

fn choice<'a>(current: String, options: Vec<String>, on: fn(String) -> SurfaceDialogMsg) -> Element<'a, Message> {
    pick_list(Some(current), options, |s: &String| s.clone()).on_select(move |s| msg(on(s))).text_size(11).padding([4, 8]).width(Fill).into()
}

fn error_band<'a>(error: &Option<String>) -> Option<Element<'a, Message>> {
    let error = error.clone()?;
    Some(
        container(
            row![
                small(error),
                Space::new().width(Fill),
                button(crate::ui::icons::themed(crate::ui::icons::CLOSE, 10.0)).on_press(msg(SurfaceDialogMsg::DismissError)).style(button_style(false)).padding([1, 6]),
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

fn footer<'a>(help: &'static str, cancel: Message, ok: Option<Message>) -> Element<'a, Message> {
    row![
        button(text("?").size(12)).on_press(msg(SurfaceDialogMsg::Help(help))).style(button_style(false)).padding([5, 11]),
        Space::new().width(Fill),
        dialog_button(t!("Cancel"), cancel, false),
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
fn heading<'a>(title: String, line: String) -> Element<'a, Message> {
    let badge = container(crate::ui::icons::themed_primary(crate::ui::icons::MESH, 18.0))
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

/// One choice out of a few, as joined buttons (`None` = shown but not
/// offered).
fn segmented<'a>(options: Vec<(String, bool, Option<Message>)>) -> Element<'a, Message> {
    let buttons: Vec<Element<'a, Message>> = options
        .into_iter()
        .map(|(label, on, m)| {
            button(text(label).size(11).width(Fill).align_x(iced::Center))
                .on_press_maybe(m)
                .style(button_style(on))
                .padding([5, 6])
                .width(Fill)
                .into()
        })
        .collect();
    container(iced::widget::Row::with_children(buttons).spacing(2))
        .padding(2)
        .width(Fill)
        .style(crate::ui::window::pdf_dialogs::well_style)
        .into()
}

/// The selections, each with its points, share and distance; buttons add a
/// cloud or an area and remove the picked row; the total under them.
fn cloud_rows<'a>(selection: &'a CloudSelection) -> Element<'a, Message> {
    let tool = |label: String, m: Option<SurfaceDialogMsg>| button(small(label)).on_press_maybe(m.map(msg)).style(button_style(false)).padding([4, 10]);
    let tools = row![
        tool(t!("Add point cloud").into_owned(), Some(SurfaceDialogMsg::CloudAddCloud)),
        tool(t!("Add area").into_owned(), Some(SurfaceDialogMsg::CloudAddArea)),
        tool(t!("Remove").into_owned(), selection.selected.map(|_| SurfaceDialogMsg::CloudRemove)),
    ]
    .spacing(6);
    let mut rows = column![row![
        small(t!("Selection").into_owned()).width(95),
        small(t!("Point Cloud Name").into_owned()).width(Fill),
        small(t!("Points Selected").into_owned()).width(80),
        small(t!("Percentage to Import").into_owned()).width(115),
        small(t!("Distance Between Points").into_owned()).width(110),
    ]
    .spacing(8)]
    .spacing(4);
    for (k, r) in selection.rows.iter().enumerate() {
        // The whole name, wrapped within its column so it never runs into
        // the point count.
        let name = match r.cloud.is_empty() {
            true => String::new(),
            false => format!("<{}>", r.cloud),
        };
        let line = row![
            small(t!(r.area.label()).into_owned()).width(95),
            small(name).width(Fill).wrapping(iced::widget::text::Wrapping::WordOrGlyph),
            small(r.kept.len().to_string()).width(80),
            small(format!("{}%", r.percentage())).width(115),
        ]
        .spacing(8)
        .align_y(iced::Center);
        let picked = selection.selected == Some(k);
        rows = rows.push(
            row![
                button(line).on_press(msg(SurfaceDialogMsg::CloudRowPick(k))).style(button_style(picked)).padding([2, 4]).width(Fill),
                crate::ui::style::panel_look::number_checked(
                    text_input("", &r.distance)
                        .size(11)
                        .padding([3, 6])
                        .width(110)
                        .on_input(move |s| msg(SurfaceDialogMsg::CloudDistance(k, s))),
                    &r.distance,
                    crate::entities::entry::LENGTH,
                    field_style,
                ),
            ]
            .spacing(8)
            .align_y(iced::Center),
        );
    }
    let total: usize = selection.rows.iter().map(|r| r.kept.len()).sum();
    column![tools, rows, small(format!("{} {total}", t!("Total number of points selected:")))].spacing(8).into()
}

/// The filters: no filter, or the ground points of clouds that have
/// classes (POINTCLOUDCLASSIFY).
// ponytail: planar average and kriging remove points under the surface by
// rules not worked out yet; offer them once they are.
fn cloud_filter<'a>(current: CloudFilter, classes: bool) -> Element<'a, Message> {
    segmented(vec![
        (t!("Planar average").into_owned(), current == CloudFilter::PlanarAverage, None),
        (t!("Kriging interpolation").into_owned(), current == CloudFilter::Kriging, None),
        (t!("Ground points only").into_owned(), current == CloudFilter::Ground, classes.then(|| msg(SurfaceDialogMsg::Filter(CloudFilter::Ground)))),
        (t!("No filter").into_owned(), current == CloudFilter::None, Some(msg(SurfaceDialogMsg::Filter(CloudFilter::None)))),
    ])
}

pub fn view_create<'a>(state: &'a CreateSurfaceWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    if let Some(step) = &state.layer_step {
        return match &step.list {
            Some(list) => view_layer_list(list, sizing),
            None => view_object_layer(step, sizing),
        };
    }
    if let Some(step) = &state.name_step {
        return view_name(step, sizing);
    }
    let kinds = segmented(
        SurfaceKind::ALL
            .into_iter()
            .filter(|k| state.kinds.contains(k))
            .map(|k| (t!(k.label()).into_owned(), k == state.kind, Some(msg(SurfaceDialogMsg::Kind(k)))))
            .collect(),
    );
    let cloud = state.purpose == Purpose::PointCloud;
    let mut layer = row![container(small(state.layer.clone())).padding([4, 8]).width(Fill).style(crate::ui::window::pdf_dialogs::well_style)]
        .spacing(6)
        .align_y(iced::Center);
    // Measured: the point cloud surface's layer is shown, not picked.
    if !cloud {
        layer = layer.push(button(crate::ui::icons::themed(LAYER_ICON, 13.0)).on_press(msg(SurfaceDialogMsg::OpenLayer)).style(button_style(false)).padding([3, 7]));
    }
    let style = state.styles.get(state.style).map(|s| s.0.clone()).unwrap_or_default();
    let material = state.materials.get(state.material).map(|m| t!(m.0.as_str()).into_owned()).unwrap_or_default();
    let information = column![
        labelled(t!("Name").into_owned(), row![field(&state.name, None), more(SurfaceDialogMsg::OpenName)].spacing(6).align_y(iced::Center)),
        labelled(t!("Description").into_owned(), field(&state.description, Some(SurfaceDialogMsg::Description))),
        labelled(t!("Style").into_owned(), choice(style, state.styles.iter().map(|s| s.0.clone()).collect(), SurfaceDialogMsg::Style)),
        labelled(
            t!("Render Material").into_owned(),
            choice(material, state.materials.iter().map(|m| t!(m.0.as_str()).into_owned()).collect(), SurfaceDialogMsg::Material),
        ),
    ]
    .spacing(6);
    let mut body = match cloud {
        true => column![
            heading(t!("Create TIN Surface from Point Cloud").into_owned(), t!("The surface is made of the points the picked area holds.").into_owned()),
            card(t!("Surface layer").into_owned(), layer),
            card(t!("Information").into_owned(), information),
            card(t!("Point Cloud Selection").into_owned(), cloud_rows(&state.cloud)),
            card(t!("Non-Ground Point Filtering").into_owned(), cloud_filter(state.filter, state.cloud.rows.iter().any(|r| r.classes.is_some()))),
        ],
        false => column![
            heading(t!("Create Surface").into_owned(), t!("Selecting OK will create a new surface.").into_owned()),
            card(t!("Type").into_owned(), kinds),
            card(t!("Surface layer").into_owned(), layer),
            card(t!("Information").into_owned(), information),
        ],
    }
    .spacing(10);
    if state.kind.is_grid() {
        body = body.push(card(
            t!("Grid parameters").into_owned(),
            column![
                labelled(
                    t!("Grid X-spacing").into_owned(),
                    number_field(
                        &state.grid_x,
                        SurfaceDialogMsg::GridX,
                        crate::entities::entry::LENGTH
                    )
                ),
                labelled(
                    t!("Grid Y-spacing").into_owned(),
                    number_field(
                        &state.grid_y,
                        SurfaceDialogMsg::GridY,
                        crate::entities::entry::LENGTH
                    )
                ),
                labelled(
                    t!("Orientation").into_owned(),
                    number_field(
                        &state.orientation,
                        SurfaceDialogMsg::Orientation,
                        crate::entities::entry::EntryKind::Angle
                    )
                ),
            ]
            .spacing(6),
        ));
    }
    if state.kind.is_volume() {
        let names: Vec<String> = state.surfaces.iter().map(|s| s.0.clone()).collect();
        let picked = |k: Option<usize>, placeholder: &str| k.and_then(|k| state.surfaces.get(k)).map_or_else(|| t!(placeholder).into_owned(), |s| s.0.clone());
        body = body.push(card(
            t!("Volume surfaces").into_owned(),
            column![
                labelled(
                    t!("Base Surface").into_owned(),
                    choice(
                        picked(state.base, "<Base Surface>"),
                        names.clone(),
                        SurfaceDialogMsg::Base
                    )
                ),
                labelled(
                    t!("Comparison Surface").into_owned(),
                    choice(
                        picked(state.comparison, "<Comparison Surface>"),
                        names,
                        SurfaceDialogMsg::Comparison
                    )
                ),
                labelled(
                    t!("Cut Factor").into_owned(),
                    number_field(
                        &state.cut,
                        SurfaceDialogMsg::Cut,
                        crate::entities::entry::EntryKind::Scalar
                    )
                ),
                labelled(
                    t!("Fill Factor").into_owned(),
                    number_field(
                        &state.fill,
                        SurfaceDialogMsg::Fill,
                        crate::entities::entry::EntryKind::Scalar
                    )
                ),
            ]
            .spacing(6),
        ));
    }
    if let Some(band) = error_band(&state.error) {
        body = body.push(band);
    }
    column![
        scrollable(body).height(Fill),
        footer("create", Message::CloseModal, Some(msg(SurfaceDialogMsg::Ok))),
    ]
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .into()
}

pub fn view_object_layer<'a>(step: &'a ObjectLayerStep, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    let base = row![
        container(small(step.base.clone())).padding([4, 8]).width(Fill).style(crate::ui::window::pdf_dialogs::well_style),
        button(crate::ui::icons::themed(LAYER_ICON, 13.0)).on_press(msg(SurfaceDialogMsg::OpenLayerList)).style(button_style(false)).padding([3, 7]),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let modifiers = segmented(
        Modifier::ALL
            .into_iter()
            .map(|m| (t!(m.label()).into_owned(), m == step.modifier, Some(msg(SurfaceDialogMsg::LayerModifier(m)))))
            .collect(),
    );
    let value = text_input("", &step.value).size(11).padding([4, 8]).width(Fill).style(field_style);
    let value: Element<'a, Message> = if step.modifier == Modifier::None { value.into() } else { value.on_input(|s| msg(SurfaceDialogMsg::LayerValue(s))).into() };
    let preview = object_layer(&step.base, step.modifier, &step.value);
    column![
        heading(t!("Object Layer").into_owned(), t!("An asterisk in the modifier value stands for the object's name.").into_owned()),
        card(t!("Base layer name").into_owned(), base),
        card(
            t!("Modifier").into_owned(),
            column![modifiers, labelled(t!("Modifier value").into_owned(), value)].spacing(8),
        ),
        card(t!("Preview").into_owned(), small(preview)),
        Space::new().height(Fill),
        footer("layer", msg(SurfaceDialogMsg::LayerCancel), Some(msg(SurfaceDialogMsg::LayerOk))),
    ]
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .into()
}

pub fn view_layer_list<'a>(list: &'a LayerList, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    layer_list_view(list, None, sizing)
}

/// Layer Selection: the layers (one picked), a new layer's name, and
/// above them, when given, the layer source chooser.
fn layer_list_view<'a>(list: &'a LayerList, source: Option<Element<'a, Message>>, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    let cols = |cells: Vec<Element<'a, Message>>| {
        let widths = [3, 2, 2, 2, 2, 1];
        iced::widget::Row::with_children(cells.into_iter().zip(widths).map(|(c, w)| container(c).width(Length::FillPortion(w)).into()).collect::<Vec<_>>()).spacing(8).align_y(iced::Center)
    };
    let heads = ["Layer", "Color", "Linetype", "Lineweight", "Plot style", "Plot"];
    let mut rows = column![container(cols(heads.iter().map(|h| small(t!(*h).into_owned()).style(muted_style).into()).collect())).padding([0, 10])].spacing(2);
    for (k, (name, color, columns)) in list.layers.iter().enumerate() {
        let color = *color;
        let swatch = container(Space::new().width(10).height(10)).style(move |_: &Theme| container::Style {
            background: Some(Background::Color(color)),
            border: Border { radius: 2.0.into(), width: 1.0, color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.4) },
            ..Default::default()
        });
        rows = rows.push(
            button({
                let mut cells: Vec<Element<'a, Message>> = vec![small(name.clone()).into(), row![swatch, small(t!(columns[0].as_str()).into_owned())].spacing(6).align_y(iced::Center).into()];
                cells.extend(columns[1..].iter().map(|c| small(t!(c.as_str()).into_owned()).into()));
                cols(cells)
            })
                .on_press(msg(SurfaceDialogMsg::LayerPick(k)))
                .style(button_style(k == list.picked))
                .padding([4, 10])
                .width(Fill),
        );
    }
    let new = row![
        text_input(&t!("New layer name"), &list.new_name).size(11).padding([4, 8]).width(Fill).style(field_style).on_input(|s| msg(SurfaceDialogMsg::LayerNewName(s))),
        button(small(t!("New").into_owned())).on_press(msg(SurfaceDialogMsg::LayerNew)).style(button_style(false)).padding([4, 10]),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let line = match source {
        Some(_) => t!("The layers of the drawing picked below."),
        None => t!("The layers of the current drawing."),
    };
    let mut body = column![heading(t!("Layer Selection").into_owned(), line.into_owned())].spacing(10);
    if let Some(source) = source {
        body = body.push(source);
    }
    body.push(card(t!("Layers").into_owned(), scrollable(rows).height(Fill)))
        .push(new)
        .push(footer("layers", msg(SurfaceDialogMsg::LayerListCancel), Some(msg(SurfaceDialogMsg::LayerListOk))))
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .height(Fill)
    .into()
}

pub fn view_name<'a>(step: &'a NameStep, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    let fields = row![
        container(small(t!("Next Counter").into_owned())).padding([4, 8]).width(Fill).style(crate::ui::window::pdf_dialogs::well_style),
        button(small(t!("Insert").into_owned())).on_press(msg(SurfaceDialogMsg::InsertCounter)).style(button_style(false)).padding([4, 10]),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let style = NUMBER_STYLES.get(step.style).copied().unwrap_or(NUMBER_STYLES[0]).to_string();
    let styles: Vec<String> = NUMBER_STYLES.iter().map(|s| s.to_string()).collect();
    let counter = column![
        labelled(
            t!("Number style").into_owned(),
            pick_list(Some(style), styles, |s: &String| s.clone())
                .on_select(|s: String| msg(SurfaceDialogMsg::NumberStyle(NUMBER_STYLES.iter().position(|n| *n == s).unwrap_or(0))))
                .text_size(11)
                .padding([4, 8])
                .width(Fill),
        ),
        labelled(
            t!("Starting number").into_owned(),
            number_field(
                &step.start,
                SurfaceDialogMsg::NameStart,
                crate::entities::entry::EntryKind::Count
            )
        ),
        labelled(
            t!("Increment value").into_owned(),
            number_field(
                &step.increment,
                SurfaceDialogMsg::NameIncrement,
                crate::entities::entry::EntryKind::Count
            )
        ),
    ]
    .spacing(6);
    column![
        heading(t!("Name Template").into_owned(), t!("Property fields fill the name when the surface is made.").into_owned()),
        card(t!("Property fields").into_owned(), fields),
        card(t!("Name").into_owned(), field(&step.text, Some(SurfaceDialogMsg::NameText))),
        card(t!("Incremental number format").into_owned(), counter),
        Space::new().height(Fill),
        footer("name", msg(SurfaceDialogMsg::NameCancel), Some(msg(SurfaceDialogMsg::NameOk))),
    ]
    .spacing(10)
    .padding([10, 12])
    .width(sizing.width)
    .into()
}

pub fn view_grading<'a>(state: &'a GradingGroupWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    let sites: Vec<String> = state.sites.iter().map(|s| s.0.clone()).collect();
    let site = state.sites.get(state.site);
    let groups: Vec<String> = site.map(|s| s.1.iter().map(|g| g.0.clone()).collect()).unwrap_or_default();
    let group = site.and_then(|s| s.1.get(state.group)).map(|g| g.0.clone()).unwrap_or_default();
    let mut body = column![
        heading(t!("Select Grading Group").into_owned(), t!("The surface keeps a copy of the group's surface.").into_owned()),
        card(
            t!("Grading group").into_owned(),
            column![
                labelled(t!("Site name").into_owned(), choice(site.map(|s| s.0.clone()).unwrap_or_default(), sites, SurfaceDialogMsg::GradingSite)),
                labelled(t!("Group name").into_owned(), choice(group, groups, SurfaceDialogMsg::GradingGroup)),
            ]
            .spacing(6),
        ),
        card(
            t!("Description").into_owned(),
            text_input("", &state.description).size(11).padding([4, 8]).width(Fill).style(field_style).on_input(|s| msg(SurfaceDialogMsg::GradingDescription(s))),
        ),
    ]
    .spacing(10);
    if let Some(band) = error_band(&state.error) {
        body = body.push(band);
    }
    column![body, Space::new().height(Fill), footer("grading", Message::CloseModal, Some(msg(SurfaceDialogMsg::GradingOk)))]
        .spacing(10)
        .padding([10, 12])
        .width(sizing.width)
        .into()
}

pub fn view_crop<'a>(state: &'a CropSurfaceWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    if let Some(list) = &state.layer_list {
        let target = match state.target {
            CropTarget::NewDrawing => t!("New drawing").into_owned(),
            _ => t!("Target drawing").into_owned(),
        };
        let source = segmented(vec![
            (state.source_name.clone(), state.layer_from_source, Some(msg(SurfaceDialogMsg::CropLayerSource(true)))),
            (target, !state.layer_from_source, Some(msg(SurfaceDialogMsg::CropLayerSource(false)))),
        ]);
        return layer_list_view(list, Some(labelled(t!("Layer source").into_owned(), source)), sizing);
    }
    let names: Vec<String> = state.surfaces.iter().map(|s| s.0.clone()).collect();
    let source = state.source.and_then(|k| state.surfaces.get(k)).map_or_else(|| t!("<Selected surface>").into_owned(), |s| s.0.clone());
    let area = state.area.as_ref().map_or_else(|| t!("<Selection method>").into_owned(), |a| t!(a.1).into_owned());
    let crop = column![
        labelled(t!("Surface to crop").into_owned(), choice(source, names, SurfaceDialogMsg::CropSource)),
        labelled(
            t!("Crop area").into_owned(),
            row![container(small(area)).padding([4, 8]).width(Fill).style(crate::ui::window::pdf_dialogs::well_style), more(SurfaceDialogMsg::CropArea)].spacing(6).align_y(iced::Center),
        ),
    ]
    .spacing(6);
    let targets = segmented(CropTarget::ALL.into_iter().map(|t| (t!(t.label()).into_owned(), t == state.target, Some(msg(SurfaceDialogMsg::CropTarget(t))))).collect());
    let place: Element<'a, Message> = match state.target {
        CropTarget::NewDrawing => labelled(
            t!("Template").into_owned(),
            row![
                text_input(&t!("<Create a new drawing>"), &state.template).size(11).padding([4, 8]).width(Fill).style(field_style).on_input(|s| msg(SurfaceDialogMsg::CropTemplate(s))),
                more(SurfaceDialogMsg::CropBrowseNew)
            ]
            .spacing(6)
            .align_y(iced::Center),
        ),
        CropTarget::ExistingDrawing => labelled(
            t!("Existing drawing").into_owned(),
            row![field(&state.existing_path, Some(SurfaceDialogMsg::CropExistingPath)), more(SurfaceDialogMsg::CropBrowseExisting)].spacing(6).align_y(iced::Center),
        ),
        CropTarget::OpenDrawing => labelled(
            t!("Open drawing").into_owned(),
            choice(
                state.open.get(state.open_pick).map(|o| o.0.clone()).unwrap_or_default(),
                state.open.iter().map(|o| o.0.clone()).collect(),
                SurfaceDialogMsg::CropOpen,
            ),
        ),
    };
    let new = column![
        targets,
        place,
        labelled(t!("New surface name").into_owned(), field(&state.name, Some(SurfaceDialogMsg::CropName))),
        labelled(t!("New surface description").into_owned(), field(&state.description, Some(SurfaceDialogMsg::CropDescription))),
        labelled(
            t!("Surface Style").into_owned(),
            match &state.styles {
                Some(styles) => choice(state.style.clone(), styles.clone(), SurfaceDialogMsg::CropStyle),
                None => field(&state.style, None),
            },
        ),
        labelled(
            t!("Layer").into_owned(),
            row![field(&state.layer, None), more_maybe(state.layers.is_some().then_some(SurfaceDialogMsg::CropLayerOpen))].spacing(6).align_y(iced::Center),
        ),
    ]
    .spacing(8);
    let mut body = column![
        heading(t!("Create Cropped Surface").into_owned(), t!("Selecting OK will create a new surface in the specified drawing.").into_owned()),
        card(t!("Type").into_owned(), segmented(vec![(t!("TIN surface").into_owned(), true, None)])),
        card(t!("Crop Information").into_owned(), crop),
        card(t!("New Surface").into_owned(), new),
    ]
    .spacing(10);
    if let Some(band) = error_band(&state.error) {
        body = body.push(band);
    }
    column![scrollable(body).height(Fill), footer("crop", Message::CloseModal, state.ready().then(|| msg(SurfaceDialogMsg::CropOk)))]
        .spacing(10)
        .padding([10, 12])
        .width(sizing.width)
        .into()
}

/// One of the corridor window's lists: the kit's choice field showing
/// `shown`, its options the full names.
fn corridor_select<'a>(state: &CorridorSurfacesWindow, key: (usize, u8), shown: String, current: Option<&str>, options: &[String], make: impl Fn(String) -> SurfaceDialogMsg) -> Element<'a, Message> {
    use crate::ui::kit;
    let open = state.open_list == Some(key);
    let toggle = msg(SurfaceDialogMsg::CorridorList(if open { None } else { Some(key) }));
    let width = kit::dropdown_width(options.iter().map(|o| o.as_str()), 160.0);
    let selected = current.and_then(|c| options.iter().position(|o| o == c));
    let rows = options.iter().map(|o| kit::dropdown_option(o.clone(), o.clone(), msg(make(o.clone())), Some(o.as_str()) == current)).collect();
    let list = crate::ui::dropdown_list::DropdownList::new(rows)
        .selected(selected)
        .select_first_by_default(selected.is_some())
        .on_escape(msg(SurfaceDialogMsg::CorridorList(None)));
    kit::form::select(shown, open, toggle, list, width, false)
}

pub fn view_corridor<'a>(state: &'a CorridorSurfacesWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    use crate::ui::kit;
    let total = state.rows.len();
    let picked = state.rows.iter().filter(|r| r.1).count();
    let search = state.search.to_lowercase();
    let filter = segmented(vec![
        (crate::tf!("All ({})", total).into_owned(), !state.only_picked, Some(msg(SurfaceDialogMsg::CorridorFilter(false)))),
        (crate::tf!("Selected ({})", picked).into_owned(), state.only_picked, Some(msg(SurfaceDialogMsg::CorridorFilter(true)))),
    ]);
    let top = row![
        container(filter).width(Length::Fixed(190.0)),
        text_input(&t!("Search surfaces…"), &state.search).size(11).padding([5, 8]).width(Fill).style(field_style).on_input(|s| msg(SurfaceDialogMsg::CorridorSearch(s))),
    ]
    .spacing(8)
    .align_y(iced::Center);
    // The bulk bar: what is picked here applies to the checked rows only.
    let bulk = container(
        row![
            small(crate::tf!("For {} selected:", picked).into_owned()),
            container(corridor_select(state, (usize::MAX, 0), t!("Change style").into_owned(), None, &state.styles, SurfaceDialogMsg::CorridorBulkStyle)).width(Length::Fixed(170.0)),
            container(corridor_select(state, (usize::MAX, 1), t!("Change material").into_owned(), None, &state.materials, SurfaceDialogMsg::CorridorBulkMaterial)).width(Length::Fixed(170.0)),
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .padding([6, 10])
    .width(Fill)
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(theme.palette().primary.base.color.scale_alpha(0.13))),
        border: Border { radius: 6.0.into(), width: 1.0, color: theme.palette().primary.base.color },
        ..Default::default()
    });
    // The header box: all, some (a dash) or none; from some or none a press
    // checks them all, from all it clears them.
    let head_state = match picked {
        0 => Some(false),
        n if n == total => Some(true),
        _ => None,
    };
    let head = row![
        kit::form::tri_check(head_state, msg(SurfaceDialogMsg::CorridorAll(head_state != Some(true)))),
        small(t!("Surface").into_owned()).style(muted_style).width(Length::FillPortion(4)),
        small(t!("Surface Style").into_owned()).style(muted_style).width(Length::FillPortion(3)),
        small(t!("Render Material").into_owned()).style(muted_style).width(Length::FillPortion(3)),
    ]
    .spacing(10)
    .align_y(iced::Center);
    let mut rows = column![head].spacing(4);
    for (k, (name, on, style, material, _)) in state.rows.iter().enumerate() {
        let on = *on;
        if (state.only_picked && !on) || (!search.is_empty() && !name.to_lowercase().contains(&search)) {
            continue;
        }
        let mut title = text(name.clone()).size(12);
        if !on {
            title = title.style(muted_style);
        }
        let style_list = corridor_select(state, (k, 0), style.clone(), Some(style), &state.styles, move |s| SurfaceDialogMsg::CorridorStyle(k, s));
        let material_list = corridor_select(state, (k, 1), material_short(material), Some(material), &state.materials, move |s| SurfaceDialogMsg::CorridorMaterial(k, s));
        let line = row![
            kit::form::tri_check(Some(on), msg(SurfaceDialogMsg::CorridorPick(k, !on))),
            container(title).width(Length::FillPortion(4)),
            container(style_list).width(Length::FillPortion(3)),
            container(kit::tooltip(material_list, material.clone(), kit::TipPosition::Bottom)).width(Length::FillPortion(3)),
        ]
        .spacing(10)
        .align_y(iced::Center);
        let line = container(line).padding([4, 6]).width(Fill).style(move |theme: &Theme| container::Style {
            background: on.then(|| Background::Color(theme.palette().primary.base.color.scale_alpha(0.08))),
            border: Border { radius: 4.0.into(), ..Default::default() },
            ..Default::default()
        });
        // The row's tip gives the full material name too.
        rows = rows.push(kit::tooltip(line, format!("{name} · {material}"), kit::TipPosition::Top));
    }
    let bottom = row![
        button(text("?").size(12)).on_press(msg(SurfaceDialogMsg::Help("corridor"))).style(button_style(false)).padding([5, 11]),
        small(t!("The surfaces are copied without a link to the corridor.").into_owned()).style(muted_style),
        Space::new().width(Fill),
        dialog_button(t!("Cancel"), Message::CloseModal, false),
        crate::ui::style::form::dialog_button_styled_opt(
            crate::tf!("Create {} Surfaces", picked),
            crate::ui::style::form::on_enter_maybe(
                (picked > 0).then(|| msg(SurfaceDialogMsg::CorridorOk))
            ),
            button::primary
        ),
    ]
    .spacing(8)
    .align_y(iced::Center);
    let mut body = column![top].spacing(10);
    if picked > 0 {
        body = body.push(bulk);
    }
    body.push(container(scrollable(rows).height(Fill)).padding([8, 10]).width(Fill).height(Fill).style(crate::ui::window::pdf_dialogs::card_style))
        .push(bottom)
        .padding([10, 12])
        .width(sizing.width)
        .height(Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_layers_fill_their_fields() {
        assert_eq!(template_name("Surface<[Next Counter(CP)]>", 0, 1), "Surface1");
        assert_eq!(template_name("Surface<[Next Counter(CP)]>", 2, 7), "Surface007");
        assert_eq!(object_layer("C-TOPO", Modifier::Suffix, "-*"), "C-TOPO-*");
        assert_eq!(object_layer("C-TOPO", Modifier::Prefix, "-*"), "-*C-TOPO");
        assert_eq!(object_layer("C-TOPO", Modifier::None, "-*"), "C-TOPO");
    }
}
