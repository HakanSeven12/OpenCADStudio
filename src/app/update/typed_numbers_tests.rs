use super::{Message, OpenCADStudio};
use crate::entities::entry::{
    entry_conventions, set_entry_conventions, EntryConventions, TrigUnit,
};
use crate::ui::window::options::OptionsMsg;

// The reader's conventions are process-wide, but a test reads the value its
// own thread set, so this test cannot change another test's conventions.
#[test]
fn a_typed_numbers_choice_reaches_the_reader_and_is_saved_and_restored() {
    let radians = EntryConventions {
        trig_unit: TrigUnit::Radians,
        ..EntryConventions::DEFAULT
    };

    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(app.prefs.typed_numbers, EntryConventions::DEFAULT);
    let _ = app.update_root(Message::Options(OptionsMsg::TypedNumbersChanged(radians)));
    assert_eq!(app.prefs.typed_numbers, radians);
    assert_eq!(
        entry_conventions(),
        radians,
        "the reader uses the choice at once"
    );
    let saved = app
        .lifecycle
        .last_saved_config
        .clone()
        .expect("the change is saved")
        .settings;
    assert_eq!(saved.typed_numbers, radians);

    set_entry_conventions(EntryConventions::DEFAULT);
    let mut next = OpenCADStudio::new_for_test();
    next.apply_settings(&saved);
    assert_eq!(next.prefs.typed_numbers, radians);
    assert_eq!(
        entry_conventions(),
        radians,
        "the next session reads with the saved choice"
    );
}
