//! The Parcel menu: Parcel Creation Tools (the Parcel Layout Tools pallet
//! and its command line), Create Parcel from Objects and Create Right of
//! Way, with their windows.

use document::classes::aec::civil as c3d;
use document::types::{Color, Vector2};
use document::{EntityType, Handle};
use iced::Task;

use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::modules::civil::parcel_layout::{LayoutMark, ParcelLayoutCommand, Picks, Step, Tool, LAYOUT_ACCEPT, LAYOUT_ADD, LAYOUT_END, LAYOUT_FREE, LAYOUT_JOIN, LAYOUT_PI, LAYOUT_PICK, LAYOUT_SOLVE, LAYOUT_TOOL};
use crate::modules::civil::parcel_solve::{self as solve, Frontage, Sizing};
use glam::{DVec2, DVec3};
use ocs_geom::geom2d::right_of_way::{right_of_way_lines, RightOfWay, RowCleanup};
use ocs_geom::geom2d::Vec2;
use crate::scene::ChangeKind;
use crate::ui::dock::PanelId;
use crate::ui::window::parcel_dialogs::{layout_menu, Cleanup, MarkerDesign, StyleDesign, StyleField, HatchField, StyleHatchRow, StyleRow, STYLE_COLORS, STYLE_LINEWEIGHTS, LayoutMenu, Multiline, ParcelCreateWindow, ParcelDialogMsg as M, ParcelForm, ParcelTableWindow, RenumberWindow, RowWindow, SitePropsWindow, StyleAction, StyleDetailWindow, StyleEditWindow, StyleList, LAYOUT_PARAMETERS};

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
    /// A slide or swing line solved, waiting for Accept result: the tool,
    /// its picks, the parcel, the lines and their attachment angle.
    pending: Option<(Tool, Picks, Handle, Vec<(DVec2, DVec2)>, f64)>,
    /// The measures shown with the pending lines.
    pending_marks: Vec<LayoutMark>,
    /// The values Site Properties of a new site took last (measured: the
    /// next new site starts from them).
    last_site: Option<SitePropsWindow>,
    /// Site Properties of an existing site: the site, the window, the
    /// drawing's layers.
    pub site_edit: Option<(Handle, SitePropsWindow, Vec<String>)>,
    /// Renumber/Rename Parcels and the sites it lists.
    pub renumber: Option<RenumberWindow>,
    renumber_sites: Vec<Handle>,
    /// The Renumber tool's site, next number and increment.
    renumbering: Option<(Handle, i32, i32)>,
    /// Renaming instead: the names from the style's template (`None`), or
    /// the name with its counter's digits, next value and increment.
    renaming: Option<Option<(String, usize, i32, i32)>>,
    /// Renumbering, the names go back to the style's template.
    renumber_template: bool,
    /// Add Parcel Table.
    pub table: Option<ParcelTableWindow>,
}

/// What the layout tools' lot lines and parcels take.
#[derive(Debug, Clone)]
struct LayoutSettings {
    site: Option<Handle>,
    site_name: String,
    /// Site Properties of a site the window adds.
    site_setup: Option<SitePropsWindow>,
    options: c3d::LotLineOptions,
    segment_layer: String,
    labels: Option<(Handle, Handle)>,
    label_layer: String,
}

/// The drawing's sites: (record, name).
pub(in crate::app) fn sites(doc: &document::Document) -> Vec<(Handle, String)> {
    doc.entities()
        .filter_map(|e| match e {
            EntityType::Extended(x) => match &x.data {
                document::entities::ExtendedEntityData::Civil(a) if a.dxf_name == "AECC_PARCEL" && a.face_name().is_some() && a.parcel_site().is_none() => {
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
        document::objects::ObjectType::Civil(a) if a.dxf_name == "AECC_CLASS_NODE" => {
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
            // Measured: objects from references only have nothing to erase.
            erasable: !self.dialogs.parcel_dialogs.sources.is_empty(),
            error: None,
            site_props: None,
            site_setups: Vec::new(),
            style_menu: None,
            style_edit: None,
            marker_edit: None,
            style_detail: None,
            layer_pick: None,
        };
        let d = &mut self.dialogs.parcel_dialogs;
        d.sites = found.into_iter().map(|s| s.0).collect();
        d.choices = choices;
        d.create = Some(w);
        self.active_modal = Some(ModalKind::ParcelCreate);
    }

    /// Create Parcel from Objects, the objects picked: the window over
    /// their lot lines.
    pub(in crate::app) fn start_parcel_from_objects(&mut self, objects: &[Handle], xref: &[(Handle, DVec3)]) -> Result<(), String> {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        // Measured: the lot lines are written last selected first, so the
        // parcels they close are numbered in that arrangement's face order;
        // objects picked from a reference keep the order of the picks.
        // Measured: once Xref picks are made, the objects selected before
        // them are dropped (neither written nor erased).
        let objects = if xref.is_empty() { objects } else { &[] };
        let mut entities: Vec<EntityType> = objects.iter().rev().filter_map(|h| doc.get_entity(*h).cloned()).collect();
        entities.extend(xref.iter().filter_map(|(h, p)| xref_object_at(doc, *h, DVec2::new(p.x, p.y))));
        let mut lines = Vec::new();
        for e in &entities {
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
            .filter(|h| matches!(doc.get_entity(**h), Some(EntityType::Extended(x)) if matches!(&x.data, document::entities::ExtendedEntityData::Civil(a) if a.parcel_site().is_some())))
            .map(|h| h.value())
            .collect();
        if parcels.is_empty() {
            return;
        }
        // Measured: the values show the drawing's unit ("20.000m").
        let mark = crate::modules::civil::point_alignment::unit_mark(doc.header.insertion_units);
        let unit = |v: f64| format!("{v:.3}{mark}");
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

    /// The style windows over Create Parcels list their pages on the left
    /// and need more room than Create Parcels: its window grows to them and
    /// goes back to its own size when Create Parcels shows again.
    pub(in crate::app) fn fit_parcel_window(&mut self) -> Task<Message> {
        let Some(w) = self.dialogs.parcel_dialogs.create.as_ref() else { return Task::none() };
        let page = if w.site_props.is_some() || w.layer_pick.is_some() {
            None
        } else if w.style_detail.is_some() {
            Some(iced::Size::new(800.0, 520.0))
        } else if w.marker_edit.is_some() || w.style_edit.is_some() {
            Some(iced::Size::new(880.0, 600.0))
        } else {
            None
        };
        self.fit_tool_window_page(crate::app::ModalKind::ParcelCreate, page)
    }

    pub(in crate::app) fn on_parcel_dialog(&mut self, message: M) -> Task<Message> {
        // Site Properties over Create Feature Lines.
        if self.active_modal == Some(ModalKind::FeatureLineCreate) && self.feature_line_site_message(&message) {
            return Task::none();
        }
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
        let last_site = self.dialogs.parcel_dialogs.last_site.clone();
        let mut remember = None;
        if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
            match &message {
                M::Site(s) => {
                    if let Some(k) = w.sites.iter().position(|n| n == s) {
                        w.site = k;
                    }
                }
                // Measured: Create New opens Site Properties for a site
                // named "Site" (then "Site 1", ...): elevation 5, mid-ordinate
                // 0.1, construction layers 0, counters 1.
                M::NewSite => {
                    let name = std::iter::once("Site".to_string()).chain((1..).map(|n| format!("Site {n}"))).find(|n| !w.sites.iter().any(|t| t.eq_ignore_ascii_case(n))).unwrap_or_default();
                    // The values given last, under a name of its own.
                    w.site_props = last_site.map(|l| SitePropsWindow { tab: 0, name: name.clone(), error: None, ..l }).or(Some(SitePropsWindow {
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
                M::SiteCancel => w.site_props = None,
                M::SiteApply if w.site_props.is_some() => {
                    if let Some(p) = w.site_props.as_mut() {
                        p.error = site_error(p, w.sites.iter().any(|t| t.eq_ignore_ascii_case(p.name.trim())));
                        if p.error.is_none() {
                            remember = Some(p.clone());
                        }
                    }
                }
                M::SiteOk => {
                    if let Some(p) = w.site_props.as_mut() {
                        let name = p.name.trim().to_string();
                        p.error = site_error(p, w.sites.iter().any(|t| t.eq_ignore_ascii_case(&name)));
                        if p.error.is_none() {
                            p.name = name.clone();
                            let setup = w.site_props.take().unwrap_or_else(|| unreachable!());
                            remember = Some(setup.clone());
                            w.site_setups.push(setup);
                            w.sites.push(name);
                            w.site = w.sites.len() - 1;
                        }
                    }
                }
                M::SiteTab(_) | M::SiteName(_) | M::SiteDescription(_) | M::SiteDescriptionEdit(_) | M::SiteDisplay(_) | M::SiteElevation(_) | M::SiteTessellation(_) | M::SiteLineLayer(_) | M::SiteArcLayer(_) | M::SiteSpiralLayer(_) | M::SiteNextAuto(_) | M::SiteNextManual(_) if w.site_props.is_some() => {
                    let use_flatten = crate::t!("Flatten to elevation").into_owned();
                    if let Some(p) = w.site_props.as_mut() {
                        p.error = None;
                        match &message {
                            M::SiteTab(t) => p.tab = *t,
                            M::SiteName(v) => p.name = v.clone(),
                            M::SiteDescription(v) => p.description = Multiline::new(v),
                            M::SiteDescriptionEdit(a) => p.description.0.perform(a.clone()),
                            M::SiteDisplay(v) => p.flatten = *v == use_flatten,
                            M::SiteElevation(v) => p.elevation = v.clone(),
                            M::SiteTessellation(v) => p.tessellation = v.clone(),
                            M::SiteLineLayer(v) => p.line_layer = v.clone(),
                            M::SiteArcLayer(v) => p.arc_layer = v.clone(),
                            M::SiteSpiralLayer(v) => p.spiral_layer = v.clone(),
                            M::SiteNextAuto(v) => p.next_auto = v.clone(),
                            M::SiteNextManual(v) => p.next_manual = v.clone(),
                            _ => {}
                        }
                    }
                }
                M::LayerPickOpen(k) => w.layer_pick = Some(*k),
                M::LayerPickCancel => w.layer_pick = None,
                M::LayerPicked(l) => {
                    if w.layer_pick == Some(0) { w.parcel_layer = l.clone() } else { w.segment_layer = l.clone() }
                    w.layer_pick = None;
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
        if remember.is_some() {
            self.dialogs.parcel_dialogs.last_site = remember;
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
        if let Some((_, p, _)) = self.dialogs.parcel_dialogs.site_edit.as_mut() {
            site_field(p, &message);
        }
        if let Some(w) = self.dialogs.parcel_dialogs.renumber.as_mut() {
            w.error = None;
            match &message {
                M::RenumberSite(s) => {
                    if let Some(k) = w.sites.iter().position(|n| n == s) {
                        w.site = k;
                    }
                }
                M::RenumberStart(v) => w.start = v.clone(),
                M::RenumberIncrement(v) => w.increment = v.clone(),
                M::RenumberMode(b) => w.rename = *b,
                M::RenumberTemplate(b) => w.renumber_template = *b,
                M::RenameTemplate(b) => w.rename_template = *b,
                M::RenameName(v) => w.name = v.clone(),
                M::RenameDigits(d) => w.digits = (*d).clamp(1, 5),
                M::RenameStart(v) => w.name_start = v.clone(),
                M::RenameIncrement(v) => w.name_increment = v.clone(),
                M::RenameInsertCounter => {
                    let field = crate::ui::window::parcel_dialogs::NAME_FIELDS.get(w.field).copied().unwrap_or("Next Counter");
                    w.name.push_str(&format!("<[{field}]>"));
                }
                M::RenameField(k) => w.field = *k,
                _ => {}
            }
        }
        if let Some(w) = self.dialogs.parcel_dialogs.table.as_mut() {
            w.error = None;
            match &message {
                M::TableLayer(v) => w.layer = v.clone(),
                M::TableApply(k, b) => {
                    if let Some(s) = w.label_styles.get_mut(*k) {
                        s.2 = *b;
                    }
                }
                M::TableSplit(b) => w.split = *b,
                M::TableRows(v) => w.max_rows = v.clone(),
                M::TableStack(v) => w.max_stack = v.clone(),
                M::TableOffset(v) => w.offset = v.clone(),
                M::TableAcross(b) => w.across = *b,
                _ => {}
            }
        }
        if matches!(message, M::TableApply(..)) {
            self.recount_parcel_table();
        }
        match message {
            M::StyleMenu(StyleList::Marker) => {
                if let Some(d) = self.parcel_style_design() {
                    d.marker_menu = !d.marker_menu;
                }
            }
            M::StyleMenu(list) => {
                if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
                    w.style_menu = if w.style_menu == Some(list) { None } else { Some(list) };
                }
            }
            M::StyleTemplateEdit => {
                if let Some(d) = self.parcel_style_design() {
                    // Measured: the window opens with its name all selected.
                    let mut text = Multiline::new(&d.name_template);
                    text.0.perform(iced::widget::text_editor::Action::SelectAll);
                    d.template_edit = Some((text, 0));
                    return iced::widget::operation::focus(iced::widget::Id::new(crate::ui::window::parcel_dialogs::TEMPLATE_NAME_ID));
                }
            }
            M::StyleTemplateText(_) | M::StyleTemplateTextEdit(_) | M::StyleTemplateField(_) | M::StyleTemplateInsert | M::StyleTemplateAdd(_) | M::StyleTemplateOk | M::StyleTemplateCancel => {
                if let Some(d) = self.parcel_style_design() {
                    match (&message, d.template_edit.as_mut()) {
                        (M::StyleTemplateText(v), Some(t)) => t.0 = Multiline::new(v),
                        // One line: Enter adds nothing.
                        (M::StyleTemplateTextEdit(iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Enter)), Some(_)) => {}
                        (M::StyleTemplateTextEdit(a), Some(t)) => t.0.0.perform(a.clone()),
                        (M::StyleTemplateField(k), Some(t)) => t.1 = *k,
                        (M::StyleTemplateAdd(k), Some(t)) => {
                            t.1 = *k;
                            let field = crate::ui::window::parcel_dialogs::TEMPLATE_FIELDS.get(t.1).copied().unwrap_or("Parcel Number");
                            t.0.0.perform(iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(std::sync::Arc::new(format!("<[{field}]>")))));
                        }
                        // Measured: Insert puts `<[field]>` at the cursor, in place
                        // of the selection.
                        (M::StyleTemplateInsert, Some(t)) => {
                            let field = crate::ui::window::parcel_dialogs::TEMPLATE_FIELDS.get(t.1).copied().unwrap_or("Parcel Number");
                            t.0.0.perform(iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(std::sync::Arc::new(format!("<[{field}]>")))));
                        }
                        (M::StyleTemplateOk, Some(_)) => {
                            if let Some((text, _)) = d.template_edit.take() {
                                d.name_template = text.text().replace(['\r', '\n'], "");
                            }
                        }
                        _ => d.template_edit = None,
                    }
                }
            }
            M::StyleSummaryGroup(..) | M::StyleSummaryAll(_) | M::StyleSummaryRow(_) => {
                if let Some(d) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.marker_edit.as_mut().or(w.style_edit.as_mut())).and_then(|e| e.design.as_mut()) {
                    match message {
                        M::StyleSummaryGroup(g, open) => {
                            if let Some(c) = d.summary_closed.get_mut(g) {
                                *c = !open;
                            }
                        }
                        M::StyleSummaryAll(open) => d.summary_closed = [!open; 2],
                        M::StyleSummaryRow(k) => d.summary_row = Some(k),
                        _ => {}
                    }
                }
            }
            M::StyleAction(list, action) => return self.parcel_style_action(list, action),
            M::StyleDetail(list) => self.parcel_style_detail(list),
            M::StyleEditName(v) => {
                if let Some(e) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.marker_edit.as_mut().or(w.style_edit.as_mut())) {
                    e.error = None;
                    e.name = v;
                }
            }
            M::StyleTab(_) | M::StyleObserve(_) | M::StyleFillDistance(_) | M::StyleTemplate(_) | M::StyleMarker(_) | M::StyleView(_) | M::StyleVisible(..) | M::StyleRowField(..) | M::StyleHatch(..) => {
                if let Some(e) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.marker_edit.as_mut().or(w.style_edit.as_mut())) {
                    e.error = None;
                    if let M::StyleTab(t) = message {
                        // Leaving a page, what was typed shows as the
                        // drawing writes it (the Summary reads these).
                        if let (Some(d), Some(tab)) = (e.design.as_mut(), self.tabs.get(self.active_tab)) {
                            normalize_design(&tab.scene.session.document, d);
                        }
                        e.tab = t;
                    } else if let Some(d) = e.design.as_mut() {
                        let view = d.view.min(d.rows.len().saturating_sub(1));
                        match message {
                            M::StyleObserve(b) => d.observe_fill = b,
                            M::StyleFillDistance(v) => d.fill_distance = v,
                            M::StyleTemplate(v) => d.name_template = v,
                            M::StyleMarker(v) => d.marker = v,
                            M::StyleView(v) => d.view = v,
                            M::StyleVisible(k, b) => {
                                if let Some(r) = d.rows[view].get_mut(k) {
                                    r.visible = b;
                                }
                            }
                            M::StyleHatch(k, f, v) => {
                                if let Some(h) = d.hatch.get_mut(view).and_then(|h| h.get_mut(k)) {
                                    match f {
                                        HatchField::Pattern => h.pattern = v,
                                        HatchField::Angle => h.angle = v,
                                        HatchField::Scale => h.scale = v,
                                    }
                                }
                            }
                            M::StyleRowField(k, f, v) => {
                                if let Some(r) = d.rows[view].get_mut(k) {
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
                }
            }
            M::MarkerPage(e) => {
                use crate::ui::window::parcel_dialogs::MarkerEdit as E;
                if let Some(m) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.marker_edit.as_mut()).and_then(|e| e.design.as_mut()).and_then(|d| d.shape.as_mut()) {
                    match e {
                        E::Type(v) => m.marker_type = v,
                        E::Custom(v) => m.custom = v,
                        E::Circle(b) => m.circle = b,
                        E::Square(b) => m.square = b,
                        E::Block(v) => m.block = v,
                        E::SizeType(v) => m.size_type = v,
                        E::Size(v) => m.size = v,
                        E::Fixed(k, v) => {
                            if let Some(f) = m.fixed.get_mut(k) {
                                *f = v;
                            }
                        }
                        E::Rotation(v) => m.rotation = v,
                        E::Orientation(v) => m.orientation = v,
                        E::LeaderStops(v) => m.leader_stops = v,
                    }
                }
                if let Some(e) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.marker_edit.as_mut()) {
                    e.error = None;
                }
            }
            M::StyleEditDescription(v) => {
                if let Some(e) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.marker_edit.as_mut().or(w.style_edit.as_mut())) {
                    e.error = None;
                    e.description = Multiline::new(&v);
                }
            }
            M::StyleEditDescriptionEdit(a) => {
                if let Some(e) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.marker_edit.as_mut().or(w.style_edit.as_mut())) {
                    e.error = None;
                    e.description.0.perform(a.clone());
                }
            }
            M::StyleEditCancel => {
                if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
                    if w.marker_edit.take().is_none() {
                        w.style_edit = None;
                    }
                }
            }
            M::StyleEditOk if self.dialogs.parcel_dialogs.create.as_ref().is_some_and(|w| w.marker_edit.is_some()) => self.marker_style_edit_ok(true),
            M::StyleEditApply if self.dialogs.parcel_dialogs.create.as_ref().is_some_and(|w| w.marker_edit.is_some()) => self.marker_style_edit_ok(false),
            M::StyleEditOk => self.parcel_style_edit_ok(true),
            M::StyleEditApply => self.parcel_style_edit_ok(false),
            M::DetailStyle(name) => {
                if let Some(d) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.style_detail.as_mut()) {
                    if let Some(k) = d.names.iter().position(|n| *n == name) {
                        d.current = k;
                    }
                }
            }
            M::DetailTab(t) => {
                if let Some(d) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.style_detail.as_mut()) {
                    d.tab = t;
                }
            }
            M::DetailClose => {
                if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
                    if let Some(d) = w.style_detail.take() {
                        let k = d.current;
                        match d.list {
                            StyleList::Parcel => w.style = k,
                            StyleList::Area => w.area_label = k,
                            StyleList::Line => w.line_label = k,
                            StyleList::Curve => w.curve_label = k,
                            StyleList::Marker => {
                                if let Some(design) = w.style_edit.as_mut().and_then(|e| e.design.as_mut()) {
                                    if let Some(name) = d.names.get(k) {
                                        design.marker = name.clone();
                                    }
                                }
                            }
                        }
                    }
                }
            }
            M::DetailCancel => {
                if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
                    w.style_detail = None;
                }
            }
            M::SiteOk if self.dialogs.parcel_dialogs.create.is_none() && self.dialogs.parcel_dialogs.site_edit.is_some() => self.parcel_site_edit_ok(true),
            M::SiteApply if self.dialogs.parcel_dialogs.create.is_none() && self.dialogs.parcel_dialogs.site_edit.is_some() => self.parcel_site_edit_ok(false),
            M::SiteCancel if self.dialogs.parcel_dialogs.create.is_none() && self.dialogs.parcel_dialogs.site_edit.is_some() => {
                self.dialogs.parcel_dialogs.site_edit = None;
                self.active_modal = None;
            }
            M::RenumberPickSite => {
                use crate::command::CadCommand;
                let i = self.active_tab;
                self.active_modal = None;
                let c = crate::modules::civil::parcel_layout::DialogPickCommand::new("renumber");
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            M::RenumberOk => self.parcel_renumber_ok(),
            M::TablePick => {
                use crate::command::CadCommand;
                let i = self.active_tab;
                self.active_modal = None;
                let c = crate::modules::annotate::point_table_cmd::PointTableCommand::parcels(Vec::new());
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            M::TableOk => self.parcel_table_ok(),
            M::PickSite | M::PickStyle => {
                use crate::command::CadCommand;
                let i = self.active_tab;
                self.active_modal = None;
                let c = crate::modules::civil::parcel_layout::DialogPickCommand::new(if matches!(message, M::PickSite) { "site" } else { "style" });
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
            }
            M::Ok => return self.parcel_create_ok(),
            M::RowOk => self.parcel_row_ok(),
            M::Help(topic) => self.command_line.push_info(
                crate::t!(match topic {
                    "objects" => "The selected lines, arcs and polylines become lot lines of the site; every area they close becomes a parcel with the style, layer and area label style picked.",
                    "layout" => "The layout tools draw lot lines on the site with these settings; every area they close becomes a parcel.",
                    "style" => "A parcel style: its information, the fill distance and name template, the section marker style and how its segments and area fill show in each view direction.",
                    "site" => "The site's name and description, how its members show in 3D, the layers of its construction geometry and the counters its parcels are numbered from.",
                    "renumber" => "The site's parcels take numbers from the starting number, by the increment, in the order a path drawn through them crosses them.",
                    "table" => "A table of the ticked label styles' parcels and the picked ones: number, area, perimeter and each segment's length and bearing; a long table splits into tables of the maximum rows, tiled across or down.",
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
            site_setup: w.sites.get(w.site).filter(|_| w.site >= w.existing_sites).and_then(|name| w.site_setups.iter().find(|p| &p.name == name)).cloned(),
            options: c3d::LotLineOptions {
                parcel_layer: Some(w.parcel_layer.clone()),
                parcel_style: w.styles.get(w.style).map(|s| Handle::new(s.1)),
                area_label_style: w.area_labels.get(w.area_label).map(|s| Handle::new(s.1)),
                attach: None,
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
                let description = s.site_setup.as_ref().map_or(String::new(), |p| p.description.text());
                let description = description.as_str();
                let site = c3d::add_site(doc, &s.site_name, description).map_err(refused)?;
                if let Some(p) = &s.site_setup {
                    let layer = |name: &str| doc.layers.get(name).map_or(Handle::new(0), |l| l.handle);
                    let number = |v: &str| v.trim().parse::<f64>().unwrap_or(0.0);
                    let count = |v: &str| v.trim().parse::<i32>().unwrap_or(1);
                    let settings = c3d::SiteSettings {
                        flatten: p.flatten,
                        elevation: number(&p.elevation),
                        tessellation: number(&p.tessellation),
                        line_layer: layer(&p.line_layer),
                        arc_layer: layer(&p.arc_layer),
                        spiral_layer: layer(&p.spiral_layer),
                        next_manual: count(&p.next_manual),
                        next_auto: count(&p.next_auto),
                    };
                    c3d::set_site_settings(doc, site, &settings).map_err(refused)?;
                }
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
        let number = |s: &str| s.trim().trim_end_matches(['m', '\'']).trim().parse::<f64>().ok().filter(|v| v.is_finite());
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
            Cleanup::Fillet => RowCleanup::Fillet,
            Cleanup::Chamfer => RowCleanup::Chamfer,
            Cleanup::None => RowCleanup::None,
        };
        let row = RightOfWay {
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
        match add_right_of_way(doc, &parcels, &row, Some(&layer)) {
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
        } else if let Some(f) = self.dock_ui.dock.float_rect(id) {
            // A floating pallet kept from an expanded session opens at the
            // height of what it shows now.
            let h = if self.palettes.parcel_layout.expanded { 440.0 } else { 120.0 };
            self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(id, f.x, f.y, f.w, h));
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

    /// A layout tool's message (measured: a warning box with OK).
    fn parcel_layout_notice(&mut self, message: &str) {
        self.palettes.traverse_notice = Some(("Parcel Layout Tools", message.to_string(), 1));
        self.active_modal = Some(crate::app::ModalKind::TraverseNotice);
    }

    /// The tool `tool` again at `step` with what it has taken.
    fn start_parcel_layout_at(&mut self, tool: Tool, step: Step, picks: Picks) {
        let i = self.active_tab;
        self.palettes.parcel_layout.current = Some(tool.keyword());
        let mut c = ParcelLayoutCommand::at(tool, step, picks, self.dialogs.parcel_dialogs.last_radius);
        if step == Step::Accept {
            if let Some((_, _, parcel, lines, _)) = self.dialogs.parcel_dialogs.pending.clone() {
                // Measured: the parcel's outline and the lines solved show
                // in red, thick, while Accept result asks.
                let mut shown: Vec<[DVec3; 2]> = lines.iter().map(|(a, b)| [a.extend(0.0), b.extend(0.0)]).collect();
                if let Some(ring) = self.parcel_ring(parcel) {
                    shown.extend((0..ring.len()).map(|k| [ring[k].extend(0.0), ring[(k + 1) % ring.len()].extend(0.0)]));
                }
                c = c.with_preview(shown, self.dialogs.parcel_dialogs.pending_marks.clone(), vec![parcel]);
            }
        }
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
            Some(t) if !self.palettes.parcel_layout.settled && !t.picks() && !matches!(t, Tool::InsertPi | Tool::DeletePi | Tool::BreakPi) => {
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

fn ring_area(r: &[Vector2]) -> f64 {
    let n = r.len();
    (0..n).map(|i| r[i].x * r[(i + 1) % n].y - r[(i + 1) % n].x * r[i].y).sum::<f64>().abs()
}

fn signed_area(r: &[DVec2]) -> f64 {
    let n = r.len();
    (0..n).map(|i| r[i].perp_dot(r[(i + 1) % n])).sum::<f64>()
}

fn seg_distance(a: DVec2, b: DVec2, p: DVec2) -> f64 {
    let e = b - a;
    let t = if e.length_squared() == 0.0 { 0.0 } else { ((p - a).dot(e) / e.length_squared()).clamp(0.0, 1.0) };
    (a + e * t).distance(p)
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

/// The line, arc or polyline inside reference `insert` nearest `p` (in
/// the drawing's coordinates).
fn xref_object_at(doc: &document::Document, insert: Handle, p: DVec2) -> Option<EntityType> {
    // A reference's block refuses the plain explode: its objects, moved
    // from the block's base point, placed by each reference in turn.
    fn children(ins: &document::entities::Insert, doc: &document::Document) -> Vec<EntityType> {
        let Some(br) = doc.block_records.get(&ins.block_name) else { return Vec::new() };
        let base = match doc.get_entity(br.block_entity_handle) {
            Some(EntityType::Block(block)) => block.base_point,
            _ => br.base_point,
        };
        let to_base = document::types::Transform::from_translation(base * -1.0);
        let local: Vec<EntityType> = br
            .entity_handles
            .iter()
            .filter_map(|h| doc.get_entity(*h).cloned())
            .map(|mut e| {
                crate::entities::transform::place_entity(&mut e, &to_base);
                e
            })
            .collect();
        ins.explode(&local)
    }
    fn leaves(e: &EntityType, doc: &document::Document, depth: usize, out: &mut Vec<EntityType>) {
        match e {
            EntityType::Insert(ins) if depth < 8 => children(ins, doc).iter().for_each(|c| leaves(c, doc, depth + 1, out)),
            _ if crate::app::civil::vertices(e).is_ok() => out.push(e.clone()),
            _ => {}
        }
    }
    // A pick may land on the reference or on an object inside it: then
    // the reference placing that object's block.
    let e = match doc.get_entity(insert)? {
        e @ EntityType::Insert(_) => e,
        picked => {
            let owner = picked.common().owner_handle;
            doc.entities().find(|e| matches!(e, EntityType::Insert(i) if doc.block_records.get(&i.block_name).is_some_and(|br| br.handle == owner)))?
        }
    };
    let mut out = Vec::new();
    leaves(e, doc, 0, &mut out);
    out.into_iter()
        .filter_map(|e| crate::entities::curve::entity_curve(&e).map(|c| (ocs_geom::geom2d::closest_point(&c.curve, [p.x, p.y]).distance, e)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, e)| e)
}

/// The record's class name (`AECC_PARCEL_SEGMENT`, `AECC_PARCEL`).
fn arch_name(doc: &document::Document, h: Handle) -> Option<String> {
    match doc.get_entity(h) {
        Some(EntityType::Extended(x)) => match &x.data {
            document::entities::ExtendedEntityData::Civil(a) => Some(a.dxf_name.clone()),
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
            Some("AECC_PARCEL") => doc.entities().filter(|e| matches!(e, EntityType::Extended(x) if matches!(&x.data, document::entities::ExtendedEntityData::Civil(a) if a.dxf_name == "AECC_PARCEL_SEGMENT"))).map(|e| e.common().handle).collect(),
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
            Some(EntityType::Extended(x)) => matches!(&x.data, document::entities::ExtendedEntityData::Civil(a) if a.parcel_site().is_some()),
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
                        Some(EntityType::Extended(x)) => matches!(&x.data, document::entities::ExtendedEntityData::Civil(a) if a.parcel_entries().is_some_and(|e| e.1.len() > 1)),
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
            Tool::SlideEdit | Tool::SwingEdit => {
                // Measured: a lot line the tools did not attach is passed
                // over without a word.
                let doc = &self.tabs[i].scene.session.document;
                if let Some((segment, _, _)) = self.lot_line_piece_at(picked, p).filter(|(h, _, _)| c3d::lot_line_attachment(doc, *h).is_some()) {
                    let picks = Picks { line: segment.value(), ..Picks::default() };
                    self.start_parcel_layout_at(tool, Step::AdjustParcel, picks);
                    return task;
                }
                self.start_parcel_layout_at(tool, Step::AttachedLine, Picks::default());
                return task;
            }
            Tool::InsertPi | Tool::DeletePi | Tool::BreakPi => {
                let step = match self.lot_line_piece_at(picked, p) {
                    Some((segment, _, _)) => {
                        let picks = Picks { line: segment.value(), ..Picks::default() };
                        self.start_parcel_layout_at(tool, Step::PiPoint, picks);
                        return task;
                    }
                    None => Step::LotLine,
                };
                self.start_parcel_layout_at(tool, step, Picks::default());
                return task;
            }
            _ => next = Tool::Idle,
        }
        self.start_parcel_layout_command(next);
        task
    }

    /// The layout parameters the pallet's grid holds.
    fn layout_sizing(&self) -> Sizing {
        let v = &self.palettes.parcel_layout.parameters;
        let number = |k: usize, d: f64| v.get(k).and_then(|t| t.trim_start().split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or(d);
        let yes = |k: usize| v.get(k).is_none_or(|t| t == "Yes" || t == "On");
        let d = Sizing::default();
        Sizing {
            min_area: number(0, d.min_area),
            min_frontage: number(1, d.min_frontage),
            frontage_at_offset: yes(2),
            frontage_offset: number(3, d.frontage_offset),
            min_width: number(4, d.min_width),
            min_depth: number(5, d.min_depth),
            use_max_depth: yes(6),
            max_depth: number(7, d.max_depth),
            automatic: yes(9),
        }
    }

    fn parcel_ring(&self, parcel: Handle) -> Option<Vec<DVec2>> {
        parcel_ring_in(&self.tabs[self.active_tab].scene.session.document, parcel)
    }
}

/// A parcel's outline (its largest ring), counterclockwise.
pub(super) fn parcel_ring_in(doc: &document::Document, parcel: Handle) -> Option<Vec<DVec2>> {
    {
        let Some(EntityType::Extended(x)) = doc.get_entity(parcel) else { return None };
        let document::entities::ExtendedEntityData::Civil(a) = &x.data else { return None };
        let faces: Vec<i32> = match a.parcel_entries() {
            Some((_, parts)) => parts.into_iter().flat_map(|e| e.faces).collect(),
            None => vec![a.parcel_face()?.1],
        };
        let Some(EntityType::Extended(site)) = doc.get_entity(Handle::new(a.parcel_site()?)) else { return None };
        let document::entities::ExtendedEntityData::Civil(sa) = &site.data else { return None };
        let container = Handle::new(sa.typed_handles().get(5)?.0);
        let Some(document::objects::ObjectType::Civil(o)) = doc.objects.get(&container) else { return None };
        let t = o.topology()?;
        let mut ring: Vec<DVec2> = faces.iter().flat_map(|f| t.face_polylines(*f)).max_by(|a, b| ring_area(a).total_cmp(&ring_area(b)))?.into_iter().map(|p| DVec2::new(p.x, p.y)).collect();
        if ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
        }
        if signed_area(&ring) < 0.0 {
            ring.reverse();
        }
        Some(ring)
    }
}

impl OpenCADStudio {

    /// The parcel a pick names: its record, else the one around the point.
    fn layout_parcel(&self, h: u64, at: DVec2) -> Option<Handle> {
        self.parcel_at_pick(Handle::new(h), Vector2::new(at.x, at.y))
    }

    /// A slide or swing line asked for (`_PARCELLAYOUT_SOLVE`): solved,
    /// then Accept result, or "No solution found." and the parameters'
    /// question.
    pub(in crate::app) fn parcel_layout_solve(&mut self, args: &str) {
        let mut parts = args.split_whitespace();
        let tool = parts.next().and_then(Tool::from_keyword).unwrap_or(Tool::Idle);
        let hex = |t: Option<&str>| t.and_then(|h| u64::from_str_radix(h, 16).ok()).unwrap_or(0);
        let parcel_pick = hex(parts.next());
        let num = |t: Option<&str>| t.and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        let at = DVec2::new(num(parts.next()), num(parts.next()));
        let line = hex(parts.next());
        let (a, b) = (DVec2::new(num(parts.next()), num(parts.next())), DVec2::new(num(parts.next()), num(parts.next())));
        let toward = DVec2::new(num(parts.next()), num(parts.next()));
        let toward = toward.is_finite().then_some(toward);
        let how = parts.next().unwrap_or("A").to_string();
        let (x, y) = (num(parts.next()), num(parts.next()));
        let picks = Picks { parcel: Some((parcel_pick, glam::DVec3::new(at.x, at.y, 0.0))), line, start: Some(a.extend(0.0)), end: Some(b.extend(0.0)), at: None, toward: toward.map(|t| t.extend(0.0)) };
        let none = |app: &mut Self| {
            app.command_line.push_info(&crate::t!("No solution found."));
            app.start_parcel_layout_at(tool, Step::NoSolution, picks);
        };
        // Editing, the attached line goes first: the parcel it parts is
        // solved again as a whole.
        let edited = (line != 0).then(|| {
            let mut doc = self.tabs[self.active_tab].scene.session.document.clone();
            c3d::set_lot_line(&mut doc, Handle::new(line), &[], None).ok().map(|_| doc)
        }).flatten();
        let found = match &edited {
            Some(doc) => c3d::parcel_at(doc, Vector2::new(at.x, at.y)).and_then(|p| parcel_ring_in(doc, p).map(|r| (p, r))),
            None => self.layout_parcel(parcel_pick, at).and_then(|p| self.parcel_ring(p).map(|r| (p, r))),
        };
        let Some((parcel, ring)) = found else { return none(self) };
        // The frontage: the parcel's boundary between its ends, the way
        // round the pointer showed.
        let Some(f) = Frontage::along(&ring, a, b, toward) else { return none(self) };
        let sizing = self.layout_sizing();
        if how == "F" {
            // Measured (also with the minimum frontage not used at the
            // offset): a frontage shorter than the minimum frontage, along
            // the boundary, is told and its start asked again.
            if f.len() + 1e-9 < sizing.min_frontage {
                let shown = self.palettes.parcel_layout.parameters.get(1).cloned().unwrap_or_default();
                let message = crate::tf!("The distance selected is less than the minimum frontage of {}.", shown).into_owned();
                self.start_parcel_layout_at(tool, Step::FrontStart, Picks { start: None, end: None, toward: None, ..picks });
                self.parcel_layout_notice(&message);
                return;
            }
            let next = if matches!(tool, Tool::SwingCreate | Tool::SwingEdit) { Step::Swing } else { Step::Angle };
            return self.start_parcel_layout_at(tool, next, picks);
        }
        let (lines, angle) = match how.as_str() {
            "S" => {
                let swing = DVec2::new(x, y);
                let l: Vec<(DVec2, DVec2)> = solve::swing_line(&f, swing, &sizing).into_iter().collect();
                let angle = l.first().map_or(0.0, |(p, q)| std::f64::consts::FRAC_PI_2 - f.dir(f.arc_of(*p)).angle_to(*q - *p));
                (l, angle)
            }
            _ => {
                // An angle is turned from the frontage where the line
                // starts; a bearing or azimuth (D) and a point give the
                // direction itself (against the frontage's first stretch).
                let dir = f.dir(0.0);
                let rel = match how.as_str() {
                    "P" => dir.angle_to(DVec2::new(x, y) - f.start()),
                    "D" => dir.angle_to(DVec2::from_angle(x)),
                    _ => x.to_radians(),
                };
                let lines = if how == "D" { solve::slide_lines_along(&f, DVec2::from_angle(x), &sizing) } else { solve::slide_lines(&f, rel, &sizing) };
                (lines, std::f64::consts::FRAC_PI_2 - rel)
            }
        };
        if lines.is_empty() {
            return none(self);
        }
        self.dialogs.parcel_dialogs.pending_marks = layout_marks(&f, &lines, &sizing);
        self.dialogs.parcel_dialogs.pending = Some((tool, picks, parcel, lines, angle));
        self.start_parcel_layout_at(tool, Step::Accept, picks);
    }

    /// Accept result answered: the solved lines are added (or, editing,
    /// the attached line moves), and the tool asks for the next parcel.
    pub(in crate::app) fn parcel_layout_accept(&mut self, yes: bool) {
        let i = self.active_tab;
        let Some((tool, picks, parcel, lines, angle)) = self.dialogs.parcel_dialogs.pending.take() else {
            return self.start_parcel_layout_command(Tool::Idle);
        };
        if !yes {
            let step = if matches!(tool, Tool::SwingCreate | Tool::SwingEdit) { Step::Swing } else { Step::Angle };
            return self.start_parcel_layout_at(tool, step, picks);
        }
        {
            let edit = matches!(tool, Tool::SlideEdit | Tool::SwingEdit);
            let index = if matches!(tool, Tool::SwingCreate | Tool::SwingEdit) { 4.0 } else { 0.0 };
            let result = if edit {
                let segment = Handle::new(picks.line);
                let run = lines.first().map(|(a, b)| vec![(Vector2::new(a.x, a.y), 0.0), (Vector2::new(b.x, b.y), 0.0)]).unwrap_or_default();
                self.push_undo_snapshot(i, "CREATEPARCELBYLAYOUT");
                let doc = &mut self.tabs[i].scene.session.document;
                c3d::set_lot_line(doc, segment, &[(run, false)], Some(angle)).map(|_| ()).map_err(|e| e.to_string())
            } else {
                self.push_undo_snapshot(i, "CREATEPARCELBYLAYOUT");
                self.add_attached_lines(i, parcel, &lines, angle, index, true)
            };
            match result {
                Ok(()) => self.parcel_layout_edited(i),
                Err(e) => self.command_line.push_error(&e),
            }
        }
        self.start_parcel_layout_at(tool, tool.first_step(), Picks::default());
    }

    /// Adds attached lot lines on `parcel`'s site with the layout tools'
    /// settings (Create Parcels - Layout), each attached at `angle`.
    /// Slide and swing lines (`empty_first`) come after an empty lot line,
    /// as the application writes them (one per accepted solution).
    fn add_attached_lines(&mut self, i: usize, parcel: Handle, lines: &[(DVec2, DVec2)], angle: f64, index: f64, empty_first: bool) -> Result<(), String> {
        let doc = &mut self.tabs[i].scene.session.document;
        let site = match doc.get_entity(parcel) {
            Some(EntityType::Extended(x)) => match &x.data {
                document::entities::ExtendedEntityData::Civil(a) => a.parcel_site().map(Handle::new),
                _ => None,
            },
            _ => None,
        }
        .ok_or_else(|| crate::t!("The parcel has no site.").into_owned())?;
        let settings = self.dialogs.parcel_dialogs.layout.clone();
        let (layer, mut options) = match &settings {
            Some(s) => (Some(s.segment_layer.clone()), s.options.clone()),
            None => (None, c3d::LotLineOptions::default()),
        };
        options.attach = Some((angle, index));
        if empty_first {
            c3d::add_empty_lot_line(doc, site, layer.as_deref()).map_err(|e| e.to_string())?;
        }
        for (a, b) in lines {
            let run = [(Vector2::new(a.x, a.y), 0.0), (Vector2::new(b.x, b.y), 0.0)];
            c3d::add_lot_line_with(doc, site, &run, false, layer.as_deref(), &options).map_err(|e| e.to_string())?;
        }
        let l = &mut self.palettes.parcel_layout;
        l.settled = true;
        Ok(())
    }

    /// A free form line (`_PARCELLAYOUT_FREE`): from the attachment point
    /// on the boundary, square to it or along the direction given, to the
    /// boundary it meets.
    pub(in crate::app) fn parcel_layout_free(&mut self, args: &str) {
        let i = self.active_tab;
        let mut parts = args.split_whitespace();
        let num = |t: Option<&str>| t.and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        let at = DVec2::new(num(parts.next()), num(parts.next()));
        let how = parts.next().unwrap_or("P").to_string();
        let (x, y) = (num(parts.next()), num(parts.next()));
        let tool = Tool::FreeForm;
        // The parcel whose boundary passes nearest the point.
        let doc = &self.tabs[i].scene.session.document;
        let parcels: Vec<Handle> = doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Extended(x) => match &x.data {
                    document::entities::ExtendedEntityData::Civil(a) if a.parcel_site().is_some() => Some(x.common.handle),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        let mut best: Option<(f64, Handle, Vec<DVec2>, DVec2, DVec2)> = None;
        for h in parcels {
            let Some(ring) = self.parcel_ring(h) else { continue };
            let Some((q, e)) = solve::nearest_on(&ring, at) else { continue };
            let inward = e.normalize().perp();
            let d = match how.as_str() {
                "A" => DVec2::from_angle(x),
                "T" => (DVec2::new(x, y) - q).normalize(),
                _ => inward,
            };
            // The parcel the line runs into.
            if d.dot(inward) <= 1e-12 {
                continue;
            }
            let dist = q.distance(at);
            if best.as_ref().is_none_or(|b| dist < b.0 - 1e-9) {
                if let Some(to) = solve::exit(&ring, q, d) {
                    best = Some((dist, h, ring, q, to));
                }
            }
        }
        if let Some((_, parcel, ring, q, to)) = best {
            let e = solve::nearest_on(&ring, q).map_or(DVec2::X, |(_, e)| e.normalize());
            let angle = std::f64::consts::FRAC_PI_2 - e.angle_to((to - q).normalize());
            self.push_undo_snapshot(i, "CREATEPARCELBYLAYOUT");
            match self.add_attached_lines(i, parcel, &[(q, to)], angle, 0.0, false) {
                Ok(()) => self.parcel_layout_edited(i),
                Err(e) => self.command_line.push_error(&e),
            }
        }
        self.start_parcel_layout_at(tool, Step::Attach, Picks::default());
    }

    /// A PI tool's point (`_PARCELLAYOUT_PI`): Insert PI adds a vertex
    /// there, Delete PI removes the vertex near it ("Unable to delete
    /// PI." when none is), Break Apart PI parts the line there by the
    /// distance back along each of its segments.
    pub(in crate::app) fn parcel_layout_pi(&mut self, args: &str) {
        let i = self.active_tab;
        let mut parts = args.split_whitespace();
        let tool = parts.next().and_then(Tool::from_keyword).unwrap_or(Tool::Idle);
        let segment = Handle::new(parts.next().and_then(|h| u64::from_str_radix(h, 16).ok()).unwrap_or(0));
        let num = |t: Option<&str>| t.and_then(|v| v.parse::<f64>().ok());
        let p = DVec2::new(num(parts.next()).unwrap_or(0.0), num(parts.next()).unwrap_or(0.0));
        let distance = num(parts.next());
        let picks = Picks { line: segment.value(), ..Picks::default() };
        let doc = &self.tabs[i].scene.session.document;
        let Some(pieces) = c3d::lot_line_pieces(doc, segment) else { return self.start_parcel_layout_at(tool, Step::LotLine, Picks::default()) };
        let closed = pieces.len() > 1 && pieces.first().map(|q| q.start) == pieces.last().map(|q| q.end);
        let mut run: Vec<(DVec2, f64)> = pieces.iter().map(|q| (DVec2::new(q.start.x, q.start.y), q.bulge)).collect();
        if !closed {
            if let Some(q) = pieces.last() {
                run.push((DVec2::new(q.end.x, q.end.y), 0.0));
            }
        }
        // Vertices the tools pick: within the pick box of the point.
        let tolerance = self.layout_pick_tolerance();
        let near = run.iter().position(|(v, _)| v.distance(p) <= tolerance);
        let to_runs = |runs: Vec<(Vec<(DVec2, f64)>, bool)>| runs.into_iter().map(|(r, c)| (r.into_iter().map(|(v, b)| (Vector2::new(v.x, v.y), b)).collect::<Vec<_>>(), c)).collect::<Vec<_>>();
        let runs = match tool {
            Tool::InsertPi => {
                // After the segment nearest the point.
                let n = run.len();
                let seg = (0..if closed { n } else { n - 1 }).min_by(|&a, &b| seg_distance(run[a].0, run[(a + 1) % n].0, p).total_cmp(&seg_distance(run[b].0, run[(b + 1) % n].0, p)));
                seg.map(|k| {
                    let mut r = run.clone();
                    r[k].1 = 0.0;
                    r.insert(k + 1, (p, 0.0));
                    vec![(r, closed)]
                })
            }
            Tool::DeletePi => near.filter(|_| run.len() > if closed { 3 } else { 2 }).map(|k| {
                let mut r = run.clone();
                r.remove(k);
                if k > 0 {
                    r[k - 1].1 = 0.0;
                }
                vec![(r, closed)]
            }),
            _ => near.and_then(|k| {
                let d = distance?;
                let n = run.len();
                let prev = if k > 0 { Some(run[k - 1].0) } else if closed { Some(run[n - 1].0) } else { None };
                let next = if k + 1 < n { Some(run[k + 1].0) } else if closed { Some(run[0].0) } else { None };
                let (prev, next) = (prev?, next?);
                let v = run[k].0;
                let before = v + (prev - v).normalize() * d;
                let after = v + (next - v).normalize() * d;
                if closed {
                    // Measured: the closed line opens there, from the point
                    // after the PI round to the one before it.
                    let mut r: Vec<(DVec2, f64)> = vec![(after, 0.0)];
                    for j in 1..n {
                        r.push(run[(k + j) % n]);
                    }
                    r.push((before, 0.0));
                    Some(vec![(r, false)])
                } else {
                    let mut first: Vec<(DVec2, f64)> = run[..k].to_vec();
                    first.push((before, 0.0));
                    let mut second = vec![(after, 0.0)];
                    second.extend_from_slice(&run[k + 1..]);
                    Some(vec![(first, false), (second, false)])
                }
            }),
        };
        match runs {
            Some(runs) => {
                self.push_undo_snapshot(i, "CREATEPARCELBYLAYOUT");
                let doc = &mut self.tabs[i].scene.session.document;
                match c3d::set_lot_line(doc, segment, &to_runs(runs), None) {
                    Ok(_) => self.parcel_layout_edited(i),
                    Err(e) => self.command_line.push_error(&e.to_string()),
                }
            }
            None if tool == Tool::DeletePi => self.command_line.push_error(&crate::t!("Unable to delete PI.")),
            None => {}
        }
        // Measured: each PI tool asks for the next point on the same line.
        self.start_parcel_layout_at(tool, Step::PiPoint, picks);
    }

    /// How near a picked point must lie to a PI: the pick box in drawing
    /// units.
    fn layout_pick_tolerance(&self) -> f64 {
        let i = self.active_tab;
        let (_, pixels) = self.tabs[i].scene.selection.borrow().view.vp_size;
        let per_px = self.tabs[i].scene.view_state.camera.borrow().ortho_size() as f64 * 2.0 / f64::from(pixels).max(1.0);
        f64::from(crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box)) * per_px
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

impl OpenCADStudio {
    /// Pick from Drawing answered (`site|style [handle]`): the site the
    /// object lies in, or the parcel's style, becomes the window's; the
    /// window comes back either way.
    fn parcel_dialog_pick(&mut self, args: &str) {
        let i = self.active_tab;
        let mut parts = args.split_whitespace();
        let what = parts.next().unwrap_or("");
        let picked = parts.next().and_then(|h| u64::from_str_radix(h, 16).ok()).map(Handle::new);
        let doc = &self.tabs[i].scene.session.document;
        let arch = |h: Handle| match doc.get_entity(h) {
            Some(EntityType::Extended(x)) => match &x.data {
                document::entities::ExtendedEntityData::Civil(a) => Some(a.clone()),
                _ => None,
            },
            _ => None,
        };
        let found = picked.and_then(|h| {
            let a = arch(h)?;
            match what {
                "style" => a.parcel_style(),
                _ if a.dxf_name == "AECC_PARCEL" => a.parcel_site().or_else(|| (a.face_name().is_some()).then_some(h.value())),
                // A member of a site: the container listing it belongs to the site.
                _ => doc.objects.values().find_map(|o| match o {
                    document::objects::ObjectType::Civil(c) if c.site_members().contains(&h.value()) => Some(c.owner.value()),
                    _ => None,
                }),
            }
        });
        if what == "editsite" {
            if let Some(site) = found {
                self.open_site_edit(Handle::new(site));
            }
            return;
        }
        if what == "renumber" {
            if let (Some(w), Some(site)) = (self.dialogs.parcel_dialogs.renumber.as_mut(), found) {
                if let Some(k) = self.dialogs.parcel_dialogs.renumber_sites.iter().position(|s| s.value() == site) {
                    w.site = k;
                }
            }
            self.active_modal = Some(ModalKind::ParcelMisc);
            return;
        }
        let d = &mut self.dialogs.parcel_dialogs;
        if let (Some(w), Some(found)) = (d.create.as_mut(), found) {
            match what {
                "style" => {
                    if let Some(k) = w.styles.iter().position(|s| s.1 == found) {
                        w.style = k;
                    }
                }
                _ => {
                    if let Some(k) = d.sites.iter().position(|s| s.value() == found).filter(|k| *k < w.existing_sites) {
                        w.site = k;
                    }
                }
            }
        }
        if self.dialogs.parcel_dialogs.create.is_some() {
            self.active_modal = Some(ModalKind::ParcelCreate);
        }
    }
}

/// A Site Properties field typed (the window over Create Parcels or on
/// its own).
pub(in crate::app) fn site_field(p: &mut SitePropsWindow, message: &M) {
    let use_flatten = crate::t!("Flatten to elevation").into_owned();
    match message {
        M::SiteTab(t) => p.tab = *t,
        M::SiteName(v) => p.name = v.clone(),
        M::SiteDescription(v) => p.description = Multiline::new(v),
        M::SiteDescriptionEdit(a) => p.description.0.perform(a.clone()),
        M::SiteDisplay(v) => p.flatten = *v == use_flatten,
        M::SiteElevation(v) => p.elevation = v.clone(),
        M::SiteTessellation(v) => p.tessellation = v.clone(),
        M::SiteLineLayer(v) => p.line_layer = v.clone(),
        M::SiteArcLayer(v) => p.arc_layer = v.clone(),
        M::SiteSpiralLayer(v) => p.spiral_layer = v.clone(),
        M::SiteNextAuto(v) => p.next_auto = v.clone(),
        M::SiteNextManual(v) => p.next_manual = v.clone(),
        _ => return,
    }
    p.error = None;
}

/// The frontage offset line: each leg of the frontage moved into the
/// parcel by `offset`, the legs joined where their lines meet, the first
/// leg run back to where the boundary behind the start (`first`, the
/// first parcel's outline) leaves its line.
fn offset_guide(f: &Frontage, first: &[DVec2], offset: f64) -> Vec<DVec2> {
    if offset <= 0.0 {
        return Vec::new();
    }
    let mut path = f.path();
    path.dedup_by(|a, b| a.distance(*b) < 1e-9);
    if path.len() < 2 {
        return Vec::new();
    }
    let start = path[0];
    let u = (path[1] - start).normalize();
    if let Some(p) = first.iter().rev().find(|p| p.distance(start) > 1e-9).filter(|p| (start - **p).normalize().dot(u) > 1.0 - 1e-9) {
        path[0] = *p;
    }
    let legs: Vec<(DVec2, DVec2)> = path
        .windows(2)
        .map(|w| {
            let n = f.inward((w[1] - w[0]).normalize()) * offset;
            (w[0] + n, w[1] + n)
        })
        .collect();
    let mut out = vec![legs[0].0];
    for w in legs.windows(2) {
        let ((a, b), (c, d)) = (w[0], w[1]);
        let (e, g) = (b - a, d - c);
        let den = e.perp_dot(g);
        out.push(if den.abs() < 1e-12 { b } else { a + e * ((c - a).perp_dot(g) / den) });
    }
    out.push(legs[legs.len() - 1].1);
    out
}

/// Whether the frontage turns a corner between arc lengths `s0` and `s1`.
fn path_turns(f: &Frontage, s0: f64, s1: f64) -> bool {
    let u = f.dir(s0);
    let steps = 64;
    (1..=steps).any(|i| f.dir((s0 + (s1 - s0) * i as f64 / steps as f64).min(s1 - 1e-6)).angle_to(u).abs() > 1e-9)
}

/// The measures the solution preview shows (measured on a 600 x 300
/// parcel cut at 150, 300 and 450): a ring at the frontage's start and a
/// chevron at its end; for each new parcel its width at the frontage offset
/// (a line between arrowheads at its sides, the far one with the green box
/// of the width that binds) and an arrowhead at the minimum frontage from
/// its near side, when the minimum frontage is used at the offset; and an
/// arrow of the minimum depth from the middle of its frontage. Each
/// parcel's measures run along the frontage where its own begins.
fn layout_marks(f: &Frontage, lines: &[(DVec2, DVec2)], s: &Sizing) -> Vec<LayoutMark> {
    let v = |p: DVec2| p.extend(0.0);
    let path = f.path();
    let end_dir = path.windows(2).rev().map(|w| w[1] - w[0]).find(|d| d.length() > 1e-12).map_or(DVec2::X, |d| d.normalize());
    let mut marks = vec![LayoutMark::Start(v(f.start())), LayoutMark::End(v(f.at(f.len())), v(end_dir))];
    let offset = if s.frontage_at_offset { s.frontage_offset } else { 0.0 };
    let all = solve::pieces(f, lines);
    let count = all.len();
    marks.extend(offset_guide(f, all.first().map(|p| p.2.as_slice()).unwrap_or(&[]), offset).windows(2).map(|w| LayoutMark::Guide(v(w[0]), v(w[1]))));
    for (k, (s0, s1, piece)) in all.into_iter().enumerate() {
        let dir = f.dir(s0);
        let n = f.inward(dir);
        let origin = f.at(s0) + n * offset;
        // The parcel's sides at the offset, as distances along it.
        let mut cross: Vec<f64> = (0..piece.len())
            .filter_map(|k| {
                let (a, b) = (piece[k], piece[(k + 1) % piece.len()]);
                let e = b - a;
                let den = dir.perp_dot(e);
                if den.abs() < 1e-12 {
                    return None;
                }
                let w = (a - origin).perp_dot(dir) / den;
                (-1e-9..=1.0 + 1e-9).contains(&w).then(|| (a - origin).perp_dot(e) / den)
            })
            .collect();
        cross.sort_by(f64::total_cmp);
        let (Some(&o0), Some(&o1)) = (cross.first(), cross.last()) else { continue };
        if o1 - o0 <= 1e-9 {
            continue;
        }
        let at = |t: f64| v(origin + dir * t);
        // A frontage that turns a corner (measured: up a side from
        // (600, 50) and along the top, minimum width 140 and depth 175):
        // the depth arrow runs from the middle of the minimum width laid
        // along the first leg from where the boundary behind the start
        // leaves its line, with the width across its far end, and no
        // width at the offset; the rest ahead of the cut has no measures.
        let turns = path_turns(f, s0, s1);
        if turns && k + 1 == count && count > 1 {
            continue;
        }
        if turns && s.min_depth > 0.0 {
            let start = f.at(s0);
            let behind = piece
                .iter()
                .rev()
                .find(|p| p.distance(start) > 1e-9)
                .filter(|p| (start - **p).normalize().dot(dir) > 1.0 - 1e-9)
                .map_or(0.0, |p| p.distance(start));
            let base = start + dir * (s.min_width / 2.0 - behind);
            let tip = base + n * s.min_depth;
            marks.push(LayoutMark::Shaft(v(base), v(tip)));
            marks.push(LayoutMark::Arrow(v(tip), v(n)));
            let half = dir * (s.min_width / 2.0);
            marks.push(LayoutMark::Line(v(tip - half), v(tip + half)));
            marks.push(LayoutMark::Arrow(v(tip - half), v(-dir)));
            marks.push(LayoutMark::Arrow(v(tip + half), v(dir)));
            continue;
        }
        if s.frontage_at_offset {
            marks.push(LayoutMark::Line(at(o0), at(o1)));
            marks.push(LayoutMark::Arrow(at(o0), v(-dir)));
            if o0 + s.min_frontage < o1 {
                marks.push(LayoutMark::Arrow(at(o0 + s.min_frontage), v(dir)));
            }
            marks.push(LayoutMark::Check(at(o1), v(dir)));
            marks.push(LayoutMark::Arrow(at(o1), v(dir)));
        }
        // The minimum depth, from the middle of the parcel's frontage.
        if s.min_depth > 0.0 {
            let mid = f.at((s0 + s1) / 2.0);
            marks.push(LayoutMark::Shaft(v(mid), v(mid + n * s.min_depth)));
            marks.push(LayoutMark::Arrow(v(mid + n * s.min_depth), v(n)));
        }
    }
    marks
}

/// A parcel name with its property fields filled in (measured: parcel 21 of
/// "Site 1" in style "Property" named
/// `<[Parcel Number]>-<[Parcel Site Name]>-<[Parcel Style Name]>-<[Parcel Address]>-<[Parcel Tax ID]>`
/// became "21-Site 1-Property-???-???"; a parcel without an address or tax
/// id shows "???").
fn name_fields(doc: &document::Document, parcel: Handle, site: Handle, name: &str) -> String {
    if !name.contains("<[") {
        return name.to_string();
    }
    let arch = match doc.get_entity(parcel) {
        Some(EntityType::Extended(x)) => match &x.data {
            document::entities::ExtendedEntityData::Civil(a) => Some(a),
            _ => None,
        },
        _ => None,
    };
    let number = arch.and_then(|a| a.parcel_face()).map(|f| f.0.to_string()).unwrap_or_else(|| "???".into());
    let style = arch.and_then(|a| a.typed_handles().get(3).map(|r| r.0)).and_then(|s| c3d::parcel_style_info(doc, Handle::new(s))).map(|i| i.name).unwrap_or_else(|| "???".into());
    let site_name = match doc.get_entity(site) {
        Some(EntityType::Extended(x)) => match &x.data {
            document::entities::ExtendedEntityData::Civil(a) => a.decode().strings.get(2).cloned(),
            _ => None,
        },
        _ => None,
    }
    .unwrap_or_else(|| "???".into());
    // Measured: a parcel without an address or tax id shows "???".
    let info = c3d::parcel_info(doc, parcel).unwrap_or_default();
    let address = info.address.filter(|a| !a.is_empty()).unwrap_or_else(|| "???".into());
    let tax_id = info.tax_id.map_or_else(|| "???".into(), |v| v.to_string());
    name.replace("<[Parcel Number]>", &number)
        .replace("<[Parcel Site Name]>", &site_name)
        .replace("<[Parcel Style Name]>", &style)
        .replace("<[Parcel Address]>", &address)
        .replace("<[Parcel Tax ID]>", &tax_id)
}

/// Fields and format options of a parcel name template: the record keeps
/// their codes, the style window shows their names (measured: the record's
/// `<[167804933(2449)]> : <[16809985(2593|2803|2817)]>` shows as
/// `<[Parcel Style Name(CP)]> : <[Parcel Number(Sn|GC|UN)]>`).
const TEMPLATE_FIELDS: &[(&str, &str)] = &[
    ("167804933", "Parcel Style Name"),
    ("16809985", "Parcel Number"),
    ("167804937", "Parcel Site Name"),
    ("67141636", "Parcel Address"),
    ("16809999", "Parcel Tax ID"),
    ("67112990", "Next Counter"),
];
const TEMPLATE_OPTIONS: &[(&str, &str)] = &[("2449", "CP"), ("2593", "Sn"), ("2803", "GC"), ("2817", "UN")];

/// A name template with its codes as names (`to_names`) or back as codes.
/// Unknown fields and options stay as they are.
fn template_text(template: &str, to_names: bool) -> String {
    let swap = |table: &[(&str, &str)], v: &str| -> String {
        table.iter().find(|(code, name)| if to_names { *code == v } else { *name == v }).map_or_else(|| v.to_string(), |(code, name)| if to_names { name.to_string() } else { code.to_string() })
    };
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find("<[") {
        out.push_str(&rest[..i + 2]);
        rest = &rest[i + 2..];
        let Some(j) = rest.find("]>") else { break };
        let field = &rest[..j];
        let (id, opts) = match field.find('(') {
            Some(k) if field.ends_with(')') => (&field[..k], Some(&field[k + 1..field.len() - 1])),
            _ => (field, None),
        };
        out.push_str(&swap(TEMPLATE_FIELDS, id));
        if let Some(opts) = opts {
            out.push('(');
            out.push_str(&opts.split('|').map(|o| swap(TEMPLATE_OPTIONS, o)).collect::<Vec<_>>().join("|"));
            out.push(')');
        }
        rest = &rest[j..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod template_text_tests {
    #[test]
    fn codes_and_names_round_trip() {
        let codes = "<[167804933(2449)]> : <[16809985(2593|2803|2817)]>";
        let names = "<[Parcel Style Name(CP)]> : <[Parcel Number(Sn|GC|UN)]>";
        assert_eq!(super::template_text(codes, true), names);
        assert_eq!(super::template_text(names, false), codes);
        assert_eq!(super::template_text("Lot <[16809985]>", true), "Lot <[Parcel Number]>");
    }
}

/// A component's name in its list (plan and model: segments then area
/// fill; section: segments; hatch lists: area fill).
fn component_name(list: usize, k: usize) -> &'static str {
    match (list, k) {
        (0 | 1, 0) | (3, _) => "Parcel Segments",
        _ => "Parcel Area Fill",
    }
}

fn color_text(c: Color) -> String {
    match c {
        Color::ByLayer => "ByLayer".into(),
        Color::ByBlock => "ByBlock".into(),
        c => match c.index() {
            Some(i @ 1..=7) => STYLE_COLORS[i as usize + 1].into(),
            Some(i) => i.to_string(),
            None => c.rgb().map_or_else(String::new, |(r, g, b)| format!("{r},{g},{b}")),
        },
    }
}

fn lineweight_text(w: i16) -> String {
    match w {
        -1 => "ByLayer".into(),
        -2 => "ByBlock".into(),
        w if w < 0 => "Default".into(),
        w => format!("{:.2} mm", f64::from(w) / 100.0),
    }
}

/// The drawing's layers and their colours (white where they have none).
fn layer_colors(doc: &document::CadDocument) -> Vec<(String, (u8, u8, u8))> {
    doc.layers.iter().map(|l| (l.name.clone(), l.color.rgb().or_else(|| l.color.index().and_then(|i| crate::ui::color_select::math::aci_rgb(i as u8))).unwrap_or((255, 255, 255)))).collect()
}

/// A parcel style's settings as Design, Section and Display show them.
fn style_design(doc: &document::CadDocument, style: Handle) -> Option<StyleDesign> {
    let st = c3d::parcel_style_settings(doc, style)?;
    // Measured: the list starts with "_No Markers" (the style record of that
    // name, or no record at all), the style's marker shown by name.
    let all = marker_styles(doc);
    let no_markers = all.iter().find(|m| m.0 == "_No Markers").map(|m| m.1);
    let markers: Vec<(String, u64)> = all.into_iter().filter(|m| m.0 != "_No Markers").collect();
    let none = crate::t!("No Markers").into_owned();
    let none_handle = match st.marker_style.value() {
        0 => 0,
        h if Some(h) == no_markers => h,
        _ => no_markers.unwrap_or(0),
    };
    let marker = markers.iter().find(|m| m.1 == st.marker_style.value()).map_or(none.clone(), |m| m.0.clone());
    let row = |list: usize| -> Vec<StyleRow> { st.lists.get(list).map_or_else(Vec::new, |l| l.iter().enumerate().map(|(k, (c, _))| style_row(doc, component_name(list, k), c)).collect()) };
    let hatch = |list: usize| -> Vec<StyleHatchRow> {
        st.lists.get(list).map_or_else(Vec::new, |l| {
            l.iter().filter_map(|(_, h)| h.as_ref()).map(|h| StyleHatchRow {
                component: "Parcel Area Fill".into(),
                // Type 0 is a user-defined single hatch: its pattern name is
                // not used and its Scale column shows the line spacing
                // (measured: the record's "ANSI31" shows as "user single";
                // a scale factor of 2.5 still shows 1.000, a spacing of 3.25
                // shows 3.250).
                pattern: if h.kind == 0 { crate::t!("user single").into_owned() } else { h.pattern.clone() },
                angle: with_units(doc, || crate::entities::common::format_angle(h.angle)),
                scale: format!("{:.3}", if h.kind == 0 { h.spacing } else { h.scale }),
            }).collect()
        })
    };
    let mut markers_shown: Vec<String> = vec![none];
    let mut marker_handles = vec![none_handle];
    let mut marker_looks = vec![None];
    for m in markers {
        markers_shown.push(m.0);
        marker_handles.push(m.1);
        marker_looks.push(marker_design(doc, Handle::new(m.1)).as_ref().and_then(crate::ui::window::parcel_preview::marker_look));
    }
    Some(StyleDesign {
        observe_fill: st.observe_fill,
        fill_distance: format!("{:.3}{}", st.fill_distance, distance_suffix(doc)),
        name_template: template_text(&st.name_template, true),
        marker,
        markers: markers_shown,
        view: 0,
        views: vec!["Plan", "Model", "Section"],
        rows: vec![row(0), row(1), row(3)],
        hatch: vec![hatch(4), hatch(5), Vec::new()],
        patterns: std::iter::once(crate::t!("user single").into_owned()).chain(crate::display::hatch_patterns::catalog().iter().map(|e| e.name.to_string())).collect(),
        shape: None,
        layers: doc.layers.iter().map(|l| l.name.clone()).collect(),
        linetypes: doc.line_types.iter().map(|l| l.name.clone()).collect(),
        marker_handles,
        no_markers: no_markers.unwrap_or(0),
        marker_menu: false,
        template_edit: None,
        layer_colors: layer_colors(doc),
        marker_looks,
        summary_closed: [false; 2],
        summary_row: None,
    })
}

/// A marker style's Marker and Display pages (see [`MarkerDesign`]).
fn marker_design(doc: &document::CadDocument, style: Handle) -> Option<StyleDesign> {
    let st = c3d::marker_style_settings(doc, style)?;
    let layer = |h: Handle| doc.layers.iter().find(|l| l.handle == h).map_or_else(|| "0".into(), |l| l.name.clone());
    let linetype = |h: Handle| doc.line_types.iter().find(|l| l.handle == h).map_or_else(|| "ByLayer".into(), |l| l.name.clone());
    let rows: Vec<Vec<StyleRow>> = st
        .lists
        .iter()
        .map(|l| {
            l.iter()
                .map(|c| StyleRow {
                    component: "Marker".into(),
                    visible: c.visible,
                    layer: layer(c.layer),
                    color: crate::t!(color_text(c.color).as_str()).into_owned(),
                    linetype: linetype(c.linetype),
                    scale: format!("{:.4}", c.linetype_scale),
                    lineweight: crate::t!(lineweight_text(c.lineweight).as_str()).into_owned(),
                })
                .collect()
        })
        .collect();
    let blocks = marker_blocks(doc);
    let m = st.marker;
    let block = blocks.iter().find(|b| b.1 == m.symbol).map(|b| b.0.clone()).unwrap_or_default();
    let shape = MarkerDesign {
        marker_type: m.marker_type,
        custom: (m.kind & 31) as u8,
        circle: m.kind & 32 != 0,
        square: m.kind & 64 != 0,
        block,
        blocks: blocks.into_iter().map(|b| b.0).collect(),
        size_type: usize::from(m.size_type.min(3)),
        size: marker_size_text(doc, m.size_type, m.size),
        fixed: m.fixed_scale.map(|v| format!("{v}")),
        rotation: format!("{:.4} (d)", m.rotation.to_degrees()),
        orientation: m.orientation,
        leader_stops: m.leader_stops,
        unit: match doc.header.insertion_units {
            6 => "m",
            2 => "'",
            _ => "",
        },
    };
    Some(StyleDesign {
        observe_fill: false,
        fill_distance: String::new(),
        name_template: String::new(),
        marker: String::new(),
        markers: Vec::new(),
        views: vec!["Plan", "Model", "Profile", "Section"],
        view: 0,
        hatch: vec![Vec::new(); rows.len()],
        patterns: Vec::new(),
        rows,
        shape: Some(shape),
        layers: doc.layers.iter().map(|l| l.name.clone()).collect(),
        linetypes: doc.line_types.iter().map(|l| l.name.clone()).collect(),
        marker_handles: Vec::new(),
        no_markers: 0,
        marker_menu: false,
        template_edit: None,
        layer_colors: layer_colors(doc),
        marker_looks: Vec::new(),
        summary_closed: [false; 2],
        summary_row: None,
    })
}

/// The blocks a marker style can draw (named, not layouts), by name.
fn marker_blocks(doc: &document::CadDocument) -> Vec<(String, Handle)> {
    let mut b: Vec<(String, Handle)> = doc.block_records.iter().filter(|r| !r.name.starts_with('*')).map(|r| (r.name.clone(), r.handle)).collect();
    b.sort_by_key(|x| x.0.to_lowercase());
    b
}

/// A marker size as the Marker page shows it (measured: "2.54mm" and
/// "2.50mm" for the drawing scale sizes 0.00254 and 0.0025 in a meter
/// drawing, "0.03" in absolute units).
fn marker_size_text(doc: &document::CadDocument, size_type: u8, size: f64) -> String {
    match (size_type, doc.header.insertion_units) {
        (0, 6) => format!("{:.2}mm", size * 1000.0),
        _ => trim_number(size),
    }
}

fn trim_number(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// `st` with the Marker and Display pages' values.
fn apply_marker_design(doc: &document::CadDocument, mut st: c3d::MarkerStyleSettings, d: &StyleDesign) -> Result<c3d::MarkerStyleSettings, String> {
    let bad = || crate::t!("Enter a number.").into_owned();
    let number = |s: &str| s.trim().trim_end_matches("(d)").trim_end_matches("mm").trim().parse::<f64>().ok().filter(|v| v.is_finite());
    if let Some(m) = &d.shape {
        let size = number(&m.size).ok_or_else(bad)?;
        let mm = m.size.trim().ends_with("mm");
        st.marker.size = if mm { size / 1000.0 } else { size };
        if st.marker.size <= 0.0 {
            return Err(bad());
        }
        st.marker.rotation = number(&m.rotation).ok_or_else(bad)?.to_radians();
        st.marker.size_type = m.size_type as u8;
        st.marker.marker_type = m.marker_type;
        st.marker.kind = u32::from(m.custom) | if m.circle { 32 } else { 0 } | if m.square { 64 } else { 0 };
        for (k, f) in m.fixed.iter().enumerate() {
            st.marker.fixed_scale[k] = number(f).ok_or_else(bad)?;
        }
        st.marker.orientation = m.orientation;
        st.marker.leader_stops = m.leader_stops;
        st.marker.symbol = marker_blocks(doc).into_iter().find(|b| b.0 == m.block).map_or(Handle::new(0), |b| b.1);
    }
    for (rows, list) in d.rows.iter().zip(st.lists.iter_mut()) {
        for (r, c) in rows.iter().zip(list.iter_mut()) {
            c.visible = r.visible;
            if let Some(l) = doc.layers.iter().find(|l| l.name == r.layer) {
                c.layer = l.handle;
            }
            if let Some(l) = doc.line_types.iter().find(|l| l.name == r.linetype) {
                c.linetype = l.handle;
            }
            c.linetype_scale = number(&r.scale).filter(|v| *v > 0.0).ok_or_else(bad)?;
            if let Some(k) = STYLE_COLORS.iter().position(|n| crate::t!(*n) == r.color.as_str() || *n == r.color) {
                c.color = match k {
                    0 => Color::ByLayer,
                    1 => Color::ByBlock,
                    k => Color::from_index((k - 1) as i16),
                };
            }
            if let Some(k) = STYLE_LINEWEIGHTS.iter().position(|n| crate::t!(*n) == r.lineweight.as_str() || *n == r.lineweight) {
                c.lineweight = match k {
                    0 => -1,
                    1 => -2,
                    2 => -3,
                    k => (STYLE_LINEWEIGHTS[k].trim_end_matches(" mm").parse::<f64>().unwrap_or(0.0) * 100.0).round() as i16,
                };
            }
        }
    }
    Ok(st)
}

/// The drawing's marker styles (named ones), by name and record.
/// The drawing's marker styles: those of the collection most of them share,
/// sorted by name as the style lists are.
fn marker_styles(doc: &document::CadDocument) -> Vec<(String, u64)> {
    let all: Vec<(String, Handle, Handle)> = doc
        .objects
        .iter()
        .filter_map(|(h, o)| match o {
            document::objects::ObjectType::Civil(a) if a.dxf_name == "AECC_ROADWAYMARKER_STYLE" => a.decode().strings.first().filter(|n| !n.is_empty()).map(|n| (n.clone(), *h, a.owner)),
            _ => None,
        })
        .collect();
    let owner = all.iter().map(|m| m.2).max_by_key(|o| all.iter().filter(|m| m.2 == *o).count());
    // Records named by a GUID are kept for other styles' use and not listed
    // (measured).
    let guid = |n: &str| n.len() == 36 && n.char_indices().all(|(k, c)| if [8, 13, 18, 23].contains(&k) { c == '-' } else { c.is_ascii_hexdigit() });
    let named: Vec<(String, Handle)> = all.into_iter().filter(|m| Some(m.2) == owner && !guid(&m.0)).map(|m| (m.0, m.1)).collect();
    sorted(&named)
}

/// The unit mark a distance of the style window carries (measured: "5.000m"
/// in a meter drawing; feet `'`).
fn distance_suffix(doc: &document::CadDocument) -> &'static str {
    match doc.header.insertion_units {
        6 => "m",
        2 => "'",
        _ => "",
    }
}

/// `f` with the units of `doc` (angles and lengths written as it writes them).
fn with_units<T>(doc: &document::CadDocument, f: impl FnOnce() -> T) -> T {
    use crate::entities::common::{set_unit_context, unit_context, UnitContext};
    let saved = unit_context();
    set_unit_context(UnitContext::from_header(&doc.header));
    let out = f();
    set_unit_context(saved);
    out
}

/// The design's typed values in the form the drawing writes them (fill
/// distance with three places and its unit, hatch angles in the drawing's
/// angle format, scales and the marker's size and rotation as the pages
/// first show them); a value that does not read is left as typed.
fn normalize_design(doc: &document::CadDocument, d: &mut StyleDesign) {
    let number = |s: &str| s.trim().trim_end_matches("(d)").trim().trim_end_matches(['m', '\'']).trim().parse::<f64>().ok().filter(|v| v.is_finite());
    if d.shape.is_none() {
        if let Some(v) = number(&d.fill_distance).filter(|v| *v >= 0.0) {
            d.fill_distance = format!("{v:.3}{}", distance_suffix(doc));
        }
    }
    for h in d.hatch.iter_mut().flatten() {
        if let Some(a) = with_units(doc, || crate::entities::common::parse_angle(&h.angle)).filter(|a| a.is_finite()) {
            h.angle = with_units(doc, || crate::entities::common::format_angle(a));
        }
        if let Some(v) = h.scale.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0) {
            h.scale = format!("{v:.3}");
        }
    }
    for r in d.rows.iter_mut().flatten() {
        if let Some(v) = r.scale.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0) {
            r.scale = format!("{v:.4}");
        }
    }
    if let Some(m) = d.shape.as_mut() {
        if let Some(v) = number(&m.rotation) {
            m.rotation = format!("{v:.4} (d)");
        }
        let mm = m.size.trim().ends_with("mm");
        if let Some(v) = m.size.trim().trim_end_matches("mm").trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0) {
            m.size = marker_size_text(doc, m.size_type as u8, if mm { v / 1000.0 } else { v });
        }
    }
}

/// `st` with the window's Design, Section and Display values.
/// A style component as a Display row shows it.
pub(super) fn style_row(doc: &document::CadDocument, component: &str, c: &c3d::ParcelStyleComponent) -> StyleRow {
    StyleRow {
        component: component.into(),
        visible: c.visible,
        layer: doc.layers.iter().find(|l| l.handle == c.layer).map_or_else(|| "0".into(), |l| l.name.clone()),
        color: crate::t!(color_text(c.color).as_str()).into_owned(),
        linetype: doc.line_types.iter().find(|l| l.handle == c.linetype).map_or_else(|| "ByLayer".into(), |l| l.name.clone()),
        scale: format!("{:.4}", c.linetype_scale),
        lineweight: crate::t!(lineweight_text(c.lineweight).as_str()).into_owned(),
    }
}

/// A Display row written back to its component.
pub(super) fn apply_row(doc: &document::CadDocument, r: &StyleRow, c: &mut c3d::ParcelStyleComponent) -> Result<(), String> {
    c.visible = r.visible;
    if let Some(l) = doc.layers.iter().find(|l| l.name == r.layer) {
        c.layer = l.handle;
    }
    if let Some(l) = doc.line_types.iter().find(|l| l.name == r.linetype) {
        c.linetype = l.handle;
    }
    c.linetype_scale = r.scale.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0).ok_or_else(|| crate::t!("Enter a number.").into_owned())?;
    if let Some(k) = STYLE_COLORS.iter().position(|n| crate::t!(*n) == r.color.as_str() || *n == r.color) {
        c.color = match k {
            0 => Color::ByLayer,
            1 => Color::ByBlock,
            k => Color::from_index((k - 1) as i16),
        };
    }
    if let Some(k) = STYLE_LINEWEIGHTS.iter().position(|n| crate::t!(*n) == r.lineweight.as_str() || *n == r.lineweight) {
        c.lineweight = match k {
            0 => -1,
            1 => -2,
            2 => -3,
            k => (STYLE_LINEWEIGHTS[k].trim_end_matches(" mm").parse::<f64>().unwrap_or(0.0) * 100.0).round() as i16,
        };
    }
    Ok(())
}

fn apply_design(doc: &document::CadDocument, mut st: c3d::ParcelStyleSettings, d: &StyleDesign) -> Result<c3d::ParcelStyleSettings, String> {
    st.observe_fill = d.observe_fill;
    st.fill_distance = d.fill_distance.trim().trim_end_matches(['m', '\'']).trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).ok_or_else(|| crate::t!("Enter a number.").into_owned())?;
    st.name_template = template_text(&d.name_template, false);
    st.marker_style = Handle::new(d.markers.iter().position(|m| *m == d.marker).and_then(|k| d.marker_handles.get(k).copied()).unwrap_or(0));
    for (view, list) in [(0, 0), (1, 1), (2, 3)] {
        for (r, (c, _)) in d.rows[view].iter().zip(st.lists[list].iter_mut()) {
            apply_row(doc, r, c)?;
        }
    }
    // A predefined pattern's Scale column is its scale factor, a
    // user-defined one's its line spacing (measured: ANSI37 at 2.5 shows
    // 2.500; a user-defined hatch shows its spacing 3.250).
    for (view, list) in [(0, 4), (1, 5)] {
        let rows = d.hatch.get(view).map_or(&[][..], |r| r.as_slice());
        for (r, h) in rows.iter().zip(st.lists[list].iter_mut().filter_map(|(_, h)| h.as_mut())) {
            // "user single" makes the row a user-defined single hatch; any
            // other name a predefined pattern.
            if r.pattern == crate::t!("user single") || r.pattern == "user single" {
                h.kind = 0;
            } else if let Some(e) = crate::display::hatch_patterns::find(&r.pattern) {
                h.kind = 1;
                h.pattern = e.name.to_string();
            }
            h.angle = with_units(doc, || crate::entities::common::parse_angle(&r.angle)).filter(|a| a.is_finite()).ok_or_else(|| crate::t!("Enter an angle.").into_owned())?;
            let v = r.scale.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0).ok_or_else(|| crate::t!("Enter a number.").into_owned())?;
            if h.kind == 0 {
                h.spacing = v;
            } else {
                h.scale = v;
            }
        }
    }
    Ok(st)
}

/// What is wrong with Site Properties' values (`taken`: another site has
/// the name).
pub(in crate::app) fn site_error(p: &SitePropsWindow, taken: bool) -> Option<String> {
    let number = |v: &str| v.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    let count = |v: &str| v.trim().parse::<i32>().ok().filter(|v| *v >= 1);
    let name = p.name.trim();
    if name.is_empty() {
        Some(crate::t!("The name must be at least one character long.").into_owned())
    } else if taken {
        Some(crate::tf!("The name, {}, is already in use.", name).into_owned())
    } else if number(&p.elevation).is_none() || number(&p.tessellation).is_none_or(|v| v <= 0.0) || count(&p.next_auto).is_none() || count(&p.next_manual).is_none() {
        Some(crate::t!("Enter a number.").into_owned())
    } else {
        None
    }
}

/// Seconds since 1970 now.
pub(super) fn now_secs() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// The user a style's Information names (measured: the login name).
pub(in crate::app) fn user_name() -> String {
    std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_default()
}

/// A time (seconds since 1970, UTC) as the style Information shows it:
/// local, `d.m.yyyy hh:mm:ss`.
pub(in crate::app) fn local_stamp(secs: Option<f64>) -> String {
    let Some(secs) = secs else { return String::new() };
    let t = (secs + crate::entities::field::utc_offset_days_at(secs.floor() as i64) * 86_400.0).floor() as i64;
    let (days, rest) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // Days since 1970 to the civil date (proleptic Gregorian).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    // Measured: the day unpadded, the month two digits ("1.03.2006").
    format!("{d}.{m:02}.{y} {:02}:{:02}:{:02}", rest / 3600, rest % 3600 / 60, rest % 60)
}

impl OpenCADStudio {
    fn style_list(&self, list: StyleList) -> (Vec<(String, u64)>, usize) {
        let Some(w) = self.dialogs.parcel_dialogs.create.as_ref() else { return (Vec::new(), 0) };
        match list {
            StyleList::Parcel => (w.styles.clone(), w.style),
            StyleList::Area => (w.area_labels.clone(), w.area_label),
            StyleList::Line => (w.line_labels.clone(), w.line_label),
            StyleList::Curve => (w.curve_labels.clone(), w.curve_label),
            // The marker styles after "_No Markers", which is picked while
            // the style has none (measured).
            StyleList::Marker => match w.style_edit.as_ref().and_then(|e| e.design.as_ref()) {
                Some(d) => (
                    d.markers.iter().cloned().zip(d.marker_handles.iter().enumerate().map(|(k, h)| if k == 0 && *h == 0 { d.no_markers } else { *h })).collect(),
                    d.markers.iter().position(|m| *m == d.marker).unwrap_or(0),
                ),
                None => (Vec::new(), 0),
            },
        }
    }

    /// The create window's style lists read again, `select` picked in
    /// `list`.
    fn refresh_style_lists(&mut self, list: StyleList, select: Handle) {
        let i = self.active_tab;
        let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() else { return };
        let command = match w.form {
            ParcelForm::Objects => "AeccCreateParcelFromObjects",
            ParcelForm::Layout => "AeccCreateParcelByLayout",
        };
        let choices = c3d::parcel_style_choices(&self.tabs[i].scene.session.document, command);
        let keep = |old: &[(String, u64)], k: usize, new: &[(String, u64)]| old.get(k).and_then(|o| new.iter().position(|n| n.1 == o.1)).unwrap_or(0);
        let styles = sorted(&choices.parcel_styles);
        let area = sorted(&choices.area_label_styles);
        let line = sorted(&choices.line_label_styles);
        let curve = sorted(&choices.curve_label_styles);
        w.style = keep(&w.styles, w.style, &styles);
        w.area_label = keep(&w.area_labels, w.area_label, &area);
        w.line_label = keep(&w.line_labels, w.line_label, &line);
        w.curve_label = keep(&w.curve_labels, w.curve_label, &curve);
        let pick = |l: &[(String, u64)]| l.iter().position(|s| s.1 == select.value());
        match list {
            StyleList::Parcel => w.style = pick(&styles).unwrap_or(w.style),
            StyleList::Area => w.area_label = pick(&area).unwrap_or(w.area_label),
            StyleList::Line => w.line_label = pick(&line).unwrap_or(w.line_label),
            StyleList::Curve => w.curve_label = pick(&curve).unwrap_or(w.curve_label),
            StyleList::Marker => {}
        }
        (w.styles, w.area_labels, w.line_labels, w.curve_labels) = (styles, area, line, curve);
        self.dialogs.parcel_dialogs.choices = choices;
    }

    /// The Design, Section and Display settings of the parcel style window.
    fn parcel_style_design(&mut self) -> Option<&mut StyleDesign> {
        self.dialogs.parcel_dialogs.create.as_mut()?.style_edit.as_mut()?.design.as_mut()
    }

    /// A style button's menu item.
    fn parcel_style_action(&mut self, list: StyleList, action: StyleAction) -> Task<Message> {
        let i = self.active_tab;
        if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
            w.style_menu = None;
        }
        let (names, k) = self.style_list(list);
        let Some(&(ref current, source)) = names.get(k) else {
            // Every action starts from a style of the list (a new one is
            // made in its collection), so an empty list says why nothing
            // happens instead (#4921).
            if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
                w.error = Some(crate::t!("The drawing has no styles in this list yet. Start the drawing from a template that has Civil styles.").into_owned());
            }
            return Task::none();
        };
        let doc = &self.tabs[i].scene.session.document;
        // A name no style of the list has: the one given, then "(n)" after it.
        let free = |base: String| std::iter::once(base.clone()).chain((2..).map(|n| format!("{base} ({n})"))).find(|n| !names.iter().any(|s| s.0.eq_ignore_ascii_case(n))).unwrap_or(base);
        // Measured: a copy is "<name> [Copy]", then "<name> [Copy 1]", ...
        let copy_name = |current: &str| std::iter::once(format!("{current} [Copy]")).chain((1..).map(|n| format!("{current} [Copy {n}]"))).find(|n| !names.iter().any(|s| s.0.eq_ignore_ascii_case(n))).unwrap_or_default();
        let now = local_stamp(Some(now_secs()));
        let edit = match (list, action) {
            // A marker style's own window (its Information): Copy shows the
            // source's like a parcel style copy does, Edit the style's.
            (StyleList::Marker, StyleAction::New) => {
                // The settings a new style starts from, read off a scratch
                // copy of the drawing.
                let mut scratch = doc.clone();
                let design = c3d::add_new_marker_style(&mut scratch, Handle::new(source), "\u{1}", &user_name(), now_secs()).ok().and_then(|h| marker_design(&scratch, h));
                let name = free(crate::t!("New Marker Style").into_owned());
                if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
                    w.marker_edit = Some(StyleEditWindow { source, editing: false, name: name.clone(), description: Multiline::default(), created_by: user_name(), created: now.clone(), modified_by: user_name(), modified: now, error: None, tab: 0, title: name, design });
                }
                return Task::none();
            }
            (StyleList::Marker, StyleAction::Copy | StyleAction::Edit) => {
                let editing = action == StyleAction::Edit;
                if let Some(info) = c3d::parcel_style_info(doc, Handle::new(source)) {
                    let window = StyleEditWindow {
                        source,
                        editing,
                        name: if editing { info.name.clone() } else { copy_name(current) },
                        description: Multiline::new(&info.description),
                        created_by: info.created_by,
                        created: if editing { local_stamp(info.created) } else { now.clone() },
                        modified_by: info.modified_by,
                        modified: if editing { local_stamp(info.modified) } else { now },
                        error: None,
                        tab: 0,
                        title: String::new(),
                        design: marker_design(doc, Handle::new(source)),
                    };
                    if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
                        w.marker_edit = Some(StyleEditWindow { title: window.name.clone(), ..window });
                    }
                }
                return Task::none();
            }
            (StyleList::Marker, _) => None,
            (_, StyleAction::Pick) => return self.on_parcel_dialog(M::PickStyle),
            // Measured: Create New starts "New Parcel Style", made by the
            // user, without a description.
            (StyleList::Parcel, StyleAction::New) => {
                let default = self.dialogs.parcel_dialogs.choices.parcel_style.map_or(source, |h| h.value());
                {
                    // The settings a new style starts from, read off a
                    // scratch copy of the drawing.
                    let mut scratch = doc.clone();
                    let design = c3d::add_new_parcel_style(&mut scratch, Handle::new(default), "\u{1}", &user_name(), now_secs()).ok().and_then(|h| style_design(&scratch, h));
                    Some(StyleEditWindow { source: default, editing: false, name: free(crate::t!("New Parcel Style").into_owned()), description: Multiline::default(), created_by: user_name(), created: now.clone(), modified_by: user_name(), modified: now, error: None, tab: 0, title: String::new(), design })
                }
            }
            // Measured: Copy Current Selection names the copy "<name> [Copy]"
            // and keeps the description and the creator.
            (StyleList::Parcel, StyleAction::Copy) => {
                let info = c3d::parcel_style_info(doc, Handle::new(source));
                Some(StyleEditWindow {
                    source,
                    editing: false,
                    name: copy_name(current),
                    description: Multiline::new(&info.as_ref().map(|i| i.description.clone()).unwrap_or_default()),
                    created_by: info.as_ref().map(|i| i.created_by.clone()).unwrap_or_default(),
                    created: now.clone(),
                    // Measured: the window shows the source's last modifier;
                    // the copy is written with the user's.
                    modified_by: info.map(|i| i.modified_by).unwrap_or_default(),
                    modified: now,
                    error: None,
                    tab: 0,
                    title: String::new(),
                    design: style_design(doc, Handle::new(source)),
                })
            }
            (StyleList::Parcel, StyleAction::Edit) => c3d::parcel_style_info(doc, Handle::new(source)).map(|info| StyleEditWindow {
                source,
                editing: true,
                name: info.name,
                description: Multiline::new(&info.description),
                created_by: info.created_by,
                created: local_stamp(info.created),
                modified_by: info.modified_by,
                modified: local_stamp(info.modified),
                error: None,
                tab: 0,
                title: String::new(),
                design: style_design(doc, Handle::new(source)),
            }),
            // A label style copies straight away (its editor is the label
            // style composer).
            (_, StyleAction::Copy) => {
                let name = free(format!("{current} [Copy]"));
                self.push_undo_snapshot(i, "CREATEPARCELFROMOBJECTS");
                match c3d::add_label_style(&mut self.tabs[i].scene.session.document, Handle::new(source), &name, |_| {}) {
                    Ok(h) => {
                        self.tabs[i].dirty = true;
                        self.refresh_style_lists(list, h);
                    }
                    Err(e) => {
                        if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
                            w.error = Some(e.to_string());
                        }
                    }
                }
                None
            }
            _ => None,
        };
        if let (Some(w), Some(mut edit)) = (self.dialogs.parcel_dialogs.create.as_mut(), edit) {
            // Measured: the title keeps the name the window opened with
            // (typing a name or Apply does not change it).
            edit.title = edit.name.clone();
            w.style_edit = Some(edit);
        }
        Task::none()
    }

    /// Style Detail of a list: each style's Information.
    fn parcel_style_detail(&mut self, list: StyleList) {
        let i = self.active_tab;
        let (names, k) = self.style_list(list);
        let doc = &self.tabs[i].scene.session.document;
        let infos = names
            .iter()
            .map(|n| match c3d::parcel_style_info(doc, Handle::new(n.1)) {
                Some(info) => [info.description, info.created_by, local_stamp(info.created), info.modified_by, local_stamp(info.modified)],
                None => Default::default(),
            })
            .collect();
        // Each style's settings, for its preview.
        let previews = names
            .iter()
            .map(|n| match list {
                StyleList::Parcel => style_design(doc, Handle::new(n.1)),
                StyleList::Marker => marker_design(doc, Handle::new(n.1)),
                _ => None,
            })
            .collect();
        if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
            w.style_menu = None;
            let current = if k < names.len() { k } else { 0 };
            if let Some(d) = w.style_edit.as_mut().and_then(|e| e.design.as_mut()) {
                d.marker_menu = false;
            }
            w.style_detail = Some(StyleDetailWindow { list, names: names.into_iter().map(|n| n.0).collect(), infos, current, previews, tab: 0 });
        }
    }

    /// The parcel style window's OK: the style is written (a new one added
    /// to the drawing at once, as the application adds it) and picked.
    fn parcel_style_edit_ok(&mut self, close: bool) {
        let i = self.active_tab;
        let Some(e) = self.dialogs.parcel_dialogs.create.as_ref().and_then(|w| w.style_edit.clone()) else { return };
        let name = e.name.trim().to_string();
        let (names, _) = self.style_list(StyleList::Parcel);
        let error = if name.is_empty() {
            Some(crate::t!("The name must be at least one character long.").into_owned())
        } else if names.iter().any(|s| s.0.eq_ignore_ascii_case(&name) && !(e.editing && s.1 == e.source)) {
            Some(crate::tf!("The name, {}, is already in use.", name).into_owned())
        } else {
            None
        };
        // The design's values are checked before anything is written, so a
        // bad value leaves the drawing as it was.
        let error = error.or_else(|| {
            let doc = &self.tabs.get(i)?.scene.session.document;
            let d = e.design.as_ref()?;
            let st = c3d::parcel_style_settings(doc, Handle::new(e.source))?;
            apply_design(doc, st, d).err()
        });
        if let Some(error) = error {
            if let Some(edit) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.style_edit.as_mut()) {
                edit.error = Some(error);
            }
            return;
        }
        self.push_undo_snapshot(i, "CREATEPARCELFROMOBJECTS");
        let doc = &mut self.tabs[i].scene.session.document;
        let result = if e.editing {
            c3d::set_parcel_style_info(doc, Handle::new(e.source), &name, &e.description.text(), &user_name(), now_secs()).map(|_| Handle::new(e.source))
        } else if e.design.is_some() && e.created_by == user_name() && e.description.text().is_empty() && e.modified_by == user_name() {
            // Create New (made by the user): the new style's own settings.
            c3d::add_new_parcel_style(doc, Handle::new(e.source), &name, &user_name(), now_secs())
        } else {
            c3d::add_parcel_style(doc, Handle::new(e.source), &name, &e.description.text(), &e.created_by, &user_name(), now_secs())
        };
        let result = result.and_then(|h| match &e.design {
            Some(d) => {
                let st = c3d::parcel_style_settings(doc, h).ok_or_else(|| document::error::DxfError::Parse("parcel style settings cannot be read".into()))?;
                match apply_design(doc, st, d) {
                    Ok(st) => c3d::set_parcel_style_settings(doc, h, &st, &user_name(), now_secs()).map(|_| h),
                    Err(m) => Err(document::error::DxfError::Parse(m)),
                }
            }
            None => Ok(h),
        });
        match result {
            Ok(h) => {
                self.tabs[i].dirty = true;
                self.finish_parcel_edit(i, &[]);
                if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
                    if close {
                        w.style_edit = None;
                    } else if let Some(edit) = w.style_edit.as_mut() {
                        // Apply: the window stays on the style written, now
                        // edited in place.
                        edit.source = h.value();
                        edit.editing = true;
                        edit.name = name.clone();
                    }
                }
                self.refresh_style_lists(StyleList::Parcel, h);
            }
            Err(err) => {
                if let Some(edit) = self.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.style_edit.as_mut()) {
                    edit.error = Some(err.to_string());
                }
            }
        }
    }

    /// OK/Apply of the marker style window: a copy of the source written
    /// with the name and description, or the style's Information.
    fn marker_style_edit_ok(&mut self, close: bool) {
        let i = self.active_tab;
        let Some(e) = self.dialogs.parcel_dialogs.create.as_ref().and_then(|w| w.marker_edit.clone()) else { return };
        let name = e.name.trim().to_string();
        let (names, _) = self.style_list(StyleList::Marker);
        let error = if name.is_empty() {
            Some(crate::t!("The name must be at least one character long.").into_owned())
        } else if names.iter().any(|s| s.0.eq_ignore_ascii_case(&name) && !(e.editing && s.1 == e.source)) {
            Some(crate::tf!("The name, {}, is already in use.", name).into_owned())
        } else {
            None
        };
        let set_error = |this: &mut Self, m: String| {
            if let Some(edit) = this.dialogs.parcel_dialogs.create.as_mut().and_then(|w| w.marker_edit.as_mut()) {
                edit.error = Some(m);
            }
        };
        if let Some(m) = error {
            return set_error(self, m);
        }
        self.push_undo_snapshot(i, "CREATEPARCELFROMOBJECTS");
        let doc = &mut self.tabs[i].scene.session.document;
        let result = if e.editing {
            c3d::set_parcel_style_info(doc, Handle::new(e.source), &name, &e.description.text(), &user_name(), now_secs()).map(|_| Handle::new(e.source))
        } else {
            c3d::add_parcel_style(doc, Handle::new(e.source), &name, &e.description.text(), &e.created_by, &user_name(), now_secs())
        };
        let result = result.and_then(|h| match &e.design {
            Some(d) => {
                let st = c3d::marker_style_settings(doc, h).ok_or_else(|| document::error::DxfError::Parse("marker style settings cannot be read".into()))?;
                match apply_marker_design(doc, st, d) {
                    Ok(st) => c3d::set_marker_style_settings(doc, h, &st, &user_name(), now_secs()).map(|_| h),
                    Err(m) => Err(document::error::DxfError::Parse(m)),
                }
            }
            None => Ok(h),
        });
        match result {
            Ok(h) => {
                self.tabs[i].dirty = true;
                self.finish_parcel_edit(i, &[]);
                // The parcel style window lists the marker styles again with
                // the one written picked.
                let doc = &self.tabs[i].scene.session.document;
                let fresh = self.dialogs.parcel_dialogs.create.as_ref().and_then(|w| w.style_edit.as_ref()).and_then(|e| style_design(doc, Handle::new(e.source)));
                if let Some(w) = self.dialogs.parcel_dialogs.create.as_mut() {
                    if let (Some(d), Some(f)) = (w.style_edit.as_mut().and_then(|e| e.design.as_mut()), fresh) {
                        d.markers = f.markers;
                        d.marker_handles = f.marker_handles;
                        if let Some(k) = d.marker_handles.iter().position(|m| *m == h.value()) {
                            d.marker = d.markers[k].clone();
                        }
                    }
                    if close {
                        w.marker_edit = None;
                    } else if let Some(edit) = w.marker_edit.as_mut() {
                        edit.source = h.value();
                        edit.editing = true;
                        edit.name = name;
                    }
                }
            }
            Err(err) => set_error(self, err.to_string()),
        }
    }

    /// Site Properties of an existing site (`AECCEDITSITE`, the site of the
    /// object picked).
    fn open_site_edit(&mut self, site: Handle) {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let Some(st) = c3d::site_settings(doc, site) else { return };
        let layer = |h: Handle| doc.layers.iter().find(|l| l.handle == h).map_or_else(|| "0".to_string(), |l| l.name.clone());
        let name = sites(doc).into_iter().find(|s| s.0 == site).map(|s| s.1).unwrap_or_default();
        let description = match doc.get_entity(site) {
            Some(EntityType::Extended(x)) => match &x.data {
                document::entities::ExtendedEntityData::Civil(a) => a.decode().strings.get(3).cloned().unwrap_or_default(),
                _ => String::new(),
            },
            _ => String::new(),
        };
        let mut layers: Vec<String> = doc.layers.iter().map(|l| l.name.clone()).collect();
        layers.sort_by_key(|l| l.to_lowercase());
        let w = SitePropsWindow {
            tab: 0,
            name,
            description: Multiline::new(&description),
            flatten: st.flatten,
            elevation: format!("{:.3}", st.elevation),
            tessellation: format!("{:.3}", st.tessellation),
            line_layer: layer(st.line_layer),
            arc_layer: layer(st.arc_layer),
            spiral_layer: layer(st.spiral_layer),
            next_auto: st.next_auto.to_string(),
            next_manual: st.next_manual.to_string(),
            error: None,
        };
        self.dialogs.parcel_dialogs.site_edit = Some((site, w, layers));
        self.active_modal = Some(ModalKind::ParcelMisc);
    }

    /// OK (`close`) or Apply of an existing site's Site Properties.
    fn parcel_site_edit_ok(&mut self, close: bool) {
        let i = self.active_tab;
        let Some((site, p, _)) = self.dialogs.parcel_dialogs.site_edit.clone() else { return };
        let doc = &self.tabs[i].scene.session.document;
        let number = |v: &str| v.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        let count = |v: &str| v.trim().parse::<i32>().ok().filter(|v| *v >= 1);
        let name = p.name.trim().to_string();
        let taken = sites(doc).into_iter().any(|s| s.0 != site && s.1.eq_ignore_ascii_case(&name));
        let error = site_error(&p, taken);
        if let Some(error) = error {
            if let Some((_, w, _)) = self.dialogs.parcel_dialogs.site_edit.as_mut() {
                w.error = Some(error);
            }
            return;
        }
        let layer = |n: &str| doc.layers.get(n).map(|l| l.handle);
        let Some(mut st) = c3d::site_settings(doc, site) else { return };
        st.flatten = p.flatten;
        st.elevation = number(&p.elevation).unwrap_or(st.elevation);
        st.tessellation = number(&p.tessellation).unwrap_or(st.tessellation);
        st.line_layer = layer(&p.line_layer).unwrap_or(st.line_layer);
        st.arc_layer = layer(&p.arc_layer).unwrap_or(st.arc_layer);
        st.spiral_layer = layer(&p.spiral_layer).unwrap_or(st.spiral_layer);
        st.next_auto = count(&p.next_auto).unwrap_or(st.next_auto);
        st.next_manual = count(&p.next_manual).unwrap_or(st.next_manual);
        self.push_undo_snapshot(i, "AECCEDITSITE");
        let doc = &mut self.tabs[i].scene.session.document;
        let result = c3d::set_site_settings(doc, site, &st).and_then(|_| c3d::set_site_name(doc, site, &name)).and_then(|_| c3d::set_site_description(doc, site, &p.description.text()));
        match result {
            Ok(()) => {
                self.finish_parcel_edit(i, &[]);
                if close {
                    self.dialogs.parcel_dialogs.site_edit = None;
                    self.active_modal = None;
                }
            }
            Err(e) => {
                if let Some((_, w, _)) = self.dialogs.parcel_dialogs.site_edit.as_mut() {
                    w.error = Some(e.to_string());
                }
            }
        }
    }

    /// Renumber/Rename Parcels (`EDITPARCELNUMBERS`): the window, on the
    /// drawing's last site, starting at its next manual counter.
    fn open_parcel_renumber(&mut self, site_only: bool) {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let found = sites(doc);
        if found.is_empty() {
            self.command_line.push_error(&crate::t!("The drawing has no site."));
            return;
        }
        let site = match self.dialogs.parcel_dialogs.renumbering {
            Some((s, _, _)) => found.iter().position(|f| f.0 == s).unwrap_or(found.len() - 1),
            None => found.len() - 1,
        };
        // Measured: the site's next manual counter, or past its highest
        // parcel number when that is higher (50 with parcels 1 to 4; 12
        // with 1, 10, 11 and 4 and the counter at 1).
        let highest = doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Extended(x) => match &x.data {
                    document::entities::ExtendedEntityData::Civil(a) if a.parcel_site() == Some(found[site].0.value()) => a.parcel_face().map(|f| f.0),
                    _ => None,
                },
                _ => None,
            })
            .max()
            .unwrap_or(0);
        let start = c3d::site_settings(doc, found[site].0).map_or(1, |s| s.next_manual).max(highest + 1);
        let increment = self.dialogs.parcel_dialogs.renumbering.map_or(1, |r| r.2);
        let keep = self.dialogs.parcel_dialogs.renumber.take();
        self.dialogs.parcel_dialogs.renumber = Some(RenumberWindow {
            sites: found.iter().map(|f| f.1.clone()).collect(),
            site,
            start: start.to_string(),
            increment: increment.to_string(),
            site_only,
            error: None,
            rename: keep.as_ref().is_some_and(|k| k.rename),
            renumber_template: self.dialogs.parcel_dialogs.renumber_template,
            rename_template: keep.as_ref().is_some_and(|k| k.rename_template),
            name: keep.as_ref().map_or_else(String::new, |k| k.name.clone()),
            digits: keep.as_ref().map_or(1, |k| k.digits),
            name_start: keep.as_ref().map_or_else(|| "1".into(), |k| k.name_start.clone()),
            name_increment: keep.as_ref().map_or_else(|| "1".into(), |k| k.name_increment.clone()),
            field: keep.as_ref().map_or(0, |k| k.field),
        });
        self.dialogs.parcel_dialogs.renumber_sites = found.into_iter().map(|f| f.0).collect();
        self.active_modal = Some(ModalKind::ParcelMisc);
    }

    fn parcel_renumber_ok(&mut self) {
        let Some(w) = self.dialogs.parcel_dialogs.renumber.clone() else { return };
        let site = self.dialogs.parcel_dialogs.renumber_sites.get(w.site).copied();
        let (start, increment) = (w.start.trim().parse::<i32>().ok(), w.increment.trim().parse::<i32>().ok());
        let (Some(site), Some(start), Some(increment)) = (site, start, increment) else {
            if let Some(w) = self.dialogs.parcel_dialogs.renumber.as_mut() {
                w.error = Some(crate::t!("Enter a number.").into_owned());
            }
            return;
        };
        let (start, increment) = match (w.site_only, self.dialogs.parcel_dialogs.renumbering) {
            (true, Some((_, n, inc))) => (n, inc),
            _ => (start, increment),
        };
        self.dialogs.parcel_dialogs.renumbering = Some((site, start, increment));
        self.dialogs.parcel_dialogs.renumber_template = w.renumber_template;
        if !w.site_only {
            self.dialogs.parcel_dialogs.renaming = if !w.rename {
                None
            } else if w.rename_template {
                Some(None)
            } else {
                let (Some(next), Some(inc)) = (w.name_start.trim().parse::<i32>().ok(), w.name_increment.trim().parse::<i32>().ok()) else {
                    if let Some(w) = self.dialogs.parcel_dialogs.renumber.as_mut() {
                        w.error = Some(crate::t!("Enter a number.").into_owned());
                    }
                    return;
                };
                Some(Some((w.name.clone(), w.digits, next, inc)))
            };
        }
        self.dialogs.parcel_dialogs.renumber = None;
        self.active_modal = None;
        self.parcel_renumber_resume(false);
    }

    /// The Renumber tool's path prompt, after its site line (measured:
    /// "Site:  Site 1").
    pub(in crate::app) fn parcel_renumber_resume(&mut self, again: bool) {
        use crate::command::CadCommand;
        let i = self.active_tab;
        let Some((site, _, _)) = self.dialogs.parcel_dialogs.renumbering else { return };
        let name = sites(&self.tabs[i].scene.session.document).into_iter().find(|s| s.0 == site).map(|s| s.1).unwrap_or_default();
        if !again {
            self.command_line.push_info(&format!("{}  {name}", crate::t!("Site:")));
        }
        let c = crate::modules::civil::parcel_layout::RenumberCommand::new(again);
        self.command_line.push_info(&c.prompt());
        self.command_line.set_step_options(c.options());
        self.tabs[i].active_cmd = Some(Box::new(c));
    }

    /// A Renumber path answered: its parcels (of the site) in the order it
    /// crosses them take the next numbers.
    fn parcel_renumber_path(&mut self, args: &str) {
        let i = self.active_tab;
        let args = args.trim();
        if args == "S" {
            return self.open_parcel_renumber(true);
        }
        let Some((site, start, increment)) = self.dialogs.parcel_dialogs.renumbering else { return };
        let doc = &self.tabs[i].scene.session.document;
        let mut paths: Vec<Vec<Vector2>> = Vec::new();
        if let Some(rest) = args.strip_prefix('P') {
            for h in rest.split_whitespace().filter_map(|h| u64::from_str_radix(h, 16).ok()) {
                if let Some(e) = doc.get_entity(Handle::new(h)) {
                    if let Ok(points) = crate::app::civil::vertices(e) {
                        paths.push(points.iter().map(|p| Vector2::new(p.0.x, p.0.y)).collect());
                    }
                }
            }
        } else {
            let v: Vec<f64> = args.split_whitespace().filter_map(|t| t.parse().ok()).collect();
            paths.push(v.chunks(2).filter(|c| c.len() == 2).map(|c| Vector2::new(c[0], c[1])).collect());
        }
        let in_site = |h: Handle| match doc.get_entity(h) {
            Some(EntityType::Extended(x)) => match &x.data {
                document::entities::ExtendedEntityData::Civil(a) => a.parcel_site() == Some(site.value()),
                _ => false,
            },
            _ => false,
        };
        // ponytail: the path is walked in small steps (a thousandth of
        // the site's extent) for the parcels it enters; an exact
        // crossing order when a parcel narrower than a step matters.
        let extent = paths.iter().flatten().fold(0.0f64, |m, p| m.max(p.x.abs()).max(p.y.abs())).max(1.0);
        let mut order: Vec<Handle> = Vec::new();
        for path in &paths {
            for w in path.windows(2) {
                let len = ((w[1].x - w[0].x).powi(2) + (w[1].y - w[0].y).powi(2)).sqrt();
                let steps = ((len / (extent * 1e-3)).ceil() as usize).clamp(1, 20_000);
                for k in 0..=steps {
                    let t = k as f64 / steps as f64;
                    let p = Vector2::new(w[0].x + (w[1].x - w[0].x) * t, w[0].y + (w[1].y - w[0].y) * t);
                    if let Some(h) = c3d::parcel_at(doc, p).filter(|h| in_site(*h)) {
                        if !order.contains(&h) {
                            order.push(h);
                        }
                    }
                }
            }
        }
        if !order.is_empty() {
            self.push_undo_snapshot(i, "EDITPARCELNUMBERS");
            let name_of = |doc: &document::CadDocument, h: Handle| match doc.get_entity(h) {
                Some(EntityType::Extended(x)) => match &x.data {
                    document::entities::ExtendedEntityData::Civil(a) => a.face_name().map(|n| n.0).filter(|n| !n.is_empty()),
                    _ => None,
                },
                _ => None,
            };
            let doc = &mut self.tabs[i].scene.session.document;
            let result = match self.dialogs.parcel_dialogs.renaming.clone() {
                // Rename: each parcel crossed takes the name, its counter
                // the next value (measured: "LOT-<[Next Counter]>" from 5
                // by 2 with three digits gave LOT-005, LOT-007).
                Some(spec) => {
                    let mut next = spec.as_ref().map_or(0, |s| s.2);
                    let mut r = Ok(());
                    for h in &order {
                        let name = spec.as_ref().map(|(name, digits, _, inc)| {
                            let v = name_fields(doc, *h, site, &name.replace(crate::ui::window::parcel_dialogs::NEXT_COUNTER, &format!("{next:0width$}", width = *digits)));
                            next += inc;
                            v
                        });
                        r = r.and_then(|_| c3d::set_parcel_name(doc, *h, name.as_deref()));
                    }
                    if let Some(Some(s)) = self.dialogs.parcel_dialogs.renaming.as_mut() {
                        s.2 = next;
                    }
                    // A rename sets the site's next manual number to 1
                    // (measured: 50 before renaming four parcels, 1 after;
                    // a second rename from 7 left it at 1).
                    r.and_then(|_| match c3d::site_settings(doc, site) {
                        Some(mut st) if st.next_manual != 1 => {
                            st.next_manual = 1;
                            c3d::set_site_settings(doc, site, &st)
                        }
                        _ => Ok(()),
                    })
                }
                None => {
                    // The names a renumber keeps (or gives back to the
                    // style's template).
                    let names: Vec<(Handle, String)> = order.iter().filter_map(|h| name_of(doc, *h).map(|n| (*h, n))).collect();
                    let template = self.dialogs.parcel_dialogs.renumber_template;
                    c3d::renumber_parcels(doc, site, &order, start, increment).and_then(|_| {
                        if template {
                            return Ok(());
                        }
                        names.iter().try_for_each(|(h, n)| c3d::set_parcel_name(doc, *h, Some(n)))
                    })
                }
            };
            match result {
                Ok(()) => {
                    self.finish_parcel_edit(i, &[]);
                    if self.dialogs.parcel_dialogs.renaming.is_none() {
                        self.dialogs.parcel_dialogs.renumbering = Some((site, start + increment * order.len() as i32, increment));
                    }
                }
                Err(e) => self.command_line.push_error(&e.to_string()),
            }
        }
        self.parcel_renumber_resume(true);
    }
}

fn start_editsite(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    let i = app.active_tab;
    let c = crate::modules::civil::parcel_layout::DialogPickCommand::new("editsite");
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["AECCEDITSITE"],
    start_editsite
));

fn start_editparcelnumbers(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_parcel_renumber(false);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EDITPARCELNUMBERS"],
    start_editparcelnumbers
));

fn start_renumber_path(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let i = app.active_tab;
    app.tabs[i].active_cmd = None;
    app.parcel_renumber_path(&command_text[crate::modules::civil::parcel_layout::RENUMBER.len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: crate::modules::civil::parcel_layout::RENUMBER, start: start_renumber_path });

fn start_dialog_pick(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let i = app.active_tab;
    app.tabs[i].active_cmd = None;
    app.parcel_dialog_pick(&command_text[crate::modules::civil::parcel_layout::DIALOG_PICK.len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: crate::modules::civil::parcel_layout::DIALOG_PICK, start: start_dialog_pick });

fn start_layout_pick(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let task = app.parcel_layout_pick(&command_text[LAYOUT_PICK.len()..]);
    Some(task.chain(app.finish_dispatch(command_text)))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: LAYOUT_PICK, start: start_layout_pick });

fn start_layout_solve(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.parcel_layout_solve(&command_text[LAYOUT_SOLVE.len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: LAYOUT_SOLVE, start: start_layout_solve });

fn start_layout_accept(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.parcel_layout_accept(command_text[LAYOUT_ACCEPT.len()..].trim() != "N");
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: LAYOUT_ACCEPT, start: start_layout_accept });

fn start_layout_free(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.parcel_layout_free(&command_text[LAYOUT_FREE.len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: LAYOUT_FREE, start: start_layout_free });

fn start_layout_pi(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.parcel_layout_pi(&command_text[LAYOUT_PI.len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: LAYOUT_PI, start: start_layout_pi });

fn start_layout_join(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.parcel_layout_join();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: LAYOUT_JOIN, start: start_layout_join });

fn start_createparcelbylayout(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_parcel_layout();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CREATEPARCELBYLAYOUT"],
    start_createparcelbylayout
));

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

/// Adds the right of way of `parcels`: for each parcel and each alignment
/// of its site crossing it, the lot lines `row.offset` to each side (see
/// [`right_of_way_lines`]). The lot lines and the parcels they make go on
/// `layer`; the parcels take the style and area label style of the parcel
/// they cut. Returns the parcels made.
fn add_right_of_way(doc: &mut document::CadDocument, parcels: &[Handle], row: &RightOfWay, layer: Option<&str>) -> Result<Vec<Handle>, String> {
    if !(row.offset > 0.0) || !row.boundary_radius.is_finite() || row.boundary_radius < 0.0 {
        return Err(crate::t!("The offset must be positive and the radii not negative.").into_owned());
    }
    let parcel = |doc: &document::CadDocument, h: Handle| match doc.get_entity(h) {
        Some(EntityType::Extended(x)) => match &x.data {
            document::entities::ExtendedEntityData::Civil(a) if a.dxf_name == "AECC_PARCEL" => Some(a.clone()),
            _ => None,
        },
        _ => None,
    };
    // Measured: the parcels are cut from the highest number down (the
    // right of way parcels are numbered in that order).
    let mut parcels = parcels.to_vec();
    parcels.sort_by_key(|h| std::cmp::Reverse(parcel(doc, *h).and_then(|a| a.parcel_face()).map_or(0, |f| f.0)));
    // The lines first, from the sites as they are; then each is added.
    let mut lines = Vec::new();
    let v = |p: Vector2| Vec2::new(p.x, p.y);
    for h in parcels {
        let Some(a) = parcel(doc, h) else { continue };
        let Some(site) = a.parcel_site().map(Handle::new) else { continue };
        let refs = a.typed_handles();
        let slot = |k: usize| refs.get(k).map(|r| Handle::new(r.0)).filter(|h| h.value() != 0);
        let geometry = c3d::site_geometry(doc, site).map_err(|e| e.to_string())?;
        let Some(ring) = geometry.faces.iter().find(|f| f.0 == h).map(|f| f.1.iter().map(|p| v(*p)).collect::<Vec<_>>()) else { continue };
        let alignments: Vec<Vec<_>> = geometry.alignments.iter().map(|path| path.iter().map(|(a, b, bulge)| (v(*a), v(*b), *bulge)).collect()).collect();
        let options = c3d::LotLineOptions { parcel_layer: layer.map(str::to_string), parcel_style: slot(3), area_label_style: slot(4), attach: None };
        for line in right_of_way_lines(&alignments, &ring, row) {
            lines.push((site, line.into_iter().map(|(p, bulge)| (Vector2::new(p.x, p.y), bulge)).collect::<Vec<_>>(), options.clone()));
        }
    }
    let mut made = Vec::new();
    for (site, points, options) in lines {
        let (_, parcels) = c3d::add_lot_line_with(doc, site, &points, false, layer, &options).map_err(|e| e.to_string())?;
        made.extend(parcels);
    }
    Ok(made)
}
