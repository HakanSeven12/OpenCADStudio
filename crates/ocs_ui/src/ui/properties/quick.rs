//! The small box with the chosen properties of an object: Quick Properties
//! beside what is selected, the tooltip beside what the pointer rests on.
//! Its rows are those of the Properties palette, so a value changes the
//! same way in all three.

use super::*;
use crate::entities::property_catalog::{self, BLOCK_PARAMETERS};
use crate::scene::model::object::Property;
use crate::ui::cui::object_props::{is_part, ObjectProps, Which};
use crate::ui::messages::ColorWindowMsg;
use crate::ui::style::anno_object_scale::AnnoObjectMsg;
use crate::ui::style::{kit_metrics as km, panel_look as pl};
use iced::widget::{column, row, Space};

/// Characters of the title of a box.
const TITLE_CHARS: usize = 34;
/// What a value has beside its text: the padding and the border of a field.
const FIELD_ROOM: f32 = 2.0 * km::CELL_PAD_X + 2.0 * km::LINE;
/// The same with the arrow of a list.
const LIST_ROOM: f32 = 28.0;
/// The same with the swatch of a colour and the arrow.
const SWATCH_ROOM: f32 = 48.0;
/// The same with the two arrows of a stepper.
const STEPPER_ROOM: f32 = 56.0;
/// The room left of the title: it starts where the text of the cells
/// under it does.
const TITLE_LEFT: f32 = km::LINE + km::CELL_PAD_X;

/// The width of `text` in a row.
fn wide(text: &str) -> f32 {
    crate::ui::ribbon::text_width(text, ui_text::UI, iced::Font::default())
}

/// The width of the widest of `options`. A drawing can have thousands of
/// layers or blocks, and this is asked on every draw: only the ones with the
/// most characters are measured, and remembered.
fn widest<S: AsRef<str>>(options: impl Iterator<Item = S>) -> f32 {
    const MEASURED: usize = 6;
    let mut longest: Vec<(usize, S)> = Vec::with_capacity(MEASURED + 1);
    for option in options {
        let chars = option.as_ref().chars().count();
        if longest.len() == MEASURED && longest.last().is_some_and(|(n, _)| *n >= chars) {
            continue;
        }
        let at = longest.partition_point(|(n, _)| *n >= chars);
        longest.insert(at, (chars, option));
        longest.truncate(MEASURED);
    }
    longest
        .iter()
        .map(|(_, option)| {
            crate::ui::style::text_metrics::width(option.as_ref(), ui_text::UI, false)
        })
        .fold(0.0, f32::max)
}

/// How the box of a panel stands, until another selection is made.
#[derive(Clone, Debug, Default)]
pub struct BoxState {
    /// Closed with its ✕.
    pub closed: bool,
    /// The pointer was in the box: it shows all its rows.
    pub unfolded: bool,
    /// The kinds of object in the selection, each with whether the object
    /// is closed; found when the box is first drawn.
    pub kinds: std::cell::OnceCell<Vec<(String, bool)>>,
}

/// What the tooltip asks of the application.
#[derive(Clone, Debug)]
pub enum RolloverMsg {
    /// A row's own message: it is of the object in the tooltip, not of the
    /// selected one.
    Row(PropMsg),
    /// The colour window, opened from a row.
    Color(ColorWindowMsg),
    /// The pointer came into the box, or left it.
    Over(bool),
    /// The title was pressed: start moving the box.
    Grab,
    Close,
    /// The pointer left the drawing or the box, and all messages of that
    /// move are in.
    Left,
    /// The button that opens the annotation scales of an object.
    Scales,
    /// A button that only works on what is selected.
    Nothing,
}

impl RolloverMsg {
    /// `message` of a row, for the object in the tooltip.
    pub fn of_row(message: Message) -> Message {
        match message {
            Message::Prop(msg) => Message::Rollover(RolloverMsg::Row(msg)),
            Message::ColorWindow(msg) => Message::Rollover(RolloverMsg::Color(msg)),
            Message::AnnoObject(AnnoObjectMsg::ScaleOpen) => Message::Rollover(RolloverMsg::Scales),
            Message::Rollover(_) => message,
            _ => Message::Rollover(RolloverMsg::Nothing),
        }
    }
}

/// What a box shows of a panel, and how.
pub struct PropBox<'a> {
    pub which: Which,
    /// The lists of the kinds of object in it, each with whether the object
    /// is closed. A row shows when it does for all of them.
    pub lists: Vec<(&'a ObjectProps, bool)>,
    /// The lists of the picked parts of the object.
    pub parts: Vec<&'a ObjectProps>,
    /// Only what every object has.
    pub general_only: bool,
    /// The parameters of a block too.
    pub block_parameters: bool,
    /// Folded to this many rows.
    pub fold: Option<usize>,
    /// The theme of a box that lets the drawing through (see
    /// [`crate::ui::style::chrome::see_through`]); none for a solid one.
    pub see_through: Option<Theme>,
}

impl PropBox<'_> {
    /// Whether `property` has a row.
    pub fn shows(&self, property: &Property) -> bool {
        let id = property_catalog::row_id(property);
        if id == BLOCK_PARAMETERS && !self.block_parameters {
            return false;
        }
        // How many parts are picked, then what they measure.
        if id == "picked_parts" {
            return true;
        }
        if id.starts_with("picked_") {
            return self
                .parts
                .iter()
                .any(|props| props.shows(Which::Rollover, id, false));
        }
        !self.lists.is_empty()
            && self
                .lists
                .iter()
                .all(|(props, closed)| props.shows(self.which, id, *closed))
    }

    /// Whether anything of `panel` shows.
    pub fn has_rows(&self, panel: &PropertiesPanel) -> bool {
        let mut open = panel.sections.iter().filter(|section| self.open(section));
        open.any(|section| section.props.iter().any(|p| self.shows(p)))
    }

    fn open(&self, section: &PropSection) -> bool {
        !self.general_only || section.title == t!("General")
    }
}

impl PropertiesPanel {
    /// The fields of the box Tab steps through.
    pub fn box_tab_order(&self, shown: &PropBox<'_>) -> Vec<FieldKey> {
        self.tab_order_of(|section| shown.open(section), |p| shown.shows(p))
    }

    /// The box `shown` of this panel: a title that moves it, a button that
    /// closes it, and a row for each property. `None` when there is nothing
    /// to show properties of.
    pub fn box_view(&self, shown: &PropBox<'_>) -> Option<Element<'_, Message>> {
        if self.source_handles.is_empty() || self.sections.is_empty() {
            return None;
        }
        let quick = shown.which == Which::Quick;
        self.rendering_quick.set(true);
        let [name_w, value_w] = self.column_widths(shown);
        // The frame and the lines beside the two columns.
        let around = 2.0 * km::line() + 3.0 * km::LINE;
        let width = (around + name_w + value_w).max(self.title_width());
        // A list is at least as wide as its field.
        self.rendering_width
            .set(width - 2.0 * km::line() + km::GRID_INSET_L + km::GRID_INSET_R);
        crate::ui::kit::set_name_column(Some(name_w));
        let mut rows = column![];
        let room = shown.fold.unwrap_or(usize::MAX);
        let mut count = 0;
        let all = self.sections.iter().filter(|section| shown.open(section));
        for row in all.flat_map(|section| self.section_rows(section, &|p| shown.shows(p))) {
            count += 1;
            if count <= room {
                rows = rows.push(row);
            }
        }
        crate::ui::kit::set_name_column(None);
        self.rendering_quick.set(false);
        let content = Element::from(
            scrollable(rows.width(Length::Fill))
                .direction(iced::widget::scrollable::Direction::Vertical(
                    iced::widget::scrollable::Scrollbar::new()
                        .width(km::SCROLLBAR_W)
                        .scroller_width(km::SCROLL_THUMB_W)
                        .margin(0),
                ))
                .style(crate::ui::kit::scroll_style)
                .width(Length::Fill)
                .height(Length::Shrink),
        )
        .map(|message| tag_picker(true, message));
        let content = if quick {
            content
        } else {
            content.map(RolloverMsg::of_row)
        };
        let mut body = column![self.box_title(quick), title_line(), content].spacing(0);
        if count > room {
            body = body.push(
                container(
                    text(crate::tr!("property-box", "more", count = count - room))
                        .size(ui_text::UI)
                        .style(muted_text_style),
                )
                .padding([km::TOOL_GAP, km::GRID_INSET_L]),
            );
        }
        let frame = container(body)
            .style(|theme: &Theme| {
                use crate::ui::style::chrome;
                let a = chrome::opacity(theme);
                container::Style {
                    background: Some(Background::Color(Color {
                        a,
                        ..chrome::panel(theme)
                    })),
                    text_color: Some(chrome::text(theme)),
                    // The dark contour and the shadow of a floating palette.
                    border: Border {
                        color: Color {
                            a,
                            ..chrome::page(theme)
                        },
                        width: km::line(),
                        radius: 0.0.into(),
                    },
                    // Under a see-through box it would darken the drawing.
                    shadow: if a < 1.0 {
                        iced::Shadow::default()
                    } else {
                        iced::Shadow {
                            color: Color {
                                a: 0.35,
                                ..Color::BLACK
                            },
                            offset: iced::Vector::new(0.0, 4.0),
                            blur_radius: 14.0,
                        }
                    },
                    ..Default::default()
                }
            })
            .padding(km::line())
            .width(width);
        let frame: Element<'_, Message> = match &shown.see_through {
            Some(theme) => iced::widget::themer(Some(theme.clone()), frame).into(),
            None => frame.into(),
        };
        let area = iced::widget::mouse_area(frame);
        Some(if quick {
            area.on_enter(Message::Chrome(ChromeMsg::QuickPropertiesUnfold))
                .into()
        } else {
            area.on_enter(Message::Rollover(RolloverMsg::Over(true)))
                .on_exit(Message::Rollover(RolloverMsg::Over(false)))
                .into()
        })
    }

    /// The widths of the two columns that fit the names and the values of the
    /// rows `shown`, and what the lists of those values hold.
    fn column_widths(&self, shown: &PropBox<'_>) -> [f32; 2] {
        let (mut names, mut values) = (0.0_f32, 0.0_f32);
        for section in self.sections.iter().filter(|section| shown.open(section)) {
            let mut idx = 0;
            while idx < section.props.len() {
                let prop = &section.props[idx];
                let group = match section.title == "View" {
                    true => 0,
                    false => coord_group_len(&section.props, idx),
                };
                let of_row = &section.props[idx..idx + group.max(1)];
                idx += group.max(1);
                if !shown.shows(prop) {
                    continue;
                }
                if group >= 2 {
                    let joined: Vec<String> = of_row.iter().map(prop_text_value).collect();
                    names = names.max(wide(coord_base(&prop.label)) + km::CARET + km::TOOL_GAP);
                    values = values.max(wide(&joined.join(", ")) + FIELD_ROOM);
                } else {
                    names = names.max(wide(&prop.label));
                    values = values.max(self.value_width(prop));
                }
            }
        }
        // A pixel to spare: a text that just fits is not cut.
        let names = names.ceil() + 1.0 + 2.0 * km::CELL_PAD_X;
        let values = values.ceil() + 1.0;
        [
            names.min(km::NAME_COL_MOST_W),
            values.clamp(km::VALUE_COL_LEAST_W, km::VALUE_COL_MOST_W),
        ]
    }

    /// The width the value of `prop` needs with what stands beside it, and
    /// for a list the longest of its options.
    fn value_width(&self, prop: &Property) -> f32 {
        let list = |shown: &str, options: f32| wide(shown).max(options) + LIST_ROOM;
        let weights = |shown: &str| {
            let options = lw_options();
            list(shown, widest(options.iter().map(ToString::to_string)))
        };
        let color = |shown: &str| {
            // The longest of the usual colours, so the box keeps its width
            // from one colour to the other.
            let names = ["ByLayer", "ByBlock", "Magenta", "Light Gray"]
                .into_iter()
                .map(|name| t!(name));
            wide(shown).max(widest(names)) + SWATCH_ROOM
        };
        match &prop.value {
            PropValue::BlockNumber { value, .. }
            | PropValue::EditText(value)
            | PropValue::EditNumber(value, _)
            | PropValue::PlainText(value)
            | PropValue::ReadOnly(value)
            | PropValue::ReadOnlyWithTooltip { value, .. }
            | PropValue::AttrText { value, .. }
            | PropValue::PluginParam { value, .. } => wide(value) + FIELD_ROOM,
            PropValue::Hyperlink(value) => wide(value) + LIST_ROOM,
            PropValue::BlockChoice {
                selected, options, ..
            } => list(
                &choice_cell_text(options, *selected),
                widest(options.iter()),
            ),
            PropValue::Choice { selected, options }
            | PropValue::ChoiceWithTooltip {
                selected, options, ..
            } => list(
                &choice_label(prop.field, selected),
                widest(
                    options
                        .iter()
                        .map(|option| choice_label(prop.field, option)),
                ),
            ),
            PropValue::EditChoice { value, options }
            | PropValue::PluginEdit { value, options, .. } => list(value, widest(options.iter())),
            PropValue::LayerChoice(layer) => list(layer, widest(self.layer_combo.options().iter())),
            PropValue::LinetypeChoice(linetype) => {
                let options = self.linetype_items.iter().map(ToString::to_string);
                list(linetype, widest(options))
            }
            PropValue::LwChoice(weight) | PropValue::FieldLwChoice { value: weight, .. } => {
                weights(&LwItem(*weight).to_string())
            }
            PropValue::LwVaries | PropValue::FieldLwVaries { .. } => weights(VARIES_LABEL),
            PropValue::ColorChoice(value) => color(&t!(acad_color_display(*value).1)),
            PropValue::NamedColorChoice { name, .. } => color(name),
            PropValue::ColorVaries => color(VARIES_LABEL),
            PropValue::HatchPatternChoice(name) => {
                wide(&crate::ui::text_util::elide(name, 16)) + LIST_ROOM
            }
            PropValue::Stepper { display, .. } => wide(display) + STEPPER_ROOM,
            _ => 0.0,
        }
    }

    /// The title of a box, in capitals as on a palette.
    fn box_name(&self) -> String {
        crate::ui::text_util::elide(&self.title.to_uppercase(), TITLE_CHARS)
    }

    /// The width the title of a box needs, its ✕ too.
    fn title_width(&self) -> f32 {
        let title =
            crate::ui::style::text_metrics::width(&self.box_name(), ui_text::UI_TITLE, false);
        title.ceil() + 1.0 + 2.0 * TITLE_LEFT + km::TITLE_BUTTON + 2.0 * (km::TOOL_GAP + km::line())
    }

    /// The bar of a box: what is in it, and the ✕.
    fn box_title(&self, quick: bool) -> Element<'_, Message> {
        let (grab, close, tip) = if quick {
            (
                Message::Chrome(ChromeMsg::QuickPropertiesGrab),
                Message::Chrome(ChromeMsg::QuickPropertiesClose),
                crate::tr!("property-box", "close"),
            )
        } else {
            (
                Message::Rollover(RolloverMsg::Grab),
                Message::Rollover(RolloverMsg::Close),
                crate::tr!("property-box", "close-tooltip"),
            )
        };
        let title = container(
            text(self.box_name())
                .size(ui_text::UI_TITLE)
                .line_height(ui_text::large_line())
                .wrapping(iced::widget::text::Wrapping::None)
                .style(|theme: &Theme| iced::widget::text::Style {
                    color: Some(crate::ui::style::chrome::title_text(theme)),
                }),
        )
        .width(Length::Fill)
        .height(Length::Fixed(km::TITLE_H))
        .padding(iced::Padding::ZERO.top(km::TITLE_TEXT_TOP).left(TITLE_LEFT));
        // The title moves the box.
        let title = iced::widget::mouse_area(title)
            .on_press(grab)
            .interaction(iced::mouse::Interaction::Grab);
        let cross = crate::ui::icons::tinted(
            crate::ui::icons::CLOSE,
            km::TITLE_ICON,
            crate::ui::style::chrome::title_text,
        );
        let cross = iced::widget::tooltip(
            crate::ui::dock::title_button(cross, close),
            pl::tip_box(tip),
            iced::widget::tooltip::Position::Top,
        );
        container(row![title, cross].align_y(iced::Center))
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(crate::ui::kit::form::chrome_band(
                    theme, true,
                ))),
                ..Default::default()
            })
            .padding(iced::Padding::ZERO.right(km::TOOL_GAP))
            .width(Length::Fill)
            .into()
    }
}

/// The dark line under the title of a box.
fn title_line<'a>() -> Element<'a, Message> {
    container(Space::new().width(Length::Fill).height(km::line()))
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(crate::ui::style::chrome::page(theme))),
            ..Default::default()
        })
        .into()
}

impl<'a> PropBox<'a> {
    /// The box of the objects of `kinds` (or parts of one), by the lists of
    /// `cui`.
    pub fn of(which: Which, cui: &'a crate::ui::cui::CuiFile, kinds: &[(String, bool)]) -> Self {
        use crate::ui::cui::object_props::{parts_of, OTHER};
        // One left out of the list of Quick Properties shows there, when
        // all kinds do, what any other object does.
        let list = |kind: &str| {
            cui.object_props_for(kind)
                .filter(|props| props.list(which).is_some())
                .or_else(|| cui.object_props(OTHER).filter(|_| !is_part(kind)))
        };
        Self {
            which,
            lists: kinds
                .iter()
                .filter_map(|(kind, closed)| Some((list(kind)?, *closed)))
                .collect(),
            parts: kinds
                .iter()
                .flat_map(|(kind, _)| parts_of(kind))
                .filter_map(|part| cui.object_props(part))
                .collect(),
            general_only: false,
            block_parameters: true,
            fold: None,
            see_through: None,
        }
    }
}
