// Missing-fonts prompt — shown after a drawing opens with `.shx` fonts this
// machine doesn't have. Offers to fetch them from the community repository
// (see `fonts/README.md` in the repo root) instead of rendering with a
// mismatched substitute.

use crate::ui::message::Message;
use crate::ui::style::form::dialog_button_styled_opt;
use iced::widget::{Space, button, column, container, row, scrollable, text, text_input};
use iced::{Element, Fill, Length, Shrink, Theme};

fn muted_style(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(theme.palette().background.weak.text),
    }
}

/// The prompt: the missing-font list, a download action, and a skip that
/// can turn the prompt off for good.
pub fn view_window<'a>(
    fonts: &'a [String],
    font_source: &'a str,
    downloading: bool,
    silence: bool,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let content_width = if matches!(sizing.width, Length::Fill) {
        Fill
    } else {
        Shrink
    };
    let content_height = if matches!(sizing.height, Length::Fill) {
        Fill
    } else {
        Shrink
    };
    let listed: Vec<Element<'a, Message>> = fonts
        .iter()
        .map(|name| text(format!("  {name}")).size(12).into())
        .collect();
    let download = dialog_button_styled_opt(
        if downloading {
            crate::t!("Downloading...")
        } else {
            crate::t!("Download available")
        },
        (!downloading).then_some(Message::MissingFonts(MissingFontsMsg::Download)),
        button::primary,
    );
    let actions = row![
        crate::ui::window::block_definition::labeled_checkbox(
            crate::tr!("gpu", "silence"),
            silence,
            |v0| Message::MissingFonts(MissingFontsMsg::Silence(v0)),
        ),
        Space::new().width(content_width),
        dialog_button_styled_opt(
            crate::t!("Skip"),
            (!downloading).then_some(Message::MissingFonts(MissingFontsMsg::Dismiss)),
            button::secondary,
        ),
        download,
    ]
    .spacing(8);

    container(
        column![
            text(crate::t!("Missing fonts")).size(20),
            text(crate::t!(
                "This drawing uses fonts that are not installed on this machine. OpenCADStudio can download any redistributable fonts that exist in the selected repository; unavailable fonts will keep using a substitute."
            ))
            .size(11)
            .style(muted_style),
            // The right padding keeps the names clear of the scrollbar, which
            // a list as wide as its longest name would otherwise draw over.
            container(
                scrollable(column(listed).spacing(2).padding(iced::Padding {
                    right: 14.0,
                    ..iced::Padding::ZERO
                }))
                .height(content_height),
            )
                .padding([10, 12])
                .width(content_width)
                .height(content_height)
                .style(container::bordered_box),
            column![
                text(crate::t!("Font source — leave empty for the community repository, or point at any folder (e.g. your company's font server):"))
                    .size(10)
                    .style(muted_style),
                text_input(
                    crate::t!("https://server/fonts or a GitHub raw folder").as_ref(),
                    font_source,
                )
                .on_input(|v0| Message::MissingFonts(MissingFontsMsg::SourceChanged(v0)))
                .size(11)
                .padding([4, 8])
                .width(content_width),
            ]
            .spacing(3),
            actions,
        ]
        .spacing(10)
        .width(sizing.width)
        .height(sizing.height),
    )
    .padding([12, 16])
    .into()
}

/// The missing fonts dialog: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum MissingFontsMsg {
    // ── Missing fonts ─────────────────────────────────────────────────────
    /// Download the offered missing fonts from the community repository.
    Download,
    /// Edit the custom font source URL in the missing-fonts prompt.
    SourceChanged(String),
    /// Close the missing-fonts prompt without downloading.
    Dismiss,
    Silence(bool),
    /// Fonts fetched (or failed); payload lists (name, saved-path) pairs.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Result(Result<Vec<(String, std::path::PathBuf)>, String>),
}
