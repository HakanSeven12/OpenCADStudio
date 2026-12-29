//! PARTSLIST, AUTOBALLOON and PARTSLISTEDIT: the parts of the assemblies a
//! layout viewport shows, numbered: a table with each part's item number,
//! name and quantity, and a balloon with the item number pointing at each
//! part seen (`scene::parts`). Both carry their viewport in XDATA, and
//! running a command again on it brings what it placed up to date. The
//! order, numbers and names set in the window, the parts left out and how far
//! the assemblies are taken apart are kept in a record of the viewport's dictionary.

use document::entities::table::CellStylePropertyFlags;
use document::objects::{Dictionary, ObjectType, XRecord, XRecordEntry, XRecordValue};
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{Document, EntityType, Handle};
use glam::DVec2;
use iced::Task;

use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::modules::annotate::parts_cmd::PartsCommand;
use crate::scene::parts::{place_balloons as places_for, BalloonRoom, Detail, Ink, Part, ViewportParts};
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
    /// The assemblies the viewport shows.
    roots: Vec<Handle>,
    detail: Detail,
    /// What was set before for parts not in the list.
    away: Vec<Row>,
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

/// The values of the viewport's record. They come in fours: one for each row,
/// then those of the detail, which start with a number.
fn kept_values(doc: &Document, viewport: Handle) -> Vec<&XRecordValue> {
    match edits_record(doc, viewport).and_then(|handle| doc.objects.get(&handle)) {
        Some(ObjectType::XRecord(record)) => record.entries.iter().map(|entry| &entry.value).collect(),
        _ => Vec::new(),
    }
}

/// How far the viewport's list takes the assemblies apart.
fn read_detail(app: &OpenCADStudio, i: usize, viewport: Handle) -> Detail {
    let mut detail = Detail::default();
    for kept in kept_values(&app.tabs[i].scene.session.document, viewport).chunks_exact(4) {
        match kept {
            [XRecordValue::Int16(level), XRecordValue::Int16(_), ..] => {
                detail.level = usize::try_from(*level).ok().filter(|level| *level > 0);
            }
            [XRecordValue::Int16(open), XRecordValue::Handle(block), ..] => detail.set(*block, *open != 0),
            _ => {}
        }
    }
    detail
}

/// What was set in the window for the viewport's parts, in the list's order.
fn read_edits(app: &OpenCADStudio, i: usize, viewport: Handle) -> Vec<Row> {
    kept_values(&app.tabs[i].scene.session.document, viewport)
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
                    assembly: false,
                    inside: None,
                    same: Vec::new(),
                })
            }
            _ => None,
        })
        .collect()
}

/// Keeps `rows` and `detail` with the viewport: in a record of its own dictionary, as
/// extended data holds 32 KB at most and a large assembly has more.
fn write_edits(app: &mut OpenCADStudio, i: usize, viewport: Handle, rows: &[Row], detail: &Detail) {
    let doc = &mut app.tabs[i].scene.session.document;
    let known = edits_record(doc, viewport);
    if rows.is_empty() && *detail == Detail::default() {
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
    let mut keep = |first: i16, second: XRecordEntry, kind: &str| {
        record.entries.extend([
            XRecordEntry::new(70, XRecordValue::Int16(first)),
            second,
            XRecordEntry::new(1, XRecordValue::String(String::new())),
            XRecordEntry::new(1, XRecordValue::String(kind.to_string())),
        ]);
    };
    if let Some(level) = detail.level {
        let level = i16::try_from(level).unwrap_or(i16::MAX);
        keep(level, XRecordEntry::new(70, XRecordValue::Int16(0)), "LEVEL");
    }
    for (block, open) in &detail.own {
        keep(i16::from(*open), XRecordEntry::new(330, XRecordValue::Handle(*block)), "ASSEMBLY");
    }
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
fn plain_rows(parts: &[Part]) -> Vec<Row> {
    parts
        .iter()
        .enumerate()
        .map(|(k, part)| Row {
            block: part.block,
            block_name: part.name.clone(),
            item: (k + 1).to_string(),
            name: String::new(),
            quantity: part.quantity,
            shown: true,
            assembly: part.assembly,
            inside: part.inside,
            same: part.same.iter().map(|(block, _)| *block).collect(),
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
            rows.push(Row { item: edit.item, name: edit.name, shown: edit.shown, ..part });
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
fn parts_of(app: &mut OpenCADStudio, i: usize, name: &str, viewport: Handle, detail: &Detail) -> Option<ViewportParts> {
    app.tabs[i].scene.finish_pending_meshes();
    let found = app.tabs[i].scene.viewport_parts(viewport, detail);
    if found.parts.is_empty() {
        let message = crate::tf!("{name}: the viewport shows no part. A part is a block holding a solid, a surface or a mesh.");
        app.command_line.push_error(&message);
        return None;
    }
    Some(found)
}

fn place_table(app: &mut OpenCADStudio, i: usize, viewport: Handle, point: [f64; 3], old: &[Handle]) {
    let detail = read_detail(app, i, viewport);
    let Some(found) = parts_of(app, i, "PARTSLIST", viewport, &detail) else {
        return;
    };
    let rows = edited_rows(plain_rows(&found.parts), read_edits(app, i, viewport));
    app.push_undo_snapshot(i, "PARTSLIST");
    write_table(app, i, viewport, &rows, point, old);
}

/// Places the first table of `viewport` at another level than kept, and keeps
/// it. The balloons there are follow, in the same undo step.
fn place_table_at_level(app: &mut OpenCADStudio, i: usize, viewport: Handle, point: [f64; 3], detail: Detail) {
    let Some(found) = parts_of(app, i, "PARTSLIST", viewport, &detail) else {
        return;
    };
    let edits = read_edits(app, i, viewport);
    let plain = plain_rows(&found.parts);
    let mut state = State::new(Vec::new(), Vec::new(), detail.level, 1);
    state.relist(plain.clone(), &edits, None);
    let rows = state.rows;
    let mut kept = if rows == plain { Vec::new() } else { rows.clone() };
    let set = |row: &Row| !row.shown || !row.name.trim().is_empty();
    kept.extend(edits.into_iter().filter(|edit| set(edit) && rows.iter().all(|row| row.block != edit.block)));
    app.push_undo_snapshot(i, "PARTSLIST");
    write_edits(app, i, viewport, &kept, &detail);
    write_table(app, i, viewport, &rows, point, &[]);
    update_balloons(app, i, viewport, &found, &rows);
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
    let detail = read_detail(app, i, viewport);
    let Some(found) = parts_of(app, i, "AUTOBALLOON", viewport, &detail) else {
        return;
    };
    let rows = edited_rows(plain_rows(&found.parts), read_edits(app, i, viewport));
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
        match (entity, rows.iter().find(|row| part.is_some_and(|part| is_of(row, part)) && has_balloon(row))) {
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

/// Whether `block` is the part of `row`, or one of those the same as it.
fn is_of(row: &Row, block: Handle) -> bool {
    row.block == block || row.same.contains(&block)
}

/// A part with its number deleted is listed without a balloon.
fn has_balloon(row: &Row) -> bool {
    row.shown && !row.item.trim().is_empty()
}

/// Gives each part of `rows` seen in the viewport and without a balloon one,
/// clear of what is on the sheet. Of an item that several blocks are, each
/// gets one, with the same number. Returns how many items got theirs.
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
    let seen: Vec<((&Row, Handle), (&[DVec2], u32))> = rows
        .iter()
        .filter(|row| has_balloon(row))
        .filter_map(|row| {
            let number = found.parts.iter().position(|part| part.block == row.block)?;
            Some((row, number))
        })
        .flat_map(|(row, number)| {
            let part = &found.parts[number];
            let blocks = std::iter::once((part.block, &part.points)).chain(part.same.iter().map(|(block, points)| (*block, points)));
            blocks.map(move |(block, points)| ((row, block), (points.as_slice(), number as u32)))
        })
        .filter(|((_, block), (points, _))| !points.is_empty() && !with_one.contains(block))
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

    let layer = app.layer_variable(i, "MLEADERLAYER");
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
    for (((row, block_of_part), _), (at, place)) in seen.iter().zip(places) {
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
        record.add_value(XDataValue::Handle(*block_of_part));
        balloon.common.extended_data.add_record(record);
        app.commit_entity_handle(EntityType::MultiLeader(Box::new(balloon)));
    }
    seen.iter().map(|((row, _), _)| row.block).collect::<std::collections::HashSet<_>>().len()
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
    let detail = read_detail(app, i, viewport);
    let Some(found) = parts_of(app, i, "PARTSLIST", viewport, &detail) else {
        return Task::none();
    };
    let (_, levels) = app.tabs[i].scene.list_parts(viewport, &found.roots, &detail);
    let level = detail.level.filter(|level| *level < levels).unwrap_or(0);
    app.start_count_command(i, Box::new(PartsCommand::place(viewport, level, levels)))
}

/// Opens the window with the viewport's parts.
fn open_edit(app: &mut OpenCADStudio, i: usize, viewport: Handle) {
    let detail = read_detail(app, i, viewport);
    let Some(found) = parts_of(app, i, EDIT, viewport, &detail) else {
        return;
    };
    let (_, levels) = app.tabs[i].scene.list_parts(viewport, &found.roots, &detail);
    let plain = plain_rows(&found.parts);
    let edits = read_edits(app, i, viewport);
    let mut away = edits.clone();
    away.retain(|edit| plain.iter().all(|row| row.block != edit.block));
    let rows = edited_rows(plain.clone(), edits);
    app.ribbon.close_dropdown();
    app.dialogs.parts_list =
        Some(PartsListDialog {
            state: State::new(rows, plain, detail.level, levels),
            tab: app.tabs[i].id,
            viewport,
            roots: found.roots,
            detail,
            away,
        });
    app.reset_modal_geometry();
    app.active_modal = Some(ModalKind::PartsList);
}

/// What `state` holds, listed again at `detail`; `selected` is the block whose
/// row is to be selected.
fn relist(scene: &crate::scene::Scene, dialog: &mut PartsListDialog, detail: Detail, selected: Option<Handle>) {
    let (parts, levels) = scene.list_parts(dialog.viewport, &dialog.roots, &detail);
    let plain = plain_rows(&parts);
    let before = dialog.state.rows.clone();
    dialog.state.relist(plain, &dialog.away, selected);
    dialog.state.level = detail.level;
    dialog.state.levels = levels;
    dialog.detail = detail;
    // Items gone from the list keep a name or being left out, not a number.
    let listed = |block: Handle| dialog.state.rows.iter().any(|row| row.block == block);
    let set = before.into_iter().filter(|row| !row.shown || !row.name.trim().is_empty());
    let mut away: Vec<Row> = set.filter(|row| !listed(row.block)).collect();
    away.extend(dialog.away.drain(..).filter(|row| !listed(row.block)));
    dialog.away = away;
}

/// Keeps `rows`, and `away` for parts not listed now, with the viewport, and
/// brings its table and balloons in line.
fn apply_edits(app: &mut OpenCADStudio, i: usize, viewport: Handle, rows: &[Row], away: &[Row], detail: &Detail) {
    let Some(found) = parts_of(app, i, EDIT, viewport, detail) else {
        return;
    };
    let mut kept = if rows == plain_rows(&found.parts) { Vec::new() } else { rows.to_vec() };
    // Parts not listed now keep what was set for them.
    kept.extend_from_slice(away);
    app.push_undo_snapshot(i, EDIT);
    write_edits(app, i, viewport, &kept, detail);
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
            let (away, detail) = (dialog.away.clone(), dialog.detail.clone());
            self.close_active_modal();
            apply_edits(self, i, viewport, &rows, &away, &detail);
            return Task::none();
        }
        let scene = &self.tabs[i].scene;
        let selected = dialog.state.selected().map(|row| (row.block, row.assembly, row.inside));
        match (&message, selected) {
            (PartsListMsg::Level(level), selected) => {
                // The level is of the whole list: what was taken apart or
                // kept whole by itself follows it again.
                let detail = Detail { level: *level, own: Vec::new() };
                relist(scene, dialog, detail, selected.map(|(block, ..)| block));
            }
            (PartsListMsg::OpenAssembly, Some((block, true, _))) => {
                let mut detail = dialog.detail.clone();
                detail.set(block, true);
                for same in dialog.state.selected().map(|row| row.same.clone()).unwrap_or_default() {
                    detail.set(same, true);
                }
                relist(scene, dialog, detail, None);
            }
            (PartsListMsg::CloseAssembly, Some((_, _, Some(assembly)))) => {
                let mut detail = dialog.detail.clone();
                detail.set(assembly, false);
                relist(scene, dialog, detail, Some(assembly));
            }
            (PartsListMsg::Reset, _) => {
                dialog.away.clear();
                relist(scene, dialog, Detail::default(), None);
                dialog.away.clear();
                dialog.state.edit(message);
            }
            _ => dialog.state.edit(message),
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
    let (point, rest) = command_text.split_once(' ')?.1.split_once(' ')?;
    let (viewport, level) = rest.trim().split_once(' ').unwrap_or((rest, ""));
    let p: Vec<f64> = point.split(',').filter_map(|v| v.parse().ok()).collect();
    if let ([x, y, z], Some(viewport)) = (p.as_slice(), handle(viewport)) {
        let detail = read_detail(app, i, viewport);
        let level = level.trim().parse::<usize>().map_or(detail.level, |level| Some(level).filter(|level| *level > 0));
        if level == detail.level {
            place_table(app, i, viewport, [*x, *y, *z], &[]);
        } else {
            place_table_at_level(app, i, viewport, [*x, *y, *z], Detail { level, own: Vec::new() });
        }
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "_PARTSLISTPLACE ", start: start_list_place });

#[cfg(test)]
#[path = "parts_list_tests.rs"]
mod tests;
