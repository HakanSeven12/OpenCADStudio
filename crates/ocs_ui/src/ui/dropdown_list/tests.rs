use super::*;

#[test]
fn type_ahead_prefix_matching() {
    let mut ta = TypeAhead::new();
    let items = [
        "0",
        "Annotations",
        "Dimensions",
        "Doors",
        "Walls",
        "Windows",
    ];
    let now = Instant::now();

    // Typing 'd' matches "Dimensions"
    let res = ta.push_char('d', now, None, items.iter().copied());
    assert_eq!(res, Some(2));
    assert_eq!(ta.buffer(), "d");

    // Typing 'o' within timeout builds "do" and matches "Doors"
    let res = ta.push_char('o', now, Some(2), items.iter().copied());
    assert_eq!(res, Some(3));
    assert_eq!(ta.buffer(), "do");
}

#[test]
fn type_ahead_repeated_char_cycling() {
    let mut ta = TypeAhead::new();
    let items = ["Layer 1", "Layer 2", "Lines", "Roof", "Walls"];
    let now = Instant::now();

    // First 'l' -> Layer 1 (index 0)
    let r1 = ta.push_char('l', now, None, items.iter().copied());
    assert_eq!(r1, Some(0));

    // Second 'l' -> cycles to Layer 2 (index 1)
    let r2 = ta.push_char('l', now, Some(0), items.iter().copied());
    assert_eq!(r2, Some(1));

    // Third 'l' -> cycles to Lines (index 2)
    let r3 = ta.push_char('l', now, Some(1), items.iter().copied());
    assert_eq!(r3, Some(2));

    // Fourth 'l' -> wraps back to Layer 1 (index 0)
    let r4 = ta.push_char('l', now, Some(2), items.iter().copied());
    assert_eq!(r4, Some(0));
}

#[test]
fn type_ahead_substring_fallback() {
    let mut ta = TypeAhead::new();
    let items = ["A-WALL-EXTR", "E-LITE-SWCH", "M-HVAC-DUCT"];
    let now = Instant::now();

    // Typing "lite" does not match any prefix, but matches substring of "E-LITE-SWCH"
    let mut res = None;
    for ch in "lite".chars() {
        res = ta.push_char(ch, now, None, items.iter().copied());
    }
    assert_eq!(res, Some(1));
}

#[test]
fn type_ahead_backspace() {
    let mut ta = TypeAhead::new();
    let items = ["Door 1", "Door 2", "Dimension", "Wall"];
    let now = Instant::now();

    ta.push_char('d', now, None, items.iter().copied());
    ta.push_char('o', now, Some(0), items.iter().copied());
    assert_eq!(ta.buffer(), "do");

    // Backspace removes 'o', leaves 'd'
    let res = ta.backspace(now, Some(0), items.iter().copied());
    assert_eq!(ta.buffer(), "d");
    assert_eq!(res, Some(0));

    // Backspace removes 'd', leaves empty buffer
    let res2 = ta.backspace(now, Some(0), items.iter().copied());
    assert_eq!(ta.buffer(), "");
    assert_eq!(res2, None);
}

#[test]
fn type_ahead_timeout_reset() {
    let mut ta = TypeAhead::new();
    let items = ["Doors", "Walls", "Windows"];
    let now = Instant::now();

    ta.push_char('d', now, None, items.iter().copied());
    assert_eq!(ta.buffer(), "d");

    // Typing after TIMEOUT resets the buffer to the new key
    let later = now + TypeAhead::TIMEOUT + Duration::from_millis(50);
    let res = ta.push_char('w', later, Some(0), items.iter().copied());
    assert_eq!(ta.buffer(), "w");
    assert_eq!(res, Some(1)); // "Walls"
}

#[test]
fn dropdown_list_sync_state_with_query() {
    use iced::widget::text;

    let el = |s: &'static str| -> Element<'static, i32> { text(s).into() };
    let rows = vec![
        DropdownRow::header(el("Section")),
        DropdownRow::item(el("Door"), "Door", 1),
        DropdownRow::item(el("Wall"), "Wall", 2),
        DropdownRow::item(el("Window"), "Window", 3),
    ];

    let list = DropdownList::new(rows)
        .query("wa")
        .select_first_by_default(true);

    let mut state = DropdownListState::default();
    list.sync_state(&mut state);

    // Header at index 0 is not selectable; "Wall" is at index 2, which matches "wa"
    assert_eq!(state.highlighted, Some(2));
    assert!(state.keyboard_active);
}

#[test]
fn dropdown_list_arrow_navigation_step() {
    use iced::widget::text;

    let el = |s: &'static str| -> Element<'static, i32> { text(s).into() };
    let rows = vec![
        DropdownRow::header(el("Section 1")),
        DropdownRow::item(el("Item 1"), "Item 1", 1),
        DropdownRow::item(el("Item 2"), "Item 2", 2),
        DropdownRow::header(el("Section 2")),
        DropdownRow::item(el("Item 3"), "Item 3", 3),
    ];

    let list = DropdownList::new(rows);

    // Next selectable after Item 2 (index 2) should skip header (index 3) and go to Item 3 (index 4)
    assert_eq!(list.next_selectable(Some(2)), Some(4));

    // Prev selectable before Item 3 (index 4) should skip header (index 3) and go to Item 2 (index 2)
    assert_eq!(list.prev_selectable(Some(4)), Some(2));

    // Wrapping: next selectable after Item 3 (index 4) wraps to Item 1 (index 1)
    assert_eq!(list.next_selectable(Some(4)), Some(1));

    // Wrapping: prev selectable before Item 1 (index 1) wraps to Item 3 (index 4)
    assert_eq!(list.prev_selectable(Some(1)), Some(4));
}
