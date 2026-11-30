//! Once-per-day experimental plugin notice shown on the first daily run of
//! `APPLOAD` or `OCIDE`.
//!
//! Design guarantees:
//! - Shared across both the OpenCAD Studio plugin DLL (`APPLOAD`) and the
//!   standalone `opencad_lisp_ide` binary (`OCIDE`) via a single JSON file in
//!   the plugin directory (`opencad_lisp_notice.json`).
//! - Uses a process-wide latch (`CLAIMED_IN_PROCESS`) in addition to the local
//!   calendar date (`YYYY-MM-DD`) so a program left open across midnight does
//!   not re-trigger the dialog until it is closed and reopened.
//! - Provides a single **Dismiss** button plus a clickable link to the
//!   repository's GitHub Issues page.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use ocs_plugin_api::dialog::{
    DialogActionResponse, DialogControl, DialogDef, DialogEvent, DialogResponse, HorizontalAlign,
    TextStyle,
};
use ocs_plugin_api::host::{CommandStep, InteractiveCommand};
use serde::{Deserialize, Serialize};

pub const ISSUES_URL: &str = "https://github.com/HakanSeven12/OpenCADStudio/issues";
pub const OPEN_ISSUES_CONTROL_ID: &str = "open_issues_url";

/// Process-local latch so an already-running OpenCAD Studio or OCIDE session
/// never re-prompts across midnight until the process is restarted.
static CLAIMED_IN_PROCESS: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
struct ExperimentalNoticeState {
    #[serde(default)]
    last_shown_date: Option<String>,
}

/// Returns the path to `opencad_lisp_notice.json` inside the plugin directory.
/// Can be overridden via `OCS_EXPERIMENTAL_NOTICE_FILE` for isolated testing.
pub fn notice_state_file() -> PathBuf {
    if let Ok(custom) = std::env::var("OCS_EXPERIMENTAL_NOTICE_FILE") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    crate::paths::plugin_data_file("opencad_lisp_notice.json")
}

/// Current local calendar date formatted as `YYYY-MM-DD` without extra crate dependencies.
pub fn local_today_iso() -> String {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct SystemTime {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        extern "system" {
            fn GetLocalTime(lp_system_time: *mut SystemTime);
        }
        let mut st = SystemTime {
            year: 0,
            month: 0,
            day_of_week: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        };
        // SAFETY: `st` is a valid writable `SYSTEMTIME` struct passed to Win32 `GetLocalTime`.
        unsafe {
            GetLocalTime(&mut st);
        }
        format!("{:04}-{:02}-{:02}", st.year, st.month, st.day)
    }

    #[cfg(unix)]
    {
        // SAFETY: standard POSIX `time` + `localtime_r` on stack-allocated structs.
        unsafe {
            let now: libc::time_t = libc::time(std::ptr::null_mut());
            let mut tm: libc::tm = std::mem::zeroed();
            if !libc::localtime_r(&now, &mut tm).is_null() {
                return format!(
                    "{:04}-{:02}-{:02}",
                    tm.tm_year + 1900,
                    tm.tm_mon + 1,
                    tm.tm_mday
                );
            }
        }
        "1970-01-01".to_string()
    }

    #[cfg(not(any(windows, unix)))]
    {
        "1970-01-01".to_string()
    }
}

fn load_state_from(path: &Path) -> ExperimentalNoticeState {
    let Ok(content) = std::fs::read_to_string(path) else {
        return ExperimentalNoticeState::default();
    };
    serde_json::from_str::<ExperimentalNoticeState>(&content).unwrap_or_default()
}

fn save_state_to(path: &Path, state: &ExperimentalNoticeState) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(path, json)
}

/// Returns `true` if the notice has not yet been recorded for `today` in `path`.
pub fn should_show_at(path: &Path, today: &str) -> bool {
    let state = load_state_from(path);
    state.last_shown_date.as_deref() != Some(today)
}

/// Persists `today` as the last date the experimental notice was shown.
pub fn mark_shown_at(path: &Path, today: &str) -> std::io::Result<()> {
    save_state_to(
        path,
        &ExperimentalNoticeState {
            last_shown_date: Some(today.to_string()),
        },
    )
}

/// Atomically checks whether the notice should be shown for `today` at `path`
/// and records `today` if so.
pub fn claim_daily_notice_at(path: &Path, today: &str) -> bool {
    if !should_show_at(path, today) {
        return false;
    }
    let _ = mark_shown_at(path, today);
    true
}

/// Session-aware daily claim helper (also testable with an explicit `AtomicBool`).
fn claim_daily_notice_for_session(
    session_latch: &AtomicBool,
    path: &Path,
    today: &str,
) -> bool {
    if session_latch.swap(true, Ordering::AcqRel) {
        // Already checked/handled once in this process — do not reset across midnight
        // until the program is closed and reopened.
        return false;
    }
    claim_daily_notice_at(path, today)
}

/// Returns `true` at most once per process AND at most once per local calendar day
/// across both `APPLOAD` and `OCIDE`.
///
/// Under `#[cfg(test)]`, returns `false` unless `OCS_EXPERIMENTAL_NOTICE_FILE` is
/// explicitly set so existing tests remain deterministic and never touch `%APPDATA%`.
pub fn claim_daily_notice() -> bool {
    #[cfg(test)]
    {
        if std::env::var("OCS_EXPERIMENTAL_NOTICE_FILE")
            .map(|v| v.trim().is_empty())
            .unwrap_or(true)
        {
            return false;
        }
    }

    let custom_override = std::env::var("OCS_EXPERIMENTAL_NOTICE_FILE")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    let path = if custom_override {
        notice_state_file()
    } else {
        let new_path = notice_state_file();
        let legacy_path = crate::paths::legacy_config_file("opencad_lisp_notice.json");
        let resolved = crate::paths::migrate_legacy_file_if_needed(&new_path, &legacy_path);
        crate::paths::cleanup_stale_legacy_file(&new_path, &legacy_path);
        resolved
    };

    claim_daily_notice_for_session(&CLAIMED_IN_PROCESS, &path, &local_today_iso())
}

/// Open the repository's GitHub Issues page in the user's default web browser.
pub fn open_issues_url() -> std::io::Result<()> {
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", ISSUES_URL])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(ISSUES_URL)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(ISSUES_URL)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        return Ok(());
    }
}

/// Build the single-button OpenCAD Studio plugin modal dialog for the daily experimental notice.
pub fn build_plugin_notice_dialog() -> DialogDef {
    DialogDef::new(crate::i18n::tr("experimental-notice-title"))
        .width(520.0)
        .submit_label(crate::i18n::tr("experimental-notice-btn-dismiss"))
        .cancel_label("")
        .with_control(DialogControl::StyledText {
            text: crate::i18n::tr("experimental-notice-heading"),
            style: TextStyle::Warning,
            align_h: Some(HorizontalAlign::Left),
        })
        .with_control(DialogControl::StyledText {
            text: crate::i18n::tr("experimental-notice-body"),
            style: TextStyle::Normal,
            align_h: Some(HorizontalAlign::Left),
        })
        .with_control(DialogControl::StyledText {
            text: crate::i18n::tr("experimental-notice-issues-label"),
            style: TextStyle::Muted,
            align_h: Some(HorizontalAlign::Left),
        })
        .with_control(DialogControl::Button {
            id: OPEN_ISSUES_CONTROL_ID.to_string(),
            label: ISSUES_URL.to_string(),
            action: None,
            align_h: Some(HorizontalAlign::Left),
            width: None,
        })
}

/// Handle interactive clicks inside the plugin notice dialog (e.g., clicking the issues link).
/// Returns `UpdateValues(empty)` so the host treats the click as handled and does not fall
/// through to dispatching a CAD command.
pub fn handle_notice_dialog_action(event: &DialogEvent) -> DialogActionResponse {
    if event.control_id == OPEN_ISSUES_CONTROL_ID {
        let _ = open_issues_url();
        return DialogActionResponse::UpdateValues(std::collections::HashMap::new());
    }
    DialogActionResponse::None
}

/// Standalone `InteractiveCommand` displayed on the first daily run of `APPLOAD` or `OCIDE`:
/// shows the single-button notice first, then dispatches the intended follow-up command
/// immediately upon dismissal.
pub struct ExperimentalNoticeCommand {
    prompt_label: String,
    dialog_open: bool,
    follow_up_dispatch: Option<String>,
}

impl ExperimentalNoticeCommand {
    pub fn for_appload() -> Self {
        Self {
            prompt_label: "APPLOAD".to_string(),
            dialog_open: true,
            follow_up_dispatch: Some("APPLOAD".to_string()),
        }
    }

    pub fn for_appload_path(path: String) -> Self {
        Self {
            prompt_label: "APPLOAD".to_string(),
            dialog_open: true,
            follow_up_dispatch: Some(format!("APPLOAD \"{path}\"")),
        }
    }

    pub fn for_ocide() -> Self {
        Self {
            prompt_label: "OCIDE".to_string(),
            dialog_open: true,
            follow_up_dispatch: Some("OCIDE".to_string()),
        }
    }
}

impl InteractiveCommand for ExperimentalNoticeCommand {
    fn prompt(&self) -> String {
        self.prompt_label.clone()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Done
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        if self.dialog_open {
            Some(build_plugin_notice_dialog())
        } else {
            None
        }
    }

    fn on_dialog_action(&mut self, event: DialogEvent) -> DialogActionResponse {
        handle_notice_dialog_action(&event)
    }

    fn on_dialog_response(&mut self, _response: DialogResponse) -> CommandStep {
        self.dialog_open = false;
        if let Some(cmd) = self.follow_up_dispatch.take() {
            CommandStep::Dispatch(cmd)
        } else {
            CommandStep::Done
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daily_notice_claims_once_per_day_and_resets_next_day() {
        let temp_dir = std::env::temp_dir().join(format!(
            "ocs_experimental_notice_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&temp_dir);
        let state_path = temp_dir.join("opencad_lisp_notice.json");

        assert!(claim_daily_notice_at(&state_path, "2026-11-28"));
        assert!(!claim_daily_notice_at(&state_path, "2026-11-28"));

        // New day after reopening -> shows again once
        assert!(claim_daily_notice_at(&state_path, "2026-11-29"));
        assert!(!claim_daily_notice_at(&state_path, "2026-11-29"));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn session_latch_does_not_reset_across_midnight_until_reopened() {
        let temp_dir = std::env::temp_dir().join(format!(
            "ocs_experimental_notice_session_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&temp_dir);
        let state_path = temp_dir.join("opencad_lisp_notice.json");

        // Same running process: shown on day 1, stays open past midnight into day 2
        let session_latch = AtomicBool::new(false);
        assert!(claim_daily_notice_for_session(&session_latch, &state_path, "2026-11-28"));
        assert!(
            !claim_daily_notice_for_session(&session_latch, &state_path, "2026-11-29"),
            "An already-open session must not re-show the notice across midnight"
        );

        // Program is closed and reopened on day 2 (fresh latch) -> shows once for day 2
        let reopened_latch = AtomicBool::new(false);
        assert!(claim_daily_notice_for_session(&reopened_latch, &state_path, "2026-11-29"));
        assert!(!claim_daily_notice_for_session(&reopened_latch, &state_path, "2026-11-29"));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn plugin_notice_dialog_has_single_dismiss_button_and_clickable_issues_link() {
        let dlg = build_plugin_notice_dialog();
        assert_eq!(dlg.submit_label, "Dismiss");
        assert!(
            dlg.cancel_label.trim().is_empty(),
            "Notice dialog must have only a single Dismiss button"
        );
        let has_clickable_url = dlg.rows.iter().flat_map(|row| &row.controls).any(|ctrl| {
            matches!(
                ctrl,
                DialogControl::Button { id, label, action, .. }
                    if id == OPEN_ISSUES_CONTROL_ID && label == ISSUES_URL && action.is_none()
            )
        });
        assert!(
            has_clickable_url,
            "Dialog must include a clickable GitHub issues control with action=None"
        );
    }

    #[test]
    fn experimental_notice_command_dispatches_intended_command_on_dismiss() {
        let mut cmd_appload = ExperimentalNoticeCommand::for_appload();
        assert!(cmd_appload.modal_dialog().is_some());
        let step = cmd_appload.on_dialog_response(DialogResponse::Submitted(std::collections::HashMap::new()));
        assert!(cmd_appload.modal_dialog().is_none());
        match step {
            CommandStep::Dispatch(line) => assert_eq!(line, "APPLOAD"),
            other => panic!("Expected CommandStep::Dispatch(\"APPLOAD\"), got {other:?}"),
        }

        let mut cmd_path = ExperimentalNoticeCommand::for_appload_path("C:/scripts/demo.lsp".to_string());
        assert!(cmd_path.modal_dialog().is_some());
        let step = cmd_path.on_dialog_response(DialogResponse::Submitted(std::collections::HashMap::new()));
        assert!(cmd_path.modal_dialog().is_none());
        match step {
            CommandStep::Dispatch(line) => assert_eq!(line, "APPLOAD \"C:/scripts/demo.lsp\""),
            other => panic!("Expected CommandStep::Dispatch, got {other:?}"),
        }

        let mut cmd_ocide = ExperimentalNoticeCommand::for_ocide();
        assert!(cmd_ocide.modal_dialog().is_some());
        let step = cmd_ocide.on_dialog_response(DialogResponse::Submitted(std::collections::HashMap::new()));
        assert!(cmd_ocide.modal_dialog().is_none());
        match step {
            CommandStep::Dispatch(line) => assert_eq!(line, "OCIDE"),
            other => panic!("Expected CommandStep::Dispatch(\"OCIDE\"), got {other:?}"),
        }
    }

    #[test]
    fn local_today_iso_has_valid_yyyy_mm_dd_format() {
        let today = local_today_iso();
        assert_eq!(today.len(), 10, "Unexpected date format: {today}");
        let bytes = today.as_bytes();
        assert_eq!(bytes[4], b'-');
        assert_eq!(bytes[7], b'-');
        assert!(today[0..4].chars().all(|c| c.is_ascii_digit()));
        assert!(today[5..7].chars().all(|c| c.is_ascii_digit()));
        assert!(today[8..10].chars().all(|c| c.is_ascii_digit()));
    }
}
