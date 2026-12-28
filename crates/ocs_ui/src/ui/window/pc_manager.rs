//! Point Cloud Manager (POINTCLOUDMANAGER): the regions and scans of the
//! drawing's point clouds as a tree, each with a switch that shows or hides
//! its points. The clouds stand in two groups: Fixed, on the coordinates of
//! the survey, and Floating, still to be placed. The switches are the cloud's own hidden scans and regions, so
//! the tree is read straight from the document on every view.
//!
//! Apart from the switches, which change the drawing, each cloud has an eye
//! that hides it in one view of model space for the session.

use crate::entities::point_cloud_align::CloudAlign;
use crate::entities::point_cloud_state::CloudState;
use crate::ui::message::Message;
use crate::scene::hidden_clouds::HiddenClouds;
use crate::scene::model::point_cloud::{self, UNASSIGNED_OFF};
use crate::scene::Scene;
use crate::ui::dock::PanelId;
use crate::ui::kit;
use crate::ui::list_keys::{ListKeys, ListView};
use crate::ui::style::{chrome, kit_metrics as km};
use document::entities::ExtendedEntityData;
use document::{Document, EntityType, Handle};
use iced::widget::{button, checkbox, column, container};
use iced::{Element, Fill, Length};
use std::collections::HashSet;

const CLOUD_ICON: &[u8] = include_bytes!("../../../../../assets/icons/pc_attach.svg");
const REGION_ICON: &[u8] = include_bytes!("../../../../../assets/icons/region.svg");
const UNASSIGNED_ICON: &[u8] = include_bytes!("../../../../../assets/icons/revcloud.svg");

/// Palette state that is not in the drawing: shown, folded nodes, the
/// highlighted row and the search text.
#[derive(Debug, Default)]
pub struct PcManager {
    pub show: bool,
    pub collapsed: HashSet<String>,
    pub selected: Option<String>,
    pub search: String,
    /// Up and Down in the tree.
    pub list_keys: ListKeys,
    /// The view the eyes work on: the drawing's tab, how many views it had,
    /// and which one. With other views since, it is the current view.
    pub view: Option<(u64, usize, usize)>,
}

/// The views of model space, for the eyes.
pub struct Views {
    /// Where each view lies, as fractions of the drawing area.
    pub rects: Vec<iced::Rectangle>,
    /// The view the eyes work on.
    pub chosen: usize,
    /// The clouds it hides.
    pub hidden: HiddenClouds,
}

impl Views {
    /// `None` on a layout, whose viewports hide no cloud.
    pub fn of(state: &PcManager, tab: u64, scene: &Scene) -> Option<Self> {
        if scene.session.current_layout != "Model" {
            return None;
        }
        let rects: Vec<iced::Rectangle> = scene.view_state.model_tiles.borrow().iter().map(|tile| tile.rect).collect();
        let chosen = match state.view {
            Some((of, count, view)) if of == tab && count == rects.len() && view < count => view,
            _ => scene.view_state.active_model_tile.get(),
        };
        Some(Self { hidden: scene.hidden_clouds_of(chosen), rects, chosen })
    }
}

/// The id of the tree, to scroll it to the row an arrow key reaches.
pub fn list_id() -> iced::widget::Id {
    iced::widget::Id::new("point-cloud-manager-list")
}

/// A row with a switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Cloud,
    Unassigned,
    Scans,
    /// A scan, by identifier.
    Scan(String),
}

/// A switch's state: a parent is mixed while some children are on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    On,
    Off,
    Mixed,
}

impl Row {
    /// `cloud`, `unassigned`, `scans` or `scan:<name or identifier>`
    /// (automation).
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "cloud" => Some(Self::Cloud),
            "unassigned" => Some(Self::Unassigned),
            "scans" => Some(Self::Scans),
            _ => text
                .strip_prefix("scan:")
                .map(|name| Self::Scan(name.to_string())),
        }
    }
}

#[derive(Debug, Clone)]
pub enum PcManagerMsg {
    Toggle(Handle, Row),
    Expand(String),
    Select(String),
    Search(String),
    CollapseAll,
    ExpandAll,
    /// The tree scrolled.
    ListScrolled(ListView),
    /// The eyes work on this view.
    View(usize),
    /// Hide the cloud in that view, or show it again.
    Eye(Handle),
    /// Show no cloud there but the one selected in the tree, or those of the
    /// selected group.
    OnlySelected,
    /// Show every cloud there.
    ShowAll,
    /// Fit the cloud onto the placed ones.
    Align(Handle),
}

/// One cloud of the tree.
pub struct Cloud {
    pub handle: Handle,
    pub name: String,
    pub hidden: Vec<String>,
    /// Each scan's name and identifier.
    pub scans: Vec<(String, String)>,
    /// How it was attached.
    pub state: CloudState,
    /// How it was fitted onto others.
    pub align: CloudAlign,
}

/// The drawing's point clouds; only the selected ones when any is selected.
pub fn clouds(document: &Document, selected: &[Handle]) -> Vec<Cloud> {
    let all: Vec<Cloud> = document
        .entities()
        .filter_map(|entity| {
            let EntityType::Extended(extended) = entity else {
                return None;
            };
            let ExtendedEntityData::PointCloudEx(data) = &extended.data else {
                return None;
            };
            let common = entity.common();
            let scans = point_cloud::resolve_source(document, data)
                .and_then(|path| point_cloud::cached(&path))
                .map(|cloud| {
                    cloud
                        .scan_ranges
                        .iter()
                        .map(|s| (s.name.clone(), s.id.clone()))
                        .collect()
                })
                .unwrap_or_default();
            Some(Cloud {
                handle: common.handle,
                name: if data.name.is_empty() {
                    format!("{:X}", common.handle.value())
                } else {
                    data.name.clone()
                },
                hidden: point_cloud::hidden(data),
                scans,
                state: CloudState::of(common),
                align: CloudAlign::of(common),
            })
        })
        .collect();
    if all.iter().any(|cloud| selected.contains(&cloud.handle)) {
        all.into_iter()
            .filter(|cloud| selected.contains(&cloud.handle))
            .collect()
    } else {
        all
    }
}

/// A row's switch. A parent is on with all its children on, off with all
/// off, mixed otherwise (the reference shows the cloud mixed with its only
/// scan off and its unassigned points on).
pub fn switch_state(hidden: &[String], scans: &[(String, String)], row: &Row) -> Switch {
    let on = |id: &str| !hidden.iter().any(|h| h == id);
    let of = |states: &[bool]| match (states.iter().all(|s| *s), states.iter().any(|s| *s)) {
        (true, _) => Switch::On,
        (false, false) => Switch::Off,
        _ => Switch::Mixed,
    };
    let scan_states: Vec<bool> = scans.iter().map(|(_, id)| on(id)).collect();
    match row {
        Row::Scan(id) => of(&[on(id)]),
        Row::Scans => of(&scan_states),
        Row::Unassigned => of(&[on(UNASSIGNED_OFF)]),
        Row::Cloud => {
            let mut all = scan_states;
            all.push(on(UNASSIGNED_OFF));
            of(&all)
        }
    }
}

/// The hidden list after clicking `row`: an on switch turns its rows off,
/// an off or mixed one turns them all on.
pub fn toggled(hidden: &[String], scans: &[(String, String)], row: &Row) -> Vec<String> {
    fn set(out: &mut Vec<String>, id: &str, off: bool) {
        out.retain(|h| h != id);
        if off {
            out.push(id.to_string());
        }
    }
    let off = switch_state(hidden, scans, row) == Switch::On;
    let mut out = hidden.to_vec();
    match row {
        Row::Cloud => {
            scans.iter().for_each(|(_, id)| set(&mut out, id, off));
            set(&mut out, UNASSIGNED_OFF, off);
        }
        Row::Unassigned => set(&mut out, UNASSIGNED_OFF, off),
        Row::Scans => scans.iter().for_each(|(_, id)| set(&mut out, id, off)),
        Row::Scan(id) => set(&mut out, id, off),
    }
    out
}

/// Keys of the rows that Collapse all folds: each cloud and its Scans.
pub fn folding_keys(clouds: &[Cloud]) -> Vec<String> {
    clouds
        .iter()
        .flat_map(|c| [key(c.handle), format!("{}/scans", key(c.handle))])
        .collect()
}

fn key(handle: Handle) -> String {
    format!("{:X}", handle.value())
}

/// The key of a group's row.
pub fn group_key(fixed: bool) -> &'static str {
    if fixed { "fixed" } else { "floating" }
}

/// The clouds the row selected in the tree stands for: the cloud it is or
/// belongs to, or those of the group.
pub fn chosen_clouds(state: &PcManager, document: &Document) -> Vec<Handle> {
    let Some(selected) = state.selected.as_deref() else {
        return Vec::new();
    };
    let root = selected.split('/').next().unwrap_or(selected);
    clouds(document, &[])
        .into_iter()
        .filter(|cloud| root == key(cloud.handle) || root == group_key(cloud.state.georeferenced))
        .map(|cloud| cloud.handle)
        .collect()
}

/// What a cloud's row says of its scale; nothing for one attached as it is.
fn scale_note(state: &CloudState) -> Option<String> {
    if state.factor != 1.0 {
        Some(format!("× {:.6}", state.factor))
    } else {
        (!state.scaled).then(|| crate::t!("Not scaled").into_owned())
    }
}

/// What a cloud's row says beside its name.
fn cloud_note(cloud: &Cloud) -> Option<String> {
    let by_hand = cloud.align.fit.as_ref().is_some_and(|fit| fit.by_hand);
    let notes = [by_hand.then(|| crate::tr!("cloud-align", "chosen-by-hand")), scale_note(&cloud.state)];
    Some(notes.into_iter().flatten().collect::<Vec<_>>().join(", ")).filter(|note| !note.is_empty())
}

fn msg(m: PcManagerMsg) -> Message {
    Message::PcManager(m)
}

/// One tree row: indent, fold arrow, icon, label and switch (`None` for a
/// row that has none to give, drawn off and disabled).
fn tree_row<'a>(state: &PcManager, views: Option<&Views>, line: TreeLine) -> Element<'a, Message> {
    let TreeLine { key, depth, fold, icon, label, note, switch, cloud, floating } = line;
    let selected = state.selected.as_deref() == Some(key.as_str());
    let press = msg(PcManagerMsg::Select(key.clone()));
    let Some(icon) = icon else {
        // A group: its name and how many clouds it has.
        let mut row = kit::tree_row(label).depth(depth).selected(selected).on_press(press);
        if let Some(note) = note {
            row = row.note(note);
        }
        return match fold {
            Some(open) => row.fold(open, msg(PcManagerMsg::Expand(key))),
            None => row.caret_room(),
        }
        .view();
    };
    let enabled = switch.is_some();
    let icon = if enabled {
        crate::ui::icons::semantic(icon, km::ROW_ICON)
    } else {
        crate::ui::icons::semantic_disabled(icon, km::ROW_ICON)
    };
    let switch: Element<'a, Message> = match switch {
        // Mixed: a dash in the box, as the reference's indeterminate state.
        Some((Switch::Mixed, message)) => button(
            container(crate::ui::icons::tinted(
                crate::ui::icons::MINUS,
                km::BAR_ICON,
                chrome::accent,
            ))
            .center(Fill),
        )
        .on_press(message)
        .style(kit::flat_button_style(true))
        .padding(0)
        .width(Length::Fixed(km::CHECK))
        .height(Length::Fixed(km::CHECK))
        .into(),
        Some((on, message)) => checkbox(on == Switch::On)
            .on_toggle(move |_| message.clone())
            .size(km::CHECK)
            .into(),
        None => checkbox(false).size(km::CHECK).into(),
    };
    // The eye stands well clear of the switch: they do different things.
    let eye = cloud.zip(views).map(|(cloud, views)| eye(cloud, views));
    let mut row = kit::tree_row(label)
        .depth(depth)
        .icon(icon)
        .trailing(iced::widget::row![].extend(eye).push(switch).spacing(EYE_GAP).padding(iced::Padding::ZERO.left(6)).align_y(iced::Center))
        .muted(!enabled)
        .tip_when_cut(true)
        .selected(selected)
        .on_press(press);
    if let Some(note) = note {
        row = row.note(note);
    }
    row = match fold {
        Some(open) => row.fold(open, msg(PcManagerMsg::Expand(key))),
        None => row.caret_room(),
    };
    match cloud.filter(|_| floating) {
        Some(cloud) => iced_aw::ContextMenu::new(row.view(), move || {
            let align = crate::tr!("cloud-align", "menu");
            kit::menu::view(vec![kit::menu::Item::new(align, msg(PcManagerMsg::Align(cloud))).icon(super::cloud_align::ICON)])
        })
        .into(),
        None => row.view(),
    }
}

/// The room between a cloud's eye and its switch.
const EYE_GAP: f32 = 14.0;

/// The eye of a cloud: open where the view shows it.
fn eye<'a>(cloud: Handle, views: &Views) -> Element<'a, Message> {
    let (icon, tip) = if views.hidden.contains(&cloud) {
        (crate::ui::icons::EYE_OFF, crate::t!("Hidden in this view. Click to show it."))
    } else {
        (crate::ui::icons::EYE, crate::t!("Hide in this view"))
    };
    kit::bar_button_maybe(icon, tip.into_owned(), Some(msg(PcManagerMsg::Eye(cloud))))
}

/// The size of the picture of the views.
const VIEWS_W: f32 = 84.0;
const VIEWS_H: f32 = 44.0;

/// The views as they lie on the screen, the chosen one lit; a click takes
/// another one.
fn views_picture<'a>(views: &Views) -> Element<'a, Message> {
    let picture = views.rects.iter().enumerate().map(|(index, rect)| {
        let view = button(iced::widget::Space::new())
            .on_press(msg(PcManagerMsg::View(index)))
            .style(kit::flat_button_style(index == views.chosen))
            .padding(0)
            .width((rect.width * VIEWS_W - 2.0).max(4.0))
            .height((rect.height * VIEWS_H - 2.0).max(4.0));
        let framed = container(view).style(|theme: &iced::Theme| container::Style {
            border: iced::Border { color: chrome::muted(theme), width: 1.0, radius: 2.0.into() },
            ..Default::default()
        });
        iced::widget::pin(framed).x(rect.x * VIEWS_W).y(rect.y * VIEWS_H).into()
    });
    iced::widget::Stack::with_children(picture).width(VIEWS_W).height(VIEWS_H).into()
}

/// A row of the tree: its key, level, whether it is open when it folds,
/// icon, label, the note at its end, and its switch when it has one to give.
pub struct TreeLine {
    pub key: String,
    depth: u16,
    fold: Option<bool>,
    /// None heads a group.
    icon: Option<&'static [u8]>,
    label: String,
    note: Option<String>,
    switch: Option<(Switch, Message)>,
    /// The cloud, on its own row alone.
    cloud: Option<Handle>,
    /// That cloud is still to be placed.
    floating: bool,
}

impl TreeLine {
    fn is_group(&self) -> bool {
        self.icon.is_none()
    }
}

/// The rows of the tree, in the order shown: without what is folded away or
/// the search leaves out.
pub fn lines(state: &PcManager, document: &Document, selected: &[Handle]) -> Vec<TreeLine> {
    let query = state.search.trim().to_lowercase();
    let matches = |label: &str| query.is_empty() || label.to_lowercase().contains(&query);
    // Searching opens every node so the matches show.
    let open = |key: &str| !query.is_empty() || !state.collapsed.contains(key);
    let regions = crate::t!("Regions").into_owned();
    let unassigned = crate::t!("Unassigned Points").into_owned();
    let scans_label = crate::t!("Scans").into_owned();

    let (fixed, floating): (Vec<Cloud>, Vec<Cloud>) =
        clouds(document, selected).into_iter().partition(|cloud| cloud.state.georeferenced);
    if fixed.is_empty() && floating.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for (is_fixed, group) in [(true, fixed), (false, floating)] {
        let key = group_key(is_fixed);
        let count = group.len();
        let group_open = open(key);
        let rows = cloud_lines(group, &matches, &open, [&regions, &unassigned, &scans_label]);
        // A search shows a group only for what it found in it.
        if rows.is_empty() && !query.is_empty() {
            continue;
        }
        lines.push(TreeLine {
            key: key.to_string(),
            depth: 0,
            fold: (count > 0).then_some(group_open),
            icon: None,
            label: if is_fixed { crate::t!("Fixed") } else { crate::t!("Floating") }.into_owned(),
            note: Some(count.to_string()),
            switch: None,
            cloud: None,
                floating: false,
        });
        if group_open {
            lines.extend(rows);
        }
    }
    lines
}

/// The rows of one group's clouds.
fn cloud_lines(
    group: Vec<Cloud>,
    matches: &dyn Fn(&str) -> bool,
    open: &dyn Fn(&str) -> bool,
    [regions, unassigned, scans_label]: [&String; 3],
) -> Vec<TreeLine> {
    let mut lines = Vec::new();
    for cloud in group {
        let root = key(cloud.handle);
        let scans: Vec<&(String, String)> = cloud
            .scans
            .iter()
            .filter(|(name, _)| matches(name))
            .collect();
        let show_scans = matches(scans_label) || !scans.is_empty();
        let children = matches(regions) || matches(unassigned) || show_scans;
        if !matches(&cloud.name) && !children {
            continue;
        }
        let switch = |row: Row| {
            let on = switch_state(&cloud.hidden, &cloud.scans, &row);
            Some((on, msg(PcManagerMsg::Toggle(cloud.handle, row))))
        };
        lines.push(TreeLine {
            key: root.clone(),
            depth: 1,
            fold: Some(open(&root)),
            icon: Some(CLOUD_ICON),
            label: cloud.name.clone(),
            note: cloud_note(&cloud),
            switch: switch(Row::Cloud),
            cloud: Some(cloud.handle),
            floating: !cloud.state.georeferenced,
        });
        if !open(&root) {
            continue;
        }
        if matches(regions) {
            // Region data is not read: the row is there, off and disabled.
            lines.push(TreeLine {
                key: format!("{root}/regions"),
                depth: 2,
                fold: None,
                icon: Some(REGION_ICON),
                label: regions.clone(),
                note: None,
                switch: None,
                cloud: None,
                floating: false,
            });
        }
        if matches(unassigned) {
            lines.push(TreeLine {
                key: format!("{root}/unassigned"),
                depth: 2,
                fold: None,
                icon: Some(UNASSIGNED_ICON),
                label: unassigned.clone(),
                note: None,
                switch: switch(Row::Unassigned),
                cloud: None,
                floating: false,
            });
        }
        if show_scans {
            let scans_key = format!("{root}/scans");
            let scans_open = open(&scans_key);
            lines.push(TreeLine {
                key: scans_key.clone(),
                depth: 2,
                fold: Some(scans_open),
                icon: Some(CLOUD_ICON),
                label: scans_label.clone(),
                note: None,
                switch: switch(Row::Scans),
                cloud: None,
                floating: false,
            });
            if scans_open {
                for (name, id) in scans {
                    lines.push(TreeLine {
                        key: format!("{scans_key}/{id}"),
                        depth: 3,
                        fold: None,
                        icon: Some(CLOUD_ICON),
                        label: name.clone(),
                        note: None,
                        switch: switch(Row::Scan(id.clone())),
                        cloud: None,
                floating: false,
                    });
                }
            }
        }
    }
    lines
}

pub fn view<'a>(
    state: &'a PcManager,
    document: &'a Document,
    selected: &[Handle],
    views: Option<Views>,
    width: f32,
    chrome: crate::ui::dock::Chrome,
) -> Element<'a, Message> {
    let title_bar = crate::ui::dock::title_bar(
        PanelId::PointCloudManager,
        crate::t!("Point Cloud Manager").into_owned(),
        chrome,
    );
    let lines = lines(state, document, selected);
    // A button with nothing to fold or unfold shows disabled (#5350).
    // Collapse all folds the clouds, not the groups.
    let any_open = lines.iter().any(|line| line.fold == Some(true) && !line.is_group());
    let any_folded = lines.iter().any(|line| line.fold == Some(false));
    let mut tree = column![];
    for line in lines {
        tree = tree.push(tree_row(state, views.as_ref(), line));
    }

    let header = kit::section_bar(
        crate::t!("REGIONS AND SCANS").into_owned(),
        vec![
            kit::bar_button_maybe(
                crate::ui::icons::MINUS,
                crate::t!("Collapse all").into_owned(),
                any_open.then(|| msg(PcManagerMsg::CollapseAll)),
            ),
            kit::bar_button_maybe(
                crate::ui::icons::PLUS,
                crate::t!("Expand all").into_owned(),
                any_folded.then(|| msg(PcManagerMsg::ExpandAll)),
            ),
        ],
    );
    // What is hidden in one view, apart from the switches.
    let in_view = views.map(|views| {
        let bar = kit::section_bar(
            crate::t!("CLOUDS IN THIS VIEW").into_owned(),
            vec![
                kit::bar_button_maybe(
                    crate::ui::icons::ST_ISOLATE,
                    crate::t!("Show only the selected cloud or group in this view").into_owned(),
                    (!chosen_clouds(state, document).is_empty()).then(|| msg(PcManagerMsg::OnlySelected)),
                ),
                kit::bar_button_maybe(
                    crate::ui::icons::EYE_ALL,
                    crate::t!("Show every cloud in this view").into_owned(),
                    (!views.hidden.is_empty()).then(|| msg(PcManagerMsg::ShowAll)),
                ),
            ],
        );
        // With one view there is nothing to choose.
        let choice = (views.rects.len() > 1).then(|| {
            container(
                iced::widget::row![
                    views_picture(&views),
                    iced::widget::text(crate::t!("The eyes work on the highlighted view. Click a view here or in the drawing."))
                        .size(crate::ui::style::text::UI)
                        .style(|theme: &iced::Theme| iced::widget::text::Style { color: Some(chrome::muted(theme)) })
                        .width(Fill),
                ]
                .spacing(km::TOOL_GAP * 2.0)
                .align_y(iced::Center),
            )
            .padding(iced::Padding::ZERO.top(km::TOOL_GAP).bottom(km::TOOL_GAP))
            .into()
        });
        kit::band(column![bar].extend(choice))
    });
    let search = kit::band(kit::search_field(
        &crate::t!("Search"),
        &state.search,
        |v| msg(PcManagerMsg::Search(v)),
    ));
    kit::palette(
        title_bar,
        column![search]
            .extend(in_view.map(Element::from))
            .push(
            kit::scroll_area_with_id(column![header, tree], list_id(), |viewport| {
                msg(PcManagerMsg::ListScrolled(ListView::from_viewport(
                    viewport,
                )))
            })),
        width,
    )
}
