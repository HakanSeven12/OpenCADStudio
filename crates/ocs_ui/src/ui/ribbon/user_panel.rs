//! The user's own ribbon panels ([`crate::ui::cui::ribbon`]) on the ribbon.
//!
//! A panel is turned into the ribbon's own items ([`RibbonItem`]), drawn by
//! the same widgets as the panels that come with OCS: buttons, split
//! buttons with their lists, lists, the title strip, the slide-out and its
//! footer. What the shipped panels have no form for is laid out here: rows
//! above one another, sub-panels, separators, and the slide-out's rows.
//!
//! The ribbon's items want `'static` text. Each distinct text is kept once
//! for the whole run (`Ribbon::name`): drawing a panel again, or applying
//! it again, keeps nothing new.

use iced::widget::{column, container, row, Space};
use iced::{Element, Length, Padding, Theme};

use super::collapse::{Level, Panel};
use super::draw_panel::{self, FooterParts, SlideLook};
use super::widgets::{self, RenderCtx, LARGE_H, ROW_GAP, ROW_H, SMALL_W};
use super::{dropdown_backdrop, position_ribbon_dropdown, Ribbon, Strip};
use crate::modules::{IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};
use crate::ui::cui::ribbon::{
    ButtonStyle, PanelItem, PanelRow, RibbonPanelDef, RowPath, SplitBehavior, SplitDef,
};
use crate::ui::cui::{tool_title, ControlKind, Tool};
use crate::ui::message::Message;
use crate::ui::messages::PanelsMsg;
use crate::ui::style::{chrome, ribbon_metrics as metrics};
use crate::ui::wrap_bar::{recent_bounds, PosReport};
use ocs_plugin_api::ribbon::FOLLOW_CHOSEN;

/// The slide-out of a panel: `uslide:<scope>/<panel>`.
pub(super) const SLIDE: &str = "uslide:";

/// A ribbon list on a panel of the user's that holds the list's id as a
/// command: `ulist:<scope>/<panel>/<id>`.
const COPY: &str = "ulist:";

/// The id of the list `id` is a copy of; `id` itself when it is none.
pub(super) fn list_source(id: &str) -> &str {
    id.strip_prefix(COPY)
        .and_then(|rest| rest.splitn(3, '/').nth(2))
        .unwrap_or(id)
}

/// Width of a list in a panel row.
const CONTROL_W: f32 = 160.0;
/// Width of the layer list in a panel row.
const LAYER_CONTROL_W: f32 = metrics::LAYER_LIST_W;

/// The id of the module of the user's tab `alias`.
pub fn tab_module_id(alias: &str) -> String {
    format!("user:{alias}")
}

/// The command a macro starts: `^C^C_LINE 0,0` gives `LINE`.
pub fn command_verb(command: &str) -> &str {
    run_line(command)
        .trim_start_matches(['_', '.', '\''])
        .split([' ', '\t', '\n', ';', '\\'])
        .find(|word| !word.is_empty())
        .unwrap_or("")
}

/// The command line a tool runs: its macro without the leading `^C^C`
/// (starting a command cancels the running one anyway).
pub(super) fn run_line(command: &str) -> &str {
    crate::ui::cui::xml::plain_line(command)
}

/// A tool's shown name, translated.
pub fn tool_label(tool: &Tool) -> String {
    crate::t!(&tool_title(tool)).replace('\n', " ")
}

/// A tool's own picture, if it names one: the large one (else the small)
/// for a `large` button.
fn own_icon(tool: &Tool, large: bool) -> Option<&'static [u8]> {
    let image = if large {
        tool.large.as_ref().or(tool.small.as_ref())
    } else {
        tool.small.as_ref()
    };
    image.and_then(crate::ui::cui::Image::picture)
}

/// One thing of a panel row, as the ribbon draws it.
#[derive(Clone)]
pub(super) enum Part {
    /// A ribbon item; `large` while it takes the panel's height.
    Item {
        item: RibbonItem,
        large: bool,
    },
    /// A button in the large style with its name beside the picture: a
    /// large picture, the name to its right.
    Wide(ToolDef),
    Control(ControlKind, crate::ui::cui::ribbon::ControlWidth),
    /// Its rows, and whether they sit at the top (off: centred).
    SubPanel(Vec<Vec<Part>>, bool),
    Separator,
    /// An empty gap.
    Spacer,
}

/// One of the user's panels, ready for the ribbon.
#[derive(Clone)]
pub(super) struct Built {
    pub alias: String,
    /// Its panel key on its tab, which pins and the slide-out state use.
    pub key: &'static str,
    /// Its items, for what looks a panel's items up (dropdown lists, key
    /// tips, search, the tab a running tool is on).
    pub group: RibbonGroup,
    /// The rows always shown, and those of the slide-out.
    pub main: Vec<Vec<Part>>,
    pub slide: Vec<Vec<Part>>,
    /// The headings above the slide-out's rows, empty where a row has none.
    pub slide_titles: Vec<&'static str>,
    /// The slide-out's dropdown id, when it has one.
    pub slide_id: Option<&'static str>,
    /// The launcher: its command and its key tip anchor.
    pub launcher: Option<(&'static str, &'static str)>,
    /// What the customization file keeps the key tips of the slide-out's
    /// tools and of the launcher under.
    pub slide_scope: &'static str,
    pub launcher_code: &'static str,
}

impl Built {
    /// Whether its slide-out shows headings: it has several rows, one of
    /// them with a heading.
    fn has_headings(&self) -> bool {
        self.slide.len() > 1 && self.slide_titles.iter().any(|title| !title.is_empty())
    }
}

impl Ribbon {
    /// `text` as `'static`, kept once for the whole run.
    pub(super) fn name(&self, text: &str) -> &'static str {
        if let Some(name) = self.user_names.borrow().get(text) {
            return name;
        }
        let name: &'static str = Box::leak(text.to_string().into_boxed_str());
        self.user_names.borrow_mut().insert(text.to_string(), name);
        name
    }

    /// The picture a tool of the user's shows: its own, else its command's
    /// (a shipped one, or that of a loaded plugin), else the placeholder.
    fn icon_of(tool: &Tool, large: bool) -> IconKind {
        let verb = command_verb(&tool.command);
        let bytes = own_icon(tool, large)
            .or_else(|| crate::ui::command_table::command_icon(verb))
            // A command a file calls something else, or wraps in a test.
            .or_else(|| crate::ui::cui::command_icon(&tool.command));
        IconKind::Svg(bytes.unwrap_or_else(crate::ui::toolbars::button::placeholder_icon))
    }

    fn tool_def(&self, tool: &Tool, large: bool, label: bool) -> ToolDef {
        let line = run_line(&tool.command);
        let id = match &tool.toggle {
            Some(state) => self.toggle_id(state, line),
            None => self.name(line),
        };
        // One OCS has no name for is grey as long as nothing runs it: a
        // command of a plugin that is not loaded.
        let known = tool.toggle.is_some()
            || crate::ui::cui::main_cui().command(&tool.cmd).is_some()
            || crate::ui::command_table::command_name(line).is_some()
            || crate::ui::command_table::command_name(command_verb(line)).is_some();
        widgets::watch_tool(id, !known);
        ToolDef {
            id,
            label: if label {
                self.name(&tool_title(tool))
            } else {
                ""
            },
            icon: Self::icon_of(tool, large),
            // The macro as it is: the runner reads its cancels and pauses.
            event: ModuleEvent::Command(tool.command.trim().to_string()),
        }
    }

    fn split_item(&self, scope: &str, alias: &str, split: &SplitDef) -> RibbonItem {
        let id = self.name(&format!("usplit:{scope}/{alias}/{}", split.id));
        let large = matches!(
            split.style,
            ButtonStyle::LargeVertical
                | ButtonStyle::LargeWithoutText
                | ButtonStyle::LargeHorizontal
        );
        let items: Vec<(&'static str, &'static str, IconKind)> = split
            .tools
            .iter()
            .map(|tool| {
                (
                    self.name(crate::ui::cui::xml::button_line(&tool.command)),
                    self.name(&tool_title(tool)),
                    Self::icon_of(tool, large),
                )
            })
            .collect();
        let first = items.first().map_or("", |(command, _, _)| *command);
        // A list whose face stays has a picture of its own when it names one.
        let own = split
            .image
            .as_ref()
            .filter(|_| !split.behavior.follows())
            .and_then(crate::ui::cui::Image::picture)
            .map(IconKind::Svg);
        let icon = own
            .or_else(|| items.first().map(|(_, _, icon)| *icon))
            .unwrap_or_else(|| IconKind::Svg(crate::ui::toolbars::button::placeholder_icon()));
        // Without a text of its own a small face names the tool picked, as a
        // large one does (see [`FOLLOW_CHOSEN`]).
        let names_pick = split.behavior.names_pick() && split.style == ButtonStyle::SmallWithText;
        let text = if names_pick {
            ""
        } else if split.title.trim().is_empty() {
            items.first().map_or("", |(_, label, _)| *label)
        } else {
            self.name(&split.title)
        };
        if !split.behavior.follows() {
            self.no_follow.borrow_mut().insert(id);
        }
        self.keep_breaks(id, &split.breaks);
        self.list_ids.borrow_mut().insert(id, self.name(&split.id));
        match split.style {
            ButtonStyle::SmallWithoutText => RibbonItem::Dropdown {
                id,
                icon,
                items,
                default: if split.behavior.opens_list() {
                    ""
                } else {
                    first
                },
            },
            ButtonStyle::SmallWithText => RibbonItem::LabeledDropdown {
                id,
                label: text,
                icon,
                items,
                // No default: the face opens the list and keeps its picture.
                default: if split.behavior == SplitBehavior::NoFollow || split.behavior.opens_list()
                {
                    ""
                } else {
                    first
                },
            },
            _ => RibbonItem::LargeDropdown {
                id,
                label: match (split.style, split.behavior) {
                    (ButtonStyle::LargeWithoutText, _) => "",
                    (_, behavior) if behavior.names_pick() => FOLLOW_CHOSEN,
                    _ => text,
                },
                icon,
                items,
                default: if split.behavior.opens_list() {
                    ""
                } else {
                    first
                },
            },
        }
    }

    /// The ribbon list `command` names (a plugin's `ID`, or a shipped one)
    /// in button style `style`: the whole list, on a panel that holds its
    /// id as a command. `None` when no tab has such a list, or the line is
    /// a command itself, as `CIRCLE` is beside its list.
    fn list_copy(
        &self,
        scope: &str,
        alias: &str,
        command: &str,
        style: ButtonStyle,
    ) -> Option<RibbonItem> {
        let line = run_line(command);
        if crate::ui::runnable::is_command(line) {
            return None;
        }
        let (source, name, items, default) = self.ribbon_dropdown(line)?;
        let (_, (_, icon)) = super::locate::list_face(self.list_item(line)?)?;
        let id = self.name(&format!("{COPY}{scope}/{alias}/{line}"));
        let follows = !self.no_follow.borrow().contains(source);
        if !follows {
            self.no_follow.borrow_mut().insert(id);
        }
        let breaks = self.breaks_of(source);
        self.keep_breaks(id, &breaks);
        let of = self.list_name_in_cui(source);
        self.list_ids.borrow_mut().insert(id, self.name(of));
        let items = items.to_vec();
        Some(match style {
            ButtonStyle::SmallWithoutText => RibbonItem::Dropdown {
                id,
                icon,
                items,
                default,
            },
            ButtonStyle::SmallWithText => RibbonItem::LabeledDropdown {
                id,
                label: name,
                icon,
                items,
                default,
            },
            _ => RibbonItem::LargeDropdown {
                id,
                label: if style == ButtonStyle::LargeWithoutText {
                    ""
                } else {
                    name
                },
                icon,
                items,
                default,
            },
        })
    }

    /// The split button `item` of a shipped slide-out, as the panels have it.
    pub(super) fn slide_out_split<'a>(&self, item: &RibbonItem) -> Element<'a, Message> {
        let open = self
            .slide_list
            .clone()
            .or_else(|| self.open_dropdown.clone());
        widgets::render_natural_item(
            &self.with_pick(item),
            self.lit_tool(),
            &open,
            &self.last_cmd,
            self.toggle_state(false),
        )
    }

    /// `item` as its face shows now: a list that takes the look of the tool
    /// picked from it has that tool's picture and, without a text of its
    /// own, its name; the first tool's until one is picked.
    fn with_pick(&self, item: &RibbonItem) -> RibbonItem {
        let mut item = item.clone();
        if let RibbonItem::Dropdown {
            id, icon, items, ..
        }
        | RibbonItem::LabeledDropdown {
            id, icon, items, ..
        }
        | RibbonItem::LargeDropdown {
            id, icon, items, ..
        }
        | RibbonItem::MediumDropdown {
            id, icon, items, ..
        } = &mut item
        {
            if self.no_follow.borrow().contains(*id) {
                return item;
            }
            let picked = self
                .last_cmd
                .get(*id)
                .and_then(|command| items.iter().find(|(of, _, _)| of == command))
                .or_else(|| items.first())
                .copied();
            if let Some((_, name, picture)) = picked {
                *icon = picture;
                if let RibbonItem::LabeledDropdown { label, .. } = &mut item {
                    if label.is_empty() {
                        *label = name;
                    }
                }
            }
        }
        item
    }

    fn parts(&self, scope: &str, alias: &str, rows: &[PanelRow]) -> Vec<Vec<Part>> {
        rows.iter()
            .map(|row| {
                row.items
                    .iter()
                    .filter_map(|item| match item {
                        // An item OCS does not know is left out.
                        PanelItem::Kept(_) => None,
                        item => Some(item),
                    })
                    .map(|item| match item {
                        PanelItem::Button { tool, style } => {
                            let list = self.list_copy(scope, alias, &tool.command, *style);
                            if let Some(item) = list {
                                let large = matches!(item, RibbonItem::LargeDropdown { .. });
                                return Part::Item { item, large };
                            }
                            let (item, large) = match style {
                                ButtonStyle::LargeVertical => {
                                    (RibbonItem::LargeTool(self.tool_def(tool, true, true)), true)
                                }
                                ButtonStyle::LargeWithoutText => (
                                    RibbonItem::LargeTool(self.tool_def(tool, true, false)),
                                    true,
                                ),
                                ButtonStyle::LargeHorizontal => {
                                    return Part::Wide(self.tool_def(tool, true, true));
                                }
                                ButtonStyle::SmallWithText => (
                                    RibbonItem::LabeledTool(self.tool_def(tool, false, true)),
                                    false,
                                ),
                                ButtonStyle::SmallWithoutText => {
                                    (RibbonItem::Tool(self.tool_def(tool, false, true)), false)
                                }
                            };
                            Part::Item { item, large }
                        }
                        PanelItem::Split(split) => {
                            let item = self.split_item(scope, alias, split);
                            let large = matches!(item, RibbonItem::LargeDropdown { .. });
                            Part::Item { item, large }
                        }
                        PanelItem::Control { kind, width, .. } => Part::Control(*kind, *width),
                        PanelItem::SubPanel(rows) => {
                            Part::SubPanel(self.parts(scope, alias, rows), rows.top_justify)
                        }
                        PanelItem::Spacer => Part::Spacer,
                        PanelItem::Separator | PanelItem::Kept(_) => Part::Separator,
                    })
                    .collect()
            })
            .collect()
    }

    /// Panel `def` ready for the ribbon; `scope` keeps the ids of the
    /// Customize window's preview apart from the ribbon's.
    pub(super) fn build_user_panel(
        &self,
        def: &RibbonPanelDef,
        scope: &str,
        module: &str,
    ) -> Built {
        let main = self.parts(scope, &def.alias, def.main_rows());
        let slide = self.parts(scope, &def.alias, def.slideout_rows());
        fn collect(rows: &[Vec<Part>], out: &mut Vec<RibbonItem>) {
            for part in rows.iter().flatten() {
                match part {
                    Part::Item { item, .. } => out.push(item.clone()),
                    Part::Wide(tool) => out.push(RibbonItem::LabeledTool(tool.clone())),
                    Part::SubPanel(rows, _) => collect(rows, out),
                    Part::Control(..) | Part::Separator | Part::Spacer => {}
                }
            }
        }
        let mut tools = Vec::new();
        collect(&main, &mut tools);
        collect(&slide, &mut tools);
        let title = if def.title.trim().is_empty() {
            &def.alias
        } else {
            &def.title
        };
        Built {
            alias: def.alias.clone(),
            key: self.name(&super::extras::panel_key(module, title)),
            group: RibbonGroup {
                title: self.name(title),
                tools,
            },
            // A slide-out of empty rows shows no arrow.
            slide_id: slide
                .iter()
                .any(|row| !row.is_empty())
                .then(|| self.name(&format!("{SLIDE}{scope}/{}", def.alias))),
            launcher: def.launcher.as_deref().map(|command| {
                (
                    self.name(crate::ui::cui::xml::button_line(command)),
                    self.name(&format!("ulaunch:{scope}/{}", def.alias)),
                )
            }),
            slide_scope: self.name(&def.slide_id),
            launcher_code: self.name(&def.launcher_anchor),
            main,
            slide,
            slide_titles: def
                .slideout_rows()
                .iter()
                .map(|row| self.name(row.title.trim()))
                .collect(),
        }
    }

    /// The user's panel shown as `title` on tab `module`, if it is one.
    pub(super) fn user_layout(&self, module: &str, title: &str) -> Option<&Built> {
        self.user_built
            .iter()
            .find(|(id, built)| *id == module && built.group.title == title)
            .map(|(_, built)| built)
    }

    /// How the slide-out of `built` shows: open while it, or a list opened
    /// from it, is.
    pub(super) fn user_slide_look(&self, built: &Built) -> SlideLook {
        let Some(slide) = built.slide_id else {
            return SlideLook::Closed;
        };
        if self.layout.pinned_slideouts.contains(built.key) {
            return SlideLook::Pinned;
        }
        match self.open_dropdown.as_deref() {
            Some(open) if open == slide || slide_holds(built, open) => SlideLook::Open,
            _ => SlideLook::Closed,
        }
    }

    /// The panel key of the user's slide-out `open` is, or that a list
    /// opened from it belongs to.
    pub(super) fn user_slide_key(&self, open: &str) -> Option<&'static str> {
        self.user_built
            .iter()
            .find(|(_, built)| built.slide_id == Some(open) || slide_holds(built, open))
            .map(|(_, built)| built.key)
    }

    /// `rows` laid out: rows above one another, each item drawn by the
    /// ribbon's own widgets; `compact` draws large items small. With a
    /// `pick` (a preview), each item is a target to pick, its rows counted
    /// from the panel's row `first`.
    fn user_rows<'a>(
        &'a self,
        rows: &[Vec<Part>],
        ctx: &RenderCtx<'_>,
        compact: bool,
        pick: Option<(&PanelPick<'_>, usize)>,
    ) -> Element<'a, Message> {
        if rows.iter().all(Vec::is_empty) {
            return Space::new().width(SMALL_W).height(ROW_H).into();
        }
        column(rows.iter().enumerate().map(|(index, parts)| {
            let pick = pick.map(|(pick, first)| (pick, vec![first + index]));
            self.user_row(parts, ctx, compact, 0, pick)
        }))
        .spacing(ROW_GAP)
        .into()
    }

    /// The rows of `built`'s slide-out, each under its heading when there are
    /// several, as the slide-outs of the ribbon's own panels. The lines after
    /// the headings go to the end of `width`: the box, or the widest row.
    fn slide_rows<'a>(
        &'a self,
        built: &Built,
        ctx: &RenderCtx<'_>,
        pick: Option<(&PanelPick<'_>, usize)>,
        width: Length,
    ) -> Element<'a, Message> {
        if !built.has_headings() {
            return self.user_rows(&built.slide, ctx, false, pick);
        }
        let mut rows = column![].spacing(ROW_GAP);
        for (index, (parts, title)) in built.slide.iter().zip(&built.slide_titles).enumerate() {
            if !title.is_empty() {
                rows = rows.push(draw_panel::group_label(title));
            }
            let pick = pick.map(|(pick, first)| (pick, vec![first + index]));
            rows = rows.push(self.user_row(parts, ctx, false, 0, pick));
        }
        rows.width(width).into()
    }

    /// One row of `parts`; with a `pick`, the row's path in the panel.
    fn user_row<'a>(
        &'a self,
        parts: &[Part],
        ctx: &RenderCtx<'_>,
        compact: bool,
        depth: usize,
        pick: Option<(&PanelPick<'_>, RowPath)>,
    ) -> Element<'a, Message> {
        // A sub-panel's `row`th row: its path below item `item`.
        let sub = |item: usize, row: usize| {
            pick.as_ref().map(|(pick, path)| {
                let mut path = path.clone();
                path.extend([item, row]);
                (*pick, path)
            })
        };
        // A line is as high as its row: the panel's height only beside
        // something that takes it.
        let tall = depth == 0
            && parts.iter().any(|part| match part {
                Part::Item { large, .. } => *large && !compact,
                Part::Wide(_) | Part::Control(ControlKind::SwitchWindows, _) => !compact,
                Part::SubPanel(..) => true,
                _ => false,
            });
        let items = parts
            .iter()
            .enumerate()
            .map(|(item, part)| -> Element<'a, Message> {
                let element: Element<'a, Message> = match part {
                    Part::Item { item, large } if *large && !compact && depth == 0 => {
                        widgets::render_large(&self.with_pick(item), ctx)
                    }
                    Part::Item { item, .. } => small_part(&self.with_pick(item), ctx),
                    Part::Wide(tool) if !compact && depth == 0 => {
                        widgets::render_large_horizontal(tool, ctx)
                    }
                    // In a sub-panel a row with its name, in a narrow panel
                    // its icon.
                    Part::Wide(tool) => small_part(&RibbonItem::LabeledTool(tool.clone()), ctx),
                    // The open drawings beside the large buttons are one
                    // too, in a narrow panel an icon; in a sub-panel's row
                    // they are a list.
                    Part::Control(ControlKind::SwitchWindows, _) if depth == 0 => {
                        self.switch_windows_button(compact)
                    }
                    Part::Control(kind, width) => self.user_control(*kind, *width, ctx),
                    // Rows of one icon button each stack as the shipped panels
                    // stack them: all as wide as the widest.
                    Part::SubPanel(rows, true)
                        if rows.iter().all(|parts| {
                            matches!(
                                parts.as_slice(),
                                [Part::Item {
                                    item: RibbonItem::Tool(_) | RibbonItem::Dropdown { .. },
                                    ..
                                }]
                            ) || compact && matches!(parts.as_slice(), [Part::Item { .. }])
                        }) =>
                    {
                        return super::stretch_column::StretchColumn::new(
                            rows.iter()
                                .enumerate()
                                .map(|(row, parts)| {
                                    self.user_row(parts, ctx, compact, depth + 1, sub(item, row))
                                })
                                .collect(),
                            ROW_GAP,
                        )
                        .into();
                    }
                    Part::SubPanel(rows, top) => {
                        let stack = column(rows.iter().enumerate().map(|(row, parts)| {
                            self.user_row(parts, ctx, compact, depth + 1, sub(item, row))
                        }))
                        .spacing(ROW_GAP);
                        return if *top || depth > 0 {
                            stack.into()
                        } else {
                            // Centred in the height of the panel's rows.
                            container(stack)
                                .height(LARGE_H)
                                .align_y(iced::Center)
                                .into()
                        };
                    }
                    Part::Separator => separator(if tall { LARGE_H } else { ROW_H }),
                    Part::Spacer => Space::new().width(metrics::SPACER_W).height(ROW_H).into(),
                };
                // In a preview each item is a target to pick (a sub-panel's
                // items are, not the sub-panel).
                match &pick {
                    Some((pick, path)) => {
                        let part = crate::ui::cui::ribbon::Part::Item(path.clone(), item);
                        let picked = pick.picked == Some(&part);
                        crate::ui::kit::pick_target(element, (pick.on_pick)(part), picked)
                    }
                    None => element,
                }
            });
        row(items).spacing(2).align_y(iced::Top).into()
    }

    /// A control the ribbon's own widgets draw wherever it sits (a ribbon
    /// panel, the Quick Access Toolbar, a toolbar): the text find and
    /// height boxes, the text layer list and the xref fading row, `width`
    /// px across.
    pub fn control_widget(&self, kind: ControlKind, width: f32) -> Option<Element<'_, Message>> {
        Some(match kind {
            ControlKind::XrefFade => super::draw_panel::fade_row(self.xref_fade, "xref"),
            ControlKind::TextFind => container(widgets::text_find_box(&self.text_find))
                .width(width)
                .into(),
            ControlKind::TextHeight => container(widgets::text_height_box(&self.text_height))
                .width(width)
                .into(),
            _ => return None,
        })
    }

    /// Sets the Quick Access Toolbar's lists the app fills from the drawing,
    /// each with whether it is open, before the ribbon is drawn.
    pub fn set_qat_lists(&self, lists: Vec<(crate::ui::toolbars::controls::ListControl, bool)>) {
        *self.qat_lists.borrow_mut() = lists;
    }

    /// List `kind` as the app filled it from the drawing, `width` px across.
    fn app_list(&self, kind: ControlKind, width: f32) -> Element<'_, Message> {
        let (list, open) = self.held_list(kind);
        super::keytips::anchor_with(
            || crate::ui::toolbars::controls::ribbon_app_list_id(kind),
            crate::ui::toolbars::controls::list_control(
                list,
                open,
                width,
                false,
                crate::ui::cui::ButtonSize::Small,
            ),
        )
    }

    /// The open drawings as a button that opens their list: a large one
    /// with its name, or its icon while the panel is `compact`.
    fn switch_windows_button(&self, compact: bool) -> Element<'_, Message> {
        use crate::ui::toolbars::controls::{list_control, list_under, ribbon_app_list_id};
        const KIND: ControlKind = ControlKind::SwitchWindows;
        let (mut list, open) = self.held_list(KIND);
        let icon = crate::ui::icons::builtin_icon("switch_windows")
            .unwrap_or_else(crate::ui::toolbars::button::placeholder_icon);
        let button = if compact {
            list.icon = Some(icon);
            list_control(list, open, SMALL_W, true, crate::ui::cui::ButtonSize::Small)
        } else {
            let head = widgets::render_large_menu(
                &crate::ui::window::cui_editor::control_name(KIND),
                IconKind::Svg(icon),
                open,
                Message::Toolbars(crate::ui::toolbars::Msg::ListToggle(list.id.clone())),
            );
            list_under(head, list, open, CONTROL_W)
        };
        super::keytips::anchor_with(|| ribbon_app_list_id(KIND), button)
    }

    /// List `kind` as the app filled it from the drawing (`set_qat_lists`)
    /// and whether it is open; with none (a preview in Customize), a closed
    /// one.
    fn held_list(&self, kind: ControlKind) -> (crate::ui::toolbars::controls::ListControl, bool) {
        use crate::ui::toolbars::controls::{ribbon_app_list_id, ListControl};
        let id = ribbon_app_list_id(kind);
        let held = self
            .qat_lists
            .borrow()
            .iter()
            .find(|(list, _)| list.id == id)
            .cloned();
        held.unwrap_or_else(|| {
            let name = crate::ui::window::cui_editor::control_name(kind);
            let list = ListControl {
                id,
                shown: name.clone(),
                tip: name,
                enabled: true,
                ..ListControl::default()
            };
            (list, false)
        })
    }

    /// A list in a row: the ribbon's own list, one the app fills from the
    /// drawing (views, UCSs, scales, open drawings), or for another
    /// (workspaces, history) a button running its command.
    fn user_control<'a>(
        &'a self,
        kind: ControlKind,
        width: crate::ui::cui::ribbon::ControlWidth,
        ctx: &RenderCtx<'_>,
    ) -> Element<'a, Message> {
        use crate::ui::toolbars::controls::{ribbon_app_list, ribbon_list};
        // The text editor's lists, the xref fading row and the text layer
        // list are drawn by the widgets that draw them on the shipped tabs.
        let special = match kind {
            ControlKind::TextStyleGallery
            | ControlKind::TextFormatLists
            | ControlKind::TextFormat => Some(
                super::text_editor::control(kind)
                    .unwrap_or_else(|| iced::widget::Space::new().into()),
            ),
            // While a text is edited, its own height.
            ControlKind::TextHeight if super::text_editor::open() => {
                super::text_editor::control(kind)
                    .map(|element| container(element).center_y(Length::Fixed(ROW_H)).into())
            }
            // The lists of the Properties panel's slide-out.
            ControlKind::PlotStyle | ControlKind::Transparency => {
                let list = if kind == ControlKind::PlotStyle {
                    draw_panel::plot_style_list(self)
                } else {
                    draw_panel::transparency_list(self)
                };
                let list = container(list).width(width.clamp(CONTROL_W));
                Some(list.center_y(Length::Fixed(ROW_H)).into())
            }
            kind => self
                .control_widget(kind, width.clamp(CONTROL_W))
                .map(|element| container(element).center_y(Length::Fixed(ROW_H)).into()),
        };
        if let Some(element) = special {
            return element;
        }
        let element = match ribbon_list(kind) {
            Some(list) => {
                let width = width.clamp(if kind == ControlKind::Layer {
                    LAYER_CONTROL_W
                } else {
                    CONTROL_W
                });
                // The annotation layer lists show the layer icon and its
                // colour, as on the shipped tabs.
                let layer = match kind {
                    ControlKind::DimLayer => Some((
                        widgets::DIM_LAYER_COMBO,
                        &self.dim_layer,
                        self.dim_layer_color(),
                        "DIMLAYER",
                    )),
                    ControlKind::MleaderLayer => Some((
                        widgets::MLEADER_LAYER_COMBO,
                        &self.mleader_layer,
                        self.layer_color(&self.mleader_layer),
                        "MLEADERLAYER",
                    )),
                    ControlKind::TextLayer => Some((
                        widgets::TEXT_LAYER_COMBO,
                        &self.text_layer,
                        self.layer_color(&self.text_layer),
                        "TEXTLAYER",
                    )),
                    ControlKind::CenterLayer => Some((
                        widgets::CENTER_LAYER_COMBO,
                        &self.center_layer,
                        self.center_layer_color(),
                        "CENTERLAYER",
                    )),
                    _ => None,
                };
                match layer {
                    Some((id, layer, color, variable)) => container(widgets::layer_combo(
                        id,
                        layer,
                        color,
                        self.dropdown_open(id),
                        widgets::tool_tip_text(
                            &crate::ui::window::cui_editor::control_name(kind),
                            variable,
                        ),
                    ))
                    .width(width)
                    .into(),
                    // Right-clicked, a list offers to go on the toolbar.
                    None => super::ribbon_menu::tool_target(
                        Some(super::QatItem::Builtin(list)),
                        self.toolbar_list(list, "ribbon", width, false),
                    ),
                }
            }
            None if ribbon_app_list(kind).is_some() => self.app_list(kind, width.clamp(CONTROL_W)),
            None => {
                let tool = Tool {
                    title: crate::ui::window::cui_editor::control_name(kind),
                    command: control_command(kind).to_string(),
                    ..Tool::default()
                };
                small_part(
                    &RibbonItem::LabeledTool(self.tool_def(&tool, false, true)),
                    ctx,
                )
            }
        };
        container(element).center_y(Length::Fixed(ROW_H)).into()
    }

    /// The panel `built` (key `key`) with its title strip, as the ribbon
    /// draws a panel; `compact` draws its large buttons small.
    #[allow(clippy::too_many_arguments)]
    fn user_group<'a>(
        &'a self,
        built: &Built,
        key: &str,
        compact: bool,
        strip: Strip,
        look: SlideLook,
        ctx: &RenderCtx<'_>,
        pick: Option<&PanelPick<'_>>,
    ) -> Element<'a, Message> {
        let body = container(self.user_rows(&built.main, ctx, compact, pick.map(|p| (p, 0))))
            .padding(Padding {
                top: metrics::CONTENT_PAD_TOP,
                right: metrics::CONTENT_PAD_SIDE,
                bottom: metrics::CONTENT_PAD_BOTTOM,
                left: metrics::CONTENT_PAD_SIDE,
            })
            .height(metrics::CONTENT_H);
        let strip_h = match strip {
            Strip::Titled => widgets::PANEL_TITLE_H,
            Strip::Thin | Strip::Peek => metrics::THIN_STRIP_H,
            Strip::Bare => 0.0,
        };
        let (title, launcher, press) = if strip_h > 0.0 {
            let title = draw_panel::user_group_title(
                built.group.title,
                built.slide_id,
                built.launcher,
                look,
                strip != Strip::Titled,
            );
            (Some(title.row), title.launcher, title.press)
        } else {
            (None, None, None)
        };
        // In a preview the title strip and its launcher do nothing.
        let (title, launcher, press) = if pick.is_some() {
            (
                title.map(crate::ui::kit::inert),
                launcher.map(crate::ui::kit::inert),
                None,
            )
        } else {
            (title, launcher, press)
        };
        let panel = super::panel_frame::PanelFrame::new(body.into(), strip_h, launcher)
            .title(title)
            .lit(look == SlideLook::Open)
            .on_press(press);
        if matches!(strip, Strip::Peek | Strip::Bare) || built.slide_id.is_none() || pick.is_some()
        {
            return panel.into();
        }
        // While its slide-out is open the panel is lit like it.
        let panel = container(panel).style(move |theme: &Theme| container::Style {
            background: (look == SlideLook::Open)
                .then(|| iced::Background::Color(chrome::open_panel(theme))),
            ..Default::default()
        });
        // Where the pointer is closes an unpinned slide-out, as a shipped
        // panel's.
        let panel = draw_panel::told_of_pointer(panel, built.key, self.follows_pointer());
        PosReport::owned(draw_panel::panel_box_id(key), panel).into()
    }

    /// The tool area's panel for the user's panel `built` on tab `module`,
    /// in its four widths.
    pub(super) fn user_ribbon_panel<'a>(
        &'a self,
        module: &str,
        built: &'a Built,
        state: widgets::ToggleState<'a>,
        style_ctx: widgets::StyleContext<'a>,
    ) -> Panel<'a> {
        let key = super::extras::panel_key(module, built.group.title);
        let strip = if self.layout.show_panel_titles {
            Strip::Titled
        } else {
            Strip::Thin
        };
        let look = self.user_slide_look(built);
        let group = &built.group;
        let row_id = super::row_panel_id(module, group.title);
        Panel::deferred(group.title, move |level| {
            let ctx = self.render_ctx(state, &style_ctx, level != Level::Full);
            let element = match level {
                Level::Full | Level::Compact => self.user_group(
                    built,
                    &key,
                    level == Level::Compact,
                    strip,
                    look,
                    &ctx,
                    None,
                ),
                Level::Collapsed | Level::Tight => super::collapsed_button(
                    group.title,
                    super::first_tool_icon(group),
                    self.layout.show_panel_titles,
                    level == Level::Tight,
                    self.collapsed_open.as_deref() == Some(group.title),
                    self.lit_tool()
                        .as_deref()
                        .is_some_and(|id| super::locate::group_holds(&key, group, id)),
                ),
            };
            PosReport::owned(row_id.clone(), element).into()
        })
        .collapse(self.panel_collapse(module, group.title))
    }

    /// The peek of the user's panel `built`: its panel with the thin strip,
    /// or without one while its slide-out shows under it (`more`).
    pub(super) fn user_peek<'a>(
        &'a self,
        module: &str,
        built: &Built,
        state: widgets::ToggleState<'_>,
        more: bool,
    ) -> Element<'a, Message> {
        let style_ctx = self.style_context();
        let ctx = self.render_ctx(state, &style_ctx, false);
        let key = super::extras::panel_key(module, built.group.title);
        self.user_group(
            built,
            &key,
            false,
            if more { Strip::Bare } else { Strip::Peek },
            SlideLook::Closed,
            &ctx,
            None,
        )
    }

    /// The slide-out of `built` in its peek, under the panel (`width` wide):
    /// its rows and a footer that folds them back.
    pub(super) fn user_peek_slide<'a>(&'a self, built: &Built, width: f32) -> Element<'a, Message> {
        let style_ctx = self.style_context();
        let ctx = self.render_ctx(self.toggle_state(false), &style_ctx, false);
        let width = width.max(rows_width(&built.slide) + 2.0 * metrics::CONTENT_PAD_SIDE);
        let tools = container(self.slide_rows(built, &ctx, None, Length::Fill))
            .padding(metrics::CONTENT_PAD_SIDE)
            .width(iced::Fill);
        let toggle = Message::Panels(PanelsMsg::ToggleRibbonDropdown(
            built.slide_id.unwrap_or_default().to_string(),
        ));
        column![tools, user_footer(built, toggle, false, false)]
            .width(Length::Fixed(width))
            .into()
    }

    fn render_ctx<'c>(
        &'c self,
        state: widgets::ToggleState<'c>,
        style_ctx: &'c widgets::StyleContext<'c>,
        compact: bool,
    ) -> RenderCtx<'c> {
        RenderCtx {
            active_tool: self.lit_tool(),
            open_dd: &self.open_dropdown,
            last_cmd: &self.last_cmd,
            state,
            layer_infos: &self.layer_infos,
            active_layer: &self.active_layer,
            active_color: self.active_color,
            active_linetype: &self.active_linetype,
            active_lineweight: self.active_lineweight,
            style_ctx,
            compact,
        }
    }

    /// A user panel's slide-out `built` (key `key`) `width` wide: its rows
    /// and the footer with the title and launcher, in the shipped frame.
    fn user_slide_frame<'a>(
        &'a self,
        built: &Built,
        width: f32,
        pinned: bool,
        pick: Option<&PanelPick<'_>>,
    ) -> Element<'a, Message> {
        let style_ctx = self.style_context();
        let ctx = self.render_ctx(self.toggle_state(false), &style_ctx, false);
        // Its rows follow the panel's.
        let pick = pick.map(|p| (p, built.main.len()));
        let tools = container(self.slide_rows(built, &ctx, pick, Length::Fill))
            .padding(metrics::CONTENT_PAD_SIDE)
            .width(iced::Fill);
        let footer = user_footer(
            built,
            Message::RibbonSlideOut(draw_panel::SlideOutMsg::Collapse(built.key)),
            self.slide.footer == Some(built.key),
            pinned,
        );
        // In a preview the footer and its launcher do nothing.
        let footer = if pick.is_some() {
            crate::ui::kit::inert(footer)
        } else {
            footer
        };
        draw_panel::slide_frame(tools.into(), footer, width, pinned)
    }

    /// Where the slide-out of `built` shows: under its panel's body, over
    /// its title strip, one hairline wider, or wider still where its rows do
    /// not fit (a panel without its names); `None` while the panel is not on
    /// the row at full or compact size.
    fn user_slide_place(&self, built: &Built) -> Option<(f32, f32, f32)> {
        let body = recent_bounds(&draw_panel::panel_box_id(built.key))?;
        let strip = if self.layout.show_panel_titles {
            metrics::SLIDE_OUT_TOP
        } else {
            metrics::SLIDE_OUT_TOP_THIN
        };
        Some((
            body.x,
            body.y + body.height - strip,
            (body.width + crate::ui::icons::hairline())
                .max(rows_width(&built.slide) + 2.0 * metrics::CONTENT_PAD_SIDE),
        ))
    }

    /// The pinned slide-out of `built`, under its panel.
    pub(super) fn user_pinned_slide<'a>(
        &'a self,
        built: &Built,
        win: (f32, f32),
    ) -> Option<Element<'a, Message>> {
        built.slide_id?;
        let (left, top, width) = self.user_slide_place(built)?;
        let frame = self.user_slide_frame(built, width, true, None);
        Some(position_ribbon_dropdown(
            frame,
            false,
            left.min(win.0 - width).max(0.0),
            top,
        ))
    }

    /// The open slide-out `open_id` of one of the user's panels, or a list
    /// opened from one, over the panel's title strip as a shipped panel's.
    pub(super) fn user_slide_overlay<'a>(
        &'a self,
        open_id: &str,
        win: (f32, f32),
    ) -> Option<Element<'a, Message>> {
        let module = self.modules.get(self.active)?.id();
        let (_, built) = self.user_built.iter().find(|(id, built)| {
            *id == module && (built.slide_id == Some(open_id) || slide_holds(built, open_id))
        })?;
        let mut layers = Vec::new();
        // A pinned slide-out shows on its own layer, one in a peek in it.
        let in_peek = built.slide_id.is_some() && self.peek_slide() == built.slide_id;
        if !in_peek && !self.layout.pinned_slideouts.contains(built.key) {
            let (left, top, width) = self.user_slide_place(built)?;
            let frame = self.user_slide_frame(built, width, false, None);
            layers.push(dropdown_backdrop(position_ribbon_dropdown(
                frame,
                false,
                left.min(win.0 - width).max(0.0),
                top,
            )));
        }
        if built.slide_id != Some(open_id) {
            layers.extend(self.tool_dropdown_list(open_id, win));
        }
        Some(
            iced::widget::stack(layers)
                .width(iced::Fill)
                .height(iced::Fill)
                .into(),
        )
    }

    /// The slide-out rows of panel `def` on their own, framed as the
    /// panel is in [`Ribbon::user_panel_preview`], for a preview that shows
    /// them beside the panel; `None` when it has none. Its items are picked
    /// as the slide-out's rows of the panel.
    pub fn user_slide_preview<'a>(
        &'a self,
        def: &RibbonPanelDef,
        pick: Option<PanelPick<'_>>,
    ) -> Option<Element<'a, Message>> {
        let built = self.build_user_panel(def, "preview", "preview");
        if built.slide.iter().all(Vec::is_empty) {
            return None;
        }
        let style_ctx = self.style_context();
        let ctx = self.render_ctx(self.toggle_state(false), &style_ctx, false);
        let pick = pick.as_ref().map(|p| (p, built.main.len()));
        let rows = container(self.slide_rows(&built, &ctx, pick, Length::Shrink))
            .padding(metrics::CONTENT_PAD_SIDE);
        let framed = container(rows)
            .padding(crate::ui::icons::hairline())
            .style(|theme: &Theme| framed_style(theme, true));
        Some(match pick {
            Some(_) => framed.into(),
            None => crate::ui::kit::inert(framed),
        })
    }

    /// Panel `def` as the Customize window previews it, drawn as the ribbon
    /// draws it, its slide-out open when `slide_open` (and it has one);
    /// standing free, with a shadow of its own when `shadow` (a tab's
    /// panels share the tab's). Nothing in it runs; with a `pick` its
    /// items are targets to pick, the picked one outlined.
    pub fn user_panel_preview<'a>(
        &'a self,
        def: &RibbonPanelDef,
        slide_open: bool,
        shadow: bool,
        pick: Option<PanelPick<'_>>,
    ) -> Element<'a, Message> {
        let pick = pick.as_ref();
        let built = self.build_user_panel(def, "preview", "preview");
        let style_ctx = self.style_context();
        let ctx = self.render_ctx(self.toggle_state(false), &style_ctx, false);
        let key = format!("preview/{}", def.alias);
        let anchor = format!("upreview:{}", def.alias);
        let panel: Element<'a, Message> = if !slide_open || built.slide.is_empty() {
            self.user_group(
                &built,
                &key,
                false,
                Strip::Titled,
                SlideLook::Closed,
                &ctx,
                pick,
            )
        } else {
            // Open: the tools, then the slide-out over the title strip, as
            // wide as the panel was last drawn.
            let width = recent_bounds(&anchor).map_or(200.0, |b| b.width);
            column![
                PosReport::owned(
                    anchor,
                    self.user_group(
                        &built,
                        &key,
                        false,
                        Strip::Bare,
                        SlideLook::Open,
                        &ctx,
                        pick,
                    )
                ),
                self.user_slide_frame(&built, width, false, pick),
            ]
            .into()
        };
        // On the ribbon's tool area: its background, the dividers left and
        // right of a panel, the line under the tab row above it and the one
        // under the area.
        let panel = container(panel)
            .padding(crate::ui::icons::hairline())
            .style(move |theme: &Theme| framed_style(theme, shadow));
        // Picking, its items are inert targets each; else all of it is.
        match pick {
            Some(_) => panel.into(),
            None => crate::ui::kit::inert(panel),
        }
    }
}

/// What a panel preview's items do when picked: the item picked now, and
/// the message a press on an item sends.
pub struct PanelPick<'p> {
    pub picked: Option<&'p crate::ui::cui::ribbon::Part>,
    pub on_pick: &'p dyn Fn(crate::ui::cui::ribbon::Part) -> Message,
}

/// The footer of `built`'s slide-out: its title (a click sends `toggle`) and
/// its launcher.
fn user_footer<'a>(
    built: &Built,
    toggle: Message,
    show_pin: bool,
    pinned: bool,
) -> Element<'a, Message> {
    let parts = FooterParts {
        key: built.key,
        title: crate::ui::toolbars::button::title(built.group.title),
        toggle,
        launcher: built.launcher.map(|(command, anchor)| {
            draw_panel::launcher_button(
                command,
                &command_verb(command).to_ascii_uppercase(),
                anchor,
                draw_panel::FOOTER_H,
            )
        }),
    };
    draw_panel::footer_row(parts, show_pin, pinned)
}

/// Whether the list `open` is a split button in `built`'s slide-out.
fn slide_holds(built: &Built, open: &str) -> bool {
    fn holds(rows: &[Vec<Part>], open: &str) -> bool {
        rows.iter().flatten().any(|part| match part {
            Part::Item { item, .. } => matches!(
                item,
                RibbonItem::Dropdown { id, .. }
                    | RibbonItem::LabeledDropdown { id, .. }
                    | RibbonItem::LargeDropdown { id, .. }
                    | RibbonItem::MediumDropdown { id, .. } if *id == open
            ),
            Part::SubPanel(rows, _) => holds(rows, open),
            _ => false,
        })
    }
    holds(&built.slide, open)
}

/// How wide the small button `item` is, with its arrow and its name.
pub(super) fn item_width(item: &RibbonItem) -> f32 {
    match item {
        RibbonItem::LabeledTool(tool) => draw_panel::named_width(tool.label),
        RibbonItem::LabeledDropdown { label, items, .. } => {
            // Without a name of its own it shows the tool picked.
            let names = items.iter().map(|(_, name, _)| *name);
            let widest = if label.is_empty() {
                names.map(draw_panel::named_width).fold(0.0, f32::max)
            } else {
                draw_panel::named_width(label)
            };
            widest + metrics::SPLIT_ARROW_W
        }
        RibbonItem::Dropdown { .. } => SMALL_W + metrics::SPLIT_ARROW_W,
        _ => SMALL_W,
    }
}

/// How wide `rows` are at least: their buttons with the names beside them.
fn rows_width(rows: &[Vec<Part>]) -> f32 {
    let part_width = |part: &Part| match part {
        Part::Item { item, .. } => item_width(item),
        Part::Wide(tool) => draw_panel::named_width(tool.label),
        Part::SubPanel(rows, _) => rows_width(rows),
        Part::Control(..) => SMALL_W,
        Part::Separator | Part::Spacer => 0.0,
    };
    rows.iter()
        .map(|parts| {
            let gaps = parts.len().saturating_sub(1) as f32 * 2.0;
            (parts.iter().map(part_width).sum::<f32>() + gaps).ceil()
        })
        .fold(0.0, f32::max)
}

/// A small item drawn by the ribbon's widgets, as wide as it needs: laid
/// out at its natural width, as the shipped panels' columns of small
/// buttons lay theirs.
fn small_part<'a>(item: &RibbonItem, ctx: &RenderCtx<'_>) -> Element<'a, Message> {
    // A narrow panel drops the names before it folds into a button.
    let short = ctx.compact.then(|| widgets::without_name(item));
    widgets::render_natural_item(
        short.as_ref().unwrap_or(item),
        ctx.active_tool,
        ctx.open_dd,
        ctx.last_cmd,
        ctx.state,
    )
}

/// A panel standing by itself: framed in the page's colour, with a shadow
/// when `shadow`.
fn framed_style(theme: &Theme, shadow: bool) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(chrome::panel(theme))),
        border: iced::Border {
            color: chrome::page(theme),
            width: crate::ui::icons::hairline(),
            radius: 0.0.into(),
        },
        shadow: if shadow {
            chrome::shadow(theme)
        } else {
            iced::Shadow::default()
        },
        ..Default::default()
    }
}

/// A line between the items of a row, `height` high.
fn separator<'a>(height: f32) -> Element<'a, Message> {
    // A thin line, as between a toolbar's buttons.
    let line = container(Space::new().width(1.0).height(Length::Fill)).style(|theme: &Theme| {
        container::Style {
            background: Some(iced::Background::Color(chrome::border(theme))),
            ..Default::default()
        }
    });
    container(line).padding([3.0, 2.0]).height(height).into()
}

/// The command a control that is no ribbon list runs.
fn control_command(kind: ControlKind) -> &'static str {
    match kind {
        ControlKind::Workspace => "WSCURRENT",
        ControlKind::UndoList => "UNDO",
        ControlKind::RedoList => "REDO",
        ControlKind::VisibilityState => "BVSTATE",
        _ => "PROPERTIES",
    }
}

/// Where the Layers panel's tool columns end a group (visibility,
/// isolate, current, the rest): a line is drawn after each.
pub(super) const LAYER_GROUP_ENDS: [usize; 4] = [3, 4, 5, usize::MAX];
