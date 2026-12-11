//! ADJUSTNETWORK: a least squares adjustment of the raw observations of a
//! Trimble JobXML (`.jxl`) file, with the points the user holds, and the
//! adjusted coordinates written to the drawing's COGO points of the same
//! names as one undo step (#4613).
//!
//! The file is read and adjusted by `ocs_survey` and left as it is; the
//! drawing only gets the coordinates, and the report (HTML) is saved next
//! to the file.
//!
//! `ADJUSTNETWORK "<file>" ["<file>" ...] [3D|2D|1D] HOLD <a,b,...>` holds
//! the named points fixed. Several files (a GNSS day and a total station
//! day, say) adjust as one network, joined by point name; each keeps its
//! own setups and orientations, and the report names each observation's
//! file. `FREE` adjusts a free network (inner constraints); `FREE <a>,<b>`
//! holds point `a` and the azimuth from `a` to `b`, TBC's minimally
//! constrained adjustment. Without a hold the command asks for one.

use std::collections::{HashMap, HashSet};

use document::classes::civil as c3d;
use document::types::Vector3;
use document::Handle;
use glam::DVec3;
use iced::Task;
use ocs_survey::adjust::{self, build, Dimension, Hold, Source};

use super::point_status::{self, Status};
use crate::app::{Message, OpenCADStudio};
use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};

const NAME: &str = "ADJUSTNETWORK";

/// Which points hold the network.
#[derive(Debug, Clone, PartialEq)]
enum Held {
    /// These points, fixed.
    Points(Vec<String>),
    /// None: a free network; or one point and the azimuth to another.
    Free(Option<(String, String)>),
}

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq, Default)]
struct Request {
    /// The field files, one or more.
    paths: Vec<String>,
    dimension: Option<Dimension>,
    held: Option<Held>,
}

fn dimension_word(word: &str) -> Option<Dimension> {
    match word.to_ascii_uppercase().as_str() {
        "3D" | "3" => Some(Dimension::Full),
        "2D" | "2" => Some(Dimension::Horizontal),
        "1D" | "1" => Some(Dimension::Vertical),
        _ => None,
    }
}

fn dimension_text(d: Dimension) -> &'static str {
    match d {
        Dimension::Full => "3D",
        Dimension::Horizontal => "2D",
        Dimension::Vertical => "1D",
    }
}

fn is_keyword(word: &str) -> bool {
    dimension_word(word).is_some()
        || word.eq_ignore_ascii_case("HOLD")
        || word.eq_ignore_ascii_case("FREE")
}

/// Point names given comma separated (spaces around them ignored).
fn names(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .collect()
}

/// The request in `command_text` (`ADJUSTNETWORK "<file>" ["<file>" ...]
/// [3D|2D|1D] [HOLD a,b | FREE [a,b]]`). File names may be quoted, and
/// several must be; one unquoted runs to the first keyword.
fn parse(command_text: &str) -> Result<Request, String> {
    let mut rest = command_text
        .trim_start()
        .split_once(char::is_whitespace)
        .map_or("", |(_, r)| r.trim())
        .to_string();
    let mut paths = Vec::new();
    while let Some(quoted) = rest.strip_prefix('"') {
        let (path, after) = quoted.split_once('"').unwrap_or((quoted, ""));
        if !path.trim().is_empty() {
            paths.push(path.to_string());
        }
        rest = after.trim().to_string();
    }
    if paths.is_empty() {
        let words: Vec<&str> = rest.split_whitespace().collect();
        let end = words
            .iter()
            .position(|w| is_keyword(w))
            .unwrap_or(words.len());
        if end > 0 {
            paths.push(words[..end].join(" "));
        }
        rest = words[end..].join(" ");
    }
    let mut request = Request {
        paths,
        ..Request::default()
    };
    let words: Vec<&str> = rest.split_whitespace().collect();
    let mut k = 0;
    while k < words.len() {
        let word = words[k];
        if let Some(d) = dimension_word(word) {
            request.dimension = Some(d);
        } else if word.eq_ignore_ascii_case("HOLD") {
            // Names up to the next keyword, so "HOLD A, B" reads too.
            let mut list = String::new();
            while k + 1 < words.len() && !is_keyword(words[k + 1]) {
                k += 1;
                list.push_str(words[k]);
                list.push(',');
            }
            let held = names(&list);
            if held.is_empty() {
                return Err(crate::t!("HOLD needs the names of the points to hold.").into_owned());
            }
            request.held = Some(Held::Points(held));
        } else if word.eq_ignore_ascii_case("FREE") {
            let mut list = String::new();
            while k + 1 < words.len() && !is_keyword(words[k + 1]) {
                k += 1;
                list.push_str(words[k]);
                list.push(',');
            }
            let pair = names(&list);
            request.held = Some(Held::Free(match pair.as_slice() {
                [] => None,
                [a, b] => Some((a.clone(), b.clone())),
                _ => {
                    return Err(crate::t!(
                        "FREE takes no point, or the point to hold and the point to hold the azimuth to."
                    )
                    .into_owned())
                }
            }));
        } else {
            return Err(crate::tf!("ADJUSTNETWORK: unknown option: {}", word).to_string());
        }
        k += 1;
    }
    Ok(request)
}

/// The command line of a complete request.
fn command_line(paths: &[String], dimension: Dimension, held: &Held) -> String {
    let held = match held {
        Held::Points(p) => format!("HOLD {}", p.join(",")),
        Held::Free(None) => "FREE".to_string(),
        Held::Free(Some((a, b))) => format!("FREE {a},{b}"),
    };
    let files: Vec<String> = paths.iter().map(|p| format!("\"{p}\"")).collect();
    format!(
        "{NAME} {} {} {held}",
        files.join(" "),
        dimension_text(dimension)
    )
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Dimension,
    Hold,
    Azimuth,
}

/// The questions after the file: what to adjust and what to hold.
struct AdjustPrompt {
    paths: Vec<String>,
    /// The files' keyed-in points: the hold offered at Enter.
    control: Vec<String>,
    dimension: Dimension,
    step: Step,
}

impl AdjustPrompt {
    fn finish(&self, held: Held) -> CmdResult {
        CmdResult::Dispatch(command_line(&self.paths, self.dimension, &held))
    }
}

impl CadCommand for AdjustPrompt {
    fn name(&self) -> &'static str {
        NAME
    }

    fn prompt(&self) -> String {
        match self.step {
            Step::Dimension => crate::t!("Adjust [3D/2D/1D] <3D>:").into_owned(),
            Step::Hold if self.control.is_empty() => {
                crate::t!("Points to hold, comma separated, or [Free]:").into_owned()
            }
            Step::Hold => crate::tf!(
                "Points to hold, comma separated, or [Free] <{}>:",
                self.control.join(",")
            )
            .to_string(),
            Step::Azimuth => crate::t!(
                "Point to hold and point to hold the azimuth to, comma separated <none: free network>:"
            )
            .into_owned(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::Dimension => vec![
                CmdOption::new("3D", "3D"),
                CmdOption::new("2D", "2D"),
                CmdOption::new("1D", "1D"),
            ],
            Step::Hold => vec![CmdOption::new("Free", "FREE")],
            Step::Azimuth => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        InputKind::FreeText
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let text = text.trim();
        if text.is_empty() {
            return Some(self.on_enter());
        }
        Some(match self.step {
            Step::Dimension => {
                if let Some(d) = dimension_word(text) {
                    self.dimension = d;
                    self.step = Step::Hold;
                }
                CmdResult::NeedPoint
            }
            Step::Hold if text.eq_ignore_ascii_case("FREE") || text.eq_ignore_ascii_case("F") => {
                self.step = Step::Azimuth;
                CmdResult::NeedPoint
            }
            Step::Hold => self.finish(Held::Points(names(text))),
            Step::Azimuth => match names(text).as_slice() {
                [a, b] => self.finish(Held::Free(Some((a.clone(), b.clone())))),
                _ => CmdResult::NeedPoint,
            },
        })
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Dimension => {
                self.step = Step::Hold;
                CmdResult::NeedPoint
            }
            Step::Hold if self.control.is_empty() => CmdResult::NeedPoint,
            Step::Hold => self.finish(Held::Points(self.control.clone())),
            Step::Azimuth => self.finish(Held::Free(None)),
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }
}

fn start_adjustnetwork(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let request = match parse(command_text) {
        Ok(r) => r,
        Err(e) => {
            app.command_line.push_error(&e);
            return Some(Task::none());
        }
    };
    let bare = command_text.split_whitespace().count() <= 1;
    if request.paths.is_empty() && !bare {
        // A bare Enter at the file name step ends the command.
        return Some(Task::none());
    }
    if request.paths.is_empty() {
        if !crate::sys::file_dia() {
            let command = crate::command::FreeTextValuePromptCommand::new(
                "ADJUSTNETWORK",
                "Enter JobXML file name (several in quotes):",
            );
            app.command_line.push_info(&command.prompt());
            app.tabs[i].active_cmd = Some(Box::new(command));
            return Some(app.finish_dispatch(command_text));
        }
        let filters = vec![(
            crate::t!("JobXML files (*.jxl)").into_owned(),
            vec!["jxl".to_string(), "xml".to_string()],
        )];
        let title = crate::t!("Adjust Network").into_owned();
        return Some(Task::perform(pick_files(title, filters), |paths| {
            if paths.is_empty() {
                return Message::Noop;
            }
            let files: Vec<String> = paths.iter().map(|p| format!("\"{p}\"")).collect();
            Message::Command(format!("ADJUSTNETWORK {}", files.join(" ")))
        }));
    }
    match request.held {
        Some(held) => {
            let dimension = request.dimension.unwrap_or(Dimension::Full);
            app.adjust_network(i, &request.paths, dimension, &held);
            Some(Task::none())
        }
        None => {
            let mut jobs = Vec::new();
            for path in &request.paths {
                let Some(job) = read_job(app, path) else {
                    return Some(Task::none());
                };
                jobs.push(job);
            }
            let job = build::join_jobs(&jobs.iter().collect::<Vec<_>>());
            let control = control_of(app, i, &job);
            let command = AdjustPrompt {
                paths: request.paths,
                control,
                dimension: request.dimension.unwrap_or(Dimension::Full),
                step: if request.dimension.is_some() {
                    Step::Hold
                } else {
                    Step::Dimension
                },
            };
            app.command_line.push_info(&command.prompt());
            app.tabs[i].active_cmd = Some(Box::new(command));
            Some(app.finish_dispatch(command_text))
        }
    }
}

/// Several JobXML files picked at once (one or more).
async fn pick_files(title: String, filters: Vec<(String, Vec<String>)>) -> Vec<String> {
    let mut dialog = crate::sys::file_dialog().set_title(title.as_str());
    for (name, extensions) in &filters {
        let extensions: Vec<&str> = extensions.iter().map(String::as_str).collect();
        dialog = dialog.add_filter(name.as_str(), &extensions);
    }
    let mut paths = Vec::new();
    for handle in dialog.pick_files().await.unwrap_or_default() {
        let path = crate::sys::handle_path(&handle)
            .to_string_lossy()
            .into_owned();
        let bytes = handle.read().await;
        crate::scene::model::pdf_raster::register_source(&path, std::sync::Arc::new(bytes));
        paths.push(path);
    }
    paths
}

/// The hold offered at Enter: the drawing's Control points that the files
/// have, else the files' control (classed Control, or keyed in).
fn control_of(app: &OpenCADStudio, i: usize, job: &ocs_survey::SurveyJob) -> Vec<String> {
    fn push(names: &mut Vec<String>, n: &str) {
        if !names.iter().any(|m| m.eq_ignore_ascii_case(n)) {
            names.push(n.to_string());
        }
    }
    let mut names: Vec<String> = Vec::new();
    let doc = &app.tabs[i].scene.session.document;
    if let Some(key) = point_status::key(doc) {
        let control: Vec<String> = c3d::cogo_points(doc)
            .iter()
            .filter(|p| point_status::of(p, &key) == Some(Status::Control))
            .map(|p| p.name.clone().unwrap_or_else(|| p.number.to_string()))
            .collect();
        for p in &job.points {
            if control.iter().any(|c| c.eq_ignore_ascii_case(&p.name)) {
                push(&mut names, &p.name);
            }
        }
    }
    if names.is_empty() {
        for p in &job.points {
            if matches!(
                Status::of_job_point(p),
                Some(Status::Control | Status::KeyedIn)
            ) {
                push(&mut names, &p.name);
            }
        }
    }
    names
}

/// The text of the file at `path`, or an error on the command line.
fn read_text(app: &mut OpenCADStudio, path: &str) -> Option<String> {
    match crate::scene::model::pdf_raster::source_bytes(path) {
        Some(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
        None => {
            app.command_line
                .push_error(&crate::tf!("Unable to read the JobXML file: {}", path));
            None
        }
    }
}

fn read_job(app: &mut OpenCADStudio, path: &str) -> Option<ocs_survey::SurveyJob> {
    let text = read_text(app, path)?;
    match ocs_survey::jobxml::read(&text) {
        Ok(job) => Some(job),
        Err(e) => {
            app.command_line
                .push_error(&crate::tf!("Unable to read the JobXML file: {}", e));
            None
        }
    }
}

/// The report's file: next to the (first) job, `<job> adjustment.html`,
/// or `<first job> joined adjustment.html` for several files.
fn report_path(paths: &[String]) -> std::path::PathBuf {
    let first = paths.first().map_or("network", String::as_str);
    let p = std::path::Path::new(first);
    let stem = p.file_stem().map_or_else(
        || "network".to_string(),
        |s| s.to_string_lossy().into_owned(),
    );
    let joined = if paths.len() > 1 { " joined" } else { "" };
    p.with_file_name(format!("{stem}{joined} adjustment.html"))
}

/// A file's name without its folders, for the report and messages.
fn file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |f| f.to_string_lossy().into_owned())
}

/// Where an adjusted point goes in the drawing: its new position, keeping
/// what this dimension did not adjust. A point without an elevation keeps
/// none.
fn moved_to(old: Vector3, p: &adjust::AdjustedPoint, d: Dimension) -> Vector3 {
    let z = if old.z == c3d::NO_ELEVATION {
        old.z
    } else {
        p.elevation
    };
    match d {
        Dimension::Full => Vector3::new(p.east, p.north, z),
        Dimension::Horizontal => Vector3::new(p.east, p.north, old.z),
        Dimension::Vertical => Vector3::new(old.x, old.y, z),
    }
}

impl OpenCADStudio {
    /// Adjust the network of the JobXML files at `paths` (joined by point
    /// name when several) and move the drawing's COGO points to the
    /// adjusted coordinates.
    fn adjust_network(&mut self, i: usize, paths: &[String], dimension: Dimension, held: &Held) {
        let mut files = Vec::new();
        for path in paths {
            let Some(text) = read_text(self, path) else {
                return;
            };
            match (
                ocs_survey::jobxml::read(&text),
                ocs_survey::jobxml::read_observations(&text),
            ) {
                (Ok(job), Ok(obs)) => files.push((file_name(path), job, obs)),
                (Err(e), _) | (_, Err(e)) => {
                    self.command_line.push_error(&crate::tf!(
                        "Unable to read the JobXML file {}: {}",
                        path,
                        e
                    ));
                    return;
                }
            }
        }
        let joined;
        let job = match files.as_slice() {
            [(_, job, _)] => job,
            _ => {
                joined = build::join_jobs(&files.iter().map(|(_, j, _)| j).collect::<Vec<_>>());
                &joined
            }
        };
        // The names as the file spells them, case ignored.
        let known: HashMap<String, &str> = job
            .points
            .iter()
            .map(|p| (p.name.to_lowercase(), p.name.as_str()))
            .collect();
        let mut unknown = Vec::new();
        let mut spelled = |name: &String| match known.get(&name.to_lowercase()) {
            Some(n) => n.to_string(),
            None => {
                unknown.push(name.clone());
                name.clone()
            }
        };
        let (held_points, held_azimuths) = match held {
            Held::Points(p) => (p.iter().map(&mut spelled).collect(), Vec::new()),
            Held::Free(None) => (Vec::new(), Vec::new()),
            Held::Free(Some((a, b))) => {
                let (a, b) = (spelled(a), spelled(b));
                let azimuth = if dimension == Dimension::Vertical {
                    Vec::new()
                } else {
                    vec![(a.clone(), b)]
                };
                (vec![a], azimuth)
            }
        };
        if !unknown.is_empty() {
            self.command_line.push_error(&crate::tf!(
                "ADJUSTNETWORK: the file(s) have no point called: {}",
                unknown.join(", ")
            ));
            return;
        }
        let options = build::Options {
            dimension,
            defaults: build::Defaults::default(),
            held: held_points
                .into_iter()
                .map(|n: String| (n, Hold::Fixed, Hold::Fixed))
                .collect(),
            held_azimuths,
            use_means: true,
        };
        let built = match files.as_slice() {
            [(_, job, obs)] => build::network(job, obs, &options),
            _ => {
                let parts: Vec<build::Part> = files
                    .iter()
                    .map(|(file, job, obs)| build::Part { file, job, obs })
                    .collect();
                build::networks(&parts, &options)
            }
        };
        let built = match built {
            Ok(b) => b,
            Err(e) => {
                self.command_line
                    .push_error(&crate::tf!("ADJUSTNETWORK: {}", e));
                return;
            }
        };
        // Points the observations do not tie to the rest (a GNSS base with
        // no control, a lone backsight) are left out, as TBC does, and the
        // rest adjusted; their names are reported.
        let mut built = built;
        let mut left_out: Vec<String> = Vec::new();
        let result = loop {
            match adjust::adjust(&built.network, &built.settings) {
                Ok(r) => break r,
                Err(adjust::AdjustError::NotDetermined { points })
                    if !points.is_empty() && points.len() < built.network.points.len() =>
                {
                    let out: HashSet<&str> = points.iter().map(String::as_str).collect();
                    built
                        .network
                        .points
                        .retain(|p| !out.contains(p.name.as_str()));
                    built
                        .network
                        .observations
                        .retain(|o| !out.contains(o.from.as_str()) && !out.contains(o.to.as_str()));
                    left_out.extend(points);
                    if built.network.observations.is_empty() {
                        self.command_line.push_error(&crate::tf!(
                            "ADJUSTNETWORK: the observations do not tie these points to the held ones: {}",
                            left_out.join(", ")
                        ));
                        return;
                    }
                }
                Err(e) => {
                    self.command_line
                        .push_error(&crate::tf!("ADJUSTNETWORK: {}", e));
                    return;
                }
            }
        };
        if !result.converged {
            self.command_line.push_error(&crate::tf!(
                "ADJUSTNETWORK: the adjustment did not converge in {} iterations; nothing was changed.",
                result.iterations
            ));
            return;
        }

        let report = report_path(paths);
        let saved = std::fs::write(&report, adjust::report::html(&built.network, &result));

        // The drawing's points by name (case ignored), then by number for
        // points without a name (IMPORTJOBXML's numbered shots).
        let doc = &self.tabs[i].scene.session.document;
        let drawing = c3d::cogo_points(doc);
        let handles: HashMap<u32, Handle> = doc
            .entities()
            .filter_map(|e| {
                Some((
                    crate::modules::civil::traverse_pick::cogo_number(e)?,
                    e.common().handle,
                ))
            })
            .collect();
        let held_names: Vec<String> = match held {
            Held::Points(p) => p.iter().map(|n| n.to_lowercase()).collect(),
            Held::Free(Some((a, _))) => vec![a.to_lowercase()],
            Held::Free(None) => Vec::new(),
        };
        let status_key = point_status::key(doc);
        let mut kept = Vec::new();
        let mut moves = Vec::new();
        let mut missing = Vec::new();
        let mut largest = 0.0_f64;
        let mut taken = HashSet::new();
        for p in &result.points {
            let found = drawing
                .iter()
                .find(|d| {
                    d.name
                        .as_deref()
                        .is_some_and(|n| n.eq_ignore_ascii_case(&p.name))
                })
                .or_else(|| {
                    let n = p.name.parse::<u32>().ok()?;
                    drawing.iter().find(|d| d.number == n && d.name.is_none())
                });
            let Some(d) = found.filter(|d| taken.insert(d.number)) else {
                missing.push(p.name.clone());
                continue;
            };
            let Some(&handle) = handles.get(&d.number) else {
                missing.push(p.name.clone());
                continue;
            };
            // A Control point moves only by being held (which keeps it).
            let control = status_key
                .as_deref()
                .is_some_and(|k| point_status::of(d, k) == Some(Status::Control));
            if control && !held_names.contains(&p.name.to_lowercase()) {
                kept.push(p.name.clone());
                continue;
            }
            let at = moved_to(d.position, p, dimension);
            let shift = ((at.x - d.position.x).powi(2)
                + (at.y - d.position.y).powi(2)
                + if d.position.z == c3d::NO_ELEVATION {
                    0.0
                } else {
                    (at.z - d.position.z).powi(2)
                })
            .sqrt();
            if shift > 1e-9 {
                largest = largest.max(shift);
                moves.push((handle, d.number, at, d.description.clone()));
            }
        }
        if !moves.is_empty() {
            self.push_undo_snapshot(i, NAME);
        }
        let scene = &mut self.tabs[i].scene;
        let mut changes = Vec::new();
        let adjusted_key = if moves.is_empty() {
            None
        } else {
            match point_status::ensure(&mut scene.session.document) {
                Ok(k) => Some(k),
                Err(e) => {
                    self.command_line.push_error(&e);
                    None
                }
            }
        };
        for (handle, number, at, description) in &moves {
            match c3d::set_cogo_point(
                &mut scene.session.document,
                *handle,
                *number,
                *at,
                description.as_deref(),
            ) {
                Ok(()) => {
                    if let Some(k) = &adjusted_key {
                        if let Err(e) = point_status::set(
                            &mut scene.session.document,
                            *handle,
                            k,
                            Status::Adjusted,
                        ) {
                            self.command_line.push_error(&e);
                        }
                    }
                    changes.push((*handle, crate::scene::ChangeKind::Modified))
                }
                Err(e) => self.command_line.push_error(&e.to_string()),
            }
        }
        scene.bump_entities(&changes);
        self.tabs[i].dirty |= !changes.is_empty();

        // What happened, in a few lines.
        let chi = match &result.chi_square {
            Some(c) if c.passed => crate::t!("passed").into_owned(),
            Some(_) => crate::t!("FAILED").into_owned(),
            None => crate::t!("not tested (no redundancy)").into_owned(),
        };
        let flagged: Vec<String> = result
            .flagged()
            .map(|o| match o.source {
                Source::Observation { index, .. } => {
                    let ob = &built.network.observations[index];
                    let record = match (ob.file.as_deref(), ob.record.as_deref()) {
                        (Some(f), Some(r)) => format!(" ({f} {r})"),
                        (None, Some(r)) => format!(" ({r})"),
                        _ => String::new(),
                    };
                    format!("{} → {} {}{}", ob.from, ob.to, ob.kind.label(), record)
                }
                Source::Control { point, .. } => built.network.points[point].name.clone(),
            })
            .collect();
        self.command_line.push_info(&crate::tf!(
            "ADJUSTNETWORK: {} {} observation(s), {} point(s), {} degree(s) of freedom, reference factor {}, chi-square test {}, {} observation(s) flagged.",
            dimension_text(dimension),
            built.network.observations.len(),
            result.points.len(),
            result.dof,
            format!("{:.2}", result.reference_factor),
            chi,
            flagged.len()
        ));
        if !flagged.is_empty() {
            self.command_line.push_info(&crate::tf!(
                "ADJUSTNETWORK: flagged: {}",
                flagged.join("; ")
            ));
        }
        self.command_line.push_info(&crate::tf!(
            "ADJUSTNETWORK: {} point(s) moved in the drawing (largest move {} m).",
            changes.len(),
            format!("{largest:.4}")
        ));
        if !left_out.is_empty() {
            self.command_line.push_info(&crate::tf!(
                "ADJUSTNETWORK: not tied to the held points, left out: {}",
                left_out.join(", ")
            ));
        }
        if !kept.is_empty() {
            self.command_line.push_info(&crate::tf!(
                "ADJUSTNETWORK: Control points not held, left where they are: {}",
                kept.join(", ")
            ));
        }
        if !missing.is_empty() {
            self.command_line.push_info(&crate::tf!(
                "ADJUSTNETWORK: not in the drawing (IMPORTJOBXML adds them): {}",
                missing.join(", ")
            ));
        }
        if !built.skipped.is_empty() {
            let shown: Vec<String> = built
                .skipped
                .iter()
                .take(10)
                .map(|(r, why)| format!("{r} ({why})"))
                .collect();
            self.command_line.push_info(&crate::tf!(
                "ADJUSTNETWORK: {} record(s) left out: {}",
                built.skipped.len(),
                shown.join(", ")
            ));
        }
        match saved {
            Ok(()) => self.command_line.push_info(&crate::tf!(
                "ADJUSTNETWORK: report saved: {}",
                report.display()
            )),
            Err(e) => self.command_line.push_error(&crate::tf!(
                "ADJUSTNETWORK: unable to save the report: {}",
                e
            )),
        }
        if !flagged.is_empty() || result.chi_square.as_ref().is_some_and(|c| !c.passed) {
            self.command_line.push_info(&crate::t!(
                "ADJUSTNETWORK: check the report before using these coordinates; U undoes the move."
            ));
        }
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd
        .split_whitespace()
        .next()
        .is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_adjustnetwork,
});

inventory::submit!(crate::command::CommandRegistration {
    names: &["ADJUSTNETWORK"]
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_reads_back() {
        assert_eq!(
            parse(r#"ADJUSTNETWORK "C:\a b\job.jxl" 2D HOLD CP1, CP2"#),
            Ok(Request {
                paths: vec![r"C:\a b\job.jxl".into()],
                dimension: Some(Dimension::Horizontal),
                held: Some(Held::Points(vec!["CP1".into(), "CP2".into()])),
            })
        );
        assert_eq!(
            parse("adjustnetwork job.jxl free A,B"),
            Ok(Request {
                paths: vec!["job.jxl".into()],
                dimension: None,
                held: Some(Held::Free(Some(("A".into(), "B".into())))),
            })
        );
        assert_eq!(
            parse("ADJUSTNETWORK my job.jxl FREE").map(|r| (r.paths, r.held)),
            Ok((vec!["my job.jxl".into()], Some(Held::Free(None))))
        );
        assert_eq!(parse("ADJUSTNETWORK").map(|r| r.paths), Ok(Vec::new()));
        assert_eq!(
            parse(r#"ADJUSTNETWORK "a b.jxl" "c.jxl" 2D FREE"#).map(|r| r.paths),
            Ok(vec!["a b.jxl".to_string(), "c.jxl".to_string()])
        );
        assert!(parse("ADJUSTNETWORK x.jxl FREE A").is_err());
        assert!(parse("ADJUSTNETWORK x.jxl HOLD").is_err());
        let held = Held::Points(vec!["A".into(), "B".into()]);
        assert_eq!(
            parse(&command_line(
                &[r"C:\j\x y.jxl".into(), "z.jxl".into()],
                Dimension::Vertical,
                &held
            )),
            Ok(Request {
                paths: vec![r"C:\j\x y.jxl".into(), "z.jxl".into()],
                dimension: Some(Dimension::Vertical),
                held: Some(held),
            })
        );
    }

    #[test]
    fn the_prompt_asks_then_dispatches() {
        let mut p = AdjustPrompt {
            paths: vec!["j.jxl".into()],
            control: vec!["CP1".into(), "CP2".into()],
            dimension: Dimension::Full,
            step: Step::Dimension,
        };
        assert!(matches!(p.on_text_input("2d"), Some(CmdResult::NeedPoint)));
        assert_eq!(p.step, Step::Hold);
        assert!(p.prompt().contains("<CP1,CP2>"), "{}", p.prompt());
        match p.on_enter() {
            CmdResult::Dispatch(s) => {
                assert_eq!(s, r#"ADJUSTNETWORK "j.jxl" 2D HOLD CP1,CP2"#)
            }
            _ => panic!("Enter holds the file's control"),
        }
        assert!(matches!(
            p.on_text_input("FREE"),
            Some(CmdResult::NeedPoint)
        ));
        assert_eq!(p.step, Step::Azimuth);
        match p.on_text_input("CP1, CP2") {
            Some(CmdResult::Dispatch(s)) => {
                assert_eq!(s, r#"ADJUSTNETWORK "j.jxl" 2D FREE CP1,CP2"#)
            }
            _ => panic!("two names hold a point and an azimuth"),
        }
        match p.on_enter() {
            CmdResult::Dispatch(s) => assert_eq!(s, r#"ADJUSTNETWORK "j.jxl" 2D FREE"#),
            _ => panic!("Enter gives a free network"),
        }
    }

    fn positions(app: &OpenCADStudio, i: usize) -> Vec<(u32, Option<String>, [f64; 3])> {
        c3d::cogo_points(&app.tabs[i].scene.session.document)
            .into_iter()
            .map(|p| (p.number, p.name, [p.position.x, p.position.y, p.position.z]))
            .collect()
    }

    fn log(app: &OpenCADStudio) -> String {
        app.command_line
            .history
            .iter()
            .map(|e| format!("{}\n", e.text))
            .collect()
    }

    /// The synthetic job imported, adjusted holding its control, and the
    /// move taken back by one undo.
    #[test]
    fn a_job_adjusts_into_the_drawing_as_one_undo() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let dir = std::env::temp_dir().join(format!("ocs_adjust_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("synthetic raw.jxl");
        std::fs::write(
            &file,
            include_str!("../../../crates/ocs_survey/tests/data/synthetic_raw.jxl"),
        )
        .unwrap();
        let i = app.active_tab;
        app.import_jobxml(i, &file.to_string_lossy());
        let before = positions(&app, i);
        assert!(!before.is_empty());

        // Without a hold it asks, offering the file's control.
        let _ = start_adjustnetwork(
            &mut app,
            &format!("ADJUSTNETWORK \"{}\" 3D", file.display()),
            i,
        );
        let prompt = app.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
        assert_eq!(
            prompt.as_deref(),
            Some("Points to hold, comma separated, or [Free] <STN1,BS1>:")
        );
        app.tabs[i].active_cmd = None;

        let _ = start_adjustnetwork(
            &mut app,
            &format!("ADJUSTNETWORK \"{}\" 3D HOLD stn1,BS1", file.display()),
            i,
        );
        assert_eq!(app.command_line.last_error, None, "{}", log(&app));
        let text = log(&app);
        assert!(text.contains("ADJUSTNETWORK: 3D "), "{text}");
        assert!(
            text.contains("not tied to the held points, left out: G1, BASE1"),
            "{text}"
        );
        assert!(text.contains("point(s) moved in the drawing"), "{text}");
        let report = dir.join("synthetic raw adjustment.html");
        assert!(text.contains(&report.display().to_string()), "{text}");
        let html = std::fs::read_to_string(&report).unwrap();
        assert!(html.contains("Adjusted grid coordinates"));

        let after = positions(&app, i);
        let stn1 = |v: &[(u32, Option<String>, [f64; 3])]| {
            v.iter()
                .find(|p| p.1.as_deref() == Some("STN1"))
                .map(|p| p.2)
        };
        assert_eq!(stn1(&after), Some([501_200.0, 6_969_500.0, 10.0]), "held");
        assert_ne!(before, after, "the shots move to their adjusted places");

        // The moved points are Adjusted; the held control stays Control.
        let doc = &app.tabs[i].scene.session.document;
        let key = point_status::key(doc).expect("IMPORTJOBXML added the status");
        let status = |name: &str| {
            c3d::cogo_points(doc)
                .iter()
                .find(|p| p.name.as_deref() == Some(name))
                .and_then(|p| point_status::of(p, &key))
        };
        assert_eq!(status("STN1"), Some(Status::Control));
        assert_eq!(status("T1"), Some(Status::Adjusted));

        let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
        assert_eq!(positions(&app, i), before, "one undo takes the move back");

        // A free network never moves the Control points it does not hold.
        let _ = start_adjustnetwork(
            &mut app,
            &format!("ADJUSTNETWORK \"{}\" FREE", file.display()),
            i,
        );
        assert_eq!(app.command_line.last_error, None, "{}", log(&app));
        let text = log(&app);
        assert!(
            text.contains("Control points not held, left where they are: STN1, BS1"),
            "{text}"
        );
        assert_eq!(stn1(&positions(&app, i)), stn1(&before));
        let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
        assert_eq!(positions(&app, i), before);

        // A name the file does not have changes nothing.
        let _ = start_adjustnetwork(
            &mut app,
            &format!("ADJUSTNETWORK \"{}\" HOLD NOPE", file.display()),
            i,
        );
        assert!(
            app.command_line
                .last_error
                .as_deref()
                .is_some_and(|e| e.contains("NOPE")),
            "{:?}",
            app.command_line.last_error
        );
        assert_eq!(positions(&app, i), before);
    }

    /// The synthetic raw job split in two field files that share the
    /// control STN1 and BS1 and the same setup records: the GNSS work and
    /// the first shots in one, the later shots (T3, the backsight's faces
    /// and mean) in the other. Joined, they adjust as one network.
    #[test]
    fn two_files_adjust_as_one_network() {
        let raw = include_str!("../../../crates/ocs_survey/tests/data/synthetic_raw.jxl");
        let at = |marker: &str| raw.find(marker).unwrap();
        let (setup, first, later, end) = (
            at(r#"    <PointRecord ID="00000020""#),
            at(r#"    <PointRecord ID="00000027""#),
            at(r#"    <PointRecord ID="0000002A""#),
            at("  </FieldBook>"),
        );
        let gnss = at(r#"    <PointRecord ID="00000010""#);
        let one = [&raw[..later], &raw[end..]].concat();
        // The second day also reduced T3 (its face 1 shot's coordinates).
        let t3 = "    <Point>\n      <ID>0000002C</ID>\n      <Name>T3</Name>\n      <Code>TK02</Code>\n      <SurveyMethod>Fix</SurveyMethod>\n      <Classification>Normal</Classification>\n      <Grid>\n        <North>6969541.796874359</North>\n        <East>501157.0485148577</East>\n        <Elevation>8.903703470821856</Elevation>\n      </Grid>\n    </Point>\n";
        let two = [&raw[..gnss], &raw[setup..first], &raw[later..]]
            .concat()
            .replace("  </Reductions>", &format!("{t3}  </Reductions>"));
        let has = |text: &str, id: &str| text.contains(&format!(r#"<PointRecord ID="{id}""#));
        assert!(has(&one, "00000028") && !has(&one, "0000002C"));
        assert!(has(&two, "0000002C") && !has(&two, "00000028"));
        assert!(!has(&two, "00000015"), "no GNSS in the second file");

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let dir = std::env::temp_dir().join(format!("ocs_adjust_two_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("day one.jxl"), dir.join("day two.jxl"));
        std::fs::write(&a, &one).unwrap();
        std::fs::write(&b, &two).unwrap();
        let i = app.active_tab;
        app.import_jobxml(i, &a.to_string_lossy());
        app.import_jobxml(i, &b.to_string_lossy());
        let before = positions(&app, i);
        assert_eq!(
            before.len(),
            7,
            "the second file adds nothing twice: {before:?}"
        );

        let _ = start_adjustnetwork(
            &mut app,
            &format!(
                "ADJUSTNETWORK \"{}\" \"{}\" 3D HOLD STN1,BS1",
                a.display(),
                b.display()
            ),
            i,
        );
        assert_eq!(app.command_line.last_error, None, "{}", log(&app));
        let text = log(&app);
        assert!(text.contains("ADJUSTNETWORK: 3D "), "{text}");
        assert!(text.contains("point(s) moved in the drawing"), "{text}");
        let report = dir.join("day one joined adjustment.html");
        assert!(text.contains(&report.display().to_string()), "{text}");
        let html = std::fs::read_to_string(&report).unwrap();
        assert!(html.contains("<th>File</th>"));
        assert!(html.contains("day one.jxl") && html.contains("day two.jxl"));

        // Shots from both files are adjusted; the control is held.
        let doc = &app.tabs[i].scene.session.document;
        let key = point_status::key(doc).unwrap();
        let status = |name: &str| {
            c3d::cogo_points(doc)
                .iter()
                .find(|p| p.name.as_deref() == Some(name))
                .and_then(|p| point_status::of(p, &key))
        };
        // T1 (day one) is shot once, so nothing checks it and it stays;
        // T3, measured only on day two, is adjusted into the drawing.
        assert_eq!(status("T1"), Some(Status::Surveyed), "{text}");
        assert_eq!(status("T3"), Some(Status::Adjusted), "{text}");
        assert!(!text.contains("not in the drawing"), "{text}");
        assert_eq!(status("STN1"), Some(Status::Control));

        let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
        assert_eq!(positions(&app, i), before, "one undo takes the move back");
    }

    #[test]
    fn the_report_goes_next_to_the_job() {
        assert_eq!(
            report_path(&[r"C:\jobs\day one.jxl".into()]),
            std::path::PathBuf::from(r"C:\jobs\day one adjustment.html")
        );
        assert_eq!(
            report_path(&[r"C:\jobs\day one.jxl".into(), r"C:\jobs\day two.jxl".into()]),
            std::path::PathBuf::from(r"C:\jobs\day one joined adjustment.html")
        );
    }
}
