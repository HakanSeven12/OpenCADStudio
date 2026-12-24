//! Write Block (WBLOCK) dialog window — write a block, selected entities, or entire drawing to an external DWG/DXF file.

use std::fmt;

use document::Handle;
use iced::widget::{Space, button, column, combo_box, container, pick_list, row, text, text_input};
use iced::{Background, Border, Element, Fill, Length, Theme};

use crate::ui::message::Message;
use crate::entities::common::coordinate_text;
use crate::modules::draw::units;
use crate::t;
use crate::ui::style::form::{button_style, dialog_button, field_style, form_radio};

static ICON_PICK_POINT: &[u8] = include_bytes!("../../../../../assets/icons/point.svg");
static ICON_SELECT_OBJECTS: &[u8] =
    include_bytes!("../../../../../assets/icons/blocks/select_objects.svg");
static ICON_QUICK_SELECT: &[u8] = include_bytes!("../../../../../assets/icons/blocks/quick_select.svg");
static ICON_WARN: &[u8] = include_bytes!("../../../../../assets/icons/ui/warning_triangle.svg");

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum WblockSourceMode {
    Block,
    EntireDrawing,
    #[default]
    Objects,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum WblockObjectMode {
    #[default]
    Retain,
    Convert,
    Delete,
}

/// Dropdown entry for the Unit picker.
#[derive(Clone, PartialEq, Eq)]
pub struct UnitChoice {
    pub code: i16,
    pub label: &'static str,
}

impl fmt::Display for UnitChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = crate::i18n::translate(self.label);
        f.write_str(name.as_ref())
    }
}

/// The Write Block dialog's state.
pub struct WblockState {
    pub source_mode: WblockSourceMode,
    pub block_name: String,
    pub existing_blocks: Vec<String>,
    pub block_combo: combo_box::State<String>,

    pub base_point_x: String,
    pub base_point_y: String,
    pub base_point_z: String,

    pub selected_handles: Vec<Handle>,
    pub object_mode: WblockObjectMode,

    pub file_path: String,
    pub unit: i16,
    /// LUPREC — how many decimals the base point fields show. The fields are
    /// typed back, so they always print plain decimals rather than the
    /// drawing's formatted length style.
    pub precision: i16,

    pub error_message: Option<String>,
}

impl Clone for WblockState {
    fn clone(&self) -> Self {
        Self {
            source_mode: self.source_mode,
            block_name: self.block_name.clone(),
            existing_blocks: self.existing_blocks.clone(),
            block_combo: self.block_combo.clone(),
            base_point_x: self.base_point_x.clone(),
            base_point_y: self.base_point_y.clone(),
            base_point_z: self.base_point_z.clone(),
            selected_handles: self.selected_handles.clone(),
            object_mode: self.object_mode,
            file_path: self.file_path.clone(),
            unit: self.unit,
            precision: self.precision,
            error_message: self.error_message.clone(),
        }
    }
}

impl WblockState {
    pub fn new(
        existing_blocks: Vec<String>,
        pre_selected: Vec<Handle>,
        default_unit: i16,
        default_path: String,
        precision: i16,
    ) -> Self {
        let remembered_mode = crate::modules::insert::block_cmdline::defaults().wblock_mode;
        let zero = coordinate_text(0.0, precision);
        Self {
            source_mode: WblockSourceMode::Objects,
            // The field stays empty until the operator picks the block source;
            // showing a definition that is not in effect reads as the source.
            block_name: String::new(),
            block_combo: combo_box::State::new(existing_blocks.clone()),
            existing_blocks,
            base_point_x: zero.clone(),
            base_point_y: zero.clone(),
            base_point_z: zero,
            selected_handles: pre_selected,
            object_mode: match remembered_mode {
                crate::ui::window::block_definition::BlockObjectMode::Retain => {
                    WblockObjectMode::Retain
                }
                crate::ui::window::block_definition::BlockObjectMode::Convert => {
                    WblockObjectMode::Convert
                }
                crate::ui::window::block_definition::BlockObjectMode::Delete => {
                    WblockObjectMode::Delete
                }
            },
            file_path: platform_path(&default_path),
            unit: default_unit,
            precision,
            error_message: None,
        }
    }

    pub fn parse_base_point(&self) -> glam::DVec3 {
        let x = crate::entities::common::parse_typed_length(&self.base_point_x).unwrap_or(0.0);
        let y = crate::entities::common::parse_typed_length(&self.base_point_y).unwrap_or(0.0);
        let z = crate::entities::common::parse_typed_length(&self.base_point_z).unwrap_or(0.0);
        glam::DVec3::new(x, y, z)
    }

    /// A point taken from the drawing lands in the fields printed at the
    /// drawing's precision, the same way the dialog opened them.
    pub fn show_base_point(&mut self, point: glam::DVec3) {
        self.base_point_x = coordinate_text(point.x, self.precision);
        self.base_point_y = coordinate_text(point.y, self.precision);
        self.base_point_z = coordinate_text(point.z, self.precision);
    }
}

/// The path as this platform writes it, so the file row shows the separator the
/// operator sees in the file manager rather than the one the source used.
fn platform_path(text: &str) -> String {
    if std::path::MAIN_SEPARATOR == '\\' {
        text.replace('/', "\\")
    } else {
        text.replace('\\', "/")
    }
}

fn group<'a>(
    title: impl Into<String>,
    body: impl Into<Element<'a, Message>>,
    height: impl Into<Length>,
) -> Element<'a, Message> {
    container(
        column![
            text(title.into())
                .size(11)
                .style(|theme: &Theme| text::Style {
                    color: Some(crate::ui::style::readable::muted_text(theme)),
                }),
            body.into(),
        ]
        .spacing(4),
    )
    .padding([5, 8])
    .width(Fill)
    .height(height)
    .style(|theme: &Theme| container::Style {
        border: Border {
            width: 1.0,
            radius: 4.0.into(),
            color: theme.palette().background.strong.color,
        },
        ..Default::default()
    })
    .into()
}

pub fn view_window<'a>(
    state: &'a WblockState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let is_objects = state.source_mode == WblockSourceMode::Objects;
    let is_block = state.source_mode == WblockSourceMode::Block;

    // ── Source: Block Radio & Dropdown ─────────────────────────────────────────
    let block_radio = form_radio(
        t!("Block:"),
        WblockSourceMode::Block,
        Some(state.source_mode),
        |v0| Message::Wblock(WblockMsg::SourceMode(v0)),
    );

    let block_dropdown: Element<'a, Message> = if is_block {
        combo_box(
            &state.block_combo,
            "",
            if state.block_name.is_empty() {
                None
            } else {
                Some(&state.block_name)
            },
            |chosen: String| Message::Wblock(WblockMsg::BlockSelect(chosen)),
        )
        .on_input(|v0| Message::Wblock(WblockMsg::BlockName(v0)))
        .size(11)
        .padding([2, 5])
        .width(Fill)
        .into()
    } else {
        crate::ui::read_only::field(&state.block_name, 11.0, Fill)
    };

    let block_row = row![block_radio, block_dropdown]
        .spacing(8)
        .width(Fill)
        .align_y(iced::Center);

    let entire_drawing_radio = form_radio(
        t!("Entire drawing"),
        WblockSourceMode::EntireDrawing,
        Some(state.source_mode),
        |v0| Message::Wblock(WblockMsg::SourceMode(v0)),
    );

    let objects_radio = form_radio(
        t!("Objects"),
        WblockSourceMode::Objects,
        Some(state.source_mode),
        |v0| Message::Wblock(WblockMsg::SourceMode(v0)),
    );

    // ── Source: Base Point Sub-group ──────────────────────────────────────────
    let pick_pt_icon = crate::ui::icons::semantic(ICON_PICK_POINT, 14.0);
    let mut pick_pt_btn = button(
        row![pick_pt_icon, text(t!("Pick point")).size(11)]
            .spacing(6)
            .align_y(iced::Center),
    )
    .padding([3, 10]);

    if is_objects {
        pick_pt_btn = pick_pt_btn
            .on_press(Message::Wblock(WblockMsg::PickPoint))
            .style(button_style(false));
    } else {
        pick_pt_btn = pick_pt_btn.style(button_style(false));
    }

    let coord_row = |axis: &'static str, val: &'a str, on_input: fn(String) -> Message| {
        let input: Element<'a, Message> = if is_objects {
            crate::ui::style::panel_look::number_checked(
                text_input("", val)
                    .on_input(on_input)
                    .on_submit(Message::Wblock(WblockMsg::Apply))
                    .size(11)
                    .padding([2, 5])
                    .width(Fill),
                val,
                crate::entities::entry::LENGTH,
                field_style,
            )
        } else {
            crate::ui::read_only::field(val, 11.0, Fill)
        };
        row![
            text(axis)
                .size(11)
                .style(|theme: &Theme| text::Style {
                    color: Some(crate::ui::style::readable::muted_text(theme)),
                })
                .width(Length::Fixed(16.0)),
            input,
        ]
        .spacing(4)
        .align_y(iced::Center)
    };

    let base_point_group = group(
        t!("Base point").into_owned(),
        column![
            pick_pt_btn,
            Space::new().height(3),
            coord_row("X:", &state.base_point_x, |v0| Message::Wblock(WblockMsg::BaseX(v0))),
            coord_row("Y:", &state.base_point_y, |v0| Message::Wblock(WblockMsg::BaseY(v0))),
            coord_row("Z:", &state.base_point_z, |v0| Message::Wblock(WblockMsg::BaseZ(v0))),
        ]
        .spacing(3),
        Length::Fixed(142.0),
    );

    // ── Source: Objects Sub-group ─────────────────────────────────────────────
    let sel_obj_icon = crate::ui::icons::semantic(ICON_SELECT_OBJECTS, 14.0);
    let mut sel_obj_btn = button(
        row![sel_obj_icon, text(t!("Select objects")).size(11)]
            .spacing(6)
            .align_y(iced::Center),
    )
    .padding([3, 8]);

    let qsel_icon = crate::ui::icons::semantic(ICON_QUICK_SELECT, 14.0);
    let mut qsel_btn = button(qsel_icon).padding([3, 6]);

    if is_objects {
        sel_obj_btn = sel_obj_btn
            .on_press(Message::Wblock(WblockMsg::SelectObjects))
            .style(button_style(false));
        qsel_btn = qsel_btn
            .on_press(Message::Wblock(WblockMsg::QuickSelect))
            .style(button_style(false));
    } else {
        sel_obj_btn = sel_obj_btn.style(button_style(false));
        qsel_btn = qsel_btn.style(button_style(false));
    }

    let obj_btns_row = row![sel_obj_btn, qsel_btn].spacing(5).align_y(iced::Center);

    let object_radios = column![
        form_radio(
            t!("Retain"),
            WblockObjectMode::Retain,
            if is_objects {
                Some(state.object_mode)
            } else {
                None
            },
            |v0| Message::Wblock(WblockMsg::ObjectMode(v0)),
        ),
        form_radio(
            t!("Convert to block"),
            WblockObjectMode::Convert,
            if is_objects {
                Some(state.object_mode)
            } else {
                None
            },
            |v0| Message::Wblock(WblockMsg::ObjectMode(v0)),
        ),
        form_radio(
            t!("Delete from drawing"),
            WblockObjectMode::Delete,
            if is_objects {
                Some(state.object_mode)
            } else {
                None
            },
            |v0| Message::Wblock(WblockMsg::ObjectMode(v0)),
        ),
    ]
    .spacing(3);

    let count = state.selected_handles.len();
    let status_row: Element<'a, Message> = if !is_objects {
        Space::new().height(14).into()
    } else if count == 0 {
        row![
            crate::ui::icons::semantic_disabled(ICON_WARN, 13.0),
            text(t!("No objects selected"))
                .size(10)
                .style(|theme: &Theme| text::Style {
                    color: Some(crate::ui::style::readable::hint_text(theme)),
                }),
        ]
        .spacing(5)
        .align_y(iced::Center)
        .into()
    } else {
        row![
            text(crate::tf!("{count} objects selected"))
                .size(10)
                .style(|theme: &Theme| text::Style {
                    color: Some(theme.palette().primary.base.color),
                }),
        ]
        .spacing(5)
        .align_y(iced::Center)
        .into()
    };

    let objects_subgroup = group(
        t!("Objects").into_owned(),
        column![
            obj_btns_row,
            Space::new().height(2),
            object_radios,
            Space::new().height(2),
            status_row,
        ]
        .spacing(2),
        Length::Fixed(142.0),
    );

    let sub_panels = row![base_point_group, objects_subgroup]
        .spacing(8)
        .width(Fill);

    let source_group = group(
        t!("Source").into_owned(),
        column![
            block_row,
            entire_drawing_radio,
            objects_radio,
            Space::new().height(4),
            sub_panels,
        ]
        .spacing(4),
        Length::Shrink,
    );

    // ── Destination Group ─────────────────────────────────────────────────────
    let file_input = text_input("", &state.file_path)
        .on_input(|v0| Message::Wblock(WblockMsg::FilePath(v0)))
        .on_submit(Message::Wblock(WblockMsg::Apply))
        .style(field_style)
        .size(11)
        .padding([3, 6])
        .width(Fill);

    let browse_btn = button(
        container(text("...").size(11))
            .width(Fill)
            .align_x(iced::alignment::Horizontal::Center),
    )
    .width(Length::Fixed(28.0))
    .on_press(Message::Wblock(WblockMsg::BrowsePath))
    .style(button::secondary)
    .padding([3, 0]);

    let path_row = row![file_input, browse_btn]
        .spacing(5)
        .align_y(iced::Center);

    let unit_options: Vec<UnitChoice> = units::all()
        .map(|(code, label)| UnitChoice { code, label })
        .collect();

    let selected_unit = unit_options
        .iter()
        .find(|choice| choice.code == state.unit)
        .cloned();

    let unit_picker = pick_list(selected_unit, unit_options, |choice| choice.to_string())
        .on_select(|choice| Message::Wblock(WblockMsg::Unit(choice.code)))
        .text_size(11)
        .padding([2, 5])
        .width(Fill);

    let units_row = row![
        text(t!("Insert units:"))
            .size(11)
            .style(|theme: &Theme| text::Style {
                color: Some(crate::ui::style::readable::muted_text(theme)),
            }),
        Space::new().width(8),
        unit_picker,
        Space::new().width(Length::Fixed(33.0)),
    ]
    .spacing(4)
    .align_y(iced::Center);

    let destination_group = group(
        t!("Destination").into_owned(),
        column![
            text(t!("File name and path:"))
                .size(11)
                .style(|theme: &Theme| text::Style {
                    color: Some(crate::ui::style::readable::muted_text(theme)),
                }),
            path_row,
            Space::new().height(4),
            units_row,
        ]
        .spacing(3),
        Length::Shrink,
    );

    // ── Footer Bar ────────────────────────────────────────────────────────────
    let actions = row![
        Space::new().width(Fill),
        dialog_button(t!("OK"), Message::Wblock(WblockMsg::Apply), true),
        dialog_button(t!("Cancel"), Message::CloseModal, false),
        dialog_button(t!("Help"), Message::Wblock(WblockMsg::Help), false),
    ]
    .spacing(8)
    .align_y(iced::Center);

    // ── Error Banner ──────────────────────────────────────────────────────────
    let main_column = column![source_group, destination_group, actions,]
        .spacing(8)
        .padding([8, 10])
        .width(sizing.width);

    // The banner keeps its slot when hidden, so the fields keep their
    // widget-tree indices and the one being typed in its focus (#5364).
    let err_slot: Element<'a, Message> = if let Some(err) = &state.error_message {
        let err_banner = container(
            row![
                crate::ui::icons::semantic(ICON_WARN, 16.0),
                text(err.clone())
                    .size(11)
                    .style(|theme: &Theme| text::Style {
                        color: Some(theme.palette().background.strongest.text),
                    }),
                Space::new().width(Fill),
                button(text("×").size(12))
                    .on_press(Message::Wblock(WblockMsg::DismissError))
                    .style(button_style(false))
                    .padding([1, 6]),
            ]
            .spacing(8)
            .align_y(iced::Center),
        )
        .padding([6, 10])
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(
                theme.palette().danger.base.color.scale_alpha(0.18),
            )),
            border: Border {
                width: 1.0,
                radius: 4.0.into(),
                color: theme.palette().danger.base.color,
            },
            ..Default::default()
        });

        container(err_banner)
            .padding(iced::Padding {
                top: 10.0,
                right: 10.0,
                bottom: 0.0,
                left: 10.0,
            })
            .into()
    } else {
        Space::new().into()
    };

    column![err_slot, main_column].width(sizing.width).into()
}


/// The WBLOCK dialog and its write: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum WblockMsg {
    /// Write Block (WBLOCK) dialog messages
    SourceMode(WblockSourceMode),
    BlockName(String),
    BlockSelect(String),
    PickPoint,
    BaseX(String),
    BaseY(String),
    BaseZ(String),
    SelectObjects,
    QuickSelect,
    ObjectMode(WblockObjectMode),
    FilePath(String),
    BrowsePath,
    BrowsePathResult(Option<std::path::PathBuf>),
    Unit(i16),
    Apply,
    DismissError,
    Help,
    /// BSAVEFILE: the file picked for the block (`1`) open in the editor of
    /// the drawing (`0`).
    EditedBlockFile(u64, String, Option<std::path::PathBuf>),
    /// Trigger the WBLOCK save dialog for `block_name` (or `*` = selection).
    Save(String),
    /// Result of the WBLOCK save path dialog.
    SaveResult(String, Option<std::path::PathBuf>),
    /// Background extraction/write completion.
    WriteFinished(String, std::path::PathBuf, Result<(), String>),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_block_field_opens_empty_and_the_definitions_are_still_listed() {
        let state = WblockState::new(
            vec!["CHILD".to_string(), "PARENT".to_string()],
            vec![],
            6,
            "new block".to_string(),
            4,
        );
        assert!(
            state.block_name.is_empty(),
            "the block field shows a name that is not in effect: {:?}",
            state.block_name
        );
        assert_eq!(state.existing_blocks, vec!["CHILD", "PARENT"]);
        assert_eq!(
            state.block_combo.options(),
            &["CHILD".to_string(), "PARENT".to_string()],
            "choosing the block source has to offer the drawing's definitions"
        );
        assert_eq!(state.source_mode, WblockSourceMode::Objects);
    }

    #[test]
    fn the_base_point_prints_at_the_drawing_precision() {
        let state = WblockState::new(vec![], vec![], 6, "new block".to_string(), 2);
        assert_eq!(state.base_point_x, "0.00");
        assert_eq!(state.base_point_y, "0.00");
        assert_eq!(state.base_point_z, "0.00");
        assert_eq!(coordinate_text(7.126, 2), "7.13");
        assert_eq!(coordinate_text(2.5, 2), "2.50");
    }

    #[test]
    fn the_file_row_shows_the_platform_path_separator() {
        let state = WblockState::new(
            vec![],
            vec![],
            6,
            "C:/Users/me/drawings/new block".to_string(),
            4,
        );
        let expected = if std::path::MAIN_SEPARATOR == '\\' {
            "C:\\Users\\me\\drawings\\new block"
        } else {
            "C:/Users/me/drawings/new block"
        };
        assert_eq!(state.file_path, expected);
    }
}

impl WblockState {
    /// Applies a message that only edits the dialog's fields. Hands back the
    /// messages that need the drawing or a command, for the application.
    pub fn edit(&mut self, msg: WblockMsg) -> Option<WblockMsg> {
        match msg {
            WblockMsg::SourceMode(mode) => self.source_mode = mode,
            WblockMsg::BlockName(name) => self.block_name = name,
            WblockMsg::BlockSelect(name) => self.select_block(name),
            WblockMsg::BaseX(val) => self.base_point_x = val,
            WblockMsg::BaseY(val) => self.base_point_y = val,
            WblockMsg::BaseZ(val) => self.base_point_z = val,
            WblockMsg::ObjectMode(mode) => self.object_mode = mode,
            WblockMsg::FilePath(path) => self.file_path = path,
            WblockMsg::BrowsePathResult(path) => {
                if let Some(path) = path {
                    self.file_path = path.to_string_lossy().to_string();
                }
            }
            WblockMsg::Unit(unit) => self.unit = unit,
            WblockMsg::DismissError => self.error_message = None,
            other => return Some(other),
        }
        None
    }

    /// A block picked from the list; a file still named after the default
    /// or another block follows it.
    fn select_block(&mut self, name: String) {
        self.block_name = name.clone();
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let current_path = std::path::Path::new(&self.file_path);
        let file_stem = current_path.file_stem().and_then(|s| s.to_str());
        let is_default_or_block = file_stem == Some("new_block")
            || self
                .existing_blocks
                .iter()
                .any(|b| Some(b.as_str()) == file_stem);
        if !is_default_or_block {
            return;
        }
        let extension = current_path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("dwg");
        let new_file_name = format!("{trimmed}.{extension}");
        self.file_path = match current_path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => {
                parent.join(new_file_name).to_string_lossy().to_string()
            }
            _ => new_file_name,
        };
    }
}
