//! The named cuts of a variable font: one file that draws a family in many
//! weights, widths and optical sizes (Bahnschrift, Sitka, Cascadia Code).
//! Windows lists each of them as a font of its own and a drawing stores that
//! name, `Bahnschrift Light Condensed`, so each has to be found by it.

use skrifa::raw::tables::stat::{AxisValue, AxisValueTableFlags};
use skrifa::raw::TableProvider;
use skrifa::string::StringId;
use skrifa::{FontRef, MetadataProvider, Tag};

/// One cut a variable font names.
pub(super) struct NamedCut {
    /// The family Windows lists it under: the font's, then a word for each
    /// axis in the order of its `STAT` table. Regular, bold and whatever its
    /// slant is called are styles of a family, never part of its name.
    pub family: String,
    /// The cut a text style that names just the file draws: the one the file
    /// takes its own full name from, else its first.
    pub names_file: bool,
    /// Where the cut sits on each axis.
    pub axes: Vec<(Tag, f32)>,
    /// Whether that is where the font draws without being asked.
    pub is_default: bool,
}

impl NamedCut {
    pub(super) fn axis(&self, tag: &[u8; 4]) -> Option<f32> {
        let tag = Tag::new(tag);
        self.axes
            .iter()
            .find(|(axis, _)| *axis == tag)
            .map(|(_, at)| *at)
    }
}

/// Whether the font has axes to vary along, read from its table list alone.
pub(super) fn is_variable(data: &[u8], index: u32) -> bool {
    FontRef::from_index(data, index).is_ok_and(|font| font.table_data(Tag::new(b"fvar")).is_some())
}

/// The cuts the font names, in its own order.
pub(super) fn named_cuts(data: &[u8], index: u32) -> Vec<NamedCut> {
    let Ok(font) = FontRef::from_index(data, index) else {
        return Vec::new();
    };
    let name = |id| {
        let name = font.localized_strings(id).english_or_first()?;
        Some(name.to_string())
    };
    let Some(base) =
        name(StringId::TYPOGRAPHIC_FAMILY_NAME).or_else(|| name(StringId::FAMILY_NAME))
    else {
        return Vec::new();
    };
    let (order, words) = axis_words(&font).unwrap_or_default();
    let tags: Vec<Tag> = font.axes().iter().map(|axis| axis.tag()).collect();
    let mut full_names = Vec::new();
    let mut cuts: Vec<NamedCut> = font
        .named_instances()
        .iter()
        .map(|instance| {
            let axes: Vec<(Tag, f32)> = tags.iter().copied().zip(instance.user_coords()).collect();
            let own = name(instance.subfamily_name_id()).unwrap_or_default();
            // Each word, and whether it tells the slant.
            let mut spoken: Vec<(&str, bool)> = order
                .iter()
                .filter_map(|axis| word_at(&words, *axis, &axes))
                .filter(|word| !word.silent)
                .map(|word| {
                    let slant = [Tag::new(b"ital"), Tag::new(b"slnt")].contains(&word.axis);
                    (word.text.as_str(), slant)
                })
                .collect();
            if words.is_empty() {
                spoken = own.split_whitespace().map(|word| (word, false)).collect();
            }
            let joined = |words: &[(&str, bool)]| {
                let words = words.iter().map(|(word, _)| *word);
                std::iter::once(&*base)
                    .chain(words)
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            full_names.push(match spoken.as_slice() {
                [] => format!("{base} Regular"),
                spoken => joined(spoken),
            });
            spoken.retain(|(word, slant)| {
                !slant && !["Regular", "Bold", "Italic", "Oblique"].contains(word)
            });
            NamedCut {
                family: joined(&spoken),
                names_file: false,
                is_default: instance
                    .location()
                    .coords()
                    .iter()
                    .all(|at| at.to_bits() == 0),
                axes,
            }
        })
        .collect();
    let own = name(StringId::FULL_NAME);
    let named = full_names
        .iter()
        .position(|full| Some(full) == own.as_ref());
    if let Some(cut) = cuts.get_mut(named.unwrap_or(0)) {
        cut.names_file = true;
    }
    cuts
}

/// A word the font has for a stretch of one axis.
struct AxisWord {
    axis: Tag,
    from: f32,
    at: f32,
    to: f32,
    text: String,
    /// Left out of a name, as "Regular" is.
    silent: bool,
}

/// The axes in the order names follow, and the words of each.
fn axis_words(font: &FontRef) -> Option<(Vec<Tag>, Vec<AxisWord>)> {
    let stat = font.stat().ok()?;
    let axes = stat.design_axes().ok()?;
    let mut order: Vec<_> = axes.iter().collect();
    order.sort_by_key(|axis| axis.axis_ordering());
    let words = stat
        .offset_to_axis_values()?
        .ok()?
        .axis_values()
        .iter()
        .flatten()
        .filter_map(|value| {
            let (axis, from, at, to) = match &value {
                AxisValue::Format1(v) => (v.axis_index(), v.value(), v.value(), v.value()),
                AxisValue::Format2(v) => (
                    v.axis_index(),
                    v.range_min_value(),
                    v.nominal_value(),
                    v.range_max_value(),
                ),
                AxisValue::Format3(v) => (v.axis_index(), v.value(), v.value(), v.value()),
                // One word for a place on several axes at once.
                AxisValue::Format4(_) => return None,
            };
            Some(AxisWord {
                axis: axes.get(usize::from(axis))?.axis_tag(),
                from: from.to_f32(),
                at: at.to_f32(),
                to: to.to_f32(),
                text: font
                    .localized_strings(value.value_name_id())
                    .english_or_first()?
                    .to_string(),
                silent: value
                    .flags()
                    .contains(AxisValueTableFlags::ELIDABLE_AXIS_VALUE_NAME),
            })
        })
        .collect();
    Some((order.iter().map(|axis| axis.axis_tag()).collect(), words))
}

/// The word for where `axes` sits on `axis`. An axis the font does not vary
/// along tells what the file as a whole is, when it has just one word.
fn word_at<'a>(words: &'a [AxisWord], axis: Tag, axes: &[(Tag, f32)]) -> Option<&'a AxisWord> {
    let mut words = words.iter().filter(|word| word.axis == axis);
    let Some((_, at)) = axes.iter().find(|(tag, _)| *tag == axis) else {
        return words.next().filter(|_| words.next().is_none());
    };
    words
        .filter(|word| (word.from - 0.01..=word.to + 0.01).contains(at))
        .min_by(|a, b| (a.at - at).abs().total_cmp(&(b.at - at).abs()))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::text::sysfont;
    use crate::text::test_font::{longs, words, Letter, TestFont};

    /// A font that varies in weight, 300 to 700, and in width, 75 to 100, and
    /// names its cuts in that order: Light Condensed, Regular, Bold and Bold
    /// Condensed. Its slant has a word too, as in Ubuntu Mono.
    fn variable_font(family: &str, full_name: &str) -> TestFont {
        let mut font = TestFont::new(family, vec![Letter::bar('A', (100, 0), (500, 700))]);
        let spoken = [
            "Weight",
            "Width",
            "Light",
            "Regular",
            "Bold",
            "Condensed",
            "Normal",
            "Roman",
        ];
        font.names.push((4, full_name.into()));
        font.names.extend((256..).zip(spoken.map(String::from)));
        let axis = |tag: &[u8], range: [i32; 3], name: i16| {
            [tag, &longs(&range.map(|at| at << 16)), &words(&[0, name])].concat()
        };
        let cut = |at: [i32; 2]| [words(&[259, 0]), longs(&at.map(|at| at << 16))].concat();
        let fvar = [
            words(&[1, 0, 16, 2, 2, 20, 4, 12]),
            axis(b"wght", [300, 400, 700], 256),
            axis(b"wdth", [75, 100, 100], 257),
            [[300, 75], [400, 100], [700, 100], [700, 75]]
                .map(cut)
                .concat(),
        ];
        // A word that goes without saying has the flag 2.
        let word = |[axis, flags, name, at]: [i16; 4]| {
            [
                words(&[1, axis, flags, name]),
                longs(&[i32::from(at) << 16]),
            ]
            .concat()
        };
        let stat = [
            words(&[1, 1, 8, 3]),
            longs(&[20]),
            words(&[6]),
            longs(&[44]),
            words(&[259]),
            [&b"wght"[..], &words(&[256, 0]), b"wdth", &words(&[257, 1])].concat(),
            [&b"ital"[..], &words(&[263, 2])].concat(),
            words(&[12, 24, 36, 48, 60, 72]),
            [[0, 0, 258, 300], [0, 2, 259, 400], [0, 0, 260, 700]]
                .map(word)
                .concat(),
            [[1, 0, 261, 75], [1, 2, 262, 100], [2, 0, 263, 0]]
                .map(word)
                .concat(),
        ];
        font.tables = vec![(*b"fvar", fvar.concat()), (*b"STAT", stat.concat())];
        font
    }

    /// A cut goes by the words of its axes; bold and the slant are styles of a
    /// family, and Regular and Normal go without saying.
    #[rstest]
    #[case("Cut Test Bold Roman", 2)]
    #[case("Cut Test Something", 0)]
    fn a_cut_is_named_by_its_axes(#[case] full_name: &str, #[case] of_the_file: usize) {
        let font = variable_font("Cut Test", full_name).bytes();
        assert!(is_variable(&font, 0));
        let cuts = named_cuts(&font, 0);
        let families: Vec<&str> = cuts.iter().map(|cut| cut.family.as_str()).collect();
        let want = [
            "Cut Test Light Condensed",
            "Cut Test",
            "Cut Test",
            "Cut Test Condensed",
        ];
        assert_eq!(families, want);
        let file: Vec<bool> = cuts.iter().map(|cut| cut.names_file).collect();
        assert_eq!(file, [0, 1, 2, 3].map(|at| at == of_the_file));
        let default: Vec<bool> = cuts.iter().map(|cut| cut.is_default).collect();
        assert_eq!(default, [false, true, false, false]);
        assert_eq!(cuts[3].axis(b"wght"), Some(700.0));
    }

    #[test]
    fn each_cut_is_a_family_of_its_own() {
        variable_font("Listed Cuts", "Listed Cuts Roman").register("Listed-Cuts.ttf");
        for family in [
            "Listed Cuts",
            "Listed Cuts Condensed",
            "Listed Cuts Light Condensed",
        ] {
            assert!(sysfont::has_family(family), "{family}");
        }
        assert!(!sysfont::has_family("Listed Cuts Light"));
        let file = sysfont::family_for_file("Listed-Cuts.ttf");
        assert_eq!(file.as_deref(), Some("Listed Cuts"));
        // It has the bold of the one, not of the other.
        for (family, drawn) in [
            ("Listed Cuts", true),
            ("Listed Cuts Light Condensed", false),
        ] {
            let bold = sysfont::styled_family(family, true, false).expect("a bold");
            assert_eq!(sysfont::simulated(&bold).any(), !drawn, "{family}");
        }
    }
}
