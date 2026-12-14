use document::objects::{ObjectType, RasterVariables, WipeoutVariables};
use document::{Document, EntityType, Handle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameKind {
    Image,
    Pdf,
    Dwf,
    Dgn,
    Wipeout,
    Xclip,
    PointCloudClip,
}

pub const ALL_KINDS: [FrameKind; 7] = [
    FrameKind::Image,
    FrameKind::Pdf,
    FrameKind::Dwf,
    FrameKind::Dgn,
    FrameKind::Wipeout,
    FrameKind::Xclip,
    FrameKind::PointCloudClip,
];

/// IMAGEFRAME's value in a new profile: what a drawing without its own
/// image variables shows until the application hands its profile value
/// (`DisplayOptions::image_frame`, `prefs.image_frame`).
pub const DEFAULT_PROFILE_IMAGE_FRAME: i16 = 1;

/// The image variables store the frame as bits: 1 shown, 2 not plotted, so
/// "shown but not plotted" is 3. Any other value is not one the variable
/// can hold, and the profile setting applies.
fn image_mode_from_flags(flags: i16) -> Option<i16> {
    match flags {
        0 => Some(0),
        1 => Some(1),
        3 => Some(2),
        _ => None,
    }
}

fn image_flags_from_mode(mode: i16) -> i16 {
    if mode == 2 {
        3
    } else {
        mode
    }
}

fn root_entry(document: &Document, name: &str) -> Option<Handle> {
    let from_dictionary = |handle| match document.objects.get(&handle) {
        Some(ObjectType::Dictionary(dictionary)) => dictionary
            .entries
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, handle)| *handle),
        _ => None,
    };
    let named = document.header.named_objects_dict_handle;
    // The header names a real root, the one entries are written to
    // (`root_named_dict_handle`): a name it lacks is absent. Walking every
    // object for other ownerless dictionaries is only for a stale header
    // pointer; the frame dropdown asked on every message (#3992).
    if matches!(document.objects.get(&named), Some(ObjectType::Dictionary(_))) {
        return from_dictionary(named);
    }
    from_dictionary(named).or_else(|| {
        document.objects.values().find_map(|object| match object {
            ObjectType::Dictionary(dictionary) if dictionary.owner.is_null() => {
                from_dictionary(dictionary.handle)
            }
            _ => None,
        })
    })
}

fn raster_variables_handle(document: &Document) -> Option<Handle> {
    root_entry(document, "ACAD_IMAGE_VARS").filter(|handle| {
        matches!(
            document.objects.get(handle),
            Some(ObjectType::RasterVariables(_))
        )
    })
}

fn wipeout_variables_handle(document: &Document) -> Option<Handle> {
    root_entry(document, "ACAD_WIPEOUT_VARS").filter(|handle| {
        matches!(
            document.objects.get(handle),
            Some(ObjectType::WipeoutVariables(_))
        )
    })
}

fn drawing_mode(document: &Document, name: &str, default: i16) -> i16 {
    crate::entities::drawing_vars::drawing_variable(document, name)
        .and_then(|value| value.parse::<i16>().ok())
        .unwrap_or(default)
        .clamp(0, 2)
}

/// The frame mode of `kind` in `document`; `profile_image` is the user
/// profile's IMAGEFRAME, which a drawing without image variables shows.
pub fn mode(document: &Document, kind: FrameKind, profile_image: i16) -> i16 {
    match kind {
        FrameKind::Image => raster_variables_handle(document)
            .and_then(|handle| match document.objects.get(&handle) {
                Some(ObjectType::RasterVariables(value)) => {
                    image_mode_from_flags(value.display_image_frame)
                }
                _ => None,
            })
            .unwrap_or(profile_image.clamp(0, 2)),
        FrameKind::Pdf => drawing_mode(document, "PDFFRAME", 1),
        FrameKind::Dwf => document.header.dwf_frame.clamp(0, 2),
        FrameKind::Dgn => document.header.dgn_frame.clamp(0, 2),
        FrameKind::Wipeout => crate::entities::drawing_vars::drawing_variable(document, "WIPEOUTFRAME")
            .and_then(|value| value.parse::<i16>().ok())
            .or_else(|| {
                wipeout_variables_handle(document).and_then(|handle| {
                    match document.objects.get(&handle) {
                        Some(ObjectType::WipeoutVariables(value)) => Some(value.display_frame),
                        _ => None,
                    }
                })
            })
            .unwrap_or(1)
            .clamp(0, 2),
        FrameKind::Xclip => document.header.xclip_frame.clamp(0, 2),
        FrameKind::PointCloudClip => drawing_mode(document, "POINTCLOUDCLIPFRAME", 2),
    }
}

/// Whether `document` holds its own value for `kind`. Only IMAGEFRAME can be
/// missing: a drawing without image variables shows the profile's value, and
/// AutoCAD, which reads it from the drawing, then shows its default frame.
pub fn stored(document: &Document, kind: FrameKind) -> bool {
    match kind {
        FrameKind::Image => raster_variables_handle(document)
            .and_then(|handle| match document.objects.get(&handle) {
                Some(ObjectType::RasterVariables(value)) => {
                    image_mode_from_flags(value.display_image_frame)
                }
                _ => None,
            })
            .is_some(),
        _ => true,
    }
}

/// Whether setting `kind` to `value` has to write the drawing: the value
/// differs, or the drawing only shows it from the profile.
pub fn needs_write(document: &Document, kind: FrameKind, value: i16, profile_image: i16) -> bool {
    mode(document, kind, profile_image) != value.clamp(0, 2) || !stored(document, kind)
}

pub fn master_mode(document: &Document, profile_image: i16) -> i16 {
    let first = mode(document, ALL_KINDS[0], profile_image);
    if ALL_KINDS
        .iter()
        .skip(1)
        .all(|kind| mode(document, *kind, profile_image) == first)
    {
        first
    } else {
        3
    }
}

fn attach_root_entry(document: &mut Document, name: &str, handle: Handle) {
    let root = crate::scene::annotative::root_named_dict_handle(document);
    if let Some(ObjectType::Dictionary(dictionary)) = document.objects.get_mut(&root) {
        dictionary
            .entries
            .retain(|(key, _)| !key.eq_ignore_ascii_case(name));
        dictionary.add_entry(name, handle);
    }
}

fn set_image_mode(document: &mut Document, value: i16) {
    let owner = crate::scene::annotative::root_named_dict_handle(document);
    let handle = raster_variables_handle(document).unwrap_or_else(|| {
        let handle = document.allocate_handle();
        let mut variables = RasterVariables::new();
        variables.handle = handle;
        variables.owner = owner;
        document
            .objects
            .insert(handle, ObjectType::RasterVariables(variables));
        handle
    });
    if let Some(ObjectType::RasterVariables(variables)) = document.objects.get_mut(&handle) {
        variables.owner = owner;
        variables.display_image_frame = image_flags_from_mode(value);
    }
    attach_root_entry(document, "ACAD_IMAGE_VARS", handle);
}

fn set_wipeout_mode(document: &mut Document, value: i16) {
    crate::entities::drawing_vars::set_drawing_variable(document, "WIPEOUTFRAME", &value.to_string());
    let owner = crate::scene::annotative::root_named_dict_handle(document);
    let handle = wipeout_variables_handle(document).unwrap_or_else(|| {
        let handle = document.allocate_handle();
        let mut variables = WipeoutVariables::new();
        variables.handle = handle;
        variables.owner = owner;
        document
            .objects
            .insert(handle, ObjectType::WipeoutVariables(variables));
        handle
    });
    if let Some(ObjectType::WipeoutVariables(variables)) = document.objects.get_mut(&handle) {
        variables.owner = owner;
        variables.display_frame = value;
    }
    attach_root_entry(document, "ACAD_WIPEOUT_VARS", handle);
}

pub fn set_mode(document: &mut Document, kind: FrameKind, value: i16) {
    let value = value.clamp(0, 2);
    match kind {
        FrameKind::Image => set_image_mode(document, value),
        FrameKind::Pdf => crate::entities::drawing_vars::set_drawing_variable(document, "PDFFRAME", &value.to_string()),
        FrameKind::Dwf => document.header.dwf_frame = value,
        FrameKind::Dgn => document.header.dgn_frame = value,
        FrameKind::Wipeout => set_wipeout_mode(document, value),
        FrameKind::Xclip => document.header.xclip_frame = value,
        FrameKind::PointCloudClip => {
            crate::entities::drawing_vars::set_drawing_variable(document, "POINTCLOUDCLIPFRAME", &value.to_string())
        }
    }
}

pub fn set_master_mode(document: &mut Document, value: i16, profile_image: i16) {
    let value = value.clamp(0, 2);
    for kind in ALL_KINDS {
        if needs_write(document, kind, value, profile_image) {
            set_mode(document, kind, value);
        }
    }
}

pub fn kind_for_name(name: &str) -> Option<FrameKind> {
    match name {
        "IMAGEFRAME" => Some(FrameKind::Image),
        "PDFFRAME" => Some(FrameKind::Pdf),
        "DWFFRAME" => Some(FrameKind::Dwf),
        "DGNFRAME" => Some(FrameKind::Dgn),
        "WIPEOUTFRAME" => Some(FrameKind::Wipeout),
        "XCLIPFRAME" => Some(FrameKind::Xclip),
        "POINTCLOUDCLIPFRAME" => Some(FrameKind::PointCloudClip),
        _ => None,
    }
}

pub fn entity_kind(entity: &EntityType) -> Option<FrameKind> {
    match entity {
        EntityType::RasterImage(_) => Some(FrameKind::Image),
        EntityType::Underlay(underlay) => Some(underlay_kind(underlay)),
        EntityType::Wipeout(_) => Some(FrameKind::Wipeout),
        _ => None,
    }
}

fn underlay_kind(underlay: &document::entities::Underlay) -> FrameKind {
    match underlay.underlay_type {
        document::entities::UnderlayType::Pdf => FrameKind::Pdf,
        document::entities::UnderlayType::Dwf => FrameKind::Dwf,
        document::entities::UnderlayType::Dgn => FrameKind::Dgn,
    }
}

pub fn affected(entity: &EntityType, kind: FrameKind) -> bool {
    match kind {
        FrameKind::Image => matches!(entity, EntityType::RasterImage(_)),
        FrameKind::Pdf | FrameKind::Dwf | FrameKind::Dgn => matches!(
            entity,
            EntityType::Underlay(underlay) if underlay_kind(underlay) == kind
        ),
        FrameKind::Wipeout => matches!(entity, EntityType::Wipeout(_)),
        FrameKind::Xclip => matches!(entity, EntityType::Insert(_)),
        FrameKind::PointCloudClip => matches!(
            entity,
            EntityType::Extended(extended)
                if matches!(
                    &extended.data,
                    document::entities::ExtendedEntityData::PointCloud(_)
                        | document::entities::ExtendedEntityData::PointCloudEx(_)
                )
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_frame_equal_to_profile_still_lands_in_drawing() {
        let mut document = Document::new();
        assert!(!stored(&document, FrameKind::Image));
        assert_eq!(mode(&document, FrameKind::Image, 0), 0, "shown from the profile");
        assert!(
            needs_write(&document, FrameKind::Image, 0, 0),
            "the drawing has no value of its own yet"
        );
        set_mode(&mut document, FrameKind::Image, 0);
        assert!(stored(&document, FrameKind::Image));
        assert_eq!(mode(&document, FrameKind::Image, 1), 0, "the drawing now wins over the profile");
        assert!(!needs_write(&document, FrameKind::Image, 0, 1));
        assert!(needs_write(&document, FrameKind::Image, 1, 1));
    }

    #[test]
    fn master_frame_writes_image_frame_missing_from_drawing() {
        let mut document = Document::new();
        let shown = mode(&document, FrameKind::Image, 1);
        set_master_mode(&mut document, shown, 1);
        assert!(stored(&document, FrameKind::Image));
    }
}
