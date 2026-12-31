//! Attached images replaced by pictures stored in the drawing.

use document::entities::Ole2Frame;
use document::objects::ObjectType;
use document::{EntityType, Handle};

use super::Scene;

impl Scene {
    /// Whether the attached image `handle` may not be edited.
    pub fn keeps_attached_image(&self, handle: Handle) -> bool {
        self.is_layer_locked(handle)
            || self.session.is_reference_only(handle)
            || self.native_edit_disabled(handle)
    }

    /// Put each frame in the place of the attached image with that handle. It
    /// keeps the handle, the layer and the place in the draw order; an image
    /// definition goes with its last image. An image that may not be edited
    /// stays. Returns how many were replaced.
    pub fn replace_attached_images(&mut self, frames: Vec<(Handle, Ole2Frame)>) -> usize {
        let mut updates = Vec::new();
        let mut definitions = Vec::new();
        for (handle, mut frame) in frames {
            if self.keeps_attached_image(handle) {
                continue;
            }
            let document = &self.session.document;
            let Some(EntityType::RasterImage(image)) = document.get_entity(handle) else {
                continue;
            };
            frame.common = image.common.clone();
            frame.is_paper_space = document.block_records.iter().any(|record| {
                record.handle == image.common.owner_handle && record.is_paper_space()
            });
            definitions.extend(image.definition_handle);
            updates.push(EntityType::Ole2Frame(Box::new(frame)));
            self.remove_image_definition_reactor(handle);
        }
        let replaced = self.update_entities(updates);
        self.remove_unused_image_definitions(definitions);
        replaced
    }

    /// Remove those of `definitions` that no image refers to, and their names.
    fn remove_unused_image_definitions(&mut self, mut definitions: Vec<Handle>) {
        for entity in self.session.document.entities() {
            if let EntityType::RasterImage(image) = entity {
                definitions.retain(|handle| image.definition_handle != Some(*handle));
            }
        }
        if definitions.is_empty() {
            return;
        }
        let named = |object: &ObjectType| match object {
            ObjectType::Dictionary(names) => {
                names.entries.iter().any(|(_, of)| definitions.contains(of))
            }
            _ => false,
        };
        let objects = &self.session.document.objects;
        let dictionaries: Vec<Handle> = objects
            .iter()
            .filter(|(_, object)| named(object))
            .map(|(handle, _)| *handle)
            .collect();
        for handle in definitions.iter().chain(&dictionaries) {
            let before = self.session.document.objects.get(handle).cloned();
            self.session.record_undo_object_before(*handle, before);
        }
        let objects = &mut self.session.document.objects;
        for handle in &dictionaries {
            if let Some(ObjectType::Dictionary(names)) = objects.get_mut(handle) {
                names.entries.retain(|(_, of)| !definitions.contains(of));
            }
        }
        for handle in &definitions {
            objects.remove(handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{Line, RasterImage};
    use document::types::Vector3;

    fn image(path: &str) -> EntityType {
        let image = RasterImage::with_size(path, Vector3::ZERO, 4.0, 4.0, 40.0, 40.0);
        EntityType::RasterImage(Box::new(image))
    }

    fn frame() -> Ole2Frame {
        Ole2Frame {
            upper_left_corner: Vector3::new(0.0, 4.0, 0.0),
            lower_right_corner: Vector3::new(4.0, 0.0, 0.0),
            ..Default::default()
        }
    }

    /// The definitions and reactors of images, and the names of definitions.
    fn objects(scene: &Scene) -> [usize; 3] {
        let objects = &scene.session.document.objects;
        let count = |of: fn(&ObjectType) -> usize| objects.values().map(of).sum();
        [
            count(|object| usize::from(matches!(object, ObjectType::ImageDefinition(_)))),
            count(|object| usize::from(matches!(object, ObjectType::ImageDefinitionReactor(_)))),
            objects
                .values()
                .filter_map(|object| match object {
                    ObjectType::Dictionary(names) => Some(names),
                    _ => None,
                })
                .flat_map(|names| &names.entries)
                .filter(|(_, of)| {
                    matches!(objects.get(of), Some(ObjectType::ImageDefinition(_)) | None)
                })
                .count(),
        ]
    }

    #[test]
    fn a_frame_takes_the_place_of_the_image_and_a_definition_goes_with_its_last_one() {
        let mut scene = Scene::new();
        let before = objects(&scene);
        let mut plan = image("shared.png");
        plan.common_mut().layer = "PLAN".into();
        let first = scene.add_entity(plan);
        let line = scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(1.0, 1.0, 0.0),
        )));
        let second = scene.add_entity(image("shared.png"));
        let other = scene.add_entity(image("other.png"));
        let more = |k: [usize; 3]| [0, 1, 2].map(|n| before[n] + k[n]);
        assert_eq!(objects(&scene), more([2, 3, 2]));
        let common = scene
            .session
            .document
            .get_entity(first)
            .unwrap()
            .common()
            .clone();
        let order = |scene: &Scene| {
            let record = scene
                .session
                .document
                .block_records
                .get("*Model_Space")
                .unwrap();
            record.entity_handles.clone()
        };
        let (in_order, line_before) = (
            order(&scene),
            scene.session.document.get_entity(line).cloned(),
        );

        assert_eq!(
            scene.replace_attached_images(vec![(first, frame()), (line, frame())]),
            1
        );
        let Some(EntityType::Ole2Frame(placed)) = scene.session.document.get_entity(first) else {
            panic!("the frame has the image's handle");
        };
        assert_eq!(placed.common, common);
        assert_eq!(placed.upper_left_corner, frame().upper_left_corner);
        assert!(!placed.is_paper_space);
        assert_eq!(order(&scene), in_order);
        assert_eq!(
            scene.session.document.get_entity(line).cloned(),
            line_before
        );
        assert_eq!(
            objects(&scene),
            more([2, 2, 2]),
            "the second image needs the definition"
        );

        assert_eq!(scene.replace_attached_images(vec![(second, frame())]), 1);
        assert_eq!(objects(&scene), more([1, 1, 1]));
        assert_eq!(scene.replace_attached_images(vec![(other, frame())]), 1);
        assert_eq!(objects(&scene), before);
        assert_eq!(order(&scene), in_order);
    }

    #[test]
    fn an_image_on_a_locked_layer_stays() {
        let mut scene = Scene::new();
        let handle = scene.add_entity(image("a.png"));
        scene.session.document.layers.get_mut("0").unwrap().lock();
        let before = (
            scene.session.document.get_entity(handle).cloned(),
            objects(&scene),
        );
        assert!(scene.keeps_attached_image(handle));
        assert_eq!(scene.replace_attached_images(vec![(handle, frame())]), 0);
        let after = (
            scene.session.document.get_entity(handle).cloned(),
            objects(&scene),
        );
        assert_eq!(after, before);
    }
}
