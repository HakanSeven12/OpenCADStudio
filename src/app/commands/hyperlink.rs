//! HYPERLINK (the Insert / Edit Hyperlink window), -HYPERLINK,
//! HYPERLINKOPTIONS and HYPERLINKBASE.

use ocs_commands::modules::annotate::text_edit::parse_handles;
use super::keynotes::first_word;
use super::{AppCommandPrefix, AppCommandStart};
use crate::app::{Message, OpenCADStudio};
use crate::command::CadCommand;
use crate::modules::insert::hyperlink_cmd::{
    clipboard_hyperlink, DashHyperlinkCommand, HyperlinkOptionsCommand, HyperlinkRemovePick,
    HyperlinkSelectCommand, PasteAsHyperlinkSelect,
};
use crate::scene::hyperlink::{self, Link};
use crate::ui::window::hyperlink_dialog::{HyperlinkMsg, HyperlinkOptions};
use document::Handle;
use iced::Task;
use crate::ui::messages::ClipboardMsg;

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["HYPERLINKBASE"]));

/// The layer -HYPERLINK Area draws its rectangle on (red).
const AREA_LAYER: &str = "URLLAYER";

/// HYPERLINK: the window, or with an address the link of the selected objects.
fn start_hyperlink(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let rest = first_word(command_text).1;
    if rest.is_empty() {
        let preselected = app.tabs[i].scene.selected_handles_in_order();
        if !preselected.is_empty() {
            app.open_hyperlink_dialog(i, preselected);
            return Some(Task::none());
        }
        Some(app.start_hyperlink_command(i, Box::new(HyperlinkSelectCommand)))
    } else {
        let handles: Vec<Handle> = app.tabs[i]
            .scene
            .selected_handles_in_order()
            .into_iter()
            .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
            .collect();
        if handles.is_empty() {
            app.command_line
                .push_error(crate::t!("HYPERLINK: select objects first.").as_ref());
            return Some(Task::none());
        }
        let url = rest.to_string();
        app.apply_property_op(i, "HYPERLINK", &handles, |app, handle| {
            hyperlink::set_url(&mut app.tabs[i].scene.session.document, handle, &url);
        });
        let n = handles.len();
        app.command_line
            .push_output(crate::tf!("HYPERLINK: attached to {n} object(s).").as_ref());
        Some(Task::none())
    }
}

inventory::submit!(AppCommandStart::new(&["HYPERLINK"], start_hyperlink));
inventory::submit!(AppCommandPrefix { prefix: "HYPERLINK ", start: start_hyperlink });

/// PASTEASHYPERLINK: the system clipboard's text becomes the
/// hyperlink of the selected objects, once it has been read
/// (|v0| Message::Clipboard(ClipboardMsg::PasteAsHyperlink(v0))).
fn start_paste_as_hyperlink(
    _app: &mut OpenCADStudio,
    _command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    #[cfg(target_arch = "wasm32")]
    let read =
        Task::perform(crate::sys::read_clipboard_text(), |v0| Message::Clipboard(ClipboardMsg::PasteAsHyperlink(v0)));
    #[cfg(not(target_arch = "wasm32"))]
    let read = iced::clipboard::read_text().map(|result| {
        Message::Clipboard(ClipboardMsg::PasteAsHyperlink(result.ok().map(|text| (*text).clone())))
    });
    Some(read)
}

inventory::submit!(AppCommandStart::new(&["PASTEASHYPERLINK"], start_paste_as_hyperlink));

/// `_PASTEASHYPERLINKAPPLY <handles> <url>`.
fn paste_as_hyperlink_apply(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let (handles, url) = first_word(first_word(command_text).1);
    app.attach_pasted_hyperlink(i, &parse_handles(handles), url.trim());
    Some(Task::none())
}

inventory::submit!(AppCommandPrefix {
    prefix: "_PASTEASHYPERLINKAPPLY ",
    start: paste_as_hyperlink_apply
});

fn start_dash_hyperlink(
    app: &mut OpenCADStudio,
    _command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    Some(app.start_hyperlink_command(i, Box::new(DashHyperlinkCommand::new())))
}

inventory::submit!(AppCommandStart::new(&["-HYPERLINK"], start_dash_hyperlink));

/// `_HYPERLINKDIALOG <handles>`: the window on the objects just picked.
fn hyperlink_dialog(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles = parse_handles(first_word(command_text).1);
    app.tabs[i].scene.session.deselect_all();
    app.open_hyperlink_dialog(i, handles);
    Some(Task::none())
}

inventory::submit!(AppCommandPrefix { prefix: "_HYPERLINKDIALOG ", start: hyperlink_dialog });

/// `_HYPERLINKAPPLY <request>`: what -HYPERLINK Insert asked for.
fn hyperlink_apply(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.apply_dash_hyperlink(i, first_word(command_text).1);
    Some(Task::none())
}

inventory::submit!(AppCommandPrefix { prefix: "_HYPERLINKAPPLY ", start: hyperlink_apply });

/// `_HYPERLINKREMOVELIST <handles>`: -HYPERLINK Remove lists the links and
/// asks which go.
fn hyperlink_remove_list(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let rest = first_word(command_text).1;
    let entries: Vec<(Handle, Link)> = parse_handles(rest)
        .into_iter()
        .filter_map(|handle| {
            let link = app.tabs[i]
                .scene
                .session.document
                .get_entity(handle)
                .and_then(Link::of)?;
            Some((handle, link))
        })
        .collect();
    app.tabs[i].scene.session.deselect_all();
    // Objects without hyperlinks end the command without a word.
    if entries.is_empty() {
        return Some(Task::none());
    }
    for (n, (_, link)) in entries.iter().enumerate() {
        app.command_line.push_output(&format!(
            "{}.  {} ({})",
            n + 1,
            link.url,
            link.text
        ));
    }
    let entries = entries.into_iter().map(|(h, link)| (h, link.url)).collect();
    Some(app.start_hyperlink_command(i, Box::new(HyperlinkRemovePick::new(entries))))
}

inventory::submit!(AppCommandPrefix {
    prefix: "_HYPERLINKREMOVELIST ",
    start: hyperlink_remove_list
});

/// `_HYPERLINKREMOVE <handles>`: takes the links of those objects away.
fn hyperlink_remove(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let rest = first_word(command_text).1;
    let handles = parse_handles(rest);
    app.apply_property_op(i, "-HYPERLINK", &handles, |app, handle| {
        hyperlink::set(&mut app.tabs[i].scene.session.document, handle, None);
    });
    let message = if handles.len() == 1 {
        crate::tr!("hyperlink-cmd", "deleted-one")
    } else {
        format!(
            "{} {}",
            handles.len(),
            crate::tr!("hyperlink-cmd", "deleted-many")
        )
    };
    app.command_line.push_output(&message);
    Some(Task::none())
}

inventory::submit!(AppCommandPrefix { prefix: "_HYPERLINKREMOVE ", start: hyperlink_remove });

/// HYPERLINKOPTIONS: its prompt, or its answer on the line.
fn start_hyperlink_options(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let rest = first_word(command_text).1;
    let mut command = HyperlinkOptionsCommand::new(app.prefs.hyperlink_options);
    if rest.is_empty() {
        return Some(app.start_hyperlink_command(i, Box::new(command)));
    }
    let value = match command.on_text_input(rest) {
        Some(crate::command::CmdResult::Dispatch(set)) => Some(set.ends_with('1')),
        _ => None,
    };
    match value {
        Some(on) => app.set_hyperlink_options(on),
        None => app
            .command_line
            .push_rejection(&crate::tr!("hyperlink-cmd", "invalid-keyword")),
    }
    Some(Task::none())
}

inventory::submit!(AppCommandStart::new(&["HYPERLINKOPTIONS"], start_hyperlink_options));
inventory::submit!(AppCommandPrefix {
    prefix: "HYPERLINKOPTIONS ",
    start: start_hyperlink_options
});

/// `_HYPERLINKOPTIONSSET 1|0`.
fn hyperlink_options_set(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    app.set_hyperlink_options(first_word(command_text).1 == "1");
    Some(Task::none())
}

inventory::submit!(AppCommandPrefix {
    prefix: "_HYPERLINKOPTIONSSET ",
    start: hyperlink_options_set
});

impl OpenCADStudio {
    /// `HYPERLINKBASE [address]`, also behind `SETVAR`.
    fn dispatch_hyperlink_base(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let (verb, rest) = first_word(cmd);
        let verb = verb.trim_start_matches('.');
        if verb.eq_ignore_ascii_case("SETVAR") {
            if !rest.to_ascii_uppercase().starts_with("HYPERLINKBASE") {
                return None;
            }
            let value = rest["HYPERLINKBASE".len()..].trim();
            if value.is_empty() {
                return Some(Task::none());
            }
            return Some(self.set_hyperlink_base(value, i));
        }
        verb.eq_ignore_ascii_case("HYPERLINKBASE")
            .then(|| self.set_hyperlink_base(rest, i))
    }

    /// Set the drawing's hyperlink base (`.` clears it), or ask for it when
    /// `rest` is empty.
    fn set_hyperlink_base(&mut self, rest: &str, i: usize) -> Task<Message> {
        let current = self.tabs[i].scene.session.document.header.hyperlink_base.clone();
        if rest.is_empty() {
            self.command_line.push_output(&format!(
                "{} <\"{current}\">:",
                crate::tr!("hyperlink-cmd", "base-prompt")
            ));
            self.pending.pending_setvar = Some("HYPERLINKBASE".into());
            return Task::none();
        }
        let value = if rest == "." {
            String::new()
        } else {
            rest.to_string()
        };
        if value != current {
            self.push_undo_snapshot(i, "HYPERLINKBASE");
            let document = &mut self.tabs[i].scene.session.document;
            document.header.hyperlink_base = value.clone();
            document.summary_info.hyperlink_base = value;
            self.tabs[i].dirty = true;
        }
        Task::none()
    }

    fn set_hyperlink_options(&mut self, on: bool) {
        if on != self.prefs.hyperlink_options {
            self.prefs.hyperlink_options = on;
            self.save_config();
        }
    }

    fn start_hyperlink_command(&mut self, i: usize, command: Box<dyn CadCommand>) -> Task<Message> {
        self.start_count_command(i, command)
    }

    /// PASTEASHYPERLINK once the system clipboard has been read: its text
    /// is the address; the selected objects get it at once, otherwise the
    /// command asks for objects. Nothing to paste ends the command with a
    /// message.
    pub(in crate::app) fn paste_as_hyperlink(&mut self, text: Option<String>) -> Task<Message> {
        let i = self.active_tab;
        let Some(url) = text.as_deref().and_then(clipboard_hyperlink) else {
            self.command_line.push_error(
                crate::t!(
                    "PASTEASHYPERLINK: there is no text on the clipboard to paste as a hyperlink."
                )
                .as_ref(),
            );
            return Task::none();
        };
        let preselected = self.tabs[i].scene.selected_handles_in_order();
        if !preselected.is_empty() {
            self.attach_pasted_hyperlink(i, &preselected, &url);
            return Task::none();
        }
        self.start_hyperlink_command(i, Box::new(PasteAsHyperlinkSelect::new(url)))
    }

    /// Attach `url` as the hyperlink of `handles`, as one undo step; objects
    /// on locked layers are left alone.
    fn attach_pasted_hyperlink(&mut self, i: usize, handles: &[Handle], url: &str) {
        let handles: Vec<Handle> = handles
            .iter()
            .copied()
            .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
            .collect();
        if handles.is_empty() || url.is_empty() {
            self.command_line.push_error(
                crate::t!("PASTEASHYPERLINK: no objects to attach the hyperlink to.").as_ref(),
            );
            return;
        }
        self.apply_property_op(i, "PASTEASHYPERLINK", &handles, |app, handle| {
            hyperlink::set_url(&mut app.tabs[i].scene.session.document, handle, url);
        });
        let n = handles.len();
        self.command_line
            .push_output(crate::tf!("PASTEASHYPERLINK: {url} attached to {n} object(s).").as_ref());
    }

    /// The folder a relative address resolves against: HYPERLINKBASE, else
    /// the drawing's own folder (none while it is unsaved).
    fn hyperlink_base(&self, i: usize) -> String {
        let base = self.tabs[i].scene.session.document.header.hyperlink_base.trim();
        if !base.is_empty() {
            return base.to_string();
        }
        self.tabs[i]
            .current_path
            .as_deref()
            .and_then(std::path::Path::parent)
            .map(|dir| dir.display().to_string())
            .unwrap_or_default()
    }

    /// Model, the layouts and the named views: what a link to this drawing
    /// can open.
    fn hyperlink_views(&self, i: usize) -> Vec<String> {
        let scene = &self.tabs[i].scene;
        let mut views = scene.layout_names();
        views.extend(scene.session.document.views.iter().map(|view| view.name.clone()));
        views
    }

    /// Opens the Insert / Edit Hyperlink window on `handles`: Edit when one of
    /// them has a link, which the window then shows.
    pub(in crate::app) fn open_hyperlink_dialog(&mut self, i: usize, handles: Vec<Handle>) {
        if handles.is_empty() {
            return;
        }
        let document = &self.tabs[i].scene.session.document;
        let links: Vec<Option<Link>> = handles
            .iter()
            .map(|handle| document.get_entity(*handle).and_then(Link::of))
            .collect();
        let with_links = links.iter().filter(|link| link.is_some()).count();
        let mixed = links.windows(2).any(|pair| pair[0] != pair[1]);
        let link = if mixed {
            Link::default()
        } else {
            links.into_iter().flatten().next().unwrap_or_default()
        };
        let view_target = link.url.is_empty() && !link.location.is_empty();
        let base = self.hyperlink_base(i);
        self.hyperlink_dialog.hyperlink_editor_block = None;
        self.hyperlink_dialog.hyperlink_editor_handles = handles;
        self.hyperlink_dialog.hyperlink_editor_url = if view_target {
            String::new()
        } else {
            link.address()
        };
        self.hyperlink_dialog.hyperlink_editor_description = link.text.clone();
        self.hyperlink_dialog.hyperlink_editor_mixed = mixed;
        self.hyperlink_dialog.hyperlink_editor_dirty = false;
        self.hyperlink_dialog.hyperlink_options = HyperlinkOptions {
            view_target,
            view: if view_target {
                link.location.clone()
            } else {
                String::new()
            },
            views: self.hyperlink_views(i),
            // A new link is stored relative where it can be; an existing one
            // keeps the form it has.
            relative: with_links == 0,
            relative_enabled: !base.is_empty(),
            base,
            // A new link converts DWG links to DWF; an existing one shows its flag.
            dwf: if with_links == 0 {
                true
            } else {
                link.flags & hyperlink::CONVERT_TO_DWF != 0
            },
            edit: with_links > 0,
            selected: self.hyperlink_dialog.hyperlink_editor_handles.len(),
            with_links,
            address_only: false,
        };
        self.active_modal = Some(crate::app::ModalKind::Hyperlink);
    }

    /// The link the window describes, for the target objects.
    pub(in crate::app) fn hyperlink_from_dialog(&self) -> Link {
        let options = &self.hyperlink_dialog.hyperlink_options;
        let text = self.hyperlink_dialog.hyperlink_editor_description.trim().to_string();
        if options.view_target {
            return Link {
                url: String::new(),
                text,
                location: options.view.clone(),
                flags: 0,
            };
        }
        let (mut url, location) = Link::split_address(&self.hyperlink_dialog.hyperlink_editor_url);
        if options.relative && options.relative_enabled {
            url = relative_address(&url, &options.base);
        }
        Link {
            url,
            text,
            location,
            flags: if options.dwf {
                hyperlink::CONVERT_TO_DWF
            } else {
                0
            },
        }
    }

    pub(in crate::app) fn update_hyperlink_dialog(
        &mut self,
        message: HyperlinkMsg,
    ) -> Task<Message> {
        let options = &mut self.hyperlink_dialog.hyperlink_options;
        match message {
            HyperlinkMsg::UrlChanged(value) => {
                return {
                    self.hyperlink_dialog.hyperlink_editor_url = value;
                    self.hyperlink_dialog.hyperlink_editor_dirty = true;
                    Task::none()
                };
            }
            HyperlinkMsg::DescriptionChanged(value) => {
                return {
                    self.hyperlink_dialog.hyperlink_editor_description = value;
                    self.hyperlink_dialog.hyperlink_editor_dirty = true;
                    Task::none()
                };
            }
            HyperlinkMsg::Apply => {
                return {
                    if !self.hyperlink_dialog.hyperlink_editor_dirty {
                        self.close_active_modal();
                        return Task::none();
                    }
                    let url = self.hyperlink_dialog.hyperlink_editor_url.trim().to_owned();
                    if self.hyperlink_dialog.hyperlink_editor_mixed
                        && url.is_empty()
                        && !self.hyperlink_dialog.hyperlink_options.view_target
                    {
                        self.command_line.push_info(
                            crate::t!("Enter a URL, or use Remove to clear all hyperlinks.").as_ref(),
                        );
                        return Task::none();
                    }
                    let description = self.hyperlink_dialog.hyperlink_editor_description.trim().to_owned();
                    if self.hyperlink_dialog.hyperlink_editor_block.is_some() {
                        return self.apply_block_property_hyperlink(&url, &description);
                    }
                    if let Some(block_def) = self.block_dialogs.block_definition.as_mut() {
                        block_def.hyperlink_url = url;
                        block_def.hyperlink_desc = description;
                        self.active_modal = Some(crate::app::ModalKind::BlockDefinition);
                        return Task::none();
                    }
                    let link = self.hyperlink_from_dialog();
                    let i = self.active_tab;
                    let handles = self.hyperlink_dialog.hyperlink_editor_handles.clone();
                    self.apply_property_op(i, "HYPERLINK", &handles, |app, handle| {
                        let document = &mut app.tabs[i].scene.session.document;
                        if link.is_empty() {
                            crate::scene::hyperlink::set(document, handle, None);
                        } else {
                            crate::scene::hyperlink::set(document, handle, Some(&link));
                        }
                    });
                    self.close_active_modal();
                    Task::none()
                };
            }
            HyperlinkMsg::Remove => {
                return {
                    if self.hyperlink_dialog.hyperlink_editor_block.is_some() {
                        return self.apply_block_property_hyperlink("", "");
                    }
                    if let Some(block_def) = self.block_dialogs.block_definition.as_mut() {
                        block_def.hyperlink_url.clear();
                        block_def.hyperlink_desc.clear();
                        self.active_modal = Some(crate::app::ModalKind::BlockDefinition);
                        return Task::none();
                    }
                    let i = self.active_tab;
                    let handles = self.hyperlink_dialog.hyperlink_editor_handles.clone();
                    self.apply_property_op(i, "HYPERLINK", &handles, |app, handle| {
                        crate::scene::view::dispatch::set_entity_xdata(
                            &mut app.tabs[i].scene.session.document,
                            handle,
                            "PE_URL",
                            None,
                        );
                    });
                    self.close_active_modal();
                    Task::none()
                };
            }
            HyperlinkMsg::Cancel => {
                return {
                    if self.block_dialogs.block_definition.is_some() {
                        self.active_modal = Some(crate::app::ModalKind::BlockDefinition);
                        return Task::none();
                    }
                    self.close_active_modal();
                    Task::none()
                };
            }
            HyperlinkMsg::ViewTarget(on) => {
                options.view_target = on;
                if on && options.view.is_empty() {
                    options.view = options.views.first().cloned().unwrap_or_default();
                }
            }
            HyperlinkMsg::View(name) => options.view = name,
            HyperlinkMsg::Relative(on) => options.relative = on,
            HyperlinkMsg::Dwf(on) => options.dwf = on,
            HyperlinkMsg::Help => {
                self.command_line
                    .push_info(&crate::tr!("hyperlink-dialog", "help"));
                return Task::none();
            }
            HyperlinkMsg::Browse => {
                return Task::perform(
                    async {
                        crate::sys::FileDialog::new()
                            .set_title(crate::t!("Select a file to link").as_ref())
                            .pick_file()
                            .await
                            .map(|h| crate::sys::handle_path(&h))
                    },
                    |path| match path {
                        Some(path) => {
                            Message::HyperlinkDialog(HyperlinkMsg::UrlChanged(path.to_string_lossy().into_owned()))
                        }
                        None => Message::Noop,
                    },
                );
            }
        }
        self.hyperlink_dialog.hyperlink_editor_dirty = true;
        Task::none()
    }

    /// -HYPERLINK Insert: the link on the objects, or on a new rectangle on
    /// URLLAYER for Area. An empty address and location removes the links.
    fn apply_dash_hyperlink(&mut self, i: usize, request: &str) {
        let Ok(request) = serde_json::from_str::<serde_json::Value>(request) else {
            return;
        };
        let field = |key: &str| request[key].as_str().unwrap_or_default().to_string();
        let link = Link {
            url: field("url"),
            text: field("text"),
            location: field("location"),
            flags: 0,
        };
        let mut handles = parse_handles(&field("handles"));
        let corners: Vec<[f64; 3]> =
            serde_json::from_value(request["area"].clone()).unwrap_or_default();
        self.push_undo_snapshot(i, "-HYPERLINK");
        if let [a, b] = corners[..] {
            let scene = &mut self.tabs[i].scene;
            // Created red the first time; an existing one keeps its settings.
            if !scene.session.document.layers.contains(AREA_LAYER) {
                scene.ensure_layer(AREA_LAYER);
                if let Some(layer) = scene.session.document.layers.get_mut(AREA_LAYER) {
                    layer.color = document::types::Color::from_index(1);
                }
            }
            let z = a[2];
            let mut rectangle = document::entities::Polyline3D::from_points(vec![
                document::types::Vector3::new(a[0], a[1], z),
                document::types::Vector3::new(b[0], a[1], z),
                document::types::Vector3::new(b[0], b[1], z),
                document::types::Vector3::new(a[0], b[1], z),
            ]);
            rectangle.close();
            rectangle.common.layer = AREA_LAYER.to_string();
            if let Some(handle) = self
                .commit_entity_handle_preserve_layer(document::EntityType::Polyline3D(Box::new(rectangle)))
            {
                handles = vec![handle];
            }
        }
        for handle in &handles {
            let document = &mut self.tabs[i].scene.session.document;
            if link.is_empty() {
                hyperlink::set(document, *handle, None);
            } else {
                hyperlink::set(document, *handle, Some(&link));
            }
        }
        self.tabs[i].scene.session.deselect_all();
        self.invalidate_property_targets(i, &handles);
        self.tabs[i].dirty = true;
        self.refresh_properties();
    }
}

/// A file address relative to `base` where it can be (same drive), else as
/// it is. Web addresses stay.
fn relative_address(url: &str, base: &str) -> String {
    if base.is_empty() || url.contains("://") || !std::path::Path::new(url).is_absolute() {
        return url.to_string();
    }
    crate::io::xref_model::to_pathtype_result(
        url,
        &std::path::Path::new(base).join("_"),
        crate::io::xref_model::Pathtype::Relative,
    )
    .unwrap_or_else(|_| url.to_string())
}

#[cfg(test)]
mod paste_as_hyperlink_tests {
    use crate::app::OpenCADStudio;
    use crate::scene::hyperlink::Link;
    use document::entities::Line;
    use document::types::Vector3;
    use document::{EntityType, Handle};

    fn app_with_line() -> (OpenCADStudio, Handle) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let line = app.tabs[i]
            .scene
            .add_entity(EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::UNIT_X,
            )));
        (app, line)
    }

    fn url_of(app: &OpenCADStudio, handle: Handle) -> Option<String> {
        let entity = app.tabs[app.active_tab].scene.session.document.get_entity(handle)?;
        Link::of(entity).map(|link| link.url)
    }

    #[test]
    fn paste_as_hyperlink_is_a_registered_command() {
        assert!(crate::ui::runnable::runs("PASTEASHYPERLINK"));
    }

    #[test]
    fn the_clipboard_text_becomes_the_link_of_the_selected_objects() {
        let (mut app, line) = app_with_line();
        let i = app.active_tab;
        app.tabs[i].scene.select_entity(line, true);
        let _ = app.paste_as_hyperlink(Some("\n  https://open-cad.studio/docs  \nsecond".into()));
        assert_eq!(
            url_of(&app, line).as_deref(),
            Some("https://open-cad.studio/docs")
        );
        // One undo step takes it off again.
        let _ = app.automation_op(r#"{"op":"undo"}"#);
        assert_eq!(url_of(&app, line), None);
    }

    #[test]
    fn nothing_on_the_clipboard_attaches_nothing() {
        for text in [None, Some(String::new()), Some("  \n \t".into())] {
            let (mut app, line) = app_with_line();
            let i = app.active_tab;
            app.tabs[i].scene.select_entity(line, true);
            let _ = app.paste_as_hyperlink(text);
            assert_eq!(url_of(&app, line), None);
            assert!(
                app.tabs[i].active_cmd.is_none(),
                "no command is left running"
            );
        }
    }

    #[test]
    fn without_a_selection_it_asks_for_objects_then_attaches() {
        let (mut app, line) = app_with_line();
        let i = app.active_tab;
        let _ = app.paste_as_hyperlink(Some("C:/drawings/detail.dwg".into()));
        let command = app.tabs[i].active_cmd.as_ref().expect("Select objects:");
        assert_eq!(command.name(), "PASTEASHYPERLINK");
        // What the command dispatches once the objects are picked.
        let apply = crate::modules::insert::hyperlink_cmd::paste_as_hyperlink_apply(
            &[line],
            "C:/drawings/detail.dwg",
        );
        app.tabs[i].active_cmd = None;
        let _ = app.dispatch_command(&apply);
        assert_eq!(
            url_of(&app, line).as_deref(),
            Some("C:/drawings/detail.dwg")
        );
    }

    #[test]
    fn objects_on_a_locked_layer_keep_their_link() {
        let (mut app, line) = app_with_line();
        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;
        let mut layer = document::tables::Layer::new("LOCKED");
        layer.handle = doc.allocate_handle();
        layer.flags.locked = true;
        let _ = doc.layers.add(layer);
        if let Some(entity) = doc.get_entity_mut(line) {
            entity.common_mut().layer = "LOCKED".into();
        }
        app.tabs[i].scene.select_entity(line, true);
        let _ = app.paste_as_hyperlink(Some("https://example.org".into()));
        assert_eq!(url_of(&app, line), None);
    }
}

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 320,
    dispatch: |app, cmd, i| app.dispatch_hyperlink_base(cmd, i),
});
