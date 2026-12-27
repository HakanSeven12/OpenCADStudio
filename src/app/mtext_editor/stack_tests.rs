//! Superscript, subscript, Stack and fractions, driven through the editor's
//! own messages and checked on the source and the rendered cells.
use super::prefs::{StackPosition, StackStyle};
use super::*;
use crate::app::{Message, OpenCADStudio};
use crate::ui::messages::MTextMsg;

fn app(raw: &str) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(1));
    app.active_tab = 1;
    app.open_mtext_editor(DVec3::ZERO, None, raw, 2.5, None);
    app
}
fn ed(app: &OpenCADStudio) -> &MTextEditorState {
    app.mtext_editor.as_ref().unwrap()
}
fn select(app: &mut OpenCADStudio, a: usize, b: usize) {
    let ed = app.mtext_editor.as_mut().unwrap();
    ed.sel = Some((a, b));
    ed.sel_anchor = a;
    ed.caret = b;
}
fn raw(app: &OpenCADStudio) -> String {
    ed(app).content.text()
}
fn stacks(app: &OpenCADStudio) -> Vec<StackingData> {
    doc_to_cells(&ed(app).doc)
        .into_iter()
        .filter_map(|c| match c {
            Cell::Stack {
                data, head: true, ..
            } => Some(data),
            _ => None,
        })
        .collect()
}

#[test]
fn every_selection_of_abc12_raises_and_lowers_and_restores_exactly() {
    let text = "abc12";
    for a in 0..text.len() {
        for b in a + 1..=text.len() {
            let (head, part, tail) = (&text[..a], &text[a..b], &text[b..]);
            for (script, code) in [
                (Script::Super, format!(r"{{\H0.7x;\A1;\S{part}^;}}")),
                (Script::Sub, format!(r"{{\H0.7x;\A1;\S^{part};}}")),
            ] {
                let mut app = app(text);
                select(&mut app, a, b);
                let _ = app.update(Message::MText(MTextMsg::Script(script == Script::Super)));
                assert_eq!(raw(&app), format!("{head}{code}{tail}"), "{a}..{b}");
                assert!(ed(&app).script_active(script));
                let other = if script == Script::Super {
                    Script::Sub
                } else {
                    Script::Super
                };
                assert!(!ed(&app).script_active(other), "the two exclude each other");
                // The same entry again restores the original text exactly.
                let _ = app.update(Message::MText(MTextMsg::Script(script == Script::Super)));
                assert_eq!(raw(&app), text);
                assert_eq!(ed(&app).sel, Some((a, b)));
            }
        }
    }
}

#[test]
fn switching_index_kind_swaps_it_and_undo_restores_each_step() {
    let mut app = app("x2");
    select(&mut app, 1, 2);
    let _ = app.update(Message::MText(MTextMsg::Script(true)));
    assert_eq!(raw(&app), r"x{\H0.7x;\A1;\S2^;}");
    let _ = app.update(Message::MText(MTextMsg::Script(false)));
    assert_eq!(raw(&app), r"x{\H0.7x;\A1;\S^2;}");
    assert!(ed(&app).script_active(Script::Sub));
    let selected = ed(&app).sel.unwrap();
    assert_eq!(stacks(&app).len(), 1);
    assert_eq!(selected.1 - selected.0, 2, "the stack's own visible slots");
    app.mtext_undo();
    assert_eq!(raw(&app), r"x{\H0.7x;\A1;\S2^;}");
    app.mtext_undo();
    assert_eq!(raw(&app), "x2");
    app.mtext_redo();
    assert_eq!(raw(&app), r"x{\H0.7x;\A1;\S2^;}");
}

#[test]
fn an_index_keeps_the_formatting_of_its_characters_and_the_text_around_it() {
    let mut app = app(r"{\C1;\Labc}12");
    select(&mut app, 0, 2);
    let _ = app.update(Message::MText(MTextMsg::Script(true)));
    assert_eq!(raw(&app), r"{\C1;\L{\H0.7x;\A1;\Sab^;}c}12");
    let cells = doc_to_cells(&ed(&app).doc);
    let Cell::Stack { props, .. } = &cells[0] else {
        panic!()
    };
    assert!(props.stroke.underline());
    assert_eq!(
        props.color,
        Some(document::entities::mtext_format::MTextColor::Index(1))
    );
}

#[test]
fn unsupported_index_selections_leave_source_and_history_untouched() {
    for (source, a, b) in [
        (r"a{\Lb}c", 0, 2),  // two formats
        (r"a\Pb", 0, 3),     // line break
        (r"a\S1/2;b", 0, 5), // contains a fraction
        ("a/b", 0, 3),       // separator character
        ("50%", 0, 3),       // percent
    ] {
        let mut app = app(source);
        select(&mut app, a, b);
        let undo = ed(&app).undo.len();
        let _ = app.update(Message::MText(MTextMsg::Script(true)));
        assert_eq!(raw(&app), source);
        assert_eq!(ed(&app).undo.len(), undo);
    }
    // A subscript cannot start with a space: readers skip one after `^`.
    let mut app = self::app("a b");
    select(&mut app, 1, 3);
    let _ = app.update(Message::MText(MTextMsg::Script(false)));
    assert_eq!(raw(&app), "a b");
    // Without a selection there is nothing to raise.
    let mut app = self::app("ab");
    let _ = app.update(Message::MText(MTextMsg::Script(true)));
    assert_eq!(raw(&app), "ab");
}

#[test]
fn fractions_are_created_in_all_three_forms_and_empty_parts_are_refused() {
    for (kind, code) in [
        (StackingType::Horizontal, r"\S1/2;"),
        (StackingType::Diagonal, r"\S1#2;"),
        (StackingType::Limit, r"\S1^2;"),
    ] {
        let mut app = app("ab");
        select(&mut app, 1, 1);
        let _ = app.update(Message::MText(MTextMsg::FractionOpen));
        assert_eq!(ed(&app).menu, Some(EditorMenu::Fraction));
        let _ = app.update(Message::MText(MTextMsg::FractionPart(
            FractionPart::Numerator,
            "1".into(),
        )));
        // An empty denominator is refused and the popup stays open.
        let _ = app.update(Message::MText(MTextMsg::FractionInsert));
        assert_eq!(raw(&app), "ab");
        assert_eq!(ed(&app).menu, Some(EditorMenu::Fraction));
        let _ = app.update(Message::MText(MTextMsg::FractionPart(
            FractionPart::Denominator,
            "2".into(),
        )));
        let _ = app.update(Message::MText(MTextMsg::FractionKind(kind)));
        let _ = app.update(Message::MText(MTextMsg::FractionInsert));
        assert_eq!(raw(&app), format!("a{{\\H0.7x;{code}}}b"));
        assert!(ed(&app).menu.is_none());
        assert_eq!(
            stacks(&app),
            vec![StackingData {
                numerator: "1".into(),
                denominator: "2".into(),
                stacking_type: kind,
            }]
        );
        app.mtext_undo();
        assert_eq!(raw(&app), "ab");
    }
    // Whitespace alone is no numerator either.
    let mut app = app("");
    let _ = app.update(Message::MText(MTextMsg::FractionOpen));
    let _ = app.update(Message::MText(MTextMsg::FractionPart(
        FractionPart::Numerator,
        " ".into(),
    )));
    let _ = app.update(Message::MText(MTextMsg::FractionPart(
        FractionPart::Denominator,
        "4".into(),
    )));
    let _ = app.update(Message::MText(MTextMsg::FractionInsert));
    assert_eq!(raw(&app), "");
}

#[test]
fn a_selected_fraction_is_loaded_and_replaced_whole() {
    let mut app = app(r"x\S1/2;y");
    select(&mut app, 1, 4);
    let _ = app.update(Message::MText(MTextMsg::FractionOpen));
    let draft = ed(&app).fraction.clone().unwrap();
    assert_eq!(
        (
            draft.numerator.as_str(),
            draft.denominator.as_str(),
            draft.kind
        ),
        ("1", "2", StackingType::Horizontal)
    );
    let _ = app.update(Message::MText(MTextMsg::FractionPart(
        FractionPart::Numerator,
        "3".into(),
    )));
    let _ = app.update(Message::MText(MTextMsg::FractionPart(
        FractionPart::Denominator,
        "16".into(),
    )));
    let _ = app.update(Message::MText(MTextMsg::FractionKind(StackingType::Diagonal)));
    let _ = app.update(Message::MText(MTextMsg::FractionInsert));
    assert_eq!(raw(&app), r"x\S3#16;y");
    assert_eq!(ed(&app).sel, Some((1, 5)));
    app.mtext_undo();
    assert_eq!(raw(&app), r"x\S1/2;y");
}

#[test]
fn a_plain_a_slash_b_selection_prefills_and_nothing_else_is_guessed() {
    let mut app = app("3/4 in");
    select(&mut app, 0, 3);
    let draft = ed(&app).fraction_draft();
    assert_eq!(
        (draft.numerator.as_str(), draft.denominator.as_str()),
        ("3", "4")
    );
    let _ = app.update(Message::MText(MTextMsg::FractionOpen));
    let _ = app.update(Message::MText(MTextMsg::FractionInsert));
    assert_eq!(raw(&app), r"{\H0.7x;\S3/4;} in");
    for (raw, b) in [("1/2/3", 5), ("abc", 3)] {
        let mut other = self::app(raw);
        select(&mut other, 0, b);
        let draft = ed(&other).fraction_draft();
        assert!(
            draft.numerator.is_empty() && draft.denominator.is_empty(),
            "{raw}"
        );
    }
}

#[test]
fn the_fraction_row_toggles_its_popup_and_escape_steps_back() {
    let mut app = app("ab");
    let _ = app.update(Message::MText(MTextMsg::Menu(Some(EditorMenu::More))));
    let _ = app.update(Message::MText(MTextMsg::FractionOpen));
    assert_eq!(ed(&app).menu, Some(EditorMenu::Fraction));
    let _ = app.update(Message::MText(MTextMsg::FractionOpen));
    assert_eq!(ed(&app).menu, Some(EditorMenu::More));
    assert!(ed(&app).fraction.is_none());
}

#[test]
fn an_index_preview_has_one_box_per_caret_slot_and_the_drawn_forms() {
    // The renderer draws a stack's halves at the height of their run, so
    // the index takes the stack text size (70 %) in a group of its own.
    for (script, source, slots) in [(Script::Super, r"x{\H0.7x;\A1;\S2^;}", 2), (Script::Sub, r"x{\H0.7x;\A1;\S^2;}", 3)] {
        let mut app = app("x2");
        select(&mut app, 1, 2);
        let _ = app.update(Message::MText(MTextMsg::Script(script == Script::Super)));
        assert_eq!(raw(&app), source);
        let cells = doc_to_cells(&ed(&app).doc).len();
        assert_eq!(cells, slots);
        assert_eq!(ed(&app).glyph_boxes.len(), slots, "{script:?}");
        // The caret steps over the index as one atom.
        app.mtext_caret_move(-1, false);
        assert_eq!(ed(&app).caret, 1);
    }
}

/// An index stands above the letters or hangs below them: on the baseline,
/// where a stack sits by default, a lowered one would look like a letter.
#[test]
fn an_index_rises_above_its_letters_or_drops_below_them() {
    for script in [Script::Super, Script::Sub] {
        let mut app = app("x2");
        select(&mut app, 1, 2);
        let _ = app.update(Message::MText(MTextMsg::Script(script == Script::Super)));
        let boxes = &ed(&app).glyph_boxes;
        let (letter, index) = (boxes[0].local, boxes[1].local);
        match script {
            Script::Super => assert!(index[3] > letter[3] && index[1] > letter[1]),
            Script::Sub => assert!(index[1] < letter[1] && index[3] < letter[3]),
        }
    }
}

/// The arrows and Home / End go by lines: an index off the baseline is part
/// of the line of its letters.
#[test]
fn the_caret_takes_an_index_for_part_of_its_line() {
    let mut app = app(r"ab{\H0.7x;\A1;\S2^;}\Pcd{\H0.7x;\A1;\S^2;}");
    let ed = app.mtext_editor.as_mut().unwrap();
    let cells = doc_to_cells(&ed.doc);
    let first_end = cells.iter().position(|c| matches!(c, Cell::Break(..))).unwrap();
    let second = first_end + 1;
    ed.caret = 0;
    assert!(ed.navigation_key("END"));
    assert_eq!(ed.caret, first_end, "past the superscript");
    ed.caret = second;
    assert!(ed.navigation_key("END"));
    assert_eq!(ed.caret, cells.len(), "past the subscript");
    assert!(ed.navigation_key("HOME"));
    assert_eq!(ed.caret, second);
    ed.caret_move_vertical(1, false);
    assert_eq!(ed.caret, 0);
    ed.caret_move_vertical(-1, false);
    assert_eq!(ed.caret, second);
    ed.caret_move_vertical(-1, false);
    assert_eq!(ed.caret, second, "nothing below");
}

/// A text that sits its stacks centred already needs no code of its own, and
/// the index keeps its place when another stack is moved.
#[test]
fn an_index_is_centred_once_and_keeps_its_place() {
    let mut app = app(r"\A1;x2");
    select(&mut app, 1, 2);
    let _ = app.update(Message::MText(MTextMsg::Script(true)));
    assert_eq!(raw(&app), r"\A1;x{\H0.7x;\S2^;}");
    let _ = app.update(Message::MText(MTextMsg::Script(true)));
    assert_eq!(raw(&app), r"\A1;x2");

    let mut app = self::app(r"x{\H0.7x;\A1;\S2^;}\S1/2;");
    let count = raw_len(&app);
    select(&mut app, count - 3, count);
    let place = |app: &mut OpenCADStudio, position| {
        app.mtext_set_stack(count - 3..count, "1".into(), "2".into(), StackStyle::Horizontal, position, 100);
        raw(app)
    };
    assert_eq!(place(&mut app, StackPosition::Top), r"\A2;x{\H0.7x;\A1;\S2^;}\S1/2;");
    assert_eq!(place(&mut app, StackPosition::Bottom), r"x{\H0.7x;\A1;\S2^;}\S1/2;");
}

/// The window of an index gives it a place of its own: accepted as it opens it
/// changes nothing, and the other stacks of the text stay where they are.
#[test]
fn the_place_of_an_index_is_its_own() {
    let mut app = app(r"x{\H0.7x;\A1;\S2^;}\S1/2;");
    select(&mut app, 1, 2);
    let place = |app: &mut OpenCADStudio, position| {
        app.mtext_set_stack(1..2, "2".into(), "".into(), StackStyle::Tolerance, position, 70);
        raw(app)
    };
    assert_eq!(place(&mut app, StackPosition::Center), r"x{\H0.7x;\A1;\S2^;}\S1/2;");
    assert_eq!(place(&mut app, StackPosition::Top), r"x{\H0.7x;\A2;\S2^;}\S1/2;");
    assert_eq!(place(&mut app, StackPosition::Bottom), r"x{\H0.7x;\A0;\S2^;}\S1/2;");
}

#[test]
fn stack_splits_the_selection_at_its_first_separator_as_before() {
    for (text, raw_after) in [
        ("1/2", r"{\H0.7x;\S1/2;}"),
        ("3#4", r"{\H0.7x;\S3#4;}"),
        ("2^", r"{\H0.7x;\A1;\S2^;}"),
        ("^2", r"{\H0.7x;\A1;\S^2;}"),
    ] {
        let mut app = app(&format!("x{text}"));
        select(&mut app, 1, 1 + text.chars().count());
        let _ = app.update(Message::MText(MTextMsg::Stack));
        assert_eq!(raw(&app), format!("x{raw_after}"), "{text}");
        app.mtext_undo();
        assert_eq!(raw(&app), format!("x{text}"));
    }
    // Nothing to split at, or a fraction with an empty half: refused.
    for text in ["ab", "1/", "^"] {
        let mut app = app(text);
        select(&mut app, 0, text.chars().count());
        let _ = app.update(Message::MText(MTextMsg::Stack));
        assert_eq!(raw(&app), text);
        assert!(ed(&app).undo.is_empty());
    }
}

#[test]
fn a_selected_superscript_takes_a_height() {
    let mut app = app("m\\S2^;");
    let len = raw_len(&app);
    select(&mut app, 0, len);
    let _ = app.update(Message::MText(MTextMsg::Height("5".into())));
    assert_eq!(raw(&app), "{\\H5;m\\S2^;}");
    assert_eq!(stacks(&app).len(), 1);
}

fn raw_len(app: &OpenCADStudio) -> usize {
    doc_to_cells(&ed(app).doc).len()
}
