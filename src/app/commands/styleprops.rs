use super::*;
use crate::ui::style::linetype::LinetypeMsg;

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["CDIMSTY", "CECOLOR", "FILEASSOC", "FRAMES0", "FRAMES1", "FRAMES2", "FRAMES3", "ISAVEBAK", "LWDISPLAY", "SAVETIME", "SETBYLAYERMODE", "UOSNAP0", "UOSNAP1"]));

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
    pub(super) fn dispatch_system_variable(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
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
                return Some(self.finish_dispatch(cmd));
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
                return self.dispatch_system_variable(&format!("SETVAR {cmd}"), i);
            }

            cmd if crate::app::sysvars::user_register(cmd).is_some() => {
                return self.dispatch_system_variable(&format!("SETVAR {cmd}"), i);
            }

            cmd if cmd.starts_with("SETVAR ") => {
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
                                if matches!(
                                    name.as_str(),
                                    "ZOOMWHEEL"
                                        | "PLANLOCK"
                                        | "MBUTTONPAN"
                                        | "ZOOMFACTOR"
                                        | "SHORTCUTMENU"
                                        | "SHORTCUTMENUDURATION"
                                        | "QUAD"
                                        | "QUADWIDTH"
                                        | "QUADCOMMANDLAUNCH"
                                        | "CURSORSIZE"
                                        | "LINESMOOTHING"
                                        | "PICKADD"
                                        | "PICKAUTO"
                                        | "PICKBOX"
                                        | "PICKDRAG"
                                        | "SCALEPICKMODE"
                                        | "INSUNITSDEFSOURCE"
                                        | "INSUNITSDEFTARGET"
                                        | "PICKFIRST"
                                        | "APERTURE"
                                        | "HPASSOC"
                                        | "HPGAPTOL"
                                        | "XREFNOTIFY"
                                        | "XNOTIFYTIME"
                                        | "COMMANDLINEOPACITY"
                                        | "NAVVCUBEOPACITY"
                                        | "MENUBAR"
                                        | "STATUSBAR"
                                        | "TOOLBUTTONSIZE"
                                        | "LOCKUI"
                                        | "WSAUTOSAVE"
                                        | "CURSORTYPE"
                                        | "SNAPANG"
                                        | "CLIPROMPTLINES"
                                        | "COMMANDLINEFADETIME"
                                        | "COLORTHEME"
                                        | "SELECTIONAREA"
                                        | "SELECTIONAREAOPACITY"
                                        | "VPHIGHLIGHT"
                                        | "VPHIGHLIGHTOPACITY"
                                        | "SELECTIONEFFECT"
                                        | "SELECTIONEFFECTCOLOR"
                                        | "VSEDGECOLOR"
                                        | "WINDOWSAREACOLOR"
                                        | "WINDOWAREACOLOR"
                                        | "CROSSINGAREACOLOR"
                                        | "ROLLOVERTIPS"
                                        | "ROLLOVEROPACITY"
                                        | "ROLLOVERSELECTIONSET"
                                        | "ROLLOVERPARAMS"
                                        | "SELECTIONPREVIEW"
                                        | "SELECTIONPREVIEWLIMIT"
                                        | "PREVIEWFILTER"
                                        | "BINDTYPE"
                                        | "GRIPSIZE"
                                        | "GRIPCOLOR"
                                        | "GRIPHOT"
                                        | "GRIPHOVER"
                                        | "GRIPOBJLIMIT"
                                        | "DELOBJ"
                                        // App-level, not part of the drawing:
                                        // a profile setting. Without this it
                                        // marked the drawing modified instead
                                        // of persisting.
                                        | "TEXTFILL"
                                        | "DYNMODE"
                                        | "DYNPIFORMAT"
                                        | "DYNPICOORDS"
                                        | "DYNPIVIS"
                                        | "DYNPROMPT"
                                        | "DYNDIGRIP"
                                        | "DYNDIVIS"
                                        | "LINETYPE3DPLINE"
                                        | "OSOPTIONS"
                                        | "SELECTIONMODES"
                                        | "LWDEFAULT"
                                        | "REBUILD2DCV"
                                        | "REBUILD2DDEGREE"
                                        | "REBUILD2DOPTION"
                                ) {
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
                        name.as_str(),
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
            }

            _ => return None,
        }
        Some(self.finish_dispatch(cmd))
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
            "CANNOSCALE" => match value {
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
                        return Task::none();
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
            },
            "ANNOALLVISIBLE" => {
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
            "MSLTSCALE" => match value.map(str::trim).filter(|value| !value.is_empty()) {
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
            },
            "ANNOAUTOSCALE" => {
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
            "HPLAYER" => {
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
            _ => {}
        }
        Task::none()
    }
}

impl OpenCADStudio {
    /// Rename a named object of `type_str` (LAYER BLOCK STYLE DIMSTYLE
    /// LINETYPE UCS VIEW) as one undo step, reporting on the command line.
    pub(crate) fn rename_named_object(
        &mut self,
        i: usize,
        type_str: &str,
        old_name: &str,
        new_name: &str,
    ) -> bool {
        let (old_name, new_name) = (old_name.to_string(), new_name.to_string());
        // Snapshot BEFORE mutating (undo must restore the old
        // name); dropped again if nothing was renamed.
        let block = type_str == "BLOCK";
        let label = if block {
            format!("Rename block {old_name} to {new_name}")
        } else {
            "RENAME".to_string()
        };
        self.push_undo_snapshot(i, label);
        let known = matches!(
            type_str,
            "LAYER"
                | "BLOCK"
                | "STYLE"
                | "TEXTSTYLE"
                | "DIMSTYLE"
                | "LINETYPE"
                | "LT"
                | "UCS"
                | "VIEW"
        );
        // The block path's refusal text comes from the shared
        // service, so the command line, the palette, the plugin
        // API and the control op all word it the same way.
        let mut block_error: Option<String> = None;
        let ok = if block {
            let open_edits: Vec<document::Handle> = self.tabs[i]
                .block_edits
                .iter()
                .map(|session| session.br_handle)
                .collect();
            // Re-keys the record, syncs the Block marker and every
            // INSERT reference; refuses anonymous/xref sources,
            // protected records and invalid/taken names.
            match crate::scene::block_service::rename(
                &mut self.tabs[i].scene,
                &old_name,
                &new_name,
                &open_edits,
            ) {
                Ok(_) => true,
                Err(error) => {
                    block_error = Some(error.to_string());
                    false
                }
            }
        } else if type_str == "LAYER" {
            self.tabs[i].rename_layer(&old_name, &new_name)
        } else if known {
            rename_symbol(
                &mut self.tabs[i].scene.session.document,
                type_str,
                &old_name,
                &new_name,
            )
        } else {
            false
        };
        if ok {
            if type_str != "LAYER" && !block {
                self.tabs[i].scene.bump_geometry_no_blocks();
            }
            if type_str == "BLOCK" {
                // The palette's rows show definition names; a rename moves
                // them.
                self.refresh_block_palette();
            }
            if type_str == "UCS" {
                self.tabs[i].scene.bump_ucs_epoch();
                if let Some(active) = self.tabs[i].active_ucs.as_mut() {
                    if active.name.eq_ignore_ascii_case(&old_name) {
                        active.name = new_name.clone();
                        self.tabs[i].persist_active_ucs();
                    }
                }
            }
            self.tabs[i].dirty = true;
            if type_str == "LAYER" {
                self.refresh_layer_panel();
            }
            self.command_line
                .push_output(crate::tf!("RENAME: '{}' → '{}'.", old_name, new_name).as_ref());
        } else {
            self.discard_last_undo_entry(i);
            if let Some(message) = block_error {
                self.command_line.push_error(&message);
            } else if !known {
                self.command_line.push_error(crate::tf!("RENAME: unknown type '{}'. Use LAYER BLOCK STYLE DIMSTYLE LINETYPE UCS VIEW", type_str).as_ref());
            } else {
                self.command_line.push_error(crate::tf!(
                    "RENAME: could not rename '{}' in {} — not found or protected, or '{}' is invalid or taken.",
                    old_name, type_str, new_name
                ).as_ref());
            }
        }
        ok
    }
}

/// A VSEDGECOLOR value: an index, a colour name or R,G,B, with BLACK (or 0)
/// for the default black edges (`Some(None)`).
/// A colour named the way the COLOR prompt accepts it: ByLayer, ByBlock, one
/// of the seven named ACI colours, or an index.
fn command_color(arg: &str) -> Option<document::types::Color> {
    use document::types::Color;
    match arg.trim().to_ascii_uppercase().as_str() {
        "BYLAYER" => Some(Color::ByLayer),
        "BYBLOCK" => Some(Color::ByBlock),
        "RED" => Some(Color::Index(1)),
        "YELLOW" => Some(Color::Index(2)),
        "GREEN" => Some(Color::Index(3)),
        "CYAN" => Some(Color::Index(4)),
        "BLUE" => Some(Color::Index(5)),
        "MAGENTA" => Some(Color::Index(6)),
        "WHITE" => Some(Color::Index(7)),
        // A number outside 0-256 is no colour; `from_index` would make it white.
        index if index.parse::<f64>().is_ok() => index
            .parse::<i16>()
            .ok()
            .filter(|n| (0..=256).contains(n))
            .map(Color::from_index),
        index => Some(index).and_then(|index| {
            // The colour names as the prompt shows them in the UI language.
            let colors = &crate::ui::window::attman_dialog::COLORS;
            (2..colors.len())
                .find(|&n| crate::t!(colors[n]).to_uppercase() == index.to_uppercase())
                .map(|n| Color::Index(n as u8 - 1))
        }),
    }
}

/// RENAME for the remaining name-keyed symbol tables.
fn rename_symbol(doc: &mut document::Document, ty: &str, old: &str, new: &str) -> bool {
    use document::{EntityType, Table, TableEntry};

    fn rekey<T: TableEntry>(table: &mut Table<T>, old: &str, new: &str) -> bool {
        if !crate::scene::valid_block_name(new) {
            return false;
        }
        table.rename(old, new.to_string()).is_ok()
    }

    match ty {
        "STYLE" | "TEXTSTYLE" => {
            if !rekey(&mut doc.text_styles, old, new) {
                return false;
            }
            for e in doc.entities_mut() {
                match e {
                    EntityType::Text(t) if t.style.eq_ignore_ascii_case(old) => {
                        t.style = new.to_string();
                    }
                    EntityType::MText(m) if m.style.eq_ignore_ascii_case(old) => {
                        m.style = new.to_string();
                    }
                    EntityType::AttributeDefinition(a)
                        if a.text_style.eq_ignore_ascii_case(old) =>
                    {
                        a.text_style = new.to_string();
                    }
                    EntityType::Insert(ins) => {
                        for a in &mut ins.attributes {
                            if a.text_style.eq_ignore_ascii_case(old) {
                                a.text_style = new.to_string();
                            }
                        }
                    }
                    _ => {}
                }
            }
            if doc.header.current_text_style_name.eq_ignore_ascii_case(old) {
                doc.header.current_text_style_name = new.to_string();
            }
            // Dimension styles name their text style; follow the rename (same
            // as rename_style_storage — see #42).
            for ds in doc.dim_styles.iter_mut() {
                if ds.dimtxsty.eq_ignore_ascii_case(old) {
                    ds.dimtxsty = new.to_string();
                }
            }
            true
        }
        "DIMSTYLE" => {
            if !rekey(&mut doc.dim_styles, old, new) {
                return false;
            }
            for e in doc.entities_mut() {
                match e {
                    EntityType::Dimension(d) if d.base().style_name.eq_ignore_ascii_case(old) => {
                        d.base_mut().style_name = new.to_string();
                    }
                    EntityType::Leader(l) if l.dimension_style.eq_ignore_ascii_case(old) => {
                        l.dimension_style = new.to_string();
                    }
                    EntityType::Tolerance(t)
                        if t.dimension_style_name.eq_ignore_ascii_case(old) =>
                    {
                        t.dimension_style_name = new.to_string();
                    }
                    _ => {}
                }
            }
            if doc.header.current_dimstyle_name.eq_ignore_ascii_case(old) {
                doc.header.current_dimstyle_name = new.to_string();
            }
            true
        }
        "LINETYPE" => {
            // The three built-ins are fixed names every drawing relies on.
            if ["BYLAYER", "BYBLOCK", "CONTINUOUS"].contains(&old.to_uppercase().as_str()) {
                return false;
            }
            if !rekey(&mut doc.line_types, old, new) {
                return false;
            }
            crate::scene::linetype_service::rename_references(doc, old, new);
            true
        }
        "UCS" => {
            if !rekey(&mut doc.ucss, old, new) {
                return false;
            }
            if doc.header.model_space_ucs_name.eq_ignore_ascii_case(old) {
                doc.header.model_space_ucs_name = new.to_string();
            }
            true
        }
        "VIEW" => rekey(&mut doc.views, old, new),
        _ => false,
    }
}

inventory::submit!(crate::command::CommandStart::new(
    &["SETBYLAYERMODE"],
    || Box::new(crate::modules::draw::modify::setbylayer::ModeCommand)
));

inventory::submit!(crate::command::CommandStart::new(&["AUDIT"], || {
    use crate::command::KeywordCommand;
    Box::new(
        KeywordCommand::new(
            "AUDIT",
            "AUDIT  Fix any errors detected? [Yes / No] <No>:",
            vec![("Yes", "YES", None), ("No", "NO", None)],
        )
        .with_default("NO"),
    )
}));

inventory::submit!(crate::command::CommandStart::new(&["LWEIGHT"], || {
    Box::new(crate::command::FreeTextValuePromptCommand::new(
            "LWEIGHT",
            "LWEIGHT  default lineweight for new objects  [ByLayer / ByBlock / Default / 0.00-2.11 mm]:",
        ))
}));

fn start_setbylayer(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    // Dash form: the current mask, the ByBlock and nested-block
    // defaults the interactive path asks for, no prompts.
    app.apply_bylayer(i, crate::modules::draw::modify::setbylayer::mode(), false, false);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["-SETBYLAYER"],
    start_setbylayer
));

/// OVERKILL gathers objects, exposes cleanup settings (dialog, or the
/// command line for -OVERKILL), then applies one undo group.
fn start_overkill(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::draw::modify::overkill;
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .map(|(h, _)| *h)
        .collect();
    let dialog = cmd == "OVERKILL";
    if dialog && !handles.is_empty() {
        let settings = *overkill::remembered()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        app.dialogs.overkill_dialog = Some(crate::ui::window::overkill::State::new(settings));
        app.active_modal = Some(crate::app::ModalKind::Overkill);
    } else {
        let command = overkill::OverkillCommand::new(handles, dialog);
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["OVERKILL", "-OVERKILL"],
    start_overkill
));

/// ── SNAPANG — bare form asks for a number or two points ─────
/// The picked direction becomes the angle; `SNAPANG <value>` and
/// SETVAR still set it through the variable arm below.
fn start_snapang(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::view::snapang_cmd::SnapAngCommand;
    let c = SnapAngCommand::new(app.prefs.snap_angle_deg);
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SNAPANG"],
    start_snapang
));

fn start_cetransparency_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.dispatch_system_variable(&format!("SETVAR {cmd}"), i)
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CETRANSPARENCY ",
    start: start_cetransparency_args,
});

/// The properties CHPROP changes: label, keyword, prompt for the value.
const CHPROP_OPTIONS: [(&str, &str, Option<&str>); 8] = [
    ("Layer", "LAYER", Some("CHPROP  new layer name:")),
    (
        "Color",
        "COLOR",
        Some("CHPROP  new colour (name / 1-255 / ByLayer):"),
    ),
    ("Linetype", "LINETYPE", Some("CHPROP  new linetype name:")),
    ("LtScale", "LTSCALE", Some("CHPROP  new linetype scale:")),
    (
        "LWeight",
        "LWEIGHT",
        Some("CHPROP  new lineweight (mm / ByLayer / ByBlock / Default):"),
    ),
    (
        "Transparency",
        "TRANSPARENCY",
        Some("CHPROP  transparency 0-90:"),
    ),
    ("Thickness", "THICKNESS", Some("CHPROP  new thickness:")),
    (
        "Material",
        "MATERIAL",
        Some("CHPROP  new material name (ByLayer / ByBlock / Global):"),
    ),
];

/// `LT` is the linetype; by its letters alone it would start only LTSCALE.
/// `T` stays the transparency, and `TH` is the thickness.
const CHPROP_ALIASES: [(&str, &str); 2] = [("LT", "LINETYPE"), ("T", "TRANSPARENCY")];

fn start_chprop_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    // Usage: CHPROP <property> <value>
    // Applies to currently selected entities.
    // Properties: LAYER, COLOR, LINETYPE, LTSCALE, LWEIGHT, TRANSPARENCY, THICKNESS, MATERIAL
    let words = cmd.trim_start();
    let words = words.split_once(char::is_whitespace).map_or("", |(_, rest)| rest.trim());
    let (prop, value) = words.split_once(char::is_whitespace).unwrap_or((words, ""));
    // The same words the prompt takes, so `C 1` and `LT DASHED` mean the same
    // on one line as they do there.
    let prop = CHPROP_ALIASES
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(prop))
        .map(|(_, keyword)| (*keyword).to_string())
        .or_else(|| {
            crate::command::match_cmd_option(&CHPROP_OPTIONS, prop)
                .map(|(_, keyword, _)| (*keyword).to_string())
        })
        .unwrap_or_else(|| prop.to_uppercase());
    // A layer or linetype name may hold spaces, with or without quotes.
    let value = crate::app::command_driver::unquote(value.trim()).to_string();

    if prop.is_empty() {
        app.command_line.push_error(
            crate::t!(
                "Usage: CHPROP <prop> <val>  (props: LAYER COLOR LINETYPE LTSCALE LWEIGHT TRANSPARENCY THICKNESS MATERIAL)"
            )
            .as_ref(),
        );
    } else {
        let handles: Vec<_> = app.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
            .collect();
        if handles.is_empty() {
            app.command_line
                .push_error(crate::t!("CHPROP: no entities selected.").as_ref());
        } else {
            // Validate value early to give clear errors
            // LTSCALE and TRANSPARENCY are factors: arithmetic, no unit names.
            let factor = |text: &str| {
                crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Scalar)
                    .ok()
            };
            let color_val: Option<document::types::Color> =
                if prop == "COLOR" { command_color(&value) } else { None };
            let ltscale_val: Option<f64> = if prop == "LTSCALE" {
                factor(&value).filter(|scale| *scale > 0.0)
            } else {
                None
            };
            // The name as the table spells it; a name it does not hold is refused.
            let document = &app.tabs[i].scene.session.document;
            let name_val: Option<String> = match prop.as_str() {
                "LAYER" => document.layers.get(&value).map(|layer| layer.name.clone()),
                "LINETYPE" => ["ByLayer", "ByBlock"]
                    .into_iter()
                    .find(|name| name.eq_ignore_ascii_case(&value))
                    .map(str::to_string)
                    .or_else(|| document.line_types.get(&value).map(|lt| lt.name.clone())),
                _ => None,
            };
            let transparency_val: Option<document::types::Transparency> = if prop == "TRANSPARENCY"
            {
                // The prompt asks for 0-90 percent.
                factor(&value)
                    .filter(|percent| (0.0..=90.0).contains(percent))
                    .map(document::types::Transparency::from_percent_points)
            } else {
                None
            };

            let weight_val = if prop == "LWEIGHT" {
                crate::ui::window::attman_dialog::parse_lineweight(&value)
            } else {
                None
            };

            let thickness_val = if prop == "THICKNESS" {
                crate::entities::entry::parse_entry(&value, crate::entities::entry::LENGTH).ok()
            } else {
                None
            };

            // The stored source of the material, and its handle for a named one.
            let material_val: Option<(u8, Option<document::Handle>)> = if prop == "MATERIAL" {
                match value.to_ascii_uppercase().as_str() {
                    "BYLAYER" => Some((0, None)),
                    "BYBLOCK" => Some((1, None)),
                    "GLOBAL" => Some((2, None)),
                    _ => document.objects.iter().find_map(|(handle, object)| match object {
                        document::objects::ObjectType::Material(material)
                            if material.name.eq_ignore_ascii_case(&value) =>
                        {
                            Some((3, Some(*handle)))
                        }
                        _ => None,
                    }),
                }
            } else {
                None
            };

            if (prop == "COLOR" && color_val.is_none())
                || (prop == "LWEIGHT" && weight_val.is_none())
                || (prop == "LTSCALE" && ltscale_val.is_none())
                || (prop == "TRANSPARENCY" && transparency_val.is_none())
                || (prop == "THICKNESS" && thickness_val.is_none())
                || (prop == "MATERIAL" && material_val.is_none())
                || (matches!(prop.as_str(), "LAYER" | "LINETYPE") && name_val.is_none())
            {
                app.command_line.push_error(
                    crate::tf!("CHPROP: invalid value '{}' for {}.", value, prop)
                        .as_ref(),
                );
            } else {
                let known = matches!(
                    prop.as_str(),
                    "LAYER"
                        | "LINETYPE"
                        | "LTSCALE"
                        | "LWEIGHT"
                        | "COLOR"
                        | "TRANSPARENCY"
                        | "THICKNESS"
                        | "MATERIAL"
                );
                if !known {
                    app.command_line.push_error(crate::tf!(
                    "CHPROP: unknown property '{}'. Use: LAYER COLOR LINETYPE LTSCALE LWEIGHT TRANSPARENCY THICKNESS MATERIAL", prop
                ).as_ref());
                } else {
                    let mut changed = 0usize;
                    app.apply_property_op(i, "CHPROP", &handles, |app_name, handle| {
                        if let Some(entity) =
                            app_name.tabs[i].scene.session.document.get_entity_mut(handle)
                        {
                            if let Some(thickness) = thickness_val {
                                // Only some objects carry one.
                                if crate::entities::dispatch::entity_thickness(entity).is_some() {
                                    crate::entities::dispatch::set_entity_thickness(entity, thickness);
                                    changed += 1;
                                }
                                return;
                            }
                            let common = entity.common_mut();
                            match prop.as_str() {
                                "LAYER" => {
                                    common.layer = name_val.clone().unwrap();
                                    changed += 1;
                                }
                                "LINETYPE" => {
                                    common.linetype = name_val.clone().unwrap();
                                    changed += 1;
                                }
                                "LTSCALE" => {
                                    common.linetype_scale = ltscale_val.unwrap();
                                    changed += 1;
                                }
                                "LWEIGHT" => {
                                    common.line_weight = weight_val.unwrap();
                                    changed += 1;
                                }
                                "COLOR" => {
                                    common.color = color_val.unwrap();
                                    common.color_name = None;
                                    common.color_book_handle = None;
                                    changed += 1;
                                }
                                "TRANSPARENCY" => {
                                    common.transparency = transparency_val.unwrap();
                                    changed += 1;
                                }
                                "MATERIAL" => {
                                    let (source, handle) = material_val.unwrap();
                                    common.material_flags = source;
                                    common.material_handle = handle;
                                    changed += 1;
                                }
                                _ => unreachable!(),
                            }
                        }
                    });
                    // Colour / linetype / ltscale / transparency /
                    // layer are baked into the cached wire geometry —
                    // re-tessellate the changed entities so they
                    // repaint immediately (issue #231 class).
                    app.command_line.push_output(
                        crate::tf!("CHPROP: {} entity/entities updated.", changed)
                            .as_ref(),
                    );
                }
            }
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CHPROP ",
    start: start_chprop_args,
});

/// ── SETBYLAYER — clear color/linetype/lineweight overrides ────
/// Resets the selected entities' direct property overrides back to
/// ByLayer so they follow their layer again.
fn start_setbylayermode_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let value = command_text;
    if let Ok(mode) = value
        .trim_start_matches("SETBYLAYERMODE ")
        .trim()
        .parse::<u8>()
    {
        crate::modules::draw::modify::setbylayer::set_mode(mode);
    } else {
        app.command_line
            .push_rejection("SETBYLAYERMODE requires an integer from 0 to 255.");
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SETBYLAYERMODE ",
    start: start_setbylayermode_args,
});

fn start_setbylayer_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    // One-line script form: `-SETBYLAYER [COLOR] [LTYPE]`...
    // `-SETBYLAYER BYBLOCK BLOCKS` sets every property with ByBlock
    // and nested blocks honoured. No selection → an error, not a
    // silent no-op.
    let tokens = cmd["-SETBYLAYER ".len()..]
        .split_whitespace()
        .collect::<Vec<_>>();
    let mut mask = 0;
    let mut byblock = false;
    let mut blocks = false;
    for key in &tokens {
        match key.to_ascii_uppercase().as_str() {
            "COLOR" | "C" | "COLOUR" => mask |= 1,
            "LTYPE" | "LT" | "LINETYPE" => mask |= 2,
            "LINEWEIGHT" | "LW" => mask |= 4,
            "TRANSPARENCY" | "T" => mask |= 128,
            "MATERIAL" | "M" => mask |= 8,
            "PLOTSTYLE" | "PS" => mask |= 16,
            "BYBLOCK" | "CB" | "ALL" => byblock = true,
            "BLOCKS" | "INCL" => blocks = true,
            "" => {}
            _ => {
                app.command_line.push_error(
                    crate::tf!("SETBYLAYER: unknown property \"{key}\".").as_ref(),
                );
                return Some(Task::none());
            }
        }
    }
    if mask == 0 {
        // No property named: fall back to the current mask, the
        // same default the interactive `Settings` round offers.
        mask = crate::modules::draw::modify::setbylayer::mode();
    }
    app.apply_bylayer(i, mask, byblock, blocks);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-SETBYLAYER ",
    start: start_setbylayer_args,
});

fn start_setbylayer_apply_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let flags: Vec<_> = cmd.split_whitespace().skip(1).collect();
    if flags.len() != 2 || flags.iter().any(|flag| !matches!(*flag, "0" | "1")) {
        return Some(Task::none());
    }
    let mask = crate::modules::draw::modify::setbylayer::mode();
    app.apply_bylayer(i, mask, flags[0] == "1", flags[1] == "1");
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SETBYLAYER_APPLY ",
    start: start_setbylayer_apply_args,
});

fn start_compare_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let path = std::path::PathBuf::from(cmd.trim_start_matches("COMPARE").trim());
    match crate::io::load_file(&path) {
        Ok(other) => {
            let theme = &app.theme.model_space;
            let settings = crate::scene::compare::CompareSettings {
                colors: [
                    theme.compare_added,
                    theme.compare_removed,
                    theme.compare_modified,
                ],
                tolerance: theme.compare_tolerance,
            };
            let comparison =
                crate::scene::compare::compare(&app.tabs[i].scene, other, settings);
            let current = app.tabs[i].current_path.clone();
            let name = |p: Option<&std::path::Path>| {
                p.map(|p| p.display().to_string())
                    .unwrap_or_else(|| "drawing".into())
            };
            let names = (name(current.as_deref()), name(Some(&path)));
            let stem = current
                .as_deref()
                .and_then(|p| p.file_stem())
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "drawing".into());
            let report = current
                .as_deref()
                .and_then(|p| p.parent())
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(std::env::temp_dir)
                .join(format!("{stem}-compare.csv"));
            // The overlay shows at once, before the cursor moves.
            app.tabs[i]
                .scene
                .set_preview_wires(comparison.overlay.clone());
            let command = crate::modules::manage::compare::CompareCommand::new(
                comparison, names, report,
            );
            app.command_line.push_info(&command.prompt());
            app.tabs[i].active_cmd = Some(Box::new(command));
        }
        Err(error) => app
            .command_line
            .push_error(crate::tf!("COMPARE: {error}").as_ref()),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "COMPARE ",
    start: start_compare_args,
});

/// Takes the traces of erased objects out of an audit report. A block keeps
/// the handle of an object that ERASE or UNDO took away, so that it can come
/// back at its old place in the list. No file gets such an entry, so it is no
/// error of the drawing.
fn drop_erased_members(report: &mut document::AuditReport, document: &document::Document) {
    use document::{AuditIssueCode, AuditLocation};
    let erased: rustc_hash::FxHashSet<(document::Handle, document::Handle)> = document
        .block_records
        .iter()
        .flat_map(|record| {
            record
                .entity_handles
                .iter()
                .filter(|member| document.get_entity(**member).is_none())
                .map(|member| (record.handle, *member))
        })
        .collect();
    report.issues.retain(|issue| {
        !(issue.code == AuditIssueCode::DanglingReference
            && matches!(&issue.location, AuditLocation::Reference { owner, target }
                if erased.contains(&(*owner, *target))))
    });
}

/// AUDIT runs the codec's audit; `AUDIT Yes` also applies its
/// repair, undoable as one step.
fn start_audit_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    // Report as other CAD auditors do: "N objects audited" and
    // "Total errors found X fixed Y".
    let fix = cmd[6..].trim().to_uppercase().starts_with('Y');
    let mut report = app.tabs[i].scene.session.document.audit();
    drop_erased_members(&mut report, &app.tabs[i].scene.session.document);
    // ponytail: first 50 issues only; the totals below cover the rest.
    for issue in report.issues.iter().take(50) {
        app.command_line
            .push_info(&format!("  {:?}: {}", issue.code, issue.message));
    }
    let mut fixed = 0;
    if fix && !report.is_clean() {
        app.push_undo_snapshot(i, "AUDIT");
        let mut repair = app.tabs[i].scene.session.document.repair();
        drop_erased_members(&mut repair.after, &app.tabs[i].scene.session.document);
        fixed = report
            .error_count()
            .saturating_sub(repair.after.error_count());
        if !repair.actions.is_empty() {
            app.tabs[i].dirty = true;
            app.tabs[i].scene.rebuild_derived_caches();
            app.refresh_layer_panel();
        }
    }
    app.command_line.push_output(
        crate::tf!("{} objects audited", report.scanned_records).as_ref(),
    );
    let total = crate::tf!(
        "Total errors found {} fixed {}",
        report.error_count(),
        fixed
    );
    if report.error_count() == 0 {
        app.command_line.push_output(total.as_ref());
    } else {
        app.command_line.push_error(total.as_ref());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "AUDIT ",
    start: start_audit_args,
});

fn start_rename_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    // Usage: RENAME <type> <old_name> <new_name>
    // Types: LAYER BLOCK STYLE DIMSTYLE LINETYPE UCS VIEW
    // Quoted names may hold spaces; RenameCommand quotes them too.
    let parts = dash::split_quoted(cmd);
    let type_str = parts.get(1).map(|s| s.to_uppercase()).unwrap_or_default();
    let old_name = parts.get(2).map(|s| s.trim()).unwrap_or("").to_string();
    let new_name = parts.get(3).map(|s| s.trim()).unwrap_or("").to_string();

    if type_str.is_empty() || old_name.is_empty() || new_name.is_empty() {
        app.command_line.push_error(
            crate::t!("Usage: RENAME <type> <old> <new>  (types: LAYER BLOCK STYLE DIMSTYLE LINETYPE UCS VIEW)").as_ref()
        );
    } else {
        app.rename_named_object(i, &type_str, &old_name, &new_name);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "RENAME ",
    start: start_rename_args,
});

fn start_clayer_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let name_arg = cmd.trim_start_matches("CLAYER").trim();
    if name_arg.is_empty() {
        let cur = &app.tabs[i].scene.session.document.header.current_layer_name;
        app.command_line
            .push_output(crate::tf!("CLAYER = \"{cur}\"").as_ref());
    } else {
        if app.set_current_layer_name(i, name_arg).is_ok() {
            app.command_line
                .push_output(crate::tf!("CLAYER set to \"{name_arg}\"").as_ref());
        } else {
            app.command_line.push_error(
                crate::tf!("CLAYER: layer '{}' not found.", name_arg).as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CLAYER ",
    start: start_clayer_args,
});

/// A whole number typed after a variable's name: arithmetic works (`=2*5`),
/// a fraction does not.
fn whole_number(text: &str) -> Option<i64> {
    crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Count)
        .ok()
        .map(|v| v as i64)
}

fn start_ltscale_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let val_str = cmd.trim_start_matches("LTSCALE").trim();
    if val_str.is_empty() {
        let v = app.tabs[i].scene.session.document.header.linetype_scale;
        app.command_line
            .push_output(crate::tf!("LTSCALE = {v:.4}").as_ref());
    } else if let Ok(v) =
        crate::entities::entry::parse_entry(val_str, crate::entities::entry::EntryKind::Scalar)
    {
        if v > 0.0 {
            app.push_undo_snapshot(i, "LTSCALE");
            app.tabs[i].scene.session.document.header.linetype_scale = v;
            // LTSCALE affects the cached linetype geometry of the whole drawing.
            app.tabs[i].scene.bump_geometry();
            app.tabs[i].dirty = true;
            app.command_line
                .push_output(crate::tf!("LTSCALE set to {v:.4}").as_ref());
        } else {
            app.command_line
                .push_rejection(crate::t!("LTSCALE: value must be positive.").as_ref());
        }
    } else {
        app.command_line
            .push_error(crate::t!("Usage: LTSCALE [value]").as_ref());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "LTSCALE ",
    start: start_ltscale_args,
});

fn start_pdmode_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let val_str = cmd.trim_start_matches("PDMODE").trim();
    if val_str.is_empty() {
        let v = app.tabs[i].scene.session.document.header.point_display_mode;
        app.command_line
            .push_output(crate::tf!("PDMODE = {v}").as_ref());
    } else if let Some(v) = whole_number(val_str).and_then(|v| i16::try_from(v).ok()) {
        app.push_undo_snapshot(i, "PDMODE");
        app.tabs[i].scene.session.document.header.point_display_mode = v;
        // Point glyphs are built at tessellation time — rebuild them.
        app.tabs[i].scene.invalidate_point_dependencies();
        app.tabs[i].dirty = true;
        app.command_line
            .push_output(crate::tf!("PDMODE set to {v}").as_ref());
    } else {
        app.command_line.push_error(
            crate::t!("Usage: PDMODE [value]  (0=dot 1=none 2=+ 3=x 4=tick; +32 circle, +64 square)").as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "PDMODE ",
    start: start_pdmode_args,
});

fn start_texteditmode_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let val_str = cmd.trim_start_matches("TEXTEDITMODE").trim().to_lowercase();
    if val_str.is_empty() {
        let v = if app.prefs.texteditmode { 1 } else { 0 };
        app.command_line
            .push_output(crate::tf!("TEXTEDITMODE = {v}").as_ref());
    } else if let Some(v) =
        crate::modules::annotate::textedit::parse_texteditmode(&val_str)
    {
        app.prefs.texteditmode = v;
        let n = if v { 1 } else { 0 };
        app.command_line
            .push_output(crate::tf!("TEXTEDITMODE set to {n}").as_ref());
    } else {
        app.command_line.push_rejection(
            crate::t!("Requires 0 OR 1 OR MULTIPLE OR SINGLE").as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "TEXTEDITMODE ",
    start: start_texteditmode_args,
});

fn start_isavebak_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    match cmd.trim_start_matches("ISAVEBAK").trim() {
        "" => {
            let v = if app.prefs.backup_on_save { 1 } else { 0 };
            app.command_line
                .push_output(crate::tf!("ISAVEBAK = {v}").as_ref());
        }
        "0" => {
            app.prefs.backup_on_save = false;
            app.persist_settings_if_changed();
            app.command_line
                .push_output(crate::t!("ISAVEBAK set to 0").as_ref());
        }
        "1" => {
            app.prefs.backup_on_save = true;
            app.persist_settings_if_changed();
            app.command_line
                .push_output(crate::t!("ISAVEBAK set to 1").as_ref());
        }
        _ => app
            .command_line
            .push_rejection(crate::t!("Requires 0 or 1").as_ref()),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ISAVEBAK ",
    start: start_isavebak_args,
});

fn start_fileassoc_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    match cmd.trim_start_matches("FILEASSOC").trim() {
        "" => {
            let v = if app.prefs.file_assoc_enabled { 1 } else { 0 };
            app.command_line
                .push_output(crate::tf!("FILEASSOC = {v}").as_ref());
        }
        "1" => {
            app.prefs.file_assoc_enabled = true;
            app.persist_settings_if_changed();
            match crate::io::file_association::register_as_handler() {
                Ok(()) => app.command_line.push_output(
                    crate::t!(
                        "FILEASSOC set to 1 — registered as a .dwg/.dxf/.bak handler"
                    )
                    .as_ref(),
                ),
                Err(e) => app.command_line.push_error(
                    crate::tf!("FILEASSOC: registration failed: {e}").as_ref(),
                ),
            }
        }
        "0" => {
            app.prefs.file_assoc_enabled = false;
            app.persist_settings_if_changed();
            match crate::io::file_association::unregister_handler() {
                Ok(()) => app.command_line.push_output(
                    crate::t!("FILEASSOC set to 0 — unregistered as a file handler")
                        .as_ref(),
                ),
                Err(e) => app.command_line.push_error(
                    crate::tf!("FILEASSOC: unregister failed: {e}").as_ref(),
                ),
            }
        }
        _ => app
            .command_line
            .push_rejection(crate::t!("Requires 0 or 1").as_ref()),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "FILEASSOC ",
    start: start_fileassoc_args,
});

fn start_savetime_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let arg = cmd.trim_start_matches("SAVETIME").trim();
    if arg.is_empty() {
        app.command_line
            .push_output(crate::tf!("SAVETIME = {}", app.prefs.savetime_min).as_ref());
        return Some(Task::none());
    }
    match whole_number(arg).and_then(|v| i32::try_from(v).ok()) {
        Some(v) if v >= 0 => {
            app.prefs.savetime_min = v;
            app.persist_settings_if_changed();
            let msg = if v == 0 {
                "SAVETIME set to 0 (autosave off)".to_string()
            } else {
                crate::tf!("SAVETIME set to {v} minute(s)").into_owned()
            };
            app.command_line.push_output(&msg);
        }
        _ => app.command_line.push_rejection(
            crate::t!("Requires a non-negative number of minutes (0 = off)").as_ref(),
        ),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SAVETIME ",
    start: start_savetime_args,
});

fn start_pdsize_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let val_str = cmd.trim_start_matches("PDSIZE").trim();
    if val_str.is_empty() {
        let v = app.tabs[i].scene.session.document.header.point_display_size;
        app.command_line
            .push_output(crate::tf!("PDSIZE = {v:.4}").as_ref());
    } else if let Ok(v) =
        crate::entities::entry::parse_entry(val_str, crate::entities::entry::LENGTH)
    {
        app.push_undo_snapshot(i, "PDSIZE");
        app.tabs[i].scene.session.document.header.point_display_size = v;
        app.tabs[i].scene.invalidate_point_dependencies();
        app.tabs[i].dirty = true;
        app.command_line
            .push_output(crate::tf!("PDSIZE set to {v:.4}").as_ref());
    } else {
        app.command_line.push_error(
            crate::t!("Usage: PDSIZE [value]  (>0 absolute size, <0 percent of viewport, 0 default)").as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "PDSIZE ",
    start: start_pdsize_args,
});

fn start_lwdisplay_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let val_str = cmd.trim_start_matches("LWDISPLAY").trim();
    let parsed: Result<Option<bool>, ()> = match val_str.to_ascii_uppercase().as_str() {
        "" => Ok(None),
        "ON" | "1" | "TRUE" => Ok(Some(true)),
        "OFF" | "0" | "FALSE" => Ok(Some(false)),
        _ => Err(()),
    };
    match parsed {
        Err(_) => app
            .command_line
            .push_error(crate::t!("Usage: LWDISPLAY [ON|OFF]").as_ref()),
        Ok(Some(v)) => {
            app.push_undo_snapshot(i, "LWDISPLAY");
            app.tabs[i].scene.session.document.header.lineweight_display = v;
            // No retessellate — the wire shader honours the flag via uniforms.
            app.tabs[i].dirty = true;
            app.command_line.push_output(
                crate::tf!("LWDISPLAY {}", if v { "ON" } else { "OFF" }).as_ref(),
            );
        }
        Ok(None) => {
            let v = app.tabs[i].scene.session.document.header.lineweight_display;
            app.command_line.push_output(
                crate::tf!("LWDISPLAY = {}", if v { "ON" } else { "OFF" }).as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "LWDISPLAY ",
    start: start_lwdisplay_args,
});

fn start_lweight_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::ui::window::attman_dialog::{lineweight_label, parse_lineweight};
    let value = cmd.trim_start_matches("LWEIGHT").trim();
    if value.is_empty() {
        let current = document::types::LineWeight::from_value(
            app.tabs[i].scene.session.document.header.current_line_weight,
        );
        app.command_line.push_output(
            crate::tf!("LWEIGHT = {}", lineweight_label(current)).as_ref(),
        );
    } else if let Some(lw) = parse_lineweight(value) {
        app.tabs[i].scene.session.document.header.current_line_weight = lw.value();
        app.tabs[i].dirty = true;
        app.ribbon.active_lineweight = Some(lw);
        app.refresh_properties();
        app.command_line.push_output(
            crate::tf!("LWEIGHT = {}", lineweight_label(lw)).as_ref(),
        );
    } else {
        app.command_line
            .push_error(crate::t!("LWEIGHT: invalid lineweight.").as_ref());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "LWEIGHT ",
    start: start_lweight_args,
});

fn start_celtscale_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let val_str = cmd.trim_start_matches("CELTSCALE").trim();
    if val_str.is_empty() {
        let v = app.tabs[i]
            .scene
            .session.document
            .header
            .current_entity_linetype_scale;
        app.command_line
            .push_output(crate::tf!("CELTSCALE = {v:.4}").as_ref());
    } else if let Ok(v) =
        crate::entities::entry::parse_entry(val_str, crate::entities::entry::EntryKind::Scalar)
    {
        if v > 0.0 {
            app.tabs[i]
                .scene
                .session.document
                .header
                .current_entity_linetype_scale = v;
            app.tabs[i].dirty = true;
            app.command_line
                .push_output(crate::tf!("CELTSCALE set to {v:.4}").as_ref());
        } else {
            app.command_line.push_rejection(
                crate::t!("CELTSCALE: value must be positive.").as_ref(),
            );
        }
    } else {
        app.command_line
            .push_error(crate::t!("Usage: CELTSCALE [value]").as_ref());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CELTSCALE ",
    start: start_celtscale_args,
});

fn start_cdimsty_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let name_arg = cmd.split_whitespace().skip(1).collect::<Vec<_>>().join(" ");
    if name_arg.is_empty() {
        let cur = &app.tabs[i].scene.session.document.header.current_dimstyle_name;
        app.command_line
            .push_output(crate::tf!("CDIMSTY = \"{cur}\"").as_ref());
    } else {
        let found = app.tabs[i]
            .scene
            .session.document
            .dim_styles
            .get(&name_arg)
            .map(|ds| (ds.handle, ds.name.clone()));
        if let Some((handle, name)) = found {
            // A DWG writes the current style by handle only.
            let header = &mut app.tabs[i].scene.session.document.header;
            header.current_dimstyle_handle = handle;
            header.current_dimstyle_name = name.clone();
            app.ribbon.active_dim_style = name;
            crate::scene::creation_style::sync_header_dim_vars(
                &mut app.tabs[i].scene.session.document,
            );
            app.tabs[i].dirty = true;
            app.command_line.push_output(
                crate::tf!("Active dim style set to \"{name_arg}\"").as_ref(),
            );
        } else {
            app.command_line.push_error(
                crate::tf!("CDIMSTY: dim style '{}' not found.", name_arg).as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CDIMSTY ",
    start: start_cdimsty_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DIMCURRENT ",
    start: start_cdimsty_args,
});

fn start_scriptcommands_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    // A user setting, deliberately outside the script's reach: it is refused by
    // the script command runner, so only the command line can change it.
    let arg = cmd.trim_start_matches("SCRIPTCOMMANDS").trim();
    match arg {
        "" => {}
        "1" | "ON" | "YES" => app.prefs.script_commands = true,
        "0" | "OFF" | "NO" => app.prefs.script_commands = false,
        _ => {
            app.command_line.push_error(
                crate::t!("SCRIPTCOMMANDS takes 1 (scripts may run commands) or 0 (they may not)")
                    .as_ref(),
            );
            return Some(Task::none());
        }
    }
    if !arg.is_empty() {
        app.persist_settings_if_changed();
    }
    let state = if app.prefs.script_commands { 1 } else { 0 };
    app.command_line
        .push_output(crate::tf!("SCRIPTCOMMANDS = {state}").as_ref());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SCRIPTCOMMANDS"],
    start_scriptcommands_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SCRIPTCOMMANDS ",
    start: start_scriptcommands_args,
});

fn start_purge_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use super::purge::{self as pk, KINDS};
    let sub = cmd
        .split_whitespace()
        .nth(1)
        .unwrap_or("ALL")
        .to_uppercase();
    // An optional third word limits the purge to matching names
    // (`PURGE LAYERS A*,TMP`).
    let pattern = cmd.split_whitespace().nth(2).unwrap_or("*");
    let wanted = |name: &str| {
        pattern == "*"
            || pattern
                .split(',')
                .any(|p| crate::io::xref_model::wildcard_match(name, p.trim()))
    };
    // The Purge dialog's choice, when it runs the command.
    let only = app.dialogs.purge_only.take();
    let chosen =
        |kind: usize, name: &str| only.as_ref().is_none_or(|o| o.allows(kind, name));
    if matches!(sub.as_str(), "ORPHANED" | "O") {
        return Some(purge_orphaned(app, command_text, i));
    }
    let mut kinds = [false; KINDS];
    match sub.as_str() {
        // ALL takes every named kind; geometry only when asked
        // for, or by the dialog that lists it.
        "ALL" | "A" => kinds[..pk::ZERO_LENGTH].fill(true),
        "DIALOG" => kinds = [true; KINDS],
        "LAYERS" | "LAYER" | "LA" => kinds[pk::LAYERS] = true,
        "TEXTSTYLES" | "STYLES" | "ST" => kinds[pk::TEXT_STYLES] = true,
        "LINETYPES" | "LTYPES" | "LT" => kinds[pk::LINETYPES] = true,
        "BLOCKS" | "BLOCK" | "B" => kinds[pk::BLOCKS] = true,
        "DIMSTYLES" | "D" => kinds[pk::DIM_STYLES] = true,
        "MLEADERSTYLES" | "ML" => kinds[pk::MLEADER_STYLES] = true,
        "TABLESTYLES" | "T" => kinds[pk::TABLE_STYLES] = true,
        "MLINESTYLES" | "M" => kinds[pk::MLINE_STYLES] = true,
        "GROUPS" | "G" => kinds[pk::GROUPS] = true,
        "MATERIALS" | "MA" => kinds[pk::MATERIALS] = true,
        "REGAPPS" | "R" => kinds[pk::REGAPPS] = true,
        "ZEROLENGTH" | "Z" => kinds[pk::ZERO_LENGTH] = true,
        "EMPTYTEXT" | "E" => kinds[pk::EMPTY_TEXT] = true,
        _ => {
            app.command_line.push_error(&crate::tr!(
                "purge-dialog",
                "unknown-type",
                kind = sub.as_str()
            ));
            return Some(Task::none());
        }
    }

    // Purging a block frees whatever only its members referenced
    // (nested blocks, layers, linetypes, styles), so those become
    // purgeable on the next pass — repeat until a pass removes
    // nothing, so one PURGE does what re-running it used to.
    let mut removed = [0usize; KINDS];
    let mut snapshot_pushed = false;
    // Keep APPID positions through filtering. This avoids cloning all names
    // and lets two records with the same display name be checked separately.
    let mut named_kinds = kinds;
    named_kinds[pk::REGAPPS] = false;
    loop {
        let open_edits: Vec<document::Handle> = app.tabs[i]
            .block_edits
            .iter()
            .map(|session| session.br_handle)
            .collect();
        let doc = &app.tabs[i].scene.session.document;
        let regapps: Vec<_> = if kinds[pk::REGAPPS] {
            pk::regapp_candidates(doc)
                .filter(|(_, name)| wanted(name) && chosen(pk::REGAPPS, name))
                .map(|(index, _)| index)
                .collect()
        } else {
            Vec::new()
        };
        let mut lists = pk::purge_pass(
            doc,
            &open_edits,
            named_kinds,
            &app.tabs[i].active_mleader_style,
        );
        for (kind, list) in lists.iter_mut().enumerate() {
            list.retain(|n| wanted(n) && chosen(kind, n));
        }
        if regapps.is_empty() && lists.iter().all(Vec::is_empty) {
            break;
        }
        // Snapshot the pre-purge document once, before the first
        // removal, so a single UNDO restores everything.
        if !snapshot_pushed {
            app.push_undo_snapshot(i, "Purge");
            snapshot_pushed = true;
        }

        // Count what actually went: an entry that cannot be
        // removed would otherwise be listed again on every pass
        // and never let the loop end.
        let mut gone = [0usize; KINDS];
        for (kind, list) in lists.iter().enumerate() {
            let scene = &mut app.tabs[i].scene;
            gone[kind] = match kind {
                // The service erases the definitions, their
                // members, both delimiters and any stale
                // draw-order table, as a delete does, all in one
                // pass.
                pk::BLOCKS => crate::scene::block_service::erase_unreferenced(scene, list),
                pk::REGAPPS => pk::remove_regapps(&mut scene.session.document, &regapps),
                pk::ZERO_LENGTH | pk::EMPTY_TEXT => {
                    let handles: Vec<document::Handle> =
                        list.iter().filter_map(|n| pk::item_handle(n)).collect();
                    scene.erase_entities(&handles);
                    handles
                        .iter()
                        .filter(|h| scene.session.document.get_entity(**h).is_none())
                        .count()
                }
                _ => {
                    let doc = &mut scene.session.document;
                    list.iter()
                        .filter(|n| match kind {
                            pk::LAYERS => doc.layers.remove(n).is_some(),
                            pk::TEXT_STYLES => doc.text_styles.remove(n).is_some(),
                            pk::LINETYPES => doc.line_types.remove(n).is_some(),
                            pk::GROUPS | pk::MATERIALS => {
                                let handle =
                                    doc.objects.values().find_map(|o| match o {
                                        document::objects::ObjectType::Group(g)
                                            if kind == pk::GROUPS && g.name == **n =>
                                        {
                                            Some(g.handle)
                                        }
                                        document::objects::ObjectType::Material(m)
                                            if kind == pk::MATERIALS
                                                && m.name == **n =>
                                        {
                                            Some(m.handle)
                                        }
                                        _ => None,
                                    });
                                handle.is_some_and(|h| {
                                    crate::app::style_ops::remove_object(doc, h)
                                })
                            }
                            _ => pk::style_kind(kind).is_some_and(|style| {
                                crate::app::style_ops::remove_style(doc, style, n)
                            }),
                        })
                        .count()
                }
            };
        }
        for (total, n) in removed.iter_mut().zip(gone) {
            *total += n;
        }
        if gone.iter().sum::<usize>() == 0 {
            break;
        }
    }
    if removed[pk::GROUPS] > 0 {
        app.tabs[i].scene.bump_groups_epoch();
    }

    // Remove draw-order tables whose owning blocks are gone.
    let mut n_sortents = 0usize;
    if kinds[pk::BLOCKS] {
        let live_blocks: rustc_hash::FxHashSet<document::Handle> = app.tabs[i]
            .scene
            .session.document
            .block_records
            .iter()
            .map(|br| br.handle)
            .collect();
        let orphans: Vec<document::Handle> = app.tabs[i]
            .scene
            .session.document
            .objects
            .iter()
            .filter_map(|(h, o)| match o {
                document::objects::ObjectType::SortEntitiesTable(s)
                    if !live_blocks.contains(&s.block_owner_handle) =>
                {
                    Some(*h)
                }
                _ => None,
            })
            .collect();
        if !orphans.is_empty() {
            if !snapshot_pushed {
                app.push_undo_snapshot(i, "Purge");
            }
            for h in &orphans {
                app.tabs[i].scene.session.document.objects.remove(h);
            }
            n_sortents = orphans.len();
        }
    }

    let purged: usize = removed.iter().sum();
    if purged > 0 || n_sortents > 0 {
        app.tabs[i].dirty = true;
        // Rebuild the layer/style/linetype panel and the ribbon's
        // style lists so the removed definitions disappear.
        app.refresh_layer_panel();
        app.sync_ribbon_styles();
        // Per-kind breakdown so the user sees exactly what went.
        let mut parts: Vec<String> = crate::ui::window::purge::ORDER
            .iter()
            .filter(|kind| removed[**kind] > 0)
            .map(|kind| {
                format!(
                    "{}: {}",
                    crate::ui::window::purge::kind_label(*kind),
                    removed[*kind]
                )
            })
            .collect();
        if n_sortents > 0 {
            parts.push(
                crate::tf!("{n_sortents} stale draw-order table(s)").into_owned(),
            );
        }
        app.command_line.push_output(
            crate::tf!(
                "PURGE: {} item(s) removed — {}.",
                purged + n_sortents,
                parts.join(", ")
            )
            .as_ref(),
        );
    } else {
        app.command_line
            .push_output(crate::t!("PURGE: nothing to purge.").as_ref());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "PURGE ",
    start: start_purge_args,
});

/// PURGE ORPHANED: extension dictionaries whose owner no longer exists (the
/// object they described was erased, e.g. GIS object data left behind by Map
/// exports), with everything they own. Only dictionaries the audit reports
/// with a dangling owner start a removal, so data still attached to a live
/// object, a table record or a table control stays.
fn purge_orphaned(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Task<Message> {
    use document::objects::ObjectType;
    use document::{AuditIssueCode, AuditLocation, Handle};
    let doc = &app.tabs[i].scene.session.document;
    let before = doc.objects.len();
    let report = doc.audit();
    let mut roots: Vec<Handle> = report
        .issues
        .iter()
        .filter_map(|issue| match (&issue.code, &issue.location) {
            (AuditIssueCode::DanglingReference, AuditLocation::Reference { owner: object, target })
                if doc.object_owner(*object) == Some(*target)
                    && matches!(doc.objects.get(object), Some(ObjectType::Dictionary(_))) =>
            {
                Some(*object)
            }
            _ => None,
        })
        .collect();
    roots.sort_unstable();
    roots.dedup();
    // Everything a removed object owns goes with it.
    let mut children: rustc_hash::FxHashMap<Handle, Vec<Handle>> = rustc_hash::FxHashMap::default();
    for handle in doc.objects.keys() {
        if let Some(owner) = doc.object_owner(*handle) {
            children.entry(owner).or_default().push(*handle);
        }
    }
    let mut gone: rustc_hash::FxHashSet<Handle> = rustc_hash::FxHashSet::default();
    let mut stack = roots.clone();
    while let Some(handle) = stack.pop() {
        if !gone.insert(handle) {
            continue;
        }
        if let Some(owned) = children.get(&handle) {
            stack.extend(owned.iter().copied());
        }
    }
    if gone.is_empty() {
        app.command_line
            .push_output(crate::t!("PURGE: nothing to purge.").as_ref());
        return app.finish_dispatch(command_text);
    }
    app.push_undo_snapshot(i, "Purge");
    let doc = &mut app.tabs[i].scene.session.document;
    doc.objects.retain(|handle, _| !gone.contains(handle));
    // A surviving dictionary must not keep an entry to what went.
    for object in doc.objects.values_mut() {
        match object {
            ObjectType::Dictionary(dictionary) => {
                dictionary.entries.retain(|(_, target)| !gone.contains(target));
            }
            ObjectType::DictionaryWithDefault(dictionary) => {
                dictionary.entries.retain(|(_, target)| !gone.contains(target));
            }
            _ => {}
        }
    }
    let removed = before - doc.objects.len();
    app.tabs[i].dirty = true;
    app.tabs[i].scene.rebuild_derived_caches();
    app.command_line.push_output(
        crate::tf!("PURGE: {} item(s) removed — {}.", removed, crate::t!("Orphaned")).as_ref(),
    );
    app.finish_dispatch(command_text)
}

fn start_overkill_apply_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let value = command_text;
    let cmd = command_text;
    use document::objects::ObjectType;
    let values: Vec<_> = value.split_whitespace().skip(1).collect();
    if values.len() != 6 {
        return Some(app.finish_dispatch(cmd));
    }
    let settings = crate::modules::draw::modify::overkill::Settings {
        tolerance: values[0].parse::<f64>().unwrap_or(1e-6),
        ignore: values[1].parse::<u16>().unwrap_or(0),
        optimize: values[2] == "1",
        overlap: values[3] == "1",
        end_to_end: values[4] == "1",
        associativity: values[5] == "1",
    };
    let scene = &app.tabs[i].scene;
    // Reactors that are groups only record membership; any other
    // live reactor (dimension association, hatch boundary, ...)
    // makes the object associative.
    let associative = |e: &document::EntityType| {
        e.common().reactors.iter().any(|r| {
            scene.session.document.get_entity(*r).is_some()
                || scene
                    .session.document
                    .objects
                    .get(r)
                    .is_some_and(|o| !matches!(o, ObjectType::Group(_)))
        })
    };
    let selected = scene.selected_entities();
    let found = selected.len();
    let mut candidates: Vec<_> = selected
        .into_iter()
        .filter(|(h, e)| {
            !scene.is_layer_locked(*h) && !(settings.associativity && associative(e))
        })
        .map(|(h, e)| (h, e.clone()))
        .collect();
    let (changed, removed) =
        crate::modules::draw::modify::overkill::run(&mut candidates, &settings);
    if !changed.is_empty() || !removed.is_empty() {
        app.push_undo_snapshot(i, "OVERKILL");
        let mut changes = Vec::new();
        for (handle, entity) in candidates {
            if !changed.contains(&handle) {
                continue;
            }
            if let Some(target) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
                *target = entity;
                changes.push((handle, crate::scene::ChangeKind::Modified));
            }
        }
        app.tabs[i].scene.bump_entities(&changes);
        let mut handles: Vec<_> = removed.iter().copied().collect();
        handles.sort_by_key(|handle| handle.value());
        app.tabs[i].scene.erase_entities(&handles);
        app.tabs[i].dirty = true;
        app.refresh_properties();
        app.command_line.push_output(
            crate::tf!(
                "OVERKILL: {} object(s) checked, {} removed, {} modified.",
                found,
                removed.len(),
                changed.len()
            )
            .as_ref(),
        );
    } else {
        app.command_line.push_output(
            crate::tf!(
                "OVERKILL: {} object(s) checked, no duplicates found.",
                found
            )
            .as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "OVERKILL_APPLY ",
    start: start_overkill_apply_args,
});

/// COLOR <ByLayer|ByBlock|1-255|name> — the colour applied to new
/// objects (CECOLOR). Bare COLOR reports the current value.
fn start_color(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::ValuePromptCommand;
    let c = ValuePromptCommand::new(
        "COLOR",
        "COLOR  new object colour  [ByLayer / ByBlock / 1-255 / red / yellow / green / cyan / blue / magenta / white]:",
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["COLOR", "COLOUR", "CECOLOR", "DDCOLOR"],
    start_color
));

/// A bare LINETYPE in a script keeps its prompts.
fn start_linetype_prompt(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::KeywordCommand;
    let c = KeywordCommand::new(
        "LINETYPE",
        "LINETYPE  [List / Set / Load]:",
        vec![
            ("List", "LIST", None),
            ("Load", "LOAD", None),
            (
                "Set",
                "SET",
                Some("LINETYPE SET  linetype name (ByLayer / ByBlock / …):"),
            ),
        ],
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LINETYPE PROMPT"],
    start_linetype_prompt
));

/// ── CHPROP — change entity properties from command line ───────
fn start_chprop(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::SelectThenKeywordCommand;
    let has_sel = !app.tabs[i].scene.selected_entities().is_empty();
    let c = SelectThenKeywordCommand::new(
        "CHPROP",
        "CHPROP  property  [Layer / Color / Linetype / LtScale / LWeight / Transparency / Thickness / Material]:",
        CHPROP_OPTIONS.to_vec(),
        has_sel,
    )
    .with_aliases(&CHPROP_ALIASES);
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CHPROP"],
    start_chprop
));

fn start_setbylayer_2(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let command = crate::modules::draw::modify::setbylayer::SetByLayerCommand::new(
        app.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
    );
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SETBYLAYER"],
    start_setbylayer_2
));

/// ── FINDNONPURGEABLE — list named objects still in use ───────
/// Every named item PURGE would not offer, by kind, so it is clear
/// why PURGE leaves them behind. Read-only; PURGE's own pass
/// decides, so the two always agree.
fn start_findnonpurgeable(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use super::purge::{self as pk, KINDS};
    let doc = &app.tabs[i].scene.session.document;
    let open_edits: Vec<document::Handle> = app.tabs[i]
        .block_edits
        .iter()
        .map(|s| s.br_handle)
        .collect();
    let mut kinds = [false; KINDS];
    kinds[..pk::ZERO_LENGTH].fill(true);
    let purgeable =
        pk::purge_pass(doc, &open_edits, kinds, &app.tabs[i].active_mleader_style);
    let objects = |pick: fn(&document::objects::ObjectType) -> Option<&str>| {
        doc.objects
            .values()
            .filter_map(pick)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    use document::objects::ObjectType as O;
    let mut lines = Vec::new();
    for kind in crate::ui::window::purge::ORDER {
        let names: Vec<String> = match kind {
            pk::LAYERS => doc.layers.iter().map(|l| l.name.clone()).collect(),
            pk::TEXT_STYLES => doc
                .text_styles
                .iter()
                .filter(|s| !s.name.is_empty() && !s.is_shape_file)
                .map(|s| s.name.clone())
                .collect(),
            pk::LINETYPES => doc.line_types.iter().map(|l| l.name.clone()).collect(),
            pk::BLOCKS => doc
                .block_records
                .iter()
                .filter(|b| !b.name.starts_with('*'))
                .map(|b| b.name.clone())
                .collect(),
            pk::DIM_STYLES => doc.dim_styles.iter().map(|d| d.name.clone()).collect(),
            pk::MLEADER_STYLES => objects(|o| match o {
                O::MultiLeaderStyle(s) => Some(&s.name),
                _ => None,
            }),
            pk::TABLE_STYLES => objects(|o| match o {
                O::TableStyle(s) => Some(&s.name),
                _ => None,
            }),
            pk::MLINE_STYLES => objects(|o| match o {
                O::MLineStyle(s) => Some(&s.name),
                _ => None,
            }),
            pk::MATERIALS => objects(|o| match o {
                O::Material(m) => Some(&m.name),
                _ => None,
            }),
            // Groups with members are not purge candidates at all.
            _ => continue,
        };
        let mut kept: Vec<String> = names
            .into_iter()
            .filter(|n| !purgeable[kind].contains(n))
            .collect();
        kept.sort_by_key(|n| n.to_lowercase());
        if !kept.is_empty() {
            lines.push(format!(
                "  {}: {}",
                crate::ui::window::purge::kind_label(kind),
                kept.join(", ")
            ));
        }
    }
    app.command_line.push_output(
        crate::t!("FINDNONPURGEABLE: named objects in use (not purgeable):").as_ref(),
    );
    for line in lines {
        app.command_line.push_output(&line);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FINDNONPURGEABLE"],
    start_findnonpurgeable
));

/// ── AUDIT — report drawing-database integrity issues ─────────
/// Read-only scan: flags entities on undefined layers and block
/// references to undefined block definitions. Reports only; it does
/// not auto-repair (so it can never make the drawing worse).
/// COMPARE — overlay what differs from another drawing. Bare picks
/// the drawing; with a path it compares at once.
fn start_compare(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::perform(
        async {
            crate::sys::file_dialog()
                .set_title(crate::t!("Compare with drawing").as_ref())
                .add_filter(crate::t!("Drawing").as_ref(), &["dwg", "dxf"])
                .pick_file()
                .await
                .map(|handle| crate::sys::handle_path(&handle))
        },
        |path| match path {
            Some(path) => Message::Command(format!("COMPARE {}", path.display())),
            None => Message::Noop,
        },
    ))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["COMPARE"],
    start_compare
));

/// ── System variable getters/setters ──────────────────────────────────
/// CLAYER [name]    — get or set current layer
/// TEXTSTYLE [name] — already handled above under STYLE SET
/// DIMSTYLE [name]  — get or set active dim style
/// LTSCALE [val]    — global linetype scale
fn start_clayer(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::ValuePromptCommand;
    let c = ValuePromptCommand::new("CLAYER", "CLAYER  new current layer name:");
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CLAYER"],
    start_clayer
));

fn start_ltscale(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::ValuePromptCommand;

    let current = app.tabs[i].scene.session.document.header.linetype_scale;

    app.command_line
        .push_output(crate::tf!("LTSCALE = {current:.4}").as_ref());

    let c = ValuePromptCommand::new("LTSCALE", "LTSCALE  new global line-type scale:");

    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LTSCALE"],
    start_ltscale
));

fn start_pdmode(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::ValuePromptCommand;
    let c = ValuePromptCommand::new(
        "PDMODE",
        "PDMODE  new value [0=dot 1=none 2=+ 3=x 4=tick; +32 circle +64 square]:",
    );
    let v = app.tabs[i].scene.session.document.header.point_display_mode;
    app.command_line.push_output(crate::tf!("PDMODE = {v}").as_ref());
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PDMODE"],
    start_pdmode
));

fn start_linetype_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let raw_rest = cmd.split_once(' ').map(|(_, r)| r.trim()).unwrap_or("");
    let parts = dash::split_quoted(raw_rest);
    let sub = parts.first().map(|s| s.to_uppercase()).unwrap_or_default();
    match sub.as_str() {
        "DIALOG" | "UI" => {
            return Some(
                app.on_linetype_message(crate::ui::style::linetype::LinetypeMsg::Open),
            );
        }
        // Load the definitions of a `.lin` file (#1588).
        "LOAD" | "L" => {
            return Some(Task::perform(
                crate::io::pick_linetype_file(),
                |v0| Message::Linetype(LinetypeMsg::Loaded(v0)),
            ));
        }
        "" | "LIST" | "?" => {
            let ltypes: Vec<String> = app.tabs[i]
                .scene
                .session.document
                .line_types
                .iter()
                .map(|lt| format!("{} ({})", lt.name, lt.description))
                .collect();
            if ltypes.is_empty() {
                app.command_line
                    .push_output(crate::t!("No linetypes defined.").as_ref());
            } else {
                app.command_line.push_output(
                    crate::tf!("Linetypes: {}", ltypes.join(", ")).as_ref(),
                );
            }
        }
        // Set the current linetype applied to newly drawn entities.
        "SET" | "CURRENT" | "S" => {
            let name = parts.get(1).map(String::as_str).unwrap_or("");
            if name.is_empty() {
                app.command_line.push_error(
                    crate::t!("Usage: LINETYPE SET <name | ByLayer | ByBlock>")
                        .as_ref(),
                );
            } else {
                let canon = if name.eq_ignore_ascii_case("BYLAYER") {
                    Some(("ByLayer".to_string(), document::types::Handle::NULL))
                } else if name.eq_ignore_ascii_case("BYBLOCK") {
                    Some(("ByBlock".to_string(), document::types::Handle::NULL))
                } else {
                    // A catalog linetype loads on first use.
                    crate::io::linetypes::ensure_catalog_linetype(
                        &mut app.tabs[i].scene.session.document,
                        name,
                    );
                    app.tabs[i]
                        .scene
                        .session.document
                        .line_types
                        .iter()
                        .find(|lt| lt.name.eq_ignore_ascii_case(name))
                        .map(|lt| (lt.name.clone(), lt.handle))
                };
                match canon {
                    Some((nm, handle)) => {
                        app.push_undo_snapshot(i, "LINETYPE");
                        let h = &mut app.tabs[i].scene.session.document.header;
                        h.current_linetype_name = nm.clone();
                        h.current_linetype_handle = handle;
                        app.tabs[i].dirty = true;
                        // New objects take the ribbon's linetype.
                        app.sync_ribbon_from_selection();
                        app.command_line.push_output(
                            crate::tf!("Current linetype set to {nm}.").as_ref(),
                        );
                    }
                    None => {
                        app.command_line.push_error(crate::tf!(
                            "LINETYPE: \"{name}\" is not loaded. Use LINETYPE LIST to see available linetypes."
                        ).as_ref());
                    }
                }
            }
        }
        _ => {
            app.command_line
                .push_error(crate::t!("Usage: LINETYPE LIST | SET <name>").as_ref());
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "LINETYPE ",
    start: start_linetype_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "LT ",
    start: start_linetype_args,
});

/// ── LINETYPE management ───────────────────────────────────────
fn start_linetype(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(
        app.on_linetype_message(crate::ui::style::linetype::LinetypeMsg::Open),
    )
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LINETYPE", "LT"],
    start_linetype
));

fn start_cetransparency(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.dispatch_system_variable("SETVAR CETRANSPARENCY", i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CETRANSPARENCY"],
    start_cetransparency
));

fn start_frames0(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.dispatch_system_variable("SETVAR FRAME 0", i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FRAMES0"],
    start_frames0
));

fn start_frames1(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.dispatch_system_variable("SETVAR FRAME 1", i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FRAMES1"],
    start_frames1
));

fn start_frames2(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.dispatch_system_variable("SETVAR FRAME 2", i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FRAMES2"],
    start_frames2
));

/// The mixed state is shown, never chosen.
fn start_frames3(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FRAMES3"],
    start_frames3
));

fn start_uosnap0(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.dispatch_system_variable("SETVAR UOSNAP 0", i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["UOSNAP0"],
    start_uosnap0
));

fn start_uosnap1(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.dispatch_system_variable("SETVAR UOSNAP 1", i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["UOSNAP1"],
    start_uosnap1
));

/// ── PURGE unused definitions ──────────────────────────────────
/// Bare PURGE opens the Purge dialog (-PURGE asks on the command
/// line); PURGE <sub> (typed or scripted) runs directly.
fn start_purge(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_purge_dialog();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PURGE"],
    start_purge
));

/// ── RENAME table entries ──────────────────────────────────────
/// Bare RENAME prompts step by step (type → old → new); the argument
/// form below both handles a fully-typed line and is the target the
/// stepped front-end dispatches to.
fn start_rename(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_rename_dialog();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["RENAME"],
    start_rename
));

/// BYLAYER is an immediate shortcut (sets ByLayer without prompting);
/// the `<name> <value>` forms and the bare-Enter getter route here too.
fn start_color_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use document::types::Color;
    let describe = |c: &Color| match c {
        Color::ByLayer => "ByLayer".to_string(),
        Color::ByBlock => "ByBlock".to_string(),
        // 1-7 by their (translated) names, the rest by number.
        Color::Index(n @ 1..=7) => crate::t!(
            crate::ui::window::attman_dialog::COLORS[*n as usize + 1]
        )
        .into_owned(),
        Color::Index(n) => n.to_string(),
        _ => "(custom)".to_string(),
    };
    let arg = if cmd == "BYLAYER" {
        "BYLAYER".to_string()
    } else {
        cmd.split_whitespace().nth(1).unwrap_or("").to_uppercase()
    };
    let color = match arg.as_str() {
        "" => {
            let c = app.tabs[i].scene.session.document.header.current_entity_color;
            app.command_line.push_output(
                crate::tf!("Current object colour: {}", describe(&c)).as_ref(),
            );
            return Some(Task::none());
        }
        other => command_color(other),
    };
    match color {
        Some(c) => {
            app.tabs[i].scene.session.document.header.current_entity_color = c;
            app.ribbon.active_color = Some(c);
            app.tabs[i].dirty = true;
            app.command_line.push_output(
                crate::tf!("Object colour set to {}.", describe(&c)).as_ref(),
            );
        }
        None => {
            app.command_line.push_error(
                crate::t!("Usage: COLOR <ByLayer|ByBlock|1-255|red|yellow|green|cyan|blue|magenta|white>").as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BYLAYER"],
    start_color_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "COLOR ",
    start: start_color_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "COLOUR ",
    start: start_color_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CECOLOR ",
    start: start_color_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DDCOLOR ",
    start: start_color_args,
});

fn start_ddptype_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.begin_point_style_dialog();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DDPTYPE", "PTYPE"],
    start_ddptype_args
));

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 420,
    dispatch: |app, cmd, i| app.dispatch_system_variable(cmd, i),
});

#[cfg(test)]
mod tests {
    use crate::ui::messages::StatusBarMsg;
    use crate::ui::messages::GripMsg;
    use crate::ui::messages::SelectionMsg;
    use crate::app::OpenCADStudio;

    fn fresh_app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    /// Through the messages the command line sends when the user presses Enter.
    fn typed(app: &mut OpenCADStudio, line: &str) {
        let _ = app.update(crate::app::Message::CommandInput(line.to_string()));
        let _ = app.update(crate::app::Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    }

    /// Bare `SNAPANG` takes a typed angle, or the direction of two points as
    /// an angle prompt does in other CAD programs; Enter keeps the angle.
    #[test]
    fn snapang_takes_a_typed_angle_or_two_points() {
        let mut app = fresh_app();
        let i = app.active_tab;

        typed(&mut app, "SNAPANG");
        assert_eq!(app.tabs[i].active_cmd.as_ref().unwrap().name(), "SNAPANG");
        typed(&mut app, "30");
        assert_eq!(app.prefs.snap_angle_deg, 30.0);
        assert!(app.tabs[i].active_cmd.is_none());

        // Two points: the second one relative to the first.
        typed(&mut app, "SNAPANG");
        typed(&mut app, "100,100");
        assert!(
            app.tabs[i].active_cmd.is_some(),
            "waits for the second point"
        );
        typed(&mut app, "@10<135");
        assert!(
            (app.prefs.snap_angle_deg - 135.0).abs() < 1e-3,
            "{}",
            app.prefs.snap_angle_deg
        );
        assert!(app.tabs[i].active_cmd.is_none());

        // Enter keeps it, and so does text that is neither.
        typed(&mut app, "SNAPANG");
        typed(&mut app, "ABC");
        assert!(app.tabs[i].active_cmd.is_some(), "asks again");
        typed(&mut app, "");
        assert!(app.tabs[i].active_cmd.is_none());
        assert!((app.prefs.snap_angle_deg - 135.0).abs() < 1e-3);

        // One line, as a script or the automation feeder sends it.
        let _ = app.run_command_line("SNAPANG 0,0 0,10");
        assert!(
            (app.prefs.snap_angle_deg - 90.0).abs() < 1e-3,
            "{}",
            app.prefs.snap_angle_deg
        );
        let _ = app.run_command_line("SNAPANG 15");
        assert_eq!(app.prefs.snap_angle_deg, 15.0);
    }

    /// `SETVAR ZOOMFACTOR` is the system variable, so it keeps the range
    /// the variable has — the Options window is where a wheel faster than
    /// that is set, and a value set there is still what the variable
    /// reports.
    #[test]
    fn setvar_zoomfactor_keeps_the_range_of_the_system_variable() {
        let mut app = fresh_app();

        let _ = app.run_command_line("SETVAR ZOOMFACTOR 200");
        assert_eq!(app.prefs.zoom_factor, 200);

        let _ = app.run_command_line("SETVAR ZOOMFACTOR 201");
        assert_eq!(
            app.prefs.zoom_factor, 200,
            "201 is not a value the variable takes"
        );

        let _ = app.run_command_line("SETVAR ZOOMFACTOR 2");
        assert_eq!(app.prefs.zoom_factor, 200, "and neither is 2");

        // What the Options field reached is still reported here.
        let _ = app.update(crate::app::Message::Options(crate::ui::window::options::OptionsMsg::ZoomFactorInputChanged("150".into())));
        assert_eq!(app.prefs.zoom_factor, 150);
        let _ = app.run_command_line("SETVAR ZOOMFACTOR 60");
        assert_eq!(app.prefs.zoom_factor, 60);
    }

    /// `SETVAR ISOLINES` stored any parseable `i16` verbatim. The header
    /// value is the per-face isolate count handed to the tessellation
    /// kernel (which loops `0..count`), so `ISOLINES 32767` made every
    /// rebuild and per-cursor preview allocate without bound. The stored
    /// value must stay inside the range the app's own UI can ask for
    /// (the Options slider is 0..=64).
    #[test]
    fn setvar_isolines_stays_within_the_renderable_range() {
        let mut app = fresh_app();
        let i = app.active_tab;

        let _ = app.run_command_line("SETVAR ISOLINES 32767");
        assert_eq!(app.tabs[i].scene.session.document.header.isolines, 64);

        let _ = app.run_command_line("SETVAR ISOLINES 8");
        assert_eq!(app.tabs[i].scene.session.document.header.isolines, 8);

        let _ = app.run_command_line("SETVAR ISOLINES -3");
        assert_eq!(app.tabs[i].scene.session.document.header.isolines, 0);
    }

    /// `SETVAR LUPREC` / `AUPREC` stored any parseable `i16` verbatim. The
    /// units dialog only ever offers 0-8 places, and the formatters read the
    /// header on every properties/annotation call, so an unclamped value
    /// (positive or negative) fed unbounded strings into those hot paths.
    #[test]
    fn setvar_precision_stays_within_the_range_the_units_dialog_offers() {
        let mut app = fresh_app();
        let i = app.active_tab;

        let _ = app.run_command_line("SETVAR LUPREC 30000");
        assert_eq!(app.tabs[i].scene.session.document.header.linear_unit_precision, 8);

        let _ = app.run_command_line("SETVAR AUPREC 30000");
        assert_eq!(app.tabs[i].scene.session.document.header.angular_unit_precision, 8);

        let _ = app.run_command_line("SETVAR LUPREC -3");
        assert_eq!(app.tabs[i].scene.session.document.header.linear_unit_precision, 0);

        let _ = app.run_command_line("SETVAR LUPREC 5");
        assert_eq!(app.tabs[i].scene.session.document.header.linear_unit_precision, 5);
    }

    #[test]
    fn selection_commands_gather_instead_of_using_the_whole_drawing() {
        for command in ["SETBYLAYER", "OVERKILL"] {
            let mut app = fresh_app();
            let _ = app.run_command_line(command);
            assert!(
                app.tabs[app.active_tab]
                    .active_cmd
                    .as_ref()
                    .is_some_and(|active| active.selection_gathering().map_or(false, |cap| cap.is_selection_gathering())),
                "{command} should gather an explicit selection"
            );
        }
    }

    #[test]
    fn cad_selection_and_model_space_sysvars() {
        let mut app = fresh_app();

        // SELECTIONAREA toggle
        let _ = app.run_command_line("SETVAR SELECTIONAREA 0");
        assert!(!app.theme.model_space.selection_area);
        let _ = app.run_command_line("SELECTIONAREA 1");
        assert!(app.theme.model_space.selection_area);

        // SELECTIONAREAOPACITY
        let _ = app.run_command_line("SETVAR SELECTIONAREAOPACITY 45");
        assert_eq!(app.theme.model_space.selection_opacity, 45);
        let _ = app.run_command_line("SELECTIONAREAOPACITY 80");
        assert_eq!(app.theme.model_space.selection_opacity, 80);

        // SELECTIONEFFECT
        let _ = app.run_command_line("SETVAR SELECTIONEFFECT 0");
        assert!(!app.theme.model_space.selection_effect);
        assert!(!app.tabs[app.active_tab].scene.display_settings.selection_effect);
        let _ = app.run_command_line("SELECTIONEFFECT 1");
        assert!(app.theme.model_space.selection_effect);
        assert!(app.tabs[app.active_tab].scene.display_settings.selection_effect);

        // SELECTIONEFFECTCOLOR
        let _ = app.run_command_line("SETVAR SELECTIONEFFECTCOLOR 4");
        assert_eq!(app.theme.model_space.selection_highlight_color, 4);
        assert_eq!(
            app.tabs[app.active_tab].scene.display_settings.selection_color,
            app.theme.model_space.resolve_selection_color()
        );

        // WINDOWSAREACOLOR & CROSSINGAREACOLOR
        let _ = app.run_command_line("SETVAR WINDOWSAREACOLOR 5");
        assert_eq!(app.theme.model_space.selection_window_color, 5);
        let _ = app.run_command_line("WINDOWSAREACOLOR 1");
        assert_eq!(app.theme.model_space.selection_window_color, 1);

        let _ = app.run_command_line("SETVAR CROSSINGAREACOLOR 3");
        assert_eq!(app.theme.model_space.selection_crossing_color, 3);
        let _ = app.run_command_line("CROSSINGAREACOLOR 2");
        assert_eq!(app.theme.model_space.selection_crossing_color, 2);

        // SELECTIONPREVIEW
        let _ = app.run_command_line("SETVAR SELECTIONPREVIEW 2");
        assert_eq!(app.theme.model_space.selection_preview, 2);

        let _ = app.run_command_line("SETVAR GRIPOBJLIMIT 0");
        assert_eq!(app.prefs.grip_object_limit, 0);
        let _ = app.run_command_line("GRIPOBJLIMIT 32767");
        assert_eq!(app.prefs.grip_object_limit, 32767);
        let _ = app.run_command_line("GRIPOBJLIMIT 32768");
        assert_eq!(app.prefs.grip_object_limit, 32767);
    }

    #[test]
    fn background_command_modes() {
        let mut app = fresh_app();
        let i = app.active_tab;

        // BACKGROUND CLASSIC
        let _ = app.run_command_line("BACKGROUND CLASSIC");
        assert_eq!(
            app.theme.model_space.mode,
            crate::app::config::ModelSpaceMode::ClassicDark
        );
        assert_eq!(
            app.tabs[i].scene.view_state.bg_color,
            [33.0 / 255.0, 40.0 / 255.0, 48.0 / 255.0, 1.0]
        );

        // BACKGROUND RGB custom
        let _ = app.run_command_line("BACKGROUND 50 60 70");
        assert_eq!(
            app.theme.model_space.mode,
            crate::app::config::ModelSpaceMode::Custom
        );
        assert_eq!(app.theme.model_space.custom_bg, Some([50, 60, 70]));
        assert!((app.tabs[i].scene.view_state.bg_color[0] - 50.0 / 255.0).abs() < 1e-4);
        assert!((app.tabs[i].scene.view_state.bg_color[1] - 60.0 / 255.0).abs() < 1e-4);
        assert!((app.tabs[i].scene.view_state.bg_color[2] - 70.0 / 255.0).abs() < 1e-4);

        // BACKGROUND DEFAULT restores MatchTheme
        let _ = app.run_command_line("BACKGROUND DEFAULT");
        assert_eq!(
            app.theme.model_space.mode,
            crate::app::config::ModelSpaceMode::MatchTheme
        );
        assert_eq!(app.theme.model_space.custom_bg, None);

        // BACKGROUND DESK
        let _ = app.run_command_line("BACKGROUND DESK 80 85 90");
        assert_eq!(app.theme.model_space.custom_desk_bg, Some([80, 85, 90]));
        let _ = app.run_command_line("BACKGROUND DESK DEFAULT");
        assert_eq!(app.theme.model_space.custom_desk_bg, None);
    }

    #[test]
    fn reviewer_feedback_fixes() {
        let mut app = fresh_app();

        // An empty background restores MatchTheme.
        let _ = app.update(crate::app::Message::Options(crate::ui::window::options::OptionsMsg::ModelSpaceBgChanged("".to_string())));
        assert_eq!(
            app.theme.model_space.mode,
            crate::app::config::ModelSpaceMode::MatchTheme
        );
        assert_eq!(app.theme.model_space.custom_bg, None);

        // Display and selection defaults are restored separately.
        app.theme.model_space.mode = crate::app::config::ModelSpaceMode::Custom;
        app.theme.model_space.custom_bg = Some([10, 20, 30]);
        app.theme.model_space.selection_opacity = 99;
        let _ = app.update(crate::app::Message::Options(crate::ui::window::options::OptionsMsg::RestoreSection(crate::ui::window::options::OptionsSection::ModelSpace)));
        assert_eq!(
            app.theme.model_space.mode,
            crate::app::config::ModelSpaceMode::MatchTheme
        );
        assert_eq!(
            app.theme.model_space.selection_opacity, 99,
            "Selection visual must not be wiped by display restore"
        );

        app.theme.model_space.selection_highlight_opacity = 40;
        app.theme.model_space.selection_highlight_widen = 5;
        let _ = app.update(crate::app::Message::Selection(SelectionMsg::HaloWidthChanged(2)));
        assert_eq!(app.theme.model_space.selection_halo_width, 2, "Options sets the halo width");
        let _ = app.update(crate::app::Message::Selection(SelectionMsg::HaloWidthChanged(40)));
        assert_eq!(app.theme.model_space.selection_halo_width, 14, "the halo width stops at 14 px");
        let _ = app.update(crate::app::Message::Selection(SelectionMsg::HaloWidthChanged(0)));
        assert_eq!(app.theme.model_space.selection_halo_width, 0, "the halo width can be 0, leaving the extra width alone");
        let _ = app.update(crate::app::Message::Options(crate::ui::window::options::OptionsMsg::RestoreSection(crate::ui::window::options::OptionsSection::VisualEffects)));
        assert_eq!(
            app.theme.model_space.selection_opacity, 12,
            "Selection restore resets selection visual defaults"
        );
        assert_eq!(
            app.theme.model_space.selection_highlight_opacity, 100,
            "Selection restore resets the highlight opacity"
        );
        assert_eq!(
            app.theme.model_space.selection_highlight_widen, 0,
            "Selection restore resets the highlight extra width"
        );
        assert_eq!(
            app.theme.model_space.selection_halo_width, 8,
            "Selection restore resets the halo width"
        );
    }

    #[test]
    fn grip_and_desk_surround_sysvars() {
        let mut app = fresh_app();

        // 1. Desk surround background message
        let _ = app.update(crate::app::Message::Options(crate::ui::window::options::OptionsMsg::DeskSpaceBgChanged(
            "#1a2b3c".to_string(),
        )));
        assert_eq!(app.theme.model_space.custom_desk_bg, Some([0x1a, 0x2b, 0x3c]));
        assert_eq!(app.theme.desk_bg_input, "#1a2b3c");
        let _ = app.update(crate::app::Message::Options(crate::ui::window::options::OptionsMsg::DeskSpaceBgChanged("".to_string())));
        assert_eq!(app.theme.model_space.custom_desk_bg, None);

        // 2. GRIPSIZE, GRIPCOLOR, GRIPHOT, GRIPHOVER via command line & SETVAR
        let _ = app.run_command_line("GRIPSIZE 8");
        assert_eq!(app.theme.model_space.grip_size, 8);
        let _ = app.run_command_line("GRIPCOLOR 4");
        assert_eq!(app.theme.model_space.grip_color, 4);
        let _ = app.run_command_line("GRIPHOT 1");
        assert_eq!(app.theme.model_space.grip_hot, 1);
        let _ = app.run_command_line("GRIPHOVER 2");
        assert_eq!(app.theme.model_space.grip_hover, 2);

        // Direct messages
        let _ = app.update(crate::app::Message::Grip(GripMsg::SizeChanged(12)));
        assert_eq!(app.theme.model_space.grip_size, 12);
        let _ = app.update(crate::app::Message::Grip(GripMsg::ColorChanged(5)));
        assert_eq!(app.theme.model_space.grip_color, 5);

        // Restore defaults resets grips
        let _ = app.update(crate::app::Message::Options(crate::ui::window::options::OptionsMsg::RestoreSection(crate::ui::window::options::OptionsSection::Grips)));
        assert_eq!(app.theme.model_space.grip_size, 5);
        assert_eq!(app.theme.model_space.grip_color, 0);
        assert_eq!(app.theme.model_space.grip_hot, 0);
        assert_eq!(app.theme.model_space.grip_hover, 0);
    }

    #[test]
    fn highlight_and_grip_colours_take_a_true_colour_or_an_index() {
        use crate::app::UiColor;
        let mut app = fresh_app();
        // A true colour from the Select Color panel is kept as RGB.
        assert!(app.set_highlight_color(
            UiColor::GripHot,
            document::types::Color::Rgb { r: 10, g: 20, b: 30 }
        ));
        assert_eq!(app.theme.model_space.grip_hot_rgb, Some([10, 20, 30]));
        assert_eq!(app.theme.model_space.grip_hot, 0);
        // The system variable sets an index and drops the true colour.
        let _ = app.run_command_line("GRIPHOT 3");
        assert_eq!(app.theme.model_space.grip_hot, 3);
        assert_eq!(app.theme.model_space.grip_hot_rgb, None);
        // An index picked in the panel stays an index.
        assert!(app.set_highlight_color(
            UiColor::SelectionHighlight,
            document::types::Color::Index(30)
        ));
        assert_eq!(app.theme.model_space.selection_highlight_color, 30);
        assert_eq!(app.theme.model_space.selection_highlight_rgb, None);
        assert!(app.set_highlight_color(
            UiColor::HoverHighlight,
            document::types::Color::Rgb { r: 0, g: 255, b: 128 }
        ));
        assert_eq!(app.theme.model_space.resolve_hover_rgb(), Some((0, 255, 128)));
        // The quick list sets an index and drops the true colour.
        let _ = app.update(crate::app::Message::Selection(
            crate::ui::messages::SelectionMsg::HoverColorChanged(2),
        ));
        assert_eq!(app.theme.model_space.hover_highlight_rgb, None);
        // Restore Defaults clears them all.
        let _ = app.set_highlight_color(
            UiColor::Grip,
            document::types::Color::Rgb { r: 1, g: 1, b: 1 },
        );
        let _ = app.update(crate::app::Message::Options(
            crate::ui::window::options::OptionsMsg::RestoreSection(crate::ui::window::options::OptionsSection::Grips),
        ));
        assert_eq!(app.theme.model_space.grip_rgb, None);
        // Not a highlight colour: left to the interface colour path.
        assert!(!app.set_highlight_color(
            UiColor::Crosshair,
            document::types::Color::Index(1)
        ));
    }

    #[test]
    fn bare_commandlinefadetime_stays_active_until_value_or_cancel() {
        let mut app = fresh_app();
        let _ = app.run_command_line("COMMANDLINEFADETIME");
        // Like RECTANGLE and PICKADD: bare form installs an active command
        // whose pinned prompt stays until a value, Enter, or Esc.
        assert!(
            app.tabs[app.active_tab].active_cmd.is_some(),
            "bare COMMANDLINEFADETIME must stay active"
        );
        // A value sets the variable and ends the command.
        let _ = app.run_command_line("COMMANDLINEFADETIME 5000");
        assert_eq!(app.prefs.commandline_fade_ms, 5000);
        assert_eq!(app.command_line.commandline_fade_ms(), 5000);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        // Bare again, then Esc cancels without changing the value.
        let _ = app.run_command_line("COMMANDLINEFADETIME");
        assert!(app.tabs[app.active_tab].active_cmd.is_some());
        let _ = app.update(crate::app::Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        assert_eq!(app.prefs.commandline_fade_ms, 5000);
    }

    #[test]
    fn delobj_accepts_values_zero_through_three() {
        let mut app = fresh_app();

        for value in 0..=3 {
            let _ = app.run_command_line(&format!("SETVAR DELOBJ {value}"));
            assert_eq!(app.prefs.delete_objects, value);
        }

        let _ = app.run_command_line("SETVAR DELOBJ 4");
        assert_eq!(app.prefs.delete_objects, 3);
    }

    #[test]
    fn dynmode_direct_and_setvar_toggles_dynamic_input() {
        let mut app = fresh_app();
        assert!(app.prefs.dyn_input);
        assert_eq!(app.prefs.dyn_mode, 3);

        // Turn off via direct command: DYNMODE 0
        let _ = app.run_command_line("DYNMODE 0");
        assert!(!app.prefs.dyn_input);
        assert_eq!(app.prefs.dyn_mode, 0);

        // Turn on via direct command: DYNMODE 3
        let _ = app.run_command_line("DYNMODE 3");
        assert!(app.prefs.dyn_input);
        assert_eq!(app.prefs.dyn_mode, 3);

        // Turn off via SETVAR: SETVAR DYNMODE 0
        let _ = app.run_command_line("SETVAR DYNMODE 0");
        assert!(!app.prefs.dyn_input);
        assert_eq!(app.prefs.dyn_mode, 0);

        // Turn on via SETVAR: SETVAR DYNMODE 1 (pointer input only)
        let _ = app.run_command_line("SETVAR DYNMODE 1");
        assert!(app.prefs.dyn_input);
        assert_eq!(app.prefs.dyn_mode, 1);

        // Out of range rejected
        let _ = app.run_command_line("DYNMODE 5");
        assert_eq!(app.prefs.dyn_mode, 1);
        assert!(app.prefs.dyn_input);

        let _ = app.run_command_line("DYNMODE -5");
        assert_eq!(app.prefs.dyn_mode, 1);
        assert!(app.prefs.dyn_input);

        // F12 turns it off temporarily (negative) and restores the mode.
        let _ = app.update(crate::app::Message::StatusBar(StatusBarMsg::ToggleDynInput));
        assert!(!app.prefs.dyn_input);
        assert_eq!(app.prefs.dyn_mode, -1);

        let _ = app.update(crate::app::Message::StatusBar(StatusBarMsg::ToggleDynInput));
        assert!(app.prefs.dyn_input);
        assert_eq!(app.prefs.dyn_mode, 1);
    }

    /// The quad sysvars mirror the settings the Options window, the
    /// status-bar field and persistent config share: 0/1 booleans map the
    /// flags the way ORTHOMODE does, and QUADWIDTH lands any integer the
    /// variable cannot render on its own 2..=12 bounds.
    #[test]
    fn setvar_quad_sysvars_map_their_settings() {
        let mut app = fresh_app();

        let _ = app.run_command_line("SETVAR QUAD 1");
        assert!(app.prefs.quad);
        let _ = app.run_command_line("SETVAR QUAD yes");
        assert!(app.prefs.quad, "a non-boolean is refused");
        let _ = app.run_command_line("QUAD OFF");
        assert!(!app.prefs.quad);

        let _ = app.run_command_line("SETVAR QUADWIDTH 9");
        assert_eq!(app.prefs.quad_width, 9);
        let _ = app.run_command_line("SETVAR QUADWIDTH 1");
        assert_eq!(app.prefs.quad_width, 2, "below the range clamps to the bound");
        let _ = app.run_command_line("SETVAR QUADWIDTH 13");
        assert_eq!(app.prefs.quad_width, 12, "above the range clamps to the bound");
        let _ = app.run_command_line("SETVAR QUADWIDTH 300");
        assert_eq!(app.prefs.quad_width, 12, "an unparsable integer is refused");

        let _ = app.run_command_line("SETVAR QUADCOMMANDLAUNCH 1");
        assert!(app.prefs.quad_command_launch);
        let _ = app.run_command_line("QUADCOMMANDLAUNCH 0");
        assert!(!app.prefs.quad_command_launch);
    }
}

#[cfg(test)]
mod scale_validation_tests {
    use crate::app::OpenCADStudio;

    /// A linetype scale of zero or less degenerates every dash pattern in the
    /// drawing, which is why the standalone commands reject it. Reaching the
    /// same variable through SETVAR used to accept it, so which door you came
    /// through decided whether the drawing could be broken.
    #[test]
    fn both_doors_to_ltscale_refuse_a_non_positive_value() {
        for name in ["LTSCALE", "CELTSCALE"] {
            for entry in [format!("{name} -5"), format!("SETVAR {name} -5")] {
                let mut app = OpenCADStudio::new_for_test();
                app.automation_op(r#"{"op":"new"}"#);
                let i = app.active_tab;
                let before = if name == "LTSCALE" {
                    app.tabs[i].scene.session.document.header.linetype_scale
                } else {
                    app.tabs[i]
                        .scene
                        .session.document
                        .header
                        .current_entity_linetype_scale
                };
                let _ = app.run_command_line(&entry);
                let after = if name == "LTSCALE" {
                    app.tabs[i].scene.session.document.header.linetype_scale
                } else {
                    app.tabs[i]
                        .scene
                        .session.document
                        .header
                        .current_entity_linetype_scale
                };
                assert_eq!(before, after, "{entry} must be refused");
            }
        }
    }
}

impl OpenCADStudio {
    /// SETBYLAYER's shared workhorse: reset every selected entity's
    /// hard-set colour, linetype, lineweight, transparency, material and
    /// plot style back to ByLayer/ByBlock, honouring the flags and nesting
    /// block content when `include_blocks`. One undo snapshot, one report.
    pub(in crate::app) fn apply_bylayer(
        &mut self,
        i: usize,
        mask: u8,
        change_byblock: bool,
        include_blocks: bool,
    ) {
        let mut handles: Vec<_> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
            .collect();
        if include_blocks {
            let mut visited: std::collections::HashSet<_> = handles.iter().copied().collect();
            let mut index = 0;
            while index < handles.len() {
                let children =
                    match self.tabs[i].scene.session.document.get_entity(handles[index]) {
                        Some(document::EntityType::Insert(insert)) => self.tabs[i]
                            .scene
                            .session.document
                            .block_records
                            .get(&insert.block_name)
                            .map(|block| block.entity_handles.clone())
                            .unwrap_or_default(),
                        _ => Vec::new(),
                    };
                for child in children {
                    if visited.insert(child) && !self.tabs[i].scene.is_layer_locked(child) {
                        handles.push(child);
                    }
                }
                index += 1;
            }
        }
        if handles.is_empty() {
            self.command_line
                .push_error(crate::t!("SETBYLAYER: select entities first.").as_ref());
            return;
        }
        let has_changes = handles.iter().any(|handle| {
            self.tabs[i]
                .scene
                .session.document
                .get_entity(*handle)
                .is_some_and(|entity| {
                    let mut common = entity.common().clone();
                    crate::modules::draw::modify::setbylayer::apply_mask(
                        &mut common,
                        mask,
                        change_byblock,
                    )
                })
        });
        if !has_changes {
            self.command_line.push_output(
                crate::t!("SETBYLAYER: no properties required changes.").as_ref(),
            );
            return;
        }
        self.push_undo_snapshot(i, "SETBYLAYER");
        let mut changed = Vec::new();
        for handle in &handles {
            if let Some(entity) = self.tabs[i].scene.session.document.get_entity_mut(*handle) {
                if crate::modules::draw::modify::setbylayer::apply_mask(
                    entity.common_mut(),
                    mask,
                    change_byblock,
                ) {
                    changed.push(*handle);
                }
            }
        }
        self.tabs[i].dirty = true;
        let changes: Vec<_> = changed
            .iter()
            .copied()
            .map(|handle| (handle, crate::scene::ChangeKind::Modified))
            .collect();
        self.tabs[i].scene.bump_entities(&changes);
        self.refresh_properties();
        self.command_line.push_output(
            crate::tf!(
                "SETBYLAYER: reset {} entity/entities to ByLayer.",
                changed.len()
            )
            .as_ref(),
        );
    }

    /// LAYLOCKFADECTL: store it in the profile and redraw every tab.
    pub(in crate::app) fn set_layer_lock_fade(&mut self, fade: i32) {
        self.prefs.layer_lock_fade = fade.clamp(-90, 90);
        self.sync_display_options();
        self.save_config();
        for tab in &mut self.tabs {
            if !tab.is_start {
                tab.scene.recolor_meshes();
                tab.scene.bump_geometry();
            }
        }
    }

    /// XDWGFADECTL: store it in the profile, show it on the ribbon and redraw
    /// every tab's referenced drawings.
    pub(in crate::app) fn set_xref_fade(&mut self, fade: i32) {
        self.prefs.xref_fade = fade.clamp(-90, 90);
        self.sync_display_options();
        self.ribbon.xref_fade = self.display_options.xref;
        self.save_config();
        for tab in &mut self.tabs {
            if !tab.is_start {
                tab.scene.recolor_meshes();
                tab.scene.bump_geometry();
            }
        }
    }
}

impl OpenCADStudio {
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

inventory::submit!(crate::command::CommandStart::new(
    &["COMMANDLINEFADETIME"],
    || Box::new(crate::command::ValuePromptCommand::new(
        "COMMANDLINEFADETIME",
        "COMMANDLINEFADETIME  overlay fade time in ms (0-60000, 0 = hide)  <Enter reports>:"
    ))
));

inventory::submit!(crate::command::CommandStart::new(&["SETVAR"], || Box::new(
    crate::command::TwoValuePromptCommand::new(
        "SETVAR",
        "SETVAR  variable name:",
        "SETVAR  new value (blank to read):"
    )
)));

inventory::submit!(crate::command::CommandStart::new(
    &["CDIMSTY", "DIMCURRENT"],
    || Box::new(crate::command::ValuePromptCommand::new(
        "CDIMSTY",
        "CDIMSTY  new current dimension style name:"
    ))
));

inventory::submit!(crate::command::CommandStart::new(&["ISAVEBAK"], || {
    Box::new(crate::command::ValuePromptCommand::new(
        "ISAVEBAK",
        "ISAVEBAK  write a .bak on save?  [1 / 0]:",
    ))
}));

inventory::submit!(crate::command::CommandStart::new(&["FILEASSOC"], || {
    Box::new(crate::command::ValuePromptCommand::new(
        "FILEASSOC",
        "FILEASSOC  register as a .dwg/.dxf handler?  [1 / 0]:",
    ))
}));

inventory::submit!(crate::command::CommandStart::new(&["SAVETIME"], || {
    Box::new(crate::command::ValuePromptCommand::new(
        "SAVETIME",
        "SAVETIME  autosave interval in minutes (0 = off):",
    ))
}));

fn start_pdsize(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let c = crate::command::ValuePromptCommand::new(
        "PDSIZE",
        "PDSIZE  new point size (0 = 5% of viewport, >0 = absolute, <0 = viewport percentage):",
    );
    let v = app.tabs[i].scene.session.document.header.point_display_size;
    app.command_line.push_output(crate::tf!("PDSIZE = {v:.4}").as_ref());
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PDSIZE"],
    start_pdsize
));

inventory::submit!(crate::command::CommandStart::new(&["LWDISPLAY"], || {
    Box::new(crate::command::ValuePromptCommand::new(
        "LWDISPLAY",
        "LWDISPLAY  show lineweights?  [ON / OFF]:",
    ))
}));

inventory::submit!(crate::command::CommandStart::new(&["CELTSCALE"], || {
    Box::new(crate::command::ValuePromptCommand::new(
        "CELTSCALE",
        "CELTSCALE  new current-object line-type scale:",
    ))
}));

#[cfg(test)]
mod typed_unit_tests {
    use crate::app::OpenCADStudio;
    use crate::entities::dim_override as ov;
    use document::xdata::XDataValue;

    /// The override SETVAR left for `code`, if any.
    fn overridden(app: &OpenCADStudio, code: i16) -> Option<XDataValue> {
        let scene = &app.tabs[app.active_tab].scene;
        let (_, values) = scene.annotation_edits.dim_overrides.as_ref()?;
        values
            .iter()
            .find(|(c, _)| *c == code)
            .map(|(_, v)| v.clone())
    }

    #[test]
    fn a_dimension_variable_reads_a_size_a_factor_or_a_whole_number() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.session.document.header.insertion_units = 4;
        // An update seeds this thread's unit context from the drawing.
        let _ = app.update(crate::app::Message::CommandInput(String::new()));
        let _ = app.run_command_line("SETVAR DIMASZ 2cm");
        let _ = app.run_command_line("DIMSCALE =3/2");
        let _ = app.run_command_line("SETVAR DIMTAD =1+1");
        assert_eq!(overridden(&app, ov::DIMASZ), Some(XDataValue::Real(20.0)));
        assert_eq!(overridden(&app, ov::DIMSCALE), Some(XDataValue::Real(1.5)));
        assert_eq!(overridden(&app, ov::DIMTAD), Some(XDataValue::Integer16(2)));
        // A factor refuses a unit name and keeps its override.
        let _ = app.run_command_line("DIMSCALE 2m");
        assert_eq!(overridden(&app, ov::DIMSCALE), Some(XDataValue::Real(1.5)));
    }
}
