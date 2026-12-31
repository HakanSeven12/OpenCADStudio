use crate::ui::properties::PropMsg;
use super::{
    active_key_focused, attr_edit_key, build_field_key_map, choice_cell_text,
    hatch_pattern_matches, hatch_preview_scale, prop_attr_field_id, prop_geom_field_id,
    FieldKey,
};

/// A lookup that matches no row has no value, and the cell stays empty
/// rather than printing one of the table's own names.
#[test]
fn a_choice_cell_with_nothing_applied_shows_nothing() {
    let options = vec!["Small".to_string(), "Large".to_string()];
    assert_eq!(choice_cell_text(&options, usize::MAX), "");
    assert_eq!(choice_cell_text(&options, 1), "Large");
}

/// The list holds values that drive the block's geometry; the rows it
/// covers must not show through it or the selection band, in any theme.
#[test]
fn dynamic_value_list_paints_opaque_in_every_theme() {
    fn is_opaque(background: iced::Background) -> bool {
        matches!(background, iced::Background::Color(color) if color.a == 1.0)
    }

    for theme in crate::ui::prefs::all_themes() {
        let popup = crate::ui::kit::menu::frame_style(&theme);
        assert!(
            popup.background.is_some_and(is_opaque),
            "{theme}: list surface must be opaque"
        );
        let head = iced::widget::container::bordered_box(&theme);
        assert!(
            head.background.is_some_and(is_opaque),
            "{theme}: list head must be opaque"
        );
    }
}

#[test]
fn custom_scale_keeps_the_digits_and_enter_after_a_leading_point() {
    use crate::entities::common::{parse_prop, PropKind};
    use crate::ui::message::Message;
    use iced::keyboard::{self, key, Key};
    use iced_test::core::{renderer::Headless, shell, widget::operation::focusable, window};
    use iced_test::runtime::user_interface::{Cache, UserInterface};

    let _guard = crate::ui::headless_ui_lock();
    let mut renderer = iced::futures::executor::block_on(iced::Renderer::new(
        Default::default(),
        Some("tiny-skia"),
    ))
    .expect("headless renderer");
    let mut panel = super::PropertiesPanel::default();
    let mut cache = Cache::default();
    // Rebuild the actual row after each keystroke. The second point
    // brings up the error tooltip, then Backspace clears it again.
    let keys: [(key::Code, Key, &str); 5] = [
        (key::Code::Period, Key::Character(".".into()), "."),
        (key::Code::Digit5, Key::Character("5".into()), ".5"),
        (key::Code::Period, Key::Character(".".into()), ".5."),
        (key::Code::Backspace, Key::Named(key::Named::Backspace), ".5"),
        (key::Code::Enter, Key::Named(key::Named::Enter), ".5"),
    ];
    for (code, key, expected) in keys {
        let row = panel.render_edit_row("Custom scale", "vscale", "", Some(PropKind::Factor));
        let mut ui = UserInterface::build(row, iced::Size::new(360.0, 40.0), cache, &mut renderer);
        if panel.edit_buf.is_empty() {
            ui.operate(&renderer, &mut focusable::focus(prop_geom_field_id("vscale")));
        }
        let event = iced::Event::Keyboard(keyboard::Event::KeyPressed {
            text: match &key {
                Key::Character(c) => Some(c.clone()),
                _ => None,
            },
            key: key.clone(),
            modified_key: key,
            physical_key: keyboard::key::Physical::Code(code),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            repeat: false,
        });
        let mut messages = Vec::new();
        let (_, statuses) = ui.update(
            &window::Headless,
            &shell::Waker::noop(),
            &[event],
            iced::mouse::Cursor::Unavailable,
            &mut renderer,
            &mut messages,
        );
        assert_eq!(statuses, [iced::event::Status::Captured], "{code:?}");
        cache = ui.into_cache();
        if code == key::Code::Enter {
            assert!(matches!(messages.as_slice(), [Message::Prop(PropMsg::GeomCommit("vscale"))]));
        } else {
            let [Message::Prop(PropMsg::GeomInput { field: "vscale", value })] = messages.as_slice()
            else {
                panic!("Custom scale lost {code:?}");
            };
            assert_eq!(value, expected);
            panel.edit_buf.insert(FieldKey::Geom("vscale"), value.clone());
        }
    }
    assert_eq!(parse_prop(".5", PropKind::Factor), Some(0.5));
    assert_eq!(parse_prop("-.5", PropKind::Factor), Some(-0.5));
    assert_eq!(parse_prop(".", PropKind::Factor), None);
}

#[test]
fn transparency_input_keeps_focus_when_dropdown_opens_and_closes() {
    use iced::advanced::widget::{tree, Tree};
    type InputState = iced::widget::text_input::State<
        <iced::Renderer as iced::advanced::text::Renderer>::Paragraph,
    >;

    fn input_state(tree: &mut Tree) -> &mut InputState {
        if tree.tag == tree::Tag::of::<InputState>() {
            return tree.state.downcast_mut::<InputState>();
        }
        let child = tree
            .children
            .iter_mut()
            .find(|child| contains_input(child))
            .expect("editable transparency input");
        input_state(child)
    }
    fn contains_input(tree: &Tree) -> bool {
        tree.tag == tree::Tag::of::<InputState>() || tree.children.iter().any(contains_input)
    }

    let mut panel = super::PropertiesPanel::default();
    let options = vec!["ByLayer".into(), "ByBlock".into(), "50".into()];
    let mut row =
        panel.render_edit_choice_row("Transparency", "transparency", "ByLayer", &options);
    let mut tree = Tree::new(row.as_widget());
    tree.diff(row.as_widget_mut());
    input_state(&mut tree).focus();
    drop(row);
    for open in [true, false, true] {
        panel.edit_choice_open = open.then_some("transparency");
        let mut row =
            panel.render_edit_choice_row("Transparency", "transparency", "ByLayer", &options);
        tree.diff(row.as_widget_mut());
        assert!(
            input_state(&mut tree).is_focused(),
            "focus lost with dropdown open={open}"
        );
    }
}

/// Drive a generic choice row's open list with real key events and return
/// the messages it publishes.
fn choice_row_messages(
    current: &str,
    keys: &[(iced::keyboard::Key, iced::keyboard::key::Code)],
) -> Vec<crate::ui::message::Message> {
    use iced::futures::executor::block_on;
    use iced::keyboard;
    use iced_test::core::{renderer::Headless, shell, window};
    use iced_test::runtime::user_interface::{Cache, UserInterface};

    let _guard = crate::ui::headless_ui_lock();
    let mut renderer = block_on(iced::Renderer::new(
        iced_test::core::renderer::Settings::default(),
        Some("tiny-skia"),
    ))
    .expect("headless renderer");

    let options = vec!["Meters".to_string(), "Centimeters".to_string()];
    let panel = super::PropertiesPanel {
        open_choice: Some(("bedit_units", false)),
        ..super::PropertiesPanel::default()
    };
    let row = panel.render_choice_row("Units", "bedit_units", current, &options);
    let mut ui = UserInterface::build(
        row,
        iced::Size::new(360.0, 320.0),
        Cache::default(),
        &mut renderer,
    );
    let events: Vec<iced::Event> = keys
        .iter()
        .map(|(key, code)| {
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key.clone(),
                physical_key: keyboard::key::Physical::Code(*code),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::empty(),
                text: None,
                repeat: false,
            })
        })
        .collect();
    let mut messages = Vec::new();
    let _ = ui.update(
        &window::Headless,
        &shell::Waker::noop(),
        &events,
        iced::mouse::Cursor::Unavailable,
        &mut renderer,
        &mut messages,
    );
    messages
}

/// The hatch pattern picker keeps the pointer where it has no cursor of
/// its own (its frame, the scroll bar, the gaps between cards): the
/// drawing under the popup must not take it.
#[test]
fn the_hatch_pattern_picker_keeps_the_pointer_off_the_drawing() {
    use iced::futures::executor::block_on;
    use iced_test::core::{renderer::Headless, shell, window};
    use iced_test::runtime::user_interface::{Cache, State, UserInterface};

    let _guard = crate::ui::headless_ui_lock();
    let mut renderer = block_on(iced::Renderer::new(
        iced_test::core::renderer::Settings::default(),
        Some("tiny-skia"),
    ))
    .expect("headless renderer");
    let picker = super::hatch_pattern_picker_content(
        "",
        0,
        "ANSI31",
        super::PatternPickerMessages {
            search_id: "test-hatch-pattern-search",
            on_search: |v0| crate::ui::message::Message::Prop(PropMsg::HatchPatternSearchChanged(v0)),
            on_confirm: crate::ui::message::Message::Prop(PropMsg::HatchPatternConfirm),
            on_focus: |v0| crate::ui::message::Message::Prop(PropMsg::HatchPatternFocus(v0)),
            on_changed: |v0| crate::ui::message::Message::Prop(PropMsg::HatchPatternChanged(v0)),
        },
    );
    let mut ui = UserInterface::build(
        picker,
        iced::Size::new(super::PATTERN_PICKER_W, super::PATTERN_PICKER_H),
        Cache::default(),
        &mut renderer,
    );
    // On the frame's padding, beside the cards.
    let at = iced::Point::new(2.0, super::PATTERN_PICKER_H / 2.0);
    let mut messages = Vec::new();
    let (state, _) = ui.update(
        &window::Headless,
        &shell::Waker::noop(),
        &[iced::Event::Mouse(iced::mouse::Event::CursorMoved {
            position: at,
        })],
        iced::mouse::Cursor::Available(at),
        &mut renderer,
        &mut messages,
    );
    let State::Updated {
        mouse_interaction, ..
    } = state
    else {
        panic!("the picker should update in place");
    };
    assert_ne!(mouse_interaction, iced::mouse::Interaction::None);
}

fn commits(messages: &[crate::ui::message::Message]) -> Vec<(&'static str, &str)> {
    messages
        .iter()
        .filter_map(|msg| match msg {
            crate::ui::message::Message::Prop(PropMsg::GeomChoiceChanged { field, value }) => {
                Some((*field, value.as_str()))
            }
            _ => None,
        })
        .collect()
}

/// The list under a generic choice row is keyboard-navigable: the arrows
/// move the highlight and Enter commits the highlighted row through the
/// same message a click sends.
#[test]
fn a_choice_list_moves_its_highlight_and_commits_on_enter() {
    use iced::keyboard;

    let messages = choice_row_messages(
        "Meters",
        &[
            (
                keyboard::Key::Named(keyboard::key::Named::ArrowDown),
                keyboard::key::Code::ArrowDown,
            ),
            (
                keyboard::Key::Named(keyboard::key::Named::Enter),
                keyboard::key::Code::Enter,
            ),
        ],
    );
    assert_eq!(
        commits(&messages),
        vec![("bedit_units", "Centimeters")],
        "the arrows move the highlight and Enter commits it"
    );
}

/// A row shared by several entities has no single value. Its list opens
/// with no row highlighted, so a bare Enter writes nothing to them all.
#[test]
fn a_varies_choice_list_opens_with_no_highlight() {
    use iced::keyboard;

    let messages = choice_row_messages(
        super::VARIES_LABEL,
        &[(
            keyboard::Key::Named(keyboard::key::Named::Enter),
            keyboard::key::Code::Enter,
        )],
    );
    assert!(
        commits(&messages).is_empty(),
        "Enter must not pick a value the row does not hold"
    );
}

/// The lookup row's list opens on its cell, and an arrow key only moves
/// the highlight. Nothing is applied until Enter, so a Down press cannot
/// leave the value cell and the parameters the row drives out of step.
#[test]
fn a_block_choice_list_applies_nothing_until_enter() {
    use iced::keyboard;

    let down = (
        keyboard::Key::Named(keyboard::key::Named::ArrowDown),
        keyboard::key::Code::ArrowDown,
    );
    let enter = (
        keyboard::Key::Named(keyboard::key::Named::Enter),
        keyboard::key::Code::Enter,
    );
    assert!(
        block_choice_picks(&block_choice_row_messages(std::slice::from_ref(&down))).is_empty(),
        "the arrow moves the highlight without applying a row"
    );
    // The list opens with its first row highlighted, so one Down lands on
    // the second row and Enter applies exactly that row.
    assert_eq!(
        block_choice_picks(&block_choice_row_messages(&[down, enter.clone()])),
        vec![1],
        "Enter applies the highlighted row"
    );
    assert_eq!(
        block_choice_picks(&block_choice_row_messages(&[enter])),
        vec![0],
        "a bare Enter applies the row the open list highlights"
    );
}

/// Drive a lookup row's open list with real key events and return the
/// messages it publishes. The row holds no value yet, which is the state a
/// reference is in before any row has been applied.
fn block_choice_row_messages(
    keys: &[(iced::keyboard::Key, iced::keyboard::key::Code)],
) -> Vec<crate::ui::message::Message> {
    use crate::scene::model::object::{
        BlockParameterComponent, BlockParameterKey, PropValue, Property,
    };
    use iced::futures::executor::block_on;
    use iced::keyboard;
    use iced_test::core::{renderer::Headless, shell, window};
    use iced_test::runtime::user_interface::{Cache, UserInterface};

    let _guard = crate::ui::headless_ui_lock();
    let mut renderer = block_on(iced::Renderer::new(
        iced_test::core::renderer::Settings::default(),
        Some("tiny-skia"),
    ))
    .expect("headless renderer");

    let key = BlockParameterKey {
        document: 1,
        definition: document::Handle::from(1u64),
        insert: document::Handle::from(2u64),
        batch_generation: None,
        editor_session: None,
        parameter: document::Handle::from(3u64),
        component: BlockParameterComponent::Distance,
    };
    let prop = Property {
        label: "Lookup1".into(),
        field: "dyn_lookup",
        value: PropValue::BlockChoice {
            key,
            selected: usize::MAX,
            options: vec!["90".into(), "180".into()],
            description: String::new(),
        },
    };
    let panel = super::PropertiesPanel {
        open_block_picker: Some((key, false)),
        ..super::PropertiesPanel::default()
    };
    let row = panel.render_prop_row(&prop, "Lookup1");
    let mut ui = UserInterface::build(
        row,
        iced::Size::new(360.0, 320.0),
        Cache::default(),
        &mut renderer,
    );
    let events: Vec<iced::Event> = keys
        .iter()
        .map(|(key, code)| {
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key.clone(),
                physical_key: keyboard::key::Physical::Code(*code),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::empty(),
                text: None,
                repeat: false,
            })
        })
        .collect();
    let mut messages = Vec::new();
    let _ = ui.update(
        &window::Headless,
        &shell::Waker::noop(),
        &events,
        iced::mouse::Cursor::Unavailable,
        &mut renderer,
        &mut messages,
    );
    messages
}

fn block_choice_picks(messages: &[crate::ui::message::Message]) -> Vec<usize> {
    messages
        .iter()
        .filter_map(|msg| match msg {
            crate::ui::message::Message::Prop(PropMsg::BlockChoice { index, .. }) => Some(*index),
            _ => None,
        })
        .collect()
}

fn sample_sections() -> Vec<crate::scene::model::object::PropSection> {
    use crate::scene::model::object::{PropValue, Property};
    vec![
        crate::scene::model::object::PropSection {
            title: "Geometry".into(),
            props: vec![Property {
                label: "X".into(),
                field: "pos_x",
                value: PropValue::EditText("1.0".into()),
            }],
        },
        crate::scene::model::object::PropSection {
            title: "Attributes".into(),
            props: vec![
                Property {
                    label: "TITLE".into(),
                    field: "0",
                    value: PropValue::AttrText {
                        tag: "TITLE".into(),
                        nth: 0,
                        value: "hello".into(),
                    },
                },
                Property {
                    label: "TITLE".into(),
                    field: "0",
                    value: PropValue::AttrText {
                        tag: "TITLE".into(),
                        nth: 1,
                        value: "again".into(),
                    },
                },
            ],
        },
        crate::scene::model::object::PropSection {
            title: "Reference".into(),
            props: vec![Property {
                label: "Name".into(),
                field: "name",
                value: PropValue::EditChoice {
                    value: "Door".into(),
                    options: vec!["Door".into(), "Window".into()],
                },
            }],
        },
    ]
}

#[test]
fn translated_names_fit_the_palette_and_wrap_above_the_next_property() {
    use crate::scene::model::object::{PropSection, PropValue, Property};
    use crate::ui::style::{kit_metrics as km, text};

    let _guard = crate::ui::headless_ui_lock();
    let labels = [
        "Tabela stylów wydruku",
        "Ikona UCS w początku układu",
        "Dopasuj orientację do układu",
        "Opis",
    ];
    let sections = vec![PropSection {
        title: "Blok".into(),
        props: labels
            .iter()
            .map(|name| Property {
                label: (*name).into(),
                field: "name",
                value: PropValue::ReadOnly("Model".into()),
            })
            .collect(),
    }];
    let panel = super::PropertiesPanel { sections, ..Default::default() };

    for width in [420.0, 250.0, crate::ui::dock::DOCK_MIN_W] {
        let mut ui = iced_test::simulator(panel.view(width, Default::default()));
        let mut bottom = 0.0;
        for name in labels {
            let bounds = ui.find(name).expect("full name").visible_bounds().unwrap();
            assert!(bounds.y >= bottom, "{name} overlaps the previous row");
            assert!(bounds.x + bounds.width < width, "{name} outside the panel");
            if width == 420.0 || name == "Opis" {
                assert_eq!(bounds.height, text::UI_LINE, "{name}");
            } else {
                assert!(bounds.height >= 2.0 * text::UI_LINE, "{name}");
            }
            bottom = bounds.y + bounds.height;
        }
        assert_eq!(crate::ui::kit::name_column(), km::NAME_COL_W);
        assert_eq!(crate::ui::kit::row_indent(), km::INDENT);
    }
}

#[test]
fn focus_transition_updates_the_active_field_highlight() {
    // The highlight is keyed to real keyboard focus: it persists only while
    // the focused widget is THAT field's text input, and clears when focus
    // moves to any other widget (or nowhere).
    //
    // Focus on the active field's own input → row stays marked active.
    let focused = prop_geom_field_id("pos_x");
    assert!(active_key_focused(
        Some(&FieldKey::Geom("pos_x")),
        Some(&focused)
    ));

    // Focus moves to another property field → superseded (cleared here; the
    // manual focus-setter then marks the new field active).
    assert!(!active_key_focused(
        Some(&FieldKey::Geom("pos_x")),
        Some(&prop_geom_field_id("pos_y"))
    ));

    // Focus moves to a non-property widget / nothing → cleared.
    assert!(!active_key_focused(
        Some(&FieldKey::Geom("pos_x")),
        Some(&prop_attr_field_id("TITLE", 0))
    ));
    assert!(!active_key_focused(Some(&FieldKey::Geom("pos_x")), None));

    // No active field (or one whose input isn't focused) never reads active.
    assert!(!active_key_focused(
        None,
        Some(&prop_geom_field_id("pos_x"))
    ));
}

#[test]
fn prop_field_key_for_id_maps_focus_ids_to_active_keys() {
    let sections = sample_sections();
    let map = build_field_key_map(&sections);

    // A focused geometry edit field maps back to its `&'static str` key,
    // and round-trips through `active_key_focused`.
    let geom_id = prop_geom_field_id("pos_x");
    assert_eq!(map.get(&geom_id), Some(&FieldKey::Geom("pos_x")));
    assert!(active_key_focused(map.get(&geom_id), Some(&geom_id)));

    // A focused attribute edit field maps back to its tag key.
    // Two attributes sharing a tag get distinct ids and keys.
    for nth in [0, 1] {
        let attr_id = prop_attr_field_id("TITLE", nth);
        assert_eq!(map.get(&attr_id), Some(&attr_edit_key("TITLE", nth)));
        assert!(active_key_focused(map.get(&attr_id), Some(&attr_id)));
    }
    assert_ne!(prop_attr_field_id("TITLE", 0), prop_attr_field_id("TITLE", 1));

    // The caret-dropdown (EditChoice) is editable and maps to its field key.
    let name_id = prop_geom_field_id("name");
    assert_eq!(map.get(&name_id), Some(&FieldKey::Geom("name")));
    assert!(active_key_focused(map.get(&name_id), Some(&name_id)));

    // Unknown or non-property ids map to nothing.
    assert_eq!(map.get(&prop_geom_field_id("nope")), None);
    assert_eq!(map.get(&iced::widget::Id::new("elsewhere")), None);
}

/// The linetype field takes the press before the lineweight field below
/// it hears of it; the lineweight list closes all the same (#6233).
#[test]
fn opening_a_list_closes_the_one_open_below_it() {
    use super::{Message, PropertiesPanel};
    use crate::scene::model::object::{PropSection, PropValue, Property};
    use iced_test::simulator::{click, Simulator};
    let row = |label: &str, value| Property {
        label: label.into(),
        field: "",
        value,
    };
    let mut panel = PropertiesPanel::empty();
    let types = vec![super::LinetypeItem {
        name: "ByLayer".into(),
        art: String::new(),
    }];
    panel.linetype_items = types.clone();
    panel.linetype_combo = super::combo_box::State::new(types);
    panel.sections = vec![PropSection {
        title: "General".into(),
        props: vec![
            row("Linetype", PropValue::LinetypeChoice("ByLayer".into())),
            row("Lineweight", PropValue::LwChoice(super::LineWeight::ByLayer)),
        ],
    }];
    let picked = |fields: &[&str]| {
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            (400.0, 900.0),
            panel.view(400.0, crate::ui::dock::Chrome::default()),
        );
        let mut low = 0.0_f32;
        for name in fields {
            let at = ui.find(*name).unwrap().visible_bounds().unwrap().center_y();
            low = low.max(at);
            ui.point_at(iced::Point::new(300.0, at));
            let _ = ui.simulate(click());
        }
        // Far down the long lineweight list, past the linetype's.
        ui.point_at(iced::Point::new(300.0, low + 200.0));
        let _ = ui.simulate(click());
        ui.into_messages()
            .any(|m| matches!(m, Message::Prop(PropMsg::LwChanged(_))))
    };
    assert!(picked(&["Lineweight"]), "the list is where the test looks");
    assert!(!picked(&["Lineweight", "Linetype"]), "the first list closed");
}

#[test]
fn hatch_picker_filters_names_and_descriptions() {
    let ansi31 = crate::scene::model::hatch_patterns::find("ANSI31").unwrap();

    assert!(hatch_pattern_matches(ansi31, "ansi"));
    assert!(hatch_pattern_matches(ansi31, &ansi31.description));
    assert!(!hatch_pattern_matches(ansi31, "definitely-not-a-pattern"));
}

#[test]
fn hatch_preview_scale_is_finite_and_visible() {
    let ansi31 = crate::scene::model::hatch_patterns::find("ANSI31").unwrap();
    let scale = hatch_preview_scale(&ansi31.gpu);

    assert!(scale.is_finite());
    assert!((0.01..=100.0).contains(&scale));
}
