//! The pictures a plugin adds, unpacked before the window's thread draws them.

use std::any::Any;
use std::collections::HashSet;

use document::EntityType;
use ocs_model::media::image_source::{is_http_reference, live_decode, DecodedImage};
use ocs_plugin_api::ipc::protocol::PluginRequest;

/// Unpacks the picture files `request` puts in the drawing. A large aerial
/// photo takes half a second, which the window would stand still for. The
/// scene finds the pixels while they are held; a file that does not unpack
/// here is looked at again as the request is served, with the same outcome.
pub fn unpack(request: &PluginRequest) -> Option<Box<dyn Any + Send>> {
    let entities = match request {
        PluginRequest::AddEntity(entity) | PluginRequest::UpdateEntity(entity) => {
            std::slice::from_ref(entity)
        }
        PluginRequest::AddEntities(entities)
        | PluginRequest::UpdateEntities(entities)
        | PluginRequest::UpdateEntitiesTransaction { entities, .. } => entities,
        _ => return None,
    };
    let files: HashSet<&str> = entities
        .iter()
        .filter_map(|entity| match entity {
            EntityType::RasterImage(image) if image.is_visible() => Some(image.file_path.trim()),
            _ => None,
        })
        .filter(|file| !file.is_empty() && !is_http_reference(file))
        .collect();
    let pictures: Vec<DecodedImage> = files.into_iter().filter_map(live_decode).collect();
    (!pictures.is_empty()).then(|| Box::new(pictures) as Box<dyn Any + Send>)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::plugin_host::HostSession;
    use crate::app::OpenCADStudio;
    use document::entities::RasterImage;
    use document::{Handle, Vector3};
    use ocs_plugin_api::host::HostApi;

    fn picture(file: &str) -> EntityType {
        let mut image = RasterImage::with_size(file, Vector3::ZERO, 8.0, 4.0, 8.0, 4.0);
        image.definition_handle = None;
        EntityType::RasterImage(Box::new(image))
    }

    /// The scene draws the very pixels that were unpacked before the request
    /// was served, and keeps them once the request is gone.
    #[test]
    fn the_scene_takes_the_pixels_unpacked_before_the_request_is_served() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("photo.png").display().to_string();
        image::RgbImage::from_pixel(8, 4, image::Rgb([20, 140, 220]))
            .save(&file)
            .unwrap();
        let entities = vec![picture(&file), picture(&file)];
        let ready = unpack(&PluginRequest::AddEntities(entities.clone())).expect("a picture");
        let unpacked = ready.downcast::<Vec<DecodedImage>>().unwrap();
        assert_eq!(unpacked.len(), 1, "one file is unpacked once");

        let mut app = OpenCADStudio::new_for_test();
        app.tabs[0].is_start = false;
        let handles = HostApi::add_entities(&mut HostSession::new(&mut app, 0), entities);
        let pixels = std::sync::Arc::clone(&unpacked[0].pixels);
        drop(unpacked);
        assert_eq!(handles.len(), 2);
        for handle in handles {
            let shown = &app.tabs[0].scene.models.images[&handle];
            assert!(std::sync::Arc::ptr_eq(&shown.pixels, &pixels));
        }
    }

    /// A file that is missing or no picture is refused as before, and is read
    /// once it is there.
    #[test]
    fn a_file_that_does_not_unpack_is_looked_at_again() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("late.png").display().to_string();
        let mut app = OpenCADStudio::new_for_test();
        app.tabs[0].is_start = false;
        let mut add = |request: &PluginRequest| {
            let ready = unpack(request);
            let handle = HostApi::add_entity(&mut HostSession::new(&mut app, 0), picture(&file));
            (ready.is_some(), handle)
        };
        let request = PluginRequest::AddEntity(picture(&file));
        assert_eq!(add(&request), (false, Handle::NULL));
        std::fs::write(&file, "no picture").unwrap();
        assert_eq!(add(&request), (false, Handle::NULL));
        image::RgbImage::new(8, 4).save(&file).unwrap();
        let (ready, handle) = add(&request);
        assert!(ready && !handle.is_null());
        assert!(app.tabs[0].scene.models.images.contains_key(&handle));
    }
}
