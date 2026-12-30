use super::*;
use crate::ui::window::shortcuts::ShortcutMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::ClipboardMsg;

// The free-form text prompts (table cell content, TEXT / MTEXT bodies)
// change what Space / Enter / typing mean at the command line. These
// tests pin the routing through `text_entry_mode` so the three key
// routes can't drift apart again.
    use crate::app::{OpenCADStudio, TextEntryMode};
    use crate::modules::annotate::table_cmd::TableCellEditCommand;
    use document::entities::Table;
    use document::types::Vector3;
    use document::{EntityType, Handle};

    /// A test drawing with a 2×2 table and the cell editor active on [0,0],
    /// seeded with `cell_text`.
    fn app_with_cell_command(cell_text: &str) -> (OpenCADStudio, Handle) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let mut table = Table::new(Vector3::new(0.0, 0.0, 0.0), 2, 2);
        table.cell_mut(0, 0).unwrap().set_text(cell_text);
        let handle = app.tabs[0]
            .scene
            .session.document
            .add_entity(EntityType::Table(Box::new(table.clone())))
            .unwrap();
        app.set_active_command(0, Box::new(TableCellEditCommand::new(handle, &table, 0, 0)));
        (app, handle)
    }

    fn cell_text(app: &OpenCADStudio, _handle: Handle) -> String {
        // ReplaceMany commits by erasing the old handle and re-adding the
        // entity under a new one, so look the (single) table up by type.
        app.tabs[0]
            .scene
            .session.document
            .entities()
            .find_map(|e| match e {
                EntityType::Table(table) => Some(table.cell_text(0, 0).unwrap_or("").to_string()),
                _ => None,
            })
            .expect("table entity missing")
    }

    #[test]
    fn cell_editor_switches_to_free_text_mode() {
        let (mut app, _) = app_with_cell_command("");
        assert_eq!(app.text_entry_mode(), TextEntryMode::FreeText);
        assert!(app.is_free_text_active());
        app.tabs[0].active_cmd = None;
        assert_eq!(app.text_entry_mode(), TextEntryMode::Command);
        assert!(!app.is_free_text_active());
    }

    #[test]
    fn pasted_spreadsheet_rows_enter_one_point_each() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("PLINE");
        // A column copied from a spreadsheet, then X/Y in two columns.
        let _ = app.update(Message::CommandInput("1,4\r\n2,6\r\n3,1\r\n".into()));
        let _ = app.update(Message::CommandInput("4\t4\r\n".into()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        let points: Vec<(f64, f64)> = app.tabs[0]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::LwPolyline(p) => Some(
                    p.vertices
                        .iter()
                        .map(|v| (v.location.x, v.location.y))
                        .collect(),
                ),
                _ => None,
            })
            .expect("the pasted rows drew a polyline");
        assert_eq!(points, vec![(1.0, 4.0), (2.0, 6.0), (3.0, 1.0), (4.0, 4.0)]);
    }

    #[test]
    fn cell_edit_typed_space_stays_in_buffer_with_case() {
        let (mut app, handle) = app_with_cell_command("");
        // A typed buffer containing a Space must not auto-submit.
        let _ = app.update(Message::CommandInput("Foo Bar".into()));
        assert_eq!(app.command_line.input, "Foo Bar");
        assert!(app.tabs[0].active_cmd.is_some(), "Space must not submit");
        // The Space key binding inserts a literal space too.
        let _ = app.update(Message::CommandLine(CommandLineMsg::Space));
        assert_eq!(app.command_line.input, "Foo Bar ");
        // Enter finishes the edit and commits the content, case intact.
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert_eq!(cell_text(&app, handle), "Foo Bar");
    }

    #[test]
    fn cell_edit_slash_n_inserts_line_break() {
        let (mut app, handle) = app_with_cell_command("");
        let _ = app.update(Message::CommandInput("Foo/nBar".into()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert_eq!(cell_text(&app, handle), "Foo\\PBar");
    }

    #[test]
    fn cell_edit_unfocused_typing_preserves_case() {
        // The CommandAppendChar route (typing while the command line is not
        // focused) must not uppercase free-form text either.
        let (mut app, handle) = app_with_cell_command("");
        for ch in ["F", "o", "o"] {
            let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(ch.into())));
        }
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert_eq!(cell_text(&app, handle), "Foo");
    }

    #[test]
    fn cell_edit_skips_expression_evaluation() {
        let (mut app, handle) = app_with_cell_command("");
        let _ = app.update(Message::CommandInput("5*2".into()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert_eq!(cell_text(&app, handle), "5*2");
    }

    #[test]
    fn cell_edit_leading_greater_than_is_content() {
        // `>` is only a literal-space hint for command prompts; in free
        // text it is content and must not be stripped on submit.
        let (mut app, handle) = app_with_cell_command("");
        let _ = app.update(Message::CommandInput(">Note".into()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert_eq!(cell_text(&app, handle), ">Note");
    }

    #[test]
    fn cell_edit_empty_enter_ends_edit_without_wiping() {
        let (mut app, handle) = app_with_cell_command("Keep me");
        // Enter moves the editor to the cell below; on the last row it ends.
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert_eq!(cell_text(&app, handle), "Keep me");
        assert!(app.tabs[0].active_cmd.is_some(), "Enter moves down a row");
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert!(
            app.tabs[0].active_cmd.is_none(),
            "Enter on the last row ends the edit"
        );
    }

    #[test]
    fn command_input_preserves_case_and_submits_multi_token_lines() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        // Ordinary command entry now retains its typed case…
        let _ = app.update(Message::CommandInput("lin".into()));
        assert_eq!(app.command_line.input, "lin");
        // …and a pasted multi-token line still submits as a command.
        let _ = app.update(Message::CommandInput("LINE 0,0 10,10".into()));
        assert!(
            app.command_line.input.is_empty(),
            "Space submitted the line"
        );
        assert_eq!(app.text_entry_mode(), TextEntryMode::Command);
    }

    #[test]
    fn typed_command_characters_preserve_case() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("MyPath".into())));
        assert_eq!(app.command_line.input, "MyPath");
    }

    #[test]
    fn literal_command_input_preserves_case() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.update(Message::CommandInput(">Plugin MixedCase".into()));
        assert_eq!(app.command_line.input, ">Plugin MixedCase");
    }

    #[test]
    fn paste_shortcut_leaves_a_focused_field_alone() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.command_line.input = "EXISTING".into();
        app.copied.clipboard = vec![document::EntityType::Line(
            document::entities::Line::default(),
        )];

        // A dialog field pasted natively: no command-line text, no PASTECLIP.
        let _ = app.update(Message::Clipboard(ClipboardMsg::PasteShortcutResolved(
            crate::app::PasteFocus::Field,
        )));
        assert_eq!(app.command_line.input, "EXISTING");
        assert!(app.tabs[0].active_cmd.is_none());
    }

    #[test]
    fn paste_shortcut_over_the_command_line_pastes_copied_objects() {
        use crate::app::PasteFocus;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);

        // Text only: the command line already pasted it natively.
        let _ = app.update(Message::Clipboard(ClipboardMsg::PasteShortcutResolved(PasteFocus::CommandLine)));
        assert!(app.command_line.input.is_empty());
        assert!(app.tabs[0].active_cmd.is_none());

        // Copied objects paste even though the command line holds focus.
        app.copied.clipboard = vec![document::EntityType::Line(
            document::entities::Line::default(),
        )];
        let _ = app.update(Message::Clipboard(ClipboardMsg::PasteShortcutResolved(PasteFocus::CommandLine)));
        assert!(app.tabs[0]
            .active_cmd
            .as_ref()
            .is_some_and(|cmd| cmd.name() == "PASTECLIP"));
    }

    fn paste_text(app: &mut OpenCADStudio, text: &str) {
        let _ = app.update(Message::Clipboard(ClipboardMsg::SystemClipboardPaste(
            crate::app::SystemClipboardText::Text(text.into()),
        )));
    }

    #[test]
    fn a_pasted_command_line_waits_for_enter() {
        for text in [">LINE 0,0 10,10", ">L 0,0 10,10", ">_line 0,0 10,10", ">LINE 0,0 10,10\r\n"] {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);

            // With the drawing in focus the text arrives here: it goes to the
            // command line and nothing runs yet.
            paste_text(&mut app, text);
            assert_eq!(app.command_line.input.trim_end(), text.trim_end());
            assert!(app.tabs[0].active_cmd.is_none(), "{text:?} waits");

            // With the command line in focus it was pasted natively: it stays.
            let task = app.update(Message::Clipboard(ClipboardMsg::PasteShortcutResolved(
                crate::app::PasteFocus::CommandLine,
            )));
            assert_eq!(task.units(), 0, "{text:?} is not read again");
            assert_eq!(app.command_line.input.trim_end(), text.trim_end());

            let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
            assert!(app.command_line.input.is_empty());
            let lines = app.tabs[0]
                .scene
                .session.document
                .entities()
                .filter(|e| matches!(e, EntityType::Line(_)))
                .count();
            assert_eq!(lines, 1, "Enter runs {text:?}");
        }
    }

    #[test]
    fn other_pasted_text_still_goes_into_the_drawing() {
        for text in [
            "LINE",
            ">Note",
            "> LINE 3 of the letter",
            ">",
            ">LINE 0,0 10,10\n>LINE 0,0 20,20",
        ] {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            paste_text(&mut app, text);
            assert!(app.command_line.input.is_empty(), "{text:?}");
            assert!(
                app.tabs[0].active_cmd.as_ref().is_some_and(|cmd| cmd.name() == "PASTESPEC"),
                "{text:?} asks for its place in the drawing"
            );
        }
    }

    #[test]
    fn space_bound_to_finalize_finalizes_in_free_text_mode() {
        // #1710: when the user rebinds SPACE to FINALIZE in the CUI, pressing
        // SPACE must run FINALIZE even while the command line holds focus,
        // instead of falling through to the command line's CommandSpace
        // (space-insert) behavior. FreeText mode distinguishes the two: a
        // COMMANDSPACE would insert a space, while FINALIZE finishes the edit.
        let (mut app, _) = app_with_cell_command("");
        assert_eq!(app.text_entry_mode(), TextEntryMode::FreeText);

        // Bind SPACE to FINALIZE (the CUI assignment from the issue).
        app.shortcut_editor.shortcut_bindings
            .insert("SPACE".to_string(), "FINALIZE".to_string());

        // Pressing SPACE runs FINALIZE, which finishes the edit instead of
        // inserting a space.
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("SPACE".to_string())));
        assert!(
            app.tabs[0].active_cmd.is_none(),
            "SPACE bound to FINALIZE must finalize, not insert a space"
        );
    }

    #[test]
    fn leading_paren_allows_literal_spaces_and_preserves_paren_and_case() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);

        // Focused command-line input starting with `(` keeps spaces instead of auto-submitting.
        let _ = app.update(Message::CommandInput("(+ 1 2".into()));
        assert_eq!(app.command_line.input, "(+ 1 2");
        assert!(app.command_line.allows_literal_spaces());

        // Pressing Space appends `' '` rather than submitting the partial expression.
        let _ = app.update(Message::CommandLine(CommandLineMsg::Space));
        assert_eq!(app.command_line.input, "(+ 1 2 ");

        // Submitting at idle keeps the leading `(` intact (unlike `>` which is stripped).
        let _ = app.update(Message::CommandInput("(+ 1 2)".into()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert!(app.command_line.input.is_empty());
        assert!(
            app.command_line
                .history
                .iter()
                .any(|entry| entry.text.contains("(+ 1 2)")),
            "Leading `(` must be preserved on submit, history: {:?}",
            app.command_line.history.iter().map(|e| &e.text).collect::<Vec<_>>()
        );

        // Unfocused typing starting with `(` keeps literal spaces and preserves case
        // even when a command prompt is active.
        let _ = app.run_command_line("LINE");
        assert!(app.tabs[0].active_cmd.is_some());
        for ch in ["(", "s", "e", "t", "q"] {
            let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(ch.into())));
        }
        let _ = app.update(Message::CommandLine(CommandLineMsg::Space));
        for ch in ["a", " ", "1", ")"] {
            if ch == " " {
                let _ = app.update(Message::CommandLine(CommandLineMsg::Space));
            } else {
                let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(ch.into())));
            }
        }
        assert_eq!(app.command_line.input, "(setq a 1)");
        assert!(app.tabs[0].active_cmd.is_some());
    }

    #[test]
    fn pasted_indented_multiline_lisp_preserves_spaces_tabs_and_case() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);

        // Leading indentation and tab indentation must stay literal spaces (not
        // be turned into X/Y commas or auto-submit), with string case intact.
        let _ = app.update(Message::CommandInput(
            "  (defun c:hi ()\r\n\t(princ \"MixedCase\"))".into(),
        ));
        assert_eq!(
            app.command_line.input,
            "  (defun c:hi ()  (princ \"MixedCase\"))"
        );
        assert!(app.command_line.allows_literal_spaces());
    }

    #[test]
    fn dynamic_input_keeps_space_inside_unclosed_paren_and_promotes_lisp_symbol() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.prefs.dyn_input = true;
        let _ = app.run_command_line("LINE");
        app.tabs[0].last_cursor_world = glam::DVec3::new(30.0, 40.0, 0.0);
        app.sync_dyn_fields();
        assert!(!app.tabs[0].dyn_fields.is_empty());

        // Typing `(10 + 5)` in a dynamic field keeps spaces while the paren is open,
        // then evaluates and commits once balanced.
        for token in ["(", "1", "0", " ", "+", " ", "5", ")"] {
            if token == " " {
                let _ = app.update(Message::CommandLine(CommandLineMsg::Space));
            } else {
                let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(token.into())));
            }
        }
        assert_eq!(app.tabs[0].dyn_fields[0].buffer.as_deref(), Some("(10 + 5)"));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Space));
        assert!(
            app.point_input.last_point.is_some_and(|p| (p.x - 15.0).abs() < 1e-9),
            "Balanced `(10 + 5)` + Space should commit X = 15, got {:?}",
            app.point_input.last_point
        );

        // Typing `(+ a 1)` must keep the space after `(+` instead of finalizing early,
        // so typing `a` promotes `(+ ` to the command line as `(+ a 1)`.
        for token in ["(", "+", " ", "a", " ", "1", ")"] {
            if token == " " {
                let _ = app.update(Message::CommandLine(CommandLineMsg::Space));
            } else {
                let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(token.into())));
            }
        }
        assert_eq!(app.command_line.input, "(+ a 1)");
    }

    /// TEXT up to its rotation prompt, the cursor up and to the right of the
    /// start point.
    fn text_at_its_rotation() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.tabs[0].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        app.tabs[0].last_cursor_world = glam::DVec3::new(40.0, 40.0, 0.0);
        let _ = app.run_command_line("TEXT");
        let _ = app.feed_command(crate::command::StepInput::Point(glam::DVec3::ZERO));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        app
    }

    fn type_a_line(app: &mut OpenCADStudio, line: &str) {
        use crate::ui::messages::TextInlineMsg;
        assert!(app.text_inline.is_some(), "the text is typed on the drawing");
        let _ = app.update(Message::TextInline(TextInlineMsg::Input(line.into())));
        let _ = app.update(Message::TextInline(TextInlineMsg::Ok));
    }

    fn text_angles(app: &OpenCADStudio) -> Vec<f64> {
        let texts = app.tabs[0].scene.session.document.entities();
        texts
            .filter_map(|entity| match entity {
                EntityType::Text(text) => Some(text.rotation),
                _ => None,
            })
            .collect()
    }

    /// Enter at every prompt gives a horizontal text, wherever the cursor is,
    /// also after a text whose angle was picked (#6266).
    #[test]
    fn enter_at_the_rotation_keeps_a_text_horizontal() {
        let mut app = text_at_its_rotation();
        let _ = app.feed_command(crate::command::StepInput::Point(glam::DVec3::new(10.0, 10.0, 0.0)));
        type_a_line(&mut app, "picked");
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        assert!((text_angles(&app)[0] - std::f64::consts::FRAC_PI_4).abs() < 1e-9);
        let mut app = text_at_its_rotation();
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        type_a_line(&mut app, "first");
        type_a_line(&mut app, "second");
        assert_eq!(text_angles(&app), [0.0, 0.0]);
    }

    /// Persian typed for a routine in the style of a mirrored stroke font
    /// arrives as the keys pressed (#6368). A pasted letter, whose key is not
    /// known, and text typed without a routine stay as they are.
    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn a_routine_gets_the_keys_of_a_persian_keyboard() {
        use crate::ui::messages::TextInlineMsg;
        use iced::keyboard::{self, key::{Code, Physical}, Key, Location, Modifiers};
        let press = |app: &mut OpenCADStudio, letter: &str, code: Code, modifiers: Modifiers| {
            let event = iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Character(letter.into()),
                modified_key: Key::Character(letter.into()),
                physical_key: Physical::Code(code),
                location: Location::Standard,
                modifiers,
                text: Some(letter.into()),
                repeat: false,
            });
            let id = iced::window::Id::unique();
            let status = iced::event::Status::Captured;
            if let Some(message) = crate::app::view::window_event_with_context(event, status, id, true) {
                let _ = app.update(message);
            }
        };
        let line = |backward: bool, routine: bool, typed: &str| {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            for style in app.tabs[0].scene.session.document.text_styles.iter_mut() {
                style.font_file = "txt.shx".into();
                style.true_type_font.clear();
                style.flags.backward = backward;
            }
            let mut host = crate::app::plugin_host::HostSession::new(&mut app, 0);
            assert!(host.execute_command("DTEXT 0,0 5 0"));
            assert!(!routine || host.execute_command("_AFTERPAUSE NOSUCHLINE"));
            let none = Modifiers::empty();
            press(&mut app, "\u{633}", Code::KeyS, none);
            press(&mut app, "\u{644}", Code::KeyG, none);
            press(&mut app, "\u{627}", Code::KeyH, none);
            press(&mut app, "\u{645}", Code::KeyL, none);
            press(&mut app, "\u{61F}", Code::Slash, Modifiers::SHIFT);
            press(&mut app, "\u{6F4}", Code::Digit4, none);
            type_a_line(&mut app, typed);
            let _ = app.update(Message::TextInline(TextInlineMsg::Ok));
            let texts = app.tabs[0].scene.session.document.entities();
            texts
                .filter_map(|entity| match entity {
                    EntityType::Text(text) => Some(text.value.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let salam = "\u{633}\u{644}\u{627}\u{645} A\u{6F4}\u{61F}";
        assert_eq!(line(true, true, salam), ["sghl A4?"]);
        assert_eq!(line(false, true, salam), [salam]);
        assert_eq!(line(true, false, salam), [salam]);
        let pasted = "\u{633}\u{67E}";
        assert_eq!(line(true, true, pasted), [pasted]);
    }

    /// A routine that starts DTEXT without a text goes on when the user is
    /// through with typing, not after the first line (#6266).
    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn a_routine_waits_until_the_text_is_typed() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let run = |app: &mut OpenCADStudio, line: &str| {
            crate::app::plugin_host::HostSession::new(app, 0).execute_command(line)
        };
        assert!(!run(&mut app, "_AFTERPAUSE NOSUCHLINE"), "nothing to wait for");
        assert!(run(&mut app, "DTEXT 0,0 5 0"));
        assert!(run(&mut app, "_AFTERPAUSE NOSUCHLINE"));
        type_a_line(&mut app, "first");
        assert!(app.tabs[0].after_pause.is_some() && app.text_inline.is_some());
        let _ = app.update(Message::TextInline(crate::ui::messages::TextInlineMsg::Ok));
        assert!(app.tabs[0].after_pause.is_none() && app.text_inline.is_none());
        assert_eq!(text_angles(&app), [0.0]);
        // With its text given it ends by itself.
        assert!(run(&mut app, "DTEXT 0,20 5 0 given"));
        assert!(!run(&mut app, "_AFTERPAUSE NOSUCHLINE"));
    }
