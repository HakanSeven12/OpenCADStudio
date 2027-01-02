//! The command line's widgets: the input row, the lines above it, the
//! suggestion list and the history log.

use super::*;
use iced::widget::column;

/// What the program tells the command line for one frame.
#[derive(Clone, Copy, Default)]
pub struct CommandLineState {
    /// How many recent lines show above the input; `None`: as many as set.
    pub max_prompt_lines: Option<usize>,
    pub show_autocomplete: bool,
    pub show_inline_completion: bool,
    /// Dynamic Input takes the typing.
    pub dyn_capturing: bool,
    pub control_enabled: bool,
    pub control_busy: bool,
    pub pick_pending: bool,
    pub graph_open: bool,
    /// The history hangs under the input row.
    pub history_below: bool,
}

/// The padding of a row under a suggestion group.
const INDENTED_PAD: Padding = Padding {
    top: ROW_PAD[0],
    right: ROW_PAD[1],
    bottom: ROW_PAD[0],
    left: ROW_PAD[1] + 14.0,
};

impl CommandLine {
    /// The Command History pallet: the whole log in one read-only editor
    /// (select across lines, Ctrl+C), with Copy and Clear, filling the
    /// pallet. It stays open beside the drawing or in a window of its own.
    /// The Command History palette: a toolbar (copy, clear) over the log.
    pub fn history_panel<'a>(
        &'a self,
        history_content: &'a text_editor::Content,
        width: f32,
        chrome: crate::ui::dock::Chrome,
    ) -> Element<'a, Message> {
        let title_bar = crate::ui::dock::title_bar(
            crate::ui::dock::PanelId::CommandHistory,
            t!("Command History").into_owned(),
            chrome,
        );
        use crate::ui::kit;
        use crate::ui::style::{chrome, kit_metrics as km};
        let log = text_editor(history_content)
            .on_action(|v0| Message::CommandHistory(CommandHistoryMsg::Edit(v0)))
            .size(crate::ui::style::text::UI)
            .line_height(crate::ui::style::text::line())
            .padding(0)
            .height(Length::Shrink)
            .highlight_with::<HistoryHighlighter>(
                self.history_highlight_settings(),
                history_highlight_format,
            )
            .style(|theme: &Theme, _status| text_editor::Style {
                background: Background::Color(chrome::surface(theme)),
                border: Border::default(),
                placeholder: chrome::muted(theme),
                value: chrome::text(theme),
                selection: chrome::accent(theme).scale_alpha(HISTORY_SELECTION_ALPHA),
            });
        // The log scrolls like a palette's grid, kept at its newest line.
        let log = scrollable(container(log).padding(iced::Padding {
            left: km::GRID_INSET_L,
            right: km::GRID_INSET_R,
            ..iced::Padding::ZERO
        }))
        .height(Length::Fill)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(km::SCROLLBAR_W)
                .scroller_width(km::SCROLL_THUMB_W)
                .margin(0),
        ))
        .style(kit::scroll_style)
        .anchor_bottom();
        let object = self.object_at_line(history_content.cursor().position.line);
        let tools = kit::toolbar(vec![
            kit::tool_button(
                kit::tool_icon(crate::ui::icons::zoom_icon()),
                t!("Zoom Object").into_owned(),
                object.map(|o| Message::CommandHistory(CommandHistoryMsg::ShowObject(o.clone()))),
                false,
            ),
            kit::tool_button(
                kit::tool_icon(crate::ui::icons::COPY),
                t!("Copy").into_owned(),
                Some(Message::CommandHistory(CommandHistoryMsg::Copy)),
                false,
            ),
            kit::tool_button(
                kit::tool_icon(crate::ui::icons::TRASH),
                t!("Clear").into_owned(),
                Some(Message::CommandHistory(CommandHistoryMsg::Clear)),
                false,
            ),
        ]);
        kit::palette(
            title_bar,
            column![tools, Space::new().height(km::TOOL_GAP), log],
            width,
        )
    }

    /// The suggestion list: command names that match the typed prefix and
    /// collapsible groups of system variables and drawing names under them.
    /// Each row is a button that runs, fills or toggles its group. The caller
    /// places it above the input row, or under it while the command line
    /// floats in the upper half of the drawing.
    pub fn suggestions(&self, show_autocomplete: bool) -> Element<'_, Message> {
        if !show_autocomplete {
            return container(column![]).height(0).into();
        }
        let rows = self.popup_rows();
        if rows.is_empty() {
            return container(column![]).height(0).into();
        }
        let cursor = self.active_cursor(&rows);
        let row_count = rows.len();
        let mut col = column![].spacing(0).width(Length::Fill);
        let mut saw_command = false;
        let mut saw_group = false;

        for (idx, row_item) in rows.into_iter().enumerate() {
            let is_selected = cursor == Some(idx);
            match row_item {
                PopupRow::Command {
                    name,
                    contextual_index,
                } => {
                    saw_command = true;
                    col = col.push(self.command_row(name, contextual_index, is_selected));
                }
                PopupRow::GroupHeader {
                    group,
                    count,
                    expanded,
                } => {
                    if saw_command && !saw_group {
                        col = col.push(rule::horizontal(1));
                    }
                    saw_group = true;
                    col = col.push(group_header_row(group, count, expanded, is_selected));
                }
                PopupRow::SystemVariable(var) => {
                    col = col.push(self.variable_row(var, is_selected));
                }
                PopupRow::Content(item) => {
                    col = col.push(content_row(item, is_selected));
                }
            }
        }

        let body: Element<'_, Message> = if row_count > 12 {
            scrollable(col)
                .height(Length::Fixed(300.0))
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new()
                        .width(km::SCROLLBAR_W)
                        .scroller_width(km::SCROLL_THUMB_W)
                        .margin(0),
                ))
                .style(crate::ui::kit::scroll_style)
                .into()
        } else {
            col.into()
        };
        let box_container = container(body)
            .style(container::bordered_box)
            .width(Length::Fill);

        // A right-click on the list is Enter, as it is on the drawing
        // under it: the list never swallows the click that confirms.
        iced::widget::mouse_area(box_container)
            .on_right_press(Message::CommandLine(CommandLineMsg::Submit))
            .into()
    }

    /// A command, or one of the names the running command offers.
    fn command_row(
        &self,
        name: String,
        contextual_index: Option<usize>,
        is_selected: bool,
    ) -> Element<'_, Message> {
        let details = contextual_index.and_then(|i| self.contextual_suggestions.get(i));
        let mut label = row![].spacing(ITEM_GAP).align_y(iced::Center);
        if let Some(details) = details {
            if let Some(visible) = details.visible {
                label = label.push(crate::ui::icons::semantic(
                    crate::ui::icons::layer_visible(visible),
                    14.0,
                ));
            }
            if let Some(frozen) = details.frozen {
                label = label.push(crate::ui::icons::semantic(
                    crate::ui::icons::layer_freeze(frozen),
                    14.0,
                ));
            }
            if let Some(locked) = details.locked {
                label = label.push(crate::ui::icons::semantic(
                    crate::ui::icons::layer_lock(locked),
                    14.0,
                ));
            }
            if let Some(color) = details.color {
                label = label.push(suggestion_swatch(&color));
            }
        } else {
            let icon_bytes = self.command_icon(&name);
            let icon: Element<'_, Message> = match icon_bytes {
                Some(bytes) => crate::ui::icons::semantic(bytes, 14.0),
                None => Space::new().width(ICON_SLOT).into(),
            };
            label = label.push(icon);
        }

        label = label.push(text(name.clone()).size(ui_text::UI));
        if details.is_none() && self.show_descriptions {
            if let Some(summary) = self.summary_of(&name) {
                label = label
                    .align_y(iced::Top)
                    .push(suggestion_summary(summary, is_selected));
            }
        }

        button(label)
            .on_press(Message::CommandLine(CommandLineMsg::SuggestionPick(name)))
            .width(Length::Fill)
            .clip(true)
            .padding(ROW_PAD)
            .style(move |theme: &Theme, status| {
                suggestion_row_style(theme, status, is_selected)
            })
            .into()
    }

    /// A system variable, under its group.
    fn variable_row(&self, var: String, is_selected: bool) -> Element<'_, Message> {
        let icon: Element<'_, Message> =
            match crate::ui::command_table::command_icon(&var)
                .or_else(|| crate::ui::command_table::command_icon("SETVAR"))
            {
                Some(bytes) => crate::ui::icons::semantic(bytes, 14.0),
                None => Space::new().width(ICON_SLOT).into(),
            };
        let mut label = row![icon, text(var.clone()).size(ui_text::UI)]
            .spacing(ITEM_GAP)
            .align_y(iced::Center);
        if let Some(summary) = crate::command::command_summary(&var)
            .filter(|_| self.show_descriptions)
        {
            label = label
                .align_y(iced::Top)
                .push(suggestion_summary(summary, is_selected));
        }
        button(label)
            .on_press(Message::CommandLine(CommandLineMsg::SuggestionPick(var)))
            .width(Length::Fill)
            .clip(true)
            .padding(INDENTED_PAD)
            .style(move |theme: &Theme, status| {
                suggestion_row_style(theme, status, is_selected)
            })
            .into()
    }

    /// Lines above the input as one text that can be selected and copied.
    /// `content` is the host's buffer of it; a line that faded since the last
    /// update is still in there.
    fn recent_text<'a>(
        &'a self,
        run: usize,
        entries: &[&HistoryEntry],
        content: Option<&'a text_editor::Content>,
    ) -> Element<'a, Message> {
        let Some(content) = content else {
            return text(joined(entries)).size(self.font_size).font(self.font).into();
        };
        let line_kinds = entries
            .iter()
            .flat_map(|e| std::iter::repeat_n(e.kind.clone(), e.text.split('\n').count()))
            .collect();
        text_editor(content)
            .on_action(move |action| {
                Message::CommandHistory(CommandHistoryMsg::Recent(run, action))
            })
            // Only copying is for the text. Every other key goes on to the
            // command line, as it does from the drawing.
            .key_binding(|press| match text_editor::Binding::<Message>::from_key_press(press) {
                Some(text_editor::Binding::Copy) => {
                    content.selection().map(|_| text_editor::Binding::Copy)
                }
                _ => None,
            })
            .size(self.font_size)
            .font(self.font)
            .padding(0)
            .height(Length::Shrink)
            .highlight_with::<HistoryHighlighter>(
                HistoryHighlightSettings {
                    line_kinds,
                    font: self.font,
                },
                history_highlight_format,
            )
            .style(|theme: &Theme, _status| text_editor::Style {
                background: Background::Color(iced::Color::TRANSPARENT),
                border: Border::default(),
                placeholder: crate::ui::style::readable::hint_text(theme),
                value: crate::ui::style::chrome::text(theme),
                selection: crate::ui::style::chrome::accent(theme).scale_alpha(0.5),
            })
            .into()
    }

    /// The lines above the input, each as text or with its buttons.
    fn recent_rows<'a>(
        &'a self,
        recent_runs: Vec<RecentRun<'a>>,
        recent_content: &'a [text_editor::Content],
    ) -> iced::widget::Column<'a, Message> {
        let mut recent_texts = recent_content.iter();
        recent_runs
            .into_iter()
            .enumerate()
            .fold(column![].spacing(0), |col, (run, stretch)| {
                let entry = match stretch {
                    RecentRun::Row(entry) => entry,
                    RecentRun::Text(entries) => {
                        let content = recent_texts.next();
                        return col.push(
                            container(self.recent_text(run, &entries, content)).padding(LINE_PAD),
                        );
                    }
                };
                // The current step's prompt is the single pinned line. When the
                // step offers options, render them as clickable buttons inline
                // beside the prompt text — so options need never be typed and
                // don't clutter the prompt string itself. (#304) The buttons
                // already name every choice, so the prompt's own "[A / B / …]"
                // listing is dropped here (the history log keeps the full text).
                if entry.pinned && !self.step_options.is_empty() {
                    col.push(self.prompt_row(entry))
                } else if let Some(object) = &entry.object {
                    // A LIST result: the button beside it lights the object
                    // under the pointer and zooms to it on a click.
                    let go = button(crate::ui::icons::themed(crate::ui::icons::zoom_icon(), 11.0))
                        .on_press(Message::CommandHistory(CommandHistoryMsg::ShowObject(object.clone())))
                        .style(header_btn_style)
                        .padding(0);
                    let go = iced::widget::mouse_area(go)
                        .on_enter(Message::CommandHistory(CommandHistoryMsg::LightObject(Some(object.clone()))))
                        .on_exit(Message::CommandHistory(CommandHistoryMsg::LightObject(None)));
                    let line = row![go, self.entry_text(&entry.kind, entry.text.clone())].spacing(ITEM_GAP);
                    col.push(container(line).padding(LINE_PAD))
                } else {
                    col
                }
            })
    }

    /// One line of the history in the colour and weight of its kind.
    fn entry_text<'a>(&self, kind: &EntryKind, value: String) -> iced::widget::Text<'a> {
        let is_emphasized = matches!(kind, EntryKind::Error | EntryKind::Warning);
        let mut txt = text(value).size(self.font_size).font(self.font).style({
            let kind = kind.clone();
            move |theme: &Theme| iced::widget::text::Style {
                color: Some(history_color(theme, &kind)),
            }
        });
        if is_emphasized {
            txt = txt.font(iced::Font {
                weight: iced::font::Weight::Bold,
                ..self.font
            });
        } else if *kind == EntryKind::Table {
            txt = txt.font(iced::Font::MONOSPACE);
        }
        txt
    }

    /// The pinned prompt, with a button for each option of the step.
    fn prompt_row<'a>(&self, entry: &HistoryEntry) -> Element<'a, Message> {
        let shown = strip_option_listing(&entry.text, &self.step_options);
        let mut r = row![self.entry_text(&entry.kind, shown)]
            .spacing(ITEM_GAP)
            .align_y(iced::Center);
        for opt in &self.step_options {
            r = r.push(option_button(opt));
        }
        // Labels stay on one line and the row wraps instead, so a
        // long option ("Select Multiple Text") moves to the next
        // line rather than being squeezed until its text spills
        // out of its border.
        container(r.wrap().vertical_spacing(BUTTON_GAP)).padding(LINE_PAD).into()
    }

    /// The button that keeps typed spaces in the line.
    fn literal_button<'a>(&self) -> Element<'a, Message> {
        // Literal-space toggle: while active, every line behaves as if it
        // started with `>` — Space stays in the line instead of submitting, so
        // arguments with spaces (text strings, paths, `UCS Z 90` as one line,
        // or LISP forms `( ... )`) can be typed. Lasts until toggled off or the
        // app closes (a lit toggle carried across sessions left Space "broken",
        // #3646); a hand-typed leading `>` or `(` lights the button too (one
        // line only).
        let literal_active = self.allows_literal_spaces();
        let literal_btn = button(crate::ui::icons::themed(crate::ui::icons::SPACE, km::BAR_ICON))
            .on_press(Message::CommandLine(CommandLineMsg::LiteralToggle))
            .padding(BUTTON_PAD)
            .style(move |theme: &Theme, status| {
                let pair = if literal_active {
                    iced::theme::palette::Pair::new(
                        crate::ui::style::chrome::lit(theme),
                        crate::ui::style::chrome::strong(theme),
                    )
                } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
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
                        color: crate::ui::style::chrome::border(theme),
                        width: km::line(),
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                }
            });
        crate::ui::kit::tooltip(
            literal_btn,
            crate::tr!("command-line", "literal-spaces"),
            crate::ui::kit::TipPosition::Top,
        )
    }

    /// The input with its completion tail and the history arrow over it.
    fn input_field(&self, dyn_capturing: bool, show_inline_completion: bool) -> Element<'_, Message> {
        // While dynamic input is capturing keystrokes, the command-line
        // text field is left without an `on_input` handler so it can't
        // grab focus or swallow numeric keys — those flow through the
        // global key subscription into the dynamic-input fields instead.
        // No fixed "Command:" label beside the field: idle, the empty field says
        // what it is for; in a command, the step prompt sits above it (#3768).
        let placeholder = if self.step_prompt.is_none() {
            crate::tr!("ribbon-menu", "search-placeholder")
        } else {
            Default::default()
        };
        self.rendered_input.replace(Some(self.input.clone()));
        let mut input = text_input(&placeholder, &self.input).id(cmd_input_id());
        if !dyn_capturing {
            input = input
                .on_input(Message::CommandInput)
                .on_paste(|buffer| {
                    if is_svg_markup(&buffer) {
                        Message::CommandLine(CommandLineMsg::PasteMarkup)
                    } else {
                        Message::CommandInput(buffer)
                    }
                })
                .on_submit(Message::CommandLine(CommandLineMsg::Submit));
        }
        let input = input
            .size(self.font_size)
            .font(self.font)
            .padding(Padding {
                top: 4.0,
                right: 30.0,
                bottom: 4.0,
                left: 6.0,
            })
            .style(|theme: &Theme, status| text_input::Style {
                value: text_color(theme),
                ..text_input::default(theme, status)
            });
        let input = self.idle_caret_input(input, dyn_capturing);
        // A click on the field hands the keys to it: during a command that
        // dynamic input answers (#4539), and before one, for the command
        // typed next (#5757).
        let input = crate::ui::kit::press_first(
            input,
            iced::mouse::Button::Left,
            Message::CommandLine(CommandLineMsg::Claim),
        );

        // Dropdown trigger next to the input. Clicking it pops up the
        // full backlog (everything pushed since the app started) so the
        // user can recover anything that has already faded off the
        // overlay.
        let dropdown_icon = if self.history_open {
            crate::ui::icons::themed_arrow_down(11.0)
        } else {
            crate::ui::icons::themed_arrow_right(11.0)
        };
        let dropdown_btn = button(dropdown_icon)
            .on_press(Message::CommandHistory(CommandHistoryMsg::Toggle))
            .style(button::text)
            .padding(LIST_PAD);
        let inline_overlay = (show_inline_completion && !dyn_capturing)
            .then(|| self.inline_completion())
            .flatten()
            .map(|suffix| {
                let typed_w = crate::ui::ribbon::text_width(&self.input, self.font_size, self.font);
                let suffix_pill = container(
                    text(suffix)
                        .size(self.font_size)
                        .font(self.font)
                        .shaping(iced::widget::text::Shaping::Advanced)
                        .wrapping(iced::widget::text::Wrapping::None)
                        .style(|theme: &Theme| iced::widget::text::Style {
                            color: Some(text_color(theme).scale_alpha(0.75)),
                        }),
                )
                .style(|theme: &Theme| container::Style {
                    background: Some(Background::Color(
                        crate::ui::style::chrome::accent(theme).scale_alpha(0.28),
                    )),
                    border: Border {
                        radius: 2.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });
                container(
                    row![Space::new().width(Length::Fixed(typed_w)), suffix_pill]
                        .align_y(iced::Center),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .align_y(iced::alignment::Vertical::Center)
                .clip(true)
                .padding(Padding {
                    top: 4.0,
                    right: 30.0,
                    bottom: 4.0,
                    left: 6.0,
                })
            });
        let mut input_layers = stack![input];
        if let Some(overlay) = inline_overlay {
            input_layers = input_layers.push(overlay);
        }
        input_layers
            .push(
                container(dropdown_btn)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(iced::alignment::Horizontal::Right)
                    .align_y(iced::alignment::Vertical::Center),
            )
            .width(Length::Fill)
            .into()
    }

    /// The input between the grips and the buttons of the command line.
    fn input_row<'a>(
        &self,
        input: Element<'a, Message>,
        mcp_btn: Element<'a, Message>,
        graph_open: bool,
    ) -> iced::widget::Row<'a, Message> {
        let graph_btn = button(crate::ui::icons::themed(
            crate::ui::icons::NODE_GRAPH,
            km::BAR_ICON,
        ))
        .on_press(Message::Graph(crate::ui::node_graph::GraphMsg::Toggle))
        .style(crate::ui::kit::flat_button_style(graph_open))
        .padding([km::LINE * 2.0, km::TOOL_GAP]);
        let graph_btn = crate::ui::kit::tooltip(
            graph_btn,
            t!("Node graph"),
            crate::ui::kit::TipPosition::Top,
        );
        // Enter without a keyboard (touch screens): the same as the context
        // menu's Enter.
        let enter_btn = button(crate::ui::icons::themed(
            crate::ui::icons::CHECK,
            km::BAR_ICON,
        ))
        .on_press(Message::CommandLine(CommandLineMsg::Finalize))
        .style(crate::ui::kit::flat_button_style(false))
        .padding([km::LINE * 2.0, km::TOOL_GAP]);
        let enter_btn =
            crate::ui::kit::tooltip(enter_btn, t!("Enter"), crate::ui::kit::TipPosition::Top);
        // Drag to float the command line elsewhere; double-click docks it.
        let move_grip = crate::ui::kit::tooltip(
            iced::widget::mouse_area(
                container(crate::ui::icons::themed(crate::ui::icons::MOVE, km::BAR_ICON))
                    .padding([km::LINE * 2.0, km::TOOL_GAP]),
            )
            .on_press(Message::CommandLine(CommandLineMsg::MoveGrab))
            .on_double_click(Message::CommandLine(CommandLineMsg::Dock))
            .interaction(iced::mouse::Interaction::Grab),
            t!("Drag to move; double-click to dock"),
            crate::ui::kit::TipPosition::Top,
        );
        // Drag the right edge to widen or narrow the command line; a
        // double-click puts the default width back (#4482).
        let width_grip = crate::ui::kit::tooltip(
            iced::widget::mouse_area(
                container(column![])
                    .width(Length::Fixed(6.0))
                    .height(Length::Fixed(BAR_H)),
            )
            .on_press(Message::CommandLine(CommandLineMsg::WidthGrab))
            .on_double_click(Message::CommandLine(CommandLineMsg::WidthReset))
            .interaction(iced::mouse::Interaction::ResizingHorizontally),
            t!("Drag to resize; double-click to reset"),
            crate::ui::kit::TipPosition::Top,
        );
        // The arrow folds the buttons after it away and brings them back
        // (#4486).
        let tools_hidden = self.tools_hidden;
        let tools_toggle = button(if tools_hidden {
            crate::ui::icons::themed_arrow_left(11.0)
        } else {
            crate::ui::icons::themed_arrow_right(11.0)
        })
        .on_press(Message::CommandLine(CommandLineMsg::ToolsToggle))
        .style(crate::ui::kit::flat_button_style(false))
        .padding([km::LINE * 2.0, km::TOOL_GAP]);
        let tools_toggle = crate::ui::kit::tooltip(
            tools_toggle,
            if tools_hidden {
                t!("Show tools")
            } else {
                t!("Hide tools")
            },
            crate::ui::kit::TipPosition::Top,
        );
        // Folded, the literal-space button goes too; a typed `>` or `(` still
        // turns literal spaces on (#4486).
        let mut input_row = row![move_grip].spacing(km::TOOL_GAP).align_y(iced::Center);
        if !tools_hidden {
            input_row = input_row.push(self.literal_button());
        }
        let mut input_row = input_row.push(input).push(tools_toggle);
        if !tools_hidden {
            input_row = input_row.push(enter_btn).push(graph_btn).push(mcp_btn);
        }
        input_row.push(width_grip)
    }

    /// The whole log over the input row while it is open.
    fn history_dropdown<'a>(
        &'a self,
        history_content: &'a text_editor::Content,
        window_height: f32,
    ) -> Element<'a, Message> {
        // Full backlog dropdown — appears ABOVE the input pill when open. The
        // whole log is rendered in ONE read-only `text_editor` (backed by
        // `history_content`) rather than per-line labels, so a single mouse
        // drag selects across lines and Ctrl+C copies the lot — issue #232.
        // Edits are dropped in the update handler, keeping it read-only. A
        // surrounding scrollable supplies the visible scrollbar while
        // `opaque` stops its mouse-wheel events reaching the drawing behind it.
        if self.history_open {
            let history_height = self
                .history_height
                .clamp(HISTORY_HEIGHT_MIN, history_max_height(window_height));
            let log = text_editor(history_content)
                .on_action(|v0| Message::CommandHistory(CommandHistoryMsg::Edit(v0)))
                .size(ui_text::UI)
                .padding(ROW_PAD)
                .height(Length::Shrink)
                .highlight_with::<HistoryHighlighter>(
                    self.history_highlight_settings(),
                    history_highlight_format,
                )
                .style(|theme: &Theme, _status| text_editor::Style {
                    background: Background::Color(crate::ui::style::chrome::surface(theme)),
                    border: Border::default(),
                    placeholder: crate::ui::style::readable::hint_text(theme),
                    value: crate::ui::style::chrome::text(theme),
                    selection: crate::ui::style::chrome::accent(theme).scale_alpha(0.5),
                });
            let log = scrollable(log)
                .id(iced::widget::Id::new(HISTORY_SCROLL_ID))
                .height(Length::Fixed(history_height))
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new()
                        .width(km::SCROLL_THUMB_W + 2.0 * km::LINE)
                        .scroller_width(km::SCROLL_THUMB_W),
                ))
                .anchor_bottom();
            // Header strip: a Copy-all and a Clear button pinned above the log.
            let copy_btn = button(
                row![
                    crate::ui::icons::themed_success(crate::ui::icons::COPY, 11.0),
                    text(t!("Copy")).size(ui_text::UI),
                ]
                .spacing(km::TOOL_GAP)
                .align_y(iced::Center),
            )
            .on_press(Message::CommandHistory(CommandHistoryMsg::Copy))
            .style(header_btn_style)
            .padding(BUTTON_PAD);
            let clear_btn = button(
                row![
                    crate::ui::icons::themed_warning(crate::ui::icons::TRASH, 11.0),
                    text(t!("Clear")).size(ui_text::UI),
                ]
                .spacing(km::TOOL_GAP)
                .align_y(iced::Center),
            )
            .on_press(Message::CommandHistory(CommandHistoryMsg::Clear))
            .style(header_btn_style)
            .padding(BUTTON_PAD);
            // The object of the LIST result the caret stands in.
            let object = self.object_at_line(history_content.cursor().position.line);
            let object_btn = button(
                row![
                    crate::ui::icons::themed(crate::ui::icons::zoom_icon(), 11.0),
                    text(t!("Zoom Object")).size(ui_text::UI),
                ]
                .spacing(km::TOOL_GAP)
                .align_y(iced::Center),
            )
            .on_press_maybe(
                object.map(|o| Message::CommandHistory(CommandHistoryMsg::ShowObject(o.clone()))),
            )
            .style(header_btn_style)
            .padding(BUTTON_PAD);
            // Collapses the console back to the single input line (#1094).
            let collapse_btn = button(crate::ui::icons::themed_arrow_down(11.0))
                .on_press(Message::CommandHistory(CommandHistoryMsg::Toggle))
                .style(header_btn_style)
                .padding(BUTTON_PAD);
            let header = container(
                row![
                    Space::new().width(Length::Fill),
                    object_btn,
                    copy_btn,
                    clear_btn,
                    collapse_btn
                ]
                .spacing(ITEM_GAP)
                .align_y(iced::Center),
            )
            .width(Length::Fill)
            .padding(ROW_PAD);
            let panel = container(column![header, log])
                .width(Length::Fill)
                .padding(Padding {
                    top: 2.0,
                    right: 8.0,
                    bottom: 4.0,
                    left: 8.0,
                });
            let resize = iced::widget::mouse_area(
                container(crate::ui::icons::themed_primary(
                    crate::ui::icons::RESIZE,
                    15.0,
                ))
                .padding([0, 2]),
            )
            .on_press(Message::CommandHistory(CommandHistoryMsg::ResizeGrab))
            .on_double_click(Message::CommandHistory(CommandHistoryMsg::HeightReset))
            .interaction(iced::mouse::Interaction::ResizingVertically);
            let panel = stack![
                panel,
                container(resize)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(iced::alignment::Horizontal::Left)
                    .align_y(iced::alignment::Vertical::Top),
            ];
            opaque(panel)
        } else {
            container(column![]).height(0).into()
        }
    }

    pub fn view<'a>(
        &'a self,
        history_content: &'a text_editor::Content,
        recent_content: &'a [text_editor::Content],
        window_height: f32,
        state: CommandLineState,
    ) -> Element<'a, Message> {
        let CommandLineState {
            max_prompt_lines,
            show_autocomplete,
            show_inline_completion,
            dyn_capturing,
            control_enabled,
            control_busy,
            pick_pending,
            graph_open,
            history_below,
        } = state;
        let recent_runs = self.recent_runs(max_prompt_lines);
        let has_recent_history = !recent_runs.is_empty();
        let history_rows = self.recent_rows(recent_runs, recent_content);
        let autocomplete = self.suggestions(show_autocomplete);

        let input = self.input_field(dyn_capturing, show_inline_completion);
        let mcp_btn = mcp_buttons(control_enabled, control_busy, pick_pending);
        let input_row = self.input_row(input, mcp_btn, graph_open);

        let dropdown = self.history_dropdown(history_content, window_height);

        // The transient recent lines and the full archive are two views of the
        // same history. Showing both while the archive is open creates a fake
        // second history region and visually disconnects the input row (#555).
        let opacity = f32::from(self.opacity_percent) / 100.0;
        let recent_history: Element<'a, Message> = if self.history_open || !has_recent_history {
            container(column![]).height(0).into()
        } else {
            iced::widget::mouse_area(
                container(history_rows)
                    .style(move |theme: &Theme| container::Style {
                        background: Some(Background::Color(
                            crate::ui::style::chrome::surface(theme).scale_alpha(opacity),
                        )),
                        ..Default::default()
                    })
                    .width(Length::Fill)
                    .padding([2.0 * km::LINE, 0.0]),
            )
            // A click on the lines is no point of the drawing under them.
            // During a command it hands the keyboard to the input, as a click
            // on the input does.
            .on_press(if dyn_capturing {
                Message::CommandLine(CommandLineMsg::Claim)
            } else {
                Message::CommandHistory(CommandHistoryMsg::Hover(true))
            })
            .on_enter(Message::CommandHistory(CommandHistoryMsg::Hover(true)))
            .on_exit(Message::CommandHistory(CommandHistoryMsg::Hover(false)))
            .into()
        };
        let history_divider: Element<'a, Message> = if self.history_open {
            rule::horizontal(1).into()
        } else {
            container(column![]).height(0).into()
        };

        let history_open = self.history_open;
        let input_row = container(input_row)
            .style(move |theme: &Theme| {
                let color =
                    crate::ui::style::chrome::surface_raised(theme).scale_alpha(opacity);
                container::Style {
                    background: Some(Background::Color(color)),
                    ..Default::default()
                }
            })
            .width(Length::Fill)
            // Match the drawing tab bar / status bar height, and vertically
            // centre the prompt/input/dropdown within it (issue #216).
            .center_y(Length::Fixed(BAR_H));
        // In the upper half of the drawing the input row stays where it was
        // dragged and the prompt lines and the console hang under it: above
        // it they had no room and covered the input row (#4902).
        let body = if history_below {
            column![input_row, history_divider, dropdown, recent_history]
        } else {
            column![autocomplete, dropdown, recent_history, history_divider, input_row]
        };
        container(body.width(Length::Fill))
            .style(move |theme: &Theme| container::Style {
                background: Some(Background::Color(
                    crate::ui::style::chrome::surface(theme).scale_alpha(opacity),
                )),
                border: Border {
                    color: crate::ui::style::chrome::border(theme),
                    width: if history_open { km::line() } else { 0.0 },
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .width(Length::Fill.max(self.width))
            .into()
    }
}

/// The button that names an option and answers the step with it.
fn option_button<'a>(opt: &CmdOption) -> Element<'a, Message> {
    // The letters to type are drawn in the accent colour,
    // so the short form of each option can be seen.
    let (before, short, after) = option_shortcut(&opt.label);
    let part = |s: &str| {
        text(s.to_string())
            .size(ui_text::UI)
            .wrapping(iced::widget::text::Wrapping::None)
    };
    let accent = |theme: &Theme| iced::widget::text::Style {
        color: Some(crate::ui::style::chrome::accent(theme)),
    };
    // A translated label whose capitals are not what is
    // typed shows the keyword itself instead.
    let keyword = opt.keyword.to_uppercase();
    let short_upper = short.to_uppercase();
    // A finishing button (Enter) has nothing to type,
    // so no letters are marked.
    let label = if keyword.is_empty() {
        row![part(&opt.label)]
    } else if !short.is_empty()
        && (keyword.starts_with(&short_upper)
            || short_upper.starts_with(&keyword))
    {
        row![part(before), part(short).style(accent), part(after)]
    } else {
        row![
            part(&opt.label),
            part(&format!(" ({keyword})")).style(accent)
        ]
    };
    button(label)
        .on_press(Message::CommandLine(CommandLineMsg::OptionPick(opt.keyword.clone())))
        .padding(PILL_PAD)
        .style(|theme: &Theme, status| {
            let pair = if matches!(
                status,
                button::Status::Hovered | button::Status::Pressed
            ) {
                iced::theme::palette::Pair::new(
                    crate::ui::style::chrome::lit(theme),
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
                    color: crate::ui::style::chrome::border(theme),
                    width: km::line(),
                    radius: 3.0.into(),
                },
                ..Default::default()
            }
        })
        .into()
}

/// The switch of the outside control, and the button that copies its setup.
fn mcp_buttons<'a>(
    control_enabled: bool,
    control_busy: bool,
    pick_pending: bool,
) -> Element<'a, Message> {
    let (mcp_tooltip, mcp_color) = mcp_status(control_enabled, control_busy, pick_pending);
    let mcp_btn = button(text("MCP").size(ui_text::UI))
        .on_press(Message::Control(ControlMsg::Toggle))
        .style(move |theme: &Theme, status| {
            let mcp_color = mcp_color(theme);
            let mut style = button::subtle(theme, status);
            style.background = Some(Background::Color(mcp_color));
            style.text_color = Color::from_rgb(0.08, 0.08, 0.10);
            style.border.color = mcp_color;
            style.border.width = km::line();
            style
        })
        .padding(BUTTON_PAD);
    let mcp_btn =
        crate::ui::kit::tooltip(mcp_btn, t!(mcp_tooltip), crate::ui::kit::TipPosition::Top);
    let mcp_copy_btn = button(crate::ui::icons::themed(
        crate::ui::icons::COPY,
        km::BAR_ICON,
    ))
    .on_press(Message::Control(ControlMsg::CopySetup))
    .style(crate::ui::kit::flat_button_style(false))
    .padding([km::LINE * 2.0, km::TOOL_GAP]);
    let mcp_copy_btn = crate::ui::kit::tooltip(
        mcp_copy_btn,
        t!("Copy MCP client setup"),
        crate::ui::kit::TipPosition::Top,
    );
    container(
        row![mcp_btn, mcp_copy_btn]
            .spacing(BUTTON_GAP)
            .align_y(iced::Center),
    )
    .padding(Padding {
        top: 0.0,
        right: 6.0,
        bottom: 0.0,
        left: 0.0,
    })
    .into()
}

/// The header of a collapsible group, with the number of names in it.
fn group_header_row<'a>(
    group: SuggestionGroup,
    count: usize,
    expanded: bool,
    is_selected: bool,
) -> Element<'a, Message> {
    let header = group_header_label(group, count, expanded, ui_text::UI);
    button(header)
        .on_press(Message::CommandLine(CommandLineMsg::ToggleSuggestionGroup(
            group,
        )))
        .width(Length::Fill)
        .clip(true)
        .padding(ROW_PAD)
        .style(move |theme: &Theme, status| {
            suggestion_group_header_style(theme, status, is_selected)
        })
        .into()
}

/// A name of the drawing, under its group.
fn content_row<'a>(item: ContentMatch, is_selected: bool) -> Element<'a, Message> {
    let icon: Element<'a, Message> =
        match crate::ui::command_table::command_icon(item.kind.icon_command()) {
            Some(bytes) => crate::ui::icons::semantic(bytes, 14.0),
            None => Space::new().width(ICON_SLOT).into(),
        };
    let mut label = row![icon].spacing(ITEM_GAP).align_y(iced::Center);
    if let Some(color) = &item.color {
        label = label.push(suggestion_swatch(color));
    }
    label = label
        .push(text(item.name.clone()).size(ui_text::UI))
        .push(suggestion_summary(item.kind.label(), is_selected));
    button(label)
        .on_press(Message::CommandLine(CommandLineMsg::ContentSuggestionPick(
            item,
        )))
        .width(Length::Fill)
        .padding(INDENTED_PAD)
        .style(move |theme: &Theme, status| {
            suggestion_row_style(theme, status, is_selected)
        })
        .into()
}

/// A group header's parts: its arrow, icon, name and number of matches.
fn group_header_label<'a>(group: SuggestionGroup, count: usize, expanded: bool, size: f32) -> Element<'a, Message> {
    let chevron = if expanded {
        crate::ui::icons::themed_arrow_down(10.0)
    } else {
        crate::ui::icons::themed_arrow_right(10.0)
    };
    let icon: Element<'_, Message> = match crate::ui::command_table::command_icon(group.icon_command()) {
        Some(bytes) => crate::ui::icons::semantic(bytes, size + 2.0),
        None => Space::new().width(ICON_SLOT).into(),
    };
    row![
        chevron,
        icon,
        text(format!("{} ({count})", group.label())).size(size),
    ]
    .spacing(ITEM_GAP)
    .align_y(iced::Center)
    .into()
}

/// What the example in the Options has typed, the commands it finds, and how
/// many names of each group in [`SuggestionGroup::ALL`]. An example and not
/// the open drawing, which seldom has a match of every kind.
const EXAMPLE_INPUT: &str = "A";
const EXAMPLE_COMMANDS: [&str; 3] = ["ARC", "AREA", "ARRAY"];
const EXAMPLE_COUNTS: [usize; 8] = [24, 3, 5, 8, 2, 2, 1, 4];
/// Smaller than the list itself: the example stands beside the check boxes,
/// [`EXAMPLE_HEIGHT`] for both.
const EXAMPLE_TEXT: f32 = 10.0;
const EXAMPLE_ROW: f32 = 15.0;
const EXAMPLE_WIDTH: f32 = 200.0;
pub(crate) const EXAMPLE_HEIGHT: f32 =
    (EXAMPLE_COMMANDS.len() + SuggestionGroup::ALL.len() + 1) as f32 * EXAMPLE_ROW + 1.0;

/// The commands and groups the example list shows with the kinds `hidden`.
pub(crate) fn example_rows(hidden: u16) -> (&'static [&'static str], Vec<(SuggestionGroup, usize)>) {
    let commands: &[&str] = if hidden & COMMANDS_BIT == 0 { &EXAMPLE_COMMANDS } else { &[] };
    let groups = SuggestionGroup::ALL.into_iter().zip(EXAMPLE_COUNTS);
    (commands, groups.filter(|(group, _)| hidden & group.bit() == 0).collect())
}

/// The suggestion list for an example, as it looks with the kinds `hidden`,
/// above the typed text. It takes the same room whatever is hidden, so that
/// the checkboxes beside it stay in place.
pub(crate) fn example_list<'a>(hidden: u16) -> Element<'a, Message> {
    let line = |content: Element<'a, Message>| {
        container(content)
            .width(Length::Fill)
            .height(EXAMPLE_ROW)
            .align_y(iced::Center)
            .padding([0.0, ROW_PAD[1]])
    };
    let (commands, groups) = example_rows(hidden);
    let mut list = column![];
    for (at, &name) in commands.iter().enumerate() {
        let icon: Element<'_, Message> = match crate::ui::command_table::command_icon(name) {
            Some(bytes) => crate::ui::icons::semantic(bytes, EXAMPLE_TEXT + 2.0),
            None => Space::new().width(ICON_SLOT).into(),
        };
        let label = row![icon, text(name).size(EXAMPLE_TEXT)]
            .spacing(ITEM_GAP)
            .align_y(iced::Center);
        // The first command is lit: Enter takes it.
        list = list.push(line(label.into()).style(move |theme: &Theme| {
            example_row_style(suggestion_row_style(theme, button::Status::Active, at == 0))
        }));
    }
    if !commands.is_empty() && !groups.is_empty() {
        list = list.push(rule::horizontal(1));
    }
    for (group, count) in groups {
        list = list.push(line(group_header_label(group, count, false, EXAMPLE_TEXT)).style(|theme: &Theme| {
            example_row_style(suggestion_group_header_style(theme, button::Status::Active, false))
        }));
    }
    let typed = line(text(EXAMPLE_INPUT).size(EXAMPLE_TEXT).into()).style(container::bordered_box);
    container(column![container(list).style(container::bordered_box), typed])
        .width(EXAMPLE_WIDTH)
        .height(EXAMPLE_HEIGHT)
        .align_y(iced::alignment::Vertical::Bottom)
        .into()
}

fn example_row_style(row: button::Style) -> container::Style {
    container::Style {
        background: row.background,
        text_color: Some(row.text_color),
        ..Default::default()
    }
}

/// A layer colour's square in a suggestion row.
fn suggestion_swatch<'a>(color: &document::types::Color) -> Element<'a, Message> {
    let swatch_color = crate::ui::window::layers::iced_color_from_acad(color);
    container(text(""))
        .style(move |theme: &Theme| container::Style {
            background: Some(Background::Color(swatch_color)),
            border: Border {
                color: crate::ui::style::chrome::border(theme),
                width: km::line(),
                radius: 1.0.into(),
            },
            ..Default::default()
        })
        .width(SWATCH)
        .height(SWATCH)
        .into()
}

/// The dimmed text after a suggestion's name: a command's summary, or the
/// kind of a drawing name.
fn suggestion_summary<'a>(
    summary: impl iced::widget::text::IntoFragment<'a>,
    is_selected: bool,
) -> Element<'a, Message> {
    text(summary)
        .size(ui_text::UI)
        .width(Length::Fill)
        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
        .style(move |theme: &Theme| {
            let base = if is_selected {
                crate::ui::style::chrome::strong(theme)
            } else {
                crate::ui::style::chrome::text(theme)
            };
            iced::widget::text::Style {
                color: Some(Color { a: 0.7, ..base }),
            }
        })
        .into()
}

/// A suggestion row: lit when highlighted, a hover colour under the pointer.
fn suggestion_row_style(theme: &Theme, status: button::Status, is_selected: bool) -> button::Style {
    let pair = if is_selected {
        iced::theme::palette::Pair::new(
            crate::ui::style::chrome::lit(theme),
            crate::ui::style::chrome::strong(theme),
        )
    } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        iced::theme::palette::Pair::new(
            crate::ui::style::chrome::hover(theme),
            crate::ui::style::chrome::strong(theme),
        )
    } else {
        iced::theme::palette::Pair::new(
            crate::ui::style::chrome::surface(theme),
            crate::ui::style::chrome::text(theme),
        )
    };
    button::Style {
        background: Some(Background::Color(pair.color)),
        text_color: pair.text,
        border: Border::default(),
        ..Default::default()
    }
}

/// A collapsible group header row in the suggestion popup (#4695).
fn suggestion_group_header_style(
    theme: &Theme,
    status: button::Status,
    is_selected: bool,
) -> button::Style {
    let pair = if is_selected {
        iced::theme::palette::Pair::new(
            crate::ui::style::chrome::lit(theme),
            crate::ui::style::chrome::strong(theme),
        )
    } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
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
        border: Border::default(),
        ..Default::default()
    }
}

/// Flat button style for the history dropdown's Copy / Clear strip: a subtle
/// filled pill that brightens on hover.
fn header_btn_style(theme: &Theme, status: button::Status) -> button::Style {
    let pair = if matches!(status, button::Status::Hovered | button::Status::Pressed) {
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
            color: crate::ui::style::chrome::border(theme),
            width: km::line(),
            radius: 3.0.into(),
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod example_tests {
    use super::*;

    #[test]
    fn the_example_list_has_every_kind_and_drops_the_hidden_ones() {
        let (commands, groups) = example_rows(0);
        assert_eq!(commands, EXAMPLE_COMMANDS);
        assert_eq!(groups.iter().map(|(group, _)| *group).collect::<Vec<_>>(), SuggestionGroup::ALL);
        assert!(groups.iter().all(|(_, count)| *count > 0));

        let (commands, groups) = example_rows(COMMANDS_BIT);
        assert!(commands.is_empty());
        assert_eq!(groups.len(), 8);
        for hidden in SuggestionGroup::ALL {
            let (commands, groups) = example_rows(hidden.bit());
            assert_eq!(commands.len(), 3);
            assert_eq!(groups.len(), 7);
            assert!(groups.iter().all(|(group, _)| *group != hidden));
        }
    }

    #[test]
    fn the_example_commands_are_in_the_real_list() {
        for name in EXAMPLE_COMMANDS {
            assert!(name.starts_with(EXAMPLE_INPUT));
            assert!(crate::command::command_summary(name).is_some(), "{name}");
        }
    }
}
