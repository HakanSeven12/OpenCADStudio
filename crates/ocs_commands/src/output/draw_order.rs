//! What a plotted page draws and in which order, the same for every format:
//! by depth, fills under hatches under lines under text.

use super::plot::{hatch_layer, join_bands, wire_layer, PlotContent, PlotImage, PlotWire};
use crate::io::plot_style::{ObjectPlotStyles, PlotStyleTable};
use crate::scene::model::hatch_model::HatchModel;
use std::borrow::Cow;

#[derive(Clone, Copy)]
pub(super) enum DrawItem<'a> {
    WireFill(&'a PlotWire),
    Hatch(&'a HatchModel),
    Image(&'a PlotImage),
    Wire(&'a PlotWire),
    Text(&'a PlotWire),
}

impl<'a> DrawItem<'a> {
    /// The wire it draws a part of.
    pub(super) fn wire(self) -> Option<&'a PlotWire> {
        match self {
            Self::WireFill(wire) | Self::Wire(wire) | Self::Text(wire) => Some(wire),
            Self::Hatch(_) | Self::Image(_) => None,
        }
    }

    /// The drawing layer it is on.
    pub(super) fn layer(self, content: &'a PlotContent) -> Option<&'a str> {
        match self {
            Self::WireFill(wire) | Self::Wire(wire) | Self::Text(wire) => {
                wire_layer(&wire.wire, &content.entity_layers)
            }
            Self::Hatch(hatch) => hatch_layer(hatch, &content.entity_layers),
            Self::Image(_) => None,
        }
    }

    /// The plot style table it plots with: a named (STB) table plots each
    /// object with its own style.
    pub(super) fn plot_style<'s>(
        self,
        content: &PlotContent,
        styles: &'s mut ObjectPlotStyles<'_>,
    ) -> Option<&'s PlotStyleTable> {
        match self {
            Self::WireFill(wire) | Self::Wire(wire) | Self::Text(wire) => {
                styles.table(content.wire_plot_style(&wire.wire))
            }
            Self::Hatch(hatch) => styles.table(content.hatch_plot_style(hatch)),
            Self::Image(_) => None,
        }
    }
}

/// One of the two groups a page draws one after the other.
pub(super) struct DrawGroup<'a> {
    wires: &'a [PlotWire],
    hatches: &'a [HatchModel],
    wipeouts: &'a [HatchModel],
    images: &'a [PlotImage],
}

impl<'a> DrawGroup<'a> {
    /// The groups of `content`, split where its `group_splits` say.
    pub(super) fn of(content: &'a PlotContent) -> [Self; 2] {
        let splits = &content.group_splits;
        let (first_wires, second_wires) =
            content.wires.split_at(splits.wires.min(content.wires.len()));
        let (first_hatches, second_hatches) =
            content.hatches.split_at(splits.hatches.min(content.hatches.len()));
        let (first_wipeouts, second_wipeouts) =
            content.wipeouts.split_at(splits.wipeouts.min(content.wipeouts.len()));
        let (first_images, second_images) =
            content.images.split_at(splits.images.min(content.images.len()));
        [
            Self {
                wires: first_wires,
                hatches: first_hatches,
                wipeouts: first_wipeouts,
                images: first_images,
            },
            Self {
                wires: second_wires,
                hatches: second_hatches,
                wipeouts: second_wipeouts,
                images: second_images,
            },
        ]
    }

    pub(super) fn joined_wires(&self) -> Vec<Cow<'a, PlotWire>> {
        join_bands(self.wires)
    }

    /// The group's items in drawing order; `joined` are its `joined_wires`.
    /// `glyphs` says whether text without a searchable run is drawn too.
    pub(super) fn items<'b>(
        &self,
        joined: &'b [Cow<'a, PlotWire>],
        glyphs: bool,
    ) -> Vec<DrawItem<'b>> {
        let mut items: Vec<(f32, u8, DrawItem<'b>)> = Vec::with_capacity(
            joined.len() * 2 + self.hatches.len() + self.wipeouts.len() + self.images.len(),
        );
        for wire in joined.iter().map(|wire| &**wire) {
            if !wire.fill_tris.is_empty() {
                items.push((wire.draw_depth, 0, DrawItem::WireFill(wire)));
            }
            items.push((wire.draw_depth, 2, DrawItem::Wire(wire)));
            if !wire.searchable_text.is_empty() || (glyphs && !wire.text_verts.is_empty()) {
                items.push((wire.draw_depth, 3, DrawItem::Text(wire)));
            }
        }
        for hatch in self.wipeouts.iter().chain(self.hatches) {
            items.push((hatch.draw_depth, 1, DrawItem::Hatch(hatch)));
        }
        for image in self.images {
            items.push((image.image.draw_depth, 1, DrawItem::Image(image)));
        }
        // Stable: items of one depth and kind keep the order of the content.
        items.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        items.into_iter().map(|(_, _, item)| item).collect()
    }
}
