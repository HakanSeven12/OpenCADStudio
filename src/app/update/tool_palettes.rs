//! Update handlers and workflow logic for the dockable Tool Palettes panel
//! (`PanelId::ToolPalettes`, `TOOLPALETTES` / `TP` and `TOOLPALETTESCLOSE`).

use crate::app::{ClipboardDeps, Message, OpenCADStudio};
use crate::command::CadCommand;
use crate::modules::insert::insert_block::InsertBlockCommand;
use crate::ui::window::block_palette::BlockPreview;
use crate::ui::window::tool_palettes::{
    user_block_names, BlockTool, ToolLayerRestore, ToolPalettesMsg,
};
use document::entities::Insert;
use document::types::Vector3;
use document::EntityType;
use iced::Task;
use std::rc::Rc;

impl OpenCADStudio {
    /// Open or close the dockable Tool Palettes panel.
    pub(in crate::app) fn set_tool_palettes_open(&mut self, open: bool) -> Task<Message> {
        let id = crate::ui::dock::PanelId::ToolPalettes;
        if open {
            self.refresh_tool_palettes();
        } else {
            self.tool_ui.tool_palettes.placing = None;
        }
        let task = self.dock_set_open(id, open);
        self.ribbon.show_tool_palettes = self.dock_panel_visible(id);
        self.save_config();
        task
    }

    /// Refresh preview wires and default block selection for the Tool Palettes panel.
    pub(in crate::app) fn refresh_tool_palettes(&mut self) {
        self.tool_ui.tool_palettes.ensure_non_empty();
        let i = self.active_tab;
        if i >= self.tabs.len() {
            return;
        }
        let available = user_block_names(&self.tabs[i].scene.session.document);
        if self
            .tool_ui.tool_palettes
            .selected_drawing_block
            .as_ref()
            .is_none_or(|cur| !available.iter().any(|b| b == cur))
        {
            self.tool_ui.tool_palettes.selected_drawing_block = available.first().cloned();
        }
        for tab in &mut self.tool_ui.tool_palettes.palettes {
            for tool in &mut tab.tools {
                if !tool.command.is_empty() {
                    continue;
                }
                if self.tabs[i]
                    .scene
                    .session.document
                    .block_records
                    .get(&tool.name)
                    .is_some()
                {
                    let wires = self.tabs[i].scene.block_preview_wires(&tool.name);
                    let preview = BlockPreview::default();
                    preview.fill(wires);
                    tool.preview = Rc::new(preview);
                } else if tool.preview.wires().is_none() {
                    if let Some(deps) = &tool.captured {
                        if let Some(wires) = preview_wires_from_captured(&tool.name, deps) {
                            let preview = BlockPreview::default();
                            preview.fill(wires);
                            tool.preview = Rc::new(preview);
                        }
                    }
                }
            }
        }
    }

    /// Capture a reusable `BlockTool` from block definition `block_name` in tab `tab_idx`.
    pub(in crate::app) fn capture_block_tool(
        &mut self,
        tab_idx: usize,
        block_name: &str,
    ) -> Option<BlockTool> {
        let tab = self.tabs.get_mut(tab_idx)?;
        let br = tab.scene.session.document.block_records.get(block_name)?;
        if br.flags.is_xref
            || br.is_anonymous()
            || br.name.eq_ignore_ascii_case("*Model_Space")
            || br.name.eq_ignore_ascii_case("*Paper_Space")
        {
            return None;
        }
        let canonical_name = br.name.clone();
        let record_handle = br.handle;
        let description = br.description.clone();
        let dynamic = tab.scene.session.document.is_dynamic_block(record_handle)
            || crate::scene::block_authoring::export_graph(&tab.scene.session.document, record_handle)
                .is_some();
        let annotative =
            crate::scene::annotative::block_is_annotative(&tab.scene.session.document, &canonical_name);
        let probe = EntityType::Insert(Box::new(Insert::new(canonical_name.clone(), Vector3::ZERO)));
        let captured = ClipboardDeps::capture(&tab.scene.session.document, &[probe]);
        let wires = tab.scene.block_preview_wires(&canonical_name);
        let preview = BlockPreview::default();
        preview.fill(wires);
        let source = tab
            .current_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        Some(BlockTool {
            name: canonical_name.clone(),
            label: canonical_name,
            description,
            source,
            dynamic,
            annotative,
            scale: 1.0,
            scale_xyz: None,
            rotation_deg: 0.0,
            explode: false,
            layer: String::new(),
            command: String::new(),
            captured: Some(captured),
            preview: Rc::new(preview),
        })
    }

    /// Add or update a `BlockTool` in the active palette tab from a block definition in the active drawing.
    pub(in crate::app) fn add_block_to_tool_palette(&mut self, block_name: &str) -> bool {
        let i = self.active_tab;
        let Some(tool) = self.capture_block_tool(i, block_name) else {
            self.command_line.push_error(&crate::tr!(
                "tool-palettes",
                "tool-unavailable",
                name = block_name
            ));
            return false;
        };
        let palette_name = self.tool_ui.tool_palettes.active_tab().name.clone();
        let tool_name = tool.name.clone();
        let active = self.tool_ui.tool_palettes.active_tab_mut();
        let updated = if let Some(existing) = active
            .tools
            .iter_mut()
            .find(|t| t.name.eq_ignore_ascii_case(&tool_name))
        {
            existing.name = tool.name;
            existing.description = tool.description;
            existing.source = tool.source;
            existing.dynamic = tool.dynamic;
            existing.annotative = tool.annotative;
            existing.captured = tool.captured;
            existing.preview = tool.preview;
            true
        } else {
            active.tools.push(tool);
            false
        };
        if updated {
            self.command_line.push_info(&crate::tr!(
                "tool-palettes",
                "updated-tool",
                name = tool_name,
                palette = palette_name
            ));
        } else {
            self.command_line.push_info(&crate::tr!(
                "tool-palettes",
                "added-tool",
                name = tool_name,
                palette = palette_name
            ));
        }
        self.save_config();
        true
    }

    /// Add reusable block tool(s) from the selected `INSERT` entity/entities in the active drawing.
    ///
    /// Resolves evaluated anonymous dynamic block references (`*U…`) back to their
    /// canonical dynamic block definition (`dynamic_definition_for_insert`) and
    /// preserves the reference's uniform scale and rotation on the created tool.
    pub(in crate::app) fn add_selected_blocks_to_tool_palette(&mut self) -> usize {
        let i = self.active_tab;
        let handles = self.tabs[i].scene.selected_handles_in_order();
        let mut specs: Vec<(String, [f64; 3], f64)> = Vec::new();
        let mut commands: Vec<BlockTool> = Vec::new();
        let mut refused = 0;
        for h in handles {
            let Some(entity) = self.tabs[i].scene.session.document.get_entity(h) else {
                continue;
            };
            let EntityType::Insert(ins) = entity else {
                match object_tool(entity) {
                    Some(tool) => commands.push(tool),
                    None => refused += 1,
                }
                continue;
            };
            let canonical_name = self.tabs[i]
                .scene
                .session.document
                .dynamic_definition_for_insert(h)
                .and_then(|def_h| {
                    self.tabs[i]
                        .scene
                        .session.document
                        .block_records
                        .iter()
                        .find(|br| br.handle == def_h)
                        .map(|br| br.name.clone())
                })
                .unwrap_or_else(|| ins.block_name.clone());
            if canonical_name.starts_with('*') {
                continue;
            }
            let scale = [ins.x_scale(), ins.y_scale(), ins.z_scale()];
            let rotation_deg = ins.rotation.to_degrees();
            if scale.iter().any(|v| !v.is_finite() || v.abs() <= 1e-9) || !rotation_deg.is_finite()
            {
                continue;
            }
            if !specs
                .iter()
                .any(|(n, _, _)| n.eq_ignore_ascii_case(&canonical_name))
            {
                specs.push((canonical_name, scale, rotation_deg));
            }
        }
        if refused > 0 {
            self.command_line
                .push_error(&crate::tr!("tool-palettes", "no-object-tool", count = refused));
        }
        if specs.is_empty() && commands.is_empty() {
            if refused == 0 {
                self.command_line
                    .push_error(&crate::tr!("tool-palettes", "select-object-first"));
            }
            return 0;
        }
        let mut added = 0;
        let palette = self.tool_ui.tool_palettes.active_tab().name.clone();
        for tool in commands {
            self.command_line.push_info(&crate::tr!(
                "tool-palettes",
                "added-tool",
                name = tool.label.clone(),
                palette = palette.clone()
            ));
            self.tool_ui.tool_palettes.active_tab_mut().tools.push(tool);
            added += 1;
        }
        for (name, scale, rotation_deg) in specs {
            if self.add_block_to_tool_palette(&name) {
                if let Some(tool) = self
                    .tool_ui.tool_palettes
                    .active_tab_mut()
                    .tools
                    .iter_mut()
                    .find(|t| t.name.eq_ignore_ascii_case(&name))
                {
                    tool.scale = scale[0].abs();
                    tool.scale_xyz = Some(scale);
                    tool.rotation_deg = rotation_deg;
                }
                added += 1;
            }
        }
        if added > 0 {
            self.save_config();
        }
        added
    }

    /// Import a captured block tool's definition, dependencies, and dynamic `BlockGraph`
    /// into tab `i` if not already present (or when `redefine` is true).
    pub(in crate::app) fn ensure_tool_block_in_drawing(
        &mut self,
        i: usize,
        tool: &BlockTool,
        redefine: bool,
    ) -> bool {
        let already_exists = self.tabs[i]
            .scene
            .session.document
            .block_records
            .get(&tool.name)
            .is_some();
        if already_exists && !redefine {
            return true;
        }
        let Some(mut deps) = tool.captured.clone() else {
            return already_exists;
        };
        if deps.blocks.is_empty() {
            return already_exists;
        }
        ocs_session::clipboard::anonymous::free_names(
            &self.tabs[i].scene.session.document,
            &mut deps,
            &mut [],
        );
        self.merge_dependencies(i, &deps);
        let apps =
            crate::app::command_driver::clipboard::eed_app_map(&self.tabs[i].scene.session.document, &deps);
        let mut created = Vec::new();
        let mut redefined = None;
        for def in &deps.blocks {
            let scene = &mut self.tabs[i].scene;
            let mut entities = def.entities.clone();
            for entity in &mut entities {
                crate::app::command_driver::clipboard::remap_eed_apps(entity, &apps);
            }
            crate::app::command_driver::clipboard::adopt_definitions(
                &mut scene.session.document,
                &deps,
                &mut entities,
            );
            if redefine && def.name.eq_ignore_ascii_case(&tool.name) {
                if scene
                    .redefine_block_raw(&def.name, def.base_point, entities)
                    .is_err()
                {
                    return false;
                }
                redefined = Some(def);
            } else if scene.session.document.block_records.get(&def.name).is_none() {
                if entities.iter().any(|entity| matches!(entity, EntityType::Insert(reference)
                    if crate::scene::block_service::would_create_cycle(&scene.session.document, &def.name, &reference.block_name))) {
                    return false;
                }
                scene.define_block_raw(&def.name, def.base_point, entities);
                created.push(def);
            }
        }
        use crate::app::command_driver::clipboard::{
            block_record_map, import_block_def_fields, import_block_def_graph,
        };
        let document = &mut self.tabs[i].scene.session.document;
        let records = block_record_map(document, &deps.blocks);
        for def in created {
            import_block_def_graph(document, def, &records);
        }
        if let Some(def) = redefined {
            import_block_def_fields(document, def, &records);
        }
        if tool.annotative {
            if let Some(br_handle) = self.tabs[i]
                .scene
                .session.document
                .block_records
                .get(&tool.name)
                .map(|br| br.handle)
            {
                crate::scene::annotative::set_entity_annotative(
                    &mut self.tabs[i].scene.session.document,
                    br_handle,
                    true,
                );
            }
        }
        self.tabs[i].scene.populate_meshes_from_document();
        self.tabs[i].dirty = true;
        self.refresh_block_palette();
        true
    }

    /// Put back the drawing as it was before a tool's block was brought in.
    fn undo_tool_import(
        &mut self,
        i: usize,
        before_import: Option<document::Document>,
        before_dirty: bool,
    ) {
        if let Some(before) = before_import {
            self.tabs[i].scene.session.document = before;
            self.tabs[i].scene.populate_meshes_from_document();
            self.tabs[i].dirty = before_dirty;
        }
        self.drop_unchanged_pending_history(i);
    }

    /// Insert the tool at `tool_idx` from the active palette into the active drawing tab.
    pub(in crate::app) fn insert_from_tool_palette(
        &mut self,
        tool_idx: usize,
        drop_at: Option<glam::DVec3>,
    ) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].is_start {
            self.command_line
                .push_info(crate::t!("No drawing open — use New or Open first.").as_ref());
            return Task::none();
        }
        let Some(tool) = self.tool_ui.tool_palettes.active_tab().tools.get(tool_idx).cloned() else {
            return Task::none();
        };
        if !tool.command.is_empty() {
            self.begin_tool_layer(i, &tool.layer);
            let task = self.dispatch_command(&tool.command);
            self.note_tool_layer_start();
            return task;
        }

        if self.tool_block_refused(i, &tool) {
            return Task::none();
        }

        let needs_import = self.tabs[i]
            .scene
            .session.document
            .block_records
            .get(&tool.name)
            .is_none()
            || self.prefs.block_redefine_mode == 2;

        let before_import = needs_import.then(|| self.tabs[i].scene.session.document.clone());
        let before_dirty = self.tabs[i].dirty;
        if needs_import && tool.captured.is_some() {
            // Open an undo snapshot before importing the block definition so
            // that the imported definition, dynamic BlockGraph, and placed
            // INSERT reference are grouped into a single undo/redo step.
            self.push_undo_snapshot(i, "INSERT");
        }

        if !self.ensure_tool_block_in_drawing(i, &tool, self.prefs.block_redefine_mode == 2) {
            self.undo_tool_import(i, before_import, before_dirty);
            self.command_line.push_error(&crate::tr!(
                "tool-palettes",
                "tool-unavailable",
                name = tool.name
            ));
            return Task::none();
        }

        let Some(canonical_name) = self.tabs[i]
            .scene
            .session.document
            .block_records
            .get(&tool.name)
            .map(|br| br.name.clone())
        else {
            self.undo_tool_import(i, before_import, before_dirty);
            return Task::none();
        };

        if let Some(edit_handle) = self.tabs[i].scene.block_edit.block_edit_block {
            let container_name = self.tabs[i]
                .scene
                .session.document
                .block_records
                .iter()
                .find(|br| br.handle == edit_handle)
                .map(|br| br.name.clone());
            if let Some(container) = container_name {
                if crate::scene::block_service::would_create_cycle(
                    &self.tabs[i].scene.session.document,
                    &container,
                    &canonical_name,
                ) {
                    self.undo_tool_import(i, before_import, before_dirty);
                    self.command_line.push_error(
                        &crate::scene::block_service::circular_dependency_error(
                            &container,
                            &canonical_name,
                        ),
                    );
                    return Task::none();
                }
            }
        }

        let opts = self.tool_insert_options(&tool, drop_at.is_some());

        self.reset_command_start_state(i);
        self.begin_tool_layer(i, &tool.layer);
        let tab = &mut self.tabs[i];
        let wires = tab.scene.block_preview_wires(&canonical_name);
        let mut cmd = InsertBlockCommand::palette(canonical_name.clone(), wires, &opts);
        if let Some(record) = tab.scene.session.document.block_records.get(&canonical_name) {
            let doc = &tab.scene.session.document;
            cmd.set_insertion_points(
                crate::scene::render_graph::block_base_point(doc, &canonical_name),
                crate::scene::block_grips::insertion_points(doc, record.handle),
            );
        }
        if let Some(point) = drop_at {
            cmd.set_point(point);
        }
        let plane = if tab.editing_model_space() {
            tab.ucs_xform().working_plane()
        } else {
            crate::command::WorkingPlane::default()
        };
        cmd.set_working_plane(plane);
        let first = cmd.initial();
        let prompt = cmd.prompt();
        tab.active_cmd = Some(Box::new(cmd));
        self.tool_ui.tool_palettes.placing = Some(canonical_name);
        let task = match first {
            Some(result) => self.apply_cmd_result(result),
            None => {
                self.command_line.push_info(&prompt);
                Task::none()
            }
        };
        if self.tabs[i].active_cmd.is_none() {
            self.tool_ui.tool_palettes.placing = None;
            self.finish_pending_history(i);
        }
        self.note_tool_layer_start();
        self.refresh_tool_palettes();
        task
    }

    /// Refuse a tool whose block cannot be redefined, or would contain the block
    /// being edited. Checked before definitions or tables change.
    fn tool_block_refused(&mut self, i: usize, tool: &BlockTool) -> bool {
        // Refuse unsupported redefinition before changing definitions or tables.
        if self.prefs.block_redefine_mode == 2 {
            if let Some(record) = self.tabs[i].scene.session.document.block_records.get(&tool.name) {
                if tool.dynamic
                    || crate::scene::block_authoring::export_graph(
                        &self.tabs[i].scene.session.document,
                        record.handle,
                    )
                    .is_some()
                {
                    self.command_line
                        .push_error(&crate::tr!("tool-palettes", "redefine-dynamic"));
                    return true;
                }
            }
        }
        if let Some(container) = self.tabs[i].scene.block_edit.block_edit_block.and_then(|handle| {
            self.tabs[i]
                .scene
                .session.document
                .block_records
                .iter()
                .find(|r| r.handle == handle)
                .map(|r| r.name.clone())
        }) {
            let captured_cycle = tool.captured.as_ref().is_some_and(|deps| {
                deps.blocks
                    .iter()
                    .any(|def| def.name.eq_ignore_ascii_case(&container))
            });
            if captured_cycle
                || crate::scene::block_service::would_create_cycle(
                    &self.tabs[i].scene.session.document,
                    &container,
                    &tool.name,
                )
            {
                self.command_line.push_error(
                    &crate::scene::block_service::circular_dependency_error(&container, &tool.name),
                );
                return true;
            }
        }
        false
    }

    /// The insert options of a tool: what the palette asks for, else what the
    /// tool keeps. A tool dropped on the drawing asks for nothing.
    fn tool_insert_options(
        &self,
        tool: &BlockTool,
        dropped: bool,
    ) -> crate::modules::insert::insert_block::BlockInsertOptions {
        let mut opts = self.tool_ui.tool_palettes.options.clone();
        if dropped {
            opts.insertion_point = false;
            opts.scale = false;
            opts.rotation = false;
            opts.repeat = false;
        }
        if !opts.scale {
            let [x, y, z] = tool.scale_xyz.unwrap_or([tool.scale; 3]);
            opts.x = x;
            opts.y = y;
            opts.z = z;
            opts.uniform = x == y && y == z;
        }
        if !opts.rotation {
            opts.angle = tool.rotation_deg;
        }
        if tool.explode {
            opts.explode = true;
        }
        opts
    }

    /// Make the tool's `layer` current in tab `i` while its command runs
    /// (made when the drawing has none); the layer current before comes
    /// back when the command ends. An empty `layer` keeps the current one.
    fn begin_tool_layer(&mut self, i: usize, layer: &str) {
        if layer.is_empty() || self.tabs[i].active_layer.eq_ignore_ascii_case(layer) {
            return;
        }
        // An undo step of its own, as the ribbon's layer list makes.
        self.push_undo_snapshot(i, "CLAYER");
        if !self.ensure_layer(i, layer) {
            return;
        }
        let Some(name) = self.tabs[i].scene.session.document.layers.get(layer).map(|l| l.name.clone()) else {
            return;
        };
        let current = self.tabs[i].active_layer.clone();
        if current.eq_ignore_ascii_case(&name) || self.set_current_layer_name(i, &name).is_err() {
            return;
        }
        let tab = self.tabs[i].id;
        // A tool started while another one runs sets back the first layer.
        let layer = match self.tool_ui.tool_palettes.layer_restore.take() {
            Some(held) if held.tab == tab => held.layer,
            _ => current,
        };
        self.tool_ui.tool_palettes.layer_restore =
            Some(ToolLayerRestore { tab, layer, tool_layer: name, started: false, idle: 0 });
    }

    /// Note that a tool's command is running, so its layer stays current.
    fn note_tool_layer_start(&mut self) {
        let running = self.tabs.get(self.active_tab).is_some_and(|tab| tab.active_cmd.is_some());
        if let Some(held) = self.tool_ui.tool_palettes.layer_restore.as_mut() {
            held.started |= running;
        }
    }

    /// After each message: once a tool's command has ended (or never
    /// started), its drawing gets back the layer that was current before,
    /// unless another layer was made current meanwhile.
    pub(in crate::app) fn settle_tool_palette_layer(&mut self) {
        let Some(held) = self.tool_ui.tool_palettes.layer_restore.as_mut() else {
            return;
        };
        let Some(i) = self.tabs.iter().position(|tab| tab.id == held.tab) else {
            self.tool_ui.tool_palettes.layer_restore = None;
            return;
        };
        if self.tabs[i].active_cmd.is_some() {
            held.started = true;
            return;
        }
        // A command started by a later message gets a few messages' grace.
        if !held.started && held.idle < 3 {
            held.idle += 1;
            return;
        }
        let Some(held) = self.tool_ui.tool_palettes.layer_restore.take() else {
            return;
        };
        if self.tabs[i].active_layer.eq_ignore_ascii_case(&held.tool_layer)
            && self.tabs[i].scene.session.document.layers.get(&held.layer).is_some()
        {
            self.push_undo_snapshot(i, "CLAYER");
            let _ = self.set_current_layer_name(i, &held.layer);
            self.finish_pending_history(i);
        }
    }

    pub(in crate::app) fn on_tool_palettes(&mut self, msg: ToolPalettesMsg) -> Task<Message> {
        use crate::ui::window::tool_palettes::ToolPalettesEffect as Effect;
        match self.tool_ui.tool_palettes.update(msg) {
            Effect::None => Task::none(),
            Effect::Save => {
                self.save_config();
                Task::none()
            }
            Effect::AddDrawingBlock(name) => {
                self.add_block_to_tool_palette(&name);
                Task::none()
            }
            Effect::AddFromSelection => {
                self.add_selected_blocks_to_tool_palette();
                Task::none()
            }
            Effect::Insert(idx, point) => self.insert_from_tool_palette(idx, point),
        }
    }
}

/// Build preview wires from a captured `ClipboardDeps` snapshot when the block
/// is not yet loaded in the active drawing tab.
fn preview_wires_from_captured(
    block_name: &str,
    deps: &ClipboardDeps,
) -> Option<Vec<crate::scene::WireModel>> {
    let mut doc = document::Document::new();
    for def in &deps.blocks {
        crate::app::command_driver::clipboard::define_block_raw_doc(
            &mut doc,
            &def.name,
            def.base_point,
            &def.entities,
        );
    }
    let records = crate::app::command_driver::clipboard::block_record_map(&doc, &deps.blocks);
    for def in &deps.blocks {
        crate::app::command_driver::clipboard::import_block_def_graph(&mut doc, def, &records);
    }
    doc.block_records.get(block_name)?;
    let mut scene = crate::scene::Scene::new();
    scene.session.document = doc;
    Some(scene.block_preview_wires(block_name))
}

/// A tool that runs the command which draws `entity`, with its preview;
/// `None` for objects no command draws.
fn object_tool(entity: &EntityType) -> Option<BlockTool> {
    use document::entities::Dimension;
    let command = match entity {
        EntityType::Point(_) => "POINT",
        EntityType::Line(_) => "LINE",
        EntityType::Circle(_) => "CIRCLE",
        EntityType::Arc(_) => "ARC",
        EntityType::Ellipse(_) => "ELLIPSE",
        EntityType::LwPolyline(_) | EntityType::Polyline2D(_) | EntityType::Polyline(_) => "PLINE",
        EntityType::Polyline3D(_) => "3DPOLY",
        EntityType::Spline(_) => "SPLINE",
        EntityType::Helix(_) => "HELIX",
        EntityType::Text(_) => "TEXT",
        EntityType::MText(_) => "MTEXT",
        EntityType::Hatch(_) => "HATCH",
        EntityType::Solid(_) => "SOLID",
        EntityType::Ray(_) => "RAY",
        EntityType::XLine(_) => "XLINE",
        EntityType::Leader(_) => "LEADER",
        EntityType::MultiLeader(_) => "MLEADER",
        EntityType::MLine(_) => "MLINE",
        EntityType::Table(_) => "TABLE",
        EntityType::Tolerance(_) => "TOLERANCE",
        EntityType::Wipeout(_) => "WIPEOUT",
        EntityType::Region(_) => "REGION",
        EntityType::Dimension(dimension) => match dimension.as_ref() {
            Dimension::Aligned(_) => "DIMALIGNED",
            Dimension::Linear(_) => "DIMLINEAR",
            Dimension::Radius(_) => "DIMRADIUS",
            Dimension::Diameter(_) => "DIMDIAMETER",
            Dimension::Angular2Ln(_) | Dimension::Angular3Pt(_) => "DIMANGULAR",
            Dimension::Ordinate(_) => "DIMORDINATE",
            Dimension::Arc(_) => "DIMARC",
            Dimension::LargeRadial(_) => "DIMJOGGED",
        },
        _ => return None,
    };
    // ponytail: the thumbnail is drawn from the object once and not saved;
    // after a restart a command tool shows none. Keep the object with the
    // tool if that matters.
    let mut doc = document::Document::new();
    crate::app::command_driver::clipboard::define_block_raw_doc(
        &mut doc,
        "TOOL",
        Vector3::ZERO,
        std::slice::from_ref(entity),
    );
    let mut scene = crate::scene::Scene::new();
    scene.session.document = doc;
    let preview = BlockPreview::default();
    preview.fill(scene.block_preview_wires("TOOL"));
    Some(BlockTool {
        name: command.to_string(),
        label: command.to_string(),
        command: command.to_string(),
        preview: Rc::new(preview),
        ..BlockTool::default()
    })
}
