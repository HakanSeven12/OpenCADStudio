use super::*;
use crate::app::QSelectMode;
use document::entities::{Circle, Line};
use document::types::Vector3;

fn app_with_objects() -> (OpenCADStudio, Vec<Handle>) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    for name in ["FAL-KULSO", "AJTO"] {
        let _ = app.tabs[i]
            .scene
            .session.document
            .layers
            .add(document::tables::Layer::new(name));
    }
    let mut handles = Vec::new();
    for (layer, circle) in [("FAL-KULSO", false), ("FAL-KULSO", true), ("AJTO", false)] {
        let mut entity = if circle {
            document::EntityType::Circle(Circle::new())
        } else {
            document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(1.0, 0.0, 0.0),
            ))
        };
        entity.common_mut().layer = layer.into();
        handles.push(app.tabs[i].scene.add_entity(entity));
    }
    (app, handles)
}

fn filter(app: &mut OpenCADStudio, msg: FilterMsg) {
    let _ = app.update(Message::FilterDialog(msg));
}

/// #2611: rows, a group, NOT, the live result and Select.
#[test]
fn filter_dialog_builds_a_filter_and_selects() {
    let (mut app, handles) = app_with_objects();
    let i = app.active_tab;
    filter(&mut app, FilterMsg::Open(None));
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    assert_eq!(state.live_count, 3, "an empty row matches everything");
    let row = FilterRow::Root(0);
    filter(
        &mut app,
        FilterMsg::Edit(row, FilterRowEdit::Property(Some("layer".into()))),
    );
    filter(
        &mut app,
        FilterMsg::Edit(row, FilterRowEdit::Value("FAL*".into())),
    );
    assert_eq!(app.dialogs.filter_dialog.as_ref().unwrap().live_count, 2);
    // ... and (Circle) negated: the line on FAL-KULSO only.
    filter(&mut app, FilterMsg::AddGroup);
    let in_group = FilterRow::Group(1, 0);
    filter(
        &mut app,
        FilterMsg::Edit(in_group, FilterRowEdit::Type(Some("Circle".into()))),
    );
    filter(
        &mut app,
        FilterMsg::Edit(in_group, FilterRowEdit::Not(true)),
    );
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    assert_eq!(state.live_count, 1);
    assert_eq!(state.by_type, [("Line".to_string(), 1)]);
    assert!(state.problem().is_none());
    filter(&mut app, FilterMsg::Show(true));
    assert_eq!(app.tabs[i].scene.hover_highlight_handles().len(), 1);
    filter(&mut app, FilterMsg::Apply);
    assert!(app.dialogs.filter_dialog.is_none());
    assert!(app.tabs[i].scene.hover_highlight_handles().is_empty());
    assert_eq!(app.tabs[i].scene.session.selection_set.selected.len(), 1);
    assert!(app.tabs[i].scene.session.selection_set.selected.contains(&handles[0]));
}

/// The From object tick list fills the editor's width up to the Live
/// result panel, and no row shows outside its scroll area.
#[test]
fn from_object_tick_list_fills_the_editor_width() {
    let (mut app, handles) = app_with_objects();
    let i = app.active_tab;
    filter(&mut app, FilterMsg::Open(None));
    filter(&mut app, FilterMsg::PickObject);
    let result = app.tabs[i]
        .active_cmd
        .as_mut()
        .expect("picking")
        .on_entity_pick(handles[0], glam::DVec3::ZERO);
    let _ = app.apply_cmd_result(result);
    let labels: Vec<String> = {
        let sample = app.dialogs.filter_dialog.as_ref().unwrap().sample.as_ref().unwrap();
        sample
            .rows
            .iter()
            .filter_map(|(c, _)| {
                c.property
                    .as_ref()
                    .map(|p| format!("{} = {}", p.label, c.value))
            })
            .collect()
    };
    assert!(!labels.is_empty());
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        iced::Size::new(1600.0, 900.0),
        // FILTER floats in a tool window of its own: its content is
        // what that window shows.
        app.filter_tool_content(
            app.dialogs.filter_dialog.as_ref().unwrap(),
            iced::Vector::ZERO,
        ),
    );
    let list = ui
        .find(iced::widget::Id::new(view::SAMPLE_LIST_ID))
        .expect("the tick list")
        .bounds();
    let live = ui.find("Live result").expect("the Live result panel").bounds();
    let gap = live.x - (list.x + list.width);
    assert!(
        gap < 40.0,
        "the tick list ends {gap} px before the Live result panel ({list:?}, {live:?})"
    );
    for label in &labels {
        if let Ok(target) = ui.find(label.as_str()) {
            if let Some(seen) = target.visible_bounds() {
                assert!(
                    seen.y >= list.y - 0.5 && seen.y + seen.height <= list.y + list.height + 0.5,
                    "{label} shows outside the list ({seen:?} vs {list:?})"
                );
            }
        }
    }
}

/// #2611: From object hides the dialog for a pick; the object's ticked
/// properties become rows, and a second type goes into its own group.
#[test]
fn from_object_rows_and_a_second_type_as_a_group() {
    let (mut app, handles) = app_with_objects();
    let i = app.active_tab;
    filter(&mut app, FilterMsg::Open(None));
    let pick = |app: &mut OpenCADStudio, handle| {
        filter(app, FilterMsg::PickObject);
        assert!(app.dialogs.filter_dialog.is_none(), "the dialog steps aside");
        let result = app.tabs[i]
            .active_cmd
            .as_mut()
            .expect("picking")
            .on_entity_pick(handle, glam::DVec3::ZERO);
        let _ = app.apply_cmd_result(result);
        assert!(app.tabs[i].active_cmd.is_none());
    };
    // The line on FAL-KULSO: type, layer, colour, linetype ticked.
    pick(&mut app, handles[0]);
    let sample = app.dialogs.filter_dialog.as_ref().unwrap().sample.as_ref().unwrap();
    assert_eq!(sample.type_name, "Line");
    let ticked = sample.rows.iter().filter(|(_, t)| *t).count();
    assert_eq!(ticked, 1 + crate::app::SAMPLE_TICKED_FIELDS.len());
    // The ticked rows are in the filter at once.
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    assert_eq!(state.filter.items.len(), ticked);
    filter(&mut app, FilterMsg::SampleDone);
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    assert!(state.sample.is_none());
    assert_eq!(state.filter.root, Match::All);
    assert_eq!(state.filter.items.len(), ticked);
    assert_eq!(state.live_count, 1, "the line on FAL-KULSO");
    // The circle: its own group, the filter now any of the two.
    pick(&mut app, handles[1]);
    filter(&mut app, FilterMsg::SampleDone);
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    assert_eq!(state.filter.root, Match::Any);
    assert_eq!(state.filter.items.len(), 2);
    assert!(state
        .filter
        .items
        .iter()
        .all(|item| matches!(item, Item::Group(_))));
    assert_eq!(state.live_count, 2);
    // Esc during a pick brings the dialog back as it was.
    filter(&mut app, FilterMsg::PickObject);
    let result = app.tabs[i].active_cmd.as_mut().unwrap().on_escape();
    let _ = app.apply_cmd_result(result);
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    assert!(state.sample.is_none());
    assert_eq!(state.live_count, 2);
}

/// Ticking a picked property adds its condition at once, unticking
/// takes it out; there is no "Add ticked conditions" step.
#[test]
fn ticking_a_picked_property_adds_and_removes_its_condition_live() {
    let (mut app, handles) = app_with_objects();
    let i = app.active_tab;
    filter(&mut app, FilterMsg::Open(None));
    filter(&mut app, FilterMsg::PickObject);
    let result = app.tabs[i]
        .active_cmd
        .as_mut()
        .expect("picking")
        .on_entity_pick(handles[0], glam::DVec3::ZERO);
    let _ = app.apply_cmd_result(result);
    let count = |app: &OpenCADStudio| {
        app.dialogs.filter_dialog.as_ref().unwrap().filter.items.len()
    };
    let ticked_rows = |app: &OpenCADStudio| {
        let sample = app.dialogs.filter_dialog.as_ref().unwrap().sample.as_ref().unwrap();
        sample.rows.iter().filter(|(_, t)| *t).count()
    };
    assert_eq!(count(&app), ticked_rows(&app));
    let before = count(&app);
    let index = {
        let sample = app.dialogs.filter_dialog.as_ref().unwrap().sample.as_ref().unwrap();
        sample.rows.iter().position(|(_, t)| !*t).expect("an unticked row")
    };
    filter(&mut app, FilterMsg::SampleToggle(index));
    assert_eq!(count(&app), before + 1, "ticking adds the row");
    filter(&mut app, FilterMsg::SampleToggle(index));
    assert_eq!(count(&app), before, "unticking removes it");
}

/// The tick list adds to the filter as it is now: a match mode set or a
/// saved filter loaded while it is open is not undone by the next tick.
#[test]
fn a_tick_keeps_the_match_mode_and_the_loaded_filter() {
    let (mut app, handles) = app_with_objects();
    let i = app.active_tab;
    filter(&mut app, FilterMsg::Open(None));
    let pick = |app: &mut OpenCADStudio, handle| {
        filter(app, FilterMsg::PickObject);
        let result = app.tabs[i]
            .active_cmd
            .as_mut()
            .expect("picking")
            .on_entity_pick(handle, glam::DVec3::ZERO);
        let _ = app.apply_cmd_result(result);
    };
    let state = |app: &OpenCADStudio| app.dialogs.filter_dialog.as_ref().unwrap().filter.clone();
    pick(&mut app, handles[0]);
    filter(&mut app, FilterMsg::Root(Match::Any));
    filter(&mut app, FilterMsg::SampleToggle(1));
    assert_eq!(state(&app).root, Match::Any, "over an empty filter");
    filter(&mut app, FilterMsg::SampleDone);

    // Another type cannot join "all of" with groups; it can after "any of".
    filter(&mut app, FilterMsg::AddGroup);
    filter(&mut app, FilterMsg::Root(Match::All));
    let groups = state(&app).items.len();
    pick(&mut app, handles[1]);
    assert_eq!(state(&app).items.len(), groups);
    filter(&mut app, FilterMsg::Root(Match::Any));
    assert_eq!(state(&app).root, Match::Any);
    assert_eq!(state(&app).items.len(), groups + 1, "the ticked rows join");
    filter(&mut app, FilterMsg::SaveAs(Some("two".into())));
    filter(&mut app, FilterMsg::Save);
    filter(&mut app, FilterMsg::SampleDone);

    // Loading a saved filter closes the list.
    filter(&mut app, FilterMsg::AddCondition(None));
    pick(&mut app, handles[0]);
    filter(&mut app, FilterMsg::Saved("two".into()));
    let loaded = state(&app);
    assert!(app.dialogs.filter_dialog.as_ref().unwrap().sample.is_none());
    filter(&mut app, FilterMsg::SampleToggle(1));
    assert!(state(&app) == loaded);
}

/// The dialog keeps its size while conditions and groups are
/// added and while the Live result changes (NOT -> "No match").
#[test]
fn the_dialog_keeps_its_size_as_the_filter_changes() {
    let (mut app, _handles) = app_with_objects();
    filter(&mut app, FilterMsg::Open(None));
    // From the top of the Live result panel to the footer buttons: the
    // dialog's height, whatever the screen position it is centred at.
    let height = |app: &OpenCADStudio| {
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(1600.0, 900.0),
            // FILTER floats in a tool window of its own: its content is
            // what that window shows.
            app.filter_tool_content(app.dialogs.filter_dialog.as_ref().unwrap(), iced::Vector::ZERO),
        );
        let top = ui.find("Live result").expect("the Live result panel").bounds();
        let foot = ui.find("Cancel").expect("the footer").bounds();
        foot.y - top.y
    };
    let first = height(&app);
    for _ in 0..4 {
        filter(&mut app, FilterMsg::AddCondition(None));
    }
    filter(&mut app, FilterMsg::AddGroup);
    let many = height(&app);
    assert!(
        (many - first).abs() < 0.5,
        "adding rows moved the footer: {first} -> {many}"
    );
    filter(
        &mut app,
        FilterMsg::Edit(FilterRow::Root(0), FilterRowEdit::Not(true)),
    );
    assert_eq!(app.dialogs.filter_dialog.as_ref().unwrap().live_count, 0);
    let none = height(&app);
    assert!(
        (none - first).abs() < 0.5,
        "NOT (no match) moved the footer: {first} -> {none}"
    );
}

/// Narrowing the floating FILTER window must not clip the Search in
/// buttons (Current space / Selection / Window); they wrap to a second row.
#[test]
fn the_search_in_buttons_stay_inside_a_narrow_window() {
    let (mut app, _handles) = app_with_objects();
    filter(&mut app, FilterMsg::Open(None));
    let _one = crate::headless_ui_lock();
    let labels = ["Selection", "Window…"];
    let sizes = |width: f32| {
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(width, 900.0),
            app.filter_tool_content(app.dialogs.filter_dialog.as_ref().unwrap(), iced::Vector::ZERO),
        );
        labels.map(|label| {
            ui.find(label).unwrap_or_else(|_| panic!("{label} is shown")).bounds()
        })
    };
    let wide = sizes(1600.0);
    let width = 420.0_f32;
    for (label, (b, w)) in labels.iter().zip(sizes(width).iter().zip(wide.iter())) {
        assert!(
            b.x + b.width <= width + 0.5,
            "{label} is clipped by the narrow window: {b:?} in {width} px"
        );
        assert!(
            (b.width - w.width).abs() < 0.5 && (b.height - w.height).abs() < 0.5,
            "{label} is squeezed by the narrow window: {b:?} instead of {w:?}"
        );
    }
}

#[test]
fn a_sample_of_the_same_type_adds_rows_without_repeats() {
    let row = |field: &str, value: &str| Condition {
        type_filter: Some("Line".into()),
        property: Some(field.into()),
        value: value.into(),
        ..Default::default()
    };
    let mut filter = Filter {
        root: Match::All,
        items: vec![Item::Condition(row("layer", "A"))],
    };
    add_sample(&mut filter, vec![row("layer", "A"), row("color", "1")]);
    assert_eq!(filter.root, Match::All);
    assert_eq!(filter.items.len(), 2);
    // An untyped row of the user's stays beside a typed sample.
    let mut filter = Filter {
        root: Match::All,
        items: vec![Item::Condition(Condition {
            property: Some("layer".into()),
            value: "A*".into(),
            ..Default::default()
        })],
    };
    add_sample(&mut filter, vec![row("color", "1")]);
    assert_eq!(filter.items.len(), 2);
    assert_eq!(filter.root, Match::All);
}

/// #2610 (F2): the layer filter editor works on layer properties only:
/// rows start on the name, the linetype list has no ByLayer, From layer
/// ticks the name and the colour, each layer found says why, and its
/// layers open in FILTER for their objects.
#[test]
fn layer_filter_editor_as_in_the_mockup() {
    let (mut app, _) = app_with_objects();
    app.filter_open_layers(
        String::new(),
        Filter {
            root: Match::All,
            items: vec![Item::Condition(Condition::default())],
        },
    );
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    let first = state.condition(FilterRow::Root(0)).unwrap();
    assert_eq!(
        first.property.as_deref(),
        Some("name"),
        "no type row over layers"
    );
    let linetypes = state
        .properties_for(None)
        .iter()
        .find_map(|p| match &p.editor {
            crate::app::QSelectValueEditor::Choice(o) if p.field == "linetype" => {
                Some(o.clone())
            }
            _ => None,
        })
        .unwrap();
    assert!(!linetypes.iter().any(|l| l.eq_ignore_ascii_case("ByLayer")));
    filter(&mut app, FilterMsg::AddCondition(None));
    let added = app
        .dialogs.filter_dialog
        .as_ref()
        .unwrap()
        .condition(FilterRow::Root(1))
        .cloned();
    assert_eq!(added.unwrap().property.as_deref(), Some("name"));
    filter(
        &mut app,
        FilterMsg::Edit(FilterRow::Root(1), FilterRowEdit::Remove),
    );
    // From layer: name and colour ticked.
    filter(&mut app, FilterMsg::FromLayer("FAL-KULSO".into()));
    let sample = app.dialogs.filter_dialog.as_ref().unwrap().sample.as_ref().unwrap();
    let ticked: Vec<&str> = sample
        .rows
        .iter()
        .filter(|(_, t)| *t)
        .filter_map(|(c, _)| c.property.as_ref().map(|p| p.field.as_str()))
        .collect();
    assert_eq!(ticked, ["name", "color"]);
    // The ticked rows are in the filter at once; untick them again so the
    // plot condition below stands alone.
    let on: Vec<usize> = sample
        .rows
        .iter()
        .enumerate()
        .filter(|(_, (_, t))| *t)
        .map(|(n, _)| n)
        .collect();
    for n in on {
        filter(&mut app, FilterMsg::SampleToggle(n));
    }
    filter(&mut app, FilterMsg::SampleDone);
    // Plot = Yes: each layer found says so.
    filter(
        &mut app,
        FilterMsg::Edit(
            FilterRow::Root(0),
            FilterRowEdit::Property(Some("plot".into())),
        ),
    );
    filter(
        &mut app,
        FilterMsg::Edit(FilterRow::Root(0), FilterRowEdit::Value("1".into())),
    );
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    assert!(state.live_count >= 2);
    assert!(state.layer_reasons.iter().all(|r| r.contains(':')));
    // Their objects in FILTER.
    filter(&mut app, FilterMsg::ObjectsOnLayers);
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    assert!(state.layer_filter.is_none());
    assert_eq!(state.live_count, 3, "every object sits on a plotted layer");
}

#[test]
fn counts_keep_their_thousands_apart() {
    use crate::ui::live_result::fmt_count;
    assert_eq!(fmt_count(312), "312");
    assert_eq!(fmt_count(3997), "3\u{2009}997");
    assert_eq!(fmt_count(1234567), "1\u{2009}234\u{2009}567");
}

/// #2611 (J5): Window… steps aside for a pick; the objects picked become
/// the selection searched; Esc brings the dialog back as it was.
#[test]
fn window_scope_in_quick_select_and_filter() {
    let (mut app, handles) = app_with_objects();
    let i = app.active_tab;
    let pick = |app: &mut OpenCADStudio, picked: &[Handle]| {
        for h in picked {
            app.tabs[i].scene.select_entity(*h, false);
        }
        let command = app.tabs[i].active_cmd.as_mut().expect("picking");
        // Picks add up until Enter.
        let more = command.selection_gathering_mut().map_or(crate::command::CmdResult::Cancel, |cap| cap.on_selection_complete(picked.to_vec()));
        assert!(matches!(more, crate::command::CmdResult::NeedPoint));
        let result = command.on_enter();
        let _ = app.apply_cmd_result(result);
    };
    let _ = app.update(Message::QSelect(QSelectMsg::Open));
    let _ = app.update(Message::QSelect(QSelectMsg::Window));
    assert!(app.dialogs.qselect.is_none(), "Quick Select steps aside");
    pick(&mut app, &handles[..2]);
    let state = app.dialogs.qselect.as_ref().expect("back");
    assert_eq!(state.scope, QSelectScope::CurrentSelection);
    let _ = app.update(Message::QSelect(QSelectMsg::Close));
    // FILTER: Esc leaves the scope alone.
    app.tabs[i].scene.session.deselect_all();
    filter(&mut app, FilterMsg::Open(None));
    filter(&mut app, FilterMsg::Window);
    assert!(app.dialogs.filter_dialog.is_none());
    let result = app.tabs[i].active_cmd.as_mut().unwrap().on_escape();
    let _ = app.apply_cmd_result(result);
    assert_eq!(
        app.dialogs.filter_dialog.as_ref().unwrap().scope,
        QSelectScope::CurrentSpace
    );
    filter(&mut app, FilterMsg::Window);
    pick(&mut app, &handles[2..]);
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    assert_eq!(state.scope, QSelectScope::CurrentSelection);
    assert_eq!(state.candidate_count, 1);
}

/// #2611 (J5): saved filters go to a file and come back into a drawing.
#[test]
fn saved_filters_export_and_import() {
    let (mut app, _) = app_with_objects();
    let i = app.active_tab;
    filter(&mut app, FilterMsg::Open(None));
    filter(
        &mut app,
        FilterMsg::Edit(
            FilterRow::Root(0),
            FilterRowEdit::Type(Some("Circle".into())),
        ),
    );
    filter(&mut app, FilterMsg::SaveAs(Some("Circles".into())));
    filter(&mut app, FilterMsg::SaveAsCommit);
    let path =
        std::env::temp_dir().join(format!("ocs-filters-{}.ocsfilter", std::process::id()));
    filter(&mut app, FilterMsg::ExportTo(path.clone()));
    filter(&mut app, FilterMsg::DeleteSaved);
    assert!(app.saved_filter_names(i).is_empty());
    let task = app.update(Message::FilterDialog(FilterMsg::ImportFrom(path.clone())));
    app.drive_headless_task(task).expect("the read task");
    assert_eq!(app.saved_filter_names(i), ["Circles"]);
    let _ = std::fs::remove_file(path);
}

/// Import reads the file on a worker: nothing is stored during the
/// read; a result for a replaced drawing is dropped; a reader that
/// panics gives an error.
#[test]
fn saved_filters_import_reads_on_a_worker() {
    let (mut app, _) = app_with_objects();
    let i = app.active_tab;
    filter(&mut app, FilterMsg::Open(None));
    filter(
        &mut app,
        FilterMsg::Edit(
            FilterRow::Root(0),
            FilterRowEdit::Type(Some("Circle".into())),
        ),
    );
    filter(&mut app, FilterMsg::SaveAs(Some("Circles".into())));
    filter(&mut app, FilterMsg::SaveAsCommit);
    let path = std::env::temp_dir().join(format!(
        "ocs-filters-worker-{}.ocsfilter",
        std::process::id()
    ));
    filter(&mut app, FilterMsg::ExportTo(path.clone()));
    filter(&mut app, FilterMsg::DeleteSaved);

    let task = app.update(Message::FilterDialog(FilterMsg::ImportFrom(path.clone())));
    assert!(
        app.saved_filter_names(i).is_empty(),
        "nothing during the read"
    );
    app.tabs[i].document_generation += 1;
    app.drive_headless_task(task).expect("the read task");
    assert!(
        app.saved_filter_names(i).is_empty(),
        "dropped for a replaced drawing"
    );
    assert!(app
        .command_line
        .history_plain_text()
        .contains("was replaced or cleared"));

    let task = app.import_saved_filters_with(&path, |_| panic!("a reader bug"));
    app.drive_headless_task(task).expect("the read task");
    assert_eq!(
        app.command_line.last_error.as_deref(),
        Some("FILTER failed: a reader bug")
    );
    assert!(app.saved_filter_names(i).is_empty());
    let _ = std::fs::remove_file(path);
}

/// Quick Select's "Advanced…" carries its conditions over: two types
/// become two groups under "any", and the count is the same.
#[test]
fn advanced_carries_quick_select_over() {
    let (mut app, _) = app_with_objects();
    let _ = app.update(Message::QSelect(QSelectMsg::Open));
    let _ = app.update(Message::QSelect(QSelectMsg::SetScope(QSelectScope::CurrentSpace)));
    let _ = app.update(Message::QSelect(QSelectMsg::SetType(Some("Line".into()))));
    let _ = app.update(Message::QSelect(QSelectMsg::AddCondition));
    let _ = app.update(Message::QSelect(QSelectMsg::SetType(Some("Circle".into()))));
    let _ = app.update(Message::QSelect(QSelectMsg::AddCondition));
    let _ = app.update(Message::QSelect(QSelectMsg::SetMode(QSelectMode::Include)));
    let quick = app.dialogs.qselect.as_ref().unwrap().live_count;
    // Quick Select's live line counts each type (#2611 mockup).
    let by_type = &app.dialogs.qselect.as_ref().unwrap().live_by_type;
    assert_eq!(by_type.len(), 2);
    assert_eq!(by_type.iter().map(|(_, n)| n).sum::<usize>(), quick);
    let _ = app.update(Message::QSelect(QSelectMsg::Advanced));
    assert!(app.dialogs.qselect.is_none());
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    assert_eq!(state.filter.root, Match::Any);
    assert_eq!(state.filter.items.len(), 2);
    assert_eq!(state.live_count, quick);
    assert_eq!(state.live_count, 3);
}

/// #2611: a filter saved from the dialog lives in the drawing, loads
/// back, runs as `FILTER <name>` and shows in the right-click menu.
#[test]
fn saved_filters_from_the_dialog() {
    let (mut app, _) = app_with_objects();
    let i = app.active_tab;
    filter(&mut app, FilterMsg::Open(None));
    let row = FilterRow::Root(0);
    filter(
        &mut app,
        FilterMsg::Edit(row, FilterRowEdit::Type(Some("Circle".into()))),
    );
    // Save with nothing loaded asks for a name first.
    filter(&mut app, FilterMsg::Save);
    assert_eq!(
        app.dialogs.filter_dialog.as_ref().unwrap().save_as.as_deref(),
        Some("")
    );
    filter(&mut app, FilterMsg::SaveAs(Some("Circles".into())));
    filter(&mut app, FilterMsg::SaveAsCommit);
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    assert_eq!(state.saved, ["Circles"]);
    assert_eq!(state.saved_name.as_deref(), Some("Circles"));
    filter(&mut app, FilterMsg::Close);

    // Back in a fresh dialog it loads; from the command line it applies.
    filter(&mut app, FilterMsg::Open(None));
    filter(&mut app, FilterMsg::Saved("circles".into()));
    assert_eq!(app.dialogs.filter_dialog.as_ref().unwrap().live_count, 1);
    filter(&mut app, FilterMsg::Close);
    let _ = app.update(Message::Command("FILTER Circles".into()));
    assert_eq!(app.tabs[i].scene.session.selection_set.selected.len(), 1);
    let menu = app.context_menu_context();
    let crate::ui::popup::context_menu::MenuContext::Idle { saved_filters, .. } = menu else {
        panic!("an idle right-click menu");
    };
    assert_eq!(saved_filters, ["Circles"]);

    filter(&mut app, FilterMsg::Open(None));
    filter(&mut app, FilterMsg::Saved("Circles".into()));
    filter(&mut app, FilterMsg::DeleteSaved);
    assert!(app.saved_filter_names(i).is_empty());
}

/// A typed new name plus Save creates a filter, editing a
/// loaded one marks it and Save overwrites, Save as copy duplicates, and
/// "(new filter)" is the start state.
#[test]
fn the_saved_name_is_edited_in_place() {
    let (mut app, _) = app_with_objects();
    let i = app.active_tab;
    filter(&mut app, FilterMsg::Open(None));
    filter(
        &mut app,
        FilterMsg::Edit(FilterRow::Root(0), FilterRowEdit::Type(Some("Circle".into()))),
    );
    // A new name typed, then Save: a filter is created.
    filter(&mut app, FilterMsg::SaveAs(Some("Circles".into())));
    filter(&mut app, FilterMsg::Save);
    assert_eq!(app.saved_filter_names(i), ["Circles"]);
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    assert_eq!(state.saved_name.as_deref(), Some("Circles"));
    assert_eq!(state.saved_snapshot.as_ref(), Some(&state.filter), "clean after Save");
    // An edit marks it ("name *"); Save overwrites without a new entry.
    filter(&mut app, FilterMsg::AddCondition(None));
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    assert_ne!(state.saved_snapshot.as_ref(), Some(&state.filter), "edited");
    filter(&mut app, FilterMsg::Save);
    assert_eq!(app.saved_filter_names(i), ["Circles"]);
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    assert_eq!(state.saved_snapshot.as_ref(), Some(&state.filter));
    // Save as copy duplicates under a new name.
    filter(&mut app, FilterMsg::SaveCopy);
    assert_eq!(app.saved_filter_names(i).len(), 2);
    // The start state forgets the name.
    filter(&mut app, FilterMsg::NewFilter);
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    assert!(state.saved_name.is_none() && state.saved_snapshot.is_none());
}

/// #2611: 'FILTER inside ERASE's "Select objects:" works for ERASE, hands
/// it what it finds, and Cancel leaves ERASE as it was.
#[test]
fn transparent_filter_works_for_the_running_command() {
    let (mut app, handles) = app_with_objects();
    let i = app.active_tab;
    app.command_line.last_error = None;
    let _ = app.run_command_line("'FILTER");
    assert!(app.dialogs.filter_dialog.is_none());
    assert!(
        app.command_line.last_error.is_some(),
        "no command asks for objects"
    );

    let _ = app.run_command_line("ERASE");
    assert!(app.tabs[i]
        .active_cmd
        .as_ref()
        .is_some_and(|cmd| cmd.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())));
    let _ = app.run_command_line("'FILTER");
    let state = app.dialogs.filter_dialog.as_ref().expect("FILTER opens for ERASE");
    assert_eq!(state.for_command.as_deref(), Some("ERASE"));
    assert!(app.tabs[i].active_cmd.is_none(), "ERASE waits");
    // Cancel: ERASE goes on with nothing picked.
    filter(&mut app, FilterMsg::Close);
    assert!(app.tabs[i].active_cmd.is_some());
    assert!(app.tabs[i].scene.session.selection_set.selected.is_empty());

    let _ = app.run_command_line("'FILTER");
    let row = FilterRow::Root(0);
    filter(
        &mut app,
        FilterMsg::Edit(row, FilterRowEdit::Type(Some("Circle".into()))),
    );
    filter(&mut app, FilterMsg::Apply);
    assert!(app.dialogs.filter_dialog.is_none());
    assert!(app.tabs[i].active_cmd.is_some(), "ERASE is back");
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Finalize));
    let doc = &app.tabs[i].scene.session.document;
    assert!(doc.get_entity(handles[1]).is_none(), "the circle is erased");
    assert!(doc.get_entity(handles[0]).is_some() && doc.get_entity(handles[2]).is_some());
}

#[test]
fn a_number_property_needs_a_number() {
    let (mut app, _) = app_with_objects();
    filter(&mut app, FilterMsg::Open(None));
    let row = FilterRow::Root(0);
    filter(
        &mut app,
        FilterMsg::Edit(row, FilterRowEdit::Type(Some("Circle".into()))),
    );
    filter(
        &mut app,
        FilterMsg::Edit(row, FilterRowEdit::Property(Some("radius".into()))),
    );
    filter(
        &mut app,
        FilterMsg::Edit(row, FilterRowEdit::Value("big".into())),
    );
    assert!(app.dialogs.filter_dialog.as_ref().unwrap().problem().is_some());
    filter(
        &mut app,
        FilterMsg::Edit(row, FilterRowEdit::Value("1".into())),
    );
    assert!(app.dialogs.filter_dialog.as_ref().unwrap().problem().is_none());
}
