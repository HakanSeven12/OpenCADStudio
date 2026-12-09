//! Plot system variables and the page-setup import command. `PLOTOFFSET`,
//! `PAPERUPDATE`, `PLOTROTMODE`, `PLOTTRANSPARENCYOVERRIDE` and
//! `BACKGROUNDPLOT` are plot preferences of the application, kept with the
//! Plot dialog's persisted settings; `CTAB` and `TILEMODE` say which layout
//! of the drawing is current, `CVPORT` which viewport. Each is typeable on
//! its own (`PLOTOFFSET 1`, `CTAB Layout1`) and through `SETVAR`, and a bare
//! name prompts for the value like the other variables. `PSETUPIN` brings named page setups in
//! from another drawing (see `app::update::page_setup_import`).

use crate::app::{Message, OpenCADStudio};
use iced::Task;

/// The variables this family answers for, for the command registry and the
/// `SETVAR ?` listing.
pub(crate) const PLOT_SYSVARS: &[&str] = &[
    "PLOTOFFSET",
    "PAPERUPDATE",
    "PLOTROTMODE",
    "PLOTTRANSPARENCYOVERRIDE",
    "BACKGROUNDPLOT",
    "CTAB",
    "TILEMODE",
    "CVPORT",
];

/// What setting a variable did.
enum Outcome {
    /// The value was set (or was already that); the variable is part of the
    /// application's settings and persists with them.
    Preference(String),
    /// The value was set and the drawing changed accordingly, possibly with
    /// a follow-up task (a layout switch).
    Drawing(String, Task<Message>),
    /// No value given: the current one, for the prompt.
    Current(String),
}

impl OpenCADStudio {
    pub(crate) fn dispatch_plotvars(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        // PSETUPIN [file [* | name,name…]] — the dash form is the same
        // command; both read the file and report on the command line.
        for name in ["PSETUPIN", "-PSETUPIN"] {
            if cmd == name {
                return Some(self.on_psetupin(""));
            }
            if let Some(args) = cmd.strip_prefix(name).filter(|rest| rest.starts_with(' ')) {
                return Some(self.on_psetupin(args));
            }
        }
        let rest = cmd.trim();
        let mut parts = rest.splitn(2, char::is_whitespace);
        let name = parts.next().unwrap_or("").to_ascii_uppercase();
        if !PLOT_SYSVARS.contains(&name.as_str()) {
            return None;
        }
        let value = parts.next().map(str::trim).filter(|v| !v.is_empty());
        let task = match self.plot_sysvar(i, &name, value) {
            Ok(Outcome::Preference(shown)) => {
                self.persist_settings_if_changed();
                self.command_line.push_output(&format!("{name} = {shown}"));
                Task::none()
            }
            Ok(Outcome::Drawing(shown, task)) => {
                self.command_line.push_output(&format!("{name} = {shown}"));
                task
            }
            Ok(Outcome::Current(current)) => {
                self.command_line
                    .push_output(crate::tf!("Enter new value for {name} <{current}>:").as_ref());
                self.pending.pending_setvar = Some(name);
                Task::none()
            }
            Err(error) => {
                self.command_line.push_rejection(&error);
                Task::none()
            }
        };
        Some(task)
    }

    fn plot_sysvar(
        &mut self,
        i: usize,
        name: &str,
        value: Option<&str>,
    ) -> Result<Outcome, String> {
        let parse_range = |value: &str, max: u8| -> Result<u8, String> {
            value
                .parse::<u8>()
                .ok()
                .filter(|v| *v <= max)
                .ok_or_else(|| format!("SETVAR: integer from 0 to {max} required."))
        };
        let d = &mut self.plot_ui.plot_dialog;
        match name {
            "PLOTOFFSET" => Ok(match value {
                Some(v) => {
                    d.plot_offset_from_edge = parse_range(v, 1)? == 1;
                    Outcome::Preference((d.plot_offset_from_edge as u8).to_string())
                }
                None => Outcome::Current((d.plot_offset_from_edge as u8).to_string()),
            }),
            "PAPERUPDATE" => Ok(match value {
                Some(v) => {
                    d.paper_update = parse_range(v, 1)?;
                    Outcome::Preference(d.paper_update.to_string())
                }
                None => Outcome::Current(d.paper_update.to_string()),
            }),
            "PLOTROTMODE" => Ok(match value {
                Some(v) => {
                    d.plot_rot_mode = parse_range(v, 2)?;
                    Outcome::Preference(d.plot_rot_mode.to_string())
                }
                None => Outcome::Current(d.plot_rot_mode.to_string()),
            }),
            "PLOTTRANSPARENCYOVERRIDE" => Ok(match value {
                Some(v) => {
                    d.transparency_override = parse_range(v, 2)?;
                    Outcome::Preference(d.transparency_override.to_string())
                }
                None => Outcome::Current(d.transparency_override.to_string()),
            }),
            // Bit 1: single plots run in the background; bit 2: batch plots.
            "BACKGROUNDPLOT" => {
                let current = d.background as u8 | (d.background_publish as u8) << 1;
                Ok(match value {
                    Some(v) => {
                        let bits = parse_range(v, 3)?;
                        d.background = bits & 1 != 0;
                        d.background_publish = bits & 2 != 0;
                        Outcome::Preference(bits.to_string())
                    }
                    None => Outcome::Current(current.to_string()),
                })
            }
            "CTAB" => {
                let current = self.tabs[i].scene.session.current_layout.clone();
                let Some(v) = value else {
                    return Ok(Outcome::Current(current));
                };
                let Some(target) = self.tabs[i]
                    .scene
                    .layout_names()
                    .into_iter()
                    .find(|layout| layout.eq_ignore_ascii_case(v))
                else {
                    return Err(format!("CTAB: no layout named \"{v}\"."));
                };
                let task = if target == current {
                    Task::none()
                } else {
                    self.on_layout_switch(target.clone())
                };
                Ok(Outcome::Drawing(target, task))
            }
            // 1: model space; 0: the paper layout that was last current (the
            // drawing's own `CTAB`), else the first one.
            "TILEMODE" => {
                let in_model = self.tabs[i].scene.session.current_layout == "Model";
                let Some(v) = value else {
                    return Ok(Outcome::Current((in_model as u8).to_string()));
                };
                let model = parse_range(v, 1)? == 1;
                if model == in_model {
                    return Ok(Outcome::Drawing((model as u8).to_string(), Task::none()));
                }
                let target = if model {
                    "Model".to_string()
                } else {
                    let scene = &self.tabs[i].scene;
                    let layouts = scene.layout_names();
                    crate::io::saved_active_layout(&scene.session.document)
                        .filter(|saved| saved != "Model" && layouts.contains(saved))
                        .or_else(|| layouts.into_iter().find(|layout| layout != "Model"))
                        .ok_or_else(|| "TILEMODE: the drawing has no paper layout.".to_string())?
                };
                let task = self.on_layout_switch(target);
                Ok(Outcome::Drawing((model as u8).to_string(), task))
            }
            // The current viewport. Model: the tiled viewports count from 2
            // in pane order, setting one makes it current (as the pointer
            // entering it does). A layout: 1 is the sheet, a viewport's id
            // enters that viewport.
            "CVPORT" => {
                let scene = &self.tabs[i].scene;
                let current = scene.current_viewport_number();
                let Some(v) = value else {
                    return Ok(Outcome::Current(current.to_string()));
                };
                let n: i16 = v
                    .parse()
                    .map_err(|_| "CVPORT: an integer is required.".to_string())?;
                if n == current {
                    return Ok(Outcome::Drawing(n.to_string(), Task::none()));
                }
                if scene.session.current_layout == "Model" {
                    let count = scene.view_state.model_tiles.borrow().len() as i16;
                    if !(2..2 + count).contains(&n) {
                        return Err(if count == 1 {
                            "CVPORT: the Model tab has one viewport, 2.".to_string()
                        } else {
                            format!("CVPORT: the Model tab has viewports 2 to {}.", 1 + count)
                        });
                    }
                    self.focus_model_pane((n - 2) as usize);
                    return Ok(Outcome::Drawing(n.to_string(), Task::none()));
                }
                if n == 1 {
                    return Ok(Outcome::Drawing(
                        n.to_string(),
                        Task::done(Message::Space(crate::ui::messages::SpaceMsg::ExitViewport)),
                    ));
                }
                let layout_block = scene.current_layout_block_handle_pub();
                let target = scene.session.document.entities().find_map(|e| match e {
                    document::EntityType::Viewport(vp)
                        if vp.id == n && vp.common.owner_handle == layout_block =>
                    {
                        Some(vp.common.handle)
                    }
                    _ => None,
                });
                match target {
                    Some(handle) => Ok(Outcome::Drawing(
                        n.to_string(),
                        Task::done(Message::Space(
                            crate::ui::messages::SpaceMsg::EnterViewport(handle),
                        )),
                    )),
                    None => Err(format!("CVPORT: this layout has no viewport {n}.")),
                }
            }
            _ => Err(format!("SETVAR: unknown variable \"{name}\".")),
        }
    }
}

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 400,
    dispatch: |app, cmd, i| app.dispatch_plotvars(cmd, i),
});

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;

    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    fn last_line(app: &OpenCADStudio) -> String {
        app.command_line
            .history
            .last()
            .map(|line| line.text.clone())
            .unwrap_or_default()
    }

    #[test]
    fn plot_preferences_are_typeable_directly_and_through_setvar() {
        let mut app = app();
        let _ = app.run_command_line("PLOTOFFSET 1");
        assert!(app.plot_ui.plot_dialog.plot_offset_from_edge);
        assert_eq!(last_line(&app), "PLOTOFFSET = 1");
        let _ = app.run_command_line("SETVAR PAPERUPDATE 1");
        assert_eq!(app.plot_ui.plot_dialog.paper_update, 1);
        let _ = app.run_command_line("PLOTROTMODE 0");
        assert_eq!(app.plot_ui.plot_dialog.plot_rot_mode, 0);
        let _ = app.run_command_line("PLOTTRANSPARENCYOVERRIDE 2");
        assert_eq!(app.plot_ui.plot_dialog.transparency_override, 2);
        // Out-of-range values are refused and leave the setting alone.
        let _ = app.run_command_line("PLOTROTMODE 3");
        assert_eq!(app.plot_ui.plot_dialog.plot_rot_mode, 0);
        assert!(last_line(&app).contains("0 to 2"));
        // The preferences reach the persisted plot config.
        let config = app.current_config();
        assert!(config.plot.plot_offset_from_edge);
        assert_eq!(config.plot.transparency_override, 2);
    }

    #[test]
    fn backgroundplot_maps_to_the_two_background_switches() {
        let mut app = app();
        let _ = app.run_command_line("BACKGROUNDPLOT 2");
        assert!(!app.plot_ui.plot_dialog.background);
        assert!(app.plot_ui.plot_dialog.background_publish);
        let _ = app.run_command_line("BACKGROUNDPLOT 3");
        assert!(app.plot_ui.plot_dialog.background && app.plot_ui.plot_dialog.background_publish);
        let _ = app.run_command_line("BACKGROUNDPLOT");
        assert_eq!(app.pending.pending_setvar.as_deref(), Some("BACKGROUNDPLOT"));
        assert!(last_line(&app).contains("<3>"));
    }

    #[test]
    fn ctab_and_tilemode_switch_the_current_layout() {
        let mut app = app();
        assert_eq!(app.tabs[app.active_tab].scene.session.current_layout, "Model");
        let _ = app.run_command_line("CTAB layout1");
        assert_eq!(app.tabs[app.active_tab].scene.session.current_layout, "Layout1");
        assert_eq!(last_line(&app), "CTAB = Layout1");
        let _ = app.run_command_line("TILEMODE 1");
        assert_eq!(app.tabs[app.active_tab].scene.session.current_layout, "Model");
        // Back to paper space: the layout that was current last.
        let _ = app.run_command_line("SETVAR TILEMODE 0");
        assert_eq!(app.tabs[app.active_tab].scene.session.current_layout, "Layout1");
        let _ = app.run_command_line("CTAB Nowhere");
        assert!(last_line(&app).contains("no layout named"));
        assert_eq!(app.tabs[app.active_tab].scene.session.current_layout, "Layout1");
        let _ = app.run_command_line("CTAB");
        assert!(last_line(&app).contains("<Layout1>"));
        assert_eq!(app.pending.pending_setvar.as_deref(), Some("CTAB"));
    }

    #[test]
    fn cvport_makes_a_model_viewport_current() {
        let mut app = app();
        let i = app.active_tab;
        // One viewport: it is 2, and there is no other.
        let _ = app.run_command_line("CVPORT");
        assert!(last_line(&app).contains("<2>"));
        let _ = app.run_command_line("CVPORT 3");
        assert!(last_line(&app).contains("one viewport"));
        let _ = app.run_command_line("-VPORTS 3L");
        assert_eq!(app.tabs[i].scene.view_state.model_tiles.borrow().len(), 3);
        assert_eq!(app.tabs[i].scene.view_state.active_model_tile.get(), 0);
        let _ = app.run_command_line("CVPORT 4");
        assert_eq!(app.tabs[i].scene.view_state.active_model_tile.get(), 2);
        assert_eq!(last_line(&app), "CVPORT = 4");
        let _ = app.run_command_line("SETVAR CVPORT 3");
        assert_eq!(app.tabs[i].scene.view_state.active_model_tile.get(), 1);
        assert_eq!(app.tabs[i].scene.current_viewport_number(), 3);
        // Out of range and not a number: refused, nothing changes.
        let _ = app.run_command_line("CVPORT 5");
        assert!(last_line(&app).contains("2 to 4"));
        let _ = app.run_command_line("CVPORT x");
        assert!(last_line(&app).contains("integer"));
        assert_eq!(app.tabs[i].scene.view_state.active_model_tile.get(), 1);
    }

    #[test]
    fn cvport_gives_each_model_viewport_its_own_view() {
        let mut app = app();
        let i = app.active_tab;
        let _ = app.run_command_line("-VPORTS 2V");
        let _ = app.run_command_line("CVPORT 3");
        let _ = app.run_command_line("-VIEW SEISO");
        let iso = app.tabs[i].scene.view_state.camera.borrow().pitch;
        let _ = app.run_command_line("CVPORT 2");
        let top = app.tabs[i].scene.view_state.camera.borrow().pitch;
        assert!(
            (iso - top).abs() > 1e-3,
            "the second viewport turned, the first did not"
        );
        let _ = app.run_command_line("CVPORT 3");
        assert!((app.tabs[i].scene.view_state.camera.borrow().pitch - iso).abs() < 1e-6);
    }

    #[test]
    fn vports_gives_the_panes_their_size_at_once() {
        let mut app = app();
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        let _ = app.run_command_line("-VPORTS 2V");
        // Without a frame in between: a ZOOM in the right-hand pane fits a
        // pane half as wide as the canvas.
        let tiles = app.tabs[i].scene.view_state.model_tiles.borrow();
        assert_eq!(tiles.len(), 2);
        assert!(tiles[1].rect.x > 0.4 && tiles[1].rect.width < 0.6);
    }

    #[test]
    fn cvport_on_a_layout_is_the_sheet_or_a_viewport() {
        let mut app = app();
        let _ = app.run_command_line("CTAB Layout1");
        let _ = app.run_command_line("CVPORT");
        assert!(last_line(&app).contains("<1>"));
        let _ = app.run_command_line("CVPORT 9");
        assert!(last_line(&app).contains("no viewport 9"));
    }
}
