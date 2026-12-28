//! QUICKPROFILE in the application: the picked line becomes a section of
//! the drawing, shown in the Quick Profile pallet, with the line and a
//! marker at the chainage under the chart's cursor drawn over the plan as
//! a preview. Nothing is written to the drawing and nothing is undone,
//! until Keep makes surface profiles and a profile view of it.

use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::quick_profile::{object_path, parse_picked, plan_at, section, Picked, KEEP, PICKED};
use crate::scene::WireModel;
use crate::ui::dock::PanelId;
use crate::output::profile_print;
use crate::ui::window::quick_profile::{measure_text, print_page, CloudJob, CloudState, CutDone, PrintKind, QuickProfileMsg};
use iced::Task;

/// The section line and the marker: yellow, as a temporary graphic.
const COLOR: [f32; 4] = [1.0, 0.85, 0.0, 1.0];

impl OpenCADStudio {
    /// Takes the section along what the command picked in tab `i`.
    pub(in crate::app) fn quick_profile_picked(&mut self, i: usize, rest: &str) {
        let picked = parse_picked(rest);
        let doc = &self.tabs[i].scene.session.document;
        let (path, skip) = match picked {
            Some(Picked::Points(a, b)) => (Some(vec![a, b]), None),
            Some(Picked::Object(h)) => (doc.get_entity(h).and_then(|e| object_path(doc, e)), Some(h)),
            Some(Picked::Across(..)) | None => (None, None),
        };
        let section = match (picked, path) {
            // Across an alignment: square to it, at the step nearest the pick.
            (Some(Picked::Across(h, at)), _) => match self.quick_profile_across(i, h, at) {
                Ok(section) => section,
                Err(e) => {
                    self.command_line.push_error(&e);
                    return;
                }
            },
            (_, Some(path)) => section(doc, &path, skip),
            (_, None) => {
                self.command_line.push_error(&crate::tr!("quick-profile", "no-path"));
                return;
            }
        };
        let doc = &self.tabs[i].scene.session.document;
        if section.surfaces.is_empty() {
            self.command_line.push_info(&crate::tr!("quick-profile", "no-surfaces"));
        }
        let tab = self.tabs[i].id;
        // The slice thickness starts at 0.2 m, in the drawing's units.
        if self.palettes.quick_profile.thickness.trim().is_empty() {
            let unit = crate::entities::civil::metres_per_unit(doc);
            self.palettes.quick_profile.thickness = format!("{:.4}", 0.2 / unit).trim_end_matches('0').trim_end_matches('.').to_string();
        }
        self.palettes.quick_profile.open(tab, section);
        self.float_on_first_open(PanelId::QuickProfile);
        self.dock_open_at_default(PanelId::QuickProfile);
        self.quick_profile_preview(i);
    }

    /// Draws the line of the profile in front in tab `i`, and the cursor's
    /// marker, over the plan; clears them when the tab has no profile.
    pub(in crate::app) fn quick_profile_preview(&mut self, i: usize) {
        // A command owns the preview while it runs.
        if self.tabs[i].active_cmd.is_some() {
            return;
        }
        let Some(profile) = self.palettes.quick_profile.profile(self.tabs[i].id) else {
            self.tabs[i].scene.clear_preview_wire();
            return;
        };
        let section = &profile.section;
        let mut wires = vec![WireModel::solid_f64("quick_profile".into(), section.path.iter().map(|p| [p[0], p[1], 0.0]).collect(), COLOR, false)];
        if let Some(at) = profile.cursor.and_then(|c| plan_at(&section.path, c)) {
            // A cross a fiftieth of the section long, at least a metre.
            let r = (section.length / 50.0).max(1.0);
            for (dx, dy) in [(r, r), (r, -r)] {
                wires.push(WireModel::solid_f64("quick_profile_marker".into(), vec![[at[0] - dx, at[1] - dy, 0.0], [at[0] + dx, at[1] + dy, 0.0]], COLOR, false));
            }
        }
        self.tabs[i].scene.set_preview_wires(wires);
    }

    /// The pallet was closed: the plan previews go with it. The profiles stay
    /// for when it opens again.
    pub(in crate::app) fn quick_profile_closed(&mut self) {
        let shown = self.palettes.quick_profile.show;
        self.palettes.quick_profile.show = false;
        for p in &mut self.palettes.quick_profile.profiles {
            p.cursor = None;
        }
        // The IFC files read for it go; a cut done stays with its profile.
        crate::modules::civil::quick_profile_bodies::release();
        if !shown {
            return;
        }
        let palette = &self.palettes.quick_profile;
        for t in &mut self.tabs {
            if t.active_cmd.is_none() && palette.profile(t.id).is_some() {
                t.scene.clear_preview_wire();
            }
        }
    }

    pub(in crate::app) fn on_quick_profile(&mut self, m: QuickProfileMsg) -> Task<Message> {
        if m == QuickProfileMsg::Again {
            return self.dispatch_command("QUICKPROFILE");
        }
        if m == QuickProfileMsg::Keep {
            return self.dispatch_command(KEEP);
        }
        let i = self.active_tab;
        let tab = self.tabs[i].id;
        match m {
            QuickProfileMsg::CopyMeasures => {
                let Some(profile) = self.palettes.quick_profile.profile(tab) else { return Task::none() };
                let text: Vec<String> = profile.measures.iter().map(|m| measure_text(profile, m)).collect();
                return iced::clipboard::write(text.join("\n")).discard();
            }
            QuickProfileMsg::Print(kind) => return self.quick_profile_print(kind),
            _ => {}
        }
        // Across an alignment: a step, or the same chainage at a new width.
        if matches!(m, QuickProfileMsg::Step(_) | QuickProfileMsg::StationGo | QuickProfileMsg::LeftWidth(_) | QuickProfileMsg::RightWidth(_)) {
            self.palettes.quick_profile.update(tab, m.clone());
            return self.quick_profile_step(i, &m);
        }
        let plan = matches!(m, QuickProfileMsg::Cursor(_) | QuickProfileMsg::Select(_) | QuickProfileMsg::Close(_));
        let cut = matches!(m, QuickProfileMsg::Clouds | QuickProfileMsg::Thickness(_));
        let ticked = m == QuickProfileMsg::Clouds;
        let bodies = m == QuickProfileMsg::Bodies;
        let release = matches!(m, QuickProfileMsg::Bodies | QuickProfileMsg::Close(_));
        self.palettes.quick_profile.update(tab, m);
        if release {
            self.quick_profile_bodies_release();
        }
        if cut {
            if ticked && self.palettes.quick_profile.profile(tab).is_some_and(|p| p.clouds.on) {
                self.warn_of_all_floating_clouds(i);
            }
            return self.quick_profile_cut(i);
        }
        if bodies {
            return self.quick_profile_bodies(i);
        }
        if plan {
            self.quick_profile_preview(i);
        }
        // The last tab closed closes the pallet.
        if self.palettes.quick_profile.profile(tab).is_none() && self.palettes.quick_profile.show {
            return self.update(Message::Dock(crate::ui::dock::DockMsg::Close(PanelId::QuickProfile)));
        }
        Task::none()
    }
}

impl OpenCADStudio {
    /// Starts the points of the clouds over for the profile in front in tab
    /// `i`, in the background: the cut under way stops. Nothing when the box
    /// is not ticked.
    pub(in crate::app) fn quick_profile_cut(&mut self, i: usize) -> Task<Message> {
        let Some(job) = self.palettes.quick_profile.start_cut(self.tabs[i].id) else { return Task::none() };
        let CloudJob { profile, job, path, thickness, stop } = job;
        // What the drawing shows of each cloud is taken here; the points
        // are read and cut on a worker.
        let clouds = self.tabs[i].scene.point_cloud_views();
        let work = move || crate::modules::civil::quick_profile_clouds::cut(&clouds, &path, thickness, &stop).unwrap_or_default();
        let label = crate::tr!("quick-profile", "clouds-reading");
        crate::app::update::background_task_with_progress(label, None, work, move |cut| {
            Message::QuickProfile(QuickProfileMsg::CloudsCut { profile, job, cut: CutDone(std::sync::Arc::new(cut)) })
        })
    }

    /// The cuts of the profile in front in tab `i` when its clouds or its
    /// IFC objects are ticked and none has started: a section just opened.
    pub(in crate::app) fn quick_profile_cut_pending(&mut self, i: usize) -> Task<Message> {
        let waiting = self.palettes.quick_profile.profile(self.tabs[i].id).is_some_and(|p| p.clouds.on && matches!(p.clouds.state, CloudState::Idle));
        if waiting {
            self.warn_of_all_floating_clouds(i);
        }
        let clouds = if waiting { self.quick_profile_cut(i) } else { Task::none() };
        Task::batch([clouds, self.quick_profile_bodies_pending(i)])
    }

    /// The page of the profile in front, as a PDF or a JPG.
    pub(in crate::app) fn quick_profile_print_bytes(&self, kind: PrintKind) -> Option<Result<Vec<u8>, String>> {
        let palette = &self.palettes.quick_profile;
        let profile = palette.profile(self.tabs[self.active_tab].id)?;
        let marks = print_page(palette, profile, palette.paper, &today());
        let size = palette.paper.size();
        Some(match kind {
            PrintKind::Pdf => profile_print::pdf(&marks, size),
            PrintKind::Jpg => jpg(&profile_print::svg(&marks, size), size),
        })
    }

    /// Prints the profile in front to a file the user names.
    fn quick_profile_print(&mut self, kind: PrintKind) -> Task<Message> {
        let Some(bytes) = self.quick_profile_print_bytes(kind) else { return Task::none() };
        let bytes = match bytes {
            Ok(bytes) => bytes,
            Err(e) => {
                self.command_line.push_error(&e);
                return Task::none();
            }
        };
        let (ext, name) = match kind {
            PrintKind::Pdf => ("pdf", "PDF"),
            PrintKind::Jpg => ("jpg", "JPEG"),
        };
        let file_name = self.palettes.quick_profile.profile(self.tabs[self.active_tab].id).map_or_else(String::new, |p| format!("{}.{ext}", p.name));
        let write = move |path: std::path::PathBuf| {
            crate::app::update::file::background_task(
                crate::t!("Export"),
                move || {
                    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
                    Ok(crate::tf!("Exported: {}", path.display()).into_owned())
                },
                |result| Message::Background(crate::ui::messages::BackgroundMsg::BackgroundIoFinished(result, false)),
            )
        };
        Task::perform(
            async move {
                crate::sys::file_dialog()
                    .set_title(crate::t!("Export").as_ref())
                    .set_file_name(&file_name)
                    .add_filter(name, &[ext])
                    .save_file()
                    .await
                    .map(|h| crate::sys::handle_path(&h))
            },
            |path| path,
        )
        .then(move |path| path.map_or_else(Task::none, write.clone()))
    }
}

/// Pixels per point of a printed picture: 150 dpi.
const JPG_SCALE: f32 = 150.0 / 72.0;

/// `svg`, a page `size` points big, as a JPG picture at 150 dpi.
fn jpg(svg: &str, size: [f32; 2]) -> Result<Vec<u8>, String> {
    let options = resvg::usvg::Options { fontdb: crate::scene::text::sysfont::fontdb_snapshot(), ..Default::default() };
    let tree = resvg::usvg::Tree::from_str(svg, &options).map_err(|e| e.to_string())?;
    let (w, h) = ((size[0] * JPG_SCALE).round() as u32, (size[1] * JPG_SCALE).round() as u32);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h).ok_or("image size out of range")?;
    pixmap.fill(resvg::tiny_skia::Color::WHITE);
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(JPG_SCALE, JPG_SCALE), &mut pixmap.as_mut());
    let rgba = image::RgbaImage::from_raw(w, h, pixmap.take()).ok_or("image size out of range")?;
    let rgb = image::DynamicImage::ImageRgba8(rgba).to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).encode_image(&rgb).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Today's date (UTC) as yyyy-mm-dd.
fn today() -> String {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400) as i64;
    let (y, m, d) = civil_date(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The calendar date `days` after 1 January 1970.
fn civil_date(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
#[test]
fn dates_count_from_1970() {
    assert_eq!(civil_date(0), (1970, 1, 1));
    assert_eq!(civil_date(20_809), (2026, 12, 22));
    assert_eq!(civil_date(11_016), (2000, 2, 29));
}

fn start_quick_profile_picked(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.quick_profile_picked(i, &command_text[PICKED.len()..]);
    let cut = app.quick_profile_cut_pending(i);
    Some(Task::batch([cut, app.finish_dispatch(command_text)]))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: PICKED,
    start: start_quick_profile_picked,
});

/// Keep: CREATEPROFILEVIEW for the section's alignment, with the ticked TIN
/// surfaces it crosses to make profiles of and the chart's exaggeration. It
/// asks for the view's corner, and one undo takes everything back.
fn start_quick_profile_keep(app: &mut OpenCADStudio, _: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    let profile = app.palettes.quick_profile.profile(app.tabs[i].id)?;
    let doc = &app.tabs[i].scene.session.document;
    let kept = profile.section.alignment.and_then(|h| Some((h, doc.get_entity(h)?.clone())));
    let surfaces: Vec<document::Handle> = profile
        .section
        .surfaces
        .iter()
        .map(|s| s.handle)
        .filter(|h| !profile.hidden.contains(&h.value()))
        .filter(|h| kept.as_ref().is_some_and(|(alignment, _)| !crate::modules::civil::quick_profile::surface_along(doc, *alignment, *h).is_empty()))
        .collect();
    let (Some(alignment), false) = (kept, surfaces.is_empty()) else {
        app.command_line.push_error(&crate::tr!("quick-profile", "keep-nothing"));
        return Some(Task::none());
    };
    let name = "CREATEPROFILEVIEW";
    let mut command = crate::modules::surface::command::SurfaceCommand::new(name, crate::modules::civil::steps(name)?, vec![alignment]).with_objects(1, surfaces);
    // A new view's own exaggeration is 10.
    if let Some(v) = profile.view.exaggeration.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0 && *v != 10.0) {
        command = command.with_value("exaggeration", v);
    }
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch("QUICKPROFILE"))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: KEEP,
    start: start_quick_profile_keep,
});
