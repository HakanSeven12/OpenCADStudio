//! The one table of synthetic handle ranges.
//!
//! Real drawing handles are small. Everything the LISP layer invents (stand-ins, ActiveX
//! objects that are not entities, children the host never gave a handle) carries a marker in
//! the top byte so it can never collide with a real handle. Every kind owns a top byte of its
//! own: a handle is classified by `prefix_of` alone, and no kind can be mistaken for another.
//! Add a new kind HERE, with a byte no other kind uses (the test below checks it).
//!
//! Entity-like children (they behave as entities for entget / entmod / ActiveX, so they are
//! outside the synthetic range):
//! - `ATTRIB_CHILD` (0x01): nested ATTRIB of an INSERT without a host handle.
//! - `POLY_VERTEX` (0x02), `POLY_SEQEND` (0x03): VERTEX and SEQEND of a heavy polyline.
//!
//! Synthetic, non-entity kinds (`is_synthetic`, top byte 0xF0..=0xFF):
//! - `SINGLETON` (0xFF): application, document, collections, preferences (`SINGLETON | n`).
//! - `TABLE_ITEM` (0xFE): interned symbol-table item (layer, style, ...).
//! - `DICT_ROOT` (0xFD): the named object dictionary (`DICT_ROOT_HANDLE`).
//! - `TABLE_OBJ` (0xFC): symbol-table object made by tblobjname.
//! - `DICT_OBJ` (0xFB): dictionary object.
//! - `REACTOR` (0xFA): VLR reactor.
//! - `PENDING_MAKE` (0xF9): stand-in for an entity entmade inside an open BLOCK / INSERT /
//!   POLYLINE sequence.
//! - `DYN_PROPERTY` (0xF8): dynamic-block property.
//! - `INSERT_SEQEND` (0xF7): SEQEND closing an INSERT's attribute chain when the drawing has
//!   no handle for it.
//! - `COLOR_OBJ` (0xF6): ActiveX `IAcadAcCmColor` true-color object.
//! - `HTTP_OBJ` (0xF5): HTTP request object.

pub const PREFIX_MASK: u64 = 0xFF00_0000_0000_0000;

pub const ATTRIB_CHILD: u64 = 0x0100_0000_0000_0000;
pub const POLY_VERTEX: u64 = 0x0200_0000_0000_0000;
pub const POLY_SEQEND: u64 = 0x0300_0000_0000_0000;

pub const SINGLETON: u64 = 0xFF00_0000_0000_0000;
pub const TABLE_ITEM: u64 = 0xFE00_0000_0000_0000;
pub const DICT_ROOT: u64 = 0xFD00_0000_0000_0000;
pub const TABLE_OBJ: u64 = 0xFC00_0000_0000_0000;
pub const DICT_OBJ: u64 = 0xFB00_0000_0000_0000;
pub const REACTOR: u64 = 0xFA00_0000_0000_0000;
pub const PENDING_MAKE: u64 = 0xF900_0000_0000_0000;
pub const DYN_PROPERTY: u64 = 0xF800_0000_0000_0000;
pub const INSERT_SEQEND: u64 = 0xF700_0000_0000_0000;
pub const COLOR_OBJ: u64 = 0xF600_0000_0000_0000;
pub const HTTP_OBJ: u64 = 0xF500_0000_0000_0000;

/// Every kind above, for the uniqueness check and for `is_synthetic`.
pub const ALL: [u64; 14] = [
    ATTRIB_CHILD,
    POLY_VERTEX,
    POLY_SEQEND,
    SINGLETON,
    TABLE_ITEM,
    DICT_ROOT,
    TABLE_OBJ,
    DICT_OBJ,
    REACTOR,
    PENDING_MAKE,
    DYN_PROPERTY,
    INSERT_SEQEND,
    COLOR_OBJ,
    HTTP_OBJ,
];

/// The kind marker of a handle (its top byte).
pub const fn prefix_of(handle: u64) -> u64 {
    handle & PREFIX_MASK
}

/// Whether `handle` is of kind `prefix` (one of the constants above).
pub const fn is_kind(handle: u64, prefix: u64) -> bool {
    prefix_of(handle) == prefix
}

/// Non-entity synthetic handles: top byte 0xF0..=0xFF.
pub const fn is_synthetic(handle: u64) -> bool {
    prefix_of(handle) >= 0xF000_0000_0000_0000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_its_own_top_byte() {
        for (i, a) in ALL.iter().enumerate() {
            assert_eq!(a & !PREFIX_MASK, 0, "{a:#x} is not a bare prefix");
            for b in &ALL[i + 1..] {
                assert_ne!(a, b, "two kinds share the prefix {a:#x}");
            }
        }
    }

    #[test]
    fn a_handle_is_of_exactly_one_kind() {
        for kind in ALL {
            let h = kind | 5;
            let hits = ALL.iter().filter(|k| is_kind(h, **k)).count();
            assert_eq!(hits, 1, "{h:#x} classified {hits} times");
        }
    }

    #[test]
    fn synthetic_range_is_the_f_row() {
        for kind in [SINGLETON, TABLE_ITEM, DICT_ROOT, TABLE_OBJ, DICT_OBJ, REACTOR, PENDING_MAKE, DYN_PROPERTY, INSERT_SEQEND, COLOR_OBJ, HTTP_OBJ] {
            assert!(is_synthetic(kind | 1), "{kind:#x}");
        }
        for kind in [ATTRIB_CHILD, POLY_VERTEX, POLY_SEQEND] {
            assert!(!is_synthetic(kind | 1), "{kind:#x}");
        }
        assert!(!is_synthetic(0x1234));
    }
}
