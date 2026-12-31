//! Block Definition dialog window — create or redefine a block definition.
//! Prompted when the user runs the `BLOCK` or `BMAKE` command.

use std::fmt;

use document::Handle;
use iced::widget::{
    Space, button, checkbox, column, combo_box, container, mouse_area, pick_list, row, stack, text,
    text_editor, text_input,
};
use iced::{Background, Border, Element, Fill, Length, Theme};

use crate::ui::message::Message;
use crate::entities::common::coordinate_text;
use crate::modules::draw::units;
use crate::scene::WireModel;
use crate::t;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button, field_style, form_radio};
pub use crate::scene::BlockObjectMode;
pub use crate::modules::insert::block_cmdline::invalid_block_name_char;

static ICON_PICK_POINT: &[u8] = include_bytes!("../../../../../assets/icons/point.svg");
static ICON_SELECT_OBJECTS: &[u8] =
    include_bytes!("../../../../../assets/icons/blocks/select_objects.svg");
static ICON_QUICK_SELECT: &[u8] = include_bytes!("../../../../../assets/icons/blocks/quick_select.svg");
static ICON_WARN: &[u8] = include_bytes!("../../../../../assets/icons/ui/warning_triangle.svg");

/// Dropdown entry for the Block Unit picker.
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

/// The Block Definition dialog's working copy.
pub struct BlockDefinitionState {
    pub name: String,
    pub existing_names: Vec<String>,
    pub name_combo: combo_box::State<String>,
    pub base_point_specify_onscreen: bool,
    pub base_point_x: String,
    pub base_point_y: String,
    pub base_point_z: String,
    pub objects_specify_onscreen: bool,
    pub selected_handles: Vec<Handle>,
    pub object_mode: BlockObjectMode,
    pub annotative: bool,
    pub match_orientation: bool,
    pub scale_uniformly: bool,
    pub allow_exploding: bool,
    pub unit: i16,
    /// LUPREC — how many decimals the base point fields show. The fields are
    /// typed back, so they always print plain decimals rather than the
    /// drawing's formatted length style.
    pub precision: i16,
    pub description: String,
    pub description_content: text_editor::Content,
    pub hyperlink_url: String,
    pub hyperlink_desc: String,
    pub error_message: Option<String>,
    pub confirm_redefine: Option<String>,
    pub desc_placeholder: String,
    /// The selected objects, or the chosen existing definition, as drawn in
    /// the name card.
    pub preview: Vec<WireModel>,
    /// OK was pressed with no objects: the band offers to select some or to
    /// define an empty block.
    pub empty_prompt: bool,
    /// Open the new block in the block editor once it is defined.
    pub open_in_editor: bool,
}

impl Clone for BlockDefinitionState {
    fn clone(&self) -> Self {
        Self {
            name: self.name.clone(),
            existing_names: self.existing_names.clone(),
            name_combo: self.name_combo.clone(),
            base_point_specify_onscreen: self.base_point_specify_onscreen,
            base_point_x: self.base_point_x.clone(),
            base_point_y: self.base_point_y.clone(),
            base_point_z: self.base_point_z.clone(),
            objects_specify_onscreen: self.objects_specify_onscreen,
            selected_handles: self.selected_handles.clone(),
            object_mode: self.object_mode,
            annotative: self.annotative,
            match_orientation: self.match_orientation,
            scale_uniformly: self.scale_uniformly,
            allow_exploding: self.allow_exploding,
            unit: self.unit,
            precision: self.precision,
            description: self.description.clone(),
            description_content: text_editor::Content::with_text(&self.description),
            hyperlink_url: self.hyperlink_url.clone(),
            hyperlink_desc: self.hyperlink_desc.clone(),
            error_message: self.error_message.clone(),
            confirm_redefine: self.confirm_redefine.clone(),
            desc_placeholder: self.desc_placeholder.clone(),
            preview: self.preview.clone(),
            empty_prompt: self.empty_prompt,
            open_in_editor: self.open_in_editor,
        }
    }
}

impl BlockDefinitionState {
    pub fn new(
        existing_names: Vec<String>,
        pre_selected: Vec<Handle>,
        default_unit: i16,
        precision: i16,
    ) -> Self {
        // The on-screen switches, the conversion and Allow exploding start
        // where the dialog was last confirmed.
        let remembered = *crate::modules::insert::block_cmdline::defaults();
        let zero = coordinate_text(0.0, precision);
        Self {
            name: String::new(),
            name_combo: combo_box::State::new(existing_names.clone()),
            existing_names,
            base_point_specify_onscreen: remembered.base_on_screen,
            base_point_x: zero.clone(),
            base_point_y: zero.clone(),
            base_point_z: zero,
            objects_specify_onscreen: remembered.objects_on_screen,
            selected_handles: pre_selected,
            object_mode: remembered.mode,
            annotative: false,
            match_orientation: false,
            scale_uniformly: false,
            allow_exploding: remembered.allow_exploding,
            unit: default_unit,
            precision,
            description: String::new(),
            description_content: text_editor::Content::new(),
            hyperlink_url: String::new(),
            hyperlink_desc: String::new(),
            error_message: None,
            confirm_redefine: None,
            desc_placeholder: crate::t!("Enter block description...").into_owned(),
            preview: Vec::new(),
            empty_prompt: false,
            open_in_editor: remembered.open_in_editor,
        }
    }

    pub fn parse_base_point(&self) -> glam::DVec3 {
        typed_point(&self.base_point_x, &self.base_point_y, &self.base_point_z)
    }

    /// Show a base point in the fields — a definition's existing base when
    /// redefining, or a point picked from the drawing — printed at the
    /// drawing's precision.
    pub fn set_base_point(&mut self, base: glam::DVec3) {
        self.base_point_x = coordinate_text(base.x, self.precision);
        self.base_point_y = coordinate_text(base.y, self.precision);
        self.base_point_z = coordinate_text(base.z, self.precision);
    }

    pub fn is_existing_name(&self) -> bool {
        let trimmed = self.name.trim();
        !trimmed.is_empty()
            && self
                .existing_names
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(trimmed))
    }

    pub fn invalid_name_char(&self) -> Option<char> {
        invalid_block_name_char(&self.name)
    }
}

/// The point three coordinate fields name; one that cannot be read counts as 0.
pub fn typed_point(x: &str, y: &str, z: &str) -> glam::DVec3 {
    let read = |text| crate::entities::common::parse_typed_length(text).unwrap_or(0.0);
    glam::DVec3::new(read(x), read(y), read(z))
}

pub fn group<'a>(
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

pub fn labeled_checkbox<'a>(
    label: impl Into<String>,
    is_checked: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    row![
        checkbox(is_checked).on_toggle(on_toggle).size(14),
        text(label.into()).size(11),
    ]
    .spacing(5)
    .align_y(iced::Center)
    .into()
}

/// The in-window warning shown when OK is pressed with no objects: select
/// some, or define an empty block.
fn empty_band<'a>() -> Element<'a, Message> {
    container(
        row![
            crate::ui::icons::semantic(ICON_WARN, 15.0),
            text(t!("No objects are selected for the block."))
                .size(11)
                .width(Fill),
            button(text(t!("Select objects")).size(11))
                .on_press(Message::BlockDef(BlockDefMsg::SelectObjects))
                .style(button_style(false))
                .padding([4, 12]),
            button(text(t!("Create empty block")).size(11))
                .on_press(Message::BlockDef(BlockDefMsg::CreateEmpty))
                .style(button_style(false))
                .padding([4, 12]),
        ]
        .spacing(10)
        .align_y(iced::Center),
    )
    .padding([7, 10])
    .width(Fill)
    .style(|_: &Theme| {
        // Amber: the theme's warning colour is not a caution tone in every theme.
        let warn = iced::Color::from_rgb8(0xD9, 0xA4, 0x00);
        container::Style {
            background: Some(Background::Color(warn.scale_alpha(0.16))),
            border: Border {
                width: 1.0,
                radius: 6.0.into(),
                color: warn,
            },
            ..Default::default()
        }
    })
    .into()
}

/// Id of the card holding the Name field, so focus can be sent into it.
const NAME_CARD_ID: &str = "block-definition-name-card";

/// Give the Name field the keyboard: the first field inside the name card.
pub fn focus_name<T>() -> iced::Task<T> {
    use iced::advanced::widget::operation::{focusable, scope};
    let id = iced::widget::Id::new(NAME_CARD_ID);
    iced_runtime::task::effect(iced_runtime::Action::widget(scope(
        id,
        focusable::focus_next(),
    )))
}

pub fn view_window<'a>(
    state: &'a BlockDefinitionState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    // ── Name Row ─────────────────────────────────────────────────────────────
    let name_column = name_fields(state);

    // The name card carries a live preview of the selected objects, or of
    // the existing definition the name picks.
    let preview = container(super::block_palette::preview_canvas(&state.preview, 86.0))
        .padding(3)
        .width(Length::Fixed(150.0))
        .height(Length::Fixed(92.0))
        .style(crate::ui::window::pdf_dialogs::well_style);
    let name_section = container(row![name_column, preview].spacing(12).align_y(iced::Center))
        .id(NAME_CARD_ID)
        .padding([8, 10])
        .width(Fill)
        .style(crate::ui::window::pdf_dialogs::card_style);

    // ── Group: Base Point ─────────────────────────────────────────────────────
    let base_point_group = base_point_card(state);

    // ── Group: Objects ────────────────────────────────────────────────────────
    let objects_group = objects_card(state);

    // ── Group: Behavior ───────────────────────────────────────────────────────
    let behavior_group = behavior_card(state);

    // ── Group: Settings (Column 1 Bottom) ─────────────────────────────────────
    let settings_group = settings_card(state);

    // ── Group: Description (Column 2 Bottom) ──────────────────────────────────
    let description_group = description_card(state);

    // ── Layout Assembly: Left Column & Right Column ───────────────────────────
    let left_column = column![base_point_group, settings_group,]
        .spacing(6)
        .width(Length::FillPortion(1));

    let top_right_row = row![objects_group, behavior_group,].spacing(6).width(Fill);

    let right_column = column![top_right_row, description_group,]
        .spacing(6)
        .width(Length::FillPortion(2));

    let main_body = row![left_column, right_column].spacing(6).width(Fill);

    // ── Footer Bar ────────────────────────────────────────────────────────────
    let actions = row![
        button(text("?").size(12))
            .on_press(Message::BlockDef(BlockDefMsg::Help))
            .style(button_style(false))
            .padding([3, 10]),
        Space::new().width(Fill),
        dialog_button(t!("Cancel"), Message::CloseModal, false),
        dialog_button(t!("OK"), Message::BlockDef(BlockDefMsg::Apply), true),
    ]
    .spacing(8)
    .align_y(iced::Center);

    // ── Open in the block editor ─────────────────────────────────────────────
    let editor_card = container(
        column![
            row![
                iced::widget::toggler(state.open_in_editor)
                    .on_toggle(|v0| Message::BlockDef(BlockDefMsg::OpenInEditor(v0)))
                    .size(16.0),
                text(t!("Open in block editor after creating")).size(11),
            ]
            .spacing(8)
            .align_y(iced::Center),
            text(t!(
                "Specify On-screen, the object option, Allow exploding and this switch are remembered for the next time."
            ))
            .size(10)
            .style(muted_style),
        ]
        .spacing(4),
    )
    .padding([8, 10])
    .width(Fill)
    .style(crate::ui::window::pdf_dialogs::card_style);

    // ── Error Banner ──────────────────────────────────────────────────────────
    // The optional bands keep a slot of their own when hidden: a child list
    // that changes length moves the fields after it to other widget-tree
    // indices, and the field being typed in loses its focus (#5364).
    let empty_slot: Element<'a, Message> = if state.empty_prompt {
        empty_band()
    } else {
        Space::new().into()
    };
    let name_rows = column![name_section, empty_slot].spacing(if state.empty_prompt { 6 } else { 0 });
    let main_column = column![name_rows]
        .push(main_body)
        .push(editor_card)
        .push(actions)
        .spacing(6)
        .padding([8, 10])
        .width(sizing.width);

    let err_slot = error_slot(state);

    let main_content = column![err_slot, main_column].width(sizing.width).into();

    // ── Confirm Redefinition Guard ────────────────────────────────────────────
    if state.confirm_redefine.is_some() {
        return redefine_guard(main_content);
    }

    main_content
}

fn name_fields<'a>(state: &'a BlockDefinitionState) -> iced::widget::Column<'a, Message> {
    let name_combo = combo_box(
        &state.name_combo,
        t!("Block name").as_ref(),
        if state.name.is_empty() {
            None
        } else {
            Some(&state.name)
        },
        |chosen: String| Message::BlockDef(BlockDefMsg::NameSelect(chosen)),
    )
    .on_input(|v0| Message::BlockDef(BlockDefMsg::Name(v0)))
    .size(11)
    .padding([3, 6])
    .width(Fill);

    let name_hint: Option<Element<'a, Message>> = if let Some(invalid_char) =
        state.invalid_name_char()
    {
        Some(
            text(crate::tf!("Invalid character '{invalid_char}' in block name (\\ < > / ? \" : ; * | , = ` are not allowed)"))
                .size(10)
                .style(|theme: &Theme| text::Style {
                    color: Some(theme.palette().danger.base.color),
                })
                .into(),
        )
    } else if state.is_existing_name() {
        Some(
            text(crate::tf!(
                "Block \"{}\" already exists — will redefine upon OK",
                state.name.trim()
            ))
            .size(10)
            .style(|theme: &Theme| text::Style {
                color: Some(theme.palette().primary.base.color),
            })
            .into(),
        )
    } else {
        None
    };

    let mut name_column = column![text(t!("Name:")).size(11).style(muted_style), name_combo,]
        .spacing(3)
        .width(Fill);

    if let Some(hint) = name_hint {
        name_column = name_column.push(hint);
    }
    name_column
}

fn base_point_card<'a>(state: &'a BlockDefinitionState) -> Element<'a, Message> {
    let base_onscreen = labeled_checkbox(
        t!("Specify On-screen"),
        state.base_point_specify_onscreen,
        |v0| Message::BlockDef(BlockDefMsg::BaseOnScreen(v0)),
    );

    let pick_pt_icon = crate::ui::icons::semantic(ICON_PICK_POINT, 15.0);

    let mut pick_pt_btn = button(
        row![pick_pt_icon, text(t!("Pick point")).size(11)]
            .spacing(5)
            .align_y(iced::Center),
    )
    .padding([3, 8]);

    if !state.base_point_specify_onscreen {
        pick_pt_btn = pick_pt_btn
            .on_press(Message::BlockDef(BlockDefMsg::PickPoint))
            .style(button_style(false));
    }

    let coord_row = |axis: &'static str, val: &'a str, on_input: fn(String) -> Message| {
        let is_enabled = !state.base_point_specify_onscreen;
        let input: Element<'a, Message> = if is_enabled {
            crate::ui::style::panel_look::number_checked(
                text_input("", val)
                    .on_input(on_input)
                    .on_submit(Message::BlockDef(BlockDefMsg::Apply))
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
                .style(muted_style)
                .width(Length::Fixed(16.0)),
            input,
        ]
        .spacing(4)
        .align_y(iced::Center)
    };

    group(
        t!("Base point").into_owned(),
        column![
            base_onscreen,
            Space::new().height(1),
            pick_pt_btn,
            Space::new().height(2),
            coord_row("X:", &state.base_point_x, |v0| Message::BlockDef(BlockDefMsg::BaseX(v0))),
            coord_row("Y:", &state.base_point_y, |v0| Message::BlockDef(BlockDefMsg::BaseY(v0))),
            coord_row("Z:", &state.base_point_z, |v0| Message::BlockDef(BlockDefMsg::BaseZ(v0))),
        ]
        .spacing(3),
        Length::Fixed(152.0),
    )
}

fn objects_card<'a>(state: &'a BlockDefinitionState) -> Element<'a, Message> {
    let objects_onscreen = labeled_checkbox(
        t!("Specify On-screen"),
        state.objects_specify_onscreen,
        |v0| Message::BlockDef(BlockDefMsg::ObjectsOnScreen(v0)),
    );

    let sel_obj_icon = crate::ui::icons::semantic(ICON_SELECT_OBJECTS, 15.0);

    let mut sel_obj_btn = button(
        row![sel_obj_icon, text(t!("Select objects")).size(11)]
            .spacing(5)
            .align_y(iced::Center),
    )
    .padding([3, 8]);

    if !state.objects_specify_onscreen {
        sel_obj_btn = sel_obj_btn
            .on_press(Message::BlockDef(BlockDefMsg::SelectObjects))
            .style(button_style(false));
    }

    let qsel_icon = crate::ui::icons::semantic(ICON_QUICK_SELECT, 15.0);
    let mut qsel_btn = button(qsel_icon).padding([3, 5]).style(button_style(false));

    if !state.objects_specify_onscreen {
        qsel_btn = qsel_btn.on_press(Message::BlockDef(BlockDefMsg::QuickSelect));
    }

    let btns_row = row![sel_obj_btn, qsel_btn].spacing(5).align_y(iced::Center);

    let radios = column![
        form_radio(
            t!("Retain"),
            BlockObjectMode::Retain,
            Some(state.object_mode),
            |v0| Message::BlockDef(BlockDefMsg::ObjectMode(v0)),
        ),
        form_radio(
            t!("Convert to block"),
            BlockObjectMode::Convert,
            Some(state.object_mode),
            |v0| Message::BlockDef(BlockDefMsg::ObjectMode(v0)),
        ),
        form_radio(
            t!("Delete"),
            BlockObjectMode::Delete,
            Some(state.object_mode),
            |v0| Message::BlockDef(BlockDefMsg::ObjectMode(v0)),
        ),
    ]
    .spacing(2);

    let count = state.selected_handles.len();
    let status_row: Element<'a, Message> = if count == 0 {
        row![
            crate::ui::icons::semantic(ICON_WARN, 13.0),
            text(t!("No objects selected"))
                .size(10)
                .style(|theme: &Theme| text::Style {
                    color: Some(crate::ui::style::readable::muted_text(theme)),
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

    group(
        t!("Objects").into_owned(),
        column![
            objects_onscreen,
            Space::new().height(1),
            btns_row,
            Space::new().height(2),
            radios,
            Space::new().height(2),
            status_row,
        ]
        .spacing(2),
        Length::Fixed(152.0),
    )
}

fn behavior_card<'a>(state: &'a BlockDefinitionState) -> Element<'a, Message> {
    let annotative_cb = labeled_checkbox(
        t!("Annotative"),
        state.annotative,
        |v0| Message::BlockDef(BlockDefMsg::Annotative(v0)),
    );

    let match_orient_cb: Element<'a, Message> = if state.annotative {
        row![
            Space::new().width(16),
            checkbox(state.match_orientation)
                .on_toggle(|v0| Message::BlockDef(BlockDefMsg::MatchOrientation(v0)))
                .size(13),
            column![
                text(t!("Match block orientation")).size(10),
                text(t!("to layout")).size(10),
            ]
            .spacing(1),
        ]
        .spacing(5)
        .align_y(iced::Center)
        .into()
    } else {
        row![
            Space::new().width(16),
            checkbox(false).size(13),
            column![
                text(t!("Match block orientation"))
                    .size(10)
                    .style(muted_style),
                text(t!("to layout")).size(10).style(muted_style),
            ]
            .spacing(1),
        ]
        .spacing(5)
        .align_y(iced::Center)
        .into()
    };

    let scale_uniform_cb = labeled_checkbox(
        t!("Scale uniformly"),
        state.scale_uniformly,
        |v0| Message::BlockDef(BlockDefMsg::ScaleUniformly(v0)),
    );

    let allow_explode_cb = labeled_checkbox(
        t!("Allow exploding"),
        state.allow_exploding,
        |v0| Message::BlockDef(BlockDefMsg::AllowExploding(v0)),
    );

    group(
        t!("Behavior").into_owned(),
        column![
            annotative_cb,
            Space::new().height(2),
            match_orient_cb,
            Space::new().height(4),
            scale_uniform_cb,
            Space::new().height(4),
            allow_explode_cb,
        ]
        .spacing(3),
        Length::Fixed(152.0),
    )
}

fn settings_card(state: &BlockDefinitionState) -> Element<'_, Message> {
    let unit_options: Vec<UnitChoice> = units::all()
        .map(|(code, label)| UnitChoice { code, label })
        .collect();

    let selected_unit = unit_options
        .iter()
        .find(|choice| choice.code == state.unit)
        .cloned();

    let unit_picker = pick_list(selected_unit, unit_options, |choice| choice.to_string())
        .on_select(|choice| Message::BlockDef(BlockDefMsg::Unit(choice.code)))
        .text_size(11)
        .padding([2, 5])
        .width(Fill);

    let hyperlink_btn = button(
        text(if state.hyperlink_url.is_empty() {
            t!("Hyperlink...")
        } else {
            t!("Hyperlink*")
        })
        .size(11),
    )
    .on_press(Message::BlockDef(BlockDefMsg::Hyperlink))
    .style(button_style(false))
    .padding([3, 14]);

    group(
        t!("Settings").into_owned(),
        column![
            text(t!("Block unit:")).size(10).style(muted_style),
            unit_picker,
            Space::new().height(6),
            row![
                Space::new().width(Fill),
                hyperlink_btn,
                Space::new().width(Fill)
            ],
        ]
        .spacing(3),
        Length::Fixed(102.0),
    )
}

fn description_card(state: &BlockDefinitionState) -> Element<'_, Message> {
    let desc_editor = text_editor(&state.description_content)
        .on_action(|v0| Message::BlockDef(BlockDefMsg::DescriptionAction(v0)))
        .placeholder(&state.desc_placeholder)
        .size(11)
        .padding([4, 6])
        .height(Fill)
        .style(|theme: &Theme, status| {
            let palette = theme.palette();
            let border_color = match status {
                text_editor::Status::Focused { .. } => palette.primary.base.color,
                _ => palette.background.neutral.color,
            };
            text_editor::Style {
                background: Background::Color(palette.background.base.color),
                border: Border {
                    color: border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                placeholder: crate::ui::style::readable::hint_text(theme),
                value: palette.background.base.text,
                selection: palette.primary.base.color.scale_alpha(0.5),
            }
        });

    group(
        t!("Description").into_owned(),
        desc_editor,
        Length::Fixed(102.0),
    )
}

fn error_slot(state: &BlockDefinitionState) -> Element<'_, Message> {
    if let Some(err) = &state.error_message {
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
                    .on_press(Message::BlockDef(BlockDefMsg::DismissError))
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
                top: 12.0,
                right: 12.0,
                bottom: 2.0,
                left: 12.0,
            })
            .into()
    } else {
        Space::new().into()
    }
}

/// The question, over the dimmed dialog, before a definition is replaced.
fn redefine_guard(main_content: Element<'_, Message>) -> Element<'_, Message> {
    let question = t!("The block definition has changed. Do you want to redefine it ?");
    let shield = mouse_area(
        container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(
                    theme.palette().background.strongest.color.scale_alpha(0.55),
                )),
                ..Default::default()
            }),
    )
    .on_press(Message::BlockDef(BlockDefMsg::ConfirmRedefine(false)));

    let panel = container(
        column![
            text(question)
                .size(13)
                .align_x(iced::alignment::Horizontal::Center),
            Space::new().height(16),
            row![
                dialog_button(
                    t!("Redefine"),
                    Message::BlockDef(BlockDefMsg::ConfirmRedefine(true)),
                    false
                ),
                // Default / safe focus on "No"
                dialog_button(t!("No"), Message::BlockDef(BlockDefMsg::ConfirmRedefine(false)), true),
            ]
            .spacing(12)
            .align_y(iced::Center),
        ]
        .spacing(0)
        .align_x(iced::alignment::Horizontal::Center),
    )
    .padding([20, 24])
    .style(container::rounded_box);

    stack![
        main_content,
        shield,
        container(panel)
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Fill)
            .center_y(Fill),
    ]
    .into()
}

/// The Block Definition dialog: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum BlockDefMsg {
    /// Block Definition dialog field updates
    Name(String),
    NameSelect(String),
    BaseOnScreen(bool),
    PickPoint,
    BaseX(String),
    BaseY(String),
    BaseZ(String),
    ObjectsOnScreen(bool),
    SelectObjects,
    QuickSelect,
    ObjectMode(BlockObjectMode),
    Annotative(bool),
    MatchOrientation(bool),
    ScaleUniformly(bool),
    AllowExploding(bool),
    Unit(i16),
    Description(String),
    DescriptionAction(iced::widget::text_editor::Action),
    Hyperlink,
    Apply,
    ConfirmRedefine(bool),
    DismissError,
    Help,
    /// Block Definition: open the new block in the block editor.
    OpenInEditor(bool),
    /// Block Definition: define the block with no objects.
    CreateEmpty,
}

impl BlockDefinitionState {
    /// Applies a message that only edits the dialog's fields. Hands back the
    /// messages that need the drawing, a command or another window.
    pub fn edit(&mut self, msg: BlockDefMsg) -> Option<BlockDefMsg> {
        match msg {
            BlockDefMsg::BaseOnScreen(on) => self.base_point_specify_onscreen = on,
            BlockDefMsg::BaseX(val) => {
                self.base_point_specify_onscreen = false;
                self.base_point_x = val;
            }
            BlockDefMsg::BaseY(val) => {
                self.base_point_specify_onscreen = false;
                self.base_point_y = val;
            }
            BlockDefMsg::BaseZ(val) => {
                self.base_point_specify_onscreen = false;
                self.base_point_z = val;
            }
            BlockDefMsg::ObjectsOnScreen(on) => self.objects_specify_onscreen = on,
            BlockDefMsg::ObjectMode(mode) => self.object_mode = mode,
            BlockDefMsg::Annotative(on) => {
                self.annotative = on;
                if !on {
                    self.match_orientation = false;
                }
            }
            BlockDefMsg::MatchOrientation(on) => self.match_orientation = on,
            BlockDefMsg::ScaleUniformly(on) => self.scale_uniformly = on,
            BlockDefMsg::AllowExploding(on) => self.allow_exploding = on,
            BlockDefMsg::Unit(unit) => self.unit = unit,
            BlockDefMsg::Description(desc) => self.description = desc,
            BlockDefMsg::DescriptionAction(action) => {
                self.description_content.perform(action);
                self.description = self.description_content.text();
            }
            BlockDefMsg::DismissError => self.error_message = None,
            BlockDefMsg::OpenInEditor(on) => self.open_in_editor = on,
            BlockDefMsg::ConfirmRedefine(false) => self.confirm_redefine = None,
            other => return Some(other),
        }
        None
    }
}
