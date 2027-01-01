//! Folders beside a drawing that belong to it alone, with files it refers to:
//! what a plugin fetched for it, for instance. They go along when the drawing
//! is saved somewhere else. The other files a drawing refers to stay where
//! they are, since more drawings may use them.
//!
//! The drawing names its folders itself: the dictionary [`DICTIONARY`] of its
//! named objects has an XRECORD for each, whose first string (group code 1) is
//! the folder. A bare name is a folder beside the drawing. A full path is a
//! folder that waits for the drawing's first save. In a drawing that has a file
//! it is left alone: such a drawing can come from someone else, and must not
//! have files of this computer copied beside it.

use crate::io::held_files::{self, HeldFile};
use crate::io::xref_model::{to_pathtype_result, Pathtype};
use document::objects::{ObjectType, XRecordValue};
use document::{Document, EntityType, Handle};
use std::io::{self, BufRead, BufReader};
use std::path::{Component, Path, PathBuf};

pub const DICTIONARY: &str = "OCS_OWN_FOLDERS";

/// What a save did with the drawing's own folders.
#[derive(Clone, Debug, Default)]
pub struct Carried {
    /// The folder the drawing went to.
    base: PathBuf,
    folders: Vec<Folder>,
}

#[derive(Clone, Debug)]
struct Folder {
    record: Handle,
    from: PathBuf,
    /// Where it is now, or why it stayed behind.
    to: Result<PathBuf, String>,
    copied: Vec<PathBuf>,
}

impl Carried {
    /// The folders that could not be copied, with the reason. The drawing
    /// refers to them where they were.
    pub fn left_behind(&self) -> impl Iterator<Item = (&Path, &str)> {
        self.folders.iter().filter_map(|folder| Some((folder.from.as_path(), folder.to.as_ref().err()?.as_str())))
    }

    /// Takes the copies away again, for a drawing that was not written.
    pub fn take_back(self) {
        for folder in &self.folders {
            take_away(&folder.copied, &self.base);
        }
    }
}

/// Removes `files`, and the folders below `base` that are empty without them.
fn take_away(files: &[PathBuf], base: &Path) {
    for file in files {
        let _ = std::fs::remove_file(file);
        let folders = file.ancestors().skip(1).take_while(|folder| *folder != base);
        for folder in folders {
            if std::fs::remove_dir(folder).is_err() {
                break;
            }
        }
    }
}

/// Copies the own folders of `doc`, whose file was in `old_base`, to the
/// folder of `file`, and lets `doc` refer to the copies.
pub fn carry(doc: &mut Document, old_base: Option<&Path>, file: &Path) -> Carried {
    let Some((file, base)) = place(file) else {
        return Carried::default();
    };
    let old_base = old_base.and_then(|old_base| std::path::absolute(old_base).ok());
    let mut folders = Vec::new();
    for (record, named) in named(doc) {
        let is_waiting = Path::new(&named).is_absolute();
        let from = if is_waiting && old_base.is_some() {
            continue;
        } else if is_waiting {
            PathBuf::from(&named)
        } else {
            match &old_base {
                Some(old_base) if is_bare_name(&named) && *old_base != base => old_base.join(&named),
                _ => continue,
            }
        };
        if !from.is_dir() {
            continue;
        }
        let mut copied = Vec::new();
        let to = if from.parent() == Some(base.as_path()) {
            Ok(from.clone())
        } else {
            let last = from.file_name().unwrap_or_default().to_string_lossy();
            let (name, files) = if is_waiting {
                let stem = file.file_stem().unwrap_or_default().to_string_lossy();
                (format!("{stem}_{last}"), Ok(files_in_use(doc, &from, &base)))
            } else {
                (last.into_owned(), files_under(&from))
            };
            files.and_then(|files| copy(&from, &files, &base, &name, &mut copied)).map_err(|error| {
                take_away(&copied, &base);
                copied.clear();
                error.to_string()
            })
        };
        folders.push(Folder { record, from, to, copied });
    }
    let carried = Carried { base, folders };
    settle(doc, &carried, &file);
    carried
}

/// Lets `doc`, now at `file`, refer to its own folders where `carried` has
/// them.
pub fn settle(doc: &mut Document, carried: &Carried, file: &Path) {
    let Some((_, base)) = place(file) else {
        return;
    };
    let drawing = crate::entities::point_cloud::OfDrawing::of(doc);
    for Folder { record, from, to, .. } in &carried.folders {
        let Ok(to) = to else {
            name(doc, *record, from.to_string_lossy().into_owned());
            continue;
        };
        let folder = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let full = |rest: &str| to.join(rest).to_string_lossy().into_owned();
        change_references(doc, |held, path| {
            let Some(rest) = inside(path, from, &base) else {
                return;
            };
            // An underlay and a picture on the screen are read from their path
            // as it is, without the folder of the drawing.
            *path = match held {
                Held::OnScreen | Held::File(HeldFile::Underlay) => full(&rest),
                Held::Drawing | Held::File(_) => format!("{folder}/{rest}"),
            };
            if matches!(held, Held::File(HeldFile::PointCloud)) {
                crate::entities::point_cloud::register_source(&drawing, path, to.join(&rest));
            }
        });
        name(doc, *record, folder.clone());
    }
}

/// Lets `doc`, about to be written to `file` in the folder it is in already,
/// name the files in its own folders by their place beside it. A program that
/// opens the drawing somewhere else then finds them there.
pub fn name_beside(doc: &mut Document, file: &Path) {
    let Some((_, base)) = place(file) else {
        return;
    };
    for (_, folder) in named(doc).into_iter().filter(|(_, folder)| is_bare_name(folder)) {
        change_references(doc, |held, path| {
            if matches!(held, Held::OnScreen | Held::File(HeldFile::Underlay)) {
                return;
            }
            if let Some(rest) = inside(path, &base.join(&folder), &base) {
                *path = format!("{folder}/{rest}");
            }
        });
    }
}

/// `file` with its full path, and its folder.
fn place(file: &Path) -> Option<(PathBuf, PathBuf)> {
    let file = std::path::absolute(file).ok()?;
    let base = file.parent().filter(|base| base.is_dir())?.to_path_buf();
    Some((file, base))
}

fn is_bare_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    !name.contains('\\') && matches!((parts.next(), parts.next()), (Some(Component::Normal(_)), None))
}

/// The records of the own folders, with the folder that each names.
fn named(doc: &Document) -> Vec<(Handle, String)> {
    let dictionary = |handle: Handle| match doc.objects.get(&handle) {
        Some(ObjectType::Dictionary(dictionary)) => Some(dictionary),
        _ => None,
    };
    let root = dictionary(doc.header.named_objects_dict_handle);
    let Some(folders) = root.and_then(|root| dictionary(root.get(DICTIONARY)?)) else {
        return Vec::new();
    };
    let records = folders.entries.iter().filter_map(|(_, handle)| match doc.objects.get(handle)? {
        ObjectType::XRecord(record) => record.entries.iter().find_map(|entry| match &entry.value {
            XRecordValue::String(folder) if entry.code == 1 => Some((*handle, folder.clone())),
            _ => None,
        }),
        _ => None,
    });
    records.collect()
}

fn name(doc: &mut Document, record: Handle, folder: String) {
    let Some(ObjectType::XRecord(record)) = doc.objects.get_mut(&record) else {
        return;
    };
    if let Some(entry) = record.entries.iter_mut().find(|entry| entry.code == 1) {
        entry.value = XRecordValue::String(folder);
    }
}

enum Held {
    /// The path of a referenced drawing.
    Drawing,
    File(HeldFile),
    /// The path a raster image is shown from.
    OnScreen,
}

/// Gives every path of a file that `doc` refers to, to change it.
fn change_references(doc: &mut Document, mut change: impl FnMut(Held, &mut String)) {
    for block in doc.block_records.iter_mut() {
        if block.flags.is_xref || block.flags.is_xref_overlay {
            change(Held::Drawing, &mut block.xref_path);
        }
    }
    for (held, path) in doc.objects.values_mut().flat_map(held_files::of_object_mut) {
        change(Held::File(held), path);
    }
    for (lamp, path) in held_files::of_lamps(doc) {
        let mut changed = path.clone();
        change(Held::File(HeldFile::Photometry), &mut changed);
        if changed != path {
            held_files::set_lamp(doc, lamp, changed);
        }
    }
    let pictures = doc.entities().filter_map(|entity| match entity {
        EntityType::RasterImage(image) => Some((image.common.handle, image.file_path.clone())),
        _ => None,
    });
    for (picture, path) in pictures.collect::<Vec<_>>() {
        let mut changed = path.clone();
        change(Held::OnScreen, &mut changed);
        if changed != path {
            if let Some(EntityType::RasterImage(image)) = doc.get_entity_mut(picture) {
                image.file_path = changed;
            }
        }
    }
}

/// The path below `folder` of a file that a drawing in `base` calls `path`.
fn inside(path: &str, folder: &Path, base: &Path) -> Option<String> {
    let full = base.join(path.replace('\\', "/"));
    let rest = to_pathtype_result(&full.to_string_lossy(), &folder.join("_"), Pathtype::Relative).ok()?;
    let rest = rest.strip_prefix("./").unwrap_or(&rest);
    (!path.trim().is_empty() && !rest.is_empty() && !rest.starts_with("..")).then(|| rest.to_owned())
}

/// The files in `folder` that `doc`, in `base`, refers to.
fn files_in_use(doc: &mut Document, folder: &Path, base: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    change_references(doc, |_, path| {
        files.extend(inside(path, folder, base).map(PathBuf::from).filter(|file| folder.join(file).is_file()));
    });
    files.sort();
    files.dedup();
    files
}

fn files_under(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut waiting = vec![PathBuf::new()];
    while let Some(below) = waiting.pop() {
        for entry in std::fs::read_dir(folder.join(&below))? {
            let entry = entry?;
            let path = below.join(entry.file_name());
            // A link to another folder is not this drawing's own.
            if entry.file_type()?.is_dir() {
                waiting.push(path);
            } else if entry.path().is_file() {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Copies `files` from one folder to the folder `name` in `base`. A file that
/// is there already is never replaced: when it differs, the copies go to
/// `name-2`, and so on.
fn copy(from: &Path, files: &[PathBuf], base: &Path, name: &str, copied: &mut Vec<PathBuf>) -> io::Result<PathBuf> {
    let takes_all = |to: &PathBuf| {
        files.iter().all(|file| !to.join(file).exists() || is_same(&from.join(file), &to.join(file)).unwrap_or(false))
            && (to.is_dir() || !to.exists())
    };
    let mut to = base.join(name);
    for number in 2.. {
        if takes_all(&to) {
            break;
        }
        to = base.join(format!("{name}-{number}"));
    }
    for file in files {
        let (source, target) = (from.join(file), to.join(file));
        if target.exists() {
            continue;
        }
        let folder = target.parent().unwrap_or(&to);
        std::fs::create_dir_all(folder)?;
        // Under another name first: a copy that is cut short must not pass
        // for the file.
        let part = folder.join(format!(".{}.ocs-part", target.file_name().unwrap_or_default().to_string_lossy()));
        copied.push(part.clone());
        std::fs::copy(&source, &part)?;
        std::fs::rename(&part, &target)?;
        copied.pop();
        copied.push(target);
    }
    Ok(to)
}

fn is_same(one: &Path, other: &Path) -> io::Result<bool> {
    let [one, other] = [std::fs::File::open(one)?, std::fs::File::open(other)?];
    if one.metadata()?.len() != other.metadata()?.len() {
        return Ok(false);
    }
    let [mut one, mut other] = [one, other].map(|file| BufReader::with_capacity(1 << 16, file));
    loop {
        let (left, right) = (one.fill_buf()?, other.fill_buf()?);
        let read = left.len().min(right.len());
        if left[..read] != right[..read] {
            return Ok(false);
        }
        if read == 0 {
            return Ok(left.len() == right.len());
        }
        one.consume(read);
        other.consume(read);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::objects::{ImageDefinition, Material, XRecord, XRecordEntry};

    /// A drawing that says `folder` is its own, and refers to `files`: a
    /// picture, a texture and a picture that is not its own.
    fn drawing(folder: &str, files: [&str; 3]) -> Document {
        let mut doc = Document::new();
        let root = doc.header.named_objects_dict_handle;
        let list = held_dictionary(&mut doc, root);
        let mut record = XRecord::new();
        record.handle = doc.allocate_handle();
        record.owner = list;
        record.entries.push(XRecordEntry { code: 1, value: XRecordValue::String(folder.into()) });
        if let Some(ObjectType::Dictionary(list)) = doc.objects.get_mut(&list) {
            list.add_entry("SITE", record.handle);
        }
        doc.objects.insert(record.handle, ObjectType::XRecord(record));
        for file in [files[0], files[2]] {
            let mut picture = ImageDefinition::new(file);
            picture.handle = doc.allocate_handle();
            doc.objects.insert(picture.handle, ObjectType::ImageDefinition(picture));
        }
        let mut material = Material::new();
        material.diffuse_map.file_name = files[1].into();
        let handle = doc.allocate_handle();
        doc.objects.insert(handle, ObjectType::Material(Box::new(material)));
        doc
    }

    fn held_dictionary(doc: &mut Document, root: Handle) -> Handle {
        let mut list = document::objects::Dictionary::new();
        list.handle = doc.allocate_handle();
        list.owner = root;
        let handle = list.handle;
        doc.objects.insert(handle, ObjectType::Dictionary(list));
        if let Some(ObjectType::Dictionary(root)) = doc.objects.get_mut(&root) {
            root.add_entry(DICTIONARY, handle);
        }
        handle
    }

    fn refers_to(doc: &mut Document) -> Vec<String> {
        let mut files = Vec::new();
        change_references(doc, |_, path| files.push(path.clone()));
        files.sort();
        files
    }

    fn folder_of(doc: &Document) -> String {
        named(doc)[0].1.clone()
    }

    fn write(file: &Path, text: &str) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn full(path: PathBuf) -> String {
        path.to_string_lossy().replace('\\', "/")
    }

    #[test]
    fn the_folder_of_a_drawing_goes_along_and_nothing_else_does() {
        let root = tempfile::tempdir().unwrap();
        let [old, new] = ["old", "new"].map(|name| root.path().join(name));
        for file in ["plan_GIS/photo.jpg", "plan_GIS/tiles/1.png", "shared.jpg"] {
            write(&old.join(file), file);
        }
        std::fs::create_dir_all(&new).unwrap();
        let photo = full(old.join("plan_GIS/photo.jpg"));
        let mut doc = drawing("plan_GIS", ["../old/plan_GIS/tiles/1.png", &photo, "../old/shared.jpg"]);

        let carried = carry(&mut doc, Some(&old), &new.join("other.dwg"));

        assert_eq!(carried.left_behind().count(), 0);
        assert_eq!(refers_to(&mut doc), ["../old/shared.jpg", "plan_GIS/photo.jpg", "plan_GIS/tiles/1.png"]);
        assert_eq!(folder_of(&doc), "plan_GIS");
        assert_eq!(std::fs::read_to_string(new.join("plan_GIS/tiles/1.png")).unwrap(), "plan_GIS/tiles/1.png");
        assert!(old.join("plan_GIS/photo.jpg").is_file());

        carried.take_back();
        assert_eq!(std::fs::read_dir(&new).unwrap().count(), 0);
    }

    #[test]
    fn a_file_added_to_the_folder_later_is_named_beside_the_drawing() {
        let root = tempfile::tempdir().unwrap();
        let [photo, other] = ["plan_GIS/photo.jpg", "shared/photo.jpg"].map(|file| full(root.path().join(file)));
        let mut doc = drawing("plan_GIS", [&photo, "plan_GIS/tiles/1.png", &other]);

        name_beside(&mut doc, &root.path().join("plan.dwg"));

        assert_eq!(refers_to(&mut doc), [other.as_str(), "plan_GIS/photo.jpg", "plan_GIS/tiles/1.png"]);
    }

    #[test]
    fn a_waiting_folder_gives_the_files_in_use_and_the_name_of_the_drawing() {
        let root = tempfile::tempdir().unwrap();
        let waiting = root.path().join("drafts/7/GIS");
        for file in ["photo.jpg", "map.png", "tried and thrown away.png"] {
            write(&waiting.join(file), file);
        }
        let [photo, map] = ["photo.jpg", "map.png"].map(|file| full(waiting.join(file)));
        let mut doc = drawing(&waiting.to_string_lossy(), [&photo, &map, "shared.jpg"]);

        carry(&mut doc, None, &root.path().join("plan.dwg"));

        assert_eq!(refers_to(&mut doc), ["plan_GIS/map.png", "plan_GIS/photo.jpg", "shared.jpg"]);
        assert_eq!(folder_of(&doc), "plan_GIS");
        assert_eq!(std::fs::read_dir(root.path().join("plan_GIS")).unwrap().count(), 2);
    }

    #[test]
    fn a_drawing_that_has_a_file_gets_nothing_from_a_full_path() {
        let root = tempfile::tempdir().unwrap();
        let [old, new, private] = ["old", "new", "private"].map(|name| root.path().join(name));
        write(&private.join("key.txt"), "secret");
        for folder in [&old, &new] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let key = full(private.join("key.txt"));
        let mut doc = drawing(&private.to_string_lossy(), [&key, "x.jpg", "y.jpg"]);

        carry(&mut doc, Some(&old), &new.join("plan.dwg"));

        assert_eq!(refers_to(&mut doc), [key.as_str(), "x.jpg", "y.jpg"]);
        assert_eq!(std::fs::read_dir(&new).unwrap().count(), 0);
    }

    #[test]
    fn a_file_that_is_there_already_is_never_replaced() {
        let root = tempfile::tempdir().unwrap();
        let [old, new] = ["old", "new"].map(|name| root.path().join(name));
        write(&old.join("plan_GIS/photo.jpg"), "ours");
        write(&new.join("plan_GIS/photo.jpg"), "them");
        let files = ["../old/plan_GIS/photo.jpg", "../old/plan_GIS/photo.jpg", "x.jpg"];
        for _ in 0..2 {
            let mut doc = drawing("plan_GIS", files);
            carry(&mut doc, Some(&old), &new.join("plan.dwg"));
            assert_eq!(refers_to(&mut doc), ["plan_GIS-2/photo.jpg", "plan_GIS-2/photo.jpg", "x.jpg"]);
            assert_eq!(folder_of(&doc), "plan_GIS-2");
        }
        assert_eq!(std::fs::read_to_string(new.join("plan_GIS/photo.jpg")).unwrap(), "them");
        assert_eq!(std::fs::read_dir(&new).unwrap().count(), 2);
    }

    #[test]
    fn a_folder_that_cannot_be_copied_stays_in_use_where_it_was() {
        let root = tempfile::tempdir().unwrap();
        let [old, new] = ["old", "new"].map(|name| root.path().join(name));
        write(&old.join("plan_GIS/a.jpg"), "a");
        std::fs::create_dir_all(new.join("plan_GIS/.a.jpg.ocs-part")).unwrap();
        let mut doc = drawing("plan_GIS", ["../old/plan_GIS/a.jpg", "x.jpg", "y.jpg"]);

        let carried = carry(&mut doc, Some(&old), &new.join("plan.dwg"));

        assert_eq!(carried.left_behind().count(), 1);
        assert_eq!(refers_to(&mut doc), ["../old/plan_GIS/a.jpg", "x.jpg", "y.jpg"]);
        assert_eq!(Path::new(&folder_of(&doc)), old.join("plan_GIS"));
    }
}
