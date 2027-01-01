//! IFC models as the source of drawing views.
//!
//! The definition is the one every drawing view has ([`ViewSpec`]), with an [`IfcSource`] in
//! place of solid handles: placement, scale, labels, cutting lines, VIEWPROJ, VIEWSECTION,
//! VIEWDETAIL and VIEWUPDATE are shared. The lines come from the IFC projection, not from the
//! solid modeller, and each keeps the elements it belongs to.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use super::*;
use crate::ifc_plan::drawing_view::{source_hash, ModelView, Sight};
use crate::ifc_plan::layers::LayerMode;
use crate::ifc_plan::{self, preview::Vertical, PlanModel};

/// The IFC file a view shows, and how. The view's model points are the file's own
/// coordinates in drawing units.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct IfcSource {
    /// As stored in the drawing: relative to it where that is possible.
    pub path: String,
    /// Drawing units per metre.
    pub unit: f64,
    /// Paper units per metre of the sheet.
    pub paper: f64,
    /// How far the view reaches behind its plane, in metres; `None` for everything.
    pub depth: Option<f64>,
    pub layers: LayerMode,
    /// Fill the closed cut outlines of a section.
    pub hatch: bool,
    /// The model's box when the view was placed, for the previews of the commands.
    pub bounds: [DVec3; 2],
}

/// Before the kind of an IFC view: a version that does not know IFC views then sees a plain
/// block reference, and does not draw it again from the solids of the drawing.
pub(super) const KIND_PREFIX: &str = "IFC-";

impl IfcSource {
    pub(super) fn new() -> Self {
        Self {
            path: String::new(),
            unit: 1000.0,
            paper: 1000.0,
            depth: None,
            layers: LayerMode::Standard,
            hatch: false,
            bounds: [DVec3::ZERO; 2],
        }
    }

    pub(super) fn write(&self, push: &mut dyn FnMut(&str, String)) {
        let v = |p: DVec3| format!("{:.17e},{:.17e},{:.17e}", p.x, p.y, p.z);
        // A path of any length, in pieces that fit an XDATA string.
        let mut rest = self.path.as_str();
        while !rest.is_empty() {
            let (piece, tail) = rest.split_at(rest.floor_char_boundary(200));
            push("IFCPATH", piece.to_string());
            rest = tail;
        }
        push("IFCUNIT", format!("{:.17e}", self.unit));
        push("IFCPAPER", format!("{:.17e}", self.paper));
        if let Some(depth) = self.depth {
            push("IFCDEPTH", format!("{depth:.17e}"));
        }
        let layers = match self.layers {
            LayerMode::Object | LayerMode::LegacyObject => "TYPE",
            LayerMode::Current => "CURRENT",
            LayerMode::Standard | LayerMode::LegacyStandard => "ROLE",
        };
        push("IFCLAYERS", layers.into());
        push("IFCFILL", u8::from(self.hatch).to_string());
        push("IFCMIN", v(self.bounds[0]));
        push("IFCMAX", v(self.bounds[1]));
    }

    /// Take over one stored value; `None` for one that is not valid.
    pub(super) fn read(
        &mut self,
        key: &str,
        value: &str,
        vec: &dyn Fn(&str) -> Option<DVec3>,
    ) -> Option<()> {
        let length = |text: &str| {
            let value = text.parse::<f64>().ok()?;
            (value.is_finite() && value > 0.0).then_some(value)
        };
        match key {
            "IFCPATH" => self.path.push_str(value),
            "IFCUNIT" => self.unit = length(value)?,
            "IFCPAPER" => self.paper = length(value)?,
            "IFCDEPTH" => self.depth = Some(length(value)?),
            "IFCLAYERS" => {
                self.layers = match value {
                    "TYPE" => LayerMode::Object,
                    "CURRENT" => LayerMode::Current,
                    _ => LayerMode::Standard,
                }
            }
            "IFCFILL" => self.hatch = value == "1",
            "IFCMIN" => self.bounds[0] = vec(value)?,
            "IFCMAX" => self.bounds[1] = vec(value)?,
            _ => {}
        }
        Some(())
    }

    pub(super) fn corners(&self) -> Vec<DVec3> {
        let [lo, hi] = self.bounds;
        (0..8)
            .map(|k| {
                DVec3::new(
                    if k & 1 == 0 { lo.x } else { hi.x },
                    if k & 2 == 0 { lo.y } else { hi.y },
                    if k & 4 == 0 { lo.z } else { hi.z },
                )
            })
            .collect()
    }

    /// The source of a view projected from or cut through one of this source: it reaches
    /// through the whole model.
    pub(super) fn whole(&self) -> Self {
        Self {
            depth: None,
            ..self.clone()
        }
    }
}

/// The model read last, while the import dialog or an update still holds it: the view placed
/// from the dialog does not read a large file a second time. Known by the hash of its file, so
/// drawings can share it.
static LAST_MODEL: Mutex<Weak<PlanModel>> = Mutex::new(Weak::new());

fn remember_model(model: &Arc<PlanModel>) {
    if let Ok(mut last) = LAST_MODEL.lock() {
        *last = Arc::downgrade(model);
    }
}

/// An IFC file to draw views from, read when it is needed and once for all its views.
pub(super) struct IfcFile {
    raw: String,
    base: PathBuf,
    bytes: OnceLock<Result<Vec<u8>, String>>,
    model: OnceLock<Result<Arc<PlanModel>, String>>,
}

/// The lines of a view, and their extents where there are any.
pub type DrawnLines = (Vec<EntityType>, Option<(DVec2, DVec2)>);

impl IfcFile {
    pub fn new(raw: &str, base: &Path) -> Self {
        Self {
            raw: raw.to_string(),
            base: base.to_path_buf(),
            bytes: OnceLock::new(),
            model: OnceLock::new(),
        }
    }

    pub fn is(&self, source: &IfcSource) -> bool {
        self.raw == source.path
    }

    fn bytes(&self) -> Result<&[u8], String> {
        self.bytes
            .get_or_init(|| {
                crate::io::xref::resolve_path(&self.raw, &self.base)
                    .and_then(|path| std::fs::read(path).ok())
                    .ok_or_else(|| crate::tr!("ifc2plan", "file-missing", name = self.raw.as_str()))
            })
            .as_ref()
            .map(Vec::as_slice)
            .map_err(String::clone)
    }

    /// Equal for the same file, different once it changes. The model is not read for it.
    pub fn fingerprint(&self) -> Result<u64, String> {
        let hash = source_hash(self.bytes()?);
        Ok(u64::from_str_radix(&hash[..16], 16).unwrap_or(0))
    }

    fn model(&self) -> Result<&PlanModel, String> {
        let bytes = self.bytes()?;
        self.model
            .get_or_init(|| {
                let last = LAST_MODEL.lock().ok().and_then(|last| last.upgrade());
                if let Some(model) = last.filter(|m| m.source_revision() == source_hash(bytes)) {
                    return Ok(model);
                }
                let model = Arc::new(ifc_plan::load_model(bytes)?);
                remember_model(&model);
                Ok(model)
            })
            .as_ref()
            .map(|model| &**model)
            .map_err(String::clone)
    }

    /// The lines of `spec` on paper, around its insertion point, with a section's fills
    /// beneath them, and their extents.
    pub fn draw(
        &self,
        source: &IfcSource,
        spec: &ViewSpec,
        cancel: &(dyn Fn() -> bool + Sync),
    ) -> Result<DrawnLines, String> {
        let d = spec.frame.d;
        let sight = if d.z.abs() < 1e-9 {
            Sight::Upright([d.y, -d.x])
        } else if d.z < -1.0 + 1e-9 {
            Sight::Down
        } else {
            return Err(crate::tr!("ifc2plan", "view-sight"));
        };
        let model = self.model()?;
        if cancel() {
            return Err(crate::t!("the view could not be worked out").into_owned());
        }
        let section = spec.kind == ViewKind::Section;
        let plan = model.view_lines(
            ifc_plan::source_basename(&self.raw.replace('\\', "/")),
            &ModelView {
                sight,
                cut: section.then(|| (spec.cut_origin / source.unit).to_array()),
                depth: source.depth,
            },
        )?;
        let window = (spec.kind == ViewKind::Detail).then(|| detail_circle(spec));
        let mut extents = None;
        let mut lines = Vec::with_capacity(plan.entities.len());
        for mut entity in plan.entities {
            let EntityType::Line(line) = &mut entity else {
                continue;
            };
            let paper = |p: Vector3| {
                let world = DVec3::new(p.x, p.y, p.z) * (source.unit / 1000.0);
                spec.frame.paper(world, spec.anchor, spec.scale)
            };
            let (mut a, mut b) = (paper(line.start), paper(line.end));
            if let Some((centre, radius)) = window {
                let whole = r::Curve::Line {
                    start: [a.x, a.y, 0.0],
                    end: [b.x, b.y, 0.0],
                };
                let inside = inside_circle(&whole, [0.0, 1.0], centre, radius);
                let Some([from, to]) = inside.first().copied() else {
                    continue;
                };
                (a, b) = (a.lerp(b, from), a.lerp(b, to));
            }
            grow(&mut extents, a);
            grow(&mut extents, b);
            line.start = Vector3::new(a.x, a.y, 0.0);
            line.end = Vector3::new(b.x, b.y, 0.0);
            lines.push(entity);
        }
        if section && source.hatch {
            // Ends that lie within 0.05 mm of the model meet.
            let weld = 0.05 / 1000.0 * source.unit * spec.scale;
            let mut filled = ifc_plan::hatch::cut_hatches(&lines, weld);
            filled.append(&mut lines);
            lines = filled;
        }
        Ok((lines, extents))
    }
}

/// Put the lines of an IFC view on the layers its definition names, adding those that are
/// missing. Labels and circles stay on the drawing views' own layers.
pub(super) fn set_layers(
    doc: &mut document::Document,
    source: &IfcSource,
    contents: Vec<EntityType>,
) -> Result<Vec<EntityType>, String> {
    let (mut lines, others): (Vec<_>, Vec<_>) = contents
        .into_iter()
        .partition(|e| ifc_plan::source::read(e.common()).is_some());
    ifc_plan::xref::register_app(doc, ifc_plan::source::APPLICATION);
    source.layers.apply(doc, &mut lines, "0")?;
    lines.extend(others);
    Ok(lines)
}

/// Let the lines that show the same edges as before keep their handles, so that dimensions on
/// the view follow them. Lines are compared by layer, elements and direction: where a view
/// shows as many of one kind as before they correspond in order, otherwise only those that
/// did not move do. The others are new, and a dimension on a line that is gone keeps its value.
pub(super) fn keep_handles(doc: &document::Document, block: &str, contents: &mut [EntityType]) {
    use std::collections::HashMap;
    type Key = (String, Vec<String>, i64);
    struct Edge {
        at: usize,
        ends: [DVec2; 2],
        /// Across and along its direction: the order of parallel edges.
        place: [i64; 2],
    }
    fn edge(entity: &EntityType, at: usize) -> Option<(Key, Edge)> {
        let EntityType::Line(line) = entity else {
            return None;
        };
        let mut elements: Vec<String> = ifc_plan::source::read(&line.common)?
            .elements
            .iter()
            .map(|e| match e.global_id {
                "" => format!("#{}", e.step_id),
                id => id.to_string(),
            })
            .collect();
        elements.sort_unstable();
        let ends = [line.start, line.end].map(|p| DVec2::new(p.x, p.y));
        let mut along = (ends[1] - ends[0]).try_normalize()?;
        if along.x < -1e-6 || (along.x.abs() <= 1e-6 && along.y < 0.0) {
            along = -along;
        }
        let middle = (ends[0] + ends[1]) * 0.5;
        let round = |v: f64| (v * 1e4).round() as i64;
        Some((
            (
                line.common.layer.clone(),
                elements,
                round(along.y.atan2(along.x)),
            ),
            Edge {
                at,
                ends,
                place: [round(middle.dot(along.perp())), round(middle.dot(along))],
            },
        ))
    }
    let old: Vec<&EntityType> = doc.entities_in_block(block).collect();
    let mut before: HashMap<Key, Vec<Edge>> = HashMap::new();
    for (at, entity) in old.iter().enumerate() {
        if let Some((key, edge)) = edge(entity, at) {
            before.entry(key).or_default().push(edge);
        }
    }
    let mut now: HashMap<Key, Vec<Edge>> = HashMap::new();
    for (at, entity) in contents.iter().enumerate() {
        if let Some((key, edge)) = edge(entity, at) {
            now.entry(key).or_default().push(edge);
        }
    }
    let mut pairs = Vec::new();
    for (key, mut news) in now {
        let Some(mut olds) = before.remove(&key) else {
            continue;
        };
        if olds.len() == news.len() {
            olds.sort_by_key(|e| e.place);
            news.sort_by_key(|e| e.place);
            pairs.extend(olds.into_iter().zip(news));
        } else {
            let place = |e: &Edge| (e.place, (e.ends[0].distance(e.ends[1]) * 1e4).round() as i64);
            let mut still: HashMap<_, Edge> = olds.into_iter().map(|e| (place(&e), e)).collect();
            pairs.extend(
                news.into_iter()
                    .filter_map(|new| Some((still.remove(&place(&new))?, new))),
            );
        }
    }
    for (was, new) in pairs {
        let common = old[was.at].common();
        let EntityType::Line(line) = &mut contents[new.at] else {
            continue;
        };
        // A dimension names the start or the end of its line.
        if (was.ends[1] - was.ends[0]).dot(new.ends[1] - new.ends[0]) < 0.0 {
            std::mem::swap(&mut line.start, &mut line.end);
        }
        line.common.handle = common.handle;
        line.common.reactors = common.reactors.clone();
    }
}

/// What the import dialog asks for.
pub(in crate::app) struct IfcViewRequest {
    pub model: Arc<PlanModel>,
    pub path: PathBuf,
    pub vertical: Vertical,
    /// Of a section's plane from the middle of the model, in metres.
    pub offset: f64,
    pub depth: f64,
    /// The scale as typed; empty for one that fits the sheet.
    pub scale: String,
    pub layers: LayerMode,
    pub hatch: bool,
    pub at: DVec2,
}

impl OpenCADStudio {
    /// Place an IFC section or elevation as a drawing view on the current layout.
    pub(in crate::app) fn place_ifc_view(&mut self, i: usize, ask: IfcViewRequest) -> Task<Message> {
        let scene = &self.tabs[i].scene;
        let header = &scene.session.document.header;
        let unit = 1000.0 / crate::entities::units::insunits_to_mm(header.insertion_units).unwrap_or(1.0);
        let paper = 1000.0 * scene.paper_space_unit_factor();
        let Some([lo, hi]) = ask.model.world_box() else {
            return Task::none();
        };
        let bounds = [DVec3::from_array(lo) * unit, DVec3::from_array(hi) * unit];
        let anchor = (bounds[0] + bounds[1]) * 0.5;
        let [x, y] = ask.vertical.right();
        let frame = Frame {
            x: DVec3::new(x, y, 0.0),
            y: DVec3::Z,
            d: DVec3::new(-y, x, 0.0),
        };
        let [near, far] = ask.vertical.range(&ask.model);
        let host = self.tabs[i].current_path.clone().unwrap_or_default();
        let full = ask.path.to_string_lossy();
        use crate::io::xref_model::{to_pathtype_result, Pathtype};
        let mut source = IfcSource {
            path: to_pathtype_result(&full, &host, Pathtype::Relative)
                .unwrap_or_else(|_| full.into_owned()),
            unit,
            paper,
            depth: Some(ask.depth),
            layers: ask.layers,
            hatch: ask.hatch,
            bounds,
        };
        let kind = if ask.vertical.elevation {
            // The dialog's plane stands 5 cm in front of the model. One that reaches through
            // the model keeps doing so when the model grows.
            source.depth = Some(ask.depth - 0.05).filter(|d| *d > 0.0 && ask.depth < far - near);
            ViewKind::Base
        } else {
            ViewKind::Section
        };
        let mut spec = ViewSpec::new(kind, frame, anchor, 1.0);
        spec.ifc = Some(source);
        spec.hidden = false;
        spec.first_angle = self.first_angle_default(i);
        let to_paper = paper / unit;
        let ((x0, y0), (x1, y1)) = self.tabs[i].scene.mview_paper_bounds();
        let (a, b) = paper_box(&spec.corners(), &frame, anchor, to_paper);
        let room = DVec2::new((x1 - x0).abs(), (y1 - y0).abs()) * 0.35;
        spec.scale =
            to_paper * parse_scale(&ask.scale).unwrap_or_else(|| default_scale(b - a, room));
        if kind == ViewKind::Section {
            spec.cut_origin = anchor - frame.d * (ask.offset * unit);
            spec.cut_ends = [spec.cut_origin; 2];
            spec.label = self.next_label(i, &self.placed_views(i));
        }
        remember_model(&ask.model);
        self.apply_cmd_result(hand_over(Request::Base { spec: Box::new(spec), at: ask.at }))
    }
}

#[cfg(test)]
#[path = "drawing_view_ifc_tests.rs"]
mod tests;
