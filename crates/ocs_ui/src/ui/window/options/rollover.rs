//! The options of the tooltip with an object's properties.

use iced::widget::slider;

use super::{OptionsMsg, OptionsSection};
use crate::ui::message::Message;
use crate::ui::messages::ChromeMsg;
use crate::ui::style::settings::{
    row_button, slider_value, switch, Section, Setting, CONTROL_WIDTH,
};

/// The tooltip with the properties of the object under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RolloverPrefs {
    /// ROLLOVERTIPS.
    pub on: bool,
    /// ROLLOVEROPACITY, 10..=100.
    pub opacity: u8,
    /// ROLLOVERSELECTIONSET, 0..=2.
    pub selection_set: u8,
    /// ROLLOVERPARAMS.
    pub params: bool,
}

/// The tooltip with an object's properties.
pub(super) fn section<'a>(tips: RolloverPrefs) -> Section<'a> {
    let changed = |tips| Message::Options(OptionsMsg::RolloverChanged(tips));
    Section::new(
        crate::tr!("property-box", "rollover-tips"),
        vec![
            Setting::new(
                crate::tr!("property-box", "rollover-on"),
                switch(tips.on).on_toggle(move |on| changed(RolloverPrefs { on, ..tips })),
            )
            .var("ROLLOVERTIPS"),
            Setting::new(
                crate::tr!("property-box", "rollover-opacity"),
                slider_value(
                    slider(10..=100, tips.opacity.clamp(10, 100), move |opacity| {
                        changed(RolloverPrefs { opacity, ..tips })
                    })
                    .style(crate::ui::style::panel_look::slider_style)
                    .step(1),
                    format!("{}%", tips.opacity.clamp(10, 100)),
                ),
            )
            .var("ROLLOVEROPACITY"),
            Setting::new(
                crate::tr!("property-box", "rollover-selection"),
                crate::ui::dropdown_list::pick_list(
                    Some(tips.selection_set.min(2)),
                    vec![0_u8, 1, 2],
                    |set| match set {
                        0 => crate::tr!("property-box", "selection-none"),
                        1 => crate::tr!("property-box", "selection-general"),
                        _ => crate::tr!("property-box", "selection-all"),
                    },
                )
                .style(crate::ui::style::panel_look::choice_style)
                .menu_style(crate::ui::style::panel_look::choice_menu)
                .text_size(crate::ui::style::panel_look::CHOICE_TEXT)
                .padding(crate::ui::style::panel_look::CHOICE_PADDING)
                .on_select(move |selection_set| {
                    changed(RolloverPrefs {
                        selection_set,
                        ..tips
                    })
                })
                .width(CONTROL_WIDTH),
            )
            .desc(crate::tr!("property-box", "selection-hint"))
            .var("ROLLOVERSELECTIONSET"),
            Setting::new(
                crate::tr!("property-box", "rollover-params"),
                switch(tips.params)
                    .on_toggle(move |params| changed(RolloverPrefs { params, ..tips })),
            )
            .var("ROLLOVERPARAMS"),
            Setting::new(
                crate::tr!("property-box", "choose-tooltip-hint"),
                row_button(
                    crate::tr!("property-box", "choose"),
                    Some(Message::Chrome(ChromeMsg::CustomizeProperties)),
                ),
            )
            .desc(crate::tr!("property-box", "choose-tooltip-column")),
            Setting::note(crate::tr!("property-box", "see-quick")),
        ],
    )
    .restores(OptionsSection::RolloverTips)
}
