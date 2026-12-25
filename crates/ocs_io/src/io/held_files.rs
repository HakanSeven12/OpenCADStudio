//! The one list of the files that the objects of a drawing name. Everything
//! that has to know them reads it here: ETRANSMIT, Save As into another
//! folder, and the check on servers.

use document::objects::{ClassObjectData, ObjectType};
use document::{Document, EntityType, Handle};

/// What a drawing uses a file for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HeldFile {
    Image,
    Underlay,
    PointCloud,
    /// The picture of a material, also one laid over a mesh.
    Texture,
    /// The picture behind a view or around a rendering.
    Environment,
    /// How a lamp spreads its light.
    Photometry,
}

impl HeldFile {
    /// Whether a bare name may stand for a file that comes with an
    /// application, as the pictures of its own materials do. Such a name does
    /// not count from the folder of the drawing unless the file is there.
    pub fn may_come_with_an_application(self) -> bool {
        matches!(self, Self::Texture | Self::Environment | Self::Photometry)
    }
}

macro_rules! files_of_an_object {
    ($object:expr $(, $change:tt)?) => {{
        let one = |held, path| vec![(held, path)];
        match $object {
            ObjectType::ImageDefinition(image) => one(HeldFile::Image, & $($change)? image.file_name),
            ObjectType::UnderlayDefinition(underlay) => {
                one(HeldFile::Underlay, & $($change)? underlay.file_path)
            }
            ObjectType::Material(material) => {
                let material = & $($change)? **material;
                vec![
                    (HeldFile::Texture, & $($change)? material.diffuse_map.file_name),
                    (HeldFile::Texture, & $($change)? material.specular_map.file_name),
                    (HeldFile::Texture, & $($change)? material.reflection_map.file_name),
                    (HeldFile::Texture, & $($change)? material.opacity_map.file_name),
                    (HeldFile::Texture, & $($change)? material.bump_map.file_name),
                    (HeldFile::Texture, & $($change)? material.refraction_map.file_name),
                    (HeldFile::Texture, & $($change)? material.normal_map.file_name),
                ]
            }
            ObjectType::ClassObject(object) => match & $($change)? object.data {
                ClassObjectData::PointCloudDefinition(cloud)
                | ClassObjectData::PointCloudDefinitionEx(cloud) => {
                    one(HeldFile::PointCloud, & $($change)? cloud.source_filename)
                }
                ClassObjectData::ImageBackground(background) => {
                    one(HeldFile::Environment, & $($change)? background.filename)
                }
                // The rest are names of environments that come with an application.
                ClassObjectData::IblBackground(background)
                    if background.name.contains(['.', '/', '\\']) =>
                {
                    one(HeldFile::Environment, & $($change)? background.name)
                }
                ClassObjectData::RenderEnvironment(environment) => {
                    one(HeldFile::Environment, & $($change)? environment.environment_image_filename)
                }
                ClassObjectData::RenderSettings(settings) => {
                    one(HeldFile::Environment, & $($change)? settings.environment_image_filename)
                }
                ClassObjectData::MentalRayRenderSettings(settings) => {
                    one(HeldFile::Environment, & $($change)? settings.base.environment_image_filename)
                }
                ClassObjectData::RapidRtRenderSettings(settings) => {
                    one(HeldFile::Environment, & $($change)? settings.base.environment_image_filename)
                }
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }};
}

/// Each file that `object` names, with what it is for. Empty paths stay out.
pub fn of_object(object: &ObjectType) -> Vec<(HeldFile, &String)> {
    let mut files = files_of_an_object!(object);
    files.retain(|(_, path)| !path.trim().is_empty());
    files
}

/// [`of_object`], to give a file another path.
pub fn of_object_mut(object: &mut ObjectType) -> Vec<(HeldFile, &mut String)> {
    let mut files = files_of_an_object!(object, mut);
    files.retain(|(_, path)| !path.trim().is_empty());
    files
}

/// The file that `entity` itself names, for the kinds that keep no path in an
/// object of their own. A raster image repeats the path of its definition.
pub fn of_entity(entity: &EntityType) -> Option<(HeldFile, &String)> {
    let file = match entity {
        EntityType::RasterImage(image) => (HeldFile::Image, &image.file_path),
        EntityType::Light(light) => (HeldFile::Photometry, &light.photometric_data.as_ref()?.web_file),
        _ => return None,
    };
    (!file.1.trim().is_empty()).then_some(file)
}

/// The lamps that name a file, with its path.
pub fn of_lamps(doc: &Document) -> Vec<(Handle, String)> {
    let lamps = doc.entities().filter(|entity| matches!(entity, EntityType::Light(_)));
    lamps
        .filter_map(|lamp| Some((lamp.common().handle, of_entity(lamp)?.1.clone())))
        .collect()
}

pub fn set_lamp(doc: &mut Document, lamp: Handle, path: String) {
    if let Some(EntityType::Light(light)) = doc.get_entity_mut(lamp) {
        if let Some(light) = &mut light.photometric_data {
            light.web_file = path;
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::io::xref::rebase_relative_paths_for_save_as;
    use document::entities::{Light, LightPhotometricData};
    use document::objects::{ClassObject, ImageBackground, Material, PointCloudDefinition};

    /// A material, a background, a lamp and a scan that each name a file beside
    /// the drawing, and a material from an application.
    fn drawing(files: [&str; 5]) -> Document {
        let mut doc = Document::new();
        let mut add = |object: ObjectType| {
            let handle = doc.allocate_handle();
            doc.objects.insert(handle, object);
        };
        for file in [files[0], files[4]] {
            let mut material = Material::new();
            material.diffuse_map.file_name = file.into();
            add(ObjectType::Material(Box::new(material)));
        }
        let background = ImageBackground { filename: files[1].into(), ..Default::default() };
        let scan = PointCloudDefinition { source_filename: files[3].into(), ..Default::default() };
        for data in [
            ClassObjectData::ImageBackground(background),
            ClassObjectData::PointCloudDefinitionEx(scan),
        ] {
            add(ObjectType::ClassObject(ClassObject::new(data)));
        }
        let mut lamp = Light::new();
        lamp.photometric_data =
            Some(LightPhotometricData { web_file: files[2].into(), ..Default::default() });
        doc.add_entity(EntityType::Light(Box::new(lamp))).unwrap();
        doc
    }

    #[test]
    fn every_file_beside_the_drawing_follows_a_save_elsewhere() {
        let root = std::env::temp_dir().join(format!("ocs-held-files-{}", std::process::id()));
        let [first, second] = ["first", "second"].map(|folder| root.join(folder));
        std::fs::create_dir_all(first.join("files")).unwrap();
        let files =
            ["files/ground.png", "files/sky.png", "files/lamp.ies", "files/scan.las", "brick.jpg"];
        for file in &files[..4] {
            std::fs::write(first.join(file), b"x").unwrap();
        }
        let mut doc = drawing(files);

        rebase_relative_paths_for_save_as(&mut doc, &first, &second);

        let objects = doc.objects.values().flat_map(of_object);
        let named = objects.chain(doc.entities().filter_map(of_entity));
        let mut named: Vec<&str> = named.map(|(_, path)| path.as_str()).collect();
        named.sort();
        assert_eq!(
            named,
            [
                "../first/files/ground.png",
                "../first/files/lamp.ies",
                "../first/files/scan.las",
                "../first/files/sky.png",
                "brick.jpg"
            ]
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
