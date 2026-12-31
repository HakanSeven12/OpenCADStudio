//! POINTCLOUDCLASSIFY: the ground and the classes of an attached point cloud,
//! found in the background with progress and Cancel.
//!
//! The settings are typed as `NAME=value` and kept for the session; none has
//! a default. The classes found are kept in memory with the cloud's file
//! (`point_cloud::classes`), never written into it: POINTCLOUDSTYLIZE colours
//! the cloud by them, and SURFACEFROMPOINTCLOUD can take its ground points
//! only.

use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};

use document::Handle;
use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::pointcloud_class::pipeline::{self, PipelineResult};
use crate::modules::civil::pointcloud_class::raised::Patch;
use crate::modules::civil::pointcloud_class::settings::{Kind, Refused, Typed, SETTINGS};
use crate::modules::civil::pointcloud_class::watch::Watch;
use crate::modules::civil::pointcloud_class::{Class, Point};
use crate::scene::model::point_cloud;

/// The command's name.
pub(in crate::app) const NAME: &str = "POINTCLOUDCLASSIFY";

/// The word the finished run sends back, with its number.
const FINISHED: &str = "_FINISHED";

/// How many raised patches the command line names, the largest first; the
/// report has them all.
const NAMED: usize = 10;

/// What the command keeps for the session: the settings typed, the file the
/// next report goes to, and the run going on.
#[derive(Default)]
pub(crate) struct Classify {
    typed: Typed,
    report: Option<String>,
    job: Option<Job>,
    /// The last edit by hand: the cloud's file, its point count and the
    /// changed points with their class before, for UNDO.
    last_edit: Option<HandEdit>,
}

/// A change by hand: the cloud's file, its point count, and the changed
/// points with their class before.
type HandEdit = (std::path::PathBuf, usize, Vec<(usize, u8)>);

/// A run in the background. Nothing is kept until it has finished.
pub(crate) struct Job {
    id: u64,
    cloud: String,
    source: std::path::PathBuf,
    handle: Handle,
    tab: u64,
    stop: Arc<AtomicBool>,
    percent: Arc<AtomicU16>,
    result: Arc<Mutex<Option<PipelineResult>>>,
}

/// The sentence for a refused word.
fn refused_text(refused: &Refused) -> String {
    match refused {
        Refused::Unknown(word) => crate::tf!("\"{}\" is no setting: POINTCLOUDCLASSIFY LIST shows them.", word).into_owned(),
        Refused::NoValue(name) => crate::tf!("{} needs a value: {}=…", name, name).into_owned(),
        Refused::Wrong { name, kind, text } => {
            let wants = match kind {
                Kind::Length => crate::t!("a length above zero"),
                Kind::LengthOrZero => crate::t!("a length of zero or more"),
                Kind::Count => crate::t!("a whole number of one or more"),
                Kind::CountOrZero => crate::t!("a whole number of zero or more"),
                Kind::Share => crate::t!("a number from 0 to 1"),
                Kind::Slope => crate::t!("a number above zero"),
                Kind::LengthOrOff => crate::t!("a length of zero or more, or OFF"),
                Kind::PositiveOrOff => crate::t!("a length above zero, or OFF"),
            };
            crate::tf!("{} is {}, not \"{}\".", name, wants, text).into_owned()
        }
    }
}

impl OpenCADStudio {
    /// The point cloud the command works on: the one selected.
    fn classify_target(&self, i: usize) -> Result<(Handle, String, std::path::PathBuf), String> {
        let doc = &self.tabs[i].scene.session.document;
        let clouds: Vec<(Handle, &document::entities::PointCloudExData)> = self.tabs[i]
            .scene
            .session
            .selection_set
            .selected
            .iter()
            .filter_map(|h| match doc.get_entity(*h) {
                Some(document::EntityType::Extended(x)) => match &x.data {
                    document::entities::ExtendedEntityData::PointCloudEx(d) => Some((*h, d)),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        let [(handle, data)] = clouds[..] else {
            return Err(crate::t!("select one point cloud first.").into_owned());
        };
        let source = point_cloud::resolve_source(doc, data)
            .ok_or_else(|| crate::tf!("the file of point cloud \"{}\" is not found.", data.name).into_owned())?;
        Ok((handle, data.name.clone(), source))
    }

    /// The command line: settings, LIST, REPORT, CANCEL, or a run.
    pub(in crate::app) fn pointcloud_classify(&mut self, i: usize, words: &[&str]) -> Option<Task<Message>> {
        let first = words.first().copied().unwrap_or("");
        if first.eq_ignore_ascii_case(FINISHED) {
            let id = words.get(1).and_then(|w| w.parse().ok()).unwrap_or(0);
            self.pointcloud_classify_finished(id);
            return None;
        }
        if first.eq_ignore_ascii_case("CANCEL") {
            match self.dialogs.pointcloud_classify.job.take() {
                Some(job) => {
                    job.stop.store(true, Ordering::Relaxed);
                    self.command_line.push_info(&crate::tf!("{}: cancelled, no classes kept.", NAME));
                }
                None => self.command_line.push_info(&crate::tf!("{}: nothing is running.", NAME)),
            }
            return None;
        }
        if let Some(job) = &self.dialogs.pointcloud_classify.job {
            let percent = job.percent.load(Ordering::Relaxed);
            self.command_line.push_info(&crate::tf!("{}: point cloud \"{}\" is being classified ({}%). POINTCLOUDCLASSIFY CANCEL stops it.", NAME, job.cloud, percent));
            return None;
        }
        if first.eq_ignore_ascii_case("LIST") {
            self.pointcloud_classify_list();
            return None;
        }
        if first.eq_ignore_ascii_case("UNDO") {
            self.pointcloud_classify_undo();
            return None;
        }
        if words.iter().any(|w| w.split_once('=').is_some_and(|(k, _)| k.eq_ignore_ascii_case("SET"))) {
            if let Err(e) = self.pointcloud_classify_set(i, words) {
                self.command_line.push_error(&format!("{NAME}: {e}"));
            }
            return None;
        }
        let mut settings: Vec<&str> = Vec::new();
        for word in words {
            if let Some(file) = word.split_once('=').filter(|(k, _)| k.eq_ignore_ascii_case("REPORT")).map(|(_, f)| f) {
                let file = file.trim_matches('"');
                self.dialogs.pointcloud_classify.report = (!file.is_empty() && !file.eq_ignore_ascii_case("OFF")).then(|| file.to_string());
            } else {
                settings.push(word);
            }
        }
        let length = |t: &str| crate::entities::common::parse_typed_length(t);
        let number = |t: &str| crate::entities::entry::parse_entry(t, crate::entities::entry::EntryKind::Scalar).ok();
        if let Err(refused) = self.dialogs.pointcloud_classify.typed.take(&settings, length, number) {
            self.command_line.push_error(&format!("{NAME}: {}", refused_text(&refused)));
            return None;
        }
        let settings = match self.dialogs.pointcloud_classify.typed.pipeline() {
            Ok(settings) => settings,
            Err(missing) => {
                let missing = missing.join(", ");
                if self.dialogs.pointcloud_classify.typed.missing().is_empty() {
                    self.command_line.push_error(&crate::tf!("{}: the vegetation heights have to rise: {}.", NAME, missing));
                } else {
                    self.command_line.push_info(&crate::tf!("{}: not typed yet: {}. Type them as POINTCLOUDCLASSIFY NAME=value …; POINTCLOUDCLASSIFY LIST says what each one does.", NAME, missing));
                }
                return None;
            }
        };
        // Nothing selected: the cloud is asked for, and the command comes
        // back with the settings already kept.
        if self.tabs[i].scene.selected_entities().is_empty() {
            use crate::command::CadCommand;
            let cmd = crate::modules::draw::select::SelectObjectsCommand::new(NAME);
            self.command_line.push_info(&cmd.prompt());
            self.tabs[i].active_cmd = Some(Box::new(cmd));
            return None;
        }
        let (handle, cloud_name, source) = match self.classify_target(i) {
            Ok(target) => target,
            Err(e) => {
                self.command_line.push_error(&format!("{NAME}: {e}"));
                return None;
            }
        };
        let doc = &self.tabs[i].scene.session.document;
        let cloud = super::surfaces::cloud_points(doc).into_iter().find(|c| c.0 == handle)?;
        if cloud.2.is_empty() {
            self.command_line.push_error(&crate::tf!("{}: point cloud \"{}\" has no points that can be read.", NAME, cloud_name));
            return None;
        }
        let points: Vec<Point> = cloud.2.iter().map(|p| Point::new(p[0], p[1], p[2])).collect();
        self.command_line.push_info(&crate::tf!("{}: classifying {} points of point cloud \"{}\" in the background. POINTCLOUDCLASSIFY CANCEL stops it.", NAME, points.len(), cloud_name));
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let job = Job {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            cloud: cloud_name,
            source,
            handle,
            tab: self.tabs[i].id,
            stop: Arc::default(),
            percent: Arc::default(),
            result: Arc::default(),
        };
        let (id, stop, percent, result) = (job.id, job.stop.clone(), job.percent.clone(), job.result.clone());
        self.dialogs.pointcloud_classify.job = Some(job);
        let work = move || {
            let permille = AtomicU16::new(0);
            let working = AtomicBool::new(true);
            let found = std::thread::scope(|scope| {
                // The status bar shows per cent; the run counts tenths.
                scope.spawn(|| {
                    while working.load(Ordering::Relaxed) {
                        percent.store(permille.load(Ordering::Relaxed) / 10, Ordering::Relaxed);
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                });
                let found = pipeline::run_watched(points, &settings, &Watch::new(&stop, &permille));
                working.store(false, Ordering::Relaxed);
                found
            });
            *result.lock().unwrap_or_else(|p| p.into_inner()) = found;
        };
        let label = crate::t!("Classify point cloud").into_owned();
        Some(crate::app::update::background_task_with_progress(label, self.dialogs.pointcloud_classify.job.as_ref().map(|j| j.percent.clone()), work, move |()| {
            Message::Command(format!("{NAME} {FINISHED} {id}"))
        }))
    }

    /// The run `id` has ended: keep its classes, say what it found, write
    /// the report, and draw the cloud again.
    fn pointcloud_classify_finished(&mut self, id: u64) {
        let Some(job) = self.dialogs.pointcloud_classify.job.take_if(|job| job.id == id) else { return };
        let Some(found) = job.result.lock().unwrap_or_else(|p| p.into_inner()).take() else {
            self.command_line.push_info(&crate::tf!("{}: cancelled, no classes kept.", NAME));
            return;
        };
        let values: Vec<u8> = found.cloud.points.iter().map(|p| p.class.as_u8()).collect();
        if !point_cloud::classes::set(&job.source, values) {
            self.command_line.push_error(&crate::tf!("{}: the file of point cloud \"{}\" is not found; no classes kept.", NAME, job.cloud));
            return;
        }
        let counts: Vec<String> = found
            .report
            .counts
            .iter()
            .filter(|(_, n)| *n > 0)
            .map(|(class, n)| format!("{} {}", n, class_name(*class)))
            .collect();
        self.command_line.push_output(&crate::tf!("{}: point cloud \"{}\": {} in {} s.", NAME, job.cloud, counts.join(", "), format!("{:.1}", found.report.elapsed.as_secs_f64())));
        self.pointcloud_classify_name_raised(&found.report.raised);
        self.command_line.push_info(&crate::t!("POINTCLOUDSTYLIZE › Classification colours it by class; SURFACEFROMPOINTCLOUD › Ground points only makes a surface of the ground."));
        if let Some(file) = self.dialogs.pointcloud_classify.report.clone() {
            let text = std::path::PathBuf::from(&file);
            let csv = text.with_extension("csv");
            match std::fs::write(&text, found.report.to_text()).and_then(|()| std::fs::write(&csv, found.report.to_csv())) {
                Ok(()) => self.command_line.push_info(&crate::tf!("{}: report saved: {} (and {})", NAME, text.display(), csv.display())),
                Err(e) => self.command_line.push_error(&crate::tf!("{}: unable to save the report {}: {}", NAME, text.display(), e)),
            }
        }
        // The cloud is drawn again with its new classes.
        if let Some(i) = self.tabs.iter().position(|tab| tab.id == job.tab) {
            self.tabs[i].scene.bump_entities(&[(job.handle, crate::scene::ChangeKind::Modified)]);
        }
    }

    /// The patches on steep sides, those left out of the ground and those that
    /// stayed: no point says whether it is a roof or ground with walls.
    fn pointcloud_classify_name_raised(&mut self, raised: &[Patch]) {
        for out in [true, false] {
            let patches: Vec<&Patch> = raised.iter().filter(|patch| patch.out == out).collect();
            if patches.is_empty() {
                continue;
            }
            self.command_line.push_info(&if out {
                crate::tf!("{}: {} raised patch(es) with steep sides all round were taken for buildings. Ground with walls and no way up looks the same: check them, SET=GROUND gives one back.", NAME, patches.len())
            } else {
                crate::tf!("{}: {} raised patch(es) with steep sides stayed ground, as they go on to the edge of the cloud. Check them, SET=BUILDING makes one a building.", NAME, patches.len())
            });
            let length = |v: f64| format!("{v:.1}");
            for Patch { size, height, middle, .. } in patches.iter().take(NAMED) {
                let line = crate::tf!("{} x {}, {} high, at {}, {}", length(size[0]), length(size[1]), length(*height), length(middle[0]), length(middle[1]));
                self.command_line.push_info(&format!("  {line}"));
            }
            if patches.len() > NAMED {
                let line = crate::tf!("and {} more: REPORT=<file.txt> lists them all.", patches.len() - NAMED);
                self.command_line.push_info(&format!("  {line}"));
            }
        }
    }

    /// SET=: the points of the selected cloud inside the selected closed
    /// outlines get a class by hand.
    fn pointcloud_classify_set(&mut self, i: usize, words: &[&str]) -> Result<(), String> {
        use crate::modules::civil::pointcloud_class::reclass::{edit_values, Polygon, ValueEdit};
        let (mut target, mut only, mut low, mut high) = (None, None, None, None);
        for word in words {
            let (key, value) = word.split_once('=').unwrap_or((word, ""));
            let class = |text: &str| class_number(text).ok_or_else(|| crate::tf!("\"{}\" is no class: GROUND, LOWVEG, MEDIUMVEG, HIGHVEG, BUILDING, LOWNOISE, HIGHNOISE, UNCLASSIFIED or a class number.", text).into_owned());
            let level = |text: &str| crate::entities::common::parse_typed_length(text).filter(|v| v.is_finite()).ok_or_else(|| crate::tf!("{} is a level, not \"{}\".", key.to_ascii_uppercase(), text).into_owned());
            match key.to_ascii_uppercase().as_str() {
                "SET" => target = Some(class(value)?),
                "FROM" => only = Some(value.split(',').map(class).collect::<Result<Vec<u8>, String>>()?),
                "LOW" => low = Some(level(value)?),
                "HIGH" => high = Some(level(value)?),
                _ => return Err(crate::tf!("\"{}\" is no word of a change by hand: SET=, FROM=, LOW=, HIGH=.", word).into_owned()),
            }
        }
        let target = target.unwrap_or(1);
        let heights = match (low, high) {
            (None, None) => None,
            (Some(low), Some(high)) if low <= high => Some((low, high)),
            _ => return Err(crate::t!("LOW= and HIGH= go together, LOW below HIGH.").into_owned()),
        };
        let doc = &self.tabs[i].scene.session.document;
        let mut clouds = Vec::new();
        let mut rings = Vec::new();
        for h in self.tabs[i].scene.session.selection_set.selected.iter().copied() {
            match doc.get_entity(h) {
                Some(document::EntityType::Extended(x)) => {
                    if let document::entities::ExtendedEntityData::PointCloudEx(d) = &x.data {
                        clouds.push((h, d));
                    }
                }
                Some(_) => {
                    if let Ok(ring) = crate::modules::civil::surface_offset::outline(doc, h) {
                        rings.push(Polygon::new(ring.iter().map(|p| (p.x, p.y)).collect()));
                    }
                }
                None => {}
            }
        }
        let [(handle, data)] = clouds[..] else {
            return Err(crate::t!("select one point cloud and the closed outlines whose points change class.").into_owned());
        };
        if rings.is_empty() {
            return Err(crate::t!("select one point cloud and the closed outlines whose points change class.").into_owned());
        }
        let name = data.name.clone();
        let source = point_cloud::resolve_source(doc, data).ok_or_else(|| crate::tf!("the file of point cloud \"{}\" is not found.", name).into_owned())?;
        let cloud = super::surfaces::cloud_points(doc).into_iter().find(|c| c.0 == handle).ok_or_else(|| crate::tf!("point cloud \"{}\" has no points that can be read.", name).into_owned())?;
        let positions = cloud.2;
        let mut values = cloud.4.map_or_else(|| vec![1; positions.len()], |classes| classes.to_vec());
        let changes = edit_values(&positions, &mut values, &rings, &ValueEdit { target, only, heights });
        if !point_cloud::classes::set(&source, values) {
            return Err(crate::tf!("the file of point cloud \"{}\" is not found.", name).into_owned());
        }
        self.command_line.push_output(&crate::tf!("{}: {} points of point cloud \"{}\" are now {}. POINTCLOUDCLASSIFY UNDO takes it back.", NAME, changes.len(), name, class_name_of(target)));
        self.dialogs.pointcloud_classify.last_edit = Some((source, positions.len(), changes));
        self.tabs[i].scene.bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
        Ok(())
    }

    /// UNDO: the last change by hand taken back.
    fn pointcloud_classify_undo(&mut self) {
        let Some((source, count, changes)) = self.dialogs.pointcloud_classify.last_edit.take() else {
            self.command_line.push_info(&crate::tf!("{}: no change by hand to take back.", NAME));
            return;
        };
        let Some(found) = point_cloud::classes::get(&source, count) else {
            self.command_line.push_info(&crate::tf!("{}: the classes changed since; nothing taken back.", NAME));
            return;
        };
        let mut values = (*found.values).clone();
        for (index, before) in &changes {
            values[*index] = *before;
        }
        point_cloud::classes::set(&source, values);
        self.command_line.push_output(&crate::tf!("{}: {} points have their class back.", NAME, changes.len()));
        for tab in &mut self.tabs {
            let doc = &tab.scene.session.document;
            let clouds: Vec<Handle> = doc
                .entities()
                .filter(|e| matches!(e, document::EntityType::Extended(x) if matches!(&x.data, document::entities::ExtendedEntityData::PointCloudEx(d) if point_cloud::resolve_source(doc, d).as_deref() == Some(source.as_path()))))
                .map(|e| e.common().handle)
                .collect();
            let changed: Vec<_> = clouds.into_iter().map(|h| (h, crate::scene::ChangeKind::Modified)).collect();
            tab.scene.bump_entities(&changed);
        }
    }

    /// Every setting, what it does, and the value typed.
    fn pointcloud_classify_list(&mut self) {
        let typed = &self.dialogs.pointcloud_classify.typed;
        let mut lines = vec![crate::tf!("{} settings (lengths in drawing units):", NAME).into_owned()];
        for s in SETTINGS.iter() {
            let value = match typed.get(s.name) {
                Some(crate::modules::civil::pointcloud_class::settings::Value::Number(v)) => v.to_string(),
                Some(crate::modules::civil::pointcloud_class::settings::Value::Off) => "OFF".to_string(),
                None => crate::t!("not typed").into_owned(),
            };
            lines.push(format!("  {:<15} {:<10} {}", s.name, value, crate::t!(s.meaning)));
        }
        for line in lines {
            self.command_line.push_info(&line);
        }
    }
}

/// The class number of a word: a name or a number.
fn class_number(word: &str) -> Option<u8> {
    let class = match word.to_ascii_uppercase().as_str() {
        "UNCLASSIFIED" => Class::Unclassified,
        "GROUND" => Class::Ground,
        "LOWVEG" => Class::Low,
        "MEDIUMVEG" => Class::Medium,
        "HIGHVEG" => Class::High,
        "BUILDING" => Class::Building,
        "LOWNOISE" => Class::LowNoise,
        "HIGHNOISE" => Class::HighNoise,
        _ => return word.parse::<u8>().ok(),
    };
    Some(class.as_u8())
}

/// The name of a class number in the user's language, or the number.
fn class_name_of(value: u8) -> String {
    match Class::from_u8(value) {
        Some(class) => class_name(class),
        None => crate::tf!("class {}", value).into_owned(),
    }
}

/// The name of a class in the user's language.
fn class_name(class: Class) -> String {
    match class {
        Class::Unclassified => crate::t!("not classified"),
        Class::Ground => crate::t!("ground"),
        Class::Low => crate::t!("low vegetation"),
        Class::Medium => crate::t!("medium vegetation"),
        Class::High => crate::t!("high vegetation"),
        Class::Building => crate::t!("building"),
        Class::LowNoise => crate::t!("low noise"),
        Class::HighNoise => crate::t!("high noise"),
    }
    .into_owned()
}

fn start_pointcloud_classify(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let words: Vec<&str> = command_text.split_whitespace().skip(1).collect();
    Some(app.pointcloud_classify(i, &words).unwrap_or_else(Task::none))
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_pointcloud_classify,
});

#[cfg(test)]
#[path = "pointcloud_classify_tests.rs"]
pub(super) mod tests;
