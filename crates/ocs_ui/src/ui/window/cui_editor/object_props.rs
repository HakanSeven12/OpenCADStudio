//! The Properties page: which properties Quick Properties and the tooltip
//! show, for each kind of object. The kinds on the left, the properties of
//! the picked one with a tick for each of the two in the middle, and on the
//! right both boxes as they will look.

use std::rc::Rc;

use iced::widget::{column, container, row, scrollable, text, Space};
use iced::{Alignment, Element, Length};

use super::{msg, Ctx, Msg};
use crate::ui::cui::object_props::{self as props, Catalog, Tick, Which, ALL};
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;
use crate::ui::style::panel_look as pl;
use crate::ui::style::settings as ss;

/// The scroll of the table of properties.
pub const TABLE_ID: &str = "cui-props-table";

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
    let [pad, pad_end] = km::CUI_COLUMN_PAD;
    let column_box = |content: Element<'a, Message>| {
        container(content).padding(iced::Padding {
            top: pad,
            left: pad,
            right: pad_end,
            bottom: pad_end,
        })
    };
    let scrolled = |content: Element<'a, Message>, height: Length| {
        scrollable(content)
            .direction(scrollable::Direction::Vertical(pl::side_bar()))
            .style(pl::scroll_style)
            .width(Length::Fill)
            .height(height)
    };
    let list_h = if narrow {
        Length::Fixed(super::layout::NARROW_LIST_H)
    } else {
        Length::Fill
    };
    let kinds = scrolled(kinds(ctx), list_h).id(iced::widget::Id::new("cui-props-kinds"));
    let head = head(ctx);
    let table = table(ctx, &catalog);
    let preview = preview(ctx, &catalog);
    if narrow {
        let surface = column![
            column_box(kinds.into()),
            pl::rule(),
            column_box(column![head, table].spacing(8).into()),
            pl::rule(),
            column_box(preview),
        ];
        return scrolled(
            container(surface).style(pl::card_style).into(),
            Length::Fill,
        )
        .into();
    }
    let table = scrolled(table, Length::Fill).id(iced::widget::Id::new(TABLE_ID));
    container(
        row![
            column_box(kinds.into()).width(Length::Fixed(km::CUI_TREE_W)),
            pl::vertical_rule(),
            column_box(column![head, table].spacing(8).into()).width(Length::Fill),
            pl::vertical_rule(),
            column_box(scrolled(preview, Length::Fill).into()).width(Length::Fixed(km::CUI_LIST_W)),
        ]
        .height(Length::Fill),
    )
    .style(pl::card_style)
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// Whether the user's lists of `kind` are not the shipped ones.
fn edited(ctx: &Ctx<'_>, kind: &str) -> bool {
    if kind == ALL {
        return props::kinds().any(|kind| edited(ctx, kind));
    }
    ctx.cui.object_props(kind) != ctx.below_user.object_props(kind)
}

/// The kinds of objects, all of them on top, and the parts of objects. One
/// the user changed has a dot.
fn kinds<'a>(ctx: &Ctx<'a>) -> Element<'a, Message> {
    let kind_row = |kind: &str| -> Element<'a, Message> {
        let mut line = kit::tree_row(props::kind_title(kind))
            .selected(ctx.state.object_props.kind.eq_ignore_ascii_case(kind))
            .active(ctx.active)
            .on_press(edit(PropsEdit::Select(kind.to_string())));
        if kind != ALL && edited(ctx, kind) {
            line = line.trailing(dot());
        }
        line.view()
    };
    let mut rows = column![kind_row(ALL), group_title(crate::tr!("cui", "props-kinds"))];
    let mut kinds: Vec<(&str, String)> = props::kinds()
        .filter(|kind| *kind != props::OTHER)
        .map(|kind| (kind, props::kind_title(kind).to_lowercase()))
        .collect();
    kinds.sort_by(|a, b| a.1.cmp(&b.1));
    for (kind, _) in kinds {
        rows = rows.push(kind_row(kind));
    }
    rows = rows
        .push(kind_row(props::OTHER))
        .push(group_title(crate::tr!("cui", "props-parts")));
    for (kind, _) in props::PARTS {
        rows = rows.push(kind_row(kind));
    }
    rows.into()
}

fn group_title<'a>(title: String) -> Element<'a, Message> {
    container(text(title).size(12).color(pl::MUTED()))
        .padding(iced::Padding {
            top: 10.0,
            bottom: 4.0,
            left: 8.0,
            right: 0.0,
        })
        .into()
}

/// The mark of a kind the user changed.
fn dot<'a>() -> Element<'a, Message> {
    let round =
        container(Space::new().width(6).height(6)).style(|_: &iced::Theme| container::Style {
            border: pl::border(pl::ACCENT(), 3.0),
            ..pl::fill(pl::ACCENT())
        });
    iced::widget::tooltip(
        round,
        pl::tip_box(crate::tr!("cui", "edited")),
        iced::widget::tooltip::Position::Right,
    )
    .into()
}

/// The picked kind, what can be done with its lists, and the heads of the
/// two columns of ticks.
fn head<'a>(ctx: &Ctx<'a>) -> Element<'a, Message> {
    let kind = ctx.state.object_props.kind.as_str();
    let tag: Element<'a, Message> = if edited(ctx, kind) {
        pl::tag_pill(
            crate::tr!("cui", "edited"),
            Some((crate::tr!("cui", "revert-tip"), edit(PropsEdit::Revert))),
        )
    } else {
        Space::new().into()
    };
    let title = row![
        text(props::kind_title(kind)).size(14).color(pl::TEXT()),
        tag,
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    let listed = ctx
        .cui
        .object_props_for(kind)
        .is_some_and(|p| p.quick.is_some());
    let copies = row![
        pl::secondary_button(
            crate::tr!("cui", "props-copy-to-tooltip"),
            (kind == ALL || listed).then(|| edit(PropsEdit::Copy(Which::Quick))),
        ),
        pl::secondary_button(
            crate::tr!("cui", "props-copy-to-quick"),
            Some(edit(PropsEdit::Copy(Which::Rollover))),
        ),
    ]
    .spacing(8)
    .wrap();
    let mut out = column![title, copies].spacing(10);
    if kind != ALL && !props::is_part(kind) {
        let switch = ss::switch(listed).on_toggle(|on| edit(PropsEdit::LeaveOut(!on)));
        out = out.push(
            row![
                switch,
                pl::label_help(
                    crate::tr!("cui", "props-in-quick"),
                    Some(crate::tr!("cui", "props-in-quick-hint")),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    let name = |key: String| {
        container(text(key).size(12).color(pl::MUTED())).center_x(Length::Fixed(km::PROPS_TICK_W))
    };
    out.push(row![
        Space::new().width(Length::Fill),
        name(crate::tr!("cui", "props-quick")),
        name(crate::tr!("cui", "props-tooltip")),
        Space::new().width(km::SCROLL_SIDE_GAP + 6.0),
    ])
    .into()
}

/// The properties of the picked kind by category, each with its two ticks.
/// One it has no row for (from another program) comes last.
fn table<'a>(ctx: &Ctx<'a>, catalog: &Catalog) -> Element<'a, Message> {
    let kind = ctx.state.object_props.kind.as_str();
    let mut rows = column![];
    for category in catalog.of(kind) {
        rows = rows.push(group_title(category.title.clone()));
        for (id, name) in &category.rows {
            rows = rows.push(property_row(ctx, catalog, id, name.clone()));
        }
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
        rows = rows.push(group_title(crate::tr!("cui", "props-unknown")));
        for id in unknown {
            rows = rows.push(property_row(ctx, catalog, id, id.clone()));
        }
    }
    rows.into()
}

fn property_row<'a>(
    ctx: &Ctx<'a>,
    catalog: &Catalog,
    id: &str,
    name: String,
) -> Element<'a, Message> {
    let kind = ctx.state.object_props.kind.as_str();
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
        } else {
            pl::check(mark, Some(press))
        };
        container(mark).center_x(Length::Fixed(km::PROPS_TICK_W))
    };
    row![
        container(text(name).size(13).color(pl::TEXT()))
            .width(Length::Fill)
            .padding(iced::Padding::ZERO.left(16)),
        tick(Which::Quick),
        tick(Which::Rollover),
    ]
    .align_y(Alignment::Center)
    .height(Length::Fixed(km::PROPS_ROW_H))
    .into()
}

/// Both boxes for the picked kind, with the names of the rows they show.
fn preview<'a>(ctx: &Ctx<'a>, catalog: &Catalog) -> Element<'a, Message> {
    let kind = ctx.state.object_props.kind.as_str();
    let mut out = column![text(crate::tr!("cui", "props-preview"))
        .size(13)
        .color(pl::MUTED())]
    .spacing(12);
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
                ctx.cui
                    .props_tick(which, kind, id, |kind| catalog.has(kind, id))
                    == Tick::On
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
