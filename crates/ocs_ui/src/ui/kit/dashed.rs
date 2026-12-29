//! A dashed outline: where a dragged ribbon panel or toolbar will land.

use iced::advanced::renderer;
use iced::{Background, Border, Color, Point, Rectangle, Renderer, Shadow, Size};

use crate::ui::style::kit_metrics as km;

/// A 1 px dashed outline along the inside of `r`.
pub fn dashed_outline(renderer: &mut Renderer, r: Rectangle, color: Color) {
    use iced::advanced::Renderer as _;
    let mut quad = |bounds: Rectangle| {
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: Border::default(),
                shadow: Shadow::default(),
                snap: true,
            },
            Background::Color(color),
        );
    };
    let mut x = r.x;
    while x < r.x + r.width {
        let width = km::DASH.min(r.x + r.width - x);
        quad(Rectangle::new(Point::new(x, r.y), Size::new(width, 1.0)));
        quad(Rectangle::new(
            Point::new(x, r.y + r.height - 1.0),
            Size::new(width, 1.0),
        ));
        x += km::DASH + km::DASH_GAP;
    }
    let mut y = r.y;
    while y < r.y + r.height {
        let height = km::DASH.min(r.y + r.height - y);
        quad(Rectangle::new(Point::new(r.x, y), Size::new(1.0, height)));
        quad(Rectangle::new(
            Point::new(r.x + r.width - 1.0, y),
            Size::new(1.0, height),
        ));
        y += km::DASH + km::DASH_GAP;
    }
}
