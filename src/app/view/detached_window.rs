//! A drawing in a window of its own.

use super::*;
use iced::widget::column;
use crate::ui::style::{chrome, kit_metrics as km, text as ui_text};

impl OpenCADStudio {
    /// Renders a detached peer drawing window (`Detached::Document(tab_id)`):
    /// single custom-drawn title bar (reusing `ui::title_bar`, matching the main
    /// window's platform button style with a compact Dock-back action) + full CAD
    /// viewport + compact bottom Model/Layout & coordinate bar. Ribbon and dock
    /// palettes remain in the main window and target whichever drawing is active.
    pub(crate) fn view_detached_document<'a>(
        &'a self,
        window: &'a crate::app::tool_windows::OsWindow,
        tab_id: u64,
    ) -> Option<Element<'a, Message>> {
        let idx = self.tabs.iter().position(|t| t.id == tab_id)?;
        let tab = &self.tabs[idx];
        let is_active_target = idx == self.active_tab;

        let viewport_stack = self.build_document_viewport(idx, &|_| {});
        let viewport: Element<'a, Message> = Element::from(viewport_stack)
            .map(move |msg| Message::DocWindow(tab_id, Box::new(msg)));
        let show_cmd_line = !self.main_window_hosts_command_line()
            && is_active_target
            && !self.thumbnail_capture_clean;
        let viewport: Element<'a, Message> = if show_cmd_line {
            self.overlay_command_line(viewport, window.placement.h.max(240.0), 0.0)
        } else {
            viewport
        };

        let header: Element<'a, Message> = if self.draws_title_bar() {
            crate::ui::title_bar::view_document(
                &tab.tab_display_name(),
                tab.dirty,
                is_active_target,
                window.maximized,
                window.title_bar_pressed,
                tab_id,
            )
        } else {
            detached_header(tab, tab_id, is_active_target)
        };

        let footer = detached_footer(tab, tab_id, is_active_target);
        let base: Element<'a, Message> = column![header, viewport, footer]
            .width(Fill)
            .height(Fill)
            .into();
        let base = self.wrap_command_line_drag(base);

        let top = if let Some(drop_ol) = self.file_drop_overlay_for(window.id) {
            stack![base, drop_ol].width(Fill).height(Fill).into()
        } else {
            base
        };
        let frameless = crate::ui::title_bar::frameless();
        let line = if frameless && !window.maximized {
            crate::ui::icons::hairline_at(window.scale)
        } else {
            0.0
        };
        let active = self.windows.focused_window == Some(window.id);
        let outlined = crate::ui::title_bar::window_outline(top, line, active);
        let framed = crate::ui::title_bar::with_resize_edges_by(
            outlined,
            frameless && !window.maximized,
            move |dir| {
                Message::DocWindowTitleBar(tab_id, crate::ui::title_bar::TitleBarMsg::Resize(dir))
            },
        );
        Some(framed)
    }
}

/// The bar of a detached window that keeps the system's title bar: the
/// drawing's name, the way back to the main window and the close button.
fn detached_header(
    tab: &DocumentTab,
    tab_id: u64,
    is_active_target: bool,
) -> Element<'_, Message> {
    let mut label = row![].spacing(km::TAB_INNER_GAP).align_y(iced::Center);
    if tab.dirty {
        label = label.push(crate::ui::kit::menu::dot(
            km::DIRTY_DOT,
            if is_active_target {
                chrome::strong
            } else {
                chrome::tab_text
            },
        ));
    }
    label = label.push(
        text(tab.tab_display_name())
            .size(ui_text::UI)
            .line_height(ui_text::line())
            .wrapping(iced::widget::text::Wrapping::None),
    );
    let drag_bar = mouse_area(
        container(label)
            .width(Fill)
            .height(iced::Length::Fixed(km::TAB_H))
            .padding([0, 8])
            .align_y(iced::Center),
    )
    .on_press(Message::DocWindowBarPress(tab_id))
    .on_double_click(Message::Tab(TabMsg::Reattach {
        tab_id,
        insert_before: None,
    }))
    .interaction(iced::mouse::Interaction::Grab);
    let dock_back_btn = button(
        text(t!("Dock to Main Window"))
            .size(ui_text::UI)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .on_press(Message::Tab(TabMsg::Reattach {
        tab_id,
        insert_before: None,
    }))
    .padding([2, 8])
    .height(iced::Length::Fixed(km::TAB_H))
    .style(tab_bar_button_style);
    let close_btn = crate::ui::dock::title_button(
        crate::ui::icons::tinted(crate::ui::icons::CLOSE, km::TITLE_ICON, chrome::text),
        Message::Tab(TabMsg::Close(tab_id)),
    );
    container(
        row![drag_bar, dock_back_btn, Space::new().width(4.0), close_btn]
            .align_y(iced::Center)
            .width(Fill),
    )
    .width(Fill)
    .height(iced::Length::Fixed(km::TAB_H + 4.0))
    .padding([2, 4])
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(chrome::bar(theme))),
        ..Default::default()
    })
    .into()
}

/// The layouts of a detached drawing and the cursor's coordinates.
fn detached_footer(
    tab: &DocumentTab,
    tab_id: u64,
    is_active_target: bool,
) -> Element<'_, Message> {
    let layout_names = tab.scene.cached_layout_names();
    let current_layout = tab.scene.session.current_layout.as_str();
    let mut layout_row = row![].spacing(2).align_y(iced::Center);
    for name in layout_names.iter() {
        let selected = name == current_layout;
        let label = if name == "Model" {
            t!("Model").into_owned()
        } else {
            name.clone()
        };
        let target_name = name.clone();
        let btn = button(
            text(label)
                .size(ui_text::UI)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .on_press(Message::DocWindow(
            tab_id,
            Box::new(Message::Layout(crate::ui::messages::LayoutMsg::Switch(target_name))),
        ))
        .padding([2, 8])
        .style(move |theme: &Theme, status| {
            let mut st = tab_bar_button_style(theme, status);
            if selected {
                st.background = Some(Background::Color(chrome::surface(theme)));
                st.text_color = chrome::strong(theme);
            }
            st
        });
        layout_row = layout_row.push(btn);
    }

    let coord_world = if tab.editing_model_space() {
        tab.ucs_xform().to_ucs(tab.last_cursor_world)
    } else {
        tab.last_cursor_world
    };
    let coord_text = format!(
        "{:.3}, {:.3}, {:.3}",
        coord_world.x, coord_world.y, coord_world.z
    );
    let active_badge = if is_active_target {
        t!("Active")
    } else {
        t!("Click to activate")
    };

    container(
        row![
            layout_row,
            Space::new().width(Fill),
            text(active_badge).size(ui_text::UI),
            Space::new().width(12.0),
            text(coord_text).size(ui_text::UI),
        ]
        .align_y(iced::Center)
        .width(Fill),
    )
    .width(Fill)
    .height(iced::Length::Fixed(24.0))
    .padding([2, 8])
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(chrome::strip(theme))),
        text_color: Some(chrome::tab_text(theme)),
        ..Default::default()
    })
    .into()
}
