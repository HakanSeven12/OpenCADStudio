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
use crate::modules::civil::pointcloud_class::settings::{Kind, Refused, Typed, SETTINGS};
use crate::modules::civil::pointcloud_class::watch::Watch;
use crate::modules::civil::pointcloud_class::{Class, Point};
use crate::scene::model::point_cloud;

/// The command's name.
pub(in crate::app) const NAME: &str = "POINTCLOUDCLASSIFY";

/// The word the finished run sends back, with its number.
const FINISHED: &str = "_FINISHED";

/// What the command keeps for the session: the settings typed, the file the
/// next report goes to, and the run going on.
#[derive(Default)]
pub(crate) struct Classify {
    typed: Typed,
    report: Option<String>,
    job: Option<Job>,
}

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
        let Some(cloud) = super::surfaces::cloud_points(doc).into_iter().find(|c| c.0 == handle) else {
            return None;
        };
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
mod tests;
