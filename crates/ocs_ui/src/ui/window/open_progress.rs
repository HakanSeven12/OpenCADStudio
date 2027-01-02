//! Modal overlay shown while a CAD file is being loaded.
//!
//! Displays the file name, size, current phase, measured progress, and a
//! Cancel button.

use crate::t;
use iced::time::Instant;
use iced::widget::{Space, button, column, container, row, stack, text};
use iced::{Background, Border, Element, Fill, Length, Theme};
use std::borrow::Cow;
use std::sync::atomic::Ordering;

use crate::io::{
    OPEN_PHASE_CACHING, OPEN_PHASE_FINALIZING, OPEN_PHASE_PARSING, OPEN_PHASE_READING,
    OPEN_PHASE_XREF,
};
use crate::ui::message::Message;
use crate::ui::messages::FileOpenMsg;
use std::sync::Arc;

const CARD_WIDTH: f32 = 420.0;
const BAR_TRACK_WIDTH: f32 = 380.0;
const BAR_TRACK_HEIGHT: f32 = 6.0;

fn phase_label(phase: u8) -> Cow<'static, str> {
    match phase {
        OPEN_PHASE_READING => t!("Reading file…"),
        OPEN_PHASE_PARSING => t!("Parsing entities…"),
        OPEN_PHASE_XREF => t!("Loading references…"),
        OPEN_PHASE_CACHING => t!("Building scene caches…"),
        OPEN_PHASE_FINALIZING => t!("Finalizing…"),
        _ => t!("Working…"),
    }
}

pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

struct SavedIfcCanvas<'a> {
    open_id: u64,
    lines: &'a [[[f32; 2]; 2]],
}

#[derive(Default)]
struct SavedIfcCanvasState {
    key: std::cell::Cell<Option<(u64, iced::Color)>>,
    cache: iced::widget::canvas::Cache,
}

impl iced::widget::canvas::Program<Message> for SavedIfcCanvas<'_> {
    type State = SavedIfcCanvasState;

    fn draw(
        &self,
        state: &SavedIfcCanvasState,
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Path, Stroke};
        let ink = theme.palette().background.base.text;
        let key = Some((self.open_id, ink));
        if state.key.replace(key) != key {
            state.cache.clear();
        }
        vec![state.cache.draw(renderer, bounds.size(), |frame| {
            let size = (bounds.height.min(bounds.width) - 12.).max(0.);
            let left = (bounds.width - size) * 0.5;
            let top = (bounds.height - size) * 0.5;
            let point = |[x, y]: [f32; 2]| iced::Point::new(left + size * x, top + size * y);
            let lines = Path::new(|builder| {
                for &[a, b] in self.lines {
                    builder.move_to(point(a));
                    builder.line_to(point(b));
                }
            });
            frame.stroke(&lines, Stroke::default().with_width(0.65).with_color(ink));
        })]
    }
}

pub fn view<'a>(progress: &'a OpenProgress, now: Instant) -> Element<'a, Message> {
    let phase = progress.state.phase.load(Ordering::Acquire);
    let fraction = progress.state.shown(now.saturating_duration_since(progress.started));
    let bar_track = bar(fraction);

    // ── Card body ────────────────────────────────────────────────────────
    let title = text(t!("Opening file")).size(15);

    let name_line = text(format!(
        "{}  ({})",
        progress.name,
        format_size(progress.size_bytes)
    ))
    .size(13)
    .style(|theme: &Theme| iced::widget::text::Style {
        color: Some(crate::ui::style::readable::muted_text(theme)),
    });

    let phase_line = text(format!(
        "{}  {:.0}%",
        phase_label(phase),
        fraction * 100.0
    ))
    .size(12)
    .style(|theme: &Theme| iced::widget::text::Style {
        color: Some(theme.palette().primary.base.color),
    });

    let cancel_btn: Element<'_, Message> = button(text(t!("Cancel")).size(12))
        .on_press(Message::FileOpen(FileOpenMsg::OpenCancel))
        .style(button::danger)
        .padding([4, 14])
        .into();

    let cancel_row: Element<'_, Message> = container(cancel_btn).align_right(Fill).into();

    let mut content = column![title, name_line, bar_track, phase_line];
    if let Some(preview) = progress.state.saved_ifc_preview.get() {
        content = content
            .push(text(t!("Saved IFC projection")).size(12))
            .push(
                iced::widget::canvas(SavedIfcCanvas {
                    open_id: progress.id,
                    lines: preview,
                })
                .width(Fill)
                .height(Length::Fixed(144.)),
            );
    }
    card_over_window(content.push(cancel_row))
}

/// The bar that is filled to `fraction`.
fn bar<'a>(fraction: f32) -> Element<'a, Message> {
    let fill_width = BAR_TRACK_WIDTH * fraction;
    let trailing = (BAR_TRACK_WIDTH - fill_width).max(0.0);

    let bar_fill: Element<'_, Message> = container(
        Space::new()
            .width(Length::Fixed(fill_width))
            .height(Length::Fixed(BAR_TRACK_HEIGHT)),
    )
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(theme.palette().primary.base.color)),
        border: Border {
            radius: 3.0.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .into();

    let bar_value: Element<'_, Message> = row![
        bar_fill,
        Space::new()
            .width(Length::Fixed(trailing))
            .height(Length::Fixed(BAR_TRACK_HEIGHT)),
    ]
    .into();

    container(
        stack![
            container(
                Space::new()
                    .width(Length::Fixed(BAR_TRACK_WIDTH))
                    .height(Length::Fixed(BAR_TRACK_HEIGHT))
            )
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(theme.palette().background.strong.color)),
                border: Border {
                    radius: 3.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
            bar_value,
        ]
        .width(Length::Fixed(BAR_TRACK_WIDTH))
        .height(Length::Fixed(BAR_TRACK_HEIGHT)),
    )
    .into()
}

/// `content` on a card in the middle of the window, which takes no clicks
/// beside it.
fn card_over_window(content: iced::widget::Column<'_, Message>) -> Element<'_, Message> {
    let card = container(
        content
            .spacing(10)
            .width(Length::Fixed(CARD_WIDTH)),
    )
    .padding([18, 22])
    .style(|theme: &Theme| {
        let palette = theme.palette();
        container::Style {
            background: Some(Background::Color(palette.background.weak.color)),
            border: Border {
                color: palette.background.neutral.color,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    });

    // ── Backdrop (click-blocker + dim) ────────────────────────────────────
    // It shows the arrow cursor: the viewport below hides the system cursor
    // for its crosshair, which is not drawn while a drawing opens, so Cancel
    // could not be found. (#1727)
    let backdrop: Element<'_, Message> = iced::widget::mouse_area(
        container(Space::new().width(Fill).height(Fill))
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(
                    theme.palette().background.strong.color.scale_alpha(0.72),
                )),
                ..Default::default()
            })
            .width(Fill)
            .height(Fill),
    )
    .interaction(iced::mouse::Interaction::Idle)
    .into();

    let centered: Element<'_, Message> = container(card)
        .center_x(Fill)
        .center_y(Fill)
        .width(Fill)
        .height(Fill)
        .into();

    stack![backdrop, centered].width(Fill).height(Fill).into()
}

/// A sheet list being published, for as long as it takes: the drawings open
/// and close behind the card.
pub struct PublishProgress<'a> {
    /// The sheet it is at.
    pub sheet: &'a str,
    /// Sheets done, and all of them.
    pub done: usize,
    pub count: usize,
    /// It was asked to stop.
    pub stopping: bool,
}

/// The card of a sheet list being published.
pub fn publish_view(progress: PublishProgress<'_>) -> Element<'_, Message> {
    let PublishProgress { sheet, done, count, stopping } = progress;
    let muted = |theme: &Theme| iced::widget::text::Style {
        color: Some(crate::ui::style::readable::muted_text(theme)),
    };
    let accent = |theme: &Theme| iced::widget::text::Style {
        color: Some(theme.palette().primary.base.color),
    };
    let state = if stopping {
        crate::tr!("plugin-busy", "cancel-asked")
    } else {
        format!("{done} / {count}")
    };
    let cancel = button(text(t!("Cancel")).size(12))
        .on_press_maybe((!stopping).then_some(Message::FileOpen(FileOpenMsg::OpenCancel)))
        .style(button::danger)
        .padding([4, 14]);
    card_over_window(column![
        text(t!("Publishing…")).size(15),
        text(crate::ui::text_util::elide(sheet, 48)).size(13).style(muted),
        bar(done as f32 / count.max(1) as f32),
        text(state).size(12).style(accent),
        container(cancel).align_right(Fill),
    ])
}

/// A small card in the drawing's corner while a save is writing: the
/// drawing's name and a bar that keeps moving (the writer reports no
/// fraction). It takes no clicks, so drafting goes on. (#5320)
pub fn saving_view<'a>(names: &[String], now: Instant) -> Element<'a, Message> {
    const TRACK: f32 = 220.0;
    const SLIDER: f32 = 64.0;
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let elapsed = now.saturating_duration_since(*EPOCH.get_or_init(|| now));
    // Back and forth across the track once every 1.6 s.
    let phase = (elapsed.as_secs_f32() / 1.6).fract();
    let at = (1.0 - (phase * 2.0 - 1.0).abs()) * (TRACK - SLIDER);
    let slider = container(Space::new().width(SLIDER).height(BAR_TRACK_HEIGHT)).style(
        |theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().primary.base.color)),
            border: Border {
                radius: 3.0.into(),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    let track = container(row![Space::new().width(at), slider])
        .width(TRACK)
        .height(BAR_TRACK_HEIGHT)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.strong.color)),
            border: Border {
                radius: 3.0.into(),
                ..Default::default()
            },
            ..Default::default()
        });
    let card = container(
        column![
            text(crate::tf!("Saving {}…", names.join(", ")))
                .size(12)
                .wrapping(iced::widget::text::Wrapping::None),
            track,
        ]
        .spacing(8),
    )
    .padding([10, 14])
    .style(|theme: &Theme| {
        let palette = theme.palette();
        container::Style {
            background: Some(Background::Color(palette.background.weak.color)),
            border: Border {
                color: palette.background.neutral.color,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    });
    container(card)
        .align_right(Fill)
        .align_bottom(Fill)
        .padding(iced::Padding {
            top: 0.0,
            right: 16.0,
            bottom: 72.0,
            left: 0.0,
        })
        .into()
}

#[derive(Debug, Clone)]
pub struct OpenProgress {
    pub id: u64,
    pub name: String,
    pub source_path: Option<std::path::PathBuf>,
    pub size_bytes: u64,
    pub state: Arc<crate::io::OpenProgressState>,
    pub started: Instant,
    pub recovery_error: Option<String>,
    pub recovery_read_stats: Option<document::ReadStats>,
    #[cfg(target_arch = "wasm32")]
    pub recovery_bytes: Option<std::sync::Arc<[u8]>>,
    /// Disk state captured before parsing starts. If another editor changes the
    /// file while it loads, the first Save must not silently overwrite it.
    #[cfg(not(target_arch = "wasm32"))]
    pub fingerprint: Option<crate::io::edit_lock::FileFingerprint>,
}
