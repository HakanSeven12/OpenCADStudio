//! Command lines and scripts, and what the command table says of a command.

use super::*;

pub(super) fn command_examples(name: &str) -> &'static [&'static str] {
    match name {
        "LINE" => &["LINE 0,0 10,10"],
        "CIRCLE" => &["CIRCLE 5,5 3"],
        "PLINE" => &["PLINE 0,0 10,0 10,10 C"],
        "ZOOM" => &["ZOOM EXTENTS"],
        "MOVE" => &["MOVE 0,0 100,0"],
        "ROTATE" => &["ROTATE 0,0 90"],
        "UCS" => &["UCS Z 90"],
        "PDMODE" => &["PDMODE 3"],
        "LTSCALE" => &["LTSCALE 2.5"],
        _ => &[],
    }
}

pub(super) fn command_category(name: &str) -> &'static str {
    if [
        "LINE", "CIRCLE", "PLINE", "ARC", "ELLIPSE", "POINT", "SPLINE", "RECT", "RECTANG",
        "POLYGON", "HATCH", "RAY", "XLINE", "3DPOLY", "MLINE", "TEXT", "MTEXT", "TABLE",
    ]
    .contains(&name)
    {
        "create"
    } else if [
        "MOVE",
        "COPY",
        "ROTATE",
        "SCALE",
        "MIRROR",
        "ERASE",
        "TRIM",
        "EXTEND",
        "OFFSET",
        "FILLET",
        "CHAMFER",
        "BREAK",
        "JOIN",
        "EXPLODE",
        "TXTEXP",
        "STRETCH",
        "ARRAY",
        "PEDIT",
        "SPLINEDIT",
        "REVERSE",
        "ALIGN",
        "ADDVERTEX",
        "DELVERTEX",
    ]
    .contains(&name)
    {
        "modify"
    } else if [
        "DIST",
        "ID",
        "AREA",
        "MEASURE",
        "MEASUREGEOM",
        "MEASURERADIUS",
        "MEASUREANGLE",
    ]
    .contains(&name)
    {
        "inspect"
    } else if ["ZOOM", "PAN", "UCS", "PLAN", "VPORTS", "3DORBIT"].contains(&name) {
        "view"
    } else if name.starts_with("DIM") || ["LEADER", "MLEADER", "TOLERANCE"].contains(&name) {
        "annotate"
    } else if [
        "GEOMCONSTRAINT",
        "GCCOINCIDENT",
        "GCCOLLINEAR",
        "GCPARALLEL",
        "GCPERPENDICULAR",
        "GCTANGENT",
        "GCSYMMETRIC",
        "QCONSTRAINT",
        "PCONSTRAINT",
        "GCHORIZONTAL",
        "VCONSTRAINT",
        "ECONSTRAINT",
        "GCEQUAL",
        "TCONSTRAINT",
        "GCCONCENTRIC",
        "NRCONSTRAINT",
        "LCONSTRAINT",
        "DELCONSTRAINT",
    ]
    .contains(&name)
    {
        "parametric"
    } else if [
        "BOX",
        "CYLINDER",
        "CONE",
        "SPHERE",
        "TORUS",
        "WEDGE",
        "EXTRUDE",
        "REVOLVE",
        "SWEEP",
        "LOFT",
        "UNION",
        "SUBTRACT",
        "INTERSECT",
        "PRESSPULL",
    ]
    .contains(&name)
    {
        "model"
    } else {
        "other"
    }
}

pub(super) fn command_selection_policy(name: &str) -> &'static str {
    if [
        "ARRAY",
        "ARRAYPATH",
        "ARRAYPOLAR",
        "ARRAYRECT",
        "BLOCK",
        "COPY",
        "COPYCLIP",
        "CUTCLIP",
        "DCDISPLAY",
        "DIMDISASSOCIATE",
        "DIMREASSOCIATE",
        "ERASE",
        "EXPLODE",
        "TXTEXP",
        "TXT2MTXT",
        "GROUP",
        "LAYFRZ",
        "LAYLCK",
        "LAYCUR",
        "LAYMCUR",
        "LAYOFF",
        "LAYULK",
        "MIRROR",
        "MOVE",
        "ROTATE",
        "SCALE",
        "STRETCH",
    ]
    .contains(&name)
    {
        "current_selection_or_prompt"
    } else {
        "command_defined"
    }
}

pub(in crate::app) fn active_command_metadata(command: &dyn crate::command::CadCommand) -> Value {
    let options = command.options();
    let mut accepts = Vec::new();
    if command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()) {
        accepts.push("selection");
    }
    if command.object_point_pick().is_some_and(|c| c.needs_structure_point_pick()) {
        accepts.push("structure");
    }
    if command.needs_entity_pick() {
        accepts.push("entity");
    }
    if accepts.is_empty() && !command.tangent_input().is_some_and(|c| c.needs_tangent_pick()) {
        let kind = match command.input_kind() {
            InputKind::Point => "point",
            InputKind::SingleToken => "token",
            InputKind::FreeText => "text",
        };
        // A point step that also takes keyword letters (MOVE/COPY's base
        // point with [Displacement]) reports SingleToken so the letters reach
        // the command line, but it still takes a point.
        if command.point_step_accepts_keywords() && kind != "point" {
            accepts.push("point");
        }
        accepts.push(kind);
        if command.point_step_accepts_keywords() && !accepts.contains(&"token") {
            accepts.push("token");
        }
    }
    if options.iter().any(|option| !option.keyword.is_empty()) && !accepts.contains(&"token") {
        accepts.push("token");
    }
    accepts.push("enter");

    let input_example = if accepts.contains(&"point") {
        json!({"op":"input","kind":"point","point":[0,0,0],"space":"wcs"})
    } else if accepts.contains(&"entity") {
        json!({"op":"input","kind":"entity","handle":"HANDLE","point":[0,0,0]})
    } else if accepts.contains(&"structure") {
        json!({"op":"input","kind":"structure","handle":"HANDLE","point":[0,0,0]})
    } else if accepts.contains(&"selection") {
        json!({"op":"input","kind":"selection"})
    } else if accepts.contains(&"text") {
        json!({"op":"input","kind":"text","text":"value"})
    } else if accepts.contains(&"token") {
        let token = options
            .iter()
            .find(|option| !option.keyword.is_empty())
            .map_or("VALUE", |option| option.keyword.as_str());
        json!({"op":"input","kind":"token","text":token})
    } else {
        json!({"op":"input","kind":"enter"})
    };

    json!({
        "name":command.reported_name(),
        "prompt":command.prompt(),
        "accepts":accepts,
        "input_example":input_example,
        "options":options.iter().map(|option| json!({
            "label":option.label,
            "keyword":option.keyword,
            "kind":if option.keyword.is_empty(){"enter"}else{"token"}
        })).collect::<Vec<_>>(),
        "entity_pick":command.needs_entity_pick(),
        "structure_pick":command.object_point_pick().is_some_and(|c| c.needs_structure_point_pick()),
        "selection":command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()),
        "tangent_pick":command.tangent_input().is_some_and(|c| c.needs_tangent_pick()),
        "free_text":command.is_free_text_step()
    })
}

impl OpenCADStudio {
    /// `script_run` — execute a multi-line CAD command script synchronously
    /// inside a single collapsed undo step and return created handles + output.
    /// A request that starts the command `cmd` names refuses an internal
    /// step, as typed input does.
    pub(super) fn refuse_internal_step(&self, cmd: &str) -> Result<(), Value> {
        match self.typed_internal_step(cmd) {
            Some(name) => Err(failure(
                "unknown_command",
                format!("Unknown command: {name}"),
            )),
            None => Ok(()),
        }
    }

    /// `refuse_internal_step` for a line that starts a command only when none
    /// runs: else it answers the running command.
    pub(super) fn refuse_internal_start(&self, line: &str) -> Result<(), Value> {
        if self.tabs[self.active_tab].active_cmd.is_some() {
            return Ok(());
        }
        self.refuse_internal_step(line)
    }

    pub(super) fn control_script_run(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let lines = script_lines(req)?;
        for line in &lines {
            self.refuse_internal_step(line)?;
        }

        let stop_on_error = req["stop_on_error"].as_bool().unwrap_or(true);
        let i = self.active_tab;
        let start = self.begin_command_request(i, "MCP SCRIPT_RUN");

        let mut executed_lines = 0usize;
        let mut output: Vec<String> = Vec::new();
        let mut errors: Vec<String> = Vec::new();

        for (idx, line) in lines.iter().enumerate() {
            let err_rev_before = self.command_line.error_revision;
            let hist_before = self.command_line.history.len();

            let task = self.run_command_line_streaming(line, true);
            let _ = self.drive_headless_task(task);
            executed_lines += 1;

            output.extend(self.command_output_since(hist_before));

            if self.command_line.error_revision != err_rev_before {
                let err_msg = self
                    .command_line
                    .last_error
                    .clone()
                    .unwrap_or_else(|| format!("Command error on line {}: {line}", idx + 1));
                errors.push(err_msg);
                if stop_on_error {
                    break;
                }
            }
        }

        if self.tabs[i].active_cmd.is_some() && (!errors.is_empty() && stop_on_error) {
            let cancel_task = self.control_cancel();
            let _ = self.drive_headless_task(cancel_task);
        }

        // One UNDO reverses the entire script.
        let (handles, deleted) = self.finish_command_request(i, &start);

        if !errors.is_empty() && stop_on_error {
            let mut err = failure("script_error", errors[0].clone());
            err["executed_lines"] = json!(executed_lines);
            err["handles"] = json!(handles);
            err["created"] = json!(handles.len());
            err["deleted"] = json!(deleted);
            err["output"] = json!(output);
            err["errors"] = json!(errors);
            return Err(err);
        }

        self.set_control_result(json!({
            "executed_lines": executed_lines,
            "handles": handles,
            "created": handles.len(),
            "deleted": deleted,
            "output": output,
            "errors": errors,
        }));
        Ok(Task::none())
    }

    /// `command` — invoke any registered CAD command declaratively with
    /// optional preselected handles and typed arguments (points, numbers,
    /// tokens, or structured pick objects) in a single collapsed undo step.
    pub(super) fn control_command(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let name = string(req, "name")?.trim();
        if name.is_empty() {
            return Err(failure("invalid_request", "name must be a non-empty string"));
        }
        let finish = req["finish"].as_bool().unwrap_or(true);
        let i = self.active_tab;

        let preselected = self.preselected_handles(i, req)?;

        let args: &[Value] = match req.get("args") {
            Some(v) if !v.is_null() => v
                .as_array()
                .ok_or_else(|| failure("invalid_request", "args must be an array"))?
                .as_slice(),
            _ => &[],
        };

        let start = self.begin_command_request(i, &format!("MCP COMMAND {}", name.to_uppercase()));

        if let Some(ref hs) = preselected {
            let hex: Vec<String> = hs.iter().map(|h| format!("{:X}", h.value())).collect();
            let sel_res = self.automation_op_inner(&json!({"op":"select","handles":hex}).to_string());
            if sel_res["ok"] != true {
                self.discard_last_undo_entry(i);
                return Err(sel_res);
            }
        }

        let err_rev_before = self.command_line.error_revision;
        let hist_before = self.command_line.history.len();

        let start_task = self.dispatch_command(name);
        let _ = self.drive_headless_task(start_task);

        // If the caller provided preselected handles and the command still
        // opened in selection-gathering mode, hand it those handles right away.
        if let Some(ref hs) = preselected {
            if self.tabs[i]
                .active_cmd
                .as_deref()
                .is_some_and(|c| c.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()))
            {
                let t = self.feed_command(StepInput::SelectionComplete(hs.clone()));
                let _ = self.drive_headless_task(t);
                // The set given is the whole one: Enter ends it.
                if self.tabs[i]
                    .active_cmd
                    .as_deref()
                    .and_then(|c| c.selection_gathering())
                    .is_some_and(|cap| cap.is_selection_gathering() && cap.gathers_until_enter())
                {
                    let t = self.feed_command(StepInput::Enter);
                    let _ = self.drive_headless_task(t);
                }
            }
        }

        let mut arg_error: Option<Value> = None;
        for (idx, arg) in args.iter().enumerate() {
            if self.tabs[i].active_cmd.is_none() {
                break;
            }
            let step_task = match self.feed_command_arg(i, idx, arg) {
                Ok(task) => task,
                Err(refusal) => {
                    arg_error = Some(refusal);
                    break;
                }
            };
            let _ = self.drive_headless_task(step_task);
        }

        if arg_error.is_none() && finish {
            for _ in 0..2 {
                if self.tabs[i].active_cmd.is_none() {
                    break;
                }
                let enter_task = self.feed_command(StepInput::Enter);
                let _ = self.drive_headless_task(enter_task);
            }
        }

        let output = self.command_output_since(hist_before);

        let had_cmd_error = self.command_line.error_revision != err_rev_before;
        let incomplete_meta = if finish && self.tabs[i].active_cmd.is_some() {
            let meta = self.tabs[i].active_cmd.as_deref().map(active_command_metadata);
            let cancel_task = self.control_cancel();
            let _ = self.drive_headless_task(cancel_task);
            meta
        } else {
            None
        };

        if let Some(e) = arg_error {
            if self.tabs[i].active_cmd.is_some() {
                let cancel_task = self.control_cancel();
                let _ = self.drive_headless_task(cancel_task);
            }
            if self.tabs[i].history.undo_stack.len() > start.undo {
                while self.tabs[i].history.undo_stack.len() > start.undo + 1 {
                    self.discard_last_undo_entry(i);
                }
            }
            return Err(e);
        }

        let (handles, deleted) = self.finish_command_request(i, &start);

        if had_cmd_error {
            let msg = self
                .command_line
                .last_error
                .clone()
                .unwrap_or_else(|| format!("Command '{name}' reported an error"));
            let mut err = failure("command_error", msg);
            err["command"] = json!(name);
            err["output"] = json!(output);
            return Err(err);
        }
        if let Some(meta) = incomplete_meta {
            let mut err = failure(
                "command_incomplete",
                format!("Command '{name}' still expected input after args and was cancelled"),
            );
            err["command"] = json!(name);
            err["expected"] = meta;
            err["output"] = json!(output);
            return Err(err);
        }

        let active_command = self.tabs[i].active_cmd.as_deref().map(active_command_metadata);
        self.set_control_result(json!({
            "command": name,
            "handles": handles,
            "created": handles.len(),
            "deleted": deleted,
            "output": output,
            "active_command": active_command,
        }));
        Ok(Task::none())
    }

    /// The objects a request selects before its command starts.
    fn preselected_handles(
        &self,
        i: usize,
        req: &Value,
    ) -> Result<Option<Vec<document::Handle>>, Value> {
        Ok(match req.get("handles") {
            Some(v) if !v.is_null() => {
                let list = v
                    .as_array()
                    .filter(|a| !a.is_empty())
                    .ok_or_else(|| failure("invalid_request", "handles must be a non-empty array"))?;
                let mut handles = Vec::with_capacity(list.len());
                for item in list {
                    let h = u64::from_str_radix(
                        item.as_str().unwrap_or("").trim_start_matches("0x"),
                        16,
                    )
                    .map(document::Handle::new)
                    .map_err(|_| failure("invalid_handle", "Expected hexadecimal handle"))?;
                    if self.tabs[i].scene.session.document.get_entity(h).is_none() {
                        return Err(failure(
                            "entity_absent",
                            format!("Entity {} does not exist", item),
                        ));
                    }
                    handles.push(h);
                }
                Some(handles)
            }
            _ => None,
        })
    }

    /// Answers the prompt of the active command with one item of `args`.
    fn feed_command_arg(
        &mut self,
        i: usize,
        idx: usize,
        arg: &Value,
    ) -> Result<Task<Message>, Value> {
        Ok(match arg {
            Value::Array(coords) if coords.len() == 2 || coords.len() == 3 => {
                let x = coords[0].as_f64().filter(|v| v.is_finite());
                let y = coords[1].as_f64().filter(|v| v.is_finite());
                let z = if coords.len() == 3 {
                    coords[2].as_f64().filter(|v| v.is_finite())
                } else {
                    Some(0.0)
                };
                match (x, y, z) {
                    (Some(x), Some(y), Some(z)) => {
                        self.feed_command(StepInput::Point(glam::DVec3::new(x, y, z)))
                    }
                    _ => {
                        return Err(failure(
                            "invalid_arg",
                            format!("args[{idx}]: point coordinates must be finite numbers"),
                        ));
                    }
                }
            }
            Value::Number(n) => self.feed_active_cmd(&n.to_string()),
            Value::String(s) => {
                if s.is_empty() {
                    self.feed_command(StepInput::Enter)
                } else {
                    self.feed_active_cmd(s)
                }
            }
            Value::Object(_) => self.feed_structured_arg(i, idx, arg)?,
            _ => {
                return Err(failure(
                    "invalid_arg",
                    format!("args[{idx}]: expected string, number, [x,y] point, or input object"),
                ));
            }
        })
    }

    /// Answers the prompt with an item that names its `kind`.
    fn feed_structured_arg(
        &mut self,
        i: usize,
        idx: usize,
        arg: &Value,
    ) -> Result<Task<Message>, Value> {
        let kind = arg["kind"].as_str().unwrap_or("");
        Ok(match kind {
            "text" => self
                .feed_command(StepInput::Text(arg["text"].as_str().unwrap_or("").into())),
            "token" => match arg["text"].as_str() {
                Some(t) => self.feed_active_cmd(t),
                None => {
                    return Err(failure(
                        "invalid_arg",
                        format!("args[{idx}]: token input requires text"),
                    ));
                }
            },
            "point" => {
                let mut p = point(arg)?;
                match arg["space"].as_str().unwrap_or("wcs") {
                    "wcs" => {}
                    "ucs" => {
                        if let Some(u) = &self.tabs[i].active_ucs {
                            p = super::super::helpers::ucs_to_wcs(p, u);
                        }
                    }
                    "relative" => {
                        if let Some(base) = self.point_input.last_point {
                            if let Some(u) = &self.tabs[i].active_ucs {
                                p = super::super::helpers::ucs_rotate_vec(p, u);
                            }
                            p += base;
                        } else {
                            return Err(failure(
                                "no_base_point",
                                format!("args[{idx}]: relative input needs a previous point"),
                            ));
                        }
                    }
                    _ => {
                        return Err(failure(
                            "invalid_space",
                            format!("args[{idx}]: use wcs, ucs or relative"),
                        ));
                    }
                }
                self.feed_command(StepInput::Point(p))
            }
            "entity" | "structure" => {
                let (h, p) = (handle(arg)?, point(arg)?);
                if self.tabs[i].scene.session.document.get_entity(h).is_none() {
                    return Err(failure("entity_absent", "Unknown entity"));
                }
                if kind == "structure" {
                    self.feed_command(StepInput::StructurePick(h, p))
                } else {
                    self.feed_picked_object(h, p)
                }
            }
            "selection" => {
                let sel_handles = match arg["handles"].as_array() {
                    Some(list) => {
                        let mut parsed = Vec::with_capacity(list.len());
                        for v in list {
                            match u64::from_str_radix(
                                v.as_str().unwrap_or("").trim_start_matches("0x"),
                                16,
                            ) {
                                Ok(raw) => {
                                    let h = document::Handle::new(raw);
                                    if self.tabs[i].scene.session.document.get_entity(h).is_none() {
                                        return Err(failure("entity_absent", format!("Entity {v} does not exist")));
                                    }
                                    parsed.push(h);
                                }
                                Err(_) => {
                                    return Err(failure("invalid_handle", "Expected hexadecimal handle"));
                                }
                            }
                        }
                        parsed
                    }
                    None => self.tabs[i].scene.selected_handles_in_order(),
                };
                self.feed_command(StepInput::SelectionComplete(sel_handles))
            }
            "enter" => self.feed_command(StepInput::Enter),
            _ => {
                return Err(failure(
                    "invalid_arg",
                    format!("args[{idx}]: unknown structured input kind '{kind}'"),
                ));
            }
        })
    }

    /// Opens the undo step of a request that runs command lines.
    fn begin_command_request(&mut self, i: usize, label: &str) -> CommandRequest {
        let start = CommandRequest {
            handles: self.entity_handle_set(i),
            revision: self.tabs[i].edit_revision,
            undo: self.tabs[i].history.undo_stack.len(),
        };
        self.push_undo_snapshot(i, label);
        start
    }

    /// Closes the undo step, or drops it when nothing changed. Returns the
    /// entities that are new and how many are gone.
    fn finish_command_request(
        &mut self,
        i: usize,
        start: &CommandRequest,
    ) -> (Vec<String>, usize) {
        let after_handles = self.entity_handle_set(i);
        let mutated = self.tabs[i].edit_revision != start.revision
            || self.tabs[i].history.undo_stack.len() > start.undo + 1
            || after_handles != start.handles;
        self.finish_pending_history(i);
        if mutated {
            // Every entry the request made is one undo step. Dropping all
            // but the first lost the command's own change (#5328).
            self.tabs[i].history.join_entries_from(start.undo);
        } else if self.tabs[i].history.undo_stack.len() == start.undo + 1 {
            self.discard_last_undo_entry(i);
        }

        let mut created_raw: Vec<u64> =
            after_handles.difference(&start.handles).copied().collect();
        created_raw.sort_unstable();
        let handles: Vec<String> = created_raw.iter().map(|h| format!("{h:X}")).collect();
        let deleted = start.handles.difference(&after_handles).count();
        self.refresh_properties();
        (handles, deleted)
    }

    fn entity_handle_set(&self, i: usize) -> rustc_hash::FxHashSet<u64> {
        self.tabs[i]
            .scene
            .session
            .document
            .entities()
            .map(|e| e.common().handle.value())
            .collect()
    }

    /// What the command line answered after `from`, without the commands.
    fn command_output_since(&self, from: usize) -> Vec<String> {
        self.command_line
            .history
            .get(from..)
            .unwrap_or_default()
            .iter()
            .filter(|entry| !matches!(entry.kind, crate::ui::command_line::EntryKind::Command))
            .map(|entry| entry.text.clone())
            .collect()
    }
}

/// The drawing before a request that runs command lines.
struct CommandRequest {
    handles: rustc_hash::FxHashSet<u64>,
    revision: u64,
    /// Entries on the undo stack.
    undo: usize,
}

/// The command lines of a request, without blank lines and comments.
fn script_lines(req: &Value) -> Result<Vec<String>, Value> {
    let has_lines = req.get("lines").is_some_and(|v| !v.is_null());
    let has_script = req.get("script").is_some_and(|v| !v.is_null());
    let has_file = req.get("script_file").is_some_and(|v| !v.is_null());
    let source_count = usize::from(has_lines) + usize::from(has_script) + usize::from(has_file);
    if source_count == 0 {
        return Err(failure(
            "script_required",
            "Supply one of lines, script, or script_file",
        ));
    }
    if source_count > 1 {
        return Err(failure(
            "invalid_request",
            "Supply only one of lines, script, or script_file",
        ));
    }

    let raw_lines: Vec<String> = if has_lines {
        let arr = req["lines"]
            .as_array()
            .ok_or_else(|| failure("invalid_request", "lines must be an array of strings"))?;
        let mut out = Vec::with_capacity(arr.len());
        for (idx, item) in arr.iter().enumerate() {
            let s = item.as_str().ok_or_else(|| {
                failure("invalid_request", format!("lines[{idx}] must be a string"))
            })?;
            out.push(s.to_string());
        }
        out
    } else if has_script {
        let text = req["script"]
            .as_str()
            .ok_or_else(|| failure("invalid_request", "script must be a string"))?;
        text.lines().map(ToString::to_string).collect()
    } else {
        let path = req["script_file"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                failure("invalid_request", "script_file must be a non-empty string")
            })?;
        #[cfg(target_arch = "wasm32")]
        {
            let _ = path;
            return Err(failure(
                "unsupported",
                "script_file is not supported on wasm32",
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let text = std::fs::read_to_string(path).map_err(|e| {
                failure(
                    "read_failed",
                    format!("Could not read script_file '{path}': {e}"),
                )
            })?;
            text.lines().map(ToString::to_string).collect()
        }
    };

    let lines: Vec<String> = raw_lines
        .into_iter()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty() && !l.starts_with(';'))
        .collect();
    if lines.is_empty() {
        return Err(failure(
            "script_empty",
            "Script contains no executable command lines",
        ));
    }
    Ok(lines)
}
