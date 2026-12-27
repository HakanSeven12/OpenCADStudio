#[cfg(test)]
use crate::command::SelectionGathering;
use super::*;
use crate::ui::window::alias_editor::AliasMsg;
use crate::ui::window::options::OptionsMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::window::layout_manager::LayoutManagerMsg;
use crate::ui::window::named_parameters::NamedParametersMsg;
use crate::ui::messages::PluginMsg;
use crate::ui::messages::UpdateMsg;
use crate::ui::window::about::AboutMsg;
use crate::ui::messages::ShortcutsPanelMsg;
use crate::ui::messages::SpaceMsg;
use crate::ui::messages::RenderMenuMsg;
use crate::ui::messages::ModalKind;

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["USERI", "USERR"]));

const WIKI_URL: &str = "https://github.com/HakanSeven12/OpenCADStudio/wiki";

/// The wiki page for a help topic: a system variable has a page of its own
/// (`OSMODE-System-Variable`), and so has a registered command (`LINE-Command`;
/// the `-LINE` command-line form and ribbon tokens such as `ARC_3P` share their
/// command's page). Anything else is searched for, and no topic opens the
/// wiki's home page.
fn help_url(topic: Option<&str>) -> String {
    let Some(topic) = topic.map(str::trim).filter(|topic| !topic.is_empty()) else {
        return WIKI_URL.to_string();
    };
    if crate::modules::registry::is_system_variable(topic) {
        return format!("{WIKI_URL}/{}-System-Variable", topic.to_ascii_uppercase());
    }
    let names = crate::app::commands::command_names();
    let registered = |name: &str| names.iter().any(|known| known.eq_ignore_ascii_case(name));
    let bare = topic.trim_start_matches(['-', '\'', '_']);
    let base = [bare.split('_').next().unwrap_or(bare), bare]
        .into_iter()
        .find(|name| registered(name))
        .or_else(|| registered(&format!("-{bare}")).then_some(bare));
    match base {
        Some(name) => format!("{WIKI_URL}/{}-Command", name.to_ascii_uppercase()),
        None => format!(
            "https://github.com/HakanSeven12/OpenCADStudio/search?type=wikis&q={}",
            topic
                .bytes()
                .filter(u8::is_ascii_alphanumeric)
                .map(char::from)
                .collect::<String>()
        ),
    }
}

impl OpenCADStudio {
    /// CUIIMPORT <path>: the shortcuts file is read and parsed off the UI
    /// thread; the shortcuts are loaded when the read ends
    /// ([`Self::finish_shortcuts_import`]).
    pub(in crate::app) fn import_shortcuts_file(&mut self, path: &str) -> Task<Message> {
        self.import_shortcuts_file_with(path, read_shortcuts_file)
    }

    /// [`Self::import_shortcuts_file`] with the reader given, so a test can
    /// give one that panics.
    pub(in crate::app) fn import_shortcuts_file_with(
        &mut self,
        path: &str,
        reader: ShortcutsReader,
    ) -> Task<Message> {
        let path = path.to_string();
        let worker_path = path.clone();
        self.command_line.push_info(&format!("Reading {path}…"));
        crate::app::update::background_task(
            "CUIIMPORT",
            move || reader(&worker_path),
            move |rows| Message::ShortcutsPanel(ShortcutsPanelMsg::ShortcutsFileRead(path, rows)),
        )
    }

    /// Loads the shortcuts of a finished CUIIMPORT read, as the command did
    /// before. Shortcuts belong to the app, not to a drawing.
    pub(in crate::app) fn finish_shortcuts_import(
        &mut self,
        path: &str,
        rows: Result<Vec<(String, String)>, String>,
    ) {
        match rows {
            Ok(rows) => {
                let n = rows.len();
                self.shortcut_editor.shortcut_bindings.extend(rows);
                crate::app::shortcuts::sync_space_dispatch_flag(&self.shortcut_editor.shortcut_bindings);
                self.persist_settings_if_changed();
                self.command_line.push_output(
                    crate::tf!("CUIIMPORT: loaded {n} shortcut(s) from \"{path}\".").as_ref(),
                );
            }
            Err(e) => self
                .command_line
                .push_error(crate::tf!("CUIIMPORT: cannot read \"{path}\": {e}").as_ref()),
        }
    }
}

/// A CUIIMPORT reader: the file's shortcuts (key, command), or why it
/// cannot be read.
type ShortcutsReader = fn(&str) -> Result<Vec<(String, String)>, String>;

/// The CUIIMPORT reader: the file's shortcuts, or why it cannot be read.
fn read_shortcuts_file(path: &str) -> Result<Vec<(String, String)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    Ok(crate::app::shortcuts::parse_shortcut_import(&text).0)
}

#[cfg(test)]
mod cuiimport_read_tests {
    use crate::app::OpenCADStudio;

    fn new_app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    /// CUIIMPORT loads the shortcuts only when the read ends.
    #[test]
    fn the_shortcuts_load_when_the_read_ends() {
        let mut app = new_app();
        let path = std::env::temp_dir().join(format!("ocs-cuiimport-{}.txt", std::process::id()));
        std::fs::write(&path, "# shortcuts\nCTRL+ALT+K LINE\n").expect("write the shortcuts");
        let shown = path.display().to_string();
        let before = app.shortcut_editor.shortcut_bindings.len();
        let task = app.dispatch_command(&format!("CUIIMPORT {shown}"));
        assert_eq!(
            app.shortcut_editor.shortcut_bindings.len(),
            before,
            "nothing during the read"
        );
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(app.shortcut_editor.shortcut_bindings.len(), before + 1);
        assert!(app.command_line.history_plain_text().contains(&format!(
            "CUIIMPORT: loaded 1 shortcut(s) from \"{shown}\"."
        )));
        let _ = std::fs::remove_file(path);
    }

    /// A missing file gives the same error as before.
    #[test]
    fn a_missing_file_is_an_error() {
        let mut app = new_app();
        let task = app.dispatch_command("CUIIMPORT /no/such/shortcuts.txt");
        app.drive_headless_task(task).expect("the read task");
        assert!(app
            .command_line
            .last_error
            .as_deref()
            .is_some_and(|e| e.starts_with("CUIIMPORT: cannot read \"/no/such/shortcuts.txt\"")));
    }

    /// A reader that panics gives an error, and no shortcut changes.
    #[test]
    fn a_reader_panic_is_an_error() {
        let mut app = new_app();
        let before = app.shortcut_editor.shortcut_bindings.clone();
        let task = app.import_shortcuts_file_with("panics.txt", |_| panic!("a reader bug"));
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("CUIIMPORT failed: a reader bug")
        );
        assert_eq!(app.shortcut_editor.shortcut_bindings, before);
    }
}

#[cfg(test)]
mod help_url_tests {
    use super::help_url;

    #[test]
    fn help_opens_the_command_page_or_searches_the_wiki() {
        assert!(help_url(None).ends_with("/wiki"));
        assert!(help_url(Some("LINE")).ends_with("/wiki/LINE-Command"));
        assert!(help_url(Some("-LAYER")).ends_with("/wiki/LAYER-Command"));
        assert!(help_url(Some("ARC_3P")).ends_with("/wiki/ARC-Command"));
        assert!(help_url(Some("-LAYOUT")).ends_with("/wiki/LAYOUT-Command"));
        assert!(help_url(Some("osmode")).ends_with("/wiki/OSMODE-System-Variable"));
        assert!(help_url(Some("NOSUCHTOPIC")).ends_with("search?type=wikis&q=NOSUCHTOPIC"));
    }
}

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

impl OpenCADStudio {

    /// Replace the current layout's user viewports with `rects`
    /// (`cx, cz, width, height`), returning how many were created.
    fn apply_viewport_rects(
        &mut self,
        i: usize,
        rects: &[(f64, f64, f64, f64)],
        label: &str,
    ) -> usize {
        let layout_name = self.tabs[i].scene.session.current_layout.clone();
        let layout_block = self.tabs[i].scene.current_layout_block_handle_pub();
        let to_erase: Vec<document::Handle> = self.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Viewport(vp)
                    if vp.id > 1 && vp.common.owner_handle == layout_block =>
                {
                    Some(vp.common.handle)
                }
                _ => None,
            })
            .collect();
        if to_erase
            .iter()
            .any(|handle| self.tabs[i].scene.is_layer_locked(*handle))
        {
            self.command_line
                .push_error(crate::t!("VPORTS: unlock existing viewport layers first.").as_ref());
            return 0;
        }
        self.push_undo_snapshot(i, label);
        self.tabs[i].scene.erase_entities(&to_erase);
        let layer = self.new_variable_layer(i, "VIEWPORTLAYER");
        let mut created = 0usize;
        for (cx, cy, w, h) in rects {
            let mut vp = document::entities::Viewport::new();
            vp.common.layer = layer.clone();
            vp.center = document::types::Vector3::new(*cx, *cy, 0.0);
            vp.width = *w;
            vp.height = *h;
            vp.id = 2; // re-numbered below
            ocs_model::entities::layout_sheet::show_ucs_icon_at_origin(&mut vp);
            match self.tabs[i]
                .scene
                .session.document
                .add_entity_to_layout(document::EntityType::Viewport(Box::new(vp)), &layout_name)
            {
                Ok(handle) => {
                    self.tabs[i].scene.auto_fit_viewport(handle);
                    created += 1;
                }
                Err(e) => {
                    self.command_line
                        .push_error(crate::tf!("VPORTS: {e}").as_ref());
                }
            }
        }
        let layout_block = self.tabs[i].scene.current_layout_block_handle_pub();
        let mut id_counter = 2_i16;
        let handles: Vec<document::Handle> = self.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Viewport(vp)
                    if vp.id >= 2 && vp.common.owner_handle == layout_block =>
                {
                    Some(vp.common.handle)
                }
                _ => None,
            })
            .collect();
        for h in handles {
            if let Some(document::EntityType::Viewport(vp)) =
                self.tabs[i].scene.session.document.get_entity_mut(h)
            {
                vp.id = id_counter;
                id_counter += 1;
            }
        }
        self.tabs[i].dirty = true;
        created
    }
}

/// Drawing variable holding the saved viewport-configuration names, one per
/// line, so LIST can enumerate them.
const VPORTSCONFIG_INDEX: &str = "VPORTSCONFIGS";

fn vports_config_key(name: &str) -> String {
    format!("VPORTSCONFIG:{}", name.trim().to_uppercase())
}

fn vports_config_names(doc: &document::Document) -> Vec<String> {
    crate::io::drawing_variable(doc, VPORTSCONFIG_INDEX)
        .map(|value| {
            value
                .lines()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn vports_config_remember(doc: &mut document::Document, name: &str) {
    let mut names = vports_config_names(doc);
    if names.iter().any(|n| n.eq_ignore_ascii_case(name.trim())) {
        return;
    }
    names.push(name.trim().to_string());
    crate::io::set_drawing_variable(doc, VPORTSCONFIG_INDEX, &names.join("\n"));
}

fn vports_config_forget(doc: &mut document::Document, name: &str) {
    let names: Vec<String> = vports_config_names(doc)
        .into_iter()
        .filter(|n| !n.eq_ignore_ascii_case(name.trim()))
        .collect();
    crate::io::set_drawing_variable(doc, VPORTSCONFIG_INDEX, &names.join("\n"));
}

/// A paper-per-model scale as the command line shows it: `1:50` or `2.00:1`.
fn viewport_scale_text(scale: f64) -> String {
    if scale.is_finite() && scale > 0.0 && scale < 1.0 {
        format!("1:{:.0}", 1.0 / scale)
    } else if scale.is_finite() && scale > 0.0 {
        format!("{scale:.2}:1")
    } else {
        "?".to_string()
    }
}

fn parse_vport_rects(value: &str) -> Vec<(f64, f64, f64, f64)> {
    value
        .split(';')
        .filter_map(|entry| {
            let mut parts = entry.split(',');
            let rect = (
                parts.next()?.trim().parse::<f64>().ok()?,
                parts.next()?.trim().parse::<f64>().ok()?,
                parts.next()?.trim().parse::<f64>().ok()?,
                parts.next()?.trim().parse::<f64>().ok()?,
            );
            (rect.2 > 0.0 && rect.3 > 0.0).then_some(rect)
        })
        .collect()
}

/// Parse a `VPSCALE` value into a paper-to-model factor (paper units per
/// model unit). Accepts ratios (`1:50`, `2:1`) and bare factors (`0.02`).
///
/// A ratio is a sheet scale, like the standard scales of the list: it is
/// converted with `sheet_unit`, the paper units in one drawing unit
/// ([`crate::scene::Scene::default_scale_unit_factor`]). Left raw, a metre
/// drawing's 1:40 came out a thousand times away from its 1:50. A bare number
/// is the factor itself, as `ZOOM nXP` takes it.
fn parse_viewport_scale(value: &str, sheet_unit: f64) -> Option<f64> {
    let text = value.trim();
    if text.is_empty() || text.eq_ignore_ascii_case("?") {
        return None;
    }
    if let Some((paper, drawing)) = crate::scene::Scene::parse_scale_name_ratio(text) {
        if paper > 0.0 && drawing > 0.0 {
            let factor = paper / drawing * sheet_unit;
            if factor.is_finite() && factor > 0.0 {
                return Some(factor);
            }
        }
    }
    let factor =
        crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Scalar)
            .ok()?;
    if factor > 0.0 {
        Some(factor)
    } else {
        None
    }
}

/// Human-facing report of the scale a viewport is currently displaying at.
fn describe_viewport_scale(scene: &crate::scene::Scene, handle: document::Handle) -> String {
    let Some(factor) = scene.viewport_effective_scale(handle) else {
        return crate::t!("VPSCALE: the viewport is gone.").to_string();
    };
    let named = scene
        .scale_list()
        .into_iter()
        .min_by(|a, b| {
            (a.2 - factor)
                .abs()
                .partial_cmp(&(b.2 - factor).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(name, _, _)| name);
    let at = named
        .map(|name| format!("{name} ({})", viewport_scale_text(factor)))
        .unwrap_or_else(|| format!("custom {}", viewport_scale_text(factor)));
    crate::tf!("VPSCALE: viewport at {at}.").to_string()
}

// ── Draw Order: interactive command ──────────────────────────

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
/// 2. Prompt for verb: `[Above / Under / Front / Back]`.
///    - `Front` / `F`: moves selection to front.
///    - `Back` / `B` / Enter: moves selection to back.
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
                crate::t!("DRAWORDER  [Above / Under / Front / Back] <Back>:").into_owned()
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

impl OpenCADStudio {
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

/// Insert the selected block next to the extremal reference in effective draw
/// order. Renumber the ordered siblings to avoid ties or saturated sort keys.
fn assign_relative_group_keys(
    document: &document::Document,
    block: document::Handle,
    selected: &[document::Handle],
    references: &[document::Handle],
    above: bool,
) -> Option<Vec<(document::Handle, u64)>> {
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

inventory::submit!(crate::command::CommandStart::new(&["CUIEXPORT"], || {
    use crate::command::FreeTextValuePromptCommand;
    Box::new(FreeTextValuePromptCommand::new(
        "CUIEXPORT",
        "CUIEXPORT  file to save shortcuts to:",
    ))
}));

fn start_donate(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.command_line
        .push_info(crate::t!("Opening Patreon page...").as_ref());
    Some(crate::sys::open_url(
        "https://patreon.com/HakanSeven12",
        app.windows.main_window,
    ))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DONATE"],
    start_donate
));

fn start_webversion(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.command_line
        .push_info(crate::t!("Opening OCS Web...").as_ref());
    Some(crate::sys::open_url(
        "https://hakanseven12.github.io/OpenCADStudio/",
        app.windows.main_window,
    ))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["WEBVERSION"],
    start_webversion
));

/// ── DWGPROPS — Drawing Properties dialog ─────────────────────
fn start_dwgprops(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_drawing_properties();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DWGPROPS", "DWGPROP"],
    start_dwgprops
));

fn start_geographiclocation(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_geographic_location();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GEOGRAPHICLOCATION"],
    start_geographiclocation
));

fn start_report(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    // Pre-fill the GitHub issue body with version + platform so
    // reports arrive with the basics already filled in. The rule
    // is `***`: text typed right above a `---` line turns into a
    // Markdown heading.
    let body = format!(
        "<!-- Describe the issue and the steps to reproduce it. -->\n\n\n\
         ***\n- Open CAD Studio: v{}\n- Revision: {} ({}, {})\n- Platform: {}\n",
        env!("OCS_FULL_VERSION"),
        env!("OCS_GIT_REV"),
        env!("OCS_COMMIT_DATE"),
        env!("OCS_BUILD_PROFILE"),
        crate::sys::platform_info(),
    );
    let url = format!(
        "https://github.com/HakanSeven12/OpenCADStudio/issues/new?body={}",
        crate::sys::percent_encode(&body)
    );
    app.command_line
        .push_info(crate::t!("Opening feedback page...").as_ref());
    Some(crate::sys::open_url(&url, app.windows.main_window))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REPORT"],
    start_report
));

fn start_about(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::About(AboutMsg::Open)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ABOUT"],
    start_about
));

/// The user's own commands from the right-click menu, at the
/// cursor: bound to a key, a menu without leaving the drawing.
fn start_popmenu(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    let i = app.active_tab;
    let at = app.tabs[i].scene.selection.borrow().input.last_move_pos;
    let Some(at) = at.filter(|_| !app.menus.context_menu_custom.custom.is_empty()) else {
        app.command_line.push_info(
            crate::t!("POPMENU  Add commands to the right-click menu with its Customize row first.")
                .as_ref(),
        );
        return Some(Task::none());
    };
    {
        let mut sel = app.tabs[i].scene.selection.borrow_mut();
        sel.menu.open(at);
        sel.menu.user = true;
    }
    app.command_line.collapse_overlay_lines();
    app.menus.menu_bar_popup = None;
    app.menus.context_menu_editing = None;
    Some(app.unfocus_widgets())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["POPMENU"],
    start_popmenu
));

/// The check the program makes at start, on request: the notice
/// when a newer release is out, a line saying so when not.
fn start_checkforupdates(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    if cfg!(target_arch = "wasm32") {
        app.command_line
            .push_output(&crate::tr!("view", "web-always-latest"));
        return Some(Task::none());
    }
    app.command_line
        .push_info(&crate::tr!("view", "checking-for-updates"));
    Some(Task::perform(
        crate::app::update::check_for_update(app.disabled_addons()),
        |v0| Message::Update(UpdateMsg::CheckManual(v0)),
    ))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CHECKFORUPDATES"],
    start_checkforupdates
));

fn start_plugins(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::Plugin(PluginMsg::ManagerOpen)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PLUGINS", "PLUGINMANAGER", "APPLOAD"],
    start_plugins
));

fn start_changelog(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.command_line
        .push_info(crate::t!("Opening release notes...").as_ref());
    Some(crate::sys::open_url(
        "https://github.com/HakanSeven12/OpenCADStudio/releases",
        app.windows.main_window,
    ))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CHANGELOG"],
    start_changelog
));

/// ── ALIASEDIT — command-alias editor ───────────────────────────
/// Opens the command-alias table editor (ocad.pgp). Keyboard
/// key-bindings are edited separately via CUI (below).
fn start_aliasedit(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::Alias(AliasMsg::EditorOpen)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ALIASEDIT"],
    start_aliasedit
));

/// ── CUI — keyboard shortcut / key-binding editor ───────────────
fn start_cui(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::Ribbon(RibbonMsg::CustomizeOpen)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CUI"],
    start_cui
));

/// ── OPTIONS / OP — the preferences dialog ──────────────────────
/// Both names were registered for autocomplete but never dispatched,
/// so typing either one answered "Unknown command" and the dialog
/// could only be reached from the button on the start page.
fn start_options(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::Options(OptionsMsg::Open)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["OPTIONS", "OP"],
    start_options
));

fn start_parametersclose(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    if app.tabs[app.active_tab]
        .active_block_edit_session()
        .is_some()
        && app.panels_shown.show_parameters_manager
    {
        return Some(
            app.dock_set_open(crate::ui::dock::PanelId::ParametersManager, false),
        );
    }
    if app.focus_dialog(crate::app::ModalKind::NamedParameters) {
        app.active_modal = None;
        app.named_parameter_editor_rows.clear();
        app.reset_modal_geometry();
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PARAMETERSCLOSE"],
    start_parametersclose
));

/// ── Layout Manager GUI ─────────────────────────────────────────
fn start_layoutmanager(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::LayoutManager(LayoutManagerMsg::Open)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYOUTMANAGER", "LAYOUTPANEL"],
    start_layoutmanager
));

/// How far the model's plan view is turned, in radians as VIEWTWIST counts
/// them; 0 for a view that is not a plan view.
pub(super) fn plan_twist(scene: &crate::scene::Scene) -> f64 {
    let camera = scene.view_state.camera.borrow();
    let plan = (camera.rotation * glam::Vec3::Z).z > 1.0 - 1e-6;
    let twist = -f64::from(camera.roll());
    // The camera keeps the turn in single precision: no turn reads as none.
    if plan && twist.abs() > 1e-6 {
        twist
    } else {
        0.0
    }
}

/// ── Layout / viewport ──────────────────────────────────────────
fn start_mview(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::layout::mview::MviewCommand;
    if app.tabs[i].scene.session.current_layout == "Model" {
        let mut layouts = app.tabs[i].scene.layout_names();
        layouts.retain(|name| name != "Model");
        if layouts.is_empty() {
            app.command_line
                .push_error(crate::t!("MVIEW: switch to a paper space layout first.").as_ref());
        } else {
            let new_cmd = MviewCommand::from_model(layouts, plan_twist(&app.tabs[i].scene));
            app.command_line.push_info(&new_cmd.prompt());
            app.tabs[i].active_cmd = Some(Box::new(new_cmd));
        }
    } else {
        let scene = &app.tabs[i].scene;
        let layout = scene.session.current_layout.clone();
        let views = scene.session.document.views.iter().cloned().collect();
        let new_cmd = MviewCommand::new(layout, scene.mview_paper_bounds(), views)
            .with_scales(scene.mview_scales(), scene.default_scale_unit_factor());
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MVIEW"],
    start_mview
));

/// MVSETUP — sheet border in model space, viewports on a layout.
fn start_mvsetup(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let scene = &mut app.tabs[i].scene;
    let target = (scene.session.current_layout == "Model").then(|| {
        scene
            .layout_names()
            .into_iter()
            .find(|name| name != "Model")
            .unwrap_or_else(|| "Layout1".to_string())
    });
    // The sheet MVSETUP lays viewports out on: the layout it
    // switches to from model space, or the current one.
    let current = target
        .clone()
        .map(|name| std::mem::replace(&mut scene.session.current_layout, name));
    let paper_bounds = scene
        .printable_area_limits()
        .or_else(|| scene.paper_limits())
        .unwrap_or(((0.0, 0.0), (297.0, 210.0)));
    if let Some(current) = current {
        scene.session.current_layout = current;
    }
    use crate::modules::layout::mvsetup::MvsetupCommand;
    let command = MvsetupCommand::new(target, paper_bounds);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MVSETUP"],
    start_mvsetup
));

/// ── ALIGNSPACE — line a viewport's view up with the sheet: model
/// points picked inside the viewport land on paper points
/// picked on the sheet (#3132).
fn start_alignspace(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let scene = &app.tabs[i].scene;
    if scene.session.current_layout == "Model" {
        app.command_line.push_error(
            crate::t!("ALIGNSPACE: switch to a paper layout first.").as_ref(),
        );
        return Some(Task::none());
    }
    let viewport = scene
        .session.active_viewport
        .or_else(|| {
            scene.session.selection_set.selected.iter().copied().find(|handle| {
                // The sheet viewport is told by the layout's stored order, not
                // by its number: some drawings number it 2.
                matches!(
                    scene.session.document.get_entity(*handle),
                    Some(document::EntityType::Viewport(_))
                ) && !scene.is_sheet_viewport_handle(*handle)
            })
        })
        .or_else(|| scene.first_user_viewport());
    let Some(viewport) = viewport.filter(|&vp| {
        scene.viewport_frame(vp).is_some_and(|frame| !frame.locked)
    }) else {
        app.command_line.push_error(
            crate::t!("ALIGNSPACE: no unlocked plan-view viewport to align.")
                .as_ref(),
        );
        return Some(Task::none());
    };
    use crate::modules::layout::alignspace::AlignSpacePointsCommand;
    let command = AlignSpacePointsCommand::model();
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    app.pending.alignspace_pending = Some((viewport, Vec::new()));
    if app.tabs[i].scene.session.active_viewport != Some(viewport) {
        app.viewport_switch_keeps_command = true;
        return Some(Task::done(Message::Space(SpaceMsg::EnterViewport(viewport))));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ALIGNSPACE"],
    start_alignspace
));

/// ── MSPACE / PSPACE ───────────────────────────────────────────
/// They switch at once: what follows on the same line draws in the new space.
fn start_mspace(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.update(Message::Space(SpaceMsg::MspaceCommand)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MSPACE"],
    start_mspace
));

fn start_pspace(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.update(Message::Space(SpaceMsg::PspaceCommand)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PSPACE"],
    start_pspace
));

/// ── VPMAX / VPMIN — enlarge the active viewport and put it back ──
/// The viewport grows to the printable area at its scale, with the model
/// where it was on the sheet (in a perspective view, the target's plane),
/// and VPMAX works inside it; a viewport clipped by a polygon shows the
/// whole area meanwhile. VPMIN puts back its rectangle, its clipping, its
/// whole view and its annotation scale and returns to the sheet. Both drop
/// the selection, as a change of space does. Each drawing keeps its own.
fn start_vpmax(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    maximize_viewport(app, i, None)
}

/// Maximizes the viewport the cursor works in, else `picked`, else the
/// layout's first one.
pub(in crate::app) fn maximize_viewport(
    app: &mut OpenCADStudio,
    i: usize,
    picked: Option<document::Handle>,
) -> Option<Task<Message>> {
    if app.tabs[i].scene.session.current_layout == "Model" {
        app.command_line
            .push_error(crate::t!("VPMAX: switch to a paper layout first.").as_ref());
        return Some(Task::none());
    }
    // A viewport maximized in a layout since deleted, or taken away by an
    // undo, no longer holds VPMAX back.
    let tab = &mut app.tabs[i];
    if tab
        .vpmax_state
        .as_ref()
        .is_some_and(|saved| !saved.is_live(&tab.scene.session.document))
    {
        tab.vpmax_state = None;
    }
    if app.tabs[i].vpmax_state.is_some() {
        app.command_line
            .push_error(crate::t!("VPMAX: a viewport is already maximized.").as_ref());
        return Some(Task::none());
    }
    let scene = &app.tabs[i].scene;
    let Some((layout, _)) = scene
        .session
        .find_layout(|name| name == scene.session.current_layout)
    else {
        app.command_line
            .push_error(crate::t!("VPMAX: switch to a paper layout first.").as_ref());
        return Some(Task::none());
    };
    let active = scene.session.active_viewport;
    let Some(handle) = active.or(picked).or_else(|| scene.first_user_viewport()) else {
        app.command_line.push_error(
            crate::t!("VPMAX: this layout has no viewport to maximize.").as_ref(),
        );
        return Some(Task::none());
    };
    let Some(document::EntityType::Viewport(vp)) = scene.session.document.get_entity(handle)
    else {
        app.command_line
            .push_error(crate::t!("VPMAX: the active viewport is gone.").as_ref());
        return Some(Task::none());
    };
    // VPMIN puts back the viewport as it is now.
    let before = vp.clone();
    let annotation_scale = scene.session.document.viewport_annotation_scale(handle);
    // Work inside the viewport, entered as a double click enters it, which
    // first pins a view that frames itself, so its scale is the one shown.
    // From inside, what the cursor marked over the old rectangle goes, and
    // the view is pinned again: an undo inside the viewport may have put
    // back one that the sheet frames by itself.
    let task = if active == Some(handle) {
        app.reset_space_interaction_state();
        app.tabs[i].scene.normalize_active_viewport_view();
        Task::none()
    } else {
        app.update_space(SpaceMsg::EnterViewport(handle))
    };
    // Entering keeps the selection for a command that goes on in the
    // viewport; VPMAX has none, so nothing stays selected.
    app.tabs[i].scene.session.deselect_all();
    app.refresh_properties();
    let scene = &app.tabs[i].scene;
    let Some(document::EntityType::Viewport(vp)) = scene.session.document.get_entity(handle) else {
        return Some(task);
    };
    let scale =
        crate::scene::vp_effective_scale(vp.custom_scale, vp.view_height, vp.height);
    let ((x0, y0), (x1, y1)) = scene
        .printable_area_limits()
        .unwrap_or(((0.0, 0.0), (297.0, 210.0)));
    let (uw, uh) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
    let center = document::types::Vector3::new(x0 + uw / 2.0, y0 + uh / 2.0, 0.0);
    // A viewport clipped by a polygon shows the whole printable area while
    // maximized; VPMIN clips it again.
    if let Some(document::EntityType::Viewport(vp)) =
        app.tabs[i].scene.session.document.get_entity_mut(handle)
    {
        vp.status.non_rectangular_clipping = false;
    }
    app.tabs[i]
        .scene
        .resize_viewport_keeping_model(handle, center, uw, uh);
    app.tabs[i].scene.epochs.camera_generation += 1;
    app.tabs[i].vpmax_state = Some(crate::app::VpMaxState {
        layout,
        handle,
        viewport: before,
        annotation_scale,
        scale,
    });
    app.command_line.push_output(
        crate::tf!(
            "VPMAX: viewport maximized to {uw:.1}×{uh:.1} at scale {}.",
            viewport_scale_text(scale)
        )
        .as_ref(),
    );
    Some(task)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPMAX", "-VPMAX"],
    start_vpmax
));

/// Back on the sheet, as PSPACE returns to it. Leaving the viewport drops
/// what the cursor marked; already on the sheet, that goes here.
fn return_to_the_sheet(app: &mut OpenCADStudio, i: usize) -> Task<Message> {
    if app.tabs[i].scene.session.active_viewport.is_none() {
        app.reset_space_interaction_state();
    }
    app.update_space(SpaceMsg::ExitViewport)
}

fn start_vpmin(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    let tab = &app.tabs[i];
    let Some(saved) = tab.vpmax_state.as_ref() else {
        app.command_line
            .push_error(crate::t!("VPMIN: no viewport is maximized.").as_ref());
        return Some(Task::none());
    };
    let session = &tab.scene.session;
    let live = saved.is_live(&session.document);
    let in_its_layout = session
        .find_layout(|name| name == session.current_layout)
        .is_some_and(|(layout, _)| layout == saved.layout);
    if live && !in_its_layout {
        let name = match session.document.objects.get(&saved.layout) {
            Some(document::objects::ObjectType::Layout(layout)) => layout.name.clone(),
            _ => String::new(),
        };
        app.command_line.push_error(
            crate::tf!(
                "VPMIN: return to layout '{}' before restoring the viewport.",
                name
            )
            .as_ref(),
        );
        return Some(Task::none());
    }
    let Some(saved) = app.tabs[i].vpmax_state.take() else {
        return Some(Task::none());
    };
    let viewport = if live {
        app.tabs[i]
            .scene
            .session
            .document
            .get_entity_mut(saved.handle)
    } else {
        None
    };
    let Some(document::EntityType::Viewport(vp)) = viewport else {
        // An undo took the viewport away, or its layout went. In its layout
        // VPMIN still ends on the sheet.
        app.command_line
            .push_error(crate::t!("VPMIN: the maximized viewport is gone.").as_ref());
        let task = if in_its_layout {
            return_to_the_sheet(app, i)
        } else {
            Task::none()
        };
        return Some(task);
    };
    // The rectangle and the whole view as they were before VPMAX: what was
    // zoomed, panned, turned or clipped while maximized goes, and the rest
    // (lock, frozen layers) stays as it is now.
    let before = &saved.viewport;
    vp.center = before.center;
    vp.width = before.width;
    vp.height = before.height;
    vp.view_target = before.view_target;
    vp.view_center = before.view_center;
    vp.view_height = before.view_height;
    vp.custom_scale = before.custom_scale;
    vp.view_direction = before.view_direction;
    vp.twist_angle = before.twist_angle;
    vp.lens_length = before.lens_length;
    vp.front_clip_z = before.front_clip_z;
    vp.back_clip_z = before.back_clip_z;
    vp.status.perspective = before.status.perspective;
    vp.status.non_rectangular_clipping = before.status.non_rectangular_clipping;
    vp.status.front_clipping = before.status.front_clipping;
    vp.status.back_clipping = before.status.back_clipping;
    vp.status.front_clip_not_at_eye = before.status.front_clip_not_at_eye;
    // A scale picked while maximized also named the annotation scale, which
    // goes back with the scale. A scale deleted meanwhile is not named again.
    let doc = &mut app.tabs[i].scene.session.document;
    if doc.viewport_annotation_scale(saved.handle) != saved.annotation_scale {
        let scale = saved.annotation_scale.filter(|scale| {
            matches!(
                doc.objects.get(scale),
                Some(document::objects::ObjectType::Scale(_))
            )
        });
        match scale {
            Some(scale) => doc.set_viewport_annotation_scale(saved.handle, scale),
            None => {
                if let Some(record) =
                    doc.xrecord_mut(saved.handle, "ASDK_XREC_ANNOTATION_SCALE_INFO")
                {
                    // Also drops the record's DWG reference to the scale.
                    record.remove_by_code(340);
                }
            }
        }
    }
    app.tabs[i].scene.notify_viewport_changed(saved.handle);
    app.tabs[i].scene.epochs.camera_generation += 1;
    app.tabs[i].dirty = true;
    let task = return_to_the_sheet(app, i);
    app.command_line.push_output(
        crate::tf!(
            "VPMIN: viewport restored to {:.1}×{:.1} at scale {}.",
            before.width,
            before.height,
            viewport_scale_text(saved.scale)
        )
        .as_ref(),
    );
    Some(task)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPMIN", "-VPMIN"],
    start_vpmin
));

impl OpenCADStudio {
    /// Put back, as VPMIN does, the viewport VPMAX maximized in drawing `i`
    /// when it is maximized in the layout on screen; `None` when there is no
    /// such viewport. For work on the sheet that the maximized viewport would
    /// get wrong: what it changes stays when VPMIN later puts back the
    /// viewport, and an undo would give back the maximized one.
    pub(in crate::app) fn put_back_maximized_viewport(
        &mut self,
        i: usize,
    ) -> Option<Task<Message>> {
        let tab = &self.tabs[i];
        let saved = tab.vpmax_state.as_ref()?;
        let session = &tab.scene.session;
        let here = saved.is_live(&session.document)
            && session
                .find_layout(|name| name == session.current_layout)
                .is_some_and(|(layout, _)| layout == saved.layout);
        if !here {
            return None;
        }
        start_vpmin(self, "VPMIN", i)
    }
}

/// ── VPCLIP — clip a viewport by a boundary, or delete its clip ──
/// A viewport maximized in the layout goes back first, as VPMIN puts it
/// back: the boundary is drawn over the viewport as it stays on the sheet,
/// Delete is offered for the clip it had, and an undo takes back only the
/// clip.
fn start_vpclip(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let restored = app.put_back_maximized_viewport(i);
    let command = crate::modules::layout::mview::MviewCommand::vpclip_select();
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    let task = app.finish_dispatch(command_text);
    Some(match restored {
        Some(restored) => Task::batch([restored, task]),
        None => task,
    })
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPCLIP"],
    start_vpclip
));

/// ── VPLAYER — per-viewport layer freeze/thaw ──────────────────
fn start_vplayer(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let scene = &app.tabs[i].scene;
    if scene.session.current_layout == "Model" {
        app.command_line.push_error(
            crate::t!("VPLAYER: switch to a paper space layout first.").as_ref(),
        );
    } else if scene.session.active_viewport.is_none() {
        app.command_line.push_error(
            crate::t!("VPLAYER: enter a viewport first (double-click or MS).").as_ref(),
        );
    } else {
        use crate::modules::layout::vplayer::VplayerCommand;
        let vp_handle = scene.session.active_viewport.unwrap();
        // Collect current frozen layer names for display.
        let frozen_names: Vec<String> = {
            if let Some(document::EntityType::Viewport(vp)) =
                scene.session.document.get_entity(vp_handle)
            {
                vp.frozen_layers
                    .iter()
                    .filter_map(|h| {
                        scene
                            .session.document
                            .layers
                            .iter()
                            .find(|l| l.handle == *h)
                            .map(|l| l.name.clone())
                    })
                    .collect()
            } else {
                vec![]
            }
        };
        if frozen_names.is_empty() {
            app.command_line.push_info(
                crate::t!("VPLAYER: no frozen layers in active viewport.").as_ref(),
            );
        } else {
            app.command_line.push_info(
                crate::tf!("VPLAYER: frozen layers: {}", frozen_names.join(", "))
                    .as_ref(),
            );
        }
        let new_cmd = VplayerCommand::new(vp_handle);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPLAYER"],
    start_vplayer
));

/// ── Draw Order ────────────────────────────────────────────────
/// TEXTTOFRONT / TEXTTOBACK — move every text and dimension object to
/// the front (or back) of the draw order via the DRAWORDER machinery.
fn start_texttofront(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let to_front = cmd.ends_with("FRONT");
    let block_handle = app.tabs[i].scene.interaction_block_handle();
    let handles: rustc_hash::FxHashSet<document::Handle> = app.tabs[i]
        .scene
        .session.document
        .entities()
        .filter(|e| {
            let c = e.common();
            (c.owner_handle == block_handle || c.owner_handle.is_null())
                && matches!(
                    e,
                    document::EntityType::Text(_)
                        | document::EntityType::MText(_)
                        | document::EntityType::Dimension(_)
                )
        })
        .map(|e| e.common().handle)
        .collect();
    if handles.is_empty() {
        app.command_line
            .push_info(crate::tf!("{cmd}: no text or dimension objects.").as_ref());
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

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TEXTTOFRONT", "TEXTTOBACK"],
    start_texttofront
));

fn start_draworder_front(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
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
        let primitive = if cmd == "DRAWORDER_FRONT" {
            "DRAWORDER FRONT"
        } else {
            "DRAWORDER BACK"
        };
        return Some(app.apply_cmd_result(crate::command::CmdResult::Relaunch(
            primitive.to_string(),
            selected,
        )));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &[
        "DRAWORDER_FRONT",
        "DRAWORDER_BACK",
        "DRAWORDER_ABOVE",
        "DRAWORDER_UNDER"
    ],
    start_draworder_front
));

/// CUIEXPORT <path> — write the keyboard-shortcut customizations
/// (the drawing-independent CUI data) to a plain "KEY COMMAND" file.
fn start_cuiexport_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let path = cmd.trim_start_matches("CUIEXPORT").trim();
    if path.is_empty() {
        app.command_line.push_error(
            crate::t!(
                "Usage: CUIEXPORT <path> — save the keyboard shortcuts to a file."
            )
            .as_ref(),
        );
        return Some(Task::none());
    }
    let mut keys: Vec<(&String, &String)> = app.shortcut_editor.shortcut_bindings.iter().collect();
    keys.sort_by(|a, b| a.0.cmp(b.0));
    let text: String = keys.iter().map(|(k, v)| format!("{k} {v}\n")).collect();
    let count = app.shortcut_editor.shortcut_bindings.len();
    match std::fs::write(path, text) {
        Ok(()) => app.command_line.push_output(
            crate::tf!("CUIEXPORT: wrote {count} shortcut(s) to \"{path}\".").as_ref(),
        ),
        Err(e) => app
            .command_line
            .push_error(crate::tf!("CUIEXPORT: cannot write \"{path}\": {e}").as_ref()),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CUIEXPORT ",
    start: start_cuiexport_args,
});

fn start_vpscale_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let value = cmd
        .strip_prefix("VPSCALE")
        .map(|rest| rest.trim().to_string())
        .unwrap_or_default();
    let scene = &app.tabs[i].scene;
    if scene.session.current_layout == "Model" {
        app.command_line
            .push_error(crate::t!("VPSCALE: switch to a paper layout first.").as_ref());
    } else {
        let target = scene
            .session.selection_set.selected
            .iter()
            .copied()
            .find(|handle| {
                // The sheet viewport is told by the layout's stored order, not
                // by its number: some drawings number it 2.
                matches!(
                    scene.session.document.get_entity(*handle),
                    Some(document::EntityType::Viewport(_))
                ) && !scene.is_sheet_viewport_handle(*handle)
            })
            .or_else(|| scene.layout_viewport_handles().into_iter().next());
        let Some(target) = target else {
            app.command_line.push_error(
                crate::t!("VPSCALE: no layout viewport to scale.").as_ref(),
            );
            return Some(Task::none());
        };
        if value.is_empty() || value == "?" {
            let report = describe_viewport_scale(&app.tabs[i].scene, target);
            app.command_line.push_output(&report);
            return Some(Task::none());
        }
        // A named scale in the drawing's own list wins; otherwise
        // accept a ratio (1:40), a sheet scale like the standard
        // ones, or a bare paper/model factor. Either goes through
        // the same path ZOOM nXP uses.
        // The picker exposes effective viewport factors, whereas
        // scale_ratio intentionally exposes the drawing's raw
        // paper/drawing units for page setups.
        let factor = scene
            .scale_list()
            .into_iter()
            .find(|(name, _, _)| name.eq_ignore_ascii_case(&value))
            .map(|(_, _, factor)| factor)
            .or_else(|| {
                parse_viewport_scale(&value, scene.default_scale_unit_factor())
            });
        let applied = factor
            .map(|factor| {
                app.tabs[i]
                    .scene
                    .set_viewport_scale_factor_for(target, factor)
            })
            .unwrap_or(false);
        if applied {
            app.push_undo_snapshot(i, "VPSCALE");
            app.tabs[i].dirty = true;
            let report = describe_viewport_scale(&app.tabs[i].scene, target);
            app.command_line.push_output(&report);
        } else {
            app.command_line.push_error(
                crate::tf!("VPSCALE: cannot apply '{value}' (locked viewport or unknown scale).")
                    .as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "VPSCALE ",
    start: start_vpscale_args,
});

fn start_vplock_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let value = cmd
        .strip_prefix("VPLOCK")
        .map(|rest| rest.trim().to_ascii_uppercase())
        .unwrap_or_default();
    let scene = &app.tabs[i].scene;
    if scene.session.current_layout == "Model" {
        app.command_line
            .push_error(crate::t!("VPLOCK: switch to a paper layout first.").as_ref());
    } else {
        let target = scene
            .session.selection_set.selected
            .iter()
            .copied()
            .find(|handle| {
                // The sheet viewport is told by the layout's stored order, not
                // by its number: some drawings number it 2.
                matches!(
                    scene.session.document.get_entity(*handle),
                    Some(document::EntityType::Viewport(_))
                ) && !scene.is_sheet_viewport_handle(*handle)
            })
            .or_else(|| scene.layout_viewport_handles().into_iter().next());
        let Some(target) = target else {
            app.command_line
                .push_error(crate::t!("VPLOCK: no layout viewport to lock.").as_ref());
            return Some(Task::none());
        };
        let current = matches!(
            scene.session.document.get_entity(target),
            Some(document::EntityType::Viewport(vp)) if vp.status.locked
        );
        let next = match value.as_str() {
            "" | "TOGGLE" => Some(!current),
            "ON" | "YES" | "1" => Some(true),
            "OFF" | "NO" | "0" => Some(false),
            "?" => None,
            _ => {
                app.command_line.push_error(
                    crate::t!("VPLOCK: expected ON, OFF or TOGGLE.").as_ref(),
                );
                return Some(Task::none());
            }
        };
        if let Some(next) = next {
            app.push_undo_snapshot(i, "VPLOCK");
            if let Some(document::EntityType::Viewport(vp)) =
                app.tabs[i].scene.session.document.get_entity_mut(target)
            {
                vp.status.locked = next;
            }
            app.tabs[i].dirty = true;
            app.command_line.push_output(&crate::tf!(
                "VPLOCK: viewport display {}.",
                if next { "locked" } else { "unlocked" }
            ));
        } else {
            app.command_line.push_output(&crate::tf!(
                "VPLOCK: viewport is {}.",
                if current { "locked" } else { "unlocked" }
            ));
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "VPLOCK ",
    start: start_vplock_args,
});

fn start_draworder_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let parts: Vec<&str> = cmd.split_whitespace().collect();
    let option = parts.get(1).unwrap_or(&"").to_uppercase();
    let i = app.active_tab;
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
                crate::t!("Usage: DRAWORDER F|FRONT | B|BACK | A|ABOVE <handle> | U|UNDER <handle>").as_ref()
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DRAWORDER ",
    start: start_draworder_args,
});

/// VISUALSTYLES <name> — put the active viewport in one of the seven
/// render modes. The style-definition manager is not modelled.
fn start_visualstyles_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::view::visual_style;
    let name = cmd.strip_prefix("VISUALSTYLES").unwrap_or("").trim();
    match visual_style::mode_for_keyword(name) {
        Some(mode) => return Some(Task::done(Message::RenderMenu(RenderMenuMsg::SetRenderMode(mode)))),
        // Listed from the table, so the names offered are the names
        // that work.
        None => app
            .command_line
            .push_info(crate::t!(visual_style::keyword_prompt()).as_ref()),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "VISUALSTYLES ",
    start: start_visualstyles_args,
});

/// The command a dialog belongs to, for its help page.
fn dialog_help_topic(kind: ModalKind) -> Option<&'static str> {
    Some(match kind {
        ModalKind::Options => "OPTIONS",
        ModalKind::Aliases => "ALIASEDIT",
        ModalKind::Shortcuts => "SHORTCUTS",
        ModalKind::Filter => "FILTER",
        ModalKind::QuickSelect => "QSELECT",
        ModalKind::LayerStateManager | ModalKind::LayerStateEditor => "LAYERSTATE",
        ModalKind::LayerTranslator => "LAYTRANS",
        ModalKind::DrawingUnits => "UNITS",
        ModalKind::PlanSheets => "PLANSHEETS",
        ModalKind::TitleBlock => "TITLEBLOCK",
        ModalKind::TitlePlace => "TITLEBLOCKPLACE",
        ModalKind::TitleSheets => "TITLEBLOCKMANAGE",
        ModalKind::RibbonCustomize => "CUI",
        ModalKind::BlockDefinition => "BLOCK",
        ModalKind::PdfAttach => "PDFATTACH",
        ModalKind::PointCloudAttach => "POINTCLOUDATTACH",
        ModalKind::XrefAttach => "XATTACH",
        ModalKind::WriteBlock => "WBLOCK",
        ModalKind::GeometricTolerance => "TOLERANCE",
        ModalKind::AttDef => "ATTDEF",
        ModalKind::AttMan => "BATTMAN",
        ModalKind::Field => "FIELD",
        ModalKind::DraftingSettings => "DSETTINGS",
        ModalKind::Plot | ModalKind::PlotPreview => "PLOT",
        ModalKind::PrintAll => "PUBLISH",
        ModalKind::MultiPlot => "PUBLISH",
        ModalKind::LayoutManager => "PAGESETUP",
        ModalKind::TextStyle => "STYLE",
        ModalKind::TableStyle => "TABLESTYLE",
        ModalKind::MlStyle => "MLSTYLE",
        ModalKind::MLeaderStyle => "MLEADERSTYLE",
        ModalKind::DimStyle => "DIMSTYLE",
        ModalKind::LinetypeManager => "LINETYPE",
        ModalKind::Rename => "RENAME",
        ModalKind::Purge => "PURGE",
        ModalKind::DrawingProperties => "DWGPROPS",
        ModalKind::GeographicLocation => "GEOGRAPHICLOCATION",
        ModalKind::ReviewNote => "REVIEWNOTE",
        ModalKind::ViewTemplates => "VIEWTEMPLATE",
        ModalKind::SelectSimilarSettings => "SELECTSIMILAR",
        ModalKind::FindReplace => "FIND",
        ModalKind::Overkill => "OVERKILL",
        ModalKind::ArrayClassic => "ARRAYCLASSIC",
        ModalKind::ConformSurface => "CONFORMSURFACE",
        ModalKind::CompositeSurface => "CREATECOMPOSITESURFACE",
        ModalKind::SurfaceElevations => "SURFACEELEVATIONS",
        ModalKind::ShrinkWrap => "SHRINKWRAP",
        ModalKind::SurfaceOffset => "SURFACEOFFSET",
        ModalKind::CutFillMap => "CUTFILLMAP",
        ModalKind::ChangeElevation => "CHANGEELEVATION",
        ModalKind::CorridorProperties => "EDITCORRIDORPROPERTIES",
        ModalKind::CorridorSection => "VIEWEDITCORRIDORSECTION",
        ModalKind::SectionVolumes => "SECTIONVOLUMES",
        ModalKind::SectionSheets => "SECTIONSHEETS",
        ModalKind::ConformString => "CONFORMSTRING",
        ModalKind::ExtendGrade => "EXTENDGRADE",
        ModalKind::AlignmentReport => "ALIGNMENTREPORT",
        ModalKind::ConformDrainage => "CONFORMDRAINAGE",
        ModalKind::McExport => "MCEXPORT",
        ModalKind::ConformPoint => "CONFORMPOINT",
        ModalKind::PointStyle => "PTYPE",
        ModalKind::AttributeEditor => "EATTEDIT",
        ModalKind::VisualStyles => "VISUALSTYLES",
        ModalKind::ScaleManager => "SCALELISTEDIT",
        ModalKind::InsertTable => "TABLE",
        ModalKind::DataLinkManager => "DATALINK",
        ModalKind::DataExtraction => "DATAEXTRACTION",
        ModalKind::Spell => "SPELL",
        ModalKind::Txt2MtxtSettings => "TXT2MTXT",
        ModalKind::MatchPropSettings => "MATCHPROP",
        ModalKind::PluginManager => "PLUGINS",
        _ => return None,
    })
}

impl OpenCADStudio {
    /// What F1 / HELP without a name is about: the dialog that is up, else the
    /// running command, else the command or variable name typed on the
    /// command line, else the focused tool window. `None` opens the help
    /// home page.
    pub(in crate::app) fn help_context(&self) -> Option<String> {
        if let Some(topic) = self.active_modal.and_then(dialog_help_topic) {
            return Some(topic.to_string());
        }
        if let Some(command) = self.tabs[self.active_tab].active_cmd.as_ref() {
            return Some(command.name().to_string());
        }
        if let Some(typed) = self.command_line.input.split_whitespace().next() {
            let typed = typed.to_ascii_uppercase();
            return Some(self.resolve_alias(&typed).unwrap_or(typed));
        }
        self.tool_ui
            .tool_focus
            .and_then(dialog_help_topic)
            .map(str::to_string)
    }

    /// Opens the help page of `topic` (the home page for `None`).
    pub(in crate::app) fn open_help(&mut self, topic: Option<&str>) -> Task<Message> {
        let url = help_url(topic);
        self.command_line
            .push_info(crate::tf!("Opening help: {}", url).as_ref());
        crate::sys::open_url(&url, self.windows.main_window)
    }
}

/// HELP opens the wiki; without a name (F1, which runs transparently) it
/// opens the page of what is in hand ([`OpenCADStudio::help_context`]), and
/// `HELP <name>` opens the page of a command or alias, or searches the wiki.
fn start_help_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let topic = match command_text.strip_prefix("HELP").map(str::trim) {
        Some(name) if !name.is_empty() => {
            let name = name.to_ascii_uppercase();
            Some(app.resolve_alias(&name).unwrap_or(name))
        }
        _ => app.help_context(),
    };
    Some(app.open_help(topic.as_deref()))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["HELP"],
    start_help_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "HELP ",
    start: start_help_args,
});

fn start_useri_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let is_real = cmd.starts_with("USERR");
    let rest = if is_real {
        cmd.trim_start_matches("USERR").trim()
    } else {
        cmd.trim_start_matches("USERI").trim()
    };
    let parts: Vec<&str> = rest.splitn(2, ' ').collect();
    let slot: Option<usize> = parts.first().and_then(|s| s.parse().ok());
    let value = parts.get(1).copied().unwrap_or("").trim();
    let i = app.active_tab;
    let h = &mut app.tabs[i].scene.session.document.header;
    match (slot, value, is_real) {
        (Some(n @ 1..=5), v, true) => {
            if let Ok(val) = v.parse::<f64>() {
                match n {
                    1 => h.user_real1 = val,
                    2 => h.user_real2 = val,
                    3 => h.user_real3 = val,
                    4 => h.user_real4 = val,
                    _ => h.user_real5 = val,
                }
                app.tabs[i].dirty = true;
                app.command_line
                    .push_output(crate::tf!("USERR{n} = {val}").as_ref());
            } else {
                app.command_line
                    .push_error(crate::t!("Usage: USERR <1-5> <real>").as_ref());
            }
        }
        (Some(n @ 1..=5), v, false) => {
            if let Ok(val) = v.parse::<i16>() {
                match n {
                    1 => h.user_int1 = val,
                    2 => h.user_int2 = val,
                    3 => h.user_int3 = val,
                    4 => h.user_int4 = val,
                    _ => h.user_int5 = val,
                }
                app.tabs[i].dirty = true;
                app.command_line
                    .push_output(crate::tf!("USERI{n} = {val}").as_ref());
            } else {
                app.command_line
                    .push_error(crate::t!("Usage: USERI <1-5> <integer>").as_ref());
            }
        }
        _ => app.command_line.push_error(
            crate::t!("Usage: USERI <1-5> <int> | USERR <1-5> <real>").as_ref(),
        ),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "USERI ",
    start: start_useri_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "USERR ",
    start: start_useri_args,
});

fn start_cuiimport_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let path = cmd
        .trim_start_matches("CUIIMPORT")
        .trim_start_matches("CUILOAD")
        .trim();
    if path.is_empty() {
        app.command_line.push_error(
            crate::t!("Usage: CUIIMPORT <path> — load keyboard shortcuts from a file.")
                .as_ref(),
        );
        return Some(Task::none());
    }
    Some(app.import_shortcuts_file(path))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CUIIMPORT ",
    start: start_cuiimport_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CUILOAD ",
    start: start_cuiimport_args,
});

/// ── Keyboard Shortcuts panel ──────────────────────────────────
fn start_shortcuts_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let raw_rest = cmd.trim_start_matches("SHORTCUTS").trim();
    let parts: Vec<&str> = raw_rest.splitn(3, ' ').collect();
    let sub = parts.first().map(|s| s.to_uppercase()).unwrap_or_default();
    match sub.as_str() {
        "" | "LIST" | "?" => {
            return Some(Task::done(Message::ShortcutsPanel(ShortcutsPanelMsg::Open)));
        }
        "SET" | "S" => {
            // SHORTCUTS SET <key> <command>
            // e.g. SHORTCUTS SET CTRL+D DIST
            let key = parts.get(1).map(|s| s.to_uppercase()).unwrap_or_default();
            let cmd_str = parts.get(2).map(|s| s.to_uppercase()).unwrap_or_default();
            if key.is_empty() || cmd_str.is_empty() {
                app.command_line.push_error(crate::t!("Usage: SHORTCUTS SET <key> <command>  e.g. SHORTCUTS SET CTRL+D DIST").as_ref());
            } else {
                let key = crate::app::shortcuts::normalize_key(&key);
                if key.is_empty() {
                    app.command_line.push_error(crate::t!("Usage: SHORTCUTS SET <key> <command>  e.g. SHORTCUTS SET CTRL+D DIST").as_ref());
                } else {
                    app.shortcut_editor.shortcut_bindings.insert(key.clone(), cmd_str.clone());
                    crate::app::shortcuts::sync_space_dispatch_flag(
                        &app.shortcut_editor.shortcut_bindings,
                    );
                    app.persist_settings_if_changed();
                    app.command_line.push_output(
                        crate::tf!("Shortcut set: {key} → {cmd_str}").as_ref(),
                    );
                }
            }
        }
        "CLEAR" | "DELETE" | "REMOVE" => {
            let key = parts.get(1).map(|s| s.to_uppercase()).unwrap_or_default();
            if key.is_empty() {
                app.command_line
                    .push_error(crate::t!("Usage: SHORTCUTS CLEAR <key>").as_ref());
            } else if app
                .shortcut_editor.shortcut_bindings
                .remove(&crate::app::shortcuts::normalize_key(&key))
                .is_some()
            {
                crate::app::shortcuts::sync_space_dispatch_flag(
                    &app.shortcut_editor.shortcut_bindings,
                );
                app.persist_settings_if_changed();
                app.command_line
                    .push_output(crate::tf!("Shortcut '{key}' removed.").as_ref());
            } else {
                app.command_line
                    .push_error(crate::tf!("Shortcut '{key}' not found.").as_ref());
            }
        }
        _ => {
            app.command_line.push_error(
                crate::t!("Usage: SHORTCUTS LIST | SET <key> <cmd> | CLEAR <key>")
                    .as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SHORTCUTS"],
    start_shortcuts_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SHORTCUTS ",
    start: start_shortcuts_args,
});

fn start_alignspace_model_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let points: Vec<glam::DVec2> = cmd["ALIGNSPACE_MODEL ".len()..]
        .split_whitespace()
        .filter_map(|v| v.parse::<f64>().ok())
        .collect::<Vec<_>>()
        .chunks_exact(3)
        .map(|p| glam::DVec2::new(p[0], p[1]))
        .collect();
    let Some((viewport, model)) = app.pending.alignspace_pending.take() else {
        return Some(Task::none());
    };
    if cmd.starts_with("ALIGNSPACE_MODEL ") {
        use crate::modules::layout::alignspace::AlignSpacePointsCommand;
        let command = AlignSpacePointsCommand::paper(points.len());
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        app.pending.alignspace_pending = Some((viewport, points));
        app.viewport_switch_keeps_command = true;
        return Some(Task::done(Message::Space(SpaceMsg::ExitViewport)));
    }
    if app.tabs[i]
        .scene
        .align_viewport_view(viewport, &model, &points)
    {
        app.push_undo_snapshot(i, "ALIGNSPACE");
        app.tabs[i].dirty = true;
        let report = describe_viewport_scale(&app.tabs[i].scene, viewport);
        app.command_line.push_output(&report);
    } else {
        app.command_line.push_error(
            crate::t!("ALIGNSPACE: the points must not coincide.").as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ALIGNSPACE_MODEL ",
    start: start_alignspace_model_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ALIGNSPACE_PAPER ",
    start: start_alignspace_model_args,
});

fn start_chspace_target_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let Some(handles) = app.pending.chspace_pending.take() else {
        return Some(Task::none());
    };
    let scene = &app.tabs[i].scene;
    let Some(frame) = scene
        .session.active_viewport
        .and_then(|vp| scene.viewport_frame(vp))
        .filter(crate::scene::viewport_ref::ViewportFrame::is_plan)
    else {
        app.command_line.push_error(
            crate::t!("CHSPACE: No plan-view viewport to change space through.")
                .as_ref(),
        );
        return Some(Task::none());
    };
    app.chspace_through(i, handles, false, frame);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["CHSPACE_TARGET"],
    start_chspace_target_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CHSPACE_TARGET ",
    start: start_chspace_target_args,
});

/// Edit a USERI1..USERI5 / USERR1..USERR5 slot. Lets the user
/// store drawing-scoped scalars (and save them through round-trip)
/// even though we don't have a LISP / DIESEL runtime yet.
/// USERI 1 42        → header.user_int1 = 42
/// USERR 3 1.5e-3    → header.user_real3 = 0.0015
fn start_useri(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::command::UserRegCommand;
    let name = if cmd == "USERR" { "USERR" } else { "USERI" };
    let c = UserRegCommand::new(name);
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["USERI", "USERR"],
    start_useri
));

fn start_parameters(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    // Inside a block edit session the command names the definition's
    // parameters, which the docked manager lists and edits; the global
    // formula modal is what is left when no definition is open.
    if app.tabs[app.active_tab]
        .active_block_edit_session()
        .is_some()
    {
        let id = crate::ui::dock::PanelId::ParametersManager;
        let open = !app.dock_panel_visible(id);
        return Some(app.dock_set_open(id, open));
    }
    Some(Task::done(Message::NamedParameters(NamedParametersMsg::Open)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PARAMETERS"],
    start_parameters
));

/// ── VPSCALE / VPLOCK — per-viewport plot scale and lock ──────
/// A layout viewport is the only place a repeatable plot scale can
/// live, so both commands refuse to run in model space.
fn start_vpscale(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].scene.session.current_layout == "Model" {
        app.command_line
            .push_error(crate::t!("VPSCALE: switch to a paper layout first.").as_ref());
    } else {
        use crate::command::ValuePromptCommand;
        let c = ValuePromptCommand::new(
            "VPSCALE",
            "VPSCALE  Enter scale (1:50, 0.02 or ? to list) <current>:",
        );
        app.command_line.push_info(&c.prompt());
        app.tabs[i].active_cmd = Some(Box::new(c));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPSCALE", "-VPSCALE"],
    start_vpscale
));

fn start_vplock(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].scene.session.current_layout == "Model" {
        app.command_line
            .push_error(crate::t!("VPLOCK: switch to a paper layout first.").as_ref());
    } else {
        use crate::command::ValuePromptCommand;
        let c =
            ValuePromptCommand::new("VPLOCK", "VPLOCK  Enter ON/OFF/TOGGLE <toggle>:");
        app.command_line.push_info(&c.prompt());
        app.tabs[i].active_cmd = Some(Box::new(c));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPLOCK", "-VPLOCK"],
    start_vplock
));

/// ── CHSPACE — move objects between model and paper space through
/// a viewport, keeping their apparent size and place (#1428).
/// Inside a viewport the selection goes to the sheet; on the
/// sheet it goes into the model through the viewport under it.
fn start_chspace(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if app.tabs[i].scene.session.current_layout == "Model" {
        app.command_line.push_error(
            crate::t!("CHSPACE: Command not allowed in the Model tab.").as_ref(),
        );
        return Some(Task::none());
    }
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("CHSPACE");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
        return Some(Task::none());
    }
    // From the sheet with several viewports, ask which one the
    // objects go into; Ctrl+R or a double-click makes it current.
    if app.tabs[i].scene.session.active_viewport.is_none()
        && app.tabs[i].scene.viewport_list().len() > 1
    {
        use crate::command::ValuePromptCommand;
        app.pending.chspace_pending = Some(handles);
        let c = ValuePromptCommand::new(
            "CHSPACE_TARGET",
            "CHSPACE  Set the TARGET viewport active and press ENTER to continue:",
        );
        app.command_line.push_info(&c.prompt());
        app.tabs[i].active_cmd = Some(Box::new(c));
        return Some(Task::none());
    }
    let scene = &app.tabs[i].scene;
    let to_paper = scene.session.active_viewport.is_some();
    let frame = match scene.session.active_viewport {
        Some(vp) => scene.viewport_frame(vp),
        None => {
            // The viewport under the middle of the selection.
            let (mut lo, mut hi) = (glam::DVec2::MAX, glam::DVec2::MIN);
            for wire in scene.wire_models_for(&handles) {
                let [x0, y0, x1, y1] = wire.aabb.map(f64::from);
                if [x0, y0, x1, y1].iter().all(|v| v.is_finite()) {
                    lo = lo.min(glam::DVec2::new(x0, y0));
                    hi = hi.max(glam::DVec2::new(x1, y1));
                }
            }
            let mid = (lo + hi) * 0.5;
            mid.is_finite()
                .then(|| scene.viewport_frames_at_paper_point(mid.extend(0.0)))
                .and_then(|frames| frames.into_iter().next())
        }
    };
    let Some(frame) = frame.filter(crate::scene::viewport_ref::ViewportFrame::is_plan) else {
        app.command_line.push_error(
            crate::t!("CHSPACE: No plan-view viewport to change space through.")
                .as_ref(),
        );
        return Some(Task::none());
    };
    app.chspace_through(i, handles, to_paper, frame);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CHSPACE"],
    start_chspace
));

/// HATCHTOBACK ÔÇö move every hatch object in the active space to the back of the draw order.
fn start_hatchtoback(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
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

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["HATCHTOBACK"],
    start_hatchtoback
));

fn start_draworder(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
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

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DRAWORDER"],
    start_draworder
));

/// HIDE — hidden-line view of the active viewport.
fn start_hide(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::RenderMenu(RenderMenuMsg::SetRenderMode(
        document::entities::ViewportRenderMode::HiddenLine,
    ))))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["HIDE"],
    start_hide
));

/// SYNCPVIEWPORTS — copy the first selected viewport's display settings
/// (view direction/target, scale, snap/grid, frozen layers) to the rest.
fn start_syncpviewports(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let vps: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .filter(|(_, e)| matches!(e, document::EntityType::Viewport(_)))
        .map(|(h, _)| *h)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    // The layout's own sheet viewport is neither a master nor a viewport to
    // sync: its view is the sheet's own.
    let vps = app.tabs[i].scene.without_sheet_viewports(&vps);
    if vps.len() < 2 {
        app.command_line.push_error(
            crate::t!("SYNCPVIEWPORTS: select two or more viewports (the first is the master).").as_ref(),
        );
        return Some(Task::none());
    }
    let src = match app.tabs[i].scene.session.document.get_entity(vps[0]) {
        Some(document::EntityType::Viewport(vp)) => vp.clone(),
        _ => {
            app.command_line.push_error(
                crate::t!("SYNCPVIEWPORTS: master is not a viewport.").as_ref(),
            );
            return Some(Task::none());
        }
    };
    app.push_undo_snapshot(i, "SYNCPVIEWPORTS");
    let mut n = 0usize;
    for h in &vps[1..] {
        if let Some(document::EntityType::Viewport(vp)) =
            app.tabs[i].scene.session.document.get_entity_mut(*h)
        {
            vp.view_direction = src.view_direction;
            vp.view_target = src.view_target;
            vp.view_height = src.view_height;
            vp.snap_base = src.snap_base;
            vp.snap_spacing = src.snap_spacing;
            vp.snap_angle = src.snap_angle;
            vp.grid_spacing = src.grid_spacing;
            vp.grid_major = src.grid_major;
            vp.frozen_layers = src.frozen_layers.clone();
            n += 1;
        }
    }
    app.tabs[i].dirty = true;
    app.command_line.push_output(
        crate::tf!("SYNCPVIEWPORTS: synced {n} viewport(s) to the master.").as_ref(),
    );
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SYNCPVIEWPORTS", "VPSYNC"],
    start_syncpviewports
));

/// ── Viewport arrangement shortcuts ────────────────────────────
/// Tile the model viewports into preset splits. Each delegates to the
/// matching VPORTS configuration so the Model/paper handling stays in
/// one place.
fn start_horizontal(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.dispatch_families("VPORTS 2H", i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["HORIZONTAL"],
    start_horizontal
));

fn start_vertical(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.dispatch_families("VPORTS 2V", i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VERTICAL"],
    start_vertical
));

fn start_vpjoin(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.dispatch_families("VPORTS SINGLE", i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPJOIN"],
    start_vpjoin
));

fn start_cascade(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.dispatch_families("VPORTS 4", i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CASCADE"],
    start_cascade
));

/// ── VPORTS — list or create preset viewport configurations ────
/// VPORTS                    list the viewports in this layout
/// VPORTS 2H|2V|4|SINGLE     apply a preset arrangement
/// VPORTS SAVE <name>        save the current rectangles
/// VPORTS RESTORE <name>     re-create them
/// VPORTS LIST / DELETE <n>  manage the saved configurations
/// -VPORTS is the scriptable alias.
fn start_vports_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let line = cmd.trim_start_matches('-');
    let mut words = line.split_whitespace();
    words.next(); // VPORTS
    let sub = words.next().unwrap_or("").to_uppercase();
    let tail: Vec<&str> = words.collect();
    let scene = &app.tabs[i].scene;
    match sub.as_str() {
        "SAVE" => {
            let Some(name) = tail.first() else {
                app.command_line.push_error(
                    crate::t!("VPORTS SAVE: name the configuration.").as_ref(),
                );
                return Some(Task::none());
            };
            if scene.session.current_layout == "Model" {
                app.command_line.push_error(
                    crate::t!("VPORTS SAVE: switch to a paper layout first.").as_ref(),
                );
                return Some(Task::none());
            }
            let layout_block = scene.current_layout_block_handle_pub();
            let rects: Vec<(f64, f64, f64, f64)> = scene
                .session.document
                .entities()
                .filter_map(|e| match e {
                    document::EntityType::Viewport(vp)
                        if vp.id > 1 && vp.common.owner_handle == layout_block =>
                    {
                        Some((vp.center.x, vp.center.y, vp.width, vp.height))
                    }
                    _ => None,
                })
                .collect();
            if rects.is_empty() {
                app.command_line.push_error(
                    crate::t!("VPORTS SAVE: this layout has no viewports.").as_ref(),
                );
                return Some(Task::none());
            }
            let value = rects
                .iter()
                .map(|(x, y, w, h)| format!("{x:.9},{y:.9},{w:.9},{h:.9}"))
                .collect::<Vec<_>>()
                .join(";");
            let key = vports_config_key(name);
            crate::io::set_drawing_variable(
                &mut app.tabs[i].scene.session.document,
                &key,
                &value,
            );
            vports_config_remember(&mut app.tabs[i].scene.session.document, name);
            app.tabs[i].dirty = true;
            app.command_line.push_output(
                crate::tf!(
                    "VPORTS: saved configuration '{}' with {} viewport(s).",
                    name,
                    rects.len()
                )
                .as_ref(),
            );
            return Some(Task::none());
        }
        "RESTORE" => {
            let Some(name) = tail.first() else {
                app.command_line.push_error(
                    crate::t!("VPORTS RESTORE: name the configuration.").as_ref(),
                );
                return Some(Task::none());
            };
            if scene.session.current_layout == "Model" {
                app.command_line.push_error(
                    crate::t!("VPORTS RESTORE: switch to a paper layout first.")
                        .as_ref(),
                );
                return Some(Task::none());
            }
            let key = vports_config_key(name);
            let Some(value) = crate::io::drawing_variable(&scene.session.document, &key)
                .filter(|value| !value.trim().is_empty())
            else {
                app.command_line.push_error(
                    crate::tf!("VPORTS: no saved configuration named '{name}'.")
                        .as_ref(),
                );
                return Some(Task::none());
            };
            let rects = parse_vport_rects(&value);
            if rects.is_empty() {
                app.command_line.push_error(
                    crate::tf!("VPORTS: configuration '{name}' holds no rectangles.")
                        .as_ref(),
                );
                return Some(Task::none());
            }
            let n = app.apply_viewport_rects(i, &rects, "RESTORE");
            app.command_line.push_output(
                crate::tf!("VPORTS: restored '{name}' with {n} viewport(s).").as_ref(),
            );
            return Some(Task::none());
        }
        "LIST" => {
            let names = vports_config_names(&scene.session.document);
            if names.is_empty() {
                app.command_line
                    .push_info(crate::t!("No saved viewport configurations.").as_ref());
            } else {
                app.command_line
                    .push_output(crate::t!("Saved viewport configurations:").as_ref());
                for name in names {
                    let rects = crate::io::drawing_variable(
                        &scene.session.document,
                        &vports_config_key(&name),
                    )
                    .map(|value| parse_vport_rects(&value).len())
                    .unwrap_or(0);
                    app.command_line.push_output(
                        crate::tf!("  {name}  ({rects} viewport(s))").as_ref(),
                    );
                }
            }
            return Some(Task::none());
        }
        "DELETE" | "DEL" => {
            let Some(name) = tail.first() else {
                app.command_line.push_error(
                    crate::t!("VPORTS DELETE: name the configuration.").as_ref(),
                );
                return Some(Task::none());
            };
            let key = vports_config_key(name);
            if crate::io::drawing_variable(&scene.session.document, &key)
                .filter(|value| !value.trim().is_empty())
                .is_none()
            {
                app.command_line.push_error(
                    crate::tf!("VPORTS: no saved configuration named '{name}'.")
                        .as_ref(),
                );
                return Some(Task::none());
            }
            app.push_undo_snapshot(i, "VPORTS DELETE");
            crate::io::set_drawing_variable(&mut app.tabs[i].scene.session.document, &key, "");
            vports_config_forget(&mut app.tabs[i].scene.session.document, name);
            app.tabs[i].dirty = true;
            app.command_line
                .push_output(crate::tf!("VPORTS: deleted '{name}'.").as_ref());
            return Some(Task::none());
        }
        _ => {}
    }
    if scene.session.current_layout == "Model" {
        // Bare VPORTS → ask for the configuration interactively;
        // the next command-line entry supplies it.
        if sub.is_empty() {
            app.pending.awaiting_vports = true;
            app.command_line.push_info(
                crate::t!("VPORTS  Configuration [SIngle/2H/2V/4]:").as_ref(),
            );
            return Some(app.focus_cmd_input());
        }
        // Model space: split the tiled viewport layout via pane_grid.
        use iced::widget::pane_grid::{Axis, Configuration as C};
        let split_at = |axis, ratio, a, b| C::Split {
            axis,
            ratio,
            a: Box::new(a),
            b: Box::new(b),
        };
        let split = |axis, a, b| split_at(axis, 0.5, a, b);
        // Three equal bands: a third, then half of the rest.
        let thirds = |axis| {
            split_at(
                axis,
                1.0 / 3.0,
                C::Pane(0),
                split(axis, C::Pane(1), C::Pane(2)),
            )
        };
        let config: Option<(C<usize>, usize)> = match sub.as_str() {
            "SINGLE" | "SI" | "1" => Some((C::Pane(0), 1)),
            "2H" | "2" => Some((split(Axis::Horizontal, C::Pane(0), C::Pane(1)), 2)),
            "2V" => Some((split(Axis::Vertical, C::Pane(0), C::Pane(1)), 2)),
            // Three: the big one on the named side.
            "3R" | "3" => Some((
                split(
                    Axis::Vertical,
                    split(Axis::Horizontal, C::Pane(0), C::Pane(1)),
                    C::Pane(2),
                ),
                3,
            )),
            "3L" => Some((
                split(
                    Axis::Vertical,
                    C::Pane(0),
                    split(Axis::Horizontal, C::Pane(1), C::Pane(2)),
                ),
                3,
            )),
            "3A" => Some((
                split(
                    Axis::Horizontal,
                    C::Pane(0),
                    split(Axis::Vertical, C::Pane(1), C::Pane(2)),
                ),
                3,
            )),
            "3B" => Some((
                split(
                    Axis::Horizontal,
                    split(Axis::Vertical, C::Pane(0), C::Pane(1)),
                    C::Pane(2),
                ),
                3,
            )),
            "3V" => Some((thirds(Axis::Vertical), 3)),
            "3H" => Some((thirds(Axis::Horizontal), 3)),
            "4" => Some((
                split(
                    Axis::Vertical,
                    split(Axis::Horizontal, C::Pane(0), C::Pane(2)),
                    split(Axis::Horizontal, C::Pane(1), C::Pane(3)),
                ),
                4,
            )),
            _ => None,
        };
        match config {
            Some((config, n)) => {
                app.tabs[i].scene.set_model_panes(config);
                // The panes' sizes now, not at the next frame: a ZOOM run
                // straight after (a script, CVPORT) fits the pane it is in,
                // not the whole canvas.
                let (vw, vh) = app.tabs[i].scene.selection.borrow().view.vp_size;
                app.tabs[i].scene.sync_tiles_from_panes(vw, vh);
                app.tabs[i].scene.epochs.camera_generation += 1;
                app.command_line
                    .push_output(crate::tf!("VPORTS: {n} viewport(s).").as_ref());
            }
            None => {
                app.command_line.push_error(
                    crate::t!("VPORTS: use SINGLE | 2H | 2V | 4.").as_ref(),
                );
            }
        }
    } else if sub.is_empty() {
        // ── List existing viewports ──────────────────────────
        let layout_block = scene.current_layout_block_handle_pub();
        let viewports: Vec<_> = scene
            .session.document
            .entities()
            .filter_map(|e| {
                if let document::EntityType::Viewport(vp) = e {
                    if vp.id > 1 && vp.common.owner_handle == layout_block {
                        Some((
                            vp.id,
                            vp.center,
                            vp.width,
                            vp.height,
                            crate::scene::vp_effective_scale(
                                vp.custom_scale,
                                vp.view_height,
                                vp.height,
                            ),
                            vp.is_on(),
                            vp.status.locked,
                        ))
                    } else {
                        None
                    }
                } else {
                    None
                }
            })
            .collect();
        if viewports.is_empty() {
            app.command_line.push_info(crate::t!("No viewports. Use MVIEW to create one, or VPORTS 2H / 2V / 4 / SINGLE.").as_ref());
        } else {
            app.command_line.push_output(
                crate::tf!(
                    "{} viewport(s) in layout \"{}\":",
                    viewports.len(),
                    scene.session.current_layout
                )
                .as_ref(),
            );
            for (id, center, w, h, scale, is_on, locked) in &viewports {
                let state = match (is_on, locked) {
                    (true, true) => "On, Locked",
                    (true, false) => "On",
                    (false, _) => "Off",
                };
                app.command_line.push_output(crate::tf!(
                    "  VP #{id}: {w:.1}×{h:.1} @ ({:.1},{:.1})  scale={scale:.4}  [{state}]",
                    center.x, center.y
                ).as_ref());
            }
        }
    } else {
        // ── Preset arrangement: new viewports in an area ─────
        // Asks for the area (Fit = the printable area) and adds
        // the viewports there; existing ones stay.
        use crate::modules::layout::mview::MviewCommand;
        let layout = scene.session.current_layout.clone();
        let paper_bounds = scene
            .printable_area_limits()
            .or_else(|| scene.paper_limits())
            .unwrap_or(((0.0, 0.0), (297.0, 210.0)));
        match MviewCommand::with_tiles(layout, paper_bounds, &sub) {
            Some(new_cmd) => {
                app.command_line.push_info(&new_cmd.prompt());
                app.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }
            None => app.command_line.push_error(
                crate::t!("VPORTS: unknown option. Use VPORTS 2H | 2V | 4 | SINGLE")
                    .as_ref(),
            ),
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VPORTS", "-VPORTS"],
    start_vports_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "VPORTS ",
    start: start_vports_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-VPORTS ",
    start: start_vports_args,
});

/// ── Color Scheme / Theme selector ─────────────────────────────
fn start_colorscheme_prompt(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::ValuePromptCommand;
    let c = ValuePromptCommand::new(
        "COLORSCHEME",
        "COLORSCHEME  Enter theme name (or ? to list):",
    );
    app.command_line.push_output(&crate::tf!(
        "Available themes: {}",
        "DARK LIGHT DRACULA NORD SOLARIZED_LIGHT SOLARIZED_DARK \
         GRUVBOX_LIGHT GRUVBOX_DARK TOKYONIGHT TOKYONIGHTSTORM TOKYONIGHTLIGHT \
         KANAGAWAWAVE KANAGAWADRAGON KANAGAWALOTUS MOONFLY NIGHTFLY OXOCARBON FERRA \
         SYSTEM (follows the OS or browser color scheme)",
    ));
    app.command_line.push_info(&crate::tf!(
        "Current color scheme: <{}>",
        app.theme.ui_theme.name
    ));
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.eq_ignore_ascii_case("COLORSCHEME"),
    start: start_colorscheme_prompt,
});

fn start_colorscheme_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let sub = cmd.split_once(' ').map(|(_, r)| r.trim()).unwrap_or("");
    let upper_sub = sub.to_ascii_uppercase();
    if upper_sub.is_empty() {
        app.command_line.push_output(&crate::tf!(
            "Current color scheme: <{}>",
            app.theme.ui_theme.name
        ));
        return Some(Task::none());
    }
    if upper_sub == "LIST" || upper_sub == "?" {
        app.command_line.push_output(&crate::tf!("Available themes: {}",
            "DARK LIGHT DRACULA NORD SOLARIZED_LIGHT SOLARIZED_DARK \
             GRUVBOX_LIGHT GRUVBOX_DARK TOKYONIGHT TOKYONIGHTSTORM TOKYONIGHTLIGHT \
             KANAGAWAWAVE KANAGAWADRAGON KANAGAWALOTUS MOONFLY NIGHTFLY OXOCARBON FERRA \
             FUSION_BLACK FUSION_WHITE STUDIO_DARK \
             SYSTEM (follows the OS or browser color scheme)",
        ));
        return Some(Task::none());
    }
    if sub == "0" || sub == "1" {
        app.command_line.push_error(
            crate::t!("COLORSCHEME: 0 and 1 are COLORTHEME options. Enter a theme name (e.g. DARK, LIGHT, DRACULA) or use COLORTHEME.").as_ref(),
        );
        return Some(Task::none());
    }
    // SYSTEM keeps its own name in the saved config and resolves
    // to a concrete Light/Dark theme at run time — the browser's
    // prefers-color-scheme on the web, the Windows personalization
    // setting natively. Re-running the command re-resolves; there
    // is no live preference listener.
    if upper_sub == "SYSTEM" {
        if app.theme.ui_theme.name == "Custom" {
            app.theme.saved_custom_palette = Some(app.theme.ui_theme.palette);
        }
        let resolved = crate::app::config::resolve_system_theme();
        let name = resolved.to_string();
        app.theme.ui_theme.name = "System".to_string();
        app.theme.ui_theme.palette =
            crate::app::config::UiThemePalette::from_iced(resolved.seed());
        app.theme.theme_color_inputs = app.theme.ui_theme.palette.hex_values();
        app.theme.active_theme = resolved;
        app.sync_model_space_theme(true);
        app.persist_settings_if_changed();
        app.command_line.push_output(
            crate::tf!("Color scheme set to 'System' (currently {name}).").as_ref(),
        );
        return Some(Task::none());
    }
    let theme = crate::app::config::parse_theme_name(sub);
    if let Some(t) = theme {
        if app.theme.ui_theme.name == "Custom" {
            app.theme.saved_custom_palette = Some(app.theme.ui_theme.palette);
        }
        let name = t.to_string();
        app.theme.ui_theme.name = t.to_string();
        app.theme.ui_theme.palette = crate::app::config::UiThemePalette::from_iced(t.seed());
        app.theme.theme_color_inputs = app.theme.ui_theme.palette.hex_values();
        app.theme.active_theme = t.clone();
        app.sync_model_space_theme(true);
        app.persist_settings_if_changed();
        app.command_line
            .push_output(crate::tf!("Color scheme set to '{name}'.").as_ref());
        Some(Task::none())
    } else {
        app.command_line.push_error(
            crate::tf!(
                "COLORSCHEME: unknown theme '{}'. Type COLORSCHEME LIST for options.",
                sub
            )
            .as_ref(),
        );
        Some(Task::none())
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.to_ascii_uppercase().starts_with("COLORSCHEME "),
    start: start_colorscheme_args,
});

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
            table_after_undo.map_or(false, |t| t.entries().any(|e| e.entity_handle == h_hatch));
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
        assert_eq!(cmd.input_kind().wants_text(), true);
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
                |command| command.name() == "DRAWORDER" && command.selection_gathering().map_or(false, |cap| cap.is_selection_gathering())
            ));
    }
}

impl OpenCADStudio {
    /// CHSPACE's move: `handles` to the other space through `frame`, keeping
    /// their apparent size and place.
    fn chspace_through(
        &mut self,
        i: usize,
        handles: Vec<document::Handle>,
        to_paper: bool,
        frame: crate::scene::viewport_ref::ViewportFrame,
    ) {
        use crate::command::EntityTransform as T;
        let z = glam::DVec3::Z;
        let steps = if to_paper {
            [
                T::Translate((-frame.model_target).extend(0.0)),
                T::Rotate {
                    center: glam::DVec3::ZERO,
                    axis: z,
                    angle_rad: frame.twist,
                },
                T::Scale {
                    center: glam::DVec3::ZERO,
                    factor: frame.scale,
                },
                T::Translate(frame.paper_center.extend(0.0)),
            ]
        } else {
            [
                T::Translate((-frame.paper_center).extend(0.0)),
                T::Scale {
                    center: glam::DVec3::ZERO,
                    factor: 1.0 / frame.scale,
                },
                T::Rotate {
                    center: glam::DVec3::ZERO,
                    axis: z,
                    angle_rad: -frame.twist,
                },
                T::Translate(frame.model_target.extend(0.0)),
            ]
        };
        self.push_undo_snapshot(i, "CHSPACE");
        let scene = &mut self.tabs[i].scene;
        let entities: Vec<document::EntityType> = handles
            .iter()
            .filter_map(|h| scene.session.document.get_entity(*h).cloned())
            .collect();
        scene.session.deselect_all();
        scene.erase_entities(&handles);
        // The clones land in the other space: the sheet with no active
        // viewport, the model with one.
        let active = scene.session.active_viewport;
        scene.session.active_viewport = if to_paper { None } else { Some(frame.viewport) };
        let moved: Vec<document::Handle> = entities
            .into_iter()
            .map(|e| scene.add_entity_clone(e))
            .collect();
        scene.session.active_viewport = active;
        for step in &steps {
            scene.transform_entities(&moved, step);
        }
        self.tabs[i].dirty = true;
        let count = moved.len();
        self.command_line.push_output(
            if to_paper {
                crate::tf!("CHSPACE: {count} object(s) changed to paper space.")
            } else {
                crate::tf!("CHSPACE: {count} object(s) changed to model space.")
            }
            .as_ref(),
        );
    }
}

#[cfg(test)]
mod vports_dropdown_tests {
    use crate::app::{Message, OpenCADStudio};
    use crate::modules::RibbonItem;

    #[test]
    fn each_viewport_configuration_in_the_dropdown_tiles_the_model_view() {
        let RibbonItem::LargeDropdown { items, .. } =
            crate::modules::view::vports_config::dropdown()
        else {
            panic!("a dropdown");
        };
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        for (cmd, label, _) in items {
            let want = match label.split(':').next().unwrap() {
                "Single" => 1,
                "Two" => 2,
                "Three" => 3,
                "Four" => 4,
                other => panic!("{other}"),
            };
            let _ = app.update(Message::DropdownSelectItem {
                dropdown_id: "VPORTS_CONFIG",
                cmd,
            });
            assert_eq!(
                app.tabs[i].scene.view_state.model_tiles.borrow().len(),
                want,
                "{label}"
            );
        }
    }
}

#[cfg(test)]
mod viewport_highlight_tests {
    use crate::ui::messages::ViewportMsg;
    use crate::ui::ribbon::RibbonMsg;
    use crate::app::{Message, OpenCADStudio};

    fn tool() -> crate::modules::ToolDef {
        let module = crate::modules::view::ViewModule;
        crate::modules::CadModule::ribbon_groups(&module)
            .iter()
            .find(|g| g.title == "Model Viewports")
            .and_then(|g| {
                g.tools.iter().find_map(|t| match t {
                    crate::modules::RibbonItem::Tool(t) if t.id == "VPHIGHLIGHT" => Some(t.clone()),
                    _ => None,
                })
            })
            .expect("a hover-outline switch in View > Model Viewports")
    }

    /// On the chip's outline switch the active viewport keeps its outline
    /// (the pointer is off the drawing there), and a wheel step changes it
    /// at once.
    #[test]
    fn the_outline_switch_keeps_the_active_viewport_outlined_while_its_wheel_turns() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        let _ = app.update(Message::DropdownSelectItem {
            dropdown_id: "VPORTS_CONFIG",
            cmd: "VPORTS 2V".into(),
        });
        assert_eq!(app.tabs[i].scene.view_state.model_tiles.borrow().len(), 2);
        app.tabs[i].scene.selection.borrow_mut().input.pointer_away = true;
        assert!(
            app.model_viewport_outline(&app.tabs[i]).is_none(),
            "pointer away: no outline"
        );

        app.tabs[i].scene.sync_tiles_from_panes(800.0, 600.0);
        app.tabs[i].scene.view_state.active_model_tile.set(1);

        let _ = app.update(Message::Viewport(ViewportMsg::OutlineSwitchHover(true)));
        let (rect, alpha) = app
            .model_viewport_outline(&app.tabs[i])
            .expect("outline on the switch");
        assert!(
            rect.x > 350.0 && rect.width < 450.0 && rect.height > 550.0,
            "the right-hand viewport: {rect:?}"
        );
        assert!((alpha - 0.5).abs() < 1e-6);
        let _ = app.update(Message::Viewport(ViewportMsg::HighlightOpacity(70)));
        let (_, alpha) = app.model_viewport_outline(&app.tabs[i]).unwrap();
        assert!((alpha - 0.7).abs() < 1e-6, "the wheel step shows at once");

        let _ = app.update(Message::Viewport(ViewportMsg::OutlineSwitchHover(false)));
        assert!(
            app.model_viewport_outline(&app.tabs[i]).is_none(),
            "gone once the pointer leaves"
        );
    }

    /// The switch can disappear under a resting pointer and a removed widget
    /// sends no exit; the outline must not stay pinned afterwards.
    #[test]
    fn the_outline_switch_hover_ends_when_the_chip_goes_away() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        let two = |app: &mut OpenCADStudio| {
            let _ = app.update(Message::DropdownSelectItem {
                dropdown_id: "VPORTS_CONFIG",
                cmd: "VPORTS 2V".into(),
            });
            app.tabs[app.active_tab]
                .scene
                .selection
                .borrow_mut()
                .input
                .pointer_away = true;
            let _ = app.update(Message::Viewport(ViewportMsg::OutlineSwitchHover(true)));
            assert!(app
                .model_viewport_outline(&app.tabs[app.active_tab])
                .is_some());
        };

        two(&mut app);
        let _ = app.update(Message::DropdownSelectItem {
            dropdown_id: "VPORTS_CONFIG",
            cmd: "VPORTS SINGLE".into(),
        });
        let _ = app.update(Message::DropdownSelectItem {
            dropdown_id: "VPORTS_CONFIG",
            cmd: "VPORTS 2V".into(),
        });
        app.tabs[i].scene.selection.borrow_mut().input.pointer_away = true;
        assert!(
            app.model_viewport_outline(&app.tabs[i]).is_none(),
            "a viewport count change ends the hover"
        );

        two(&mut app);
        let _ = app.update(Message::Window(crate::ui::messages::WindowMsg::Resized(700.0, 500.0)));
        assert!(
            app.model_viewport_outline(&app.tabs[i]).is_none(),
            "a resize ends the hover"
        );

        two(&mut app);
        let _ = app.update(Message::Viewport(ViewportMsg::HighlightOpacity(60)));
        assert!(
            app.model_viewport_outline(&app.tabs[i]).is_some(),
            "a wheel step keeps it"
        );
    }

    #[test]
    fn the_ribbon_switch_and_the_variables_control_the_hover_outline() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        assert!(app.theme.model_space.viewport_hover_highlight, "on by default");
        assert_eq!(
            app.theme.model_space.viewport_hover_opacity, 50,
            "soft by default"
        );
        let t = tool();
        let _ = app.update(Message::Ribbon(RibbonMsg::ToolClick {
            tool_id: t.id.to_string(),
            event: t.event.clone(),
        }));
        assert!(
            !app.theme.model_space.viewport_hover_highlight,
            "the switch turns it off"
        );
        assert!(
            !app.ribbon.show_viewport_highlight,
            "and its light goes out"
        );
        let _ = app.update(Message::Ribbon(RibbonMsg::ToolClick {
            tool_id: t.id.to_string(),
            event: t.event.clone(),
        }));
        assert!(app.theme.model_space.viewport_hover_highlight, "and on again");
        assert!(app.ribbon.show_viewport_highlight);

        let _ = app.run_command_line("VPHIGHLIGHT 0");
        assert!(!app.theme.model_space.viewport_hover_highlight);
        let _ = app.run_command_line("VPHIGHLIGHTOPACITY 40");
        assert_eq!(app.theme.model_space.viewport_hover_opacity, 40);
        let _ = app.run_command_line("VPHIGHLIGHTOPACITY 140");
        assert_eq!(
            app.theme.model_space.viewport_hover_opacity, 40,
            "out of range is refused"
        );
    }

    #[test]
    fn the_hovered_viewport_is_the_one_under_the_cursor() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let at = |app: &OpenCADStudio, x: f32| {
            app.tabs[i]
                .scene
                .hovered_model_pane_px(800.0, 600.0, Some(iced::Point::new(x, 300.0)))
        };
        assert_eq!(at(&app, 100.0), None, "one viewport: nothing to tell apart");
        let _ = app.run_command_line("VPORTS 2V");
        let left = at(&app, 100.0).expect("left viewport");
        let right = at(&app, 700.0).expect("right viewport");
        assert!(left.x < 1.0 && left.x + left.width < 401.0, "{left:?}");
        assert!(
            right.x > 399.0 && right.x + right.width > 799.0,
            "{right:?}"
        );
        assert_eq!(
            at(&app, 400.0),
            None,
            "on the divider no viewport is outlined"
        );
    }
}

inventory::submit!(crate::command::CommandStart::new(
    &["CUIIMPORT", "CUILOAD"],
    || Box::new(crate::command::FreeTextValuePromptCommand::new(
        "CUIIMPORT",
        "CUIIMPORT  shortcuts file to load:"
    ))
));

#[cfg(test)]
mod typed_unit_tests {
    use super::*;

    /// A viewport scale typed as a plain factor takes arithmetic.
    #[test]
    fn a_viewport_scale_factor_takes_arithmetic() {
        let scale = parse_viewport_scale("=1/50", 1.0).expect("a factor");
        assert!((scale - 0.02).abs() < 1e-12);
        assert_eq!(
            parse_viewport_scale("2m", 1.0),
            None,
            "a length is no scale"
        );
    }
}
