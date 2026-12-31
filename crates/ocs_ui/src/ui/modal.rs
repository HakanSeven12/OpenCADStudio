//! Shared in-canvas modal overlay.
//!
//! Former pop-up *windows* (layer manager, style editors, About, …) render as
//! centered overlays on top of the main view instead of separate OS windows.
//! The native build has one main window and the web build has only the canvas,
//! so both stack dialogs here — one code path for every platform.

use crate::ui::message::Message;
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, Widget};
use iced::advanced::{mouse, overlay, renderer, Shell};
use iced::widget::{button, column, container, mouse_area, opaque, row, sensor, stack, Space};
use iced::{
    Background, Border, Element, Event, Length, Padding, Rectangle, Renderer, Size, Theme, Vector,
};
use crate::ui::messages::ModalMsg;

#[derive(Debug, Clone, Copy)]
pub struct ModalOptions {
    movable: bool,
    resizable: bool,
    neutral_close: bool,
    /// Framed as the kit's windows are: the head with its title at the
    /// left, the hairline and the drop shadow (`kit::form`).
    kit: bool,
}

/// Sizing used inside an intrinsically measured modal.
///
/// [`INTRINSIC`](Self::INTRINSIC) lets each widget report the most space it can
/// use, while [`FILL`](Self::FILL) distributes the resulting shared frame to
/// sibling toolbars, panes and scroll areas.
#[derive(Debug, Clone, Copy)]
pub struct ModalSizing {
    pub width: Length,
    pub height: Length,
}

impl ModalSizing {
    pub const INTRINSIC: Self = Self {
        width: Length::Fluid(iced_core::length::Constraint::Max),
        height: Length::Fluid(iced_core::length::Constraint::Max),
    };

    pub const FILL: Self = Self {
        width: Length::Fill,
        height: Length::Fill,
    };
}

/// Measure an intrinsic copy of `content`, then lay the fill copy out in the
/// resulting shared frame. `extra` grows that frame when the resize handle is
/// dragged; `max` only caps the initial intrinsic pass.
pub fn intrinsic<'a>(
    measurement: impl Into<Element<'a, Message>>,
    content: impl Into<Element<'a, Message>>,
    max: Size,
    extra: Vector,
) -> Element<'a, Message> {
    intrinsic_with_min(measurement, content, max, extra, Size::ZERO)
}

/// Intrinsic modal measurement with a content minimum. The minimum is still
/// capped by the actual viewport in `layout`, so small windows remain usable.
pub fn intrinsic_with_min<'a>(
    measurement: impl Into<Element<'a, Message>>,
    content: impl Into<Element<'a, Message>>,
    max: Size,
    extra: Vector,
    min: Size,
) -> Element<'a, Message> {
    Element::new(Intrinsic {
        children: [measurement.into(), content.into()],
        max,
        extra,
        min,
    })
}

struct Intrinsic<'a> {
    children: [Element<'a, Message>; 2],
    max: Size,
    extra: Vector,
    min: Size,
}

impl Widget<Message, Theme, Renderer> for Intrinsic<'_> {
    fn diff(&mut self, tree: &mut widget::Tree) {
        tree.diff_children(&mut self.children);
    }

    fn size(&self) -> Size<Length> {
        Size::new(
            Length::Fit.max((self.max.width + self.extra.x).max(self.min.width)),
            Length::Fit.max((self.max.height + self.extra.y).max(self.min.height)),
        )
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let measure_max = Size::new(
            self.max.width.min(limits.max().width),
            self.max.height.min(limits.max().height),
        );
        let measure_limits = layout::Limits::new(Size::ZERO, measure_max);
        let measured = self.children[0].as_widget_mut().layout(
            &mut tree.children[0],
            renderer,
            &measure_limits,
        );
        // Whole pixels: a rounding error between the two passes would give
        // the fill copy a scroll bar for content that fits.
        let natural = Size::new(measured.size().width.ceil(), measured.size().height.ceil());
        let size = Size::new(
            (natural.width + self.extra.x)
                .max(self.min.width)
                .min(limits.max().width),
            (natural.height + self.extra.y)
                .max(self.min.height)
                .min(limits.max().height),
        );
        let final_limits = layout::Limits::new(size, size);
        let content =
            self.children[1]
                .as_widget_mut()
                .layout(&mut tree.children[1], renderer, &final_limits);

        layout::Node::with_children(size, vec![measured, content])
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.children[1].as_widget_mut().operate(
            &mut tree.children[1],
            layout.child(1),
            renderer,
            operation,
        );
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.children[1].as_widget_mut().update(
            &mut tree.children[1],
            event,
            layout.child(1),
            cursor,
            renderer,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.children[1].as_widget().mouse_interaction(
            &tree.children[1],
            layout.child(1),
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.children[1].as_widget().draw(
            &tree.children[1],
            renderer,
            theme,
            style,
            layout.child(1),
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut widget::Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.children[1].as_widget_mut().overlay(
            &mut tree.children[1],
            layout.child(1),
            renderer,
            viewport,
            translation,
        )
    }
}

impl ModalOptions {
    pub const STANDARD: Self = Self {
        movable: true,
        resizable: true,
        neutral_close: false,
        kit: false,
    };

    pub const NOTICE: Self = Self {
        movable: true,
        resizable: false,
        neutral_close: true,
        kit: false,
    };

    /// [`STANDARD`](Self::STANDARD) in the kit's frame. The content brings
    /// its own padding and footer (`kit::form::body_padding`, `footer`).
    pub const KIT: Self = Self {
        movable: true,
        resizable: true,
        neutral_close: false,
        kit: true,
    };
}

/// The widget id of dialog `kind`'s content, where Tab steps through the
/// controls (see [`dialog_focus_step`]). Each dialog has its own id, so
/// Tab in one dialog never reaches another open dialog or its window.
pub fn dialog_focus_id(kind: crate::ui::messages::ModalKind) -> iced::widget::Id {
    iced::widget::Id::from(format!("dialog-focus-{kind:?}"))
}

/// Move the keyboard focus to the next (or previous) control of dialog
/// `kind`, in the order of its layout: a text field, check box, radio button,
/// toggler, button or drop-down that can be used. The step wraps at the ends.
/// A disabled control is no stop: it reports itself as focusable only while
/// it still has the focus (a click can give it to a disabled text field).
pub fn dialog_focus_step<T: Send + 'static>(
    kind: crate::ui::messages::ModalKind,
    forward: bool,
) -> iced::Task<T> {
    focus_step(dialog_focus_id(kind), forward)
}

/// The step of [`dialog_focus_step`] in the container with widget id `within`.
pub fn focus_step<T: Send + 'static>(within: iced::widget::Id, forward: bool) -> iced::Task<T> {
    use iced::advanced::widget::operation::scope;
    let step = TabStep {
        forward,
        counting: true,
        current: 0,
        total: 0,
        focused: None,
        reached: None,
    };
    iced_runtime::task::effect(iced_runtime::Action::widget(scope(within, step)))
}

/// What dialog `kind` shows, for automation: its texts (labels, button and
/// checkbox captions) and its text fields with their visible text, in layout
/// order, each with its bounds in its window. The task gives one JSON array;
/// it is empty when the dialog is not on screen. iced reports no state for
/// check boxes, pick lists or sliders, so those show only their captions.
pub fn dialog_inspect(kind: crate::ui::messages::ModalKind) -> iced::Task<serde_json::Value> {
    use iced::advanced::widget::operation::scope;
    iced_runtime::task::widget(scope(dialog_focus_id(kind), Inspect::default()))
}

/// The walk behind [`dialog_inspect`].
#[derive(Default)]
struct Inspect {
    items: Vec<serde_json::Value>,
}

fn bounds_json(b: iced::Rectangle) -> serde_json::Value {
    serde_json::json!([b.x, b.y, b.width, b.height])
}

impl iced::advanced::widget::Operation<serde_json::Value> for Inspect {
    fn traverse(
        &mut self,
        operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<serde_json::Value>),
    ) {
        operate(self);
    }

    fn text(&mut self, _id: Option<&iced::widget::Id>, bounds: iced::Rectangle, text: &str) {
        if !text.trim().is_empty() {
            self.items
                .push(serde_json::json!({"kind":"text","text":text,"bounds":bounds_json(bounds)}));
        }
    }

    fn text_input(
        &mut self,
        _id: Option<&iced::widget::Id>,
        bounds: iced::Rectangle,
        state: &mut dyn iced::advanced::widget::operation::TextInput,
    ) {
        // A disabled field does not report its focus (see `focusable`).
        self.items.push(serde_json::json!({
            "kind": "text_input",
            "text": state.text(),
            "bounds": bounds_json(bounds),
            "focused": false,
        }));
    }

    fn focusable(
        &mut self,
        _id: Option<&iced::widget::Id>,
        bounds: iced::Rectangle,
        state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
        // A text field that can be edited reports its focus right after
        // itself, with the same bounds. Other bounds are another widget.
        if let Some(last) = self
            .items
            .last_mut()
            .filter(|i| i["kind"] == "text_input" && i["bounds"] == bounds_json(bounds))
        {
            last["focused"] = serde_json::json!(state.is_focused());
        }
    }

    fn finish(&self) -> iced::advanced::widget::operation::Outcome<serde_json::Value> {
        iced::advanced::widget::operation::Outcome::Some(serde_json::Value::Array(
            self.items.clone(),
        ))
    }
}

/// A focus step in two passes: the first counts the fields and finds the
/// focused one, the second moves the focus; [`SelectReached`] then selects
/// what a text field holds, so that typing replaces it. iced's own
/// `focus_next` does not wrap (after the last field no field has the focus).
#[derive(Clone, Copy)]
struct TabStep {
    forward: bool,
    /// The first pass (count) or the second (move).
    counting: bool,
    current: usize,
    total: usize,
    focused: Option<usize>,
    /// Where the control stands that got the focus.
    reached: Option<iced::Rectangle>,
}

impl<T: Send + 'static> iced::advanced::widget::Operation<T> for TabStep {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<T>)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _id: Option<&iced::widget::Id>,
        bounds: iced::Rectangle,
        state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
        if self.counting {
            if state.is_focused() {
                self.focused = Some(self.total);
            }
            self.total += 1;
            return;
        }
        let total = self.total;
        let target = match (self.focused, self.forward) {
            (None, true) => 0,
            (None, false) => total - 1,
            (Some(at), true) => (at + 1) % total,
            (Some(at), false) => (at + total - 1) % total,
        };
        if self.current == target {
            state.focus();
            self.reached = Some(bounds);
        } else if state.is_focused() {
            state.unfocus();
        }
        self.current += 1;
    }

    fn finish(&self) -> iced::advanced::widget::operation::Outcome<T> {
        use iced::advanced::widget::operation::Outcome;
        if self.counting {
            // The first pass leaves `current` at 0. With no field to count,
            // the second pass meets none, so it never works out a target.
            Outcome::Chain(Box::new(TabStep {
                counting: false,
                ..*self
            }))
        } else {
            match self.reached {
                Some(bounds) => Outcome::Chain(Box::new(SelectReached { bounds })),
                None => Outcome::None,
            }
        }
    }
}

/// The last pass of a [`TabStep`]: selects all of the text field that stands
/// at `bounds`. Any other control there is left alone.
struct SelectReached {
    bounds: iced::Rectangle,
}

impl<T: Send + 'static> iced::advanced::widget::Operation<T> for SelectReached {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<T>)) {
        operate(self);
    }

    fn text_input(
        &mut self,
        _id: Option<&iced::widget::Id>,
        bounds: iced::Rectangle,
        state: &mut dyn iced::advanced::widget::operation::TextInput,
    ) {
        if bounds == self.bounds {
            state.select_all();
        }
    }
}

/// Dim and block the application beneath an overlay-owned dialog.
///
/// Some third-party overlays ignore pointer movement outside their interactive
/// controls. The shield owns the cursor and pointer presses across the window,
/// making such an overlay behave modally.
pub fn backdrop<'a>(
    base: impl Into<Element<'a, Message>>,
    on_close: Message,
) -> Element<'a, Message> {
    stack![base.into(), shade(on_close)].into()
}

/// The dimmed layer of [`backdrop`]: it takes every press on what lies under
/// it and sends `on_press` for one of the left button.
pub fn shade<'a>(on_press: Message) -> Element<'a, Message> {
    opaque(
        mouse_area(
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
        .on_press(on_press)
        .interaction(iced::mouse::Interaction::Idle),
    )
}

/// A dialog's "unsaved changes" guard: `main` dimmed behind a small panel
/// that offers to discard the changes and close, or to keep editing. Clicking
/// the dim area keeps editing. Callers show it in place of the plain dialog
/// once the user asked to close with something to lose.
pub fn discard_guard<'a>(
    main: impl Into<Element<'a, Message>>,
    on_discard: Message,
    on_keep: Message,
) -> Element<'a, Message> {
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
    .on_press(on_keep.clone());
    let panel = container(
        column![
            iced::widget::text(crate::t!("Unsaved changes will be discarded."))
                .size(crate::ui::style::text::UI_LARGE),
            Space::new().height(12),
            row![
                button(iced::widget::text(crate::t!("Discard & close")).size(12))
                    .on_press(on_discard)
                    .padding([5, 14])
                    .style(crate::ui::style::form::neutral_button),
                button(iced::widget::text(crate::t!("Keep editing")).size(12))
                    .on_press(crate::ui::style::form::on_enter(on_keep))
                    .padding([5, 14])
                    .style(crate::ui::style::form::accent_button),
            ]
            .spacing(10),
        ]
        .spacing(0),
    )
    .padding([18, 22])
    .style(container::rounded_box);
    stack![
        main.into(),
        shield,
        container(panel)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
    ]
    .into()
}

/// Stack `content` over `base` behind a dimmed backdrop, framed with a title bar
/// (the ✕ close button at its right end). The backdrop only dims and blocks
/// clicks from reaching the view beneath — it does **not** dismiss the dialog;
/// closing is the ✕ button alone (`on_close`).
///
/// `offset` shifts the dialog from screen-centre so it can be dragged by its
/// title bar; pass `Vector::ZERO` to keep it centred.
pub fn modal<'a>(
    base: impl Into<Element<'a, Message>>,
    title: impl iced::widget::text::IntoFragment<'a>,
    content: impl Into<Element<'a, Message>>,
    on_close: Message,
    offset: Vector,
    options: ModalOptions,
) -> Element<'a, Message> {
    let framed = if options.kit {
        kit_frame(title, content, on_close, options)
    } else {
        standard_frame(title, content, on_close, options)
    };
    positioned(base, framed, offset)
}

/// The resize grip in a dialog's bottom-right corner.
fn resize_grip<'a>() -> Element<'a, Message> {
    let resize = mouse_area(
        container(crate::ui::icons::themed_primary(
            crate::ui::icons::RESIZE,
            15.0,
        ))
        .padding([0, 2]),
    )
    .on_press(Message::Modal(ModalMsg::ResizeGrab))
    .interaction(iced::mouse::Interaction::ResizingDiagonallyDown);
    container(resize)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Right)
        .align_y(iced::alignment::Vertical::Bottom)
        .into()
}

/// A dialog in the kit's frame: the head and its hairline overlay a
/// spacer as tall, so the content alone sets the dialog's size.
fn kit_frame<'a>(
    title: impl iced::widget::text::IntoFragment<'a>,
    content: impl Into<Element<'a, Message>>,
    on_close: Message,
    options: ModalOptions,
) -> Element<'a, Message> {
    use crate::ui::kit::form;
    use crate::ui::style::kit_metrics as km;
    let head_h = km::TITLE_H + km::line();
    let measured_content =
        sensor(content).on_resize(|v0| Message::Modal(ModalMsg::ContentResized(v0)));
    let body_base = column![Space::new().height(Length::Fixed(head_h)), measured_content];
    let grab = options.movable.then_some(Message::Modal(ModalMsg::Grab));
    let head = column![
        form::head(title.into_fragment().into_owned(), on_close, grab),
        form::hline()
    ]
    .width(Length::Fill)
    .height(Length::Fixed(head_h));
    let mut body = stack![body_base, head];
    if options.resizable {
        body = body.push(resize_grip());
    }
    // Inset by the hairline, so the head's background does not cover it.
    container(body)
        .padding(km::line())
        .style(form::frame_style)
        .into()
}

/// A tool dialog in the kit's frame, as [`kit_frame`]: the head (which
/// moves it) and its hairline overlay a spacer as tall, so the content
/// alone sets the size; every edge and corner resizes it, as a window's.
fn kit_tool_frame<'a>(
    title: impl iced::widget::text::IntoFragment<'a>,
    content: impl Into<Element<'a, Message>>,
    close: Message,
    grab: Message,
    resize: Box<dyn Fn(iced::window::Direction) -> Message>,
    measured: Box<dyn Fn(Size) -> Message>,
    active: bool,
) -> Element<'a, Message> {
    use crate::ui::kit::form;
    use crate::ui::style::kit_metrics as km;
    let head_h = km::TITLE_H + km::line();
    let measured_content = sensor(content).on_resize(measured);
    let body_base = column![Space::new().height(Length::Fixed(head_h)), measured_content];
    let head = column![
        form::head_active(title.into_fragment().into_owned(), close, Some(grab), active),
        form::hline()
    ]
    .width(Length::Fill)
    .height(Length::Fixed(head_h));
    // Inset by the hairline, so the head's background does not cover it.
    let framed = container(stack![body_base, head])
        .padding(km::line())
        .style(form::tool_frame_style(active));
    crate::ui::title_bar::with_resize_edges_by(framed.into(), true, resize)
}

/// A dialog in the app's standard frame: its name centred, the red ✕.
fn standard_frame<'a>(
    title: impl iced::widget::text::IntoFragment<'a>,
    content: impl Into<Element<'a, Message>>,
    on_close: Message,
    options: ModalOptions,
) -> Element<'a, Message> {
    let close = if options.neutral_close {
        button(crate::ui::icons::themed_secondary(
            crate::ui::icons::CLOSE,
            13.0,
        ))
        .on_press(on_close)
        .padding([1, 7])
        .style(neutral_close_style)
    } else {
        button(crate::ui::icons::themed_danger(
            crate::ui::icons::CLOSE,
            13.0,
        ))
        .on_press(on_close)
        .padding([1, 7])
        .style(close_style)
    };

    // The dialog name is centred across the content width with the ✕ overlaid
    // at the right edge. The title bar is itself an overlay: the content layer
    // below determines the intrinsic modal width before `Fill` is resolved.
    let title_text = iced::widget::text(title).size(15);
    let title_surface: Element<'a, Message> = container(title_text)
        .width(Length::Fill)
        .height(Length::Fixed(24.0))
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center)
        .into();
    let title_surface: Element<'a, Message> = if options.movable {
        mouse_area(title_surface)
            .on_press(Message::Modal(ModalMsg::Grab))
            .interaction(iced::mouse::Interaction::Grab)
            .into()
    } else {
        title_surface
    };
    let controls: Element<'a, Message> = row![close].align_y(iced::Center).into();
    let title_bar = stack![
        title_surface,
        container(controls)
            .width(Length::Fill)
            .height(Length::Fixed(24.0))
            .align_x(iced::alignment::Horizontal::Right)
            .align_y(iced::alignment::Vertical::Center),
    ]
    .width(Length::Fill)
    .height(Length::Fixed(24.0));

    let panel_style = |theme: &Theme| container::Style {
        background: Some(Background::Color(theme.palette().background.base.color)),
        border: Border {
            color: theme.palette().background.neutral.color,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    };

    // The first stack layer dictates its intrinsic size. Its top spacer reserves
    // room for the title, while the actual title bar and resize grip overlay it
    // without influencing the modal dimensions.
    let measured_content = sensor(content).on_resize(|v0| Message::Modal(ModalMsg::ContentResized(v0)));
    let body_base = column![Space::new().height(Length::Fixed(24.0)), measured_content,].spacing(6);
    let mut body = stack![body_base, title_bar];
    if options.resizable {
        body = body.push(resize_grip());
    }
    container(body).padding(10).style(panel_style).into()
}

/// `framed` over `base` behind a dimmed backdrop, shifted `offset` from
/// the centre.
fn positioned<'a>(
    base: impl Into<Element<'a, Message>>,
    framed: Element<'a, Message>,
    offset: Vector,
) -> Element<'a, Message> {

    // Position via asymmetric padding (padding is non-negative): shifting a
    // centred box by `d` on an axis needs (near − far) padding = 2·d there.
    let pad = Padding {
        top: offset.y.max(0.0) * 2.0,
        right: (-offset.x).max(0.0) * 2.0,
        bottom: (-offset.y).max(0.0) * 2.0,
        left: offset.x.max(0.0) * 2.0,
    };

    // The backdrop fills the screen so dragging keeps tracking the cursor even
    // when it leaves the title bar; release anywhere ends the drag.
    let backdrop = mouse_area(
        container(framed)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .padding(pad)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(
                    theme.palette().background.strongest.color.scale_alpha(0.55),
                )),
                ..Default::default()
            }),
    )
    .on_move(|v0| Message::Modal(ModalMsg::DragMove(v0)))
    .on_release(Message::Modal(ModalMsg::DragRelease));

    stack![
        base.into(),
        // `opaque` blocks pointer events from passing through, so the dimmed
        // backdrop swallows clicks instead of closing or hitting the view.
        opaque(backdrop),
    ]
    .into()
}

/// The "Detach palette" button of a docked pallet's title bar.
pub const DETACH_BUTTON_ID: &str = "detach-palette";

/// The messages a tool dialog's frame sends (see [`tool_frame`]).
pub struct ToolFrameMessages {
    pub close: Message,
    pub grab: Message,
    /// A press on the grip, or an edge or corner, by the side it moves.
    pub resize: Box<dyn Fn(iced::window::Direction) -> Message>,
    pub raise: Message,
    /// The content's measured size.
    pub measured: Box<dyn Fn(Size) -> Message>,
}

/// A tool dialog: framed like [`modal`], but with no backdrop, so the drawing
/// and everything else stay usable around it. `offset` shifts it from the
/// centre of the area it is drawn over; only the frame takes the pointer.
/// With `kit` it is in the kit's frame (as [`ModalOptions::KIT`]), its
/// content bringing its own padding and footer.
pub fn tool_frame<'a>(
    title: impl iced::widget::text::IntoFragment<'a>,
    content: impl Into<Element<'a, Message>>,
    offset: Vector,
    messages: ToolFrameMessages,
    kit: bool,
    active: bool,
) -> Element<'a, Message> {
    let ToolFrameMessages {
        close,
        grab,
        resize,
        raise,
        measured,
    } = messages;
    if kit {
        let framed = kit_tool_frame(title, content, close, grab, resize, measured, active);
        return place_tool_frame(framed, raise, offset);
    }
    let close = button(crate::ui::icons::themed_danger(
        crate::ui::icons::CLOSE,
        13.0,
    ))
    .on_press(close)
    .padding([1, 7])
    .style(close_style);
    let controls = row![close].align_y(iced::Center);
    // Left-aligned, clear of the buttons: a narrow dialog's title would run
    // under them centred.
    let title_surface = mouse_area(
        container(
            iced::widget::text(title)
                .size(15)
                .wrapping(iced::widget::text::Wrapping::None)
                .ellipsis(iced::advanced::text::Ellipsis::End),
        )
        .width(Length::Fill)
        .height(Length::Fixed(24.0))
        .padding(Padding {
            left: 4.0,
            right: 34.0,
            ..Padding::ZERO
        })
        .align_y(iced::alignment::Vertical::Center),
    )
    .on_press(grab)
    .interaction(iced::mouse::Interaction::Grab);
    let title_bar = stack![
        title_surface,
        container(controls)
            .width(Length::Fill)
            .height(Length::Fixed(24.0))
            .align_x(iced::alignment::Horizontal::Right)
            .align_y(iced::alignment::Vertical::Center),
    ]
    .width(Length::Fill)
    .height(Length::Fixed(24.0));
    let measured_content = sensor(content).on_resize(measured);
    let body_base = column![Space::new().height(Length::Fixed(24.0)), measured_content].spacing(6);
    let grip = mouse_area(
        container(crate::ui::icons::themed_primary(
            crate::ui::icons::RESIZE,
            15.0,
        ))
        .padding([0, 2]),
    )
    .on_press(resize(iced::window::Direction::SouthEast))
    .interaction(iced::mouse::Interaction::ResizingDiagonallyDown);
    let body = stack![
        body_base,
        title_bar,
        container(grip)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Right)
            .align_y(iced::alignment::Vertical::Bottom),
    ];
    let framed = container(body)
        .padding(10)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.base.color)),
            border: Border {
                color: theme.palette().background.neutral.color,
                width: 1.0,
                radius: 6.0.into(),
            },
            shadow: iced::Shadow {
                color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.35),
                offset: Vector::new(0.0, 4.0),
                blur_radius: 14.0,
            },
            ..Default::default()
        });
    place_tool_frame(framed, raise, offset)
}

/// A tool dialog's frame `offset` from the centre: opaque to the pointer
/// (a press sends `raise`); around it the drawing takes it.
fn place_tool_frame<'a>(
    framed: impl Into<Element<'a, Message>>,
    raise: Message,
    offset: Vector,
) -> Element<'a, Message> {
    let framed = opaque(mouse_area(framed).on_press(raise));
    let pad = Padding {
        top: offset.y.max(0.0) * 2.0,
        right: (-offset.x).max(0.0) * 2.0,
        bottom: (-offset.y).max(0.0) * 2.0,
        left: offset.x.max(0.0) * 2.0,
    };
    container(framed)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .padding(pad)
        .into()
}

fn close_style(theme: &Theme, status: button::Status) -> button::Style {
    let palette = theme.palette();
    let pair = match status {
        button::Status::Hovered | button::Status::Pressed => palette.danger.strong,
        _ => palette.background.weakest,
    };
    button::Style {
        background: Some(Background::Color(pair.color)),
        text_color: pair.text,
        border: Border {
            radius: 4.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn neutral_close_style(theme: &Theme, status: button::Status) -> button::Style {
    let palette = theme.palette();
    let pair = match status {
        button::Status::Hovered | button::Status::Pressed => palette.background.weak,
        _ => palette.background.weakest,
    };
    button::Style {
        background: Some(Background::Color(pair.color)),
        text_color: pair.text,
        border: Border {
            radius: 4.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[cfg(test)]
#[path = "modal_tab_tests.rs"]
mod modal_tab_tests;

#[cfg(test)]
#[path = "modal_tab_controls_tests.rs"]
mod modal_tab_controls_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// Content of a fraction of a pixel more than a whole one still fits.
    #[test]
    fn a_dialog_is_measured_in_whole_pixels() {
        use iced::widget::{container, space};
        let shown = iced::widget::Id::unique();
        let dialog = intrinsic(
            space().width(100.4).height(20.2),
            container(space()).id(shown.clone()).width(Length::Fill).height(Length::Fill),
            Size::new(500.0, 500.0),
            Vector::ZERO,
        );
        let mut ui = iced_test::simulator::Simulator::with_size(iced::Settings::default(), (500.0, 500.0), dialog);
        let bounds = ui.find(shown).expect("the content").bounds();
        assert_eq!((bounds.width, bounds.height), (101.0, 21.0));
    }
}
