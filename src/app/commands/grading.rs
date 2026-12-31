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

/// The drawing's sites by name with their groups (name, record,
/// description); a group graded from no parcel goes under the first site.
fn group_sites(doc: &document::Document) -> Vec<(String, Vec<(String, u64, String)>)> {
    let mut sites: Vec<(String, Vec<(String, u64, String)>)> = super::parcels::sites(doc).into_iter().map(|s| (s.1, Vec::new())).collect();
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
            // A closed footprint graded all round: inside the target line,
            // outside the footprint.
            Some(target) if closed(&footprint) => inside(target) && !inside(&footprint),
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

    /// Create Grading Group's surface style Copy Current Selection: a copy
    /// "<name> [Copy]" (measured for the style lists' copies) picked in
    /// the list.
    fn copy_group_surface_style(&mut self) {
        let i = self.active_tab;
        let Some(GradingWindow::CreateGroup(w)) = self.dialogs.grading_dialogs.windows.last() else { return };
        let Some((source, style)) = w.styles.get(w.style).map(|s| (s.0.clone(), Handle::new(s.1))) else { return };
        let taken: Vec<String> = w.styles.iter().map(|s| s.0.clone()).collect();
        let base = format!("{source} [Copy]");
        let name = if taken.contains(&base) { super::surfaces::numbered(&base, &taken) } else { base };
        let user = super::parcels::user_name();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        self.push_undo_snapshot(i, "CREATEGRADINGGROUP");
        let doc = &mut self.tabs[i].scene.session.document;
        match c3d::duplicate_style(doc, style, &name, &user, now) {
            Ok(_) => {
                self.tabs[i].dirty = true;
                let styles = surface_styles(&self.tabs[i].scene.session.document);
                if let Some(GradingWindow::CreateGroup(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
                    w.style = styles.iter().position(|s| s.0 == name).unwrap_or(w.style);
                    w.styles = styles;
                }
            }
            Err(e) => {
                self.discard_last_undo_entry(i);
                if let Some(GradingWindow::CreateGroup(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
                    w.error = Some(e.to_string());
                }
            }
        }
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
                    self.command_line.push_error(&e);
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
                        self.command_line.push_error(&e);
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
                        self.command_line.push_error(&e);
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
        let mut parts = args.split_whitespace();
        let what = parts.next().unwrap_or_default().to_string();
        let i = self.active_tab;
        let picked = match parts.next() {
            // A point in one of the group's gradings.
            Some("@") => {
                let mut xy = parts.filter_map(|v| v.parse::<f64>().ok());
                let reach = self.tabs[i].scene.view_state.camera.borrow().ortho_size() as f64 * 2.0 * 0.01;
                let doc = &self.tabs[i].scene.session.document;
                let tolerance = self.tabs[i].scene.world_per_pixel().map_or(0.0, |w| w as f64) * 5.0;
                xy.next()
                    .zip(xy.next())
                    .and_then(|(x, y)| match what.as_str() {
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
        };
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

    /// The pallets' and windows' messages.
    pub(in crate::app) fn on_grading_dialog(&mut self, message: G) -> Task<Message> {
        let d = &mut self.dialogs.grading_dialogs;
        if let Some(w) = d.windows.last_mut() {
            match w {
                GradingWindow::CreateGroup(w) => w.error = None,
                GradingWindow::Criteria(w) => w.error = None,
                GradingWindow::AutoBalance(w) => w.error = None,
                GradingWindow::GradingProps(w) => w.error = None,
                GradingWindow::GroupProps(w) => w.error = None,
                _ => {}
            }
        }
        let top = d.windows.last_mut();
        match message {
            G::Button(id) => return self.grading_button(id),
            G::ToolFold(k) => {
                let tools = &mut self.dialogs.grading_dialogs.tools;
                tools.fold = (tools.fold != Some(k)).then_some(k);
            }
            G::PickCriteria(name) => {
                let d = self.grading_doc();
                if let Some(k) = d.sets.get(d.set).and_then(|s| s.1.iter().position(|c| c.name == name)) {
                    d.criteria = k;
                    d.edits.clear();
                    self.grading_keep_criteria();
                }
            }
            G::Param(key, text) => {
                let d = self.grading_doc();
                let Some(c) = d.current_mut() else { return Task::none() };
                let mut edited = c.clone();
                let read = set_param(&mut edited, key, &text);
                d.edits.retain(|e| e.0 != key);
                if read {
                    *d.current_mut().expect("current criteria") = edited.clone();
                    if edited.record.is_some() {
                        self.write_criteria(&edited, true);
                    }
                } else {
                    d.edits.push((key, text));
                }
            }
            G::Lock(key, on) => {
                if let Some(c) = self.grading_doc().current_mut() {
                    set_lock(c, key, on);
                }
            }
            G::Name(s) => match top {
                Some(GradingWindow::CreateGroup(w)) => w.name = s,
                Some(GradingWindow::GroupProps(w)) => w.name = s,
                _ => {}
            },
            G::OpenName => {
                if let Some(GradingWindow::CreateGroup(w)) = top {
                    w.name_step = Some(NameStep { text: w.name.clone(), style: w.number_style, start: w.start.to_string(), increment: w.increment.to_string() });
                    self.reset_modal_geometry();
                }
            }
            G::Description(a) => {
                if let Some(GradingWindow::CreateGroup(w)) = top {
                    w.description.0.perform(a);
                }
            }
            G::DescriptionText(s) => match top {
                Some(GradingWindow::CreateGroup(w)) => w.description = Multiline::new(&s),
                Some(GradingWindow::GroupProps(w)) => w.description = s,
                _ => {}
            },
            G::AutoSurface(on) => match top {
                Some(GradingWindow::CreateGroup(w)) => w.auto_surface = on,
                // Measured: checked, Create Surface at once under the next
                // surface name (Cancel of the properties takes the surface
                // back); cleared, whether the surface goes is asked first.
                Some(GradingWindow::GroupProps(w)) => {
                    let (group, base) = (w.group, w.base_on.then(|| w.surfaces.get(w.base).map(|s| s.1)).flatten());
                    let i = self.active_tab;
                    let doc = &self.tabs[i].scene.session.document;
                    let tessellation = grading::tessellation_of(doc, Handle::new(group));
                    if on {
                        self.open_create_surface(Purpose::Grading(group, base, tessellation.0, tessellation.1));
                    } else if let Some(name) = w.surface.clone() {
                        self.grading_window(GradingWindow::DeleteSurface(name));
                    } else {
                        self.push_undo_snapshot(i, "GRADINGGROUPPROPERTIES");
                        let doc = &mut self.tabs[i].scene.session.document;
                        match grading::set_group_surfaces(doc, Handle::new(group), None, base.map(Handle::new), tessellation) {
                            Ok(()) => {
                                self.tabs[i].dirty = true;
                                self.grading_group_props_refresh();
                            }
                            Err(e) => {
                                self.group_props_failed(e);
                            }
                        }
                    }
                }
                _ => {}
            },
            G::UseGroupName(on) => {
                if let Some(GradingWindow::CreateGroup(w)) = top {
                    w.use_group_name = on;
                }
            }
            G::Style(s) => {
                if let Some(GradingWindow::CreateGroup(w)) = top {
                    w.style = w.styles.iter().position(|x| x.0 == s).unwrap_or(w.style);
                }
            }
            G::Spacing(s) => match top {
                Some(GradingWindow::CreateGroup(w)) => w.spacing = s,
                Some(GradingWindow::GroupProps(w)) => w.spacing = s,
                _ => {}
            },
            G::Angle(s) => match top {
                Some(GradingWindow::CreateGroup(w)) => w.angle = s,
                Some(GradingWindow::GroupProps(w)) => w.angle = s,
                _ => {}
            },
            G::BaseOn(on) => match top {
                Some(GradingWindow::CreateGroup(w)) => w.base_on = on,
                Some(GradingWindow::GroupProps(w)) => w.base_on = on,
                _ => {}
            },
            G::Base(s) => match top {
                Some(GradingWindow::CreateGroup(w)) => w.base = w.surfaces.iter().position(|x| x.0 == s).unwrap_or(w.base),
                Some(GradingWindow::GroupProps(w)) => w.base = w.surfaces.iter().position(|x| x.0 == s).unwrap_or(w.base),
                _ => {}
            },
            G::Site(s) => {
                if let Some(GradingWindow::SelectGroup(w)) = top {
                    w.site = w.sites.iter().position(|x| x.0 == s).unwrap_or(w.site);
                    w.group = 0;
                }
            }
            G::Group(s) => match top {
                Some(GradingWindow::SelectGroup(w)) => w.group = w.sites.get(w.site).and_then(|x| x.1.iter().position(|y| y.0 == s)).unwrap_or(w.group),
                Some(GradingWindow::GradingProps(w)) => w.group = w.groups.iter().position(|y| y.0 == s).unwrap_or(w.group),
                _ => {}
            },
            G::CutStyle(s) => {
                if let Some(GradingWindow::GradingProps(w)) = top {
                    w.cut_style = w.styles.iter().position(|x| *x == s).unwrap_or(w.cut_style);
                }
            }
            G::FillStyle(s) => {
                if let Some(GradingWindow::GradingProps(w)) = top {
                    w.fill_style = w.styles.iter().position(|x| *x == s).unwrap_or(w.fill_style);
                }
            }
            // Measured: the window closes and the prompt asks again.
            G::Tab(k) => {
                if let Some(GradingWindow::CreateGroup(w)) = top {
                    w.tab = k;
                    w.style_menu = false;
                    self.refit_tool_window(ModalKind::Grading);
                }
            }
            // The section's state is kept for the session (both windows).
            G::Fold(f) => {
                self.dialogs.grading_dialogs.folds.toggle(f);
                let folds = self.dialogs.grading_dialogs.folds;
                match self.dialogs.grading_dialogs.windows.last_mut() {
                    Some(GradingWindow::GradingProps(w)) => w.folds = folds,
                    Some(GradingWindow::GroupProps(w)) => w.folds = folds,
                    _ => {}
                }
                self.refit_tool_window(ModalKind::Grading);
            }
            G::StyleMenu(list) => {
                match top {
                    Some(GradingWindow::GradingProps(w)) => w.style_menu = list,
                    Some(GradingWindow::CreateGroup(w)) => w.style_menu = list.is_some(),
                    Some(GradingWindow::InfillStyle(w)) => w.menu = list.is_some(),
                    _ => {}
                }
                self.refit_tool_window(ModalKind::Grading);
            }
            G::StyleAct(fill, act) => {
                match top {
                    Some(GradingWindow::GradingProps(w)) => {
                        w.style_menu = None;
                        w.style_last[usize::from(fill)] = act;
                    }
                    Some(GradingWindow::CreateGroup(w)) => {
                        w.style_menu = false;
                        w.style_last = act;
                    }
                    Some(GradingWindow::InfillStyle(w)) => {
                        w.menu = false;
                        w.last = act;
                    }
                    _ => {}
                }
                self.refit_tool_window(ModalKind::Grading);
                match (self.dialogs.grading_dialogs.windows.last(), act) {
                    (Some(GradingWindow::GradingProps(_)), StyleAct::Pick) => self.grading_pick_start(if fill { "fillstyle" } else { "cutstyle" }),
                    (Some(GradingWindow::GradingProps(_)), act) => self.open_grading_style(fill, act),
                    (Some(GradingWindow::CreateGroup(_)), StyleAct::Copy) => self.copy_group_surface_style(),
                    (Some(GradingWindow::CreateGroup(_)), StyleAct::Pick) => self.grading_pick_start("surfstyle"),
                    // Measured: "Select a Grading or [Site]:", the picked
                    // grading's style (its cut style).
                    (Some(GradingWindow::InfillStyle(_)), StyleAct::Pick) => self.grading_pick_start("cutstyle"),
                    (Some(GradingWindow::InfillStyle(w)), act) => {
                        let current = w.styles.get(w.style).cloned().unwrap_or_default();
                        self.open_grading_style_of(current, false, None, act);
                    }
                    _ => {}
                }
            }
            G::StyleDetail(fill) => self.open_grading_style_detail(fill),
            G::ToolStyle(k, name) => {
                self.dialogs.grading_dialogs.tools.style_menu = None;
                self.grading_doc().styles[usize::from(k.min(2))] = Some(name);
            }
            G::ToolStyleMenu(k) => self.dialogs.grading_dialogs.tools.style_menu = k,
            G::ToolStyleAct(k, act) => {
                self.dialogs.grading_dialogs.tools.style_menu = None;
                match act {
                    StyleAct::Pick => {
                        self.dialogs.grading_dialogs.tools.style_pick = Some(k);
                        self.grading_pick_start(if k == 2 { "fillstyle" } else { "cutstyle" });
                    }
                    _ => {
                        let tab = &self.tabs[self.active_tab];
                        let chosen = self.dialogs.grading_dialogs.docs.get(&tab.id).map(|d| d.styles.clone()).unwrap_or_default();
                        let current = tool_styles(&tab.scene.session.document, &chosen)[usize::from(k.min(2))].clone();
                        self.open_grading_style_of(current, k == 2, Some(k), act);
                    }
                }
            }
            G::GradingStyle(m) => self.grading_style_msg(m),
            G::SelectGrading => {
                self.active_modal = None;
                self.grading_window_closed();
            }
            G::Apply => {
                if let Some(GradingWindow::GroupProps(w)) = top.cloned() {
                    if self.group_props_apply(&w) {
                        // Measured: the field and the title show the name
                        // as written.
                        let name = group_name(&self.tabs[self.active_tab].scene.session.document, Some(w.group));
                        if let Some(GradingWindow::GroupProps(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
                            w.name = name.clone();
                            w.written = name;
                        }
                    }
                }
            }
            G::EditorParam(key, text) => self.grading_editor_value(key, text),
            G::EditorSurface(name) => self.grading_editor_surface(name),
            G::Elevation(m) => {
                self.on_elevation_editor(m);
                self.elevation_marks();
                // QUICKPROFILE opened a section: its point clouds, if ticked.
                return self.quick_profile_cut_pending(self.active_tab);
            }
            G::EditorTab(grading_editor) => self.show_grading_editor(if grading_editor { PanelId::GradingEditor } else { PanelId::GradingElevationEditor }),
            G::PickSite => self.grading_pick_start("site"),
            G::PickGroup => self.grading_pick_start("group"),
            G::CreateGroup => self.open_create_grading_group(),
            G::Surface(s) => match top {
                Some(GradingWindow::SelectSurface(w)) => w.surface = w.surfaces.iter().position(|x| x.0 == s).unwrap_or(w.surface),
                Some(GradingWindow::FromSurface(w)) => w.surface = w.surfaces.iter().position(|x| x.0 == s).unwrap_or(w.surface),
                _ => {}
            },
            // Measured: Yes deletes the surface; No keeps it built from the
            // gradings' lines, no longer the group's ("converted to a
            // detached surface"); either way the group keeps its base.
            G::DeleteSurface(delete) => {
                let Some(GradingWindow::DeleteSurface(name)) = self.dialogs.grading_dialogs.windows.pop() else { return Task::none() };
                self.reset_modal_geometry();
                self.refit_tool_window(ModalKind::Grading);
                let Some(GradingWindow::GroupProps(w)) = self.dialogs.grading_dialogs.windows.last() else { return Task::none() };
                let (group, base) = (Handle::new(w.group), w.base_on.then(|| w.surfaces.get(w.base).map(|s| Handle::new(s.1))).flatten());
                let i = self.active_tab;
                let surface = grading::group_surfaces(&self.tabs[i].scene.session.document, group).0;
                if surface.is_some_and(|s| self.reject_locked_edit(i, s)) {
                    return Task::none();
                }
                self.push_undo_snapshot(i, "GRADINGGROUPPROPERTIES");
                let doc = &mut self.tabs[i].scene.session.document;
                match grading::clear_group_surface(doc, group, base, delete) {
                    Ok(surface) => {
                        if let Some(s) = surface {
                            // On the screen, in the selection and in what
                            // follows the surface too.
                            match delete {
                                true => self.tabs[i].scene.erase_entities(&[s]),
                                false => self.tabs[i].scene.bump_entities(&[(s, crate::scene::ChangeKind::Modified)]),
                            }
                            self.refresh_properties();
                        }
                        self.tabs[i].dirty = true;
                        self.grading_group_props_refresh();
                        if !delete {
                            self.command_line.push_info(&crate::tf!("Surface \"{}\" has been converted to a detached surface.", name));
                        }
                    }
                    Err(e) => {
                        self.group_props_failed(e);
                    }
                }
            }
            G::FlattenGrade(grade) => {
                if let Some(GradingWindow::Flatten(g)) = top {
                    *g = grade;
                }
            }
            G::InsertStation(text) => {
                if let Some(GradingWindow::InsertPoint(w)) = top {
                    w.station = text;
                }
            }
            G::InsertElevation(text) => {
                if let Some(GradingWindow::InsertPoint(w)) = top {
                    w.elevation = text;
                }
            }
            G::SurfaceBreaks(on) => {
                if let Some(GradingWindow::FromSurface(w)) = top {
                    w.breaks = on;
                }
            }
            G::SurfaceRelative(on) => {
                if let Some(GradingWindow::FromSurface(w)) = top {
                    w.relative = on;
                }
            }
            G::SurfaceHeight(text) => {
                if let Some(GradingWindow::FromSurface(w)) = top {
                    w.height = text;
                }
            }
            G::PickSurface => self.grading_pick_start("surface"),
            G::Layer(s) => {
                if let Some(GradingWindow::Layer(w)) = top {
                    w.layer = s;
                }
            }
            G::OpenLayer => {
                if let Some(GradingWindow::Layer(w)) = top {
                    w.step = Some(ObjectLayerStep { base: w.layer.clone(), modifier: crate::ui::window::surface_dialogs::Modifier::None, value: String::new(), list: None });
                    self.reset_modal_geometry();
                }
            }
            G::InfillStyle(s) => {
                if let Some(GradingWindow::InfillStyle(w)) = top {
                    w.style = w.styles.iter().position(|x| *x == s).unwrap_or(w.style);
                }
            }
            G::Set(s) => match top {
                Some(GradingWindow::CriteriaSet(w)) => w.set = w.sets.iter().position(|x| *x == s).unwrap_or(w.set),
                Some(GradingWindow::EndCriteria(w)) => {
                    if let Some(k) = w.sets.iter().position(|x| x.0 == s).filter(|k| *k != w.set) {
                        (w.set, w.criteria) = (k, 0);
                    }
                }
                _ => {}
            },
            G::EndCriteria(s) => {
                if let Some(GradingWindow::EndCriteria(w)) = top {
                    w.criteria = w.sets.get(w.set).and_then(|x| x.1.iter().position(|c| *c == s)).unwrap_or(w.criteria);
                }
            }
            G::CriteriaName(s) => {
                if let Some(GradingWindow::Criteria(w)) = top {
                    w.criteria.name = s;
                }
            }
            G::CriteriaDescription(s) => {
                if let Some(GradingWindow::Criteria(w)) = top {
                    w.criteria.description = s;
                }
            }
            G::CriteriaParam(key, text) => {
                if let Some(GradingWindow::Criteria(w)) = top {
                    w.edits.retain(|e| e.0 != key);
                    if !set_param(&mut w.criteria, key, &text) {
                        w.edits.push((key, text));
                    }
                }
            }
            G::CriteriaLock(key, on) => {
                if let Some(GradingWindow::Criteria(w)) = top {
                    set_lock(&mut w.criteria, key, on);
                }
            }
            G::Required(s) => {
                if let Some(GradingWindow::AutoBalance(w)) = top {
                    w.required = s;
                }
            }
            G::Selection(on) => self.dialogs.grading_dialogs.volume.selection = on,
            G::Step(s) => self.dialogs.grading_dialogs.volume.step = s,
            G::Ok => self.grading_ok(),
            G::DismissError => {}
            G::Help(topic) => self.command_line.push_info(
                crate::t!(match topic {
                    "group" => "A grading group holds gradings and infills; with automatic surface creation it builds a TIN surface from them.",
                    "select_group" => "New gradings and infills join the grading group picked.",
                    "surface" => "Gradings whose criteria grade to a surface run to the surface picked.",
                    "flatten" => "Constant Elevation gives every row the first row's elevation; Constant Grade puts them on one grade from the first to the last.",
                    "insert_point" => "The elevation point is inserted at the station typed, with the elevation typed.",
                    "from_surface" => "The rows take the surface's elevations, raised by the height when it is relative; grade breaks are added where the line crosses the surface's triangles.",
                    "layer" => "New gradings and infills are drawn on this layer; it is made when missing.",
                    "set" => "The criteria list of the pallet shows the criteria of the set picked.",
                    "infill_style" => "Infills in this drawing take the style picked.",
                    "criteria" => "A locked value is used as it is; the others are asked while grading.",
                    "grading_props" => "The grading's group and its cut and fill styles; the criteria it is made with is shown only.",
                    "group_props" => "The group's automatic surface, its tessellation and its volume base surface.",
                    _ => "The group is raised or lowered until its fill less its cut is the volume required.",
                })
                .as_ref(),
            ),
        }
        Task::none()
    }

    /// OK of the window on top.
    fn grading_ok(&mut self) {
        let Some(top) = self.dialogs.grading_dialogs.windows.last().cloned() else { return };
        match top {
            GradingWindow::CreateGroup(_) => self.create_grading_group_ok(),
            GradingWindow::SelectGroup(w) => {
                let Some(group) = w.sites.get(w.site).and_then(|s| s.1.get(w.group)).map(|g| g.1) else { return };
                match self.dialogs.grading_dialogs.then {
                    Some(Then::ChangeGroup) if self.dialogs.grading_dialogs.windows.len() == 1 => {
                        self.dialogs.grading_dialogs.then = None;
                        self.grading_pop();
                        self.grading_change_group(group);
                    }
                    Some(Then::GroupProps) if self.dialogs.grading_dialogs.windows.len() == 1 => {
                        self.dialogs.grading_dialogs.then = None;
                        self.grading_pop();
                        self.open_group_props(group);
                    }
                    _ => {
                        // The target surface follows the group's volume base
                        // surface (measured: none when it has none).
                        let base = grading::group_surfaces(&self.tabs[self.active_tab].scene.session.document, Handle::new(group)).1;
                        let d = self.grading_doc();
                        d.group = Some(group);
                        d.surface = base.map(|b| b.value());
                        self.grading_pop();
                    }
                }
            }
            GradingWindow::SelectSurface(w) => {
                let Some(surface) = w.surfaces.get(w.surface).map(|s| s.1) else { return };
                self.grading_doc().surface = Some(surface);
                self.grading_pop();
            }
            GradingWindow::Layer(w) => {
                let layer = w.layer.trim().to_string();
                if !layer.is_empty() {
                    self.grading_doc().layer = layer;
                }
                self.grading_pop();
            }
            GradingWindow::InfillStyle(w) => {
                self.grading_doc().infill_style = w.styles.get(w.style).cloned();
                self.grading_pop();
            }
            GradingWindow::CriteriaSet(w) => {
                let d = self.grading_doc();
                if d.set != w.set {
                    d.set = w.set.min(d.sets.len().saturating_sub(1));
                    d.criteria = 0;
                    d.edits.clear();
                    self.grading_keep_criteria();
                }
                self.grading_pop();
            }
            // Measured: the pallet's criteria stays as it was.
            GradingWindow::EndCriteria(w) => {
                let d = self.grading_doc();
                if let Some(c) = d.sets.get(w.set).and_then(|s| s.1.get(w.criteria)).cloned() {
                    if let Some(f) = self.dialogs.grading_dialogs.points_from.as_mut() {
                        f.end = Some(c);
                    }
                }
                self.grading_pop();
            }
            GradingWindow::Criteria(w) => {
                if !w.edits.is_empty() {
                    if let Some(GradingWindow::Criteria(top)) = self.dialogs.grading_dialogs.windows.last_mut() {
                        top.error = Some(crate::t!("Invalid input").into_owned());
                    }
                    return;
                }
                let mut c = w.criteria.clone();
                c.name = c.name.trim().to_string();
                let d = self.grading_doc();
                let taken = d.sets.get(d.set).is_some_and(|s| s.1.iter().enumerate().any(|(k, x)| x.name == c.name && (w.new || k != d.criteria)));
                if c.name.is_empty() || taken {
                    if let Some(GradingWindow::Criteria(top)) = self.dialogs.grading_dialogs.windows.last_mut() {
                        top.error = Some(crate::t!("The criteria needs a name no other criteria of the set has.").into_owned());
                    }
                    return;
                }
                let set = d.set;
                match w.new {
                    true => {
                        if let Some(s) = d.sets.get_mut(set) {
                            s.1.push(c.clone());
                            d.criteria = s.1.len() - 1;
                        }
                    }
                    false => {
                        if let Some(x) = d.current_mut() {
                            *x = c.clone();
                        }
                    }
                }
                d.edits.clear();
                if c.record.is_some() {
                    self.write_criteria(&c, true);
                }
                self.grading_pop();
            }
            GradingWindow::AutoBalance(_) => self.grading_balance(),
            GradingWindow::GradingProps(w) => self.grading_props_ok(&w),
            GradingWindow::Style(_) => self.grading_style_ok(true),
            GradingWindow::StyleDetail(w) => {
                // OK picks the style shown in the list it came from.
                let name = w.names.get(w.current).cloned();
                let fill = self.dialogs.grading_dialogs.detail_fill;
                self.dialogs.grading_dialogs.windows.pop();
                if let (Some(GradingWindow::GradingProps(p)), Some(name)) = (self.dialogs.grading_dialogs.windows.last_mut(), name) {
                    if let Some(k) = p.styles.iter().position(|s| *s == name) {
                        if fill { p.fill_style = k } else { p.cut_style = k }
                    }
                }
                self.reset_modal_geometry();
                self.refit_tool_window(ModalKind::Grading);
                self.active_modal = Some(ModalKind::Grading);
            }
            GradingWindow::GroupProps(w) => {
                if self.group_props_apply(&w) {
                    self.grading_pop();
                }
            }
            GradingWindow::Flatten(grade) => {
                self.dialogs.grading_dialogs.elevations.flatten_grade = grade;
                self.grading_pop();
                self.elevation_flatten(grade);
            }
            GradingWindow::InsertPoint(w) => self.elevation_insert_ok(&w),
            GradingWindow::FromSurface(w) => self.elevation_from_surface_ok(&w),
            // Enter answers Yes.
            GradingWindow::DeleteSurface(_) => {
                let _ = self.on_grading_dialog(G::DeleteSurface(true));
            }
        }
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

    /// Grading Properties of `grading`; OK or Cancel gives the prompt back
    /// (measured).
    fn open_grading_props(&mut self, grading: Handle, link: &grading::Link) {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let groups: Vec<(String, u64, String)> = groups(doc).into_iter().map(|g| (g.0, g.1, group_description(doc, Handle::new(g.1)))).collect();
        let styles = grading_style_names(doc);
        let at = |name: &str| styles.iter().position(|s| s == name).unwrap_or(0);
        let w = GradingPropsWindow {
            grading: grading.value(),
            group: groups.iter().position(|g| g.1 == link.group.value()).unwrap_or(0),
            groups,
            cut_style: at(&link.styles[0]),
            fill_style: at(&link.styles[1]),
            styles,
            criteria: link.criteria.clone(),
            set: self.grading_doc().sets.iter().find(|s| s.1.iter().any(|c| c.name == link.criteria)).map_or_else(|| "Basic Set".into(), |s| s.0.clone()),
            error: None,
            folds: self.dialogs.grading_dialogs.folds,
            style_menu: None,
            style_last: Default::default(),
        };
        self.dialogs.grading_dialogs.then = Some(Then::Resume(AtFor::Properties));
        self.grading_window(GradingWindow::GradingProps(w));
    }

    /// Grading Properties' OK: the group and the styles written.
    fn grading_props_ok(&mut self, w: &GradingPropsWindow) {
        let i = self.active_tab;
        let grading = Handle::new(w.grading);
        let doc = &self.tabs[i].scene.session.document;
        let Some(mut link) = doc.get_entity(grading).and_then(grading::link_of) else { return self.grading_pop() };
        let group = w.groups.get(w.group).map(|g| Handle::new(g.1)).unwrap_or(link.group);
        let styles = [w.styles.get(w.cut_style).cloned().unwrap_or_default(), w.styles.get(w.fill_style).cloned().unwrap_or_default()];
        if group == link.group && styles == link.styles {
            return self.grading_pop();
        }
        self.push_undo_snapshot(i, "GRADINGPROPERTIES");
        let doc = &mut self.tabs[i].scene.session.document;
        let mut result = Ok(());
        if styles != link.styles {
            link.styles = styles;
            result = grading::set_link(doc, grading, link.clone());
        }
        if result.is_ok() && group != link.group {
            result = grading::move_to_group(doc, grading, group);
        }
        match result {
            Ok(()) => {
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                self.grading_modified();
                self.grading_pop();
            }
            Err(e) => {
                self.discard_last_undo_entry(i);
                if let Some(GradingWindow::GradingProps(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
                    w.error = Some(e);
                }
            }
        }
    }

    /// Create New, Copy Current Selection or Edit Current Selection of a
    /// Grading Properties style list: the grading style window over it,
    /// on the list's style (measured: New starts from the collection's
    /// settings as "New Grading Style" made by the user; Copy is "<name>
    /// [Copy]" keeping the creator).
    fn open_grading_style(&mut self, fill: bool, act: StyleAct) {
        let Some(GradingWindow::GradingProps(w)) = self.dialogs.grading_dialogs.windows.last() else { return };
        let current = w.styles.get(if fill { w.fill_style } else { w.cut_style }).cloned().unwrap_or_default();
        self.open_grading_style_of(current, fill, None, act);
    }

    /// The Grading Style window for `current` (`act`: new from it, a copy
    /// or itself); `tools`: opened from the pallet's style list.
    fn open_grading_style_of(&mut self, current: String, fill: bool, tools: Option<u8>, act: StyleAct) {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let taken = grading_style_names(doc);
        let Some(source) = grading_style_record(doc, &current) else { return };
        let (Some(mut st), Some(info)) = (c3d::grading_style_settings(doc, source), c3d::parcel_style_info(doc, source)) else {
            if let Some(GradingWindow::GradingProps(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
                w.error = Some(crate::t!("The style cannot be read.").into_owned());
            }
            return;
        };
        let user = super::parcels::user_name();
        let now = super::parcels::local_stamp(Some(super::parcels::now_secs()));
        // As for parcel styles: "<name> (2)", "<name> [Copy 1]" once taken.
        let unused = |n: &String| !taken.iter().any(|s| s.eq_ignore_ascii_case(n));
        let free = |base: String| std::iter::once(base.clone()).chain((2..).map(|n| format!("{base} ({n})"))).find(|n| unused(n)).unwrap_or(base);
        let copy_name = std::iter::once(format!("{current} [Copy]")).chain((1..).map(|n| format!("{current} [Copy {n}]"))).find(|n| unused(n)).unwrap_or_default();
        let (name, description, created_by, created, modified_by, modified) = match act {
            StyleAct::New => {
                let collection = doc.objects.get(&source).and_then(arch).map(|a| a.owner);
                if let Some(defaults) = collection.and_then(|c| c3d::grading_style_settings(doc, c)) {
                    st = c3d::GradingStyleSettings { size_type: 0, percent: 0.02, plotted: 2.0, fixed: 2.0, slope_pattern: Handle::new(0), slope_range: false, slope_min: 1.0 / 6.0, slope_max: 2.0, lists: defaults.lists };
                }
                (free(crate::t!("New Grading Style").into_owned()), String::new(), user.clone(), now.clone(), user, now)
            }
            StyleAct::Copy => (copy_name, info.description.clone(), info.created_by.clone(), now.clone(), user, now),
            _ => (info.name.clone(), info.description.clone(), info.created_by.clone(), super::parcels::local_stamp(info.created), info.modified_by.clone(), super::parcels::local_stamp(info.modified)),
        };
        let patterns = slope_patterns(doc);
        let rows = st.lists.iter().map(|l| l.iter().enumerate().map(|(k, c)| super::parcels::style_row(doc, GRADING_COMPONENTS.get(k).copied().unwrap_or(""), c)).collect()).collect();
        let window = GradingStyleWindow {
            source: source.value(),
            act,
            fill,
            tools,
            title: name.clone(),
            tab: 0,
            name,
            description: Multiline::new(&description),
            created_by,
            created,
            modified_by,
            modified,
            size_type: st.size_type.clamp(0, 2) as usize,
            sizes: [format!("{}%", plain(st.percent * 100.0)), format!("{:.2}mm", st.plotted * 1000.0), format!("{:.3}m", st.fixed)],
            slope_pattern: st.slope_pattern.value() != 0,
            pattern: patterns.iter().position(|p| p.1 == st.slope_pattern.value()).unwrap_or(0),
            patterns,
            slope_range: st.slope_range,
            slope_min: slope_ratio(st.slope_min),
            slope_max: slope_ratio(st.slope_max),
            view: 0,
            rows,
            layers: doc.layers.iter().map(|l| l.name.clone()).collect(),
            layer_colors: doc.layers.iter().map(|l| (l.name.clone(), component_rgb(doc, &c3d::ParcelStyleComponent { visible: true, color: document::types::Color::ByLayer, layer: l.handle, linetype: Handle::new(0), lineweight: -1, linetype_scale: 1.0 }).unwrap_or((255, 255, 255)))).collect(),
            linetypes: doc.line_types.iter().map(|l| l.name.clone()).collect(),
            error: None,
        };
        self.grading_window(GradingWindow::Style(Box::new(window)));
    }

    /// Style Detail of a Grading Properties style list.
    fn open_grading_style_detail(&mut self, fill: bool) {
        let i = self.active_tab;
        let Some(GradingWindow::GradingProps(w)) = self.dialogs.grading_dialogs.windows.last() else { return };
        let current = if fill { w.fill_style } else { w.cut_style };
        let names = w.styles.clone();
        let doc = &self.tabs[i].scene.session.document;
        let mut infos = Vec::new();
        let mut looks = Vec::new();
        for name in &names {
            let h = grading_style_record(doc, name);
            let info = h.and_then(|h| c3d::parcel_style_info(doc, h));
            infos.push(info.map_or_else(Default::default, |i| [i.description, i.created_by, super::parcels::local_stamp(i.created), i.modified_by, super::parcels::local_stamp(i.modified)]));
            let plan = h.and_then(|h| c3d::grading_style_settings(doc, h)).and_then(|s| s.lists.into_iter().next()).unwrap_or_default();
            looks.push(plan.iter().map(|c| (c.visible, component_rgb(doc, c))).collect());
        }
        self.dialogs.grading_dialogs.detail_fill = fill;
        self.grading_window(GradingWindow::StyleDetail(GradingStyleDetailWindow { names, infos, looks, current, tab: 0 }));
    }

    /// An edit of the grading style window or of Style Detail.
    fn grading_style_msg(&mut self, m: StyleMsg) {
        if let StyleMsg::Apply = m {
            return self.grading_style_ok(false);
        }
        let views = ["Plan", "Model"];
        // A page of its own size: the window fits it.
        let mut refit = false;
        match self.dialogs.grading_dialogs.windows.last_mut() {
            Some(GradingWindow::Style(w)) => {
                w.error = None;
                let view = w.view;
                match m {
                    StyleMsg::Tab(k) => {
                        w.tab = k;
                        refit = true;
                    }
                    StyleMsg::Name(s) => w.name = s,
                    StyleMsg::Description(a) => w.description.0.perform(a),
                    StyleMsg::DescriptionText(s) => w.description = Multiline::new(&s),
                    StyleMsg::CreatedBy(s) => w.created_by = s,
                    StyleMsg::SizeAt(k, s) => {
                        if let Some(v) = w.sizes.get_mut(k) {
                            *v = s;
                        }
                    }
                    StyleMsg::SizeType(s) => w.size_type = MARKER_SIZES.iter().position(|x| crate::t!(*x) == s.as_str() || *x == s).unwrap_or(w.size_type),
                    StyleMsg::Size(s) => w.sizes[w.size_type.min(2)] = s,
                    StyleMsg::SlopePattern(b) => w.slope_pattern = b,
                    StyleMsg::Pattern(s) => w.pattern = w.patterns.iter().position(|p| p.0 == s).unwrap_or(w.pattern),
                    StyleMsg::SlopeRange(b) => w.slope_range = b,
                    StyleMsg::Min(s) => w.slope_min = s,
                    StyleMsg::Max(s) => w.slope_max = s,
                    StyleMsg::View(s) => w.view = views.iter().position(|v| crate::t!(*v) == s.as_str() || *v == s).unwrap_or(w.view),
                    StyleMsg::Visible(k, b) => {
                        if let Some(r) = w.rows.get_mut(view).and_then(|r| r.get_mut(k)) {
                            r.visible = b;
                        }
                    }
                    StyleMsg::Field(k, f, v) => {
                        if let Some(r) = w.rows.get_mut(view).and_then(|r| r.get_mut(k)) {
                            match f {
                                StyleField::Layer => r.layer = v,
                                StyleField::Color => r.color = v,
                                StyleField::Linetype => r.linetype = v,
                                StyleField::Scale => r.scale = v,
                                StyleField::Lineweight => r.lineweight = v,
                            }
                        }
                    }
                    _ => {}
                }
            }
            Some(GradingWindow::StyleDetail(w)) => match m {
                StyleMsg::Detail(s) => w.current = w.names.iter().position(|n| *n == s).unwrap_or(w.current),
                StyleMsg::DetailTab(k) => {
                    w.tab = k;
                    refit = true;
                }
                _ => {}
            },
            _ => {}
        }
        if refit {
            self.refit_tool_window(ModalKind::Grading);
        }
    }

    /// OK (`close`) or Apply of the grading style window: the style made,
    /// copied or edited with the window's values, picked in the list it
    /// came from; a bad value leaves the drawing as it was.
    fn grading_style_ok(&mut self, close: bool) {
        let i = self.active_tab;
        let Some(GradingWindow::Style(w)) = self.dialogs.grading_dialogs.windows.last().cloned() else { return };
        let name = w.name.trim().to_string();
        let names = grading_style_names(&self.tabs[i].scene.session.document);
        let editing = w.act == StyleAct::Edit;
        let size = |k: usize, unit: &str, scale: f64| w.sizes[k].trim().trim_end_matches(unit).trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0).map(|v| v * scale);
        let values = (|| -> Result<(f64, f64, f64, f64, f64), String> {
            if name.is_empty() {
                return Err(crate::t!("The name must be at least one character long.").into_owned());
            }
            if names.iter().any(|s| s.eq_ignore_ascii_case(&name)) && !(editing && w.title.eq_ignore_ascii_case(&name)) {
                return Err(crate::tf!("The name, {}, is already in use.", name).into_owned());
            }
            let number = || crate::t!("Enter a number above 0.").into_owned();
            let sizes = (size(0, "%", 0.01).ok_or_else(number)?, size(1, "mm", 0.001).ok_or_else(number)?, size(2, "m", 1.0).ok_or_else(number)?);
            let slopes = (parse_ratio(&w.slope_min).ok_or_else(number)?, parse_ratio(&w.slope_max).ok_or_else(number)?);
            Ok((sizes.0, sizes.1, sizes.2, slopes.0, slopes.1))
        })();
        let (percent, plotted, fixed, slope_min, slope_max) = match values {
            Ok(v) => v,
            Err(e) => {
                if let Some(GradingWindow::Style(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
                    w.error = Some(e);
                }
                return;
            }
        };
        let user = super::parcels::user_name();
        let now = super::parcels::now_secs();
        let source = Handle::new(w.source);
        let description = w.description.text();
        self.push_undo_snapshot(i, "GRADINGPROPERTIES");
        let doc = &mut self.tabs[i].scene.session.document;
        let made = match w.act {
            StyleAct::New => c3d::add_new_grading_style(doc, source, &name, &user, now).and_then(|h| if description.is_empty() { Ok(h) } else { c3d::set_parcel_style_info(doc, h, &name, &description, &user, now).map(|_| h) }),
            StyleAct::Copy => c3d::add_parcel_style(doc, source, &name, &description, &w.created_by, &user, now),
            _ => c3d::set_parcel_style_info(doc, source, &name, &description, &user, now).map(|_| source),
        };
        let result = made.map_err(|e| e.to_string()).and_then(|h| {
            let mut st = c3d::grading_style_settings(doc, h).ok_or_else(|| crate::t!("The style cannot be read.").into_owned())?;
            st.size_type = w.size_type as i32;
            st.percent = percent;
            st.plotted = plotted;
            st.fixed = fixed;
            st.slope_pattern = Handle::new(if w.slope_pattern { w.patterns.get(w.pattern).map_or(0, |p| p.1) } else { 0 });
            st.slope_range = w.slope_range;
            st.slope_min = slope_min;
            st.slope_max = slope_max;
            for (rows, list) in w.rows.iter().zip(st.lists.iter_mut()) {
                for (r, c) in rows.iter().zip(list.iter_mut()) {
                    super::parcels::apply_row(doc, r, c)?;
                }
            }
            c3d::set_grading_style_settings(doc, h, &st, &user, now).map_err(|e| e.to_string())?;
            // Summary's Created By.
            if c3d::parcel_style_info(doc, h).is_some_and(|i| i.created_by != w.created_by) {
                c3d::set_parcel_style_created_by(doc, h, &w.created_by).map_err(|e| e.to_string())?;
            }
            grading::restyle(doc, &name)?;
            Ok(h)
        });
        match result {
            Ok(h) => {
                self.tabs[i].dirty = true;
                let styles = grading_style_names(&self.tabs[i].scene.session.document);
                let d = &mut self.dialogs.grading_dialogs;
                if close {
                    d.windows.pop();
                } else if let Some(GradingWindow::Style(s)) = d.windows.last_mut() {
                    // Apply: the window stays on the style written.
                    s.source = h.value();
                    s.act = StyleAct::Edit;
                    s.title = name.clone();
                    s.modified_by = user;
                    s.modified = super::parcels::local_stamp(Some(now));
                }
                // The lists under it show the style, picked where it came from.
                if let Some(GradingWindow::GradingProps(p)) = d.windows.iter_mut().rev().find(|x| matches!(x, GradingWindow::GradingProps(_))) {
                    let keep = |k: usize| p.styles.get(k).cloned();
                    let (cut, fill) = (keep(p.cut_style), keep(p.fill_style));
                    let renamed = |old: Option<String>| if editing && old.as_deref() == Some(w.title.as_str()) { Some(name.clone()) } else { old };
                    let (cut, fill) = (renamed(cut), renamed(fill));
                    p.styles = styles.clone();
                    let at = |n: Option<String>, k: usize| n.and_then(|n| p.styles.iter().position(|s| *s == n)).unwrap_or(k);
                    p.cut_style = at(cut, p.cut_style);
                    p.fill_style = at(fill, p.fill_style);
                    if let Some(k) = p.styles.iter().position(|s| *s == name) {
                        if w.fill { p.fill_style = k } else { p.cut_style = k }
                    }
                }
                // The infills' list: the style written picked.
                if let Some(GradingWindow::InfillStyle(p)) = d.windows.iter_mut().rev().find(|x| matches!(x, GradingWindow::InfillStyle(_))) {
                    p.styles = styles;
                    p.styles.sort_by_key(|s| s.to_lowercase());
                    p.style = p.styles.iter().position(|s| *s == name).unwrap_or(0);
                }
                // The pallet's list it came from takes the style written; a
                // style renamed keeps its place in the others.
                let id = self.tabs[i].id;
                if let Some(t) = self.dialogs.grading_dialogs.docs.get_mut(&id) {
                    for s in t.styles.iter_mut().chain([&mut t.infill_style]).filter(|s| editing && s.as_deref() == Some(w.title.as_str())) {
                        *s = Some(name.clone());
                    }
                    if let Some(k) = w.tools {
                        t.styles[usize::from(k)] = Some(name.clone());
                    }
                }
                self.reset_modal_geometry();
                self.refit_tool_window(ModalKind::Grading);
                self.active_modal = Some(ModalKind::Grading);
            }
            Err(e) => {
                self.discard_last_undo_entry(i);
                if let Some(GradingWindow::Style(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
                    w.error = Some(e);
                }
            }
        }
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
        if !(spacing > 0.0) || !(0.0..90.0).contains(&angle) {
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
                self.command_line.push_error(&e);
            }
        }
    }

    /// GRADINGELEVEDITOR: "Select object:" (measured), then the pallet.
    pub(in crate::app) fn start_elevation_editor(&mut self) {
        let i = self.active_tab;
        self.run_grading_command(i, Box::new(GradingPickCommand::new("elevations")));
    }

    /// The Grading Elevation Editor over feature line `feature`.
    fn open_elevation_editor(&mut self, feature: Handle) {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        if c3d::feature_line_vertices(doc, feature).is_none() {
            return self.command_line.push_error(&crate::t!("The object is not a feature line whose elevations can be edited."));
        }
        // Measured: 1.000m to start with.
        let one = self.length_text(1.0);
        let e = &mut self.dialogs.grading_dialogs.elevations;
        e.open = true;
        e.feature = Some(feature.value());
        e.selected.clear();
        e.edits.clear();
        e.raise_lower = None;
        if e.increment.is_empty() {
            e.increment = one;
        }
        self.show_grading_editor(PanelId::GradingElevationEditor);
        self.elevation_marks();
    }

    /// The feature's vertices with their stations along it.
    fn elevation_vertices(&self) -> Option<(Handle, Vec<(f64, c3d::FeatureLineVertex)>)> {
        let feature = Handle::new(self.dialogs.grading_dialogs.elevations.feature?);
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let vertices = c3d::feature_line_vertices(doc, feature)?;
        let mut station = 0.0;
        let mut out = Vec::with_capacity(vertices.len());
        for (k, v) in vertices.iter().enumerate() {
            if k > 0 {
                let a = &vertices[k - 1];
                let chord = (v.point.x - a.point.x).hypot(v.point.y - a.point.y);
                let sweep = 4.0 * a.bulge.atan();
                station += if sweep.abs() > 1e-12 { chord * sweep / (2.0 * (sweep / 2.0).sin()) } else { chord };
            }
            out.push((station, v.clone()));
        }
        Some((feature, out))
    }

    /// The editor's points by station: the vertices (their index), then
    /// where its gradings turn between cut and fill (no index; measured
    /// read only).
    fn elevation_stations(&self) -> Vec<(f64, c3d::FeatureLineVertex, Option<usize>)> {
        let Some((feature, vertices)) = self.elevation_vertices() else { return Vec::new() };
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let mut v: Vec<(f64, c3d::FeatureLineVertex, Option<usize>)> = vertices.iter().enumerate().map(|(k, x)| (x.0, x.1.clone(), Some(k))).collect();
        // Measured: a point a grading split the line at lists read-only,
        // with an elevation point's mark.
        for (x, _) in v.iter_mut().zip(c3d::feature_line_breaks(doc, feature).unwrap_or_default()).filter(|(_, b)| *b) {
            x.1.elevation_point = true;
            x.2 = None;
        }
        for (station, z) in grading::cut_fill_points(doc, feature) {
            let Some(at) = v.iter().position(|x| x.0 > station) else { continue };
            if (v[at].0 - station).abs() < 1e-6 || at == 0 || (station - v[at - 1].0).abs() < 1e-6 {
                continue;
            }
            let a = &v[at - 1].1;
            let t = (station - v[at - 1].0) / (v[at].0 - v[at - 1].0);
            let point = document::types::Vector3::new(a.point.x + t * (v[at].1.point.x - a.point.x), a.point.y + t * (v[at].1.point.y - a.point.y), z);
            v.insert(at, (station, c3d::FeatureLineVertex { point, bulge: 0.0, elevation_point: true }, None));
        }
        v
    }

    /// The edited feature's points marked on the drawing while the editor
    /// is open (measured: a large mark on each PI, a small one on each
    /// elevation point and cut/fill turn; the marks themselves are drawn
    /// the OpenCAD way). Drawn for the current zoom, again at each zoom.
    pub(crate) fn elevation_marks(&mut self) {
        let i = self.active_tab;
        let e = &self.dialogs.grading_dialogs.elevations;
        let mut v = if e.open { self.elevation_stations() } else { Vec::new() };
        // Measured: with rows picked only their points keep a mark; with
        // none picked every point has one.
        if !e.selected.is_empty() {
            v.retain(|x| x.2.is_some_and(|k| e.selected.contains(&k)));
        }
        if v.is_empty() {
            if std::mem::take(&mut self.dialogs.grading_dialogs.elevations.marked) {
                self.tabs[i].scene.set_temp_graphics(Vec::new());
            }
            return;
        }
        let wpp = self.tabs[i].scene.camera_world_per_pixel().unwrap_or(0.0) / f64::from(crate::ui::icons::pixel_scale());
        if wpp <= 0.0 {
            return;
        }
        let ents: Vec<document::EntityType> = v
            .iter()
            .map(|(_, x, _)| {
                let (c, pi) = (x.point, !x.elevation_point);
                let r = if pi { 8.0 } else { 4.0 } * wpp;
                let mut p = document::entities::LwPolyline::new();
                p.is_closed = true;
                p.elevation = c.z;
                p.common.color = document::types::Color::Index(if pi { 3 } else { 8 });
                // A PI: a diamond; an elevation point: a circle.
                p.vertices = if pi {
                    [(r, 0.0), (0.0, r), (-r, 0.0), (0.0, -r)].iter().map(|d| document::entities::LwVertex::new(document::types::Vector2::new(c.x + d.0, c.y + d.1))).collect()
                } else {
                    [r, -r]
                        .iter()
                        .map(|d| {
                            let mut w = document::entities::LwVertex::new(document::types::Vector2::new(c.x + d, c.y));
                            w.bulge = 1.0;
                            w
                        })
                        .collect()
                };
                document::EntityType::LwPolyline(p)
            })
            .collect();
        let wires = self.tabs[i].scene.wires_for_entities(&ents);
        self.tabs[i].scene.set_temp_graphics(wires);
        let e = &mut self.dialogs.grading_dialogs.elevations;
        e.marked = true;
        e.marks_epoch = self.tabs[i].scene.epochs.geometry_epoch;
    }

    /// The Grading Elevation Editor's rows.
    fn elevation_rows(&self) -> Vec<ElevationRow> {
        let v = self.elevation_stations();
        if v.is_empty() {
            return Vec::new();
        }
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let p = usize::try_from(doc.header.linear_unit_precision).unwrap_or(3).min(8);
        let unit = unit_of(doc);
        // The elevation over the Relative to surface.
        let relative: Vec<Option<f64>> = match self.dialogs.grading_dialogs.elevations.relative {
            Some(s) => grading::surface_elevations(doc, Handle::new(s), &v.iter().map(|x| [x.1.point.x, x.1.point.y]).collect::<Vec<_>>()),
            None => Vec::new(),
        };
        let grade = |a: &(f64, c3d::FeatureLineVertex, Option<usize>), b: &(f64, c3d::FeatureLineVertex, Option<usize>)| {
            let run = (b.0 - a.0).abs();
            if run.abs() < 1e-12 { String::new() } else { format!("{:.2}%", (b.1.point.z - a.1.point.z) / run * 100.0) }
        };
        (0..v.len())
            .map(|k| ElevationRow {
                // Measured: the editor's stations carry no unit.
                station: crate::modules::civil::grading_tools::station_text(v[k].0, unit).trim_end_matches(unit).to_string(),
                elevation: format!("{:.p$}{unit}", v[k].1.point.z),
                // Measured: the length of the segment ahead, on its first
                // row; the grade back is looking back (falling ahead reads
                // rising back).
                length: v.get(k + 1).map(|n| format!("{:.p$}{unit}", n.0 - v[k].0)).unwrap_or_default(),
                grade_back: if k == 0 { String::new() } else { grade(&v[k], &v[k - 1]) },
                grade_ahead: v.get(k + 1).map(|n| grade(&v[k], n)).unwrap_or_default(),
                relative: relative.get(k).copied().flatten().map(|s| format!("{:.p$}{unit}", v[k].1.point.z - s)).unwrap_or_default(),
                elevation_point: v[k].1.elevation_point,
                vertex: v[k].2,
                s: v[k].0,
                z: v[k].1.point.z,
                surface: relative.get(k).copied().flatten(),
            })
            .collect()
    }

    /// The feature's vertices replaced by `vertices`; its gradings follow.
    fn elevation_write(&mut self, feature: Handle, vertices: &[c3d::FeatureLineVertex]) {
        let i = self.active_tab;
        self.push_undo_snapshot(i, "GRADINGELEVEDITOR");
        let doc = &mut self.tabs[i].scene.session.document;
        let result = grading::set_line_vertices(doc, feature, vertices);
        match result {
            Ok(()) => {
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                self.grading_modified();
            }
            Err(e) => {
                // Refused: the drawing is as it was, whatever step failed,
                // and the editor says why in its own words (the writer's
                // reason is not shown).
                self.discard_last_undo_entry(i);
                let text = match e.contains("the site is graded") {
                    true => "This feature line's site is graded: changing it would rebuild its gradings, which is not supported yet. The change was not made.",
                    false => "This feature line's site keeps gradings that cannot be written again yet. The change was not made.",
                };
                self.command_line.push_error(&crate::t!(text));
                self.elevation_notice(text);
            }
        }
    }

    /// The rows a control works on: the rows picked, every row when none
    /// is (measured).
    fn elevation_targets(&self, count: usize) -> Vec<usize> {
        let mut picked: Vec<usize> = self.dialogs.grading_dialogs.elevations.selected.iter().copied().filter(|k| *k < count).collect();
        picked.sort_unstable();
        picked.dedup();
        if picked.is_empty() {
            picked = (0..count).collect();
        }
        picked
    }

    /// The editor's message box (titled like the reference's notices).
    fn elevation_notice(&mut self, text: &str) {
        self.palettes.traverse_notice = Some(("Grading Elevation Editor", crate::t!(text).into_owned(), 1));
        self.active_modal = Some(ModalKind::TraverseNotice);
    }

    /// A Grading Elevation Editor control.
    fn on_elevation_editor(&mut self, m: ElevationMsg) {
        let e = &mut self.dialogs.grading_dialogs.elevations;
        match m {
            ElevationMsg::Select => return self.start_elevation_editor(),
            ElevationMsg::Row(k) => {
                match e.selected.iter().position(|x| *x == k) {
                    Some(at) => {
                        e.selected.remove(at);
                    }
                    None => e.selected.push(k),
                }
                e.raise_lower = None;
                return;
            }
            ElevationMsg::Increment(s) => return e.increment = s,
            ElevationMsg::Breaks(on) => return e.breaks_only = on,
            ElevationMsg::Unselect => {
                e.raise_lower = None;
                return e.selected.clear();
            }
            // Measured: Set Increment lets the increment be typed.
            ElevationMsg::SetIncrement => {
                e.raise_lower = None;
                return e.increment_on = !e.increment_on;
            }
            ElevationMsg::RaiseLowerText(s) => {
                if let Some(z) = e.raise_lower.as_mut() {
                    *z = s;
                }
                return;
            }
            ElevationMsg::Relative(name) => {
                let doc = &self.tabs[self.active_tab].scene.session.document;
                let surface = tin_surfaces(doc).into_iter().find(|s| s.0 == name).map(|s| s.1);
                return self.dialogs.grading_dialogs.elevations.relative = surface;
            }
            // Measured: "Select Surface:".
            ElevationMsg::PickRelative => return self.grading_pick_start("relsurface"),
            ElevationMsg::Grade(row, ahead, text) => return e.grade_edit = Some((row, ahead, text)),
            ElevationMsg::GradeApply(row, ahead) => return self.elevation_grade(row, ahead),
            _ => {}
        }
        let Some((feature, v)) = self.elevation_vertices() else { return };
        let mut vertices: Vec<c3d::FeatureLineVertex> = v.iter().map(|x| x.1.clone()).collect();
        let targets = self.elevation_targets(v.len());
        let number = |s: &str| s.trim().trim_end_matches(|c: char| c.is_alphabetic()).trim().parse::<f64>().ok();
        match m {
            ElevationMsg::Zoom => {
                let i = self.active_tab;
                self.tabs[i].scene.zoom_to_entities(&[feature]);
                return;
            }
            // Measured: the Create Quick Profiles step for the line shown,
            // with no prompt.
            ElevationMsg::QuickProfile => {
                let i = self.active_tab;
                return self.quick_profile_picked(i, &format!("O {:X}", feature.value()));
            }
            // Measured: the box shows the first row's elevation and takes
            // the new one.
            ElevationMsg::RaiseLower => {
                let first = targets.first().map(|k| v[*k].1.point.z);
                let text = first.map(|z| self.length_text(z));
                let e = &mut self.dialogs.grading_dialogs.elevations;
                e.raise_lower = match e.raise_lower {
                    Some(_) => None,
                    None => text,
                };
                return;
            }
            // The rows move by the difference the typed elevation makes on
            // the first of them (one row: it takes the elevation typed).
            ElevationMsg::RaiseLowerApply => {
                let e = &mut self.dialogs.grading_dialogs.elevations;
                let Some(z) = e.raise_lower.as_deref().and_then(number) else { return };
                let Some(first) = targets.first() else { return };
                let by = z - v[*first].1.point.z;
                for k in &targets {
                    vertices[*k].point.z += by;
                }
                e.raise_lower = Some(format!("{z:.3}"));
            }
            ElevationMsg::Value(k, text) => {
                let e = &mut self.dialogs.grading_dialogs.elevations;
                e.edits.retain(|x| x.0 != k);
                match (number(&text), vertices.get_mut(k)) {
                    (Some(z), Some(v)) => v.point.z = z,
                    _ => return e.edits.push((k, text)),
                }
            }
            ElevationMsg::Step(up) => {
                let Some(step) = number(&self.dialogs.grading_dialogs.elevations.increment) else { return };
                for k in &targets {
                    vertices[*k].point.z += if up { step } else { -step };
                }
            }
            // Measured: one row picked is refused; else the Flatten window.
            ElevationMsg::Flatten => {
                if targets.len() < 2 {
                    return self.elevation_notice("You must select two or more rows to flatten, or clear the selection to flatten the entire feature line.");
                }
                let grade = self.dialogs.grading_dialogs.elevations.flatten_grade;
                return self.grading_window(GradingWindow::Flatten(grade));
            }
            // Measured: "Specify point:", then Insert PVI.
            ElevationMsg::Insert => return self.grading_pick_start("elevpoint"),
            ElevationMsg::Delete => {
                let e = &mut self.dialogs.grading_dialogs.elevations;
                let mut picked: Vec<usize> = e.selected.iter().copied().filter(|k| vertices.get(*k).is_some_and(|v| v.elevation_point)).collect();
                if picked.is_empty() {
                    return self.elevation_notice("You must highlight an intermediate elevation point in the editor to delete.");
                }
                picked.sort_unstable();
                for k in picked.iter().rev() {
                    vertices.remove(*k);
                }
                e.selected.clear();
            }
            ElevationMsg::FromSurface => {
                let doc = &self.tabs[self.active_tab].scene.session.document;
                let surfaces: Vec<(String, u64)> = tin_surfaces(doc).into_iter().map(|s| (s.0, s.1)).collect();
                let wanted = self.dialogs.grading_dialogs.elevations.relative.or(self.dialogs.grading_dialogs.docs.get(&self.tabs[self.active_tab].id).and_then(|d| d.surface));
                let surface = surfaces.iter().position(|s| Some(s.1) == wanted).unwrap_or(0);
                let height = self.length_text(0.0);
                // Measured: from the editor the grade breaks start off.
                return self.grading_window(GradingWindow::FromSurface(FromSurfaceWindow { surfaces, surface, breaks: false, relative: false, height, error: None }));
            }
            ElevationMsg::Reverse => {
                vertices.reverse();
                // A segment's bulge sits on its start: it moves one back and
                // turns the other way.
                let bulges: Vec<f64> = vertices.iter().map(|v| v.bulge).collect();
                let n = vertices.len();
                for k in 0..n {
                    vertices[k].bulge = if k + 1 < n { -bulges[k + 1] } else { 0.0 };
                }
                self.dialogs.grading_dialogs.elevations.selected.clear();
            }
            _ => return,
        }
        self.elevation_write(feature, &vertices);
    }

    /// A grade typed into row `row` (ahead, else back): the next (previous)
    /// point that takes an elevation gets the one the grade gives from the
    /// row; with that row among two or more picked, each picked row's in
    /// turn, each from the elevation the one before gave it (measured).
    fn elevation_grade(&mut self, row: usize, ahead: bool) {
        let typed = self.dialogs.grading_dialogs.elevations.grade_edit.take().filter(|g| g.0 == row && g.1 == ahead);
        let Some(g) = typed.and_then(|g| g.2.trim().trim_end_matches('%').trim().parse::<f64>().ok()) else { return };
        let Some((feature, v)) = self.elevation_vertices() else { return };
        let stations = self.elevation_stations();
        let selected = &self.dialogs.grading_dialogs.elevations.selected;
        let chained = stations.get(row).and_then(|x| x.2).is_some_and(|k| selected.len() > 1 && selected.contains(&k));
        let mut rows: Vec<usize> = match chained {
            true => (0..stations.len()).filter(|j| stations[*j].2.is_some_and(|k| selected.contains(&k))).collect(),
            false => vec![row],
        };
        if !ahead {
            rows.reverse();
        }
        let mut z: Vec<f64> = stations.iter().map(|x| x.1.point.z).collect();
        let mut vertices: Vec<c3d::FeatureLineVertex> = v.iter().map(|x| x.1.clone()).collect();
        for r in rows {
            let next = match ahead {
                true => (r + 1..stations.len()).find(|j| stations[*j].2.is_some()),
                false => (0..r).rev().find(|j| stations[*j].2.is_some()),
            };
            let Some(j) = next else { continue };
            z[j] = z[r] + g / 100.0 * (stations[j].0 - stations[r].0).abs();
            if let Some(k) = stations[j].2.filter(|k| *k < vertices.len()) {
                vertices[k].point.z = z[j];
            }
        }
        self.elevation_write(feature, &vertices);
    }

    /// Flatten's OK: the rows worked on at the first row's elevation, or
    /// on one grade from the first to the last (measured).
    fn elevation_flatten(&mut self, grade: bool) {
        let Some((feature, v)) = self.elevation_vertices() else { return };
        let targets = self.elevation_targets(v.len());
        let (Some(&a), Some(&b)) = (targets.first(), targets.last()) else { return };
        let mut vertices: Vec<c3d::FeatureLineVertex> = v.iter().map(|x| x.1.clone()).collect();
        let (sa, sb, za, zb) = (v[a].0, v[b].0, v[a].1.point.z, v[b].1.point.z);
        for k in &targets {
            vertices[*k].point.z = match grade {
                true if (sb - sa).abs() > 1e-12 => za + (zb - za) * (v[*k].0 - sa) / (sb - sa),
                _ => za,
            };
        }
        self.elevation_write(feature, &vertices);
    }

    /// The point picked for Insert Elevation Point: Insert PVI opens with
    /// its station along the line and the line's elevation there.
    fn elevation_insert_at(&mut self, x: f64, y: f64) {
        let Some((_, v)) = self.elevation_vertices() else { return };
        let Some((station, z)) = elevation_station_at(&v, [x, y]) else { return };
        let unit = unit_of(&self.tabs[self.active_tab].scene.session.document);
        let station = crate::modules::civil::grading_tools::station_text(station, unit).trim_end_matches(unit).to_string();
        let elevation = self.length_text(z);
        self.grading_window(GradingWindow::InsertPoint(InsertPointWindow { station, elevation, error: None }));
    }

    /// Insert PVI's OK: an elevation point at the station typed.
    fn elevation_insert_ok(&mut self, w: &InsertPointWindow) {
        let Some((feature, v)) = self.elevation_vertices() else { return };
        let unit = unit_of(&self.tabs[self.active_tab].scene.session.document);
        let number = |s: &str| s.trim().trim_end_matches(|c: char| c.is_alphabetic()).trim().parse::<f64>().ok();
        let station = crate::modules::civil::grading_tools::read_station(&w.station, unit);
        let end = v.last().map_or(0.0, |x| x.0);
        let inside = station.filter(|s| *s > 1e-9 && *s < end - 1e-9 && !v.iter().any(|x| (x.0 - s).abs() < 1e-9));
        let (Some(station), Some(z)) = (inside, number(&w.elevation)) else {
            if let Some(GradingWindow::InsertPoint(x)) = self.dialogs.grading_dialogs.windows.last_mut() {
                x.error = Some(crate::t!("The station must be on the line, between its points.").into_owned());
            }
            return;
        };
        let mut vertices: Vec<c3d::FeatureLineVertex> = v.iter().map(|x| x.1.clone()).collect();
        let k = v.iter().rposition(|x| x.0 < station).unwrap_or(0);
        let f = (station - v[k].0) / (v[k + 1].0 - v[k].0);
        let (p, b1, b2) = segment_split(&v[k].1, &v[k + 1].1, f);
        vertices[k].bulge = b1;
        vertices.insert(k + 1, c3d::FeatureLineVertex { point: document::types::Vector3::new(p[0], p[1], z), bulge: b2, elevation_point: true });
        self.grading_pop();
        self.elevation_write(feature, &vertices);
    }

    /// Set Elevations from Surface's OK: the rows worked on take the
    /// surface's elevations (raised by the height when relative), and
    /// with grade breaks the straight segments between them get an
    /// elevation point where they cross the surface's triangles.
    fn elevation_from_surface_ok(&mut self, w: &FromSurfaceWindow) {
        let Some((feature, v)) = self.elevation_vertices() else { return };
        let Some(surface) = w.surfaces.get(w.surface).map(|s| Handle::new(s.1)) else { return };
        let number = |s: &str| s.trim().trim_end_matches(|c: char| c.is_alphabetic()).trim().parse::<f64>().ok();
        let height = match w.relative {
            true => match number(&w.height) {
                Some(h) => h,
                None => {
                    if let Some(GradingWindow::FromSurface(x)) = self.dialogs.grading_dialogs.windows.last_mut() {
                        x.error = Some(crate::t!("Enter a number.").into_owned());
                    }
                    return;
                }
            },
            false => 0.0,
        };
        let targets = self.elevation_targets(v.len());
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let mut vertices: Vec<c3d::FeatureLineVertex> = v.iter().map(|x| x.1.clone()).collect();
        let points: Vec<[f64; 2]> = targets.iter().map(|k| [v[*k].1.point.x, v[*k].1.point.y]).collect();
        for (k, z) in targets.iter().zip(grading::surface_elevations(doc, surface, &points)) {
            if let Some(z) = z {
                vertices[*k].point.z = z + height;
            }
        }
        if w.breaks {
            let edges = grading::surface_edges(doc, surface);
            let mut out = Vec::with_capacity(vertices.len());
            for k in 0..vertices.len() {
                let a = vertices[k].clone();
                out.push(a.clone());
                let Some(b) = vertices.get(k + 1) else { continue };
                // Only between rows worked on, along straight segments.
                if a.bulge.abs() > 1e-12 || !targets.contains(&k) || !targets.contains(&(k + 1)) {
                    continue;
                }
                let (u, d) = ([a.point.x, a.point.y], [b.point.x - a.point.x, b.point.y - a.point.y]);
                let mut cuts: Vec<f64> = edges
                    .iter()
                    .filter_map(|(m, n)| {
                        let e = [n[0] - m[0], n[1] - m[1]];
                        let den = d[0] * e[1] - d[1] * e[0];
                        if den.abs() < 1e-12 {
                            return None;
                        }
                        let w = [m[0] - u[0], m[1] - u[1]];
                        let f = (w[0] * e[1] - w[1] * e[0]) / den;
                        let g = (w[0] * d[1] - w[1] * d[0]) / den;
                        (f > 1e-6 && f < 1.0 - 1e-6 && (-1e-9..=1.0 + 1e-9).contains(&g)).then_some(f)
                    })
                    .collect();
                cuts.sort_by(f64::total_cmp);
                cuts.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
                let at: Vec<[f64; 2]> = cuts.iter().map(|f| [u[0] + d[0] * f, u[1] + d[1] * f]).collect();
                for (p, z) in at.iter().zip(grading::surface_elevations(doc, surface, &at)) {
                    out.push(c3d::FeatureLineVertex { point: document::types::Vector3::new(p[0], p[1], z.map_or(a.point.z, |z| z + height)), bulge: 0.0, elevation_point: true });
                }
            }
            vertices = out;
        }
        self.dialogs.grading_dialogs.elevations.selected.clear();
        self.grading_pop();
        self.elevation_write(feature, &vertices);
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

    /// The windows' automation fields (`key=value`); `None`: no such field.
    pub(in crate::app) fn grading_automation(&mut self, key: &str, value: &str) -> Option<Message> {
        let top = self.dialogs.grading_dialogs.windows.last()?;
        let on = matches!(value, "on" | "1" | "true" | "");
        let m = |g: G| Some(Message::GradingDialog(g));
        let step = |s: M| Some(Message::SurfaceDialog(s));
        match (top, key) {
            (_, "ok") => match top {
                GradingWindow::CreateGroup(w) if w.name_step.is_some() => step(M::NameOk),
                GradingWindow::Layer(w) if w.step.as_ref().is_some_and(|s| s.list.is_some()) => step(M::LayerListOk),
                GradingWindow::Layer(w) if w.step.is_some() => step(M::LayerOk),
                _ => m(G::Ok),
            },
            (_, "cancel") => Some(Message::CloseModal),
            (GradingWindow::CreateGroup(w), "name") if w.name_step.is_some() => step(M::NameText(value.into())),
            (GradingWindow::CreateGroup(_), "name") => m(G::Name(value.into())),
            (GradingWindow::CreateGroup(_), "name_open") => m(G::OpenName),
            (GradingWindow::CreateGroup(_), "number_style") => step(M::NumberStyle(value.parse().ok()?)),
            (GradingWindow::CreateGroup(_), "start") => step(M::NameStart(value.into())),
            (GradingWindow::CreateGroup(_), "increment") => step(M::NameIncrement(value.into())),
            (GradingWindow::CreateGroup(_), "description") => m(G::DescriptionText(value.into())),
            (GradingWindow::GroupProps(_), "name") => m(G::Name(value.into())),
            (GradingWindow::GroupProps(_), "description") => m(G::DescriptionText(value.into())),
            (GradingWindow::CreateGroup(_), "auto_surface") => m(G::AutoSurface(on)),
            (GradingWindow::CreateGroup(_), "use_group_name") => m(G::UseGroupName(on)),
            (GradingWindow::CreateGroup(_), "style") => m(G::Style(value.into())),
            (GradingWindow::CreateGroup(_), "spacing") => m(G::Spacing(value.into())),
            (GradingWindow::CreateGroup(_), "angle") => m(G::Angle(value.into())),
            (GradingWindow::CreateGroup(_), "base_surface") => m(G::BaseOn(on)),
            (GradingWindow::CreateGroup(_), "base") => m(G::Base(value.into())),
            (GradingWindow::CreateGroup(_), "tab") => m(G::Tab(value.parse().ok()?)),
            (GradingWindow::CreateGroup(_), "style_menu") => m(G::StyleMenu(on.then_some(false))),
            (GradingWindow::CreateGroup(_), "style_copy") => m(G::StyleAct(false, StyleAct::Copy)),
            (GradingWindow::CreateGroup(_), "style_pick") => m(G::StyleAct(false, StyleAct::Pick)),
            (GradingWindow::GradingProps(_) | GradingWindow::GroupProps(_), "fold") => m(G::Fold(match value {
                "description" if matches!(top, GradingWindow::GradingProps(_)) => crate::ui::window::grading_dialogs::Fold::PropsDescription,
                "styles" => crate::ui::window::grading_dialogs::Fold::PropsStyles,
                "general" => crate::ui::window::grading_dialogs::Fold::PropsGeneral,
                "description" => crate::ui::window::grading_dialogs::Fold::GroupDescription,
                "surface" => crate::ui::window::grading_dialogs::Fold::GroupSurface,
                "base" => crate::ui::window::grading_dialogs::Fold::GroupBase,
                "uses" => crate::ui::window::grading_dialogs::Fold::GroupUses,
                _ => return None,
            })),
            (GradingWindow::GradingProps(_), "style_menu") => m(G::StyleMenu(match value {
                "cut" => Some(false),
                "fill" => Some(true),
                _ => None,
            })),
            (GradingWindow::SelectGroup(_), "site") => m(G::Site(value.into())),
            (GradingWindow::SelectGroup(_), "group") => m(G::Group(value.into())),
            (GradingWindow::SelectGroup(_), "create_group") => m(G::CreateGroup),
            (GradingWindow::SelectSurface(_), "surface") => m(G::Surface(value.into())),
            (GradingWindow::Layer(_), "layer") => m(G::Layer(value.into())),
            (GradingWindow::Layer(_), "layer_open") => m(G::OpenLayer),
            (GradingWindow::CriteriaSet(_), "set") => m(G::Set(value.into())),
            (GradingWindow::InfillStyle(_), "style") => m(G::InfillStyle(value.into())),
            (GradingWindow::InfillStyle(_), "style_menu") => m(G::StyleMenu(on.then_some(false))),
            (GradingWindow::InfillStyle(_), "style_new" | "style_copy" | "style_edit" | "style_pick") => m(G::StyleAct(
                false,
                match key {
                    "style_new" => StyleAct::New,
                    "style_copy" => StyleAct::Copy,
                    "style_pick" => StyleAct::Pick,
                    _ => StyleAct::Edit,
                },
            )),
            (GradingWindow::EndCriteria(_), "set") => m(G::Set(value.into())),
            (GradingWindow::EndCriteria(_), "criteria") => m(G::EndCriteria(value.into())),
            (GradingWindow::Criteria(_), "name") => m(G::CriteriaName(value.into())),
            (GradingWindow::Criteria(_), "description") => m(G::CriteriaDescription(value.into())),
            // `<param>=<text>` / `lock_<param>=1|0`: a criteria's row
            // (value, format, cut_format, fill_format, search, overlap).
            (GradingWindow::Criteria(_), k) => {
                let param = |p: &str| match p {
                    "value" => Some(ParamKey::Value),
                    "format" => Some(ParamKey::Format(crate::ui::window::grading_dialogs::Which::One)),
                    "cut_format" => Some(ParamKey::Format(crate::ui::window::grading_dialogs::Which::Cut)),
                    "fill_format" => Some(ParamKey::Format(crate::ui::window::grading_dialogs::Which::Fill)),
                    "search" => Some(ParamKey::Search),
                    "overlap" => Some(ParamKey::Overlap),
                    _ => None,
                };
                match k.strip_prefix("lock_") {
                    Some(p) => m(G::CriteriaLock(param(p)?, value == "1")),
                    None => m(G::CriteriaParam(param(k)?, value.into())),
                }
            }
            (GradingWindow::AutoBalance(_), "required") => m(G::Required(value.into())),
            (GradingWindow::GradingProps(_), "group") => m(G::Group(value.into())),
            (GradingWindow::GradingProps(_), "cut_style") => m(G::CutStyle(value.into())),
            (GradingWindow::GradingProps(_), "fill_style") => m(G::FillStyle(value.into())),
            // As the list's menu picks it: its face then shows Pick from Drawing.
            (GradingWindow::GradingProps(_), "pick_style") => m(G::StyleAct(value == "fill", StyleAct::Pick)),
            (GradingWindow::GradingProps(_), "style_new" | "style_copy" | "style_edit") => m(G::StyleAct(
                value == "fill",
                match key {
                    "style_new" => StyleAct::New,
                    "style_copy" => StyleAct::Copy,
                    _ => StyleAct::Edit,
                },
            )),
            (GradingWindow::GradingProps(_), "style_detail") => m(G::StyleDetail(value == "fill")),
            (GradingWindow::Style(_), "tab") => m(G::GradingStyle(StyleMsg::Tab(value.parse().ok()?))),
            (GradingWindow::Style(_), "name") => m(G::GradingStyle(StyleMsg::Name(value.into()))),
            (GradingWindow::Style(_), "size_type") => m(G::GradingStyle(StyleMsg::SizeType(MARKER_SIZES.get(value.parse::<usize>().ok()?)?.to_string()))),
            (GradingWindow::Style(_), "size") => m(G::GradingStyle(StyleMsg::Size(value.into()))),
            (GradingWindow::Style(_), "slope_pattern") => m(G::GradingStyle(StyleMsg::SlopePattern(on))),
            (GradingWindow::Style(_), "pattern") => m(G::GradingStyle(StyleMsg::Pattern(value.into()))),
            (GradingWindow::Style(_), "slope_range") => m(G::GradingStyle(StyleMsg::SlopeRange(on))),
            (GradingWindow::Style(_), "min") => m(G::GradingStyle(StyleMsg::Min(value.into()))),
            (GradingWindow::Style(_), "max") => m(G::GradingStyle(StyleMsg::Max(value.into()))),
            (GradingWindow::Style(_), "view") => m(G::GradingStyle(StyleMsg::View(["Plan", "Model"].get(value.parse::<usize>().ok()?)?.to_string()))),
            (GradingWindow::Style(_), "visible") => {
                let (k, b) = value.split_once(',')?;
                m(G::GradingStyle(StyleMsg::Visible(k.parse().ok()?, matches!(b, "on" | "1" | "true"))))
            }
            (GradingWindow::Style(_), "color") => {
                let (k, c) = value.split_once(',')?;
                m(G::GradingStyle(StyleMsg::Field(k.parse().ok()?, StyleField::Color, c.into())))
            }
            (GradingWindow::Style(_), "apply") => m(G::GradingStyle(StyleMsg::Apply)),
            (GradingWindow::StyleDetail(_), "style") => m(G::GradingStyle(StyleMsg::Detail(value.into()))),
            (GradingWindow::StyleDetail(_), "tab") => m(G::GradingStyle(StyleMsg::DetailTab(value.parse().ok()?))),
            (GradingWindow::GroupProps(_), "auto_surface") => m(G::AutoSurface(on)),
            (GradingWindow::GroupProps(_), "spacing") => m(G::Spacing(value.into())),
            (GradingWindow::GroupProps(_), "angle") => m(G::Angle(value.into())),
            (GradingWindow::GroupProps(_), "base_surface") => m(G::BaseOn(on)),
            (GradingWindow::GroupProps(_), "base") => m(G::Base(value.into())),
            (GradingWindow::GroupProps(_), "apply") => m(G::Apply),
            (GradingWindow::Flatten(_), "grade") => m(G::FlattenGrade(on)),
            (GradingWindow::DeleteSurface(_), "yes") => m(G::DeleteSurface(true)),
            (GradingWindow::DeleteSurface(_), "no") => m(G::DeleteSurface(false)),
            (GradingWindow::InsertPoint(_), "station") => m(G::InsertStation(value.into())),
            (GradingWindow::InsertPoint(_), "elevation") => m(G::InsertElevation(value.into())),
            (GradingWindow::FromSurface(_), "surface") => m(G::Surface(value.into())),
            (GradingWindow::FromSurface(_), "breaks") => m(G::SurfaceBreaks(on)),
            (GradingWindow::FromSurface(_), "relative") => m(G::SurfaceRelative(on)),
            (GradingWindow::FromSurface(_), "height") => m(G::SurfaceHeight(value.into())),
            _ => None,
        }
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

fn start_at(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let name = command_text.split_whitespace().next().unwrap_or_default().trim_start_matches('_').to_ascii_uppercase();
    match name.as_str() {
        "DELETEGRADING" | "AECCDELETEGRADING" | "AECCDELETEGRADINGS" => app.start_grading_at(AtFor::Delete),
        "EDITGRADING" | "AECCEDITGRADING" => app.start_grading_at(AtFor::Edit),
        "GRADINGEDITOR" | "AECCGRADINGEDITOR" => app.start_grading_at(AtFor::Editor),
        "GRADINGPROPERTIES" | "AECCGRADINGPROPS" => app.start_grading_at(AtFor::Properties),
        "CHANGEGRADINGGROUP" | "AECCCHANGEGRADINGGROUP" => app.start_grading_at(AtFor::ChangeGroup),
        "GRADINGELEVEDITOR" | "AECCGRADINGELEVEDITOR" => app.start_elevation_editor(),
        // Measured: from the command, Select Grading Group first.
        _ => app.start_group_props(),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &[
        "DELETEGRADING",
        "AECCDELETEGRADING",
        "AECCDELETEGRADINGS",
        "EDITGRADING",
        "AECCEDITGRADING",
        "GRADINGEDITOR",
        "AECCGRADINGEDITOR",
        "GRADINGPROPERTIES",
        "AECCGRADINGPROPS",
        "CHANGEGRADINGGROUP",
        "AECCCHANGEGRADINGGROUP",
        "GRADINGELEVEDITOR",
        "AECCGRADINGELEVEDITOR",
        "GRADINGGROUPPROPERTIES",
        "AECCGRADINGGROUPPROPS",
    ],
    start_at
));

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

/// The station along the line nearest plan point `p` and the line's
/// elevation there (`vertices` with their stations).
fn elevation_station_at(vertices: &[(f64, c3d::FeatureLineVertex)], p: [f64; 2]) -> Option<(f64, f64)> {
    let mut best: Option<(f64, f64, f64)> = None;
    for w in vertices.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        let run = b.0 - a.0;
        if run <= 1e-12 {
            continue;
        }
        // The fraction along the segment of the nearest point (arcs by
        // their sweep).
        let f = segment_fraction(&a.1, &b.1, p);
        let q = segment_split(&a.1, &b.1, f).0;
        let d = (q[0] - p[0]).hypot(q[1] - p[1]);
        if best.is_none_or(|x| d < x.0) {
            best = Some((d, a.0 + run * f, a.1.point.z + (b.1.point.z - a.1.point.z) * f));
        }
    }
    best.map(|b| (b.1, b.2))
}

/// The fraction along segment `a`→`b` nearest plan point `p`.
fn segment_fraction(a: &c3d::FeatureLineVertex, b: &c3d::FeatureLineVertex, p: [f64; 2]) -> f64 {
    let (ax, ay, bx, by) = (a.point.x, a.point.y, b.point.x, b.point.y);
    let sweep = 4.0 * a.bulge.atan();
    if sweep.abs() < 1e-12 {
        let (dx, dy) = (bx - ax, by - ay);
        let len = dx * dx + dy * dy;
        return if len < 1e-24 { 0.0 } else { (((p[0] - ax) * dx + (p[1] - ay) * dy) / len).clamp(0.0, 1.0) };
    }
    let (c, _) = arc_centre(a, b);
    let start = (ay - c[1]).atan2(ax - c[0]);
    let mut t = (p[1] - c[1]).atan2(p[0] - c[0]) - start;
    // Turned the way the arc runs, in [0, 2π).
    t = (t * sweep.signum()).rem_euclid(std::f64::consts::TAU);
    let f = t / sweep.abs();
    if f <= 1.0 {
        f
    } else if (f - 1.0) * sweep.abs() < std::f64::consts::TAU - t {
        1.0
    } else {
        0.0
    }
}

/// The centre and radius of the arc on segment `a`→`b`.
fn arc_centre(a: &c3d::FeatureLineVertex, b: &c3d::FeatureLineVertex) -> ([f64; 2], f64) {
    let (dx, dy) = (b.point.x - a.point.x, b.point.y - a.point.y);
    let chord = dx.hypot(dy);
    let sweep = 4.0 * a.bulge.atan();
    let r = chord / (2.0 * (sweep / 2.0).sin());
    let h = r * (sweep / 2.0).cos();
    let (mx, my) = ((a.point.x + b.point.x) / 2.0, (a.point.y + b.point.y) / 2.0);
    // The centre lies left of the chord for a counter-clockwise arc.
    ([mx - dy / chord * h, my + dx / chord * h], r.abs())
}

/// The plan point at fraction `f` along segment `a`→`b` and the bulges of
/// the two segments it splits the segment into.
fn segment_split(a: &c3d::FeatureLineVertex, b: &c3d::FeatureLineVertex, f: f64) -> ([f64; 2], f64, f64) {
    let sweep = 4.0 * a.bulge.atan();
    if sweep.abs() < 1e-12 {
        return ([a.point.x + (b.point.x - a.point.x) * f, a.point.y + (b.point.y - a.point.y) * f], 0.0, 0.0);
    }
    let (c, r) = arc_centre(a, b);
    let t = (a.point.y - c[1]).atan2(a.point.x - c[0]) + sweep * f;
    ([c[0] + r * t.cos(), c[1] + r * t.sin()], (sweep * f / 4.0).tan(), (sweep * (1.0 - f) / 4.0).tan())
}

/// A piece of `link`'s grading from values `a` to `b` (chainage, plan
/// run, rise), in chainage order.
fn ramp(link: &grading::Link, a: [f64; 3], b: [f64; 3]) -> grading::Link {
    let (a, b) = if a[0] <= b[0] { (a, b) } else { (b, a) };
    grading::Link { spec: grading::Spec { target: grading::Target::Ramp(a, b), range: Some((a[0], b[0])), ..link.spec }, ..link.clone() }
}
