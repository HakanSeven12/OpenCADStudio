//! INSERTOBJ, OLELINKS and the OLE variables (OLEHIDE, OLEQUALITY,
//! OLESTARTUP, OLEFRAME, MSOLESCALE); the Properties edits of an OLE
//! object's size, scales and aspect lock; editing an embedded document in
//! its own program.

use crate::app::{Message, OpenCADStudio};
use crate::entities::ole2frame::{self, FrameState};
use document::{EntityType, Handle};
use iced::Task;
use crate::ui::messages::FileImportMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::BackgroundMsg;

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["MSOLESCALE", "OLEFRAME", "OLEHIDE", "OLEQUALITY", "OLESTARTUP"]));

#[cfg(not(target_arch = "wasm32"))]
impl OpenCADStudio {
    /// A double-clicked OLE package: asks first, since the packaged file can
    /// be a program and the drawing may come from anyone. Enter answers No;
    /// Yes runs `OLEOPEN <handle>`. `None` for an object that packages no file.
    pub(in crate::app) fn ask_open_ole_package(
        &mut self,
        i: usize,
        handle: Handle,
    ) -> Option<Task<Message>> {
        let Some(EntityType::Ole2Frame(ole)) = self.tabs[i].scene.session.document.get_entity(handle)
        else {
            return None;
        };
        let file = crate::io::ole_embed::packaged_file(ole)?;
        let prompt = crate::tr!("ole-props", "open-package", name = file.name.clone());
        let flow: crate::command::PromptFlow = Box::new(move |answers| {
            let mut q = crate::command::PromptAnswers::new(answers);
            match q.yes_no(prompt.clone(), false) {
                Ok(true) => crate::command::PromptStep::Run(format!("OLEOPEN {:X}", handle.value())),
                Ok(false) => crate::command::PromptStep::Finish,
                Err(step) => step,
            }
        });
        use crate::command::CadCommand as _;
        let c = crate::command::ScriptPromptCommand::new("OLEOPEN", flow);
        self.command_line.push_info(&c.prompt());
        self.command_line.set_step_options(c.options());
        self.tabs[i].active_cmd = Some(Box::new(c));
        Some(Task::none())
    }

    /// The OLE package confirmed: its file is unpacked and opened in the
    /// program for its type, then watched; each save there embeds it again.
    /// `None` for an object that packages no file.
    pub(in crate::app) fn edit_ole_package(
        &mut self,
        i: usize,
        handle: Handle,
    ) -> Option<Task<Message>> {
        let Some(EntityType::Ole2Frame(ole)) = self.tabs[i].scene.session.document.get_entity(handle)
        else {
            return None;
        };
        let file = crate::io::ole_embed::packaged_file(ole)?;
        let tab = self.tabs[i].id;
        let dir = std::env::temp_dir().join(format!(
            "ocs-ole-{}-{tab}-{:X}",
            std::process::id(),
            handle.value()
        ));
        // The label names the file; a path in it is no place to write to.
        let name = std::path::Path::new(&file.name)
            .file_name()
            .map_or_else(|| "object".into(), |name| name.to_os_string());
        let path = dir.join(name);
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, &file.bytes))
        {
            self.command_line.push_error(&format!("OLE: {e}"));
            return Some(Task::none());
        }
        let seen = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        self.ole_edits
            .retain(|(t, h, ..)| !(*t == tab && *h == handle));
        self.ole_edits.push((tab, handle, path.clone(), seen));
        Some(crate::sys::open_local_path(&path, self.windows.main_window))
    }

    /// Every XNOTIFYTIME minutes: an attached drawing reference whose file
    /// changed since it was loaded is reported once, with how to reload it.
    pub(in crate::app) fn poll_xref_changes(&mut self) {
        let mut changed = Vec::new();
        for tab in &mut self.tabs {
            let Some(base_dir) = tab.current_path.as_ref().and_then(|p| p.parent()) else {
                continue;
            };
            let entries = crate::io::xref::collect_entries_with_prev(
                &tab.scene.session.document,
                base_dir,
                tab.xref_unloaded.as_set(),
                &tab.xref_stat_cache.0,
            );
            for e in &entries {
                if e.parent_key.is_some() || e.kind != crate::io::xref_model::RefKind::DwgXref {
                    continue;
                }
                if e.status != crate::io::xref_model::RefStatus::Stale {
                    tab.xref_notified.remove(&e.key);
                } else if tab.xref_notified.insert(e.key) {
                    changed.push(e.name.clone());
                }
            }
        }
        for name in changed {
            self.command_line.push_info(
                crate::tf!(
                    "XREF: '{}' changed on disk and needs reloading (XREF Reload {}, or Reload in External References).",
                    name,
                    name.replace(' ', "?")
                )
                .as_ref(),
            );
        }
    }

    /// Every second while documents are open for editing: a file saved since
    /// is drawn again off the executor and embedded in its object.
    pub(in crate::app) fn poll_ole_edits(&mut self) -> Task<Message> {
        let open: Vec<u64> = self.tabs.iter().map(|tab| tab.id).collect();
        self.ole_edits.retain(|(tab, ..)| open.contains(tab));
        let mut tasks = Vec::new();
        for (tab, handle, path, seen) in &mut self.ole_edits {
            let now = std::fs::metadata(&*path).and_then(|m| m.modified()).ok();
            if now.is_none() || now == *seen {
                continue;
            }
            *seen = now;
            let (tab, handle, path) = (*tab, *handle, path.clone());
            let (tx, rx) = iced::futures::channel::oneshot::channel();
            std::thread::spawn(move || {
                let _ = tx.send(crate::io::ole_embed::EmbeddedImage::from_document(&path));
            });
            tasks.push(Task::perform(rx, move |result| {
                Message::Background(BackgroundMsg::OleEditRendered(
                    tab,
                    handle,
                    result.unwrap_or_else(|_| Err("Cancelled".into())),
                ))
            }));
        }
        Task::batch(tasks)
    }

    /// The document saved in its program, drawn again: it goes into its
    /// object, which keeps its frame, as one undoable step.
    pub(in crate::app) fn on_ole_edit_rendered(
        &mut self,
        tab: u64,
        handle: Handle,
        result: Result<crate::io::ole_embed::EmbeddedImage, String>,
    ) -> Task<Message> {
        let Some(i) = self.tabs.iter().position(|t| t.id == tab) else {
            return Task::none();
        };
        match result {
            Ok(image) => self.apply_property_op(i, "OLE", &[handle], |app, handle| {
                if let Some(EntityType::Ole2Frame(ole)) =
                    app.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    ole.storage = crate::io::ole_embed::build_embedded_ole(
                        &image,
                        ole.upper_left_corner,
                        ole.lower_right_corner,
                    )
                    .storage;
                }
            }),
            Err(e) => self.command_line.push_error(&format!("OLE: {e}")),
        }
        Task::none()
    }
}

/// An integer OLE variable: its range and the message a value outside it
/// gets (the prompt then asks again).
fn integer_range(name: &str) -> Option<(i16, i16, &'static str)> {
    Some(match name {
        "OLEHIDE" | "OLEQUALITY" => (0, 3, "Requires an integer between 0 and 3."),
        "OLESTARTUP" => (0, 1, "Requires 0 or 1 only."),
        "OLEFRAME" => (0, 2, "Requires an integer between 0 and 2."),
        _ => return None,
    })
}

impl OpenCADStudio {
    pub(super) fn dispatch_ole(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let (verb, rest) = cmd.split_once(char::is_whitespace).unwrap_or((cmd, ""));
        let verb = verb.trim_start_matches(['_', '.']).to_ascii_uppercase();
        let rest = rest.trim();
        if verb == "SETVAR" {
            let (name, value) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let name = name.to_ascii_uppercase();
            if integer_range(&name).is_some() || name == "MSOLESCALE" {
                if value.trim().is_empty() {
                    return Some(Task::none());
                }
                return Some(self.set_ole_variable(i, &name, Some(value.trim())));
            }
            return None;
        }
        match verb.as_str() {
            // The Yes of the double-click prompt (`ask_open_ole_package`).
            #[cfg(not(target_arch = "wasm32"))]
            "OLEOPEN" => {
                let handle = u64::from_str_radix(rest, 16).ok().map(Handle::new)?;
                Some(self.edit_ole_package(i, handle).unwrap_or_else(Task::none))
            }
            "INSERTOBJ" => Some(Task::perform(
                crate::io::pick_insert_object(),
                |v0| Message::FileImport(FileImportMsg::InsertObjectResult(v0)),
            )),
            // Linked OLE objects and their sources; nothing when there are none.
            "OLELINKS" => {
                let links: Vec<String> = self.tabs[i]
                    .scene
                    .session.document
                    .entities()
                    .filter_map(|entity| match entity {
                        EntityType::Ole2Frame(ole)
                            if ole.ole_object_type == document::entities::OleObjectType::Link =>
                        {
                            Some(ole.source_application.clone())
                        }
                        _ => None,
                    })
                    .collect();
                for (n, source) in links.iter().enumerate() {
                    self.command_line
                        .push_output(&format!("{}.  {source}", n + 1));
                }
                Some(Task::none())
            }
            name if integer_range(name).is_some() || name == "MSOLESCALE" => {
                let value = (!rest.is_empty()).then_some(rest);
                Some(self.set_ole_variable(i, name, value))
            }
            _ => None,
        }
    }

    fn ole_variable(&self, i: usize, name: &str) -> String {
        let document = &self.tabs[i].scene.session.document;
        match name {
            "OLEHIDE" => self.prefs.ole_hide.to_string(),
            "OLEQUALITY" => self.prefs.ole_quality.to_string(),
            "OLESTARTUP" => i16::from(document.header.ole_startup).to_string(),
            "OLEFRAME" => ole2frame::frame_mode(document).to_string(),
            _ => format!("{:.4}", ms_ole_scale(document)),
        }
    }

    /// Shows the prompt, or takes `value`: a refused value says why and asks
    /// again, except a negative MSOLESCALE, which ends the command.
    fn set_ole_variable(&mut self, i: usize, name: &str, value: Option<&str>) -> Task<Message> {
        let ask = |app: &mut Self| {
            let current = app.ole_variable(i, name);
            app.command_line
                .push_output(&crate::ui::command_line::value_prompt(name, &current));
            app.pending.pending_setvar = Some(name.to_string());
        };
        let Some(value) = value else {
            ask(self);
            return Task::none();
        };
        if name == "MSOLESCALE" {
            match value.parse::<f64>() {
                Ok(scale) if scale >= 0.0 && scale.is_finite() => {
                    let document = &mut self.tabs[i].scene.session.document;
                    if (ms_ole_scale(document) - scale).abs() > 0.0 {
                        crate::io::set_drawing_variable(document, "MSOLESCALE", &scale.to_string());
                        self.tabs[i].dirty = true;
                    }
                }
                Ok(_) => {
                    self.command_line
                        .push_rejection("Cannot set MSOLESCALE to that value.");
                    self.command_line.push_output("*Invalid*");
                }
                Err(_) => {
                    self.command_line
                        .push_rejection("Requires numeric distance or two points.");
                    ask(self);
                }
            }
            return Task::none();
        }
        let Some((min, max, message)) = integer_range(name) else {
            return Task::none();
        };
        let Some(v) = value
            .parse::<i16>()
            .ok()
            .filter(|v| (min..=max).contains(v))
        else {
            self.command_line.push_rejection(message);
            ask(self);
            return Task::none();
        };
        match name {
            "OLEHIDE" => {
                if v != self.prefs.ole_hide {
                    self.prefs.ole_hide = v;
                    self.sync_display_options();
                    for tab in &mut self.tabs {
                        tab.scene.bump_geometry();
                    }
                    self.save_config();
                }
            }
            "OLEQUALITY" => {
                if v != self.prefs.ole_quality {
                    self.prefs.ole_quality = v.clamp(0, 3);
                    self.save_config();
                }
            }
            "OLESTARTUP" => {
                self.tabs[i].scene.session.document.header.ole_startup = v == 1;
                self.tabs[i].dirty = true;
            }
            _ => {
                let document = &mut self.tabs[i].scene.session.document;
                if ole2frame::frame_mode(document) != v {
                    crate::io::set_drawing_variable(document, "OLEFRAME", &v.to_string());
                    self.tabs[i].scene.bump_geometry();
                    self.tabs[i].dirty = true;
                }
            }
        }
        Task::none()
    }

    /// Width, Height and the scale rows of OLE objects. The upper-left corner
    /// stays; with the aspect locked the other side follows. An object read
    /// from a file takes the size it is first given as its 100 %.
    pub(in crate::app) fn resize_ole_frames(
        &mut self,
        i: usize,
        handles: &[Handle],
        field: &str,
        value: &str,
    ) {
        let Some(v) = crate::entities::common::parse_f64(value) else {
            return;
        };
        let handles: Vec<Handle> = handles
            .iter()
            .copied()
            .filter(|h| {
                matches!(
                    self.tabs[i].scene.session.document.get_entity(*h),
                    Some(EntityType::Ole2Frame(_))
                )
            })
            .collect();
        self.apply_property_op(i, "CHPROP", &handles, |app, handle| {
            let state = app.tabs[i]
                .ole_frames
                .get(&handle.value())
                .copied()
                .unwrap_or_default();
            let Some(EntityType::Ole2Frame(ole)) =
                app.tabs[i].scene.session.document.get_entity_mut(handle)
            else {
                return;
            };
            let (_, w, h) = ole2frame::frame_box(ole);
            if w <= 0.0 || h <= 0.0 {
                return;
            }
            let base = state.base.unwrap_or((w, h));
            let follow = |side: f64, from: f64, to: f64| {
                if state.lock_aspect {
                    side * to / from
                } else {
                    side
                }
            };
            let (nw, nh) = match field {
                "ole_width" => (v, follow(h, w, v)),
                "ole_height" => (follow(w, h, v), v),
                "ole_scale_width" => {
                    let nw = base.0 * v / 100.0;
                    (nw, follow(h, w, nw))
                }
                _ => {
                    let nh = base.1 * v / 100.0;
                    (follow(w, h, nh), nh)
                }
            };
            ole2frame::set_size(ole, nw, nh);
            let base = state.base.unwrap_or(if field.starts_with("ole_scale") {
                (w, h)
            } else {
                (nw, nh)
            });
            app.tabs[i].ole_frames.insert(
                handle.value(),
                FrameState {
                    base: Some(base),
                    ..state
                },
            );
        });
    }

    /// The Lock aspect row: kept with the open drawing, as the reference keeps it.
    pub(in crate::app) fn set_ole_lock_aspect(&mut self, i: usize, value: &str) {
        let on = value == crate::t!("Yes").as_ref() || value.eq_ignore_ascii_case("yes");
        for handle in self.property_target_handles(i) {
            if matches!(
                self.tabs[i].scene.session.document.get_entity(handle),
                Some(EntityType::Ole2Frame(_))
            ) {
                self.tabs[i]
                    .ole_frames
                    .entry(handle.value())
                    .or_default()
                    .lock_aspect = on;
            }
        }
        self.refresh_properties();
    }

    /// The scale and lock rows the open drawing keeps for an OLE object.
    pub(in crate::app) fn fill_ole_rows(
        &self,
        i: usize,
        handle: Handle,
        ole: &document::entities::Ole2Frame,
        sections: &mut [crate::scene::model::object::PropSection],
    ) {
        use crate::scene::model::object::PropValue;
        let state = self.tabs[i]
            .ole_frames
            .get(&handle.value())
            .copied()
            .unwrap_or_default();
        let (_, w, h) = ole2frame::frame_box(ole);
        let scale = |size: f64, base: Option<f64>| match base {
            Some(base) if base > 0.0 => {
                crate::entities::underlay::plain_number(size / base * 100.0)
            }
            _ => "0".to_string(),
        };
        for prop in sections.iter_mut().flat_map(|s| s.props.iter_mut()) {
            match prop.field {
                "ole_scale_width" => {
                    prop.value = PropValue::EditText(scale(w, state.base.map(|b| b.0)))
                }
                "ole_scale_height" => {
                    prop.value = PropValue::EditText(scale(h, state.base.map(|b| b.1)))
                }
                "ole_lock_aspect" => {
                    if let PropValue::Choice { selected, .. } = &mut prop.value {
                        *selected = if state.lock_aspect {
                            crate::t!("Yes")
                        } else {
                            crate::t!("No")
                        }
                        .into_owned();
                    }
                }
                _ => {}
            }
        }
    }
}

/// MSOLESCALE of the drawing (1 when not set).
fn ms_ole_scale(document: &document::Document) -> f64 {
    crate::io::drawing_variable(document, "MSOLESCALE")
        .and_then(|value| value.trim().parse::<f64>().ok())
        .unwrap_or(1.0)
}

inventory::submit!(crate::command::CommandRegistration {
    names: &[
        "INSERTOBJ",
        "OLELINKS",
        "OLEHIDE",
        "OLEQUALITY",
        "OLESTARTUP",
        "OLEFRAME",
        "MSOLESCALE"
    ]
});

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 260,
    dispatch: |app, cmd, i| app.dispatch_ole(cmd, i),
});
