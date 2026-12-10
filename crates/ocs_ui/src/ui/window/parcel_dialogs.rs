//! The windows of the Parcel menu: Create Parcels (from objects, and the
//! layout tools' own form), Create Right of Way, and the Parcel Layout
//! Tools pallet.

use iced::widget::{Space, button, column, container, pick_list, row, scrollable, text, text_input, tooltip};
use iced::{Background, Border, Element, Fill, Length, Theme};

use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button, field_style};
use crate::ui::window::pdf_dialogs::card;

/// Which command the Create Parcels window serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParcelForm {
    /// Create Parcel from Objects: the selected lines become lot lines.
    Objects,
    /// Create Parcels - Layout: the settings the layout tools draw with.
    Layout,
}

/// A name and the record behind it.
pub type Named = (String, u64);

/// Create Parcels - From objects / - Layout (measured fields and defaults).
#[derive(Debug, Clone)]
pub struct ParcelCreateWindow {
    pub form: ParcelForm,
    /// The drawing's sites, then the ones the window adds (made on OK).
    pub sites: Vec<String>,
    pub existing_sites: usize,
    pub site: usize,
    pub styles: Vec<Named>,
    pub style: usize,
    pub layers: Vec<String>,
    pub parcel_layer: String,
    pub segment_layer: String,
    pub area_labels: Vec<Named>,
    pub area_label: usize,
    pub line_labels: Vec<Named>,
    pub line_label: usize,
    pub curve_labels: Vec<Named>,
    pub curve_label: usize,
    pub auto_labels: bool,
    pub erase: bool,
    /// Whether Erase existing entities shows (picked objects, not
    /// objects inside references).
    pub erasable: bool,
    pub error: Option<String>,
    /// Site Properties of the site being added (shown over the window).
    pub site_props: Option<SitePropsWindow>,
    /// The settings of each site the window added (by name).
    pub site_setups: Vec<SitePropsWindow>,
    /// The style list whose button menu is open.
    pub style_menu: Option<StyleList>,
    /// A parcel style being made or edited (shown over the window).
    pub style_edit: Option<StyleEditWindow>,
    /// A marker style being copied or edited from the parcel style's
    /// Section page (shown over it; Information only).
    pub marker_edit: Option<StyleEditWindow>,
    /// Style Detail of a list (shown over the window).
    pub style_detail: Option<StyleDetailWindow>,
    /// The layer list open for the parcel (0) or segment (1) layer.
    pub layer_pick: Option<usize>,
}

/// The style lists of Create Parcels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleList {
    Parcel,
    Area,
    Line,
    Curve,
    /// The parcel segments marker style of the parcel style being edited.
    Marker,
}

/// What a style button's menu does (measured: Create New, Copy Current
/// Selection, Edit Current Selection, Pick from Drawing).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleAction {
    New,
    Copy,
    Edit,
    Pick,
}

/// A parcel style's Information while it is made or edited.
#[derive(Debug, Clone)]
pub struct StyleEditWindow {
    /// The style edited, or the one a new style copies.
    pub source: u64,
    pub editing: bool,
    pub name: String,
    pub description: Multiline,
    pub created_by: String,
    pub created: String,
    pub modified_by: String,
    pub modified: String,
    pub error: Option<String>,
    /// 0 Information, 1 Design, 2 Section, 3 Display, 4 Summary.
    pub tab: usize,
    /// The name the window's title shows: the one it opened with.
    pub title: String,
    /// The other settings, when the style's record reads.
    pub design: Option<StyleDesign>,
}

/// A parcel style's Design, Section and Display settings, as shown.
#[derive(Debug, Clone)]
pub struct StyleDesign {
    pub observe_fill: bool,
    pub fill_distance: String,
    pub name_template: String,
    /// The section's parcel segments marker style and the drawing's.
    pub marker: String,
    pub markers: Vec<String>,
    /// The Display page's view directions (a parcel style: plan, model,
    /// section; a marker style: plan, model, profile, section) and the one
    /// shown.
    pub views: Vec<&'static str>,
    pub view: usize,
    pub rows: Vec<Vec<StyleRow>>,
    pub hatch: Vec<Vec<StyleHatchRow>>,
    /// The Pattern cell's choices: "user single" first, then the pattern
    /// catalog.
    pub patterns: Vec<String>,
    /// A marker style's Marker page (`None` for a parcel style).
    pub shape: Option<MarkerDesign>,
    pub layers: Vec<String>,
    pub linetypes: Vec<String>,
    /// The marker styles' records, in `markers`' order (0 for No Markers).
    pub marker_handles: Vec<u64>,
    /// The "_No Markers" style record, when the drawing has one (its
    /// Information is the one Style Detail shows for No Markers).
    pub no_markers: u64,
    /// Whether the marker style's button menu is open.
    pub marker_menu: bool,
    /// Name Template over the Design page: the template and the property
    /// field Insert puts in it.
    pub template_edit: Option<(Multiline, usize)>,
}

/// A marker style's Marker page, as shown.
#[derive(Debug, Clone)]
pub struct MarkerDesign {
    /// 0 a point, 1 the custom marker, 2 a block, 3 a vertical line.
    pub marker_type: u8,
    /// The custom marker: 0 dot, 1 blank, 2 plus, 3 x, 4 vertical line.
    pub custom: u8,
    pub circle: bool,
    pub square: bool,
    pub block: String,
    pub blocks: Vec<String>,
    /// 0 drawing scale, 1 relative to the screen, 2 absolute units, 3 fixed scale.
    pub size_type: usize,
    pub size: String,
    pub fixed: [String; 3],
    pub rotation: String,
    /// 1 world coordinates, 2 the view.
    pub orientation: u8,
    /// The Summary page's "Leader stops at marker".
    pub leader_stops: bool,
    /// The drawing's length unit ("m" in a meter drawing), shown over the
    /// size in absolute units; a drawing scale size shows "mm" there.
    pub unit: &'static str,
}

/// An edit of the Marker page.
#[derive(Debug, Clone)]
pub enum MarkerEdit {
    Type(u8),
    Custom(u8),
    Circle(bool),
    Square(bool),
    Block(String),
    SizeType(usize),
    Size(String),
    Fixed(usize, String),
    Rotation(String),
    Orientation(u8),
    LeaderStops(bool),
}

/// The size options of a marker style, by their stored number.
pub const MARKER_SIZE_TYPES: [&str; 4] = ["Use drawing scale", "Use size relative to screen", "Use size in absolute units", "Use fixed scale"];
/// The order the Marker page lists them in (measured: drawing scale, fixed
/// scale, absolute units, relative to the screen).
pub const MARKER_SIZE_ORDER: [usize; 4] = [0, 3, 2, 1];

/// A component's display in one view direction.
#[derive(Debug, Clone)]
pub struct StyleRow {
    pub component: String,
    pub visible: bool,
    pub layer: String,
    pub color: String,
    pub linetype: String,
    pub scale: String,
    pub lineweight: String,
}

/// A hatch component's pattern and angle.
#[derive(Debug, Clone)]
pub struct StyleHatchRow {
    pub component: String,
    pub pattern: String,
    pub angle: String,
    pub scale: String,
}

/// An editable cell of a hatch row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HatchField {
    Pattern,
    Angle,
    Scale,
}

/// A field of a component row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleField {
    Layer,
    Color,
    Linetype,
    Scale,
    Lineweight,
}

/// The colors a component row offers.
pub const STYLE_COLORS: [&str; 9] = ["ByLayer", "ByBlock", "red", "yellow", "green", "cyan", "blue", "magenta", "white"];
/// The lineweights a component row offers.
pub const STYLE_LINEWEIGHTS: [&str; 27] = [
    "ByLayer", "ByBlock", "Default", "0.00 mm", "0.05 mm", "0.09 mm", "0.13 mm", "0.15 mm", "0.18 mm", "0.20 mm", "0.25 mm", "0.30 mm", "0.35 mm", "0.40 mm", "0.50 mm", "0.53 mm", "0.60 mm", "0.70 mm",
    "0.80 mm", "0.90 mm", "1.00 mm", "1.06 mm", "1.20 mm", "1.40 mm", "1.58 mm", "2.00 mm", "2.11 mm",
];

/// Style Detail: the Information of each style of a list.
#[derive(Debug, Clone)]
pub struct StyleDetailWindow {
    pub list: StyleList,
    pub names: Vec<String>,
    /// Description, created by, date created, last modified by, date
    /// modified.
    pub infos: Vec<[String; 5]>,
    pub current: usize,
    /// For a parcel style: its plan segment color and whether its area
    /// fill shows (the preview).
    pub previews: Vec<Option<((u8, u8, u8), bool)>>,
    /// 0 Information, 1 Preview.
    pub tab: usize,
}

/// A parcel style's preview: a square lot with one rounded corner, a road
/// band crossing it and a diagonal lot line (the sample the application
/// previews in), the lines in the style's segment color, the lot hatched
/// when its area fill shows.
fn style_preview<'a>(color: (u8, u8, u8), fill: bool) -> Element<'a, Message> {
    let (r, g, b) = color;
    let stroke = format!("rgb({r},{g},{b})");
    let hatch = if fill {
        format!(r#"<pattern id="h" width="8" height="8" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><line x1="0" y1="0" x2="0" y2="8" stroke="{stroke}" stroke-width="1" opacity="0.6"/></pattern>"#)
    } else {
        String::new()
    };
    let area = if fill { "url(#h)" } else { "none" };
    let doc = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 408 214"><rect width="408" height="214" fill="rgb(33,40,48)"/><defs>{hatch}</defs><g fill="none" stroke="{stroke}" stroke-width="1.4"><path d="M100 2 L308 2 L308 212 L150 212 Q100 212 100 162 Z" fill="{area}" stroke-width="1"/><path d="M100 2 C190 70 230 90 260 140 S300 205 308 210"/><path d="M100 57 C170 100 210 120 253 212"/><path d="M308 2 L216 90" stroke-width="1"/></g></svg>"#
    );
    iced::widget::svg(iced::widget::svg::Handle::from_memory(doc.into_bytes())).width(Fill).height(Length::Fixed(200.0)).into()
}

/// A marker style's Marker page: what draws the marker (a point, the
/// custom marker or a block), its size, rotation and orientation.
fn marker_page<'a>(m: &'a MarkerDesign) -> Element<'a, Message> {
    let edit = |e: MarkerEdit| msg(ParcelDialogMsg::MarkerPage(e));
    let segment = |label: &'static str, on: bool, e: MarkerEdit| -> Element<'a, Message> {
        button(small(t!(label).into_owned())).on_press(edit(e)).style(button_style(on)).padding([4, 10]).into()
    };
    let kind = row![
        segment("Point", m.marker_type == 0, MarkerEdit::Type(0)),
        segment("Custom marker", m.marker_type == 1, MarkerEdit::Type(1)),
        segment("Block", m.marker_type == 2, MarkerEdit::Type(2)),
    ]
    .spacing(4);
    let custom = m.marker_type == 1;
    let glyph = |k: u8| -> Element<'a, Message> {
        let d = match k {
            0 => r#"<circle cx="12" cy="12" r="1.5" fill="currentColor"/>"#,
            1 => "",
            2 => r#"<path d="M12 5v14M5 12h14" stroke="currentColor" stroke-width="1.5"/>"#,
            3 => r#"<path d="M7 7l10 10M17 7L7 17" stroke="currentColor" stroke-width="1.5"/>"#,
            _ => r#"<path d="M12 6v12" stroke="currentColor" stroke-width="1.5"/>"#,
        };
        let svg = iced::widget::svg(iced::widget::svg::Handle::from_memory(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" color="rgb(200,200,200)">{d}</svg>"#).into_bytes())).width(18).height(18);
        button(svg).on_press_maybe(custom.then(|| edit(MarkerEdit::Custom(k)))).style(button_style(m.custom == k && custom)).padding(4).into()
    };
    let glyphs = row![glyph(0), glyph(1), glyph(2), glyph(3), glyph(4)].spacing(4);
    let rings = row![
        iced::widget::checkbox(m.square).label(t!("Square").into_owned()).on_toggle_maybe(custom.then_some(|b| msg(ParcelDialogMsg::MarkerPage(MarkerEdit::Square(b))))).size(14).text_size(11),
        iced::widget::checkbox(m.circle).label(t!("Circle").into_owned()).on_toggle_maybe(custom.then_some(|b| msg(ParcelDialogMsg::MarkerPage(MarkerEdit::Circle(b))))).size(14).text_size(11),
    ]
    .spacing(14);
    let line = |label: String, content: Element<'a, Message>| -> Element<'a, Message> { row![small(label).width(Fill), content].spacing(8).align_y(iced::Center).into() };
    let block = pick_list(Some(m.block.clone()).filter(|b| !b.is_empty()), m.blocks.clone(), |s: &String| s.clone()).text_size(11).padding([4, 8]).width(Length::Fixed(200.0));
    let block: Element<'a, Message> = if m.marker_type == 2 { block.on_select(|s| msg(ParcelDialogMsg::MarkerPage(MarkerEdit::Block(s)))).into() } else { block.into() };
    let sizes: Vec<String> = MARKER_SIZE_ORDER.iter().map(|k| t!(MARKER_SIZE_TYPES[*k]).into_owned()).collect();
    let fixed = m.size_type == 3;
    let field = |v: &'a str, on: bool, f: fn(String) -> MarkerEdit| -> Element<'a, Message> {
        let i = text_input("", v).size(11).padding([4, 8]).width(Length::Fixed(90.0)).style(field_style);
        if on { i.on_input(move |s| msg(ParcelDialogMsg::MarkerPage(f(s)))).into() } else { i.into() }
    };
    let xyz = |k: usize| -> Element<'a, Message> {
        let i = text_input("", &m.fixed[k]).size(11).padding([4, 8]).width(Length::Fixed(56.0)).style(field_style);
        if fixed { i.on_input(move |s| msg(ParcelDialogMsg::MarkerPage(MarkerEdit::Fixed(k, s)))).into() } else { i.into() }
    };
    column![
        card(t!("Marker").into_owned(), column![kind, line(t!("Custom marker style").into_owned(), column![glyphs, rings].spacing(6).into()), line(t!("Block").into_owned(), block)].spacing(8)),
        card(
            t!("Size").into_owned(),
            column![
                line(t!("Options").into_owned(), pick_list(Some(t!(MARKER_SIZE_TYPES[m.size_type.min(3)]).into_owned()), sizes.clone(), |s: &String| s.clone()).on_select(move |s| msg(ParcelDialogMsg::MarkerPage(MarkerEdit::SizeType(sizes.iter().position(|v| *v == s).map_or(0, |k| MARKER_SIZE_ORDER[k]))))).text_size(11).padding([4, 8]).width(Length::Fixed(200.0)).into()),
                line(t!("Size").into_owned(), row![small(match m.size_type { 0 if m.unit == "m" => "mm", 2 => m.unit, _ => "" }).style(muted_style), field(&m.size, !fixed, MarkerEdit::Size)].spacing(6).align_y(iced::Center).into()),
                column![small(t!("Fixed Scale").into_owned()), row![Space::new().width(Fill), small("X"), xyz(0), small("Y"), xyz(1), small("Z"), xyz(2)].spacing(6).align_y(iced::Center)].spacing(4),
            ]
            .spacing(8),
        ),
        card(
            t!("Orientation").into_owned(),
            column![
                line(t!("Marker rotation angle").into_owned(), field(&m.rotation, true, MarkerEdit::Rotation)),
                column![
                    segment("Orient marker to world coordinates", m.orientation != 2, MarkerEdit::Orientation(1)),
                    segment("Orient marker to view", m.orientation == 2, MarkerEdit::Orientation(2)),
                ]
                .spacing(4),
            ]
            .spacing(8),
        ),
    ]
    .spacing(10)
    .into()
}

/// A marker style's preview: markers along a polyline that rises gently
/// and falls (the sample the application previews in).
fn marker_preview<'a>() -> Element<'a, Message> {
    let path = [(0.0, 92.0), (60.0, 88.0), (120.0, 84.0), (190.0, 80.0), (240.0, 95.0), (300.0, 112.0), (360.0, 126.0), (400.0, 132.0)];
    let mut marks = String::new();
    for w in path.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        for k in 0..4 {
            let t = f64::from(k) / 4.0;
            let (x, y) = (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
            marks.push_str(&format!(r#"<path d="M{} {} h6 M{} {} v6" />"#, x - 3.0, y, x, y - 3.0));
        }
    }
    let line: String = path.iter().map(|(x, y)| format!("{x},{y}")).collect::<Vec<_>>().join(" ");
    let doc = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 214"><rect width="400" height="214" fill="rgb(33,40,48)"/><polyline points="{line}" fill="none" stroke="rgb(90,110,140)" stroke-width="1"/><g stroke="rgb(60,90,255)" stroke-width="1.4">{marks}</g></svg>"#
    );
    iced::widget::svg(iced::widget::svg::Handle::from_memory(doc.into_bytes())).width(Fill).height(Length::Fixed(200.0)).into()
}

/// Renumber/Rename Parcels (the Renumber part; measured defaults: the
/// site's next manual counter, increment 1).
#[derive(Debug, Clone)]
pub struct RenumberWindow {
    pub sites: Vec<String>,
    pub site: usize,
    pub start: String,
    pub increment: String,
    /// Only the site row (the tool's Site option).
    pub site_only: bool,
    pub error: Option<String>,
    /// Rename instead of renumber.
    pub rename: bool,
    /// Renumbering, the names go back to the parcel style's template.
    pub renumber_template: bool,
    /// Renaming, the names come from the parcel style's template (else
    /// from `name`).
    pub rename_template: bool,
    /// The name with `<[Next Counter]>` where the counter goes.
    pub name: String,
    /// Digits of the counter (1 to 5).
    pub digits: usize,
    pub name_start: String,
    pub name_increment: String,
    /// The property field the Insert button puts in the name.
    pub field: usize,
}

/// The property fields a parcel style's name template takes (measured:
/// the counter is not one of them).
/// The Name Template window's name field (focused when the window opens).
pub const TEMPLATE_NAME_ID: &str = "parcel-template-name";

pub const TEMPLATE_FIELDS: [&str; 5] = ["Parcel Address", "Parcel Number", "Parcel Site Name", "Parcel Style Name", "Parcel Tax ID"];

/// The counter field of a parcel name.
pub const NEXT_COUNTER: &str = "<[Next Counter]>";
/// The property fields a parcel name takes (measured list, in its order).
pub const NAME_FIELDS: [&str; 6] = ["Next Counter", "Parcel Address", "Parcel Number", "Parcel Site Name", "Parcel Style Name", "Parcel Tax ID"];
/// The number styles of the name counter.
pub const COUNTER_STYLES: [&str; 5] = ["1, 2, 3...", "01, 02, 03...", "001, 002, 003...", "0001, 0002, 0003...", "00001, 00002, 00003..."];

/// A text box of several lines (its cursor is not kept by `clone`).
#[derive(Debug, Default)]
pub struct Multiline(pub iced::widget::text_editor::Content);

impl Multiline {
    pub fn new(text: &str) -> Self {
        Self(iced::widget::text_editor::Content::with_text(text))
    }

    /// The text, without the line end the editor keeps after the last line.
    pub fn text(&self) -> String {
        self.0.text().trim_end_matches('\n').to_string()
    }
}

impl Clone for Multiline {
    fn clone(&self) -> Self {
        Self::new(&self.text())
    }
}

/// Site Properties of a new site (measured fields and defaults).
#[derive(Debug, Clone)]
pub struct SitePropsWindow {
    /// 0 information, 1 3D geometry, 2 numbering.
    pub tab: usize,
    pub name: String,
    pub description: Multiline,
    /// Flatten to the elevation (else the members keep theirs).
    pub flatten: bool,
    pub elevation: String,
    pub tessellation: String,
    pub line_layer: String,
    pub arc_layer: String,
    pub spiral_layer: String,
    pub next_auto: String,
    pub next_manual: String,
    pub error: Option<String>,
}

/// Create Right Of Way (measured parameters, drawing units).
#[derive(Debug, Clone)]
pub struct RowWindow {
    pub parcels: Vec<u64>,
    pub offset: String,
    pub boundary_radius: String,
    pub boundary_method: Cleanup,
    pub alignment_radius: String,
    pub alignment_method: Cleanup,
    pub error: Option<String>,
}

/// How a right of way's corners are cleaned up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cleanup {
    Fillet,
    Chamfer,
    None,
}

impl Cleanup {
    pub const ALL: [Cleanup; 3] = [Cleanup::Fillet, Cleanup::Chamfer, Cleanup::None];

    pub fn label(self) -> &'static str {
        match self {
            Cleanup::Fillet => "Fillet",
            Cleanup::Chamfer => "Chamfer",
            Cleanup::None => "None",
        }
    }
}

/// The Parcel Layout Tools pallet.
#[derive(Debug, Clone, Default)]
pub struct ParcelLayoutTools {
    pub open: bool,
    pub expanded: bool,
    /// The Create Parcels - Layout form was answered since the pallet opened
    /// (measured: the first drawing tool asks it otherwise).
    pub settled: bool,
    /// The item each split button runs (measured: the face follows the
    /// one last chosen).
    pub curve: usize,
    pub slide: usize,
    pub pi: usize,
    pub union: usize,
    /// The split button whose list is open.
    pub menu: Option<LayoutMenu>,
    /// The tool running; the status line names it.
    pub current: Option<&'static str>,
    /// Parcel Sizing / Automatic Layout values, as shown.
    pub parameters: Vec<String>,
    /// The layout steps this pallet made, for its own Undo/Redo.
    pub undo: usize,
    pub redo: usize,
    /// Parcel Layout Parameters: the rows of the sub-entity Pick Sub-entity
    /// took (label, value, editable), none before a pick.
    pub sub_entity: Vec<(&'static str, String, bool)>,
    /// Parcel Layout Parameters is open.
    pub parameters_open: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutMenu {
    Curve,
    Slide,
    Pi,
    Union,
}

/// The tools of a split button's list: (tool, label).
pub fn layout_menu(menu: LayoutMenu) -> &'static [(&'static str, &'static str)] {
    match menu {
        LayoutMenu::Curve => &[("CURVE3", "Fixed Curve ( Three point )"), ("CURVE2R", "Fixed Curve ( Two points and radius )")],
        LayoutMenu::Slide => &[
            ("SLIDECREATE", "Slide Line - Create"),
            ("SLIDEEDIT", "Slide Line - Edit"),
            ("SWINGCREATE", "Swing Line - Create"),
            ("SWINGEDIT", "Swing Line - Edit"),
            ("FREEFORM", "Free Form Create"),
        ],
        LayoutMenu::Pi => &[("INSERTPI", "Insert PI"), ("DELETEPI", "Delete PI"), ("BREAKPI", "Break Apart PI")],
        LayoutMenu::Union => &[("UNION", "Parcel Union"), ("DISSOLVE", "Dissolve Parcel Union")],
    }
}

/// The parameter grid's rows: (group, label, default) (measured metric
/// defaults).
pub const LAYOUT_PARAMETERS: [(&str, &str, &str); 11] = [
    ("Parcel Sizing", "Minimum Area", "43560.00sq.m"),
    ("Parcel Sizing", "Minimum Frontage", "100.000m"),
    ("Parcel Sizing", "Use Minimum Frontage At Offset", "Yes"),
    ("Parcel Sizing", "Frontage Offset", "150.000m"),
    ("Parcel Sizing", "Minimum Width", "150.000m"),
    ("Parcel Sizing", "Minimum Depth", "150.000m"),
    ("Parcel Sizing", "Use Maximum Depth", "Yes"),
    ("Parcel Sizing", "Maximum Depth", "1500.000m"),
    ("Parcel Sizing", "Multiple Solution Preference", "Use shortest frontage"),
    ("Automatic Layout", "Automatic Mode", "On"),
    ("Automatic Layout", "Remainder Distribution", "Place remainder in last parcel"),
];

/// The choices of the parameter rows that have them.
pub fn parameter_choices(k: usize) -> Option<&'static [&'static str]> {
    match k {
        2 | 6 => Some(&["Yes", "No"]),
        8 => Some(&["Use shortest frontage", "Use smallest area"]),
        9 => Some(&["On", "Off"]),
        10 => Some(&["Place remainder in last parcel", "Create parcel from remainder", "Redistribute remainder"]),
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub enum ParcelDialogMsg {
    Site(String),
    NewSite,
    /// Pick from Drawing: the site of an object picked.
    PickSite,
    /// Pick from Drawing: the style of a parcel picked.
    PickStyle,
    SiteTab(usize),
    SiteName(String),
    SiteDescription(String),
    SiteDescriptionEdit(iced::widget::text_editor::Action),
    SiteDisplay(String),
    SiteElevation(String),
    SiteTessellation(String),
    SiteLineLayer(String),
    SiteArcLayer(String),
    SiteSpiralLayer(String),
    SiteNextAuto(String),
    SiteNextManual(String),
    SiteOk,
    SiteApply,
    LayerPickOpen(usize),
    LayerPicked(String),
    LayerPickCancel,
    SiteCancel,
    StyleMenu(StyleList),
    StyleAction(StyleList, StyleAction),
    StyleDetail(StyleList),
    StyleEditName(String),
    StyleTab(usize),
    StyleObserve(bool),
    StyleFillDistance(String),
    StyleTemplate(String),
    StyleMarker(String),
    StyleView(usize),
    MarkerPage(MarkerEdit),
    StyleVisible(usize, bool),
    StyleRowField(usize, StyleField, String),
    /// A hatch row's Pattern, Angle or Scale (the Scale of a user-defined
    /// hatch is its line spacing).
    StyleHatch(usize, HatchField, String),
    StyleEditDescription(String),
    StyleEditDescriptionEdit(iced::widget::text_editor::Action),
    StyleEditOk,
    StyleEditApply,
    StyleEditCancel,
    /// Name Template: open, its text, its property field, Insert, OK,
    /// Cancel.
    StyleTemplateEdit,
    StyleTemplateText(String),
    StyleTemplateTextEdit(iced::widget::text_editor::Action),
    StyleTemplateField(usize),
    StyleTemplateInsert,
    StyleTemplateOk,
    StyleTemplateCancel,
    DetailStyle(String),
    DetailTab(usize),
    DetailClose,
    DetailCancel,
    RenumberSite(String),
    RenumberPickSite,
    RenumberStart(String),
    RenumberIncrement(String),
    RenumberOk,
    RenumberMode(bool),
    RenumberTemplate(bool),
    RenameTemplate(bool),
    RenameName(String),
    RenameDigits(usize),
    RenameStart(String),
    RenameIncrement(String),
    RenameInsertCounter,
    RenameField(usize),
    Style(String),
    ParcelLayer(String),
    SegmentLayer(String),
    AreaLabel(String),
    LineLabel(String),
    CurveLabel(String),
    AutoLabels(bool),
    Erase(bool),
    Ok,
    Help(&'static str),
    DismissError,
    RowOffset(String),
    RowBoundaryRadius(String),
    RowBoundaryMethod(String),
    RowAlignmentRadius(String),
    RowAlignmentMethod(String),
    RowOk,
    /// A layout tool: its command keyword.
    Tool(&'static str),
    /// Opens (or closes) a split button's list.
    Menu(LayoutMenu),
    /// The item of a list: it runs and the face follows it.
    MenuPick(LayoutMenu, usize),
    Expand,
    Parameter(usize, String),
    Undo,
    Redo,
}

fn msg(m: ParcelDialogMsg) -> Message {
    Message::ParcelDialog(m)
}

fn small<'a>(s: impl Into<String>) -> iced::widget::Text<'a> {
    text(s.into()).size(11)
}

fn labelled<'a>(label: String, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    column![small(label).style(muted_style), content.into()].spacing(3).into()
}

fn choice<'a>(current: String, options: Vec<String>, on: fn(String) -> ParcelDialogMsg, enabled: bool) -> Element<'a, Message> {
    let list = pick_list(Some(current), options, |s: &String| s.clone()).text_size(11).padding([4, 8]).width(Fill);
    match enabled {
        true => list.on_select(move |s| msg(on(s))).into(),
        false => list.into(),
    }
}

fn names(list: &[Named]) -> Vec<String> {
    list.iter().map(|n| n.0.clone()).collect()
}

fn picked(list: &[Named], k: usize) -> String {
    list.get(k).map(|n| n.0.clone()).unwrap_or_default()
}

fn error_band<'a>(error: &Option<String>) -> Option<Element<'a, Message>> {
    let error = error.clone()?;
    Some(
        container(
            row![
                small(error),
                Space::new().width(Fill),
                button(crate::ui::icons::themed(crate::ui::icons::CLOSE, 10.0)).on_press(msg(ParcelDialogMsg::DismissError)).style(button_style(false)).padding([1, 6]),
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

fn footer<'a>(help: &'static str, ok: Message) -> Element<'a, Message> {
    row![
        button(text("?").size(12)).on_press(msg(ParcelDialogMsg::Help(help))).style(button_style(false)).padding([5, 11]),
        Space::new().width(Fill),
        dialog_button(t!("Cancel"), Message::CloseModal, false),
        crate::ui::style::form::dialog_button_styled_opt(t!("OK"), Some(ok), button::primary),
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}

static SITE_ICON: &[u8] = include_bytes!("../../../../../assets/icons/civil/site.svg");
static PARCEL_ICON: &[u8] = include_bytes!("../../../../../assets/icons/civil/parcel.svg");
static PICK_ICON: &[u8] = include_bytes!("../../../../../assets/icons/blocks/select_objects.svg");
static MENU_ICON: &[u8] = include_bytes!("../../../../../assets/icons/ui/pencil.svg");
static DETAIL_ICON: &[u8] = include_bytes!("../../../../../assets/icons/ui/search.svg");
static NEW_ICON: &[u8] = include_bytes!("../../../../../assets/icons/ui/plus.svg");
static LAYER_ICON: &[u8] = include_bytes!("../../../../../assets/icons/bylayer.svg");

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

pub fn view_create<'a>(state: &'a ParcelCreateWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    let (title, line) = match state.form {
        ParcelForm::Objects => (t!("Create Parcels - From objects"), t!("The selected lines, arcs and polylines become lot lines.")),
        ParcelForm::Layout => (t!("Create Parcels - Layout"), t!("The layout tools draw lot lines with these settings.")),
    };
    if let Some(props) = &state.site_props {
        return view_site_props(props, &state.layers, sizing);
    }
    // Style Detail of the marker style list shows over the parcel style.
    if let Some(detail) = &state.style_detail {
        return view_style_detail(detail, sizing);
    }
    if let Some(edit) = state.marker_edit.as_ref().or(state.style_edit.as_ref()) {
        return view_style_edit(edit, sizing);
    }
    if let Some(which) = state.layer_pick {
        return view_layer_pick(state, which, sizing);
    }
    let small_button = |icon: &'static [u8], tip: &'static str, m: ParcelDialogMsg| -> Element<'a, Message> {
        tooltip(
            button(crate::ui::icons::themed(icon, 13.0)).on_press(msg(m)).style(button_style(false)).padding([3, 7]),
            container(small(t!(tip).into_owned())).padding(4).style(container::rounded_box),
            tooltip::Position::Top,
        )
        .into()
    };
    let site = row![
        choice(state.sites.get(state.site).cloned().unwrap_or_default(), state.sites.clone(), ParcelDialogMsg::Site, true),
        small_button(NEW_ICON, "Create a new site", ParcelDialogMsg::NewSite),
        small_button(DETAIL_ICON, "Pick from drawing", ParcelDialogMsg::PickSite),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let style = style_row(state.style_menu, StyleList::Parcel, choice(picked(&state.styles, state.style), names(&state.styles), ParcelDialogMsg::Style, true), true);
    let site_card = column![
        labelled(t!("Site").into_owned(), site),
        labelled(t!("Parcel style").into_owned(), style),
    ]
    .spacing(8);
    let layer = |current: &'a str, on: fn(String) -> ParcelDialogMsg, which: usize| -> Element<'a, Message> {
        row![choice(current.to_string(), state.layers.clone(), on, true), small_button(LAYER_ICON, "Layer", ParcelDialogMsg::LayerPickOpen(which))].spacing(6).align_y(iced::Center).into()
    };
    let layers = row![
        column![labelled(t!("Parcel layer").into_owned(), layer(&state.parcel_layer, ParcelDialogMsg::ParcelLayer, 0))].width(Fill),
        column![labelled(t!("Parcel segment layer").into_owned(), layer(&state.segment_layer, ParcelDialogMsg::SegmentLayer, 1))].width(Fill),
    ]
    .spacing(10);
    let auto = state.auto_labels;
    let segment_labels = |label: String, list: &'a [Named], k: usize, on: fn(String) -> ParcelDialogMsg, which: StyleList| {
        let mut l = small(label);
        if !auto {
            l = l.style(muted_style);
        }
        column![l, style_row(state.style_menu, which, choice(picked(list, k), names(list), on, auto), auto)].spacing(3)
    };
    let labels = column![
        labelled(t!("Area label style").into_owned(), style_row(state.style_menu, StyleList::Area, choice(picked(&state.area_labels, state.area_label), names(&state.area_labels), ParcelDialogMsg::AreaLabel, true), true)),
        switch_row(t!("Automatically add segment labels").into_owned(), auto, ParcelDialogMsg::AutoLabels),
        row![
            segment_labels(t!("Line segment label style").into_owned(), &state.line_labels, state.line_label, ParcelDialogMsg::LineLabel, StyleList::Line).width(Fill),
            segment_labels(t!("Curve segment label style").into_owned(), &state.curve_labels, state.curve_label, ParcelDialogMsg::CurveLabel, StyleList::Curve).width(Fill),
        ]
        .spacing(10),
    ]
    .spacing(8);
    let mut body = column![
        heading(PARCEL_ICON, title.into_owned(), line.into_owned()),
        card(t!("Site and style").into_owned(), site_card),
        card(t!("Layers").into_owned(), layers),
        card(t!("Label styles").into_owned(), labels),
    ]
    .spacing(10);
    if state.form == ParcelForm::Objects && state.erasable {
        body = body.push(container(switch_row(t!("Erase existing entities").into_owned(), state.erase, ParcelDialogMsg::Erase)).padding([0, 4]));
    }
    if let Some(band) = error_band(&state.error) {
        body = body.push(band);
    }
    let help = match state.form {
        ParcelForm::Objects => "objects",
        ParcelForm::Layout => "layout",
    };
    column![scrollable(body).height(Fill), footer(help, msg(ParcelDialogMsg::Ok))].spacing(10).padding([10, 12]).width(sizing.width).into()
}

/// A label with a switch at the row's end.
fn switch_row<'a>(label: String, on: bool, m: fn(bool) -> ParcelDialogMsg) -> Element<'a, Message> {
    row![small(label).width(Fill), iced::widget::toggler(on).on_toggle(move |b| msg(m(b))).size(16.0)].spacing(8).align_y(iced::Center).into()
}

/// The layers to pick a parcel (0) or segment (1) layer from.
fn view_layer_pick<'a>(state: &'a ParcelCreateWindow, which: usize, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    let current = if which == 0 { &state.parcel_layer } else { &state.segment_layer };
    let rows = column(state.layers.iter().map(|l| {
        button(small(l.clone())).on_press(msg(ParcelDialogMsg::LayerPicked(l.clone()))).style(button_style(l == current)).width(Fill).padding([4, 10]).into()
    }))
    .spacing(2);
    let title = if which == 0 { t!("Parcel layer") } else { t!("Parcel segment layer") };
    let footer = row![Space::new().width(Fill), dialog_button(t!("Cancel"), msg(ParcelDialogMsg::LayerPickCancel), false)].spacing(6);
    column![heading(PARCEL_ICON, title.into_owned(), current.clone()), card(t!("Layers").into_owned(), scrollable(rows).height(Fill)), footer].spacing(10).padding([10, 12]).width(sizing.width).into()
}

/// A style list with its button menu (Create New, Copy Current Selection,
/// Edit Current Selection, Pick from Drawing) and its Style Detail button.
/// Label styles copy only: their editor (the label style composer) and
/// their pick are not offered; marker styles are only picked from the list.
fn style_row<'a>(menu: Option<StyleList>, list: StyleList, combo: Element<'a, Message>, enabled: bool) -> Element<'a, Message> {
    let tip = |b: iced::widget::Button<'a, Message>, label: &'static str| -> Element<'a, Message> {
        tooltip(b, container(small(t!(label).into_owned())).padding(4).style(container::rounded_box), tooltip::Position::Top).into()
    };
    let icon_button = |icon: &'static [u8], on: Option<ParcelDialogMsg>| button(crate::ui::icons::themed(icon, 13.0)).on_press_maybe(on.filter(|_| enabled).map(msg)).style(button_style(false)).padding([3, 7]);
    let top = row![
        combo,
        tip(icon_button(MENU_ICON, Some(ParcelDialogMsg::StyleMenu(list))), "Edit"),
        tip(icon_button(DETAIL_ICON, Some(ParcelDialogMsg::StyleDetail(list))), "Style Detail"),
    ]
    .spacing(6)
    .align_y(iced::Center);
    if menu != Some(list) || !enabled {
        return top.into();
    }
    let parcel = list == StyleList::Parcel;
    let item = |label: &'static str, action: StyleAction, on: bool| -> Element<'a, Message> {
        button(small(t!(label).into_owned()))
            .on_press_maybe(on.then(|| msg(ParcelDialogMsg::StyleAction(list, action))))
            .style(button_style(false))
            .width(Fill)
            .padding([4, 10])
            .into()
    };
    let menu = container(
        column![
            item("Create New", StyleAction::New, parcel || list == StyleList::Marker),
            item("Copy Current Selection", StyleAction::Copy, true),
            item("Edit Current Selection", StyleAction::Edit, parcel || list == StyleList::Marker),
            item("Pick from Drawing", StyleAction::Pick, parcel),
        ]
        .spacing(2),
    )
    .padding(4)
    .style(container::rounded_box);
    column![top, menu].spacing(4).into()
}

/// A parcel style's Information: name and description (editable), who
/// made and last changed it and when.
fn view_style_edit<'a>(state: &'a StyleEditWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    if let Some((template, field)) = state.design.as_ref().and_then(|d| d.template_edit.as_ref()) {
        return view_template_edit(template, *field, sizing);
    }
    let shown = |label: &'static str, value: &'a str| labelled(t!(label).into_owned(), text_input("", value).size(11).padding([4, 8]).style(field_style));
    let line = |label: String, content: Element<'a, Message>| -> Element<'a, Message> { row![small(label).width(Fill), content].spacing(8).align_y(iced::Center).into() };
    // A tab's page index: a marker style's Marker page is page 1 and its
    // Display and Summary pages share the parcel style's 3 and 4.
    let tabs: &[(usize, &str)] = match state.design.as_ref() {
        Some(d) if d.shape.is_some() => &[(0, "Information"), (1, "Marker"), (3, "Display"), (4, "Summary")],
        Some(_) => &[(0, "Information"), (1, "Design"), (2, "Section"), (3, "Display"), (4, "Summary")],
        None => &[(0, "Information")],
    };
    let nav = column(tabs.iter().map(|&(k, label)| {
        let on = state.tab == k;
        let bar = container(Space::new().width(3).height(18)).style(move |theme: &Theme| container::Style {
            background: on.then(|| Background::Color(theme.palette().primary.base.color)),
            ..Default::default()
        });
        button(row![bar, small(t!(label).into_owned())].spacing(10).align_y(iced::Center)).on_press(msg(ParcelDialogMsg::StyleTab(k))).style(button_style(on)).width(Fill).padding([6, 6]).into()
    }))
    .spacing(2)
    .width(Length::Fixed(120.0));
    let info = || -> Element<'a, Message> {
        card(
            t!("Information").into_owned(),
            column![
                labelled(t!("Name").into_owned(), text_input("", &state.name).size(11).padding([4, 8]).style(field_style).on_input(|s| msg(ParcelDialogMsg::StyleEditName(s)))),
                labelled(t!("Description").into_owned(), iced::widget::text_editor(&state.description.0).size(11).padding([4, 8]).height(Length::Fixed(64.0)).on_action(|a| msg(ParcelDialogMsg::StyleEditDescriptionEdit(a)))),
                row![column![shown("Created by", &state.created_by)].width(Fill), column![shown("Date created", &state.created)].width(Fill)].spacing(10),
                row![column![shown("Last modified by", &state.modified_by)].width(Fill), column![shown("Date modified", &state.modified)].width(Fill)].spacing(10),
            ]
            .spacing(8),
        )
        .into()
    };
    let page: Element<'a, Message> = match (&state.design, state.tab) {
        (Some(d), 1) if d.shape.is_some() => marker_page(d.shape.as_ref().expect("marker page")),
        (Some(d), 1) => column![
            card(
                t!("Parcel pattern fill").into_owned(),
                column![
                    line(t!("Observe fill distance").into_owned(), iced::widget::toggler(d.observe_fill).on_toggle(|b| msg(ParcelDialogMsg::StyleObserve(b))).size(16.0).into()),
                    line(
                        t!("Fill distance").into_owned(),
                        {
                            let f = text_input("", &d.fill_distance).size(11).padding([4, 8]).width(Length::Fixed(140.0)).style(field_style);
                            if d.observe_fill { f.on_input(|s| msg(ParcelDialogMsg::StyleFillDistance(s))) } else { f }
                        }
                        .into(),
                    ),
                ]
                .spacing(6),
            ),
            card(
                t!("Parcel name template").into_owned(),
                row![
                    text_input("", &d.name_template).size(11).padding([4, 8]).style(field_style).on_input(|s| msg(ParcelDialogMsg::StyleTemplate(s))),
                    tooltip(
                        button(crate::ui::icons::themed(MENU_ICON, 13.0)).on_press(msg(ParcelDialogMsg::StyleTemplateEdit)).style(button_style(false)).padding([3, 7]),
                        container(small(t!("Name Template").into_owned())).padding(4).style(container::rounded_box),
                        tooltip::Position::Top,
                    ),
                ]
                .spacing(6)
                .align_y(iced::Center),
            ),
        ]
        .spacing(10)
        .into(),
        (Some(d), 2) => card(
            t!("Object Display").into_owned(),
            labelled(
                t!("Parcel Segments Marker Style").into_owned(),
                style_row(
                    d.marker_menu.then_some(StyleList::Marker),
                    StyleList::Marker,
                    pick_list(Some(d.marker.clone()), d.markers.clone(), |s: &String| s.clone()).on_select(|s| msg(ParcelDialogMsg::StyleMarker(s))).text_size(11).padding([4, 8]).width(Fill).into(),
                    true,
                ),
            ),
        )
        .into(),
        (Some(d), 3) => {
            let views: Vec<String> = d.views.iter().map(|v| t!(*v).into_owned()).collect();
            let last = views.len().saturating_sub(1);
            let view = views[d.view.min(last)].clone();
            let pick = |current: &'a str, options: Vec<String>, k: usize, f: StyleField, w: f32| -> Element<'a, Message> {
                pick_list(Some(current.to_string()), options, |s: &String| s.clone()).on_select(move |s| msg(ParcelDialogMsg::StyleRowField(k, f, s))).text_size(10).padding([2, 4]).width(Length::Fixed(w)).into()
            };
            // A component per column, a property per row: every property
            // shows at the window's width.
            const LABEL: f32 = 80.0;
            const CELL: f32 = 96.0;
            let label = |l: &'static str| -> Element<'a, Message> { container(small(t!(l).into_owned()).style(muted_style)).width(Length::Fixed(LABEL)).into() };
            let cell = |e: Element<'a, Message>| -> Element<'a, Message> { container(e).width(Length::Fixed(CELL)).into() };
            let rows = &d.rows[d.view.min(last)];
            let line_of = |l: &'static str, f: &dyn Fn(usize, &'a StyleRow) -> Element<'a, Message>| -> Element<'a, Message> {
                let mut r = row![label(l)].spacing(6).align_y(iced::Center);
                for (k, c) in rows.iter().enumerate() {
                    r = r.push(cell(f(k, c)));
                }
                r.into()
            };
            let table = column![
                line_of("Component", &|_, r| small(t!(r.component.as_str()).into_owned()).into()),
                line_of("Visible", &|k, r| iced::widget::toggler(r.visible).on_toggle(move |b| msg(ParcelDialogMsg::StyleVisible(k, b))).size(14.0).into()),
                line_of("Layer", &|k, r| pick(&r.layer, d.layers.clone(), k, StyleField::Layer, CELL)),
                line_of("Color", &|k, r| pick(&r.color, STYLE_COLORS.iter().map(|c| t!(*c).into_owned()).collect(), k, StyleField::Color, CELL)),
                line_of("Linetype", &|k, r| pick(&r.linetype, d.linetypes.clone(), k, StyleField::Linetype, CELL)),
                line_of("LT Scale", &|k, r| text_input("", &r.scale).size(10).padding([2, 4]).width(Length::Fixed(CELL)).style(field_style).on_input(move |s| msg(ParcelDialogMsg::StyleRowField(k, StyleField::Scale, s))).into()),
                line_of("Lineweight", &|k, r| pick(&r.lineweight, STYLE_LINEWEIGHTS.iter().map(|c| t!(*c).into_owned()).collect(), k, StyleField::Lineweight, CELL)),
                line_of("Plot Style", &|_, _| small(t!("ByBlock").into_owned()).style(muted_style).into()),
            ]
            .spacing(4);
            let mut body = column![
                line(t!("View Direction").into_owned(), pick_list(Some(view), views.clone(), |s: &String| s.clone()).on_select(move |s| msg(ParcelDialogMsg::StyleView(views.iter().position(|v| *v == s).unwrap_or(0)))).text_size(11).padding([4, 8]).width(Length::Fixed(160.0)).into()),
                card(t!("Component display").into_owned(), table),
            ]
            .spacing(10);
            let hatch = &d.hatch[d.view.min(last)];
            if !hatch.is_empty() {
                let hatch_line = |l: &'static str, f: &dyn Fn(&'a StyleHatchRow) -> String| -> Element<'a, Message> {
                    let mut r = row![label(l)].spacing(6).align_y(iced::Center);
                    for h in hatch {
                        r = r.push(cell(small(f(h)).into()));
                    }
                    r.into()
                };
                let hatch_edit = |l: &'static str, f: HatchField, v: &dyn Fn(&'a StyleHatchRow) -> &'a String| -> Element<'a, Message> {
                    let mut r = row![label(l)].spacing(6).align_y(iced::Center);
                    for (k, h) in hatch.iter().enumerate() {
                        r = r.push(cell(text_input("", v(h)).size(10).padding([2, 4]).width(Length::Fixed(CELL)).style(field_style).on_input(move |s| msg(ParcelDialogMsg::StyleHatch(k, f, s))).into()));
                    }
                    r.into()
                };
                let h = column![
                    hatch_line("Component Type", &|h| t!(h.component.as_str()).into_owned()),
                    {
                        let mut r = row![label("Pattern")].spacing(6).align_y(iced::Center);
                        for (k, h) in hatch.iter().enumerate() {
                            r = r.push(cell(pick_list(Some(h.pattern.clone()), d.patterns.clone(), |s: &String| s.clone()).on_select(move |s| msg(ParcelDialogMsg::StyleHatch(k, HatchField::Pattern, s))).text_size(10).padding([2, 4]).width(Length::Fixed(CELL)).into()));
                        }
                        Element::<'a, Message>::from(r)
                    },
                    hatch_edit("Angle", HatchField::Angle, &|h| &h.angle),
                    hatch_edit("Scale", HatchField::Scale, &|h| &h.scale),
                ]
                .spacing(4);
                body = body.push(card(t!("Component hatch display").into_owned(), h));
            }
            body.into()
        }
        (Some(d), 4) => {
            let pair = |label: &'static str, value: String| -> Element<'a, Message> { row![small(t!(label).into_owned()).width(Fill), small(value).width(Fill)].spacing(8).into() };
            let yes = |b: bool| if b { t!("True").into_owned() } else { t!("False").into_owned() };
            let second: Element<'a, Message> = match &d.shape {
                // The reference's Marker group, row for row (measured on a
                // custom marker in a circle at 0.03 absolute units).
                Some(m) => {
                    let pdmode = u32::from(m.custom) | if m.circle { 32 } else { 0 } | if m.square { 64 } else { 0 };
                    // The stored size in drawing units, cut to three places
                    // (measured: the drawing scale size 0.0025, shown 2.50mm on
                    // the Marker page, reads 0.002 here; 0.03 reads 0.030).
                    // ponytail: one sample tells cutting from half-even apart; recheck on a size like 0.0035.
                    let mm = m.size.trim().ends_with("mm");
                    let size = m.size.trim().trim_end_matches("mm").trim().parse::<f64>().map_or_else(|_| m.size.clone(), |v| format!("{:.3}", ((if mm { v / 1000.0 } else { v }) * 1000.0 + 1e-9).floor() / 1000.0));
                    let fixed = m.fixed.iter().map(|v| v.trim().parse::<f64>().map_or_else(|_| v.clone(), |v| format!("{v:.4}{}", m.unit))).collect::<Vec<_>>().join(",");
                    card(
                        t!("Marker").into_owned(),
                        column![
                            {
                                let options = vec![t!("No").into_owned(), t!("Yes").into_owned()];
                                let yes_text = options[1].clone();
                                Element::<'a, Message>::from(row![
                                    small(t!("Leader stops at marker").into_owned()).width(Fill),
                                    container(pick_list(Some(options[usize::from(m.leader_stops)].clone()), options, |s: &String| s.clone()).on_select(move |s| msg(ParcelDialogMsg::MarkerPage(MarkerEdit::LeaderStops(s == yes_text)))).text_size(11).padding([2, 6])).width(Fill),
                                ]
                                .spacing(8)
                                .align_y(iced::Center))
                            },
                            pair("Marker Rotation angle", m.rotation.clone()),
                            pair("Marker PDMode", pdmode.to_string()),
                            pair("Marker Size", size),
                            pair("Marker Size Type", t!(MARKER_SIZE_TYPES[m.size_type.min(3)]).into_owned()),
                            pair("Marker Type", t!(["Use POINT for marker", "Use custom marker", "Use BLOCK symbol for marker", "Use vertical LINE for marker"][usize::from(m.marker_type.min(3))]).into_owned()),
                            pair("Marker Fixed Scale", format!("({fixed})")),
                            pair("Marker Orientation", t!(if m.orientation == 2 { "View" } else { "World Coordinate System" }).into_owned()),
                            pair("Marker Block Id", if m.marker_type == 2 { m.block.clone() } else { String::new() }),
                        ]
                        .spacing(4),
                    )
                }
                None => card(
                    t!("Design").into_owned(),
                    column![pair("Observe fill distance", yes(d.observe_fill)), pair("Fill distance", d.fill_distance.clone()), pair("Parcel name template", d.name_template.clone())].spacing(4),
                ),
            };
            column![
                card(
                    t!("Information").into_owned(),
                    column![
                        pair("Name", state.name.clone()),
                        pair("Description", state.description.text()),
                        pair("Created by", state.created_by.clone()),
                        pair("Date created", state.created.clone()),
                        pair("Last modified by", state.modified_by.clone()),
                        pair("Date modified", state.modified.clone()),
                    ]
                    .spacing(4),
                ),
                second,
            ]
            .spacing(10)
            .into()
        }
        _ => info(),
    };
    let mut right = column![heading(PARCEL_ICON, t!(if state.design.as_ref().is_some_and(|d| d.shape.is_none()) { "Parcel Style" } else { "Marker Style" }).into_owned(), state.name.clone()), page].spacing(10);
    if let Some(band) = error_band(&state.error) {
        right = right.push(band);
    }
    let footer = row![
        button(text("?").size(12)).on_press(msg(ParcelDialogMsg::Help("style"))).style(button_style(false)).padding([5, 11]),
        Space::new().width(Fill),
        dialog_button(t!("Apply"), msg(ParcelDialogMsg::StyleEditApply), false),
        dialog_button(t!("Cancel"), msg(ParcelDialogMsg::StyleEditCancel), false),
        crate::ui::style::form::dialog_button_styled_opt(t!("OK"), Some(msg(ParcelDialogMsg::StyleEditOk)), button::primary),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let nav = container(nav).padding([4, 0]).height(Fill).style(|theme: &Theme| container::Style {
        background: Some(Background::Color(theme.palette().background.weak.color)),
        border: Border { radius: 6.0.into(), ..Default::default() },
        ..Default::default()
    });
    column![row![nav, scrollable(right).height(Fill).width(Fill)].spacing(12).height(Fill), footer].spacing(10).padding([10, 12]).width(sizing.width).into()
}

/// Name Template of a parcel style (measured: the property fields without
/// the counter; Insert puts the field picked in the name).
fn view_template_edit<'a>(template: &'a Multiline, field: usize, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    let fields: Vec<String> = TEMPLATE_FIELDS.iter().map(|f| t!(*f).into_owned()).collect();
    let current = fields.get(field).cloned();
    let shown = fields.clone();
    let body = column![
        heading(PARCEL_ICON, t!("Name Template").into_owned(), t!("Parcel name template").into_owned()),
        card(
            t!("Name formatting template").into_owned(),
            column![
                labelled(
                    t!("Property fields").into_owned(),
                    row![
                        pick_list(current, fields, |s: &String| s.clone()).on_select(move |s| msg(ParcelDialogMsg::StyleTemplateField(shown.iter().position(|x| *x == s).unwrap_or(0)))).text_size(11).padding([4, 8]).width(Fill),
                        button(small(t!("Insert").into_owned())).on_press(msg(ParcelDialogMsg::StyleTemplateInsert)).style(button_style(false)).padding([4, 8]),
                    ]
                    .spacing(6)
                    .align_y(iced::Center),
                ),
                // A one-line editor: Insert puts the field at its cursor, in
                // place of its selection (measured).
                labelled(t!("Name").into_owned(), iced::widget::text_editor(&template.0).id(TEMPLATE_NAME_ID).size(11).padding([4, 8]).height(Length::Fixed(28.0)).on_action(|a| msg(ParcelDialogMsg::StyleTemplateTextEdit(a)))),
            ]
            .spacing(8),
        ),
    ]
    .spacing(10);
    let footer = row![
        button(text("?").size(12)).on_press(msg(ParcelDialogMsg::Help("style"))).style(button_style(false)).padding([5, 11]),
        Space::new().width(Fill),
        dialog_button(t!("Cancel"), msg(ParcelDialogMsg::StyleTemplateCancel), false),
        crate::ui::style::form::dialog_button_styled_opt(t!("OK"), Some(msg(ParcelDialogMsg::StyleTemplateOk)), button::primary),
    ]
    .spacing(6)
    .align_y(iced::Center);
    column![scrollable(body).height(Fill), footer].spacing(10).padding([10, 12]).width(sizing.width).into()
}

/// Style Detail: a list's styles and the Information of the one picked.
fn view_style_detail<'a>(state: &'a StyleDetailWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    let current = state.names.get(state.current).cloned().unwrap_or_default();
    let info = state.infos.get(state.current).cloned().unwrap_or_default();
    let shown = |label: &'static str, value: String| labelled(t!(label).into_owned(), text(value).size(11));
    let [description, created_by, created, modified_by, modified] = info;
    let body = column![
        heading(PARCEL_ICON, t!("Style Detail").into_owned(), current.clone()),
        {
            let style: Element<'a, Message> = labelled(t!("Style").into_owned(), pick_list(Some(current), state.names.clone(), |s: &String| s.clone()).on_select(|s| msg(ParcelDialogMsg::DetailStyle(s))).text_size(11).padding([4, 8]).width(Fill));
            // Measured: the preview list names the style type (Parcel
            // Style, Marker Style), its only item.
            match state.list {
                StyleList::Parcel | StyleList::Marker => {
                    let kind = t!(if state.list == StyleList::Parcel { "Parcel Style" } else { "Marker Style" }).into_owned();
                    let preview: Element<'a, Message> = labelled(t!("Preview").into_owned(), pick_list(Some(kind.clone()), vec![kind], |s: &String| s.clone()).text_size(11).padding([4, 8]).width(Fill));
                    row![column![style].width(Fill), column![preview].width(Fill)].spacing(10).into()
                }
                _ => style,
            }
        },
        {
            let preview = state.previews.get(state.current).copied().flatten();
            let tabs = if preview.is_some() || state.list == StyleList::Marker { vec!["Information", "Preview"] } else { vec!["Information"] };
            row(tabs.into_iter().enumerate().map(|(k, l)| button(small(t!(l).into_owned())).on_press(msg(ParcelDialogMsg::DetailTab(k))).style(button_style(state.tab == k)).padding([4, 12]).into())).spacing(4)
        },
        match state.previews.get(state.current).copied().flatten().filter(|_| state.tab == 1) {
            Some((color, fill)) => card(t!("Preview").into_owned(), style_preview(color, fill)),
            None if state.tab == 1 && state.list == StyleList::Marker => card(t!("Preview").into_owned(), marker_preview()),
            None => card(
                t!("Information").into_owned(),
                column![
                    shown("Description", description),
                    row![column![shown("Created by", created_by)].width(Fill), column![shown("Date created", created)].width(Fill)].spacing(10),
                    row![column![shown("Last modified by", modified_by)].width(Fill), column![shown("Date modified", modified)].width(Fill)].spacing(10),
                ]
                .spacing(8),
            ),
        },
    ]
    .spacing(10);
    let footer = row![
        Space::new().width(Fill),
        dialog_button(t!("Cancel"), msg(ParcelDialogMsg::DetailCancel), false),
        crate::ui::style::form::dialog_button_styled_opt(t!("OK"), Some(msg(ParcelDialogMsg::DetailClose)), button::primary),
    ]
    .spacing(6);
    column![scrollable(body).height(Fill), footer].spacing(10).padding([10, 12]).width(sizing.width).into()
}

/// Site Properties of an existing site (on its own).
pub fn view_site_edit<'a>(state: &'a SitePropsWindow, layers: &'a [String], sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    view_site_props(state, layers, sizing)
}

/// Renumber/Rename Parcels, Renumber; or the tool's Site window.
pub fn view_renumber<'a>(state: &'a RenumberWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    let site = row![
        choice(state.sites.get(state.site).cloned().unwrap_or_default(), state.sites.clone(), ParcelDialogMsg::RenumberSite, true),
        tooltip(
            button(crate::ui::icons::themed(PICK_ICON, 13.0)).on_press(msg(ParcelDialogMsg::RenumberPickSite)).style(button_style(false)).padding([3, 7]),
            container(small(t!("Pick from drawing").into_owned())).padding(4).style(container::rounded_box),
            tooltip::Position::Top,
        ),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let field = |value: &'a str, on: fn(String) -> ParcelDialogMsg| text_input("", value).size(11).padding([4, 8]).width(Length::Fixed(120.0)).style(field_style).on_input(move |s| msg(on(s)));
    let line = |label: String, content: Element<'a, Message>| -> Element<'a, Message> { row![small(label).width(Fill), content].spacing(8).align_y(iced::Center).into() };
    let mut body = column![
        heading(PARCEL_ICON, t!(if state.site_only { "Site" } else { "Renumber/Rename Parcels" }).into_owned(), t!("Parcels are renumbered in the order a path crosses them.").into_owned()),
        card(t!("Site").into_owned(), site),
    ]
    .spacing(10);
    if !state.site_only {
        let modes = row![
            button(small(t!("Renumber").into_owned())).on_press(msg(ParcelDialogMsg::RenumberMode(false))).style(button_style(!state.rename)).padding([4, 12]),
            button(small(t!("Rename").into_owned())).on_press(msg(ParcelDialogMsg::RenumberMode(true))).style(button_style(state.rename)).padding([4, 12]),
        ]
        .spacing(4);
        body = body.push(modes);
        let toggle = |label: &'static str, on: bool, m: fn(bool) -> ParcelDialogMsg| -> Element<'a, Message> { switch_row(t!(label).into_owned(), on, m) };
        if state.rename {
            let styles: Vec<String> = COUNTER_STYLES.iter().map(|s| s.to_string()).collect();
            let style = styles.get(state.digits.saturating_sub(1)).cloned().unwrap_or_default();
            let mut c = column![toggle("Use name template in parcel style", state.rename_template, ParcelDialogMsg::RenameTemplate)].spacing(6);
            if !state.rename_template {
                c = c
                    .push(labelled(
                        t!("Name").into_owned(),
                        text_input("", &state.name).size(11).padding([4, 8]).width(Fill).style(field_style).on_input(|s| msg(ParcelDialogMsg::RenameName(s))),
                    ))
                    .push(line(t!("Property fields").into_owned(), {
                        let fields: Vec<String> = NAME_FIELDS.iter().map(|f| t!(*f).into_owned()).collect();
                        let current = fields.get(state.field).cloned();
                        let shown = fields.clone();
                        row![
                            pick_list(current, fields, |s: &String| s.clone()).on_select(move |s| msg(ParcelDialogMsg::RenameField(shown.iter().position(|x| *x == s).unwrap_or(0)))).text_size(11).padding([4, 8]).width(Length::Fixed(170.0)),
                            button(small(t!("Insert").into_owned())).on_press(msg(ParcelDialogMsg::RenameInsertCounter)).style(button_style(false)).padding([4, 8]),
                        ]
                        .spacing(6)
                        .align_y(iced::Center)
                        .into()
                    }))
                    .push(line(
                        t!("Number style").into_owned(),
                        pick_list(Some(style), styles.clone(), |s: &String| s.clone()).on_select(move |s| msg(ParcelDialogMsg::RenameDigits(COUNTER_STYLES.iter().position(|x| *x == s).unwrap_or(0) + 1))).text_size(11).padding([4, 8]).width(Length::Fixed(180.0)).into(),
                    ))
                    .push(line(t!("Starting number").into_owned(), field(&state.name_start, ParcelDialogMsg::RenameStart).into()))
                    .push(line(t!("Increment value").into_owned(), field(&state.name_increment, ParcelDialogMsg::RenameIncrement).into()));
            }
            body = body.push(card(t!("Rename").into_owned(), c));
        } else {
            body = body.push(card(
                t!("Renumber").into_owned(),
                column![
                    line(t!("Starting number").into_owned(), field(&state.start, ParcelDialogMsg::RenumberStart).into()),
                    line(t!("Increment value").into_owned(), field(&state.increment, ParcelDialogMsg::RenumberIncrement).into()),
                    toggle("Use name template in parcel style", state.renumber_template, ParcelDialogMsg::RenumberTemplate),
                ]
                .spacing(6),
            ));
        }
    }
    if let Some(band) = error_band(&state.error) {
        body = body.push(band);
    }
    column![scrollable(body).height(Fill), footer("renumber", msg(ParcelDialogMsg::RenumberOk))].spacing(10).padding([10, 12]).width(sizing.width).into()
}

/// Site Properties (a new site, or an existing one's): the sections listed
/// on the left (Information, 3D Geometry, Numbering), the one picked on
/// the right as cards, label left and field right.
fn view_site_props<'a>(state: &'a SitePropsWindow, layers: &'a [String], sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    const FIELD: f32 = 170.0;
    let field = |value: &'a str, on: fn(String) -> ParcelDialogMsg, enabled: bool| {
        let f = text_input("", value).size(11).padding([4, 8]).width(Length::Fixed(FIELD)).style(field_style);
        if enabled { f.on_input(move |s| msg(on(s))) } else { f }
    };
    let line = |label: String, content: Element<'a, Message>, enabled: bool| -> Element<'a, Message> {
        let mut l = small(label).width(Fill);
        if !enabled {
            l = l.style(muted_style);
        }
        row![l, content].spacing(8).align_y(iced::Center).into()
    };
    let layer = |current: &'a str, on: fn(String) -> ParcelDialogMsg| -> Element<'a, Message> {
        pick_list(Some(current.to_string()), layers.to_vec(), |s: &String| s.clone()).on_select(move |s| msg(on(s))).text_size(11).padding([4, 8]).width(Length::Fixed(FIELD)).into()
    };
    // The sections, the picked one marked by a bar on its left.
    let nav = column(["Information", "3D Geometry", "Numbering"].into_iter().enumerate().map(|(k, label)| {
        let on = state.tab == k;
        let bar = container(Space::new().width(3).height(18)).style(move |theme: &Theme| container::Style {
            background: on.then(|| Background::Color(theme.palette().primary.base.color)),
            ..Default::default()
        });
        button(row![bar, small(t!(label).into_owned())].spacing(10).align_y(iced::Center))
            .on_press(msg(ParcelDialogMsg::SiteTab(k)))
            .style(button_style(on))
            .width(Fill)
            .padding([6, 6])
            .into()
    }))
    .spacing(2)
    .width(Length::Fixed(140.0));
    let page: Element<'a, Message> = match state.tab {
        1 => {
            let modes = vec![t!("Use elevation").into_owned(), t!("Flatten to elevation").into_owned()];
            let mode = modes[usize::from(state.flatten)].clone();
            column![
                card(
                    t!("3D Geometry").into_owned(),
                    column![
                        line(t!("Site Display Mode").into_owned(), pick_list(Some(mode), modes, |s: &String| s.clone()).on_select(|s| msg(ParcelDialogMsg::SiteDisplay(s))).text_size(11).padding([4, 8]).width(Length::Fixed(FIELD)).into(), true),
                        line(t!("Site Elevation").into_owned(), field(&state.elevation, ParcelDialogMsg::SiteElevation, state.flatten).into(), state.flatten),
                        line(t!("Curve Tessellation: Mid-ordinate distance").into_owned(), field(&state.tessellation, ParcelDialogMsg::SiteTessellation, true).into(), true),
                    ]
                    .spacing(6),
                ),
                card(
                    t!("Construction Geometry").into_owned(),
                    column![
                        line(t!("Construction Line Layer").into_owned(), layer(&state.line_layer, ParcelDialogMsg::SiteLineLayer), true),
                        line(t!("Construction Arc Layer").into_owned(), layer(&state.arc_layer, ParcelDialogMsg::SiteArcLayer), true),
                        line(t!("Construction Spiral Layer").into_owned(), layer(&state.spiral_layer, ParcelDialogMsg::SiteSpiralLayer), true),
                    ]
                    .spacing(6),
                ),
            ]
            .spacing(10)
            .into()
        }
        2 => column![
            card(
                t!("Parcels").into_owned(),
                column![
                    line(t!("Parcel: Next Automatic Area Counter").into_owned(), field(&state.next_auto, ParcelDialogMsg::SiteNextAuto, true).into(), true),
                    line(t!("Parcel: Next Manual Area Counter").into_owned(), field(&state.next_manual, ParcelDialogMsg::SiteNextManual, true).into(), true),
                ]
                .spacing(6),
            ),
            small(t!("New parcels take the automatic counter; Renumber/Rename Parcels starts at the manual one.").into_owned()).style(muted_style),
        ]
        .spacing(8)
        .into(),
        _ => card(
            t!("Information").into_owned(),
            column![
                labelled(t!("Name").into_owned(), text_input("", &state.name).size(11).padding([4, 8]).style(field_style).on_input(|s| msg(ParcelDialogMsg::SiteName(s)))),
                labelled(
                    t!("Description").into_owned(),
                    iced::widget::text_editor(&state.description.0).size(11).padding([4, 8]).height(Length::Fixed(90.0)).on_action(|a| msg(ParcelDialogMsg::SiteDescriptionEdit(a))),
                ),
            ]
            .spacing(8),
        )
        .into(),
    };
    let mut right = column![heading(SITE_ICON, t!("Site Properties").into_owned(), state.name.clone()), page].spacing(10);
    if let Some(band) = error_band(&state.error) {
        right = right.push(band);
    }
    let footer = row![
        button(text("?").size(12)).on_press(msg(ParcelDialogMsg::Help("site"))).style(button_style(false)).padding([5, 11]),
        Space::new().width(Fill),
        dialog_button(t!("Apply"), msg(ParcelDialogMsg::SiteApply), false),
        dialog_button(t!("Cancel"), msg(ParcelDialogMsg::SiteCancel), false),
        crate::ui::style::form::dialog_button_styled_opt(t!("OK"), Some(msg(ParcelDialogMsg::SiteOk)), button::primary),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let nav = container(nav).padding([4, 0]).height(Fill).style(|theme: &Theme| container::Style {
        background: Some(Background::Color(theme.palette().background.weak.color)),
        border: Border { radius: 6.0.into(), ..Default::default() },
        ..Default::default()
    });
    column![row![nav, scrollable(right).height(Fill).width(Fill)].spacing(12).height(Fill), footer].spacing(10).padding([10, 12]).width(sizing.width).into()
}

pub fn view_row<'a>(state: &'a RowWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    let field = |value: &'a str, on: fn(String) -> ParcelDialogMsg| text_input("", value).size(11).padding([4, 8]).width(Length::Fixed(120.0)).style(field_style).on_input(move |s| msg(on(s)));
    let line = |label: String, content: Element<'a, Message>| -> Element<'a, Message> {
        row![small(label).width(Fill), content].spacing(8).align_y(iced::Center).into()
    };
    let method = |current: Cleanup, on: fn(String) -> ParcelDialogMsg| -> Element<'a, Message> {
        pick_list(Some(t!(current.label()).into_owned()), Cleanup::ALL.iter().map(|c| t!(c.label()).into_owned()).collect::<Vec<_>>(), |s: &String| s.clone())
            .on_select(move |s| msg(on(s)))
            .text_size(11)
            .padding([4, 8])
            .width(Length::Fixed(120.0))
            .into()
    };
    let mut body = column![
        heading(PARCEL_ICON, t!("Create Right Of Way").into_owned(), t!("Parcels along the site's alignments, offset to both sides.").into_owned()),
        card(
            t!("Create Parcel Right of Way").into_owned(),
            line(t!("Offset From Alignment").into_owned(), field(&state.offset, ParcelDialogMsg::RowOffset).into()),
        ),
        card(
            t!("Cleanup at Parcel Boundaries").into_owned(),
            column![
                line(t!("Fillet Radius at Parcel Boundary Intersections").into_owned(), field(&state.boundary_radius, ParcelDialogMsg::RowBoundaryRadius).into()),
                line(t!("Cleanup Method").into_owned(), method(state.boundary_method, ParcelDialogMsg::RowBoundaryMethod)),
            ]
            .spacing(6),
        ),
        card(
            t!("Cleanup at Alignment Intersections").into_owned(),
            column![
                line(t!("Fillet Radius at Alignment Intersections").into_owned(), field(&state.alignment_radius, ParcelDialogMsg::RowAlignmentRadius).into()),
                line(t!("Cleanup Method").into_owned(), method(state.alignment_method, ParcelDialogMsg::RowAlignmentMethod)),
            ]
            .spacing(6),
        ),
    ]
    .spacing(10);
    if let Some(band) = error_band(&state.error) {
        body = body.push(band);
    }
    column![scrollable(body).height(Fill), footer("row", msg(ParcelDialogMsg::RowOk))].spacing(10).padding([10, 12]).width(sizing.width).into()
}

macro_rules! tool_icon {
    ($name:literal) => {
        include_bytes!(concat!("../../../../../assets/icons/civil/parcel/", $name, ".svg"))
    };
}

/// One toolbar button: its icon, tooltip and message; `on` marks the
/// running tool.
fn tool_button<'a>(icon: &'static [u8], tip: &'static str, m: Option<ParcelDialogMsg>, on: bool) -> Element<'a, Message> {
    tooltip(
        button(crate::ui::icons::themed(icon, 16.0)).on_press_maybe(m.map(msg)).style(button_style(on)).padding([4, 6]),
        container(small(t!(tip).into_owned())).padding(4).style(container::rounded_box),
        tooltip::Position::Bottom,
    )
    .into()
}

/// A split button: the face runs its current item, the arrow opens the list.
fn split<'a>(state: &'a ParcelLayoutTools, menu: LayoutMenu, current: usize, icon: &'static [u8]) -> Element<'a, Message> {
    let (tool, tip) = layout_menu(menu)[current];
    let on = state.current == Some(tool);
    row![
        tool_button(icon, tip, Some(ParcelDialogMsg::Tool(tool)), on),
        button(text("▾").size(10)).on_press(msg(ParcelDialogMsg::Menu(menu))).style(button_style(state.menu == Some(menu))).padding([4, 3]),
    ]
    .spacing(0)
    .into()
}

fn bar<'a>() -> Element<'a, Message> {
    container(Space::new().width(1).height(20)).style(|th: &Theme| container::Style {
        background: Some(Background::Color(th.palette().background.strong.color)),
        ..Default::default()
    })
    .into()
}

/// The pallet: the tools, the open list, the status line and (expanded)
/// the parameter grid.
pub fn view_layout_tools<'a>(state: &'a ParcelLayoutTools) -> Element<'a, Message> {
    let current = |tool: &'static str| state.current == Some(tool);
    let tools = row![
        tool_button(tool_icon!("create"), "Create Parcel", Some(ParcelDialogMsg::Tool("CREATE")), false),
        bar(),
        tool_button(tool_icon!("fixedline"), "Add Fixed Line - Two Points", Some(ParcelDialogMsg::Tool("FIXEDLINE")), current("FIXEDLINE")),
        split(state, LayoutMenu::Curve, state.curve, if state.curve == 0 { tool_icon!("curve3") } else { tool_icon!("curve2r") }),
        tool_button(tool_icon!("tangents"), "Draw Tangent-Tangent with No Curves", Some(ParcelDialogMsg::Tool("TANGENTS")), current("TANGENTS")),
        split(state, LayoutMenu::Slide, state.slide, tool_icon!("slide")),
        bar(),
        split(state, LayoutMenu::Pi, state.pi, tool_icon!("pi")),
        tool_button(tool_icon!("deletesub"), "Delete Sub-entity", Some(ParcelDialogMsg::Tool("DELETESUB")), current("DELETESUB")),
        split(state, LayoutMenu::Union, state.union, tool_icon!("union")),
        bar(),
        tool_button(tool_icon!("picksub"), "Pick Sub-entity", Some(ParcelDialogMsg::Tool("PICKSUB")), current("PICKSUB")),
        tool_button(tool_icon!("subeditor"), "Sub-entity Editor", Some(ParcelDialogMsg::Tool("SUBEDITOR")), false),
        bar(),
        tool_button(tool_icon!("undo"), "Undo", (state.undo > 0).then_some(ParcelDialogMsg::Undo), false),
        tool_button(tool_icon!("redo"), "Redo", (state.redo > 0).then_some(ParcelDialogMsg::Redo), false),
        bar(),
        tool_button(
            if state.expanded { tool_icon!("collapse") } else { tool_icon!("expand") },
            if state.expanded { "Collapse the toolbar" } else { "Expand the toolbar" },
            Some(ParcelDialogMsg::Expand),
            false,
        ),
    ]
    .spacing(3)
    .align_y(iced::Center);
    let mut col: iced::widget::Column<'a, Message> = column![tools].spacing(6);
    if let Some(menu) = state.menu {
        let picked = match menu {
            LayoutMenu::Curve => state.curve,
            LayoutMenu::Slide => state.slide,
            LayoutMenu::Pi => state.pi,
            LayoutMenu::Union => state.union,
        };
        let items: Vec<Element<'a, Message>> = layout_menu(menu)
            .iter()
            .enumerate()
            .map(|(k, (_, label))| {
                let mark = if k == picked { "✓ " } else { "   " };
                button(small(format!("{mark}{}", t!(*label)))).on_press(msg(ParcelDialogMsg::MenuPick(menu, k))).style(button_style(false)).width(Fill).padding([3, 8]).into()
            })
            .collect();
        col = col.push(container(iced::widget::Column::with_children(items).spacing(1)).padding(3).width(Length::Fixed(300.0)).style(crate::ui::window::pdf_dialogs::well_style));
    }
    let status = match state.current {
        Some(tool) => crate::tf!("Current command: {}", tool_label(tool)).into_owned(),
        None => t!("Select a command from the layout tools").into_owned(),
    };
    col = col.push(container(small(status).style(muted_style)).padding([2, 4]).width(Fill));
    if state.expanded {
        let mut grid = column![row![small(t!("Parameter").into_owned()).width(Fill), small(t!("Value").into_owned()).width(Length::Fixed(200.0))].spacing(8)].spacing(3);
        let mut group = "";
        for (k, (g, label, _)) in LAYOUT_PARAMETERS.iter().enumerate() {
            if *g != group {
                group = g;
                grid = grid.push(text(t!(*g).into_owned()).size(11).font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT }));
            }
            let value = state.parameters.get(k).cloned().unwrap_or_default();
            let cell: Element<'a, Message> = match parameter_choices(k) {
                Some(options) => pick_list(Some(t!(value.as_str()).into_owned()), options.iter().map(|o| t!(*o).into_owned()).collect::<Vec<_>>(), |s: &String| s.clone())
                    .on_select(move |s| msg(ParcelDialogMsg::Parameter(k, s)))
                    .text_size(11)
                    .padding([2, 6])
                    .width(Length::Fixed(200.0))
                    .into(),
                None => text_input("", state.parameters.get(k).map(String::as_str).unwrap_or(""))
                    .on_input(move |s| msg(ParcelDialogMsg::Parameter(k, s)))
                    .size(11)
                    .padding([2, 6])
                    .width(Length::Fixed(200.0))
                    .style(field_style)
                    .into(),
            };
            grid = grid.push(row![small(t!(*label).into_owned()).width(Fill), cell].spacing(8).align_y(iced::Center).padding(iced::Padding { left: 12.0, ..iced::Padding::ZERO }));
        }
        col = col.push(container(grid).padding(6).width(Fill).style(crate::ui::window::pdf_dialogs::well_style));
    }
    container(col).padding(6).width(Fill).into()
}

/// The label of a layout tool keyword.
pub fn tool_label(tool: &str) -> String {
    let label = match tool {
        "CREATE" => "Create Parcel",
        "FIXEDLINE" => "Add Fixed Line - Two Points",
        "TANGENTS" => "Draw Tangent-Tangent with No Curves",
        "DELETESUB" => "Delete Sub-entity",
        "PICKSUB" => "Pick Sub-entity",
        "SUBEDITOR" => "Sub-entity Editor",
        _ => {
            return [LayoutMenu::Curve, LayoutMenu::Slide, LayoutMenu::Pi, LayoutMenu::Union]
                .iter()
                .flat_map(|m| layout_menu(*m).iter())
                .find(|(t, _)| *t == tool)
                .map(|(_, l)| t!(*l).into_owned())
                .unwrap_or_else(|| tool.to_string());
        }
    };
    t!(label).into_owned()
}

/// The pallet with its title bar.
pub fn view_layout_panel<'a>(state: &'a ParcelLayoutTools, width: f32, chrome: crate::ui::dock::Chrome) -> Element<'a, Message> {
    let title_bar = crate::ui::dock::title_bar(crate::ui::dock::PanelId::ParcelLayoutTools, t!("Parcel Layout Tools").into_owned(), chrome);
    crate::ui::kit::palette(title_bar, scrollable(view_layout_tools(state)).height(Fill), width)
}

/// Parcel Layout Parameters (the layout tools' Sub-entity Editor): the
/// Parameter | Value rows of the lot line piece Pick Sub-entity took, under
/// a Geometry heading; rows the tools do not change are muted. Empty
/// before a pick.
pub fn view_layout_parameters<'a>(state: &'a ParcelLayoutTools, width: f32, chrome: crate::ui::dock::Chrome) -> Element<'a, Message> {
    let title_bar = crate::ui::dock::title_bar(crate::ui::dock::PanelId::ParcelLayoutParameters, t!("Parcel Layout Parameters").into_owned(), chrome);
    let mut grid = column![row![small(t!("Parameter").into_owned()).width(Fill), small(t!("Value").into_owned()).width(Fill)].spacing(8)].spacing(3);
    if !state.sub_entity.is_empty() {
        grid = grid.push(text(t!("Geometry").into_owned()).size(11).font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT }));
        for (label, value, editable) in &state.sub_entity {
            let (mut l, mut v) = (small(t!(*label).into_owned()), small(t!(value.as_str()).into_owned()));
            if !editable {
                l = l.style(muted_style);
                v = v.style(muted_style);
            }
            grid = grid.push(row![l.width(Fill), v.width(Fill)].spacing(8).align_y(iced::Center).padding(iced::Padding { left: 12.0, ..iced::Padding::ZERO }));
        }
    }
    let body = container(grid).padding(6).width(Fill).style(crate::ui::window::pdf_dialogs::well_style);
    crate::ui::kit::palette(title_bar, scrollable(container(body).padding(6)).height(Fill), width)
}
