//! Actions that follow one another in the order their chain names.

use super::*;

/// The member starts at centre (4,3) with radius 2; the parameter is ten units
/// long and is driven to twenty, so the move shifts ten and the scale doubles.
fn chained_outcome(move_names_scale: bool, scale_names_move: bool) -> (DVec3, f64) {
    let (mut doc, def, parameter, member, move_action, scale_action) = chained_pair();
    if move_names_scale {
        chain_after(&mut doc, move_action, scale_action);
    }
    if scale_names_move {
        chain_after(&mut doc, scale_action, move_action);
    }
    drive(&mut doc, def, parameter, member)
}

/// An action that names a follow-up action is a chain, and the chain says which
/// action's effect the next one works on: running them the other way round gives
/// different geometry. A parameter that declares its actions chained has to
/// evaluate rather than be refused, because that declaration is the only record
/// of the order the operator chose.
#[test]
fn a_chained_parameter_runs_its_actions_in_the_order_the_chain_names() {
    let chained = chained_outcome(true, false);
    let built_in_order = chained_outcome(false, false);
    let reversed = chained_outcome(false, true);
    assert_eq!(
        built_in_order,
        (DVec3::new(28., 6., 0.), 4.),
        "move then scale doubles the member where the move left it"
    );
    assert_eq!(
        chained, built_in_order,
        "a chain that names the order the actions were built in asks for nothing else"
    );
    assert_eq!(
        reversed,
        (DVec3::new(18., 6., 0.), 4.),
        "chained the other way round, the scale runs first and the move carries the doubled member"
    );
}

/// A chain names its follow-up by the node the evaluation graph gives that action,
/// which is the identity a saved file carries, rather than by the object's address
/// in this document. A name that is only an address is a chain this definition
/// cannot resolve, so it says which.
#[test]
fn a_chain_names_the_graph_node_rather_than_the_object_address() {
    let (mut doc, def, parameter, _member, move_action, scale_action) = chained_pair();
    let address = scale_action.value() as i32;
    assert_ne!(
        address,
        chain_id(&doc, scale_action),
        "the graph gives this action a node of its own"
    );
    action_object_mut(&mut doc, move_action).action_ids = vec![address];
    let baseline = doc.clone();
    let error = evaluate(&mut doc, &baseline, def, parameter, DVec3::new(20., 0., 0.)).unwrap_err();
    assert_eq!(error, "An action chain names an object outside this block.");
}

#[test]
fn an_action_can_retain_a_block_element_tag_alongside_its_follow_up() {
    let (mut doc, def, parameter, member, move_action, scale_action) = chained_pair();
    let tagged = authoring::members(&doc, def)
        .into_iter()
        .find(|handle| *handle != member)
        .unwrap();
    let tag = 6300;
    authoring::set_entity_tag(&mut doc, tagged, authoring::element_tag(tag, tagged));
    let move_id = chain_id(&doc, move_action);
    action_object_mut(&mut doc, scale_action).action_ids = vec![tag, move_id];

    assert_eq!(
        drive(&mut doc, def, parameter, member),
        (DVec3::new(18., 6., 0.), 4.)
    );
    assert_eq!(
        super::chain::labels(&doc, def, scale_action),
        Some(vec!["Move".into()])
    );
    assert_eq!(action_object(&doc, scale_action).action_ids, [tag, move_id]);
}

/// A chain is a record in the file rather than a fact about the document that
/// wrote it: written to both formats and read back, the same two actions still run
/// in the order the chain names, because the graph node each action is known by
/// comes back with it.
#[test]
fn a_chain_keeps_its_order_through_the_saved_file() {
    let (mut doc, def, parameter, member, move_action, scale_action) = chained_pair();
    chain_after(&mut doc, scale_action, move_action);
    let files = [
        DxfReader::from_reader(Cursor::new(DxfWriter::new(&doc).write_to_vec().unwrap()))
            .unwrap()
            .read()
            .unwrap(),
        DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
            .read()
            .unwrap(),
    ];
    for mut reopened in files {
        let saved = actions(&reopened, def)
            .into_iter()
            .find(|(handle, _, _, _)| *handle == scale_action)
            .map(|(_, action, _, _)| action.action_ids.clone())
            .expect("the scale action came back with the definition");
        assert_eq!(
            saved,
            vec![chain_id(&reopened, move_action)],
            "the saved chain names the follow-up by the node it keeps"
        );
        assert_eq!(
            drive(&mut reopened, def, parameter, member),
            (DVec3::new(18., 6., 0.), 4.),
            "the chain read back from the file still runs the scale before the move"
        );
    }
}

/// A file that carries no evaluation expression leaves every action at node 0,
/// which is the id for "no node" rather than one two chains could both answer to.
/// With nothing to name, the actions keep the order the graph lists; a chain is
/// not the only thing a definition has to evaluate.
#[test]
fn actions_that_carry_no_evaluation_node_still_run_in_the_graph_order() {
    let (mut doc, def, parameter, member, move_action, scale_action) = chained_pair();
    set_chain_id(&mut doc, move_action, 0);
    set_chain_id(&mut doc, scale_action, 0);
    assert_eq!(
        drive(&mut doc, def, parameter, member),
        (DVec3::new(28., 6., 0.), 4.),
        "the move still runs before the scale, in the order the graph lists them"
    );
}

/// Two actions that answer to the same node make the chain ambiguous: naming that
/// node does not say which action runs next, so it says which rather than picking.
#[test]
fn a_chain_that_two_actions_answer_to_is_refused() {
    let (mut doc, def, parameter, _member, move_action, scale_action) = chained_pair();
    let shared = chain_id(&doc, move_action);
    set_chain_id(&mut doc, scale_action, shared);
    chain_after(&mut doc, move_action, scale_action);
    let baseline = doc.clone();
    let error = evaluate(&mut doc, &baseline, def, parameter, DVec3::new(20., 0., 0.)).unwrap_err();
    assert_eq!(error, "An action chain names more than one action.");
}

#[test]
fn array_and_scale_use_the_authored_order_after_reload() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let scale = add_action(&mut doc, def, parameter, handles[1], Kind::Scale);
    let array = create_array(
        &mut doc,
        def,
        parameter,
        &[handles[1]],
        DVec3::ZERO,
        10.,
        1.,
    )
    .unwrap();
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    for (head, next, expected) in [
        (scale, array, [8., 18.]),
        (array, scale, [8., 28.]),
    ] {
        let mut authored = doc.clone();
        let name = action_object(&authored, next).element.name.clone();
        assert!(super::chain::set_by_name(&mut authored, def, head, &name).unwrap());
        for extension in ["dwg", "dxf"] {
            let bytes = crate::io::save_to_bytes(&authored, extension, authored.version).unwrap();
            let reopened =
                crate::io::load_bytes(&format!("array-chain.{extension}"), bytes).unwrap();
            let evaluated = instance::evaluate(&reopened, insert, parameter, DVec3::X * 20.)
                .unwrap()
                .unwrap();
            let EntityType::Insert(reference) = evaluated.get_entity(insert).unwrap() else {
                panic!()
            };
            let mut positions: Vec<_> = evaluated
                .entities_in_block(&reference.block_name)
                .filter_map(|entity| match entity {
                    EntityType::Circle(circle) => {
                        assert_eq!(circle.center.y, 6.);
                        assert_eq!(circle.radius, 4.);
                        Some(circle.center.x)
                    }
                    _ => None,
                })
                .collect();
            positions.sort_by(f64::total_cmp);
            assert_eq!(positions, expected);
            let refreshed = instance::refresh(&evaluated, def).unwrap();
            assert_eq!(
                refreshed
                    .block_records
                    .get(&reference.block_name)
                    .unwrap()
                    .entity_handles,
                evaluated
                    .block_records
                    .get(&reference.block_name)
                    .unwrap()
                    .entity_handles
            );
        }
    }
}

/// A chain the evaluator could not run is not a chain the operator can write, so
/// the shapes the order refuses are refused here too, and the record is left as it
/// was. An action without a graph node cannot be named as a follow-up.
#[test]
fn a_chain_refuses_an_unnamed_node_and_can_join_an_existing_sequence() {
    let (mut doc, def, parameter, member, move_action, scale_action) = chained_pair();
    let scale_node = chain_id(&doc, scale_action);
    set_chain_id(&mut doc, scale_action, 0);
    assert_eq!(
        super::chain::set(&mut doc, def, move_action, Some(scale_action)).unwrap_err(),
        "Select a follow-up action the evaluation graph names."
    );
    set_chain_id(&mut doc, scale_action, scale_node);
    assert!(super::chain::set(&mut doc, def, move_action, Some(scale_action)).unwrap());
    let extra = add_action(&mut doc, def, parameter, member, Kind::Move);
    assert!(super::chain::set(&mut doc, def, extra, Some(scale_action)).unwrap());
    assert_eq!(
        drive(&mut doc, def, parameter, member),
        (DVec3::new(48., 6., 0.), 4.)
    );
}

#[test]
fn stretch_and_scale_follow_the_authored_order_with_frozen_vertices() {
    let (mut doc, def, targets, parameter, stretch) = stretch_fixture();
    let scale = add_action(&mut doc, def, parameter, targets[0], Kind::Scale);
    let driver = all_parameters(&doc, def)
        .into_iter()
        .find(|p| p.handle == parameter)
        .unwrap()
        .id;
    action_object_mut(&mut doc, stretch).action_ids = vec![driver];
    for (head, next, expected_end) in [(stretch, scale, 40.), (scale, stretch, 30.)] {
        let mut authored = doc.clone();
        let name = action_object(&authored, next).element.name.clone();
        assert!(super::chain::set_by_name(&mut authored, def, head, &name).unwrap());
        assert_eq!(
            action_object(&authored, stretch).action_ids.first(),
            Some(&driver)
        );
        let mut evaluated = authored.clone();
        evaluate(&mut evaluated, &authored, def, parameter, DVec3::X * 20.).unwrap();
        let EntityType::Line(line) = evaluated.get_entity(targets[0]).unwrap() else {
            panic!()
        };
        assert_eq!(line.start, Vector3::ZERO);
        assert_eq!(line.end, Vector3::UNIT_X * expected_end);
    }
}

/// Naming a follow-up action is the authoring route to the order: what it writes
/// is the same chain a saved file carries, so it has to give the same geometry.
#[test]
fn naming_a_follow_up_action_reorders_the_actions_the_way_the_operator_chose() {
    let (mut doc, def, parameter, member, move_action, scale_action) = chained_pair();
    assert!(super::chain::set(&mut doc, def, scale_action, Some(move_action)).unwrap());
    assert_eq!(
        actions(&doc, def)
            .into_iter()
            .find(|(handle, ..)| *handle == scale_action)
            .unwrap()
            .1
            .action_ids,
        vec![chain_id(&doc, move_action)],
        "the chain names the follow-up by the node the graph gives it"
    );
    let staged = doc.clone();
    assert_eq!(
        drive(&mut doc, def, parameter, member),
        (DVec3::new(18., 6., 0.), 4.),
        "the chained scale runs before the move it hands its result to"
    );
    let mut cleared = staged;
    assert!(super::chain::set(&mut cleared, def, scale_action, None).unwrap());
    assert_eq!(
        drive(&mut cleared, def, parameter, member),
        (DVec3::new(28., 6., 0.), 4.),
        "clearing the chain hands the order back to the graph"
    );
}

/// A chain is a name inside one definition, so the shapes that could not be
/// resolved are refused where the operator writes them rather than at evaluation,
/// and a refusal leaves the action's own chain list alone.
#[test]
fn an_action_chains_only_to_another_action_of_the_same_definition() {
    let (mut doc, def, _parameter, _member, move_action, scale_action) = chained_pair();
    assert_eq!(
        super::chain::set(&mut doc, def, move_action, Some(Handle::NULL)).unwrap_err(),
        "Select a follow-up action belonging to the active block definition."
    );
    assert_eq!(
        super::chain::set(&mut doc, def, move_action, Some(move_action)).unwrap_err(),
        "An action cannot chain to itself."
    );
    assert_eq!(
        super::chain::set(&mut doc, def, Handle::NULL, Some(scale_action)).unwrap_err(),
        "Select an action belonging to the active block definition."
    );
    assert!(
        actions(&doc, def)
            .into_iter()
            .find(|(handle, ..)| *handle == move_action)
            .unwrap()
            .1
            .action_ids
            .is_empty(),
        "a refused chain leaves nothing half written"
    );
}

/// Two actions that chain each other have no first action, so there is no order
/// for the chains to decide. Evaluating them is still well defined: the pair
/// keeps the order the evaluation graph lists instead of hanging on a loop.
#[test]
fn actions_that_chain_each_other_keep_the_order_the_graph_lists() {
    assert_eq!(
        chained_outcome(true, true),
        chained_outcome(false, false),
        "a chain that loops back on itself has no head, so nothing is reordered"
    );
}

#[test]
fn a_retained_loop_releases_its_exits_in_order_before_their_join() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let member = handles[1];
    let join = add_action(&mut doc, def, parameter, member, Kind::Move);
    let move_exit = add_action(&mut doc, def, parameter, member, Kind::Move);
    let scale_exit = add_action(&mut doc, def, parameter, member, Kind::Scale);
    let first = add_action(&mut doc, def, parameter, member, Kind::Move);
    let second = add_action(&mut doc, def, parameter, member, Kind::Move);
    let independent = add_action(&mut doc, def, parameter, member, Kind::Move);
    chain_names(&mut doc, first, &[second, scale_exit, move_exit]);
    chain_after(&mut doc, second, first);
    chain_after(&mut doc, independent, scale_exit);
    chain_after(&mut doc, scale_exit, join);
    chain_after(&mut doc, move_exit, join);
    for extension in ["dwg", "dxf"] {
        let bytes = crate::io::save_to_bytes(&doc, extension, doc.version).unwrap();
        let mut reopened =
            crate::io::load_bytes(&format!("cycle-exits.{extension}"), bytes).unwrap();
        assert_eq!(
            drive(&mut reopened, def, parameter, member),
            (DVec3::new(88., 6., 0.), 4.)
        );
    }
}

#[test]
fn independent_retained_loops_keep_their_interleaved_graph_order() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let member = handles[1];
    let a = add_action(&mut doc, def, parameter, member, Kind::Move);
    let b = add_action(&mut doc, def, parameter, member, Kind::Scale);
    let c = add_action(&mut doc, def, parameter, member, Kind::Move);
    let d = add_action(&mut doc, def, parameter, member, Kind::Scale);
    chain_after(&mut doc, a, c);
    chain_after(&mut doc, c, a);
    chain_after(&mut doc, b, d);
    chain_after(&mut doc, d, b);
    assert_eq!(
        drive(&mut doc, def, parameter, member),
        (DVec3::new(76., 12., 0.), 8.)
    );
}

/// A shared follow-up sees the effects of both predecessors, once.
#[test]
fn two_chains_join_before_applying_their_shared_follow_up_once() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let first_move = add_action(&mut doc, def, parameter, handles[1], Kind::Move);
    let second_move = add_action(&mut doc, def, parameter, handles[1], Kind::Move);
    let scale_action = add_action(&mut doc, def, parameter, handles[1], Kind::Scale);
    mark_chained(&mut doc, parameter);
    chain_after(&mut doc, first_move, scale_action);
    chain_after(&mut doc, second_move, scale_action);
    assert_eq!(
        drive(&mut doc, def, parameter, handles[1]),
        (DVec3::new(48., 6., 0.), 4.)
    );
}

#[test]
fn nested_arrays_reserve_the_full_copy_budget_atomically() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let first = create_array(&mut doc, def, parameter, &[handles[1]], DVec3::ZERO, 1., 1.).unwrap();
    let second =
        create_array(&mut doc, def, parameter, &[handles[1]], DVec3::ZERO, 2., 1.).unwrap();
    chain_after(&mut doc, first, second);
    let baseline = doc.clone();
    assert_eq!(
        evaluate(&mut doc, &baseline, def, parameter, DVec3::X * 1_000.),
        Err(super::array::LIMIT_ERROR)
    );
    assert_eq!(doc, baseline);
}

/// Sibling actions use the stored list order when both become eligible.
#[test]
fn retained_follow_up_branches_run_in_list_order_after_reload() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let head = add_action(&mut doc, def, parameter, handles[1], Kind::Move);
    let first = add_action(&mut doc, def, parameter, handles[1], Kind::Move);
    let second = add_action(&mut doc, def, parameter, handles[1], Kind::Scale);
    mark_chained(&mut doc, parameter);
    chain_names(&mut doc, head, &[second, first, second]);
    for extension in ["dwg", "dxf"] {
        let bytes = crate::io::save_to_bytes(&doc, extension, doc.version).unwrap();
        let mut saved =
            crate::io::load_bytes(&format!("branched-chain.{extension}"), bytes).unwrap();
        assert_eq!(
            drive(&mut saved, def, parameter, handles[1]),
            (DVec3::new(38., 6., 0.), 4.)
        );
    }
}

#[test]
fn an_authored_follow_up_cannot_close_a_retained_branch_loop() {
    let (mut doc, def, parameter, member, head, first) = chained_pair();
    let second = add_action(&mut doc, def, parameter, member, Kind::Move);
    chain_names(&mut doc, head, &[first, second]);
    let before = doc.clone();
    assert_eq!(
        super::chain::set(&mut doc, def, second, Some(head)),
        Err("An action chain cannot loop back to the action that started it.")
    );
    assert_eq!(doc, before);
}

#[test]
fn action_follow_up_list_preserves_literal_names_and_retained_metadata() {
    let (mut doc, def, parameter, member, head, first) = chained_pair();
    let second = add_action(&mut doc, def, parameter, member, Kind::Move);
    let names = ["  Move, north  ", r#"[Scale "north"]"#];
    action_object_mut(&mut doc, first).element.name = names[0].into();
    action_object_mut(&mut doc, second).element.name = names[1].into();
    let driver = all_parameters(&doc, def)
        .into_iter()
        .find(|p| p.handle == parameter)
        .unwrap()
        .id;
    action_object_mut(&mut doc, head).action_ids = vec![driver];
    let input = serde_json::to_string(&names).unwrap();
    assert!(super::chain::set_by_name(&mut doc, def, head, &input).unwrap());
    let expected = vec![driver, chain_id(&doc, first), chain_id(&doc, second)];
    assert_eq!(action_object(&doc, head).action_ids, expected);
    assert_eq!(super::chain::labels(&doc, def, head).unwrap(), names);
    for extension in ["dwg", "dxf"] {
        let bytes = crate::io::save_to_bytes(&doc, extension, doc.version).unwrap();
        let mut saved =
            crate::io::load_bytes(&format!("authored-branches.{extension}"), bytes).unwrap();
        assert_eq!(action_object(&saved, head).action_ids, expected);
        assert!(!super::chain::set_by_name(&mut saved, def, head, &input).unwrap());
        assert!(super::chain::set_by_name(&mut saved, def, head, "[]").unwrap());
        assert_eq!(action_object(&saved, head).action_ids, [driver]);
    }
}

#[test]
fn a_named_array_of_an_array_passes_every_copy_to_its_follow_up_once() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let first = create_array(&mut doc, def, parameter, &[handles[1]], DVec3::ZERO, 5., 1.).unwrap();
    let second = create_array(
        &mut doc,
        def,
        parameter,
        &[handles[1]],
        DVec3::ZERO,
        10.,
        1.,
    )
    .unwrap();
    let scale = add_action(&mut doc, def, parameter, handles[1], Kind::Scale);
    chain_after(&mut doc, first, second);
    chain_after(&mut doc, second, scale);
    let baseline = doc.clone();
    evaluate(&mut doc, &baseline, def, parameter, DVec3::X * 20.).unwrap();
    let mut ids = std::collections::BTreeSet::new();
    let mut positions: Vec<_> = doc
        .entities_in_block("ACTIONS")
        .filter_map(|entity| match entity {
            EntityType::Circle(circle) => {
                assert!(ids.insert(authoring::element_id(entity).unwrap()));
                assert_eq!(circle.center.y, 6.);
                assert_eq!(circle.radius, 4.);
                Some(circle.center.x)
            }
            _ => None,
        })
        .collect();
    positions.sort_by(f64::total_cmp);
    assert_eq!(
        positions,
        [8., 18., 28., 28., 38., 38., 48., 58.]
    );
}

#[test]
fn polar_stretch_and_move_follow_the_authored_order_after_reload() {
    let (mut doc, def, targets, parameter, polar) = polar_stretch_fixture();
    let movement = add_action(&mut doc, def, parameter, targets[0], Kind::Move);
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "POLAR_STRETCH",
            Vector3::ZERO,
        ))))
        .unwrap();
    for (head, next, expected_y) in [(polar, movement, 11.), (movement, polar, -9.)] {
        let mut authored = doc.clone();
        let name = action_object(&authored, next).element.name.clone();
        assert!(super::chain::set_by_name(&mut authored, def, head, &name).unwrap());
        for extension in ["dwg", "dxf"] {
            let bytes = crate::io::save_to_bytes(&authored, extension, authored.version).unwrap();
            let reopened =
                crate::io::load_bytes(&format!("polar-chain.{extension}"), bytes).unwrap();
            let changed = instance::evaluate(&reopened, insert, parameter, DVec3::Y * 10.)
                .unwrap()
                .unwrap();
            let EntityType::Insert(reference) = changed.get_entity(insert).unwrap() else {
                panic!()
            };
            let line = changed
                .entities_in_block(&reference.block_name)
                .find_map(|e| {
                    if let EntityType::Line(line) = e {
                        Some(line)
                    } else {
                        None
                    }
                })
                .unwrap();
            assert!(v(line.start).distance(DVec3::new(-10., expected_y, 0.)) < 1e-8);
        }
    }
}

/// Nought is the id a file leaves on an action that carries no evaluation
/// expression, so a row reading a chain back cannot treat it as a node: several
/// actions of such a definition sit on that same default, and naming one of them
/// would show the operator a chain the definition never recorded.
#[test]
fn a_chain_that_names_no_node_reads_back_as_no_chain() {
    let (mut doc, def, parameter, _member, move_action, scale_action) = chained_pair();
    set_chain_id(&mut doc, scale_action, 0);
    action_object_mut(&mut doc, move_action).action_ids = vec![0];
    assert_eq!(
        super::chain::labels(&doc, def, move_action),
        Some(vec![]),
        "the row shows no chain rather than the action left on the default node"
    );
    assert_eq!(
        super::chain::labels(&doc, def, parameter),
        None,
        "a parameter has no chain of its own to show"
    );
}

/// The row is the only place the operator spells the follow-up out, so two actions
/// that carry one name cannot be told apart: the write refuses instead of chaining
/// to whichever one the evaluation graph happens to list first.
#[test]
fn a_name_that_two_actions_carry_cannot_be_chained_to() {
    let (mut doc, def, _parameter, _member, move_action, scale_action) = chained_pair();
    let name = action_object(&doc, move_action).element.name.clone();
    action_object_mut(&mut doc, scale_action).element.name = name.clone();
    let baseline = doc.clone();
    assert_eq!(
        super::chain::set_by_name(&mut doc, def, move_action, &name),
        Err("Two actions in this block share that name.")
    );
    assert_eq!(doc, baseline, "an ambiguous name chains nothing");
}

/// Two actions that name each other have no first action, so the order they record is
/// one nothing runs: the chain that would close the loop is refused where it is written
/// rather than stored inert, which the row would otherwise show as a chosen order.
#[test]
fn a_chain_that_loops_back_to_the_action_that_started_it_is_refused() {
    let (mut doc, def, _parameter, _member, move_action, scale_action) = chained_pair();
    assert!(super::chain::set(&mut doc, def, move_action, Some(scale_action)).unwrap());
    let baseline = doc.clone();
    assert_eq!(
        super::chain::set(&mut doc, def, scale_action, Some(move_action)),
        Err("An action chain cannot loop back to the action that started it.")
    );
    assert_eq!(
        doc, baseline,
        "the refused link is not left half written on the second action"
    );
    assert_eq!(
        super::chain::set(&mut doc, def, scale_action, None),
        Ok(false),
        "an action that names nothing still has nothing to clear"
    );
    assert!(super::chain::set(&mut doc, def, move_action, None).unwrap());
    assert_eq!(
        super::chain::labels(&doc, def, move_action),
        Some(vec![]),
        "the row reads the cleared chain back as no chain"
    );
}

/// An action's name says what the action does. The definition's first Move is
/// `Move`, a second one of the same kind takes the lowest number above 1 still
/// free, and the count runs per kind rather than off a record slot.
#[test]
fn actions_are_named_for_their_kind_and_numbered_within_the_definition() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let member = handles[1];
    let first = add_action(&mut doc, def, parameter, member, Kind::Move);
    assert_eq!(
        action_object(&doc, first).element.name,
        "Move",
        "the first action of a kind carries the kind's own name"
    );
    let second = add_action(&mut doc, def, parameter, member, Kind::Move);
    assert_eq!(
        action_object(&doc, second).element.name,
        "Move2",
        "a second action of that kind is numbered within the definition"
    );
    let other = add_action(&mut doc, def, parameter, member, Kind::Scale);
    assert_eq!(
        action_object(&doc, other).element.name,
        "Scale",
        "the count runs per kind"
    );
    action_object_mut(&mut doc, first).element.name = "Move9".into();
    let third = add_action(&mut doc, def, parameter, member, Kind::Move);
    assert_eq!(
        action_object(&doc, third).element.name,
        "Move",
        "the kind's own name is used again once it is free"
    );
    let fourth = add_action(&mut doc, def, parameter, member, Kind::Move);
    assert_eq!(
        action_object(&doc, fourth).element.name,
        "Move3",
        "a number another action already carries is skipped"
    );
}

#[test]
fn chain_order_distinguishes_same_parameter_actions_from_other_graph_nodes() {
    let (mut doc, def, parameter, member, move_action, scale_action) = chained_pair();
    let other = linear(&mut doc, def);
    let other_action = add_action(&mut doc, def, other, member, Kind::Move);
    let other_id = all_parameters(&doc, def)
        .into_iter()
        .find(|p| p.handle == other)
        .unwrap()
        .id;
    let base = crate::scene::block_basepoint::create(&mut doc, def, Vector3::ZERO).unwrap();
    let lookup = crate::scene::block_lookup::create(&mut doc, def, Vector3::ZERO).unwrap();
    let ObjectType::DynamicBlock(base) = &doc.objects[&base] else {
        panic!()
    };
    let DynamicBlockData::BasePointParameter(base) = &base.data else {
        panic!()
    };
    let base_id = base.parameter.parameter.element.eval.node_id;
    let ObjectType::DynamicBlock(lookup) = &doc.objects[&lookup] else {
        panic!()
    };
    let DynamicBlockData::LookupParameter(lookup) = &lookup.data else {
        panic!()
    };
    let lookup_id = lookup.parameter.parameter.element.eval.node_id;
    let other_action_id = chain_id(&doc, other_action);
    let follow_up = chain_id(&doc, move_action);
    action_object_mut(&mut doc, scale_action).action_ids =
        vec![base_id, lookup_id, other_id, other_action_id, follow_up];
    let links = action_object_mut(&mut doc, scale_action).action_ids.clone();
    assert_eq!(
        drive(&mut doc, def, parameter, member),
        (DVec3::new(18., 6., 0.), 4.)
    );
    assert_eq!(action_object_mut(&mut doc, scale_action).action_ids, links);
}
