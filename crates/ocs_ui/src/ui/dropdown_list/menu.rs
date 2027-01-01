use super::*;
pub use iced::overlay::menu::{default, Catalog, Style, StyleFn};

/// Local state of a dropdown [`Menu`].
#[derive(Debug)]
pub struct State {
    tree: Tree,
    pub(super) last_scrolled_option: Option<usize>,
    pub(super) type_ahead: TypeAhead,
}

impl State {
    pub fn new() -> Self {
        Self {
            tree: Tree::empty(),
            last_scrolled_option: None,
            type_ahead: TypeAhead::new(),
        }
    }
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

/// A list of selectable options with keyboard navigation, auto-scrolling, and type-ahead.
pub struct Menu<'a, 'b, T, Message, Theme = iced::Theme, Renderer = iced::Renderer>
where
    Theme: Catalog,
    Renderer: text::Renderer,
    'b: 'a,
{
    state: &'a mut State,
    options: &'a [T],
    hovered_option: &'a mut Option<usize>,
    to_string: &'a dyn Fn(&T) -> String,
    swatch: Option<&'a super::Swatch<'a, T>>,
    on_selected: Box<dyn FnMut(T) -> Message + 'a>,
    on_option_hovered: Option<&'a dyn Fn(T) -> Message>,
    on_escape: Option<Box<dyn FnMut() -> Option<Message> + 'a>>,
    keyboard_enabled: bool,
    width: f32,
    padding: Padding,
    text_size: Option<Pixels>,
    line_height: text::LineHeight,
    shaping: text::Shaping,
    ellipsis: text::Ellipsis,
    font: Option<Renderer::Font>,
    class: &'a <Theme as Catalog>::Class<'b>,
}

impl<'a, 'b, T, Message, Theme, Renderer> Menu<'a, 'b, T, Message, Theme, Renderer>
where
    T: Clone,
    Message: 'a,
    Theme: Catalog + 'a,
    Renderer: text::Renderer + 'a,
    'b: 'a,
{
    pub fn new(
        state: &'a mut State,
        options: &'a [T],
        hovered_option: &'a mut Option<usize>,
        to_string: &'a dyn Fn(&T) -> String,
        on_selected: impl FnMut(T) -> Message + 'a,
        on_option_hovered: Option<&'a dyn Fn(T) -> Message>,
        class: &'a <Theme as Catalog>::Class<'b>,
    ) -> Self {
        Self {
            state,
            options,
            hovered_option,
            to_string,
            swatch: None,
            on_selected: Box::new(on_selected),
            on_option_hovered,
            on_escape: None,
            keyboard_enabled: false,
            width: 0.0,
            padding: Padding::ZERO,
            text_size: None,
            line_height: text::LineHeight::default(),
            shaping: text::Shaping::default(),
            ellipsis: text::Ellipsis::default(),
            font: None,
            class,
        }
    }

    pub fn keyboard_navigation(
        mut self,
        on_escape: impl FnMut() -> Option<Message> + 'a,
    ) -> Self {
        self.keyboard_enabled = true;
        self.on_escape = Some(Box::new(on_escape));
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub fn swatch(mut self, swatch: &'a super::Swatch<'a, T>) -> Self {
        self.swatch = Some(swatch);
        self
    }

    pub fn padding<P: Into<Padding>>(mut self, padding: P) -> Self {
        self.padding = padding.into();
        self
    }

    pub fn text_size(mut self, text_size: impl Into<Pixels>) -> Self {
        self.text_size = Some(text_size.into());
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

    pub fn overlay(
        self,
        position: Point,
        viewport: Rectangle,
        target_height: f32,
        menu_height: Length,
    ) -> overlay::Element<'a, Message, Theme, Renderer> {
        overlay::Element::new(Box::new(MenuOverlay::new(
            position,
            viewport,
            self,
            target_height,
            menu_height,
        )))
    }
}

struct MenuOverlay<'a, 'b, Message, Theme, Renderer>
where
    Theme: Catalog,
    Renderer: text::Renderer,
{
    position: Point,
    viewport: Rectangle,
    tree: &'a mut Tree,
    list: Scrollable<'a, Message, Theme, Renderer>,
    hovered_option: Rc<Cell<Option<usize>>>,
    last_scrolled_option: &'a mut Option<usize>,
    option_count: usize,
    padding: Padding,
    text_size: Option<Pixels>,
    line_height: text::LineHeight,
    width: f32,
    target_height: f32,
    class: &'a <Theme as Catalog>::Class<'b>,
}

impl<'a, 'b, Message, Theme, Renderer> MenuOverlay<'a, 'b, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: Catalog + scrollable::Catalog + 'a,
    Renderer: text::Renderer + 'a,
    'b: 'a,
{
    pub fn new<T>(
        position: Point,
        viewport: Rectangle,
        menu: Menu<'a, 'b, T, Message, Theme, Renderer>,
        target_height: f32,
        menu_height: Length,
    ) -> Self
    where
        T: Clone,
    {
        let Menu {
            state,
            options,
            hovered_option,
            to_string,
            swatch,
            on_selected,
            on_option_hovered,
            on_escape,
            keyboard_enabled,
            width,
            padding,
            font,
            text_size,
            line_height,
            shaping,
            ellipsis,
            class,
        } = menu;

        let option_count = options.len();
        let shared_hover = Rc::new(Cell::new(*hovered_option));
        let last_scrolled_cell = Rc::new(Cell::new(state.last_scrolled_option));

        let mut list = Scrollable::new(List {
            options,
            hovered_option,
            shared_hover: Rc::clone(&shared_hover),
            last_scrolled_cell: Rc::clone(&last_scrolled_cell),
            type_ahead: &mut state.type_ahead,
            to_string,
            swatch,
            on_selected,
            on_option_hovered,
            on_escape,
            keyboard_enabled,
            font,
            text_size,
            line_height,
            shaping,
            ellipsis,
            padding,
            class,
        })
        .height(menu_height);

        state.tree.diff(&mut list as &mut dyn Widget<_, _, _>);

        Self {
            position,
            viewport,
            tree: &mut state.tree,
            list,
            hovered_option: shared_hover,
            last_scrolled_option: &mut state.last_scrolled_option,
            option_count,
            padding,
            text_size,
            line_height,
            width,
            target_height,
            class,
        }
    }

    fn sync_scroll(&mut self, layout: Layout<'_>, renderer: &Renderer)
    where
        Renderer: iced::advanced::Renderer,
    {
        let current = self.hovered_option.get();
        if current != *self.last_scrolled_option {
            *self.last_scrolled_option = current;
            if let Some(idx) = current {
                if idx < self.option_count {
                    let text_size = self.text_size.unwrap_or_else(|| renderer.default_size());
                    let option_height =
                        f32::from(self.line_height.to_absolute(text_size)) + self.padding.y();
                    let row_top = option_height * idx as f32;
                    let row_bottom = row_top + option_height;
                    ensure_scrollable_row_visible(
                        &mut self.list,
                        self.tree,
                        layout,
                        renderer,
                        row_top,
                        row_bottom,
                    );
                }
            }
        }
    }
}

impl<'a, 'b, Message, Theme, Renderer> Overlay<Message, Theme, Renderer>
    for MenuOverlay<'a, 'b, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: Catalog + 'a,
    Renderer: text::Renderer + iced::advanced::Renderer + 'a,
    'b: 'a,
{
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        let space_below = bounds.height - (self.position.y + self.target_height);
        let space_above = self.position.y;

        let limits = layout::Limits::new(
            Size::ZERO,
            Size::new(
                bounds.width - self.position.x,
                if space_below > space_above {
                    space_below
                } else {
                    space_above
                },
            ),
        )
        .width(self.width);

        let node = self.list.layout(self.tree, renderer, &limits);
        let size = node.size();

        node.move_to(if space_below > space_above {
            self.position + Vector::new(0.0, self.target_height)
        } else {
            self.position - Vector::new(0.0, size.height)
        })
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
    ) {
        self.sync_scroll(layout, renderer);

        let bounds = layout.bounds();
        let prev_scrolled = *self.last_scrolled_option;
        self.list
            .update(self.tree, event, layout, cursor, renderer, shell, &bounds);

        // If List::update changed hovered_option via keyboard or mouse, update scroll.
        if self.hovered_option.get() != prev_scrolled {
            self.sync_scroll(layout, renderer);
        }
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.list
            .mouse_interaction(self.tree, layout, cursor, &self.viewport, renderer)
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        defaults: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let bounds = layout.bounds();
        let style = Catalog::style(theme, self.class);

        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: style.border,
                shadow: style.shadow,
                ..renderer::Quad::default()
            },
            style.background,
        );

        self.list.draw(
            self.tree, renderer, theme, defaults, layout, cursor, &bounds,
        );
    }
}

struct List<'a, 'b, T, Message, Theme, Renderer>
where
    Theme: Catalog,
    Renderer: text::Renderer,
{
    options: &'a [T],
    hovered_option: &'a mut Option<usize>,
    shared_hover: Rc<Cell<Option<usize>>>,
    last_scrolled_cell: Rc<Cell<Option<usize>>>,
    type_ahead: &'a mut TypeAhead,
    to_string: &'a dyn Fn(&T) -> String,
    swatch: Option<&'a super::Swatch<'a, T>>,
    on_selected: Box<dyn FnMut(T) -> Message + 'a>,
    on_option_hovered: Option<&'a dyn Fn(T) -> Message>,
    on_escape: Option<Box<dyn FnMut() -> Option<Message> + 'a>>,
    keyboard_enabled: bool,
    padding: Padding,
    text_size: Option<Pixels>,
    line_height: text::LineHeight,
    shaping: text::Shaping,
    ellipsis: text::Ellipsis,
    font: Option<Renderer::Font>,
    class: &'a <Theme as Catalog>::Class<'b>,
}

struct ListState {
    is_hovered: Option<bool>,
}

impl<T, Message, Theme, Renderer> List<'_, '_, T, Message, Theme, Renderer>
where
    T: Clone,
    Theme: Catalog,
    Renderer: text::Renderer,
{
    /// Highlights an option by the keyboard, and tells of it.
    fn hover(&mut self, index: usize, shell: &mut Shell<'_, Message>) {
        *self.hovered_option = Some(index);
        self.shared_hover.set(Some(index));
        if let Some(on_option_hovered) = self.on_option_hovered {
            if let Some(option) = self.options.get(index) {
                shell.publish(on_option_hovered(option.clone()));
            }
        }
    }

    /// Moves the highlight, picks or closes by a key press.
    fn key_pressed(
        &mut self,
        key: &keyboard::Key,
        modified_key: &keyboard::Key,
        modifiers: keyboard::Modifiers,
        shell: &mut Shell<'_, Message>,
    ) {
        let len = self.options.len();
        match key.as_ref() {
            keyboard::Key::Named(Named::ArrowDown) => {
                if len > 0 {
                    let next = match *self.hovered_option {
                        Some(i) if i + 1 < len => i + 1,
                        _ => 0,
                    };
                    self.hover(next, shell);
                }
                mark_dropdown_arrow_captured();
                shell.capture_event();
                shell.request_redraw();
            }
            keyboard::Key::Named(Named::ArrowUp) => {
                if len > 0 {
                    let prev = match *self.hovered_option {
                        Some(0) | None => len - 1,
                        Some(i) => i - 1,
                    };
                    self.hover(prev, shell);
                }
                mark_dropdown_arrow_captured();
                shell.capture_event();
                shell.request_redraw();
            }
            keyboard::Key::Named(Named::Home) => {
                if len > 0 {
                    *self.hovered_option = Some(0);
                    self.shared_hover.set(Some(0));
                }
                mark_dropdown_arrow_captured();
                shell.capture_event();
                shell.request_redraw();
            }
            keyboard::Key::Named(Named::End) => {
                if len > 0 {
                    *self.hovered_option = Some(len - 1);
                    self.shared_hover.set(Some(len - 1));
                }
                mark_dropdown_arrow_captured();
                shell.capture_event();
                shell.request_redraw();
            }
            keyboard::Key::Named(Named::PageDown) => {
                if len > 0 {
                    let next = self.hovered_option.map_or(0, |i| (i + 8).min(len - 1));
                    *self.hovered_option = Some(next);
                    self.shared_hover.set(Some(next));
                }
                mark_dropdown_arrow_captured();
                shell.capture_event();
                shell.request_redraw();
            }
            keyboard::Key::Named(Named::PageUp) => {
                if len > 0 {
                    let prev = self.hovered_option.map_or(0, |i| i.saturating_sub(8));
                    *self.hovered_option = Some(prev);
                    self.shared_hover.set(Some(prev));
                }
                mark_dropdown_arrow_captured();
                shell.capture_event();
                shell.request_redraw();
            }
            keyboard::Key::Named(Named::Enter) => {
                if let Some(index) = *self.hovered_option {
                    if let Some(option) = self.options.get(index) {
                        shell.publish((self.on_selected)(option.clone()));
                    }
                }
                shell.capture_event();
                shell.request_redraw();
            }
            keyboard::Key::Named(Named::Escape) => {
                if let Some(on_escape) = &mut self.on_escape {
                    if let Some(msg) = on_escape() {
                        shell.publish(msg);
                    }
                }
                mark_dropdown_escape_captured();
                shell.capture_event();
                shell.request_redraw();
            }
            keyboard::Key::Named(Named::Backspace) => {
                let labels: Vec<String> = self.options.iter().map(self.to_string).collect();
                if let Some(matched) = self.type_ahead.backspace(
                    Instant::now(),
                    *self.hovered_option,
                    labels.iter().map(String::as_str),
                ) {
                    self.hover(matched, shell);
                }
                shell.capture_event();
                shell.request_redraw();
            }
            _ => {
                if !modifiers.control() && !modifiers.alt() && !modifiers.logo() {
                    let ch = match modified_key.as_ref() {
                        keyboard::Key::Character(s) => s.chars().next(),
                        keyboard::Key::Named(Named::Space) => {
                            (!self.type_ahead.buffer().is_empty()).then_some(' ')
                        }
                        _ => None,
                    };
                    if let Some(ch) = ch {
                        if !ch.is_control() {
                            let labels: Vec<String> =
                                self.options.iter().map(self.to_string).collect();
                            if let Some(matched) = self.type_ahead.push_char(
                                ch,
                                Instant::now(),
                                *self.hovered_option,
                                labels.iter().map(String::as_str),
                            ) {
                                self.hover(matched, shell);
                            }
                            shell.capture_event();
                            shell.request_redraw();
                        }
                    }
                }
            }
        }
    }
}

impl<T, Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for List<'_, '_, T, Message, Theme, Renderer>
where
    T: Clone,
    Theme: Catalog,
    Renderer: text::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Option<bool>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(ListState { is_hovered: None })
    }

    fn size(&self) -> Size<Length> {
        Size {
            width: Length::Fill,
            height: Length::Shrink,
        }
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let text_size = self.text_size.unwrap_or_else(|| renderer.default_size());
        let text_line_height = self.line_height.to_absolute(text_size);

        let size = {
            let intrinsic = Size::new(
                0.0,
                (f32::from(text_line_height) + self.padding.y()) * self.options.len() as f32,
            );

            limits.resolve(Length::Fill, Length::Shrink, intrinsic)
        };

        layout::Node::new(size)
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
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if cursor.is_over(layout.bounds()) {
                    if let Some(index) = *self.hovered_option {
                        if let Some(option) = self.options.get(index) {
                            shell.publish((self.on_selected)(option.clone()));
                            shell.capture_event();
                        }
                    }
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(cursor_position) = cursor.position_in(layout.bounds()) {
                    let text_size = self.text_size.unwrap_or_else(|| renderer.default_size());
                    let option_height =
                        f32::from(self.line_height.to_absolute(text_size)) + self.padding.y();

                    let new_hovered_option = (cursor_position.y / option_height) as usize;
                    if new_hovered_option < self.options.len() {
                        if *self.hovered_option != Some(new_hovered_option) {
                            if let Some(option) = self.options.get(new_hovered_option) {
                                if let Some(on_option_hovered) = self.on_option_hovered {
                                    shell.publish(on_option_hovered(option.clone()));
                                }
                                shell.request_redraw();
                            }
                        }

                        *self.hovered_option = Some(new_hovered_option);
                        // Do not auto-scroll on mouse hover.
                        self.last_scrolled_cell.set(Some(new_hovered_option));
                        self.shared_hover.set(Some(new_hovered_option));
                    }
                }
            }
            // Only the browser sends a tap as the finger alone; elsewhere
            // its mouse press above already picked the option.
            #[cfg(target_arch = "wasm32")]
            Event::Touch(touch::Event::FingerPressed { .. }) => {
                if let Some(cursor_position) = cursor.position_in(layout.bounds()) {
                    let text_size = self.text_size.unwrap_or_else(|| renderer.default_size());
                    let option_height =
                        f32::from(self.line_height.to_absolute(text_size)) + self.padding.y();

                    *self.hovered_option = Some((cursor_position.y / option_height) as usize);
                    self.shared_hover.set(*self.hovered_option);

                    if let Some(index) = *self.hovered_option {
                        if let Some(option) = self.options.get(index) {
                            shell.publish((self.on_selected)(option.clone()));
                            shell.capture_event();
                        }
                    }
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modified_key,
                modifiers,
                ..
            }) if self.keyboard_enabled => {
                self.key_pressed(key, modified_key, *modifiers, shell);
            }
            _ => {}
        }

        let state = tree.state.downcast_mut::<ListState>();

        if let Event::Window(window::Event::RedrawRequested(_now)) = event {
            state.is_hovered = Some(cursor.is_over(layout.bounds()));
        } else if state
            .is_hovered
            .is_some_and(|is_hovered| is_hovered != cursor.is_over(layout.bounds()))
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
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let style = Catalog::style(theme, self.class);
        let bounds = layout.bounds();

        let text_size = self.text_size.unwrap_or_else(|| renderer.default_size());
        let option_height =
            f32::from(self.line_height.to_absolute(text_size)) + self.padding.y();

        let offset = (viewport.y - bounds.y).max(0.0);
        let start = (offset / option_height) as usize;
        let end = ((offset + viewport.height) / option_height).ceil() as usize;

        let visible_options =
            &self.options[start.min(self.options.len())..end.min(self.options.len())];

        for (i, option) in visible_options.iter().enumerate() {
            let i = start + i;
            let is_selected = *self.hovered_option == Some(i);

            let bounds = Rectangle {
                x: bounds.x,
                y: bounds.y + (option_height * i as f32),
                width: bounds.width,
                height: option_height,
            };

            if is_selected {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: bounds.x + style.border.width,
                            width: bounds.width - style.border.width * 2.0,
                            ..bounds
                        },
                        border: border::rounded(style.border.radius),
                        ..renderer::Quad::default()
                    },
                    style.selected_background,
                );
            }

            let swatch_offset = super::swatch_offset(self.swatch.is_some());
            renderer.fill_text(
                Text {
                    content: (self.to_string)(option),
                    bounds: Size::new(
                        bounds.width - self.padding.x() - swatch_offset,
                        bounds.height,
                    ),
                    size: text_size,
                    line_height: self.line_height,
                    font: self.font.unwrap_or_else(|| renderer.default_font()),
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
                if is_selected {
                    style.selected_text_color
                } else {
                    style.text_color
                },
                *viewport,
            );
            if let Some(swatch) = self.swatch {
                draw_swatch(
                    renderer,
                    bounds.x + self.padding.left,
                    bounds.center_y(),
                    swatch(option),
                );
            }
        }
    }
}

impl<'a, 'b, T, Message, Theme, Renderer> From<List<'a, 'b, T, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    T: Clone,
    Message: 'a,
    Theme: 'a + Catalog,
    Renderer: 'a + text::Renderer,
    'b: 'a,
{
    fn from(list: List<'a, 'b, T, Message, Theme, Renderer>) -> Self {
        Element::new(list)
    }
}
