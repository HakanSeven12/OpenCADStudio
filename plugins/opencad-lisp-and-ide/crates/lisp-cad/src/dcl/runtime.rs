//! DCL dialogs at run time: `load_dialog`, `new_dialog`, `start_dialog`,
//! `action_tile` and the other dialog functions, drawn with the host's dialog
//! controls.
//!
//! The tiles live here. The host is told what to draw, sends an event for each
//! use of a control, and gets back the values the actions changed.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};

use lisp_core::ast::Symbol;
use lisp_core::{Env, LispError, Value};

use super::lower::{is_primitive_tile, resolve_tile, strip_mnemonic, MAX_DCL_TILES};
use super::parser::{parse_dcl_str, DclTile, DclValue, MAX_DCL_DEPTH};
use super::stdlib::builtin_prototypes;
use crate::bridge::CadBridge;
use crate::ui_types::{
    DialogActionResponse, DialogControl, DialogDef, DialogEvent, DialogResponse, DialogRow, DialogValue,
    HorizontalAlign, TextStyle, VerticalAlign,
};

/// Pixels per unit of a tile's `width` and `height`, for pictures.
const IMAGE_UNIT: (f64, f64) = (6.0, 13.0);
/// Pixels per character, for the width of the dialog.
const CHAR_WIDTH: f32 = 7.0;

#[derive(Clone, Copy)]
struct Shape {
    line: bool,
    a: [i64; 4],
    color: i64,
}

#[derive(Default)]
struct Tile {
    kind: String,
    key: String,
    /// The host control's id.
    id: String,
    attrs: HashMap<String, DclValue>,
    children: Vec<usize>,
    /// The cluster of a radio button; the buttons of a cluster.
    cluster: Option<usize>,
    radios: Vec<usize>,
    value: String,
    list: Vec<String>,
    disabled: bool,
    action: Option<String>,
    data: String,
    shapes: Vec<Shape>,
    /// An edit box whose action has not run for the text typed last.
    edited: bool,
}

impl Tile {
    fn text(&self, attr: &str) -> Option<String> {
        self.attrs.get(attr).map(attr_string)
    }
    fn num(&self, attr: &str) -> Option<f64> {
        self.attrs.get(attr).and_then(|v| match v {
            DclValue::Str(s) => s.trim().parse().ok(),
            v => v.as_f64(),
        })
    }
    fn flag(&self, attr: &str) -> bool {
        self.attrs.get(attr).and_then(DclValue::as_bool).unwrap_or(false)
    }
    fn label(&self) -> String {
        strip_mnemonic(&self.text("label").unwrap_or_default())
    }
    fn multi(&self) -> bool {
        self.flag("multiple_select")
    }
    fn is_cancel(&self) -> bool {
        self.key == "cancel" || self.flag("is_cancel")
    }
    fn indices(&self) -> Vec<usize> {
        let mut out: Vec<usize> = self
            .value
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .filter(|&i| i < self.list.len())
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
    /// The list's lines, with the columns of a tabbed list spaced out.
    fn lines(&self) -> Vec<String> {
        let stops: Vec<usize> = self
            .text("tabs")
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect();
        self.list.iter().map(|s| expand_tabs(s, &stops)).collect()
    }
    fn image_size(&self) -> (i64, i64) {
        let w = self.num("width").map(|w| w * IMAGE_UNIT.0);
        let h = self.num("height").map(|h| h * IMAGE_UNIT.1);
        let aspect = self.num("aspect_ratio").filter(|a| *a > 0.0);
        let (w, h) = match (w, h, aspect) {
            (Some(w), Some(h), _) => (w, h),
            (Some(w), None, Some(a)) => (w, w / a),
            (None, Some(h), Some(a)) => (h * a, h),
            (w, h, _) => (w.unwrap_or(60.0), h.unwrap_or(39.0)),
        };
        (w.clamp(4.0, 2000.0) as i64, h.clamp(4.0, 2000.0) as i64)
    }
    fn svg(&self) -> String {
        let (w, h) = self.image_size();
        let mut s = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">"
        );
        if let Some(c) = self.attrs.get("color").and_then(image_color) {
            s += &format!("<rect width=\"{w}\" height=\"{h}\" fill=\"{}\"/>", css_color(c));
        }
        for p in &self.shapes {
            let [a, b, c, d] = p.a;
            let color = css_color(p.color);
            s += &if p.line {
                format!("<line x1=\"{a}\" y1=\"{b}\" x2=\"{c}\" y2=\"{d}\" stroke=\"{color}\" stroke-width=\"1\"/>")
            } else {
                format!("<rect x=\"{a}\" y=\"{b}\" width=\"{c}\" height=\"{d}\" fill=\"{color}\"/>")
            };
        }
        s + "</svg>"
    }
}

/// What a control shows.
#[derive(Clone, PartialEq, Debug)]
enum Shown {
    Text(String),
    Bool(bool),
    Number(f64),
    Choice(Vec<String>, usize),
    Multi(Vec<String>, Vec<usize>),
    /// Cannot be changed while the dialog is open.
    Fixed(String),
}

#[derive(Clone)]
struct Control {
    tile: usize,
    shown: Shown,
    enabled: bool,
    /// Drawn as a control. A tile that is disabled when the dialog is drawn is
    /// drawn as text: a definition cannot say that a control is disabled.
    live: bool,
}

#[derive(Default)]
struct Drawn {
    submit: String,
    controls: BTreeMap<String, Control>,
}

#[derive(Default)]
struct OpenDialog {
    /// The dialog tile is the first.
    tiles: Vec<Tile>,
    submit: Option<usize>,
    cancel: Option<usize>,
    default_action: Option<String>,
    status: Option<i64>,
    error: Option<LispError>,
    drawn: Drawn,
    /// Another dialog was open on top: the host has to draw this one again.
    redraw: bool,
    /// `done_dialog` without a status ends the dialog as the accept button does.
    accepting: bool,
    started: bool,
    /// The list between `start_list` and `end_list`: tile, operation, index.
    list: Option<(usize, i64, usize)>,
    /// The picture between `start_image` and `end_image`.
    image: Option<usize>,
}

#[derive(Default)]
struct State {
    last_id: i64,
    files: HashMap<i64, Vec<DclTile>>,
    open: Vec<OpenDialog>,
}

impl State {
    fn top(&mut self) -> Option<&mut OpenDialog> {
        self.open.last_mut()
    }
    fn tile(&mut self, key: &str) -> Option<(&mut OpenDialog, usize)> {
        let d = self.open.last_mut()?;
        let i = d.find(key)?;
        Some((d, i))
    }
}

/// An action to run, with the values of `$key`, `$value`, `$data`, `$reason`,
/// `$x` and `$y`.
struct Action {
    code: String,
    key: String,
    value: String,
    data: String,
    reason: i64,
    at: (i64, i64),
}

fn attr_string(v: &DclValue) -> String {
    match v {
        DclValue::Str(s) | DclValue::Ident(s) => s.clone(),
        DclValue::Int(i) => i.to_string(),
        DclValue::Real(r) => r.to_string(),
        DclValue::Bool(b) => b.to_string(),
    }
}

fn expand_tabs(s: &str, stops: &[usize]) -> String {
    if !s.contains('\t') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut col = 0;
    for (n, part) in s.split('\t').enumerate() {
        if n > 0 {
            let stop = stops.iter().copied().find(|&t| t > col).unwrap_or((col / 8 + 1) * 8);
            out.extend(std::iter::repeat_n(' ', stop.min(col + 400) - col));
            col = stop;
        }
        out += part;
        col += part.chars().count();
    }
    out
}

/// A picture's `color` attribute: a number, or a colour's name.
fn image_color(v: &DclValue) -> Option<i64> {
    let s = attr_string(v);
    Some(match s.to_ascii_lowercase().as_str() {
        "red" => 1,
        "yellow" => 2,
        "green" => 3,
        "cyan" => 4,
        "blue" => 5,
        "magenta" => 6,
        "white" => 7,
        "black" | "graphics_background" => -2,
        "dialog_background" => -15,
        "dialog_foreground" => -16,
        "dialog_line" => -18,
        "graphics_foreground" => 7,
        n => n.parse().ok()?,
    })
}

fn css_color(c: i64) -> String {
    let (r, g, b) = match c {
        -15 => return "none".into(),
        -2 | 0 => (0, 0, 0),
        -16 | -18 => (128, 128, 128),
        1 => (255, 0, 0),
        2 => (255, 255, 0),
        3 => (0, 255, 0),
        4 => (0, 255, 255),
        5 => (0, 0, 255),
        6 => (255, 0, 255),
        8 => (128, 128, 128),
        9 => (192, 192, 192),
        10..=249 => {
            let v = [1.0, 0.65, 0.5, 0.3, 0.15][(c % 10 / 2) as usize];
            let low = if c % 2 == 1 { 0.5 } else { 0.0 };
            let h = (c / 10 - 1) as f64 / 4.0;
            let ch = |shift: f64| {
                let x = (h + shift).rem_euclid(6.0);
                let up = (2.0 - (x - 3.0).abs()).clamp(0.0, 1.0);
                (255.0 * v * (low + (1.0 - low) * up)) as u8
            };
            (ch(3.0), ch(1.0), ch(5.0))
        }
        250..=255 => {
            let g = [51u8, 80, 105, 130, 190, 255][(c - 250) as usize];
            (g, g, g)
        }
        _ => (255, 255, 255),
    };
    format!("#{r:02x}{g:02x}{b:02x}")
}

impl OpenDialog {
    fn build(name: &str, defs: &[DclTile]) -> Result<Option<Self>, String> {
        let Some(root) = defs
            .iter()
            .rev()
            .find(|d| d.name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(name)))
        else {
            return Ok(None);
        };
        let mut protos = HashMap::new();
        for d in builtin_prototypes().iter().chain(defs) {
            if let Some(n) = &d.name {
                protos.insert(n.to_ascii_lowercase(), d.clone());
            }
        }
        let mut dialog = OpenDialog::default();
        dialog.add(root, &protos, 0, None)?;
        if dialog.tiles[0].kind != "dialog" {
            return Ok(None);
        }
        let buttons: Vec<usize> = (0..dialog.tiles.len()).filter(|&i| dialog.tiles[i].kind == "button").collect();
        let pick = |test: &dyn Fn(&Tile) -> bool| buttons.iter().copied().find(|&i| test(&dialog.tiles[i]));
        let cancel = pick(&|t| t.is_cancel());
        let submit = pick(&|t| t.key == "accept").or_else(|| pick(&|t| t.flag("is_default") && !t.is_cancel()));
        (dialog.submit, dialog.cancel) = match (submit, cancel) {
            (None, Some(c)) => (Some(c), None),
            other => other,
        };
        Ok(Some(dialog))
    }

    fn add(
        &mut self,
        tile: &DclTile,
        protos: &HashMap<String, DclTile>,
        depth: usize,
        cluster: Option<usize>,
    ) -> Result<usize, String> {
        if depth > MAX_DCL_DEPTH || self.tiles.len() >= MAX_DCL_TILES {
            return Err("the dialog has too many tiles".into());
        }
        let r = resolve_tile(tile, protos, &mut HashSet::new())?;
        if !is_primitive_tile(&r.kind) {
            return Err(format!("line {}: unknown tile \"{}\"", r.line, r.kind));
        }
        let i = self.tiles.len();
        let mut t = Tile { kind: r.kind, attrs: r.attrs, ..Default::default() };
        t.key = t.text("key").unwrap_or_default();
        t.id = if t.key.is_empty() || self.tiles.iter().any(|o| o.id == t.key) {
            format!("#{i}")
        } else {
            t.key.clone()
        };
        t.value = t.text("value").unwrap_or_default();
        t.action = t.text("action");
        t.disabled = t.attrs.get("is_enabled").and_then(DclValue::as_bool) == Some(false);
        match t.kind.as_str() {
            "popup_list" | "list_box" => {
                t.list = t
                    .text("list")
                    .filter(|s| !s.is_empty())
                    .map(|s| s.split('\n').map(str::to_owned).collect())
                    .unwrap_or_default();
                if t.kind == "popup_list" && t.value.is_empty() {
                    t.value = "0".into();
                }
            }
            "toggle" | "radio_button" => t.value = if matches!(t.value.as_str(), "1" | "true") { "1" } else { "0" }.into(),
            "slider" if t.value.is_empty() => t.value = format!("{}", t.num("min_value").unwrap_or(0.0) as i64),
            _ => {}
        }
        let is_cluster = t.kind.contains("radio_") && t.kind != "radio_button";
        let is_radio = t.kind == "radio_button";
        let chosen = t.value == "1";
        self.tiles.push(t);
        if is_radio {
            if let Some(c) = cluster {
                self.tiles[i].cluster = Some(c);
                self.tiles[c].radios.push(i);
                if chosen {
                    self.choose(c, i);
                }
            }
        }
        for child in &r.children {
            // Buttons outside a radio cluster belong to the tile that holds them.
            let c = if is_cluster { Some(i) } else { cluster.filter(|&c| self.is_cluster(c)).or(Some(i)) };
            let n = self.add(child, protos, depth + 1, c)?;
            self.tiles[i].children.push(n);
        }
        if is_cluster && !self.tiles[i].value.is_empty() {
            let key = self.tiles[i].value.clone();
            if let Some(&b) = self.tiles[i].radios.iter().find(|&&b| self.tiles[b].key == key) {
                self.choose(i, b);
            }
        }
        Ok(i)
    }

    fn is_cluster(&self, i: usize) -> bool {
        self.tiles[i].kind.contains("radio_")
    }

    fn find(&self, key: &str) -> Option<usize> {
        self.tiles.iter().position(|t| !key.is_empty() && t.key == key)
    }

    fn choose(&mut self, cluster: usize, button: usize) {
        for b in self.tiles[cluster].radios.clone() {
            self.tiles[b].value = if b == button { "1" } else { "0" }.into();
        }
        self.tiles[cluster].value = self.tiles[button].key.clone();
    }

    fn set(&mut self, i: usize, value: &str) {
        match self.tiles[i].kind.as_str() {
            "radio_button" => match self.tiles[i].cluster {
                Some(c) if value == "1" => self.choose(c, i),
                _ => self.tiles[i].value = if value == "1" { "1" } else { "0" }.into(),
            },
            _ if self.is_cluster(i) => {
                if let Some(&b) = self.tiles[i].radios.iter().find(|&&b| self.tiles[b].key == value) {
                    self.choose(i, b);
                }
            }
            "button" => {}
            _ => {
                self.tiles[i].value = value.to_string();
                self.tiles[i].edited = false;
            }
        }
    }

    /// A tile is off when it or a tile around it is disabled.
    fn disabled(&self) -> Vec<bool> {
        let mut off: Vec<bool> = self.tiles.iter().map(|t| t.disabled).collect();
        for i in 0..self.tiles.len() {
            if off[i] {
                for &c in &self.tiles[i].children {
                    off[c] = true;
                }
            }
        }
        off
    }

    fn draw(&self) -> (DialogDef, Drawn) {
        let mut def = DialogDef::new(
            self.tiles[0].text("value").filter(|s| !s.is_empty()).unwrap_or_else(|| self.tiles[0].label()),
        );
        let off = self.disabled();
        let mut drawn = Drawn::default();
        for &c in &self.tiles[0].children {
            def.rows.extend(self.control(c, &off, &mut drawn).map(DialogRow::single));
        }
        if !self.tiles[0].radios.is_empty() {
            def.rows.push(DialogRow::single(self.radio_group(0, &off, &mut drawn)));
        }
        def.submit_label = match self.submit {
            // The host has no disabled submit button: brackets show that it does nothing.
            Some(i) if off[i] => format!("({})", self.tiles[i].label()),
            Some(i) => self.tiles[i].label(),
            None => "OK".into(),
        };
        // One button can be both.
        let cancel = self.cancel.filter(|_| self.cancel != self.submit);
        def.cancel_label = cancel.map(|i| self.tiles[i].label()).unwrap_or_default();
        def.validate_on_submit = true;
        def.width = Some((self.width(0) * CHAR_WIDTH + 40.0).clamp(280.0, 1100.0));
        drawn.submit = def.submit_label.clone();
        (def, drawn)
    }

    /// The width a tile needs, in characters.
    fn width(&self, i: usize) -> f32 {
        let t = &self.tiles[i];
        let label = t.label().chars().count() as f32;
        let widths = t.children.iter().map(|&c| self.width(c));
        let own = match t.kind.as_str() {
            "row" | "boxed_row" | "radio_row" | "boxed_radio_row" => widths.map(|w| w + 2.0).sum::<f32>() + 2.0,
            "dialog" | "column" | "boxed_column" | "radio_column" | "boxed_radio_column" => {
                widths.fold(label, f32::max) + 2.0
            }
            "edit_box" => label.max(t.num("edit_width").unwrap_or(14.0) as f32),
            "popup_list" => label.max(t.num("edit_width").unwrap_or(16.0) as f32),
            "text" => label.max(t.value.chars().count() as f32),
            "toggle" | "radio_button" | "button" => label + 4.0,
            "image" | "image_button" => t.image_size().0 as f32 / CHAR_WIDTH,
            "list_box" => label.max(20.0),
            "slider" => label.max(16.0),
            _ => 0.0,
        };
        own.max(t.num("width").unwrap_or(0.0).clamp(0.0, 200.0) as f32)
    }

    fn radio_group(&self, i: usize, off: &[bool], drawn: &mut Drawn) -> DialogControl {
        let t = &self.tiles[i];
        let options: Vec<String> = t.radios.iter().map(|&b| self.tiles[b].label()).collect();
        let index = t.radios.iter().position(|&b| self.tiles[b].value == "1").unwrap_or(options.len());
        let enabled = !t.radios.iter().all(|&b| off[b]);
        let shown = Shown::Choice(options.clone(), index);
        let id = if i == 0 { "#0".to_string() } else { t.id.clone() };
        let horizontal = t.kind.ends_with("row");
        let control = if enabled {
            DialogControl::RadioGroup { id: id.clone(), label: String::new(), options, default_index: index, horizontal }
        } else {
            DialogControl::Label { id: id.clone(), text: self.as_text(i, &shown), align_h: None }
        };
        drawn.controls.insert(id, Control { tile: i, shown, enabled, live: enabled });
        control
    }

    /// What a disabled control shows, as text.
    fn as_text(&self, i: usize, shown: &Shown) -> String {
        let label = self.tiles[i].label();
        let with_label = |v: &str| match (label.is_empty(), label.ends_with(':')) {
            (true, _) => v.to_string(),
            (_, true) => format!("{label} {v}"),
            _ => format!("{label}: {v}"),
        };
        match shown {
            Shown::Text(s) if self.tiles[i].kind == "text" => s.clone(),
            Shown::Text(_) if self.tiles[i].text("password_char").is_some() => with_label("***"),
            Shown::Text(s) => with_label(s),
            Shown::Bool(b) => format!("[{}] {label}", if *b { "x" } else { " " }),
            Shown::Number(n) => with_label(&n.to_string()),
            Shown::Choice(o, n) => with_label(o.get(*n).map(String::as_str).unwrap_or("")),
            Shown::Multi(o, n) => with_label(&n.iter().filter_map(|&n| o.get(n).cloned()).collect::<Vec<_>>().join(", ")),
            Shown::Fixed(_) => label,
        }
    }

    fn control(&self, i: usize, off: &[bool], drawn: &mut Drawn) -> Option<DialogControl> {
        if self.submit == Some(i) || self.cancel == Some(i) {
            return None;
        }
        let t = &self.tiles[i];
        let (id, label, enabled) = (t.id.clone(), t.label(), !off[i]);
        let align_h = match t.text("alignment").as_deref() {
            Some("centered") => Some(HorizontalAlign::Center),
            Some("right") => Some(HorizontalAlign::Right),
            _ => None,
        };
        let choice = |index: usize| Shown::Choice(t.lines(), index);
        let first = t.indices().first().copied();
        let shown = match t.kind.as_str() {
            "row" | "column" | "boxed_row" | "boxed_column" | "radio_row" | "radio_column" | "boxed_radio_row"
            | "boxed_radio_column" => return self.container(i, off, drawn),
            "spacer" | "radio_button" | "dialog" => return None,
            "text" => Shown::Text(if t.value.is_empty() { label.clone() } else { t.value.clone() }),
            "edit_box" => Shown::Text(t.value.clone()),
            "toggle" => Shown::Bool(t.value == "1"),
            "slider" => Shown::Number(t.value.trim().parse().unwrap_or(0.0)),
            "popup_list" => choice(first.unwrap_or(0)),
            "list_box" if t.multi() => Shown::Multi(t.lines(), t.indices()),
            // An index past the end shows no selection.
            "list_box" => choice(first.unwrap_or(usize::MAX)),
            "image" | "image_button" => Shown::Fixed(t.svg()),
            _ => Shown::Fixed(String::new()),
        };
        let height = Some(t.image_size().1 as f32);
        let control = match (t.kind.as_str(), &shown) {
            ("text", Shown::Text(s)) => DialogControl::Label { id: id.clone(), text: s.clone(), align_h },
            ("image", Shown::Fixed(svg)) => DialogControl::Svg { id: id.clone(), svg: svg.clone(), height },
            ("image_button", Shown::Fixed(svg)) if enabled => DialogControl::ImageButton {
                id: id.clone(),
                label: Some(label).filter(|l| !l.is_empty()),
                svg: svg.clone(),
                height,
                action: None,
            },
            ("image_button", Shown::Fixed(svg)) => DialogControl::Svg { id: id.clone(), svg: svg.clone(), height },
            ("button", _) if enabled => {
                let width = t.num("width").map(|w| (w as f32 * CHAR_WIDTH).clamp(20.0, 600.0));
                DialogControl::Button { id: id.clone(), label, action: None, align_h: None, width }
            }
            ("button", _) => DialogControl::StyledText { text: label, style: TextStyle::Muted, align_h },
            _ if !enabled => DialogControl::Label { id: id.clone(), text: self.as_text(i, &shown), align_h },
            (_, Shown::Text(s)) if t.text("password_char").is_some() => {
                DialogControl::Password { id: id.clone(), label, default: s.clone() }
            }
            (_, Shown::Text(s)) => DialogControl::Text { id: id.clone(), label, default: s.clone() },
            (_, Shown::Bool(b)) => DialogControl::Checkbox { id: id.clone(), label, default: *b },
            (_, Shown::Number(n)) => DialogControl::Slider {
                id: id.clone(),
                label,
                default: *n,
                min: t.num("min_value").unwrap_or(0.0),
                max: t.num("max_value").unwrap_or(10000.0),
                step: Some(t.num("small_increment").filter(|s| *s >= 1.0).unwrap_or(1.0)),
            },
            (kind, Shown::Choice(o, n)) if kind == "popup_list" => {
                DialogControl::Choice { id: id.clone(), label, options: o.clone(), default_index: *n }
            }
            (_, Shown::Choice(o, n)) => self.list_box(t, label, o.clone(), vec![*n]),
            (_, Shown::Multi(o, n)) => self.list_box(t, label, o.clone(), n.clone()),
            (_, Shown::Fixed(_)) => return None,
        };
        let live = enabled || matches!(t.kind.as_str(), "text" | "image");
        drawn.controls.insert(id, Control { tile: i, shown, enabled, live });
        Some(control)
    }

    fn list_box(&self, t: &Tile, label: String, options: Vec<String>, default_selected: Vec<usize>) -> DialogControl {
        let height = t.num("height").map(|h| (h * 22.0) as f32);
        DialogControl::ListBox { id: t.id.clone(), label, options, default_selected, multi_select: t.multi(), height }
    }

    fn container(&self, i: usize, off: &[bool], drawn: &mut Drawn) -> Option<DialogControl> {
        let t = &self.tiles[i];
        let mut controls: Vec<DialogControl> = Vec::new();
        for &c in &t.children {
            if t.radios.first() == Some(&c) {
                controls.push(self.radio_group(i, off, drawn));
            }
            controls.extend(self.control(c, off, drawn));
        }
        // The buttons of a cluster may all be in tiles inside it.
        if t.radios.first().is_some_and(|b| !t.children.contains(b)) {
            controls.push(self.radio_group(i, off, drawn));
        }
        if controls.is_empty() {
            return None;
        }
        let row = t.kind.ends_with("row") && controls.len() > 1;
        let boxed = t.kind.starts_with("boxed") || !t.label().is_empty();
        if boxed {
            if row {
                controls = vec![DialogControl::Row { controls, align_h: None, align_v: Some(VerticalAlign::Top) }];
            }
            let title = Some(t.label()).filter(|l| !l.is_empty());
            return Some(DialogControl::Fields { id: format!("#box{i}"), title, controls, collapsed: false });
        }
        if controls.len() == 1 {
            return controls.pop();
        }
        Some(if row {
            let centered = t.text("alignment").as_deref() == Some("centered");
            let align_h = centered.then_some(HorizontalAlign::Center);
            DialogControl::Row { controls, align_h, align_v: Some(VerticalAlign::Top) }
        } else {
            DialogControl::Column { controls, align_h: None, align_v: None }
        })
    }

    /// Take over what the user changed.
    fn read(&mut self, values: &HashMap<String, DialogValue>) {
        for (id, v) in values {
            if let DialogValue::Fields(inner) = v {
                self.read(inner);
                continue;
            }
            let Some(c) = self.drawn.controls.get_mut(id).filter(|c| c.live) else { continue };
            let new = match (&c.shown, v) {
                (Shown::Text(_), DialogValue::Text(s)) => Shown::Text(s.clone()),
                (Shown::Bool(_), DialogValue::Bool(b)) => Shown::Bool(*b),
                (Shown::Number(_), DialogValue::Number(n)) => Shown::Number(n.round()),
                (Shown::Choice(o, _), DialogValue::Choice { index, .. }) => Shown::Choice(o.clone(), *index),
                (Shown::Multi(o, _), DialogValue::MultiChoice { indices, .. }) => Shown::Multi(o.clone(), indices.clone()),
                _ => continue,
            };
            if new == c.shown {
                continue;
            }
            c.shown = new.clone();
            let i = c.tile;
            if !c.enabled {
                continue;
            }
            match new {
                Shown::Text(s) if self.tiles[i].kind == "edit_box" => {
                    self.tiles[i].value = match self.tiles[i].num("edit_limit") {
                        Some(n) if n >= 1.0 => s.chars().take(n as usize).collect(),
                        _ => s,
                    };
                    self.tiles[i].edited = true;
                }
                Shown::Bool(b) => self.tiles[i].value = if b { "1" } else { "0" }.into(),
                Shown::Number(n) => self.tiles[i].value = format!("{}", n as i64),
                Shown::Choice(_, n) if !self.tiles[i].radios.is_empty() => {
                    if let Some(&b) = self.tiles[i].radios.get(n) {
                        if !self.tiles[b].disabled {
                            self.choose(i, b);
                        }
                    }
                }
                Shown::Choice(o, n) => {
                    self.tiles[i].value = if n < o.len() { n.to_string() } else { String::new() };
                }
                Shown::Multi(_, mut n) => {
                    n.sort_unstable();
                    self.tiles[i].value = n.iter().map(usize::to_string).collect::<Vec<_>>().join(" ");
                }
                _ => {}
            }
        }
    }

    fn action(&self, i: usize, reason: i64) -> Option<Action> {
        let t = &self.tiles[i];
        let (w, h) = t.image_size();
        Some(Action {
            code: t.action.clone().or_else(|| self.default_action.clone())?,
            key: t.key.clone(),
            value: t.value.clone(),
            data: t.data.clone(),
            reason,
            at: if t.kind == "image_button" { (w / 2, h / 2) } else { (0, 0) },
        })
    }

    /// The answer to the host: what it has to draw differently now.
    fn answer(&mut self) -> DialogActionResponse {
        let (def, new) = self.draw();
        let same_tiles = new.controls.len() == self.drawn.controls.len()
            && new.controls.iter().all(|(id, n)| {
                self.drawn.controls.get(id).is_some_and(|o| {
                    (o.live || !n.enabled)
                        && match (&o.shown, &n.shown) {
                            (Shown::Fixed(a), Shown::Fixed(b)) => a == b,
                            (Shown::Multi(a, _), Shown::Multi(b, _)) => a == b,
                            _ => true,
                        }
                })
            });
        if std::mem::take(&mut self.redraw) || !same_tiles || new.submit != self.drawn.submit {
            self.drawn = new;
            return DialogActionResponse::ReplaceDialog(Box::new(def));
        }
        let mut values = HashMap::new();
        for (id, n) in new.controls {
            let o = &self.drawn.controls[&id];
            let live = o.live;
            if n.enabled != o.enabled && live && !matches!(self.tiles[n.tile].kind.as_str(), "text" | "image") {
                values.insert(format!("{id}:enabled"), DialogValue::Enabled(n.enabled));
            }
            if n.shown != o.shown {
                let v = match &n.shown {
                    s if !live => DialogValue::Text(self.as_text(n.tile, s)),
                    Shown::Text(s) => DialogValue::Text(s.clone()),
                    Shown::Bool(b) => DialogValue::Bool(*b),
                    Shown::Number(v) => DialogValue::Number(*v),
                    Shown::Choice(options, selected_index) => {
                        DialogValue::ChoiceOptions { options: options.clone(), selected_index: *selected_index }
                    }
                    Shown::Multi(o, n) => DialogValue::MultiChoice {
                        indices: n.clone(),
                        texts: n.iter().filter_map(|&n| o.get(n).cloned()).collect(),
                    },
                    Shown::Fixed(s) => DialogValue::Text(s.clone()),
                };
                values.insert(id.clone(), v);
            }
            self.drawn.controls.insert(id, Control { live, ..n });
        }
        DialogActionResponse::UpdateValues(values)
    }
}

type Shared = Arc<Mutex<State>>;

fn lock(s: &Shared) -> MutexGuard<'_, State> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

fn run_action(a: Action, env: &mut Rc<RefCell<Env>>) -> Result<(), LispError> {
    let set = |name: &str, v: Value| Env::setq(env, Symbol::new(name), v);
    set("$KEY", Value::Str(a.key));
    set("$VALUE", Value::Str(a.value));
    set("$DATA", Value::Str(a.data));
    set("$REASON", Value::Int(a.reason));
    set("$X", Value::Int(a.at.0));
    set("$Y", Value::Int(a.at.1));
    for expr in lisp_core::parser::parse(&a.code)? {
        lisp_core::eval::eval(&expr, env)?;
    }
    Ok(())
}

/// Run tile `i`'s action for dialog `level`, or what the tile does without one.
fn use_tile(st: &Shared, level: usize, i: usize, reason: i64, env: &mut Rc<RefCell<Env>>) {
    let action = {
        let mut s = lock(st);
        let d = &mut s.open[level];
        d.tiles[i].edited = false;
        d.accepting = d.tiles[i].key == "accept";
        d.action(i, reason)
    };
    let done = action.map_or(Ok(()), |a| run_action(a, env));
    let mut s = lock(st);
    // A dialog the action made and did not start is gone with it.
    s.open.truncate(level + 1);
    let Some(d) = s.open.get_mut(level) else { return };
    d.list = None;
    d.image = None;
    let t = &d.tiles[i];
    if let Err(e) = done {
        d.status = Some(0);
        d.error = Some(e);
    } else if d.status.is_none() && t.action.is_none() && t.kind == "button" {
        // OK and Cancel without an action of their own end the dialog.
        if t.key == "accept" {
            d.status = Some(1);
        } else if t.is_cancel() {
            d.status = Some(0);
        }
    }
}

/// The host reports that a control was used.
fn on_event(
    st: &Shared,
    bridge: &Arc<Mutex<dyn CadBridge>>,
    level: usize,
    ev: DialogEvent,
    env: &mut Rc<RefCell<Env>>,
) -> DialogActionResponse {
    let dialogs = || bridge.try_lock().map(|b| b.dialog_count()).unwrap_or(0);
    let before = dialogs();
    let submit = ev.control_id == "accept" && ev.action == "submit";
    let (target, edited) = {
        let mut s = lock(st);
        let Some(d) = s.open.get_mut(level) else { return DialogActionResponse::Close };
        d.read(&ev.current_values);
        let target = if submit {
            d.submit
        } else {
            d.drawn.controls.get(&ev.control_id).map(|c| c.tile)
        };
        let typing = target.is_some_and(|i| d.tiles[i].kind == "edit_box");
        // An edit box's action runs when the user goes on to another tile.
        let edited: Vec<usize> = (0..d.tiles.len()).filter(|&i| d.tiles[i].edited && !(typing && target == Some(i))).collect();
        (target.filter(|_| !typing), edited)
    };
    let closed = || lock(st).open[level].status.is_some();
    for i in edited {
        if !closed() {
            let has_own = lock(st).open[level].tiles[i].action.is_some();
            if has_own {
                use_tile(st, level, i, 2, env);
            } else {
                lock(st).open[level].tiles[i].edited = false;
            }
        }
    }
    if !closed() {
        match target {
            Some(i) => {
                let tile = {
                    let s = lock(st);
                    let d = &s.open[level];
                    // A radio button's own action comes before its cluster's.
                    let own = d.tiles[i].radios.iter().copied().find(|&b| d.tiles[b].value == "1");
                    let tile = match own {
                        Some(b) if d.tiles[b].action.is_some() || d.tiles[i].action.is_none() => b,
                        _ => i,
                    };
                    (!d.disabled()[tile]).then_some(tile)
                };
                if let Some(tile) = tile {
                    let double = ev.action == "double_click";
                    use_tile(st, level, tile, if double { 4 } else { 1 }, env);
                    let accept = {
                        let s = lock(st);
                        let d = &s.open[level];
                        d.submit.filter(|&b| double && d.tiles[tile].flag("allow_accept") && !d.disabled()[b])
                    };
                    if let Some(b) = accept {
                        if !closed() {
                            use_tile(st, level, b, 1, env);
                        }
                    }
                }
            }
            None if submit => lock(st).open[level].status = Some(1),
            None => {}
        }
    }
    let others = dialogs() != before;
    let mut s = lock(st);
    let d = &mut s.open[level];
    d.redraw |= others;
    match d.status {
        Some(0) => DialogActionResponse::Close,
        Some(_) => DialogActionResponse::Submit,
        None => d.answer(),
    }
}

fn start_dialog(st: &Shared, bridge: &Arc<Mutex<dyn CadBridge>>, env: &mut Rc<RefCell<Env>>) -> Result<Value, LispError> {
    let (level, def) = {
        let mut s = lock(st);
        let Some(level) = s.open.len().checked_sub(1) else { return Ok(Value::Int(0)) };
        let d = &mut s.open[level];
        // An action of this dialog, without a dialog of its own.
        if std::mem::replace(&mut d.started, true) {
            return Ok(Value::Int(0));
        }
        let (def, drawn) = d.draw();
        d.drawn = drawn;
        (level, def)
    };
    let shown = if lock(st).open[level].status.is_some() {
        Ok(None)
    } else {
        serde_json::to_string(&def).map_err(|e| e.to_string()).and_then(|json| {
            let mut call_env = env.clone();
            let mut on = |ev: &str| -> Result<String, String> {
                let ev: DialogEvent = serde_json::from_str(ev).map_err(|e| e.to_string())?;
                serde_json::to_string(&on_event(st, bridge, level, ev, &mut call_env)).map_err(|e| e.to_string())
            };
            let answer = crate::ui_builtins::run_dialog(bridge, &json, &mut on)?;
            serde_json::from_str::<DialogResponse>(&answer).map(Some).map_err(|e| e.to_string())
        })
    };
    if matches!(shown, Ok(Some(DialogResponse::Cancelled))) {
        let cancel = {
            let s = lock(st);
            let d = &s.open[level];
            let i = d.cancel.or(d.submit.filter(|&i| d.tiles[i].is_cancel()));
            i.filter(|_| d.status.is_none())
        };
        // The host has closed the dialog already; the action can only say how it ended.
        if let Some(i) = cancel {
            use_tile(st, level, i, 1, env);
        }
    }
    let dialog = {
        let mut s = lock(st);
        s.open.truncate(level + 1);
        s.open.pop().unwrap_or_default()
    };
    if let Some(e) = dialog.error {
        return Err(e);
    }
    let ended = match shown.map_err(LispError::Cad)? {
        Some(DialogResponse::Submitted(_)) => 1,
        _ => 0,
    };
    Ok(Value::Int(dialog.status.unwrap_or(ended)))
}

fn str_arg<'a>(args: &'a [Value], n: usize) -> Result<&'a str, LispError> {
    match args.get(n) {
        Some(Value::Str(s)) => Ok(s),
        other => Err(LispError::TypeError {
            expected: "string",
            actual: other.map(Value::to_string).unwrap_or_else(|| "nothing".into()),
        }),
    }
}

fn int_arg(args: &[Value], n: usize) -> Result<i64, LispError> {
    match args.get(n) {
        Some(Value::Int(i)) => Ok(*i),
        Some(Value::Real(r)) => Ok(*r as i64),
        other => Err(LispError::TypeError {
            expected: "integer",
            actual: other.map(Value::to_string).unwrap_or_else(|| "nothing".into()),
        }),
    }
}

fn count(args: &[Value], min: usize, max: usize, expected: &'static str) -> Result<(), LispError> {
    if (min..=max).contains(&args.len()) {
        Ok(())
    } else {
        Err(LispError::WrongArgCount { expected, actual: args.len() })
    }
}

fn find_dcl(name: &str, env: &mut Rc<RefCell<Env>>) -> Option<PathBuf> {
    let has_ext = Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case("dcl"));
    let names = if has_ext { vec![name.to_string()] } else { vec![format!("{name}.dcl"), name.to_string()] };
    let find = env.borrow().get(&Symbol::new("FINDFILE"));
    for n in names {
        if Path::new(&n).is_file() {
            return Some(PathBuf::from(n));
        }
        if let Some(f) = &find {
            if let Ok(Value::Str(p)) = lisp_core::eval::apply(f, &[Value::Str(n)], env) {
                return Some(PathBuf::from(p));
            }
        }
    }
    None
}

pub fn register_dcl_runtime(env: &mut Env, bridge: Arc<Mutex<dyn CadBridge>>) {
    let state: Shared = Arc::default();

    let (st, b) = (state.clone(), bridge.clone());
    env.def_subr("LOAD_DIALOG", move |args, env| {
        count(args, 1, 1, "1 (dcl-file)")?;
        let name = str_arg(args, 0)?;
        let loaded = match find_dcl(name, env) {
            None => Err("file not found".to_string()),
            Some(p) => std::fs::read(&p)
                .map_err(|e| e.to_string())
                .and_then(|bytes| parse_dcl_str(&lisp_core::builtins::io::decode_lsp_bytes(&bytes), p.parent(), &[])),
        };
        match loaded {
            Ok(file) => {
                let mut s = lock(&st);
                s.last_id += 1;
                let id = s.last_id;
                s.files.insert(id, file.definitions);
                Ok(Value::Int(id))
            }
            Err(e) => {
                if let Ok(mut br) = b.try_lock() {
                    br.alert(&format!("Dialog file {name}: {e}"));
                }
                Ok(Value::Int(-1))
            }
        }
    });

    let st = state.clone();
    env.def_subr("UNLOAD_DIALOG", move |args, _| {
        count(args, 1, 1, "1 (dcl-id)")?;
        lock(&st).files.remove(&int_arg(args, 0)?);
        Ok(Value::Nil)
    });

    let (st, b) = (state.clone(), bridge.clone());
    env.def_subr("NEW_DIALOG", move |args, _| {
        count(args, 2, 4, "2 to 4 (name dcl-id [action [point]])")?;
        let (name, id) = (str_arg(args, 0)?, int_arg(args, 1)?);
        let built = match lock(&st).files.get(&id) {
            Some(defs) => OpenDialog::build(name, defs),
            None => return Ok(Value::Nil),
        };
        match built {
            Ok(Some(mut d)) => {
                d.default_action = match args.get(2) {
                    Some(Value::Str(s)) if !s.is_empty() => Some(s.clone()),
                    _ => None,
                };
                lock(&st).open.push(d);
                Ok(Value::T)
            }
            Ok(None) => Ok(Value::Nil),
            Err(e) => {
                if let Ok(mut br) = b.try_lock() {
                    br.alert(&format!("Dialog {name}: {e}"));
                }
                Ok(Value::Nil)
            }
        }
    });

    let (st, b) = (state.clone(), bridge);
    env.def_subr("START_DIALOG", move |args, env| {
        count(args, 0, 0, "0")?;
        start_dialog(&st, &b, env)
    });

    let st = state.clone();
    env.def_subr("DONE_DIALOG", move |args, _| {
        count(args, 0, 1, "0 or 1 ([status])")?;
        let status = if args.is_empty() { None } else { Some(int_arg(args, 0)?) };
        if let Some(d) = lock(&st).top() {
            d.status = Some(status.unwrap_or(i64::from(d.accepting)));
        }
        // The host places its dialogs itself: "centred" for a later new_dialog.
        Ok(Value::from_slice(&[Value::Int(-1), Value::Int(-1)]))
    });

    let st = state.clone();
    env.def_subr("TERM_DIALOG", move |args, _| {
        count(args, 0, 0, "0")?;
        for d in &mut lock(&st).open {
            d.status = Some(0);
        }
        Ok(Value::Nil)
    });

    let st = state.clone();
    env.def_subr("ACTION_TILE", move |args, _| {
        count(args, 2, 2, "2 (key action)")?;
        let (key, code) = (str_arg(args, 0)?, str_arg(args, 1)?);
        let mut s = lock(&st);
        let Some((d, i)) = s.tile(key) else { return Ok(Value::Nil) };
        d.tiles[i].action = Some(code.to_string());
        Ok(Value::T)
    });

    let st = state.clone();
    env.def_subr("CLIENT_DATA_TILE", move |args, _| {
        count(args, 2, 2, "2 (key data)")?;
        let (key, data) = (str_arg(args, 0)?, str_arg(args, 1)?);
        if let Some((d, i)) = lock(&st).tile(key) {
            d.tiles[i].data = data.to_string();
        }
        Ok(Value::Nil)
    });

    let st = state.clone();
    env.def_subr("SET_TILE", move |args, _| {
        count(args, 2, 2, "2 (key value)")?;
        let (key, value) = (str_arg(args, 0)?, str_arg(args, 1)?);
        if let Some((d, i)) = lock(&st).tile(key) {
            d.set(i, value);
        }
        Ok(Value::Str(value.to_string()))
    });

    let st = state.clone();
    env.def_subr("GET_TILE", move |args, _| {
        count(args, 1, 1, "1 (key)")?;
        let mut s = lock(&st);
        Ok(s.tile(str_arg(args, 0)?).map_or(Value::Nil, |(d, i)| Value::Str(d.tiles[i].value.clone())))
    });

    let st = state.clone();
    env.def_subr("GET_ATTR", move |args, _| {
        count(args, 2, 2, "2 (key attribute)")?;
        let attr = str_arg(args, 1)?.to_ascii_lowercase();
        let mut s = lock(&st);
        let tile = s.tile(str_arg(args, 0)?);
        Ok(tile.map_or(Value::Nil, |(d, i)| Value::Str(d.tiles[i].text(&attr).unwrap_or_default())))
    });

    let st = state.clone();
    env.def_subr("MODE_TILE", move |args, _| {
        count(args, 2, 2, "2 (key mode)")?;
        let mode = int_arg(args, 1)?;
        if let Some((d, i)) = lock(&st).tile(str_arg(args, 0)?) {
            // 2 to 4 set the focus, select the text and mark a picture: the host has nothing for them.
            match mode {
                0 => d.tiles[i].disabled = false,
                1 => d.tiles[i].disabled = true,
                _ => {}
            }
        }
        Ok(Value::Nil)
    });

    let st = state.clone();
    env.def_subr("START_LIST", move |args, _| {
        count(args, 1, 3, "1 to 3 (key [operation [index]])")?;
        let key = str_arg(args, 0)?;
        let op = if args.len() > 1 { int_arg(args, 1)? } else { 3 };
        let index = if args.len() > 2 { int_arg(args, 2)?.max(0) as usize } else { 0 };
        let mut s = lock(&st);
        let Some((d, i)) = s.tile(key) else {
            if let Some(d) = s.top() {
                d.list = None;
            }
            return Ok(Value::Nil);
        };
        if op == 3 {
            d.tiles[i].list.clear();
            d.tiles[i].value = if d.tiles[i].kind == "popup_list" { "0".into() } else { String::new() };
        }
        d.list = Some((i, op, index));
        Ok(Value::Str(key.to_string()))
    });

    let st = state.clone();
    env.def_subr("ADD_LIST", move |args, _| {
        count(args, 1, 1, "1 (text)")?;
        let text = str_arg(args, 0)?;
        let mut s = lock(&st);
        let Some(d) = s.top() else { return Ok(Value::Nil) };
        let Some((i, op, index)) = d.list else { return Ok(Value::Nil) };
        let Some(tile) = d.tiles.get_mut(i) else { return Ok(Value::Nil) };
        if op == 1 {
            match tile.list.get_mut(index) {
                Some(line) => *line = text.to_string(),
                None => return Ok(Value::Nil),
            }
            d.list = Some((i, op, index + 1));
        } else {
            tile.list.push(text.to_string());
        }
        Ok(args[0].clone())
    });

    let st = state.clone();
    env.def_subr("END_LIST", move |args, _| {
        count(args, 0, 0, "0")?;
        if let Some(d) = lock(&st).top() {
            d.list = None;
        }
        Ok(Value::Nil)
    });

    for (name, x) in [("DIMX_TILE", true), ("DIMY_TILE", false)] {
        let st = state.clone();
        env.def_subr(name, move |args, _| {
            count(args, 1, 1, "1 (key)")?;
            let mut s = lock(&st);
            Ok(s.tile(str_arg(args, 0)?).map_or(Value::Nil, |(d, i)| {
                let (w, h) = d.tiles[i].image_size();
                Value::Int(if x { w } else { h } - 1)
            }))
        });
    }

    let st = state.clone();
    env.def_subr("START_IMAGE", move |args, _| {
        count(args, 1, 1, "1 (key)")?;
        let mut s = lock(&st);
        if let Some((d, i)) = s.tile(str_arg(args, 0)?) {
            d.image = Some(i);
            Ok(args[0].clone())
        } else {
            if let Some(d) = s.top() {
                d.image = None;
            }
            Ok(Value::Nil)
        }
    });

    let st = state.clone();
    env.def_subr("END_IMAGE", move |args, _| {
        count(args, 0, 0, "0")?;
        if let Some(d) = lock(&st).top() {
            d.image = None;
        }
        Ok(Value::Nil)
    });

    for (name, line) in [("FILL_IMAGE", false), ("VECTOR_IMAGE", true)] {
        let st = state.clone();
        env.def_subr(name, move |args, _| {
            count(args, 5, 5, "5 (four numbers and a colour)")?;
            let mut a = [0; 4];
            for (n, v) in a.iter_mut().enumerate() {
                *v = int_arg(args, n)?;
            }
            let color = int_arg(args, 4)?;
            let mut s = lock(&st);
            if let Some(d) = s.top() {
                if let Some(t) = d.image.and_then(|i| d.tiles.get_mut(i)) {
                    let (w, h) = t.image_size();
                    // A fill over everything starts the picture again.
                    if !line && a[0] <= 0 && a[1] <= 0 && a[0] + a[2] >= w - 1 && a[1] + a[3] >= h - 1 {
                        t.shapes.clear();
                        (a[2], a[3]) = (w - a[0], h - a[1]);
                    }
                    t.shapes.push(Shape { line, a, color });
                }
            }
            Ok(args[4].clone())
        });
    }

    let st = state;
    env.def_subr("SLIDE_IMAGE", move |args, _| {
        count(args, 5, 5, "5 (x y width height slide)")?;
        str_arg(args, 4)?;
        // The host cannot read slide files: a frame marks the place.
        let mut a = [0; 4];
        for (n, v) in a.iter_mut().enumerate() {
            *v = int_arg(args, n)?;
        }
        let [x, y, w, h] = a;
        let mut s = lock(&st);
        if let Some(d) = s.top() {
            if let Some(t) = d.image.and_then(|i| d.tiles.get_mut(i)) {
                for a in [[x, y, x + w, y], [x + w, y, x + w, y + h], [x + w, y + h, x, y + h], [x, y + h, x, y]] {
                    t.shapes.push(Shape { line: true, a, color: 8 });
                }
            }
        }
        Ok(args[4].clone())
    });
}
