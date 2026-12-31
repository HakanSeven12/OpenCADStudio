//! DEM files read into grids for Create Surface from DEM: ESRI ASCII
//! grids, GeoTIFF rasters and USGS DEM profiles.

use document::classes::aec::civil as c3d;
use document::types::Vector2;

/// The grid of the DEM file at `path`, by its extension, in the drawing's
/// units (`insunits`, the drawing's INSUNITS): a file whose lengths have a
/// known unit is scaled to them.
pub(super) fn read_dem(path: &str, insunits: i16) -> Result<c3d::GridSurface, String> {
    let ext = std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let drawing = metres_per_unit(insunits);
    match ext.as_str() {
        "tif" | "tiff" => read_geotiff(path, drawing),
        "dem" => read_usgs_dem(&std::fs::read(path).map_err(|e| e.to_string())?, drawing),
        "adf" => read_esri_binary_grid(std::path::Path::new(path).parent().ok_or("no folder")?, drawing),
        _ => read_esri_ascii_grid(&std::fs::read_to_string(path).map_err(|e| e.to_string())?),
    }
}

/// Metres in one drawing unit (INSUNITS), `None` for unitless and units
/// with no length conversion here.
fn metres_per_unit(insunits: i16) -> Option<f64> {
    Some(match insunits {
        1 => 0.0254,
        2 => 0.3048,
        4 => 0.001,
        5 => 0.01,
        6 => 1.0,
        21 => 1200.0 / 3937.0,
        _ => return None,
    })
}

/// The factor taking a file length in `from` metres per unit to the
/// drawing's units.
fn scale(from: Option<f64>, drawing: Option<f64>) -> f64 {
    match (from, drawing) {
        (Some(f), Some(d)) => f / d,
        _ => 1.0,
    }
}

/// Columns from the left, each upward, as grid columns: a column runs from
/// its first to its last value, holes between.
fn grid_columns(columns: impl Iterator<Item = (i32, Vec<Option<f64>>)>) -> Vec<c3d::GridColumn> {
    columns
        .map(|(first, nodes)| match (nodes.iter().position(Option::is_some), nodes.iter().rposition(Option::is_some)) {
            (Some(a), Some(b)) => c3d::GridColumn { first_row: first + a as i32, nodes: nodes[a..=b].to_vec() },
            _ => c3d::GridColumn { first_row: 0, nodes: Vec::new() },
        })
        .collect()
}

fn grid(origin: Vector2, spacing: Vector2, rows: usize, columns: Vec<c3d::GridColumn>) -> c3d::GridSurface {
    c3d::GridSurface {
        origin,
        spacing,
        orientation: 0.0,
        first_column: 0,
        first_row: 0,
        rows: rows as u32,
        columns,
        stored: [0.0; 3],
        build_options: c3d::ElevationLimits::default(),
    }
}

/// An ESRI ASCII grid (`ncols`, `nrows`, `xllcorner`/`xllcenter`,
/// `yllcorner`/`yllcenter`, `cellsize`, optional `nodata_value`, then the
/// rows from the top): origin the lower left cell's centre; no-data cells
/// are holes.
pub(super) fn read_esri_ascii_grid(text: &str) -> Result<c3d::GridSurface, String> {
    let mut words = text.split_whitespace().peekable();
    let mut head = std::collections::HashMap::new();
    while let Some(w) = words.peek() {
        if w.parse::<f64>().is_ok() {
            break;
        }
        let key = words.next().unwrap_or_default().to_ascii_lowercase();
        let value = words.next().and_then(|v| v.parse::<f64>().ok()).ok_or_else(|| format!("bad header value for {key}"))?;
        head.insert(key, value);
    }
    let get = |k: &str| head.get(k).copied();
    let (Some(cols), Some(rows), Some(size)) = (get("ncols"), get("nrows"), get("cellsize")) else { return Err("missing ncols, nrows or cellsize".into()) };
    let (cols, rows) = (cols as usize, rows as usize);
    if cols == 0 || rows == 0 || size.is_nan() || size <= 0.0 {
        return Err("empty grid".into());
    }
    let centre = |center: Option<f64>, corner: Option<f64>| center.or(corner.map(|c| c + size / 2.0));
    let (Some(x), Some(y)) = (centre(get("xllcenter"), get("xllcorner")), centre(get("yllcenter"), get("yllcorner"))) else { return Err("missing the lower left corner".into()) };
    let nodata = get("nodata_value").map(|v| f64::from(v as f32));
    // Measured: the elevations are kept as single precision numbers
    // (114.56 is stored as 114.55999755859375).
    let values: Vec<f64> = words.map(|v| v.parse::<f32>().map(f64::from).map_err(|_| format!("bad value {v}"))).collect::<Result<_, _>>()?;
    if cols.checked_mul(rows).is_none_or(|n| values.len() < n) {
        return Err(format!("{} values for {cols} x {rows} cells", values.len()));
    }
    let columns = grid_columns((0..cols).map(|c| (0, (0..rows).map(|r| Some(values[(rows - 1 - r) * cols + c]).filter(|v| Some(*v) != nodata)).collect())));
    Ok(grid(Vector2::new(x, y), Vector2::new(size, size), rows, columns))
}

/// A GeoTIFF of 16-bit integers or 32-bit floats: its pixel scale and tie
/// point place the raster; the lower left node is the raster's lower left
/// corner, each pixel a node one cell above its own row (measured: the top
/// left pixel at the tie point's x, one cell below its y). 8-bit, 32-bit
/// integer and 64-bit float rasters are refused (measured: no surface).
/// GDAL's no-data value makes holes (measured: the node is left out); a
/// NaN no-data value leaves the surface without nodes (measured on two
/// rasters).
fn read_geotiff(path: &str, drawing: Option<f64>) -> Result<c3d::GridSurface, String> {
    use tiff::decoder::{Decoder, DecodingResult};
    use tiff::tags::Tag;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut d = Decoder::new(std::io::BufReader::new(file)).map_err(|e| e.to_string())?;
    let (w, h) = d.dimensions().map_err(|e| e.to_string())?;
    let (w, h) = (w as usize, h as usize);
    let pixel = d.get_tag_f64_vec(Tag::ModelPixelScaleTag).map_err(|_| "no pixel scale".to_string())?;
    let tie = d.get_tag_f64_vec(Tag::ModelTiepointTag).map_err(|_| "no tie point".to_string())?;
    if pixel.len() < 2 || tie.len() < 6 || !(pixel[0] > 0.0 && pixel[1] > 0.0) {
        return Err("no placement".into());
    }
    let nodata = d.get_tag_ascii_string(Tag::GdalNodata).ok().and_then(|s| s.trim_matches(char::from(0)).trim().parse::<f64>().ok());
    let values: Vec<f64> = match d.read_image().map_err(|e| e.to_string())? {
        DecodingResult::I16(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::U16(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::F32(v) => v.into_iter().map(f64::from).collect(),
        _ => return Err("unsupported pixel type".into()),
    };
    if values.len() < w * h {
        return Err("short raster".into());
    }
    // A projected system's lengths go to the drawing's units (elevations
    // stay as stored; measured): its linear unit key, metres when it names
    // none (measured in a feet drawing); a geographic system's are not
    // lengths.
    let keys = d.get_tag_u16_vec(Tag::GeoKeyDirectoryTag).unwrap_or_default();
    let key = |id: u16| keys.chunks(4).skip(1).find(|k| k.len() == 4 && k[0] == id && k[1] == 0).map(|k| k[3]);
    let file = match key(3076) {
        Some(9001) => Some(1.0),
        Some(9002) => Some(0.3048),
        Some(9003) => Some(1200.0 / 3937.0),
        Some(_) => None,
        None => key(3072).map(|_| 1.0),
    };
    let k = scale(file, drawing);
    let (sx, sy) = (pixel[0] * k, pixel[1] * k);
    let left = (tie[3] - tie[0] * pixel[0]) * k;
    let top = (tie[4] + tie[1] * pixel[1]) * k;
    let none = nodata.is_some_and(f64::is_nan);
    let columns = grid_columns((0..w).map(|c| (0, (0..h).map(|r| Some(values[(h - 1 - r) * w + c]).filter(|v| !none && v.is_finite() && Some(*v) != nodata)).collect())));
    Ok(grid(Vector2::new(left, top - h as f64 * sy), Vector2::new(sx, sy), h, columns))
}

/// An ESRI binary grid (the coverage folder of the `.adf` picked): the
/// header's cell type, pixel size and tile layout, the bounds and the
/// tiles the index lists. Floating-point grids are read; integer grids
/// are refused (measured on two: no surface). Placement as a GeoTIFF's
/// (measured: the lower left node at the bounds' lower left corner); the
/// no-data value (-FLT_MAX) leaves holes. Lengths in the projection file's
/// units, none when it names none.
fn read_esri_binary_grid(dir: &std::path::Path, drawing: Option<f64>) -> Result<c3d::GridSurface, String> {
    let read = |name: &str| std::fs::read(dir.join(name)).map_err(|e| format!("{name}: {e}"));
    let be_i32 = |b: &[u8], at: usize| b.get(at..)?.first_chunk().map(|v| i32::from_be_bytes(*v));
    let be_f64 = |b: &[u8], at: usize| b.get(at..)?.first_chunk().map(|v| f64::from_be_bytes(*v));
    let hdr = read("hdr.adf")?;
    if be_i32(&hdr, 16) != Some(2) {
        return Err("integer grids are not read".into());
    }
    let (cx, cy) = (be_f64(&hdr, 256).ok_or("short header")?, be_f64(&hdr, 264).ok_or("short header")?);
    let (per_row, tile_w, tile_h) = (be_i32(&hdr, 288).ok_or("short header")?, be_i32(&hdr, 296).ok_or("short header")?, be_i32(&hdr, 304).ok_or("short header")?);
    let bnd = read("dblbnd.adf")?;
    let b: Vec<f64> = (0..4).map(|k| be_f64(&bnd, k * 8)).collect::<Option<_>>().ok_or("short bounds")?;
    if !(cx > 0.0 && cy > 0.0 && per_row > 0 && tile_w > 0 && tile_h > 0) {
        return Err("no placement".into());
    }
    let (w, h) = (((b[2] - b[0]) / cx).round() as usize, ((b[3] - b[1]) / cy).round() as usize);
    let (per_row, tile_w, tile_h) = (per_row as usize, tile_w as usize, tile_h as usize);
    let index = read("w001001x.adf")?;
    let data = read("w001001.adf")?;
    let mut values = vec![None; w * h];
    let (entries, _) = index.get(100..).unwrap_or_default().as_chunks::<8>();
    for (t, &[o0, o1, o2, o3, s0, s1, s2, s3]) in entries.iter().enumerate() {
        let offset = u32::from_be_bytes([o0, o1, o2, o3]) as usize * 2 + 2;
        let size = u32::from_be_bytes([s0, s1, s2, s3]) as usize * 2;
        let Some(tile) = data.get(offset..offset + size) else { continue };
        let (tr, tc) = (t / per_row, t % per_row);
        for (k, v) in tile.as_chunks::<4>().0.iter().enumerate() {
            let (r, c) = (tr * tile_h + k / tile_w, tc * tile_w + k % tile_w);
            let v = f32::from_be_bytes(*v);
            if r < h && c < w && v > -f32::MAX && v.is_finite() {
                values[r * w + c] = Some(f64::from(v));
            }
        }
    }
    let prj = std::fs::read_to_string(dir.join("prj.adf")).unwrap_or_default();
    let unit = prj.lines().find_map(|l| l.strip_prefix("Units")).map(|u| u.trim().to_ascii_uppercase());
    let file = match unit.as_deref() {
        Some("METERS") => Some(1.0),
        Some("FEET") => Some(0.3048),
        _ => None,
    };
    let k = scale(file, drawing);
    let columns = grid_columns((0..w).map(|c| (0, (0..h).map(|r| values[(h - 1 - r) * w + c]).collect())));
    Ok(grid(Vector2::new(b[0] * k, b[1] * k), Vector2::new(cx * k, cy * k), h, columns))
}

/// A USGS DEM: the A record's x, y and z resolution (bytes 817–852), then
/// one B record per profile (row, column, count, 1, x, y, datum, minimum,
/// maximum, the elevations). Numbers are read as fields that end where the
/// next sign starts, as fixed width files run them together. Measured: the
/// profiles are the grid's columns in file order from the first profile's
/// x, each node half a cell left of and below its point, its elevation the
/// datum plus the value times the z resolution (void values such as
/// -32000 stay elevations).
fn read_usgs_dem(bytes: &[u8], drawing: Option<f64>) -> Result<c3d::GridSurface, String> {
    if bytes.len() < 1024 {
        return Err("no A record".into());
    }
    // One char per byte (non-ASCII as blanks), so the A record's byte
    // offsets index the text.
    let text: String = bytes.iter().map(|b| if b.is_ascii() { char::from(*b) } else { ' ' }).collect();
    let real = |s: &str| s.trim().replace(['D', 'd'], "E").parse::<f64>().map_err(|_| format!("bad number {s}"));
    // Ground and elevation units (bytes 529–540: 0 radians, 1 feet,
    // 2 metres, 3 arc-seconds) go to the drawing's units (measured: arc
    // seconds stay, metres become feet in a feet drawing).
    let unit = |s: &str| match s.trim().parse::<i32>() {
        Ok(1) => Some(0.3048),
        Ok(2) => Some(1.0),
        _ => None,
    };
    let (kxy, kz) = (scale(unit(&text[528..534]), drawing), scale(unit(&text[534..540]), drawing));
    let res = [real(&text[816..828])? * kxy, real(&text[828..840])? * kxy, real(&text[840..852])?];
    if !(res[0] > 0.0 && res[1] > 0.0) {
        return Err("no resolution".into());
    }
    let numbers = fields(&text[1024..]);
    let mut at = 0;
    let mut profiles: Vec<(f64, f64, Vec<f64>)> = Vec::new();
    while at + 9 <= numbers.len() {
        let head: Vec<f64> = numbers[at..at + 9].iter().map(|s| real(s)).collect::<Result<_, _>>()?;
        let count = head[2] as usize;
        at += 9;
        let values: Vec<f64> = numbers.get(at..at + count).ok_or("short profile")?.iter().map(|s| real(s).map(|v| (head[6] + v * res[2]) * kz)).collect::<Result<_, _>>()?;
        at += count;
        profiles.push((head[4] * kxy, head[5] * kxy, values));
    }
    let Some(x1) = profiles.first().map(|p| p.0) else { return Err("no profiles".into()) };
    let y0 = profiles.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let first = |y: f64| ((y - y0) / res[1]).round() as i32;
    let rows = profiles.iter().map(|p| first(p.1) as usize + p.2.len()).max().unwrap_or(0);
    let columns = grid_columns(profiles.iter().map(|p| (first(p.1), p.2.iter().map(|v| Some(*v)).collect())));
    Ok(grid(Vector2::new(x1 - res[0] / 2.0, y0 - res[1] / 2.0), Vector2::new(res[0], res[1]), rows, columns))
}

/// Numbers in a fixed width text: runs of digits, points and exponents,
/// a sign starting a new one.
fn fields(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if !(b[i].is_ascii_digit() || matches!(b[i], b'+' | b'-' | b'.')) {
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        while i < b.len() {
            let c = b[i];
            let exp_sign = matches!(c, b'+' | b'-') && matches!(b[i - 1], b'D' | b'd' | b'E' | b'e');
            if c.is_ascii_digit() || c == b'.' || exp_sign || (matches!(c, b'D' | b'd' | b'E' | b'e') && b.get(i + 1).is_some_and(|n| n.is_ascii_digit() || matches!(n, b'+' | b'-'))) {
                i += 1;
            } else {
                break;
            }
        }
        out.push(&text[start..i]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_width_fields_split_on_signs() {
        assert_eq!(fields("    94-32000  0.72D+05 1.0E-2"), vec!["94", "-32000", "0.72D+05", "1.0E-2"]);
    }
}
