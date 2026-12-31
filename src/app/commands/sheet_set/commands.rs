//! The commands of the Sheet Set Manager.

use super::super::keynotes::first_word;
use super::super::{AppCommandPrefix, AppCommandStart};
use super::*;

fn start_sheet_set(app: &mut OpenCADStudio, _: &str, _: usize) -> Option<Task<Message>> {
    app.float_on_first_open(crate::ui::dock::PanelId::SheetSetManager);
    app.show_sheet_set_manager(true);
    Some(Task::none())
}

inventory::submit!(AppCommandStart::new(&["SHEETSET", "SSM"], start_sheet_set));
inventory::submit!(AppCommandPrefix { prefix: "SHEETSET ", start: start_sheet_set });
inventory::submit!(AppCommandPrefix { prefix: "SSM ", start: start_sheet_set });

fn start_sheet_set_hide(app: &mut OpenCADStudio, _: &str, _: usize) -> Option<Task<Message>> {
    app.show_sheet_set_manager(false);
    Some(Task::none())
}

inventory::submit!(AppCommandStart::new(&["SHEETSETHIDE"], start_sheet_set_hide));
inventory::submit!(AppCommandPrefix { prefix: "SHEETSETHIDE ", start: start_sheet_set_hide });

/// The ribbon toggle (its macro picks SHEETSET or SHEETSETHIDE by SSMSTATE).
fn toggle_sheet_set(app: &mut OpenCADStudio, _: &str, _: usize) -> Option<Task<Message>> {
    let on = !app.sheet_sets.sheet_set.show;
    app.show_sheet_set_manager(on);
    Some(Task::none())
}

inventory::submit!(super::super::AppCommandMatch {
    matches: |cmd| super::super::is_step(cmd, &["_SSMTOGGLE"]),
    start: toggle_sheet_set,
});

fn start_new_sheet_set(app: &mut OpenCADStudio, _: &str, _: usize) -> Option<Task<Message>> {
    app.open_new_sheet_set_wizard();
    Some(Task::none())
}

inventory::submit!(AppCommandStart::new(&["NEWSHEETSET"], start_new_sheet_set));
inventory::submit!(AppCommandPrefix { prefix: "NEWSHEETSET ", start: start_new_sheet_set });

/// `_SSMPLACEPOINT <x> <y> <scale>`: where the view goes on the sheet.
fn place_sheet_view(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let v: Vec<f64> = first_word(command_text)
        .1
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    if let [x, y, scale] = v[..] {
        app.place_at(i, x, y, scale);
    }
    Some(Task::none())
}

inventory::submit!(AppCommandPrefix { prefix: "_SSMPLACEPOINT ", start: place_sheet_view });

/// OPENSHEETSET: the file on the line, or the one picked in a file dialog.
fn start_open_sheet_set(app: &mut OpenCADStudio, command_text: &str, _: usize) -> Option<Task<Message>> {
    let arg = first_word(command_text).1;
    if !arg.is_empty() {
        return Some(app.update(Message::SheetSet(SheetSetMsg::OpenPicked(Some(
            PathBuf::from(arg.trim_matches('"')),
        )))));
    }
    Some(Task::perform(
        async {
            crate::sys::file_dialog()
                .set_title(crate::t!("Open Sheet Set").as_ref())
                .add_filter(crate::t!("Sheet Set (*.dst)").as_ref(), &["dst", "DST"])
                .pick_file()
                .await
                .map(|h| crate::sys::handle_path(&h))
        },
        |p| Message::SheetSet(SheetSetMsg::OpenPicked(p)),
    ))
}

inventory::submit!(AppCommandStart::new(&["OPENSHEETSET"], start_open_sheet_set));
inventory::submit!(AppCommandPrefix { prefix: "OPENSHEETSET ", start: start_open_sheet_set });
