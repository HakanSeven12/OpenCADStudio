//! PARTSLIST, AUTOBALLOON and PARTSLISTEDIT: the parts of the assemblies a
//! layout viewport shows, numbered: a table with each part's item number,
//! name and quantity, and a balloon with the item number pointing at each
//! part seen (`scene::parts`). Both carry their viewport in XDATA, and
//! running a command again on it brings what it placed up to date. The
//! order, numbers and names set in the window, and the parts left out, are
//! kept in a record of the viewport's dictionary.

use document::entities::table::CellStylePropertyFlags;
use document::objects::{Dictionary, ObjectType, XRecord, XRecordEntry, XRecordValue};
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{Document, EntityType, Handle};
use glam::DVec2;
use iced::Task;

use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::modules::annotate::parts_cmd::PartsCommand;
use crate::scene::parts::{place_balloons as places_for, BalloonRoom, Ink, ViewportParts};
use crate::ui::window::parts_list::{PartsListMsg, Row, State};

/// The application the marks are kept under.
const APP: &str = "OCS_PARTS_LIST";
const TABLE: &str = "TABLE";
const BALLOON: &str = "BALLOON";

const EDIT: &str = "PARTSLISTEDIT";
const NAMES: [&str; 3] = ["PARTSLIST", "AUTOBALLOON", EDIT];

pub(crate) struct PartsListDialog {
    pub(crate) state: State,
    tab: u64,
    viewport: Handle,
}

fn mark(kind: &str, viewport: Handle) -> ExtendedDataRecord {
    let mut record = ExtendedDataRecord::new(APP);
    record.add_value(XDataValue::String(kind.to_string()));
    record.add_value(XDataValue::Handle(viewport));
    record
}

/// The objects of `kind` made for `viewport`.
fn marked(app: &OpenCADStudio, i: usize, kind: &str, viewport: Handle) -> Vec<Handle> {
    let wanted = mark(kind, viewport).values;
    let doc = &app.tabs[i].scene.session.document;
    doc.entities()
        .filter(|entity| {
            matches!(entity, EntityType::Table(_) | EntityType::MultiLeader(_))
                && entity.common().extended_data.get_record(APP).is_some_and(|record| record.values.starts_with(&wanted))
        })
        .map(|entity| entity.common().handle)
        .collect()
}

/// The part a balloon points at.
fn balloon_part(entity: &EntityType) -> Option<Handle> {
    match entity.common().extended_data.get_record(APP)?.values.get(2)? {
        XDataValue::Handle(block) => Some(*block),
        _ => None,
    }
}

/// The viewport that the parts table or balloon `handle` was made for, if it
/// is still on the layout.
pub(crate) fn listed_viewport(scene: &crate::scene::Scene, handle: Handle) -> Option<Handle> {
    let entity = scene.session.document.get_entity(handle)?;
    if !matches!(entity, EntityType::Table(_) | EntityType::MultiLeader(_)) {
        return None;
    }
    let XDataValue::Handle(viewport) = entity.common().extended_data.get_record(APP)?.values.get(1)? else {
        return None;
    };
    scene.layout_viewport_handles().contains(viewport).then_some(*viewport)
}

/// The record of the viewport's own dictionary with what was set, if any.
fn edits_record(doc: &Document, viewport: Handle) -> Option<Handle> {
    let dictionary = doc.extension_dictionary_handle(viewport)?;
    match doc.objects.get(&dictionary)? {
        ObjectType::Dictionary(dictionary) => dictionary.get(APP),
        _ => None,
    }
}

/// What was set in the window for the viewport's parts, in the list's order.
fn read_edits(app: &OpenCADStudio, i: usize, viewport: Handle) -> Vec<Row> {
    let doc = &app.tabs[i].scene.session.document;
    let Some(ObjectType::XRecord(record)) = edits_record(doc, viewport).and_then(|h| doc.objects.get(&h)) else {
        return Vec::new();
    };
    let values: Vec<&XRecordValue> = record.entries.iter().map(|entry| &entry.value).collect();
    values
        .chunks_exact(4)
        .filter_map(|row| match row {
            [XRecordValue::Handle(block), XRecordValue::Int16(shown), XRecordValue::String(item), XRecordValue::String(name)] => {
                Some(Row {
                    block: *block,
                    block_name: String::new(),
                    item: item.clone(),
                    name: name.clone(),
                    quantity: 0,
                    shown: *shown != 0,
                })
            }
            _ => None,
        })
        .collect()
}

/// Keeps `rows` with the viewport: in a record of its own dictionary, as
/// extended data holds 32 KB at most and a large assembly has more.
fn write_edits(app: &mut OpenCADStudio, i: usize, viewport: Handle, rows: &[Row]) {
    let doc = &mut app.tabs[i].scene.session.document;
    let known = edits_record(doc, viewport);
    if rows.is_empty() {
        let dictionary = doc.extension_dictionary_handle(viewport);
        if let (Some(record), Some(dictionary)) = (known, dictionary) {
            doc.objects.remove(&record);
            if let Some(ObjectType::Dictionary(dictionary)) = doc.objects.get_mut(&dictionary) {
                dictionary.entries.retain(|(name, _)| name != APP);
            }
        }
        return;
    }
    let dictionary = doc.extension_dictionary_handle(viewport).unwrap_or_else(|| {
        let handle = doc.allocate_handle();
        let mut dictionary = Dictionary::new();
        dictionary.handle = handle;
        dictionary.owner = viewport;
        dictionary.hard_owner = true;
        doc.objects.insert(handle, ObjectType::Dictionary(dictionary));
        if let Some(entity) = doc.get_entity_mut(viewport) {
            entity.common_mut().xdictionary_handle = Some(handle);
        }
        handle
    });
    let mut record = XRecord::named(APP);
    record.handle = known.unwrap_or_else(|| doc.allocate_handle());
    record.owner = dictionary;
    record.entries = rows
        .iter()
        .flat_map(|row| {
            [
                XRecordEntry::new(330, XRecordValue::Handle(row.block)),
                XRecordEntry::new(70, XRecordValue::Int16(i16::from(row.shown))),
                XRecordEntry::new(1, XRecordValue::String(row.item.clone())),
                XRecordEntry::new(1, XRecordValue::String(row.name.clone())),
            ]
        })
        .collect();
    record.synchronize_object_references();
    let handle = record.handle;
    doc.objects.insert(handle, ObjectType::XRecord(record));
    if let Some(ObjectType::Dictionary(dictionary)) = doc.objects.get_mut(&dictionary) {
        if known.is_none() {
            dictionary.add_entry(APP, handle);
        }
    }
}

/// The parts as found: in the assembly's order, numbered from 1.
fn plain_rows(found: &ViewportParts) -> Vec<Row> {
    found
        .parts
        .iter()
        .enumerate()
        .map(|(k, part)| Row {
            block: part.block,
            block_name: part.name.clone(),
            item: (k + 1).to_string(),
            name: String::new(),
            quantity: part.quantity,
            shown: true,
        })
        .collect()
}

/// The parts with what was set for them. Parts new since then follow, with
/// the numbers after the highest.
fn edited_rows(plain: Vec<Row>, edits: Vec<Row>) -> Vec<Row> {
    if edits.is_empty() {
        return plain;
    }
    let mut next = edits.iter().filter_map(|row| row.item.trim().parse::<u64>().ok()).max().unwrap_or(0);
    let mut plain: Vec<Option<Row>> = plain.into_iter().map(Some).collect();
    let mut rows = Vec::with_capacity(plain.len());
    for edit in edits {
        let part = plain.iter_mut().find(|row| row.as_ref().is_some_and(|row| row.block == edit.block));
        if let Some(part) = part.and_then(Option::take) {
            rows.push(Row { block_name: part.block_name, quantity: part.quantity, ..edit });
        }
    }
    for part in plain.into_iter().flatten() {
        next += 1;
        rows.push(Row { item: next.to_string(), ..part });
    }
    rows
}

fn shown_name(row: &Row) -> &str {
    let name = row.name.trim();
    if name.is_empty() { &row.block_name } else { name }
}

/// The viewport the command works on without asking: a selected one, or the
/// layout's only one. `Err` when the layout can have none.
fn known_viewport(app: &mut OpenCADStudio, i: usize, name: &str) -> Result<Option<Handle>, ()> {
    let session = &app.tabs[i].scene.session;
    if session.current_layout == "Model" || session.active_viewport.is_some() {
        let message = crate::tf!("{name}: switch to the paper space of a layout first.");
        app.command_line.push_error(&message);
        return Err(());
    }
    let viewports = app.tabs[i].scene.layout_viewport_handles();
    let scene = &app.tabs[i].scene;
    let selected: Vec<Handle> = scene
        .selected_handles_in_order()
        .into_iter()
        .map(|handle| listed_viewport(scene, handle).unwrap_or(handle))
        .collect();
    Ok(match (selected.iter().find(|h| viewports.contains(h)), viewports.as_slice()) {
        (Some(chosen), _) => Some(*chosen),
        (None, [only]) => Some(*only),
        (None, []) => {
            let message = crate::tf!("{name}: the layout has no viewport.");
            app.command_line.push_error(&message);
            return Err(());
        }
        _ => None,
    })
}

/// The viewport's parts, or a message when it shows none.
fn parts_of(app: &mut OpenCADStudio, i: usize, name: &str, viewport: Handle) -> Option<ViewportParts> {
    app.tabs[i].scene.finish_pending_meshes();
    let found = app.tabs[i].scene.viewport_parts(viewport);
    if found.parts.is_empty() {
        let message = crate::tf!("{name}: the viewport shows no part. A part is a block holding a solid, a surface or a mesh.");
        app.command_line.push_error(&message);
        return None;
    }
    Some(found)
}

fn place_table(app: &mut OpenCADStudio, i: usize, viewport: Handle, point: [f64; 3], old: &[Handle]) {
    let Some(found) = parts_of(app, i, "PARTSLIST", viewport) else {
        return;
    };
    let rows = edited_rows(plain_rows(&found), read_edits(app, i, viewport));
    app.push_undo_snapshot(i, "PARTSLIST");
    write_table(app, i, viewport, &rows, point, old);
}

/// Puts the table of `rows` at `point`, in the place of the tables `old`.
fn write_table(app: &mut OpenCADStudio, i: usize, viewport: Handle, rows: &[Row], point: [f64; 3], old: &[Handle]) {
    let rows: Vec<&Row> = rows.iter().filter(|row| row.shown).collect();
    let doc = &app.tabs[i].scene.session.document;
    let longest = rows.iter().map(|row| shown_name(row).chars().count()).max().unwrap_or(0);
    let mut table = crate::app::annotation_data::styled_grid_table(
        doc,
        point,
        rows.len(),
        &[1.08, (longest as f64 * 0.15 + 0.36).clamp(2.16, 9.0), 1.44],
    );
    // No larger than the balloons' numbers.
    let styled = crate::entities::table::data_text_height(&table, doc);
    let height = styled.min(super::dim::symbol_text(app, i).0);
    let k = height / styled;
    for column in &mut table.columns {
        column.width *= k;
    }
    for row in &mut table.rows {
        row.height *= k;
    }
    for (column, title) in [crate::t!("Item"), crate::t!("Part"), crate::t!("Quantity")].iter().enumerate() {
        table.set_cell_text(0, column, title);
    }
    for (k, part) in rows.iter().enumerate() {
        table.set_cell_text(k + 1, 0, part.item.trim());
        table.set_cell_text(k + 1, 1, shown_name(part));
        table.set_cell_text(k + 1, 2, &part.quantity.to_string());
    }
    crate::app::annotation_data::finish_grid_cells(&mut table);
    for row in 1..=rows.len() {
        // Names start at the left edge.
        if let Some(style) = table.cell_mut(row, 1).and_then(|cell| cell.style.as_mut()) {
            style.alignment = 4;
            style.property_flags.insert(CellStylePropertyFlags::ALIGNMENT);
        }
    }
    if k < 1.0 {
        for cell in table.rows.iter_mut().flat_map(|row| &mut row.cells) {
            let style = cell.style.get_or_insert_with(Default::default);
            style.property_flags.insert(
                CellStylePropertyFlags::MARGIN_LEFT
                    | CellStylePropertyFlags::MARGIN_RIGHT
                    | CellStylePropertyFlags::MARGIN_TOP
                    | CellStylePropertyFlags::MARGIN_BOTTOM,
            );
            for margin in [&mut style.margin_left, &mut style.margin_right, &mut style.margin_top, &mut style.margin_bottom] {
                *margin = height / 3.0;
            }
            for content in &mut cell.contents {
                content.text_height = height;
                content.format_override_flags |= CellStylePropertyFlags::TEXT_HEIGHT.bits() as i32;
            }
        }
    }
    table.common.extended_data.add_record(mark(TABLE, viewport));
    app.tabs[i].scene.session.ensure_app_id(APP);
    app.tabs[i].scene.erase_entities(old);
    if app.commit_entity_handle(EntityType::Table(Box::new(table))).is_some() {
        let (count, total) = (rows.len(), rows.iter().map(|part| part.quantity).sum::<usize>());
        app.command_line.push_output(&crate::tf!("PARTSLIST: {count} different parts, {total} in all."));
    }
}

fn place_balloons(app: &mut OpenCADStudio, i: usize, viewport: Handle) {
    let Some(found) = parts_of(app, i, "AUTOBALLOON", viewport) else {
        return;
    };
    let rows = edited_rows(plain_rows(&found), read_edits(app, i, viewport));
    let old = marked(app, i, BALLOON, viewport);
    app.push_undo_snapshot(i, "AUTOBALLOON");
    app.tabs[i].scene.erase_entities(&old);
    let count = add_balloons(app, i, viewport, &found, &rows);
    let hidden = rows.iter().filter(|row| row.shown).count() - count;
    app.command_line.push_output(&crate::tf!("AUTOBALLOON: {count} parts numbered, {hidden} not visible in the viewport."));
}

/// Brings the balloons there are in line with `rows`: their numbers change
/// and they stay where they are, those of parts left out go, and parts
/// without one get theirs.
fn update_balloons(app: &mut OpenCADStudio, i: usize, viewport: Handle, found: &ViewportParts, rows: &[Row]) {
    let old = marked(app, i, BALLOON, viewport);
    if old.is_empty() {
        return;
    }
    let scene = &mut app.tabs[i].scene;
    let mut gone = Vec::new();
    for handle in old {
        let Some(entity) = scene.session.document.get_entity(handle).cloned() else {
            continue;
        };
        let part = balloon_part(&entity);
        match (entity, rows.iter().find(|row| Some(row.block) == part && has_balloon(row))) {
            (EntityType::MultiLeader(mut balloon), Some(row)) => {
                if let Some(tag) = balloon.block_attributes.first_mut().filter(|tag| tag.text != row.item.trim()) {
                    tag.text = row.item.trim().to_string();
                    scene.update_entity(EntityType::MultiLeader(balloon));
                }
            }
            _ => gone.push(handle),
        }
    }
    scene.erase_entities(&gone);
    add_balloons(app, i, viewport, found, rows);
}

/// A part with its number deleted is listed without a balloon.
fn has_balloon(row: &Row) -> bool {
    row.shown && !row.item.trim().is_empty()
}

/// Gives each part of `rows` seen in the viewport and without a balloon one,
/// clear of what is on the sheet. Returns how many it made.
fn add_balloons(app: &mut OpenCADStudio, i: usize, viewport: Handle, found: &ViewportParts, rows: &[Row]) -> usize {
    let doc = &app.tabs[i].scene.session.document;
    let mut with_one = Vec::new();
    let mut fixed = Vec::new();
    for handle in marked(app, i, BALLOON, viewport) {
        let Some(entity @ EntityType::MultiLeader(balloon)) = doc.get_entity(handle) else {
            continue;
        };
        with_one.extend(balloon_part(entity));
        let tip = balloon.context.leader_roots.first().and_then(|root| root.lines.first()?.points.first());
        if let Some(tip) = tip {
            let middle = balloon.context.block_content_location;
            fixed.push((DVec2::new(tip.x, tip.y), DVec2::new(middle.x, middle.y)));
        }
    }
    let seen: Vec<(&Row, (&[DVec2], u32))> = rows
        .iter()
        .filter(|row| has_balloon(row) && !with_one.contains(&row.block))
        .filter_map(|row| {
            let number = found.parts.iter().position(|part| part.block == row.block)?;
            let points = &found.parts[number].points;
            (!points.is_empty()).then_some((row, (points.as_slice(), number as u32)))
        })
        .collect();
    let Some(drawn) = found.drawn.filter(|_| !seen.is_empty()) else {
        return 0;
    };
    let (height, _) = super::dim::symbol_text(app, i);
    // The tag's circle around a text of that height.
    let radius = height * 4.0 / 3.0;
    let scene = &app.tabs[i].scene;
    let sheet = scene.paper_limits().map(|((x0, y0), (x1, y1))| [DVec2::new(x0, y0), DVec2::new(x1, y1)]);
    let edges = |handle: Handle| match doc.get_entity(handle)? {
        EntityType::Viewport(vp) => {
            let (middle, half) = (DVec2::new(vp.center.x, vp.center.y), DVec2::new(vp.width, vp.height) * 0.5);
            Some([middle - half, middle + half])
        }
        _ => None,
    };
    let mut taken: Vec<[DVec2; 2]> =
        scene.layout_viewport_handles().into_iter().filter(|other| *other != viewport).filter_map(edges).collect();
    let layout = doc.get_entity(viewport).map(|entity| entity.common().owner_handle);
    taken.extend(doc.entities().filter_map(|entity| match entity {
        EntityType::Table(table) if Some(table.common.owner_handle) == layout => {
            let corner = DVec2::new(table.insertion_point.x, table.insertion_point.y);
            let width: f64 = table.columns.iter().map(|column| column.width).sum();
            let height: f64 = table.rows.iter().map(|row| row.height).sum();
            Some([corner - DVec2::Y * height, corner + DVec2::X * width])
        }
        _ => None,
    }));
    // The parts table is in `taken`; balloons are in `fixed`, or gone.
    let drawing = |handle: &Handle| {
        doc.get_entity(*handle).is_some_and(|entity| match entity {
            EntityType::Table(_) => false,
            EntityType::MultiLeader(_) => entity.common().extended_data.get_record(APP).is_none(),
            _ => true,
        })
    };
    let lines = found.lines.iter().filter(|(handle, _)| drawing(handle)).map(|(_, line)| *line);
    let lines = Ink::of_lines(lines, sheet.unwrap_or(drawn), radius / 6.0);
    let parts: Vec<(&[DVec2], u32)> = seen.iter().map(|(_, part)| *part).collect();
    let room = BalloonRoom { radius, drawn, ink: &found.ink, lines: &lines, sheet, frame: edges(viewport), taken: &taken, fixed: &fixed };
    let places = places_for(&parts, &room);

    let layer = app.mleader_layer(i);
    app.tabs[i].scene.session.ensure_app_id(APP);
    let doc = &mut app.tabs[i].scene.session.document;
    let Some(block) = crate::entities::leader_blocks::resolve(doc, "Circle") else {
        return 0;
    };
    let tag = doc.block_records.iter().find(|record| record.handle == block).and_then(|record| {
        record
            .entity_handles
            .iter()
            .copied()
            .find(|member| matches!(doc.get_entity(*member), Some(EntityType::AttributeDefinition(_))))
    });
    let current = doc.header.current_mleader_style_name.trim().to_string();
    let style = doc.objects.iter().find_map(|(handle, object)| match object {
        ObjectType::MultiLeaderStyle(style) if style.name.eq_ignore_ascii_case(&current) => {
            let mut style = style.clone();
            style.handle = *handle;
            Some(style)
        }
        _ => None,
    });
    for ((row, _), (at, place)) in seen.iter().zip(places) {
        let mut balloon = crate::modules::annotate::mleader_cmd::build_balloon(
            row.item.trim(),
            at.extend(0.0),
            place.extend(0.0),
            height,
            (block, tag),
            style.as_deref(),
        );
        if let Some(layer) = &layer {
            balloon.common.layer = layer.clone();
        }
        let mut record = mark(BALLOON, viewport);
        record.add_value(XDataValue::Handle(row.block));
        balloon.common.extended_data.add_record(record);
        app.commit_entity_handle(EntityType::MultiLeader(Box::new(balloon)));
    }
    seen.len()
}

/// PARTSLIST with its viewport known: brings its table up to date, or asks
/// where a new one goes.
fn list_for(app: &mut OpenCADStudio, i: usize, viewport: Handle) -> Task<Message> {
    let old = marked(app, i, TABLE, viewport);
    let doc = &app.tabs[i].scene.session.document;
    if let Some(EntityType::Table(table)) = old.first().and_then(|h| doc.get_entity(*h)) {
        let at = table.insertion_point;
        place_table(app, i, viewport, [at.x, at.y, at.z], &old);
        return Task::none();
    }
    app.start_count_command(i, Box::new(PartsCommand::place(viewport)))
}

/// Opens the window with the viewport's parts.
fn open_edit(app: &mut OpenCADStudio, i: usize, viewport: Handle) {
    let Some(found) = parts_of(app, i, EDIT, viewport) else {
        return;
    };
    let plain = plain_rows(&found);
    let rows = edited_rows(plain.clone(), read_edits(app, i, viewport));
    app.ribbon.close_dropdown();
    app.dialogs.parts_list =
        Some(PartsListDialog { state: State::new(rows, plain), tab: app.tabs[i].id, viewport });
    app.reset_modal_geometry();
    app.active_modal = Some(ModalKind::PartsList);
}

/// Keeps `rows` for the viewport, and brings its table and balloons in line.
fn apply_edits(app: &mut OpenCADStudio, i: usize, viewport: Handle, rows: &[Row]) {
    let Some(found) = parts_of(app, i, EDIT, viewport) else {
        return;
    };
    let plain = plain_rows(&found);
    let mut kept = if rows == plain { Vec::new() } else { rows.to_vec() };
    if !kept.is_empty() {
        // Parts the viewport does not show now keep what was set for them.
        let away = read_edits(app, i, viewport).into_iter().filter(|edit| rows.iter().all(|row| row.block != edit.block));
        kept.extend(away);
    }
    app.push_undo_snapshot(i, EDIT);
    write_edits(app, i, viewport, &kept);
    let tables = marked(app, i, TABLE, viewport);
    let doc = &app.tabs[i].scene.session.document;
    if let Some(EntityType::Table(table)) = tables.first().and_then(|handle| doc.get_entity(*handle)) {
        let at = table.insertion_point;
        write_table(app, i, viewport, rows, [at.x, at.y, at.z], &tables);
    }
    update_balloons(app, i, viewport, &found, rows);
    app.tabs[i].dirty = true;
}

impl OpenCADStudio {
    pub(in crate::app) fn on_parts_list(&mut self, message: PartsListMsg) -> Task<Message> {
        let i = self.active_tab;
        let tab = self.tabs[i].id;
        let Some(dialog) = self.dialogs.parts_list.as_mut().filter(|dialog| dialog.tab == tab) else {
            return Task::none();
        };
        if matches!(message, PartsListMsg::Apply) {
            let (viewport, rows) = (dialog.viewport, dialog.state.rows.clone());
            self.close_active_modal();
            apply_edits(self, i, viewport, &rows);
        } else {
            dialog.state.edit(message);
        }
        Task::none()
    }
}

/// Runs the command `name` on `viewport`.
fn run_on(app: &mut OpenCADStudio, i: usize, name: &str, viewport: Handle) -> Task<Message> {
    match name {
        "AUTOBALLOON" => place_balloons(app, i, viewport),
        EDIT => open_edit(app, i, viewport),
        _ => return list_for(app, i, viewport),
    }
    Task::none()
}

fn start(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let name = NAMES.into_iter().find(|name| command_text.trim().eq_ignore_ascii_case(name))?;
    let Ok(viewport) = known_viewport(app, i, name) else {
        return Some(Task::none());
    };
    app.tabs[i].scene.session.deselect_all();
    Some(match viewport {
        Some(viewport) => run_on(app, i, name, viewport),
        None => app.start_count_command(i, Box::new(PartsCommand::pick(name))),
    })
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&NAMES, start));

fn handle(text: &str) -> Option<Handle> {
    u64::from_str_radix(text.trim(), 16).ok().map(Handle::new)
}

fn start_list_for(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let (name, picked) = command_text.split_once(' ')?.1.split_once(' ')?;
    let picked = handle(picked)?;
    // A table or a balloon stands for the viewport it was made for.
    let scene = &app.tabs[i].scene;
    let viewport = listed_viewport(scene, picked).unwrap_or(picked);
    if !scene.layout_viewport_handles().contains(&viewport) {
        app.command_line.push_error(crate::t!("Object selected was not a viewport.").as_ref());
        return Some(app.start_count_command(i, Box::new(PartsCommand::pick(NAMES.into_iter().find(|n| *n == name)?))));
    }
    Some(run_on(app, i, name, viewport))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "_PARTSLISTFOR ", start: start_list_for });

fn start_list_place(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let (point, viewport) = command_text.split_once(' ')?.1.split_once(' ')?;
    let p: Vec<f64> = point.split(',').filter_map(|v| v.parse().ok()).collect();
    if let ([x, y, z], Some(viewport)) = (p.as_slice(), handle(viewport)) {
        place_table(app, i, viewport, [*x, *y, *z], &[]);
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "_PARTSLISTPLACE ", start: start_list_place });

#[cfg(test)]
#[path = "parts_list_tests.rs"]
mod tests;
