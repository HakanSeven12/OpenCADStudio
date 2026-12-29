//! Block definitions as objects: their table record, the walk over their members with
//! `entnext`, and making a definition or adding members to it.

use super::{attrib_chains, find_insert_child, InsertChild};
use crate::context::{active_interactive, get_global_sender, with_host};
use lisp_cad::bridge::DxfValue;
use ocs_plugin_api::host::codec::entities::{Block, BlockEnd, Point};
use ocs_plugin_api::host::codec::tables::BlockRecord;
use ocs_plugin_api::host::codec::types::Vector3;
use ocs_plugin_api::host::Document as CadDocument;
use ocs_plugin_api::host::{EntityType, Handle, HostApi, LayerConfig, TableOperation};

fn is_snapshot_only(name: &str) -> bool {
    active_interactive().is_some_and(|a| a.coordinator.is_snapshot_only_block(name))
}

fn mark_snapshot_only(name: &str) {
    if let Some(active) = active_interactive() {
        active.coordinator.mark_snapshot_only_block(name);
    }
}

fn take_snapshot_only(name: &str) -> bool {
    active_interactive().is_some_and(|a| a.coordinator.take_snapshot_only_block(name))
}

fn validate_snapshot_block_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("a block name cannot be empty".into());
    }
    if trimmed.starts_with('*') {
        return Err("a block name cannot start with '*'".into());
    }
    if trimmed
        .chars()
        .any(|c| matches!(c, '<' | '>' | '/' | '\\' | '"' | ':' | ';' | '?' | '*' | '|' | ',' | '=' | '`'))
    {
        return Err(format!("invalid block name {trimmed:?}"));
    }
    Ok(trimmed.to_owned())
}

/// The entities of a block in drawing order, without its begin and end markers.
pub(super) fn members(doc: &CadDocument, record: &BlockRecord) -> Vec<u64> {
    let drawn = |e: &EntityType| {
        !matches!(
            e,
            EntityType::Block(_)
                | EntityType::BlockEnd(_)
                | EntityType::AttributeEntity(_)
                | EntityType::Seqend(_)
        )
    };
    let listed: Vec<u64> = record
        .entity_handles
        .iter()
        .filter(|h| doc.get_entity(**h).is_some_and(drawn))
        .map(|h| h.value())
        .collect();
    if !listed.is_empty() || record.handle.is_null() {
        return listed;
    }
    doc.entities()
        .filter(|e| e.common().owner_handle == record.handle && drawn(e))
        .map(|e| e.common().handle.value())
        .collect()
}

pub(super) fn base_point(doc: &CadDocument, record: &BlockRecord) -> Vector3 {
    match doc.get_entity(record.block_entity_handle) {
        Some(EntityType::Block(begin)) => begin.base_point,
        _ => record.base_point,
    }
}

/// `tblsearch` / `tblnext` of a block.
pub(super) fn block_to_dxf(doc: &CadDocument, record: &BlockRecord) -> Vec<(i16, DxfValue)> {
    // The spaces are drawn in, not defined: `entnext` walks them.
    let definition = !record.is_layout();
    let members = if definition {
        members(doc, record)
    } else {
        Vec::new()
    };
    let has_attdef = members.iter().any(|h| {
        matches!(
            doc.get_entity(Handle::new(*h)),
            Some(EntityType::AttributeDefinition(_))
        )
    });
    let base = base_point(doc, record);
    let flags = i64::from(record.flags.anonymous)
        | if has_attdef { 2 } else { 0 }
        | if record.flags.is_xref { 4 } else { 0 }
        | if record.flags.is_xref_overlay { 8 } else { 0 };
    let mut list = vec![
        (0, DxfValue::Str("BLOCK".into())),
        (2, DxfValue::Str(record.name.clone())),
        (70, DxfValue::Int(flags)),
        (4, DxfValue::Str(record.description.clone())),
        (10, DxfValue::Point([base.x, base.y, base.z])),
    ];
    if !record.xref_path.is_empty() {
        list.push((1, DxfValue::Str(record.xref_path.clone())));
    }
    let end = record.block_end_handle;
    let first = members
        .first()
        .copied()
        .or_else(|| doc.get_entity(end).map(|_| end.value()));
    if let Some(first) = first.filter(|_| definition) {
        list.push((-2, DxfValue::Handle(first)));
    }
    list
}

pub(super) fn record_handle(doc: &CadDocument, name: &str) -> Option<u64> {
    doc.block_records.get(name).map(|r| r.handle.value())
}

pub(super) fn first_member(doc: &CadDocument, name: &str) -> Option<u64> {
    members(doc, doc.block_records.get(name)?).first().copied()
}

/// `entnext` from an entity inside a block definition. `None`: `handle` is not inside one;
/// `Some(None)`: it is the last.
pub(super) fn next_member(doc: &CadDocument, handle: u64) -> Option<Option<u64>> {
    let definition = |owner: Handle| {
        doc.block_records
            .iter()
            .find(|r| !owner.is_null() && r.handle == owner && !r.is_layout())
    };
    let after = |record: &BlockRecord, handle: u64| {
        let all = members(doc, record);
        let at = all.iter().position(|h| *h == handle)?;
        all.get(at + 1).copied()
    };
    let chain_of = |insert: Handle| attrib_chains(doc).into_iter().find(|c| c.insert == insert);

    if let Some(entity) = doc.get_entity(Handle::new(handle)) {
        if !matches!(
            entity,
            EntityType::AttributeEntity(_) | EntityType::Seqend(_)
        ) {
            let record = definition(entity.common().owner_handle)?;
            if let EntityType::Insert(insert) = entity {
                if !insert.attributes.is_empty() {
                    if let Some(first) =
                        chain_of(insert.common.handle).and_then(|c| c.attribs.first().copied())
                    {
                        return Some(Some(first));
                    }
                }
            }
            return Some(after(record, handle));
        }
    }
    let (insert, child) = find_insert_child(doc, handle)?;
    let record = definition(insert.common.owner_handle)?;
    let InsertChild::Attrib(at) = child else {
        return Some(after(record, insert.common.handle.value()));
    };
    let chain = chain_of(insert.common.handle)?;
    Some(Some(
        chain.attribs.get(at + 1).copied().unwrap_or(chain.seqend),
    ))
}

/// The drawing as the host holds it. While a command is interactive `document()` is the
/// command's own copy.
pub(super) fn host_document(h: &dyn HostApi) -> CadDocument {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    if active_interactive().is_some() {
        if let Some(sender) = get_global_sender() {
            if let Ok(PluginResponse::Document(doc)) =
                sender.request(PluginRequest::DocumentSnapshot)
            {
                return *doc;
            }
        }
    }
    h.document().clone()
}

fn host_entity(h: &dyn HostApi, handle: Handle) -> Option<EntityType> {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    if active_interactive().is_some() {
        if let Some(sender) = get_global_sender() {
            let handles = vec![handle];
            if let Ok(PluginResponse::GetEntitiesBatchResult(Ok(found))) =
                sender.request(PluginRequest::GetEntitiesBatch { handles })
            {
                return found.into_iter().next().flatten();
            }
        }
    }
    h.document().get_entity(handle).cloned()
}

/// A point that is in the drawing only for a moment. While a command is interactive, the
/// entities it made are not in the host yet but already have handles; the point takes the next
/// one, so the host continues above them.
fn add_stand_in(h: &mut dyn HostApi) -> Result<Handle, String> {
    let mut point = Point::new();
    point.common.layer = "0".into();
    if let Some(active) = active_interactive() {
        point.common.handle = active.allocate_handle();
    }
    let handle = h.add_entity(EntityType::Point(point));
    if handle.is_null() {
        return Err("layer 0 is locked".into());
    }
    Ok(handle)
}

/// Let the host hand out handles above those of the entities a command has not committed yet.
pub(super) fn pass_uncommitted_handles(h: &mut dyn HostApi) -> Result<(), String> {
    if active_interactive().is_some_and(|a| a.has_uncommitted_handles()) {
        let stand_in = add_stand_in(h)?;
        h.remove_entity(stand_in);
    }
    Ok(())
}

/// Change the copy of the drawing an interactive command works on.
pub(super) fn edit_snapshot(edit: impl FnOnce(&mut CadDocument)) {
    if let Some(active) = active_interactive() {
        if let Ok(mut guard) = active.doc_snapshot.lock() {
            if let Some(doc) = guard.as_mut() {
                edit(doc);
            }
        }
    }
}

/// A block definition without entities, with its base point at `base_point`.
pub(super) fn make_block(name: &str, base_point: [f64; 3]) -> Result<(), String> {
    enum MakeBlockError {
        Unhosted,
        Other(String),
    }

    let host_res: Result<(), MakeBlockError> = with_host(|h| {
        // The host makes a block from drawn entities only.
        let stand_in = match add_stand_in(h) {
            Ok(handle) => handle,
            Err(err) => {
                // During an interactive `grread` cursor-move step, the host serves
                // `CursorMove` unhosted (`AddEntity` returns `Handle::NULL`). Only
                // fall back to `doc_snapshot` in that specific unhosted case; pass
                // every other host error (including refused block names) straight on.
                if active_interactive().is_some_and(|a| a.coordinator.is_answered_move()) {
                    return Err(MakeBlockError::Unhosted);
                }
                return Err(MakeBlockError::Other(err));
            }
        };
        let made = h.table_operation(TableOperation::BlockCreate {
            name: name.to_owned(),
            entities: vec![stand_in],
            base_point,
            erase_originals: false,
            description: None,
        });
        h.remove_entity(stand_in);
        made.map_err(MakeBlockError::Other)?;
        let mut doc = host_document(h);
        let Some(record) = doc.block_records.get(name).cloned() else {
            return Err(MakeBlockError::Other(format!("block \"{name}\" was not made")));
        };
        for member in members(&doc, &record) {
            h.remove_entity(Handle::new(member));
            doc.remove_entity(Handle::new(member));
        }
        h.set_dirty();
        h.bump_geometry();
        if let Some(active) = active_interactive() {
            active.reserve_handles_below(doc.next_handle());
            let mut record = record;
            record.entity_handles.clear();
            let markers: Vec<EntityType> = [record.block_entity_handle, record.block_end_handle]
                .into_iter()
                .filter_map(|m| doc.get_entity(m).cloned())
                .collect();
            edit_snapshot(|copy| {
                if copy.block_records.get(name).is_none() {
                    let _ = copy.block_records.add(record);
                    for marker in markers {
                        let _ = copy.add_entity(marker);
                    }
                }
            });
        }
        Ok(())
    })
    .map_err(|e| MakeBlockError::Other(e.to_string()))
    .and_then(|inner| inner);

    match host_res {
        Ok(()) => Ok(()),
        Err(MakeBlockError::Other(err)) => Err(err),
        Err(MakeBlockError::Unhosted) => {
            let Some(active) = active_interactive() else {
                return Err("layer 0 is locked".into());
            };
            let validated_name = validate_snapshot_block_name(name)?;
            if base_point.iter().any(|v| !v.is_finite()) {
                return Err("the block base point must be finite".into());
            }
            let (layer_0_locked, already_exists) = active
                .doc_snapshot
                .lock()
                .ok()
                .and_then(|g| {
                    g.as_ref().map(|doc| {
                        let locked = doc
                            .layers
                            .iter()
                            .any(|l| l.name.eq_ignore_ascii_case("0") && l.is_locked());
                        let exists = doc.block_records.get(&validated_name).is_some();
                        (locked, exists)
                    })
                })
                .unwrap_or((false, false));
            if layer_0_locked {
                return Err("layer 0 is locked".into());
            }
            if already_exists {
                return Err(format!("block {validated_name:?} already exists"));
            }
            let owner = active.allocate_handle();
            let begin = active.allocate_handle();
            let end = active.allocate_handle();
            let base = Vector3::new(base_point[0], base_point[1], base_point[2]);
            let mut record = BlockRecord::new(validated_name.clone());
            record.handle = owner;
            record.block_entity_handle = begin;
            record.block_end_handle = end;
            record.base_point = base;
            let mut begin_ent = EntityType::Block(Box::new(Block::new(validated_name.clone(), base)));
            begin_ent.common_mut().handle = begin;
            begin_ent.common_mut().owner_handle = owner;
            let mut end_ent = EntityType::BlockEnd(BlockEnd::new());
            end_ent.common_mut().handle = end;
            end_ent.common_mut().owner_handle = owner;
            edit_snapshot(|copy| {
                if copy.block_records.get(&validated_name).is_none() {
                    let _ = copy.block_records.add(record);
                    let _ = copy.add_entity(begin_ent);
                    let _ = copy.add_entity(end_ent);
                }
            });
            mark_snapshot_only(&validated_name);
            Ok(())
        }
    }
}

/// Add `entity` to the definition of `block`.
pub(super) fn add_member(block: &str, entity: EntityType) -> Result<u64, String> {
    let mut pending = Some(entity);
    if is_snapshot_only(block) {
        if let Some(active) = active_interactive() {
            let handle = active.allocate_handle();
            let mut added = false;
            edit_snapshot(|copy| {
                let owner = copy.block_records.get(block).map(|r| r.handle);
                if let Some(owner) = owner {
                    if let Some(mut ent) = pending.take() {
                        if let EntityType::Insert(ins) = &mut ent {
                            for attr in &mut ins.attributes {
                                let ah = active.allocate_handle();
                                if !ah.is_null() {
                                    attr.common.handle = ah;
                                    attr.common.owner_handle = handle;
                                }
                            }
                            if !ins.attributes.is_empty() {
                                let sh = active.allocate_handle();
                                if !sh.is_null() {
                                    ins.seqend_handle = Some(sh);
                                }
                            }
                        }
                        ent.common_mut().handle = handle;
                        ent.common_mut().owner_handle = owner;
                        let _ = copy.add_entity(ent);
                        if let Some(rec) = copy.block_records.get_mut(block) {
                            rec.entity_handles.push(handle);
                        }
                        added = true;
                    }
                }
            });
            if added {
                return Ok(handle.value());
            }
        }
    }
    let entity = pending.ok_or_else(|| "missing entity".to_string())?;
    with_host(|h| {
        pass_uncommitted_handles(h)?;
        let layer = entity.common().layer.clone();
        if !layer.is_empty() && layer != "0" && !h.document().layers.contains(&layer) {
            let _ = h.add_layer(LayerConfig {
                name: layer,
                ..Default::default()
            });
        }
        let handle = h.table_operation(TableOperation::BlockEntityAdd {
            block: block.to_owned(),
            entity,
        })?;
        h.set_dirty();
        h.bump_geometry();
        if let Some(active) = active_interactive() {
            let made = host_entity(h, handle);
            let mut highest = handle.value();
            if let Some(EntityType::Insert(insert)) = &made {
                let own = insert.attributes.iter().map(|a| a.common.handle.value());
                highest = own
                    .chain(insert.seqend_handle.map(|s| s.value()))
                    .fold(highest, u64::max);
            }
            active.reserve_handles_below(highest + 1);
            if let Some(made) = made {
                edit_snapshot(|copy| {
                    if copy.get_entity(handle).is_none() {
                        let _ = copy.add_entity(made);
                    }
                });
            }
        }
        Ok(handle.value())
    })
    .map_err(|e| e.to_string())?
}

/// Delete a block definition. The host refuses one that is in use.
pub(super) fn delete_block(name: &str) -> Result<(), String> {
    if !take_snapshot_only(name) {
        super::table_op(TableOperation::BlockDelete {
            name: name.to_owned(),
        })?;
    }
    edit_snapshot(|copy| {
        let Some(record) = copy.block_records.remove(name) else {
            return;
        };
        for handle in record
            .entity_handles
            .iter()
            .chain([&record.block_entity_handle, &record.block_end_handle])
        {
            copy.remove_entity(*handle);
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::context::DebugHost;
    use ocs_plugin_api::host::HostApi;

    fn run(code: &str) -> (String, DebugHost) {
        let mut host = DebugHost::new(None);
        let ok = super::super::eval_lisp_expr(code, &mut host);
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(ok, "{out}");
        (out, host)
    }

    const MAKE: &str = r#"
      (entmake '((0 . "BLOCK") (2 . "SYM") (70 . 2) (10 0.0 0.0 0.0)))
      (entmake '((0 . "LINE") (8 . "0") (10 0.0 0.0 0.0) (11 5.0 0.0 0.0)))
      (entmake '((0 . "ATTDEF") (8 . "0") (10 0.0 0.0 0.0) (40 . 1.0) (1 . "") (2 . "TAG") (3 . "Tag") (70 . 0)))
      (entmake '((0 . "CIRCLE") (8 . "0") (10 2.0 0.0 0.0) (40 . 1.5)))
      (entmake '((0 . "ENDBLK")))
      (entmake '((0 . "POINT") (8 . "0") (10 9.0 9.0 0.0)))
      (defun kinds (e / r) (while e (setq r (cons (cdr (assoc 0 (entget e))) r) e (entnext e))) (reverse r))
    "#;

    #[test]
    fn a_definition_is_walked_from_its_record_and_from_its_object() {
        let (out, _) = run(&format!(
            r#"{MAKE}
              (setq r (tblsearch "BLOCK" "sym") b (tblobjname "BLOCK" "SYM"))
              (princ (list "REC" (cdr (assoc 2 r)) (cdr (assoc 70 r)) (cdr (assoc 4 r)) (cdr (assoc 10 r)))) (terpri)
              (princ (list "WALK" (kinds (cdr (assoc -2 r))))) (terpri)
              (princ (list "OBJ" (kinds (entnext b)) (cdr (assoc 0 (entget b))))) (terpri)
              (princ (list "OWNER" (if (assoc 330 (entget b)) T))) (terpri)
              (princ (list "DRAWN" (kinds (entnext)))) (terpri)"#
        ));
        assert!(
            out.contains(r#"("REC" "SYM" 2 "" (0.0 0.0 0.0))"#)
                || out.contains(r#"("REC" "SYM" 2 "" (0 0 0))"#),
            "{out}"
        );
        assert!(
            out.contains(r#"("WALK" ("LINE" "ATTDEF" "CIRCLE"))"#),
            "{out}"
        );
        assert!(
            out.contains(r#"("OBJ" ("LINE" "ATTDEF" "CIRCLE") "BLOCK")"#),
            "{out}"
        );
        assert!(out.contains(r#"("OWNER" T)"#), "{out}");
        assert!(out.contains(r#"("DRAWN" ("POINT"))"#), "{out}");
    }

    #[test]
    fn a_member_is_changed_inside_the_definition() {
        let (out, _) = run(&format!(
            r#"{MAKE}
              (setq doc (vla-get-Document (vlax-ename->vla-object (entlast))))
              (setq blk (vla-Item (vla-get-Blocks doc) "SYM"))
              (vlax-for o blk
                (if (= (vla-get-ObjectName o) "AcDbAttributeDefinition") (vla-put-LockPosition o :vlax-true))
                (if (= (vla-get-ObjectName o) "AcDbCircle") (vla-put-Radius o 4.0)))
              (setq e (cdr (assoc -2 (tblsearch "BLOCK" "SYM"))))
              (princ (list "COUNT" (vla-get-Count blk) (vla-get-ObjectName (vla-Item blk 0)))) (terpri)
              (princ (list "LOCK" (cdr (assoc 280 (entget (entnext e)))))) (terpri)
              (princ (list "RADIUS" (cdr (assoc 40 (entget (entnext (entnext e))))))) (terpri)"#
        ));
        assert!(out.contains(r#"("COUNT" 3 "AcDbLine")"#), "{out}");
        assert!(out.contains(r#"("LOCK" 1)"#), "{out}");
        assert!(out.contains(r#"("RADIUS" 4"#), "{out}");
    }

    #[test]
    fn a_definition_is_made_filled_and_deleted_with_the_vla_functions() {
        let (out, host) = run(r#"
          (entmake '((0 . "POINT") (8 . "0") (10 0.0 0.0 0.0)))
          (setq doc (vla-get-Document (vlax-ename->vla-object (entlast))))
          (entdel (entlast))
          (setq blocks (vla-get-Blocks doc))
          (princ (list "MISSING" (vl-catch-all-error-p (vl-catch-all-apply 'vla-Item (list blocks "DOT"))))) (terpri)
          (setq b (vla-Add blocks (vlax-3d-point '(0.0 0.0 0.0)) "DOT"))
          (princ (list "EMPTY" (vla-get-Name b) (vla-get-Count b) (entnext (tblobjname "BLOCK" "DOT")))) (terpri)
          (setq c (vla-AddCircle b (vlax-3d-point '(0.0 0.0 0.0)) 2.5))
          (vla-AddLine b (vlax-3d-point '(0.0 0.0 0.0)) (vlax-3d-point '(1.0 0.0 0.0)))
          (vla-put-Color c 3)
          (vla-put-Units b 6)
          (princ (list "FILLED" (vla-get-Count b) (vla-get-Units b) (vla-get-Radius (vla-Item b 0)) (vla-get-Color (vla-Item b 0)))) (terpri)
          (princ (list "AGAIN" (vla-get-Count (vla-Add blocks (vlax-3d-point '(0.0 0.0 0.0)) "dot")))) (terpri)
          (setq off (vla-Add blocks (vlax-3d-point '(1.0 0.0 0.0)) "OFF"))
          (princ (list "MOVED" (vlax-safearray->list (vlax-variant-value (vla-get-Origin off))))) (terpri)
          (princ (list "DRAWN" (entnext) (ssget "_X"))) (terpri)
          (vla-Add blocks (vlax-3d-point '(0.0 0.0 0.0)) "GONE")
          (vla-Delete (vla-Item blocks "GONE"))
          (princ (list "GONE" (tblsearch "BLOCK" "GONE"))) (terpri)
          (entmake '((0 . "LINE") (8 . "0") (10 0.0 0.0 0.0) (11 5.0 0.0 0.0)))
          (princ (list "SPACE" (cdr (assoc 0 (entget (entnext)))))) (terpri)
        "#);
        for part in [
            r#"("MISSING" T)"#,
            r#"("EMPTY" "DOT" 0 nil)"#,
            r#"("FILLED" 2 6 2.5 3)"#,
            r#"("AGAIN" 2)"#,
            r#"("MOVED" (1.0 0.0 0.0))"#,
            r#"("DRAWN" nil nil)"#,
            r#"("GONE" nil)"#,
            r#"("SPACE" "LINE")"#,
        ] {
            assert!(out.contains(part), "{part} missing in {out}");
        }
        assert_eq!(host.document().block_records.get("DOT").unwrap().units, 6);
    }

    #[test]
    fn an_insert_with_attributes_inside_a_definition_is_walked_through() {
        use ocs_plugin_api::host::codec::entities::{AttributeEntity, Insert, Line};
        use ocs_plugin_api::host::codec::types::Vector3;
        use ocs_plugin_api::host::{EntityType, Handle, TableOperation};
        let mut host = DebugHost::new(None);
        let mut insert = Insert::new("INNER", Vector3::new(0.0, 0.0, 0.0));
        let mut attribute = AttributeEntity::new("A".to_string(), "1".to_string());
        attribute.common.handle = Handle::new(0x7001);
        insert.attributes.push(attribute);
        let line = host.add_entity(EntityType::Line(Line::new()));
        host.table_operation(TableOperation::BlockCreate {
            name: "OUTER".into(),
            entities: vec![line],
            base_point: [0.0; 3],
            erase_originals: false,
            description: None,
        })
        .unwrap();
        for entity in [EntityType::Insert(Box::new(insert)), EntityType::Line(Line::new())] {
            host.table_operation(TableOperation::BlockEntityAdd {
                block: "OUTER".into(),
                entity,
            })
            .unwrap();
        }
        let ok = super::super::eval_lisp_expr(
            r#"(setq e (tblobjname "BLOCK" "OUTER") r nil)
               (while (setq e (entnext e)) (setq r (cons (cdr (assoc 0 (entget e))) r)))
               (princ (reverse r))"#,
            &mut host,
        );
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(ok, "{out}");
        assert!(
            out.contains(r#"("LINE" "INSERT" "ATTRIB" "SEQEND" "LINE")"#),
            "{out}"
        );
    }

    #[test]
    fn a_running_command_sees_the_block_and_no_handle_is_used_twice() {
        use crate::context::{set_active_interactive, HostGuard};
        use crate::interactive::{InteractionMode, LispInteractiveBridge};
        use ocs_plugin_api::host::codec::entities::{Circle, Line};
        use ocs_plugin_api::host::EntityType;
        let mut host = DebugHost::new(None);
        let copy = host.document().clone();
        let base = copy.next_handle();
        let _guard = HostGuard::new(&mut host);
        let (bridge, _command) =
            LispInteractiveBridge::new(String::new(), InteractionMode::Point, base, Some(copy));
        set_active_interactive(Some(bridge.clone()));
        let drawn = || bridge.add_pending_entity(EntityType::Line(Line::new()));
        let circle = || super::add_member("DOT", EntityType::Circle(Circle::new())).unwrap();

        let mut handles = vec![drawn(), drawn()];
        super::make_block("DOT", [0.0; 3]).unwrap();
        handles.push(drawn());
        let first = circle();
        let second = circle();
        handles.extend([first, second, drawn()]);
        let copy = bridge.doc_snapshot.lock().unwrap().clone().unwrap();
        set_active_interactive(None);

        let record = copy.block_records.get("DOT").expect("block in the copy");
        assert_eq!(super::members(&copy, record), [first, second]);
        assert_eq!(super::next_member(&copy, first), Some(Some(second)));
        assert_eq!(super::next_member(&copy, second), Some(None));
        handles.extend(
            [
                record.handle,
                record.block_entity_handle,
                record.block_end_handle,
            ]
            .map(|h| h.value()),
        );
        let count = handles.len();
        handles.sort_unstable();
        handles.dedup();
        assert_eq!(handles.len(), count, "{handles:?}");
    }
}

/// One symbol table operation in the host. During a command step the command's copy of the
/// drawing is brought up to date afterwards, so `tblsearch`, `tblnext` and the VLA table
/// objects see what the operation made, renamed or removed.
pub(crate) fn table_op_synced(h: &mut dyn HostApi, operation: TableOperation) -> Result<Handle, String> {
    let made = h.table_operation(operation)?;
    if let Some(active) = active_interactive() {
        let doc = host_document(h);
        active.reserve_handles_below(doc.next_handle());
        let pending_layers: Vec<String> = active
            .coordinator
            .pending_entities
            .lock()
            .map(|list| list.iter().map(|e| e.common().layer.trim().to_owned()).collect())
            .unwrap_or_default();
        edit_snapshot(|copy| {
            copy.layers = doc.layers.clone();
            copy.line_types = doc.line_types.clone();
            copy.text_styles = doc.text_styles.clone();
            copy.dim_styles = doc.dim_styles.clone();
            copy.app_ids = doc.app_ids.clone();
            copy.views = doc.views.clone();
            copy.ucss = doc.ucss.clone();
            copy.header.current_layer_name = doc.header.current_layer_name.clone();
            // Layers the command's uncommitted objects brought along stay.
            for name in pending_layers {
                if !name.is_empty() && name != "0" && !copy.layers.contains(&name) {
                    let mut l = ocs_plugin_api::host::codec::tables::Layer::new(&name);
                    l.handle = copy.allocate_handle();
                    let _ = copy.layers.add(l);
                }
            }
        });
    }
    Ok(made)
}
