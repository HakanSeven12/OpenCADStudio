//! Flips and scales that carry the frames of the parameters linked to them.

use super::*;

#[test]
fn inactive_flip_with_retained_action_targets_does_not_block_other_parameters() {
    use crate::scene::block_orientation_parameter::Kind as O;
    let (mut doc, def, parameter, member, move_action, _) = chained_pair();
    let flip = orientation(&mut doc, def, O::Flip);
    let flip_action = create(&mut doc, def, Kind::Flip, flip, &[member], DVec3::ZERO).unwrap();
    action_object_mut(&mut doc, flip_action)
        .dependencies
        .push(move_action);
    let baseline = doc.clone();
    assert_eq!(
        drive(&mut doc, def, parameter, member),
        (DVec3::new(28., 6., 0.), 4.)
    );
    // Another action carries no frame: an active Flip keeps the link and
    // flips its member.
    let mut active = baseline.clone();
    assert!(evaluate_value(&mut active, &baseline, def, flip, Value::Flip(true)).unwrap());
    assert_eq!(
        action_object_mut(&mut active, flip_action).dependencies,
        action_object_mut(&mut baseline.clone(), flip_action).dependencies
    );
}

#[test]
fn flip_linear_frames_survive_reload_and_remain_reference_local() {
    use crate::scene::block_orientation_parameter::Kind as O;
    for testing in [false, true] {
        let (mut doc, def, targets) = fixture();
        let linear = distance::create(
            &mut doc,
            def,
            distance::Kind::Linear,
            Vector3::new(0., 2., 0.),
            Vector3::new(10., 2., 0.),
            Vector3::new(5., 4., 0.),
        )
        .unwrap();
        let move_action = create(
            &mut doc,
            def,
            Kind::Move,
            linear,
            &[targets[1]],
            DVec3::ZERO,
        )
        .unwrap();
        let flip = orientation(&mut doc, def, O::Flip);
        let flip_action =
            create(&mut doc, def, Kind::Flip, flip, &[targets[1]], DVec3::ZERO).unwrap();
        action_object_mut(&mut doc, flip_action)
            .dependencies
            .extend([linear, move_action]);
        let first = doc
            .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                "ACTIONS",
                Vector3::ZERO,
            ))))
            .unwrap();
        let other = doc
            .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                "ACTIONS",
                Vector3::UNIT_X * 40.,
            ))))
            .unwrap();
        let p = all_parameters(&doc, def)
            .into_iter()
            .find(|p| p.handle == linear)
            .unwrap();
        let baseline = doc.clone();
        let eval = |d: &Document, parameter, input| {
            if testing {
                instance::evaluate_test_value(d, &baseline, def, first, parameter, input)
            } else {
                instance::evaluate_value(d, first, parameter, input)
            }
            .unwrap()
            .unwrap()
        };
        doc = eval(&doc, linear, Value::Point(DVec3::new(12., 2., 0.)));
        doc = eval(&doc, flip, Value::Flip(true));
        doc = eval(&doc, linear, Value::Point(DVec3::new(15., -2., 0.)));
        let (cache_handle, cache_owner) = doc
            .objects
            .iter()
            .find_map(|(h, object)| match object {
                ObjectType::XRecord(record) if record.name == p.id.to_string() => {
                    Some((*h, record.owner))
                }
                _ => None,
            })
            .unwrap();
        for missing in [false, true] {
            let mut damaged = doc.clone();
            if missing {
                let ObjectType::Dictionary(dictionary) =
                    damaged.objects.get_mut(&cache_owner).unwrap()
                else {
                    panic!()
                };
                dictionary
                    .entries
                    .retain(|(_, handle)| *handle != cache_handle);
            } else {
                let ObjectType::XRecord(record) = damaged.objects.get_mut(&cache_handle).unwrap()
                else {
                    panic!()
                };
                record.entries_complete = false;
            }
            let before = damaged.clone();
            let result = if testing {
                instance::evaluate_test_value(
                    &damaged,
                    &baseline,
                    def,
                    first,
                    flip,
                    Value::Flip(false),
                )
            } else {
                instance::evaluate_value(&damaged, first, flip, Value::Flip(false))
            };
            assert!(
                result.is_err(),
                "damaged linked frames must not be replaced with defaults"
            );
            assert_eq!(damaged, before);
        }

        assert_eq!(
            instance::frame(&doc, other, &p).unwrap(),
            instance::ParameterFrame {
                base: p.base,
                end: p.end
            }
        );
        for extension in ["dwg", "dxf"] {
            let bytes = crate::io::save_to_bytes(&doc, extension, doc.version).unwrap();
            let saved = crate::io::load_bytes(&format!("flip-linear.{extension}"), bytes).unwrap();
            assert_eq!(
                instance::frame(&saved, first, &p).unwrap(),
                instance::ParameterFrame {
                    base: DVec3::new(0., -2., 0.),
                    end: DVec3::new(15., -2., 0.)
                }
            );
            let unflipped = eval(&saved, flip, Value::Flip(false));
            assert_eq!(
                instance::frame(&unflipped, first, &p).unwrap(),
                instance::ParameterFrame {
                    base: DVec3::new(0., 2., 0.),
                    end: DVec3::new(15., 2., 0.)
                }
            );
            let EntityType::Insert(reference) = unflipped.get_entity(first).unwrap() else {
                panic!()
            };
            let circle = unflipped
                .entities_in_block(&reference.block_name)
                .find_map(|e| {
                    if let EntityType::Circle(c) = e {
                        Some(c)
                    } else {
                        None
                    }
                })
                .unwrap();
            assert_eq!(circle.center, Vector3::new(9., 3., 0.));
            let reset = if testing {
                instance::reset_test(&saved, &baseline, def, first)
            } else {
                instance::reset(&saved, first)
            }
            .unwrap()
            .unwrap();
            assert_eq!(
                instance::frame(&reset, first, &p).unwrap(),
                instance::ParameterFrame {
                    base: p.base,
                    end: p.end
                }
            );
        }
    }
}

#[test]
fn flip_does_not_drop_unmanaged_parameter_targets() {
    use crate::scene::block_orientation_parameter::Kind as O;
    let (mut doc, def, targets) = fixture();
    // Off the flip axis (the x-axis), so reflecting it is not the identity.
    let linear = distance::create(
        &mut doc,
        def,
        distance::Kind::Linear,
        Vector3::new(0., 2., 0.),
        Vector3::new(10., 2., 0.),
        Vector3::new(5., 4., 0.),
    )
    .unwrap();
    create(
        &mut doc,
        def,
        Kind::Move,
        linear,
        &[targets[0]],
        DVec3::ZERO,
    )
    .unwrap();
    let flip = orientation(&mut doc, def, O::Flip);
    let flip_action = create(&mut doc, def, Kind::Flip, flip, &[targets[0]], DVec3::ZERO).unwrap();
    action_object_mut(&mut doc, flip_action)
        .dependencies
        .push(linear);
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let baseline = doc.clone();
    assert_eq!(
        instance::evaluate_value(&doc, insert, flip, Value::Flip(true)).unwrap_err(),
        "This action targets another parameter or an unsupported native object."
    );
    assert_eq!(doc, baseline);
}

#[test]
fn active_flip_transports_linked_parameter_and_action_frames() {
    use crate::scene::block_orientation_parameter::Kind as O;
    let (mut doc, def, targets) = fixture();
    let linear = distance::create(
        &mut doc,
        def,
        distance::Kind::Linear,
        Vector3::new(0., 2., 0.),
        Vector3::new(10., 2., 0.),
        Vector3::new(5., 4., 0.),
    )
    .unwrap();
    let move_action = create(
        &mut doc,
        def,
        Kind::Move,
        linear,
        &[targets[1]],
        DVec3::ZERO,
    )
    .unwrap();
    let flip = orientation(&mut doc, def, O::Flip);
    let flip_action = create(&mut doc, def, Kind::Flip, flip, &[targets[1]], DVec3::ZERO).unwrap();
    action_object_mut(&mut doc, flip_action)
        .dependencies
        .extend([linear, move_action]);
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let p = all_parameters(&doc, def)
        .into_iter()
        .find(|p| p.handle == linear)
        .unwrap();
    doc = instance::evaluate(&doc, insert, linear, DVec3::new(12., 2., 0.))
        .unwrap()
        .unwrap();
    doc = instance::evaluate_value(&doc, insert, flip, Value::Flip(true))
        .unwrap()
        .unwrap();
    let frame = instance::frame(&doc, insert, &p).unwrap();
    assert_eq!(frame.base, DVec3::new(0., -2., 0.));
    assert_eq!(frame.end, DVec3::new(12., -2., 0.));
    let EntityType::Insert(reference) = doc.get_entity(insert).unwrap() else {
        panic!()
    };
    let circle = doc
        .entities_in_block(&reference.block_name)
        .find_map(|e| {
            if let EntityType::Circle(c) = e {
                Some(c)
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(circle.center, Vector3::new(6., -3., 0.));
    doc = instance::evaluate(&doc, insert, linear, DVec3::new(15., -2., 0.))
        .unwrap()
        .unwrap();
    doc = instance::evaluate_value(&doc, insert, flip, Value::Flip(false))
        .unwrap()
        .unwrap();
    let frame = instance::frame(&doc, insert, &p).unwrap();
    assert_eq!(frame.base, DVec3::new(0., 2., 0.));
    assert_eq!(frame.end, DVec3::new(15., 2., 0.));
    let EntityType::Insert(reference) = doc.get_entity(insert).unwrap() else {
        panic!()
    };
    let circle = doc
        .entities_in_block(&reference.block_name)
        .find_map(|e| {
            if let EntityType::Circle(c) = e {
                Some(c)
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(circle.center, Vector3::new(9., 3., 0.));
}

#[test]
fn single_flip_transports_relocated_linear_grip_offsets() {
    use crate::scene::block_orientation_parameter::Kind as O;
    let (mut doc, def, targets) = fixture();
    let linear = linear(&mut doc, def);
    let action = create(
        &mut doc,
        def,
        Kind::Move,
        linear,
        &[targets[0]],
        DVec3::ZERO,
    )
    .unwrap();
    let flip = orientation(&mut doc, def, O::Flip);
    let flip_action = create(&mut doc, def, Kind::Flip, flip, &[targets[0]], DVec3::ZERO).unwrap();
    action_object_mut(&mut doc, flip_action)
        .dependencies
        .extend([linear, action]);
    let grip = crate::scene::block_grips::config::locations(&doc, def, linear)
        .unwrap()
        .remove(0);
    crate::scene::block_grips::config::set_location(
        &mut doc,
        def,
        linear,
        grip.role,
        grip.point + Vector3::UNIT_Y * 2.,
    )
    .unwrap();
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let before = doc.clone();
    let flipped = instance::evaluate_value(&doc, insert, flip, Value::Flip(true))
        .unwrap()
        .unwrap();
    assert_eq!(doc, before);
    let parameter = all_parameters(&doc, def)
        .into_iter()
        .find(|p| p.handle == linear)
        .unwrap();
    let offset = |reference: &Document| {
        let value = instance::value(reference, insert, &parameter).unwrap();
        instance::action_grips(reference, &doc, def, insert, &parameter, value, false)
            .into_iter()
            .find(|marker| marker.role == grip.role)
            .unwrap()
            .offset
    };
    assert_eq!(offset(&doc), DVec3::Y * 2.);
    assert_eq!(offset(&flipped), -DVec3::Y * 2.);
    let edited = instance::evaluate_value(&flipped, insert, linear, Value::Point(DVec3::X * 15.))
        .unwrap()
        .unwrap();
    let unflipped = instance::evaluate_value(&edited, insert, flip, Value::Flip(false))
        .unwrap()
        .unwrap();
    assert_eq!(offset(&unflipped), DVec3::Y * 2.);
    assert_eq!(
        instance::frame(&unflipped, insert, &parameter).unwrap().end,
        DVec3::X * 15.
    );
}

#[test]
fn flip_uses_active_axis_after_incoming_moves_without_losing_linear_edits() {
    use crate::scene::block_orientation_parameter::Kind as O;
    for testing in [false, true] {
        for chained in [false, true] {
            let (mut doc, def, targets) = fixture();
            let child = distance::create(
                &mut doc,
                def,
                distance::Kind::Linear,
                Vector3::new(0., 2., 0.),
                Vector3::new(10., 2., 0.),
                Vector3::new(5., 4., 0.),
            )
            .unwrap();
            let linked =
                create(&mut doc, def, Kind::Move, child, &[targets[1]], DVec3::ZERO).unwrap();
            let flip = orientation(&mut doc, def, O::Flip);
            let ObjectType::DynamicBlock(o) = doc.objects.get_mut(&flip).unwrap() else {
                panic!()
            };
            let DynamicBlockData::FlipParameter(p) = &mut o.data else {
                panic!()
            };
            p.parameter.parameter.chain_actions = chained;
            let flip_action =
                create(&mut doc, def, Kind::Flip, flip, &[targets[1]], DVec3::ZERO).unwrap();
            action_object_mut(&mut doc, flip_action)
                .dependencies
                .extend([child, linked]);
            let parent = distance::create(
                &mut doc,
                def,
                distance::Kind::Linear,
                Vector3::new(0., 10., 0.),
                Vector3::new(0., 20., 0.),
                Vector3::UNIT_X,
            )
            .unwrap();
            let move_axis = create(
                &mut doc,
                def,
                Kind::Move,
                parent,
                &[targets[0]],
                DVec3::ZERO,
            )
            .unwrap();
            action_object_mut(&mut doc, move_axis).dependencies = vec![flip];
            let first = doc
                .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                    "ACTIONS",
                    Vector3::ZERO,
                ))))
                .unwrap();
            let other = doc
                .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                    "ACTIONS",
                    Vector3::UNIT_X * 40.,
                ))))
                .unwrap();
            let child_p = all_parameters(&doc, def)
                .into_iter()
                .find(|p| p.handle == child)
                .unwrap();
            let flip_p = all_parameters(&doc, def)
                .into_iter()
                .find(|p| p.handle == flip)
                .unwrap();
            let baseline = doc.clone();
            let eval = |d: &Document, parameter, input| {
                if testing {
                    instance::evaluate_test_value(d, &baseline, def, first, parameter, input)
                } else {
                    instance::evaluate_value(d, first, parameter, input)
                }
                .unwrap()
                .unwrap()
            };
            doc = eval(&doc, parent, Value::Point(DVec3::new(0., 24., 0.)));
            doc = eval(&doc, flip, Value::Flip(true));
            let initial_y = if chained { 6. } else { -2. };
            assert_eq!(
                instance::frame(&doc, first, &flip_p).unwrap().base,
                DVec3::Y * 4.
            );
            assert_eq!(
                instance::frame(&doc, first, &child_p).unwrap().base,
                DVec3::Y * initial_y
            );
            doc = eval(&doc, child, Value::Point(DVec3::new(15., initial_y, 0.)));
            doc = eval(&doc, parent, Value::Point(DVec3::new(0., 26., 0.)));
            let final_y = if chained { 10. } else { -2. };
            let current = instance::frame(&doc, first, &child_p).unwrap();
            assert_eq!(current.base, DVec3::Y * final_y);
            assert_eq!(current.end, DVec3::new(15., final_y, 0.));
            assert_eq!(
                instance::frame(&doc, other, &child_p).unwrap(),
                instance::ParameterFrame {
                    base: child_p.base,
                    end: child_p.end
                }
            );
            let EntityType::Insert(reference) = doc.get_entity(first).unwrap() else {
                panic!()
            };
            let circle = doc
                .entities_in_block(&reference.block_name)
                .find_map(|e| {
                    if let EntityType::Circle(c) = e {
                        Some(c)
                    } else {
                        None
                    }
                })
                .unwrap();
            assert_eq!(
                circle.center,
                Vector3::new(9., if chained { 9. } else { -3. }, 0.)
            );
            for extension in ["dwg", "dxf"] {
                let bytes = crate::io::save_to_bytes(&doc, extension, doc.version).unwrap();
                let saved =
                    crate::io::load_bytes(&format!("moving-flip.{extension}"), bytes).unwrap();
                assert_eq!(instance::frame(&saved, first, &child_p).unwrap(), current);
                let unflipped = eval(&saved, flip, Value::Flip(false));
                let frame = instance::frame(&unflipped, first, &child_p).unwrap();
                assert_eq!(frame.base, DVec3::new(0., 2., 0.));
                assert_eq!(frame.end, DVec3::new(15., 2., 0.));
                let EntityType::Insert(reference) = unflipped.get_entity(first).unwrap() else {
                    panic!()
                };
                let circle = unflipped
                    .entities_in_block(&reference.block_name)
                    .find_map(|e| {
                        if let EntityType::Circle(c) = e {
                            Some(c)
                        } else {
                            None
                        }
                    })
                    .unwrap();
                assert_eq!(circle.center, Vector3::new(9., 3., 0.));
                let reset = if testing {
                    instance::reset_test(&saved, &baseline, def, first)
                } else {
                    instance::reset(&saved, first)
                }
                .unwrap()
                .unwrap();
                assert_eq!(
                    instance::frame(&reset, first, &child_p).unwrap(),
                    instance::ParameterFrame {
                        base: child_p.base,
                        end: child_p.end
                    }
                );
                assert_eq!(
                    instance::frame(&reset, first, &flip_p).unwrap(),
                    instance::ParameterFrame {
                        base: flip_p.base,
                        end: flip_p.end
                    }
                );
                assert_eq!(
                    instance::value(&reset, first, &flip_p).unwrap(),
                    Value::Flip(false)
                );
            }
        }
    }
}

#[test]
fn linked_linear_flip_coexists_with_an_independent_geometry_flip() {
    use crate::scene::block_orientation_parameter as orientation;
    for testing in [false, true] {
        let (mut doc, def, targets) = fixture();
        let child = distance::create(
            &mut doc,
            def,
            distance::Kind::Linear,
            Vector3::new(0., 2., 0.),
            Vector3::new(10., 2., 0.),
            Vector3::UNIT_Y,
        )
        .unwrap();
        let linked = create(&mut doc, def, Kind::Move, child, &[targets[1]], DVec3::ZERO).unwrap();
        let flip = orientation(&mut doc, def, orientation::Kind::Flip);
        let action = create(&mut doc, def, Kind::Flip, flip, &[targets[1]], DVec3::ZERO).unwrap();
        action_object_mut(&mut doc, action)
            .dependencies
            .extend([child, linked]);
        let independent = orientation::create(
            &mut doc,
            def,
            orientation::Kind::Flip,
            Vector3::ZERO,
            Vector3::new(0., 10., 0.),
            Vector3::UNIT_X,
        )
        .unwrap();
        let independent_action = create(
            &mut doc,
            def,
            Kind::Flip,
            independent,
            &[targets[0]],
            DVec3::ZERO,
        )
        .unwrap();
        let insert = doc
            .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                "ACTIONS",
                Vector3::ZERO,
            ))))
            .unwrap();
        let p = all_parameters(&doc, def)
            .into_iter()
            .find(|p| p.handle == child)
            .unwrap();
        let baseline = doc.clone();
        let mut overlapping = doc.clone();
        action_object_mut(&mut overlapping, independent_action).dependencies = vec![targets[1]];
        let overlapping_baseline = overlapping.clone();
        for handle in [flip, independent] {
            overlapping = if testing {
                instance::evaluate_test_value(
                    &overlapping,
                    &overlapping_baseline,
                    def,
                    insert,
                    handle,
                    Value::Flip(true),
                )
            } else {
                instance::evaluate_value(&overlapping, insert, handle, Value::Flip(true))
            }
            .unwrap()
            .unwrap();
        }
        assert_eq!(
            instance::frame(&overlapping, insert, &p).unwrap().end,
            DVec3::new(10., -2., 0.)
        );
        let EntityType::Insert(reference) = overlapping.get_entity(insert).unwrap() else {
            panic!()
        };
        let circle = overlapping
            .entities_in_block(&reference.block_name)
            .find_map(|entity| match entity {
                EntityType::Circle(circle) => Some(circle),
                _ => None,
            })
            .unwrap();
        assert_eq!(circle.center, Vector3::new(-4., -3., 0.));

        let eval = |d: &Document, parameter, input| {
            if testing {
                instance::evaluate_test_value(d, &baseline, def, insert, parameter, input)
            } else {
                instance::evaluate_value(d, insert, parameter, input)
            }
            .unwrap()
            .unwrap()
        };
        for reverse in [false, true] {
            let mut changed = baseline.clone();
            for handle in if reverse {
                [independent, flip]
            } else {
                [flip, independent]
            } {
                changed = eval(&changed, handle, Value::Flip(true));
            }
            changed = eval(&changed, child, Value::Point(DVec3::new(15., -2., 0.)));
            assert_eq!(
                instance::frame(&changed, insert, &p).unwrap().end,
                DVec3::new(15., -2., 0.)
            );
            for extension in ["dwg", "dxf"] {
                let bytes = crate::io::save_to_bytes(&changed, extension, changed.version).unwrap();
                let saved = crate::io::load_bytes(&format!("independent-flips.{extension}"), bytes)
                    .unwrap();
                let unflipped = eval(&saved, flip, Value::Flip(false));
                assert_eq!(
                    instance::frame(&unflipped, insert, &p).unwrap().end,
                    DVec3::new(15., 2., 0.)
                );
                let EntityType::Insert(reference) = unflipped.get_entity(insert).unwrap() else {
                    panic!()
                };
                let line = unflipped
                    .entities_in_block(&reference.block_name)
                    .find_map(|e| {
                        if let EntityType::Line(l) = e {
                            Some(l)
                        } else {
                            None
                        }
                    })
                    .unwrap();
                assert_eq!(line.start, -Vector3::UNIT_X);
                let circle = unflipped
                    .entities_in_block(&reference.block_name)
                    .find_map(|e| {
                        if let EntityType::Circle(c) = e {
                            Some(c)
                        } else {
                            None
                        }
                    })
                    .unwrap();
                assert_eq!(circle.center, Vector3::new(9., 3., 0.));
            }
        }
    }
}

#[test]
fn dependent_scale_accumulates_base_edits_and_survives_refresh() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let _scale = add_action(&mut doc, def, parameter, handles[1], Kind::Scale);
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();

    // Edit 1: Move base outward to -10, end remains 10 (dist=20, 2x scale)
    let edit1 = instance::evaluate_frame(
        &doc,
        insert,
        parameter,
        instance::ParameterFrame {
            base: DVec3::new(-10., 0., 0.),
            end: DVec3::new(10., 0., 0.),
        },
    )
    .unwrap()
    .unwrap();

    let EntityType::Insert(ins1) = edit1.get_entity(insert).unwrap() else {
        panic!()
    };
    let c1 = edit1
        .entities_in_block(&ins1.block_name)
        .find_map(|e| {
            if let EntityType::Circle(c) = e {
                Some(c)
            } else {
                None
            }
        })
        .unwrap();
    // Center was (4,3). Scaled by 2 => (8,6). Transformed by action_base (10) => (18, 6).
    assert_eq!(c1.center, Vector3::new(18., 6., 0.));
    assert_eq!(c1.radius, 4.);

    // Edit 2: Move base outward again to -20, end remains 10 (dist=30, 3x scale)
    let edit2 = instance::evaluate_frame(
        &edit1,
        insert,
        parameter,
        instance::ParameterFrame {
            base: DVec3::new(-20., 0., 0.),
            end: DVec3::new(10., 0., 0.),
        },
    )
    .unwrap()
    .unwrap();

    let EntityType::Insert(ins2) = edit2.get_entity(insert).unwrap() else {
        panic!()
    };
    let c2 = edit2
        .entities_in_block(&ins2.block_name)
        .find_map(|e| {
            if let EntityType::Circle(c) = e {
                Some(c)
            } else {
                None
            }
        })
        .unwrap();
    // Center was (4,3). Scaled by 3 => (12,9). Transformed by accumulated action_base (25) => (37, 9).
    assert_eq!(c2.center, Vector3::new(37., 9., 0.));
    assert_eq!(c2.radius, 6.);

    // Refresh: Definition refresh reconstructs from definition baseline and must preserve accumulated action base!
    let refreshed = instance::refresh_after_edit(&edit2, &edit1, def).unwrap();
    let EntityType::Insert(ins_ref) = refreshed.get_entity(insert).unwrap() else {
        panic!()
    };
    let c_ref = refreshed
        .entities_in_block(&ins_ref.block_name)
        .find_map(|e| {
            if let EntityType::Circle(c) = e {
                Some(c)
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(c_ref.center, Vector3::new(37., 9., 0.));
    assert_eq!(c_ref.radius, 6.);
}

#[test]
fn moving_a_scale_frame_back_restores_its_pivot() {
    let (mut doc, def, handles) = fixture();
    let size = linear(&mut doc, def);
    let scale = add_action(&mut doc, def, size, handles[1], Kind::Scale);
    let position = linear(&mut doc, def);
    let movement = create(
        &mut doc,
        def,
        Kind::Move,
        position,
        &[handles[1], size],
        DVec3::ZERO,
    )
    .unwrap();
    // Imported actions can carry both a handle and a node binding.
    let id = all_parameters(&doc, def)
        .into_iter()
        .find(|p| p.handle == size)
        .unwrap()
        .id;
    action_object_mut(&mut doc, movement).action_ids = vec![id];
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let edit = |doc: &Document, x| {
        instance::evaluate_value(doc, insert, position, Value::Point(DVec3::new(x, 0., 0.)))
            .unwrap()
            .unwrap()
    };
    let moved = edit(&doc, 15.);
    let restored = edit(&moved, 10.);
    let pivot = |d: &Document| instance::load_action_bases(d, insert, def).unwrap()[&scale];
    assert_eq!(pivot(&moved) - pivot(&restored), DVec3::X * 5.);
}

#[test]
fn dependent_scale_ignores_move_transport_already_in_its_cached_base() {
    let (mut doc, def, handles) = fixture();
    let scale_param = linear(&mut doc, def);
    let scale = add_action(&mut doc, def, scale_param, handles[1], Kind::Scale);
    let move_param = linear(&mut doc, def);
    let movement =
        create(&mut doc, def, Kind::Move, move_param, &[handles[1]], DVec3::ZERO).unwrap();
    let scale_id = all_parameters(&doc, def)
        .into_iter()
        .find(|p| p.handle == scale_param)
        .unwrap()
        .id;
    action_object_mut(&mut doc, movement).action_ids = vec![scale_id];
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    // First move: end to (15,0). The saved scale cache then already
    // carries that transport, as if written at this state.
    let moved = instance::evaluate_frame(
        &doc,
        insert,
        move_param,
        instance::ParameterFrame {
            base: DVec3::ZERO,
            end: DVec3::new(15., 0., 0.),
        },
    )
    .unwrap()
    .unwrap();
    let pivot = options::pivot(
        options::base(&moved, scale).unwrap(),
        DVec3::ZERO,
    )
    .unwrap();
    let mut cached = moved;
    let node_id = action_node_id(&cached, scale).unwrap();
    instance::save_action_base(&mut cached, insert, node_id, pivot + DVec3::new(5., 0., 0.))
        .unwrap();
    // Second move to (20,0): the scale factor stays 1, so the centre
    // must take the move delta only once.
    let again = instance::evaluate_frame(
        &cached,
        insert,
        move_param,
        instance::ParameterFrame {
            base: DVec3::ZERO,
            end: DVec3::new(20., 0., 0.),
        },
    )
    .unwrap()
    .unwrap();
    let EntityType::Insert(ins) = again.get_entity(insert).unwrap() else {
        panic!()
    };
    let circle = again
        .entities_in_block(&ins.block_name)
        .find_map(|e| {
            if let EntityType::Circle(c) = e {
                Some(c)
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(circle.center, Vector3::new(14., 3., 0.));
    assert_eq!(circle.radius, 2.);
}
