//! The export and import chooser of Customize User Interface: what the user
//! has goes into it, and what the user ticks goes to a file, or from a file
//! into the user's panels, commands, keys and aliases.

use std::collections::BTreeMap;

use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::ui::user_icons;
use crate::ui::window::cui_transfer::{own_entries, Custom, Msg, Transfer};
use crate::ui::window::ribbon_customize::{file_to_string, panels_from_str, Msg as WindowMsg};

fn window_msg(m: WindowMsg) -> Message {
    Message::RibbonCustomize(m)
}

/// Pick a file to import: its name and text, or why it could not be read.
pub(in crate::app) fn pick_import() -> Task<Message> {
    #[cfg(target_arch = "wasm32")]
    return Task::none();
    #[cfg(not(target_arch = "wasm32"))]
    Task::perform(
        async {
            let handle = crate::sys::file_dialog()
                .add_filter("JSON (*.json)", &["json"])
                .pick_file()
                .await?;
            let path = crate::sys::handle_path(&handle);
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            Some(
                std::fs::read_to_string(&path)
                    .map(|text| (name, text))
                    .map_err(|e| e.to_string()),
            )
        },
        |picked| window_msg(WindowMsg::Transfer(Msg::Picked(picked))),
    )
}

/// Write `text` to a file the user picks.
fn save(text: String) -> Task<Message> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = text;
        return Task::none();
    }
    #[cfg(not(target_arch = "wasm32"))]
    Task::perform(
        async move {
            let handle = crate::sys::file_dialog()
                .set_file_name("customization.json")
                .add_filter("JSON (*.json)", &["json"])
                .save_file()
                .await?;
            let path = crate::sys::handle_path(&handle);
            Some(
                std::fs::write(&path, text)
                    .map(|()| path.display().to_string())
                    .map_err(|e| e.to_string()),
            )
        },
        |result| window_msg(WindowMsg::Exported(result)),
    )
}

impl OpenCADStudio {
    /// What the user has: the panels, the own commands, every key and every
    /// alias.
    fn customization(&self) -> Custom {
        Custom {
            panels: self.ribbon.custom_panels().to_vec(),
            commands: self.ribbon.user_commands().to_vec(),
            shortcuts: self
                .shortcut_editor
                .shortcut_bindings
                .iter()
                .map(|(key, command)| (key.clone(), command.clone()))
                .collect(),
            aliases: self
                .command_aliases
                .iter()
                .map(|(alias, command)| (alias.clone(), command.clone()))
                .collect(),
        }
    }

    /// Export…: the chooser with the user's panels and commands, and the
    /// keys and aliases that are not the shipped ones.
    pub(in crate::app) fn open_cui_export(&mut self) {
        let mut mine = self.customization();
        mine.shortcuts = own_entries(mine.shortcuts, &crate::app::shortcuts::default_bindings());
        let shipped: BTreeMap<String, String> =
            crate::app::alias::default_map().into_iter().collect();
        mine.aliases = own_entries(mine.aliases, &shipped);
        if let Some(window) = self.menus.ribbon_customize.as_mut() {
            window.transfer = Some(Transfer::export(mine));
        }
    }

    pub(in crate::app) fn on_cui_transfer(&mut self, msg: Msg) -> Task<Message> {
        if self.menus.ribbon_customize.is_none() {
            return Task::none();
        }
        match msg {
            Msg::Picked(None) => {}
            Msg::Picked(Some(picked)) => {
                let read =
                    picked.and_then(|(name, text)| panels_from_str(&text).map(|file| (name, file)));
                match read {
                    Ok((name, file)) => {
                        let have = self.customization();
                        if let Some(window) = self.menus.ribbon_customize.as_mut() {
                            window.review = None;
                            window.transfer = Some(Transfer::import(file, name, &have));
                        }
                    }
                    // What the user has stays as it was.
                    Err(error) => self.command_line.push_error(
                        crate::tr!("ribbon-customize", "import-failed", error = error).as_ref(),
                    ),
                }
            }
            Msg::OtherFile => return pick_import(),
            Msg::Cancel => {
                if let Some(window) = self.menus.ribbon_customize.as_mut() {
                    window.transfer = None;
                }
            }
            Msg::Done => {
                let Some(transfer) = self
                    .menus
                    .ribbon_customize
                    .as_mut()
                    .and_then(|window| window.transfer.take())
                else {
                    return Task::none();
                };
                if !transfer.is_import() {
                    let chosen = transfer.chosen();
                    return save(file_to_string(
                        &chosen.panels,
                        &chosen.commands,
                        &chosen.shortcuts,
                        &chosen.aliases,
                        transfer.pictures(),
                    ));
                }
                self.apply_cui_import(&transfer);
            }
            msg => {
                if let Some(transfer) = self
                    .menus
                    .ribbon_customize
                    .as_mut()
                    .and_then(|window| window.transfer.as_mut())
                {
                    transfer.update(&msg);
                }
            }
        }
        Task::none()
    }

    /// The ticked items of an import go into what the user has.
    fn apply_cui_import(&mut self, transfer: &Transfer) {
        let before = self.customization();
        let summary = transfer.summary();
        let after = transfer.apply(&before, |name| self.command_name_owner(name).is_none());
        if after == before {
            self.command_line
                .push_info(&crate::tr!("cui-transfer", "nothing-imported"));
            return;
        }
        let selected = (!after.panels.is_empty()).then_some(0);
        self.ribbon.set_custom_panels(after.panels);
        self.ribbon.set_user_commands(after.commands);
        user_icons::drop_unused(&before.commands, self.ribbon.user_commands());
        if after.shortcuts != before.shortcuts {
            self.shortcut_editor.shortcut_bindings = after.shortcuts.into_iter().collect();
            crate::app::shortcuts::sync_space_dispatch_flag(
                &self.shortcut_editor.shortcut_bindings,
            );
        }
        if after.aliases != before.aliases {
            self.set_command_aliases(after.aliases.into_iter().collect());
        }
        self.save_config();
        let own = self.reopened_command_editor();
        if let Some(window) = self.menus.ribbon_customize.as_mut() {
            window.selected = selected;
            window.command = None;
            window.draft.clear();
            window.own = own;
        }
        self.command_line.push_info(&crate::i18n::plain(crate::tr!(
            "cui-transfer",
            "imported",
            summary = summary
        )));
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{Message, OpenCADStudio};
    use crate::ui::ribbon::{CustomPanel, RibbonMsg};
    use crate::ui::user_commands::UserCommand;
    use crate::ui::window::cui_transfer::{Group, Msg};
    use crate::ui::window::ribbon_customize::{panels_from_str, Msg as WindowMsg};

    fn send(app: &mut OpenCADStudio, m: Msg) {
        let _ = app.update(Message::RibbonCustomize(WindowMsg::Transfer(m)));
    }

    fn command(name: &str, sequence: &str) -> UserCommand {
        UserCommand {
            name: name.into(),
            sequence: sequence.into(),
            ..UserCommand::default()
        }
    }

    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.ribbon.set_custom_panels(vec![CustomPanel {
            title: "Mine".into(),
            commands: vec!["LINE".into(), "SPOT".into()],
        }]);
        app.ribbon
            .set_user_commands(vec![command("SPOT", "POINT"), command("LONE", "ERASE")]);
        app.shortcut_editor
            .shortcut_bindings
            .insert("CTRL+SHIFT+Q".into(), "SPOT".into());
        app.command_aliases.insert("QQSP".into(), "SPOT".into());
        let _ = app.update(Message::Ribbon(RibbonMsg::CustomizeOpen));
        app
    }

    /// Export… offers the user's own things only; what is ticked is what the
    /// file has, and the file brings it into another profile.
    #[test]
    fn an_export_holds_the_ticked_items_and_imports_elsewhere() {
        let mut app = app();
        let _ = app.update(Message::RibbonCustomize(WindowMsg::Export));
        let transfer = app
            .menus
            .ribbon_customize
            .as_ref()
            .and_then(|window| window.transfer.clone())
            .expect("the chooser is open");
        assert_eq!(
            transfer.summary(),
            "1 panel · 2 commands · 1 shortcut · 1 alias"
        );
        send(&mut app, Msg::Group(Group::Commands));
        let transfer = app
            .menus
            .ribbon_customize
            .as_ref()
            .unwrap()
            .transfer
            .clone()
            .unwrap();
        // SPOT goes with the panel; LONE is left out.
        let chosen = transfer.chosen();
        assert_eq!(chosen.commands, [command("SPOT", "POINT")]);
        let text = crate::ui::window::ribbon_customize::file_to_string(
            &chosen.panels,
            &chosen.commands,
            &chosen.shortcuts,
            &chosen.aliases,
            true,
        );
        assert!(panels_from_str(&text).is_ok());

        let mut other = OpenCADStudio::new_for_test();
        let _ = other.update(Message::Ribbon(RibbonMsg::CustomizeOpen));
        send(
            &mut other,
            Msg::Picked(Some(Ok(("mine.json".into(), text)))),
        );
        // Nothing changes before Import.
        assert!(other.ribbon.custom_panels().is_empty());
        send(&mut other, Msg::Done);
        assert_eq!(other.ribbon.custom_panels(), app.ribbon.custom_panels());
        assert_eq!(other.ribbon.user_commands(), [command("SPOT", "POINT")]);
        assert_eq!(
            other.shortcut_editor.shortcut_bindings["CTRL+SHIFT+Q"],
            "SPOT"
        );
        assert_eq!(other.command_aliases["QQSP"], "SPOT");
        assert!(other
            .menus
            .ribbon_customize
            .as_ref()
            .unwrap()
            .transfer
            .is_none());
    }

    /// A file that cannot be read changes nothing and opens no chooser.
    #[test]
    fn a_bad_file_changes_nothing() {
        let mut app = app();
        let before = app.ribbon.layout().clone();
        send(
            &mut app,
            Msg::Picked(Some(Ok(("x.json".into(), "garbage".into())))),
        );
        send(&mut app, Msg::Picked(Some(Err("unreadable".into()))));
        assert!(app
            .menus
            .ribbon_customize
            .as_ref()
            .unwrap()
            .transfer
            .is_none());
        assert_eq!(app.ribbon.layout(), &before);
    }
}
