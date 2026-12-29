//! The user's ribbon panels as they were kept before the customization
//! file held them: a title and a list of commands each, on the My Tools
//! tab. They move into the user's customization file once, and an exported
//! panels file (`.json`) can still be read by CUIIMPORT.

use std::collections::BTreeMap;

use super::command::{id_for, CommandDef};
use super::edit_ribbon as er;
use super::import::Incoming;
use super::merge::Cui;
use super::ribbon::{ButtonStyle, PanelItem, PanelRow, MY_TOOLS};
use super::share::Shared;
use super::{main_cui, CuiFile, Image};
use crate::ui::ribbon::CustomPanel;
use crate::ui::user_commands::UserCommand;

/// Marker of an exported panels file.
const FILE_MARK: &str = "opencad-ribbon-panels";
const FILE_VERSION: u32 = 3;

/// Version 2 added the commands and their pictures (file name, and bytes in
/// base64), version 3 the keyboard shortcuts and the command aliases.
#[derive(serde::Deserialize)]
struct PanelsFile {
    format: String,
    version: u32,
    panels: Vec<CustomPanel>,
    #[serde(default)]
    commands: Vec<UserCommand>,
    #[serde(default)]
    icons: BTreeMap<String, String>,
    #[serde(default)]
    shortcuts: BTreeMap<String, String>,
    #[serde(default)]
    aliases: BTreeMap<String, String>,
}

/// What an exported panels file's text holds, to import; anything else is
/// an error.
pub fn incoming_from_str(text: &str) -> Result<Incoming, String> {
    use base64::Engine as _;
    let old: PanelsFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if old.format != FILE_MARK {
        return Err(format!("not a panels file: format \"{}\"", old.format));
    }
    if old.version == 0 || old.version > FILE_VERSION {
        return Err(format!("unsupported panels file version {}", old.version));
    }
    let table = |rows: BTreeMap<String, String>, name: fn(&str) -> String| {
        rows.into_iter()
            .map(|(key, command)| (name(&key), command.trim().to_uppercase()))
            .filter(|(key, command)| !key.is_empty() && !command.is_empty())
            .collect()
    };
    let shared = Shared {
        aliases: table(old.aliases, |alias| alias.trim().to_uppercase()),
        keys: table(old.shortcuts, crate::ui::window::shortcuts::normalize_key),
        pictures: old
            .icons
            .into_iter()
            .filter_map(|(name, text)| {
                let bytes = base64::engine::general_purpose::STANDARD.decode(text.trim());
                Some((name, bytes.ok()?))
            })
            .collect(),
        ..Shared::default()
    };
    let mut file = CuiFile::default();
    add_commands(&mut file, main_cui(), &old.commands);
    let below = Cui::new(main_cui().clone(), Vec::new(), file.clone());
    add_to_my_tools(&mut file, below.resolved(), &old.panels);
    Ok(Incoming::of(file, shared, false))
}

/// Put `commands`, the user's as they were kept before the customization
/// file held them, into the user's file.
pub fn add_commands(user: &mut CuiFile, resolved: &CuiFile, commands: &[UserCommand]) {
    for command in commands {
        let id = id_for(&command.name, |id| {
            resolved.command(id).is_some() || user.command(id).is_some()
        });
        // Each entry ends with `;`, Enter: an empty one is Enter alone.
        let macro_: String = crate::ui::user_commands::sequence_rows(&command.sequence)
            .iter()
            .map(|row| format!("{};", crate::ui::user_commands::typed_backslashes(row)))
            .collect();
        let picture = command.icon.clone().map(Image::File);
        user.commands.push(CommandDef {
            id,
            name: command.title().to_string(),
            macro_,
            help: command.tooltip.clone(),
            small: picture.clone(),
            large: picture,
            group: String::new(),
            cli: command.name.trim().to_ascii_uppercase(),
        });
    }
}

/// Put `panels` into the user's file as panels on the My Tools tab, each
/// one row of large buttons with their names, as the ribbon drew them:
/// how many came over.
pub fn add_to_my_tools(user: &mut CuiFile, resolved: &CuiFile, panels: &[CustomPanel]) -> usize {
    let mut resolved = resolved.clone();
    let mut count = 0;
    for (index, panel) in panels.iter().enumerate() {
        let commands: Vec<&str> = panel
            .commands
            .iter()
            .map(|c| c.trim())
            .filter(|c| !c.is_empty())
            .collect();
        if commands.is_empty() {
            continue;
        }
        let title = if panel.title.trim().is_empty() {
            let n = index + 1;
            crate::tr!("ribbon-customize", "default-title", n = n)
        } else {
            panel.title.clone()
        };
        let alias = er::new_panel(user, &resolved, &title);
        if let Some(made) = user.ribbon_panel(&alias).cloned() {
            resolved.ribbon_panels.push(made);
        }
        let items = commands
            .iter()
            .map(|command| {
                let mut item = er::new_button(&resolved, &alias, "", command);
                if let PanelItem::Button { style, .. } = &mut item {
                    *style = ButtonStyle::LargeVertical;
                }
                item
            })
            .collect();
        let _ = er::set_panel(user, &resolved, &alias, |def| {
            def.rows = vec![PanelRow {
                items,
                title: String::new(),
            }];
            def.slideout_from = Some(1);
        });
        if er::tab_add_panel(user, &resolved, MY_TOOLS, &alias, None).is_ok() {
            count += 1;
        }
        if let Some(tab) = user.ribbon_tab(MY_TOOLS).cloned() {
            match resolved
                .ribbon_tabs
                .iter_mut()
                .find(|t| t.alias == tab.alias)
            {
                Some(known) => *known = tab,
                None => resolved.ribbon_tabs.push(tab),
            }
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel(title: &str, commands: &[&str]) -> CustomPanel {
        CustomPanel {
            title: title.into(),
            commands: commands.iter().map(|c| c.to_string()).collect(),
        }
    }

    /// A `\\` in an old command was a character like any other: the macro
    /// it becomes types the same entries, with `/` in a path.
    #[test]
    fn a_windows_path_in_an_old_command_stays_whole() {
        for (old, now) in [
            (r"APPLOAD C:\lisp\my.lsp", r"APPLOAD C:/lisp/my.lsp"),
            (
                r"APPLOAD C:\my dir\old lisp\my.lsp",
                r"APPLOAD C:/my dir/old lisp/my.lsp",
            ),
            (
                r"SCRIPT;\\server\share\a.scr",
                "SCRIPT\n//server/share/a.scr",
            ),
            (r"LSP ..\my.lsp;LINE", "LSP ../my.lsp\nLINE"),
            (
                r#"APPLOAD "C:\my dir\my.lsp""#,
                r#"APPLOAD "C:\my dir\my.lsp""#,
            ),
            (
                "(load \"C:\\\\my.lsp\")\nMYCMD",
                "(load \"C:\\\\my.lsp\")\nMYCMD",
            ),
            (r"TEXT;one\Ptwo", "TEXT\none\\Ptwo"),
            (r"TEXT;\;LINE", "TEXT\n\"\\\"\nLINE"),
        ] {
            let mut user = CuiFile::default();
            let command = UserCommand {
                name: "MINE".into(),
                sequence: old.into(),
                ..UserCommand::default()
            };
            add_commands(&mut user, crate::ui::cui::main_cui(), &[command]);
            let run = crate::ui::cui::xml::macro_rows(&user.commands[0].macro_).expect(old);
            assert_eq!(run.rows.join("\n"), now, "{old}");
        }
    }

    /// Two old panels become two My Tools panels of one row of large
    /// buttons each; an empty one is left out.
    #[test]
    fn old_panels_come_over_to_my_tools_looking_the_same() {
        let cui = Cui::new(
            crate::ui::cui::main_cui().clone(),
            Vec::new(),
            CuiFile::default(),
        );
        let mut user = cui.user().clone();
        let old = [
            panel("Draw", &["LINE", " CIRCLE "]),
            panel("Empty", &[]),
            panel("", &["ZOOM E"]),
        ];
        assert_eq!(add_to_my_tools(&mut user, cui.resolved(), &old), 2);
        let mut cui = cui;
        cui.set_user(user);
        let tab = cui.resolved().ribbon_tab(MY_TOOLS).expect("tab").clone();
        assert_eq!(tab.panels.len(), 2);
        let first = cui.resolved().ribbon_panel(&tab.panels[0]).expect("panel");
        assert_eq!(first.title, "Draw");
        assert_eq!(first.rows.len(), 1);
        let commands: Vec<String> = first
            .tools()
            .iter()
            .filter_map(|t| crate::ui::cui::xml::macro_as_line(&t.command))
            .collect();
        assert_eq!(commands, ["LINE", "CIRCLE"]);
        assert!(first.rows[0].items.iter().all(|item| matches!(
            item,
            PanelItem::Button {
                style: ButtonStyle::LargeVertical,
                ..
            }
        )));
        let ids: Vec<&str> = first.tools().iter().map(|t| t.id.as_str()).collect();
        assert_ne!(ids[0], ids[1]);
        // Was `only_a_panels_file_is_read`.
        {
            let text = r#"{"format":"opencad-ribbon-panels","version":1,"panels":[{"title":"A","commands":["LINE"]}]}"#;
            let old = incoming_from_str(text).expect("version 1");
            assert_eq!(old.file.ribbon_panels.len(), 1);
            assert!(incoming_from_str(r#"{"format":"other","version":1,"panels":[]}"#).is_err());
            assert!(incoming_from_str("not json").is_err());
        }
    }

    /// A version 3 file brings its panel, the command on it, the key and the
    /// alias, beside the panels already on My Tools.
    #[test]
    fn a_version_3_file_brings_panels_commands_keys_and_aliases() {
        use crate::ui::cui::import::{Clash, Item, Mine};
        let text = r#"{"format":"opencad-ribbon-panels","version":3,
            "panels":[{"title":"Theirs","commands":["MYBOX"]}],
            "commands":[{"name":"MYBOX","label":"My box","tooltip":"","sequence":"RECTANG\n0,0"}],
            "shortcuts":{"ctrl+alt+b":"mybox"},"aliases":{"mb":"mybox"}}"#;
        let old = incoming_from_str(text).expect("version 3");
        assert_eq!(old.shared.keys["CTRL+ALT+B"], "MYBOX");
        assert_eq!(old.shared.aliases["MB"], "MYBOX");

        let mut cui = Cui::new(main_cui().clone(), Vec::new(), CuiFile::default());
        let mut user = CuiFile::default();
        add_to_my_tools(&mut user, cui.resolved(), &[panel("Mine", &["LINE"])]);
        cui.set_user(user);
        let ticked = old
            .entries(&Mine {
                user: cui.user(),
                resolved: cui.resolved(),
                aliases: &BTreeMap::new(),
                keys: &BTreeMap::new(),
            })
            .into_iter()
            .map(|e| e.item)
            .collect::<std::collections::BTreeSet<Item>>();
        assert!(ticked.contains(&Item::Shortcuts) && ticked.contains(&Item::Aliases));
        let mut user = cui.user().clone();
        old.apply(&mut user, cui.resolved(), &ticked, Clash::KeepBoth);
        cui.set_user(user);
        let now = cui.resolved();
        let tab = now.ribbon_tab(MY_TOOLS).expect("My Tools");
        let titles: Vec<&str> = tab
            .panels
            .iter()
            .filter_map(|p| now.ribbon_panel(p))
            .map(|p| p.title.as_str())
            .collect();
        assert_eq!(titles, ["Mine", "Theirs"]);
        assert!(now.commands.iter().any(|c| c.cli == "MYBOX"));
    }
}
