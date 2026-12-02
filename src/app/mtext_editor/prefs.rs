//! The in-place text editor's settings in force (their type and defaults
//! are `ocs_prefs::mtext_editor`, kept with the profile).

use std::sync::Mutex;

pub use ocs_prefs::mtext_editor::{MTextEditorPrefs, StackPosition, StackStyle};

ocs_base::per_thread! {

    static PREFS: Mutex<Option<MTextEditorPrefs>> = Mutex::new(None);

}

/// The settings in force.
pub(crate) fn prefs() -> MTextEditorPrefs {
    PREFS.with(|value| *value)
        .lock()
        .map(|p| p.clone().unwrap_or_default())
        .unwrap_or_default()
}

/// Put `prefs` in force.
pub(crate) fn set_prefs(prefs: MTextEditorPrefs) {
    super::raw_list::set_lists_allowed(prefs.allow_lists);
    super::raw_list::set_auto_lists_allowed(prefs.allow_auto_lists);
    if let Ok(mut slot) = PREFS.with(|value| *value).lock() {
        *slot = Some(prefs);
    }
}

/// Change the settings in force.
pub(crate) fn update_prefs(change: impl FnOnce(&mut MTextEditorPrefs)) {
    let mut p = prefs();
    change(&mut p);
    set_prefs(p);
}
