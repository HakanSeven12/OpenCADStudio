//! The Grading menu: Create Grading Group, the Grading Creation Tools
//! pallet (with Create Grading, Create Infill and Delete Grading) and the
//! Grading Volume Tools pallet. The gradings themselves are the scene's
//! grading engine's.

use std::collections::HashMap;

use document::classes::civil as c3d;
use document::Handle;
use iced::Task;

use super::surfaces::{arch, arch_entity, layer_colours, new_layer, site_of, surface_name, surface_styles};
use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::command::CadCommand;
use crate::modules::civil::grading_tools::{
    CreateGradingCommand, Criteria, CriteriaTarget, GradingDeleteCommand, GradingInfillCommand, GradingPickCommand, Slope, GRADING_BUTTON, GRADING_CREATE, GRADING_DELETE, GRADING_FEATURE, GRADING_INFILL, GRADING_PICK,
};
use crate::scene::grading;
use crate::ui::dock::PanelId;
use crate::ui::window::grading_dialogs::{
    button_label, menu_items, set_lock, set_param, AutoBalanceWindow, CreateGroupWindow, CriteriaSetWindow, CriteriaWindow, GradingDialogMsg as G, GradingDoc, GradingMenu, GradingTools, GradingWindow, LayerWindow, SelectGroupWindow,
    SelectSurfaceWindow, ToolNames, VolumeTools,
};
use crate::ui::window::parcel_dialogs::Multiline;
use crate::ui::window::surface_dialogs::{template_name, LayerList, NameStep, ObjectLayerStep, Purpose, SurfaceDialogMsg as M, NEXT_COUNTER};

/// What runs once the windows opened for it are done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Then {
    CreateGrading,
    Infill,
    Volume,
}

/// The windows and pallets of the menu and each drawing's pallet state.
#[derive(Debug, Default)]
pub struct GradingDialogs {
    /// The windows shown, the one on top last.
    pub windows: Vec<GradingWindow>,
    pub tools: GradingTools,
    pub volume: VolumeTools,
    docs: HashMap<u64, GradingDoc>,
    then: Option<Then>,
}

/// The grading layer the pallet starts with (measured).
const GRADING_LAYER: &str = "C-TOPO-GRAD";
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
            Some((surface_name(a), e.common().handle.value(), String::new()))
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

/// The drawing's grading style named `name`, else its first one.
fn grading_style(doc: &document::Document, name: &str) -> String {
    let styles: Vec<String> = doc
        .objects
        .values()
        .filter_map(arch)
        .filter(|a| a.dxf_name == "AECC_GRADING_STYLE")
        .filter_map(|a| a.decode().strings.into_iter().next().filter(|s| !s.is_empty()))
        .collect();
    styles.iter().find(|s| *s == name).or(styles.first()).cloned().unwrap_or_default()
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

/// A drawing's pallet state before its first use: the group made last,
/// no target surface, the measured layer and the first criteria.
fn fresh_doc(doc: &document::Document) -> GradingDoc {
    GradingDoc {
        group: groups(doc).into_iter().map(|g| g.1).max(),
        surface: None,
        layer: GRADING_LAYER.into(),
        sets: criteria_sets(doc),
        set: 0,
        criteria: 0,
        expanded: false,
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
        self.active_modal = Some(ModalKind::Grading);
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
            _ => {}
        }
        d.windows.pop();
        if d.windows.is_empty() {
            d.then = None;
        }
        !d.windows.is_empty()
    }

    /// OK of the window on top: it closes; the one under it shows, or what
    /// waited for the windows runs.
    fn grading_pop(&mut self) {
        self.dialogs.grading_dialogs.windows.pop();
        self.reset_modal_geometry();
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
            None => {}
        }
    }

    /// A group's Create Surface closed (made or not): the windows under it
    /// show again, or what waited for the group runs.
    pub(in crate::app) fn grading_resume(&mut self) {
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
        let group = match c3d::create::add_grading_group_named(doc, &name) {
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
        self.grading_doc().group = Some(group.value());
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
        tools.menu = None;
        let expanded = self.grading_doc().expanded;
        let id = PanelId::GradingTools;
        let h = if expanded { 470.0 } else { 110.0 };
        if !self.dock_ui.dock.is_placed(id) {
            self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(id, 24.0, 24.0, 760.0, h));
        } else if let Some(f) = self.dock_ui.dock.float_rect(id) {
            self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(id, f.x, f.y, f.w, h));
        }
        self.dock_ui.dock.raise_float(id);
        self.dock_reveal(id);
    }

    pub(in crate::app) fn close_grading_tools(&mut self) -> Task<Message> {
        self.dialogs.grading_dialogs.tools.open = false;
        self.dialogs.grading_dialogs.tools.menu = None;
        self.dock_set_open(PanelId::GradingTools, false)
    }

    /// Grading Volume Tools: the group's volumes; without a current group
    /// Select Grading Group first.
    pub(in crate::app) fn open_grading_volume_tools(&mut self) {
        if self.grading_group().is_none() {
            self.dialogs.grading_dialogs.then = Some(Then::Volume);
            return self.open_select_grading_group();
        }
        let step = self.length_text(1.0);
        let v = &mut self.dialogs.grading_dialogs.volume;
        v.open = true;
        if v.step.is_empty() {
            v.step = step;
        }
        let expanded = v.expanded;
        let id = PanelId::GradingVolumeTools;
        let h = if expanded { 330.0 } else { 100.0 };
        if !self.dock_ui.dock.is_placed(id) {
            self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(id, 24.0, 150.0, 560.0, h));
        } else if let Some(f) = self.dock_ui.dock.float_rect(id) {
            self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(id, f.x, f.y, f.w, h));
        }
        self.dock_ui.dock.raise_float(id);
        self.dock_reveal(id);
        self.grading_history(String::new());
    }

    /// The group's cut, fill and net against its volume base surface (else
    /// the target surface), as a new history row on top.
    fn grading_history(&mut self, description: String) {
        let Some(group) = self.grading_group() else { return };
        let surface = self.grading_surface();
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let base = grading::group_surfaces(doc, Handle::new(group)).1.or(surface.map(Handle::new));
        let Some(base) = base else {
            self.command_line.push_error(&crate::t!("The grading group has no volume base surface; set the target surface."));
            return;
        };
        match grading::volumes(doc, Handle::new(group), base) {
            Ok((cut, fill)) => {
                // Equal at the two places shown is a cut of 0.00.
                let net = match fill - cut >= 0.005 {
                    true => crate::tf!("Fill: {}", volume_text(doc, fill - cut)).into_owned(),
                    false => crate::tf!("Cut: {}", volume_text(doc, (cut - fill).max(0.0))).into_owned(),
                };
                let row = [volume_text(doc, cut), volume_text(doc, fill), net, description];
                self.dialogs.grading_dialogs.volume.history.insert(0, row);
            }
            Err(e) => self.command_line.push_error(&e),
        }
    }

    /// A grading or an infill came or went: the open Volume Tools note it
    /// (measured: a "Grading Group modified" history row).
    fn grading_modified(&mut self) {
        if self.dialogs.grading_dialogs.volume.open {
            self.grading_history(crate::t!("Grading Group modified").into_owned());
        }
    }

    /// Raise (`up`) or Lower by the step.
    fn grading_raise(&mut self, up: bool) {
        if self.dialogs.grading_dialogs.volume.selection {
            return self.command_line.push_error(&crate::tf!("{}: not yet implemented.", crate::t!("Selection")));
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
        let (Some(group), surface) = (self.grading_group(), self.grading_surface()) else { return };
        let group = Handle::new(group);
        let doc = &self.tabs[i].scene.session.document;
        let Some(base) = grading::group_surfaces(doc, group).1.or(surface.map(Handle::new)) else {
            return fail(self, crate::t!("The grading group has no volume base surface; set the target surface.").into_owned());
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
        let i = self.active_tab;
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
        let d = self.grading_doc();
        let c = CreateGradingCommand::new(criteria, d.precision, d.unit);
        self.run_grading_command(i, Box::new(c));
    }

    fn run_grading_command(&mut self, i: usize, c: Box<dyn CadCommand>) {
        self.command_line.push_info(&c.prompt());
        self.command_line.set_step_options(c.options());
        self.tabs[i].active_cmd = Some(c);
    }

    /// The feature picked: a feature line goes on to the side.
    fn grading_feature(&mut self, args: &str) {
        let i = self.active_tab;
        let Some(criteria) = self.grading_doc().current().cloned() else { return };
        let d = self.grading_doc();
        let c = CreateGradingCommand::new(criteria, d.precision, d.unit);
        let doc = &self.tabs[i].scene.session.document;
        let picked = match args.trim().strip_prefix('@') {
            // A typed point: the feature line within a pick box of it.
            Some(typed) => crate::entities::coord_parse::parse_coord(typed).and_then(|(p, _)| {
                let tolerance = self.tabs[i].scene.world_per_pixel().map_or(0.0, |w| w as f64) * 5.0;
                grading::footprint_at(doc, [p.x, p.y], tolerance.max(1e-6))
            }),
            None => u64::from_str_radix(args.trim(), 16).ok().map(Handle::new),
        };
        match picked.filter(|h| doc.get_entity(*h).is_some_and(grading::is_footprint)) {
            Some(h) => self.run_grading_command(i, Box::new(c.with_footprint(h.value()))),
            None => {
                self.command_line.push_error(&crate::t!("*Invalid selection*"));
                self.command_line.push_output(&crate::t!("Expects a point or Last/FIlter"));
                self.run_grading_command(i, Box::new(c));
            }
        }
    }

    /// Every answer given: the grading, then "Select the feature:" again.
    fn grading_create(&mut self, args: &str) {
        let i = self.active_tab;
        let Some(criteria) = self.grading_doc().current().cloned() else { return };
        let (Some(group), surface) = (self.grading_group(), self.grading_surface()) else { return };
        let layer = self.grading_doc().layer.clone();
        let parts: Vec<&str> = args.split_whitespace().collect();
        let num = |k: usize| parts.get(k).and_then(|v| v.parse::<f64>().ok());
        let (Some(footprint), Some(sx), Some(sy), Some(value), Some(cut), Some(fill), Some(slope)) =
            (parts.first().and_then(|h| u64::from_str_radix(h, 16).ok()).map(Handle::new), num(1), num(2), num(3), num(4), num(5), num(6))
        else {
            return;
        };
        if parts.get(7) == Some(&"M") {
            self.command_line.push_output(&crate::tf!("Grading Criteria:  {}", criteria.name));
        }
        let doc = &self.tabs[i].scene.session.document;
        let range = match parts.get(8).copied() {
            Some("P") => match (num(9), num(10), num(11), num(12)) {
                (Some(x0), Some(y0), Some(x1), Some(y1)) => grading::chainage_of(doc, footprint, [x0, y0]).zip(grading::chainage_of(doc, footprint, [x1, y1])).map(|(a, b)| (a.min(b), a.max(b))),
                _ => None,
            },
            Some("L") => match (num(9), num(10), num(11)) {
                (Some(x0), Some(y0), Some(l)) => grading::chainage_of(doc, footprint, [x0, y0]).map(|a| (a, a + l)),
                _ => None,
            },
            _ => None,
        };
        let restart = |s: &mut Self, c: Criteria| {
            let d = s.grading_doc();
            let command = CreateGradingCommand::new(c, d.precision, d.unit);
            s.run_grading_command(i, Box::new(command));
        };
        let whole = parts.get(8) == Some(&"W");
        let Some(side) = grading::side_of(doc, footprint, [sx, sy]) else {
            self.command_line.push_error(&crate::t!("The grading side cannot be found."));
            return restart(self, criteria);
        };
        if !whole && range.is_none() {
            self.command_line.push_error(&crate::t!("The points are not on the feature."));
            return restart(self, criteria);
        }
        let target = match criteria.target {
            CriteriaTarget::Surface => grading::Target::Surface(Handle::new(surface.unwrap_or(0))),
            CriteriaTarget::Elevation => grading::Target::Elevation(value),
            CriteriaTarget::RelativeElevation => grading::Target::RelativeElevation(value),
            CriteriaTarget::Distance => grading::Target::Distance(value),
        };
        let spec = grading::Spec { target, cut_grade: 1.0 / cut, fill_grade: 1.0 / fill, grade: 1.0 / slope, side, range };
        let link = grading::Link { footprint, group: Handle::new(group), criteria: criteria.name.clone(), spec };
        self.push_undo_snapshot(i, "CREATEGRADING");
        if !self.ensure_layer(i, &layer) {
            self.discard_last_undo_entry(i);
            self.command_line.push_error(&crate::t!("The layer cannot be made."));
            return restart(self, criteria);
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
        // The entered values stay with this grading; the criteria keeps its own.
        let Some(criteria) = self.grading_doc().current().cloned() else { return };
        restart(self, criteria);
    }

    /// CREATEGRADINGINFILL: needs a group (Create Grading Group first).
    pub(in crate::app) fn start_grading_infill(&mut self) {
        if self.grading_group().is_none() {
            self.dialogs.grading_dialogs.then = Some(Then::Infill);
            return self.open_create_grading_group();
        }
        let i = self.active_tab;
        self.run_grading_command(i, Box::new(GradingInfillCommand));
    }

    /// An infill's point: an infill, the prompt again; outside a closed
    /// area the command ends without a message (measured).
    fn grading_infill(&mut self, args: &str) {
        let i = self.active_tab;
        let Some(group) = self.grading_group() else { return };
        let layer = self.grading_doc().layer.clone();
        let mut xy = args.split_whitespace().filter_map(|v| v.parse::<f64>().ok());
        let (Some(x), Some(y)) = (xy.next(), xy.next()) else { return };
        self.push_undo_snapshot(i, "CREATEGRADINGINFILL");
        if !self.ensure_layer(i, &layer) {
            self.discard_last_undo_entry(i);
            return self.command_line.push_error(&crate::t!("The layer cannot be made."));
        }
        let doc = &mut self.tabs[i].scene.session.document;
        match grading::add_infill(doc, Handle::new(group), [x, y], &layer) {
            Ok(Some(_)) => {
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                self.grading_modified();
                self.run_grading_command(i, Box::new(GradingInfillCommand));
            }
            Ok(None) => self.discard_last_undo_entry(i),
            Err(e) => {
                self.discard_last_undo_entry(i);
                self.command_line.push_error(&e);
            }
        }
    }

    /// Delete Grading: "Select a point in the grading or [Site]:".
    pub(in crate::app) fn start_grading_delete(&mut self) {
        let i = self.active_tab;
        self.run_grading_command(i, Box::new(GradingDeleteCommand));
    }

    fn grading_delete(&mut self, args: &str) {
        let i = self.active_tab;
        let mut xy = args.split_whitespace().filter_map(|v| v.parse::<f64>().ok());
        let (Some(x), Some(y)) = (xy.next(), xy.next()) else { return };
        // The pick's reach: a share of the view's height, as the cloud pick.
        let reach = self.tabs[i].scene.view_state.camera.borrow().ortho_size() as f64 * 2.0 * 0.01;
        let doc = &self.tabs[i].scene.session.document;
        match member_at(doc, [x, y], reach) {
            Some(member) => {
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
            }
            None => self.command_line.push_error(&crate::t!("No grading there.")),
        }
        self.run_grading_command(i, Box::new(GradingDeleteCommand));
    }

    /// A window's pick in the drawing (`what` and the handle; none: back
    /// unchanged).
    fn grading_pick(&mut self, args: &str) {
        let mut parts = args.split_whitespace();
        let what = parts.next().unwrap_or_default().to_string();
        let picked = parts.next().and_then(|h| u64::from_str_radix(h, 16).ok());
        let i = self.active_tab;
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
        self.dialogs.grading_dialogs.tools.menu = None;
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
            // `CRITERIA=<name>`: the criteria list's choice.
            _ if id.starts_with("CRITERIA=") => return self.on_grading_dialog(G::PickCriteria(id["CRITERIA=".len()..].into())),
            "CREATE" => self.start_create_grading(),
            "INFILL" => self.start_grading_infill(),
            "DELETE" => self.start_grading_delete(),
            "VOLUME" => self.open_grading_volume_tools(),
            "DETACHED" => self.start_detached_grading_surface(),
            "EXPAND" => {
                let d = self.grading_doc();
                d.expanded = !d.expanded;
                let expanded = d.expanded;
                let id = PanelId::GradingTools;
                if let Some(f) = self.dock_ui.dock.float_rect(id) {
                    self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(id, f.x, f.y, f.w, if expanded { 470.0 } else { 110.0 }));
                }
            }
            "VEXPAND" => {
                let v = &mut self.dialogs.grading_dialogs.volume;
                v.expanded = !v.expanded;
                let expanded = v.expanded;
                let id = PanelId::GradingVolumeTools;
                if let Some(f) = self.dock_ui.dock.float_rect(id) {
                    self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(id, f.x, f.y, f.w, if expanded { 330.0 } else { 100.0 }));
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
            // Copy Create Grading, Create Transition, Edit Grading, Change
            // Grading Group, the editors and the properties.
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
                _ => {}
            }
        }
        let top = d.windows.last_mut();
        match message {
            G::Button(id) => return self.grading_button(id),
            G::Menu(menu) => {
                let tools = &mut self.dialogs.grading_dialogs.tools;
                tools.menu = (tools.menu != Some(menu)).then_some(menu);
            }
            G::MenuPick(menu, k) => {
                let tools = &mut self.dialogs.grading_dialogs.tools;
                match menu {
                    GradingMenu::Create => tools.create = k,
                    GradingMenu::Edit => tools.edit = k,
                    GradingMenu::More => tools.more = k,
                    GradingMenu::Criteria => {}
                }
                if let Some((id, _)) = menu_items(menu).get(k) {
                    return self.grading_button(id);
                }
            }
            G::PickCriteria(name) => {
                let d = self.grading_doc();
                if let Some(k) = d.sets.get(d.set).and_then(|s| s.1.iter().position(|c| c.name == name)) {
                    d.criteria = k;
                    d.edits.clear();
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
                        self.write_criteria(&edited);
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
            G::Name(s) => {
                if let Some(GradingWindow::CreateGroup(w)) = top {
                    w.name = s;
                }
            }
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
            G::DescriptionText(s) => {
                if let Some(GradingWindow::CreateGroup(w)) = top {
                    w.description = Multiline::new(&s);
                }
            }
            G::AutoSurface(on) => {
                if let Some(GradingWindow::CreateGroup(w)) = top {
                    w.auto_surface = on;
                }
            }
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
            G::Spacing(s) => {
                if let Some(GradingWindow::CreateGroup(w)) = top {
                    w.spacing = s;
                }
            }
            G::Angle(s) => {
                if let Some(GradingWindow::CreateGroup(w)) = top {
                    w.angle = s;
                }
            }
            G::BaseOn(on) => {
                if let Some(GradingWindow::CreateGroup(w)) = top {
                    w.base_on = on;
                }
            }
            G::Base(s) => {
                if let Some(GradingWindow::CreateGroup(w)) = top {
                    w.base = w.surfaces.iter().position(|x| x.0 == s).unwrap_or(w.base);
                }
            }
            G::Site(s) => {
                if let Some(GradingWindow::SelectGroup(w)) = top {
                    w.site = w.sites.iter().position(|x| x.0 == s).unwrap_or(w.site);
                    w.group = 0;
                }
            }
            G::Group(s) => {
                if let Some(GradingWindow::SelectGroup(w)) = top {
                    w.group = w.sites.get(w.site).and_then(|x| x.1.iter().position(|y| y.0 == s)).unwrap_or(w.group);
                }
            }
            G::PickSite => self.grading_pick_start("site"),
            G::PickGroup => self.grading_pick_start("group"),
            G::CreateGroup => self.open_create_grading_group(),
            G::Surface(s) => {
                if let Some(GradingWindow::SelectSurface(w)) = top {
                    w.surface = w.surfaces.iter().position(|x| x.0 == s).unwrap_or(w.surface);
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
            G::Set(s) => {
                if let Some(GradingWindow::CriteriaSet(w)) = top {
                    w.set = w.sets.iter().position(|x| *x == s).unwrap_or(w.set);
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
                    "layer" => "New gradings and infills are drawn on this layer; it is made when missing.",
                    "set" => "The criteria list of the pallet shows the criteria of the set picked.",
                    "criteria" => "A locked value is used as it is; the others are asked while grading.",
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
                self.grading_doc().group = Some(group);
                self.grading_pop();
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
            GradingWindow::CriteriaSet(w) => {
                let d = self.grading_doc();
                if d.set != w.set {
                    d.set = w.set.min(d.sets.len().saturating_sub(1));
                    d.criteria = 0;
                    d.edits.clear();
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
                    self.write_criteria(&c);
                }
                self.grading_pop();
            }
            GradingWindow::AutoBalance(_) => self.grading_balance(),
        }
    }

    /// A criteria of the drawing: its values written to its record (its
    /// locks and formats are not: the codec keeps no writer for them).
    fn write_criteria(&mut self, c: &Criteria) {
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
        self.push_undo_snapshot(i, "GRADINGTOOLS");
        match c3d::create::set_grading_criteria_values(&mut self.tabs[i].scene.session.document, Handle::new(record), &values) {
            Ok(()) => self.tabs[i].dirty = true,
            Err(e) => {
                self.discard_last_undo_entry(i);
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

    /// The Grading Creation Tools pallet of the drawing `tab`.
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
        let names = ToolNames {
            group: group_name(doc, state.and_then(|s| s.group)),
            surface: surface_text(doc, state.and_then(|s| s.surface)),
            style: grading_style(doc, "Residential Grading Display"),
            cut_style: grading_style(doc, "Cut Slope Display"),
            fill_style: grading_style(doc, "Fill Slope Display"),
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
            (GradingWindow::CreateGroup(_), "auto_surface") => m(G::AutoSurface(on)),
            (GradingWindow::CreateGroup(_), "use_group_name") => m(G::UseGroupName(on)),
            (GradingWindow::CreateGroup(_), "style") => m(G::Style(value.into())),
            (GradingWindow::CreateGroup(_), "spacing") => m(G::Spacing(value.into())),
            (GradingWindow::CreateGroup(_), "angle") => m(G::Angle(value.into())),
            (GradingWindow::CreateGroup(_), "base_surface") => m(G::BaseOn(on)),
            (GradingWindow::CreateGroup(_), "base") => m(G::Base(value.into())),
            (GradingWindow::SelectGroup(_), "site") => m(G::Site(value.into())),
            (GradingWindow::SelectGroup(_), "group") => m(G::Group(value.into())),
            (GradingWindow::SelectGroup(_), "create_group") => m(G::CreateGroup),
            (GradingWindow::SelectSurface(_), "surface") => m(G::Surface(value.into())),
            (GradingWindow::Layer(_), "layer") => m(G::Layer(value.into())),
            (GradingWindow::Layer(_), "layer_open") => m(G::OpenLayer),
            (GradingWindow::CriteriaSet(_), "set") => m(G::Set(value.into())),
            (GradingWindow::Criteria(_), "name") => m(G::CriteriaName(value.into())),
            (GradingWindow::Criteria(_), "description") => m(G::CriteriaDescription(value.into())),
            (GradingWindow::AutoBalance(_), "required") => m(G::Required(value.into())),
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

fn start_delete(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.start_grading_delete();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["DELETEGRADING", "AECCDELETEGRADING"], start_delete));

/// The command-line hand-backs: `prefix args`.
fn hand_back(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let i = app.active_tab;
    app.tabs[i].active_cmd = None;
    let (prefix, args) = command_text.split_once(' ').unwrap_or((command_text, ""));
    let task = match prefix {
        GRADING_FEATURE => {
            app.grading_feature(args);
            Task::none()
        }
        GRADING_CREATE => {
            app.grading_create(args);
            Task::none()
        }
        GRADING_INFILL => {
            app.grading_infill(args);
            Task::none()
        }
        GRADING_DELETE => {
            app.grading_delete(args);
            Task::none()
        }
        GRADING_PICK => {
            app.grading_pick(args);
            Task::none()
        }
        _ => app.grading_button(args.trim()),
    };
    Some(task.chain(app.finish_dispatch(command_text)))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: GRADING_FEATURE, start: hand_back });
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: GRADING_CREATE, start: hand_back });
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: GRADING_INFILL, start: hand_back });
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: GRADING_DELETE, start: hand_back });
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: GRADING_PICK, start: hand_back });
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: GRADING_BUTTON, start: hand_back });
