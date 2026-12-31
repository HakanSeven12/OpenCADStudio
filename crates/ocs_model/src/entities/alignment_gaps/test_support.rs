//! Test help: alignments with a part the library does not draw, made from
//! drawn ones (no drawing tool writes a shape it does not decode).

use super::*;

/// A transition shape the library keeps but does not draw.
const UNDRAWN: i32 = 264;

/// The bit at `i` of `data`, the first bit of a byte its highest.
fn bit(data: &[u8], i: usize) -> bool {
    data[i / 8] & (0x80 >> (i % 8)) != 0
}

/// Whether a full 32-bit long (code `00`, then four bytes low first)
/// holding `value` starts at bit `i`.
fn long_at(data: &[u8], i: usize, value: i32) -> bool {
    if i + 34 > data.len() * 8 || bit(data, i) || bit(data, i + 1) {
        return false;
    }
    value.to_le_bytes().iter().enumerate().all(|(b, byte)| (0..8).all(|k| bit(data, i + 2 + b * 8 + k) == (byte & (0x80 >> k) != 0)))
}

fn shapes_of(data: &ToolsetEntity) -> Vec<i32> {
    data.alignment_elements()
        .unwrap()
        .iter()
        .filter_map(|el| match &el.kind {
            Kind::SpiralIn { shape, .. } | Kind::SpiralOut { shape, .. } | Kind::FreeSpiralCurveSpiral { shape, .. } => Some(shape.code()),
            _ => None,
        })
        .collect()
}

/// Every transition of alignment `h` given the undrawn shape code: each
/// stored clothoid code (256) whose change turns one transition's shape
/// into the undrawn one, and nothing else, is changed.
pub fn undraw(doc: &mut document::Document, h: document::Handle) {
    let document::EntityType::Extended(x) = doc.get_entity_mut(h).expect("the alignment") else { panic!("an alignment") };
    let document::entities::ExtendedEntityData::Civil(data) = &mut x.data else { panic!("an alignment") };
    let before = shapes_of(data);
    let (start, end) = {
        let (_, s, e) = data.main_stream().unwrap();
        (s, e)
    };
    let mut changed = 0;
    for i in start..end.saturating_sub(34) {
        if !long_at(data.raw_dwg_data.as_ref().unwrap(), i, 256) {
            continue;
        }
        let mut trial = data.clone();
        let bytes = trial.raw_dwg_data.as_mut().unwrap();
        // 256 to 264: the first byte 0x00 becomes 0x08.
        let at = i + 2 + 4;
        bytes[at / 8] |= 0x80 >> (at % 8);
        let after = shapes_of(&trial);
        let differing = before.iter().zip(&after).filter(|(a, b)| a != b).count();
        if after.len() == before.len() && differing == changed + 1 && after.iter().filter(|c| **c == UNDRAWN).count() == changed + 1 {
            *data = trial;
            changed += 1;
        }
    }
    assert_eq!(changed, before.len(), "every transition given the undrawn shape");
}
