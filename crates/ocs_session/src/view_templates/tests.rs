use super::*;
use document::entities::Viewport;
use document::tables::Layer;
use std::io::Cursor;

const RED: i32 = 0xC300_0001_u32 as i32;
const GREY: i32 = 0xC300_0008_u32 as i32;

const FREEZE: Settings = colored(Some(true), None);
const SHOW: Settings = colored(Some(false), None);
const PLAIN: Settings = colored(None, None);

const fn colored(frozen: Option<bool>, color: Option<i32>) -> Settings {
    Settings {
        frozen,
        color,
        linetype: None,
        lineweight: None,
        transparency: None,
    }
}

fn rule(pattern: &str, settings: Settings) -> Rule {
    Rule {
        pattern: pattern.into(),
        settings,
    }
}

/// A drawing with `layers`, a viewport for each of `N`, and the template "Plan"
/// of `rules`.
fn drawing<const N: usize>(layers: &[&str], rules: Vec<Rule>) -> (Document, i64, [Handle; N]) {
    let mut doc = Document::new();
    for name in layers {
        add_layer(&mut doc, name);
    }
    let viewports = std::array::from_fn(|_| {
        doc.add_entity(EntityType::Viewport(Box::new(Viewport::new())))
            .unwrap()
    });
    let id = new_id();
    store(
        &mut doc,
        &[ViewTemplate {
            id,
            name: "Plan".into(),
            scale: None,
            rules,
        }],
    );
    (doc, id, viewports)
}

fn add_layer(doc: &mut Document, name: &str) -> Handle {
    let mut layer = Layer::new(name);
    layer.handle = doc.allocate_handle();
    let handle = layer.handle;
    doc.layers.add(layer).unwrap();
    handle
}

fn set_rules(doc: &mut Document, rules: Vec<Rule>) {
    let mut all = templates(doc);
    all[0].rules = rules;
    store(doc, &all);
}

fn layer(doc: &Document, name: &str) -> Handle {
    doc.layers.get(name).unwrap().handle
}

fn shows(doc: &Document, viewport: Handle, name: &str) -> Settings {
    Shown::of(doc, &[viewport]).settings(viewport, layer(doc, name))
}

/// A change of one layer made without the template.
fn by_hand(doc: &mut Document, viewport: Handle, name: &str, settings: Settings) {
    let change = (layer(doc, name), shows(doc, viewport, name), settings);
    write(doc, &[(viewport, vec![change])]);
}

fn via_dwg(doc: &Document) -> Document {
    let bytes = document::DwgWriter::write_to_vec(doc).unwrap();
    document::DwgReader::from_stream(Cursor::new(bytes))
        .read()
        .unwrap()
}

fn via_dxf(doc: &Document) -> Document {
    let bytes = document::DxfWriter::new(doc).write_to_vec().unwrap();
    document::DxfReader::from_reader(Cursor::new(bytes))
        .unwrap()
        .read()
        .unwrap()
}

#[test]
fn a_pattern_names_layers_with_and_without_their_xref() {
    let matches = |pattern: &str, name: &str| rule(pattern, FREEZE).matches(name);
    assert!(matches("e-*", "E-LITE"));
    assert!(matches("E-*", "plan|E-LITE"));
    assert!(matches("E-*", "plan|core|E-LITE"));
    assert!(matches("plan|E-*", "Plan|E-LITE"));
    assert!(matches("E-LIT?", "E-LITE"));
    assert!(!matches("plan|E-*", "E-LITE"));
    assert!(!matches("plan|E-*", "site|E-LITE"));
    assert!(!matches("E-*", "E-site|A-WALL"));
    assert!(!matches("E-*", "THE-LITE"));
}

#[test]
fn the_lower_rule_wins_for_each_property_on_its_own() {
    let template = ViewTemplate {
        rules: vec![
            rule("E-*", FREEZE),
            rule("*", colored(None, Some(GREY))),
            rule("E-LITE", SHOW),
            rule(
                "E-L*",
                Settings {
                    lineweight: Some(50),
                    ..PLAIN
                },
            ),
        ],
        ..Default::default()
    };
    assert_eq!(
        template.settings_for("E-POWR"),
        colored(Some(true), Some(GREY))
    );
    let lite = Settings {
        lineweight: Some(50),
        ..colored(Some(false), Some(GREY))
    };
    assert_eq!(template.settings_for("E-LITE"), lite);
    assert_eq!(template.settings_for("A-WALL"), colored(None, Some(GREY)));
}

#[test]
fn every_linked_viewport_follows_the_template_and_no_other() {
    let (mut doc, id, [first, second, free]) = drawing(
        &["E-LITE", "A-FURN"],
        vec![rule("E-*", FREEZE), rule("A-*", colored(None, Some(GREY)))],
    );
    for viewport in [first, second] {
        let outcome = link(&mut doc, viewport, id).unwrap();
        assert_eq!(
            outcome,
            Outcome {
                changed: vec![viewport],
                restyled: vec![layer(&doc, "A-FURN")],
                replaced: 0,
            }
        );
    }
    assert_eq!(linked_viewports(&doc, id), [first, second]);
    assert_eq!(
        update(&mut doc, id),
        Outcome::default(),
        "nothing is left to do"
    );

    let linetype = doc.line_types.get("Continuous").unwrap().handle;
    let all = Settings {
        frozen: None,
        color: Some(RED),
        linetype: Some(linetype),
        lineweight: Some(35),
        transparency: Some(0x0200_0080),
    };
    set_rules(&mut doc, vec![rule("E-*", all)]);
    assert_eq!(
        update(&mut doc, id),
        Outcome {
            changed: vec![first, second],
            restyled: vec![layer(&doc, "E-LITE"), layer(&doc, "A-FURN")],
            replaced: 0,
        }
    );
    for viewport in [first, second] {
        assert_eq!(
            shows(&doc, viewport, "E-LITE"),
            all,
            "thawed, with the new overrides"
        );
        assert_eq!(
            shows(&doc, viewport, "A-FURN"),
            PLAIN,
            "no rule speaks of it any more"
        );
        assert!(exceptions(&doc, viewport).is_empty());
    }
    assert_eq!(shows(&doc, free, "E-LITE"), PLAIN);
    assert_eq!(link_of(&doc, free), None);
}

#[test]
fn a_changed_viewport_keeps_its_change_and_follows_in_the_rest() {
    let (mut doc, id, [viewport]) = drawing(
        &["E-LITE", "A-WALL"],
        vec![rule("E-*", colored(Some(true), Some(GREY)))],
    );
    link(&mut doc, viewport, id).unwrap();
    by_hand(&mut doc, viewport, "E-LITE", colored(Some(true), Some(RED)));
    by_hand(&mut doc, viewport, "A-WALL", FREEZE);
    let (lite, wall) = (layer(&doc, "E-LITE"), layer(&doc, "A-WALL"));
    let expected = [(lite, Property::Color), (wall, Property::Frozen)];
    assert_eq!(exceptions(&doc, viewport), expected);

    set_rules(&mut doc, vec![rule("E-*", colored(None, Some(7)))]);
    update(&mut doc, id);
    assert_eq!(shows(&doc, viewport, "E-LITE"), colored(None, Some(RED)));
    assert_eq!(shows(&doc, viewport, "A-WALL"), FREEZE);
    assert_eq!(exceptions(&doc, viewport), expected);

    assert_eq!(reset(&mut doc, viewport).changed, [viewport]);
    assert_eq!(
        shows(&doc, viewport, "E-LITE"),
        colored(None, Some(7)),
        "the newest value"
    );
    assert_eq!(shows(&doc, viewport, "A-WALL"), PLAIN);
    assert!(exceptions(&doc, viewport).is_empty());
    assert!(reset(&mut doc, viewport).changed.is_empty());
}

#[test]
fn a_new_layer_takes_the_rules_and_a_renamed_one_is_not_new() {
    let (mut doc, id, [viewport]) = drawing(&["E-LITE"], vec![rule("E-*", FREEZE)]);
    link(&mut doc, viewport, id).unwrap();
    by_hand(&mut doc, viewport, "E-LITE", PLAIN);
    doc.layers.rename("E-LITE", "E-LAMP").unwrap();
    add_layer(&mut doc, "E-POWR");
    assert_eq!(
        exceptions(&doc, viewport).len(),
        1,
        "a new layer is no exception"
    );

    assert_eq!(update(&mut doc, id).changed, [viewport]);
    assert_eq!(shows(&doc, viewport, "E-LAMP"), PLAIN);
    assert_eq!(shows(&doc, viewport, "E-POWR"), FREEZE);

    doc.layers.remove("E-LAMP");
    assert!(exceptions(&doc, viewport).is_empty(), "the layer is gone");
    update(&mut doc, id);
    assert_eq!(
        link_of(&doc, viewport).unwrap().layers.len(),
        doc.layers.iter().count()
    );
}

#[test]
fn the_first_link_replaces_what_a_rule_sets_and_keeps_the_rest() {
    let (mut doc, id, [viewport]) = drawing(
        &["E-LITE", "E-POWR", "A-WALL"],
        vec![rule("E-LITE", SHOW), rule("E-*", colored(None, Some(GREY)))],
    );
    by_hand(
        &mut doc,
        viewport,
        "E-LITE",
        colored(Some(true), Some(GREY)),
    );
    by_hand(&mut doc, viewport, "E-POWR", colored(Some(true), Some(RED)));
    by_hand(&mut doc, viewport, "A-WALL", FREEZE);

    // The freeze of E-LITE and the red of E-POWR; the grey was right already.
    assert_eq!(link(&mut doc, viewport, id).unwrap().replaced, 2);
    assert_eq!(shows(&doc, viewport, "E-LITE"), colored(None, Some(GREY)));
    assert_eq!(
        shows(&doc, viewport, "E-POWR"),
        colored(Some(true), Some(GREY))
    );
    assert_eq!(shows(&doc, viewport, "A-WALL"), FREEZE);
    let kept = [layer(&doc, "E-POWR"), layer(&doc, "A-WALL")];
    assert_eq!(
        exceptions(&doc, viewport),
        kept.map(|layer| (layer, Property::Frozen))
    );
}

#[test]
fn another_template_takes_over_and_the_exceptions_stay() {
    let (mut doc, id, [viewport]) =
        drawing(&["E-LITE", "E-POWR", "A-WALL"], vec![rule("E-*", FREEZE)]);
    link(&mut doc, viewport, id).unwrap();
    by_hand(&mut doc, viewport, "E-LITE", PLAIN);
    let other = new_id();
    let mut all = templates(&doc);
    all.push(ViewTemplate {
        id: other,
        name: "Power".into(),
        rules: vec![rule("A-*", FREEZE)],
        ..Default::default()
    });
    store(&mut doc, &all);

    assert_eq!(
        link(&mut doc, viewport, other).unwrap(),
        Outcome {
            changed: vec![viewport],
            ..Default::default()
        }
    );
    assert_eq!(link_of(&doc, viewport).unwrap().template, other);
    assert_eq!(shows(&doc, viewport, "E-POWR"), PLAIN);
    assert_eq!(shows(&doc, viewport, "A-WALL"), FREEZE);
    assert!(linked_viewports(&doc, id).is_empty());
}

#[test]
fn unlink_and_delete_leave_the_viewports_as_they_look() {
    let (mut doc, id, [first, second]) = drawing(
        &["E-LITE"],
        vec![rule("E-*", colored(Some(true), Some(RED)))],
    );
    let missing = id + 1;
    assert!(link(&mut doc, first, missing).is_none());
    let not_a_viewport = layer(&doc, "E-LITE");
    assert!(link(&mut doc, not_a_viewport, id).is_none());
    link(&mut doc, first, id).unwrap();
    link(&mut doc, second, id).unwrap();

    assert!(unlink(&mut doc, first) && !unlink(&mut doc, first));
    assert_eq!(linked_viewports(&doc, id), [second]);
    assert!(!delete(&mut doc, missing) && delete(&mut doc, id));
    assert!(templates(&doc).is_empty() && templates_record(&doc).is_none());
    for viewport in [first, second] {
        assert_eq!(link_of(&doc, viewport), None);
        assert_eq!(
            shows(&doc, viewport, "E-LITE"),
            colored(Some(true), Some(RED))
        );
    }
}

/// An ID is no count: a link that another program copies into another drawing
/// must not find a template there.
#[test]
fn template_ids_are_random() {
    let ids: Vec<i64> = (0..100).map(|_| new_id()).collect();
    let different: std::collections::HashSet<_> = ids.iter().collect();
    assert_eq!(different.len(), ids.len());
    assert!(ids.iter().all(|id| *id > 0) && ids.iter().any(|id| *id > i64::from(u32::MAX)));
}

#[test]
fn a_link_remembers_the_scale_that_the_template_set() {
    let (mut doc, id, [first, second]) = drawing(&["E-LITE"], vec![rule("E-*", FREEZE)]);
    assert!(!set_link_scale(&mut doc, first, Some(0.5)), "no link");
    link(&mut doc, first, id).unwrap();
    link(&mut doc, second, id).unwrap();
    let layers = link_of(&doc, first).unwrap().layers;
    assert!(set_link_scale(&mut doc, first, Some(0.5)));
    assert!(!set_link_scale(&mut doc, first, Some(0.5)), "no change");
    let set = link_of(&doc, first).unwrap();
    assert_eq!((set.scale, set.layers), (Some(0.5), layers));
    assert_eq!(link_of(&doc, second).unwrap().scale, None);
    assert!(set_link_scale(&mut doc, first, None));
    assert_eq!(link_of(&doc, first).unwrap().scale, None);

    unlink_all(&mut doc, [first, second]);
    assert!(linked_viewports(&doc, id).is_empty());
}

#[test]
fn a_removed_override_leaves_those_of_other_viewports() {
    let string = |text: &str| XRecordEntry::string(102, text);
    let color = |viewport: u64, color: i32| {
        [
            XRecordEntry::handle(335, Handle::new(viewport)),
            XRecordEntry::int32(420, color),
        ]
    };
    let open = "{ADSK_LYR_COLOR_OVERRIDE";
    // A section each for viewports 4 and 5, one for 1, and one that 2, 1 and 3
    // share.
    let mut others = Vec::new();
    for viewport in [4, 5] {
        others.push(string(open));
        others.extend(color(viewport, RED));
        others.push(string("}"));
    }
    let mut entries = others.clone();
    entries.push(string(open));
    entries.extend(color(1, RED));
    entries.extend([string("}"), string(open)]);
    entries.extend(
        color(2, RED)
            .into_iter()
            .chain(color(1, GREY))
            .chain(color(3, GREY)),
    );
    entries.push(string("}"));
    remove_viewport(&mut entries, Handle::new(1));

    let mut left = others;
    left.push(string(open));
    left.extend(color(2, RED).into_iter().chain(color(3, GREY)));
    left.push(string("}"));
    assert_eq!(entries, left);

    let (mut doc, _, [viewport]) = drawing(&["E-LITE"], vec![]);
    by_hand(&mut doc, viewport, "E-LITE", colored(None, Some(RED)));
    let lite = layer(&doc, "E-LITE");
    assert!(doc.xrecord(lite, "ADSK_XREC_LAYER_COLOR_OVR").is_some());
    by_hand(&mut doc, viewport, "E-LITE", PLAIN);
    assert!(
        doc.xrecord(lite, "ADSK_XREC_LAYER_COLOR_OVR").is_none(),
        "no empty record is left"
    );
}

/// A layer gets an extension dictionary for an override only.
#[test]
fn a_freeze_adds_nothing_to_the_layer() {
    let rules = vec![rule("E-*", FREEZE), rule("A-*", colored(None, Some(RED)))];
    let (mut doc, id, [viewport]) = drawing(&["E-LITE", "A-WALL"], rules);
    link(&mut doc, viewport, id).unwrap();
    set_rules(&mut doc, vec![rule("A-*", colored(None, Some(GREY)))]);
    update(&mut doc, id);
    let owned = doc.owned_dictionaries();
    assert!(!owned.contains_key(&layer(&doc, "E-LITE")));
    assert!(owned.contains_key(&layer(&doc, "A-WALL")));
}

#[test]
fn a_purged_linetype_is_not_written() {
    let gone = Settings {
        linetype: Some(Handle::new(0xFFFF)),
        ..colored(None, Some(RED))
    };
    let (mut doc, id, [viewport]) = drawing(&["E-LITE"], vec![rule("E-*", gone)]);
    link(&mut doc, viewport, id).unwrap();
    assert_eq!(shows(&doc, viewport, "E-LITE"), colored(None, Some(RED)));
    assert!(exceptions(&doc, viewport).is_empty());
}

/// Templates and links of a large drawing come back from both formats, and an
/// exception made in the file is found.
#[test]
fn templates_and_links_are_kept_in_the_drawing() {
    let names: Vec<String> = (0..1200).map(|n| format!("E-{n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (mut doc, id, [viewport]) = drawing(&names, vec![]);
    let linetype = doc.line_types.get("Continuous").unwrap().handle;
    let rules = vec![
        rule("*", FREEZE),
        rule(
            "E-?",
            Settings {
                linetype: Some(linetype),
                lineweight: Some(-3),
                ..colored(Some(false), Some(RED))
            },
        ),
        rule(
            "plan|*",
            Settings {
                transparency: Some(0x0200_0080),
                ..PLAIN
            },
        ),
    ];
    let mut all = vec![
        ViewTemplate {
            id,
            name: "Plan \"A\" é".into(),
            scale: Some("1:100".into()),
            rules,
        },
        ViewTemplate {
            id: new_id(),
            name: "Empty".into(),
            ..Default::default()
        },
    ];
    store(&mut doc, &all);
    link(&mut doc, viewport, id).unwrap();
    let mut linked = link_of(&doc, viewport).unwrap();
    linked.scale = Some(0.01);
    store_link(&mut doc, viewport, &linked);
    assert!(linked.layers.len() > 1200);
    by_hand(&mut doc, viewport, "E-1", colored(None, Some(GREY)));

    for (format, mut back) in [("DWG", via_dwg(&doc)), ("DXF", via_dxf(&doc))] {
        assert_eq!(templates(&back), all, "{format}");
        assert_eq!(linked_viewports(&back, id), [viewport], "{format}");
        assert_eq!(link_of(&back, viewport).unwrap(), linked, "{format}");
        let own = [Property::Color, Property::Linetype, Property::Lineweight];
        assert_eq!(
            exceptions(&back, viewport),
            own.map(|p| (layer(&back, "E-1"), p)),
            "{format}"
        );
        assert_eq!(
            update(&mut back, id),
            Outcome::default(),
            "{format}: opening leaves nothing to do"
        );
    }
    all.remove(0);
    store(&mut doc, &all);
    assert_eq!(templates(&via_dwg(&doc)), all);
}

/// The editor's list agrees with the rules, for patterns with and without a
/// wildcard, of this drawing and of xrefs.
#[test]
fn each_rule_lists_its_layers_and_what_a_lower_rule_takes_over() {
    let names = [
        "E-LITE",
        "E-LITE-FIXT",
        "plan|E-POWR",
        "plan|A-WALL",
        "A-WALL",
    ]
    .map(String::from);
    let rules = vec![
        rule("e-*", FREEZE),
        rule("A-WALL", colored(None, Some(RED))),
        rule("plan|a-wall", colored(Some(true), None)),
        rule("*WALL", colored(Some(true), Some(7))),
        rule("E-LITE-FIXT", colored(Some(false), None)),
        rule("A-DOOR", FREEZE),
        rule("plan|*", Settings::default()),
    ];
    let matched = matched_layers(&rules, &names);
    assert_eq!(
        matched,
        vec![
            vec![(0, Taken::No), (1, Taken::Fully(4)), (2, Taken::No)],
            vec![(3, Taken::Fully(3)), (4, Taken::Fully(3))],
            vec![(3, Taken::Fully(3))],
            vec![(3, Taken::No), (4, Taken::No)],
            vec![(1, Taken::No)],
            vec![],
            vec![(2, Taken::No), (3, Taken::No)],
        ]
    );
    for (rule, layers) in rules.iter().zip(&matched) {
        let listed: Vec<&String> = layers.iter().map(|(layer, _)| &names[*layer]).collect();
        let matching: Vec<&String> = names.iter().filter(|name| rule.matches(name)).collect();
        assert_eq!(listed, matching, "{}", rule.pattern);
    }

    let partly = [
        rule("E-LITE", colored(Some(true), Some(RED))),
        rule("E-*", FREEZE),
    ];
    assert_eq!(matched_layers(&partly, &names)[0], [(0, Taken::Partly(1))]);
}

#[test]
fn an_edit_leaves_the_templates_it_did_not_touch() {
    let template = |id, name: &str| ViewTemplate {
        id,
        name: name.into(),
        ..Default::default()
    };
    let base = [template(1, "One"), template(2, "Two"), template(3, "Three")];
    // Meanwhile a command changed "Two", removed "Three" and made "Four".
    let stored = vec![
        template(1, "One"),
        template(2, "Two by hand"),
        template(4, "Four"),
    ];
    let edited = [
        template(1, "One edited"),
        template(2, "Two"),
        template(3, "Three edited"),
        template(5, "Five"),
    ];
    let ids = |all: Vec<ViewTemplate>| -> Vec<(i64, String)> {
        all.into_iter().map(|one| (one.id, one.name)).collect()
    };
    let named = |all: &[(i64, &str)]| -> Vec<(i64, String)> {
        all.iter()
            .map(|(id, name)| (*id, name.to_string()))
            .collect()
    };
    assert_eq!(
        ids(merged(stored.clone(), &base, &edited)),
        named(&[
            (1, "One edited"),
            (2, "Two by hand"),
            (4, "Four"),
            (3, "Three edited"),
            (5, "Five")
        ])
    );
    assert_eq!(
        ids(merged(stored, &base, &base[..1])),
        named(&[(1, "One"), (4, "Four")])
    );
}

fn set_of(layers: &[Handle]) -> FxHashSet<Handle> {
    layers.iter().copied().collect()
}

/// The layers of one step, with what each viewport had, and nothing else.
#[test]
fn a_step_applies_the_rules_to_its_own_layers() {
    let (mut doc, id, [first, second]) = drawing(&["E-LITE"], vec![rule("E-*", FREEZE)]);
    for viewport in [first, second] {
        link(&mut doc, viewport, id).unwrap();
    }
    by_hand(&mut doc, first, "E-LITE", PLAIN);
    let waits = add_layer(&mut doc, "E-WAITS");
    let new = add_layer(&mut doc, "E-NEW");
    let plain = add_layer(&mut doc, "S-BEAM");
    assert_eq!(waiting_layers(&doc), 2);

    let outcome = follow_layers(&mut doc, &set_of(&[new, plain]));
    assert_eq!(outcome.changed, [first, second]);
    for viewport in [first, second] {
        assert_eq!(shows(&doc, viewport, "E-NEW"), FREEZE);
        assert_eq!(shows(&doc, viewport, "E-WAITS"), PLAIN);
        let seen: Vec<Handle> = link_of(&doc, viewport)
            .unwrap()
            .layers
            .into_iter()
            .map(|(layer, _)| layer)
            .collect();
        assert!(!seen.contains(&waits));
        assert!(seen.contains(&plain) && seen.contains(&layer(&doc, "E-LITE")));
        assert!(seen.is_sorted());
    }
    assert_eq!(exceptions(&doc, first).len(), 1, "the exception stays one");
    assert_eq!(waiting_layers(&doc), 1);

    let other = add_layer(&mut doc, "S-SLAB");
    assert_eq!(
        follow_layers(&mut doc, &set_of(&[other])).changed,
        [],
        "no viewport looks different"
    );
    update(&mut doc, id);
    assert_eq!(shows(&doc, second, "E-WAITS"), FREEZE);
    assert_eq!(waiting_layers(&doc), 0);
}

/// A layer waits when an update would change it. A Show rule leaves a new layer
/// as it is, and a template without viewports has nothing to update.
#[test]
fn only_layers_that_a_linked_template_changes_wait() {
    let rules = vec![rule("E-*", colored(None, Some(RED))), rule("P-*", SHOW)];
    let (mut doc, id, [viewport]) = drawing(&[], rules);
    assert!(has_templates(&doc));
    add_layer(&mut doc, "E-EARLY");
    assert_eq!(waiting_layers(&doc), 0);
    link(&mut doc, viewport, id).unwrap();
    add_layer(&mut doc, "P-PIPE");
    assert_eq!(waiting_layers(&doc), 0);
    add_layer(&mut doc, "E-LITE");
    assert_eq!(waiting_layers(&doc), 1);
    store(&mut doc, &[]);
    assert!(!has_templates(&doc));
    assert_eq!(waiting_layers(&doc), 0);
}

/// A command may add a layer frozen in every viewport. A rule that shows it
/// wins there, as at a first link, and the outcome counts it.
#[test]
fn a_rule_wins_over_what_the_step_set_on_its_new_layer() {
    let (mut doc, id, [first, second]) = drawing(&[], vec![rule("E-*", SHOW)]);
    for viewport in [first, second] {
        link(&mut doc, viewport, id).unwrap();
    }
    let new = add_layer(&mut doc, "E-NEW");
    for viewport in [first, second] {
        by_hand(&mut doc, viewport, "E-NEW", FREEZE);
    }
    let outcome = follow_layers(&mut doc, &set_of(&[new]));
    assert_eq!(
        (outcome.replaced, outcome.changed),
        (2, vec![first, second])
    );
    assert_eq!(shows(&doc, first, "E-NEW"), PLAIN);
}
