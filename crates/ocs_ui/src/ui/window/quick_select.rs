//! Quick Select: the edits the dialog makes to its own state.

use crate::filter::QSelectState;
use crate::ui::messages::QSelectMsg;

/// What the application does after an edit to the dialog's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QSelectRefresh {
    Nothing,
    /// Count and show the matches again.
    Matches,
    /// List the property's values again, then count the matches.
    ValuesAndMatches,
    /// A value is being typed: count once the typing pauses.
    TypedValue,
}

/// Applies a message that only edits the dialog's state. Answers what to
/// refresh after it, or hands the message back when it needs the drawing.
pub fn edit(state: &mut QSelectState, msg: QSelectMsg) -> Result<QSelectRefresh, QSelectMsg> {
    use QSelectRefresh::*;
    Ok(match msg {
        QSelectMsg::SetProperty(property) => {
            state.property = property;
            state.value.clear();
            state.error = None;
            state.normalize_operator();
            ValuesAndMatches
        }
        QSelectMsg::SetOperator(op) => {
            state.operator = op;
            state.error = None;
            Matches
        }
        QSelectMsg::InputValue(value) => {
            state.value = value;
            state.error = None;
            TypedValue
        }
        QSelectMsg::SetValue(value) => {
            state.value = value;
            state.error = None;
            Matches
        }
        QSelectMsg::SetMode(mode) => {
            state.mode = mode;
            state.error = None;
            Matches
        }
        QSelectMsg::SetResult(result) => {
            state.result = result;
            Nothing
        }
        QSelectMsg::SetParts(parts) => {
            state.parts = parts;
            Nothing
        }
        QSelectMsg::SetTarget(target) => {
            state.target = target;
            Nothing
        }
        QSelectMsg::SetSetName(name) => {
            state.set_name = name;
            Nothing
        }
        QSelectMsg::SetShow(show) => {
            state.show = show;
            Matches
        }
        QSelectMsg::SampleToggle(index) => {
            if let Some(row) = state.sample.as_mut().and_then(|s| s.rows.get_mut(index)) {
                row.1 = !row.1;
            }
            Nothing
        }
        QSelectMsg::SampleCancel => {
            state.sample = None;
            Nothing
        }
        QSelectMsg::AddCondition => {
            let condition = state.draft_condition();
            if let Some(error) = condition.validation_error() {
                state.error = Some(error);
                return Ok(Nothing);
            }
            match state.editing_condition.take() {
                Some(index) => {
                    if let Some(existing) = state.conditions.get_mut(index) {
                        *existing = condition;
                    }
                }
                None => state.conditions.push(condition),
            }
            state.error = None;
            Matches
        }
        QSelectMsg::RemoveCondition(index) => {
            if index < state.conditions.len() {
                state.conditions.remove(index);
                state.editing_condition = match state.editing_condition {
                    Some(editing) if editing == index => None,
                    Some(editing) if editing > index => Some(editing - 1),
                    other => other,
                };
            }
            state.error = None;
            Matches
        }
        QSelectMsg::ClearConditions => {
            state.conditions.clear();
            state.editing_condition = None;
            state.error = None;
            Matches
        }
        QSelectMsg::CancelEdit => {
            state.editing_condition = None;
            state.error = None;
            Nothing
        }
        other => return Err(other),
    })
}
