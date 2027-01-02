use super::{ModalKind, OpenCADStudio};
use crate::scene::pipeline::{GpuAdapter, GpuStatus};

impl OpenCADStudio {
    pub(super) fn queue_startup_prompts(&mut self) {
        if crate::config::managed() {
            return;
        }
        // Android sets the app for a file type itself, in "Open with".
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        if !self.prefs.default_assoc_prompted
            && !(self.control.enabled && self.control.automation_seen)
        {
            self.pending.pending_startup_modals
                .push_back(ModalKind::AssocPrompt);
        }
        // Automation sessions (#1349): once control traffic has arrived (or a
        // web host opted in at boot) while control is enabled, the donation
        // prompt is suppressed — a modal would block every automated
        // operation until a client closed it by hand.
        if self.prefs.donation_prompt_version != env!("OCS_APP_VERSION")
            && !(self.control.enabled && self.control.automation_seen)
        {
            self.pending.pending_startup_modals
                .push_back(ModalKind::DonationPrompt);
        }
        self.show_next_startup_modal();
    }

    pub(super) fn show_next_startup_modal(&mut self) {
        // One startup prompt at a time, also while the shown one sits open
        // beside the drawing.
        let showing = self.tool_ui.tool_windows.iter().any(|tool| {
            matches!(
                tool.kind,
                ModalKind::AssocPrompt | ModalKind::DonationPrompt | ModalKind::GpuWarning
            )
        }) || self
            .pending.pending_startup_modals
            .front()
            .is_some_and(|kind| self.tool_open(*kind));
        if self.active_modal.is_none()
            && !showing
            && self.file_jobs.opening.is_none()
            && self.pending.pending_opens.is_empty()
        {
            // A queued AutosaveRestore can outlive its pending list when a
            // concurrent open displaces the modal and the entry is consumed
            // meanwhile; resurfacing it would show an empty prompt.
            #[cfg(target_arch = "wasm32")]
            while self.pending.pending_startup_modals.front() == Some(&ModalKind::AutosaveRestore)
                && self.web.web_autosave_pending.is_empty()
            {
                self.pending.pending_startup_modals.pop_front();
            }
            if let Some(&kind) = self.pending.pending_startup_modals.front() {
                self.active_modal = Some(kind);
                self.reset_modal_geometry();
            }
        }
    }

    /// Queue the web crash-recovery prompt behind whatever startup modal is
    /// already showing (donation, GPU warning…); the after-message hook in
    /// `update` surfaces it as soon as the slot is free. No-op when nothing
    /// is pending: once the autosave OPFS directory merely exists (even with
    /// no entries), queueing unconditionally would show an empty
    /// "Recover Drawing" modal on every boot.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn queue_autosave_restore_prompt(&mut self) {
        if self.web.web_autosave_pending.is_empty() {
            return;
        }
        if !self
            .pending.pending_startup_modals
            .contains(&ModalKind::AutosaveRestore)
        {
            self.pending.pending_startup_modals
                .push_back(ModalKind::AutosaveRestore);
        }
        self.show_next_startup_modal();
    }

    /// Notice when the scene is drawn by a software rasterizer, or not at
    /// all, and say so everywhere the user might look: the command line,
    /// the log, a one-time popup, and a status-bar pill that stays.
    ///
    /// Runs after every message; the pipeline records the adapter when iced
    /// first builds a device and counts the viewport's draws in the meantime,
    /// so the verdict lands on the first message after the first frame
    /// (`subscription` keeps frames ticking until it does). A working GPU
    /// gets no word here — the `[gpu] adapter:` log line already names it.
    pub(super) fn refresh_gpu_status(&mut self) {
        let Some(status) =
            crate::scene::pipeline::gpu_status_if_changed(&mut self.gpu.gpu_status_generation)
        else {
            return;
        };
        if status == self.gpu.gpu_status {
            return;
        }
        self.gpu.gpu_status = status;
        let Some(identity) = self.gpu.gpu_status.identity() else {
            // A device turned up after all: a popup raised before it is
            // stale, and silencing it now would record an empty verdict.
            self.pending
                .pending_startup_modals
                .retain(|modal| *modal != ModalKind::GpuWarning);
            if self.active_modal == Some(ModalKind::GpuWarning) {
                self.close_active_modal();
            }
            return;
        };
        match &self.gpu.gpu_status {
            GpuStatus::Software(adapter) => {
                self.command_line
                    .push_warning(&software_rasterizer_warning(adapter));
            }
            GpuStatus::NoRenderer => {
                crate::scene::pipeline::report_gpu_line(
                    "[gpu] no adapter: wgpu found nothing to draw with; the interface is on \
                     iced's software renderer and the scene is not drawn at all",
                );
                #[cfg(not(target_arch = "wasm32"))]
                crate::gpu_backend::unpin_backend_without_renderer(&mut self.gpu.graphics_prefs);
                self.command_line
                    .push_warning(&crate::tr!("gpu", "command-line-no-renderer"));
            }
            GpuStatus::Unknown | GpuStatus::Hardware(_) => {}
        }
        // The popup: once per verdict, unless the user silenced this one.
        let already_queued = self.dialog_open(ModalKind::GpuWarning)
            || self.pending.pending_startup_modals.contains(&ModalKind::GpuWarning);
        if self.prefs.gpu_warning_silenced != identity && !already_queued && !crate::config::managed() {
            self.pending.pending_startup_modals.push_back(ModalKind::GpuWarning);
            self.show_next_startup_modal();
        }
    }

    pub(super) fn mark_startup_modal_shown(&mut self) {
        if self.active_modal.is_some()
            && self.active_modal.as_ref() == self.pending.pending_startup_modals.front()
        {
            self.pending.pending_startup_modals.pop_front();
        }
        if self.active_modal == Some(ModalKind::DonationPrompt)
            && self.prefs.donation_prompt_version != env!("OCS_APP_VERSION")
        {
            self.prefs.donation_prompt_version = env!("OCS_APP_VERSION").to_string();
            self.save_config();
        }
    }
}

/// The command-line warning for a software rasterizer, naming the adapter so
/// the user can tell llvmpipe from SwiftShader from WARP.
pub(super) fn software_rasterizer_warning(adapter: &GpuAdapter) -> String {
    let adapter = &adapter.name;
    crate::tf!("GPU unavailable — rendering in software on the CPU ({adapter}). Large drawings will navigate slowly; check the graphics driver (a driver update without a reboot is the usual cause).")
        .into_owned()
}

/// What usually puts a machine in this state, per platform. The cause is
/// almost always outside the app, and it differs: on Linux it is a driver
/// updated under a running kernel module, on Windows a driver that is
/// missing or a session (Remote Desktop, a VM) that has no GPU to offer, on
/// macOS a VM without a Metal device, in a browser hardware acceleration
/// switched off.
pub(crate) fn gpu_platform_hint() -> String {
    if cfg!(target_arch = "wasm32") {
        crate::tr!("gpu", "hint-web")
    } else if cfg!(target_os = "windows") {
        crate::tr!("gpu", "hint-windows")
    } else if cfg!(target_os = "macos") {
        crate::tr!("gpu", "hint-macos")
    } else {
        crate::tr!("gpu", "hint-linux")
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::messages::UpdateMsg;
    use crate::ui::messages::ModalMsg;
    use super::*;
    use crate::app::{config::AppConfig, Message};
    use iced::wgpu;

    #[test]
    fn the_software_warning_names_the_adapter_and_every_platform_has_a_hint() {
        let cpu = GpuAdapter {
            name: "llvmpipe (LLVM 20.1.8, 256 bits)".to_string(),
            backend: wgpu::Backend::Vulkan,
            device_type: wgpu::DeviceType::Cpu,
        };
        let warning = software_rasterizer_warning(&cpu);
        // The name carries parentheses and commas of its own; the localized
        // template must still place it whole. The loader follows the system
        // locale here, so the assertions stay language-neutral.
        assert!(
            warning.contains("(llvmpipe (LLVM 20.1.8, 256 bits))"),
            "{warning}"
        );
        assert!(warning.contains("GPU"), "{warning}");
        assert!(
            !warning.contains("{adapter}") && !warning.contains("__ocs_"),
            "{warning}"
        );
        // Every platform has a hint, and it is a sentence, not a missing key.
        let hint = gpu_platform_hint();
        assert!(hint.len() > 20 && !hint.contains("hint-"), "{hint}");
    }

    #[test]
    fn silencing_the_popup_is_per_verdict_and_survives_a_settings_round_trip() {
        let mut app = OpenCADStudio::new_for_test();
        app.gpu.gpu_status = GpuStatus::NoRenderer;
        let _ = app.update(Message::About(crate::ui::window::about::AboutMsg::GpuWarningSilence));
        assert_eq!(app.prefs.gpu_warning_silenced, "no-renderer");
        assert!(app.active_modal.is_none());

        let saved = serde_json::to_string(&app.current_config()).unwrap();
        let mut restarted = OpenCADStudio::new_for_test();
        restarted.apply_config(serde_json::from_str(&saved).unwrap());
        assert_eq!(restarted.prefs.gpu_warning_silenced, "no-renderer");
        // A different verdict is not covered by that choice.
        let software = GpuStatus::Software(GpuAdapter {
            name: "llvmpipe".to_string(),
            backend: wgpu::Backend::Vulkan,
            device_type: wgpu::DeviceType::Cpu,
        });
        assert_ne!(software.identity().unwrap(), restarted.prefs.gpu_warning_silenced);
    }

    #[test]
    fn donation_prompt_persists_once_per_version() {
        let mut app = OpenCADStudio::new_for_test();
        // Older settings have no donation version; headless construction never prompts.
        app.apply_config(serde_json::from_str::<AppConfig>("{}").unwrap());
        assert!(app.active_modal.is_none());
        assert!(app.pending.pending_startup_modals.is_empty());
        app.prefs.default_assoc_prompted = true;
        app.queue_startup_prompts();
        assert_eq!(app.active_modal, Some(ModalKind::DonationPrompt));
        assert!(app.prefs.donation_prompt_version.is_empty());

        let _ = app.update(Message::Modal(ModalMsg::ContentResized(iced::Size::new(540.0, 280.0))));
        let saved = serde_json::to_string(&app.current_config()).unwrap();
        let _ = app.update(Message::CloseModal);
        assert!(app.active_modal.is_none());

        let mut restarted = OpenCADStudio::new_for_test();
        restarted.apply_config(serde_json::from_str(&saved).unwrap());
        restarted.queue_startup_prompts();
        assert_eq!(restarted.prefs.donation_prompt_version, env!("OCS_APP_VERSION"));
        assert!(restarted.active_modal.is_none());

        restarted.prefs.donation_prompt_version = "previous-release".to_string();
        restarted.queue_startup_prompts();
        assert_eq!(restarted.active_modal, Some(ModalKind::DonationPrompt));
        let _ = restarted.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
        assert!(restarted.active_modal.is_none());
        assert_eq!(restarted.prefs.donation_prompt_version, env!("OCS_APP_VERSION"));
        let _ = restarted.update(Message::Noop);
        assert!(restarted.active_modal.is_none());
    }

    #[test]
    fn automation_sessions_skip_the_donation_prompt() {
        // First control contact drops a still-queued donation prompt and
        // stops later queueing while control stays enabled (#1349).
        let mut app = OpenCADStudio::new_for_test();
        app.prefs.default_assoc_prompted = true;
        app.queue_startup_prompts();
        assert_eq!(app.active_modal, Some(ModalKind::DonationPrompt));
        let _ = app.update(Message::CloseModal);
        app.prefs.donation_prompt_version = "previous-release".to_string();
        app.pending.pending_startup_modals
            .push_back(ModalKind::DonationPrompt);
        let _ = app.control_request(serde_json::json!({"op":"state"}));
        assert!(app.pending.pending_startup_modals.is_empty());
        app.queue_startup_prompts();
        assert_ne!(app.active_modal, Some(ModalKind::DonationPrompt));

        // A still-queued (not yet shown) prompt is dropped on first contact.
        let mut queued = OpenCADStudio::new_for_test();
        queued.prefs.default_assoc_prompted = true;
        queued.prefs.donation_prompt_version = "previous-release".to_string();
        queued
            .pending.pending_startup_modals
            .push_back(ModalKind::DonationPrompt);
        let _ = queued.control_request(serde_json::json!({"op":"state"}));
        queued.queue_startup_prompts();
        assert_ne!(queued.active_modal, Some(ModalKind::DonationPrompt));

        // A prompt already on screen is left for its reader; clients close
        // it themselves, and a session with no control traffic still prompts.
        let mut human = OpenCADStudio::new_for_test();
        human.prefs.default_assoc_prompted = true;
        human.queue_startup_prompts();
        assert_eq!(human.active_modal, Some(ModalKind::DonationPrompt));
    }

    #[test]
    fn the_update_notice_waits_only_for_addons_without_a_release() {
        use crate::io::update_check::{AddonRelease, AddonUpdate, UpdateInfo};
        let mut app = OpenCADStudio::new_for_test();
        let mut notice = |releases: &[(&str, AddonRelease)]| {
            let _ = app.update(Message::Update(UpdateMsg::CheckManual(Some(UpdateInfo {
                version: "9999.1".to_string(),
                body: "notes".to_string(),
                asset: None,
                plugin_wire_schema: None,
                addons: releases
                    .iter()
                    .map(|(name, release)| AddonUpdate { name: name.to_string(), release: *release })
                    .collect(),
            }))));
            (app.lifecycle.update_notice_wait, app.lifecycle.update_notice_body.clone().unwrap())
        };
        assert_eq!(notice(&[]), (false, "notes".to_string()));
        let (wait, body) = notice(&[("Pipes", AddonRelease::Ready)]);
        assert!(!wait && body.contains("Pipes") && body.ends_with("notes"), "{body}");
        let (wait, body) = notice(&[("Pipes", AddonRelease::Ready), ("Trees", AddonRelease::NotYet)]);
        assert!(wait && body.find("Trees") < body.find("Pipes"), "{body}");
        assert!(notice(&[("Walls", AddonRelease::Unknown)]).0);
    }

    #[test]
    fn a_refused_addon_gets_its_release_once_when_the_releases_arrive() {
        use crate::plugin_catalog::{ExternalPlugin, ReleaseInfo, wire_schema_mismatch_error};
        use crate::ui::messages::PluginMsg;
        let repo = "owner/pipes".to_string();
        let release = |tag: &str, fits: bool| ReleaseInfo {
            tag: tag.into(),
            api_version: ocs_plugin_api::API_VERSION,
            acadrust_source: None,
            acadrust_declared: false,
            acadrust_compatible: true,
            rustc_version: None,
            rustc_declared: false,
            rustc_compatible: true,
            wire_schema: None,
            wire_schema_compatible: fits,
        };
        let refused = |error: String| {
            let mut app = OpenCADStudio::new_for_test();
            app.plugin_ui.external_plugins = vec![ExternalPlugin {
                id: "owner.pipes".into(),
                name: "Pipes".into(),
                version: "1.0.0".into(),
                description: String::new(),
                repository: Some("owner/pipes".into()),
                api_version: ocs_plugin_api::API_VERSION,
                acadrust_source: None,
                acadrust_declared: false,
                rustc_version: None,
                rustc_declared: false,
                wire_schema: None,
                ribbon_order: 0,
                command_prefixes: Vec::new(),
                default_save_format: None,
                shortcuts: Default::default(),
                dir: std::path::PathBuf::new(),
                bundled: false,
                lib_present: true,
                library: None,
            }];
            app.plugins.plugin_load_errors.insert("owner.pipes".into(), error);
            app.plugins.plugin_updates_due.insert("owner/pipes".into());
            app
        };
        let arrive = |app: &mut OpenCADStudio, releases: Vec<ReleaseInfo>| {
            let _ = app.update(Message::Plugin(PluginMsg::ReleasesFetched(repo.clone(), Ok(releases))));
            app.plugins.plugin_installing.contains(&repo)
        };
        let mismatch = || wire_schema_mismatch_error("0123456789abcdef");

        assert!(arrive(&mut refused(mismatch()), vec![release("v1.1.0", true)]));
        assert!(!arrive(&mut refused(mismatch()), vec![release("v1.1.0", false)]));
        assert!(!arrive(&mut refused(mismatch()), vec![release("v1.0.0", true)]));
        assert!(!arrive(&mut refused("some other failure".into()), vec![release("v1.1.0", true)]));

        let mut disabled = refused(mismatch());
        disabled.plugin_ui.disabled_plugins.insert("owner.pipes".into());
        assert!(!arrive(&mut disabled, vec![release("v1.1.0", true)]));

        // Releases read again later, in the Plugin Manager, install nothing.
        let mut later = refused(mismatch());
        assert!(!arrive(&mut later, vec![]));
        assert!(!arrive(&mut later, vec![release("v1.1.0", true)]));
    }

    #[test]
    fn startup_dialogs_wait_their_turn_and_preserve_unseen_prompts() {
        let mut app = OpenCADStudio::new_for_test();
        app.apply_config(AppConfig::default());
        app.queue_startup_prompts();
        assert_eq!(app.active_modal, Some(ModalKind::AssocPrompt));
        let _ = app.update(Message::Update(UpdateMsg::CheckResult(Some(
            crate::io::update_check::UpdateInfo {
                version: "next-release".to_string(),
                body: String::new(),
                asset: None,
                plugin_wire_schema: None,
                addons: Vec::new(),
            },
        ))));
        assert_eq!(app.active_modal, Some(ModalKind::AssocPrompt));
        let _ = app.update(Message::FileAssociation(crate::ui::messages::FileAssociationMsg::No));
        assert_eq!(app.active_modal, Some(ModalKind::DonationPrompt));

        // A file-recovery dialog may interrupt startup before the first frame.
        app.active_modal = Some(ModalKind::Recovery);
        let _ = app.update(Message::CloseModal);
        assert_eq!(app.active_modal, Some(ModalKind::DonationPrompt));
        assert!(app.prefs.donation_prompt_version.is_empty());
        let _ = app.update(Message::Modal(ModalMsg::ContentResized(iced::Size::new(540.0, 280.0))));
        assert_eq!(app.prefs.donation_prompt_version, env!("OCS_APP_VERSION"));
        let _ = app.update(Message::CloseModal);
        assert_eq!(app.active_modal, Some(ModalKind::UpdateNotice));
        let _ = app.update(Message::Update(UpdateMsg::NoticeClose));
        assert!(app.active_modal.is_none());
        assert!(app.pending.pending_startup_modals.is_empty());
    }
}
