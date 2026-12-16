//! MCEXPORT: a design for machine control, as the LandXML and DXF files
//! machine-control upload pages accept. The LandXML file holds the chosen
//! TIN surfaces (points, triangles, the closed edge and holes, the
//! breaklines by name) and the lines by name; the DXF beside it the same
//! lines as 3D polylines and the triangles as 3D faces, each on the layer
//! it has in the drawing. "With string
//! names" also writes each line's name into the DXF the way field
//! controllers read it. The 12da archives beside them carry the lines (one
//! model per layer) and, in a file of their own, the surfaces. Nothing in
//! the drawing changes.
//!
//! The design is checked before it is written (`ocs_survey::mc_export`):
//! names given and made unique, flat or broken triangles dropped, short
//! lines left out. The command line says what was changed.
//!
//! Bare, the command opens its dialog; with options
//! (`crate::modules::civil::mc_export`) it runs as typed, for scripts.

use document::classes::civil as c3d;
use document::{EntityType, Handle};
use iced::Task;
use ocs_survey::mc_export::{self as mc, da12, dxf, landxml};

use super::conform_surface::{civil, safe, today};
use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::mc_export::{parse, Archives, Layers, Request, NAME};

/// Arcs become chords no farther than 1 mm from them: they end up as
/// breaklines of machine and QA surfaces, where a coarser chord shows.
const MID_ORDINATE_M: f64 = 0.001;

/// The drawing's unit as the files state it, and metres in one unit;
/// none for a unit machine control does not take.
fn unit(insertion_units: i16) -> Option<(mc::Units, f64)> {
    match insertion_units {
        0 | 6 => Some((mc::Units::Metre, 1.0)),
        2 => Some((mc::Units::Foot, 0.3048)),
        21 => Some((mc::Units::UsSurveyFoot, 1200.0 / 3937.0)),
        _ => None,
    }
}

/// A feature line's or 3D polyline's name, layer and points (arcs as
/// chords). A 3D polyline is named by the string name it carries (a 12da
/// or DXF import), else by its layer.
fn line_of(doc: &document::Document, e: &EntityType, mid_ordinate: f64) -> Option<mc::Line> {
    match e {
        EntityType::Polyline3D(p) => Some(mc::Line {
            name: super::string_name::of(&p.common.extended_data).map_or_else(|| p.common.layer.clone(), |n| n.to_string()),
            layer: p.common.layer.clone(),
            points: p.vertices.iter().map(|v| [v.position.x, v.position.y, v.position.z]).collect(),
            closed: p.is_closed(),
            own_name: super::string_name::of(&p.common.extended_data).is_some(),
        }),
        _ => {
            let a = civil(e, "AECC_FEATURE_LINE")?;
            let name = a.feature_line_name().map(|n| n.0).unwrap_or_default();
            let vertices: Vec<mc::Vertex> = c3d::feature_line_vertices(doc, e.common().handle)?
                .iter()
                .map(|v| mc::Vertex { point: [v.point.x, v.point.y, v.point.z], bulge: v.bulge })
                .collect();
            let n = vertices.len();
            let vertices: Vec<mc::Vertex> =
                vertices.into_iter().enumerate().map(|(k, v)| if k + 1 < n { v } else { mc::Vertex { bulge: 0.0, ..v } }).collect();
            Some(mc::Line { name, layer: e.common().layer.clone(), points: mc::chords(&vertices, mid_ordinate), closed: false, own_name: false })
        }
    }
}

/// The surface `handle`'s drawn triangles over the points they use, and
/// its breaklines (named after the lines they came from).
fn surface_of(doc: &document::Document, name: &str, handle: Handle, mid_ordinate: f64) -> Option<mc::Surface> {
    let e = doc.get_entity(handle)?;
    let EntityType::Extended(x) = e else { return None };
    let document::entities::ExtendedEntityData::Arch(a) = &x.data else { return None };
    let tin = a.tin_surface().or_else(|| a.tin_snapshot())?;
    let mut index = vec![usize::MAX; tin.vertices.len()];
    let mut points = Vec::new();
    let mut faces = Vec::new();
    for t in tin.triangles.iter().filter(|t| t.is_visible()) {
        if t.vertices.iter().any(|&v| v as usize >= tin.vertices.len()) {
            continue;
        }
        faces.push(t.vertices.map(|v| {
            let v = v as usize;
            if index[v] == usize::MAX {
                index[v] = points.len();
                let p = tin.vertices[v].position;
                points.push([p.x, p.y, p.z]);
            }
            index[v]
        }));
    }
    let mut breaklines = Vec::new();
    if let Some((definitions, _)) = a.tin_definitions() {
        for d in definitions {
            let c3d::TinOperation::Breaklines(_, lines) = &d.operation else { continue };
            for source in &d.sources {
                if let Some(line) = doc.get_entity(Handle::new(*source)).and_then(|s| line_of(doc, s, mid_ordinate)) {
                    breaklines.push(line);
                }
            }
            for p in &lines.polylines {
                breaklines.push(mc::Line {
                    name: String::new(),
                    layer: e.common().layer.clone(),
                    points: p.iter().map(|v| [v.x, v.y, v.z]).collect(),
                    closed: false,
                    own_name: false,
                });
            }
        }
    }
    Some(mc::Surface { name: name.to_string(), layer: e.common().layer.clone(), points, faces, breaklines })
}

/// The drawing's feature lines and 3D polylines on `layers`.
fn lines(doc: &document::Document, layers: &Layers, mid_ordinate: f64) -> Vec<mc::Line> {
    let wanted = |layer: &str| match layers {
        Layers::All => true,
        Layers::None => false,
        Layers::Only(list) => list.iter().any(|l| l.eq_ignore_ascii_case(layer)),
    };
    model_space(doc).filter(|e| wanted(&e.common().layer)).filter_map(|e| line_of(doc, e, mid_ordinate)).collect()
}

/// The model-space entities: lines inside block definitions or on a
/// layout are not part of the design.
fn model_space(doc: &document::Document) -> impl Iterator<Item = &EntityType> {
    let owner = doc.block_records.get("*Model_Space").map(|r| r.handle);
    doc.entities().filter(move |e| Some(e.common().owner_handle) == owner)
}

/// The layers holding feature lines or 3D polylines, sorted.
fn line_layers(doc: &document::Document) -> Vec<String> {
    let mut out: Vec<String> = model_space(doc)
        .filter(|e| matches!(e, EntityType::Polyline3D(_)) || civil(e, "AECC_FEATURE_LINE").is_some())
        .map(|e| e.common().layer.clone())
        .collect();
    out.sort_by_key(|l| l.to_lowercase());
    out.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    out
}

/// The default LandXML file: beside the drawing, `<drawing> MC.xml`; none
/// before the drawing is first saved.
fn default_file(current: Option<&std::path::Path>) -> Option<String> {
    let path = current?;
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    Some(path.with_file_name(format!("{} MC.xml", safe(&stem))).to_string_lossy().into_owned())
}

/// The design's name: the LandXML file's name without its extension.
fn design_name_of(path: &std::path::Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The local time of day, `HH:MM:SS`.
fn now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let local = secs as f64 + crate::entities::field::utc_offset_days_at(secs) * 86_400.0;
    let s = local.rem_euclid(86_400.0) as i64;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

fn start_mcexport(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let request = match parse(command_text) {
        Ok(r) => r,
        Err(e) => {
            app.command_line.push_error(&format!("{NAME}: {e}"));
            return Some(Task::none());
        }
    };
    if request != Request::default() || !crate::sys::file_dia() {
        app.mc_export(i, &request);
        return Some(Task::none());
    }
    let doc = &app.tabs[i].scene.session.document;
    let surfaces: Vec<String> = super::surfaces::surfaces(doc).into_iter().map(|s| s.0).collect();
    let layers = line_layers(doc);
    if surfaces.is_empty() && layers.is_empty() {
        app.command_line.push_error(&crate::tf!("{}: the drawing has no surface, feature line or 3D polyline to export.", NAME));
        return Some(Task::none());
    }
    let prefs = &app.prefs;
    app.dialogs.mc_export_dialog = Some(crate::ui::window::mc_export::State {
        surface: surfaces.first().cloned(),
        surfaces,
        layers: layers.iter().map(|l| (l.clone(), true)).collect(),
        names: prefs.mc_string_names,
        tag: prefs.mc_name_tag.clone(),
        faces: prefs.mc_faces,
        archives: Archives::from_word(&prefs.mc_12da),
        file: default_file(app.tabs[i].current_path.as_deref()).unwrap_or_default(),
    });
    app.active_modal = Some(crate::app::ModalKind::McExport);
    Some(Task::none())
}

impl OpenCADStudio {
    /// Writes the machine-control files `request` asks for.
    pub(in crate::app) fn mc_export(&mut self, i: usize, request: &Request) {
        let fail = |app: &mut OpenCADStudio, message: String| app.command_line.push_error(&format!("{NAME}: {message}"));
        let doc = &self.tabs[i].scene.session.document;
        let Some((units, metres)) = unit(doc.header.insertion_units) else {
            return fail(self, crate::t!("machine control takes metres or feet: set the drawing's units (UNITS).").into_owned());
        };
        let mid_ordinate = MID_ORDINATE_M / metres;
        let all = super::surfaces::surfaces(doc);
        let names = match &request.surfaces {
            Some(list) => list.clone(),
            None if all.len() <= 1 => all.iter().map(|s| s.0.clone()).collect(),
            None => return fail(self, crate::t!("the drawing has several surfaces: name them (SURFACE \"<name>\", or SURFACE NONE).").into_owned()),
        };
        let mut surfaces = Vec::new();
        for name in &names {
            let Some((name, handle)) = all.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).cloned() else {
                return fail(self, crate::tf!("no surface named \"{}\".", name).into_owned());
            };
            match surface_of(doc, &name, Handle::new(handle), mid_ordinate).filter(|s| !s.faces.is_empty()) {
                Some(s) => surfaces.push(s),
                None => return fail(self, crate::tf!("\"{}\" is not a TIN surface with triangles.", name).into_owned()),
            }
        }
        let lines = lines(doc, request.layers.as_ref().unwrap_or(&Layers::All), mid_ordinate);
        if surfaces.is_empty() && lines.is_empty() {
            return fail(self, crate::t!("nothing to export: no surface and no feature line or 3D polyline on the layers chosen.").into_owned());
        }

        let prefs = &self.prefs;
        let names_on = request.names.unwrap_or(prefs.mc_string_names);
        let tag = request.tag.clone().unwrap_or_else(|| prefs.mc_name_tag.clone());
        if names_on && dxf::symbol(&tag) == "0" {
            return fail(self, crate::t!("\"with string names\" needs the name tag your field controllers read the names under (TAG \"<name tag>\").").into_owned());
        }
        let faces = request.faces.unwrap_or(prefs.mc_faces);
        let archives = request.archives.unwrap_or_else(|| Archives::from_word(&prefs.mc_12da));

        let current = self.tabs[i].current_path.clone();
        let Some(file) = request.file.clone().or_else(|| default_file(current.as_deref())) else {
            return fail(self, crate::t!("save the drawing first, or give the LandXML file (FILE \"<design.xml>\").").into_owned());
        };
        let xml_path = std::path::PathBuf::from(&file);
        let dxf_path = xml_path.with_extension("dxf");
        let design_name = Some(design_name_of(&xml_path)).filter(|n| !n.is_empty()).unwrap_or_else(|| self.tabs[i].tab_title.clone());

        let design = mc::Design { name: design_name, units, surfaces, lines };
        let (prepared, findings) = mc::prepare(&design);
        let decimals = 4;
        let xml = landxml::write(
            &prepared,
            &landxml::Options { date: today(), time: now(), version: env!("CARGO_PKG_VERSION").to_string(), decimals },
        );
        let options = dxf::Options {
            name_tag: names_on.then(|| tag.clone()),
            faces,
            decimals,
        };
        let drawing = dxf::write(&prepared, &options);
        // The 12da archives: separate, the lines as `<name>.12da` and the
        // surfaces as `<name> TIN.12da`; in one, both as `<name>.12da`.
        let mut files = vec![(xml_path.clone(), xml), (dxf_path.clone(), drawing)];
        let options = da12::Options { decimals };
        match archives {
            Archives::Off => {}
            Archives::Separate => {
                if da12::has_lines(&prepared) {
                    files.push((xml_path.with_extension("12da"), da12::write(&prepared, &options)));
                }
                if let Some(tins) = da12::write_tins(&prepared, &options) {
                    files.push((xml_path.with_file_name(format!("{} TIN.12da", safe(&design_name_of(&xml_path)))), tins));
                }
            }
            Archives::One => files.push((xml_path.with_extension("12da"), da12::write_one(&prepared, &options))),
        }
        for (path, text) in &files {
            if let Err(e) = std::fs::write(path, text) {
                return fail(self, crate::tf!("unable to save {}: {}", path.display(), e).into_owned());
            }
        }

        self.prefs.mc_string_names = names_on;
        self.prefs.mc_name_tag = tag;
        self.prefs.mc_faces = faces;
        self.prefs.mc_12da = archives.word().to_string();
        self.save_config();

        let faces_written: usize = prepared.surfaces.iter().map(|s| s.surface.faces.len()).sum();
        let breaklines: usize = prepared.surfaces.iter().map(|s| s.surface.breaklines.len()).sum();
        self.command_line.push_info(&crate::tf!(
            "{}: {} surface(s) ({} triangles, {} breaklines) and {} line(s) written.",
            NAME,
            prepared.surfaces.len(),
            faces_written,
            breaklines,
            prepared.lines.len()
        ));
        for (was, now) in &findings.renamed {
            let was = if was.trim().is_empty() { crate::t!("(no name)").into_owned() } else { was.clone() };
            self.command_line.push_info(&crate::tf!("{}: \"{}\" written as \"{}\" (names must be set and different).", NAME, was, now));
        }
        let counts = [
            (findings.flat_faces, crate::t!("flat triangle(s) left out (no plan area)").into_owned()),
            (findings.broken_faces, crate::t!("broken triangle(s) left out").into_owned()),
            (findings.bad_points, crate::t!("point(s) without a number left out").into_owned()),
            (findings.merged_points, crate::t!("repeated point(s) merged").into_owned()),
            (findings.unused_points, crate::t!("point(s) no triangle uses left out").into_owned()),
            (findings.open_edges, crate::t!("surface edge(s) that do not close").into_owned()),
        ];
        for (n, what) in counts {
            if n > 0 {
                self.command_line.push_info(&format!("{NAME}: {n} {what}."));
            }
        }
        if !findings.short_lines.is_empty() {
            self.command_line.push_info(&crate::tf!(
                "{}: left out, fewer than two points apart: {}",
                NAME,
                findings.short_lines.join(", ")
            ));
        }
        for (path, _) in &files {
            self.command_line.push_info(&crate::tf!("{}: saved {}", NAME, path.display()));
        }
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_mcexport,
});

inventory::submit!(crate::command::CommandRegistration { names: &["MCEXPORT"] });

#[cfg(test)]
#[path = "mc_export_tests.rs"]
mod tests;
