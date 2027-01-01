//! LANDXMLIMPORT: the survey points, surfaces and alignments of a LandXML file.

use super::*;

/// The LANDXMLIMPORT reader: the file's `<CgPoint>` survey points and TIN
/// surfaces, or why the file cannot be read.
#[cfg(not(target_arch = "wasm32"))]
fn read_landxml_file(path: &str) -> Result<LandXmlData, String> {
    let xml = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    landxml_data(&xml)
}

/// What LANDXMLIMPORT places from the text of a LandXML file.
pub(in crate::app) fn landxml_data(xml: &str) -> Result<LandXmlData, String> {
    Ok(LandXmlData {
        points: parse_landxml_cgpoints(xml),
        surfaces: parse_landxml_surfaces(xml)?,
        alignments: landxml_alignments(xml),
    })
}

/// The file's alignments. A file that is not well-formed XML still gives
/// its points and surfaces, with a note about the alignments.
fn landxml_alignments(xml: &str) -> ocs_survey::landxml_read::Alignments {
    if !xml.contains("<Alignment") {
        return Default::default();
    }
    ocs_survey::landxml_read::read(xml).unwrap_or_else(|e| ocs_survey::landxml_read::Alignments {
        notes: vec![format!("the alignments could not be read: {e}")],
        ..Default::default()
    })
}

/// The `<tag …>body</tag>` elements of `xml` in order, as (attributes,
/// body); a self-closing element has an empty body. Tolerant text scan, no
/// XML dependency; an element of another name that starts with `tag`
/// (`<Pnts>` for `P`) is skipped.
fn xml_elements<'a>(xml: &'a str, tag: &str) -> impl Iterator<Item = (&'a str, &'a str)> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut rest = xml;
    std::iter::from_fn(move || loop {
        let after = &rest[rest.find(&open)? + open.len()..];
        if !after.starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/') {
            rest = after;
            continue;
        }
        let gt = after.find('>')?;
        let attrs = &after[..gt];
        if let Some(attrs) = attrs.strip_suffix('/') {
            rest = &after[gt + 1..];
            return Some((attrs, ""));
        }
        let body = &after[gt + 1..];
        let end = body.find(&close)?;
        rest = &body[end + close.len()..];
        return Some((attrs, &body[..end]));
    })
}

/// The value of attribute `name` in an element's attribute text.
fn xml_attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(at) = attrs[from..].find(name).map(|at| at + from) {
        from = at + name.len();
        if !attrs[..at].ends_with(char::is_whitespace) {
            continue;
        }
        let Some(value) = attrs[from..].trim_start().strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start();
        let quote = value.chars().next().filter(|q| *q == '"' || *q == '\'')?;
        let value = &value[1..];
        return value.find(quote).map(|end| &value[..end]);
    }
    None
}

fn xml_unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// The TIN surfaces of a LandXML file: each `<Surface>`'s
/// `<Definition surfType="TIN">` with its `<Pnts>` (`<P id>N E Z</P>`) and
/// `<Faces>` (`<F>id id id</F>`, `i="1"` for an invisible face), the
/// triangles kept as given. A face is turned counter-clockwise in plan; one
/// with no plan area is left out, as it covers nothing. A surface with no
/// faces (one holding only its source data) is skipped.
pub(in crate::app::commands) fn parse_landxml_surfaces(xml: &str) -> Result<Vec<LandXmlSurface>, String> {
    let mut out = Vec::new();
    for (attrs, body) in xml_elements(xml, "Surface") {
        let name = xml_unescape(xml_attr(attrs, "name").unwrap_or_default());
        for (definition, def) in xml_elements(body, "Definition") {
            if !xml_attr(definition, "surfType").is_some_and(|t| t.eq_ignore_ascii_case("TIN")) {
                continue;
            }
            let mut ids = std::collections::HashMap::new();
            let mut vertices: Vec<[f64; 3]> = Vec::new();
            for (p_attrs, p) in xml_elements(def, "P") {
                let nums: Vec<f64> = p
                    .split_whitespace()
                    .filter_map(|s| s.parse().ok())
                    .collect();
                if let (Some(id), [n, e, z, ..]) = (xml_attr(p_attrs, "id"), nums.as_slice()) {
                    ids.insert(id, vertices.len());
                    vertices.push([*e, *n, *z]);
                }
            }
            let mut triangles = Vec::new();
            let mut hidden = Vec::new();
            for (f_attrs, f) in xml_elements(def, "F") {
                let face: Option<Vec<usize>> = f
                    .split_whitespace()
                    .map(|id| ids.get(id).copied())
                    .collect();
                let Some(&[a, b, c]) = face.as_deref() else {
                    return Err(format!(
                        "surface \"{name}\": the face \"{}\" does not name three of its points",
                        f.trim()
                    ));
                };
                let (pa, pb, pc) = (vertices[a], vertices[b], vertices[c]);
                let cross = (pb[0] - pa[0]) * (pc[1] - pa[1]) - (pb[1] - pa[1]) * (pc[0] - pa[0]);
                let longest = [(pa, pb), (pb, pc), (pc, pa)]
                    .iter()
                    .map(|(p, q)| (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2))
                    .fold(0.0, f64::max);
                // The codec's degenerate-triangle bound: area <= 1e-12 x longest edge².
                if cross.abs() * 0.5 <= 1e-12 * longest {
                    continue;
                }
                triangles.push(if cross > 0.0 { [a, b, c] } else { [a, c, b] });
                hidden.push(xml_attr(f_attrs, "i") == Some("1"));
            }
            if !triangles.is_empty() {
                out.push(LandXmlSurface {
                    name: name.clone(),
                    vertices,
                    triangles,
                    hidden,
                });
            }
        }
    }
    Ok(out)
}

// Scan LandXML text for <CgPoint> survey points. Each element's text content is
// "northing easting elevation"; returned as [easting, northing, elevation] so it
// maps to a Point at (X=easting, Y=northing, Z=elevation). Tolerant manual scan
// (no XML dependency); handles the standard text-content form.
// (landxml cgpoint scan)
fn parse_landxml_cgpoints(xml: &str) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(open) = rest.find("<CgPoint") {
        let after = &rest[open + "<CgPoint".len()..];
        // Skip the container element "<CgPoints>".
        if !matches!(
            after.chars().next(),
            Some(' ') | Some('>') | Some('\t') | Some('\n') | Some('\r')
        ) {
            rest = after;
            continue;
        }
        let Some(gt) = after.find('>') else { break };
        let body = &after[gt + 1..];
        let Some(close) = body.find("</CgPoint>") else {
            break;
        };
        let text = &body[..close];
        let nums: Vec<f64> = text
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect();
        if nums.len() >= 3 {
            out.push([nums[1], nums[0], nums[2]]);
        }
        rest = &body[close + "</CgPoint>".len()..];
    }
    out
}

pub(super) fn start_landxmlimport_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let path = cmd.trim_start_matches("LANDXMLIMPORT").trim().trim_matches('"');
    if path.is_empty() {
        app.command_line.push_error(
            crate::t!(
                "Usage: LANDXMLIMPORT <path-to-.xml>  (imports CgPoint survey points)"
            )
            .as_ref(),
        );
        return Some(Task::none());
    }
    // Web: nothing is behind a typed path; the file is picked in the browser.
    #[cfg(target_arch = "wasm32")]
    {
        app.command_line.push_info(
            crate::t!("The browser cannot open a typed path; pick the file instead.").as_ref(),
        );
        return Some(pick_landxml(app, i));
    }
    #[cfg(not(target_arch = "wasm32"))]
    Some(app.read_landxml(i, path))
}

impl OpenCADStudio {
    /// LANDXMLIMPORT: reads and parses the file off the UI thread; the
    /// points and surfaces are placed when the read ends
    /// ([`Self::finish_landxml_import`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn read_landxml(&mut self, i: usize, path: &str) -> Task<Message> {
        self.read_landxml_with(i, path, read_landxml_file)
    }

    /// [`Self::read_landxml`] with the reader given, so a test can give one
    /// that panics.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn read_landxml_with(
        &mut self,
        i: usize,
        path: &str,
        reader: fn(&str) -> Result<LandXmlData, String>,
    ) -> Task<Message> {
        let tab_id = self.tabs[i].id;
        let generation = self.tabs[i].document_generation;
        let path = path.to_string();
        let worker_path = path.clone();
        self.command_line.push_info(&format!("Reading {path}…"));
        crate::app::update::background_task(
            "LANDXMLIMPORT",
            move || reader(&worker_path),
            move |result| {
                Message::FileImport(FileImportMsg::LandXmlImportFinished(
                    tab_id, generation, path, result,
                ))
            },
        )
    }

    /// Places the points and TIN surfaces of a finished LANDXMLIMPORT read,
    /// as one undo step. A surface keeps the file's triangles as they are;
    /// one the codec refuses is reported and skipped. A result for a drawing
    /// that was closed, replaced or cleared is dropped.
    pub(in crate::app) fn finish_landxml_import(
        &mut self,
        tab_id: u64,
        generation: u64,
        path: &str,
        result: Result<LandXmlData, String>,
    ) {
        let Some(i) = self.import_target(tab_id, generation) else {
            return;
        };
        let data = match result {
            Ok(data) => data,
            Err(e) => {
                self.command_line
                    .push_error(crate::tf!("LANDXMLIMPORT: cannot read \"{path}\": {e}").as_ref());
                return;
            }
        };
        for (what, n) in &data.alignments.skipped {
            self.command_line.push_info(&crate::tf!("LANDXMLIMPORT: left out: {} x {}", n, what));
        }
        for note in &data.alignments.notes {
            self.command_line.push_info(&format!("LANDXMLIMPORT: {note}"));
        }
        if data.points.is_empty() && data.surfaces.is_empty() && data.alignments.alignments.is_empty() {
            self.command_line.push_info(
                crate::t!("LANDXMLIMPORT: no survey points or TIN surfaces found.").as_ref(),
            );
            return;
        }
        self.push_undo_snapshot(i, "LANDXMLIMPORT");
        for [x, y, z] in &data.points {
            let mut p = document::entities::Point::new();
            p.location = document::types::Vector3::new(*x, *y, *z);
            self.tabs[i]
                .scene
                .add_entity_clone(document::EntityType::Point(p));
        }
        let layer = self.tabs[i].active_layer.clone();
        let mut taken: Vec<String> =
            super::surfaces::surfaces(&self.tabs[i].scene.session.document)
                .into_iter()
                .map(|s| s.0)
                .collect();
        let mut changes = Vec::new();
        for s in &data.surfaces {
            let base = if s.name.is_empty() {
                "Surface"
            } else {
                s.name.as_str()
            };
            let name = match taken.iter().any(|t| t == base) {
                true => super::surfaces::numbered(base, &taken),
                false => base.to_string(),
            };
            let vertices: Vec<document::types::Vector3> = s
                .vertices
                .iter()
                .map(|[x, y, z]| document::types::Vector3::new(*x, *y, *z))
                .collect();
            match document::classes::aec::civil::add_tin_surface_from_triangles(
                &mut self.tabs[i].scene.session.document,
                &name,
                &vertices,
                &s.triangles,
                &s.hidden,
                Some(layer.as_str()),
            ) {
                Ok(h) => {
                    changes.push((h, crate::scene::ChangeKind::Added));
                    taken.push(name);
                }
                Err(e) => {
                    let e = match e {
                        document::error::DxfError::Parse(message) => message,
                        e => e.to_string(),
                    };
                    self.command_line.push_error(
                        crate::tf!(
                            "LANDXMLIMPORT: surface \"{}\" was not imported: {}",
                            name,
                            e
                        )
                        .as_ref(),
                    );
                }
            }
        }
        let surface_count = changes.len();
        let mut errors = Vec::new();
        let doc = &mut self.tabs[i].scene.session.document;
        let made = super::alignment_import::add_all(doc, &data.alignments.alignments, |_| layer.clone(), &mut errors);
        changes.extend(made.handles.iter().map(|h| (*h, crate::scene::ChangeKind::Added)));
        // One alignment that could not be made is a warning on an import
        // that worked; the command fails only when nothing came in.
        for e in &errors {
            if changes.is_empty() {
                self.command_line.push_error(&format!("LANDXMLIMPORT: {e}"));
            } else {
                self.command_line.push_info(&format!("LANDXMLIMPORT: warning: {e}"));
            }
        }
        if made.alignments > 0 {
            self.command_line.push_output(crate::tf!("LANDXMLIMPORT: {} alignment(s), {} profile(s).", made.alignments, made.profiles).as_ref());
        }
        if !changes.is_empty() {
            self.tabs[i].scene.bump_entities(&changes);
        }
        self.tabs[i].dirty = true;
        let message = match surface_count {
            0 => crate::tf!(
                "LANDXMLIMPORT: imported {} survey point(s). Use ZOOM EXTENTS to view.",
                data.points.len()
            ),
            n => crate::tf!(
                "LANDXMLIMPORT: imported {} survey point(s) and {} surface(s). Use ZOOM EXTENTS to view.",
                data.points.len(),
                n
            ),
        };
        self.command_line.push_output(message.as_ref());
    }
}

/// Web LANDXMLIMPORT: the browser's file picker instead of a typed path.
#[cfg(target_arch = "wasm32")]
fn pick_landxml(app: &mut OpenCADStudio, i: usize) -> Task<Message> {
    let tab_id = app.tabs[i].id;
    let generation = app.tabs[i].document_generation;
    Task::perform(crate::io::pick_landxml_web(), move |picked| {
        Message::FileImport(FileImportMsg::LandXmlPicked(tab_id, generation, picked))
    })
}

#[cfg(target_arch = "wasm32")]
pub(super) fn start_landxmlimport_web(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let picked = pick_landxml(app, i);
    Some(Task::batch([picked, app.finish_dispatch(command_text)]))
}

#[cfg(test)]
mod landxml_read_tests {
    use crate::app::OpenCADStudio;

    fn new_app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    /// A LandXML file with two survey points, written under `name`.
    fn survey_file(name: &str) -> String {
        let path =
            std::env::temp_dir().join(format!("ocs-landxml-{name}-{}.xml", std::process::id()));
        std::fs::write(
            &path,
            "<LandXML><CgPoints>\
             <CgPoint name=\"1\">100 200 3</CgPoint>\
             <CgPoint name=\"2\">110 210 4</CgPoint>\
             </CgPoints></LandXML>",
        )
        .expect("write the survey file");
        path.to_string_lossy().into_owned()
    }

    fn points(app: &OpenCADStudio, i: usize) -> Vec<[f64; 3]> {
        app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Point(p) => Some([p.location.x, p.location.y, p.location.z]),
                _ => None,
            })
            .collect()
    }

    fn last_line(app: &OpenCADStudio) -> String {
        app.command_line
            .history
            .last()
            .map(|entry| entry.text.clone())
            .unwrap_or_default()
    }

    /// The command places nothing itself: the points come when the read
    /// ends, as one undo step.
    #[test]
    fn the_points_are_placed_only_when_the_read_ends() {
        let mut app = new_app();
        let i = app.active_tab;
        let path = survey_file("placed");
        app.finish_all_pending_history();
        let undo = app.tabs[i].history.undo_stack.len();
        let task = app.dispatch_command(&format!("LANDXMLIMPORT {path}"));
        assert!(points(&app, i).is_empty(), "nothing during the read");
        assert_eq!(last_line(&app), format!("ⓘ Reading {path}…"));
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(
            points(&app, i),
            vec![[200.0, 100.0, 3.0], [210.0, 110.0, 4.0]]
        );
        app.finish_all_pending_history();
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo + 1);
        let _ = std::fs::remove_file(path);
    }

    /// A file that cannot be read gives the error when the read ends.
    #[test]
    fn a_missing_file_is_an_error() {
        let mut app = new_app();
        let i = app.active_tab;
        let task = app.dispatch_command("LANDXMLIMPORT /no/such/survey.xml");
        app.drive_headless_task(task).expect("the read task");
        assert!(points(&app, i).is_empty());
        assert!(app
            .command_line
            .last_error
            .as_deref()
            .is_some_and(|e| e.starts_with("LANDXMLIMPORT: cannot read \"/no/such/survey.xml\"")));
    }

    /// A reader that panics gives an error, and nothing is placed.
    #[test]
    fn a_reader_panic_is_an_error() {
        let mut app = new_app();
        let i = app.active_tab;
        let task = app.read_landxml_with(i, "panics.xml", |_| panic!("a reader bug"));
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("LANDXMLIMPORT failed: a reader bug")
        );
        assert!(points(&app, i).is_empty());
    }

    /// A result for a drawing that was replaced during the read is
    /// dropped.
    #[test]
    fn a_read_for_a_replaced_drawing_is_dropped() {
        let mut app = new_app();
        let i = app.active_tab;
        let path = survey_file("replaced");
        let task = app.read_landxml(i, &path);
        app.tabs[i].document_generation += 1;
        app.drive_headless_task(task).expect("the read task");
        assert!(points(&app, i).is_empty());
        assert!(app
            .command_line
            .history
            .iter()
            .any(|entry| entry.text.contains("was replaced or cleared")));
        let _ = std::fs::remove_file(path);
    }
}
