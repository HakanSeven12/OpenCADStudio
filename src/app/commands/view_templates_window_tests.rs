//! The View Templates window: what it edits, and what Apply writes.

use super::view_templates_tests::*;
use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::ui::messages::ArrowKey;
use crate::ui::window::view_templates::{Action, Linked, Problem, State, ViewTemplatesMsg as Msg};
use document::tables::Layer;
use document::types::{Color, LineWeight, Transparency};
use document::Handle;
use ocs_session::view_templates::{self as templates, Property, Taken, ViewTemplate};

fn send(app: &mut OpenCADStudio, message: Msg) {
    let _ = app.update(Message::ViewTemplates(message));
}

fn state(app: &OpenCADStudio) -> &State {
    &app.dialogs.view_templates.as_ref().unwrap().state
}

fn stored(app: &OpenCADStudio) -> Vec<ViewTemplate> {
    templates::templates(doc(app))
}

fn names(all: &[ViewTemplate]) -> Vec<&str> {
    all.iter().map(|template| template.name.as_str()).collect()
}

fn frozen(app: &OpenCADStudio, handle: Handle, name: &str) -> bool {
    viewport(app, handle)
        .frozen_layers
        .contains(&layer(app, name))
}

/// [`linked`] with the window open.
fn opened() -> (OpenCADStudio, [Handle; 2]) {
    let (mut app, viewports) = linked();
    run(&mut app, "VIEWTEMPLATE");
    assert!(app.dialog_open(ModalKind::ViewTemplates));
    (app, viewports)
}

#[test]
fn the_window_writes_only_on_apply_and_one_undo_takes_it_back() {
    let (mut app, [first, second]) = opened();
    let (steps, before) = (undo_steps(&app), stored(&app));
    assert_eq!(state(&app).selected(), Some(0));
    assert!(!state(&app).changed());

    send(&mut app, Msg::Name(" Ground floor ".into()));
    send(&mut app, Msg::Scale(Some("1:50".into())));
    send(&mut app, Msg::AddRule);
    assert_eq!(state(&app).problem(), Some(Problem::Pattern));
    send(&mut app, Msg::Apply);
    assert_eq!(stored(&app), before, "a rule without a pattern");
    send(&mut app, Msg::Pattern(" a-w* ".into()));
    assert_eq!(state(&app).problem(), None);
    assert!(state(&app).changed());
    assert_eq!((undo_steps(&app), stored(&app)), (steps, before.clone()));
    assert!(!frozen(&app, first, "A-WALL"));

    send(&mut app, Msg::Apply);
    let i = app.active_tab;
    app.finish_pending_history(i);
    assert_eq!(undo_steps(&app), steps + 1);
    let after = stored(&app);
    assert_eq!(names(&after), ["Ground floor"]);
    assert_eq!(after[0].id, before[0].id, "the links stay");
    assert!(after[0].rules.iter().any(|rule| rule.pattern == "a-w*"));
    for handle in [first, second] {
        assert!(frozen(&app, handle, "A-WALL"));
        assert!(frozen(&app, handle, "E-LITE"), "as before");
        assert_ne!(scale(&app, handle), 0.1);
    }
    assert!(
        !state(&app).changed(),
        "the window has the stored templates"
    );
    assert!(app.tabs[i].dirty);
    send(&mut app, Msg::Apply);
    app.finish_pending_history(i);
    assert_eq!(undo_steps(&app), steps + 1, "nothing to apply");

    // An open window holds the U command back.
    app.undo_active_tab();
    let _ = app.update(Message::Noop);
    assert_eq!(stored(&app), before);
    assert!(!frozen(&app, first, "A-WALL") && !frozen(&app, second, "A-WALL"));
    assert_eq!(names(state(&app).templates()), ["Plan"], "the window too");
}

/// Each field of a rule, as the viewports then show it.
#[test]
fn a_rule_overrides_the_properties_that_are_checked() {
    let (mut app, [first, _]) = opened();
    let fence = doc(&app).line_types.get("FENCE").unwrap().handle;
    send(&mut app, Msg::New);
    let index = state(&app).selected().unwrap();
    assert_eq!(names(state(&app).templates()), ["Plan", "View template"]);
    send(&mut app, Msg::AddRule);
    send(&mut app, Msg::Pattern("A-WALL".into()));
    send(&mut app, Msg::Action(Action::Override));
    for message in [
        Msg::SetColor(true),
        Msg::Color(Color::from_index(1)),
        Msg::SetLinetype(true),
        Msg::Linetype(fence),
        Msg::SetLineweight(true),
        Msg::Lineweight(LineWeight::Value(35)),
        Msg::SetTransparency(true),
        Msg::Transparency(Transparency::from_percent_points(50.0)),
    ] {
        send(&mut app, message);
    }
    let settings = state(&app).templates()[index].rules[0].settings;
    assert_eq!(settings.color, Some(0xC300_0001_u32 as i32));
    assert_eq!(settings.linetype, Some(fence));
    assert_eq!(settings.lineweight, Some(35));
    assert_eq!(settings.transparency, Some(0x0200_0000 | 127));
    assert_eq!(settings.frozen, None);
    send(&mut app, Msg::Apply);

    select(&mut app, &[first]);
    run(&mut app, "VIEWTEMPLATE LINK \"View template\"");
    let link = templates::link_of(doc(&app), first).unwrap();
    let wall = layer(&app, "A-WALL");
    let (_, set) = link
        .layers
        .iter()
        .find(|(layer, _)| *layer == wall)
        .unwrap();
    for property in Property::ALL {
        assert_eq!(set.get(property), settings.get(property), "{property:?}");
    }

    for message in [
        Msg::SetColor(false),
        Msg::SetLinetype(false),
        Msg::SetLineweight(false),
        Msg::SetTransparency(false),
    ] {
        send(&mut app, message);
    }
    let settings = state(&app).templates()[index].rules[0].settings;
    assert_eq!(settings, Default::default());
    send(&mut app, Msg::SetColor(true));
    send(&mut app, Msg::Action(Action::Show));
    let settings = state(&app).templates()[index].rules[0].settings;
    assert_eq!((settings.frozen, settings.color), (Some(false), None));
}

#[test]
fn rules_are_added_moved_and_removed_and_their_layers_follow() {
    let (mut app, _) = opened();
    send(&mut app, Msg::New);
    let index = state(&app).selected().unwrap();
    let patterns = |app: &OpenCADStudio| -> Vec<String> {
        let rules = &state(app).templates()[index].rules;
        rules.iter().map(|rule| rule.pattern.clone()).collect()
    };
    for pattern in ["*-*", "E-LITE", "A-*"] {
        send(&mut app, Msg::AddRule);
        send(&mut app, Msg::Pattern(pattern.into()));
    }
    assert_eq!(patterns(&app), ["*-*", "E-LITE", "A-*"]);
    let layers = state(&app).drawing().layers.clone();
    let at = |name: &str| layers.iter().position(|layer| layer == name).unwrap();
    assert_eq!(
        state(&app).matched()[0],
        [
            (at("A-FURN"), Taken::Fully(2)),
            (at("A-WALL"), Taken::Fully(2)),
            (at("E-LITE"), Taken::Fully(1)),
        ]
    );
    send(&mut app, Msg::MoveRule { up: false });
    assert_eq!(patterns(&app), ["*-*", "E-LITE", "A-*"], "the last one");
    send(&mut app, Msg::MoveRule { up: true });
    send(&mut app, Msg::MoveRule { up: true });
    send(&mut app, Msg::MoveRule { up: true });
    assert_eq!(patterns(&app), ["A-*", "*-*", "E-LITE"]);
    assert_eq!(state(&app).matched()[0].len(), 2);
    assert_eq!(state(&app).matched()[0][0].1, Taken::Fully(1));
    send(&mut app, Msg::MoveRule { up: false });
    assert_eq!(patterns(&app), ["*-*", "A-*", "E-LITE"]);
    send(&mut app, Msg::RemoveRule);
    assert_eq!(patterns(&app), ["*-*", "E-LITE"]);
    send(&mut app, Msg::SelectRule(0));
    send(&mut app, Msg::AddRule);
    assert_eq!(
        patterns(&app),
        ["*-*", "", "E-LITE"],
        "after the picked one"
    );
    for _ in 0..4 {
        send(&mut app, Msg::RemoveRule);
    }
    assert!(patterns(&app).is_empty() && state(&app).matched().is_empty());
}

#[test]
fn a_template_from_a_layer_state_and_a_deleted_one_wait_for_apply() {
    let (mut app, [first, _]) = opened();
    let before = stored(&app);
    send(&mut app, Msg::FromState("Plan".into()));
    assert_eq!(names(state(&app).templates()), ["Plan", "Plan 2"]);
    assert_eq!(state(&app).templates()[1].rules, before[0].rules);
    send(&mut app, Msg::Select(0));
    send(&mut app, Msg::Delete);
    assert_eq!(names(state(&app).templates()), ["Plan 2"]);
    assert_eq!(state(&app).selected(), Some(0));
    assert_eq!(stored(&app), before);
    assert!(templates::link_of(doc(&app), first).is_some());

    send(&mut app, Msg::Apply);
    assert_eq!(names(&stored(&app)), ["Plan 2"]);
    assert!(templates::link_of(doc(&app), first).is_none());
    assert!(frozen(&app, first, "E-LITE"), "it stays as it looks");
}

#[test]
fn two_templates_cannot_have_one_name() {
    let (mut app, _) = opened();
    send(&mut app, Msg::New);
    for name in ["plan ", "  "] {
        send(&mut app, Msg::Name(name.into()));
        assert_eq!(state(&app).problem(), Some(Problem::Name), "{name:?}");
        send(&mut app, Msg::Apply);
        assert_eq!(names(&stored(&app)), ["Plan"], "{name:?}");
    }
    // The name is free in the window, but a command took it meanwhile.
    send(&mut app, Msg::Name("Roof".into()));
    run(&mut app, "VIEWTEMPLATE FROMSTATE Plan roof");
    send(&mut app, Msg::Apply);
    assert_eq!(names(&stored(&app)), ["Plan", "roof"]);
    assert!(output(&app).contains("\"Roof\" already exists"));
    assert!(state(&app).changed(), "nothing typed is lost");
}

/// The window can stay open next to the drawing.
#[test]
fn the_window_follows_changes_made_beside_it() {
    let (mut app, [first, second]) = opened();
    let id = stored(&app)[0].id;
    let linked = |app: &OpenCADStudio| state(app).drawing().linked.clone();
    let expected = |viewports, with_exceptions| {
        vec![Linked {
            template: id,
            viewports,
            with_exceptions,
        }]
    };
    assert_eq!(linked(&app), expected(2, 0));
    let i = app.active_tab;
    app.push_undo_snapshot(i, "TEST");
    app.handle_vp_layer_update(first, vec!["A-WALL".into()], Vec::new());
    let _ = app.update(Message::Noop);
    assert_eq!(linked(&app), expected(2, 1));
    select(&mut app, &[second]);
    run(&mut app, "VIEWTEMPLATE UNLINK");
    let _ = app.update(Message::Noop);
    assert_eq!(linked(&app), expected(1, 1));

    send(&mut app, Msg::AddRule);
    send(&mut app, Msg::Pattern("X-*".into()));
    let rule = state(&app).templates()[0].rules.len() - 1;
    let rule = (0..=rule)
        .find(|rule| state(&app).templates()[0].rules[*rule].pattern == "X-*")
        .unwrap();
    assert!(state(&app).matched()[rule].is_empty());
    app.push_undo_snapshot(i, "TEST");
    let mut layer = Layer::new("X-NEW");
    layer.handle = doc_mut(&mut app).allocate_handle();
    doc_mut(&mut app).layers.add(layer).unwrap();
    let _ = app.update(Message::Noop);
    assert_eq!(state(&app).matched()[rule].len(), 1, "a new layer");

    // Another command's template arrives; the edit in the window stays.
    run(&mut app, "VIEWTEMPLATE FROMSTATE Plan Roof");
    let _ = app.update(Message::Noop);
    assert_eq!(names(state(&app).templates()), ["Plan"]);
    send(&mut app, Msg::Apply);
    assert_eq!(names(&stored(&app)), ["Plan", "Roof"]);
    assert_eq!(names(state(&app).templates()), ["Plan", "Roof"]);
    run(&mut app, "VIEWTEMPLATE DELETE Roof");
    let _ = app.update(Message::Noop);
    assert_eq!(names(state(&app).templates()), ["Plan"], "nothing typed");
}

#[test]
fn opening_again_keeps_the_edits_and_closing_drops_them() {
    let (mut app, _) = opened();
    send(&mut app, Msg::Name("Roof".into()));
    run(&mut app, "VIEWTEMPLATE");
    assert_eq!(names(state(&app).templates()), ["Roof"]);
    app.active_modal = Some(ModalKind::ViewTemplates);
    app.close_active_modal();
    assert!(app.dialogs.view_templates.is_none());
    assert_eq!(names(&stored(&app)), ["Plan"]);
    run(&mut app, "VIEWTEMPLATE");
    assert_eq!(names(state(&app).templates()), ["Plan"]);
}

#[test]
fn the_arrow_keys_step_through_the_templates_after_a_click() {
    let (mut app, _) = opened();
    send(&mut app, Msg::New);
    let step = |app: &mut OpenCADStudio, key| {
        let _ = app.view_templates_list_step(key);
        state(app).selected()
    };
    assert_eq!(step(&mut app, ArrowKey::Up), Some(1), "no click yet");
    send(&mut app, Msg::Select(1));
    assert_eq!(step(&mut app, ArrowKey::Up), Some(0));
    assert_eq!(step(&mut app, ArrowKey::Up), Some(0));
    assert_eq!(step(&mut app, ArrowKey::Down), Some(1));
    send(&mut app, Msg::Name("Roof".into()));
    assert_eq!(step(&mut app, ArrowKey::Up), Some(1), "typing");
}

/// The window builds in each of its states, and with many rules and layers.
#[test]
fn the_window_draws() {
    let (mut app, _) = opened();
    let draw = |app: &OpenCADStudio| {
        assert!(app
            .modal_content_for(ModalKind::ViewTemplates, iced::Vector::ZERO)
            .is_some())
    };
    draw(&app);
    send(&mut app, Msg::New);
    draw(&app);
    send(&mut app, Msg::AddRule);
    for action in [Action::Show, Action::Override] {
        send(&mut app, Msg::Action(action));
        draw(&app);
    }
    for message in [
        Msg::SetColor(true),
        Msg::ColorToggle,
        Msg::SetLinetype(true),
        Msg::SetLineweight(true),
        Msg::SetTransparency(true),
    ] {
        send(&mut app, message);
    }
    draw(&app);
    send(&mut app, Msg::Delete);
    send(&mut app, Msg::Delete);
    draw(&app);
}
