//! FILTER's dialog state (#2611): the filter being edited with its scope,
//! the live result and the lists the editor offers. The dialog's behaviour
//! and view are in `app::filter_dialog`.

use super::{
    Condition, Filter, Item, Op, QSelectPropertyChoice, QSelectResult, QSelectSample, QSelectScope,
    QSelectTarget,
};

/// A row of the editor: one at the root, or one inside a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterRow {
    Root(usize),
    Group(usize, usize),
}

/// A line of the live result, clicked to show only those objects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilterBucket {
    Type(String),
    Layer(String),
}

/// What Quick Select hands over to FILTER.
#[derive(Clone, Debug)]
pub struct FilterSeed {
    pub filter: Filter,
    pub scope: QSelectScope,
    pub result: QSelectResult,
    pub target: QSelectTarget,
    pub set_name: String,
    pub invert: bool,
    pub show: bool,
}

#[derive(Clone, Debug)]
pub struct FilterDialogState {
    pub filter: Filter,
    pub scope: QSelectScope,
    pub result: QSelectResult,
    pub target: QSelectTarget,
    pub set_name: String,
    pub invert: bool,
    pub show: bool,
    pub candidate_count: usize,
    pub live_count: usize,
    pub by_type: Vec<(String, usize)>,
    pub by_layer: Vec<(String, usize)>,
    /// Only these of the matches are highlighted.
    pub focus: Option<FilterBucket>,
    /// Object types in the scope with their counts.
    pub types: Vec<(String, usize)>,
    /// Properties offered per type (`None` = any type), filled as needed.
    pub properties: Vec<(Option<String>, Vec<QSelectPropertyChoice>)>,
    /// The drawing's saved filters, and the one loaded.
    pub saved: Vec<String>,
    pub saved_name: Option<String>,
    /// The loaded filter as it is stored, so an edited one shows "name *".
    pub saved_snapshot: Option<Filter>,
    /// A new name being typed for Save as.
    pub save_as: Option<String>,
    /// Editing a layer filter for the Layer manager (#2610): the name it is
    /// saved under. Rows read layer properties, and there is no type.
    pub layer_filter: Option<String>,
    /// The layer filter's name when the editor opened, so a renamed filter
    /// replaces the one it was.
    pub layer_filter_from: Option<String>,
    /// Opened with 'FILTER inside this command's "Select objects:".
    pub for_command: Option<String>,
    /// Layer mode: the filter this one sits under (`None`: at the top), and
    /// the filters it may go under.
    pub layer_filter_parent: Option<String>,
    pub layer_filter_parents: Vec<String>,
    /// A picked object's properties, each ticked to become a row.
    pub sample: Option<QSelectSample>,
    /// The filter as it was when the sample opened: the ticked rows are
    /// added to it live, so an untick can take its row out again.
    pub sample_base: Option<Filter>,
    /// Layer mode: what makes each found layer match, beside it.
    pub layer_reasons: Vec<String>,
    /// Layer mode: every layer, for From layer.
    pub all_layers: Vec<String>,
}

impl FilterDialogState {
    pub fn properties_for(&self, type_name: Option<&str>) -> &[QSelectPropertyChoice] {
        self.properties
            .iter()
            .find(|(t, _)| t.as_deref() == type_name)
            .map(|(_, list)| list.as_slice())
            .unwrap_or(&[])
    }

    pub fn condition(&self, row: FilterRow) -> Option<&Condition> {
        match row {
            FilterRow::Root(i) => match self.filter.items.get(i)? {
                Item::Condition(c) => Some(c),
                Item::Group(_) => None,
            },
            FilterRow::Group(g, i) => match self.filter.items.get(g)? {
                Item::Group(group) => group.conditions.get(i),
                Item::Condition(_) => None,
            },
        }
    }

    pub fn condition_mut(&mut self, row: FilterRow) -> Option<&mut Condition> {
        match row {
            FilterRow::Root(i) => match self.filter.items.get_mut(i)? {
                Item::Condition(c) => Some(c),
                Item::Group(_) => None,
            },
            FilterRow::Group(g, i) => match self.filter.items.get_mut(g)? {
                Item::Group(group) => group.conditions.get_mut(i),
                Item::Condition(_) => None,
            },
        }
    }

    /// Why Select can't run yet, if it can't: a number property compared
    /// with something that isn't a number.
    pub fn problem(&self) -> Option<String> {
        let conditions = self.filter.items.iter().flat_map(|item| match item {
            Item::Condition(c) => std::slice::from_ref(c).iter(),
            Item::Group(group) => group.conditions.iter(),
        });
        for condition in conditions {
            let Some(property) = condition.property.as_deref() else {
                continue;
            };
            if condition.op == Op::Any {
                continue;
            }
            let number = self
                .properties_for(condition.type_filter.as_deref())
                .iter()
                .find(|p| p.field == property)
                .is_some_and(|p| matches!(p.editor, super::QSelectValueEditor::Number));
            if number
                && !crate::filter::compare::is_pattern(&condition.value)
                && crate::entities::common::parse_shown_number(&condition.value).is_none()
            {
                return Some(crate::t!("Enter a valid number.").into_owned());
            }
        }
        None
    }
}
