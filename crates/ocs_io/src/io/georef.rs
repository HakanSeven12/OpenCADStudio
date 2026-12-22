//! Georeference of a raster file, from GeoTIFF model tags (in a TIFF, or in
//! the GeoJP2 box of a JP2) or a world file beside it (`.tfw`, `.jgw`, `.j2w`,
//! `.pgw`, `.tifw`, `.wld` …), or from the region decoder that reads the file
//! (an ECW carries its own). All reduce to the
//! world-file affine `X = a·col + b·row + c`, `Y = d·col + e·row + f`, where
//! `(col, row)` is a pixel centre counted from the upper-left pixel.

use glam::DVec3;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// World-file terms in file order: `[a, d, b, e, c, f]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Georef(pub [f64; 6]);

impl Georef {
    /// Lower-left image corner and the per-pixel u (right) and v (up)
    /// vectors, as a raster image entity stores them.
    pub fn placement(&self, height_px: u32) -> (DVec3, DVec3, DVec3) {
        let [a, d, b, e, c, f] = self.0;
        let row = height_px as f64 - 0.5;
        let corner = DVec3::new(c - 0.5 * a + row * b, f - 0.5 * d + row * e, 0.0);
        (corner, DVec3::new(a, d, 0.0), DVec3::new(-b, -e, 0.0))
    }

    fn valid(self) -> Option<Self> {
        let [a, d, b, e, ..] = self.0;
        // The determinant can overflow to infinity with finite terms.
        let det = a * e - b * d;
        (self.0.iter().all(|v| v.is_finite()) && det.is_finite() && det != 0.0).then_some(self)
    }
}

/// The georeference stored in the image itself, else in its world file.
pub fn find(image: &str) -> Option<Georef> {
    let path = Path::new(image);
    embedded(path)
        .ok()
        .flatten()
        .and_then(Georef::valid)
        .or_else(|| from_decoder(image))
        .or_else(|| world_file(path))
}

/// The placement the region decoder of `image` read in it. A geotransform
/// maps pixel corners; a world file, pixel centres.
fn from_decoder(image: &str) -> Option<Georef> {
    let (_, info) = crate::media::region_decoder::region_decoder(image)?;
    let [x, a, b, y, d, e] = info.georef?.transform;
    Georef([a, d, b, e, x + (a + b) / 2.0, y + (d + e) / 2.0]).valid()
}

/// Georeference carried inside the image file: a GeoTIFF, or a GeoJP2.
fn embedded(path: &Path) -> std::io::Result<Option<Georef>> {
    let mut r = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut head = [0u8; 12];
    r.read_exact(&mut head)?;
    r.seek(SeekFrom::Start(0))?;
    if head == JP2_SIGNATURE {
        geojp2(r)
    } else {
        geotiff(r)
    }
}

/// The signature box that opens every JP2 file.
const JP2_SIGNATURE: [u8; 12] = *b"\0\0\0\x0cjP  \r\n\x87\n";
/// UUID of the top-level `uuid` box that holds a GeoJP2's GeoTIFF.
const GEOJP2_UUID: [u8; 16] = [
    0xb1, 0x4b, 0xf8, 0xbd, 0x08, 0x3d, 0x4b, 0x43, 0xa5, 0xae, 0x8c, 0xd7, 0xd5, 0xa6, 0xce, 0x03,
];
/// The embedded GeoTIFF is a 1×1 stub of a few hundred bytes.
const MAX_GEOJP2_BYTES: u64 = 1024 * 1024;

/// Walk the top-level JP2 boxes for the GeoJP2 one and read the GeoTIFF in
/// it. Box payloads are seeked over, so the codestream is never read.
fn geojp2<R: Read + Seek>(mut r: R) -> std::io::Result<Option<Georef>> {
    let end = r.seek(SeekFrom::End(0))?;
    let mut at = 0u64;
    while end - at >= 8 {
        r.seek(SeekFrom::Start(at))?;
        let mut header = [0u8; 8];
        r.read_exact(&mut header)?;
        let [l0, l1, l2, l3, kind @ ..] = header;
        let (len, header_len) = match u32::from_be_bytes([l0, l1, l2, l3]) {
            // Runs to the end of the file.
            0 => (end - at, 8),
            // A 64-bit length follows the type.
            1 => {
                let mut long = [0u8; 8];
                r.read_exact(&mut long)?;
                (u64::from_be_bytes(long), 16)
            }
            short => (u64::from(short), 8),
        };
        if len < header_len || len > end - at {
            break;
        }
        let payload = len - header_len;
        if &kind == b"uuid" && (16..=MAX_GEOJP2_BYTES).contains(&payload) {
            let mut uuid = [0u8; 16];
            r.read_exact(&mut uuid)?;
            if uuid == GEOJP2_UUID {
                let mut tiff = vec![0u8; (payload - 16) as usize];
                r.read_exact(&mut tiff)?;
                return geotiff(std::io::Cursor::new(tiff));
            }
        }
        at += len;
    }
    Ok(None)
}

fn world_file(image: &Path) -> Option<Georef> {
    let ext = image.extension()?.to_str()?.to_ascii_lowercase();
    let short = format!("{}{}w", ext.chars().next()?, ext.chars().last()?);
    for name in [short, format!("{ext}w"), "wld".to_string()] {
        for name in [name.clone(), name.to_ascii_uppercase()] {
            let Ok(text) = std::fs::read_to_string(image.with_extension(&name)) else {
                continue;
            };
            // A world file that does not parse or is degenerate does not
            // hide the next candidate (for example a stray `.jgw` beside a
            // good `.wld`).
            let terms: Result<Vec<f64>, _> =
                text.split_whitespace().take(6).map(str::parse).collect();
            if let Some(georef) = terms
                .ok()
                .and_then(|terms| <[f64; 6]>::try_from(terms).ok())
                .and_then(|terms| Georef(terms).valid())
            {
                return Some(georef);
            }
        }
    }
    None
}

const MODEL_PIXEL_SCALE: u16 = 33550;
const MODEL_TIEPOINT: u16 = 33922;
const MODEL_TRANSFORMATION: u16 = 34264;
const GEO_KEY_DIRECTORY: u16 = 34735;
const TYPE_SHORT: u16 = 3;
const TYPE_DOUBLE: u16 = 12;
/// GeoKey GTRasterType, and its value for "a raster point is a pixel centre".
const RASTER_TYPE_KEY: u16 = 1025;
const PIXEL_IS_POINT: u16 = 2;

struct TiffReader<R> {
    r: R,
    little_endian: bool,
    big_tiff: bool,
}

impl<R: Read + Seek> TiffReader<R> {
    fn bytes<const N: usize>(&mut self) -> std::io::Result<[u8; N]> {
        let mut b = [0u8; N];
        self.r.read_exact(&mut b)?;
        if !self.little_endian {
            b.reverse();
        }
        Ok(b)
    }
    fn u16(&mut self) -> std::io::Result<u16> {
        Ok(u16::from_le_bytes(self.bytes()?))
    }
    fn u32(&mut self) -> std::io::Result<u32> {
        Ok(u32::from_le_bytes(self.bytes()?))
    }
    fn u64(&mut self) -> std::io::Result<u64> {
        Ok(u64::from_le_bytes(self.bytes()?))
    }
    /// An offset or count whose width depends on classic vs BigTIFF.
    fn word(&mut self) -> std::io::Result<u64> {
        if self.big_tiff {
            self.u64()
        } else {
            self.u32().map(u64::from)
        }
    }
}

/// GeoTIFF model tags of the first image directory: a ModelTransformation,
/// or a ModelPixelScale with its first ModelTiepoint. `Ok(None)` for a file
/// that is not a TIFF or carries neither.
/// Raster coordinates count pixel corners (PixelIsArea, the default) unless
/// the GTRasterType key says PixelIsPoint.
fn geotiff<R: Read + Seek>(mut r: R) -> std::io::Result<Option<Georef>> {
    let mut order = [0u8; 2];
    r.read_exact(&mut order)?;
    let little_endian = match &order {
        b"II" => true,
        b"MM" => false,
        _ => return Ok(None),
    };
    let mut t = TiffReader {
        r,
        little_endian,
        big_tiff: false,
    };
    match t.u16()? {
        42 => {}
        43 => {
            t.big_tiff = true;
            t.u32()?; // offset size (8) and a reserved zero
        }
        _ => return Ok(None),
    }
    let ifd = t.word()?;
    t.r.seek(SeekFrom::Start(ifd))?;
    let count = if t.big_tiff {
        t.u64()?
    } else {
        t.u16()? as u64
    };
    let inline = if t.big_tiff { 8 } else { 4 };
    // (tag, value count, position of the value field)
    let mut wanted = Vec::new();
    // (SHORT count, position of the value field)
    let mut geo_keys = None;
    for _ in 0..count.min(4096) {
        let tag = t.u16()?;
        let kind = t.u16()?;
        let n = t.word()?;
        let at = t.r.stream_position()?;
        if kind == TYPE_DOUBLE
            && matches!(
                tag,
                MODEL_PIXEL_SCALE | MODEL_TIEPOINT | MODEL_TRANSFORMATION
            )
        {
            wanted.push((tag, n, at));
        }
        if kind == TYPE_SHORT && tag == GEO_KEY_DIRECTORY {
            geo_keys = Some((n, at));
        }
        t.r.seek(SeekFrom::Start(at + inline))?;
    }
    // From a raster coordinate to the first pixel's centre.
    let mut to_centre = 0.5;
    if let Some((n, at)) = geo_keys {
        t.r.seek(SeekFrom::Start(at))?;
        if n.saturating_mul(2) > inline {
            let offset = t.word()?;
            t.r.seek(SeekFrom::Start(offset))?;
        }
        // A four-SHORT header, then (key, location, count, value) entries.
        for entry in 0..(n / 4).min(256) {
            let key = [t.u16()?, t.u16()?, t.u16()?, t.u16()?];
            if entry > 0 && key == [RASTER_TYPE_KEY, 0, 1, PIXEL_IS_POINT] {
                to_centre = 0.0;
            }
        }
    }
    let mut values = |tag: u16| -> std::io::Result<Vec<f64>> {
        let Some(&(_, n, at)) = wanted.iter().find(|w| w.0 == tag) else {
            return Ok(Vec::new());
        };
        t.r.seek(SeekFrom::Start(at))?;
        if n * 8 > inline {
            let offset = t.word()?;
            t.r.seek(SeekFrom::Start(offset))?;
        }
        (0..n.min(16))
            .map(|_| t.u64().map(f64::from_bits))
            .collect()
    };
    let m = values(MODEL_TRANSFORMATION)?;
    if m.len() >= 8 {
        let c = m[3] + to_centre * (m[0] + m[1]);
        let f = m[7] + to_centre * (m[4] + m[5]);
        return Ok(Some(Georef([m[0], m[4], m[1], m[5], c, f])));
    }
    let scale = values(MODEL_PIXEL_SCALE)?;
    let tie = values(MODEL_TIEPOINT)?;
    if scale.len() < 2 || tie.len() < 6 {
        return Ok(None);
    }
    let (sx, sy) = (scale[0], scale[1]);
    let (i, j, x, y) = (tie[0], tie[1], tie[3], tie[4]);
    let c = x + (to_centre - i) * sx;
    let f = y - (to_centre - j) * sy;
    Ok(Some(Georef([sx, 0.0, 0.0, -sy, c, f])))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A broken or degenerate world file falls through to the next one, and
    /// a determinant that overflows is rejected.
    #[test]
    fn broken_world_file_falls_through_to_wld() {
        let dir = std::env::temp_dir().join(format!("ocs_georef_fall_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let jpg = dir.join("site.jpg");
        let jpg = jpg.to_str().unwrap();
        std::fs::write(dir.join("site.wld"), "2\n0\n0\n-2\n500001\n4000099\n").unwrap();

        std::fs::write(dir.join("site.jgw"), "not a world file\n").unwrap();
        let (corner, _, _) = find(jpg).expect("falls through to .wld").placement(50);
        assert_eq!(corner, DVec3::new(500000.0, 4000000.0, 0.0));

        // Finite terms whose determinant is infinite.
        std::fs::write(dir.join("site.jgw"), "1e200\n0\n0\n-1e200\n0\n0\n").unwrap();
        let (corner, _, _) = find(jpg).expect("falls through to .wld").placement(50);
        assert_eq!(corner, DVec3::new(500000.0, 4000000.0, 0.0));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A world file and the equivalent GeoTIFF tags place the image alike.
    #[test]
    fn world_file_and_geotiff_tags_agree() {
        let dir = std::env::temp_dir().join(format!("ocs_georef_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // 2 m pixels, upper-left pixel centre at (500001, 4000099).
        let jpg = dir.join("site.jpg");
        std::fs::write(dir.join("site.jgw"), "2\n0\n0\n-2\n500001\n4000099\n").unwrap();
        let from_wld = find(jpg.to_str().unwrap()).expect("world file");

        // Big-endian TIFF, one IFD: pixel scale (2,2,0) and tiepoint
        // raster (0,0) → model (500000, 4000100).
        let mut tif: Vec<u8> = b"MM\0\x2a\0\0\0\x08".to_vec();
        tif.extend(2u16.to_be_bytes());
        let scale_at = 8 + 2 + 2 * 12 + 4;
        let tie_at = scale_at + 3 * 8;
        for (tag, n, at) in [
            (MODEL_PIXEL_SCALE, 3u32, scale_at),
            (MODEL_TIEPOINT, 6, tie_at),
        ] {
            tif.extend(tag.to_be_bytes());
            tif.extend(TYPE_DOUBLE.to_be_bytes());
            tif.extend(n.to_be_bytes());
            tif.extend((at as u32).to_be_bytes());
        }
        tif.extend(0u32.to_be_bytes());
        for v in [2.0f64, 2.0, 0.0, 0.0, 0.0, 0.0, 500000.0, 4000100.0, 0.0] {
            tif.extend(v.to_bits().to_be_bytes());
        }
        let tif_path = dir.join("site.tif");
        std::fs::write(&tif_path, tif).unwrap();
        let from_tags = find(tif_path.to_str().unwrap()).expect("geotiff tags");
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(from_wld, from_tags);
        // 50 px tall: lower-left corner 100 m below the upper edge.
        let (corner, u, v) = from_wld.placement(50);
        assert_eq!(corner, DVec3::new(500000.0, 4000000.0, 0.0));
        assert_eq!(
            (u, v),
            (DVec3::new(2.0, 0.0, 0.0), DVec3::new(0.0, 2.0, 0.0))
        );
    }

    /// Little-endian GeoTIFF stub: 2 m pixels, raster (0,0) at
    /// (500000, 4000100), with the given GTRasterType.
    fn geotiff_stub(raster_type: u16) -> Vec<u8> {
        let mut tif: Vec<u8> = b"II\x2a\0\x08\0\0\0".to_vec();
        tif.extend(3u16.to_le_bytes());
        let scale_at = 8 + 2 + 3 * 12 + 4;
        let tie_at = scale_at + 3 * 8;
        let keys_at = tie_at + 6 * 8;
        for (tag, kind, n, at) in [
            (MODEL_PIXEL_SCALE, TYPE_DOUBLE, 3u32, scale_at),
            (MODEL_TIEPOINT, TYPE_DOUBLE, 6, tie_at),
            (GEO_KEY_DIRECTORY, TYPE_SHORT, 8, keys_at),
        ] {
            tif.extend(tag.to_le_bytes());
            tif.extend(kind.to_le_bytes());
            tif.extend(n.to_le_bytes());
            tif.extend((at as u32).to_le_bytes());
        }
        tif.extend(0u32.to_le_bytes());
        for v in [2.0f64, 2.0, 0.0, 0.0, 0.0, 0.0, 500000.0, 4000100.0, 0.0] {
            tif.extend(v.to_le_bytes());
        }
        for v in [1u16, 1, 0, 1, RASTER_TYPE_KEY, 0, 1, raster_type] {
            tif.extend(v.to_le_bytes());
        }
        tif
    }

    /// A JP2 reduced to the boxes the georeference reader walks.
    fn jp2_stub(tiff: &[u8]) -> Vec<u8> {
        let mut jp2 = JP2_SIGNATURE.to_vec();
        jp2.extend((24 + tiff.len() as u32).to_be_bytes());
        jp2.extend(b"uuid");
        jp2.extend(GEOJP2_UUID);
        jp2.extend(tiff);
        // A last box of "runs to the end" length.
        jp2.extend(b"\0\0\0\0jp2c");
        jp2
    }

    #[test]
    fn geojp2_is_read_and_beats_the_world_file() {
        let dir = std::env::temp_dir().join(format!("ocs_geojp2_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let jp2 = dir.join("site.jp2");
        let path = jp2.to_str().unwrap();
        std::fs::write(dir.join("site.j2w"), "9\n0\n0\n-9\n1\n2\n").unwrap();

        // PixelIsArea: the first pixel's centre is half a pixel in.
        std::fs::write(&jp2, jp2_stub(&geotiff_stub(1))).unwrap();
        let area = find(path);
        // PixelIsPoint: the tiepoint is that centre.
        std::fs::write(&jp2, jp2_stub(&geotiff_stub(PIXEL_IS_POINT))).unwrap();
        let point = find(path);
        // No GeoJP2 box, or a truncated one: the world file answers.
        std::fs::write(&jp2, JP2_SIGNATURE).unwrap();
        let plain = find(path);
        std::fs::write(&jp2, &jp2_stub(&geotiff_stub(1))[..60]).unwrap();
        let truncated = find(path);
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(area, Some(Georef([2.0, 0.0, 0.0, -2.0, 500001.0, 4000099.0])));
        assert_eq!(point, Some(Georef([2.0, 0.0, 0.0, -2.0, 500000.0, 4000100.0])));
        let world = Some(Georef([9.0, 0.0, 0.0, -9.0, 1.0, 2.0]));
        assert_eq!((plain, truncated), (world, world));
    }
    /// A real LINZ GeoJP2 (NZTM, 0.3 m pixels, PixelIsArea): the corner
    /// tiepoint 1686450.6 / 6101304.6 gives the first pixel's centre, which
    /// is the `gml:origin` the same file carries.
    #[test]
    fn real_geojp2_is_placed_from_its_box() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/raster/");
        let jp2 = find(&format!("{dir}northland-03m-aerial.jp2")).expect("GeoJP2");
        let want = [0.3, 0.0, 0.0, -0.3, 1686450.75, 6101304.45];
        for (got, want) in jp2.0.iter().zip(want) {
            assert!((got - want).abs() < 1e-6, "{:?}", jp2.0);
        }
    }

    #[test]
    fn an_ecw_is_placed_by_its_own_corner_else_by_a_world_file() {
        use ocs_ecw::sample::Sample;
        let dir = std::env::temp_dir().join(format!("ocs_ecw_georef_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let place = |name: &str, georef| {
            let image = dir.join(name);
            let sample = Sample {
                georef,
                ..Sample::default()
            };
            std::fs::write(&image, sample.quarters(&[[0; 4]])).unwrap();
            // A world file beside each: pixel centre (10, 20), 2 units.
            std::fs::write(image.with_extension("wld"), "2\n0\n0\n-2\n10\n20\n").unwrap();
            find(image.to_str().unwrap()).expect("placed").placement(192)
        };
        // Upper-left corner (1000, 2000), 192 rows of 0.5 down.
        let (corner, u, v) = place("own.ecw", Some([1000.0, 0.25, 2000.0, -0.5]));
        assert_eq!((corner.x, corner.y), (1000.0, 1904.0));
        assert_eq!((u.x, v.y), (0.25, 0.5));
        let (corner, u, _) = place("plain.ecw", None);
        assert_eq!((corner.x, corner.y, u.x), (9.0, 21.0 - 384.0, 2.0));
        crate::media::region_decoder::forget_all();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
