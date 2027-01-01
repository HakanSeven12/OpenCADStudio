//! DRAWORDER, HATCHTOBACK and TEXTTOFRONT.

use super::*;

// Sort tables belong to the block's extension dictionary. Reserve real handles
// and reconnect older unattached tables without losing their existing entries.
fn ensure_draw_order_table(
    doc: &mut document::Document,
    block: document::Handle,
) -> document::Handle {
    use document::objects::{Dictionary, ObjectType, SortEntitiesTable};

    // Older commands inserted objects using the unreserved next-handle value.
    // Repair the allocator floor before creating anything beside those objects.
    if let Some(maximum) = doc.objects.keys().map(|handle| handle.value()).max() {
        doc.header.handle_seed = doc.header.handle_seed.max(maximum.saturating_add(1));
    }
    let dictionary = doc
        .extension_dictionary_handle(block)
        .filter(|handle| matches!(doc.objects.get(handle), Some(ObjectType::Dictionary(_))));
    let named_table = dictionary
        .and_then(|handle| match doc.objects.get(&handle) {
            Some(ObjectType::Dictionary(value)) => value.get(SortEntitiesTable::DICTIONARY_KEY),
            _ => None,
        })
        .filter(|handle| {
            matches!(doc.objects.get(handle),
        Some(ObjectType::SortEntitiesTable(table)) if table.block_owner_handle == block)
        });
    let existing = named_table.or_else(|| {
        doc.objects
            .iter()
            .find_map(|(handle, object)| match object {
                ObjectType::SortEntitiesTable(table) if table.block_owner_handle == block => {
                    Some(*handle)
                }
                _ => None,
            })
    });
    let dictionary = dictionary.unwrap_or_else(|| {
        let handle = doc.allocate_handle();
        let mut value = Dictionary::new();
        value.handle = handle;
        value.owner = block;
        value.hard_owner = true;
        doc.objects.insert(handle, ObjectType::Dictionary(value));
        handle
    });
    let handle = existing.unwrap_or_else(|| {
        let handle = doc.allocate_handle();
        let mut table = SortEntitiesTable::for_block(block);
        table.handle = handle;
        doc.objects
            .insert(handle, ObjectType::SortEntitiesTable(table));
        handle
    });
    if let Some(ObjectType::SortEntitiesTable(table)) = doc.objects.get_mut(&handle) {
        table.owner_handle = dictionary;
    }
    if let Some(ObjectType::Dictionary(value)) = doc.objects.get_mut(&dictionary) {
        if let Some((_, entry)) = value
            .entries
            .iter_mut()
            .find(|(name, _)| name.eq_ignore_ascii_case(SortEntitiesTable::DICTIONARY_KEY))
        {
            *entry = handle;
        } else {
            value.add_entry(SortEntitiesTable::DICTIONARY_KEY, handle);
        }
    }
    handle
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DrawOrderStep {
    SelectObjects,
    ChooseVerb,
    PickReference { above: bool },
}

/// Interactive front-end for the DRAWORDER command.
///
/// Flow:
/// 1. If nothing is selected, prompt to select objects (Enter confirms).
/// 2. Prompt for verb: `[Above / Under / Front / Back / forWard / bacKward / Clear]`.
///    - `Front` / `F`: moves selection to front.
///    - `Back` / `B` / Enter: moves selection to back.
///    - `forWard` / `W`, `bacKward` / `K`: one step past what overlaps it.
///    - `Clear` / `C`: every object of the space in the order it was made.
///    - `Above` / `A` / `Under` / `U`: advances to reference object pick.
/// 3. Gather reference objects, excluding the moved selection; Enter applies.
///    Typed hexadecimal handles may also be accumulated before confirming.
pub(crate) struct DrawOrderCommand {
    selected: Vec<document::Handle>,
    step: DrawOrderStep,
    references: Vec<document::Handle>,
}

impl DrawOrderCommand {
    pub(crate) fn new(selected: Vec<document::Handle>) -> Self {
        let step = if selected.is_empty() {
            DrawOrderStep::SelectObjects
        } else {
            DrawOrderStep::ChooseVerb
        };
        Self {
            selected,
            step,
            references: Vec::new(),
        }
    }

    pub(crate) fn for_reference_pick(selected: Vec<document::Handle>, above: bool) -> Self {
        Self {
            selected,
            step: DrawOrderStep::PickReference { above },
            references: Vec::new(),
        }
    }
}

impl CadCommand for DrawOrderCommand {
    fn name(&self) -> &'static str {
        "DRAWORDER"
    }

    fn prompt(&self) -> String {
        match self.step {
            DrawOrderStep::SelectObjects => {
                crate::t!("DRAWORDER  select objects, then press Enter:").into_owned()
            }
            DrawOrderStep::ChooseVerb => {
                crate::t!("DRAWORDER  [Above / Under / Front / Back / forWard / bacKward / Clear] <Back>:")
                    .into_owned()
            }
            DrawOrderStep::PickReference { above: true } => {
                "DRAWORDER  Select reference objects:".to_string()
            }
            DrawOrderStep::PickReference { above: false } => {
                "DRAWORDER  Select reference objects:".to_string()
            }
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        match self.step {
            DrawOrderStep::ChooseVerb => vec![
                crate::command::CmdOption::new("Above", "ABOVE"),
                crate::command::CmdOption::new("Under", "UNDER"),
                crate::command::CmdOption::new("Front", "FRONT"),
                crate::command::CmdOption::new("Back", "BACK"),
                crate::command::CmdOption::new("forWard", "FORWARD"),
                crate::command::CmdOption::new("bacKward", "BACKWARD"),
                crate::command::CmdOption::new("Clear", "CLEAR"),
            ],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> crate::command::InputKind {
        if matches!(
            self.step,
            DrawOrderStep::SelectObjects | DrawOrderStep::PickReference { .. }
        ) {
            crate::command::InputKind::Point
        } else {
            crate::command::InputKind::SingleToken
        }
    }

    fn on_enter(&mut self) -> crate::command::CmdResult {
        match self.step {
            DrawOrderStep::SelectObjects => {
                if self.selected.is_empty() {
                    crate::command::CmdResult::Cancel
                } else {
                    self.step = DrawOrderStep::ChooseVerb;
                    crate::command::CmdResult::NeedPoint
                }
            }
            DrawOrderStep::ChooseVerb => {
                // Bare Enter defaults to Back
                let handles = std::mem::take(&mut self.selected);
                crate::command::CmdResult::Relaunch("DRAWORDER BACK".into(), handles)
            }
            DrawOrderStep::PickReference { above } => {
                if self.references.is_empty() {
                    return crate::command::CmdResult::Cancel;
                }
                let option = if above { "ABOVE" } else { "UNDER" };
                let references = self
                    .references
                    .iter()
                    .map(|handle| format!("{:x}", handle.value()))
                    .collect::<Vec<_>>()
                    .join(" ");
                crate::command::CmdResult::Relaunch(
                    format!("DRAWORDER {option} {references}"),
                    std::mem::take(&mut self.selected),
                )
            }
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<crate::command::CmdResult> {
        let t = text.trim();
        if t.is_empty() {
            return None;
        }
        match self.step {
            DrawOrderStep::SelectObjects => None,
            DrawOrderStep::ChooseVerb => {
                let up = t.to_uppercase();
                match up.as_str() {
                    "F" | "FRONT" => {
                        let handles = std::mem::take(&mut self.selected);
                        Some(crate::command::CmdResult::Relaunch(
                            "DRAWORDER FRONT".into(),
                            handles,
                        ))
                    }
                    "B" | "BACK" => {
                        let handles = std::mem::take(&mut self.selected);
                        Some(crate::command::CmdResult::Relaunch(
                            "DRAWORDER BACK".into(),
                            handles,
                        ))
                    }
                    "W" | "FORWARD" | "K" | "BACKWARD" | "C" | "CLEAR" => {
                        let handles = std::mem::take(&mut self.selected);
                        Some(crate::command::CmdResult::Relaunch(format!("DRAWORDER {up}"), handles))
                    }
                    "A" | "ABOVE" => {
                        self.step = DrawOrderStep::PickReference { above: true };
                        Some(crate::command::CmdResult::NeedPoint)
                    }
                    "U" | "UNDER" | "BELOW" => {
                        self.step = DrawOrderStep::PickReference { above: false };
                        Some(crate::command::CmdResult::NeedPoint)
                    }
                    _ => Some(crate::command::CmdResult::NeedPoint),
                }
            }
            DrawOrderStep::PickReference { .. } => {
                for text in t.split_whitespace() {
                    let hex = text.trim_start_matches("0x").trim_start_matches("0X");
                    if let Ok(value) = u64::from_str_radix(hex, 16) {
                        let handle = document::Handle::new(value);
                        if !handle.is_null()
                            && !self.selected.contains(&handle)
                            && !self.references.contains(&handle)
                        {
                            self.references.push(handle);
                        }
                    }
                }
                Some(crate::command::CmdResult::NeedPoint)
            }
        }
    }

    fn on_entity_pick(
        &mut self,
        handle: document::Handle,
        _pt: glam::DVec3,
    ) -> crate::command::CmdResult {
        if matches!(self.step, DrawOrderStep::PickReference { .. })
            && !handle.is_null()
            && !self.selected.contains(&handle)
            && !self.references.contains(&handle)
        {
            self.references.push(handle);
        }
        crate::command::CmdResult::NeedPoint
    }
    fn on_point(&mut self, _pt: glam::DVec3) -> crate::command::CmdResult {
        crate::command::CmdResult::NeedPoint
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for DrawOrderCommand {
    fn is_selection_gathering(&self) -> bool {
        matches!(
            self.step,
            DrawOrderStep::SelectObjects | DrawOrderStep::PickReference { .. }
        )
    }
    fn on_selection_complete(
        &mut self,
        handles: Vec<document::Handle>,
    ) -> crate::command::CmdResult {
        if matches!(self.step, DrawOrderStep::PickReference { .. }) {
            self.references = handles
                .into_iter()
                .filter(|handle| !self.selected.contains(handle))
                .collect();
        } else {
            self.selected = handles;
        }
        crate::command::CmdResult::NeedPoint
    }
}

/// The entities of the space `block`, from the one drawn first to the one drawn
/// last.
fn space_in_drawing_order(document: &document::Document, block: document::Handle) -> Vec<document::Handle> {
    use document::objects::ObjectType;
    let overrides: std::collections::HashMap<_, _> = document
        .objects
        .values()
        .find_map(|object| {
            if let ObjectType::SortEntitiesTable(table) = object {
                (table.block_owner_handle == block).then(|| {
                    table
                        .entries()
                        .map(|entry| (entry.entity_handle, entry.sort_handle.value()))
                        .collect()
                })
            } else {
                None
            }
        })
        .unwrap_or_default();
    let mut ordered: Vec<_> = document
        .entities()
        .filter(|entity| {
            let owner = entity.common().owner_handle;
            owner == block || owner.is_null()
        })
        .map(|entity| entity.common().handle)
        .collect();
    ordered.sort_by_key(|handle| {
        (
            overrides.get(handle).copied().unwrap_or(handle.value()),
            handle.value(),
        )
    });
    ordered
}

/// The extents of an object in plan: left, bottom, right and top.
type PlanBox = [f64; 4];

fn plan_box(document: &document::Document, entity: &document::EntityType) -> PlanBox {
    let (min, max) = crate::scene::convert::tess::entity_bounds_in(document, entity);
    [min[0], min[1], max[0], max[1]]
}

/// An outline on the edge of a fill overlaps it, so touching counts.
fn boxes_overlap(a: &PlanBox, b: &PlanBox) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

/// One step through the draw order, `forward` or backward: the nearest visible
/// object in that direction that overlaps a selected one, and the selected
/// objects that pass it. What lies between overlaps none of them, so a step
/// past that would change nothing on the screen.
fn draw_order_step(
    scene: &crate::scene::Scene,
    selected: &[document::Handle],
    forward: bool,
) -> Option<(document::Handle, Vec<document::Handle>)> {
    let document = &scene.session.document;
    let mut ordered = space_in_drawing_order(document, scene.interaction_block_handle());
    if !forward {
        ordered.reverse();
    }
    let selected: rustc_hash::FxHashSet<_> = selected.iter().copied().collect();
    let mut passing: Vec<document::Handle> = Vec::new();
    let mut boxes: Vec<PlanBox> = Vec::new();
    for handle in ordered {
        let Some(entity) = document.get_entity(handle) else {
            continue;
        };
        if selected.contains(&handle) {
            passing.push(handle);
            boxes.push(plan_box(document, entity));
            continue;
        }
        let sheet = matches!(entity, document::EntityType::Viewport(viewport) if viewport.id <= 1);
        if boxes.is_empty() || sheet || !scene.entity_visible_for_offscreen(entity, false, None, None, None) {
            continue;
        }
        let own = plan_box(document, entity);
        if boxes.iter().any(|passing| boxes_overlap(passing, &own)) {
            return Some((handle, passing));
        }
    }
    None
}

/// Insert the selected block next to the extremal reference in effective draw
/// order. Renumber the ordered siblings to avoid ties or saturated sort keys.
fn assign_relative_group_keys(
    document: &document::Document,
    block: document::Handle,
    selected: &[document::Handle],
    references: &[document::Handle],
    above: bool,
) -> Option<Vec<(document::Handle, u64)>> {
    let mut ordered = space_in_drawing_order(document, block);
    let selected_set: std::collections::HashSet<_> = selected.iter().copied().collect();
    let reference_set: std::collections::HashSet<_> = references.iter().copied().collect();
    let moved: Vec<_> = ordered
        .iter()
        .copied()
        .filter(|handle| selected_set.contains(handle))
        .collect();
    if moved.is_empty() {
        return None;
    }
    ordered.retain(|handle| !selected_set.contains(handle));
    let indices: Vec<_> = ordered
        .iter()
        .enumerate()
        .filter_map(|(index, handle)| reference_set.contains(handle).then_some(index))
        .collect();
    let insertion = if above {
        indices.into_iter().max()? + 1
    } else {
        indices.into_iter().min()?
    };
    ordered.splice(insertion..insertion, moved);
    Some(
        ordered
            .into_iter()
            .enumerate()
            .map(|(index, handle)| (handle, index as u64 + 1))
            .collect(),
    )
}

/// Sort-key assignments sending `group` to the back of the active space.
///
/// Normal case: the floor is the lowest effective sort key among non-moved
/// siblings, and there are enough unused slots below it — hand them out in
/// ascending order so the group lands as one block strictly behind everything
/// else with its internal stacking order preserved.
///
/// Exhausted case (`floor <= group.len()`, e.g. a sibling already pinned at
/// key 1 or 2): decrementing would clamp every member onto one tied key via
/// `.max(1)`. Instead pin the group to keys 1..=n and lift every other
/// in-space sibling whose effective key collides with that range above it,
/// shifted by `n` so lifted siblings keep their relative order. Locked-layer
/// entities are never moved or lifted.
fn assign_back_group_keys(
    doc: &document::Document,
    block_handle: document::Handle,
    group: &[document::Handle],
    floor: u64,
    overrides: Option<&rustc_hash::FxHashMap<u64, u64>>,
    locked_layers: &rustc_hash::FxHashSet<&str>,
) -> Vec<(document::Handle, u64)> {
    let n = group.len() as u64;
    let mut out: Vec<(document::Handle, u64)> = Vec::with_capacity(group.len());
    if n == 0 {
        return out;
    }
    if floor > n {
        for (k, h) in group.iter().enumerate() {
            out.push((*h, floor - n + k as u64));
        }
        return out;
    }
    for (k, h) in group.iter().enumerate() {
        out.push((*h, 1 + k as u64));
    }
    let moved: rustc_hash::FxHashSet<u64> = group.iter().map(|h| h.value()).collect();
    let has_locked = !locked_layers.is_empty();
    let mut lifts: Vec<(document::Handle, u64)> = Vec::new();
    for e in doc.entities() {
        let c = e.common();
        if c.owner_handle != block_handle && !c.owner_handle.is_null() {
            continue;
        }
        let hv = c.handle.value();
        if moved.contains(&hv) {
            continue;
        }
        if has_locked && locked_layers.contains(c.layer.as_str()) {
            continue;
        }
        let eff = overrides.map_or(hv, |m| m.get(&hv).copied().unwrap_or(hv));
        if eff <= n {
            lifts.push((c.handle, eff.saturating_add(n)));
        }
    }
    out.extend(lifts);
    out
}

/// ── Draw Order ────────────────────────────────────────────────
/// TEXTTOFRONT / TEXTTOBACK — move every text and dimension object to
/// the front (or back) of the draw order via the DRAWORDER machinery.
/// With a word on the line only the text (T), dimensions (D) or leaders (L),
/// or all three (A).
pub(super) fn start_texttofront(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let mut words = command_text.split_whitespace();
    let cmd = words.next().unwrap_or(command_text);
    let to_front = cmd.ends_with("FRONT");
    let (texts, dimensions, leaders) = match words.next().map(|w| w.trim_start_matches('_')) {
        None => (true, true, false),
        Some("T" | "TEXT") => (true, false, false),
        Some("D" | "DIMENSIONS") => (false, true, false),
        Some("L" | "LEADERS") => (false, false, true),
        Some("A" | "ALL") => (true, true, true),
        Some(_) => {
            app.command_line
                .push_error(&format!("{cmd} [Text/Dimensions/Leaders/All]"));
            return Some(Task::none());
        }
    };
    let block_handle = app.tabs[i].scene.interaction_block_handle();
    let handles: rustc_hash::FxHashSet<document::Handle> = app.tabs[i]
        .scene
        .session.document
        .entities()
        .filter(|e| {
            let c = e.common();
            (c.owner_handle == block_handle || c.owner_handle.is_null())
                && match e {
                    document::EntityType::Text(_) | document::EntityType::MText(_) => texts,
                    document::EntityType::Dimension(_) => dimensions,
                    document::EntityType::Leader(_) | document::EntityType::MultiLeader(_) => {
                        leaders
                    }
                    _ => false,
                }
        })
        .map(|e| e.common().handle)
        .collect();
    if handles.is_empty() {
        let message = if leaders || !(texts && dimensions) {
            crate::tf!("{cmd}: no objects of this kind.")
        } else {
            crate::tf!("{cmd}: no text or dimension objects.")
        };
        app.command_line.push_info(message.as_ref());
        return Some(Task::none());
    }
    app.tabs[i].scene.replace_selection(handles);
    app.dispatch_families(
        if to_front {
            "DRAWORDER FRONT"
        } else {
            "DRAWORDER BACK"
        },
        i,
    )
}

pub(super) fn start_draworder_front(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    if cmd == "DRAWORDER_CLEAR" {
        app.clear_draw_order(i);
        return Some(app.finish_dispatch(command_text));
    }
    let selected: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .map(|(h, _)| *h)
        .collect();
    if selected.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let selection = SelectObjectsCommand::plain("DRAWORDER", cmd);
        app.command_line.push_info(&selection.prompt());
        app.tabs[i].active_cmd = Some(Box::new(selection));
    } else if matches!(cmd, "DRAWORDER_ABOVE" | "DRAWORDER_UNDER") {
        let command =
            DrawOrderCommand::for_reference_pick(selected, cmd == "DRAWORDER_ABOVE");
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else {
        let primitive = match cmd {
            "DRAWORDER_FRONT" => "DRAWORDER FRONT",
            // Run on the selection itself, which then stays for the next step.
            "DRAWORDER_FORWARD" => return start_draworder_args(app, "DRAWORDER FORWARD", i),
            "DRAWORDER_BACKWARD" => return start_draworder_args(app, "DRAWORDER BACKWARD", i),
            _ => "DRAWORDER BACK",
        };
        return Some(app.apply_cmd_result(crate::command::CmdResult::Relaunch(
            primitive.to_string(),
            selected,
        )));
    }
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_draworder_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let parts: Vec<&str> = cmd.split_whitespace().collect();
    let option = parts.get(1).unwrap_or(&"").to_uppercase();
    let i = app.active_tab;
    if matches!(option.as_str(), "C" | "CLEAR") {
        app.clear_draw_order(i);
        return Some(app.finish_dispatch(command_text));
    }
    let selected: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .map(|(h, _)| *h)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    if selected.is_empty() {
        app.command_line
            .push_error(crate::t!("DRAWORDER: select entities first.").as_ref());
    } else if let Some(forward) = match option.as_str() {
        "W" | "FORWARD" => Some(true),
        "K" | "BACKWARD" => Some(false),
        _ => None,
    } {
        app.step_draw_order(i, &selected, forward);
    } else {
        let relative_above = match option.as_str() {
            "A" | "ABOVE" => Some(true),
            "U" | "UNDER" | "BELOW" => Some(false),
            _ => None,
        };
        let references: Vec<_> = parts
            .iter()
            .skip(2)
            .filter_map(|text| {
                u64::from_str_radix(
                    text.trim_start_matches("0x").trim_start_matches("0X"),
                    16,
                )
                .ok()
                .map(document::Handle::new)
            })
            .filter(|handle| !selected.contains(handle))
            .collect();
        let to_front_opt = match option.as_str() {
            "F" | "FRONT" => Some(true),
            "B" | "BACK" => Some(false),
            _ => None,
        };

        let relative = relative_above.map(|above| (above, references.as_slice()));
        let applicable = to_front_opt.is_some()
            || relative.is_some_and(|(above, references)| {
                assign_relative_group_keys(
                    &app.tabs[i].scene.session.document,
                    app.tabs[i].scene.interaction_block_handle(),
                    &selected,
                    references,
                    above,
                )
                .is_some()
            });
        if applicable {
            app.push_undo_snapshot(i, "DRAWORDER");
            match app.apply_draw_order(i, &selected, to_front_opt, relative) {
                Some(None) => app.command_line.push_info(
                    crate::t!(
                        "DRAWORDER: selection reordered relative to reference objects."
                    )
                    .as_ref(),
                ),
                Some(Some(to_front)) => {
                    let dir = if to_front { "front" } else { "back" };
                    app.command_line.push_info(
                        crate::tf!(
                            "DRAWORDER: moved {} entities to {}.",
                            selected.len(),
                            dir
                        )
                        .as_ref(),
                    );
                }
                None => {}
            }
        } else {
            app.command_line.push_error(
                crate::t!("Usage: DRAWORDER F|FRONT | B|BACK | A|ABOVE <handle> | U|UNDER <handle> | W|FORWARD | K|BACKWARD | C|CLEAR").as_ref()
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

/// HATCHTOBACK ÔÇö move every hatch object in the active space to the back of the draw order.
pub(super) fn start_hatchtoback(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use document::objects::ObjectType;
    let block_handle = app.tabs[i].scene.interaction_block_handle();
    let doc_ref = &app.tabs[i].scene.session.document;

    // 1. Read existing SortEntitiesTable overrides.
    let mut overrides: Option<rustc_hash::FxHashMap<u64, u64>> = None;
    for obj in doc_ref.objects.values() {
        if let ObjectType::SortEntitiesTable(t) = obj {
            if t.block_owner_handle == block_handle {
                if !t.is_empty() {
                    overrides = Some(
                        t.entries()
                            .map(|e| (e.entity_handle.value(), e.sort_handle.value()))
                            .collect(),
                    );
                }
                break;
            }
        }
    }

    // 2. Pre-filter locked layers with zero string allocation.
    let locked_layers: rustc_hash::FxHashSet<&str> = doc_ref
        .layers
        .iter()
        .filter(|l| l.is_locked())
        .map(|l| l.name.as_str())
        .collect();
    let has_locked_layers = !locked_layers.is_empty();

    // 3. Single pass over entities in the active space.
    let mut hatches_to_move: Vec<document::Handle> = Vec::new();
    let mut min_eff = u64::MAX;

    for e in doc_ref.entities() {
        let c = e.common();
        if c.owner_handle != block_handle && !c.owner_handle.is_null() {
            continue;
        }
        let hv = c.handle.value();
        if matches!(e, document::EntityType::Hatch(_)) {
            if !has_locked_layers || !locked_layers.contains(c.layer.as_str()) {
                hatches_to_move.push(c.handle);
            }
        } else {
            let eff = match &overrides {
                Some(map) => map.get(&hv).copied().unwrap_or(hv),
                None => hv,
            };
            min_eff = min_eff.min(eff);
        }
    }

    if hatches_to_move.is_empty() {
        app.command_line
            .push_info(crate::tf!("{cmd}: no hatch objects.").as_ref());
        return Some(Task::none());
    }

    if min_eff == u64::MAX {
        min_eff = 1;
    }

    // Compute all sort-key assignments before any mutable step:
    // the exhausted-floor path needs one more read-only pass over
    // entities to find colliding siblings to lift.
    let assigns = assign_back_group_keys(
        doc_ref,
        block_handle,
        &hatches_to_move,
        min_eff,
        overrides.as_ref(),
        &locked_layers,
    );

    // Dictionary ownership and handle allocation are part of this undo step.
    let pending_delta = app.begin_undo(i, "DRAWORDER", hatches_to_move.len(), false);
    let th = ensure_draw_order_table(&mut app.tabs[i].scene.session.document, block_handle);

    if let Some(ObjectType::SortEntitiesTable(table)) =
        app.tabs[i].scene.session.document.objects.get_mut(&th)
    {
        for (h, sort) in &assigns {
            table.add_entry(*h, document::Handle::new(*sort));
        }
    }

    if let Some(pending) = pending_delta {
        app.commit_undo_delta(i, pending);
    }

    // 6. Invalidate ONLY draw-depth cache without dropping whole-drawing tessellations or spatial indexes.
    let changes: Vec<(document::Handle, crate::scene::ChangeKind)> = hatches_to_move
        .iter()
        .map(|h| (*h, crate::scene::ChangeKind::Modified))
        .collect();
    app.tabs[i].scene.bump_entities(&changes);
    app.tabs[i].scene.invalidate_draw_depth();

    app.tabs[i].dirty = true;
    app.command_line.push_info(
        crate::tf!(
            "DRAWORDER: moved {} entities to back.",
            hatches_to_move.len()
        )
        .as_ref(),
    );

    Some(Task::none())
}

pub(super) fn start_draworder(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let selected: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .map(|(h, _)| *h)
        .collect();
    let c = DrawOrderCommand::new(selected);
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

impl OpenCADStudio {
    /// Takes `selected` one step forward or backward, past the nearest object
    /// it overlaps.
    fn step_draw_order(&mut self, i: usize, selected: &[document::Handle], forward: bool) {
        let Some((reference, passing)) = draw_order_step(&self.tabs[i].scene, selected, forward) else {
            self.command_line.push_info(
                if forward {
                    crate::t!("DRAWORDER: nothing that overlaps the selection is in front of it.")
                } else {
                    crate::t!("DRAWORDER: nothing that overlaps the selection is behind it.")
                }
                .as_ref(),
            );
            return;
        };
        self.push_undo_snapshot(i, "DRAWORDER");
        self.apply_draw_order(i, &passing, None, Some((forward, &[reference])));
        self.command_line.push_info(
            if forward {
                crate::t!("DRAWORDER: one step forward.")
            } else {
                crate::t!("DRAWORDER: one step backward.")
            }
            .as_ref(),
        );
    }

    /// Forgets the order given to the objects of the current space, also on
    /// locked layers: they are drawn in the order they were made in again.
    fn clear_draw_order(&mut self, i: usize) {
        use document::objects::ObjectType;
        let block = self.tabs[i].scene.interaction_block_handle();
        let objects = &self.tabs[i].scene.session.document.objects;
        let table = objects.iter().find_map(|(handle, object)| match object {
            ObjectType::SortEntitiesTable(table) if table.block_owner_handle == block && !table.is_empty() => {
                Some(*handle)
            }
            _ => None,
        });
        if let Some(table) = table {
            self.push_undo_snapshot(i, "DRAWORDER");
            let objects = &mut self.tabs[i].scene.session.document.objects;
            if let Some(ObjectType::SortEntitiesTable(table)) = objects.get_mut(&table) {
                table.clear();
            }
            self.tabs[i].scene.bump_geometry_no_blocks();
            self.tabs[i].dirty = true;
        }
        self.command_line
            .push_info(crate::t!("DRAWORDER: the objects are drawn in the order they were made in.").as_ref());
    }

    /// Put `selected` in front of or behind everything in its space
    /// (`to_front`), or above / under `relative`'s reference objects. The
    /// order is written to the space's sort table. `Some(None)`: reordered
    /// relative to the references; `Some(Some(front))`: moved to the front
    /// or back; `None`: nothing changed.
    pub(in crate::app) fn apply_draw_order(
        &mut self,
        i: usize,
        selected: &[document::Handle],
        to_front_opt: Option<bool>,
        relative: Option<(bool, &[document::Handle])>,
    ) -> Option<Option<bool>> {
        use document::objects::ObjectType;
        // The group keeps its own order, whatever order it was picked in.
        let selected = ocs_session::copy_entities::in_drawing_order(
            &self.tabs[i].scene.session.document,
            selected,
        );
        let relative_assignments = relative.and_then(|(above, references)| {
            assign_relative_group_keys(
                &self.tabs[i].scene.session.document,
                self.tabs[i].scene.interaction_block_handle(),
                &selected,
                references,
                above,
            )
        });
        let to_front_opt = if relative_assignments.is_some() {
            None
        } else {
            to_front_opt
        };
        if relative_assignments.is_none() && to_front_opt.is_none() {
            return None;
        }
        let mut reordered = None;

        let block_handle = self.tabs[i].scene.interaction_block_handle();

        // For FRONT/BACK, anchor the new sort handle to the
        // block's current effective draw-order range so the moved
        // entities land strictly above/below every sibling —
        // including ones not yet in the table, which sort by
        // their own handle. (min_eff, max_eff) over siblings.
        let mut back_assigns: Option<Vec<(document::Handle, u64)>> = None;
        let fb_baseline: Option<(u64, u64)> = if to_front_opt.is_some() {
            let selected_set: rustc_hash::FxHashSet<u64> =
                selected.iter().map(|h| h.value()).collect();
            let doc_ref = &self.tabs[i].scene.session.document;
            let overrides: rustc_hash::FxHashMap<u64, u64> = doc_ref
                .objects
                .values()
                .find_map(|obj| {
                    if let ObjectType::SortEntitiesTable(t) = obj {
                        if t.block_owner_handle == block_handle {
                            return Some(
                                t.entries()
                                    .map(|e| (e.entity_handle.value(), e.sort_handle.value()))
                                    .collect(),
                            );
                        }
                    }
                    None
                })
                .unwrap_or_default();
            let mut max_eff = 0u64;
            let mut min_eff = u64::MAX;
            for e in doc_ref.entities() {
                let c = e.common();
                let hv = c.handle.value();
                if selected_set.contains(&hv) {
                    continue;
                }
                if c.owner_handle != block_handle && !c.owner_handle.is_null() {
                    continue;
                }
                let eff = overrides.get(&hv).copied().unwrap_or(hv);
                max_eff = max_eff.max(eff);
                min_eff = min_eff.min(eff);
            }
            if min_eff == u64::MAX {
                min_eff = 1;
            }
            if to_front_opt == Some(false) {
                // Same exhausted-floor handling as HATCHTOBACK:
                // never clamp the group onto tied keys.
                let locked_layers: rustc_hash::FxHashSet<&str> = doc_ref
                    .layers
                    .iter()
                    .filter(|l| l.is_locked())
                    .map(|l| l.name.as_str())
                    .collect();
                back_assigns = Some(assign_back_group_keys(
                    doc_ref,
                    block_handle,
                    &selected,
                    min_eff,
                    Some(&overrides),
                    &locked_layers,
                ));
            }
            Some((min_eff, max_eff))
        } else {
            None
        };

        let doc = &mut self.tabs[i].scene.session.document;
        let th = ensure_draw_order_table(doc, block_handle);
        if let Some(ObjectType::SortEntitiesTable(table)) = doc.objects.get_mut(&th) {
            if let Some(assignments) = &relative_assignments {
                for (handle, sort) in assignments {
                    table.add_entry(*handle, document::Handle::new(*sort));
                }
                reordered = Some(None);
            } else if let Some(to_front) = to_front_opt {
                if to_front {
                    let (_, max_eff) = fb_baseline.unwrap_or((1, 0));
                    for (k, h) in selected.iter().enumerate() {
                        let sort = max_eff.saturating_add(1 + k as u64);
                        table.add_entry(*h, document::Handle::new(sort));
                    }
                } else if let Some(assigns) = &back_assigns {
                    for (h, sort) in assigns {
                        table.add_entry(*h, document::Handle::new(*sort));
                    }
                }
                reordered = Some(Some(to_front));
            }
        }
        // Sort order lives in SortEntitiesTable, which the
        // render-side `sort_cache` rebuilds per geometry epoch.
        // Bump it so the new draw order shows immediately
        // instead of waiting for an unrelated geometry change.
        // Draw order changes submission order only; all
        // per-entity tessellation remains valid.
        self.tabs[i].scene.bump_geometry_no_blocks();
        self.tabs[i].dirty = true;
        reordered
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::OpenCADStudio;
    use document::objects::ObjectType;
    use document::EntityType;

    fn fresh_app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    #[test]
    fn options_and_its_alias_dispatch_from_the_start_page() {
        let mut app = fresh_app();
        let i = app.active_tab;
        assert!(app.dispatch_families("OPTIONS", i).is_some());
        assert!(app.dispatch_families("OP", i).is_some());
        assert!(crate::app::commands::start_allowed("OPTIONS"));
        assert!(crate::app::commands::start_allowed("OP"));
    }

    #[test]
    fn hatchtoback_no_hatches_warns_and_noop() {
        let mut app = fresh_app();
        let _ = app.run_command_line("HATCHTOBACK");
        let i = app.active_tab;
        let block_handle = app.tabs[i].scene.current_layout_block_handle_pub();
        let table_exists = app.tabs[i].scene.session.document.objects.values().any(|obj| {
            if let ObjectType::SortEntitiesTable(t) = obj {
                t.block_owner_handle == block_handle
            } else {
                false
            }
        });
        assert!(
            !table_exists,
            "No SortEntitiesTable created when no hatches exist"
        );
    }

    #[test]
    fn hatchtoback_moves_hatches_to_back() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let h_line1 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));
        let h_line2 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));

        let _ = app.run_command_line("HATCHTOBACK");

        let block_handle = app.tabs[i].scene.current_layout_block_handle_pub();
        let table = app.tabs[i]
            .scene
            .session.document
            .objects
            .values()
            .find_map(|obj| {
                if let ObjectType::SortEntitiesTable(t) = obj {
                    if t.block_owner_handle == block_handle {
                        return Some(t);
                    }
                }
                None
            })
            .expect("SortEntitiesTable should exist for the active layout block");

        let entries: rustc_hash::FxHashMap<u64, u64> = table
            .entries()
            .map(|e| (e.entity_handle.value(), e.sort_handle.value()))
            .collect();

        let hatch_sort = entries
            .get(&h_hatch.value())
            .copied()
            .unwrap_or(h_hatch.value());
        let line1_sort = entries
            .get(&h_line1.value())
            .copied()
            .unwrap_or(h_line1.value());
        let line2_sort = entries
            .get(&h_line2.value())
            .copied()
            .unwrap_or(h_line2.value());

        assert!(
            hatch_sort < line1_sort,
            "Hatch sort handle ({hatch_sort}) must be behind line 1 ({line1_sort})"
        );
        assert!(
            hatch_sort < line2_sort,
            "Hatch sort handle ({hatch_sort}) must be behind line 2 ({line2_sort})"
        );
    }

    #[test]
    fn hb_alias_moves_hatches_to_back() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let h_line = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        let _ = app.run_command_line("HB");

        let block_handle = app.tabs[i].scene.current_layout_block_handle_pub();
        let table = app.tabs[i]
            .scene
            .session.document
            .objects
            .values()
            .find_map(|obj| {
                if let ObjectType::SortEntitiesTable(t) = obj {
                    if t.block_owner_handle == block_handle {
                        return Some(t);
                    }
                }
                None
            })
            .expect("SortEntitiesTable should exist for the active layout block");

        let entries: rustc_hash::FxHashMap<u64, u64> = table
            .entries()
            .map(|e| (e.entity_handle.value(), e.sort_handle.value()))
            .collect();

        let hatch_sort = entries
            .get(&h_hatch.value())
            .copied()
            .unwrap_or(h_hatch.value());
        let line_sort = entries
            .get(&h_line.value())
            .copied()
            .unwrap_or(h_line.value());

        assert!(
            hatch_sort < line_sort,
            "Hatch sort handle ({hatch_sort}) must be behind line ({line_sort}) via HB alias"
        );
    }

    #[test]
    fn hatchtoback_ignores_hatches_in_other_spaces() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let other_block = document::Handle::new(0x9999);
        let h_foreign = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));
        if let Some(entity) = app.tabs[i].scene.session.document.get_entity_mut(h_foreign) {
            entity.common_mut().owner_handle = other_block;
        }

        // When no hatches exist in the current layout, HATCHTOBACK should no-op.
        let _ = app.run_command_line("HATCHTOBACK");

        let block_handle = app.tabs[i].scene.current_layout_block_handle_pub();
        let table_exists = app.tabs[i].scene.session.document.objects.values().any(|obj| {
            if let ObjectType::SortEntitiesTable(t) = obj {
                t.block_owner_handle == block_handle
            } else {
                false
            }
        });
        assert!(
            !table_exists,
            "Foreign hatch must not trigger table creation in active layout"
        );

        // Now add a line and a hatch in the active layout.
        let h_line = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        let _ = app.run_command_line("HATCHTOBACK");

        let table = app.tabs[i]
            .scene
            .session.document
            .objects
            .values()
            .find_map(|obj| {
                if let ObjectType::SortEntitiesTable(t) = obj {
                    if t.block_owner_handle == block_handle {
                        return Some(t);
                    }
                }
                None
            })
            .expect("SortEntitiesTable should exist for current layout");

        let entries: rustc_hash::FxHashMap<u64, u64> = table
            .entries()
            .map(|e| (e.entity_handle.value(), e.sort_handle.value()))
            .collect();

        assert!(
            !entries.contains_key(&h_foreign.value()),
            "Foreign hatch must not be in active layout table"
        );
        assert!(
            entries.contains_key(&h_hatch.value()),
            "Active layout hatch must be in table"
        );
        let hatch_sort = entries[&h_hatch.value()];
        let line_sort = entries
            .get(&h_line.value())
            .copied()
            .unwrap_or(h_line.value());
        assert!(hatch_sort < line_sort);
    }

    #[test]
    fn hatchtoback_multiple_calls_are_idempotent() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let h_line = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch1 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));
        let h_hatch2 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        let _ = app.run_command_line("HATCHTOBACK");
        let _ = app.run_command_line("HATCHTOBACK");

        let block_handle = app.tabs[i].scene.current_layout_block_handle_pub();
        let table = app.tabs[i]
            .scene
            .session.document
            .objects
            .values()
            .find_map(|obj| {
                if let ObjectType::SortEntitiesTable(t) = obj {
                    if t.block_owner_handle == block_handle {
                        return Some(t);
                    }
                }
                None
            })
            .expect("SortEntitiesTable should exist");

        let entries: rustc_hash::FxHashMap<u64, u64> = table
            .entries()
            .map(|e| (e.entity_handle.value(), e.sort_handle.value()))
            .collect();

        let h1_sort = entries
            .get(&h_hatch1.value())
            .copied()
            .unwrap_or(h_hatch1.value());
        let h2_sort = entries
            .get(&h_hatch2.value())
            .copied()
            .unwrap_or(h_hatch2.value());
        let line_sort = entries
            .get(&h_line.value())
            .copied()
            .unwrap_or(h_line.value());

        assert!(h1_sort < line_sort);
        assert!(h2_sort < line_sort);
    }

    #[test]
    fn hatchtoback_preserves_active_selection() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let h_line = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let _h_hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        // User had the line selected before running HATCHTOBACK.
        app.tabs[i]
            .scene
            .replace_selection(std::iter::once(h_line).collect());

        let _ = app.run_command_line("HATCHTOBACK");

        let selected = app.tabs[i].scene.selected_handles_in_order();
        assert_eq!(
            selected,
            vec![h_line],
            "HATCHTOBACK must not overwrite existing user selection"
        );
    }

    #[test]
    fn hatchtoback_skips_hatches_on_locked_layers() {
        let mut app = fresh_app();
        let i = app.active_tab;

        // Lock layer "LOCKED_LAYER".
        app.tabs[i].scene.ensure_layer("LOCKED_LAYER");
        if let Some(layer) = app.tabs[i].scene.session.document.layers.get_mut("LOCKED_LAYER") {
            layer.flags.locked = true;
        }

        let mut locked_hatch = document::entities::Hatch::default();
        locked_hatch.common.layer = "LOCKED_LAYER".into();
        let h_locked_hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Box::new(locked_hatch)));

        let h_line = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));

        // Run HATCHTOBACK when only a locked hatch exists: it should not move the locked hatch.
        let _ = app.run_command_line("HATCHTOBACK");

        let block_handle = app.tabs[i].scene.current_layout_block_handle_pub();
        let table_exists = app.tabs[i].scene.session.document.objects.values().any(|obj| {
            if let ObjectType::SortEntitiesTable(t) = obj {
                t.block_owner_handle == block_handle
            } else {
                false
            }
        });
        assert!(
            !table_exists,
            "Locked hatch must not trigger table creation"
        );

        // Now add an unlocked hatch.
        let h_unlocked_hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        let _ = app.run_command_line("HATCHTOBACK");

        let table = app.tabs[i]
            .scene
            .session.document
            .objects
            .values()
            .find_map(|obj| {
                if let ObjectType::SortEntitiesTable(t) = obj {
                    if t.block_owner_handle == block_handle {
                        return Some(t);
                    }
                }
                None
            })
            .expect("SortEntitiesTable should exist for unlocked hatch");

        let entries: rustc_hash::FxHashMap<u64, u64> = table
            .entries()
            .map(|e| (e.entity_handle.value(), e.sort_handle.value()))
            .collect();

        assert!(
            !entries.contains_key(&h_locked_hatch.value()),
            "Locked hatch must not be reordered"
        );
        assert!(
            entries.contains_key(&h_unlocked_hatch.value()),
            "Unlocked hatch must be reordered"
        );
        let hatch_sort = entries[&h_unlocked_hatch.value()];
        let line_sort = entries
            .get(&h_line.value())
            .copied()
            .unwrap_or(h_line.value());
        assert!(hatch_sort < line_sort);
    }

    // HATCHTOBACK must preserve the moved group's internal stacking order.
    // Written while auditing the descending key assignment, which silently
    // REVERSES hatch-to-hatch order; this test fails while that holds.
    #[test]
    fn hatchtoback_preserves_hatch_stacking_order() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let h_line = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch1 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));
        let h_hatch2 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));
        let h_hatch3 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        let _ = app.run_command_line("HATCHTOBACK");

        let entries = effective_sort_map(&app);
        let line_sort = entries
            .get(&h_line.value())
            .copied()
            .unwrap_or(h_line.value());
        let s1 = entries
            .get(&h_hatch1.value())
            .copied()
            .unwrap_or(h_hatch1.value());
        let s2 = entries
            .get(&h_hatch2.value())
            .copied()
            .unwrap_or(h_hatch2.value());
        let s3 = entries
            .get(&h_hatch3.value())
            .copied()
            .unwrap_or(h_hatch3.value());

        assert!(
            s3 > s2 && s2 > s1,
            "stacking order must be preserved, got {s1}, {s2}, {s3}"
        );
        assert!(
            s1 < line_sort && s2 < line_sort && s3 < line_sort,
            "all hatches must stay behind the line"
        );
    }

    // When the key space below the floor is exhausted (an entity already sits
    // at a very low sort key), HATCHTOBACK must not clamp every hatch onto one
    // tied key: hatches stay pairwise distinct and no sibling may sink below
    // them. Fails while `.max(1)` clamping is in place.
    #[test]
    fn hatchtoback_exhausted_floor_keeps_hatches_distinct_and_behind() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let block_handle = app.tabs[i].scene.current_layout_block_handle_pub();
        let h_line = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch1 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));
        let h_hatch2 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));
        let h_hatch3 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        // Pin the line to sort key 2: only ONE slot below the floor exists,
        // but three hatches need to fit behind it.
        {
            use document::objects::{ObjectType, SortEntitiesTable};
            let doc = &mut app.tabs[i].scene.session.document;
            let nh = document::Handle::new(doc.next_handle());
            let mut table = SortEntitiesTable::for_block(block_handle);
            table.handle = nh;
            table.add_entry(h_line, document::Handle::new(2));
            doc.objects.insert(nh, ObjectType::SortEntitiesTable(table));
        }

        let _ = app.run_command_line("HATCHTOBACK");

        let entries = effective_sort_map(&app);
        let line_sort = entries
            .get(&h_line.value())
            .copied()
            .unwrap_or(h_line.value());
        let s1 = entries
            .get(&h_hatch1.value())
            .copied()
            .unwrap_or(h_hatch1.value());
        let s2 = entries
            .get(&h_hatch2.value())
            .copied()
            .unwrap_or(h_hatch2.value());
        let s3 = entries
            .get(&h_hatch3.value())
            .copied()
            .unwrap_or(h_hatch3.value());

        assert_ne!(s1, s2, "hatches must not tie on one clamped key");
        assert_ne!(s1, s3, "hatches must not tie on one clamped key");
        assert_ne!(s2, s3, "hatches must not tie on one clamped key");
        assert!(
            line_sort > s1.max(s2).max(s3),
            "the pinned line ({line_sort}) must still render above every hatch ({s1}, {s2}, {s3})"
        );
    }

    /// Two lines starting at x = 1 and x = 2, added in that order.
    fn two_lines(app: &mut OpenCADStudio) -> [document::Handle; 2] {
        [1.0, 2.0].map(|x| {
            let mut line = document::entities::Line::new();
            line.start.x = x;
            app.tabs[app.active_tab].scene.add_entity(EntityType::Line(line))
        })
    }

    fn line_starts<'a>(entities: impl Iterator<Item = &'a EntityType>) -> Vec<f64> {
        entities
            .filter_map(|entity| match entity {
                EntityType::Line(line) => Some(line.start.x),
                _ => None,
            })
            .collect()
    }

    /// A block and the clipboard take the objects as they are drawn, not in
    /// the order they were picked: neither has a draw-order table to say more.
    #[test]
    fn a_block_and_the_clipboard_keep_the_draw_order_of_their_objects() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let [first, second] = two_lines(&mut app);
        let _ = app.apply_draw_order(i, &[first], Some(true), None);

        app.copy_entities_to_clipboard(i, &[first, second], glam::DVec3::ZERO);
        assert_eq!(line_starts(app.copied.clipboard.iter()), [2.0, 1.0]);

        let same = document::types::Transform::identity();
        let scene = &mut app.tabs[i].scene;
        scene.create_block_from_entities(&[first, second], "PAIR", &same, &same).unwrap();
        let held = scene.session.document.entities_in_block("PAIR");
        assert_eq!(line_starts(held), [2.0, 1.0]);
    }

    /// Objects sent to the front or back together keep the order among them.
    #[test]
    fn a_group_moved_in_the_draw_order_keeps_its_own_order() {
        for to_front in [true, false] {
            let mut app = fresh_app();
            let i = app.active_tab;
            let [first, second] = two_lines(&mut app);
            two_lines(&mut app);
            let _ = app.apply_draw_order(i, &[second, first], Some(to_front), None);
            let keys = effective_sort_map(&app);
            assert!(keys[&first.value()] < keys[&second.value()], "to front: {to_front}");
        }
    }

    #[test]
    fn hatchtoback_undo_restores_draw_order() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let _h_line = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        let _ = app.run_command_line("HATCHTOBACK");

        let block_handle = app.tabs[i].scene.current_layout_block_handle_pub();
        let table = app.tabs[i]
            .scene
            .session.document
            .objects
            .values()
            .find_map(|obj| {
                if let ObjectType::SortEntitiesTable(t) = obj {
                    if t.block_owner_handle == block_handle {
                        return Some(t);
                    }
                }
                None
            })
            .expect("SortEntitiesTable should exist");
        assert!(table.entries().any(|e| e.entity_handle == h_hatch));

        // Perform UNDO.
        let _ = app.update(crate::app::Message::History(crate::ui::messages::HistoryMsg::Undo));

        let table_after_undo = app.tabs[i].scene.session.document.objects.values().find_map(|obj| {
            if let ObjectType::SortEntitiesTable(t) = obj {
                if t.block_owner_handle == block_handle {
                    return Some(t);
                }
            }
            None
        });
        // Table was created fresh by HATCHTOBACK, so undo should remove it or leave it empty of the hatch.
        let has_hatch =
            table_after_undo.is_some_and(|t| t.entries().any(|e| e.entity_handle == h_hatch));
        assert!(!has_hatch, "Undo must revert the SortEntitiesTable entry");
    }

    fn effective_sort_map(app: &OpenCADStudio) -> rustc_hash::FxHashMap<u64, u64> {
        let i = app.active_tab;
        let block_handle = app.tabs[i].scene.current_layout_block_handle_pub();
        app.tabs[i]
            .scene
            .session.document
            .objects
            .values()
            .find_map(|obj| {
                if let ObjectType::SortEntitiesTable(t) = obj {
                    if t.block_owner_handle == block_handle {
                        return Some(
                            t.entries()
                                .map(|e| (e.entity_handle.value(), e.sort_handle.value()))
                                .collect(),
                        );
                    }
                }
                None
            })
            .unwrap_or_default()
    }

    #[test]
    fn draworder_back_inside_a_viewport_reorders_model_space() {
        // Inside a floating viewport (MSPACE) the selection is model space, so
        // DRAWORDER must reorder the model's draw order. It used to write the
        // layout's own table instead: the command reported the move and the
        // viewport kept drawing the line on top.
        let mut app = fresh_app();
        let i = app.active_tab;
        let h_under = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_moved = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let model = app.tabs[i].scene.model_space_block_handle();
        app.tabs[i].scene.session.document.add_layout("Sheet").unwrap();
        app.tabs[i].scene.set_current_layout("Sheet".into());
        let mut viewport = document::entities::Viewport::new();
        viewport.id = 2;
        viewport.turn_on();
        let viewport = app.tabs[i]
            .scene
            .add_entity(EntityType::Viewport(Box::new(viewport)));
        app.tabs[i].scene.session.active_viewport = Some(viewport);

        app.tabs[i]
            .scene
            .replace_selection(std::iter::once(h_moved).collect());
        let _ = app.run_command_line("DRAWORDER BACK");

        let order: rustc_hash::FxHashMap<u64, u64> = app.tabs[i]
            .scene
            .session.document
            .objects
            .values()
            .find_map(|obj| match obj {
                ObjectType::SortEntitiesTable(t) if t.block_owner_handle == model => Some(
                    t.entries()
                        .map(|e| (e.entity_handle.value(), e.sort_handle.value()))
                        .collect(),
                ),
                _ => None,
            })
            .unwrap_or_default();
        let key = |h: document::Handle| order.get(&h.value()).copied().unwrap_or(h.value());
        assert!(
            key(h_moved) < key(h_under),
            "the moved line must sort behind the other model line: {order:?}"
        );
    }

    // Regression guard for DRAWORDER BACK anchoring. Written while auditing
    // the draw-order code, where BACK *looked* like it skipped the baseline
    // scan and clamped every moved entity onto sort key 1 (a tie). Running
    // this test disproved that — `to_front_opt` is Some(false) for BACK, so
    // the baseline scan does run. Kept to lock in the strict-order behavior:
    // a second BACK must land strictly below earlier assignments, never tie.
    #[test]
    fn draworder_back_twice_keeps_strict_order() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let h_line1 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        // Send the hatch to back, then send line 1 behind it: the second BACK
        // must anchor strictly below the first assignment, never tie with it.
        app.tabs[i]
            .scene
            .replace_selection(std::iter::once(h_hatch).collect());
        let _ = app.run_command_line("DRAWORDER BACK");
        app.tabs[i]
            .scene
            .replace_selection(std::iter::once(h_line1).collect());
        let _ = app.run_command_line("DRAWORDER BACK");

        let entries = effective_sort_map(&app);
        let hatch_sort = entries
            .get(&h_hatch.value())
            .copied()
            .unwrap_or(h_hatch.value());
        let line1_sort = entries
            .get(&h_line1.value())
            .copied()
            .unwrap_or(h_line1.value());

        assert!(
            line1_sort < hatch_sort,
            "second BACK must land strictly below the first ({line1_sort} vs {hatch_sort})"
        );
    }

    // Regression test for a suspected multi-select tie in DRAWORDER
    // ABOVE/UNDER: the loop called move_above/move_below per entity, and each
    // call recomputes target±1, so N selected entities should all collapse to
    // one key. This test must fail while that bug exists.
    // Same floor-exhaustion scenario as hatchtoback_exhausted_floor_…, but
    // through the interactive DRAWORDER BACK path: two selected lines must
    // land distinct and strictly behind a sibling pinned at key 2, instead of
    // both clamping onto key 1.
    #[test]
    fn draworder_back_exhausted_floor_keeps_distinct_and_behind() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let block_handle = app.tabs[i].scene.current_layout_block_handle_pub();
        let h_pinned = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_line1 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_line2 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));

        {
            use document::objects::{ObjectType, SortEntitiesTable};
            let doc = &mut app.tabs[i].scene.session.document;
            let nh = document::Handle::new(doc.next_handle());
            let mut table = SortEntitiesTable::for_block(block_handle);
            table.handle = nh;
            table.add_entry(h_pinned, document::Handle::new(2));
            doc.objects.insert(nh, ObjectType::SortEntitiesTable(table));
        }

        app.tabs[i]
            .scene
            .replace_selection([h_line1, h_line2].into_iter().collect());
        let _ = app.run_command_line("DRAWORDER BACK");

        let entries = effective_sort_map(&app);
        let pinned_sort = entries
            .get(&h_pinned.value())
            .copied()
            .unwrap_or(h_pinned.value());
        let s1 = entries
            .get(&h_line1.value())
            .copied()
            .unwrap_or(h_line1.value());
        let s2 = entries
            .get(&h_line2.value())
            .copied()
            .unwrap_or(h_line2.value());

        assert_ne!(
            s1, s2,
            "BACK must not clamp both selected entities onto one tied key"
        );
        assert!(
            pinned_sort > s1.max(s2),
            "pinned sibling ({pinned_sort}) must stay above the moved pair ({s1}, {s2})"
        );
    }

    #[test]
    fn draworder_above_multi_select_keeps_distinct_order() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let h_ref = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch1 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));
        let h_hatch2 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        app.tabs[i]
            .scene
            .replace_selection([h_hatch1, h_hatch2].into_iter().collect());
        let cmd = format!("DRAWORDER ABOVE {:x}", h_ref.value());
        let _ = app.run_command_line(&cmd);

        let entries = effective_sort_map(&app);
        let ref_sort = entries
            .get(&h_ref.value())
            .copied()
            .unwrap_or(h_ref.value());
        let hatch1_sort = entries
            .get(&h_hatch1.value())
            .copied()
            .unwrap_or(h_hatch1.value());
        let hatch2_sort = entries
            .get(&h_hatch2.value())
            .copied()
            .unwrap_or(h_hatch2.value());

        assert!(
            hatch1_sort > ref_sort,
            "hatch 1 ({hatch1_sort}) must be above reference ({ref_sort})"
        );
        assert!(
            hatch2_sort > ref_sort,
            "hatch 2 ({hatch2_sort}) must be above reference ({ref_sort})"
        );
        assert_ne!(
            hatch1_sort, hatch2_sort,
            "multi-select ABOVE must not tie selected entities"
        );
        assert!(
            hatch2_sort > hatch1_sort,
            "selection order must be preserved within the moved group ({hatch1_sort}, {hatch2_sort})"
        );
    }

    #[test]
    fn draworder_under_multi_select_keeps_distinct_order() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let h_ref = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch1 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));
        let h_hatch2 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        app.tabs[i]
            .scene
            .replace_selection([h_hatch1, h_hatch2].into_iter().collect());
        let cmd = format!("DRAWORDER UNDER {:x}", h_ref.value());
        let _ = app.run_command_line(&cmd);

        let entries = effective_sort_map(&app);
        let ref_sort = entries
            .get(&h_ref.value())
            .copied()
            .unwrap_or(h_ref.value());
        let hatch1_sort = entries
            .get(&h_hatch1.value())
            .copied()
            .unwrap_or(h_hatch1.value());
        let hatch2_sort = entries
            .get(&h_hatch2.value())
            .copied()
            .unwrap_or(h_hatch2.value());

        assert!(
            hatch1_sort < ref_sort,
            "hatch 1 ({hatch1_sort}) must be under reference ({ref_sort})"
        );
        assert!(
            hatch2_sort < ref_sort,
            "hatch 2 ({hatch2_sort}) must be under reference ({ref_sort})"
        );
        assert_ne!(
            hatch1_sort, hatch2_sort,
            "multi-select UNDER must not tie selected entities"
        );
        assert!(
            hatch1_sort < hatch2_sort,
            "selection order must be preserved within the moved group ({hatch1_sort}, {hatch2_sort})"
        );
    }

    #[test]
    fn relative_group_uses_extremal_references_and_preserves_internal_order() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let moved_first = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let reference_low = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let middle = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let reference_high = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let moved_last = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let block = app.tabs[i].scene.current_layout_block_handle_pub();
        let selected = [moved_first, moved_last];
        let references = [reference_low, reference_high];

        let ordered = |above| {
            let mut assignments = assign_relative_group_keys(
                &app.tabs[i].scene.session.document,
                block,
                &selected,
                &references,
                above,
            )
            .expect("references belong to the active block");
            assignments.sort_by_key(|(_, sort)| *sort);
            assignments
                .into_iter()
                .map(|(handle, _)| handle)
                .collect::<Vec<_>>()
        };

        assert_eq!(
            ordered(true),
            vec![
                reference_low,
                middle,
                reference_high,
                moved_first,
                moved_last
            ]
        );
        assert_eq!(
            ordered(false),
            vec![
                moved_first,
                moved_last,
                reference_low,
                middle,
                reference_high
            ]
        );
    }

    #[test]
    fn relative_group_rejects_unusable_references_without_creating_a_table() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let moved = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        app.tabs[i]
            .scene
            .replace_selection(std::iter::once(moved).collect());

        let _ = app.run_command_line("DRAWORDER ABOVE deadbeef");

        assert!(!app.tabs[i]
            .scene
            .session.document
            .objects
            .values()
            .any(|object| { matches!(object, ObjectType::SortEntitiesTable(_)) }));
    }

    #[test]
    fn draw_order_table_reattaches_orphan_and_advances_object_handles() {
        use document::objects::SortEntitiesTable;

        let mut app = fresh_app();
        let i = app.active_tab;
        let block = app.tabs[i].scene.current_layout_block_handle_pub();
        let entity = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let orphan_handle = document::Handle::new(0x10_0000);
        let mut orphan = SortEntitiesTable::for_block(block);
        orphan.handle = orphan_handle;
        orphan.add_entry(entity, document::Handle::new(7));
        app.tabs[i]
            .scene
            .session.document
            .objects
            .insert(orphan_handle, ObjectType::SortEntitiesTable(orphan));

        let resolved = ensure_draw_order_table(&mut app.tabs[i].scene.session.document, block);
        assert_eq!(resolved, orphan_handle);
        let dictionary_handle = app.tabs[i]
            .scene
            .session.document
            .extension_dictionary_handle(block)
            .expect("block extension dictionary");
        let ObjectType::Dictionary(dictionary) = app.tabs[i]
            .scene
            .session.document
            .objects
            .get(&dictionary_handle)
            .expect("dictionary object")
        else {
            panic!("extension object must be a dictionary");
        };
        assert_eq!(
            dictionary.get(SortEntitiesTable::DICTIONARY_KEY),
            Some(orphan_handle)
        );
        let ObjectType::SortEntitiesTable(table) = app.tabs[i]
            .scene
            .session.document
            .objects
            .get(&orphan_handle)
            .expect("sort table")
        else {
            panic!("orphan must remain a sort table");
        };
        assert_eq!(table.owner_handle, dictionary_handle);
        assert!(table
            .entries()
            .any(|entry| { entry.entity_handle == entity && entry.sort_handle.value() == 7 }));
        assert!(app.tabs[i].scene.session.document.allocate_handle().value() > orphan_handle.value());
    }

    #[test]
    fn draworder_front_moves_hatch_in_front_of_all() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let h_line1 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));
        let h_line2 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));

        app.tabs[i]
            .scene
            .replace_selection(std::iter::once(h_hatch).collect());
        let _ = app.run_command_line("DRAWORDER FRONT");

        let entries = effective_sort_map(&app);
        let hatch_sort = entries
            .get(&h_hatch.value())
            .copied()
            .unwrap_or(h_hatch.value());
        let line1_sort = entries
            .get(&h_line1.value())
            .copied()
            .unwrap_or(h_line1.value());
        let line2_sort = entries
            .get(&h_line2.value())
            .copied()
            .unwrap_or(h_line2.value());

        assert!(
            hatch_sort > line1_sort,
            "hatch ({hatch_sort}) must render in front of line 1 ({line1_sort})"
        );
        assert!(
            hatch_sort > line2_sort,
            "hatch ({hatch_sort}) must render in front of line 2 ({line2_sort})"
        );
    }

    #[test]
    fn draworder_back_moves_hatch_behind_all() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let h_line1 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));
        let h_line2 = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));

        app.tabs[i]
            .scene
            .replace_selection(std::iter::once(h_hatch).collect());
        let _ = app.run_command_line("DRAWORDER BACK");

        let entries = effective_sort_map(&app);
        let hatch_sort = entries
            .get(&h_hatch.value())
            .copied()
            .unwrap_or(h_hatch.value());
        let line1_sort = entries
            .get(&h_line1.value())
            .copied()
            .unwrap_or(h_line1.value());
        let line2_sort = entries
            .get(&h_line2.value())
            .copied()
            .unwrap_or(h_line2.value());

        assert!(
            hatch_sort < line1_sort,
            "hatch ({hatch_sort}) must render behind line 1 ({line1_sort})"
        );
        assert!(
            hatch_sort < line2_sort,
            "hatch ({hatch_sort}) must render behind line 2 ({line2_sort})"
        );
    }

    #[test]
    fn draworder_above_reference_puts_hatch_in_front_of_object() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let h_ref = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        app.tabs[i]
            .scene
            .replace_selection(std::iter::once(h_hatch).collect());
        let cmd = format!("DRAWORDER ABOVE {:x}", h_ref.value());
        let _ = app.run_command_line(&cmd);

        let entries = effective_sort_map(&app);
        let hatch_sort = entries
            .get(&h_hatch.value())
            .copied()
            .unwrap_or(h_hatch.value());
        let ref_sort = entries
            .get(&h_ref.value())
            .copied()
            .unwrap_or(h_ref.value());

        assert!(
            hatch_sort > ref_sort,
            "hatch ({hatch_sort}) must be above reference object ({ref_sort})"
        );
    }

    #[test]
    fn draworder_under_reference_puts_hatch_behind_object() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let h_ref = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        app.tabs[i]
            .scene
            .replace_selection(std::iter::once(h_hatch).collect());
        let cmd = format!("DRAWORDER UNDER {:x}", h_ref.value());
        let _ = app.run_command_line(&cmd);

        let entries = effective_sort_map(&app);
        let hatch_sort = entries
            .get(&h_hatch.value())
            .copied()
            .unwrap_or(h_hatch.value());
        let ref_sort = entries
            .get(&h_ref.value())
            .copied()
            .unwrap_or(h_ref.value());

        assert!(
            hatch_sort < ref_sort,
            "hatch ({hatch_sort}) must be under reference object ({ref_sort})"
        );
    }

    #[test]
    fn draworder_interactive_shortcuts_f_b_a_u() {
        use crate::command::CadCommand;

        let mut app = fresh_app();
        let i = app.active_tab;
        let _h_line = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        // 1. Shortcut 'F' -> Front
        let mut cmd = DrawOrderCommand::new(vec![h_hatch]);
        assert!(cmd.input_kind().wants_text());
        let res = cmd.on_text_input("F");
        match res {
            Some(crate::command::CmdResult::Relaunch(c, handles)) => {
                assert_eq!(c, "DRAWORDER FRONT");
                assert_eq!(handles, vec![h_hatch]);
            }
            _ => panic!("Expected Relaunch for shortcut F"),
        }

        // 2. Shortcut 'B' -> Back
        let mut cmd = DrawOrderCommand::new(vec![h_hatch]);
        let res = cmd.on_text_input("B");
        match res {
            Some(crate::command::CmdResult::Relaunch(c, handles)) => {
                assert_eq!(c, "DRAWORDER BACK");
                assert_eq!(handles, vec![h_hatch]);
            }
            _ => panic!("Expected Relaunch for shortcut B"),
        }

        // 3. Shortcut 'A' -> Advances to reference gathering (above)
        let mut cmd = DrawOrderCommand::new(vec![h_hatch]);
        assert!(!cmd.needs_entity_pick());
        let res = cmd.on_text_input("A");
        assert!(matches!(res, Some(crate::command::CmdResult::NeedPoint)));
        assert!(cmd.is_selection_gathering());

        // 4. Shortcut 'U' -> Advances to reference gathering (under)
        let mut cmd = DrawOrderCommand::new(vec![h_hatch]);
        let res = cmd.on_text_input("U");
        assert!(matches!(res, Some(crate::command::CmdResult::NeedPoint)));
        assert!(cmd.is_selection_gathering());
    }

    #[test]
    fn draworder_interactive_above_under_viewport_entity_pick() {
        use crate::command::CadCommand;

        let mut app = fresh_app();
        let i = app.active_tab;
        let h_ref = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        // Above with a gathered viewport selection
        let mut cmd = DrawOrderCommand::new(vec![h_hatch]);
        let _ = cmd.on_text_input("A");
        assert!(cmd.is_selection_gathering());
        let _ = cmd.on_selection_complete(vec![h_hatch, h_ref]);
        let pick_res = cmd.on_enter();
        match pick_res {
            crate::command::CmdResult::Relaunch(relaunch_cmd, handles) => {
                assert_eq!(relaunch_cmd, format!("DRAWORDER ABOVE {:x}", h_ref.value()));
                assert_eq!(handles, vec![h_hatch]);
                app.tabs[i]
                    .scene
                    .replace_selection(handles.into_iter().collect());
                let _ = app.run_command_line(&relaunch_cmd);
            }
            _ => panic!("Expected Relaunch from entity pick"),
        }

        let entries = effective_sort_map(&app);
        let hatch_sort = entries
            .get(&h_hatch.value())
            .copied()
            .unwrap_or(h_hatch.value());
        let ref_sort = entries
            .get(&h_ref.value())
            .copied()
            .unwrap_or(h_ref.value());
        assert!(
            hatch_sort > ref_sort,
            "Hatch must be above reference after viewport pick"
        );

        // Under with a gathered viewport selection
        let mut cmd = DrawOrderCommand::new(vec![h_hatch]);
        let _ = cmd.on_text_input("U");
        assert!(cmd.is_selection_gathering());
        let _ = cmd.on_selection_complete(vec![h_hatch, h_ref]);
        let pick_res = cmd.on_enter();
        match pick_res {
            crate::command::CmdResult::Relaunch(relaunch_cmd, handles) => {
                assert_eq!(relaunch_cmd, format!("DRAWORDER UNDER {:x}", h_ref.value()));
                assert_eq!(handles, vec![h_hatch]);
                app.tabs[i]
                    .scene
                    .replace_selection(handles.into_iter().collect());
                let _ = app.run_command_line(&relaunch_cmd);
            }
            _ => panic!("Expected Relaunch from entity pick"),
        }

        let entries = effective_sort_map(&app);
        let hatch_sort = entries
            .get(&h_hatch.value())
            .copied()
            .unwrap_or(h_hatch.value());
        let ref_sort = entries
            .get(&h_ref.value())
            .copied()
            .unwrap_or(h_ref.value());
        assert!(
            hatch_sort < ref_sort,
            "Hatch must be under reference after viewport pick"
        );
    }

    #[test]
    fn draworder_interactive_typed_hex_handle() {
        use crate::command::CadCommand;

        let mut app = fresh_app();
        let i = app.active_tab;
        let h_ref = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        let mut cmd = DrawOrderCommand::new(vec![h_hatch]);
        let _ = cmd.on_text_input("Above");
        let hex_input = format!("0x{:x}", h_ref.value());
        let typed_res = cmd.on_text_input(&hex_input);
        assert!(matches!(
            typed_res,
            Some(crate::command::CmdResult::NeedPoint)
        ));
        match cmd.on_enter() {
            crate::command::CmdResult::Relaunch(relaunch_cmd, handles) => {
                assert_eq!(relaunch_cmd, format!("DRAWORDER ABOVE {:x}", h_ref.value()));
                assert_eq!(handles, vec![h_hatch]);
                app.tabs[i]
                    .scene
                    .replace_selection(handles.into_iter().collect());
                let _ = app.run_command_line(&relaunch_cmd);
            }
            _ => panic!("Expected Relaunch from typed hex handle"),
        }

        let entries = effective_sort_map(&app);
        let hatch_sort = entries
            .get(&h_hatch.value())
            .copied()
            .unwrap_or(h_hatch.value());
        let ref_sort = entries
            .get(&h_ref.value())
            .copied()
            .unwrap_or(h_ref.value());
        assert!(hatch_sort > ref_sort);
    }

    #[test]
    fn draworder_interactive_without_preselection() {
        use crate::command::CadCommand;

        let mut app = fresh_app();
        let i = app.active_tab;
        let h_line = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let h_hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        // Start command with no pre-selection
        let mut cmd = DrawOrderCommand::new(vec![]);
        assert!(cmd.is_selection_gathering());
        assert!(!cmd.input_kind().wants_text());

        // Gather selection
        let _ = cmd.on_selection_complete(vec![h_hatch]);
        let enter_res = cmd.on_enter();
        assert!(matches!(enter_res, crate::command::CmdResult::NeedPoint));
        assert!(!cmd.is_selection_gathering());
        assert!(cmd.input_kind().wants_text());

        // Choose verb Front
        let res = cmd.on_text_input("F");
        match res {
            Some(crate::command::CmdResult::Relaunch(relaunch_cmd, handles)) => {
                assert_eq!(relaunch_cmd, "DRAWORDER FRONT");
                assert_eq!(handles, vec![h_hatch]);
                app.tabs[i]
                    .scene
                    .replace_selection(handles.into_iter().collect());
                let _ = app.run_command_line(&relaunch_cmd);
            }
            _ => panic!("Expected Relaunch"),
        }

        let entries = effective_sort_map(&app);
        let hatch_sort = entries
            .get(&h_hatch.value())
            .copied()
            .unwrap_or(h_hatch.value());
        let line_sort = entries
            .get(&h_line.value())
            .copied()
            .unwrap_or(h_line.value());
        assert!(hatch_sort > line_sort);
    }

    #[test]
    fn draworder_mode_aliases_route_directly() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let line = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Line(Default::default()));
        let hatch = app.tabs[i]
            .scene
            .add_entity_clone(EntityType::Hatch(Default::default()));

        app.tabs[i]
            .scene
            .replace_selection(std::iter::once(hatch).collect());
        let _ = app.run_command_line("DRAWORDER_FRONT");
        let entries = effective_sort_map(&app);
        assert!(
            entries
                .get(&hatch.value())
                .copied()
                .unwrap_or(hatch.value())
                > entries.get(&line.value()).copied().unwrap_or(line.value())
        );

        app.tabs[i]
            .scene
            .replace_selection(std::iter::once(hatch).collect());
        let _ = app.run_command_line("DRAWORDER_ABOVE");
        assert!(app.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(
                |command| command.name() == "DRAWORDER" && command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())
            ));
    }

    /// Circles of radius 10, one at each `x`, made from the first to the last.
    fn circles(app: &mut OpenCADStudio, at: &[f64]) -> Vec<document::Handle> {
        let i = app.active_tab;
        let circle = |x: &f64| {
            let mut circle = document::entities::Circle::new();
            circle.center = document::types::Vector3::new(*x, 0.0, 0.0);
            circle.radius = 10.0;
            EntityType::Circle(circle)
        };
        at.iter().map(|x| app.tabs[i].scene.add_entity(circle(x))).collect()
    }

    /// The places of `made` in the order they are drawn in, lowest first.
    fn drawn(app: &OpenCADStudio, made: &[document::Handle]) -> Vec<usize> {
        let scene = &app.tabs[app.active_tab].scene;
        space_in_drawing_order(&scene.session.document, scene.interaction_block_handle())
            .iter()
            .filter_map(|handle| made.iter().position(|one| one == handle))
            .collect()
    }

    fn select(app: &mut OpenCADStudio, handles: &[document::Handle]) {
        let i = app.active_tab;
        app.tabs[i].scene.replace_selection(handles.iter().copied().collect());
    }

    #[test]
    fn a_step_passes_the_next_object_that_overlaps() {
        let mut app = fresh_app();
        // 0, 2 and 4 lie on each other, 1 and 3 elsewhere.
        let made = circles(&mut app, &[0.0, 100.0, 5.0, 100.0, 10.0]);
        let steps = |app: &OpenCADStudio| app.tabs[app.active_tab].history.undo_stack.len();
        select(&mut app, &made[..1]);
        let _ = app.run_command_line("DRAWORDER_FORWARD");
        assert_eq!(drawn(&app, &made), [1, 2, 0, 3, 4]);
        // The selection stays, so the next step needs no new one.
        let _ = app.dispatch_command("DRAWORDER W");
        assert_eq!(drawn(&app, &made), [1, 2, 3, 4, 0]);
        let before = steps(&app);
        let _ = app.run_command_line("DRAWORDER_FORWARD");
        assert_eq!(drawn(&app, &made), [1, 2, 3, 4, 0], "in front of all it overlaps");
        assert_eq!(steps(&app), before);

        let _ = app.dispatch_command("DRAWORDER K");
        assert_eq!(drawn(&app, &made), [1, 2, 3, 0, 4]);
        app.undo_active_tab();
        assert_eq!(drawn(&app, &made), [1, 2, 3, 4, 0]);
        for _ in 0..2 {
            let _ = app.run_command_line("DRAWORDER_BACKWARD");
        }
        assert_eq!(drawn(&app, &made), [1, 0, 2, 3, 4]);
    }

    /// Of several objects, those that the passed one lies in front of go past
    /// it together; one that is in front of it already stays where it is.
    #[test]
    fn a_step_of_several_objects_sends_none_of_them_back() {
        let mut app = fresh_app();
        let made = circles(&mut app, &[0.0, 5.0, 100.0, 105.0]);
        select(&mut app, &[made[0], made[3]]);
        let _ = app.run_command_line("DRAWORDER W");
        assert_eq!(drawn(&app, &made), [1, 0, 2, 3]);

        let mut app = fresh_app();
        let made = circles(&mut app, &[0.0, 1.0, 2.0]);
        select(&mut app, &made[..2]);
        let _ = app.run_command_line("DRAWORDER W");
        assert_eq!(drawn(&app, &made), [2, 0, 1]);
    }

    #[test]
    fn a_step_skips_what_is_not_shown() {
        let mut app = fresh_app();
        let i = app.active_tab;
        let made = circles(&mut app, &[0.0, 1.0, 2.0]);
        let document = &mut app.tabs[i].scene.session.document;
        let mut layer = document::tables::Layer::new("OFF");
        layer.flags.off = true;
        document.layers.add(layer).unwrap();
        document.get_entity_mut(made[1]).unwrap().common_mut().layer = "OFF".into();
        select(&mut app, &made[..1]);
        let _ = app.run_command_line("DRAWORDER W");
        assert_eq!(drawn(&app, &made), [1, 2, 0]);
    }

    #[test]
    fn clear_draws_the_objects_in_the_order_they_were_made_in() {
        let mut app = fresh_app();
        let made = circles(&mut app, &[0.0, 1.0, 2.0]);
        select(&mut app, &made[..1]);
        let _ = app.run_command_line("DRAWORDER F");
        assert_eq!(drawn(&app, &made), [1, 2, 0]);
        select(&mut app, &[]);
        let _ = app.run_command_line("DRAWORDER_CLEAR");
        assert_eq!(drawn(&app, &made), [0, 1, 2]);
        app.undo_active_tab();
        assert_eq!(drawn(&app, &made), [1, 2, 0]);
    }

    #[test]
    fn the_prompt_takes_the_steps_and_clear() {
        use crate::command::{CadCommand, CmdResult};
        let handle = document::Handle::new(0x20);
        for word in ["W", "forward", "K", "BACKWARD", "C", "clear"] {
            let answer = DrawOrderCommand::new(vec![handle]).on_text_input(word);
            let Some(CmdResult::Relaunch(line, handles)) = answer else {
                panic!("{word} starts nothing");
            };
            assert_eq!((line, handles), (format!("DRAWORDER {}", word.to_uppercase()), vec![handle]));
        }
    }
}
