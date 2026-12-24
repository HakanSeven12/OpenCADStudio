//! Importing a panels file that has commands: what each one types is shown
//! first, since it can run any command, and one whose name the user has
//! already is replaced, left out or kept under another name.

use std::collections::BTreeMap;

use base64::Engine as _;
use iced::widget::{column, container, row, scrollable, text, Space};
use iced::{Alignment, Element, Length};

use super::cui_look as t;
use crate::ui::message::Message;
use crate::ui::ribbon::CustomPanel;
use crate::ui::user_commands::{find, sequence_rows, UserCommand};
use crate::ui::user_icons;

use super::ribbon_customize::{Msg as WindowMsg, PanelsFile};

/// What to do with an imported command whose name the user has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Clash {
    Replace,
    Skip,
    KeepBoth,
}

/// A read file that waits for the user's answers.
#[derive(Clone, Debug)]
pub struct Review {
    file: PanelsFile,
    /// Per command of the file; `None` for a name the user does not have.
    answers: Vec<Option<Clash>>,
}

#[derive(Clone, Copy, Debug)]
pub enum Msg {
    Answer(usize, Clash),
    Import,
    Cancel,
}

impl Review {
    /// `own`: the commands the user has.
    pub fn new(file: PanelsFile, own: &[UserCommand]) -> Self {
        let answers = file
            .commands
            .iter()
            .map(|command| find(own, &command.name).map(|_| Clash::Replace))
            .collect();
        Review { file, answers }
    }

    pub fn answer(&mut self, index: usize, answer: Clash) {
        if let Some(given) = self.answers.get_mut(index).filter(|given| given.is_some()) {
            *given = Some(answer);
        }
    }

    /// The file's panels, and the user's commands with the file's. The
    /// pictures are copied; `free` says whether nothing else answers to a
    /// name.
    pub fn apply(
        self,
        own: &[UserCommand],
        free: impl Fn(&str) -> bool,
    ) -> (Vec<CustomPanel>, Vec<UserCommand>) {
        let PanelsFile {
            mut panels,
            commands: imported,
            icons,
            ..
        } = self.file;
        let mut commands = own.to_vec();
        for (mut command, answer) in imported.into_iter().zip(self.answers) {
            if answer == Some(Clash::Skip) {
                continue;
            }
            command.icon = command.icon.take().and_then(|file| copied(&icons, &file));
            let at = commands
                .iter()
                .position(|c| c.name.eq_ignore_ascii_case(&command.name));
            match (at, answer) {
                (Some(_), Some(Clash::KeepBoth)) => {
                    let name = (2..)
                        .map(|n| format!("{}_{n}", command.name))
                        .find(|name| find(&commands, name).is_none() && free(name))
                        .unwrap_or_default();
                    // The file's panels meant the file's command.
                    for held in panels.iter_mut().flat_map(|panel| &mut panel.commands) {
                        if held.eq_ignore_ascii_case(&command.name) {
                            *held = name.clone();
                        }
                    }
                    command.name = name;
                    commands.push(command);
                }
                (Some(at), _) => commands[at] = command,
                (None, _) => commands.push(command),
            }
        }
        (panels, commands)
    }
}

/// The pictures of `commands`, as a panels file has them.
pub(super) fn pictures(commands: &[UserCommand]) -> BTreeMap<String, String> {
    commands
        .iter()
        .filter_map(|command| command.icon.as_ref())
        .filter_map(|file| {
            let bytes = user_icons::bytes(file)?;
            let coded = base64::engine::general_purpose::STANDARD.encode(bytes);
            Some((file.clone(), coded))
        })
        .collect()
}

/// The copy made of a file's picture, under the name its content gives it;
/// `None` for a picture that is missing or is none.
pub(super) fn copied(icons: &BTreeMap<String, String>, file: &str) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(icons.get(file)?)
        .ok()?;
    user_icons::store(&bytes).ok()
}

fn msg(m: Msg) -> Message {
    Message::RibbonCustomize(WindowMsg::Review(m))
}

pub(super) fn view<'a>(review: &Review, _height: Length) -> Element<'a, Message> {
    let mut list = column![].spacing(12);
    for (index, command) in review.file.commands.iter().enumerate() {
        let heading = if command.title() == command.name {
            command.name.clone()
        } else {
            format!("{}  ({})", command.name, command.title())
        };
        let typed = sequence_rows(&command.sequence)
            .into_iter()
            .map(|entry| {
                if entry.is_empty() {
                    "↵".to_string()
                } else {
                    entry
                }
            })
            .collect::<Vec<_>>()
            .join(
                "
",
            );
        let mut entry = column![
            text(heading).size(13),
            text(typed)
                .size(12)
                .font(iced::Font::MONOSPACE)
                .color(t::MUTED()),
        ]
        .spacing(4);
        if let Some(Some(answer)) = review.answers.get(index) {
            const CHOICES: [Clash; 3] = [Clash::Replace, Clash::Skip, Clash::KeepBoth];
            let picked = CHOICES.iter().position(|c| c == answer).unwrap_or(0);
            entry = entry.push(
                row![
                    text(crate::tr!("user-commands", "have-already"))
                        .size(12)
                        .color(t::MUTED())
                        .width(Length::Fill),
                    t::choice(
                        vec![
                            crate::tr!("user-commands", "replace"),
                            crate::tr!("user-commands", "skip"),
                            crate::tr!("user-commands", "keep-both"),
                        ],
                        picked,
                        move |i| msg(Msg::Answer(index, CHOICES[i])),
                    ),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        list = list.push(entry);
    }
    column![
        t::popup_title(
            t::art::DOWNLOAD,
            crate::tr!("cui-transfer", "import-title"),
            crate::tr!("user-commands", "cancel"),
            msg(Msg::Cancel),
        ),
        text(crate::tr!("user-commands", "review"))
            .size(13)
            .color(t::MUTED()),
        container(
            scrollable(container(list).padding(iced::Padding {
                right: 12.0,
                ..Default::default()
            }))
            .direction(iced::widget::scrollable::Direction::Vertical(t::thin_bar()))
            .style(t::scroll_style)
        )
        .padding(8)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(t::well_style),
        row![
            Space::new().width(Length::Fill),
            t::secondary_button(
                crate::tr!("user-commands", "cancel"),
                Some(msg(Msg::Cancel))
            ),
            t::primary_button(
                crate::tr!("user-commands", "import"),
                Some(crate::ui::style::form::on_enter(msg(Msg::Import)))
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ]
    .spacing(14)
    .into()
}

#[cfg(test)]
mod tests {
    use super::super::ribbon_customize::{panels_from_str, panels_to_string};
    use super::*;

    fn command(name: &str, sequence: &str) -> UserCommand {
        UserCommand {
            name: name.into(),
            sequence: sequence.into(),
            ..Default::default()
        }
    }

    fn panel(commands: &[&str]) -> CustomPanel {
        CustomPanel {
            title: "Mine".into(),
            commands: commands.iter().map(|c| c.to_string()).collect(),
        }
    }

    /// A file brings the commands and the pictures' bytes to a computer that
    /// has neither. A file from when a command had two pictures brings the
    /// large one.
    #[test]
    fn commands_and_pictures_round_trip() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="21" height="21"><rect width="9" height="9"/></svg>"#;
        let png = user_icons::tests::pixels(21, [5, 6, 7, 255], ::image::ImageFormat::Png);
        let mut mark = command("MARK", "CIRCLE\n5,5\n2");
        mark.label = "Mark".into();
        mark.tooltip = "Marks it".into();
        mark.icon = Some(user_icons::store(&png).unwrap());
        let mut note = command("NOTE", "TEXT");
        note.icon = Some(user_icons::store(svg).unwrap());
        let own = [mark, note];
        let panels = [panel(&["LINE", "MARK"])];
        let text = panels_to_string(&panels, &own);
        user_icons::drop_unused(&own, &[]);
        assert!(user_icons::bytes(own[1].icon.as_ref().unwrap()).is_none());

        let review = Review::new(panels_from_str(&text).unwrap(), &[]);
        let (came_panels, came) = review.apply(&[], |_| true);
        assert_eq!(came_panels, panels);
        assert_eq!(came, own);
        assert_eq!(
            user_icons::bytes(came[1].icon.as_ref().unwrap()).as_deref(),
            Some(&svg[..])
        );
        assert_eq!(user_icons::bytes(came[0].icon.as_ref().unwrap()), Some(png.clone()));

        let mut old: serde_json::Value = serde_json::from_str(&text).unwrap();
        let mark = old["commands"][0].as_object_mut().unwrap();
        let large = mark.remove("icon").unwrap();
        mark.insert("icon_large".into(), large);
        mark.insert("icon_small".into(), own[1].icon.clone().unwrap().into());
        let old = old.to_string();
        let (_, came) = Review::new(panels_from_str(&old).unwrap(), &[]).apply(&[], |_| true);
        assert_eq!(user_icons::bytes(came[0].icon.as_ref().unwrap()), Some(png));
    }

    #[test]
    fn a_name_the_user_has_is_replaced_skipped_or_kept_twice() {
        let own = [command("MARK", "LINE"), command("MARK_2", "ARC")];
        let text = panels_to_string(
            &[panel(&["MARK", "NEXT"])],
            &[command("MARK", "CIRCLE"), command("NEXT", "PLINE")],
        );
        let imported = |answer| {
            let mut review = Review::new(panels_from_str(&text).unwrap(), &own);
            review.answer(0, answer);
            // NEXT is not the user's, so there is nothing to answer.
            review.answer(1, Clash::Skip);
            let (panels, commands) = review.apply(&own, |name| name != "MARK_3");
            let commands: Vec<String> = commands
                .iter()
                .map(|c| format!("{}={}", c.name, c.sequence))
                .collect();
            (panels[0].commands.join(" "), commands.join(" "))
        };
        let is = |panel: &str, commands: &str| (panel.to_string(), commands.to_string());
        assert_eq!(
            imported(Clash::Replace),
            is("MARK NEXT", "MARK=CIRCLE MARK_2=ARC NEXT=PLINE")
        );
        assert_eq!(
            imported(Clash::Skip),
            is("MARK NEXT", "MARK=LINE MARK_2=ARC NEXT=PLINE")
        );
        assert_eq!(
            imported(Clash::KeepBoth),
            is(
                "MARK_4 NEXT",
                "MARK=LINE MARK_2=ARC MARK_4=CIRCLE NEXT=PLINE"
            )
        );
    }

    /// A picture's name in a file reaches nothing on the disk, and one that
    /// is no picture is left out.
    #[test]
    fn a_files_pictures_are_not_trusted() {
        let text = r#"{"format":"opencad-ribbon-panels","version":2,"panels":[],
            "commands":[{"name":"MARK","sequence":"LINE","icon_small":"../x.svg","icon_large":"y.png"}],
            "icons":{"../x.svg":"bm90IGEgcGljdHVyZQ==","y.png":"not base64!"}}"#;
        let (_, commands) = Review::new(panels_from_str(text).unwrap(), &[]).apply(&[], |_| true);
        assert_eq!(commands, [command("MARK", "LINE")]);
    }
}
