//! Contextual "Hatch" ribbon tab, shown while a hatch is made or edited: the
//! boundary method, the kind of fill, properties, options, the floating
//! Hatch panel's switch, OK and Cancel. The tab is `rtHatchEditor` in the
//! customization file; every tool runs `_HATCHTAB <action>`, which the app
//! hands to the running command. The Pattern, Colors, Properties and
//! Options panels draw their lists and number boxes from the command itself
//! (`ui::ribbon::hatch_tab`).

/// The tab's module id.
pub const ID: &str = "hatch_editor";

/// What every tool of the tab starts with.
pub const VERB: &str = "_HATCHTAB";
