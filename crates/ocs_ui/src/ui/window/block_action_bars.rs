use crate::{
    ui::message::Message,
    scene::block_action_bars::{EntryKind, Group},
};
use document::Handle;
use iced::{
    Color, Element, Fill, Point, Rectangle, Vector,
    widget::{Space, button, canvas, column, container, row, text, tooltip},
};
use crate::ui::messages::BlockActionBarMsg;
use crate::ui::style::panel_look::readable;

#[derive(Default)]
struct DragState {
    start: Option<Point>,
    initial: Vector,
    last: Option<Point>,
}
struct DragHandle {
    parameter: Handle,
    offset: Vector,
    enabled: bool,
}
impl canvas::Program<Message> for DragHandle {
    type State = DragState;
    fn update(
        &self,
        state: &mut DragState,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        if !self.enabled {
            state.start = None;
            return None;
        }
        use iced::mouse::{Button, Event};
        match event {
            iced::Event::Mouse(Event::CursorMoved { position }) => {
                state.last = Some(*position);
                state.start.map(|start| {
                    canvas::Action::publish(Message::BlockActionBar(BlockActionBarMsg::Move(
                        self.parameter,
                        state.initial + (*position - start),
                    )))
                    .and_capture()
                })
            }
            iced::Event::Mouse(Event::ButtonPressed(Button::Left)) => {
                let point = state
                    .last
                    .or_else(|| cursor.position())
                    .filter(|point| bounds.contains(*point))?;
                state.start = Some(point);
                state.initial = self.offset;
                Some(canvas::Action::capture())
            }
            iced::Event::Mouse(Event::ButtonReleased(Button::Left))
                if state.start.take().is_some() =>
            {
                Some(canvas::Action::capture())
            }
            _ => None,
        }
    }
    fn mouse_interaction(
        &self,
        state: &DragState,
        bounds: Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> iced::mouse::Interaction {
        if state.start.is_some() {
            iced::mouse::Interaction::Grabbing
        } else if self.enabled && cursor.is_over(bounds) {
            iced::mouse::Interaction::Grab
        } else {
            Default::default()
        }
    }
    fn draw(
        &self,
        _state: &DragState,
        renderer: &iced::Renderer,
        theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let (_, dots, _) = bar_colors(theme);
        for x in [3.0, 8.0] {
            for y in [4.0, 9.0, 14.0] {
                frame.fill(&canvas::Path::circle(Point::new(x, y), 1.0), dots);
            }
        }
        vec![frame.into_geometry()]
    }
}

pub fn view(
    group: Group,
    selected: Option<Handle>,
    offset: Vector,
    width: f32,
    enabled: bool,
    action_color: Color,
) -> Element<'static, Message> {
    let mut close = button(text("×").size(12)).padding([0, 5]);
    if enabled {
        close = close.on_press(Message::BlockActionBar(BlockActionBarMsg::Hide(group.parameter)));
    }
    let header = row![
        canvas(DragHandle {
            parameter: group.parameter,
            offset,
            enabled
        })
        .width(12)
        .height(18),
        text(group.label).size(12).width(Fill),
        close
    ]
    .spacing(5)
    .align_y(iced::Center);
    let mut controls = row![].spacing(4).width(Fill);
    let mut selected_entry = None;
    for entry in group.entries {
        let label = match entry.kind {
            EntryKind::Action(kind) | EntryKind::Orphan(kind) => {
                crate::t!(kind.name()).into_owned()
            }
            EntryKind::Lookup => crate::t!("Lookup").into_owned(),
            EntryKind::PropertiesTable => crate::t!("Table").into_owned(),
        };
        let is_selected = selected == Some(entry.handle);
        let mut control =
            button(text(label).size(12))
                .padding([3, 6])
                .style(move |theme, status| {
                    let mut style = if is_selected {
                        button::primary(theme, status)
                    } else {
                        button::secondary(theme, status)
                    };
                    if !is_selected {
                        let (background, text) = entry_colors(theme, action_color);
                        style.background = Some(background.into());
                        style.text_color = text;
                    }
                    style
                });
        if enabled {
            control = control.on_press(Message::BlockActionBar(BlockActionBarMsg::Select(entry.handle)));
        }
        controls = controls.push(tooltip(
            control,
            container(text(entry.label.clone()).size(12))
                .padding(5)
                .style(container::bordered_box),
            tooltip::Position::Top,
        ));
        if is_selected {
            selected_entry = Some(entry);
        }
    }
    let mut content = column![header, controls.wrap()].spacing(4);
    if let Some(entry) = selected_entry {
        let label = match entry.kind {
            EntryKind::Action(_) => "Edit selection / frame",
            EntryKind::Orphan(_) => "Associate parameter",
            _ => "Edit table",
        };
        let mut edit = button(text(crate::t!(label)).size(12)).padding([3, 6]);
        if enabled {
            edit = edit.on_press(Message::BlockActionBar(BlockActionBarMsg::Edit(entry.handle)));
        }
        content = content.push(row![Space::new().width(Fill), edit]);
    }
    iced::widget::opaque(
        container(content)
            .padding(5)
            .width(width)
            .style(|theme| {
                let (background, text, border) = bar_colors(theme);
                container::Style {
                    background: Some(background.into()),
                    text_color: Some(text),
                    border: iced::Border {
                        color: border,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                }
            }),
    )
}

/// The bar's background, text and border colours, from the UI theme.
fn bar_colors(theme: &iced::Theme) -> (Color, Color, Color) {
    let palette = theme.palette();
    let background = palette.background.weak.color;
    (
        background,
        readable(palette.background.weak.text, background, 7.0),
        palette.background.strong.color,
    )
}

/// An unselected entry's background and text colours. The entry keeps the
/// drawing's action colour while it reads on the theme's background (the
/// default, colour 7, is white for a dark canvas); otherwise it is moved
/// toward the theme's contrast colour.
fn entry_colors(theme: &iced::Theme, action: Color) -> (Color, Color) {
    let background = theme.palette().background.base.color;
    (background, readable(action, background, 4.5))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::style::panel_look::contrast;

    /// Action colours a drawing may set: the default (white on a dark
    /// canvas, black on a light one) and a few colour indices.
    const ACTIONS: [Color; 5] = [
        Color::WHITE,
        Color::BLACK,
        Color::from_rgb(1.0, 1.0, 0.0),
        Color::from_rgb(0.0, 1.0, 1.0),
        Color::from_rgb(0.0, 0.0, 1.0),
    ];

    #[test]
    fn action_bar_text_reads_on_its_background_in_every_theme() {
        use crate::ui::style::{fusion_theme, studio_theme};
        for theme in [
            iced::Theme::Dark,
            iced::Theme::Light,
            studio_theme::studio_dark(),
            fusion_theme::fusion_black(),
            fusion_theme::fusion_white(),
        ] {
            let (bar, text, _) = bar_colors(&theme);
            assert!(contrast(text, bar) >= 4.5, "{theme}: bar label");
            for action in ACTIONS {
                let (background, text) = entry_colors(&theme, action);
                assert!(
                    contrast(text, background) >= 4.5,
                    "{theme}: entry text {action:?} on {background:?}"
                );
            }
        }
    }

    #[test]
    fn the_bar_follows_a_dark_theme() {
        use crate::ui::style::{fusion_theme, studio_theme};
        for theme in [
            iced::Theme::Dark,
            studio_theme::studio_dark(),
            fusion_theme::fusion_black(),
        ] {
            let (bar, _, _) = bar_colors(&theme);
            assert!(iced::theme::palette::is_dark(bar), "{theme}");
            let (background, _) = entry_colors(&theme, Color::WHITE);
            assert!(iced::theme::palette::is_dark(background), "{theme}");
        }
    }

    #[test]
    fn a_readable_action_colour_is_kept() {
        let (_, text) = entry_colors(&iced::Theme::Dark, Color::WHITE);
        assert_eq!(text, Color::WHITE);
        let (_, text) = entry_colors(&iced::Theme::Light, Color::BLACK);
        assert_eq!(text, Color::BLACK);
    }
}
