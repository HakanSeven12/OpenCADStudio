//! BSCALE: block references scaled about their insertion points, each axis
//! on its own (`modules::insert::bscale` holds the prompts).

use crate::app::{Message, OpenCADStudio};
use crate::modules::draw::select::SelectObjectsCommand;
use crate::modules::insert::bscale::{new_scale, BScaleCommand};
use document::types::{Matrix3, Matrix4};
use document::{EntityType, Handle};
use iced::Task;

fn is_insert(entity: &EntityType) -> bool {
    matches!(entity, EntityType::Insert(_))
}

impl OpenCADStudio {
    fn selected_inserts(&self, i: usize) -> Vec<Handle> {
        let scene = &self.tabs[i].scene;
        scene
            .selected_handles_in_order()
            .into_iter()
            .filter(|h| scene.session.document.get_entity(*h).is_some_and(is_insert))
            .collect()
    }

    fn dispatch_bscale(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let (verb, rest) = cmd.split_once(char::is_whitespace).unwrap_or((cmd, ""));
        match verb.trim_start_matches('.').to_ascii_uppercase().as_str() {
            "BSCALE" | "_BSCALESEL" => {
                let handles = self.selected_inserts(i);
                if !handles.is_empty() {
                    return Some(self.start_count_command(i, Box::new(BScaleCommand::new(handles))));
                }
                // Nothing selected after the selection step ends quietly.
                if verb.eq_ignore_ascii_case("_BSCALESEL") {
                    return Some(Task::none());
                }
                let command = SelectObjectsCommand::filtered(
                    "BSCALE",
                    "_BSCALESEL",
                    "Select objects:",
                    is_insert,
                );
                Some(self.start_count_command(i, Box::new(command)))
            }
            "_BSCALEAPPLY" => {
                self.apply_bscale(i, rest.trim());
                Some(Task::none())
            }
            _ => None,
        }
    }

    /// `_BSCALEAPPLY <A|R> <x> <y> <z> <handles>`.
    fn apply_bscale(&mut self, i: usize, rest: &str) {
        let parts: Vec<&str> = rest.split_whitespace().collect();
        let [mode, x, y, z, list] = parts[..] else {
            return;
        };
        let (Ok(x), Ok(y), Ok(z)) = (x.parse::<f64>(), y.parse::<f64>(), z.parse::<f64>()) else {
            return;
        };
        let relative = mode == "R";
        let handles = crate::modules::annotate::text_edit::parse_handles(list);
        self.tabs[i].scene.session.deselect_all();
        let n = self.replace_texts(i, "BSCALE", &handles, |_, e| {
            let EntityType::Insert(old) = e else {
                return None;
            };
            let (ox, oy, oz) = (old.x_scale(), old.y_scale(), old.z_scale());
            if ox == 0.0 || oy == 0.0 || oz == 0.0 {
                return None;
            }
            let mut ins = old.clone();
            ins.set_x_scale(new_scale(ox, x, relative));
            ins.set_y_scale(new_scale(oy, y, relative));
            ins.set_z_scale(new_scale(oz, z, relative));
            // The attributes sit in world space: scale them in the block's own
            // frame about the insertion point, like the block geometry.
            let ocs = Matrix4::from_matrix3(Matrix3::arbitrary_axis(ins.normal));
            let p = ins.insert_point;
            let r = ins.rotation;
            let rel = ocs
                * Matrix4::translation(p.x, p.y, p.z)
                * Matrix4::rotation_z(r)
                * Matrix4::scaling(ins.x_scale() / ox, ins.y_scale() / oy, ins.z_scale() / oz)
                * Matrix4::rotation_z(-r)
                * Matrix4::translation(-p.x, -p.y, -p.z)
                * ocs.transpose();
            let rel = document::types::Transform::from_matrix(rel);
            for att in &mut ins.attributes {
                document::Entity::apply_transform(att, &rel);
            }
            Some(EntityType::Insert(ins))
        });
        self.command_line
            .push_output(&crate::tr!("bscale", "changed", count = n.to_string()));
    }
}

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 331,
    dispatch: |app, cmd, i| app.dispatch_bscale(cmd, i),
});
