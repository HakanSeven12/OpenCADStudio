//! Pure comparison of two cached captures: decoded PNG pixels in,
//! changed-region bounding boxes (and optionally a diff PNG) out. Nothing
//! here touches a session, so it stays trivially unit-testable.
//!
//! Decoded images are cached by content hash: threshold sweeps and
//! repeated comparisons of the same pair would otherwise re-decode both
//! PNGs on every call. The cache is bounded oldest-first by entry count
//! and by decoded bytes (16 full-size captures are ~1 GiB of pixels);
//! a hash is a content hash, so a hit is the same picture by construction.

use crate::resources::CachedSnapshot;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

/// How many decoded captures the cache holds.
const MAX_DECODED_CACHE: usize = 16;

/// Decoded-byte budget for the cache (256 MiB of RGBA pixels). The
/// count cap alone would retain 16 × 4096×4096 captures ≈ 1 GiB even
/// when the source PNGs are small.
const MAX_DECODED_BYTES: u64 = 256 * 1024 * 1024;

/// (eviction order, hash → (image, decoded bytes), total decoded bytes)
type DecodedCache = (VecDeque<String>, HashMap<String, (Arc<image::RgbaImage>, u64)>, u64);

fn decoded_cache() -> &'static Mutex<DecodedCache> {
    static CACHE: OnceLock<Mutex<DecodedCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new((VecDeque::new(), HashMap::new(), 0)))
}

/// Evict oldest-first until both the entry count and the byte total fit.
fn evict_decoded(cache: &mut DecodedCache, max_entries: usize, max_bytes: u64) {
    let (order, entries, total) = cache;
    while entries.len() > max_entries || *total > max_bytes {
        let Some(oldest) = order.pop_front() else {
            break;
        };
        if let Some((_, bytes)) = entries.remove(&oldest) {
            *total = total.saturating_sub(bytes);
        }
    }
}

pub(crate) fn decode_cached_rgba(snap: &CachedSnapshot) -> Result<Arc<image::RgbaImage>, String> {
    if !snap.hash.is_empty() {
        let cache = decoded_cache().lock().unwrap();
        if let Some((image, _)) = cache.1.get(&snap.hash) {
            return Ok(Arc::clone(image));
        }
    }
    let bytes = BASE64
        .decode(snap.data_base64.as_bytes())
        .map_err(|e| format!("Failed to decode cached capture '{}': {e}", snap.hash))?;
    let dyn_img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .or_else(|_| image::load_from_memory(&bytes))
        .map_err(|e| format!("Failed to parse PNG for capture '{}': {e}", snap.hash))?;
    let decoded_bytes = u64::from(dyn_img.width()) * u64::from(dyn_img.height()) * 4;
    let image = Arc::new(dyn_img.to_rgba8());
    if !snap.hash.is_empty() {
        let mut cache = decoded_cache().lock().unwrap();
        cache.0.push_back(snap.hash.clone());
        cache.1.insert(snap.hash.clone(), (Arc::clone(&image), decoded_bytes));
        cache.2 += decoded_bytes;
        evict_decoded(&mut cache, MAX_DECODED_CACHE, MAX_DECODED_BYTES);
    }
    Ok(image)
}

pub(crate) struct CompareCapturesOptions {
    pub(crate) threshold: u8,
    pub(crate) merge_distance: u32,
    pub(crate) max_regions: usize,
    pub(crate) include_diff_image: bool,
}

type DiffOverlayPng = (String, Vec<u8>);

pub(crate) fn compare_cached_captures(
    snap_a: &CachedSnapshot,
    snap_b: &CachedSnapshot,
    opts: CompareCapturesOptions,
) -> Result<(Value, Option<DiffOverlayPng>), String> {
    let CompareCapturesOptions {
        threshold,
        merge_distance,
        max_regions,
        include_diff_image,
    } = opts;
    let img_a = decode_cached_rgba(snap_a)?;
    let (w_a, h_a) = img_a.dimensions();

    if snap_a.hash == snap_b.hash {
        let total = u64::from(w_a) * u64::from(h_a);
        return Ok((
            json!({
                "ok": true,
                "status": "completed",
                "hash_a": snap_a.hash,
                "hash_b": snap_b.hash,
                "identical": true,
                "dimension_mismatch": false,
                "width": w_a,
                "height": h_a,
                "total_pixels": total,
                "changed_pixels": 0,
                "changed_ratio": 0.0,
                "changed_bounds": Value::Null,
                "changed_regions": []
            }),
            None,
        ));
    }

    let img_b = decode_cached_rgba(snap_b)?;
    let (w_b, h_b) = img_b.dimensions();
    if (w_a, h_a) != (w_b, h_b) {
        return Ok((
            json!({
                "ok": true,
                "status": "completed",
                "hash_a": snap_a.hash,
                "hash_b": snap_b.hash,
                "identical": false,
                "dimension_mismatch": true,
                "width_a": w_a,
                "height_a": h_a,
                "width_b": w_b,
                "height_b": h_b,
                "changed_pixels": 0,
                "changed_ratio": 1.0,
                "changed_bounds": Value::Null,
                "changed_regions": []
            }),
            None,
        ));
    }

    let cell = merge_distance.max(1);
    let cols = w_a.div_ceil(cell) as usize;
    let rows = h_a.div_ceil(cell) as usize;
    #[derive(Clone, Copy)]
    struct CellStats {
        min_x: u32,
        min_y: u32,
        max_x: u32,
        max_y: u32,
        count: u64,
    }
    let mut grid: Vec<Option<CellStats>> = vec![None; cols * rows];

    let raw_a = img_a.as_raw();
    let raw_b = img_b.as_raw();
    let mut changed_pixels: u64 = 0;
    let mut g_min_x = u32::MAX;
    let mut g_min_y = u32::MAX;
    let mut g_max_x = 0u32;
    let mut g_max_y = 0u32;

    for y in 0..h_a {
        let row_base = (y as usize) * (w_a as usize) * 4;
        let cy = (y / cell) as usize;
        for x in 0..w_a {
            let idx = row_base + (x as usize) * 4;
            let dr = raw_a[idx].abs_diff(raw_b[idx]);
            let dg = raw_a[idx + 1].abs_diff(raw_b[idx + 1]);
            let db = raw_a[idx + 2].abs_diff(raw_b[idx + 2]);
            let da = raw_a[idx + 3].abs_diff(raw_b[idx + 3]);
            if dr > threshold || dg > threshold || db > threshold || da > threshold {
                changed_pixels += 1;
                g_min_x = g_min_x.min(x);
                g_min_y = g_min_y.min(y);
                g_max_x = g_max_x.max(x);
                g_max_y = g_max_y.max(y);
                let cx = (x / cell) as usize;
                let cell_idx = cy * cols + cx;
                match &mut grid[cell_idx] {
                    Some(st) => {
                        st.min_x = st.min_x.min(x);
                        st.min_y = st.min_y.min(y);
                        st.max_x = st.max_x.max(x);
                        st.max_y = st.max_y.max(y);
                        st.count += 1;
                    }
                    None => {
                        grid[cell_idx] = Some(CellStats {
                            min_x: x,
                            min_y: y,
                            max_x: x,
                            max_y: y,
                            count: 1,
                        });
                    }
                }
            }
        }
    }

    let total_pixels = u64::from(w_a) * u64::from(h_a);
    let changed_ratio = if total_pixels > 0 {
        (changed_pixels as f64) / (total_pixels as f64)
    } else {
        0.0
    };

    if changed_pixels == 0 {
        return Ok((
            json!({
                "ok": true,
                "status": "completed",
                "hash_a": snap_a.hash,
                "hash_b": snap_b.hash,
                "identical": true,
                "dimension_mismatch": false,
                "width": w_a,
                "height": h_a,
                "total_pixels": total_pixels,
                "changed_pixels": 0,
                "changed_ratio": 0.0,
                "changed_bounds": Value::Null,
                "changed_regions": []
            }),
            None,
        ));
    }

    // 8-connected components over occupied cells
    let mut visited = vec![false; cols * rows];
    let mut regions: Vec<(u64, u32, u32, u32, u32)> = Vec::new();
    let mut queue: VecDeque<(usize, usize)> = VecDeque::new();
    for cy in 0..rows {
        for cx in 0..cols {
            let start = cy * cols + cx;
            if visited[start] || grid[start].is_none() {
                continue;
            }
            visited[start] = true;
            queue.push_back((cx, cy));
            let mut r_min_x = u32::MAX;
            let mut r_min_y = u32::MAX;
            let mut r_max_x = 0u32;
            let mut r_max_y = 0u32;
            let mut r_count = 0u64;
            while let Some((ux, uy)) = queue.pop_front() {
                if let Some(st) = grid[uy * cols + ux] {
                    r_min_x = r_min_x.min(st.min_x);
                    r_min_y = r_min_y.min(st.min_y);
                    r_max_x = r_max_x.max(st.max_x);
                    r_max_y = r_max_y.max(st.max_y);
                    r_count += st.count;
                }
                for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = ux as isize + dx;
                        let ny = uy as isize + dy;
                        if nx >= 0 && ny >= 0 && (nx as usize) < cols && (ny as usize) < rows {
                            let nidx = (ny as usize) * cols + (nx as usize);
                            if !visited[nidx] && grid[nidx].is_some() {
                                visited[nidx] = true;
                                queue.push_back((nx as usize, ny as usize));
                            }
                        }
                    }
                }
            }
            regions.push((r_count, r_min_x, r_min_y, r_max_x, r_max_y));
        }
    }
    regions.sort_by_key(|region| std::cmp::Reverse(region.0));
    let total_regions = regions.len();
    let changed_regions: Vec<Value> = regions
        .into_iter()
        .take(max_regions)
        .map(|(count, min_x, min_y, max_x, max_y)| {
            json!({
                "x": min_x,
                "y": min_y,
                "width": max_x - min_x + 1,
                "height": max_y - min_y + 1,
                "changed_pixels": count
            })
        })
        .collect();

    let diff_png = if include_diff_image {
        let mut out = image::RgbaImage::new(w_a, h_a);
        let out_raw = out.as_mut();
        for y in 0..h_a {
            let row_base = (y as usize) * (w_a as usize) * 4;
            for x in 0..w_a {
                let idx = row_base + (x as usize) * 4;
                let dr = raw_a[idx].abs_diff(raw_b[idx]);
                let dg = raw_a[idx + 1].abs_diff(raw_b[idx + 1]);
                let db = raw_a[idx + 2].abs_diff(raw_b[idx + 2]);
                let da = raw_a[idx + 3].abs_diff(raw_b[idx + 3]);
                if dr > threshold || dg > threshold || db > threshold || da > threshold {
                    out_raw[idx] = 255;
                    out_raw[idx + 1] = 0;
                    out_raw[idx + 2] = 200;
                    out_raw[idx + 3] = 255;
                } else {
                    let luma = (u16::from(raw_a[idx]) * 77
                        + u16::from(raw_a[idx + 1]) * 150
                        + u16::from(raw_a[idx + 2]) * 29)
                        >> 8;
                    // Dimmed grayscale context so magenta changes pop clearly
                    let dimmed = ((luma * 35 + 128 * 65) / 100) as u8;
                    out_raw[idx] = dimmed;
                    out_raw[idx + 1] = dimmed;
                    out_raw[idx + 2] = dimmed;
                    out_raw[idx + 3] = 255;
                }
            }
        }
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgba8(out)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .map_err(|e| format!("Failed to encode diff PNG: {e}"))?;
        let mut hasher = Sha256::new();
        hasher.update(&buf);
        let diff_hash = ocs_io::io::recovery::hex_digest(hasher.finalize());
        Some((diff_hash, buf))
    } else {
        None
    };

    Ok((
        json!({
            "ok": true,
            "status": "completed",
            "hash_a": snap_a.hash,
            "hash_b": snap_b.hash,
            "identical": false,
            "dimension_mismatch": false,
            "width": w_a,
            "height": h_a,
            "total_pixels": total_pixels,
            "changed_pixels": changed_pixels,
            "changed_ratio": changed_ratio,
            "changed_bounds": {
                "x": g_min_x,
                "y": g_min_y,
                "width": g_max_x - g_min_x + 1,
                "height": g_max_y - g_min_y + 1
            },
            "total_regions": total_regions,
            "changed_regions": changed_regions
        }),
        diff_png,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::ResourceStore;

    fn entry(bytes: u64) -> (Arc<image::RgbaImage>, u64) {
        (Arc::new(image::RgbaImage::new(1, 1)), bytes)
    }

    #[test]
    fn eviction_respects_the_byte_budget_oldest_first() {
        let mut cache: DecodedCache = (
            VecDeque::from(["a".to_string(), "b".to_string(), "c".to_string()]),
            HashMap::from([
                ("a".to_string(), entry(100)),
                ("b".to_string(), entry(100)),
                ("c".to_string(), entry(100)),
            ]),
            300,
        );
        // Byte budget: 300 -> 200 drops only the oldest.
        evict_decoded(&mut cache, 16, 250);
        assert!(!cache.1.contains_key("a"));
        assert_eq!(cache.2, 200);
        // Entry budget then trims to the newest one.
        evict_decoded(&mut cache, 1, u64::MAX);
        assert_eq!(cache.1.len(), 1);
        assert!(cache.1.contains_key("c"));
        assert_eq!(cache.2, 100);
        // An over-budget single entry evicts itself (callers hold their
        // own Arc, so the just-decoded image stays usable).
        evict_decoded(&mut cache, 16, 50);
        assert!(cache.1.is_empty());
        assert_eq!(cache.2, 0);
    }
    #[test]
    fn compare_captures_reports_changed_pixels_and_regions() {
        let encode_png = |img: &image::RgbaImage| -> (String, usize) {
            let mut buf = Vec::new();
            image::DynamicImage::ImageRgba8(img.clone())
                .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                .unwrap();
            let len = buf.len();
            (BASE64.encode(&buf), len)
        };

        let img_a = image::RgbaImage::from_pixel(64, 64, image::Rgba([255, 255, 255, 255]));
        let mut img_b = img_a.clone();
        // Region 1: 4x4 red square at (4, 6) -> 16 pixels
        for y in 6..10 {
            for x in 4..8 {
                img_b.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
            }
        }
        // Region 2: 6x5 blue rectangle at (40, 44) -> 30 pixels
        for y in 44..49 {
            for x in 40..46 {
                img_b.put_pixel(x, y, image::Rgba([0, 0, 255, 255]));
            }
        }
        let img_c = image::RgbaImage::from_pixel(32, 32, image::Rgba([255, 255, 255, 255]));

        let (b64_a, len_a) = encode_png(&img_a);
        let (b64_b, len_b) = encode_png(&img_b);
        let (b64_c, len_c) = encode_png(&img_c);

        let mut resources = ResourceStore::default();
        resources.insert("s1", "aaaa111122223333", b64_a, len_a, json!({}));
        resources.insert("s1", "bbbb444455556666", b64_b, len_b, json!({}));
        resources.insert("s1", "cccc777788889999", b64_c, len_c, json!({}));

        // Diff two different captures using short prefixes + diff overlay PNG
        let snap_a = resources.find_snapshot("stdio", "aaaa1111", Some("s1")).unwrap();
        let snap_b = resources.find_snapshot("stdio", "bbbb4444", Some("s1")).unwrap();
        let (diff, diff_png) = compare_cached_captures(
            snap_a,
            snap_b,
            CompareCapturesOptions {
                threshold: 0,
                merge_distance: 4,
                max_regions: 16,
                include_diff_image: true,
            },
        )
        .unwrap();
        assert_eq!(diff["ok"], true);
        assert_eq!(diff["identical"], false);
        assert_eq!(diff["changed_pixels"], 46);
        assert_eq!(diff["changed_bounds"], json!({"x": 4, "y": 6, "width": 42, "height": 43}));
        let regions = diff["changed_regions"].as_array().unwrap();
        assert_eq!(regions.len(), 2);
        // Sorted by changed_pixels descending: 30-px box first, 16-px box second
        assert_eq!(regions[0], json!({"x": 40, "y": 44, "width": 6, "height": 5, "changed_pixels": 30}));
        assert_eq!(regions[1], json!({"x": 4, "y": 6, "width": 4, "height": 4, "changed_pixels": 16}));
        let (diff_hash, png_bytes) = diff_png.expect("diff overlay PNG");
        assert!(!diff_hash.is_empty());
        let decoded = image::load_from_memory_with_format(&png_bytes, image::ImageFormat::Png)
            .unwrap()
            .to_rgba8();
        assert_eq!(decoded.dimensions(), (64, 64));
        // Changed pixel is vivid magenta; unchanged white pixel is dimmed neutral gray
        assert_eq!(decoded.get_pixel(4, 6).0, [255, 0, 200, 255]);
        let bg = decoded.get_pixel(0, 0).0;
        assert_eq!(bg[0], bg[1]);
        assert_eq!(bg[1], bg[2]);
        assert!(bg[0] < 200 && bg[0] > 140);

        // Identical fast path
        let (same, same_png) = compare_cached_captures(
            snap_a,
            snap_a,
            CompareCapturesOptions {
                threshold: 0,
                merge_distance: 8,
                max_regions: 16,
                include_diff_image: true,
            },
        )
        .unwrap();
        assert_eq!(same["identical"], true);
        assert_eq!(same["changed_pixels"], 0);
        assert!(same_png.is_none());

        // Dimension mismatch
        let snap_c = resources.find_snapshot("stdio", "cccc7777", Some("s1")).unwrap();
        let (mismatch, mismatch_png) = compare_cached_captures(
            snap_a,
            snap_c,
            CompareCapturesOptions {
                threshold: 0,
                merge_distance: 8,
                max_regions: 16,
                include_diff_image: true,
            },
        )
        .unwrap();
        assert_eq!(mismatch["dimension_mismatch"], true);
        assert_eq!(mismatch["width_a"], 64);
        assert_eq!(mismatch["width_b"], 32);
        assert!(mismatch_png.is_none());
    }

}


