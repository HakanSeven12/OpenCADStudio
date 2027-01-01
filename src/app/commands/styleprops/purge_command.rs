//! PURGE: the options of the command and what it removes.

use super::*;
use crate::app::commands::purge as pk;

/// The words of PURGE that name one kind.
const PURGE_WORDS: [(&[&str], usize); 13] = [
    (&["LAYERS", "LAYER", "LA"], pk::LAYERS),
    (&["TEXTSTYLES", "STYLES", "ST"], pk::TEXT_STYLES),
    (&["LINETYPES", "LTYPES", "LT"], pk::LINETYPES),
    (&["BLOCKS", "BLOCK", "B"], pk::BLOCKS),
    (&["DIMSTYLES", "D"], pk::DIM_STYLES),
    (&["MLEADERSTYLES", "ML"], pk::MLEADER_STYLES),
    (&["TABLESTYLES", "T"], pk::TABLE_STYLES),
    (&["MLINESTYLES", "M"], pk::MLINE_STYLES),
    (&["GROUPS", "G"], pk::GROUPS),
    (&["MATERIALS", "MA"], pk::MATERIALS),
    (&["REGAPPS", "R"], pk::REGAPPS),
    (&["ZEROLENGTH", "Z"], pk::ZERO_LENGTH),
    (&["EMPTYTEXT", "E"], pk::EMPTY_TEXT),
];

/// The kinds a PURGE option takes; `None` for a word it does not know.
fn purge_kinds(option: &str) -> Option<[bool; pk::KINDS]> {
    let mut kinds = [false; pk::KINDS];
    match option {
        // ALL takes every named kind; geometry only when asked
        // for, or by the dialog that lists it.
        "ALL" | "A" => kinds[..pk::ZERO_LENGTH].fill(true),
        "DIALOG" => kinds = [true; pk::KINDS],
        _ => {
            let (_, kind) = PURGE_WORDS.iter().find(|(words, _)| words.contains(&option))?;
            kinds[*kind] = true;
        }
    }
    Some(kinds)
}

pub(super) fn start_purge_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use pk::KINDS;
    let sub = cmd
        .split_whitespace()
        .nth(1)
        .unwrap_or("ALL")
        .to_uppercase();
    // An optional third word limits the purge to matching names
    // (`PURGE LAYERS A*,TMP`).
    let pattern = cmd.split_whitespace().nth(2).unwrap_or("*");
    let wanted = |name: &str| {
        pattern == "*"
            || pattern
                .split(',')
                .any(|p| crate::io::xref_model::wildcard_match(name, p.trim()))
    };
    // The Purge dialog's choice, when it runs the command.
    let only = app.dialogs.purge_only.take();
    let chosen =
        |kind: usize, name: &str| only.as_ref().is_none_or(|o| o.allows(kind, name));
    if matches!(sub.as_str(), "ORPHANED" | "O") {
        return Some(purge_orphaned(app, command_text, i));
    }
    let Some(kinds) = purge_kinds(&sub) else {
        app.command_line.push_error(&crate::tr!(
            "purge-dialog",
            "unknown-type",
            kind = sub.as_str()
        ));
        return Some(Task::none());
    };

    // Purging a block frees whatever only its members referenced
    // (nested blocks, layers, linetypes, styles), so those become
    // purgeable on the next pass — repeat until a pass removes
    // nothing, so one PURGE does what re-running it used to.
    let mut removed = [0usize; KINDS];
    let mut snapshot_pushed = false;
    // Keep APPID positions through filtering. This avoids cloning all names
    // and lets two records with the same display name be checked separately.
    let mut named_kinds = kinds;
    named_kinds[pk::REGAPPS] = false;
    loop {
        let open_edits: Vec<document::Handle> = app.tabs[i]
            .block_edits
            .iter()
            .map(|session| session.br_handle)
            .collect();
        let doc = &app.tabs[i].scene.session.document;
        let regapps: Vec<_> = if kinds[pk::REGAPPS] {
            pk::regapp_candidates(doc)
                .filter(|(_, name)| wanted(name) && chosen(pk::REGAPPS, name))
                .map(|(index, _)| index)
                .collect()
        } else {
            Vec::new()
        };
        let mut lists = pk::purge_pass(
            doc,
            &open_edits,
            named_kinds,
            &app.tabs[i].active_mleader_style,
        );
        for (kind, list) in lists.iter_mut().enumerate() {
            list.retain(|n| wanted(n) && chosen(kind, n));
        }
        if regapps.is_empty() && lists.iter().all(Vec::is_empty) {
            break;
        }
        // Snapshot the pre-purge document once, before the first
        // removal, so a single UNDO restores everything.
        if !snapshot_pushed {
            app.push_undo_snapshot(i, "Purge");
            snapshot_pushed = true;
        }

        // Count what actually went: an entry that cannot be
        // removed would otherwise be listed again on every pass
        // and never let the loop end.
        let mut gone = [0usize; KINDS];
        for (kind, list) in lists.iter().enumerate() {
            gone[kind] = remove_purged(&mut app.tabs[i].scene, kind, list, &regapps);
        }
        for (total, n) in removed.iter_mut().zip(gone) {
            *total += n;
        }
        if gone.iter().sum::<usize>() == 0 {
            break;
        }
    }
    if removed[pk::GROUPS] > 0 {
        app.tabs[i].scene.bump_groups_epoch();
    }

    // Remove draw-order tables whose owning blocks are gone.
    let n_sortents = if kinds[pk::BLOCKS] {
        drop_ownerless_draw_orders(app, i, snapshot_pushed)
    } else {
        0
    };

    report_purge(app, i, &removed, n_sortents);
    Some(app.finish_dispatch(command_text))
}

/// Removes the listed names of one kind; how many went.
fn remove_purged(
    scene: &mut crate::scene::Scene,
    kind: usize,
    list: &[String],
    regapps: &[usize],
) -> usize {
    match kind {
        // The service erases the definitions, their
        // members, both delimiters and any stale
        // draw-order table, as a delete does, all in one
        // pass.
        pk::BLOCKS => crate::scene::block_service::erase_unreferenced(scene, list),
        pk::REGAPPS => pk::remove_regapps(&mut scene.session.document, regapps),
        pk::ZERO_LENGTH | pk::EMPTY_TEXT => {
            let handles: Vec<document::Handle> =
                list.iter().filter_map(|n| pk::item_handle(n)).collect();
            scene.erase_entities(&handles);
            handles
                .iter()
                .filter(|h| scene.session.document.get_entity(**h).is_none())
                .count()
        }
        _ => {
            let doc = &mut scene.session.document;
            list.iter()
                .filter(|n| match kind {
                    pk::LAYERS => doc.layers.remove(n).is_some(),
                    pk::TEXT_STYLES => doc.text_styles.remove(n).is_some(),
                    pk::LINETYPES => doc.line_types.remove(n).is_some(),
                    pk::GROUPS | pk::MATERIALS => {
                        let handle =
                            doc.objects.values().find_map(|o| match o {
                                document::objects::ObjectType::Group(g)
                                    if kind == pk::GROUPS && g.name == **n =>
                                {
                                    Some(g.handle)
                                }
                                document::objects::ObjectType::Material(m)
                                    if kind == pk::MATERIALS
                                        && m.name == **n =>
                                {
                                    Some(m.handle)
                                }
                                _ => None,
                            });
                        handle.is_some_and(|h| {
                            crate::app::style_ops::remove_object(doc, h)
                        })
                    }
                    _ => pk::style_kind(kind).is_some_and(|style| {
                        crate::app::style_ops::remove_style(doc, style, n)
                    }),
                })
                .count()
        }
    }
}

/// Removes the draw-order tables whose owning blocks are gone; how many went.
/// `snapshot_pushed`: this PURGE already has its undo step.
fn drop_ownerless_draw_orders(app: &mut OpenCADStudio, i: usize, snapshot_pushed: bool) -> usize {
    let live_blocks: rustc_hash::FxHashSet<document::Handle> = app.tabs[i]
        .scene
        .session.document
        .block_records
        .iter()
        .map(|br| br.handle)
        .collect();
    let orphans: Vec<document::Handle> = app.tabs[i]
        .scene
        .session.document
        .objects
        .iter()
        .filter_map(|(h, o)| match o {
            document::objects::ObjectType::SortEntitiesTable(s)
                if !live_blocks.contains(&s.block_owner_handle) =>
            {
                Some(*h)
            }
            _ => None,
        })
        .collect();
    if !orphans.is_empty() {
        if !snapshot_pushed {
            app.push_undo_snapshot(i, "Purge");
        }
        for h in &orphans {
            app.tabs[i].scene.session.document.objects.remove(h);
        }
    }
    orphans.len()
}

/// Refreshes the lists that showed the purged names and says what went.
fn report_purge(
    app: &mut OpenCADStudio,
    i: usize,
    removed: &[usize; pk::KINDS],
    n_sortents: usize,
) {
    let purged: usize = removed.iter().sum();
    if purged > 0 || n_sortents > 0 {
        app.tabs[i].dirty = true;
        // Rebuild the layer/style/linetype panel and the ribbon's
        // style lists so the removed definitions disappear.
        app.refresh_layer_panel();
        app.sync_ribbon_styles();
        // Per-kind breakdown so the user sees exactly what went.
        let mut parts: Vec<String> = crate::ui::window::purge::ORDER
            .iter()
            .filter(|kind| removed[**kind] > 0)
            .map(|kind| {
                format!(
                    "{}: {}",
                    crate::ui::window::purge::kind_label(*kind),
                    removed[*kind]
                )
            })
            .collect();
        if n_sortents > 0 {
            parts.push(
                crate::tf!("{n_sortents} stale draw-order table(s)").into_owned(),
            );
        }
        app.command_line.push_output(
            crate::tf!(
                "PURGE: {} item(s) removed — {}.",
                purged + n_sortents,
                parts.join(", ")
            )
            .as_ref(),
        );
    } else {
        app.command_line
            .push_output(crate::t!("PURGE: nothing to purge.").as_ref());
    }
}

/// PURGE ORPHANED: extension dictionaries whose owner no longer exists (the
/// object they described was erased, e.g. GIS object data left behind by Map
/// exports), with everything they own. Only dictionaries the audit reports
/// with a dangling owner start a removal, so data still attached to a live
/// object, a table record or a table control stays.
fn purge_orphaned(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Task<Message> {
    use document::objects::ObjectType;
    use document::{AuditIssueCode, AuditLocation, Handle};
    let doc = &app.tabs[i].scene.session.document;
    let before = doc.objects.len();
    let report = doc.audit();
    let mut roots: Vec<Handle> = report
        .issues
        .iter()
        .filter_map(|issue| match (&issue.code, &issue.location) {
            (AuditIssueCode::DanglingReference, AuditLocation::Reference { owner: object, target })
                if doc.object_owner(*object) == Some(*target)
                    && matches!(doc.objects.get(object), Some(ObjectType::Dictionary(_))) =>
            {
                Some(*object)
            }
            _ => None,
        })
        .collect();
    roots.sort_unstable();
    roots.dedup();
    // Everything a removed object owns goes with it.
    let mut children: rustc_hash::FxHashMap<Handle, Vec<Handle>> = rustc_hash::FxHashMap::default();
    for handle in doc.objects.keys() {
        if let Some(owner) = doc.object_owner(*handle) {
            children.entry(owner).or_default().push(*handle);
        }
    }
    let mut gone: rustc_hash::FxHashSet<Handle> = rustc_hash::FxHashSet::default();
    let mut stack = roots.clone();
    while let Some(handle) = stack.pop() {
        if !gone.insert(handle) {
            continue;
        }
        if let Some(owned) = children.get(&handle) {
            stack.extend(owned.iter().copied());
        }
    }
    if gone.is_empty() {
        app.command_line
            .push_output(crate::t!("PURGE: nothing to purge.").as_ref());
        return app.finish_dispatch(command_text);
    }
    app.push_undo_snapshot(i, "Purge");
    let doc = &mut app.tabs[i].scene.session.document;
    doc.objects.retain(|handle, _| !gone.contains(handle));
    // A surviving dictionary must not keep an entry to what went.
    for object in doc.objects.values_mut() {
        match object {
            ObjectType::Dictionary(dictionary) => {
                dictionary.entries.retain(|(_, target)| !gone.contains(target));
            }
            ObjectType::DictionaryWithDefault(dictionary) => {
                dictionary.entries.retain(|(_, target)| !gone.contains(target));
            }
            _ => {}
        }
    }
    let removed = before - doc.objects.len();
    app.tabs[i].dirty = true;
    app.tabs[i].scene.rebuild_derived_caches();
    app.command_line.push_output(
        crate::tf!("PURGE: {} item(s) removed — {}.", removed, crate::t!("Orphaned")).as_ref(),
    );
    app.finish_dispatch(command_text)
}
