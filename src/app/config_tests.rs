//! The application side of the saved config.

use crate::ui::ribbon::RibbonMsg;
#[test]
fn the_ribbon_options_reach_the_ribbon_and_the_saved_config() {
    use crate::app::{Message, OpenCADStudio};
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.update(Message::Ribbon(RibbonMsg::CenteredChanged(true)));
    let _ = app.update(Message::Ribbon(RibbonMsg::WheelTabsChanged(false)));
    let _ = app.update(Message::Ribbon(RibbonMsg::AnimatedTipsChanged(false)));
    assert!(app.ribbon.layout().centered);
    assert!(!app.ribbon.layout().wheel_switches_tabs);
    let saved = app.current_config();
    assert!(saved.ribbon.layout.centered);
    assert!(!saved.ribbon.layout.wheel_switches_tabs);
    assert!(!saved.ribbon.layout.animated_tips);
}
