//! The hatch pattern preview, its swatch and the pattern picker.

use super::*;
use iced::widget::column;

#[derive(Clone)]
struct HatchPatternPreview {
    pattern: crate::scene::model::hatch_model::HatchPattern,
    pub(super) padding: f32,
    /// Turns the sample, in radians.
    angle: f32,
}

impl canvas::Program<Message> for HatchPatternPreview {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        use crate::scene::model::hatch_model::{HatchModel, HatchPattern};

        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let pad = self.padding;
        let sample = canvas::Path::rectangle(
            Point::new(pad, pad),
            Size::new(
                (bounds.width - pad * 2.0).max(0.0),
                (bounds.height - pad * 2.0).max(0.0),
            ),
        );
        frame.fill(&sample, crate::ui::style::chrome::surface(theme));

        match &self.pattern {
            HatchPattern::Solid => {
                frame.fill(
                    &sample,
                    crate::ui::style::chrome::text(theme).scale_alpha(0.72),
                );
            }
            HatchPattern::Gradient { .. } => {
                frame.fill(&sample, crate::ui::style::chrome::lit(theme));
            }
            HatchPattern::Pattern(_) => {
                let model = HatchModel {
                    entity: None,
                    effective_layer: None,
                    pattern_origin: None,
                    render_instance: None,
                    world_origin: [0.0, 0.0],
                    boundary: Arc::new(vec![
                        [pad, pad],
                        [bounds.width - pad, pad],
                        [bounds.width - pad, bounds.height - pad],
                        [pad, bounds.height - pad],
                    ]),
                    boundary_wcs: None,
                    fill_plane: None,
                    fill_plane_boundary: None,
                    boundary_exterior: None,
                    boundary_sources: None,
                    boundary_paths: None,
                    style: document::entities::HatchStyleType::Normal,
                    pattern: self.pattern.clone(),
                    name: String::new(),
                    color: [1.0; 4],
                    aci: 0,
                    line_weight_px: 1.0,
                    angle_offset: self.angle,
                    scale: hatch_preview_scale(&self.pattern),
                    draw_depth: 0.0,
                };
                let stroke = canvas::Stroke::default()
                    .with_color(crate::ui::style::chrome::text(theme))
                    .with_width(1.0);
                for segment in model.pattern_segments() {
                    frame.stroke(
                        &canvas::Path::line(
                            Point::new(segment[0][0] as f32, bounds.height - segment[0][1] as f32),
                            Point::new(segment[1][0] as f32, bounds.height - segment[1][1] as f32),
                        ),
                        stroke,
                    );
                }
            }
        }

        frame.stroke(
            &sample,
            canvas::Stroke::default()
                .with_color(crate::ui::style::chrome::border(theme))
                .with_width(1.0),
        );
        vec![frame.into_geometry()]
    }
}

pub(super) fn hatch_preview_scale(pattern: &crate::scene::model::hatch_model::HatchPattern) -> f32 {
    use crate::scene::model::hatch_model::HatchPattern;

    let HatchPattern::Pattern(families) = pattern else {
        return 1.0;
    };
    let spacing = families
        .iter()
        .filter_map(|family| {
            let spacing = family.dy.abs();
            (spacing > 1.0e-4).then_some(spacing)
        })
        .fold(f32::INFINITY, f32::min);
    if spacing.is_finite() {
        (8.0 / spacing).clamp(0.01, 100.0)
    } else {
        1.0
    }
}

pub fn hatch_pattern_preview(
    pattern: crate::scene::model::hatch_model::HatchPattern,
    height: f32,
) -> Element<'static, Message> {
    canvas(HatchPatternPreview {
        pattern,
        padding: 4.0,
        angle: 0.0,
    })
    .width(Length::Fill)
    .height(height)
    .into()
}

/// A sample that fills its place to the edge, turned by `angle_deg`.
pub fn hatch_pattern_swatch(
    pattern: crate::scene::model::hatch_model::HatchPattern,
    angle_deg: f32,
    height: f32,
) -> Element<'static, Message> {
    canvas(HatchPatternPreview {
        pattern,
        padding: 0.5,
        angle: angle_deg.to_radians(),
    })
    .width(Length::Fill)
    .height(height)
    .into()
}

pub fn compact_hatch_pattern_preview(
    pattern: crate::scene::model::hatch_model::HatchPattern,
) -> Element<'static, Message> {
    canvas(HatchPatternPreview {
        pattern,
        padding: 0.5,
        angle: 0.0,
    })
    .width(Length::Fill)
    .height(ROW_H)
    .into()
}

pub(super) fn hatch_pattern_matches(
    entry: &crate::scene::model::hatch_patterns::PatternEntry,
    search: &str,
) -> bool {
    let query = search.trim();
    query.is_empty()
        || entry.name.to_lowercase().contains(&query.to_lowercase())
        || entry
            .description
            .to_lowercase()
            .contains(&query.to_lowercase())
}

pub fn filtered_hatch_patterns(
    search: &str,
) -> Vec<&'static crate::scene::model::hatch_patterns::PatternEntry> {
    crate::scene::model::hatch_patterns::catalog()
        .iter()
        .filter(|entry| hatch_pattern_matches(entry, search))
        .collect()
}

/// Messages of a hatch pattern picker; the Properties panel and the Graphic
/// Attributes palette each route them to their own state.
pub struct PatternPickerMessages {
    pub search_id: &'static str,
    pub on_search: fn(String) -> Message,
    pub on_confirm: Message,
    pub on_focus: fn(usize) -> Message,
    pub on_changed: fn(String) -> Message,
}

pub fn hatch_pattern_picker_content<'a>(
    search_value: &str,
    focus: usize,
    current: &str,
    messages: PatternPickerMessages,
) -> Element<'a, Message> {
    let PatternPickerMessages {
        search_id,
        on_search,
        on_confirm,
        on_focus,
        on_changed,
    } = messages;
    let search = text_input(t!("Search patterns…").as_ref(), search_value)
        .id(iced::widget::Id::new(search_id))
        .on_input(on_search)
        .on_submit(on_confirm)
        .size(ui_text::UI)
        .line_height(crate::ui::style::text::line())
        .padding([5, 7])
        .width(Length::Fill);

    let mut grid = column![].spacing(6);
    let visible = filtered_hatch_patterns(search_value);
    for (row_index, pair) in visible.chunks(2).enumerate() {
        let mut cards = row![].spacing(6);
        for (column_index, entry) in pair.iter().enumerate() {
            let index = row_index * 2 + column_index;
            let selected = current.eq_ignore_ascii_case(&entry.name);
            let focused = focus == index;
            let name = entry.name.clone();
            let preview = hatch_pattern_preview(entry.gpu.clone(), PATTERN_PREVIEW_H);
            let card = button(
                column![
                    preview,
                    container(
                        text(crate::ui::text_util::elide(&entry.name, 20))
                            .size(ui_text::UI)
                            .line_height(crate::ui::style::text::line())
                    )
                    .width(Length::Fill)
                    .align_x(iced::Center),
                ]
                .spacing(3),
            )
            .on_press(on_changed(name))
            .style(move |theme: &Theme, status| {
                let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
                let pair = if selected {
                    iced::theme::palette::Pair::new(
                        crate::ui::style::chrome::lit(theme),
                        crate::ui::style::chrome::strong(theme),
                    )
                } else if hovered || focused {
                    iced::theme::palette::Pair::new(
                        crate::ui::style::chrome::hover(theme),
                        crate::ui::style::chrome::strong(theme),
                    )
                } else {
                    iced::theme::palette::Pair::new(
                        crate::ui::style::chrome::surface_raised(theme),
                        crate::ui::style::chrome::text(theme),
                    )
                };
                button::Style {
                    background: Some(Background::Color(pair.color)),
                    text_color: pair.text,
                    border: Border {
                        color: if selected || focused {
                            crate::ui::style::chrome::accent(theme)
                        } else {
                            crate::ui::style::chrome::border(theme)
                        },
                        width: if selected || focused { 2.0 } else { 1.0 },
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .padding(5)
            .width(PATTERN_CARD_W);
            cards = cards.push(mouse_area(card).on_enter(on_focus(index)));
        }
        grid = grid.push(cards);
    }

    let results: Element<'_, Message> = if visible.is_empty() {
        container(
            text(t!("No matching patterns"))
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line())
                .style(hint_text_style),
        )
        .padding(12)
        .width(Length::Fill)
        .center_x(Length::Fill)
        .into()
    } else {
        scrollable(grid)
            .height(Length::Fill)
            .width(Length::Fill)
            .into()
    };
    // Opaque: over the scroll bar and the gaps between cards the picker has
    // no cursor of its own, and the drawing under it would take the pointer.
    iced::widget::opaque(
        container(column![search, results].spacing(7))
            .style(container::bordered_box)
            .padding(8)
            .width(PATTERN_PICKER_W)
            .height(Length::Fixed(PATTERN_PICKER_H)),
    )
}
