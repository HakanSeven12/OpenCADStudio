//! The Surfaces menu's windows: Create Surface, Create Surface from Grading
//! (Select Grading Group, then Create Surface) and Create Surface from
//! Corridor (Create Corridor Surfaces).

pub(super) use ocs_model::entities::civil::civil_data as arch_entity;
use document::classes::aec::civil as c3d;
use document::objects::ObjectType;
use document::Handle;
use iced::Task;

use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::scene::ChangeKind;
use crate::ui::window::surface_dialogs::{
    object_layer, template_name, CloudArea, CloudFilter, CloudRow, CloudSelection, CorridorSurfacesWindow, LayerRow, CreateSurfaceWindow, CropSurfaceWindow, CropTarget, GradingGroupWindow, LayerList, Modifier, NameStep,
    ObjectLayerStep, Purpose, SurfaceDialogMsg as M, SurfaceKind, NEXT_COUNTER,
};
use crate::ui::messages::TabMsg;

/// The windows the menu opens.
#[derive(Debug, Default)]
pub struct SurfaceDialogs {
    pub create: Option<CreateSurfaceWindow>,
    pub grading: Option<GradingGroupWindow>,
    pub corridor: Option<CorridorSurfacesWindow>,
    pub crop: Option<CropSurfaceWindow>,
    /// The cropped surface waiting for its drawing to open.
    crop_pending: Option<CropPending>,
}

/// A cropped surface waiting for the drawing it goes to: a new drawing
/// (from `template` when given) or the existing drawing at `path`.
#[derive(Debug)]
struct CropPending {
    definitions: Vec<c3d::TinDefinition>,
    name: String,
    description: String,
    style: String,
    layer: String,
    template: String,
    path: Option<std::path::PathBuf>,
}

/// A drawing's surface styles (by name), the style a cropped surface takes
/// by default and its layers.
fn crop_lists(doc: &document::Document) -> (Vec<String>, String, Vec<LayerRow>) {
    let styles = surface_styles(doc);
    // Measured: the style the surface style collection marks (its last soft
    // pointer to a style; "Slope Banding (2D)" in one drawing, "Contours 5m
    // and 25m (Background)" in the metric template), not the command's.
    let is_style = |h: u64| styles.iter().any(|s| s.1 == h);
    let default = doc
        .objects
        .values()
        .filter_map(arch)
        .find(|a| a.dxf_name == "AECC_SURFACE_STYLE" && doc.objects.get(&a.owner).and_then(arch).is_none_or(|o| o.dxf_name != "AECC_SURFACE_STYLE"))
        .and_then(|c| c.typed_handles().iter().rev().find(|r| r.1 == 4 && is_style(r.0)).map(|r| r.0))
        .or_else(|| c3d::default_surface_style(doc).map(|h| h.value()))
        .and_then(|h| styles.iter().find(|s| s.1 == h))
        .map(|s| s.0.clone())
        .unwrap_or_default();
    (styles.into_iter().map(|s| s.0).collect(), default, layer_colours(doc))
}

/// The new layer typed in Layer Selection: added to the list and picked
/// (an existing name is picked instead).
pub(super) fn new_layer(list: &mut LayerList) {
    let name = list.new_name.trim().to_string();
    let bad = name.is_empty() || name.contains(['<', '>', '/', '\\', '"',':', ';', '?', '*', '|', ',', '=', '`']);
    if bad {
        return;
    }
    match list.layers.iter().position(|l| l.0.eq_ignore_ascii_case(&name)) {
        Some(k) => list.picked = k,
        None => {
            list.layers.push((name, iced::Color::WHITE, new_layer_columns()));
            list.picked = list.layers.len() - 1;
        }
    }
    list.new_name.clear();
}

/// A drawing's layers by name with their colours and the Layer Selection
/// columns (colour, linetype, lineweight, plot style, plot).
pub(super) fn layer_colours(doc: &document::Document) -> Vec<LayerRow> {
    use document::types::{Color, LineWeight};
    let mut layers: Vec<LayerRow> = doc
        .layers
        .iter()
        .map(|l| {
            let [r, g, b, _] = crate::scene::convert::tess_util::aci_to_rgba(&l.color);
            // Measured: index 1-7 by name, others by number; the plot style
            // of a colour-dependent drawing is Color_<index>.
            let colour = match l.color {
                Color::Index(i @ 1..=7) => ["red", "yellow", "green", "cyan", "blue", "magenta", "white"][usize::from(i) - 1].to_string(),
                Color::Index(i) => i.to_string(),
                Color::Rgb { r, g, b } => format!("{r},{g},{b}"),
                _ => "white".to_string(),
            };
            let weight = match l.line_weight {
                LineWeight::Value(v) => format!("{:.2} mm", f64::from(v) / 100.0),
                _ => "Default".to_string(),
            };
            let style = match (&l.plot_style, l.color.index()) {
                (s, _) if !s.is_empty() => s.clone(),
                (_, Some(i)) => format!("Color_{i}"),
                _ => "Color_7".to_string(),
            };
            let plot = if l.is_plottable { "Yes" } else { "No" }.to_string();
            let linetype = if l.line_type.is_empty() { "Continuous".to_string() } else { l.line_type.clone() };
            (l.name.clone(), iced::Color::from_rgb(r, g, b), [colour, linetype, weight, style, plot])
        })
        .collect();
    layers.sort_by_key(|l| l.0.to_lowercase());
    layers
}

/// The columns of a layer made new in Layer Selection.
fn new_layer_columns() -> [String; 5] {
    ["white", "Continuous", "Default", "Color_7", "Yes"].map(String::from)
}

/// The classes of surface entities.
const SURFACE_CLASSES: [&str; 4] = ["AECC_TIN_SURFACE", "AECC_GRID_SURFACE", "AECC_TIN_VOLUME_SURFACE", "AECC_GRID_VOLUME_SURFACE"];

pub(super) fn arch(o: &ObjectType) -> Option<&document::classes::ToolsetObject> {
    match o {
        ObjectType::Civil(a) => Some(a),
        _ => None,
    }
}

/// A surface's name: the reader's, else the first text after the two
/// leading empty ones (the shell of a surface keeps no definitions).
pub(super) fn surface_name(a: &document::classes::ToolsetEntity) -> String {
    a.surface_name().or_else(|| a.decode().strings.get(2).filter(|s| !s.is_empty()).cloned()).unwrap_or_default()
}

/// The drawing's surfaces by name, in drawing order. `pub(crate)` so the
/// create op's duplicate-name check (`plugin::writes`, S05a) uses the same
/// lookup the surface list uses.
pub(crate) fn surfaces(doc: &document::Document) -> Vec<(String, u64)> {
    doc.entities()
        .filter_map(|e| {
            let a = arch_entity(e)?;
            SURFACE_CLASSES.contains(&a.dxf_name.as_str()).then(|| (surface_name(a), e.common().handle.value()))
        })
        .collect()
}

/// The drawing's surface styles by name, sorted.
pub(super) fn surface_styles(doc: &document::Document) -> Vec<(String, u64)> {
    crate::entities::civil::surface_style_choices(doc).into_iter().map(|(name, h)| (name, h.value())).collect()
}

/// A name `base (n)` with the lowest `n` from 1 no surface has (measured:
/// "S1 (1)", then "S1 (2)").
pub(super) fn numbered(base: &str, taken: &[String]) -> String {
    (1..).map(|n| format!("{base} ({n})")).find(|name| !taken.contains(name)).unwrap_or_default()
}

/// The site a grading group grades on: its first reference, a site itself
/// or a parcel of one; "Site" when the group keeps none.
pub(super) fn site_of(doc: &document::Document, parcel: Option<u64>) -> Option<String> {
    let record = |h: u64| doc.get_entity(Handle::new(h)).and_then(arch_entity).filter(|a| a.dxf_name == "AECC_PARCEL");
    parcel.and_then(record).and_then(|p| match p.parcel_site() {
        Some(site) => record(site),
        None => Some(p),
    }).map(site_name)
}

fn site_name(a: &document::classes::ToolsetEntity) -> String {
    // The record's strings start with its implementation class name.
    a.decode().strings.into_iter().find(|t| !t.is_empty() && !t.starts_with("AeccImp")).unwrap_or_else(|| "Site".into())
}

impl OpenCADStudio {
    /// CREATESURFACE: the Create Surface window with the measured defaults.
    pub(in crate::app) fn open_create_surface(&mut self, purpose: Purpose) {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let mut styles = surface_styles(doc);
        // A drawing without surface styles gets the standard one with its
        // first surface (handle 0 here).
        if styles.is_empty() {
            styles.push(("Standard".into(), 0));
        }
        // Measured: the command's own settings give the style (Create
        // Surface's, or Create Grading Group's for a grading's surface).
        let command = match purpose {
            Purpose::Create | Purpose::PointCloud => "AeccCreateSurface",
            Purpose::Detach(_) | Purpose::Grading(..) => "AeccCreateGradingGroup",
        };
        let default = c3d::command_surface_style(doc, command).or_else(|| c3d::default_surface_style(doc)).map(|h| h.value());
        let style = default.and_then(|d| styles.iter().position(|s| s.1 == d)).unwrap_or(0);
        let mut materials: Vec<(String, Option<u64>)> = vec![("ByLayer".into(), None), ("ByBlock".into(), None), ("Global".into(), None)];
        materials.extend(doc.objects.iter().filter_map(|(h, o)| match o {
            ObjectType::Material(m) if !["ByLayer", "ByBlock", "Global"].iter().any(|n| n.eq_ignore_ascii_case(&m.name)) => Some((m.name.clone(), Some(h.value()))),
            _ => None,
        }));
        let kinds = match purpose {
            Purpose::Create => SurfaceKind::ALL.to_vec(),
            Purpose::Detach(_) | Purpose::PointCloud | Purpose::Grading(..) => vec![SurfaceKind::Tin],
        };
        // Measured: the point cloud surface starts with no description and
        // ByBlock render material.
        let cloud = purpose == Purpose::PointCloud;
        self.dialogs.surface_dialogs.create = Some(CreateSurfaceWindow {
            purpose,
            kind: SurfaceKind::Tin,
            kinds,
            layer: surface_layer(&self.tabs[self.active_tab].scene.session.document, SurfaceKind::Tin),
            modifier: Modifier::None,
            modifier_value: String::new(),
            layer_set: false,
            name: format!("Surface{NEXT_COUNTER}"),
            number_style: 0,
            start: 1,
            increment: 1,
            description: if cloud { String::new() } else { "Description".into() },
            styles,
            style,
            materials,
            material: usize::from(cloud),
            grid_x: "25.000".into(),
            grid_y: "25.000".into(),
            orientation: "0.0000".into(),
            surfaces: surfaces(doc),
            base: None,
            comparison: None,
            cut: "1.000".into(),
            fill: "1.000".into(),
            layer_step: None,
            name_step: None,
            cloud: CloudSelection::default(),
            filter: CloudFilter::None,
            error: None,
        });
        self.active_modal = Some(ModalKind::CreateSurface);
    }

    /// CREATESURFACEFROMPOINTCLOUD: a cloud or an area picked on the
    /// command line, then the window over the points it holds.
    pub(in crate::app) fn start_cloud_surface(&mut self) {
        self.start_cloud_pick(None);
    }

    /// The point cloud list's pick in the drawing.
    pub(in crate::app) fn start_cloud_list_pick(&mut self) {
        self.start_cloud_pick_with(None, true);
    }

    /// The cloud or area pick: the command's own (`None`), or one adding to
    /// the open window's selections (`Some(true)` a cloud, `Some(false)` an
    /// area).
    fn start_cloud_pick(&mut self, adding: Option<bool>) {
        self.start_cloud_pick_with(adding, false);
    }

    fn start_cloud_pick_with(&mut self, adding: Option<bool>, for_list: bool) {
        let i = self.active_tab;
        // A pick near a cloud's point extents takes it. Measured: the
        // reach is a share of the view's height (0.0108 at a height of 1.1,
        // 0.0216 at 2.2), whatever the window's pixels.
        let height = self.tabs[i].scene.view_state.camera.borrow().ortho_size() as f64 * 2.0;
        let m = height * 0.0108 / 1.1;
        let hidden = self.tabs[i].scene.hidden_clouds();
        let clouds: Vec<(Handle, [f64; 4])> = cloud_points(&self.tabs[i].scene.session.document)
            .into_iter()
            .filter(|c| !c.2.is_empty() && !hidden.contains(&c.0))
            .map(|(h, _, p, _, _)| (h, p.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, q| [b[0].min(q[0] - m), b[1].min(q[1] - m), b[2].max(q[0] + m), b[3].max(q[1] + m)])))
            .collect();
        let c = match adding {
            _ if for_list => crate::modules::civil::cloud_pick::PointCloudAreaCommand::for_list(clouds),
            None => crate::modules::civil::cloud_pick::PointCloudAreaCommand::new(clouds),
            Some(cloud) => crate::modules::civil::cloud_pick::PointCloudAreaCommand::adding(clouds, cloud),
        };
        self.command_line.push_info(&crate::command::CadCommand::prompt(&c));
        self.tabs[i].active_cmd = Some(Box::new(c));
    }

    /// The pick handed back (`cloud <hex>` or `<kind> x y …`, after `add`
    /// for the open window): the window opens over the points of that
    /// cloud, or of every cloud in the area, or takes them as a new row.
    /// `back` (`back cancel`) returns to the window unchanged.
    pub(in crate::app) fn cloud_area_picked(&mut self, args: &str) {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        let mut parts = args.split_whitespace().peekable();
        let adding = parts.peek() == Some(&"add");
        if adding {
            parts.next();
        }
        let Some(kind) = parts.next() else { return };
        // The list of the drawing's clouds, the one given (or the first)
        // picked.
        if kind == "list" {
            let picked = parts.next().and_then(|h| u64::from_str_radix(h, 16).ok());
            let doc = &self.tabs[i].scene.session.document;
            let clouds: Vec<(u64, String)> = cloud_points(doc).into_iter().map(|c| (c.0.value(), c.1)).collect();
            self.surface_list = Some(crate::ui::window::surface_list::SurfaceList {
                picked: picked.and_then(|h| clouds.iter().position(|c| c.0 == h)).unwrap_or(0),
                names: clouds.iter().map(|c| c.1.clone()).collect(),
                clouds: Some(clouds.iter().map(|c| c.0).collect()),
                list_keys: Default::default(),
            });
            self.active_modal = Some(ModalKind::SurfaceList);
            return;
        }
        if kind == "back" {
            if parts.next() == Some("cancel") {
                self.command_line.push_info("*Cancel*");
            }
            self.active_modal = Some(ModalKind::CreateSurface);
            return;
        }
        let rest: Vec<&str> = parts.collect();
        let doc = &self.tabs[i].scene.session.document;
        // An area takes the clouds the user sees in it; a cloud picked by
        // itself or from the list is meant, wherever it shows.
        let hidden = if kind == "cloud" { Default::default() } else { self.tabs[i].scene.hidden_clouds() };
        let clouds = cloud_points(doc).into_iter().filter(|cloud| !hidden.contains(&cloud.0));
        // Every point keeps its octree node (numbered across the clouds)
        // and its rank in it.
        let (mut nodes, mut ranked) = (Vec::new(), Vec::new());
        for c in clouds {
            let base = nodes.len() as u32;
            let mut ranks = vec![(0u32, 0u32); c.2.len()];
            for (k, n) in c.3.iter().enumerate() {
                for (rank, i) in n.range.clone().enumerate() {
                    if let Some(r) = ranks.get_mut(i) {
                        *r = (base + k as u32, rank as u32);
                    }
                }
            }
            nodes.extend(c.3);
            ranked.push((c.0, c.1, c.2, ranks, c.4));
        }
        let nodes = std::sync::Arc::new(nodes);
        let mut taken: Vec<Handle> = Vec::new();
        let row = match kind {
            "cloud" => {
                let h = rest.first().and_then(|h| u64::from_str_radix(h, 16).ok()).unwrap_or(0);
                taken.push(Handle::new(h));
                ranked.into_iter().find(|c| c.0.value() == h).map(|c| CloudRow::new(CloudArea::Cloud, c.1, c.2, c.3, nodes.clone()).with_classes(c.4.map(|c| c.to_vec())))
            }
            _ => {
                let v: Vec<f64> = rest.iter().filter_map(|v| v.parse().ok()).collect();
                let area: Vec<[f64; 2]> = v.as_chunks::<2>().0.iter().map(|p| [p[0], p[1]]).collect();
                (area.len() >= 3).then(|| {
                    // A point of a cloud without classes has none: the row
                    // then has no classes at all.
                    let all_classed = ranked.iter().all(|c| c.4.is_some());
                    let (mut points, mut ranks, mut classes) = (Vec::new(), Vec::new(), Vec::new());
                    for c in ranked {
                        for (k, (p, r)) in c.2.into_iter().zip(c.3).enumerate() {
                            if crate::modules::civil::surface_pick::inside(&area, [p[0], p[1]]) {
                                points.push(p);
                                ranks.push(r);
                                classes.push(c.4.as_ref().map_or(0, |c| c[k]));
                                if taken.last() != Some(&c.0) {
                                    taken.push(c.0);
                                }
                            }
                        }
                    }
                    let kind = match kind {
                        "Window" => CloudArea::Window,
                        "Polygon" => CloudArea::Polygon,
                        _ => CloudArea::Polyline,
                    };
                    CloudRow::new(kind, String::new(), points, ranks, nodes.clone()).with_classes(all_classed.then_some(classes))
                })
            }
        };
        let Some(row) = row else {
            if adding {
                self.active_modal = Some(ModalKind::CreateSurface);
            }
            return;
        };
        if !adding {
            self.open_create_surface(Purpose::PointCloud);
        }
        self.warn_of_floating_clouds(i, &taken);
        if let Some(w) = self.dialogs.surface_dialogs.create.as_mut() {
            let mut row = row;
            row.set_ground_only(w.filter == CloudFilter::Ground);
            w.cloud.rows.push(row);
        }
        self.active_modal = Some(ModalKind::CreateSurface);
    }

    /// CREATEDETACHEDGRADINGSURF: Select Grading Group over the drawing's
    /// groups by site.
    pub(in crate::app) fn start_detached_grading_surface(&mut self) {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        // Measured: every site of the drawing, by name; a group outside any
        // site is not offered.
        let mut first_site: Option<String> = None;
        let mut sites: Vec<(String, Vec<(String, u64)>)> = doc
            .entities()
            .filter_map(arch_entity)
            .filter(|a| a.dxf_name == "AECC_PARCEL" && a.parcel_site().is_none())
            .map(|a| (site_name(a), Vec::new()))
            .collect();
        sites.sort_by_key(|s| s.0.to_lowercase());
        sites.dedup_by(|a, b| a.0 == b.0);
        // The groups in the order the group trees list their members
        // (measured).
        let members: Vec<u64> = doc
            .objects
            .values()
            .filter_map(|o| match arch(o).and_then(|a| a.grading_group()) {
                Some(c3d::GradingGroupRecord::Tree(t)) => Some(t.members),
                _ => None,
            })
            .flatten()
            .collect();
        // Then the groups no tree lists (made here); a group graded from no
        // parcel goes under the drawing's first site.
        let mut members = members;
        let listed = members.clone();
        let mut rest: Vec<u64> = doc.objects.iter().filter(|(h, o)| !listed.contains(&h.value()) && matches!(arch(o).and_then(|a| a.grading_group()), Some(c3d::GradingGroupRecord::Group(_)))).map(|(h, _)| h.value()).collect();
        rest.sort_unstable();
        members.extend(rest);
        let first = sites.first().map(|s| s.0.clone());
        for h in members {
            let Some(c3d::GradingGroupRecord::Group(g)) = doc.objects.get(&Handle::new(h)).and_then(arch).and_then(|a| a.grading_group()) else { continue };
            let Some(site) = site_of(doc, g.parcel).or_else(|| g.parcel.is_none().then(|| first.clone()).flatten()) else { continue };
            first_site.get_or_insert_with(|| site.clone());
            match sites.iter_mut().find(|s| s.0 == site) {
                Some(s) => s.1.push((g.name.clone(), h)),
                None => sites.push((site, vec![(g.name.clone(), h)])),
            }
        }
        if sites.iter().all(|s| s.1.is_empty()) {
            self.command_line.push_error(&crate::t!("There are no grading groups in the current drawing."));
            return;
        }
        // Measured: the site of the first group listed is picked, not the
        // first site by name.
        let site = first_site.and_then(|f| sites.iter().position(|s| s.0 == f)).unwrap_or(0);
        self.dialogs.surface_dialogs.grading = Some(GradingGroupWindow { sites, site, group: 0, description: String::new(), error: None });
        self.active_modal = Some(ModalKind::GradingGroupSelect);
    }

    /// CORRIDOREXTRACTSURFACES: the corridor's surfaces, all picked
    /// (measured messages for a drawing without corridors or surfaces).
    pub(in crate::app) fn start_corridor_extract(&mut self) {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let corridors: Vec<Handle> = doc.entities().filter(|e| arch_entity(e).is_some_and(|a| a.dxf_name == "AECC_CORRIDOR")).map(|e| e.common().handle).collect();
        if corridors.is_empty() {
            self.command_line.push_error(&crate::t!("There are no corridors in the current drawing."));
            return;
        }
        let styles = surface_styles(doc);
        // The corridors' surface definitions: style and render material by
        // the TIN surface each builds.
        let defined: Vec<c3d::CorridorSurfaceDefinition> = doc
            .entities()
            .filter_map(|e| arch_entity(e).filter(|a| a.dxf_name == "AECC_CORRIDOR").and_then(|a| a.corridor_definition()))
            .flat_map(|d| d.surfaces)
            .collect();
        let mut rows: Vec<(String, bool, String, String, u64)> = doc
            .entities()
            .filter_map(|e| {
                let a = arch_entity(e).filter(|a| a.dxf_name == "AECC_TIN_SURFACE")?;
                // Measured: the corridor surface's style and render material
                // (its corridor's definition), not the TIN surface's own.
                let def = defined.iter().find(|d| d.surface == e.common().handle.value());
                let made = |defs: Vec<c3d::TinDefinition>| {
                    let source = defs.iter().find(|d| matches!(d.operation, c3d::TinOperation::CorridorSurface(_)))?.sources.first().copied()?;
                    corridors.iter().any(|c| c.value() == source).then_some(())
                };
                if def.is_none() {
                    made(a.tin_definitions()?.0)?;
                }
                let style = def.map(|d| d.style).filter(|h| *h != 0).or_else(|| a.typed_handles().last().map(|r| r.0));
                let style = style.and_then(|s| styles.iter().find(|x| x.1 == s)).map_or_else(String::new, |s| s.0.clone());
                let material = match def.map(|d| d.render_material).filter(|h| *h != 0).and_then(|h| doc.objects.get(&Handle::new(h))) {
                    Some(ObjectType::Material(m)) => m.name.clone(),
                    _ => "ByLayer".to_string(),
                };
                Some((surface_name(a), true, style, material, e.common().handle.value()))
            })
            .collect();
        // Those only a corridor made here defines: no object to copy the
        // style from.
        let plain = c3d::default_surface_style(doc).and_then(|h| styles.iter().find(|s| s.1 == h.value())).map_or_else(String::new, |s| s.0.clone());
        let loose = crate::entities::corridor::unplaced_surfaces(doc).into_iter();
        rows.extend(loose.map(|(name, _)| (name, true, plain.clone(), "ByLayer".to_string(), 0)));
        if rows.is_empty() {
            self.command_line.push_output(&crate::t!("No Corridor Surface exists to create."));
            return;
        }
        let corridor = corridors[0].value();
        let corridor_name = doc
            .get_entity(corridors[0])
            .and_then(arch_entity)
            .and_then(|a| a.corridor_definition().map(|d| d.name).filter(|n| !n.is_empty()).or_else(|| a.decode().strings.into_iter().find(|t| !t.is_empty() && !t.starts_with("AeccImp"))))
            .unwrap_or_default();
        let mut materials: Vec<String> = doc.objects.values().filter_map(|o| match o {
            ObjectType::Material(m) if !["ByBlock", "Global"].iter().any(|n| n.eq_ignore_ascii_case(&m.name)) => Some(m.name.clone()),
            _ => None,
        }).collect();
        materials.sort_by_key(|m| m.to_lowercase());
        if !materials.iter().any(|m| m.eq_ignore_ascii_case("ByLayer")) {
            materials.insert(0, "ByLayer".into());
        }
        let styles = styles.into_iter().map(|s| s.0).collect();
        self.dialogs.surface_dialogs.corridor = Some(CorridorSurfacesWindow { corridor, corridor_name, rows, styles, materials, only_picked: false, search: String::new(), open_list: None });
        self.active_modal = Some(ModalKind::CorridorSurfaces);
    }

    pub(in crate::app) fn on_surface_dialog(&mut self, message: M) -> Task<Message> {
        // The Name Template and Object Layer steps of the Grading menu's
        // windows.
        if self.active_modal == Some(ModalKind::Grading) {
            return self.grading_surface_step(message);
        }
        if let Some(w) = self.dialogs.surface_dialogs.create.as_mut() {
            w.error = None;
        }
        if let Some(w) = self.dialogs.surface_dialogs.grading.as_mut() {
            w.error = None;
        }
        // A pick from one of the corridor window's lists closes it.
        if matches!(message, M::CorridorStyle(..) | M::CorridorMaterial(..) | M::CorridorBulkStyle(_) | M::CorridorBulkMaterial(_)) {
            self.dialogs.surface_dialogs.corridor.iter_mut().for_each(|c| c.open_list = None);
        }
        // Layer Selection opened from Create Cropped Surface.
        if let Some(list) = self.dialogs.surface_dialogs.crop.as_mut().and_then(|c| c.layer_list.as_mut()) {
            match &message {
                M::LayerPick(k) => {
                    list.picked = *k;
                    return Task::none();
                }
                M::LayerNewName(n) => {
                    list.new_name = n.clone();
                    return Task::none();
                }
                M::LayerNew => {
                    new_layer(list);
                    return Task::none();
                }
                M::LayerListOk | M::LayerListCancel => {
                    let ok = matches!(message, M::LayerListOk);
                    if let Some(c) = self.dialogs.surface_dialogs.crop.as_mut() {
                        if let Some(l) = c.layer_list.take().and_then(|l| l.layers.get(l.picked).cloned()).filter(|_| ok) {
                            c.layer = l.0;
                        }
                    }
                    return Task::none();
                }
                _ => {}
            }
        }
        let layer_of = |k: SurfaceKind| surface_layer(&self.tabs[self.active_tab].scene.session.document, k);
        let w = self.dialogs.surface_dialogs.create.as_mut();
        match message {
            M::Kind(k) => {
                if let Some(w) = w {
                    w.kind = k;
                    if !w.layer_set {
                        w.layer = layer_of(k);
                    }
                }
            }
            M::Description(s) => w.into_iter().for_each(|w| w.description = s.clone()),
            M::Style(s) => {
                if let Some(w) = w {
                    w.style = w.styles.iter().position(|x| x.0 == s).unwrap_or(w.style);
                }
            }
            M::Material(s) => {
                if let Some(w) = w {
                    w.material = w.materials.iter().position(|m| crate::t!(m.0.as_str()) == s || m.0 == s).unwrap_or(w.material);
                }
            }
            M::GridX(s) => w.into_iter().for_each(|w| w.grid_x = s.clone()),
            M::GridY(s) => w.into_iter().for_each(|w| w.grid_y = s.clone()),
            M::Orientation(s) => w.into_iter().for_each(|w| w.orientation = s.clone()),
            M::Base(s) => {
                if let Some(w) = w {
                    w.base = w.surfaces.iter().position(|x| x.0 == s);
                }
            }
            M::Comparison(s) => {
                if let Some(w) = w {
                    w.comparison = w.surfaces.iter().position(|x| x.0 == s);
                }
            }
            M::Cut(s) => w.into_iter().for_each(|w| w.cut = s.clone()),
            M::Fill(s) => w.into_iter().for_each(|w| w.fill = s.clone()),
            M::Ok => self.create_surface_ok(),
            M::Filter(f) => {
                if let Some(w) = self.dialogs.surface_dialogs.create.as_mut() {
                    w.filter = f;
                    w.cloud.rows.iter_mut().for_each(|r| r.set_ground_only(f == CloudFilter::Ground));
                }
            }
            M::CloudRowPick(k) => {
                if let Some(w) = w {
                    w.cloud.selected = Some(k);
                }
            }
            M::CloudDistance(k, s) => {
                if let Some(r) = w.and_then(|w| w.cloud.rows.get_mut(k)) {
                    r.set_distance(s);
                }
            }
            M::CloudRemove => {
                if let Some(w) = w {
                    if let Some(k) = w.cloud.selected.take().filter(|k| *k < w.cloud.rows.len()) {
                        w.cloud.rows.remove(k);
                    }
                }
            }
            // The window steps aside while the cloud or the area is picked.
            M::CloudAddCloud => {
                self.active_modal = None;
                self.start_cloud_pick(Some(true));
            }
            M::CloudAddArea => {
                self.active_modal = None;
                self.start_cloud_pick(Some(false));
            }
            message @ (M::OpenLayer | M::LayerModifier(_) | M::LayerValue(_) | M::LayerOk | M::LayerCancel
            | M::OpenLayerList | M::LayerPick(_) | M::LayerNewName(_) | M::LayerNew | M::LayerListOk
            | M::LayerListCancel) => self.edit_surface_object_layer(message),
            message @ (M::OpenName | M::NameText(_) | M::InsertCounter | M::NumberStyle(_)
            | M::NameStart(_) | M::NameIncrement(_) | M::NameOk | M::NameCancel) => self.edit_surface_name_template(message),
            message @ (M::GradingSite(_) | M::GradingGroup(_) | M::GradingDescription(_) | M::GradingOk) => self.edit_detached_grading_surface(message),
            message @ (M::CorridorPick(..) | M::CorridorAll(_) | M::CorridorFilter(_)
            | M::CorridorSearch(_) | M::CorridorBulkStyle(_) | M::CorridorBulkMaterial(_)
            | M::CorridorList(_) | M::CorridorStyle(..) | M::CorridorMaterial(..)) => self.edit_corridor_surfaces(message),
            M::CorridorOk => self.corridor_extract_ok(),
            message @ (M::CropSource(_) | M::CropArea | M::CropTarget(_) | M::CropTemplate(_)
            | M::CropExistingPath(_) | M::CropOpen(_) | M::CropStyle(_) | M::CropLayer(_)
            | M::CropLayerOpen | M::CropLayerSource(_) | M::CropName(_) | M::CropDescription(_)
            | M::CropBrowseNew | M::CropBrowseExisting) => return self.edit_crop_surface(message),
            M::CropOk => return self.crop_surface_ok(),
            M::DemFile(path) => self.dem_surface(&path),
            M::CropIntoNew => self.crop_into_new(),
            M::DismissError => {}
            M::Help(topic) => self.command_line.push_info(
                crate::t!(match topic {
                    "layer" => "The object layer is the base layer with the modifier's value before (prefix) or after (suffix) it; an asterisk stands for the object's name.",
                    "layers" => "Pick the base layer, or type a new layer's name and choose New; the layer is made with the surface.",
                    "name" => "The name template: the Next Counter field takes the lowest number from the starting number, in steps of the increment, that names no surface yet.",
                    "grading" => "The new surface keeps a copy of the grading group's surface; it does not follow later changes to the gradings.",
                    "corridor" => "Each surface picked becomes a static TIN surface named after it, with its style.",
                    _ => "Creates an empty surface; its type sets its layer, the name template its name.",
                })
                .as_ref(),
            ),
        }
        Task::none()
    }

    /// The Object Layer step of Create Surface and its Layer Selection.
    fn edit_surface_object_layer(&mut self, message: M) {
        let i = self.active_tab;
        let w = self.dialogs.surface_dialogs.create.as_mut();
        match message {
            M::OpenLayer => {
                if let Some(w) = w {
                    w.layer_step = Some(ObjectLayerStep { base: w.layer.clone(), modifier: w.modifier, value: w.modifier_value.clone(), list: None });
                }
            }
            M::LayerModifier(m) => {
                if let Some(step) = w.and_then(|w| w.layer_step.as_mut()) {
                    step.modifier = m;
                }
            }
            M::LayerValue(v) => {
                if let Some(step) = w.and_then(|w| w.layer_step.as_mut()) {
                    step.value = v;
                }
            }
            M::LayerOk => {
                if let Some(w) = w {
                    if let Some(step) = w.layer_step.take() {
                        w.layer = step.base;
                        w.modifier = step.modifier;
                        w.modifier_value = step.value;
                        w.layer_set = true;
                    }
                }
            }
            M::LayerCancel => w.into_iter().for_each(|w| w.layer_step = None),
            M::OpenLayerList => {
                let layers = layer_colours(&self.tabs[i].scene.session.document);
                if let Some(step) = self.dialogs.surface_dialogs.create.as_mut().and_then(|w| w.layer_step.as_mut()) {
                    let picked = layers.iter().position(|l| l.0.eq_ignore_ascii_case(&step.base)).unwrap_or(0);
                    step.list = Some(LayerList { layers, picked, new_name: String::new() });
                }
            }
            M::LayerPick(k) => {
                if let Some(list) = w.and_then(|w| w.layer_step.as_mut()).and_then(|s| s.list.as_mut()) {
                    list.picked = k;
                }
            }
            M::LayerNewName(s) => {
                if let Some(list) = w.and_then(|w| w.layer_step.as_mut()).and_then(|s| s.list.as_mut()) {
                    list.new_name = s;
                }
            }
            M::LayerNew => {
                if let Some(list) = w.and_then(|w| w.layer_step.as_mut()).and_then(|s| s.list.as_mut()) {
                    new_layer(list);
                }
            }
            M::LayerListOk => {
                if let Some(step) = w.and_then(|w| w.layer_step.as_mut()) {
                    if let Some(list) = step.list.take() {
                        if let Some(l) = list.layers.get(list.picked) {
                            step.base = l.0.clone();
                        }
                    }
                }
            }
            M::LayerListCancel => {
                if let Some(step) = w.and_then(|w| w.layer_step.as_mut()) {
                    step.list = None;
                }
            }
            _ => {}
        }
    }

    /// The Name Template step of Create Surface.
    fn edit_surface_name_template(&mut self, message: M) {
        let w = self.dialogs.surface_dialogs.create.as_mut();
        match message {
            M::OpenName => {
                if let Some(w) = w {
                    w.name_step = Some(NameStep { text: w.name.clone(), style: w.number_style, start: w.start.to_string(), increment: w.increment.to_string() });
                }
            }
            M::NameText(s) => {
                if let Some(step) = w.and_then(|w| w.name_step.as_mut()) {
                    step.text = s;
                }
            }
            M::InsertCounter => {
                if let Some(step) = w.and_then(|w| w.name_step.as_mut()) {
                    step.text.push_str(NEXT_COUNTER);
                }
            }
            M::NumberStyle(k) => {
                if let Some(step) = w.and_then(|w| w.name_step.as_mut()) {
                    step.style = k;
                }
            }
            M::NameStart(s) => {
                if let Some(step) = w.and_then(|w| w.name_step.as_mut()) {
                    step.start = s;
                }
            }
            M::NameIncrement(s) => {
                if let Some(step) = w.and_then(|w| w.name_step.as_mut()) {
                    step.increment = s;
                }
            }
            M::NameOk => {
                if let Some(w) = w {
                    if let Some(step) = w.name_step.clone() {
                        // Whole numbers; arithmetic works (`=10*5`).
                        match (
                            crate::entities::common::parse_typed_count(&step.start).ok_or(()),
                            crate::entities::common::parse_typed_count(&step.increment).ok_or(()),
                        ) {
                            (Ok(start), Ok(increment)) if increment > 0 && !step.text.trim().is_empty() => {
                                w.name = step.text;
                                w.number_style = step.style;
                                w.start = start;
                                w.increment = increment;
                                w.name_step = None;
                            }
                            _ => w.error = Some(crate::t!("The name template needs a name, a starting number and an increment of 1 or more.").into_owned()),
                        }
                    }
                }
            }
            M::NameCancel => w.into_iter().for_each(|w| w.name_step = None),
            _ => {}
        }
    }

    /// Detach Grading Surface.
    fn edit_detached_grading_surface(&mut self, message: M) {
        match message {
            M::GradingSite(s) => {
                if let Some(g) = self.dialogs.surface_dialogs.grading.as_mut() {
                    g.site = g.sites.iter().position(|x| x.0 == s).unwrap_or(g.site);
                    g.group = 0;
                }
            }
            M::GradingGroup(s) => {
                if let Some(g) = self.dialogs.surface_dialogs.grading.as_mut() {
                    g.group = g.sites.get(g.site).and_then(|x| x.1.iter().position(|y| y.0 == s)).unwrap_or(g.group);
                }
            }
            M::GradingDescription(s) => {
                if let Some(g) = self.dialogs.surface_dialogs.grading.as_mut() {
                    g.description = s;
                }
            }
            M::GradingOk => {
                let group = self.dialogs.surface_dialogs.grading.as_ref().and_then(|g| g.sites.get(g.site)).and_then(|s| s.1.get(self.dialogs.surface_dialogs.grading.as_ref()?.group)).map(|x| x.1);
                if let Some(group) = group {
                    self.dialogs.surface_dialogs.grading = None;
                    self.open_create_surface(Purpose::Detach(group));
                }
            }
            _ => {}
        }
    }

    /// The rows and lists of the corridor surfaces window.
    fn edit_corridor_surfaces(&mut self, message: M) {
        match message {
            M::CorridorPick(k, on) => {
                if let Some(row) = self.dialogs.surface_dialogs.corridor.as_mut().and_then(|c| c.rows.get_mut(k)) {
                    row.1 = on;
                }
            }
            M::CorridorAll(on) => self.dialogs.surface_dialogs.corridor.iter_mut().flat_map(|c| c.rows.iter_mut()).for_each(|r| r.1 = on),
            M::CorridorFilter(only) => self.dialogs.surface_dialogs.corridor.iter_mut().for_each(|c| c.only_picked = only),
            M::CorridorSearch(text) => self.dialogs.surface_dialogs.corridor.iter_mut().for_each(|c| c.search = text.clone()),
            // The bulk lists change the checked rows only.
            M::CorridorBulkStyle(v) => self.dialogs.surface_dialogs.corridor.iter_mut().flat_map(|c| c.rows.iter_mut()).filter(|r| r.1).for_each(|r| r.2 = v.clone()),
            M::CorridorBulkMaterial(v) => self.dialogs.surface_dialogs.corridor.iter_mut().flat_map(|c| c.rows.iter_mut()).filter(|r| r.1).for_each(|r| r.3 = v.clone()),
            M::CorridorList(open) => self.dialogs.surface_dialogs.corridor.iter_mut().for_each(|c| c.open_list = open),
            M::CorridorStyle(k, s) => {
                if let Some(row) = self.dialogs.surface_dialogs.corridor.as_mut().and_then(|c| c.rows.get_mut(k)) {
                    row.2 = s;
                }
            }
            M::CorridorMaterial(k, m) => {
                if let Some(row) = self.dialogs.surface_dialogs.corridor.as_mut().and_then(|c| c.rows.get_mut(k)) {
                    row.3 = m;
                }
            }
            _ => {}
        }
    }

    /// Create Cropped Surface.
    fn edit_crop_surface(&mut self, message: M) -> Task<Message> {
        let i = self.active_tab;
        match message {
            M::CropSource(s) => {
                if let Some(c) = self.dialogs.surface_dialogs.crop.as_mut() {
                    c.source = c.surfaces.iter().position(|x| x.0 == s);
                }
            }
            M::CropArea => {
                use crate::command::CadCommand;
                self.active_modal = None;
                let c = crate::modules::civil::surface_pick::CropAreaCommand::default();
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            M::CropTarget(t) => {
                self.dialogs.surface_dialogs.crop.iter_mut().for_each(|c| c.target = t);
                self.crop_refresh_target();
            }
            M::CropTemplate(s) => {
                self.dialogs.surface_dialogs.crop.iter_mut().for_each(|c| c.template = s.clone());
                self.crop_refresh_target();
            }
            M::CropExistingPath(s) => {
                self.dialogs.surface_dialogs.crop.iter_mut().for_each(|c| c.existing_path = s.clone());
                self.crop_refresh_target();
            }
            M::CropOpen(s) => {
                if let Some(c) = self.dialogs.surface_dialogs.crop.as_mut() {
                    c.open_pick = c.open.iter().position(|o| o.0 == s).unwrap_or(c.open_pick);
                }
                self.crop_refresh_target();
            }
            M::CropStyle(s) => self.dialogs.surface_dialogs.crop.iter_mut().for_each(|c| c.style = s.clone()),
            M::CropLayer(s) => self.dialogs.surface_dialogs.crop.iter_mut().for_each(|c| c.layer = s.clone()),
            M::CropLayerOpen | M::CropLayerSource(_) => {
                if let Some(c) = self.dialogs.surface_dialogs.crop.as_mut() {
                    if let M::CropLayerSource(from) = message {
                        c.layer_from_source = from;
                    }
                    let layers = match c.layer_from_source {
                        true => c.source_layers.clone(),
                        false => c.layers.clone().unwrap_or_default(),
                    };
                    let picked = layers.iter().position(|l| l.0.eq_ignore_ascii_case(&c.layer)).unwrap_or(0);
                    c.layer_list = Some(LayerList { layers, picked, new_name: String::new() });
                }
            }
            M::CropName(s) => self.dialogs.surface_dialogs.crop.iter_mut().for_each(|c| c.name = s.clone()),
            M::CropDescription(s) => self.dialogs.surface_dialogs.crop.iter_mut().for_each(|c| c.description = s.clone()),
            M::CropBrowseNew | M::CropBrowseExisting => {
                let existing = matches!(message, M::CropBrowseExisting);
                return Task::perform(
                    async move {
                        let dialog = match existing {
                            true => crate::sys::file_dialog().add_filter(crate::t!("Drawing (*.dwg)").as_ref(), &["dwg"]),
                            false => crate::sys::file_dialog().set_title(crate::t!("Select template").as_ref()).add_filter(crate::t!("Drawing Template (*.dwt)").as_ref(), &["dwt"]),
                        };
                        let handle = dialog.pick_file().await?;
                        Some(crate::sys::handle_path(&handle).to_string_lossy().into_owned())
                    },
                    move |path| match path {
                        Some(p) if existing => Message::SurfaceDialog(M::CropExistingPath(p)),
                        Some(p) => Message::SurfaceDialog(M::CropTemplate(p)),
                        None => Message::SurfaceDialog(M::DismissError),
                    },
                );
            }
            _ => {}
        }
        Task::none()
    }

    /// The name the template gives and the counter it used: the lowest
    /// counter from the drawing's surface name counter (the starting number
    /// when it has none), in steps of the increment, that names no surface
    /// yet.
    fn next_surface_name(&self, w: &CreateSurfaceWindow) -> (String, Option<u64>) {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let taken: Vec<String> = surfaces(doc).into_iter().map(|s| s.0).collect();
        if !w.name.contains(NEXT_COUNTER) {
            return (w.name.clone(), None);
        }
        let start = c3d::name_counter(doc, c3d::SURFACE_NAMES.0).map_or(w.start, |n| u64::try_from(n).unwrap_or(0).max(w.start));
        (0..)
            .map(|k| start + k * w.increment)
            .map(|c| (template_name(&w.name, w.number_style, c), Some(c)))
            .find(|(n, _)| !taken.contains(n))
            .unwrap_or_default()
    }

    /// The layer `name` (made when missing, as the application makes the
    /// object layer); `false` when it cannot be made.
    pub(in crate::app) fn ensure_layer(&mut self, i: usize, name: &str) -> bool {
        let doc = &mut self.tabs[i].scene.session.document;
        if doc.layers.get(name).is_some() {
            return true;
        }
        let mut layer = document::tables::Layer::new(name);
        layer.handle = doc.allocate_handle();
        let made = doc.layers.add(layer).is_ok();
        if made {
            self.sync_layer_panel(i);
        }
        made
    }

    fn create_surface_ok(&mut self) {
        let i = self.active_tab;
        let Some(w) = self.dialogs.surface_dialogs.create.clone() else { return };
        let fail = |s: &mut Self, e: String| {
            if let Some(w) = s.dialogs.surface_dialogs.create.as_mut() {
                w.error = Some(e);
            }
        };
        // Measured: a volume surface needs a base and a comparison
        // surface, different ones.
        if w.kind.is_volume() {
            let Some(base) = w.base else { return fail(self, crate::t!("Select a base surface").into_owned()) };
            let Some(comparison) = w.comparison else { return fail(self, crate::t!("Select a comparison surface").into_owned()) };
            if base == comparison {
                return fail(self, crate::t!("Error creating surface").into_owned());
            }
        }
        // The grid's spacing, orientation (degrees in the window) and the
        // volume factors.
        // Spacings are lengths, the orientation is in degrees and the volume
        // factors are factors.
        let length =
            |s: &str| crate::entities::common::parse_typed_length(s).filter(|v| v.is_finite());
        let factor = |s: &str| {
            crate::entities::entry::parse_entry(s, crate::entities::entry::EntryKind::Scalar)
                .ok()
                .filter(|v| v.is_finite())
        };
        let spacing = match (length(&w.grid_x), length(&w.grid_y)) {
            (Some(x), Some(y)) if x > 0.0 && y > 0.0 => document::types::Vector2::new(x, y),
            _ if w.kind.is_grid() => return fail(self, crate::t!("Error creating surface").into_owned()),
            _ => document::types::Vector2::new(1.0, 1.0),
        };
        let orientation = crate::entities::common::parse_typed_degrees(&w.orientation)
            .unwrap_or(0.0)
            .to_radians();
        let factors = (
            factor(&w.cut).unwrap_or(1.0),
            factor(&w.fill).unwrap_or(1.0),
        );
        let volume = |k: Option<usize>| k.and_then(|k| w.surfaces.get(k)).map(|s| Handle::new(s.1));
        let (base, comparison) = (volume(w.base), volume(w.comparison));
        let (name, counter) = self.next_surface_name(&w);
        let layer = object_layer(&w.layer, w.modifier, &w.modifier_value).replace('*', &name);
        let props = c3d::SurfaceProperties {
            name: name.clone(),
            description: w.description.clone(),
            style: w.styles.get(w.style).filter(|s| s.1 != 0).map(|s| Handle::new(s.1)),
            layer: Some(layer.clone()),
        };
        let material = w.materials.get(w.material).cloned().unwrap_or(("ByLayer".into(), None));
        let label = match w.purpose {
            Purpose::Create => "CREATESURFACE",
            Purpose::Detach(_) => "CREATEDETACHEDGRADINGSURF",
            Purpose::PointCloud => "CREATESURFACEFROMPOINTCLOUD",
            Purpose::Grading(..) => "CREATEGRADINGGROUP",
        };
        // The grading group's own surface, copied.
        let source = match w.purpose {
            Purpose::Create | Purpose::PointCloud | Purpose::Grading(..) => None,
            Purpose::Detach(group) => {
                let doc = &self.tabs[i].scene.session.document;
                let surface = doc
                    .objects
                    .get(&Handle::new(group))
                    .and_then(arch)
                    .and_then(|a| a.grading_group())
                    .and_then(|r| match r {
                        c3d::GradingGroupRecord::Group(g) => Some(g.references),
                        _ => None,
                    })
                    .into_iter()
                    .flatten()
                    .chain(crate::scene::grading::group_surfaces(doc, Handle::new(group)).0.map(|h| h.value()))
                    .find_map(|h| doc.get_entity(Handle::new(h)).and_then(arch_entity).filter(|a| a.dxf_name == "AECC_TIN_SURFACE").and_then(|a| a.tin_surface()).filter(|t| !t.triangles.is_empty()));
                match surface {
                    Some(s) => Some(s),
                    None => return fail(self, crate::t!("The grading group has no surface to copy.").into_owned()),
                }
            }
        };
        // A grading group's surface is part of the group's own step.
        if !matches!(w.purpose, Purpose::Grading(..)) {
            self.push_undo_snapshot(i, label);
        }
        if !self.ensure_layer(i, &layer) {
            return fail(self, crate::t!("The layer cannot be made.").into_owned());
        }
        let doc = &mut self.tabs[i].scene.session.document;
        let made = match (w.kind, &source, base.zip(comparison)) {
            (SurfaceKind::Grid, ..) => c3d::add_empty_grid_surface(doc, &props, spacing, orientation),
            (SurfaceKind::GridVolume, _, Some((b, c))) => c3d::add_grid_volume_surface(doc, &props, b, c, spacing, orientation, factors),
            (SurfaceKind::TinVolume, _, Some((b, c))) => c3d::add_tin_volume_surface(doc, &props, b, c, factors),
            (_, Some(s), _) => c3d::add_tin_surface_copy(doc, &props, s),
            // Measured: every point the area holds, as one drawing objects
            // definition.
            _ if w.purpose == Purpose::PointCloud => {
                let points: Vec<document::types::Vector3> = w.cloud.points().iter().map(|p| document::types::Vector3::new(p[0], p[1], p[2])).collect();
                let definition = c3d::TinDefinition {
                    operation: c3d::TinOperation::DrawingObjects { object_type: 0, maintain_edges: true, points },
                    id: [0; 16],
                    texts: vec!["DrawingObjects1".into()],
                    sources: Vec::new(),
                };
                c3d::add_tin_surface_with_properties(doc, &props, &[definition], false)
            }
            _ => c3d::add_tin_surface_with_properties(doc, &props, &[], false),
        };
        match made {
            Ok(h) => {
                // The drawing's counter goes on past the name used.
                if let Some(c) = counter.and_then(|c| i32::try_from(c + w.increment).ok()) {
                    let _ = c3d::set_name_counter(doc, c3d::SURFACE_NAMES, c);
                }
                if let Some(e) = doc.get_entity_mut(h) {
                    let common = e.common_mut();
                    match material.0.as_str() {
                        "ByBlock" => common.material_flags = 1,
                        "Global" => common.material_flags = 2,
                        _ if material.1.is_some() => {
                            common.material_flags = 3;
                            common.material_handle = material.1.map(Handle::new);
                        }
                        _ => common.material_flags = 0,
                    }
                }
                // The group's automatic surface: linked, then built from
                // the group's gradings.
                if let Purpose::Grading(group, base, spacing, angle) = w.purpose {
                    if let Err(e) = crate::scene::grading::set_group_surfaces(doc, Handle::new(group), Some(h), base.map(Handle::new), (spacing, angle)) {
                        self.command_line.push_error(&e);
                    }
                }
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_entities(&[(h, ChangeKind::Added)]);
                self.close_active_modal();
            }
            Err(e) => fail(self, e.to_string()),
        }
    }

    /// CREATESURFACEGRIDFROMDEM: a DEM file (ESRI ASCII grid) picked, then
    /// read into a grid surface.
    pub(in crate::app) fn start_dem_surface(&mut self) -> Task<Message> {
        Task::perform(
            async move {
                // Measured: the window's title and its file types (ESRI
                // ASCII first, as the window starts on it).
                let dialog = crate::sys::file_dialog()
                    .set_title(crate::t!("Grid Surface from DEM").as_ref())
                    .add_filter(crate::t!("ESRI ASCII Grid (*.asc)").as_ref(), &["asc"])
                    .add_filter(crate::t!("USGS DEM (*.dem)").as_ref(), &["dem"])
                    .add_filter(crate::t!("GEOTIFF (*.tif)").as_ref(), &["tif"])
                    .add_filter(crate::t!("ESRI ASCII Grid (*.txt)").as_ref(), &["txt"])
                    .add_filter(crate::t!("ESRI Binary Grid (*.adf)").as_ref(), &["adf"]);
                let handle = dialog.pick_file().await?;
                Some(crate::sys::handle_path(&handle).to_string_lossy().into_owned())
            },
            |path| match path {
                Some(p) => Message::SurfaceDialog(M::DemFile(p)),
                None => Message::SurfaceDialog(M::DismissError),
            },
        )
    }

    /// The grid of the DEM file `path` as a new grid surface named after the
    /// file, with the Create Surface style, on the grid surface layer.
    fn dem_surface(&mut self, path: &str) {
        let i = self.active_tab;
        let grid = match super::dem_files::read_dem(path, self.tabs[i].scene.session.document.header.insertion_units) {
            Ok(g) => g,
            Err(e) => {
                self.command_line.push_error(&crate::tf!("Unable to read the DEM file: {}", e));
                return;
            }
        };
        // The file's date as a FILETIME.
        let file_time = std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| (d.as_nanos() / 100) as u64 + 116_444_736_000_000_000);
        let stem = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let doc = &self.tabs[i].scene.session.document;
        let props = c3d::SurfaceProperties {
            name: format!("Grid from DEM file {stem}"),
            description: format!("Full file path: {path}"),
            style: c3d::command_surface_style(doc, "AeccCreateSurface").or_else(|| c3d::default_surface_style(doc)),
            layer: Some(surface_layer(doc, SurfaceKind::Grid)),
        };
        let layer = props.layer.clone().unwrap_or_default();
        self.push_undo_snapshot(i, "CREATESURFACEGRIDFROMDEM");
        if !self.ensure_layer(i, &layer) {
            return;
        }
        let doc = &mut self.tabs[i].scene.session.document;
        match c3d::add_dem_grid_surface(doc, &props, path, file_time, &grid) {
            Ok(h) => {
                // A grid kept beside the drawing is drawn and saved from here,
                // without the nodes the command's elevation limits leave out.
                let kept = c3d::dem_grid(doc, &grid);
                if let Some(document::EntityType::Extended(x)) = doc.get_entity(h) {
                    if let document::entities::ExtendedEntityData::Civil(data) = &x.data {
                        crate::entities::civil::register_file_grid(data, kept);
                    }
                }
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_entities(&[(h, ChangeKind::Added)]);
            }
            Err(e) => self.command_line.push_error(&e.to_string()),
        }
    }

    /// CREATECROPSURFACE: Create Cropped Surface over the drawing's TIN
    /// surfaces, the new surface going to an existing drawing by default
    /// (measured).
    pub(in crate::app) fn start_crop_surface(&mut self) {
        let i = self.active_tab;
        // Measured: the command needs the drawing saved, with no changes.
        if self.tabs[i].dirty || self.tabs[i].current_path.is_none() {
            self.command_line.push_error(&crate::t!("The drawing must be saved before this command can be used."));
            return;
        }
        let doc = &self.tabs[i].scene.session.document;
        let surfaces: Vec<(String, u64)> = doc
            .entities()
            .filter_map(|e| arch_entity(e).filter(|a| a.dxf_name == "AECC_TIN_SURFACE").map(|a| (surface_name(a), e.common().handle.value())))
            .collect();
        let open: Vec<(String, usize)> = self.tabs.iter().enumerate().filter(|(k, t)| *k != i && !t.is_start).map(|(k, t)| (t.tab_display_name(), k)).collect();
        self.dialogs.surface_dialogs.crop = Some(CropSurfaceWindow {
            surfaces,
            source: None,
            area: None,
            target: CropTarget::ALL.get(usize::from(self.prefs.crop_surface_target)).copied().unwrap_or(CropTarget::NewDrawing),
            template: String::new(),
            existing_path: String::new(),
            open,
            open_pick: 0,
            name: format!("Surface{NEXT_COUNTER}"),
            description: String::new(),
            styles: None,
            style: String::new(),
            layers: None,
            source_layers: layer_colours(doc),
            layer: "0".into(),
            layer_list: None,
            layer_from_source: false,
            source_name: self.tabs[i].tab_display_name(),
            error: None,
        });
        self.crop_refresh_target();
        self.active_modal = Some(ModalKind::CropSurface);
    }

    /// The target drawing's styles and layers once it is known: an open
    /// drawing, an existing file, or the template of a new drawing.
    fn crop_refresh_target(&mut self) {
        let Some(c) = self.dialogs.surface_dialogs.crop.as_ref() else { return };
        let from_file = |p: &str| {
            let p = std::path::Path::new(p.trim());
            match self.tab_showing(p) {
                Some(k) => Some(crop_lists(&self.tabs[k].scene.session.document)),
                None => p.is_file().then(|| crate::io::load_file(p).ok()).flatten().map(|d| crop_lists(&d)),
            }
        };
        let lists = match c.target {
            CropTarget::OpenDrawing => c.open.get(c.open_pick).and_then(|o| self.tabs.get(o.1)).map(|t| crop_lists(&t.scene.session.document)),
            CropTarget::ExistingDrawing => from_file(&c.existing_path),
            CropTarget::NewDrawing => from_file(&c.template),
        };
        let Some(c) = self.dialogs.surface_dialogs.crop.as_mut() else { return };
        // Measured: left alone, the surface goes on layer 0.
        c.layer = "0".into();
        match lists {
            Some((styles, default, layers)) => {
                c.styles = (!styles.is_empty()).then_some(styles);
                c.style = default;
                c.layers = Some(layers);
            }
            None => (c.styles, c.style, c.layers) = (None, String::new(), None),
        }
    }

    /// The crop area handed back by the pick (`<kind> x y ...`), or nothing
    /// (Enter) / `cancel` (Esc, `*Cancel*`): the window comes back.
    pub(in crate::app) fn crop_area_picked(&mut self, args: &str) {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        let mut parts = args.split_whitespace();
        let kind = parts.next();
        let values: Vec<f64> = parts.filter_map(|v| v.parse().ok()).collect();
        if kind == Some("cancel") {
            self.command_line.push_output(&crate::t!("*Cancel*"));
        }
        if let (Some(c), Some(kind)) = (self.dialogs.surface_dialogs.crop.as_mut(), kind) {
            let kind: &'static str = match kind {
                "Window" => "Window",
                "Polygon" => "Polygon",
                "Object" => "Object",
                _ => "",
            };
            if !kind.is_empty() && values.len() >= 6 {
                c.area = Some((values.chunks(2).map(|p| [p[0], p[1]]).collect(), kind));
            }
        }
        if self.dialogs.surface_dialogs.crop.is_some() {
            self.active_modal = Some(ModalKind::CropSurface);
        }
    }

    fn crop_surface_ok(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let Some(w) = self.dialogs.surface_dialogs.crop.clone() else { return Task::none() };
        if !w.ready() {
            return Task::none();
        }
        let fail = |s: &mut Self, e: String| {
            if let Some(c) = s.dialogs.surface_dialogs.crop.as_mut() {
                c.error = Some(e);
            }
        };
        let (Some(source), Some((polygon, _))) = (w.source.and_then(|k| w.surfaces.get(k)), w.area.as_ref()) else { return Task::none() };
        let Some(tin) = crate::entities::civil::current_tin(&self.tabs[i].scene.session.document, Handle::new(source.1)) else {
            fail(self, crate::t!("Error creating surface").into_owned());
            return Task::none();
        };
        let points = crop_points(&tin, polygon);
        let mut outline: Vec<document::types::Vector3> = polygon.iter().map(|p| document::types::Vector3::new(p[0], p[1], 0.0)).collect();
        outline.push(outline[0]);
        // Measured: an area with no part of the surface still makes the
        // surface, empty.
        let definitions = match points.len() >= 3 {
            false => Vec::new(),
            true => vec![
                c3d::TinDefinition { operation: c3d::TinOperation::AddPoints(points), id: [0; 16], texts: Vec::new(), sources: Vec::new() },
                c3d::TinDefinition {
                    operation: c3d::TinOperation::Boundary {
                        boundary_type: c3d::TinBoundaryType::Outer,
                        // Destructive: the points already stop at the outline,
                        // so nothing is draped past it (measured: the result
                        // is the outline's intersection with the surface).
                        non_destructive: false,
                        lines: c3d::TinLines { objects: 0, polylines: vec![outline], mid_ordinate: 1.0, maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 },
                    },
                    id: [0; 16],
                    texts: vec![crate::t!("Crop area").into_owned()],
                    sources: Vec::new(),
                },
            ],
        };
        let pending = CropPending {
            definitions,
            name: w.name.clone(),
            description: w.description.clone(),
            style: w.style.clone(),
            layer: w.layer.clone(),
            template: String::new(),
            path: None,
        };
        if let Some(k) = CropTarget::ALL.iter().position(|t| *t == w.target) {
            self.prefs.crop_surface_target = k as u8;
            self.save_config();
        }
        match w.target {
            CropTarget::OpenDrawing => {
                let Some(&(_, j)) = w.open.get(w.open_pick) else { return Task::none() };
                if j >= self.tabs.len() {
                    fail(self, crate::t!("The drawing is no longer open.").into_owned());
                    return Task::none();
                }
                if let Err(e) = self.crop_into(j, &pending) {
                    fail(self, e);
                    return Task::none();
                }
            }
            CropTarget::ExistingDrawing => {
                // Measured: the drawing opens, unsaved, with the surface.
                let path = std::path::PathBuf::from(w.existing_path.trim());
                if let Some(j) = self.tab_showing(&path) {
                    if let Err(e) = self.crop_into(j, &pending) {
                        fail(self, e);
                        return Task::none();
                    }
                } else {
                    let meta = match std::fs::metadata(&path) {
                        Ok(m) => m,
                        Err(e) => {
                            fail(self, e.to_string());
                            return Task::none();
                        }
                    };
                    self.dialogs.surface_dialogs.crop_pending = Some(CropPending { path: Some(path.clone()), ..pending });
                    self.dialogs.surface_dialogs.crop = None;
                    self.close_active_modal();
                    return Task::done(Message::FileOpen(crate::ui::messages::FileOpenMsg::OpenPathPicked(Some((path, meta.len())))));
                }
            }
            CropTarget::NewDrawing => {
                // The new drawing opens first (from the template when one is
                // given, as the application makes it), then takes the surface.
                self.dialogs.surface_dialogs.crop_pending = Some(CropPending { template: w.template.trim().to_string(), ..pending });
                self.dialogs.surface_dialogs.crop = None;
                self.close_active_modal();
                return Task::done(Message::Tab(TabMsg::New)).chain(Task::done(Message::SurfaceDialog(M::CropIntoNew)));
            }
        }
        self.dialogs.surface_dialogs.crop = None;
        self.close_active_modal();
        Task::none()
    }

    /// Adds the cropped surface to the drawing of tab `j`, one undo step.
    fn crop_into(&mut self, j: usize, p: &CropPending) -> Result<(), String> {
        self.push_undo_snapshot(j, "CREATECROPSURFACE");
        let h = add_cropped(&mut self.tabs[j].scene.session.document, p)?;
        self.tabs[j].dirty = true;
        self.tabs[j].scene.bump_entities(&[(h, ChangeKind::Added)]);
        Ok(())
    }

    /// The new drawing Create Cropped Surface opened takes the surface.
    fn crop_into_new(&mut self) {
        let Some(p) = self.dialogs.surface_dialogs.crop_pending.take_if(|p| p.path.is_none()) else { return };
        if !p.template.is_empty() {
            match self.apply_template(&p.template) {
                Ok(_) => {
                    self.refresh_layer_panel();
                    self.sync_ribbon_styles();
                }
                Err(e) => self.command_line.push_error(e["error"].as_str().unwrap_or("template")),
            }
        }
        if let Err(e) = self.crop_into(self.active_tab, &p) {
            self.command_line.push_error(&e);
        }
    }

    /// The existing drawing Create Cropped Surface opened (tab `i`) takes
    /// the surface.
    pub(in crate::app) fn crop_into_opened(&mut self, i: usize) {
        let same = |p: &CropPending| p.path.is_some() && p.path == self.tabs[i].current_path;
        let Some(p) = self.dialogs.surface_dialogs.crop_pending.take_if(|p| same(p)) else { return };
        if let Err(e) = self.crop_into(i, &p) {
            self.command_line.push_error(&e);
        }
    }

    fn corridor_extract_ok(&mut self) {
        let i = self.active_tab;
        let Some(state) = self.dialogs.surface_dialogs.corridor.take() else { return };
        self.close_active_modal();
        let picked: Vec<_> = state.rows.iter().filter(|r| r.1).cloned().collect();
        if picked.is_empty() {
            return;
        }
        self.push_undo_snapshot(i, "CORRIDOREXTRACTSURFACES");
        let mut changes = Vec::new();
        for (name, _, style, material, source) in picked {
            let doc = &self.tabs[i].scene.session.document;
            let taken: Vec<String> = surfaces(doc).into_iter().map(|s| s.0).collect();
            let new_name = numbered(&name, &taken);
            let tin = match source {
                0 => crate::entities::corridor::unplaced_surfaces(doc).into_iter().find(|s| s.0 == name).map(|s| s.1),
                h => crate::entities::civil::current_tin(doc, Handle::new(h)),
            };
            let tin = tin.filter(|t| !t.triangles.is_empty());
            // The render material shown on the card (the corridor surface's
            // own unless changed there); ByLayer leaves the surface's.
            let material = doc.objects.iter().find_map(|(h, o)| match o {
                ObjectType::Material(m) if m.name == material && !["ByLayer", "ByBlock", "Global"].iter().any(|n| n.eq_ignore_ascii_case(&m.name)) => Some(h.value()),
                _ => None,
            });
            let style = surface_styles(doc).into_iter().find(|s| s.0 == style).map(|s| Handle::new(s.1));
            let layer = surface_layer(doc, SurfaceKind::Tin);
            let layer = layer.as_str();
            let Some(tin) = tin else {
                self.command_line.push_error(&crate::tf!("Surface '{}' is not built; nothing to create.", name));
                continue;
            };
            if !self.ensure_layer(i, layer) {
                continue;
            }
            let props = c3d::SurfaceProperties { name: new_name.clone(), description: String::new(), style, layer: Some(layer.into()) };
            let doc = &mut self.tabs[i].scene.session.document;
            match c3d::add_tin_surface_copy(doc, &props, &tin) {
                Ok(h) => {
                    if let (Some(m), Some(e)) = (material, doc.get_entity_mut(h)) {
                        e.common_mut().material_flags = 3;
                        e.common_mut().material_handle = Some(Handle::new(m));
                    }
                    changes.push((h, ChangeKind::Added));
                    self.command_line.push_output(&crate::tf!("Surface '{}' created.", new_name));
                }
                Err(e) => self.command_line.push_error(&e.to_string()),
            }
        }
        if !changes.is_empty() {
            self.tabs[i].dirty = true;
            self.tabs[i].scene.bump_entities(&changes);
        }
    }
}

/// Adds a cropped surface to `doc`, named from the template (the lowest
/// free counter), with the style and layer picked (layer 0 when the
/// drawing lacks it).
fn add_cropped(doc: &mut document::Document, p: &CropPending) -> Result<Handle, String> {
    let taken: Vec<String> = surfaces(doc).into_iter().map(|s| s.0).collect();
    let name = match p.name.contains(NEXT_COUNTER) {
        true => (1..).map(|n| template_name(&p.name, 0, n)).find(|n| !taken.contains(n)).unwrap_or_default(),
        false => p.name.clone(),
    };
    // A layer picked from the source drawing or made new is added.
    if doc.layers.get(&p.layer).is_none() && !p.layer.trim().is_empty() {
        let mut layer = document::tables::Layer::new(p.layer.as_str());
        layer.handle = doc.allocate_handle();
        let _ = doc.layers.add(layer);
    }
    let layer = if doc.layers.get(&p.layer).is_some() { p.layer.as_str() } else { "0" };
    let style = surface_styles(doc).into_iter().find(|s| s.0 == p.style).map(|s| Handle::new(s.1));
    let props = c3d::SurfaceProperties { name, description: p.description.clone(), style, layer: Some(layer.into()) };
    c3d::add_tin_surface_with_properties(doc, &props, &p.definitions, false).map_err(|e| e.to_string())
}

/// The points a cropped surface is built from: the source vertices inside
/// `polygon`, where the outline crosses the triangle edges and the outline
/// corners on the surface (elevations from the triangles), so the crop
/// boundary runs exactly along the outline (measured).
fn crop_points(tin: &c3d::TinSurface, polygon: &[[f64; 2]]) -> Vec<document::types::Vector3> {
    use document::types::Vector3;
    let inside = |p: [f64; 2]| {
        let mut c = false;
        for k in 0..polygon.len() {
            let (a, b) = (polygon[k], polygon[(k + 1) % polygon.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
                c = !c;
            }
        }
        c
    };
    let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let mut out: Vec<Vector3> = Vec::new();
    let mut push = |v: Vector3| {
        if !out.iter().any(|p| (p.x - v.x).abs() < 1e-9 && (p.y - v.y).abs() < 1e-9) {
            out.push(v);
        }
    };
    for t in tin.visible_triangles() {
        let plan = t.map(|v| [v.x, v.y]);
        for v in t {
            if inside([v.x, v.y]) {
                push(v);
            }
        }
        // Where the outline crosses the triangle's edges.
        for k in 0..3 {
            let (p, q) = (t[k], t[(k + 1) % 3]);
            for j in 0..polygon.len() {
                let (a, b) = (polygon[j], polygon[(j + 1) % polygon.len()]);
                let (d1, d2) = (cross(a, b, [p.x, p.y]), cross(a, b, [q.x, q.y]));
                let (d3, d4) = (cross([p.x, p.y], [q.x, q.y], a), cross([p.x, p.y], [q.x, q.y], b));
                if d1 * d2 < 0.0 && d3 * d4 < 0.0 {
                    let s = d1 / (d1 - d2);
                    push(Vector3::new(p.x + s * (q.x - p.x), p.y + s * (q.y - p.y), p.z + s * (q.z - p.z)));
                }
            }
        }
        // The outline corners on this triangle.
        let area = cross(plan[0], plan[1], plan[2]);
        if area.abs() > 0.0 {
            for c in polygon {
                let (w0, w1, w2) = (cross(plan[1], plan[2], *c) / area, cross(plan[2], plan[0], *c) / area, cross(plan[0], plan[1], *c) / area);
                if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                    push(Vector3::new(c[0], c[1], w0 * t[0].z + w1 * t[1].z + w2 * t[2].z));
                }
            }
        }
    }
    out
}

/// The object layer the drawing's settings give a surface of `kind` (TIN
/// and TIN volume surfaces the TIN class, grid and grid volume surfaces the
/// grid class), the usual layer when the drawing has none.
fn surface_layer(doc: &document::Document, kind: SurfaceKind) -> String {
    let class = if kind.is_grid() { "AeccDbSurfaceGrid" } else { "AeccDbSurfaceTin" };
    c3d::object_layer(doc, class).unwrap_or_else(|| kind.layer().into())
}

#[cfg(test)]
mod tests {
    use super::numbered;

    #[test]
    fn extracted_names_take_the_next_free_number() {
        assert_eq!(numbered("S1", &[]), "S1 (1)");
        assert_eq!(numbered("S1", &["S1 (1)".into()]), "S1 (2)");
    }
}

/// A point cloud of the drawing: its handle, name, all the points its scan
/// file holds (placed through the cloud's origin and axes), its octree nodes,
/// and the class of every point when its file has them or POINTCLOUDCLASSIFY
/// found them.
pub(in crate::app) type CloudOfDrawing = (Handle, String, Vec<[f64; 3]>, Vec<crate::scene::model::point_cloud::OctreeNode>, Option<std::sync::Arc<Vec<u8>>>);

/// Every point cloud of the drawing (see [`CloudOfDrawing`]).
pub(in crate::app) fn cloud_points(doc: &document::Document) -> Vec<CloudOfDrawing> {
    use crate::scene::model::point_cloud;
    doc.entities()
        .filter_map(|e| match e {
            document::EntityType::Extended(x) => match &x.data {
                document::entities::ExtendedEntityData::PointCloudEx(d) => Some((e.common().handle, d)),
                _ => None,
            },
            _ => None,
        })
        .map(|(h, d)| {
            let source = point_cloud::resolve_source(doc, d);
            let cloud = source.as_ref().and_then(|path| point_cloud::cached(path).or_else(|| point_cloud::load(path)));
            let classes = source.as_ref().zip(cloud.as_ref()).and_then(|(path, c)| point_cloud::classes::of(path, c)).map(|c| c.values);
            let (o, a) = (d.ucs_origin, [d.ucs_x_direction, d.ucs_y_direction, d.ucs_z_direction]);
            // The octree nodes, their edges placed with the cloud's scale.
            let nodes = cloud
                .as_ref()
                .map(|c| c.nodes.iter().map(|n| point_cloud::OctreeNode { edge: n.edge * a[0].length(), ..n.clone() }).collect())
                .unwrap_or_default();
            let points = cloud
                .map(|c| {
                    c.positions
                        .iter()
                        .map(|p| {
                            let w = o + a[0] * p[0] + a[1] * p[1] + a[2] * p[2];
                            [w.x, w.y, w.z]
                        })
                        .collect()
                })
                .unwrap_or_default();
            (h, d.name.clone(), points, nodes, classes)
        })
        .collect()
}

fn start_surface_tool(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    let kind = crate::modules::civil::surface_tools::Kind::of(command_text)?;
    let c = crate::modules::civil::surface_tools::SurfaceToolCommand::new(kind, &app.tabs[i].scene.session.document);
    if !c.has_surfaces() {
        app.command_line.push_error(&crate::tr!("surface-tools", "no-surfaces"));
        return Some(Task::none());
    }
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| crate::modules::civil::surface_tools::Kind::of(cmd).is_some(),
    start: start_surface_tool,
});

fn start_surface_derive(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.surface_derive(i, &command_text[crate::modules::civil::surface_tools::DERIVE.len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: crate::modules::civil::surface_tools::DERIVE,
    start: start_surface_derive,
});

impl OpenCADStudio {
    /// Adds the smoothed (`S`) or simplified (`P`) copy of a surface as a
    /// new surface: `rest` is `<S|P> <handle> <value>`.
    fn surface_derive(&mut self, i: usize, rest: &str) {
        let words: Vec<&str> = rest.split_whitespace().collect();
        let [kind, handle, value] = words[..] else { return };
        let (Ok(handle), Ok(value)) = (u64::from_str_radix(handle, 16), value.parse::<f64>()) else { return };
        let doc = &self.tabs[i].scene.session.document;
        let Some(tin) = crate::entities::civil::engine_tin(doc, Handle::new(handle)) else {
            self.command_line.push_error(&crate::tr!("surface-tools", "off-surface"));
            return;
        };
        let taken: Vec<String> = surfaces(doc).into_iter().map(|s| s.0).collect();
        let base = surfaces(doc).into_iter().find(|s| s.1 == handle).map_or_else(|| "Surface".to_string(), |s| s.0);
        let (out, base, label) = match kind {
            "S" => (tin.smoothed(value as usize, 0.5), format!("{base} {}", crate::tr!("surface-tools", "smoothed")), "SURFACESMOOTH"),
            _ => (tin.simplified(value), format!("{base} {}", crate::tr!("surface-tools", "simplified")), "SURFACESIMPLIFY"),
        };
        let name = if taken.contains(&base) { numbered(&base, &taken) } else { base };
        // The drawn triangles only, on the points they use: the writer
        // fills the rest.
        let mut index = std::collections::HashMap::new();
        let mut vertices = Vec::new();
        let mut triangles = Vec::new();
        for (t, _) in out.triangles.iter().zip(&out.drawn).filter(|(_, d)| **d) {
            triangles.push(t.map(|v| {
                *index.entry(v).or_insert_with(|| {
                    vertices.push(crate::entities::civil::drawing_point(out.vertices[v]));
                    vertices.len() - 1
                })
            }));
        }
        if triangles.is_empty() {
            self.command_line.push_error(&crate::tr!("surface-tools", "off-surface"));
            return;
        }
        self.push_undo_snapshot(i, label);
        let layer = self.tabs[i].active_layer.clone();
        let hidden = vec![false; triangles.len()];
        match c3d::add_tin_surface_from_triangles(&mut self.tabs[i].scene.session.document, &name, &vertices, &triangles, &hidden, Some(layer.as_str())) {
            Ok(h) => {
                self.tabs[i].scene.bump_entities(&[(h, ChangeKind::Added)]);
                self.tabs[i].dirty = true;
                self.command_line.push_output(&crate::tr!("surface-tools", "added", name = name));
            }
            Err(e) => self.command_line.push_error(&e.to_string()),
        }
    }
}

fn start_surface_drape(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.surface_drape(i, &command_text[crate::modules::civil::surface_tools::DRAPE.len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: crate::modules::civil::surface_tools::DRAPE,
    start: start_surface_drape,
});

impl OpenCADStudio {
    /// Drapes the object `rest` (its handle) on the first surface it
    /// crosses: one 3D polyline per stretch over the surface.
    fn surface_drape(&mut self, i: usize, rest: &str) {
        let Ok(handle) = u64::from_str_radix(rest.trim(), 16) else { return };
        let doc = &self.tabs[i].scene.session.document;
        let Some(polylines) = crate::modules::civil::surface_tools::drape(doc, Handle::new(handle)) else {
            self.command_line.push_error(&crate::tr!("surface-tools", "no-path"));
            return;
        };
        if polylines.is_empty() {
            self.command_line.push_error(&crate::tr!("surface-tools", "nothing"));
            return;
        }
        self.push_undo_snapshot(i, "SURFACEDRAPE");
        for p in polylines {
            self.tabs[i].scene.add_entity_clone(p);
        }
        self.tabs[i].dirty = true;
    }
}

fn start_surface_edit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.surface_edit(i, &command_text[crate::modules::civil::surface_tools::EDIT.len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: crate::modules::civil::surface_tools::EDIT,
    start: start_surface_edit,
});

impl OpenCADStudio {
    /// Records an edit in a surface's definition and rebuilds it: `rest`
    /// is `<handle> A x y z`, `D x y`, `W x y` or `R d`.
    fn surface_edit(&mut self, i: usize, rest: &str) {
        let words: Vec<&str> = rest.split_whitespace().collect();
        let Some((handle, args)) = words.split_first().and_then(|(h, a)| Some((u64::from_str_radix(h, 16).ok()?, a))) else { return };
        let n: Vec<f64> = args.iter().skip(1).filter_map(|w| w.parse().ok()).collect();
        let v2 = |x: f64, y: f64| document::types::Vector2::new(x, y);
        let (operation, label) = match (args.first().copied(), n.as_slice()) {
            (Some("A"), &[x, y, z]) => (c3d::TinOperation::AddVertex(document::types::Vector3::new(x, y, z)), "SURFACEADDPOINT"),
            (Some("D"), &[x, y]) => (c3d::TinOperation::DeleteVertex(v2(x, y)), "SURFACEDELETEPOINT"),
            (Some("W"), &[x, y]) => (c3d::TinOperation::SwapEdge(v2(x, y)), "SURFACESWAPEDGE"),
            (Some("R"), &[d]) => (c3d::TinOperation::Raise(d), "SURFACERAISE"),
            _ => return,
        };
        self.push_undo_snapshot(i, label);
        match c3d::add_tin_surface_edit(&mut self.tabs[i].scene.session.document, Handle::new(handle), operation) {
            Ok(()) => {
                crate::entities::civil::refresh_elevation_ranges(&mut self.tabs[i].scene.session.document, Handle::new(handle));
                self.tabs[i].scene.bump_entities(&[(Handle::new(handle), ChangeKind::Modified)]);
                self.tabs[i].dirty = true;
            }
            Err(e) => {
                // A refused edit changes nothing.
                self.discard_last_undo_entry(i);
                self.command_line.push_error(&crate::tr!("surface-tools", "edit-refused", reason = e.to_string()));
            }
        }
    }
}

fn start_surface_volume(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let rest = &command_text[crate::modules::civil::surface_tools::VOLUME.len()..];
    let words: Vec<&str> = rest.split_whitespace().collect();
    if let [x, y, h] = words[..] {
        if let (Ok(x), Ok(y), Ok(h)) = (x.parse::<f64>(), y.parse::<f64>(), u64::from_str_radix(h, 16)) {
            let doc = &app.tabs[i].scene.session.document;
            match crate::modules::civil::surface_tools::bounded_volume_report(doc, [x, y], Handle::new(h)) {
                Ok(line) => app.command_line.push_output(&line),
                Err(e) => app.command_line.push_error(&e),
            }
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: crate::modules::civil::surface_tools::VOLUME,
    start: start_surface_volume,
});
