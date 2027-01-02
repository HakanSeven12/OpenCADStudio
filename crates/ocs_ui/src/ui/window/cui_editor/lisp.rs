//! The LISP page: per customization file its LISP files, with the commands
//! each defines; the same commands as a group of the Command List; and the
//! question before LISP files that came with a customization file may run.

use std::collections::{BTreeMap, BTreeSet};

use iced::widget::{column, container, text};
use iced::{Element, Length};

use super::look;
use super::props::{prop_head, prop_note, prop_row, read_only, Prop};
use super::tree_search::fits;
use super::{msg, tree, Ctx, Msg, TreeTarget};
use crate::ui::cui::lisp::{self, Listed, Read, Source, Trust};
use crate::ui::message::Message;
use crate::ui::ribbon::plugin_tools::{PluginBox, PluginTool};
use crate::ui::style::panel_look as pl;

/// What is known of the LISP files of the customization in effect and of
/// the window's working copy. Read off the UI thread, once per change.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub read: BTreeMap<Source, Read>,
    /// What may run.
    pub trust: Trust,
    /// Added in the window by the user: allowed once applied.
    pub own: BTreeSet<String>,
    /// Taken off a list in the window: not allowed any more once applied.
    pub gone: BTreeSet<String>,
    /// Those in effect and switched on.
    pub applied: BTreeSet<Source>,
    /// Commands of LISP files that OCS has one of too.
    pub ours: BTreeSet<String>,
    /// Files APPLOAD loads in every drawing already.
    pub startup: BTreeSet<String>,
    /// The commands of each file, for the Command List.
    pub boxes: Vec<PluginBox>,
    /// The question that waits for an answer: files of one customization
    /// file.
    pub asking: Vec<Asked>,
}

/// A LISP file that is asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub source: Source,
    pub path: String,
    pub print: String,
    pub commands: Vec<String>,
    /// It was allowed before, with other contents.
    pub changed: bool,
}

/// What happens on the page.
#[derive(Clone, Debug)]
pub enum LispEdit {
    Select(TreeTarget),
    /// Ask for LISP files for the user's file (`None`) or the partial file
    /// of that group, and add those picked.
    Add(Option<String>),
    Added(Option<String>, Vec<String>),
    Load(Source, bool),
    Remove(Source),
    /// One place up (`true`) or down: the files load from the top down.
    Move(Source, bool),
    ShowInFolder(Source),
    /// Ask whether the file may run.
    Allow(Source),
}

fn edit(edit: LispEdit) -> Msg {
    Msg::Lisp(edit)
}

impl View {
    /// Where the file of `source` was found.
    pub fn path(&self, source: &Source) -> Option<&str> {
        self.read.get(source)?.path.as_deref()
    }

    /// Whether the file of `source`, found, may run.
    pub fn allows(&self, source: &Source) -> bool {
        self.read.get(source).is_some_and(|read| {
            read.path
                .as_deref()
                .is_some_and(|path| self.own.contains(path) || self.trust.allows(path, &read.print))
        })
    }

    /// The question about the file of `source`.
    pub fn asked(&self, source: &Source) -> Option<Asked> {
        let read = self.read.get(source)?;
        let path = read.path.clone()?;
        Some(Asked {
            source: source.clone(),
            changed: self.trust.knows(&path),
            path,
            print: read.print.clone(),
            commands: read.commands.clone(),
        })
    }
}

/// The name a LISP file is shown by.
pub fn label(source: &Source) -> String {
    match &source.listed {
        Listed::File(path) => lisp::name_of(path).to_string(),
        Listed::Mnl(cui) => {
            let name = lisp::name_of(cui);
            let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
            format!("{stem}.mnl")
        }
    }
}

fn macro_of(name: &str) -> String {
    format!("^C^C{name}")
}

/// The commands of the LISP files of `cui` that load, a toolbox per file.
pub fn boxes(cui: &crate::ui::cui::merge::Cui, read: &BTreeMap<Source, Read>) -> Vec<PluginBox> {
    lisp::sources(cui)
        .into_iter()
        .filter(|(_, load, _)| *load)
        .filter_map(|(source, ..)| {
            let commands = &read.get(&source)?.commands;
            let mut tools = PluginBox::new(label(&source));
            tools.tools = commands
                .iter()
                .map(|name| PluginTool {
                    title: name.clone(),
                    command: macro_of(name),
                })
                .collect();
            (!tools.tools.is_empty()).then_some(tools)
        })
        .collect()
}

fn fold_key(source: &Source) -> String {
    let group = source.group.as_deref().unwrap_or_default();
    tree::fold_key(&format!("lisp:{group}:{}", label(source)))
}

/// Whether the search keeps a LISP file of `group`, by its name or that of
/// a command in it.
pub(super) fn finds(ctx: &Ctx<'_>, group: Option<&str>, needle: &str) -> bool {
    lisp::sources(ctx.loaded).iter().any(|(source, ..)| {
        let read = ctx.lisp.read.get(source);
        let found = read.is_some_and(|read| read.path.is_some());
        let commands = read.map_or(&[][..], |read| &read.commands);
        source.group.as_deref() == group
            && (found || !matches!(source.listed, Listed::Mnl(_)))
            && (fits(needle, &label(source)) || commands.iter().any(|name| fits(needle, name)))
    })
}

/// The LISP files of the user's file (`None`) or partial file `group`, and
/// their commands.
pub(super) fn tree_rows<'a>(
    ctx: &Ctx<'a>,
    group: Option<&str>,
    rows: &mut Vec<Element<'a, Message>>,
) {
    let needle = super::tree_search::needle(ctx);
    for (source, load, _) in lisp::sources(ctx.loaded) {
        if source.group.as_deref() != group {
            continue;
        }
        let read = ctx.lisp.read.get(&source);
        let found = read.is_some_and(|read| read.path.is_some());
        // Most files come without one.
        if matches!(source.listed, Listed::Mnl(_)) && !found {
            continue;
        }
        let commands = read.map_or(&[][..], |read| &read.commands);
        // Of a file not found by its own name only the commands that are.
        let named = fits(&needle, &label(&source));
        let kept = |name: &&String| named || fits(&needle, name);
        if !named && !commands.iter().any(|name| kept(&name)) {
            continue;
        }
        let key = fold_key(&source);
        let open = !ctx.state.folded.contains(&key);
        let target = TreeTarget::LispFile(source.clone());
        let row = ctx
            .row(label(&source))
            .depth(ctx.indent(2))
            .icon(pl::ui_icon(pl::art::LISP, 16.0, pl::MUTED()))
            .muted(!load || !found)
            .selected(ctx.state.lisp_pick.as_ref() == Some(&target))
            .active(ctx.active)
            .on_press(msg(edit(LispEdit::Select(target.clone()))))
            .menu(ctx.row_menu(target));
        let row = if commands.is_empty() {
            row.caret_room()
        } else {
            row.fold(open, msg(Msg::FoldTree(key)))
        };
        rows.push(row.view());
        for name in commands.iter().filter(|_| open || !named).filter(kept) {
            let target = TreeTarget::LispCommand(source.clone(), name.clone());
            rows.push(
                ctx.row(name.clone())
                    .depth(ctx.indent(3))
                    .caret_room()
                    .muted(!load)
                    .selected(ctx.state.lisp_pick.as_ref() == Some(&target))
                    .active(ctx.active)
                    .on_press(msg(edit(LispEdit::Select(target))))
                    .view(),
            );
        }
    }
}

/// The state of a LISP file, whether it is one to look at, and whether it
/// can be allowed.
fn status(ctx: &Ctx<'_>, source: &Source, load: bool) -> (String, bool, bool) {
    let Some(read) = ctx.lisp.read.get(source) else {
        return (crate::tr!("cui", "lisp-reading"), false, false);
    };
    let Some(path) = read.path.as_deref() else {
        return (crate::tr!("cui", "lisp-not-found"), true, false);
    };
    if !load {
        return (crate::tr!("cui", "lisp-off"), false, false);
    }
    if !ctx.lisp.allows(source) {
        let words = if ctx.lisp.trust.knows(path) {
            crate::tr!("cui", "lisp-changed")
        } else {
            crate::tr!("cui", "lisp-not-allowed")
        };
        return (words, true, true);
    }
    if !ctx.lisp_plugin {
        return (crate::tr!("cui", "lisp-plugin-missing"), true, false);
    }
    if !ctx.lisp.applied.contains(source) {
        return (crate::tr!("cui", "lisp-after-apply"), false, false);
    }
    let here = |name: &String| ctx.lisp_commands.contains(name);
    let words = if !read.commands.is_empty() && read.commands.iter().all(here) {
        crate::tr!("cui", "lisp-loaded")
    } else {
        crate::tr!("cui", "lisp-loads")
    };
    (words, false, false)
}

/// The picked LISP file's or command's properties.
pub(super) fn props<'a>(ctx: &Ctx<'a>) -> Vec<Prop<'a>> {
    let mut out = Vec::new();
    if !ctx.lisp_plugin {
        out.push(prop_note(crate::tr!("cui", "lisp-no-plugin"), true));
        out.push(prop_row(
            crate::tr!("modal", "plugin-manager"),
            look::button(
                crate::tr!("cui", "lisp-open-plugins"),
                Message::Plugin(crate::ui::messages::PluginMsg::ManagerOpen),
            ),
        ));
    }
    let sources = lisp::sources(ctx.loaded);
    let loads = |source: &Source| {
        let mut same = sources.iter().filter(|(s, ..)| s == source);
        same.next().map(|(_, load, _)| *load)
    };
    match &ctx.state.lisp_pick {
        Some(TreeTarget::LispFile(source)) if loads(source).is_some() => {
            let load = loads(source).unwrap_or_default();
            file_props(ctx, source, load, &mut out);
        }
        Some(TreeTarget::LispCommand(source, name)) if loads(source).is_some() => {
            out.push(prop_head(crate::tr!("cui", "lisp-command")));
            out.push(read_only(crate::tr!("cui", "prop-name"), name));
            out.push(read_only(crate::tr!("cui", "lisp-file"), &label(source)));
            if ctx.lisp.ours.contains(name) {
                let words = crate::tr!("cui", "lisp-replaces", name = name.clone());
                out.push(prop_note(words, false));
            }
            out.push(super::props::lisp_used_in(ctx, name));
            out.push(prop_note(crate::tr!("cui", "lisp-button"), false));
        }
        _ => {
            out.push(prop_note(crate::tr!("cui", "lisp-hint"), false));
            out.push(prop_note(crate::tr!("cui", "lisp-button"), false));
        }
    }
    out
}

fn file_props<'a>(ctx: &Ctx<'a>, source: &Source, load: bool, out: &mut Vec<Prop<'a>>) {
    let read = ctx.lisp.read.get(source);
    let listed = match &source.listed {
        Listed::File(path) => path.clone(),
        Listed::Mnl(_) => label(source),
    };
    let path = ctx.lisp.path(source).unwrap_or(&listed);
    out.push(prop_head(crate::tr!("cui", "lisp-file")));
    out.push(read_only(crate::tr!("cui", "lisp-path"), path));
    let (words, wrong, can_allow) = status(ctx, source, load);
    let words = look::note(words, wrong);
    let state = if can_allow {
        let ask = msg(edit(LispEdit::Allow(source.clone())));
        column![words, look::button(crate::tr!("cui", "lisp-allow"), ask)]
            .spacing(6)
            .into()
    } else {
        words
    };
    out.push(prop_row(crate::tr!("cui", "lisp-status"), state));
    if matches!(source.listed, Listed::File(_)) {
        let source = source.clone();
        let switch = crate::ui::style::settings::switch(load)
            .on_toggle(move |on| msg(edit(LispEdit::Load(source.clone(), on))));
        out.push(prop_row(crate::tr!("cui", "lisp-load"), switch.into()));
    }
    let commands = read.map_or(&[][..], |read| &read.commands);
    if !commands.is_empty() {
        out.push(read_only(
            crate::tr!("cui", "lisp-commands"),
            &commands.join(", "),
        ));
    }
    let ours: Vec<&str> = commands
        .iter()
        .filter(|name| ctx.lisp.ours.contains(*name))
        .map(String::as_str)
        .collect();
    if !ours.is_empty() {
        let words = crate::tr!("cui", "lisp-replaces", name = ours.join(", "));
        out.push(prop_note(words, false));
    }
    if ctx.lisp.startup.contains(path) {
        out.push(prop_note(crate::tr!("cui", "lisp-startup"), false));
    }
}

/// "Add LISP file…" for the user's file or partial file `into`.
pub(super) fn add_item(into: Option<String>) -> crate::ui::kit::menu::Item {
    let label = format!("{}…", crate::tr!("cui", "add-lisp"));
    crate::ui::kit::menu::Item::new(label, msg(edit(LispEdit::Add(into))))
}

/// Whether the file of `source` has another one above and below it in the
/// list of its customization file.
fn moves(ctx: &Ctx<'_>, source: &Source) -> (bool, bool) {
    let listed = lisp::sources(ctx.loaded);
    let mut same = listed
        .iter()
        .map(|(other, ..)| other)
        .filter(|other| other.group == source.group && matches!(other.listed, Listed::File(_)));
    let above = same.by_ref().take_while(|other| *other != source).count();
    (above > 0, same.next().is_some())
}

/// The right-click menu of a row of the page.
pub(super) fn menu_items(
    ctx: &Ctx<'_>,
    target: &TreeTarget,
) -> Option<Vec<crate::ui::kit::menu::Item>> {
    use crate::ui::kit::menu::Item;
    match target {
        TreeTarget::LispFile(source) => {
            let mut out = Vec::new();
            if ctx.lisp.path(source).is_some() {
                let show = msg(edit(LispEdit::ShowInFolder(source.clone())));
                out.push(Item::new(crate::tr!("cui", "show-file"), show));
            }
            if matches!(source.listed, Listed::File(_)) {
                out.push(add_item(source.group.clone()));
                out.push(Item::Separator);
                let (up, down) = moves(ctx, source);
                for (label, up, can) in [
                    (crate::tr!("cui", "move-up"), true, up),
                    (crate::tr!("cui", "move-down"), false, down),
                ] {
                    let step = msg(edit(LispEdit::Move(source.clone(), up)));
                    out.push(Item::new(label, step).enabled(can));
                }
                let remove = msg(edit(LispEdit::Remove(source.clone())));
                out.push(Item::new(crate::tr!("cui", "remove"), remove));
            }
            Some(out)
        }
        _ => None,
    }
}

// ── The question ───────────────────────────────────────────────────────────

/// How high the list of files in the question gets before it scrolls.
const ASK_LIST_H: f32 = 260.0;
const ASK_W: f32 = 520.0;

fn answer(load: bool) -> Message {
    Message::Cui(crate::ui::cui::Msg::LispAnswer(load))
}

/// What the question says: who wants it, and the files with their commands.
fn consent_body<'a>(view: &View) -> Element<'a, Message> {
    let group = view
        .asking
        .first()
        .and_then(|file| file.source.group.clone());
    let group = group.unwrap_or_else(|| crate::tr!("cui", "files-mine"));
    let mut files = column![].spacing(10);
    for file in &view.asking {
        let mut lines = column![
            text(label(&file.source)).size(13),
            look::note(file.path.clone(), false),
        ]
        .spacing(2);
        if !file.commands.is_empty() {
            lines = lines.push(look::note(file.commands.join(", "), false));
        }
        if file.changed {
            lines = lines.push(look::note(crate::tr!("cui", "lisp-changed"), true));
        }
        files = files.push(lines);
    }
    let files = look::scroll(files.width(Length::Fill).padding([10, 12]), pl::thin_bar());
    column![
        text(crate::tr!("cui", "lisp-ask", group = group)).size(13),
        container(files.height(Length::Shrink.max(ASK_LIST_H)))
            .width(Length::Fill)
            .style(pl::card_style),
    ]
    .spacing(12)
    .into()
}

/// Do not load comes first in the row; Load is the main button.
fn consent_buttons<'a>() -> Element<'a, Message> {
    look::footer(vec![
        look::btn(crate::tr!("cui", "lisp-load-files"), answer(true)),
        look::btn(crate::tr!("cui", "lisp-skip"), answer(false)),
    ])
}

/// The question over the Customize window.
pub(super) fn consent_dialog<'a>(view: &View) -> Element<'a, Message> {
    look::popover_help(
        crate::tr!("cui", "lisp-ask-title"),
        answer(false),
        consent_body(view),
        Some(consent_buttons()),
        ASK_W,
    )
}

/// The question in a window of its own.
pub fn consent_window<'a>(view: &View) -> Element<'a, Message> {
    container(column![consent_body(view), consent_buttons()].spacing(16))
        .width(Length::Fixed(ASK_W))
        .padding([16, 18])
        .into()
}
