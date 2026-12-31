//! The right-edge underlay and xref tools: their state comes from the
//! selection, their buttons edit it.

use super::*;
use crate::ui::ribbon::UnderlayContext;
use document::entities::{Underlay, UnderlayDisplayFlags};

impl OpenCADStudio {
    /// The selected underlays when they are all of one kind, or nothing
    /// when anything else (or another kind) is selected.
    fn selected_pdf_underlays(&self, i: usize) -> Vec<(document::Handle, Underlay)> {
        let mut out: Vec<(document::Handle, Underlay)> = Vec::new();
        for (handle, entity) in self.tabs[i].scene.selected_entities() {
            match entity {
                document::EntityType::Underlay(u)
                    if out
                        .first()
                        .is_none_or(|(_, first)| first.underlay_type == u.underlay_type) =>
                {
                    out.push((handle, u.as_ref().clone()));
                }
                _ => return Vec::new(),
            }
        }
        out
    }

    /// The selected xrefs, or nothing when anything else is selected.
    pub(in crate::app) fn selected_xrefs(&self, i: usize) -> Vec<document::Handle> {
        let doc = &self.tabs[i].scene.session.document;
        let mut out = Vec::new();
        for (handle, entity) in self.tabs[i].scene.selected_entities() {
            let xref = match entity {
                document::EntityType::Insert(ins) => doc
                    .block_records
                    .get(&ins.block_name)
                    .is_some_and(|br| br.flags.is_xref || br.flags.is_xref_overlay),
                _ => false,
            };
            if !xref {
                return Vec::new();
            }
            out.push(handle);
        }
        out
    }

    /// The selection context for the right-edge tools: the selected PDF
    /// underlay's switches while only underlays are selected, or that only
    /// xrefs are.
    pub(in crate::app) fn sync_underlay_tab(&mut self) {
        let i = self.active_tab;
        let xref = !self.tabs[i].is_start && !self.selected_xrefs(i).is_empty();
        let context = if self.tabs[i].is_start {
            None
        } else {
            self.selected_pdf_underlays(i)
                .first()
                .map(|(_, u)| UnderlayContext {
                    kind: u.underlay_type,
                    monochrome: u.flags.contains(UnderlayDisplayFlags::MONOCHROME),
                    shown: u.flags.contains(UnderlayDisplayFlags::ON),
                    snap: crate::scene::model::pdf_vector::underlay_osnap(u.underlay_type),
                })
        };
        self.ribbon.set_underlay_context(context, xref);
        let clouds = if self.tabs[i].is_start {
            Vec::new()
        } else {
            self.selected_point_clouds(i)
        };
        self.ribbon
            .set_point_cloud_context(clouds.first().map(|(_, data)| data.show_cropping));
    }

    /// The selected point clouds, or nothing when anything else is selected.
    fn selected_point_clouds(
        &self,
        i: usize,
    ) -> Vec<(document::Handle, document::entities::PointCloudExData)> {
        let mut out = Vec::new();
        for (handle, entity) in self.tabs[i].scene.selected_entities() {
            match entity {
                document::EntityType::Extended(extended) => match &extended.data {
                    document::entities::ExtendedEntityData::PointCloudEx(data) => {
                        out.push((handle, data.clone()))
                    }
                    _ => return Vec::new(),
                },
                _ => return Vec::new(),
            }
        }
        out
    }

    /// POINTCLOUDSTYLIZE's result, for the tests of other commands.
    #[cfg(test)]
    pub(in crate::app) fn stylize_point_clouds_for_test(&mut self, i: usize, handles: &[document::Handle], stylization: i16) {
        self.stylize_point_clouds(i, handles, stylization);
    }

    /// POINTCLOUDSTYLIZE's result: the clouds that carry the data take the
    /// stylization (one undo step); the rest are named.
    fn stylize_point_clouds(&mut self, i: usize, handles: &[document::Handle], stylization: i16) {
        let mut done = Vec::new();
        for &handle in handles {
            if self.tabs[i].scene.is_layer_locked(handle) {
                continue;
            }
            let document = &self.tabs[i].scene.session.document;
            let Some(document::EntityType::Extended(extended)) = document.get_entity(handle) else {
                continue;
            };
            let document::entities::ExtendedEntityData::PointCloudEx(data) = &extended.data else {
                continue;
            };
            let source = crate::scene::model::point_cloud::resolve_source(document, data);
            let cloud = source
                .as_ref()
                .and_then(|path| crate::scene::model::point_cloud::cached(path));
            let supported = match (stylization, &cloud) {
                // Classification needs classes: found by POINTCLOUDCLASSIFY or
                // in the file.
                (6, None) => false,
                (6, Some(c)) => source.as_ref().is_some_and(|path| {
                    crate::scene::model::point_cloud::classes::of(path, c).is_some()
                }),
                (_, None) => true,
                (1, Some(c)) => c.has_rgb,
                (5, Some(c)) => c.has_intensity,
                // The file has them, or POINTCLOUDCOMPARE found them.
                (3, Some(c)) => {
                    c.has_normals || source.as_deref().is_some_and(crate::scene::model::point_cloud::measured::has_normals)
                }
                _ => true,
            };
            if supported {
                done.push(handle);
            } else {
                self.command_line.push_info(&format!(
                    "The selected point cloud({}) does not support this stylization type.",
                    data.name
                ));
            }
        }
        if !done.is_empty() {
            self.push_undo_snapshot(i, "POINTCLOUDSTYLIZE");
            for handle in &done {
                if let Some(document::EntityType::Extended(extended)) =
                    self.tabs[i].scene.session.document.get_entity_mut(*handle)
                {
                    if let document::entities::ExtendedEntityData::PointCloudEx(data) =
                        &mut extended.data
                    {
                        crate::entities::extended::set_point_cloud_stylization(data, stylization);
                    }
                }
            }
            let changes: Vec<_> = done
                .iter()
                .map(|h| (*h, crate::scene::ChangeKind::Modified))
                .collect();
            self.tabs[i].scene.bump_entities(&changes);
            self.tabs[i].dirty = true;
            self.refresh_properties();
        }
        self.command_line
            .push_output(&format!("{} point cloud(s) stylized", done.len()));
    }

    /// One undo step that edits every selected point cloud not locked.
    fn edit_selected_point_clouds(
        &mut self,
        i: usize,
        label: &str,
        edit: impl Fn(&mut document::entities::PointCloudExData),
    ) {
        let handles: Vec<_> = self
            .selected_point_clouds(i)
            .into_iter()
            .map(|(h, _)| h)
            .filter(|h| !self.tabs[i].scene.is_layer_locked(*h))
            .collect();
        if handles.is_empty() {
            return;
        }
        self.push_undo_snapshot(i, label);
        for handle in &handles {
            if let Some(document::EntityType::Extended(extended)) =
                self.tabs[i].scene.session.document.get_entity_mut(*handle)
            {
                if let document::entities::ExtendedEntityData::PointCloudEx(data) =
                    &mut extended.data
                {
                    edit(data);
                }
            }
        }
        let changes: Vec<_> = handles
            .iter()
            .map(|h| (*h, crate::scene::ChangeKind::Modified))
            .collect();
        self.tabs[i].scene.bump_entities(&changes);
        self.tabs[i].dirty = true;
        self.refresh_properties();
    }

    /// A Point Cloud Manager click: a switch writes the cloud's hidden scans
    /// and regions as one undo step; the rest is palette state.
    pub(in crate::app) fn update_pc_manager(
        &mut self,
        message: crate::ui::window::pc_manager::PcManagerMsg,
    ) -> Task<Message> {
        use crate::modules::insert::pc_hide::HideOption;
        use crate::scene::model::point_cloud::UNASSIGNED_OFF;
        use crate::ui::window::pc_manager::{self, PcManagerMsg, Row};
        let i = self.active_tab;
        match message {
            PcManagerMsg::Toggle(handle, row) => {
                let Some(cloud) = pc_manager::clouds(&self.tabs[i].scene.session.document, &[])
                    .into_iter()
                    .find(|c| c.handle == handle)
                else {
                    return Task::none();
                };
                if self.tabs[i].scene.is_layer_locked(handle) {
                    return Task::none();
                }
                // A scan named by its file name (automation) is the scan with that name.
                let row = match row {
                    Row::Scan(key) => Row::Scan(
                        cloud
                            .scans
                            .iter()
                            .find(|(name, _)| *name == key)
                            .map_or(key, |(_, id)| id.clone()),
                    ),
                    row => row,
                };
                let hidden = pc_manager::toggled(&cloud.hidden, &cloud.scans, &row);
                self.push_undo_snapshot(i, "POINTCLOUDMANAGER");
                if let Some(document::EntityType::Extended(extended)) =
                    self.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    if let document::entities::ExtendedEntityData::PointCloudEx(data) =
                        &mut extended.data
                    {
                        data.hidden_regions = if hidden.iter().any(|h| h == UNASSIGNED_OFF) {
                            vec![0]
                        } else {
                            Vec::new()
                        };
                        data.hidden_scans =
                            hidden.into_iter().filter(|h| h != UNASSIGNED_OFF).collect();
                    }
                }
                self.tabs[i]
                    .scene
                    .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
                self.tabs[i].dirty = true;
            }
            PcManagerMsg::Expand(key) => {
                if !self.palettes.pc_manager.collapsed.remove(&key) {
                    self.palettes.pc_manager.collapsed.insert(key);
                }
            }
            PcManagerMsg::Select(key) => {
                self.palettes.pc_manager.selected = Some(key);
                self.palettes.pc_manager.list_keys.active = true;
            }
            PcManagerMsg::Search(text) => {
                self.palettes.pc_manager.search = text;
                self.palettes.pc_manager.list_keys.active = false;
            }
            PcManagerMsg::ListScrolled(view) => {
                self.palettes.pc_manager.list_keys.view = Some(view);
            }
            PcManagerMsg::CollapseAll => {
                let clouds = pc_manager::clouds(&self.tabs[i].scene.session.document, &[]);
                self.palettes.pc_manager
                    .collapsed
                    .extend(pc_manager::folding_keys(&clouds));
            }
            PcManagerMsg::ExpandAll => self.palettes.pc_manager.collapsed.clear(),
            PcManagerMsg::View(tile) => self.follow_clicked_view(tile),
            PcManagerMsg::Eye(handle) => {
                if let Some(views) = self.pc_manager_views(i) {
                    let option = if views.hidden.contains(&handle) { HideOption::Show } else { HideOption::Hide };
                    self.hide_clouds_in_view(i, views.chosen, option, &[handle]);
                }
            }
            PcManagerMsg::OnlySelected => {
                let chosen = pc_manager::chosen_clouds(&self.palettes.pc_manager, &self.tabs[i].scene.session.document);
                if let Some(views) = self.pc_manager_views(i).filter(|_| !chosen.is_empty()) {
                    self.hide_clouds_in_view(i, views.chosen, HideOption::Only, &chosen);
                }
            }
            PcManagerMsg::Align(handle) => return self.dispatch_command(&format!("{} {:X}", crate::modules::civil::cloud_align::pick::NAME, handle.value())),
            PcManagerMsg::ShowAll => {
                if let Some(views) = self.pc_manager_views(i) {
                    self.hide_clouds_in_view(i, views.chosen, HideOption::All, &[]);
                }
            }
        }
        Task::none()
    }

    /// The views the manager's eyes can work on; none on a layout.
    pub(in crate::app) fn pc_manager_views(&self, i: usize) -> Option<crate::ui::window::pc_manager::Views> {
        crate::ui::window::pc_manager::Views::of(&self.palettes.pc_manager, self.tabs[i].id, &self.tabs[i].scene)
    }

    /// The manager's eyes work on the view last clicked, not on the one the
    /// pointer crosses on its way to the manager.
    pub(in crate::app) fn follow_clicked_view(&mut self, tile: usize) {
        let tab = &self.tabs[self.active_tab];
        let count = tab.scene.view_state.model_tiles.borrow().len();
        self.palettes.pc_manager.view = Some((tab.id, count, tile));
    }

    /// One undo step that edits every selected PDF underlay.
    fn edit_selected_underlays(&mut self, i: usize, label: &str, edit: impl Fn(&mut Underlay)) {
        let handles: Vec<_> = self
            .selected_pdf_underlays(i)
            .into_iter()
            .map(|(h, _)| h)
            .filter(|h| !self.tabs[i].scene.is_layer_locked(*h))
            .collect();
        if handles.is_empty() {
            return;
        }
        self.push_undo_snapshot(i, label);
        for handle in &handles {
            if let Some(document::EntityType::Underlay(u)) =
                self.tabs[i].scene.session.document.get_entity_mut(*handle)
            {
                edit(u);
            }
            self.tabs[i].scene.reseed_derived_caches(*handle);
        }
        let changes: Vec<_> = handles
            .iter()
            .map(|h| (*h, crate::scene::ChangeKind::Modified))
            .collect();
        self.tabs[i].scene.bump_entities(&changes);
        self.tabs[i].dirty = true;
        self.refresh_properties();
    }

}

inventory::submit!(crate::command::CommandStart::new(
    &["POINTCLOUDSTYLIZE"],
    || Box::new(
        crate::modules::draw::select::SelectObjectsCommand::with_prompt(
            "POINTCLOUDSTYLIZE",
            "_PCSTYLIZE",
            "Select point cloud objects:"
        )
    )
));

fn start_pdfulmono(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let on = !app
        .selected_pdf_underlays(i)
        .first()
        .is_some_and(|(_, u)| u.flags.contains(UnderlayDisplayFlags::MONOCHROME));
    app.edit_selected_underlays(i, "PDFADJUST", |u| u.set_monochrome(on));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_PDFULMONO"],
    start_pdfulmono
));

fn start_pdfulshow(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let on = !app
        .selected_pdf_underlays(i)
        .first()
        .is_some_and(|(_, u)| u.flags.contains(UnderlayDisplayFlags::ON));
    app.edit_selected_underlays(i, "PDFUNDERLAY", |u| u.set_on(on));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_PDFULSHOW"],
    start_pdfulshow
));

/// Enable Snap switches PDFOSNAP, DWFOSNAP or DGNOSNAP.
fn start_pdfulsnap(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let Some((_, underlay)) = app.selected_pdf_underlays(i).into_iter().next() else {
        return Some(Task::none());
    };
    let kind = underlay.underlay_type;
    let on = !crate::scene::model::pdf_vector::underlay_osnap(kind);
    crate::scene::model::pdf_vector::set_underlay_osnap(kind, on);
    app.tabs[i].scene.reseed_underlays();
    app.sync_underlay_tab();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_PDFULSNAP"],
    start_pdfulsnap
));

/// External Reference tab: the selected xrefs.
fn start_xrefedit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let Some(&handle) = app.selected_xrefs(i).first() else {
        return Some(Task::none());
    };
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(handle, true);
    let command = if cmd == "_XREFEDIT" {
        "REFEDIT"
    } else {
        "XOPEN"
    };
    Some(app.dispatch_command(command))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_XREFEDIT", "_XREFOPEN"],
    start_xrefedit
));

fn start_xrefclip(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    let inserts = app.selected_xrefs(i);
    if inserts.is_empty() {
        return Some(Task::none());
    }
    let clipped = inserts.iter().any(|h| {
        crate::scene::pick::xclip::filter_handle(&app.tabs[i].scene.session.document, *h)
            .is_some()
    });
    let (command, first) =
        crate::modules::insert::xclip::XclipCommand::start_new_boundary(
            inserts, clipped,
        );
    if let crate::command::CmdResult::ReportMeasurement(text) = first {
        for line in text.lines() {
            app.command_line.push_output(line);
        }
    }
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_XREFCLIP"],
    start_xrefclip
));

fn start_xrefunclip(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let inserts = app.selected_xrefs(i);
    if !inserts.is_empty() {
        app.apply_xclip(
            i,
            inserts,
            crate::modules::insert::xclip::XclipAction::Delete,
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_XREFUNCLIP"],
    start_xrefunclip
));

/// The chosen objects' point clouds, then the option.
fn start_pcstylize(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::command::CadCommand;
    let handles: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .filter(|(_, entity)| crate::scene::is_point_cloud(entity))
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        return Some(app.finish_dispatch(cmd));
    }
    let command =
        crate::modules::insert::pc_stylize::PointCloudStylizeCommand::new(handles);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_PCSTYLIZE"],
    start_pcstylize
));

fn start_pccropshow(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let on = !app
        .selected_point_clouds(i)
        .first()
        .is_some_and(|(_, data)| data.show_cropping);
    app.edit_selected_point_clouds(i, "POINTCLOUDCROP", |data| {
        data.show_cropping = on
    });
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_PCCROPSHOW"],
    start_pccropshow
));

/// The Point Cloud Manager docks on the right like External
/// References and opens expanded.
fn start_pointcloudmanager(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let id = crate::ui::dock::PanelId::PointCloudManager;
    app.float_on_first_open(id);
    app.palettes.pc_manager.show = true;
    app.dock_open_at_default(id);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["POINTCLOUDMANAGER"],
    start_pointcloudmanager
));

fn start_pointcloudmanagerclose(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.palettes.pc_manager.show = false;
    app.dock_unpeek(crate::ui::dock::PanelId::PointCloudManager);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["POINTCLOUDMANAGERCLOSE"],
    start_pointcloudmanagerclose
));

fn start_pdfulunclip(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.edit_selected_underlays(i, "PDFCLIP", |u| {
        u.clip_boundary_vertices.clear();
        u.clip_inverted = false;
        u.flags -= UnderlayDisplayFlags::CLIPPING;
    });
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_PDFULUNCLIP"],
    start_pdfulunclip
));

fn start_pdfulclip(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    let Some((handle, underlay)) = app.selected_pdf_underlays(i).into_iter().next()
    else {
        return Some(Task::none());
    };
    let (command, first) =
        crate::modules::insert::pdf_clip::PdfClipCommand::new_boundary(
            handle, underlay,
        );
    if let crate::command::CmdResult::ReportMeasurement(text) = first {
        for line in text.lines() {
            app.command_line.push_output(line);
        }
    }
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_PDFULCLIP"],
    start_pdfulclip
));

fn start_pdfulimport(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    let Some((handle, _)) = app.selected_pdf_underlays(i).into_iter().next() else {
        return Some(Task::none());
    };
    let command =
        crate::modules::insert::pdf_import::PdfImportCommand::for_underlay(handle);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_PDFULIMPORT"],
    start_pdfulimport
));

fn start_pcstylizeapply_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let c = command_text;
    let mut parts = c.split_whitespace().skip(1);
    let stylization: i16 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(1);
    let handles: Vec<document::Handle> = parts
        .filter_map(|h| u64::from_str_radix(h, 16).ok())
        .map(document::Handle::new)
        .collect();
    app.stylize_point_clouds(i, &handles, stylization);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_PCSTYLIZEAPPLY ",
    start: start_pcstylizeapply_args,
});

/// Point cloud tools: a crop of the first selected cloud, or the
/// crops of every selected one. `option` is the crop's shape option.
fn start_pccrop(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
    option: &str,
) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    let Some(&(handle, _)) = app.selected_point_clouds(i).first() else {
        return Some(Task::none());
    };
    if app.tabs[i].scene.is_layer_locked(handle) {
        return Some(Task::none());
    }
    let Some(document::EntityType::Extended(cloud)) =
        app.tabs[i].scene.session.document.get_entity(handle).cloned()
    else {
        return Some(Task::none());
    };
    let command = crate::modules::insert::pc_crop::PointCloudCropCommand::for_cloud(
        handle, *cloud, option,
    );
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_PCCROPRECT"],
    |app, text, i| start_pccrop(app, text, i, "")
));
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_PCCROPPOLY"],
    |app, text, i| start_pccrop(app, text, i, "P")
));
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_PCCROPCIRC"],
    |app, text, i| start_pccrop(app, text, i, "C")
));

fn start_pccropinvert(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.edit_selected_point_clouds(i, "POINTCLOUDCROP", |data| {
    for crop in &mut data.croppings {
        crop.inverted = !crop.inverted;
    }
});
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_PCCROPINVERT"],
    start_pccropinvert
));

fn start_pcuncrop(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app
    .edit_selected_point_clouds(i, "POINTCLOUDUNCROP", |data| data.croppings.clear());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_PCUNCROP"],
    start_pcuncrop
));
