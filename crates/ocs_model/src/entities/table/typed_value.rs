//! What a text typed in a cell is: a number, a date, a point, a formula.

use super::*;

/// The data type a cell's value reads as, as the Cell Data Format window
/// lists it (0 Angle, 1 Currency, 2 Date, 3 Decimal Number, 4 General,
/// 5 Percentage, 6 Point, 7 Text, 8 Whole Number), and its picture; `None`
/// when no style of the cell sets a data type.
pub fn cell_data_kind(table: &Table, row: usize, column: usize) -> Option<(usize, String)> {
    let table_row = table.rows.get(row)?;
    let cell = table_row.cells.get(column)?;
    let kind_of = |data_type: i32, unit_type: i32| {
        FORMAT_KINDS
            .iter()
            .position(|name| *name == cell_data_category(data_type, unit_type))
    };
    let (data_type, unit_type) = cell_value_type(table_row, column, table, cell)?;
    Some((
        kind_of(data_type, unit_type)?,
        cell_value_picture(table_row, column, table, cell),
    ))
}

/// Where a cell's content sits in the cell (1 top left … 9 bottom right):
/// the content's own alignment when its format sets one (a file stores
/// an unflagged default there), else the cell, column, row or table style
/// that sets it, else the row's cell style, else middle center.
pub fn cell_content_alignment(
    table: &Table,
    row: &document::entities::table::TableRow,
    column: usize,
    cell: &document::entities::table::TableCell,
    content: Option<&document::entities::table::CellContent>,
    row_style: Option<i32>,
) -> i32 {
    use document::entities::table::CellStylePropertyFlags as P;
    content
        .filter(|content| content.alignment != 0 && content.sets(P::ALIGNMENT))
        .map(|content| content.alignment)
        .or_else(|| {
            style_for_property(table, row, column, cell, P::ALIGNMENT)
                .map(|style| style.alignment)
                .filter(|alignment| *alignment != 0)
        })
        .or(row_style)
        .unwrap_or(5)
}

/// The data type and unit a cell's value is kept as: its content's own
/// format first (other drawings keep them there, and it is the cell's
/// most specific setting), else the cell, column, row or table style that
/// sets them.
pub fn cell_value_type(
    row: &document::entities::table::TableRow,
    column: usize,
    table: &Table,
    cell: &document::entities::table::TableCell,
) -> Option<(i32, i32)> {
    use document::entities::table::CellStylePropertyFlags as P;
    match cell
        .contents
        .first()
        .filter(|content| content.sets(P::DATA_TYPE))
    {
        Some(content) => Some((
            content.format_value_data_type,
            content.format_value_unit_type,
        )),
        None => style_for_property(table, row, column, cell, P::DATA_TYPE)
            .map(|style| (style.value_data_type, style.value_unit_type)),
    }
}

/// The picture a cell's value is shown with, found as [`cell_value_type`]
/// finds the type; empty when nothing sets one.
pub fn cell_value_picture(
    row: &document::entities::table::TableRow,
    column: usize,
    table: &Table,
    cell: &document::entities::table::TableCell,
) -> String {
    use document::entities::table::CellStylePropertyFlags as P;
    match cell
        .contents
        .first()
        .filter(|content| content.sets(P::DATA_FORMAT))
    {
        Some(content) => content.value_format.clone(),
        None => style_for_property(table, row, column, cell, P::DATA_FORMAT)
            .map(|style| style.value_format.clone())
            .unwrap_or_default(),
    }
}

/// Before the cell's own style takes a data type or picture, the content
/// lets go of its own, which would otherwise still win.
pub fn release_content_format(
    cell: &mut document::entities::table::TableCell,
    property: document::entities::table::CellStylePropertyFlags,
) {
    let bits = property.bits() as i32;
    for content in &mut cell.contents {
        content.format_property_flags &= !bits;
        content.format_override_flags &= !bits;
    }
}

/// Year, month, day, hour, minute and second.
type TypedDate = (i64, u32, u32, u32, u32, u32);

/// A typed date and its time, as a date cell reads it: `y-m-d` when the
/// first number has four digits, otherwise the day, month and year in the
/// order of the regional short date (so `11/2/2026` is 11 February where
/// the day comes first), any of `/` `.` `-` between them; an optional
/// `H:mm` or `H:mm:ss` after a space. The flag tells whether a time was
/// given.
fn parse_cell_date(text: &str, short_date: &str) -> Option<(TypedDate, bool)> {
    let mut words = text.split_whitespace();
    let date = words.next()?;
    let time = words.next();
    if words.next().is_some() {
        return None;
    }
    let parts: Vec<&str> = date.split(['/', '.', '-']).collect();
    let numbers: Vec<i64> = parts
        .iter()
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let [a, b, c] = numbers[..] else { return None };
    let (y, m, d) = if parts[0].len() == 4 {
        (a, b, c)
    } else {
        // The order of d, M and y in the regional picture; month first
        // where it does not tell.
        let at = |letter: char| short_date.find(letter).unwrap_or(usize::MAX);
        let mut order = [('d', at('d')), ('M', at('M')), ('y', at('y'))];
        if order.iter().any(|(_, p)| *p == usize::MAX) {
            order = [('M', 0), ('d', 1), ('y', 2)];
        }
        order.sort_by_key(|(_, p)| *p);
        let at = |letter: char| order.iter().position(|(l, _)| *l == letter).unwrap_or(0);
        let value = |letter: char| [a, b, c][at(letter)];
        // A year of one or two digits: 00–49 is 2000–2049, 50–99 is
        // 1950–1999.
        let y = value('y');
        let y = match (parts[at('y')].len() <= 2, y) {
            (true, 0..=49) => y + 2000,
            (true, 50..=99) => y + 1900,
            _ => y,
        };
        (y, value('M'), value('d'))
    };
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        _ => return None,
    };
    if y <= 0 || !(1..=days).contains(&d) {
        return None;
    }
    let (h, mi, s) = match time {
        None => (0, 0, 0),
        Some(time) => {
            let t: Vec<u32> = time
                .split(':')
                .map(|p| p.parse().ok())
                .collect::<Option<_>>()?;
            match t[..] {
                [h, mi] if h < 24 && mi < 60 => (h, mi, 0),
                [h, mi, s] if h < 24 && mi < 60 && s < 60 => (h, mi, s),
                _ => return None,
            }
        }
    };
    Some(((y, m as u32, d as u32, h, mi, s), time.is_some()))
}

/// A date cell value as the file keeps it: the date and time as sixteen
/// bytes (year, month, weekday from Sunday, day, hour, minute, second,
/// millisecond — two bytes each) and the text the picture shows; an empty
/// picture is the regional short date, or date and time.
fn date_cell_value(
    base: &document::entities::table::CellValue,
    dt: (i64, u32, u32, u32, u32, u32),
    has_time: bool,
    picture: &str,
) -> document::entities::table::CellValue {
    use document::entities::table::{CellValueType as V, ValueUnitType as U};
    let (y, m, d, h, mi, s) = dt;
    let weekday = {
        // Sakamoto: 0 = Sunday.
        let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let yy = if m < 3 { y - 1 } else { y };
        (yy + yy / 4 - yy / 100 + yy / 400 + t[(m - 1) as usize] + d as i64).rem_euclid(7)
    };
    let picture = match picture {
        "" if has_time => "%c",
        "" => "%x",
        picture => picture,
    };
    let mut value = base.clone();
    value.value_type = V::Date;
    value.raw_type_code = V::Date as i32;
    value.unit_type = U::NoUnits;
    value.raw_unit_type_code = U::NoUnits as i32;
    value.flags = 4;
    value.data_size = 16;
    value.binary_value = [
        y, m as i64, weekday, d as i64, h as i64, mi as i64, s as i64, 0,
    ]
    .iter()
    .flat_map(|x| (*x as u16).to_le_bytes())
    .collect();
    value.format = picture.to_string();
    value.formatted_value =
        document::fields::format_dt_in(dt, picture, &crate::entities::field::os_date_locale());
    value.text.clear();
    value.numeric_value = 0.0;
    value
}

/// The date and time a date cell value keeps.
fn stored_cell_date(
    value: &document::entities::table::CellValue,
) -> Option<(i64, u32, u32, u32, u32, u32)> {
    let b = &value.binary_value;
    if value.value_type != document::entities::table::CellValueType::Date || b.len() < 14 {
        return None;
    }
    let w = |k: usize| u16::from_le_bytes([b[2 * k], b[2 * k + 1]]) as u32;
    Some((w(0) as i64, w(1), w(3), w(4), w(5), w(6)))
}

/// A date cell that read as no date: emptied, typed as a date.
pub fn empty_date_cell_value() -> document::entities::table::CellValue {
    use document::entities::table::CellValueType as V;
    let mut value = document::entities::table::CellValue::new();
    value.value_type = V::Date;
    value.raw_type_code = V::Date as i32;
    value.flags = 7;
    value
}

/// A typed point: two or three numbers apart by `,` `;` or `/`.
fn parse_cell_point(text: &str) -> Option<[f64; 3]> {
    let values: Vec<f64> = text
        .split([',', ';', '/'])
        .map(|p| p.trim().parse().ok())
        .collect::<Option<_>>()?;
    match values.as_slice() {
        [x, y] => Some([*x, *y, 0.0]),
        [x, y, z] => Some([*x, *y, *z]),
        _ => None,
    }
}

/// The plain value of text typed into a cell's editor: the formatting codes
/// of the rich text (`{\C1;2}` for a colour, `\H0.3;`, `\L`, braces) are not
/// part of the value, so a data type check reads `2`. The cell keeps the
/// original text, formatting included.
pub fn strip_inline_format_codes(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '{' | '}' => {}
            '\\' => match chars.next() {
                // Codes with an argument up to `;`: colour, height, width,
                // tracking, oblique angle, font, alignment.
                Some('C' | 'c' | 'H' | 'W' | 'T' | 'Q' | 'F' | 'f' | 'A') => {
                    for next in chars.by_ref() {
                        if next == ';' {
                            break;
                        }
                    }
                }
                // Switches without an argument: underline, overline, strike.
                Some('L' | 'l' | 'O' | 'o' | 'K' | 'k') => {}
                Some('~') => plain.push(' '),
                Some(escaped @ ('\\' | '{' | '}')) => plain.push(escaped),
                Some(other) => {
                    plain.push('\\');
                    plain.push(other);
                }
                None => plain.push('\\'),
            },
            _ => plain.push(c),
        }
    }
    plain
}

/// Whether text typed into a cell reads as the cell's data type: any text
/// fits a cell without one (General, Text); otherwise the text has to read
/// as the type, as the cell's editor checks it before it is put in. The
/// formatting codes of rich text are not part of the value.
pub fn typed_text_fits(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
    text: &str,
) -> bool {
    let typed = text;
    let text = strip_inline_format_codes(text);
    let text = text.as_str();
    let Some((kind, picture)) = cell_data_kind(table, row, column) else {
        return true;
    };
    if matches!(kind, 4 | 7) || text.trim().is_empty() {
        return true;
    }
    // A formula is stored as a formula field whatever the cell's type; the
    // type and picture are for the value it shows. One colour over the whole
    // formula is the cell's text colour; any other code makes it plain text,
    // which has to read as the type.
    let formula = whole_text_formula_color(typed).map_or(typed, |(formula, _)| formula);
    if evaluate_table_formula(table, formula).is_some() {
        return true;
    }
    // Numbers apart by commas are a point, never a number.
    if matches!(kind, 0 | 1 | 3 | 5 | 8) && text.contains(',') {
        return false;
    }
    let value = document::entities::table::CellValue::text(text);
    matches!(
        typed_cell_value(document, &value, kind, &picture),
        TypedValue::Converted(_)
    )
}

/// A typed number's unit sign: `$` before or after it (currency), `%`
/// after it (percentage). Returns the number's text, the unit and the
/// picture affixes (`[$,]`, `[,$]`, `[,%]`).
fn unit_sign(text: &str) -> (&str, i32, &'static str) {
    if let Some(body) = text.strip_prefix('$') {
        (body, 16, "[$,]")
    } else if let Some(body) = text.strip_suffix('$') {
        (body, 16, "[,$]")
    } else if let Some(body) = text.strip_suffix('%') {
        (body, 32, "[,%]")
    } else {
        (text, 0, "")
    }
}

/// The data type, unit and picture of a typed value (measured), which a
/// cell takes when its type changes to fit it and a General cell takes
/// when it is typed in: a whole number Whole, a number Decimal in the
/// current units (scientific when typed with an exponent), a number with a
/// `$` or `%` sign currency or percentage (`$12` Whole `%ps[$,]`, `12.5%`
/// Decimal `%lu2%pr2%ps[,%]`), two or three numbers apart by commas a 3D
/// point, a date Date, else Text.
pub fn entered_value_type(text: &str) -> (i32, i32, String) {
    let text = strip_inline_format_codes(text);
    let text = text.trim();
    let number = |part: &str| {
        let part = part.trim();
        let plain = !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_digit() || "+-.eE".contains(c));
        plain.then(|| part.parse::<f64>().ok()).flatten()
    };
    let (body, unit, affixes) = unit_sign(text);
    if unit != 0 {
        return match number(body) {
            Some(_) if body.parse::<i64>().is_ok() => (1, unit, format!("%ps{affixes}")),
            Some(_) => (2, unit, format!("%lu2%pr2%ps{affixes}")),
            None => (4, 0, String::new()),
        };
    }
    let numbers: Vec<Option<f64>> = text.split(',').map(number).collect();
    let (data_type, unit_type, picture) = match numbers.as_slice() {
        [Some(_)] if text.parse::<i64>().is_ok() => (1, 0, ""),
        [Some(_)] if text.contains(['e', 'E']) => (2, 0, "%lu1"),
        [Some(_)] => (2, 0, "%lu6"),
        [Some(_), Some(_)] | [Some(_), Some(_), Some(_)] => (32, 0, "%lu6%ls[;]"),
        _ if parse_cell_date(text, &crate::entities::field::os_date_locale().short_date)
            .is_some() =>
        {
            (8, 0, "%x")
        }
        _ => (4, 0, ""),
    };
    (data_type, unit_type, picture.to_string())
}

/// A formula with one colour over its whole text, as the cell editor writes
/// it when a colour is picked for all of it: `{\C1;=A1*2}`, `\C1;=A1*2` or
/// the true-colour `\c<rgb>;` form. Returns the formula and the colour; a
/// colour on part of the text, or any other code, gives None.
pub fn whole_text_formula_color(text: &str) -> Option<(&str, document::types::Color)> {
    let body = match text.strip_prefix('{') {
        Some(inner) => inner.strip_suffix('}')?,
        None => text,
    };
    let rest = body.strip_prefix('\\')?;
    let true_color = rest.starts_with('c');
    let rest = rest.strip_prefix(['C', 'c'])?;
    let end = rest.find(';')?;
    let value: u32 = rest[..end].trim().parse().ok()?;
    let formula = &rest[end + 1..];
    if !formula.trim_start().starts_with('=') || formula.contains(['{', '}', '\\']) {
        return None;
    }
    let color = if true_color {
        // The editor writes `\c` red in the low byte (r | g << 8 | b << 16).
        document::types::Color::Rgb {
            r: (value & 0xFF) as u8,
            g: (value >> 8 & 0xFF) as u8,
            b: (value >> 16 & 0xFF) as u8,
        }
    } else {
        document::types::Color::from_index(i16::try_from(value).ok().filter(|i| *i <= 257)?)
    };
    Some((formula, color))
}

/// The data type and picture a cell takes when text is typed into it
/// (measured): a General cell takes the typed value's own (`12` Whole,
/// `abc` Text); a Currency, Decimal, Percentage or Whole cell without a
/// picture takes its type's default picture when the value comes with
/// another unit (`$12` in a Decimal cell shows `%lu6`, `12` in a Currency
/// cell the currency picture), and keeps its picture otherwise. `None`
/// leaves the cell's type as it is.
pub fn typed_entry_type(
    table: &Table,
    row: usize,
    column: usize,
    text: &str,
) -> Option<(i32, i32, String)> {
    let text = strip_inline_format_codes(text);
    let text = text.as_str();
    if text.trim().is_empty() {
        return None;
    }
    let (kind, picture) = cell_data_kind(table, row, column).unwrap_or((4, String::new()));
    if kind == 4 {
        return Some(entered_value_type(text));
    }
    if !picture.is_empty() || !matches!(kind, 1 | 3 | 5 | 8) {
        return None;
    }
    let (_, cell_data_type, cell_unit) = CELL_DATA_CATEGORIES[kind];
    let default = match kind {
        1 => format!(
            "%lu2%pr2%ps[{},]",
            crate::entities::field::os_currency_symbol()
        ),
        3 => "%lu6".to_string(),
        5 => "%lu2%pr2%ps[,%]".to_string(),
        _ => String::new(),
    };
    (entered_value_type(text).1 != cell_unit && !default.is_empty()).then_some((
        cell_data_type,
        cell_unit,
        default,
    ))
}

/// Outcome of reading a cell value as a data type.
pub enum TypedValue {
    /// The value as the type, formatted by the picture.
    Converted(document::entities::table::CellValue),
    /// The type has nothing to convert (General, an empty cell).
    Unchanged,
    /// The text does not read as the type (a date or point that is not one).
    Invalid,
}

/// A cell value read as the data type `kind` and formatted by `picture`:
/// typed numbers become numbers, an angle typed in degrees is kept in
/// radians, a whole number drops its fraction, a date or point is read
/// from its text.
pub fn typed_cell_value(
    document: &document::Document,
    value: &document::entities::table::CellValue,
    kind: usize,
    picture: &str,
) -> TypedValue {
    use document::entities::table::{CellValueType as V, ValueUnitType as U};
    let shown = value.display().trim().to_string();
    if shown.is_empty()
        && !matches!(
            value.value_type,
            V::Long | V::Double | V::Point2D | V::Point3D
        )
    {
        return TypedValue::Unchanged;
    }
    let number = match value.value_type {
        V::Long | V::Double => Some(value.numeric_value),
        // A Currency, Decimal, Percentage or Whole cell reads a number with
        // a `$` or `%` sign (measured; an Angle cell does not).
        _ if kind != 0 => unit_sign(&shown).0.replace(',', "").parse::<f64>().ok(),
        _ => shown.replace(',', "").parse::<f64>().ok(),
    };
    let mut next = value.clone();
    next.format = picture.to_string();
    let mut point = value.point_value;
    let (value_type, unit, numeric, text) = match kind {
        0 => {
            let Some(number) = number else {
                return TypedValue::Unchanged;
            };
            let radians = if value.value_type == V::Double && value.unit_type == U::Angle {
                number
            } else {
                number.to_radians()
            };
            // Without a picture an angle shows in radians, six decimals
            // (measured: 45 typed shows 0.785398; no picture is assigned).
            let text = if picture.is_empty() {
                format!("{radians:.6}")
            } else {
                document.format_with_picture(radians, picture)
            };
            (V::Double, U::Angle, radians, text)
        }
        1 | 3 | 5 => {
            let Some(number) = number else {
                return TypedValue::Unchanged;
            };
            let unit = match kind {
                1 => U::Currency,
                5 => U::Percentage,
                _ => U::NoUnits,
            };
            let text = if picture.is_empty() && kind == 3 {
                // A number without a picture shows six decimals.
                format!("{number:.6}")
            } else if picture.is_empty() {
                shown.clone()
            } else {
                document.format_with_picture(number, picture)
            };
            (V::Double, unit, number, text)
        }
        // A date keeps its date and time, shown by the picture.
        2 => {
            let (dt, has_time) = match stored_cell_date(value) {
                Some(dt) => (dt, dt.3 + dt.4 + dt.5 > 0),
                None => match parse_cell_date(
                    &shown,
                    &crate::entities::field::os_date_locale().short_date,
                ) {
                    Some(parsed) => parsed,
                    None => return TypedValue::Invalid,
                },
            };
            return TypedValue::Converted(date_cell_value(value, dt, has_time, picture));
        }
        6 => {
            let p = match value.value_type {
                V::Point2D | V::Point3D => [point.x, point.y, point.z],
                _ => match parse_cell_point(&shown) {
                    Some(p) => p,
                    None => return TypedValue::Invalid,
                },
            };
            point = document::types::Vector3::new(p[0], p[1], p[2]);
            (
                V::Point3D,
                U::NoUnits,
                0.0,
                document.format_point_with_picture(p, picture),
            )
        }
        7 => (V::String, U::NoUnits, 0.0, value.display().to_string()),
        8 => {
            let Some(number) = number else {
                return TypedValue::Unchanged;
            };
            let whole = number.trunc();
            // A picture with only a sign (`%ps[$,]`) puts it around the number.
            let text = match picture
                .strip_prefix("%ps[")
                .and_then(|p| p.strip_suffix(']'))
                .and_then(|p| p.split_once(','))
            {
                Some((prefix, suffix)) => format!("{prefix}{}{suffix}", whole as i64),
                None => format!("{}", whole as i64),
            };
            (V::Long, U::NoUnits, whole, text)
        }
        _ => return TypedValue::Unchanged,
    };
    next.value_type = value_type;
    next.raw_type_code = value_type as i32;
    next.unit_type = unit;
    next.raw_unit_type_code = unit as i32;
    next.numeric_value = numeric;
    next.point_value = point;
    next.formatted_value = if value_type == V::String {
        String::new()
    } else {
        text.clone()
    };
    next.text = text;
    TypedValue::Converted(next)
}
