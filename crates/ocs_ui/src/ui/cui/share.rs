//! The file the user's own customizations are exported to: their
//! customization file as an ordinary `.cui`, with what OCS keeps outside it
//! in one element of its own (command aliases, the keyboard shortcuts of the
//! settings, the pictures, which partial files were loaded). Other programs,
//! and OCS loading it as a partial file, skip that element.
//!
//! ```xml
//! <OcsShared Version="1">
//!   <OcsPartial Name="ET"/>
//!   <OcsAlias Name="LL" Command="LINE"/>
//!   <OcsKey Key="F6" Command="DIST"/>
//!   <OcsPicture Name="….png">…base64…</OcsPicture>
//! </OcsShared>
//! ```
//!
//! Aliases and keys are the ones that differ from OCS's; one with an empty
//! command is one of OCS's the user took out.

use std::collections::BTreeMap;

use base64::Engine as _;

use super::ribbon::{PanelItem, PanelRow};
use super::{command, xml, CuiFile, Image, ToolbarItem};
use crate::ui::user_icons;

const TAG: &str = "OcsShared";
const VERSION: &str = "1";

/// What an exported file holds beside the customization.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shared {
    /// The groups of the partial files that were loaded.
    pub partials: Vec<String>,
    /// Command aliases that are not OCS's: alias and command.
    pub aliases: BTreeMap<String, String>,
    /// Keys of the settings that are not OCS's: key and command.
    pub keys: BTreeMap<String, String>,
    /// The user's pictures by file name.
    pub pictures: BTreeMap<String, Vec<u8>>,
}

/// The entries of `have` that differ from `shipped`, and those of `shipped`
/// it lacks, with an empty command.
pub fn own_entries<'a>(
    have: impl IntoIterator<Item = (&'a String, &'a String)>,
    shipped: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let have: BTreeMap<&String, &String> = have.into_iter().collect();
    let gone = shipped
        .keys()
        .filter(|name| !have.contains_key(name))
        .map(|name| (name.clone(), String::new()));
    let own = have
        .iter()
        .filter(|(name, command)| {
            shipped
                .get(**name)
                .is_none_or(|c| !c.eq_ignore_ascii_case(command))
        })
        .map(|(name, command)| ((*name).clone(), (*command).clone()));
    gone.chain(own).collect()
}

/// Every picture `file` names, to look at or change.
pub fn for_each_image(file: &mut CuiFile, f: &mut dyn FnMut(&mut Image)) {
    fn rows(list: &mut [PanelRow], f: &mut dyn FnMut(&mut Image)) {
        for item in list.iter_mut().flat_map(|row| &mut row.items) {
            match item {
                PanelItem::Split(split) => split.image.iter_mut().for_each(&mut *f),
                PanelItem::SubPanel(sub) => rows(sub, f),
                _ => {}
            }
        }
    }
    for def in &mut file.commands {
        def.small.iter_mut().chain(&mut def.large).for_each(&mut *f);
    }
    command::for_each_tool(file, &mut |tool| {
        tool.small
            .iter_mut()
            .chain(&mut tool.large)
            .for_each(&mut *f);
    });
    let qat = file.qat.iter_mut().flat_map(|qat| &mut qat.items);
    for item in file
        .toolbars
        .iter_mut()
        .flat_map(|t| &mut t.items)
        .chain(qat)
    {
        if let ToolbarItem::Flyout(flyout) = item {
            flyout.own_icon.iter_mut().for_each(&mut *f);
        }
    }
    for panel in &mut file.ribbon_panels {
        rows(&mut panel.rows, f);
    }
}

/// The names of the user's own pictures `file` uses, each once.
pub fn picture_names(file: &CuiFile) -> Vec<String> {
    let mut names = std::collections::BTreeSet::new();
    for_each_image(&mut file.clone(), &mut |image| {
        if let Image::File(name) = image {
            names.insert(name.clone());
        }
    });
    names.into_iter().collect()
}

/// The pictures `file` uses from the settings folder, and the names of
/// those that are gone.
pub fn read_pictures(file: &CuiFile) -> (BTreeMap<String, Vec<u8>>, Vec<String>) {
    let mut found = BTreeMap::new();
    let mut gone = Vec::new();
    for name in picture_names(file) {
        match user_icons::bytes(&name) {
            Some(bytes) => {
                found.insert(name, bytes);
            }
            None => gone.push(name),
        }
    }
    (found, gone)
}

/// The text of an exported file: `user` with `shared`, its group `group`
/// (so it can be loaded as a partial file too).
pub fn pack(user: &CuiFile, shared: &Shared, group: &str) -> String {
    let mut out = String::new();
    xml::open(&mut out, 0, TAG, &[("Version", VERSION.into())], false);
    for name in &shared.partials {
        xml::open(&mut out, 4, "OcsPartial", &[("Name", name.clone())], true);
    }
    for (name, command) in &shared.aliases {
        let attrs = [("Name", name.clone()), ("Command", command.clone())];
        xml::open(&mut out, 4, "OcsAlias", &attrs, true);
    }
    for (key, command) in &shared.keys {
        let attrs = [("Key", key.clone()), ("Command", command.clone())];
        xml::open(&mut out, 4, "OcsKey", &attrs, true);
    }
    for (name, bytes) in &shared.pictures {
        let text = base64::engine::general_purpose::STANDARD.encode(bytes);
        out.push_str(&format!(
            "        <OcsPicture Name=\"{}\">{text}</OcsPicture>\n",
            xml::escape(name)
        ));
    }
    xml::close(&mut out, 3, TAG);
    let mut file = user.clone();
    file.group = group.to_string();
    file.extra.push(out.trim_end().to_string());
    xml::write(&file)
}

/// Take what [`pack`] added out of `file`; `None` for a file that is not an
/// exported one. A picture that cannot be read is left out.
pub fn unpack(file: &mut CuiFile) -> Option<Shared> {
    let at = file.extra.iter().position(|raw| xml::tag_of(raw) == TAG)?;
    let raw = file.extra.remove(at);
    let doc = xml::parse(&raw).ok()?;
    let mut shared = Shared::default();
    for node in doc.root_element().children().filter(|n| n.is_element()) {
        let attr = |name: &str| node.attribute(name).unwrap_or_default().trim().to_string();
        match node.tag_name().name() {
            "OcsPartial" => shared.partials.push(attr("Name")),
            "OcsAlias" if !attr("Name").is_empty() => {
                shared.aliases.insert(attr("Name"), attr("Command"));
            }
            "OcsKey" if !attr("Key").is_empty() => {
                shared.keys.insert(attr("Key"), attr("Command"));
            }
            "OcsPicture" => {
                let text = node.text().unwrap_or_default();
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(text.trim()) {
                    shared.pictures.insert(attr("Name"), bytes);
                }
            }
            _ => {}
        }
    }
    Some(shared)
}

/// Take everything [`pack`] added out of `file`, also where it was added more
/// than once, and keep only the pictures. How many could not be kept.
pub fn strip(file: &mut CuiFile) -> usize {
    let mut failed = 0;
    while file.extra.iter().any(|raw| xml::tag_of(raw) == TAG) {
        // One that cannot be read is out of the file too.
        if let Some(shared) = unpack(file) {
            failed += store_pictures(file, &shared.pictures);
        }
    }
    failed
}

/// Keep `pictures` in the settings folder and let `file` use the copies: a
/// copy is named by what it holds, not by the name the file gives. How many
/// could not be kept.
pub fn store_pictures(file: &mut CuiFile, pictures: &BTreeMap<String, Vec<u8>>) -> usize {
    let used = picture_names(file);
    let mut kept: BTreeMap<&String, String> = BTreeMap::new();
    let mut failed = 0;
    for (name, bytes) in pictures.iter().filter(|(name, _)| used.contains(name)) {
        match user_icons::store(bytes) {
            Ok(copy) => {
                kept.insert(name, copy);
            }
            Err(_) => failed += 1,
        }
    }
    for_each_image(file, &mut |image| {
        if let Image::File(name) = image {
            if let Some(copy) = kept.get(name) {
                *name = copy.clone();
            }
        }
    });
    failed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::cui::command::CommandDef;
    use crate::ui::cui::{Accelerator, Flyout, Toolbar};

    /// An exported file reads back as it was: the customization, aliases,
    /// keys (one taken out too), pictures and the partial files' names.
    #[test]
    fn an_exported_file_reads_back_whole() {
        let map = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect()
        };
        let user = CuiFile {
            commands: vec![CommandDef {
                id: "mine".into(),
                name: "Mine & yours".into(),
                macro_: "^C^C_LINE".into(),
                small: Some(Image::File("a.png".into())),
                ..Default::default()
            }],
            toolbars: vec![Toolbar {
                alias: "TB_Mine".into(),
                title: "Mine".into(),
                items: vec![ToolbarItem::Flyout(Flyout {
                    target: "TB_Draw".into(),
                    own_icon: Some(Image::File("b.svg".into())),
                    ..Default::default()
                })],
                ..Default::default()
            }],
            accelerators: vec![Accelerator {
                key: "Ctrl+9".into(),
                command: "mine".into(),
            }],
            ..Default::default()
        };
        assert_eq!(picture_names(&user), ["a.png", "b.svg"]);
        let shared = Shared {
            partials: vec!["ET".into()],
            aliases: own_entries(
                &map(&[("LL", "LINE"), ("C", "circle")]),
                &map(&[("C", "CIRCLE"), ("L", "LINE")]),
            ),
            keys: map(&[("CTRL+,", "MY\"PLUGIN"), ("F9", "")]),
            pictures: [("a.png".to_string(), vec![0, 255, 7])].into(),
        };
        assert_eq!(shared.aliases, map(&[("L", ""), ("LL", "LINE")]));

        let mut back = xml::read(&pack(&user, &shared, "Backup")).expect("it reads");
        assert_eq!(unpack(&mut back), Some(shared));
        assert_eq!(back.group, "Backup");
        assert_eq!(back.commands[0].small, user.commands[0].small);
        assert_eq!(back.commands[0].name, user.commands[0].name);
        assert_eq!(back.accelerators, user.accelerators);
        assert_eq!(picture_names(&back), ["a.png", "b.svg"]);
        assert!(back.extra.is_empty());
        assert_eq!(unpack(&mut back), None);
    }
}
