//! The View Templates window (VIEWTEMPLATE): the drawing's templates, their
//! scale and rules, and the layers that each rule matches.
//!
//! The window works on a copy of the templates. Apply writes the copy to the
//! drawing in one undo step; `app::commands::view_templates_window` does that.

use document::types::{Color, LineWeight, Transparency};
use document::Handle;
use iced::widget::{column, container, row, text_input, Space};
use iced::{Element, Fill, Length};
use ocs_session::view_template_import::Import;
use ocs_session::view_templates::{matched_layers, new_id, Rule, Settings, Taken, ViewTemplate};

use super::named_selections::shown_rows;
use crate::scene::view::render::{layer_override_color, pack_layer_override_color};
use crate::ui::color_select::{self, ColorExtras};
use crate::ui::dropdown_list::pick_list;
use crate::ui::kit;
use crate::ui::list_keys::{ListKeys, ListView};
use crate::ui::message::Message;
use crate::ui::messages::{ColorPickTarget, ColorWindowMsg};
use crate::ui::modal::ModalSizing;
use crate::ui::properties::{lw_options, LwItem};
use crate::ui::style::form;
use crate::ui::style::{kit_metrics as km, text as ui_text};

/// What the window sends.
#[derive(Debug, Clone)]
pub enum ViewTemplatesMsg {
    Select(usize),
    ListScrolled(ListView),
    New,
    /// A template from the layer state of this name.
    FromState(String),
    /// Pick a drawing to import templates from.
    Import,
    /// The picked drawing. The number is that of the import, so that an answer
    /// to an older one is dropped.
    #[cfg(not(target_arch = "wasm32"))]
    ImportPicked(i64, std::path::PathBuf),
    /// The name of the drawing and what it offers.
    ImportRead(i64, String, Result<std::sync::Arc<Import>, String>),
    Delete,
    Name(String),
    Scale(Option<String>),
    SelectRule(usize),
    /// The rules or the layers were scrolled: the offset and the height.
    RulesScrolled(f32, f32),
    LayersScrolled(f32, f32),
    AddRule,
    RemoveRule,
    MoveRule {
        up: bool,
    },
    Pattern(String),
    Action(Action),
    /// A check box that says whether the rule sets a property.
    SetColor(bool),
    SetLinetype(bool),
    SetLineweight(bool),
    SetTransparency(bool),
    ColorToggle,
    Color(Color),
    Linetype(Handle),
    Lineweight(LineWeight),
    Transparency(Transparency),
    Apply,
}

/// What a rule does with its layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Freeze,
    Show,
    Override,
}

impl Action {
    fn of(settings: &Settings) -> Self {
        match settings.frozen {
            Some(true) => Self::Freeze,
            Some(false) => Self::Show,
            None => Self::Override,
        }
    }

    fn label(self) -> String {
        match self {
            Self::Freeze => crate::t!("Freeze"),
            Self::Show => crate::t!("Show"),
            Self::Override => crate::t!("Override"),
        }
        .into_owned()
    }
}

/// Why the templates cannot be applied as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// A template without a name, or two with the same one.
    Name,
    /// A rule without a pattern.
    Pattern,
}

/// The viewports that follow one template.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Linked {
    pub template: i64,
    pub viewports: usize,
    pub with_exceptions: usize,
}

/// What the window shows of the drawing itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawing {
    pub layers: Vec<String>,
    pub linetypes: Vec<(Handle, String)>,
    pub scales: Vec<String>,
    pub states: Vec<String>,
    pub linked: Vec<Linked>,
}

#[derive(Debug, Default)]
pub struct State {
    /// The templates as the drawing had them when the copy was made.
    base: Vec<ViewTemplate>,
    templates: Vec<ViewTemplate>,
    selected: Option<usize>,
    rule: Option<usize>,
    drawing: Drawing,
    /// The layers of each rule of the selected template. Worked out when one of
    /// them changes, because a frame has no time for many rules and layers.
    matched: Vec<Vec<(usize, Taken)>>,
    /// What was imported, for the linetypes and scales that Apply brings.
    imports: Vec<std::sync::Arc<Import>>,
    /// Linetypes that the drawing lacks: the handle that stands for one in the
    /// rules until Apply, its name, and the import it is in.
    brought: Vec<(Handle, String, usize)>,
    /// What an import did, until the next edit.
    note: Option<String>,
    color_open: bool,
    /// Up and Down in the list of templates.
    pub list_keys: ListKeys,
    rules_scroll: (f32, f32),
    layers_scroll: (f32, f32),
}

impl State {
    pub fn new(templates: Vec<ViewTemplate>, drawing: Drawing) -> Self {
        let mut state = Self {
            base: templates.clone(),
            drawing,
            ..Default::default()
        };
        state.templates = templates;
        state.select((!state.templates.is_empty()).then_some(0));
        state
    }

    pub fn base(&self) -> &[ViewTemplate] {
        &self.base
    }

    pub fn templates(&self) -> &[ViewTemplate] {
        &self.templates
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn matched(&self) -> &[Vec<(usize, Taken)>] {
        &self.matched
    }

    pub fn drawing(&self) -> &Drawing {
        &self.drawing
    }

    /// Whether the copy holds a change that the drawing does not have.
    pub fn changed(&self) -> bool {
        self.templates != self.base
    }

    pub fn set_drawing(&mut self, drawing: Drawing) {
        let layers = drawing.layers != self.drawing.layers;
        self.drawing = drawing;
        if layers {
            self.match_layers();
        }
    }

    /// Takes the drawing's templates again and keeps the selection.
    pub fn reload(&mut self, templates: Vec<ViewTemplate>) {
        let id = self.template().map(|template| template.id);
        let rule = self.rule;
        self.base.clone_from(&templates);
        self.templates = templates;
        self.imports.clear();
        self.brought.clear();
        let same = self.templates.iter().position(|one| Some(one.id) == id);
        self.select(same.or((!self.templates.is_empty()).then_some(0)));
        if same.is_some() {
            self.rule = rule.filter(|rule| *rule < self.matched.len()).or(self.rule);
        }
    }

    /// Adds `template` with a name that no other has, and selects it.
    pub fn add(&mut self, mut template: ViewTemplate) {
        let wanted = template.name.clone();
        let mut number = 2;
        while self
            .templates
            .iter()
            .any(|other| same_name(&other.name, &template.name))
        {
            template.name = format!("{wanted} {number}");
            number += 1;
        }
        self.templates.push(template);
        self.select(Some(self.templates.len() - 1));
    }

    /// Takes over the templates of another drawing. One with the name of a
    /// template here gives that its rules and its scale, so the viewports that
    /// follow it stay linked. Returns how many are new, replaced, and the same.
    pub fn import(&mut self, from: std::sync::Arc<Import>) -> [usize; 3] {
        let source = self.imports.len();
        self.imports.push(from.clone());
        let mut counts = [0; 3];
        let mut first = None;
        for template in &from.templates {
            let mut template = template.clone();
            for rule in &mut template.rules {
                let handle = rule.settings.linetype;
                rule.settings.linetype = handle
                    .and_then(|handle| from.linetype_name(handle))
                    .map(|name| self.linetype_here(name, source));
            }
            let mut mine = self.templates.iter();
            let at = mine.position(|own| same_name(&own.name, &template.name));
            let at = if let Some(at) = at {
                let own = &mut self.templates[at];
                template.id = own.id;
                template.name.clone_from(&own.name);
                counts[if *own == template { 2 } else { 1 }] += 1;
                *own = template;
                at
            } else {
                template.id = new_id();
                self.templates.push(template);
                counts[0] += 1;
                self.templates.len() - 1
            };
            first = first.or(Some(at));
        }
        if first.is_some() {
            self.select(first);
        }
        counts
    }

    /// The handle of the linetype `name`, or one that stands for it until Apply
    /// makes it from the import `source`.
    fn linetype_here(&mut self, name: &str, source: usize) -> Handle {
        let is = |other: &str| other.eq_ignore_ascii_case(name);
        let mut own = self.drawing.linetypes.iter();
        if let Some((handle, _)) = own.find(|(_, own)| is(own)) {
            return *handle;
        }
        if let Some((handle, _, from)) = self.brought.iter_mut().find(|(_, own, _)| is(own)) {
            // The newest import counts, as for the scales.
            *from = source;
            return *handle;
        }
        // From the far end of the handles, which no drawing reaches.
        let handle = Handle::new(u64::MAX - self.brought.len() as u64);
        self.brought.push((handle, name.to_string(), source));
        handle
    }

    /// The import and the name of a linetype that `handle` only stands for.
    pub fn brought_linetype(&self, handle: Handle) -> Option<(&Import, &str)> {
        let (_, name, source) = self.brought.iter().find(|(own, ..)| *own == handle)?;
        Some((self.imports.get(*source)?, name))
    }

    /// The imports, the newest first.
    pub fn imports(&self) -> impl Iterator<Item = &Import> {
        self.imports.iter().rev().map(|import| &**import)
    }

    /// The linetypes to pick from: the drawing's, and those that Apply brings.
    fn linetypes(&self) -> impl Iterator<Item = (Handle, &str)> {
        let own = self.drawing.linetypes.iter();
        own.map(|(handle, name)| (*handle, name.as_str())).chain(
            self.brought
                .iter()
                .map(|(handle, name, _)| (*handle, name.as_str())),
        )
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    pub fn set_note(&mut self, note: String) {
        self.note = Some(note);
    }

    pub fn problem(&self) -> Option<Problem> {
        let mut names = std::collections::HashSet::new();
        for template in &self.templates {
            let name = template.name.trim().to_lowercase();
            if name.is_empty() || !names.insert(name) {
                return Some(Problem::Name);
            }
        }
        let mut rules = self.templates.iter().flat_map(|template| &template.rules);
        rules
            .any(|rule| rule.pattern.trim().is_empty())
            .then_some(Problem::Pattern)
    }

    fn select(&mut self, index: Option<usize>) {
        self.selected = index;
        self.rule = self
            .template()
            .and_then(|template| (!template.rules.is_empty()).then_some(0));
        self.color_open = false;
        self.rules_scroll.0 = 0.0;
        self.layers_scroll.0 = 0.0;
        self.match_layers();
    }

    fn select_rule(&mut self, index: Option<usize>) {
        self.rule = index;
        self.color_open = false;
        self.layers_scroll.0 = 0.0;
    }

    fn template(&self) -> Option<&ViewTemplate> {
        self.templates.get(self.selected?)
    }

    fn template_mut(&mut self) -> Option<&mut ViewTemplate> {
        self.templates.get_mut(self.selected?)
    }

    fn rule_mut(&mut self) -> Option<&mut Rule> {
        let rule = self.rule?;
        self.template_mut()?.rules.get_mut(rule)
    }

    fn match_layers(&mut self) {
        self.matched = match self.template() {
            Some(template) => matched_layers(&template.rules, &self.drawing.layers),
            None => Vec::new(),
        };
    }

    /// Changes the settings of the selected rule.
    fn set(&mut self, change: impl FnOnce(&mut Settings)) {
        if let Some(rule) = self.rule_mut() {
            change(&mut rule.settings);
            self.match_layers();
        }
    }

    /// Applies a message that only edits the copy. Hands back the messages
    /// that need the drawing.
    pub fn edit(&mut self, msg: ViewTemplatesMsg) -> Option<ViewTemplatesMsg> {
        use ViewTemplatesMsg as Msg;
        if !matches!(
            msg,
            Msg::Select(_)
                | Msg::SelectRule(_)
                | Msg::ListScrolled(_)
                | Msg::RulesScrolled(..)
                | Msg::LayersScrolled(..)
        ) {
            self.note = None;
        }
        match msg {
            Msg::Select(index) => {
                self.list_keys.active = true;
                if index < self.templates.len() && self.selected != Some(index) {
                    self.select(Some(index));
                }
            }
            Msg::ListScrolled(view) => self.list_keys.view = Some(view),
            Msg::New => self.add(ViewTemplate {
                id: new_id(),
                name: crate::t!("View template").into_owned(),
                ..Default::default()
            }),
            Msg::Delete => {
                let index = self
                    .selected
                    .filter(|index| *index < self.templates.len())?;
                self.templates.remove(index);
                let last = self.templates.len().checked_sub(1);
                self.select(last.map(|last| index.min(last)));
            }
            Msg::Name(name) => {
                self.list_keys.active = false;
                if let Some(template) = self.template_mut() {
                    template.name = name;
                }
            }
            Msg::Scale(scale) => {
                if let Some(template) = self.template_mut() {
                    template.scale = scale;
                }
            }
            Msg::SelectRule(index) => {
                self.list_keys.active = false;
                if index < self.matched.len() && self.rule != Some(index) {
                    self.select_rule(Some(index));
                }
            }
            Msg::RulesScrolled(offset, height) => self.rules_scroll = (offset, height),
            Msg::LayersScrolled(offset, height) => self.layers_scroll = (offset, height),
            Msg::AddRule => {
                let at = self.rule.map_or(0, |rule| rule + 1);
                if let Some(template) = self.template_mut() {
                    let at = at.min(template.rules.len());
                    template.rules.insert(
                        at,
                        Rule {
                            pattern: String::new(),
                            settings: Settings {
                                frozen: Some(true),
                                ..Default::default()
                            },
                        },
                    );
                    self.select_rule(Some(at));
                    self.match_layers();
                }
            }
            Msg::RemoveRule => {
                let rule = self.rule?;
                if let Some(template) = self.template_mut() {
                    template.rules.remove(rule);
                    let last = template.rules.len().checked_sub(1);
                    self.select_rule(last.map(|last| rule.min(last)));
                    self.match_layers();
                }
            }
            Msg::MoveRule { up } => {
                let from = self.rule?;
                let to = if up {
                    from.checked_sub(1)
                } else {
                    Some(from + 1)
                };
                let to = to.filter(|to| *to < self.matched.len());
                if let (Some(to), Some(template)) = (to, self.template_mut()) {
                    template.rules.swap(from, to);
                    self.select_rule(Some(to));
                    self.match_layers();
                }
            }
            Msg::Pattern(pattern) => {
                self.list_keys.active = false;
                if let Some(rule) = self.rule_mut() {
                    rule.pattern = pattern;
                    self.layers_scroll.0 = 0.0;
                    self.match_layers();
                }
            }
            Msg::Action(action) => self.set(|settings| {
                if Action::of(settings) != action {
                    *settings = Settings {
                        frozen: match action {
                            Action::Freeze => Some(true),
                            Action::Show => Some(false),
                            Action::Override => None,
                        },
                        ..Default::default()
                    };
                }
            }),
            Msg::SetColor(on) => {
                self.color_open = false;
                self.set(|settings| {
                    settings.color = on
                        .then(|| pack_layer_override_color(&Color::from_index(7)))
                        .flatten();
                });
            }
            Msg::SetLinetype(on) => {
                let linetypes = &self.drawing.linetypes;
                let continuous = linetypes
                    .iter()
                    .find(|(_, name)| name.eq_ignore_ascii_case("Continuous"))
                    .or(linetypes.first())
                    .map(|(handle, _)| *handle);
                self.set(|settings| settings.linetype = continuous.filter(|_| on));
            }
            Msg::SetLineweight(on) => self.set(|settings| {
                settings.lineweight = on.then(|| i32::from(LineWeight::Default.value()));
            }),
            Msg::SetTransparency(on) => self.set(|settings| {
                settings.transparency =
                    on.then(|| pack_transparency(Transparency::from_percent(0.0)));
            }),
            Msg::ColorToggle => self.color_open = !self.color_open,
            Msg::Color(color) => {
                self.color_open = false;
                if let Some(packed) = pack_layer_override_color(&color) {
                    self.set(|settings| settings.color = Some(packed));
                }
            }
            Msg::Linetype(handle) => self.set(|settings| settings.linetype = Some(handle)),
            Msg::Lineweight(weight) => {
                self.set(|settings| settings.lineweight = Some(i32::from(weight.value())));
            }
            Msg::Transparency(value) => {
                self.set(|settings| settings.transparency = Some(pack_transparency(value)));
            }
            Msg::FromState(_) | Msg::Import | Msg::ImportRead(..) | Msg::Apply => {
                return Some(msg);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Msg::ImportPicked(..) => return Some(msg),
        }
        None
    }
}

/// `value` as a layer override stores it: the opacity under "by alpha".
fn pack_transparency(value: Transparency) -> i32 {
    (0x0200_0000 | u32::from(255 - value.alpha())) as i32
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The id of the list of templates, to scroll it to the row an arrow key
/// reaches.
pub fn list_id() -> iced::widget::Id {
    iced::widget::Id::new("view-templates-list")
}

fn msg(message: ViewTemplatesMsg) -> Message {
    Message::ViewTemplates(message)
}

/// A value of a drop-down list with the text it shows.
#[derive(Debug, Clone, PartialEq)]
struct Choice<T> {
    value: T,
    label: String,
}

fn choice<T>(value: T, label: impl Into<String>) -> Choice<T> {
    Choice {
        value,
        label: label.into(),
    }
}

/// A drop-down list of `choices` that sends `on_select`.
fn choices<'a, T: Clone + PartialEq + 'a>(
    current: Option<Choice<T>>,
    choices: Vec<Choice<T>>,
    on_select: impl Fn(T) -> ViewTemplatesMsg + 'a,
) -> Element<'a, Message> {
    pick_list(current, choices, |choice: &Choice<T>| choice.label.clone())
        .on_select(move |choice| msg(on_select(choice.value)))
        .text_size(ui_text::UI_SMALL)
        .padding([2, 6])
        .width(Fill)
        .into()
}

/// The rows of `all` in view, with room for the rest above and below.
fn visible<'a, T>(
    all: &[T],
    (offset, height): (f32, f32),
    row: impl Fn(usize, &T) -> Element<'a, Message>,
) -> Element<'a, Message> {
    let shown = shown_rows(all.len(), offset, height);
    let mut list = column![Space::new().height(shown.start as f32 * km::ROW_H)];
    for index in shown.clone() {
        list = list.push(row(index, &all[index]));
    }
    list.push(Space::new().height((all.len() - shown.end) as f32 * km::ROW_H))
        .into()
}

fn boxed<'a>(content: Element<'a, Message>, sizing: ModalSizing) -> Element<'a, Message> {
    container(content)
        .width(sizing.width)
        .height(sizing.height)
        .style(|theme: &iced::Theme| container::Style {
            border: iced::Border {
                color: theme.palette().background.neutral.color,
                width: km::line(),
                radius: 0.0.into(),
            },
            ..Default::default()
        })
        .into()
}

/// The window.
pub fn view<'a>(state: &'a State, sizing: ModalSizing) -> Element<'a, Message> {
    let hint = match state.problem() {
        Some(Problem::Name) => crate::t!("Each template needs a name of its own.").into_owned(),
        Some(Problem::Pattern) => {
            crate::t!("Each rule needs a layer name or a pattern.").into_owned()
        }
        None if state.changed() => {
            crate::t!("The drawing changes when you choose Apply.").into_owned()
        }
        None => String::new(),
    };
    let hint = match state.note() {
        Some(note) => format!("{note} {hint}").trim_end().to_string(),
        None => hint,
    };
    let can_apply = state.changed() && state.problem().is_none();
    let apply = form::on_enter_maybe(can_apply.then(|| msg(ViewTemplatesMsg::Apply)));
    let footer = row![
        // The name of an imported drawing can be long: the buttons stay.
        container(kit::value_text(hint, true)).width(sizing.width),
        form::dialog_button_styled_opt(crate::t!("Apply"), apply, iced::widget::button::primary),
        form::dialog_button(crate::t!("Close"), Message::CloseModal, false),
    ]
    .spacing(8)
    .align_y(iced::Center);
    let details: Element<'a, Message> = match state.template() {
        Some(template) => details(state, template, sizing),
        None => container(kit::empty_state(crate::t!(
            "No view templates. Choose New, or make one from a layer state."
        )))
        .width(sizing.width)
        .height(sizing.height)
        .into(),
    };
    container(
        column![
            row![templates(state, sizing), details]
                .spacing(10)
                .height(sizing.height),
            footer,
        ]
        .spacing(10),
    )
    .padding(12)
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

/// The list of templates and its buttons.
fn templates<'a>(state: &'a State, sizing: ModalSizing) -> Element<'a, Message> {
    let list = column(state.templates.iter().enumerate().map(|(index, template)| {
        kit::list_row(vec![(kit::text_cell(template.name.clone(), false), Fill)])
            .selected(state.selected == Some(index))
            .on_press(msg(ViewTemplatesMsg::Select(index)))
            .view()
    }));
    let list = kit::scroll_area_with_id(list, list_id(), |viewport| {
        msg(ViewTemplatesMsg::ListScrolled(ListView::from_viewport(
            viewport,
        )))
    });
    let states: Vec<Choice<String>> = state
        .drawing
        .states
        .iter()
        .map(|name| choice(name.clone(), name.clone()))
        .collect();
    let from_state = pick_list(None::<Choice<String>>, states, |choice: &Choice<String>| {
        choice.label.clone()
    })
    .placeholder(crate::t!("From layer state…").into_owned())
    .on_select(|choice| msg(ViewTemplatesMsg::FromState(choice.value)))
    .text_size(ui_text::UI_SMALL)
    .padding([2, 6])
    .width(Fill);
    column![
        boxed(
            list,
            ModalSizing {
                width: Fill,
                height: sizing.height
            }
        ),
        row![
            kit::text_button(
                crate::t!("New").into_owned(),
                Some(msg(ViewTemplatesMsg::New)),
                false
            ),
            kit::text_button(
                crate::t!("Delete").into_owned(),
                state.selected.map(|_| msg(ViewTemplatesMsg::Delete)),
                false,
            ),
        ]
        .spacing(km::TOOL_GAP),
        from_state,
        kit::text_button(
            crate::t!("Import…").into_owned(),
            Some(msg(ViewTemplatesMsg::Import)),
            false
        ),
    ]
    .spacing(6)
    .width(Length::Fixed(200.0))
    .height(sizing.height)
    .into()
}

/// Name, scale, rules and layers of the selected template.
fn details<'a>(
    state: &'a State,
    template: &'a ViewTemplate,
    sizing: ModalSizing,
) -> Element<'a, Message> {
    let mut scales = vec![choice(None, crate::t!("Not set"))];
    scales.extend(
        state
            .drawing
            .scales
            .iter()
            .map(|name| choice(Some(name.clone()), name.clone())),
    );
    let scale = match &template.scale {
        Some(name) => choice(Some(name.clone()), name.clone()),
        None => scales[0].clone(),
    };
    let head = row![
        kit::value_text(crate::t!("Name"), false),
        text_input("", &template.name)
            .on_input(|text| msg(ViewTemplatesMsg::Name(text)))
            .size(ui_text::UI_SMALL)
            .padding([2, 6])
            .width(Length::FillPortion(3)),
        kit::value_text(crate::t!("Scale"), false),
        container(choices(Some(scale), scales, ViewTemplatesMsg::Scale))
            .width(Length::FillPortion(2)),
    ]
    .spacing(8)
    .align_y(iced::Center);

    let list: Element<'a, Message> = if template.rules.is_empty() {
        kit::empty_state(crate::t!("No rules. Choose Add."))
    } else {
        kit::scroll_area_reporting(
            visible(&template.rules, state.rules_scroll, |index, rule| {
                rule_row(state, index, rule)
            }),
            |viewport| {
                msg(ViewTemplatesMsg::RulesScrolled(
                    viewport.absolute_offset().y,
                    viewport.bounds().height,
                ))
            },
        )
    };
    let rule_button = |label: std::borrow::Cow<'static, str>, on: bool, message| {
        kit::text_button(label.into_owned(), on.then(|| msg(message)), false)
    };
    let picked = state.rule;
    let buttons = row![
        rule_button(crate::t!("Add"), true, ViewTemplatesMsg::AddRule),
        rule_button(
            crate::t!("Remove"),
            picked.is_some(),
            ViewTemplatesMsg::RemoveRule
        ),
        rule_button(
            crate::t!("Up"),
            picked.is_some_and(|rule| rule > 0),
            ViewTemplatesMsg::MoveRule { up: true },
        ),
        rule_button(
            crate::t!("Down"),
            picked.is_some_and(|rule| rule + 1 < template.rules.len()),
            ViewTemplatesMsg::MoveRule { up: false },
        ),
    ]
    .spacing(km::TOOL_GAP);

    let mut body = column![
        head,
        // As far in as the rows of the list.
        container(kit::column_header(vec![
            kit::column("", Length::Fixed(NUMBER_W)),
            kit::column(crate::t!("Action"), Length::Fixed(ACTION_W)),
            kit::column(crate::t!("Pattern"), Length::FillPortion(3)),
            kit::column(crate::t!("Layers"), Length::FillPortion(2)),
            kit::column("", Length::FillPortion(3)),
        ]))
        .padding(
            iced::Padding::ZERO
                .left(km::GRID_INSET_L)
                .right(km::GRID_INSET_R)
        ),
        boxed(
            list,
            ModalSizing {
                width: sizing.width,
                height: portion(sizing, 3)
            }
        ),
        buttons,
    ]
    .spacing(6);
    if let Some((index, rule)) = picked.and_then(|index| Some((index, template.rules.get(index)?)))
    {
        body = body
            .push(rule_fields(state, rule))
            .push(kit::value_text(
                crate::tf!("Layers of rule {number}", number = index + 1),
                false,
            ))
            .push(boxed(
                rule_layers(state, index),
                ModalSizing {
                    width: sizing.width,
                    height: portion(sizing, 2),
                },
            ));
    }
    let linked = state
        .drawing
        .linked
        .iter()
        .find(|linked| linked.template == template.id)
        .copied()
        .unwrap_or_default();
    let (count, exceptions) = (linked.viewports, linked.with_exceptions);
    body.push(kit::value_text(
        crate::tf!("Linked viewports: {count}, {exceptions} with exceptions"),
        true,
    ))
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

const NUMBER_W: f32 = 32.0;
const ACTION_W: f32 = 80.0;

/// `part` shares of the height, once the window has its size.
fn portion(sizing: ModalSizing, part: u16) -> Length {
    match sizing.height {
        Length::Fill => Length::FillPortion(part),
        other => other,
    }
}

fn rule_row<'a>(state: &State, index: usize, rule: &Rule) -> Element<'a, Message> {
    let layers = state.matched.get(index).map_or(&[][..], Vec::as_slice);
    let taken = layers
        .iter()
        .filter(|(_, taken)| matches!(taken, Taken::Fully(_)))
        .count();
    let count = layers.len();
    let layers = if taken > 0 {
        crate::tf!("{count}, {taken} taken over").into_owned()
    } else {
        count.to_string()
    };
    kit::list_row(vec![
        (
            kit::text_cell((index + 1).to_string(), true),
            Length::Fixed(NUMBER_W),
        ),
        (
            kit::text_cell(Action::of(&rule.settings).label(), false),
            Length::Fixed(ACTION_W),
        ),
        (
            kit::text_cell(rule.pattern.clone(), false),
            Length::FillPortion(3),
        ),
        (kit::text_cell(layers, false), Length::FillPortion(2)),
        (
            kit::text_cell(summary(state, &rule.settings), true),
            Length::FillPortion(3),
        ),
    ])
    .selected(state.rule == Some(index))
    .on_press(msg(ViewTemplatesMsg::SelectRule(index)))
    .view()
}

/// The overrides of a rule in one line.
fn summary(state: &State, settings: &Settings) -> String {
    let mut parts = Vec::new();
    if let Some(color) = settings.color {
        parts.push(color_select::color_display_name(layer_override_color(
            color,
        )));
    }
    if let Some(handle) = settings.linetype {
        parts.push(linetype_name(state, handle));
    }
    if let Some(weight) = settings.lineweight {
        parts.push(LwItem(lineweight(weight)).to_string());
    }
    if let Some(value) = settings.transparency {
        parts.push(percent(unpack_transparency(value)));
    }
    parts.join(", ")
}

/// The name of a linetype; a `?` for one that the drawing lacks.
fn linetype_name(state: &State, handle: Handle) -> String {
    let found = state.linetypes().find(|(own, _)| *own == handle);
    found.map_or_else(|| "?".to_string(), |(_, name)| name.to_string())
}

fn lineweight(value: i32) -> LineWeight {
    i16::try_from(value).map_or(LineWeight::Default, LineWeight::from_value)
}

fn unpack_transparency(value: i32) -> Transparency {
    Transparency::from_alpha_value(value as u32)
}

fn percent(value: Transparency) -> String {
    format!("{}%", value.as_percent_points())
}

/// The fields of the selected rule.
fn rule_fields<'a>(state: &'a State, rule: &'a Rule) -> Element<'a, Message> {
    let action = Action::of(&rule.settings);
    let actions = [Action::Freeze, Action::Show, Action::Override]
        .map(|action| choice(action, action.label()))
        .to_vec();
    let line = row![
        container(choices(
            Some(choice(action, action.label())),
            actions,
            ViewTemplatesMsg::Action,
        ))
        .width(Length::Fixed(130.0)),
        text_input(
            crate::t!("Layer name, or a pattern such as E-*").as_ref(),
            &rule.pattern
        )
        .on_input(|text| msg(ViewTemplatesMsg::Pattern(text)))
        .size(ui_text::UI_SMALL)
        .padding([2, 6])
        .width(Fill),
    ]
    .spacing(8)
    .align_y(iced::Center);
    match action {
        Action::Freeze => line.into(),
        Action::Show => column![
            line,
            kit::value_text(
                crate::t!("A layer that is off or frozen in the whole drawing stays hidden."),
                true,
            ),
        ]
        .spacing(4)
        .into(),
        Action::Override => column![line, overrides(state, &rule.settings)]
            .spacing(4)
            .into(),
    }
}

/// A check box for each property that a rule can override, with its value.
fn overrides<'a>(state: &'a State, settings: &Settings) -> Element<'a, Message> {
    let field = |label: std::borrow::Cow<'static, str>, on: bool, toggle, value| {
        container(kit::form::check_row(
            label.into_owned(),
            on,
            Some(msg(toggle)),
            value,
        ))
        .width(Length::FillPortion(1))
    };
    let color: Element<'a, Message> = match settings.color.map(layer_override_color) {
        Some(color) => color_select::color_selector(
            color,
            state.color_open,
            ColorExtras::default(),
            |color| msg(ViewTemplatesMsg::Color(color)),
            msg(ViewTemplatesMsg::ColorToggle),
            Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
                ColorPickTarget::ViewTemplateRule,
                color,
            )),
        ),
        None => Space::new().into(),
    };
    let linetype: Element<'a, Message> = match settings.linetype {
        Some(handle) => choices(
            Some(choice(handle, linetype_name(state, handle))),
            state
                .linetypes()
                .map(|(handle, name)| choice(handle, name))
                .collect(),
            ViewTemplatesMsg::Linetype,
        ),
        None => Space::new().into(),
    };
    let weight: Element<'a, Message> = match settings.lineweight.map(lineweight) {
        Some(current) => {
            // A layer cannot be ByLayer or ByBlock.
            let weights = lw_options()
                .into_iter()
                .filter(|item| !matches!(item.0, LineWeight::ByLayer | LineWeight::ByBlock))
                .map(|item| choice(item.0, item.to_string()))
                .collect();
            choices(
                Some(choice(current, LwItem(current).to_string())),
                weights,
                ViewTemplatesMsg::Lineweight,
            )
        }
        None => Space::new().into(),
    };
    let transparency: Element<'a, Message> = match settings.transparency.map(unpack_transparency) {
        Some(current) => {
            let steps = (0..=90)
                .step_by(10)
                .map(|points| Transparency::from_percent_points(f64::from(points)))
                .map(|value| choice(value, percent(value)))
                .collect();
            choices(
                Some(choice(current, percent(current))),
                steps,
                ViewTemplatesMsg::Transparency,
            )
        }
        None => Space::new().into(),
    };
    let on = settings;
    column![
        row![
            field(
                crate::t!("Color"),
                on.color.is_some(),
                ViewTemplatesMsg::SetColor(on.color.is_none()),
                color,
            ),
            field(
                crate::t!("Lineweight"),
                on.lineweight.is_some(),
                ViewTemplatesMsg::SetLineweight(on.lineweight.is_none()),
                weight,
            ),
        ]
        .spacing(16),
        row![
            field(
                crate::t!("Linetype"),
                on.linetype.is_some(),
                ViewTemplatesMsg::SetLinetype(on.linetype.is_none()),
                linetype,
            ),
            field(
                crate::t!("Transparency"),
                on.transparency.is_some(),
                ViewTemplatesMsg::SetTransparency(on.transparency.is_none()),
                transparency,
            ),
        ]
        .spacing(16),
    ]
    .spacing(6)
    .into()
}

/// The layers of the rule at `index`, and which a lower rule takes over.
fn rule_layers<'a>(state: &'a State, index: usize) -> Element<'a, Message> {
    let layers = state.matched.get(index).map_or(&[][..], Vec::as_slice);
    if layers.is_empty() {
        return kit::empty_state(crate::t!("No layer matches this rule."));
    }
    let list = visible(layers, state.layers_scroll, |_, (layer, taken)| {
        let note = match taken {
            Taken::No => String::new(),
            Taken::Partly(rule) => {
                crate::tf!("partly taken over by rule {number}", number = rule + 1).into_owned()
            }
            Taken::Fully(rule) => {
                crate::tf!("taken over by rule {number}", number = rule + 1).into_owned()
            }
        };
        let name = state
            .drawing
            .layers
            .get(*layer)
            .cloned()
            .unwrap_or_default();
        let over = matches!(taken, Taken::Fully(_));
        kit::list_row(vec![
            (kit::text_cell(name, over), Length::FillPortion(1)),
            (kit::text_cell(note, true), Length::FillPortion(1)),
        ])
        .view()
    });
    kit::scroll_area_reporting(list, |viewport| {
        msg(ViewTemplatesMsg::LayersScrolled(
            viewport.absolute_offset().y,
            viewport.bounds().height,
        ))
    })
}
