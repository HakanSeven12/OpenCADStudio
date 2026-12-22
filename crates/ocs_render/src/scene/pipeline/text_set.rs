//! The glyphs a view draws, gathered from its wires in chunks.
//!
//! One flat list made every edit of one text gather the glyphs of the whole
//! drawing again and upload them again: 100,000 texts took 0.4 s, where the
//! same edit of a circle took 17 ms. A set is a list of immutable chunks
//! instead, each with GPU buffers of its own, and an edit makes again only the
//! chunks whose wires changed.
//!
//! Glyphs blend over each other in the order they are submitted, so the order
//! is part of the picture. The chunks lie one behind the other in the order of
//! the wires: read through, a set brought up to date is the set gathered whole.
//!
//! No change list has to be right for that. A chunk remembers what it was made
//! from ([`TextRun`]) and stands only while its wires still say the same.

use std::ops::Range;
use std::sync::{Arc, Weak};

use super::text_gpu::TextVertex;
use crate::scene::model::wire_model::{WireGeom, WireModel};
use crate::scene::slot_table::DrawDepthMap;
use crate::scene::Scene;
use document::Handle;

/// Wires a chunk grows by: its glyphs are counted for so many at a time.
const STEP: usize = 64;
/// A chunk is closed once it holds this many glyph corners: 4096 glyphs, 1.5 MB
/// on the GPU. Smaller ones cost every frame more draws, larger ones cost
/// every edit more upload.
const CHUNK_CORNERS: usize = 4096 * 4;

/// What the glyphs of one wire in a chunk were made from.
#[derive(Debug)]
struct TextRun {
    /// Held weakly, which keeps the address from being used again and the
    /// geometry from being changed in place (`Arc::make_mut` moves it): the
    /// same address is the same glyphs.
    geom: Weak<WireGeom>,
    depth: f32,
    colors: u64,
}

impl TextRun {
    fn of(wire: &WireModel, depth_map: &DrawDepthMap) -> Self {
        Self {
            geom: Arc::downgrade(&wire.geom),
            depth: super::wire_gpu::wire_draw_depth(wire, depth_map),
            colors: color_key(wire),
        }
    }

    fn still_draws(&self, wire: &WireModel, depth_map: &DrawDepthMap) -> bool {
        std::ptr::eq(self.geom.as_ptr(), Arc::as_ptr(&wire.geom))
            && self.depth.to_bits() == super::wire_gpu::wire_draw_depth(wire, depth_map).to_bits()
            && self.colors == color_key(wire)
    }
}

/// What `text_bg_rule_of` reads of a wire besides its geometry.
fn color_key(wire: &WireModel) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = rustc_hash::FxHasher::default();
    match wire.bg_adapt.as_deref() {
        None => wire.color.map(f32::to_bits).hash(&mut hasher),
        Some(adapt) => {
            (adapt.preserve_color || adapt.contrast_bg.is_some()).hash(&mut hasher);
            bytemuck::cast_slice::<_, u8>(&adapt.text_raw_colors).hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// The glyphs of a range of wires, four corners each.
#[derive(Debug, Default)]
pub struct TextChunk {
    runs: Vec<TextRun>,
    pub vertices: Vec<TextVertex>,
}

impl TextChunk {
    fn gather<'a>(
        wires: impl Iterator<Item = &'a WireModel> + Clone,
        depth_map: &DrawDepthMap,
    ) -> Self {
        let corners = wires.clone().map(|wire| wire.text_verts.len()).sum();
        let mut chunk = Self {
            runs: Vec::with_capacity(wires.clone().count()),
            vertices: Vec::with_capacity(corners),
        };
        for wire in wires {
            // Bake the host wire's draw-order depth into its glyphs so
            // text layers like the rest of the entity: its own
            // background fill lands at the same biased depth (glyphs
            // draw after fills and win the LessEqual test), and a
            // hatch later in draw order still covers the text. A
            // tessellation-time value (block-local compose) survives
            // as an offset on top of the wire's depth.
            let run = TextRun::of(wire, depth_map);
            let depth = run.depth;
            chunk
                .vertices
                .extend(wire.text_verts.iter().enumerate().map(|(index, vertex)| {
                    let mut vertex = *vertex;
                    if depth != 0.0 {
                        vertex.draw_depth += depth;
                    }
                    // The view's background resolves adapted glyphs.
                    (vertex.color, vertex.bg_rule) =
                        super::wire_gpu::text_bg_rule_of(wire, index, vertex.color);
                    vertex
                }));
            chunk.runs.push(run);
        }
        chunk
    }

    /// Whether gathering `wires` would make this chunk again.
    fn still_draws<'a>(
        &self,
        mut wires: impl Iterator<Item = &'a WireModel>,
        depth_map: &DrawDepthMap,
    ) -> bool {
        self.runs.iter().all(|run| {
            wires
                .next()
                .is_some_and(|wire| run.still_draws(wire, depth_map))
        }) && wires.next().is_none()
    }

    fn bytes(&self) -> usize {
        self.vertices.capacity() * std::mem::size_of::<TextVertex>()
            + self.runs.capacity() * std::mem::size_of::<TextRun>()
    }
}

/// See the module.
#[derive(Debug, Default)]
pub struct TextSet {
    pub chunks: Vec<Arc<TextChunk>>,
    /// The wire each chunk starts at. It ends where the next one starts, the
    /// last one at the end of the wires.
    starts: Vec<usize>,
}

impl TextSet {
    /// The glyphs of `wires` without those of the `hidden` objects, taking
    /// over the chunks of `previous` that still draw the same.
    pub fn gather(
        wires: &[WireModel],
        hidden: Option<&rustc_hash::FxHashSet<Handle>>,
        depth_map: &DrawDepthMap,
        previous: Option<&Arc<Self>>,
    ) -> Arc<Self> {
        use crate::par::prelude::*;
        let shown = |range: Range<usize>| {
            wires[range].iter().filter(move |wire| {
                wire.display_visible
                    && wire.render_instance.is_none()
                    && !wire.text_verts.is_empty()
                    && hidden.is_none_or(|hidden| {
                        Scene::handle_from_wire_name(&wire.name)
                            .is_none_or(|handle| !hidden.contains(&handle))
                    })
            })
        };
        let previous = previous.filter(|previous| !previous.chunks.is_empty());
        // An edit leaves the wires before the last chunk where they are: a run
        // that is new or grew goes in at the end. The last chunk is cut again,
        // so that what is added there does not pile up in it.
        let mut starts: Vec<usize> = previous
            .map(|previous| {
                previous
                    .starts
                    .iter()
                    .copied()
                    .take_while(|&start| start < wires.len())
                    .collect()
            })
            .unwrap_or_default();
        let last = starts.pop().unwrap_or(0);
        cut(&mut starts, last, wires.len(), &shown);
        let kept: Vec<Option<Arc<TextChunk>>> = match previous {
            Some(previous) => {
                let held: Vec<_> = ranges(&starts, wires.len()).zip(&previous.chunks).collect();
                held.par_iter()
                    .map(|(range, chunk)| {
                        chunk
                            .still_draws(shown(range.clone()), depth_map)
                            .then(|| Arc::clone(chunk))
                    })
                    .collect()
            }
            None => Vec::new(),
        };
        if let Some(previous) = previous {
            if kept.iter().all(Option::is_none) && starts.len() > 1 {
                // Another set of wires: its chunks are cut to its own glyphs.
                return Self::gather(wires, hidden, depth_map, None);
            }
            if starts == previous.starts && kept.iter().all(Option::is_some) {
                return Arc::clone(previous);
            }
        }
        let mut chunks: Vec<(Range<usize>, Option<Arc<TextChunk>>)> = Vec::new();
        let held = kept.len();
        let kept = kept.into_iter().chain(std::iter::repeat(None));
        for (index, (range, kept)) in ranges(&starts, wires.len()).zip(kept).enumerate() {
            if index < held && kept.is_none() {
                chunks.extend(cut_grown(range, &shown).into_iter().map(|part| (part, None)));
            } else {
                chunks.push((range, kept));
            }
        }
        let starts = chunks.iter().map(|(range, _)| range.start).collect();
        let chunks = chunks
            .into_par_iter()
            .map(|(range, kept)| {
                kept.unwrap_or_else(|| Arc::new(TextChunk::gather(shown(range), depth_map)))
            })
            .collect();
        Arc::new(Self { chunks, starts })
    }

    pub fn vertices(&self) -> impl Iterator<Item = &TextVertex> {
        self.chunks.iter().flat_map(|chunk| &chunk.vertices)
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.iter().all(|chunk| chunk.vertices.is_empty())
    }

    /// The bytes its chunks hold, without those of the chunks `seen` before.
    pub fn bytes_once(&self, seen: &mut impl FnMut(usize) -> bool) -> usize {
        self.chunks
            .iter()
            .filter(|chunk| seen(Arc::as_ptr(chunk) as usize))
            .map(|chunk| chunk.bytes())
            .sum()
    }
}

#[cfg(test)]
impl From<Vec<TextVertex>> for TextSet {
    fn from(vertices: Vec<TextVertex>) -> Self {
        Self {
            chunks: vec![Arc::new(TextChunk {
                runs: Vec::new(),
                vertices,
            })],
            starts: vec![0],
        }
    }
}

/// The wires of each chunk.
fn ranges(starts: &[usize], end: usize) -> impl Iterator<Item = Range<usize>> + '_ {
    let ends = starts.iter().skip(1).copied().chain(std::iter::once(end));
    starts
        .iter()
        .copied()
        .zip(ends)
        .map(|(start, end)| start..end)
}

/// The wires of a chunk that is made again, cut anew when texts edited in
/// place have grown it to twice its size.
fn cut_grown<'a, W: Iterator<Item = &'a WireModel>>(
    range: Range<usize>,
    shown: &(impl Fn(Range<usize>) -> W + Sync),
) -> Vec<Range<usize>> {
    let corners: usize = shown(range.clone()).map(|wire| wire.text_verts.len()).sum();
    if corners < 2 * CHUNK_CORNERS {
        return vec![range];
    }
    let mut starts = Vec::new();
    cut(&mut starts, range.start, range.end, shown);
    ranges(&starts, range.end).collect()
}

/// Cut the wires from `start` to `end` into chunks.
fn cut<'a, W: Iterator<Item = &'a WireModel>>(
    starts: &mut Vec<usize>,
    start: usize,
    end: usize,
    shown: &(impl Fn(Range<usize>) -> W + Sync),
) {
    use crate::par::prelude::*;
    if start >= end {
        return;
    }
    let steps: Vec<usize> = (start..end).step_by(STEP).collect();
    let corners: Vec<usize> = steps
        .par_iter()
        .map(|&step| {
            shown(step..(step + STEP).min(end))
                .map(|wire| wire.text_verts.len())
                .sum()
        })
        .collect();
    let mut held = CHUNK_CORNERS;
    for (step, corners) in steps.into_iter().zip(corners) {
        if held >= CHUNK_CORNERS {
            starts.push(step);
            held = 0;
        }
        held += corners;
    }
}

#[cfg(test)]
#[path = "text_set_tests.rs"]
mod tests;
