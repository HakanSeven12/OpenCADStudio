//! How the application handles `ImageMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::ImageMsg;

impl OpenCADStudio {
    pub(super) fn update_image(&mut self, msg: ImageMsg) -> Task<Message> {
        match msg {
            ImageMsg::Pick => {
                Task::perform(crate::io::pick_image_file(), |v0| Message::Image(ImageMsg::PickResult(v0)))
            }
            ImageMsg::PickResult(Ok((path, pw, ph))) => {
                use crate::command::CadCommand;
                use crate::modules::draw::draw::raster_image::ImageCommand;
                let path_str = path.to_string_lossy().into_owned();
                let short = std::path::Path::new(&path_str)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&path_str)
                    .to_string();
                self.command_line
                    .push_output(crate::tf!("IMAGE  \"{short}\": {pw}×{ph} px").as_ref());
                let cmd = ImageCommand::new(path_str, pw, ph);
                let i = self.active_tab;
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
                Task::none()
            }
            ImageMsg::PickResult(Err(e)) => {
                if e != "Cancelled" {
                    self.command_line
                        .push_error(crate::tf!("IMAGE: {e}").as_ref());
                }
                Task::none()
            }
            ImageMsg::EmbedPick => Task::perform(
                crate::io::pick_embedded_image_file(),
                |v0| Message::Image(ImageMsg::EmbedPickResult(v0)),
            ),
            ImageMsg::EmbedPickResult(Ok(image)) => {
                use crate::command::CadCommand;
                use crate::modules::draw::draw::raster_image::ImageCommand;
                self.command_line.push_output(
                    crate::tf!(
                        "IMAGEEMBED  \"{name}\": {w}×{h} px (embedded)",
                        name = image.name.as_str(),
                        w = image.pixel_width,
                        h = image.pixel_height,
                    )
                    .as_ref(),
                );
                let cmd = ImageCommand::new_embedded(image);
                let i = self.active_tab;
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
                Task::none()
            }
            ImageMsg::EmbedPickResult(Err(e)) => {
                if e != "Cancelled" {
                    self.command_line
                        .push_error(crate::tf!("IMAGEEMBED: {e}").as_ref());
                }
                Task::none()
            }
        }
    }
}
