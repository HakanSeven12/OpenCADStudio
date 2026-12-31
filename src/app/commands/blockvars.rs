//! Block system variables. `BLOCKMRULIST`, `BLOCKREDEFINEMODE` and
//! `BLOCKNAVIGATE` are application preferences kept with the settings;
//! `EXPLMODE` lives in the drawing; `INSNAME` is the session's default block
//! name; `BLOCKSTATE` is read-only. Each answers to its bare name (prompting
//! for the value) and to `SETVAR NAME value`, with the reference's messages.

use crate::app::{Message, OpenCADStudio};
use iced::Task;

/// The variables this family answers for, for the command registry and the
/// `SETVAR ?` listing.
pub(crate) const BLOCK_SYSVARS: &[&str] = &[
    "BLOCKMRULIST",
    "BLOCKREDEFINEMODE",
    "BLOCKNAVIGATE",
    "BLOCKSTATE",
    "EXPLMODE",
    "INSNAME",
    "REFEDITNAME",
    "XEDIT",
    "XFADECTL",
];

/// EXPLMODE of the drawing (default 1).
pub(crate) fn explmode(document: &document::Document) -> i16 {
    crate::io::drawing_variable(document, "EXPLMODE")
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(1)
}

/// A variable that holds a whole number from 0 to `max`: how it is read, and
/// how a number in range is stored on the tab `i`.
struct NumberVar {
    name: &'static str,
    max: i32,
    read: fn(&OpenCADStudio, usize) -> i32,
    write: fn(&mut OpenCADStudio, usize, i32),
}

const NUMBER_VARS: [NumberVar; 5] = [
    NumberVar {
        name: "BLOCKMRULIST",
        max: 100,
        read: |app, _| app.prefs.block_mru_list as i32,
        write: |app, _, n| {
            app.prefs.block_mru_list = n as u8;
            app.trim_recent_blocks();
            app.persist_settings_if_changed();
        },
    },
    NumberVar {
        name: "BLOCKREDEFINEMODE",
        max: 2,
        read: |app, _| app.prefs.block_redefine_mode as i32,
        write: |app, _, n| {
            app.prefs.block_redefine_mode = n as u8;
            app.persist_settings_if_changed();
        },
    },
    NumberVar {
        name: "XEDIT",
        max: 1,
        read: |app, i| app.tabs[i].scene.session.document.header.xedit as i32,
        write: |app, i, n| {
            if app.tabs[i].scene.session.document.header.xedit != (n == 1) {
                app.push_undo_snapshot(i, "XEDIT");
                app.tabs[i].scene.session.document.header.xedit = n == 1;
                app.tabs[i].dirty = true;
            }
        },
    },
    NumberVar {
        name: "XFADECTL",
        max: 90,
        read: |app, _| app.display_options.refedit,
        write: |app, _, n| {
            app.prefs.xfadectl = n.clamp(0, 90) as u8;
            app.sync_display_options();
            app.persist_settings_if_changed();
            for tab in &mut app.tabs {
                if !tab.is_start {
                    tab.scene.recolor_meshes();
                    tab.scene.bump_geometry();
                }
            }
        },
    },
    NumberVar {
        name: "EXPLMODE",
        max: 1,
        read: |app, i| explmode(&app.tabs[i].scene.session.document) as i32,
        write: |app, i, n| {
            if n != explmode(&app.tabs[i].scene.session.document) as i32 {
                app.push_undo_snapshot(i, "EXPLMODE");
                crate::io::set_drawing_variable(
                    &mut app.tabs[i].scene.session.document,
                    "EXPLMODE",
                    &n.to_string(),
                );
                app.tabs[i].dirty = true;
            }
        },
    },
];

impl OpenCADStudio {
    pub(crate) fn dispatch_blockvars(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let rest = cmd.trim();
        let mut parts = rest.splitn(2, char::is_whitespace);
        let name = parts.next().unwrap_or("").to_ascii_uppercase();
        if !BLOCK_SYSVARS.contains(&name.as_str()) {
            return None;
        }
        let value = parts.next().map(str::trim).filter(|v| !v.is_empty());
        match name.as_str() {
            "BLOCKSTATE" => {
                let state = u8::from(self.panels_shown.show_block_palette);
                self.command_line
                    .push_output(&format!("BLOCKSTATE = {state} (read only)"));
            }
            "REFEDITNAME" => {
                let name = self.tabs[i]
                    .refedit_session
                    .as_ref()
                    .map(|s| s.block_name.clone())
                    .unwrap_or_default();
                self.command_line
                    .push_output(&format!("REFEDITNAME = \"{name}\" (read only)"));
            }
            "INSNAME" | "BLOCKNAVIGATE" => {
                let current = if name == "INSNAME" {
                    self.tabs[i].insname.clone()
                } else {
                    self.prefs.block_navigate.clone()
                };
                match value {
                    Some(v) => {
                        let v = if v == "." {
                            String::new()
                        } else {
                            v.trim_matches('"').to_string()
                        };
                        if name == "INSNAME" {
                            self.tabs[i].insname = v;
                        } else {
                            self.prefs.block_navigate = if v.is_empty() { ".".to_string() } else { v };
                            self.persist_settings_if_changed();
                        }
                    }
                    None => {
                        self.command_line.push_output(
                            &crate::ui::command_line::value_prompt_or_none(&name, &current),
                        );
                        self.pending.pending_setvar = Some(name);
                    }
                }
            }
            _ => {
                let variable = NUMBER_VARS.iter().find(|variable| variable.name == name)?;
                self.set_number_variable(i, variable, value);
            }
        }
        Some(Task::none())
    }

    /// Stores `value` in `variable`, or asks for one when there is none or it
    /// does not fit.
    fn set_number_variable(&mut self, i: usize, variable: &NumberVar, value: Option<&str>) {
        let current = (variable.read)(self, i);
        let max = variable.max;
        match value.map(str::parse::<i32>) {
            Some(Ok(n)) if (0..=max).contains(&n) => {
                (variable.write)(self, i, n);
                return;
            }
            Some(Ok(_)) => self.command_line.push_rejection(&if max == 1 {
                "Requires 0 or 1 only.".to_string()
            } else {
                format!("Requires an integer between 0 and {max}.")
            }),
            Some(Err(_)) => self
                .command_line
                .push_rejection("Requires an integer value."),
            None => {}
        }
        self.command_line
            .push_output(&crate::ui::command_line::value_prompt(variable.name, &current));
        self.pending.pending_setvar = Some(variable.name.to_string());
    }
}

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 410,
    dispatch: |app, cmd, i| app.dispatch_blockvars(cmd, i),
});
