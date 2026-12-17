//! The servers that a drawing's references are on (#4852).

use super::transmit::{named_files, named_plot_styles, Dependency};
use crate::servers::{allowed, server_of};
use document::objects::{ClassObjectData, ObjectType};
use document::{Document, EntityType};
use std::collections::BTreeSet;

/// The servers that the references of `doc` need and that the user has not
/// allowed.
pub fn refused_servers(doc: &Document) -> Vec<String> {
    let mut found = BTreeSet::new();
    let mut look = |reference: &str| {
        if !allowed(reference) {
            found.extend(server_of(reference));
        }
    };
    let mut push = |dependency: Dependency| look(&dependency.reference);
    named_files(doc, "", &mut push);
    named_plot_styles(doc, "", &mut push);
    // ETRANSMIT does not package these, but the app opens them.
    for object in doc.objects.values() {
        match object {
            ObjectType::Material(material) => {
                for map in [
                    &material.diffuse_map,
                    &material.specular_map,
                    &material.reflection_map,
                    &material.opacity_map,
                    &material.bump_map,
                    &material.refraction_map,
                ] {
                    look(&map.file_name);
                }
            }
            ObjectType::ClassObject(object) => match &object.data {
                ClassObjectData::DataLink(link) => look(&link.connection_string),
                ClassObjectData::ImageBackground(background) => look(&background.filename),
                ClassObjectData::IblBackground(background) => look(&background.name),
                ClassObjectData::RenderEnvironment(environment) => {
                    look(&environment.environment_image_filename)
                }
                ClassObjectData::RenderSettings(settings) => {
                    look(&settings.environment_image_filename)
                }
                ClassObjectData::MentalRayRenderSettings(settings) => {
                    look(&settings.base.environment_image_filename)
                }
                ClassObjectData::RapidRtRenderSettings(settings) => {
                    look(&settings.base.environment_image_filename)
                }
                _ => {}
            },
            _ => {}
        }
    }
    for entity in doc.entities() {
        if let EntityType::Light(light) = entity {
            if let Some(photo) = &light.photometric_data {
                look(&photo.web_file);
            }
        }
    }
    found.into_iter().collect()
}

/// Loads the references of an open drawing again, as opening it does. It is
/// for a drawing whose servers the user has just allowed.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_references(
    doc: &mut Document,
    base_dir: &std::path::Path,
    session: Option<&ocs_save::IfccadSession>,
) -> Vec<super::xref::XrefInfo> {
    use_stored_paths(doc);
    super::resolve_raster_image_paths(doc, Some(base_dir));
    crate::text::sysfont::load_drawing_fonts(Some(base_dir), doc);
    super::xref::register_underlay_sources(doc, base_dir);
    super::xref::resolve_xrefs_with_progress_in_session(doc, base_dir, None, session)
}

/// While a server was refused, a file of the same name beside the drawing
/// could stand in. Images and underlays on a server go back to the path that
/// the drawing stores.
#[cfg(not(target_arch = "wasm32"))]
fn use_stored_paths(doc: &mut Document) {
    let mut images = std::collections::HashMap::new();
    for (handle, object) in &doc.objects {
        match object {
            ObjectType::ImageDefinition(definition)
                if server_of(&definition.file_name).is_some() =>
            {
                images.insert(*handle, definition.file_name.clone());
            }
            ObjectType::UnderlayDefinition(definition)
                if server_of(&definition.file_path).is_some() =>
            {
                crate::media::pdf_source::forget_source(&definition.file_path);
            }
            _ => {}
        }
    }
    let changes: Vec<_> = doc
        .entities()
        .filter_map(|entity| match entity {
            EntityType::RasterImage(image) => {
                let stored = images.get(&image.definition_handle?)?;
                (image.file_path != *stored).then(|| (image.common.handle, stored.clone()))
            }
            _ => None,
        })
        .collect();
    for (handle, stored) in changes {
        if let Some(EntityType::RasterImage(image)) = doc.get_entity_mut(handle) {
            image.file_path = stored;
        }
    }
}
