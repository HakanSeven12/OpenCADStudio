//! How the application handles `AnnoObjectMsg`, the messages of `crate::ui::style::anno_object_scale`.

use super::*;
use crate::ui::style::anno_object_scale::AnnoObjectMsg;

impl OpenCADStudio {
    pub(super) fn update_anno_object(&mut self, msg: AnnoObjectMsg) -> Task<Message> {
        match msg {
            AnnoObjectMsg::ScaleOpen => {
                // The dialog edits the selected objects' per-scale memberships.
                let i = self.active_tab;
                let handles: Vec<_> = self
                    .property_target_handles(i)
                    .into_iter()
                    .filter(|handle| {
                        self.tabs[i]
                            .scene
                            .session.document
                            .get_entity(*handle)
                            .is_some_and(crate::scene::annotative::supports_annotation_context)
                    })
                    .collect();
                if handles.is_empty() {
                    self.command_line.push_info(
                        crate::t!("The selected object does not support annotation scales.")
                            .as_ref(),
                    );
                } else {
                    self.anno_scale.anno_object_scale_target = Some(handles[0]);
                    self.anno_scale.anno_object_scale_extra = handles[1..].to_vec();
                    let document = &self.tabs[i].scene.session.document;
                    self.anno_scale.anno_object_scale = crate::ui::style::anno_object_scale::State {
                        staged: handles
                            .iter()
                            .map(|handle| {
                                let names = crate::scene::annotative::object_scale_memberships(
                                    document, *handle,
                                )
                                .into_iter()
                                .map(|(name, _)| name)
                                .collect();
                                (*handle, names)
                            })
                            .collect(),
                        order: self.tabs[i].scene.scale_names_in_list_order(),
                        ..Default::default()
                    };
                    self.active_modal = Some(crate::app::ModalKind::AnnoObjectScale);
                }
                Task::none()
            }
            AnnoObjectMsg::ScaleCommon(common) => {
                self.anno_scale.anno_object_scale.common_only = common;
                // The shared list opens on its first scale when none of the
                // selected ones is in it.
                if common && self.anno_scale.anno_object_scale.selected_listed().is_empty() {
                    self.anno_scale.anno_object_scale.selected = self
                        .anno_scale.anno_object_scale
                        .listed()
                        .into_iter()
                        .take(1)
                        .collect();
                }
                Task::none()
            }
            AnnoObjectMsg::ScaleSelect(name) => {
                let (ctrl, shift) = (self.keys.ctrl_down, self.keys.shift_down);
                self.anno_scale.anno_object_scale.click(name, ctrl, shift);
                Task::none()
            }
            AnnoObjectMsg::ListScrolled(view) => {
                self.anno_scale.anno_object_scale.list_view = Some(view);
                Task::none()
            }
            AnnoObjectMsg::ScaleAdd => {
                self.anno_scale.anno_object_scale.adding = Some(Vec::new());
                Task::none()
            }
            AnnoObjectMsg::ScaleAddToggle(name) => {
                if let Some(ticked) = self.anno_scale.anno_object_scale.adding.as_mut() {
                    if let Some(at) = ticked.iter().position(|t| t.eq_ignore_ascii_case(&name)) {
                        ticked.remove(at);
                    } else {
                        ticked.push(name);
                    }
                }
                Task::none()
            }
            AnnoObjectMsg::ScaleAddCancel => {
                self.anno_scale.anno_object_scale.adding = None;
                Task::none()
            }
            AnnoObjectMsg::ScaleAddOk => {
                // The ticked scales go to every edited object lacking them,
                // in the drawing's list order.
                let ticked = self.anno_scale.anno_object_scale.adding.take().unwrap_or_default();
                let order = self.tabs[self.active_tab].scene.scale_names_in_list_order();
                for name in order
                    .iter()
                    .filter(|name| ticked.iter().any(|t| t.eq_ignore_ascii_case(name)))
                {
                    for (_, scales) in &mut self.anno_scale.anno_object_scale.staged {
                        if !scales.iter().any(|s| s.eq_ignore_ascii_case(name)) {
                            scales.push(name.clone());
                        }
                    }
                }
                Task::none()
            }
            AnnoObjectMsg::ScaleDelete => {
                if self.anno_scale.anno_object_scale.can_delete() {
                    self.anno_scale.anno_object_scale.delete_picked();
                }
                Task::none()
            }
            AnnoObjectMsg::ScaleOk => {
                self.apply_anno_object_scale();
                self.close_active_modal();
                Task::none()
            }
            AnnoObjectMsg::ScaleToggle(name) => {
                let i = self.active_tab;
                let Some(entity) = self.anno_scale.anno_object_scale_target else {
                    self.command_line.push_info(
                        crate::t!("Select one object first, then run OBJECTSCALE.").as_ref(),
                    );
                    return Task::none();
                };
                if self.tabs[i].scene.is_layer_locked(entity) {
                    self.command_line
                        .push_info(crate::t!("The object is on a locked layer.").as_ref());
                    return Task::none();
                }
                if let Some(sh) = self.tabs[i].scene.scale_handle_ensuring(&name) {
                    self.push_undo_snapshot(i, "OBJECTSCALE");
                    let mut targets = vec![entity];
                    targets.extend(self.anno_scale.anno_object_scale_extra.iter().copied());
                    targets.retain(|handle| !self.tabs[i].scene.is_layer_locked(*handle));
                    let doc = &mut self.tabs[i].scene.session.document;
                    let has = |doc: &document::Document, handle| {
                        crate::scene::annotative::object_scale_memberships(doc, handle)
                            .iter()
                            .any(|(_, h)| *h == sh)
                    };
                    // A scale every object has is taken off them all (none
                    // loses its last scale); otherwise the others get it.
                    let all = targets.iter().all(|handle| has(doc, *handle));
                    for handle in &targets {
                        if all {
                            if crate::scene::annotative::object_scale_memberships(doc, *handle)
                                .len()
                                > 1
                            {
                                crate::scene::annotative::remove_annotation_context_for_scale(
                                    doc, *handle, sh,
                                );
                            }
                        } else if !has(doc, *handle) {
                            crate::scene::annotative::create_annotation_context(doc, *handle, sh);
                        }
                    }
                    self.tabs[i].dirty = true;
                    let changes: Vec<_> = targets
                        .iter()
                        .map(|handle| (*handle, crate::scene::ChangeKind::Modified))
                        .collect();
                    self.tabs[i].scene.bump_entities(&changes);
                    self.invalidate_property_targets(i, &targets);
                    self.refresh_properties();
                } else {
                    self.command_line
                        .push_info(crate::tf!("Unknown annotation scale '{name}'.").as_ref());
                }
                Task::none()
            }
        }
    }

    /// Up or Down in the Annotation Object Scale list, Shift to extend the
    /// selection; the list scrolls to keep the reached scale in view.
    pub(in crate::app) fn anno_object_arrow(
        &mut self,
        direction: crate::ui::messages::ArrowKey,
        shift: bool,
    ) -> Task<Message> {
        let Some((row, count)) = self.anno_scale.anno_object_scale.arrow(direction, shift) else {
            return Task::none();
        };
        let Some(view) = self.anno_scale.anno_object_scale.list_view.as_mut() else {
            return Task::none();
        };
        let Some(offset) = view.offset_for_row(row, count) else {
            return Task::none();
        };
        // Known at once, for the next key before the list reports back.
        view.offset = offset;
        iced::widget::operation::scroll_to(
            crate::ui::style::anno_object_scale::scale_list_id(),
            iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: offset },
        )
    }
}
