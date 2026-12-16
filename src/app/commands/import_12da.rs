//! IMPORT12DA: a 12da text archive into the drawing, as one undo step.
//! Each model is a layer; a string is a 3D polyline carrying its string
//! name; a one-point string is a COGO point described by its name; a TIN
//! is a surface with the archive's own triangles. Arcs become chords
//! within 1 mm. The command line says what came in and what was left out.

use document::classes::civil as c3d;
use document::entities::Polyline3D;
use document::types::Vector3;
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::EntityType;
use iced::Task;
use ocs_survey::da12_read;

use super::string_name;
use crate::app::{Message, OpenCADStudio};
use crate::command::CadCommand;
use crate::scene::ChangeKind;

const NAME: &str = "IMPORT12DA";

fn start_import12da(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let mut words = command_text.trim_start().splitn(2, char::is_whitespace);
    let _verb = words.next();
    match words.next().map(|p| p.trim().trim_matches('"').to_string()) {
        Some(path) if path.is_empty() => Some(Task::none()),
        Some(path) => {
            app.import_12da(i, &path);
            Some(Task::none())
        }
        None if !crate::sys::file_dia() => {
            let command = crate::command::FreeTextValuePromptCommand::new(NAME, "Enter 12da file name:");
            app.command_line.push_info(&command.prompt());
            app.tabs[i].active_cmd = Some(Box::new(command));
            Some(app.finish_dispatch(command_text))
        }
        None => {
            let filters = vec![(crate::t!("12d archives (*.12da; *.12daz)").into_owned(), vec!["12da".to_string(), "12daz".to_string()])];
            let title = crate::t!("Import 12da").into_owned();
            Some(Task::perform(super::dgn_import::pick(title, filters), |path| match path {
                Some(path) => Message::Command(format!("{NAME} {path}")),
                None => Message::Noop,
            }))
        }
    }
}

/// The archive texts in a file: a `.12daz` is a zip of them.
fn texts(bytes: &[u8]) -> Result<Vec<String>, String> {
    if !bytes.starts_with(b"PK") {
        return Ok(vec![da12_read::decode(bytes)]);
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut texts = Vec::new();
    for k in 0..zip.len() {
        let mut entry = zip.by_index(k).map_err(|e| e.to_string())?;
        if !entry.name().map_err(|e| e.to_string())?.to_ascii_lowercase().ends_with(".12da") {
            continue;
        }
        let mut data = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut data).map_err(|e| e.to_string())?;
        texts.push(da12_read::decode(&data));
    }
    if texts.is_empty() {
        return Err("the zip has no .12da file in it".to_string());
    }
    Ok(texts)
}

/// A model's name as a layer name: the characters a layer cannot have
/// become `_`; `0` for none.
fn layer_name(model: &str) -> String {
    let name: String = model.trim().chars().map(|c| if "<>/\\\":;?*|,=`".contains(c) || c.is_control() { '_' } else { c }).collect();
    if name.is_empty() {
        "0".to_string()
    } else {
        name
    }
}

impl OpenCADStudio {
    pub(in crate::app) fn import_12da(&mut self, i: usize, path: &str) {
        let Some(bytes) = crate::scene::model::pdf_raster::source_bytes(path) else {
            self.command_line.push_error(&crate::tf!("Unable to read the 12da file: {}", path));
            return;
        };
        let units = self.tabs[i].scene.session.document.header.insertion_units;
        let mid_ordinate = 0.001 * 1000.0 / super::units_mm(units);
        let read = texts(&bytes).and_then(|texts| {
            let mut all = da12_read::Archive::default();
            for text in &texts {
                let a = da12_read::read(text, mid_ordinate)?;
                all.lines.extend(a.lines);
                all.points.extend(a.points);
                all.tins.extend(a.tins);
                all.notes.extend(a.notes);
                for (what, n) in a.skipped {
                    *all.skipped.entry(what).or_insert(0) += n;
                }
            }
            Ok(all)
        });
        let archive = match read {
            Ok(a) => a,
            Err(e) => return self.command_line.push_error(&format!("{NAME}: {e}")),
        };
        if archive.lines.is_empty() && archive.points.is_empty() && archive.tins.is_empty() {
            self.command_line.push_error(&crate::tf!("{}: nothing in the file could be imported.", NAME));
            for (what, n) in &archive.skipped {
                self.command_line.push_info(&crate::tf!("{}: left out: {} x {}", NAME, n, what));
            }
            return;
        }
        self.push_undo_snapshot(i, NAME);
        let scene = &mut self.tabs[i].scene;
        let models = archive.lines.iter().map(|l| &l.model).chain(archive.points.iter().map(|p| &p.model)).chain(archive.tins.iter().map(|t| &t.model));
        let layers: std::collections::BTreeSet<String> = models.map(|m| layer_name(m)).collect();
        for layer in &layers {
            scene.ensure_layer(layer);
        }
        let doc = &mut scene.session.document;
        if !doc.app_ids.contains(string_name::APP) {
            let mut app_id = document::tables::AppId::new(string_name::APP);
            app_id.handle = doc.allocate_handle();
            let _ = doc.app_ids.add(app_id);
        }
        let mut added: Vec<(document::Handle, ChangeKind)> = Vec::new();
        let mut errors: Vec<String> = Vec::new();
        let (mut lines, mut points, mut surfaces, mut triangles) = (0usize, 0usize, 0usize, 0usize);
        for line in &archive.lines {
            let mut p = Polyline3D::from_points(line.points.iter().map(|q| Vector3::new(q[0], q[1], q[2])).collect());
            if line.closed {
                p.close();
            }
            p.common.layer = layer_name(&line.model);
            if !line.name.is_empty() {
                let mut record = ExtendedDataRecord::new(string_name::APP);
                record.values = vec![XDataValue::String(line.name.clone())];
                p.common.extended_data.add_record(record);
            }
            match doc.add_entity(EntityType::Polyline3D(p)) {
                Ok(h) => {
                    added.push((h, ChangeKind::Added));
                    lines += 1;
                }
                Err(e) => errors.push(e.to_string()),
            }
        }
        // COGO points a layer at a time: each call is one pass over the point database.
        for layer in &layers {
            let new: Vec<_> = archive
                .points
                .iter()
                .filter(|p| layer_name(&p.model) == *layer)
                .map(|p| (None, Vector3::new(p.east, p.north, p.level.unwrap_or(c3d::NO_ELEVATION)), Some(p.name.as_str()).filter(|n| !n.is_empty())))
                .collect();
            if new.is_empty() {
                continue;
            }
            match c3d::create::add_cogo_points(doc, &new, Some(layer)) {
                Ok(handles) => {
                    points += handles.len();
                    added.extend(handles.into_iter().map(|h| (h, ChangeKind::Added)));
                }
                Err(e) => errors.push(e.to_string()),
            }
        }
        let mut taken: Vec<String> = super::surfaces::surfaces(doc).into_iter().map(|s| s.0.to_lowercase()).collect();
        for tin in &archive.tins {
            let base = if tin.name.is_empty() { "Surface".to_string() } else { tin.name.clone() };
            let mut name = base.clone();
            let mut k = 2;
            while taken.contains(&name.to_lowercase()) {
                name = format!("{base} ({k})");
                k += 1;
            }
            let vertices: Vec<Vector3> = tin.points.iter().map(|q| Vector3::new(q[0], q[1], q[2])).collect();
            let hidden = vec![false; tin.triangles.len()];
            match c3d::add_tin_surface_from_triangles(doc, &name, &vertices, &tin.triangles, &hidden, Some(layer_name(&tin.model).as_str())) {
                Ok(h) => {
                    added.push((h, ChangeKind::Added));
                    taken.push(name.to_lowercase());
                    surfaces += 1;
                    triangles += tin.triangles.len();
                }
                Err(e) => errors.push(format!("tin \"{}\": {e}", tin.name)),
            }
        }
        scene.bump_entities(&added);
        self.tabs[i].dirty |= !added.is_empty();
        for e in &errors {
            self.command_line.push_error(&format!("{NAME}: {e}"));
        }
        for (what, n) in &archive.skipped {
            self.command_line.push_info(&crate::tf!("{}: left out: {} x {}", NAME, n, what));
        }
        for note in &archive.notes {
            self.command_line.push_info(&format!("{NAME}: {note}"));
        }
        self.command_line.push_info(&crate::tf!(
            "{}: {} string(s), {} point(s), {} surface(s) with {} triangle(s), on {} layer(s).",
            NAME,
            lines,
            points,
            surfaces,
            triangles,
            layers.len()
        ));
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_import12da,
});

inventory::submit!(crate::command::CommandRegistration { names: &["IMPORT12DA"] });
