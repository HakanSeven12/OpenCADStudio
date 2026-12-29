//! A visibility state that lists the parameters it shows hides the grips of
//! every other parameter on a reference.
use super::*;
use crate::scene::{block_distance_parameter as distance, block_visibility as visibility};

/// Two Linear parameters, each moving one line, and two visibility states.
fn two_states() -> (Document, Handle, Handle, Handle, Handle, Handle) {
    let (mut doc, def, targets) = super::tests::fixture();
    let linear = |doc: &mut Document, y: f64| {
        distance::create(
            doc,
            def,
            distance::Kind::Linear,
            Vector3::new(0., y, 0.),
            Vector3::new(10., y, 0.),
            Vector3::new(5., y + 1., 0.),
        )
        .unwrap()
    };
    let first = linear(&mut doc, 0.);
    let second = linear(&mut doc, 5.);
    create(&mut doc, def, Kind::Move, first, &targets[..1], DVec3::ZERO).unwrap();
    create(
        &mut doc,
        def,
        Kind::Move,
        second,
        &targets[1..2],
        DVec3::ZERO,
    )
    .unwrap();
    let states = visibility::create(&mut doc, def, Vector3::ZERO).unwrap();
    visibility::add_state(&mut doc, states, "Second", 0).unwrap();
    visibility::set_visible(&mut doc, states, 1, &targets[..1], false);
    visibility::finish_editing(&mut doc, def);
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    doc = instance::evaluate(&doc, insert, first, DVec3::new(12., 0., 0.))
        .unwrap()
        .unwrap();
    (doc, def, insert, states, first, second)
}

/// Lists each state's parameters, as other CAD programs save them.
fn list_parameters(doc: &mut Document, states: Handle, lists: [Vec<Handle>; 2]) {
    let Some(ObjectType::BlockVisibilityParameter(parameter)) = doc.objects.get(&states) else {
        panic!()
    };
    let mut parameter = (**parameter).clone();
    for (state, list) in parameter.states.iter_mut().zip(lists) {
        state.visible_params = list;
    }
    visibility::store(doc, parameter);
}

fn has_grips(doc: &Document, def: Handle, insert: Handle, parameter: Handle) -> bool {
    let p = all_parameters(doc, def)
        .into_iter()
        .find(|p| p.handle == parameter)
        .unwrap();
    let value = instance::value(doc, insert, &p).unwrap();
    !instance::action_grips(doc, doc, def, insert, &p, value, false).is_empty()
}

#[test]
fn a_visibility_state_hides_the_grips_of_parameters_it_does_not_list() {
    let (mut doc, def, insert, states, first, second) = two_states();
    list_parameters(&mut doc, states, [vec![first], vec![second]]);
    assert!(has_grips(&doc, def, insert, first));
    assert!(!has_grips(&doc, def, insert, second));
    representation::apply_visibility(&mut doc, def, insert, 1).unwrap();
    assert!(!has_grips(&doc, def, insert, first));
    assert!(has_grips(&doc, def, insert, second));
}

#[test]
fn states_that_list_no_parameters_show_every_grip() {
    let (mut doc, def, insert, _, first, second) = two_states();
    for state in [0, 1] {
        representation::apply_visibility(&mut doc, def, insert, state).unwrap();
        assert!(has_grips(&doc, def, insert, first));
        assert!(has_grips(&doc, def, insert, second));
    }
}
