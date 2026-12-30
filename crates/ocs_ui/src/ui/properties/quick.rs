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
use crate::ui::style::{kit_metrics as km, panel_icons as art, panel_look as pl};
use iced::widget::{column, row};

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
    /// How solid the box is, 1 for no drawing through it.
    pub opacity: f32,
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
        self.rendering_width.set(QUICK_W);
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
        let mut body = column![self.box_title(quick), content].spacing(0);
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
        let opacity = shown.opacity;
        let frame = container(body)
            .style(move |theme: &Theme| {
                let surface = crate::ui::style::chrome::surface(theme);
                container::Style {
                    background: Some(Background::Color(Color {
                        a: surface.a * opacity,
                        ..surface
                    })),
                    text_color: Some(crate::ui::style::chrome::text(theme)),
                    border: Border {
                        color: crate::ui::style::chrome::edge(theme),
                        width: km::line(),
                        radius: 0.0.into(),
                    },
                    ..Default::default()
                }
            })
            .padding(km::line())
            .width(QUICK_W);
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
            text(crate::ui::text_util::elide(&self.title, 34))
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line())
                .style(muted_text_style),
        )
        .width(Length::Fill)
        .padding([km::TOOL_GAP, km::GRID_INSET_L]);
        // The title moves the box.
        let title = iced::widget::mouse_area(title)
            .on_press(grab)
            .interaction(iced::mouse::Interaction::Grab);
        let cross = iced::widget::tooltip(
            button(pl::ui_icon(art::CLOSE, km::CARET, pl::MUTED()))
                .on_press(close)
                .style(crate::ui::kit::cell_button_style)
                .padding(km::TOOL_GAP),
            pl::tip_box(tip),
            iced::widget::tooltip::Position::Top,
        );
        container(row![title, cross].align_y(iced::Center))
            .style(crate::ui::kit::combo_container_style)
            .width(Length::Fill)
            .into()
    }
}

impl<'a> PropBox<'a> {
    /// The box of the objects of `kinds` (or parts of one), by the lists of
    /// `cui`.
    pub fn of(which: Which, cui: &'a crate::ui::cui::CuiFile, kinds: &[(String, bool)]) -> Self {
        use crate::ui::cui::object_props::{OTHER, PARTS};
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
            parts: PARTS
                .iter()
                .filter_map(|(kind, _)| cui.object_props(kind))
                .collect(),
            general_only: false,
            block_parameters: true,
            fold: None,
            opacity: 1.0,
        }
    }
}
