//! The points of a compressed LAS file, which is a LAZ file.
//!
//! The header and the records are those of a LAS file, with one more record
//! that says how the points are compressed: in chunks, each on its own, so
//! that they can be unpacked side by side. The first 8 bytes of the points say
//! where the table is that has the bytes of each chunk, and also its points if
//! they are not the same number in all. The table comes after the chunks. The
//! oldest files have one chunk, and neither those 8 bytes nor a table.

use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::ops::Range;

use ::laz::laszip::ChunkTable;
use ::laz::{DecompressionSelection, LasZipDecompressor, LasZipError, LazDecompressor, LazVlr};

use super::parts::{Run, LEAST};
use super::{bytes, Head, PACKED, UNPACKED};

/// What a cloud shows of a point. The newer formats keep each field apart, and
/// the others are not unpacked.
pub(super) const SHOWN: DecompressionSelection = DecompressionSelection(
    DecompressionSelection::Z
        | DecompressionSelection::CLASSIFICATION
        | DecompressionSelection::FLAGS
        | DecompressionSelection::INTENSITY
        | DecompressionSelection::RGB,
);

/// How the points of a file are compressed.
pub(super) struct Packed {
    how: LazVlr,
    /// The points and the bytes of each chunk, unless they are all in one.
    chunks: Option<ChunkTable>,
    /// The bytes of the record that says it.
    record: Range<usize>,
}

impl Packed {
    /// `None` when the file does not say it, or when it does not hold the
    /// chunks and the points that it says.
    pub(super) fn of(file: &mut (impl Read + Seek), head: &Head) -> Option<Packed> {
        let whose = (LazVlr::USER_ID.as_bytes(), LazVlr::RECORD_ID);
        let mut records = head.records[0].read(file)?.into_iter();
        let place = records
            .find(|record| (record.user(), record.number) == whose)?
            .data;
        if place.end > head.start {
            return None;
        }
        let mut data = vec![0u8; (place.end - place.start) as usize];
        file.seek(SeekFrom::Start(place.start)).ok()?;
        file.read_exact(&mut data).ok()?;
        let how = LazVlr::from_buffer(&data).ok()?;
        let chunks = u16::from_le_bytes(bytes(&data, 0)?) != 1;
        if how.items_size() != head.size as u64 {
            return None;
        }
        Some(Packed {
            chunks: if chunks {
                Some(table(&how, file, head)?)
            } else {
                None
            },
            how,
            record: place.start as usize - 54..place.end as usize,
        })
    }

    /// Takes what it says of the packing out of the bytes `before` the points:
    /// what is left is for points that are not compressed.
    pub(super) fn take_out(&self, before: &mut Vec<u8>) {
        before.drain(self.record.clone());
        let records = u32::from_le_bytes(std::array::from_fn(|k| before[100 + k]));
        before[100..104].copy_from_slice(&(records - 1).to_le_bytes());
        before[104] &= !PACKED;
    }

    /// Gives the points of `file` in blocks: the place of the first one, and
    /// the bytes that they have in a LAS file. The fields that are not `wanted`
    /// may be anything.
    pub(super) fn each_block<E: From<io::Error>>(
        &self,
        file: &mut (impl Read + Seek + Send + Sync),
        head: &Head,
        wanted: DecompressionSelection,
        visit: impl FnMut(u64, &[u8]) -> Result<(), E>,
    ) -> Result<(), E> {
        self.blocks_of(UNPACKED, file, head, wanted, visit)
    }

    /// [`Packed::each_block`] with `most` bytes in a block at most.
    fn blocks_of<E: From<io::Error>>(
        &self,
        most: usize,
        file: &mut (impl Read + Seek + Send + Sync),
        head: &Head,
        wanted: DecompressionSelection,
        mut visit: impl FnMut(u64, &[u8]) -> Result<(), E>,
    ) -> Result<(), E> {
        let (size, chunk) = (head.size, self.how.chunk_size() as usize);
        let mut points = (most / size).max(1);
        if chunk < points {
            points -= points % chunk;
        }
        let mut block = vec![0u8; (points as u64).min(head.total) as usize * size];
        file.seek(SeekFrom::Start(head.start))?;
        let mut unpacker = self
            .unpacker(BufReader::new(file), wanted)
            .map_err(failed)?;
        let mut next = 0;
        while next < head.total {
            let here = (points as u64).min(head.total - next);
            let bytes = &mut block[..here as usize * size];
            crate::par::background(|| unpacker.decompress_many(bytes)).map_err(failed)?;
            visit(next, bytes)?;
            next += here;
        }
        Ok(())
    }

    /// Unpacks the points of `file`, which is at their start.
    fn unpacker<'a>(
        &self,
        file: impl Read + Seek + Send + Sync + 'a,
        wanted: DecompressionSelection,
    ) -> ::laz::Result<Box<dyn LazDecompressor + Send + 'a>> {
        let how = self.how.clone();
        #[cfg(not(target_arch = "wasm32"))]
        if self.chunks.is_some() {
            let unpacker = ::laz::ParLasZipDecompressor::selective(file, how, wanted)?;
            return Ok(Box::new(unpacker));
        }
        Ok(Box::new(LasZipDecompressor::selective(file, how, wanted)?))
    }

    /// The points in runs of one chunk, or of several small ones. `None` when
    /// they are not in chunks, or when one is of more than `most` bytes unpacked.
    pub(super) fn runs(&self, head: &Head, most: usize) -> Option<Vec<Run>> {
        let mut runs: Vec<Run> = Vec::new();
        let (mut first, mut from) = (0, head.start + 8);
        for (k, chunk) in self.chunks.as_ref()?.into_iter().enumerate() {
            if first == head.total {
                break;
            }
            // The last one may say more points than it has.
            let points = chunk.point_count.min(head.total - first);
            if points > (most / head.size) as u64 {
                return None;
            }
            let to = from + chunk.byte_count;
            match runs.last_mut().filter(|run| run.points < LEAST) {
                Some(run) => {
                    run.points += points;
                    run.bytes.end = to;
                    run.chunks.end = k + 1;
                }
                None => runs.push(Run {
                    first,
                    points,
                    bytes: from..to,
                    chunks: k..k + 1,
                }),
            }
            (first, from) = (first + points, to);
        }
        Some(runs)
    }

    /// The bytes that the points of some runs have in a LAS file, out of the
    /// bytes of their chunks. The web has no workers to ask for them.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn unpack(&self, _: &[&Run], _: &[u8]) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn unpack(&self, runs: &[&Run], bytes: &[u8]) -> io::Result<Vec<u8>> {
        let Some(table) = &self.chunks else {
            return Err(io::ErrorKind::Unsupported.into());
        };
        let chunks = runs.iter().flat_map(|run| &table[run.chunks.clone()]);
        let chunks: Vec<_> = chunks.copied().collect();
        let points: u64 = runs.iter().map(|run| run.points).sum();
        let mut unpacked = vec![0u8; (points * self.how.items_size()) as usize];
        ::laz::par_decompress_selective(bytes, &mut unpacked, &self.how, &chunks, SHOWN)
            .map_err(failed)?;
        Ok(unpacked)
    }
}

/// The table of the chunks, held against the file and the points of its header
/// before anything is unpacked.
fn table(how: &LazVlr, file: &mut (impl Read + Seek), head: &Head) -> Option<ChunkTable> {
    let mut file = BufReader::new(file);
    let mut eight = |from| {
        let mut eight = [0u8; 8];
        file.seek(from).ok()?;
        file.read_exact(&mut eight).ok()?;
        Some(eight)
    };
    // A program that could not go back to say where the table is says it at
    // the end.
    let first = head.start + 8;
    let place = |said: [u8; 8]| {
        let at = u64::try_from(i64::from_le_bytes(said)).ok();
        at.filter(|at| *at >= first)
    };
    let at = match place(eight(SeekFrom::Start(head.start))?) {
        Some(at) => at,
        None => place(eight(SeekFrom::End(-8))?)?,
    };
    // After its version, how many chunks. Each starts with a point that is not
    // compressed.
    let count = u32::from_le_bytes(bytes(&eight(SeekFrom::Start(at))?, 4)?);
    let room = at - first;
    if u64::from(count) > room / head.size as u64 {
        return None;
    }
    file.seek(SeekFrom::Start(head.start)).ok()?;
    let table = ChunkTable::read_from(&mut file, how).ok()?;
    let bytes: u64 = table.into_iter().map(|chunk| chunk.byte_count).sum();
    let points: u64 = table.into_iter().map(|chunk| chunk.point_count).sum();
    (bytes <= room && points >= head.total).then_some(table)
}

fn failed(why: LasZipError) -> io::Error {
    match why {
        LasZipError::IoError(why) => why,
        why => io::Error::other(why),
    }
}

#[cfg(test)]
#[path = "laz_tests.rs"]
mod tests;
