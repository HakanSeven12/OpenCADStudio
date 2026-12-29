use super::*;
use crate::io::xref::{collect_entries, detach_reference, ensure_block_entities, set_ref_path};
use document::entities::{AttributeEntity, Insert, MText, RasterImage};
use document::objects::ImageDefinition;
use document::tables::{BlockRecord, DimStyle, Layer, LineType, TextStyle};
use document::types::Vector3;
use std::path::Path;

fn drawing(doc: &mut Document) -> Handle {
    let mut br = BlockRecord::new("PLAN");
    br.handle = doc.allocate_handle();
    br.flags.is_xref = true;
    br.xref_path = "maps/plan.dwg".into();
    let handle = br.handle;
    doc.block_records.add(br).unwrap();
    ensure_block_entities(doc, "PLAN");
    doc.add_entity(EntityType::Insert(Box::new(Insert::new("PLAN", Vector3::ZERO))))
        .unwrap();
    handle
}

fn image(doc: &mut Document, path: &str) -> Handle {
    let handle = doc.allocate_handle();
    let mut def = ImageDefinition::with_dimensions(path, 16, 16);
    def.handle = handle;
    doc.objects.insert(handle, ObjectType::ImageDefinition(def));
    let mut raster = RasterImage::new(path, Vector3::ZERO, 16., 16.);
    raster.definition_handle = Some(handle);
    doc.add_entity(EntityType::RasterImage(Box::new(raster))).unwrap();
    handle
}

#[test]
fn xref_rename_updates_placements_and_dependent_symbols_in_place() {
    let mut doc = Document::new();
    let root = drawing(&mut doc);
    let mut layer = Layer::new("plan|Walls");
    layer.handle = doc.allocate_handle();
    layer.line_type = "PLAN|Dashed".into();
    layer.flags.off = true;
    let layer_handle = layer.handle;
    doc.layers.add(layer).unwrap();
    doc.layers.add(Layer::new("PLAN2|Walls")).unwrap();
    doc.line_types.add(LineType::new("PLAN|Dashed")).unwrap();
    doc.text_styles.add(TextStyle::new("PLAN|Note")).unwrap();
    let mut dim = DimStyle::new("PLAN|Arch");
    dim.dimtxsty = "PLAN|Note".into();
    dim.dimblk_name = "PLAN|Part|Arrow".into();
    doc.dim_styles.add(dim).unwrap();
    let mut child = BlockRecord::new("PLAN|Part|Arrow");
    child.handle = doc.allocate_handle();
    child.flags.is_external = true;
    let child_handle = child.handle;
    doc.block_records.add(child).unwrap();
    ensure_block_entities(&mut doc, "PLAN|Part|Arrow");
    let mut insert = Insert::new("PLAN|Part|Arrow", Vector3::ZERO);
    insert.common.owner_handle = root;
    insert.common.layer = "PLAN|Walls".into();
    let mut attr = AttributeEntity::new("ID".into(), "42".into());
    attr.common.layer = "plan|Walls".into();
    attr.common.linetype = "PLAN|Dashed".into();
    attr.text_style = "PLAN|Note".into();
    let mut text = MText::new();
    text.style = "PLAN|Note".into();
    attr.embedded_mtext = Some(Box::new(text));
    insert.attributes.push(attr);
    let placed = doc.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
    let mut local = BlockRecord::new("Frame");
    local.handle = doc.allocate_handle();
    let mut other = Insert::new("pLaN", Vector3::ZERO);
    other.common.owner_handle = local.handle;
    doc.block_records.add(local).unwrap();
    let inside = doc.add_entity(EntityType::Insert(Box::new(other))).unwrap();

    rename_reference(&mut doc, root.value(), "Mapa").unwrap();
    assert!(!doc.block_records.contains("PLAN"));
    assert!(!doc.layers.contains("PLAN|Walls"));
    assert!(doc.layers.contains("PLAN2|Walls"));
    let layer = doc.layers.get("Mapa|Walls").unwrap();
    assert_eq!(layer.handle, layer_handle);
    assert!(layer.flags.off);
    assert_eq!(layer.line_type, "Mapa|Dashed");
    assert!(doc.line_types.contains("Mapa|Dashed"));
    assert!(doc.text_styles.contains("Mapa|Note"));
    let dim = doc.dim_styles.get("Mapa|Arch").unwrap();
    assert_eq!(dim.dimtxsty, "Mapa|Note");
    assert_eq!(dim.dimblk_name, "Mapa|Part|Arrow");
    for (name, handle) in [("Mapa", root), ("Mapa|Part|Arrow", child_handle)] {
        let br = doc.block_records.get(name).unwrap();
        assert_eq!(br.handle, handle);
        assert!(matches!(doc.get_entity(br.block_entity_handle),
            Some(EntityType::Block(marker)) if marker.name == name));
    }
    assert!(
        matches!(doc.get_entity(inside), Some(EntityType::Insert(i)) if i.block_name == "Mapa")
    );
    let Some(EntityType::Insert(i)) = doc.get_entity(placed) else {
        panic!()
    };
    assert_eq!(i.block_name, "Mapa|Part|Arrow");
    assert_eq!(i.common.layer, "Mapa|Walls");
    let a = &i.attributes[0];
    assert_eq!(a.common.layer, "Mapa|Walls");
    assert_eq!(a.common.linetype, "Mapa|Dashed");
    assert_eq!(a.text_style, "Mapa|Note");
    assert_eq!(a.embedded_mtext.as_ref().unwrap().style, "Mapa|Note");
}

#[test]
fn xref_rename_checks_all_tables_before_editing_anything() {
    let mut doc = Document::new();
    let key = drawing(&mut doc).value();
    doc.block_records.add(BlockRecord::new("other")).unwrap();
    doc.layers.add(Layer::new("PLAN|A")).unwrap();
    doc.dim_styles.add(DimStyle::new("PLAN|Arch")).unwrap();
    doc.dim_styles.add(DimStyle::new("new|ARCH")).unwrap();
    for invalid in [
        " ",
        "bad\nname",
        "a|b",
        "*U1",
        "Other",
        "NEW",
        &"x".repeat(256),
    ] {
        assert!(
            rename_reference(&mut doc, key, invalid).is_err(),
            "{invalid:?}"
        );
        assert!(doc.layers.contains("PLAN|A"));
        assert!(doc.block_records.contains("PLAN"));
        assert!(doc
            .entities()
            .any(|e| matches!(e, EntityType::Insert(i) if i.block_name == "PLAN")));
    }
    assert!(rename_reference(&mut doc, u64::MAX, "Gone").is_err());
    rename_reference(&mut doc, key, "Plan").unwrap();
    assert_eq!(doc.layers.get("PLAN|A").unwrap().name, "Plan|A");
    assert!(doc
        .entities()
        .any(|e| matches!(e, EntityType::Insert(i) if i.block_name == "Plan")));
}

#[test]
fn xref_image_rename_rekeys_the_dictionary_and_preserves_ownership() {
    let mut doc = Document::new();
    let tile = image(&mut doc, "tile.png");
    let other = image(&mut doc, "second.png");
    rename_reference(&mut doc, tile.value(), "Tile").unwrap();
    rename_reference(&mut doc, other.value(), "Second").unwrap();
    let dict = image_dictionary(&doc).unwrap().handle;
    let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&dict) else {
        panic!()
    };
    d.set_entry_hard_owner("Tile", true);
    assert!(rename_reference(&mut doc, tile.value(), "second").is_err());
    rename_reference(&mut doc, tile.value(), "Ortho").unwrap();
    let d = image_dictionary(&doc).unwrap();
    assert_eq!(d.get("Tile"), None);
    assert_eq!(d.get("Ortho"), Some(tile));
    assert!(d.is_entry_hard_owner("Ortho"));
    assert_eq!(d.get("Second"), Some(other));
    assert!(
        matches!(doc.objects.get(&tile), Some(ObjectType::ImageDefinition(def))
        if def.owner == dict && def.file_name == "tile.png" && def.reactors.contains(&dict))
    );
    set_ref_path(&mut doc, tile.value(), "images/new.png").unwrap();
    assert_eq!(image_names(&doc)[&tile], "Ortho");
    assert_eq!(detach_reference(&mut doc, tile.value()).unwrap(), "Ortho");
    assert!(image_dictionary(&doc).unwrap().get("Ortho").is_none());
    rename_reference(&mut doc, other.value(), "Ortho").unwrap();
}

#[test]
fn xref_rename_round_trips_native_drawing_and_image_names() {
    let mut doc = Document::new();
    let plan = drawing(&mut doc);
    let tile = image(&mut doc, "tile.png");
    rename_reference(&mut doc, plan.value(), "Mapa Łodzi").unwrap();
    rename_reference(&mut doc, tile.value(), "Zdjęcie").unwrap();
    for ext in ["dwg", "dxf"] {
        let bytes = crate::io::save_to_bytes(&doc, ext, doc.version).unwrap();
        let host = crate::io::load_bytes(&format!("host.{ext}"), bytes).unwrap();
        assert!(!host.block_records.contains("PLAN"), "{ext}");
        let record = host.block_records.get("Mapa Łodzi").unwrap();
        assert!(record.flags.is_xref, "{ext}");
        assert_eq!(record.xref_path, "maps/plan.dwg", "{ext}");
        assert!(
            host.entities()
                .any(|e| matches!(e, EntityType::Insert(i) if i.block_name == "Mapa Łodzi")),
            "{ext}"
        );
        let def = image_dictionary(&host).unwrap().get("Zdjęcie").unwrap();
        assert!(
            matches!(host.objects.get(&def), Some(ObjectType::ImageDefinition(d)) if d.file_name == "tile.png"),
            "{ext}"
        );
        let rows = collect_entries(&host, Path::new("."), &Default::default());
        assert!(
            rows.iter()
                .any(|e| e.name == "Mapa Łodzi" && e.key == record.handle.value()),
            "{ext}"
        );
        assert!(
            rows.iter()
                .any(|e| e.name == "Zdjęcie" && e.key == def.value() && e.saved_path == "tile.png"),
            "{ext}"
        );
    }
}
