use super::*;

#[test]
fn a_mark_reads_back_as_it_was_written() {
    let mut document = Document::new();
    let insert = document
        .add_entity(EntityType::Insert(Insert::new(TITLE_BLOCK, Vector3::ZERO)))
        .unwrap();
    let title = Mark {
        viewport: Handle::new(0x2A),
        kind: Kind::Title,
    };
    let kind = Kind::Bar {
        units: Units::Imperial,
        target: 60.0,
        length: 48.0,
    };
    for mark in [title, Mark { kind, ..title }] {
        mark.write(&mut document, insert);
        let Some(EntityType::Insert(insert)) = document.get_entity(insert) else {
            panic!();
        };
        assert_eq!(Mark::of(insert), Some(mark));
    }
}

#[test]
fn a_long_name_is_cut_between_letters() {
    let name = "\u{e9}".repeat(200);
    let kept = clean_name(&name);
    assert_eq!(kept.len(), 254);
    assert_eq!(clean_name("  Plan  "), "Plan");
}

/// A viewport and a title that follows it.
fn drawing() -> (Document, Handle, Handle) {
    let mut document = Document::new();
    let viewport = document::entities::Viewport::new();
    let viewport = document
        .add_entity(EntityType::Viewport(Box::new(viewport)))
        .unwrap();
    let title = Insert::new(TITLE_BLOCK, Vector3::ZERO);
    let title = document.add_entity(EntityType::Insert(title)).unwrap();
    let kind = Kind::Title;
    Mark { viewport, kind }.write(&mut document, title);
    (document, viewport, title)
}

fn followed(document: &Document, insert: Handle) -> Option<Handle> {
    match document.get_entity(insert) {
        Some(EntityType::Insert(insert)) => Mark::of(insert).map(|mark| mark.viewport),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_viewport_keeps_its_name_until_it_is_cleared() {
    let (mut document, viewport, _) = drawing();
    assert_eq!(viewport_name(&document, viewport), "");
    set_viewport_name(&mut document, viewport, " Ground floor ");
    assert_eq!(viewport_name(&document, viewport), "Ground floor");
    set_viewport_name(&mut document, viewport, " ");
    assert_eq!(viewport_name(&document, viewport), "");
}

#[test]
fn a_copy_follows_the_copy_of_its_viewport() {
    let (mut document, viewport, title) = drawing();
    let copy = Handle::new(0xABC);
    let alone = [(title, title)].into_iter().collect();
    remap_copies(&mut document, &alone, false);
    assert_eq!(followed(&document, title), Some(viewport));
    let both = [(title, title), (viewport, copy)].into_iter().collect();
    remap_copies(&mut document, &both, true);
    assert_eq!(followed(&document, title), Some(copy));
    remap_copies(&mut document, &alone, true);
    assert_eq!(followed(&document, title), None);
}

#[test]
fn an_attribute_is_found_by_its_tag_in_any_case() {
    let mut insert = Insert::new(TITLE_BLOCK, Vector3::ZERO);
    for entity in title_block() {
        if let EntityType::AttributeDefinition(definition) = entity {
            let one = document::entities::AttributeEntity::from_definition(&definition, None);
            insert.attributes.push(one);
        }
    }
    set_attribute(&mut insert, "scale", "1:50");
    assert_eq!(attribute_value(&insert, SCALE_TAG), Some("1:50"));
    assert_eq!(attribute_value(&insert, "title"), Some(""));
    assert_eq!(attribute_value(&insert, "OTHER"), None);
}
