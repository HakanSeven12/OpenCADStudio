//! The text of an ordinate dimension stands past the end of its leader,
//! whichever command made it.

use super::OpenCADStudio;
use document::entities::{Dimension, DimensionOrdinate};
use document::types::Vector3;
use document::EntityType;

fn ordinates(lines: &[&str]) -> Vec<DimensionOrdinate> {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        let _ = app.run_command_line(line);
    }
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Dimension(d) => match &**d {
                Dimension::Ordinate(o) => Some(o.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

#[test]
fn ordinate_text_is_placed_by_the_leader_in_every_command() {
    let cases: [(&[&str], usize); 4] = [
        (&["DIMORDINATE 10,0 10,20"], 1),
        (&["DIMORDINATE 10,0 10,20", "DIMCONTINUE 30,0 \"\" \"\""], 2),
        (&["DIMORDINATE 10,0 10,20", "DIMBASELINE 30,0 \"\" \"\""], 2),
        (&["LINE 0,0 0,10 ", "LINE 5,0 5,10 ", "QDIM ALL \"\" O 0,15"], 2),
    ];
    for (lines, count) in cases {
        let made = ordinates(lines);
        assert!(made.len() >= count, "{lines:?}: {}", made.len());
        for dimension in made {
            assert_eq!(dimension.base.text_middle_point, Vector3::ZERO, "{lines:?}");
            assert!(!dimension.base.text_user_positioned, "{lines:?}");
        }
    }
}
