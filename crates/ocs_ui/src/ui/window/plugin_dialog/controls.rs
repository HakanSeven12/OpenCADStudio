//! Lookups over a plugin dialog's or panel's controls: path pickers,
//! value updates, choice labels and parsed images.

use super::*;
use ocs_plugin_api::dialog::ListTreeRow;

/// What the Browse button of a dialog or panel path field picks.
#[derive(Debug, Clone, PartialEq)]
pub enum PickTarget {
    /// A file (`FilePicker`): saved or opened, with its extension filter and
    /// the name that filter shows.
    File {
        save: bool,
        filter_name: String,
        extensions: Vec<String>,
    },
    /// A folder (`FolderPicker`, API v32).
    Folder,
}

/// The pick target of path field `id` among `controls`, searching rows,
/// columns and field groups.
pub fn pick_target(controls: &[DialogControl], id: &str) -> Option<PickTarget> {
    controls.iter().find_map(|c| match c {
        DialogControl::FilePicker {
            id: cid,
            filter_name,
            extensions,
            save,
            ..
        } if cid == id => Some(PickTarget::File {
            save: *save,
            filter_name: filter_name.clone(),
            extensions: extensions.clone(),
        }),
        DialogControl::FolderPicker { id: cid, .. } if cid == id => Some(PickTarget::Folder),
        DialogControl::Fields { controls, .. }
        | DialogControl::Row { controls, .. }
        | DialogControl::Column { controls, .. }
        | DialogControl::Sized { controls, .. }
        | DialogControl::Scroll { controls, .. }
        | DialogControl::Tabs {
            pages: controls, ..
        }
        | DialogControl::Popup { controls, .. } => pick_target(controls, id),
        _ => None,
    })
}

/// The folder and the file name of the path in a file field, each where the
/// path has it: the folder exists, and what follows it is a name.
pub fn folder_and_name(path: &std::path::Path) -> (Option<&std::path::Path>, Option<String>) {
    if path.is_dir() {
        return (Some(path), None);
    }
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned());
    (path.parent().filter(|folder| folder.is_dir()), name)
}

/// Build a system file or folder dialog for `target`, seeded from `start`.
/// Callers on Windows can attach an owner window via `FileDialog::set_parent`
/// before passing the dialog to [`run_pick_dialog`].
pub fn build_pick_dialog(
    target: &PickTarget,
    start: Option<&std::path::Path>,
) -> crate::sys::FileDialog {
    let mut dialog = crate::sys::FileDialog::new();
    match target {
        PickTarget::File {
            save,
            filter_name,
            extensions,
        } => {
            if !extensions.is_empty() {
                let ext_strs: Vec<&str> = extensions.iter().map(|s| s.as_str()).collect();
                let name = match filter_name.trim() {
                    "" => "Files",
                    name => name,
                };
                dialog = dialog.add_filter(name, &ext_strs);
            }
            let (folder, name) = start.map(folder_and_name).unwrap_or_default();
            if let Some(folder) = folder {
                dialog = dialog.set_directory(folder);
            }
            if let Some(name) = name.filter(|_| *save) {
                dialog = dialog.set_file_name(name);
            }
        }
        PickTarget::Folder => {
            if let Some(dir) = start.filter(|d| d.is_dir()) {
                dialog = dialog.set_directory(dir);
            }
        }
    }
    dialog
}

/// Run a previously built system dialog for `target`.
pub async fn run_pick_dialog(
    dialog: crate::sys::FileDialog,
    target: PickTarget,
) -> Option<std::path::PathBuf> {
    match target {
        PickTarget::File { save, .. } => {
            let handle = if save {
                dialog.save_file().await
            } else {
                dialog.pick_file().await
            };
            handle.map(|h| crate::sys::handle_path(&h))
        }
        #[cfg(target_arch = "wasm32")]
        PickTarget::Folder => {
            let _ = dialog;
            None
        }
        #[cfg(not(target_arch = "wasm32"))]
        PickTarget::Folder => dialog
            .pick_folder()
            .await
            .map(|h| crate::sys::handle_path(&h)),
    }
}

/// Open the system's dialog for `target`, starting in the folder of `start`,
/// and to save a file with its name. A browser picks files only, so a folder
/// pick there gives nothing.
pub async fn pick_path(
    target: PickTarget,
    start: Option<std::path::PathBuf>,
) -> Option<std::path::PathBuf> {
    let dialog = build_pick_dialog(&target, start.as_deref());
    run_pick_dialog(dialog, target).await
}

/// Shared helper to apply `DialogValue` updates to dialog or panel control state maps.
#[allow(clippy::too_many_arguments)]
pub fn apply_control_value_updates(
    values: HashMap<String, DialogValue>,
    text_values: &mut HashMap<String, String>,
    bool_values: &mut HashMap<String, bool>,
    choice_values: &mut HashMap<String, usize>,
    multi_choice_values: &mut HashMap<String, Vec<usize>>,
    color_values: &mut HashMap<String, [u8; 3]>,
    file_values: &mut HashMap<String, String>,
    table_values: &mut HashMap<String, Vec<Vec<String>>>,
    disabled_controls: &mut HashSet<String>,
    row_colors: &mut HashMap<String, [u8; 3]>,
    list_trees: &mut HashMap<String, Vec<ListTreeRow>>,
    hidden_controls: &mut HashSet<String>,
    dynamic_choice_options: &mut HashMap<String, Vec<String>>,
) {
    for (k, v) in values {
        match v {
            DialogValue::Text(s) => {
                text_values.insert(k, s);
            }
            DialogValue::Number(n) => {
                text_values.insert(k, n.to_string());
            }
            DialogValue::Bool(b) => {
                if !b && table_values.contains_key(&k) {
                    table_values.insert(k.clone(), Vec::new());
                }
                bool_values.insert(k, b);
            }
            DialogValue::Choice { index, .. } => {
                if multi_choice_values.contains_key(&k) {
                    multi_choice_values.insert(k, vec![index]);
                } else {
                    choice_values.insert(k, index);
                }
            }
            DialogValue::MultiChoice { indices, .. } => {
                multi_choice_values.insert(k, indices);
            }
            DialogValue::ChoiceOptions {
                options,
                selected_index,
            } => {
                if multi_choice_values.contains_key(&k) {
                    if options.is_empty() {
                        multi_choice_values.insert(k.clone(), Vec::new());
                    } else {
                        multi_choice_values
                            .insert(k.clone(), vec![selected_index.min(options.len() - 1)]);
                    }
                } else {
                    choice_values.insert(k.clone(), selected_index);
                }
                dynamic_choice_options.insert(k, options);
            }
            DialogValue::Color(c) => {
                color_values.insert(k, c);
            }
            // A drawing colour (api v61) is kept in its text form.
            DialogValue::CadColor(c) => {
                text_values.insert(k, c.to_string());
            }
            // A sketch's drawing (api v64) is taken by its window first.
            DialogValue::Sketch(_) => {}
            // A map's update (api v95) is taken by its dialog first; the
            // other two only ever come from a map.
            DialogValue::Map(_) | DialogValue::MapTiles(_) | DialogValue::MapPoints(_) => {}
            // It only ever comes from a preview (api v114).
            DialogValue::PreviewPoints(_) => {}
            // The marks (api v103) are taken by the dialog or panel first.
            DialogValue::Invalid(_)
            | DialogValue::ScrollToRow(_)
            | DialogValue::RowItalic(_)
            | DialogValue::RowTooltip(_) => {}
            DialogValue::FilePath(f) => {
                file_values.insert(k, f);
            }
            DialogValue::Table(rows) => {
                table_values.insert(k, rows);
            }
            DialogValue::RowAccent(Some(rgb)) => {
                row_colors.insert(k, rgb);
            }
            DialogValue::RowAccent(None) => {
                row_colors.remove(&k);
            }
            DialogValue::ListTree(rows) => {
                // Beside the list's new options, which have its plain id.
                let id = k.strip_suffix(":tree").unwrap_or(&k);
                if rows.is_empty() {
                    list_trees.remove(id);
                } else {
                    list_trees.insert(id.to_string(), rows);
                }
            }
            DialogValue::Enabled(en) => {
                let id = k.strip_suffix(":enabled").unwrap_or(&k);
                if en {
                    disabled_controls.remove(id);
                } else {
                    disabled_controls.insert(id.to_string());
                }
            }
            DialogValue::Visible(vis) => {
                let id = k.strip_suffix(":visible").unwrap_or(&k);
                if vis {
                    hidden_controls.remove(id);
                } else {
                    hidden_controls.insert(id.to_string());
                }
            }
            DialogValue::Fields(map) => {
                apply_control_value_updates(
                    map,
                    text_values,
                    bool_values,
                    choice_values,
                    multi_choice_values,
                    color_values,
                    file_values,
                    table_values,
                    disabled_controls,
                    row_colors,
                    list_trees,
                    hidden_controls,
                    dynamic_choice_options,
                );
            }
        }
    }
}

/// Recursively look up a static choice option label by control ID and option index.
pub fn find_choice_option_in_controls(
    controls: &[DialogControl],
    control_id: &str,
    idx: usize,
) -> Option<String> {
    for c in controls {
        match c {
            DialogControl::Choice { id, options, .. }
            | DialogControl::RadioGroup { id, options, .. }
            | DialogControl::ListBox { id, options, .. }
            | DialogControl::Tabs {
                id,
                labels: options,
                ..
            } if id == control_id => {
                return options.get(idx).cloned();
            }
            DialogControl::Row { controls: sub, .. }
            | DialogControl::Column { controls: sub, .. }
            | DialogControl::Sized { controls: sub, .. }
            | DialogControl::Scroll { controls: sub, .. }
            | DialogControl::Fields { controls: sub, .. }
            | DialogControl::Tabs { pages: sub, .. }
            | DialogControl::Popup { controls: sub, .. } => {
                if let Some(found) = find_choice_option_in_controls(sub, control_id, idx) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

/// Returns whether a `ListBox` control with `control_id` has `multi_select == true`.
pub fn is_listbox_multi_select(controls: &[DialogControl], control_id: &str) -> bool {
    for c in controls {
        match c {
            DialogControl::ListBox {
                id, multi_select, ..
            } if id == control_id => return *multi_select,
            DialogControl::Row { controls: sub, .. }
            | DialogControl::Column { controls: sub, .. }
            | DialogControl::Sized { controls: sub, .. }
            | DialogControl::Scroll { controls: sub, .. }
            | DialogControl::Fields { controls: sub, .. }
            | DialogControl::Tabs { pages: sub, .. }
            | DialogControl::Popup { controls: sub, .. } => {
                if is_listbox_multi_select(sub, control_id) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// Formats a slider value cleanly (omitting `.0` for exact integers).
pub fn format_slider_value(v: f64) -> String {
    if (v - v.round()).abs() < 1e-6 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.2}")
    }
}

/// Parses every [`DialogControl::Svg`] and [`DialogControl::ImageButton`] in
/// `controls` (recursively) once, keyed by control id, so a view pass reuses
/// the handle instead of copying and hashing the document on every frame.
pub fn collect_svg_handles(
    controls: &[DialogControl],
    out: &mut HashMap<String, iced::widget::svg::Handle>,
) {
    for control in controls {
        match control {
            DialogControl::Svg { id, svg, .. }
            | DialogControl::ImageButton { id, svg, .. } => {
                out.insert(
                    id.clone(),
                    iced::widget::svg::Handle::from_memory(svg.clone().into_bytes()),
                );
            }
            DialogControl::Fields { controls, .. }
            | DialogControl::Row { controls, .. }
            | DialogControl::Column { controls, .. }
            | DialogControl::Sized { controls, .. }
            | DialogControl::Scroll { controls, .. }
            | DialogControl::Tabs {
                pages: controls, ..
            }
            | DialogControl::Popup { controls, .. } => collect_svg_handles(controls, out),
            _ => {}
        }
    }
}
