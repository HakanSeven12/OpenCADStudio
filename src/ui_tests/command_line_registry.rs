use crate::ui::CommandLine;
use rustc_hash::FxHashMap;
/// A frame that lists the matches and completes inline.
const SUGGESTING: crate::ui::command_line::CommandLineState =
    crate::ui::command_line::CommandLineState {
        max_prompt_lines: None,
        show_autocomplete: true,
        show_inline_completion: true,
        dyn_capturing: false,
        control_enabled: false,
        control_busy: false,
        pick_pending: false,
        graph_open: false,
        history_below: false,
    };

#[test]
fn preselected_top_suggestion_is_returned_without_navigation() {
    // The popup highlights the first match before any arrow-key navigation
    // (`unwrap_or(0)` in `view`); Enter must run that same entry. Typing
    // `LTS` with no alias table highlights `LTSCALE`, so the pre-selection
    // must be `LTSCALE` — not `None` (which would fall through to alias /
    // closest-match resolution and could run a different command).
    let mut line = CommandLine::new().with_command_names(crate::app::commands::command_names());
    line.clear_history();
    line.command_aliases = FxHashMap::default();
    line.input = "LTS".to_string();
    line.autocomplete_cursor = None;
    let matches = line.autocomplete_matches();
    assert_eq!(
        matches.first().map(String::as_str),
        Some("LTSCALE"),
        "got {matches:?}"
    );
    assert_eq!(
        line.selected_suggestion().as_deref(),
        Some("LTSCALE"),
        "Enter must run the highlighted pre-selection"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn long_suggestion_descriptions_wrap_inside_the_command_bar() {
    use iced::widget::{container, text_editor};
    use iced_test::simulator::Simulator;

    let mut line = CommandLine::new().with_command_names(crate::app::commands::command_names());
    line.clear_history();
    line.command_aliases.clear();
    let history = text_editor::Content::new();

    for (command, width, must_wrap) in [
        ("IMPORT", 340.0, true),
        ("IMPORT", 720.0, false),
        ("PASTESPEC", 720.0, true),
    ] {
        line.input = command.into();
        let summary = crate::command::command_summary(command).unwrap();
        let view = container(
            line.view(&history, &[], 600.0, SUGGESTING),
        )
        .width(width);
        let mut ui = Simulator::with_size(iced::Settings::default(), (900.0, 300.0), view);
        let name_bounds = ui.find(command).expect("the command name").bounds();
        let text_bounds = ui.find(summary).expect("the command description").bounds();
        let wraps = text_bounds.height > name_bounds.height * 1.5;
        assert!(!must_wrap || wraps, "{command} should wrap at {width}px");
        if command == "IMPORT" {
            let following = ui.find("IMPORTOBJ").expect("the next suggestion").bounds();
            assert!(following.y >= text_bounds.y + text_bounds.height);
        }
        let folder = tempfile::tempdir().unwrap();
        ui.snapshot(&iced::Theme::Dark)
            .unwrap()
            .matches_image(folder.path().join("autocomplete.png"))
            .unwrap();
        let png = std::fs::read_dir(folder.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let pixels = image::open(png).unwrap().to_rgba8();
        let scale = pixels.width() as f32 / 900.0;
        let outside = (width * scale).ceil() as u32 + 2;
        let top = (text_bounds.y * scale).floor() as u32;
        let bottom = ((text_bounds.y + text_bounds.height) * scale).ceil() as u32;
        for y in top..bottom {
            let background = pixels.get_pixel(pixels.width() - 1, y);
            assert!(
                (outside..pixels.width()).all(|x| pixels.get_pixel(x, y) == background),
                "{command} description painted past the {width}px command bar"
            );
        }
        if wraps {
            let text_left = (text_bounds.x * scale).ceil() as u32;
            let text_right = ((text_bounds.x + text_bounds.width) * scale).floor() as u32;
            let last_line = bottom - (name_bounds.height * scale).round() as u32;
            assert!(
                (last_line..bottom).any(|y| {
                    let background = pixels.get_pixel(text_left - 3, y);
                    (text_left..text_right).any(|x| pixels.get_pixel(x, y) != background)
                }),
                "{command} did not draw its last line"
            );
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn inline_completion_and_collapsible_groups_render_in_command_bar() {
    use iced::widget::{container, text_editor};
    use iced_test::simulator::Simulator;

    let mut line = CommandLine::new().with_command_names(crate::app::commands::command_names());
    line.clear_history();
    line.command_aliases.clear();
    line.input = "ha".to_string();
    let history = text_editor::Content::new();

    {
        let view = container(
            line.view(&history, &[], 600.0, SUGGESTING),
        )
        .width(720.0);
        let mut ui = Simulator::with_size(iced::Settings::default(), (900.0, 300.0), view);
        ui.find("TCH").expect("inline completion suffix");
        ui.find("HATCH").expect("top matching command");
        assert!(
            ui.find("HALOGAP").is_err(),
            "system variables should start collapsed when commands match"
        );
    }

    line.toggle_suggestion_group(crate::ui::command_line::SuggestionGroup::SystemVariable, false);
    let view = container(
        line.view(&history, &[], 600.0, SUGGESTING),
    )
    .width(720.0);
    let mut ui = Simulator::with_size(iced::Settings::default(), (900.0, 300.0), view);
    ui.find("HALOGAP")
        .expect("system variable appears once group is expanded");
}
