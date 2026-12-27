//! What a changed design does to the values on the sheets that show it.

use std::collections::{BTreeMap, BTreeSet};

use super::block::same;
use super::layout::{revision_tag, Layout, Value};
use super::{Source, REVISION_COLUMNS};
use crate::t;

/// The values of a sheet by tag, in capitals.
pub type Values = BTreeMap<String, String>;

/// A value that goes with its cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    pub tag: String,
    /// What the cell asked for.
    pub prompt: String,
}

/// Values that become one: each sheet had its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Join {
    pub property: String,
    pub prompt: String,
    /// The different values, without the empty one.
    pub values: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// The new tag of each old one that stays.
    pub tags: BTreeMap<String, String>,
    /// The cells that are gone, where a person typed.
    pub lost: Vec<Lost>,
    /// The new tags with the property they read now, of values a person typed.
    pub joined: Vec<(String, String, String)>,
}

/// The values by cell, in the order of their lines.
fn by_cell(layout: &Layout) -> BTreeMap<u32, Vec<&Value>> {
    let mut cells: BTreeMap<u32, Vec<&Value>> = BTreeMap::new();
    for value in layout.values.iter().filter(|value| !value.revision) {
        cells.entry(value.cell).or_default().push(value);
    }
    cells
}

/// What changes on the sheets when `old` becomes `new`. A value follows its
/// cell, and a value of a cell that is gone follows its name.
pub fn change(old: &Layout, new: &Layout) -> Change {
    changed(old, new, by_cell(old))
}

/// What changes on the sheets when `new`, which someone else designed, takes
/// the place of `old`. The cells have nothing to do with each other, so a
/// value follows its name only.
pub fn replaced(old: &Layout, new: &Layout) -> Change {
    changed(old, new, BTreeMap::new())
}

/// `cells` has the values that follow their cells.
fn changed(old: &Layout, new: &Layout, cells: BTreeMap<u32, Vec<&Value>>) -> Change {
    let mut found = Change::default();
    let after = by_cell(new);
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut left: Vec<&Value> = Vec::new();
    let by_name = cells.is_empty();
    let follow = |found: &mut Change, from: &Value, to: &Value| {
        let tag = to.tag.to_uppercase();
        found.tags.insert(from.tag.to_uppercase(), tag.clone());
        if let (true, Source::Shared(property)) = (from.source.is_typed(), &to.source) {
            found
                .joined
                .push((tag, property.clone(), to.prompt.clone()));
        }
    };
    for (cell, values) in cells {
        let there = after.get(&cell).map_or(&[][..], Vec::as_slice);
        for (n, value) in values.into_iter().enumerate() {
            match there.get(n) {
                Some(to) => {
                    taken.insert(to.tag.to_uppercase());
                    follow(&mut found, value, to);
                }
                None => left.push(value),
            }
        }
    }
    left.extend(old.values.iter().filter(|value| value.revision || by_name));
    for value in left {
        let tag = value.tag.to_uppercase();
        let to = new
            .values
            .iter()
            .find(|to| to.tag.to_uppercase() == tag && !taken.contains(&tag));
        match to {
            Some(to) => follow(&mut found, value, to),
            None if value.source.is_typed() => found.lost.push(Lost {
                tag,
                prompt: value.prompt.clone(),
            }),
            None => {}
        }
    }
    found
}

impl Change {
    /// The values of a sheet under their new tags.
    pub fn follow(&self, values: &Values) -> Values {
        values
            .iter()
            .filter_map(|(tag, value)| Some((self.tags.get(tag)?.clone(), value.clone())))
            .collect()
    }

    /// The typed values on `sheets` that go, with the name of the sheet.
    pub fn loses<'a>(&self, sheets: &'a [(String, Values)]) -> Vec<(&'a str, String, &'a str)> {
        sheets
            .iter()
            .flat_map(|(sheet, values)| {
                self.lost.iter().filter_map(move |lost| {
                    let value = values.get(&lost.tag)?.trim();
                    (!value.is_empty()).then(|| (sheet.as_str(), lost.prompt.clone(), value))
                })
            })
            .collect()
    }

    /// The values that become one shared value. `property` gives the one the
    /// drawing has.
    pub fn joins<'a>(
        &self,
        sheets: &[(String, Values)],
        property: impl Fn(&str) -> &'a str,
    ) -> Vec<Join> {
        let mut joins: Vec<Join> = Vec::new();
        for (tag, name, prompt) in &self.joined {
            let known = joins.iter().position(|join| same(&join.property, name));
            let n = known.unwrap_or_else(|| {
                joins.push(Join {
                    property: name.clone(),
                    prompt: prompt.clone(),
                    values: Some(property(name).trim().to_string())
                        .filter(|value| !value.is_empty())
                        .into_iter()
                        .collect(),
                });
                joins.len() - 1
            });
            let values = sheets.iter().filter_map(|(_, values)| {
                let values = self.follow(values);
                values.get(tag).map(|value| value.trim().to_string())
            });
            for value in values.filter(|value| !value.is_empty()) {
                if !joins[n].values.contains(&value) {
                    joins[n].values.push(value);
                }
            }
        }
        joins
    }
}

fn revision_at(values: &Values, row: u8) -> [String; 4] {
    std::array::from_fn(|column| {
        let value = values.get(&revision_tag(row, column));
        value.cloned().unwrap_or_default()
    })
}

/// The values of a sheet for another title block: those with the same names,
/// and the newest revisions that have room. Also gives those that go, with
/// what they answered.
pub fn carry(old: &Layout, new: &Layout, values: &Values) -> (Values, Vec<(String, String)>) {
    let typed = |tag: &str| {
        let mut own = new.values.iter().filter(|own| !own.revision);
        own.any(|own| own.source.is_typed() && own.tag.to_uppercase() == tag)
    };
    let mut kept = Values::new();
    let mut gone = Vec::new();
    for value in old.values.iter().filter(|value| !value.revision) {
        let tag = value.tag.to_uppercase();
        let Some(text) = values.get(&tag).filter(|text| !text.trim().is_empty()) else {
            continue;
        };
        if typed(&tag) {
            kept.insert(tag, text.clone());
        } else if value.source.is_typed() {
            gone.push((value.prompt.clone(), text.trim().to_string()));
        }
    }
    let rows = |layout: &Layout| {
        let own = layout.values.iter().filter(|value| value.revision).count();
        (own / REVISION_COLUMNS.len()) as u8
    };
    let mut table: Vec<[String; 4]> = (1..=rows(old))
        .map(|row| revision_at(values, row))
        .filter(|texts| texts.iter().any(|text| !text.trim().is_empty()))
        .collect();
    let most = usize::from(rows(new));
    for texts in table.drain(..table.len().saturating_sub(most)) {
        let own: Vec<&str> = texts.iter().map(|text| text.trim()).collect();
        let own: Vec<&str> = own.into_iter().filter(|text| !text.is_empty()).collect();
        gone.push((t!("Revisions").into_owned(), own.join(", ")));
    }
    for (row, texts) in (1..).zip(table) {
        for (column, text) in texts.into_iter().enumerate() {
            kept.insert(revision_tag(row, column), text);
        }
    }
    (kept, gone)
}

/// Whether a table of `rows` rows has no free one left.
pub fn revisions_full(values: &Values, rows: u8) -> bool {
    rows > 0
        && (1..=rows).all(|row| {
            let texts = revision_at(values, row);
            texts.iter().any(|text| !text.trim().is_empty())
        })
}

/// The values that add `revision` to a table of `rows` rows. It goes over the
/// newest one; from a full table the oldest goes.
pub fn add_revision(values: &Values, rows: u8, revision: &[String; 4]) -> Vec<(String, String)> {
    let mut table: Vec<[String; 4]> = (1..=rows)
        .map(|row| revision_at(values, row))
        .filter(|texts| texts.iter().any(|text| !text.trim().is_empty()))
        .collect();
    if rows == 0 {
        return Vec::new();
    }
    if table.len() == usize::from(rows) {
        table.remove(0);
    }
    table.push(revision.clone());
    table.resize(usize::from(rows), Default::default());
    (1..=rows)
        .zip(table)
        .flat_map(|(row, texts)| {
            texts
                .into_iter()
                .enumerate()
                .map(move |(column, text)| (revision_tag(row, column), text))
        })
        .collect()
}

const _: () = assert!(REVISION_COLUMNS.len() == 4);
