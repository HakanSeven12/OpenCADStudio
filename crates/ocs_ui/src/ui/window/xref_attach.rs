//! Attach External Reference dialog — the options chosen after picking a
//! drawing with ATTACH / XATTACH: reference type, scale, insertion point,
//! path type and rotation, with the file's preview and block unit.

use std::fmt;

use iced::widget::{
    Column, Space, button, column, combo_box, container, image, pick_list, row, text, text_input,
};
use iced::{Element, Fill, Length, Theme};

use crate::ui::message::Message;
use crate::io::xref_model::Pathtype;
use crate::t;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{LABEL_WIDTH, button_style, dialog_button, field_style, form_radio};
use crate::ui::window::block_definition::{group, labeled_checkbox};
use crate::ui::window::xref_manager::XrefMsg;

/// What the read for an attach's placement ghost found in a file: its
/// model-space objects and units; none when the file was not read or holds
/// too many objects for a ghost.
pub type XrefPreviewRead = Option<(Vec<document::EntityType>, i16)>;

/// One edit in the dialog.
#[derive(Debug, Clone)]
pub enum XrefAttachMsg {
    /// Name box: a reference already in the drawing, picked or typed.
    Name(String),
    /// The read of the chosen file, made off the UI thread: the file, its
    /// thumbnail and its units.
    FileRead(Box<(String, (Option<image::Handle>, i16))>),
    /// The reference's file, read off the UI thread for its attach: the tab
    /// it was started for, that document's generation, and the request, its
    /// INSERT and the read.
    Read(
        u64,
        u64,
        Box<(
            crate::modules::insert::xattach::XrefAttachRequest,
            document::EntityType,
            crate::io::xref::XrefRead,
        )>,
    ),
    /// The placement ghost's read, made off the UI thread: the drawing it
    /// was asked for, that document's generation, the file, and what the
    /// read found.
    PreviewRead(u64, u64, Box<(String, XrefPreviewRead)>),
    Browse,
    Overlay(bool),
    ScaleOnScreen(bool),
    Scale(usize, String),
    Uniform(bool),
    InsertOnScreen(bool),
    Insert(usize, String),
    PathType(PathTypeChoice),
    /// Place the reference without its unit factor.
    IgnoreUnits(bool),
    RotationOnScreen(bool),
    Rotation(String),
    Details(bool),
    Apply,
    Help,
}

/// Path type choice as the dialog lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathTypeChoice(pub Pathtype);

impl PathTypeChoice {
    pub const ALL: [PathTypeChoice; 3] = [
        PathTypeChoice(Pathtype::Full),
        PathTypeChoice(Pathtype::Relative),
        PathTypeChoice(Pathtype::None),
    ];
}

impl fmt::Display for PathTypeChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self.0 {
            Pathtype::Full => t!("Full path"),
            Pathtype::Relative => t!("Relative path"),
            Pathtype::None => t!("No path"),
        };
        f.write_str(label.as_ref())
    }
}

/// The dialog's choices the next attach starts from: those of the last
/// Apply, kept in the settings. The file and its name are not among them.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct XrefAttachDefaults {
    pub overlay: bool,
    pub insert_on_screen: bool,
    pub insert: [String; 3],
    pub scale_on_screen: bool,
    pub scale: [String; 3],
    pub uniform: bool,
    pub rotation_on_screen: bool,
    pub rotation: String,
    /// 0 full, 1 relative, 2 no path.
    pub path_type: u8,
    pub ignore_units: bool,
}

/// The dialog's working copy.
#[derive(Clone)]
pub struct XrefAttachState {
    /// Absolute path of the drawing to attach.
    pub path: String,
    /// Reference name (the file name without extension).
    pub name: String,
    /// References already in the drawing: name and saved path.
    pub existing: Vec<(String, String)>,
    pub name_combo: combo_box::State<String>,
    pub overlay: bool,
    pub scale_on_screen: bool,
    pub scale: [String; 3],
    pub uniform: bool,
    pub insert_on_screen: bool,
    pub insert: [String; 3],
    pub path_type: PathTypeChoice,
    pub rotation_on_screen: bool,
    pub rotation: String,
    /// Block unit of the chosen drawing and its factor to the host's unit.
    pub unit_label: String,
    pub unit_factor: String,
    /// Place the reference at the given scale, its unit factor left out.
    pub ignore_units: bool,
    pub found_in: String,
    pub saved_path: String,
    pub details: bool,
    pub preview: Option<image::Handle>,
}

impl XrefAttachState {
    pub fn new(existing: Vec<(String, String)>) -> Self {
        let names = existing.iter().map(|(name, _)| name.clone()).collect();
        Self {
            path: String::new(),
            name: String::new(),
            existing,
            name_combo: combo_box::State::new(names),
            overlay: false,
            scale_on_screen: false,
            scale: ["1.0000".into(), "1.0000".into(), "1.0000".into()],
            uniform: false,
            insert_on_screen: true,
            insert: ["0.0000".into(), "0.0000".into(), "0.0000".into()],
            path_type: PathTypeChoice(Pathtype::Relative),
            rotation_on_screen: false,
            rotation: "0".into(),
            unit_label: String::new(),
            unit_factor: String::new(),
            ignore_units: false,
            found_in: String::new(),
            saved_path: String::new(),
            details: false,
            preview: None,
        }
    }

    pub fn defaults(&self) -> XrefAttachDefaults {
        XrefAttachDefaults {
            overlay: self.overlay,
            insert_on_screen: self.insert_on_screen,
            insert: self.insert.clone(),
            scale_on_screen: self.scale_on_screen,
            scale: self.scale.clone(),
            uniform: self.uniform,
            rotation_on_screen: self.rotation_on_screen,
            rotation: self.rotation.clone(),
            path_type: match self.path_type.0 {
                Pathtype::Full => 0,
                Pathtype::Relative => 1,
                Pathtype::None => 2,
            },
            ignore_units: self.ignore_units,
        }
    }

    pub fn apply_defaults(&mut self, d: &XrefAttachDefaults) {
        self.overlay = d.overlay;
        self.insert_on_screen = d.insert_on_screen;
        self.insert = d.insert.clone();
        self.scale_on_screen = d.scale_on_screen;
        self.scale = d.scale.clone();
        self.uniform = d.uniform;
        self.rotation_on_screen = d.rotation_on_screen;
        self.rotation = d.rotation.clone();
        self.path_type = PathTypeChoice(match d.path_type {
            0 => Pathtype::Full,
            2 => Pathtype::None,
            _ => Pathtype::Relative,
        });
        self.ignore_units = d.ignore_units;
    }

    /// Parsed X/Y/Z scale; a uniform scale takes X for all three.
    pub fn scale_values(&self) -> Option<[f64; 3]> {
        let parse = |s: &String| {
            crate::entities::common::parse_prop(s, crate::entities::common::PropKind::Factor)
        };
        let x = parse(&self.scale[0])?;
        if self.uniform {
            return Some([x, x, x]);
        }
        Some([x, parse(&self.scale[1])?, parse(&self.scale[2])?])
    }

    pub fn insert_point(&self) -> Option<glam::DVec3> {
        let parse = |s: &String| crate::entities::common::parse_typed_length(s);
        Some(glam::DVec3::new(
            parse(&self.insert[0])?,
            parse(&self.insert[1])?,
            parse(&self.insert[2])?,
        ))
    }
}

fn msg(m: XrefAttachMsg) -> Message {
    Message::Xref(XrefMsg::Attach(m))
}

/// A labelled number box; `kind` is what its text reads as, and an enabled box
/// shows when the text does not.
fn number_field<'a>(
    kind: crate::entities::entry::EntryKind,
    label: &'a str,
    value: &'a str,
    enabled: bool,
    on_input: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let field = text_input("", value).size(11).padding([3, 6]).width(Fill);
    let field: Element<'a, Message> = if enabled {
        crate::ui::style::panel_look::number_checked(
            field.on_input(on_input),
            value,
            kind,
            field_style,
        )
    } else {
        field.style(field_style).into()
    };
    row![
        text(label)
            .size(11)
            .style(muted_style)
            .width(Length::Fixed(16.0)),
        field
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}

fn read_only_field<'a>(label: String, value: &'a str, label_width: f32) -> Element<'a, Message> {
    row![
        text(label)
            .size(11)
            .style(muted_style)
            .width(Length::Fixed(label_width)),
        text_input("", value)
            .size(11)
            .padding([3, 6])
            .width(Fill)
            .style(field_style),
    ]
    .spacing(6)
    .align_y(iced::Center)
    .into()
}

pub fn view_window<'a>(
    state: &'a XrefAttachState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    // ── Name ────────────────────────────────────────────────────────────
    let name_section = name_section(state);

    // ── Preview + reference type ────────────────────────────────────────
    let preview = preview_group(state);
    let reference_type = group(
        t!("Reference Type").into_owned(),
        column![
            form_radio(t!("Attachment"), false, Some(state.overlay), |v| msg(
                XrefAttachMsg::Overlay(v)
            ),),
            form_radio(t!("Overlay"), true, Some(state.overlay), |v| msg(
                XrefAttachMsg::Overlay(v)
            ),),
        ]
        .spacing(6),
        Length::Shrink,
    );
    let left = column![preview, reference_type]
        .spacing(6)
        .width(Length::FillPortion(1));

    // ── Scale + insertion point ─────────────────────────────────────────
    let scale = scale_group(state);
    let insertion = insertion_group(state);
    let middle = column![scale, insertion]
        .spacing(6)
        .width(Length::FillPortion(1));

    // ── Path type, rotation, block unit ─────────────────────────────────
    let path_type = group(
        t!("Path type").into_owned(),
        pick_list(Some(state.path_type), PathTypeChoice::ALL, |choice| {
            choice.to_string()
        })
        .on_select(|v| msg(XrefAttachMsg::PathType(v)))
        .text_size(11)
        .padding([3, 6])
        .width(Fill),
        Length::Shrink,
    );
    let rotation = rotation_group(state);
    let block_unit = block_unit_group(state);
    let right = column![path_type, rotation, block_unit]
        .spacing(6)
        .width(Length::FillPortion(1));

    let body = row![left, middle, right].spacing(6).width(Fill);

    // ── Details ─────────────────────────────────────────────────────────
    let details = details_section(state);

    // ── Footer ──────────────────────────────────────────────────────────
    let details_label = if state.details {
        t!("Hide Details")
    } else {
        t!("Show Details")
    };
    let footer = row![
        dialog_button(
            details_label,
            msg(XrefAttachMsg::Details(!state.details)),
            false,
        ),
        Space::new().width(Fill),
        dialog_button(t!("OK"), msg(XrefAttachMsg::Apply), true),
        dialog_button(t!("Cancel"), Message::CloseModal, false),
        dialog_button(t!("Help"), msg(XrefAttachMsg::Help), false),
    ]
    .spacing(8)
    .align_y(iced::Center);

    column![name_section, body, details, footer]
        .spacing(6)
        .padding([8, 10])
        .width(sizing.width)
        .into()
}

/// The reference and the button that picks its file.
fn name_section<'a>(state: &'a XrefAttachState) -> Column<'a, Message> {
    let name_combo = combo_box(
        &state.name_combo,
        "",
        if state.name.is_empty() {
            None
        } else {
            Some(&state.name)
        },
        |chosen: String| msg(XrefAttachMsg::Name(chosen)),
    )
    .size(11)
    .padding([3, 6])
    .width(Fill);
    column![
        text(t!("Name:")).size(11).style(muted_style),
        row![
            name_combo,
            button(text(t!("Browse...")).size(11))
                .on_press(msg(XrefAttachMsg::Browse))
                .style(button_style(false))
                .padding([4, 12])
                .width(Length::Fixed(96.0)),
        ]
        .spacing(8)
        .align_y(iced::Center),
    ]
    .spacing(3)
}

/// A picture of the chosen drawing.
fn preview_group<'a>(state: &'a XrefAttachState) -> Element<'a, Message> {
    let preview_body: Element<'a, Message> = match &state.preview {
        Some(handle) => image(handle.clone()).width(Fill).height(Fill).into(),
        None => Space::new().width(Fill).height(Fill).into(),
    };
    group(
        t!("Preview").into_owned(),
        container(preview_body)
            .width(Fill)
            .height(Length::Fixed(132.0))
            .style(|theme: &Theme| container::Style {
                background: Some(iced::Background::Color(
                    theme.palette().background.base.color,
                )),
                border: iced::Border {
                    width: 1.0,
                    radius: 2.0.into(),
                    color: theme.palette().background.strong.color,
                },
                ..Default::default()
            }),
        Length::Shrink,
    )
}

/// The reference's scale, typed or shown in the drawing.
fn scale_group<'a>(state: &'a XrefAttachState) -> Element<'a, Message> {
    let scale_enabled = !state.scale_on_screen;
    group(
        t!("Scale").into_owned(),
        column![
            labeled_checkbox(t!("Specify On-screen"), state.scale_on_screen, |v| msg(
                XrefAttachMsg::ScaleOnScreen(v)
            )),
            number_field(
                crate::entities::entry::EntryKind::Scalar,
                "X:",
                &state.scale[0],
                scale_enabled,
                |v| msg(XrefAttachMsg::Scale(0, v))
            ),
            number_field(
                crate::entities::entry::EntryKind::Scalar,
                "Y:",
                &state.scale[1],
                scale_enabled && !state.uniform,
                |v| msg(XrefAttachMsg::Scale(1, v))
            ),
            number_field(
                crate::entities::entry::EntryKind::Scalar,
                "Z:",
                &state.scale[2],
                scale_enabled && !state.uniform,
                |v| msg(XrefAttachMsg::Scale(2, v))
            ),
            labeled_checkbox(t!("Uniform Scale"), state.uniform, |v| msg(
                XrefAttachMsg::Uniform(v)
            )),
        ]
        .spacing(5),
        Length::Shrink,
    )
}

/// Where the reference goes, typed or shown in the drawing.
fn insertion_group<'a>(state: &'a XrefAttachState) -> Element<'a, Message> {
    let insert_enabled = !state.insert_on_screen;
    group(
        t!("Insertion point").into_owned(),
        column![
            labeled_checkbox(t!("Specify On-screen"), state.insert_on_screen, |v| msg(
                XrefAttachMsg::InsertOnScreen(v)
            )),
            number_field(
                crate::entities::entry::LENGTH,
                "X:",
                &state.insert[0],
                insert_enabled,
                |v| msg(XrefAttachMsg::Insert(0, v))
            ),
            number_field(
                crate::entities::entry::LENGTH,
                "Y:",
                &state.insert[1],
                insert_enabled,
                |v| msg(XrefAttachMsg::Insert(1, v))
            ),
            number_field(
                crate::entities::entry::LENGTH,
                "Z:",
                &state.insert[2],
                insert_enabled,
                |v| msg(XrefAttachMsg::Insert(2, v))
            ),
        ]
        .spacing(5),
        Length::Shrink,
    )
}

/// The reference's rotation, typed or shown in the drawing.
fn rotation_group<'a>(state: &'a XrefAttachState) -> Element<'a, Message> {
    let angle = text_input("", &state.rotation)
        .size(11)
        .padding([3, 6])
        .width(Fill);
    let angle: Element<'_, Message> = if state.rotation_on_screen {
        angle.style(field_style).into()
    } else {
        crate::ui::style::panel_look::number_checked(
            angle.on_input(|v| msg(XrefAttachMsg::Rotation(v))),
            &state.rotation,
            crate::entities::entry::EntryKind::Angle,
            field_style,
        )
    };
    group(
        t!("Rotation").into_owned(),
        column![
            labeled_checkbox(t!("Specify On-screen"), state.rotation_on_screen, |v| msg(
                XrefAttachMsg::RotationOnScreen(v)
            )),
            row![
                text(t!("Angle:"))
                    .size(11)
                    .style(muted_style)
                    .width(Length::Fixed(44.0)),
                angle
            ]
            .spacing(6)
            .align_y(iced::Center),
        ]
        .spacing(5),
        Length::Shrink,
    )
}

/// The unit of the chosen drawing and what it scales the reference by.
fn block_unit_group<'a>(state: &'a XrefAttachState) -> Element<'a, Message> {
    // A factor other than 1 resizes the reference; say so, as a source whose
    // header names the wrong unit lands at the wrong size.
    let scaled = !state.ignore_units
        && state
            .unit_factor
            .parse::<f64>()
            .is_ok_and(|factor| (factor - 1.0).abs() > 1e-9);
    let mut unit_rows = column![
        read_only_field(t!("Unit:").into_owned(), &state.unit_label, 52.0),
        read_only_field(t!("Factor:").into_owned(), &state.unit_factor, 52.0),
        labeled_checkbox(t!("Ignore block unit"), state.ignore_units, |v| msg(
            XrefAttachMsg::IgnoreUnits(v)
        )),
    ]
    .spacing(5);
    if scaled {
        unit_rows = unit_rows.push(text(t!("Scaled by the unit factor")).size(11).style(muted_style));
    }
    group(t!("Block Unit").into_owned(), unit_rows, Length::Shrink)
}

/// Where the file was found and the path that is saved.
fn details_section<'a>(state: &'a XrefAttachState) -> Element<'a, Message> {
    if state.details {
        group(
            t!("Location").into_owned(),
            column![
                read_only_field(t!("Found in:").into_owned(), &state.found_in, LABEL_WIDTH,),
                read_only_field(
                    t!("Saved path:").into_owned(),
                    &state.saved_path,
                    LABEL_WIDTH,
                ),
            ]
            .spacing(5),
            Length::Shrink,
        )
    } else {
        Space::new().height(0).into()
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;

    #[test]
    fn a_scale_is_a_factor_and_an_insertion_point_takes_arithmetic() {
        let mut state = XrefAttachState::new(Vec::new());
        state.uniform = true;
        state.scale[0] = "=3/2".into();
        assert_eq!(state.scale_values(), Some([1.5; 3]));
        state.scale[0] = "2m".into();
        assert_eq!(state.scale_values(), None, "a scale has no unit");
        state.insert = ["=2*3".into(), "1".into(), "0".into()];
        assert_eq!(state.insert_point(), Some(glam::DVec3::new(6.0, 1.0, 0.0)));
    }
}
