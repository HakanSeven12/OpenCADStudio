//! The EXTENDGRADE panel: the start string and the grade on the left, how
//! far to go and what to make on the right, the plan preview's gaps and
//! the cross section at one chainage below. What it makes is the command
//! line it stands for, so the panel and the line say and refuse the same.
//! No distance or slope is filled in for the user: they are project
//! specific, and the drawing remembers what was typed last.

use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke, Text};
use iced::widget::{button, checkbox, column, pick_list, row, scrollable, text, text_input};
use iced::{Color, Element, Point, Rectangle, Renderer, Theme};

use crate::modules::civil::extend_grade::{command_line, parse, Request, Side, Square};
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt, form_radio};

/// No alignment: the start string is the baseline.
pub const NO_ALIGNMENT: &str = "(none: along the start string)";

/// Where the grade comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GradeMode {
    #[default]
    Typed,
    Between,
}

/// How far to go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GoalMode {
    #[default]
    Distance,
    ToString,
    PastString,
    PastFace,
    Ground,
}

impl GoalMode {
    pub const ALL: [GoalMode; 5] = [GoalMode::Distance, GoalMode::ToString, GoalMode::PastString, GoalMode::PastFace, GoalMode::Ground];

    fn name(self) -> String {
        match self {
            GoalMode::Distance => t!("A distance"),
            GoalMode::ToString => t!("To a string"),
            GoalMode::PastString => t!("Past a string"),
            GoalMode::PastFace => t!("Past a face of two strings"),
            GoalMode::Ground => t!("To a surface"),
        }
        .into_owned()
    }
}

impl std::fmt::Display for GoalMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name())
    }
}

/// A node of the cross section: where a string crosses it.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub name: String,
    pub offset: f64,
    pub level: f64,
    pub kind: NodeKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Start,
    Grade,
    Target,
    Result,
    Other,
}

/// The cross section at one chainage, as the preview draws it: the
/// strings as named nodes, and the new grade from the start to the result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SectionPicture {
    pub chainage: f64,
    pub nodes: Vec<Node>,
    /// Lines from node to node (indices), the grade drawn heavier.
    pub grade_lines: Vec<(usize, usize)>,
    pub face_lines: Vec<(usize, usize)>,
    /// What the section says at this chainage (a gap's reason).
    pub note: Option<String>,
}

/// A gap of the plan preview: the side, from, to, why, and where to zoom.
#[derive(Clone, Debug, PartialEq)]
pub struct GapRow {
    pub text: String,
    pub at: [f64; 4],
}

/// What the preview worked out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preview {
    pub said: Vec<String>,
    pub gaps: Vec<GapRow>,
    /// The chainages the section can be stepped through.
    pub chainages: Vec<f64>,
    pub at: usize,
    pub section: Option<SectionPicture>,
}

/// The fields as typed. Distances are in drawing units, but for the
/// distance past a string or face, which may be typed in millimetres.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// The drawing's strings: (label, key).
    pub strings: Vec<(String, String)>,
    pub alignments: Vec<String>,
    pub surfaces: Vec<String>,
    pub start: Option<String>,
    pub alignment: Option<String>,
    pub reverse: bool,
    pub grade_mode: GradeMode,
    pub grade: String,
    pub grade_from: Option<String>,
    pub grade_to: Option<String>,
    pub goal: GoalMode,
    pub distance: String,
    pub target: Option<String>,
    pub face1: Option<String>,
    pub face2: Option<String>,
    pub past: String,
    /// The distance past is typed in millimetres.
    pub past_mm: bool,
    pub ground: Option<String>,
    pub reach: String,
    pub side: Option<Side>,
    pub square: Option<Square>,
    pub from: String,
    pub to: String,
    pub spacing: String,
    pub gap: String,
    pub check: String,
    /// Without an alignment: how far an outside corner may reach, in times
    /// the distance out. Empty: no limit.
    pub longest: String,
    pub name: String,
    pub layer: String,
    pub strip: bool,
    pub batter: bool,
    pub batter_surface: Option<String>,
    pub cut: String,
    pub fill: String,
    pub batter_reach: String,
    pub file: String,
    pub preview: Option<Preview>,
    /// What the last Apply made, or why it made nothing.
    pub said: Option<Result<String, String>>,
}

#[derive(Debug, Clone)]
pub enum ExtendGradeMsg {
    Start(String),
    Alignment(String),
    Reverse,
    GradeMode(GradeMode),
    Grade(String),
    GradeFrom(String),
    GradeTo(String),
    Goal(GoalMode),
    Distance(String),
    Target(String),
    Face1(String),
    Face2(String),
    Past(String),
    PastMm(bool),
    Ground(String),
    Reach(String),
    Side(Side),
    Square(Square),
    From(String),
    To(String),
    Spacing(String),
    Gap(String),
    Check(String),
    Longest(String),
    Name(String),
    Layer(String),
    Strip(bool),
    Batter(bool),
    BatterSurface(String),
    Cut(String),
    Fill(String),
    BatterReach(String),
    File(String),
    Preview,
    /// Step the section to the chainage before (-1) or after (+1).
    Step(i32),
    ZoomGap(usize),
    Apply,
}

fn num(v: &str) -> Option<f64> {
    v.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

impl State {
    /// The key (command-line name) of a string's label.
    fn key(&self, label: &Option<String>) -> Option<String> {
        let label = label.as_ref()?;
        Some(self.strings.iter().find(|(l, _)| l == label).map_or_else(|| label.clone(), |(_, k)| k.clone()))
    }

    /// Applies a field's change. A change makes the preview old.
    pub fn update(&mut self, msg: ExtendGradeMsg) {
        use ExtendGradeMsg as M;
        self.said = None;
        if !matches!(msg, M::Step(_) | M::ZoomGap(_) | M::Preview | M::Apply) {
            self.preview = None;
        }
        match msg {
            M::Start(v) => self.start = Some(v),
            M::Alignment(v) => self.alignment = (v != NO_ALIGNMENT).then_some(v),
            M::Reverse => self.reverse = !self.reverse,
            M::GradeMode(v) => self.grade_mode = v,
            M::Grade(v) => self.grade = v,
            M::GradeFrom(v) => self.grade_from = Some(v),
            M::GradeTo(v) => self.grade_to = Some(v),
            M::Goal(v) => self.goal = v,
            M::Distance(v) => self.distance = v,
            M::Target(v) => self.target = Some(v),
            M::Face1(v) => self.face1 = Some(v),
            M::Face2(v) => self.face2 = Some(v),
            M::Past(v) => self.past = v,
            M::PastMm(v) => {
                if v != self.past_mm {
                    if let Some(p) = num(&self.past) {
                        let p = if v { p * 1000.0 } else { p / 1000.0 };
                        self.past = format!("{:.9}", p).trim_end_matches('0').trim_end_matches('.').to_string();
                    }
                    self.past_mm = v;
                }
            }
            M::Ground(v) => self.ground = Some(v),
            M::Reach(v) => self.reach = v,
            M::Side(v) => self.side = Some(v),
            M::Square(v) => self.square = Some(v),
            M::From(v) => self.from = v,
            M::To(v) => self.to = v,
            M::Spacing(v) => self.spacing = v,
            M::Gap(v) => self.gap = v,
            M::Check(v) => self.check = v,
            M::Longest(v) => self.longest = v,
            M::Name(v) => self.name = v,
            M::Layer(v) => self.layer = v,
            M::Strip(v) => self.strip = v,
            M::Batter(v) => self.batter = v,
            M::BatterSurface(v) => self.batter_surface = Some(v),
            M::Cut(v) => self.cut = v,
            M::Fill(v) => self.fill = v,
            M::BatterReach(v) => self.batter_reach = v,
            M::File(v) => self.file = v,
            M::Step(d) => {
                if let Some(p) = &mut self.preview {
                    let last = p.chainages.len().saturating_sub(1) as i64;
                    p.at = (p.at as i64 + d as i64).clamp(0, last) as usize;
                }
            }
            M::Preview | M::ZoomGap(_) | M::Apply => {}
        }
    }

    /// The command line the fields stand for.
    pub fn command_line(&self) -> Result<String, String> {
        let Some(start) = self.key(&self.start) else {
            return Err(t!("Choose the start string.").into_owned());
        };
        let text = |v: &str| Some(v.trim().to_string()).filter(|s| !s.is_empty());
        let number = |v: &str, what: &str| -> Result<Option<f64>, String> {
            match v.trim() {
                "" => Ok(None),
                s => s.parse::<f64>().ok().filter(|v| v.is_finite()).map(Some).ok_or_else(|| crate::tf!("{} needs a number.", what).into_owned()),
            }
        };
        let mut r = Request { start: Some(start), alignment: self.alignment.clone(), reverse: self.reverse && self.alignment.is_none(), ..Request::default() };
        match self.grade_mode {
            GradeMode::Typed => r.grade = number(&self.grade, "The grade")?,
            GradeMode::Between => {
                r.grade_from = self.key(&self.grade_from);
                r.grade_to = self.key(&self.grade_to);
            }
        }
        let past = number(&self.past, "The distance past")?.map(|p| if self.past_mm { p / 1000.0 } else { p });
        match self.goal {
            GoalMode::Distance => r.distance = number(&self.distance, "The distance")?,
            GoalMode::ToString => r.target = self.key(&self.target),
            GoalMode::PastString => {
                r.target = self.key(&self.target);
                r.past = past;
            }
            GoalMode::PastFace => {
                r.face1 = self.key(&self.face1);
                r.face2 = self.key(&self.face2);
                r.past = past;
            }
            GoalMode::Ground => {
                r.ground = self.ground.clone();
                r.reach = number(&self.reach, "The furthest distance")?;
            }
        }
        r.side = self.side;
        r.square = self.square;
        r.from = number(&self.from, "From")?;
        r.to = number(&self.to, "To")?;
        r.spacing = number(&self.spacing, "The spacing")?;
        r.gap = number(&self.gap, "The smallest gap")?;
        r.check = number(&self.check, "The checking step")?;
        r.longest = if self.alignment.is_none() { number(&self.longest, "The longest corner")? } else { None };
        if r.longest.is_some_and(|l| l < 1.0) {
            return Err(t!("The longest corner is 1 or more times the distance.").into_owned());
        }
        r.name = text(&self.name);
        r.layer = text(&self.layer);
        r.strip = self.strip;
        if self.batter {
            if self.batter_surface.is_none() {
                return Err(t!("Choose the surface to batter to.").into_owned());
            }
            r.batter = self.batter_surface.clone();
            r.cut = number(&self.cut, "Cut")?;
            r.fill = number(&self.fill, "Fill")?;
            r.batter_reach = number(&self.batter_reach, "The batter's furthest distance")?;
        }
        r.file = text(&self.file);
        let line = command_line(&r);
        // The line is read back, so that the panel refuses what the line
        // refuses; and the grade and the target must be there.
        let back = parse(&line)?;
        back.grade_source()?;
        back.goal()?;
        back.batter_slopes()?;
        Ok(line)
    }

    pub fn request(&self) -> Result<Request, String> {
        parse(&self.command_line()?)
    }

    /// The fields from a line the drawing remembers.
    pub fn fill_from(&mut self, r: &Request) {
        let strings = self.strings.clone();
        let label = |s: &Option<String>| s.as_ref().map(|k| strings.iter().find(|(_, key)| key.eq_ignore_ascii_case(k)).map_or_else(|| k.clone(), |(l, _)| l.clone()));
        let start = label(&r.start);
        if start.is_some() {
            self.start = start;
        }
        self.alignment = r.alignment.clone();
        self.reverse = r.reverse;
        if let Some(g) = r.grade {
            self.grade_mode = GradeMode::Typed;
            self.grade = g.to_string();
        }
        if r.grade_from.is_some() {
            self.grade_mode = GradeMode::Between;
            self.grade_from = label(&r.grade_from);
            self.grade_to = label(&r.grade_to);
        }
        let s = |v: Option<f64>| v.map(|v| v.to_string()).unwrap_or_default();
        if let Ok(goal) = r.goal() {
            use crate::modules::civil::extend_grade::Goal;
            self.goal = match goal {
                Goal::Distance(_) => GoalMode::Distance,
                Goal::ToString(_) => GoalMode::ToString,
                Goal::PastString(..) => GoalMode::PastString,
                Goal::PastFace(..) => GoalMode::PastFace,
                Goal::Ground(..) => GoalMode::Ground,
            };
        }
        self.distance = s(r.distance);
        self.target = label(&r.target);
        self.face1 = label(&r.face1);
        self.face2 = label(&r.face2);
        self.past = s(r.past.map(|p| if self.past_mm { p * 1000.0 } else { p }));
        self.ground = r.ground.clone();
        self.reach = s(r.reach);
        self.side = r.side;
        self.square = r.square;
        self.from = s(r.from);
        self.to = s(r.to);
        self.spacing = s(r.spacing);
        self.gap = s(r.gap);
        self.check = s(r.check);
        self.longest = s(r.longest);
        self.name = r.name.clone().unwrap_or_default();
        self.layer = r.layer.clone().unwrap_or_default();
        self.strip = r.strip;
        self.batter = r.batter.is_some();
        self.batter_surface = r.batter.clone();
        self.cut = s(r.cut);
        self.fill = s(r.fill);
        self.batter_reach = s(r.batter_reach);
        self.file = r.file.clone().unwrap_or_default();
    }
}

fn msg(m: ExtendGradeMsg) -> Message {
    Message::ExtendGrade(m)
}

/// The height of a label on the section, and about how wide a letter is.
const LABEL_HEIGHT: f32 = 13.0;
const LETTER: f32 = 6.2;

fn label_width(text: &str) -> f32 {
    text.chars().count() as f32 * LETTER
}

/// Where each label of the section goes (its top left), so that no two
/// overlap, none covers the title or the note, and each stays in the
/// picture: beside its point if there is room, else stacked above or
/// below it. `labels` are each point and its label's width.
pub fn place_labels(labels: &[(Point, f32)], w: f32, h: f32) -> Vec<Point> {
    let (top, bottom) = (22.0f32, h - 20.0);
    let mut taken: Vec<(f32, f32, f32, f32)> = Vec::new();
    let overlaps = |a: &(f32, f32, f32, f32), b: &(f32, f32, f32, f32)| a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3;
    let mut out = Vec::with_capacity(labels.len());
    for &(p, width) in labels {
        let right = (p.x + 6.0).min(w - width - 2.0).max(2.0);
        let left = (p.x - 6.0 - width).max(2.0);
        let mut tries: Vec<Point> = Vec::new();
        for step in 0..12 {
            let dy = step as f32 * LABEL_HEIGHT;
            for x in [right, left] {
                tries.push(Point::new(x, p.y - LABEL_HEIGHT - 3.0 - dy));
                tries.push(Point::new(x, p.y + 3.0 + dy));
            }
        }
        let fits = |q: &Point| q.y >= top && q.y + LABEL_HEIGHT <= bottom;
        let chosen = tries
            .iter()
            .copied()
            .find(|q| fits(q) && !taken.iter().any(|t| overlaps(t, &(q.x, q.y, q.x + width, q.y + LABEL_HEIGHT))))
            .unwrap_or_else(|| Point::new(right, (p.y + 3.0).clamp(top, (bottom - LABEL_HEIGHT).max(top))));
        taken.push((chosen.x, chosen.y, chosen.x + width, chosen.y + LABEL_HEIGHT));
        out.push(chosen);
    }
    out
}

/// The cross section preview.
pub struct SectionCanvas<'a>(pub &'a SectionPicture);

impl canvas::Program<Message> for SectionCanvas<'_> {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, theme: &Theme, bounds: Rectangle, _: iced::mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let palette = theme.palette();
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), palette.background.weak.color);
        let ink = palette.background.base.text;
        let faint = ink.scale_alpha(0.4);
        let s = self.0;
        let (w, h) = (bounds.width, bounds.height);
        if s.nodes.is_empty() {
            frame.fill_text(Text { content: t!("Nothing crosses the section here.").into_owned(), position: Point::new(10.0, h / 2.0), color: faint, size: 12.0.into(), ..Text::default() });
            return vec![frame.into_geometry()];
        }
        let (mut x0, mut x1, mut z0, mut z1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for n in &s.nodes {
            x0 = x0.min(n.offset);
            x1 = x1.max(n.offset);
            z0 = z0.min(n.level);
            z1 = z1.max(n.level);
        }
        let span = (x1 - x0).max(1.0);
        let (x0, x1) = (x0 - span * 0.12, x1 + span * 0.12);
        let rise = (z1 - z0).max(0.01);
        // The levels are drawn taller than true when they are close, so the
        // grade can be seen: the exaggeration is said on the picture.
        let (mx, my) = (40.0f32, 34.0f32);
        let sx = (w - 2.0 * mx) as f64 / (x1 - x0);
        let true_scale_height = rise * sx;
        let exaggeration = (((h - 2.0 * my) as f64 * 0.6) / true_scale_height).clamp(1.0, 50.0).floor();
        let sz = sx * exaggeration;
        let zc = (z0 + z1) / 2.0;
        let at = |o: f64, z: f64| Point::new(mx + ((o - x0) * sx) as f32, h / 2.0 - ((z - zc) * sz) as f32);
        // The offset 0 line.
        if x0 < 0.0 && x1 > 0.0 {
            let x = at(0.0, zc).x;
            frame.stroke(&Path::line(Point::new(x, 6.0), Point::new(x, h - 6.0)), Stroke::default().with_color(faint).with_width(1.0));
        }
        let colour = |k: NodeKind| match k {
            NodeKind::Start => palette.primary.base.color,
            NodeKind::Grade => palette.secondary.base.color,
            NodeKind::Target => Color::from_rgb(0.85, 0.55, 0.1),
            NodeKind::Result => Color::from_rgb(0.1, 0.65, 0.3),
            NodeKind::Other => faint,
        };
        for &(a, b) in &s.face_lines {
            let (p, q) = (&s.nodes[a], &s.nodes[b]);
            frame.stroke(&Path::line(at(p.offset, p.level), at(q.offset, q.level)), Stroke::default().with_color(colour(NodeKind::Target)).with_width(1.5));
        }
        for &(a, b) in &s.grade_lines {
            let (p, q) = (&s.nodes[a], &s.nodes[b]);
            frame.stroke(&Path::line(at(p.offset, p.level), at(q.offset, q.level)), Stroke::default().with_color(colour(NodeKind::Result)).with_width(2.5));
        }
        let points: Vec<Point> = s.nodes.iter().map(|n| at(n.offset, n.level)).collect();
        let words: Vec<String> = s.nodes.iter().map(|n| format!("{} {:.3}", n.name, n.level)).collect();
        let boxes: Vec<(Point, f32)> = points.iter().zip(&words).map(|(p, t)| (*p, label_width(t))).collect();
        let places = place_labels(&boxes, w, h);
        for (k, n) in s.nodes.iter().enumerate() {
            let p = points[k];
            frame.fill(&Path::circle(p, 4.0), colour(n.kind));
            let at = places[k];
            // A label moved away from its point is tied to it.
            let near = Point::new(p.x.clamp(at.x, at.x + boxes[k].1), p.y.clamp(at.y, at.y + LABEL_HEIGHT));
            if ((near.x - p.x).powi(2) + (near.y - p.y).powi(2)).sqrt() > 10.0 {
                frame.stroke(&Path::line(p, near), Stroke::default().with_color(faint).with_width(1.0));
            }
            frame.fill_text(Text { content: words[k].clone(), position: at, color: ink, size: 11.0.into(), ..Text::default() });
        }
        let mut title = crate::tf!("Chainage {}", format!("{:.3}", s.chainage)).into_owned();
        if exaggeration > 1.0 {
            title.push_str(&format!("  {}", crate::tf!("(levels x{})", exaggeration)));
        }
        frame.fill_text(Text { content: title, position: Point::new(8.0, 6.0), color: ink, size: 12.0.into(), ..Text::default() });
        if let Some(note) = &s.note {
            frame.fill_text(Text { content: note.clone(), position: Point::new(8.0, h - 18.0), color: palette.danger.base.color, size: 11.0.into(), ..Text::default() });
        }
        vec![frame.into_geometry()]
    }
}

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    use ExtendGradeMsg as M;
    let label = |s: &'static str| text(t!(s)).size(12).width(150);
    let field = |value: &str, on: fn(String) -> ExtendGradeMsg| text_input("", value).on_input(move |v| msg(on(v))).padding([4, 8]).size(12).width(200);
    let line = |name: &'static str, value: &str, on: fn(String) -> ExtendGradeMsg| row![label(name), field(value, on)].spacing(8).align_y(iced::Center);
    let labels: Vec<String> = state.strings.iter().map(|(l, _)| l.clone()).collect();
    let pick = |name: &'static str, chosen: &Option<String>, names: &[String], on: fn(String) -> ExtendGradeMsg| {
        row![label(name), pick_list(chosen.clone(), names.to_vec(), |s: &String| s.clone()).on_select(move |s| msg(on(s))).text_size(12).width(200)].spacing(8).align_y(iced::Center)
    };
    let tick = |on: bool, name: &'static str, make: fn(bool) -> ExtendGradeMsg| checkbox(on).label(t!(name)).on_toggle(move |v| msg(make(v))).size(15).text_size(12);
    let note = |s: String| text(s).size(11).style(muted_style).width(360);

    let mut alignments = vec![NO_ALIGNMENT.to_string()];
    alignments.extend(state.alignments.iter().cloned());
    let chosen_alignment = Some(state.alignment.clone().unwrap_or_else(|| NO_ALIGNMENT.to_string()));
    let mut left = column![pick("Start string", &state.start, &labels, M::Start), pick("Alignment", &chosen_alignment, &alignments, M::Alignment)].spacing(6);
    if state.alignment.is_none() {
        left = left.push(note(t!("The start string is the baseline: chainage 0 at its start; left and right are seen along it (the arrow in the plan preview).").into_owned()));
        left = left.push(row![label("Direction"), small_button(if state.reverse { t!("Turned round") } else { t!("As drawn") }.into_owned(), Some(M::Reverse)), text(t!("click to turn round")).size(11).style(muted_style)].spacing(8).align_y(iced::Center));
    }
    left = left.push(
        row![
            label("Grade"),
            form_radio(t!("Typed %"), GradeMode::Typed, Some(state.grade_mode), |v| msg(M::GradeMode(v))),
            form_radio(t!("Between two strings"), GradeMode::Between, Some(state.grade_mode), |v| msg(M::GradeMode(v))),
        ]
        .spacing(8)
        .align_y(iced::Center),
    );
    left = match state.grade_mode {
        GradeMode::Typed => left.push(line("Grade (%, down is -)", &state.grade, M::Grade)),
        GradeMode::Between => left.push(pick("From string", &state.grade_from, &labels, M::GradeFrom)).push(pick("To string", &state.grade_to, &labels, M::GradeTo)).push(note(t!("Worked out at every chainage.").into_owned())),
    };
    let side = state.side.unwrap_or(Side::Right);
    left = left
        .push(
            row![
                label("Side"),
                form_radio(t!("Left"), Side::Left, Some(side), |v| msg(M::Side(v))),
                form_radio(t!("Right"), Side::Right, Some(side), |v| msg(M::Side(v))),
                form_radio(t!("Both"), Side::Both, Some(side), |v| msg(M::Side(v))),
            ]
            .spacing(8)
            .align_y(iced::Center),
        )
        ;
    // Without an alignment the start string is the baseline: square to it,
    // and its outside corners carried on, as far as the longest corner.
    if state.alignment.is_none() {
        left = left
            .push(line("Longest corner (times the distance)", &state.longest, M::Longest))
            .push(note(t!("Past it an outside corner is cut off square; empty: no limit.").into_owned()));
    }
    if state.alignment.is_some() {
        let square = Some(state.square.unwrap_or(Square::Alignment));
        left = left.push(
            row![
                label("Square to"),
                form_radio(t!("Alignment"), Square::Alignment, square, |v| msg(M::Square(v))),
                form_radio(t!("Start string"), Square::Start, square, |v| msg(M::Square(v))),
            ]
            .spacing(8)
            .align_y(iced::Center),
        );
    }
    left = left
        .push(line("From chainage", &state.from, M::From))
        .push(line("To chainage", &state.to, M::To))
        .push(line("Spacing", &state.spacing, M::Spacing))
        .push(note(t!("Every vertex is worked as well; empty: the vertices only.").into_owned()))
        .push(line("Smallest gap", &state.gap, M::Gap))
        .push(line("Checking step", &state.check, M::Check));

    let goals = GoalMode::ALL.to_vec();
    let mut right = column![row![label("Go to"), pick_list(Some(state.goal), goals, |g: &GoalMode| g.name()).on_select(|g| msg(M::Goal(g))).text_size(12).width(200)].spacing(8).align_y(iced::Center)].spacing(6);
    let unit = if state.past_mm { "mm" } else { "m" };
    let past_row = row![
        text(crate::tf!("Distance past ({})", unit).into_owned()).size(12).width(150),
        field(&state.past, M::Past).width(110),
        form_radio("m".to_string(), false, Some(state.past_mm), |v| msg(M::PastMm(v))),
        form_radio("mm".to_string(), true, Some(state.past_mm), |v| msg(M::PastMm(v))),
    ]
    .spacing(8)
    .align_y(iced::Center);
    right = match state.goal {
        GoalMode::Distance => right.push(line("Distance", &state.distance, M::Distance)),
        GoalMode::ToString => right.push(pick("String", &state.target, &labels, M::Target)).push(note(t!("A 2D string: only its place counts. A 3D one: the level still comes from the grade, and the difference is said.").into_owned())),
        GoalMode::PastString => right.push(pick("String", &state.target, &labels, M::Target)).push(past_row),
        GoalMode::PastFace => right.push(pick("Face, first string", &state.face1, &labels, M::Face1)).push(pick("Face, second string", &state.face2, &labels, M::Face2)).push(past_row).push(note(t!("Counted from where the grade meets the face carried down (a slip-form barrier's far face).").into_owned())),
        GoalMode::Ground => right.push(pick("Surface", &state.ground, &state.surfaces, M::Ground)).push(line("Furthest distance", &state.reach, M::Reach)),
    };
    right = right
        .push(line("Name", &state.name, M::Name))
        .push(note(t!("Both sides: the name and L, the name and R.").into_owned()))
        .push(line("Layer", &state.layer, M::Layer))
        .push(tick(state.strip, "Surface strip", M::Strip))
        .push(tick(state.batter, "Batter to a surface", M::Batter));
    if state.batter {
        right = right
            .push(pick("Batter surface", &state.batter_surface, &state.surfaces, M::BatterSurface))
            .push(line("Cut slope, 1 in", &state.cut, M::Cut))
            .push(line("Fill slope, 1 in", &state.fill, M::Fill))
            .push(line("Batter furthest distance", &state.batter_reach, M::BatterReach));
    }
    right = right.push(line("Table file (.csv)", &state.file, M::File));

    let request = state.command_line();
    // A set width, so the panel leaves the drawing in view for the plan
    // preview.
    const PAGE: f32 = 800.0;
    let mut page = column![row![left, right].spacing(24)].spacing(8);
    match &request {
        Ok(l) => page = page.push(text(l.clone()).size(10).style(muted_style).width(PAGE)),
        Err(missing) => page = page.push(note(missing.clone())),
    }
    if let Some(p) = &state.preview {
        page = with_preview(page, p, PAGE);
    }
    match &state.said {
        Some(Ok(done)) => page = page.push(text(done.clone()).size(11).width(PAGE)),
        Some(Err(e)) => page = page.push(text(e.clone()).size(11).style(text::danger).width(PAGE)),
        None => {}
    }
    page.push(
        row![
            dialog_button(t!("Close"), Message::CloseModal, false),
            dialog_button_styled_opt(
                t!("Preview"),
                request.is_ok().then_some(msg(M::Preview)),
                button::secondary
            ),
            dialog_button_styled_opt(
                t!("Apply"),
                crate::ui::style::form::on_enter_maybe(request.is_ok().then_some(msg(M::Apply))),
                button::primary
            ),
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .padding(12)
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

fn small_button<'a>(name: String, m: Option<ExtendGradeMsg>) -> button::Button<'a, Message> {
    button(text(name).size(11)).on_press_maybe(m.map(msg)).padding([4, 10]).style(crate::ui::style::form::button_style(false))
}

/// `page` with the preview below it: what was found, the gaps, the section.
fn with_preview<'a>(
    mut page: iced::widget::Column<'a, Message>,
    p: &'a Preview,
    page_width: f32,
) -> iced::widget::Column<'a, Message> {
    use ExtendGradeMsg as M;
    let mut said = column![].spacing(2);
    for l in &p.said {
        said = said.push(text(l.clone()).size(11));
    }
    for (k, g) in p.gaps.iter().enumerate() {
        said = said.push(row![text(g.text.clone()).size(11).width(page_width - 70.0), small_button(t!("Zoom").into_owned(), Some(M::ZoomGap(k)))].spacing(6).align_y(iced::Center));
    }
    page = page.push(scrollable(said).height(90).width(page_width));
    if let Some(section) = &p.section {
        let n = p.chainages.len();
        page = page
            .push(
                row![
                    small_button("<".into(), (p.at > 0).then_some(M::Step(-1))),
                    small_button(">".into(), (p.at + 1 < n).then_some(M::Step(1))),
                    text(crate::tf!("Section {} of {}", p.at + 1, n).into_owned()).size(11),
                ]
                .spacing(6)
                .align_y(iced::Center),
            )
            .push(iced::widget::canvas(SectionCanvas(section)).width(page_width).height(190));
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "SG L EXT 100.120" and "SG L 100.120" a hair apart, and a crowd:
    /// no two labels overlap, and all stay in the picture clear of the
    /// title and the note.
    #[test]
    fn section_labels_keep_apart() {
        let (w, h) = (800.0, 190.0);
        let close = [(Point::new(400.0, 95.0), label_width("SG L EXT 100.120")), (Point::new(401.0, 95.5), label_width("SG L 100.120"))];
        let mut crowd: Vec<(Point, f32)> = close.to_vec();
        for k in 0..8 {
            crowd.push((Point::new(380.0 + 6.0 * k as f32, 90.0 + 2.0 * k as f32), label_width("BAR TOE 99.818")));
        }
        crowd.push((Point::new(795.0, 25.0), label_width("NS 98.597")));
        for labels in [&close[..], &crowd[..]] {
            let at = place_labels(labels, w, h);
            let boxes: Vec<(f32, f32, f32, f32)> = at.iter().zip(labels).map(|(p, (_, width))| (p.x, p.y, p.x + width, p.y + LABEL_HEIGHT)).collect();
            for (i, a) in boxes.iter().enumerate() {
                assert!(a.0 >= 0.0 && a.2 <= w && a.1 >= 22.0 && a.3 <= h - 20.0, "{a:?}");
                for b in &boxes[i + 1..] {
                    assert!(!(a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3), "{a:?} {b:?}");
                }
            }
        }
    }

    fn panel() -> State {
        State {
            strings: vec![("SG EDGE".into(), "SG EDGE".into()), ("3D polyline 2F1 (KERB)".into(), "2F1".into())],
            alignments: vec!["MC01".into()],
            surfaces: vec!["Ground".into()],
            ..State::default()
        }
    }

    #[test]
    fn nothing_is_filled_in() {
        let s = panel();
        assert!(s.command_line().is_err());
        assert!(s.grade.is_empty() && s.distance.is_empty() && s.past.is_empty() && s.spacing.is_empty() && s.cut.is_empty());
    }

    #[test]
    fn the_fields_make_the_command_they_stand_for() {
        use ExtendGradeMsg as M;
        let mut s = panel();
        s.update(M::Start("SG EDGE".into()));
        assert!(s.command_line().unwrap_err().contains("grade"));
        s.update(M::Grade("-3".into()));
        assert!(s.command_line().unwrap_err().contains("how far"));
        s.update(M::Goal(GoalMode::PastString));
        s.update(M::Target("3D polyline 2F1 (KERB)".into()));
        s.update(M::PastMm(true));
        s.update(M::Past("300".into()));
        s.update(M::Side(Side::Both));
        let r = s.request().unwrap();
        assert_eq!((r.target.as_deref(), r.past, r.alignment.clone(), r.side), (Some("2F1"), Some(0.3), None, Some(Side::Both)));
        // The unit is turned: the same length.
        s.update(M::PastMm(false));
        assert_eq!(s.past, "0.3");
        s.update(M::Alignment("MC01".into()));
        s.update(M::Reverse);
        assert!(!s.request().unwrap().reverse, "with an alignment there is no turning round");
        s.update(M::Batter(true));
        assert!(s.command_line().is_err(), "the batter needs its surface and slopes");
        s.update(M::BatterSurface("Ground".into()));
        s.update(M::Cut("2".into()));
        s.update(M::Fill("4".into()));
        s.update(M::BatterReach("30".into()));
        let r = s.request().unwrap();
        assert_eq!((r.batter.as_deref(), r.cut, r.fill, r.batter_reach), (Some("Ground"), Some(2.0), Some(4.0), Some(30.0)));
    }

    #[test]
    fn a_remembered_line_fills_the_fields() {
        let mut s = panel();
        let r = parse(r#"EXTENDGRADE START 2F1 GRADEFROM "SG EDGE" GRADETO 2F1 FACE1 2F1 FACE2 "SG EDGE" PAST 0.38 SPACING 5 NAME X"#).unwrap();
        s.fill_from(&r);
        assert_eq!(s.start.as_deref(), Some("3D polyline 2F1 (KERB)"));
        assert_eq!((s.grade_mode, s.goal, s.past.as_str(), s.spacing.as_str()), (GradeMode::Between, GoalMode::PastFace, "0.38", "5"));
        assert_eq!(s.request().unwrap(), r);
    }
}
