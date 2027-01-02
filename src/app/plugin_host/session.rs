// Undo groups, dirty state, system variables and the output stream.

use super::*;
use crate::modules::draw::draw::hatch;

impl<'a> HostSession<'a> {
    pub fn push_undo(&mut self, label: &str) {
        if self.undo_group_open() {
            return;
        }
        self.app.push_undo_snapshot(self.tab, label);
        if let Some(pending) = self.app.tabs[self.tab].history.pending.as_mut() {
            pending.plugin_owned = true;
        }
    }

    pub(super) fn undo_group_open(&self) -> bool {
        self.app.tabs[self.tab]
            .history
            .pending
            .as_ref()
            .is_some_and(|pending| pending.held)
    }

    /// Whether the open step is one the host lends to a plugin.
    pub(super) fn step_lent(&self) -> bool {
        let pending = self.app.tabs[self.tab].history.pending.as_ref();
        pending.is_some_and(|pending| pending.lent.is_some())
    }

    /// Lends the open step of the host to plugin `plugin_id`: what the plugin
    /// writes joins it, and so does an undo group that the plugin begins and
    /// ends. False when no step is open, or when it is lent already: then the
    /// one who lent it first takes it back.
    pub(super) fn lend_step(&mut self, plugin_id: &str) -> bool {
        let pending = self.app.tabs[self.tab].history.pending.as_mut();
        let Some(pending) = pending.filter(|pending| pending.lent.is_none()) else {
            return false;
        };
        pending.lent = Some((pending.held, pending.plugin_owned));
        let outer = pending.held;
        (pending.held, pending.plugin_owned) = (true, true);
        // The group of an outer plugin or script stays bound to it.
        if !outer {
            crate::plugin::writes::op_group_opened(Some(plugin_id), self);
        }
        true
    }

    /// Takes back the step of [`Self::lend_step`]. It lands, unless something
    /// around it held it open before.
    pub(super) fn take_back_step(&mut self) {
        let pending = self.app.tabs[self.tab].history.pending.as_mut();
        let Some(was) = pending.and_then(|pending| pending.lent.take()) else {
            return;
        };
        if !was.0 {
            crate::plugin::writes::op_group_closed(self);
        }
        if let Some(pending) = self.app.tabs[self.tab].history.pending.as_mut() {
            (pending.held, pending.plugin_owned) = was;
        }
        if !was.0 {
            self.app.finish_pending_history(self.tab);
        }
    }

    pub(super) fn check_undo_group_owner(&self, plugin_id: &str) -> Result<(), String> {
        if self.step_lent() {
            return Ok(());
        }
        // Check before begin can reset the join target or end can land the step.
        if crate::plugin::writes::op_group_owner_matches(self, |owner| owner != plugin_id) {
            return Err("another plugin owns the open undo group".into());
        }
        Ok(())
    }

    pub fn begin_undo_group(&mut self, label: &str) {
        if self.step_lent() {
            return;
        }
        self.app.tabs[self.tab].plugin_group_join = None;
        self.push_undo(label);
        if let Some(pending) = self.app.tabs[self.tab].history.pending.as_mut() {
            pending.held = true;
        }
    }

    pub fn query_entities(
        &mut self,
        query: &str,
    ) -> Result<ocs_plugin_api::host::EntityPage, String> {
        let mut request: serde_json::Value =
            serde_json::from_str(query).map_err(|e| format!("query: {e}"))?;
        if !request.is_object() {
            return Err("query: expected a JSON object".to_owned());
        }
        request["detail"] = serde_json::json!("summary");
        request["fields"] = serde_json::json!([]);
        let answer = self.app.entity_query(self.tab, &request);
        if answer["ok"] != true {
            return Err(answer["error"]
                .as_str()
                .unwrap_or("query failed")
                .to_owned());
        }
        let entities = answer["entities"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entity| u64::from_str_radix(entity["handle"].as_str()?, 16).ok())
            .filter_map(|handle| self.document().get_entity(Handle::new(handle)).cloned())
            .collect();
        Ok(ocs_plugin_api::host::EntityPage {
            entities,
            count: answer["count"].as_u64().unwrap_or(0),
            next_offset: answer["next_offset"].as_u64(),
        })
    }

    /// [`Self::begin_undo_group`] for a follow-up to the change the
    /// `DocumentChangedDelta` of `version` on `tab_id` told of (#5445). A
    /// group that is open and joined already stays so: only the last few
    /// versions are remembered, and the group itself adds to them.
    pub fn begin_undo_group_joining(&mut self, label: &str, tab_id: u64, version: u64) {
        let tab = &self.app.tabs[self.tab];
        if tab.id == tab_id && tab.plugin_group_join.is_some() && self.undo_group_open() {
            return;
        }
        let mark = (tab.id == tab_id)
            .then(|| tab.plugin_undo_marks.iter().rev().find(|mark| mark.0 == version))
            .flatten()
            .map(|&(_, changes, pending)| (changes, pending));
        self.begin_undo_group(label);
        if !self.step_lent() {
            self.app.tabs[self.tab].plugin_group_join = mark;
        }
    }

    pub fn end_undo_group(&mut self) {
        if self.step_lent() {
            return;
        }
        let join = self.app.tabs[self.tab].plugin_group_join.take();
        if self.undo_group_open() {
            if let Some(pending) = self.app.tabs[self.tab].history.pending.as_mut() {
                pending.held = false;
            }
            let history = &self.app.tabs[self.tab].history;
            let before = (history.undo_changes, history.undo_stack.len());
            self.app.finish_pending_history(self.tab);
            let history = &mut self.app.tabs[self.tab].history;
            // The group landed one entry, and since the notification the
            // stack took only that entry and, if one was pending then, the
            // step that the change itself was.
            if let Some((changes, pending)) = join {
                if history.undo_stack.len() == before.1 + 1
                    && history.undo_changes - changes <= 1 + u64::from(pending)
                {
                    history.join_entry_below();
                }
            }
        }
    }

    /// The tab's undo stack depth. The write ops read it around a request's
    /// group: the history drops a group that closed without a change, so a
    /// request whose items all applied but changed nothing answers
    /// `undo_step: None` instead of naming a step that does not exist.
    pub(crate) fn undo_stack_len(&self) -> usize {
        self.app.tabs[self.tab].history.undo_stack.len()
    }

    /// Whether the open pending history on this tab holds changes against
    /// the snapshot it took when it opened — the structure half of the
    /// step-landing comparison, readable without consuming the scope's
    /// entity before-images. A write request that joined the open group
    /// asks this beside its entity probe: its answer names the group's step
    /// when the group will land one.
    pub(crate) fn op_pending_holds_changes(&mut self) -> bool {
        self.app.pending_holds_changes(self.tab)
    }

    pub fn set_dirty(&mut self) {
        self.app.tabs[self.tab].dirty = true;
    }

    pub fn system_variable(&self, name: &str) -> Option<HostSettingValue> {
        match name.to_ascii_uppercase().as_str() {
            "CLAYER" => Some(HostSettingValue::Text(
                self.document().header.current_layer_name.clone(),
            )),
            "SNAPANG" => Some(HostSettingValue::Number(self.app.prefs.snap_angle_deg as f64)),
            "OSMODE" | "ORTHOMODE" => {
                self.app.live_drafting_aid(name).map(|value| HostSettingValue::Number(value.into()))
            }
            "GEOMAPMODE" => Some(HostSettingValue::Number(f64::from(
                self.app.tabs[self.tab].scene.geo_map_mode().number(),
            ))),
            // What the next HATCH starts with (#5263); HPANG in degrees.
            "HPNAME" => Some(HostSettingValue::Text(hatch::hpname())),
            "HPSCALE" => Some(HostSettingValue::Number(hatch::hpscale())),
            "HPANG" => Some(HostSettingValue::Number(hatch::hpang())),
            "CTAB" => Some(HostSettingValue::Text(
                self.app.tabs[self.tab].scene.session.current_layout.clone(),
            )),
            "CTEXTSTYLE" => Some(HostSettingValue::Text(
                self.document().header.current_text_style_name.clone(),
            )),
            // The program a routine runs in, for routines that branch on it
            // (#5223).
            "PRODUCT" => Some(HostSettingValue::Text("OpenCAD Studio".to_string())),
            "_VERNUM" => Some(HostSettingValue::Text(env!("CARGO_PKG_VERSION").to_string())),
            "_PKSER" => Some(HostSettingValue::Text(String::new())),
            // The drawing's file. A drawing never saved is in the Documents
            // folder, where a first save offers to put it (#5223).
            "DWGNAME" | "DWGPREFIX" | "DWGTITLED" => {
                let path = self
                    .document()
                    .source_path
                    .as_deref()
                    .filter(|path| !path.is_empty())
                    .map(std::path::Path::new);
                Some(match name.to_ascii_uppercase().as_str() {
                    "DWGTITLED" => HostSettingValue::Number(f64::from(u8::from(path.is_some()))),
                    "DWGNAME" => HostSettingValue::Text(
                        path.and_then(|path| path.file_name())
                            .map(|file| file.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "Drawing1.dwg".to_string()),
                    ),
                    _ => {
                        let folder = match path {
                            Some(path) => path.parent().map(std::path::Path::to_path_buf),
                            None => crate::sys::documents_dir(),
                        };
                        let mut prefix = folder
                            .map(|folder| folder.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        if !prefix.is_empty() && !prefix.ends_with(['/', '\\']) {
                            prefix.push(std::path::MAIN_SEPARATOR);
                        }
                        HostSettingValue::Text(prefix)
                    }
                })
            }
            "CELTYPE" => Some(HostSettingValue::Text(
                self.document().header.current_linetype_name.clone(),
            )),
            "CANNOSCALE" => Some(HostSettingValue::Text(
                self.document().header.current_annotation_scale.clone(),
            )),
            "CANNOSCALEVALUE" => Some(HostSettingValue::Number(
                self.document().header.annotation_scale_value,
            )),
            "TILEMODE" => Some(HostSettingValue::Number(f64::from(u8::from(
                self.app.tabs[self.tab].scene.session.current_layout == "Model",
            )))),
            // 1 is the paper of a layout; a viewport answers with its own
            // number (the VIEWPORT's id), the Model tab with the tiled one
            // that is current (2, 3, … in pane order) – as the CVPORT command.
            "CVPORT" => Some(HostSettingValue::Number(f64::from(
                self.app.tabs[self.tab].scene.current_viewport_number(),
            ))),
            // The visual style of the current viewport, as VSCURRENT takes it.
            "VSCURRENT" => {
                let tab = &self.app.tabs[self.tab];
                let mode = tab.scene.session.active_viewport_render_mode().unwrap_or(tab.render_mode);
                Some(HostSettingValue::Text(
                    crate::modules::view::visual_style::keyword_for(mode).to_string(),
                ))
            }
            // The current view: its height in drawing units, its centre, the
            // direction it is seen from, whether it is in perspective, and
            // the size of the drawing area in pixels (once it has been drawn).
            "VIEWSIZE" => {
                let camera = self.app.tabs[self.tab].scene.view_state.camera.borrow();
                Some(HostSettingValue::Number(2.0 * f64::from(camera.ortho_size())))
            }
            "VIEWCTR" => {
                let t = self.app.tabs[self.tab].scene.view_state.camera.borrow().target;
                Some(HostSettingValue::Text(format!("{},{},{}", t.x, t.y, t.z)))
            }
            // From the target to the eye. In perspective the sight line of a
            // point runs from the point to the eye: VIEWCTR plus this.
            "VIEWDIR" => {
                let camera = self.app.tabs[self.tab].scene.view_state.camera.borrow();
                let d = camera.eye() - camera.target;
                Some(HostSettingValue::Text(format!("{},{},{}", d.x, d.y, d.z)))
            }
            "PERSPECTIVE" => {
                let camera = self.app.tabs[self.tab].scene.view_state.camera.borrow();
                let perspective = camera.projection == crate::scene::Projection::Perspective;
                Some(HostSettingValue::Number(f64::from(u8::from(perspective))))
            }
            "SCREENSIZE" => {
                let (w, h) = self.app.tabs[self.tab].scene.selection.borrow().view.vp_size;
                (w > 0.0 && h > 0.0).then(|| HostSettingValue::Text(format!("{w},{h}")))
            }
            "CMDACTIVE" => Some(HostSettingValue::Number(f64::from(u8::from(
                self.app.tabs[self.tab].active_cmd.is_some(),
            )))),
            "LASTPOINT" => {
                let tab = &self.app.tabs[self.tab];
                let drawing = (tab.id, tab.document_generation);
                let wcs = self
                    .app
                    .point_input
                    .last_point
                    .filter(|_| self.app.point_input.last_point_drawing == drawing)
                    .or_else(|| self.app.last_entered_point(self.tab))
                    .unwrap_or(glam::DVec3::ZERO);
                let p = tab.ucs_xform().to_ucs(wcs);
                Some(HostSettingValue::Text(format!("{},{},{}", p.x, p.y, p.z)))
            }
            "UCSORG" => {
                let (o, _, _, _) = self.app.tabs[self.tab].ucs_xform().axes();
                Some(HostSettingValue::Text(format!("{},{},{}", o.x, o.y, o.z)))
            }
            "UCSXDIR" => {
                let (_, ux, _, _) = self.app.tabs[self.tab].ucs_xform().axes();
                Some(HostSettingValue::Text(format!("{},{},{}", ux.x, ux.y, ux.z)))
            }
            "UCSYDIR" => {
                let (_, _, uy, _) = self.app.tabs[self.tab].ucs_xform().axes();
                Some(HostSettingValue::Text(format!("{},{},{}", uy.x, uy.y, uy.z)))
            }
            "WORLDUCS" => {
                let (o, ux, uy, _) = self.app.tabs[self.tab].ucs_xform().axes();
                let is_world = o.length_squared() < 1e-18
                    && (ux - glam::DVec3::X).length_squared() < 1e-18
                    && (uy - glam::DVec3::Y).length_squared() < 1e-18;
                Some(HostSettingValue::Number(f64::from(u8::from(is_world))))
            }
            // Every numeric and point variable `getvar` reads; a point comes
            // as "x,y,z".
            other => {
                let tab = &self.app.tabs[self.tab];
                match crate::app::quick_calc::sysvar(tab, &other.to_ascii_lowercase())? {
                    crate::calc::SysVar::Number(value) => {
                        Some(HostSettingValue::Number(value))
                    }
                    crate::calc::SysVar::Point(p) => {
                        Some(HostSettingValue::Text(format!("{},{},{}", p.x, p.y, p.z)))
                    }
                    crate::calc::SysVar::Text => None,
                }
            }
        }
    }

    /// [`Self::system_variable`], and what SETVAR answers for the rest.
    pub fn read_system_variable(&mut self, name: &str) -> Option<HostSettingValue> {
        use crate::app::setting_value::SettingValue;
        self.system_variable(name).or_else(|| {
            Some(match self.app.setting_value(self.tab, &name.to_ascii_uppercase())? {
                SettingValue::Number(value) => HostSettingValue::Number(value),
                SettingValue::Text(value) => HostSettingValue::Text(value),
            })
        })
    }

    pub fn set_system_variable(
        &mut self,
        name: &str,
        value: HostSettingValue,
    ) -> Result<HostSettingValue, String> {
        match (name.to_ascii_uppercase().as_str(), value) {
            ("CLAYER", HostSettingValue::Text(layer)) => {
                self.app.set_current_layer_name(self.tab, &layer)?;
                Ok(HostSettingValue::Text(layer))
            }
            ("SNAPANG", HostSettingValue::Number(angle)) if (angle as f32).is_finite() => {
                self.app.prefs.snap_angle_deg = (angle as f32).rem_euclid(360.0);
                Ok(HostSettingValue::Number(self.app.prefs.snap_angle_deg as f64))
            }
            ("SNAPANG", HostSettingValue::Number(_)) => {
                Err("SNAPANG: finite number required".to_owned())
            }
            ("OSMODE", HostSettingValue::Number(mode))
                if mode.fract() == 0.0 && (0.0..=32767.0).contains(&mode) =>
            {
                self.app.adopt_osmode(mode as i32);
                self.system_variable("OSMODE").ok_or_else(|| "OSMODE: not set".to_owned())
            }
            ("OSMODE", HostSettingValue::Number(_)) => {
                Err("OSMODE: integer from 0 to 32767 required".to_owned())
            }
            ("OSNAPZ", HostSettingValue::Number(mode)) if [0.0, 1.0, 2.0].contains(&mode) => {
                self.app.set_osnapz(mode as i16);
                Ok(HostSettingValue::Number(mode))
            }
            ("OSNAPZ", HostSettingValue::Number(_)) => Err("OSNAPZ: 0, 1 or 2 required".to_owned()),
            ("HPNAME", HostSettingValue::Text(pattern)) => {
                let pattern = hatch::hpname_value(&pattern)
                    .ok_or_else(|| format!("HPNAME: no hatch pattern named {pattern:?}"))?;
                hatch::set_hpname(&pattern);
                Ok(HostSettingValue::Text(pattern))
            }
            ("GEOMARKERVISIBILITY", HostSettingValue::Number(shown))
                if shown == 0.0 || shown == 1.0 =>
            {
                self.show_geographic_marker(shown == 1.0);
                Ok(HostSettingValue::Number(shown))
            }
            ("GEOMARKERVISIBILITY", _) => Err("GEOMARKERVISIBILITY: 0 or 1 required".to_owned()),
            ("HPSCALE", HostSettingValue::Number(scale)) => hatch::set_hpscale(scale)
                .then(|| HostSettingValue::Number(hatch::hpscale()))
                .ok_or_else(|| "HPSCALE: positive number required".to_owned()),
            ("HPANG", HostSettingValue::Number(angle)) => hatch::set_hpang(angle)
                .then(|| HostSettingValue::Number(hatch::hpang()))
                .ok_or_else(|| "HPANG: finite number required".to_owned()),
            ("LASTPOINT", HostSettingValue::Text(text)) => {
                let parts: Vec<f64> = text
                    .split(',')
                    .map(|s| s.trim().parse::<f64>())
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "LASTPOINT: expected \"x,y[,z]\"".to_owned())?;
                let ucs = match parts.as_slice() {
                    [x, y] if x.is_finite() && y.is_finite() => glam::DVec3::new(*x, *y, 0.0),
                    [x, y, z] if x.is_finite() && y.is_finite() && z.is_finite() => {
                        glam::DVec3::new(*x, *y, *z)
                    }
                    _ => return Err("LASTPOINT: expected finite \"x,y[,z]\"".to_owned()),
                };
                let tab = &self.app.tabs[self.tab];
                let drawing = (tab.id, tab.document_generation);
                let wcs = tab.ucs_xform().to_wcs(ucs);
                self.app.point_input.last_entered_point = Some((drawing, wcs));
                if self.app.point_input.last_point_drawing == drawing {
                    self.app.point_input.last_point = Some(wcs);
                }
                Ok(HostSettingValue::Text(format!("{},{},{}", ucs.x, ucs.y, ucs.z)))
            }
            (
                "CLAYER" | "SNAPANG" | "OSMODE" | "OSNAPZ" | "HPNAME" | "HPSCALE" | "HPANG"
                | "LASTPOINT",
                _,
            ) => Err(format!("{}: wrong value type", name.to_ascii_uppercase())),
            (_, value) => self.set_variable_in_place(name, value),
        }
    }

    /// Every other variable SETVAR, COLOR (`CECOLOR`) and LINETYPE (`CELTYPE`)
    /// set, without the command line: the command that runs, its prompt and
    /// the text typed so far stay (#6470). No undo step of its own, as for
    /// `CLAYER`; a plugin's open step holds it.
    fn set_variable_in_place(
        &mut self,
        name: &str,
        value: HostSettingValue,
    ) -> Result<HostSettingValue, String> {
        let name = name.trim().to_ascii_uppercase();
        let text = match &value {
            HostSettingValue::Number(number) => number.to_string(),
            HostSettingValue::Text(text) => text.trim().to_owned(),
        };
        if name.is_empty() || name.contains(char::is_whitespace) || text.contains(['\n', '\r']) {
            return Err(format!("unsupported system variable {name:?}"));
        }
        let line = match name.as_str() {
            "CECOLOR" => format!("COLOR {text}"),
            "CELTYPE" => format!("LINETYPE SET \"{text}\""),
            _ => format!("SETVAR {name} {text}"),
        };
        self.script_commands_allowed()?;
        self.script_command_allowed(&line)?;
        let (app, tab) = (&mut *self.app, self.tab);
        let command = app.tabs[tab].active_cmd.take();
        let asked = app.pending.pending_setvar.take();
        let joined = std::mem::replace(&mut app.graph_undo_open, true);
        let errors = app.command_line.error_revision;
        app.command_line.begin_quiet_replay();
        let task = app.dispatch_families(&line, tab);
        let known = task.is_some();
        let _ = app.drive_headless_task(task.unwrap_or_else(iced::Task::none));
        app.command_line.end_quiet_replay();
        app.graph_undo_open = joined;
        app.pending.pending_setvar = asked;
        app.tabs[tab].active_cmd = command;
        if !known {
            return Err(format!("unsupported system variable {name:?}"));
        }
        if app.command_line.error_revision != errors {
            return Err(app.command_line.last_error.clone().unwrap_or_default());
        }
        Ok(self.system_variable(&name).unwrap_or(value))
    }

    pub fn push_info(&mut self, msg: &str) {
        self.app.command_line.push_info(msg);
    }

    pub fn push_output(&mut self, msg: &str) {
        self.app.command_line.push_output(msg);
    }

    pub fn push_error(&mut self, msg: &str) {
        self.app.command_line.push_error(msg);
    }
}
