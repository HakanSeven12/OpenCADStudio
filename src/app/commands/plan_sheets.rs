//! PLANSHEETS carried out: each part of the plan becomes a layout
//! `<set> 01`, `<set> 02` .. with one locked viewport, all as one undo step.
//! The settings are kept on those viewports, so Change can lay the set out
//! again: it moves the viewports it made and touches nothing else on a sheet.

use std::collections::{BTreeMap, HashSet};

use document::entities::Insert;
use document::objects::ObjectType;
use document::xdata::XDataValue;
use document::{Document, EntityType, Handle};
use glam::DVec2;
use iced::Task;
use ocs_session::view_templates as templates;

use crate::app::{Message, OpenCADStudio};
use crate::command::CadCommand;
use crate::modules::layout::plan_sheets::{
    layout_name, Drawing, Grid, Margins, Paper, PlanSheetsCommand, Request, Settings, TitleBlock,
    ViewTemplate, LABEL_HEIGHT, NAME,
};
use crate::scene::plan_sheets::{KeyPlan, SheetMatchLine, SheetView};
use crate::scene::Scene;

/// The XDATA application that marks the viewports of a set, and the match
/// lines, labels and key plans drawn for it.
const APP: &str = "OCS_PLANSHEETS";

/// A sheet that a run made or changed.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Sheet {
    number: usize,
    layout: String,
    viewport: Handle,
}

/// What a run did.
#[derive(Debug)]
pub(super) struct Written {
    /// What to say on the command line.
    lines: Vec<String>,
    /// The new sheets, and those the set had before.
    sheets: Vec<Sheet>,
    kept: Vec<Sheet>,
}

/// A viewport of a set, as its XDATA says.
struct Marked {
    set: String,
    number: usize,
    settings: Settings,
}

fn marks(set: &str, number: usize, s: &Settings) -> Vec<XDataValue> {
    let [left, right, top, bottom] = s.margins.sides();
    let mut values = vec![
        XDataValue::String(set.to_string()),
        XDataValue::String(s.scale.clone()),
    ];
    if let Some(TitleBlock { plugin, id }) = &s.title_block {
        values.extend([plugin, id].map(|text| XDataValue::String(text.clone())));
    }
    values.extend(
        [
            number as f64,
            s.centre.x,
            s.centre.y,
            s.size.x,
            s.size.y,
            s.twist,
            s.paper.x,
            s.paper.y,
            left,
            s.overlap,
            s.factor,
            right,
            top,
            bottom,
        ]
        .map(XDataValue::Real),
    );
    values
}

fn marked(entity: &EntityType) -> Option<Marked> {
    let EntityType::Viewport(_) = entity else {
        return None;
    };
    let record = entity
        .common()
        .extended_data
        .records()
        .iter()
        .find(|record| record.application_name == APP)?;
    let mut strings = Vec::new();
    let mut reals = Vec::new();
    for value in &record.values {
        match value {
            XDataValue::String(text) => strings.push(text.clone()),
            XDataValue::Real(real) => reals.push(*real),
            _ => {}
        }
    }
    // The title block is there only when the set has one.
    let title_block = match strings.len() {
        4 => strings.pop().zip(strings.pop()),
        _ => None,
    }
    .map(|(id, plugin)| TitleBlock { plugin, id });
    let [set, scale] = <[String; 2]>::try_from(strings).ok()?;
    // A set of before had one margin for all sides.
    if let [_, _, _, _, _, _, _, _, margin, _, _] = reals[..] {
        reals.extend([margin; 3]);
    }
    let [number, cx, cy, w, h, twist, pw, ph, left, overlap, factor, right, top, bottom] =
        <[f64; 14]>::try_from(reals).ok()?;
    Some(Marked {
        set,
        number: number as usize,
        settings: Settings {
            centre: DVec2::new(cx, cy),
            size: DVec2::new(w, h),
            twist,
            paper: DVec2::new(pw, ph),
            margins: Margins::from([left, right, top, bottom]),
            overlap,
            scale,
            factor,
            view_template: None,
            title_block,
        },
    })
}

/// What the command drew for `set` on the layouts of `blocks`, without the
/// viewports. A copy on another layout is the user's.
fn drawn_for(doc: &Document, set: &str, blocks: &HashSet<Handle>) -> Vec<Handle> {
    doc.entities()
        .filter(|entity| {
            let common = entity.common();
            blocks.contains(&common.owner_handle)
                && !matches!(entity, EntityType::Viewport(_))
                && common.extended_data.records().iter().any(|record| {
                    record.application_name == APP
                        && matches!(record.values.first(), Some(XDataValue::String(of)) if of.eq_ignore_ascii_case(set))
                })
        })
        .map(|entity| entity.common().handle)
        .collect()
}

/// The mark of a key plan of `set`: where the command put it.
fn key_marks(set: &str, insert: &Insert) -> Vec<XDataValue> {
    vec![
        XDataValue::String(set.to_string()),
        XDataValue::Real(insert.insert_point.x),
        XDataValue::Real(insert.insert_point.y),
        XDataValue::Real(insert.x_scale()),
    ]
}

/// Whether the user moved, scaled or turned the key plan `insert`.
fn key_moved(insert: &Insert) -> bool {
    let records = insert.common.extended_data.records();
    let Some(record) = records.iter().find(|r| r.application_name == APP) else {
        return true;
    };
    let now = [
        insert.insert_point.x,
        insert.insert_point.y,
        insert.x_scale(),
    ];
    let put = record.values.iter().filter_map(|value| match value {
        XDataValue::Real(real) => Some(*real),
        _ => None,
    });
    insert.rotation.abs() > 1e-9 || !put.zip(now).all(|(put, now)| (put - now).abs() < 1e-6)
}

/// The layouts by block record.
fn layouts(doc: &Document) -> BTreeMap<Handle, String> {
    doc.objects
        .values()
        .filter_map(|object| match object {
            ObjectType::Layout(layout) if layout.name != "Model" => {
                Some((layout.block_record, layout.name.clone()))
            }
            _ => None,
        })
        .collect()
}

/// The sets in the drawing with their settings, by name.
fn sets(doc: &Document) -> Vec<(String, Settings)> {
    let layouts = layouts(doc);
    let mut found: BTreeMap<String, (Handle, Marked)> = BTreeMap::new();
    for entity in doc.entities() {
        let common = entity.common();
        if !layouts.contains_key(&common.owner_handle) {
            continue;
        }
        let Some(mut mark) = marked(entity) else {
            continue;
        };
        mark.settings.view_template =
            templates::link_of(doc, common.handle).map(|link| link.template);
        let key = mark.set.to_lowercase();
        // The oldest viewport speaks for the set: a copy can be out of date.
        if found
            .get(&key)
            .is_none_or(|(handle, _)| common.handle < *handle)
        {
            found.insert(key, (common.handle, mark));
        }
    }
    found
        .into_values()
        .map(|(_, mark)| (mark.set, mark.settings))
        .collect()
}

/// The sheets of `set` by number: the viewport and the block of its layout.
/// The user can rename a layout or copy a sheet, so the mark tells a sheet,
/// not its name, and the first viewport with a number has it.
fn sheets_of(doc: &Document, set: &str) -> BTreeMap<usize, (Handle, Handle)> {
    let layouts = layouts(doc);
    let mut found: BTreeMap<usize, (Handle, Handle)> = BTreeMap::new();
    for entity in doc.entities() {
        let common = entity.common();
        if !layouts.contains_key(&common.owner_handle) {
            continue;
        }
        let Some(mark) = marked(entity).filter(|mark| mark.set.eq_ignore_ascii_case(set)) else {
            continue;
        };
        let this = (common.handle, common.owner_handle);
        found
            .entry(mark.number)
            .and_modify(|first| *first = this.min(*first))
            .or_insert(this);
    }
    found
}

/// Every sheet's layout: the one it has, or the name of a new one.
fn sheet_names(
    set: &str,
    last: usize,
    before: &BTreeMap<usize, (Handle, Handle)>,
    present: &BTreeMap<Handle, String>,
) -> Result<Vec<String>, String> {
    let mut names = Vec::with_capacity(last);
    for number in 1..=last {
        if let Some(name) = before
            .get(&number)
            .and_then(|(_, block)| present.get(block))
        {
            names.push(name.clone());
            continue;
        }
        let name = layout_name(set, number, last);
        if present
            .values()
            .any(|there| there.eq_ignore_ascii_case(&name))
        {
            return Err(crate::tf!(
                "PLANSHEETS: layout \"{}\" is in the drawing already. Rename it, or use another name for the set.",
                name
            )
            .into_owned());
        }
        names.push(name);
    }
    Ok(names)
}

/// The sheets the set no longer takes: a layout with nothing else on it
/// goes, one with objects of the user's stays without our viewport. Returns
/// the names of those that stay.
fn drop_sheets(
    scene: &mut Scene,
    gone: &BTreeMap<usize, (Handle, Handle)>,
    present: &BTreeMap<Handle, String>,
) -> Vec<String> {
    let ours: Vec<Handle> = gone.values().map(|(viewport, _)| *viewport).collect();
    scene.erase_entities(&ours);
    let filled: HashSet<String> = scene.layouts_with_content();
    let mut kept = Vec::new();
    for (_, block) in gone.values() {
        let Some(name) = present.get(block) else {
            continue;
        };
        if filled.contains(name) {
            kept.push(name.clone());
        } else {
            scene.delete_layout(name);
        }
    }
    kept
}

/// Draws the match lines of every sheet, each with the sheet beyond it.
fn draw_match_lines(scene: &mut Scene, request: &Request, grid: &Grid, names: &[String]) {
    let label = crate::tf!("Continued on {}", r"%<\_FldIdx 0>%");
    for (index, name) in names.iter().enumerate() {
        for line in request.settings.match_lines(grid, index) {
            let other = &names[line.other];
            let line = SheetMatchLine {
                ends: line.ends,
                label: line.label,
                label_height: LABEL_HEIGHT,
                upright: line.upright,
            };
            for handle in scene.draw_match_line(name, &line, &label, other) {
                crate::entities::dispatch::set_entity_xdata(
                    &mut scene.session.document,
                    handle,
                    APP,
                    Some(vec![XDataValue::String(request.set.clone())]),
                );
            }
        }
    }
}

/// Places the key plan of each sheet; `present` are the ones the sheets have,
/// with whether the user moved them.
fn place_key_plans(
    scene: &mut Scene,
    set: &str,
    key: &KeyPlan,
    names: &[String],
    present: &[Option<(Handle, bool)>],
) {
    let blocks = scene.define_key_plan(key, names);
    for ((name, block), present) in names.iter().zip(&blocks).zip(present) {
        let Some((handle, placed)) = scene.place_key_plan(
            name,
            block,
            key.corner,
            present.map(|(handle, _)| handle),
            present.is_some_and(|(_, moved)| moved),
        ) else {
            continue;
        };
        let document = &mut scene.session.document;
        let Some(EntityType::Insert(insert)) = document.get_entity(handle) else {
            continue;
        };
        // One the user moved keeps its mark, so it stays moved.
        if placed {
            let marks = key_marks(set, insert);
            crate::entities::dispatch::set_entity_xdata(document, handle, APP, Some(marks));
        }
    }
}

impl OpenCADStudio {
    /// Makes the sheets of `request` in drawing `i`.
    pub(in crate::app) fn plan_sheets_make(&mut self, i: usize, request: &Request) {
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
        match self.plan_sheets_write(i, request) {
            Ok(written) => self.plan_sheets_finish(i, request, written),
            Err(error) => self.command_line.push_error(&error),
        }
    }

    /// Tells what was `written` for `request`, and lets the plugin of the
    /// title block draw it on the sheets.
    pub(super) fn plan_sheets_finish(&mut self, i: usize, request: &Request, written: Written) {
        for line in &written.lines {
            self.command_line.push_info(line);
        }
        let Some(TitleBlock { plugin, id }) = &request.settings.title_block else {
            return;
        };
        let list = |sheets: &[Sheet]| -> Vec<serde_json::Value> {
            let one = |sheet: &Sheet| {
                serde_json::json!({
                    "number": sheet.number,
                    "layout": sheet.layout,
                    "viewport": format!("{:X}", sheet.viewport.value()),
                })
            };
            sheets.iter().map(one).collect()
        };
        let made = serde_json::json!({
            "id": id,
            "set": request.set,
            "sheets": list(&written.sheets),
            "kept": list(&written.kept),
        });
        #[cfg(not(target_arch = "wasm32"))]
        let answer = self.plugin_sheets_made(i, plugin, &made);
        // The web build runs no plugins.
        #[cfg(target_arch = "wasm32")]
        let answer: Result<(), String> = {
            let _ = (i, made);
            Err(crate::t!("the plugin is not loaded").into_owned())
        };
        if let Err(error) = answer {
            self.command_line.push_error(
                crate::tf!(
                    "PLANSHEETS: the sheets are made, but the plugin \"{}\" could not add the title blocks: {}",
                    plugin,
                    error
                )
                .as_ref(),
            );
        }
    }

    pub(super) fn plan_sheets_write(
        &mut self,
        i: usize,
        request: &Request,
    ) -> Result<Written, String> {
        let settings = &request.settings;
        let grid = settings.grid().map_err(|error| error.message())?;
        let last = grid.centres.len();
        let doc = &self.tabs[i].scene.session.document;
        let present = layouts(doc);
        let mut before = if request.change {
            sheets_of(doc, &request.set)
        } else {
            BTreeMap::new()
        };
        // A viewport the user gave another view template keeps it while that
        // of the set stays the same.
        let template = settings.view_template;
        let new_template = !request.change
            || sets(doc)
                .iter()
                .find(|(set, _)| set.eq_ignore_ascii_case(&request.set))
                .is_none_or(|(_, old)| old.view_template != template);
        let blocks: HashSet<Handle> = before.values().map(|(_, block)| *block).collect();
        let mut old = drawn_for(doc, &request.set, &blocks);
        let gone = before.split_off(&(last + 1));
        let names = sheet_names(&request.set, last, &before, &present)?;
        let key = settings.key_plan(&grid, &names);
        // The key plan of each sheet by its block, with whether the user moved
        // it. The first one is ours: a copy on the same sheet goes.
        let mut keys: BTreeMap<Handle, (Handle, bool)> = BTreeMap::new();
        let mut old_keys = Vec::new();
        old.sort_unstable();
        old.retain(|handle| {
            let Some(EntityType::Insert(insert)) = doc.get_entity(*handle) else {
                return true;
            };
            old_keys.push(*handle);
            let block = insert.common.owner_handle;
            let stays = key.is_some()
                && !keys.contains_key(&block)
                && before.values().any(|(_, sheet)| *sheet == block);
            if stays {
                keys.insert(block, (*handle, key_moved(insert)));
            }
            !stays
        });
        self.push_undo_snapshot(i, NAME);
        let scene = &mut self.tabs[i].scene;
        let old_blocks = scene.key_plan_blocks(&old_keys);
        // Also on a locked layer: the old ones are wrong now.
        for handle in &old {
            scene.session.document.remove_text_field(*handle);
        }
        scene.erase_constraint_owned(&old);
        let mut follow = Vec::new();
        let (mut new_sheets, mut kept_sheets) = (Vec::new(), Vec::new());
        for (index, name) in names.iter().enumerate() {
            let number = index + 1;
            let viewport = before.get(&number).map(|(viewport, _)| *viewport);
            if viewport.is_none() {
                scene
                    .add_layout(name)
                    .map_err(|error| format!("{NAME}: {name}: {error}"))?;
            }
            scene.set_sheet_page(name, settings.paper, viewport.is_none());
            let view = SheetView {
                middle: settings.margins.middle(settings.paper),
                size: grid.view,
                target: grid.centres[index],
                twist: settings.twist,
                factor: settings.factor,
                scale: &settings.scale,
            };
            if let Some(handle) = scene.place_sheet_viewport(name, viewport, &view) {
                crate::entities::dispatch::set_entity_xdata(
                    &mut scene.session.document,
                    handle,
                    APP,
                    Some(marks(&request.set, number, settings)),
                );
                let sheet = Sheet {
                    number,
                    layout: name.clone(),
                    viewport: handle,
                };
                if viewport.is_some() {
                    kept_sheets.push(sheet);
                } else {
                    new_sheets.push(sheet);
                }
                if new_template || viewport.is_none() {
                    follow.push((name, handle, view));
                }
            }
        }
        if let Some(id) = template {
            let viewports: Vec<Handle> = follow.iter().map(|(_, handle, _)| *handle).collect();
            scene.link_view_template(&viewports, id);
            // The sheets fit together at the scale of the set only, so it goes
            // before one of the template.
            for (name, handle, view) in &follow {
                scene.place_sheet_viewport(name, Some(*handle), view);
            }
        } else {
            for (_, handle, _) in &follow {
                templates::unlink(&mut scene.session.document, *handle);
            }
        }
        if last > 1 {
            scene.ensure_match_line_layers();
        }
        draw_match_lines(scene, request, &grid, &names);
        if let Some(key) = &key {
            let present: Vec<Option<(Handle, bool)>> = (1..=last)
                .map(|number| before.get(&number).and_then(|(_, sheet)| keys.get(sheet)).copied())
                .collect();
            place_key_plans(scene, &request.set, key, &names, &present);
        }
        scene.drop_key_plan_blocks(&old_blocks);
        let kept = drop_sheets(scene, &gone, &present);
        scene.epochs.camera_generation += 1;
        scene.bump_geometry();
        self.sync_layer_panel(i);
        self.tabs[i].dirty = true;
        self.refresh_properties();
        let mut lines = vec![crate::tf!(
            "PLANSHEETS: \"{}\": sheets: {}, layouts {} to {}.",
            request.set,
            last,
            names[0],
            names[last - 1]
        )
        .into_owned()];
        if !kept.is_empty() {
            lines.push(
                crate::tf!(
                    "PLANSHEETS: no longer in the set, kept because other objects are on it: {}.",
                    kept.join(", ")
                )
                .into_owned(),
            );
        }
        Ok(Written {
            lines,
            sheets: new_sheets,
            kept: kept_sheets,
        })
    }
}

/// Whether drawing `i` shows model space, where the plan area is picked.
pub(super) fn in_model_space(app: &mut OpenCADStudio, i: usize) -> bool {
    let model = app.tabs[i].scene.session.current_layout == "Model";
    if !model {
        app.command_line
            .push_error(crate::t!("PLANSHEETS: switch to model space first.").as_ref());
    }
    model
}

/// What the prompts and the window need of the drawing.
pub(super) fn drawing(scene: &Scene) -> Drawing {
    let document = &scene.session.document;
    Drawing {
        sets: sets(document),
        pages: scene
            .layout_names()
            .into_iter()
            .filter(|name| name != "Model")
            .filter_map(|name| {
                let page = Paper::new(scene.layout_page_mm(&name)?, scene.layout_page_units(&name));
                Some((name, page))
            })
            .collect(),
        scales: scene.mview_scales(),
        sheet_unit: scene.default_scale_unit_factor(),
        inches: scene.session.prefers_imperial_scales() == Some(true),
        twist: super::view::plan_twist(scene),
        view_templates: templates::templates(document)
            .into_iter()
            .map(|template| ViewTemplate {
                id: template.id,
                name: template.name,
                scale: template.scale,
            })
            .collect(),
    }
}

fn start_plan_sheets(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    if !in_model_space(app, i) {
        return Some(Task::none());
    }
    let command = PlanSheetsCommand::new(drawing(&app.tabs[i].scene));
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["-PLANSHEETS"],
    start_plan_sheets
));

#[cfg(test)]
#[path = "plan_sheets_tests.rs"]
mod tests;
