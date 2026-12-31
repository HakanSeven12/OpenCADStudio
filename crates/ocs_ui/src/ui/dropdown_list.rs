//! Shared keyboard-navigable dropdown components:
//! - Enhanced `pick_list` and `combo_box` drop-in replacements with `ArrowUp` / `ArrowDown`
//!   navigation, `Enter` selection, `Escape` dismissal, automatic scroll-into-view, and
//!   type-ahead search for non-searchable lists.
//! - `DropdownList` container widget for custom and ribbon dropdown panels, providing
//!   shared `ArrowUp` / `ArrowDown` navigation, `Enter` activation, `Escape` dismissal,
//!   type-ahead search (when no search box is present), and automatic scroll-into-view.

use crate::ui::virtual_rows::{visible_range, RowKeys};
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::text::paragraph;
use iced::advanced::text::{self, Text};
use iced::advanced::widget::operation::{self, Operation};
use iced::advanced::widget::tree::{self, Tree};
use iced::advanced::{Overlay, Shell, Widget};
use iced::alignment;
use iced::border;
use iced::keyboard;
use iced::keyboard::key::{self, Named};
use iced::mouse;
use iced::overlay;
use iced::time::{Duration, Instant};
use iced::touch;
use iced::widget::scrollable::{self, AbsoluteOffset, Scrollable};
use iced::widget::text_input::{self, TextInput};
use iced::window;
use iced::{Element, Event, Length, Padding, Pixels, Point, Rectangle, Size, Theme, Vector};

use std::borrow::Borrow;
use std::cell::{Cell, RefCell};
use std::fmt::Display;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

pub use iced::widget::combo_box::Catalog as ComboBoxCatalog;
pub use iced::widget::pick_list::{default, Catalog, Handle, Icon, Status, Style, StyleFn};

static DROPDOWN_CAPTURED_ARROW: AtomicBool = AtomicBool::new(false);
static DROPDOWN_CAPTURED_ESCAPE: AtomicBool = AtomicBool::new(false);

/// How far a colour square moves the label beside it.
fn swatch_offset(shown: bool) -> f32 {
    if shown { 17.0 } else { 0.0 }
}

fn draw_swatch<Renderer: iced::advanced::Renderer>(
    renderer: &mut Renderer,
    x: f32,
    center_y: f32,
    color: Option<iced::Color>,
) {
    renderer.fill_quad(
        renderer::Quad {
            bounds: Rectangle::new(Point::new(x, center_y - 6.0), Size::new(12.0, 12.0)),
            border: iced::Border {
                color: iced::Color::from_rgb8(120, 120, 120),
                width: 1.0,
                ..iced::Border::default()
            },
            ..renderer::Quad::default()
        },
        iced::Background::Color(color.unwrap_or(iced::Color::TRANSPARENT)),
    );
}

/// Record that an open dropdown captured an `ArrowUp` or `ArrowDown` key press,
/// preventing the global `CommandLineArrowProbe` from stepping command history.
pub fn mark_dropdown_arrow_captured() {
    DROPDOWN_CAPTURED_ARROW.store(true, Ordering::Relaxed);
}

/// Take and clear the dropdown arrow-capture flag.
pub fn take_dropdown_arrow_captured() -> bool {
    DROPDOWN_CAPTURED_ARROW.swap(false, Ordering::Relaxed)
}

/// Record that an open dropdown captured an `Escape` key press to close itself,
/// or a search field to empty itself, preventing the global shortcut handler from closing the parent modal dialog
/// or cancelling the active command.
pub fn mark_dropdown_escape_captured() {
    DROPDOWN_CAPTURED_ESCAPE.store(true, Ordering::Relaxed);
}

/// Take and clear the dropdown escape-capture flag.
pub fn take_dropdown_escape_captured() -> bool {
    DROPDOWN_CAPTURED_ESCAPE.swap(false, Ordering::Relaxed)
}

/// Type-ahead buffer for dropdown lists without a dedicated search input.
///
/// Accumulates typed characters within [`Self::TIMEOUT`] and matches option
/// labels case-insensitively (prefix match first, cycling when the same letter
/// is pressed repeatedly, with substring match as fallback).
#[derive(Debug, Clone, Default)]
pub struct TypeAhead {
    buffer: String,
    last_key: Option<Instant>,
}

impl TypeAhead {
    pub const TIMEOUT: Duration = Duration::from_millis(900);

    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.buffer.clear();
        self.last_key = None;
    }

    pub fn buffer(&self) -> &str {
        &self.buffer
    }

    pub fn push_char<'a, I>(
        &mut self,
        ch: char,
        now: Instant,
        current: Option<usize>,
        labels: I,
    ) -> Option<usize>
    where
        I: IntoIterator<Item = &'a str>,
    {
        if self
            .last_key
            .is_some_and(|prev| now.saturating_duration_since(prev) > Self::TIMEOUT)
        {
            self.buffer.clear();
        }
        self.last_key = Some(now);
        self.buffer.push(ch);

        let items: Vec<&'a str> = labels.into_iter().collect();
        Self::find_match(&self.buffer, current, &items, true)
    }

    pub fn backspace<'a, I>(
        &mut self,
        now: Instant,
        current: Option<usize>,
        labels: I,
    ) -> Option<usize>
    where
        I: IntoIterator<Item = &'a str>,
    {
        if self
            .last_key
            .is_some_and(|prev| now.saturating_duration_since(prev) > Self::TIMEOUT)
        {
            self.buffer.clear();
            return None;
        }
        self.last_key = Some(now);
        self.buffer.pop();
        if self.buffer.is_empty() {
            return None;
        }
        let items: Vec<&'a str> = labels.into_iter().collect();
        Self::find_match(&self.buffer, current, &items, false)
    }

    fn find_match(
        raw_query: &str,
        current: Option<usize>,
        items: &[&str],
        advance_on_single: bool,
    ) -> Option<usize> {
        if items.is_empty() {
            return None;
        }
        let query = raw_query.to_lowercase();
        if query.is_empty() {
            return current;
        }

        let len = items.len();
        let mut chars = query.chars();
        let first_char = chars.next()?;
        let all_same_char = query.chars().count() > 1 && chars.all(|c| c == first_char);

        // If the user presses the same letter repeatedly (e.g. "lll"), first check
        // if an item literally starts with "lll"; if not, cycle to the next item
        // starting with "l".
        if all_same_char {
            let start = current.unwrap_or(0);
            for offset in 0..len {
                let idx = (start + offset) % len;
                if items[idx].trim().to_lowercase().starts_with(&query) {
                    return Some(idx);
                }
            }
            let prefix = first_char.to_string();
            let next_start = current.map_or(0, |c| (c + 1) % len);
            for offset in 0..len {
                let idx = (next_start + offset) % len;
                if items[idx].trim().to_lowercase().starts_with(&prefix) {
                    return Some(idx);
                }
            }
        }

        // Prefix match: if a single fresh character was typed, start searching
        // after `current` so pressing a letter when already on a matching item
        // moves to the next match (wrapping back to `current` if it's the only one).
        let start = if query.chars().count() == 1 && advance_on_single {
            current.map_or(0, |c| (c + 1) % len)
        } else {
            current.unwrap_or(0)
        };

        for offset in 0..len {
            let idx = (start + offset) % len;
            if items[idx].trim().to_lowercase().starts_with(&query) {
                return Some(idx);
            }
        }

        // Substring fallback: find any item containing `query`.
        for offset in 0..len {
            let idx = (start + offset) % len;
            if items[idx].to_lowercase().contains(&query) {
                return Some(idx);
            }
        }

        None
    }
}

/// Widget operation that scrolls the outermost [`Scrollable`] so `[row_top, row_bottom]`
/// (relative to the scrollable content's top edge) is within the visible viewport.
struct EnsureVisible {
    row_top: f32,
    row_bottom: f32,
    done: bool,
}

impl Operation for EnsureVisible {
    fn traverse(&mut self, _operate: &mut dyn FnMut(&mut dyn Operation)) {}

    fn scrollable(
        &mut self,
        _id: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        translation: Vector,
        state: &mut dyn operation::Scrollable,
    ) {
        if self.done {
            return;
        }
        self.done = true;

        if bounds.height <= 0.0 || content_bounds.height <= bounds.height {
            return;
        }

        let view_top = translation.y;
        let view_bottom = translation.y + bounds.height;

        if self.row_top < view_top {
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(self.row_top.max(0.0)),
            });
        } else if self.row_bottom > view_bottom {
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some((self.row_bottom - bounds.height).max(0.0)),
            });
        }
    }
}

/// Scroll the outermost `Scrollable` inside `widget` so that `[row_top, row_bottom]`
/// is visible inside its viewport.
pub fn ensure_scrollable_row_visible<Message, Theme, Renderer>(
    widget: &mut (dyn Widget<Message, Theme, Renderer> + '_),
    tree: &mut Tree,
    layout: Layout<'_>,
    renderer: &Renderer,
    row_top: f32,
    row_bottom: f32,
) where
    Renderer: iced::advanced::Renderer,
{
    let mut op = EnsureVisible {
        row_top,
        row_bottom,
        done: false,
    };
    widget.operate(tree, layout, renderer, &mut op);
}

// ── Enhanced Menu Overlay (used by PickList and ComboBox) ──────────────────

pub mod menu;

// ── Enhanced PickList ──────────────────────────────────────────────────────

/// Creates a new [`PickList`] with keyboard navigation (`ArrowUp`/`ArrowDown`, `Enter`,
/// `Escape`, and type-ahead search).
pub fn pick_list<'a, T, L, V, Message, Theme, Renderer>(
    selected: Option<V>,
    options: L,
    to_string: impl Fn(&T) -> String + 'a,
) -> PickList<'a, T, L, V, Message, Theme, Renderer>
where
    T: PartialEq + Clone + 'a,
    L: Borrow<[T]> + 'a,
    V: Borrow<T> + 'a,
    Message: Clone,
    Theme: Catalog,
    Renderer: text::Renderer,
{
    PickList::new(selected, options, to_string)
}

/// The colour an option shows beside its name, if it has one.
pub type Swatch<'a, T> = dyn Fn(&T) -> Option<iced::Color> + 'a;

pub struct PickList<'a, T, L, V, Message, Theme = iced::Theme, Renderer = iced::Renderer>
where
    T: PartialEq + Clone,
    L: Borrow<[T]> + 'a,
    V: Borrow<T> + 'a,
    Theme: Catalog,
    Renderer: text::Renderer,
{
    options: L,
    to_string: Box<dyn Fn(&T) -> String + 'a>,
    swatch: Option<Box<Swatch<'a, T>>>,
    on_select: Option<Box<dyn Fn(T) -> Message + 'a>>,
    on_open: Option<Message>,
    on_close: Option<Message>,
    placeholder: Option<String>,
    selected: Option<V>,
    width: Length,
    padding: Padding,
    text_size: Option<Pixels>,
    line_height: text::LineHeight,
    shaping: text::Shaping,
    ellipsis: text::Ellipsis,
    font: Option<Renderer::Font>,
    handle: Handle<Renderer::Font>,
    class: <Theme as Catalog>::Class<'a>,
    menu_class: <Theme as menu::Catalog>::Class<'a>,
    last_status: Option<Status>,
    menu_height: Length,
    arrow_only: Option<f32>,
}

impl<'a, T, L, V, Message, Theme, Renderer> PickList<'a, T, L, V, Message, Theme, Renderer>
where
    T: PartialEq + Clone,
    L: Borrow<[T]> + 'a,
    V: Borrow<T> + 'a,
    Message: Clone,
    Theme: Catalog,
    Renderer: text::Renderer,
{
    pub fn new(selected: Option<V>, options: L, to_string: impl Fn(&T) -> String + 'a) -> Self {
        Self {
            to_string: Box::new(to_string),
            swatch: None,
            on_select: None,
            on_open: None,
            on_close: None,
            options,
            placeholder: None,
            selected,
            width: Length::Shrink,
            padding: iced::widget::button::DEFAULT_PADDING,
            text_size: None,
            line_height: text::LineHeight::default(),
            shaping: text::Shaping::default(),
            ellipsis: text::Ellipsis::End,
            font: None,
            handle: Handle::default(),
            class: <Theme as Catalog>::default(),
            menu_class: <Theme as Catalog>::default_menu(),
            last_status: None,
            menu_height: Length::Shrink,
            arrow_only: None,
        }
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// Draw a small color square before each option and the selected label.
    pub fn swatch(mut self, swatch: impl Fn(&T) -> Option<iced::Color> + 'a) -> Self {
        self.swatch = Some(Box::new(swatch));
        self
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    /// Takes the pointer on its right-most `width` only, so it can lie over a
    /// text field: the field stays usable and the list is as wide as the field.
    pub fn arrow_only(mut self, width: f32) -> Self {
        self.arrow_only = Some(width);
        self
    }

    pub fn menu_height(mut self, menu_height: impl Into<Length>) -> Self {
        self.menu_height = menu_height.into();
        self
    }

    pub fn padding<P: Into<Padding>>(mut self, padding: P) -> Self {
        self.padding = padding.into();
        self
    }

    pub fn text_size(mut self, size: impl Into<Pixels>) -> Self {
        self.text_size = Some(size.into());
        self
    }

    pub fn line_height(mut self, line_height: impl Into<text::LineHeight>) -> Self {
        self.line_height = line_height.into();
        self
    }

    pub fn shaping(mut self, shaping: text::Shaping) -> Self {
        self.shaping = shaping;
        self
    }

    pub fn ellipsis(mut self, ellipsis: text::Ellipsis) -> Self {
        self.ellipsis = ellipsis;
        self
    }

    pub fn font(mut self, font: impl Into<Renderer::Font>) -> Self {
        self.font = Some(font.into());
        self
    }

    pub fn handle(mut self, handle: Handle<Renderer::Font>) -> Self {
        self.handle = handle;
        self
    }

    pub fn on_select(mut self, on_select: impl Fn(T) -> Message + 'a) -> Self {
        self.on_select = Some(Box::new(on_select));
        self
    }

    pub fn on_open(mut self, on_open: Message) -> Self {
        self.on_open = Some(on_open);
        self
    }

    pub fn on_close(mut self, on_close: Message) -> Self {
        self.on_close = Some(on_close);
        self
    }

    #[must_use]
    pub fn style(mut self, style: impl Fn(&Theme, Status) -> Style + 'a) -> Self
    where
        <Theme as Catalog>::Class<'a>: From<StyleFn<'a, Theme>>,
    {
        self.class = (Box::new(style) as StyleFn<'a, Theme>).into();
        self
    }

    #[must_use]
    pub fn menu_style(mut self, style: impl Fn(&Theme) -> menu::Style + 'a) -> Self
    where
        <Theme as menu::Catalog>::Class<'a>: From<menu::StyleFn<'a, Theme>>,
    {
        self.menu_class = (Box::new(style) as menu::StyleFn<'a, Theme>).into();
        self
    }

    #[must_use]
    pub fn class(mut self, class: impl Into<<Theme as Catalog>::Class<'a>>) -> Self {
        self.class = class.into();
        self
    }

    #[must_use]
    pub fn menu_class(mut self, class: impl Into<<Theme as menu::Catalog>::Class<'a>>) -> Self {
        self.menu_class = class.into();
        self
    }
}

#[derive(Debug)]
struct PickListState<P: text::Paragraph> {
    menu: menu::State,
    keyboard_modifiers: keyboard::Modifiers,
    is_open: bool,
    hovered_option: Option<usize>,
    options: Vec<paragraph::Plain<P>>,
    placeholder: paragraph::Plain<P>,
    /// The drop-down has the keyboard focus (Tab put it there).
    is_focused: bool,
}

impl<P: text::Paragraph> PickListState<P> {
    fn new() -> Self {
        Self {
            menu: menu::State::default(),
            keyboard_modifiers: keyboard::Modifiers::default(),
            is_open: false,
            hovered_option: None,
            options: Vec::new(),
            placeholder: paragraph::Plain::default(),
            is_focused: false,
        }
    }
}

impl<P: text::Paragraph> operation::Focusable for PickListState<P> {
    fn is_focused(&self) -> bool {
        self.is_focused
    }

    fn focus(&mut self) {
        self.is_focused = true;
    }

    fn unfocus(&mut self) {
        self.is_focused = false;
    }
}

/// The width of the ring a focused drop-down draws, as the iced fork draws
/// it on buttons and check boxes.
const FOCUS_RING_WIDTH: f32 = 2.0;

/// The ring of a focused drop-down, as the iced fork's focused controls draw
/// it: inside `bounds`, in the text colour, so it stands out where the text
/// does. `None` when the drop-down does not have the focus.
fn focus_ring(is_focused: bool, bounds: Rectangle, style: &Style) -> Option<renderer::Quad> {
    is_focused.then(|| renderer::Quad {
        bounds,
        border: iced::Border {
            color: style.text_color,
            width: FOCUS_RING_WIDTH,
            radius: style.border.radius,
        },
        ..renderer::Quad::default()
    })
}

impl<P: text::Paragraph> Default for PickListState<P> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a, T, L, V, Message, Theme, Renderer> PickList<'a, T, L, V, Message, Theme, Renderer>
where
    T: Clone + PartialEq + 'a,
    L: Borrow<[T]>,
    V: Borrow<T>,
    Message: Clone + 'a,
    Theme: Catalog + 'a,
    Renderer: text::Renderer + 'a,
{
    /// The part of the drop-down that takes the pointer.
    fn button(&self, bounds: Rectangle) -> Rectangle {
        let width = self.arrow_only.map_or(bounds.width, |w| w.min(bounds.width));
        Rectangle {
            x: bounds.x + bounds.width - width,
            width,
            ..bounds
        }
    }

    /// A left press: closes an open list, or opens it when on the drop-down.
    fn press(
        &self,
        state: &mut PickListState<Renderer::Paragraph>,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        shell: &mut Shell<'_, Message>,
    ) {
        if state.is_open {
            state.is_open = false;
            state.menu.type_ahead.clear();

            if let Some(on_close) = &self.on_close {
                shell.publish(on_close.clone());
            }

            shell.capture_event();
        } else if cursor.is_over(self.button(layout.bounds())) {
            self.open(state, shell);
        }
    }

    /// Opens the list with the selected option (or the first) highlighted.
    fn open(&self, state: &mut PickListState<Renderer::Paragraph>, shell: &mut Shell<'_, Message>) {
        let selected = self.selected.as_ref().map(Borrow::borrow);
        let options = self.options.borrow();

        state.is_open = true;
        state.hovered_option = options
            .iter()
            .position(|option| Some(option) == selected)
            .or_else(|| (!options.is_empty()).then_some(0));
        state.menu.last_scrolled_option = None;
        state.menu.type_ahead.clear();

        if let Some(on_open) = &self.on_open {
            shell.publish(on_open.clone());
        }

        shell.capture_event();
    }
}

impl<'a, T, L, V, Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for PickList<'a, T, L, V, Message, Theme, Renderer>
where
    T: Clone + PartialEq + 'a,
    L: Borrow<[T]>,
    V: Borrow<T>,
    Message: Clone + 'a,
    Theme: Catalog + 'a,
    Renderer: text::Renderer + 'a,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<PickListState<Renderer::Paragraph>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(PickListState::<Renderer::Paragraph>::new())
    }

    fn size(&self) -> Size<Length> {
        Size {
            width: self.width,
            height: Length::Shrink,
        }
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree
            .state
            .downcast_mut::<PickListState<Renderer::Paragraph>>();

        let font = self.font.unwrap_or_else(|| renderer.default_font());
        let text_size = self.text_size.unwrap_or_else(|| renderer.default_size());
        let options = self.options.borrow();

        let option_text = Text {
            content: "",
            bounds: Size::new(
                limits.max().width,
                self.line_height.to_absolute(text_size).into(),
            ),
            size: text_size,
            line_height: self.line_height,
            font,
            align_x: text::Alignment::Default,
            align_y: alignment::Vertical::Center,
            shaping: self.shaping,
            wrapping: text::Wrapping::None,
            ellipsis: self.ellipsis,
            hint_factor: renderer.hint_factor(),
        };

        if let Some(placeholder) = &self.placeholder {
            let _ = state.placeholder.update(Text {
                content: placeholder,
                ..option_text
            });
        }

        let max_width = match self.width {
            Length::Shrink => {
                state.options.resize_with(options.len(), Default::default);

                for (option, paragraph) in options.iter().zip(state.options.iter_mut()) {
                    let label = (self.to_string)(option);

                    let _ = paragraph.update(Text {
                        content: &label,
                        ..option_text
                    });
                }

                let labels_width = state.options.iter().fold(0.0, |width, paragraph| {
                    f32::max(width, paragraph.min_width())
                });

                labels_width.max(
                    self.placeholder
                        .as_ref()
                        .map(|_| state.placeholder.min_width())
                        .unwrap_or(0.0),
                )
            }
            _ => 0.0,
        };

        // At least what the arrow takes when the label is drawn, or a list as
        // wide as its longest value would cut that value.
        let handle_size = match &self.handle {
            Handle::Arrow { size } => *size,
            Handle::Static(icon) => icon.size,
            Handle::Dynamic { open, closed } => {
                if state.is_open { open.size } else { closed.size }
            }
            Handle::None => Some(0.0.into()),
        };
        let handle_size = handle_size.unwrap_or_else(|| renderer.default_size());
        let handle_room = (text_size.0 + self.padding.left).max(handle_size.0);

        let size = {
            let intrinsic = Size::new(
                max_width + swatch_offset(self.swatch.is_some()) + handle_room,
                f32::from(self.line_height.to_absolute(text_size)),
            );

            limits
                .width(self.width)
                .shrink(self.padding)
                .resolve(self.width, Length::Shrink, intrinsic)
                .expand(self.padding)
        };

        layout::Node::new(size)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree
            .state
            .downcast_mut::<PickListState<Renderer::Paragraph>>();
        if self.on_select.is_some() || state.is_focused {
            operation.focusable(None, layout.bounds(), state);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree
            .state
            .downcast_mut::<PickListState<Renderer::Paragraph>>();

        // Android and Windows turn a tap into a mouse press too, so a finger
        // there would open the list and close it again at once (#4643); the
        // browser sends the finger alone.
        let pressed = match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => true,
            Event::Touch(touch::Event::FingerPressed { .. }) => cfg!(target_arch = "wasm32"),
            _ => false,
        };
        // A press anywhere ends keyboard use, as on the iced fork's buttons:
        // the ring goes. The press still does what it does below.
        if state.is_focused
            && matches!(
                event,
                Event::Mouse(mouse::Event::ButtonPressed(_))
                    | Event::Touch(touch::Event::FingerPressed { .. })
            )
        {
            state.is_focused = false;
            shell.request_redraw();
        }
        match event {
            _ if pressed => self.press(state, layout, cursor, shell),
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(Named::Space | Named::Enter),
                modifiers,
                repeat: false,
                ..
            }) if state.is_focused
                && !state.is_open
                && self.on_select.is_some()
                && !shell.is_event_captured()
                && !(modifiers.control() || modifiers.alt() || modifiers.logo()) =>
            {
                // Space or Enter opens the list, as a click does.
                self.open(state, shell);
            }
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Lines { y, .. },
            }) => {
                let Some(on_select) = &self.on_select else {
                    return;
                };

                if state.keyboard_modifiers.command()
                    && cursor.is_over(self.button(layout.bounds()))
                    && !state.is_open
                {
                    fn find_next<'a, T: PartialEq>(
                        selected: &'a T,
                        mut options: impl Iterator<Item = &'a T>,
                    ) -> Option<&'a T> {
                        let _ = options.find(|&option| option == selected);
                        options.next()
                    }

                    let options = self.options.borrow();
                    let selected = self.selected.as_ref().map(Borrow::borrow);

                    let next_option = if *y < 0.0 {
                        if let Some(selected) = selected {
                            find_next(selected, options.iter())
                        } else {
                            options.first()
                        }
                    } else if *y > 0.0 {
                        if let Some(selected) = selected {
                            find_next(selected, options.iter().rev())
                        } else {
                            options.last()
                        }
                    } else {
                        None
                    };

                    if let Some(next_option) = next_option {
                        shell.publish(on_select(next_option.clone()));
                    }

                    shell.capture_event();
                }
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.keyboard_modifiers = *modifiers;
            }
            _ => {}
        }

        let status = {
            let is_hovered = cursor.is_over(self.button(layout.bounds()));

            if self.on_select.is_none() {
                Status::Disabled
            } else if state.is_open {
                Status::Opened { is_hovered }
            } else if is_hovered {
                Status::Hovered
            } else {
                Status::Active
            }
        };

        if let Event::Window(window::Event::RedrawRequested(_now)) = event {
            self.last_status = Some(status);
        } else if self
            .last_status
            .is_some_and(|last_status| last_status != status)
        {
            shell.request_redraw();
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(self.button(layout.bounds())) {
            if self.on_select.is_some() {
                mouse::Interaction::Pointer
            } else {
                mouse::Interaction::Idle
            }
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let font = self.font.unwrap_or_else(|| renderer.default_font());
        let selected = self.selected.as_ref().map(Borrow::borrow);
        let state = tree
            .state
            .downcast_ref::<PickListState<Renderer::Paragraph>>();

        let bounds = layout.bounds();

        let style = Catalog::style(
            theme,
            &self.class,
            self.last_status.unwrap_or(Status::Active),
        );

        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: style.border,
                ..renderer::Quad::default()
            },
            style.background,
        );

        let handle = match &self.handle {
            Handle::Arrow { size } => Some((
                Renderer::ICON_FONT,
                Renderer::ARROW_DOWN_ICON,
                *size,
                text::LineHeight::default(),
                text::Shaping::Basic,
            )),
            Handle::Static(Icon {
                font,
                code_point,
                size,
                line_height,
                shaping,
            }) => Some((*font, *code_point, *size, *line_height, *shaping)),
            Handle::Dynamic { open, closed } => {
                if state.is_open {
                    Some((
                        open.font,
                        open.code_point,
                        open.size,
                        open.line_height,
                        open.shaping,
                    ))
                } else {
                    Some((
                        closed.font,
                        closed.code_point,
                        closed.size,
                        closed.line_height,
                        closed.shaping,
                    ))
                }
            }
            Handle::None => None,
        };

        // The label stops short of the handle: a long one ends in an
        // ellipsis before the arrow instead of running under it.
        let handle_room = handle.map_or(0.0, |(_, _, size, _, _)| size.unwrap_or_else(|| renderer.default_size()).0);
        if let Some((font, code_point, size, line_height, shaping)) = handle {
            let size = size.unwrap_or_else(|| renderer.default_size());

            renderer.fill_text(
                Text {
                    content: code_point.to_string(),
                    size,
                    line_height,
                    font,
                    bounds: Size::new(bounds.width, f32::from(line_height.to_absolute(size))),
                    align_x: text::Alignment::Right,
                    align_y: alignment::Vertical::Center,
                    shaping,
                    wrapping: text::Wrapping::None,
                    ellipsis: text::Ellipsis::None,
                    // Hinting is off in the pinned iced: `iced_graphics::text::hint_factor`
                    // returns `None`; follow `renderer.hint_factor()` once it is enabled.
                    hint_factor: None,
                },
                crate::ui::style::text::snap_point(Point::new(
                    bounds.x + bounds.width - self.padding.right,
                    bounds.center_y(),
                )),
                style.handle_color,
                *viewport,
            );
        }

        let label = selected.map(&self.to_string);

        if let Some(label) = label.or_else(|| self.placeholder.clone()) {
            let text_size = self.text_size.unwrap_or_else(|| renderer.default_size());

            let swatch_offset = swatch_offset(selected.is_some() && self.swatch.is_some());
            if let (Some(option), Some(swatch)) = (selected, self.swatch.as_ref()) {
                draw_swatch(
                    renderer,
                    bounds.x + self.padding.left,
                    bounds.center_y(),
                    swatch(option),
                );
            }

            renderer.fill_text(
                Text {
                    content: label,
                    size: text_size,
                    line_height: self.line_height,
                    font,
                    bounds: Size::new(
                        (bounds.width - self.padding.x() - swatch_offset - handle_room).max(0.0),
                        f32::from(self.line_height.to_absolute(text_size)),
                    ),
                    align_x: text::Alignment::Default,
                    align_y: alignment::Vertical::Center,
                    shaping: self.shaping,
                    wrapping: text::Wrapping::None,
                    ellipsis: self.ellipsis,
                    hint_factor: renderer.hint_factor(),
                },
                crate::ui::style::text::snap_point(Point::new(
                    bounds.x + self.padding.left + swatch_offset,
                    bounds.center_y(),
                )),
                if selected.is_some() {
                    style.text_color
                } else {
                    style.placeholder_color
                },
                *viewport,
            );
        }

        if let Some(ring) = focus_ring(state.is_focused, self.button(bounds), &style) {
            renderer.fill_quad(ring, iced::Background::Color(iced::Color::TRANSPARENT));
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let Some(on_select) = &self.on_select else {
            return None;
        };

        let state = tree
            .state
            .downcast_mut::<PickListState<Renderer::Paragraph>>();
        let font = self.font.unwrap_or_else(|| renderer.default_font());

        if state.is_open {
            let bounds = layout.bounds();
            let on_close = self.on_close.clone();
            // Both of the menu's closures close the list.
            let is_open = Cell::from_mut(&mut state.is_open);

            let mut menu = menu::Menu::new(
                &mut state.menu,
                self.options.borrow(),
                &mut state.hovered_option,
                &self.to_string,
                move |option| {
                    is_open.set(false);
                    (on_select)(option)
                },
                None,
                &self.menu_class,
            )
            .keyboard_navigation(move || {
                is_open.set(false);
                on_close.clone()
            })
            .width(bounds.width)
            .padding(self.padding)
            .font(font)
            .ellipsis(self.ellipsis)
            .shaping(self.shaping);

            if let Some(swatch) = self.swatch.as_ref() {
                menu = menu.swatch(swatch.as_ref());
            }

            if let Some(text_size) = self.text_size {
                menu = menu.text_size(text_size);
            }

            Some(menu.overlay(
                layout.position() + translation,
                *viewport,
                bounds.height,
                self.menu_height,
            ))
        } else {
            None
        }
    }
}

impl<'a, T, L, V, Message, Theme, Renderer> From<PickList<'a, T, L, V, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    T: Clone + PartialEq + 'a,
    L: Borrow<[T]> + 'a,
    V: Borrow<T> + 'a,
    Message: Clone + 'a,
    Theme: Catalog + 'a,
    Renderer: text::Renderer + 'a,
{
    fn from(pick_list: PickList<'a, T, L, V, Message, Theme, Renderer>) -> Self {
        Self::new(pick_list)
    }
}

// ── Enhanced ComboBox ──────────────────────────────────────────────────────

pub mod combo_box;

pub use combo_box::combo_box;

// ── Shared DropdownList Widget for Custom & Ribbon Dropdowns ───────────────

/// One row in a [`DropdownList`]: either a selectable item (with its text label for
/// type-ahead and the message emitted on `Enter`) or a non-selectable header/divider.
pub struct DropdownRow<'a, Message> {
    pub element: Element<'a, Message>,
    pub label: Option<String>,
    pub on_select: Option<Message>,
}

impl<'a, Message> DropdownRow<'a, Message> {
    /// A selectable option row.
    pub fn item(
        element: impl Into<Element<'a, Message>>,
        label: impl Into<String>,
        on_select: Message,
    ) -> Self {
        Self {
            element: element.into(),
            label: Some(label.into()),
            on_select: Some(on_select),
        }
    }

    /// A non-selectable header, separator, or decorative row.
    pub fn header(element: impl Into<Element<'a, Message>>) -> Self {
        Self {
            element: element.into(),
            label: None,
            on_select: None,
        }
    }
}

#[derive(Default)]
struct SharedHighlight {
    highlighted: Cell<Option<usize>>,
    keyboard_active: Cell<bool>,
}

/// Shared keyboard-navigable, auto-scrolling list widget for custom and ribbon dropdowns.
pub struct DropdownList<'a, Message> {
    scrollable: Element<'a, Message>,
    meta: Vec<Option<(String, Message)>>,
    window: Option<DropdownWindow<'a, Message>>,
    shared: Rc<SharedHighlight>,
    initial_selected: Option<usize>,
    select_first_on_empty_query: bool,
    query: Option<String>,
    on_escape: Option<Message>,
}

/// The rows of a list that shows only those in sight.
#[derive(Clone, Copy)]
pub(crate) struct RowWindow {
    /// How many rows the whole list has.
    pub(crate) count: usize,
    pub(crate) row_height: f32,
    /// The height of the part on show.
    pub(crate) height: f32,
    /// How far the list is scrolled.
    pub(crate) offset: f32,
}

struct DropdownWindow<'a, Message> {
    count: usize,
    row_height: f32,
    select: Box<dyn Fn(usize) -> Message + 'a>,
}

impl<'a, Message: Clone + 'a> DropdownList<'a, Message> {
    pub fn new(rows: Vec<DropdownRow<'a, Message>>) -> Self {
        Self::with_options(rows, Length::Shrink, Length::Fill, 0.0, Padding::ZERO)
    }

    pub fn with_options(
        rows: Vec<DropdownRow<'a, Message>>,
        height: impl Into<Length>,
        width: impl Into<Length>,
        spacing: impl Into<Pixels>,
        padding: impl Into<Padding>,
    ) -> Self {
        let mut elements = Vec::with_capacity(rows.len());
        let mut meta = Vec::with_capacity(rows.len());
        for row in rows {
            elements.push(row.element);
            meta.push(match (row.label, row.on_select) {
                (Some(l), Some(m)) => Some((l, m)),
                _ => None,
            });
        }
        let shared = Rc::new(SharedHighlight::default());
        let width = width.into();
        let inner = DropdownListInner {
            children: elements,
            selectable: meta.iter().map(Option::is_some).collect(),
            first: 0,
            keys: None,
            shared: Rc::clone(&shared),
            spacing: spacing.into().0,
            padding: padding.into(),
            width,
        };
        let scrollable = Scrollable::new(Element::new(inner))
            .height(height)
            .width(width)
            .into();

        Self {
            scrollable,
            meta,
            window: None,
            shared,
            initial_selected: None,
            select_first_on_empty_query: true,
            query: None,
            on_escape: None,
        }
    }

    /// A searchable list of fixed-height, selectable rows. Keyboard indices refer to
    /// the complete filtered list, even when the target row has no mounted widget.
    pub(crate) fn windowed(
        window: RowWindow,
        query: &str,
        row: impl FnMut(usize) -> (&'a str, Element<'a, Message>),
        select: impl Fn(usize) -> Message + 'a,
        on_scroll: impl Fn(f32) -> Message + 'a,
    ) -> Self {
        let RowWindow {
            count,
            row_height,
            height,
            offset,
        } = window;
        let range = visible_range(count, offset, height, row_height);
        let (keys, children) = range.clone().map(row).unzip();
        let shared = Rc::new(SharedHighlight::default());
        let inner = DropdownListInner {
            children,
            selectable: vec![true; range.len()],
            first: range.start,
            keys: Some(keys),
            shared: Rc::clone(&shared),
            spacing: 0.0,
            padding: Padding {
                top: range.start as f32 * row_height,
                bottom: (count - range.end) as f32 * row_height,
                ..Padding::ZERO
            },
            width: Length::Fill,
        };
        let mut scrollable = Scrollable::new(Element::new(inner))
            .height(height)
            .width(Length::Fill);
        if count as f32 * row_height > height {
            scrollable = scrollable.on_scroll(move |vp| on_scroll(vp.absolute_offset().y));
        }
        Self {
            scrollable: scrollable.into(),
            meta: Vec::new(),
            window: Some(DropdownWindow {
                count,
                row_height,
                select: Box::new(select),
            }),
            shared,
            initial_selected: None,
            select_first_on_empty_query: true,
            query: Some(query.to_owned()),
            on_escape: None,
        }
    }

    /// Set the initially highlighted row index when the dropdown opens.
    pub fn selected(mut self, index: Option<usize>) -> Self {
        self.initial_selected = index;
        self
    }

    /// Control whether the first selectable row is highlighted when `initial_selected` is `None`.
    pub fn select_first_by_default(mut self, select_first: bool) -> Self {
        self.select_first_on_empty_query = select_first;
        self
    }

    /// Mark this dropdown as controlled by a search `text_input` with current filter `query`.
    /// When `query` is set, character keys are left for the `text_input` and changing `query`
    /// resets the highlight to the first matching row.
    pub fn query(mut self, query: impl Into<String>) -> Self {
        self.query = Some(query.into());
        self
    }

    /// Message to publish when `Escape` is pressed while this dropdown is open.
    pub fn on_escape(mut self, msg: Message) -> Self {
        self.on_escape = Some(msg);
        self
    }

    fn is_selectable(&self, idx: usize) -> bool {
        if let Some(window) = &self.window {
            return idx < window.count;
        }
        self.meta.get(idx).is_some_and(Option::is_some)
    }

    fn first_selectable(&self) -> Option<usize> {
        if let Some(window) = &self.window {
            return (window.count > 0).then_some(0);
        }
        self.meta.iter().position(Option::is_some)
    }

    fn first_matching_selectable(&self, query: &str) -> Option<usize> {
        let q = query.trim().to_lowercase();
        if self.window.is_some() || q.is_empty() {
            return self.first_selectable();
        }
        self.meta
            .iter()
            .enumerate()
            .position(|(_, m)| {
                if let Some((label, _)) = m {
                    label.to_lowercase().contains(&q)
                } else {
                    false
                }
            })
            .or_else(|| self.first_selectable())
    }

    fn last_selectable(&self) -> Option<usize> {
        if let Some(window) = &self.window {
            return window.count.checked_sub(1);
        }
        self.meta.iter().rposition(Option::is_some)
    }

    fn next_selectable(&self, current: Option<usize>) -> Option<usize> {
        let len = self.window.as_ref().map_or(self.meta.len(), |w| w.count);
        if len == 0 {
            return None;
        }
        let start = current.map_or(0, |c| (c + 1) % len);
        for offset in 0..len {
            let idx = (start + offset) % len;
            if self.is_selectable(idx) {
                return Some(idx);
            }
        }
        None
    }

    fn prev_selectable(&self, current: Option<usize>) -> Option<usize> {
        let len = self.window.as_ref().map_or(self.meta.len(), |w| w.count);
        if len == 0 {
            return None;
        }
        let start = match current {
            Some(0) | None => len - 1,
            Some(c) => c - 1,
        };
        for offset in 0..len {
            let idx = (start + len - (offset % len)) % len;
            if self.is_selectable(idx) {
                return Some(idx);
            }
        }
        None
    }
}

#[derive(Default)]
struct DropdownListState {
    highlighted: Option<usize>,
    keyboard_active: bool,
    initialized: bool,
    last_query: Option<String>,
    last_scrolled: Option<usize>,
    type_ahead: TypeAhead,
}

impl<'a, Message: Clone + 'a> DropdownList<'a, Message> {
    /// The item to highlight for a new query: the first match, or the current
    /// item when nothing is searched for.
    fn first_highlight(&self) -> Option<usize> {
        let searched = self.query.as_deref().filter(|q| !q.trim().is_empty());
        if let Some(query) = searched {
            self.select_first_on_empty_query
                .then(|| self.first_matching_selectable(query))
                .flatten()
                .or_else(|| self.initial_selected.filter(|&i| self.is_selectable(i)))
        } else {
            self.initial_selected
                .filter(|&i| self.is_selectable(i))
                .or_else(|| {
                    self.select_first_on_empty_query
                        .then(|| self.first_selectable())
                        .flatten()
                })
        }
    }

    fn sync_state(&self, state: &mut DropdownListState) {
        if !state.initialized {
            state.initialized = true;
            state.last_query = self.query.clone();
            state.highlighted = self.first_highlight();
            state.keyboard_active = state.highlighted.is_some();
            state.last_scrolled = None;
        } else if self.query != state.last_query {
            state.last_query = self.query.clone();
            state.highlighted = self.first_highlight();
            state.keyboard_active = state.highlighted.is_some();
            state.last_scrolled = None;
        } else if let Some(idx) = state.highlighted {
            if !self.is_selectable(idx) {
                state.highlighted = self
                    .select_first_on_empty_query
                    .then(|| self.first_selectable())
                    .flatten();
                state.keyboard_active = state.highlighted.is_some();
                state.last_scrolled = None;
            }
        }

        self.shared.highlighted.set(state.highlighted);
        self.shared.keyboard_active.set(state.keyboard_active);
    }

    fn scroll_highlighted_into_view(
        &mut self,
        state: &mut DropdownListState,
        scrollable_tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
    ) {
        if state.highlighted != state.last_scrolled {
            state.last_scrolled = state.highlighted;
            if let Some(idx) = state.highlighted {
                let bounds = if let Some(window) = &self.window {
                    let top = idx as f32 * window.row_height;
                    Some((top, top + window.row_height))
                } else {
                    layout.children().next().and_then(|content| {
                        let row = content.children().nth(idx)?.bounds();
                        let top = row.y - content.bounds().y;
                        Some((top, top + row.height))
                    })
                };
                if let Some((top, bottom)) = bounds {
                    ensure_scrollable_row_visible(
                        self.scrollable.as_widget_mut(),
                        scrollable_tree,
                        layout,
                        renderer,
                        top,
                        bottom,
                    );
                }
            }
        }
    }

    /// Highlights `row` by the keyboard and shows it.
    fn highlight(
        &mut self,
        state: &mut DropdownListState,
        scrollable_tree: &mut Tree,
        row: usize,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
    ) {
        state.highlighted = Some(row);
        state.keyboard_active = true;
        state.last_scrolled = None;
        self.shared.highlighted.set(state.highlighted);
        self.shared.keyboard_active.set(true);
        self.scroll_highlighted_into_view(state, scrollable_tree, layout, renderer);
    }

    /// The rows that can be picked, and their labels.
    fn selectable_labels(&self) -> (Vec<usize>, Vec<&str>) {
        self.meta
            .iter()
            .enumerate()
            .filter_map(|(i, m)| m.as_ref().map(|(label, _)| (i, label.as_str())))
            .unzip()
    }

    /// Moves the highlight, picks or closes by a key press. Whether the list
    /// used the key up.
    fn key_pressed(
        &mut self,
        state: &mut DropdownListState,
        content: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        shell: &mut Shell<'_, Message>,
    ) -> bool {
        let Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modified_key,
            modifiers,
            ..
        }) = event
        else {
            return false;
        };
        match key.as_ref() {
            keyboard::Key::Named(Named::ArrowDown) => {
                if let Some(next) = self.next_selectable(state.highlighted) {
                    self.highlight(state, content, next, layout, renderer);
                }
                mark_dropdown_arrow_captured();
                shell.capture_event();
                shell.request_redraw();
                return true;
            }
            keyboard::Key::Named(Named::ArrowUp) => {
                if let Some(prev) = self.prev_selectable(state.highlighted) {
                    self.highlight(state, content, prev, layout, renderer);
                }
                mark_dropdown_arrow_captured();
                shell.capture_event();
                shell.request_redraw();
                return true;
            }
            keyboard::Key::Named(Named::Home) if self.query.is_none() => {
                if let Some(first) = self.first_selectable() {
                    self.highlight(state, content, first, layout, renderer);
                }
                mark_dropdown_arrow_captured();
                shell.capture_event();
                shell.request_redraw();
                return true;
            }
            keyboard::Key::Named(Named::End) if self.query.is_none() => {
                if let Some(last) = self.last_selectable() {
                    self.highlight(state, content, last, layout, renderer);
                }
                mark_dropdown_arrow_captured();
                shell.capture_event();
                shell.request_redraw();
                return true;
            }
            keyboard::Key::Named(Named::Enter) => {
                if let Some(idx) = state.highlighted {
                    let message = if let Some(window) = &self.window {
                        (idx < window.count).then(|| (window.select)(idx))
                    } else {
                        self.meta
                            .get(idx)
                            .and_then(Option::as_ref)
                            .map(|(_, msg)| msg.clone())
                    };
                    if let Some(message) = message {
                        shell.publish(message);
                        shell.capture_event();
                        shell.request_redraw();
                        return true;
                    }
                }
            }
            keyboard::Key::Named(Named::Escape) => {
                if let Some(msg) = &self.on_escape {
                    shell.publish(msg.clone());
                }
                mark_dropdown_escape_captured();
                shell.capture_event();
                shell.request_redraw();
                return true;
            }
            keyboard::Key::Named(Named::Backspace) if self.query.is_none() => {
                let (selectable_indices, labels) = self.selectable_labels();
                let cur_pos = state
                    .highlighted
                    .and_then(|h| selectable_indices.iter().position(|&i| i == h));
                let matched_pos = state.type_ahead.backspace(Instant::now(), cur_pos, labels);
                if let Some(matched_pos) = matched_pos {
                    if let Some(&row_idx) = selectable_indices.get(matched_pos) {
                        self.highlight(state, content, row_idx, layout, renderer);
                    }
                }
                shell.capture_event();
                shell.request_redraw();
                return true;
            }
            _ if self.query.is_none()
                && !modifiers.control()
                && !modifiers.alt()
                && !modifiers.logo() =>
            {
                let ch = match modified_key.as_ref() {
                    keyboard::Key::Character(s) => s.chars().next(),
                    keyboard::Key::Named(Named::Space) => {
                        (!state.type_ahead.buffer().is_empty()).then_some(' ')
                    }
                    _ => None,
                };
                if let Some(ch) = ch {
                    if !ch.is_control() {
                        let (selectable_indices, labels) = self.selectable_labels();
                        let cur_pos = state
                            .highlighted
                            .and_then(|h| selectable_indices.iter().position(|&i| i == h));
                        let matched_pos =
                            state
                                .type_ahead
                                .push_char(ch, Instant::now(), cur_pos, labels);
                        if let Some(matched_pos) = matched_pos {
                            if let Some(&row_idx) = selectable_indices.get(matched_pos) {
                                self.highlight(state, content, row_idx, layout, renderer);
                            }
                        }
                        shell.capture_event();
                        shell.request_redraw();
                        return true;
                    }
                }
            }
            _ => {}
        }
        false
    }
}

impl<'a, Message: Clone + 'a> Widget<Message, Theme, iced::Renderer> for DropdownList<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<DropdownListState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(DropdownListState::default())
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.scrollable));
    }

    fn size(&self) -> Size<Length> {
        self.scrollable.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<DropdownListState>();
        self.sync_state(state);
        self.scrollable
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.scrollable
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<DropdownListState>();
        self.sync_state(state);
        self.scroll_highlighted_into_view(state, &mut tree.children[0], layout, renderer);

        if self.key_pressed(
            state,
            &mut tree.children[0],
            event,
            layout,
            renderer,
            shell,
        ) {
            return;
        }

        self.scrollable.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            shell,
            viewport,
        );

        // Sync back any mouse-hover highlight changes recorded by `DropdownListInner`.
        if self.shared.highlighted.get() != state.highlighted
            || self.shared.keyboard_active.get() != state.keyboard_active
        {
            state.highlighted = self.shared.highlighted.get();
            state.keyboard_active = self.shared.keyboard_active.get();
            state.last_scrolled = state.highlighted;
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.scrollable.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.scrollable.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.scrollable.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: Clone + 'a> From<DropdownList<'a, Message>> for Element<'a, Message> {
    fn from(list: DropdownList<'a, Message>) -> Self {
        Element::new(list)
    }
}

struct DropdownListInner<'a, Message> {
    children: Vec<Element<'a, Message>>,
    selectable: Vec<bool>,
    first: usize,
    keys: Option<Vec<&'a str>>,
    shared: Rc<SharedHighlight>,
    spacing: f32,
    padding: Padding,
    width: Length,
}

impl<'a, Message> Widget<Message, Theme, iced::Renderer> for DropdownListInner<'a, Message> {
    fn tag(&self) -> tree::Tag {
        if self.keys.is_some() {
            tree::Tag::of::<RowKeys>()
        } else {
            tree::Tag::stateless()
        }
    }

    fn state(&self) -> tree::State {
        self.keys.as_ref().map_or(tree::State::None, |keys| {
            RowKeys::state(keys.iter().copied())
        })
    }

    fn diff(&mut self, tree: &mut Tree) {
        if let Some(keys) = &self.keys {
            RowKeys::reconcile(tree, keys.iter().copied());
        }
        tree.diff_children(&mut self.children);
    }

    fn size(&self) -> Size<Length> {
        Size {
            width: self.width,
            height: Length::Shrink,
        }
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::flex::resolve(
            layout::flex::Axis::Vertical,
            renderer,
            limits,
            self.width,
            Length::Shrink,
            self.padding,
            self.spacing,
            alignment::Alignment::Start,
            &mut self.children,
            &mut tree.children,
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            self.children
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
                .for_each(|((child, state), layout)| {
                    child
                        .as_widget_mut()
                        .operate(state, layout, renderer, operation);
                });
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Event::Mouse(mouse::Event::CursorMoved { .. }) = event {
            if cursor.is_over(layout.bounds()) {
                for (idx, row_layout) in layout.children().enumerate() {
                    if self.selectable.get(idx).copied().unwrap_or(false)
                        && cursor.is_over(row_layout.bounds())
                    {
                        let idx = self.first + idx;
                        if self.shared.highlighted.get() != Some(idx)
                            || self.shared.keyboard_active.get()
                        {
                            self.shared.highlighted.set(Some(idx));
                            self.shared.keyboard_active.set(false);
                            shell.request_redraw();
                        }
                        break;
                    }
                }
            }
        }

        let is_redraw = matches!(event, Event::Window(window::Event::RedrawRequested(_)));
        let highlighted = self.shared.highlighted.get();
        let keyboard_active = self.shared.keyboard_active.get();

        for (idx, ((child, child_tree), row_layout)) in self
            .children
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .enumerate()
        {
            let row_cursor = if is_redraw && highlighted == Some(self.first + idx) {
                let b = row_layout.bounds();
                // Place the synthetic hover cursor near the right side of the row so that
                // multi-button rows (such as the Ribbon layer dropdown where the layer-select
                // button fills the right side after the icon toggles) highlight their main
                // select button, while full-width row buttons highlight across the whole row.
                let x = (b.x + b.width - 10.0).max(b.x + 1.0);
                mouse::Cursor::Available(Point::new(x, b.center_y()))
            } else if is_redraw && keyboard_active {
                mouse::Cursor::Unavailable
            } else {
                cursor
            };

            child.as_widget_mut().update(
                child_tree, event, row_layout, row_cursor, renderer, shell, viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((child, state), layout)| {
                child
                    .as_widget()
                    .mouse_interaction(state, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if let Some(clipped_viewport) = layout.bounds().intersection(viewport) {
            for ((child, state), layout) in self
                .children
                .iter()
                .zip(&tree.children)
                .zip(layout.children())
            {
                child.as_widget().draw(
                    state,
                    renderer,
                    theme,
                    style,
                    layout,
                    cursor,
                    &clipped_viewport,
                );
            }
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        // The tooltip of the row under the pointer; a row the keys chose, or
        // the current one of a list just opened, has none.
        if self.shared.keyboard_active.get() {
            return None;
        }
        iced::advanced::graphics::core::overlay::from_children(
            &mut self.children,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "dropdown_list_focus_tests.rs"]
mod dropdown_list_focus_tests;
