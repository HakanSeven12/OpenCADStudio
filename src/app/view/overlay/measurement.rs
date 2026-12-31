//! Grip tips and measurement labels, which let every click through.

use super::*;

/// Native parameter help stays within the viewport and passes input through.
pub(in crate::app) fn grip_tip_overlay<'a>(
    anchor: iced::Point,
    bottom_inset: f32,
    value: String,
) -> Element<'a, Message> {
    let panel = container(
        text(value)
            .size(12)
            .shaping(iced::advanced::text::Shaping::Advanced),
    )
    .padding(6)
    .width(Length::Fit.max(420.0))
    .style(container::bordered_box);
    Element::new(ClampedPin {
        side: Side::default(),
        content: panel.into(),
        anchor,
        bottom_inset: bottom_inset.max(0.0),
        gap: 12.0,
        offset: Vector::ZERO,
        passive: true,
        placed: None,
        seen: None,
        flyout_back: None,
    })
}

/// Measured, wrapping text in the existing clamped panel layout. Input goes
/// straight through, including clicks directly on the result text.
pub(in crate::app) fn measurement_overlay<'a>(
    anchor: iced::Point,
    bottom_inset: f32,
    value: String,
) -> Element<'a, Message> {
    // Inquiry commands return a compact, comma-separated summary for the
    // command line. Show its fields on separate lines in the transient HUD,
    // without altering the command-line history or the measured precision.
    let display_value = if value.contains("\n") {
        value.replace(",  ", "\n").replace(", ", "\n")
    } else {
        value
    };
    let panel = container(text(display_value).size(12))
        .padding([6, 8])
        .width(Length::Fit.max(300.0))
        .style(measurement_panel);
    Element::new(ClampedPin {
        side: Side::default(),
        content: panel.into(),
        anchor,
        bottom_inset: bottom_inset.max(0.0),
        gap: 18.0,
        offset: Vector::ZERO,
        passive: true,
        placed: None,
        seen: None,
        flyout_back: None,
    })
}

/// The values of a live measurement, each beside its line or in its corner,
/// and a square in each right angle. Input goes straight through, as for
/// [`measurement_overlay`].
pub(in crate::app) fn measurement_labels_overlay<'a>(
    labels: Vec<ScreenLabel>,
    angles: Vec<ScreenAngle>,
    area: Rectangle,
) -> Element<'a, Message> {
    let squares = angles.iter().filter_map(right_angle_mark).collect();
    let angles: Vec<_> = angles
        .into_iter()
        .filter(|angle| angle.text.is_some())
        .collect();
    let panels = labels
        .iter()
        .map(|label| &label.text)
        .chain(angles.iter().filter_map(|angle| angle.text.as_ref()))
        .map(|value| {
            container(text(value.clone()).size(12))
                .padding([2, 5])
                .style(measurement_panel)
                .into()
        })
        .collect();
    let values = Element::new(MeasurementLabels {
        labels,
        angles,
        panels,
        area,
    });
    stack![
        iced::widget::canvas(RightAngles(squares))
            .width(Fill)
            .height(Fill),
        values
    ]
    .into()
}

/// A red dot at the centre of each counted region, with its name beside it.
pub(in crate::app) fn area_marks_overlay<'a>(marks: Vec<(iced::Point, String)>) -> Element<'a, Message> {
    iced::widget::canvas(AreaMarks(marks)).width(Fill).height(Fill).into()
}

struct AreaMarks(Vec<(iced::Point, String)>);

impl iced::widget::canvas::Program<Message> for AreaMarks {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, Path, Text};
        let mut frame = Frame::new(renderer, bounds.size());
        let [r, g, b, a] = crate::scene::WireModel::REMOVE;
        for (at, name) in &self.0 {
            frame.fill(&Path::circle(*at, 3.0), Color::from_rgba(r, g, b, a));
            let palette = theme.palette();
            let size = iced::Size::new(name.len() as f32 * 7.5 + 6.0, 17.0);
            let corner = *at + Vector::new(6.0, -8.5);
            frame.fill_rectangle(corner, size, palette.background.weak.color);
            frame.fill_text(Text {
                content: name.clone(),
                position: corner + Vector::new(3.0, 1.0),
                color: palette.background.weak.text,
                size: 12.0.into(),
                ..Text::default()
            });
        }
        vec![frame.into_geometry()]
    }
}

/// The squares that mark right angles, each as [`right_angle_mark`] gives it.
struct RightAngles(Vec<[iced::Point; 3]>);

impl iced::widget::canvas::Program<Message> for RightAngles {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, Path, Stroke};
        let mut frame = Frame::new(renderer, bounds.size());
        // As the lines that Quick measures along.
        let [r, g, b, a] = crate::scene::WireModel::CYAN;
        let stroke = Stroke::default()
            .with_color(Color::from_rgba(r, g, b, a))
            .with_width(1.5);
        for &[from, inner, to] in &self.0 {
            let square = Path::new(|path| {
                path.move_to(from);
                path.line_to(inner);
                path.line_to(to);
            });
            frame.stroke(&square, stroke);
        }
        vec![frame.into_geometry()]
    }
}

/// The look of a measured value over the drawing.
fn measurement_panel(theme: &Theme) -> container::Style {
    let palette = theme.palette();
    container::Style {
        background: Some(Background::Color(palette.background.weak.color)),
        text_color: Some(palette.background.weak.text),
        border: Border {
            color: palette.background.neutral.color,
            width: 1.0,
            radius: 3.0.into(),
        },
        ..Default::default()
    }
}

struct MeasurementLabels<'a> {
    labels: Vec<ScreenLabel>,
    /// The angles that show a value.
    angles: Vec<ScreenAngle>,
    /// One for each label, then for each angle; a panel with no free place is laid out with no size.
    panels: Vec<Element<'a, Message>>,
    area: Rectangle,
}

// `update` and `mouse_interaction` keep their defaults, which ignore input.
impl Widget<Message, Theme, iced::Renderer> for MeasurementLabels<'_> {
    fn diff(&mut self, tree: &mut widget::Tree) {
        tree.diff_children(&mut self.panels);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let fit = layout::Limits::new(Size::ZERO, self.area.size());
        let nodes: Vec<layout::Node> = self
            .panels
            .iter_mut()
            .zip(&mut tree.children)
            .map(|(panel, tree)| panel.as_widget_mut().layout(tree, renderer, &fit))
            .collect();
        let sizes: Vec<Size> = nodes.iter().map(layout::Node::size).collect();
        let (beside, between) = sizes.split_at(self.labels.len());
        let mut spots = place_labels(&self.labels, beside, self.area);
        spots.extend(place_angles(&self.angles, between, self.area, &spots));
        let nodes = nodes
            .into_iter()
            .zip(spots)
            .map(|(node, spot)| match spot {
                Some(spot) => node.move_to(spot.position()),
                None => layout::Node::new(Size::ZERO),
            })
            .collect();
        layout::Node::with_children(
            limits.resolve(Length::Fill, Length::Fill, Size::ZERO),
            nodes,
        )
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        for ((panel, tree), layout) in self
            .panels
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            if layout.bounds().width > 0.0 {
                panel
                    .as_widget_mut()
                    .operate(tree, layout, renderer, operation);
            }
        }
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        for ((panel, tree), layout) in self
            .panels
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
        {
            if layout.bounds().width > 0.0 {
                panel
                    .as_widget()
                    .draw(tree, renderer, theme, style, layout, cursor, viewport);
            }
        }
    }
}

#[cfg(test)]
mod measurement_tests {
    use crate::ui::messages::ViewportMsg;
    use super::*;
    #[test]
    fn measurement_overlay_passes_all_clicks_on_text() {
        for make_overlay in [
            measurement_overlay as fn(iced::Point, f32, String) -> Element<'static, Message>,
            grip_tip_overlay,
        ] {
            let underlay = mouse_area(Space::new().width(Fill).height(Fill))
                .on_press(Message::Viewport(ViewportMsg::LeftPress))
                .on_right_press(Message::Viewport(ViewportMsg::RightPress))
                .on_middle_press(Message::Viewport(ViewportMsg::MiddlePress));
            let mut ui = iced_test::simulator(stack![
                underlay,
                make_overlay(
                    iced::Point::new(400.0, 300.0),
                    60.0,
                    "measurement-result".into()
                )
            ]);
            let center = ui
                .find("measurement-result")
                .unwrap()
                .visible_bounds()
                .unwrap()
                .center();
            ui.point_at(center);
            for button in [
                iced::mouse::Button::Left,
                iced::mouse::Button::Right,
                iced::mouse::Button::Middle,
            ] {
                ui.simulate([Event::Mouse(iced::mouse::Event::ButtonPressed(button))]);
                ui.simulate([Event::Mouse(iced::mouse::Event::ButtonReleased(button))]);
            }
            let messages: Vec<_> = ui.into_messages().collect();
            assert!(messages
                .iter()
                .any(|m| matches!(m, Message::Viewport(ViewportMsg::LeftPress))));
            assert!(messages
                .iter()
                .any(|m| matches!(m, Message::Viewport(ViewportMsg::RightPress))));
            assert!(messages
                .iter()
                .any(|m| matches!(m, Message::Viewport(ViewportMsg::MiddlePress))));
        }
    }
    #[test]
    fn measurement_overlay_stays_inside_canvas_above_command_line() {
        for make_overlay in [
            measurement_overlay as fn(iced::Point, f32, String) -> Element<'static, Message>,
            grip_tip_overlay,
        ] {
            for anchor in [iced::Point::new(5.0, 5.0), iced::Point::new(790.0, 595.0)] {
                let mut ui = iced_test::simulator::Simulator::with_size(
                    Default::default(),
                    iced::Size::new(800.0, 600.0),
                    make_overlay(anchor, 90.0, "measurement-result".into()),
                );
                let bounds = ui
                    .find("measurement-result")
                    .unwrap()
                    .visible_bounds()
                    .unwrap();
                assert!(bounds.x >= 4.0 && bounds.y >= 4.0);
                assert!(bounds.x + bounds.width <= 796.0 && bounds.y + bounds.height <= 506.0);
            }
        }
    }

    fn label(text: &str, a: (f32, f32), b: (f32, f32)) -> ScreenLabel {
        ScreenLabel {
            text: text.into(),
            line: [a.into(), b.into()],
            away_from: None,
        }
    }

    #[test]
    fn measurement_labels_pass_all_clicks_on_text() {
        let area = Rectangle::new(iced::Point::ORIGIN, Size::new(800.0, 600.0));
        let underlay = mouse_area(Space::new().width(Fill).height(Fill))
            .on_press(Message::Viewport(ViewportMsg::LeftPress))
            .on_right_press(Message::Viewport(ViewportMsg::RightPress));
        let labels = vec![label("12.5000", (100.0, 300.0), (500.0, 300.0))];
        let mut ui = iced_test::simulator(stack![
            underlay,
            measurement_labels_overlay(labels, vec![], area)
        ]);
        let center = ui
            .find("12.5000")
            .expect("the label is drawn")
            .visible_bounds()
            .unwrap()
            .center();
        ui.point_at(center);
        for button in [iced::mouse::Button::Left, iced::mouse::Button::Right] {
            ui.simulate([Event::Mouse(iced::mouse::Event::ButtonPressed(button))]);
            ui.simulate([Event::Mouse(iced::mouse::Event::ButtonReleased(button))]);
        }
        let messages: Vec<_> = ui.into_messages().collect();
        assert!(messages
            .iter()
            .any(|m| matches!(m, Message::Viewport(ViewportMsg::LeftPress))));
        assert!(messages
            .iter()
            .any(|m| matches!(m, Message::Viewport(ViewportMsg::RightPress))));
    }

    #[test]
    fn measurement_labels_sit_beside_their_lines_inside_the_area() {
        // The right half of a split view, above the command line.
        let area = Rectangle::new(iced::Point::new(400.0, 0.0), Size::new(400.0, 510.0));
        let labels = vec![
            label("middle", (450.0, 300.0), (750.0, 300.0)),
            label("top", (450.0, 1.0), (750.0, 1.0)),
            label("bottom", (450.0, 509.0), (750.0, 509.0)),
            label("left", (401.0, 100.0), (401.0, 200.0)),
            label("right", (799.0, 100.0), (799.0, 200.0)),
            // No free place: its line is outside the area.
            label("hidden", (100.0, 300.0), (200.0, 300.0)),
        ];
        let mut ui = iced_test::simulator::Simulator::with_size(
            Default::default(),
            Size::new(800.0, 600.0),
            measurement_labels_overlay(labels, vec![], area),
        );
        for text in ["middle", "top", "bottom", "left", "right"] {
            let bounds = ui.find(text).expect(text).visible_bounds().expect(text);
            assert!(bounds.is_within(&area), "{text}: {bounds:?}");
        }
        let middle = ui.find("middle").unwrap().visible_bounds().unwrap();
        assert!((middle.center().x - 600.0).abs() < 1.0, "{middle:?}");
        assert!(
            middle.y + middle.height < 300.0 && middle.y > 260.0,
            "{middle:?}"
        );
        assert!(ui.find("hidden").is_err());
    }

    #[test]
    fn a_measured_angle_shows_its_value_or_a_square() {
        let area = Rectangle::new(iced::Point::ORIGIN, Size::new(800.0, 600.0));
        let angle = |text: Option<&str>, x: f32, end: (f32, f32)| ScreenAngle {
            text: text.map(Into::into),
            corner: (x, 300.0).into(),
            ends: [(x + 200.0, 300.0).into(), end.into()],
        };
        let angles = vec![
            angle(None, 100.0, (100.0, 100.0)),
            angle(Some("45°"), 400.0, (600.0, 100.0)),
        ];
        let labels = vec![label("8.0000", (100.0, 500.0), (300.0, 500.0))];
        let mut ui = iced_test::simulator::Simulator::with_size(
            Default::default(),
            Size::new(800.0, 600.0),
            measurement_labels_overlay(labels, angles, area),
        );
        let at = |ui: &mut iced_test::Simulator<'_, Message>, text: &str| {
            ui.find(text).expect(text).visible_bounds().expect(text)
        };
        let value = at(&mut ui, "45°");
        assert!(value.x > 400.0 && value.x < 520.0, "{value:?}");
        assert!(value.y + value.height < 300.0, "{value:?}");
        assert!((at(&mut ui, "8.0000").center().x - 200.0).abs() < 1.0);
    }

    /// The value list is a panel with its own width, not a readout that
    /// stretches to fit: it lands wholly inside the canvas, on the side of the
    /// grip that has room for it.
    #[test]
    fn the_value_list_panel_sits_beside_the_grip_and_away_from_the_edges() {
        for (anchor, expected_x) in [
            (iced::Point::new(60.0, 300.0), 60.0 + 12.0),
            (iced::Point::new(780.0, 300.0), 780.0 - 12.0 - 240.0),
        ] {
            let mut ui = iced_test::simulator::Simulator::with_size(
                Default::default(),
                iced::Size::new(800.0, 600.0),
                position_canvas_overlay_near_cursor(
                    anchor,
                    90.0,
                    container(Space::new().width(240).height(120))
                        .id(iced::widget::Id::new("value-list"))
                        .into(),
                ),
            );
            let bounds = ui
                .find(iced::widget::Id::new("value-list"))
                .expect("the value list is drawn")
                .visible_bounds()
                .expect("the value list is visible");
            assert_eq!(
                bounds.x, expected_x,
                "the list takes the side of the grip with room for it ({anchor:?})"
            );
            assert_eq!(
                bounds.width, 240.0,
                "the list keeps its own width rather than stretching"
            );
            assert!(
                bounds.y >= 4.0 && bounds.y + bounds.height <= 506.0,
                "the list stays between the top edge and the command line: {bounds:?}"
            );
        }
    }
}
