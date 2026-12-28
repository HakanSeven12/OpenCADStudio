//! Compressed files for tests, made from their LAS files.

use std::io::Cursor;

use ::laz::{LasZipCompressor, LazItemRecordBuilder, LazVlrBuilder};

/// How [`compressed`] cuts the points into chunks.
#[derive(Clone, Copy, Debug)]
pub enum Cut<'a> {
    /// So many points in each, and the rest in the last one.
    Every(u32),
    /// As many as these.
    Into(&'a [usize]),
    /// All in one, without a table: the oldest files.
    Whole,
}

/// The LAS file `las`, compressed.
pub fn compressed(las: &[u8], cut: Cut<'_>) -> Vec<u8> {
    let head = super::head(&mut Cursor::new(las)).expect("a LAS file");
    let (from, size) = (head.start as usize, head.size);
    let to = from + head.total as usize * size;
    let extra = (size - head.fields.size) as u16;
    let items = LazItemRecordBuilder::default_for_point_format_id(las[104], extra);
    let record = LazVlrBuilder::new(items.expect("a known format"));
    let record = match cut {
        Cut::Every(count) => record.with_fixed_chunk_size(count),
        Cut::Into(_) => record.with_variable_chunk_size(),
        Cut::Whole => record.with_fixed_chunk_size(head.total as u32),
    };
    let record = record.build();
    let mut data = Vec::new();
    record.write_to(&mut data).expect("into memory");

    // The record that says how they are compressed comes last before them.
    let mut file = las[..from].to_vec();
    let mut about = [0u8; 54];
    about[2..16].copy_from_slice(b"laszip encoded");
    about[18..20].copy_from_slice(&22204u16.to_le_bytes());
    about[20..22].copy_from_slice(&(data.len() as u16).to_le_bytes());
    file.extend(about);
    file.extend(&data);
    let start = file.len();
    let records = u32::from_le_bytes([file[100], file[101], file[102], file[103]]) + 1;
    file[96..100].copy_from_slice(&(start as u32).to_le_bytes());
    file[100..104].copy_from_slice(&records.to_le_bytes());
    file[104] |= 128;

    let mut file = Cursor::new(file);
    file.set_position(start as u64);
    let mut packer = LasZipCompressor::new(file, record).expect("a packer");
    let points = &las[from..to];
    if let Cut::Into(counts) = cut {
        let mut at = 0;
        let parts = counts.iter().map(|count| {
            at += count * size;
            &points[at - count * size..at]
        });
        packer.compress_chunks(parts).expect("packs");
    } else {
        packer.compress_many(points).expect("packs");
    }
    packer.done().expect("packs");
    let mut file = packer.into_inner().into_inner();
    if let Cut::Whole = cut {
        // Neither the table nor the number that says where it is.
        let table = u64::from_le_bytes(std::array::from_fn(|k| file[start + k]));
        file.truncate(table as usize);
        file.drain(start..start + 8);
        file[start - data.len()] = 1;
    }
    let end = file.len();
    file.extend(&las[to..]);
    super::copy::move_pointers(&mut file, to as u64, end as u64);
    file
}
