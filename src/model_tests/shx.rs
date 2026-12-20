use crate::text::shx::*;

/// Shape bytecode for a glyph: a horizontal 6-unit stroke, then end.
/// (`0x60` = length 6, direction 0.)
const BAR: [u8; 2] = [0x60, 0x00];

/// The open worker reads the font of each text style, also of a style
/// that no text in model space uses. The first refresh of the
/// Properties palette resolves each style on the UI thread
/// (`set_fixed_text_heights`), and read those font files there. The open
/// reads them on a thread of its own, done before the open returns: the UI
/// thread then reads nothing.
#[test]
fn the_open_worker_reads_the_font_of_a_style_that_no_text_uses() {
    let path = tmp("unused-style.shx", &synthetic_bigfont());
    let mut document = document::Document::new();
    let mut style = document::tables::TextStyle::new("UNUSED");
    style.font_file = path.clone();
    document.text_styles.add(style).unwrap();

    // The open worker.
    let prepared = std::thread::spawn(move || {
        let mut caches = crate::scene::build_derived_caches_impl(&document, None, None, false);
        let (document, _) =
            crate::scene::prepare_open_geometry(document, &mut caches, [0.0, 0.0, 0.0, 1.0]);
        document
    })
    .join()
    .unwrap();
    let document = prepared;

    // The UI thread: the style is resolved from what the worker read.
    let before = FILE_READS.with(|count| count.get());
    crate::entities::common::set_fixed_text_heights(&document);
    assert_eq!(
        FILE_READS.with(|count| count.get()) - before,
        0,
        "the UI thread reads no font file"
    );
    assert!(
        load_file(&path).is_some(),
        "the font is in the cache for the draw"
    );
}

fn tmp(name: &str, bytes: &[u8]) -> String {
    let dir = std::env::temp_dir().join(format!("ocs-shx-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path.to_string_lossy().into_owned()
}

/// A `bigfont 1.0` with the Big5 codes of `中` (0xA4A4) and `一` (0xA440).
pub(crate) fn synthetic_bigfont() -> Vec<u8> {
    bigfont_with(&[0xA4A4, 0xA440])
}

/// A `bigfont 1.0` with one glyph at each of `codes`, laid out like
/// `chineset.shx`: header, 8-byte entries in a sparse table, font header
/// shape 0 (`name NUL above below modes`).
pub(crate) fn bigfont_with(codes: &[u16]) -> Vec<u8> {
    let mut b = b"AutoCAD-86 bigfont 1.0\r\n\x1a".to_vec();
    let entries = 2 + 2 * codes.len() as u16;
    b.extend_from_slice(&8u16.to_le_bytes());
    b.extend_from_slice(&entries.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // one lead-byte range
    b.extend_from_slice(&0x80u16.to_le_bytes());
    b.extend_from_slice(&0xFFu16.to_le_bytes());
    let table_at = b.len();
    b.resize(table_at + 8 * entries as usize, 0);
    let head_data: Vec<u8> = [b"BIG\x00".as_slice(), &[48u8, 0, 2]].concat();
    let glyph_data: Vec<u8> = [b"\x00".as_slice(), &BAR].concat();
    let head_off = b.len() as u32;
    b.extend_from_slice(&head_data);
    let glyph_off = b.len() as u32;
    b.extend_from_slice(&glyph_data);
    // Slot 0 = shape 0; even slots from 2 = the glyphs (odd slots stay empty).
    let mut entry = |slot: usize, code: u16, len: u16, off: u32| {
        let at = table_at + slot * 8;
        b[at..at + 2].copy_from_slice(&code.to_le_bytes());
        b[at + 2..at + 4].copy_from_slice(&len.to_le_bytes());
        b[at + 4..at + 8].copy_from_slice(&off.to_le_bytes());
    };
    entry(0, 0, head_data.len() as u16, head_off);
    for (i, &code) in codes.iter().enumerate() {
        entry(2 + 2 * i, code, glyph_data.len() as u16, glyph_off);
    }
    b
}
