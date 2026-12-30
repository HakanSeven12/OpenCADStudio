//! HATCH, GRADIENT and BOUNDARY take an outline whose corners are open by a
//! rounding only, as other programs leave them (#6363).

use super::super::*;
use document::EntityType;

/// A national grid coordinate.
const FAR: f64 = 4_517_126.0;

fn drawn(lines: &[String]) -> Vec<EntityType> {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        let task = app.run_command_line(line);
        app.drive_headless_task(task).unwrap();
    }
    let document = &app.tabs[app.active_tab].scene.session.document;
    document.model_space_entities().cloned().collect()
}

fn line(a: [f64; 2], b: [f64; 2]) -> String {
    let [ax, ay, bx, by] = [a[0], a[1], b[0], b[1]].map(|v| v + FAR);
    format!("LINE {ax:.9},{ay:.9} {bx:.9},{by:.9} \"\"")
}

/// Outlines of 10 x 10 around 5,5 with an opening of `gap`.
fn outlines(gap: f64) -> Vec<(&'static str, Vec<String>, usize)> {
    let top = |x| line([x, 10.0], [0.0, 10.0]);
    let bottom = line([0.0, 0.0], [10.0, 0.0]);
    let left = line([0.0, 10.0], [0.0, 0.0]);
    let right = line([10.0, 0.0], [10.0, 10.0]);
    vec![
        ("two ends", vec![bottom.clone(), right.clone(), top(10.0 - gap), left.clone()], 4),
        // The right side goes on past the corner that the top stops short of.
        (
            "an end beside a line",
            vec![bottom.clone(), line([10.0, 0.0], [10.0, 20.0]), top(10.0 - gap), left.clone()],
            4,
        ),
        // Another line ends at the corner too, so neither end there is loose.
        (
            "a corner of three lines",
            vec![
                bottom,
                right,
                line([10.0, 10.0], [20.0, 10.0]),
                top(10.0 - gap),
                line([10.0 - gap, 10.0], [15.0, 20.0]),
                left,
            ],
            4,
        ),
    ]
}

#[test]
fn corners_open_by_a_rounding_are_closed() {
    let pick = format!("{},{}", FAR + 5.0, FAR + 5.0);
    for gap in [2.0e-6, 5.0e-6, 5.0e-5] {
        for (name, lines, sides) in outlines(gap) {
            for command in ["-HATCH {} \"\"", "GRADIENT K {} \"\"", "-HATCH S ALL \"\" \"\""] {
                let mut lines = lines.clone();
                lines.push(command.replace("{}", &pick));
                let entities = drawn(&lines);
                let hatches: Vec<_> = entities
                    .iter()
                    .filter_map(|entity| match entity {
                        EntityType::Hatch(hatch) => Some(hatch),
                        _ => None,
                    })
                    .collect();
                let [hatch] = hatches[..] else {
                    panic!("{name} {gap} {command}: {} hatches", hatches.len());
                };
                let area = hatch.area().unwrap_or(0.0);
                assert!((area - 100.0).abs() < 1.0e-3, "{name} {gap} {command}: {area}");
                assert_eq!(hatch.paths.len(), 1, "{name} {gap} {command}");
                assert!(
                    hatch.paths[0].boundary_handles.len() >= sides,
                    "{name} {gap} {command}: {:?}",
                    hatch.paths[0].boundary_handles
                );
            }
        }
    }
}

#[test]
fn a_gap_that_can_be_seen_stays_open() {
    let pick = format!("{},{}", FAR + 5.0, FAR + 5.0);
    for (name, mut lines, _) in outlines(1.0e-3) {
        lines.push(format!("-HATCH {pick} \"\""));
        let entities = drawn(&lines);
        assert!(!entities.iter().any(|e| matches!(e, EntityType::Hatch(_))), "{name}");
    }
}
