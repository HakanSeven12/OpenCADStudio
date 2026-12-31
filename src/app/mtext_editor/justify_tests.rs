//! Another attachment point leaves the box where it was drawn (#6473).
use super::*;
use crate::app::{Message, OpenCADStudio};
use crate::modules::annotate::text_edit::{Justify, TextFrame};
use crate::ui::messages::MTextMsg;

fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(1));
    app.active_tab = 1;
    app
}

/// The editor as MTEXT opens it over a box 20 wide and 12 high, whose top left
/// corner is at 100,50.
fn over_a_box(app: &mut OpenCADStudio) {
    let mut template = MText::default();
    template.insertion_point = Vector3::new(100.0, 50.0, 0.0);
    template.height = 2.5;
    template.rectangle_width = 20.0;
    template.rectangle_height = Some(12.0);
    let at = DVec3::new(100.0, 50.0, 0.0);
    app.open_mtext_editor(at, None, "1 : 1", 2.5, Some(template));
}

fn justify(app: &mut OpenCADStudio, to: AttachmentPoint) {
    let _ = app.update(Message::MText(MTextMsg::Justify(to)));
}

fn ed(app: &OpenCADStudio) -> &MTextEditorState {
    app.mtext_editor.as_ref().unwrap()
}

/// The box shown: left, top, right and bottom in the drawing.
fn shown(app: &OpenCADStudio) -> [f64; 4] {
    let ed = ed(app);
    let (top, bottom) = ed.frame_extent();
    let left = ed.pos.x - ed.frame_width() * [0.0, 0.5, 1.0][match ed.box_growth() {
        2.0 => 1,
        g if g < 0.0 => 2,
        _ => 0,
    }];
    let (top, bottom) = (ed.pos.y + f64::from(top), ed.pos.y + f64::from(bottom));
    [left, top, left + ed.frame_width(), bottom]
}

fn close(a: &[f64], b: &[f64]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3)
}

#[test]
fn a_text_centred_in_the_editor_is_centred_in_the_box_drawn_for_it() {
    use AttachmentPoint as A;
    let mut app = app();
    over_a_box(&mut app);
    let drawn = [100.0, 50.0, 120.0, 38.0];
    assert!(close(&shown(&app), &drawn), "{:?}", shown(&app));
    for (to, at) in [
        (A::MiddleCenter, [110.0, 44.0]),
        (A::BottomRight, [120.0, 38.0]),
        (A::TopLeft, [100.0, 50.0]),
        (A::MiddleCenter, [110.0, 44.0]),
    ] {
        justify(&mut app, to);
        let pos = ed(&app).pos;
        assert!(close(&[pos.x, pos.y], &at), "{to:?}: {pos}");
        assert!(close(&shown(&app), &drawn), "{to:?}: {:?}", shown(&app));
    }
    app.mtext_undo();
    assert!(close(&[ed(&app).pos.x, ed(&app).pos.y], &[100.0, 50.0]));
    app.mtext_redo();

    assert!(app.mtext_commit());
    let doc = &app.tabs[1].scene.session.document;
    let mt = doc.entities().find(|e| matches!(e, EntityType::MText(_))).unwrap();
    let frame = TextFrame::of(mt, doc).unwrap();
    let (a, b) = (frame.anchor(Justify::TL), frame.anchor(Justify::BR));
    let middle = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    assert!(close(&middle, &[110.0, 44.0]), "{middle:?}");
}

#[test]
fn the_top_of_the_box_stays_while_its_height_is_dragged() {
    let mut app = app();
    over_a_box(&mut app);
    justify(&mut app, AttachmentPoint::MiddleCenter);
    for height in [15.0, 30.0, 18.0] {
        let _ = app.update(Message::MText(MTextMsg::HeightDrag(Some(height))));
        let box_ = shown(&app);
        assert!(close(&box_, &[100.0, 50.0, 120.0, 50.0 - height]), "{box_:?}");
    }
}

/// A stored text without a height keeps its lines at their height, turned or
/// not, and goes to its place on the width.
#[test]
fn a_stored_text_moves_only_along_its_lines() {
    let mut app = app();
    let mut mt = MText::with_value(r"Two\Plines", Vector3::new(30.0, 40.0, 0.0));
    mt.height = 2.5;
    mt.rectangle_width = 20.0;
    mt.rotation = std::f64::consts::FRAC_PI_2;
    let h = app.tabs[1]
        .scene
        .session.document
        .add_entity(EntityType::MText(Box::new(mt)))
        .unwrap();
    let drawn = |app: &OpenCADStudio| {
        let doc = &app.tabs[1].scene.session.document;
        let frame = TextFrame::of(doc.get_entity(h).unwrap(), doc).unwrap();
        (frame.anchor(Justify::TL), frame.anchor(Justify::BR))
    };
    let before = drawn(&app);
    app.open_mtext_editor(DVec3::new(30.0, 40.0, 0.0), Some(h), r"Two\Plines", 2.5, None);
    justify(&mut app, AttachmentPoint::MiddleRight);
    assert!(app.mtext_commit());
    let after = drawn(&app);
    // The lines run up the drawing: across them is x.
    assert!(close(&[after.0[0], after.1[0]], &[before.0[0], before.1[0]]), "{before:?} {after:?}");
    let EntityType::MText(mt) = app.tabs[1].scene.session.document.get_entity(h).unwrap() else {
        panic!()
    };
    assert!((mt.insertion_point.y - 60.0).abs() < 1e-6, "{:?}", mt.insertion_point);
}

/// A stored text without a width either stays where it is drawn.
#[test]
fn a_stored_text_without_a_box_stays() {
    let mut app = app();
    let mut mt = MText::with_value(r"Two\Plines", Vector3::new(30.0, 40.0, 0.0));
    mt.height = 2.5;
    mt.rectangle_width = 0.0;
    let h = app.tabs[1]
        .scene
        .session.document
        .add_entity(EntityType::MText(Box::new(mt)))
        .unwrap();
    let drawn = |app: &OpenCADStudio| {
        let doc = &app.tabs[1].scene.session.document;
        let frame = TextFrame::of(doc.get_entity(h).unwrap(), doc).unwrap();
        let (a, b) = (frame.anchor(Justify::TL), frame.anchor(Justify::BR));
        [a[0], a[1], b[0], b[1]]
    };
    let before = drawn(&app);
    app.open_mtext_editor(DVec3::new(30.0, 40.0, 0.0), Some(h), r"Two\Plines", 2.5, None);
    justify(&mut app, AttachmentPoint::BottomRight);
    assert!(app.mtext_commit());
    let after = drawn(&app);
    assert!(close(&after, &before), "{before:?} {after:?}");
}
