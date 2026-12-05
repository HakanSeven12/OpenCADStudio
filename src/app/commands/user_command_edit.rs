//! Editing the user's own commands in Customize User Interface
//! ([`crate::ui::window::user_command_editor`]).

use iced::Task;

use super::user_commands::NameOwner;
use crate::app::{Message, OpenCADStudio};
use crate::ui::user_commands::{find, valid_name, UserCommand};
use crate::ui::user_icons;
use crate::ui::window::user_command_editor::{Msg, State};
use crate::ui::window::user_command_import::Msg as ReviewMsg;

impl OpenCADStudio {
    /// What else answers to `name`, to tell the user; `None` when nothing
    /// does.
    pub(in crate::app) fn taken_name_note(&self, name: &str) -> Option<String> {
        let shown = name.trim().to_uppercase();
        Some(crate::i18n::plain(match self.command_name_owner(name)? {
            NameOwner::BuiltIn => crate::tr!("user-commands", "name-built-in", name = shown),
            NameOwner::Plugin(Some(plugin)) => {
                crate::tr!(
                    "user-commands",
                    "name-plugin",
                    name = shown,
                    plugin = plugin
                )
            }
            NameOwner::Plugin(None) => {
                crate::tr!("user-commands", "name-any-plugin", name = shown)
            }
            NameOwner::Alias(command) => {
                crate::tr!(
                    "user-commands",
                    "name-alias",
                    name = shown,
                    command = command
                )
            }
        }))
    }

    /// The command editor as it was left when the window closed, so a Test
    /// comes back to the command it tried.
    pub(in crate::app) fn reopened_command_editor(&self) -> State {
        let commands = self.ribbon.user_commands();
        let before = self.menus.ribbon_customize.as_ref().map(|state| &state.own);
        let mut state = State {
            shown: before.is_some_and(|own| own.shown),
            ..State::default()
        };
        let index = before.and_then(|own| own.selected).unwrap_or(0);
        if let Some(command) = commands.get(index) {
            state.pick(index, command);
        }
        state
    }

    /// An edit of the user's commands: what shows them follows at once.
    pub(in crate::app) fn on_user_command_edit(&mut self, msg: Msg) -> Task<Message> {
        let Some(mut state) = self
            .menus
            .ribbon_customize
            .as_mut()
            .map(|window| std::mem::take(&mut window.own))
        else {
            return Task::none();
        };
        let task = self.edit_user_command(&mut state, msg);
        if let Some(window) = self.menus.ribbon_customize.as_mut() {
            window.own = state;
        }
        task
    }

    /// An answer about the file being imported.
    pub(in crate::app) fn on_import_review(&mut self, msg: ReviewMsg) -> Task<Message> {
        let Some(window) = self.menus.ribbon_customize.as_mut() else {
            return Task::none();
        };
        match msg {
            ReviewMsg::Answer(index, answer) => {
                if let Some(review) = &mut window.review {
                    review.answer(index, answer);
                }
            }
            ReviewMsg::Cancel => window.review = None,
            ReviewMsg::Import => {
                let Some(review) = window.review.take() else {
                    return Task::none();
                };
                let before = self.ribbon.user_commands().to_vec();
                let (panels, commands) =
                    review.apply(&before, |name| self.command_name_owner(name).is_none());
                let count = panels.len();
                let selected = (!panels.is_empty()).then_some(0);
                self.ribbon.set_custom_panels(panels);
                self.ribbon.set_user_commands(commands);
                user_icons::drop_unused(&before, self.ribbon.user_commands());
                self.save_config();
                let own = self.reopened_command_editor();
                if let Some(window) = self.menus.ribbon_customize.as_mut() {
                    window.selected = selected;
                    window.command = None;
                    window.draft.clear();
                    window.own = own;
                }
                self.command_line.push_info(&crate::tr!(
                    "ribbon-customize",
                    "imported",
                    count = count
                ));
            }
        }
        Task::none()
    }

    fn edit_user_command(&mut self, state: &mut State, msg: Msg) -> Task<Message> {
        let before = self.ribbon.user_commands().to_vec();
        let mut commands = before.clone();
        let selected = state.selected.filter(|index| *index < commands.len());
        // What acts on a picked command does nothing without one.
        let picked = selected.and_then(|index| commands.get_mut(index));
        match (msg, picked) {
            (Msg::Show(shown), _) => state.shown = shown,
            (Msg::Select(index), _) => {
                if let Some(command) = commands.get(index) {
                    state.pick(index, command);
                }
            }
            (Msg::New, _) => {
                let name = (1..)
                    .map(|n| format!("MYCOMMAND{n}"))
                    .find(|name| {
                        find(&commands, name).is_none() && self.command_name_owner(name).is_none()
                    })
                    .unwrap_or_default();
                commands.push(UserCommand {
                    name,
                    ..UserCommand::default()
                });
                let last = commands.len() - 1;
                state.pick(last, &commands[last]);
            }
            (Msg::Filter(typed), _) => state.filter = typed,
            (Msg::Duplicate, Some(command)) => {
                let mut copy = command.clone();
                copy.name = (2..)
                    .map(|n| format!("{}{n}", command.name))
                    .find(|name| {
                        valid_name(name)
                            && find(&before, name).is_none()
                            && self.command_name_owner(name).is_none()
                    })
                    .unwrap_or_default();
                commands.push(copy);
                let last = commands.len() - 1;
                state.pick(last, &commands[last]);
            }
            (Msg::Delete, Some(command)) => {
                let gone = command.name.clone();
                // A plugin that has the name too keeps its buttons.
                if self.command_name_owner(&gone).is_none() {
                    self.follow_user_command(&gone, None);
                }
                let index = selected.unwrap_or_default();
                commands.remove(index);
                state.selected = None;
                let next = index.min(commands.len().saturating_sub(1));
                if let Some(command) = commands.get(next) {
                    state.pick(next, command);
                }
            }
            (Msg::Move(up), Some(_)) => {
                let index = selected.unwrap_or_default();
                let other = if up {
                    index.checked_sub(1)
                } else {
                    Some(index + 1)
                };
                if let Some(other) = other.filter(|other| *other < commands.len()) {
                    commands.swap(index, other);
                    state.selected = Some(other);
                }
            }
            (Msg::Name(typed), Some(command)) => {
                let name = typed.trim().to_uppercase();
                state.name = typed;
                state.name_error = None;
                if name == command.name {
                    return Task::none();
                }
                state.name_error = if !valid_name(&name) {
                    Some(crate::tr!("user-commands", "name-invalid"))
                } else if find(&before, &name).is_some() {
                    Some(crate::i18n::plain(crate::tr!(
                        "user-commands",
                        "name-own",
                        name = name.clone()
                    )))
                } else {
                    self.taken_name_note(&name)
                };
                if state.name_error.is_some() {
                    return Task::none();
                }
                let old = std::mem::replace(&mut command.name, name.clone());
                self.follow_user_command(&old, Some(&name));
            }
            (Msg::Label(label), Some(command)) => command.label = label,
            (Msg::Tooltip(tooltip), Some(command)) => command.tooltip = tooltip,
            (Msg::Sequence(action), Some(command)) => {
                let edits = action.is_edit();
                state.sequence.perform(action);
                if !edits {
                    return Task::none();
                }
                command.sequence = state.sequence.text();
            }
            (Msg::Browse, Some(_)) => return browse(),
            (Msg::Picked(Some(bytes)), Some(command)) => {
                let kept = bytes.and_then(|bytes| {
                    user_icons::store(&bytes).map_err(|refused| crate::i18n::plain(refused.text()))
                });
                match kept {
                    Ok(file) => {
                        state.picture_error = None;
                        command.icon = Some(file);
                    }
                    Err(error) => state.picture_error = Some(error),
                }
            }
            (Msg::Clear, Some(command)) => {
                state.picture_error = None;
                command.icon = None;
            }
            (Msg::Test, Some(command)) => {
                let name = command.name.clone();
                self.close_active_modal();
                return self.dispatch_ribbon_command(&name);
            }
            _ => return Task::none(),
        }
        if commands != before {
            self.ribbon.set_user_commands(commands);
            user_icons::drop_unused(&before, self.ribbon.user_commands());
            self.save_config();
        }
        Task::none()
    }

    /// The user's command `from` is now `to`, or gone: the panels, the Quick
    /// Access Toolbar and the keys that run it follow.
    fn follow_user_command(&mut self, from: &str, to: Option<&str>) {
        self.ribbon.follow_user_command(from, to);
        let keys = &mut self.shortcut_editor.shortcut_bindings;
        match to {
            Some(to) => keys
                .values_mut()
                .filter(|command| command.eq_ignore_ascii_case(from))
                .for_each(|command| *command = to.to_string()),
            None => keys.retain(|_, command| !command.eq_ignore_ascii_case(from)),
        }
    }
}

/// Pick a picture's file.
#[cfg(not(target_arch = "wasm32"))]
fn browse() -> Task<Message> {
    use crate::ui::window::ribbon_customize::Msg as WindowMsg;
    Task::perform(
        async {
            let handle = crate::sys::file_dialog()
                .add_filter(
                    crate::i18n::plain(crate::tr!("user-commands", "pictures")),
                    user_icons::TYPES,
                )
                .pick_file()
                .await?;
            let path = crate::sys::handle_path(&handle);
            // The size first: a file that is far too big is not read.
            let size = std::fs::metadata(&path).map_or(0, |data| data.len());
            if size > user_icons::MAX_BYTES as u64 {
                return Some(Err(crate::i18n::plain(user_icons::Refused::TooBig.text())));
            }
            Some(std::fs::read(path).map_err(|error| error.to_string()))
        },
        move |picked| Message::RibbonCustomize(WindowMsg::Own(Msg::Picked(picked))),
    )
}

#[cfg(target_arch = "wasm32")]
fn browse() -> Task<Message> {
    Task::none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::ribbon::{CustomPanel, QatItem, RibbonMsg};
    use crate::ui::window::ribbon_customize::Msg as WindowMsg;
    use iced::widget::text_editor::{Action, Edit};

    /// The window open on the user's commands, with a new one.
    fn editing() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.ribbon.set_user_commands(Vec::new());
        let _ = app.update(Message::Ribbon(RibbonMsg::CustomizeOpen));
        edit(&mut app, Msg::Show(true));
        edit(&mut app, Msg::New);
        app
    }

    fn edit(app: &mut OpenCADStudio, msg: Msg) {
        let _ = app.update(Message::RibbonCustomize(WindowMsg::Own(msg)));
    }

    fn state(app: &OpenCADStudio) -> &State {
        &app.menus.ribbon_customize.as_ref().unwrap().own
    }

    fn type_sequence(app: &mut OpenCADStudio, text: &str) {
        edit(
            app,
            Msg::Sequence(Action::Edit(Edit::Paste(std::sync::Arc::new(
                text.to_string(),
            )))),
        );
    }

    fn svg(side: u32) -> Vec<u8> {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}"><rect width="9" height="9"/></svg>"#
        )
        .into_bytes()
    }

    /// The fields make a command that Test runs, and the window comes back
    /// to it.
    #[test]
    fn a_command_is_made_and_tried() {
        let mut app = editing();
        edit(&mut app, Msg::Name("mark".into()));
        edit(&mut app, Msg::Label("Mark it".into()));
        type_sequence(&mut app, "CIRCLE\n5,5\n2");
        edit(&mut app, Msg::New);
        edit(&mut app, Msg::Select(0));
        let made = &app.ribbon.user_commands()[0];
        assert_eq!(
            (made.name.as_str(), made.label.as_str()),
            ("MARK", "Mark it")
        );
        assert_eq!(made.sequence.trim_end(), "CIRCLE\n5,5\n2");

        let task = app.update(Message::RibbonCustomize(WindowMsg::Own(Msg::Test)));
        assert!(app.active_modal.is_none());
        app.drive_headless_task(task).expect("the rows run");
        let document = &app.tabs[app.active_tab].scene.session.document;
        assert_eq!(
            document
                .entities()
                .filter(|e| matches!(e, document::EntityType::Circle(_)))
                .count(),
            1
        );

        let _ = app.update(Message::Ribbon(RibbonMsg::CustomizeOpen));
        assert!(state(&app).shown);
        assert_eq!(state(&app).selected, Some(0));
        assert_eq!(state(&app).sequence.text().trim_end(), "CIRCLE\n5,5\n2");
    }

    /// A name that cannot be used is said so and leaves the command its own;
    /// one that can is followed by everything that runs the command.
    #[test]
    fn a_rename_is_followed_and_a_taken_name_refused() {
        let mut app = editing();
        edit(&mut app, Msg::Name("MARK".into()));
        app.ribbon.set_custom_panels(vec![CustomPanel {
            title: "Mine".into(),
            commands: vec!["LINE".into(), "MARK".into()],
        }]);
        let mut layout = app.ribbon.layout().clone();
        layout.qat.push(QatItem::Command("MARK".into()));
        app.ribbon.set_layout(layout);
        app.shortcut_editor
            .shortcut_bindings
            .insert("CTRL+F9".into(), "MARK".into());
        app.command_aliases.insert("QQ".into(), "CIRCLE".into());
        app.command_line.dynamic_commands.push("ZZPLUG".into());

        for (typed, said) in [
            ("line", "LINE"),
            ("qq", "CIRCLE"),
            ("zzplug", "ZZPLUG"),
            ("my mark", "_"),
            ("", "_"),
        ] {
            edit(&mut app, Msg::Name(typed.into()));
            let error = state(&app).name_error.clone();
            assert!(
                error.as_ref().is_some_and(|e| e.contains(said)),
                "{typed}: {error:?}"
            );
            assert_eq!(app.ribbon.user_commands()[0].name, "MARK");
        }
        edit(&mut app, Msg::Name("spot".into()));
        assert_eq!(state(&app).name_error, None);
        assert_eq!(app.ribbon.user_commands()[0].name, "SPOT");
        assert_eq!(app.ribbon.custom_panels()[0].commands, ["LINE", "SPOT"]);
        let held = QatItem::Command("SPOT".into());
        assert!(app.ribbon.layout().qat.contains(&held));
        assert_eq!(app.shortcut_editor.shortcut_bindings["CTRL+F9"], "SPOT");

        edit(&mut app, Msg::New);
        edit(&mut app, Msg::Name("SPOT".into()));
        assert!(state(&app).name_error.is_some());

        edit(&mut app, Msg::Select(0));
        edit(&mut app, Msg::Delete);
        assert_eq!(app.ribbon.user_commands().len(), 1);
        assert_eq!(app.ribbon.custom_panels()[0].commands, ["LINE"]);
        assert!(!app.ribbon.layout().qat.contains(&held));
        assert!(!app
            .shortcut_editor
            .shortcut_bindings
            .contains_key("CTRL+F9"));
    }

    /// A picture is copied, a file that is none says why and keeps the old
    /// one, and the copy goes with the command.
    #[test]
    fn a_picture_is_taken_and_dropped() {
        let mut app = editing();
        let icon = |app: &OpenCADStudio| app.ribbon.user_commands()[0].icon.clone();
        edit(&mut app, Msg::Picked(Some(Ok(svg(16)))));
        let first = icon(&app).unwrap();
        assert_eq!(user_icons::bytes(&first), Some(svg(16)));

        edit(&mut app, Msg::Picked(Some(Ok(b"no picture".to_vec()))));
        assert!(state(&app).picture_error.is_some());
        edit(&mut app, Msg::Picked(None));
        assert_eq!(icon(&app), Some(first.clone()));

        // Another picture takes its place; the copy of the first one goes.
        edit(&mut app, Msg::Picked(Some(Ok(svg(32)))));
        let second = icon(&app).unwrap();
        assert_ne!(second, first);
        assert_eq!(user_icons::bytes(&first), None);

        edit(&mut app, Msg::Clear);
        assert!(icon(&app).is_none());
        assert_eq!(user_icons::bytes(&second), None);
        edit(&mut app, Msg::Picked(Some(Ok(svg(16)))));
        edit(&mut app, Msg::Delete);
        assert_eq!(user_icons::bytes(&first), None);
    }

    /// A file with commands shows what they type and changes nothing until
    /// the user takes it.
    #[test]
    fn an_import_is_looked_at_first() {
        use crate::ui::window::cui_transfer::Msg as TransferMsg;
        use crate::ui::window::ribbon_customize::panels_to_string;
        let mut app = editing();
        edit(&mut app, Msg::Name("MARK".into()));
        let panels = [CustomPanel {
            title: "Theirs".into(),
            commands: vec!["SPOT".into()],
        }];
        let theirs = ["MARK", "SPOT"].map(|name| UserCommand {
            name: name.into(),
            sequence: "ERASE;ALL;;".into(),
            ..UserCommand::default()
        });
        let text = panels_to_string(&panels, &theirs);
        let answer = |m| Message::RibbonCustomize(WindowMsg::Transfer(m));
        let picked = || {
            answer(TransferMsg::Picked(Some(Ok((
                "theirs.json".into(),
                text.clone(),
            )))))
        };
        let before = app.ribbon.layout().clone();
        let _ = app.update(picked());
        assert_eq!(app.ribbon.layout(), &before);
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(1280.0, 900.0),
            app.view_main(),
        );
        // A radio button's label is not found by its text.
        let asked = crate::tr!("cui-transfer", "conflict");
        for label in ["ERASE ALL ↵".to_string(), asked] {
            assert!(ui.find(label.clone()).is_ok(), "{label}");
        }
        drop(ui);
        let _ = app.update(answer(TransferMsg::Cancel));
        assert_eq!(app.ribbon.layout(), &before);

        let _ = app.update(picked());
        let _ = app.update(answer(TransferMsg::Done));
        assert_eq!(app.ribbon.custom_panels(), panels);
        assert_eq!(app.ribbon.user_commands(), theirs);
        assert_eq!(state(&app).sequence.text().trim_end(), "ERASE;ALL;;");
    }

    /// The fields are all there at the smallest window, the top line says
    /// what this page is, and the footer is where it was for the panels.
    #[test]
    fn the_window_keeps_its_shape() {
        let mut app = editing();
        let find = |app: &OpenCADStudio, size, label: &str| {
            iced_test::Simulator::with_size(iced::Settings::default(), size, app.view_main())
                .find(label.to_string())
                .unwrap_or_else(|_| panic!("{label} not found"))
                .visible_bounds()
                .unwrap_or_else(|| panic!("{label} not visible at {size:?}"))
        };
        let big = iced::Size::new(1280.0, 900.0);
        for size in [big, iced::Size::new(900.0, 600.0)] {
            for label in [
                "Name",
                "Label",
                "Tooltip",
                "Test in drawing",
                "Picture",
                "Browse…",
                "Commands",
                "Your own commands with a picture, for panels and shortcuts.",
            ] {
                find(&app, size, label);
            }
        }
        let bottom = |app: &OpenCADStudio, id: &'static str| {
            iced_test::Simulator::with_size(iced::Settings::default(), big, app.view_main())
                .find(iced::widget::Id::new(id))
                .unwrap_or_else(|_| panic!("{id} not found"))
                .visible_bounds()
                .map(|bounds| bounds.y + bounds.height)
                .unwrap_or_else(|| panic!("{id} not visible"))
        };
        let list = bottom(&app, crate::ui::window::ribbon_customize::LIST_ID);
        let sequence = bottom(&app, crate::ui::window::user_command_editor::SEQUENCE_ID);
        // The list scrolls inside a well 4 px in from its frame; the frames
        // of the two boxes end on the same line.
        assert!((list + 4.0 - sequence).abs() < 1.0, "{list} {sequence}");
        // The line for a name that cannot be used takes room only when it
        // says something.
        let y = |app: &OpenCADStudio, label| find(app, big, label).y;
        let name_gap = y(&app, "Tooltip") - y(&app, "Name");
        edit(&mut app, Msg::Name("LINE".into()));
        let error = state(&app).name_error.clone().expect("LINE is taken");
        let error = find(&app, big, &error);
        assert!(error.height > 8.0 && error.y + error.height <= y(&app, "Tooltip"));
        let error_gap = y(&app, "Tooltip") - y(&app, "Name");
        assert!(error_gap > name_gap + 8.0, "{name_gap} {error_gap}");
        let close = find(&app, big, "Close");
        edit(&mut app, Msg::Show(false));
        let before = find(&app, big, "Close");
        assert!((close.y - before.y).abs() < 60.0, "{close:?} {before:?}");
    }
}
