//! The label points as a table.

use ocs_survey::conform::{Align, Column, Report};
use ocs_tin::Tin;

use crate::modules::civil::cutfill::label_text::{label_text, level_text, unit_name, TextSettings};
use crate::modules::civil::cutfill::labels::Label;

/// Which columns the table has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelKind {
    /// A grid over the ground: the easting and the northing.
    Grid,
    /// A road: the chainage and the offset.
    Road,
}

/// The label points as a table: the chainage and the offset, or the easting
/// and the northing, then the level of the ground, the level of the design and
/// the difference between them.
///
/// The levels are in drawing units; the settings say how long a drawing unit
/// is. The difference has the milling shift taken off it, as the classes and
/// the contours have.
pub fn table(
    labels: &[Label],
    kind: LabelKind,
    initial: &Tin,
    final_surface: &Tin,
    shift: f64,
    text: &TextSettings,
) -> String {
    let ground = initial.elevations();
    let design = final_surface.elevations();
    let mut report = Report { title: "Cut and fill".to_string(), ..Report::default() };
    report.columns = match kind {
        LabelKind::Grid => vec![Column::new("East", Align::Right), Column::new("North", Align::Right)],
        LabelKind::Road => vec![Column::new("Chainage", Align::Right), Column::new("Offset", Align::Right)],
    };
    // The levels are in metres and the difference in the unit that was
    // asked for; the headings say which is which.
    report.columns.push(Column::new("Initial (m)", Align::Right));
    report.columns.push(Column::new("Final (m)", Align::Right));
    report.columns.push(Column::new(&format!("Difference ({})", unit_name(text)), Align::Right));

    for label in labels {
        let mut row = Vec::with_capacity(report.columns.len());
        match kind {
            LabelKind::Grid => {
                row.push(format!("{:.3}", label.east));
                row.push(format!("{:.3}", label.north));
            }
            LabelKind::Road => {
                row.push(format!("{:.3}", label.chainage.unwrap_or_default()));
                row.push(format!("{:.3}", label.offset.unwrap_or_default()));
            }
        }
        match (ground.at(label.east, label.north), design.at(label.east, label.north)) {
            (Some(ground_level), Some(design_level)) => {
                row.push(level_text(ground_level, text));
                row.push(level_text(design_level, text));
                row.push(label_text(design_level - ground_level - shift, text));
            }
            // Where the ground is not there, the levels are not known.
            _ => {
                row.push("-".to_string());
                row.push("-".to_string());
                row.push("-".to_string());
            }
        }
        report.rows.push(row);
    }
    ocs_survey::conform::csv(&report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::civil::cutfill::label_text::{LengthUnit, TextSettings};
    use crate::modules::civil::cutfill::test_support::flat_tin;

    const EAST: f64 = 500_000.0;
    const NORTH: f64 = 6_900_000.0;

    fn text() -> TextSettings {
        TextSettings {
            metres_per_unit: 1.0,
            unit: LengthUnit::Metres,
            decimals: 2,
            plus: false,
            level_decimals: 2,
        }
    }

    fn label(east: f64, north: f64) -> Label {
        Label { chainage: None, offset: None, east, north, direction: None, rotation_deg: 0.0 }
    }

    #[test]
    fn the_table_of_a_grid_has_eastings_and_northings() {
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let final_surface = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 105.0);
        let labels = vec![label(EAST + 5.0, NORTH + 5.0)];
        let csv = table(&labels, LabelKind::Grid, &initial, &final_surface, 0.0, &text());
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], "East,North,Initial (m),Final (m),Difference (m)");
        assert!(lines[1].contains("100.00"), "{}", lines[1]);
        assert!(lines[1].contains("105.00"), "{}", lines[1]);
        assert!(lines[1].contains("5.00"), "{}", lines[1]);
    }

    #[test]
    fn the_table_of_a_road_has_chainages_and_offsets() {
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let final_surface = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 105.0);
        let labels = vec![Label { chainage: Some(20.0), offset: Some(-3.5), east: EAST + 5.0, north: NORTH + 5.0, direction: None, rotation_deg: 0.0 }];
        let csv = table(&labels, LabelKind::Road, &initial, &final_surface, 0.0, &text());
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], "Chainage,Offset,Initial (m),Final (m),Difference (m)");
        assert!(lines[1].starts_with("20.000,-3.500,"), "{}", lines[1]);
    }

    #[test]
    fn the_milling_shift_is_taken_off_the_difference() {
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let final_surface = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 105.0);
        let labels = vec![label(EAST + 5.0, NORTH + 5.0)];
        let csv = table(&labels, LabelKind::Grid, &initial, &final_surface, 1.0, &text());
        assert!(csv.lines().nth(1).unwrap().contains("4.00"), "{}", csv);
    }

    #[test]
    fn the_table_has_the_unit_in_the_headings() {
        let settings = TextSettings {
            metres_per_unit: 1.0,
            unit: LengthUnit::Millimetres,
            decimals: 1,
            plus: true,
            level_decimals: 2,
        };
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let final_surface = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 105.0);
        let labels = vec![label(EAST + 5.0, NORTH + 5.0)];
        let csv = table(&labels, LabelKind::Grid, &initial, &final_surface, 0.0, &settings);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], "East,North,Initial (m),Final (m),Difference (mm)");
        // The levels are in metres and never have a plus sign.
        assert!(lines[1].contains("100.00"), "{}", lines[1]);
        assert!(lines[1].contains("105.00"), "{}", lines[1]);
        // The difference is in millimetres and has the plus sign.
        assert!(lines[1].contains("+5000.0"), "{}", lines[1]);
    }

    #[test]
    fn a_label_off_the_ground_has_no_levels() {
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let final_surface = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 105.0);
        let labels = vec![label(EAST + 500.0, NORTH + 5.0)];
        let csv = table(&labels, LabelKind::Grid, &initial, &final_surface, 0.0, &text());
        assert!(csv.lines().nth(1).unwrap().ends_with("-,-,-"), "{}", csv);
    }
}
