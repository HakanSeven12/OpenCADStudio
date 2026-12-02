//! How the application handles `ModalMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::ModalMsg;

impl OpenCADStudio {
    pub(super) fn update_modal(&mut self, msg: ModalMsg) -> Task<Message> {
        match msg {
            ModalMsg::Grab => {
                // Start a drag; the first ModalDragMove seeds the reference.
                self.modal_frame.modal_dragging = true;
                self.modal_frame.modal_drag_last = None;
                Task::none()
            }
            ModalMsg::ResizeGrab => {
                // Start a resize; the first ModalDragMove seeds the reference.
                self.modal_frame.modal_resizing = true;
                self.modal_frame.modal_drag_last = None;
                Task::none()
            }
            ModalMsg::ContentResized(size) => {
                if !size.width.is_finite()
                    || !size.height.is_finite()
                    || size.width <= 0.0
                    || size.height <= 0.0
                {
                    return Task::none();
                }
                let first_measurement = self.modal_frame.modal_content_size.replace(size).is_none();
                self.mark_startup_modal_shown();
                if first_measurement {
                    let initial_width = self.mtext_editor.as_ref().and_then(|editor| {
                        (editor.editing.is_none() && !editor.keep_width).then(|| {
                            (size.width - 2.0 * super::super::view::overlay::MTEXT_PREVIEW_PAD).max(80.0)
                                / editor.preview_scale()
                        })
                    });
                    if let (Some(editor), Some(width)) = (self.mtext_editor.as_mut(), initial_width)
                    {
                        editor.rect_width = f64::from(width.max(1e-6));
                        self.rebuild_mtext_preview();
                    }
                }
                Task::none()
            }
            ModalMsg::DragMove(p) => {
                if let Some(last) = self.modal_frame.modal_drag_last {
                    let (dx, dy) = (p.x - last.x, p.y - last.y);
                    if self.modal_frame.modal_resizing {
                        // The grip sits bottom-right, so dragging out grows the
                        // box. The delta is added to each dialog's natural size,
                        // so clamp it at zero — dragging in past the natural size
                        // does nothing (the natural size is the floor).
                        let nx = (self.modal_frame.modal_resize.x + dx).max(0.0);
                        let ny = (self.modal_frame.modal_resize.y + dy).max(0.0);
                        let (rx, ry) = (nx - self.modal_frame.modal_resize.x, ny - self.modal_frame.modal_resize.y);
                        self.modal_frame.modal_resize.x = nx;
                        self.modal_frame.modal_resize.y = ny;
                        // The box is centred, so shift the centre by half the
                        // growth to pin the top-left corner — the grip then
                        // tracks the cursor instead of drifting at half speed.
                        self.modal_frame.modal_offset.x += rx * 0.5;
                        self.modal_frame.modal_offset.y += ry * 0.5;
                    } else if self.modal_frame.modal_dragging {
                        self.modal_frame.modal_offset.x += dx;
                        self.modal_frame.modal_offset.y += dy;
                        // Clamp so the dialog stops at the window edge instead
                        // of being squeezed (the off-centre padding shrinks the
                        // dialog once it overlaps a border).
                        if let Some((cw, ch)) = self.modal_outer_size() {
                            let (ww, wh) = if self.mtext_editor.is_some() {
                                self.vp_size
                            } else {
                                self.win_size
                            };
                            let max_x = ((ww - cw) * 0.5).max(0.0);
                            let max_y = ((wh - ch) * 0.5).max(0.0);
                            self.modal_frame.modal_offset.x = self.modal_frame.modal_offset.x.clamp(-max_x, max_x);
                            self.modal_frame.modal_offset.y = self.modal_frame.modal_offset.y.clamp(-max_y, max_y);
                        }
                    }
                }
                if self.modal_frame.modal_dragging || self.modal_frame.modal_resizing {
                    self.modal_frame.modal_drag_last = Some(p);
                }
                Task::none()
            }
            ModalMsg::DragRelease => {
                self.modal_frame.modal_dragging = false;
                self.modal_frame.modal_resizing = false;
                self.modal_frame.modal_drag_last = None;
                Task::none()
            }
        }
    }
}
