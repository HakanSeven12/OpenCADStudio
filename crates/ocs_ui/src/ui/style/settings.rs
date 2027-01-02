//! Building blocks of a settings window (Options): a rail of pages on the
//! left with a search box, and on the right each page's settings grouped in
//! rounded cards, one row per setting with its name on the left and its
//! control on the right.
//!
//! A page is data first ([`Section`]s of [`Setting`]s, each with the words a
//! search looks at) and widgets second, so one search can filter every page.
//! The look is the approved prototype's ([`crate::ui::style::panel_look`]):
//! its fixed colours, sizes and paddings, the same as Customize User
//! Interface.

use crate::ui::message::Message;
use crate::ui::style::panel_look as pl;
use iced::widget::{button, column, container, row, text, toggler, Space};
use iced::{Alignment, Color, Element, Length, Theme};

/// Width of a control on the right of a row (drop-downs, slider groups).
pub const CONTROL_WIDTH: f32 = pl::CHOICE_W;
/// Width of a slider beside its value.
pub const SLIDER_WIDTH: f32 = 170.0;
/// Width of the value text beside a slider.
pub const VALUE_WIDTH: f32 = 60.0;
/// Width of the page rail.
pub const RAIL_WIDTH: f32 = 240.0;

/// The pages' icons: the prototype's outline icons.
pub mod page_icon {
    use crate::ui::style::panel_icons as art;
    pub const GENERAL: &[u8] = art::SLIDERS;
    pub const FILES: &[u8] = art::FOLDER;
    pub const SAVE: &[u8] = art::SAVE;
    pub const DISPLAY: &[u8] = art::MONITOR;
    pub const DRAFTING: &[u8] = art::RULER;
    pub const MODELING: &[u8] = art::BOX;
    pub const SELECTION: &[u8] = art::POINTER;
    pub const USER: &[u8] = art::USER;
    pub const GRAPHICS: &[u8] = art::CPU;
}

// ── Colours ────────────────────────────────────────────────────────────────

/// The window behind the cards.
pub fn window_color(_: &Theme) -> Color {
    pl::WINDOW()
}

/// The rail: darker than the window.
pub fn rail_color(_: &Theme) -> Color {
    pl::SIDEBAR()
}

/// A card.
pub fn card_color(_: &Theme) -> Color {
    pl::SURFACE()
}

/// The thin line between rows of a card.
pub fn divider_color(_: &Theme) -> Color {
    pl::DIVIDER()
}

/// Selected rail item.
pub fn selected_color(_: &Theme) -> Color {
    pl::SELECTED()
}

// ── Data ───────────────────────────────────────────────────────────────────

/// One setting: what a search reads (`label`, `sysvar`, `desc`) and the
/// control it shows.
pub struct Setting<'a> {
    pub label: String,
    pub sysvar: Option<&'static str>,
    pub desc: Option<String>,
    pub kind: Kind<'a>,
    /// Differs from what is in effect: an accent dot after the name.
    pub changed: bool,
    /// Whether the control stands under the name.
    below: bool,
}

pub enum Kind<'a> {
    /// Name on the left, control on the right.
    Control(Element<'a, Message>),
    /// A paragraph of muted text across the card.
    Note,
    /// Any content across the card.
    Block(Element<'a, Message>),
}

impl<'a> Setting<'a> {
    pub fn new(label: impl Into<String>, control: impl Into<Element<'a, Message>>) -> Self {
        Self {
            label: label.into(),
            sysvar: None,
            desc: None,
            kind: Kind::Control(control.into()),
            changed: false,
            below: false,
        }
    }

    /// Muted text across the card, read by a search like a description.
    pub fn note(desc: impl Into<String>) -> Self {
        Self {
            label: String::new(),
            sysvar: None,
            desc: Some(desc.into()),
            kind: Kind::Note,
            changed: false,
            below: false,
        }
    }

    /// Content across the card; `words` is what a search finds it by.
    pub fn block(words: impl Into<String>, content: impl Into<Element<'a, Message>>) -> Self {
        Self {
            label: words.into(),
            sysvar: None,
            desc: None,
            kind: Kind::Block(content.into()),
            changed: false,
            below: false,
        }
    }

    /// The system variable behind the setting, shown as a small tag.
    pub fn var(mut self, sysvar: &'static str) -> Self {
        self.sysvar = Some(sysvar);
        self
    }

    /// Marked as differing from what is in effect (an accent dot after the
    /// name).
    pub fn changed(mut self, changed: bool) -> Self {
        self.changed = changed;
        self
    }

    /// The control stands under the name and the description, which take the
    /// whole width: for one that is as large as a small panel.
    pub fn below(mut self) -> Self {
        self.below = true;
        self
    }

    /// A muted line under the name.
    pub fn desc(mut self, desc: impl Into<String>) -> Self {
        self.desc = Some(desc.into());
        self
    }
}

/// A group of settings under a heading.
pub struct Section<'a> {
    pub title: String,
    /// Muted words beside the heading.
    pub note: Option<String>,
    /// A button at the right of the heading (a section's Restore Defaults).
    pub action: Option<Element<'a, Message>>,
    pub rows: Vec<Setting<'a>>,
}

impl<'a> Section<'a> {
    pub fn new(title: impl Into<String>, rows: Vec<Setting<'a>>) -> Self {
        Self {
            title: title.into(),
            note: None,
            action: None,
            rows,
        }
    }

    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// A Restore Defaults button that puts back this card alone.
    pub fn restores(self, section: crate::ui::window::options::OptionsSection) -> Self {
        self.action(row_button(
            crate::t!("Restore Defaults"),
            Some(Message::Options(
                crate::ui::window::options::OptionsMsg::RestoreSection(section),
            )),
        ))
    }

    pub fn action(mut self, action: impl Into<Element<'a, Message>>) -> Self {
        self.action = Some(action.into());
        self
    }
}

// ── Search ─────────────────────────────────────────────────────────────────

/// Whether a setting answers a search: the query (trimmed, any case) in its
/// name, system variable, description or section heading. An empty query
/// matches everything.
pub fn matches(
    query: &str,
    section: &str,
    label: &str,
    sysvar: Option<&str>,
    desc: Option<&str>,
) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    let has = |s: &str| s.to_lowercase().contains(&query);
    has(label) || sysvar.is_some_and(has) || desc.is_some_and(has) || has(section)
}

/// The rows of `section` that answer `query`.
pub fn section_hits(query: &str, section: &Section<'_>) -> usize {
    section
        .rows
        .iter()
        .filter(|s| matches(query, &section.title, &s.label, s.sysvar, s.desc.as_deref()))
        .count()
}

/// `text` without a trailing ` (SYSVAR)` (before an optional full stop): the
/// tag beside the name shows it already.
pub fn strip_sysvar(text: &str, sysvar: Option<&str>) -> String {
    let Some(var) = sysvar else {
        return text.to_string();
    };
    let suffix = format!(" ({var})");
    if let Some(rest) = text.strip_suffix(&suffix) {
        return rest.to_string();
    }
    if let Some(rest) = text.strip_suffix(&format!("{suffix}.")) {
        return format!("{rest}.");
    }
    text.to_string()
}

// ── Widgets ────────────────────────────────────────────────────────────────

/// Small monospace tag with the system variable behind a setting.
pub fn sysvar_tag<'a>(name: &'static str) -> Element<'a, Message> {
    pl::sysvar_tag(name)
}

/// On/off switch in the prototype's look; the caller adds `on_toggle`
/// (without it the switch shows as disabled).
pub fn switch<'a>(on: bool) -> toggler::Toggler<'a, Message> {
    toggler(on).size(20).style(switch_style)
}

pub fn switch_style(theme: &Theme, status: toggler::Status) -> toggler::Style {
    pl::toggle_style(theme, status)
}

/// A slider with its value written beside it.
pub fn slider_value<'a>(
    slider: impl Into<Element<'a, Message>>,
    value: impl Into<String>,
) -> Element<'a, Message> {
    pl::slide_row(slider.into(), value.into())
}

/// A plain value on the right of a row.
pub fn value_text<'a>(value: impl Into<String>) -> Element<'a, Message> {
    text(value.into()).size(12).color(pl::MUTED()).into()
}

/// A secondary button on the right of a row.
pub fn row_button<'a>(
    label: impl Into<String>,
    on_press: Option<Message>,
) -> button::Button<'a, Message> {
    button(text(label.into()).size(13))
        .on_press_maybe(on_press)
        .padding([7, 16])
        .style(pl::secondary_style)
}

/// One row of a card.
pub fn setting_row<'a>(setting: Setting<'a>) -> Element<'a, Message> {
    setting_row_at(setting, 16.0)
}

/// [`setting_row`] with `pad_x` either side.
fn setting_row_at<'a>(setting: Setting<'a>, pad_x: f32) -> Element<'a, Message> {
    let pad = iced::Padding::from([10.0, pad_x]);
    let Setting {
        label,
        sysvar,
        desc,
        kind,
        changed,
        below,
    } = setting;
    let (kind, under) = match kind {
        Kind::Control(control) if below => (Kind::Control(Space::new().into()), Some(control)),
        kind => (kind, None),
    };
    let row: Element<'a, Message> = match kind {
        Kind::Control(control) if changed => changed_setting(
            strip_sysvar(&label, sysvar),
            desc.map(|d| strip_sysvar(&d, sysvar)),
            control,
            pad,
        ),
        Kind::Control(control) => pl::setting_at(
            strip_sysvar(&label, sysvar),
            sysvar.map(str::to_string),
            desc.map(|d| strip_sysvar(&d, sysvar)),
            control,
            pad_x,
        ),
        Kind::Note => container(
            text(desc.unwrap_or_default())
                .size(12)
                .color(pl::MUTED())
                .width(Length::Fill),
        )
        .padding(pad)
        .into(),
        Kind::Block(content) => container(content).padding(pad).width(Length::Fill).into(),
    };
    match under {
        Some(control) => {
            column![row, container(control).padding(iced::Padding { top: 2.0, ..pad })].into()
        }
        None => row,
    }
}

/// A row whose value differs from what is in effect: the name with an
/// accent dot after it, the control on the right.
fn changed_setting<'a>(
    label: String,
    desc: Option<String>,
    control: Element<'a, Message>,
    pad: iced::Padding,
) -> Element<'a, Message> {
    let dot = container(Space::new().width(6).height(6)).style(|_: &Theme| container::Style {
        background: Some(iced::Background::Color(pl::ACCENT())),
        border: iced::Border {
            radius: 3.0.into(),
            ..Default::default()
        },
        ..Default::default()
    });
    let title = row![text(label).size(13), dot]
        .spacing(8)
        .align_y(Alignment::Center);
    let mut left = column![title].spacing(3).width(Length::Fill);
    if let Some(d) = desc.filter(|d| !d.is_empty()) {
        left = left.push(text(d).size(12).color(pl::MUTED()));
    }
    row![left, control]
        .spacing(24)
        .align_y(Alignment::Center)
        .padding(pad)
        .into()
}

/// A section as a card: muted heading (with its note and action) above a
/// rounded box, thin inset lines between rows. `heading` replaces the
/// section's title (search results name the page too).
pub fn card<'a>(
    heading: String,
    note: Option<String>,
    action: Option<Element<'a, Message>>,
    rows: Vec<Setting<'a>>,
) -> Element<'a, Message> {
    let mut head = row![text(heading).size(13).color(pl::MUTED())]
        .spacing(10)
        .align_y(Alignment::Center);
    if let Some(note) = note {
        head = head.push(text(note).size(12).color(pl::FAINT()));
    }
    if let Some(action) = action {
        head = head.push(Space::new().width(Length::Fill)).push(action);
    }
    headed_card(container(head), rows)
}

/// A section of a surface: its heading as high as the columns' beside it
/// ([`pl::HEAD_H`]) with a `tag` after it, a line, then the rows with lines
/// between them, without a box (the Customize properties). Without a
/// heading only the rows.
pub fn section_tagged<'a>(
    heading: String,
    tag: Option<Element<'a, Message>>,
    rows: Vec<Setting<'a>>,
) -> Element<'a, Message> {
    if heading.is_empty() && tag.is_none() {
        return section_headed(None, rows);
    }
    let heading = text(heading).size(13).color(pl::MUTED());
    section_headed(Some((heading.into(), tag)), rows)
}

/// [`section_tagged`] that folds shut with a press on its heading, which
/// sends `toggle`; `rows` are those to show.
pub fn section_folding<'a>(
    heading: String,
    open: bool,
    toggle: Message,
    tag: Option<Element<'a, Message>>,
    rows: Vec<Setting<'a>>,
) -> Element<'a, Message> {
    use crate::ui::style::kit_metrics as km;
    let caret = if open {
        crate::ui::icons::themed_arrow_down(km::CARET)
    } else {
        crate::ui::icons::themed_arrow_right(km::CARET)
    };
    let heading = row![caret, text(heading).size(13).color(pl::MUTED())]
        .spacing(6)
        .align_y(Alignment::Center);
    let heading = iced::widget::button(heading)
        .on_press(toggle)
        .padding(0)
        .style(pl::plain);
    section_headed(Some((heading.into(), tag)), rows)
}

/// A flat section: its heading with what comes after it, and its rows.
fn section_headed<'a>(
    heading: Option<(Element<'a, Message>, Option<Element<'a, Message>>)>,
    rows: Vec<Setting<'a>>,
) -> Element<'a, Message> {
    let mut out = column![];
    if let Some((heading, tag)) = heading {
        let mut head = row![heading].spacing(10).align_y(Alignment::Center);
        if let Some(tag) = tag {
            head = head.push(tag);
        }
        out = out
            .push(container(head).center_y(Length::Fixed(pl::HEAD_H)))
            .push(pl::rule());
    }
    let count = rows.len();
    for (index, setting) in rows.into_iter().enumerate() {
        out = out.push(setting_row_at(setting, 0.0));
        if index + 1 < count {
            out = out.push(pl::rule());
        }
    }
    out.width(Length::Fill).into()
}

/// The box of a card under its `head`.
fn headed_card<'a>(
    head: container::Container<'a, Message>,
    rows: Vec<Setting<'a>>,
) -> Element<'a, Message> {
    let count = rows.len();
    let mut body = column![];
    for (index, setting) in rows.into_iter().enumerate() {
        body = body.push(setting_row(setting));
        if index + 1 < count {
            body = body.push(pl::card_divider());
        }
    }
    column![
        head.padding([0, 4]),
        container(body).width(Length::Fill).style(pl::card_style),
    ]
    .spacing(8)
    .into()
}

/// Page title and its one-line hint.
pub fn page_header<'a>(title: String, hint: String) -> Element<'a, Message> {
    pl::page_header(title, hint)
}

/// One page in the rail: accent bar, outline icon and name, and while
/// searching the number of hits.
pub fn rail_item<'a>(
    icon: &'static [u8],
    label: String,
    selected: bool,
    hits: Option<usize>,
    on_press: Message,
) -> Element<'a, Message> {
    let item = pl::nav_item(icon, label, selected, on_press);
    match hits {
        Some(hits) => iced::widget::stack![
            item,
            container(text(hits.to_string()).size(11).color(pl::MUTED()))
                .align_right(Length::Fill)
                .center_y(Length::Fill)
                .padding([0, 12]),
        ]
        .into(),
        None => item,
    }
}

/// The search box at the top of the rail, with a magnifier on the left.
pub fn search_box<'a>(
    placeholder: &str,
    value: &str,
    on_input: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    pl::search(placeholder, value, on_input)
}

/// The rail's background.
pub fn rail_style(theme: &Theme) -> container::Style {
    pl::sidebar(theme)
}

/// The dialog's frame.
pub fn window_style(theme: &Theme) -> container::Style {
    pl::window(theme)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_finds_label_sysvar_description_and_section_in_any_case() {
        let hit = |q| {
            matches(
                q,
                "Selection Modes",
                "Use Shift to add to selection",
                Some("PICKADD"),
                Some("Plain clicks replace"),
            )
        };
        assert!(hit(""));
        assert!(hit("   "));
        assert!(hit("shift"));
        assert!(hit("pickadd"));
        assert!(hit(" PICKADD "));
        assert!(hit("clicks replace"));
        assert!(hit("modes"));
        assert!(!hit("pickbox"));
        assert!(!matches("grid", "Lineweight", "Smooth lines", None, None));
    }

    #[test]
    fn section_hits_count_matching_rows() {
        let section: Section<'_> = Section::new(
            "Crosshair",
            vec![
                Setting::note("Leave the color blank"),
                Setting::block("Crosshair size", Space::new()).var("CURSORSIZE"),
            ],
        );
        assert_eq!(section_hits("cursorsize", &section), 1);
        assert_eq!(section_hits("blank", &section), 1);
        assert_eq!(section_hits("crosshair", &section), 2);
        assert_eq!(section_hits("zoom", &section), 0);
    }

    #[test]
    fn the_tag_replaces_a_trailing_sysvar_in_the_text() {
        assert_eq!(
            strip_sysvar("Keep a .bak copy (ISAVEBAK)", Some("ISAVEBAK")),
            "Keep a .bak copy"
        );
        assert_eq!(
            strip_sysvar("0 turns it off (SAVETIME).", Some("SAVETIME")),
            "0 turns it off."
        );
        assert_eq!(
            strip_sysvar("Show the Quad menu (Shift+F12, QUAD)", Some("QUAD")),
            "Show the Quad menu (Shift+F12, QUAD)"
        );
        assert_eq!(strip_sysvar("Smooth lines", None), "Smooth lines");
    }
}
