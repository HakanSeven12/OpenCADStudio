//! The Grading menu: Create Grading Group, the Create Gradings
//! pallet (with Create Grading, Create Infill and Delete Grading) and the
//! Grading Volume Tools pallet. The gradings themselves are the scene's
//! grading engine's.

use std::collections::HashMap;

use document::classes::aec::civil as c3d;
use document::Handle;
use iced::Task;

use super::surfaces::{arch, arch_entity, layer_colours, new_layer, site_of, surface_name, surface_styles};
use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::command::CadCommand;
use crate::modules::civil::grading_tools::{
    AtFor, CreateGradingCommand, Criteria, CriteriaTarget, GradingAtCommand, GradingInfillCommand, GradingPickCommand, GradingTransitionCommand, Slope, GRADING_AT, GRADING_BUTTON, GRADING_CREATE, GRADING_EDIT,
    GRADING_FEATURE, GRADING_INFILL, GRADING_PICK, GRADING_SIDE, GRADING_STATION, GRADING_TRANSITION,
};
use crate::scene::grading;
use crate::ui::dock::PanelId;
use crate::ui::window::grading_dialogs::{
    button_label, set_lock, set_param, AutoBalanceWindow, CreateGroupWindow, CriteriaSetWindow, CriteriaWindow, ElevationEditor, EndCriteriaWindow, ElevationMsg, ElevationRow, GradingDialogMsg as G, GradingDoc, GradingEditor,
    Folds, FromSurfaceWindow, GradingPropsWindow, GradingStyleDetailWindow, GradingStyleWindow, GradingTools, GradingWindow, GroupPropsWindow, InfillStyleWindow, InsertPointWindow, LayerWindow, ParamKey, SelectGroupWindow,
    SelectSurfaceWindow, StyleAct, StyleMsg, ToolNames, VolumeTools, GRADING_COMPONENTS, MARKER_SIZES,
};
use crate::ui::window::parcel_dialogs::{Multiline, StyleField};
use crate::ui::window::surface_dialogs::{template_name, LayerList, NameStep, ObjectLayerStep, Purpose, SurfaceDialogMsg as M, NEXT_COUNTER};

mod dialogs;
mod elevations;
mod styles;

/// What runs once the windows opened for it are done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Then {
    CreateGrading,
    Infill,
    Volume,
    CopyGrading,
    Transition,
    /// The prompt for a point in a grading asks again (Site's window,
    /// Grading Properties).
    Resume(AtFor),
    /// The gradings picked move to the group chosen.
    ChangeGroup,
    /// Grading Group Properties of the group chosen.
    GroupProps,
    /// Create Transition's end is asked again (`footprint`, the side's
    /// point in millimetres) after Select a Grading Criteria.
    EndCriteria(u64, [i64; 2]),
    /// A style list's Pick from Drawing asks again (its Site's window;
    /// `true`: the fill style).
    StylePick(bool),
}

/// The windows and pallets of the menu and each drawing's pallet state.
#[derive(Debug, Default)]
pub struct GradingDialogs {
    /// The windows shown, the one on top last.
    pub windows: Vec<GradingWindow>,
    pub tools: GradingTools,
    pub volume: VolumeTools,
    pub editor: GradingEditor,
    pub elevations: ElevationEditor,
    docs: HashMap<u64, GradingDoc>,
    then: Option<Then>,
    /// Copy Create Grading's source values.
    copying: Option<Criteria>,
    /// Create Transition's prompts from the side on.
    transition: bool,
    /// Create Transition's start: the values given there (as a grading at
    /// its station), and the gradings before and after it.
    points_from: Option<PointsFrom>,
    /// Change Grading Group's gradings.
    picked: Vec<Handle>,
    /// The properties windows' open sections, kept for the session.
    folds: Folds,
    /// Style Detail's list (`true`: the fill style).
    detail_fill: bool,
}

/// Create Transition's start, not in a grading: its values and whether a
/// grading ends before it and one starts after it.
#[derive(Clone, Debug)]
struct PointsFrom {
    link: grading::Link,
    criteria: Criteria,
    /// The grading before and its end's chainage; the one after and its
    /// start's.
    previous: Option<(Handle, f64)>,
    following: Option<(Handle, f64)>,
    /// The criteria chosen for the end (Criteria at the end's prompt).
    end: Option<Criteria>,
}

/// The grading layer the pallet starts with (measured).
const GRADING_LAYER: &str = "C-TOPO-GRAD";
/// Grading Volume Tools' height collapsed: its toolbar, the group's cut,
/// fill and net, and the group line under them.
const VOLUME_COLLAPSED_HEIGHT: f32 = 124.0;
/// The surface style a group's surface starts with, when the drawing has it.
const GROUP_SURFACE_STYLE: &str = "Contours 1m and 5m (Design)";

/// The unit mark of the drawing's lengths.
fn unit_of(doc: &document::Document) -> &'static str {
    match doc.header.insertion_units {
        6 => "m",
        2 => "'",
        _ => "",
    }
}

/// A volume (drawing units cubed) as the volume tools show it: cubic
/// metres, or cubic yards in a drawing in feet.
fn volume_text(doc: &document::Document, v: f64) -> String {
    match doc.header.insertion_units {
        2 => format!("{:.2} {}", v / 27.0, crate::t!("Cu. Yd.")),
        _ => format!("{:.2} {}", v, crate::t!("Cu. M.")),
    }
}

/// The net of a cut and a fill as the volume tools show it: the larger
/// side, equal at the two places shown being a cut of 0.00.
fn net_text(doc: &document::Document, cut: f64, fill: f64) -> String {
    match fill - cut >= 0.005 {
        true => crate::tf!("Fill: {}", volume_text(doc, fill - cut)).into_owned(),
        false => crate::tf!("Cut: {}", volume_text(doc, (cut - fill).max(0.0))).into_owned(),
    }
}

/// A volume typed in drawing units cubed (a unit mark after it is let be).
fn volume_of(doc: &document::Document, text: &str) -> Option<f64> {
    let t = text.trim();
    let end = t.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'))).unwrap_or(t.len());
    let v: f64 = t[..end].parse().ok().filter(|v: &f64| v.is_finite())?;
    Some(match doc.header.insertion_units {
        2 => v * 27.0,
        _ => v,
    })
}

/// A FILETIME stamp as seconds since 1970.
fn filetime_secs(ft: Option<u64>) -> Option<f64> {
    ft.filter(|t| *t != 0).map(|t| t as f64 / 1e7 - 11_644_473_600.0)
}

/// A criteria record of the drawing as the pallet keeps it.
fn criteria_of(name: String, record: u64, g: &c3d::GradingCriteria) -> Criteria {
    let target = match g.target.value {
        Some(0) => CriteriaTarget::Surface,
        Some(1) => CriteriaTarget::Elevation,
        Some(2) => CriteriaTarget::RelativeElevation,
        _ => CriteriaTarget::Distance,
    };
    let (value, value_locked) = match target {
        CriteriaTarget::Distance => (g.distance.value.unwrap_or(1.0), g.distance.locked),
        CriteriaTarget::Elevation => (g.elevation.value.unwrap_or(0.0), g.elevation.locked),
        CriteriaTarget::RelativeElevation => (g.relative_elevation.value.unwrap_or(1.0), g.relative_elevation.locked),
        CriteriaTarget::Surface => (0.0, false),
    };
    // Stored as rise over run.
    let slope = |s: &c3d::CriteriaValue<f64>, f: &c3d::CriteriaValue<i32>| Slope {
        ratio: s.value.filter(|v| *v > 0.0 && v.is_finite()).map_or(2.0, |v| 1.0 / v),
        grade: f.value == Some(1),
        format_locked: f.locked,
        value_locked: s.locked,
    };
    let mut c = Criteria::basic(&name, target, value);
    c.value_locked = value_locked;
    c.slope = slope(&g.slope, &g.slope_format);
    c.cut = slope(&g.cut_slope, &g.cut_slope_format);
    c.fill = slope(&g.fill_slope, &g.fill_slope_format);
    c.cut_first = g.search_order.value != Some(1);
    c.search_locked = g.search_order.locked;
    c.overlap = usize::try_from(g.interior_corner_overlap.value.unwrap_or(0)).unwrap_or(0).min(2);
    c.overlap_locked = g.interior_corner_overlap.locked;
    c.created = crate::app::commands::parcels::local_stamp(filetime_secs(g.created));
    c.modified = crate::app::commands::parcels::local_stamp(filetime_secs(g.modified));
    c.record = Some(record);
    c
}

/// The drawing's criteria sets with their criteria; Basic Set when it
/// keeps none.
fn criteria_sets(doc: &document::Document) -> Vec<(String, Vec<Criteria>)> {
    let mut sets: Vec<(String, Vec<Criteria>)> = Vec::new();
    let mut records: Vec<(&Handle, &document::objects::ObjectType)> = doc.objects.iter().collect();
    records.sort_by_key(|(h, _)| h.value());
    for (_, o) in records {
        let Some(a) = arch(o).filter(|a| a.dxf_name == "AECC_GRADING_CRITERIA_SET") else { continue };
        let decoded = a.decode();
        let Some(name) = decoded.strings.iter().find(|s| !s.is_empty()).cloned() else { continue };
        let criteria: Vec<Criteria> = decoded
            .handles
            .iter()
            .filter_map(|h| {
                let c = doc.objects.get(&Handle::new(*h)).and_then(arch).filter(|c| c.dxf_name == "AECC_GRADING_CRITERIA")?;
                let name = c.decode().strings.into_iter().next().filter(|s| !s.is_empty())?;
                Some(criteria_of(name, *h, &c.grading_criteria()?))
            })
            .collect();
        if !criteria.is_empty() && !sets.iter().any(|s| s.0 == name) {
            sets.push((name, criteria));
        }
    }
    if sets.is_empty() {
        sets.push(("Basic Set".into(), Criteria::basic_set()));
    }
    sets
}

/// The drawing's grading groups (name, record, parcel): the group trees'
/// members in order, then the rest.
fn groups(doc: &document::Document) -> Vec<(String, u64, Option<u64>)> {
    let group = |h: u64| match doc.objects.get(&Handle::new(h)).and_then(arch).and_then(|a| a.grading_group()) {
        Some(c3d::GradingGroupRecord::Group(g)) => Some((g.name, h, g.parcel)),
        _ => None,
    };
    let mut order: Vec<u64> = doc
        .objects
        .values()
        .filter_map(|o| match arch(o).and_then(|a| a.grading_group()) {
            Some(c3d::GradingGroupRecord::Tree(t)) => Some(t.members),
            _ => None,
        })
        .flatten()
        .collect();
    let mut rest: Vec<u64> = doc.objects.keys().map(|h| h.value()).filter(|h| !order.contains(h)).collect();
    rest.sort_unstable();
    order.extend(rest);
    let mut out: Vec<(String, u64, Option<u64>)> = Vec::new();
    for h in order {
        if let Some(g) = group(h).filter(|g| !out.iter().any(|o| o.1 == g.1)) {
            out.push(g);
        }
    }
    out
}

/// The description group `group`'s record keeps.
fn group_description(doc: &document::Document, group: Handle) -> String {
    match doc.objects.get(&group).and_then(arch).and_then(|a| a.grading_group()) {
        Some(c3d::GradingGroupRecord::Group(g)) => g.description,
        _ => String::new(),
    }
}

/// A site and its groups: name, handle and description.
type SiteGroups = (String, Vec<(String, u64, String)>);

/// The drawing's sites by name with their groups (name, record,
/// description); a group graded from no parcel goes under the first site.
fn group_sites(doc: &document::Document) -> Vec<SiteGroups> {
    let mut sites: Vec<SiteGroups> = super::parcels::sites(doc).into_iter().map(|s| (s.1, Vec::new())).collect();
    sites.sort_by_key(|s| s.0.to_lowercase());
    sites.dedup_by(|a, b| a.0 == b.0);
    let first = sites.first().map(|s| s.0.clone());
    for (name, h, parcel) in groups(doc) {
        let Some(site) = site_of(doc, parcel).or_else(|| first.clone()) else { continue };
        match sites.iter_mut().find(|s| s.0 == site) {
            Some(s) => s.1.push((name, h, String::new())),
            None => sites.push((site, vec![(name, h, String::new())])),
        }
    }
    sites
}

/// The drawing's TIN surfaces (name, record, description).
fn tin_surfaces(doc: &document::Document) -> Vec<(String, u64, String)> {
    doc.entities()
        .filter_map(|e| {
            let a = arch_entity(e).filter(|a| a.dxf_name == "AECC_TIN_SURFACE")?;
            Some((surface_name(a), e.common().handle.value(), super::composite_surface::description_of(doc, e.common().handle)))
        })
        .collect()
}

/// The name of a group or surface record, empty when gone.
fn group_name(doc: &document::Document, group: Option<u64>) -> String {
    group.and_then(|g| groups(doc).into_iter().find(|x| x.1 == g)).map(|g| g.0).unwrap_or_default()
}

fn surface_text(doc: &document::Document, surface: Option<u64>) -> String {
    surface.and_then(|s| doc.get_entity(Handle::new(s))).and_then(arch_entity).map(surface_name).unwrap_or_default()
}

/// The drawing's grading styles by name.
fn grading_style_names(doc: &document::Document) -> Vec<String> {
    doc.objects
        .values()
        .filter_map(arch)
        .filter(|a| a.dxf_name == "AECC_GRADING_STYLE")
        .filter_map(|a| a.decode().strings.into_iter().next().filter(|s| !s.is_empty()))
        .collect()
}

/// The pallet's styles for the next gradings (the style, cut, fill): the
/// ones chosen while the drawing has them, else the defaults.
fn tool_styles(doc: &document::Document, chosen: &[Option<String>; 3]) -> [String; 3] {
    let names = grading_style_names(doc);
    let defaults = ["Residential Grading Display", "Cut Slope Display", "Fill Slope Display"];
    std::array::from_fn(|k| chosen[k].clone().filter(|n| names.contains(n)).unwrap_or_else(|| grading_style(doc, defaults[k])))
}

/// The drawing's grading style named `name`, else its first one.
fn grading_style(doc: &document::Document, name: &str) -> String {
    let styles = grading_style_names(doc);
    styles.iter().find(|s| *s == name).or(styles.first()).cloned().unwrap_or_default()
}

/// The drawing's grading style named `name`.
fn grading_style_record(doc: &document::Document, name: &str) -> Option<Handle> {
    doc.objects.iter().find_map(|(h, o)| arch(o).filter(|a| a.dxf_name == "AECC_GRADING_STYLE" && a.decode().strings.first().is_some_and(|s| s == name)).map(|_| *h))
}

/// The drawing's slope pattern styles by name.
fn slope_patterns(doc: &document::Document) -> Vec<(String, u64)> {
    doc.objects
        .iter()
        .filter_map(|(h, o)| arch(o).filter(|a| a.dxf_name == "AECC_SLOPE_PATTERN_STYLE").and_then(|a| a.decode().strings.into_iter().next().filter(|s| !s.is_empty())).map(|s| (s, h.value())))
        .collect()
}

/// A number without trailing zeros (at most four places).
fn plain(v: f64) -> String {
    let s = format!("{:.4}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A slope (rise over run) as the style window shows it, "6.00:1".
fn slope_ratio(v: f64) -> String {
    if v > 0.0 { format!("{:.2}:1", 1.0 / v) } else { "0.00:1".into() }
}

/// A typed slope ("6:1", "6") as rise over run.
fn parse_ratio(s: &str) -> Option<f64> {
    let run = s.trim().trim_end_matches(":1").trim().parse::<f64>().ok()?;
    (run.is_finite() && run > 0.0).then(|| 1.0 / run)
}

/// A component's colour in a preview: its layer's for by layer, the ink's
/// for by block.
fn component_rgb(doc: &document::CadDocument, c: &c3d::ParcelStyleComponent) -> Option<(u8, u8, u8)> {
    use document::types::Color;
    let aci = |i: u16| crate::ui::color_select::math::aci_rgb(i as u8).filter(|_| i != 7);
    match c.color {
        Color::ByLayer => doc.layers.iter().find(|l| l.handle == c.layer).and_then(|l| l.color.rgb().or_else(|| l.color.index().and_then(aci))),
        Color::ByBlock => None,
        other => other.rgb().or_else(|| other.index().and_then(aci)),
    }
}

/// The grading or infill at plan point `p`: inside an infill, between a
/// grading's footprint and its target line, or near one of its lines.
fn member_at(doc: &document::Document, p: [f64; 2], reach: f64) -> Option<Handle> {
    use document::types::Vector3;
    let inside = |ring: &[Vector3]| {
        let n = ring.len();
        let mut inside = false;
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            if (a.y > p[1]) != (b.y > p[1]) && p[0] < a.x + (p[1] - a.y) / (b.y - a.y) * (b.x - a.x) {
                inside = !inside;
            }
        }
        inside
    };
    let near = |line: &[Vector3]| {
        line.windows(2).any(|s| {
            let (a, b) = (s[0], s[1]);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 0.0 { (((p[0] - a.x) * dx + (p[1] - a.y) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let (x, y) = (a.x + t * dx - p[0], a.y + t * dy - p[1]);
            (x * x + y * y).sqrt() <= reach
        })
    };
    let lines_of = |insert: &document::entities::Insert| -> Vec<Vec<Vector3>> {
        let Some(record) = doc.block_records.iter().find(|r| r.name == insert.block_name) else { return Vec::new() };
        record
            .entity_handles
            .iter()
            .filter_map(|h| match doc.get_entity(*h) {
                Some(document::EntityType::Polyline3D(pl)) => {
                    let o = insert.insert_point;
                    let mut v: Vec<Vector3> = pl.vertices.iter().map(|v| Vector3::new(v.position.x + o.x, v.position.y + o.y, v.position.z + o.z)).collect();
                    if pl.is_closed() && v.len() > 2 {
                        v.push(v[0]);
                    }
                    Some(v)
                }
                _ => None,
            })
            .collect()
    };
    // Infills first: they lie inside their gradings' lines.
    for e in doc.entities() {
        if let Some(infill) = grading::infill_of(e) {
            if inside(&infill.boundary) {
                return Some(e.common().handle);
            }
        }
    }
    for e in doc.entities() {
        let (Some(link), document::EntityType::Insert(insert)) = (grading::link_of(e), e) else { continue };
        let lines = lines_of(insert);
        let footprint = doc.get_entity(link.footprint).and_then(|f| crate::scene::surface_tie::base_points(doc, f)).unwrap_or_default();
        let closed = |l: &[Vector3]| l.len() > 3 && (l[0].x - l[l.len() - 1].x).abs() < 1e-9 && (l[0].y - l[l.len() - 1].y).abs() < 1e-9;
        let between = match lines.iter().find(|l| closed(l)) {
            // A closed footprint graded all round: between the footprint
            // and the target line, outward or inward alike.
            Some(target) if closed(&footprint) => inside(target) != inside(&footprint),
            // Otherwise the area the footprint and the target line close.
            _ => lines.iter().max_by_key(|l| l.len()).is_some_and(|target| {
                let mut ring = footprint.clone();
                ring.extend(target.iter().rev().copied());
                ring.len() > 2 && inside(&ring)
            }),
        };
        if between || lines.iter().any(|l| near(l)) {
            return Some(e.common().handle);
        }
    }
    None
}

/// The style a picked grading or infill gives a style list, the cut and
/// the fill one alike: its cut style (measured: a cut and fill grading
/// picked for a fill style gives its cut style). One of these tools', or a
/// drawing's record.
fn picked_style(doc: &document::Document, entity: Option<&document::EntityType>) -> Option<String> {
    let e = entity?;
    let ours = grading::link_of(e).map(|l| l.styles[0].clone()).or_else(|| grading::infill_of(e).map(|f| f.style));
    ours.or_else(|| grading::record_styles(doc, e.common().handle).map(|[cut, _]| cut)).filter(|s| !s.is_empty())
}

/// A drawing's pallet state before its first use: no group and no target
/// surface (measured on an opened drawing: both empty, the first grading
/// asks for a group), the measured layer and the criteria the drawing
/// keeps for the tools (measured: the one last picked, saved with the
/// drawing), else the first.
fn fresh_doc(doc: &document::Document) -> GradingDoc {
    let sets = criteria_sets(doc);
    let kept = c3d::create::grading_tools_criteria(doc).and_then(|(_, c)| {
        sets.iter().enumerate().find_map(|(k, s)| s.1.iter().position(|x| x.record == Some(c.value())).map(|n| (k, n)))
    });
    let (set, criteria) = kept.unwrap_or((0, 0));
    GradingDoc {
        group: None,
        surface: None,
        layer: GRADING_LAYER.into(),
        sets,
        set,
        criteria,
        expanded: false,
        styles: Default::default(),
        infill_style: None,
        edits: Vec::new(),
        precision: usize::try_from(doc.header.linear_unit_precision).unwrap_or(3).min(8),
        unit: unit_of(doc),
    }
}

impl OpenCADStudio {
    /// The pallet state of the drawing in front (made with the drawing's
    /// defaults on first use).
    fn grading_doc(&mut self) -> &mut GradingDoc {
        let i = self.active_tab;
        let id = self.tabs[i].id;
        let doc = &self.tabs[i].scene.session.document;
        let (precision, unit) = (usize::try_from(doc.header.linear_unit_precision).unwrap_or(3).min(8), unit_of(doc));
        let d = self.dialogs.grading_dialogs.docs.entry(id).or_insert_with(|| fresh_doc(doc));
        d.precision = precision;
        d.unit = unit;
        d
    }

    /// The criteria picked in the tools is kept in the drawing (measured:
    /// written at once, the drawing is modified, and shown again when it
    /// is opened). A drawing without the tools' settings gets them, as the
    /// application makes them when the tools are first opened.
    fn grading_keep_criteria(&mut self) {
        let Some(record) = self.grading_doc().current().and_then(|c| c.record) else { return };
        let i = self.active_tab;
        let doc = &mut self.tabs[i].scene.session.document;
        if c3d::create::grading_tools_criteria(doc).is_some_and(|(_, c)| c.value() == record) {
            return;
        }
        if c3d::create::set_grading_tools_criteria(doc, Handle::new(record)).is_ok() {
            self.tabs[i].dirty = true;
        }
    }

    /// The current group, when its record is still in the drawing.
    fn grading_group(&mut self) -> Option<u64> {
        let group = self.grading_doc().group?;
        let doc = &self.tabs[self.active_tab].scene.session.document;
        groups(doc).iter().any(|g| g.1 == group).then_some(group)
    }

    fn grading_surface(&mut self) -> Option<u64> {
        let surface = self.grading_doc().surface?;
        let doc = &self.tabs[self.active_tab].scene.session.document;
        tin_surfaces(doc).iter().any(|s| s.1 == surface).then_some(surface)
    }

    fn length_text(&mut self, v: f64) -> String {
        let d = self.grading_doc();
        format!("{v:.p$}{}", d.unit, p = d.precision)
    }

    /// Shows `w` over the windows already open.
    fn grading_window(&mut self, w: GradingWindow) {
        self.dialogs.grading_dialogs.windows.push(w);
        self.reset_modal_geometry();
        self.refit_tool_window(ModalKind::Grading);
        self.active_modal = Some(ModalKind::Grading);
    }

    /// Grading Group Properties' surface shown again (made or cleared).
    fn grading_group_props_refresh(&mut self) {
        let unit = self.grading_doc().unit;
        let doc = &self.tabs[self.active_tab].scene.session.document;
        if let Some(GradingWindow::GroupProps(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
            let g = Handle::new(w.group);
            let surface = grading::group_surfaces(doc, g).0;
            w.surface = surface.map(|s| surface_text(doc, Some(s.value())));
            // Measured: without a surface the values the group's record
            // keeps show (read only), zero without them.
            let (spacing, angle) = match surface {
                Some(_) => grading::tessellation_of(doc, g),
                None => grading::group_settings(doc, g).map_or((0.0, 0.0), |s| (s.spacing, s.angle)),
            };
            w.spacing = format!("{spacing:.3}{unit}");
            w.angle = format!("{:.4} (d)", angle.to_degrees());
        }
    }

    /// Cancel or ✕ of the window on top: its step closes, else the window
    /// (back to the one under it; `true` while one is left).
    pub(in crate::app) fn grading_window_closed(&mut self) -> bool {
        let d = &mut self.dialogs.grading_dialogs;
        match d.windows.last_mut() {
            Some(GradingWindow::CreateGroup(w)) if w.name_step.is_some() => {
                w.name_step = None;
                return true;
            }
            Some(GradingWindow::Layer(w)) if w.step.is_some() => {
                if let Some(step) = w.step.as_mut() {
                    if step.list.take().is_none() {
                        w.step = None;
                    }
                }
                return true;
            }
            // Cancel takes back what the window made (measured: the
            // surface made from it too).
            Some(GradingWindow::GroupProps(w)) => {
                let depth = w.undo_depth;
                d.windows.pop();
                #[cfg(not(target_arch = "wasm32"))]
                self.roll_back_to_undo_depth(depth);
                #[cfg(target_arch = "wasm32")]
                let _ = depth;
                self.reset_modal_geometry();
                return !self.dialogs.grading_dialogs.windows.is_empty();
            }
            _ => {}
        }
        d.windows.pop();
        // Measured: Site's window gives the style pick's prompt back.
        if let Some(Then::StylePick(fill)) = d.then {
            d.then = None;
            self.grading_pick_start(if fill { "fillstyle" } else { "cutstyle" });
            return false;
        }
        if d.windows.is_empty() {
            d.picked.clear();
            // Measured: Site's window and Grading Properties give the
            // prompt back on Cancel too.
            match d.then.take() {
                Some(Then::Resume(what)) => {
                    let i = self.active_tab;
                    self.run_grading_command(i, Box::new(GradingAtCommand::new(what)));
                }
                // Measured: Cancel tells the criteria unchanged.
                Some(Then::EndCriteria(footprint, side)) => self.grading_end_again(footprint, side),
                _ => {}
            }
        }
        // The window under it takes its own size again.
        self.refit_tool_window(ModalKind::Grading);
        !self.dialogs.grading_dialogs.windows.is_empty()
    }

    /// OK of the window on top: it closes; the one under it shows, or what
    /// waited for the windows runs.
    fn grading_pop(&mut self) {
        self.dialogs.grading_dialogs.windows.pop();
        self.reset_modal_geometry();
        self.refit_tool_window(ModalKind::Grading);
        if let Some(Then::StylePick(fill)) = self.dialogs.grading_dialogs.then {
            self.dialogs.grading_dialogs.then = None;
            return self.grading_pick_start(if fill { "fillstyle" } else { "cutstyle" });
        }
        if !self.dialogs.grading_dialogs.windows.is_empty() {
            self.active_modal = Some(ModalKind::Grading);
            return;
        }
        self.active_modal = None;
        self.grading_then();
    }

    /// What waited for the windows.
    fn grading_then(&mut self) {
        match self.dialogs.grading_dialogs.then.take() {
            Some(Then::CreateGrading) => self.start_create_grading(),
            Some(Then::Infill) => self.start_grading_infill(),
            Some(Then::Volume) => self.open_grading_volume_tools(),
            Some(Then::CopyGrading) => self.start_grading_at(AtFor::Copy),
            Some(Then::Transition) => self.start_grading_transition(),
            Some(Then::Resume(what)) => self.start_grading_at(what),
            Some(Then::EndCriteria(footprint, side)) => self.grading_end_again(footprint, side),
            Some(Then::ChangeGroup) | Some(Then::GroupProps) | Some(Then::StylePick(_)) | None => {}
        }
    }

    /// A group's Create Surface closed (made or not): the windows under it
    /// show again, or what waited for the group runs.
    pub(in crate::app) fn grading_resume(&mut self) {
        self.grading_group_props_refresh();
        let group = self.grading_doc().group;
        if let Some(GradingWindow::SelectGroup(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
            let doc = &self.tabs[self.active_tab].scene.session.document;
            w.sites = group_sites(doc);
            if let Some((s, g)) = w.sites.iter().enumerate().find_map(|(s, x)| x.1.iter().position(|y| Some(y.1) == group).map(|g| (s, g))) {
                w.site = s;
                w.group = g;
            }
        }
        if !self.dialogs.grading_dialogs.windows.is_empty() {
            self.reset_modal_geometry();
            self.active_modal = Some(ModalKind::Grading);
            return;
        }
        self.grading_then();
    }

    /// CREATEGRADINGGROUP: the Create Grading Group window.
    pub(in crate::app) fn open_create_grading_group(&mut self) {
        // In the drawing's units (measured: "10.000m", "3.0000 (d)").
        let spacing = self.length_text(10.0);
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let styles = surface_styles(doc);
        let style = styles
            .iter()
            .position(|s| s.0 == GROUP_SURFACE_STYLE)
            .or_else(|| {
                let d = c3d::command_surface_style(doc, "AeccCreateGradingGroup").or_else(|| c3d::default_surface_style(doc))?.value();
                styles.iter().position(|s| s.1 == d)
            })
            .unwrap_or(0);
        let surfaces: Vec<(String, u64)> = tin_surfaces(doc).into_iter().map(|s| (s.0, s.1)).collect();
        self.grading_window(GradingWindow::CreateGroup(CreateGroupWindow {
            name: format!("Grading Group {NEXT_COUNTER}"),
            number_style: 0,
            start: 1,
            increment: 1,
            name_step: None,
            description: Multiline::new(""),
            auto_surface: false,
            use_group_name: true,
            styles,
            style,
            spacing,
            angle: "3.0000 (d)".into(),
            base_on: false,
            surfaces,
            base: 0,
            error: None,
            tab: 0,
            style_menu: false,
            style_last: StyleAct::Edit,
        }));
    }

    /// Create Grading Group's OK: the group (and the drawing's first site
    /// when it has none), then its surface's Create Surface when asked.
    fn create_grading_group_ok(&mut self) {
        let i = self.active_tab;
        let Some(GradingWindow::CreateGroup(w)) = self.dialogs.grading_dialogs.windows.last().cloned() else { return };
        let fail = |s: &mut Self, e: String| {
            if let Some(GradingWindow::CreateGroup(w)) = s.dialogs.grading_dialogs.windows.last_mut() {
                w.error = Some(e);
            }
        };
        let doc = &self.tabs[i].scene.session.document;
        let taken: Vec<String> = groups(doc).into_iter().map(|g| g.0).collect();
        let name = match w.name.contains(NEXT_COUNTER) {
            true => (0..).map(|k| template_name(&w.name, w.number_style, w.start + k * w.increment)).find(|n| !taken.contains(n)).unwrap_or_default(),
            false => w.name.trim().to_string(),
        };
        if name.is_empty() {
            return fail(self, crate::t!("The grading group needs a name.").into_owned());
        }
        if taken.contains(&name) {
            return fail(self, crate::t!("A grading group with this name already exists.").into_owned());
        }
        let spacing = crate::entities::common::parse_typed_length(&w.spacing).filter(|v| v.is_finite() && *v > 0.0);
        let angle = crate::entities::common::parse_typed_degrees(w.angle.trim().trim_end_matches("(d)").trim()).filter(|v| v.is_finite() && *v > 0.0);
        let tessellation = match (spacing, angle) {
            (Some(s), Some(a)) => (s, a.to_radians()),
            _ if w.auto_surface => return fail(self, crate::t!("The tessellation spacing and angle must be more than 0.").into_owned()),
            _ => grading::TESSELLATION,
        };
        // The site Select Grading Group shows, when it opened this window.
        let chosen = self.dialogs.grading_dialogs.windows.iter().rev().find_map(|w| match w {
            GradingWindow::SelectGroup(s) => s.sites.get(s.site).map(|x| x.0.clone()),
            _ => None,
        });
        self.push_undo_snapshot(i, "CREATEGRADINGGROUP");
        let doc = &mut self.tabs[i].scene.session.document;
        let mut added = Vec::new();
        if super::parcels::sites(doc).is_empty() {
            match c3d::add_site(doc, "Site 1", "") {
                Ok(h) => added.push(h),
                Err(e) => {
                    self.discard_last_undo_entry(i);
                    return fail(self, e.to_string());
                }
            }
        }
        // The group's record keeps its description and tessellation (measured).
        let description = w.description.text().trim_end().to_string();
        // The group's record names its site (the first by name otherwise,
        // where the windows list a group without one).
        let sites = super::parcels::sites(doc);
        let site = chosen.and_then(|n| sites.iter().find(|s| s.1 == n)).or_else(|| sites.iter().min_by_key(|s| s.1.to_lowercase())).map(|s| s.0);
        let made = match site {
            Some(s) => c3d::create::add_grading_group_in_site(doc, &name, s),
            None => c3d::create::add_grading_group_named(doc, &name),
        };
        let group = match made.and_then(|h| c3d::create::set_grading_group_settings(doc, h, &description, tessellation.0, tessellation.1).map(|_| h)) {
            Ok(h) => h,
            Err(e) => {
                self.discard_last_undo_entry(i);
                return fail(self, e.to_string());
            }
        };
        added.push(group);
        self.tabs[i].dirty = true;
        let changes: Vec<(Handle, crate::scene::ChangeKind)> = added.into_iter().map(|h| (h, crate::scene::ChangeKind::Added)).collect();
        self.tabs[i].scene.bump_entities(&changes);
        // The target surface follows the group's volume base surface
        // (measured: none when it has none).
        let base = w.auto_surface.then(|| w.base_on.then(|| w.surfaces.get(w.base).map(|s| s.1)).flatten()).flatten();
        let d = self.grading_doc();
        d.group = Some(group.value());
        d.surface = base;
        self.dialogs.grading_dialogs.windows.pop();
        self.reset_modal_geometry();
        if !w.auto_surface {
            self.active_modal = None;
            return self.grading_resume();
        }
        // The group's surface: Create Surface over a TIN surface named after
        // the group (or by the surface template), in the style chosen.
        let base = w.base_on.then(|| w.surfaces.get(w.base).map(|s| s.1)).flatten();
        self.open_create_surface(Purpose::Grading(group.value(), base, tessellation.0, tessellation.1));
        if let Some(s) = self.dialogs.surface_dialogs.create.as_mut() {
            if w.use_group_name {
                s.name = name;
            }
            if let Some(k) = w.styles.get(w.style).and_then(|st| s.styles.iter().position(|x| x.1 == st.1)) {
                s.style = k;
            }
        }
    }

    /// The Select Grading Group window over the drawing's groups, the
    /// current one picked.
    fn open_select_grading_group(&mut self) {
        let group = self.grading_doc().group;
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let sites = group_sites(doc);
        let (site, g) = sites.iter().enumerate().find_map(|(s, x)| x.1.iter().position(|y| Some(y.1) == group).map(|g| (s, g))).unwrap_or((0, 0));
        self.grading_window(GradingWindow::SelectGroup(SelectGroupWindow { sites, site, group: g }));
    }

    fn open_select_surface(&mut self) {
        let surface = self.grading_doc().surface;
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let surfaces = tin_surfaces(doc);
        let k = surfaces.iter().position(|s| Some(s.1) == surface).unwrap_or(0);
        self.grading_window(GradingWindow::SelectSurface(SelectSurfaceWindow { surfaces, surface: k }));
    }

    /// GRADINGTOOLS: the pallet; the command itself ends at once.
    pub(in crate::app) fn open_grading_tools(&mut self) {
        let _ = self.grading_doc();
        let tools = &mut self.dialogs.grading_dialogs.tools;
        tools.open = true;
        let id = PanelId::GradingTools;
        self.dock_ui.dock.raise_float(id);
        self.dock_open_at_default(id);
    }

    pub(in crate::app) fn close_grading_tools(&mut self) -> Task<Message> {
        self.dialogs.grading_dialogs.tools.open = false;
        self.dock_set_open(PanelId::GradingTools, false)
    }

    /// Grading Volume Tools: the group's volumes; without a current group
    /// Select Grading Group first, without the group's surface and volume
    /// base surface a message (measured) and no pallet.
    pub(in crate::app) fn open_grading_volume_tools(&mut self) {
        let Some(group) = self.grading_group() else {
            self.dialogs.grading_dialogs.then = Some(Then::Volume);
            return self.open_select_grading_group();
        };
        let doc = &self.tabs[self.active_tab].scene.session.document;
        if let (None, _) | (_, None) = grading::group_surfaces(doc, Handle::new(group)) {
            self.palettes.traverse_notice = Some(("Grading Volume Tools", crate::t!("Surfaces must be set in the Grading Group Properties to compute volumes").into_owned(), 1));
            self.active_modal = Some(ModalKind::TraverseNotice);
            return;
        }
        let step = self.length_text(1.0);
        let v = &mut self.dialogs.grading_dialogs.volume;
        v.open = true;
        if v.step.is_empty() {
            v.step = step;
        }
        let expanded = v.expanded;
        let id = PanelId::GradingVolumeTools;
        let h = if expanded { 330.0 } else { VOLUME_COLLAPSED_HEIGHT };
        if !self.dock_ui.dock.is_placed(id) {
            let left = self.grading_float_left();
            self.grading_float(id, (left, 150.0, 560.0, h));
        } else if let Some(f) = self.dock_ui.dock.float_rect(id) {
            self.grading_float(id, (f.x, f.y, f.w, h));
        }
        self.dock_ui.dock.raise_float(id);
        self.dock_reveal(id);
        self.grading_history(String::new());
    }

    /// The group's cut, fill and net against its volume base surface, as a
    /// new history row on top.
    fn grading_history(&mut self, description: String) {
        let Some(group) = self.grading_group() else { return };
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let Some(base) = grading::group_surfaces(doc, Handle::new(group)).1 else {
            self.command_line.push_error(&crate::t!("Surfaces must be set in the Grading Group Properties to compute volumes"));
            return;
        };
        match grading::volumes(doc, Handle::new(group), base) {
            Ok((cut, fill)) => {
                let row = [volume_text(doc, cut), volume_text(doc, fill), net_text(doc, cut, fill), description];
                self.dialogs.grading_dialogs.volume.history.insert(0, row);
            }
            Err(e) => self.command_line.push_error(&e),
        }
    }

    /// A grading or an infill came or went: the open Volume Tools note it
    /// (measured: a "Grading Group modified" history row).
    fn grading_modified(&mut self) {
        if let Some(notice) = grading::take_notice() {
            self.command_line.push_info(&crate::t!(notice.as_str()));
        }
        if self.dialogs.grading_dialogs.volume.open {
            self.grading_history(crate::t!("Grading Group modified").into_owned());
        }
    }

    /// Raise (`up`) or Lower the entire group by the step (Selection
    /// leaves it disabled, measured).
    fn grading_raise(&mut self, up: bool) {
        if self.dialogs.grading_dialogs.volume.selection {
            return;
        }
        let Some(group) = self.grading_group() else { return };
        let step = crate::entities::common::parse_typed_length(&self.dialogs.grading_dialogs.volume.step).filter(|v| v.is_finite() && *v > 0.0);
        let Some(step) = step else {
            return self.command_line.push_error(&crate::t!("Invalid input"));
        };
        let i = self.active_tab;
        self.push_undo_snapshot(i, "GRADINGVOLUMETOOLS");
        let doc = &mut self.tabs[i].scene.session.document;
        match grading::raise(doc, Handle::new(group), if up { step } else { -step }) {
            Ok(_) => {
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                let text = self.length_text(step);
                // Only the history tells (measured: nothing on the command line).
                let line = match up {
                    true => crate::tf!("Group raised {}", text),
                    false => crate::tf!("Group lowered {}", text),
                }
                .into_owned();
                self.grading_history(line);
            }
            Err(e) => {
                self.discard_last_undo_entry(i);
                self.command_line.push_error(&e);
            }
        }
    }

    /// Auto-Balance's OK: the group raised or lowered until fill less cut
    /// is the volume required (a secant search on the height).
    fn grading_balance(&mut self) {
        let i = self.active_tab;
        let Some(GradingWindow::AutoBalance(w)) = self.dialogs.grading_dialogs.windows.last().cloned() else { return };
        let fail = |s: &mut Self, e: String| {
            if let Some(GradingWindow::AutoBalance(w)) = s.dialogs.grading_dialogs.windows.last_mut() {
                w.error = Some(e);
            }
        };
        let Some(required) = volume_of(&self.tabs[i].scene.session.document, &w.required) else { return fail(self, crate::t!("Invalid input").into_owned()) };
        let Some(group) = self.grading_group() else { return };
        let group = Handle::new(group);
        let doc = &self.tabs[i].scene.session.document;
        let Some(base) = grading::group_surfaces(doc, group).1 else {
            return fail(self, crate::t!("Surfaces must be set in the Grading Group Properties to compute volumes").into_owned());
        };
        self.push_undo_snapshot(i, "GRADINGVOLUMETOOLS");
        let doc = &mut self.tabs[i].scene.session.document;
        let gap = |doc: &document::Document| grading::volumes(doc, group, base).map(|(cut, fill)| fill - cut - required);
        // ponytail: secant on the height, 30 tries; a bisection if a group
        // ever balances too slowly.
        let mut at = 0.0;
        let solved = (|| -> Result<bool, String> {
            let (mut x0, mut f0) = (0.0, gap(doc)?);
            let mut x1 = if f0 > 0.0 { -1.0 } else { 1.0 };
            grading::raise(doc, group, x1 - at)?;
            at = x1;
            let mut f1 = gap(doc)?;
            for _ in 0..30 {
                if f1.abs() < 0.005 {
                    return Ok(true);
                }
                if (f1 - f0).abs() < 1e-12 {
                    return Ok(false);
                }
                let x2 = x1 - f1 * (x1 - x0) / (f1 - f0);
                if !x2.is_finite() || x2.abs() > 1e4 {
                    return Ok(false);
                }
                grading::raise(doc, group, x2 - at)?;
                at = x2;
                (x0, f0, x1) = (x1, f1, x2);
                f1 = gap(doc)?;
            }
            Ok(f1.abs() < 0.005)
        })();
        match solved {
            Ok(true) => {
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                let text = self.length_text(at.abs());
                let line = match at >= 0.0 {
                    true => crate::tf!("Group raised {}", text),
                    false => crate::tf!("Group lowered {}", text),
                }
                .into_owned();
                self.grading_pop();
                self.grading_history(line);
            }
            Ok(false) | Err(_) => {
                // Back as it was.
                let _ = grading::raise(doc, group, -at);
                self.discard_last_undo_entry(i);
                self.tabs[i].scene.bump_geometry();
                fail(self, crate::t!("The volumes cannot be balanced by raising or lowering the group.").into_owned());
            }
        }
    }

    /// CREATEGRADING: needs a group (Create Grading Group first) and, for a
    /// criteria to a surface, the target surface (a message, then Select
    /// Surface); then the command's prompts.
    pub(in crate::app) fn start_create_grading(&mut self) {
        self.dialogs.grading_dialogs.copying = None;
        self.dialogs.grading_dialogs.transition = false;
        self.dialogs.grading_dialogs.points_from = None;
        if self.grading_group().is_none() {
            self.dialogs.grading_dialogs.then = Some(Then::CreateGrading);
            return self.open_create_grading_group();
        }
        let Some(criteria) = self.grading_doc().current().cloned() else { return };
        if criteria.target == CriteriaTarget::Surface && self.grading_surface().is_none() {
            self.dialogs.grading_dialogs.then = Some(Then::CreateGrading);
            self.open_select_surface();
            self.palettes.traverse_notice = Some(("Set the target surface", "A target surface needs to be selected before you can create the grading.".into(), 1));
            self.active_modal = Some(ModalKind::TraverseNotice);
            return;
        }
        self.grading_prompts(|c| c);
    }

    fn run_grading_command(&mut self, i: usize, c: Box<dyn CadCommand>) {
        self.command_line.push_info(&c.prompt());
        self.command_line.set_step_options(c.options());
        self.tabs[i].active_cmd = Some(c);
    }

    /// The criteria the prompts start from: Copy Create Grading's source,
    /// else the pallet's.
    fn grading_criteria(&mut self) -> Option<Criteria> {
        match self.dialogs.grading_dialogs.copying.clone() {
            Some(c) => Some(c),
            None => self.grading_doc().current().cloned(),
        }
    }

    /// Create Grading (or Copy Create Grading) at its first prompt, or at
    /// the step `at` sets.
    fn grading_prompts(&mut self, at: impl FnOnce(CreateGradingCommand) -> CreateGradingCommand) {
        let i = self.active_tab;
        let Some(criteria) = self.grading_criteria() else { return };
        let copying = self.dialogs.grading_dialogs.copying.is_some();
        let (transition, from) = (self.dialogs.grading_dialogs.transition, self.dialogs.grading_dialogs.points_from.clone());
        // Measured: the end's values start from the start's.
        // Measured: the end's values start from the start's, or from the
        // criteria chosen for the end.
        let criteria = from.as_ref().map_or(criteria, |f| f.end.clone().unwrap_or_else(|| f.criteria.clone()));
        let d = self.grading_doc();
        let c = CreateGradingCommand::new(criteria, d.precision, d.unit);
        let c = if copying { c.copying() } else { c };
        let c = match (transition, from) {
            (true, None) => c.transition(),
            (true, Some(f)) => c.ended(f.link.spec.range.map_or(0.0, |r| r.0), f.previous.is_some(), f.following.is_some()),
            _ => c,
        };
        self.run_grading_command(i, Box::new(at(c)));
    }

    /// The footprint a pick names: `<handle hex>` or `@<typed point>` (the
    /// feature line within a pick box of it).
    fn picked_footprint(&self, args: &str) -> Option<Handle> {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let picked = match args.trim().strip_prefix('@') {
            Some(typed) => crate::entities::coord_parse::parse_coord(typed).and_then(|(p, _)| {
                let tolerance = self.tabs[i].scene.world_per_pixel().map_or(0.0, |w| w as f64) * 5.0;
                grading::footprint_at(doc, [p.x, p.y], tolerance.max(1e-6))
            }),
            None => u64::from_str_radix(args.trim(), 16).ok().map(Handle::new),
        };
        picked.filter(|h| doc.get_entity(*h).is_some_and(grading::is_footprint))
    }

    /// The feature picked: a feature line goes on to the side.
    fn grading_feature(&mut self, args: &str) {
        match self.picked_footprint(args) {
            Some(h) => self.grading_prompts(|c| c.with_footprint(h.value())),
            None => {
                self.command_line.push_error(&crate::t!("*Invalid selection*"));
                self.command_line.push_output(&crate::t!("Expects a point or Last/FIlter"));
                self.grading_prompts(|c| c);
            }
        }
    }

    /// The side picked: the range is asked at once when the side is graded
    /// already (measured), else "Apply to entire length?".
    fn grading_side(&mut self, args: &str) {
        let parts: Vec<&str> = args.split_whitespace().collect();
        let num = |k: usize| parts.get(k).and_then(|v| v.parse::<f64>().ok());
        let (Some(footprint), Some(x), Some(y)) = (parts.first().and_then(|h| u64::from_str_radix(h, 16).ok()), num(1), num(2)) else { return };
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let Some(side) = grading::side_of(doc, Handle::new(footprint), [x, y]) else {
            self.command_line.push_error(&crate::t!("The grading side cannot be found."));
            return self.grading_prompts(|c| c);
        };
        let graded = grading::side_graded(doc, Handle::new(footprint), side);
        // Create Transition: the criteria's line, then the start point (measured).
        let transition = self.dialogs.grading_dialogs.transition;
        if transition {
            if let Some(c) = self.grading_criteria() {
                self.command_line.push_output(&crate::tf!("Grading Criteria:  {}", c.name));
            }
        }
        self.grading_prompts(|c| c.with_footprint(footprint).at_side(glam::DVec3::new(x, y, 0.0), graded || transition));
    }

    /// A start or end point picked: its station is asked (measured).
    fn grading_station(&mut self, args: &str) {
        let parts: Vec<&str> = args.split_whitespace().collect();
        let num = |k: usize| parts.get(k).and_then(|v| v.parse::<f64>().ok());
        let (Some(which), Some(footprint), Some(sx), Some(sy), Some(start), Some(x), Some(y)) =
            (parts.first().copied(), parts.get(1).and_then(|h| u64::from_str_radix(h, 16).ok()), num(2), num(3), num(4), num(5), num(6))
        else {
            return;
        };
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let Some(station) = grading::chainage_of(doc, Handle::new(footprint), [x, y]) else {
            self.command_line.push_error(&crate::t!("The points are not on the feature."));
            return self.grading_prompts(|c| c);
        };
        let side = glam::DVec3::new(sx, sy, 0.0);
        self.grading_prompts(|c| {
            let c = c.with_footprint(footprint).at_side(side, true);
            if which == "S" { c.at_start(station) } else { c.at_end(start, station) }
        });
    }

    /// The styles a new grading of `target` gets: cut and fill, or the
    /// one style twice.
    fn grading_styles(&self, cut_fill: bool) -> [String; 2] {
        let tab = &self.tabs[self.active_tab];
        let chosen = self.dialogs.grading_dialogs.docs.get(&tab.id).map(|d| d.styles.clone()).unwrap_or_default();
        let [style, cut, fill] = tool_styles(&tab.scene.session.document, &chosen);
        match cut_fill {
            true => [cut, fill],
            false => [style.clone(), style],
        }
    }

    /// Every answer given: the grading, then "Select the feature:" again.
    fn grading_create(&mut self, args: &str) {
        let i = self.active_tab;
        let Some(criteria) = self.grading_criteria() else { return };
        // Create Transition's end takes the criteria chosen for it.
        let end = self.dialogs.grading_dialogs.points_from.as_ref().and_then(|f| f.end.clone().map(|e| (f.criteria.target.cut_fill(), e)));
        if let Some((start_kind, e)) = &end {
            // Measured: a start and an end of different slopes (one slope
            // against cut and fill slopes) make no piece, told nothing.
            if *start_kind != e.target.cut_fill() && args.split_whitespace().nth(9) == Some("S") {
                self.dialogs.grading_dialogs.points_from = None;
                return self.grading_prompts(|c| c);
            }
        }
        let criteria = end.map_or(criteria, |e| e.1);
        let (Some(group), surface) = (self.grading_group(), self.grading_surface()) else { return };
        let layer = self.grading_doc().layer.clone();
        let parts: Vec<&str> = args.split_whitespace().collect();
        let num = |k: usize| parts.get(k).and_then(|v| v.parse::<f64>().ok());
        let (Some(footprint), Some(sx), Some(sy), Some(value), Some(cut), Some(fill), Some(slope), Some(grades)) =
            (parts.first().and_then(|h| u64::from_str_radix(h, 16).ok()).map(Handle::new), num(1), num(2), num(3), num(4), num(5), num(6), parts.get(7))
        else {
            return;
        };
        if parts.get(8) == Some(&"M") {
            self.command_line.push_output(&crate::tf!("Grading Criteria:  {}", criteria.name));
        }
        if self.dialogs.grading_dialogs.copying.is_none() {
            self.keep_criteria_values(&criteria, value, [cut, fill, slope]);
        }
        let doc = &self.tabs[i].scene.session.document;
        let range = match (parts.get(9).copied(), num(10), num(11)) {
            (Some("S"), Some(a), Some(b)) => Some((a.min(b), a.max(b))),
            (Some("T" | "P0"), Some(a), _) => Some((a, a)),
            _ => None,
        };
        let kind = parts.get(9).copied().unwrap_or_default();
        let Some(side) = grading::side_of(doc, footprint, [sx, sy]) else {
            self.command_line.push_error(&crate::t!("The grading side cannot be found."));
            return self.grading_prompts(|c| c);
        };
        let target = match criteria.target {
            CriteriaTarget::Surface => grading::Target::Surface(Handle::new(surface.unwrap_or(0))),
            CriteriaTarget::Elevation => grading::Target::Elevation(value),
            CriteriaTarget::RelativeElevation => grading::Target::RelativeElevation(value),
            CriteriaTarget::Distance => grading::Target::Distance(value),
        };
        let spec = grading::Spec { target, cut_grade: 1.0 / cut, fill_grade: 1.0 / fill, grade: 1.0 / slope, side, range };
        let flags: Vec<bool> = grades.chars().map(|c| c == '1').collect();
        let styles = self.grading_styles(criteria.target.cut_fill());
        let link = grading::Link {
            footprint,
            group: Handle::new(group),
            criteria: criteria.name.clone(),
            spec,
            grades: [0, 1, 2].map(|k| flags.get(k).copied().unwrap_or(false)),
            styles,
            anchor: None,
            kept: None,
        };
        if self.dialogs.grading_dialogs.transition {
            return self.grading_transition_values(link, kind, [sx, sy], [value, cut, fill, slope], &criteria);
        }
        self.push_undo_snapshot(i, "CREATEGRADING");
        if !self.ensure_layer(i, &layer) {
            self.discard_last_undo_entry(i);
            self.command_line.push_error(&crate::t!("The layer cannot be made."));
            return self.grading_prompts(|c| c);
        }
        let doc = &mut self.tabs[i].scene.session.document;
        match grading::create(doc, link, &layer) {
            Ok(_) => {
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                self.grading_modified();
            }
            Err(e) => {
                self.discard_last_undo_entry(i);
                self.command_line.push_error(&e);
            }
        }
        self.grading_prompts(|c| c);
    }

    /// Measured: the values entered become the criteria's defaults, in the
    /// drawing too (the formats picked do not).
    fn keep_criteria_values(&mut self, used: &Criteria, value: f64, [cut, fill, slope]: [f64; 3]) {
        let Some(c) = self.grading_doc().sets.iter_mut().flat_map(|s| s.1.iter_mut()).find(|c| c.name == used.name && c.record == used.record) else {
            return;
        };
        let before = (c.value, c.cut.ratio, c.fill.ratio, c.slope.ratio);
        if c.target != CriteriaTarget::Surface {
            c.value = value;
        }
        if c.target.cut_fill() {
            (c.cut.ratio, c.fill.ratio) = (cut, fill);
        } else {
            c.slope.ratio = slope;
        }
        if before == (c.value, c.cut.ratio, c.fill.ratio, c.slope.ratio) {
            return;
        }
        let c = c.clone();
        self.write_criteria(&c, false);
    }

    /// The values grading `link` keeps, as a criteria (the pallet's of its
    /// name for what the grading does not keep).
    fn criteria_of_link(&mut self, link: &grading::Link) -> Option<Criteria> {
        let (target, value) = match link.spec.target {
            grading::Target::Surface(_) => (CriteriaTarget::Surface, 0.0),
            grading::Target::Elevation(e) => (CriteriaTarget::Elevation, e),
            grading::Target::RelativeElevation(d) => (CriteriaTarget::RelativeElevation, d),
            grading::Target::Distance(d) => (CriteriaTarget::Distance, d),
            grading::Target::Transition(..) | grading::Target::Ramp(..) => return None,
        };
        let d = self.grading_doc();
        let mut c = d.sets.iter().flat_map(|s| s.1.iter()).find(|c| c.name == link.criteria && c.target == target).cloned().unwrap_or_else(|| Criteria::basic(&link.criteria, target, value));
        c.value = value;
        let ratio = |g: f64| if g.is_finite() && g > 0.0 { 1.0 / g } else { 2.0 };
        (c.cut.ratio, c.fill.ratio, c.slope.ratio) = (ratio(link.spec.cut_grade), ratio(link.spec.fill_grade), ratio(link.spec.grade));
        (c.cut.grade, c.fill.grade, c.slope.grade) = (link.grades[0], link.grades[1], link.grades[2]);
        Some(c)
    }

    /// Edit Grading's values: the grading worked out with them, then the
    /// prompt for a grading again.
    fn grading_edit(&mut self, args: &str) {
        let i = self.active_tab;
        let parts: Vec<&str> = args.split_whitespace().collect();
        let num = |k: usize| parts.get(k).and_then(|v| v.parse::<f64>().ok());
        let (Some(grading), Some(value), Some(cut), Some(fill), Some(slope), Some(grades)) =
            (parts.first().and_then(|h| u64::from_str_radix(h, 16).ok()).map(Handle::new), num(1), num(2), num(3), num(4), parts.get(5))
        else {
            return;
        };
        let doc = &self.tabs[i].scene.session.document;
        if let Some(mut link) = doc.get_entity(grading).and_then(grading::link_of) {
            link.spec.target = match link.spec.target {
                grading::Target::Elevation(_) => grading::Target::Elevation(value),
                grading::Target::RelativeElevation(_) => grading::Target::RelativeElevation(value),
                grading::Target::Distance(_) => grading::Target::Distance(value),
                t => t,
            };
            (link.spec.cut_grade, link.spec.fill_grade, link.spec.grade) = (1.0 / cut, 1.0 / fill, 1.0 / slope);
            let flags: Vec<bool> = grades.chars().map(|c| c == '1').collect();
            link.grades = [0, 1, 2].map(|k| flags.get(k).copied().unwrap_or(false));
            self.push_undo_snapshot(i, "EDITGRADING");
            match grading::set_link(&mut self.tabs[i].scene.session.document, grading, link) {
                Ok(()) => {
                    self.tabs[i].dirty = true;
                    self.tabs[i].scene.bump_geometry();
                    self.grading_modified();
                }
                Err(e) => {
                    self.discard_last_undo_entry(i);
                    self.command_line.push_error(&crate::t!(&e));
                }
            }
        }
        self.run_grading_command(i, Box::new(GradingAtCommand::new(AtFor::Edit)));
    }

    /// CREATEGRADINGINFILL: needs a group (Create Grading Group first).
    pub(in crate::app) fn start_grading_infill(&mut self) {
        if self.grading_group().is_none() {
            self.dialogs.grading_dialogs.then = Some(Then::Infill);
            return self.open_create_grading_group();
        }
        // Measured: the drawing's first infill asks the style, its first
        // style by name at the start; Cancel ends without an infill and
        // asks again next time. So does a style the drawing no longer has.
        let mut styles = grading_style_names(&self.tabs[self.active_tab].scene.session.document);
        if !self.grading_doc().infill_style.as_ref().is_some_and(|s| styles.contains(s)) {
            styles.sort_by_key(|s| s.to_lowercase());
            self.dialogs.grading_dialogs.then = Some(Then::Infill);
            return self.grading_window(GradingWindow::InfillStyle(InfillStyleWindow { styles, style: 0, menu: false, last: StyleAct::Edit }));
        }
        let i = self.active_tab;
        self.run_grading_command(i, Box::new(GradingInfillCommand));
    }

    /// An infill's point: an infill, the prompt again; outside a closed
    /// area the command ends without a message (measured). In an area an
    /// arc bounds, which these tools do not fill yet, it says so.
    fn grading_infill(&mut self, args: &str) {
        let i = self.active_tab;
        let Some(group) = self.grading_group() else { return };
        let layer = self.grading_doc().layer.clone();
        let style = self.grading_doc().infill_style.clone().unwrap_or_default();
        let mut xy = args.split_whitespace().filter_map(|v| v.parse::<f64>().ok());
        let (Some(x), Some(y)) = (xy.next(), xy.next()) else { return };
        self.push_undo_snapshot(i, "CREATEGRADINGINFILL");
        if !self.ensure_layer(i, &layer) {
            self.discard_last_undo_entry(i);
            return self.command_line.push_error(&crate::t!("The layer cannot be made."));
        }
        let doc = &mut self.tabs[i].scene.session.document;
        match grading::add_infill(doc, Handle::new(group), [x, y], &layer, &style) {
            Ok(Some(_)) => {
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                self.grading_modified();
                self.run_grading_command(i, Box::new(GradingInfillCommand));
            }
            Ok(None) => self.discard_last_undo_entry(i),
            Err(e) => {
                self.discard_last_undo_entry(i);
                self.command_line.push_error(&crate::t!(e.as_str()));
            }
        }
    }

    /// The prompt for a point in a grading. Copy Create Grading (and
    /// Create Transition) need a group, as Create Grading.
    pub(in crate::app) fn start_grading_at(&mut self, what: AtFor) {
        if what == AtFor::Copy && self.grading_group().is_none() {
            self.dialogs.grading_dialogs.then = Some(Then::CopyGrading);
            return self.open_create_grading_group();
        }
        // Measured: with fewer than two groups the command only says so.
        if what == AtFor::ChangeGroup && group_sites(&self.tabs[self.active_tab].scene.session.document).iter().map(|s| s.1.len()).sum::<usize>() < 2 {
            self.palettes.traverse_notice = Some(("Change Grading Group", crate::t!("There must be at least two groups to run this command.").into_owned(), 1));
            self.active_modal = Some(ModalKind::TraverseNotice);
            return;
        }
        self.dialogs.grading_dialogs.picked.clear();
        let i = self.active_tab;
        self.run_grading_command(i, Box::new(GradingAtCommand::new(what)));
    }

    /// A point in a grading (`<for> <x> <y> [M]`), Site (`<for> SITE`) or
    /// Multiple's Enter (`<for> END`).
    fn grading_at(&mut self, args: &str) {
        let i = self.active_tab;
        let parts: Vec<&str> = args.split_whitespace().collect();
        let Some(what) = parts.first().and_then(|k| AtFor::from_key(k)) else { return };
        let again = |s: &mut Self, multiple: bool| {
            let c = GradingAtCommand::new(what);
            s.run_grading_command(i, Box::new(if multiple { c.multiple() } else { c }));
        };
        match parts.get(1).copied() {
            // Measured: Site shows Select Grading Group, then the prompt again.
            Some("SITE") => {
                self.dialogs.grading_dialogs.then = Some(Then::Resume(what));
                return self.open_select_grading_group();
            }
            Some("END") => {
                if !self.dialogs.grading_dialogs.picked.is_empty() {
                    self.dialogs.grading_dialogs.then = Some(Then::ChangeGroup);
                    self.open_select_grading_group();
                }
                return;
            }
            _ => {}
        }
        let multiple = parts.get(3) == Some(&"M");
        let (Some(x), Some(y)) = (parts.get(1).and_then(|v| v.parse::<f64>().ok()), parts.get(2).and_then(|v| v.parse::<f64>().ok())) else { return };
        // The pick's reach: a share of the view's height, as the cloud pick.
        let reach = self.tabs[i].scene.view_state.camera.borrow().ortho_size() as f64 * 2.0 * 0.01;
        let doc = &self.tabs[i].scene.session.document;
        // Measured: a point in no grading asks again without a message.
        let Some(member) = member_at(doc, [x, y], reach) else { return again(self, multiple) };
        // One shown for a record kept as it is cannot be changed, moved or
        // removed: said, and the prompt again.
        if matches!(what, AtFor::Delete | AtFor::Edit | AtFor::Editor | AtFor::ChangeGroup) && grading::kept_as_record(doc, member) {
            self.command_line.push_error(&crate::t!(grading::KEPT_REFUSAL));
            return again(self, multiple);
        }
        let link = doc.get_entity(member).and_then(grading::link_of);
        match what {
            AtFor::Delete => {
                self.push_undo_snapshot(i, "DELETEGRADING");
                let doc = &mut self.tabs[i].scene.session.document;
                match grading::delete(doc, member) {
                    Ok(()) => {
                        self.tabs[i].dirty = true;
                        self.tabs[i].scene.bump_geometry();
                        self.grading_modified();
                    }
                    Err(e) => {
                        self.discard_last_undo_entry(i);
                        self.command_line.push_error(&crate::t!(&e));
                    }
                }
                again(self, false);
            }
            AtFor::Edit => match link.as_ref().and_then(|l| self.criteria_of_link(l)) {
                Some(c) => {
                    let d = self.grading_doc();
                    let command = CreateGradingCommand::new(c, d.precision, d.unit).editing(member.value());
                    self.run_grading_command(i, Box::new(command));
                }
                None => again(self, false),
            },
            AtFor::Copy => match link.as_ref().and_then(|l| self.criteria_of_link(l)) {
                Some(c) => {
                    // A Create Transition before it leaves its points behind.
                    self.dialogs.grading_dialogs.transition = false;
                    self.dialogs.grading_dialogs.points_from = None;
                    self.command_line.push_output(&crate::tf!("Grading Criteria:  {}", c.name));
                    self.dialogs.grading_dialogs.copying = Some(c);
                    self.grading_prompts(|c| c);
                }
                None => again(self, false),
            },
            AtFor::Properties => match link {
                Some(l) => self.open_grading_props(member, &l),
                None => again(self, false),
            },
            AtFor::Editor => match link.filter(|l| !matches!(l.spec.target, grading::Target::Transition(..) | grading::Target::Ramp(..))) {
                Some(_) => self.open_grading_editor(member),
                None => again(self, false),
            },
            AtFor::ChangeGroup => {
                let picked = &mut self.dialogs.grading_dialogs.picked;
                if !picked.contains(&member) {
                    picked.push(member);
                }
                match multiple {
                    true => again(self, true),
                    false => {
                        self.dialogs.grading_dialogs.then = Some(Then::ChangeGroup);
                        self.open_select_grading_group();
                    }
                }
            }
        }
    }

    /// Change Grading Group's OK: the gradings picked join `group`.
    fn grading_change_group(&mut self, group: u64) {
        let i = self.active_tab;
        let picked = std::mem::take(&mut self.dialogs.grading_dialogs.picked);
        self.push_undo_snapshot(i, "CHANGEGRADINGGROUP");
        let doc = &mut self.tabs[i].scene.session.document;
        // Each is checked before it moves; one refused leaves the others
        // moved (undone as one step).
        let failed = picked.iter().find_map(|h| grading::move_to_group(doc, *h, Handle::new(group)).err());
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.grading_modified();
        if let Some(e) = failed {
            self.command_line.push_error(&e);
        }
    }

    /// Create Transition's values given (`P0`: at the start, `S`: at the
    /// end): a start in a grading splits it there; else the end is asked,
    /// then the piece from the start's values to the end's is made (all
    /// measured); then "Select the feature:" again.
    fn grading_transition_values(&mut self, link: grading::Link, kind: &str, side: [f64; 2], typed: [f64; 4], criteria: &Criteria) {
        let i = self.active_tab;
        let here = link.spec.range.map(|r| r.0).unwrap_or_default();
        let doc = &self.tabs[i].scene.session.document;
        if kind == "P0" && grading::grading_round(doc, link.footprint, link.spec.side, here).is_none() {
            let (previous, following) = grading::neighbours(doc, link.footprint, link.spec.side, here);
            let mut given = criteria.clone();
            given.value = typed[0];
            (given.cut.ratio, given.fill.ratio, given.slope.ratio) = (typed[1], typed[2], typed[3]);
            (given.cut.grade, given.fill.grade, given.slope.grade) = (link.grades[0], link.grades[1], link.grades[2]);
            let footprint = link.footprint.value();
            self.dialogs.grading_dialogs.points_from = Some(PointsFrom { link, criteria: given, previous, following, end: None });
            self.command_line.push_output(&crate::tf!("Grading Criteria:  {}", criteria.name));
            return self.grading_prompts(|c| c.with_footprint(footprint).at_side(glam::DVec3::new(side[0], side[1], 0.0), true).at_end_point());
        }
        let from = self.dialogs.grading_dialogs.points_from.take();
        // The pieces: the split's new values, or the start's and the end's.
        let worked: Result<Vec<grading::Link>, String> = match (kind, &from) {
            ("S", Some(f)) => (|| {
                let (lo, hi) = link.spec.range.ok_or("the transition has no end")?;
                let start = f.link.spec.range.map_or(lo, |r| r.0);
                let end = if (start - lo).abs() <= (start - hi).abs() { hi } else { lo };
                Ok(vec![ramp(&link, grading::values_at(doc, &f.link, start)?, grading::values_at(doc, &link, end)?)])
            })(),
            ("P0", _) => grading::values_at(doc, &link, here).map(|v| vec![ramp(&link, v, v)]),
            _ => Ok(Vec::new()),
        };
        self.make_transition(worked, kind == "P0");
    }

    /// Create Transition's end asked again after Select a Grading Criteria:
    /// "Grading Criteria:  <the end's criteria>", then the end's prompt.
    fn grading_end_again(&mut self, footprint: u64, side: [i64; 2]) {
        let chosen = self.dialogs.grading_dialogs.points_from.as_ref().and_then(|f| f.end.as_ref().map(|c| c.name.clone()));
        let name = chosen.unwrap_or_else(|| self.grading_doc().current().map(|c| c.name.clone()).unwrap_or_default());
        self.command_line.push_output(&crate::tf!("Grading Criteria:  {}", name));
        let side = glam::DVec3::new(side[0] as f64 / 1000.0, side[1] as f64 / 1000.0, 0.0);
        self.grading_prompts(|c| c.with_footprint(footprint).at_side(side, true).at_end_point());
    }

    /// Create Transition's Next, Previous or Both (`TO <N|P|B> <footprint>
    /// <side x> <side y>`): the pieces from the start's values to the
    /// grading after it, from the grading before it, or both, made at once
    /// (measured: Previous).
    fn grading_transition_to(&mut self, args: &str) {
        let i = self.active_tab;
        let which = args.split_whitespace().next().unwrap_or_default();
        let Some(from) = self.dialogs.grading_dialogs.points_from.take() else { return };
        let doc = &self.tabs[i].scene.session.document;
        let start = from.link.spec.range.map_or(0.0, |r| r.0);
        let end_of = |near: Option<(Handle, f64)>| -> Result<[f64; 3], String> {
            let (h, at) = near.ok_or("there is no grading there")?;
            let l = doc.get_entity(h).and_then(grading::link_of).ok_or("the grading is gone")?;
            grading::values_at(doc, &l, at)
        };
        let worked: Result<Vec<grading::Link>, String> = (|| {
            let a = grading::values_at(doc, &from.link, start)?;
            let mut pieces = Vec::new();
            if matches!(which, "P" | "B") {
                pieces.push(ramp(&from.link, end_of(from.previous)?, a));
            }
            if matches!(which, "N" | "B") {
                pieces.push(ramp(&from.link, a, end_of(from.following)?));
            }
            Ok(pieces)
        })();
        self.make_transition(worked, false);
    }

    /// Makes Create Transition's pieces (`split`: the start's values split
    /// the grading there), then "Select the feature:" again.
    fn make_transition(&mut self, worked: Result<Vec<grading::Link>, String>, split: bool) {
        let i = self.active_tab;
        self.dialogs.grading_dialogs.transition = false;
        self.dialogs.grading_dialogs.points_from = None;
        let layer = self.grading_doc().layer.clone();
        let made = match worked {
            Ok(pieces) if !pieces.is_empty() => {
                self.push_undo_snapshot(i, "CREATEGRADINGTRANSITION");
                let done = match self.ensure_layer(i, &layer) {
                    false => Err(crate::t!("The layer cannot be made.").into_owned()),
                    true => {
                        let doc = &mut self.tabs[i].scene.session.document;
                        pieces.into_iter().try_fold(false, |_, p| match (split, p.spec.target) {
                            (true, grading::Target::Ramp(v, _)) => grading::split_at(doc, p.footprint, p.spec.side, v, &layer).map(|m| !m.is_empty()),
                            _ => grading::create(doc, p, &layer).map(|_| true),
                        })
                    }
                };
                if !matches!(done, Ok(true)) {
                    self.discard_last_undo_entry(i);
                }
                done
            }
            Ok(_) => Ok(false),
            Err(e) => Err(e),
        };
        match made {
            Ok(true) => {
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                self.grading_modified();
            }
            Ok(false) => {}
            Err(e) => self.command_line.push_error(&e),
        }
        self.run_grading_command(i, Box::new(GradingTransitionCommand::new()));
    }

    /// CREATEGRADINGTRANSITION: needs a group, as Create Grading.
    pub(in crate::app) fn start_grading_transition(&mut self) {
        // A Copy Create Grading before it leaves its source behind.
        self.dialogs.grading_dialogs.copying = None;
        self.dialogs.grading_dialogs.transition = false;
        self.dialogs.grading_dialogs.points_from = None;
        if self.grading_group().is_none() {
            self.dialogs.grading_dialogs.then = Some(Then::Transition);
            return self.open_create_grading_group();
        }
        let i = self.active_tab;
        self.run_grading_command(i, Box::new(GradingTransitionCommand::new()));
    }

    /// Create Transition's feature (`F …`) or location (`L <footprint> <x>
    /// <y>`): the gap round the location filled, then "Select the
    /// feature:" again (measured; no values asked, none told when there is
    /// no gap).
    fn grading_transition(&mut self, args: &str) {
        let i = self.active_tab;
        let (kind, rest) = args.trim().split_once(' ').unwrap_or((args.trim(), ""));
        if kind == "P" {
            // Points: the side, then a start and an end with their values.
            let Some(footprint) = u64::from_str_radix(rest.trim(), 16).ok() else { return };
            self.dialogs.grading_dialogs.transition = true;
            self.dialogs.grading_dialogs.points_from = None;
            return self.grading_prompts(|c| c.with_footprint(footprint));
        }
        if kind == "TO" {
            return self.grading_transition_to(rest);
        }
        if kind == "CR" {
            // Select a Grading Criteria, the current set and criteria chosen.
            let parts: Vec<f64> = rest.split_whitespace().skip(1).filter_map(|v| v.parse().ok()).collect();
            let footprint = rest.split_whitespace().next().and_then(|h| u64::from_str_radix(h, 16).ok());
            let (Some(footprint), &[x, y]) = (footprint, &parts[..]) else { return };
            let d = self.grading_doc();
            let mut w = EndCriteriaWindow { sets: d.sets.iter().map(|s| (s.0.clone(), s.1.iter().map(|c| c.name.clone()).collect())).collect(), set: d.set, criteria: d.criteria };
            // The criteria chosen before for this end shows chosen.
            if let Some(name) = self.dialogs.grading_dialogs.points_from.as_ref().and_then(|f| f.end.as_ref()).map(|c| c.name.clone()) {
                w.criteria = w.sets.get(w.set).and_then(|s| s.1.iter().position(|n| *n == name)).unwrap_or(w.criteria);
            }
            self.dialogs.grading_dialogs.then = Some(Then::EndCriteria(footprint, [(x * 1000.0).round() as i64, (y * 1000.0).round() as i64]));
            return self.grading_window(GradingWindow::EndCriteria(w));
        }
        if kind == "F" {
            self.dialogs.grading_dialogs.transition = false;
            self.dialogs.grading_dialogs.points_from = None;
            let gap = self.picked_footprint(rest).map(|h| (h, grading::has_gap(&self.tabs[i].scene.session.document, h)));
            // Measured: with no gap between two gradings the side is asked at once.
            if let Some((h, false)) = gap {
                self.dialogs.grading_dialogs.transition = true;
                return self.grading_prompts(|c| c.with_footprint(h.value()));
            }
            let command = match gap.map(|g| g.0) {
                Some(h) => GradingTransitionCommand::with_footprint(h.value()),
                None => {
                    self.command_line.push_error(&crate::t!("*Invalid selection*"));
                    self.command_line.push_output(&crate::t!("Expects a point or Last/FIlter"));
                    GradingTransitionCommand::new()
                }
            };
            return self.run_grading_command(i, Box::new(command));
        }
        let parts: Vec<&str> = rest.split_whitespace().collect();
        let num = |k: usize| parts.get(k).and_then(|v| v.parse::<f64>().ok());
        let (Some(footprint), Some(x), Some(y), Some(group)) = (parts.first().and_then(|h| u64::from_str_radix(h, 16).ok()).map(Handle::new), num(1), num(2), self.grading_group()) else { return };
        let layer = self.grading_doc().layer.clone();
        let doc = &self.tabs[i].scene.session.document;
        let gap = grading::side_of(doc, footprint, [x, y]).zip(grading::chainage_of(doc, footprint, [x, y])).and_then(|(side, c)| grading::gap_at(doc, footprint, side, c).map(|g| (side, g)));
        let first = gap.and_then(|(_, (a, ..))| doc.get_entity(a).and_then(grading::link_of));
        if let (Some((side, (a, b, lo, hi))), Some(first)) = (gap, first) {
            let spec = grading::Spec { target: grading::Target::Transition(a, b), side, range: Some((lo, hi)), ..first.spec };
            let link = grading::Link { footprint, group: Handle::new(group), spec, kept: None, ..first };
            self.push_undo_snapshot(i, "CREATEGRADINGTRANSITION");
            let made = self.ensure_layer(i, &layer) && {
                let doc = &mut self.tabs[i].scene.session.document;
                match grading::create(doc, link, &layer) {
                    Ok(_) => true,
                    Err(e) => {
                        self.command_line.push_error(&crate::t!(&e));
                        false
                    }
                }
            };
            match made {
                true => {
                    self.tabs[i].dirty = true;
                    self.tabs[i].scene.bump_geometry();
                    self.grading_modified();
                }
                false => self.discard_last_undo_entry(i),
            }
        }
        self.run_grading_command(i, Box::new(GradingTransitionCommand::new()));
    }

    /// A window's pick in the drawing (`what` and the handle; none: back
    /// unchanged).
    fn grading_pick(&mut self, args: &str) {
        let what = args.split_whitespace().next().unwrap_or_default().to_string();
        let i = self.active_tab;
        let picked = self.grading_picked_object(args);
        if (what == "cutstyle" || what == "fillstyle") && args.split_whitespace().nth(1) == Some("SITE") {
            self.dialogs.grading_dialogs.then = Some(Then::StylePick(what == "fillstyle"));
            return self.open_select_grading_group();
        }
        if what == "elevations" {
            if let Some(h) = picked {
                self.open_elevation_editor(Handle::new(h));
            }
            return;
        }
        // Insert Elevation Point's point: Insert PVI at its station.
        if what == "elevpoint" {
            let mut xy = args.split_whitespace().skip(2).filter_map(|v| v.parse::<f64>().ok());
            if let (Some(x), Some(y)) = (xy.next(), xy.next()) {
                self.elevation_insert_at(x, y);
            }
            return;
        }
        if what == "relsurface" {
            let doc = &self.tabs[i].scene.session.document;
            if let Some(h) = picked.filter(|h| tin_surfaces(doc).iter().any(|s| s.1 == *h)) {
                self.dialogs.grading_dialogs.elevations.relative = Some(h);
            }
            return;
        }
        if what == "features" {
            // Selection's footprints: those of the group's gradings.
            let group = self.grading_group().map(Handle::new);
            let doc = &self.tabs[i].scene.session.document;
            let Some(h) = picked else { return };
            let ours = grading::members_of(doc, group.unwrap_or(Handle::NULL)).iter().filter_map(|m| doc.get_entity(*m).and_then(grading::link_of)).any(|l| l.footprint.value() == h);
            let selected = &mut self.dialogs.grading_dialogs.volume.selected;
            if ours && !selected.contains(&h) {
                selected.push(h);
            }
            return self.run_grading_command(i, Box::new(GradingPickCommand::new("features")));
        }
        let doc = &self.tabs[i].scene.session.document;
        let entity = picked.and_then(|h| doc.get_entity(Handle::new(h)));
        // The group a grading or an infill belongs to.
        let group_of = |e: &document::EntityType| grading::link_of(e).map(|l| l.group).or_else(|| grading::infill_of(e).map(|f| f.group));
        if what == "criteria" {
            if let Some(name) = entity.and_then(grading::link_of).map(|l| l.criteria) {
                let d = self.grading_doc();
                if let Some(k) = d.sets.get(d.set).and_then(|s| s.1.iter().position(|c| c.name == name)) {
                    d.criteria = k;
                    d.edits.clear();
                    self.grading_keep_criteria();
                }
            }
            return;
        }
        let site = entity.and_then(|e| match group_of(e) {
            Some(g) => groups(doc).into_iter().find(|x| x.1 == g.value()).and_then(|x| site_of(doc, x.2)),
            None => site_of(doc, Some(e.common().handle.value())),
        });
        let group = entity.and_then(group_of).map(|g| g.value());
        let surface = entity.and_then(arch_entity).filter(|a| a.dxf_name == "AECC_TIN_SURFACE").and(picked);
        // The pallet's style list: the picked grading's style.
        if let Some(k) = self.dialogs.grading_dialogs.tools.style_pick.take().filter(|_| what == "cutstyle" || what == "fillstyle") {
            if let Some(style) = picked_style(doc, entity) {
                self.grading_doc().styles[usize::from(k.min(2))] = Some(style);
            }
            return;
        }
        match self.dialogs.grading_dialogs.windows.last_mut() {
            Some(GradingWindow::SelectGroup(w)) => match what.as_str() {
                "site" => {
                    if let Some(k) = site.and_then(|s| w.sites.iter().position(|x| x.0 == s)) {
                        w.site = k;
                        w.group = 0;
                    }
                }
                _ => {
                    if let Some((s, g)) = w.sites.iter().enumerate().find_map(|(s, x)| x.1.iter().position(|y| Some(y.1) == group).map(|g| (s, g))) {
                        w.site = s;
                        w.group = g;
                    }
                }
            },
            Some(GradingWindow::SelectSurface(w)) => {
                if let Some(k) = w.surfaces.iter().position(|s| Some(s.1) == surface) {
                    w.surface = k;
                }
            }
            Some(GradingWindow::FromSurface(w)) => {
                if let Some(k) = w.surfaces.iter().position(|s| Some(s.1) == surface) {
                    w.surface = k;
                }
            }
            // A style list's Pick from Drawing: the picked grading's style.
            Some(GradingWindow::InfillStyle(w)) if what == "cutstyle" => {
                if let Some(k) = picked_style(doc, entity).and_then(|l| w.styles.iter().position(|s| *s == l)) {
                    w.style = k;
                }
            }
            Some(GradingWindow::GradingProps(w)) if what == "cutstyle" || what == "fillstyle" => {
                let fill = usize::from(what == "fillstyle");
                if let Some(k) = picked_style(doc, entity).and_then(|l| w.styles.iter().position(|s| *s == l)) {
                    *if fill == 1 { &mut w.fill_style } else { &mut w.cut_style } = k;
                }
            }
            Some(GradingWindow::GradingProps(w)) => {
                if let Some(k) = w.groups.iter().position(|g| Some(g.1) == group) {
                    w.group = k;
                }
            }
            Some(GradingWindow::GroupProps(w)) => {
                if let Some(k) = w.surfaces.iter().position(|s| Some(s.1) == surface) {
                    w.base = k;
                }
            }
            // The surface style list's Pick from Drawing: the picked
            // surface's style.
            Some(GradingWindow::CreateGroup(w)) if what == "surfstyle" => {
                if let Some(k) = surface.and_then(|s| c3d::surface_style(doc, Handle::new(s))).and_then(|st| w.styles.iter().position(|x| x.1 == st.value())) {
                    w.style = k;
                }
            }
            Some(GradingWindow::CreateGroup(w)) => {
                if let Some(k) = w.surfaces.iter().position(|s| Some(s.1) == surface) {
                    w.base = k;
                }
            }
            _ => {}
        }
        if !self.dialogs.grading_dialogs.windows.is_empty() {
            self.active_modal = Some(ModalKind::Grading);
        }
    }

    /// The object a pick names: its handle, or the one at a point (`@ x y`).
    fn grading_picked_object(&self, args: &str) -> Option<u64> {
        let mut parts = args.split_whitespace();
        let what = parts.next().unwrap_or_default();
        let i = self.active_tab;
        match parts.next() {
            // A point in one of the group's gradings.
            Some("@") => {
                let mut xy = parts.filter_map(|v| v.parse::<f64>().ok());
                let reach = self.tabs[i].scene.view_state.camera.borrow().ortho_size() as f64 * 2.0 * 0.01;
                let doc = &self.tabs[i].scene.session.document;
                let tolerance = self.tabs[i].scene.world_per_pixel().map_or(0.0, |w| w as f64) * 5.0;
                xy.next()
                    .zip(xy.next())
                    .and_then(|(x, y)| match what {
                        // A point on the line picks it.
                        "elevations" => grading::footprint_at(doc, [x, y], tolerance.max(1e-6)),
                        // A style is read from a drawing's own record too, by the
                        // face it holds; the other picks change what they pick.
                        "cutstyle" | "fillstyle" => member_at(doc, [x, y], reach).or_else(|| grading::record_at(doc, [x, y])),
                        _ => member_at(doc, [x, y], reach),
                    })
                    .map(|h| h.value())
            }
            h => h.and_then(|h| u64::from_str_radix(h, 16).ok()),
        }
    }

    /// The window steps aside while `what` is picked in the drawing.
    fn grading_pick_start(&mut self, what: &'static str) {
        let i = self.active_tab;
        self.active_modal = None;
        self.run_grading_command(i, Box::new(GradingPickCommand::new(what)));
    }

    /// A pallet button (or `_GRADINGTOOLS_BUTTON <id>`).
    pub(in crate::app) fn grading_button(&mut self, id: &str) -> Task<Message> {
        let i = self.active_tab;
        match id {
            "GROUP" => self.open_select_grading_group(),
            "VGROUP" => {
                self.dialogs.grading_dialogs.then = Some(Then::Volume);
                self.open_select_grading_group();
            }
            "SURFACE" => self.open_select_surface(),
            "LAYER" => {
                let layer = self.grading_doc().layer.clone();
                self.grading_window(GradingWindow::Layer(LayerWindow { layer, step: None }));
            }
            "SET" => {
                let d = self.grading_doc();
                let w = CriteriaSetWindow { sets: d.sets.iter().map(|s| s.0.clone()).collect(), set: d.set };
                self.grading_window(GradingWindow::CriteriaSet(w));
            }
            "CRITERIAEDIT" | "CRITERIANEW" | "CRITERIACOPY" => {
                let d = self.grading_doc();
                let Some(current) = d.current().cloned() else { return Task::none() };
                let taken: Vec<String> = d.sets.get(d.set).map(|s| s.1.iter().map(|c| c.name.clone()).collect()).unwrap_or_default();
                let free = |base: &str| (1..).map(|n| format!("{base} ({n})")).find(|n| !taken.contains(n)).unwrap_or_default();
                let (precision, unit) = (d.precision, d.unit);
                let mut criteria = match id {
                    "CRITERIANEW" => Criteria::basic(&free("Criteria"), CriteriaTarget::Distance, 1.0),
                    "CRITERIACOPY" => Criteria { name: free(&current.name), record: None, ..current.clone() },
                    _ => current,
                };
                if id != "CRITERIAEDIT" {
                    let (user, now) = (crate::app::commands::parcels::user_name(), crate::app::commands::parcels::local_stamp(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs_f64())));
                    criteria.created_by = user.clone();
                    criteria.created = now.clone();
                    criteria.modified_by = user;
                    criteria.modified = now;
                }
                let w = CriteriaWindow { criteria, new: id != "CRITERIAEDIT", edits: Vec::new(), precision, unit, error: None };
                self.grading_window(GradingWindow::Criteria(w));
            }
            "CRITERIAPICK" => self.grading_pick_start("criteria"),
            // The Grading Elevation Editor's controls by name (automation).
            _ if id.starts_with("ELEV=") => {
                let (name, arg) = id["ELEV=".len()..].split_once(' ').unwrap_or((&id["ELEV=".len()..], ""));
                let k = arg.split_whitespace().next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
                let m = match name {
                    "ROW" => ElevationMsg::Row(k),
                    "VALUE" => ElevationMsg::Value(k, arg.split_once(' ').map_or("", |x| x.1).into()),
                    "UP" => ElevationMsg::Step(true),
                    "DOWN" => ElevationMsg::Step(false),
                    "INCREMENT" => ElevationMsg::Increment(arg.into()),
                    "FLATTEN" => ElevationMsg::Flatten,
                    "DELETE" => ElevationMsg::Delete,
                    "SURFACE" => ElevationMsg::FromSurface,
                    "REVERSE" => ElevationMsg::Reverse,
                    "BREAKS" => ElevationMsg::Breaks(arg == "on"),
                    "ZOOM" => ElevationMsg::Zoom,
                    "QUICKPROFILE" => ElevationMsg::QuickProfile,
                    "RAISELOWER" => ElevationMsg::RaiseLower,
                    "RAISELOWERTEXT" => ElevationMsg::RaiseLowerText(arg.into()),
                    "RAISELOWERAPPLY" => ElevationMsg::RaiseLowerApply,
                    "SETINCREMENT" => ElevationMsg::SetIncrement,
                    "INSERT" => ElevationMsg::Insert,
                    "RELATIVE" => ElevationMsg::Relative(arg.into()),
                    "PICKRELATIVE" => ElevationMsg::PickRelative,
                    // The panel's close button.
                    "CLOSE" => return self.dock_set_open(PanelId::GradingElevationEditor, false),
                    // `GRADEAHEAD <row> <grade>` / `GRADEBACK <row> <grade>`: typed, then Enter.
                    "GRADEAHEAD" | "GRADEBACK" => {
                        let ahead = name == "GRADEAHEAD";
                        self.on_elevation_editor(ElevationMsg::Grade(k, ahead, arg.split_once(' ').map_or("", |x| x.1).into()));
                        ElevationMsg::GradeApply(k, ahead)
                    }
                    _ => ElevationMsg::Unselect,
                };
                // As a click does: the marks follow.
                return self.on_grading_dialog(G::Elevation(m));
            }
            // `CRITERIA=<name>`: the criteria list's choice.
            _ if id.starts_with("CRITERIA=") => return self.on_grading_dialog(G::PickCriteria(id["CRITERIA=".len()..].into())),
            "CREATE" => self.start_create_grading(),
            "COPYCREATE" => self.start_grading_at(AtFor::Copy),
            "TRANSITION" => self.start_grading_transition(),
            "INFILL" => self.start_grading_infill(),
            "EDIT" => self.start_grading_at(AtFor::Edit),
            "DELETE" => self.start_grading_at(AtFor::Delete),
            "CHANGEGROUP" => self.start_grading_at(AtFor::ChangeGroup),
            "EDITOR" => self.start_grading_at(AtFor::Editor),
            "PROPS" => self.start_grading_at(AtFor::Properties),
            "ELEVEDITOR" => self.start_elevation_editor(),
            "GROUPPROPS" => match self.grading_group() {
                Some(g) => self.open_group_props(g),
                None => self.start_group_props(),
            },
            "SELECTION" => {
                self.dialogs.grading_dialogs.volume.selected.clear();
                self.run_grading_command(i, Box::new(GradingPickCommand::new("features")));
            }
            "VOLUME" => self.open_grading_volume_tools(),
            "VSELECTION" => self.dialogs.grading_dialogs.volume.selection = true,
            "DETACHED" => self.start_detached_grading_surface(),
            "EXPAND" => {
                let d = self.grading_doc();
                d.expanded = !d.expanded;
            }
            "VEXPAND" => {
                let v = &mut self.dialogs.grading_dialogs.volume;
                v.expanded = !v.expanded;
                let expanded = v.expanded;
                let id = PanelId::GradingVolumeTools;
                if let Some(f) = self.dock_ui.dock.float_rect(id) {
                    self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(id, f.x, f.y, f.w, if expanded { 330.0 } else { VOLUME_COLLAPSED_HEIGHT }));
                }
            }
            "RAISE" => self.grading_raise(true),
            "LOWER" => self.grading_raise(false),
            "BALANCE" => {
                if self.grading_group().is_some() {
                    let zero = volume_text(&self.tabs[i].scene.session.document, 0.0);
                    self.grading_window(GradingWindow::AutoBalance(AutoBalanceWindow { required: zero, error: None }));
                }
            }
            _ => self.command_line.push_error(&crate::tf!("{}: not yet implemented.", button_label(id))),
        }
        Task::none()
    }

    /// A criteria of the drawing: its values written to its record (its
    /// locks and formats are not: the codec keeps no writer for them), as
    /// a step of its own when `undo`.
    fn write_criteria(&mut self, c: &Criteria, undo: bool) {
        let Some(record) = c.record else { return };
        let i = self.active_tab;
        let values = c3d::create::GradingCriteriaValues {
            elevation: (c.target == CriteriaTarget::Elevation).then_some(c.value),
            relative_elevation: (c.target == CriteriaTarget::RelativeElevation).then_some(c.value),
            distance: (c.target == CriteriaTarget::Distance).then_some(c.value),
            slope: (!c.target.cut_fill()).then_some(1.0 / c.slope.ratio),
            cut_slope: c.target.cut_fill().then_some(1.0 / c.cut.ratio),
            fill_slope: c.target.cut_fill().then_some(1.0 / c.fill.ratio),
            target_surface: None,
        };
        // The formats, search order, corner overlap and locks that changed
        // from the record's.
        let stored = self.tabs[i].scene.session.document.objects.get(&Handle::new(record)).and_then(arch).and_then(|a| a.grading_criteria());
        let mut flags = c3d::create::GradingCriteriaFlags::default();
        if let Some(g) = &stored {
            let was = criteria_of(c.name.clone(), record, g);
            let changed = |a: i32, b: i32| (a != b).then_some(a);
            let format = |s: &Slope| i32::from(s.grade);
            if c.target.cut_fill() {
                flags.cut_slope_format = changed(format(&c.cut), format(&was.cut));
                flags.fill_slope_format = changed(format(&c.fill), format(&was.fill));
            } else {
                flags.slope_format = changed(format(&c.slope), format(&was.slope));
            }
            if c.target == CriteriaTarget::Surface {
                flags.search_order = changed(i32::from(!c.cut_first), i32::from(!was.cut_first));
            }
            flags.interior_corner_overlap = changed(c.overlap as i32, was.overlap as i32);
            let value_key = match c.target {
                CriteriaTarget::Elevation => Some(0x3002),
                CriteriaTarget::RelativeElevation => Some(0x3003),
                CriteriaTarget::Distance => Some(0x3004),
                CriteriaTarget::Surface => None,
            };
            let slopes: &[(u16, u16, &Slope, &Slope)] = match c.target.cut_fill() {
                true => &[(0x3100, 0x3102, &c.cut, &was.cut), (0x3110, 0x3112, &c.fill, &was.fill)],
                false => &[(0x3120, 0x3122, &c.slope, &was.slope)],
            };
            let mut locks = vec![(value_key, c.value_locked, was.value_locked), (Some(0x3060), c.overlap_locked, was.overlap_locked)];
            if c.target == CriteriaTarget::Surface {
                locks.push((Some(0x3090), c.search_locked, was.search_locked));
            }
            for (f, v, now, before) in slopes {
                locks.push((Some(*f), now.format_locked, before.format_locked));
                locks.push((Some(*v), now.value_locked, before.value_locked));
            }
            flags.locks = locks.into_iter().filter_map(|(k, now, before)| k.filter(|_| now != before).map(|k| (k, now))).collect();
        }
        if undo {
            self.push_undo_snapshot(i, "GRADINGTOOLS");
        }
        let doc = &mut self.tabs[i].scene.session.document;
        let result = c3d::create::set_grading_criteria_values(doc, Handle::new(record), &values).and_then(|()| match flags == c3d::create::GradingCriteriaFlags::default() {
            true => Ok(()),
            false => c3d::create::set_grading_criteria_flags(doc, Handle::new(record), &flags),
        });
        match result {
            Ok(()) => self.tabs[i].dirty = true,
            Err(e) => {
                if undo {
                    self.discard_last_undo_entry(i);
                }
                self.command_line.push_error(&e.to_string());
            }
        }
    }

    /// The Name Template and Object Layer steps (the Surfaces menu's) of
    /// Create Grading Group and the grading layer window.
    pub(in crate::app) fn grading_surface_step(&mut self, message: M) -> Task<Message> {
        let i = self.active_tab;
        let layers = matches!(message, M::OpenLayerList).then(|| layer_colours(&self.tabs[i].scene.session.document));
        let top = self.dialogs.grading_dialogs.windows.last_mut();
        let mut resized = false;
        match top {
            Some(GradingWindow::CreateGroup(w)) => {
                let Some(step) = w.name_step.as_mut() else { return Task::none() };
                match message {
                    M::NameText(s) => step.text = s,
                    M::InsertCounter => step.text.push_str(NEXT_COUNTER),
                    M::NumberStyle(k) => step.style = k,
                    M::NameStart(s) => step.start = s,
                    M::NameIncrement(s) => step.increment = s,
                    M::NameOk => {
                        let count = |s: &str| crate::entities::common::parse_typed_count(s);
                        match (count(&step.start), count(&step.increment)) {
                            (Some(start), Some(increment)) if increment > 0 && !step.text.trim().is_empty() => {
                                w.name = step.text.clone();
                                w.number_style = step.style;
                                w.start = start;
                                w.increment = increment;
                                w.name_step = None;
                                resized = true;
                            }
                            _ => w.error = Some(crate::t!("The name template needs a name, a starting number and an increment of 1 or more.").into_owned()),
                        }
                    }
                    M::NameCancel => {
                        w.name_step = None;
                        resized = true;
                    }
                    _ => {}
                }
            }
            Some(GradingWindow::Layer(w)) => {
                let Some(step) = w.step.as_mut() else { return Task::none() };
                match message {
                    M::LayerModifier(m) => step.modifier = m,
                    M::LayerValue(v) => step.value = v,
                    M::LayerOk => {
                        w.layer = crate::ui::window::surface_dialogs::object_layer(&step.base, step.modifier, &step.value);
                        w.step = None;
                        resized = true;
                    }
                    M::LayerCancel => {
                        w.step = None;
                        resized = true;
                    }
                    M::OpenLayerList => {
                        let layers = layers.unwrap_or_default();
                        let picked = layers.iter().position(|l| l.0.eq_ignore_ascii_case(&step.base)).unwrap_or(0);
                        step.list = Some(LayerList { layers, picked, new_name: String::new() });
                        resized = true;
                    }
                    M::LayerPick(k) => step.list.iter_mut().for_each(|l| l.picked = k),
                    M::LayerNewName(s) => step.list.iter_mut().for_each(|l| l.new_name = s.clone()),
                    M::LayerNew => step.list.iter_mut().for_each(new_layer),
                    M::LayerListOk => {
                        if let Some(l) = step.list.take() {
                            if let Some(row) = l.layers.get(l.picked) {
                                step.base = row.0.clone();
                            }
                        }
                        resized = true;
                    }
                    M::LayerListCancel => {
                        step.list = None;
                        resized = true;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if resized {
            self.reset_modal_geometry();
            self.active_modal = Some(ModalKind::Grading);
        }
        Task::none()
    }

    /// GRADINGGROUPPROPERTIES from the command: Select Grading Group first
    /// (measured).
    pub(in crate::app) fn start_group_props(&mut self) {
        self.dialogs.grading_dialogs.then = Some(Then::GroupProps);
        self.open_select_grading_group();
    }

    /// Grading Group Properties of `group`.
    pub(in crate::app) fn open_group_props(&mut self, group: u64) {
        let i = self.active_tab;
        let undo_depth = self.tabs[i].history.undo_stack.len();
        let unit = self.grading_doc().unit;
        let doc = &self.tabs[i].scene.session.document;
        let g = Handle::new(group);
        let (surface, base) = grading::group_surfaces(doc, g);
        let shown = match surface {
            Some(_) => grading::tessellation_of(doc, g),
            None => grading::group_settings(doc, g).map_or((0.0, 0.0), |s| (s.spacing, s.angle)),
        };
        let surfaces: Vec<(String, u64)> = tin_surfaces(doc).into_iter().map(|s| (s.0, s.1)).collect();
        // What the group's gradings use, by name with how many.
        let (mut gradings, mut criteria, mut targets, mut styles) = (0, Vec::<(String, usize)>::new(), Vec::<String>::new(), Vec::<(String, usize)>::new());
        let count = |list: &mut Vec<(String, usize)>, name: &str| match list.iter_mut().find(|x| x.0 == name) {
            Some(x) => x.1 += 1,
            None => list.push((name.to_string(), 1)),
        };
        for link in grading::members_of(doc, g).iter().filter_map(|m| doc.get_entity(*m).and_then(grading::link_of)) {
            gradings += 1;
            count(&mut criteria, &link.criteria);
            // Measured: Styles Used counts each grading's style (the cut
            // style), not its fill style.
            if let Some(s) = link.styles.first().filter(|s| !s.is_empty()) {
                count(&mut styles, s);
            }
            if let grading::Target::Surface(s) = link.spec.target {
                let name = surface_text(doc, Some(s.value()));
                if !name.is_empty() && !targets.contains(&name) {
                    targets.push(name);
                }
            }
        }
        // Measured: a grading made elsewhere and kept as its record counts
        // as one too, with the criteria, style and target it was made with.
        for (c, style, target) in grading::record_uses(doc, g) {
            gradings += 1;
            count(&mut criteria, &c);
            if !style.is_empty() {
                count(&mut styles, &style);
            }
            let name = surface_text(doc, target.map(|t| t.value()));
            if !name.is_empty() && !targets.contains(&name) {
                targets.push(name);
            }
        }
        // Measured: after Gradings, the group's surface, its base and the
        // volumes between them, all five only when the volumes are had (a
        // group with no surface, no base or no graded faces shows none).
        let properties = match (surface, base) {
            (Some(s), Some(b)) => grading::volumes(doc, g, b).map_or(Vec::new(), |(cut, fill)| {
                vec![
                    (crate::t!("Grading Group Surface").into_owned(), surface_text(doc, Some(s.value()))),
                    (crate::t!("Base Surface").into_owned(), surface_text(doc, Some(b.value()))),
                    (crate::t!("Cut Volume").into_owned(), volume_text(doc, cut)),
                    (crate::t!("Fill Volume").into_owned(), volume_text(doc, fill)),
                    (crate::t!("Net Volume").into_owned(), net_text(doc, cut, fill)),
                ]
            }),
            _ => Vec::new(),
        };
        let w = GroupPropsWindow {
            group,
            tab: 0,
            name: group_name(doc, Some(group)),
            written: group_name(doc, Some(group)),
            description: group_description(doc, g),
            surface: surface.map(|s| surface_text(doc, Some(s.value()))),
            // Measured: without a surface the values the group's record
            // keeps show (read only), zero without them.
            spacing: format!("{:.3}{unit}", shown.0),
            // The group keeps the angle in radians; the window shows degrees.
            angle: format!("{:.4} (d)", shown.1.to_degrees()),
            base_on: base.is_some(),
            base: base.and_then(|b| surfaces.iter().position(|s| s.1 == b.value())).unwrap_or(0),
            surfaces,
            gradings,
            properties,
            criteria,
            targets,
            styles,
            undo_depth,
            error: None,
            folds: self.dialogs.grading_dialogs.folds,
        };
        self.grading_window(GradingWindow::GroupProps(w));
    }

    /// Grading Group Properties' Apply (and OK): the name, the description,
    /// the tessellation and the volume base surface written; `false` (the
    /// window stays) when a value does not read.
    fn group_props_apply(&mut self, w: &GroupPropsWindow) -> bool {
        let i = self.active_tab;
        let read = |s: &str| s.trim().trim_end_matches("(d)").trim().trim_end_matches(|c: char| c.is_alphabetic()).trim().parse::<f64>().ok();
        let doc = &self.tabs[i].scene.session.document;
        let g = Handle::new(w.group);
        let (surface, base) = grading::group_surfaces(doc, g);
        let new_base = w.base_on.then(|| w.surfaces.get(w.base).map(|s| Handle::new(s.1))).flatten();
        let described = w.description.trim_end() != group_description(doc, g);
        // A name left as it was stays as stored, spaces and all.
        let old = group_name(doc, Some(w.group));
        // Measured: a new name is trimmed and / \ ; = * ? , " ` turn into
        // underscores before it is checked.
        let name = if w.name == old { old.clone() } else { w.name.trim().chars().map(|c| if "/\\;=*?,\"`".contains(c) { '_' } else { c }).collect() };
        let renamed = name != old;
        if renamed && name.is_empty() {
            return self.group_props_refused(crate::t!("The grading group needs a name.").into_owned());
        }
        if renamed && groups(doc).iter().any(|x| x.1 != w.group && x.0 == name) {
            return self.group_props_refused(crate::t!("A grading group with this name already exists.").into_owned());
        }
        let rename = |doc: &mut document::Document, to: &str| match renamed {
            true => c3d::create::set_grading_group_name(doc, g, to).map_err(|e| e.to_string()),
            false => Ok(()),
        };
        let Some(surface) = surface else {
            // No surface: the description and the base surface are kept
            // with the group.
            if new_base == base && !described && !renamed {
                return true;
            }
            self.push_undo_snapshot(i, "GRADINGGROUPPROPERTIES");
            let doc = &mut self.tabs[i].scene.session.document;
            let kept = grading::group_settings(doc, g).map_or(grading::TESSELLATION, |s| (s.spacing, s.angle));
            let done = rename(doc, &name).and_then(|_| match described {
                true => c3d::create::set_grading_group_settings(doc, g, w.description.trim_end(), kept.0, kept.1).map_err(|e| e.to_string()),
                false => Ok(()),
            });
            return match done.and_then(|_| if new_base == base { Ok(()) } else { grading::set_group_surfaces(doc, g, None, new_base, grading::tessellation_of(doc, g)) }) {
                Ok(()) => {
                    self.tabs[i].dirty = true;
                    true
                }
                Err(e) => {
                    let _ = rename(doc, &old);
                    self.group_props_failed(e)
                }
            };
        };
        let (Some(spacing), Some(angle)) = (read(&w.spacing), read(&w.angle)) else {
            return self.group_props_refused(crate::t!("The tessellation values must be numbers.").into_owned());
        };
        if spacing.is_nan() || spacing <= 0.0 || !(0.0..90.0).contains(&angle) {
            return self.group_props_refused(crate::t!("The tessellation values must be numbers.").into_owned());
        }
        let angle = angle.to_radians();
        if new_base == base && !described && !renamed && grading::tessellation_of(doc, g) == (spacing, angle) {
            return true;
        }
        let retessellated = grading::tessellation_of(doc, g) != (spacing, angle);
        self.push_undo_snapshot(i, "GRADINGGROUPPROPERTIES");
        let doc = &mut self.tabs[i].scene.session.document;
        let recorded = rename(doc, &name).and_then(|_| c3d::create::set_grading_group_settings(doc, g, w.description.trim_end(), spacing, angle).map(|_| ()).map_err(|e| e.to_string()));
        let surfaces = recorded.and_then(|_| grading::set_group_surfaces(doc, g, Some(surface), new_base, (spacing, angle)));
        match surfaces.and_then(|_| if retessellated { grading::rebuild_group_surface(doc, g) } else { Ok(()) }) {
            Ok(()) => {
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                self.grading_modified();
                true
            }
            Err(e) => {
                let _ = rename(doc, &old);
                self.group_props_failed(e)
            }
        }
    }

    /// A write failed after its undo entry was made: the entry goes.
    fn group_props_failed(&mut self, e: String) -> bool {
        self.discard_last_undo_entry(self.active_tab);
        self.group_props_refused(e)
    }

    /// A value is refused before anything is written.
    fn group_props_refused(&mut self, e: String) -> bool {
        if let Some(GradingWindow::GroupProps(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
            w.error = Some(e);
        }
        false
    }

    /// The Grading Editor over `grading`'s values.
    fn open_grading_editor(&mut self, grading: Handle) {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let Some(link) = doc.get_entity(grading).and_then(grading::link_of) else { return };
        let surfaces: Vec<String> = tin_surfaces(doc).into_iter().map(|s| s.0).collect();
        let surface = match link.spec.target {
            grading::Target::Surface(s) => surface_text(doc, Some(s.value())),
            _ => String::new(),
        };
        let values = self.criteria_of_link(&link);
        let d = self.grading_doc();
        let (precision, unit) = (d.precision, d.unit);
        let editor = &mut self.dialogs.grading_dialogs.editor;
        *editor = GradingEditor { open: true, grading: Some(grading.value()), values, surface, surfaces, edits: Vec::new(), precision, unit };
        self.show_grading_editor(PanelId::GradingEditor);
    }

    /// Floats grading pallet `id` at `rect` (x, y, w, h) when no other
    /// floating pallet shown is under it; else below them while the
    /// workspace has room, else exactly over the first it meets: no part of
    /// one is left peeking out behind another. It stays over the drawing:
    /// right of the pallets docked on the left and left of those on the
    /// right, whatever place it was last left at (a place kept from a
    /// session whose left column was narrower would cover the column).
    fn grading_float(&mut self, id: PanelId, (x, mut y, mut w, mut h): (f32, f32, f32, f32)) {
        let right = self.dock_workspace_size().0 - self.dock_strip_width(crate::app::config::DockSide::Right) - self.dock_column_width(crate::app::config::DockSide::Right) - 12.0;
        let x = x.min(right - w).max(self.grading_float_left());
        let others: Vec<crate::ui::dock::FloatPanel> = self.dock_ui.dock.floating.iter().filter(|f| f.id != id && self.dock_panel_visible(f.id)).copied().collect();
        let meets = |x: f32, y: f32, w: f32, h: f32| others.iter().find(|f| f.x < x + w && x < f.x + f.w && f.y < y + h && y < f.y + f.h).copied();
        let mut x = x;
        let first = meets(x, y, w, h);
        let room = self.dock_workspace_size().1;
        while let Some(f) = meets(x, y, w, h) {
            y = f.y + f.h + 8.0;
            if y + h > room {
                let f = first.unwrap_or(f);
                (x, y, w, h) = (f.x, f.y, f.w, f.h.max(h));
                break;
            }
        }
        self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(id, x, y, w, h));
    }

    /// Where a grading pallet first floats: right of the pallets docked on
    /// the left, so it covers none of them.
    fn grading_float_left(&self) -> f32 {
        self.dock_strip_width(crate::app::config::DockSide::Left) + self.dock_column_width(crate::app::config::DockSide::Left) + 12.0
    }

    /// Whether both editors are open, sharing one floating panel.
    fn grading_editors_both(&self) -> bool {
        let g = &self.dialogs.grading_dialogs;
        g.editor.open && g.elevations.open
    }

    /// The Grading Editor or Grading Elevation Editor in front. They share
    /// one floating panel, the other kept as its tab (measured: one
    /// pallet, a tab per editor): the one shown takes the other's place.
    /// The first opens right of the pallets docked on the left, so it
    /// covers none of them.
    pub(in crate::app) fn show_grading_editor(&mut self, id: PanelId) {
        let peer = if id == PanelId::GradingEditor { PanelId::GradingElevationEditor } else { PanelId::GradingEditor };
        let dock = &self.dock_ui.dock;
        let rect = match (self.grading_editors_both(), dock.float_rect(peer)) {
            (true, Some(f)) => Some((f.x, f.y, f.w, f.h)),
            _ if !dock.is_placed(id) => Some((self.grading_float_left(), 160.0, 760.0, 380.0)),
            _ => None,
        };
        match rect {
            Some(r) if self.grading_editors_both() => {
                self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(id, r.0, r.1, r.2, r.3));
            }
            Some(r) => {
                let first = !self.dock_ui.dock.is_placed(id);
                self.grading_float(id, r);
                // The first opening takes the drawing's height down to the
                // command line, so the rows of a usual line show whole.
                if let (true, Some(f)) = (first, self.dock_ui.dock.float_rect(id)) {
                    let h = (self.dock_workspace_size().1 - self.command_line_band() - 16.0 - f.y).max(f.h);
                    self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(id, f.x, f.y, f.w, h));
                }
            }
            None => {
                if let Some(f) = self.dock_ui.dock.float_rect(id) {
                    self.grading_float(id, (f.x, f.y, f.w, f.h));
                }
            }
        }
        self.dock_ui.dock.raise_float(id);
        self.dock_reveal(id);
    }

    /// An editor of the shared panel closed: the other, still open, takes
    /// its place.
    pub(in crate::app) fn grading_editor_closed(&mut self, id: PanelId) {
        let peer = if id == PanelId::GradingEditor { PanelId::GradingElevationEditor } else { PanelId::GradingEditor };
        if let (Some(f), Some(_)) = (self.dock_ui.dock.float_rect(id), self.dock_ui.dock.float_rect(peer)) {
            self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(peer, f.x, f.y, f.w, f.h));
        }
    }

    /// The editor of the shared panel behind the other: not drawn.
    pub(in crate::app) fn grading_editor_behind(&self, id: PanelId) -> bool {
        let peer = match id {
            PanelId::GradingEditor => PanelId::GradingElevationEditor,
            PanelId::GradingElevationEditor => PanelId::GradingEditor,
            _ => return false,
        };
        let floating = &self.dock_ui.dock.floating;
        let at = |p: PanelId| floating.iter().position(|f| f.id == p);
        self.grading_editors_both() && matches!((at(id), at(peer)), (Some(a), Some(b)) if a < b)
    }

    /// A Grading Editor value typed: the grading worked out with it.
    fn grading_editor_value(&mut self, key: ParamKey, text: String) {
        let i = self.active_tab;
        let editor = &mut self.dialogs.grading_dialogs.editor;
        let (Some(grading), Some(values)) = (editor.grading, editor.values.as_mut()) else { return };
        let mut edited = values.clone();
        editor.edits.retain(|e| e.0 != key);
        if !set_param(&mut edited, key, &text) {
            editor.edits.push((key, text));
            return;
        }
        *values = edited.clone();
        let grading = Handle::new(grading);
        let doc = &self.tabs[i].scene.session.document;
        let Some(mut link) = doc.get_entity(grading).and_then(grading::link_of) else { return };
        link.spec.target = match link.spec.target {
            grading::Target::Elevation(_) => grading::Target::Elevation(edited.value),
            grading::Target::RelativeElevation(_) => grading::Target::RelativeElevation(edited.value),
            grading::Target::Distance(_) => grading::Target::Distance(edited.value),
            t => t,
        };
        (link.spec.cut_grade, link.spec.fill_grade, link.spec.grade) = (1.0 / edited.cut.ratio, 1.0 / edited.fill.ratio, 1.0 / edited.slope.ratio);
        link.grades = [edited.cut.grade, edited.fill.grade, edited.slope.grade];
        self.grading_link_write(grading, link, "GRADINGEDITOR");
    }

    /// The Grading Editor's target surface picked.
    fn grading_editor_surface(&mut self, name: String) {
        let i = self.active_tab;
        let Some(grading) = self.dialogs.grading_dialogs.editor.grading.map(Handle::new) else { return };
        let doc = &self.tabs[i].scene.session.document;
        let Some(surface) = tin_surfaces(doc).into_iter().find(|s| s.0 == name).map(|s| Handle::new(s.1)) else { return };
        let Some(mut link) = doc.get_entity(grading).and_then(grading::link_of) else { return };
        link.spec.target = grading::Target::Surface(surface);
        self.dialogs.grading_dialogs.editor.surface = name;
        self.grading_link_write(grading, link, "GRADINGEDITOR");
    }

    fn grading_link_write(&mut self, grading: Handle, link: grading::Link, label: &'static str) {
        let i = self.active_tab;
        self.push_undo_snapshot(i, label);
        match grading::set_link(&mut self.tabs[i].scene.session.document, grading, link) {
            Ok(()) => {
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                self.grading_modified();
            }
            Err(e) => {
                self.discard_last_undo_entry(i);
                self.command_line.push_error(&crate::t!(&e));
            }
        }
    }

    /// The Grading Editor pallet.
    pub(in crate::app) fn grading_editor_view<'a>(&'a self, _tab: &'a crate::app::DocumentTab, width: f32, chrome: crate::ui::dock::Chrome) -> iced::Element<'a, Message> {
        crate::ui::window::grading_dialogs::view_editor_panel(&self.dialogs.grading_dialogs.editor, self.grading_editors_both(), width, chrome)
    }

    /// The Grading Elevation Editor pallet.
    pub(in crate::app) fn grading_elevations_view<'a>(&'a self, tab: &'a crate::app::DocumentTab, width: f32, chrome: crate::ui::dock::Chrome) -> iced::Element<'a, Message> {
        let doc = &tab.scene.session.document;
        let surfaces: Vec<String> = tin_surfaces(doc).into_iter().map(|s| s.0).collect();
        // Measured: <none> to start with.
        let relative = match self.dialogs.grading_dialogs.elevations.relative {
            Some(s) => surface_text(doc, Some(s)),
            None => crate::t!("<none>").into_owned(),
        };
        crate::ui::window::grading_dialogs::view_elevations_panel(&self.dialogs.grading_dialogs.elevations, self.grading_editors_both(), self.elevation_rows(), surfaces, relative, width, chrome)
    }

    /// The Create Gradings pallet of the drawing `tab`.
    pub(in crate::app) fn grading_tools_view<'a>(&'a self, tab: &'a crate::app::DocumentTab, width: f32, chrome: crate::ui::dock::Chrome) -> iced::Element<'a, Message> {
        let state = self.dialogs.grading_dialogs.docs.get(&tab.id);
        let doc = &tab.scene.session.document;
        let fresh;
        let shown = match state {
            Some(s) => s,
            None => {
                fresh = fresh_doc(doc);
                &fresh
            }
        };
        let [style, cut_style, fill_style] = tool_styles(doc, &shown.styles);
        let names = ToolNames {
            group: group_name(doc, state.and_then(|s| s.group)),
            surface: surface_text(doc, state.and_then(|s| s.surface)),
            style,
            cut_style,
            fill_style,
            styles: grading_style_names(doc),
        };
        crate::ui::window::grading_dialogs::view_tools_panel(&self.dialogs.grading_dialogs.tools, shown, &names, width, chrome)
    }

    /// The Grading Volume Tools pallet of the drawing `tab`.
    pub(in crate::app) fn grading_volume_view<'a>(&'a self, tab: &'a crate::app::DocumentTab, width: f32, chrome: crate::ui::dock::Chrome) -> iced::Element<'a, Message> {
        let state = self.dialogs.grading_dialogs.docs.get(&tab.id);
        let group = group_name(&tab.scene.session.document, state.and_then(|s| s.group));
        crate::ui::window::grading_dialogs::view_volume_panel(&self.dialogs.grading_dialogs.volume, group, width, chrome)
    }
}

fn start_create_grading_group(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_create_grading_group();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["CREATEGRADINGGROUP", "AECCCREATEGRADINGGROUP"], start_create_grading_group));

fn start_grading_tools(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_grading_tools();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["GRADINGTOOLS", "AECCGRADINGTOOLS"], start_grading_tools));

fn start_grading_volume_tools(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_grading_volume_tools();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["GRADINGVOLUMETOOLS", "AECCGRADINGVOLUMETOOLS"], start_grading_volume_tools));

fn start_create_grading_command(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.start_create_grading();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["CREATEGRADING", "AECCCREATEGRADING"], start_create_grading_command));

fn start_infill(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.start_grading_infill();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["CREATEGRADINGINFILL", "AECCCREATEGRADINGINFILL"], start_infill));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["DELETEGRADING", "AECCDELETEGRADING", "AECCDELETEGRADINGS"], |app, cmd, _| {
    app.start_grading_at(AtFor::Delete);
    Some(app.finish_dispatch(cmd))
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["EDITGRADING", "AECCEDITGRADING"], |app, cmd, _| {
    app.start_grading_at(AtFor::Edit);
    Some(app.finish_dispatch(cmd))
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["GRADINGEDITOR", "AECCGRADINGEDITOR"], |app, cmd, _| {
    app.start_grading_at(AtFor::Editor);
    Some(app.finish_dispatch(cmd))
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["GRADINGPROPERTIES", "AECCGRADINGPROPS"], |app, cmd, _| {
    app.start_grading_at(AtFor::Properties);
    Some(app.finish_dispatch(cmd))
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["CHANGEGRADINGGROUP", "AECCCHANGEGRADINGGROUP"], |app, cmd, _| {
    app.start_grading_at(AtFor::ChangeGroup);
    Some(app.finish_dispatch(cmd))
}));

inventory::submit!(crate::app::commands::AppCommandStart::new(&["GRADINGELEVEDITOR", "AECCGRADINGELEVEDITOR"], |app, cmd, _| {
    app.start_elevation_editor();
    Some(app.finish_dispatch(cmd))
}));

// Measured: from the command, Select Grading Group first.
inventory::submit!(crate::app::commands::AppCommandStart::new(&["GRADINGGROUPPROPERTIES", "AECCGRADINGGROUPPROPS"], |app, cmd, _| {
    app.start_group_props();
    Some(app.finish_dispatch(cmd))
}));

/// The command-line hand-backs: `prefix args`.
fn hand_back(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let i = app.active_tab;
    app.tabs[i].active_cmd = None;
    let (prefix, args) = command_text.split_once(' ').unwrap_or((command_text, ""));
    match prefix {
        GRADING_FEATURE => app.grading_feature(args),
        GRADING_SIDE => app.grading_side(args),
        GRADING_STATION => app.grading_station(args),
        GRADING_CREATE => app.grading_create(args),
        GRADING_EDIT => app.grading_edit(args),
        GRADING_INFILL => app.grading_infill(args),
        GRADING_AT => app.grading_at(args),
        GRADING_TRANSITION => app.grading_transition(args),
        GRADING_PICK => app.grading_pick(args),
        _ => return Some(app.grading_button(args.trim()).chain(app.finish_dispatch(command_text))),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: GRADING_FEATURE, start: hand_back });
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: GRADING_SIDE, start: hand_back });
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: GRADING_STATION, start: hand_back });
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: GRADING_CREATE, start: hand_back });
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: GRADING_EDIT, start: hand_back });
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: GRADING_INFILL, start: hand_back });
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: GRADING_AT, start: hand_back });
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: GRADING_TRANSITION, start: hand_back });
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: GRADING_PICK, start: hand_back });
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: GRADING_BUTTON, start: hand_back });

/// A piece of `link`'s grading from values `a` to `b` (chainage, plan
/// run, rise), in chainage order.
fn ramp(link: &grading::Link, a: [f64; 3], b: [f64; 3]) -> grading::Link {
    let (a, b) = if a[0] <= b[0] { (a, b) } else { (b, a) };
    grading::Link { spec: grading::Spec { target: grading::Target::Ramp(a, b), range: Some((a[0], b[0])), ..link.spec }, ..link.clone() }
}
