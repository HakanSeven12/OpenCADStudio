//! The Customize window's command list: picking a command, changing it
//! for every place that uses it, a place's own label, a new command, and
//! reverting or deleting one.

use iced::Task;

use crate::app::OpenCADStudio;
use crate::ui::cui::command::CommandDef;
use crate::ui::cui::edit::{self, EditError};
use crate::ui::cui::edit_command;
use crate::ui::cui::ribbon::{PanelItem, Part, SplitEntry};
use crate::ui::cui::{Image, Tool, ToolbarItem};
use crate::ui::message::Message;
use crate::ui::window::cui_editor::{Dialog, Msg, Node, TreeTarget};

impl OpenCADStudio {
    /// The command list's messages, on the working copy. `Err` gives back
    /// a message they do not handle.
    pub(super) fn update_cui_commands(&mut self, msg: Msg) -> Result<Task<Message>, Box<Msg>> {
        match msg {
            Msg::PickCommand(id) => {
                // Picked, and held: it may be dragged into the tree.
                let draft = id
                    .as_deref()
                    .and_then(|id| self.cui.resolved().command(id))
                    .map(crate::ui::window::cui_editor::tools::command_draft);
                if let Some(state) = self.cui_editor.as_mut() {
                    state.command_pick = id;
                    state.tools_pick = None;
                    if let Some(draft) = draft {
                        state.drag = Some(crate::ui::window::cui_editor::Drag::Tool(draft));
                        state.drag_at = None;
                    }
                }
            }
            Msg::ListScroll(offset, height) => {
                if let Some(state) = self.cui_editor.as_mut() {
                    state.list_view = (offset, height);
                }
            }
            Msg::TreeScroll(offset) => {
                if let Some(state) = self.cui_editor.as_mut() {
                    state.tree_view.0 = offset;
                }
            }
            Msg::TreeHeight(height) => {
                if let Some(state) = self.cui_editor.as_mut() {
                    state.tree_view.1 = height;
                }
            }
            Msg::RevertCommand(id) => {
                let base = self.cui.base_commands().to_vec();
                let keys = self.key_rows_of(&id);
                self.edit_cui(|user, _| {
                    edit_command::revert_command(user, &base, &id)
                        .then_some(())
                        .ok_or(EditError::Missing)
                });
                self.refresh_key_rows(&keys, &id);
            }
            Msg::Label(text) => self.edit_picked_place(|tool| tool.label = text),
            Msg::Ctx(change) => self.context_menu_edit(change),
            // A command's name, macro, help and pictures: changed for every
            // place that uses it. Off the right-click menu, whose added
            // rows are no commands of the list.
            Msg::ToolTitle(_)
            | Msg::Command(_)
            | Msg::Help(_)
            | Msg::Image(_)
            | Msg::SmallImage(_)
            | Msg::LargeImage(_)
                if self.picked_command_id().is_some() =>
            {
                self.edit_picked_command(move |command| match msg {
                    Msg::ToolTitle(text) => command.name = text,
                    Msg::Command(text) => command.macro_ = text,
                    Msg::Help(text) => command.help = text,
                    Msg::Image(text) => {
                        command.small = Image::from_attr(&text);
                        command.large = command.small.clone();
                    }
                    Msg::SmallImage(text) => command.small = Image::from_attr(&text),
                    Msg::LargeImage(text) => command.large = Image::from_attr(&text),
                    _ => {}
                });
            }
            Msg::Pic(change) => return Ok(self.picture_edit(change)),
            Msg::PicturePicked(id, large, picked) => self.take_picture(&id, large, picked),
            // A row of the tree picked: its properties show, not the
            // command list's pick.
            Msg::SelectItem(..)
            | Msg::SelectToolbar(_)
            | Msg::SelectMenu(_)
            | Msg::SelectQat(_)
            | Msg::SelectKey(_)
            | Msg::SelectPluginKey(..)
            | Msg::Node(_)
            | Msg::Tab(_)
            | Msg::Mouse(crate::ui::window::cui_editor::mouse::MouseEdit::Select(_))
            | Msg::Ribbon(crate::ui::window::cui_editor::ribbon::RibbonEdit::Select(_)) => {
                if let Some(state) = self.cui_editor.as_mut() {
                    state.command_pick = None;
                    state.tools_pick = None;
                }
                return Err(Box::new(msg));
            }
            msg => return Err(Box::new(msg)),
        }
        Ok(Task::none())
    }

    /// The Command List back at its top (a new filter or search lists other
    /// rows).
    pub(super) fn command_list_to_top(&mut self) -> Task<Message> {
        if let Some(state) = self.cui_editor.as_mut() {
            state.list_view.0 = 0.0;
        }
        iced::widget::operation::snap_to(
            iced::widget::Id::new(crate::ui::window::cui_editor::tools::LIST_ID),
            iced::widget::scrollable::RelativeOffset::START,
        )
    }

    /// A picture file picked for command `id`: a copy is kept in the
    /// user's icon folder and the command shows it. One that cannot be
    /// read says why in the window.
    fn take_picture(&mut self, id: &str, large: bool, picked: Option<Result<Vec<u8>, String>>) {
        let stored = match picked {
            None => return,
            Some(Ok(bytes)) => crate::ui::user_icons::store(&bytes)
                .map_err(|refused| crate::i18n::plain(refused.text())),
            Some(Err(error)) => Err(error),
        };
        // Picked in Tool Image: it shows there, until OK; a refused file
        // says why on the picture page.
        if let Some(Dialog::Picture(draft)) =
            self.cui_editor.as_mut().and_then(|s| s.dialog.as_mut())
        {
            match &stored {
                Ok(file) => draft.take_file(large, file.clone()),
                Err(error) => draft.refused = Some(error.clone()),
            }
            return;
        }
        match stored {
            Ok(file) => {
                let image = Some(Image::File(file));
                self.edit_cui(|user, resolved| {
                    edit_command::set_command(user, resolved, id, |command| {
                        if large {
                            command.large = image;
                        } else {
                            command.small = image;
                        }
                    })
                });
            }
            Err(error) => {
                if let Some(state) = self.cui_editor.as_mut() {
                    state.error = Some(error);
                }
            }
        }
    }

    /// The command the properties show: the Command List's pick, else the
    /// one the picked button or menu item refers to.
    pub(super) fn picked_command_id(&self) -> Option<String> {
        let state = self.cui_editor.as_ref()?;
        if let Some(id) = &state.command_pick {
            return Some(id.clone());
        }
        self.picked_place_tool()
            .map(|tool| tool.cmd)
            .filter(|cmd| !cmd.is_empty())
    }

    /// Change the command the properties show, for every place.
    pub(super) fn edit_picked_command(&mut self, change: impl FnOnce(&mut CommandDef)) {
        let Some(id) = self.picked_command_id() else {
            return;
        };
        let keys = self.key_rows_of(&id);
        self.edit_cui(|user, resolved| edit_command::set_command(user, resolved, &id, change));
        self.refresh_key_rows(&keys, &id);
    }

    /// The picked button or menu item of the node on show.
    fn picked_place_tool(&self) -> Option<Tool> {
        let state = self.cui_editor.as_ref()?;
        let resolved = self.cui.resolved();
        let tool = |item: &ToolbarItem| match item {
            ToolbarItem::Tool(tool) => Some(tool.clone()),
            _ => None,
        };
        match state.node {
            Node::Toolbars => {
                let toolbar = resolved.toolbar(state.toolbar.as_deref()?)?;
                tool(toolbar.items.get(state.item?)?)
            }
            Node::Qat => tool(resolved.qat.as_ref()?.items.get(state.qat_item?)?),
            Node::RibbonTabs | Node::RibbonPanels => match self.ribbon_pick()? {
                TreeTarget::PanelPart(alias, Part::Item(path, index)) => {
                    match resolved.ribbon_panel(&alias)?.item_at(&path, index)? {
                        PanelItem::Button { tool, .. } => Some(tool.clone()),
                        _ => None,
                    }
                }
                TreeTarget::PanelPart(alias, Part::Entry(path, index, entry)) => {
                    match resolved.ribbon_panel(&alias)?.item_at(&path, index)? {
                        PanelItem::Split(split) => match split.entries().get(entry)? {
                            SplitEntry::Tool(tool) => Some(tool.as_ref().clone()),
                            SplitEntry::Separator => None,
                        },
                        _ => None,
                    }
                }
                _ => None,
            },
            Node::Menus | Node::ShortcutMenus => {
                match edit::menu_entry(resolved, state.menu.as_ref()?)? {
                    crate::ui::cui::MenuItem::Item(tool) => Some(tool.clone()),
                    _ => None,
                }
            }
            // An On Switch tool: its command.
            Node::Workspaces => match self.ws_pick()? {
                TreeTarget::WsItem(name, crate::ui::cui::edit_workspace::WsList::OnSwitch, i) => {
                    let id = resolved.workspace(&name)?.on_switch.get(i)?.clone();
                    Some(Tool {
                        cmd: id,
                        ..Tool::default()
                    })
                }
                _ => None,
            },
            // The command a double-click or button of the Mouse page runs.
            Node::MouseButtons | Node::DoubleClick => {
                let target = state.mouse_pick.as_ref()?;
                let id = crate::ui::window::cui_editor::mouse::command_of(&self.cui, target)?;
                Some(Tool {
                    cmd: id,
                    ..Tool::default()
                })
            }
            // The command the picked key runs.
            Node::Keyboard => {
                let id = self.key_row_command(self.shortcut_editor.shortcut_selected?)?;
                Some(Tool {
                    cmd: id,
                    ..Tool::default()
                })
            }
            Node::ObjectProps | Node::Aliases | Node::Lisp => None,
        }
    }

    /// Change the picked button or menu item itself (its label, or the
    /// whole tool a new one is written out as).
    pub(super) fn edit_picked_place(&mut self, change: impl FnOnce(&mut Tool)) {
        let Some(state) = self.cui_editor.as_ref() else {
            return;
        };
        match state.node {
            Node::Toolbars => self.edit_picked_item(|item| {
                if let ToolbarItem::Tool(tool) = item {
                    change(tool);
                }
            }),
            Node::Menus | Node::ShortcutMenus => {
                let picked = state.menu.clone();
                self.edit_menu_tool(picked, change);
            }
            Node::Qat => {
                let Some(index) = state.qat_item else {
                    return;
                };
                let Some(mut item) = self
                    .cui
                    .resolved()
                    .qat
                    .as_ref()
                    .and_then(|qat| qat.items.get(index).cloned())
                else {
                    return;
                };
                if let ToolbarItem::Tool(tool) = &mut item {
                    change(tool);
                }
                self.edit_cui(|user, resolved| edit::replace_qat(user, resolved, index, item));
            }
            Node::RibbonTabs | Node::RibbonPanels => self.edit_picked_tool(change, None),
            Node::Workspaces
            | Node::MouseButtons
            | Node::DoubleClick
            | Node::ObjectProps
            | Node::Keyboard
            | Node::Aliases
            | Node::Lisp => {}
        }
    }
}

impl OpenCADStudio {
    /// An edit of "New shortcut menu…" / "Edit menu aliases"; its OK
    /// makes the menu (in the user's or the partial file) or sets the
    /// menu's aliases.
    fn context_menu_edit(&mut self, change: crate::ui::window::cui_editor::context_menu::CtxEdit) {
        use crate::ui::window::cui_editor::context_menu::CtxEdit;
        let Some(Dialog::ContextMenu(draft)) =
            self.cui_editor.as_mut().and_then(|s| s.dialog.as_mut())
        else {
            return;
        };
        if change != CtxEdit::Ok {
            draft.apply(change);
            return;
        }
        if !draft.ready() {
            return;
        }
        let draft = (**draft).clone();
        let key = match &draft.editing {
            Some(key) => self
                .edit_cui(|user, resolved| {
                    edit::set_menu_aliases(user, resolved, key, draft.shown())
                })
                .map(|()| key.clone()),
            None => self
                .edit_toolboxes(|files, resolved| {
                    let file = match &draft.file {
                        Some(group) => files.partial(group)?,
                        None => files.user,
                    };
                    edit::append_context_menu(file, resolved, &draft.title, draft.shown())
                })
                .map(|id| match &draft.file {
                    Some(group) => crate::ui::cui::merge::group_alias(group, &id),
                    None => id,
                }),
        };
        if let Some(key) = key {
            if let Some(state) = self.cui_editor.as_mut() {
                state.dialog = None;
                state.menu = Some((key, Vec::new()));
            }
        }
    }
}

impl OpenCADStudio {
    /// An edit of "Tool Image": "…" by a file picks one, OK gives the
    /// command its pictures.
    fn picture_edit(
        &mut self,
        change: crate::ui::window::cui_editor::picture::PicEdit,
    ) -> Task<Message> {
        use crate::ui::window::cui_editor::picture::{PicEdit, PicKind};
        let Some(Dialog::Picture(draft)) = self.cui_editor.as_mut().and_then(|s| s.dialog.as_mut())
        else {
            return Task::none();
        };
        match change {
            PicEdit::Browse(large) => browse_picture(draft.id.clone(), large),
            PicEdit::Kind(PicKind::Builtin) => {
                draft.apply(change);
                super::cui_editor::reveal_picked_icon()
            }
            PicEdit::Cancel => {
                let back = draft.back.take().map(|back| *back);
                if let Some(state) = self.cui_editor.as_mut() {
                    state.dialog = back;
                }
                Task::none()
            }
            PicEdit::Ok if draft.back.is_some() => {
                let Some((small, large)) = draft.images() else {
                    return Task::none();
                };
                let mut back = draft.back.take().map(|back| *back);
                if let Some(
                    Dialog::Tool { draft: tool, .. }
                    | Dialog::NewTool { draft: tool, .. }
                    | Dialog::Mouse { draft: tool, .. },
                ) = back.as_mut()
                {
                    let attr =
                        |image: Option<Image>| image.map(|i| i.to_attr()).unwrap_or_default();
                    tool.small = attr(small);
                    tool.large = attr(large);
                    if tool.large == tool.small {
                        tool.large.clear();
                    }
                }
                if let Some(state) = self.cui_editor.as_mut() {
                    state.dialog = back;
                }
                Task::none()
            }
            PicEdit::Ok if draft.split.is_some() => {
                let Some((small, _)) = draft.images() else {
                    return Task::none();
                };
                let Some((alias, path, index)) = draft.split.clone() else {
                    return Task::none();
                };
                let done = self.edit_cui(|user, resolved| {
                    crate::ui::cui::edit_ribbon::set_item(
                        user,
                        resolved,
                        &alias,
                        &path,
                        index,
                        |item| {
                            if let crate::ui::cui::ribbon::PanelItem::Split(split) = item {
                                split.image = small;
                            }
                        },
                    )
                });
                if done.is_some() {
                    if let Some(state) = self.cui_editor.as_mut() {
                        state.dialog = None;
                    }
                }
                Task::none()
            }
            PicEdit::Ok => {
                let Some((small, large)) = draft.images() else {
                    return Task::none();
                };
                let id = draft.id.clone();
                let done = self.edit_cui(|user, resolved| {
                    edit_command::set_command(user, resolved, &id, |command| {
                        command.small = small;
                        command.large = large;
                    })
                });
                if done.is_some() {
                    if let Some(state) = self.cui_editor.as_mut() {
                        state.dialog = None;
                    }
                }
                Task::none()
            }
            change => {
                draft.apply(change);
                Task::none()
            }
        }
    }
}

/// Ask for a picture file for command `id`'s small or `large` picture.
#[cfg(not(target_arch = "wasm32"))]
fn browse_picture(id: String, large: bool) -> Task<Message> {
    use crate::ui::user_icons;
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
        move |picked| {
            Message::Cui(crate::ui::cui::Msg::Editor(Box::new(Msg::PicturePicked(
                id.clone(),
                large,
                picked,
            ))))
        },
    )
}

#[cfg(target_arch = "wasm32")]
fn browse_picture(_id: String, _large: bool) -> Task<Message> {
    Task::none()
}

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;
    use crate::ui::cui::{Image, MenuItem, Tool, ToolbarItem};
    use crate::ui::window::cui_editor::{Msg, Node, TreeTarget};

    fn editor(app: &mut OpenCADStudio, msg: Msg) {
        let _ = app.update_cui_editor(msg);
        let _ = app.update_cui_editor(Msg::Apply);
    }

    fn draw_line(app: &OpenCADStudio) -> Tool {
        match app.cui.resolved().toolbar("TB_Draw").map(|t| &t.items[0]) {
            Some(ToolbarItem::Tool(tool)) => tool.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn menu_line(app: &OpenCADStudio) -> Tool {
        let draw = app.cui.resolved().menu("mnDraw").expect("the Draw menu");
        draw.items
            .iter()
            .find_map(|item| match item {
                MenuItem::Item(tool) if tool.cmd == "line" => Some(tool.clone()),
                _ => None,
            })
            .expect("Line in the Draw menu")
    }

    /// The window open on Draw. Apply writes the user's file: a test that
    /// applies holds [`crate::app::update::customization_file_lock`].
    fn open() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.open_customize(Some("TB_Draw".into()));
        app
    }

    /// Tool Image: letters chosen for a command become its small and
    /// large pictures, kept as `(ABC)` in the file; None takes them off.
    #[test]
    fn tool_image_sets_both_pictures() {
        use crate::ui::window::cui_editor::picture::{PicDraft, PicEdit, PicKind};
        use crate::ui::window::cui_editor::Dialog;
        let _file = crate::app::update::customization_file_lock();
        let mut app = open();
        let id = app.cui.resolved().commands[0].id.clone();
        let pic = |app: &mut OpenCADStudio, edits: Vec<PicEdit>| {
            editor(
                app,
                Msg::Dialog(Some(Dialog::Picture(Box::new(PicDraft::of(
                    &id, None, None, None,
                ))))),
            );
            for edit in edits {
                editor(app, Msg::Pic(edit));
            }
        };
        pic(
            &mut app,
            vec![
                PicEdit::Kind(PicKind::Text),
                PicEdit::Text("ab".into()),
                PicEdit::Ok,
            ],
        );
        let command = app.cui.resolved().command(&id).unwrap().clone();
        assert_eq!(command.small, Some(Image::Text("AB".into())));
        assert_eq!(command.large, command.small);
        assert!(app.cui_editor.as_ref().unwrap().dialog.is_none());
        let back = crate::ui::cui::xml::read(&crate::ui::cui::xml::write(app.cui.user())).unwrap();
        assert_eq!(
            back.command(&id).and_then(|c| c.small.clone()),
            Some(Image::Text("AB".into()))
        );
        pic(&mut app, vec![PicEdit::Kind(PicKind::None), PicEdit::Ok]);
        assert_eq!(app.cui.resolved().command(&id).unwrap().small, None);
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// LINE's picture changed on the Draw toolbar's button shows on the
    /// Draw menu's item too; Revert puts the shipped one back.
    #[test]
    fn a_command_changed_at_one_place_changes_everywhere() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = open();
        editor(&mut app, Msg::SelectItem("TB_Draw".into(), 0));
        assert_eq!(draw_line(&app).cmd, "line");
        editor(&mut app, Msg::SmallImage("arc_3p".into()));
        let arc = Some(Image::Builtin("arc_3p".into()));
        assert_eq!(draw_line(&app).small, arc);
        assert_eq!(menu_line(&app).small, arc);
        assert!(app.cui.user().command("line").is_some());
        // The command line, right-click menus and pallets look the command
        // up in the table: they show the user's picture and name too.
        let table_icon = || crate::ui::command_table::command_icon("LINE");
        let arc_icon = crate::ui::icons::builtin_icon("arc_3p");
        assert!(arc_icon.is_some());
        assert_eq!(table_icon(), arc_icon);
        let mut user = app.cui.user().clone();
        let line = user.commands.iter_mut().find(|c| c.id == "line").unwrap();
        line.name = "My line".into();
        app.cui.set_user(user);
        app.cui_changed();
        let table_name = || crate::ui::command_table::command_name("LINE");
        assert_eq!(table_name().as_deref(), Some("My line"));

        editor(&mut app, Msg::RevertCommand("line".into()));
        assert_ne!(table_icon(), arc_icon);
        assert_eq!(table_name().as_deref(), Some("Line"));
        assert!(app.cui.user().command("line").is_none());
        assert_eq!(
            draw_line(&app).small,
            crate::ui::cui::main_cui().command("line").unwrap().small
        );
    }

    /// A menu item's own label is its own: the toolbar's tip stays the
    /// command's name.
    #[test]
    fn a_label_stays_with_its_place() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = open();
        editor(&mut app, Msg::Node(Node::Menus));
        let draw = app.cui.resolved().menu("mnDraw").unwrap();
        let index = draw
            .items
            .iter()
            .position(|i| matches!(i, MenuItem::Item(t) if t.cmd == "line"))
            .unwrap();
        editor(&mut app, Msg::SelectMenu(("mnDraw".into(), vec![index])));
        editor(&mut app, Msg::Label("&Line segment".into()));
        assert_eq!(menu_line(&app).title, "&Line segment");
        assert_eq!(draw_line(&app).title, "Line");
    }

    /// A menu item picked selects its command in the Command List:
    /// the toolbox it is in opens, and a search that hid it is cleared.
    #[test]
    fn a_picked_menu_item_selects_its_command_in_the_tools() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = open();
        editor(&mut app, Msg::Node(Node::Menus));
        if let Some(state) = app.cui_editor.as_mut() {
            state.search = "no such tool".into();
        }
        let draw = app.cui.resolved().menu("mnDraw").unwrap();
        let index = draw
            .items
            .iter()
            .position(|i| matches!(i, MenuItem::Item(t) if t.cmd == "line"))
            .unwrap();
        editor(&mut app, Msg::SelectMenu(("mnDraw".into(), vec![index])));
        let state = app.cui_editor.as_ref().unwrap();
        assert_eq!(state.command_shown.as_deref(), Some("line"));
        assert!(state.search.is_empty());
        let toolbox = app
            .cui
            .toolboxes()
            .iter()
            .find(|(_, tools)| {
                tools
                    .iter()
                    .any(|i| app.cui.resolved().commands[*i].id == "line")
            })
            .unwrap()
            .0
            .clone();
        assert!(state
            .open_toolboxes
            .contains(&crate::ui::window::cui_editor::tools::box_key(&toolbox)));
    }

    /// A double click on a place under Used in opens it on its page with
    /// the command's item there picked: a toolbar's, a menu's, a panel's.
    #[test]
    fn a_place_a_command_is_used_in_opens_on_its_page() {
        use crate::ui::cui::command::{uses_of, PlaceAt};
        let _file = crate::app::update::customization_file_lock();
        let mut app = open();
        let places = uses_of(app.cui.resolved(), "union");
        for place in places {
            let target = match place.at.clone() {
                PlaceAt::Toolbar(alias, index) => TreeTarget::ToolbarItem(alias, index),
                PlaceAt::Menu(alias, path) => TreeTarget::Menu((alias, path)),
                PlaceAt::Panel(alias, path, index, None) => {
                    TreeTarget::PanelPart(alias, crate::ui::cui::ribbon::Part::Item(path, index))
                }
                _ => continue,
            };
            editor(&mut app, Msg::Reveal(target.clone()));
            let state = app.cui_editor.as_ref().unwrap();
            match &place.at {
                PlaceAt::Toolbar(alias, index) => {
                    assert_eq!(state.node, Node::Toolbars);
                    assert_eq!(state.toolbar.as_deref(), Some(alias.as_str()));
                    assert_eq!(state.item, Some(*index));
                    assert!(state.open.contains(alias));
                }
                PlaceAt::Menu(alias, path) => {
                    assert_eq!(state.node, Node::Menus);
                    assert_eq!(state.menu, Some((alias.clone(), path.clone())));
                }
                PlaceAt::Panel(alias, ..) => {
                    assert_eq!(state.node, Node::RibbonPanels);
                    assert_eq!(state.ribbon_pick.as_ref(), Some(&target));
                    assert!(state
                        .open_ribbon
                        .contains(&crate::ui::window::cui_editor::ribbon::panel_key(alias)));
                }
                PlaceAt::Qat(_) | PlaceAt::DoubleClick(_) | PlaceAt::MouseButton(..) => {}
            }
        }
    }

    /// A command picked in the Command List and let go on a toolbar is
    /// placed there referring to that command, not a copy.
    #[test]
    fn a_picked_command_dropped_on_a_toolbar_refers_to_it() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = open();
        let commands = app.cui.resolved().commands.len();
        editor(&mut app, Msg::PickCommand(Some("zoom_e".into())));
        assert_eq!(
            app.cui_editor.as_ref().unwrap().command_pick.as_deref(),
            Some("zoom_e")
        );
        editor(
            &mut app,
            Msg::DropOn(TreeTarget::ToolbarItem("TB_Draw".into(), 0)),
        );
        let draw = app.cui.resolved().toolbar("TB_Draw").unwrap();
        assert!(draw
            .items
            .iter()
            .any(|i| matches!(i, ToolbarItem::Tool(t) if t.cmd == "zoom_e" && t.label.is_empty())));
        assert_eq!(app.cui.resolved().commands.len(), commands);
        // A row of the tree picked: its properties again.
        editor(&mut app, Msg::SelectItem("TB_Draw".into(), 0));
        assert!(app.cui_editor.as_ref().unwrap().command_pick.is_none());
    }
}
