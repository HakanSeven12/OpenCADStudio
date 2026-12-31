pub use super::ComboBoxCatalog as Catalog;
use super::*;

pub fn combo_box<'a, T, Message, Theme, Renderer>(
    state: &'a State<T>,
    placeholder: &str,
    selection: Option<&T>,
    on_selected: impl Fn(T) -> Message + 'a,
) -> ComboBox<'a, T, Message, Theme, Renderer>
where
    T: std::fmt::Display + Clone,
    Theme: Catalog,
    Renderer: text::Renderer,
{
    ComboBox::new(state, placeholder, selection, on_selected)
}

pub struct ComboBox<'a, T, Message, Theme = iced::Theme, Renderer = iced::Renderer>
where
    Theme: Catalog,
    Renderer: text::Renderer,
{
    state: &'a State<T>,
    text_input: TextInput<'a, TextInputEvent, Theme, Renderer>,
    font: Option<Renderer::Font>,
    selection_str: String,
    selection: text_input::Value,
    on_selected: Box<dyn Fn(T) -> Message + 'a>,
    on_option_hovered: Option<Box<dyn Fn(T) -> Message + 'a>>,
    on_open: Option<Message>,
    on_close: Option<Message>,
    on_input: Option<Box<dyn Fn(String) -> Message + 'a>>,
    padding: Padding,
    size: Option<f32>,
    shaping: text::Shaping,
    ellipsis: text::Ellipsis,
    menu_class: <Theme as menu::Catalog>::Class<'a>,
    menu_height: Length,
}

impl<'a, T, Message, Theme, Renderer> ComboBox<'a, T, Message, Theme, Renderer>
where
    T: std::fmt::Display + Clone,
    Theme: Catalog,
    Renderer: text::Renderer,
{
    pub fn new(
        state: &'a State<T>,
        placeholder: &str,
        selection: Option<&T>,
        on_selected: impl Fn(T) -> Message + 'a,
    ) -> Self {
        let selection_str = selection.map(T::to_string).unwrap_or_default();
        // The field empties while the list is open, for typing. Until
        // then it goes on naming the current value.
        let placeholder = if selection_str.is_empty() {
            placeholder
        } else {
            &selection_str
        };
        let text_input = TextInput::new(placeholder, &state.value())
            .on_input(TextInputEvent::TextChanged)
            .class(Theme::default_input());

        Self {
            state,
            text_input,
            font: None,
            selection: text_input::Value::new(&selection_str),
            selection_str,
            on_selected: Box::new(on_selected),
            on_option_hovered: None,
            on_input: None,
            on_open: None,
            on_close: None,
            padding: text_input::DEFAULT_PADDING,
            size: None,
            shaping: text::Shaping::default(),
            ellipsis: text::Ellipsis::End,
            menu_class: <Theme as Catalog>::default_menu(),
            menu_height: Length::Shrink,
        }
    }

    pub fn on_input(mut self, on_input: impl Fn(String) -> Message + 'a) -> Self {
        self.on_input = Some(Box::new(on_input));
        self
    }

    pub fn on_option_hovered(mut self, on_option_hovered: impl Fn(T) -> Message + 'a) -> Self {
        self.on_option_hovered = Some(Box::new(on_option_hovered));
        self
    }

    pub fn on_open(mut self, message: Message) -> Self {
        self.on_open = Some(message);
        self
    }

    pub fn on_close(mut self, message: Message) -> Self {
        self.on_close = Some(message);
        self
    }

    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self.text_input = self.text_input.padding(self.padding);
        self
    }

    pub fn font(mut self, font: Renderer::Font) -> Self {
        self.text_input = self.text_input.font(font);
        self.font = Some(font);
        self
    }

    pub fn icon(mut self, icon: text_input::Icon<Renderer::Font>) -> Self {
        self.text_input = self.text_input.icon(icon);
        self
    }

    pub fn size(mut self, size: impl Into<Pixels>) -> Self {
        let size = size.into();
        self.text_input = self.text_input.size(size);
        self.size = Some(size.0);
        self
    }

    pub fn line_height(self, line_height: impl Into<text::LineHeight>) -> Self {
        Self {
            text_input: self.text_input.line_height(line_height),
            ..self
        }
    }

    pub fn width(self, width: impl Into<Length>) -> Self {
        Self {
            text_input: self.text_input.width(width),
            ..self
        }
    }

    pub fn menu_height(mut self, menu_height: impl Into<Length>) -> Self {
        self.menu_height = menu_height.into();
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

    #[must_use]
    pub fn input_style(
        mut self,
        style: impl Fn(&Theme, text_input::Status) -> text_input::Style + 'a,
    ) -> Self
    where
        <Theme as text_input::Catalog>::Class<'a>: From<text_input::StyleFn<'a, Theme>>,
    {
        self.text_input = self.text_input.style(style);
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
    pub fn input_class(
        mut self,
        class: impl Into<<Theme as text_input::Catalog>::Class<'a>>,
    ) -> Self {
        self.text_input = self.text_input.class(class);
        self
    }

    #[must_use]
    pub fn menu_class(mut self, class: impl Into<<Theme as menu::Catalog>::Class<'a>>) -> Self {
        self.menu_class = class.into();
        self
    }
}

#[derive(Debug, Clone)]
pub struct State<T> {
    options: Vec<T>,
    inner: RefCell<Inner<T>>,
}

#[derive(Debug, Clone)]
struct Inner<T> {
    value: String,
    option_matchers: Vec<String>,
    filtered_options: Filtered<T>,
}

#[derive(Debug, Clone)]
struct Filtered<T> {
    options: Vec<T>,
    updated: Instant,
}

impl<T> State<T>
where
    T: Display + Clone,
{
    pub fn new(options: Vec<T>) -> Self {
        Self::with_selection(options, None)
    }

    pub fn with_selection(options: Vec<T>, selection: Option<&T>) -> Self {
        let value = selection.map(T::to_string).unwrap_or_default();
        let option_matchers = build_matchers(&options);
        let filtered_options = Filtered::new(
            search(&options, &option_matchers, &value)
                .cloned()
                .collect(),
        );

        Self {
            options,
            inner: RefCell::new(Inner {
                value,
                option_matchers,
                filtered_options,
            }),
        }
    }

    pub fn options(&self) -> &[T] {
        &self.options
    }

    pub fn push(&mut self, new_option: T) {
        let mut inner = self.inner.borrow_mut();

        inner.option_matchers.push(build_matcher(&new_option));
        self.options.push(new_option);

        inner.filtered_options = Filtered::new(
            search(&self.options, &inner.option_matchers, &inner.value)
                .cloned()
                .collect(),
        );
    }

    pub fn into_options(self) -> Vec<T> {
        self.options
    }

    fn value(&self) -> String {
        self.inner.borrow().value.clone()
    }

    fn with_inner<O>(&self, f: impl FnOnce(&Inner<T>) -> O) -> O {
        let inner = self.inner.borrow();
        f(&inner)
    }

    fn with_inner_mut(&self, f: impl FnOnce(&mut Inner<T>)) {
        let mut inner = self.inner.borrow_mut();
        f(&mut inner);
    }

    fn sync_filtered_options(&self, options: &mut Filtered<T>) {
        self.inner.borrow().filtered_options.sync(options);
    }
}

impl<T> Default for State<T>
where
    T: Display + Clone,
{
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl<T> Filtered<T>
where
    T: Clone,
{
    fn new(options: Vec<T>) -> Self {
        Self {
            options,
            updated: Instant::now(),
        }
    }

    fn empty() -> Self {
        Self {
            options: vec![],
            updated: Instant::now(),
        }
    }

    fn update(&mut self, options: Vec<T>) {
        self.options = options;
        self.updated = Instant::now();
    }

    fn sync(&self, other: &mut Filtered<T>) {
        if other.updated != self.updated {
            *other = self.clone();
        }
    }
}

struct ComboBoxMenu<T> {
    menu: menu::State,
    hovered_option: Option<usize>,
    new_selection: Option<T>,
    filtered_options: Filtered<T>,
}

#[derive(Debug, Clone)]
enum TextInputEvent {
    TextChanged(String),
}

impl<T, Message, Theme, Renderer> ComboBox<'_, T, Message, Theme, Renderer>
where
    T: Display + Clone,
    Theme: Catalog,
    Renderer: text::Renderer,
{
    /// The list opens with all its options.
    fn opened(&self, menu: &mut ComboBoxMenu<T>) {
        // When opening the ComboBox, highlight the currently selected item
        // (or first option) and scroll it into view.
        self.state.with_inner_mut(|state| {
            state.value.clear();
            state.filtered_options.update(self.state.options.clone());
            menu.hovered_option = state
                .filtered_options
                .options
                .iter()
                .position(|opt| opt.to_string() == self.selection_str)
                .or_else(|| (!state.filtered_options.options.is_empty()).then_some(0));
            menu.menu.last_scrolled_option = None;
        });
    }

    /// Filters the options by the text typed in the field.
    fn text_changed(
        &self,
        menu: &mut ComboBoxMenu<T>,
        new_value: String,
        shell: &mut Shell<'_, Message>,
    ) {
        if let Some(on_input) = &self.on_input {
            shell.publish((on_input)(new_value.clone()));
        }

        self.state.with_inner_mut(|state| {
            menu.hovered_option = Some(0);
            menu.menu.last_scrolled_option = None;
            state.value = new_value;

            state.filtered_options.update(
                search(&self.state.options, &state.option_matchers, &state.value)
                    .cloned()
                    .collect(),
            );
        });
        shell.invalidate_layout();
        shell.request_redraw();
    }
}

/// Whether the text field, whose tree this is, has the keyboard.
fn has_focus<P: text::Paragraph + 'static>(tree: &Tree) -> bool {
    tree.state
        .downcast_ref::<text_input::State<P>>()
        .is_focused()
}

/// Enter picks the highlighted option; the arrows and Tab move the highlight.
/// Whether a message went out.
fn menu_key<T: Clone, Message>(
    menu: &mut ComboBoxMenu<T>,
    options: &[T],
    named_key: Named,
    modifiers: keyboard::Modifiers,
    on_option_hovered: Option<&dyn Fn(T) -> Message>,
    shell: &mut Shell<'_, Message>,
) -> bool {
    let mut published = false;
    let shift_modifier = modifiers.shift();
    match (named_key, shift_modifier) {
        (key::Named::Enter, _) => {
            if let Some(index) = &menu.hovered_option {
                if let Some(option) = options.get(*index) {
                    menu.new_selection = Some(option.clone());
                }
            }

            shell.capture_event();
            shell.request_redraw();
        }
        (key::Named::ArrowUp, _) | (key::Named::Tab, true) => {
            if let Some(index) = &mut menu.hovered_option {
                if *index == 0 {
                    *index = options.len().saturating_sub(1);
                } else {
                    *index = index.saturating_sub(1);
                }
            } else {
                menu.hovered_option = Some(0);
            }
            menu.menu.last_scrolled_option = None;

            if let Some(on_option_hovered) = on_option_hovered {
                if let Some(option) = menu.hovered_option.and_then(|index| options.get(index)) {
                    shell.publish((on_option_hovered)(option.clone()));
                    published = true;
                }
            }

            mark_dropdown_arrow_captured();
            shell.capture_event();
            shell.request_redraw();
        }
        (key::Named::ArrowDown, _) | (key::Named::Tab, false) if !modifiers.shift() => {
            if let Some(index) = &mut menu.hovered_option {
                if *index >= options.len().saturating_sub(1) {
                    *index = 0;
                } else {
                    *index = index.saturating_add(1).min(options.len().saturating_sub(1));
                }
            } else {
                menu.hovered_option = Some(0);
            }
            menu.menu.last_scrolled_option = None;

            if let Some(on_option_hovered) = on_option_hovered {
                if let Some(option) = menu.hovered_option.and_then(|index| options.get(index)) {
                    shell.publish((on_option_hovered)(option.clone()));
                    published = true;
                }
            }

            mark_dropdown_arrow_captured();
            shell.capture_event();
            shell.request_redraw();
        }
        _ => {}
    }
    published
}

impl<T, Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for ComboBox<'_, T, Message, Theme, Renderer>
where
    T: Display + Clone + 'static,
    Message: Clone,
    Theme: Catalog,
    Renderer: text::Renderer,
{
    fn size(&self) -> Size<Length> {
        Widget::<TextInputEvent, Theme, Renderer>::size(&self.text_input)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let is_focused = has_focus::<Renderer::Paragraph>(&tree.children[0]);

        self.text_input.layout(
            &mut tree.children[0],
            renderer,
            limits,
            (!is_focused).then_some(&self.selection),
        )
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<ComboBoxMenu<T>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(ComboBoxMenu::<T> {
            menu: menu::State::new(),
            filtered_options: Filtered::empty(),
            hovered_option: Some(0),
            new_selection: None,
        })
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(&mut [&mut self.text_input as &mut dyn Widget<_, _, _>]);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let menu = tree.state.downcast_mut::<ComboBoxMenu<T>>();

        let started_focused = has_focus::<Renderer::Paragraph>(&tree.children[0]);
        let mut published_message_to_shell = false;

        let mut local_messages = Vec::new();
        let mut local_shell = shell.local(&mut local_messages);

        self.text_input.update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            &mut local_shell,
            viewport,
        );

        if local_shell.is_event_captured() {
            shell.capture_event();
        }

        shell.request_redraw_at(local_shell.redraw_request());
        shell.request_input_method(local_shell.input_method());
        shell.clipboard_mut().merge(local_shell.clipboard_mut());

        for message in local_messages {
            let TextInputEvent::TextChanged(new_value) = message;

            self.text_changed(menu, new_value, shell);
        }

        let is_focused = has_focus::<Renderer::Paragraph>(&tree.children[0]);

        // If Escape closed the focused ComboBox, reset its filter and mark Escape captured
        // so the parent dialog is not dismissed.
        if started_focused
            && !is_focused
            && matches!(
                event,
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(Named::Escape),
                    ..
                })
            )
        {
            self.state.with_inner_mut(|state| {
                state.value.clear();
                state.filtered_options.update(self.state.options.clone());
            });
            mark_dropdown_escape_captured();
        }

        if is_focused {
            if !started_focused {
                self.opened(menu);
            }

            self.state.with_inner(|state| {
                if !started_focused {
                    if let Some(on_option_hovered) = &mut self.on_option_hovered {
                        let hovered_option = menu.hovered_option.unwrap_or(0);

                        if let Some(option) = state.filtered_options.options.get(hovered_option)
                        {
                            shell.publish(on_option_hovered(option.clone()));
                            published_message_to_shell = true;
                        }
                    }
                }

                if let Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(named_key),
                    modifiers,
                    ..
                }) = event
                {
                    published_message_to_shell |= menu_key(
                        menu,
                        &state.filtered_options.options,
                        *named_key,
                        *modifiers,
                        self.on_option_hovered.as_deref(),
                        shell,
                    );
                }
            });
        }

        self.state.with_inner_mut(|state| {
            if let Some(selection) = menu.new_selection.take() {
                state.value = String::new();
                state.filtered_options.update(self.state.options.clone());
                menu.menu = menu::State::default();

                shell.publish((self.on_selected)(selection));
                published_message_to_shell = true;

                let mut local_messages = Vec::new();
                let mut local_shell = shell.local(&mut local_messages);
                self.text_input.update(
                    &mut tree.children[0],
                    &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                    layout,
                    mouse::Cursor::Unavailable,
                    renderer,
                    &mut local_shell,
                    viewport,
                );
                shell.request_input_method(local_shell.input_method());
            }
        });

        let is_focused = has_focus::<Renderer::Paragraph>(&tree.children[0]);

        if started_focused != is_focused {
            shell.invalidate_widgets();

            if !published_message_to_shell {
                if is_focused {
                    if let Some(on_open) = self.on_open.take() {
                        shell.publish(on_open);
                    }
                } else if let Some(on_close) = self.on_close.take() {
                    shell.publish(on_close);
                }
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.text_input
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let is_focused = has_focus::<Renderer::Paragraph>(&tree.children[0]);

        let selection = if is_focused || self.selection.is_empty() {
            None
        } else {
            Some(&self.selection)
        };

        self.text_input.draw(
            &tree.children[0],
            renderer,
            theme,
            layout,
            cursor,
            selection,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let is_focused = has_focus::<Renderer::Paragraph>(&tree.children[0]);

        if is_focused {
            let ComboBoxMenu {
                menu,
                filtered_options,
                hovered_option,
                ..
            } = tree.state.downcast_mut::<ComboBoxMenu<T>>();

            self.state.sync_filtered_options(filtered_options);

            if filtered_options.options.is_empty() {
                None
            } else {
                let bounds = layout.bounds();

                let mut menu = menu::Menu::new(
                    menu,
                    &filtered_options.options,
                    hovered_option,
                    &T::to_string,
                    |selection| {
                        self.state.with_inner_mut(|state| {
                            state.value = String::new();
                            state.filtered_options.update(self.state.options.clone());
                        });

                        tree.children[0]
                            .state
                            .downcast_mut::<text_input::State<Renderer::Paragraph>>()
                            .unfocus();

                        (self.on_selected)(selection)
                    },
                    self.on_option_hovered.as_deref(),
                    &self.menu_class,
                )
                .width(bounds.width)
                .padding(self.padding)
                .shaping(self.shaping)
                .ellipsis(self.ellipsis);

                if let Some(font) = self.font {
                    menu = menu.font(font);
                }

                if let Some(size) = self.size {
                    menu = menu.text_size(size);
                }

                Some(menu.overlay(
                    layout.position() + translation,
                    *viewport,
                    bounds.height,
                    self.menu_height,
                ))
            }
        } else {
            None
        }
    }
}

impl<'a, T, Message, Theme, Renderer> From<ComboBox<'a, T, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    T: Display + Clone + 'static,
    Message: Clone + 'a,
    Theme: Catalog + 'a,
    Renderer: text::Renderer + 'a,
{
    fn from(combo_box: ComboBox<'a, T, Message, Theme, Renderer>) -> Self {
        Self::new(combo_box)
    }
}

fn search<'a, T, A>(
    options: impl IntoIterator<Item = T> + 'a,
    option_matchers: impl IntoIterator<Item = &'a A> + 'a,
    query: &'a str,
) -> impl Iterator<Item = T> + 'a
where
    A: AsRef<str> + 'a,
{
    let query: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();

    options
        .into_iter()
        .zip(option_matchers)
        .filter_map(move |(option, matcher)| {
            if query.iter().all(|part| matcher.as_ref().contains(part)) {
                Some(option)
            } else {
                None
            }
        })
}

fn build_matchers<'a, T>(options: impl IntoIterator<Item = T> + 'a) -> Vec<String>
where
    T: Display + 'a,
{
    options.into_iter().map(build_matcher).collect()
}

fn build_matcher<T>(option: T) -> String
where
    T: Display,
{
    option.to_string().to_lowercase()
}
