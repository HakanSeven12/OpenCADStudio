//! The Parcel menu: Parcel Creation Tools (the Parcel Layout Tools pallet
//! and its command line), Create Parcel from Objects and Create Right of
//! Way, with their windows.

use document::classes::civil as c3d;
use document::types::Vector2;
use document::{EntityType, Handle};
use iced::Task;

use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::modules::civil::parcel_layout::{ParcelLayoutCommand, Tool, LAYOUT_ADD, LAYOUT_END, LAYOUT_JOIN, LAYOUT_PICK, LAYOUT_TOOL};
use crate::scene::ChangeKind;
use crate::ui::dock::PanelId;
use crate::ui::window::parcel_dialogs::{layout_menu, Cleanup, LayoutMenu, ParcelCreateWindow, ParcelDialogMsg as M, ParcelForm, RowWindow, LAYOUT_PARAMETERS};

/// A lot line to add: its vertices with the bulge of the segment from
/// each, and whether it closes.
type LotLine = (Vec<(Vector2, f64)>, bool);

/// The windows of the menu and what they wait on.
#[derive(Debug, Default)]
pub struct ParcelDialogs {
    pub create: Option<ParcelCreateWindow>,
    pub row: Option<RowWindow>,
    /// The site of each listed site (made on OK for the others).
    sites: Vec<Handle>,
    /// The styles behind the create window's lists.
    choices: c3d::ParcelStyleChoices,
    /// Create Parcel from Objects: the lot lines and their sources.
    lines: Vec<LotLine>,
    sources: Vec<Handle>,
    /// Create Parcels - Layout answered: what the layout tools draw with.
    layout: Option<LayoutSettings>,
    /// The tool waiting for Create Parcels - Layout.
    resume: Option<Tool>,
    /// The radius Two points and radius offered last.
    last_radius: f64,
    /// Parcel Union: the destination, then the parcels picked to join it.
    union: Vec<Handle>,
}

/// What the layout tools' lot lines and parcels take.
#[derive(Debug, Clone)]
struct LayoutSettings {
    site: Option<Handle>,
    site_name: String,
    options: c3d::LotLineOptions,
    segment_layer: String,
    labels: Option<(Handle, Handle)>,
    label_layer: String,
}

/// The drawing's sites: (record, name).
fn sites(doc: &document::Document) -> Vec<(Handle, String)> {
    doc.entities()
        .filter_map(|e| match e {
            EntityType::Extended(x) => match &x.data {
                document::entities::ExtendedEntityData::Arch(a) if a.dxf_name == "AECC_PARCEL" && a.face_name().is_some() && a.parcel_site().is_none() => {
                    // The record's strings start with its implementation class name.
                    let name = a.decode().strings.into_iter().find(|t| !t.is_empty() && !t.starts_with("AeccImp")).unwrap_or_else(|| "Site".into());
                    Some((x.common.handle, name))
                }
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The layer the drawing's settings give a class (`AeccDbFace` parcels,
/// `AeccDbLotLine` lot lines) and its label layer: the class node's first
/// layer and the one after it.
fn class_layers(doc: &document::Document, class: &str) -> Option<(String, Option<String>)> {
    doc.objects.values().find_map(|o| match o {
        document::objects::ObjectType::Arch(a) if a.dxf_name == "AECC_CLASS_NODE" => {
            let texts = a.decode().strings;
            if texts.last().map(String::as_str) != Some(class) {
                return None;
            }
            let mut layers = texts.into_iter().filter(|t| !t.is_empty() && t != class);
            Some((layers.next()?, layers.next()))
        }
        _ => None,
    })
}

/// "Site <n>" with the lowest n no site has (measured: "Site 1").
fn next_site_name(taken: &[String]) -> String {
    (1..).map(|n| format!("Site {n}")).find(|n| !taken.contains(n)).unwrap_or_default()
}

fn sorted(list: &[(String, Handle)]) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = list.iter().map(|(n, h)| (n.clone(), h.value())).collect();
    v.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    v
}

fn index_of(list: &[(String, u64)], h: Option<Handle>) -> usize {
    h.and_then(|h| list.iter().position(|s| s.1 == h.value())).unwrap_or(0)
}

/// A lot line's segments split where the other lines cross them: (segment
/// index, fraction along it, point) of each piece's middle (measured:
/// Automatically add segment labels labels every piece between crossings
/// at its middle).
fn label_points(line: &LotLine, others: &[&LotLine]) -> Vec<(usize, f64, Vector2)> {
    let (points, closed) = line;
    let n = points.len();
    let count = if *closed { n } else { n.saturating_sub(1) };
    let mut out = Vec::new();
    for k in 0..count {
        let (a, bulge) = points[k];
        let b = points[(k + 1) % n].0;
        let mut cuts = vec![0.0, 1.0];
        // ponytail: crossings found on straight segments only; an arc is
        // labelled once at its middle.
        if bulge == 0.0 {
            for other in others.iter().copied().chain(std::iter::once(line)) {
                let (q, qc) = other;
                let m = q.len();
                let segs = if *qc { m } else { m.saturating_sub(1) };
                for j in 0..segs {
                    let (c, d) = (q[j].0, q[(j + 1) % m].0);
                    let (r, s) = (b - a, d - c);
                    let den = r.cross(&s);
                    if den.abs() < 1e-12 {
                        continue;
                    }
                    let t = (c - a).cross(&s) / den;
                    let u = (c - a).cross(&r) / den;
                    if t > 1e-9 && t < 1.0 - 1e-9 && (-1e-9..=1.0 + 1e-9).contains(&u) {
                        cuts.push(t);
                    }
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
        for w in cuts.windows(2) {
            let f = (w[0] + w[1]) / 2.0;
            let p = if bulge == 0.0 {
                a + (b - a) * f
            } else {
                // The arc's middle: the chord's middle pushed out by the sagitta.
                let chord = b - a;
                let mid = (a + b) * 0.5;
                mid + Vector2::new(chord.y, -chord.x) * (bulge / 2.0)
            };
            out.push((k, f, p));
        }
    }
    out
}

impl OpenCADStudio {
    /// Create Parcels - From objects (with the lines picked) or - Layout,
    /// with the measured defaults: the drawing's sites (a new "Site 1"
    /// without one), the styles the command's settings give, the layers
    /// the drawing's settings give parcels and lot lines.
    fn open_parcel_create(&mut self, form: ParcelForm) {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let command = match form {
            ParcelForm::Objects => "AeccCreateParcelFromObjects",
            ParcelForm::Layout => "AeccCreateParcelByLayout",
        };
        let choices = c3d::parcel_style_choices(doc, command);
        let found = sites(doc);
        let mut names: Vec<String> = found.iter().map(|s| s.1.clone()).collect();
        let existing = names.len();
        if names.is_empty() {
            names.push(next_site_name(&[]));
        }
        let parcel_layer = class_layers(doc, "AeccDbFace").map_or_else(|| "C-PROP".to_string(), |l| l.0);
        let segment_layer = class_layers(doc, "AeccDbLotLine").map_or_else(|| "C-PROP-LINE".to_string(), |l| l.0);
        let mut layers: Vec<String> = doc.layers.iter().map(|l| l.name.clone()).collect();
        for l in [&parcel_layer, &segment_layer] {
            if !layers.contains(l) {
                layers.push(l.clone());
            }
        }
        layers.sort_by_key(|l| l.to_lowercase());
        let styles = sorted(&choices.parcel_styles);
        let area = sorted(&choices.area_label_styles);
        let line = sorted(&choices.line_label_styles);
        let curve = sorted(&choices.curve_label_styles);
        let w = ParcelCreateWindow {
            form,
            sites: names,
            existing_sites: existing,
            // Measured: the last site the drawing has.
            site: existing.saturating_sub(1),
            style: index_of(&styles, choices.parcel_style),
            styles,
            layers,
            parcel_layer,
            segment_layer,
            area_label: index_of(&area, choices.area_label_style),
            area_labels: area,
            line_label: index_of(&line, choices.line_label_style),
            line_labels: line,
            curve_label: index_of(&curve, choices.curve_label_style),
            curve_labels: curve,
            auto_labels: false,
            erase: true,
            error: None,
        };
        let d = &mut self.dialogs.parcel_dialogs;
        d.sites = found.into_iter().map(|s| s.0).collect();
        d.choices = choices;
        d.create = Some(w);
        self.active_modal = Some(ModalKind::ParcelCreate);
    }

    /// Create Parcel from Objects, the objects picked: the window over
    /// their lot lines.
    pub(in crate::app) fn start_parcel_from_objects(&mut self, objects: &[Handle]) -> Result<(), String> {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let mut lines = Vec::new();
        // Measured: the lot lines are written last selected first, so the
        // parcels they close are numbered in that arrangement's face order.
        for h in objects.iter().rev() {
            let Some(e) = doc.get_entity(*h) else { continue };
            let mut points = crate::app::civil::vertices(e)?;
            let closed = points.len() > 3 && points.first().map(|p| (p.0.x, p.0.y)) == points.last().map(|p| (p.0.x, p.0.y));
            if closed {
                points.pop();
            }
            lines.push((points.iter().map(|p| (Vector2::new(p.0.x, p.0.y), p.1)).collect(), closed));
        }
        self.dialogs.parcel_dialogs.lines = lines;
        self.dialogs.parcel_dialogs.sources = objects.to_vec();
        self.open_parcel_create(ParcelForm::Objects);
        Ok(())
    }

    /// Create Right of Way, the parcels picked: the window.
    pub(in crate::app) fn start_parcel_row(&mut self, objects: &[Handle]) {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        // The sites themselves are records of the same class: only parcels.
        let parcels: Vec<u64> = objects
            .iter()
            .filter(|h| matches!(doc.get_entity(**h), Some(EntityType::Extended(x)) if matches!(&x.data, document::entities::ExtendedEntityData::Arch(a) if a.parcel_site().is_some())))
            .map(|h| h.value())
            .collect();
        if parcels.is_empty() {
            return;
        }
        let unit = |v: f64| format!("{v:.3}");
        self.dialogs.parcel_dialogs.row = Some(RowWindow {
            parcels,
            offset: unit(20.0),
            boundary_radius: unit(20.0),
            boundary_method: Cleanup::Fillet,
            alignment_radius: unit(20.0),
            alignment_method: Cleanup::Fillet,
            error: None,
        });
        self.active_modal = Some(ModalKind::ParcelRow);
    }

    pub(in crate::app) fn on_parcel_dialog(&mut self, message: M) -> Task<Message> {
        if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
            w.error = None;
        }
        if let Some(w) = self.dialogs.parcel_dialogs.row.as_mut() {
            w.error = None;
        }
        let pick = |list: &[(String, u64)], name: &str, k: &mut usize| {
            if let Some(p) = list.iter().position(|s| s.0 == name) {
                *k = p;
            }
        };
        if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
            match &message {
                M::Site(s) => {
                    if let Some(k) = w.sites.iter().position(|n| n == s) {
                        w.site = k;
                    }
                }
                M::NewSite => {
                    let name = next_site_name(&w.sites);
                    w.sites.push(name);
                    w.site = w.sites.len() - 1;
                }
                M::Style(s) => pick(&w.styles, s, &mut w.style),
                M::ParcelLayer(s) => w.parcel_layer = s.clone(),
                M::SegmentLayer(s) => w.segment_layer = s.clone(),
                M::AreaLabel(s) => pick(&w.area_labels, s, &mut w.area_label),
                M::LineLabel(s) => pick(&w.line_labels, s, &mut w.line_label),
                M::CurveLabel(s) => pick(&w.curve_labels, s, &mut w.curve_label),
                M::AutoLabels(b) => w.auto_labels = *b,
                M::Erase(b) => w.erase = *b,
                _ => {}
            }
        }
        if let Some(w) = self.dialogs.parcel_dialogs.row.as_mut() {
            let method = |s: &str| Cleanup::ALL.into_iter().find(|c| crate::t!(c.label()) == s || c.label() == s);
            match &message {
                M::RowOffset(s) => w.offset = s.clone(),
                M::RowBoundaryRadius(s) => w.boundary_radius = s.clone(),
                M::RowAlignmentRadius(s) => w.alignment_radius = s.clone(),
                M::RowBoundaryMethod(s) => w.boundary_method = method(s).unwrap_or(w.boundary_method),
                M::RowAlignmentMethod(s) => w.alignment_method = method(s).unwrap_or(w.alignment_method),
                _ => {}
            }
        }
        match message {
            M::Ok => return self.parcel_create_ok(),
            M::RowOk => self.parcel_row_ok(),
            M::Help(topic) => self.command_line.push_info(
                crate::t!(match topic {
                    "objects" => "The selected lines, arcs and polylines become lot lines of the site; every area they close becomes a parcel with the style, layer and area label style picked.",
                    "layout" => "The layout tools draw lot lines on the site with these settings; every area they close becomes a parcel.",
                    _ => "Lot lines are drawn at the offset to both sides of the site's alignments through the selected parcels, with their ends cleaned up at the parcel boundaries.",
                })
                .as_ref(),
            ),
            M::Tool(tool) => return self.parcel_layout_tool(tool),
            M::Menu(menu) => {
                let l = &mut self.palettes.parcel_layout;
                l.menu = if l.menu == Some(menu) { None } else { Some(menu) };
            }
            M::MenuPick(menu, k) => {
                let l = &mut self.palettes.parcel_layout;
                l.menu = None;
                match menu {
                    LayoutMenu::Curve => l.curve = k,
                    LayoutMenu::Slide => l.slide = k,
                    LayoutMenu::Pi => l.pi = k,
                    LayoutMenu::Union => l.union = k,
                }
                if let Some((tool, _)) = layout_menu(menu).get(k) {
                    return self.parcel_layout_tool(tool);
                }
            }
            M::Expand => {
                let l = &mut self.palettes.parcel_layout;
                l.expanded = !l.expanded;
                // Floating, the pallet grows to show the parameters and
                // shrinks back to the toolbar.
                let id = PanelId::ParcelLayoutTools;
                if let Some(f) = self.dock_ui.dock.float_rect(id) {
                    let h = if self.palettes.parcel_layout.expanded { 440.0 } else { 120.0 };
                    self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(id, f.x, f.y, f.w, h));
                }
            }
            M::Parameter(k, v) => {
                if let Some(p) = self.palettes.parcel_layout.parameters.get_mut(k) {
                    *p = v;
                }
            }
            M::Undo | M::Redo => {
                let undo = matches!(message, M::Undo);
                let l = &mut self.palettes.parcel_layout;
                let (from, to) = if undo { (&mut l.undo, &mut l.redo) } else { (&mut l.redo, &mut l.undo) };
                if *from > 0 {
                    *from -= 1;
                    *to += 1;
                    match undo {
                        true => self.undo_steps(1),
                        false => self.redo_steps(1),
                    }
                }
            }
            _ => {}
        }
        Task::none()
    }

    /// The layer named `name`, made when the drawing has none.
    fn parcel_layer(&mut self, i: usize, name: &str) -> Result<(), String> {
        let doc = &mut self.tabs[i].scene.session.document;
        if name.trim().is_empty() {
            return Err(crate::t!("Layer name cannot be empty.").into_owned());
        }
        if doc.layers.get(name).is_none() {
            let mut layer = document::tables::Layer::new(name);
            layer.handle = doc.allocate_handle();
            doc.layers.add(layer).map_err(|e| e.to_string())?;
            self.sync_layer_panel(i);
        }
        Ok(())
    }

    /// The settings the window gives; layers made as needed.
    fn parcel_settings(&mut self, i: usize, w: &ParcelCreateWindow) -> Result<LayoutSettings, String> {
        self.parcel_layer(i, &w.parcel_layer)?;
        self.parcel_layer(i, &w.segment_layer)?;
        let doc = &self.tabs[i].scene.session.document;
        let label_layer = class_layers(doc, "AeccDbLotLine").and_then(|l| l.1).unwrap_or_else(|| "C-PROP-LINE-TEXT".into());
        let labels = match w.auto_labels {
            true => {
                self.parcel_layer(i, &label_layer)?;
                let h = |list: &[(String, u64)], k: usize| list.get(k).map(|s| Handle::new(s.1));
                // Measured: the label keeps the curve style, then the line style.
                h(&w.curve_labels, w.curve_label).zip(h(&w.line_labels, w.line_label))
            }
            false => None,
        };
        let d = &self.dialogs.parcel_dialogs;
        Ok(LayoutSettings {
            site: d.sites.get(w.site).copied().filter(|_| w.site < w.existing_sites),
            site_name: w.sites.get(w.site).cloned().unwrap_or_default(),
            options: c3d::LotLineOptions {
                parcel_layer: Some(w.parcel_layer.clone()),
                parcel_style: w.styles.get(w.style).map(|s| Handle::new(s.1)),
                area_label_style: w.area_labels.get(w.area_label).map(|s| Handle::new(s.1)),
            },
            segment_layer: w.segment_layer.clone(),
            labels,
            label_layer,
        })
    }

    /// Adds `lines` on the settings' site (made first when new), with
    /// their segment labels. Returns the changes.
    fn add_parcel_lines(&mut self, i: usize, s: &mut LayoutSettings, lines: &[LotLine]) -> Result<Vec<(Handle, ChangeKind)>, String> {
        let refused = |e: document::error::DxfError| match e {
            document::error::DxfError::Parse(message) => message,
            e => e.to_string(),
        };
        let doc = &mut self.tabs[i].scene.session.document;
        let site = match s.site {
            Some(site) => site,
            None => {
                let site = c3d::add_site(doc, &s.site_name, "").map_err(refused)?;
                s.site = Some(site);
                site
            }
        };
        let mut changes = vec![(site, ChangeKind::Modified)];
        for (k, (points, closed)) in lines.iter().enumerate() {
            let (line, made) = c3d::add_lot_line_with(doc, site, points, *closed, Some(&s.segment_layer), &s.options).map_err(refused)?;
            changes.push((line, ChangeKind::Added));
            changes.extend(made.into_iter().map(|h| (h, ChangeKind::Added)));
            if let Some((style, alt)) = s.labels {
                let others: Vec<&LotLine> = lines.iter().enumerate().filter(|(j, _)| *j != k).map(|(_, l)| l).collect();
                for (segment, fraction, at) in label_points(&lines[k], &others) {
                    let h = c3d::add_parcel_segment_label(doc, line, style, alt, segment, fraction, (at.x, at.y), Some(&s.label_layer)).map_err(refused)?;
                    changes.push((h, ChangeKind::Added));
                }
            }
        }
        Ok(changes)
    }

    fn parcel_create_ok(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let Some(w) = self.dialogs.parcel_dialogs.create.clone() else { return Task::none() };
        let fail = |app: &mut Self, e: String| {
            if let Some(w) = app.dialogs.parcel_dialogs.create.as_mut() {
                w.error = Some(e);
            }
            Task::none()
        };
        match w.form {
            ParcelForm::Layout => {
                let settings = match self.parcel_settings(i, &w) {
                    Ok(s) => s,
                    Err(e) => return fail(self, e),
                };
                self.dialogs.parcel_dialogs.layout = Some(settings);
                self.palettes.parcel_layout.settled = true;
                self.dialogs.parcel_dialogs.create = None;
                self.active_modal = None;
                let tool = self.dialogs.parcel_dialogs.resume.take().unwrap_or(Tool::Idle);
                self.start_parcel_layout_command(tool);
                Task::none()
            }
            ParcelForm::Objects => {
                self.push_undo_snapshot(i, "CREATEPARCELFROMOBJECTS");
                let mut settings = match self.parcel_settings(i, &w) {
                    Ok(s) => s,
                    Err(e) => return fail(self, e),
                };
                let lines = std::mem::take(&mut self.dialogs.parcel_dialogs.lines);
                let mut changes = match self.add_parcel_lines(i, &mut settings, &lines) {
                    Ok(c) => c,
                    Err(e) => {
                        self.dialogs.parcel_dialogs.lines = lines;
                        return fail(self, e);
                    }
                };
                if w.erase {
                    let doc = &mut self.tabs[i].scene.session.document;
                    for h in std::mem::take(&mut self.dialogs.parcel_dialogs.sources) {
                        if doc.remove_entity(h).is_some() {
                            changes.push((h, ChangeKind::Removed));
                        }
                    }
                }
                self.finish_parcel_edit(i, &changes);
                self.dialogs.parcel_dialogs.create = None;
                self.active_modal = None;
                Task::none()
            }
        }
    }

    fn finish_parcel_edit(&mut self, i: usize, _changes: &[(Handle, ChangeKind)]) {
        self.tabs[i].dirty = true;
        // A lot line changes the site's other parcels too: redraw everything.
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
    }

    fn parcel_row_ok(&mut self) {
        let i = self.active_tab;
        let Some(w) = self.dialogs.parcel_dialogs.row.clone() else { return };
        let number = |s: &str| s.trim().trim_end_matches('m').trim().parse::<f64>().ok().filter(|v| v.is_finite());
        let (Some(offset), Some(boundary), Some(alignment)) = (number(&w.offset), number(&w.boundary_radius), number(&w.alignment_radius)) else {
            if let Some(w) = self.dialogs.parcel_dialogs.row.as_mut() {
                w.error = Some(crate::t!("Enter a number.").into_owned());
            }
            return;
        };
        if offset <= 0.0 || boundary < 0.0 || alignment < 0.0 {
            if let Some(w) = self.dialogs.parcel_dialogs.row.as_mut() {
                w.error = Some(crate::t!("The offset must be positive and the radii not negative.").into_owned());
            }
            return;
        }
        let cleanup = |c: Cleanup| match c {
            Cleanup::Fillet => c3d::RowCleanup::Fillet,
            Cleanup::Chamfer => c3d::RowCleanup::Chamfer,
            Cleanup::None => c3d::RowCleanup::None,
        };
        let row = c3d::RightOfWay {
            offset,
            boundary_radius: boundary,
            boundary_cleanup: cleanup(w.boundary_method),
            alignment_radius: alignment,
            alignment_cleanup: cleanup(w.alignment_method),
        };
        self.push_undo_snapshot(i, "CREATEPARCELROW");
        // Measured: the lot lines and the right of way parcels take the
        // current layer.
        let layer = self.tabs[i].active_layer.clone();
        let parcels: Vec<Handle> = w.parcels.iter().map(|h| Handle::new(*h)).collect();
        let doc = &mut self.tabs[i].scene.session.document;
        match c3d::add_right_of_way(doc, &parcels, &row, Some(&layer)) {
            Ok(_) => {
                self.finish_parcel_edit(i, &[]);
                self.dialogs.parcel_dialogs.row = None;
                self.active_modal = None;
            }
            Err(e) => {
                if let Some(w) = self.dialogs.parcel_dialogs.row.as_mut() {
                    w.error = Some(e.to_string());
                }
            }
        }
    }

    /// Parcel Creation Tools: the pallet and the tools' prompt.
    pub(in crate::app) fn open_parcel_layout(&mut self) {
        let l = &mut self.palettes.parcel_layout;
        let fresh = !l.open;
        l.open = true;
        l.menu = None;
        l.current = None;
        if fresh {
            l.settled = false;
            l.undo = 0;
            l.redo = 0;
            if l.parameters.len() != LAYOUT_PARAMETERS.len() {
                l.parameters = LAYOUT_PARAMETERS.iter().map(|p| p.2.to_string()).collect();
            }
        }
        let id = PanelId::ParcelLayoutTools;
        if !self.dock_ui.dock.is_placed(id) {
            self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(id, 24.0, 24.0, 640.0, 120.0));
        }
        self.dock_ui.dock.raise_float(id);
        self.dock_reveal(id);
        self.start_parcel_layout_command(Tool::Idle);
    }

    /// The layout command at `tool`, its prompt on the command line.
    fn start_parcel_layout_command(&mut self, tool: Tool) {
        let i = self.active_tab;
        self.palettes.parcel_layout.current = match tool {
            Tool::Idle => None,
            Tool::UnionJoin => Some(Tool::Union.keyword()),
            t => Some(t.keyword()),
        };
        let c = ParcelLayoutCommand::new(tool, self.dialogs.parcel_dialogs.last_radius);
        let (prompt, options) = (crate::command::CadCommand::prompt(&c), crate::command::CadCommand::options(&c));
        self.command_line.push_info(&prompt);
        self.command_line.set_step_options(options);
        self.tabs[i].active_cmd = Some(Box::new(c));
    }

    /// A pallet button (or its command form `_PARCELLAYOUT_TOOL <tool>`).
    pub(in crate::app) fn parcel_layout_tool(&mut self, tool: &str) -> Task<Message> {
        if !self.palettes.parcel_layout.open {
            return Task::none();
        }
        if tool == "IDLE" {
            self.start_parcel_layout_command(Tool::Idle);
            return Task::none();
        }
        if tool == "CREATE" {
            self.dialogs.parcel_dialogs.resume = None;
            self.open_parcel_create(ParcelForm::Layout);
            return Task::none();
        }
        if tool == "SUBEDITOR" {
            return self.toggle_parcel_layout_parameters();
        }
        match Tool::from_keyword(tool) {
            // Measured: the first drawing tool after the pallet opens asks
            // Create Parcels - Layout first.
            Some(t) if !self.palettes.parcel_layout.settled && !t.picks() => {
                self.dialogs.parcel_dialogs.resume = Some(t);
                self.open_parcel_create(ParcelForm::Layout);
            }
            Some(t) => self.start_parcel_layout_command(t),
            None => {
                self.command_line.push_error(&crate::tf!("{}: not yet implemented.", crate::ui::window::parcel_dialogs::tool_label(tool)));
                self.start_parcel_layout_command(Tool::Idle);
            }
        }
        Task::none()
    }

    /// A lot line a tool drew (`<tool> <closed> x y bulge … [r radius]`):
    /// added, then the tool starts again (Draw Tangent-Tangent goes back
    /// to the tools' prompt, as measured).
    pub(in crate::app) fn parcel_layout_add(&mut self, args: &str) {
        let i = self.active_tab;
        let mut parts = args.split_whitespace();
        let tool = parts.next().and_then(Tool::from_keyword).unwrap_or(Tool::Idle);
        let closed = parts.next() == Some("1");
        let rest: Vec<&str> = parts.collect();
        let (values, radius) = match rest.iter().position(|p| *p == "r") {
            Some(k) => (&rest[..k], rest.get(k + 1).and_then(|r| r.parse::<f64>().ok())),
            None => (&rest[..], None),
        };
        if let Some(r) = radius {
            self.dialogs.parcel_dialogs.last_radius = r;
        }
        let v: Vec<f64> = values.iter().filter_map(|p| p.parse().ok()).collect();
        let points: Vec<(Vector2, f64)> = v.chunks(3).filter(|c| c.len() == 3).map(|c| (Vector2::new(c[0], c[1]), c[2])).collect();
        let settings = self.dialogs.parcel_dialogs.layout.clone();
        if let (Some(mut s), true) = (settings, points.len() >= 2) {
            self.push_undo_snapshot(i, "CREATEPARCELBYLAYOUT");
            match self.add_parcel_lines(i, &mut s, &[(points, closed)]) {
                Ok(changes) => {
                    self.finish_parcel_edit(i, &changes);
                    let l = &mut self.palettes.parcel_layout;
                    l.undo += 1;
                    l.redo = 0;
                }
                Err(e) => self.command_line.push_error(&e),
            }
            self.dialogs.parcel_dialogs.layout = Some(s);
        }
        let next = if tool == Tool::Tangents { Tool::Idle } else { tool };
        self.start_parcel_layout_command(next);
    }

    /// The tools' command ended (eXit, Esc, the pallet closed).
    pub(in crate::app) fn close_parcel_layout(&mut self) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].active_cmd.as_ref().is_some_and(|c| c.name() == "CREATEPARCELBYLAYOUT") {
            self.tabs[i].active_cmd = None;
        }
        self.dialogs.parcel_dialogs.union.clear();
        let l = &mut self.palettes.parcel_layout;
        l.open = false;
        l.current = None;
        l.menu = None;
        self.dock_set_open(PanelId::ParcelLayoutTools, false)
    }
}

/// A quadrant bearing as the layout tools show it (`N90° 00' 00"E`).
fn bearing(a: Vector2, b: Vector2) -> String {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let mut seconds = (dx.abs().atan2(dy.abs()).to_degrees() * 3600.0).round() as i64;
    let degrees = seconds / 3600;
    seconds -= degrees * 3600;
    format!("{}{}° {:02}' {:02}\"{}", if dy >= 0.0 { 'N' } else { 'S' }, degrees, seconds / 60, seconds % 60, if dx >= 0.0 { 'E' } else { 'W' })
}

/// A station as the layout tools show it (`0+200.00m`).
fn station(s: f64) -> String {
    let hundredths = (s * 100.0).round() as i64;
    format!("{}+{:06.2}m", hundredths / 100_000, (hundredths % 100_000) as f64 / 100.0)
}

/// The rows Parcel Layout Parameters shows for a lot line piece (measured
/// on a straight piece; an arc piece names its kind "Curve").
fn sub_entity_rows(p: &c3d::LotLinePiece) -> Vec<(&'static str, String, bool)> {
    let point = |v: Vector2| format!("({:.4}m,{:.4}m,0.0000m)", v.x, v.y);
    vec![
        ("Type", if p.bulge == 0.0 { "Line" } else { "Curve" }.into(), false),
        ("Tangency Constraint", "Not Constrained (Fixed)".into(), true),
        ("Parameter Constraint Lock", String::new(), false),
        ("Parameter Constraint", "Two points".into(), false),
        ("Length", format!("{:.3}m", p.length), false),
        ("Direction", bearing(p.start, p.end), false),
        ("Start Station", station(p.station), false),
        ("End Station", station(p.station + p.length), false),
        ("Start Point", point(p.start), false),
        ("End Point", point(p.end), false),
        ("Pass Through Point1", point(p.start), true),
        ("Pass Through Point2", point(p.end), true),
    ]
}

/// The distance from `p` to a piece (an arc's flattened run).
fn piece_distance(piece: &c3d::LotLinePiece, p: Vector2) -> f64 {
    let (a, b) = (piece.start, piece.end);
    let mut points = vec![a];
    if piece.bulge != 0.0 {
        let sweep = 4.0 * piece.bulge.atan();
        let chord = b - a;
        let half = chord.length() / 2.0;
        let r = half / (sweep / 2.0).sin();
        let mid = Vector2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        let normal = Vector2::new(-chord.y, chord.x) * (1.0 / chord.length());
        let centre = mid + normal * (r * (sweep / 2.0).cos());
        let start = (a.y - centre.y).atan2(a.x - centre.x);
        for k in 1..32 {
            let t = start + sweep * k as f64 / 32.0;
            points.push(Vector2::new(centre.x + r.abs() * t.cos(), centre.y + r.abs() * t.sin()));
        }
    }
    points.push(b);
    points
        .windows(2)
        .map(|w| {
            let d = w[1] - w[0];
            let t = if d.length() == 0.0 { 0.0 } else { ((p - w[0]).dot(&d) / d.dot(&d)).clamp(0.0, 1.0) };
            (w[0] + d * t - p).length()
        })
        .fold(f64::INFINITY, f64::min)
}

/// The record's class name (`AECC_PARCEL_SEGMENT`, `AECC_PARCEL`).
fn arch_name(doc: &document::Document, h: Handle) -> Option<String> {
    match doc.get_entity(h) {
        Some(EntityType::Extended(x)) => match &x.data {
            document::entities::ExtendedEntityData::Arch(a) => Some(a.dxf_name.clone()),
            _ => None,
        },
        _ => None,
    }
}

impl OpenCADStudio {
    /// The lot line piece a pick took: the picked lot line's nearest piece,
    /// or (a parcel picked on its boundary) the nearest piece of any lot
    /// line; nothing when no lot line or parcel lay under the pick.
    fn lot_line_piece_at(&self, picked: Handle, p: Vector2) -> Option<(Handle, usize, c3d::LotLinePiece)> {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let lines: Vec<Handle> = match arch_name(doc, picked).as_deref() {
            Some("AECC_PARCEL_SEGMENT") => vec![picked],
            Some("AECC_PARCEL") => doc.entities().filter(|e| matches!(e, EntityType::Extended(x) if matches!(&x.data, document::entities::ExtendedEntityData::Arch(a) if a.dxf_name == "AECC_PARCEL_SEGMENT"))).map(|e| e.common().handle).collect(),
            _ => return None,
        };
        lines
            .into_iter()
            .filter_map(|h| c3d::lot_line_pieces(doc, h).map(|pieces| (h, pieces)))
            .flat_map(|(h, pieces)| pieces.into_iter().enumerate().map(move |(k, piece)| (h, k, piece)))
            .min_by(|x, y| piece_distance(&x.2, p).total_cmp(&piece_distance(&y.2, p)))
    }

    /// The parcel a pick took: the picked parcel, else the one the point
    /// lies in.
    fn parcel_at_pick(&self, picked: Handle, p: Vector2) -> Option<Handle> {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let is_parcel = match doc.get_entity(picked) {
            Some(EntityType::Extended(x)) => matches!(&x.data, document::entities::ExtendedEntityData::Arch(a) if a.parcel_site().is_some()),
            _ => false,
        };
        if is_parcel { Some(picked) } else { c3d::parcel_at(doc, p) }
    }

    /// Parcel Layout Parameters (the Sub-entity Editor button) opens or
    /// closes beside the pallet.
    fn toggle_parcel_layout_parameters(&mut self) -> Task<Message> {
        let id = PanelId::ParcelLayoutParameters;
        let open = !self.palettes.parcel_layout.parameters_open;
        if open {
            if !self.dock_ui.dock.is_placed(id) {
                self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(id, 24.0, 160.0, 300.0, 420.0));
            }
            self.palettes.parcel_layout.parameters_open = true;
            self.dock_ui.dock.raise_float(id);
            self.dock_reveal(id);
            return Task::none();
        }
        self.dock_set_open(id, false)
    }

    /// A pick of Delete Sub-entity, Pick Sub-entity, Parcel Union or
    /// Dissolve Parcel Union (`<tool> <handle> <x> <y>`). The tool asks
    /// again after it (Parcel Union goes on to its parcels).
    pub(in crate::app) fn parcel_layout_pick(&mut self, args: &str) -> Task<Message> {
        let i = self.active_tab;
        let mut parts = args.split_whitespace();
        let tool = parts.next().and_then(Tool::from_keyword).unwrap_or(Tool::Idle);
        let picked = parts.next().and_then(|h| u64::from_str_radix(h, 16).ok()).map(Handle::new).unwrap_or(Handle::NULL);
        let mut xy = parts.filter_map(|v| v.parse::<f64>().ok());
        let p = Vector2::new(xy.next().unwrap_or(0.0), xy.next().unwrap_or(0.0));
        let mut next = tool;
        let mut task = Task::none();
        match tool {
            Tool::DeleteSub => {
                if let Some((segment, piece, _)) = self.lot_line_piece_at(picked, p) {
                    self.push_undo_snapshot(i, "CREATEPARCELBYLAYOUT");
                    let doc = &mut self.tabs[i].scene.session.document;
                    match c3d::remove_lot_line_piece(doc, segment, piece) {
                        Ok(_) => self.parcel_layout_edited(i),
                        Err(e) => self.command_line.push_error(&e.to_string()),
                    }
                }
            }
            Tool::PickSub => {
                if let Some((_, _, piece)) = self.lot_line_piece_at(picked, p) {
                    self.palettes.parcel_layout.sub_entity = sub_entity_rows(&piece);
                    if !self.palettes.parcel_layout.parameters_open {
                        task = self.toggle_parcel_layout_parameters();
                    }
                }
            }
            Tool::Union => {
                if let Some(parcel) = self.parcel_at_pick(picked, p) {
                    self.dialogs.parcel_dialogs.union = vec![parcel];
                    next = Tool::UnionJoin;
                }
            }
            Tool::UnionJoin => {
                if let Some(parcel) = self.parcel_at_pick(picked, p) {
                    let set = &mut self.dialogs.parcel_dialogs.union;
                    if !set[1..].contains(&parcel) {
                        set.push(parcel);
                    }
                    // Measured: "1 found", then "1 found, 2 total".
                    let total = set.len() - 1;
                    let line = if total == 1 { crate::tf!("{} found", 1).into_owned() } else { crate::tf!("{} found, {} total", 1, total).into_owned() };
                    self.command_line.push_info(&line);
                }
            }
            Tool::Dissolve => {
                if let Some(parcel) = self.parcel_at_pick(picked, p) {
                    let layer = self.tabs[i].active_layer.clone();
                    let doc = &self.tabs[i].scene.session.document;
                    let union = match doc.get_entity(parcel) {
                        Some(EntityType::Extended(x)) => matches!(&x.data, document::entities::ExtendedEntityData::Arch(a) if a.parcel_entries().is_some_and(|e| e.1.len() > 1)),
                        _ => false,
                    };
                    if union {
                        self.push_undo_snapshot(i, "CREATEPARCELBYLAYOUT");
                        let doc = &mut self.tabs[i].scene.session.document;
                        match c3d::dissolve_parcel_union(doc, parcel, Some(&layer)) {
                            Ok(_) => self.parcel_layout_edited(i),
                            Err(e) => self.command_line.push_error(&e.to_string()),
                        }
                    }
                }
            }
            _ => next = Tool::Idle,
        }
        self.start_parcel_layout_command(next);
        task
    }

    /// Parcel Union's parcels picked (Enter): the union is made and the
    /// tools' prompt comes back.
    pub(in crate::app) fn parcel_layout_join(&mut self) {
        let i = self.active_tab;
        let set = std::mem::take(&mut self.dialogs.parcel_dialogs.union);
        if let [destination, joined @ ..] = set.as_slice() {
            if !joined.is_empty() {
                self.push_undo_snapshot(i, "CREATEPARCELBYLAYOUT");
                let doc = &mut self.tabs[i].scene.session.document;
                match c3d::union_parcels(doc, *destination, joined) {
                    Ok(()) => self.parcel_layout_edited(i),
                    Err(e) => self.command_line.push_error(&e.to_string()),
                }
            }
        }
        self.start_parcel_layout_command(Tool::Idle);
    }

    /// A layout edit done: redrawn, and one more step for the pallet's Undo.
    fn parcel_layout_edited(&mut self, i: usize) {
        self.finish_parcel_edit(i, &[]);
        let l = &mut self.palettes.parcel_layout;
        l.undo += 1;
        l.redo = 0;
    }
}

fn start_layout_pick(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let task = app.parcel_layout_pick(&command_text[LAYOUT_PICK.len()..]);
    Some(task.chain(app.finish_dispatch(command_text)))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: LAYOUT_PICK, start: start_layout_pick });

fn start_layout_join(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.parcel_layout_join();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: LAYOUT_JOIN, start: start_layout_join });

fn start_createparcelbylayout(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_parcel_layout();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["CREATEPARCELBYLAYOUT"],
    start: start_createparcelbylayout,
});

fn start_layout_tool(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let tool = command_text[LAYOUT_TOOL.len()..].trim().to_string();
    let task = app.parcel_layout_tool(&tool);
    Some(task.chain(app.finish_dispatch(command_text)))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: LAYOUT_TOOL, start: start_layout_tool });

fn start_layout_add(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.parcel_layout_add(&command_text[LAYOUT_ADD.len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: LAYOUT_ADD, start: start_layout_add });

fn start_layout_end(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.close_parcel_layout())
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: LAYOUT_END, start: start_layout_end });

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_are_labelled_between_crossings() {
        let square: LotLine = (vec![(Vector2::new(0.0, 0.0), 0.0), (Vector2::new(300.0, 0.0), 0.0), (Vector2::new(300.0, 200.0), 0.0), (Vector2::new(0.0, 200.0), 0.0)], true);
        let cut: LotLine = (vec![(Vector2::new(100.0, 0.0), 0.0), (Vector2::new(100.0, 200.0), 0.0)], false);
        let labels = label_points(&square, &[&cut]);
        // The bottom and top split in two, the sides whole.
        assert_eq!(labels.len(), 6);
        assert!((labels[0].2.x - 50.0).abs() < 1e-9 && (labels[1].2.x - 200.0).abs() < 1e-9);
    }
}
