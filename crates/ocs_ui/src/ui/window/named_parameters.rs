//! Named-parameter table editor using buffered `(name, formula)` rows.
//! edited in a working buffer (`OpenCADStudio::named_parameter_editor_rows`)
//! and committed to `Scene::named_parameters` only on Apply or Save — matching
//! the alias editor's "closing discards unapplied edits" convention, which
//! suits a formula table even better: `ParameterTable::set` validates (and
//! can reject) a formula immediately, so typing a not-yet-finished name or
//! formula must not touch the live table on every keystroke.
//!
//! Unlike the alias editor, each row also shows a live-computed resolved
//! value or error (`preview`, below) — built fresh from the whole buffer on
//! every render, not cached: the same "cheap enough to recompute from
//! scratch" philosophy `ParameterTable`/`parametric_solve.rs` already use
//! throughout this project, and it means the preview reflects circular/
//! undefined-reference problems across rows immediately, before Apply.

use crate::ui::message::Message;
use crate::scene::named_parameters::{ParameterKinds, ParameterTable, UnitTable};
use crate::scene::Scene;
use crate::t;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::dialog_button;
use document::EntityType;
use document::types::Handle;
use iced::widget::tooltip::Position as TipPos;
use iced::widget::{Space, button, column, container, row, scrollable, text, text_input, tooltip};
use iced::{Background, Element, Length, Theme};

/// Short "Kind handle" label for an entity without a user-facing name.
fn entity_label(scene: &Scene, handle: Handle) -> String {
    match scene.session.document.get_entity(handle) {
        Some(EntityType::Line(_)) => format!("Line {handle}"),
        Some(EntityType::Circle(_)) => format!("Circle {handle}"),
        Some(EntityType::Arc(_)) => format!("Arc {handle}"),
        Some(_) => format!("Entity {handle}"),
        None => format!("(erased {handle})"),
    }
}

/// One line per constraint currently driven by `name`, e.g.
/// `"Distance: Line 0x2A, Line 0x2B"` — empty when nothing references it
/// yet (a parameter defined but not yet used by any constraint).
fn usage_lines(scene: &Scene, name: &str) -> Vec<String> {
    scene
        .parameter_usage(name)
        .iter()
        .map(|u| {
            let entities = u
                .entities
                .iter()
                .map(|h| entity_label(scene, *h))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{:?}: {entities}", u.kind)
        })
        .collect()
}

/// The "Used by" column's cell for one row: a compact kind-count summary
/// (e.g. `"Distance ×2, Radius ×1"`), with the full per-constraint entity
/// list (`usage_lines`) as a hover tooltip — the column is too narrow to
/// show entity lists inline once a parameter drives more than one or two
/// constraints. A blank name (a fresh, not-yet-named row) or a name driving
/// nothing shows a muted em dash instead.
fn used_by_cell<'a>(scene: &Scene, name: &str, property_readers: usize) -> Element<'a, Message> {
    if name.is_empty() {
        return Space::new().into();
    }
    let lines = usage_lines(scene, name);
    if lines.is_empty() && property_readers == 0 {
        return text("—").size(11).style(muted_style).into();
    }
    let mut counts: Vec<(String, usize)> = Vec::new();
    for line in &lines {
        let kind = line.split(':').next().unwrap_or(line).to_string();
        match counts.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, n)) => *n += 1,
            None => counts.push((kind, 1)),
        }
    }
    if property_readers > 0 {
        counts.push((t!("Properties").into_owned(), property_readers));
    }
    let summary = counts
        .iter()
        .map(|(k, n)| format!("{k} ×{n}"))
        .collect::<Vec<_>>()
        .join(", ");
    let mut body = column![].spacing(2);
    if property_readers > 0 {
        body = body.push(
            text(crate::tf!("Linked properties: {count}", count = property_readers).into_owned())
                .size(11),
        );
    }
    for line in &lines {
        body = body.push(text(line.clone()).size(11));
    }
    tooltip(
        text(summary).size(11).style(muted_style),
        container(body)
            .style(container::bordered_box)
            .padding([4, 8]),
        TipPos::Top,
    )
    .into()
}

/// Which column of a parameter row a text edit targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParamField {
    Name,
    Formula,
}

/// One working-buffer row. Free text until Apply — `ParameterTable::set`
/// does the real validation then, not on every keystroke.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParamEditorRow {
    /// Identity of an existing row across rename, removal and insertion before Apply.
    pub original_name: Option<String>,
    pub property_readers: usize,
    pub name: String,
    pub formula: String,
}

/// Right-hand lane reserved for the scrollbar so it never overlaps the ✕
/// column — same convention and value as `alias_editor::GUTTER`.
const GUTTER: f32 = 16.0;

fn danger_style(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(theme.palette().danger.base.color),
    }
}

/// Every buffer index sharing a (trimmed) name with at least one other
/// non-blank row — `ParameterTable::set` upserts by name, so two rows typed
/// with the same name would otherwise silently collapse into "whichever one
/// happens to `set` last wins," discarding the other's formula with no
/// indication anything was lost. Every row in a name collision is an error
/// ([`BufferedParameters::row_result`]) rather than a guess at which one the
/// user meant.
pub fn duplicate_name_rows(rows: &[ParamEditorRow]) -> std::collections::HashSet<usize> {
    let mut by_name: std::collections::HashMap<&str, Vec<usize>> = std::collections::HashMap::new();
    for (idx, row) in rows.iter().enumerate() {
        let name = row.name.trim();
        if !name.is_empty() {
            by_name.entry(name).or_default().push(idx);
        }
    }
    by_name
        .into_values()
        .filter(|idxs| idxs.len() > 1)
        .flatten()
        .collect()
}

/// The same proposed table, row errors and renames drive the dialog preview
/// and Apply. `kinds` says which of `previous` are lengths and which are
/// angles: a row refuses a unit of the other kind.
pub struct BufferedParameters {
    pub table: ParameterTable,
    pub duplicates: std::collections::HashSet<usize>,
    pub errors: Vec<Option<String>>,
    /// Renames of rows that were accepted; a rejected row renames nothing.
    pub renames: Vec<(String, String)>,
}

impl BufferedParameters {
    /// What the dialog shows for `row`, the row `idx` of the buffer: its value
    /// or its error. `None` for a blank row.
    fn row_result(&self, idx: usize, row: &ParamEditorRow) -> Option<Result<f64, String>> {
        if row.is_blank() {
            return None;
        }
        let name = row.name.trim();
        if self.duplicates.contains(&idx) {
            return Some(Err(format!("duplicate name '{name}'")));
        }
        if let Some(error) = &self.errors[idx] {
            return Some(Err(error.clone()));
        }
        Some(self.table.resolve(name).map_err(|e| e.to_string()))
    }

    /// The rows that stop Apply and Save, with the error each one shows.
    pub fn blocking_errors<'a>(
        &self,
        rows: &'a [ParamEditorRow],
        previous: &ParameterTable,
    ) -> Vec<(&'a str, String)> {
        rows.iter()
            .enumerate()
            .filter_map(|(idx, row)| {
                let error = self.row_result(idx, row)?.err()?;
                // A drawing can come with a parameter that has no value, for
                // example one that reads a name nothing defines. It is not the
                // fault of these edits, so it must not stop them.
                let refused = self.duplicates.contains(&idx) || self.errors[idx].is_some();
                let had_a_value = match row.original_name.as_deref() {
                    Some(name) => previous.resolve(name).is_ok(),
                    None => true,
                };
                (refused || had_a_value).then(|| (row.name.trim(), error))
            })
            .collect()
    }
}

pub fn buffered_parameters(
    rows: &[ParamEditorRow],
    previous: &ParameterTable,
    kinds: &ParameterKinds,
) -> BufferedParameters {
    let duplicates = duplicate_name_rows(rows);
    let mut accepted: Vec<bool> = (0..rows.len()).map(|idx| !duplicates.contains(&idx)).collect();
    // Whether a renamed row is accepted depends on the renames applied to the
    // others; the accepted set only shrinks, so this ends.
    loop {
        let renames: Vec<_> = rows
            .iter()
            .zip(&accepted)
            .filter(|(_, accepted)| **accepted)
            .filter_map(|(row, _)| row.rename())
            .collect();
        let (table, errors) = build_table(rows, previous, kinds, &duplicates, &renames);
        let still: Vec<bool> = accepted
            .iter()
            .zip(&errors)
            .map(|(accepted, error)| *accepted && error.is_none())
            .collect();
        let settled = rows
            .iter()
            .enumerate()
            .all(|(idx, row)| row.rename().is_none() || still[idx] == accepted[idx]);
        if settled {
            let renames = renames
                .into_iter()
                .map(|(old, new)| (old.to_owned(), new.to_owned()))
                .collect();
            return BufferedParameters {
                table,
                duplicates,
                errors,
                renames,
            };
        }
        accepted = still;
    }
}

fn build_table(
    rows: &[ParamEditorRow],
    previous: &ParameterTable,
    kinds: &ParameterKinds,
    duplicates: &std::collections::HashSet<usize>,
    renames: &[(&str, &str)],
) -> (ParameterTable, Vec<Option<String>>) {
    let mut table = ParameterTable::new();
    let mut errors = vec![None; rows.len()];
    for (idx, row) in rows.iter().enumerate() {
        let name = row.name.trim();
        if row.is_blank() || duplicates.contains(&idx) {
            continue;
        }
        let formula = row.formula.trim();
        let original = row
            .original_name
            .as_deref()
            .and_then(|name| previous.get(name));
        let result = if original.is_some_and(|p| p.source == formula) {
            // Not typed again, so it is worth what it was: no unit reading.
            let renamed = if renames.is_empty() {
                Ok(formula.to_string())
            } else {
                crate::scene::named_parameters::rename_references(formula, renames)
            };
            renamed.and_then(|source| table.set(name, &source))
        } else {
            let kind = kinds.get(row.original_name.as_deref().unwrap_or(name));
            crate::scene::named_parameters::typed_formula(formula, kind.copied())
                .and_then(|source| table.set(name, &source))
        };
        if let Err(error) = result {
            errors[idx] = Some(error.to_string());
        } else if let Some(p) = original {
            table.set_description(name, previous.description(&p.name));
        }
    }
    (table, errors)
}

impl ParamEditorRow {
    /// No name and no formula: a row that was added and not filled in.
    fn is_blank(&self) -> bool {
        self.name.trim().is_empty() && self.formula.trim().is_empty()
    }

    pub fn rename(&self) -> Option<(&str, &str)> {
        let old = self.original_name.as_deref()?;
        let new = self.name.trim();
        (old != new && !new.is_empty()).then_some((old, new))
    }
}

/// The value or the error of each row, and the kinds its values have once the
/// rows are applied. `driven` is what reads the parameters now
/// ([`Scene::driven_parameter_kinds`]).
fn preview(
    rows: &[ParamEditorRow],
    previous: &ParameterTable,
    driven: Vec<(String, UnitTable)>,
) -> (Vec<Option<Result<f64, String>>>, ParameterKinds) {
    let buffered = buffered_parameters(rows, previous, &previous.kinds(driven.iter().cloned()));
    // A renamed parameter keeps its readers.
    let kinds = buffered.table.kinds(driven.into_iter().map(|(name, kind)| {
        let new = buffered.renames.iter().find(|(old, _)| *old == name);
        (new.map_or(name, |(_, new)| new.clone()), kind)
    }));
    let results = rows
        .iter()
        .enumerate()
        .map(|(idx, row)| buffered.row_result(idx, row))
        .collect();
    (results, kinds)
}

/// Build the named-parameter editor content. `rows` is the live working
/// buffer; `scene` supplies the "Used by" column, computed against the
/// *live*, already-applied constraint set (`Scene::parameter_usage`) —
/// unapplied edits to a row's name in the buffer don't retroactively
/// relabel what's shown, same as the rest of this editor only takes effect
/// on Apply or Save.
pub fn view_window<'a>(
    rows: &'a [ParamEditorRow],
    apply_error: Option<&'a str>,
    scene: &'a Scene,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let title = text(t!("Named Parameters")).size(15);
    let hint = match apply_error {
        Some(error) => text(error).size(12).style(danger_style),
        None => text(t!(
            "Type a name and a formula (e.g. hole_dia = 12, hole_spacing = 2 * hole_dia + 1.5). Apply to save and re-solve; closing discards unapplied edits."
        )).size(11).style(muted_style),
    };

    let gutter = iced::Padding {
        top: 0.0,
        right: GUTTER,
        bottom: 0.0,
        left: 0.0,
    };
    const NAME_WIDTH: f32 = 120.0;
    const VALUE_WIDTH: f32 = 100.0;
    const USED_BY_WIDTH: f32 = 160.0;

    let head = container(
        row![
            container(text(t!("Name")).size(11).style(muted_style))
                .width(Length::Fixed(NAME_WIDTH)),
            container(text(t!("Formula")).size(11).style(muted_style)).width(sizing.width),
            container(text(t!("Value")).size(11).style(muted_style))
                .width(Length::Fixed(VALUE_WIDTH)),
            container(text(t!("Used by")).size(11).style(muted_style))
                .width(Length::Fixed(USED_BY_WIDTH)),
            Space::new().width(Length::Fixed(30.0)),
        ]
        .spacing(8),
    )
    .padding(gutter);

    let (results, kinds) = preview(
        rows,
        scene.named_parameters(),
        scene.driven_parameter_kinds(),
    );
    let mut list = column![].spacing(3);
    for (idx, row) in rows.iter().enumerate() {
        let name_box = text_input(t!("name").as_ref(), &row.name)
            .on_input(move |v| Message::NamedParameters(NamedParametersMsg::Input {
                idx,
                field: ParamField::Name,
                value: v,
            }))
            .size(13)
            .padding([3, 6])
            .width(Length::Fixed(NAME_WIDTH));
        let formula_box = text_input(t!("formula").as_ref(), &row.formula)
            .on_input(move |v| Message::NamedParameters(NamedParametersMsg::Input {
                idx,
                field: ParamField::Formula,
                value: v,
            }))
            .size(13)
            .padding([3, 6])
            .width(sizing.width);
        let value_cell: Element<'_, Message> = match results.get(idx).cloned().flatten() {
            Some(Ok(value)) => {
                let kind = kinds.get(row.name.trim()).copied();
                let shown = scene.parameter_value_display(value, kind);
                container(text(format!("= {shown}")).size(12).style(muted_style)).into()
            }
            Some(Err(msg)) => container(text(msg).size(11).style(danger_style)).into(),
            None => Space::new().into(),
        };
        let used_by_cell = used_by_cell(
            scene,
            row.original_name.as_deref().unwrap_or(row.name.trim()),
            row.property_readers,
        );
        let del = button(crate::ui::icons::themed_danger_text(
            crate::ui::icons::CLOSE,
            12.0,
        ))
        .on_press(Message::NamedParameters(NamedParametersMsg::Remove(idx)))
        .padding([2, 6])
        .style(button::danger);
        list = list.push(
            row![
                name_box,
                formula_box,
                container(value_cell).width(Length::Fixed(VALUE_WIDTH)),
                container(used_by_cell).width(Length::Fixed(USED_BY_WIDTH)),
                del
            ]
            .spacing(8)
            .align_y(iced::Center),
        );
    }

    let add = button(text(t!("+ Add parameter")).size(12))
        .on_press(Message::NamedParameters(NamedParametersMsg::Add))
        .padding([4, 10])
        .style(button::secondary);

    let footer = row![
        add,
        Space::new().width(sizing.width),
        dialog_button(
            t!("Apply"),
            Message::NamedParameters(NamedParametersMsg::Apply),
            false
        ),
        dialog_button(t!("Cancel"), Message::CloseModal, false),
        dialog_button(
            t!("Save"),
            Message::NamedParameters(NamedParametersMsg::Save),
            true
        ),
    ]
    .spacing(6)
    .align_y(iced::Center);

    container(
        column![
            title,
            hint,
            Space::new().height(6),
            head,
            scrollable(container(list).padding(gutter)).height(sizing.height),
            Space::new().height(6),
            footer,
        ]
        .spacing(6)
        .width(sizing.width)
        .height(sizing.height),
    )
    .padding(12)
    .width(sizing.width)
    .height(sizing.height)
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(theme.palette().background.base.color)),
        ..Default::default()
    })
    .into()
}


/// The named parameters palette: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum NamedParametersMsg {
    // ── Named Parameters (PARAMETERS) ───────────────────────────────────
    /// Open the named-parameter editor, seeding rows from the active tab's
    /// `Scene::named_parameters`.
    Open,
    /// Live edit of the name or formula in row `idx`.
    Input {
        idx: usize,
        field: ParamField,
        value: String,
    },
    /// Append a blank parameter row.
    Add,
    /// Remove parameter row `idx`.
    Remove(usize),
    /// Commit the edited rows to `Scene::named_parameters` (Apply button)
    /// and re-solve every constraint that reads a named parameter; stays
    /// open. Changes nothing when a row has an error.
    Apply,
    /// Apply, then close the dialog. It stays open when a row has an error.
    Save,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows' values, in a drawing where nothing reads a parameter.
    fn preview(
        rows: &[ParamEditorRow],
        previous: &ParameterTable,
    ) -> Vec<Option<Result<f64, String>>> {
        super::preview(rows, previous, Vec::new()).0
    }

    fn row(name: &str, formula: &str) -> ParamEditorRow {
        ParamEditorRow {
            original_name: None,
            property_readers: 0,
            name: name.to_string(),
            formula: formula.to_string(),
        }
    }

    #[test]
    fn preview_resolves_a_literal_and_a_cross_row_reference() {
        let rows = vec![
            row("hole_dia", "5"),
            row("hole_spacing", "2 * hole_dia + 1.5"),
        ];
        let results = preview(&rows, &ParameterTable::new());
        assert_eq!(results[0], Some(Ok(5.0)));
        assert_eq!(results[1], Some(Ok(11.5)));
    }

    #[test]
    fn preview_resolves_a_forward_reference_regardless_of_row_order() {
        // `plate_width` (row 0) references `plate_len` (row 1) -- defined
        // *after* it in the buffer. Order in the editor must not matter, same
        // as it doesn't for the real `ParameterTable`.
        let rows = vec![row("plate_width", "plate_len / 2"), row("plate_len", "20")];
        let results = preview(&rows, &ParameterTable::new());
        assert_eq!(results[0], Some(Ok(10.0)));
        assert_eq!(results[1], Some(Ok(20.0)));
    }

    #[test]
    fn preview_reports_a_cycle_on_the_row_that_closes_it() {
        let rows = vec![row("a", "b"), row("b", "a")];
        let results = preview(&rows, &ParameterTable::new());
        // Row 0 (a = b) is accepted first (b doesn't exist yet, no cycle);
        // row 1 (b = a) is the one that would close the loop and is rejected.
        assert!(
            matches!(results[0], Some(Ok(_)))
                || matches!(&results[0], Some(Err(e)) if e.contains("not defined"))
        );
        assert!(matches!(&results[1], Some(Err(e)) if e.to_lowercase().contains("circular")));
    }

    #[test]
    fn preview_leaves_a_blank_row_without_a_name_unflagged() {
        let rows = vec![row("", "")];
        assert_eq!(preview(&rows, &ParameterTable::new()), vec![None]);
    }

    #[test]
    fn preview_reports_a_malformed_formula_on_its_own_row() {
        let rows = vec![row("bad", "1 +")];
        let results = preview(&rows, &ParameterTable::new());
        assert!(matches!(&results[0], Some(Err(e)) if e.contains("formula error")));
    }

    #[test]
    fn preview_flags_every_row_sharing_a_duplicate_name_instead_of_picking_one() {
        let rows = vec![row("x", "1"), row("x", "2"), row("y", "3")];
        let results = preview(&rows, &ParameterTable::new());
        assert!(matches!(&results[0], Some(Err(e)) if e.contains("duplicate")));
        assert!(matches!(&results[1], Some(Err(e)) if e.contains("duplicate")));
        assert_eq!(
            results[2],
            Some(Ok(3.0)),
            "an unrelated row's name must not be affected"
        );
    }

    #[test]
    fn a_typed_row_reads_units_and_an_untouched_row_keeps_its_value() {
        use crate::entities::common::{set_unit_context, unit_context, UnitContext};
        let saved = unit_context();
        // An architectural inch drawing.
        set_unit_context(UnitContext {
            lunits: 4,
            insunits: 1,
            ..saved
        });
        let mut previous = ParameterTable::new();
        previous.set("old", "9-1/2").unwrap();
        let mut old = row("renamed", "9-1/2");
        old.original_name = Some("old".to_string());
        let rows = [old, row("typed", "9-1/2"), row("wide", "5'-9\" + renamed")];
        let driven = vec![("old".to_string(), UnitTable::Length)];
        let (results, kinds) = super::preview(&rows, &previous, driven);
        set_unit_context(saved);
        assert_eq!(results[0], Some(Ok(8.5)), "not typed again");
        assert_eq!(results[1], Some(Ok(9.5)));
        assert_eq!(results[2], Some(Ok(77.5)));
        assert_eq!(kinds.get("renamed"), Some(&UnitTable::Length));
        assert_eq!(kinds.get("typed"), None);
    }

    #[test]
    fn usage_lines_names_the_constraint_kind_and_its_entities() {
        use crate::scene::parametric_constraints::{
            ConstraintKind, ParametricRef, ParametricScope,
        };
        let mut scene = Scene::new();
        let line = scene.add_entity(document::EntityType::Line(
            document::entities::Line::from_points(
                document::types::Vector3::new(0.0, 0.0, 0.0),
                document::types::Vector3::new(10.0, 0.0, 0.0),
            ),
        ));
        scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace)
            .add(
                ConstraintKind::Distance,
                vec![ParametricRef::point(line, 0), ParametricRef::point(line, 1)],
                Some(crate::scene::named_parameters::DrivingValue::Named(
                    "gap".to_string(),
                )),
            );

        let lines = usage_lines(&scene, "gap");
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("Distance: Line "), "got {lines:?}");
        assert!(
            lines[0].contains(&format!("{line}")),
            "should name the actual entity handle, got {lines:?}"
        );
    }

    #[test]
    fn usage_lines_is_empty_for_a_parameter_nothing_references() {
        let scene = Scene::new();
        assert!(usage_lines(&scene, "unused").is_empty());
    }

    #[test]
    fn entity_label_reports_erased_for_a_dangling_handle() {
        let scene = Scene::new();
        let label = entity_label(&scene, document::types::Handle::new(999));
        assert!(label.starts_with("(erased "), "got {label}");
    }

    #[test]
    fn every_error_row_stops_apply_but_not_one_that_had_no_value() {
        let mut previous = ParameterTable::new();
        previous.set("open", "missing").unwrap();
        previous.set("width", "10").unwrap();
        let existing = |original: &str, name: &str, formula: &str| ParamEditorRow {
            original_name: Some(original.to_string()),
            ..row(name, formula)
        };
        let stopped_by = |rows: &[ParamEditorRow]| -> Vec<String> {
            buffered_parameters(rows, &previous, &ParameterKinds::default())
                .blocking_errors(rows, &previous)
                .into_iter()
                .map(|(name, _)| name.to_string())
                .collect()
        };
        let open = || existing("open", "open", "missing");
        let width = || existing("width", "width", "10");
        let none: [&str; 0] = [];
        assert_eq!(stopped_by(&[open(), width(), row("", " ")]), none);
        // A new row and a row that had a value, now without one.
        assert_eq!(
            stopped_by(&[open(), width(), row("new", "missing")]),
            ["new"]
        );
        assert_eq!(
            stopped_by(&[open(), existing("width", "width", "missing")]),
            ["width"]
        );
        // Refused rows stop it also when the parameter had no value.
        assert_eq!(
            stopped_by(&[existing("open", "open", "1 +"), width()]),
            ["open"]
        );
        assert_eq!(
            stopped_by(&[existing("open", "width", "missing"), width()]),
            ["width", "width"]
        );
        assert_eq!(stopped_by(&[open(), existing("width", "", "10")]), [""]);
        // A duplicated name has no value, so a row that reads it has none.
        let twice = [row("x", "1"), row("x", "2"), row("y", "x")];
        assert_eq!(stopped_by(&twice), ["x", "x", "y"]);
    }

    #[test]
    fn the_footer_sends_apply_cancel_and_save() {
        use iced_test::Simulator;
        let scene = Scene::new();
        let rows = [row("width", "10")];
        let sent = |label: std::borrow::Cow<'static, str>| {
            let view = view_window(&rows, None, &scene, crate::ui::modal::ModalSizing::FILL);
            let mut ui = Simulator::with_size(iced::Settings::default(), (820., 520.), view);
            ui.click(label.as_ref()).expect("the button");
            ui.into_messages().collect::<Vec<_>>()
        };
        assert!(matches!(
            sent(t!("Apply"))[..],
            [Message::NamedParameters(NamedParametersMsg::Apply)]
        ));
        assert!(matches!(sent(t!("Cancel"))[..], [Message::CloseModal]));
        assert!(matches!(
            sent(t!("Save"))[..],
            [Message::NamedParameters(NamedParametersMsg::Save)]
        ));
    }
}
