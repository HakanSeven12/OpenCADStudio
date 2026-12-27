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

#[cfg(test)]
mod tests {
    use super::super::layout::layout;
    use super::super::{Content, Design, Field, Sheet, Style};
    use super::*;
    use crate::catalog::paper_catalog::{catalog, Orientation};

    fn design() -> Design {
        let sheet = Sheet::new(&catalog()[0], Orientation::Landscape);
        Design::start("a".into(), sheet, Style::BottomStrip)
    }

    fn field<'a>(design: &'a mut Design, tag: &str) -> (u32, &'a mut Field) {
        let id = design
            .cells()
            .iter()
            .find(|cell| matches!(&cell.content, Content::Field(own) if own.tag == tag))
            .unwrap()
            .id;
        match &mut design.cell_mut(id).unwrap().content {
            Content::Field(field) => (id, field),
            _ => unreachable!(),
        }
    }

    fn values(pairs: &[(&str, &str)]) -> Values {
        pairs
            .iter()
            .map(|(tag, value)| (tag.to_string(), value.to_string()))
            .collect()
    }

    fn change_of(old: &Design, new: &Design) -> Change {
        change(&layout(old).unwrap(), &layout(new).unwrap())
    }

    #[test]
    fn values_follow_cells_that_change_names() {
        let old = design();
        let mut new = old.clone();
        field(&mut new, "DRAWN").1.tag = "SWAP".into();
        field(&mut new, "CHECKED").1.tag = "DRAWN".into();
        field(&mut new, "SWAP").1.tag = "CHECKED".into();
        let change = change_of(&old, &new);
        assert_eq!(change.lost, []);
        let moved = change.follow(&values(&[
            ("DRAWN", "a"),
            ("CHECKED", "b"),
            ("REV1_NO", "1"),
        ]));
        assert_eq!(
            moved,
            values(&[("DRAWN", "b"), ("CHECKED", "a"), ("REV1_NO", "1")])
        );
    }

    #[test]
    fn a_new_cell_with_the_old_name_takes_the_value_but_not_from_a_renamed_one() {
        let old = design();
        let mut new = old.clone();
        let (id, own) = field(&mut new, "DRAWN");
        let own = own.clone();
        new.cell_mut(id).unwrap().content = Content::Empty;
        let empty = new.add_cell(id).unwrap();
        new.remove_cell(id);
        new.cell_mut(empty).unwrap().content = Content::Field(own);
        let on_sheet = values(&[("DRAWN", "a"), ("CHECKED", "b")]);
        assert_eq!(change_of(&old, &new).follow(&on_sheet), on_sheet);

        let mut new = old.clone();
        let (id, _) = field(&mut new, "DRAWN");
        new.remove_cell(id);
        field(&mut new, "CHECKED").1.tag = "DRAWN".into();
        let change = change_of(&old, &new);
        assert_eq!(change.follow(&on_sheet), values(&[("DRAWN", "b")]));
        let sheets = [
            ("A1".to_string(), on_sheet),
            ("A2".to_string(), values(&[("DRAWN", " ")])),
        ];
        let lost = change.loses(&sheets);
        assert_eq!(lost.len(), 1);
        assert_eq!((lost[0].0, lost[0].2), ("A1", "a"));
    }

    #[test]
    fn fewer_lines_and_rows_lose_only_what_was_typed_there() {
        let old = design();
        let mut new = old.clone();
        field(&mut new, "TITLE").1.lines = 1;
        for id in new.cells().iter().map(|cell| cell.id).collect::<Vec<_>>() {
            if let Content::Revisions { rows, .. } = &mut new.cell_mut(id).unwrap().content {
                *rows = 2;
            }
        }
        let change = change_of(&old, &new);
        let on_sheet = values(&[("TITLE_1", "x"), ("TITLE_2", "y"), ("REV3_BY", "z")]);
        assert_eq!(change.follow(&on_sheet), values(&[("TITLE", "x")]));
        let mut lost: Vec<&str> = change.lost.iter().map(|lost| lost.tag.as_str()).collect();
        lost.sort_unstable();
        assert_eq!(
            lost,
            ["REV3_BY", "REV3_DATE", "REV3_NO", "REV3_TEXT", "TITLE_2"]
        );
    }

    #[test]
    fn a_value_that_becomes_shared_offers_each_different_one() {
        let old = design();
        let mut new = old.clone();
        field(&mut new, "CHECKED").1.source = Source::Shared("Checker".into());
        let change = change_of(&old, &new);
        let sheets = ["b", "", "c", "b"].map(|own| (own.to_string(), values(&[("CHECKED", own)])));
        let joins = change.joins(&sheets, |_| "");
        assert_eq!(joins.len(), 1);
        assert_eq!(joins[0].values, ["b", "c"]);
        assert_eq!(change.joins(&sheets, |_| "a")[0].values, ["a", "b", "c"]);
        // One that was shared before has nothing to choose.
        assert_eq!(change_of(&new, &new).joins(&sheets, |_| ""), []);
    }

    #[test]
    fn a_revision_goes_over_the_newest_and_pushes_the_oldest_out() {
        let new = |no: &str| [no, "2026-01-01", "text", "TH"].map(String::from);
        let mut on_sheet = Values::new();
        for (no, full) in [("A", false), ("B", false), ("C", true), ("D", true)] {
            on_sheet.extend(add_revision(&on_sheet, 3, &new(no)));
            assert_eq!(revisions_full(&on_sheet, 3), full, "{no}");
        }
        let numbers = [1, 2, 3].map(|row| on_sheet[&revision_tag(row, 0)].clone());
        assert_eq!(numbers, ["B", "C", "D"]);
        assert_eq!(on_sheet["REV3_BY"], "TH");
        // A row someone emptied by hand is filled up.
        on_sheet.extend((0..4).map(|column| (revision_tag(1, column), String::new())));
        on_sheet.extend(add_revision(&on_sheet, 3, &new("E")));
        let numbers = [1, 2, 3].map(|row| on_sheet[&revision_tag(row, 0)].clone());
        assert_eq!(numbers, ["C", "D", "E"]);
        assert!(add_revision(&on_sheet, 0, &new("F")).is_empty());
        assert!(!revisions_full(&on_sheet, 0));
    }

    #[test]
    fn a_title_block_of_someone_else_takes_values_by_name_only() {
        let old = design();
        let mut new = old.clone();
        // The same cells have other values there.
        field(&mut new, "DRAWN").1.tag = "SWAP".into();
        field(&mut new, "CHECKED").1.tag = "DRAWN".into();
        let found = replaced(&layout(&old).unwrap(), &layout(&new).unwrap());
        let on_sheet = values(&[("DRAWN", "a"), ("CHECKED", "b"), ("REV1_NO", "1")]);
        assert_eq!(
            found.follow(&on_sheet),
            values(&[("DRAWN", "a"), ("REV1_NO", "1")])
        );
        let sheets = [("S".to_string(), on_sheet)];
        let lost: Vec<&str> = found.loses(&sheets).iter().map(|own| own.2).collect();
        assert_eq!(lost, ["b"]);
    }

    #[test]
    fn another_title_block_keeps_the_newest_revisions_and_tells_what_goes() {
        let old = design();
        let mut new = old.clone();
        field(&mut new, "TITLE").1.lines = 1;
        field(&mut new, "DRAWN").1.source = Source::Shared("Author".into());
        for id in new.cells().iter().map(|cell| cell.id).collect::<Vec<_>>() {
            if let Content::Revisions { rows, .. } = &mut new.cell_mut(id).unwrap().content {
                *rows = 2;
            }
        }
        let on_sheet = values(&[
            ("TITLE_1", "x"),
            ("DRAWN", "TH"),
            ("CHECKED", "KM"),
            ("PROJECT", "Bridge"),
            ("REV1_NO", "A"),
            ("REV1_BY", "TH"),
            ("REV2_NO", "B"),
            ("REV3_NO", "C"),
        ]);
        let (old, new) = (layout(&old).unwrap(), layout(&new).unwrap());
        let (kept, gone) = carry(&old, &new, &on_sheet);
        let kept: Vec<(&str, &str)> = kept
            .iter()
            .filter(|(_, text)| !text.is_empty())
            .map(|(tag, text)| (tag.as_str(), text.as_str()))
            .collect();
        assert_eq!(
            kept,
            [("CHECKED", "KM"), ("REV1_NO", "B"), ("REV2_NO", "C")]
        );
        let mut gone: Vec<&str> = gone.iter().map(|(_, text)| text.as_str()).collect();
        gone.sort_unstable();
        assert_eq!(gone, ["A, TH", "TH", "x"]);
    }
}
