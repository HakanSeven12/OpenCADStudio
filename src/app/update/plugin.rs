//! How the application handles `PluginMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::PluginMsg;

impl OpenCADStudio {
    pub(super) fn update_plugin(&mut self, msg: PluginMsg) -> Task<Message> {
        match msg {
            PluginMsg::FileDialogResult { command, path } => {
                if let Some(path) = path {
                    // Dispatch "<command> <path>" with original case intact —
                    // the command line would upper-case the whole string and
                    // mangle case-sensitive paths on Linux/macOS.
                    let line = format!("{} {}", command, path.to_string_lossy());
                    if let Some(task) = self.defer_plugin_line(&line, || {
                        crate::app::plugin_frame::Resume::Direct(line.clone())
                    }) {
                        return task;
                    }
                    return self.dispatch_plugin_answer(&line, false);
                }
                Task::none()
            }
            // API v11: keep the active custom-grip drag's coalesced move
            // channel flowing without ever blocking the app loop on plugin
            // latency.
            #[cfg(not(target_arch = "wasm32"))]
            PluginMsg::GripPump => self.pump_plugin_grips(),
            PluginMsg::FrameDrawn => {
                self.on_plugin_frame_drawn();
                Task::none()
            }
            PluginMsg::FrameResume => self.resume_plugin_frame(),
            PluginMsg::RunWake => self.on_plugin_run_wake(),
            PluginMsg::RunCancel => {
                self.cancel_plugin_run();
                Task::none()
            }
            // ── Plugin Manager window ─────────────────────────────────────
            PluginMsg::ManagerOpen => {
                #[cfg(target_arch = "wasm32")]
                {
                    self.active_modal = Some(super::super::ModalKind::PluginManager);
                    return Task::none();
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    // Refresh the on-disk external-plugin list each time the manager
                    // opens so newly dropped-in packages show up.
                    self.plugin_ui.external_plugins = crate::plugin::external::discover();
                    self.pending.pending_plugin_approvals =
                        crate::plugin::external::collect_pending_approvals(&self.plugin_ui.external_plugins);
                    self.plugins.plugin_lockfile_error =
                        crate::plugin::external::lockfile_error_summary();
                    self.refresh_plugin_tools();
                    self.plugin_ui.marketplace_status.clear();
                    self.active_modal = Some(super::super::ModalKind::PluginManager);
                    // Fetch the curated registry and release lists for linked repos.
                    self.plugins.plugin_registry_loading = true;
                    self.plugins.plugin_registry_error = None;
                    self.plugins.plugin_registry_error_details_open = false;
                    let mut tasks = vec![self.fetch_registry_task()];
                    let release_repos: rustc_hash::FxHashSet<String> = self
                        .prefs.plugin_repos
                        .iter()
                        .cloned()
                        .chain(
                            self.plugin_ui.external_plugins
                                .iter()
                                .filter_map(|plugin| plugin.repository.clone()),
                        )
                        .collect();
                    tasks.extend(
                        release_repos
                            .into_iter()
                            .map(|r| self.fetch_releases_task(r)),
                    );
                    if self.plugin_ui.selected_plugin_repo.is_none() {
                        self.plugin_ui.selected_plugin_repo = self
                            .plugin_ui.external_plugins
                            .iter()
                            .find_map(|plugin| plugin.repository.clone())
                            .or_else(|| {
                                self.plugins.plugin_registry.first().map(|entry| entry.repo.clone())
                            })
                            .or_else(|| self.prefs.plugin_repos.first().cloned());
                    }
                    if let Some(repo) = self.plugin_ui.selected_plugin_repo.clone() {
                        if !self.plugins.plugin_readmes.contains_key(&repo)
                            && self.plugins.plugin_readme_loading.insert(repo.clone())
                        {
                            tasks.push(self.fetch_plugin_readme_task(repo));
                        }
                    }
                    Task::batch(tasks)
                }
            }
            PluginMsg::ManagerClose => {
                self.close_active_modal();
                Task::none()
            }
            PluginMsg::SetPluginEnabled(id, enabled) => {
                if enabled {
                    self.plugin_ui.disabled_plugins.remove(&id);
                } else {
                    self.plugin_ui.disabled_plugins.insert(id);
                }
                self.rebuild_ribbon_modules();
                self.persist_settings_if_changed();
                Task::none()
            }
            PluginMsg::RepoInput(s) => {
                self.plugins.plugin_repo_input = s;
                Task::none()
            }
            PluginMsg::SearchInput(s) => {
                self.plugins.plugin_search_input = s;
                Task::none()
            }
            PluginMsg::RepoAdd => {
                let Some(repo) =
                    crate::plugin::external::normalize_repository(&self.plugins.plugin_repo_input)
                else {
                    self.plugin_ui.marketplace_status =
                        crate::t!("Enter a GitHub URL or repository in owner/repo format.")
                            .into_owned();
                    return Task::none();
                };
                if self.prefs.plugin_repos.contains(&repo)
                    || self.plugins.plugin_registry.iter().any(|entry| entry.repo == repo)
                {
                    self.plugin_ui.marketplace_status =
                        crate::tf!("{repo} is already in the catalog.").into_owned();
                    self.plugin_ui.selected_plugin_repo = Some(repo.clone());
                    if !self.plugins.plugin_readmes.contains_key(&repo)
                        && self.plugins.plugin_readme_loading.insert(repo.clone())
                    {
                        return self.fetch_plugin_readme_task(repo);
                    }
                    return Task::none();
                }
                if self
                    .plugin_ui.external_plugins
                    .iter()
                    .any(|plugin| plugin.repository.as_deref() == Some(repo.as_str()))
                {
                    self.plugin_ui.marketplace_status =
                        crate::tf!("{repo} is already installed.").into_owned();
                    self.plugin_ui.selected_plugin_repo = Some(repo.clone());
                    if !self.plugins.plugin_readmes.contains_key(&repo)
                        && self.plugins.plugin_readme_loading.insert(repo.clone())
                    {
                        return self.fetch_plugin_readme_task(repo);
                    }
                    return Task::none();
                }
                self.prefs.plugin_repos.push(repo.clone());
                self.plugins.plugin_repo_input.clear();
                self.persist_settings_if_changed();
                self.plugin_ui.marketplace_status = crate::tf!("Fetching releases for {repo}…").into_owned();
                self.plugin_ui.selected_plugin_repo = Some(repo.clone());
                self.plugins.plugin_readmes.remove(&repo);
                self.plugins.plugin_readme_loading.insert(repo.clone());
                Task::batch(vec![
                    self.fetch_releases_task(repo.clone()),
                    self.fetch_plugin_readme_task(repo),
                ])
            }
            PluginMsg::RepoRemove(repo) => {
                self.prefs.plugin_repos.retain(|r| r != &repo);
                self.plugin_ui.repo_release_tags.remove(&repo);
                self.plugin_ui.repo_selected_tag.remove(&repo);
                if self.plugin_ui.selected_plugin_repo.as_deref() == Some(repo.as_str())
                    && !self.plugins.plugin_registry.iter().any(|entry| entry.repo == repo)
                {
                    self.plugin_ui.selected_plugin_repo =
                        self.plugins.plugin_registry.first().map(|entry| entry.repo.clone());
                }
                self.persist_settings_if_changed();
                Task::none()
            }
            PluginMsg::RegistryFetched(Ok(entries)) => {
                self.plugins.plugin_registry_loading = false;
                self.plugins.plugin_registry_error = None;
                self.plugins.plugin_registry_error_details_open = false;
                // Fetch releases for every curated repo so the dropdowns fill in.
                #[cfg(not(target_arch = "wasm32"))]
                {
                    if self.plugin_ui.selected_plugin_repo.is_none() {
                        self.plugin_ui.selected_plugin_repo = self
                            .plugin_ui.external_plugins
                            .iter()
                            .find_map(|plugin| {
                                plugin.repository.clone().or_else(|| {
                                    entries
                                        .iter()
                                        .find(|entry| entry.name.eq_ignore_ascii_case(&plugin.name))
                                        .map(|entry| entry.repo.clone())
                                })
                            })
                            .or_else(|| entries.first().map(|entry| entry.repo.clone()));
                    }
                    let mut tasks: Vec<_> = entries
                        .iter()
                        .map(|e| self.fetch_releases_task(e.repo.clone()))
                        .collect();
                    self.plugins.plugin_registry = entries;
                    if let Some(repo) = self.plugin_ui.selected_plugin_repo.clone() {
                        if !self.plugins.plugin_readmes.contains_key(&repo)
                            && self.plugins.plugin_readme_loading.insert(repo.clone())
                        {
                            tasks.push(self.fetch_plugin_readme_task(repo));
                        }
                    }
                    Task::batch(tasks)
                }
                #[cfg(target_arch = "wasm32")]
                {
                    self.plugins.plugin_registry = entries;
                    Task::none()
                }
            }
            PluginMsg::RegistryFetched(Err(e)) => {
                self.plugins.plugin_registry_loading = false;
                self.plugins.plugin_registry_error = Some(e);
                self.plugins.plugin_registry_error_details_open = false;
                Task::none()
            }
            PluginMsg::RegistryRetry => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.plugins.plugin_registry_loading = true;
                    self.plugins.plugin_registry_error = None;
                    self.plugins.plugin_registry_error_details_open = false;
                    self.fetch_registry_task()
                }
                #[cfg(target_arch = "wasm32")]
                Task::none()
            }
            PluginMsg::RegistryErrorDetailsToggle => {
                if self.plugins.plugin_registry_error.is_some() {
                    self.plugins.plugin_registry_error_details_open =
                        !self.plugins.plugin_registry_error_details_open;
                }
                Task::none()
            }
            PluginMsg::RegistryCopyDiagnostics => {
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(error) = &self.plugins.plugin_registry_error {
                    return iced::clipboard::write(format!(
                        "Open CAD Studio v{}\nOS: {}\nArchitecture: {}\nRegistry: {}\nError: {}",
                        env!("OCS_FULL_VERSION"),
                        std::env::consts::OS,
                        std::env::consts::ARCH,
                        crate::plugin::marketplace::REGISTRY_URL,
                        error,
                    ))
                    .discard();
                }
                Task::none()
            }
            PluginMsg::ReleasesFetched(repo, Ok(releases)) => {
                self.plugins.plugin_releases_loading.remove(&repo);
                if let Some(first) = releases.first() {
                    self.plugin_ui.repo_selected_tag
                        .entry(repo.clone())
                        .or_insert_with(|| first.tag.clone());
                }
                if self.plugin_ui.marketplace_status
                    == crate::tf!("Fetching releases for {repo}…").into_owned()
                {
                    self.plugin_ui.marketplace_status = crate::tf!(
                        "Repository added. {} installable release(s) found.",
                        releases.len()
                    )
                    .into_owned();
                }
                self.plugin_ui.repo_release_tags.insert(repo, releases);
                Task::none()
            }
            PluginMsg::ReleasesFetched(repo, Err(e)) => {
                self.plugins.plugin_releases_loading.remove(&repo);
                self.plugin_ui.marketplace_status = format!("{repo}: {e}");
                Task::none()
            }
            PluginMsg::ReleaseSelect(repo, tag) => {
                self.plugin_ui.repo_selected_tag.insert(repo, tag);
                Task::none()
            }
            PluginMsg::ReadmeSelect(repo) => {
                self.plugin_ui.selected_plugin_repo = Some(repo.clone());
                if self.plugins.plugin_readme_loading.contains(&repo) {
                    return Task::none();
                }
                if matches!(self.plugins.plugin_readmes.get(&repo), Some(Ok(_))) {
                    return Task::none();
                }
                // A second click on an error state acts as retry.
                self.plugins.plugin_readmes.remove(&repo);
                self.plugins.plugin_readme_loading.insert(repo.clone());
                self.fetch_plugin_readme_task(repo)
            }
            PluginMsg::ReadmeFetched(repo, result) => {
                self.plugins.plugin_readme_loading.remove(&repo);
                self.plugins.plugin_readmes.insert(
                    repo,
                    result.map(|source| iced::widget::markdown::Content::parse(&source)),
                );
                Task::none()
            }
            PluginMsg::Install(repo) => {
                let Some(tag) = self.plugin_ui.repo_selected_tag.get(&repo).cloned() else {
                    return Task::none();
                };
                if !self.plugins.plugin_installing.insert(repo.clone()) {
                    return Task::none();
                }
                self.plugins.plugin_installed_now.insert(repo.clone(), true);
                self.plugin_ui.marketplace_status = crate::tf!("Installing {repo} {tag}…").into_owned();
                self.install_task(repo, tag)
            }
            PluginMsg::Update(repo, tag) => {
                if !self.plugins.plugin_installing.insert(repo.clone()) {
                    return Task::none();
                }
                self.plugins.plugin_installed_now.insert(repo.clone(), false);
                self.plugin_ui.marketplace_status = crate::tf!("Updating {repo} to {tag}…").into_owned();
                self.install_task(repo, tag)
            }
            PluginMsg::Installed(repo, Ok(id)) => {
                self.plugins.plugin_installing.remove(&repo);
                self.plugin_ui.marketplace_status =
                    crate::tf!("Installed '{id}'. Restart to load it.").into_owned();
                for id in id.split(", ") {
                    self.plugins.plugin_load_errors.remove(id);
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.plugin_ui.external_plugins = crate::plugin::external::discover();
                    self.pending.pending_plugin_approvals =
                        crate::plugin::external::collect_pending_approvals(&self.plugin_ui.external_plugins);
                    self.plugins.plugin_lockfile_error =
                        crate::plugin::external::lockfile_error_summary();
                }
                Task::none()
            }
            PluginMsg::Installed(repo, Err(e)) => {
                self.plugins.plugin_installing.remove(&repo);
                self.plugins.plugin_installed_now.remove(&repo);
                self.plugin_ui.marketplace_status = crate::tf!("Install failed: {e}").into_owned();
                Task::none()
            }
            PluginMsg::Restart => {
                #[cfg(not(target_arch = "wasm32"))]
                super::super::RESTART_AFTER_EXIT.store(true, std::sync::atomic::Ordering::Relaxed);
                self.request_quit_with_block_edits()
            }
            PluginMsg::Uninstall(id) => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    // Stop the plugin runner first so Windows releases the DLL
                    // and allows the package directory to be deleted.
                    if !crate::plugin::external::remove_plugin(&id) {
                        self.plugin_ui.marketplace_status =
                            crate::tf!("Uninstall failed: plugin '{id}' did not stop in time")
                                .into_owned();
                        return Task::none();
                    }
                    match crate::plugin::external::uninstall(&id) {
                        Ok(()) => {
                            self.plugin_ui.marketplace_status =
                                crate::tf!("Uninstalled '{id}'.").into_owned();
                            self.plugins.plugin_load_errors.remove(&id);
                            self.plugin_ui.loaded_plugin_ids.remove(&id);
                            self.pending.pending_plugin_approvals.retain(|a| a.id != id);
                            self.rebuild_ribbon_modules();
                            self.plugin_ui.external_plugins = crate::plugin::external::discover();
                        }
                        Err(e) => {
                            self.plugin_ui.marketplace_status =
                                crate::tf!("Uninstall failed: {e}").into_owned();
                        }
                    }
                }
                #[cfg(target_arch = "wasm32")]
                let _ = id;
                Task::none()
            }
            PluginMsg::Approve {
                id,
                expected_sha256,
            } => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.plugin_ui.external_plugins = crate::plugin::external::discover();
                    if let Some(plugin) = self
                        .plugin_ui.external_plugins
                        .iter()
                        .find(|plugin| plugin.id == id)
                        .cloned()
                    {
                        match crate::plugin::external::approve_plugin(&plugin, &expected_sha256) {
                            Ok(_) => {
                                self.plugins.plugin_load_errors.remove(&id);
                                self.plugin_ui.marketplace_status = crate::t!(
                                    "Approved '%{id}'. Restart to load.",
                                    id = id
                                )
                                .into_owned();
                            }
                            Err(err) => {
                                self.plugin_ui.marketplace_status = crate::t!(
                                    "Approval failed for '%{id}': %{error}",
                                    id = id,
                                    error = err
                                )
                                .into_owned();
                            }
                        }
                    }
                    self.pending.pending_plugin_approvals =
                        crate::plugin::external::collect_pending_approvals(&self.plugin_ui.external_plugins);
                    self.plugins.plugin_lockfile_error =
                        crate::plugin::external::lockfile_error_summary();
                    if self.pending.pending_plugin_approvals.is_empty()
                        && self.focus_dialog(super::super::ModalKind::PluginConsent)
                    {
                        self.close_active_modal();
                    }
                }
                #[cfg(target_arch = "wasm32")]
                let _ = (id, expected_sha256);
                Task::none()
            }
            PluginMsg::LockfileReset => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    match crate::plugin::external::reset_lockfile() {
                        Ok(_) => {
                            self.plugins.plugin_load_errors
                                .retain(|_, err| !err.starts_with("plugin_lockfile_error:"));
                            self.plugin_ui.external_plugins = crate::plugin::external::discover();
                            self.pending.pending_plugin_approvals =
                                crate::plugin::external::collect_pending_approvals(
                                    &self.plugin_ui.external_plugins,
                                );
                            self.plugins.plugin_lockfile_error =
                                crate::plugin::external::lockfile_error_summary();
                            self.plugin_ui.marketplace_status = crate::t!(
                                "Reset plugin.lock.json (backed up previous file)."
                            )
                            .into_owned();
                        }
                        Err(err) => {
                            self.plugin_ui.marketplace_status = crate::t!(
                                "Failed to reset plugin.lock.json: %{error}",
                                error = err
                            )
                            .into_owned();
                        }
                    }
                }
                Task::none()
            }
            PluginMsg::ConsentDismiss => {
                if self.focus_dialog(super::super::ModalKind::PluginConsent) {
                    self.close_active_modal();
                }
                Task::none()
            }
        }
    }
}
