//! Dynamic blocks for scripts: the objects behind a definition (`entget`, `dictsearch`) and
//! the values chosen for one insert.

use lisp_cad::bridge::{DxfValue, DynamicProperty};
use ocs_plugin_api::host::codec::objects::{
    BlockEvalValue, BlockEvaluationGraph, BlockVisibilityParameter, Dictionary, DynamicBlockData,
    ObjectType,
};
use ocs_plugin_api::host::codec::tables::BlockRecord;
use ocs_plugin_api::host::{Document as CadDocument, Handle};

type Groups = Vec<(i16, DxfValue)>;

fn text(code: i16, value: &str) -> (i16, DxfValue) {
    (code, DxfValue::Str(value.to_string()))
}

fn int(code: i16, value: impl Into<i64>) -> (i16, DxfValue) {
    (code, DxfValue::Int(value.into()))
}

fn link(code: i16, handle: Handle) -> (i16, DxfValue) {
    (code, DxfValue::Handle(handle.value()))
}

fn count(code: i16, len: usize) -> (i16, DxfValue) {
    (code, DxfValue::Int(len as i64))
}

/// A `{NAME` ... `}` group; nothing when it has no members.
fn group(list: &mut Groups, name: &str, code: i16, handles: &[Handle]) {
    if !handles.is_empty() {
        list.push(text(102, name));
        list.extend(handles.iter().map(|h| link(code, *h)));
        list.push(text(102, "}"));
    }
}

fn start(kind: &str, handle: Handle, owner: Handle, reactors: &[Handle]) -> Groups {
    let mut list = vec![link(-1, handle), text(0, kind)];
    group(&mut list, "{ACAD_REACTORS", 330, reactors);
    list.extend([link(330, owner), link(5, handle)]);
    list
}

/// `entget` of an object that is not drawn. `None`: there is no such object, or its kind is
/// not given to scripts.
pub(super) fn object_to_dxf(doc: &CadDocument, handle: u64) -> Option<Groups> {
    let handle = Handle::new(handle);
    if handle.is_null() {
        return None;
    }
    match doc.objects.get(&handle) {
        Some(ObjectType::Dictionary(d)) => Some(dictionary(handle, d)),
        Some(ObjectType::XRecord(x)) => Some(super::xrecord_entries_to_dxf(
            handle.value(),
            x.owner.value(),
            &x.entries,
        )),
        Some(ObjectType::BlockVisibilityParameter(p)) => {
            Some(visibility(handle, p, doc.object_reactors(handle)))
        }
        Some(ObjectType::DynamicBlock(o)) => match &o.data {
            DynamicBlockData::VisibilityParameter(p) => Some(visibility(handle, p, &o.reactors)),
            data => {
                let mut list = start(&o.dxf_name, handle, o.owner, &o.reactors);
                if let DynamicBlockData::EvaluationGraph(graph) = data {
                    // Its handle comes before the reactors.
                    list[2..].rotate_right(1);
                    push_graph(&mut list, graph);
                }
                Some(list)
            }
        },
        Some(_) => None,
        None => doc
            .block_records
            .iter()
            .find(|r| r.handle == handle)
            .map(|r| block_record(doc, r)),
    }
}

/// The entries of a dictionary of the drawing. `None`: the handle is not a dictionary.
pub(super) fn entries(doc: &CadDocument, handle: u64) -> Option<Vec<(String, u64)>> {
    match doc.objects.get(&Handle::new(handle))? {
        ObjectType::Dictionary(d) => Some(
            d.entries
                .iter()
                .map(|(key, h)| (key.clone(), h.value()))
                .collect(),
        ),
        _ => None,
    }
}

pub(super) fn extension_dictionary(doc: &CadDocument, owner: u64) -> Option<u64> {
    let found = doc.extension_dictionary_handle(Handle::new(owner))?;
    matches!(doc.objects.get(&found), Some(ObjectType::Dictionary(_))).then(|| found.value())
}

fn dictionary(handle: Handle, d: &Dictionary) -> Groups {
    let mut list = start("DICTIONARY", handle, d.owner, &d.reactors);
    list.push(text(100, "AcDbDictionary"));
    list.push(int(280, d.hard_owner));
    list.push(int(281, d.duplicate_cloning));
    for (key, h) in &d.entries {
        let owned = d.hard_owner || d.hard_owner_entries.contains(key);
        list.push(text(3, key));
        list.push(link(if owned { 360 } else { 350 }, *h));
    }
    list
}

fn block_record(doc: &CadDocument, r: &BlockRecord) -> Groups {
    let mut list = vec![
        link(-1, r.handle),
        text(0, "BLOCK_RECORD"),
        link(5, r.handle),
    ];
    let extension = extension_dictionary(doc, r.handle.value()).map(Handle::new);
    group(&mut list, "{ACAD_XDICTIONARY", 360, extension.as_slice());
    list.extend([
        link(330, doc.block_records.handle()),
        text(100, "AcDbSymbolTableRecord"),
        text(100, "AcDbBlockTableRecord"),
        text(2, &r.name),
        link(360, r.block_entity_handle),
        link(340, r.layout),
    ]);
    group(&mut list, "{BLKREFS", 331, &r.insert_handles);
    list.extend([
        int(70, r.units),
        int(280, r.explodable),
        int(281, r.scale_uniformly),
    ]);
    list
}

fn push_graph(list: &mut Groups, graph: &BlockEvaluationGraph) {
    list.push(text(100, "AcDbEvalGraph"));
    list.push(int(96, graph.first_node_id));
    list.push(int(97, graph.first_node_id_copy));
    for node in &graph.nodes {
        list.push(int(91, node.id));
        list.push(int(93, node.edge_flags));
        list.push(int(95, node.next_id));
        list.push(link(360, node.expression));
        list.extend(node.node_data.map(|v| int(92, v)));
    }
    for edge in &graph.edges {
        list.push(int(92, edge.id));
        list.push(int(93, edge.next_id));
        list.push(int(94, edge.incoming_edge));
        list.push(int(91, edge.source_node));
        list.push(int(91, edge.destination_node));
        list.extend(edge.outgoing_edges.map(|v| int(92, v)));
    }
}

fn visibility(handle: Handle, p: &BlockVisibilityParameter, reactors: &[Handle]) -> Groups {
    let mut list = start("BLOCKVISIBILITYPARAMETER", handle, p.owner, reactors);
    let at = p.def_point;
    list.extend([
        text(100, "AcDbEvalExpr"),
        int(90, p.eval_node_id),
        int(98, p.eval_major),
        int(99, p.eval_minor),
        text(100, "AcDbBlockElement"),
        text(300, &p.element_name),
        int(98, p.element_major),
        int(99, p.element_minor),
        int(1071, p.element_eed_1071),
        text(100, "AcDbBlockParameter"),
        int(280, p.show_properties),
        int(281, p.chain_actions),
        text(100, "AcDbBlock1PtParameter"),
        (1010, DxfValue::Point([at.x, at.y, at.z])),
        int(93, p.property_info_count),
    ]);
    for (i, info) in (0i16..).zip(&p.property_info) {
        list.push(count(170 + i, info.connections.len()));
        for connection in &info.connections {
            list.push(int(91 + i, connection.code));
            list.push(text(301 + i, &connection.name));
        }
    }
    list.extend([
        text(100, "AcDbBlockVisibilityParameter"),
        int(281, p.is_initialized),
        text(301, &p.name),
        text(302, &p.description),
        int(91, p.unknown_bool),
        count(93, p.all_blocks.len()),
    ]);
    list.extend(p.all_blocks.iter().map(|h| link(331, *h)));
    list.push(count(92, p.states.len()));
    for state in &p.states {
        list.push(text(303, &state.name));
        list.push(count(94, state.visible_blocks.len()));
        list.extend(state.visible_blocks.iter().map(|h| link(332, *h)));
        list.push(count(95, state.visible_params.len()));
        list.extend(state.visible_params.iter().map(|h| link(333, *h)));
    }
    list
}

pub(super) fn is_dynamic(doc: &CadDocument, block: &str) -> bool {
    doc.block_records
        .get(block)
        .is_some_and(|r| doc.is_dynamic_block(r.handle))
}

/// The values of one insert; `definition` is the block it was made from.
pub(super) fn properties(
    doc: &CadDocument,
    definition: &str,
    insert: u64,
) -> Result<Vec<DynamicProperty>, String> {
    let record = doc
        .block_records
        .get(definition)
        .ok_or_else(|| format!("Block '{definition}' not found"))?;
    let all = doc
        .dynamic_block_properties(record.handle, Some(Handle::new(insert)))
        .map_err(|e| e.to_string())?;
    Ok(all
        .into_iter()
        .filter_map(|p| {
            Some(DynamicProperty {
                parameter: p.parameter_handle.value(),
                value: value(&p.value)?,
                allowed: p.allowed_values.iter().filter_map(value).collect(),
                name: p.name,
                description: p.description,
                units: p.units,
                show: p.show,
                read_only: p.read_only,
            })
        })
        .collect())
}

fn value(v: &BlockEvalValue) -> Option<DxfValue> {
    Some(match v {
        BlockEvalValue::None => return None,
        BlockEvalValue::Real(r) => DxfValue::Real(*r),
        BlockEvalValue::Point(p) => DxfValue::Point([p[0], p[1], 0.0]),
        BlockEvalValue::Text(s) => DxfValue::Str(s.clone()),
        BlockEvalValue::Long(n) => DxfValue::Int(i64::from(*n)),
        BlockEvalValue::Short(n) => DxfValue::Int(i64::from(*n)),
        BlockEvalValue::Handle(h) => DxfValue::Handle(h.value()),
    })
}

#[cfg(test)]
mod tests {
    use crate::context::DebugHost;
    use ocs_plugin_api::host::codec::objects::{
        BlockEvaluationGraph, BlockEvaluationNode, BlockVisibilityParameter, BlockVisibilityState,
        Dictionary, DynamicBlockData, DynamicBlockObject, ObjectType, XRecord, XRecordEntry,
        XRecordValue,
    };
    use ocs_plugin_api::host::codec::tables::BlockRecord;
    use ocs_plugin_api::host::codec::xdata::{ExtendedDataRecord, XDataValue};
    use ocs_plugin_api::host::{EntityType, Handle, HostApi};

    fn eval(host: &mut DebugHost, code: &str) -> String {
        host.captured_output.lock().unwrap().clear();
        let ok = super::super::eval_lisp_expr(code, host);
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(ok, "{out}");
        out
    }

    /// Put a dictionary with these entries in the drawing.
    fn dictionary(host: &mut DebugHost, owner: Handle, entries: &[(&str, Handle)]) -> Handle {
        let doc = host.document_mut();
        let mut d = Dictionary::new();
        d.handle = doc.allocate_handle();
        d.owner = owner;
        d.hard_owner = true;
        for (key, h) in entries {
            d.entries.push((key.to_string(), *h));
        }
        let handle = d.handle;
        doc.objects.insert(handle, ObjectType::Dictionary(d));
        handle
    }

    /// Block GATE with the states Open (line) and Shut (circle), inserted twice. The second
    /// insert has the state Shut saved and shows an anonymous copy of the block.
    fn drawing() -> DebugHost {
        let mut host = DebugHost::new(None);
        eval(
            &mut host,
            r#"
            (entmake '((0 . "BLOCK") (2 . "GATE") (70 . 0) (10 0.0 0.0 0.0)))
            (entmake '((0 . "LINE") (8 . "0") (10 0.0 0.0 0.0) (11 5.0 0.0 0.0)))
            (entmake '((0 . "CIRCLE") (8 . "0") (10 2.0 0.0 0.0) (40 . 1.5)))
            (entmake '((0 . "ENDBLK")))
            (entmake '((0 . "INSERT") (8 . "0") (2 . "GATE") (10 1.0 0.0 0.0)))
            (entmake '((0 . "INSERT") (8 . "0") (2 . "GATE") (10 2.0 0.0 0.0)))"#,
        );
        let doc = host.document_mut();
        let record = doc.block_records.get("GATE").unwrap();
        let block = record.handle;
        let drawn: Vec<Handle> = super::super::block_objects::members(doc, record)
            .into_iter()
            .map(Handle::new)
            .collect();
        assert_eq!(drawn.len(), 2);
        let insert = doc
            .entities()
            .find_map(|e| match e {
                EntityType::Insert(i) if i.insert_point.x == 2.0 => Some(i.common.handle),
                _ => None,
            })
            .unwrap();
        let (graph, parameter) = (doc.allocate_handle(), doc.allocate_handle());
        let state = |name: &str, h: Handle| BlockVisibilityState {
            name: name.into(),
            visible_blocks: vec![h],
            visible_params: vec![],
        };
        let p = BlockVisibilityParameter {
            handle: parameter,
            owner: graph,
            eval_node_id: 7,
            name: "Position".into(),
            description: "How it stands".into(),
            show_properties: true,
            all_blocks: drawn.clone(),
            states: vec![state("Open", drawn[0]), state("Shut", drawn[1])],
            ..Default::default()
        };
        doc.block_visibility_params.insert(parameter, p.clone());
        doc.objects
            .insert(parameter, ObjectType::BlockVisibilityParameter(p));
        let mut object = DynamicBlockObject::new("ACAD_EVALUATION_GRAPH", "AcDbEvalGraph");
        object.handle = graph;
        object.data = DynamicBlockData::EvaluationGraph(BlockEvaluationGraph {
            nodes: vec![BlockEvaluationNode {
                expression: parameter,
                ..Default::default()
            }],
            ..Default::default()
        });
        doc.objects.insert(graph, ObjectType::DynamicBlock(object));
        let mut saved = XRecord::new();
        saved.handle = doc.allocate_handle();
        saved.add_entry(XRecordEntry::new(1, XRecordValue::String("Shut".into())));
        let saved_handle = saved.handle;
        doc.objects.insert(saved_handle, ObjectType::XRecord(saved));

        let extension = doc.ensure_extension_dictionary(block);
        let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&extension) else {
            panic!("no extension dictionary");
        };
        d.entries.push(("ACAD_ENHANCEDBLOCK".to_string(), graph));
        let mut inner = dictionary(&mut host, graph, &[("7", saved_handle)]);
        for key in [
            "ACAD_ENHANCEDBLOCKDATA",
            "AppDataCache",
            "AcDbBlockRepresentation",
        ] {
            inner = dictionary(&mut host, graph, &[(key, inner)]);
        }
        let doc = host.document_mut();
        let mut copy = BlockRecord::new("*U1");
        copy.handle = doc.allocate_handle();
        let mut tag = ExtendedDataRecord::new("AcDbBlockRepBTag");
        tag.values.push(XDataValue::Handle(block));
        doc.set_object_xdata_record(copy.handle, tag);
        doc.block_records.add(copy).unwrap();
        let Some(EntityType::Insert(changed)) = doc.get_entity_mut(insert) else {
            panic!("no insert");
        };
        changed.block_name = "*U1".to_string();
        changed.common.xdictionary_handle = Some(inner);
        host
    }

    const FIND: &str = r#"
      (defun at (x / e r) (setq e (entnext))
        (while e (if (equal (cadr (assoc 10 (entget e))) x 1e-6) (setq r e)) (setq e (entnext e)))
        (vlax-ename->vla-object r))
      (setq i1 (at 1.0) i2 (at 2.0))
      (setq def (vla-Item (vla-get-Blocks (vla-get-Document i1)) (vla-get-EffectiveName i1)))
    "#;

    #[test]
    fn the_parameter_is_found_from_the_definition() {
        let mut host = drawing();
        let out = eval(
            &mut host,
            &format!(
                r#"{FIND}
              (princ (list "DYN" (vla-get-IsDynamicBlock i1) (vla-get-IsDynamicBlock i2) (vla-get-IsDynamicBlock def))) (terpri)
              (princ (list "HAS" (vla-get-HasExtensionDictionary def) (vla-get-HasExtensionDictionary i1))) (terpri)
              (setq d (vlax-vla-object->ename (vla-GetExtensionDictionary def)))
              (setq g (dictsearch d "acad_enhancedblock"))
              (princ (list "GRAPH" (cdr (assoc 0 g)) (type (cdr (assoc 360 g))))) (terpri)
              (setq p (entget (cdr (assoc 360 g))))
              (princ (list "PAR" (cdr (assoc 0 p)) (cdr (assoc 301 p)) (cdr (assoc 92 p)))) (terpri)
              (foreach x p (if (= 303 (car x)) (princ (list "STATE" (cdr x)))))
              (princ (list "SHOWN" (cdr (assoc 0 (entget (cdr (assoc 332 p))))))) (terpri)
              (princ (list "NEXT" (cdr (assoc 0 (dictnext d T))) (dictnext d))) (terpri)
              (setq r (entget (cdr (assoc 330 (entget (tblobjname "BLOCK" "GATE"))))))
              (princ (list "REC" (cdr (assoc 0 r)) (cdr (assoc 2 r)) (equal d (cdr (assoc 360 r))))) (terpri)"#
            ),
        );
        for want in [
            r#"("DYN" :VLAX-TRUE :VLAX-TRUE :VLAX-TRUE)"#,
            r#"("HAS" :VLAX-TRUE :VLAX-FALSE)"#,
            r#"("GRAPH" "ACAD_EVALUATION_GRAPH" ENAME)"#,
            r#"("PAR" "BLOCKVISIBILITYPARAMETER" "Position" 2)"#,
            r#"("STATE" "Open")"#,
            r#"("STATE" "Shut")"#,
            r#"("SHOWN" "LINE")"#,
            r#"("NEXT" "ACAD_EVALUATION_GRAPH" nil)"#,
            r#"("REC" "BLOCK_RECORD" "GATE" T)"#,
        ] {
            assert!(out.contains(want), "{want}\n{out}");
        }
    }

    #[test]
    fn an_insert_gives_its_own_state() {
        let mut host = drawing();
        let out = eval(
            &mut host,
            &format!(
                r#"{FIND}
              (foreach i (list i1 i2)
                (foreach p (vlax-invoke i 'GetDynamicBlockProperties)
                  (princ (list "P" (vla-get-PropertyName p) (vlax-variant-value (vla-get-Value p))
                    (vla-get-AllowedValues p) (vla-get-ReadOnly p) (vla-get-UnitsType p) (vla-get-Description p)))
                  (terpri)))
              (setq p (car (vlax-invoke i2 'GetDynamicBlockProperties)))
              (princ (list "SAME" (vl-catch-all-error-p (vl-catch-all-apply 'vla-put-Value (list p "Shut")))
                "OTHER" (vl-catch-all-error-p (vl-catch-all-apply 'vla-put-Value (list p "Open")))))
              (terpri)"#
            ),
        );
        for want in [
            r#"("P" "Position" "Open" ("Open" "Shut") :VLAX-FALSE 0 "How it stands")"#,
            r#"("P" "Position" "Shut" ("Open" "Shut") :VLAX-FALSE 0 "How it stands")"#,
            r#"("SAME" nil "OTHER" T)"#,
        ] {
            assert!(out.contains(want), "{want}\n{out}");
        }
    }

    /// While a command waits for input, its copy of the drawing answers: the host here is empty.
    #[test]
    fn a_running_command_reads_its_copy_of_the_drawing() {
        use crate::context::{set_active_interactive, HostGuard};
        use crate::interactive::{InteractionMode, LispInteractiveBridge};
        use lisp_cad::bridge::{CadBridge, DxfValue};
        let copy = drawing().document().clone();
        let base = copy.next_handle();
        let insert = copy
            .entities()
            .find_map(|e| match e {
                EntityType::Insert(i) if i.insert_point.x == 2.0 => Some(i.common.handle.value()),
                _ => None,
            })
            .unwrap();
        let mut host = DebugHost::new(None);
        let _guard = HostGuard::new(&mut host);
        let (bridge, _command) =
            LispInteractiveBridge::new(String::new(), InteractionMode::Point, base, Some(copy));
        set_active_interactive(Some(bridge));
        let mut lisp = super::super::OpenCadRustBridge::new();
        let dynamic = lisp.block_is_dynamic("GATE");
        let name = lisp.effective_block_name(insert);
        let all = lisp.dynamic_properties("GATE", insert);
        let dictionary = lisp
            .block_record("GATE")
            .and_then(|r| lisp.extension_dictionary(r));
        let graph = dictionary.and_then(|d| lisp.dict_search(d, "ACAD_ENHANCEDBLOCK", false));
        let missing = lisp.ent_get(0xFFFF_FFFF, None);
        set_active_interactive(None);

        assert!(dynamic);
        assert_eq!(name.as_deref(), Some("GATE"));
        assert_eq!(all.unwrap()[0].value, DxfValue::Str("Shut".into()));
        let kind = (0, DxfValue::Str("ACAD_EVALUATION_GRAPH".into()));
        assert!(graph.unwrap().contains(&kind));
        assert!(missing.is_err());
    }

    #[test]
    fn a_plain_block_has_no_dynamic_data() {
        let mut host = DebugHost::new(None);
        let out = eval(
            &mut host,
            r#"
            (entmake '((0 . "BLOCK") (2 . "SYM") (70 . 0) (10 0.0 0.0 0.0)))
            (entmake '((0 . "POINT") (8 . "0") (10 0.0 0.0 0.0)))
            (entmake '((0 . "ENDBLK")))
            (entmake '((0 . "INSERT") (8 . "0") (2 . "SYM") (10 1.0 0.0 0.0)))
            (setq i (vlax-ename->vla-object (entlast)))
            (princ (list "PLAIN" (vla-get-IsDynamicBlock i) (vlax-invoke i 'GetDynamicBlockProperties)
              (vla-get-HasExtensionDictionary i)
              (vl-catch-all-error-p (vl-catch-all-apply 'vlax-invoke (list i 'GetExtensionDictionary)))))"#,
        );
        assert!(
            out.contains(r#"("PLAIN" :VLAX-FALSE nil :VLAX-FALSE T)"#),
            "{out}"
        );
    }
}
