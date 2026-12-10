//! DWF and DGN underlays as the scene draws and snaps them: the display
//! wires of a sheet, and its vectors in the form PDF object snaps read. The
//! sheets themselves are read in `media::vector`.

pub use crate::media::vector::*;

mod wires;

pub use wires::display_wires;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use document::entities::UnderlayType;

/// Forget what was read from `path` (its bytes changed), and the vectors
/// drawn from it.
pub fn forget(path: &str) {
    crate::media::vector::forget(path);
    vector_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|k| k.0 != path);
}

fn vector_cache(
) -> &'static Mutex<crate::media::pdf_source::BudgetedRasterCache<Key, Option<Arc<crate::scene::model::pdf_vector::PageVectors>>>> {
    static CACHE: OnceLock<
        Mutex<crate::media::pdf_source::BudgetedRasterCache<
            Key,
            Option<Arc<crate::scene::model::pdf_vector::PageVectors>>,
        >>,
    > = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(crate::media::pdf_source::BudgetedRasterCache::new()))
}

/// Approximate retained bytes of converted page vectors, for the budget:
/// segment storage and embedded image pixels dominate.
fn page_vectors_bytes(pv: &crate::scene::model::pdf_vector::PageVectors) -> usize {
    use crate::scene::model::pdf_vector as pv_mod;
    let mut total = std::mem::size_of::<pv_mod::PageVectors>();
    for path in &pv.paths {
        total += std::mem::size_of::<pv_mod::PdfPath>();
        for sub in &path.subpaths {
            total += std::mem::size_of::<pv_mod::SubPath>()
                + sub.segments.capacity() * std::mem::size_of::<pv_mod::Segment>();
        }
        total += path.closes.capacity() * std::mem::size_of::<pv_mod::SubClose>();
    }
    total += pv
        .texts
        .iter()
        .map(|t| std::mem::size_of::<pv_mod::PdfText>() + t.text.capacity() + t.font.capacity())
        .sum::<usize>();
    total += pv
        .images
        .iter()
        .map(|i| std::mem::size_of::<pv_mod::PdfImage>() + i.rgba.capacity())
        .sum::<usize>();
    total += pv.order.capacity() * std::mem::size_of::<pv_mod::Drawn>()
        + pv.oc_marks.capacity() * std::mem::size_of::<usize>();
    total
}

/// The sheet's geometry as page vectors for object snaps, in sheet units,
/// memoised.
pub fn page_vectors(
    kind: UnderlayType,
    path: &str,
    item: &str,
    hidden: &[String],
) -> Option<Arc<crate::scene::model::pdf_vector::PageVectors>> {
    let key = (path.to_string(), layered_item(item, hidden));
    if let Some(hit) = vector_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
    {
        return hit;
    }
    let value = sheet_without(kind, path, item, hidden).map(|s| Arc::new(to_page_vectors(&s)));
    let cost = value.as_ref().map_or(0, |pv| page_vectors_bytes(pv));
    vector_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert_with_budget(
            key,
            value.clone(),
            cost,
            crate::media::pdf_source::raster_cache_budget_bytes().max(cost),
        );
    value
}

fn to_page_vectors(sheet: &Sheet) -> crate::scene::model::pdf_vector::PageVectors {
    use crate::scene::model::pdf_vector as pv;
    let paths = sheet
        .paths
        .iter()
        .map(|p| pv::PdfPath {
            subpaths: p
                .subpaths
                .iter()
                .map(|sp| pv::SubPath {
                    segments: sp
                        .segments
                        .iter()
                        .map(|s| match s {
                            Segment::Line(a, b) => pv::Segment::Line(*a, *b),
                            Segment::Cubic(a, b, c, d) => pv::Segment::Cubic(*a, *b, *c, *d),
                        })
                        .collect(),
                    closed: sp.closed,
                })
                .collect(),
            stroke: p.stroke.map(|(c, w)| (c, w.max(0.0))),
            fill: p.fill,
            pen: None,
            closes: Vec::new(),
            clip: None,
        })
        .collect();
    pv::PageVectors {
        paths,
        ..Default::default()
    }
}
