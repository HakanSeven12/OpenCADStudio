//! The Properties page: which properties Quick Properties and the tooltip
//! show, for each kind of object. The kinds on the left, the properties of
//! the picked one with a tick for each of the two in the middle, and on the
//! right both boxes as they will look.

use std::rc::Rc;

use iced::widget::{column, container, row, text, Column, Space};
use iced::{Element, Length};

use super::layout::{column_head, column_head_in, head_rule, surface};
use super::tree::fold_key;
use super::tree_search::fits;
use super::{look, msg, Ctx, Msg, TreeTarget};
use crate::ui::cui::object_props::{self as props, Catalog, Tick, Which, ALL};
use crate::ui::kit::{self, menu::Item, menu::Mark};
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;
use crate::ui::style::panel_look as pl;
use crate::ui::style::settings::{self as ss, Setting};

/// The scroll of the table of properties.
pub const TABLE_ID: &str = "cui-props-table";

/// What the two groups on the left keep their fold by.
const KINDS_FOLD: &str = "props:kinds";
const PARTS_FOLD: &str = "props:parts";

/// An edit on the page; it is of the picked kind.
#[derive(Clone, Debug)]
pub enum PropsEdit {
    /// A kind picked on the left.
    Select(String),
    /// Show a property, by its name in the file, or not.
    Set(Which, String, bool),
    /// Show in the other place what this one shows.
    Copy(Which),
    /// Leave the kind out of Quick Properties, or list it again.
    LeaveOut(bool),
    /// Back to the shipped lists.
    Revert,
}

fn edit(edit: PropsEdit) -> Message {
    msg(Msg::ObjectProps(edit))
}

/// The page's own state.
#[derive(Debug)]
pub struct PropsPage {
    /// The picked kind.
    pub kind: String,
    /// The properties each kind has, in the language they were made for.
    catalog: std::cell::RefCell<Option<(u64, Rc<Catalog>)>>,
}

impl Default for PropsPage {
    fn default() -> Self {
        Self {
            kind: ALL.to_string(),
            catalog: Default::default(),
        }
    }
}

impl Clone for PropsPage {
    /// The copy makes its own catalog.
    fn clone(&self) -> Self {
        Self {
            kind: self.kind.clone(),
            ..Self::default()
        }
    }
}

impl PropsPage {
    /// The properties each kind has, made once per language.
    fn catalog(&self) -> Rc<Catalog> {
        let now = crate::i18n::language_generation();
        let mut kept = self.catalog.borrow_mut();
        match kept.as_ref() {
            Some((of, catalog)) if *of == now => catalog.clone(),
            _ => {
                let catalog = Rc::new(Catalog::new());
                *kept = Some((now, catalog.clone()));
                catalog
            }
        }
    }
}

/// The page, in the place of the columns of the others.
pub(super) fn page<'a>(ctx: &Ctx<'a>, narrow: bool) -> Element<'a, Message> {
    let catalog = ctx.state.object_props.catalog();
    let scrolled = |content: Element<'a, Message>| {
        look::scroll(content, pl::side_bar())
            .width(Length::Fill)
            .height(Length::Fill)
    };
    let rows: Element<'a, Message> = match super::tree_search::none_found(ctx) {
        Some(words) => pl::empty(words),
        None => scrolled(kinds(ctx))
            .id(iced::widget::Id::new(super::tree::TREE_ID))
            .into(),
    };
    let tree = column![
        column_head(ctx.state.node.tab().label(), Vec::new()),
        column![super::tree_search::field(ctx), rows].spacing(6),
    ]
    .spacing(8);
    let preview = column![
        column_head(crate::tr!("cui", "props-preview"), Vec::new()),
        scrolled(preview(ctx, &catalog)),
    ]
    .spacing(8);
    let surface = surface(
        tree.into(),
        km::CUI_TREE_W,
        Some((head(ctx), TABLE_ID)),
        table(ctx, &catalog),
        Some(preview.into()),
        narrow,
    );
    if narrow {
        return look::scroll(surface, pl::thin_bar())
            .height(Length::Fill)
            .into();
    }
    surface
}

/// Whether the user's lists of `kind` are not the shipped ones.
fn edited(ctx: &Ctx<'_>, kind: &str) -> bool {
    if let Some(kinds) = props::members(kind) {
        return kinds.into_iter().any(|kind| edited(ctx, kind));
    }
    let (kind, _) = props::variety(kind);
    ctx.cui.object_props(kind) != ctx.below_user.object_props(kind)
}

/// The tree on the left: all objects, the kinds of objects in their groups,
/// and the parts of objects in theirs. One the user changed says so.
fn kinds<'a>(ctx: &Ctx<'a>) -> Element<'a, Message> {
    // Up and Down step through it.
    ctx.new_keyed_tree(super::KeyList::Tree);
    // A heading folds shut; with something the user changed in it, it then
    // says so itself.
    let needle = &super::tree_search::needle(ctx);
    let folded = |key: &str| needle.is_empty() && ctx.state.folded.contains(&fold_key(key));
    let head = |key: &str, title: String, changed: bool| {
        let open = !folded(key);
        ctx.row(marked(title, !open && changed))
            .fold(open, msg(Msg::FoldTree(fold_key(key))))
            .view()
    };
    let mut rows = column![];
    if fits(needle, &props::kind_title(ALL)) {
        rows = rows.push(
            tree_row(ctx, ALL, props::kind_title(ALL), 0)
                .caret_room()
                .menu(ctx.row_menu(TreeTarget::ObjectKind(ALL.to_string())))
                .view(),
        );
    }
    if finds_kind(needle) {
        rows = rows.push(head(
            KINDS_FOLD,
            crate::tr!("cui", "props-kinds"),
            edited(ctx, ALL),
        ));
    }
    if !folded(KINDS_FOLD) {
        for group in by_title(props::groups().map(props::group_key)) {
            rows = group_rows(ctx, &group, rows);
        }
        let grouped: Vec<&str> = props::groups()
            .filter_map(|group| props::members(&props::group_key(group)))
            .flatten()
            .collect();
        let alone = props::kinds()
            .filter(|kind| *kind != props::OTHER && !grouped.contains(kind))
            .map(str::to_string);
        let other = std::iter::once(props::OTHER.to_string());
        for kind in by_title(alone).into_iter().chain(other) {
            if fits(needle, &props::kind_title(&kind)) {
                rows = kind_rows(ctx, &kind, 1, rows);
            }
        }
    }
    let parts = || props::PARTS.map(|(_, name)| props::group_key(name));
    let of_parts = parts().iter().any(|group| edited(ctx, group));
    let title = crate::tr!("cui", "props-parts");
    if parts().iter().any(|group| group_fits(needle, group)) {
        rows = rows.push(head(PARTS_FOLD, title, of_parts));
    }
    if !folded(PARTS_FOLD) {
        for group in parts() {
            rows = group_rows(ctx, &group, rows);
        }
    }
    rows.into()
}

/// Whether the search keeps group `group`, by its name or that of a kind in
/// it.
fn group_fits(needle: &str, group: &str) -> bool {
    let mut kinds = props::members(group).unwrap_or_default().into_iter();
    fits(needle, &props::kind_title(group)) || kinds.any(|k| fits(needle, &props::kind_title(k)))
}

/// Whether it keeps a kind of object.
fn finds_kind(needle: &str) -> bool {
    props::kinds().any(|kind| fits(needle, &props::kind_title(kind)))
        || fits(needle, &props::kind_title(props::OTHER))
        || props::groups().any(|group| group_fits(needle, &props::group_key(group)))
}

/// Whether the search keeps something on the page.
pub(super) fn finds(needle: &str) -> bool {
    let mut parts = props::PARTS.iter();
    fits(needle, &props::kind_title(ALL))
        || finds_kind(needle)
        || parts.any(|(_, name)| group_fits(needle, &props::group_key(name)))
}

/// `picked` in the order of their shown names.
fn by_title(picked: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = picked.collect();
    out.sort_by_cached_key(|kind| props::kind_title(kind).to_lowercase());
    out
}

/// The row of `picked`, which a click picks.
fn tree_row<'a>(ctx: &Ctx<'a>, picked: &str, title: String, depth: u16) -> kit::TreeRow<'a> {
    let icon: Element<'a, Message> = match icon_of(picked).and_then(crate::ui::icons::builtin_icon)
    {
        Some(picture) => crate::ui::icons::tool(picture, km::ROW_ICON),
        None => Space::new().width(km::ROW_ICON).height(km::ROW_ICON).into(),
    };
    let row = ctx.row(title);
    // All objects are no kind: their row starts as the headings do.
    let row = if picked == ALL { row } else { row.icon(icon) };
    row.depth(depth)
        .selected(ctx.state.object_props.kind.eq_ignore_ascii_case(picked))
        .active(ctx.active)
        .on_press(edit(PropsEdit::Select(picked.to_string())))
}

/// The built-in icon of `picked`: its own, else that of the group it is in.
/// The open and the closed ones of a kind have the kind's.
fn icon_of(picked: &str) -> Option<&'static str> {
    let (kind, _) = props::variety(picked);
    kind_icon(kind).or_else(|| kind_icon(&props::group_of(kind)?))
}

/// The built-in icon of a kind or a group of its own: that of the command
/// that draws it.
fn kind_icon(picked: &str) -> Option<&'static str> {
    Some(match picked {
        "@Array" | "ARRAY" => "array_rect",
        "PATHARRAY" => "array_path",
        "POLARARRAY" => "array_polar",
        "@Center Entity" | "CENTERMARK" => "centermark",
        "CENTERLINE" => "centerline",
        "@Block" | "BLOCKREF" => "blocks/insert",
        "ATTBLOCKREF" => "attdef",
        "DYNBLOCKREF" => "blocks/block_edit",
        "ATTDYNBLOCKREF" => "blocks/visibility_state",
        "REVIEWNOTE" => "reviewnote",
        "XREF" => "xref_attach",
        "@Dimension" | "ROTATEDDIMENSION" => "dim_linear",
        "ALIGNEDDIMENSION" => "dim_aligned",
        "2LINEANGULARDIMENSION" | "3POINTANGULARDIMENSION" => "dim_angular",
        "ARCDIMENSION" => "dim_arc",
        "DIAMETRICDIMENSION" => "dim_diameter",
        "RADIALDIMENSIONLARGE" => "dim_jogged",
        "ORDINATEDIMENSION" => "dim_ordinate",
        "RADIALDIMENSION" => "dim_radius",
        "TOLERANCE" => "tolerance",
        "@Image" | "IMAGE" => "image_attach",
        "ACDBPOINTCLOUDEX" => "point_cloud_colors",
        "WIPEOUT" => "wipeout",
        "LEADER" => "leader",
        "@Leader" | "MULTILEADER" => "mleader",
        "@Line" | "LINE" => "line",
        "MLINE" => "mline",
        "RAY" => "ray",
        "XLINE" => "xline",
        "@Mesh" | "MESH" => "mesh/mesh_box",
        "@Polyline" | "LWPOLYLINE" | "2DPOLYLINE" => "polyline",
        "3DPOLYLINE" => "polyline_3d",
        "@Surface" | "PLANESURF" => "surface/planesurf",
        "NURBSURFACE" => "surface/nurbscreation",
        "ATTDEF" => "attdef",
        "@Text" | "TEXT" => "text",
        "MTEXT" => "mtext",
        "@Underlay" | "PDFUNDERLAY" => "pdf_attach",
        "DWFUNDERLAY" => "dwf_attach",
        "DGNUNDERLAY" => "dgn_attach",
        "3DFACE" => "face_3d",
        "ARC" => "arc/arc_3p",
        "CIRCLE" => "circle/circle_cr",
        "ELLIPSE" => "ellipse/ellipse_ctr",
        "HATCH" => "hatch/hatch_lines",
        "HELIX" => "helix",
        "OLE2FRAME" => "ole_object",
        "POINT" => "point",
        "REGION" => "region",
        "SECTIONOBJECT" => "model/sectionplane",
        "SOLID" => "solid_2d",
        "SPLINE" => "spline",
        "ACAD_TABLE" => "table",
        "KEYNOTE_LEGEND" => "keynote",
        "VIEWPORT" => "viewport",
        "@Face" => "sub_faces",
        "@Edge" => "sub_edges",
        "@Vertex" => "sub_vertices",
        "3DSOLID" => "model/box",
        "BODY" => "box3d",
        "LIGHT" => "layers/state_on",
        "SHAPE" => "shapes/poly_e",
        "LISTED_VIEWPORT" => "viewport",
        props::OTHER => "blocks/select_objects",
        _ => return None,
    })
}

/// The fold key of what is in `picked`, and whether that shows. It is shut
/// until it is opened.
fn unfolds(ctx: &Ctx<'_>, picked: &str) -> (String, bool) {
    let key = fold_key(&format!("props:open:{picked}"));
    let open = ctx.state.folded.contains(&key);
    (key, open)
}

/// `title`, saying behind it that the user changed it, as on the other pages.
fn marked(title: String, changed: bool) -> String {
    if changed {
        format!("{title}  ({})", crate::tr!("cui", "edited"))
    } else {
        title
    }
}

/// The right-click menu of a kind or group: whether Quick Properties lists
/// it, and back to the shipped lists. The row is the picked one by then.
pub(super) fn menu_items(ctx: &Ctx<'_>, target: &TreeTarget) -> Option<Vec<Item>> {
    let TreeTarget::ObjectKind(kind) = target else {
        return None;
    };
    let mut out = Vec::new();
    // There is no Quick Properties for a part of an object, and all objects
    // are not left out at once.
    if kind != ALL && !props::is_part(kind) {
        let shown = is_listed(ctx, kind);
        out.push(
            Item::new(
                crate::tr!("cui", "props-show-in-quick"),
                edit(PropsEdit::LeaveOut(shown)),
            )
            .mark(Mark::Check(shown)),
        );
    }
    let revert = Item::new(crate::tr!("cui", "revert"), edit(PropsEdit::Revert));
    out.push(revert.enabled(edited(ctx, kind)));
    Some(out)
}

/// A group and, unfolded, the kinds in it.
fn group_rows<'a>(
    ctx: &Ctx<'a>,
    group: &str,
    mut rows: Column<'a, Message>,
) -> Column<'a, Message> {
    let needle = &super::tree_search::needle(ctx);
    if !group_fits(needle, group) {
        return rows;
    }
    let (key, open) = unfolds(ctx, group);
    let title = marked(props::kind_title(group), !open && edited(ctx, group));
    let row = tree_row(ctx, group, title, 1)
        .fold(open, msg(Msg::FoldTree(key)))
        .menu(ctx.row_menu(TreeTarget::ObjectKind(group.to_string())));
    rows = rows.push(row.view());
    // Shut, it still shows the kinds the search finds.
    if open || !needle.is_empty() {
        let kinds = props::members(group).unwrap_or_default().into_iter();
        let kinds = kinds.filter(|kind| open || fits(needle, &props::kind_title(kind)));
        for kind in by_title(kinds.map(str::to_string)) {
            rows = kind_rows(ctx, &kind, 2, rows);
        }
    }
    rows
}

/// A kind and, unfolded, its open and its closed objects when it has both.
fn kind_rows<'a>(
    ctx: &Ctx<'a>,
    kind: &str,
    depth: u16,
    mut rows: Column<'a, Message>,
) -> Column<'a, Message> {
    let title = marked(props::kind_title(kind), edited(ctx, kind));
    let row = tree_row(ctx, kind, title, depth)
        .menu(ctx.row_menu(TreeTarget::ObjectKind(kind.to_string())));
    let (row, open) = if props::VARIED.contains(&kind) {
        let (key, open) = unfolds(ctx, kind);
        (row.fold(open, msg(Msg::FoldTree(key))), open)
    } else {
        (row.caret_room(), false)
    };
    rows = rows.push(row.view());
    if open {
        for closed in [false, true] {
            let title = props::variety_title(closed);
            let row = tree_row(ctx, &props::varied_key(kind, closed), title, depth + 1);
            rows = rows.push(row.caret_room().view());
        }
    }
    rows
}

/// A category of properties, which folds shut; the names of the two columns
/// of ticks are on its heading.
fn category<'a>(ctx: &Ctx<'a>, title: String, rows: Vec<Setting<'a>>) -> Element<'a, Message> {
    let key = fold_key(&format!("props:category:{title}"));
    let open = !ctx.state.folded.contains(&key);
    let name = |key: String, color: iced::Color| {
        container(text(key).size(12).color(color)).center_x(Length::Fixed(km::PROPS_TICK_W))
    };
    let part = props::is_part(&ctx.state.object_props.kind);
    let quick = if part {
        String::new()
    } else {
        crate::tr!("cui", "props-quick")
    };
    let names = open.then(|| {
        row![
            Space::new().width(Length::Fill),
            name(
                quick,
                if listed(ctx) {
                    pl::MUTED()
                } else {
                    pl::DISABLED()
                }
            ),
            name(crate::tr!("cui", "props-tooltip"), pl::MUTED()),
        ]
        .into()
    });
    let rows = if open { rows } else { Vec::new() };
    ss::section_folding(title, open, msg(Msg::FoldTree(key)), names, rows)
}

/// Whether Quick Properties has a list for the picked kind.
fn listed(ctx: &Ctx<'_>) -> bool {
    is_listed(ctx, &ctx.state.object_props.kind)
}

/// Whether Quick Properties has a list for `kind`, or for any of those it
/// stands for.
fn is_listed(ctx: &Ctx<'_>, kind: &str) -> bool {
    let in_list = |kind: &str| {
        let props = ctx.cui.object_props_for(kind);
        props.is_some_and(|p| p.quick.is_some())
    };
    match props::members(kind) {
        Some(kinds) => kinds.into_iter().any(in_list),
        None => in_list(props::variety(kind).0),
    }
}

/// The picked kind and what can be done with its lists: leave it out of
/// Quick Properties, put them back, or copy the one to the other.
fn head<'a>(ctx: &Ctx<'a>) -> Element<'a, Message> {
    let kind = ctx.state.object_props.kind.as_str();
    let mut buttons = Vec::new();
    // The open or closed ones of a kind have no lists of their own, and
    // there is no Quick Properties for a part of an object.
    let whole = props::variety(kind).1.is_none() && !props::is_part(kind);
    if whole && kind != ALL {
        let (eye, tip, color, out) = if listed(ctx) {
            let tip = crate::tr!("cui", "props-in-quick");
            (pl::art::EYE, tip, pl::ACCENT(), true)
        } else {
            let tip = crate::tr!("cui", "props-out-of-quick");
            (pl::art::EYE_OFF, tip, pl::MUTED(), false)
        };
        let press = edit(PropsEdit::LeaveOut(out));
        buttons.push(pl::icon_button_tinted(eye, tip, Some(press), color));
        buttons.push(head_rule());
    }
    if edited(ctx, kind) {
        buttons.push(pl::icon_button(
            pl::art::ROTATE,
            crate::tr!("cui", "revert-tip"),
            Some(edit(PropsEdit::Revert)),
        ));
    }
    if whole {
        buttons.push(pl::icon_button(
            pl::art::COPY,
            crate::tr!("cui", "props-copy-tip"),
            Some(msg(Msg::AddMenu)),
        ));
    }
    column_head_in(props::kind_title(kind), pl::TEXT(), buttons)
}

/// The menu of the heading's Copy.
pub(super) fn copy_items(ctx: &Ctx<'_>) -> Vec<Item> {
    vec![
        Item::new(
            crate::tr!("cui", "props-copy-to-tooltip"),
            edit(PropsEdit::Copy(Which::Quick)),
        )
        .enabled(listed(ctx)),
        Item::new(
            crate::tr!("cui", "props-copy-to-quick"),
            edit(PropsEdit::Copy(Which::Rollover)),
        ),
    ]
}

/// The properties of the picked kind by category, each with its two ticks.
/// One it has no row for (from another program) comes last.
fn table<'a>(ctx: &Ctx<'a>, catalog: &Catalog) -> Element<'a, Message> {
    let kind = ctx.state.object_props.kind.as_str();
    let mut out = column![].spacing(22).width(Length::Fill);
    // What a tick here reaches, where the kind's name does not say it.
    let hint = match props::variety(kind).1 {
        Some(true) => Some(crate::tr!("cui", "props-closed-hint")),
        Some(false) => Some(crate::tr!("cui", "props-open-hint")),
        None if kind == ALL => Some(crate::tr!("cui", "props-all-hint")),
        None => props::members(kind).map(|_| crate::tr!("cui", "props-group-hint")),
    };
    if let Some(hint) = hint {
        let hint = container(look::note(hint, false));
        out = out.push(hint.padding(iced::Padding::ZERO.left(4)));
    }
    for of in catalog.of(kind) {
        let rows = of.rows.iter();
        let rows = rows.map(|(id, name)| property_row(ctx, catalog, id, name.clone()));
        out = out.push(category(ctx, of.title.clone(), rows.collect()));
    }
    let unknown: std::collections::BTreeSet<&String> = ctx
        .cui
        .object_props(kind)
        .into_iter()
        .flat_map(|p| {
            p.rollover
                .keys()
                .chain(p.quick.iter().flat_map(|l| l.keys()))
        })
        // Ticked at all objects, it is at the kinds without it too.
        .filter(|id| !catalog.has(kind, id) && !props::kinds().any(|k| catalog.has(k, id)))
        .collect();
    if !unknown.is_empty() {
        let rows = unknown.into_iter();
        let rows = rows.map(|id| property_row(ctx, catalog, id, id.clone()));
        let title = crate::tr!("cui", "props-unknown");
        out = out.push(category(ctx, title, rows.collect()));
    }
    out.into()
}

fn property_row<'a>(ctx: &Ctx<'a>, catalog: &Catalog, id: &str, name: String) -> Setting<'a> {
    let kind = ctx.state.object_props.kind.as_str();
    let left_out = !listed(ctx);
    let tick = |which: Which| {
        let has = |kind: &str| catalog.has(kind, id);
        let state = ctx.cui.props_tick(which, kind, id, has);
        let mark = match state {
            Tick::Off => pl::Mark::Off,
            Tick::On => pl::Mark::On,
            Tick::Some => pl::Mark::Some,
        };
        let press = edit(PropsEdit::Set(which, id.to_string(), state != Tick::On));
        // There is no Quick Properties for a part of an object.
        let none = which == Which::Quick && props::is_part(kind);
        let mark: Element<'a, Message> = if none {
            Space::new().into()
        } else if which == Which::Quick && left_out {
            pl::check_faint(press)
        } else if state == Tick::Some {
            let tip = if props::members(kind).is_some() {
                crate::tr!("cui", "props-some-kinds")
            } else {
                crate::tr!("cui", "props-closed-only")
            };
            iced::widget::tooltip(
                pl::check(mark, Some(press)),
                pl::tip_box(tip),
                iced::widget::tooltip::Position::Bottom,
            )
            .into()
        } else {
            pl::check(mark, Some(press))
        };
        container(mark).center_x(Length::Fixed(km::PROPS_TICK_W))
    };
    Setting::new(name, row![tick(Which::Quick), tick(Which::Rollover)])
}

/// Both boxes for the picked kind, with the names of the rows they show.
fn preview<'a>(ctx: &Ctx<'a>, catalog: &Catalog) -> Element<'a, Message> {
    let kind = ctx.state.object_props.kind.as_str();
    let mut out = column![].spacing(12);
    for (which, title) in [
        (Which::Quick, crate::tr!("cui", "props-quick-box")),
        (Which::Rollover, crate::tr!("cui", "props-tooltip-box")),
    ] {
        if which == Which::Quick && props::is_part(kind) {
            continue;
        }
        let shown: Vec<&String> = catalog
            .of(kind)
            .iter()
            .flat_map(|c| &c.rows)
            .filter(|(id, _)| {
                let tick = ctx
                    .cui
                    .props_tick(which, kind, id, |kind| catalog.has(kind, id));
                // Of one kind, what only its closed ones show is there too.
                tick == Tick::On || tick == Tick::Some && props::members(kind).is_none()
            })
            .map(|(_, name)| name)
            .collect();
        let mut lines =
            column![
                container(text(props::kind_title(kind)).size(13).color(pl::TEXT())).padding([4, 8])
            ]
            .width(Length::Fill);
        for name in &shown {
            lines = lines
                .push(container(text((*name).clone()).size(12).color(pl::MUTED())).padding([3, 8]));
        }
        if shown.is_empty() {
            let none = crate::tr!("cui", "props-shows-nothing");
            lines = lines.push(container(text(none).size(12).color(pl::FAINT())).padding([3, 8]));
        }
        out = out.push(
            column![
                text(title).size(12).color(pl::MUTED()),
                container(lines).style(pl::well_style).width(Length::Fill),
            ]
            .spacing(4),
        );
    }
    out.into()
}
