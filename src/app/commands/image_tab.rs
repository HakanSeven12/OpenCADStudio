//! The contextual "Image" ribbon tab: it shows while only raster images are
//! selected, its sliders and switches show the first one's values, and its
//! tools (`_IMAGETAB <action>`) edit every selected image whose layer is not
//! locked, one undo step each.

use super::*;
use crate::modules::image_tab::VERB;
use crate::ui::ribbon::image_tab::{ImageAdjust, ImageTab};
use document::entities::{ClipMode, ImageDisplayFlags, RasterImage};

impl OpenCADStudio {
    /// Whether the selection is raster images and nothing else. Stops at the
    /// first other object, so a large selection of anything else costs
    /// one look.
    fn only_images_selected(&self, i: usize) -> bool {
        let scene = &self.tabs[i].scene;
        let selected = &scene.session.selection_set.selected;
        !selected.is_empty()
            && selected.iter().all(|handle| {
                matches!(
                    scene.session.document.get_entity(*handle),
                    Some(document::EntityType::RasterImage(_))
                )
            })
    }

    /// The selected images in the order they were picked, when only images
    /// are selected.
    fn selected_raster_images(&self, i: usize) -> Vec<(document::Handle, RasterImage)> {
        if !self.only_images_selected(i) {
            return Vec::new();
        }
        self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .filter_map(|(handle, entity)| match entity {
                document::EntityType::RasterImage(image) => Some((handle, image.as_ref().clone())),
                _ => None,
            })
            .collect()
    }

    /// Show the Image tab while only raster images are selected (and no
    /// editor of its own holds the ribbon), with the first image's values.
    pub(in crate::app) fn sync_image_tab(&mut self, blocked: bool) {
        let i = self.active_tab;
        let first = if blocked || self.tabs.get(i).is_none_or(|tab| tab.is_start) {
            None
        } else if !self.only_images_selected(i) {
            None
        } else {
            let scene = &self.tabs[i].scene;
            let set = &scene.session.selection_set;
            set.selected_order
                .iter()
                .chain(set.selected.iter())
                .find(|handle| set.selected.contains(*handle))
                .and_then(|handle| match scene.session.document.get_entity(*handle) {
                    Some(document::EntityType::RasterImage(image)) => Some(image.clone()),
                    _ => None,
                })
        };
        let state = first.map(|image| {
            let frame = crate::scene::frame::mode(
                &self.tabs[i].scene.session.document,
                crate::scene::frame::FrameKind::Image,
                self.prefs.image_frame,
            );
            ImageTab {
                brightness: image.brightness,
                contrast: image.contrast,
                fade: image.fade,
                shown: image.flags.contains(ImageDisplayFlags::SHOW_IMAGE),
                transparent: image.flags.contains(ImageDisplayFlags::TRANSPARENCY_ON),
                clipped: image.clipping_enabled,
                clip_shown: image.flags.contains(ImageDisplayFlags::USE_CLIPPING_BOUNDARY),
                clip_inverted: image.clip_boundary.clip_mode == ClipMode::Inside,
                frame,
            }
        });
        if let Some(state) = &state {
            let current = match state.frame {
                0 => "_IMAGETAB FRAME 0",
                2 => "_IMAGETAB FRAME 2",
                _ => "_IMAGETAB FRAME 1",
            };
            self.ribbon.set_dropdown_current("IMAGEFRAME_DROPDOWN", current);
        }
        self.ribbon.set_image_context(state.is_some());
        crate::ui::ribbon::image_tab::set(state);
    }

    /// One undo step that edits every selected image not on a locked layer.
    /// Returns how many were edited.
    fn edit_selected_images(
        &mut self,
        i: usize,
        label: &str,
        edit: impl Fn(&mut RasterImage),
    ) -> usize {
        let handles: Vec<_> = self
            .selected_raster_images(i)
            .into_iter()
            .map(|(handle, _)| handle)
            .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
            .collect();
        if handles.is_empty() {
            return 0;
        }
        self.push_undo_snapshot(i, label);
        for handle in &handles {
            if let Some(document::EntityType::RasterImage(image)) =
                self.tabs[i].scene.session.document.get_entity_mut(*handle)
            {
                edit(image);
            }
            self.tabs[i].scene.reseed_derived_caches(*handle);
        }
        let changes: Vec<_> = handles
            .iter()
            .map(|handle| (*handle, crate::scene::ChangeKind::Modified))
            .collect();
        self.tabs[i].scene.bump_entities(&changes);
        self.tabs[i].dirty = true;
        self.refresh_properties();
        handles.len()
    }

    /// Clip to Photo: each selected image to the photo it holds. An image
    /// without a painted surround stays as it is; its reason is reported.
    fn clip_selected_images_to_photo(&mut self, i: usize) {
        let mut clipped: Vec<RasterImage> = Vec::new();
        for (handle, mut image) in self.selected_raster_images(i) {
            if self.tabs[i].scene.is_layer_locked(handle) {
                self.command_line
                    .push_error(crate::t!("The object is on a locked layer.").as_ref());
                continue;
            }
            match crate::modules::insert::pdf_clip::clip_to_photo(&mut image) {
                Ok(()) => clipped.push(image),
                Err(reason) => self
                    .command_line
                    .push_error(&format!("{}: {reason}", image.file_path)),
            }
        }
        if clipped.is_empty() {
            return;
        }
        // The boundary depends on the picture and its size only.
        self.edit_selected_images(i, "IMAGECLIP", |image| {
            if let Some(done) = clipped
                .iter()
                .find(|done| done.file_path == image.file_path && done.size == image.size)
            {
                image.clip_boundary = done.clip_boundary.clone();
                image.clipping_enabled = done.clipping_enabled;
                image.flags |= ImageDisplayFlags::USE_CLIPPING_BOUNDARY;
            }
        });
    }

    /// A slider of the Image tab moved: it shows the value until let go.
    pub(in crate::app) fn image_tab_slide(&mut self, adjust: ImageAdjust, value: u8) {
        crate::ui::ribbon::image_tab::set_draft(adjust, value);
    }

    /// The slider let go: its value goes to the selected images.
    pub(in crate::app) fn image_tab_slide_done(&mut self) {
        let Some((adjust, value)) = crate::ui::ribbon::image_tab::take_draft() else {
            return;
        };
        let i = self.active_tab;
        if i >= self.tabs.len() {
            return;
        }
        self.edit_selected_images(i, "IMAGEADJUST", |image| match adjust {
            ImageAdjust::Brightness => image.brightness = value,
            ImageAdjust::Contrast => image.contrast = value,
            ImageAdjust::Fade => image.fade = value,
        });
    }
}

/// `_IMAGETAB <action>`: the Image tab's tools.
fn start_imagetab_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    let action = command_text[VERB.len()..].trim().to_ascii_uppercase();
    let first = app.selected_raster_images(i).into_iter().next();
    match action.as_str() {
        "RESET" => {
            app.edit_selected_images(i, "IMAGEADJUST", |image| {
                image.brightness = ImageAdjust::Brightness.default_value();
                image.contrast = ImageAdjust::Contrast.default_value();
                image.fade = ImageAdjust::Fade.default_value();
            });
        }
        "CLIP" => {
            let Some((handle, image)) = first else {
                return Some(Task::none());
            };
            if app.tabs[i].scene.is_layer_locked(handle) {
                app.command_line
                    .push_error(crate::t!("The object is on a locked layer.").as_ref());
                return Some(Task::none());
            }
            let (command, first) =
                crate::modules::insert::pdf_clip::PdfClipCommand::new_image_boundary(
                    handle, image,
                );
            if let crate::command::CmdResult::ReportMeasurement(text) = first {
                for line in text.lines() {
                    app.command_line.push_output(line);
                }
            }
            app.command_line.push_info(&command.prompt());
            app.command_line.set_step_options(command.options());
            app.tabs[i].active_cmd = Some(Box::new(command));
            return Some(app.finish_dispatch("IMAGECLIP"));
        }
        "OUTLINE" => app.clip_selected_images_to_photo(i),
        "UNCLIP" => {
            app.edit_selected_images(i, "IMAGECLIP", |image| {
                let mode = image.clip_boundary.clip_mode;
                image.clip_boundary =
                    document::entities::ClipBoundary::full_image(image.size.x, image.size.y);
                image.clip_boundary.clip_mode = mode;
                image.clipping_enabled = false;
            });
        }
        "CLIPSHOW" => {
            let on = !first.as_ref().is_some_and(|(_, image)| {
                image.flags.contains(ImageDisplayFlags::USE_CLIPPING_BOUNDARY)
            });
            app.edit_selected_images(i, "IMAGECLIP", |image| {
                image.flags.set(ImageDisplayFlags::USE_CLIPPING_BOUNDARY, on)
            });
        }
        "INVERT" => {
            let inside = !first
                .as_ref()
                .is_some_and(|(_, image)| image.clip_boundary.clip_mode == ClipMode::Inside);
            app.edit_selected_images(i, "IMAGECLIP", |image| {
                image.clip_boundary.clip_mode =
                    if inside { ClipMode::Inside } else { ClipMode::Outside };
            });
        }
        "SHOW" => {
            let on = !first
                .as_ref()
                .is_some_and(|(_, image)| image.flags.contains(ImageDisplayFlags::SHOW_IMAGE));
            app.edit_selected_images(i, "IMAGE", |image| image.set_visible(on));
        }
        "TRANSPARENCY" => {
            let on = !first.as_ref().is_some_and(|(_, image)| {
                image.flags.contains(ImageDisplayFlags::TRANSPARENCY_ON)
            });
            app.edit_selected_images(i, "TRANSPARENCY", |image| {
                image.flags.set(ImageDisplayFlags::TRANSPARENCY_ON, on)
            });
        }
        frame if frame.starts_with("FRAME ") => {
            let value = frame["FRAME ".len()..].trim();
            if matches!(value, "0" | "1" | "2") {
                return app.dispatch_system_variable(&format!("SETVAR IMAGEFRAME {value}"), i);
            }
        }
        _ => {}
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_IMAGETAB ",
    start: start_imagetab_args,
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::OpenCADStudio;

    fn image() -> document::EntityType {
        let mut image =
            RasterImage::new("img.png", document::types::Vector3::ZERO, 100.0, 50.0);
        image.flags = ImageDisplayFlags::SHOW_IMAGE | ImageDisplayFlags::USE_CLIPPING_BOUNDARY;
        image.brightness = 50;
        image.contrast = 50;
        image.fade = 0;
        document::EntityType::RasterImage(Box::new(image))
    }

    fn line() -> document::EntityType {
        document::EntityType::Line(document::entities::Line::from_points(
            document::types::Vector3::ZERO,
            document::types::Vector3::new(10.0, 0.0, 0.0),
        ))
    }

    fn app_with(entities: Vec<document::EntityType>) -> (OpenCADStudio, Vec<document::Handle>) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let handles = entities
            .into_iter()
            .map(|entity| {
                app.tabs[i]
                    .scene
                    .session
                    .document
                    .add_entity(entity)
                    .expect("entity added")
            })
            .collect();
        app.tabs[i].scene.bump_geometry();
        (app, handles)
    }

    fn select(app: &mut OpenCADStudio, handles: &[document::Handle]) {
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .replace_selection(handles.iter().copied().collect());
        let _ = app.update(Message::Noop);
    }

    fn raster(app: &OpenCADStudio, handle: document::Handle) -> RasterImage {
        match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
            Some(document::EntityType::RasterImage(image)) => image.as_ref().clone(),
            other => panic!("not an image: {other:?}"),
        }
    }

    #[test]
    fn the_tab_shows_while_only_images_are_selected() {
        let (mut app, handles) = app_with(vec![image(), image(), line()]);
        let before = app.ribbon.tab_state("image_tab").0;
        select(&mut app, &handles[..2]);
        assert_eq!(app.ribbon.tab_state("image_tab"), ("image_tab", true));
        // An object of another kind in the selection takes it away.
        select(&mut app, &handles);
        assert_eq!(app.ribbon.tab_state("image_tab"), (before, false));
        select(&mut app, &handles[..1]);
        assert_eq!(app.ribbon.tab_state("image_tab"), ("image_tab", true));
        select(&mut app, &[]);
        assert_eq!(app.ribbon.tab_state("image_tab"), (before, false));
    }

    #[test]
    fn the_switches_edit_every_selected_image_in_one_step() {
        let (mut app, handles) = app_with(vec![image(), image()]);
        select(&mut app, &handles);
        let _ = app.dispatch_command("_IMAGETAB TRANSPARENCY");
        let _ = app.dispatch_command("_IMAGETAB SHOW");
        for handle in &handles {
            let image = raster(&app, *handle);
            assert!(image.flags.contains(ImageDisplayFlags::TRANSPARENCY_ON));
            assert!(!image.flags.contains(ImageDisplayFlags::SHOW_IMAGE));
        }
        // Still selected: the tab stays and shows the new switches.
        let _ = app.update(Message::Noop);
        assert!(crate::ui::ribbon::image_tab::lit("_IMAGETAB TRANSPARENCY"));
        assert!(!crate::ui::ribbon::image_tab::lit("_IMAGETAB SHOW"));
    }

    #[test]
    fn a_slider_writes_its_value_when_let_go() {
        let (mut app, handles) = app_with(vec![image(), image()]);
        select(&mut app, &handles);
        app.image_tab_slide(ImageAdjust::Brightness, 70);
        app.image_tab_slide(ImageAdjust::Brightness, 75);
        assert_eq!(raster(&app, handles[0]).brightness, 50, "not while dragged");
        app.image_tab_slide_done();
        for handle in &handles {
            assert_eq!(raster(&app, *handle).brightness, 75);
        }
        let _ = app.dispatch_command("_IMAGETAB RESET");
        assert_eq!(raster(&app, handles[1]).brightness, 50);
    }

    #[test]
    fn create_clipping_boundary_asks_for_the_boundary_of_the_selected_image() {
        let (mut app, handles) = app_with(vec![image()]);
        select(&mut app, &handles);
        let _ = app.dispatch_command("_IMAGETAB CLIP");
        let i = app.active_tab;
        let command = app.tabs[i].active_cmd.as_ref().expect("IMAGECLIP runs");
        assert_eq!(command.name(), "IMAGECLIP");
        assert!(
            command.prompt().contains("Rectangular"),
            "straight to the boundary: {}",
            command.prompt()
        );
    }

    #[test]
    fn clip_to_photo_leaves_out_the_painted_surround_in_one_undo_step() {
        let dir = std::env::temp_dir().join(format!("ocs_clip_photo_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let file = |name: &str, photo: std::ops::Range<u32>| {
            let path = dir.join(name);
            ::image::RgbImage::from_fn(100, 50, |x, y| {
                let inside = photo.contains(&x) && (10..40).contains(&y);
                ::image::Rgb(if inside { [90, 120, 60] } else { [255; 3] })
            })
            .save(&path)
            .expect("picture written");
            let mut entity = image();
            if let document::EntityType::RasterImage(image) = &mut entity {
                image.file_path = path.to_string_lossy().into_owned();
                // Twice the pixels of the file: the boundary is scaled.
                image.size = document::types::Vector2::new(200.0, 100.0);
            }
            entity
        };
        let (mut app, handles) = app_with(vec![file("a.png", 20..80), file("b.png", 0..0)]);
        select(&mut app, &handles);
        let _ = app.dispatch_command("_IMAGETAB OUTLINE");
        let clipped = raster(&app, handles[0]);
        assert!(clipped.clipping_enabled);
        let ring = crate::entities::raster_image::image_clip_polygon(&clipped).expect("clipped");
        assert_eq!(ring.len(), 4, "{ring:?}");
        assert!(ring.iter().all(|p| {
            [44.0, 156.0].contains(&p[0]) && [24.0, 76.0].contains(&p[1])
        }), "{ring:?}");
        assert!(!raster(&app, handles[1]).clipping_enabled, "nothing but paint");
        app.automation_op(r#"{"op":"undo"}"#);
        assert!(!raster(&app, handles[0]).clipping_enabled);
        // IMAGECLIP's Outline option finds the same boundary.
        select(&mut app, &handles[..1]);
        let _ = app.dispatch_command("_IMAGETAB CLIP");
        let i = app.active_tab;
        let command = app.tabs[i].active_cmd.as_mut().expect("IMAGECLIP runs");
        assert!(command.options().iter().any(|option| option.label == "Outline"));
        let crate::command::CmdResult::Edit(
            crate::command::result::DocumentEdit::UpdateEntityAndFinish { entity, .. },
        ) = command.on_text_input("O").expect("an answer")
        else {
            panic!("the image is clipped at once");
        };
        let document::EntityType::RasterImage(outlined) = entity else {
            panic!("an image");
        };
        assert_eq!(outlined.clip_boundary, clipped.clip_boundary);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remove_clipping_gives_back_the_whole_image() {
        let mut clipped = image();
        if let document::EntityType::RasterImage(image) = &mut clipped {
            image.clipping_enabled = true;
            image.clip_boundary = document::entities::ClipBoundary::rectangular(
                document::types::Vector2::new(10.0, 10.0),
                document::types::Vector2::new(40.0, 30.0),
            );
        }
        let (mut app, handles) = app_with(vec![clipped]);
        select(&mut app, &handles);
        let _ = app.update(Message::Noop);
        assert!(crate::ui::ribbon::image_tab::lit("_IMAGETAB CLIPSHOW"));
        let _ = app.dispatch_command("_IMAGETAB UNCLIP");
        assert!(!raster(&app, handles[0]).clipping_enabled);
    }

    /// An image clipped to raster (10, 10)-(60, 40).
    fn clipped_image() -> document::EntityType {
        let mut entity = image();
        if let document::EntityType::RasterImage(image) = &mut entity {
            image.clip_boundary = document::entities::ClipBoundary::rectangular(
                document::types::Vector2::new(10.0, 10.0),
                document::types::Vector2::new(60.0, 40.0),
            );
            image.clipping_enabled = true;
        }
        entity
    }

    #[test]
    fn a_boundary_grip_reshapes_the_clip_in_one_undo_step() {
        use crate::entities::raster_image::CLIP_GRIP_BASE;
        let (mut app, handles) = app_with(vec![clipped_image()]);
        select(&mut app, &handles);
        app.refresh_selected_grips();
        let i = app.active_tab;
        let ids: Vec<usize> = app.tabs[i].selected_grips.iter().map(|g| g.id).collect();
        assert_eq!(ids, (0..4).map(|k| CLIP_GRIP_BASE + k).collect::<Vec<_>>());

        let before = raster(&app, handles[0]);
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        app.tabs[i].scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
            glam::DVec3::new(-20.0, -20.0, 0.0),
            glam::DVec3::new(120.0, 70.0, 0.0),
            800.0 / 600.0,
        );
        let _ = app
            .perform_grip_drag(i, handles[0], CLIP_GRIP_BASE + 2, [80.5, 4.5, 0.0])
            .expect("grip dragged");
        let after = raster(&app, handles[0]);
        let moved = after.clip_boundary.vertices[1];
        assert!((moved.x - 80.0).abs() < 1e-3 && (moved.y - 45.0).abs() < 1e-3, "{moved:?}");
        assert_eq!(after.clip_boundary.vertices[0], before.clip_boundary.vertices[0]);
        assert_eq!(after.insertion_point, before.insertion_point);
        app.automation_op(r#"{"op":"undo"}"#);
        assert_eq!(raster(&app, handles[0]).clip_boundary, before.clip_boundary);
    }

    #[test]
    fn add_vertex_takes_the_new_boundary_vertex_and_escape_gives_it_back() {
        use crate::entities::raster_image::CLIP_GRIP_BASE;
        use crate::entities::traits::EntityTypeOps;
        use crate::scene::model::object::GripMenuAction;
        let (mut app, handles) = app_with(vec![clipped_image()]);
        select(&mut app, &handles);
        app.refresh_selected_grips();
        let i = app.active_tab;
        let before = raster(&app, handles[0]);
        let items = document::EntityType::RasterImage(Box::new(before.clone())).grip_menu(CLIP_GRIP_BASE);
        let add = items
            .iter()
            .position(|item| item.action == GripMenuAction::AddVertex)
            .expect("Add Vertex offered");
        app.grip_edit.grip_popup = Some(crate::app::GripPopup {
            handle: handles[0],
            grip_id: CLIP_GRIP_BASE,
            anchor: iced::Point::ORIGIN,
            items,
            selected: 0,
            pinned: true,
        });
        let _ = app.on_grip_menu_pick(add);
        assert_eq!(app.tabs[i].selected_grips.len(), 5);
        let active = app.tabs[i].active_grip.as_ref().expect("the new vertex is hot");
        assert_eq!(active.grip_id, CLIP_GRIP_BASE + 1);
        assert!(app.cancel_active_grip_edit());
        assert_eq!(raster(&app, handles[0]).clip_boundary, before.clip_boundary);
    }

    /// The boundary is placed by what the picture shows, so the picture stays
    /// while a vertex is dragged; a whole image being scaled is only a frame.
    #[test]
    fn the_picture_stays_in_view_while_its_boundary_is_dragged() {
        for (entity, shown) in [(clipped_image(), 1), (image(), 0)] {
            let mut entity = entity;
            if let document::EntityType::RasterImage(image) = &mut entity {
                image.file_path = format!("{}/assets/app-icon.png", env!("CARGO_MANIFEST_DIR"));
            }
            let (mut app, handles) = app_with(vec![entity]);
            let i = app.active_tab;
            app.tabs[i].scene.populate_images_from_document();
            assert_eq!(app.tabs[i].scene.images_arc().len(), 1);
            app.tabs[i].scene.previews.preview_hidden.insert(handles[0]);
            app.tabs[i]
                .scene
                .bump_entities(&[(handles[0], crate::scene::ChangeKind::Modified)]);
            assert_eq!(app.tabs[i].scene.images_arc().len(), shown);
        }
    }
}
