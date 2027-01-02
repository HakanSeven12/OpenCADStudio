//! -DIMSTYLE: its prompts and what its options do.

use super::*;

fn dimstyle_flow(current: String, existing: Vec<String>) -> PromptFlow {
    flow(move |q| {
        let option = q.keyword(
            crate::t!(
                "-DIMSTYLE  Enter a dimension style option [ANnotative/Save/Restore/STatus/Variables/Compare/Rename/Delete/Apply/?] <Restore>:"
            )
            .into_owned(),
            Some("RESTORE"),
            &[
                ("ANnotative", "ANNOTATIVE"),
                ("Save", "SAVE"),
                ("Restore", "RESTORE"),
                ("STatus", "STATUS"),
                ("Variables", "VARIABLES"),
                ("Compare", "COMPARE"),
                ("Rename", "RENAME"),
                ("Delete", "DELETE"),
                ("Apply", "APPLY"),
                ("?", "?"),
            ],
        )?;
        match option {
            // A new style, annotative or not; -DIMSTYLE asks again after it.
            "ANNOTATIVE" => {
                ask_annotative_style(q)
            }
            "APPLY" => run("-DIMSTYLE", &["APPLY"]),
            "SAVE" => {
                let name = q.text(
                    crate::t!("-DIMSTYLE  Enter name for new dimension style or [?]:").into_owned(),
                    None,
                )?;
                if name == "?" {
                    return run("-DIMSTYLE", &["?", "*"]);
                }
                if existing
                    .iter()
                    .any(|style| style.eq_ignore_ascii_case(&name))
                    && !q.yes_no(
                        crate::t!(
                            "-DIMSTYLE  That name is already in use, redefine it? [Yes/No] <No>:"
                        )
                        .into_owned(),
                        false,
                    )?
                {
                    return Ok(PromptStep::Finish);
                }
                run("-DIMSTYLE", &[option, &name])
            }
            "RESTORE" => {
                let name = q.text(
                    crate::t!(
                        "-DIMSTYLE  Enter a dimension style name, [?] or <select dimension>:"
                    )
                    .into_owned(),
                    Some(String::new()),
                )?;
                if name == "?" {
                    return run("-DIMSTYLE", &["?", "*"]);
                }
                if name.is_empty() {
                    return run("-DIMSTYLE", &["RESTORE_PICK"]);
                }
                run("-DIMSTYLE", &[option, &name])
            }
            "VARIABLES" => {
                let name = q.text(
                    crate::t!(
                        "-DIMSTYLE  Enter a dimension style name or [?] <%{name}>:",
                        name = current
                    )
                    .into_owned(),
                    Some(current.clone()),
                )?;
                if name == "?" {
                    return run("-DIMSTYLE", &["?", "*"]);
                }
                run("-DIMSTYLE", &[option, &name])
            }
            "RENAME" => {
                let old = q.text(
                    crate::t!("-DIMSTYLE  Enter the dimension style name to rename:")
                        .into_owned(),
                    None,
                )?;
                if old == "?" {
                    return run("-DIMSTYLE", &["?", "*"]);
                }
                let new_name = q.text(
                    crate::t!("-DIMSTYLE  Enter the new name for the style:")
                        .into_owned(),
                    None,
                )?;
                run("-DIMSTYLE", &[option, &old, &new_name])
            }
            "DELETE" => {
                let name = q.text(
                    crate::t!("-DIMSTYLE  Enter the dimension style name to delete:")
                        .into_owned(),
                    None,
                )?;
                if name == "?" {
                    return run("-DIMSTYLE", &["?", "*"]);
                }
                if !q.yes_no(
                    crate::tf!("-DIMSTYLE  Delete style '{}'? [Yes/No] <No>:", name)
                        .into_owned(),
                    false,
                )? {
                    return Ok(PromptStep::Finish);
                }
                run("-DIMSTYLE", &[option, &name])
            }
            "STATUS" => run("-DIMSTYLE", &["VARIABLES", &current]),
            "COMPARE" => {
                ask_compared_styles(q)
            }
            _ => {
                let names = q.text(
                    crate::t!("-DIMSTYLE  Enter dimension style(s) to list <*>:").into_owned(),
                    Some("*".into()),
                )?;
                run("-DIMSTYLE", &["?", &names])
            }
        }
    })
}

/// -DIMSTYLE ANnotative: the name of the new style and whether it is annotative.
fn ask_annotative_style(q: &mut PromptAnswers) -> Result<PromptStep, PromptStep> {
    let annotative = q.yes_no(
        crate::t!("-DIMSTYLE  Create annotative dimension style [Yes/No] <Yes>:")
            .into_owned(),
        true,
    )?;
    let name = q.text(
        crate::t!("-DIMSTYLE  Enter name for new dimension style or [?]:").into_owned(),
        None,
    )?;
    if name == "?" {
        return run("-DIMSTYLE", &["?", "*"]);
    }
    run(
        "-DIMSTYLE",
        &["ANNOTATIVE", &name, if annotative { "1" } else { "0" }],
    )
}

/// -DIMSTYLE Compare: the names of the two styles.
fn ask_compared_styles(q: &mut PromptAnswers) -> Result<PromptStep, PromptStep> {
    let name = q.text(
        crate::t!(
            "-DIMSTYLE  Compare styles, first name or [?]:"
        )
        .into_owned(),
        None,
    )?;
    if name == "?" {
        return run("-DIMSTYLE", &["?", "*"]);
    }
    let other = q.text(
        crate::t!(
            "-DIMSTYLE  Compare styles, the second name:"
        )
        .into_owned(),
        None,
    )?;
    run("-DIMSTYLE", &["COMPARE", &name, &other])
}

impl OpenCADStudio {
    /// `-DIMSTYLE`.
    pub(super) fn start_dash_dimstyle(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let rest = after_verb(cmd);
        if rest.is_empty() {
            self.ask_dimstyle_option(i);
        } else {
            // A prompt run arrives as a JSON array, the typed write
            // form of VARIABLES as words.
            let args: Vec<String> = serde_json::from_str(rest).unwrap_or_else(|_| {
                let mut words = split_quoted(rest);
                if let Some(option) = words.first_mut() {
                    *option = "VARIABLES".to_string();
                }
                words
            });
            let arg = |n: usize| args.get(n).map(String::as_str).unwrap_or("");
            self.dash_dimstyle(i, &args);
            // After a new style from ANnotative the options come again.
            if arg(0) == "ANNOTATIVE" {
                self.ask_dimstyle_option(i);
            }
        }
        Some(self.finish_dispatch("-DIMSTYLE"))
    }

    /// The current dimension style, then the options of `-DIMSTYLE`.
    fn ask_dimstyle_option(&mut self, i: usize) {
        self.push_current_dimstyle(i);
        let doc = &self.tabs[i].scene.session.document;
        let current = doc.header.current_dimstyle_name.clone();
        let existing = doc.dim_styles.iter().map(|s| s.name.clone()).collect();
        let flow = dimstyle_flow(current, existing);
        self.start_script_prompt(i, ScriptPromptCommand::new("-DIMSTYLE", flow));
    }

    /// "Current dimension style: X   Annotative: No".
    fn push_current_dimstyle(&mut self, i: usize) {
        let doc = &self.tabs[i].scene.session.document;
        let current = doc.header.current_dimstyle_name.clone();
        let annotative = crate::scene::annotative::dim_style_is_annotative(doc, &current);
        let yes_no = if annotative {
            crate::t!("Yes")
        } else {
            crate::t!("No")
        };
        self.command_line.push_info(
            crate::t!(
                "-DIMSTYLE  Current dimension style: %{name}   Annotative: %{annotative}",
                name = current,
                annotative = yes_no
            )
            .as_ref(),
        );
    }

    fn dash_dimstyle(&mut self, i: usize, args: &[String]) {
        let arg = |n: usize| args.get(n).cloned().unwrap_or_default();
        let name = arg(1);
        match arg(0).as_str() {
            // ANnotative: the current style saved under a new name, with the
            // annotative setting asked for, and made current.
            "ANNOTATIVE" => {
                self.dash_dimstyle(i, &["SAVE".to_string(), name.clone()]);
                let doc = &mut self.tabs[i].scene.session.document;
                if let Some(style) = doc.dim_styles.get_mut(&name) {
                    style.annotative = arg(2) == "1";
                    self.tabs[i].scene.invalidate_dim_style_dependencies(&name);
                }
            }
            // Apply: the picked dimensions take the current style and lose
            // their overrides.
            "APPLY" => {
                use crate::modules::draw::select::SelectObjectsCommand;
                let select = SelectObjectsCommand::with_prompt(
                    "-DIMSTYLE",
                    r#"-DIMSTYLE ["APPLY_PICKED"]"#,
                    "Select objects:",
                );
                self.command_line.push_info(&select.prompt());
                self.tabs[i].active_cmd = Some(Box::new(select));
            }
            "APPLY_PICKED" => {
                self.apply_dimstyle_to_picked(i);
            }
            // Restore from a picked dimension's style.
            "RESTORE_PICK" => {
                use crate::modules::draw::select::SelectObjectsCommand;
                let select = SelectObjectsCommand::with_prompt(
                    "-DIMSTYLE",
                    r#"-DIMSTYLE ["RESTORE_PICKED"]"#,
                    "Select dimension:",
                );
                self.command_line.push_info(&select.prompt());
                self.tabs[i].active_cmd = Some(Box::new(select));
            }
            "RESTORE_PICKED" => {
                let scene = &self.tabs[i].scene;
                let style = scene
                    .selected_entities()
                    .into_iter()
                    .find_map(|(_, entity)| match entity {
                        document::EntityType::Dimension(dimension) => {
                            Some(dimension.base().style_name.clone())
                        }
                        _ => None,
                    });
                self.tabs[i].scene.session.deselect_all();
                if let Some(style) = style {
                    self.dash_dimstyle(i, &["RESTORE".to_string(), style]);
                }
            }
            "SAVE" => {
                self.save_dimstyle_as(i, name);
            }
            "RESTORE" => {
                let found = self.tabs[i]
                    .scene
                    .session.document
                    .dim_styles
                    .iter()
                    .find(|style| style.name.eq_ignore_ascii_case(&name))
                    .map(|style| style.name.clone());
                match found {
                    Some(found) => {
                        let _ =
                            self.on_ribbon_style_changed(crate::modules::StyleKey::DimStyle, found);
                        self.push_current_dimstyle(i);
                    }
                    None => self
                        .command_line
                        .push_error(crate::tf!("DIMSTYLE: '{}' not found.", name).as_ref()),
                }
            }
            "RENAME" => {
                self.rename_dimstyle(i, &name, arg(2));
            }
            "DELETE" => {
                self.delete_dimstyle(i, &name);
            }
            "VARIABLES" => {
                if args.len() >= 4 {
                    self.set_dimstyle_variable(i, &name, &arg(2), &arg(3));
                    return;
                }
                let doc = &self.tabs[i].scene.session.document;
                let Some(s) = doc.dim_styles.get(&name) else {
                    self.command_line
                        .push_error(crate::tf!("DIMSTYLE: '{}' not found.", name).as_ref());
                    return;
                };
                self.command_line.push_output(&s.name.clone());
                for line in crate::app::dim_variables::dump(s) {
                    self.command_line.push_output(&line);
                }
            }
            "COMPARE" => {
                self.compare_dimstyles(i, &name, &arg(2));
            }
            _ => {
                let current = self.tabs[i]
                    .scene
                    .session.document
                    .header
                    .current_dimstyle_name
                    .clone();
                let names: Vec<String> = self.tabs[i]
                    .scene
                    .session.document
                    .dim_styles
                    .iter()
                    .filter(|style| listed(&style.name, &name))
                    .map(|style| {
                        if style.name.eq_ignore_ascii_case(&current) {
                            format!("{} (current)", style.name)
                        } else {
                            style.name.clone()
                        }
                    })
                    .collect();
                self.command_line
                    .push_output(crate::tf!("DimStyles: {}", names.join(", ")).as_ref());
            }
        }
    }

    /// -DIMSTYLE Apply on the picked dimensions.
    fn apply_dimstyle_to_picked(&mut self, i: usize) {
        let scene = &self.tabs[i].scene;
        let handles: Vec<document::Handle> = scene
            .selected_entities()
            .into_iter()
            .filter(|(handle, entity)| {
                matches!(entity, document::EntityType::Dimension(_))
                    && !scene.is_layer_locked(*handle)
            })
            .map(|(handle, _)| handle)
            .collect();
        if handles.is_empty() {
            return;
        }
        let current = scene.session.document.header.current_dimstyle_name.clone();
        self.push_undo_snapshot(i, "DIMSTYLE APPLY");
        for &handle in &handles {
            let doc = &mut self.tabs[i].scene.session.document;
            if let Some(document::EntityType::Dimension(dimension)) =
                doc.get_entity_mut(handle)
            {
                dimension.base_mut().style_name = current.clone();
            }
            crate::entities::dim_override::replace(doc, handle, Vec::new());
        }
        self.invalidate_property_targets(i, &handles);
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].dirty = true;
        self.refresh_properties();
    }

    /// -DIMSTYLE Save: the current style with its overrides under `name`.
    fn save_dimstyle_as(&mut self, i: usize, name: String) {
        let doc = &self.tabs[i].scene.session.document;
        let current = doc.header.current_dimstyle_name.clone();
        let Some(mut style) = doc.dim_styles.get(&current).cloned() else {
            self.command_line
                .push_error(crate::tf!("DIMSTYLE: '{}' not found.", current).as_ref());
            return;
        };
        // The variables changed since the style was made current are
        // part of what is saved.
        let changed = self.tabs[i].scene.annotation_edits.dim_overrides.as_ref();
        if let Some((_, values)) =
            changed.filter(|(owner, _)| owner.eq_ignore_ascii_case(&current))
        {
            crate::entities::arrowheads::edit_style(doc, &mut style, |style| {
                crate::entities::dim_override::apply_pairs(style, values)
            });
            // A text style override names its style by handle.
            if let Some(text) =
                doc.text_styles.iter().find(|text| text.handle == style.dimtxsty_handle)
            {
                style.dimtxsty = text.name.clone();
            }
        }
        style.dimdli = crate::scene::creation_style::drawing_dimdli(doc);
        let undo =
            self.begin_dim_style_undo(i, "DIMSTYLE SAVE", std::slice::from_ref(&name));
        let doc = &mut self.tabs[i].scene.session.document;
        match doc.dim_styles.get_mut(&name) {
            Some(existing) => {
                style.name = existing.name.clone();
                style.handle = existing.handle;
                *existing = style;
            }
            None => {
                style.name = name.clone();
                style.handle = doc.allocate_handle();
                let _ = doc.dim_styles.add(style);
            }
        }
        // They are the saved style's own values now.
        self.tabs[i].scene.annotation_edits.dim_overrides = None;
        self.tabs[i].dirty = true;
        self.tabs[i].scene.invalidate_dim_style_dependencies(&name);
        self.commit_dim_style_undo(i, undo);
        let _ = self.apply_ribbon_style_changed(crate::modules::StyleKey::DimStyle, name);
    }

    /// -DIMSTYLE Rename.
    fn rename_dimstyle(&mut self, i: usize, name: &str, new_name: String) {
        if new_name.trim().is_empty() {
            self.command_line.push_error(
                crate::t!("Usage: -DIMSTYLE RENAME <old> <new>").as_ref(),
            );
            return;
        }
        let Some(old_name) = self
            .tabs[i]
            .scene
            .session.document
            .dim_styles
            .iter()
            .find(|style| style.name.eq_ignore_ascii_case(name))
            .map(|style| style.name.clone())
        else {
            self.command_line.push_error(
                crate::tf!("DIMSTYLE: '{}' not found.", name).as_ref(),
            );
            return;
        };
        if self
            .tabs[i]
            .scene
            .session.document
            .dim_styles
            .iter()
            .any(|style| style.name.eq_ignore_ascii_case(&new_name))
        {
            self.command_line.push_error(
                crate::tf!("DIMSTYLE: '{}' is already in use.", new_name).as_ref(),
            );
            return;
        }
        // Whole-document snapshot: the table rekey and the restyle of
        // the dimensions using the style land in one undo step.
        self.push_undo_snapshot(i, "DIMSTYLE RENAME");
        match self
            .tabs[i]
            .scene
            .session.document
            .dim_styles
            .rename(&old_name, new_name.clone())
        {
            Ok(()) => {
                let restyle: Vec<document::Handle> = self.tabs[i]
                    .scene
                    .session.document
                    .entities()
                    .filter_map(|entity| match entity {
                        document::EntityType::Dimension(dimension)
                            if dimension.base().style_name.eq_ignore_ascii_case(&old_name) =>
                        {
                            Some(dimension.base().common.handle)
                        }
                        _ => None,
                    })
                    .collect();
                let mut restyled = 0usize;
                for handle in &restyle {
                    if let Some(document::EntityType::Dimension(dimension)) =
                        self.tabs[i].scene.session.document.get_entity_mut(*handle)
                    {
                        dimension.base_mut().style_name = new_name.clone();
                        restyled += 1;
                    }
                    self.tabs[i].scene.invalidate_dim_block_recorded(*handle);
                }
                if self.tabs[i]
                    .scene
                    .session.document
                    .header
                    .current_dimstyle_name
                    .eq_ignore_ascii_case(&old_name)
                {
                    let _ = self.apply_ribbon_style_changed(
                        crate::modules::StyleKey::DimStyle,
                        new_name.clone(),
                    );
                }
                self.tabs[i].dirty = true;
                self.tabs[i].scene.invalidate_dim_style_dependencies(&old_name);
                self.tabs[i].scene.invalidate_dim_style_dependencies(&new_name);
                self.command_line.push_output(
                    crate::tf!(
                        "DIMSTYLE: '{}' renamed to '{}'{}.",
                        old_name,
                        new_name,
                        if restyled > 0 {
                            format!(", {restyled} dimension(s) restyled")
                        } else {
                            String::new()
                        }
                    )
                    .as_ref(),
                );
            }
            Err(error) => {
                self.command_line.push_error(
                    crate::tf!("DIMSTYLE: {}.", error).as_ref(),
                );
            }
        }
    }

    /// -DIMSTYLE Delete.
    fn delete_dimstyle(&mut self, i: usize, name: &str) {
        let Some(style_name) = self
            .tabs[i]
            .scene
            .session.document
            .dim_styles
            .iter()
            .find(|style| style.name.eq_ignore_ascii_case(name))
            .map(|style| style.name.clone())
        else {
            self.command_line.push_error(
                crate::tf!("DIMSTYLE: '{}' not found.", name).as_ref(),
            );
            return;
        };
        let current = self.tabs[i]
            .scene
            .session.document
            .header
            .current_dimstyle_name
            .clone();
        if style_name.eq_ignore_ascii_case(&current) {
            self.command_line.push_error(
                crate::tf!(
                    "DIMSTYLE: '{}' is the current style and cannot be deleted.",
                    current
                )
                .as_ref(),
            );
            return;
        }
        let in_use = self.tabs[i]
            .scene
            .session.document
            .entities()
            .filter(|entity| {
                matches!(entity, document::EntityType::Dimension(dimension)
                    if dimension.base().style_name.eq_ignore_ascii_case(&style_name))
            })
            .count();
        if in_use > 0 {
            self.command_line.push_error(
                crate::tf!(
                    "DIMSTYLE: '{}' is used by {} dimension(s); delete those first.",
                    style_name,
                    in_use
                )
                .as_ref(),
            );
            return;
        }
        let pending = self.begin_dim_style_undo(
            i,
            "DIMSTYLE DELETE",
            std::slice::from_ref(&style_name),
        );
        let _ = self.tabs[i].scene.session.document.dim_styles.remove(&style_name);
        self.commit_dim_style_undo(i, pending);
        self.tabs[i].dirty = true;
        self.tabs[i].scene.invalidate_dim_style_dependencies(&style_name);
        let _ =
            self.apply_ribbon_style_changed(crate::modules::StyleKey::DimStyle, current);
        self.command_line.push_output(
            crate::tf!("DIMSTYLE: '{}' deleted.", style_name).as_ref(),
        );
    }

    /// -DIMSTYLE Variables, write form.
    fn set_dimstyle_variable(&mut self, i: usize, name: &str, variable: &str, value: &str) {
        // Write form: VARIABLES <style> <var> <value>. The value
        // goes through the shared variable table: name lookup,
        // per-variable validation and an undo step.
        let variable = variable.to_ascii_uppercase();
        let Some(style_name) = self
            .tabs[i]
            .scene
            .session.document
            .dim_styles
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
            .map(|s| s.name.clone())
        else {
            self.command_line.push_error(
                crate::tf!("DIMSTYLE: '{}' not found.", name).as_ref(),
            );
            return;
        };
        let pending = self.begin_dim_style_undo(
            i,
            "DIMSTYLE VARIABLES",
            std::slice::from_ref(&style_name),
        );
        let result = {
            let doc = &mut self.tabs[i].scene.session.document;
            // Owned lookup tables: the closures that resolve block
            // and text-style names hold nothing borrowed from the
            // document, so the style table can be borrowed mutably.
            let block_names: std::collections::HashMap<String, (document::Handle, String)> =
                doc.block_records
                    .iter()
                    .map(|record| (record.name.to_lowercase(), (record.handle, record.name.clone())))
                    .collect();
            let text_style_names: std::collections::HashMap<String, (document::Handle, String)> =
                doc.text_styles
                    .iter()
                    .map(|ts| (ts.name.to_lowercase(), (ts.handle, ts.name.clone())))
                    .collect();
            let resolve_block = move |text: &str| block_names.get(&text.to_lowercase()).cloned();
            let resolve_style = move |text: &str| text_style_names.get(&text.to_lowercase()).cloned();
            let spacing = doc.dim_styles.get(&style_name).map(|s| s.dimdli);
            let set = doc.dim_styles.get_mut(&style_name).map(|s| crate::app::dim_variables::set(
                    s,
                    &variable,
                    value.trim(),
                    &resolve_block,
                    &resolve_style,
                ));
            if let Some(was) = spacing {
                crate::scene::creation_style::follow_style_dimdli(doc, &style_name, was);
            }
            set
        };
        match result {
            Some(Ok((_old, new_value))) => {
                self.commit_dim_style_undo(i, pending);
                self.tabs[i].dirty = true;
                self.tabs[i].scene.invalidate_dim_style_dependencies(&style_name);
                let _ = self.apply_ribbon_style_changed(
                    crate::modules::StyleKey::DimStyle,
                    style_name.clone(),
                );
                self.command_line.push_output(
                    crate::tf!(
                        "DIMSTYLE: {} = {} in '{}'.",
                        variable,
                        new_value,
                        style_name
                    )
                    .as_ref(),
                );
            }
            Some(Err(reason)) => {
                self.commit_dim_style_undo(i, pending);
                self.command_line.push_error(
                    crate::tf!("DIMSTYLE: {}.", reason).as_ref(),
                );
            }
            None => {
                self.commit_dim_style_undo(i, pending);
                self.command_line.push_error(
                    crate::tf!("DIMSTYLE: '{}' not found.", style_name).as_ref(),
                );
            }
        }
    }

    /// -DIMSTYLE Compare: the variables the two styles set differently.
    fn compare_dimstyles(&mut self, i: usize, first_name: &str, second_name: &str) {
        if second_name.is_empty() {
            self.command_line.push_error(
                crate::t!("Usage: -DIMSTYLE COMPARE <first> <second>").as_ref(),
            );
            return;
        }
        let doc = &self.tabs[i].scene.session.document;
        let Some(first) = doc
            .dim_styles
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(first_name))
            .cloned()
        else {
            self.command_line.push_error(
                crate::tf!("DIMSTYLE: '{}' not found.", first_name).as_ref(),
            );
            return;
        };
        let Some(second) = doc
            .dim_styles
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(second_name))
            .cloned()
        else {
            self.command_line.push_error(
                crate::tf!("DIMSTYLE: '{}' not found.", second_name).as_ref(),
            );
            return;
        };
        let mut differences = 0;
        for variable in crate::app::dim_variables::DIM_VARIABLES {
            let var = variable.name;
            if let Some((first, second)) =
                crate::app::dim_variables::difference(&first, &second, var)
            {
                differences += 1;
                self.command_line.push_output(
                    crate::tf!(
                        "{} {} vs {}",
                        var,
                        first,
                        second
                    )
                    .as_ref(),
                );
            }
        }
        if differences == 0 {
            self.command_line.push_output(
                crate::tf!(
                    "DIMSTYLE: '{}' and '{}' are identical.",
                    first.name,
                    second.name
                )
                .as_ref(),
            );
        }
    }
}
