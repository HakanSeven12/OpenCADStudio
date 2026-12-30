use super::*;

/// A block whose network holds the variable `Size` = "1.0000", read by a
/// user parameter of the block.
#[test]
fn a_saved_block_keeps_the_text_variable_of_a_user_parameter() {
    use document::entities::Line;
    use document::objects::{BlockUserParameter, DynamicBlockData, DynamicBlockObject};

    let mut scene = Scene::new();
    let line = Line::from_points(Vector3::ZERO, Vector3::UNIT_X);
    scene.define_block_raw("section", Vector3::ZERO, vec![EntityType::Line(line)]);
    let document = &mut scene.session.document;
    let block = document.block_records.get("section").unwrap().handle;
    let dictionary = document.ensure_extension_dictionary(block);
    let [network, size, parameter] = [(); 3].map(|_| document.allocate_handle());
    let object = |handle, owner, dxf_name: &str, cpp_class_name: &str, data| {
        ObjectType::Associative(AssociativeObject {
            handle,
            owner,
            dxf_name: dxf_name.into(),
            cpp_class_name: cpp_class_name.into(),
            data,
            ..Default::default()
        })
    };
    let variable = AssociativeData::Variable(Box::new(AssocVariable {
        action: AssocAction {
            class_version: 1,
            owning_network: network,
            action_index: 1,
            ..Default::default()
        },
        class_version: 2,
        name: "Size".into(),
        evaluator: "AcDbCalc:1.0".into(),
        value: AssocEvalVariant {
            code: 1,
            value: AssocEvalValue::Text("1.0000".into()),
        },
        ..Default::default()
    }));
    let graph = AssociativeData::Network(Box::new(AssocNetwork {
        action: AssocAction {
            class_version: 2,
            ..Default::default()
        },
        network_action_index: 1,
        actions: vec![AssocActionDependency {
            is_owned: true,
            dependency: size,
        }],
        ..Default::default()
    }));
    let mut user = DynamicBlockObject::new("BLOCKUSERPARAMETER", "AcDbBlockUserParameter");
    user.handle = parameter;
    user.owner = dictionary;
    user.data = DynamicBlockData::UserParameter(Box::new(BlockUserParameter {
        associated_variable: size,
        ..Default::default()
    }));
    document.objects.insert(size, object(size, network, "ACDBASSOCVARIABLE", "AcDbAssocVariable", variable));
    document.objects.insert(network, object(network, dictionary, "ACDBASSOCNETWORK", "AcDbAssocNetwork", graph));
    document.objects.insert(parameter, ObjectType::DynamicBlock(user));
    if let Some(ObjectType::Dictionary(entries)) = document.objects.get_mut(&dictionary) {
        entries.add_entry(NETWORK_DICTIONARY_KEY, network);
    }
    scene.load_named_parameters_from_document();
    scene.load_parametric_constraints_from_document();

    scene.sync_native_parametric_graph();

    assert!(
        scene.session.document.objects.contains_key(&size),
        "the variable the user parameter reads is still in the drawing"
    );
}
