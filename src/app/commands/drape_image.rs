//! DRAPEIMAGE: an image laid over the selected meshes, seen from above, as
//! the diffuse map of a material of their own.

use crate::app::{Message, OpenCADStudio};
use crate::command::{CadCommand, CmdResult};
use crate::modules::draw::select::SelectObjectsCommand;
use crate::scene::creation_style::material_dictionary;
use document::objects::{Material, MaterialMap, ObjectType};
use document::types::Vector3;
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{Document, EntityType, Handle};
use iced::Task;

const MAPPER: &str = "ACAD_MATERIAL_MAPPER";
const PLANAR: u8 = 1;
const ONCE: u8 = 2;
const FOLLOWS_OBJECT: u8 = 1;
const BY_LAYER: u8 = 0;
const OWN_MATERIAL: u8 = 3;
/// Half its own light: an aerial photo holds the shadows of its own day, and
/// the relief still shows.
const OWN_LIGHT: f64 = 0.5;

/// Where the image lies: its top left corner and its two full sides.
struct Sheet {
    file: String,
    top_left: Vector3,
    across: Vector3,
    down: Vector3,
}

impl Sheet {
    fn of(entity: &EntityType) -> Option<Sheet> {
        let EntityType::RasterImage(image) = entity else {
            return None;
        };
        let across = image.u_vector * image.size.x;
        let up = image.v_vector * image.size.y;
        Some(Sheet {
            file: image.file_path.clone(),
            top_left: image.insertion_point + up,
            across,
            down: up * -1.0,
        })
    }

    /// `<x,y> <x,y> <x,y> <file>`: lower left, lower right, upper left.
    fn parse(text: &str) -> Option<Sheet> {
        let mut parts = text.trim().splitn(4, char::is_whitespace);
        let mut point = || {
            let (x, y) = parts.next()?.split_once(',')?;
            Some(Vector3::new(x.parse().ok()?, y.parse().ok()?, 0.0))
        };
        let (lower_left, lower_right, upper_left) = (point()?, point()?, point()?);
        let file = parts.next()?.trim().trim_matches('"').to_owned();
        (!file.is_empty()).then(|| Sheet {
            file,
            top_left: upper_left,
            across: lower_right - lower_left,
            down: lower_left - upper_left,
        })
    }

    fn mapper(&self) -> ExtendedDataRecord {
        let mut record = ExtendedDataRecord::new(MAPPER);
        for value in [PLANAR, ONCE, FOLLOWS_OBJECT] {
            record.add_value(XDataValue::Integer16(value.into()));
        }
        for point in [
            self.top_left,
            self.top_left + self.across,
            self.top_left + self.down,
            self.top_left + Vector3::new(0.0, 0.0, 1.0),
        ] {
            record.add_value(XDataValue::Position3D(point));
        }
        record
    }

    fn material(&self) -> Material {
        let stem = std::path::Path::new(&self.file)
            .file_stem()
            .map_or_else(|| "image".into(), |stem| stem.to_string_lossy().into_owned());
        let mut material = Material::new();
        material.name = stem;
        material.two_sided_material = true;
        material.advanced_data_present = true;
        material.self_illumination = OWN_LIGHT;
        material.specular_gloss_factor = 0.0;
        material.specular_color.factor = 0.0;
        material.diffuse_map = MaterialMap {
            projection: PLANAR,
            tiling: ONCE,
            source: 1,
            auto_transform: FOLLOWS_OBJECT,
            file_name: self.file.clone(),
            ..MaterialMap::default()
        };
        material
    }
}

/// Keeps `material` in the drawing's material dictionary. An image laid
/// before keeps its material; another image of that name gets a number.
fn keep_material(doc: &mut Document, mut material: Material) -> Option<Handle> {
    let owner = material_dictionary(doc)?;
    let mut taken = Vec::new();
    for (handle, object) in &doc.objects {
        let ObjectType::Material(known) = object else {
            continue;
        };
        let is_drape = known.diffuse_map.projection == PLANAR && known.diffuse_map.tiling == ONCE;
        if is_drape && known.diffuse_map.file_name == material.diffuse_map.file_name {
            return Some(*handle);
        }
        taken.push(known.name.to_lowercase());
    }
    let stem = material.name.clone();
    let mut number = 1;
    while taken.contains(&material.name.to_lowercase()) {
        number += 1;
        material.name = format!("{stem} ({number})");
    }
    let handle = doc.allocate_handle();
    material.handle = handle;
    material.owner = owner;
    if let Some(ObjectType::Dictionary(list)) = doc.objects.get_mut(&owner) {
        list.add_entry(material.name.clone(), handle);
    }
    doc.objects.insert(handle, ObjectType::Material(Box::new(material)));
    Some(handle)
}

fn is_mesh(entity: &EntityType) -> bool {
    matches!(entity, EntityType::Mesh(_))
}

fn is_image(entity: &EntityType) -> bool {
    matches!(entity, EntityType::RasterImage(_))
}

impl OpenCADStudio {
    fn drape_image(&mut self, i: usize, rest: &str) {
        let scene = &self.tabs[i].scene;
        let doc = &scene.session.document;
        let selected = scene.selected_handles_in_order();
        let is_free_mesh =
            |handle: &Handle| doc.get_entity(*handle).is_some_and(is_mesh) && !scene.is_layer_locked(*handle);
        let meshes: Vec<Handle> = selected.iter().copied().filter(is_free_mesh).collect();
        let is_off = rest.eq_ignore_ascii_case("OFF");
        let sheet = if rest.is_empty() {
            selected.iter().find_map(|handle| Sheet::of(doc.get_entity(*handle)?))
        } else {
            Sheet::parse(rest)
        };
        let refusal = if meshes.is_empty() {
            Some(crate::t!("DRAPEIMAGE: select a mesh that is not on a locked layer."))
        } else if sheet.is_some() || is_off {
            None
        } else {
            Some(crate::t!(
                "DRAPEIMAGE: give the lower left, lower right and upper left corner and the image file."
            ))
        };
        if let Some(refusal) = refusal {
            self.command_line.push_error(refusal.as_ref());
            return;
        }
        self.apply_property_op(i, "DRAPEIMAGE", &meshes, |app, mesh| {
            // A DWG keeps the place only under an application the drawing lists.
            app.tabs[i].scene.session.ensure_app_id(MAPPER);
            let doc = &mut app.tabs[i].scene.session.document;
            let laid = match &sheet {
                Some(sheet) => match keep_material(doc, sheet.material()) {
                    Some(material) => Some((material, sheet.mapper())),
                    None => return,
                },
                None => None,
            };
            let Some(entity) = doc.get_entity_mut(mesh) else {
                return;
            };
            let common = entity.common_mut();
            common.extended_data.remove_record(MAPPER);
            common.material_flags = if laid.is_some() { OWN_MATERIAL } else { BY_LAYER };
            common.material_handle = laid.as_ref().map(|(material, _)| *material);
            if let Some((_, mapper)) = laid {
                common.extended_data.add_record(mapper);
            }
        });
    }
}

fn start_drapeimage(app: &mut OpenCADStudio, command: &str, i: usize) -> Option<Task<Message>> {
    let rest = command.split_once(char::is_whitespace).map_or("", |(_, rest)| rest.trim());
    let scene = &app.tabs[i].scene;
    let selected = scene.selected_handles_in_order();
    let has = |takes: fn(&EntityType) -> bool| {
        selected.iter().any(|handle| scene.session.document.get_entity(*handle).is_some_and(takes))
    };
    if has(is_mesh) && (!rest.is_empty() || has(is_image)) {
        app.drape_image(i, rest);
    } else {
        let selection = if rest.is_empty() {
            SelectObjectsCommand::with_keyword(
                "DRAPEIMAGE",
                command,
                "Select the meshes and the image to lay over them or [Off]:",
                "Off",
                "OFF",
                || CmdResult::Dispatch("DRAPEIMAGE OFF".into()),
            )
        } else {
            SelectObjectsCommand::with_prompt("DRAPEIMAGE", command, "Select the meshes:")
        };
        app.command_line.push_info(&selection.prompt());
        app.tabs[i].active_cmd = Some(Box::new(selection));
    }
    Some(app.finish_dispatch(command))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DRAPEIMAGE"],
    start_drapeimage
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DRAPEIMAGE ",
    start: start_drapeimage,
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::StepInput;
    use document::entities::{Mesh, MeshFace, RasterImage};

    /// A 10 x 10 mesh, and an image of 40 x 20 with its lower left corner at
    /// 100,200.
    fn mesh_and_image() -> (OpenCADStudio, Handle, Handle) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let mut mesh = Mesh::new();
        mesh.vertices = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
            .map(|(x, y)| Vector3::new(x, y, 5.0))
            .to_vec();
        mesh.add_face(MeshFace::new(vec![0, 1, 2, 3]));
        let mut image = RasterImage::new("photos/Site.jpg", Vector3::new(100.0, 200.0, 0.0), 4.0, 2.0);
        image.u_vector = Vector3::new(10.0, 0.0, 0.0);
        image.v_vector = Vector3::new(0.0, 10.0, 0.0);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let mesh = scene.add_entity(EntityType::Mesh(Box::new(mesh)));
        let image = scene.add_entity(EntityType::RasterImage(Box::new(image)));
        (app, mesh, image)
    }

    fn select(app: &mut OpenCADStudio, objects: &[Handle]) {
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        scene.session.deselect_all();
        for handle in objects {
            scene.select_entity(*handle, false);
        }
    }

    /// The file on the drawn mesh, and where the file's top left corner is.
    fn drawn(app: &OpenCADStudio, mesh: Handle) -> Option<(String, [f64; 3])> {
        let scene = &app.tabs[app.active_tab].scene;
        let material = scene.models.meshes.get(&mesh)?.material.as_ref()?;
        let doc = &scene.session.document;
        let Some(ObjectType::Material(stored)) = doc.objects.get(&doc.get_entity(mesh)?.common().material_handle?)
        else {
            return None;
        };
        Some((stored.diffuse_map.file_name.clone(), material.mapper?.origin))
    }

    #[test]
    fn a_selected_image_lies_on_the_mesh_until_it_is_taken_off() {
        let (mut app, mesh, image) = mesh_and_image();
        let laid = Some(("photos/Site.jpg".to_owned(), [100.0, 220.0, 0.0]));
        select(&mut app, &[mesh, image]);
        let _ = app.dispatch_command("DRAPEIMAGE");
        assert_eq!(drawn(&app, mesh), laid);

        let _ = app.dispatch_command("UNDO");
        assert_eq!(drawn(&app, mesh), None);
        let _ = app.dispatch_command("REDO");
        assert_eq!(drawn(&app, mesh), laid);
        select(&mut app, &[mesh]);
        let _ = app.dispatch_command("DRAPEIMAGE OFF");
        assert_eq!(drawn(&app, mesh), None);
    }

    /// Types `keys` at the command line, where a space ends an entry.
    fn type_at_prompt(app: &mut OpenCADStudio, keys: &str) {
        for typed in 1..=keys.len() {
            let _ = app.update(Message::CommandInput(keys[..typed].to_owned()));
        }
    }

    #[test]
    fn typed_by_hand_it_asks_for_the_mesh_and_takes_off_as_an_option() {
        for is_selected_before in [false, true] {
            let (mut app, mesh, image) = mesh_and_image();
            select(&mut app, &[]);
            type_at_prompt(&mut app, "DRAPEIMAGE ");
            let _ = app.feed_command(StepInput::SelectionComplete(vec![mesh, image]));
            let _ = app.feed_command(StepInput::Enter);
            assert!(drawn(&app, mesh).is_some());

            let before = if is_selected_before { vec![mesh] } else { Vec::new() };
            select(&mut app, &before);
            type_at_prompt(&mut app, "DRAPEIMAGE ");
            type_at_prompt(&mut app, "OFF ");
            if !is_selected_before {
                let _ = app.feed_command(StepInput::SelectionComplete(vec![mesh]));
                let _ = app.feed_command(StepInput::Enter);
            }
            assert_eq!(drawn(&app, mesh), None, "selected before: {is_selected_before}");
        }
    }

    #[test]
    fn an_image_lies_on_a_mesh_from_a_file_and_stays_there() {
        for file in ["site.dxf", "site.dwg"] {
            stays_in_a_file(file);
        }
    }

    fn stays_in_a_file(file: &str) {
        let (mut app, ..) = mesh_and_image();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(file);
        let save_and_open = |app: &mut OpenCADStudio| {
            for op in ["save", "open"] {
                app.automation_op(&serde_json::json!({"op": op, "path": path}).to_string());
            }
            let doc = &app.tabs[app.active_tab].scene.session.document;
            let of_kind = |takes: fn(&EntityType) -> bool| doc.entities().find(|entity| takes(entity)).unwrap().common().handle;
            (of_kind(is_mesh), of_kind(is_image))
        };
        let (mesh, image) = save_and_open(&mut app);
        select(&mut app, &[mesh, image]);
        let _ = app.dispatch_command("DRAPEIMAGE");
        assert!(drawn(&app, mesh).is_some());

        let (mesh, _) = save_and_open(&mut app);
        assert!(drawn(&app, mesh).is_some_and(|(file, origin)| file.ends_with("Site.jpg") && origin == [100.0, 220.0, 0.0]));
    }

    #[test]
    fn a_typed_place_and_file_ask_for_the_mesh() {
        let (mut app, mesh, _) = mesh_and_image();
        select(&mut app, &[]);
        let _ = app.dispatch_command("DRAPEIMAGE 0,0 8,0 0,6 C:/My photos/Site.jpg");
        assert_eq!(drawn(&app, mesh), None);
        let _ = app.feed_command(StepInput::SelectionComplete(vec![mesh]));
        let _ = app.feed_command(StepInput::Enter);
        assert_eq!(drawn(&app, mesh), Some(("C:/My photos/Site.jpg".to_owned(), [0.0, 6.0, 0.0])));
    }

    #[test]
    fn two_images_of_one_name_keep_a_material_each() {
        let (mut app, ..) = mesh_and_image();
        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;
        let sheet = |folder: &str| Sheet::parse(&format!("0,0 8,0 0,6 {folder}/Site.jpg")).unwrap().material();
        let first = keep_material(doc, sheet("2025")).unwrap();
        let second = keep_material(doc, sheet("2026")).unwrap();
        assert_ne!(first, second);
        assert_eq!(keep_material(doc, sheet("2025")), Some(first));
    }
}
