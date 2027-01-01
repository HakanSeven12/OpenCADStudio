//! SETVAR, the system variables typed bare, and the variables of annotation,
//! hatches, dimensions and user registers.

use super::*;

/// Variables kept in the application settings, not in the drawing: a change is
/// saved with them and leaves the drawing unmodified.
const APP_SETTING_VARIABLES: &[&str] = &[
    "ZOOMWHEEL",
    "PLANLOCK",
    "MBUTTONPAN",
    "ZOOMFACTOR",
    "SHORTCUTMENU",
    "SHORTCUTMENUDURATION",
    "QUAD",
    "QUADWIDTH",
    "QUADCOMMANDLAUNCH",
    "CURSORSIZE",
    "LINESMOOTHING",
    "PICKADD",
    "PICKAUTO",
    "PICKBOX",
    "PICKDRAG",
    "SCALEPICKMODE",
    "INSUNITSDEFSOURCE",
    "INSUNITSDEFTARGET",
    "PICKFIRST",
    "APERTURE",
    "HPASSOC",
    "HPGAPTOL",
    "XREFNOTIFY",
    "XNOTIFYTIME",
    "COMMANDLINEOPACITY",
    "NAVVCUBEOPACITY",
    "NAVVCUBEORIENT",
    "MENUBAR",
    "STATUSBAR",
    "TOOLBUTTONSIZE",
    "LOCKUI",
    "WSAUTOSAVE",
    "CURSORTYPE",
    "SNAPANG",
    "CLIPROMPTLINES",
    "COMMANDLINEFADETIME",
    "COLORTHEME",
    "SELECTIONAREA",
    "SELECTIONAREAOPACITY",
    "VPHIGHLIGHT",
    "VPHIGHLIGHTOPACITY",
    "SELECTIONEFFECT",
    "SELECTIONEFFECTCOLOR",
    "VSEDGECOLOR",
    "WINDOWSAREACOLOR",
    "WINDOWAREACOLOR",
    "CROSSINGAREACOLOR",
    "ROLLOVERTIPS",
    "ROLLOVEROPACITY",
    "ROLLOVERSELECTIONSET",
    "ROLLOVERPARAMS",
    "SELECTIONPREVIEW",
    "SELECTIONPREVIEWLIMIT",
    "PREVIEWFILTER",
    "BINDTYPE",
    "GRIPSIZE",
    "GRIPCOLOR",
    "GRIPHOT",
    "GRIPHOVER",
    "GRIPOBJLIMIT",
    "DELOBJ",
    // App-level, not part of the drawing:
    // a profile setting. Without this it
    // marked the drawing modified instead
    // of persisting.
    "TEXTFILL",
    "DYNMODE",
    "DYNPIFORMAT",
    "DYNPICOORDS",
    "DYNPIVIS",
    "DYNPROMPT",
    "DYNDIGRIP",
    "DYNDIVIS",
    "LINETYPE3DPLINE",
    "OSOPTIONS",
    "SELECTIONMODES",
    "LWDEFAULT",
    "REBUILD2DCV",
    "REBUILD2DDEGREE",
    "REBUILD2DOPTION",
];

impl OpenCADStudio {
    /// Read or set the dimension variable `name` for new dimensions. The
    /// value goes in as an override of the current dimension style; the
    /// style's own value clears it.
    fn dim_var_setvar(&mut self, i: usize, name: &str, value: Option<&str>) {
        use crate::entities::dim_override as ov;
        let Some((code, kind)) = ov::named_var(name) else {
            return;
        };
        let scene = &mut self.tabs[i].scene;
        let style_name = scene.session.document.header.current_dimstyle_name.clone();
        let style = scene
            .session.document
            .dim_styles
            .iter()
            .find(|style| style.name.eq_ignore_ascii_case(&style_name))
            .cloned();
        if scene
            .annotation_edits.dim_overrides
            .as_ref()
            .is_some_and(|(owner, _)| !owner.eq_ignore_ascii_case(&style_name))
        {
            scene.annotation_edits.dim_overrides = None;
        }
        let overridden = scene
            .annotation_edits.dim_overrides
            .as_ref()
            .and_then(|(_, values)| values.iter().find(|(c, _)| *c == code))
            .map(|(_, value)| value.clone());
        // Baseline spacing is the drawing's own value (DIM's Offset sets it too).
        let is_dimdli = code == ov::DIMDLI;
        let current = match overridden {
            _ if is_dimdli => ov::real_text(
                code,
                crate::scene::creation_style::drawing_dimdli(&scene.session.document),
            ),
            Some(document::xdata::XDataValue::Real(v)) => ov::real_text(code, v),
            Some(document::xdata::XDataValue::Integer16(v)) => v.to_string(),
            Some(document::xdata::XDataValue::String(v)) => v,
            _ => style
                .as_ref()
                .and_then(|style| ov::style_value_text(style, code))
                .unwrap_or_default(),
        };
        let name = name.to_ascii_uppercase();
        let ask = |app: &mut Self| {
            app.command_line
                .push_output(&crate::tf!("Enter new value for {name} <{current}>:"));
            app.pending.pending_setvar = Some(name.clone());
        };
        let Some(text) = value else {
            return ask(self);
        };
        let Some(new) = ov::parse_var_value(&name, kind, text) else {
            self.command_line.push_error(&crate::t!("Invalid value."));
            return ask(self);
        };
        let scene = &mut self.tabs[i].scene;
        if let (true, document::xdata::XDataValue::Real(spacing)) = (is_dimdli, &new) {
            scene.session.document.header.dim_line_increment = *spacing;
        }
        let (_, values) = scene
            .annotation_edits.dim_overrides
            .get_or_insert_with(|| (style_name, Vec::new()));
        values.retain(|(c, _)| *c != code);
        // A real compares with the number itself: its text is rounded.
        let style_value = style.as_ref().and_then(|style| {
            ov::style_real(style, code)
                .map(document::xdata::XDataValue::Real)
                .or_else(|| {
                    ov::style_value_text(style, code)
                        .and_then(|text| ov::parse_var_value(&name, kind, &text))
                })
        });
        if style_value.as_ref() != Some(&new) {
            values.push((code, new));
        }
    }

    /// The last of the families: a dimension variable, a system variable
    /// typed bare, a user register or SETVAR itself. It comes after every
    /// handler that answers a variable of its own.
    pub(in crate::app::commands) fn dispatch_system_variable(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        match cmd {
            // Dimension variables typed bare or through SETVAR: overrides of
            // the current dimension style for the dimensions drawn next.
            cmd if crate::entities::dim_override::named_var(
                cmd.strip_prefix("SETVAR ")
                    .unwrap_or(cmd)
                    .split_whitespace()
                    .next()
                    .unwrap_or_default(),
            )
            .is_some() =>
            {
                let mut words = cmd.strip_prefix("SETVAR ").unwrap_or(cmd).splitn(2, ' ');
                let name = words.next().unwrap_or_default().to_string();
                let value = words.next().map(str::trim).filter(|v| !v.is_empty());
                self.dim_var_setvar(i, &name, value);
                Some(self.finish_dispatch(cmd))
            }

            // ── SETVAR — read / write system variables ───────────────────
            // SETVAR <name>          → report the value
            // SETVAR <name> <value>  → set it
            // SETVAR ?               → list supported variables
            // Numeric / boolean variables are settable; current-layer/linetype/
            // style names are read-only here (use their own commands to change
            // them, which validate the name).
            // System variables typeable directly (e.g. `MIRRTEXT 1`) as well as
            // through SETVAR. (LTSCALE/PDMODE/PDSIZE have their own commands.)
            cmd if crate::app::sysvars::typed_bare(cmd.split_whitespace().next().unwrap_or("")) =>
            {
                self.dispatch_system_variable(&format!("SETVAR {cmd}"), i)
            }

            cmd if crate::app::sysvars::user_register(cmd).is_some() => {
                self.dispatch_system_variable(&format!("SETVAR {cmd}"), i)
            }

            cmd if cmd.starts_with("SETVAR ") => self.run_setvar(cmd, i),

            _ => None,
        }
    }

    /// SETVAR <name> [<value>], and SETVAR ? for the list.
    fn run_setvar(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let rest = cmd.strip_prefix("SETVAR").unwrap_or("").trim();
        let mut it = rest.splitn(2, char::is_whitespace);
        let name = it.next().unwrap_or("").to_uppercase();
        let value = it
            .next()
            .map(|s| crate::app::sysvars::typed_value(&name, s.trim()));
        if name.is_empty() || name == "?" {
            self.command_line.push_info(&crate::app::sysvars::listing());
        } else {
            // The variables with a handler of their own (app::sysvars).
            if let Some(var) = crate::app::sysvars::command_var(&name) {
                if let Some(task) = (var.run)(self, i, &name, &value, cmd) {
                    return Some(task);
                }
            }
            if matches!(name.as_str(), "ORTHOMODE" | "OSMODE") {
                self.stamp_drafting_aids(i);
            }
            let units_before = self.tabs[i].scene.session.document.header.insertion_units;
            // The plain header variables are one table (entities::header_vars).
            let header_var = crate::entities::header_vars::find(&name);
            let outcome: Result<(String, bool), String> = if let Some(var) = header_var {
                var.read_or_write(&mut self.tabs[i].scene.session.document.header, value.as_deref())
            } else if let Some(var) = crate::app::sysvars::find(&name) {
                // The ones kept in the application's settings (app::sysvars).
                (var.run)(self, i, &name, &value)
            } else {
                Err(crate::tf!("SETVAR: unknown variable \"{name}\".").into_owned())
            };
            match outcome {
                Ok((msg, changed)) => {
                    if changed {
                        if name == "PICKSTYLE" {
                            self.ribbon.group_selection =
                                self.tabs[i].scene.session.document.header.pick_style & 1 != 0;
                        }
                        if name == "INSUNITS" {
                            self.tabs[i].scene.insertion_units_changed(units_before);
                        }
                        if APP_SETTING_VARIABLES.contains(&name.as_str()) {
                            self.persist_settings_if_changed();
                        } else {
                            self.tabs[i].dirty = true;
                        }
                        if matches!(name.as_str(), "FILLMODE" | "CAMERADISPLAY" | "ATTMODE")
                        {
                            self.tabs[i].scene.bump_geometry();
                        }
                        if matches!(name.as_str(), "PSLTSCALE" | "PLIMCHECK") {
                            self.tabs[i].scene.session.persist_current_layout_state();
                        }
                        if !msg.is_empty() {
                            self.command_line.push_output(&msg);
                        }
                    } else {
                        // Queried with no value (`changed == false`):
                        // prompt for a new value on the next line instead
                        // of only echoing the current one. Enter keeps it.
                        let current = msg.split('=').nth(1).map(str::trim).unwrap_or("");
                        self.command_line.push_output(
                            crate::tf!("Enter new value for {name} <{current}>:").as_ref(),
                        );
                        self.pending.pending_setvar = Some(name.clone());
                    }
                }
                Err(e) => {
                    self.command_line.push_rejection(&e);
                    if name == "SPLFRAME" {
                        let current =
                            self.tabs[i].scene.session.document.header.spline_frame as i32;
                        self.command_line.push_output(
                            crate::tf!("Enter new value for {name} <{current}>:").as_ref(),
                        );
                        self.pending.pending_setvar = Some(name.clone());
                    }
                }
            }
            self.after_setvar(i, &name);
        }
        Some(self.finish_dispatch(cmd))
    }

    /// What else follows a variable that was read or written: caches and live
    /// settings that hold a copy of its value.
    fn after_setvar(&mut self, i: usize, name: &str) {
        // TEXTFILL reset the glyph atlas; re-tessellate so text picks
        // up the re-baked filled / hollow tiles.
        if name == "TEXTFILL" {
            self.invalidate_text_everywhere();
        }
        // LTSCALE scales the dash pattern baked into every wire, and
        // PDMODE / PDSIZE decide the point glyph built at tessellation
        // time. Their own commands invalidate for exactly that reason;
        // reaching the same variable through SETVAR has to do it too,
        // or the drawing keeps rendering the old value until some
        // unrelated edit happens to rebuild it.
        if name == "LTSCALE" {
            self.tabs[i].scene.bump_geometry();
        }
        if name == "PDMODE" || name == "PDSIZE" {
            self.tabs[i].scene.invalidate_point_dependencies();
        }
        if matches!(
            name,
            "LUNITS" | "LUPREC" | "AUNITS" | "AUPREC" | "UNITMODE" | "MEASUREMENT"
        ) {
            crate::entities::common::set_unit_context(
                crate::entities::common::UnitContext::from_header(
                    &self.tabs[i].scene.session.document.header,
                ),
            );
            self.tabs[i].scene.unit_format_changed();
        }
        // ORTHOMODE / OSMODE set the header directly; mirror them into
        // the live Ortho / running OSNAP so the constraint + status
        // bar follow and the save-time stamp doesn't revert them.
        if name == "ORTHOMODE" {
            self.drafting_settings.ortho_mode = self.tabs[i].scene.session.document.header.ortho_mode;
            if self.drafting_settings.ortho_mode {
                self.prefs.polar = false;
            }
        }
        if name == "OSMODE" {
            self.adopt_osmode(self.tabs[i].scene.session.document.header.object_snap_mode);
            // The OSNAP set is app-level (no modern-DWG file slot).
            self.persist_settings_if_changed();
        }
    }

    /// Read or write an annotation / hatch variable through SETVAR.
    ///
    /// These values have typed homes outside the scalar table: the current
    /// scale and all-visible flag live on the scene, auto-scale on the app
    /// session, and HPLAYER in the drawing's variable dictionary. Reading is
    /// always allowed; writes validate the same ranges as the dedicated
    /// commands and report the canonical value back.
    pub(crate) fn annotation_setvar(
        &mut self,
        i: usize,
        name: &str,
        value: Option<&str>,
    ) -> Task<Message> {
        match name {
            "CANNOSCALE" => self.annotation_scale_setvar(i, value),
            "ANNOALLVISIBLE" => self.annotation_visibility_setvar(i, value),
            "MSLTSCALE" => self.model_linetype_scale_setvar(i, value),
            "ANNOAUTOSCALE" => self.annotation_auto_scale_setvar(value),
            "HPLAYER" => self.hatch_layer_setvar(i, value),
            _ => {}
        }
        Task::none()
    }

    /// CANNOSCALE: the current annotation scale.
    fn annotation_scale_setvar(&mut self, i: usize, value: Option<&str>) {
        match value {
            None => {
                let current = self.tabs[i].scene.working_annotation_scale().0;
                self.command_line
                    .push_output(crate::tf!("CANNOSCALE = {current}").as_ref());
            }
            Some(value) => {
                let value = value.trim();
                if value.is_empty() {
                    let current = self.tabs[i].scene.working_annotation_scale().0;
                    self.command_line
                        .push_output(crate::tf!("CANNOSCALE = {current}").as_ref());
                    return;
                }
                match self.set_working_annotation_scale(i, value) {
                    Some(_) => {
                        self.tabs[i].dirty = true;
                        let current = self.tabs[i].scene.working_annotation_scale().0;
                        self.command_line
                            .push_output(crate::tf!("CANNOSCALE = {current}").as_ref());
                    }
                    None => {
                        self.command_line.push_rejection(
                            crate::t!(
                                "CANNOSCALE: use a scale in the list (e.g. 1:50, 2:1, or a factor)."
                            )
                            .as_ref(),
                        );
                        self.command_line.push_output(
                            &crate::ui::command_line::value_prompt_bare("CANNOSCALE"),
                        );
                        self.pending.pending_setvar = Some("CANNOSCALE".into());
                    }
                }
            }
        }
    }

    /// ANNOALLVISIBLE: whether annotative objects of other scales show.
    fn annotation_visibility_setvar(&mut self, i: usize, value: Option<&str>) {
        match value {
            None => {
                let current = u8::from(self.tabs[i].scene.annotation_all_visible());
                self.command_line
                    .push_output(crate::tf!("ANNOALLVISIBLE = {current}").as_ref());
            }
            Some(value) => {
                let parsed = match value.trim().to_uppercase().as_str() {
                    "0" | "OFF" | "FALSE" => Some(false),
                    "1" | "ON" | "TRUE" => Some(true),
                    _ => None,
                };
                match parsed {
                    Some(on) => {
                        self.tabs[i].scene.set_annotation_all_visible(on);
                        self.tabs[i].dirty = true;
                        self.command_line.push_output(
                            crate::tf!("ANNOALLVISIBLE = {}", u8::from(on)).as_ref(),
                        );
                    }
                    None => {
                        self.command_line.push_rejection(
                            crate::t!("ANNOALLVISIBLE: enter 0 or 1.").as_ref(),
                        );
                        self.command_line.push_output(
                            &crate::ui::command_line::value_prompt("ANNOALLVISIBLE", &"0"),
                        );
                        self.pending.pending_setvar = Some("ANNOALLVISIBLE".into());
                    }
                }
            }
        }
    }

    /// MSLTSCALE: whether linetypes follow the annotation scale in model space.
    fn model_linetype_scale_setvar(&mut self, i: usize, value: Option<&str>) {
        match value.map(str::trim).filter(|value| !value.is_empty()) {
            None => {
                let current = u8::from(self.tabs[i].scene.model_linetype_scaling());
                self.command_line
                    .push_output(&format!("MSLTSCALE = {current}"));
            }
            Some("0") | Some("1") => {
                let on = value.map(str::trim) == Some("1");
                self.tabs[i].scene.set_model_linetype_scaling(on);
                self.tabs[i].dirty = true;
                self.command_line
                    .push_output(&format!("MSLTSCALE = {}", u8::from(on)));
            }
            Some(_) => self.command_line.push_error("SETVAR: 0 or 1 required."),
        }
    }

    /// ANNOAUTOSCALE: what a new annotation scale does to the objects.
    fn annotation_auto_scale_setvar(&mut self, value: Option<&str>) {
        let current = self.anno_scale.annotation_auto_scale;
        match value.and_then(|v| v.trim().parse::<i8>().ok()) {
            Some(mode) if (-4..=4).contains(&mode) => {
                self.anno_scale.annotation_auto_scale = mode;
                self.command_line
                    .push_output(crate::tf!("ANNOAUTOSCALE = {mode}").as_ref());
            }
            _ if value.is_some_and(|v| !v.trim().is_empty()) => {
                self.command_line.push_rejection(
                    crate::t!("ANNOAUTOSCALE: enter an integer from -4 through 4.")
                        .as_ref(),
                );
                self.command_line
                    .push_output(&crate::ui::command_line::value_prompt(
                        "ANNOAUTOSCALE",
                        &current,
                    ));
                self.pending.pending_setvar = Some("ANNOAUTOSCALE".into());
            }
            _ => {
                self.command_line
                    .push_output(crate::tf!("ANNOAUTOSCALE = {current}").as_ref());
            }
        }
    }

    /// HPLAYER: the layer of new hatches.
    fn hatch_layer_setvar(&mut self, i: usize, value: Option<&str>) {
        let current = crate::io::drawing_variable(&self.tabs[i].scene.session.document, "HPLAYER")
            .unwrap_or_default();
        match value {
            None => {
                let shown = if current.is_empty() { "." } else { &current };
                self.command_line
                    .push_output(crate::tf!("HPLAYER = {shown}").as_ref());
            }
            Some(value) => {
                let value = value.trim();
                if value.is_empty() || value == "." {
                    crate::io::set_drawing_variable(
                        &mut self.tabs[i].scene.session.document,
                        "HPLAYER",
                        "",
                    );
                    self.command_line.push_output("HPLAYER = .");
                } else if self.tabs[i].scene.session.document.layers.get(value).is_some() {
                    crate::io::set_drawing_variable(
                        &mut self.tabs[i].scene.session.document,
                        "HPLAYER",
                        value,
                    );
                    self.tabs[i].dirty = true;
                    self.command_line
                        .push_output(crate::tf!("HPLAYER = {value}").as_ref());
                } else {
                    self.command_line.push_rejection(
                        crate::tf!("HPLAYER: no layer named \"{value}\".").as_ref(),
                    );
                    self.command_line.push_output(
                        &crate::ui::command_line::value_prompt_bare("HPLAYER"),
                    );
                    self.pending.pending_setvar = Some("HPLAYER".into());
                }
            }
        }
    }

    /// Reads or sets one user register. Integers and reals are saved with
    /// the drawing (header USERI/USERR); strings stay with the open tab.
    pub(crate) fn user_register_setvar(&mut self, i: usize, kind: char, slot: usize, value: Option<&str>) {
        fn int(h: &mut document::document::HeaderVariables, slot: usize) -> &mut i16 {
            match slot {
                0 => &mut h.user_int1,
                1 => &mut h.user_int2,
                2 => &mut h.user_int3,
                3 => &mut h.user_int4,
                _ => &mut h.user_int5,
            }
        }
        fn real(h: &mut document::document::HeaderVariables, slot: usize) -> &mut f64 {
            match slot {
                0 => &mut h.user_real1,
                1 => &mut h.user_real2,
                2 => &mut h.user_real3,
                3 => &mut h.user_real4,
                _ => &mut h.user_real5,
            }
        }
        let name = format!("USER{kind}{}", slot + 1);
        let tab = &mut self.tabs[i];
        let h = &mut tab.scene.session.document.header;
        let current = match kind {
            'I' => int(h, slot).to_string(),
            'R' => crate::entities::prompt_values::decimal(*real(h, slot)),
            _ => tab.user_strings[slot].clone(),
        };
        let accepted = match value.map(str::trim).filter(|v| !v.is_empty()) {
            None => None,
            Some(value) => Some(match kind {
                'I' => value.parse::<i16>().map(|v| *int(h, slot) = v).is_ok(),
                'R' => value
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .map(|v| *real(h, slot) = v)
                    .is_some(),
                _ => {
                    tab.user_strings[slot] = value.to_string();
                    true
                }
            }),
        };
        match accepted {
            Some(true) => {
                if kind != 'S' {
                    tab.dirty = true;
                }
                return;
            }
            Some(false) => {
                if kind == 'I' {
                    let (min, max) = (i16::MIN, i16::MAX);
                    self.command_line.push_rejection(&crate::tf!(
                        "Requires an integer between {min} and {max}."
                    ));
                } else {
                    self.command_line
                        .push_rejection(crate::t!("Requires a number.").as_ref());
                }
            }
            None => {}
        }
        self.command_line
            .push_output(&crate::tf!("Enter new value for {name} <{current}>:"));
        self.pending.pending_setvar = Some(name);
    }
}
