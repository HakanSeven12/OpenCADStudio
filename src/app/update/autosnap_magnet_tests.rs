use super::{Message, OpenCADStudio};
use crate::ui::window::options::OptionsMsg;

#[test]
fn the_magnet_checkbox_is_saved_and_restored() {
    let mut app = OpenCADStudio::new_for_test();
    assert!(app.prefs.autosnap_magnet, "the magnet is on by default");

    let _ = app.update_root(Message::Options(OptionsMsg::AutoSnapMagnetChanged(false)));
    assert!(!app.prefs.autosnap_magnet);
    let saved = app
        .lifecycle.last_saved_config
        .clone()
        .expect("the change is saved")
        .settings;
    assert!(!saved.autosnap_magnet);

    let mut next = OpenCADStudio::new_for_test();
    next.apply_settings(&saved);
    assert!(!next.prefs.autosnap_magnet, "the next session keeps it off");

    let _ = next.update_root(Message::Options(OptionsMsg::AutoSnapMagnetChanged(true)));
    assert!(next.prefs.autosnap_magnet);
}
