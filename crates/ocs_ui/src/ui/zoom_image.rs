//! A picture the user can zoom and pan, used by the Plot Preview window.
//!
//! It opens fitted to its box. The mouse wheel zooms about the cursor, so the
//! point under it stays put; dragging with the left or middle button pans;
//! a double click (either button) fits it back. The owner can also fit it
//! back by raising `fit_epoch` (the window's Fit button), and a new picture
//! always opens fitted.
//!
//! The view is kept as a scale relative to the fitted size and the offset of
//! the picture's centre from the box's centre, in screen pixels; the math is
//! in [`View`] so it is tested without a renderer.

use iced::advanced::image::{self as adv_image, Renderer as _};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Tree, Widget};
use iced::advanced::{mouse, renderer, Renderer as _, Shell};
use iced::widget::image::Handle;
use iced::{
    border, ContentFit, Element, Event, Length, Point, Radians, Rectangle, Renderer, Size, Vector,
};

/// Smallest scale, relative to the fitted picture.
const MIN_SCALE: f32 = 0.5;
/// How far past one picture pixel per screen pixel the zoom may go.
const MAX_PIXEL_ZOOM: f32 = 4.0;
/// Zoom factor of one wheel notch.
const WHEEL_STEP: f32 = 1.2;
/// Pixels of a smooth (touchpad) scroll that count as one wheel notch.
const PIXELS_PER_NOTCH: f32 = 40.0;

/// How the picture sits in its box: `scale` times the fitted size, its
/// centre `offset` from the box's centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub scale: f32,
    pub offset: Vector,
}

impl Default for View {
    fn default() -> Self {
        Self {
            scale: 1.0,
            offset: Vector::ZERO,
        }
    }
}

impl View {
    /// Size of the picture on screen.
    pub fn size(&self, fitted: Size) -> Size {
        Size::new(fitted.width * self.scale, fitted.height * self.scale)
    }

    /// Where the picture is drawn in `bounds`.
    pub fn rect(&self, bounds: Rectangle, fitted: Size) -> Rectangle {
        let size = self.size(fitted);
        let centre = bounds.center() + self.offset;
        Rectangle::new(
            Point::new(centre.x - size.width / 2.0, centre.y - size.height / 2.0),
            size,
        )
    }

    /// Zooms by `factor` about `cursor`, keeping the scale in
    /// `[MIN_SCALE, max_scale]`: the picture point under the cursor stays
    /// under it unless the clamp below moves the picture.
    pub fn zoom_at(
        &mut self,
        bounds: Rectangle,
        fitted: Size,
        cursor: Point,
        factor: f32,
        max_scale: f32,
    ) {
        let scale = (self.scale * factor).clamp(MIN_SCALE, max_scale.max(1.0));
        let applied = scale / self.scale;
        let cursor = cursor - bounds.center();
        self.offset = cursor + (self.offset - cursor) * applied;
        self.scale = scale;
        self.clamp(bounds, fitted);
    }

    /// Moves the picture by `delta` screen pixels.
    pub fn pan(&mut self, bounds: Rectangle, fitted: Size, delta: Vector) {
        self.offset += delta;
        self.clamp(bounds, fitted);
    }

    /// A picture smaller than the box stays centred on that axis; a larger
    /// one may not leave a gap at either edge.
    pub fn clamp(&mut self, bounds: Rectangle, fitted: Size) {
        let size = self.size(fitted);
        let limit = |picture: f32, room: f32, offset: f32| {
            let slack = ((picture - room) / 2.0).max(0.0);
            offset.clamp(-slack, slack)
        };
        self.offset = Vector::new(
            limit(size.width, bounds.width, self.offset.x),
            limit(size.height, bounds.height, self.offset.y),
        );
    }

    /// Whether the picture is larger than the box, so dragging moves it.
    pub fn pannable(&self, bounds: Rectangle, fitted: Size) -> bool {
        let size = self.size(fitted);
        size.width > bounds.width + 0.5 || size.height > bounds.height + 0.5
    }
}

/// Largest scale for a picture of `pixels` fitted at `fitted`: four screen
/// pixels per picture pixel, and never below the fitted size.
pub fn max_scale(pixels: Size, fitted: Size) -> f32 {
    if fitted.width <= 0.0 {
        return 1.0;
    }
    (pixels.width / fitted.width * MAX_PIXEL_ZOOM).max(1.0)
}

/// Wheel notches in a scroll, up (zoom in) positive.
pub(crate) fn notches(delta: mouse::ScrollDelta) -> f32 {
    match delta {
        mouse::ScrollDelta::Lines { y, .. } => y,
        mouse::ScrollDelta::Pixels { y, .. } => y / PIXELS_PER_NOTCH,
    }
}

/// A [`ZoomImage`] showing `handle`, filling its box.
pub fn zoom_image(handle: Handle, fit_epoch: u64) -> ZoomImage {
    ZoomImage { handle, fit_epoch }
}

/// The widget; see the module documentation.
pub struct ZoomImage {
    handle: Handle,
    fit_epoch: u64,
}

#[derive(Debug, Default)]
struct State {
    view: View,
    /// Picture and fit request the view belongs to; either changing fits it.
    shown: Option<(adv_image::Id, u64)>,
    /// Button held, where it went down, and the offset then.
    drag: Option<(mouse::Button, Point, Vector)>,
    last_click: Option<mouse::Click>,
}

impl ZoomImage {
    fn fitted(&self, renderer: &Renderer, bounds: Rectangle) -> (Size, Size) {
        let pixels = renderer.measure_image(&self.handle).unwrap_or_default();
        let pixels = Size::new(pixels.width as f32, pixels.height as f32);
        (pixels, ContentFit::Contain.fit(pixels, bounds.size()))
    }
}

impl<Message> Widget<Message, iced::Theme, Renderer> for ZoomImage {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            shown: Some((self.handle.id(), self.fit_epoch)),
            ..State::default()
        })
    }

    fn diff(&mut self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let shown = Some((self.handle.id(), self.fit_epoch));
        if state.shown != shown {
            *state = State {
                shown,
                ..State::default()
            };
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let (pixels, fitted) = self.fitted(renderer, bounds);
        let state = tree.state.downcast_mut::<State>();
        match event {
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let Some(at) = cursor.position_over(bounds) else {
                    return;
                };
                let factor = WHEEL_STEP.powf(notches(*delta));
                state
                    .view
                    .zoom_at(bounds, fitted, at, factor, max_scale(pixels, fitted));
                shell.request_redraw();
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonPressed(
                button @ (mouse::Button::Left | mouse::Button::Middle),
            )) => {
                let Some(at) = cursor.position_over(bounds) else {
                    return;
                };
                let click = mouse::Click::new(at, *button, state.last_click);
                state.last_click = Some(click);
                if click.kind() == mouse::click::Kind::Double {
                    state.view = View::default();
                    state.drag = None;
                    shell.request_redraw();
                } else {
                    state.drag = Some((*button, at, state.view.offset));
                }
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonReleased(button)) => {
                if state.drag.is_some_and(|(held, _, _)| held == *button) {
                    state.drag = None;
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some((_, from, start)) = state.drag {
                    state.view.offset = start;
                    state.view.pan(bounds, fitted, *position - from);
                    shell.request_redraw();
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::CursorLeft) => state.drag = None,
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        if state.drag.is_some() {
            return mouse::Interaction::Grabbing;
        }
        let (_, fitted) = self.fitted(renderer, bounds);
        if cursor.is_over(bounds) && state.view.pannable(bounds, fitted) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let (pixels, fitted) = self.fitted(renderer, bounds);
        // The box may have grown since the last event: no gap at its edges.
        let mut view = state.view;
        view.clamp(bounds, fitted);
        let rect = view.rect(bounds, fitted);
        // Smooth while a screen pixel covers at least one picture pixel;
        // past that the picture's own pixels show, as in an image viewer.
        let filter_method = if rect.width > pixels.width {
            adv_image::FilterMethod::Nearest
        } else {
            adv_image::FilterMethod::Linear
        };
        renderer.with_layer(clip, |renderer| {
            renderer.draw_image(
                adv_image::Image {
                    handle: self.handle.clone(),
                    filter_method,
                    rotation: Radians(0.0),
                    border_radius: border::Radius::default(),
                    opacity: 1.0,
                },
                rect,
                clip,
            );
        });
    }
}

impl<'a, Message: 'a> From<ZoomImage> for Element<'a, Message, iced::Theme, Renderer> {
    fn from(widget: ZoomImage) -> Self {
        Element::new(widget)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Rectangle = Rectangle {
        x: 100.0,
        y: 50.0,
        width: 800.0,
        height: 600.0,
    };
    /// A landscape sheet fitted to the box: full width, centred.
    const FITTED: Size = Size {
        width: 800.0,
        height: 400.0,
    };

    fn close(a: Point, b: Point) -> bool {
        (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3
    }

    /// The picture fraction (0..1 on each axis) at screen point `p`.
    fn picture_point(view: &View, p: Point) -> Point {
        let rect = view.rect(BOX, FITTED);
        Point::new((p.x - rect.x) / rect.width, (p.y - rect.y) / rect.height)
    }

    #[test]
    fn the_picture_opens_fitted_and_centred() {
        let rect = View::default().rect(BOX, FITTED);
        assert_eq!(rect, Rectangle::new(Point::new(100.0, 150.0), FITTED));
    }

    #[test]
    fn the_wheel_keeps_the_point_under_the_cursor() {
        let mut view = View::default();
        let cursor = Point::new(250.0, 300.0);
        let before = picture_point(&view, cursor);
        view.zoom_at(BOX, FITTED, cursor, 3.0, 20.0);
        assert!((view.scale - 3.0).abs() < 1e-6);
        assert!(close(picture_point(&view, cursor), before));
        // And again, zooming back out part of the way.
        view.zoom_at(BOX, FITTED, cursor, 1.0 / 1.5, 20.0);
        assert!(close(picture_point(&view, cursor), before));
    }

    #[test]
    fn zoom_stops_at_its_limits() {
        let mut view = View::default();
        view.zoom_at(BOX, FITTED, BOX.center(), 100.0, 6.0);
        assert!((view.scale - 6.0).abs() < 1e-6);
        view.zoom_at(BOX, FITTED, BOX.center(), 1e-3, 6.0);
        assert!((view.scale - MIN_SCALE).abs() < 1e-6);
        // Zoomed out the picture is smaller than the box: it sits centred
        // whatever point the wheel turned over.
        view.zoom_at(BOX, FITTED, Point::new(120.0, 70.0), 0.9, 6.0);
        assert_eq!(view.offset, Vector::ZERO);
    }

    #[test]
    fn panning_never_leaves_a_gap_at_the_edges() {
        let mut view = View {
            scale: 2.0,
            offset: Vector::ZERO,
        };
        // 1600 x 800 in an 800 x 600 box: 400 px of slack each side across,
        // 100 px down.
        view.pan(BOX, FITTED, Vector::new(1000.0, -1000.0));
        assert_eq!(view.offset, Vector::new(400.0, -100.0));
        let rect = view.rect(BOX, FITTED);
        assert!((rect.x - BOX.x).abs() < 1e-3);
        assert!((rect.y + rect.height - (BOX.y + BOX.height)).abs() < 1e-3);
        assert!(view.pannable(BOX, FITTED));
        assert!(!View::default().pannable(BOX, FITTED));
    }

    #[test]
    fn the_largest_zoom_shows_four_screen_pixels_per_picture_pixel() {
        // A 150 dpi A1 sheet (4967 px across) fitted 800 px wide.
        let scale = max_scale(Size::new(4967.0, 3508.0), FITTED);
        assert!((FITTED.width * scale / 4967.0 - MAX_PIXEL_ZOOM).abs() < 1e-3);
        // A picture smaller than its box may still be zoomed to the fit.
        assert_eq!(max_scale(Size::new(10.0, 5.0), FITTED), 1.0);
        assert_eq!(max_scale(Size::new(10.0, 5.0), Size::ZERO), 1.0);
    }

    #[test]
    fn smooth_scrolling_counts_in_notches() {
        assert_eq!(notches(mouse::ScrollDelta::Lines { x: 0.0, y: -2.0 }), -2.0);
        assert_eq!(notches(mouse::ScrollDelta::Pixels { x: 0.0, y: 80.0 }), 2.0);
    }
}
