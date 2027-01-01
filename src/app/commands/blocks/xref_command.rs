//! XREF: the external references by typed option, `?` for the list. The
//! options are `Reload`, `Unload`, `Detach`, `Path`, `Pathtype`, `Bind`,
//! `Overlay` and `Attach`.

use super::*;

/// The name alone opens the palette (`XREF`) or asks on the command line
/// (`-XREF`), as the attaching commands do; words after it are an option.
fn start_xref(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if let Some(task) = app.dispatch_xref_attach(command_text, i) {
        return Some(task);
    }
    app.run_xref(command_text, i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["XREF", "-XREF"], start_xref));

// With words after the name, in any letter case.
inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| {
        let verb = cmd.split_whitespace().next().unwrap_or_default();
        verb.trim_start_matches('-').eq_ignore_ascii_case("XREF")
    },
    start: start_xref,
});

/// A row of the reference list: key, name, kind, and whether it is nested in
/// another reference.
type FileRow = (u64, String, crate::io::xref_model::RefKind, bool);

impl OpenCADStudio {
    /// Runs the option written after the verb; the option is read in any
    /// letter case and its arguments split on whitespace.
    fn run_xref(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let rest = words_after_verb(cmd);
        let mut parts = rest.split_whitespace();
        let op = parts.next().unwrap_or("");
        let pattern = parts.next().unwrap_or("");
        #[cfg(target_arch = "wasm32")]
        if !op.is_empty() && op != "?" {
            self.command_line.push_error(crate::t!(
                "Reference changes are not available on web — the reference list is read-only."
            ).as_ref());
            return Some(self.finish_dispatch(cmd));
        }
        // What the option leaves on the line, with the spaces in it.
        let after = rest.get(op.len()..).unwrap_or("").trim();
        if op.is_empty() || op == "?" {
            self.xref_list(i);
        } else if op.eq_ignore_ascii_case("Reload") {
            if let Some(task) = self.xref_reload(i, pattern) {
                return Some(Task::batch([task, self.finish_dispatch(cmd)]));
            }
        } else if op.eq_ignore_ascii_case("Unload") {
            self.xref_unload(i, pattern);
        } else if op.eq_ignore_ascii_case("Detach") {
            self.xref_detach(i, pattern);
        } else if op.eq_ignore_ascii_case("Path") {
            self.xref_path(i, after);
        } else if op.eq_ignore_ascii_case("Pathtype") {
            self.xref_pathtype(i, pattern, parts.next().unwrap_or(""));
        } else if op.eq_ignore_ascii_case("Bind") {
            self.xref_bind(i, pattern);
        } else if op.eq_ignore_ascii_case("Overlay") {
            self.xref_overlay(i, pattern);
        } else if op.eq_ignore_ascii_case("Attach") {
            return Some(self.xref_attach_file(i, after));
        } else {
            self.command_line.push_error(crate::tf!(
                "XREF: unknown option '{}'. Options: ? Reload Unload Detach Path Pathtype Bind Overlay Attach",
                op
            ).as_ref());
        }
        Some(self.finish_dispatch(cmd))
    }

    /// The folder of the drawing, which relative reference paths start from.
    fn drawing_folder(&self, i: usize) -> std::path::PathBuf {
        self.tabs[i]
            .current_path
            .as_ref()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| std::path::PathBuf::from("."))
    }

    /// The references whose names match `pattern`; all of them for an empty one.
    fn references_matching(
        &self,
        i: usize,
        pattern: &str,
    ) -> Vec<crate::io::xref_model::ReferenceEntry> {
        let mut entries = crate::io::xref::collect_entries_with_prev(
            &self.tabs[i].scene.session.document,
            &self.drawing_folder(i),
            self.tabs[i].xref_unloaded.as_set(),
            &self.tabs[i].xref_stat_cache.0,
        );
        entries.retain(|e| {
            pattern.is_empty()
                || pattern == "*"
                || crate::io::xref_model::wildcard_match(&e.name, pattern)
        });
        entries
    }

    fn xref_list(&mut self, i: usize) {
        // List every reference with the live status the
        // Reference Manager shows. The refresh also rebuilds the
        // automation report, so `state.xrefs` answers a status
        // query with the same rows.
        let entries = self.refresh_xref_report(i);
        if entries.is_empty() {
            self.command_line.push_output(
                crate::t!("XREF  No external references in this drawing.").as_ref(),
            );
        } else {
            self.command_line
                .push_output(crate::t!("XREF  External references:").as_ref());
            for entry in &entries {
                let path = if entry.saved_path.is_empty() {
                    "(no path)".to_string()
                } else {
                    entry.saved_path.clone()
                };
                let suffix = match entry.ref_type {
                    crate::io::xref_model::RefType::Overlay => " [Overlay]",
                    crate::io::xref_model::RefType::Attach => " [Attach]",
                };
                self.command_line.push_output(&format!(
                    "  {} — {}{} [{}]",
                    entry.name,
                    path,
                    suffix,
                    crate::ui::window::xref_manager::status_text(entry.status)
                ));
            }
            // A reference whose source is gone, or changed since
            // it was loaded, is the one thing the author must not
            // miss; the palette shows the same two states.
            let missing = entries
                .iter()
                .filter(|e| e.status == crate::io::xref_model::RefStatus::NotFound)
                .count();
            let stale = entries
                .iter()
                .filter(|e| e.status == crate::io::xref_model::RefStatus::Stale)
                .count();
            if missing > 0 {
                self.command_line.push_output(
                    crate::tf!("XREF  {} reference(s) not found.", missing).as_ref(),
                );
            }
            if stale > 0 {
                self.command_line.push_output(
                    crate::tf!(
                        "XREF  {} reference(s) stale — the source changed since it was loaded.",
                        stale
                    )
                    .as_ref(),
                );
            }
        }
    }

    /// The references a Reload of `pattern` loads again: the drawings by key,
    /// and the other files as rows of the palette.
    fn reloadable_rows(
        &mut self,
        i: usize,
        base_dir: &std::path::Path,
        pattern: &str,
    ) -> (Vec<u64>, Vec<FileRow>) {
        let entries = crate::io::xref::collect_entries_with_prev(
            &self.tabs[i].scene.session.document,
            base_dir,
            self.tabs[i].xref_unloaded.as_set(),
            &self.tabs[i].xref_stat_cache.0,
        );
        // Images, underlays and point clouds reload
        // as rows of the palette do; nested rows
        // report per-entry instead of clearing state
        // that resolve cannot rebuild.
        let mut keys = Vec::new();
        let mut file_rows = Vec::new();
        for e in &entries {
            let hit = pattern.is_empty()
                || pattern == "*"
                || crate::io::xref_model::wildcard_match(&e.name, pattern);
            if !hit {
                continue;
            }
            if e.parent_key.is_some() {
                self.command_line.push_error(crate::tf!(
                    "XREF: cannot reload nested reference '{}'. Reload it in its host drawing.",
                    e.name
                ).as_ref());
            } else if e.kind != crate::io::xref_model::RefKind::DwgXref {
                file_rows.push((e.key, e.name.clone(), e.kind, false));
            } else {
                keys.push(e.key);
            }
        }
        (keys, file_rows)
    }

    /// Takes the reloaded files' times as read, so they are not shown as
    /// changed since; only those of `reload_keys`.
    fn remember_reloaded_stats(
        &mut self,
        i: usize,
        base_dir: &std::path::Path,
        reload_keys: &[u64],
    ) {
        let fresh = crate::io::xref::collect_entries_with_prev(
            &self.tabs[i].scene.session.document,
            base_dir,
            self.tabs[i].xref_unloaded.as_set(),
            &self.tabs[i].xref_stat_cache.0,
        );
        for e in &fresh {
            if !reload_keys.contains(&e.key) {
                continue;
            }
            if e.status == crate::io::xref_model::RefStatus::Loaded {
                if let Some(m) = e.modified {
                    self.tabs[i].xref_stat_cache.insert(e.key, m);
                }
            }
        }
    }

    /// Reload all (no pattern) or the subset matching `pattern`
    /// (case-insensitive, `*`/`?` wildcards). A task means that an IFC
    /// reload runs beside the window and finishes the command's work.
    fn xref_reload(&mut self, i: usize, pattern: &str) -> Option<Task<Message>> {
        // A concrete pattern that matches no entry resolves nothing: no
        // mutation, no populate or refresh. Bare Reload and `*` keep the
        // resolve-everything path below.
        if !pattern.is_empty()
            && pattern != "*"
            && self.references_matching(i, pattern).is_empty()
        {
            self.command_line
                .push_error(crate::tf!("XREF: no references match '{}'.", pattern).as_ref());
            return None;
        }
        let Some(base_dir) = self.reference_dir(i, |entry| {
            pattern.is_empty() || crate::io::xref_model::wildcard_match(&entry.name, pattern)
        }) else {
            self.command_line.push_error(
                crate::t!(
                    "XREF  Save the drawing first to resolve relative XREF paths."
                )
                .as_ref(),
            );
            return None;
        };
        let base_dir = base_dir.as_path();
        // Reloaded keys leave the session-unloaded set
        // (so the listing agrees) with fresh stat
        // baselines on the next palette refresh.
        let (reload_keys, file_rows) = self.reloadable_rows(i, base_dir, pattern);
        // Nothing reloadable (all pattern hits were
        // nested/image rows, already reported above):
        // return before snapshot + resolve so no empty
        // undo entry is pushed and no spurious
        // no-match error follows the per-entry reports.
        self.reload_file_rows(i, &file_rows);
        if reload_keys.is_empty() && !pattern.is_empty() && pattern != "*" {
            return None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(task) = self.start_ifc_reload(Some(reload_keys.clone()), Vec::new()) {
            return Some(task);
        }
        self.push_undo_snapshot(i, "XREF-RELOAD");
        let handles: rustc_hash::FxHashSet<document::types::Handle> = self.tabs[i]
            .scene
            .session
            .document
            .block_records
            .iter()
            .filter(|br| reload_keys.contains(&br.handle.value()))
            .map(|br| br.handle)
            .collect();
        let xref_session = self.tabs[i].ifccad_session.clone();
        let (infos, upgrades) = crate::io::xref::resolve_xrefs_for_keys_with_ifc_upgrades(
            &mut self.tabs[i].scene.session.document,
            base_dir,
            &handles,
            xref_session.as_ref(),
        );
        self.finish_xref_reload_flags(i, &reload_keys, &upgrades, &infos);
        let reloaded = infos.iter().any(|info| {
            matches!(
                info.status,
                crate::io::xref::XrefStatus::Loaded | crate::io::xref::XrefStatus::Recovered
            )
        });
        if !reloaded {
            self.discard_last_undo_entry(i);
        }
        self.remember_reloaded_stats(i, base_dir, &reload_keys);
        let matched: Vec<&crate::io::xref::XrefInfo> = if pattern.is_empty() {
            infos.iter().collect()
        } else {
            infos
                .iter()
                .filter(|n| {
                    crate::io::xref_model::wildcard_match(&n.name, pattern)
                })
                .collect()
        };
        if matched.is_empty() {
            self.command_line.push_error(
                crate::tf!("XREF: no references match '{}'.", pattern).as_ref(),
            );
        } else {
            for info in matched {
                self.report_xref_status(info);
            }
        }
        if reloaded {
            self.post_ref_op(i);
        }
        None
    }

    /// Unload `pattern` (empty or `*`: all): drop merged content
    /// per reference AND record the key session-unloaded, so
    /// listings (CLI + palette) agree until a Reload clears it.
    fn xref_unload(&mut self, i: usize, pattern: &str) {
        let matched = self.references_matching(i, pattern);
        if matched.is_empty() {
            self.command_line.push_error(
                crate::tf!("XREF: no references match '{}'.", pattern).as_ref(),
            );
        } else {
            self.push_undo_snapshot(i, "XREF-UNLOAD");
            let mut done = 0usize;
            for e in matched {
                if e.parent_key.is_some() {
                    self.command_line.push_error(crate::tf!(
                        "XREF: cannot unload nested reference '{}'. Unload it in its host drawing.",
                        e.name
                    ).as_ref());
                    continue;
                }
                match crate::io::xref::unload_reference(
                    &mut self.tabs[i].scene.session.document,
                    e.key,
                ) {
                    Ok(name) => {
                        self.command_line.push_output(
                            crate::tf!("XREF: unloaded \"{}\".", name).as_ref(),
                        );
                        self.tabs[i].xref_unloaded.add(e.key);
                        done += 1;
                    }
                    Err(msg) => self.command_line.push_error(msg.as_str()),
                }
            }
            if done > 0 {
                self.post_ref_op(i);
            }
        }
    }

    /// Detach `pattern` (empty or `*`: all). Nested entries are
    /// rejected per-entry; direct ones erase instances +
    /// definition + `name|*` dependents.
    fn xref_detach(&mut self, i: usize, pattern: &str) {
        let matched = self.references_matching(i, pattern);
        if matched.is_empty() {
            self.command_line.push_error(
                crate::tf!("XREF: no references match '{}'.", pattern).as_ref(),
            );
        } else {
            self.push_undo_snapshot(i, "XREF-DETACH");
            let mut done = 0usize;
            for e in matched {
                if e.parent_key.is_some() {
                    self.command_line.push_error(crate::tf!(
                        "XREF: cannot detach nested reference '{}'. Detach it in its host drawing.",
                        e.name
                    ).as_ref());
                    continue;
                }
                match crate::io::xref::detach_reference(
                    &mut self.tabs[i].scene.session.document,
                    e.key,
                ) {
                    Ok(name) => {
                        self.command_line.push_output(
                            crate::tf!("XREF: detached \"{}\".", name).as_ref(),
                        );
                        self.tabs[i].xref_unloaded.remove(&e.key);
                        self.tabs[i].xref_stat_cache.remove(&e.key);
                        done += 1;
                    }
                    Err(msg) => self.command_line.push_error(msg.as_str()),
                }
            }
            if done > 0 {
                self.post_ref_op(i);
            }
        }
    }

    /// `Path Find <old> <new>` rewrites the prefix across all references;
    /// `Path <pattern> <new path>` stores the path as written, per reference.
    fn xref_path(&mut self, i: usize, after_op: &str) {
        if after_op
            .split_whitespace()
            .next()
            .is_some_and(|w| w.eq_ignore_ascii_case("Find"))
        {
            // Find & Replace: tokens are Find <old> <new...>
            // (`new` keeps spaces via remainder slice).
            let toks: Vec<&str> = after_op.split_whitespace().collect();
            let (old, new) = if toks.len() >= 3 {
                // Find the exact token index for old to avoid substring
                // contamination (e.g. "in" matching inside "Find").
                if let Some(idx) =
                    toks.iter().position(|t| t.eq_ignore_ascii_case(toks[1]))
                {
                    let pos = after_op.find(toks[idx]).unwrap_or(0) + toks[idx].len();
                    (toks[idx].to_string(), after_op[pos..].trim().to_string())
                } else {
                    (String::new(), String::new())
                }
            } else {
                (String::new(), String::new())
            };
            if old.is_empty() || new.is_empty() {
                self.command_line.push_error(
                    crate::t!("Usage: XREF Path Find <old> <new>").as_ref(),
                );
            } else {
                self.push_undo_snapshot(i, "XREF-PATH");
                let files = self.tabs[i].reference_files();
                let n = crate::io::xref::replace_path_prefix(
                    &mut self.tabs[i].scene.session.document,
                    &old,
                    &new,
                );
                self.command_line.push_output(
                    crate::tf!("XREF: updated {} reference(s).", n).as_ref(),
                );
                if n > 0 {
                    self.tabs[i].mark_moved_references(&files);
                    self.post_ref_op(i);
                }
            }
        } else {
            let pattern = after_op.split_whitespace().next().unwrap_or("");
            // New path keeps spaces: slice after pattern.
            let new_raw: String = if pattern.is_empty() {
                String::new()
            } else {
                after_op
                    .find(pattern)
                    .map(|p| after_op[p + pattern.len()..].trim().to_string())
                    .unwrap_or_default()
            };
            if pattern.is_empty() || new_raw.is_empty() {
                self.command_line.push_error(
                    crate::t!("Usage: XREF Path <pattern> <new path>").as_ref(),
                );
            } else {
                let matched = self.references_matching(i, pattern);
                if matched.is_empty() {
                    self.command_line.push_error(
                        crate::tf!("XREF: no references match '{}'.", pattern).as_ref(),
                    );
                } else {
                    self.push_undo_snapshot(i, "XREF-PATH");
                    let files = self.tabs[i].reference_files();
                    let mut done = 0usize;
                    for e in matched {
                        match crate::io::xref::set_ref_path(
                            &mut self.tabs[i].scene.session.document,
                            e.key,
                            &new_raw,
                        ) {
                            Ok(name) => {
                                self.command_line.push_output(
                                    crate::tf!(
                                        "XREF: Path set for \"{}\" — Reload to apply.",
                                        name
                                    )
                                    .as_ref(),
                                );
                                done += 1;
                            }
                            Err(msg) => self.command_line.push_error(msg.as_str()),
                        }
                    }
                    if done > 0 {
                        self.tabs[i].mark_moved_references(&files);
                        self.post_ref_op(i);
                    }
                }
            }
        }
    }

    /// `Pathtype <Full|Relative|None> [pattern]` (empty or `*`: all).
    fn xref_pathtype(&mut self, i: usize, kind_tok: &str, pattern: &str) {
        let pathtype = if kind_tok.eq_ignore_ascii_case("Full") {
            Some(crate::io::xref_model::Pathtype::Full)
        } else if kind_tok.eq_ignore_ascii_case("Relative") {
            Some(crate::io::xref_model::Pathtype::Relative)
        } else if kind_tok.eq_ignore_ascii_case("None") {
            Some(crate::io::xref_model::Pathtype::None)
        } else {
            None
        };
        let Some(pathtype) = pathtype else {
            self.command_line.push_error(
                crate::t!("Usage: XREF Pathtype <Full|Relative|None> [pattern]")
                    .as_ref(),
            );
            return;
        };
        let Some(host) = self.tabs[i].current_path.clone() else {
            self.command_line.push_error(
                crate::t!(
                    "XREF  Save the drawing first to resolve relative XREF paths."
                )
                .as_ref(),
            );
            return;
        };
        let matched = self.references_matching(i, pattern);
        if matched.is_empty() {
            self.command_line.push_error(
                crate::tf!(
                    "XREF: no references match '{}'.",
                    if pattern.is_empty() { "*" } else { pattern }
                )
                .as_ref(),
            );
        } else {
            self.push_undo_snapshot(i, "XREF-PATHTYPE");
            let files = self.tabs[i].reference_files();
            let mut done = 0usize;
            for e in matched {
                match crate::io::xref::apply_pathtype(
                    &mut self.tabs[i].scene.session.document,
                    e.key,
                    pathtype,
                    &host,
                ) {
                    Ok(_) => {
                        self.command_line.push_output(
                            crate::tf!(
                                "XREF: Path set for \"{}\" — Reload to apply.",
                                e.name
                            )
                            .as_ref(),
                        );
                        done += 1;
                    }
                    Err(msg) => self.command_line.push_error(msg.as_str()),
                }
            }
            if done > 0 {
                self.tabs[i].mark_moved_references(&files);
                self.post_ref_op(i);
            }
        }
    }

    /// Bind `pattern` (empty or `*`: all): fold each direct
    /// reference into a local block. Nested entries are
    /// rejected per-entry; images are collected next to the
    /// host file; PDFs report the unavailable-import error.
    fn xref_bind(&mut self, i: usize, pattern: &str) {
        let base_dir = self.drawing_folder(i);
        let matched = self.references_matching(i, pattern);
        if matched.is_empty() {
            self.command_line.push_error(
                crate::tf!("XREF: no references match '{}'.", pattern).as_ref(),
            );
        } else {
            let picked = |entry: &crate::io::xref_model::ReferenceEntry| {
                matched.iter().any(|picked| picked.key == entry.key)
            };
            if self.reference_dir(i, picked).is_none() {
                self.command_line.push_error(
                    crate::t!(
                        "XREF  Save the drawing first to resolve relative XREF paths."
                    )
                    .as_ref(),
                );
                return;
            }
            // An unsaved drawing has no folder to collect images in.
            let host_dir = self.bind_dir(i);
            self.push_undo_snapshot(i, "XREF-BIND");
            let mut done = 0usize;
            for e in matched {
                if e.parent_key.is_some() {
                    self.command_line.push_error(crate::tf!(
                        "XREF: cannot bind nested reference '{}'. Bind it in its host drawing.",
                        e.name
                    ).as_ref());
                    continue;
                }
                match crate::io::xref::bind_reference_as(
                    &mut self.tabs[i].scene.session.document,
                    e.key,
                    &base_dir,
                    &host_dir,
                    self.prefs.bind_type == 1,
                ) {
                    Ok(outcome) => {
                        if outcome.unremapped == 0 {
                            self.command_line.push_output(
                                crate::tf!("XREF: bound \"{}\".", outcome.name)
                                    .as_ref(),
                            );
                        } else {
                            self.command_line.push_output(crate::tf!(
                                "XREF: bound \"{}\" with {} unremapped style handles (see bind limitations).",
                                outcome.name, outcome.unremapped
                            ).as_ref());
                        }
                        self.tabs[i].xref_unloaded.remove(&e.key);
                        self.tabs[i].xref_stat_cache.remove(&e.key);
                        done += 1;
                    }
                    Err(msg) => self.command_line.push_error(msg.as_str()),
                }
            }
            if done > 0 {
                self.post_ref_op(i);
            }
        }
    }

    /// Overlay `pattern`: flip DWG refs to Overlay type.
    fn xref_overlay(&mut self, i: usize, pattern: &str) {
        let matched = self.references_matching(i, pattern);
        if matched.is_empty() {
            self.command_line.push_error(
                crate::tf!("XREF: no references match '{}'.", pattern).as_ref(),
            );
        } else {
            self.push_undo_snapshot(i, "XREF-OVERLAY");
            let mut done = 0usize;
            for e in matched {
                match crate::io::xref::set_ref_type(
                    &mut self.tabs[i].scene.session.document,
                    e.key,
                    crate::io::xref_model::RefType::Overlay,
                ) {
                    Ok(name) => {
                        self.command_line.push_output(
                            crate::tf!("XREF: \"{}\" set to Overlay.", name).as_ref(),
                        );
                        done += 1;
                    }
                    Err(msg) => self.command_line.push_error(msg.as_str()),
                }
            }
            if done > 0 {
                self.post_ref_op(i);
            }
        }
    }

    /// `Attach [<file>]`: no-file-arg form launches the file
    /// picker (same flow as XATTACH); a file arg threads
    /// straight into placement as the pick result.
    fn xref_attach_file(&mut self, i: usize, after: &str) -> Task<Message> {
        if after.is_empty() {
            return Task::done(Message::AttachFile(AttachFileMsg::XAttachPick));
        }
        self.start_xref_attach(
            i,
            crate::modules::insert::xattach::XrefAttachRequest {
                path: after.trim_matches('"').to_string(),
                overlay: false,
                path_type: crate::io::xref_model::Pathtype::Full,
                ignore_units: false,
            },
            crate::modules::insert::xattach::XrefPlacement::on_screen(),
            "-XREF",
        )
    }
}
