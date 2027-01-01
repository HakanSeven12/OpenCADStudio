//! STOCKPILEVOLUME: the volume of the stockpiles of an attached point cloud,
//! measured in the background with progress and Cancel.
//!
//! Select the point cloud, and with it, when wanted, the closed outlines of
//! drawn toes and the lines that cut a pile in two. The settings are typed as
//! `NAME=value` and kept for the session; none has a default. The toes found
//! are drawn as closed polylines on the layer "Stockpile toes" (one undo
//! step); the volumes go to the command line and, when REPORT= is typed, to a
//! text and a CSV file. The attached file is never changed.

use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};

use document::entities::{LwPolyline, LwVertex};
use document::{EntityType, Handle};
use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::pointcloud_class::watch::Watch;
use crate::modules::civil::pointcloud_class::Point;
use crate::modules::civil::stockpile::report::Report;
use crate::modules::civil::stockpile::run::{self, Found, Input, Note};
use crate::modules::civil::stockpile::settings::{BaseChoice, Kind, NotReady, Refused, Typed, SETTINGS};
use crate::modules::civil::stockpile::{Error, MetresPerUnit};
use crate::scene::model::point_cloud;

/// The command's name.
pub(in crate::app) const NAME: &str = "STOCKPILEVOLUME";

/// The word the finished run sends back, with its number.
const FINISHED: &str = "_FINISHED";

/// The layer the toes found are drawn on.
pub(in crate::app) const LAYER: &str = "Stockpile toes";

/// What the command keeps for the session.
#[derive(Default)]
pub(crate) struct Stockpile {
    typed: Typed,
    job: Option<Job>,
}

/// A run in the background.
pub(crate) struct Job {
    id: u64,
    cloud: String,
    tab: u64,
    unit: f64,
    settings: Vec<(String, String)>,
    started: std::time::Instant,
    stop: Arc<AtomicBool>,
    percent: Arc<AtomicU16>,
    result: Arc<Mutex<Option<Result<Found, Error>>>>,
}

/// The sentence for a refused word.
fn refused_text(refused: &Refused) -> String {
    match refused {
        Refused::Unknown(word) => crate::tf!("\"{}\" is no setting: STOCKPILEVOLUME LIST shows them.", word).into_owned(),
        Refused::NoValue(name) => crate::tf!("{} needs a value: {}=…", name, name).into_owned(),
        Refused::Wrong { name, kind, text } => {
            let wants = match kind {
                Kind::Length => crate::t!("a length above zero").into_owned(),
                Kind::Area => crate::t!("an area above zero").into_owned(),
                Kind::Level => crate::t!("a level").into_owned(),
                Kind::DensityOrOff => crate::t!("tonnes per cubic metre above zero, or OFF").into_owned(),
                Kind::Choice(words) => crate::tf!("one of {}", words.join(", ")).into_owned(),
                Kind::Name => crate::t!("a name").into_owned(),
            };
            crate::tf!("{} is {}, not \"{}\".", name, wants, text).into_owned()
        }
    }
}

/// What was selected: the one point cloud, the closed outlines and the lines.
struct Picked {
    cloud: Handle,
    name: String,
    toes: Vec<Vec<[f64; 2]>>,
    lines: Vec<[[f64; 2]; 2]>,
    other: usize,
}

impl OpenCADStudio {
    fn stockpile_picked(&self, i: usize) -> Result<Picked, String> {
        let doc = &self.tabs[i].scene.session.document;
        let mut clouds = Vec::new();
        let (mut toes, mut lines, mut other) = (Vec::new(), Vec::new(), 0);
        let mut selected: Vec<Handle> = self.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        selected.sort_by_key(|h| h.value());
        for h in selected {
            match doc.get_entity(h) {
                Some(EntityType::Extended(x)) => match &x.data {
                    document::entities::ExtendedEntityData::PointCloudEx(d) => clouds.push((h, d)),
                    _ => other += 1,
                },
                Some(EntityType::Line(line)) => lines.push([[line.start.x, line.start.y], [line.end.x, line.end.y]]),
                Some(_) => match crate::modules::civil::surface_offset::outline(doc, h) {
                    Ok(ring) => toes.push(ring.iter().map(|p| [p.x, p.y]).collect()),
                    Err(_) => other += 1,
                },
                None => {}
            }
        }
        let [(cloud, data)] = clouds[..] else {
            return Err(crate::t!("select one point cloud, with the drawn toes and the cutting lines when wanted.").into_owned());
        };
        if point_cloud::resolve_source(doc, data).is_none() {
            return Err(crate::tf!("the file of point cloud \"{}\" is not found.", data.name).into_owned());
        }
        Ok(Picked { cloud, name: data.name.clone(), toes, lines, other })
    }

    /// The command line: settings, LIST, CANCEL, or a run.
    pub(in crate::app) fn stockpile_volume(&mut self, i: usize, words: &[&str]) -> Option<Task<Message>> {
        let first = words.first().copied().unwrap_or("");
        if first.eq_ignore_ascii_case(FINISHED) {
            let id = words.get(1).and_then(|w| w.parse().ok()).unwrap_or(0);
            self.stockpile_volume_finished(id);
            return None;
        }
        if first.eq_ignore_ascii_case("CANCEL") {
            match self.dialogs.stockpile_volume.job.take() {
                Some(job) => {
                    job.stop.store(true, Ordering::Relaxed);
                    self.command_line.push_info(&crate::tf!("{}: cancelled, nothing drawn.", NAME));
                }
                None => self.command_line.push_info(&crate::tf!("{}: nothing is running.", NAME)),
            }
            return None;
        }
        if let Some(job) = &self.dialogs.stockpile_volume.job {
            let percent = job.percent.load(Ordering::Relaxed);
            self.command_line.push_info(&crate::tf!("{}: the piles of point cloud \"{}\" are being measured ({}%). STOCKPILEVOLUME CANCEL stops it.", NAME, job.cloud, percent));
            return None;
        }
        if first.eq_ignore_ascii_case("LIST") {
            self.stockpile_volume_list();
            return None;
        }
        let length = |t: &str| crate::entities::common::parse_typed_length(t);
        let number = |t: &str| crate::entities::entry::parse_entry(t, crate::entities::entry::EntryKind::Scalar).ok();
        if let Err(refused) = self.dialogs.stockpile_volume.typed.take(words, length, number) {
            self.command_line.push_error(&format!("{NAME}: {}", refused_text(&refused)));
            return None;
        }
        let choices = match self.dialogs.stockpile_volume.typed.choices() {
            Ok(choices) => choices,
            Err(NotReady::Missing(missing)) => {
                self.command_line.push_info(&crate::tf!("{}: not typed yet: {}. Type them as STOCKPILEVOLUME NAME=value …; STOCKPILEVOLUME LIST says what each one does.", NAME, missing.join(", ")));
                return None;
            }
            Err(NotReady::PlaneNeedsDrawnToe) => {
                self.command_line.push_error(&crate::tf!("{}: BASE=PLANE is fitted through the ground at a drawn toe: type TOE=DRAWN and select the toes, or choose BASE=LEVEL or BASE=SURFACE.", NAME));
                return None;
            }
        };
        if self.tabs[i].scene.selected_entities().is_empty() {
            use crate::command::CadCommand;
            let cmd = crate::modules::draw::select::SelectObjectsCommand::new(NAME);
            self.command_line.push_info(&cmd.prompt());
            self.tabs[i].active_cmd = Some(Box::new(cmd));
            return None;
        }
        let fail = |app: &mut Self, e: String| {
            app.command_line.push_error(&format!("{NAME}: {e}"));
            None
        };
        let picked = match self.stockpile_picked(i) {
            Ok(picked) => picked,
            Err(e) => return fail(self, e),
        };
        if !choices.find && picked.toes.is_empty() {
            return fail(self, crate::t!("TOE=DRAWN needs the closed outlines of the toes selected with the point cloud.").into_owned());
        }
        let doc = &self.tabs[i].scene.session.document;
        let cloud = super::surfaces::cloud_points(doc).into_iter().find(|c| c.0 == picked.cloud)?;
        let points: Vec<Point> = if choices.ground_only {
            let Some(classes) = &cloud.4 else {
                return fail(self, crate::tf!("POINTS=GROUND needs the classes of point cloud \"{}\": run POINTCLOUDCLASSIFY first, or type POINTS=ALL.", picked.name).into_owned());
            };
            cloud.2.iter().zip(classes.iter()).filter(|(_, c)| **c == 2).map(|(p, _)| Point::new(p[0], p[1], p[2])).collect()
        } else {
            cloud.2.iter().map(|p| Point::new(p[0], p[1], p[2])).collect()
        };
        if points.is_empty() {
            return fail(self, crate::tf!("point cloud \"{}\" has no points to measure.", picked.name).into_owned());
        }
        let base_surface = match &choices.base {
            BaseChoice::Surface(name) => {
                let found = super::surfaces::surfaces(doc).into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name));
                let Some(tin) = found.and_then(|(_, h)| crate::entities::civil::engine_tin(doc, Handle::new(h))) else {
                    return fail(self, crate::tf!("no surface named \"{}\".", name).into_owned());
                };
                Some(tin)
            }
            _ => None,
        };
        let unit = crate::entities::civil::metres_per_unit(doc);
        if picked.other > 0 {
            self.command_line.push_info(&crate::tf!("{}: {} selected objects are neither a closed outline nor a line, and are left out.", NAME, picked.other));
        }
        self.warn_of_floating_clouds(i, &[picked.cloud]);
        self.command_line.push_info(&crate::tf!("{}: measuring the piles of point cloud \"{}\" ({} points) in the background. STOCKPILEVOLUME CANCEL stops it.", NAME, picked.name, points.len()));
        let input = Input { points, choices, base_surface, toes: picked.toes, lines: picked.lines, unit };
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let job = Job {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            cloud: picked.name,
            tab: self.tabs[i].id,
            unit,
            settings: self.dialogs.stockpile_volume.typed.described(),
            started: std::time::Instant::now(),
            stop: Arc::default(),
            percent: Arc::default(),
            result: Arc::default(),
        };
        let (id, stop, percent, result) = (job.id, job.stop.clone(), job.percent.clone(), job.result.clone());
        self.dialogs.stockpile_volume.job = Some(job);
        let progress = percent.clone();
        let work = move || {
            let permille = AtomicU16::new(0);
            let found = run::run(&input, &Watch::new(&stop, &permille));
            percent.store(100, Ordering::Relaxed);
            if let Some(found) = found {
                *result.lock().unwrap_or_else(|p| p.into_inner()) = Some(found);
            }
        };
        let label = crate::t!("Measure stockpiles").into_owned();
        Some(crate::app::update::background_task_with_progress(label, Some(progress), work, move |()| Message::Command(format!("{NAME} {FINISHED} {id}"))))
    }

    /// The run `id` has ended: say the volumes, draw the toes found, write
    /// the report.
    fn stockpile_volume_finished(&mut self, id: u64) {
        let Some(job) = self.dialogs.stockpile_volume.job.take_if(|job| job.id == id) else { return };
        let found = match job.result.lock().unwrap_or_else(|p| p.into_inner()).take() {
            None => {
                self.command_line.push_info(&crate::tf!("{}: cancelled, nothing drawn.", NAME));
                return;
            }
            Some(Err(e)) => {
                self.command_line.push_error(&format!("{NAME}: {}", e.0));
                return;
            }
            Some(Ok(found)) => found,
        };
        let (square, cube) = (job.unit.powi(2), job.unit.powi(3));
        if found.piles.is_empty() {
            self.command_line.push_info(&crate::tf!("{}: point cloud \"{}\": no pile found.", NAME, job.cloud));
        }
        for pile in &found.piles {
            let tonnes = pile.tonnes.map(|t| crate::tf!(", {} t", format!("{t:.1}")).into_owned()).unwrap_or_default();
            self.command_line.push_output(&crate::tf!(
                "{}: {} above the base, {} below it (m3), toe {} m2{}.",
                pile.name,
                format!("{:.2}", pile.volume_above * cube),
                format!("{:.2}", pile.volume_below * cube),
                format!("{:.1}", pile.toe_area * square),
                tonnes
            ));
        }
        for note in &found.notes {
            let text = match note {
                Note::ToeRefused(n, why) => crate::tf!("drawn toe {} is left out: {}", n, why),
                Note::PileRefused(name, why) => crate::tf!("{} is not measured: {}", name, why),
                Note::LineUnused(n) => crate::tf!("line {} cuts no pile in two.", n),
                Note::LineEndsInside(n, name) => crate::tf!("line {} ends inside {}, which is not cut: draw the line right across it.", n, name),
                Note::LineSecond(n) => crate::tf!("line {} cuts a pile another line already cuts; one line a pile.", n),
            };
            self.command_line.push_info(&format!("{NAME}: {text}"));
        }
        if let Some(i) = self.tabs.iter().position(|tab| tab.id == job.tab) {
            if !found.found_toes.is_empty() {
                self.push_undo_snapshot(i, NAME);
                self.ensure_layer(i, LAYER);
                let entities: Vec<EntityType> = found
                    .found_toes
                    .iter()
                    .map(|toe| {
                        let mut line = LwPolyline::new();
                        line.vertices = toe.points().iter().map(|p| LwVertex::new(document::types::Vector2::new(p[0], p[1]))).collect();
                        line.is_closed = true;
                        line.common.layer = LAYER.to_string();
                        EntityType::LwPolyline(line)
                    })
                    .collect();
                let count = entities.len();
                self.tabs[i].scene.add_entities(entities);
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                self.command_line.push_info(&crate::tf!("{}: {} toes drawn on layer \"{}\" (one undo step).", NAME, count, LAYER));
            }
        }
        if let Some(file) = self.dialogs.stockpile_volume.typed.report().map(str::to_string) {
            let report = Report::new(found.piles, job.settings, MetresPerUnit::new(job.unit), job.started.elapsed());
            let text = std::path::PathBuf::from(&file);
            let csv = text.with_extension("csv");
            match std::fs::write(&text, report.to_text()).and_then(|()| std::fs::write(&csv, report.to_csv())) {
                Ok(()) => self.command_line.push_info(&crate::tf!("{}: report saved: {} (and {})", NAME, text.display(), csv.display())),
                Err(e) => self.command_line.push_error(&crate::tf!("{}: unable to save the report {}: {}", NAME, text.display(), e)),
            }
        }
    }

    /// Every setting, what it does, and the value typed.
    fn stockpile_volume_list(&mut self) {
        let typed = &self.dialogs.stockpile_volume.typed;
        let mut lines = vec![crate::tf!("{} settings (lengths in drawing units):", NAME).into_owned()];
        for s in SETTINGS.iter() {
            use crate::modules::civil::stockpile::settings::Value;
            let value = match typed.get(s.name) {
                Some(Value::Number(v)) => v.to_string(),
                Some(Value::Off) => "OFF".to_string(),
                Some(Value::Word(w)) => w.clone(),
                None => crate::t!("not typed").into_owned(),
            };
            lines.push(format!("  {:<14} {:<10} {}", s.name, value, crate::t!(s.meaning)));
        }
        for line in lines {
            self.command_line.push_info(&line);
        }
    }
}

fn start_stockpile_volume(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let words: Vec<&str> = command_text.split_whitespace().skip(1).collect();
    Some(app.stockpile_volume(i, &words).unwrap_or_else(Task::none))
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_stockpile_volume,
});

#[cfg(test)]
#[path = "stockpile_volume_tests.rs"]
mod tests;
