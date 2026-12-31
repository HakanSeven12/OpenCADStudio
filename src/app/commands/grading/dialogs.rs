//! What the pallets' and windows' messages do.

use super::*;

/// Sets the field of the window on top that `message` is about; gives back a
/// message that does more than that.
fn set_window_field(top: Option<&mut GradingWindow>, message: G) -> Option<G> {
    match message {
        G::Name(s) => match top {
            Some(GradingWindow::CreateGroup(w)) => w.name = s,
            Some(GradingWindow::GroupProps(w)) => w.name = s,
            _ => {}
        },
        G::Description(a) => {
            if let Some(GradingWindow::CreateGroup(w)) = top {
                w.description.0.perform(a);
            }
        }
        G::DescriptionText(s) => match top {
            Some(GradingWindow::CreateGroup(w)) => w.description = Multiline::new(&s),
            Some(GradingWindow::GroupProps(w)) => w.description = s,
            _ => {}
        },
        G::UseGroupName(on) => {
            if let Some(GradingWindow::CreateGroup(w)) = top {
                w.use_group_name = on;
            }
        }
        G::Style(s) => {
            if let Some(GradingWindow::CreateGroup(w)) = top {
                w.style = w.styles.iter().position(|x| x.0 == s).unwrap_or(w.style);
            }
        }
        G::Spacing(s) => match top {
            Some(GradingWindow::CreateGroup(w)) => w.spacing = s,
            Some(GradingWindow::GroupProps(w)) => w.spacing = s,
            _ => {}
        },
        G::Angle(s) => match top {
            Some(GradingWindow::CreateGroup(w)) => w.angle = s,
            Some(GradingWindow::GroupProps(w)) => w.angle = s,
            _ => {}
        },
        G::BaseOn(on) => match top {
            Some(GradingWindow::CreateGroup(w)) => w.base_on = on,
            Some(GradingWindow::GroupProps(w)) => w.base_on = on,
            _ => {}
        },
        G::Base(s) => match top {
            Some(GradingWindow::CreateGroup(w)) => w.base = w.surfaces.iter().position(|x| x.0 == s).unwrap_or(w.base),
            Some(GradingWindow::GroupProps(w)) => w.base = w.surfaces.iter().position(|x| x.0 == s).unwrap_or(w.base),
            _ => {}
        },
        G::Site(s) => {
            if let Some(GradingWindow::SelectGroup(w)) = top {
                w.site = w.sites.iter().position(|x| x.0 == s).unwrap_or(w.site);
                w.group = 0;
            }
        }
        G::Group(s) => match top {
            Some(GradingWindow::SelectGroup(w)) => w.group = w.sites.get(w.site).and_then(|x| x.1.iter().position(|y| y.0 == s)).unwrap_or(w.group),
            Some(GradingWindow::GradingProps(w)) => w.group = w.groups.iter().position(|y| y.0 == s).unwrap_or(w.group),
            _ => {}
        },
        G::CutStyle(s) => {
            if let Some(GradingWindow::GradingProps(w)) = top {
                w.cut_style = w.styles.iter().position(|x| *x == s).unwrap_or(w.cut_style);
            }
        }
        G::FillStyle(s) => {
            if let Some(GradingWindow::GradingProps(w)) = top {
                w.fill_style = w.styles.iter().position(|x| *x == s).unwrap_or(w.fill_style);
            }
        }
        G::Surface(s) => match top {
            Some(GradingWindow::SelectSurface(w)) => w.surface = w.surfaces.iter().position(|x| x.0 == s).unwrap_or(w.surface),
            Some(GradingWindow::FromSurface(w)) => w.surface = w.surfaces.iter().position(|x| x.0 == s).unwrap_or(w.surface),
            _ => {}
        },
        other => return set_step_window_field(top, other),
    }
    None
}

/// [`set_window_field`] for the elevation, layer, criteria and balance windows.
fn set_step_window_field(top: Option<&mut GradingWindow>, message: G) -> Option<G> {
    match message {
        G::FlattenGrade(grade) => {
            if let Some(GradingWindow::Flatten(g)) = top {
                *g = grade;
            }
        }
        G::InsertStation(text) => {
            if let Some(GradingWindow::InsertPoint(w)) = top {
                w.station = text;
            }
        }
        G::InsertElevation(text) => {
            if let Some(GradingWindow::InsertPoint(w)) = top {
                w.elevation = text;
            }
        }
        G::SurfaceBreaks(on) => {
            if let Some(GradingWindow::FromSurface(w)) = top {
                w.breaks = on;
            }
        }
        G::SurfaceRelative(on) => {
            if let Some(GradingWindow::FromSurface(w)) = top {
                w.relative = on;
            }
        }
        G::SurfaceHeight(text) => {
            if let Some(GradingWindow::FromSurface(w)) = top {
                w.height = text;
            }
        }
        G::Layer(s) => {
            if let Some(GradingWindow::Layer(w)) = top {
                w.layer = s;
            }
        }
        G::InfillStyle(s) => {
            if let Some(GradingWindow::InfillStyle(w)) = top {
                w.style = w.styles.iter().position(|x| *x == s).unwrap_or(w.style);
            }
        }
        G::Set(s) => match top {
            Some(GradingWindow::CriteriaSet(w)) => w.set = w.sets.iter().position(|x| *x == s).unwrap_or(w.set),
            Some(GradingWindow::EndCriteria(w)) => {
                if let Some(k) = w.sets.iter().position(|x| x.0 == s).filter(|k| *k != w.set) {
                    (w.set, w.criteria) = (k, 0);
                }
            }
            _ => {}
        },
        G::EndCriteria(s) => {
            if let Some(GradingWindow::EndCriteria(w)) = top {
                w.criteria = w.sets.get(w.set).and_then(|x| x.1.iter().position(|c| *c == s)).unwrap_or(w.criteria);
            }
        }
        G::CriteriaName(s) => {
            if let Some(GradingWindow::Criteria(w)) = top {
                w.criteria.name = s;
            }
        }
        G::CriteriaDescription(s) => {
            if let Some(GradingWindow::Criteria(w)) = top {
                w.criteria.description = s;
            }
        }
        G::CriteriaParam(key, text) => {
            if let Some(GradingWindow::Criteria(w)) = top {
                w.edits.retain(|e| e.0 != key);
                if !set_param(&mut w.criteria, key, &text) {
                    w.edits.push((key, text));
                }
            }
        }
        G::CriteriaLock(key, on) => {
            if let Some(GradingWindow::Criteria(w)) = top {
                set_lock(&mut w.criteria, key, on);
            }
        }
        G::Required(s) => {
            if let Some(GradingWindow::AutoBalance(w)) = top {
                w.required = s;
            }
        }
        other => return Some(other),
    }
    None
}

impl OpenCADStudio {
    /// The pallets' and windows' messages.
    pub(in crate::app) fn on_grading_dialog(&mut self, message: G) -> Task<Message> {
        let d = &mut self.dialogs.grading_dialogs;
        if let Some(w) = d.windows.last_mut() {
            match w {
                GradingWindow::CreateGroup(w) => w.error = None,
                GradingWindow::Criteria(w) => w.error = None,
                GradingWindow::AutoBalance(w) => w.error = None,
                GradingWindow::GradingProps(w) => w.error = None,
                GradingWindow::GroupProps(w) => w.error = None,
                _ => {}
            }
        }
        // Most messages set one field of the window on top.
        let Some(message) = set_window_field(d.windows.last_mut(), message) else { return Task::none() };
        let top = d.windows.last_mut();
        match message {
            G::Button(id) => return self.grading_button(id),
            G::ToolFold(k) => {
                let tools = &mut self.dialogs.grading_dialogs.tools;
                tools.fold = (tools.fold != Some(k)).then_some(k);
            }
            G::PickCriteria(name) => {
                let d = self.grading_doc();
                if let Some(k) = d.sets.get(d.set).and_then(|s| s.1.iter().position(|c| c.name == name)) {
                    d.criteria = k;
                    d.edits.clear();
                    self.grading_keep_criteria();
                }
            }
            G::Param(key, text) => {
                self.set_grading_param(key, text);
            }
            G::Lock(key, on) => {
                if let Some(c) = self.grading_doc().current_mut() {
                    set_lock(c, key, on);
                }
            }
            G::OpenName => {
                if let Some(GradingWindow::CreateGroup(w)) = top {
                    w.name_step = Some(NameStep { text: w.name.clone(), style: w.number_style, start: w.start.to_string(), increment: w.increment.to_string() });
                    self.reset_modal_geometry();
                }
            }
            G::AutoSurface(on) => match top {
                Some(GradingWindow::CreateGroup(w)) => w.auto_surface = on,
                // Measured: checked, Create Surface at once under the next
                // surface name (Cancel of the properties takes the surface
                // back); cleared, whether the surface goes is asked first.
                Some(GradingWindow::GroupProps(w)) => {
                    let (group, base) = (w.group, w.base_on.then(|| w.surfaces.get(w.base).map(|s| s.1)).flatten());
                    let surface = w.surface.clone();
                    self.set_auto_surface(group, base, surface, on);
                }
                _ => {}
            },
            // Measured: the window closes and the prompt asks again.
            G::Tab(k) => {
                if let Some(GradingWindow::CreateGroup(w)) = top {
                    w.tab = k;
                    w.style_menu = false;
                    self.refit_tool_window(ModalKind::Grading);
                }
            }
            // The section's state is kept for the session (both windows).
            G::Fold(f) => {
                self.dialogs.grading_dialogs.folds.toggle(f);
                let folds = self.dialogs.grading_dialogs.folds;
                match self.dialogs.grading_dialogs.windows.last_mut() {
                    Some(GradingWindow::GradingProps(w)) => w.folds = folds,
                    Some(GradingWindow::GroupProps(w)) => w.folds = folds,
                    _ => {}
                }
                self.refit_tool_window(ModalKind::Grading);
            }
            G::StyleMenu(list) => {
                match top {
                    Some(GradingWindow::GradingProps(w)) => w.style_menu = list,
                    Some(GradingWindow::CreateGroup(w)) => w.style_menu = list.is_some(),
                    Some(GradingWindow::InfillStyle(w)) => w.menu = list.is_some(),
                    _ => {}
                }
                self.refit_tool_window(ModalKind::Grading);
            }
            G::StyleAct(fill, act) => {
                self.window_style_act(fill, act);
            }
            G::StyleDetail(fill) => self.open_grading_style_detail(fill),
            G::ToolStyle(k, name) => {
                self.dialogs.grading_dialogs.tools.style_menu = None;
                self.grading_doc().styles[usize::from(k.min(2))] = Some(name);
            }
            G::ToolStyleMenu(k) => self.dialogs.grading_dialogs.tools.style_menu = k,
            G::ToolStyleAct(k, act) => {
                self.tool_style_act(k, act);
            }
            G::GradingStyle(m) => self.grading_style_msg(m),
            G::SelectGrading => {
                self.active_modal = None;
                self.grading_window_closed();
            }
            G::Apply => {
                if let Some(GradingWindow::GroupProps(w)) = top.cloned() {
                    if self.group_props_apply(&w) {
                        // Measured: the field and the title show the name
                        // as written.
                        let name = group_name(&self.tabs[self.active_tab].scene.session.document, Some(w.group));
                        if let Some(GradingWindow::GroupProps(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
                            w.name = name.clone();
                            w.written = name;
                        }
                    }
                }
            }
            G::EditorParam(key, text) => self.grading_editor_value(key, text),
            G::EditorSurface(name) => self.grading_editor_surface(name),
            G::Elevation(m) => {
                self.on_elevation_editor(m);
                self.elevation_marks();
                // QUICKPROFILE opened a section: its point clouds, if ticked.
                return self.quick_profile_cut_pending(self.active_tab);
            }
            G::EditorTab(grading_editor) => self.show_grading_editor(if grading_editor { PanelId::GradingEditor } else { PanelId::GradingElevationEditor }),
            G::PickSite => self.grading_pick_start("site"),
            G::PickGroup => self.grading_pick_start("group"),
            G::CreateGroup => self.open_create_grading_group(),
            // Measured: Yes deletes the surface; No keeps it built from the
            // gradings' lines, no longer the group's ("converted to a
            // detached surface"); either way the group keeps its base.
            G::DeleteSurface(delete) => {
                self.delete_group_surface(delete);
            }
            G::PickSurface => self.grading_pick_start("surface"),
            G::OpenLayer => {
                if let Some(GradingWindow::Layer(w)) = top {
                    w.step = Some(ObjectLayerStep { base: w.layer.clone(), modifier: crate::ui::window::surface_dialogs::Modifier::None, value: String::new(), list: None });
                    self.reset_modal_geometry();
                }
            }
            G::Selection(on) => self.dialogs.grading_dialogs.volume.selection = on,
            G::Step(s) => self.dialogs.grading_dialogs.volume.step = s,
            G::Ok => self.grading_ok(),
            G::DismissError => {}
            G::Help(topic) => self.show_grading_help(topic),
            // Set above.
            _ => {}
        }
        Task::none()
    }

    /// One value of the current criteria, as typed in the pallet.
    fn set_grading_param(&mut self, key: ParamKey, text: String) {
        let d = self.grading_doc();
        let Some(c) = d.current_mut() else { return };
        let mut edited = c.clone();
        let read = set_param(&mut edited, key, &text);
        if read {
            *c = edited.clone();
        }
        d.edits.retain(|e| e.0 != key);
        if read {
            if edited.record.is_some() {
                self.write_criteria(&edited, true);
            }
        } else {
            d.edits.push((key, text));
        }
    }

    /// Automatic Surface Creation of the group's properties; `surface` is the
    /// name of the surface it has now.
    fn set_auto_surface(
        &mut self,
        group: u64,
        base: Option<u64>,
        surface: Option<String>,
        on: bool,
    ) {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let tessellation = grading::tessellation_of(doc, Handle::new(group));
        if on {
            self.open_create_surface(Purpose::Grading(group, base, tessellation.0, tessellation.1));
        } else if let Some(name) = surface {
            self.grading_window(GradingWindow::DeleteSurface(name));
        } else {
            self.push_undo_snapshot(i, "GRADINGGROUPPROPERTIES");
            let doc = &mut self.tabs[i].scene.session.document;
            match grading::set_group_surfaces(doc, Handle::new(group), None, base.map(Handle::new), tessellation) {
                Ok(()) => {
                    self.tabs[i].dirty = true;
                    self.grading_group_props_refresh();
                }
                Err(e) => {
                    self.group_props_failed(e);
                }
            }
        }
    }

    /// What the style list of the window on top does with its style.
    fn window_style_act(&mut self, fill: bool, act: StyleAct) {
        let top = self.dialogs.grading_dialogs.windows.last_mut();
        match top {
            Some(GradingWindow::GradingProps(w)) => {
                w.style_menu = None;
                w.style_last[usize::from(fill)] = act;
            }
            Some(GradingWindow::CreateGroup(w)) => {
                w.style_menu = false;
                w.style_last = act;
            }
            Some(GradingWindow::InfillStyle(w)) => {
                w.menu = false;
                w.last = act;
            }
            _ => {}
        }
        self.refit_tool_window(ModalKind::Grading);
        match (self.dialogs.grading_dialogs.windows.last(), act) {
            (Some(GradingWindow::GradingProps(_)), StyleAct::Pick) => self.grading_pick_start(if fill { "fillstyle" } else { "cutstyle" }),
            (Some(GradingWindow::GradingProps(_)), act) => self.open_grading_style(fill, act),
            (Some(GradingWindow::CreateGroup(_)), StyleAct::Copy) => self.copy_group_surface_style(),
            (Some(GradingWindow::CreateGroup(_)), StyleAct::Pick) => self.grading_pick_start("surfstyle"),
            // Measured: "Select a Grading or [Site]:", the picked
            // grading's style (its cut style).
            (Some(GradingWindow::InfillStyle(_)), StyleAct::Pick) => self.grading_pick_start("cutstyle"),
            (Some(GradingWindow::InfillStyle(w)), act) => {
                let current = w.styles.get(w.style).cloned().unwrap_or_default();
                self.open_grading_style_of(current, false, None, act);
            }
            _ => {}
        }
    }

    /// What a style list of the pallet does with its style.
    fn tool_style_act(&mut self, k: u8, act: StyleAct) {
        self.dialogs.grading_dialogs.tools.style_menu = None;
        match act {
            StyleAct::Pick => {
                self.dialogs.grading_dialogs.tools.style_pick = Some(k);
                self.grading_pick_start(if k == 2 { "fillstyle" } else { "cutstyle" });
            }
            _ => {
                let tab = &self.tabs[self.active_tab];
                let chosen = self.dialogs.grading_dialogs.docs.get(&tab.id).map(|d| d.styles.clone()).unwrap_or_default();
                let current = tool_styles(&tab.scene.session.document, &chosen)[usize::from(k.min(2))].clone();
                self.open_grading_style_of(current, k == 2, Some(k), act);
            }
        }
    }

    /// The answer to whether the group's surface is deleted.
    fn delete_group_surface(&mut self, delete: bool) {
        let Some(GradingWindow::DeleteSurface(name)) = self.dialogs.grading_dialogs.windows.pop() else { return };
        self.reset_modal_geometry();
        self.refit_tool_window(ModalKind::Grading);
        let Some(GradingWindow::GroupProps(w)) = self.dialogs.grading_dialogs.windows.last() else { return };
        let (group, base) = (Handle::new(w.group), w.base_on.then(|| w.surfaces.get(w.base).map(|s| Handle::new(s.1))).flatten());
        let i = self.active_tab;
        let surface = grading::group_surfaces(&self.tabs[i].scene.session.document, group).0;
        if surface.is_some_and(|s| self.reject_locked_edit(i, s)) {
            return;
        }
        self.push_undo_snapshot(i, "GRADINGGROUPPROPERTIES");
        let doc = &mut self.tabs[i].scene.session.document;
        match grading::clear_group_surface(doc, group, base, delete) {
            Ok(surface) => {
                if let Some(s) = surface {
                    // On the screen, in the selection and in what
                    // follows the surface too.
                    match delete {
                        true => self.tabs[i].scene.erase_entities(&[s]),
                        false => self.tabs[i].scene.bump_entities(&[(s, crate::scene::ChangeKind::Modified)]),
                    }
                    self.refresh_properties();
                }
                self.tabs[i].dirty = true;
                self.grading_group_props_refresh();
                if !delete {
                    self.command_line.push_info(&crate::tf!("Surface \"{}\" has been converted to a detached surface.", name));
                }
            }
            Err(e) => {
                self.group_props_failed(e);
            }
        }
    }

    fn show_grading_help(&mut self, topic: &str) {
        self.command_line.push_info(
            crate::t!(match topic {
                "group" => "A grading group holds gradings and infills; with automatic surface creation it builds a TIN surface from them.",
                "select_group" => "New gradings and infills join the grading group picked.",
                "surface" => "Gradings whose criteria grade to a surface run to the surface picked.",
                "flatten" => "Constant Elevation gives every row the first row's elevation; Constant Grade puts them on one grade from the first to the last.",
                "insert_point" => "The elevation point is inserted at the station typed, with the elevation typed.",
                "from_surface" => "The rows take the surface's elevations, raised by the height when it is relative; grade breaks are added where the line crosses the surface's triangles.",
                "layer" => "New gradings and infills are drawn on this layer; it is made when missing.",
                "set" => "The criteria list of the pallet shows the criteria of the set picked.",
                "infill_style" => "Infills in this drawing take the style picked.",
                "criteria" => "A locked value is used as it is; the others are asked while grading.",
                "grading_props" => "The grading's group and its cut and fill styles; the criteria it is made with is shown only.",
                "group_props" => "The group's automatic surface, its tessellation and its volume base surface.",
                _ => "The group is raised or lowered until its fill less its cut is the volume required.",
            })
            .as_ref(),
        );
    }

    /// OK of the window on top.
    fn grading_ok(&mut self) {
        let Some(top) = self.dialogs.grading_dialogs.windows.last().cloned() else { return };
        match top {
            GradingWindow::CreateGroup(_) => self.create_grading_group_ok(),
            GradingWindow::SelectGroup(w) => {
                let Some(group) = w.sites.get(w.site).and_then(|s| s.1.get(w.group)).map(|g| g.1) else { return };
                match self.dialogs.grading_dialogs.then {
                    Some(Then::ChangeGroup) if self.dialogs.grading_dialogs.windows.len() == 1 => {
                        self.dialogs.grading_dialogs.then = None;
                        self.grading_pop();
                        self.grading_change_group(group);
                    }
                    Some(Then::GroupProps) if self.dialogs.grading_dialogs.windows.len() == 1 => {
                        self.dialogs.grading_dialogs.then = None;
                        self.grading_pop();
                        self.open_group_props(group);
                    }
                    _ => {
                        // The target surface follows the group's volume base
                        // surface (measured: none when it has none).
                        let base = grading::group_surfaces(&self.tabs[self.active_tab].scene.session.document, Handle::new(group)).1;
                        let d = self.grading_doc();
                        d.group = Some(group);
                        d.surface = base.map(|b| b.value());
                        self.grading_pop();
                    }
                }
            }
            GradingWindow::SelectSurface(w) => {
                let Some(surface) = w.surfaces.get(w.surface).map(|s| s.1) else { return };
                self.grading_doc().surface = Some(surface);
                self.grading_pop();
            }
            GradingWindow::Layer(w) => {
                let layer = w.layer.trim().to_string();
                if !layer.is_empty() {
                    self.grading_doc().layer = layer;
                }
                self.grading_pop();
            }
            GradingWindow::InfillStyle(w) => {
                self.grading_doc().infill_style = w.styles.get(w.style).cloned();
                self.grading_pop();
            }
            GradingWindow::CriteriaSet(w) => {
                let d = self.grading_doc();
                if d.set != w.set {
                    d.set = w.set.min(d.sets.len().saturating_sub(1));
                    d.criteria = 0;
                    d.edits.clear();
                    self.grading_keep_criteria();
                }
                self.grading_pop();
            }
            // Measured: the pallet's criteria stays as it was.
            GradingWindow::EndCriteria(w) => {
                let d = self.grading_doc();
                if let Some(c) = d.sets.get(w.set).and_then(|s| s.1.get(w.criteria)).cloned() {
                    if let Some(f) = self.dialogs.grading_dialogs.points_from.as_mut() {
                        f.end = Some(c);
                    }
                }
                self.grading_pop();
            }
            GradingWindow::Criteria(w) => {
                if !w.edits.is_empty() {
                    if let Some(GradingWindow::Criteria(top)) = self.dialogs.grading_dialogs.windows.last_mut() {
                        top.error = Some(crate::t!("Invalid input").into_owned());
                    }
                    return;
                }
                let mut c = w.criteria.clone();
                c.name = c.name.trim().to_string();
                let d = self.grading_doc();
                let taken = d.sets.get(d.set).is_some_and(|s| s.1.iter().enumerate().any(|(k, x)| x.name == c.name && (w.new || k != d.criteria)));
                if c.name.is_empty() || taken {
                    if let Some(GradingWindow::Criteria(top)) = self.dialogs.grading_dialogs.windows.last_mut() {
                        top.error = Some(crate::t!("The criteria needs a name no other criteria of the set has.").into_owned());
                    }
                    return;
                }
                let set = d.set;
                match w.new {
                    true => {
                        if let Some(s) = d.sets.get_mut(set) {
                            s.1.push(c.clone());
                            d.criteria = s.1.len() - 1;
                        }
                    }
                    false => {
                        if let Some(x) = d.current_mut() {
                            *x = c.clone();
                        }
                    }
                }
                d.edits.clear();
                if c.record.is_some() {
                    self.write_criteria(&c, true);
                }
                self.grading_pop();
            }
            GradingWindow::AutoBalance(_) => self.grading_balance(),
            GradingWindow::GradingProps(w) => self.grading_props_ok(&w),
            GradingWindow::Style(_) => self.grading_style_ok(true),
            GradingWindow::StyleDetail(w) => {
                // OK picks the style shown in the list it came from.
                let name = w.names.get(w.current).cloned();
                let fill = self.dialogs.grading_dialogs.detail_fill;
                self.dialogs.grading_dialogs.windows.pop();
                if let (Some(GradingWindow::GradingProps(p)), Some(name)) = (self.dialogs.grading_dialogs.windows.last_mut(), name) {
                    if let Some(k) = p.styles.iter().position(|s| *s == name) {
                        if fill { p.fill_style = k } else { p.cut_style = k }
                    }
                }
                self.reset_modal_geometry();
                self.refit_tool_window(ModalKind::Grading);
                self.active_modal = Some(ModalKind::Grading);
            }
            GradingWindow::GroupProps(w) => {
                if self.group_props_apply(&w) {
                    self.grading_pop();
                }
            }
            GradingWindow::Flatten(grade) => {
                self.dialogs.grading_dialogs.elevations.flatten_grade = grade;
                self.grading_pop();
                self.elevation_flatten(grade);
            }
            GradingWindow::InsertPoint(w) => self.elevation_insert_ok(&w),
            GradingWindow::FromSurface(w) => self.elevation_from_surface_ok(&w),
            // Enter answers Yes.
            GradingWindow::DeleteSurface(_) => {
                let _ = self.on_grading_dialog(G::DeleteSurface(true));
            }
        }
    }

    /// The windows' automation fields (`key=value`); `None`: no such field.
    pub(in crate::app) fn grading_automation(&mut self, key: &str, value: &str) -> Option<Message> {
        let top = self.dialogs.grading_dialogs.windows.last()?;
        let on = matches!(value, "on" | "1" | "true" | "");
        let m = |g: G| Some(Message::GradingDialog(g));
        let step = |s: M| Some(Message::SurfaceDialog(s));
        match (top, key) {
            (_, "ok") => match top {
                GradingWindow::CreateGroup(w) if w.name_step.is_some() => step(M::NameOk),
                GradingWindow::Layer(w) if w.step.as_ref().is_some_and(|s| s.list.is_some()) => step(M::LayerListOk),
                GradingWindow::Layer(w) if w.step.is_some() => step(M::LayerOk),
                _ => m(G::Ok),
            },
            (_, "cancel") => Some(Message::CloseModal),
            (GradingWindow::CreateGroup(w), "name") if w.name_step.is_some() => step(M::NameText(value.into())),
            (GradingWindow::CreateGroup(_), "name") => m(G::Name(value.into())),
            (GradingWindow::CreateGroup(_), "name_open") => m(G::OpenName),
            (GradingWindow::CreateGroup(_), "number_style") => step(M::NumberStyle(value.parse().ok()?)),
            (GradingWindow::CreateGroup(_), "start") => step(M::NameStart(value.into())),
            (GradingWindow::CreateGroup(_), "increment") => step(M::NameIncrement(value.into())),
            (GradingWindow::CreateGroup(_), "description") => m(G::DescriptionText(value.into())),
            (GradingWindow::GroupProps(_), "name") => m(G::Name(value.into())),
            (GradingWindow::GroupProps(_), "description") => m(G::DescriptionText(value.into())),
            (GradingWindow::CreateGroup(_), "auto_surface") => m(G::AutoSurface(on)),
            (GradingWindow::CreateGroup(_), "use_group_name") => m(G::UseGroupName(on)),
            (GradingWindow::CreateGroup(_), "style") => m(G::Style(value.into())),
            (GradingWindow::CreateGroup(_), "spacing") => m(G::Spacing(value.into())),
            (GradingWindow::CreateGroup(_), "angle") => m(G::Angle(value.into())),
            (GradingWindow::CreateGroup(_), "base_surface") => m(G::BaseOn(on)),
            (GradingWindow::CreateGroup(_), "base") => m(G::Base(value.into())),
            (GradingWindow::CreateGroup(_), "tab") => m(G::Tab(value.parse().ok()?)),
            (GradingWindow::CreateGroup(_), "style_menu") => m(G::StyleMenu(on.then_some(false))),
            (GradingWindow::CreateGroup(_), "style_copy") => m(G::StyleAct(false, StyleAct::Copy)),
            (GradingWindow::CreateGroup(_), "style_pick") => m(G::StyleAct(false, StyleAct::Pick)),
            (GradingWindow::GradingProps(_) | GradingWindow::GroupProps(_), "fold") => m(G::Fold(match value {
                "description" if matches!(top, GradingWindow::GradingProps(_)) => crate::ui::window::grading_dialogs::Fold::PropsDescription,
                "styles" => crate::ui::window::grading_dialogs::Fold::PropsStyles,
                "general" => crate::ui::window::grading_dialogs::Fold::PropsGeneral,
                "description" => crate::ui::window::grading_dialogs::Fold::GroupDescription,
                "surface" => crate::ui::window::grading_dialogs::Fold::GroupSurface,
                "base" => crate::ui::window::grading_dialogs::Fold::GroupBase,
                "uses" => crate::ui::window::grading_dialogs::Fold::GroupUses,
                _ => return None,
            })),
            (GradingWindow::GradingProps(_), "style_menu") => m(G::StyleMenu(match value {
                "cut" => Some(false),
                "fill" => Some(true),
                _ => None,
            })),
            (GradingWindow::SelectGroup(_), "site") => m(G::Site(value.into())),
            (GradingWindow::SelectGroup(_), "group") => m(G::Group(value.into())),
            (GradingWindow::SelectGroup(_), "create_group") => m(G::CreateGroup),
            (GradingWindow::SelectSurface(_), "surface") => m(G::Surface(value.into())),
            (GradingWindow::Layer(_), "layer") => m(G::Layer(value.into())),
            (GradingWindow::Layer(_), "layer_open") => m(G::OpenLayer),
            (GradingWindow::CriteriaSet(_), "set") => m(G::Set(value.into())),
            (GradingWindow::InfillStyle(_), "style") => m(G::InfillStyle(value.into())),
            (GradingWindow::InfillStyle(_), "style_menu") => m(G::StyleMenu(on.then_some(false))),
            (GradingWindow::InfillStyle(_), "style_new" | "style_copy" | "style_edit" | "style_pick") => m(G::StyleAct(
                false,
                match key {
                    "style_new" => StyleAct::New,
                    "style_copy" => StyleAct::Copy,
                    "style_pick" => StyleAct::Pick,
                    _ => StyleAct::Edit,
                },
            )),
            (GradingWindow::EndCriteria(_), "set") => m(G::Set(value.into())),
            (GradingWindow::EndCriteria(_), "criteria") => m(G::EndCriteria(value.into())),
            (GradingWindow::Criteria(_), "name") => m(G::CriteriaName(value.into())),
            (GradingWindow::Criteria(_), "description") => m(G::CriteriaDescription(value.into())),
            // `<param>=<text>` / `lock_<param>=1|0`: a criteria's row
            // (value, format, cut_format, fill_format, search, overlap).
            (GradingWindow::Criteria(_), k) => {
                let param = |p: &str| match p {
                    "value" => Some(ParamKey::Value),
                    "format" => Some(ParamKey::Format(crate::ui::window::grading_dialogs::Which::One)),
                    "cut_format" => Some(ParamKey::Format(crate::ui::window::grading_dialogs::Which::Cut)),
                    "fill_format" => Some(ParamKey::Format(crate::ui::window::grading_dialogs::Which::Fill)),
                    "search" => Some(ParamKey::Search),
                    "overlap" => Some(ParamKey::Overlap),
                    _ => None,
                };
                match k.strip_prefix("lock_") {
                    Some(p) => m(G::CriteriaLock(param(p)?, value == "1")),
                    None => m(G::CriteriaParam(param(k)?, value.into())),
                }
            }
            (GradingWindow::AutoBalance(_), "required") => m(G::Required(value.into())),
            (GradingWindow::GradingProps(_), "group") => m(G::Group(value.into())),
            (GradingWindow::GradingProps(_), "cut_style") => m(G::CutStyle(value.into())),
            (GradingWindow::GradingProps(_), "fill_style") => m(G::FillStyle(value.into())),
            // As the list's menu picks it: its face then shows Pick from Drawing.
            (GradingWindow::GradingProps(_), "pick_style") => m(G::StyleAct(value == "fill", StyleAct::Pick)),
            (GradingWindow::GradingProps(_), "style_new" | "style_copy" | "style_edit") => m(G::StyleAct(
                value == "fill",
                match key {
                    "style_new" => StyleAct::New,
                    "style_copy" => StyleAct::Copy,
                    _ => StyleAct::Edit,
                },
            )),
            (GradingWindow::GradingProps(_), "style_detail") => m(G::StyleDetail(value == "fill")),
            (GradingWindow::Style(_), "tab") => m(G::GradingStyle(StyleMsg::Tab(value.parse().ok()?))),
            (GradingWindow::Style(_), "name") => m(G::GradingStyle(StyleMsg::Name(value.into()))),
            (GradingWindow::Style(_), "size_type") => m(G::GradingStyle(StyleMsg::SizeType(MARKER_SIZES.get(value.parse::<usize>().ok()?)?.to_string()))),
            (GradingWindow::Style(_), "size") => m(G::GradingStyle(StyleMsg::Size(value.into()))),
            (GradingWindow::Style(_), "slope_pattern") => m(G::GradingStyle(StyleMsg::SlopePattern(on))),
            (GradingWindow::Style(_), "pattern") => m(G::GradingStyle(StyleMsg::Pattern(value.into()))),
            (GradingWindow::Style(_), "slope_range") => m(G::GradingStyle(StyleMsg::SlopeRange(on))),
            (GradingWindow::Style(_), "min") => m(G::GradingStyle(StyleMsg::Min(value.into()))),
            (GradingWindow::Style(_), "max") => m(G::GradingStyle(StyleMsg::Max(value.into()))),
            (GradingWindow::Style(_), "view") => m(G::GradingStyle(StyleMsg::View(["Plan", "Model"].get(value.parse::<usize>().ok()?)?.to_string()))),
            (GradingWindow::Style(_), "visible") => {
                let (k, b) = value.split_once(',')?;
                m(G::GradingStyle(StyleMsg::Visible(k.parse().ok()?, matches!(b, "on" | "1" | "true"))))
            }
            (GradingWindow::Style(_), "color") => {
                let (k, c) = value.split_once(',')?;
                m(G::GradingStyle(StyleMsg::Field(k.parse().ok()?, StyleField::Color, c.into())))
            }
            (GradingWindow::Style(_), "apply") => m(G::GradingStyle(StyleMsg::Apply)),
            (GradingWindow::StyleDetail(_), "style") => m(G::GradingStyle(StyleMsg::Detail(value.into()))),
            (GradingWindow::StyleDetail(_), "tab") => m(G::GradingStyle(StyleMsg::DetailTab(value.parse().ok()?))),
            (GradingWindow::GroupProps(_), "auto_surface") => m(G::AutoSurface(on)),
            (GradingWindow::GroupProps(_), "spacing") => m(G::Spacing(value.into())),
            (GradingWindow::GroupProps(_), "angle") => m(G::Angle(value.into())),
            (GradingWindow::GroupProps(_), "base_surface") => m(G::BaseOn(on)),
            (GradingWindow::GroupProps(_), "base") => m(G::Base(value.into())),
            (GradingWindow::GroupProps(_), "apply") => m(G::Apply),
            (GradingWindow::Flatten(_), "grade") => m(G::FlattenGrade(on)),
            (GradingWindow::DeleteSurface(_), "yes") => m(G::DeleteSurface(true)),
            (GradingWindow::DeleteSurface(_), "no") => m(G::DeleteSurface(false)),
            (GradingWindow::InsertPoint(_), "station") => m(G::InsertStation(value.into())),
            (GradingWindow::InsertPoint(_), "elevation") => m(G::InsertElevation(value.into())),
            (GradingWindow::FromSurface(_), "surface") => m(G::Surface(value.into())),
            (GradingWindow::FromSurface(_), "breaks") => m(G::SurfaceBreaks(on)),
            (GradingWindow::FromSurface(_), "relative") => m(G::SurfaceRelative(on)),
            (GradingWindow::FromSurface(_), "height") => m(G::SurfaceHeight(value.into())),
            _ => None,
        }
    }
}
