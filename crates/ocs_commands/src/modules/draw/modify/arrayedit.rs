// ARRAYEDIT — edit an associative array. Rows, Columns (Items) and Levels
// change the counts and spacings, as Properties does. Replace shows other
// objects in place of some items. Source opens the objects every item repeats in the Block
// Editor, and closing it updates all items at once. Move item and Erase
// item change single items, which keep that through later edits; Reset
// brings them all back to their places.

use super::array::{count_error, number_error};
use crate::command::{CadCommand, CmdOption, CmdResult};
use crate::scene::assoc_array::{self, ArrayKind};
use document::Handle;
use glam::DVec3;

/// The counts of an array that a command-line option changes: the option's
/// label and keyword, the count's parameter and that of its spacing.
type Count = (&'static str, &'static str, &'static str, Option<&'static str>);

const ROWS: Count = ("ROws", "RO", "Rows", Some("RowSpacing"));
const LEVELS: Count = ("Levels", "L", "Levels", Some("LevelSpacing"));

fn counts(kind: ArrayKind) -> [Count; 3] {
    match kind {
        ArrayKind::Rectangular => [("Columns", "C", "Items", Some("ItemSpacing")), ROWS, LEVELS],
        // The spacing of these items follows from the angle or the path.
        ArrayKind::Polar | ArrayKind::Path => [("Items", "I", "Items", None), ROWS, LEVELS],
    }
}

enum Step {
    Options,
    /// Pick the item to move (`true`) or erase.
    Item(bool),
    MoveBase(DVec3),
    MoveTo(DVec3, DVec3),
    /// A new count, and with it the spacing.
    Count(Count),
    Spacing(Count, f64),
    /// Replace: the objects to show instead, their base point, the items.
    Replacement(Vec<Handle>),
    ReplaceBase(Vec<Handle>),
    ReplaceItems(Vec<Handle>, DVec3, Vec<DVec3>),
}

pub struct ArrayEditCommand {
    array: Option<Handle>,
    step: Step,
    kind: ArrayKind,
    /// The array's values, as the prompts offer them.
    values: Vec<(&'static str, f64)>,
    /// The object clicked at the array prompt.
    picked: Handle,
}

impl ArrayEditCommand {
    pub fn new(array: Option<Handle>, document: &document::Document) -> Self {
        let mut command = Self {
            array,
            step: Step::Options,
            kind: ArrayKind::Rectangular,
            values: Vec::new(),
            picked: Handle::NULL,
        };
        if let Some(array) = array {
            command.read(document, array);
        }
        command
    }

    fn read(&mut self, document: &document::Document, insert: Handle) {
        let Some(array) = assoc_array::array_of_insert(document, insert) else {
            return;
        };
        self.kind = array.kind;
        let params = assoc_array::value_params(document, &array);
        self.values = counts(array.kind)
            .into_iter()
            .flat_map(|(_, _, count, spacing)| [Some(count), spacing])
            .flatten()
            .filter_map(|name| Some((name, assoc_array::param_value(params, name)?)))
            .collect();
    }

    fn value(&self, name: &str) -> f64 {
        self.values.iter().find(|(known, _)| *known == name).map_or(1.0, |(_, value)| *value)
    }

    fn dispatch(array: Handle, op: &str, points: &[DVec3]) -> CmdResult {
        let mut line = format!("ARRAYEDIT_ITEM:{}:{op}", array.value());
        for p in points {
            line.push_str(&format!(":{},{},{}", p.x, p.y, p.z));
        }
        CmdResult::Dispatch(line)
    }

    fn change(array: Handle, changes: &[(&str, f64)]) -> CmdResult {
        let mut line = format!("ARRAYEDIT_VALUES:{}", array.value());
        for (name, value) in changes {
            line.push_str(&format!(":{name}={value}"));
        }
        CmdResult::Dispatch(line)
    }

    fn replace(array: Handle, objects: &[Handle], base: DVec3, items: &[DVec3]) -> CmdResult {
        let objects: Vec<String> = objects.iter().map(|handle| handle.value().to_string()).collect();
        let mut points = vec![base];
        points.extend(items);
        Self::dispatch(array, &format!("P{}", objects.join(",")), &points)
    }

    /// A typed count or spacing, or the present one for an empty answer.
    fn take_number(&mut self, array: Handle, text: &str) -> CmdResult {
        match self.step {
            Step::Count(count) => {
                let value = if text.is_empty() {
                    self.value(count.2)
                } else {
                    match crate::entities::common::parse_typed_count(text) {
                        Some(n) if n >= 1 => n as f64,
                        _ => return count_error(),
                    }
                };
                if value > 1.0 && count.3.is_some() {
                    self.step = Step::Spacing(count, value);
                    return CmdResult::NeedPoint;
                }
                Self::change(array, &[(count.2, value)])
            }
            Step::Spacing(count, n) => {
                let Some(name) = count.3 else {
                    return CmdResult::NeedPoint;
                };
                let spacing = if text.is_empty() {
                    self.value(name)
                } else {
                    match crate::entities::common::parse_typed_length(text) {
                        Some(v) => v,
                        None => return number_error(),
                    }
                };
                Self::change(array, &[(count.2, n), (name, spacing)])
            }
            _ => CmdResult::NeedPoint,
        }
    }
}

impl CadCommand for ArrayEditCommand {
    fn name(&self) -> &'static str {
        "ARRAYEDIT"
    }

    fn prompt(&self) -> String {
        if self.array.is_none() {
            return crate::t!("ARRAYEDIT  Select array:").into_owned();
        }
        let label = |count: &Count| crate::t!(count.2).to_lowercase();
        match &self.step {
            Step::Options if self.kind == ArrayKind::Rectangular => crate::t!(
                "ARRAYEDIT  Enter an option [Source/REPlace/Move item/Erase item/Columns/ROws/Levels/Reset/eXit] <eXit>:"
            )
            .into_owned(),
            Step::Options => crate::t!(
                "ARRAYEDIT  Enter an option [Source/REPlace/Move item/Erase item/Items/ROws/Levels/Reset/eXit] <eXit>:"
            )
            .into_owned(),
            Step::Item(_) => crate::t!("ARRAYEDIT  Select item:").into_owned(),
            Step::MoveBase(_) => crate::t!("ARRAYEDIT  Base point:").into_owned(),
            Step::MoveTo(..) => crate::t!("ARRAYEDIT  Second point:").into_owned(),
            Step::Count(count) => {
                let name = if count.1 == "C" { crate::t!("Columns").to_lowercase() } else { label(count) };
                let now = self.value(count.2).round();
                crate::tf!("ARRAYEDIT  Enter the number of {name} <{now}>:").into_owned()
            }
            Step::Spacing(count, _) => {
                let now = crate::entities::prompt_values::length(self.value(count.3.unwrap_or_default()));
                crate::tf!("ARRAYEDIT  Specify the distance between them <{now}>:").into_owned()
            }
            Step::Replacement(_) => crate::t!("ARRAYEDIT  Select replacement objects:").into_owned(),
            Step::ReplaceBase(_) => crate::t!("ARRAYEDIT  Base point of the replacement objects:").into_owned(),
            Step::ReplaceItems(..) => {
                crate::t!("ARRAYEDIT  Select an item in the array to replace, Enter to finish:").into_owned()
            }
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.array.is_none() || !matches!(self.step, Step::Options) {
            return Vec::new();
        }
        let mut options = vec![
            CmdOption::new("Source", "S"),
            CmdOption::new("REPlace", "REP"),
            CmdOption::new("Move item", "M"),
            CmdOption::new("Erase item", "E"),
        ];
        options.extend(counts(self.kind).map(|(label, keyword, ..)| CmdOption::new(label, keyword)));
        options.push(CmdOption::new("Reset", "R"));
        options.push(CmdOption::new("eXit", "X"));
        options
    }

    fn needs_entity_pick(&self) -> bool {
        self.array.is_none()
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        self.array = Some(handle);
        CmdResult::NeedPoint
    }

    fn wants_text_input(&self) -> bool {
        self.array.is_some() && matches!(self.step, Step::Options | Step::Count(_) | Step::Spacing(..))
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let array = self.array?;
        if matches!(self.step, Step::Count(_) | Step::Spacing(..)) {
            return Some(self.take_number(array, text.trim()));
        }
        let word = text.trim().trim_start_matches('_').to_ascii_uppercase();
        if let Some(count) = counts(self.kind)
            .into_iter()
            .find(|(label, keyword, ..)| word == *keyword || word == label.to_ascii_uppercase())
        {
            self.step = Step::Count(count);
            return Some(CmdResult::NeedPoint);
        }
        match word.as_str() {
            "S" | "SOURCE" => Some(CmdResult::Dispatch(format!(
                "ARRAYEDIT_SOURCE:{}",
                array.value()
            ))),
            "REP" | "REPLACE" => {
                self.step = Step::Replacement(Vec::new());
                Some(CmdResult::NeedPoint)
            }
            "M" | "MOVE" => {
                self.step = Step::Item(true);
                Some(CmdResult::NeedPoint)
            }
            "E" | "ERASE" => {
                self.step = Step::Item(false);
                Some(CmdResult::NeedPoint)
            }
            "R" | "RESET" => Some(Self::dispatch(array, "R", &[])),
            "X" | "EXIT" => Some(CmdResult::Cancel),
            _ => None,
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let Some(array) = self.array else {
            return CmdResult::NeedPoint;
        };
        match &mut self.step {
            Step::Item(true) => {
                self.step = Step::MoveBase(pt);
                CmdResult::NeedPoint
            }
            Step::Item(false) => Self::dispatch(array, "E", &[pt]),
            Step::MoveBase(item) => {
                self.step = Step::MoveTo(*item, pt);
                CmdResult::NeedPoint
            }
            Step::MoveTo(item, base) => Self::dispatch(array, "M", &[*item, pt - *base]),
            Step::ReplaceBase(objects) => {
                self.step = Step::ReplaceItems(std::mem::take(objects), pt, Vec::new());
                CmdResult::NeedPoint
            }
            Step::ReplaceItems(_, _, items) => {
                items.push(pt);
                CmdResult::NeedPoint
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        let Some(array) = self.array else {
            return CmdResult::Cancel;
        };
        match &mut self.step {
            Step::Count(_) | Step::Spacing(..) => self.take_number(array, ""),
            Step::Replacement(objects) if !objects.is_empty() => {
                self.step = Step::ReplaceBase(std::mem::take(objects));
                CmdResult::DeselectAndContinue
            }
            Step::ReplaceItems(objects, base, items) if !items.is_empty() => {
                Self::replace(array, objects, *base, items)
            }
            _ => CmdResult::Cancel,
        }
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for ArrayEditCommand {
    fn is_selection_gathering(&self) -> bool {
        matches!(self.step, Step::Replacement(_))
    }

    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        if let Step::Replacement(objects) = &mut self.step {
            *objects = handles.into_iter().filter(|handle| Some(*handle) != self.array).collect();
        }
        CmdResult::NeedPoint
    }
}

impl crate::command::PickInjection for ArrayEditCommand {
    fn inject_before_entity_pick(&self) -> bool {
        self.array.is_none()
    }

    fn inject_picked_entity(&mut self, entity: document::EntityType) {
        self.picked = entity.common().handle;
    }

    fn inject_picked_from(&mut self, document: &document::Document) {
        self.read(document, self.picked);
    }
}

impl crate::command::EntityPickOptions for ArrayEditCommand {
    fn entity_pick_refusal(&self, document: &document::Document, handle: Handle) -> Option<String> {
        document.get_entity(handle)?;
        crate::scene::assoc_array::array_of_insert(document, handle)
            .is_none()
            .then(|| crate::t!("ARRAYEDIT: the selected object is not an associative array.").into_owned())
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["ARRAYEDIT"]
});
