use super::{
    format_error, history_highlight_format, mcp_status, ranked_matches, CommandLine, EntryKind,
    ERROR_PREFIX, INFO_PREFIX,
};
use crate::t;
use rustc_hash::FxHashMap;

/// Built-in names for the autocomplete tests; the application's own list
/// is not in this crate.
const BUILT_IN: &[&str] = &["AREA", "L", "LINE", "LINETYPE", "LTSCALE"];

fn aliases(pairs: &[(&str, &str)]) -> FxHashMap<String, String> {
    pairs
        .iter()
        .map(|(a, c)| (a.to_string(), c.to_string()))
        .collect()
}


/// A new line leaves the overlay when its fade time is up: the host is
/// told how long that is, not asked for every frame until then.
#[test]
fn the_next_history_expiry_is_when_the_newest_line_fades() {
    let mut cl = CommandLine::new();
    cl.set_commandline_fade_ms(3000);
    cl.push_info("opened");
    let left = cl.next_history_expiry().expect("the line fades");
    assert!(left <= std::time::Duration::from_millis(3000), "{left:?}");
    assert!(left > std::time::Duration::from_millis(2500), "{left:?}");
}

/// Lines that never fade, or that have faded, leave nothing to wait for.
#[test]
fn no_history_expiry_without_a_fade_or_after_it() {
    let mut cl = CommandLine::new();
    cl.set_commandline_fade_ms(0);
    cl.push_info("kept");
    assert_eq!(cl.next_history_expiry(), None, "COMMANDLINEFADETIME 0 keeps the lines");
    cl.set_commandline_fade_ms(1);
    std::thread::sleep(std::time::Duration::from_millis(5));
    assert_eq!(cl.next_history_expiry(), None, "the line has faded");
    assert!(!cl.has_expiring_history());
}

/// The right-click menu collapses the notification lines at once (#334):
/// they no longer take room above the command line; later lines show.
#[test]
fn collapsing_hides_the_notification_lines_now() {
    let mut cl = CommandLine::new();
    cl.set_commandline_fade_ms(5000);
    cl.push_info("first");
    cl.push_info("second");
    assert!(cl.overlay_lines_height() > 0.0, "the lines show");
    cl.collapse_overlay_lines();
    assert_eq!(cl.overlay_lines_height(), 0.0, "collapsed at once");
    std::thread::sleep(std::time::Duration::from_millis(2));
    cl.push_info("third");
    assert_eq!(cl.overlay_lines_height(), 18.0, "a new line shows");
}
/// COMMANDLINEFADETIME 0 keeps the last lines for good: the right-click
/// menu leaves them, and new ones push the oldest out (#5808).
#[test]
fn lines_that_never_fade_stay_through_a_menu() {
    let mut cl = CommandLine::new();
    cl.set_cliprompt_lines(3);
    cl.set_commandline_fade_ms(0);
    assert!(cl.keeps_lines());
    for line in ["first", "second", "third", "fourth"] {
        cl.push_info(line);
    }
    cl.collapse_overlay_lines();
    assert_eq!(cl.overlay_lines_height(), 3.0 * 18.0);
    cl.set_cliprompt_lines(0);
    assert!(!cl.keeps_lines());
}
#[test]
fn a_warning_is_shown_without_counting_as_a_failed_command() {
    let mut line = CommandLine::new();
    let revision = line.error_revision;
    line.push_warning("GPU unavailable");
    let last = line.history.last().expect("warning must be appended");
    assert_eq!(last.kind, super::EntryKind::Warning);
    assert!(last.text.ends_with("GPU unavailable"), "{}", last.text);
    assert_eq!(line.error_revision, revision);
    assert!(line.last_error.is_none());
}

#[test]
fn keys_typed_faster_than_a_frame_are_not_dropped() {
    // A macro keyboard types "LAYISO": "L" and "A" reach the model through
    // key events, but the field still shows the empty text of the last
    // frame and publishes "Y" from it, then "YI" from its own copy.
    let mut line = CommandLine::new();
    line.rendered_input.replace(Some(String::new()));
    line.input = "LA".to_string();
    let (merged, changed) = line.merge_stale_input("Y".to_string());
    assert_eq!(merged, "LAY");
    assert!(changed);
    line.input = merged;
    let (merged, changed) = line.merge_stale_input("YI".to_string());
    assert_eq!(merged, "LAYI");
    assert!(changed);

    // Typed slowly the field has rendered the model first: nothing to merge.
    let mut line = CommandLine::new();
    line.input = "LA".to_string();
    line.rendered_input.replace(Some("LA".to_string()));
    let (merged, changed) = line.merge_stale_input("LAY".to_string());
    assert_eq!(merged, "LAY");
    assert!(!changed);
    let (merged, changed) = line.merge_stale_input("L".to_string());
    assert_eq!(merged, "L");
    assert!(!changed);

    // Input fed with no frame drawn (scripts, tests) is taken as is.
    let mut line = CommandLine::new();
    let (merged, changed) = line.merge_stale_input("12,0".to_string());
    assert_eq!((merged.as_str(), changed), ("12,0", false));
    line.input.clear();
    let (merged, changed) = line.merge_stale_input("12,10".to_string());
    assert_eq!((merged.as_str(), changed), ("12,10", false));
}

#[test]
fn mcp_status_distinguishes_off_ready_and_busy() {
    assert_eq!(mcp_status(false, false, false).0, "MCP control is off");
    assert_eq!(mcp_status(true, false, false).0, "MCP control is ready");
    assert_eq!(mcp_status(true, true, false).0, "MCP is handling a request");
    // A parked pick outranks the plain busy state: the person must act.
    assert_eq!(
        mcp_status(true, true, true).0,
        "MCP is waiting for you to pick — Enter confirms, Esc cancels"
    );
}

#[test]
fn dynamic_plugin_commands_surface_in_autocomplete() {
    let none = FxHashMap::default();
    // No built-in command contains the plugin prefix, so an empty pool
    // yields nothing — reproducing the #272 bug's blind autocomplete.
    assert!(ranked_matches("LS_", BUILT_IN, &[], &none).is_empty());
    // A loaded plugin's commands become typeable, case-insensitively, and
    // the prefix substring surfaces every one of them.
    let pool = vec!["LS_LABEL".to_string(), "ls_autolabel".to_string()];
    let m = ranked_matches("LS_", BUILT_IN, &pool, &none);
    assert!(m.contains(&"LS_LABEL".to_string()), "got {m:?}");
    assert!(m.contains(&"LS_AUTOLABEL".to_string()), "got {m:?}");
}

#[test]
fn commands_rank_before_variables_and_by_use() {
    let none = FxHashMap::default();
    let names = &["HALOGAP", "HATCH", "HATCHEDIT", "CHAMFER"];
    // A command before a system variable, a prefix before a substring.
    let m = ranked_matches("HA", names, &[], &none);
    assert_eq!(m, ["HATCH", "HATCHEDIT", "HALOGAP", "CHAMFER"]);
    // The command run most often comes first among the commands.
    let used = ["HATCHEDIT".to_string(), "hatchedit".to_string(), "HATCH".to_string()];
    let m = super::ranked_matches_used("HA", names, &[], &none, &used);
    assert_eq!(m, ["HATCHEDIT", "HATCH", "HALOGAP", "CHAMFER"]);
}

#[test]
fn lisp_commands_are_told_apart_from_built_in_ones() {
    let mut line = CommandLine::new();
    line.registered_commands.push("CS".to_string());
    assert!(line.is_lisp_command("CS"));
    assert!(line.is_lisp_command("cs"));
    assert!(!line.is_lisp_command("LINE"));
    assert!(!line.is_lisp_command("C"));
    // The badge is an SVG the icon renderer can draw.
    assert!(super::LISP_COMMAND_ICON.starts_with(b"<svg"));
}

#[test]
fn builtin_commands_still_match_with_an_empty_pool() {
    let m = ranked_matches("LINE", BUILT_IN, &[], &FxHashMap::default());
    assert!(m.iter().any(|c| c == "LINE"), "got {m:?}");
}

#[test]
fn submit_uppercases_only_the_command_verb() {
    let mut line = CommandLine::new();
    line.input = "open /home/u/My.dwg --PluginArg".to_string();
    assert_eq!(
        line.submit().as_deref(),
        Some("OPEN /home/u/My.dwg --PluginArg")
    );
}

#[test]
fn submit_preserves_lisp_expression_verbatim_even_without_whitespace() {
    let mut line = CommandLine::new();
    line.input = r#"(princ"HelloWorld")"# .to_string();
    assert_eq!(line.submit().as_deref(), Some(r#"(princ"HelloWorld")"#));

    line.input = r#"  (princ "Mixed Case")  "#.to_string();
    assert_eq!(line.submit().as_deref(), Some(r#"(princ "Mixed Case")"#));
}

#[test]
fn ranked_matches_skips_lisp_and_literal_prefixes() {
    let pool = vec!["(FUNC)".to_string(), ">CMD".to_string(), "LINE".to_string()];
    let none = FxHashMap::default();
    assert!(ranked_matches("(", &[], &pool, &none).is_empty());
    assert!(ranked_matches("(FUNC", &[], &pool, &none).is_empty());
    assert!(ranked_matches(">", &[], &pool, &none).is_empty());
    assert!(ranked_matches(">CMD", &[], &pool, &none).is_empty());
}

#[test]
fn allows_literal_spaces_handles_leading_whitespace_before_paren() {
    let mut line = CommandLine::new();
    assert!(!line.allows_literal_spaces());
    line.input = "  (+ 1 2".to_string();
    assert!(line.allows_literal_spaces());
    line.input = "LINE".to_string();
    assert!(!line.allows_literal_spaces());
}

#[test]
fn aliases_are_hidden_but_their_command_survives() {
    // The alias `L` is dropped from suggestions while `LINE` (its target)
    // still appears. (#288)
    let a = aliases(&[("L", "LINE")]);
    let m = ranked_matches("L", BUILT_IN, &[], &a);
    assert!(
        !m.iter().any(|c| c == "L"),
        "alias L should be hidden: {m:?}"
    );
    assert!(m.iter().any(|c| c == "LINE"), "LINE should remain: {m:?}");
}

#[test]
fn exact_alias_forces_its_target_to_the_top() {
    // Typing a full alias highlights the command Enter will run, even when
    // the target shares no substring with the alias (`AA` → `AREA`). (#288)
    let a = aliases(&[("AA", "AREA"), ("L", "LINE")]);
    let m = ranked_matches("AA", BUILT_IN, &[], &a);
    assert_eq!(m.first().map(String::as_str), Some("AREA"), "got {m:?}");
    let m = ranked_matches("L", BUILT_IN, &[], &a);
    assert_eq!(m.first().map(String::as_str), Some("LINE"), "got {m:?}");
}

#[test]
fn preselected_alias_target_is_returned_without_navigation() {
    // With the `LT` → `LINETYPE` alias, the forced top entry is `LINETYPE`
    // and Enter must run it without requiring arrow-key navigation.
    let mut line = CommandLine::new();
    line.clear_history();
    line.command_aliases = aliases(&[("LT", "LINETYPE"), ("LTS", "LTSCALE")]);
    line.input = "LT".to_string();
    line.autocomplete_cursor = None;
    assert_eq!(
        line.selected_suggestion().as_deref(),
        Some("LINETYPE"),
        "got {:?}",
        line.autocomplete_matches()
    );
}

#[test]
fn arrows_write_the_highlighted_command_into_the_input() {
    let mut line = CommandLine::new().with_command_names(&["LINE", "LINETYPE", "LIST"]);
    line.clear_history();
    line.input = "LIN".to_string();
    let list = line.autocomplete_matches();
    assert!(list.len() > 1, "got {list:?}");
    assert!(line.autocomplete_next());
    assert_eq!(line.input, list[1]);
    assert_eq!(line.autocomplete_matches(), list, "the list stays the typed one");
    assert_eq!(line.selected_suggestion().as_deref(), Some(list[1].as_str()));
    assert!(line.autocomplete_prev());
    assert_eq!(line.input, list[0]);
}

#[test]
fn no_preselection_without_matches_or_input() {
    let mut line = CommandLine::new();
    line.clear_history();
    line.input = String::new();
    line.autocomplete_cursor = None;
    assert_eq!(line.selected_suggestion(), None);
    line.input = "ZZZ_NO_SUCH_COMMAND".to_string();
    assert_eq!(line.selected_suggestion(), None);
}

#[test]
fn history_markers_and_copy_text_are_clean() {
    let mut line = CommandLine::new();
    line.clear_history();
    let command = "LINE";
    let info = "Object selected.";
    let error = "Unable to save: file is in use.";
    let output = "12.5, 7.0\nraw output";

    line.push_command(command);
    line.push_info(info);
    line.push_error(error);
    line.push_output(output);

    let expected = [
        format!("❯ {} {command}", t!("Command:")),
        format!("{INFO_PREFIX}{info}"),
        format!("{ERROR_PREFIX}{}: {error}", t!("Invalid").to_uppercase()),
        output.to_string(),
    ];
    let actual = line
        .history
        .iter()
        .map(|entry| entry.text.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        actual,
        expected.iter().map(String::as_str).collect::<Vec<_>>()
    );
    assert_eq!(
        line.history
            .iter()
            .map(|entry| entry.kind.clone())
            .collect::<Vec<_>>(),
        vec![
            EntryKind::Command,
            EntryKind::Info,
            EntryKind::Error,
            EntryKind::Output,
        ]
    );

    let plain = line.history_plain_text();
    assert!(!plain.contains('*'));
    assert_eq!(plain, expected.join("\n"));
    assert_eq!(line.history[3].text.as_bytes(), output.as_bytes());
}

#[test]
fn error_and_warning_history_use_bold_highlight_format() {
    let theme = iced::Theme::Light;
    let bold = iced::Font::DEFAULT.weight(iced::font::Weight::Bold);
    for kind in [EntryKind::Error, EntryKind::Warning] {
        assert_eq!(history_highlight_format(&(kind, iced::Font::DEFAULT), &theme).font, Some(bold));
    }
    assert_eq!(
        history_highlight_format(&(EntryKind::Warning, iced::Font::DEFAULT), &theme).color,
        Some(theme.palette().warning.base.color)
    );
    for kind in [EntryKind::Command, EntryKind::Info, EntryKind::Output] {
        assert_eq!(history_highlight_format(&(kind, iced::Font::DEFAULT), &theme).font, None);
    }
}

#[test]
fn issue_498_repeated_save_error_is_not_duplicated() {
    let mut line = CommandLine::new();
    let initial_len = line.history.len();
    let message = t!("Unable to save: file is in use.");
    let expected_error = format_error(message.as_ref());
    line.push_error_once(message.as_ref());
    line.push_error_once(message.as_ref());
    assert_eq!(line.history.len(), initial_len + 1);
    assert_eq!(
        line.history.last().map(|entry| entry.text.as_str()),
        Some(expected_error.as_str())
    );
    assert!(!line.history_plain_text().contains('*'));
}

#[test]
fn command_recall_walks_both_directions_and_restores_the_draft() {
    let mut line = CommandLine::new();
    for command in ["LINE", "LINE", "CIRCLE"] {
        line.record_recent(command);
    }
    line.input = "PARTIAL".to_string();

    line.history_prev();
    assert_eq!(line.input, "CIRCLE");
    line.history_prev();
    assert_eq!(line.input, "LINE");
    line.history_prev();
    assert_eq!(line.input, "LINE");
    line.history_next();
    assert_eq!(line.input, "CIRCLE");
    line.history_next();
    assert_eq!(line.input, "PARTIAL");
    assert_eq!(
        line.cmd_recall,
        vec!["LINE".to_string(), "CIRCLE".to_string()]
    );
}

#[test]
fn recalled_command_can_be_edited_before_submit() {
    let mut line = CommandLine::new();
    line.record_recent("MOVE");
    line.history_prev();
    line.input.push_str(" 0,0 10,0");
    let submitted = line.submit().expect("edited command");
    assert_eq!(submitted, "MOVE 0,0 10,0");
    line.record_recent(&submitted);
    assert_eq!(
        line.cmd_recall.last().map(String::as_str),
        Some("MOVE 0,0 10,0")
    );
}

#[test]
fn commandline_fade_zero_never_fades() {
    let mut line = CommandLine::new();
    line.push_info("transient");
    assert!(line.has_visible_history());
    assert!(line.has_expiring_history());
    line.set_commandline_fade_ms(0);
    // At 0, entries never fade so history stays visible, but no timer tick is needed.
    assert!(line.has_visible_history());
    assert_eq!(line.visible_history_count(), 3);
    assert!(!line.has_expiring_history());
    // Pinned step prompt still shows at 0.
    line.set_step_prompt(Some("Specify point:".to_string()));
    assert!(line.has_visible_history());
    assert!(!line.has_expiring_history());
}

#[test]
fn set_step_prompt_reuses_push_info_entry() {
    let mut line = CommandLine::new();
    let initial_len = line.history.len();
    line.push_info("Specify first point:");
    assert_eq!(line.history.len(), initial_len + 1);
    line.set_step_prompt(Some("Specify first point:".to_string()));
    assert_eq!(
        line.history.len(),
        initial_len + 1,
        "prompt must reuse push_info entry without duplicating"
    );
    let last = line.history.last().unwrap();
    assert!(last.pinned);
    assert_eq!(last.text, "ⓘ Specify first point:");
}

fn names(found: &[super::ContentMatch]) -> Vec<(super::ContentKind, &str)> {
    found
        .iter()
        .map(|item| (item.kind, item.name.as_str()))
        .collect()
}

#[test]
fn drawing_names_that_start_with_the_text_rank_first_then_by_kind() {
    use super::ContentKind::{Block, HatchPattern, Layer, View};
    let found = super::ranked_content(
        "door",
        [
            (View, "Front door", None),
            (Block, "DOOR-36", None),
            (Layer, "A-DOOR", None),
            (Layer, "Doors", None),
            (HatchPattern, "ANSI31", None),
        ],
    );
    assert_eq!(
        names(&found),
        [
            (Layer, "Doors"),
            (Block, "DOOR-36"),
            (Layer, "A-DOOR"),
            (View, "Front door"),
        ]
    );
}

#[test]
fn at_most_four_drawing_names_and_none_for_lisp_or_no_text() {
    use super::ContentKind::Layer;
    let many = ["A1", "A2", "A3", "A4", "A5"].map(|name| (Layer, name, None));
    assert_eq!(super::ranked_content("a", many).len(), 4);
    assert!(super::ranked_content("(a", many).is_empty());
    assert!(super::ranked_content("  ", many).is_empty());
}

fn line_with_content(input: &str) -> CommandLine {
    let mut line = CommandLine::new().with_command_names(BUILT_IN);
    line.clear_history();
    line.command_aliases = FxHashMap::default();
    line.input = input.to_string();
    let found =
        super::ranked_content(input, [(super::ContentKind::Layer, "LTGRAY walls", None)]);
    line.set_content_matches(input, found);
    line
}

#[test]
fn the_highlight_moves_from_the_commands_onto_the_drawing_names() {
    // `LTGRAY` is no command, so the Layers group auto-expands and its
    // item is pre-selected: Enter takes it.
    let line = line_with_content("LTGRAY");
    assert_eq!(line.selected_suggestion(), None);
    assert_eq!(
        line.selected_content().map(|item| item.name),
        Some("LTGRAY walls".to_string())
    );

    // `LT` matches commands: the first command keeps the highlight, and
    // the arrow keys reach the collapsed Layers header after the last
    // command, expand it to reach the layer, and wrap back to row 0.
    let mut line = line_with_content("LT");
    let commands = line.autocomplete_matches().len();
    assert!(commands > 0);
    assert!(line.selected_content().is_none());
    assert!(line.selected_suggestion().is_some());
    for _ in 0..commands {
        line.autocomplete_next();
    }
    assert_eq!(
        line.selected_group_header(),
        Some(super::SuggestionGroup::Layer)
    );
    line.toggle_suggestion_group(super::SuggestionGroup::Layer, true);
    assert_eq!(line.selected_suggestion(), None);
    assert!(line.selected_content().is_some());
    line.autocomplete_next();
    assert_eq!(line.autocomplete_cursor, Some(0));
    line.autocomplete_prev();
    assert!(line.selected_content().is_some());
}

#[test]
fn inline_completion_handles_prefixes_aliases_variables_and_content() {
    let mut line = CommandLine::new().with_command_names(&["AREA", "HATCH", "HATCHEDIT", "HALOGAP", "LIST"]);
    line.clear_history();
    line.command_aliases = aliases(&[("AA", "AREA"), ("H", "HATCH"), ("LI", "LIST")]);

    // Prefix match completes the tail.
    line.input = "ha".to_string();
    assert_eq!(line.inline_completion().as_deref(), Some("TCH"));

    // Prefix alias completes its target.
    line.input = "h".to_string();
    assert_eq!(line.inline_completion().as_deref(), Some("ATCH"));
    line.input = "li".to_string();
    assert_eq!(line.inline_completion().as_deref(), Some("ST"));

    // Non-prefix exact alias shows `(TARGET)`.
    line.input = "aa".to_string();
    assert_eq!(line.inline_completion().as_deref(), Some(" (AREA)"));

    // Exact match needs no inline suffix.
    line.input = "HATCH".to_string();
    assert_eq!(line.inline_completion(), None);

    // System-variable-only prefix auto-expands and completes inline.
    line.input = "halog".to_string();
    assert_eq!(line.inline_completion().as_deref(), Some("AP"));

    // Content-only prefix auto-expands and completes inline.
    line.input = "ansi".to_string();
    line.set_content_matches(
        "ansi",
        vec![super::ContentMatch {
            kind: super::ContentKind::HatchPattern,
            name: "ANSI31".to_string(),
            color: None,
        }],
    );
    assert_eq!(line.inline_completion().as_deref(), Some("31"));

    // Mid-string match does not fabricate a prefix suffix.
    line.content_matches.clear();
    line.input = "EDIT".to_string();
    assert_eq!(line.inline_completion(), None);

    // AUTOCOMPLETEMODE off disables inline completion.
    line.input = "ha".to_string();
    line.set_suggest_commands(false);
    assert_eq!(line.inline_completion(), None);
}

#[test]
fn arrow_navigation_writes_highlighted_item_into_input_without_losing_query() {
    let mut line = CommandLine::new().with_command_names(&["HALOGAP", "HATCH", "HATCHEDIT"]);
    line.clear_history();
    line.command_aliases = FxHashMap::default();
    line.input = "ha".to_string();

    // First Down arrow moves from preselected `HATCH` to `HATCHEDIT` and writes it to `input`.
    assert!(line.autocomplete_next());
    assert_eq!(line.input, "HATCHEDIT");
    assert_eq!(line.active_autocomplete_query(), "ha");
    assert_eq!(line.inline_completion(), None);
    assert_eq!(line.autocomplete_matches(), ["HATCH", "HATCHEDIT"]);

    // Moving onto the collapsed System Variables header restores the typed query `ha`.
    assert!(line.autocomplete_next());
    assert_eq!(
        line.selected_group_header(),
        Some(super::SuggestionGroup::SystemVariable)
    );
    assert_eq!(line.input, "ha");

    // Expanding the header highlights `HALOGAP` and writes it into `input`.
    line.toggle_suggestion_group(super::SuggestionGroup::SystemVariable, true);
    assert_eq!(line.selected_suggestion().as_deref(), Some("HALOGAP"));
    assert_eq!(line.input, "HALOGAP");

    // Up arrow walks back to `HATCHEDIT` (via header) and `HATCH`.
    assert!(line.autocomplete_prev());
    assert_eq!(
        line.selected_group_header(),
        Some(super::SuggestionGroup::SystemVariable)
    );
    assert!(line.autocomplete_prev());
    assert_eq!(line.input, "HATCHEDIT");
    assert!(line.autocomplete_prev());
    assert_eq!(line.input, "HATCH");
}

#[test]
fn system_variables_and_content_are_grouped_and_capped_per_kind() {
    use super::ContentKind::{HatchPattern, VisualStyle};
    use super::SuggestionGroup;

    let mut line = CommandLine::new().with_command_names(&["HALOGAP", "HATCH", "HATCHEDIT"]);
    line.clear_history();
    line.command_aliases = FxHashMap::default();
    line.input = "ha".to_string();
    let content = super::ranked_content(
        "ha",
        [
            (HatchPattern, "HA_PAT1", None),
            (HatchPattern, "HA_PAT2", None),
            (HatchPattern, "HA_PAT3", None),
            (HatchPattern, "HA_PAT4", None),
            (HatchPattern, "HA_PAT5", None),
            (VisualStyle, "Shaded (HA)", None),
        ],
    );
    // 4 HatchPatterns + 1 VisualStyle: per-kind cap keeps VisualStyle visible.
    assert_eq!(content.len(), 5);
    line.set_content_matches("ha", content);

    // Commands are flat; sysvars and content are collapsed while commands match.
    assert_eq!(line.autocomplete_matches(), ["HATCH", "HATCHEDIT"]);
    assert_eq!(line.selected_suggestion().as_deref(), Some("HATCH"));

    // Expanding SystemVariable surfaces HALOGAP in autocomplete_matches.
    line.toggle_suggestion_group(SuggestionGroup::SystemVariable, false);
    assert_eq!(
        line.autocomplete_matches(),
        ["HATCH", "HATCHEDIT", "HALOGAP"]
    );

    // Collapsing it hides HALOGAP again.
    line.toggle_suggestion_group(SuggestionGroup::SystemVariable, false);
    assert_eq!(line.autocomplete_matches(), ["HATCH", "HATCHEDIT"]);

    // Query with no matching commands auto-expands the first non-empty group.
    line.reset_autocomplete();
    line.input = "halog".to_string();
    assert_eq!(line.autocomplete_matches(), ["HALOGAP"]);
    assert_eq!(line.selected_suggestion().as_deref(), Some("HALOGAP"));
}

#[test]
fn kinds_left_out_are_not_in_the_list() {
    use super::{SuggestionGroup, COMMANDS_BIT};
    let mut line = CommandLine::new().with_command_names(&["HALOGAP", "HATCH", "HATCHEDIT"]);
    line.clear_history();
    line.command_aliases = FxHashMap::default();
    line.input = "ha".to_string();
    let layers = super::ranked_content("ha", [(super::ContentKind::Layer, "HALL", None)]);
    line.set_content_matches("ha", layers);
    let headers = |line: &CommandLine| -> Vec<SuggestionGroup> {
        line.popup_rows()
            .iter()
            .filter_map(|row| match row {
                super::PopupRow::GroupHeader { group, .. } => Some(*group),
                _ => None,
            })
            .collect()
    };
    assert_eq!(headers(&line), [SuggestionGroup::SystemVariable, SuggestionGroup::Layer]);

    line.set_hidden_kinds(SuggestionGroup::SystemVariable.bit());
    assert_eq!(headers(&line), [SuggestionGroup::Layer]);
    assert_eq!(line.autocomplete_matches(), ["HATCH", "HATCHEDIT"]);

    // Without the commands Enter takes no other kind of row unasked.
    line.set_hidden_kinds(COMMANDS_BIT);
    assert!(line.autocomplete_matches().is_empty());
    assert_eq!(headers(&line).len(), 2);
    assert!(line.selected_suggestion().is_none() && line.selected_content().is_none());
}

#[test]
fn each_kind_of_drawing_name_has_the_icon_of_its_command() {
    use super::ContentKind::*;
    for kind in [
        Layer,
        Block,
        HatchPattern,
        View,
        TextStyle,
        DimStyle,
        VisualStyle,
    ] {
        assert!(
            crate::ui::command_table::command_icon(kind.icon_command()).is_some(),
            "{kind:?}"
        );
    }
}

#[test]
fn drawing_names_found_for_other_text_are_not_shown() {
    let mut line = line_with_content("LTGRAY");
    line.input = "LTGRAYX".to_string();
    assert!(line.content_rows().is_empty());
    assert!(line.selected_content().is_none());
}
