//! The "Image" tab's live parts: the switches of the selected raster images
//! (the first one), set by the app after every update, and the brightness,
//! contrast and fade sliders the Adjust panel draws from them. The panels'
//! plain buttons come from `modules::image_tab`.

use std::cell::RefCell;

use iced::widget::{column, container, row, slider, text};
use iced::{Element, Fill, Theme};

use crate::modules::image_tab::VERB;
use crate::ui::message::Message;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::style::text as ui_text;

/// What the tab shows of the selected images (the first one's values).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImageTab {
    pub brightness: u8,
    pub contrast: u8,
    pub fade: u8,
    pub shown: bool,
    pub transparent: bool,
    /// The image has a clipping boundary of its own.
    pub clipped: bool,
    pub clip_shown: bool,
    pub clip_inverted: bool,
    /// IMAGEFRAME.
    pub frame: i16,
}

/// The value a slider sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageAdjust {
    Brightness,
    Contrast,
    Fade,
}

impl ImageAdjust {
    pub const ALL: [ImageAdjust; 3] = [Self::Brightness, Self::Contrast, Self::Fade];

    fn label(self) -> &'static str {
        match self {
            Self::Brightness => "Brightness",
            Self::Contrast => "Contrast",
            Self::Fade => "Fade",
        }
    }

    pub fn of(self, state: &ImageTab) -> u8 {
        match self {
            Self::Brightness => state.brightness,
            Self::Contrast => state.contrast,
            Self::Fade => state.fade,
        }
    }

    /// The value a new image starts with (IMAGEADJUST's Reset).
    pub fn default_value(self) -> u8 {
        match self {
            Self::Brightness | Self::Contrast => 50,
            Self::Fade => 0,
        }
    }
}

thread_local! {
    static STATE: RefCell<Option<ImageTab>> = const { RefCell::new(None) };
    /// A slider being dragged: the value it shows until it is let go, when
    /// the app writes it to the images as one undo step.
    static DRAFT: RefCell<Option<(ImageAdjust, u8)>> = const { RefCell::new(None) };
}

/// Hand the tab the selected images' state (None once none is selected).
pub fn set(state: Option<ImageTab>) {
    if state.is_none() {
        DRAFT.with(|cell| *cell.borrow_mut() = None);
    }
    STATE.with(|cell| *cell.borrow_mut() = state);
}

/// A slider moved: what it shows until it is let go.
pub fn set_draft(adjust: ImageAdjust, value: u8) {
    DRAFT.with(|cell| *cell.borrow_mut() = Some((adjust, value)));
}

/// The slider let go: its value, to be written to the images.
pub fn take_draft() -> Option<(ImageAdjust, u8)> {
    DRAFT.with(|cell| cell.borrow_mut().take())
}

fn with<R>(f: impl FnOnce(&ImageTab) -> R) -> Option<R> {
    STATE.with(|cell| cell.borrow().as_ref().map(f))
}

/// Whether the tool (or dropdown item) `id` shows as on.
pub fn lit(id: &str) -> bool {
    let Some(rest) = id.strip_prefix(VERB).and_then(|rest| rest.strip_prefix(' ')) else {
        return false;
    };
    with(|state| match rest {
        "SHOW" => state.shown,
        "TRANSPARENCY" => state.transparent,
        "CLIPSHOW" => state.clipped && state.clip_shown,
        "INVERT" => state.clipped && state.clip_inverted,
        _ => rest
            .strip_prefix("FRAME ")
            .and_then(|code| code.parse::<i16>().ok())
            .is_some_and(|code| code == state.frame),
    })
    .unwrap_or(false)
}

/// What the panel `key` shows after its own buttons.
pub(super) fn trail<'a>(key: &str) -> Option<Element<'a, Message>> {
    match key {
        "image_tab/Adjust" => with(adjust_sliders),
        _ => None,
    }
}

const CAPTION_W: f32 = 70.0;
const SLIDER_W: f32 = 120.0;
const VALUE_W: f32 = 26.0;

fn muted(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(crate::ui::style::chrome::muted(theme)),
    }
}

/// Brightness, contrast and fade, 0–100; a slider writes its value when it
/// is let go.
fn adjust_sliders<'a>(state: &ImageTab) -> Element<'a, Message> {
    let draft = DRAFT.with(|cell| *cell.borrow());
    let mut rows = column![].spacing(4);
    for adjust in ImageAdjust::ALL {
        let value = match draft {
            Some((dragged, value)) if dragged == adjust => value,
            _ => adjust.of(state),
        };
        let caption = text(crate::t!(adjust.label()).into_owned())
            .size(ui_text::UI)
            .wrapping(iced::advanced::text::Wrapping::None)
            .width(CAPTION_W)
            .style(muted);
        let bar = slider(0..=100u8, value, move |v| {
            Message::Ribbon(RibbonMsg::ImageAdjust(adjust, v))
        })
        .on_release(Message::Ribbon(RibbonMsg::ImageAdjustDone))
        .width(SLIDER_W);
        let shown = text(value.to_string())
            .size(ui_text::UI)
            .width(VALUE_W)
            .align_x(iced::alignment::Horizontal::Right);
        rows = rows.push(
            row![caption, bar, shown]
                .spacing(6)
                .align_y(iced::Center),
        );
    }
    container(rows)
        .padding([0, 4])
        .height(Fill)
        .center_y(Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switches_follow_the_selected_image() {
        set(Some(ImageTab {
            shown: true,
            clipped: true,
            clip_shown: true,
            frame: 2,
            ..Default::default()
        }));
        assert!(lit("_IMAGETAB SHOW"));
        assert!(lit("_IMAGETAB CLIPSHOW"));
        assert!(!lit("_IMAGETAB INVERT"));
        assert!(!lit("_IMAGETAB TRANSPARENCY"));
        assert!(lit("_IMAGETAB FRAME 2"));
        assert!(!lit("_IMAGETAB FRAME 1"));
        assert!(!lit("_HATCHTAB SHOW"));
        set(None);
        assert!(!lit("_IMAGETAB SHOW"));
    }

    #[test]
    fn a_dragged_slider_keeps_its_value_until_let_go() {
        set(Some(ImageTab::default()));
        set_draft(ImageAdjust::Contrast, 80);
        assert_eq!(take_draft(), Some((ImageAdjust::Contrast, 80)));
        assert_eq!(take_draft(), None);
        set_draft(ImageAdjust::Fade, 10);
        set(None);
        assert_eq!(take_draft(), None, "a selection that ends drops the drag");
    }
}
