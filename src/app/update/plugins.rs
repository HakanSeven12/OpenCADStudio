//! How the application handles plugins: the plugin manager, plugin dialogs and plugin dock panels.

use super::*;
use crate::ui::messages::PluginMsg;
use crate::ui::window::plugin_dialog::PluginDialogMsg;
use crate::ui::window::plugin_panel::PluginPanelMsg;

// ── plugin ──
// How the application handles `PluginMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    /// What the Plugin Manager shows of the marketplace.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn plugin_market(
        &self,
    ) -> crate::ui::window::plugin_manager::MarketView<'_> {
        crate::ui::window::plugin_manager::MarketView {
            registry: &self.plugins.plugin_registry,
            registry_loading: self.plugins.plugin_registry_loading,
            registry_error: self.plugins.plugin_registry_error.as_deref(),
            registry_error_details_open: self.plugins.plugin_registry_error_details_open,
            input: &self.plugins.plugin_repo_input,
            search: &self.plugins.plugin_search_input,
            repos: &self.prefs.plugin_repos,
            release_tags: &self.plugin_ui.repo_release_tags,
            selected_tag: &self.plugin_ui.repo_selected_tag,
            selected_repo: self.plugin_ui.selected_plugin_repo.as_deref(),
            readmes: &self.plugins.plugin_readmes,
            readme_loading: &self.plugins.plugin_readme_loading,
            releases_loading: &self.plugins.plugin_releases_loading,
            installing: &self.plugins.plugin_installing,
            installed_now: &self.plugins.plugin_installed_now,
            ai_tools: self
                .plugins
                .plugin_tools
                .iter()
                .map(|(id, tools)| (id.clone(), tools.iter().map(|t| t.name.clone()).collect()))
                .collect(),
            status: &self.plugin_ui.marketplace_status,
            pending_approvals: &self.pending.pending_plugin_approvals,
            lockfile_error: self.plugins.plugin_lockfile_error.as_deref(),
        }
    }

    /// Fetch the releases of the add-ons this host refused at startup for
    /// their wire schema, so that a matching one is installed as soon as it
    /// is known. Only add-ons the user approved and has not turned off.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn update_refused_plugins(&mut self) -> Task<Message> {
        use crate::plugin::external::{PluginTrustState, evaluate_plugin_trust_on_disk};
        let repos: rustc_hash::FxHashSet<String> = self
            .refused_plugins()
            .filter(|plugin| {
                matches!(evaluate_plugin_trust_on_disk(plugin), PluginTrustState::Approved { .. })
            })
            .filter_map(|plugin| plugin.repository.clone())
            .collect();
        self.plugins.plugin_updates_due = repos.clone();
        Task::batch(repos.into_iter().map(|repo| self.fetch_releases_task(repo)))
    }

    /// The installed add-ons that did not load because they were built for a
    /// host of another wire schema.
    #[cfg(not(target_arch = "wasm32"))]
    fn refused_plugins(&self) -> impl Iterator<Item = &crate::plugin::external::ExternalPlugin> {
        self.plugin_ui.external_plugins.iter().filter(|plugin| {
            !plugin.bundled
                && !self.plugin_ui.disabled_plugins.contains(&plugin.id)
                && self
                    .plugins
                    .plugin_load_errors
                    .get(&plugin.id)
                    .is_some_and(|e| ocs_plugin_api::version_info::is_wire_schema_mismatch(e))
        })
    }

    /// Load an installed add-on into this session, in place of its running
    /// copy if it has one.
    #[cfg(not(target_arch = "wasm32"))]
    fn load_plugin_now(&mut self, id: &str) -> bool {
        match crate::plugin::external::reload_plugin(id, self) {
            Ok(loaded) => {
                self.plugins.plugin_load_errors.remove(&loaded);
                self.plugin_ui.loaded_plugin_ids.insert(loaded);
                self.refresh_plugin_tools();
                self.rebuild_ribbon_modules();
                true
            }
            Err(e) => {
                self.plugin_ui.marketplace_status =
                    crate::tf!("Plugin '{id}' failed to load: {e}").into_owned();
                self.plugins.plugin_load_errors.insert(id.to_string(), e);
                false
            }
        }
    }

    pub(super) fn update_plugin(&mut self, msg: PluginMsg) -> Task<Message> {
        match msg {
            PluginMsg::FileDialogResult { command, path } => self.on_plugin_file_dialog_result(command, path),
            // API v11: keep the active custom-grip drag's coalesced move
            // channel flowing without ever blocking the app loop on plugin
            // latency.
            #[cfg(not(target_arch = "wasm32"))]
            PluginMsg::GripPump => {
                self.plugins.plugin_grip_pump_armed = false;
                self.pump_plugin_grips()
            }
            PluginMsg::FrameDrawn => {
                self.plugins.plugin_frame_stalled = false;
                self.on_plugin_frame_drawn();
                Task::none()
            }
            PluginMsg::FrameTimeout => {
                self.on_plugin_frame_timeout();
                Task::none()
            }
            PluginMsg::FrameResume => self.resume_plugin_frame(),
            PluginMsg::RunWake => self.on_plugin_run_wake(),
            #[cfg(not(target_arch = "wasm32"))]
            PluginMsg::SheetSetupsWake => self.on_sheet_setups_wake(),
            #[cfg(not(target_arch = "wasm32"))]
            PluginMsg::SheetSetupsLate(asked) => {
                self.on_sheet_setups_late(asked);
                Task::none()
            }
            #[cfg(target_arch = "wasm32")]
            PluginMsg::SheetSetupsWake | PluginMsg::SheetSetupsLate(_) => Task::none(),
            PluginMsg::RunCancel => {
                self.cancel_plugin_run();
                Task::none()
            }
            // ── Plugin Manager window ─────────────────────────────────────
            PluginMsg::ManagerOpen => self.on_plugin_manager_open(),
            PluginMsg::ManagerClose => {
                self.close_active_modal();
                Task::none()
            }
            PluginMsg::SetPluginEnabled(id, enabled) => self.on_plugin_set_plugin_enabled(id, enabled),
            PluginMsg::RepoInput(s) => {
                self.plugins.plugin_repo_input = s;
                self.plugins.plugin_list_keys.active = false;
                Task::none()
            }
            PluginMsg::SearchInput(s) => {
                self.plugins.plugin_search_input = s;
                self.plugins.plugin_list_keys.active = false;
                Task::none()
            }
            PluginMsg::RepoAdd => self.on_plugin_repo_add(),
            PluginMsg::RepoRemove(repo) => self.on_plugin_repo_remove(repo),
            PluginMsg::RegistryFetched(Ok(entries)) => self.on_plugin_registry_fetched(entries),
            PluginMsg::RegistryFetched(Err(e)) => {
                self.plugins.plugin_registry_loading = false;
                self.plugins.plugin_registry_error = Some(e);
                self.plugins.plugin_registry_error_details_open = false;
                Task::none()
            }
            PluginMsg::RegistryRetry => self.on_plugin_registry_retry(),
            PluginMsg::RegistryErrorDetailsToggle => self.on_plugin_registry_error_details_toggle(),
            PluginMsg::RegistryCopyDiagnostics => self.on_plugin_registry_copy_diagnostics(),
            PluginMsg::ReleasesFetched(repo, Ok(releases)) => self.on_plugin_releases_fetched(repo, releases),
            PluginMsg::ReleasesFetched(repo, Err(e)) => {
                self.plugins.plugin_releases_loading.remove(&repo);
                self.plugin_ui.marketplace_status = format!("{repo}: {e}");
                Task::none()
            }
            PluginMsg::ReleaseSelect(repo, tag) => {
                self.plugin_ui.repo_selected_tag.insert(repo, tag);
                Task::none()
            }
            PluginMsg::ReadmeSelect(repo) => self.on_plugin_readme_select(repo),
            PluginMsg::ReadmeFetched(repo, result) => self.on_plugin_readme_fetched(repo, result),
            PluginMsg::Install(repo) => self.on_plugin_install(repo),
            PluginMsg::Update(repo, tag) => self.on_plugin_update(repo, tag),
            PluginMsg::Installed(repo, Ok(id)) => self.on_plugin_installed(repo, id),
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
            PluginMsg::Uninstall(id) => self.on_plugin_uninstall(id),
            PluginMsg::Approve {
                id,
                expected_sha256,
            } => self.on_plugin_approve(id, expected_sha256),
            PluginMsg::LockfileReset => self.on_plugin_lockfile_reset(),
            PluginMsg::ConsentDismiss => {
                if self.focus_dialog(super::super::ModalKind::PluginConsent) {
                    self.close_active_modal();
                }
                Task::none()
            }
        }
    }

    /// Enable (`true`) or disable (`false`) the plugin with this id.
    fn on_plugin_set_plugin_enabled(&mut self, id: String, enabled: bool) -> Task<Message> {
        if enabled {
            self.plugin_ui.disabled_plugins.remove(&id);
        } else {
            self.plugin_ui.disabled_plugins.insert(id);
        }
        self.rebuild_ribbon_modules();
        self.persist_settings_if_changed();
        Task::none()
    }

    /// Retry the curated registry request after a connection failure.
    fn on_plugin_registry_retry(&mut self) -> Task<Message> {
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

    /// Expand or collapse raw registry error details.
    fn on_plugin_registry_error_details_toggle(&mut self) -> Task<Message> {
        if self.plugins.plugin_registry_error.is_some() {
            self.plugins.plugin_registry_error_details_open =
                !self.plugins.plugin_registry_error_details_open;
        }
        Task::none()
    }

    /// A GitHub README fetch finished (`repo`, Markdown or error).
    fn on_plugin_readme_fetched(
        &mut self,
        repo: String,
        result: Result<String, String>,
    ) -> Task<Message> {
        self.plugins.plugin_readme_loading.remove(&repo);
        self.plugins.plugin_readmes.insert(
            repo,
            result.map(|source| iced::widget::markdown::Content::parse(&source)),
        );
        Task::none()
    }

    /// Install the selected release of `owner/repo`.
    fn on_plugin_install(&mut self, repo: String) -> Task<Message> {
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

    /// Install a specific newer release from an installed plugin card.
    fn on_plugin_update(&mut self, repo: String, tag: String) -> Task<Message> {
        if !self.plugins.plugin_installing.insert(repo.clone()) {
            return Task::none();
        }
        self.plugins.plugin_installed_now.insert(repo.clone(), false);
        self.plugin_ui.marketplace_status = crate::tf!("Updating {repo} to {tag}…").into_owned();
        self.install_task(repo, tag)
    }

    /// Result of a plugin-requested file or folder picker
    /// (`ModuleEvent::PluginFileDialog` / `PluginFolderDialog`).
    /// `path` is `None` when the user cancels. On `Some`, the host dispatches
    /// `"<command> <path>"` to the plugins with original case preserved.
    fn on_plugin_file_dialog_result(
        &mut self,
        command: String,
        path: Option<std::path::PathBuf>,
    ) -> Task<Message> {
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

    fn on_plugin_manager_open(&mut self) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        {
            self.active_modal = Some(super::super::ModalKind::PluginManager);
            return Task::none();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.plugins.plugin_list_keys.active = false;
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

    /// Link the repository currently in the text field.
    fn on_plugin_repo_add(&mut self) -> Task<Message> {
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

    /// Unlink a repository.
    fn on_plugin_repo_remove(&mut self, repo: String) -> Task<Message> {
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

    /// The curated registry was fetched.
    fn on_plugin_registry_fetched(
        &mut self,
        entries: Vec<crate::plugin_catalog::RegistryEntry>,
    ) -> Task<Message> {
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

    /// Copy registry URL, platform, version, and raw error details.
    fn on_plugin_registry_copy_diagnostics(&mut self) -> Task<Message> {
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

    /// Installable releases and manifest API versions fetched for `owner/repo`.
    fn on_plugin_releases_fetched(
        &mut self,
        repo: String,
        releases: Vec<crate::plugin_catalog::ReleaseInfo>,
    ) -> Task<Message> {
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
        #[cfg(not(target_arch = "wasm32"))]
        if self.plugins.plugin_updates_due.remove(&repo) {
            let update = self
                .refused_plugins()
                .filter(|plugin| plugin.repository.as_ref() == Some(&repo))
                .find_map(|plugin| {
                    crate::ui::window::plugin_manager::newest_update(&plugin.version, &releases)
                });
            self.plugin_ui.repo_release_tags.insert(repo.clone(), releases);
            return match update {
                Some(tag) => self.update_plugin(PluginMsg::Update(repo, tag)),
                None => Task::none(),
            };
        }
        self.plugin_ui.repo_release_tags.insert(repo, releases);
        Task::none()
    }

    /// Select a plugin source and show its GitHub README in the detail pane.
    fn on_plugin_readme_select(&mut self, repo: String) -> Task<Message> {
        self.plugins.plugin_list_keys.active = true;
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

    /// Result of installing `owner/repo`: the plugin id, or an error message.
    fn on_plugin_installed(&mut self, repo: String, id: String) -> Task<Message> {
        self.plugins.plugin_installing.remove(&repo);
        self.plugin_ui.marketplace_status =
            crate::tf!("Installed '{id}'. Restart to load it.").into_owned();
        // An add-on refused for its wire schema has no copy running
        // whose commands or dialogs a reload would cut off.
        #[cfg(not(target_arch = "wasm32"))]
        let refused: Vec<String> = self
            .refused_plugins()
            .map(|plugin| plugin.id.clone())
            .filter(|refused| id.split(", ").any(|id| id == refused))
            .collect();
        for id in id.split(", ") {
            self.plugins.plugin_load_errors.remove(id);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.plugin_ui.external_plugins = crate::plugin::external::discover();
            let mut loaded = Vec::new();
            for id in &refused {
                if self.load_plugin_now(id) {
                    loaded.extend(
                        self.plugin_ui
                            .external_plugins
                            .iter()
                            .find(|plugin| &plugin.id == id)
                            .map(|plugin| format!("{} {}", plugin.name, plugin.version)),
                    );
                }
            }
            if !loaded.is_empty() {
                let names = loaded.join(", ");
                self.command_line
                    .push_info(&crate::tr!("view", "update-plugins-done", names = names));
            }
            if loaded.len() == id.split(", ").count() {
                self.plugins.plugin_installed_now.remove(&repo);
                self.plugin_ui.marketplace_status.clear();
            }
            // Nothing left to say at startup: the add-ons are back.
            if !loaded.is_empty()
                && self.active_modal != Some(super::super::ModalKind::PluginManager)
                && self
                    .plugins
                    .plugin_load_errors
                    .values()
                    .all(|e| crate::plugin::external::is_consent_hold_error(e))
            {
                self.pending
                    .pending_startup_modals
                    .retain(|kind| *kind != super::super::ModalKind::PluginManager);
            }
            self.pending.pending_plugin_approvals =
                crate::plugin::external::collect_pending_approvals(&self.plugin_ui.external_plugins);
            self.plugins.plugin_lockfile_error =
                crate::plugin::external::lockfile_error_summary();
        }
        Task::none()
    }

    /// Delete an installed plugin's folder (effective next restart).
    fn on_plugin_uninstall(&mut self, id: String) -> Task<Message> {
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

    /// Record user consent for a third-party plugin's shown SHA-256 in `plugin.lock.json` (loads on restart).
    fn on_plugin_approve(&mut self, id: String, expected_sha256: String) -> Task<Message> {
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
                    Ok(_) if self.plugin_ui.disabled_plugins.contains(&id) => {
                        self.plugins.plugin_load_errors.remove(&id);
                        self.plugin_ui.marketplace_status = crate::t!(
                            "Approved '%{id}'. Restart to load.",
                            id = id
                        )
                        .into_owned();
                    }
                    // Load the approved library now (#5195): a rebuilt
                    // plugin replaces its running copy in place.
                    Ok(_) => {
                        if self.load_plugin_now(&id) {
                            self.plugin_ui.marketplace_status.clear();
                        }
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

    /// Back up an unreadable/corrupt `plugin.lock.json` and start a fresh lockfile.
    fn on_plugin_lockfile_reset(&mut self) -> Task<Message> {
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
}

// ── plugin_dialog ──
// How the application handles `PluginDialogMsg`, the messages of `crate::ui::window::plugin_dialog`.

impl OpenCADStudio {
    pub(super) fn update_plugin_dialog(&mut self, msg: PluginDialogMsg) -> Task<Message> {
        let person_only = match &self.plugins.plugin_dialog_state {
            Some(state) => msg.used_control().filter(|id| state.def.person_only.iter().any(|kept| kept == id)),
            None => None,
        };
        if person_only.is_some_and(|id| self.control_refuses_person_only(id)) {
            return Task::none();
        }
        let msg = match self.plugins.plugin_dialog_state.as_mut() {
            Some(state) => match state.edit(msg) {
                Ok(Some((id, action, value))) => {
                    return self.dispatch_plugin_dialog_action(id, action.to_string(), value);
                }
                Ok(None) => return Task::none(),
                Err(msg) => *msg,
            },
            None => msg,
        };
        match msg {
            PluginDialogMsg::ListSelect(id, idx) => self.on_plugin_dialog_list_select(id, idx),
            PluginDialogMsg::ListToggle(id, idx) => {
                let Some(state) = &self.plugins.plugin_dialog_state else {
                    return Task::none();
                };
                let text = state.choice_option_text(&id, idx);
                let value = ocs_plugin_api::dialog::DialogValue::Choice { index: idx, text };
                self.dispatch_plugin_dialog_action(id, "toggle".to_string(), Some(value))
            }
            // The row alone, whatever a multi-select list has checked.
            PluginDialogMsg::ListRightClick(id, idx) => self.on_plugin_dialog_list_right_click(id, idx),
            PluginDialogMsg::FilePick(id) => self.on_plugin_dialog_file_pick(id),
            PluginDialogMsg::FilePicked(id, path) => self.on_plugin_dialog_file_picked(id, path),
            PluginDialogMsg::Date(id, msg) => self.on_plugin_dialog_date(id, msg),
            PluginDialogMsg::ButtonClick(id, action) => self.on_plugin_dialog_button_click(id, action),
            PluginDialogMsg::ControlEvent(id, action, val) => {
                // The answer to an earlier event can have changed the window.
                use ocs_plugin_api::dialog::DialogValue;
                let dialog = self.plugins.plugin_dialog_state.as_ref();
                let is_on = dialog.is_some_and(|dialog| dialog.pointer_use(&id).is_some());
                if !is_on && matches!(val, Some(DialogValue::PreviewPoints(_))) {
                    return Task::none();
                }
                self.dispatch_plugin_dialog_action(id, action, val)
            }
            PluginDialogMsg::Submit => self.on_plugin_dialog_submit_pressed(),
            PluginDialogMsg::Cancel => self.on_plugin_dialog_cancel(),
            PluginDialogMsg::TableRowClick(id, row) => self.table_row_pressed(None, id, row),
            PluginDialogMsg::HostPickerOpen(table) => self.host_picker_opened(None, table),
            // `PluginDialogState::edit` applied the rest, or no dialog is open.
            _ => Task::none(),
        }
    }

    /// ListBox row click in a plugin modal dialog control (API v37).
    fn on_plugin_dialog_list_select(&mut self, id: String, idx: usize) -> Task<Message> {
        let row = ocs_plugin_api::dialog::list_row_id(&id, idx);
        if self
            .plugins
            .plugin_dialog_state
            .as_ref()
            .is_some_and(|state| state.disabled_controls.contains(&row))
        {
            return Task::none();
        }
        let is_double_click = self.list_double_click(id.clone(), idx);
        if let Some(state) = &mut self.plugins.plugin_dialog_state {
            let is_multi = state.is_listbox_multi(&id);
            let val = if is_multi {
                let entry = state.multi_choice_values.entry(id.clone()).or_default();
                if !is_double_click {
                    toggle_row(entry, idx);
                }
                let indices = entry.clone();
                let texts = indices
                    .iter()
                    .map(|&i| state.choice_option_text(&id, i))
                    .collect();
                ocs_plugin_api::dialog::DialogValue::MultiChoice { indices, texts }
            } else {
                state.choice_values.insert(id.clone(), idx);
                let opt_text = state.choice_option_text(&id, idx);
                ocs_plugin_api::dialog::DialogValue::Choice {
                    index: idx,
                    text: opt_text,
                }
            };
            let action = if is_double_click {
                "double_click"
            } else {
                "change"
            };
            return self.dispatch_plugin_dialog_action(id, action.to_string(), Some(val));
        }
        Task::none()
    }

    /// A right-click on a ListBox row (API v90).
    fn on_plugin_dialog_list_right_click(&mut self, id: String, idx: usize) -> Task<Message> {
        let row = ocs_plugin_api::dialog::list_row_id(&id, idx);
        let Some(state) = &mut self.plugins.plugin_dialog_state else {
            return Task::none();
        };
        if state.disabled_controls.contains(&row) {
            return Task::none();
        }
        if !state.is_listbox_multi(&id) {
            state.choice_values.insert(id.clone(), idx);
        }
        let text = state.choice_option_text(&id, idx);
        let value = ocs_plugin_api::dialog::DialogValue::Choice { index: idx, text };
        self.dispatch_plugin_dialog_action(id, "right_click".to_string(), Some(value))
    }

    /// User clicked Browse on a file picker control in a plugin modal dialog.
    fn on_plugin_dialog_file_pick(&mut self, id: String) -> Task<Message> {
        use crate::ui::window::plugin_dialog::{pick_target, PickTarget};
        let (target, start) = match &self.plugins.plugin_dialog_state {
            Some(state) => (
                state
                    .def
                    .rows
                    .iter()
                    .find_map(|r| pick_target(&r.controls, &id)),
                state.file_values.get(&id).map(std::path::PathBuf::from),
            ),
            None => (None, None),
        };
        let target = target.unwrap_or(PickTarget::File {
            save: false,
            filter_name: String::new(),
            extensions: Vec::new(),
        });
        let id_clone = id.clone();
        self.run_plugin_file_pick(target, start, move |path| {
            Message::PluginDialog(PluginDialogMsg::FilePicked(id_clone, path))
        })
    }

    /// File chosen from OS dialog for a file picker control.
    fn on_plugin_dialog_file_picked(
        &mut self,
        id: String,
        path: Option<std::path::PathBuf>,
    ) -> Task<Message> {
        if let Some(p) = path {
            let path_str = p.to_string_lossy().to_string();
            if let Some(state) = &mut self.plugins.plugin_dialog_state {
                state.file_values.insert(id.clone(), path_str.clone());
            }
            return self.dispatch_plugin_dialog_action(
                id,
                "pick".to_string(),
                Some(ocs_plugin_api::dialog::DialogValue::FilePath(path_str)),
            );
        }
        Task::none()
    }

    /// The calendar of a date field in a plugin modal dialog (API v33).
    fn on_plugin_dialog_date(
        &mut self,
        id: String,
        msg: crate::ui::window::date_field::DateMsg,
    ) -> Task<Message> {
        let Some(state) = &mut self.plugins.plugin_dialog_state else {
            return Task::none();
        };
        let dismissed = msg == crate::ui::window::date_field::DateMsg::Close
            && state
                .open_calendar
                .as_ref()
                .is_some_and(|(o, _, _)| *o == id);
        if dismissed {
            self.start_page.calendar_dismissed = Some(iced::time::Instant::now());
        }
        let Some(state) = &mut self.plugins.plugin_dialog_state else {
            return Task::none();
        };
        let controls: Vec<_> = state
            .def
            .rows
            .iter()
            .flat_map(|r| r.controls.iter().cloned())
            .collect();
        match crate::ui::window::date_field::step(
            &mut state.open_calendar,
            &mut state.text_values,
            &controls,
            &id,
            msg,
        ) {
            Some(picked) => self.dispatch_plugin_dialog_action(
                id,
                "pick".to_string(),
                Some(ocs_plugin_api::dialog::DialogValue::Text(picked)),
            ),
            None => Task::none(),
        }
    }

    fn on_plugin_dialog_button_click(
        &mut self,
        id: String,
        action: Option<String>,
    ) -> Task<Message> {
        if let Some(form) = self.tool_form() {
            return self.tool_form_event(form, id, action.unwrap_or_else(|| "click".into()), None);
        }
        let Some(tab_idx) = self.dialog_response_tab() else { return Task::none() };
        let action_for_event = action.clone().unwrap_or_else(|| "click".to_string());
        let (action_resp, panel_updates, dialog_meta) =
            if let Some(state) = &self.plugins.plugin_dialog_state {
                let current_values = state.collect_response_map();
                let dialog_title = state.def.title.clone();
                let owner_plugin_id = state.plugin_id.clone();
                let owner_command_id = state.command_id;
                let event = ocs_plugin_api::dialog::DialogEvent {
                    control_id: id.clone(),
                    action: action_for_event,
                    value: None,
                    current_values: current_values.clone(),
                };
                if let Some((resp, updates)) = self.run_dialog_action(tab_idx, event) {
                    (
                        Some(resp),
                        updates,
                        Some((
                            dialog_title,
                            owner_plugin_id,
                            owner_command_id,
                            current_values,
                        )),
                    )
                } else {
                    (
                        None,
                        Vec::new(),
                        Some((
                            dialog_title,
                            owner_plugin_id,
                            owner_command_id,
                            current_values,
                        )),
                    )
                }
            } else {
                (None, Vec::new(), None)
            };

        let had_pending_updates = !panel_updates.is_empty();
        self.apply_panel_or_dialog_updates(panel_updates);

        match action_resp {
            Some(ocs_plugin_api::dialog::DialogActionResponse::UpdateValues(values)) => {
                if let Some(state) = &mut self.plugins.plugin_dialog_state {
                    state.update_values(values);
                }
                return Task::none();
            }
            Some(ocs_plugin_api::dialog::DialogActionResponse::ReplaceDialog(new_def)) => {
                self.replace_plugin_dialog(*new_def);
                return Task::none();
            }
            Some(ocs_plugin_api::dialog::DialogActionResponse::Submit) => {
                return self.on_plugin_dialog_submit();
            }
            Some(ocs_plugin_api::dialog::DialogActionResponse::Close) => {
                return self.on_plugin_dialog_cancel();
            }
            Some(ocs_plugin_api::dialog::DialogActionResponse::None) | None => {
                if had_pending_updates {
                    return Task::none();
                }
            }
        }

        // Fall back to the panel button click path when on_dialog_action returns None.
        let action_str = action.unwrap_or_default();
        let lower = action_str.to_ascii_lowercase();
        if lower == "close" || lower == "hide" {
            return self.on_plugin_dialog_cancel();
        } else if lower == "clear" {
            if let Some(state) = &mut self.plugins.plugin_dialog_state {
                for rows in state.table_values.values_mut() {
                    rows.clear();
                }
            }
            if let Some((dialog_title, owner_plugin_id, owner_command_id, current_values)) =
                &dialog_meta
            {
                crate::plugin::v4_support::publish_panel_action_to_plugin(
                    owner_plugin_id.as_deref(),
                    *owner_command_id,
                    dialog_title.clone(),
                    id,
                    "clear".to_string(),
                    Some(ocs_plugin_api::dialog::DialogValue::Fields(
                        current_values.clone(),
                    )),
                );
            }
            return Task::none();
        } else if lower == "reset" {
            if let Some(state) = &mut self.plugins.plugin_dialog_state {
                state.reset_values();
            }
            if let Some((dialog_title, owner_plugin_id, owner_command_id, current_values)) =
                &dialog_meta
            {
                crate::plugin::v4_support::publish_panel_action_to_plugin(
                    owner_plugin_id.as_deref(),
                    *owner_command_id,
                    dialog_title.clone(),
                    id,
                    "reset".to_string(),
                    Some(ocs_plugin_api::dialog::DialogValue::Fields(
                        current_values.clone(),
                    )),
                );
            }
            return Task::none();
        }

        // A button whose action names a command runs it, as panel
        // buttons do; a plain button is a click event for the plugin.
        if !action_str.is_empty() {
            return self.dispatch_command(&action_str);
        }
        if let Some((dialog_title, owner_plugin_id, owner_command_id, current_values)) =
            &dialog_meta
        {
            crate::plugin::v4_support::publish_panel_action_to_plugin(
                owner_plugin_id.as_deref(),
                *owner_command_id,
                dialog_title.clone(),
                id,
                "click".to_string(),
                Some(ocs_plugin_api::dialog::DialogValue::Fields(
                    current_values.clone(),
                )),
            );
        }
        Task::none()
    }

    /// Submit / OK clicked in a plugin modal dialog.
    fn on_plugin_dialog_submit_pressed(&mut self) -> Task<Message> {
        let Some(tab_idx) = self.dialog_response_tab() else { return Task::none() };
        let has_dialog_cmd = self
            .tabs
            .get(tab_idx)
            .and_then(|t| t.active_cmd.as_ref())
            .and_then(|c| c.dialog_command())
            .is_some();
        let should_validate = (has_dialog_cmd || self.tool_form().is_some())
            && self
                .plugins
                .plugin_dialog_state
                .as_ref()
                .is_some_and(|s| s.def.validate_on_submit);
        if should_validate {
            return self.dispatch_plugin_dialog_action(
                ocs_plugin_api::dialog::CONFIRM_ID.to_string(),
                "submit".to_string(),
                None,
            );
        }
        self.on_plugin_dialog_submit()
    }
}

// ── plugin_panel ──
// How the application handles `PluginPanelMsg`, the messages of `crate::ui::window::plugin_panel`.

impl OpenCADStudio {
    pub(super) fn update_plugin_panel(&mut self, msg: PluginPanelMsg) -> Task<Message> {
        let person_only = msg.used_control().filter(|(panel, id)| {
            let panel = self.plugin_panels.get(*panel);
            panel.is_some_and(|panel| panel.def.person_only.iter().any(|kept| kept == id))
        });
        if person_only.is_some_and(|(_, id)| self.control_refuses_person_only(id)) {
            return Task::none();
        }
        let msg = match crate::ui::window::plugin_panel::edit_panels(&mut self.plugin_panels, msg) {
            Ok(Some(event)) if event.action == crate::ui::window::plugin_panel::SUBMIT => {
                crate::plugin::v4_support::publish_panel_submit(
                    event.panel,
                    event.control,
                    event.value,
                );
                return Task::none();
            }
            Ok(Some(event)) => {
                crate::plugin::v4_support::publish_panel_action(
                    event.panel,
                    event.control,
                    event.action.to_string(),
                    event.value,
                );
                return Task::none();
            }
            Ok(None) => return Task::none(),
            Err(msg) => msg,
        };
        match msg {
            // The host-paged tables (api v51) live in the desktop plugin
            // host; the web runtime has no plugin host, so its routed
            // messages simply die here (the paired stub convention).
            #[cfg(not(target_arch = "wasm32"))]
            PluginPanelMsg::HostTableCellCommit(panel_id, table_id, row, column) => {
                self.host_table_cell_committed(&panel_id, &table_id, row, column);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            PluginPanelMsg::HostTableRowClick(panel_id, table_id, row) => {
                self.host_table_row_clicked(&panel_id, &table_id, row);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            PluginPanelMsg::HostTableExpand(panel_id, table_id, row) => {
                self.host_table_expand_toggled(&panel_id, &table_id, row);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            PluginPanelMsg::HostTableFetchNext(panel_id, table_id) => {
                if let Some(owner) = self
                    .plugin_panels
                    .get(&panel_id)
                    .and_then(|panel| panel.owner_plugin_id.clone())
                {
                    let mut host = crate::app::plugin_host::HostSession::new(self, self.active_tab);
                    host.host_table_fetch_next(&owner, &panel_id, &table_id);
                }
                Task::none()
            }
            PluginPanelMsg::ButtonClick(panel_id, control_id, action) => self.on_plugin_panel_button_click(panel_id, control_id, action),
            PluginPanelMsg::HostPickerOpen(panel_id, table) => {
                self.host_picker_opened(Some(panel_id), table)
            }
            PluginPanelMsg::TableRowClick(panel_id, control_id, row) => {
                self.table_row_pressed(Some(panel_id), control_id, row)
            }
            PluginPanelMsg::ListSelect(panel_id, control_id, idx) => self.on_plugin_panel_list_select(panel_id, control_id, idx),
            // The plugin keeps what is open; the list's value stays.
            PluginPanelMsg::ListToggle(panel_id, control_id, idx) => self.on_plugin_panel_list_toggle(panel_id, control_id, idx),
            PluginPanelMsg::ListRightClick(panel_id, control_id, idx) => self.on_plugin_panel_list_right_click(panel_id, control_id, idx),
            PluginPanelMsg::FilePick(panel_id, control_id) => self.on_plugin_panel_file_pick(panel_id, control_id),
            PluginPanelMsg::Date(panel_id, control_id, msg) => self.on_plugin_panel_date(panel_id, control_id, msg),
            PluginPanelMsg::SurfacePointer {
                owner,
                panel,
                pointer,
                element,
                pos,
            } => self.on_plugin_panel_surface_pointer(owner, panel, pointer, element, pos),
            PluginPanelMsg::WidgetNodeActivated {
                owner,
                panel,
                node,
            } => self.on_plugin_panel_widget_node_activated(owner, panel, node),
            PluginPanelMsg::WidgetExpandToggled {
                owner,
                panel,
                node,
            } => self.on_plugin_panel_widget_expand_toggled(owner, panel, node),
            PluginPanelMsg::TableCellDraft {
                owner,
                panel,
                row,
                column,
                text,
            } => {
                // Host-local draft state; the stored table is untouched.
                self.plugin_ui.panel_table_ui
                    .entry(panel.clone())
                    .or_default()
                    .set_draft(row, column, text);
                let _ = owner;
                Task::none()
            }
            PluginPanelMsg::TableCellSelected { owner, panel, row, column } => {
                self.plugin_ui.panel_table_ui
                    .entry(panel.clone())
                    .or_default()
                    .select((row, column));
                let _ = owner;
                Task::none()
            }
            PluginPanelMsg::TableCellCommitted {
                owner,
                panel,
                row,
                column,
            } => self.on_plugin_panel_table_cell_committed(owner, panel, row, column),
            // `edit_panels` applied the rest.
            _ => Task::none(),
        }
    }

    fn on_plugin_panel_button_click(
        &mut self,
        panel_id: String,
        control_id: String,
        action: Option<String>,
    ) -> Task<Message> {
        let action_str = action.unwrap_or_default();
        let lower = action_str.to_ascii_lowercase();

        // 1. Built-in keywords
        if lower == "close" || lower == "hide" {
            if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                panel.visible = false;
            }
            return Task::none();
        } else if lower == "clear" {
            if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                for rows in panel.table_values.values_mut() {
                    rows.clear();
                }
            }
            crate::plugin::v4_support::publish_panel_action(
                panel_id,
                control_id,
                "clear".to_string(),
                None,
            );
            return Task::none();
        } else if lower == "reset" {
            if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                let def = panel.def.clone();
                let owner = panel.owner_plugin_id.clone();
                *panel = crate::ui::window::plugin_panel::PluginPanelState::from_def(def);
                panel.owner_plugin_id = owner;
            }
            crate::plugin::v4_support::publish_panel_action(
                panel_id,
                control_id,
                "reset".to_string(),
                None,
            );
            return Task::none();
        }

        // 2. Direct CAD command
        if !action_str.is_empty() {
            return self.dispatch_command(&action_str);
        }

        // 3. Otherwise broadcast as a button click event to plugin
        crate::plugin::v4_support::publish_panel_action(
            panel_id,
            control_id,
            "click".to_string(),
            None,
        );
        Task::none()
    }

    fn on_plugin_panel_list_select(
        &mut self,
        panel_id: String,
        control_id: String,
        idx: usize,
    ) -> Task<Message> {
        let row = ocs_plugin_api::dialog::list_row_id(&control_id, idx);
        if self
            .plugin_panels
            .get(&panel_id)
            .is_some_and(|panel| panel.disabled_controls.contains(&row))
        {
            return Task::none();
        }
        let is_double_click = self.list_double_click(format!("{panel_id}:{control_id}"), idx);
        let value = if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
            if panel.is_listbox_multi(&control_id) {
                let entry = panel
                    .multi_choice_values
                    .entry(control_id.clone())
                    .or_default();
                if !is_double_click {
                    toggle_row(entry, idx);
                }
                let indices = entry.clone();
                let texts = indices
                    .iter()
                    .map(|&i| panel.choice_option_text(&control_id, i))
                    .collect();
                Some(ocs_plugin_api::dialog::DialogValue::MultiChoice { indices, texts })
            } else {
                panel.choice_values.insert(control_id.clone(), idx);
                let text = panel.choice_option_text(&control_id, idx);
                Some(ocs_plugin_api::dialog::DialogValue::Choice { index: idx, text })
            }
        } else {
            None
        };
        let action = if is_double_click {
            "double_click"
        } else {
            "change"
        };
        crate::plugin::v4_support::publish_panel_action(
            panel_id,
            control_id,
            action.to_string(),
            value,
        );
        Task::none()
    }

    /// A click on the triangle of a tree row of a ListBox (API v90).
    fn on_plugin_panel_list_toggle(
        &mut self,
        panel_id: String,
        control_id: String,
        idx: usize,
    ) -> Task<Message> {
        if let Some(panel) = self.plugin_panels.get(&panel_id) {
            let text = panel.choice_option_text(&control_id, idx);
            crate::plugin::v4_support::publish_panel_action(
                panel_id,
                control_id,
                "toggle".to_string(),
                Some(ocs_plugin_api::dialog::DialogValue::Choice { index: idx, text }),
            );
        }
        Task::none()
    }

    /// A right-click on a ListBox row (API v90): panel, control, row.
    fn on_plugin_panel_list_right_click(
        &mut self,
        panel_id: String,
        control_id: String,
        idx: usize,
    ) -> Task<Message> {
        let row = ocs_plugin_api::dialog::list_row_id(&control_id, idx);
        let Some(panel) = self.plugin_panels.get_mut(&panel_id) else {
            return Task::none();
        };
        if panel.disabled_controls.contains(&row) {
            return Task::none();
        }
        if !panel.is_listbox_multi(&control_id) {
            panel.choice_values.insert(control_id.clone(), idx);
        }
        let text = panel.choice_option_text(&control_id, idx);
        let value = ocs_plugin_api::dialog::DialogValue::Choice { index: idx, text };
        crate::plugin::v4_support::publish_panel_action(
            panel_id,
            control_id,
            "right_click".to_string(),
            Some(value),
        );
        Task::none()
    }

    fn on_plugin_panel_file_pick(&mut self, panel_id: String, control_id: String) -> Task<Message> {
        use crate::ui::window::plugin_dialog::{pick_target, PickTarget};
        let panel = self.plugin_panels.get(&panel_id);
        let target = panel
            .and_then(|p| pick_target(&p.def.controls, &control_id))
            .unwrap_or(PickTarget::File {
                save: false,
                filter_name: String::new(),
                extensions: Vec::new(),
            });
        let start = panel
            .and_then(|p| p.file_values.get(&control_id))
            .map(std::path::PathBuf::from);
        let pid = panel_id.clone();
        let cid = control_id.clone();
        self.run_plugin_file_pick(target, start, move |path| {
            Message::PluginPanel(PluginPanelMsg::FilePicked(pid, cid, path))
        })
    }

    /// The calendar of a date field in a plugin dock panel (API v33): panel,
    /// control.
    fn on_plugin_panel_date(
        &mut self,
        panel_id: String,
        control_id: String,
        msg: crate::ui::window::date_field::DateMsg,
    ) -> Task<Message> {
        let Some(panel) = self.plugin_panels.get_mut(&panel_id) else {
            return Task::none();
        };
        if msg == crate::ui::window::date_field::DateMsg::Close
            && panel
                .open_calendar
                .as_ref()
                .is_some_and(|(o, _, _)| *o == control_id)
        {
            self.start_page.calendar_dismissed = Some(iced::time::Instant::now());
        }
        let Some(panel) = self.plugin_panels.get_mut(&panel_id) else {
            return Task::none();
        };
        let controls = panel.def.controls.clone();
        if let Some(picked) = crate::ui::window::date_field::step(
            &mut panel.open_calendar,
            &mut panel.text_values,
            &controls,
            &control_id,
            msg,
        ) {
            crate::plugin::v4_support::publish_panel_action(
                panel_id,
                control_id,
                "pick".to_string(),
                Some(ocs_plugin_api::dialog::DialogValue::Text(picked)),
            );
        }
        Task::none()
    }

    /// Raw pointer transition on a plugin scene surface (api v29): the
    /// canvas resolved the scene-space position and the topmost element;
    /// the app's `PanelEventRouter` owns the semantics (click vs drag,
    /// coalescing, settle/cancel) and delivery to the owning plugin.
    fn on_plugin_panel_surface_pointer(
        &mut self,
        owner: String,
        panel: String,
        pointer: crate::ui::panel_events::Pointer,
        element: Option<ocs_plugin_api::scene::StableId>,
        pos: ocs_plugin_api::scene::Vec2,
    ) -> Task<Message> {
        // The router owns the semantics (click vs drag, coalescing,
        // settle/cancel). Delivery is owner-targeted and
        // best-effort — the same law as every v4 notification.
        // Desktop-only: the web runtime has no plugin host, so its
        // routed events simply die here (honest no-op — the paired
        // stub convention; no scene surface can exist on web).
        let routed =
            self.panel_event_router
                .on_pointer(&panel, pointer, element, pos);
        #[cfg(not(target_arch = "wasm32"))]
        for ev in routed {
            crate::plugin::v4_support::publish_surface_event_to_plugin(
                &owner, ev.panel_id, ev.sequence, ev.event,
            );
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (owner, routed);
        Task::none()
    }

    /// A widget row was ACTIVATED on a plugin widget surface (api v29).
    fn on_plugin_panel_widget_node_activated(
        &mut self,
        owner: String,
        panel: String,
        node: ocs_plugin_api::scene::StableId,
    ) -> Task<Message> {
        // Activation is the one widget gesture the plugin needs:
        // best-effort, owner-targeted, sequence-identified.
        let routed = self.panel_event_router.on_node_activated(&panel, node);
        #[cfg(not(target_arch = "wasm32"))]
        crate::plugin::v4_support::publish_surface_event_to_plugin(
            &owner, routed.panel_id, routed.sequence, routed.event,
        );
        #[cfg(target_arch = "wasm32")]
        let _ = (owner, routed);
        Task::none()
    }

    /// An expand affordance was toggled on a plugin widget surface; the
    /// dispatch decides host-local toggle vs `NodeExpanded` notification
    /// (only expanding an `Unloaded` row needs the plugin).
    fn on_plugin_panel_widget_expand_toggled(
        &mut self,
        owner: String,
        panel: String,
        node: ocs_plugin_api::scene::StableId,
    ) -> Task<Message> {
        // Host-local toggle; ONLY expanding an `Unloaded` row
        // notifies the plugin — it is the data source for those
        // children (lazy expansion, finding F4).
        let children = self
            .panel_surfaces
            .widget(&owner, &panel)
            .and_then(|surface| surface.rows.get(&node))
            .map(|row| row.children.clone());
        let ui = self.plugin_ui.panel_widget_ui.entry(panel.clone()).or_default();
        let notify = match children.as_ref() {
            Some(children) => ui.toggle_expanded(node, children),
            None => false,
        };
        if notify {
            let routed = self.panel_event_router.on_node_expanded(&panel, node);
            #[cfg(not(target_arch = "wasm32"))]
            crate::plugin::v4_support::publish_surface_event_to_plugin(
                &owner, routed.panel_id, routed.sequence, routed.event,
            );
            #[cfg(target_arch = "wasm32")]
            let _ = routed;
        }
        Task::none()
    }

    /// A table cell editor was submitted: the typed-commit rule runs and
    /// a successful commit notifies `SurfaceEvent::CellEdited`.
    fn on_plugin_panel_table_cell_committed(
        &mut self,
        owner: String,
        panel: String,
        row: ocs_plugin_api::scene::StableId,
        column: ocs_plugin_api::scene::StableId,
    ) -> Task<Message> {
        // Typed-commit rule: the edited value takes the existing
        // cell's type; a failed parse keeps the draft. A commit
        // notifies the plugin (best-effort, owner-targeted) — the
        // plugin stays the data authority and canonicalizes with
        // its own table patch.
        let stored = self
            .panel_surfaces
            .table(&owner, &panel)
            .and_then(|surface| {
                let index = surface.columns.iter().position(|c| c.id == column)?;
                surface
                    .rows
                    .get(&row)
                    .and_then(|cells| cells.get(index))
                    .cloned()
            });
        let value = self
            .plugin_ui.panel_table_ui
            .entry(panel.clone())
            .or_default()
            .commit_draft(row, column, stored.as_ref());
        if let Some(value) = value {
            let routed = self
                .panel_event_router
                .on_cell_edited(&panel, row, column, value);
            #[cfg(not(target_arch = "wasm32"))]
            crate::plugin::v4_support::publish_surface_event_to_plugin(
                &owner, routed.panel_id, routed.sequence, routed.event,
            );
            #[cfg(target_arch = "wasm32")]
            let _ = routed;
        }
        Task::none()
    }
}

/// Selects row `idx` of a multi-select list box, or clears it when selected.
fn toggle_row(rows: &mut Vec<usize>, idx: usize) {
    match rows.iter().position(|&i| i == idx) {
        Some(pos) => {
            rows.remove(pos);
        }
        None => {
            rows.push(idx);
            rows.sort_unstable();
        }
    }
}

impl OpenCADStudio {
    /// A press on row `row` of the plugin table `table` (API v58), in the
    /// open dialog or, with `panel`, in that dock panel: the owner hears a
    /// `select` action, or `activate` for the second press on the row within
    /// the double-click window, as a host-paged table reports its rows. The
    /// value names the row by its index in the rows the plugin sent.
    pub(crate) fn table_row_pressed(
        &mut self,
        panel: Option<String>,
        table: String,
        row: usize,
    ) -> Task<Message> {
        use crate::ui::window::plugin_dialog::table_row_value;
        let key = format!("table:{}:{table}", panel.as_deref().unwrap_or(""));
        let action = if self.list_double_click(key, row) {
            "activate"
        } else {
            "select"
        };
        match panel {
            Some(panel) => {
                let rows = self
                    .plugin_panels
                    .get(&panel)
                    .and_then(|p| p.table_values.get(&table));
                let value = table_row_value(rows, row);
                crate::plugin::v4_support::publish_panel_action(
                    panel,
                    table,
                    action.to_string(),
                    value,
                );
                Task::none()
            }
            None => {
                let rows = self
                    .plugins
                    .plugin_dialog_state
                    .as_ref()
                    .and_then(|state| state.table_values.get(&table));
                let value = table_row_value(rows, row);
                self.dispatch_plugin_dialog_action(table, action.to_string(), value)
            }
        }
    }

    /// A host name picker's list opens in the open dialog or, with
    /// `panel`, in that dock panel (api v61): it lists the names of `table`
    /// in the drawing the user works in now, read at every opening.
    pub(crate) fn host_picker_opened(
        &mut self,
        panel: Option<String>,
        table: ocs_plugin_api::dialog::HostTable,
    ) -> Task<Message> {
        use crate::ui::messages::StyleKind;
        use ocs_plugin_api::dialog::HostTable;
        let names = match table {
            HostTable::Layer => crate::app::properties::property_layer_names(
                &self.tabs[self.active_tab].scene.session.document,
            ),
            HostTable::Linetype => self.style_names(StyleKind::Linetype),
            HostTable::TextStyle => self.style_names(StyleKind::Text),
        };
        let pickers = match panel {
            Some(panel) => self
                .plugin_panels
                .get_mut(&panel)
                .map(|p| &mut p.host_pickers),
            None => self
                .plugins
                .plugin_dialog_state
                .as_mut()
                .map(|state| &mut state.host_pickers),
        };
        if let Some(pickers) = pickers {
            pickers.set_names(table, names);
        }
        Task::none()
    }

    /// Records a plugin list-box row click; true when it is the second click
    /// on the same row of the same control within 400 ms (a double click).
    pub(crate) fn list_double_click(&mut self, key: String, idx: usize) -> bool {
        let now = std::time::Instant::now();
        let double = self.plugins.last_list_click.as_ref().is_some_and(|(k, i, t)| {
            *k == key && *i == idx && now.duration_since(*t) <= std::time::Duration::from_millis(400)
        });
        self.plugins.last_list_click = (!double).then_some((key, idx, now));
        double
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// Enter in a host-paged table cell (api v51): the host writes a
    /// directly bound column itself — one `entity.update@1` under the
    /// panel owner's rights, one undo step, no round trip to the plugin —
    /// and a column without a binding reaches the owner plugin as a
    /// `table_edit` action. The cell's draft is read and then cleared;
    /// a commit always consumes its draft.
    pub(crate) fn host_table_cell_committed(
        &mut self,
        panel_id: &str,
        table_id: &str,
        row: usize,
        column: usize,
    ) {
        let draft = self
            .plugin_panels
            .get(panel_id)
            .and_then(|panel| panel.host_tables.get(table_id))
            .and_then(|table| table.drafts.get(&format!("{row}:{column}")).cloned());
        if let Some(panel) = self.plugin_panels.get_mut(panel_id) {
            if let Some(table) = panel.host_tables.get_mut(table_id) {
                table.drafts.remove(&format!("{row}:{column}"));
            }
        }
        let Some(text) = draft else {
            return;
        };
        let mut host = crate::app::plugin_host::HostSession::new(self, self.active_tab);
        host.host_table_commit_cell(panel_id, table_id, row, column, &text);
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// A press on a host-paged table row's key cell: a press that does not
    /// fire the double-click window selects the row (the owner plugin
    /// receives the `select` action with the row object's reference and
    /// kind); the second press on the same row within the window still
    /// activates the row (`activate` as before).
    pub(crate) fn host_table_row_clicked(
        &mut self,
        panel_id: &str,
        table_id: &str,
        row: usize,
    ) {
        let Some(owner) = self
            .plugin_panels
            .get(panel_id)
            .and_then(|panel| panel.owner_plugin_id.clone())
        else {
            return;
        };
        let mut host = crate::app::plugin_host::HostSession::new(self, self.active_tab);
        host.host_table_row_clicked(&owner, panel_id, table_id, row);
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// An expand affordance toggled on a host-paged table row (tree rows):
    /// collapsing drops the row's served child rows; expanding fetches the
    /// row's child page through the binding's child source.
    pub(crate) fn host_table_expand_toggled(
        &mut self,
        panel_id: &str,
        table_id: &str,
        row: usize,
    ) {
        let Some(owner) = self
            .plugin_panels
            .get(panel_id)
            .and_then(|panel| panel.owner_plugin_id.clone())
        else {
            return;
        };
        let mut host = crate::app::plugin_host::HostSession::new(self, self.active_tab);
        host.host_table_expand_toggled(&owner, panel_id, table_id, row);
    }

    /// Launch a plugin file/folder picker dialog, parenting it to the main window on
    /// Windows so closing the native dialog returns focus to OpenCAD Studio instead of
    /// activating a window behind it.
    fn run_plugin_file_pick<F>(
        &self,
        target: crate::ui::window::plugin_dialog::PickTarget,
        start: Option<std::path::PathBuf>,
        map: F,
    ) -> Task<Message>
    where
        F: FnOnce(Option<std::path::PathBuf>) -> Message + Send + 'static,
    {
        use crate::ui::window::plugin_dialog::{build_pick_dialog, run_pick_dialog};
        let dialog = build_pick_dialog(&target, start.as_deref());
        #[cfg(target_os = "windows")]
        if let Some(owner) = self.windows.main_window {
            let mut state = Some((target, map));
            return iced::window::run(owner, move |window| dialog.set_parent(window)).then(
                move |dialog| {
                    let Some((target, map)) = state.take() else {
                        return Task::none();
                    };
                    Task::perform(run_pick_dialog(dialog, target), map)
                },
            );
        }
        Task::perform(run_pick_dialog(dialog, target), map)
    }
}
