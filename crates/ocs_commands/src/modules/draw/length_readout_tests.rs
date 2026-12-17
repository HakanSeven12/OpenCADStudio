//! The lengths that ARC, ELLIPSE and MEASUREGEOM show beside a prompt follow
//! the drawing's units, not a fixed number of places.

use glam::DVec3;

use super::draw::arc::{ArcCSECommand, ArcCSLCommand, ArcSCECommand, ArcSCLCommand};
use super::draw::ellipse::{EllipseArcCommand, EllipseAxisCommand, EllipseCommand};
use crate::command::CadCommand;
use crate::modules::prompt_units_test_support::in_drawing_units;

const CENTER: DVec3 = DVec3::new(30.0, 6.0, 0.0);
/// 18 units from [`CENTER`].
const START: DVec3 = DVec3::new(48.0, 6.0, 0.0);

fn prompt_after(mut command: impl CadCommand, points: &[DVec3]) -> String {
    for point in points {
        command.on_point(*point);
    }
    in_drawing_units(|| command.prompt())
}

#[test]
fn arc_center_and_radius_follow_lunits() {
    assert_eq!(
        prompt_after(ArcCSECommand::new(), &[CENTER, START]),
        "ARC  Specify end point  [c=(2'-6\",6\") r=1'-6\"]:"
    );
    assert_eq!(
        prompt_after(ArcSCECommand::new(), &[START, CENTER]),
        "ARC SCE  Specify end point  [r=1'-6\"]:"
    );
    assert_eq!(
        prompt_after(ArcSCLCommand::new(), &[START, CENTER]),
        "ARC SCL  Click chord end or type chord length  [r=1'-6\"]:"
    );
    assert_eq!(
        prompt_after(ArcCSLCommand::new(), &[CENTER, START]),
        "ARC CSL  Click chord end or type chord length  [r=1'-6\"]:"
    );
}

#[test]
fn ellipse_major_radius_follows_lunits() {
    let tail = "Specify minor axis point or type half-length  [major r=1'-6\"]:";
    let points = [CENTER, START];
    assert_eq!(
        prompt_after(EllipseCommand::new(), &points),
        format!("ELLIPSE  {tail}")
    );
    assert_eq!(
        prompt_after(EllipseArcCommand::new(), &points),
        format!("ELLIPSE ARC  {tail}")
    );
    // The axis method takes both ends of the axis: 36 apart.
    assert_eq!(
        prompt_after(
            EllipseAxisCommand::new(),
            &[CENTER, CENTER + DVec3::new(36.0, 0.0, 0.0)]
        ),
        format!("ELLIPSE (Axis)  {tail}")
    );
}
