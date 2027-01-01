use crate::app::OpenCADStudio;
use crate::command::StepInput;
use document::entities::Line;
use document::types::Vector3;

fn draw_on(app: &mut OpenCADStudio, layer: &str, x: f64) -> document::Handle {
    let mut line = Line::from_points(
        Vector3::new(x, 0.0, 0.0),
        Vector3::new(x, 10.0, 0.0),
    );
    line.common.layer = layer.to_string();
    app.tabs[app.active_tab]
        .scene
        .add_entity(document::EntityType::Line(line))
}

fn layer(app: &OpenCADStudio, name: &str) -> document::tables::Layer {
    app.tabs[app.active_tab]
        .scene
        .session.document
        .layers
        .get(name)
        .cloned()
        .expect("the layer exists")
}

#[test]
fn layoff_instant_closes_each_layer_and_keeps_picking() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("-LAYER NEW WALLS");
    let _ = app.run_command_line("-LAYER NEW DIMS");
    let walls = draw_on(&mut app, "WALLS", 0.0);
    let dims = draw_on(&mut app, "DIMS", 5.0);
    let i = app.active_tab;

    let _ = app.run_command_line("LAYOFF");
    assert!(!app.prefs.layoff_instant);
    let _ = app.feed_command(StepInput::Text("MODE".to_string()));
    let _ = app.feed_command(StepInput::Text("INSTANT".to_string()));
    assert!(app.prefs.layoff_instant);
    assert!(app.tabs[i].active_cmd.as_ref().unwrap().needs_entity_pick());

    let _ = app.feed_command(StepInput::EntityPick(walls, glam::DVec3::ZERO));
    assert!(layer(&app, "WALLS").flags.off);
    assert!(!layer(&app, "DIMS").flags.off);
    let _ = app.feed_command(StepInput::EntityPick(walls, glam::DVec3::ZERO));
    let _ = app.feed_command(StepInput::EntityPick(dims, glam::DVec3::ZERO));
    assert!(layer(&app, "DIMS").flags.off);
    assert!(app.tabs[i].active_cmd.is_some());

    let _ = app.feed_command(StepInput::Text("U".to_string()));
    assert!(layer(&app, "WALLS").flags.off);
    assert!(!layer(&app, "DIMS").flags.off);
    let _ = app.feed_command(StepInput::EntityPick(dims, glam::DVec3::ZERO));
    assert!(layer(&app, "DIMS").flags.off);
    let _ = app.feed_command(StepInput::Enter);
    assert!(app.tabs[i].active_cmd.is_none());

    let _ = app.run_command_line("LAYOFF");
    assert!(app.tabs[i].active_cmd.as_ref().unwrap().needs_entity_pick());
    let _ = app.feed_command(StepInput::Text("MODE".to_string()));
    let _ = app.feed_command(StepInput::Text("BATCH".to_string()));
    assert!(!app.prefs.layoff_instant);
    assert!(app.tabs[i].active_cmd.as_ref().unwrap().selection_gathering().is_some());
    let _ = app.feed_command(StepInput::Escape);
    let _ = app.run_command_line("-LAYER ON WALLS");
    let _ = app.run_command_line("-LAYER ON DIMS");
    let _ = app.run_command_line("LAYOFF");
    let _ = app.feed_command(StepInput::SelectionComplete(vec![walls, dims]));
    assert!(!layer(&app, "WALLS").flags.off);
    assert!(!layer(&app, "DIMS").flags.off);
    let _ = app.feed_command(StepInput::Enter);
    assert!(layer(&app, "WALLS").flags.off);
    assert!(layer(&app, "DIMS").flags.off);
}

/// The M the Mode button marks opens the mode question at both pick
/// prompts, typed on the command line or fed as a token.
#[test]
fn layoff_m_opens_the_mode_question() {
    use crate::ui::command_line::CommandLineMsg;
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    for instant in [false, true] {
        app.prefs.layoff_instant = instant;
        for word in ["M", "m", "_M", "MODE"] {
            for typed in [true, false] {
                let _ = app.run_command_line("LAYOFF");
                if typed {
                    app.command_line.input = word.to_string();
                    let _ =
                        app.update(crate::app::Message::CommandLine(CommandLineMsg::Submit));
                } else {
                    let _ = app.feed_active_cmd(word);
                }
                assert_eq!(
                    app.tabs[i].active_cmd.as_ref().map(|c| c.name()),
                    Some("LAYOFF MODE"),
                    "{word}, instant {instant}, typed {typed}"
                );
                let _ = app.feed_command(StepInput::Escape);
            }
        }
    }
}

/// With the listing drawn as buttons the prompt still asks a question and
/// names the current mode, which Enter keeps.
#[test]
fn layoff_mode_prompt_asks_and_names_the_current_mode() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    for (instant, shown) in [
        (false, "LAYOFF Choose when layers turn off, or a setting <Batch>:"),
        (true, "LAYOFF Choose when layers turn off, or a setting <Instant>:"),
    ] {
        app.prefs.layoff_instant = instant;
        let _ = app.run_command_line("LAYOFF");
        let _ = app.feed_command(StepInput::Text("MODE".to_string()));
        let command = app.tabs[i].active_cmd.as_ref().unwrap();
        assert_eq!(
            crate::ui::command_line::strip_option_listing(
                &command.prompt(),
                &command.options()
            ),
            shown
        );
        let _ = app.feed_command(StepInput::Enter);
        assert_eq!(app.prefs.layoff_instant, instant);
        let _ = app.feed_command(StepInput::Escape);
    }
}

/// LAYOFF and LAYFRZ pick the layers of the selection. The current layer
/// cannot be frozen, as `-LAYER FREEZE` refuses it; it can be turned off,
/// as `-LAYER OFF` and the layer manager allow, with a warning.
#[test]
fn layer_tools_freeze_spares_the_current_layer_off_does_not() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("-LAYER NEW WALLS");
    let _ = app.run_command_line("-LAYER NEW DIMS");
    let _ = app.run_command_line("-LAYER SET WALLS");
    let current = draw_on(&mut app, "WALLS", 0.0);
    let other = draw_on(&mut app, "DIMS", 5.0);
    let i = app.active_tab;

    app.tabs[i].scene.select_entities(&[current, other]);
    let _ = app.run_command_line("LAYFRZ");
    assert!(
        !layer(&app, "WALLS").flags.frozen,
        "the current layer must stay thawed"
    );
    assert!(
        layer(&app, "DIMS").flags.frozen,
        "the picked layer still freezes"
    );

    let _ = app.run_command_line("-LAYER THAW DIMS");
    app.tabs[i].scene.select_entities(&[current, other]);
    let _ = app.run_command_line("LAYOFF");
    assert!(
        layer(&app, "WALLS").flags.off,
        "the current layer turns off too"
    );
    assert!(layer(&app, "DIMS").flags.off, "the picked layer still turns off");

    // The one-at-a-time pick path turns it off the same way.
    let _ = app.run_command_line("-LAYER ON WALLS");
    app.set_layer_on_from_command(i, "WALLS", false);
    assert!(
        layer(&app, "WALLS").flags.off,
        "a pick on the current layer turns it off"
    );
}
