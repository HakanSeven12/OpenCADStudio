# ECW as this crate reads it

What the decoder relies on, and how each rule is known. Nothing here comes
from ECW SDK source, headers or binaries, nor from GDAL's ECW driver; see
"Where this comes from" at the end.

Notation: BE and LE are big and little endian, `u16`/`u32`/`u64` unsigned
integers, `f64` an IEEE-754 double. The sample files named here are test files
of the GDAL repository (`autotest/gdrivers/data/ecw`), which are not in this
repository: **jrc** (400x400 RGB, v2), **spif** (`spif83`, 519x512 grey, v2)
and **stefan** (162x150 RGBA, v3).

## 1. Overview

A file is a header, a table of resolution levels, a block index and blocks.
Each block holds one entropy-coded stream per sub-band and band. Decoding is:
streams to integers, times the quantisation step, inverse wavelet transform
level by level, then YCbCr to RGB for colour files.

## 2. Version 2

### 2.1 Fixed header (89 bytes, integers BE, reals LE)

| Offset | Type | Field |
|---|---|---|
| 0, 1 | u8, u8 | `0x65`, version 2 |
| 2 | u8 | 1 in every file seen, unknown |
| 3 | u8 | colour: 1 grey, 2 RGB (stored as YCbCr) |
| 4 | u8 | number of levels |
| 5 | u8 | 4 in every file seen, unknown |
| 6, 10 | u32 | width, height |
| 14 | u16 | bands |
| 16 | u16 | cell type, 1 for 8 bits |
| 18, 20 | u16 | block width, block height |
| 22 | u16 | target compression rate |
| 24 | u8 | units, 1 for metres (only value seen) |
| 25, 33 | f64 | cell size x, y |
| 41, 49 | f64 | origin x, y: the upper-left corner of the upper-left pixel |
| 57, 73 | char[16] | datum and projection names, NUL-terminated |

The geotransform is `[origin_x, cell_x, 0, origin_y, 0, -|cell_y|]`: a positive
stored `cell_y` does not flip the picture.

### 2.2 Levels

One record per level: `u8` index, `u32` sub-band width, `u32` height, then one
`u32` quantisation step per band. Level 0 is the coarsest and has four
sub-bands (LL, S1, S2, S3); the others have three (S1, S2, S3). Each level is
half the next one, rounded up, and the last is half the image.

### 2.3 Block index

`u32` BE length (counting the type byte), `u8` type, content. Blocks start
right after it, at `data_base`.

- Type 1: `u64` LE block offsets from `data_base`, plus a final total.
- Type 3: the same table, compressed as in section 9.

### 2.4 Blocks

Blocks are stored level by level, coarsest first, and in row order within a
level. A block covers `block_w x block_h` coefficients of each sub-band, cut at
the right and bottom edges. It holds `n = bands * (4 if level 0 else 3)`
streams: `n - 1` offsets (`u32` BE, from the end of this table) of streams 1 to
`n - 1`, then the streams, band by band and sub-band by sub-band.

### 2.5 Walking without an index

A block ends where its last stream ends, which decoding that stream tells. The
walk reproduces the raw index of jrc and the end of spif exactly. It is used
when a compressed index cannot be read.

## 3. Version 3

### 3.1 Boxes

A sequence of boxes as in ISO/IEC 15444-1 (`u32` BE size, type, payload; size 1
means a `u64` size follows): `ecw `, `ftyp`, `ecwh` (holding `ihdr`, `bpcc`,
`cdef`), `gtif`, `ecwc`, `meta` and others. In `cdef`, a channel of type 1 is
opacity. `gtif` has a `u32` length, a zero byte, and records (`u16` BE tag,
`u32` BE length, data) with GeoTIFF tags.

### 3.2 `ihdr` (BE)

Levels at 1 (`u8`), colour at 2 (`u8`), height at 3 and width at 7 (`u32`, in
that order), bands at 11 (`u16`), cell type at 13 (`u8`), block width and
height at 15 and 17 (`u16`), target rate at 20 (`u16`).

### 3.3 `ecwc` (LE)

1. Level records: `u32` index, width, height, then a `u32` step per band.
2. A `u16` of unknown meaning.
3. Per block, a `u64` absolute offset and a `u32` length.
4. The blocks, as in 2.4.

## 4. Streams

The first byte is the type. Coefficients fill the block in row order, and
decoding stops when all of them are produced.

### 4.1 Type 2: Huffman

`u16` LE node count, then the tree in pre-order: `0x00` an inner node (child 0,
then child 1), `0x80` + `u16` LE a long leaf, `0x40..=0x7F` a short leaf. Bits
follow, least significant first. The stream takes `(bits used >> 3) + 1` bytes
after the tree.

- Long leaf: bit 15 set, a run of `v & 0x3FFF` zeros; otherwise bit 14 is the
  sign and `v & 0x3FFF` the magnitude.
- Short leaf: bit 5 set, a run of `c & 0x0F` zeros; otherwise bit 4 is the sign
  and `c & 0x0F` the magnitude.

Only this reading of the bits makes every detail stream of spif and jrc produce
exactly its number of coefficients.

### 4.2 Type 5: all zero

One byte.

### 4.3 Type 6: raw symbols

`u16` LE values that read like long leaves.

### 4.4 Types 1 and 3

Type 1 holds raw `i16` LE coefficients. Type 3 holds the same bytes compressed
as in section 9.

## 5. Dequantisation

`coefficient * step[level][band]`, with no reconstruction offset.

## 6. Inverse transform

### 6.1 One dimension

```
x[2i]     = L[i] - (H[i-1] + H[i]) / 2
x[2i + 1] = H[i] + (L[i] + L[i+1]) / 2      edges: H[-1] = H[0], L[m] = L[m-1]
```

The weights came out of a free linear fit of jrc's pixels to its coefficients.
The patents describe a 3-tap inverse filter, which this is.

### 6.2 Two dimensions

`lo = horizontal(LL, S2)`, `hi = horizontal(S1, S3)`, `out = vertical(lo, hi)`.

### 6.3 Levels

Start from LL of level 0; each level's result is the next one's `L`.

### 6.4 Rounding

Floating point throughout. Grey: `floor`, then clamp to 0..=255. Bands of colour
files and opacity: `floor(v + 0.5)`, then clamp.

## 7. Colour

Bands 0 to 2 are Y, Cb, Cr with no offset of 128, and the JPEG constants:
`R = Y + 1.402 Cr`, `G = Y - 0.344136 Cb - 0.714136 Cr`, `B = Y + 1.772 Cb`.

## 8. Reduced views

A view is taken from the smallest reconstructed level with at least its pixels,
sampled at the nearest pixel with a 16.16 fixed-point step. LL alone is never
used as a view.

## 9. Type-3 compression

A range coder with a quasi-static model, of the kind published by M. Schindler
in 1997-98.

**Frame.** A first byte `0x00` that carries nothing, the coded bytes, and a
final `u24` BE equal to the length of the whole.

**Model.** 257 symbols: the bytes, and 256 for the end. Frequencies total 4096,
starting uniform. Symbols are grouped in periods of 36, 72, 144, 288... up to a
cap. The table in use is frozen during a period. At its end the counts become
the new table, then each count is halved and forced odd, and the shortfall to
4096 is spread over the symbols of the next period, so the counts total 4096
again when it ends.

**Coder.** A 31-bit interval, widened by whole bytes while it is at most 2^23.
Each symbol takes `floor(width / 4096)` times its frequency; the last one takes
the rest.

**Evidence.** The 119-byte index of spif decodes to the table that the walk of
2.5 finds, and encoding that table again gives the same 119 bytes. That is a
test in `type3.rs`.

## 10. Not known

- The cap of the period in section 9. The files seen only show that it is at
  least 144; 2000 is assumed. It matters after 252 symbols. A wrong value is
  normally detected through the frame length, and an index then falls back to
  the walk; a stream fails.
- Bit exactness. Against a reference decoder, grey pixels are within 1 (98 %
  equal) and colour within 2 on the three files; on a private 8-level RGB file,
  within 3 at full resolution, and up to 5 on a few dozen samples of its
  reduced views.
- The scale of LL when the step of level 0 is not 1.
- Runs with bit 4 (short) or bit 14 (long) set, other stream types, more than
  8 bits, and other colour codes. These are refused, not guessed.

## Where this comes from

Sources used: the expired patents US 6,201,897 and US 6,442,298, the Wikipedia
article on ECW, byte analysis of the sample files and of one private file, and
the pixels and header values that GDAL with the read-only ECW driver of QGIS
gives for them.

This description and the decoder were written by AI agents (Claude Opus 5.5),
directed by David Oliveira, with separate agents for the format analysis and
the code. The session logs show that those three web pages were the only ones
opened. They cannot show what was in the model's training data.

Section 9 was written twice. The first version followed, from memory, the
structure and names of Schindler's published code, whose licence was not
checked. It was discarded: the algorithm was described again in mathematical
terms, and another agent, told to read only that description and the crate's
interfaces, wrote `type3.rs` and its test encoder from it.
