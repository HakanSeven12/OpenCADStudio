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
    pub description: String,
    pub created_by: String,
    pub created: String,
    pub modified_by: String,
    pub modified: String,
    pub error: Option<String>,
}

/// Style Detail: the Information of each style of a list.
#[derive(Debug, Clone)]
pub struct StyleDetailWindow {
    pub list: StyleList,
    pub names: Vec<String>,
    /// Description, created by, date created, last modified by, date
    /// modified.
    pub infos: Vec<[String; 5]>,
    pub current: usize,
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
}

/// Site Properties of a new site (measured fields and defaults).
#[derive(Debug, Clone)]
pub struct SitePropsWindow {
    /// 0 information, 1 3D geometry, 2 numbering.
    pub tab: usize,
    pub name: String,
    pub description: String,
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
    StyleEditDescription(String),
    StyleEditOk,
    StyleEditCancel,
    DetailStyle(String),
    DetailClose,
    RenumberSite(String),
    RenumberPickSite,
    RenumberStart(String),
    RenumberIncrement(String),
    RenumberOk,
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
    if let Some(edit) = &state.style_edit {
        return view_style_edit(edit, sizing);
    }
    if let Some(detail) = &state.style_detail {
        return view_style_detail(detail, sizing);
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
    let style = style_row(state, StyleList::Parcel, choice(picked(&state.styles, state.style), names(&state.styles), ParcelDialogMsg::Style, true), true);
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
        column![l, style_row(state, which, choice(picked(list, k), names(list), on, auto), auto)].spacing(3)
    };
    let labels = column![
        labelled(t!("Area label style").into_owned(), style_row(state, StyleList::Area, choice(picked(&state.area_labels, state.area_label), names(&state.area_labels), ParcelDialogMsg::AreaLabel, true), true)),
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
/// their pick are not offered.
fn style_row<'a>(state: &'a ParcelCreateWindow, list: StyleList, combo: Element<'a, Message>, enabled: bool) -> Element<'a, Message> {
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
    if state.style_menu != Some(list) || !enabled {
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
            item("Create New", StyleAction::New, parcel),
            item("Copy Current Selection", StyleAction::Copy, true),
            item("Edit Current Selection", StyleAction::Edit, parcel),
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
    let shown = |label: &'static str, value: &'a str| labelled(t!(label).into_owned(), text_input("", value).size(11).padding([4, 8]).style(field_style));
    let info = column![
        labelled(t!("Name").into_owned(), text_input("", &state.name).size(11).padding([4, 8]).style(field_style).on_input(|s| msg(ParcelDialogMsg::StyleEditName(s)))),
        labelled(t!("Description").into_owned(), text_input("", &state.description).size(11).padding([4, 8]).style(field_style).on_input(|s| msg(ParcelDialogMsg::StyleEditDescription(s)))),
        row![column![shown("Created by", &state.created_by)].width(Fill), column![shown("Date created", &state.created)].width(Fill)].spacing(10),
        row![column![shown("Last modified by", &state.modified_by)].width(Fill), column![shown("Date modified", &state.modified)].width(Fill)].spacing(10),
    ]
    .spacing(8);
    let mut body = column![heading(PARCEL_ICON, t!("Parcel Style").into_owned(), state.name.clone()), card(t!("Information").into_owned(), info)].spacing(10);
    if let Some(band) = error_band(&state.error) {
        body = body.push(band);
    }
    let footer = row![
        Space::new().width(Fill),
        dialog_button(t!("Cancel"), msg(ParcelDialogMsg::StyleEditCancel), false),
        crate::ui::style::form::dialog_button_styled_opt(t!("OK"), Some(msg(ParcelDialogMsg::StyleEditOk)), button::primary),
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
        labelled(t!("Style").into_owned(), pick_list(Some(current), state.names.clone(), |s: &String| s.clone()).on_select(|s| msg(ParcelDialogMsg::DetailStyle(s))).text_size(11).padding([4, 8]).width(Fill)),
        card(
            t!("Information").into_owned(),
            column![
                shown("Description", description),
                row![column![shown("Created by", created_by)].width(Fill), column![shown("Date created", created)].width(Fill)].spacing(10),
                row![column![shown("Last modified by", modified_by)].width(Fill), column![shown("Date modified", modified)].width(Fill)].spacing(10),
            ]
            .spacing(8),
        ),
    ]
    .spacing(10);
    let footer = row![Space::new().width(Fill), crate::ui::style::form::dialog_button_styled_opt(t!("OK"), Some(msg(ParcelDialogMsg::DetailClose)), button::primary)].spacing(6);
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
        body = body.push(card(
            t!("Renumber").into_owned(),
            column![
                line(t!("Starting number").into_owned(), field(&state.start, ParcelDialogMsg::RenumberStart).into()),
                line(t!("Increment value").into_owned(), field(&state.increment, ParcelDialogMsg::RenumberIncrement).into()),
            ]
            .spacing(6),
        ));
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
                labelled(t!("Description").into_owned(), text_input("", &state.description).size(11).padding([4, 8]).style(field_style).on_input(|s| msg(ParcelDialogMsg::SiteDescription(s)))),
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
