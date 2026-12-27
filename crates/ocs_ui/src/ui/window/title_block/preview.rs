//! The picture of a title block while it is designed. A click selects a cell,
//! and a drag onto another cell changes the places of the two.

use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke, Text};
use iced::widget::image::Handle as Picture;
use iced::{mouse, Element, Fill, Pixels, Point, Rectangle, Renderer, Size, Theme};
use ocs_model::title_block::block::fit;
use ocs_model::title_block::change::Values;
use ocs_model::title_block::layout::{bare_cells, layout, Label, Layout, Rect};
use ocs_model::title_block::{Align, Design, Source};

use super::wizard::TitleBlockMsg;
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::panel_look as pl;

/// How far the pointer moves before a press is a drag, in pixels.
const DRAG: f32 = 5.0;

pub struct Preview<'a> {
    pub design: &'a Design,
    pub picture: Option<&'a Picture>,
    pub has_logo: bool,
    /// The cell to mark; none when the cells cannot be changed here.
    pub selected: Option<u32>,
    /// The cell with a problem.
    pub problem: Option<u32>,
    /// Only the cells, larger.
    pub near: bool,
    /// What the sheet shows, when the form is filled in.
    pub values: Option<Values>,
}

/// Where the sheet is in the picture.
#[derive(Clone, Copy, Debug)]
struct View {
    scale: f64,
    /// Of the lower left corner of the paper.
    origin: (f64, f64),
}

impl View {
    /// Shows `part` in the middle of `size`.
    fn of(part: Rect, size: Size) -> Self {
        const EDGE: f64 = 10.0;
        let room = Rect {
            x: EDGE,
            y: EDGE,
            w: (f64::from(size.width) - 2.0 * EDGE).max(1.0),
            h: (f64::from(size.height) - 2.0 * EDGE).max(1.0),
        };
        let own = fit((part.w, part.h), room);
        let scale = own.w / part.w;
        Self {
            scale,
            origin: (own.x - part.x * scale, own.y + own.h + part.y * scale),
        }
    }

    fn point(&self, (x, y): (f64, f64)) -> Point {
        Point::new(
            (self.origin.0 + x * self.scale) as f32,
            (self.origin.1 - y * self.scale) as f32,
        )
    }

    fn rect(&self, rect: Rect) -> Rectangle {
        let size = Size::new((rect.w * self.scale) as f32, (rect.h * self.scale) as f32);
        Rectangle::new(self.point((rect.x, rect.top())), size)
    }

    fn sheet_point(&self, at: Point) -> (f64, f64) {
        (
            (f64::from(at.x) - self.origin.0) / self.scale,
            (self.origin.1 - f64::from(at.y)) / self.scale,
        )
    }
}

/// A press on a cell: which one, where, and whether it became a drag.
#[derive(Clone, Copy, Debug, Default)]
pub struct Press(Option<(u32, Point, bool)>);

impl<'a> Preview<'a> {
    pub fn view(self) -> Element<'a, Message> {
        canvas::Canvas::new(self).width(Fill).height(Fill).into()
    }

    fn cells(&self) -> Vec<(u32, Rect)> {
        bare_cells(self.design).map_or(Vec::new(), |(_, cells)| cells)
    }

    fn placed(&self, size: Size) -> View {
        let sheet = &self.design.sheet;
        let whole = Rect {
            x: 0.0,
            y: 0.0,
            w: sheet.width.max(1e-6),
            h: sheet.height.max(1e-6),
        };
        let part = match bare_cells(self.design) {
            Some((area, _)) if self.near => area,
            _ => whole,
        };
        View::of(part, size)
    }

    fn cell_at(&self, size: Size, at: Point) -> Option<u32> {
        let at = self.placed(size).sheet_point(at);
        let cells = self.cells();
        cells
            .iter()
            .find(|(_, rect)| rect.contains(at))
            .map(|(id, _)| *id)
    }

    /// What the value `tag` shows here.
    fn sample(&self, tag: &str, source: &Source) -> String {
        let known = self
            .values
            .as_ref()
            .and_then(|values| values.get(&tag.to_uppercase()))
            .filter(|value| !value.is_empty());
        if let Some(known) = known {
            return known.clone();
        }
        match source {
            Source::Scale => "1:50".to_string(),
            Source::LayoutName => "A-101".to_string(),
            Source::FileName => t!("File name").into_owned(),
            Source::PlotDate | Source::SaveDate => "2026-01-31".to_string(),
            // A form that is filled in shows what is missing as an empty cell.
            _ if self.values.is_some() => String::new(),
            _ => tag.to_string(),
        }
    }

    fn write(frame: &mut Frame, view: &View, label: &Label, text: String, faint: bool) {
        let size = (label.height * view.scale * 1.35) as f32;
        if text.is_empty() {
            return;
        }
        let at = view.point(label.at);
        let colour = if faint { pl::FAINT() } else { pl::TEXT() };
        // Letters this small are only a grey line, and quicker as one.
        if size < 4.5 {
            let letters = text.chars().count() as f64 * label.height * 0.7;
            let long = letters.min(label.width) * view.scale;
            let from = match label.align {
                Align::Left => at.x,
                Align::Center => at.x - long as f32 / 2.0,
                Align::Right => at.x - long as f32,
            };
            let height = (label.height * view.scale) as f32;
            let bar = Rectangle::new(
                Point::new(from, at.y - height * 0.8),
                Size::new(long as f32, height * 0.6),
            );
            frame.fill_rectangle(bar.position(), bar.size(), pl::MUTED().scale_alpha(0.5));
            return;
        }
        frame.fill_text(Text {
            content: text,
            // The box of a line of text goes below its baseline.
            position: Point::new(at.x, at.y + size * 0.3),
            color: colour,
            size: Pixels(size),
            align_x: match label.align {
                Align::Left => iced::advanced::text::Alignment::Left,
                Align::Center => iced::advanced::text::Alignment::Center,
                Align::Right => iced::advanced::text::Alignment::Right,
            },
            align_y: iced::alignment::Vertical::Bottom,
            ..Text::default()
        });
    }

    fn draw_parts(&self, frame: &mut Frame, view: &View, parts: &Layout) {
        let thin = Stroke::default().with_color(pl::TEXT()).with_width(1.0);
        for [from, to] in &parts.lines {
            frame.stroke(&Path::line(view.point(*from), view.point(*to)), thin);
        }
        for label in &parts.texts {
            Self::write(frame, view, label, label.text.clone(), true);
        }
        for value in &parts.values {
            // The table has headings enough to read it.
            if value.revision && self.values.is_none() {
                continue;
            }
            let text = self.sample(&value.tag, &value.source);
            Self::write(frame, view, &value.label, text, false);
        }
        if let Some(room) = parts.logo {
            match self.picture {
                Some(picture) => {
                    let size = picture_size(picture).unwrap_or((room.w, room.h));
                    let place = view.rect(fit(size, room));
                    frame.draw_image(place, canvas::Image::new(picture.clone()));
                }
                None => {
                    let height = (room.h * 0.3).min(room.w * 0.18);
                    let label = Label {
                        at: (room.x + room.w / 2.0, room.y + (room.h - height) / 2.0),
                        text: String::new(),
                        height,
                        align: Align::Center,
                        width: room.w,
                    };
                    let text = t!("Logo").to_uppercase();
                    Self::write(frame, view, &label, text, !self.has_logo);
                }
            }
        }
    }
}

/// The size of the PNG or JPEG in `picture`.
fn picture_size(picture: &Picture) -> Option<(f64, f64)> {
    let Picture::Bytes(_, bytes) = picture else {
        return None;
    };
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes));
    let (w, h) = reader.with_guessed_format().ok()?.into_dimensions().ok()?;
    Some((f64::from(w), f64::from(h)))
}

impl canvas::Program<Message> for Preview<'_> {
    type State = Press;

    fn update(
        &self,
        press: &mut Press,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        self.selected?;
        let canvas::Event::Mouse(event) = event else {
            return None;
        };
        match event {
            mouse::Event::ButtonPressed(mouse::Button::Left) => {
                let at = cursor.position_in(bounds)?;
                let id = self.cell_at(bounds.size(), at)?;
                press.0 = Some((id, at, false));
                Some(
                    canvas::Action::publish(Message::TitleBlock(TitleBlockMsg::Select(id)))
                        .and_capture(),
                )
            }
            mouse::Event::CursorMoved { .. } => {
                let (id, from, dragged) = press.0?;
                let at = cursor.position_from(bounds.position())?;
                let dragged = dragged || at.distance(from) > DRAG;
                press.0 = Some((id, from, dragged));
                dragged.then(canvas::Action::request_redraw)
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) => {
                let (id, _, dragged) = press.0.take()?;
                let to = cursor
                    .position_in(bounds)
                    .and_then(|at| self.cell_at(bounds.size(), at))
                    .filter(|to| dragged && *to != id);
                Some(match to {
                    Some(to) => {
                        let swap = Message::TitleBlock(TitleBlockMsg::Swap(id, to));
                        canvas::Action::publish(swap).and_capture()
                    }
                    None => canvas::Action::request_redraw(),
                })
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        press: &Press,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let view = self.placed(bounds.size());
        let sheet = &self.design.sheet;
        let paper = Rect {
            x: 0.0,
            y: 0.0,
            w: sheet.width,
            h: sheet.height,
        };
        let outline = |frame: &mut Frame, rect: Rect, colour, width| {
            let rect = view.rect(rect);
            frame.stroke_rectangle(
                rect.position(),
                rect.size(),
                Stroke::default().with_color(colour).with_width(width),
            );
        };
        let under = view.rect(paper);
        frame.fill_rectangle(under.position(), under.size(), pl::FIELD());
        outline(&mut frame, paper, pl::BORDER(), 1.0);
        let cells = self.cells();
        match layout(self.design) {
            Ok(parts) => {
                let weight = (f32::from(sheet.weight) / 100.0 * 2.5).clamp(1.0, 4.0);
                outline(&mut frame, parts.border, pl::TEXT(), weight);
                self.draw_parts(&mut frame, &view, &parts);
            }
            Err(_) => {
                for (_, rect) in &cells {
                    outline(&mut frame, *rect, pl::TEXT(), 1.0);
                }
            }
        }
        let find = |id: Option<u32>| cells.iter().find(|(own, _)| Some(*own) == id);
        if let Some((_, rect)) = find(self.problem) {
            outline(&mut frame, *rect, pl::DANGER(), 2.0);
        }
        if let Some((_, rect)) = find(self.selected) {
            let own = view.rect(*rect);
            frame.fill_rectangle(own.position(), own.size(), pl::ACCENT().scale_alpha(0.15));
            outline(&mut frame, *rect, pl::ACCENT(), 2.0);
        }
        // A drag shows where the cell goes.
        if let (Some((id, _, true)), Some(at)) = (press.0, cursor.position_in(bounds)) {
            let to = self.cell_at(bounds.size(), at).filter(|to| *to != id);
            if let Some((_, rect)) = find(to) {
                let own = view.rect(*rect);
                frame.fill_rectangle(own.position(), own.size(), pl::ACCENT().scale_alpha(0.35));
            }
            if let Some((_, rect)) = find(Some(id)) {
                let size = view.rect(*rect).size();
                let from = Point::new(at.x - size.width / 2.0, at.y - size.height / 2.0);
                let edge = Stroke::default().with_color(pl::ACCENT()).with_width(1.5);
                frame.stroke_rectangle(from, size, edge);
            }
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        press: &Press,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if self.selected.is_none() {
            return mouse::Interaction::default();
        }
        let over = cursor
            .position_in(bounds)
            .and_then(|at| self.cell_at(bounds.size(), at));
        match (press.0, over) {
            (Some((_, _, true)), _) => mouse::Interaction::Grabbing,
            (_, Some(_)) => mouse::Interaction::Grab,
            _ => mouse::Interaction::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use canvas::Program as _;
    use ocs_model::catalog::paper_catalog::{catalog, Orientation};
    use ocs_model::title_block::{Sheet, Style};

    const BOUNDS: Rectangle = Rectangle {
        x: 40.0,
        y: 30.0,
        width: 800.0,
        height: 300.0,
    };

    fn design() -> Design {
        let sheet = Sheet::new(&catalog()[0], Orientation::Landscape);
        Design::start("a".into(), sheet, Style::BottomStrip)
    }

    fn preview(design: &Design, selected: Option<u32>) -> Preview<'_> {
        Preview {
            design,
            picture: None,
            has_logo: false,
            selected,
            problem: None,
            near: true,
            values: None,
        }
    }

    fn middle(preview: &Preview, id: u32) -> Point {
        let cells = preview.cells();
        let rect = cells.iter().find(|(own, _)| *own == id).unwrap().1;
        let own = preview.placed(BOUNDS.size()).rect(rect).center();
        Point::new(BOUNDS.x + own.x, BOUNDS.y + own.y)
    }

    fn send(
        preview: &Preview,
        press: &mut Press,
        event: mouse::Event,
        at: Point,
    ) -> Option<Message> {
        let cursor = mouse::Cursor::Available(at);
        let event = canvas::Event::Mouse(event);
        let action = preview.update(press, &event, BOUNDS, cursor)?;
        action.into_inner().0
    }

    const DOWN: mouse::Event = mouse::Event::ButtonPressed(mouse::Button::Left);
    const UP: mouse::Event = mouse::Event::ButtonReleased(mouse::Button::Left);

    fn drag(preview: &Preview, from: Point, to: Point) -> (Option<Message>, Option<Message>) {
        let mut press = Press::default();
        let first = send(preview, &mut press, DOWN, from);
        send(
            preview,
            &mut press,
            mouse::Event::CursorMoved { position: to },
            to,
        );
        (first, send(preview, &mut press, UP, to))
    }

    #[test]
    fn a_drag_onto_another_cell_swaps_the_two() {
        let design = design();
        let preview = preview(&design, Some(1));
        let (a, b) = (middle(&preview, 2), middle(&preview, 4));
        let (first, last) = drag(&preview, a, b);
        assert!(matches!(
            first,
            Some(Message::TitleBlock(TitleBlockMsg::Select(2)))
        ));
        assert!(matches!(
            last,
            Some(Message::TitleBlock(TitleBlockMsg::Swap(2, 4)))
        ));
    }

    #[test]
    fn a_click_with_a_shaky_hand_or_a_drop_outside_moves_nothing() {
        let design = design();
        let preview = preview(&design, Some(1));
        let a = middle(&preview, 2);
        assert!(drag(&preview, a, a + iced::Vector::new(2.0, 2.0))
            .1
            .is_none());
        assert!(drag(&preview, a, Point::new(0.0, 0.0)).1.is_none());
        assert!(drag(&preview, Point::new(0.0, 0.0), a).0.is_none());
    }

    #[test]
    fn a_picture_only_takes_no_click() {
        let design = design();
        let preview = preview(&design, None);
        let a = middle(&preview, 2);
        assert!(drag(&preview, a, a).0.is_none());
    }
}
