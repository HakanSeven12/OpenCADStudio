//! PUBLISH from a sheet list (`.dsd`): the sheets of many drawings, in the
//! list's order, into one PDF with a bookmark per sheet, or into a PDF per
//! sheet.
//!
//! The drawings open one at a time through the OPEN a script uses — rows
//! queued at the front of the script queue — so each sheet plots exactly as
//! it does from its own drawing. A drawing that is already open is plotted
//! as it is. One opened for the job takes no edit lease and is closed
//! unsaved once its sheets are plotted. The PDF is written as the drawings
//! go, so memory holds one drawing at a time.

use crate::app::server_prompt::Subject;
use crate::app::{Message, OpenCADStudio};
use crate::io::dsd::{Sheet, SheetList, Target};
use iced::Task;
use std::path::{Path, PathBuf};
use crate::ui::messages::TabMsg;
use crate::ui::messages::ScriptMsg;

/// The script row that plots the drawing just opened and opens the next.
pub(crate) const NEXT_STEP: &str = "PUBLISHNEXT";

/// A sheet list being published.
pub(in crate::app) struct SheetPublish {
    list: SheetList,
    /// The PDF's title: the sheet list's name.
    title: String,
    /// The next sheet to publish.
    next: usize,
    /// The multi-sheet PDF being written.
    pdf: Option<crate::io::pdf_publish::PublishPdf>,
    /// The drawing opened for sheets `start..end`, plotted at the next step.
    opening: Option<(PathBuf, usize, usize)>,
    /// The tab that was active when the job began, active again at its end.
    return_tab: u64,
    /// The destination name of each sheet's page, by its drawing and layout
    /// (lower case), and of a drawing's first sheet: what links open.
    destinations: std::collections::HashMap<(PathBuf, String), String>,
    first_destinations: std::collections::HashMap<PathBuf, String>,
    published: usize,
    failed: usize,
    /// Sheets published although references of their drawing are missing or
    /// out of date.
    incomplete: usize,
    /// The user asked to stop: the next step ends the job.
    stopped: bool,
    started: std::time::Instant,
}

/// The script row that opens `drawing` for the job.
fn open_row(drawing: &Path) -> String {
    format!("OPEN \"{}\"", drawing.display())
}

/// The destination name of the page of sheet `index` (0-based); in order,
/// as a name tree lists them.
fn sheet_destination(index: usize) -> String {
    format!("OcsSheet{:06}", index + 1)
}

/// The PDF or the folder that a sheet list writes.
fn output(list: &SheetList) -> &Path {
    match &list.target {
        Target::MultiSheetPdf(path) | Target::SingleSheetPdfs(path) => path,
    }
}

/// The servers that a sheet list needs and that are not allowed: those of its
/// drawings and of its output.
pub(in crate::app) fn servers_of_list_file(path: &Path) -> Vec<String> {
    let Ok(list) = crate::io::dsd::read(path) else {
        return Vec::new();
    };
    let mut servers: Vec<String> = list
        .sheets
        .iter()
        .map(|sheet| sheet.drawing.as_path())
        .chain([output(&list)])
        .map(|file| file.to_string_lossy())
        .filter(|file| !crate::servers::allowed(file))
        .filter_map(|file| crate::servers::server_of(&file))
        .collect();
    servers.sort();
    servers.dedup();
    servers
}

/// The real path, to compare drawings with. A server that is not allowed is
/// not contacted for it.
fn canonical(path: &Path) -> PathBuf {
    if !crate::servers::allowed(&path.to_string_lossy()) {
        return path.to_path_buf();
    }
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

impl SheetPublish {
    /// The page `link` opens in the PDF: the sheet of its drawing (this
    /// sheet's `drawing` for a link without an address) and named location,
    /// or the drawing's first sheet when the link names no layout of it.
    fn link_destination(&self, link: &crate::output::plot::PlotLink, drawing: &Path) -> Option<String> {
        let target = canonical(&link.drawing(Some(drawing))?);
        for layout in link.layout_candidates() {
            if let Some(name) = self
                .destinations
                .get(&(target.clone(), layout.to_lowercase()))
            {
                return Some(name.clone());
            }
        }
        self.first_destinations.get(&target).cloned()
    }
}

impl OpenCADStudio {
    /// `PUBLISH <list.dsd>`: publish the sheet list at `path`.
    /// Asks first when a drawing of the list is on a server that is not
    /// allowed.
    pub(in crate::app) fn start_sheet_publish(&mut self, path: &Path) -> Task<Message> {
        crate::servers::allow_chosen(path);
        if servers_of_list_file(path).is_empty() || self.nobody_answers() {
            return self.publish_sheet_list(path);
        }
        self.check_servers_of(Subject::Publish(path.to_path_buf()));
        Task::none()
    }

    /// Publishes the list. A sheet on a server that is not allowed fails, and
    /// nothing is published when the output is on one.
    pub(in crate::app) fn publish_sheet_list(&mut self, path: &Path) -> Task<Message> {
        // A job a cancelled script left behind ends here, and takes its
        // unfinished file with it.
        self.sheet_sets.sheet_publish = None;
        let list = match crate::io::dsd::read(path) {
            Ok(list) => list,
            Err(error) => {
                self.command_line
                    .push_error(crate::tf!("PUBLISH: {error}").as_ref());
                return Task::none();
            }
        };
        let written = output(&list).to_string_lossy();
        if let Some(names) =
            crate::servers::server_of(&written).filter(|_| !crate::servers::allowed(&written))
        {
            self.command_line.push_error(
                crate::tf!("Files on {names} were not loaded: the server is not allowed.").as_ref(),
            );
            return Task::none();
        }
        let pdf = match &list.target {
            Target::MultiSheetPdf(out) => match crate::io::pdf_publish::PublishPdf::create(out) {
                Ok(pdf) => Some(pdf),
                Err(error) => {
                    self.command_line
                        .push_error(crate::tf!("PUBLISH: {error}").as_ref());
                    return Task::none();
                }
            },
            Target::SingleSheetPdfs(folder) => {
                if !folder.is_dir() {
                    self.command_line.push_error(
                        crate::tf!("PUBLISH: the folder {} does not exist.", folder.display())
                            .as_ref(),
                    );
                    return Task::none();
                }
                None
            }
        };
        let target = match &list.target {
            Target::MultiSheetPdf(out) => out.display().to_string(),
            Target::SingleSheetPdfs(folder) => folder.display().to_string(),
        };
        self.command_line.push_output(
            crate::tf!(
                "Publishing {} sheet(s) from {} to {target}",
                list.sheets.len(),
                path.display()
            )
            .as_ref(),
        );
        let title = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut destinations = std::collections::HashMap::new();
        let mut first_destinations = std::collections::HashMap::new();
        for (index, sheet) in list.sheets.iter().enumerate() {
            let name = sheet_destination(index);
            let drawing = canonical(&sheet.drawing);
            destinations
                .entry((drawing.clone(), sheet.layout.to_lowercase()))
                .or_insert_with(|| name.clone());
            first_destinations.entry(drawing).or_insert(name);
        }
        self.sheet_sets.sheet_publish = Some(Box::new(SheetPublish {
            list,
            title,
            next: 0,
            pdf,
            opening: None,
            return_tab: self.tabs[self.active_tab].id,
            destinations,
            first_destinations,
            published: 0,
            failed: 0,
            incomplete: 0,
            stopped: false,
            started: std::time::Instant::now(),
        }));
        self.scripts.script_queue.push_front(NEXT_STEP.to_string());
        if self.scripts.script_running {
            Task::none()
        } else {
            Task::done(Message::Script(ScriptMsg::Pump))
        }
    }

    /// Esc, or Cancel on its card: the sheet list being published ends at its
    /// next step, which closes the drawing opened for it. One that is still
    /// being read is given up. False when none is being published.
    pub(in crate::app) fn stop_sheet_publish(&mut self) -> bool {
        let Some(job) = self.sheet_sets.sheet_publish.as_mut() else {
            return false;
        };
        let asked = std::mem::replace(&mut job.stopped, true);
        // The job waits for the drawing it opens, so this is that one.
        self.file_jobs.opening = None;
        let rows = &mut self.scripts.script_queue;
        // The drawing that is next in the queue does not open any more.
        if let Some((drawing, _, _)) = &job.opening {
            if rows.front() == Some(&open_row(drawing)) {
                rows.pop_front();
            }
        }
        // Esc drops the rows of a user command, and with them this step.
        if !rows.iter().any(|row| row == NEXT_STEP) {
            rows.push_front(NEXT_STEP.to_string());
        }
        if !asked {
            self.command_line.push_info(&crate::i18n::plain(crate::tr!(
                "plugin-busy",
                "cancelling",
                command = "PUBLISH".to_string()
            )));
        }
        true
    }

    /// What the card of the sheet list being published shows.
    pub(in crate::app) fn publish_progress(
        &self,
    ) -> Option<crate::ui::window::open_progress::PublishProgress<'_>> {
        let job = self.sheet_sets.sheet_publish.as_ref()?;
        let (_, start, _) = job.opening.as_ref()?;
        Some(crate::ui::window::open_progress::PublishProgress {
            sheet: &job.list.sheets[*start].name,
            done: *start,
            count: job.list.sheets.len(),
            stopping: job.stopped,
        })
    }

    /// Whether the drawing being opened is one of a sheet list: when it can't
    /// be read its sheets fail, and the list goes on without a question.
    pub(in crate::app) fn opens_for_publish(&self) -> bool {
        let job = self.sheet_sets.sheet_publish.as_ref();
        job.is_some_and(|job| job.opening.is_some())
    }

    /// Whether `path` is the drawing a sheet list is opening only to plot it.
    pub(in crate::app) fn opened_for_publish(&self, path: &Path) -> bool {
        let Some((opening, _, _)) = self
            .sheet_sets.sheet_publish
            .as_ref()
            .and_then(|job| job.opening.as_ref())
        else {
            return false;
        };
        opening == path
            || std::fs::canonicalize(opening)
                .ok()
                .zip(std::fs::canonicalize(path).ok())
                .is_some_and(|(a, b)| a == b)
    }

    /// The step between drawings: plot the drawing opened for the job and
    /// close it, then plot what is open already, open the next drawing, or
    /// finish the PDF.
    pub(in crate::app) fn sheet_publish_step(&mut self) -> Task<Message> {
        let Some(mut job) = self.sheet_sets.sheet_publish.take() else {
            return Task::none();
        };
        let mut tasks = Vec::new();
        if let Some((path, start, end)) = job.opening.take() {
            match self.tab_showing(&path) {
                Some(idx) => {
                    self.active_tab = idx;
                    if !job.stopped {
                        self.publish_drawing_sheets(&mut job, start, end);
                    }
                    let id = self.tabs[idx].id;
                    // Plotting stamps the plot date into fields; nothing of
                    // it is saved.
                    self.tabs[idx].dirty = false;
                    tasks.push(self.update(Message::Tab(TabMsg::Close(id))));
                }
                None if job.stopped => {}
                None => self.fail_sheets(
                    &mut job,
                    start..end,
                    &crate::t!("the drawing could not be opened."),
                ),
            }
        }
        let count = job.list.sheets.len();
        while job.next < count && !job.stopped {
            let start = job.next;
            let drawing = job.list.sheets[start].drawing.clone();
            let end = (start..count)
                .find(|&k| job.list.sheets[k].drawing != drawing)
                .unwrap_or(count);
            job.next = end;
            let name = drawing.to_string_lossy();
            if !crate::servers::allowed(&name) {
                let names = crate::servers::server_of(&name).unwrap_or_default();
                let reason =
                    crate::tf!("Files on {names} were not loaded: the server is not allowed.");
                self.fail_sheets(&mut job, start..end, &reason);
                continue;
            }
            if !drawing.is_file() {
                let reason = crate::tf!("drawing {} not found.", drawing.display());
                self.fail_sheets(&mut job, start..end, &reason);
                continue;
            }
            if let Some(idx) = self.tab_showing(&drawing) {
                let active = self.active_tab;
                self.active_tab = idx;
                self.publish_drawing_sheets(&mut job, start, end);
                self.active_tab = active;
                continue;
            }
            job.opening = Some((drawing.clone(), start, end));
            self.scripts.script_queue.push_front(NEXT_STEP.to_string());
            self.scripts.script_queue.push_front(open_row(&drawing));
            self.sheet_sets.sheet_publish = Some(job);
            return Task::batch(tasks);
        }
        let return_tab = job.return_tab;
        if job.stopped {
            self.end_stopped_publish(*job);
        } else {
            self.finish_sheet_publish(job);
        }
        if let Some(idx) = self.tabs.iter().position(|tab| tab.id == return_tab) {
            if idx != self.active_tab {
                tasks.push(self.update(Message::Tab(TabMsg::Switch(idx))));
            }
        }
        Task::batch(tasks)
    }

    /// Plot sheets `start..end` of the job from the active drawing and add
    /// them to the output.
    fn publish_drawing_sheets(&mut self, job: &mut SheetPublish, start: usize, end: usize) {
        let complete = self.before_plot();
        // Print All's "same settings for every layout" is not the sheet
        // list's: each sheet plots with its own page setup.
        let settings_override = std::mem::replace(&mut self.print_all.print_all_settings_override, false);
        let count = job.list.sheets.len();
        let mut pages = Vec::new();
        let mut titles = Vec::new();
        let mut names = Vec::new();
        let one_file = matches!(job.list.target, Target::MultiSheetPdf(_));
        for k in start..end {
            let sheet = &job.list.sheets[k];
            match self.sheet_page(sheet) {
                Ok(mut page) => {
                    // In one PDF, a link to a sheet of the list opens its page.
                    let content = &mut page.content;
                    content.destination = None;
                    for link in &mut content.links {
                        link.destination = if one_file {
                            job.link_destination(link, &sheet.drawing)
                        } else {
                            None
                        };
                    }
                    if one_file {
                        content.destination = Some(sheet_destination(k));
                    }
                    names.push(content.destination.clone());
                    self.command_line.push_output(
                        crate::tf!(
                            "  [{}/{count}] {}: {:.1}×{:.1} mm",
                            k + 1,
                            sheet.name,
                            page.paper_w,
                            page.paper_h
                        )
                        .as_ref(),
                    );
                    pages.push(page);
                    titles.push(sheet.name.clone());
                }
                Err(error) => {
                    job.failed += 1;
                    self.command_line.push_error(
                        crate::tf!("  [{}/{count}] {}: {error}", k + 1, sheet.name).as_ref(),
                    );
                }
            }
        }
        self.print_all.print_all_settings_override = settings_override;
        if pages.is_empty() {
            return;
        }
        if !complete {
            job.incomplete += pages.len();
        }
        let style = self.dialog_plot_style(&self.plot_ui.plot_dialog);
        match &job.list.target {
            Target::MultiSheetPdf(_) => {
                let Some(pdf) = job.pdf.as_mut() else {
                    return;
                };
                match crate::output::pdf_export::render_pdf_document(
                    &pages,
                    style.as_ref(),
                    crate::output::pdf_export::FontEmbedding::Whole,
                )
                    .and_then(|doc| pdf.append(doc, &titles, &names))
                {
                    Ok(appended) => job.published += appended,
                    Err(error) => {
                        job.failed += pages.len();
                        self.command_line
                            .push_error(crate::tf!("PUBLISH: {error}").as_ref());
                    }
                }
            }
            Target::SingleSheetPdfs(folder) => {
                for (page, title) in pages.iter().zip(&titles) {
                    let path = folder.join(crate::io::dsd::sheet_file_name(title));
                    match crate::output::pdf_export::export_plot_pdf_pages(
                        std::slice::from_ref(page),
                        &path,
                        style.as_ref(),
                    ) {
                        Ok(()) => job.published += 1,
                        Err(error) => {
                            job.failed += 1;
                            self.command_line.push_error(
                                crate::tf!("PUBLISH: {}: {error}", path.display()).as_ref(),
                            );
                        }
                    }
                }
            }
        }
    }

    /// The page of one sheet of the active drawing.
    fn sheet_page(&mut self, sheet: &Sheet) -> Result<crate::output::pdf_export::PdfPageInput, String> {
        let scene = &self.tabs[self.active_tab].scene;
        let layout = scene
            .layout_names()
            .into_iter()
            .find(|name| name.eq_ignore_ascii_case(&sheet.layout))
            .ok_or_else(|| {
                crate::tf!("the drawing has no layout named '{}'.", sheet.layout).into_owned()
            })?;
        let setup = match sheet.setup.as_deref() {
            None => None,
            Some(setup) => {
                // A page setup imported from another drawing is written
                // `name|drawing`.
                let (name, source) = match setup.split_once('|') {
                    Some((name, source)) => (name.trim(), Some(source.trim())),
                    None => (setup, None),
                };
                if let Some(source) = source.filter(|source| !source.is_empty()) {
                    // A path on a refused server is not looked up, so it
                    // can't be shown to be the drawing itself (and on Unix
                    // `//share/x` and `/share/x` compare equal as paths).
                    let same = crate::servers::allowed(source)
                        && canonical(Path::new(source)) == canonical(&sheet.drawing);
                    if !same {
                        return Err(crate::tf!(
                            "page setup '{name}' comes from another drawing ({source}); \
                             only the drawing's own page setups are supported."
                        )
                        .into_owned());
                    }
                }
                Some(scene.page_setup_get(name).ok_or_else(|| {
                    crate::tf!("the drawing has no page setup named '{name}'.").into_owned()
                })?)
            }
        };
        self.plot_layout_pages(&[(layout, setup.map(Into::into))])?
            .pop()
            .ok_or_else(|| crate::t!("Nothing to publish: no page could be built.").into_owned())
    }

    /// Report `sheets` of the job as not published.
    fn fail_sheets(
        &mut self,
        job: &mut SheetPublish,
        sheets: std::ops::Range<usize>,
        reason: &str,
    ) {
        let count = job.list.sheets.len();
        for k in sheets {
            job.failed += 1;
            self.command_line.push_error(
                crate::tf!(
                    "  [{}/{count}] {}: {error}",
                    k + 1,
                    job.list.sheets[k].name,
                    error = reason
                )
                .as_ref(),
            );
        }
    }

    /// The user stopped the job: its unfinished PDF goes, and a file of an
    /// earlier run stays as it is. PDFs written per sheet stay.
    fn end_stopped_publish(&mut self, job: SheetPublish) {
        let published = job.published;
        let text = match &job.list.target {
            Target::MultiSheetPdf(out) => crate::tf!(
                "PUBLISH: stopped after {published} of {} sheet(s). {} was not written.",
                job.list.sheets.len(),
                out.display()
            ),
            Target::SingleSheetPdfs(folder) => crate::tf!(
                "PUBLISH: stopped after {published} of {} sheet(s). Their PDF files are in {}.",
                job.list.sheets.len(),
                folder.display()
            ),
        };
        self.command_line.push_warning(text.as_ref());
    }

    /// Write the end of the PDF and report what was published.
    fn finish_sheet_publish(&mut self, mut job: Box<SheetPublish>) {
        let seconds = job.started.elapsed().as_secs_f64();
        let failed = job.failed;
        match (job.pdf.take(), &job.list.target) {
            (Some(pdf), Target::MultiSheetPdf(out)) => {
                let pages = pdf.page_count();
                match pdf.finish(&job.title, job.list.bookmarks) {
                    Ok(bytes) => self.command_line.push_output(
                        crate::tf!(
                            "Published: {}  {pages} page(s), {bytes} bytes, {seconds:.1} s",
                            out.display()
                        )
                        .as_ref(),
                    ),
                    Err(error) => self
                        .command_line
                        .push_error(crate::tf!("PUBLISH: {error}").as_ref()),
                }
            }
            (_, target) => {
                let folder = match target {
                    Target::SingleSheetPdfs(folder) => folder.display().to_string(),
                    Target::MultiSheetPdf(out) => out.display().to_string(),
                };
                self.command_line.push_output(
                    crate::tf!(
                        "Published: {} PDF file(s) to {folder}, {seconds:.1} s",
                        job.published
                    )
                    .as_ref(),
                );
            }
        }
        let incomplete = job.incomplete;
        if incomplete > 0 {
            self.command_line.push_warning(
                crate::tf!(
                    "PUBLISH: {incomplete} sheet(s) were published with references missing or out of date, see above."
                )
                .as_ref(),
            );
        }
        if failed > 0 {
            self.command_line
                .push_error(crate::tf!("PUBLISH: {failed} sheet(s) were not published.").as_ref());
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;
    use std::path::{Path, PathBuf};

    /// A drawing with a line in model space, saved as DXF at `path`.
    fn drawing(path: &Path) {
        let mut doc = document::Document::new();
        let line = document::entities::Line::from_points(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(100.0, 50.0, 0.0),
        );
        doc.add_entity(document::EntityType::Line(line)).unwrap();
        std::fs::write(
            path,
            crate::io::save_to_bytes(&doc, "dxf", doc.version).unwrap(),
        )
        .unwrap();
    }

    fn sheet(name: &str, drawing: &Path, layout: &str) -> String {
        format!(
            "[DWF6Sheet:{name}]\nDWG={}\nLayout={layout}\nSetup=\nHas Plot Port=0\n",
            drawing.display()
        )
    }

    /// Bookmark titles of the PDF at `path`, in order, with the page number
    /// each opens.
    fn bookmarks(path: &Path) -> Vec<(String, u32)> {
        let doc = lopdf::Document::load(path).unwrap();
        let numbers: std::collections::HashMap<lopdf::ObjectId, u32> = doc
            .get_pages()
            .into_iter()
            .map(|(number, id)| (id, number))
            .collect();
        let catalog = doc.catalog().unwrap();
        let Ok(outlines) = catalog
            .get(b"Outlines")
            .and_then(lopdf::Object::as_reference)
        else {
            return Vec::new();
        };
        let mut item = doc
            .get_dictionary(outlines)
            .unwrap()
            .get(b"First")
            .and_then(lopdf::Object::as_reference)
            .ok();
        let mut titles = Vec::new();
        while let Some(id) = item {
            let dict = doc.get_dictionary(id).unwrap();
            let bytes = dict.get(b"Title").unwrap().as_str().unwrap();
            let title = match bytes.strip_prefix(&[0xFE, 0xFF]) {
                Some(utf16) => String::from_utf16(
                    &utf16
                        .chunks(2)
                        .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                        .collect::<Vec<_>>(),
                )
                .unwrap(),
                None => String::from_utf8(bytes.to_vec()).unwrap(),
            };
            let page = dict.get(b"Dest").unwrap().as_array().unwrap()[0]
                .as_reference()
                .unwrap();
            titles.push((title, numbers[&page]));
            item = dict.get(b"Next").and_then(lopdf::Object::as_reference).ok();
        }
        titles
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ocs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A batch run publishes a sheet list from no open drawing: the sheets
    /// of both drawings in list order, one bookmark each; sheets that cannot
    /// be plotted are reported and the rest still publish. The drawings are
    /// closed again and leave no lock file behind.
    #[test]
    fn a_sheet_list_publishes_the_sheets_of_many_drawings_into_one_pdf() {
        let dir = temp_dir("publish-list");
        let (a, b) = (dir.join("a.dxf"), dir.join("sub b.dxf"));
        drawing(&a);
        drawing(&b);
        let out = dir.join("set.pdf");
        let list = dir.join("set.dsd");
        std::fs::write(
            &list,
            [
                "[DWF6Version]\nVer=1\n".to_string(),
                sheet("0001 - Erstes Blatt", &a, "Layout1"),
                sheet("0002 - Übersicht", &b, "Layout1"),
                sheet("0003 - Model", &b, "Model"),
                sheet("0004 - Missing", &dir.join("missing.dxf"), "Layout1"),
                sheet("0005 - No layout", &a, "Nope"),
                sheet("0006 - Again", &a, "Model"),
                format!("[Target]\nType=6\nDWF={}\n", out.display()),
                "[PdfOptions]\nCreateBookmarks=TRUE\n".to_string(),
            ]
            .concat(),
        )
        .unwrap();
        let mut app = OpenCADStudio::new_for_test();
        let status = app.run_batch(&format!("-PUBLISH \"{}\"\n", list.display()), &[]);
        assert_eq!(status, 1, "two sheets fail");
        let output: Vec<String> = app
            .command_line
            .history
            .iter()
            .map(|entry| entry.text.clone())
            .collect();
        assert_eq!(
            bookmarks(&out),
            vec![
                ("0001 - Erstes Blatt".to_string(), 1),
                ("0002 - Übersicht".to_string(), 2),
                ("0003 - Model".to_string(), 3),
                ("0006 - Again".to_string(), 4),
            ],
            "{output:#?}"
        );
        assert!(
            app.tabs.iter().all(|tab| tab.is_start),
            "the drawings are closed"
        );
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains("lock") || name.starts_with('.'))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The list asks before it uses a server. After Don't allow, the other
    /// sheets are still published.
    #[test]
    fn a_sheet_list_asks_before_it_uses_a_server() {
        use crate::app::{Message, ModalKind};
        use crate::ui::window::server_prompt::ServerMsg;
        let folder = tempfile::tempdir().unwrap();
        let own = tempfile::tempdir().unwrap();
        let Some(share) = crate::servers::for_tests::Share::of(folder.path()) else {
            return;
        };
        drawing(&folder.path().join("remote.dxf"));
        let local = own.path().join("local.dxf");
        drawing(&local);
        let (list, out) = (own.path().join("set.dsd"), own.path().join("set.pdf"));
        let text = [
            "[DWF6Version]\nVer=1\n".to_string(),
            sheet("Local", &local, "Model"),
            sheet("Remote", Path::new(&share.path("remote.dxf")), "Model"),
            format!("[Target]\nType=6\nDWF={}\n", out.display()),
            "[PdfOptions]\nCreateBookmarks=TRUE\n".to_string(),
        ]
        .concat();
        std::fs::write(&list, text).unwrap();
        let publish = |answer: ServerMsg| {
            let _ = std::fs::remove_file(&out);
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            let task = app.dispatch_command(&format!("-PUBLISH \"{}\"", list.display()));
            app.drive_headless_task(task).unwrap();
            let _ = app.update(Message::Noop);
            assert_eq!(app.active_modal, Some(ModalKind::ServerPrompt));
            assert!(!out.exists(), "nothing is published before the answer");
            let task = app.update(Message::Server(answer));
            app.drive_headless_task(task).unwrap();
            bookmarks(&out)
                .into_iter()
                .map(|(title, _)| title)
                .collect::<Vec<_>>()
        };
        assert_eq!(publish(ServerMsg::Refuse), ["Local"]);
        assert_eq!(publish(ServerMsg::Allow), ["Local", "Remote"]);
    }

    /// The output can name a server too: after Don't allow, nothing is
    /// written there.
    #[test]
    fn a_sheet_list_writes_nothing_to_a_refused_server() {
        use crate::app::Message;
        use crate::ui::window::server_prompt::ServerMsg;
        let (own, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let Some(share) = crate::servers::for_tests::Share::of(out.path()) else {
            return;
        };
        let local = own.path().join("local.dxf");
        drawing(&local);
        let list = own.path().join("set.dsd");
        for target in [
            format!("Type=6\nDWF={}", share.path("set.pdf")),
            format!("Type=5\nOUT={}", share.path("")),
        ] {
            let text = format!(
                "[DWF6Version]\nVer=1\n{}[Target]\n{target}\n",
                sheet("Local", &local, "Model")
            );
            std::fs::write(&list, text).unwrap();
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            let task = app.dispatch_command(&format!("-PUBLISH \"{}\"", list.display()));
            app.drive_headless_task(task).unwrap();
            let _ = app.update(Message::Noop);
            assert!(app.server_prompt.asked().is_some(), "{target}");
            let task = app.update(Message::Server(ServerMsg::Refuse));
            app.drive_headless_task(task).unwrap();
            let written = std::fs::read_dir(out.path()).unwrap().count();
            assert_eq!(written, 0, "{target}");
        }
    }

    /// With nobody to answer, the list is published in the same step, without
    /// the sheets on the server.
    #[test]
    fn a_sheet_list_does_not_wait_when_nobody_can_answer() {
        let (own, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let Some(share) = crate::servers::for_tests::Share::of(other.path()) else {
            return;
        };
        drawing(&other.path().join("remote.dxf"));
        let local = own.path().join("local.dxf");
        drawing(&local);
        let (list, out) = (own.path().join("set.dsd"), own.path().join("set.pdf"));
        let text = format!(
            "[DWF6Version]\nVer=1\n{}{}[Target]\nType=6\nDWF={}\n[PdfOptions]\nCreateBookmarks=TRUE\n",
            sheet("Local", &local, "Model"),
            sheet("Remote", Path::new(&share.path("remote.dxf")), "Model"),
            out.display()
        );
        std::fs::write(&list, text).unwrap();
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.lifecycle.headless = true;
        let task = app.start_sheet_publish(&list);
        app.drive_headless_task(task).unwrap();
        assert!(app.server_prompt.asked().is_none());
        let titles: Vec<String> = bookmarks(&out)
            .into_iter()
            .map(|(title, _)| title)
            .collect();
        assert_eq!(titles, ["Local"]);
    }

    /// A page setup can name the drawing that it comes from. A server in it
    /// is not contacted to compare the two.
    #[test]
    fn a_page_setup_on_a_refused_server_is_not_looked_up() {
        let folder = tempfile::tempdir().unwrap();
        let Some(share) = crate::servers::for_tests::Share::of(folder.path()) else {
            return;
        };
        let local = folder.path().join("local.dxf");
        drawing(&local);
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let sheet = crate::io::dsd::Sheet {
            name: "A".into(),
            drawing: local,
            layout: "Model".into(),
            setup: Some(format!("Plan|{}", share.path("local.dxf"))),
        };
        // The two are one file: the app knows only when it looks.
        let error = app.sheet_page(&sheet).err().expect("no such page setup");
        assert!(error.contains("comes from another drawing"), "{error}");
        share.allow();
        if cfg!(unix) {
            let error = app.sheet_page(&sheet).err().expect("no such page setup");
            assert!(error.contains("has no page setup"), "{error}");
        }
    }

    /// Typed at the command line: a drawing that is already open is
    /// published as it is and stays open; single-sheet output writes a PDF
    /// per sheet named after it.
    #[test]
    fn an_open_drawing_stays_open_and_single_sheet_lists_write_a_pdf_per_sheet() {
        let dir = temp_dir("publish-single");
        let a = dir.join("a.dxf");
        drawing(&a);
        let list = dir.join("single.dsd");
        std::fs::write(
            &list,
            [
                sheet("A: one", &a, "Layout1"),
                sheet("A two", &a, "Model"),
                "[Target]\nType=5\nOUT=.\n".to_string(),
            ]
            .concat(),
        )
        .unwrap();
        let mut app = OpenCADStudio::new_for_test();
        app.scripts.script_queue
            .push_back(format!("OPEN \"{}\"", a.display()));
        let task = app.update(crate::app::Message::Script(crate::ui::messages::ScriptMsg::Pump));
        app.drive_headless_task(task).unwrap();
        assert!(!app.scripts.script_running);
        let task = app.dispatch_command(&format!("PUBLISH \"{}\"", list.display()));
        app.drive_headless_task(task).unwrap();
        assert!(app.sheet_sets.sheet_publish.is_none(), "the job ran to its end");
        assert!(dir.join("A_ one.pdf").is_file());
        assert!(dir.join("A two.pdf").is_file());
        assert_eq!(app.tabs.iter().filter(|tab| !tab.is_start).count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The page annotations of a PDF page, as (action type, target).
    fn annotations(
        doc: &lopdf::Document,
        page: lopdf::ObjectId,
    ) -> Vec<(String, String, [f32; 4])> {
        let page = doc.get_dictionary(page).unwrap();
        let Ok(list) = page.get(b"Annots").and_then(lopdf::Object::as_array) else {
            return Vec::new();
        };
        list.iter()
            .map(|annotation| {
                let annotation = doc
                    .get_dictionary(annotation.as_reference().unwrap())
                    .unwrap();
                let action = annotation.get(b"A").unwrap().as_dict().unwrap();
                let kind = String::from_utf8(action.get(b"S").unwrap().as_name().unwrap().to_vec())
                    .unwrap();
                let target = action
                    .get(b"D")
                    .or_else(|_| action.get(b"URI"))
                    .unwrap()
                    .as_str()
                    .unwrap();
                let rect: Vec<f32> = annotation
                    .get(b"Rect")
                    .unwrap()
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_float().unwrap())
                    .collect();
                (
                    kind,
                    String::from_utf8(target.to_vec()).unwrap(),
                    [rect[0], rect[1], rect[2], rect[3]],
                )
            })
            .collect()
    }

    /// A table-of-contents row the way openCirt links it: a text of spaces
    /// fitted over the row, linked to the other drawing (relative path, its
    /// layout). In the published PDF the row opens that sheet's page; a web
    /// link stays an address.
    #[test]
    fn a_link_to_a_sheet_of_the_list_opens_its_page() {
        use crate::scene::hyperlink::Link;
        use document::types::Vector3;
        let dir = temp_dir("publish-links");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let (toc, b) = (dir.join("toc.dxf"), dir.join("sub").join("b.dxf"));
        drawing(&b);
        let mut doc = document::Document::new();
        let frame = document::entities::Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(200.0, 100.0, 0.0),
        );
        let frame = doc.add_entity(document::EntityType::Line(frame)).unwrap();
        let mut row = document::entities::Text::with_value(" ", Vector3::new(20.0, 50.0, 0.0));
        row.height = 10.0;
        row.horizontal_alignment = document::entities::TextHorizontalAlignment::Fit;
        row.alignment_point = Some(Vector3::new(180.0, 50.0, 0.0));
        let row = doc.add_entity(document::EntityType::Text(Box::new(row))).unwrap();
        crate::scene::hyperlink::set(
            &mut doc,
            row,
            Some(&Link {
                url: "sub/b.dxf".into(),
                text: "Blatt B".into(),
                location: "Model".into(),
                flags: 0,
            }),
        );
        crate::scene::hyperlink::set(
            &mut doc,
            frame,
            Some(&Link {
                url: "https://example.org/".into(),
                ..Default::default()
            }),
        );
        std::fs::write(
            &toc,
            crate::io::save_to_bytes(&doc, "dxf", doc.version).unwrap(),
        )
        .unwrap();
        let out = dir.join("set.pdf");
        let list = dir.join("set.dsd");
        std::fs::write(
            &list,
            [
                sheet("0001 - Inhalt", &toc, "Model"),
                sheet("0002 - Blatt B", &b, "Model"),
                format!("[Target]\nType=6\nDWF={}\n", out.display()),
            ]
            .concat(),
        )
        .unwrap();
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(
            app.run_batch(&format!("PUBLISH \"{}\"\n", list.display()), &[]),
            0
        );
        let pdf = lopdf::Document::load(&out).unwrap();
        let pages: Vec<lopdf::ObjectId> = pdf.get_pages().into_values().collect();
        let links = annotations(&pdf, pages[0]);
        assert_eq!(links.len(), 2, "{links:?}");
        let row_link = links.iter().find(|link| link.0 == "GoTo").unwrap();
        assert_eq!(row_link.1, "OcsSheet000002");
        // The row's link is far wider than high.
        let [x0, y0, x1, y1] = row_link.2;
        assert!(x1 - x0 > 5.0 * (y1 - y0) && y1 > y0, "{row_link:?}");
        assert!(links
            .iter()
            .any(|link| link.0 == "URI" && link.1 == "https://example.org/"));
        let names = pdf
            .catalog()
            .unwrap()
            .get(b"Names")
            .unwrap()
            .as_dict()
            .unwrap();
        let tree = names
            .get(b"Dests")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Names")
            .unwrap()
            .as_array()
            .unwrap();
        let target = tree
            .chunks(2)
            .find(|pair| pair[0].as_str().unwrap() == b"OcsSheet000002")
            .unwrap();
        assert_eq!(
            target[1].as_array().unwrap()[0].as_reference().unwrap(),
            pages[1]
        );
        assert!(annotations(&pdf, pages[1]).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The app with a new drawing: the Start page takes no PUBLISH.
    fn with_a_drawing() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    /// A sheet list of `drawings`, one Model sheet each, and its text.
    fn model_list(dir: &Path, drawings: &[&Path], target: &str) -> PathBuf {
        let sheets: String = drawings
            .iter()
            .enumerate()
            .map(|(k, path)| sheet(&format!("S{}", k + 1), path, "Model"))
            .collect();
        let list = dir.join("set.dsd");
        let text = format!("[DWF6Version]\nVer=1\n{sheets}[Target]\n{target}\n");
        std::fs::write(&list, text).unwrap();
        list
    }

    /// Runs the next row of the script and what it started, no further.
    fn run_row(app: &mut OpenCADStudio) {
        let row = app.scripts.script_queue.pop_front().unwrap();
        app.scripts.script_running = true;
        let task = app.update(crate::app::Message::Script(crate::ui::messages::ScriptMsg::Line(row)));
        app.drive_headless_task(task).unwrap();
    }

    fn said(app: &OpenCADStudio, text: &str) -> usize {
        app.command_line.history.iter().filter(|entry| entry.text.contains(text)).count()
    }

    /// Esc ends the list at its next step, wherever it stands: nothing more
    /// opens, the drawing opened for it is closed, the PDF of an earlier run
    /// stays, and the rows after PUBLISH still run.
    #[test]
    fn esc_stops_a_sheet_list_and_keeps_the_pdf_of_an_earlier_run() {
        use crate::app::Message;
        use crate::ui::command_line::CommandLineMsg;
        use crate::ui::messages::FileOpenMsg;
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        let files: Vec<PathBuf> = (1..4).map(|k| dir.join(format!("{k}.dxf"))).collect();
        files.iter().for_each(|file| drawing(file));
        let files: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
        let out = dir.join("set.pdf");
        let list = model_list(dir, &files, &format!("Type=6\nDWF={}", out.display()));
        // Rows run before Esc: the first step; also OPEN; a whole drawing.
        for (rows, done) in [(1, 0), (2, 0), (3, 1), (4, 1)] {
            for dropped in [false, true] {
                std::fs::write(&out, "earlier").unwrap();
                let mut app = with_a_drawing();
                let _ = app.dispatch_command(&format!("-PUBLISH \"{}\"", list.display()));
                app.scripts.script_queue.push_back("ORTHO".into());
                for _ in 0..rows {
                    run_row(&mut app);
                }
                let card = app.publish_progress().expect("the card is up");
                assert_eq!((card.done, card.count, card.stopping), (done, 3, false));
                // Esc on a user command drops its rows.
                if dropped {
                    app.scripts.script_queue.clear();
                }
                let _ = match dropped {
                    false => app.update(Message::CommandLine(CommandLineMsg::Escape)),
                    true => app.update(Message::FileOpen(FileOpenMsg::OpenCancel)),
                };
                assert!(app.publish_progress().is_some_and(|card| card.stopping));
                run_row(&mut app);
                let case = format!("{rows} rows, dropped {dropped}");
                assert!(app.sheet_sets.sheet_publish.is_none(), "{case}");
                let closed = app.tabs.iter().all(|tab| tab.current_path.is_none());
                assert!(closed, "{case}: the drawing is closed");
                assert_eq!(app.scripts.script_queue.len(), usize::from(!dropped), "{case}");
                assert_eq!(said(&app, &format!("stopped after {done} of 3 sheet(s)")), 1, "{case}");
                assert_eq!(said(&app, "could not be opened"), 0, "{case}");
                assert_eq!(std::fs::read(&out).unwrap(), b"earlier", "{case}");
                let files = std::fs::read_dir(dir).unwrap().count();
                assert_eq!(files, 5, "{case}: no unfinished file is left");
            }
        }
    }

    /// Esc while a drawing is still being read: nobody waits for it, and it
    /// does not open when the read ends.
    #[test]
    fn esc_gives_up_the_drawing_being_read() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.dxf");
        drawing(&file);
        let out = folder.path().join("set.pdf");
        let list = model_list(folder.path(), &[&file], &format!("Type=6\nDWF={}", out.display()));
        let mut app = with_a_drawing();
        let _ = app.dispatch_command(&format!("-PUBLISH \"{}\"", list.display()));
        run_row(&mut app);
        // What the OPEN row does, up to the read.
        app.scripts.script_queue.pop_front().unwrap();
        let size = std::fs::metadata(&file).unwrap().len();
        let picked = crate::ui::messages::FileOpenMsg::OpenPathPicked(Some((file, size)));
        let read = app.update(crate::app::Message::FileOpen(picked));
        assert!(app.file_jobs.opening.is_some(), "the drawing is being read");
        assert!(app.stop_sheet_publish());
        assert!(!app.script_busy(), "the script does not wait for it");
        run_row(&mut app);
        assert!(app.sheet_sets.sheet_publish.is_none());
        app.drive_headless_task(read).unwrap();
        assert!(app.tabs.iter().all(|tab| tab.current_path.is_none()));
        assert!(!out.exists());
    }

    /// A damaged drawing costs its own sheets and no others, and asks nothing.
    /// The rows after PUBLISH run.
    #[test]
    fn a_damaged_drawing_does_not_stop_the_sheet_list() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        let (a, b, c) = (dir.join("a.dwg"), dir.join("b.dwg"), dir.join("c.dwg"));
        with_reference(dir, "a", None);
        with_reference(dir, "c", None);
        std::fs::write(&b, [b"AC1032".as_slice(), &[0; 4000]].concat()).unwrap();
        let out = dir.join("set.pdf");
        let list = model_list(dir, &[&a, &b, &c], &format!("Type=6\nDWF={}", out.display()));
        for window in [false, true] {
            let _ = std::fs::remove_file(&out);
            let mut app = with_a_drawing();
            app.lifecycle.headless = !window;
            app.scripts.script_queue.push_back(format!("-PUBLISH \"{}\"", list.display()));
            app.scripts.script_queue.push_back("ORTHO".into());
            let pump = crate::app::Message::Script(crate::ui::messages::ScriptMsg::Pump);
            let task = app.update(pump);
            app.drive_headless_task(task).unwrap();
            assert_eq!(app.active_modal, None, "window {window}");
            assert_eq!(said(&app, "S2: the drawing could not be opened"), 1, "window {window}");
            assert_eq!(said(&app, "1 sheet(s) were not published"), 1, "window {window}");
            assert_eq!(bookmarks(&out).len(), 2, "window {window}");
            assert!(app.scripts.script_queue.is_empty() && !app.scripts.script_running);
            assert_eq!(said(&app, "Script stopped"), 0, "window {window}");
        }
    }

    /// A PDF per sheet: those written before Esc stay.
    #[test]
    fn esc_keeps_the_pdf_files_written_per_sheet() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        let (a, b) = (dir.join("a.dxf"), dir.join("b.dxf"));
        drawing(&a);
        drawing(&b);
        let list = model_list(dir, &[&a, &b], "Type=5\nOUT=.");
        let mut app = with_a_drawing();
        let _ = app.dispatch_command(&format!("-PUBLISH \"{}\"", list.display()));
        (0..3).for_each(|_| run_row(&mut app));
        assert!(app.stop_sheet_publish());
        run_row(&mut app);
        assert!(dir.join("S1.pdf").is_file() && !dir.join("S2.pdf").exists());
        assert_eq!(said(&app, "stopped after 1 of 2 sheet(s). Their PDF files are in"), 1);
        assert!(!app.stop_sheet_publish(), "nothing is being published");
    }

    /// A drawing `name`.dwg that references `child`.dwg, and places it or not.
    fn with_reference(dir: &Path, name: &str, child: Option<(&str, bool)>) -> PathBuf {
        with_reference_as(dir, name, child, |_| {})
    }

    fn with_reference_as(
        dir: &Path,
        name: &str,
        child: Option<(&str, bool)>,
        flags: fn(&mut document::tables::BlockRecord),
    ) -> PathBuf {
        let mut doc = document::Document::new();
        let line = document::entities::Line::from_coords(0.0, 0.0, 0.0, 10.0, 5.0, 0.0);
        doc.add_entity(document::EntityType::Line(line)).unwrap();
        if let Some((child, placed)) = child {
            let mut block = document::tables::BlockRecord::new(child);
            block.flags.is_xref = true;
            block.xref_path = format!("{child}.dwg");
            flags(&mut block);
            block.handle = doc.allocate_handle();
            doc.block_records.add(block).unwrap();
            if placed {
                let insert = document::entities::Insert::new(child, document::types::Vector3::ZERO);
                doc.add_entity(document::EntityType::Insert(Box::new(insert))).unwrap();
            }
        }
        let path = dir.join(format!("{name}.dwg"));
        crate::io::save(&doc, &path).unwrap();
        path
    }

    /// The command line names the references that are missing in a sheet, also
    /// one below another reference, and counts those sheets at the end. One
    /// that is not meant to show is no gap in the plot.
    #[test]
    fn missing_references_are_named_for_each_drawing_and_counted() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        with_reference(dir, "THERE", None);
        with_reference(dir, "MID", Some(("DEEP", true)));
        let drawings = [
            with_reference(dir, "ok", Some(("THERE", true))),
            with_reference(dir, "gap", Some(("GONE", true))),
            with_reference(dir, "below", Some(("MID", true))),
        ];
        let files: Vec<&Path> = drawings.iter().map(PathBuf::as_path).collect();
        let out = dir.join("set.pdf");
        let list = model_list(dir, &files, &format!("Type=6\nDWF={}", out.display()));
        let mut app = with_a_drawing();
        let task = app.dispatch_command(&format!("-PUBLISH \"{}\"", list.display()));
        app.drive_headless_task(task).unwrap();
        let named: Vec<&str> = app
            .command_line
            .history
            .iter()
            .filter_map(|entry| entry.text.split_once("could not be read: ").map(|(_, names)| names))
            .collect();
        assert_eq!(named, ["GONE", "DEEP"]);
        assert_eq!(said(&app, "2 sheet(s) were published with references missing"), 1);
        assert_eq!(lopdf::Document::load(&out).unwrap().get_pages().len(), 3);

        // Not placed, unloaded, and an overlay or an unloaded one below.
        with_reference_as(dir, "OVER", Some(("GONE", true)), |block| {
            (block.flags.is_xref, block.flags.is_xref_overlay) = (false, true);
        });
        let unloaded = |block: &mut document::tables::BlockRecord| block.flags.is_xref_unloaded = true;
        with_reference_as(dir, "UNLOADED", Some(("GONE", true)), unloaded);
        let drawings = [
            with_reference(dir, "unplaced", Some(("GONE", false))),
            with_reference_as(dir, "off", Some(("GONE", true)), unloaded),
            with_reference(dir, "above-overlay", Some(("OVER", true))),
            with_reference(dir, "above-unloaded", Some(("UNLOADED", true))),
        ];
        let files: Vec<&Path> = drawings.iter().map(PathBuf::as_path).collect();
        let list = model_list(dir, &files, &format!("Type=6\nDWF={}", out.display()));
        let mut app = with_a_drawing();
        let task = app.dispatch_command(&format!("-PUBLISH \"{}\"", list.display()));
        app.drive_headless_task(task).unwrap();
        assert_eq!(said(&app, "could not be read"), 0, "none is meant to be in the plot");
        assert_eq!(said(&app, "Published: "), 1, "the earlier PDF is replaced");
        assert_eq!(lopdf::Document::load(&out).unwrap().get_pages().len(), 4);
    }

    /// A reference whose file changed after the drawing was opened plots as it
    /// was loaded: every plot says so until it is reloaded, without the
    /// reference manager having been open.
    #[test]
    fn a_reference_changed_since_it_was_loaded_is_named_by_every_plot() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        let plan = with_reference(dir, "PLAN", None);
        let host = with_reference(dir, "host", Some(("PLAN", true)));
        let out = dir.join("one.pdf");
        let list = model_list(dir, &[&host], &format!("Type=6\nDWF={}", dir.join("set.pdf").display()));
        let mut app = OpenCADStudio::new_for_test();
        let task = app.update(crate::app::Message::FileOpen(
            crate::ui::messages::FileOpenMsg::OpenRecent(host),
        ));
        app.drive_headless_task(task).unwrap();
        let plots = |app: &mut OpenCADStudio, outdated: bool, when: &str| {
            for command in [
                format!("-PUBLISH \"{}\"", list.display()),
                format!("-PUBLISH \"{}\" Layout1", out.display()),
            ] {
                app.command_line.history.clear();
                let task = app.dispatch_command(&command);
                app.drive_headless_task(task).unwrap();
                let text = "not as their files are now: PLAN.";
                assert_eq!(said(app, text), usize::from(outdated), "{when}: {command}");
            }
        };
        plots(&mut app, false, "opened");
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        let file = std::fs::File::options().write(true).open(&plan).unwrap();
        file.set_modified(later).unwrap();
        app.poll_xref_changes();
        assert_eq!(said(&app, "'PLAN' changed on disk"), 1, "XREFNOTIFY sees it too");
        plots(&mut app, true, "changed");
        let _ = app.run_command_line("-XREF Reload PLAN");
        plots(&mut app, false, "reloaded");
    }
}
