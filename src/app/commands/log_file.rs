//! LOGFILEMODE, LOGFILEON / LOGFILEOFF and LOGFILEPATH: everything the
//! command line shows is also written to a text file, so a session can be
//! sent along with a report without the drawing it was about (#2606). The
//! mode and the folder are profile settings.

use crate::app::OpenCADStudio;
pub(crate) use crate::ui::log_file::{
    log_file_folder, log_file_folder_setting, log_file_mode, log_file_path, set_log_file_folder,
    set_log_file_mode, write_line,
};

impl OpenCADStudio {
    /// LOGFILEON / LOGFILEOFF / LOGFILEMODE [0|1].
    pub(crate) fn log_file_setvar(&mut self, name: &str, value: Option<&str>) {
        let on = match name {
            "LOGFILEON" => true,
            "LOGFILEOFF" => false,
            _ => match value.map(str::trim).filter(|value| !value.is_empty()) {
                None => {
                    self.command_line
                        .push_output(&crate::ui::command_line::value_prompt(
                            "LOGFILEMODE",
                            &u8::from(log_file_mode()),
                        ));
                    self.pending.pending_setvar = Some("LOGFILEMODE".to_string());
                    return;
                }
                Some("0") => false,
                Some("1") => true,
                Some(_) => {
                    self.command_line
                        .push_error(crate::t!("Requires an integer between 0 and 1.").as_ref());
                    return;
                }
            },
        };
        if on == log_file_mode() {
            if let (true, Some(path)) = (on, log_file_path()) {
                self.command_line.push_info(&path.display().to_string());
            }
            return;
        }
        if !on {
            self.command_line.push_info(
                &log_file_path()
                    .map(|path| path.display().to_string())
                    .unwrap_or_default(),
            );
        }
        self.prefs.log_file_mode = on;
        set_log_file_mode(on);
        self.save_config();
        if on {
            // The first line opens the file; show where it is.
            self.command_line.push_info("LOGFILEMODE = 1");
            if let Some(path) = log_file_path() {
                self.command_line.push_info(&path.display().to_string());
            }
        }
    }

    /// SAVEFILEPATH [folder]: where autosave recovery copies go; `.` puts
    /// them back in the default folder (#2671).
    pub(crate) fn save_file_path_setvar(&mut self, value: Option<&str>) {
        match value.map(str::trim).filter(|value| !value.is_empty()) {
            None => {
                #[cfg(not(target_arch = "wasm32"))]
                let shown = self.save_file_folder().display().to_string();
                #[cfg(target_arch = "wasm32")]
                let shown = String::new();
                self.command_line
                    .push_output(&crate::ui::command_line::value_prompt(
                        "SAVEFILEPATH",
                        &shown,
                    ));
                self.pending.pending_setvar = Some("SAVEFILEPATH".to_string());
            }
            Some(".") => {
                self.prefs.save_file_path.clear();
                self.save_config();
            }
            Some(folder) => {
                self.prefs.save_file_path = folder.trim_matches('"').to_string();
                self.save_config();
            }
        }
    }

    /// LOGFILEPATH [folder]: `.` puts the files back in the default folder.
    pub(crate) fn log_file_path_setvar(&mut self, value: Option<&str>) {
        match value.map(str::trim).filter(|value| !value.is_empty()) {
            None => {
                let shown = log_file_folder()
                    .map(|folder| folder.display().to_string())
                    .unwrap_or_default();
                self.command_line
                    .push_output(&crate::ui::command_line::value_prompt(
                        "LOGFILEPATH",
                        &shown,
                    ));
                self.pending.pending_setvar = Some("LOGFILEPATH".to_string());
            }
            Some(".") => {
                self.prefs.log_file_path.clear();
                set_log_file_folder("");
                self.save_config();
            }
            Some(folder) => {
                self.prefs.log_file_path = folder.trim_matches('"').trim().to_string();
                set_log_file_folder(folder.trim_matches('"'));
                self.save_config();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_command_line_reaches_the_log_file() {
        let mut app = crate::app::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let folder = std::env::temp_dir().join(format!("ocs-logfile-{}", std::process::id()));
        app.automation_op(
            &serde_json::json!({"op": "run", "cmd": format!("LOGFILEPATH {}", folder.display())})
                .to_string(),
        );
        app.automation_op(r#"{"op":"run","cmd":"LOGFILEON"}"#);
        app.command_line.push_output("a line for the log");
        let path = super::log_file_path().expect("a log file");
        app.automation_op(r#"{"op":"run","cmd":"LOGFILEOFF"}"#);
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_dir_all(&folder);
        assert!(path.starts_with(&folder));
        assert!(text.contains("a line for the log"), "{text}");
        assert!(!super::log_file_mode());
        super::set_log_file_folder("");
    }
}
