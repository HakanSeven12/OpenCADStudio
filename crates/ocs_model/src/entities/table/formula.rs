//! Cell formulas: reading, evaluating and rewriting their references.

use super::*;

pub fn table_cell_reference(reference: &str) -> Option<(usize, usize)> {
    let reference = reference.trim();
    let split = reference
        .char_indices()
        .find(|(_, ch)| ch.is_ascii_digit())?
        .0;
    let (letters, digits) = reference.split_at(split);
    if letters.is_empty() || digits.is_empty() {
        return None;
    }
    let mut column = 0usize;
    for ch in letters.chars() {
        if !ch.is_ascii_alphabetic() {
            return None;
        }
        column = column
            .checked_mul(26)?
            .checked_add(ch.to_ascii_uppercase() as usize - 'A' as usize + 1)?;
    }
    let row = digits.parse::<usize>().ok()?.checked_sub(1)?;
    Some((row, column.checked_sub(1)?))
}

/// A cell as an arithmetic operand: a blank cell is 0, text that is not a
/// number makes the whole expression fail (the cell keeps its literal text).
pub fn formula_cell_number(table: &Table, reference: &str) -> Option<f64> {
    let (row, column) = table_cell_reference(reference)?;
    let text = table
        .cell(row, column)
        .map(|cell| cell.text_value().trim())
        .unwrap_or("");
    if text.is_empty() {
        Some(0.0)
    } else {
        text.parse::<f64>().ok()
    }
}

/// The numeric cells a `SUM(A1:B2)` style range contributes. The walk is
/// clamped to the table: a range can name any `usize`
/// (`A1:A18446744073709551615`), and `cell()` would return None for every
/// out-of-bounds index anyway, so stopping at the last real row and column
/// collects the same values without an unbounded loop on the render path.
pub fn formula_range_values(table: &Table, first: &str, last: &str) -> Option<Vec<f64>> {
    let (r1, c1) = table_cell_reference(first)?;
    let (r2, c2) = table_cell_reference(last)?;
    let row_end = r1.max(r2).min(table.rows.len().saturating_sub(1));
    let col_end = c1.max(c2).min(table.columns.len().saturating_sub(1));
    let mut values = Vec::new();
    for row in r1.min(r2)..=row_end {
        for column in c1.min(c2)..=col_end {
            if let Some(value) = table
                .cell(row, column)
                .and_then(|cell| cell.text_value().trim().parse::<f64>().ok())
            {
                values.push(value);
            }
        }
    }
    Some(values)
}

/// Evaluates the arithmetic half of a table formula using `ocs_expr`:
/// numbers, cell references, `+ - * / ^`, parentheses and the aggregate
/// functions. A returned `None` means the body is not a well-formed
/// expression, so the cell keeps its literal text.
fn evaluate_table_formula_body(table: &Table, body: &str) -> Option<f64> {
    struct TableFormulaEnv<'a> {
        table: &'a Table,
    }

    impl ocs_expr::ScalarEnv for TableFormulaEnv<'_> {
        type Error = ();

        fn resolve_ident(&mut self, name: &str, _span: std::ops::Range<usize>) -> Result<f64, ()> {
            formula_cell_number(self.table, name).ok_or(())
        }

        fn eval_call(
            &mut self,
            name: &str,
            args: &[ocs_expr::Expr],
            _span: std::ops::Range<usize>,
        ) -> Result<f64, ()> {
            let (first, last) = match args {
                [ocs_expr::Expr {
                    kind: ocs_expr::ExprKind::Range(first, last),
                    ..
                }] => (first.as_str(), last.as_str()),
                [ocs_expr::Expr {
                    kind: ocs_expr::ExprKind::Ident(cell),
                    ..
                }] => (cell.as_str(), cell.as_str()),
                _ => return Err(()),
            };
            let values = formula_range_values(self.table, first, last).ok_or(())?;
            match name.to_ascii_uppercase().as_str() {
                "SUM" => Ok(values.iter().sum()),
                "AVERAGE" | "AVG" if !values.is_empty() => {
                    Ok(values.iter().sum::<f64>() / values.len() as f64)
                }
                "COUNT" => Ok(values.len() as f64),
                "MIN" if !values.is_empty() => {
                    Ok(values.iter().copied().fold(f64::INFINITY, f64::min))
                }
                "MAX" if !values.is_empty() => {
                    Ok(values.iter().copied().fold(f64::NEG_INFINITY, f64::max))
                }
                _ => Err(()),
            }
        }

        fn unsupported(&mut self, _expr: &ocs_expr::Expr) {}
    }

    let expr = ocs_expr::parse_expr(body, ocs_expr::ParseOptions::TABLE).ok()?;
    ocs_expr::eval_scalar(&expr, &mut TableFormulaEnv { table }).ok()
}

pub fn evaluate_table_formula(table: &Table, expression: &str) -> Option<String> {
    let body = expression.trim().strip_prefix('=')?.trim();
    // A formula that read a deleted cell shows the error a spreadsheet shows.
    if body.contains("#REF!") {
        return Some("#REF!".to_string());
    }
    if let Some((row, column)) = table_cell_reference(body) {
        return table
            .cell(row, column)
            .map(|cell| cell.text_value().to_string());
    }
    evaluate_table_formula_body(table, body).map(|value| value.to_string())
}

/// A formula cell the field evaluator cannot resolve (`=Sum(B4:H4)` over
/// cells that are themselves formulas holding a nested field such as
/// `CustomDP.Name`: the evaluator reads those cells without a field
/// context, so the nested field stays unresolved and the whole formula
/// shows nothing). Here each nested field is replaced by the number it
/// shows and each field cell by what it shows, then the plain formula
/// evaluator runs; a blank cell is skipped by the aggregate functions.
pub(super) fn formula_over_formula_cells(
    document: &document::Document,
    table: &Table,
    field: document::Handle,
) -> Option<String> {
    thread_local! {
        static DEPTH: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    }
    // ponytail: every level re-evaluates all field cells of the table, so the
    // cost is (field cells)^depth; two levels cover a Sum over formula cells.
    // Cache per-cell values if deeper chains are needed.
    let depth = DEPTH.with(|d| d.get());
    if depth >= 2 {
        return None;
    }
    let mut def = document.fields.get(&field)?;
    if def.evaluator == "_text" {
        def = document
            .fields
            .values()
            .find(|f| f.owner == def.handle && f.evaluator == "AcExpr")?;
    }
    if def.evaluator != "AcExpr" {
        return None;
    }
    let mut kids: Vec<_> = document
        .fields
        .values()
        .filter(|f| f.owner == def.handle)
        .collect();
    kids.sort_by_key(|f| u64::from(f.handle));
    let body = def.code.trim().strip_prefix(r"\AcExpr")?;
    // Replace each `%<…>%` marker by the text its field shows.
    let mut expression = String::new();
    let mut rest = body;
    while let Some(start) = rest.find("%<") {
        expression.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after.find(">%")?;
        let inner = after[..end].trim();
        let shown = if let Some(index) = inner.strip_prefix(r"\_FldIdx ") {
            let kid = kids.get(index.trim().parse::<usize>().ok()?)?;
            crate::entities::field::evaluate(document, &kid.code, &[], Some(table.common.handle))?
        } else {
            crate::entities::field::evaluate(document, inner, &[], Some(table.common.handle))?
        };
        expression.push_str(shown.trim());
        rest = &after[end + 2..];
    }
    expression.push_str(rest);
    let (expression, number_format) = match expression.split_once(r"\f ") {
        Some((body, format)) => (body.trim().to_string(), Some(format.trim().to_string())),
        None => (expression.trim().to_string(), None),
    };
    // Field cells show what they show; the plain evaluator reads that.
    DEPTH.with(|d| d.set(depth + 1));
    let mut shown_table = table.clone();
    for (row, cells) in table.rows.iter().enumerate() {
        for (column, cell) in cells.cells.iter().enumerate() {
            if cell.contents.first().is_some_and(|c| c.field_handle.is_some()) {
                let text = shown_cell_text_of(document, table, cell);
                if let Some(target) = shown_table.cell_mut(row, column) {
                    target.set_text(&text);
                }
            }
        }
    }
    DEPTH.with(|d| d.set(depth));
    let value = evaluate_table_formula(&shown_table, &format!("={expression}"))?;
    // The number format kept after the formula (`\f "%lu2%pr1"`) applies to
    // the total as it does to any other formula cell.
    Some(match number_format.filter(|format| !format.is_empty()) {
        Some(format) => crate::entities::field::evaluate(
            document,
            &format!(r"\AcExpr ({value}) \f {format}"),
            &[],
            Some(table.common.handle),
        )
        .unwrap_or(value),
        None => value,
    })
}

fn shown_cell_text_of(
    document: &document::Document,
    table: &Table,
    cell: &document::entities::table::TableCell,
) -> String {
    cell.contents
        .iter()
        .map(|content| content_display_value(document, table, content))
        .collect::<Vec<_>>()
        .join("|")
}

/// A formula typed into a cell ("=A1+C1") is plain text, which other
/// programs keep showing as typed. Turns the cell into a formula field
/// (`\AcExpr (A1+C1)`), the form a formula cell is stored in, holding the
/// value the screen shows. A formula that does not evaluate stays as text.
/// Returns whether the cell changed.
pub fn typed_formula_to_field(
    document: &mut document::Document,
    table: document::Handle,
    row: usize,
    column: usize,
) -> bool {
    typed_formula_to_field_with_format(document, table, row, column, None)
}

/// `typed_formula_to_field` with a number format kept after the formula
/// (`\f "%lu2%pr3"`, from `cell_formula_format`): the field shows its
/// value in that format, as the formula it replaces did.
pub fn typed_formula_to_field_with_format(
    document: &mut document::Document,
    table: document::Handle,
    row: usize,
    column: usize,
    format: Option<&str>,
) -> bool {
    let Some(document::EntityType::Table(source)) = document.get_entity(table) else {
        return false;
    };
    let Some([content]) = source
        .cell(row, column)
        .map(|cell| cell.contents.as_slice())
    else {
        return false;
    };
    if content.field_handle.is_some() {
        return false;
    }
    let typed = content.clone();
    let raw = format_cell_value(&content.value);
    let Some(body) = raw.trim().strip_prefix('=').map(str::trim) else {
        return false;
    };
    if body.is_empty() {
        return false;
    }
    let Some(shown) = evaluate_table_formula(source, &raw) else {
        return false;
    };
    let (code, shown) = match format.map(str::trim).filter(|f| !f.is_empty()) {
        Some(format) => {
            let code = format!("\\AcExpr ({body}) {format}");
            let formatted = crate::entities::field::evaluate(document, &code, &[], Some(table));
            (code, formatted.unwrap_or(shown))
        }
        None => (format!("\\AcExpr ({body})"), shown),
    };
    if document
        .set_table_cell_field(
            table,
            row,
            column,
            "%<\\_FldIdx 0>%",
            vec![document::fields::NewField::new(code, shown)],
        )
        .is_none()
    {
        return false;
    }
    // The field is a new content; it keeps the format the typed one had.
    if let Some(document::EntityType::Table(target)) = document.get_entity_mut(table) {
        if let Some(field) = target
            .cell_mut(row, column)
            .and_then(|cell| cell.contents.first_mut())
        {
            keep_content_format(&typed, field);
        }
    }
    true
}

/// A content that takes another's place (text typed over a field, a typed
/// formula turned into its field) keeps the format the old one had: text
/// height and style, colour, rotation, alignment, data type and picture,
/// with the flags that say which of them the content sets.
pub fn keep_content_format(
    from: &document::entities::table::CellContent,
    to: &mut document::entities::table::CellContent,
) {
    to.text_height = from.text_height;
    to.text_style_handle = from.text_style_handle;
    to.text_style_name = from.text_style_name.clone();
    to.color = from.color;
    to.rotation = from.rotation;
    to.alignment = from.alignment;
    to.format_override_flags = from.format_override_flags;
    to.format_property_flags = from.format_property_flags;
    to.format_value_data_type = from.format_value_data_type;
    to.format_value_unit_type = from.format_value_unit_type;
    to.value_format = from.value_format.clone();
}

/// A formula cell's formula ("=A1+C1") and the text after it (its number
/// format, or empty).
fn cell_formula_parts(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
) -> Option<(String, String)> {
    cell_formula_parts_with(document, table, row, column, false)
        .map(|(formula, tail, _)| (formula, tail))
}

/// A formula cell's formula as the editor shows it, a field inside the
/// formula (the 455 of `=(B7*455)/1000`, as a saved drawing stores one) written as
/// its value. `None` for a cell that is not a formula field. Editing such a
/// text and saving it stores the values, not the fields.
pub fn cell_formula_shown(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
) -> Option<String> {
    cell_formula_parts_with(document, table, row, column, true).map(|(formula, ..)| formula)
}

/// A field inside a shown formula: where its value sits in the formula text
/// (byte range, the leading `=` counted) and the field's code, with the
/// objects its object ids refer to.
#[derive(Clone, Debug, PartialEq)]
pub struct FormulaOperand {
    pub range: std::ops::Range<usize>,
    pub code: String,
    pub objects: Vec<document::Handle>,
}

/// The fields inside the formula `cell_formula_shown` returns, in order.
pub fn cell_formula_operands(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
) -> Vec<FormulaOperand> {
    cell_formula_parts_with(document, table, row, column, true)
        .map(|(.., operands)| operands)
        .unwrap_or_default()
}

/// The number format after a formula cell's formula, for a formula holding
/// fields too (see `cell_formula_shown`).
pub fn cell_formula_shown_format(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
) -> Option<String> {
    cell_formula_parts_with(document, table, row, column, true)
        .map(|(_, format, _)| format)
        .filter(|format| !format.is_empty())
}

/// `code` with each `%<field>%` operand replaced by the field's value.
fn expand_operands(
    document: &document::Document,
    table: &Table,
    code: &str,
    objects: &[document::Handle],
    operands: &mut Vec<FormulaOperand>,
) -> Option<String> {
    let mut out = String::new();
    let mut rest = code;
    while let Some(start) = rest.find("%<") {
        out.push_str(&rest[..start]);
        let inner = &rest[start + 2..];
        // An operand may hold operands of its own.
        let (mut depth, mut end, mut at) = (1usize, None, 0usize);
        while at < inner.len() {
            if inner[at..].starts_with("%<") {
                depth += 1;
                at += 2;
            } else if inner[at..].starts_with(">%") {
                depth -= 1;
                if depth == 0 {
                    end = Some(at);
                    break;
                }
                at += 2;
            } else {
                at += inner[at..].chars().next().map_or(1, char::len_utf8);
            }
        }
        let end = end?;
        let host = Some(table.common.handle);
        let value = crate::entities::field::evaluate(document, &inner[..end], objects, host)?;
        // The `=` the formula text starts with is one byte.
        let from = out.len() + 1;
        out.push_str(&value);
        operands.push(FormulaOperand {
            range: from..out.len() + 1,
            code: inner[..end].to_string(),
            objects: objects.to_vec(),
        });
        rest = &inner[end + 2..];
    }
    out.push_str(rest);
    Some(out)
}

fn cell_formula_parts_with(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
    expand: bool,
) -> Option<(String, String, Vec<FormulaOperand>)> {
    let [content] = table.cell(row, column)?.contents.as_slice() else {
        return None;
    };
    let field = |h| match document.objects.get(&h) {
        Some(document::objects::ObjectType::Field(f)) => Some(&**f),
        _ => None,
    };
    let mut current = field(content.field_handle?)?;
    // The container carries the template; the formula sits in its child.
    if current.evaluator_id == "_text" {
        if current.code.trim() != "%<\\_FldIdx 0>%" {
            return None;
        }
        let [child] = current.child_fields.as_slice() else {
            return None;
        };
        current = field(*child)?;
    }
    let inlined = if expand && !current.child_fields.is_empty() {
        document::fields::inline_code(document, current.handle)
    } else {
        None
    };
    if let Some((code, objects)) = inlined {
        let (body, tail) = split_expression_code(&code)?;
        let mut operands = Vec::new();
        let body = expand_operands(document, table, body, &objects, &mut operands)?;
        if body.is_empty() || !(tail.is_empty() || tail.starts_with("\\f")) {
            return None;
        }
        return Some((format!("={body}"), tail.to_string(), operands));
    }
    let (body, tail) = split_expression_code(&current.code)?;
    // After the formula only a number format may follow (`\f "%lu2%pr3"`,
    // as the reference and the Field dialog write it).
    if body.is_empty()
        || body.contains("%<")
        || !current.child_fields.is_empty()
        || !(tail.is_empty() || tail.starts_with("\\f"))
    {
        return None;
    }
    Some((format!("={body}"), tail.to_string(), Vec::new()))
}

/// The formula a formula-field cell holds, as typed ("=A1+C1"): the cell's
/// only content is a field whose one child is `\AcExpr (body)`, a number
/// format after it allowed. `None` for any other cell, a nested or mixed
/// field included.
pub fn cell_formula_text(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
) -> Option<String> {
    cell_formula_parts(document, table, row, column).map(|(formula, _)| formula)
}

/// The number format after a formula cell's formula (`\f "%lu2%pr3"`), so
/// an edit of the formula keeps it. `None` when the cell has none.
pub fn cell_formula_format(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
) -> Option<String> {
    cell_formula_parts(document, table, row, column)
        .map(|(_, format)| format)
        .filter(|format| !format.is_empty())
}

/// `\AcExpr (body) tail` split into the body, which may hold parentheses
/// of its own (`Sum(B4:G4)`), and what follows its closing parenthesis.
pub(super) fn split_expression_code(code: &str) -> Option<(&str, &str)> {
    let rest = code.trim().strip_prefix("\\AcExpr")?.trim_start();
    if !rest.starts_with('(') {
        return None;
    }
    let mut depth = 0usize;
    for (offset, ch) in rest.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((rest[1..offset].trim(), rest[offset + 1..].trim()));
                }
            }
            _ => {}
        }
    }
    None
}

/// Rewrite a formula cell's picture text to its computed value: the picture
/// block is what a file stores and other programs draw, and it must show the
/// same result the screen shows, not the raw "=A1+C1". Returns the picture
/// MTEXT handles whose text changed.
pub fn refresh_picture_formulas(
    document: &mut document::Document,
    table: document::Handle,
) -> Vec<document::Handle> {
    let Some(document::EntityType::Table(source)) = document.get_entity(table) else {
        return Vec::new();
    };
    let mut source = (**source).clone();
    // An edited table lets go of its picture handle but keeps the name; the
    // block is still there, and the picture lookup resolves through it.
    if source.block_record_handle.is_none() {
        if let Some(record) = document.block_records.get(&source.block_name) {
            source.block_record_handle = Some(record.handle);
        }
    }
    let mut updates: Vec<(document::Handle, String)> = Vec::new();
    let mut cells: Vec<(usize, usize, String)> = Vec::new();
    for row in 0..source.rows.len() {
        for column in 0..source.columns.len() {
            let Some(cell) = source.cell(row, column) else {
                continue;
            };
            let Some(content) = cell.contents.first() else {
                continue;
            };
            let raw = format_cell_value(&content.value);
            // A formula field keeps the value it had when last evaluated;
            // the cell and its picture follow the cells it reads.
            let formula_field = content
                .field_handle
                .is_some_and(|handle| is_formula_field(document, handle));
            if !formula_field && !raw.trim_start().starts_with('=') {
                continue;
            }
            let shown = content_display_value(document, &source, content);
            if shown == raw {
                continue;
            }
            if formula_field {
                cells.push((row, column, shown.clone()));
            }
            if let Some(picture) = cell_picture(document, &source, row, column) {
                for &member in &picture.members {
                    updates.push((member, shown.clone()));
                }
            }
        }
    }
    if let Some(document::EntityType::Table(target)) = document.get_entity_mut(table) {
        for (row, column, shown) in cells {
            if let Some(content) = target
                .cell_mut(row, column)
                .and_then(|cell| cell.contents.first_mut())
            {
                content.value.text = shown.clone();
                content.value.formatted_value = shown;
            }
        }
    }
    let mut changed = Vec::new();
    for (handle, text) in updates {
        if let Some(document::EntityType::MText(entity)) = document.get_entity_mut(handle) {
            if entity.value != text {
                entity.value = text;
                changed.push(handle);
            }
        }
    }
    changed
}

/// Whether a cell's field is one formula: a `_text` container whose only
/// child is an `AcExpr` field.
pub fn is_formula_field(document: &document::Document, container: document::Handle) -> bool {
    use document::objects::ObjectType;
    let Some(ObjectType::Field(container)) = document.objects.get(&container) else {
        return false;
    };
    let [child] = container.child_fields.as_slice() else {
        return false;
    };
    matches!(
        document.objects.get(child),
        Some(ObjectType::Field(child)) if child.evaluator_id == "AcExpr"
    )
}

/// A formula filled `rows` down and `columns` right: each cell reference
/// ("A5", not a function name such as "SUM") moves with the cell, as a
/// spreadsheet's fill does. `None` when a reference would move above the
/// first row or left of the first column.
pub fn shift_formula_references(
    formula: &str,
    rows: isize,
    columns: isize,
) -> Option<String> {
    let chars: Vec<char> = formula.chars().collect();
    let mut out = String::with_capacity(formula.len());
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        let word_start = index == 0 || {
            let before = chars[index - 1];
            !(before.is_ascii_alphanumeric() || before == '_' || before == '.')
        };
        if !(word_start && ch.is_ascii_alphabetic()) {
            out.push(ch);
            index += 1;
            continue;
        }
        let mut end = index;
        while end < chars.len() && chars[end].is_ascii_alphanumeric() {
            end += 1;
        }
        let word: String = chars[index..end].iter().collect();
        let letters = word.chars().take_while(char::is_ascii_alphabetic).count();
        let is_reference = letters <= 3
            && letters < word.len()
            && word[letters..].chars().all(|ch| ch.is_ascii_digit());
        match is_reference.then(|| table_cell_reference(&word)).flatten() {
            Some((row, column)) => {
                let row = row.checked_add_signed(rows)?;
                let column = column.checked_add_signed(columns)?;
                out.push_str(&column_letters(column));
                out.push_str(&(row + 1).to_string());
            }
            None => out.push_str(&word),
        }
        index = end;
    }
    Some(out)
}

/// A column's letters: 0 is "A", 25 "Z", 26 "AA".
pub(super) fn column_letters(mut column: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push((b'A' + (column % 26) as u8) as char);
        if column < 26 {
            break;
        }
        column = column / 26 - 1;
    }
    letters.iter().rev().collect()
}

/// A row or column insert or delete, as the references in a table's
/// formulas see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableLineEdit {
    InsertRows { at: usize, count: usize },
    DeleteRows { first: usize, last: usize },
    InsertColumns { at: usize, count: usize },
    DeleteColumns { first: usize, last: usize },
}

impl TableLineEdit {
    fn is_rows(self) -> bool {
        matches!(self, Self::InsertRows { .. } | Self::DeleteRows { .. })
    }

    /// Where row or column `index` (whichever the edit is about) is after
    /// the edit: `None` when it was deleted.
    pub(super) fn map(self, index: usize) -> Option<usize> {
        match self {
            Self::InsertRows { at, count } | Self::InsertColumns { at, count } => {
                Some(if index >= at { index + count } else { index })
            }
            Self::DeleteRows { first, last } | Self::DeleteColumns { first, last } => {
                if index < first {
                    Some(index)
                } else if index <= last {
                    None
                } else {
                    Some(index - (last - first + 1))
                }
            }
        }
    }

    /// The span `lo..=hi` of a range after the edit: deleted rows or columns
    /// drop out of it, and `None` when all of them were deleted.
    fn map_span(self, lo: usize, hi: usize) -> Option<(usize, usize)> {
        match self {
            Self::DeleteRows { first, last } | Self::DeleteColumns { first, last } => {
                let gone = last - first + 1;
                let start = if lo < first {
                    lo
                } else if lo <= last {
                    first
                } else {
                    lo - gone
                };
                if hi < first {
                    Some((start, hi))
                } else if hi > last {
                    Some((start, hi - gone))
                } else if lo < first {
                    Some((start, first - 1))
                } else {
                    None
                }
            }
            _ => Some((self.map(lo)?, self.map(hi)?)),
        }
    }
}

/// A formula after a row or column insert or delete, as a spreadsheet keeps
/// it: each cell reference follows its cell, a range grows or shrinks with
/// the rows or columns inside it, and a reference to a deleted cell (a
/// range all of whose cells were deleted) becomes `#REF!`.
pub fn remap_formula_references(formula: &str, edit: TableLineEdit) -> String {
    let chars: Vec<char> = formula.chars().collect();
    // A cell reference starting at `start`: where it ends and its cell.
    let reference_at = |start: usize| -> Option<(usize, (usize, usize))> {
        if !chars.get(start)?.is_ascii_alphabetic() {
            return None;
        }
        if start > 0 {
            let before = chars[start - 1];
            if before.is_ascii_alphanumeric() || before == '_' || before == '.' {
                return None;
            }
        }
        let mut end = start;
        while end < chars.len() && chars[end].is_ascii_alphanumeric() {
            end += 1;
        }
        let word: String = chars[start..end].iter().collect();
        let letters = word.chars().take_while(char::is_ascii_alphabetic).count();
        let is_reference = letters <= 3
            && letters < word.len()
            && word[letters..].chars().all(|ch| ch.is_ascii_digit())
            // a function name such as LOG10( is not a cell
            && chars.get(end) != Some(&'(');
        is_reference
            .then(|| table_cell_reference(&word))
            .flatten()
            .map(|cell| (end, cell))
    };
    let cell_text =
        |(row, column): (usize, usize)| format!("{}{}", column_letters(column), row + 1);
    let mut out = String::with_capacity(formula.len());
    let mut index = 0;
    while index < chars.len() {
        let Some((end, first)) = reference_at(index) else {
            // A word that is no reference is copied whole, so that its tail
            // ("SUM2X") is not read as one.
            let mut next = index + 1;
            if chars[index].is_ascii_alphanumeric() || chars[index] == '_' {
                while next < chars.len()
                    && (chars[next].is_ascii_alphanumeric() || chars[next] == '_')
                {
                    next += 1;
                }
            }
            out.extend(&chars[index..next]);
            index = next;
            continue;
        };
        let range = (chars.get(end) == Some(&':'))
            .then(|| reference_at(end + 1))
            .flatten();
        match range {
            Some((range_end, last)) => {
                let (rows, columns) = (
                    (first.0.min(last.0), first.0.max(last.0)),
                    (first.1.min(last.1), first.1.max(last.1)),
                );
                let moved = if edit.is_rows() {
                    edit.map_span(rows.0, rows.1).map(|rows| (rows, columns))
                } else {
                    edit.map_span(columns.0, columns.1)
                        .map(|columns| (rows, columns))
                };
                match moved {
                    Some((rows, columns)) => {
                        out.push_str(&cell_text((rows.0, columns.0)));
                        out.push(':');
                        out.push_str(&cell_text((rows.1, columns.1)));
                    }
                    None => out.push_str("#REF!"),
                }
                index = range_end;
            }
            None => {
                let (row, column) = first;
                let moved = if edit.is_rows() {
                    edit.map(row).map(|row| (row, column))
                } else {
                    edit.map(column).map(|column| (row, column))
                };
                match moved {
                    Some(cell) => out.push_str(&cell_text(cell)),
                    None => out.push_str("#REF!"),
                }
                index = end;
            }
        }
    }
    out
}

/// A formula field's code (`\AcExpr (D5*515/1000)`, possibly followed by a
/// format) with the references of its expression remapped; `None` when the
/// code holds no expression.
pub(super) fn remap_expression_code(code: &str, edit: TableLineEdit) -> Option<String> {
    let start = code.find("\\AcExpr")? + "\\AcExpr".len();
    let open = start + code[start..].find('(')?;
    let mut depth = 0usize;
    let mut close = None;
    for (offset, ch) in code[open..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(open + offset);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    Some(format!(
        "{}{}{}",
        &code[..=open],
        remap_formula_references(&code[open + 1..close], edit),
        &code[close..]
    ))
}

/// After a row or column insert or delete made to table `table`: every
/// formula of the table (a formula field or a typed "=A1+B1") reads the same
/// cells it read before, and a formula that read a deleted cell reads
/// `#REF!`, as in a spreadsheet. Returns whether a formula changed.
pub fn remap_table_formulas(
    document: &mut document::Document,
    table: document::Handle,
    edit: TableLineEdit,
) -> bool {
    use document::objects::ObjectType;
    let Some(document::EntityType::Table(source)) = document.get_entity(table) else {
        return false;
    };
    let containers: std::collections::HashSet<document::Handle> = source
        .rows
        .iter()
        .flat_map(|row| &row.cells)
        .flat_map(|cell| &cell.contents)
        .filter_map(|content| content.field_handle)
        .collect();
    let expressions: Vec<(document::Handle, String)> = document
        .fields
        .values()
        .filter(|field| {
            field.evaluator == "AcExpr"
                && (containers.contains(&field.owner) || containers.contains(&field.handle))
        })
        .filter_map(|field| {
            let code = remap_expression_code(&field.code, edit)?;
            (code != field.code).then_some((field.handle, code))
        })
        .collect();
    let mut changed = !expressions.is_empty();
    // The field is in both stores: the one fields are evaluated from and the
    // object that is saved.
    for (handle, code) in expressions {
        if let Some(field) = document.fields.get_mut(&handle) {
            field.code = code.clone();
        }
        if let Some(ObjectType::Field(field)) = document.objects.get_mut(&handle) {
            field.code = code;
        }
    }
    if let Some(document::EntityType::Table(target)) = document.get_entity_mut(table) {
        for content in target
            .rows
            .iter_mut()
            .flat_map(|row| &mut row.cells)
            .flat_map(|cell| &mut cell.contents)
            .filter(|content| content.field_handle.is_none())
        {
            let raw = format_cell_value(&content.value);
            if !raw.trim_start().starts_with('=') {
                continue;
            }
            let moved = remap_formula_references(&raw, edit);
            if moved != raw {
                content.value.text = moved.clone();
                content.value.formatted_value = moved;
                changed = true;
            }
        }
    }
    changed
}
