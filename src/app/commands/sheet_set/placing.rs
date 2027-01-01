//! Place on Sheet: the views of a model drawing and the callout and label
//! blocks of a set, placed on the open sheet.

use super::*;
use crate::command::{CadCommand, CmdOption, CmdResult};
use crate::scene::model::wire_model::WireModel;
use crate::ui::window::sheet_set::{Placing, ViewAction};
use glam::DVec3;

/// The insertion point of Place on Sheet (with the scale, picked from the
/// right-click list) or of a callout / view label block.
struct SheetSetPlaceCommand {
    /// The view's size in model units (zero for a block).
    size: (f64, f64),
    scale: f64,
    scales: Vec<(String, f64)>,
}

impl CadCommand for SheetSetPlaceCommand {
    fn name(&self) -> &'static str {
        "SSMPLACE"
    }

    fn prompt(&self) -> String {
        crate::t!("Specify insertion point:").into_owned()
    }

    fn options(&self) -> Vec<CmdOption> {
        self.scales
            .iter()
            .map(|(name, _)| CmdOption::new(name, name))
            .collect()
    }

    fn wants_text_input(&self) -> bool {
        !self.scales.is_empty()
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let (_, scale) = self
            .scales
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(text.trim()))?;
        self.scale = *scale;
        Some(CmdResult::NeedPoint)
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        CmdResult::Dispatch(format!("_SSMPLACEPOINT {} {} {}", pt.x, pt.y, self.scale))
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    /// The viewport's outline follows the cursor at its lower-left corner.
    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        let (w, h) = (self.size.0 * self.scale, self.size.1 * self.scale);
        if w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        let p = |x: f64, y: f64| [pt.x + x, pt.y + y, pt.z];
        vec![WireModel::solid_f64(
            "ssm_place".to_string(),
            vec![p(0.0, 0.0), p(w, 0.0), p(w, h), p(0.0, h), p(0.0, 0.0)],
            WireModel::CYAN,
            false,
        )]
    }
}

/// A model view to place: centre (world), width, height, target, direction.
struct ModelView {
    center: document::types::Vector3,
    width: f64,
    height: f64,
    target: document::types::Vector3,
    direction: document::types::Vector3,
}

/// Named view `view` of a model drawing, or its extents.
fn model_view(doc: &document::Document, view: Option<&str>) -> Option<ModelView> {
    use document::types::Vector3;
    if let Some(name) = view {
        let v = doc
            .views
            .iter()
            .find(|v| !v.paper_space && v.name.eq_ignore_ascii_case(name))?;
        let c = crate::scene::named_view_center(v);
        return Some(ModelView {
            center: Vector3::new(c.x, c.y, c.z),
            width: v.width.abs().max(1e-6),
            height: v.height.abs().max(1e-6),
            target: v.target,
            direction: v.direction,
        });
    }
    let (lo, hi) = (
        &doc.header.model_space_extents_min,
        &doc.header.model_space_extents_max,
    );
    let (w, h) = (hi.x - lo.x, hi.y - lo.y);
    if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
        return None;
    }
    Some(ModelView {
        center: Vector3::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, 0.0),
        width: w,
        height: h,
        target: Vector3::ZERO,
        direction: Vector3::new(0.0, 0.0, 1.0),
    })
}

/// Place on Sheet's reference to model drawing `drawing`, by a relative path.
fn view_reference(drawing: &str) -> crate::modules::insert::xattach::XrefAttachRequest {
    crate::modules::insert::xattach::XrefAttachRequest {
        path: drawing.to_string(),
        overlay: false,
        path_type: crate::io::xref_model::Pathtype::Relative,
        ignore_units: false,
    }
}

/// Reads a reference's drawing (stored path, folder it resolves against).
type ReferenceReader = fn(&str, &Path) -> crate::io::xref::XrefRead;

/// Read a reference's drawing (run on a worker thread).
pub(super) fn read_reference(raw: &str, base: &Path) -> crate::io::xref::XrefRead {
    crate::io::xref::read_xref_file(raw, base, None)
}

/// The view and the sheet a block is put on, by their ids, in the open sheet
/// set `set`.
pub(super) struct SetPlace<'a> {
    pub(super) set: usize,
    pub(super) sheet: &'a str,
    pub(super) view: &'a str,
}

impl OpenCADStudio {
    /// A drawing read and cached, or the task that reads it off the UI thread
    /// and then handles `then` again.
    pub(super) fn drawing_or_read(
        &mut self,
        path: &str,
        then: SheetSetMsg,
    ) -> Result<std::sync::Arc<document::Document>, Task<Message>> {
        if let Some(doc) = self.sheet_sets.sheet_set.drawings.get(path) {
            return Ok(doc);
        }
        let path = path.to_string();
        Err(crate::app::update::background_task(
            crate::t!("Sheet Set Manager"),
            {
                let path = path.clone();
                move || crate::ui::window::sheet_set::read_drawing(&path)
            },
            move |read| Message::SheetSet(SheetSetMsg::DrawingRead(path, read, Box::new(then))),
        ))
    }

    /// A block preview (`name` empty: the drawing's model space) of a cached
    /// drawing, cached by `file|name`; returns its key.
    pub(super) fn block_preview(&mut self, file: &str, name: &str) -> Option<String> {
        let key = format!("{}|{}", ss::path_key(file), name);
        if self.sheet_sets.sheet_set.previews.contains_key(&key) {
            return Some(key);
        }
        // The cached drawing is lent to a scene for tessellation, not copied.
        let (modified, doc) = self.sheet_sets.sheet_set.drawings.take(file)?;
        let mut scene = crate::scene::Scene::new();
        scene.session.document = std::sync::Arc::try_unwrap(doc).unwrap_or_else(|doc| (*doc).clone());
        let wires = if name.is_empty() {
            let model = scene.session.document.header.model_space_block_handle;
            let entities: Vec<document::EntityType> = scene
                .session.document
                .entities()
                .filter(|e| e.common().owner_handle == model)
                .filter(|e| {
                    !matches!(
                        e,
                        document::EntityType::Block(_) | document::EntityType::BlockEnd(_)
                    )
                })
                .take(20_000)
                .cloned()
                .collect();
            scene.wires_for_entities(&entities)
        } else {
            scene.block_preview_wires(name)
        };
        let doc = std::mem::take(&mut scene.session.document);
        self.sheet_sets.sheet_set
            .drawings
            .insert(file, modified, std::sync::Arc::new(doc));
        self.sheet_sets.sheet_set.previews.insert(key.clone(), wires);
        Some(key)
    }

    /// The file and block name behind a List of Blocks id.
    pub(super) fn listed_block(&self, set: usize, id: &str) -> Option<(String, String)> {
        if let Some(spec) = id.strip_prefix("new:") {
            let mut p = spec.splitn(3, '|');
            return Some((p.next()?.to_string(), p.next()?.to_string()));
        }
        let db = self.sheet_sets.sheet_set.sets.get(set)?;
        let b = db.find(id)?;
        Some((db.resolve_file(b), b.prop("Name").unwrap_or("").to_string()))
    }

    /// Named model views of a drawing (read once, when its row is opened);
    /// `Err` reads the drawing first.
    pub(super) fn load_model_views(&mut self, path: &str) -> Result<(), Task<Message>> {
        let key = ss::path_key(path);
        if self.sheet_sets.sheet_set.model_views.contains_key(&key) {
            return Ok(());
        }
        let doc = self.drawing_or_read(path, SheetSetMsg::SeeViews(path.to_string()))?;
        let views = doc
            .views
            .iter()
            .filter(|v| !v.paper_space)
            .map(|v| v.name.clone())
            .collect();
        self.sheet_sets.sheet_set.model_views.insert(key, views);
        Ok(())
    }

    /// The current set's sheet shown by the active tab at its current layout.
    pub(super) fn current_sheet(&self) -> Option<(usize, String)> {
        let set = self.sheet_sets.sheet_set.current?;
        let db = self.sheet_sets.sheet_set.db()?;
        let tab = &self.tabs[self.active_tab];
        let path = tab.current_path.as_ref()?.to_string_lossy().to_string();
        let layout = tab.scene.session.current_layout.clone();
        let sheet = db.sheet_for(&path, Some(&layout))?;
        sheet
            .named("Layout")
            .and_then(|r| r.prop("Name"))
            .is_some_and(|n| n.eq_ignore_ascii_case(&layout))
            .then(|| (set, sheet.id().to_string()))
    }

    /// Start the insertion point of Place on Sheet / a callout or label block.
    fn start_placing(&mut self, placing: Placing, size: (f64, f64)) {
        let i = self.active_tab;
        let scales: Vec<(String, f64)> = if size.0 > 0.0 {
            self.tabs[i]
                .scene
                .scale_list()
                .into_iter()
                .filter(|(_, _, factor)| *factor > 0.0)
                .map(|(name, _, factor)| (name, factor))
                .collect()
        } else {
            Vec::new()
        };
        self.sheet_sets.sheet_set.placing = Some(placing);
        let command = SheetSetPlaceCommand {
            size,
            scale: 1.0,
            scales,
        };
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
    }

    /// Place on Sheet: only on a sheet of this set open at its layout.
    /// The model drawing and the set's view label block drawing are read
    /// first, then the model drawing for its reference.
    pub(super) fn start_place_view(&mut self, drawing: String, view: Option<String>) -> Task<Message> {
        self.start_place_view_with(drawing, view, None, read_reference)
    }

    /// [`Self::start_place_view`] with the reference read so far (for the
    /// sheet drawing at its path), and the reader of the reference.
    pub(super) fn start_place_view_with(
        &mut self,
        drawing: String,
        view: Option<String>,
        read: Option<(Option<PathBuf>, Box<crate::io::xref::XrefRead>)>,
        reader: ReferenceReader,
    ) -> Task<Message> {
        if self.tabs[self.active_tab]
            .scene
            .session.current_layout
            .eq_ignore_ascii_case("Model")
        {
            self.command_line.push_error(
                crate::t!("Content cannot be placed into model space. Please switch to paper space and try again.")
                    .as_ref(),
            );
            return Task::none();
        }
        let Some((set, sheet)) = self.current_sheet() else {
            self.command_line.push_error(
                crate::t!("Open a sheet of this sheet set at its layout to place a view on it.")
                    .as_ref(),
            );
            return Task::none();
        };
        let again = || SheetSetMsg::PlaceOnSheet(drawing.clone(), view.clone());
        let label = self.sheet_sets.sheet_set.db().and_then(|db| {
            db.sheet_set()
                .named("DefLabelBlk")
                .map(|b| db.resolve_file(b))
        });
        if let Some(label) = label.filter(|l| Path::new(l).is_file()) {
            if let Err(task) = self.drawing_or_read(&label, again()) {
                return task;
            }
        }
        let size = match self.drawing_or_read(&drawing, again()) {
            Ok(doc) => model_view(&doc, view.as_deref()).map(|v| (v.width, v.height)),
            Err(task) => return task,
        };
        let Some(size) = size else {
            self.command_line
                .push_error(crate::tf!("{}: no view to place.", drawing).as_ref());
            return Task::none();
        };
        // The reference is read on a worker, for this sheet drawing; a
        // reference already in the sheet reads nothing.
        let i = self.active_tab;
        let host = self.tabs[i].current_path.clone();
        let read = match read {
            Some((read_host, read)) if read_host == host => Some(read),
            _ if crate::modules::insert::xattach::existing_reference(
                &self.tabs[i].scene,
                &crate::modules::insert::xattach::path_to_block_name(&drawing),
            )
            .is_some() =>
            {
                None
            }
            _ => {
                let request = view_reference(&drawing);
                let (raw, base) =
                    crate::modules::insert::xattach::xref_read_inputs(&request, host.as_deref());
                // No folder to resolve against: nothing to read, as before.
                match base {
                    None => None,
                    Some(base) => {
                        return crate::app::update::background_task(
                            crate::t!("Place on Sheet"),
                            move || reader(&raw, &base),
                            move |read| {
                                Message::SheetSet(SheetSetMsg::ViewReferenceRead(
                                    drawing,
                                    view,
                                    host,
                                    Box::new(read),
                                ))
                            },
                        )
                    }
                }
            }
        };
        self.start_placing(
            Placing::View {
                set,
                sheet,
                drawing,
                view,
                read,
            },
            size,
        );
        Task::none()
    }

    /// A sheet view's commands.
    pub(super) fn view_menu(&mut self, id: String, action: ViewAction) -> Task<Message> {
        let Some(set) = self.sheet_sets.sheet_set.current else {
            return Task::none();
        };
        let Some(db) = self.sheet_sets.sheet_set.db() else {
            return Task::none();
        };
        let Some(sheet) = db
            .parent_of(&id)
            .and_then(|v| db.parent_of(v.id()))
            .map(|s| s.id().to_string())
        else {
            return Task::none();
        };
        let view_name = db
            .find(&id)
            .and_then(|v| v.named("NamedView"))
            .and_then(|r| r.prop("Name"))
            .unwrap_or("")
            .to_string();
        match action {
            ViewAction::Display => {
                let open = db
                    .layout_reference(&sheet, "Layout")
                    .map(|r| self.tab_showing(Path::new(&r.file_name)).is_some())
                    .unwrap_or(false);
                let task = self.open_sheet(&sheet);
                if open {
                    return task.chain(Task::done(Message::Command(format!(
                        "VIEW RESTORE {view_name}"
                    ))));
                }
                self.sheet_sets.sheet_set.pending_view = Some(view_name);
                return task;
            }
            ViewAction::Rename => {
                self.sheet_sets.sheet_set.dialog = Some(SsDialog::Form(view_form(db, set, &id)));
                self.active_modal = Some(crate::app::ModalKind::SheetSet);
            }
            ViewAction::Category(category) => {
                if let Some(db) = self.sheet_sets.sheet_set.db_mut() {
                    if let Some(v) = db.find_mut(&id) {
                        let mut r = ss::object(
                            "AcSmObjectReference",
                            ss::CLSID_OBJECT_REFERENCE,
                            Some("Category"),
                        );
                        r.set_prop_vt("ReferencedObject", -1, &category);
                        v.put_named(r);
                    }
                }
                self.save_current_sheet_set();
            }
            ViewAction::Callout(_) | ViewAction::Label
                if self.tabs[self.active_tab]
                    .scene
                    .session.current_layout
                    .eq_ignore_ascii_case("Model") =>
            {
                self.command_line
                    .push_error(crate::t!("Content cannot be placed into model space. Please switch to paper space and try again.").as_ref());
            }
            ViewAction::Callout(_) | ViewAction::Label
                if self.current_sheet().map(|s| s.1) != Some(sheet.clone()) =>
            {
                self.command_line.push_error(
                    crate::t!("Open the view's sheet at its layout to place a block on it.")
                        .as_ref(),
                );
            }
            ViewAction::Callout(_) | ViewAction::Label => {
                let b = match &action {
                    ViewAction::Callout(block) => db.find(block),
                    _ => db.sheet_set().named("DefLabelBlk"),
                };
                let Some(b) = b else {
                    if action == ViewAction::Label {
                        self.command_line.push_error(
                            crate::t!("The sheet set has no label block for views.").as_ref(),
                        );
                    }
                    return Task::none();
                };
                let (file, name) = (db.resolve_file(b), b.prop("Name").unwrap_or("").to_string());
                // The block's drawing is read first.
                if let Err(task) =
                    self.drawing_or_read(&file, SheetSetMsg::ViewMenu(id.clone(), action))
                {
                    return task;
                }
                self.start_placing(
                    Placing::Block {
                        set,
                        sheet,
                        view: id,
                        file,
                        name,
                    },
                    (0.0, 0.0),
                );
            }
        }
        Task::none()
    }

    /// Bring block `name` of drawing `file` into tab `i` (when missing) and
    /// insert it at `at` with its attributes; their `?View.` / `?Sheet.`
    /// fields become the view's and sheet's navigation fields.
    pub(super) fn insert_set_block(
        &mut self,
        i: usize,
        file: &str,
        name: &str,
        at: document::types::Vector3,
        place: SetPlace<'_>,
    ) {
        let SetPlace { set, sheet, view } = place;
        let Some(source) = self.sheet_sets.sheet_set.drawings.get(file) else {
            self.command_line
                .push_error(crate::tf!("{}: cannot be read.", file).as_ref());
            return;
        };
        let probe = document::EntityType::Insert(Box::new(document::entities::Insert::new(
            name.to_string(),
            document::types::Vector3::ZERO,
        )));
        let mut deps = crate::app::ClipboardDeps::capture(&source, std::slice::from_ref(&probe));
        ocs_session::clipboard::anonymous::free_names(
            &self.tabs[i].scene.session.document,
            &mut deps,
            &mut [],
        );
        self.merge_dependencies(i, &deps);
        let mut created = Vec::new();
        for def in &deps.blocks {
            let scene = &mut self.tabs[i].scene;
            if scene.session.document.block_records.get(&def.name).is_none() {
                let mut entities = def.entities.clone();
                crate::app::command_driver::clipboard::adopt_definitions(
                    &mut scene.session.document,
                    &deps,
                    &mut entities,
                );
                scene.define_block_raw(&def.name, def.base_point, entities);
                created.push(def);
            }
        }
        // The fields of the attribute definitions, which the reference copies.
        {
            use crate::app::command_driver::clipboard::{
                block_record_map, import_block_def_fields,
            };
            let document = &mut self.tabs[i].scene.session.document;
            let records = block_record_map(document, &deps.blocks);
            for def in created {
                import_block_def_fields(document, def, &records);
            }
        }
        let units = source
            .block_records
            .get(name)
            .map(|b| b.units)
            .filter(|u| *u != 0)
            .unwrap_or(source.header.insertion_units);
        let host = self.tabs[i].scene.session.document.header.insertion_units;
        let k = crate::app::properties::insert_unit_scale(host, units).unwrap_or(1.0);
        let mut insert = document::entities::Insert::new(name.to_string(), at).with_scale(k, k, k);
        let doc = &self.tabs[i].scene.session.document;
        let transform = crate::scene::render_graph::insert_transform(doc, &insert);
        let attdefs: Vec<document::entities::AttributeDefinition> = doc
            .block_records
            .get(name)
            .map(|br| {
                br.entity_handles
                    .iter()
                    .filter_map(|h| match doc.get_entity(*h) {
                        Some(document::EntityType::AttributeDefinition(d)) => Some(d.as_ref().clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for d in &attdefs {
            let mut a = document::entities::AttributeEntity::from_definition(d, None);
            a.apply_transform(&transform);
            insert.attributes.push(a);
        }
        let handle = self.tabs[i]
            .scene
            .add_entity(document::EntityType::Insert(Box::new(insert)));
        let Some(db) = self.sheet_sets.sheet_set.sets.get(set) else {
            return;
        };
        let (view_prefix, sheet_prefix) = (component_prefix(db, view), component_prefix(db, sheet));
        crate::entities::field::attach_attribute_fields_mapped(
            &mut self.tabs[i].scene.session.document,
            handle,
            &|code: &str| {
                code.replace("?View.", &view_prefix)
                    .replace("?Sheet.", &sheet_prefix)
            },
        );
        self.tabs[i]
            .scene
            .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
    }

    /// The insertion point was picked: place the view (xref, viewport, paper
    /// named view, view label, sheet view record) or the block.
    pub(super) fn place_at(&mut self, i: usize, x: f64, y: f64, scale: f64) {
        use document::types::Vector3;
        let Some(placing) = self.sheet_sets.sheet_set.placing.take() else {
            return;
        };
        self.push_undo_snapshot(i, "Place on Sheet");
        match placing {
            Placing::Block {
                set,
                sheet,
                view,
                file,
                name,
            } => {
                let place = SetPlace { set, sheet: &sheet, view: &view };
                self.insert_set_block(i, &file, &name, Vector3::new(x, y, 0.0), place);
            }
            Placing::View {
                set,
                sheet,
                drawing,
                view,
                read,
            } => {
                let Some(mv) = self
                    .sheet_sets.sheet_set
                    .drawings
                    .get(&drawing)
                    .and_then(|d| model_view(&d, view.as_deref()))
                else {
                    return;
                };
                let title = view.clone().unwrap_or_else(|| {
                    Path::new(&drawing)
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default()
                });
                // The model drawing is attached to the sheet's model space,
                // from the worker's read.
                let host = self.tabs[i].current_path.clone();
                let request = view_reference(&drawing);
                let scene = &mut self.tabs[i].scene;
                let xref = crate::modules::insert::xattach::prepare_named_xref_definition_with(
                    scene,
                    &request,
                    host.as_deref(),
                    &crate::modules::insert::xattach::path_to_block_name(&request.path),
                    read.map(|read| *read),
                );
                let model = scene.session.document.header.model_space_block_handle;
                let inserted = scene.session.document.entities().any(|e| {
                    e.common().owner_handle == model && matches!(e, document::EntityType::Insert(ins) if ins.block_name.eq_ignore_ascii_case(&xref))
                });
                if !inserted {
                    let saved = std::mem::replace(&mut scene.session.current_layout, "Model".to_string());
                    scene.add_entity(document::EntityType::Insert(
                        Box::new(document::entities::Insert::new(xref, Vector3::ZERO)),
                    ));
                    scene.session.current_layout = saved;
                }
                // The viewport: lower-left corner at the point, the view at the scale.
                let (w, h) = (mv.width * scale, mv.height * scale);
                let mut vp = document::entities::Viewport::new();
                ocs_model::entities::layout_sheet::show_ucs_icon_at_origin(&mut vp);
                vp.center = Vector3::new(x + w / 2.0, y + h / 2.0, 0.0);
                vp.width = w;
                vp.height = h;
                vp.id = scene.next_viewport_id();
                vp.view_target = mv.target;
                vp.view_direction = mv.direction;
                // ponytail: plan views only (the DCS offset is the world XY
                // offset); a twisted or 3D view needs the view basis here.
                vp.view_center =
                    Vector3::new(mv.center.x - mv.target.x, mv.center.y - mv.target.y, 0.0);
                vp.view_height = mv.height;
                vp.custom_scale = scale;
                scene.add_entity(document::EntityType::Viewport(Box::new(vp)));
                // A paper-space named view of the same name frames it.
                let mut named = document::tables::View::new(title.as_str());
                named.handle = scene.session.document.allocate_handle();
                named.paper_space = true;
                named.center = Vector3::new(x + w / 2.0, y + h / 2.0, 0.0);
                named.width = w;
                named.height = h;
                named.direction = Vector3::new(0.0, 0.0, 1.0);
                let view_handle = format!("{:X}", named.handle.value());
                scene.session.document.views.add_or_replace(named);
                let file = host
                    .map(|p| ss::native_path(&p.to_string_lossy()))
                    .unwrap_or_default();
                let Some(db) = self.sheet_sets.sheet_set.sets.get_mut(set) else {
                    return;
                };
                // The view joins the set's default (unnamed) category.
                let category = db
                    .sheet_set()
                    .named("ViewCategories")
                    .and_then(|c| {
                        c.children
                            .iter()
                            .find(|k| k.name == "AcSmViewCategory" && k.prop("Name").is_none())
                    })
                    .map(|k| k.id().to_string());
                let reference = LayoutReference {
                    file_name: file,
                    name: title.clone(),
                    handle: view_handle,
                };
                let Some(view_id) =
                    db.add_sheet_view(&sheet, category.as_deref(), &reference, &title)
                else {
                    return;
                };
                let label = db
                    .sheet_set()
                    .named("DefLabelBlk")
                    .map(|b| (db.resolve_file(b), b.prop("Name").unwrap_or("").to_string()));
                // The set is written first, so the label's fields find the new view.
                self.sheet_sets.sheet_set.current = Some(set);
                self.save_current_sheet_set();
                if let Some((file, name)) = label {
                    let place = SetPlace { set, sheet: &sheet, view: &view_id };
                    self.insert_set_block(i, &file, &name, Vector3::new(x, y, 0.0), place);
                }
            }
        }
        self.tabs[i].dirty = true;
        self.refresh_xref_manager();
    }
}
