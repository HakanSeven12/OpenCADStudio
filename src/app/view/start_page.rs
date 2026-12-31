//! The Start page and its recent drawings.

use super::*;
use iced::widget::column;
use crate::ui::window::options::OptionsMsg;
use crate::ui::messages::StartPageMsg;

/// Wraps `panel` in a column+row of `Space` widgets so it sits at
/// canvas-relative coordinates `(anchor.x, anchor.y)`. `panel` is wrapped
/// in `iced::widget::opaque` so mouse events on the panel itself do not
/// fall through to the viewport mouse area underneath; outside-click
/// dismissal is the caller's responsibility (handled via `ViewportLeftPress`
/// in `update.rs`, identical to how the multi-functional grip popup is
/// dismissed). Pushed into `viewport_stack` so the anchor is interpreted
/// in canvas-relative space, not window-relative.
// ── Start / Welcome page ──────────────────────────────────────────────────
//
// Renders in place of the model-space viewport when the active tab is the
// fixed Start tab (`DocumentTab::is_start`). English-only by design — this
// is the public welcome screen and stays consistent across locales.
//
fn start_muted_style(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(crate::ui::style::readable::muted_text(theme)),
    }
}

fn start_primary_style(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(crate::ui::style::chrome::accent(theme)),
    }
}

/// Transparent input layer for one Model pane: a `mouse_area` filling the pane
/// that emits pane-tagged viewport events (`idx` = the pane's tile index). The
/// handlers offset the pane-local point to canvas coords and focus the pane.
pub(super) fn pane_mouse_area<'a>(idx: usize) -> Element<'a, Message> {
    mouse_area(container(
        iced::widget::canvas(PaneDragSurface(idx))
            .width(Fill)
            .height(Fill),
    ))
    .on_press(Message::Pane(PaneMsg::Press(idx)))
    .on_release(Message::Pane(PaneMsg::Release(idx)))
    .on_right_press(Message::Pane(PaneMsg::RightPress(idx)))
    .on_right_release(Message::Pane(PaneMsg::RightRelease(idx)))
    .on_middle_press(Message::Pane(PaneMsg::MiddlePress(idx)))
    .on_middle_release(Message::Pane(PaneMsg::MiddleRelease(idx)))
    .on_scroll(move |d| Message::Pane(PaneMsg::Scroll(idx, d)))
    .on_exit(Message::Viewport(ViewportMsg::Exit))
    .into()
}

const START_ACTION_RADIUS: f32 = crate::ui::style::start_metrics::ACTION_RADIUS;

fn start_action_shape(mut style: button::Style) -> button::Style {
    style.border.radius = START_ACTION_RADIUS.into();
    style
}

/// What the Start page shows.
pub(in crate::app) struct StartPage<'a> {
    pub patrons: &'a [(String, i64)],
    pub videos: &'a [crate::videos::VideoEntry],
    pub videos_loading: bool,
    pub video_thumbs: &'a std::collections::HashMap<String, iced::widget::image::Handle>,
    pub discussions: &'a [crate::discussions::DiscussionEntry],
    pub discussions_loading: bool,
    pub recents: &'a [std::path::PathBuf],
    pub pinned: usize,
    pub thumbs: &'a std::collections::HashMap<std::path::PathBuf, Option<iced::widget::image::Handle>>,
    pub recent_limit: usize,
    pub recent_limit_input: &'a str,
    pub recent_view: crate::app::RecentView,
    pub action_width_out: std::sync::Arc<std::sync::atomic::AtomicU32>,
    pub active: crate::app::StartSection,
    pub templates: Option<&'a [std::path::PathBuf]>,
    pub shown: StartPanels,
}

pub(in crate::app) fn start_page_view<'a>(page: StartPage<'a>) -> Element<'a, Message> {
    responsive(move |size| start_page_content(&page, size.width)).into()
}

/// The Start page panels Options turns on or off, and where Recent Documents
/// sits.
#[derive(Clone, Copy)]
pub(in crate::app) struct StartPanels {
    pub recent: bool,
    /// Recent Documents in the middle, as wide as the page allows.
    pub recent_centre: bool,
    pub tutorials: bool,
    pub discussions: bool,
}

pub(super) fn start_page_content<'a>(page: &StartPage<'a>, avail_w: f32) -> Element<'a, Message> {
    let StartPage {
        patrons,
        videos,
        videos_loading,
        video_thumbs,
        discussions,
        discussions_loading,
        recents,
        pinned,
        thumbs,
        recent_limit,
        recent_limit_input,
        recent_view,
        ref action_width_out,
        active,
        templates,
        shown,
    } = *page;
    let show_recent = shown.recent;
    // In that narrow column the buttons stack, one full-width button per
    // row (#4919); elsewhere they flow in rows at their own width.
    let stacked = show_recent && shown.recent_centre;
    let content = welcome_column(stacked, templates, action_width_out);

    // Collapse side panels one at a time as width shrinks: Tutorials first,
    // then Discussions, Supporters, and Recent Documents last. Without room
    // for Recent Documents the page turns into tabs (`compact`).
    let measured_action_w =
        f32::from_bits(action_width_out.load(std::sync::atomic::Ordering::Relaxed));
    let avail = (avail_w - 16.0).max(0.0); // minus the page's l/r padding
    // Recent Documents in the middle wants room for more than one column.
    let centre = show_recent && shown.recent_centre;
    // Beside it, New/Open is a column as wide as the Supporters one, its
    // buttons wrapping (#4919).
    let welcome_wide_min = if centre {
        START_PANEL_W
    } else {
        measured_action_w.max(360.0)
    };
    let recent_min_w = if centre { START_PANEL_W * 2.0 } else { START_PANEL_W };
    let panel_widths = [recent_min_w, START_PANEL_W, START_PANEL_W, START_PANEL_W];
    // A panel hidden in Options takes no room.
    let mut panel_visible = [show_recent, shown.tutorials, shown.discussions, true];
    let required_width = |visible: &[bool; 4]| {
        let visible_panels = visible.iter().filter(|&&shown| shown).count();
        welcome_wide_min
            + panel_widths
                .iter()
                .zip(visible)
                .filter_map(|(width, shown)| shown.then_some(*width))
                .sum::<f32>()
            + visible_panels as f32 * 16.0
    };
    // Re-measure after every collapse. There are no independent breakpoints:
    // the available width and the panels' preferred widths decide the state.
    for panel in [1usize, 2, 3, 0] {
        if required_width(&panel_visible) <= avail {
            break;
        }
        panel_visible[panel] = false;
    }
    let compact = show_recent && !panel_visible[0];
    // Side panels keep their width beside the page; on a tab they fill it.
    let side_w = if compact {
        iced::Length::Fill
    } else {
        iced::Length::Fixed(START_PANEL_W)
    };

    let recent = show_recent.then(|| {
        recent_files_panel(
            recents,
            pinned,
            thumbs,
            recent_limit,
            recent_limit_input,
            recent_view,
            if compact || centre {
                iced::Length::Fill
            } else {
                iced::Length::Fixed(START_PANEL_W)
            },
        )
    });
    // With Recent Documents in the middle, New/Open is a narrow column.
    // Scrolls when a small screen or a large UI scale leaves it too short
    // (#5312).
    let welcome: Element<'a, Message> = container(scrollable(content).height(Fill))
        .width(if centre && !compact {
            iced::Length::Fixed(welcome_wide_min)
        } else {
            Fill
        })
        .height(Fill)
        .into();
    let videos_panel = start_videos_panel(videos, videos_loading, video_thumbs, side_w);
    let discussions_panel = start_discussions_panel(discussions, discussions_loading, side_w);
    let supporters = start_supporters_panel(patrons, side_w);

    let body: Element<'a, Message> = if !compact {
        // The panels side by side: Recent Documents first, or after New/Open
        // when it sits in the middle.
        let (first, second) = if centre {
            (Some(welcome), recent)
        } else {
            (recent, Some(welcome))
        };
        let row = first
            .into_iter()
            .chain(panel_visible[1].then_some(videos_panel))
            .chain(second)
            .chain(panel_visible[2].then_some(discussions_panel))
            .chain(panel_visible[3].then_some(supporters));
        iced::widget::Row::with_children(row)
            .spacing(crate::ui::style::start_metrics::GAP_XL)
            .height(Fill)
            .into()
    } else {
        let panels = StartPanelViews { recent, welcome, videos_panel, discussions_panel, supporters };
        start_sections(active, shown, panels)
    };

    container(body)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(crate::ui::style::chrome::page(theme))),
            ..Default::default()
        })
        .padding(iced::Padding {
            top: 16.0,
            right: 8.0,
            bottom: 16.0,
            left: 8.0,
        })
        .width(Fill)
        .height(Fill)
        .into()
}

/// Width of the Start page's side panels.
const START_PANEL_W: f32 = 280.0;

/// A Start page button's label.
fn start_label<'a>(label: String, fill: iced::Length) -> iced::widget::Text<'a> {
    text(label)
        .size(crate::ui::style::start_metrics::ACTION_TEXT)
        .width(fill)
        .align_x(iced::alignment::Horizontal::Center)
}

/// Plain outlined button (Open / New / Help / Contribute).
fn outline_button<'a>(label: String, msg: Message, fill: iced::Length) -> button::Button<'a, Message> {
    button(start_label(label, fill))
        .on_press(msg)
        .width(fill)
        .padding(crate::ui::style::start_metrics::ACTION_PAD)
        .style(move |theme: &Theme, status| {
            let pair = match status {
                button::Status::Hovered => iced::theme::palette::Pair::new(
                    crate::ui::style::chrome::hover(theme),
                    crate::ui::style::chrome::strong(theme),
                ),
                _ => iced::theme::palette::Pair::new(
                    crate::ui::style::chrome::panel(theme),
                    crate::ui::style::chrome::text(theme),
                ),
            };
            start_action_shape(button::Style {
                background: Some(Background::Color(pair.color)),
                text_color: pair.text,
                border: Border {
                    color: crate::ui::style::chrome::border(theme),
                    width: crate::ui::style::kit_metrics::line(),
                    ..Default::default()
                },
                ..Default::default()
            })
        })
}

/// Donate — the prominent call-to-action, using the theme's danger role.
fn donate_button<'a>(fill: iced::Length) -> button::Button<'a, Message> {
    button(
        container(
            row![
                crate::ui::icons::themed_danger_text(crate::ui::icons::HEART, 14.0),
                text(crate::tr!("start", "donate"))
                    .size(crate::ui::style::start_metrics::ACTION_TEXT),
            ]
            .spacing(5)
            .align_y(iced::Center),
        )
        .center_x(fill),
    )
    .width(fill)
    .on_press(Message::Ribbon(RibbonMsg::ToolClick {
        tool_id: "DONATE".to_string(),
        event: crate::modules::ModuleEvent::Command("DONATE".to_string()),
    }))
    .padding(crate::ui::style::start_metrics::ACTION_PAD)
    .style(|theme: &Theme, status| start_action_shape(button::danger(theme, status)))
}

/// The link to the subreddit.
fn reddit_button<'a>(fill: iced::Length) -> button::Button<'a, Message> {
    button(
        container(
            row![
                iced::widget::svg(iced::widget::svg::Handle::from_memory(include_bytes!(
                    "../../../assets/icons/reddit.svg"
                )))
                .width(crate::ui::style::start_metrics::ACTION_ICON)
                .height(crate::ui::style::start_metrics::ACTION_ICON),
                text("r/OpenCADStudio").size(crate::ui::style::start_metrics::ACTION_TEXT),
            ]
            .spacing(7)
            .align_y(iced::Center),
        )
        .center_x(fill),
    )
    .width(fill)
    .on_press(Message::FileOpen(FileOpenMsg::OpenUrl(
        "https://www.reddit.com/r/OpenCADStudio/".to_string(),
    )))
    .padding(crate::ui::style::start_metrics::ACTION_PAD)
    .style(|theme: &Theme, status| {
        let pair = match status {
            button::Status::Hovered => iced::theme::palette::Pair::new(
                crate::ui::style::chrome::hover(theme),
                crate::ui::style::chrome::strong(theme),
            ),
            _ => iced::theme::palette::Pair::new(
                crate::ui::style::chrome::panel(theme),
                crate::ui::style::chrome::text(theme),
            ),
        };
        start_action_shape(button::Style {
            background: Some(Background::Color(pair.color)),
            text_color: pair.text,
            border: Border {
                color: Color::from_rgb8(255, 69, 0),
                width: crate::ui::style::kit_metrics::line(),
                ..Default::default()
            },
            ..Default::default()
        })
    })
}

/// A row of buttons: stacked in the narrow column, else flowing.
fn button_flow<'a>(
    items: Vec<Element<'a, Message>>,
    row_h: f32,
    stacked: bool,
    action_width_out: &std::sync::Arc<std::sync::atomic::AtomicU32>,
) -> Element<'a, Message> {
    if stacked {
        column(items)
            .spacing(crate::ui::style::start_metrics::GAP)
            .padding([0.0, 16.0])
            .width(Fill)
            .into()
    } else {
        WrapFlow::new(items)
            .spacing_x(crate::ui::style::start_metrics::ACTION_GAP)
            .row_h(row_h)
            .report_natural_width(action_width_out.clone())
            .into()
    }
}

/// The templates beside the default one, then Browse (NEW asks for a
/// .dwt, .dwg or .dxf); straight to NEW when there is no such folder.
fn new_from_template<'a>(
    templates: Option<&'a [std::path::PathBuf]>,
    fill: iced::Length,
) -> Element<'a, Message> {
    let head = outline_button(
        crate::tr!("start", "new-from-template"),
        Message::StartPage(StartPageMsg::StartTemplates(templates.is_none())),
        fill,
    );
    match templates {
        Some(templates) => {
            let mut list = column![].spacing(1);
            for path in templates {
                // A plain drawing keeps its extension: it can have
                // the name of a template beside it.
                let template = path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dwt"));
                let name = if template { path.file_stem() } else { path.file_name() }
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                list = list.push(
                    button(text(name).size(crate::ui::style::text::UI_TITLE))
                        .on_press(Message::DocumentFile(DocumentFileMsg::NewFromTemplate(Some(path.clone()))))
                        .style(crate::ui::kit::dropdown_row_style)
                        .padding(crate::ui::style::start_metrics::ROW_PAD)
                        .width(Fill),
                );
            }
            list = list.push(
                button(text(crate::t!("Browse...")).size(crate::ui::style::text::UI_TITLE))
                    .on_press(Message::Ribbon(RibbonMsg::ToolClick {
                        tool_id: "NEW".to_string(),
                        event: crate::modules::ModuleEvent::Command("NEW".to_string()),
                    }))
                    .style(crate::ui::kit::dropdown_row_style)
                    .padding(crate::ui::style::start_metrics::ROW_PAD)
                    .width(Fill),
            );
            let height = ((templates.len() + 1) as f32
                * crate::ui::style::start_metrics::TEMPLATE_ROW_H)
                .min(360.0);
            let popup = container(scrollable(list).height(height))
                .style(crate::ui::kit::menu::frame_style)
                .padding(2);
            crate::ui::drop_down_fit::drop_down_fit(
                iced_aw::DropDown::new(head, popup, true)
                    .width(iced::Length::Fixed(
                        crate::ui::style::start_metrics::TEMPLATE_LIST_W,
                    ))
                    .alignment(iced_aw::drop_down::Alignment::Bottom)
                    .offset(2.0)
                    .on_dismiss(Message::StartPage(StartPageMsg::StartTemplates(false))),
            )
        }
        None => head.into(),
    }
}

/// The other places the Start page leads to.
fn secondary_buttons<'a>(fill: iced::Length) -> Vec<Element<'a, Message>> {
    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut secondary_items: Vec<Element<'a, Message>> = vec![
        outline_button(
            crate::tr!("start", "send-feedback"),
            Message::Ribbon(RibbonMsg::ToolClick {
                tool_id: "REPORT".to_string(),
                event: crate::modules::ModuleEvent::Command("REPORT".to_string()),
            }),
            fill,
        )
        .into(),
        outline_button(crate::tr!("action", "options"), Message::Options(OptionsMsg::Open), fill).into(),
    ];
    secondary_items
        .push(outline_button(crate::tr!("action", "plugins"), Message::Plugin(PluginMsg::ManagerOpen), fill).into());
    // The web build is already in the browser, so only the desktop offers a
    // link to the web version.
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Filled with the active theme's primary colour.
        secondary_items.push(
            button(start_label(crate::t!("OCS Web").to_string(), fill))
                .width(fill)
                .on_press(Message::Ribbon(RibbonMsg::ToolClick {
                    tool_id: "WEBVERSION".to_string(),
                    event: crate::modules::ModuleEvent::Command("WEBVERSION".to_string()),
                }))
                .padding(crate::ui::style::start_metrics::ACTION_PAD)
                .style(|theme: &Theme, status| start_action_shape(button::primary(theme, status)))
                .into(),
        );
    }
    #[cfg(target_arch = "wasm32")]
    secondary_items.push(
        button(start_label(crate::t!("OCS Desktop").to_string(), fill))
            .width(fill)
            .on_press(Message::FileOpen(FileOpenMsg::OpenUrl(
                "https://github.com/HakanSeven12/OpenCADStudio/releases/latest".to_string(),
            )))
            .padding(crate::ui::style::start_metrics::ACTION_PAD)
            .style(|theme: &Theme, status| start_action_shape(button::primary(theme, status)))
            .into(),
    );
    secondary_items
}

/// New/Open: the headline, the buttons and the sponsors.
fn welcome_column<'a>(
    stacked: bool,
    templates: Option<&'a [std::path::PathBuf]>,
    action_width_out: &std::sync::Arc<std::sync::atomic::AtomicU32>,
) -> iced::widget::Column<'a, Message> {
    // With Recent Documents in the middle, the left column is as narrow as
    // the Supporters column (#4919), so the headline steps down to fit it.
    let headline = text("Open CAD Studio")
        .size(if stacked {
            crate::ui::style::start_metrics::HEADLINE * 0.75
        } else {
            crate::ui::style::start_metrics::HEADLINE
        })
        .style(start_primary_style);
    let fill = if stacked { Fill } else { iced::Length::Shrink };
    let primary_row = button_flow(
        vec![
            outline_button(crate::tr!("start", "new-drawing"), Message::Tab(TabMsg::New), fill).into(),
            new_from_template(templates, fill),
            outline_button(
                crate::tr!("start", "open-file"),
                Message::FileOpen(FileOpenMsg::OpenFile),
                fill,
            )
            .into(),
            donate_button(fill).into(),
        ],
        48.0,
        stacked,
        action_width_out,
    );
    let secondary_row = button_flow(secondary_buttons(fill), 44.0, stacked, action_width_out);

    let sponsors = column![
        text(crate::tr!("start", "sponsors")).size(crate::ui::style::start_metrics::SECTION_TITLE),
        mouse_area(
            container(
                iced::widget::svg(iced::widget::svg::Handle::from_memory(include_bytes!(
                    "../../../assets/sponsors/openaec-logo-dark-on-light.svg"
                )))
                .width(Fill)
                .height(iced::Length::Fixed(
                    crate::ui::style::start_metrics::SPONSOR_H
                ))
                .content_fit(iced::ContentFit::Contain),
            )
            .width(Fill.max(300.0)),
        )
        .interaction(iced::mouse::Interaction::Pointer)
        .on_press(Message::FileOpen(FileOpenMsg::OpenUrl("https://open-aec.com/".to_string()))),
    ]
    .spacing(crate::ui::style::start_metrics::GAP_L)
    .align_x(iced::alignment::Horizontal::Center)
    .padding([0.0, if stacked { 16.0 } else { 0.0 }])
    .width(Fill);
    column![
        Space::new().height(iced::Length::Fixed(28.0)),
        container(headline).center_x(Fill),
        Space::new().height(iced::Length::Fixed(22.0)),
        container(primary_row).center_x(Fill),
        Space::new().height(iced::Length::Fixed(crate::ui::style::start_metrics::GAP_L)),
        container(secondary_row).center_x(Fill),
        Space::new().height(iced::Length::Fixed(crate::ui::style::start_metrics::GAP_L)),
        container(reddit_button(fill))
            .center_x(Fill)
            .padding([0.0, if stacked { 16.0 } else { 0.0 }]),
        Space::new().height(iced::Length::Fixed(20.0)),
        sponsors,
        Space::new().height(iced::Length::Fixed(52.0)),
    ]
    .spacing(0)
    .width(Fill)
}

/// Tutorial-videos rail: the official playlist, fetched at boot (cached on
/// disk) — thumbnail card + title per video, click opens the browser.
fn start_videos_panel<'a>(
    videos: &'a [crate::videos::VideoEntry],
    videos_loading: bool,
    video_thumbs: &'a std::collections::HashMap<String, iced::widget::image::Handle>,
    side_w: iced::Length,
) -> Element<'a, Message> {
    const VIDEO_PANEL_PADDING: f32 = 16.0;
    const VIDEO_SCROLL_GUTTER: f32 = 14.0;
    // Derive the 16:9 cover box from the actual shared list width so the
    // whole thumbnail remains visible when that width changes.
    let thumb_h = (START_PANEL_W - VIDEO_PANEL_PADDING * 2.0 - VIDEO_SCROLL_GUTTER) * 9.0 / 16.0;
    let mut list = column![text(crate::tr!("start", "tutorials"))
        .size(crate::ui::style::start_metrics::SECTION_TITLE)]
    .spacing(crate::ui::style::start_metrics::GAP_L)
    .width(Fill)
    // Keep the scrollbar off the thumbnails.
    .padding(iced::Padding {
        right: VIDEO_SCROLL_GUTTER,
        ..iced::Padding::ZERO
    });
    for v in videos {
        let mut card = column![]
            .spacing(crate::ui::style::start_metrics::GAP)
            .width(Fill);
        if let Some(handle) = video_thumbs.get(&v.id) {
            card = card.push(
                container(
                    iced::widget::image(handle.clone())
                        .width(Fill)
                        .height(iced::Length::Fixed(thumb_h))
                        .content_fit(iced::ContentFit::Contain),
                )
                .width(Fill)
                .height(iced::Length::Fixed(thumb_h))
                .style(|theme: &Theme| container::Style {
                    border: Border {
                        color: crate::ui::style::chrome::border(theme),
                        width: crate::ui::style::kit_metrics::line(),
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                })
                .clip(true),
            );
        }
        card = card.push(
            text(v.title.clone())
                .size(crate::ui::style::text::UI_LARGE)
                .style(start_muted_style),
        );
        list = list.push(
            mouse_area(card)
                .interaction(iced::mouse::Interaction::Pointer)
                .on_press(Message::FileOpen(FileOpenMsg::OpenUrl(crate::videos::watch_url(&v.id)))),
        );
    }
    if videos.is_empty() {
        let note = if videos_loading {
            crate::tr!("start", "loading-videos")
        } else {
            crate::tr!("start", "videos-online")
        };
        list = list.push(
            text(note)
                .size(crate::ui::style::text::UI_LARGE)
                .style(start_muted_style),
        );
    }
    let playlist_btn = mouse_area(
        container(
            text(crate::tr!("start", "open-playlist")).size(crate::ui::style::text::UI_LARGE),
        )
        .padding(crate::ui::style::start_metrics::TAB_PAD)
        .width(Fill)
        .center_x(Fill)
        .style(|theme: &Theme| {
            let pair = theme.palette().danger.base;
            container::Style {
                background: Some(Background::Color(pair.color)),
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: 6.0.into(),
                },
                text_color: Some(pair.text),
                ..Default::default()
            }
        }),
    )
    .interaction(iced::mouse::Interaction::Pointer)
    .on_press(Message::FileOpen(FileOpenMsg::OpenUrl(crate::videos::PLAYLIST_URL.to_string())));
    container(column![
        iced::widget::scrollable(list).height(Fill),
        Space::new().height(iced::Length::Fixed(
            crate::ui::style::start_metrics::SECTION_GAP
        )),
        playlist_btn,
    ])
    .width(side_w)
    .height(Fill)
    .padding(VIDEO_PANEL_PADDING)
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(crate::ui::style::chrome::panel(theme))),
        border: Border {
            color: crate::ui::style::chrome::border(theme),
            width: crate::ui::style::kit_metrics::line(),
            radius: 8.0.into(),
        },
        ..Default::default()
    })
    .into()
}

/// GitHub Discussions rail. Native builds refresh from GitHub's public feed;
/// web builds read the CI-generated snapshot. Both sources mark pinned
/// discussions and sort them before the rest of the list.
fn start_discussions_panel<'a>(
    discussions: &'a [crate::discussions::DiscussionEntry],
    discussions_loading: bool,
    side_w: iced::Length,
) -> Element<'a, Message> {
    let mut list = column![text(crate::tr!("start", "discussions"))
        .size(crate::ui::style::start_metrics::SECTION_TITLE)]
    .spacing(crate::ui::style::start_metrics::GAP_M)
    .width(Fill);
    for discussion in discussions {
        let mut meta = iced::widget::row![text(format!("#{}", discussion.number))
            .size(crate::ui::style::text::UI_SMALL)
            .style(start_muted_style),]
        .spacing(crate::ui::style::start_metrics::GAP)
        .align_y(iced::Center);
        if discussion.pinned {
            meta = meta.push(
                text(crate::tr!("start", "pinned"))
                    .size(crate::ui::style::text::UI_SMALL)
                    .style(start_primary_style),
            );
        }
        if !discussion.author.is_empty() {
            meta = meta.push(
                text(format!("@{}", discussion.author))
                    .size(crate::ui::style::text::UI_SMALL)
                    .style(start_muted_style),
            );
        }
        let card = container(
            column![
                text(discussion.title.clone()).size(crate::ui::style::text::UI_LARGE),
                meta,
            ]
            .spacing(crate::ui::style::start_metrics::GAP_S),
        )
        .padding([8, 10])
        .width(Fill)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(
                crate::ui::style::chrome::page(theme).scale_alpha(0.42),
            )),
            border: Border {
                color: crate::ui::style::chrome::border(theme),
                width: crate::ui::style::kit_metrics::line(),
                radius: 6.0.into(),
            },
            ..Default::default()
        });
        list = list.push(
            mouse_area(card)
                .interaction(iced::mouse::Interaction::Pointer)
                .on_press(Message::FileOpen(FileOpenMsg::OpenUrl(discussion.url.clone()))),
        );
    }
    if discussions.is_empty() {
        let note = if discussions_loading {
            crate::tr!("start", "loading-discussions")
        } else {
            crate::tr!("start", "discussions-online")
        };
        list = list.push(
            text(note)
                .size(crate::ui::style::text::UI_LARGE)
                .style(start_muted_style),
        );
    }
    let open_btn = mouse_area(
        container(
            text(crate::tr!("start", "open-discussions"))
                .size(crate::ui::style::text::UI_LARGE),
        )
        .padding(crate::ui::style::start_metrics::TAB_PAD)
        .width(Fill)
        .center_x(Fill)
        .style(|theme: &Theme| {
            let pair = iced::theme::palette::Pair::new(
                crate::ui::style::chrome::accent(theme),
                crate::ui::style::chrome::on_accent(theme),
            );
            container::Style {
                background: Some(Background::Color(pair.color)),
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: 6.0.into(),
                },
                text_color: Some(pair.text),
                ..Default::default()
            }
        }),
    )
    .interaction(iced::mouse::Interaction::Pointer)
    .on_press(Message::FileOpen(FileOpenMsg::OpenUrl(
        crate::discussions::DISCUSSIONS_URL.to_string(),
    )));
    container(column![
        iced::widget::scrollable(list).height(Fill),
        Space::new().height(iced::Length::Fixed(
            crate::ui::style::start_metrics::SECTION_GAP
        )),
        open_btn,
    ])
    .width(side_w)
    .height(Fill)
    .padding(crate::ui::style::start_metrics::CARD_PAD)
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(crate::ui::style::chrome::panel(theme))),
        border: Border {
            color: crate::ui::style::chrome::border(theme),
            width: crate::ui::style::kit_metrics::line(),
            radius: 8.0.into(),
        },
        ..Default::default()
    })
    .into()
}

/// Right rail: Patreon supporters, fetched at boot. When the list is empty
/// (no token configured / offline) only the "Support on Patreon" button
/// shows, so the rail always invites support.
fn start_supporters_panel<'a>(patrons: &'a [(String, i64)], side_w: iced::Length) -> Element<'a, Message> {
    let mut list = column![
        text(crate::tr!("start", "supporters"))
            .size(crate::ui::style::start_metrics::SECTION_TITLE),
        Space::new().height(iced::Length::Fixed(
            crate::ui::style::start_metrics::SECTION_GAP
        )),
    ]
    .spacing(crate::ui::style::start_metrics::GAP)
    .padding(iced::Padding {
        right: 12.0,
        ..iced::Padding::ZERO
    })
    .width(Fill);
    for (name, cents) in patrons {
        // Patreon payments are normalized to USD cents while the list is
        // generated; hand-maintained entries use USD cents as well.
        let amount = format!("${:.2}", *cents as f64 / 100.0);
        list = list.push(
            iced::widget::row![
                text(name)
                    .size(crate::ui::style::text::UI_LARGE)
                    .style(start_muted_style)
                    .width(Fill),
                text(amount)
                    .size(crate::ui::style::text::UI_LARGE)
                    .style(start_muted_style),
            ]
            .spacing(crate::ui::style::start_metrics::GAP),
        );
    }
    let support_btn = mouse_area(
        container(
            iced::widget::row![
                crate::ui::icons::themed_danger_text(crate::ui::icons::HEART, 13.0),
                text(crate::tr!("start", "support-on-patreon"))
                    .size(crate::ui::style::text::UI_LARGE),
            ]
            .spacing(crate::ui::style::start_metrics::GAP)
            .align_y(iced::Center),
        )
        .padding(crate::ui::style::start_metrics::TAB_PAD)
        .width(Fill)
        .center_x(Fill)
        .style(|theme: &Theme| {
            let pair = theme.palette().danger.base;
            container::Style {
                background: Some(Background::Color(pair.color)),
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: 6.0.into(),
                },
                text_color: Some(pair.text),
                ..Default::default()
            }
        }),
    )
    .interaction(iced::mouse::Interaction::Pointer)
    .on_press(Message::FileOpen(FileOpenMsg::OpenUrl(
        "https://patreon.com/HakanSeven12".to_string(),
    )));
    container(column![
        iced::widget::scrollable(list).height(Fill),
        Space::new().height(iced::Length::Fixed(
            crate::ui::style::start_metrics::SECTION_GAP
        )),
        support_btn,
    ])
    .width(side_w)
    .height(Fill)
    .padding(crate::ui::style::start_metrics::PANEL_PAD)
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(crate::ui::style::chrome::panel(theme))),
        border: Border {
            color: crate::ui::style::chrome::border(theme),
            width: crate::ui::style::kit_metrics::line(),
            radius: 8.0.into(),
        },
        ..Default::default()
    })
    .into()
}

/// The Start page's panels, built and ready to place.
struct StartPanelViews<'a> {
    recent: Option<Element<'a, Message>>,
    welcome: Element<'a, Message>,
    videos_panel: Element<'a, Message>,
    discussions_panel: Element<'a, Message>,
    supporters: Element<'a, Message>,
}

/// The narrow Start page: one panel at a time, picked by tabs.
fn start_sections<'a>(
    active: crate::app::StartSection,
    shown: StartPanels,
    panels: StartPanelViews<'a>,
) -> Element<'a, Message> {
    let StartPanelViews { recent, welcome, videos_panel, discussions_panel, supporters } = panels;
    let tab_btn = |label: String, section: crate::app::StartSection| {
        let is_active = active == section;
        button(text(label).size(crate::ui::style::start_metrics::ACTION_TEXT))
            .on_press(Message::StartPage(StartPageMsg::StartSectionSelect(section)))
            .padding([8, 18])
            .style(move |theme: &Theme, status| {
                let pair = match (is_active, status) {
                    (true, _) => Some(iced::theme::palette::Pair::new(
                        crate::ui::style::chrome::lit(theme),
                        crate::ui::style::chrome::strong(theme),
                    )),
                    (false, button::Status::Hovered) => {
                        Some(iced::theme::palette::Pair::new(
                            crate::ui::style::chrome::hover(theme),
                            crate::ui::style::chrome::strong(theme),
                        ))
                    }
                    _ => None,
                };
                button::Style {
                    background: pair.map(|p| Background::Color(p.color)),
                    text_color: pair
                        .map(|p| p.text)
                        .unwrap_or(crate::ui::style::readable::muted_text(theme)),
                    border: Border {
                        color: if is_active {
                            crate::ui::style::chrome::accent(theme)
                        } else {
                            Color::TRANSPARENT
                        },
                        width: if is_active { 1.0 } else { 0.0 },
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                }
            })
    };
    let recent_tab = recent.is_some().then(|| {
        tab_btn(
            crate::tr!("start", "recent-files"),
            crate::app::StartSection::Recent,
        )
        .into()
    });
    // Panels hidden in Options have no tab.
    let videos_tab = shown.tutorials.then(|| {
        tab_btn(crate::tr!("start", "videos"), crate::app::StartSection::Videos).into()
    });
    let discussions_tab = shown.discussions.then(|| {
        tab_btn(
            crate::tr!("start", "discussions"),
            crate::app::StartSection::Discussions,
        )
        .into()
    });
    let tab_bar = Row::with_children(
        recent_tab
            .into_iter()
            .chain(videos_tab)
            .chain([
                tab_btn(crate::tr!("start", "welcome"), crate::app::StartSection::Welcome).into(),
            ])
            .chain(discussions_tab)
            .chain([tab_btn(
                crate::tr!("start", "supporters"),
                crate::app::StartSection::Supporters,
            )
            .into()]),
    )
    .spacing(crate::ui::style::start_metrics::GAP)
    .align_y(iced::Center)
    .wrap()
    .vertical_spacing(0.0);
    let section_body: Element<'a, Message> = match (active, recent) {
        (crate::app::StartSection::Recent, Some(recent)) => container(recent)
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .into(),
        (crate::app::StartSection::Recent, None) => welcome,
        (crate::app::StartSection::Videos, _) if !shown.tutorials => welcome,
        (crate::app::StartSection::Discussions, _) if !shown.discussions => welcome,
        (crate::app::StartSection::Videos, _) => container(videos_panel)
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .into(),
        (crate::app::StartSection::Welcome, _) => welcome,
        (crate::app::StartSection::Discussions, _) => container(discussions_panel)
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .into(),
        (crate::app::StartSection::Supporters, _) => container(supporters)
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .into(),
    };
    column![
        container(tab_bar).center_x(Fill),
        Space::new().height(iced::Length::Fixed(
            crate::ui::style::start_metrics::SECTION_GAP
        )),
        section_body,
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

// ── Recent Documents panel (Start tab left rail) ──────────────────────────
//
// Slots into the same `row![properties_el, viewport_stack]` position the
// Properties panel normally occupies, but only when the active tab is the
// Start tab. The list is restored from disk at boot and re-saved on every
// open — entries persist across sessions.
/// Recent files as tiles: small thumbnails wrapping across the panel, or one
/// large preview per row. A tile opens its file; the list view keeps the
/// remove buttons.
/// The pin toggle of a recent document: a filled pin while it is pinned.
fn recent_pin_button<'a>(path: &std::path::Path, pinned: bool) -> Element<'a, Message> {
    let icon = if pinned {
        crate::ui::icons::PIN_ACTIVE
    } else {
        crate::ui::icons::PIN
    };
    let tip = if pinned {
        crate::tr!("start", "unpin")
    } else {
        crate::tr!("start", "pin")
    };
    iced::widget::tooltip(
        button(crate::ui::icons::themed_secondary(icon, 12.0))
            .on_press(Message::Recent(RecentMsg::TogglePin(path.to_path_buf())))
            .padding([4, 6])
            .style(|theme: &Theme, status| button::Style {
                background: matches!(status, button::Status::Hovered)
                    .then_some(Background::Color(crate::ui::style::chrome::hover(theme))),
                text_color: crate::ui::style::chrome::text(theme),
                border: Border {
                    radius: 3.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
        container(text(tip).size(crate::ui::style::text::UI))
            .padding(crate::ui::style::start_metrics::CHIP_PAD)
            .style(container::rounded_box),
        iced::widget::tooltip::Position::Bottom,
    )
    .into()
}

/// Right-click actions for a recent file (#5357): open it, pin or unpin
/// it, take it off the list, or take every file that is not pinned off it
/// (the files themselves stay on disk).
pub(super) fn recent_context_menu(
    path: std::path::PathBuf,
    pinned: bool,
    any_unpinned: bool,
) -> Element<'static, Message> {
    use crate::ui::kit::menu::Item;
    let pin = if pinned {
        crate::tr!("start", "unpin")
    } else {
        crate::tr!("start", "pin")
    };
    crate::ui::kit::menu::view(vec![
        Item::new(t!("Open"), Message::FileOpen(FileOpenMsg::OpenRecent(path.clone()))),
        Item::new(pin, Message::Recent(RecentMsg::TogglePin(path.clone()))),
        Item::Separator,
        Item::new(t!("Remove from List"), Message::Recent(RecentMsg::Remove(path))),
        Item::new(
            crate::tr!("start", "clear-unpinned"),
            Message::Recent(RecentMsg::ClearUnpinned),
        )
        .enabled(any_unpinned),
    ])
}

/// The line between the pinned recent files and the others, when there are
/// both.
fn recent_pinned_rule<'a>() -> Element<'a, Message> {
    container(iced::widget::Space::new())
        .width(Fill)
        .height(crate::ui::style::kit_metrics::line())
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(crate::ui::style::chrome::border(theme))),
            ..Default::default()
        })
        .into()
}

/// Takes one file off the recent list.
fn recent_remove_button<'a>(path: &std::path::Path) -> Element<'a, Message> {
    button(crate::ui::icons::themed_secondary(crate::ui::icons::CLOSE, 11.0))
        .on_press(Message::Recent(RecentMsg::Remove(path.to_path_buf())))
        .padding([4, 8])
        .style(|theme: &Theme, status| {
            let palette = theme.palette();
            button::Style {
                background: matches!(status, button::Status::Hovered)
                    .then_some(Background::Color(palette.danger.weak.color)),
                text_color: crate::ui::style::readable::muted_text(theme),
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            }
        })
        .into()
}

/// The width of a tile in the Icons view: its name, cut in the middle, with
/// the pin and remove buttons at its right.
const ICON_TILE_W: f32 = 176.0;

/// A large-preview tile: as wide as a side panel's content, so the side
/// panel shows one per row and the middle a grid (#4919).
const PREVIEW_TILE_W: f32 = 228.0;

fn recent_tiles<'a>(
    recents: &'a [std::path::PathBuf],
    pinned: usize,
    thumbs: &'a std::collections::HashMap<std::path::PathBuf, Option<iced::widget::image::Handle>>,
    large: bool,
) -> iced::widget::Column<'a, Message> {
    let (thumb_w, thumb_h, tile_w) = if large {
        (
            Fill,
            iced::Length::Fixed(crate::ui::style::start_metrics::TILE_PREVIEW_H),
            iced::Length::Fixed(PREVIEW_TILE_W),
        )
    } else {
        (
            iced::Length::Fixed(crate::ui::style::start_metrics::SMALL_TILE_W),
            iced::Length::Fixed(crate::ui::style::start_metrics::SMALL_TILE_H),
            iced::Length::Fixed(ICON_TILE_W),
        )
    };
    let tile = |(i, path): (usize, &'a std::path::PathBuf)| -> Element<'a, Message> {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let picture: Element<'a, Message> = match thumbs.get(path).and_then(|o| o.as_ref()) {
            // Rounded inside the frame's corners (#4886).
            Some(h) => iced::widget::image(h.clone())
                .content_fit(iced::ContentFit::Contain)
                .border_radius(3.0)
                .width(Fill)
                .height(Fill)
                .into(),
            // No preview yet: the document icon over a badge naming the
            // file type, in the theme's colours; the preview replaces it
            // once it loads.
            None => {
                let kind = path
                    .extension()
                    .map(|e| e.to_string_lossy().to_uppercase())
                    .unwrap_or_default();
                let icon = crate::ui::icons::themed_secondary(crate::ui::icons::DOC, if large { 44.0 } else { 24.0 });
                if kind.is_empty() {
                    icon
                } else {
                    let badge = container(text(kind).size(crate::ui::style::text::UI_SMALL))
                        .padding([1.0, 6.0])
                        .style(|theme: &Theme| container::Style {
                            background: Some(Background::Color(crate::ui::style::chrome::surface(theme))),
                            text_color: Some(crate::ui::style::chrome::text(theme)),
                            border: Border {
                                color: crate::ui::style::chrome::border(theme),
                                width: crate::ui::style::kit_metrics::line(),
                                radius: 3.0.into(),
                            },
                            ..Default::default()
                        });
                    column![icon, badge]
                        .spacing(crate::ui::style::start_metrics::GAP_XS)
                        .align_x(iced::Center)
                        .into()
                }
            }
        };
        // The padding keeps the picture inside the frame's border line, which
        // a full-size thumbnail otherwise covers (#4886).
        let picture = container(picture)
            .padding(crate::ui::style::kit_metrics::line() + 1.0)
            .width(thumb_w)
            .height(thumb_h)
            .center_x(thumb_w)
            .center_y(thumb_h)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(crate::ui::style::chrome::page(theme))),
                border: Border {
                    color: crate::ui::style::chrome::border(theme),
                    width: crate::ui::style::kit_metrics::line(),
                    radius: 4.0.into(),
                },
                ..Default::default()
            });
        let mut label = column![row![
            crate::ui::kit::one_line_middle(text(name))
                .size(crate::ui::style::text::UI_LARGE)
                .width(Fill),
            recent_pin_button(path, i < pinned),
            recent_remove_button(path),
        ]
        .spacing(crate::ui::style::start_metrics::GAP_XS)
        .align_y(iced::Center)];
        if large {
            let dir = path
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            label = label.push(
                text(crate::ui::text_util::elide(&dir, 36))
                    .size(crate::ui::style::text::UI_SMALL)
                    .style(start_muted_style),
            );
        }
        let card = button(
            column![
                picture,
                label.spacing(crate::ui::style::start_metrics::GAP_XS)
            ]
            .spacing(crate::ui::style::start_metrics::GAP_S),
        )
        .on_press(Message::FileOpen(FileOpenMsg::OpenRecent(path.clone())))
        .padding(6)
        .width(tile_w)
        .style(|theme: &Theme, status| button::Style {
            background: matches!(status, button::Status::Hovered)
                .then_some(Background::Color(crate::ui::style::chrome::hover(theme))),
            text_color: crate::ui::style::chrome::text(theme),
            border: Border {
                radius: 4.0.into(),
                ..Default::default()
            },
            ..Default::default()
        });
        let menu_path = path.clone();
        ContextMenu::new(card, move || {
            recent_context_menu(menu_path.clone(), i < pinned, recents.len() > pinned)
        }).into()
    };
    let gap = if large {
        crate::ui::style::start_metrics::GAP
    } else {
        crate::ui::style::start_metrics::GAP_S
    };
    let mut tiles: Vec<_> = recents.iter().enumerate().map(tile).collect();
    let others = tiles.split_off(pinned.min(tiles.len()));
    let mut parts = column![].spacing(gap).width(Fill);
    let both = !tiles.is_empty() && !others.is_empty();
    if !tiles.is_empty() {
        parts = parts.push(iced::widget::Row::with_children(tiles).spacing(gap).wrap());
    }
    if both {
        parts = parts.push(recent_pinned_rule());
    }
    if !others.is_empty() {
        parts = parts.push(iced::widget::Row::with_children(others).spacing(gap).wrap());
    }
    parts
}

fn recent_files_panel<'a>(
    recents: &'a [std::path::PathBuf],
    pinned: usize,
    thumbs: &'a std::collections::HashMap<std::path::PathBuf, Option<iced::widget::image::Handle>>,
    limit: usize,
    limit_input: &'a str,
    view: crate::app::RecentView,
    width: iced::Length,
) -> Element<'a, Message> {
    use crate::app::RecentView;
    let title = recent_title_row(recents.len() > pinned, view);

    let body: Element<'a, Message> = if recents.is_empty() {
        container(
            text(crate::tr!("start", "no-recent-files"))
                .size(crate::ui::style::text::UI_LARGE)
                .style(start_muted_style),
        )
        .height(Fill)
        .into()
    } else if view != RecentView::List {
        iced::widget::scrollable(
            recent_tiles(recents, pinned, thumbs, view == RecentView::Preview).padding(iced::Padding {
                right: 12.0,
                ..iced::Padding::ZERO
            }),
        )
        .width(Fill)
        .height(Fill)
        .into()
    } else {
        recent_list(recents, pinned)
    };

    let limit_row = recent_limit_row(limit, limit_input);

    container(
        column![
            title,
            Space::new().height(iced::Length::Fixed(
                crate::ui::style::start_metrics::SECTION_GAP
            )),
            body,
            Space::new().height(iced::Length::Fixed(
                crate::ui::style::start_metrics::SECTION_GAP
            )),
            limit_row,
        ]
        .width(Fill),
    )
    .width(width)
    .height(Fill)
    .padding(crate::ui::style::start_metrics::PANEL_PAD)
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(crate::ui::style::chrome::panel(theme))),
        border: Border {
            color: crate::ui::style::chrome::border(theme),
            width: crate::ui::style::kit_metrics::line(),
            radius: 8.0.into(),
        },
        ..Default::default()
    })
    .into()
}

/// The title with the view-mode toggles on its right.
fn recent_title_row<'a>(any_unpinned: bool, view: crate::app::RecentView) -> Row<'a, Message> {
    use crate::app::RecentView;
    // Title mirrors the Supporters rail: size 15 in the bright text colour,
    // followed by a 12px gap before the content. The view-mode toggles sit
    // on the title's right.
    let mode_button = |icon: &'static [u8], mode: RecentView, tip: String| {
        let active = view == mode;
        iced::widget::tooltip(
            button(crate::ui::icons::themed(icon, 13.0))
                .on_press(Message::StartPage(StartPageMsg::View(mode)))
                .padding([3, 5])
                .style(move |theme: &Theme, status| {
                    let background = if active {
                        Some(crate::ui::style::chrome::lit(theme))
                    } else {
                        matches!(status, button::Status::Hovered)
                            .then_some(crate::ui::style::chrome::hover(theme))
                    };
                    button::Style {
                        background: background.map(Background::Color),
                        text_color: crate::ui::style::chrome::text(theme),
                        border: Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                }),
            container(text(tip).size(crate::ui::style::text::UI))
                .padding(crate::ui::style::start_metrics::CHIP_PAD)
                .style(container::rounded_box),
            iced::widget::tooltip::Position::Bottom,
        )
    };
    row![
        text(crate::tr!("start", "recent-documents"))
            .size(crate::ui::style::start_metrics::SECTION_TITLE)
            .width(Fill),
        mode_button(
            crate::ui::icons::MENU,
            RecentView::List,
            crate::tr!("start", "view-list"),
        ),
        mode_button(
            crate::ui::icons::GRID,
            RecentView::Icons,
            crate::tr!("start", "view-icons"),
        ),
        mode_button(
            crate::ui::icons::PREVIEW,
            RecentView::Preview,
            crate::tr!("start", "view-preview"),
        ),
        iced::widget::tooltip(
            button(crate::ui::icons::themed(crate::ui::icons::CLOSE, 13.0))
                .on_press_maybe(
                    any_unpinned.then_some(Message::Recent(RecentMsg::ClearUnpinned)),
                )
                .padding([3, 5])
                .style(|theme: &Theme, status| button::Style {
                    background: matches!(status, button::Status::Hovered)
                        .then_some(Background::Color(crate::ui::style::chrome::hover(theme))),
                    text_color: crate::ui::style::chrome::text(theme),
                    border: Border {
                        radius: 3.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            container(text(crate::tr!("start", "clear-unpinned")).size(crate::ui::style::text::UI))
                .padding(crate::ui::style::start_metrics::CHIP_PAD)
                .style(container::rounded_box),
            iced::widget::tooltip::Position::Bottom,
        ),
    ]
    .spacing(crate::ui::style::start_metrics::GAP_XS)
    .align_y(iced::Center)
}

/// The recent files as rows of name and folder.
fn recent_list<'a>(recents: &'a [std::path::PathBuf], pinned: usize) -> Element<'a, Message> {
    // Right padding reserves a gutter for the scrollbar so it doesn't sit on
    // top of the row's ✕ remove button.
    let mut col = column![].spacing(0).padding(iced::Padding {
        right: 12.0,
        ..iced::Padding::ZERO
    });
    for (i, path) in recents.iter().enumerate() {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let dir = path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        // Browsers intentionally do not reveal the source folder selected
        // by the user. The reusable copy lives in origin-private browser
        // storage, which is the truthful web equivalent of native's parent
        // directory line.
        #[cfg(target_arch = "wasm32")]
        let dir = if dir.is_empty() {
            crate::tr!("start", "browser-storage")
        } else {
            dir
        };

        // Text only, from the left edge: the Preview view shows the
        // thumbnails. Name and folder stay on one line, cut in the middle
        // to the row's width, so they never run under the pin and remove
        // buttons.
        let path_for_open = path.clone();
        let open_btn = button(
            column![
                crate::ui::kit::one_line_middle(text(name))
                    .size(crate::ui::style::text::UI_LARGE)
                    .width(Fill),
                crate::ui::kit::one_line_middle(text(dir))
                    .size(crate::ui::style::text::UI_SMALL)
                    .style(start_muted_style)
                    .width(Fill),
            ]
            .spacing(crate::ui::style::start_metrics::GAP_XS),
        )
        .on_press(Message::FileOpen(FileOpenMsg::OpenRecent(path_for_open)))
        .padding([6, 12])
        .width(Fill)
        .style(move |theme: &Theme, status| button::Style {
            background: matches!(status, button::Status::Hovered)
                .then_some(Background::Color(crate::ui::style::chrome::hover(theme))),
            text_color: crate::ui::style::chrome::text(theme),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        });

        let menu_path = path.clone();
        let is_pinned = i < pinned;
        if i == pinned && pinned > 0 {
            col = col.push(recent_pinned_rule());
        }
        col = col.push(ContextMenu::new(
            row![open_btn, recent_pin_button(path, is_pinned), recent_remove_button(path)]
                .spacing(0)
                .align_y(iced::Center),
            move || recent_context_menu(menu_path.clone(), is_pinned, recents.len() > pinned),
        ));
    }
    iced::widget::scrollable(col).height(Fill).into()
}

/// Footer: how many recent files to keep — [-] [editable count] [+] with the
/// max shown. The count box takes keyboard input (applied on Enter); the
/// update handler clamps to [MIN, MAX] and persists (see `set_recent_limit`),
/// so an over-max entry snaps to the max.
fn recent_limit_row<'a>(limit: usize, limit_input: &'a str) -> Row<'a, Message> {
    const STEP: usize = 5;
    let step_style = |theme: &Theme, status: button::Status| button::Style {
        background: matches!(status, button::Status::Hovered)
            .then_some(Background::Color(crate::ui::style::chrome::hover(theme))),
        text_color: crate::ui::style::chrome::text(theme),
        border: Border {
            color: crate::ui::style::chrome::border(theme),
            width: crate::ui::style::kit_metrics::line(),
            radius: 4.0.into(),
        },
        ..Default::default()
    };
    // +/- step from whatever is currently shown in the box (mid-edit included).
    let shown = limit_input.parse::<usize>().unwrap_or(limit);
    let count_box = iced::widget::text_input("", limit_input)
        .on_input(|v0| Message::Recent(RecentMsg::LimitInput(v0)))
        .on_submit(Message::StartPage(StartPageMsg::Limit(shown)))
        .size(crate::ui::style::text::UI_TITLE)
        .padding(crate::ui::style::start_metrics::CHIP_PAD)
        .width(iced::Length::Fixed(
            crate::ui::style::start_metrics::THUMB_W,
        ));
    row![
        text(crate::tr!("start", "keep-recent-files"))
            .size(crate::ui::style::text::UI)
            .style(start_muted_style)
            .width(Fill),
        button(crate::ui::icons::themed(crate::ui::icons::MINUS, 11.0))
            .on_press(Message::StartPage(StartPageMsg::Limit(shown.saturating_sub(STEP))))
            .padding(crate::ui::style::start_metrics::BADGE_PAD)
            .style(step_style),
        count_box,
        button(crate::ui::icons::themed(crate::ui::icons::PLUS, 11.0))
            .on_press(Message::StartPage(StartPageMsg::Limit(shown.saturating_add(STEP))))
            .padding(crate::ui::style::start_metrics::BADGE_PAD)
            .style(step_style),
        text(format!("/ {}", crate::app::recent::RECENT_MAX))
            .size(crate::ui::style::text::UI)
            .style(start_muted_style),
    ]
    .spacing(crate::ui::style::start_metrics::GAP)
    .align_y(iced::Center)
}
