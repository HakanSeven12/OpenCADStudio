//! The rows of a surface's style in Properties: its contour intervals and
//! the parts (triangles, border, contours) it shows in plan, and a copy of
//! it for one surface. A style's change shows on every surface with the style.

use document::classes::civil as c3d;
use document::{EntityType, Handle};
use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::entities::civil as cv;

/// The most contour levels an interval may give a surface: a smaller one is
/// a slip of the keyboard that would keep the drawing busy for minutes.
const MOST_LEVELS: f64 = 5_000.0;

fn refusal(e: document::error::DxfError) -> String {
    match e {
        document::error::DxfError::Parse(message) => message,
        e => e.to_string(),
    }
}

fn surface_record(doc: &document::Document, h: Handle) -> Option<&document::classes::arch::ArchEntityData> {
    match doc.get_entity(h)? {
        EntityType::Extended(x) => match &x.data {
            document::entities::ExtendedEntityData::Arch(a) => Some(a),
            _ => None,
        },
        _ => None,
    }
}

fn surface_name(doc: &document::Document, h: Handle) -> String {
    surface_record(doc, h).and_then(|a| a.surface_name()).unwrap_or_default()
}

/// The drawing's surfaces with the style `style`.
fn surfaces_with(doc: &document::Document, style: Handle) -> Vec<Handle> {
    doc.entities().map(|e| e.common().handle).filter(|h| c3d::surface_style(doc, *h) == Some(style)).collect()
}

fn style_name(doc: &document::Document, style: Handle) -> String {
    cv::surface_style_choices(doc).into_iter().find(|s| s.1 == style).map(|s| s.0).unwrap_or_default()
}

/// The number of contours `minor` gives the surface `h`.
fn levels(doc: &document::Document, h: Handle, minor: f64) -> f64 {
    let Some(tin) = surface_record(doc, h).and_then(cv::surface_tin) else { return 0.0 };
    let (lo, hi) = tin.visible_triangles().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.z), hi.max(p.z)));
    if lo < hi { ((hi - lo) / minor).floor() } else { 0.0 }
}

/// The intervals `(minor, major)` the typed `value` gives a style that has
/// `old`. A new minor interval that does not divide the major one takes a
/// major of five minor ones; a major one is refused unless it is a whole
/// number of minor ones.
fn new_intervals(field: &str, value: f64, old: (f64, f64)) -> Option<(f64, f64)> {
    let whole = |minor: f64, major: f64| major / minor > 1.0 - 1e-9 && (major / minor - (major / minor).round()).abs() < 1e-6;
    if field == cv::SURFACE_MAJOR_INTERVAL {
        whole(old.0, value).then_some((old.0, value))
    } else {
        Some((value, if whole(value, old.1) { old.1 } else { value * 5.0 }))
    }
}

impl OpenCADStudio {
    /// The surfaces the Properties rows edit, with their styles.
    fn styled_surfaces(&self, i: usize) -> Vec<(Handle, Handle)> {
        let doc = &self.tabs[i].scene.session.document;
        self.property_target_handles(i).into_iter().filter_map(|h| Some((h, c3d::surface_style(doc, h)?))).collect()
    }

    fn surface_style_written(&mut self, i: usize) -> Task<Message> {
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        Task::none()
    }

    /// Gives each selected surface a copy of its style, which no other
    /// surface has.
    pub(in crate::app) fn copy_surface_styles(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let targets = self.styled_surfaces(i);
        if targets.is_empty() {
            return Task::none();
        }
        self.push_undo_snapshot(i, "PROPERTIES");
        for (surface, style) in targets {
            let doc = &mut self.tabs[i].scene.session.document;
            let of = surface_name(doc, surface);
            let base = format!("{} - {of}", style_name(doc, style));
            let taken = cv::surface_style_choices(doc);
            let free = |n: &String| !taken.iter().any(|s| s.0.eq_ignore_ascii_case(n));
            let name = std::iter::once(base.clone()).chain((2..).map(|k| format!("{base} ({k})"))).find(free).unwrap_or(base);
            let copied = c3d::duplicate_style(doc, style, &name, &super::parcels::user_name(), super::parcels::now_secs());
            match copied.and_then(|new| c3d::set_surface_style(doc, surface, new)) {
                Ok(_) => self.command_line.push_output(crate::tf!("Surface {} now has its own style {}.", of, name).as_ref()),
                Err(e) => self.command_line.push_error(&refusal(e)),
            }
        }
        self.surface_style_written(i)
    }

    /// The Triangles, Border and Contours rows: shown or hidden in the
    /// styles of the selected surfaces.
    pub(in crate::app) fn write_surface_style_part(&mut self, field: &'static str, on: bool) -> Task<Message> {
        let shown: Vec<(usize, bool)> = cv::surface_style_parts(field).iter().map(|p| (*p, on)).collect();
        self.edit_surface_styles(|_, style, doc| c3d::set_surface_style_shown(doc, style, &shown, &super::parcels::user_name(), super::parcels::now_secs()).map_err(refusal))
    }

    /// The Minor and Major contour interval rows.
    pub(in crate::app) fn commit_surface_interval(&mut self, field: &'static str) -> Task<Message> {
        let i = self.active_tab;
        self.tabs[i].properties.active_field = None;
        let Some(typed) = self.tabs[i].properties.edit_buf.remove(&crate::ui::properties::FieldKey::Geom(field)) else {
            return Task::none();
        };
        let value = crate::entities::common::parse_prop(&typed, crate::entities::common::PropKind::Length).filter(|v| v.is_finite() && *v > 0.0);
        let Some(value) = value else {
            self.command_line.push_error(&crate::t!("Enter a number."));
            self.refresh_properties();
            return Task::none();
        };
        self.edit_surface_styles(|surfaces, style, doc| {
            let old = cv::surface_style_intervals(doc, style).ok_or_else(String::new)?;
            let Some((minor, major)) = new_intervals(field, value, old) else {
                return Err(crate::tf!("The major contour interval is a whole number of minor intervals ({}).", crate::entities::common::format_length(old.0)).into_owned());
            };
            // ponytail: reads the triangles of every surface with the style;
            // keep their elevation range when drawings have many large ones.
            if minor < old.0 {
                if let Some((h, n)) = surfaces.iter().map(|h| (*h, levels(doc, *h, minor))).find(|l| l.1 > MOST_LEVELS) {
                    return Err(crate::tf!("That contour interval would draw {} contours on surface {}; choose a larger one.", n, surface_name(doc, h)).into_owned());
                }
            }
            c3d::set_surface_contour_intervals(doc, style, minor, major, &super::parcels::user_name(), super::parcels::now_secs()).map_err(refusal)
        })
    }

    /// Edits the style of each selected surface once, as one undo step, and
    /// says so when other surfaces have the style too.
    fn edit_surface_styles(&mut self, edit: impl Fn(&[Handle], Handle, &mut document::Document) -> Result<(), String>) -> Task<Message> {
        let i = self.active_tab;
        let mut styles: Vec<Handle> = self.styled_surfaces(i).into_iter().map(|s| s.1).collect();
        styles.sort_by_key(|h| h.value());
        styles.dedup();
        if styles.is_empty() {
            return Task::none();
        }
        let selected = self.property_target_handles(i);
        self.push_undo_snapshot(i, "PROPERTIES");
        let mut changed = false;
        for style in styles {
            let doc = &mut self.tabs[i].scene.session.document;
            let surfaces = surfaces_with(doc, style);
            match edit(&surfaces, style, doc) {
                Ok(()) => {
                    changed = true;
                    if surfaces.iter().any(|h| !selected.contains(h)) {
                        let name = style_name(doc, style);
                        self.command_line.push_output(crate::tf!("Style {} changed for {} surfaces.", name, surfaces.len()).as_ref());
                    }
                }
                // A style that keeps no intervals has nothing to change.
                Err(message) if message.is_empty() => {}
                Err(message) => self.command_line.push_error(&message),
            }
        }
        if !changed {
            self.refresh_properties();
            return Task::none();
        }
        self.surface_style_written(i)
    }
}
