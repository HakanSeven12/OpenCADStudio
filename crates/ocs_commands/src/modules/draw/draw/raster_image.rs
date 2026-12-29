// IMAGE / IMAGEEMBED commands — place a raster image in the drawing.
//
// IMAGE references the picture by path (RasterImage + ImageDefinition);
// IMAGEEMBED packs the encoded raster inside the
// drawing as an OLE2FRAME so the .dwg travels alone.
//
// Workflow (both commands):
//   1. File dialog opens (async, handled in update.rs).
//   2. User picks insertion point (first click).
//      A georeferenced file (GeoTIFF tags or a world file) offers its own
//      place instead: Enter or G commits it at once.
//   3. User drags to pick width; height is computed from the image's aspect ratio.
//   4. Entity is committed.

use crate::t;
use document::entities::RasterImage;
use document::types::Vector3;
use document::EntityType;
use glam::DVec3;
use ocs_model::media::image_source::DecodedImage;

use crate::command::{CadCommand, CmdResult, WorkingPlane};
use crate::io::ole_embed::{build_embedded_ole, corners_from_placement, EmbeddedImage};
use crate::scene::model::wire_model::WireModel;
use crate::command::result::DocumentEdit;

/// Where the picture's pixels come from.
#[derive(Clone)]
pub enum ImageSource {
    /// Reference by path — the drawing stores the file location.
    File(String),
    /// Embedded — the encoded raster travels inside the drawing.
    Embedded(EmbeddedImage),
}

pub struct ImageCommand {
    source: ImageSource,
    /// CLI name: "IMAGE" for a path reference, "IMAGEEMBED" when embedded.
    name: &'static str,
    pixel_width: u32,
    pixel_height: u32,
    origin: Option<DVec3>,
    plane: WorkingPlane,
    /// The file's own placement (GeoTIFF tags or a world file), offered as
    /// the default insertion.
    georef: Option<crate::io::georef::Georef>,
    /// A pasted clipboard image: its default width (world units), shown at
    /// the cursor until the insertion point is picked; the size is then
    /// dragged as a distance from that point, or Enter keeps the default.
    paste_width: Option<f64>,
    /// The file unpacked, held until the scene has the image: one too large
    /// for the cache would be unpacked again as it is placed.
    _picture: Option<DecodedImage>,
}

impl ImageCommand {
    pub fn new(file_path: String, pixel_width: u32, pixel_height: u32) -> Self {
        Self {
            georef: crate::io::georef::find(&file_path),
            source: ImageSource::File(file_path),
            name: "IMAGE",
            pixel_width,
            pixel_height,
            origin: None,
            plane: WorkingPlane::default(),
            paste_width: None,
            _picture: None,
        }
    }

    /// An image whose file is unpacked already.
    pub fn unpacked(file_path: String, picture: DecodedImage) -> Self {
        Self {
            _picture: Some(picture.clone()),
            ..Self::new(file_path, picture.source_width, picture.source_height)
        }
    }

    /// PASTECLIP of a clipboard image (a screenshot saved as `file_path`):
    /// the insertion point (the image follows the cursor at its default
    /// size, one unit per 100 px), then its width dragged as the distance
    /// from that point; Enter keeps the default size.
    pub fn pasted(file_path: String, pixel_width: u32, pixel_height: u32) -> Self {
        Self {
            source: ImageSource::File(file_path),
            name: "PASTECLIP",
            pixel_width,
            pixel_height,
            origin: None,
            plane: WorkingPlane::default(),
            georef: None,
            paste_width: Some((pixel_width as f64 / 100.0).max(1.0)),
            _picture: None,
        }
    }

    pub fn new_embedded(image: EmbeddedImage) -> Self {
        let (pixel_width, pixel_height) = (image.pixel_width, image.pixel_height);
        Self {
            source: ImageSource::Embedded(image),
            name: "IMAGEEMBED",
            pixel_width,
            pixel_height,
            origin: None,
            plane: WorkingPlane::default(),
            georef: None,
            paste_width: None,
            _picture: None,
        }
    }

    fn source_name(&self) -> std::borrow::Cow<'_, str> {
        match &self.source {
            ImageSource::File(path) => std::borrow::Cow::Borrowed(short_name(path)),
            ImageSource::Embedded(image) => std::borrow::Cow::Owned(image.name.clone()),
        }
    }

    fn aspect(&self) -> f64 {
        if self.pixel_height == 0 {
            1.0
        } else {
            self.pixel_width as f64 / self.pixel_height as f64
        }
    }

    /// The image at its georeferenced place. Those are world coordinates, so
    /// the current UCS does not apply.
    fn georeferenced_entity(&self) -> Option<EntityType> {
        let (ImageSource::File(path), Some(georef)) = (&self.source, self.georef) else {
            return None;
        };
        let (corner, u, v) = georef.placement(self.pixel_height);
        let mut img = RasterImage::new(
            path,
            Vector3::new(corner.x, corner.y, corner.z),
            self.pixel_width as f64,
            self.pixel_height as f64,
        );
        img.u_vector = Vector3::new(u.x, u.y, u.z);
        img.v_vector = Vector3::new(v.x, v.y, v.z);
        img.flags = document::entities::ImageDisplayFlags::SHOW_IMAGE
            | document::entities::ImageDisplayFlags::SHOW_NOT_ALIGNED
            | document::entities::ImageDisplayFlags::USE_CLIPPING_BOUNDARY;
        Some(EntityType::RasterImage(Box::new(img)))
    }

    /// A paste's width: the cursor's distance from the insertion point, in
    /// the working plane.
    fn drag_width(&self, origin: DVec3, pt: DVec3) -> f64 {
        let delta = self.plane.to_local(pt) - self.plane.to_local(origin);
        delta.truncate().length().max(0.001)
    }

    fn make_entity(&self, origin: DVec3, width_pt: DVec3) -> EntityType {
        let origin = self.plane.to_local(origin);
        let width_pt = self.plane.to_local(width_pt);
        let world_width = (width_pt.x - origin.x).abs().max(0.001);
        let ins = Vector3::new(origin.x, origin.y, origin.z);

        match &self.source {
            ImageSource::File(path) => {
                let world_height = world_width / self.aspect();
                let mut img = RasterImage::with_size(
                    path,
                    ins,
                    self.pixel_width as f64,
                    self.pixel_height as f64,
                    world_width,
                    world_height,
                );
                img.flags = document::entities::ImageDisplayFlags::SHOW_IMAGE
                    | document::entities::ImageDisplayFlags::SHOW_NOT_ALIGNED
                    | document::entities::ImageDisplayFlags::USE_CLIPPING_BOUNDARY;
                self.plane.place_entity(EntityType::RasterImage(Box::new(img)))
            }
            ImageSource::Embedded(image) => {
                let (upper_left, lower_right) =
                    corners_from_placement(ins, world_width, self.aspect());
                let ole = build_embedded_ole(image, upper_left, lower_right);
                self.plane
                    .place_entity(EntityType::Ole2Frame(Box::new(ole)))
            }
        }
    }
}

impl CadCommand for ImageCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        self.name
    }

    fn prompt(&self) -> String {
        if self.paste_width.is_some() && self.origin.is_none() {
            t!("PASTECLIP  Specify insertion point (%{name}):  ", name = self.source_name())
                .into_owned()
        } else if self.paste_width.is_some() {
            t!("PASTECLIP  Specify size (drag) <default size>:  ").into_owned()
        } else if self.origin.is_none() && self.georef.is_some() {
            t!(
                "IMAGE  Specify insertion point or [Georeferenced] <Georeferenced> (%{name}):  ",
                name = self.source_name()
            )
            .into_owned()
        } else if self.origin.is_none() {
            t!(
                "IMAGE  Specify insertion point (%{name}):  ",
                name = self.source_name()
            )
            .into_owned()
        } else {
            t!("IMAGE  Specify width (drag right):").into_owned()
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        if self.origin.is_none() && self.georef.is_some() {
            vec![crate::command::CmdOption::new("Georeferenced", "G")]
        } else {
            Vec::new()
        }
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        // A typed size is the width itself, not a distance towards the cursor.
        // `300,50` is the other corner, never a width with a decimal comma.
        if let Some(origin) = self.origin {
            let width = crate::entities::common::parse_length(text).filter(|width| *width > 0.0)?;
            let entity = self.make_entity(origin, origin + self.plane.x * width);
            return Some(CmdResult::Edit(DocumentEdit::CommitAndExit(entity)));
        }
        let keyword = text.trim().to_ascii_uppercase();
        if keyword.is_empty() || !"GEOREFERENCED".starts_with(&keyword) {
            return None;
        }
        self.georeferenced_entity().map(|v0| CmdResult::Edit(DocumentEdit::CommitAndExit(v0)))
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if let (Some(origin), Some(_)) = (self.origin, self.paste_width) {
            let width = self.drag_width(origin, pt);
            let entity = self.make_entity(origin, origin + self.plane.x * width);
            CmdResult::Edit(DocumentEdit::CommitAndExit(entity))
        } else if let Some(origin) = self.origin {
            let entity = self.make_entity(origin, pt);
            CmdResult::Edit(DocumentEdit::CommitAndExit(entity))
        } else {
            self.origin = Some(pt);
            CmdResult::NeedPoint
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        // If origin is set, place with a default width of 1 unit * pixel count / 100
        if let Some(origin) = self.origin {
            let default_w = (self.pixel_width as f64 / 100.0).max(1.0);
            let width_pt = origin + self.plane.x * default_w;
            let entity = self.make_entity(origin, width_pt);
            CmdResult::Edit(DocumentEdit::CommitAndExit(entity))
        } else {
            self.georeferenced_entity()
                .map_or(CmdResult::Cancel, |v0| CmdResult::Edit(DocumentEdit::CommitAndExit(v0)))
        }
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        let (origin_local, width) = match (self.paste_width, self.origin) {
            // A paste previews the image's outline at the cursor, then
            // sized by the cursor's distance from the insertion point.
            (Some(width), None) => (self.plane.to_local(pt), width),
            (Some(_), Some(origin)) => (self.plane.to_local(origin), self.drag_width(origin, pt)),
            (None, _) => {
                let origin_local = self.plane.to_local(self.origin?);
                let point_local = self.plane.to_local(pt);
                (origin_local, (point_local.x - origin_local.x).abs().max(0.001))
            }
        };
        let height = width / self.aspect();
        let corners = [
            origin_local,
            origin_local + DVec3::X * width,
            origin_local + DVec3::new(width, height, 0.0),
            origin_local + DVec3::Y * height,
        ]
        .map(|point| self.plane.to_world(point).as_vec3().to_array());
        let [p0, p1, p2, p3] = corners;

        Some(WireModel {
            bg_adapt: None,
            point_marker: None,
            world_width: 0.0,
            display_visible: true,
            snap_only: false,
            plot_visible: true,
            fill_is_3d: false,
            fill_is_2d_solid: false,
            render_instance: None,
            dash_from_start: false,
            name: "image_preview".into(),
            color: WireModel::CYAN,
            selected: false,
            line_weight_px: 1.0,
            aci: 0,
            aabb: WireModel::UNBOUNDED_AABB,
            plinegen: true,
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![p0, p1, p2, p3, p0].into(),
                points_low: Default::default(),
                key_vertices: vec![],
                ..Default::default()
            }),
            ..Default::default()
        })
    }
}

impl crate::command::DynamicInput for ImageCommand {
    /// The size step asks for the width, so its box shows and takes the width,
    /// not the distance towards the cursor. A paste is sized by that distance.
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        self.origin.filter(|_| self.paste_width.is_none()).map(|origin| DynSpec {
            anchor: DynAnchor::Point(origin),
            fields: vec![DynFieldSpec::new(DynRole::Width)],
            guide: DynGuide::None,
            ref_point: None,
        })
    }
}

fn short_name(path: &str) -> &str {
    std::path::Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path)
}

#[cfg(test)]
mod paste_tests {
    use super::*;

    fn placed(result: CmdResult) -> RasterImage {
        let CmdResult::Edit(DocumentEdit::CommitAndExit(EntityType::RasterImage(img))) = result else {
            panic!("the image must be placed");
        };
        *img
    }

    /// A pasted clipboard image follows the cursor, asks for its insertion
    /// point, then for its size: dragged as the distance from that point.
    #[test]
    fn pasted_image_is_placed_at_the_picked_point_and_dragged_to_size() {
        let mut cmd = ImageCommand::pasted("shot.png".into(), 400, 200);
        assert!(cmd.prompt().contains("insertion point"), "{}", cmd.prompt());
        assert!(cmd.on_mouse_move(DVec3::new(1.0, 1.0, 0.0)).is_some(), "preview at the cursor");
        assert!(matches!(cmd.on_point(DVec3::new(10.0, 20.0, 0.0)), CmdResult::NeedPoint));
        assert!(cmd.prompt().contains("size"), "{}", cmd.prompt());
        assert!(cmd.on_mouse_move(DVec3::new(16.0, 28.0, 0.0)).is_some(), "preview while sizing");
        let img = placed(cmd.on_point(DVec3::new(16.0, 28.0, 0.0)));
        assert_eq!((img.insertion_point.x, img.insertion_point.y), (10.0, 20.0));
        assert!((img.width() - 10.0).abs() < 1e-9, "width {}", img.width());
        assert!((img.height() - 5.0).abs() < 1e-9, "height {}", img.height());
    }

    /// A typed width is the image's width, wherever the cursor stands.
    #[test]
    fn a_typed_width_is_the_width_of_the_image() {
        let mut cmd = ImageCommand::new("scan.png".into(), 400, 200);
        let _ = cmd.on_point(DVec3::new(10.0, 20.0, 0.0));
        let _ = cmd.on_mouse_move(DVec3::new(16.0, 28.0, 0.0));
        assert!(cmd.on_text_input("300,50").is_none(), "a corner");
        let img = placed(cmd.on_text_input("100").expect("a width"));
        assert_eq!((img.insertion_point.x, img.insertion_point.y), (10.0, 20.0));
        assert!((img.width() - 100.0).abs() < 1e-9, "width {}", img.width());
        assert!((img.height() - 50.0).abs() < 1e-9, "height {}", img.height());
    }

    /// Enter at the size prompt keeps the default size, one unit per 100 px.
    #[test]
    fn pasted_image_enter_keeps_the_default_size() {
        let mut cmd = ImageCommand::pasted("shot.png".into(), 400, 200);
        let _ = cmd.on_point(DVec3::new(10.0, 20.0, 0.0));
        let img = placed(cmd.on_enter());
        assert!((img.width() - 4.0).abs() < 1e-9, "width {}", img.width());
        assert!((img.height() - 2.0).abs() < 1e-9, "height {}", img.height());
    }
}
