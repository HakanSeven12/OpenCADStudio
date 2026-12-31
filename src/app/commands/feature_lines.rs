//! The Feature Line menu: Create Feature Line, Create Feature Lines from
//! Objects, Create Feature Lines from Alignment, Create Feature Line from
//! Corridor and Create Feature Line from Stepped Offset, with their
//! windows.

use document::classes::aec::civil as c3d;
use document::types::Vector3;
use document::{EntityType, Handle};
use glam::{DVec2, DVec3};
use iced::Task;

use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::command::CadCommand;
use crate::modules::civil::feature_line as fl;
use crate::ui::window::feature_line_dialogs::{
    AssignWindow, CorridorRow, CorridorWindow, FeatureLineDialogMsg as M, FeatureLineForm, FeatureLineWindow, LayerChoice, NameTemplateWindow, PickKind, PickListWindow, WeedWindow, NAME_FIELDS, NUMBER_STYLES,
};
use crate::ui::window::parcel_dialogs::{Multiline, ParcelDialogMsg as PM, SitePropsWindow};

/// A point to write: where (x, y, elevation), the bulge of the segment
/// from it, and whether it is an elevation point (not a PI).
type Pt = (DVec3, f64, bool);

/// A line to write: its points, the layer of the object it came from,
/// whether that object was a 3D polyline and whether the line is closed
/// (its first point repeated last).
type Path = (Vec<Pt>, Option<String>, bool, bool);

/// A corridor's feature line: corridor, code, its runs and its style.
#[derive(Debug, Clone)]
struct CorridorLine {
    corridor: Handle,
    code: String,
    runs: Vec<Vec<Vector3>>,
    style: Option<Handle>,
}

/// The windows of the menu and what they wait on.
#[derive(Debug, Default)]
pub struct FeatureLineDialogs {
    pub create: Option<FeatureLineWindow>,
    pub list: Option<PickListWindow>,
    pub corridor: Option<CorridorWindow>,
    /// The site of each listed site (`None` for `<None>`; the window's new
    /// sites are made on OK).
    sites: Vec<Option<Handle>>,
    site_setups: Vec<SitePropsWindow>,
    /// The style of each listed style.
    styles: Vec<Handle>,
    /// Create Feature Lines from Objects: the lines and their sources.
    paths: Vec<Path>,
    sources: Vec<Handle>,
    /// Create Feature Line from Alignment: the alignment and its profiles.
    alignment: Option<Handle>,
    profiles: Vec<Vec<(f64, f64, f64)>>,
    /// The record behind each row of the list window.
    list_items: Vec<Handle>,
    /// The point the list's surface is read at.
    surface_at: DVec2,
    /// The surface Select Surface gave last (the rise's SUrface uses it).
    last_surface: Option<Handle>,
    corridor_lines: Vec<CorridorLine>,
    /// Create Feature Line answered: what the drawn line takes.
    pending: Option<Settings>,
    /// The values Site Properties of a new site took last.
    last_site: Option<SitePropsWindow>,
}

/// What the window's OK gives the lines.
#[derive(Debug, Clone)]
struct Settings {
    site: Option<Handle>,
    site_setup: Option<SitePropsWindow>,
    template: Option<NameTemplateWindow>,
    style: c3d::FeatureLineStyle,
    style_name: String,
    /// The layer named, or `None`: each source's own.
    layer: Option<String>,
}

fn arch(e: &EntityType) -> Option<&document::classes::ToolsetEntity> {
    match e {
        EntityType::Extended(x) => match &x.data {
            document::entities::ExtendedEntityData::Civil(a) => Some(a),
            _ => None,
        },
        _ => None,
    }
}

/// The drawing's feature line styles by name.
fn feature_line_styles(doc: &document::Document) -> Vec<(String, Handle)> {
    let mut v: Vec<(String, Handle)> = doc
        .objects
        .values()
        .filter_map(|o| match o {
            document::objects::ObjectType::Civil(a) if a.dxf_name == "AECC_FEATURELINE_STYLE" => {
                let name = a.decode().strings.into_iter().find(|s| !s.is_empty())?;
                Some((name, a.handle))
            }
            _ => None,
        })
        .collect();
    v.sort_by_key(|s| s.0.to_lowercase());
    v
}

/// The feature line style `command`'s settings give (the command's node,
/// then its owners).
fn settings_style(doc: &document::Document, command: &str) -> Option<Handle> {
    fn node(o: &document::objects::ObjectType) -> Option<&document::classes::ToolsetObject> {
        match o {
            document::objects::ObjectType::Civil(a) if a.dxf_name == "AECC_SETTINGS_NODE" => Some(a),
            _ => None,
        }
    }
    let mut at = doc.objects.values().filter_map(node).find(|a| a.decode().strings.first().is_some_and(|s| s == command))?;
    loop {
        let style = at.decode().handles.into_iter().find(|h| matches!(doc.objects.get(&Handle::new(*h)), Some(document::objects::ObjectType::Civil(a)) if a.dxf_name == "AECC_FEATURELINE_STYLE"));
        if let Some(h) = style {
            return Some(Handle::new(h));
        }
        at = doc.objects.get(&at.owner).and_then(node)?;
    }
}

/// The drawing's feature line layer (its class node, else the template's).
fn feature_line_layer(doc: &document::Document) -> String {
    c3d::object_layer(doc, "AeccDbFeatureLine").unwrap_or_else(|| "C-TOPO-FEAT".into())
}

/// The drawing's sites: (record, name).
fn sites(doc: &document::Document) -> Vec<(Handle, String)> {
    crate::app::commands::parcels::sites(doc)
}

fn number(v: &str) -> Option<f64> {
    v.trim().trim_end_matches(['m', '\'', '%', '(', ')', 'd']).trim().trim_end_matches('(').trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The names a template gives `count` new lines (measured template
/// "Feature <[Next Counter(CP)]>": Feature 1, Feature 2, ...), skipping
/// names in use.
fn template_names(doc: &document::Document, t: &NameTemplateWindow, style: &str, count: usize) -> Vec<String> {
    let used: Vec<String> = doc.entities().filter_map(arch).filter(|a| a.dxf_name == "AECC_FEATURE_LINE").filter_map(|a| a.feature_line_name().map(|n| n.0)).collect();
    let start = t.start.trim().parse::<i64>().unwrap_or(1);
    let step = t.increment.trim().parse::<i64>().unwrap_or(1).max(1);
    let digits = t.digits.max(1);
    let with_style = t.name.replace("<[Style Name(CP)]>", style);
    let mut out = Vec::new();
    let mut n = start;
    while out.len() < count {
        let name = with_style.replace("<[Next Counter(CP)]>", &format!("{n:0digits$}"));
        if !used.contains(&name) && !out.contains(&name) {
            out.push(name);
        }
        n += step;
        if n > start + step * 100_000 {
            break;
        }
    }
    out
}

/// A site made from the window's Site Properties.
fn make_site(doc: &mut document::Document, p: &SitePropsWindow) -> Result<Handle, String> {
    let refused = |e: document::error::DxfError| e.to_string();
    let site = c3d::add_site(doc, p.name.trim(), &p.description.text()).map_err(refused)?;
    let layer = |name: &str| doc.layers.get(name).map_or(Handle::new(0), |l| l.handle);
    let settings = c3d::SiteSettings {
        flatten: p.flatten,
        elevation: number(&p.elevation).unwrap_or(0.0),
        tessellation: number(&p.tessellation).unwrap_or(0.1),
        line_layer: layer(&p.line_layer),
        arc_layer: layer(&p.arc_layer),
        spiral_layer: layer(&p.spiral_layer),
        next_manual: p.next_manual.trim().parse().unwrap_or(1),
        next_auto: p.next_auto.trim().parse().unwrap_or(1),
    };
    c3d::set_site_settings(doc, site, &settings).map_err(refused)?;
    Ok(site)
}

/// Weed Vertices (measured: a vertex goes when the bend there is under
/// the angle and the segment its removal leaves is no longer than the
/// length; vertices closer than the 3D distance to the one kept before
/// go; the grade factor changed no count in the measured cases).
fn weed(points: &[Pt], w: &WeedWindow) -> Vec<Pt> {
    let angle = w.angle_enabled && w.angle_on;
    let (a_max, l_max, d_min) = (number(&w.angle).unwrap_or(0.5).to_radians(), number(&w.length).unwrap_or(10.0), number(&w.distance).unwrap_or(0.1));
    let mut out: Vec<Pt> = Vec::new();
    for (k, p) in points.iter().enumerate() {
        let last = k + 1 == points.len();
        if k == 0 || last {
            out.push(*p);
            continue;
        }
        let prev = out[out.len() - 1];
        if w.distance_on && prev.0.distance(p.0) < d_min {
            continue;
        }
        // Arcs keep their ends.
        if prev.1 != 0.0 || p.1 != 0.0 {
            out.push(*p);
            continue;
        }
        let next = points[k + 1].0;
        let (u, v) = ((p.0 - prev.0).truncate(), (next - p.0).truncate());
        let bend = u.angle_to(v).abs();
        let span = (next - prev.0).truncate().length();
        let straight = !angle || bend < a_max;
        let short = !w.length_on || span <= l_max + 1e-9;
        if (angle || w.length_on) && straight && short {
            continue;
        }
        out.push(*p);
    }
    out
}

/// The point at `f` (0..1) along the arc from `a` to `b` with `bulge`,
/// and the bulges of the two parts.
fn split_arc(a: DVec2, b: DVec2, bulge: f64, f: f64) -> (DVec2, f64, f64) {
    if bulge == 0.0 {
        return (a.lerp(b, f), 0.0, 0.0);
    }
    let sweep = 4.0 * bulge.atan();
    let chord = b - a;
    let r = chord.length() / (2.0 * (sweep / 2.0).sin()).abs();
    let mid = (a + b) / 2.0;
    let n = DVec2::new(-chord.y, chord.x).normalize_or_zero();
    let h = r * (sweep / 2.0).cos();
    let c = mid + n * h * sweep.signum();
    let start = (a - c).to_angle();
    let at = start + sweep * f;
    (c + DVec2::from_angle(at) * r, (sweep * f / 4.0).tan(), (sweep * (1.0 - f) / 4.0).tan())
}

impl OpenCADStudio {
    fn fl_report(&mut self, message: &str) {
        self.command_line.push_info(message);
    }

    /// Create Feature Lines (Draw / Objects) or Create Feature Line from
    /// Alignment.
    fn open_feature_line_create(&mut self, form: FeatureLineForm) {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let found = sites(doc);
        let mut names = vec!["<None>".to_string()];
        names.extend(found.iter().map(|s| s.1.clone()));
        let mut handles: Vec<Option<Handle>> = vec![None];
        handles.extend(found.iter().map(|s| Some(s.0)));
        let styles = feature_line_styles(doc);
        let command = match form {
            FeatureLineForm::Draw => "AeccDrawFeatureLine",
            FeatureLineForm::Objects => "AeccCreateFeatureLines",
            FeatureLineForm::Alignment => "AeccCreateFeatureLineFromAlign",
        };
        let default = settings_style(doc, command).or_else(|| settings_style(doc, "AeccDrawFeatureLine"));
        let style = default.and_then(|h| styles.iter().position(|s| s.1 == h)).unwrap_or(0);
        let layer = feature_line_layer(doc);
        let mut layers: Vec<String> = doc.layers.iter().map(|l| l.name.clone()).collect();
        if !layers.contains(&layer) {
            layers.push(layer.clone());
        }
        layers.sort_by_key(|l| l.to_lowercase());
        let alignment = self.dialogs.feature_line_dialogs.alignment;
        let alignment_name = alignment.and_then(|h| doc.get_entity(h)).and_then(arch).and_then(|a| a.alignment_name()).unwrap_or_default();
        let profiles = alignment.map(|h| crate::modules::civil::point_alignment::alignment_profiles(doc, h.value())).unwrap_or_default();
        let w = FeatureLineWindow {
            form,
            // Measured: the drawing's first site (<None> without one).
            site: usize::from(!found.is_empty()),
            sites: names,
            // Measured: Name is off in all three windows.
            name_on: false,
            template: NameTemplateWindow { field: 0, name: "Feature <[Next Counter(CP)]>".into(), digits: 1, start: "1".into(), increment: "1".into() },
            style_on: form != FeatureLineForm::Objects,
            styles: styles.iter().map(|s| s.0.clone()).collect(),
            style,
            layer_choice: LayerChoice::Named,
            layer,
            layers,
            // Measured: cleared (and off) when the line is drawn.
            erase: form == FeatureLineForm::Objects,
            assign: false,
            weed: form == FeatureLineForm::Alignment,
            alignment: alignment_name,
            profiles: profiles.iter().map(|p| p.0.clone()).collect(),
            profile_details: profiles
                .iter()
                .map(|(_, pvis, form)| {
                    use crate::modules::civil::point_alignment::format_station;
                    use document::classes::aec::civil::ProfileForm as F;
                    // The range is the points' (a design record keeps its
                    // header stations at zero, measured).
                    let (first, last) = (pvis.first().map_or(0.0, |p| p.0), pvis.last().map_or(0.0, |p| p.0));
                    let range = format!("{} \u{2013} {}", format_station(first), format_station(last));
                    match form {
                        Some(F::Design) => format!("{} \u{00B7} {range}", crate::t!("Layout profile")),
                        Some(F::Sampled | F::SampledInPieces) => format!("{} \u{00B7} {range}", crate::t!("Surface profile")),
                        _ => range,
                    }
                })
                .collect(),
            profile_surfaces: profiles.iter().map(|p| matches!(p.2, Some(document::classes::aec::civil::ProfileForm::Sampled | document::classes::aec::civil::ProfileForm::SampledInPieces))).collect(),
            profile_open: false,
            profile: 0,
            mid_ordinate: "0.1000".into(),
            spiral: "0.2500".into(),
            dynamic: true,
            error: None,
            site_props: None,
            template_edit: None,
            layer_pick: false,
            assign_window: None,
            weed_window: None,
        };
        let d = &mut self.dialogs.feature_line_dialogs;
        d.sites = handles;
        d.site_setups.clear();
        d.styles = styles.iter().map(|s| s.1).collect();
        d.profiles = profiles.into_iter().map(|p| p.1).collect();
        d.create = Some(w);
        self.active_modal = Some(ModalKind::FeatureLineCreate);
    }

    /// Create Feature Lines from Objects, the objects picked.
    pub(in crate::app) fn start_feature_lines_from_objects(&mut self, objects: &[Handle]) -> Result<(), String> {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let mut paths = Vec::new();
        let mut sources = Vec::new();
        // Measured: the newest object becomes the first line.
        for h in objects.iter().rev() {
            let Some(e) = doc.get_entity(*h) else { continue };
            let Ok(points) = crate::app::civil::vertices(e) else { continue };
            let pts: Vec<Pt> = points.into_iter().map(|(p, b)| (DVec3::new(p.x, p.y, p.z), b, false)).collect();
            let closed = match e {
                EntityType::LwPolyline(p) => p.is_closed,
                EntityType::Polyline2D(p) => p.is_closed(),
                EntityType::Polyline3D(p) => p.is_closed(),
                _ => false,
            } && pts.len() > 3;
            paths.push((pts, Some(e.common().layer.clone()), matches!(e, EntityType::Polyline3D(_)), closed));
            sources.push(*h);
        }
        if paths.is_empty() {
            return Err(crate::t!("Nothing selected.").into_owned());
        }
        let d = &mut self.dialogs.feature_line_dialogs;
        d.paths = paths;
        d.sources = sources;
        d.alignment = None;
        self.open_feature_line_create(FeatureLineForm::Objects);
        Ok(())
    }

    fn window_settings(&mut self) -> Result<Settings, String> {
        let d = &self.dialogs.feature_line_dialogs;
        let w = d.create.as_ref().ok_or("no window")?;
        let existing = d.sites.len();
        let (site, site_setup) = if w.site < existing {
            (d.sites[w.site], None)
        } else {
            let name = w.sites.get(w.site).cloned().unwrap_or_default();
            (None, d.site_setups.iter().find(|p| p.name == name).cloned())
        };
        let style_handle = d.styles.get(w.style).copied();
        let style = match (w.style_on, style_handle) {
            (true, Some(h)) => c3d::FeatureLineStyle::Style(h),
            _ => c3d::FeatureLineStyle::None,
        };
        let i = self.active_tab;
        let current = self.tabs[i].scene.session.document.header.current_layer_name.clone();
        let layer = match w.layer_choice {
            LayerChoice::Named => Some(w.layer.clone()),
            LayerChoice::Current => Some(current),
            LayerChoice::Entity => None,
        };
        Ok(Settings {
            site,
            site_setup,
            template: w.name_on.then(|| w.template.clone()),
            style,
            style_name: w.styles.get(w.style).cloned().unwrap_or_default(),
            layer,
        })
    }

    /// The lines written with `s`: returns how many and the site's name.
    fn write_feature_lines(&mut self, s: &Settings, paths: &[Path], label: &str) -> Result<(usize, String), String> {
        let i = self.active_tab;
        self.push_undo_snapshot(i, label.to_string());
        let doc = &mut self.tabs[i].scene.session.document;
        let refused = |e: document::error::DxfError| e.to_string();
        let mut site_name = "<None>".to_string();
        let site = match (&s.site, &s.site_setup) {
            (Some(h), _) => {
                site_name = sites(doc).into_iter().find(|x| x.0 == *h).map(|x| x.1).unwrap_or_default();
                Some(*h)
            }
            (None, Some(p)) => {
                site_name = p.name.trim().to_string();
                Some(make_site(doc, p)?)
            }
            (None, None) => None,
        };
        let names = match &s.template {
            Some(t) => template_names(doc, t, &s.style_name, paths.len()),
            None => vec![String::new(); paths.len()],
        };
        let fallback = feature_line_layer(doc);
        // The site keeps different marks and ids for a drawn line and one
        // made from objects.
        let origin = match label {
            "DRAWFEATURELINE" => c3d::FeatureLineOrigin::Drawn,
            "CREATEFEATURELINES" => c3d::FeatureLineOrigin::FromObjects,
            _ => c3d::FeatureLineOrigin::Created,
        };
        for (k, (points, source_layer, _, closed)) in paths.iter().enumerate() {
            let layer = s.layer.clone().or_else(|| source_layer.clone()).unwrap_or_else(|| fallback.clone());
            if doc.layers.get(&layer).is_none() {
                let _ = doc.layers.add(document::tables::Layer::new(&layer));
            }
            let vertices: Vec<c3d::FeatureLineVertex> = points.iter().map(|(p, b, e)| c3d::FeatureLineVertex { point: Vector3::new(p.x, p.y, p.z), bulge: *b, elevation_point: *e }).collect();
            let name = names.get(k).map_or("", String::as_str);
            // A closed line is written closed, without its repeated first point.
            let repeated = vertices.len() > 3 && vertices.first().map(|v| (v.point.x, v.point.y)) == vertices.last().map(|v| (v.point.x, v.point.y));
            let vertices = if *closed && repeated { &vertices[..vertices.len() - 1] } else { &vertices[..] };
            c3d::add_feature_line_from(doc, site, name, vertices, *closed && repeated, Some(&layer), s.style, origin).map_err(refused)?;
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        Ok((paths.len(), site_name))
    }

    pub(in crate::app) fn on_feature_line_dialog(&mut self, message: M) -> Task<Message> {
        let i = self.active_tab;
        self.edit_feature_line_create(&message);
        // The weeded count follows the factors.
        if matches!(message, M::WeedAngle(_) | M::WeedGrade(_) | M::WeedLength(_) | M::WeedDistance(_) | M::WeedAngleValue(_) | M::WeedGradeValue(_) | M::WeedLengthValue(_) | M::WeedDistanceValue(_)) {
            self.count_weeded();
        }
        match message {
            M::Ok => return self.feature_line_ok(),
            M::AssignOk => return self.feature_line_assign_ok(),
            M::WeedOk => return self.feature_line_weed_ok(),
            M::ListPick(k) => {
                if let Some(l) = self.dialogs.feature_line_dialogs.list.as_mut() {
                    l.picked = k;
                }
            }
            M::ListRelative(b) => {
                if let Some(l) = self.dialogs.feature_line_dialogs.list.as_mut() {
                    l.relative = b;
                }
            }
            M::ListRelativeValue(v) => {
                if let Some(l) = self.dialogs.feature_line_dialogs.list.as_mut() {
                    l.relative_value = v;
                }
            }
            M::ListOk => return self.feature_line_list_ok(),
            M::ListPickDrawing => {
                // Back to the command's pick.
                let kind = self.dialogs.feature_line_dialogs.list.take().map(|l| l.kind);
                self.active_modal = None;
                if kind == Some(PickKind::Alignment) {
                    self.start_alignment_pick();
                } else if let Some(c) = self.tabs[i].active_cmd.as_ref() {
                    let (prompt, options) = (c.prompt(), c.options());
                    self.command_line.push_info(&prompt);
                    self.command_line.set_step_options(options);
                }
            }
            M::RowOn(k, b) => {
                if let Some(r) = self.dialogs.feature_line_dialogs.corridor.as_mut().and_then(|c| c.rows.get_mut(k)) {
                    r.on = b;
                }
            }
            M::AllOn(b) => {
                if let Some(c) = self.dialogs.feature_line_dialogs.corridor.as_mut() {
                    c.rows.iter_mut().for_each(|r| r.on = b);
                }
            }
            M::RowSite(k, v) | M::RowStyle(k, v) | M::RowLayer(k, v) => {
                if let Some(c) = self.dialogs.feature_line_dialogs.corridor.as_mut() {
                    let site = c.sites.iter().position(|s| *s == v);
                    let style = c.styles.iter().position(|s| *s == v);
                    if let Some(r) = c.rows.get_mut(k) {
                        if let (true, Some(s)) = (site.is_some() && c.layers.iter().all(|l| *l != v), site) {
                            r.site = s;
                        } else if let Some(s) = style {
                            r.style = s;
                        } else {
                            r.layer = v;
                        }
                    }
                }
            }
            M::Join(b) => {
                if let Some(c) = self.dialogs.feature_line_dialogs.corridor.as_mut() {
                    c.join = b;
                }
            }
            M::SettingsOpen | M::SettingsOk | M::SettingsCancel => {
                if let Some(c) = self.dialogs.feature_line_dialogs.corridor.as_mut() {
                    c.settings_open = matches!(message, M::SettingsOpen);
                }
            }
            M::SettingsDynamic(b) => {
                if let Some(c) = self.dialogs.feature_line_dialogs.corridor.as_mut() {
                    c.dynamic = b;
                }
            }
            M::SettingsSmoothing(b) => {
                if let Some(c) = self.dialogs.feature_line_dialogs.corridor.as_mut() {
                    c.smoothing = b;
                }
            }
            M::SettingsName(b) => {
                if let Some(c) = self.dialogs.feature_line_dialogs.corridor.as_mut() {
                    c.name_on = b;
                }
            }
            M::SettingsCodeSet(v) => {
                if let Some(c) = self.dialogs.feature_line_dialogs.corridor.as_mut() {
                    c.code_set_style = c.code_set_styles.iter().position(|s| *s == v).unwrap_or(0);
                }
            }
            M::Extract => return self.feature_line_extract(),
            M::Help(topic) => self.command_line.push_info(
                crate::t!(match topic {
                    "create" => "The feature lines take the site, name, style and layer set here; from objects, the objects can be erased, given elevations and weeded.",
                    "template" => "The name the feature lines take: text and property fields, the counter's format, start and increment.",
                    "assign" => "The elevations the new feature lines take: one elevation, or the surface's under each point.",
                    "weed" => "Vertices the factors find go: those where the line bends less than the angle and leaves a segment no longer than the length, and those closer than the 3D distance.",
                    "list" => "Pick one from the list, or from the drawing.",
                    "corridor" => "The corridor's feature lines selected become feature lines with the site, style and layer of their row.",
                    _ => "What the extracted feature lines keep.",
                })
                .as_ref(),
            ),
            M::DismissError => {}
            _ => {}
        }
        Task::none()
    }

    /// An edit in the Create Feature Lines window or a window over it.
    fn edit_feature_line_create(&mut self, message: &M) {
        if let Some(w) = self.dialogs.feature_line_dialogs.create.as_mut() {
            w.error = None;
            match message {
                M::Site(v) => w.site = w.sites.iter().position(|s| s == v).unwrap_or(w.site),
                M::NewSite => {
                    let name = std::iter::once("Site".to_string()).chain((1..).map(|n| format!("Site {n}"))).find(|n| !w.sites.iter().any(|t| t.eq_ignore_ascii_case(n))).unwrap_or_default();
                    let last = self.dialogs.feature_line_dialogs.last_site.clone();
                    w.site_props = last.map(|l| SitePropsWindow { tab: 0, name: name.clone(), error: None, ..l }).or(Some(SitePropsWindow {
                        tab: 0,
                        name,
                        description: Multiline::default(),
                        flatten: false,
                        elevation: "5.000".into(),
                        tessellation: "0.100".into(),
                        line_layer: "0".into(),
                        arc_layer: "0".into(),
                        spiral_layer: "0".into(),
                        next_auto: "1".into(),
                        next_manual: "1".into(),
                        error: None,
                    }));
                }
                M::NameOn(b) => w.name_on = *b,
                M::Style(v) => w.style = w.styles.iter().position(|s| s == v).unwrap_or(w.style),
                M::StyleOn(b) => w.style_on = *b,
                M::Layer(c) => w.layer_choice = *c,
                M::LayerName(v) => w.layer = v.clone(),
                M::LayerPickOpen => w.layer_pick = true,
                M::LayerPicked(v) => {
                    w.layer = v.clone();
                    w.layer_pick = false;
                }
                M::LayerPickCancel => w.layer_pick = false,
                M::Erase(b) => w.erase = *b,
                M::Assign(b) => w.assign = *b,
                M::Weed(b) => w.weed = *b,
                M::Profile(v) => {
                    w.profile = w.profiles.iter().position(|s| s == v).unwrap_or(w.profile);
                    w.profile_open = false;
                }
                M::ProfileListOpen => w.profile_open = !w.profile_open,
                M::MidOrdinate(v) => w.mid_ordinate = v.clone(),
                M::Spiral(v) => w.spiral = v.clone(),
                M::Dynamic(b) => w.dynamic = *b,
                M::TemplateOpen => w.template_edit = Some(w.template.clone()),
                M::TemplateCancel => w.template_edit = None,
                M::TemplateOk => {
                    if let Some(t) = w.template_edit.take() {
                        w.template = t;
                    }
                }
                M::TemplateField(v) => {
                    if let Some(t) = w.template_edit.as_mut() {
                        t.field = NAME_FIELDS.iter().position(|f| crate::t!(*f) == v.as_str()).unwrap_or(0);
                    }
                }
                M::TemplateInsert => {
                    if let Some(t) = w.template_edit.as_mut() {
                        t.name.push_str(&format!("<[{}(CP)]>", NAME_FIELDS[t.field]));
                    }
                }
                M::TemplateName(v) => {
                    if let Some(t) = w.template_edit.as_mut() {
                        t.name = v.clone();
                    }
                }
                M::TemplateDigits(v) => {
                    if let Some(t) = w.template_edit.as_mut() {
                        t.digits = NUMBER_STYLES.iter().position(|s| s == v).map_or(1, |k| k + 1);
                    }
                }
                M::TemplateStart(v) => {
                    if let Some(t) = w.template_edit.as_mut() {
                        t.start = v.clone();
                    }
                }
                M::TemplateIncrement(v) => {
                    if let Some(t) = w.template_edit.as_mut() {
                        t.increment = v.clone();
                    }
                }
                M::AssignMode(k) => {
                    if let Some(a) = w.assign_window.as_mut() {
                        a.mode = *k;
                    }
                }
                M::AssignElevation(v) => {
                    if let Some(a) = w.assign_window.as_mut() {
                        a.elevation = v.clone();
                    }
                }
                M::AssignSurface(v) => {
                    if let Some(a) = w.assign_window.as_mut() {
                        a.surface = a.surfaces.iter().position(|s| s == v).unwrap_or(a.surface);
                    }
                }
                M::AssignGradeBreaks(b) => {
                    if let Some(a) = w.assign_window.as_mut() {
                        a.grade_breaks = *b;
                    }
                }
                M::AssignRelative(b) => {
                    if let Some(a) = w.assign_window.as_mut() {
                        a.relative = *b;
                    }
                }
                M::AssignRelativeValue(v) => {
                    if let Some(a) = w.assign_window.as_mut() {
                        a.relative_value = v.clone();
                    }
                }
                M::WeedAngle(b) | M::WeedGrade(b) | M::WeedLength(b) | M::WeedDistance(b) => {
                    if let Some(x) = w.weed_window.as_mut() {
                        match message {
                            M::WeedAngle(_) => x.angle_on = *b,
                            M::WeedGrade(_) => x.grade_on = *b,
                            M::WeedLength(_) => x.length_on = *b,
                            _ => x.distance_on = *b,
                        }
                    }
                }
                M::WeedAngleValue(v) | M::WeedGradeValue(v) | M::WeedLengthValue(v) | M::WeedDistanceValue(v) => {
                    if let Some(x) = w.weed_window.as_mut() {
                        match message {
                            M::WeedAngleValue(_) => x.angle = v.clone(),
                            M::WeedGradeValue(_) => x.grade = v.clone(),
                            M::WeedLengthValue(_) => x.length = v.clone(),
                            _ => x.distance = v.clone(),
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Site Properties over Create Feature Lines (the parcel window's
    /// page): its edits.
    pub(in crate::app) fn feature_line_site_message(&mut self, message: &PM) -> bool {
        let Some(w) = self.dialogs.feature_line_dialogs.create.as_mut() else { return false };
        if w.site_props.is_none() {
            return false;
        }
        match message {
            PM::SiteCancel => w.site_props = None,
            PM::SiteApply => {
                if let Some(p) = w.site_props.as_mut() {
                    p.error = crate::app::commands::parcels::site_error(p, w.sites.iter().any(|t| t.eq_ignore_ascii_case(p.name.trim())));
                    if p.error.is_none() {
                        self.dialogs.feature_line_dialogs.last_site = Some(p.clone());
                    }
                }
            }
            PM::SiteOk => {
                if let Some(p) = w.site_props.as_mut() {
                    let name = p.name.trim().to_string();
                    p.error = crate::app::commands::parcels::site_error(p, w.sites.iter().any(|t| t.eq_ignore_ascii_case(&name)));
                    if p.error.is_none() {
                        p.name = name.clone();
                        let setup = w.site_props.take().unwrap_or_else(|| unreachable!());
                        self.dialogs.feature_line_dialogs.last_site = Some(setup.clone());
                        self.dialogs.feature_line_dialogs.site_setups.push(setup);
                        w.sites.push(name);
                        w.site = w.sites.len() - 1;
                    }
                }
            }
            m => {
                if let Some(p) = w.site_props.as_mut() {
                    crate::app::commands::parcels::site_field(p, m);
                }
            }
        }
        true
    }

    fn count_weeded(&mut self) {
        let d = &mut self.dialogs.feature_line_dialogs;
        let Some(x) = d.create.as_mut().and_then(|w| w.weed_window.as_mut()) else { return };
        let total: usize = d.paths.iter().map(|p| p.0.len()).sum();
        let kept: usize = d.paths.iter().map(|p| weed(&p.0, x).len()).sum();
        x.weeded = (total - kept, total);
    }

    fn open_weed(&mut self, alignment: bool) {
        // The drawing's weed settings, written with its precisions, unit
        // and angle format (measured: metric template 000.5000 (d), 0.20%,
        // 10.000m, 0.100m; a feet drawing 0.5000 (d), 0.010%, 5.0000',
        // 0.1000'); from an alignment the angle is off.
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let s = c3d::weed_settings(doc).unwrap_or(c3d::WeedSettings { angle_on: true, angle: 0.5f64.to_radians(), grade_on: true, grade: 0.002, length_on: true, length: 10.0, distance_on: true, distance: 0.1 });
        let p = c3d::ambient_precision(doc);
        let unit = crate::modules::civil::point_alignment::unit_mark(doc.header.insertion_units);
        let (distance, grade, angle) = (p.distance.map_or(3, |v| v as usize), p.grade.map_or(2, |v| v as usize), p.angle.map_or(4, |v| v as usize));
        let width = if p.angle_format == Some(2708) { 4 + angle } else { 0 };
        let d = &mut self.dialogs.feature_line_dialogs;
        let Some(w) = d.create.as_mut() else { return };
        w.weed_window = Some(WeedWindow {
            angle_on: s.angle_on,
            angle: format!("{:0width$.angle$} (d)", s.angle.to_degrees()),
            angle_enabled: !alignment,
            grade_on: s.grade_on,
            grade: format!("{:.grade$}%", s.grade * 100.0),
            length_on: s.length_on,
            length: format!("{:.distance$}{unit}", s.length),
            distance_on: s.distance_on,
            distance: format!("{:.distance$}{unit}", s.distance),
            weeded: (0, 0),
        });
        self.count_weeded();
    }

    fn feature_line_ok(&mut self) -> Task<Message> {
        let Some(w) = self.dialogs.feature_line_dialogs.create.clone() else { return Task::none() };
        if w.style_on && w.styles.is_empty() {
            if let Some(w) = self.dialogs.feature_line_dialogs.create.as_mut() {
                w.error = Some(crate::t!("The drawing has no feature line style.").into_owned());
            }
            return Task::none();
        }
        match w.form {
            FeatureLineForm::Draw => {
                let settings = match self.window_settings() {
                    Ok(s) => s,
                    Err(_) => return Task::none(),
                };
                self.dialogs.feature_line_dialogs.pending = Some(settings);
                self.dialogs.feature_line_dialogs.create = None;
                self.active_modal = None;
                let i = self.active_tab;
                let doc = &self.tabs[i].scene.session.document;
                let surfaces = doc.entities().filter_map(arch).any(|a| a.dxf_name == "AECC_TIN_SURFACE");
                let unit = crate::modules::civil::point_alignment::unit_mark(doc.header.insertion_units);
                let c = fl::DrawFeatureLineCommand::new(surfaces, unit, places(doc));
                self.command_line.push_info(&c.prompt());
                self.command_line.set_step_options(c.options());
                self.tabs[i].active_cmd = Some(Box::new(c));
                Task::none()
            }
            FeatureLineForm::Objects if w.assign => {
                let i = self.active_tab;
                let doc = &self.tabs[i].scene.session.document;
                let surfaces: Vec<String> = doc.entities().filter_map(|e| crate::modules::civil::point_surface::Surface::of(e, doc)).map(|s| s.name).collect();
                if let Some(w) = self.dialogs.feature_line_dialogs.create.as_mut() {
                    // Measured: From surface when the drawing has one.
                    let mode = if surfaces.is_empty() { 0 } else { 2 };
                    w.assign_window = Some(AssignWindow { mode, elevation: "0.000".into(), surfaces, surface: 0, grade_breaks: true, relative: false, relative_value: "0.000".into() });
                }
                Task::none()
            }
            FeatureLineForm::Objects if w.weed => {
                self.open_weed(false);
                Task::none()
            }
            FeatureLineForm::Objects => self.finish_objects(),
            FeatureLineForm::Alignment => {
                let paths = match self.alignment_path() {
                    Some(p) => vec![p],
                    None => return Task::none(),
                };
                self.dialogs.feature_line_dialogs.paths = paths;
                if w.weed {
                    self.open_weed(true);
                    return Task::none();
                }
                self.finish_alignment()
            }
        }
    }

    fn feature_line_assign_ok(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let Some(a) = self.dialogs.feature_line_dialogs.create.as_ref().and_then(|w| w.assign_window.clone()) else { return Task::none() };
        let doc = &self.tabs[i].scene.session.document;
        let surface = (a.mode == 2).then(|| doc.entities().filter_map(|e| crate::modules::civil::point_surface::Surface::of(e, doc)).nth(a.surface)).flatten();
        let lift = if a.relative { number(&a.relative_value).unwrap_or(0.0) } else { 0.0 };
        let z = number(&a.elevation);
        if a.mode == 0 && z.is_none() {
            if let Some(w) = self.dialogs.feature_line_dialogs.create.as_mut() {
                w.error = Some(crate::t!("Enter a number.").into_owned());
            }
            return Task::none();
        }
        let d = &mut self.dialogs.feature_line_dialogs;
        for (points, _, three_d, _) in d.paths.iter_mut() {
            match &surface {
                Some(s) => {
                    let mut out: Vec<Pt> = Vec::new();
                    for (k, (p, b, e)) in points.iter().enumerate() {
                        let at = |q: DVec2| s.elevation(q).map_or(0.0, |z| z + lift);
                        out.push((DVec3::new(p.x, p.y, at(p.truncate())), *b, *e));
                        // The surface's grade breaks along a straight segment.
                        if a.grade_breaks && *b == 0.0 {
                            if let Some((q, _, _)) = points.get(k + 1) {
                                let (u, v) = (p.truncate(), q.truncate());
                                let mut cuts: Vec<f64> = Vec::new();
                                for t in &s.triangles {
                                    for e in 0..3 {
                                        let (m, n) = (t[e].truncate(), t[(e + 1) % 3].truncate());
                                        let (r, sdir) = (v - u, n - m);
                                        let den = r.perp_dot(sdir);
                                        if den.abs() < 1e-12 {
                                            continue;
                                        }
                                        let f = (m - u).perp_dot(sdir) / den;
                                        let g = (m - u).perp_dot(r) / den;
                                        if f > 1e-6 && f < 1.0 - 1e-6 && (-1e-9..=1.0 + 1e-9).contains(&g) {
                                            cuts.push(f);
                                        }
                                    }
                                }
                                cuts.sort_by(f64::total_cmp);
                                cuts.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
                                for f in cuts {
                                    let c = u.lerp(v, f);
                                    // Measured: grade breaks are elevation points.
                                    out.push((DVec3::new(c.x, c.y, at(c)), 0.0, true));
                                }
                            }
                        }
                    }
                    *points = out;
                }
                // Measured: an elevation leaves 3D polylines as they are.
                None if *three_d => {}
                None => points.iter_mut().for_each(|p| p.0.z = z.unwrap_or(0.0)),
            }
        }
        if let Some(w) = d.create.as_mut() {
            w.assign_window = None;
        }
        if d.create.as_ref().is_some_and(|w| w.weed) {
            self.open_weed(false);
            return Task::none();
        }
        self.finish_objects()
    }

    fn feature_line_weed_ok(&mut self) -> Task<Message> {
        let d = &mut self.dialogs.feature_line_dialogs;
        let Some(x) = d.create.as_mut().and_then(|w| w.weed_window.take()) else { return Task::none() };
        for p in d.paths.iter_mut() {
            p.0 = weed(&p.0, &x);
        }
        if d.create.as_ref().is_some_and(|w| w.form == FeatureLineForm::Alignment) {
            return self.finish_alignment();
        }
        self.finish_objects()
    }

    fn finish_objects(&mut self) -> Task<Message> {
        let settings = match self.window_settings() {
            Ok(s) => s,
            Err(_) => return Task::none(),
        };
        let erase = self.dialogs.feature_line_dialogs.create.as_ref().is_some_and(|w| w.erase);
        let paths = std::mem::take(&mut self.dialogs.feature_line_dialogs.paths);
        match self.write_feature_lines(&settings, &paths, "CREATEFEATURELINES") {
            Ok((n, site)) => {
                if erase {
                    let i = self.active_tab;
                    let doc = &mut self.tabs[i].scene.session.document;
                    for h in std::mem::take(&mut self.dialogs.feature_line_dialogs.sources) {
                        doc.remove_entity(h);
                    }
                    self.tabs[i].scene.bump_geometry();
                }
                self.dialogs.feature_line_dialogs.create = None;
                self.active_modal = None;
                // Measured: one line reads "Feature line added to site:  Site".
                if n == 1 {
                    self.fl_report(&crate::tf!("Feature line added to site:  {}", site));
                } else {
                    self.fl_report(&crate::tf!("{} feature lines added to site:  {}", n, site));
                }
            }
            Err(e) => {
                self.dialogs.feature_line_dialogs.paths = paths;
                if let Some(w) = self.dialogs.feature_line_dialogs.create.as_mut() {
                    w.error = Some(e);
                }
            }
        }
        Task::none()
    }

    fn finish_alignment(&mut self) -> Task<Message> {
        let settings = match self.window_settings() {
            Ok(s) => s,
            Err(_) => return Task::none(),
        };
        let paths = std::mem::take(&mut self.dialogs.feature_line_dialogs.paths);
        match self.write_feature_lines(&settings, &paths, "CREATEFEATURELINEFROMALIGN") {
            Ok(_) => {
                self.dialogs.feature_line_dialogs.create = None;
                self.active_modal = None;
            }
            Err(e) => {
                if let Some(w) = self.dialogs.feature_line_dialogs.create.as_mut() {
                    w.error = Some(e);
                }
            }
        }
        Task::none()
    }

    /// The alignment's line: PIs at its geometry points (a curve one arc,
    /// a spiral along its solved points), the profile's elevations there,
    /// and elevation points at the profile's breaks and along its vertical
    /// curves no farther apart than the mid-ordinate allows.
    fn alignment_path(&mut self) -> Option<Path> {
        use document::classes::aec::civil::AlignmentPiece;
        let i = self.active_tab;
        let d = &self.dialogs.feature_line_dialogs;
        let w = d.create.as_ref()?;
        let doc = &self.tabs[i].scene.session.document;
        let a = arch(doc.get_entity(d.alignment?)?)?;
        let start = a.alignment_start_station().unwrap_or(0.0);
        let near = |p: DVec2, q: DVec2| p.distance(q) <= 1e-6;
        let mut plan: Vec<(DVec2, f64)> = Vec::new();
        for (kind, curvature, points) in a.alignment_pieces_with_curvature() {
            let mut piece: Vec<[f64; 2]> = Vec::new();
            for p in points {
                if piece.last().is_none_or(|q| !near(DVec2::from(*q), DVec2::new(p.x, p.y))) {
                    piece.push([p.x, p.y]);
                }
            }
            let Some(&last) = piece.last() else { continue };
            if piece.len() < 2 {
                continue;
            }
            let sweeps = crate::modules::civil::point_intersect::piece_sweeps(kind, curvature, &piece);
            let (pts, bulges): (Vec<[f64; 2]>, Vec<f64>) = match kind {
                AlignmentPiece::Line => (vec![piece[0], last], vec![0.0]),
                AlignmentPiece::Curve => (vec![piece[0], last], vec![(sweeps.iter().sum::<f64>() / 4.0).tan()]),
                AlignmentPiece::Spiral => (piece.clone(), sweeps.iter().map(|s| (s / 4.0).tan()).collect()),
            };
            for (k, q) in pts.iter().enumerate() {
                let (q, b) = (DVec2::from(*q), bulges.get(k).copied().unwrap_or(0.0));
                match plan.last_mut() {
                    Some(v) if near(v.0, q) => v.1 = b,
                    _ => plan.push((q, b)),
                }
            }
        }
        let pvis = d.profiles.get(w.profile).cloned();
        let m = number(&w.mid_ordinate).unwrap_or(0.1).max(1e-6);
        let elev = |s: f64| pvis.as_ref().and_then(|p| crate::modules::civil::point_alignment::profile_elevation(p, s)).unwrap_or(0.0);
        // The stations where the profile breaks: its PVIs, and along a
        // vertical curve chords whose mid-ordinate stays under `m`.
        let mut breaks: Vec<f64> = Vec::new();
        if let Some(p) = &pvis {
            for k in 0..p.len() {
                let (s, _, l) = p[k];
                if l > 0.0 && k > 0 && k + 1 < p.len() {
                    let g = (p[k].1 - p[k - 1].1) / (p[k].0 - p[k - 1].0) - (p[k + 1].1 - p[k].1) / (p[k + 1].0 - p[k].0);
                    let n = if g.abs() > 1e-12 { (l / (8.0 * l * m / g.abs()).sqrt()).ceil().max(1.0) as usize } else { 1 };
                    breaks.extend((0..=n).map(|j| s - l / 2.0 + l * j as f64 / n as f64));
                } else {
                    breaks.push(s);
                }
            }
        }
        breaks.sort_by(f64::total_cmp);
        let mut out: Vec<Pt> = Vec::new();
        let mut station = start;
        for k in 0..plan.len() {
            let (a, bulge) = plan[k];
            out.push((a.extend(elev(station)), bulge, false));
            let Some(&(b, _)) = plan.get(k + 1) else { break };
            let chord = a.distance(b);
            let len = if bulge == 0.0 {
                chord
            } else {
                let sweep = 4.0 * bulge.atan();
                chord / (2.0 * (sweep / 2.0).sin()).abs() * sweep.abs()
            };
            // Elevation points split the segment (an arc into arcs).
            let (mut from, mut done, mut rest) = (a, 0.0, bulge);
            for s in breaks.iter().copied().filter(|s| *s > station + 1e-6 && *s < station + len - 1e-6) {
                let (p, b1, b2) = split_arc(from, b, rest, (s - station - done) / (len - done));
                if let Some(x) = out.last_mut() {
                    x.1 = b1;
                }
                out.push((p.extend(elev(s)), b2, true));
                (from, done, rest) = (p, s - station, b2);
            }
            station += len;
        }
        // The last point keeps no bulge.
        if let Some(x) = out.last_mut() {
            x.1 = 0.0;
        }
        Some((out, None, false, false))
    }

    fn feature_line_list_ok(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let Some(l) = self.dialogs.feature_line_dialogs.list.take() else { return Task::none() };
        self.active_modal = None;
        let picked = self.dialogs.feature_line_dialogs.list_items.get(l.picked).copied();
        match l.kind {
            PickKind::Alignment => {
                if let Some(h) = picked {
                    self.dialogs.feature_line_dialogs.alignment = Some(h);
                    self.open_feature_line_create(FeatureLineForm::Alignment);
                }
            }
            PickKind::Surface => {
                let doc = &self.tabs[i].scene.session.document;
                let at = self.dialogs.feature_line_dialogs.surface_at;
                let s = picked.and_then(|h| doc.get_entity(h)).and_then(|e| crate::modules::civil::point_surface::Surface::of(e, doc));
                self.dialogs.feature_line_dialogs.last_surface = s.as_ref().map(|s| s.handle);
                let lift = if l.relative { number(&l.relative_value).unwrap_or(0.0) } else { 0.0 };
                if let Some(s) = s {
                    let z = s.elevation(at).unwrap_or(0.0) + lift;
                    return self.answer_feature_line_command(format!("{}{}\t{}", fl::SURFACE_ANSWER, s.name, z));
                }
            }
            PickKind::FeatureLine => {
                if let Some(h) = picked {
                    return self.answer_feature_line_command(format!("{}{:X}", fl::NAME_ANSWER, h.value()));
                }
            }
        }
        Task::none()
    }

    /// An answer from a list window to the command waiting on it.
    fn answer_feature_line_command(&mut self, text: String) -> Task<Message> {
        let i = self.active_tab;
        // The result prints the command's next prompt.
        let r = self.tabs[i].active_cmd.as_mut().and_then(|c| c.on_text_input(&text));
        r.map_or_else(Task::none, |r| self.apply_cmd_result(r))
    }

    fn start_alignment_pick(&mut self) {
        let i = self.active_tab;
        let c = fl::AlignmentPickCommand::default();
        self.command_line.push_info(&c.prompt());
        self.tabs[i].active_cmd = Some(Box::new(c));
    }

    fn open_list(&mut self, kind: PickKind, items: Vec<(Handle, String, String)>) {
        let d = &mut self.dialogs.feature_line_dialogs;
        d.list_items = items.iter().map(|x| x.0).collect();
        d.list = Some(PickListWindow { kind, items: items.into_iter().map(|x| (x.1, x.2)).collect(), picked: 0, relative: false, relative_value: "0.000".into() });
        self.active_modal = Some(ModalKind::FeatureLineList);
    }

    /// The corridors' feature lines: (corridor, code, runs, style).
    fn corridor_lines(&self) -> Vec<CorridorLine> {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let mut out = Vec::new();
        for e in doc.entities() {
            let Some(a) = arch(e).filter(|a| a.dxf_name == "AECC_CORRIDOR") else { continue };
            let codes = a.corridor_point_codes();
            // Body handles: a null, the corridor style, the code set style,
            // then one feature line style per code, in code order.
            let styles: Vec<Handle> = a
                .decode()
                .handles
                .iter()
                .skip(3)
                .map_while(|h| matches!(doc.objects.get(&Handle::new(*h)), Some(document::objects::ObjectType::Civil(o)) if o.dxf_name == "AECC_FEATURELINE_STYLE").then_some(Handle::new(*h)))
                .collect();
            for groups in a.corridor_baselines() {
                for (c, group) in groups.into_iter().enumerate() {
                    let runs: Vec<Vec<Vector3>> = group.into_iter().map(|run| run.into_iter().map(|(_, p)| p).collect::<Vec<_>>()).filter(|r: &Vec<Vector3>| r.len() >= 2).collect();
                    if runs.is_empty() {
                        continue;
                    }
                    let code = codes.get(c).cloned().unwrap_or_default();
                    let style = (styles.len() == codes.len()).then(|| styles.get(c).copied()).flatten();
                    out.push(CorridorLine { corridor: e.common().handle, code, runs, style });
                }
            }
        }
        out
    }

    /// The corridor selection answered: the window with the lines picked.
    fn corridor_picked(&mut self, rest: &str) {
        let i = self.active_tab;
        let mut words = rest.split_whitespace();
        let mode = words.next().unwrap_or("All");
        let ids: Vec<String> = words.map(str::to_string).collect();
        let all = self.corridor_lines();
        let doc = &self.tabs[i].scene.session.document;
        let polygon = |h: &str| -> Option<Vec<DVec2>> {
            let e = doc.get_entity(Handle::new(u64::from_str_radix(h, 16).ok()?))?;
            let pts = crate::app::civil::vertices(e).ok()?;
            Some(pts.into_iter().map(|p| DVec2::new(p.0.x, p.0.y)).collect())
        };
        let inside = |poly: &[DVec2], p: DVec2| {
            let mut c = false;
            for k in 0..poly.len() {
                let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
                if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
                    c = !c;
                }
            }
            c
        };
        let lines: Vec<CorridorLine> = match mode {
            "Lines" => all.into_iter().filter(|l| ids.iter().any(|id| *id == format!("{:X}:{}", l.corridor.value(), l.code))).collect(),
            "Regions" => all.into_iter().filter(|l| ids.iter().any(|id| *id == format!("{:X}", l.corridor.value()))).collect(),
            "Polygons" => {
                let polys: Vec<Vec<DVec2>> = ids.iter().filter_map(|h| polygon(h)).collect();
                all.into_iter()
                    .filter_map(|mut l| {
                        let mut runs = Vec::new();
                        for r in &l.runs {
                            let mut cur: Vec<Vector3> = Vec::new();
                            for p in r {
                                if polys.iter().any(|poly| inside(poly, DVec2::new(p.x, p.y))) {
                                    cur.push(*p);
                                } else if cur.len() >= 2 {
                                    runs.push(std::mem::take(&mut cur));
                                } else {
                                    cur.clear();
                                }
                            }
                            if cur.len() >= 2 {
                                runs.push(cur);
                            }
                        }
                        l.runs = runs;
                        (!l.runs.is_empty()).then_some(l)
                    })
                    .collect()
            }
            _ => all,
        };
        if lines.is_empty() {
            return;
        }
        let found = sites(doc);
        let mut site_names = vec!["<None>".to_string()];
        site_names.extend(found.iter().map(|s| s.1.clone()));
        let styles = feature_line_styles(doc);
        let style_names: Vec<String> = styles.iter().map(|s| s.0.clone()).collect();
        let layer = feature_line_layer(doc);
        let mut layers: Vec<String> = doc.layers.iter().map(|l| l.name.clone()).collect();
        if !layers.contains(&layer) {
            layers.push(layer.clone());
        }
        layers.sort_by_key(|l| l.to_lowercase());
        let rows = lines
            .iter()
            .map(|l| CorridorRow {
                code: l.code.clone(),
                side: String::new(),
                runs: l.runs.len(),
                on: true,
                // Measured: <None>, the code set's style, the feature line layer.
                site: 0,
                style: l.style.and_then(|h| styles.iter().position(|s| s.1 == h)).unwrap_or(0),
                layer: layer.clone(),
            })
            .collect();
        let d = &mut self.dialogs.feature_line_dialogs;
        d.sites = std::iter::once(None).chain(found.iter().map(|s| Some(s.0))).collect();
        d.styles = styles.iter().map(|s| s.1).collect();
        d.corridor_lines = lines;
        d.corridor = Some(CorridorWindow {
            rows,
            sites: site_names,
            styles: style_names,
            layers,
            join: false,
            settings_open: false,
            dynamic: true,
            smoothing: true,
            name_on: false,
            template: "FL - <[Corridor Name]> - <[Code]> - <[Next Counter(CP)]>".into(),
            code_set_styles: vec!["All Codes".into()],
            code_set_style: 0,
        });
        self.active_modal = Some(ModalKind::FeatureLineCorridor);
    }

    fn feature_line_extract(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let Some(w) = self.dialogs.feature_line_dialogs.corridor.clone() else { return Task::none() };
        let lines = self.dialogs.feature_line_dialogs.corridor_lines.clone();
        let site_handles = self.dialogs.feature_line_dialogs.sites.clone();
        let styles = self.dialogs.feature_line_dialogs.styles.clone();
        self.push_undo_snapshot(i, "FEATURELINESFROMCORRIDOR".to_string());
        let doc = &mut self.tabs[i].scene.session.document;
        let mut messages = Vec::new();
        for (row, line) in w.rows.iter().zip(&lines) {
            if !row.on {
                continue;
            }
            let site = site_handles.get(row.site).copied().flatten();
            let style = styles.get(row.style).map_or(c3d::FeatureLineStyle::None, |h| c3d::FeatureLineStyle::Style(*h));
            if doc.layers.get(&row.layer).is_none() {
                let _ = doc.layers.add(document::tables::Layer::new(&row.layer));
            }
            for run in &line.runs {
                let vertices: Vec<c3d::FeatureLineVertex> = run.iter().map(|p| c3d::FeatureLineVertex { point: *p, bulge: 0.0, elevation_point: false }).collect();
                match c3d::add_feature_line_with(doc, site, "", &vertices, Some(&row.layer), style) {
                    Ok(_) => {
                        let name = w.sites.get(row.site).cloned().unwrap_or_default();
                        messages.push(crate::tf!("Feature line added to site: {}", name).into_owned());
                        // Measured: the code in angle brackets.
                        messages.push(crate::tf!("Grading feature line is created from {}", format!("<{}>", line.code)).into_owned());
                    }
                    Err(e) => messages.push(e.to_string()),
                }
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        self.dialogs.feature_line_dialogs.corridor = None;
        self.active_modal = None;
        for m in messages {
            self.fl_report(&m);
        }
        Task::none()
    }

    /// The feature line commands' steps handed to the app while their
    /// command goes on (Surface's list, Name's list, an offset written).
    pub(in crate::app) fn feature_line_dispatch(&mut self, cmd: &str) -> Option<Task<Message>> {
        let i = self.active_tab;
        if let Some(rest) = cmd.strip_prefix(fl::DRAW_SURFACE) {
            let mut n = rest.split_whitespace().filter_map(|v| v.parse::<f64>().ok());
            let at = DVec2::new(n.next().unwrap_or(0.0), n.next().unwrap_or(0.0));
            self.dialogs.feature_line_dialogs.surface_at = at;
            let doc = &self.tabs[i].scene.session.document;
            let found: Vec<crate::modules::civil::point_surface::Surface> = doc.entities().filter_map(|e| crate::modules::civil::point_surface::Surface::of(e, doc)).collect();
            // The rise's SUrface takes the surface chosen last (measured:
            // "Surface:  EG" with no window).
            if rest.trim_end().ends_with("auto") {
                let last = self.dialogs.feature_line_dialogs.last_surface;
                if let Some(s) = found.iter().find(|s| Some(s.handle) == last).or(found.first()) {
                    let answer = format!("{}{}\t{}", fl::SURFACE_ANSWER, s.name, s.elevation(at).unwrap_or(0.0));
                    return Some(self.answer_feature_line_command(answer));
                }
            }
            let items: Vec<(Handle, String, String)> = found.into_iter().map(|s| (s.handle, s.name, String::new())).collect();
            self.open_list(PickKind::Surface, items);
            return Some(Task::none());
        }
        if cmd == fl::OFFSET_NAME {
            let doc = &self.tabs[i].scene.session.document;
            let items: Vec<(Handle, String, String)> = doc
                .entities()
                .filter(|e| arch(e).is_some_and(|a| a.dxf_name == "AECC_FEATURE_LINE"))
                .map(|e| (e.common().handle, arch(e).and_then(|a| a.feature_line_name()).map(|n| n.0).unwrap_or_default(), String::new()))
                .collect();
            self.open_list(PickKind::FeatureLine, items);
            return Some(Task::none());
        }
        if let Some(rest) = cmd.strip_prefix(fl::OFFSET_DONE) {
            self.offset_written(rest.trim());
            if let Some(c) = self.tabs[i].active_cmd.as_ref() {
                let (prompt, options) = (c.prompt(), c.options());
                self.command_line.push_info(&prompt);
                self.command_line.set_step_options(options);
            }
            return Some(Task::none());
        }
        None
    }

    /// An offset line: the source's site, style and layer (or the current
    /// layer), unnamed (measured).
    fn offset_written(&mut self, rest: &str) {
        let i = self.active_tab;
        let mut parts = rest.splitn(3, ' ');
        let (Some(src), Some(layer_mode), Some(body)) = (parts.next(), parts.next(), parts.next()) else { return };
        let Ok(src) = u64::from_str_radix(src, 16).map(Handle::new) else { return };
        let closed = body.ends_with("closed");
        let points: Vec<(DVec3, f64)> = body
            .trim_end_matches("closed")
            .split(';')
            .filter_map(|p| {
                let v: Vec<f64> = p.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                (v.len() == 4).then(|| (DVec3::new(v[0], v[1], v[2]), v[3]))
            })
            .collect();
        let doc = &self.tabs[i].scene.session.document;
        let Some(e) = doc.get_entity(src) else { return };
        let mut layer = if layer_mode == "C" { doc.header.current_layer_name.clone() } else { e.common().layer.clone() };
        if layer.is_empty() {
            layer = "0".into();
        }
        let (site, style) = match arch(e).filter(|a| a.dxf_name == "AECC_FEATURE_LINE") {
            Some(a) => {
                let refs = a.decode().handles;
                let container = refs.get(1).copied().unwrap_or(0);
                let owner = match doc.objects.get(&Handle::new(container)) {
                    Some(document::objects::ObjectType::Civil(o)) => Some(o.owner),
                    _ => None,
                };
                let site = owner.filter(|o| sites(doc).iter().any(|s| s.0 == *o));
                let style = refs.get(4).copied().filter(|h| *h != 0).map_or(c3d::FeatureLineStyle::None, |h| c3d::FeatureLineStyle::Style(Handle::new(h)));
                (site, style)
            }
            None => (None, c3d::FeatureLineStyle::None),
        };
        self.push_undo_snapshot(i, "OFFSETFEATURE".to_string());
        let doc = &mut self.tabs[i].scene.session.document;
        let vertices: Vec<c3d::FeatureLineVertex> = points.iter().map(|(p, b)| c3d::FeatureLineVertex { point: Vector3::new(p.x, p.y, p.z), bulge: *b, elevation_point: false }).collect();
        let written = if closed && vertices.len() > 2 { c3d::add_closed_feature_line(doc, site, "", &vertices, Some(&layer), style) } else { c3d::add_feature_line_with(doc, site, "", &vertices, Some(&layer), style) };
        match written {
            Ok(_) => {
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                self.refresh_properties();
            }
            Err(e) => self.command_line.push_error(&e.to_string()),
        }
    }
}

/// The drawing's ambient precisions, the template's where it keeps none.
fn places(doc: &document::Document) -> fl::Places {
    let p = c3d::ambient_precision(doc);
    let d = fl::Places::default();
    let get = |v: Option<u32>, or: usize| v.map_or(or, |v| v as usize);
    fl::Places { distance: get(p.distance, d.distance), elevation: get(p.elevation, d.elevation), grade: get(p.grade, d.grade), slope: get(p.slope, d.slope) }
}

fn start_draw(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.dialogs.feature_line_dialogs.alignment = None;
    app.open_feature_line_create(FeatureLineForm::Draw);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["DRAWFEATURELINE"], start_draw));

fn start_from_align(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.start_alignment_pick();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["CREATEFEATURELINEFROMALIGN"], start_from_align));

fn start_from_corridor(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let lines = app.corridor_lines();
    if lines.is_empty() {
        // Measured: a message box.
        app.palettes.traverse_notice = Some(("Create Feature Line from Corridor", crate::t!("There are no corridors in the current drawing.").into_owned(), 1));
        app.active_modal = Some(ModalKind::TraverseNotice);
        return Some(app.finish_dispatch(command_text));
    }
    let i = app.active_tab;
    let picks = lines.into_iter().map(|l| (l.corridor, l.code, l.runs.into_iter().map(|r| r.into_iter().map(|p| DVec2::new(p.x, p.y)).collect()).collect())).collect();
    let c = fl::CorridorFeatureLinePickCommand::new(picks);
    app.command_line.push_info(&c.prompt());
    app.command_line.set_step_options(c.options());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["FEATURELINESFROMCORRIDOR"], start_from_corridor));

fn start_offset(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let i = app.active_tab;
    let doc = &app.tabs[i].scene.session.document;
    let paths = doc
        .entities()
        .filter(|e| arch(e).is_some_and(|a| a.dxf_name == "AECC_FEATURE_LINE"))
        .filter_map(|e| fl::feature_line_path(doc, e.common().handle).map(|p| (e.common().handle, p)))
        .collect();
    let mut c = fl::OffsetFeatureCommand::remembered(paths);
    c.named = doc.entities().filter_map(arch).any(|a| a.dxf_name == "AECC_FEATURE_LINE" && a.feature_line_name().is_some_and(|n| !n.0.is_empty()));
    c.places = places(doc);
    let memory = c.memory();
    app.command_line.push_info(&if memory.current_layer { crate::t!("Offset layer = Current") } else { crate::t!("Offset layer = Source") });
    app.command_line.push_info(&c.prompt());
    app.command_line.set_step_options(c.options());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["OFFSETFEATURE"], start_offset));

fn draw_done(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let i = app.active_tab;
    app.tabs[i].active_cmd = None;
    let body = command_text[fl::DRAW_DONE.len()..].trim();
    // Close already ends the points on the first one.
    let closed = body.ends_with("closed");
    let points: Vec<Pt> = body
        .trim_end_matches("closed")
        .split(';')
        .filter_map(|p| {
            let v: Vec<f64> = p.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            (v.len() == 4).then(|| (DVec3::new(v[0], v[1], v[2]), v[3], false))
        })
        .collect();
    if let Some(s) = app.dialogs.feature_line_dialogs.pending.take() {
        if let Err(e) = app.write_feature_lines(&s, &[(points, None, false, closed)], "DRAWFEATURELINE") {
            app.command_line.push_error(&e);
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: fl::DRAW_DONE, start: draw_done });

fn align_picked(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let i = app.active_tab;
    app.tabs[i].active_cmd = None;
    let rest = command_text[fl::ALIGNMENT_PICKED.len()..].trim();
    match u64::from_str_radix(rest, 16) {
        Ok(h) => {
            app.dialogs.feature_line_dialogs.alignment = Some(Handle::new(h));
            app.open_feature_line_create(FeatureLineForm::Alignment);
        }
        Err(_) => {
            let doc = &app.tabs[i].scene.session.document;
            let items: Vec<(Handle, String, String)> = doc
                .entities()
                .filter_map(|e| arch(e).filter(|a| a.dxf_name == "AECC_ALIGNMENT").map(|a| (e.common().handle, a.alignment_name().unwrap_or_default(), String::new())))
                .collect();
            app.open_list(PickKind::Alignment, items);
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: fl::ALIGNMENT_PICKED, start: align_picked });

fn corridor_picked(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let i = app.active_tab;
    app.tabs[i].active_cmd = None;
    app.corridor_picked(&command_text[fl::CORRIDOR_PICKED.len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: fl::CORRIDOR_PICKED, start: corridor_picked });
