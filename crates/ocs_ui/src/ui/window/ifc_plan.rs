use std::sync::Arc;

pub mod preview;

use iced::widget::{button, column, container, row, scrollable, text, text_input};
use iced::{Element, Fill};

use crate::ifc_plan::PlanModel;
use crate::ui::message::Message;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt, field_style};
use crate::ui::window::import_dialogs::{ImportDialogMsg, ReadTicket};

use super::pdf_dialogs::{card, well_style};
use crate::entities::{
    common::{parse_typed_length, unit_context, with_unit_context, UnitContext},
    units::insunits_to_mm,
};
use crate::ifc_plan::layers::LayerMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    Lines,
    Block,
    Xref,
    /// A section or an elevation on a layout, drawn again by VIEWUPDATE.
    View,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Location {
    Origin,
    Pick,
    Coordinates,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub output: Output,
    pub location: Location,
    pub layers: LayerMode,
    pub host_units: i16,
    pub x: String,
    pub y: String,
    pub rotation: String,
    pub show_layers: bool,
    pub hatch_cut: bool,
    /// Of a drawing view, as typed; empty for one that fits the sheet.
    pub scale: String,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            output: Output::Lines,
            location: Location::Origin,
            layers: LayerMode::Standard,
            host_units: 6,
            x: "0".into(),
            y: "0".into(),
            rotation: "0".into(),
            show_layers: false,
            hatch_cut: false,
            scale: String::new(),
        }
    }
}

impl Options {
    /// Always degrees counterclockwise, independent of ANGBASE, ANGDIR and AUNITS.
    pub fn rotation_degrees(&self) -> Option<f64> {
        crate::entities::common::parse_typed_degrees(&self.rotation)
            .map(|degrees| degrees.rem_euclid(360.0))
    }
}

#[derive(Debug, Clone)]
pub enum Setting {
    Output(Output),
    Location(Location),
    Layers(LayerMode),
    X(String),
    Y(String),
    Rotation(String),
    Preset(u16),
    Details,
    HatchCut(bool),
    Scale(String),
}

fn symbol(code: i16) -> &'static str {
    match code {
        4 => "mm",
        5 => "cm",
        6 => "m",
        1 => "in",
        2 => "ft",
        _ => crate::entities::units::insunits_name(code),
    }
}
fn length(text: &str, code: i16) -> Option<f64> {
    let value = with_unit_context(
        UnitContext {
            insunits: code,
            ..unit_context()
        },
        || parse_typed_length(text),
    )?;
    value.is_finite().then_some(value)
}
impl IfcPlanDialog {
    pub fn coordinate_unit(&self) -> i16 {
        if insunits_to_mm(self.options.host_units).is_some() {
            self.options.host_units
        } else {
            4
        }
    }

    pub fn change(&mut self, action: Setting) {
        match action {
            Setting::Output(v) => self.options.output = v,
            Setting::Location(v) => self.options.location = v,
            Setting::Layers(v) => self.options.layers = v,
            Setting::X(v) => self.options.x = v,
            Setting::Y(v) => self.options.y = v,
            Setting::Rotation(v) => self.options.rotation = v,
            Setting::Preset(v) => self.options.rotation = v.to_string(),
            Setting::Details => self.options.show_layers = !self.options.show_layers,
            Setting::HatchCut(v) => self.options.hatch_cut = v,
            Setting::Scale(v) => self.options.scale = v,
        }
    }
    /// Both picked and typed positions are expressed in host drawing coordinates.
    pub fn position(&self) -> Option<[f64; 2]> {
        if let Some(pt) = self.picked {
            return Some(pt);
        }
        if self.options.location != Location::Coordinates {
            return Some([0.; 2]);
        }
        let unit = self.coordinate_unit();
        Some([
            length(&self.options.x, unit)?,
            length(&self.options.y, unit)?,
        ])
    }
}

#[derive(Debug, Clone)]
pub enum IfcPlanMsg {
    Preview(preview::Event),
    Setting(Setting),
    Browse,
    Picked(ReadTicket, Option<String>),
    Loaded(ReadTicket, Result<Arc<PlanModel>, String>),
    Storey(StoreyChoice),
    Height(String),
    Depth(String),
    Import,
    Generated(ReadTicket, Result<Arc<ocs_io::ifc_plan::CadPlan>, String>),
    XrefGenerated(
        ReadTicket,
        Result<Arc<crate::io::xref::ifc_slice::Ready>, String>,
    ),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreyChoice {
    pub index: usize,
    pub label: String,
}

/// The last successful import in this Studio session.
pub struct PreviousIfcPlan {
    #[cfg(target_arch = "wasm32")]
    worker: Arc<ocs_io::io::web_worker::ifc::Session>,
    path: std::path::PathBuf,
    options: Options,
    filename: String,
    model: Arc<PlanModel>,
    selected: Option<StoreyChoice>,
    vertical: Option<crate::ifc_plan::preview::Vertical>,
    saved_plan: Option<(String, String, Output)>,
    top: Option<iced::widget::image::Handle>,
    height: String,
    depth: String,
    warning: Option<String>,
}

#[derive(Clone)]
pub struct IfcXrefTarget {
    pub path: std::path::PathBuf,
    pub tab_id: u64,
    pub document_generation: u64,
}

// The worker holds only the shared signal. Moving the dialog into a tool
// window keeps this owner alive. Closing or replacing it cancels that read.
#[derive(Default)]
struct DialogLoad(crate::ifc_plan::IfcLoadCancellation);

impl Drop for DialogLoad {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

#[cfg(target_arch = "wasm32")]
pub struct WebPlacement;

#[cfg(target_arch = "wasm32")]
impl WebPlacement {
    fn show(text: Option<&str>) {
        if let Some(status) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("ifc-placement"))
        {
            status.set_text_content(text);
        }
    }

    pub fn begin() -> Self {
        Self::show(Some(&crate::tr!("ifc-xref", "attaching")));
        Self
    }
}

#[cfg(target_arch = "wasm32")]
impl Drop for WebPlacement {
    fn drop(&mut self) {
        Self::show(None);
    }
}

pub struct IfcPlanDialog {
    pub vertical: Option<crate::ifc_plan::preview::Vertical>,
    pub angle_text: String,
    pub span: [f64; 2],
    pub radius: f64,
    saved_plan: Option<(String, String, Output)>,
    #[cfg(target_arch = "wasm32")]
    pub web_placement: Option<WebPlacement>,
    #[cfg(target_arch = "wasm32")]
    pub worker: Arc<ocs_io::io::web_worker::ifc::Session>,
    load: DialogLoad,
    pub preview: preview::State,
    pub options: Options,
    pub target: Option<IfcXrefTarget>,
    pub drawing: String,
    /// Whether the drawing shows a layout in paper space, where drawing views go.
    pub on_layout: bool,
    pub current_layer: String,
    pub picked: Option<[f64; 2]>,
    pub awaiting_point: bool,
    pub filename: String,

    pub model: Option<Arc<PlanModel>>,
    pub choices: Vec<StoreyChoice>,
    pub selected: Option<StoreyChoice>,
    pub height: String,
    pub depth: String,
    pub pending: bool,
    pub error: Option<String>,
    pub warning: Option<String>,
}

impl IfcPlanDialog {
    pub fn load_cancellation(&self) -> crate::ifc_plan::IfcLoadCancellation {
        self.load.0.clone()
    }

    pub fn new(filename: String) -> Self {
        Self {
            #[cfg(target_arch = "wasm32")]
            worker: ocs_io::io::web_worker::ifc::Session::new(),
            #[cfg(target_arch = "wasm32")]
            web_placement: None,
            vertical: None,
            span: [-1., 1.],
            radius: 1.,
            angle_text: "0".into(),
            saved_plan: None,
            load: DialogLoad::default(),
            filename,
            preview: preview::State::default(),
            options: Options::default(),
            target: None,
            drawing: String::new(),
            on_layout: false,
            current_layer: "0".into(),
            picked: None,
            awaiting_point: false,

            model: None,
            choices: Vec::new(),
            selected: None,
            height: "1.2".into(),
            depth: "1.5".into(),
            pending: true,
            error: None,
            warning: None,
        }
    }

    pub fn from_previous(previous: &PreviousIfcPlan) -> Self {
        let mut dialog = Self::new(previous.filename.clone());
        #[cfg(target_arch = "wasm32")]
        { dialog.worker = previous.worker.clone(); }
        dialog.set_model(previous.model.clone());
        dialog.options = previous.options.clone();
        dialog.target = Some(IfcXrefTarget {
            path: previous.path.clone(),
            tab_id: 0,
            document_generation: 0,
        });
        dialog.selected = previous.selected.clone();
        if let Some(v) = previous.vertical {
            // Restore the floor-plan inputs first. A vertical view uses an
            // offset, not a storey height, and may have no selected level.
            if let Some((height, depth, output)) = &previous.saved_plan {
                dialog.height = height.clone();
                dialog.depth = depth.clone();
                dialog.options.output = *output;
            }
            dialog.direction(Some(v));
            dialog.options.output = previous.options.output;
            dialog.angle_text = v.angle.to_string();
            dialog.preview.reference.image = previous.top.clone();
        }
        dialog.height = previous.height.clone();
        dialog.depth = previous.depth.clone();
        dialog.warning = previous.warning.clone();
        dialog.pending = false;
        dialog
    }

    pub fn set_model(&mut self, model: Arc<PlanModel>) {
        self.preview = preview::State::default();
        self.warning = None;
        self.choices = model
            .storeys
            .iter()
            .enumerate()
            .map(|(index, storey)| StoreyChoice {
                index,
                label: format!("{} ({:+.2} m)", storey.name, storey.elevation),
            })
            .collect();
        if self.choices.is_empty() {
            self.choices.push(StoreyChoice {
                index: 0,
                label: crate::tr!("ifc2plan", "origin"),
            });
        }
        self.selected = match self.choices.as_slice() {
            [only] => Some(only.clone()),
            _ => None,
        };
        self.model = Some(model);
    }

    pub fn previous(&self) -> Option<PreviousIfcPlan> {
        if self.vertical.is_none() && self.selected.is_none() {
            return None;
        }
        Some(PreviousIfcPlan {
            #[cfg(target_arch = "wasm32")]
            worker: self.worker.clone(),
            path: self
                .target
                .as_ref()
                .map(|t| t.path.clone())
                .unwrap_or_else(|| self.filename.clone().into()),
            options: self.options.clone(),
            filename: self.filename.clone(),
            model: self.model.clone()?,
            selected: self.selected.clone(),
            vertical: self.vertical,
            saved_plan: self.saved_plan.clone(),
            top: self.preview.reference.image.clone(),
            height: self.height.clone(),
            depth: self.depth.clone(),
            warning: self.warning.clone(),
        })
    }

    pub fn direction(&mut self, next: Option<crate::ifc_plan::preview::Vertical>) {
        let Some(model) = &self.model else { return };
        let previous_view = self.elevations();
        if let Some(v) = next {
            if self.vertical.is_none() {
                self.saved_plan =
                    Some((self.height.clone(), self.depth.clone(), self.options.output));
            }
            if self.options.output == Output::Xref {
                self.options.output = Output::Lines;
            }
            let auto_depth = length(&self.depth, 6)
                .is_some_and(|d| (d - (self.span[1] - self.span[0] + 0.01)).abs() < 0.00051);
            self.span = v.range(model);
            if self.vertical.is_none() {
                self.radius = v.radius(model);
            }
            let d = self.span[1] - self.span[0];
            if v.elevation {
                self.height = format!("{:.3}", self.span[1] + 0.001);
                // The opposite view has the same overall depth. Preserve the user's slab.
                if !self
                    .vertical
                    .is_some_and(|old| old.elevation && (old.angle == v.angle || !auto_depth))
                {
                    self.depth = format!("{:.3}", d + 0.01);
                }
            } else if let Some(old) = self.vertical.filter(|old| !old.elevation) {
                if old.reversed != v.reversed {
                    if let Some(offset) = self.cut_offset() {
                        self.height = (0.0 - offset).to_string();
                    }
                }
            } else {
                self.height = "0".into();
                // Not `clamp`: it would keep a NaN, which gives 10 here.
                #[allow(clippy::manual_clamp)]
                let depth = d.min(10.).max(0.1);
                self.depth = format!("{depth:.2}");
            }
        } else if let Some((height, depth, output)) = self.saved_plan.take() {
            self.height = height;
            self.depth = depth;
            self.options.output = output;
        }
        self.preview.redirect(self.vertical, next, previous_view);
        self.vertical = next;
        self.error = None;
    }

    pub fn reference_level(&self) -> Option<f64> {
        if self.vertical.is_some() {
            return Some(0.);
        }
        let model = self.model.as_ref()?;
        let choice = self.selected.as_ref()?;
        Some(if model.storeys.is_empty() { 0.0 } else { model.storeys.get(choice.index)?.elevation })
    }

    pub fn elevations(&self) -> Option<(f64, f64)> {
        let depth = length(&self.depth, 6)?;
        let elevation = self.reference_level()? + self.cut_offset()?;
        (elevation.is_finite() && depth.is_finite() && depth > 0.0).then_some((elevation, depth))
    }

    pub fn cut_offset(&self) -> Option<f64> {
        length(&self.height, 6)
    }
}

fn msg(message: IfcPlanMsg) -> Message {
    Message::ImportDialog(ImportDialogMsg::IfcPlan(message))
}

fn segmented<'a, T: Copy + PartialEq + 'a>(
    items: Vec<(T, String)>,
    chosen: T,
    change: fn(T) -> Setting,
    enabled: bool,
) -> Element<'a, Message> {
    let mut group = row![].spacing(2);
    for (v, label) in items {
        group = group.push(
            button(text(label).size(12).width(Fill).align_x(iced::Center))
                .style(crate::ui::style::form::button_style(v == chosen))
                .width(Fill)
                .padding([5, 3])
                .on_press_maybe(enabled.then(|| msg(IfcPlanMsg::Setting(change(v))))),
        );
    }
    container(group)
        .padding(3)
        .style(well_style)
        .width(Fill)
        .into()
}

pub fn view(state: &IfcPlanDialog, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    use iced::Length;
    let editable = !state.pending && state.model.is_some();
    let o = &state.options;
    let storeys = storey_card(state, editable);
    let unit = symbol(state.coordinate_unit());
    let peil = state
        .elevations()
        .map(|(z, d)| format!("{} {z:+.3} m\n{} {:+.3} m",
            crate::tr!("ifc2plan", "cut-at"), crate::tr!("ifc2plan", "down-to"), z - d))
        .unwrap_or_default();
    let field = |label:String, value:&str, change:fn(String)->IfcPlanMsg| {
        row![container(caption(format!("{label} (m)"))).width(Fill),
            container(input(editable,value,change)).width(68)]
            .spacing(4).align_y(iced::Center)
    };
    let controls=column![field(crate::tr!("ifc2plan","cut-label"),&state.height,IfcPlanMsg::Height)].spacing(3);
    let controls=controls.push(preview::slider(state,true));
    let controls=controls.push(field(crate::tr!("ifc2plan","depth-label"),&state.depth,IfcPlanMsg::Depth));
    let controls=controls.push(preview::slider(state,false));
    let plan=card(crate::tr!("ifc2plan","plan-label"),controls.push(caption(peil)));
    let placement = placement_rows(state, editable);
    let rotation = o.rotation_degrees();
    let as_view = o.output == Output::View;
    let layers = layer_rows(state, editable);
    let modes = output_rows(state, editable);
    let left = if let Some(v) = state.vertical {
        let opt = preview::orientation(state, v);
        let mut settings = column![].spacing(4);
        if !v.elevation {
            settings = settings
                .push(field(
                    crate::tr!("ifc2plan", "offset-label"),
                    &state.height,
                    IfcPlanMsg::Height,
                ))
                .push(preview::slider(state, true));
        }
        settings = settings
            .push(field(
                crate::tr!("ifc2plan", "depth-label"),
                &state.depth,
                IfcPlanMsg::Depth,
            ))
            .push(preview::slider(state, false));
        if !as_view {
            settings = settings.push(text(crate::tr!("ifc2plan", "vertical-origin")).size(11));
        }
        column![
            opt,
            preview::locator(state),
            card(preview::label(v), settings)
        ]
    } else {
        column![storeys, preview::side(state), plan]
    }
    .spacing(6)
    .width(Length::FillPortion(26));
    let right = column![
        card(crate::tr!("insert", "pdfui-placement"), placement),
        card(crate::tr!("common", "layers"), layers),
        card(crate::tr!("insert", "pdfui-import-options"), modes)
    ]
    .spacing(6)
    .width(Length::FillPortion(36));
    let body = row![left, container(preview::plan(state)).width(Length::FillPortion(38)), right];
    let ready = editable && state.elevations().is_some() && state.position().is_some()
        && (rotation.is_some() || as_view);
    let status = status_text(state, ready, rotation.is_some() || as_view);
    let ready = ready && state.model.as_ref().zip(state.elevations())
        .is_some_and(|(m, v)| state.preview.can_insert(m, v));
    let status = if !state.pending && (state.error.is_some() || !status.is_empty() || !ready) {
        text(status).size(12).style(|t: &iced::Theme| text::Style {
            color: Some(crate::ui::style::chrome::warning(t)),
        })
    } else {
        text(status).size(12)
    };
    container(
        column![
            row![
                text(state.filename.clone()).size(13).width(Fill),
                preview::tabs(state),
                dialog_button_styled_opt(
                    crate::tr!("ifc2plan", "choose-file"),
                    (!state.pending).then(|| msg(IfcPlanMsg::Browse)),
                    button::secondary
                )
            ]
            .spacing(8)
            .align_y(iced::Center),
            scrollable(body.spacing(10)).height(if sizing.height == Fill {
                Fill
            } else {
                Length::Fixed(492.0)
            }),
            container(scrollable(status)).height(42).width(Fill),
            row![
                text(format!(
                    "{} · {}",
                    state.drawing,
                    if o.host_units == 0 {
                        format!("{} (1 = 1 mm)", symbol(0))
                    } else {
                        unit.to_owned()
                    }
                ))
                .size(12)
                .width(Fill),
                dialog_button(crate::t!("Cancel"), Message::CloseModal, false),
                dialog_button_styled_opt(
                    if o.output == Output::Xref {
                        crate::t!("Attach").into_owned()
                    } else {
                        crate::tr!("common", "import")
                    },
                    crate::ui::style::form::on_enter_maybe(ready.then(|| msg(IfcPlanMsg::Import))),
                    button::primary
                )
            ]
            .spacing(8)
            .align_y(iced::Center)
        ]
        .spacing(8),
    )
    .padding(16)
    .width(sizing.width)
    .into()
}

fn caption<'a>(s: String) -> iced::widget::Text<'a> {
    text(s).size(12)
}

fn input<'a>(
    editable: bool,
    value: &str,
    change: fn(String) -> IfcPlanMsg,
) -> iced::widget::TextInput<'a, Message> {
    text_input("", value)
        .size(12)
        .padding([4, 7])
        .style(field_style)
        .on_input_maybe(editable.then_some(move |s| msg(change(s))))
}

fn storey_card(state: &IfcPlanDialog, editable: bool) -> Element<'_, Message> {
    let mut floors = column![].spacing(2);
    for choice in state.choices.iter().rev() {
        floors = floors.push(
            button(text(choice.label.clone()).size(12).width(Fill))
                .style(crate::ui::style::form::button_style(
                    state.selected.as_ref() == Some(choice),
                ))
                .width(Fill)
                .padding([5, 8])
                .on_press_maybe(editable.then(|| msg(IfcPlanMsg::Storey(choice.clone())))),
        );
    }
    card(
        crate::tr!("ifc2plan", "storey"),
        container(scrollable(floors).height(81))
            .padding(3)
            .style(well_style)
            .width(Fill),
    )
}

/// Where the plan goes: the insertion point, and the rotation or the scale of
/// a view.
fn placement_rows(state: &IfcPlanDialog, editable: bool) -> iced::widget::Column<'_, Message> {
    let o = &state.options;
    let unit = symbol(state.coordinate_unit());
    let mut placement = column![
        caption(crate::tr!("insert", "xref-attach-insertion-point")),
        segmented(
            vec![
                (Location::Origin, crate::tr!("common", "origin")),
                (Location::Pick, crate::tr!("insert", "pdfui-on-screen")),
                (Location::Coordinates, crate::tr!("common", "coordinates"))
            ],
            o.location,
            Setting::Location,
            editable
        )
    ]
    .spacing(4);
    placement = placement.push(match o.location {
        Location::Coordinates => row![
            text(format!("X ({unit})")).size(12),
            input(editable, &o.x, |s| IfcPlanMsg::Setting(Setting::X(s))),
            text(format!("Y ({unit})")).size(12),
            input(editable, &o.y, |s| IfcPlanMsg::Setting(Setting::Y(s)))
        ]
        .spacing(6)
        .align_y(iced::Center)
        .height(32),
        _ => row![caption(if o.location == Location::Pick {
            crate::tr!("ifc2plan", "pick-after")
        } else {
            "X = 0     Y = 0".into()
        })]
        .align_y(iced::Center)
        .height(18),
    });
    let rotation = o.rotation_degrees();
    let presets = [0u16, 90, 180, 270];
    let chosen = presets
        .into_iter()
        .find(|&v| rotation == Some(f64::from(v)))
        .unwrap_or(u16::MAX);
    let as_view = o.output == Output::View;
    if as_view {
        placement = placement.push(
            row![
                container(caption(crate::t!("Scale").into_owned())).width(Fill),
                container(
                    text_input(&crate::t!("Automatic"), &o.scale)
                        .size(12)
                        .padding([4, 7])
                        .style(field_style)
                        .on_input_maybe(
                            editable.then_some(|s| msg(IfcPlanMsg::Setting(Setting::Scale(s))))
                        )
                )
                .width(120)
            ]
            .spacing(6)
            .align_y(iced::Center),
        );
    } else {
        placement = placement
        .push(caption(crate::tr!("common", "rotation")))
        .push(
            row![
                segmented(
                    presets.into_iter().map(|v| (v, format!("{v}°"))).collect(),
                    chosen,
                    Setting::Preset,
                    editable
                ),
                container(input(editable, &o.rotation, |s| IfcPlanMsg::Setting(Setting::Rotation(s))))
                    .width(78),
                text("°").size(12)
            ]
            .spacing(6)
            .align_y(iced::Center),
        )
        .push(text(crate::tr!("ifc2plan", "rotation-hint")).size(11));
    }
    placement
}

/// The layer scheme and, when asked for, the names it gives.
fn layer_rows(state: &IfcPlanDialog, editable: bool) -> iced::widget::Column<'_, Message> {
    use iced::Length;
    let o = &state.options;
    let mut layers = column![
        segmented(
            vec![
                (LayerMode::Standard, crate::tr!("common", "standard")),
                (LayerMode::Object, crate::tr!("ifc2plan", "by-type")),
                (LayerMode::Current, crate::tr!("layers", "current-layer"))
            ],
            o.layers,
            Setting::Layers,
            editable
        ),
        button(
            text(format!(
                "{} {}",
                if o.show_layers { "−" } else { "+" },
                crate::tr!("ifc2plan", "layer-names")
            ))
            .size(11)
        )
        .style(button::text)
        .padding(2)
        .on_press(msg(IfcPlanMsg::Setting(Setting::Details)))
    ]
    .spacing(4);
    if o.show_layers {
        let mut names: Vec<&str> = match o.layers {
            LayerMode::Object | LayerMode::LegacyObject => state
                .model
                .iter()
                .flat_map(|m| m.object_layers())
                .map(String::as_str)
                .collect(),
            LayerMode::Current => vec![&state.current_layer],
            LayerMode::Standard => crate::ifc_plan::LAYERS.map(|v| v.0).to_vec(),
            LayerMode::LegacyStandard => crate::ifc_plan::LEGACY_LAYERS.map(|v| v.0).to_vec(),
        };
        if o.hatch_cut
            && o.output != Output::Xref
            && !matches!(o.layers, LayerMode::Current)
            && !names.contains(&crate::ifc_plan::CUT_HATCH_LAYER)
        {
            names.push(crate::ifc_plan::CUT_HATCH_LAYER);
        }
        let mut grid = column![].spacing(3);
        let columns = match names.iter().map(|name| name.len()).max().unwrap_or(0) {
            0..=17 => 3,
            18..=26 => 2,
            _ => 1,
        };
        for entries in names.chunks(columns) {
            let mut cells = row![].spacing(6);
            for name in entries {
                cells = cells.push(text(*name).font(iced::Font::MONOSPACE).size(11).width(Fill));
            }
            grid = grid.push(cells.width(Fill));
        }
        let height = if names.len() > columns * 4 {
            Length::Fixed(74.0)
        } else {
            Length::Shrink
        };
        layers = layers.push(
            container(scrollable(grid.padding([0, 10])).height(height))
                .padding([5, 8])
                .width(Fill)
                .style(well_style),
        );
    }
    layers
}

/// What the plan is drawn as, and the hatch in the cut.
fn output_rows(state: &IfcPlanDialog, editable: bool) -> iced::widget::Column<'_, Message> {
    let o = &state.options;
    let mut outputs = vec![
        (Output::Lines, crate::tr!("ifc2plan", "loose")),
        (Output::Block, crate::tr!("ifc2plan", "block-label")),
    ];
    if state.vertical.is_none() {
        outputs.push((Output::Xref, "XREF".into()));
    } else if state.on_layout && cfg!(not(target_arch = "wasm32")) {
        outputs.push((Output::View, crate::tr!("ifc2plan", "view-label")));
    }
    let modes = segmented(outputs, o.output, Setting::Output, editable);
    let info = match o.output {
        Output::Lines => crate::tr!("ifc2plan", "lines-info"),
        Output::Block => crate::tr!("ifc2plan", "block-info"),
        Output::Xref => crate::tr!("ifc2plan", "xref-info"),
        Output::View => crate::tr!("ifc2plan", "view-info"),
    };
    let mut modes = column![modes, text(info).size(11)].spacing(5);
    if o.output != Output::Xref {
        modes = modes.push(
            row![
                iced::widget::checkbox(o.hatch_cut)
                    .on_toggle_maybe(editable.then_some(|v| msg(IfcPlanMsg::Setting(Setting::HatchCut(v)))))
                    .size(14),
                text(crate::tr!("ifc2plan", "hatch-cut")).size(12),
            ]
            .spacing(6)
            .align_y(iced::Center),
        );
    }
    modes
}

/// What the dialog is doing, or what keeps it from importing.
fn status_text(state: &IfcPlanDialog, ready: bool, rotated: bool) -> String {
    let o = &state.options;
    let status = if state.pending {
        if state.model.is_none() {
            crate::tr!("ifc2plan", "reading")
        } else if o.output == Output::Xref {
            crate::tr!("ifc-xref", "attaching")
        } else {
            crate::tr!("ifc2plan", "generating")
        }
    } else if let Some(err) = &state.error {
        err.clone()
    } else if state.vertical.is_none() && state.selected.is_none() {
        crate::tr!("ifc2plan", "choose-storey")
    } else if !rotated {
        crate::tr!("ifc2plan", "invalid-rotation")
    } else if !ready {
        crate::tr!("ifc2plan", "check-values")
    } else {
        state.warning.clone().unwrap_or_default()
    };
    if !state.pending && state.error.is_none() {
        if let Some(error) = &state.preview.failure {
            error.clone()
        } else if state.preview.full.as_ref().is_some_and(|p| !p.warnings().is_empty()) {
            crate::tr!("ifc2plan", "geometry-warning")
        } else { status }
    } else { status }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::ui::modal::ModalSizing;
    use iced_test::simulator::Simulator;

    #[test]
    fn ifc_plan_loaded_controls_fit_at_the_loading_window_height() {
        let model =
            Arc::new(crate::ifc_plan::load_model(crate::ifc_plan::TWO_WALLS_FIXTURE).unwrap());
        let cancel = crate::t!("Cancel").into_owned();

        for xref in [false, true] {
            let mut state = IfcPlanDialog::new("two-walls.ifc".into());
            if xref {
                state.options.output = Output::Xref;
            }
            state.target = xref.then(|| IfcXrefTarget {
                path: state.filename.clone().into(),
                tab_id: 0,
                document_generation: 0,
            });

            let loading_height = {
                let mut loading = Simulator::with_size(
                    iced::Settings::default(),
                    (780.0, 674.0),
                    view(&state, ModalSizing::INTRINSIC),
                );
                let footer = loading.find(cancel.as_str()).unwrap().bounds();
                // The detached window includes the area below the footer label.
                footer.y + footer.height + 16.0
            };

            state.set_model(model.clone());
            state.selected = state.choices.first().cloned();
            state.pending = false;
            let mut loaded = Simulator::with_size(
                iced::Settings::default(),
                (780.0, loading_height),
                view(&state, ModalSizing::FILL),
            );
            for label in [
                crate::tr!("common", "rotation"),
                "90°".to_owned(),
                crate::tr!("ifc2plan", "storey").to_uppercase(),
                format!("{} (m)", crate::tr!("ifc2plan", "cut-label")),
                format!("{} (m)", crate::tr!("ifc2plan", "depth-label")),
            ] {
                let target = loaded.find(label.as_str()).unwrap();
                let visible = target.visible_bounds().expect("field must be visible");
                let bounds = target.bounds();
                assert!(
                    visible.height + 0.01 >= bounds.height && visible.width + 0.01 >= bounds.width,
                    "{label} is clipped: {visible:?} vs {bounds:?}"
                );
            }
            let primary = if xref {
                crate::t!("Attach").into_owned()
            } else {
                crate::tr!("common", "import")
            };
            loaded.click(primary.as_str()).unwrap();
            assert!(loaded.into_messages().any(|message| matches!(
                message,
                Message::ImportDialog(ImportDialogMsg::IfcPlan(IfcPlanMsg::Import))
            )));
        }
    }

    #[test]
    fn a_drawing_view_is_offered_for_upright_views_on_a_layout() {
        let model =
            Arc::new(crate::ifc_plan::load_model(crate::ifc_plan::TWO_WALLS_FIXTURE).unwrap());
        let label = crate::tr!("ifc2plan", "view-label");
        let elevation = crate::ifc_plan::preview::Vertical { angle: 0.0, reversed: false, elevation: true };
        for (on_layout, vertical, offered) in [
            (true, Some(elevation), true),
            (false, Some(elevation), false),
            (true, None, false),
        ] {
            let mut state = IfcPlanDialog::new("two-walls.ifc".into());
            state.set_model(model.clone());
            state.pending = false;
            state.on_layout = on_layout;
            state.direction(vertical);
            if offered {
                state.change(Setting::Output(Output::View));
            }
            let mut ui = Simulator::with_size(
                iced::Settings::default(),
                (1140.0, 630.0),
                view(&state, ModalSizing::FILL),
            );
            assert_eq!(ui.find(label.as_str()).is_ok(), offered);
            // The scale takes the place of the rotation, which a view does not have.
            assert_eq!(ui.find("180°").is_err(), offered);
            assert_eq!(ui.find(crate::t!("Scale").as_ref()).is_ok(), offered);
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod ifc_warning_ui_tests;

#[cfg(test)]
mod typed_unit_tests {
    use super::IfcPlanDialog;
    use crate::entities::common::{set_unit_context, unit_context, UnitContext};

    #[test]
    fn ifc_import_xy_uses_drawing_units_but_plan_fields_stay_in_metres() {
        use super::Location;
        let mut d = IfcPlanDialog::new("two-walls.ifc".into());
        d.options.location = Location::Coordinates;
        d.options.x = "25".into();
        d.options.y = "-2".into();
        for host in [4, 5, 6, 0] {
            d.options.host_units = host;
            assert_eq!(d.position(), Some([25., -2.]));
            assert_eq!(d.cut_offset(), Some(1.2));
            assert_eq!(super::length(&d.depth, 6), Some(1.5));
        }
        d.options.host_units = 4;
        d.options.x = "1,2 m".into();
        d.height = "1200 mm".into();
        assert_eq!(d.position(), Some([1200., -2.]));
        assert_eq!(d.cut_offset(), Some(1.2));
    }

    #[test]
    fn ifc_rotation_accepts_decimal_commas_and_normalizes_negative_angles() {
        let mut d = IfcPlanDialog::new("two-walls.ifc".into());
        assert_eq!(d.options.rotation_degrees(), Some(0.));
        d.change(super::Setting::Rotation("-17,5".into()));
        assert_eq!(d.options.rotation_degrees(), Some(342.5));
        d.change(super::Setting::Preset(270));
        assert_eq!(d.options.rotation_degrees(), Some(270.));
        for invalid in ["", "NaN", "inf", "12 mm"] {
            d.change(super::Setting::Rotation(invalid.into()));
            assert_eq!(d.options.rotation_degrees(), None, "{invalid}");
        }
    }

    #[test]
    fn the_cut_height_is_a_length() {
        let saved = unit_context();
        // A metre drawing.
        set_unit_context(UnitContext {
            insunits: 6,
            ..saved
        });
        let mut state = IfcPlanDialog::new("two-walls.ifc".into());
        state.height = "120cm".into();
        let cm = state.cut_offset();
        state.height = "45d".into();
        let angle = state.cut_offset();
        set_unit_context(saved);
        assert!((cm.expect("120cm reads") - 1.2).abs() < 1e-12);
        assert_eq!(angle, None);
    }
}
