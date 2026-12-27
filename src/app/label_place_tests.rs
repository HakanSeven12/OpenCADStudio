//! A label's text is stored where its landing asks for it after each edit that
//! changes how large it is or where it meets its leader: what opens the drawing
//! next takes the place, and the line under the text, as they are stored.

use document::entities::multileader::TextAttachmentPointType;
use document::entities::{EntityType, LeaderContentType, MultiLeader, TextAttachmentType};
use document::types::Vector3;
use document::Handle;
use glam::DVec3;

use super::{Message, OpenCADStudio};
use crate::command::StepInput;
use crate::entities::multileader_text::settle;
use crate::scene::model::object::GripApply;
use crate::ui::messages::MTextMsg;
use crate::ui::properties::PropMsg;
use crate::ui::window::find_replace::{FindMsg, FindScope};

/// A label on the left of its leader, so that a longer text starts elsewhere,
/// over a line that its landing carries on.
fn label(text: &str, height: f64) -> MultiLeader {
    let arrow = Vector3::new(10.0, 10.0, 0.0);
    let mut ml = MultiLeader::with_text(text, Vector3::ZERO, vec![arrow]);
    ml.content_type = LeaderContentType::MText;
    let context = &mut ml.context;
    context.text_height = height;
    context.text_attachment_point = TextAttachmentPointType::TopLeft;
    context.text_left_attachment = TextAttachmentType::BottomLine;
    context.text_right_attachment = TextAttachmentType::BottomLine;
    context.landing_gap = 1.0;
    let root = &mut context.leader_roots[0];
    root.connection_point = Vector3::ZERO;
    root.direction = Vector3::new(-1.0, 0.0, 0.0);
    root.landing_distance = 5.0;
    ml
}

fn add(app: &mut OpenCADStudio, mut ml: MultiLeader) -> Handle {
    let scene = &mut app.tabs[app.active_tab].scene;
    settle(&mut ml, &scene.session.document);
    scene.add_entity(EntityType::MultiLeader(Box::new(ml)))
}

fn select(app: &mut OpenCADStudio, handle: Handle) {
    app.tabs[app.active_tab].scene.select_entity(handle, true);
    app.refresh_properties();
}

fn type_property(app: &mut OpenCADStudio, handle: Handle, field: &'static str, value: &str) {
    select(app, handle);
    let value = value.into();
    let _ = app.update(Message::Prop(PropMsg::GeomInput { field, value }));
    let _ = app.update(Message::Prop(PropMsg::GeomCommit(field)));
}

fn choose_property(app: &mut OpenCADStudio, handle: Handle, field: &'static str, value: &str) {
    select(app, handle);
    let value = value.into();
    let _ = app.update(Message::Prop(PropMsg::GeomChoiceChanged { field, value }));
}

fn match_a_taller_label(app: &mut OpenCADStudio, handle: Handle) {
    let taller = add(app, label("OTHER", 7.0));
    let _ = app.run_command_line("MATCHPROP");
    let _ = app.feed_command(StepInput::EntityPick(taller, DVec3::ZERO));
    let _ = app.feed_command(StepInput::SelectionComplete(vec![handle]));
}

fn replace_text(app: &mut OpenCADStudio, _: Handle) {
    let _ = app.open_find_replace();
    app.dialogs.find_replace.scope = FindScope::Space;
    for message in [
        FindMsg::Search("NOTE".into()),
        FindMsg::Replacement("LONGER NOTE".into()),
        FindMsg::ReplaceAll,
    ] {
        let _ = app.update(Message::Find(message));
    }
}

fn type_a_line(app: &mut OpenCADStudio, handle: Handle) {
    app.open_mtext_editor(DVec3::ZERO, Some(handle), "NOTE", 2.5, None);
    app.mtext_type("\nTWO");
    let _ = app.update(Message::MText(MTextMsg::Ok));
}

fn drag_the_width(app: &mut OpenCADStudio, handle: Handle) {
    // One vertex, both ends of the landing and the text come before it.
    let narrower = GripApply::Translate(DVec3::new(-12.0, 0.0, 0.0));
    app.tabs[app.active_tab]
        .scene
        .apply_grip(handle, 4, narrower);
}

fn labels(app: &OpenCADStudio) -> Vec<MultiLeader> {
    let document = &app.tabs[app.active_tab].scene.session.document;
    let labels = document.entities().filter_map(|entity| match entity {
        EntityType::MultiLeader(ml) => Some((**ml).clone()),
        _ => None,
    });
    labels.collect()
}

fn place(ml: &MultiLeader) -> [Vector3; 2] {
    [ml.context.text_location, ml.context.content_base_point]
}

/// Where the landing of a label asks for its text and its base point.
fn asked(app: &OpenCADStudio, ml: &MultiLeader) -> [Vector3; 2] {
    let mut ml = ml.clone();
    settle(&mut ml, &app.tabs[app.active_tab].scene.session.document);
    place(&ml)
}

#[test]
fn an_edited_label_is_stored_where_its_landing_asks() {
    type Edit = fn(&mut OpenCADStudio, Handle);
    let edits: [(&str, Edit); 7] = [
        ("height", |app, label| {
            type_property(app, label, "text_height", "5")
        }),
        ("gap", |app, label| {
            type_property(app, label, "landing_gap", "3")
        }),
        ("attachment", |app, label| {
            choose_property(app, label, "text_right_attachment", "Middle of text")
        }),
        ("MATCHPROP", match_a_taller_label),
        ("find and replace", replace_text),
        ("editor", type_a_line),
        ("width", drag_the_width),
    ];
    for (name, edit) in edits {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let mut note = label(
            if name == "width" {
                "NOTE NOTE NOTE"
            } else {
                "NOTE"
            },
            2.5,
        );
        note.context.text_width = if name == "width" { 40.0 } else { 0.0 };
        let handle = add(&mut app, note);
        let before = labels(&app).remove(0);
        assert_eq!(
            place(&before),
            asked(&app, &before),
            "{name}: as it was made"
        );
        edit(&mut app, handle);
        let after = labels(&app).remove(0);
        assert_eq!(after.common.handle, handle, "{name}");
        assert_ne!(place(&after), place(&before), "{name} moves the text");
        let gone = |[text, base]: [Vector3; 2]| {
            let [asked_text, asked_base] = asked(&app, &after);
            (text - asked_text).length() + (base - asked_base).length()
        };
        assert!(gone(place(&after)) < 1e-9, "{name}: {:?}", place(&after));
    }
}

/// So is a label just made, on either side of its leader.
#[test]
fn a_new_label_is_stored_where_its_landing_asks() {
    for elbow in [10.0, -10.0] {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("MLEADER");
        let _ = app.feed_command(StepInput::Text("T".into()));
        let _ = app.feed_command(StepInput::Text("NOTE".into()));
        let _ = app.feed_command(StepInput::Point(DVec3::ZERO));
        let _ = app.feed_command(StepInput::Point(DVec3::new(elbow, 10.0, 0.0)));
        let made = labels(&app);
        let [made] = &made[..] else {
            panic!("one label, not {}", made.len());
        };
        assert_eq!(made.context.text_string, "NOTE");
        assert!(!made.context.word_break, "its long words run over");
        assert_eq!(place(made), asked(&app, made));
    }
}

/// A style with a taller text moves the text of a label at each of its scales.
#[test]
fn a_style_moves_the_text_of_a_label_at_each_scale() {
    use crate::scene::annotative::{
        apply_mleader_style_to_object, create_annotation_context, ensure_scale_object,
        entity_for_annotation_context,
    };
    use document::objects::{MultiLeaderStyle, Scale};

    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let handle = add(&mut app, label("NOTE", 2.5));
    let document = &mut app.tabs[app.active_tab].scene.session.document;
    let scales = [("1:1", 1.0), ("1:50", 50.0)].map(|(name, units)| {
        let scale = ensure_scale_object(document, &Scale::new(name, 1.0, units));
        assert!(create_annotation_context(document, handle, scale), "{name}");
        scale
    });
    let at = |app: &OpenCADStudio, scale: Handle| {
        let document = &app.tabs[app.active_tab].scene.session.document;
        let entity = document.get_entity(handle).expect("the label");
        match entity_for_annotation_context(document, entity, Some(scale)).as_ref() {
            EntityType::MultiLeader(ml) => (**ml).clone(),
            other => panic!("no label: {other:?}"),
        }
    };
    let before = scales.map(|scale| place(&at(&app, scale)));
    let mut style = MultiLeaderStyle::new("TALL");
    style.is_annotative = true;
    style.text_height = 5.0;
    let document = &mut app.tabs[app.active_tab].scene.session.document;
    assert!(apply_mleader_style_to_object(document, handle, &style));
    for (scale, before) in scales.into_iter().zip(before) {
        let label = at(&app, scale);
        assert_eq!(label.context.text_height, 5.0 * label.context.scale_factor);
        assert_ne!(place(&label), before);
        let gone = place(&label).into_iter().zip(asked(&app, &label));
        assert!(gone.map(|(at, asked)| (at - asked).length()).sum::<f64>() < 1e-9);
    }
}
