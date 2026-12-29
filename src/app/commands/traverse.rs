//! The civil Traverse Editor (TRAVERSEEDITOR) and Traverse Adjustment
//! (TRAVERSEADJUSTMENT): the editor's rows drawn as COGO points, one
//! polyline per run, side shot lines and temporary labels; `.trv2` files;
//! the adjustment window, its reports and the adjustment applied to the
//! drawing.

use document::classes::aec::civil as c3d;
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};
use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::traverse::{self as trv, AngleFormat, CurveMode, Method, Row, Side};
use crate::modules::civil::traverse_pick::{DirectionPick, PointPick, PolylinePick, RenumberPrompt, DIRECTION_PICKED, POINT_PICKED, POLYLINE_PICKED, RENUMBER_PICKED};
use crate::scene::ChangeKind;
use crate::ui::dock::PanelId;
use crate::ui::traverse_editor::{DrawMode, Drawn, EditorSettings, Pending, RowAction, SettingsMsg, SettingsWindow, TraverseMsg, UnsavedAnswer, ZoomMode};
use crate::ui::window::traverse_adjust::{AdjustMsg, AdjustSettings, AdjustSettingsMsg, AdjustSettingsWindow, AdjustWindow, PointField};

const LABEL: &str = "TRAVERSEEDITOR";

/// Whether the drawing's units are metric (the `.trv2` header's flag).
fn metric(doc: &document::Document) -> bool {
    !matches!(doc.header.insertion_units, 1 | 2 | 3 | 8 | 9 | 10 | 21)
}

/// The handle of COGO point `number`.
fn point_handle(doc: &document::Document, number: u32) -> Option<Handle> {
    doc.entities().find_map(|e| (crate::modules::civil::traverse_pick::cogo_number(e) == Some(number)).then(|| e.common().handle))
}

/// A layer of the drawing, added with `color` (Continuous) when missing.
fn ensure_layer(doc: &mut document::Document, name: &str, color: i16) -> Option<u64> {
    if !doc.layers.contains(name) {
        let mut layer = document::tables::Layer::new(name);
        layer.handle = doc.allocate_handle();
        layer.color = document::types::Color::from_index(color);
        layer.line_type = "Continuous".into();
        let _ = doc.layers.add(layer);
    }
    doc.layers.get(name).map(|l| l.handle.value())
}

/// The point label style the editor's points take: the one a new drawing
/// has (measured in a metric and a feet drawing),
/// "Point#-Elevation-Description" on layer V-NODE-TEXT (colour 11), its
/// texts (number, elevation, description) by layer in the stroke font
/// simplex, the number over and the
/// description under the elevation, which is to the right of the marker
/// with two decimals; metric texts 2.5 mm high.
fn traverse_point_label_style(doc: &mut document::Document) -> Option<Handle> {
    const NAME: &str = "Point#-Elevation-Description";
    let metric = metric(doc);
    let named = doc.objects.values().find_map(|o| match o {
        document::objects::ObjectType::Civil(a) if a.dxf_name == "AECC_LABEL_COLLECTOR_STYLE" && a.decode().strings.first().is_some_and(|s| s == NAME) => Some(a.handle),
        _ => None,
    });
    if named.is_some() {
        return named;
    }
    let layer = ensure_layer(doc, "V-NODE-TEXT", 11)?;
    let font = font_text_style(doc, "simplex.shx", "Simplex").map(|f| f.1);
    c3d::add_point_label_style(doc, NAME, |s| {
        s.settings.layer = Some(layer);
        s.settings.text_style = font;
        s.settings.dragged.stacked = Some(false);
        for c in &mut s.components {
            if metric {
                c.height = Some(0.0025);
                c.border.gap = 0.00075;
            } else {
                c.border.gap = 0.0020833333333333333;
            }
            c.x_offset = 0.0;
            // Measured: number, elevation and description all ByLayer (the
            // elevation drew red, the colour of the point's own layer).
            c.text_color = Some(document::types::Color::ByLayer);
            if c.contents.starts_with("<[16797697(") {
                c.contents = "<[16797697(2593)]>".into();
            } else if c.contents.starts_with("<[33574914(") {
                c.contents = if metric { "<[33574914(2098|2387|2433|2657|2593|2609)]>" } else { "<[33574914(2097|2387|2433|2657|2593|2609)]>" }.into();
            }
        }
    })
    .ok()
}

/// A text style of the drawing in font `file` ("simplex.shx",
/// "arial.ttf"): the first that has it, else one added as `name`.
fn font_text_style(doc: &mut document::Document, file: &str, name: &str) -> Option<(String, u64)> {
    let stem = |f: &str| f.rsplit(['/', '\\']).next().unwrap_or(f).split('.').next().unwrap_or("").to_ascii_lowercase();
    let want = stem(file);
    if let Some(s) = doc.text_styles.iter().find(|s| stem(&s.font_file) == want) {
        return Some((s.name.clone(), s.handle.value()));
    }
    if doc.text_styles.get(name).is_none() {
        let mut style = document::tables::TextStyle::new(name);
        style.handle = doc.allocate_handle();
        style.font_file = file.into();
        let _ = doc.text_styles.add(style);
    }
    doc.text_styles.get(name).map(|s| (s.name.clone(), s.handle.value()))
}

/// A drawing point found by its number or name.
fn drawing_point(points: &[c3d::CogoPoint], s: &str) -> Option<[f64; 2]> {
    let s = s.trim();
    let n = s.parse::<u32>().ok();
    points
        .iter()
        .find(|p| Some(p.number) == n || p.name.as_deref().is_some_and(|m| m.eq_ignore_ascii_case(s)))
        .map(|p| [p.position.x, p.position.y])
}

#[cfg(not(target_arch = "wasm32"))]
fn read_text(path: &std::path::Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| e.to_string())
}

#[cfg(target_arch = "wasm32")]
fn read_text(_path: &std::path::Path) -> Result<String, String> {
    Err("Files are not available here.".into())
}

#[cfg(not(target_arch = "wasm32"))]
fn write_bytes(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

#[cfg(target_arch = "wasm32")]
fn write_bytes(_path: &std::path::Path, _bytes: &[u8]) -> Result<(), String> {
    Err("Files are not available here.".into())
}

/// A file picked with `filters`, sent back as `done(path)`.
fn pick(save: bool, title: String, name: Option<String>, filters: Vec<(String, Vec<&'static str>)>, done: fn(Option<std::path::PathBuf>) -> Message) -> Task<Message> {
    Task::perform(
        async move {
            let mut d = crate::sys::FileDialog::new().set_title(title.as_str());
            for (n, ext) in &filters {
                d = d.add_filter(n.as_str(), ext);
            }
            if let Some(n) = name {
                d = d.set_file_name(n);
            }
            let h = if save { d.save_file().await } else { d.pick_file().await }?;
            Some(crate::sys::handle_path(&h))
        },
        done,
    )
}

fn settings_from(p: &trv::Prefs) -> EditorSettings {
    EditorSettings {
        label_auto_scale: p.label_auto_scale,
        format: if p.decimal_dms { AngleFormat::DecimalDms } else { AngleFormat::Decimal },
        overwrite: p.overwrite,
        erase_on_new: p.erase_on_new,
        erase_on_open: p.erase_on_open,
        erase_on_load: p.erase_on_load,
        erase_on_close: p.erase_on_close,
    }
}

impl OpenCADStudio {
    // ── The editor ──────────────────────────────────────────────────────

    /// TRAVERSEEDITOR: the pallet, along the bottom of the drawing the
    /// first time.
    pub(crate) fn open_traverse_editor(&mut self) {
        let p = self.prefs.traverse.clone();
        let t = &mut self.palettes.traverse;
        if !t.open {
            t.settings = settings_from(&p);
            t.draw = DrawMode::ALL.get(usize::from(p.draw)).copied().unwrap_or_default();
            t.zoom = ZoomMode::ALL.get(usize::from(p.zoom)).copied().unwrap_or_default();
            t.arcs = p.arcs;
        }
        t.open = true;
        t.ensure_new_row();
        let id = PanelId::TraverseEditor;
        if !self.dock_ui.dock.is_placed(id) {
            let (ww, wh) = self.dock_workspace_size();
            let h = 280.0_f32.min(wh * 0.5);
            self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(id, 0.0, (wh - h).max(0.0), ww, h));
        }
        self.dock_ui.dock.raise_float(id);
        self.dock_reveal(id);
        self.save_config();
    }

    /// The editor belongs to a drawing (measured): another drawing shows its
    /// own (none until opened there), coming back shows this one again with
    /// its traverse.
    pub(crate) fn traverse_sync_tab(&mut self) -> Task<Message> {
        let Some(cur) = self.tabs.get(self.active_tab).map(|t| t.id) else { return Task::none() };
        let p = &mut self.palettes;
        let Some(owner) = p.traverse_owner.replace(cur) else { return Task::none() };
        if owner == cur {
            return Task::none();
        }
        // Reopened at start (the settings kept it open) while the Start page
        // showed: it belongs to the first drawing shown, not to the Start
        // page (#4892).
        if p.traverse.open && self.tabs.iter().any(|t| t.id == owner && t.is_start) {
            return Task::none();
        }
        let was_open = p.traverse.open;
        let mine = p.traverse_docs.remove(&cur).unwrap_or_default();
        let theirs = std::mem::replace(&mut p.traverse, mine);
        if self.tabs.iter().any(|t| t.id == owner) {
            p.traverse_docs.insert(owner, theirs);
        }
        p.traverse_docs.retain(|id, _| self.tabs.iter().any(|t| t.id == *id));
        let open = p.traverse.open;
        if open == was_open {
            return Task::none();
        }
        if open {
            self.dock_ui.dock.raise_float(PanelId::TraverseEditor);
        }
        let task = self.dock_set_open(PanelId::TraverseEditor, open);
        self.palettes.traverse.open = open;
        task
    }

    /// Zooms frame what they frame beside the floated editor, not under it.
    pub(crate) fn traverse_sync_cover(&mut self) {
        let id = PanelId::TraverseEditor;
        let floated = self.palettes.traverse.open && self.dock_panel_visible(id) && self.dock_bottom_inset() <= 0.0;
        let left = self.dock_edge_insets().0;
        let cover = floated.then(|| self.dock_ui.dock.float_rect(id)).flatten().map(|f| {
            let (_, wh) = self.dock_workspace_size();
            let tab = &self.tabs[self.active_tab];
            let (_, vh) = tab.scene.selection.borrow().view.vp_size;
            let top = wh - vh - tab.dock_inset.map_or(0.0, |d| d.2);
            // The drawing starts after the left dock (one on the right
            // takes no room on this side).
            // The frame: the pallet, its title bar and contour.
            let outer = f.w + crate::ui::dock::DOCK_FLOAT_BAR_W + 2.0 * crate::ui::style::kit_metrics::line();
            [f.x - left, f.y - top, outer, f.h]
        });
        if let Some(tab) = self.tabs.get(self.active_tab) {
            tab.scene.view_state.fit_cover.set(cover);
        }
    }

    /// The pallet's close button: asks about unsaved changes first.
    pub(crate) fn close_traverse_editor(&mut self) -> Task<Message> {
        if self.palettes.traverse.dirty {
            self.palettes.traverse.pending = Some(Pending::Close);
            self.active_modal = Some(crate::app::ModalKind::TraverseUnsaved);
            return Task::none();
        }
        self.traverse_closed()
    }

    fn traverse_closed(&mut self) -> Task<Message> {
        if self.palettes.traverse.settings.erase_on_close {
            self.traverse_erase();
        }
        self.palettes.traverse.open = false;
        self.palettes.traverse.dirty = false;
        let i = self.active_tab;
        self.tabs[i].scene.keep_temp_graphics();
        self.dock_set_open(PanelId::TraverseEditor, false)
    }

    fn traverse_save_prefs(&mut self) {
        let t = &self.palettes.traverse;
        let p = &mut self.prefs.traverse;
        p.label_auto_scale = t.settings.label_auto_scale;
        p.decimal_dms = t.settings.format == AngleFormat::DecimalDms;
        p.overwrite = t.settings.overwrite;
        p.erase_on_new = t.settings.erase_on_new;
        p.erase_on_open = t.settings.erase_on_open;
        p.erase_on_load = t.settings.erase_on_load;
        p.erase_on_close = t.settings.erase_on_close;
        p.draw = DrawMode::ALL.iter().position(|d| *d == t.draw).unwrap_or(0) as u8;
        p.zoom = ZoomMode::ALL.iter().position(|d| *d == t.zoom).unwrap_or(0) as u8;
        p.arcs = t.arcs;
        self.save_config();
    }

    pub(crate) fn on_traverse(&mut self, m: TraverseMsg) -> Task<Message> {
        let t = &mut self.palettes.traverse;
        if !matches!(
            m,
            TraverseMsg::Edit(..)
                | TraverseMsg::ToggleMenu(_)
                | TraverseMsg::GridScrolled(_)
                | TraverseMsg::RowsScrolled(..)
                | TraverseMsg::ScrollGrid(_)
        ) {
            t.menu = None;
        }
        match m {
            TraverseMsg::GridScrolled(x) => {
                return iced::widget::operation::scroll_to(
                    iced::widget::Id::new(crate::ui::traverse_editor::HEADER_SCROLL),
                    iced::widget::scrollable::AbsoluteOffset { x, y: 0.0 },
                );
            }
            TraverseMsg::RowsScrolled(x, view) => {
                t.list_keys.view = Some(view);
                return self.on_traverse(TraverseMsg::GridScrolled(x));
            }
            // A scroll set by a program does not report itself, so the
            // headings are moved here as the rows' own report would.
            TraverseMsg::ScrollGrid(x) => {
                let rows = iced::widget::operation::scroll_to(
                    iced::widget::Id::new(crate::ui::traverse_editor::ROWS_SCROLL),
                    iced::widget::scrollable::AbsoluteOffset { x: Some(x), y: None },
                );
                return Task::batch([rows, self.on_traverse(TraverseMsg::GridScrolled(x))]);
            }
            TraverseMsg::New => return self.traverse_guarded(Pending::New),
            TraverseMsg::Open => return self.traverse_guarded(Pending::Open),
            TraverseMsg::LoadFromEntity => return self.traverse_guarded(Pending::LoadFromEntity),
            TraverseMsg::Save => return self.traverse_save(false),
            TraverseMsg::SaveAs => return self.traverse_save(true),
            TraverseMsg::Balance => {
                // Measured: fewer than three sides stops here; a traverse
                // not saved from the editor since it was opened (or changed
                // since) is offered a save to a new file first, and a
                // cancelled save uses the traverse's own file.
                // The count is of solved rows, the Point row too (measured:
                // Point + 1 Line stops, Point + 2 Lines goes on).
                let sides = t.solved.iter().filter(|s| matches!(s, Some(Ok(_)))).count();
                if sides < 3 {
                    self.traverse_notice("Invoke balance tool failed", "Current traverse has less than 3 sides. No adjustment is needed. ", 1);
                } else if t.saved && !t.dirty {
                    return self.on_traverse(TraverseMsg::BalancePath(None));
                } else {
                    return pick(true, crate::t!("Save As").into_owned(), None, vec![(crate::t!("Traverse2 files").into_owned() + " (*.trv2)", vec!["trv2"])], |p| Message::Traverse(TraverseMsg::BalancePath(p)));
                }
            }
            TraverseMsg::BalancePath(p) => {
                if let Some(p) = p {
                    self.traverse_write(&p);
                }
                match self.palettes.traverse.path.clone() {
                    Some(p) => {
                        // The tool replaces the editor (measured): it closes
                        // and its labels go.
                        self.traverse_erase();
                        let task = self.traverse_closed();
                        self.open_traverse_adjustment(Some(p.display().to_string()));
                        return task;
                    }
                    // Measured: this one has no icon.
                    None => self.traverse_notice("Invoke balance tool failed", "No traverse file exists and cannot load traverse adjustment tool", 0),
                }
            }
            TraverseMsg::Settings => {
                self.palettes.traverse_settings = Some(SettingsWindow { settings: self.palettes.traverse.settings, conflict_open: false });
                self.active_modal = Some(crate::app::ModalKind::TraverseSettings);
            }
            TraverseMsg::Dock(bottom) => {
                let (ww, wh) = self.dock_workspace_size();
                let h = self.dock_ui.dock.float_rect(PanelId::TraverseEditor).map_or(280.0, |f| f.h).min(wh * 0.5);
                // Floated again where it last floated, else in a corner.
                let now = self.dock_ui.dock.float_rect(PanelId::TraverseEditor);
                let docked = self.dock_bottom_inset() > 0.0;
                let rect = if bottom {
                    if let (Some(f), false) = (now, docked) {
                        self.palettes.traverse_float_at = Some((f.x, f.y, f.w, f.h));
                    }
                    (0.0, (wh - h).max(0.0), ww, h)
                } else if let Some(at) = self.palettes.traverse_float_at {
                    at
                } else {
                    // As wide as all its grid's columns (over a dock beside the
                    // drawing if need be, narrower only where the window is),
                    // six rows tall, in the corner of the
                    // drawing that covers least of the traverse.
                    let tab = &self.tabs[self.active_tab];
                    let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
                    // The frame adds its title bar and contour to the pallet.
                    let chrome = crate::ui::dock::DOCK_FLOAT_BAR_W + 2.0 * crate::ui::style::kit_metrics::line();
                    let w = crate::ui::traverse_editor::content_width(self.palettes.traverse.arcs).min(ww - 16.0 - chrome);
                    let h = crate::ui::traverse_editor::FLOAT_HEIGHT.min(wh * 0.5);
                    let inset = tab.dock_inset.map_or(0.0, |d| d.2);
                    let top = wh - vh - inset;
                    // The drawing's corners, between the docks on either side.
                    let left = self.dock_edge_insets().0;
                    let inside = |x: f32| x.min(ww - w - chrome - 8.0).max(8.0);
                    let xs = [inside(left + 8.0), inside(left + vw - w - chrome - 8.0)];
                    let ys = [top + 8.0, (wh - h - self.command_line_band() - 8.0).max(0.0)];
                    // Where the traverse will be once floated: the drawing
                    // then takes the docked editor's room (the command bar
                    // stays), keeping its centre and showing as much height,
                    // so everything grows about the centre by the new height
                    // over the old.
                    let grown = vh + (inset - self.command_line_band()).max(0.0);
                    let k = if vh > 1.0 { grown / vh } else { 1.0 };
                    let traverse = self.traverse_screen_box().map(|(x0, y0, x1, y1)| {
                        let x = |v: f32| left + vw / 2.0 + (v - vw / 2.0) * k;
                        let y = |v: f32| top + grown / 2.0 + (v - vh / 2.0) * k;
                        (x(x0), y(y0), x(x1), y(y1))
                    });
                    let cover = |x: f32, y: f32| {
                        traverse.map_or(0.0, |(x0, y0, x1, y1)| ((x + w + chrome).min(x1) - x.max(x0)).max(0.0) * ((y + h).min(y1) - y.max(y0)).max(0.0))
                    };
                    let mut best = (xs[1], ys[1]);
                    for y in ys.into_iter().rev() {
                        for x in xs.into_iter().rev() {
                            if cover(x, y) < cover(best.0, best.1) {
                                best = (x, y);
                            }
                        }
                    }
                    (best.0, best.1, w, h)
                };
                self.dock_ui.dock.float(crate::ui::dock::FloatPanel::new(PanelId::TraverseEditor, rect.0, rect.1, rect.2, rect.3));
                self.dock_ui.dock.raise_float(PanelId::TraverseEditor);
            }
            TraverseMsg::Help => self.command_line.push_info(crate::t!("Traverse Editor: type a row per side; Point rows start the traverse at a coordinate or a COGO point, Lines and arcs turn clockwise from the back sight, a bearing (N45E) gives the direction itself.").as_ref()),
            TraverseMsg::ToggleMenu(menu) => t.menu = Some(menu),
            TraverseMsg::CloseMenu => {}
            TraverseMsg::Draw(d) => {
                t.draw = d;
                self.traverse_save_prefs();
                self.traverse_redraw();
            }
            TraverseMsg::Zoom(z) => {
                t.zoom = z;
                self.traverse_save_prefs();
            }
            TraverseMsg::Erase => self.traverse_erase(),
            TraverseMsg::Arcs(a) => {
                t.arcs = a;
                self.traverse_save_prefs();
            }
            TraverseMsg::Select(k) => {
                let commit = t.editing.take().is_some();
                t.selected = k.min(t.rows.len().saturating_sub(1));
                if commit {
                    self.traverse_redraw();
                } else {
                    self.traverse_zoom();
                    self.traverse_labels();
                }
                self.palettes.traverse.list_keys.active = true;
            }
            TraverseMsg::Step(direction) => return self.traverse_step(direction),
            TraverseMsg::Focus(k, c) => {
                // Measured: choosing a cell opens it for editing with its
                // value selected (the grid edits on entering a cell).
                let task = self.on_traverse(TraverseMsg::Select(k));
                self.palettes.traverse.list_keys.active = false;
                let id = crate::ui::traverse_editor::cell_id(k, c);
                return Task::batch([task, iced::widget::operation::focus(id.clone()), iced::widget::operation::select_all(id)]);
            }
            TraverseMsg::Edit(k, c, v) => {
                let previous = t.editing;
                let snapshot = t.rows.get(k).cloned();
                if let Some(r) = t.rows.get_mut(k) {
                    r.set(c, v);
                    // Measured: a new length on a Chord Arc with a kept chord
                    // works out the radius again.
                    if c == trv::Cell::Length && r.side == trv::Side::ChordArc && r.distance.trim().is_empty() && r.chord.is_some() {
                        r.radius.clear();
                    }
                    // Measured: once a Chord Arc with its chord and radius is
                    // edited, a length kept from its file is worked out from
                    // them again (shown in italics).
                    if r.side == trv::Side::ChordArc && !matches!(c, trv::Cell::Length | trv::Cell::Delta) && !r.distance.trim().is_empty() && !r.radius.trim().is_empty() {
                        r.length.clear();
                        r.delta.clear();
                    }
                    t.dirty = true;
                }
                t.editing = Some((k, c));
                t.selected = k;
                t.list_keys.active = false;
                if previous.is_some_and(|p| p.0 != k) {
                    self.traverse_redraw();
                }
                let t = &mut self.palettes.traverse;
                if t.before.as_ref().is_none_or(|b| b.0 != k) {
                    t.before = snapshot.map(|s| (k, s));
                }
            }
            TraverseMsg::Commit => {
                t.editing = None;
                t.ensure_new_row();
                self.traverse_redraw();
            }
            TraverseMsg::SetSide(k, side) => {
                if let Some(r) = t.rows.get_mut(k) {
                    r.side = side;
                    r.chord = None;
                    for c in trv::Cell::ALL {
                        if !c.editable(side) {
                            r.set(c, String::new());
                        }
                    }
                    t.dirty = true;
                }
                t.selected = k;
                t.ensure_new_row();
                self.traverse_redraw();
            }
            TraverseMsg::Row(k, a) => match a {
                RowAction::Copy | RowAction::CopySelected => {
                    let text = t.clipboard_text((a == RowAction::CopySelected).then_some(t.selected));
                    return iced::clipboard::write(text).discard();
                }
                RowAction::Renumber => {
                    let k = t.selected;
                    let i = self.active_tab;
                    let doc = &self.tabs[i].scene.session.document;
                    let number = t.drawn.get(k).and_then(|d| d.point).and_then(|h| doc.get_entity(Handle::new(h))).and_then(crate::modules::civil::traverse_pick::cogo_number);
                    if let Some(n) = number {
                        self.traverse_start_pick(Box::new(RenumberPrompt { row: k, default: n }));
                    }
                }
                RowAction::Delete => {
                    // The row's point and side shot line go with it (measured).
                    let gone: Vec<Handle> = t.drawn.get(k).map(|d| [d.point, d.line].into_iter().flatten().map(Handle::new).collect()).unwrap_or_default();
                    t.row_action(k, a);
                    let i = self.active_tab;
                    let gone: Vec<Handle> = gone.into_iter().filter(|h| self.tabs[i].scene.session.document.get_entity(*h).is_some()).collect();
                    if !gone.is_empty() {
                        self.push_undo_snapshot(i, LABEL);
                        for h in &gone {
                            let _ = c3d::remove_cogo_point(&mut self.tabs[i].scene.session.document, *h);
                        }
                        self.tabs[i].scene.erase_entities(&gone);
                        self.tabs[i].dirty = true;
                        self.finish_pending_history(i);
                    }
                    self.traverse_redraw();
                }
                _ => {
                    t.row_action(k, a);
                    self.traverse_redraw();
                }
            },
            TraverseMsg::PickPoint(k) => {
                let c = PointPick::new(format!("row:{k}"), crate::t!("Select a point:").into_owned());
                self.traverse_start_pick(Box::new(c));
            }
            TraverseMsg::OpenPath(p) => self.traverse_open_path(&p),
            TraverseMsg::SavePath(p) => self.traverse_write(&p),
            TraverseMsg::Picked(_) => {}
        }
        Task::none()
    }

    fn traverse_start_pick(&mut self, c: Box<dyn crate::command::CadCommand>) {
        let i = self.active_tab;
        self.command_line.push_info(&c.prompt());
        self.tabs[i].active_cmd = Some(c);
    }

    /// New, Open and Load from entity: the unsaved changes question first.
    fn traverse_guarded(&mut self, what: Pending) -> Task<Message> {
        if self.palettes.traverse.dirty && self.palettes.traverse.rows.iter().any(|r| !r.is_blank()) {
            self.palettes.traverse.pending = Some(what);
            self.active_modal = Some(crate::app::ModalKind::TraverseUnsaved);
            return Task::none();
        }
        self.traverse_do(what)
    }

    fn traverse_do(&mut self, what: Pending) -> Task<Message> {
        match what {
            Pending::New => {
                if self.palettes.traverse.settings.erase_on_new {
                    self.traverse_erase();
                }
                self.traverse_reset(Vec::new(), None);
                Task::none()
            }
            Pending::Open => pick(
                false,
                crate::t!("Open").into_owned(),
                None,
                vec![(crate::t!("Traverse files").into_owned() + " (*.trvx;*.trv2)", vec!["trvx", "trv2"])],
                |p| Message::Traverse(p.map_or(TraverseMsg::Picked(None), TraverseMsg::OpenPath)),
            ),
            Pending::LoadFromEntity => {
                self.traverse_start_pick(Box::new(PolylinePick::default()));
                Task::none()
            }
            Pending::Close => self.traverse_closed(),
        }
    }

    pub(crate) fn on_traverse_unsaved(&mut self, a: UnsavedAnswer) -> Task<Message> {
        self.active_modal = None;
        let Some(what) = self.palettes.traverse.pending.take() else { return Task::none() };
        match a {
            UnsavedAnswer::Cancel => Task::none(),
            UnsavedAnswer::Discard => {
                self.palettes.traverse.dirty = false;
                self.traverse_do(what)
            }
            UnsavedAnswer::Save => {
                if self.palettes.traverse.path.is_none() {
                    // Saved through Save As; the user runs the button again.
                    return self.traverse_save(true);
                }
                let _ = self.traverse_save(false);
                if self.palettes.traverse.dirty {
                    return Task::none();
                }
                self.traverse_do(what)
            }
        }
    }

    /// Empties the grid (or fills it with `rows`) and forgets what was drawn.
    fn traverse_reset(&mut self, rows: Vec<Row>, path: Option<std::path::PathBuf>) {
        let t = &mut self.palettes.traverse;
        t.rows = if rows.is_empty() { vec![Row { side: Side::Point, ..Default::default() }] } else { rows };
        t.drawn = vec![Drawn::default(); t.rows.len()];
        t.shown = vec![None; t.rows.len()];
        t.polylines.clear();
        t.solved.clear();
        t.selected = 0;
        t.editing = None;
        t.before = None;
        t.path = path;
        t.dirty = false;
        t.saved = false;
        t.status = None;
        t.ensure_new_row();
        // Measured: another traverse opened takes the previous one's side
        // labels away (its points and their labels stay).
        let i = self.active_tab;
        self.tabs[i].scene.set_temp_graphics(Vec::new());
    }

    /// After REGEN: the open editor's labels come back.
    pub(crate) fn traverse_after_regen(&mut self) {
        let i = self.active_tab;
        if self.palettes.traverse.open && self.palettes.traverse.tab == Some(self.tabs[i].id) {
            self.traverse_labels();
        }
    }

    pub(in crate::app) fn traverse_notice(&mut self, title: &'static str, message: &str, icon: u8) {
        self.palettes.traverse_notice = Some((title, message.to_string(), icon));
        self.active_modal = Some(crate::app::ModalKind::TraverseNotice);
    }

    /// Erase traverse graphics: the temporary labels; the COGO points,
    /// polylines and lines the editor drew stay in the drawing (measured).
    /// The traverse's own objects (COGO points, side shot lines,
    /// polylines), in one undo step.
    fn traverse_erase_drawn(&mut self) {
        let i = self.active_tab;
        let t = &mut self.palettes.traverse;
        let gone: Vec<Handle> = t
            .drawn
            .drain(..)
            .flat_map(|d| [d.point, d.line])
            .flatten()
            .chain(t.polylines.drain(..))
            .map(Handle::new)
            .filter(|h| self.tabs[i].scene.session.document.get_entity(*h).is_some())
            .collect();
        if gone.is_empty() {
            return;
        }
        self.push_undo_snapshot(i, LABEL);
        for h in &gone {
            let _ = c3d::remove_cogo_point(&mut self.tabs[i].scene.session.document, *h);
        }
        self.tabs[i].scene.erase_entities(&gone);
        self.tabs[i].dirty = true;
        self.finish_pending_history(i);
    }

    fn traverse_erase(&mut self) {
        let i = self.active_tab;
        self.tabs[i].scene.clear_temp_graphics();
    }

    /// Solves the rows and brings the drawing in line: each solved row's
    /// COGO point, the polylines, the side shot lines and the labels. Each
    /// object written is its own undo step (measured).
    pub(crate) fn traverse_redraw(&mut self) {
        let i = self.active_tab;
        if self.palettes.traverse.tab != Some(self.tabs[i].id) {
            let t = &mut self.palettes.traverse;
            t.tab = Some(self.tabs[i].id);
            t.drawn = vec![Drawn::default(); t.rows.len()];
            t.polylines.clear();
        }
        self.traverse_forget_erased();
        let points = c3d::cogo_points(&self.tabs[i].scene.session.document);
        let lookup = |s: &str| drawing_point(&points, s);
        let previous = (self.palettes.traverse.solved.clone(), self.palettes.traverse.shown.clone());
        self.palettes.traverse.solve(&lookup);
        if let Some(message) = self.palettes.traverse.refuse_no_solution(previous) {
            self.traverse_notice("Traverse Editor", &message, 0);
        }
        let t = self.palettes.traverse.clone();
        let mut drawn = t.drawn.clone();
        drawn.resize(t.rows.len(), Drawn::default());
        let mut names: Vec<(usize, String)> = Vec::new();
        let mut changes: Vec<(Handle, ChangeKind)> = Vec::new();
        // Polylines this redraw adds, put under the points.
        let mut new_lines: Vec<Handle> = Vec::new();
        let layer = {
            let doc = &self.tabs[i].scene.session.document;
            c3d::point_creation_layer(doc).filter(|l| doc.layers.get(l).is_some())
        };
        // Without a point creation layer they go on V-NODE (colour 1), as
        // in a new drawing (measured, metric and feet).
        let layer = match layer {
            Some(l) => l,
            None if t.draw.points() => {
                let doc = &mut self.tabs[i].scene.session.document;
                ensure_layer(doc, "V-NODE", 1);
                "V-NODE".to_string()
            }
            None => self.tabs[i].active_layer.clone(),
        };
        for (k, row) in t.rows.iter().enumerate() {
            let Some(Some(Ok(s))) = t.solved.get(k) else { continue };
            // A Point row on a COGO point the drawing has needs no new one.
            let own_point = row.side != Side::Point || trv::parse_xy(&row.occupied).is_some();
            if t.draw.points() && own_point {
                // Measured: the editor's points are at elevation 0.
                let at = Vector3::new(s.end[0], s.end[1], 0.0);
                let desc = Some(row.description.trim()).filter(|d| !d.is_empty());
                let existing = drawn[k].point.map(Handle::new).filter(|h| self.tabs[i].scene.session.document.get_entity(*h).is_some());
                match existing {
                    Some(h) if drawn.iter().skip(k + 1).any(|d| d.point == Some(h.value())) => {}
                    Some(h) => {
                        let doc = &mut self.tabs[i].scene.session.document;
                        let number = c3d::cogo_points(doc).into_iter().find(|p| point_handle(doc, p.number) == Some(h));
                        if let Some(p) = number {
                            let moved = (p.position.x - at.x).abs() > 1e-9 || (p.position.y - at.y).abs() > 1e-9 || p.description.as_deref() != desc;
                            if moved {
                                self.push_undo_snapshot(i, LABEL);
                                let doc = &mut self.tabs[i].scene.session.document;
                                let _ = c3d::set_cogo_point(doc, h, p.number, Vector3::new(at.x, at.y, p.position.z), desc);
                                changes.push((h, ChangeKind::Modified));
                            }
                        }
                    }
                    None => {
                        self.push_undo_snapshot(i, LABEL);
                        if let Some((h, n)) = self.traverse_point(row.name.trim(), at, desc, &layer, t.settings.overwrite) {
                            drawn[k].point = Some(h.value());
                            changes.push((h, ChangeKind::Added));
                            if row.name.trim().is_empty() || row.name.trim().parse::<u32>().is_ok() {
                                names.push((k, n.to_string()));
                            }
                        }
                    }
                }
            }
            if row.side == Side::SideShot && t.draw.lines() {
                let line = document::entities::Line::from_points(Vector3::new(s.start[0], s.start[1], 0.0), Vector3::new(s.end[0], s.end[1], 0.0));
                let existing = drawn[k].line.map(Handle::new).filter(|h| self.tabs[i].scene.session.document.get_entity(*h).is_some());
                match existing {
                    Some(h) => {
                        let same = matches!(self.tabs[i].scene.session.document.get_entity(h), Some(EntityType::Line(l)) if l.start == line.start && l.end == line.end);
                        if !same {
                            self.push_undo_snapshot(i, LABEL);
                            if let Some(EntityType::Line(l)) = self.tabs[i].scene.session.document.get_entity_mut(h) {
                                l.start = line.start;
                                l.end = line.end;
                            }
                            changes.push((h, ChangeKind::Modified));
                        }
                    }
                    None => {
                        self.push_undo_snapshot(i, LABEL);
                        let mut line = line;
                        line.common.layer = self.tabs[i].active_layer.clone();
                        let h = self.tabs[i].scene.add_entity(EntityType::Line(line));
                        drawn[k].line = Some(h.value());
                    }
                }
            }
        }
        let mut polylines = t.polylines.clone();
        if t.draw.lines() {
            // "Lines" only hides the Arc columns: arcs still draw (measured).
            let runs = trv::polylines(&t.rows, &t.solved, true);
            for (r, run) in runs.iter().enumerate() {
                let vertices: Vec<document::entities::LwVertex> = run
                    .iter()
                    .map(|(p, b)| {
                        let mut v = document::entities::LwVertex::new(Vector2::new(p[0], p[1]));
                        v.bulge = *b;
                        v
                    })
                    .collect();
                let existing = polylines.get(r).map(|h| Handle::new(*h)).filter(|h| self.tabs[i].scene.session.document.get_entity(*h).is_some());
                match existing {
                    Some(h) => {
                        let same = matches!(self.tabs[i].scene.session.document.get_entity(h), Some(EntityType::LwPolyline(p)) if p.vertices.len() == vertices.len() && p.vertices.iter().zip(&vertices).all(|(a, b)| a.location == b.location && a.bulge == b.bulge));
                        if !same {
                            self.push_undo_snapshot(i, LABEL);
                            if let Some(EntityType::LwPolyline(p)) = self.tabs[i].scene.session.document.get_entity_mut(h) {
                                p.vertices = vertices;
                            }
                            changes.push((h, ChangeKind::Modified));
                        }
                    }
                    None => {
                        self.push_undo_snapshot(i, LABEL);
                        let mut pl = document::entities::LwPolyline::new();
                        pl.vertices = vertices;
                        pl.common.layer = self.tabs[i].active_layer.clone();
                        let h = self.tabs[i].scene.add_entity(EntityType::LwPolyline(pl));
                        new_lines.push(h);
                        if r < polylines.len() {
                            polylines[r] = h.value();
                        } else {
                            polylines.push(h.value());
                        }
                    }
                }
            }
            if polylines.len() > runs.len() {
                let extra: Vec<Handle> = polylines.drain(runs.len()..).map(Handle::new).filter(|h| self.tabs[i].scene.session.document.get_entity(*h).is_some()).collect();
                if !extra.is_empty() {
                    self.push_undo_snapshot(i, LABEL);
                    self.tabs[i].scene.erase_entities(&extra);
                }
            }
        }
        // Measured: the points' markers and labels draw over the
        // traverse's polylines (red over white at a station); a side shot
        // line draws over its points' markers (pink where they cross).
        let points: Vec<Handle> = drawn.iter().filter_map(|d| d.point.map(Handle::new)).collect();
        if !new_lines.is_empty() && !points.is_empty() {
            self.apply_draw_order(i, &new_lines, None, Some((false, &points)));
        }
        if !changes.is_empty() {
            self.tabs[i].scene.bump_entities(&changes);
        }
        if self.tabs[i].history.pending.is_some() {
            self.tabs[i].dirty = true;
            self.finish_pending_history(i);
        }
        let t = &mut self.palettes.traverse;
        t.drawn = drawn;
        t.polylines = polylines;
        for (k, n) in names {
            if let Some(r) = t.rows.get_mut(k) {
                r.name = n;
            }
        }
        self.traverse_zoom();
        self.traverse_labels();
    }

    /// Writes a COGO point for a row named `name` (a number, a name or
    /// nothing): a free number is taken, a used one overwrites that point
    /// (`overwrite`) or gives the next number. Returns it and its number.
    fn traverse_point(&mut self, name: &str, at: Vector3, desc: Option<&str>, layer: &str, overwrite: bool) -> Option<(Handle, u32)> {
        let i = self.active_tab;
        let doc = &mut self.tabs[i].scene.session.document;
        let wanted = name.parse::<u32>().ok().filter(|n| *n > 0);
        let used = |doc: &document::Document, n: u32| c3d::cogo_points(doc).iter().any(|p| p.number == n);
        if let Some(n) = wanted {
            if used(doc, n) && overwrite {
                let h = point_handle(doc, n)?;
                c3d::set_cogo_point(doc, h, n, Vector3::new(at.x, at.y, at.z), desc).ok()?;
                return Some((h, n));
            }
        }
        let (h, mut number) = match c3d::create_cogo_point(doc, at, desc, Some(layer)) {
            Ok(v) => v,
            Err(e) => {
                self.command_line.push_error(&e.to_string());
                return None;
            }
        };
        if let Some(n) = wanted.filter(|n| !used(doc, *n)) {
            if c3d::set_cogo_point(doc, h, n, at, desc).is_ok() {
                number = n;
            }
        }
        if !name.is_empty() && wanted.is_none() {
            if let Err(e) = c3d::set_cogo_point_name(doc, h, Some(name)) {
                self.command_line.push_error(&e.to_string());
            }
        }
        // Measured: the editor's points carry the drawing's point label
        // style themselves (the _All Points group has none), so they are
        // labelled with number, elevation and description.
        if let Some(label) = traverse_point_label_style(doc) {
            let _ = c3d::set_cogo_point_label_style(doc, h, label);
        }
        Some((h, number))
    }

    /// What an undo took away is no longer the editor's: its points lose
    /// their names (measured: "Erased").
    pub(crate) fn traverse_forget_erased(&mut self) {
        if !self.palettes.traverse.open {
            return;
        }
        let i = self.active_tab;
        // Another drawing's objects are not this one's to forget.
        if self.palettes.traverse.tab != Some(self.tabs[i].id) {
            return;
        }
        let doc = &self.tabs[i].scene.session.document;
        let t = &mut self.palettes.traverse;
        let mut erased = false;
        for (k, d) in t.drawn.iter_mut().enumerate() {
            if d.point.is_some_and(|h| doc.get_entity(Handle::new(h)).is_none()) {
                d.point = None;
                if let Some(r) = t.rows.get_mut(k) {
                    r.name.clear();
                }
                erased = true;
            }
            if d.line.is_some_and(|h| doc.get_entity(Handle::new(h)).is_none()) {
                d.line = None;
                erased = true;
            }
        }
        let before = t.polylines.len();
        t.polylines.retain(|h| doc.get_entity(Handle::new(*h)).is_some());
        erased |= t.polylines.len() != before;
        if erased {
            t.status = Some((crate::t!("Erased").into_owned(), false));
        }
    }

    /// Called after an undo or redo: forgets what is gone and redraws the
    /// labels of what is left.
    pub(crate) fn traverse_after_history(&mut self) {
        if !self.palettes.traverse.open {
            return;
        }
        self.traverse_forget_erased();
        let i = self.active_tab;
        if self.palettes.traverse.drawn.iter().all(|d| d.point.is_none()) && self.palettes.traverse.polylines.is_empty() {
            self.tabs[i].scene.set_temp_graphics(Vec::new());
        }
    }

    /// Renumber Points answered: row `k`'s point takes the first number from
    /// `n` no other point has (measured: 2 with 3 and 4 used gives 5).
    pub(crate) fn traverse_renumber(&mut self, args: &str) {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        let mut it = args.split_whitespace();
        let (Some(k), Some(n)) = (it.next().and_then(|k| k.parse::<usize>().ok()), it.next().and_then(|n| n.parse::<u32>().ok())) else { return };
        let Some(h) = self.palettes.traverse.drawn.get(k).and_then(|d| d.point).map(Handle::new) else { return };
        let doc = &self.tabs[i].scene.session.document;
        let points = c3d::cogo_points(doc);
        let Some(p) = points.iter().find(|p| point_handle(doc, p.number) == Some(h)).cloned() else { return };
        let mut next = n;
        while points.iter().any(|q| q.number == next && q.number != p.number) {
            next += 1;
        }
        if next == p.number {
            return;
        }
        self.push_undo_snapshot(i, LABEL);
        if c3d::set_cogo_point(&mut self.tabs[i].scene.session.document, h, next, p.position, p.description.as_deref()).is_ok() {
            self.tabs[i].dirty = true;
            self.tabs[i].scene.bump_entities(&[(h, ChangeKind::Modified)]);
            let t = &mut self.palettes.traverse;
            t.rows[k].name = next.to_string();
            t.dirty = true;
        }
        self.finish_pending_history(i);
    }

    /// The temporary labels: each side's bearing and length along it, and
    /// the initial back sight.
    fn traverse_labels(&mut self) {
        let i = self.active_tab;
        self.palettes.traverse_labels_target = None;
        let t = &self.palettes.traverse;
        let mut legs: Vec<(trv::Solved, Side)> = Vec::new();
        let mut backsight: Option<([f64; 2], f64)> = None;
        for (row, r) in t.rows.iter().zip(&t.solved) {
            let Some(Ok(s)) = r else { continue };
            if row.side == Side::Point {
                // Measured: only a Point row with a backsight angle typed
                // has the "Initial Backsight" label.
                if backsight.is_none() && legs.is_empty() && !row.angle.trim().is_empty() {
                    backsight = Some((s.end, s.direction));
                }
            } else {
                legs.push((s.clone(), row.side));
            }
        }
        if legs.is_empty() && backsight.is_none() {
            let ents = self.traverse_adjust_preview_entities();
            let wires = self.tabs[i].scene.wires_for_entities(&ents);
            self.tabs[i].scene.set_temp_graphics(wires);
            return;
        }
        let current = (t.zoom == ZoomMode::CurrentRow).then(|| t.solved.get(t.selected).and_then(|r| r.as_ref()).and_then(|r| r.as_ref().ok()).cloned()).flatten();
        let lengths: Vec<f64> = legs.iter().map(|(s, _)| ((s.end[0] - s.start[0]).hypot(s.end[1] - s.start[1])).max(1e-9)).collect();
        let mean = lengths.iter().sum::<f64>() / lengths.len().max(1) as f64;
        let mut ents = Vec::new();
        // Measured: the side labels are in Arial and the turned angles in
        // simplex whatever the drawing's Standard is (stroke-font Standard:
        // labels still Arial).
        let (label_style, angle_style) = {
            let doc = &mut self.tabs[i].scene.session.document;
            (
                font_text_style(doc, "arial.ttf", "Arial").map_or_else(|| "Standard".to_string(), |f| f.0),
                font_text_style(doc, "simplex.shx", "Simplex").map_or_else(|| "Standard".to_string(), |f| f.0),
            )
        };
        let text = |value: String, at: [f64; 2], dir: f64, h: f64, above: bool| {
            // Readable: never upside down.
            let mut a = dir;
            if a.cos() < -1e-9 || (a.cos().abs() <= 1e-9 && a.sin() < 0.0) {
                a += std::f64::consts::PI;
            }
            // Measured: a label's middle 0.855 of its height above the
            // side, 0.83 below (about a third of a capital's gap).
            let off = if above { 0.855 * h } else { -0.83 * h };
            let p = [at[0] - off * a.sin(), at[1] + off * a.cos()];
            let mut t = document::entities::Text::new();
            t.value = value;
            t.style = label_style.clone();
            t.height = h;
            t.rotation = a;
            t.horizontal_alignment = document::entities::TextHorizontalAlignment::Center;
            t.vertical_alignment = document::entities::TextVerticalAlignment::Middle;
            t.insertion_point = Vector3::new(p[0], p[1], 0.0);
            t.alignment_point = Some(Vector3::new(p[0], p[1], 0.0));
            EntityType::Text(Box::new(t))
        };
        // A label pair is as tall as makes its longer text a quarter of the
        // side long (measured: "100.030", "N 00°00'10\" E", "40.000",
        // "30.000" and "N 45°00'00\" E" each span 25% of their side),
        // in the labels' own font.
        let (font, angle_font) = {
            let doc = &self.tabs[i].scene.session.document;
            (
                crate::entities::text_support::resolve_text_style(&label_style, doc).font_name,
                crate::entities::text_support::resolve_text_style(&angle_style, doc).font_name,
            )
        };
        let height = |len: f64, texts: &[&str]| {
            let wide = texts
                .iter()
                .filter_map(|t| crate::entities::text_support::text_local_bounds(&font, t, 1.0, 1.0, 0.0))
                .map(|b| f64::from(b.ink_max[0] - b.ink_min[0].min(0.0)))
                .fold(0.0_f64, f64::max);
            if wide > 1e-9 { 0.25 * len / wide } else { 0.05 * len }
        };
        for ((s, side), len) in legs.iter().zip(&lengths) {
            // Measured: a Radial Arc is labelled along its radius (the
            // radial direction and the radius), the others along the
            // side or chord.
            let (a, b, len) = match (side, s.center) {
                (Side::RadialArc, Some(c)) => (s.start, c, s.radius.abs()),
                _ => (s.start, s.end, *len),
            };
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let d = (b[1] - a[1]).atan2(b[0] - a[0]);
            let bearing = trv::bearing_label(d);
            let distance = format!("{len:.3}");
            let h = height(if t.settings.label_auto_scale { len } else { mean }, &[&bearing, &distance]);
            ents.push(text(bearing, mid, d, h, true));
            ents.push(text(distance, mid, d, h, false));
        }
        if let Some((p, dir)) = backsight {
            // Measured: halfway along a line as long as the first side, on
            // the distance's side, as tall as a bearing label of that side.
            let first = lengths.first().copied().unwrap_or(mean).max(1e-6);
            let h = height(first, &["N 00°00'00\" E"]);
            let at = [p[0] + 0.5 * first * dir.cos(), p[1] + 0.5 * first * dir.sin()];
            ents.push(text(crate::t!("Initial Backsight").into_owned(), at, dir, h, false));
        }
        // The angle turned at each station (measured): a grey (204) arc
        // about the station from the back sight clockwise to the side (a
        // Radial Arc's radial direction), broken for its text in simplex,
        // an eighth of the arc's radius, level at the arc's middle
        // ("89°59'50\""), with a filled arrowhead onto each line.
        {
            let grey = document::types::Color::Rgb { r: 204, g: 204, b: 204 };
            let paper = f64::from(self.tabs[i].scene.display_settings.annotation_scale);
            let norm = |a: f64| a.rem_euclid(std::f64::consts::TAU);
            let mut back: Option<f64> = None;
            // World units per screen (physical) pixel: the sizes measured
            // in pixels are the screen's own.
            let wpp = self.tabs[i].scene.camera_world_per_pixel().unwrap_or(0.0) / f64::from(crate::ui::icons::pixel_scale());
            for (k, (row, r)) in t.rows.iter().zip(&t.solved).enumerate() {
                let Some(Ok(s)) = r else { continue };
                let chord = (s.end[0] - s.start[0]).hypot(s.end[1] - s.start[1]);
                if row.side == Side::Point {
                    back = (!row.angle.trim().is_empty()).then_some(s.direction);
                    continue;
                }
                let forward = match (row.side, s.center) {
                    (Side::RadialArc, Some(c)) => (c[1] - s.start[1]).atan2(c[0] - s.start[0]),
                    _ => s.direction,
                };
                if let Some(b) = back {
                    let turned = norm(b - forward);
                    // Measured: half a paper unit at the annotation scale
                    // (0.25 / 0.5 / 2.5 m at 1:500 / 1:1000 / 1:5000, the
                    // same at any zoom), at most a quarter of the side
                    // turned onto, a Radial Arc's radius (24.8 for a 100
                    // side, 2.5 for a 10 side at 1:100000; feet at
                    // 1" = 40': 20, 10 after a 40 side, 7.5 for a radius 30).
                    let onto = match (row.side, s.center) {
                        (Side::RadialArc, Some(_)) => s.radius.abs(),
                        _ => chord,
                    };
                    // Measured: a side shot's arc is a fifth of that (0.5 m
                    // at 1:5000, 1.0 for a 20 side at 1:100000).
                    let shot = row.side == Side::SideShot;
                    let r = if shot { (0.1 * paper).min(0.05 * onto) } else { (0.5 * paper).min(0.25 * onto) };
                    if turned > 1e-9 && r > 1e-9 {
                        let th = r / 8.0;
                        let total = (turned.to_degrees() * 3600.0).round() as i64;
                        let label = format!("{}°{}'{}\"", total / 3600, total / 60 % 60, total % 60);
                        let at = |a: f64| [s.start[0] + r * a.cos(), s.start[1] + r * a.sin()];
                        let mid = b - turned / 2.0;
                        let e = b - turned;
                        let wide = crate::entities::text_support::text_local_bounds(&angle_font, &label, 1.0, 1.0, 0.0)
                            .map_or(0.6 * label.chars().count() as f64, |bb| f64::from(bb.ink_max[0] - bb.ink_min[0].min(0.0)))
                            * th;
                        let arc = |from: f64, to: f64| -> Vec<[f64; 2]> {
                            let n = (((to - from).abs() / 0.05).ceil() as usize).max(2);
                            (0..=n).map(|k| at(from + (to - from) * k as f64 / n as f64)).collect()
                        };
                        let poly = |pts: &[[f64; 2]], color: document::types::Color, width: f64| {
                            let mut p = document::entities::LwPolyline::new();
                            p.vertices = pts.iter().map(|q| document::entities::LwVertex::new(Vector2::new(q[0], q[1]))).collect();
                            // A world-wide band draws one pixel wider than its
                            // width (half a pixel of edge each side); a line
                            // is a band one pixel wide (a plain line draws a
                            // logical pixel, wider than one on screen).
                            p.constant_width = (width - wpp).max(1e-3 * wpp);
                            p.common.color = color;
                            EntityType::LwPolyline(p)
                        };
                        // A filled arrowhead from its base to its tip.
                        let arrow = |tip: [f64; 2], base: [f64; 2], half: f64, color: document::types::Color| {
                            let mut p = document::entities::LwPolyline::new();
                            let mut v = document::entities::LwVertex::new(Vector2::new(base[0], base[1]));
                            v.start_width = 2.0 * half;
                            v.end_width = 0.0;
                            p.vertices = vec![v, document::entities::LwVertex::new(Vector2::new(tip[0], tip[1]))];
                            p.common.color = color;
                            EntityType::LwPolyline(p)
                        };
                        let text_at = |value: String, q: [f64; 2], left: bool, color: document::types::Color| {
                            let mut tx = document::entities::Text::new();
                            tx.value = value;
                            tx.style = angle_style.clone();
                            tx.common.color = color;
                            tx.height = th;
                            tx.horizontal_alignment = if left {
                                document::entities::TextHorizontalAlignment::Left
                            } else {
                                document::entities::TextHorizontalAlignment::Center
                            };
                            tx.vertical_alignment = document::entities::TextVerticalAlignment::Middle;
                            tx.insertion_point = Vector3::new(q[0], q[1], 0.0);
                            tx.alignment_point = Some(Vector3::new(q[0], q[1], 0.0));
                            EntityType::Text(Box::new(tx))
                        };
                        if !shot {
                            let gap = ((wide / 2.0 + 0.3 * th) / r).min(turned / 2.0);
                            // Measured: the arrowheads (0.175 and 0.065 of the
                            // radius) end the arc; a tiny one still shows as a
                            // small block of about 3 x 2 pixels.
                            let len = (1.4 * th).max(3.0 * wpp);
                            let half = (0.26 * th).max(wpp);
                            ents.push(poly(&arc(b - len / r, mid + gap), grey, 0.0));
                            ents.push(poly(&arc(mid - gap, e + len / r), grey, 0.0));
                            for (a, sign) in [(b, 1.0), (e, -1.0)] {
                                ents.push(arrow(at(a), at(a - sign * len / r), half, grey));
                            }
                            ents.push(text_at(label, at(mid), false, grey));
                        } else {
                            // A side shot's angle (measured, a 0.5 m radius at
                            // 1:5000): a grey core in a blue glow three pixels
                            // wide, dark blue arrowheads 0.40 x 0.14 of the
                            // radius. Arrows go outside an arc shorter than two
                            // of them; the text goes outside, on a level hook
                            // 0.47 r long beyond an arc extension 0.47 r long,
                            // unless it fits with its arrows and that extension
                            // (then inside on the arc, the arrows outside when
                            // they do not fit as well, with no arc between).
                            // Thresholds fitted to 10..270 degrees at one size.
                            let core = if k == t.selected {
                                document::types::Color::Rgb { r: 127, g: 255, b: 127 }
                            } else {
                                grey
                            };
                            let fill = document::types::Color::Rgb { r: 40, g: 74, b: 140 };
                            let (a, half, ext, hook) = (0.40 * r, 0.05 * r, 0.47 * r, 0.47 * r);
                            let l = turned * r;
                            let both = l >= wide + 2.0 * a + 2.0 * ext;
                            let text_in = l >= wide + 2.0 * a + ext;
                            let arrows_in = both || (!text_in && l >= 2.0 * a);
                            let mut paths: Vec<Vec<[f64; 2]>> = Vec::new();
                            let mut heads = Vec::new();
                            if arrows_in {
                                if both {
                                    let gap = ((wide / 2.0 + 0.3 * th) / r).min(turned / 2.0);
                                    paths.push(arc(b - a / r, mid + gap));
                                    paths.push(arc(mid - gap, e + a / r));
                                } else {
                                    paths.push(arc(b - a / r, e + a / r));
                                }
                                heads.push((at(b), at(b - a / r)));
                                heads.push((at(e), at(e + a / r)));
                            } else {
                                paths.push(arc(b + (a + ext) / r, b + a / r));
                                heads.push((at(b), at(b + a / r)));
                                heads.push((at(e), at(e - a / r)));
                            }
                            let mut texts = Vec::new();
                            if both || text_in {
                                if !arrows_in {
                                    paths.push(arc(e - a / r, e - (a + ext) / r));
                                }
                                texts.push((at(mid), false));
                            } else {
                                let from = if arrows_in { e } else { e - a / r };
                                let to = from - ext / r;
                                let mut p = arc(from, to);
                                let q = at(to);
                                p.push([q[0] + hook, q[1]]);
                                paths.push(p);
                                texts.push(([q[0] + hook + 0.2 * r, q[1]], true));
                            }
                            // Measured: the arc's glow is brighter next to the
                            // line (44, 96, 198) than the hook's (41, 78, 150).
                            let hooked = !(both || text_in);
                            if wpp > 0.0 {
                                for (n, p) in paths.iter().enumerate() {
                                    let inner = if hooked && n + 1 == paths.len() { [41, 78, 150] } else { [44, 96, 198] };
                                    for (px, c) in [(7.0, [35, 50, 73]), (5.0, [39, 69, 124]), (3.0, inner)] {
                                        ents.push(poly(p, document::types::Color::Rgb { r: c[0], g: c[1], b: c[2] }, px * wpp));
                                    }
                                }
                            }
                            for p in &paths {
                                ents.push(poly(p, core, 0.0));
                            }
                            // Measured: the line runs on through the second
                            // arrowhead to its tip, with its bright glow.
                            for (n, (tip, base)) in heads.into_iter().enumerate() {
                                ents.push(arrow(tip, base, half, fill));
                                if n == 1 {
                                    if wpp > 0.0 {
                                        ents.push(poly(&[base, tip], document::types::Color::Rgb { r: 44, g: 96, b: 198 }, 3.0 * wpp));
                                    }
                                    ents.push(poly(&[base, tip], core, 0.0));
                                }
                            }
                            for (q, left) in texts {
                                if wpp > 0.0 {
                                    for (px, c) in [(2.0, [38, 64, 112]), (1.0, [46, 106, 223])] {
                                        let c = document::types::Color::Rgb { r: c[0], g: c[1], b: c[2] };
                                        for d in 0..8 {
                                            let an = f64::from(d) * std::f64::consts::FRAC_PI_4;
                                            let o = [q[0] + px * wpp * an.cos(), q[1] + px * wpp * an.sin()];
                                            ents.push(text_at(label.clone(), o, left, c));
                                        }
                                    }
                                }
                                ents.push(text_at(label.clone(), q, left, core));
                            }
                        }
                    }
                }
                if row.side == Side::SideShot {
                    continue;
                }
                back = Some(match (row.side, s.center) {
                    (Side::RadialArc, Some(c)) => (c[1] - s.end[1]).atan2(c[0] - s.end[0]),
                    (Side::ChordArc, _) if trv::number(&row.radius).is_some_and(|v| v < 0.0) => s.direction,
                    _ => norm(s.direction + std::f64::consts::PI),
                });
            }
        }
        // Zoom Current Row marks the row (measured): its side in blue and a
        // yellow instrument stand on its occupied point, 6 paper units tall.
        if let Some(s) = current {
            let rgb = |c: [u8; 3]| document::types::Color::Rgb { r: c[0], g: c[1], b: c[2] };
            let line = |a: [f64; 2], b: [f64; 2]| {
                let mut l = document::entities::Line::from_points(Vector3::new(a[0], a[1], 0.0), Vector3::new(b[0], b[1], 0.0));
                l.common.color = rgb([229, 229, 6]);
                EntityType::Line(l)
            };
            // The side: a white line in a blue glow (measured: about three
            // pixels each side, fading out).
            let wpp = self.tabs[i].scene.camera_world_per_pixel().unwrap_or(0.0) / f64::from(crate::ui::icons::pixel_scale());
            // Measured: the line marked is the one labelled: a Radial Arc's
            // radius (start to centre), a Chord Arc's chord, a side.
            // A Radial Arc marks both its radii (measured: start to centre
            // and centre to end).
            let kind = t.rows.get(t.selected).map(|r| r.side);
            let path: Vec<[f64; 2]> = match (kind, s.center) {
                (Some(Side::RadialArc), Some(c)) => vec![s.start, c, s.end],
                _ => vec![s.start, s.end],
            };
            // Measured: a level or upright glow has its white core on one
            // whole screen pixel; it is moved by less than half a pixel onto
            // the nearest pixel centre (drawn again when the view pans).
            let align = {
                let scene = &self.tabs[i].scene;
                let view = scene.selection.borrow().view.clone();
                let target = scene.view_state.camera.borrow().target;
                let k = f64::from(crate::scene::view::device_scale());
                let (ox, oy) = crate::scene::view::canvas_origin_px();
                move |path: &[[f64; 2]]| -> [f64; 2] {
                    let ([a, b], true) = ([path[0], path[path.len() - 1]], path.len() == 2 && wpp > 0.0) else { return [0.0; 2] };
                    let x = f64::from(ox) + f64::from(view.vp_size.0) / 2.0 * k + (a[0] - target.x) / wpp;
                    let y = f64::from(oy) + f64::from(view.vp_size.1) / 2.0 * k - (a[1] - target.y) / wpp;
                    let to_centre = |v: f64| v.floor() + 0.5 - v;
                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                    if dy.abs() <= 1e-6 * dx.abs() {
                        [0.0, -to_centre(y) * wpp]
                    } else if dx.abs() <= 1e-6 * dy.abs() {
                        [to_centre(x) * wpp, 0.0]
                    } else {
                        [0.0; 2]
                    }
                }
            };
            self.palettes.traverse_labels_target = Some([self.tabs[i].scene.view_state.camera.borrow().target.x, self.tabs[i].scene.view_state.camera.borrow().target.y]);
            // A white line in the glow, along `path` (vertices as given).
            let mut glow = |path: &[[f64; 2]], bulge: f64| {
                let shift = if bulge == 0.0 { align(path) } else { [0.0; 2] };
                let layers: &[(f64, [u8; 3])] = if wpp > 0.0 {
                    &[(7.0, [35, 50, 74]), (5.0, [39, 69, 124]), (3.0, [61, 95, 160]), (1.0, [255, 255, 255])]
                } else {
                    &[(0.0, [255, 255, 255])]
                };
                for (width_px, c) in layers {
                    let mut p = document::entities::LwPolyline::new();
                    p.vertices = path
                        .iter()
                        .map(|q| {
                            let mut v = document::entities::LwVertex::new(Vector2::new(q[0] + shift[0], q[1] + shift[1]));
                            v.bulge = bulge;
                            v
                        })
                        .collect();
                    // A world-wide band draws one pixel wider than its width
                    // (the core is a band one pixel wide).
                    p.constant_width = ((width_px - 1.0) * wpp).max(1e-3 * wpp);
                    p.common.color = rgb(*c);
                    ents.push(EntityType::LwPolyline(p));
                }
            };
            if matches!(kind, Some(Side::RadialArc | Side::ChordArc)) {
                // Measured: the labelled chord (a Radial Arc's first radius)
                // glows like a side but has a gap each side of its label
                // pair: the line runs on under the labels (as wide as the
                // wider label, a quarter of the base length) and stops from
                // half that width to the full width out from the middle.
                let (a, b) = (path[0], path[1]);
                let len = (b[0] - a[0]).hypot(b[1] - a[1]);
                let w = 0.25 * if t.settings.label_auto_scale { len } else { mean };
                let at = |u: f64| [a[0] + (b[0] - a[0]) * u / len.max(1e-12), a[1] + (b[1] - a[1]) * u / len.max(1e-12)];
                let m = len / 2.0;
                for (u, v) in [(0.0, m - w), (m - w / 2.0, m + w / 2.0), (m + w, len)] {
                    let (u, v) = (u.max(0.0), v.min(len));
                    if v - u > 1e-9 {
                        glow(&[at(u), at(v)], 0.0);
                    }
                }
                if path.len() > 2 {
                    glow(&path[1..], 0.0);
                }
            } else {
                glow(&path, s.bulge);
            }
            let h = 6.0 * f64::from(self.tabs[i].scene.display_settings.annotation_scale);
            let [x, y] = s.start;
            ents.push(line([x - 0.29 * h, y], [x, y + h]));
            ents.push(line([x + 0.29 * h, y], [x, y + h]));
            ents.push(line([x - 0.435 * h, y + h], [x + 0.435 * h, y + h]));
        }
        // Measured: a label or angle text under 3.05 pixels high
        // shows as a filled bar as long and as tall as its text (2 and 3
        // pixels: solid rows; 3.1 and up: strokes with gaps); it is drawn
        // again at each zoom.
        let wpp = self.tabs[i].scene.camera_world_per_pixel().unwrap_or(0.0) / f64::from(crate::ui::icons::pixel_scale());
        self.palettes.traverse_labels_wpp = wpp;
        if wpp > 0.0 {
            for e in ents.iter_mut() {
                let EntityType::Text(tx) = e else { continue };
                if tx.height / wpp >= 3.05 {
                    continue;
                }
                let f = if tx.style == angle_style { &angle_font } else { &font };
                let w = crate::entities::text_support::text_local_bounds(f, &tx.value, 1.0, 1.0, 0.0)
                    .map_or(0.6 * tx.value.chars().count() as f64, |bb| f64::from(bb.ink_max[0] - bb.ink_min[0].min(0.0)))
                    * tx.height;
                let c = tx.alignment_point.unwrap_or(tx.insertion_point);
                let (dx, dy) = (0.5 * w * tx.rotation.cos(), 0.5 * w * tx.rotation.sin());
                let mut p = document::entities::LwPolyline::new();
                p.vertices = vec![
                    document::entities::LwVertex::new(Vector2::new(c.x - dx, c.y - dy)),
                    document::entities::LwVertex::new(Vector2::new(c.x + dx, c.y + dy)),
                ];
                // At least two pixels (measured: a text 1.5 or 2 pixels high
                // fills two rows); the band draws one pixel wider than its
                // width.
                p.constant_width = tx.height.max(2.0 * wpp) - wpp;
                p.common.color = tx.common.color;
                *e = EntityType::LwPolyline(p);
            }
        }
        ents.extend(self.traverse_adjust_preview_entities());
        let wires = self.tabs[i].scene.wires_for_entities(&ents);
        self.tabs[i].scene.set_temp_graphics(wires);
    }

    /// The editor's labels are drawn for a scale (bars for tiny text, a
    /// glow a few pixels wide): a zoom that changes it draws them again.
    pub(crate) fn traverse_rescaled(&mut self, i: usize) {
        let t = &self.palettes.traverse;
        if t.tab != Some(self.tabs[i].id) || i != self.active_tab {
            return;
        }
        let wpp = self.tabs[i].scene.camera_world_per_pixel().unwrap_or(0.0) / f64::from(crate::ui::icons::pixel_scale());
        let was = self.palettes.traverse_labels_wpp;
        let target = self.tabs[i].scene.view_state.camera.borrow().target;
        let panned = self.palettes.traverse_labels_target.is_some_and(|t| t != [target.x, target.y]);
        if wpp > 0.0 && (was <= 0.0 || (wpp / was - 1.0).abs() > 0.02 || panned) {
            self.traverse_labels();
        }
    }

    /// The traverse's solved points on the drawing, in viewport pixels.
    fn traverse_screen_box(&self) -> Option<(f32, f32, f32, f32)> {
        let i = self.active_tab;
        let canvas = self.tabs[i].scene.selection.borrow().view.vp_size;
        let bounds = iced::Rectangle { x: 0.0, y: 0.0, width: canvas.0, height: canvas.1 };
        let edit_cam = self.tabs[i].scene.viewport_edit_frame(canvas).map(|(cam, _)| cam);
        let (view_rot, eye, _) = self.pick_view(i, &edit_cam, bounds);
        let mut b: Option<(f32, f32, f32, f32)> = None;
        for s in self.palettes.traverse.solved.iter().flatten().flatten() {
            for p in [s.start, s.end] {
                let q = crate::scene::pick::hit_test::world_to_screen(glam::DVec3::new(p[0], p[1], 0.0), view_rot, eye, bounds);
                b = Some(b.map_or((q.x, q.y, q.x, q.y), |(a, c, d, e)| (a.min(q.x), c.min(q.y), d.max(q.x), e.max(q.y))));
            }
        }
        b
    }

    /// Zoom Extents frames the traverse, Zoom Current Row the selected row's
    /// side; No Zoom leaves the view.
    fn traverse_zoom(&mut self) {
        let i = self.active_tab;
        let t = &self.palettes.traverse;
        let pts: Vec<[f64; 2]> = match t.zoom {
            ZoomMode::None => return,
            ZoomMode::Extents => t.solved.iter().flatten().flatten().flat_map(|s| [s.start, s.end]).collect(),
            // The row's side, an arc with its middle (the bulge).
            ZoomMode::CurrentRow => t
                .solved
                .get(t.selected)
                .and_then(|r| r.as_ref())
                .and_then(|r| r.as_ref().ok())
                .map(|s| {
                    let c = [s.end[0] - s.start[0], s.end[1] - s.start[1]];
                    let len = c[0].hypot(c[1]);
                    let mut v = vec![s.start, s.end];
                    if s.bulge != 0.0 && len > 1e-12 {
                        let sag = s.bulge * len / 2.0;
                        v.push([s.start[0] + c[0] / 2.0 + c[1] / len * sag, s.start[1] + c[1] / 2.0 - c[0] / len * sag]);
                    }
                    v
                })
                .unwrap_or_default(),
        };
        let Some(first) = pts.first() else { return };
        let (mut lo, mut hi) = (*first, *first);
        for p in &pts {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        }
        // Measured margins: 12% of the larger side for the traverse (room
        // for the labels), 5% for a row (a chord arc row of 20 framed in
        // about 22).
        let k = if t.zoom == ZoomMode::CurrentRow { 0.05 } else { 0.12 };
        let pad = ((hi[0] - lo[0]).max(hi[1] - lo[1]) * k).max(if t.zoom == ZoomMode::CurrentRow { 0.1 } else { 1.0 });
        self.tabs[i].scene.fit_box(glam::DVec3::new(lo[0] - pad, lo[1] - pad, 0.0), glam::DVec3::new(hi[0] + pad, hi[1] + pad, 0.0));
    }

    /// A point picked for a row's occupied point or the adjustment window.
    pub(crate) fn traverse_point_picked(&mut self, args: &str) {
        let mut parts = args.split_whitespace();
        let target = parts.next().unwrap_or("");
        let value = parts.next();
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        if let Some(k) = target.strip_prefix("row:").and_then(|k| k.parse::<usize>().ok()) {
            if let Some(v) = value {
                let v = match v.split_once(',') {
                    Some((x, y)) => format!("{:.4},{:.4}", x.parse::<f64>().unwrap_or(0.0), y.parse::<f64>().unwrap_or(0.0)),
                    None => v.to_string(),
                };
                let t = &mut self.palettes.traverse;
                if let Some(r) = t.rows.get_mut(k) {
                    r.occupied = v;
                    t.dirty = true;
                }
                t.ensure_new_row();
                self.traverse_redraw();
            }
            return;
        }
        let field = match target {
            "start" => PointField::Start,
            "end" => PointField::End,
            _ => PointField::Closure,
        };
        if let (Some(v), Some(w)) = (value, self.palettes.traverse_adjust.as_mut()) {
            let v = match v.split_once(',') {
                Some((x, y)) => format!("{:.4},{:.4}", x.parse::<f64>().unwrap_or(0.0), y.parse::<f64>().unwrap_or(0.0)),
                None => v.to_string(),
            };
            match field {
                PointField::Start => w.start = v,
                PointField::End => w.end = v,
                PointField::Closure => w.closure = v,
            }
            self.traverse_adjust_commit(field);
        }
        if self.palettes.traverse_adjust.is_some() {
            self.active_modal = Some(crate::app::ModalKind::TraverseAdjust);
        }
    }

    /// A direction picked for the adjustment window: shown as a bearing.
    pub(crate) fn traverse_direction_picked(&mut self, args: &str) {
        let mut parts = args.split_whitespace();
        let target = parts.next().unwrap_or("");
        let value = parts.next().and_then(|v| v.parse::<f64>().ok());
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        if let (Some(d), Some(w)) = (value, self.palettes.traverse_adjust.as_mut()) {
            let text = trv::bearing_text(d.to_radians());
            if target == "observed" {
                w.observed = text;
            } else {
                w.closure_direction = text;
            }
            self.traverse_adjust_run();
        }
        if self.palettes.traverse_adjust.is_some() {
            self.active_modal = Some(crate::app::ModalKind::TraverseAdjust);
        }
    }

    /// The polyline "Load from entity" picked: its vertices as rows (a
    /// Point, then a Line per straight segment, a Radial Arc per arc with
    /// absolute bearings); a new polyline and points are drawn, the source
    /// is kept (measured).
    pub(crate) fn traverse_polyline_picked(&mut self, hex: &str) {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        let Some(h) = u64::from_str_radix(hex.trim(), 16).ok().map(Handle::new) else { return };
        let Some(EntityType::LwPolyline(pl)) = self.tabs[i].scene.session.document.get_entity(h).cloned() else { return };
        if pl.vertices.len() < 2 {
            return;
        }
        let mut rows = Vec::new();
        let v0 = pl.vertices[0].location;
        rows.push(Row { side: Side::Point, occupied: format!("{} , {}", fmt_num(v0.x), fmt_num(v0.y)), ..Default::default() });
        let n = pl.vertices.len();
        let count = if pl.is_closed { n } else { n - 1 };
        for k in 0..count {
            let a = pl.vertices[k];
            let b = pl.vertices[(k + 1) % n];
            let (p, q) = ([a.location.x, a.location.y], [b.location.x, b.location.y]);
            let chord = (q[0] - p[0]).hypot(q[1] - p[1]);
            if a.bulge.abs() < 1e-12 {
                rows.push(Row { side: Side::Line, angle: trv::bearing_text((q[1] - p[1]).atan2(q[0] - p[0])), distance: format!("{chord:.3}"), ..Default::default() });
            } else {
                let delta = -4.0 * a.bulge.atan();
                let r = chord / (2.0 * (delta / 2.0).sin()).abs();
                let d = (q[1] - p[1]).atan2(q[0] - p[0]);
                // The center lies to the right of the chord for a clockwise arc.
                let h = (r * r - chord * chord / 4.0).max(0.0).sqrt();
                let side = if delta > 0.0 { -1.0 } else { 1.0 };
                let mid = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
                let big = delta.abs() > std::f64::consts::PI;
                let s = if big { -side } else { side };
                let c = [mid[0] + s * h * (d + std::f64::consts::FRAC_PI_2).cos(), mid[1] + s * h * (d + std::f64::consts::FRAC_PI_2).sin()];
                let radial = (c[1] - p[1]).atan2(c[0] - p[0]);
                rows.push(Row {
                    side: Side::RadialArc,
                    radial: trv::bearing_text(radial),
                    radius: format!("{r:.3}"),
                    delta: trv::dms_text(delta.to_degrees()),
                    length: format!("{:.3}", r * delta.abs()),
                    ..Default::default()
                });
            }
        }
        if self.palettes.traverse.settings.erase_on_load {
            self.traverse_erase();
        }
        self.traverse_reset(rows, None);
        self.palettes.traverse.dirty = true;
        self.traverse_redraw();
    }

    fn traverse_open_path(&mut self, path: &std::path::Path) {
        let text = match read_text(path) {
            Ok(t) => t,
            Err(e) => return self.command_line.push_error(&e),
        };
        let file = match trv::read_trv2(&text) {
            Ok(f) => f,
            Err(_) => return self.command_line.push_error(crate::t!("The loaded traverse file's header is invalid.").as_ref()),
        };
        let i = self.active_tab;
        if file.metric != metric(&self.tabs[i].scene.session.document) {
            // Measured: a message box, the editor keeps its traverse.
            self.traverse_notice("Traverse Editor", "The selected traverse file cannot be loaded because the file's units do not match the drawing's units.", 1);
            return;
        }
        // Measured: on, the previous traverse goes with its labels: its
        // COGO points, side shot lines and polylines too.
        if self.palettes.traverse.settings.erase_on_open {
            self.traverse_erase();
            self.traverse_erase_drawn();
        }
        self.palettes.traverse.settings.format = file.format;
        self.traverse_reset(file.rows, Some(path.to_path_buf()));
        self.traverse_redraw();
        self.palettes.traverse.dirty = false;
    }

    fn traverse_save(&mut self, as_new: bool) -> Task<Message> {
        let t = &self.palettes.traverse;
        // Measured: a row without a solution, or a Chord Arc whose chord was
        // not typed (it solves from radius and length but the file needs the
        // chord), is refused in a message box.
        let bad = (0..t.rows.len()).find(|&k| {
            matches!(t.solved.get(k), Some(Some(Err(_)))) || (t.rows[k].side == Side::ChordArc && t.rows[k].distance.trim().is_empty() && !t.rows[k].is_blank())
        });
        if let Some(k) = bad {
            let message = crate::tf!("The row {} is invalid. Please fix it before save to a traverse file.", k + 1).into_owned();
            self.traverse_notice("Traverse Editor", &message, 1);
            return Task::none();
        }
        match (&t.path, as_new) {
            (Some(p), false) => {
                let p = p.clone();
                self.traverse_write(&p);
                Task::none()
            }
            _ => pick(
                true,
                crate::t!("Save As").into_owned(),
                None,
                vec![(crate::t!("Traverse2 files").into_owned() + " (*.trv2)", vec!["trv2"])],
                |p| Message::Traverse(p.map_or(TraverseMsg::Picked(None), TraverseMsg::SavePath)),
            ),
        }
    }

    fn traverse_write(&mut self, path: &std::path::Path) {
        let i = self.active_tab;
        let t = &self.palettes.traverse;
        let file = trv::TrvFile { metric: metric(&self.tabs[i].scene.session.document), format: t.settings.format, rows: t.rows.clone() };
        let text = trv::write_trv2(&file, &t.solved);
        match write_bytes(path, text.as_bytes()) {
            Ok(()) => {
                let t = &mut self.palettes.traverse;
                t.path = Some(path.to_path_buf());
                t.dirty = false;
                t.saved = true;
            }
            Err(e) => self.command_line.push_error(&e),
        }
    }

    pub(crate) fn on_traverse_settings(&mut self, m: SettingsMsg) -> Task<Message> {
        let Some(w) = self.palettes.traverse_settings.as_mut() else { return Task::none() };
        let s = &mut w.settings;
        match m {
            SettingsMsg::AutoScale(v) => s.label_auto_scale = v,
            SettingsMsg::Format(f) => s.format = f,
            SettingsMsg::Overwrite(v) => {
                s.overwrite = v;
                w.conflict_open = false;
            }
            SettingsMsg::ConflictList(v) => w.conflict_open = v,
            SettingsMsg::EraseOnNew(v) => s.erase_on_new = v,
            SettingsMsg::EraseOnOpen(v) => s.erase_on_open = v,
            SettingsMsg::EraseOnLoad(v) => s.erase_on_load = v,
            SettingsMsg::EraseOnClose(v) => s.erase_on_close = v,
            SettingsMsg::Help => self.command_line.push_info(crate::t!("Traverse Editor Settings: how labels are sized, how typed directions read, what a used point number does and when the traverse's graphics are erased.").as_ref()),
            SettingsMsg::Ok => {
                let s = w.settings;
                self.palettes.traverse.settings = s;
                self.palettes.traverse_settings = None;
                self.active_modal = None;
                self.traverse_save_prefs();
                self.traverse_redraw();
            }
        }
        Task::none()
    }

    // ── The adjustment window ───────────────────────────────────────────

    /// TRAVERSEADJUSTMENT (or the editor's Load Balance Tool with its file):
    /// the window on the last traverse and settings it had.
    pub(crate) fn open_traverse_adjustment(&mut self, source: Option<String>) {
        let p = self.prefs.traverse.clone();
        let settings = AdjustSettings {
            include: p.include,
            default: Method::ALL.get(usize::from(p.default_method)).copied().unwrap_or(Method::Compass),
            colors: p.colors,
            angular_color: p.angular_color,
            curves: if p.at_pi { CurveMode::AtPi } else { CurveMode::AcrossChord },
            extend_tangents: p.extend_tangents,
        };
        let i = self.active_tab;
        let source = source.or_else(|| self.palettes.traverse_adjust_last.as_ref().map(|l| l.0.clone())).unwrap_or_default();
        let w = AdjustWindow {
            source: String::new(),
            start: String::new(),
            end: String::new(),
            closure: String::new(),
            observed: "0".into(),
            closure_direction: "0".into(),
            angular: p.angular,
            apply: settings.default,
            settings,
            result: None,
            points: Vec::new(),
            metric: metric(&self.tabs[i].scene.session.document),
            error: None,
            report_menu: false,
            selected: None,
            accepted: Default::default(),
            descriptions: Vec::new(),
            all_methods: false,
        };
        self.palettes.traverse_adjust = Some(w);
        self.active_modal = Some(crate::app::ModalKind::TraverseAdjust);
        if !source.is_empty() {
            self.traverse_adjust_load(&source);
        }
    }

    /// The traverse of the window's file, solved, with its points.
    fn traverse_adjust_traverse(&self) -> Option<(trv::Traverse, Vec<Row>)> {
        let w = self.palettes.traverse_adjust.as_ref()?;
        let text = read_text(std::path::Path::new(&w.source)).ok()?;
        let file = trv::read_trv2(&text).ok()?;
        let i = self.active_tab;
        let points = c3d::cogo_points(&self.tabs[i].scene.session.document);
        let solved = trv::solve(&file.rows, file.format, &|s| drawing_point(&points, s));
        Some((trv::traverse(&file.rows, &solved, w.settings.curves, w.settings.extend_tangents), file.rows))
    }

    fn traverse_adjust_load(&mut self, source: &str) {
        let Some(w) = self.palettes.traverse_adjust.as_mut() else { return };
        w.source = source.to_string();
        // Measured: a file that cannot be adjusted says so in a message box
        // ("Load the traverse file.") and the window is left without one.
        let refuse = |app: &mut Self, msg: String| {
            if let Some(w) = app.palettes.traverse_adjust.as_mut() {
                w.source.clear();
                w.result = None;
                w.error = None;
            }
            app.traverse_notice("Load the traverse file.", &msg, 1);
        };
        let Some((t, _)) = self.traverse_adjust_traverse() else {
            refuse(self, crate::tf!("The traverse file {} is invalid. Please specify a valid traverse file.", source).into_owned());
            return;
        };
        // Points: the start and each side's end; side shots do not count
        // (measured: a Point and two Lines load, a Point, a Line and side
        // shots do not).
        let sides = t.legs.iter().filter(|l| l.kind != Side::SideShot).count();
        if 1 + sides < 3 {
            refuse(self, crate::tf!("The traverse file {} has less than three points. No adjustment is needed. Please specify another valid traverse file.", source).into_owned());
            return;
        }
        // Measured: start at the first point, end at the last side's point,
        // close on the start. A point the drawing has is shown by its name, one it
        // does not have by its coordinates with their unit
        // ("1285.3553m,985.3553m"; feet "1285.3553',985.3553'").
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let unit = if metric(doc) { "m" } else { "'" };
        let drawn = c3d::cogo_points(doc);
        let shown = |name: &str, at: [f64; 2]| if drawing_point(&drawn, name).is_some() { name.to_string() } else { format!("{:.4}{unit},{:.4}{unit}", at[0], at[1]) };
        let start = t.points.first().map(|p| shown(&p.1, p.2)).unwrap_or_default();
        let end = t.legs.iter().rev().find(|l| l.kind != Side::SideShot).map(|l| shown(&l.name, l.end)).unwrap_or_default();
        let Some(w) = self.palettes.traverse_adjust.as_mut() else { return };
        w.start = start;
        w.end = end;
        w.closure = w.start.clone();
        // Reopened on the same traverse: the points it had (measured).
        if let Some((_, [s, e, c])) = self.palettes.traverse_adjust_last.as_ref().filter(|l| l.0 == source) {
            let known = |v: &str| t.points.iter().any(|p| p.1.eq_ignore_ascii_case(v)) || t.legs.iter().any(|l| l.name.eq_ignore_ascii_case(v));
            if known(s) || trv::parse_xy(s).is_some() {
                w.start = s.clone();
            }
            if known(e) || trv::parse_xy(e).is_some() {
                w.end = e.clone();
            }
            if known(c) || trv::parse_xy(c).is_some() {
                w.closure = c.clone();
            }
        }
        w.accepted = [w.start.clone(), w.end.clone(), w.closure.clone()];
        w.error = None;
        self.palettes.traverse_adjust_last = Some((source.to_string(), [w.start.clone(), w.end.clone(), w.closure.clone()]));
        self.traverse_adjust_run();
    }

    fn traverse_adjust_run(&mut self) {
        let Some((t, _)) = self.traverse_adjust_traverse() else { return };
        let Some(w) = self.palettes.traverse_adjust.as_mut() else { return };
        // A direction field: a bearing, or degrees (math).
        let direction = |s: &str| trv::parse_bearing(s, trv::AngleFormat::DecimalDms).or_else(|| s.trim().parse::<f64>().ok().map(f64::to_radians)).unwrap_or(0.0);
        let directions = Some((direction(&w.observed), direction(&w.closure_direction)));
        let req = trv::Request { start: w.start.clone(), end: w.end.clone(), closure: w.closure.clone(), angular: w.angular, curves: w.settings.curves, directions };
        match trv::adjust(&t, &req, &w.settings.methods()) {
            Ok(a) => {
                w.result = Some(a);
                w.points = t.points.into();
                w.descriptions = t.descriptions;
                w.error = None;
            }
            Err(e) => {
                w.error = Some(crate::t!(e.message()).into_owned());
            }
        }
        if !w.settings.methods().contains(&w.apply) {
            w.apply = w.settings.methods().first().copied().unwrap_or(Method::Compass);
        }
        self.traverse_adjust_preview();
    }

    /// The adjustment to apply drawn over the traverse in its colour, as
    /// temporary graphics (measured: side shots too; Done and REGEN clear it).
    pub(crate) fn traverse_adjust_preview(&mut self) {
        // Measured: the editor stays open with its labels while the window
        // shows the adjustment over them.
        let i = self.active_tab;
        if self.palettes.traverse.open && self.palettes.traverse.tab == Some(self.tabs[i].id) {
            self.traverse_labels();
            return;
        }
        let ents = self.traverse_adjust_preview_entities();
        let wires = self.tabs[i].scene.wires_for_entities(&ents);
        self.tabs[i].scene.set_temp_graphics(wires);
    }

    /// The adjustment to apply, in its colour, while the window is open.
    fn traverse_adjust_preview_entities(&self) -> Vec<EntityType> {
        self
            .palettes
            .traverse_adjust
            .as_ref()
            .and_then(|w| {
                let a = w.result.as_ref()?;
                let m = a.methods.iter().find(|m| m.method == Some(w.apply))?;
                let c = w.settings.color(Some(w.apply));
                Some(
                    m.legs
                        .iter()
                        .map(|l| {
                            let mut line = document::entities::Line::from_points(Vector3::new(l.start[0], l.start[1], 0.0), Vector3::new(l.end[0], l.end[1], 0.0));
                            line.common.color = document::types::Color::Rgb { r: c[0], g: c[1], b: c[2] };
                            EntityType::Line(line)
                        })
                        .collect(),
                )
            })
            .unwrap_or_default()
    }

    /// A point field left: a value that does not name a traverse point goes
    /// back to the last one and the command line says why (measured).
    fn traverse_adjust_commit(&mut self, f: PointField) {
        let Some((t, _)) = self.traverse_adjust_traverse() else { return };
        let Some(w) = self.palettes.traverse_adjust.as_mut() else { return };
        let k = match f {
            PointField::Start => 0,
            PointField::End => 1,
            PointField::Closure => 2,
        };
        let value = [&w.start, &w.end, &w.closure][k].trim().to_string();
        let known = t.points.iter().any(|p| p.1.eq_ignore_ascii_case(&value)) || t.legs.iter().any(|l| l.name.eq_ignore_ascii_case(&value));
        let ok = match f {
            _ => known || trv::parse_xy(&value).is_some(),
        };
        if !ok {
            let message = match f {
                PointField::Start => "Start point is invalid Point Number",
                PointField::End => "End point is invalid Point Number",
                PointField::Closure => "Point of closure is invalid",
            };
            let back = w.accepted[k].clone();
            match f {
                PointField::Start => w.start = back,
                PointField::End => w.end = back,
                PointField::Closure => w.closure = back,
            }
            self.command_line.push_error(crate::t!(message).as_ref());
            return;
        }
        w.accepted[k] = value;
        self.palettes.traverse_adjust_last = Some((w.source.clone(), w.accepted.clone()));
        self.traverse_adjust_run();
    }

    pub(crate) fn on_traverse_adjust(&mut self, m: AdjustMsg) -> Task<Message> {
        let Some(w) = self.palettes.traverse_adjust.as_mut() else { return Task::none() };
        if !matches!(m, AdjustMsg::ReportMenu) {
            w.report_menu = false;
        }
        match m {
            AdjustMsg::Select => {
                return pick(
                    false,
                    crate::t!("Select Traverse").into_owned(),
                    None,
                    vec![(crate::t!("Traverse2 files").into_owned() + " (*.trv2)", vec!["trv2"]), (crate::t!("All Files").into_owned() + " (*.*)", vec!["*"])],
                    |p| Message::TraverseAdjust(p.map_or(AdjustMsg::Nothing, AdjustMsg::SourcePath)),
                )
            }
            AdjustMsg::SourcePath(p) => self.traverse_adjust_load(&p.display().to_string()),
            AdjustMsg::Start(v) => w.start = v,
            AdjustMsg::End(v) => w.end = v,
            AdjustMsg::Closure(v) => w.closure = v,
            AdjustMsg::Commit(f) => self.traverse_adjust_commit(f),
            AdjustMsg::Pick(f) => {
                let prompt = match f {
                    PointField::Start => "Pick a location for the start point",
                    PointField::End => "Pick a location for the end point",
                    PointField::Closure => "Pick a location for the point of closure",
                };
                let target = match f {
                    PointField::Start => "start",
                    PointField::End => "end",
                    PointField::Closure => "closure",
                };
                self.active_modal = None;
                self.traverse_start_pick(Box::new(PointPick::new(target, format!("{}:", crate::t!(prompt)))));
            }
            AdjustMsg::Observed(v) => w.observed = v,
            AdjustMsg::ClosureDirection(v) => w.closure_direction = v,
            AdjustMsg::CommitDirections => self.traverse_adjust_run(),
            AdjustMsg::PickDirection(observed) => {
                self.active_modal = None;
                self.traverse_start_pick(Box::new(DirectionPick::new(if observed { "observed" } else { "closure" })));
            }
            AdjustMsg::Angular(v) => {
                w.angular = v;
                self.prefs.traverse.angular = v;
                self.save_config();
                self.traverse_adjust_run();
            }
            AdjustMsg::Apply(m) => {
                w.apply = m;
                self.traverse_adjust_preview();
            }
            AdjustMsg::AllMethods(v) => w.all_methods = v,
            AdjustMsg::Settings => {
                self.palettes.traverse_adjust_settings = Some(AdjustSettingsWindow { settings: w.settings, menu: None });
                self.active_modal = Some(crate::app::ModalKind::TraverseAdjustSettings);
            }
            AdjustMsg::ReportMenu => w.report_menu = !w.report_menu,
            AdjustMsg::Report { all } => {
                return pick(
                    true,
                    crate::t!("Generate Report").into_owned(),
                    Some("adjustmentReport.html".into()),
                    vec![(crate::t!("Html Files").into_owned(), vec!["html"]), (crate::t!("PDF Files").into_owned(), vec!["pdf"])],
                    if all { |p| Message::TraverseAdjust(p.map_or(AdjustMsg::Nothing, |p| AdjustMsg::ReportPath(p, true))) } else { |p| Message::TraverseAdjust(p.map_or(AdjustMsg::Nothing, |p| AdjustMsg::ReportPath(p, false))) },
                );
            }
            AdjustMsg::ReportPath(p, all) => self.traverse_report(&p, all),
            AdjustMsg::ApplyAdjustment => {
                let stem = std::path::Path::new(&w.source).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Traverse".into());
                let name = format!("{stem}-{}.trv2", w.apply.name().replace(' ', ""));
                return pick(
                    true,
                    crate::t!("Apply Adjustment").into_owned(),
                    Some(name),
                    vec![(crate::t!("Traverse2 files").into_owned() + " (*.trv2)", vec!["trv2"])],
                    |p| Message::TraverseAdjust(p.map_or(AdjustMsg::Nothing, AdjustMsg::ApplyPath)),
                );
            }
            AdjustMsg::ApplyPath(p) => self.traverse_apply(&p),
            AdjustMsg::Done => {
                self.palettes.traverse_adjust = None;
                self.active_modal = None;
                self.traverse_adjust_preview();
            }
            AdjustMsg::Help => self.command_line.push_info(crate::t!("Traverse Adjustment: the closure of a traverse file as input and after each method; Apply Adjustment writes the adjusted traverse to a file and draws it.").as_ref()),
            AdjustMsg::SelectRow(k) => w.selected = Some(k),
            AdjustMsg::Nothing => {}
        }
        Task::none()
    }

    pub(crate) fn on_traverse_adjust_settings(&mut self, m: AdjustSettingsMsg) -> Task<Message> {
        let Some(w) = self.palettes.traverse_adjust_settings.as_mut() else { return Task::none() };
        let s = &mut w.settings;
        match m {
            AdjustSettingsMsg::Include(k, v) => {
                // The default method stays shown.
                if !(Method::ALL[k] == s.default && !v) {
                    s.include[k] = v;
                }
            }
            AdjustSettingsMsg::Default(k) => {
                s.default = Method::ALL[k];
                s.include[k] = true;
            }
            AdjustSettingsMsg::Color(k, c) => {
                s.colors[k] = c;
                w.menu = None;
            }
            AdjustSettingsMsg::AngularColor(c) => {
                s.angular_color = c;
                w.menu = None;
            }
            AdjustSettingsMsg::Curves(c) => s.curves = c,
            AdjustSettingsMsg::ExtendTangents(v) => s.extend_tangents = v,
            AdjustSettingsMsg::ColorMenu(k) => w.menu = k,
            AdjustSettingsMsg::Help => self.command_line.push_info(crate::t!("COGO Adjustment Settings: the methods the window shows, the one it applies first, their colours and how arcs are adjusted.").as_ref()),
            AdjustSettingsMsg::Ok | AdjustSettingsMsg::Apply => {
                let s = w.settings;
                let ok = matches!(m, AdjustSettingsMsg::Ok);
                let p = &mut self.prefs.traverse;
                p.include = s.include;
                p.default_method = Method::ALL.iter().position(|x| *x == s.default).unwrap_or(0) as u8;
                p.colors = s.colors;
                p.angular_color = s.angular_color;
                p.at_pi = s.curves == CurveMode::AtPi;
                p.extend_tangents = s.extend_tangents;
                self.save_config();
                if let Some(a) = self.palettes.traverse_adjust.as_mut() {
                    a.settings = s;
                }
                self.traverse_adjust_run();
                if ok {
                    self.palettes.traverse_adjust_settings = None;
                    self.active_modal = Some(crate::app::ModalKind::TraverseAdjust);
                }
            }
        }
        Task::none()
    }

    fn traverse_report(&mut self, path: &std::path::Path, all: bool) {
        let Some(w) = self.palettes.traverse_adjust.as_ref() else { return };
        let Some(a) = &w.result else { return };
        let info = trv::ReportInfo {
            file: std::path::Path::new(&w.source).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            applied: w.apply,
            start: w.start.clone(),
            end: w.end.clone(),
            closure: w.closure.clone(),
            angular: w.angular,
            backsight: w.observed.clone(),
            closure_direction: w.closure_direction.clone(),
            metric: w.metric,
            all,
        };
        let settings = w.settings;
        let color = move |r: &trv::Adjusted| if r.name == "Angular" { settings.angular_color } else { settings.color(r.method) };
        let pdf = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
        let bytes = if pdf { trv::report_pdf(a, &w.points, &info) } else { trv::report_html(a, &w.points, &info, &color).into_bytes() };
        if let Err(e) = write_bytes(path, &bytes) {
            self.command_line.push_error(&e);
        }
    }

    /// Apply Adjustment: the adjusted traverse written to `path`, then
    /// drawn: the input sides with their bearing and length, the method's
    /// sides in its colour; COGO points stay (measured). One undo step.
    fn traverse_apply(&mut self, path: &std::path::Path) {
        let Some(w) = self.palettes.traverse_adjust.as_ref() else { return };
        let Some(a) = &w.result else {
            self.command_line.push_error(crate::t!("No adjustment selected. Please select an adjustment.").as_ref());
            return;
        };
        let Some(adjusted) = a.methods.iter().find(|m| m.method == Some(w.apply)).cloned() else {
            self.command_line.push_error(crate::t!("No adjustment applied.").as_ref());
            return;
        };
        let text = trv::adjusted_trv2(&adjusted, &w.points, &w.descriptions, w.metric);
        if let Err(e) = write_bytes(path, text.as_bytes()) {
            self.command_line.push_error(&crate::tf!("Apply Adjustment failed. {}", e));
            return;
        }
        let input = a.input.legs.clone();
        let c = w.settings.color(Some(w.apply));
        let i = self.active_tab;
        let layer = self.tabs[i].active_layer.clone();
        let mut ents = Vec::new();
        for l in &input {
            let mut line = document::entities::Line::from_points(Vector3::new(l.start[0], l.start[1], 0.0), Vector3::new(l.end[0], l.end[1], 0.0));
            line.common.layer = layer.clone();
            ents.push(EntityType::Line(line));
            let mut m = document::entities::MText::new();
            let d = l.direction();
            m.value = format!("{}\\P{:.3}{}", trv::bearing_text(d), l.length(), trv::units(w.metric).0);
            m.insertion_point = Vector3::new((l.start[0] + l.end[0]) / 2.0, (l.start[1] + l.end[1]) / 2.0, 0.0);
            m.height = 0.1;
            m.rotation = trv::norm(d);
            m.attachment_point = document::entities::AttachmentPoint::MiddleCenter;
            m.common.layer = layer.clone();
            m.common.color = document::types::Color::Index(7);
            ents.push(EntityType::MText(Box::new(m)));
        }
        for l in &adjusted.legs {
            let mut line = document::entities::Line::from_points(Vector3::new(l.start[0], l.start[1], 0.0), Vector3::new(l.end[0], l.end[1], 0.0));
            line.common.layer = layer.clone();
            line.common.color = document::types::Color::Rgb { r: c[0], g: c[1], b: c[2] };
            ents.push(EntityType::Line(line));
        }
        self.push_undo_snapshot(i, "TRAVERSEADJUSTMENT");
        let handles = self.tabs[i].scene.add_entities(ents);
        let _ = handles;
        self.tabs[i].dirty = true;
        self.finish_pending_history(i);
        // In the system's own path form (backslashes on Windows).
        let saved = crate::tf!("Traverse file saved to {}", path.to_string_lossy().replace('/', std::path::MAIN_SEPARATOR_STR)).into_owned();
        self.command_line.push_output(&saved);
        // The editor's labels come back over the drawn traverse.
        self.traverse_adjust_preview();
        self.traverse_notice("Apply Adjustment", &saved, 2);
    }
}

fn fmt_num(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

fn start_traverse_editor(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_traverse_editor();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TRAVERSEEDITOR"],
    start_traverse_editor
));

fn start_traverse_adjustment(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_traverse_adjustment(None);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TRAVERSEADJUSTMENT"],
    start_traverse_adjustment
));

fn start_point_picked(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.traverse_point_picked(command_text[POINT_PICKED.len()..].trim());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: POINT_PICKED,
    start: start_point_picked,
});

fn start_direction_picked(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.traverse_direction_picked(command_text[DIRECTION_PICKED.len()..].trim());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: DIRECTION_PICKED,
    start: start_direction_picked,
});

fn start_polyline_picked(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let rest = command_text[POLYLINE_PICKED.len()..].trim().to_string();
    if rest.is_empty() {
        let i = app.active_tab;
        app.tabs[i].active_cmd = None;
    } else {
        app.traverse_polyline_picked(&rest);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: POLYLINE_PICKED,
    start: start_polyline_picked,
});


fn start_renumber(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.traverse_renumber(command_text[RENUMBER_PICKED.len()..].trim());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: RENUMBER_PICKED,
    start: start_renumber,
});
