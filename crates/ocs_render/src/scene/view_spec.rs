//! What a view's resident sets depend on besides the drawing itself: the
//! space it draws, the background its colours adapt to, the annotation scale
//! and ANNOALLVISIBLE, the layers it freezes and the viewport whose layer
//! overrides it shows. Built in one place ([`Scene::view_spec`]) and
//! normalized there, so every key, build and patch of a set reads the same
//! inputs instead of each picking the background or the scale on its own.

use super::*;

#[derive(Clone, Copy, Debug)]
pub struct ViewSpec<'a> {
    pub block: Handle,
    pub bg: [f32; 4],
    pub anno_override: Option<f32>,
    pub annotation_scale: Option<Handle>,
    pub all_visible: bool,
    pub frozen: Option<&'a HashSet<Handle>>,
    pub style_viewport: Option<Handle>,
}

/// The camera a pick or a snap is read through: the view projection relative
/// to the eye, the eye, and the pane it fills.
#[derive(Clone, Copy, Debug)]
pub struct PickView {
    pub view_rot: glam::Mat4,
    pub eye: glam::DVec3,
    pub bounds: iced::Rectangle,
}

impl<'a> ViewSpec<'a> {
    /// The same view against another background.
    pub fn with_bg(self, bg: [f32; 4]) -> Self {
        Self { bg, ..self }
    }
}

impl Scene {
    /// The annotation multiplier a view tessellates at: its own (a
    /// viewport's), else CANNOSCALE on the Model tab and 1 on a sheet.
    pub(crate) fn effective_anno(&self, anno_override: Option<f32>) -> f32 {
        anno_override.unwrap_or(if self.session.current_layout == "Model" {
            self.display_settings.annotation_scale
        } else {
            1.0
        })
    }

    /// A view of `block` in the current layout. An empty frozen list is the
    /// same as none.
    pub fn view_spec<'a>(
        &self,
        block: Handle,
        anno_override: Option<f32>,
        annotation_scale: Option<Handle>,
        frozen: Option<&'a HashSet<Handle>>,
        style_viewport: Option<Handle>,
    ) -> ViewSpec<'a> {
        ViewSpec {
            block,
            bg: self.current_bg(),
            anno_override,
            annotation_scale,
            all_visible: self.annotation_all_visible(),
            frozen: frozen.filter(|frozen| !frozen.is_empty()),
            style_viewport,
        }
    }

    /// `spec` as the wire sets key it: an annotation scale that cannot change
    /// the wires is dropped, so distinct viewport scales (and the Model view)
    /// share one resident set (every new scale built the whole model again
    /// and uploaded another GPU copy, ~150 ms). Fills keep the scale.
    pub(crate) fn wire_view_spec<'a>(&self, spec: &ViewSpec<'a>) -> ViewSpec<'a> {
        let affects = self.annotation_affects_wires();
        ViewSpec {
            anno_override: spec.anno_override.filter(|_| affects),
            annotation_scale: spec.annotation_scale.filter(|_| affects),
            frozen: spec.frozen.filter(|frozen| !frozen.is_empty()),
            ..*spec
        }
    }

    /// The layers the view the user works in freezes (the active viewport's
    /// in MSPACE), for [`Self::interaction_view_spec`] to borrow.
    pub(crate) fn interaction_frozen_set(&self) -> HashSet<Handle> {
        self.interaction_viewport_frozen_layers().into_iter().flatten().copied().collect()
    }

    /// The view the user works in: the Model tab, the active viewport in
    /// MSPACE, or the sheet (at the scale it stores).
    pub(crate) fn interaction_view_spec<'a>(&self, frozen: &'a HashSet<Handle>) -> ViewSpec<'a> {
        self.view_spec(
            self.interaction_block_handle(),
            None,
            self.interaction_annotation_scale_handle(),
            Some(frozen),
            self.session.active_viewport,
        )
    }
}
