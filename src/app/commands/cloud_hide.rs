//! Point clouds hidden in one view of model space: POINTCLOUDHIDE and the
//! eyes of the Point Cloud Manager. What a view hides is not in the drawing
//! (`scene::hidden_clouds`), so there is no undo step and nothing to save.

use crate::app::OpenCADStudio;
use crate::modules::insert::pc_hide::{named, HideOption, NamedCloud, PointCloudHideCommand, APPLY};
use crate::ui::message::Message;
use crate::ui::window::pc_manager;
use document::Handle;
use iced::Task;
use std::collections::BTreeSet;

const NAME: &str = "POINTCLOUDHIDE";

impl OpenCADStudio {
    /// The drawing's point clouds, as the view `tile` shows them.
    fn clouds_in_view(&self, i: usize, tile: usize) -> Vec<NamedCloud> {
        let hidden = self.tabs[i].scene.hidden_clouds_of(tile);
        pc_manager::clouds(&self.tabs[i].scene.session.document, &[])
            .into_iter()
            .map(|cloud| (cloud.handle, cloud.name, hidden.contains(&cloud.handle)))
            .collect()
    }

    /// Apply `option` to the view `tile` and say what it hides now. The view
    /// goes on hiding an erased cloud: undoing the erase brings it back as it
    /// was. Only hides the clouds of this moment; one attached later shows.
    pub(super) fn hide_clouds_in_view(&mut self, i: usize, tile: usize, option: HideOption, chosen: &[Handle]) {
        let clouds = self.clouds_in_view(i, tile);
        let mut hidden: BTreeSet<Handle> = (*self.tabs[i].scene.hidden_clouds_of(tile)).clone();
        match option {
            HideOption::Hide => hidden.extend(chosen),
            HideOption::Show => hidden.retain(|handle| !chosen.contains(handle)),
            HideOption::All => hidden.clear(),
            HideOption::Only => {
                hidden.extend(clouds.iter().map(|(handle, ..)| *handle));
                hidden.retain(|handle| !chosen.contains(handle));
            }
        }
        if self.tabs[i].scene.set_hidden_clouds_of(tile, hidden) {
            self.snap_ui.snap_dwell = None;
            self.tabs[i].snap_result = None;
            self.refresh_grips_after_layer_hide();
            self.refresh_properties();
        }
        let names: Vec<String> =
            self.clouds_in_view(i, tile).into_iter().filter(|(.., hidden)| *hidden).map(|(_, name, _)| name).collect();
        self.command_line.push_info(&if names.is_empty() {
            crate::t!("The view shows every point cloud.").into_owned()
        } else {
            crate::tf!("Hidden in this view: {}.", names.join(", ")).into_owned()
        });
    }
}

/// `POINTCLOUDHIDE`, or in one line `POINTCLOUDHIDE ONLY <name>`.
fn start_pointcloudhide(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].scene.session.current_layout != "Model" {
        app.command_line
            .push_error(crate::t!("POINTCLOUDHIDE works in the views of the Model tab.").as_ref());
        return Some(app.finish_dispatch(command_text));
    }
    let view = app.tabs[i].scene.view_state.active_model_tile.get();
    let clouds = app.clouds_in_view(i, view);
    if clouds.is_empty() {
        app.command_line.push_error(crate::t!("The drawing has no point cloud.").as_ref());
        return Some(app.finish_dispatch(command_text));
    }
    let rest = command_text.trim().split_once(char::is_whitespace).map_or("", |(_, rest)| rest.trim());
    let (word, name) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let option = HideOption::parse(word);
    if !word.is_empty() && option.is_none() {
        app.command_line.push_error(crate::t!("Invalid option keyword.").as_ref());
        return Some(app.finish_dispatch(command_text));
    }
    if let Some(option) = option.filter(|option| *option == HideOption::All || !name.trim().is_empty()) {
        let handles = named(&clouds, name);
        if option != HideOption::All && handles.is_empty() {
            app.command_line.push_error(&crate::tf!("No point cloud has the name \"{}\".", name.trim()));
        } else {
            app.hide_clouds_in_view(i, view, option, &handles);
        }
        return Some(app.finish_dispatch(command_text));
    }
    let selected = app.tabs[i].scene.selected_handles_in_order();
    let preselected: Vec<Handle> =
        clouds.iter().map(|(handle, ..)| *handle).filter(|handle| selected.contains(handle)).collect();
    if let Some(option) = option.filter(|option| *option != HideOption::Show && !preselected.is_empty()) {
        app.hide_clouds_in_view(i, view, option, &preselected);
        return Some(app.finish_dispatch(command_text));
    }
    if option == Some(HideOption::Show) && !clouds.iter().any(|(.., hidden)| *hidden) {
        app.command_line.push_info(crate::t!("The current view hides no point cloud.").as_ref());
        return Some(app.finish_dispatch(command_text));
    }
    let command = PointCloudHideCommand::new(clouds, preselected, option);
    app.command_line.push_info(&crate::command::CadCommand::prompt(&command));
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

/// What the command hands back: `_POINTCLOUDHIDE_APPLY <option> <handle>…`.
fn start_apply(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].active_cmd = None;
    let mut words = command_text.split_whitespace().skip(1);
    if let Some(option) = words.next().and_then(HideOption::parse) {
        let handles: Vec<Handle> =
            words.filter_map(|word| u64::from_str_radix(word, 16).ok()).map(Handle::new).collect();
        let view = app.tabs[i].scene.view_state.active_model_tile.get();
        app.hide_clouds_in_view(i, view, option, &handles);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_pointcloudhide,
});

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(APPLY)),
    start: start_apply,
});
