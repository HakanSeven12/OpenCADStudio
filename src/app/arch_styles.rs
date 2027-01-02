//! STYLEMANAGER and the commands that open it at one kind of style: the styles
//! of architectural objects are made, named, edited and removed, each as one
//! undo step. The style of an object changes in the Properties panel.

use document::Handle;
use iced::Task;

use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::entities::arch::styles::{self, Form, Refused, Uses, KINDS};
use crate::entities::arch::Written;
use crate::ui::window::arch_styles::{ArchStylesMsg, Material, State, StyleRow};

const NAME: &str = "STYLEMANAGER";

fn words(refused: &Refused) -> String {
    match refused {
        Refused::Value { label, text } => format!("{} \"{text}\": {}", crate::t!(*label), crate::t!("Invalid value.")),
        Refused::NoParts => crate::t!("A wall keeps at least one layer.").into_owned(),
        Refused::Write => crate::t!("The style could not be written.").into_owned(),
    }
}

impl OpenCADStudio {
    /// Opens the manager at the kind `command` is for, or at the style of a
    /// selected object.
    fn open_arch_styles(&mut self, i: usize, command: &str) {
        let document = &self.tabs[i].scene.session.document;
        let asked = KINDS.iter().position(|kind| kind.command.eq_ignore_ascii_case(command));
        let of = |handle: &Handle| {
            let style = styles::style_of(document, *handle)?;
            Some((styles::kind_of(document, style)?, style))
        };
        let selected = self.tabs[i].scene.session.selection_set.selected.iter().find_map(of);
        let selected = selected.filter(|(kind, _)| asked.is_none_or(|asked| asked == *kind));
        let kind = selected.map(|(kind, _)| kind).or(asked).unwrap_or(0);
        self.dialogs.arch_styles_dialog = Some(State { kind, ..State::default() });
        self.list_arch_styles(selected.map(|(_, style)| style));
        self.active_modal = Some(ModalKind::ArchStyles);
    }

    /// Reads the list and the style `picked` from the drawing again.
    fn list_arch_styles(&mut self, picked: Option<Handle>) {
        let tab = &self.tabs[self.active_tab];
        let document = &tab.scene.session.document;
        let Some(state) = self.dialogs.arch_styles_dialog.as_mut() else { return };
        let uses = Uses::of(document);
        let rows = styles::styles(document, KINDS[state.kind].list);
        state.tab = tab.id;
        state.rows = rows
            .into_iter()
            .map(|(style, name)| StyleRow { style, name, uses: uses.count(style), free: uses.is_free(style) })
            .collect();
        let materials = styles::styles(document, "AEC_MATERIAL_DEFS");
        state.materials = materials.into_iter().map(|(handle, name)| Material { handle, name }).collect();
        let row = picked.and_then(|style| state.rows.iter().find(|row| row.style == style)).or(state.rows.first());
        state.picked = row.map(|row| row.style);
        state.name = row.map(|row| row.name.clone()).unwrap_or_default();
        state.form = state.picked.and_then(|style| styles::form(document, style)).unwrap_or_else(Form::default);
        state.said = None;
    }

    /// A field or button of the manager.
    pub(in crate::app) fn update_arch_styles(&mut self, msg: ArchStylesMsg) -> Task<Message> {
        let i = self.active_tab;
        let id = self.tabs[i].id;
        let Some(state) = self.dialogs.arch_styles_dialog.as_mut() else { return Task::none() };
        if state.tab != id {
            // Another drawing came to the front: its styles show first.
            self.list_arch_styles(None);
            return Task::none();
        }
        let Some(msg) = state.typed(msg) else { return Task::none() };
        let picked = state.picked;
        match msg {
            ArchStylesMsg::Kind(kind) if kind < KINDS.len() => {
                state.kind = kind;
                self.list_arch_styles(None);
            }
            ArchStylesMsg::Pick(style) => self.list_arch_styles(Some(style)),
            ArchStylesMsg::New => self.new_arch_style(i, picked),
            ArchStylesMsg::Delete => {
                let Some(style) = picked else { return Task::none() };
                // Asked again: an undo or a command may have put it to use.
                if Uses::of(&self.tabs[i].scene.session.document).is_free(style) {
                    self.push_undo_snapshot(i, NAME);
                    styles::remove(&mut self.tabs[i].scene.session.document, style);
                    self.tabs[i].dirty = true;
                }
                self.list_arch_styles(None);
            }
            ArchStylesMsg::Purge => {
                let list = KINDS[state.kind].list;
                self.push_undo_snapshot(i, NAME);
                let gone = styles::purge(&mut self.tabs[i].scene.session.document, list);
                self.tabs[i].dirty |= gone > 0;
                self.command_line.push_info(&crate::tf!("{} style(s) removed.", gone));
                self.list_arch_styles(picked);
            }
            ArchStylesMsg::Apply => self.apply_arch_style(i),
            _ => {}
        }
        Task::none()
    }

    /// A copy of the picked style, or the first one of its kind.
    fn new_arch_style(&mut self, i: usize, picked: Option<Handle>) {
        let Some(list) = self.dialogs.arch_styles_dialog.as_ref().map(|state| KINDS[state.kind].list) else { return };
        self.push_undo_snapshot(i, NAME);
        let document = &mut self.tabs[i].scene.session.document;
        let made = match picked {
            Some(style) => {
                let base = self.dialogs.arch_styles_dialog.as_ref().map(|state| state.name.clone()).unwrap_or_default();
                let name = styles::free_name(document, style, &base);
                styles::duplicate(document, style, &name)
            }
            None => {
                let metre = 1.0 / crate::entities::civil::metres_per_unit(document);
                styles::first(document, list, metre)
            }
        };
        self.tabs[i].dirty |= made.is_some();
        self.list_arch_styles(made.or(picked));
        if made.is_none() {
            self.refuse_arch_style(words(&Refused::Write));
        }
    }

    fn refuse_arch_style(&mut self, why: String) {
        self.command_line.push_error(&why);
        if let Some(state) = self.dialogs.arch_styles_dialog.as_mut() {
            state.said = Some(why);
        }
    }

    /// Writes the name and the values of the picked style.
    fn apply_arch_style(&mut self, i: usize) {
        let Some(state) = self.dialogs.arch_styles_dialog.as_ref() else { return };
        let (Some(style), form) = (state.picked, state.form.clone()) else { return };
        // A name from another program stays, whatever is in it.
        let kept = state.rows.iter().find(|row| row.style == style && row.name == state.name);
        let name = match kept {
            Some(row) => row.name.clone(),
            None => match crate::app::symbol_names::validated_symbol_name(&state.name, "a style name") {
                Ok(name) => name,
                Err(why) => return self.refuse_arch_style(why),
            },
        };
        let twin = state.rows.iter().any(|row| row.style != style && row.name.eq_ignore_ascii_case(&name));
        if twin {
            return self.refuse_arch_style(crate::tf!("{} already exists.", name).into_owned());
        }
        self.push_undo_snapshot(i, NAME);
        let document = &mut self.tabs[i].scene.session.document;
        match styles::set_form(document, style, &form) {
            Ok(written) => {
                styles::rename(document, style, &name);
                self.arch_styles_written(i, &written);
                self.list_arch_styles(Some(style));
            }
            Err(refused) => self.refuse_arch_style(words(&refused)),
        }
    }

    fn arch_styles_written(&mut self, i: usize, written: &Written) {
        let changes: Vec<_> = written.changed().map(|handle| (handle, crate::scene::ChangeKind::Modified)).collect();
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_entities(&changes);
        self.refresh_properties();
    }

    /// The Style row of the Properties panel for architectural objects.
    pub(in crate::app) fn write_arch_style(&mut self, name: &str) -> Task<Message> {
        let i = self.active_tab;
        let handles = self.property_target_handles(i);
        self.push_undo_snapshot(i, "PROPERTIES");
        let (took, written) = styles::set_style(&mut self.tabs[i].scene.session.document, &handles, name);
        if !took.is_empty() {
            self.arch_styles_written(i, &written);
        }
        Task::none()
    }
}

fn is_ours(command: &str) -> bool {
    command.eq_ignore_ascii_case(NAME) || KINDS.iter().any(|kind| kind.command.eq_ignore_ascii_case(command))
}

fn start(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.open_arch_styles(i, command_text.trim());
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |command| is_ours(command.trim()),
    start,
});

inventory::submit!(crate::command::CommandRegistration {
    names: &[
        NAME,
        "WALLSTYLE",
        "DOORSTYLE",
        "WINDOWSTYLE",
        "DOORWINASSEMBLYSTYLE",
        "CURTAINWALLSTYLE",
        "CURTAINWALLUNITSTYLE",
        "SLABSTYLE",
        "ROOFSLABSTYLE",
        "STAIRSTYLE",
        "RAILINGSTYLE",
        "SPACESTYLE",
        "ZONESTYLE",
        "MEMBERSTYLE",
        "MASSELEMENTSTYLE",
        "2DSECTIONSTYLE",
        "MATERIALDEFINE",
    ]
});

#[cfg(test)]
#[path = "arch_styles_tests.rs"]
mod tests;
