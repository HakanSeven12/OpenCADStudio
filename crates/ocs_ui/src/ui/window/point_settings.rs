//! The Point Creation Settings window the Create Points pallet's gear
//! opens: the drawing's point creation settings, grouped as the point
//! creation toolbar's parameter table groups them (Default Layer, Points
//! Creation, Default Styles, Default Name Format, Point Identity), each
//! group folding open and shut. OK writes them to the drawing.

use document::classes::aec::civil::PointCreationSettings;
use iced::widget::{button, column, container, pick_list, row, scrollable, text, text_input, Space};
use iced::{Element, Fill, Length};

use crate::t;
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button, field_style};

/// A choice of the window: its settings field and its options (label,
/// stored value), as the toolbar lists them (measured).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Layer,
    LocalCoordinates,
    GridCoordinates,
    GeographicCoordinates,
    PromptElevations,
    PromptNames,
    PromptDescriptions,
    MatchParameters,
    DisableKeys,
    EchoCoordinates,
    UseSequential,
    Supplied,
    ForceNames,
    ExistingNumbers,
    ExistingNames,
    Assign,
}

const BOOLS: &[(&str, i32)] = &[("False", 0), ("True", 1)];
const PROMPTS: &[(&str, i32)] = &[("Automatic", 0), ("Manual", 2), ("None", 3)];

impl Choice {
    pub const ALL: [Choice; 16] = [
        Choice::Layer,
        Choice::LocalCoordinates,
        Choice::GridCoordinates,
        Choice::GeographicCoordinates,
        Choice::PromptElevations,
        Choice::PromptNames,
        Choice::PromptDescriptions,
        Choice::MatchParameters,
        Choice::DisableKeys,
        Choice::EchoCoordinates,
        Choice::UseSequential,
        Choice::Supplied,
        Choice::ForceNames,
        Choice::ExistingNumbers,
        Choice::ExistingNames,
        Choice::Assign,
    ];

    /// The name a script gives the field.
    pub fn key(self) -> &'static str {
        match self {
            Choice::Layer => "layer",
            Choice::LocalCoordinates => "local_coordinates",
            Choice::GridCoordinates => "grid_coordinates",
            Choice::GeographicCoordinates => "geographic_coordinates",
            Choice::PromptElevations => "prompt_elevations",
            Choice::PromptNames => "prompt_names",
            Choice::PromptDescriptions => "prompt_descriptions",
            Choice::MatchParameters => "match_parameters",
            Choice::DisableKeys => "disable_keys",
            Choice::EchoCoordinates => "echo_coordinates",
            Choice::UseSequential => "use_sequential",
            Choice::Supplied => "supplied_numbers",
            Choice::ForceNames => "force_names",
            Choice::ExistingNumbers => "existing_numbers",
            Choice::ExistingNames => "existing_names",
            Choice::Assign => "assign_numbers",
        }
    }

    /// Options (label, stored value) of a choice other than the layer.
    fn options(self) -> &'static [(&'static str, i32)] {
        match self {
            Choice::Layer => &[],
            Choice::LocalCoordinates => &[("Easting - Northing", 0), ("Northing - Easting", 1), ("X - Y", 2), ("Y - X", 3)],
            Choice::GridCoordinates => &[("Grid Easting - Grid Northing", 0), ("Grid Northing - Grid Easting", 1)],
            Choice::GeographicCoordinates => &[("Latitude - Longitude", 0), ("Longitude - Latitude", 1)],
            Choice::PromptElevations | Choice::PromptNames => PROMPTS,
            Choice::PromptDescriptions => &[("Automatic", 0), ("Automatic - Object", 1), ("Manual", 2), ("None", 3)],
            Choice::MatchParameters | Choice::DisableKeys | Choice::EchoCoordinates | Choice::UseSequential | Choice::ForceNames => BOOLS,
            Choice::Supplied => &[("Use", 0), ("Ignore", 1), ("Add an offset", 2)],
            Choice::ExistingNumbers => &[("Renumber", 0), ("Merge", 1), ("Overwrite", 2), ("Notify", 3)],
            // Measured: the setting's values are Use name template 0,
            // Counter 1, Notify 3.
            Choice::ExistingNames => &[("Use name template", 0), ("Counter", 1), ("Notify", 3)],
            Choice::Assign => &[("Use next point number", 0), ("Sequence from", 1)],
        }
    }

    fn value(self, s: &PointCreationSettings) -> i32 {
        match self {
            Choice::Layer => 0,
            Choice::LocalCoordinates => s.local_coordinates,
            Choice::GridCoordinates => s.grid_coordinates,
            Choice::GeographicCoordinates => s.geographic_coordinates,
            Choice::PromptElevations => s.prompt_elevations,
            Choice::PromptNames => s.prompt_names,
            Choice::PromptDescriptions => s.prompt_descriptions,
            Choice::MatchParameters => i32::from(s.match_description_parameters),
            Choice::DisableKeys => i32::from(s.disable_description_keys),
            Choice::EchoCoordinates => i32::from(s.echo_coordinates),
            Choice::UseSequential => i32::from(s.use_sequential_numbering),
            Choice::Supplied => s.supplied_numbers,
            Choice::ForceNames => i32::from(s.force_names),
            Choice::ExistingNumbers => s.existing_numbers,
            Choice::ExistingNames => s.existing_names,
            Choice::Assign => s.assign_numbers,
        }
    }

    fn set(self, s: &mut PointCreationSettings, v: i32) {
        match self {
            Choice::Layer => {}
            Choice::LocalCoordinates => s.local_coordinates = v,
            Choice::GridCoordinates => s.grid_coordinates = v,
            Choice::GeographicCoordinates => s.geographic_coordinates = v,
            Choice::PromptElevations => s.prompt_elevations = v,
            Choice::PromptNames => s.prompt_names = v,
            Choice::PromptDescriptions => s.prompt_descriptions = v,
            Choice::MatchParameters => s.match_description_parameters = v != 0,
            Choice::DisableKeys => s.disable_description_keys = v != 0,
            Choice::EchoCoordinates => s.echo_coordinates = v != 0,
            Choice::UseSequential => s.use_sequential_numbering = v != 0,
            Choice::Supplied => s.supplied_numbers = v,
            Choice::ForceNames => s.force_names = v != 0,
            Choice::ExistingNumbers => s.existing_numbers = v,
            Choice::ExistingNames => s.existing_names = v,
            Choice::Assign => s.assign_numbers = v,
        }
    }

    /// Picks the option labelled `label` (as the window or a script names
    /// it, in English or translated).
    pub fn pick(self, s: &mut PointCreationSettings, label: &str) -> bool {
        match self.options().iter().find(|(l, _)| *l == label || t!(*l) == label) {
            Some((_, v)) => {
                self.set(s, *v);
                true
            }
            None => false,
        }
    }
}

/// A typed field of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    DefaultElevation,
    DefaultDescription,
    GroupTemplate,
    PointTemplate,
    NextNumber,
    NumberOffset,
    StartNumber,
}

impl Entry {
    pub const ALL: [Entry; 7] = [
        Entry::DefaultElevation,
        Entry::DefaultDescription,
        Entry::GroupTemplate,
        Entry::PointTemplate,
        Entry::NextNumber,
        Entry::NumberOffset,
        Entry::StartNumber,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Entry::DefaultElevation => "default_elevation",
            Entry::DefaultDescription => "default_description",
            Entry::GroupTemplate => "point_group_name_template",
            Entry::PointTemplate => "point_name_template",
            Entry::NextNumber => "next_point_number",
            Entry::NumberOffset => "point_number_offset",
            Entry::StartNumber => "start_point_number",
        }
    }
}

/// The window's state: the settings being edited, the typed fields as
/// typed, the drawing's layers and default styles, the folded groups.
#[derive(Debug, Clone)]
pub struct PointSettingsWindow {
    pub settings: PointCreationSettings,
    pub texts: [String; 7],
    pub layers: Vec<String>,
    pub point_style: String,
    pub label_style: String,
    pub folded: [bool; 5],
    pub error: Option<String>,
}

impl PointSettingsWindow {
    pub fn new(settings: PointCreationSettings, layers: Vec<String>, point_style: String, label_style: String) -> Self {
        let texts = [
            format!("{:.3}", settings.default_elevation),
            settings.default_description.clone(),
            settings.point_group_name_template.clone(),
            settings.point_name_template.clone(),
            settings.next_point_number.to_string(),
            settings.point_number_offset.to_string(),
            settings.start_point_number.to_string(),
        ];
        Self { settings, texts, layers, point_style, label_style, folded: [false; 5], error: None }
    }

    pub fn text(&self, e: Entry) -> &str {
        &self.texts[Entry::ALL.iter().position(|x| *x == e).unwrap_or(0)]
    }

    pub fn set_text(&mut self, e: Entry, value: String) {
        let i = Entry::ALL.iter().position(|x| *x == e).unwrap_or(0);
        self.texts[i] = value;
    }

    /// The settings with the typed fields read; the first field that does
    /// not read names the error.
    pub fn settings(&self) -> Result<PointCreationSettings, String> {
        let mut s = self.settings.clone();
        // A point number is a whole number (`=100+5`); the elevation is a
        // length in the drawing's unit.
        let number = |e: Entry| -> Result<u32, String> {
            crate::entities::common::parse_typed_count(self.text(e))
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| t!("Requires an integer value.").into_owned())
        };
        s.default_elevation =
            crate::entities::common::parse_typed_length(self.text(Entry::DefaultElevation))
                .filter(|v| v.is_finite())
                .ok_or_else(|| t!("Requires numeric value.").into_owned())?;
        s.default_description = self.text(Entry::DefaultDescription).to_string();
        s.point_group_name_template = self.text(Entry::GroupTemplate).to_string();
        s.point_name_template = self.text(Entry::PointTemplate).to_string();
        s.next_point_number = number(Entry::NextNumber)?;
        s.point_number_offset = number(Entry::NumberOffset)?;
        s.start_point_number = number(Entry::StartNumber)?;
        Ok(s)
    }
}

#[derive(Debug, Clone)]
pub enum PointSettingsMsg {
    Fold(usize),
    Pick(Choice, String),
    Layer(String),
    Text(Entry, String),
    DismissError,
    Help,
    Ok,
}

fn msg(m: PointSettingsMsg) -> Message {
    Message::PointSettings(m)
}

/// The groups as the toolbar's table lists them.
pub const GROUPS: [&str; 5] = ["Default Layer", "Points Creation", "Default Styles", "Default Name Format", "Point Identity"];

fn label(s: &'static str) -> String {
    t!(s).into_owned()
}

/// A name | value row.
fn line<'a>(name: &'static str, value: Element<'a, Message>, height: f32) -> Element<'a, Message> {
    row![
        container(text(label(name)).size(12)).width(Length::FillPortion(1)).padding([0, 14]),
        container(value).width(Length::FillPortion(1)),
    ]
    .spacing(8)
    .height(Length::Fixed(height))
    .align_y(iced::Center)
    .padding([2, 6])
    .into()
}

fn choice<'a>(w: &'a PointSettingsWindow, c: Choice) -> Element<'a, Message> {
    let v = c.value(&w.settings);
    let options: Vec<String> = c.options().iter().map(|(l, _)| label(l)).collect();
    let shown = c.options().iter().find(|(_, x)| *x == v).map(|(l, _)| label(l));
    pick_list(shown, options, |s: &String| s.clone())
        .on_select(move |s| msg(PointSettingsMsg::Pick(c, s)))
        .text_size(12)
        .padding([4, 8])
        .width(Fill)
        .into()
}

fn entry<'a>(w: &'a PointSettingsWindow, e: Entry) -> Element<'a, Message> {
    let input = text_input("", w.text(e))
        .size(12)
        .padding([4, 8])
        .width(Fill)
        .on_input(move |s| msg(PointSettingsMsg::Text(e, s)));
    // The elevation is a length and the point numbers whole numbers: those
    // boxes show the check of the shared number field.
    let kind = match e {
        Entry::DefaultElevation => Some(crate::entities::entry::LENGTH),
        Entry::NextNumber | Entry::NumberOffset | Entry::StartNumber => {
            Some(crate::entities::entry::EntryKind::Count)
        }
        _ => None,
    };
    match kind {
        Some(kind) => {
            crate::ui::style::panel_look::number_checked(input, w.text(e), kind, field_style)
        }
        None => input.style(field_style).into(),
    }
}

fn read_only<'a>(value: &str) -> Element<'a, Message> {
    text_input("", value).size(12).padding([4, 8]).width(Fill).style(field_style).into()
}

pub fn view<'a>(w: &'a PointSettingsWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    const ROW: f32 = 30.0;
    let mut list = column![].spacing(0);
    for (g, title) in GROUPS.iter().enumerate() {
        list = list.push(kit::category_bar(label(title), w.folded[g], msg(PointSettingsMsg::Fold(g))));
        if w.folded[g] {
            continue;
        }
        let rows: Vec<Element<'a, Message>> = match g {
            0 => {
                let current = label("<current layer>");
                let mut layers = vec![current.clone()];
                layers.extend(w.layers.iter().cloned());
                let shown = w.settings.layer.clone().unwrap_or(current);
                vec![line(
                    "Layer",
                    pick_list(Some(shown), layers, |s: &String| s.clone())
                        .on_select(|s| msg(PointSettingsMsg::Layer(s)))
                        .text_size(12)
                        .padding([4, 8])
                        .width(Fill)
                        .into(),
                    ROW,
                )]
            }
            1 => vec![
                line("Local Coordinates", choice(w, Choice::LocalCoordinates), ROW),
                line("Grid Coordinates", choice(w, Choice::GridCoordinates), ROW),
                line("Geographic Coordinates", choice(w, Choice::GeographicCoordinates), ROW),
                line("Prompt For Elevations", choice(w, Choice::PromptElevations), ROW),
                line("Prompt For Point Names", choice(w, Choice::PromptNames), ROW),
                line("Prompt For Descriptions", choice(w, Choice::PromptDescriptions), ROW),
                line("Default Elevation", entry(w, Entry::DefaultElevation), ROW),
                line(
                    "Default Description",
                    text_input("", w.text(Entry::DefaultDescription))
                        .size(12)
                        .padding(iced::Padding { top: 4.0, bottom: 4.0 + ROW, left: 8.0, right: 8.0 })
                        .width(Fill)
                        .style(field_style)
                        .on_input(|s| msg(PointSettingsMsg::Text(Entry::DefaultDescription, s)))
                        .into(),
                    2.0 * ROW,
                ),
                line("Match On Description Parameters ($1, $2, etc.)", choice(w, Choice::MatchParameters), ROW),
                line("Disable Description Keys", choice(w, Choice::DisableKeys), ROW),
                line("Echo Coordinates to Command Line", choice(w, Choice::EchoCoordinates), ROW),
            ],
            // Read only, as the toolbar shows them.
            2 => vec![line("Point Style", read_only(&w.point_style), ROW), line("Point Label Style", read_only(&w.label_style), ROW)],
            3 => vec![
                line("Point Group Name Template", entry(w, Entry::GroupTemplate), ROW),
                line("Point Name Template", entry(w, Entry::PointTemplate), ROW),
            ],
            _ => vec![
                line("Next Point Number", entry(w, Entry::NextNumber), ROW),
                line("Use Sequential Numbering", choice(w, Choice::UseSequential), ROW),
                line("Point Number Offset", entry(w, Entry::NumberOffset), ROW),
                line("Sequence Point Numbers From", entry(w, Entry::StartNumber), ROW),
                line("If Point Numbers Are Supplied", choice(w, Choice::Supplied), ROW),
                line("Force Names", choice(w, Choice::ForceNames), ROW),
                line("If Point Numbers Already Exist", choice(w, Choice::ExistingNumbers), ROW),
                line("If Point Names Already Exist", choice(w, Choice::ExistingNames), ROW),
                line("If Point Numbers Need To Be Assigned", choice(w, Choice::Assign), ROW),
            ],
        };
        for r in rows {
            list = list.push(r);
        }
    }
    let mut body = column![].spacing(8);
    if let Some(error) = &w.error {
        body = body.push(
            container(
                row![
                    text(error.clone()).size(11),
                    Space::new().width(Fill),
                    button(crate::ui::icons::themed(crate::ui::icons::CLOSE, 10.0)).on_press(msg(PointSettingsMsg::DismissError)).style(button_style(false)).padding([1, 6]),
                ]
                .align_y(iced::Center),
            )
            .padding([6, 10])
            .width(Fill)
            .style(|theme: &iced::Theme| container::Style {
                background: Some(iced::Background::Color(theme.palette().danger.base.color.scale_alpha(0.18))),
                border: iced::Border { radius: 4.0.into(), ..Default::default() },
                ..Default::default()
            }),
        );
    }
    body = body.push(scrollable(container(list).padding(iced::Padding { right: 12.0, ..iced::Padding::ZERO })).height(Fill));
    body = body.push(
        row![
            button(text("?").size(12)).on_press(msg(PointSettingsMsg::Help)).style(button_style(false)).padding([5, 11]),
            text(label("Values are saved in the drawing")).size(11).style(muted_style),
            Space::new().width(Fill),
            dialog_button(t!("Cancel"), Message::CloseModal, false),
            dialog_button(t!("OK"), msg(PointSettingsMsg::Ok), true),
        ]
        .spacing(8)
        .align_y(iced::Center),
    );
    body.padding([10, 12]).width(sizing.width).height(Fill).into()
}

#[cfg(test)]
mod typed_unit_tests {
    use super::{Entry, PointSettingsWindow};
    use crate::entities::common::{set_unit_context, unit_context, UnitContext};
    use document::classes::aec::civil::PointCreationSettings;

    #[test]
    fn the_elevation_is_a_length_and_a_point_number_a_whole_number() {
        let saved = unit_context();
        set_unit_context(UnitContext {
            insunits: 4,
            ..saved
        });
        let mut window = PointSettingsWindow::new(
            PointCreationSettings::default(),
            Vec::new(),
            String::new(),
            String::new(),
        );
        window.set_text(Entry::DefaultElevation, "1cm".into());
        window.set_text(Entry::NextNumber, "=100+5".into());
        let read = window.settings();
        window.set_text(Entry::NextNumber, "2.5".into());
        let refused = window.settings();
        set_unit_context(saved);
        let settings = read.expect("the settings read");
        assert!((settings.default_elevation - 10.0).abs() < 1e-9);
        assert_eq!(settings.next_point_number, 105);
        assert!(refused.is_err(), "a fraction of a point number is refused");
    }
}
