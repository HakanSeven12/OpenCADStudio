//! What MASSPROP writes about a flat section, and its report kept in a file or
//! a table.

use crate::app::{Message, OpenCADStudio};
use crate::command::{CadCommand, WorkingPlane};
use crate::ui::messages::FileImportMsg;
use document::EntityType;
use glam::DVec3;
use iced::Task;
use ocs_geom::geom2d::{Section, Transform};

/// The last MASSPROP report: its lines as shown, and one `property | value` row
/// for each value in them.
#[derive(Clone, Debug, Default)]
pub(in crate::app) struct MassPropReport {
    lines: Vec<String>,
    rows: Vec<[String; 2]>,
}

impl MassPropReport {
    /// The line that opens an object: its name, then its values.
    pub(super) fn object(&mut self, text: &str) {
        let (name, values) = named_values(text);
        self.rows.push([name, String::new()]);
        self.rows.extend(values);
        self.lines.push(text.to_owned());
    }

    /// A line of values under one name, such as the moments about X and Y.
    pub(super) fn values(&mut self, text: &str) {
        let (name, values) = named_values(text);
        self.rows.extend(
            values.into_iter().map(|[axis, value]| [format!("{name} {axis}"), value]),
        );
        self.lines.push(text.to_owned());
    }

    pub(super) fn lines(&self) -> &[String] {
        &self.lines
    }

    fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

/// `Name  Key=value  Key=value` taken apart. The parts stand two spaces apart;
/// a translation with single ones is parted at each word holding an `=`.
fn named_values(text: &str) -> (String, Vec<[String; 2]>) {
    let mut parts: Vec<String> = Vec::new();
    if text.contains("  ") {
        parts.extend(text.split("  ").map(|part| part.trim().to_owned()));
    } else {
        for word in text.split_whitespace() {
            // `Key =value`: the key is the word before.
            let key = word.starts_with('=').then(|| {
                let part = parts.last_mut()?;
                let at = part.rfind(' ').map_or(0, |space| space + 1);
                let key = part.split_off(at);
                part.truncate(at.saturating_sub(1));
                Some(key)
            });
            if let Some(Some(key)) = key {
                parts.push(key + word);
                continue;
            }
            match parts.last_mut() {
                Some(part) if !word.contains('=') => {
                    part.push(' ');
                    part.push_str(word);
                }
                _ => parts.push(word.to_owned()),
            }
        }
    }
    let mut name = String::new();
    let mut values = Vec::new();
    for part in parts {
        match part.split_once('=') {
            Some((key, value)) => values.push([key.to_owned(), value.to_owned()]),
            None => name = part,
        }
    }
    (name, values)
}

/// The flat area `entity` encloses, in the XY plane of `plane` (the current
/// UCS). `None` for an open curve and for one that crosses itself, which bound
/// no section. The caller has checked that it lies in that plane; `area` is
/// what AREA gives for it.
pub(super) fn section_of(entity: &EntityType, plane: WorkingPlane, area: f64) -> Option<Section> {
    let (profile, loops, true) = crate::entities::profile::profile_geometry(entity)? else {
        return None;
    };
    let direction = |axis: [f64; 3]| {
        let axis = DVec3::from_array(axis);
        [axis.dot(plane.x), axis.dot(plane.y)]
    };
    let origin = plane.to_local(DVec3::from_array(profile.origin));
    let frame = Transform {
        x_axis: direction(profile.x_axis).into(),
        y_axis: direction(profile.y_axis).into(),
        origin: [origin.x, origin.y].into(),
    };
    let loops = loops
        .iter()
        .map(|pieces| pieces.iter().map(|curve| curve.transformed(&frame)).collect())
        .collect::<Option<Vec<Vec<_>>>>()?;
    let section = Section::of_loops(&loops)?;
    // Another area means that the outline crosses itself.
    ((section.area - area).abs() <= 1e-4 * area.abs()).then_some(section)
}

/// The lines about a section's inertia, in the drawing's units.
pub(super) fn section_lines(section: &Section) -> Vec<String> {
    use crate::entities::prompt_values::length;
    let (low, high) = section.bounds;
    let [ix, iy] = section.moments().map(measure);
    let [rx, ry] = section.radii_of_gyration().map(length);
    let [i, j] = section.principal_moments();
    let [cx, cy] = section.central_moments.map(measure);
    let [wx, wy] = section.section_moduli().map(measure);
    // A direction has no unit: four places in any drawing.
    let axis = |[x, y]: [f64; 2]| format!("[{:.4} {:.4}]", settled(x, 1.0), settled(y, 1.0));
    let product = |value: f64, [ix, iy]: [f64; 2]| measure(settled(value, ix + iy));
    vec![
        crate::tf!(
            "Bounding box  X={} to {}  Y={} to {}",
            length(low[0]),
            length(high[0]),
            length(low[1]),
            length(high[1]),
        )
        .to_string(),
        crate::tf!("Moments of inertia  X={}  Y={}", ix, iy).to_string(),
        crate::tf!("Product of inertia  XY={}", product(section.product(), section.moments())).to_string(),
        crate::tf!("Radii of gyration  X={}  Y={}", rx, ry).to_string(),
        crate::tf!(
            "Principal moments about centroid  I={} along {}  J={} along {}",
            measure(i.moment),
            axis(i.direction),
            measure(j.moment),
            axis(j.direction),
        )
        .to_string(),
        crate::tf!(
            "Moments about centroid  X={}  Y={}  XY={}",
            cx,
            cy,
            product(section.central_product, section.central_moments),
        )
        .to_string(),
        crate::tf!("Section modulus  X={}  Y={}", wx, wy).to_string(),
    ]
}

/// A moment or a modulus at the drawing's LUPREC, as the area is written. A
/// value those places would leave under four figures takes the places it needs:
/// a section drawn in metres has moments of a few hundred-thousandths.
fn measure(value: f64) -> String {
    let context = crate::entities::common::unit_context();
    let places = if value == 0.0 { 0 } else { 3 - value.abs().log10().floor() as i32 };
    if context.lunits == 1 || places <= i32::from(context.luprec) || value.abs() >= 1.0 {
        crate::entities::prompt_values::area_value(value)
    } else {
        format!("{value:.*}", places.min(15) as usize)
    }
}

/// `value` with rounding noise, next to `scale`, taken for the zero it is.
fn settled(value: f64, scale: f64) -> f64 {
    if value.abs() < 1e-10 * scale { 0.0 } else { value }
}

impl OpenCADStudio {
    /// Keeps `report` and asks what to do with it.
    pub(super) fn offer_massprop_output(&mut self, i: usize, report: MassPropReport) {
        if report.is_empty() {
            return;
        }
        self.pending.massprop_report = report;
        let command = crate::modules::draw::inquiry::massprop::MassPropOutputCommand::default();
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
    }

    fn save_massprop_report(&mut self, i: usize) -> Task<Message> {
        let mut text = self.pending.massprop_report.lines.join("\r\n");
        text.push_str("\r\n");
        let name = self.tabs[i]
            .current_path
            .as_ref()
            .and_then(|path| path.file_stem())
            .map_or_else(|| "massprop.mpr".into(), |stem| format!("{}.mpr", stem.to_string_lossy()));
        Task::perform(
            async move {
                let path = crate::sys::file_dialog()
                    .set_title("MASSPROP")
                    .set_file_name(&name)
                    .add_filter("MPR", &["mpr"])
                    .add_filter(crate::t!("Text").as_ref(), &["txt"])
                    .add_filter(crate::t!("All Files").as_ref(), &["*"])
                    .save_file()
                    .await
                    .map(|handle| crate::sys::handle_path(&handle));
                (text, path)
            },
            |(text, path)| Message::FileImport(FileImportMsg::MassPropSave(text, path)),
        )
    }

    pub(in crate::app) fn on_massprop_save(&mut self, text: String, path: std::path::PathBuf) {
        let fname = path
            .file_name()
            .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
            .into_owned();
        #[cfg(target_arch = "wasm32")]
        let written: Result<(), String> = {
            crate::sys::download_bytes(&fname, text.as_bytes());
            Ok(())
        };
        #[cfg(not(target_arch = "wasm32"))]
        let written = std::fs::write(&path, text.as_bytes()).map_err(|e| e.to_string());
        match written {
            Ok(()) => self
                .command_line
                .push_output(crate::tf!("MASSPROP: report written to \"{fname}\".").as_ref()),
            Err(e) => self
                .command_line
                .push_error(crate::tf!("MASSPROP: write failed: {e}").as_ref()),
        }
    }

    /// A `Property | Value` table of the report at `point`.
    fn place_massprop_table(&mut self, i: usize, point: [f64; 3]) {
        let rows = std::mem::take(&mut self.pending.massprop_report.rows);
        let doc = &self.tabs[i].scene.session.document;
        // Wide enough for the longest text: a line that wraps would run into
        // the row below it.
        let width = |column: usize| {
            let longest = rows.iter().map(|row| row[column].chars().count()).max().unwrap_or(0);
            (longest as f64 * 0.15 + 0.36).max(2.16)
        };
        let mut table = crate::app::annotation_data::styled_grid_table(
            doc,
            point,
            rows.len(),
            &[width(0), width(1)],
        );
        table.set_cell_text(0, 0, crate::t!("Property").as_ref());
        table.set_cell_text(0, 1, crate::t!("Value").as_ref());
        for (r, [property, value]) in rows.iter().enumerate() {
            table.set_cell_text(r + 1, 0, property);
            table.set_cell_text(r + 1, 1, value);
        }
        crate::app::annotation_data::finish_grid_cells(&mut table);
        self.push_undo_snapshot(i, "MASSPROP");
        let handle = self.commit_entity_handle(EntityType::Table(Box::new(table)));
        self.pending.massprop_report.rows = rows;
        let Some(handle) = handle else {
            return;
        };
        self.tabs[i].scene.session.document.build_table_block(handle, Vec::new());
        self.tabs[i]
            .scene
            .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
        self.tabs[i].dirty = true;
    }
}

/// `MASSPROP FILE` and `MASSPROP TABLE x,y,z`: the last report, kept.
fn start_massprop_output(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let mut words = command_text.split_whitespace().skip(1);
    let option = words.next()?.trim_start_matches('_').to_ascii_uppercase();
    if app.pending.massprop_report.is_empty() {
        app.command_line
            .push_error(crate::t!("MASSPROP: there is no report yet. Select objects first.").as_ref());
        return Some(Task::none());
    }
    match (option.as_str(), words.next()) {
        ("FILE", None) => Some(app.save_massprop_report(i)),
        ("TABLE", Some(point)) => {
            let point: Vec<f64> = point.split(',').filter_map(|v| v.parse().ok()).collect();
            let &[x, y, z] = point.as_slice() else {
                return None;
            };
            app.place_massprop_table(i, [x, y, z]);
            Some(app.finish_dispatch(command_text))
        }
        _ => None,
    }
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "MASSPROP ",
    start: start_massprop_output,
});

#[cfg(test)]
mod tests {
    use super::named_values;

    /// Translations part the values with two spaces, one, or one before `=`.
    #[test]
    fn a_report_line_comes_apart_in_every_spacing() {
        for text in [
            "Total (2)  Area=3'-1 1/2\"  Centroid=(1,2)",
            "Total (2) Area=3'-1 1/2\" Centroid=(1,2)",
            "Total (2) Area =3'-1 1/2\" Centroid =(1,2)",
        ] {
            let (name, values) = named_values(text);
            assert_eq!(name, "Total (2)", "{text}");
            assert_eq!(
                values,
                [["Area", "3'-1 1/2\""], ["Centroid", "(1,2)"]].map(|row| row.map(String::from)),
                "{text}"
            );
        }
    }
}
