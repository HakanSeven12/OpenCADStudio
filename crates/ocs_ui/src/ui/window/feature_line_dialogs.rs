//! The windows of the Feature Line menu: Create Feature Lines (Create
//! Feature Line and Create Feature Lines from Objects) with Name Template,
//! Assign Elevations and Weed Vertices, Create Feature Line from Alignment
//! and its alignment list, Select Surface, Select Feature Line, and
//! Extract Corridor Feature Lines with its settings. Fields, defaults and
//! enabled states are the measured ones; the look is the application's.

use iced::widget::{Space, button, column, container, pick_list, row, scrollable, text, text_input, toggler, tooltip};
use iced::{Background, Border, Element, Fill, Length, Theme};

use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button, field_style};
use crate::ui::window::parcel_dialogs::SitePropsWindow;
use crate::ui::window::pdf_dialogs::card;

/// Which command Create Feature Lines serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeatureLineForm {
    /// Create Feature Line: the line is drawn after OK (Conversion options
    /// and the entity layer off).
    Draw,
    /// Create Feature Lines from Objects.
    Objects,
    /// Create Feature Line from Alignment.
    Alignment,
}

/// The layer a feature line goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerChoice {
    Named,
    Current,
    /// The layer of the object it is made from.
    Entity,
}

/// The incremental number formats of a name template.
pub const NUMBER_STYLES: [&str; 5] = ["1, 2, 3...", "01, 02, 03...", "001, 002, 003...", "0001, 0002, 0003...", "00001,00002, 00003..."];
/// The property fields a feature line name template offers.
pub const NAME_FIELDS: [&str; 2] = ["Next Counter", "Style Name"];

/// Name Template of a feature line name.
#[derive(Debug, Clone)]
pub struct NameTemplateWindow {
    pub field: usize,
    pub name: String,
    pub digits: usize,
    pub start: String,
    pub increment: String,
}

/// Assign Elevations (measured defaults: Elevation 0, insert grade breaks
/// on, relative elevation off).
#[derive(Debug, Clone)]
pub struct AssignWindow {
    /// 0 Elevation, 1 From gradings (off without gradings), 2 From surface.
    pub mode: usize,
    pub elevation: String,
    pub surfaces: Vec<String>,
    pub surface: usize,
    pub grade_breaks: bool,
    pub relative: bool,
    pub relative_value: String,
}

/// Weed Vertices: the factors and how many vertices they remove.
#[derive(Debug, Clone)]
pub struct WeedWindow {
    pub angle_on: bool,
    pub angle: String,
    /// Angle is off for a line from an alignment (measured).
    pub angle_enabled: bool,
    pub grade_on: bool,
    pub grade: String,
    pub length_on: bool,
    pub length: String,
    pub distance_on: bool,
    pub distance: String,
    /// "n of m vertices will be weeded".
    pub weeded: (usize, usize),
}

/// Create Feature Lines / Create Feature Line from Alignment.
#[derive(Debug, Clone)]
pub struct FeatureLineWindow {
    pub form: FeatureLineForm,
    /// "<None>" then the drawing's sites, then the ones the window adds.
    pub sites: Vec<String>,
    pub site: usize,
    pub name_on: bool,
    pub template: NameTemplateWindow,
    pub style_on: bool,
    pub styles: Vec<String>,
    pub style: usize,
    pub layer_choice: LayerChoice,
    pub layer: String,
    pub layers: Vec<String>,
    pub erase: bool,
    pub assign: bool,
    pub weed: bool,
    /// Create Feature Line from Alignment: the alignment's name, its
    /// profiles, the one picked, the mid-ordinate distance, the spiral
    /// tessellation factor and the dynamic link.
    pub alignment: String,
    pub profiles: Vec<String>,
    /// Each profile's kind and station range, shown under its name.
    pub profile_details: Vec<String>,
    /// Which profiles are sampled from a surface (their icon).
    pub profile_surfaces: Vec<bool>,
    /// Whether the profile list is open.
    pub profile_open: bool,
    pub profile: usize,
    pub mid_ordinate: String,
    pub spiral: String,
    pub dynamic: bool,
    pub error: Option<String>,
    /// The window shown over this one.
    pub site_props: Option<SitePropsWindow>,
    pub template_edit: Option<NameTemplateWindow>,
    pub layer_pick: bool,
    /// After OK: Assign Elevations, then Weed Vertices.
    pub assign_window: Option<AssignWindow>,
    pub weed_window: Option<WeedWindow>,
}

/// A list to pick one from (Select Alignment, Select Surface, Select
/// Feature Line).
#[derive(Debug, Clone)]
pub struct PickListWindow {
    pub kind: PickKind,
    /// Name and description of each.
    pub items: Vec<(String, String)>,
    pub picked: usize,
    /// Select Surface: the relative elevation.
    pub relative: bool,
    pub relative_value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickKind {
    Alignment,
    Surface,
    FeatureLine,
}

/// One corridor feature line of Extract Corridor Feature Lines.
#[derive(Debug, Clone)]
pub struct CorridorRow {
    pub code: String,
    pub side: String,
    pub runs: usize,
    pub on: bool,
    pub site: usize,
    pub style: usize,
    pub layer: String,
}

/// Extract Corridor Feature Lines with its settings.
#[derive(Debug, Clone)]
pub struct CorridorWindow {
    pub rows: Vec<CorridorRow>,
    pub sites: Vec<String>,
    pub styles: Vec<String>,
    pub layers: Vec<String>,
    pub join: bool,
    /// Settings: dynamic link, smoothing, name (and its template), code
    /// set style.
    pub settings_open: bool,
    pub dynamic: bool,
    pub smoothing: bool,
    pub name_on: bool,
    pub template: String,
    pub code_set_styles: Vec<String>,
    pub code_set_style: usize,
}

#[derive(Debug, Clone)]
pub enum FeatureLineDialogMsg {
    Site(String),
    NewSite,
    NameOn(bool),
    Style(String),
    StyleOn(bool),
    Layer(LayerChoice),
    LayerName(String),
    LayerPickOpen,
    LayerPicked(String),
    LayerPickCancel,
    Erase(bool),
    Assign(bool),
    Weed(bool),
    Profile(String),
    ProfileListOpen,
    MidOrdinate(String),
    Spiral(String),
    Dynamic(bool),
    TemplateOpen,
    TemplateField(String),
    TemplateInsert,
    TemplateName(String),
    TemplateDigits(String),
    TemplateStart(String),
    TemplateIncrement(String),
    TemplateOk,
    TemplateCancel,
    AssignMode(usize),
    AssignElevation(String),
    AssignSurface(String),
    AssignGradeBreaks(bool),
    AssignRelative(bool),
    AssignRelativeValue(String),
    AssignOk,
    WeedAngle(bool),
    WeedAngleValue(String),
    WeedGrade(bool),
    WeedGradeValue(String),
    WeedLength(bool),
    WeedLengthValue(String),
    WeedDistance(bool),
    WeedDistanceValue(String),
    WeedOk,
    Ok,
    ListPick(usize),
    ListPickDrawing,
    ListRelative(bool),
    ListRelativeValue(String),
    ListOk,
    RowOn(usize, bool),
    RowSite(usize, String),
    RowStyle(usize, String),
    RowLayer(usize, String),
    AllOn(bool),
    Join(bool),
    SettingsOpen,
    SettingsDynamic(bool),
    SettingsSmoothing(bool),
    SettingsName(bool),
    SettingsCodeSet(String),
    SettingsOk,
    SettingsCancel,
    Extract,
    Help(&'static str),
    DismissError,
}

fn msg(m: FeatureLineDialogMsg) -> Message {
    Message::FeatureLineDialog(m)
}

fn small<'a>(s: impl Into<String>) -> iced::widget::Text<'a> {
    text(s.into()).size(11)
}

/// A text, muted when off.
fn shown<'a>(s: String, on: bool) -> iced::widget::Text<'a> {
    if on { small(s) } else { small(s).style(muted_style) }
}

fn labelled<'a>(label: String, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    column![small(label).style(muted_style), content.into()].spacing(3).into()
}

fn choice<'a>(current: String, options: Vec<String>, on: fn(String) -> FeatureLineDialogMsg, enabled: bool) -> Element<'a, Message> {
    let list = pick_list(Some(current), options, |s: &String| s.clone()).text_size(11).padding([4, 8]).width(Fill);
    match enabled {
        true => list.on_select(move |s| msg(on(s))).into(),
        false => list.into(),
    }
}

fn field<'a>(value: &'a str, on: fn(String) -> FeatureLineDialogMsg, enabled: bool, width: f32) -> Element<'a, Message> {
    let f = text_input("", value).size(11).padding([4, 8]).width(Length::Fixed(width)).style(field_style);
    if enabled { f.on_input(move |s| msg(on(s))).into() } else { f.into() }
}

/// A label with a switch at the row's end (muted and fixed when off).
fn switch_row<'a>(label: String, on: bool, m: fn(bool) -> FeatureLineDialogMsg, enabled: bool) -> Element<'a, Message> {
    let mut l = small(label).width(Fill);
    if !enabled {
        l = l.style(muted_style);
    }
    let t = toggler(on).size(16.0);
    let t = if enabled { t.on_toggle(move |b| msg(m(b))) } else { t };
    row![l, t].spacing(8).align_y(iced::Center).into()
}

/// A label and its field on one line.
fn line<'a>(label: String, content: Element<'a, Message>, enabled: bool) -> Element<'a, Message> {
    let mut l = small(label).width(Fill);
    if !enabled {
        l = l.style(muted_style);
    }
    row![l, content].spacing(8).align_y(iced::Center).into()
}

fn error_band<'a>(error: &Option<String>) -> Option<Element<'a, Message>> {
    let error = error.clone()?;
    Some(
        container(
            row![
                small(error),
                Space::new().width(Fill),
                button(crate::ui::icons::themed(crate::ui::icons::CLOSE, 10.0)).on_press(msg(FeatureLineDialogMsg::DismissError)).style(button_style(false)).padding([1, 6]),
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

fn footer<'a>(help: &'static str, ok_label: &'static str, ok: Message, cancel: Message) -> Element<'a, Message> {
    row![
        button(text("?").size(12)).on_press(msg(FeatureLineDialogMsg::Help(help))).style(button_style(false)).padding([5, 11]),
        Space::new().width(Fill),
        dialog_button(t!("Cancel"), cancel, false),
        crate::ui::style::form::dialog_button_styled_opt(
            t!(ok_label),
            Some(crate::ui::style::form::on_enter(ok)),
            button::primary
        ),
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}

static LINE_ICON: &[u8] = include_bytes!("../../../../../assets/icons/civil/featureline.svg");
static ALIGNMENT_ICON: &[u8] = include_bytes!("../../../../../assets/icons/civil/alignment.svg");
static CORRIDOR_ICON: &[u8] = include_bytes!("../../../../../assets/icons/civil/corridor.svg");
static NEW_ICON: &[u8] = include_bytes!("../../../../../assets/icons/ui/plus.svg");
static LAYER_ICON: &[u8] = include_bytes!("../../../../../assets/icons/bylayer.svg");
static PICK_ICON: &[u8] = include_bytes!("../../../../../assets/icons/blocks/select_objects.svg");
static EDIT_ICON: &[u8] = include_bytes!("../../../../../assets/icons/ui/pencil.svg");
static PROFILE_ICON: &[u8] = include_bytes!("../../../../../assets/icons/civil/profile.svg");
static UP_ICON: &[u8] = include_bytes!("../../../../../assets/icons/ui/tri_up.svg");
static DOWN_ICON: &[u8] = include_bytes!("../../../../../assets/icons/ui/tri_down.svg");
static SURFACE_PROFILE_ICON: &[u8] = include_bytes!("../../../../../assets/icons/civil/surfaceprofile.svg");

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
        column![text(title).size(13).font(iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT }), small(line).style(muted_style)].spacing(3),
    ]
    .spacing(10)
    .align_y(iced::Center)
    .into()
}

fn icon_button<'a>(icon: &'static [u8], tip: &'static str, on: Option<FeatureLineDialogMsg>) -> Element<'a, Message> {
    tooltip(
        button(crate::ui::icons::themed(icon, 13.0)).on_press_maybe(on.map(msg)).style(button_style(false)).padding([3, 7]),
        container(small(t!(tip).into_owned())).padding(4).style(container::rounded_box),
        tooltip::Position::Top,
    )
    .into()
}

/// The form's title and its explaining line.
pub fn title_of(form: FeatureLineForm) -> &'static str {
    match form {
        FeatureLineForm::Draw | FeatureLineForm::Objects => "Create Feature Lines",
        FeatureLineForm::Alignment => "Create Feature Line from Alignment",
    }
}

/// Create Feature Lines / Create Feature Line from Alignment, or the
/// window shown over it.
pub fn view_create<'a>(state: &'a FeatureLineWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    if let Some(props) = &state.site_props {
        return crate::ui::window::parcel_dialogs::view_site_edit(props, &state.layers, sizing);
    }
    if let Some(tpl) = &state.template_edit {
        return view_template(tpl, sizing);
    }
    if state.layer_pick {
        return view_layer_pick(state, sizing);
    }
    if let Some(w) = &state.assign_window {
        return view_assign(w, sizing);
    }
    if let Some(w) = &state.weed_window {
        return view_weed(w, sizing);
    }
    use FeatureLineDialogMsg as M;
    let alignment = state.form == FeatureLineForm::Alignment;
    let (icon, line_text) = match state.form {
        FeatureLineForm::Draw => (LINE_ICON, t!("The line is drawn point by point after OK.")),
        FeatureLineForm::Objects => (LINE_ICON, t!("The selected lines, arcs and polylines become feature lines.")),
        FeatureLineForm::Alignment => (ALIGNMENT_ICON, crate::tf!("Alignment: {}", state.alignment)),
    };
    let site = row![
        choice(state.sites.get(state.site).cloned().unwrap_or_default(), state.sites.clone(), M::Site, true),
        icon_button(NEW_ICON, "Create a new site", Some(M::NewSite)),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let name = column![
        switch_row(t!("Name").into_owned(), state.name_on, M::NameOn, true),
        row![
            container(shown(state.template.name.clone(), state.name_on))
                .padding([4, 8])
                .width(Fill)
                .style(crate::ui::window::pdf_dialogs::card_style),
            icon_button(EDIT_ICON, "Name Template", state.name_on.then_some(M::TemplateOpen)),
        ]
        .spacing(6)
        .align_y(iced::Center),
    ]
    .spacing(6);
    let style = column![
        switch_row(t!("Style").into_owned(), state.style_on, M::StyleOn, true),
        choice(state.styles.get(state.style).cloned().unwrap_or_default(), state.styles.clone(), M::Style, state.style_on),
    ]
    .spacing(6);
    let layer_choice = |label: String, c: LayerChoice, enabled: bool| -> Element<'a, Message> {
        let on = state.layer_choice == c;
        let mut l = small(label);
        if !enabled {
            l = l.style(muted_style);
        }
        button(row![text(if on { "●" } else { "○" }).size(11), l].spacing(6).align_y(iced::Center))
            .on_press_maybe(enabled.then(|| msg(M::Layer(c))))
            .style(button_style(false))
            .padding([3, 6])
            .into()
    };
    let named = row![
        layer_choice(String::new(), LayerChoice::Named, true),
        choice(state.layer.clone(), state.layers.clone(), M::LayerName, state.layer_choice == LayerChoice::Named),
        icon_button(LAYER_ICON, "Layer", (state.layer_choice == LayerChoice::Named).then_some(M::LayerPickOpen)),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let mut layers = column![named, layer_choice(t!("Use current layer").into_owned(), LayerChoice::Current, true)].spacing(4);
    if !alignment {
        // Measured: off when the line is drawn.
        layers = layers.push(layer_choice(t!("Use selected entity layer").into_owned(), LayerChoice::Entity, state.form == FeatureLineForm::Objects));
    }
    let head = heading(icon, t!(title_of(state.form)).into_owned(), line_text.into_owned());
    let mut body = match state.form {
        FeatureLineForm::Alignment => {
            let profile = column![
                row![profile_face(state), icon_button(PICK_ICON, "Pick from drawing", None)].spacing(6).align_y(iced::Center),
                profile_list(state),
                line(t!("Mid-ordinate distance").into_owned(), field(&state.mid_ordinate, M::MidOrdinate, true, 110.0), true),
                switch_row(t!("Weed points").into_owned(), state.weed, M::Weed, true),
            ]
            .spacing(6);
            let alignment = column![
                line(t!("Spiral tessellation factor").into_owned(), field(&state.spiral, M::Spiral, true, 110.0), true),
                switch_row(t!("Create dynamic link to the alignment").into_owned(), state.dynamic, M::Dynamic, true),
            ]
            .spacing(6);
            // Two columns: Site | Name, Profile | Style, Layer | Alignment.
            let pair = |a: Element<'a, Message>, b: Element<'a, Message>| -> Element<'a, Message> {
                row![container(a).width(Fill), container(b).width(Fill)].spacing(10).into()
            };
            column![
                head,
                pair(card(t!("Site").into_owned(), site), card(t!("Name").into_owned(), name)),
                pair(card(t!("Profile").into_owned(), profile), card(t!("Style").into_owned(), style)),
                pair(card(t!("Layer").into_owned(), layers), card(t!("Alignment").into_owned(), alignment)),
            ]
            .spacing(10)
        }
        FeatureLineForm::Draw => draw_form(state, head, site.into(), layers.into()),
        FeatureLineForm::Objects => column![
            head,
            card(t!("Site").into_owned(), site),
            card(t!("Name").into_owned(), name),
            card(t!("Style").into_owned(), style),
            card(t!("Layer").into_owned(), layers),
            card(
                t!("Conversion options").into_owned(),
                column![
                    switch_row(t!("Erase existing entities").into_owned(), state.erase, M::Erase, true),
                    switch_row(t!("Assign elevations").into_owned(), state.assign, M::Assign, true),
                    switch_row(t!("Weed points").into_owned(), state.weed, M::Weed, true),
                ]
                .spacing(6),
            ),
        ]
        .spacing(10),
    };
    if let Some(band) = error_band(&state.error) {
        body = body.push(band);
    }
    column![scrollable(body).height(Fill), footer("create", "OK", msg(M::Ok), Message::CloseModal)].spacing(10).padding([10, 12]).width(sizing.width).into()
}

fn draw_form<'a>(
    state: &'a FeatureLineWindow,
    head: Element<'a, Message>,
    site: Element<'a, Message>,
    layers: Element<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    use FeatureLineDialogMsg as M;
    // One card, the label before each field; the conversion options
    // (off when the line is drawn, measured) are left out with a note.
    let label = |s: &'static str| -> Element<'a, Message> { small(t!(s).into_owned()).width(Length::Fixed(70.0)).into() };
    let name_line = row![
        toggler(state.name_on).size(16.0).on_toggle(|b| msg(M::NameOn(b))),
        container(shown(state.template.name.clone(), state.name_on)).padding([4, 8]).width(Fill).style(crate::ui::window::pdf_dialogs::card_style),
        icon_button(EDIT_ICON, "Name Template", state.name_on.then_some(M::TemplateOpen)),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let style_line = row![
        toggler(state.style_on).size(16.0).on_toggle(|b| msg(M::StyleOn(b))),
        choice(state.styles.get(state.style).cloned().unwrap_or_default(), state.styles.clone(), M::Style, state.style_on),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let fields = column![
        row![label("Site"), site].spacing(8).align_y(iced::Center),
        row![label("Name"), name_line].spacing(8).align_y(iced::Center),
        row![label("Style"), style_line].spacing(8).align_y(iced::Center),
        row![label("Layer"), layers].spacing(8),
    ]
    .spacing(8);
    column![
        head,
        container(fields).padding([10, 12]).width(Fill).style(crate::ui::window::pdf_dialogs::card_style),
        small(t!("Conversion options apply only when converting existing objects.").into_owned()).style(muted_style),
    ]
    .spacing(10)
}

/// The profile list's face: the picked profile, opening the list.
fn profile_face<'a>(state: &'a FeatureLineWindow) -> Element<'a, Message> {
    let current = state.profiles.get(state.profile).cloned().unwrap_or_default();
    button(row![small(current).width(Fill), crate::ui::icons::themed(if state.profile_open { UP_ICON } else { DOWN_ICON }, 11.0)].spacing(6).align_y(iced::Center))
        .on_press(msg(FeatureLineDialogMsg::ProfileListOpen))
        .style(button_style(state.profile_open))
        .padding([4, 8])
        .width(Fill)
        .into()
}

/// The open profile list: each profile on two lines, its name over its
/// kind and station range, in the reference's order, then the count.
fn profile_list<'a>(state: &'a FeatureLineWindow) -> Element<'a, Message> {
    if !state.profile_open {
        return Space::new().into();
    }
    let rows = column(state.profiles.iter().enumerate().map(|(i, name)| {
        let detail = state.profile_details.get(i).cloned().unwrap_or_default();
        let surface = state.profile_surfaces.get(i).copied().unwrap_or(false);
        let icon = crate::ui::icons::themed(if surface { SURFACE_PROFILE_ICON } else { PROFILE_ICON }, 14.0);
        button(row![icon, column![small(name.clone()), text(detail).size(10).style(muted_style)].spacing(1)].spacing(8).align_y(iced::Center))
            .on_press(msg(FeatureLineDialogMsg::Profile(name.clone())))
            .style(button_style(i == state.profile))
            .width(Fill)
            .padding([3, 8])
            .into()
    }))
    .spacing(1);
    let count = small(crate::tf!("{} profiles on {}", state.profiles.len(), state.alignment).into_owned()).style(muted_style);
    container(column![rows, count].spacing(6)).padding(4).width(Fill).style(crate::ui::window::pdf_dialogs::card_style).into()
}

fn view_layer_pick<'a>(state: &'a FeatureLineWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    use FeatureLineDialogMsg as M;
    let rows = column(state.layers.iter().map(|l| button(small(l.clone())).on_press(msg(M::LayerPicked(l.clone()))).style(button_style(*l == state.layer)).width(Fill).padding([4, 10]).into())).spacing(2);
    let footer = row![Space::new().width(Fill), dialog_button(t!("Cancel"), msg(M::LayerPickCancel), false)].spacing(6);
    column![heading(LAYER_ICON, t!("Layer").into_owned(), state.layer.clone()), card(t!("Layers").into_owned(), scrollable(rows).height(Fill)), footer].spacing(10).padding([10, 12]).width(sizing.width).into()
}

/// Name Template: the property fields, the name, the number format.
fn view_template<'a>(state: &'a NameTemplateWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    use FeatureLineDialogMsg as M;
    let fields: Vec<String> = NAME_FIELDS.iter().map(|f| t!(*f).into_owned()).collect();
    let styles: Vec<String> = NUMBER_STYLES.iter().map(|s| s.to_string()).collect();
    let body = column![
        heading(LINE_ICON, t!("Name Template").into_owned(), t!("The name the feature lines take.").into_owned()),
        card(
            t!("Name formatting template").into_owned(),
            column![
                labelled(
                    t!("Property fields").into_owned(),
                    row![
                        pick_list(fields.get(state.field).cloned(), fields.clone(), |s: &String| s.clone()).on_select(|s| msg(M::TemplateField(s))).text_size(11).padding([4, 8]).width(Fill),
                        button(small(t!("Insert").into_owned())).on_press(msg(M::TemplateInsert)).style(button_style(false)).padding([4, 10]),
                    ]
                    .spacing(6)
                    .align_y(iced::Center)
                ),
                labelled(t!("Name").into_owned(), text_input("", &state.name).size(11).padding([4, 8]).width(Fill).style(field_style).on_input(|s| msg(M::TemplateName(s)))),
            ]
            .spacing(8)
        ),
        card(
            t!("Incremental number format").into_owned(),
            column![
                labelled(t!("Number style").into_owned(), pick_list(styles.get(state.digits.saturating_sub(1)).cloned(), styles.clone(), |s: &String| s.clone()).on_select(|s| msg(M::TemplateDigits(s))).text_size(11).padding([4, 8]).width(Fill)),
                row![
                    column![labelled(t!("Starting number").into_owned(), field(&state.start, M::TemplateStart, true, 130.0))].width(Fill),
                    column![labelled(t!("Increment value").into_owned(), field(&state.increment, M::TemplateIncrement, true, 130.0))].width(Fill),
                ]
                .spacing(10),
            ]
            .spacing(8)
        ),
    ]
    .spacing(10);
    column![scrollable(body).height(Fill), footer("template", "OK", msg(M::TemplateOk), msg(M::TemplateCancel))].spacing(10).padding([10, 12]).width(sizing.width).into()
}

/// Assign Elevations.
fn view_assign<'a>(state: &'a AssignWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    use FeatureLineDialogMsg as M;
    let option = |label: String, k: usize, enabled: bool| -> Element<'a, Message> {
        let on = state.mode == k;
        let mut l = small(label);
        if !enabled {
            l = l.style(muted_style);
        }
        button(row![text(if on { "●" } else { "○" }).size(11), l].spacing(6).align_y(iced::Center))
            .on_press_maybe(enabled.then(|| msg(M::AssignMode(k))))
            .style(button_style(false))
            .padding([3, 6])
            .into()
    };
    let surface = state.mode == 2;
    let body = column![
        heading(LINE_ICON, t!("Assign Elevations").into_owned(), t!("The elevations the new feature lines take.").into_owned()),
        card(
            t!("Options").into_owned(),
            column![
                row![option(t!("Elevation").into_owned(), 0, true), Space::new().width(Fill), field(&state.elevation, M::AssignElevation, state.mode == 0, 120.0)].align_y(iced::Center),
                // Measured: off without gradings on the site.
                option(t!("From gradings").into_owned(), 1, false),
                option(t!("From surface").into_owned(), 2, !state.surfaces.is_empty()),
                choice(state.surfaces.get(state.surface).cloned().unwrap_or_default(), state.surfaces.clone(), M::AssignSurface, surface),
                switch_row(t!("Insert intermediate grade break points").into_owned(), state.grade_breaks, M::AssignGradeBreaks, surface),
                row![switch_row(t!("Relative elevation to surface").into_owned(), state.relative, M::AssignRelative, surface), field(&state.relative_value, M::AssignRelativeValue, surface && state.relative, 100.0)].spacing(8).align_y(iced::Center),
            ]
            .spacing(6)
        ),
    ]
    .spacing(10);
    column![scrollable(body).height(Fill), footer("assign", "OK", msg(M::AssignOk), Message::CloseModal)].spacing(10).padding([10, 12]).width(sizing.width).into()
}

/// Weed Vertices.
fn view_weed<'a>(state: &'a WeedWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    use FeatureLineDialogMsg as M;
    let factor = |label: &'static str, on: bool, value: &'a str, m: fn(bool) -> M, v: fn(String) -> M, enabled: bool| -> Element<'a, Message> {
        row![switch_row(t!(label).into_owned(), on, m, enabled), field(value, v, enabled && on, 110.0)].spacing(8).align_y(iced::Center).into()
    };
    let body = column![
        heading(LINE_ICON, t!("Weed Vertices").into_owned(), crate::tf!("{} of {} vertices will be weeded", state.weeded.0, state.weeded.1).into_owned()),
        card(
            t!("Weeding Factors").into_owned(),
            column![
                factor("Angle", state.angle_on, &state.angle, M::WeedAngle, M::WeedAngleValue, state.angle_enabled),
                factor("Grade", state.grade_on, &state.grade, M::WeedGrade, M::WeedGradeValue, true),
                factor("Length", state.length_on, &state.length, M::WeedLength, M::WeedLengthValue, true),
            ]
            .spacing(6)
        ),
        card(t!("Close Point Removal").into_owned(), factor("3D distance", state.distance_on, &state.distance, M::WeedDistance, M::WeedDistanceValue, true)),
    ]
    .spacing(10);
    column![scrollable(body).height(Fill), footer("weed", "OK", msg(M::WeedOk), Message::CloseModal)].spacing(10).padding([10, 12]).width(sizing.width).into()
}

/// Select Alignment / Select Surface / Select Feature Line.
pub fn view_pick_list<'a>(state: &'a PickListWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    use FeatureLineDialogMsg as M;
    let (icon, title) = match state.kind {
        PickKind::Alignment => (ALIGNMENT_ICON, "Select Alignment"),
        PickKind::Surface => (LINE_ICON, "Select Surface"),
        PickKind::FeatureLine => (LINE_ICON, "Select Feature Line"),
    };
    let rows = column(state.items.iter().enumerate().map(|(k, (name, description))| {
        button(row![small(name.clone()).width(Fill), small(description.clone()).style(muted_style).width(Fill)].spacing(8))
            .on_press(msg(M::ListPick(k)))
            .style(button_style(k == state.picked))
            .width(Fill)
            .padding([4, 10])
            .into()
    }))
    .spacing(2);
    let head = row![small(t!("Name").into_owned()).style(muted_style).width(Fill), small(t!("Description").into_owned()).style(muted_style).width(Fill), icon_button(PICK_ICON, "Pick from drawing", Some(M::ListPickDrawing))].spacing(8).align_y(iced::Center);
    let mut body = column![heading(icon, t!(title).into_owned(), state.items.get(state.picked).map(|i| i.0.clone()).unwrap_or_default()), card(t!("List").into_owned(), column![head, scrollable(rows).height(Fill)].spacing(6))].spacing(10);
    if state.kind == PickKind::Surface {
        body = body.push(row![
            switch_row(t!("Relative elevation to surface").into_owned(), state.relative, M::ListRelative, true),
            field(&state.relative_value, M::ListRelativeValue, state.relative, 100.0),
        ]
        .spacing(8)
        .align_y(iced::Center));
    }
    column![body.height(Fill), footer("list", "OK", msg(M::ListOk), Message::CloseModal)].spacing(10).padding([10, 12]).width(sizing.width).into()
}

/// Extract Corridor Feature Lines, or its settings.
pub fn view_corridor<'a>(state: &'a CorridorWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    use FeatureLineDialogMsg as M;
    if state.settings_open {
        let body = column![
            heading(CORRIDOR_ICON, t!("Extract Corridor Feature Line Settings").into_owned(), t!("What the extracted feature lines keep.").into_owned()),
            card(
                t!("Settings").into_owned(),
                column![
                    switch_row(t!("Dynamic link to corridor").into_owned(), state.dynamic, M::SettingsDynamic, true),
                    switch_row(t!("Apply Smoothing").into_owned(), state.smoothing, M::SettingsSmoothing, true),
                    switch_row(t!("Name").into_owned(), state.name_on, M::SettingsName, true),
                    container(shown(state.template.clone(), state.name_on)).padding([4, 8]).width(Fill).style(crate::ui::window::pdf_dialogs::card_style),
                ]
                .spacing(6)
            ),
            card(t!("Code Set Style").into_owned(), choice(state.code_set_styles.get(state.code_set_style).cloned().unwrap_or_default(), state.code_set_styles.clone(), M::SettingsCodeSet, true)),
        ]
        .spacing(10);
        return column![scrollable(body).height(Fill), footer("corridor-settings", "OK", msg(M::SettingsOk), msg(M::SettingsCancel))].spacing(10).padding([10, 12]).width(sizing.width).into();
    }
    let all = state.rows.iter().all(|r| r.on);
    let head = row![
        toggler(all).size(14.0).on_toggle(|b| msg(M::AllOn(b))),
        small(t!("Feature Line").into_owned()).style(muted_style).width(Length::FillPortion(3)),
        small(t!("Side").into_owned()).style(muted_style).width(Length::FillPortion(1)),
        small(t!("Site").into_owned()).style(muted_style).width(Length::FillPortion(2)),
        small(t!("Style").into_owned()).style(muted_style).width(Length::FillPortion(3)),
        small(t!("Layer").into_owned()).style(muted_style).width(Length::FillPortion(3)),
    ]
    .spacing(8)
    .align_y(iced::Center);
    let rows = column(state.rows.iter().enumerate().map(|(k, r)| {
        let pick = |current: String, options: Vec<String>, on: Box<dyn Fn(String) -> M>| -> Element<'a, Message> {
            pick_list(Some(current), options, |s: &String| s.clone()).on_select(move |s| msg(on(s))).text_size(11).padding([3, 6]).width(Fill).into()
        };
        row![
            toggler(r.on).size(14.0).on_toggle(move |b| msg(M::RowOn(k, b))),
            small(format!("{} ({})", r.code, r.runs)).width(Length::FillPortion(3)),
            small(r.side.clone()).style(muted_style).width(Length::FillPortion(1)),
            container(pick(state.sites.get(r.site).cloned().unwrap_or_default(), state.sites.clone(), Box::new(move |s| M::RowSite(k, s)))).width(Length::FillPortion(2)),
            container(pick(state.styles.get(r.style).cloned().unwrap_or_default(), state.styles.clone(), Box::new(move |s| M::RowStyle(k, s)))).width(Length::FillPortion(3)),
            container(pick(r.layer.clone(), state.layers.clone(), Box::new(move |s| M::RowLayer(k, s)))).width(Length::FillPortion(3)),
        ]
        .spacing(8)
        .align_y(iced::Center)
        .into()
    }))
    .spacing(4);
    let picked = state.rows.iter().filter(|r| r.on).count();
    let body = column![
        row![
            heading(CORRIDOR_ICON, t!("Extract Corridor Feature Lines").into_owned(), crate::tf!("{} of {} feature lines selected", picked, state.rows.len()).into_owned()),
            Space::new().width(Fill),
            button(small(t!("Settings...").into_owned())).on_press(msg(M::SettingsOpen)).style(button_style(false)).padding([4, 10]),
        ]
        .align_y(iced::Center),
        card(t!("Feature lines").into_owned(), column![head, scrollable(rows).height(Fill)].spacing(6)),
        switch_row(t!("Join feature lines in adjacent regions").into_owned(), state.join, M::Join, true),
    ]
    .spacing(10);
    column![body.height(Fill), footer("corridor", "Extract", msg(M::Extract), Message::CloseModal)].spacing(10).padding([10, 12]).width(sizing.width).into()
}
