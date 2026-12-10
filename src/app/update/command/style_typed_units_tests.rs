//! The multileader, multiline and table style managers read each typed
//! value as what it is: a size in the drawing's unit, a factor, a whole
//! number or degrees.

use crate::app::{Message, OpenCADStudio};
use crate::ui::style::mleaderstyle::{MLeaderMsg, MlsMsg};
use crate::ui::style::mlstyle::MlMsg;
use crate::ui::style::tablestyle::TableStyleMsg;
use document::objects::ObjectType;

/// A new millimetre drawing that shows grads.
fn millimetres_in_grads() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let header = &mut app.tabs[i].scene.session.document.header;
    header.insertion_units = 4;
    header.angular_unit_format = 2;
    app
}

fn objects(app: &OpenCADStudio) -> impl Iterator<Item = &ObjectType> {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .objects
        .values()
}

#[test]
fn a_multileader_style_reads_sizes_factors_and_a_point_count() {
    let mut app = millimetres_in_grads();
    let _ = app.update(Message::MLeader(MLeaderMsg::StyleDialogOpen));
    let _ = app.update(Message::MLeaderStyleDlg(MlsMsg::Modify));
    let name = app.style_dialogs.mleaderstyle_selected.clone();
    let edit = |app: &mut OpenCADStudio, field: &'static str, value: &str| {
        let _ = app.update(Message::MLeader(MLeaderMsg::StyleEdit {
            field,
            value: value.into(),
        }));
    };
    edit(&mut app, "arrowhead_size", "2cm");
    edit(&mut app, "text_height", "=5/2");
    edit(&mut app, "block_scale", "=3/2");
    let _ = app.update(Message::MLeaderStyleDlg(MlsMsg::Constraint(
        "max_points",
        true,
    )));
    edit(&mut app, "max_points", "=2*3");
    let _ = app.update(Message::MLeaderStyleDlg(MlsMsg::Ok));
    let stored = |app: &OpenCADStudio| {
        objects(app)
            .find_map(|o| match o {
                ObjectType::MultiLeaderStyle(s) if s.name == name => Some(s.clone()),
                _ => None,
            })
            .expect("the style")
    };
    let style = stored(&app);
    assert!(
        (style.arrowhead_size - 20.0).abs() < 1e-9,
        "{}",
        style.arrowhead_size
    );
    assert!((style.text_height - 2.5).abs() < 1e-9);
    assert!((style.block_content_scale_x - 1.5).abs() < 1e-9);
    assert_eq!(style.max_leader_points, 6);
    // A scale is a factor: OK refuses a unit name and keeps the scale.
    let _ = app.update(Message::MLeaderStyleDlg(MlsMsg::Modify));
    edit(&mut app, "block_scale", "2m");
    let _ = app.update(Message::MLeaderStyleDlg(MlsMsg::Ok));
    assert!((stored(&app).block_content_scale_x - 1.5).abs() < 1e-9);
}

#[test]
fn a_multiline_style_reads_offsets_as_lengths_and_cap_angles_in_degrees() {
    let mut app = millimetres_in_grads();
    let _ = app.update(Message::Ml(MlMsg::StyleDialogOpen));
    let edit = |app: &mut OpenCADStudio, field: &'static str, value: &str| {
        let _ = app.update(Message::Ml(MlMsg::StyleEdit {
            field,
            value: value.into(),
        }));
    };
    edit(&mut app, "start_angle", "50g");
    edit(&mut app, "end_angle", "=90/2");
    let _ = app.update(Message::Ml(MlMsg::StyleElementEdit {
        index: 0,
        field: "offset",
        value: "1cm".into(),
    }));
    let i = app.active_tab;
    let style = app.mlstyle_mut(i).expect("the style").clone();
    assert!((style.start_angle.to_degrees() - 45.0).abs() < 1e-9);
    assert!((style.end_angle.to_degrees() - 45.0).abs() < 1e-9);
    assert!(
        (style.elements[0].offset - 10.0).abs() < 1e-9,
        "{}",
        style.elements[0].offset
    );
}

#[test]
fn a_table_cell_style_reads_lengths_and_degrees() {
    let mut app = millimetres_in_grads();
    let _ = app.update(Message::TableStyle(TableStyleMsg::DialogOpen));
    let edit = |app: &mut OpenCADStudio, field: &'static str, value: &str| {
        let _ = app.update(Message::TableStyle(TableStyleMsg::CellEdit {
            field,
            value: value.into(),
        }));
    };
    edit(&mut app, "height", "1cm");
    edit(&mut app, "angle", "100g");
    edit(&mut app, "hmargin", "=3/2");
    edit(&mut app, "vmargin", "2cm");
    let i = app.active_tab;
    let cell_name = app.table_style_dialog.ts_cell.clone();
    let style = app.tablestyle_mut(i).expect("the style");
    let cell = style
        .cell_style_mut(&cell_name)
        .expect("the cell style")
        .clone();
    let format = &cell.cell_style.content_format;
    assert!(
        (format.text_height - 10.0).abs() < 1e-9,
        "{}",
        format.text_height
    );
    assert!((format.rotation.to_degrees() - 90.0).abs() < 1e-9);
    let (h, v) = cell.cell_style.margins().expect("margins");
    assert!((h - 1.5).abs() < 1e-9 && (v - 20.0).abs() < 1e-9, "{h} {v}");
}
