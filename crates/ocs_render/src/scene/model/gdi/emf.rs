// EMF (enhanced metafile) record player.
//
// Walks the record stream and replays the drawing subset onto a `Canvas`
// through the `Dc` transform stack. Unknown records are skipped by their
// self-declared size, so partially supported files still draw everything
// this player understands.

use super::raster::{Canvas, Rgba};
use super::{
    canvas_for_box, colorref, dib, f32_at, i16_at, i32_at, stock_obj, text, u16_at, u32_at, Brush,
    Dc, Font, Obj, Pen, Rendered, Target, Xform,
};

fn xform_at(d: &[u8], o: usize) -> Xform {
    Xform {
        m11: f32_at(d, o),
        m12: f32_at(d, o + 4),
        m21: f32_at(d, o + 8),
        m22: f32_at(d, o + 12),
        dx: f32_at(d, o + 16),
        dy: f32_at(d, o + 20),
    }
}

/// Flatten a cubic Bézier run (`pts[0]` current point, then control triples).
fn flatten_beziers(pts: &[[f32; 2]]) -> Vec<[f32; 2]> {
    const STEPS: usize = 12;
    let mut out = Vec::new();
    if pts.is_empty() {
        return out;
    }
    out.push(pts[0]);
    let mut p0 = pts[0];
    let mut i = 1;
    while i + 2 < pts.len() {
        let (c1, c2, p3) = (pts[i], pts[i + 1], pts[i + 2]);
        for k in 1..=STEPS {
            let t = k as f32 / STEPS as f32;
            let u = 1.0 - t;
            out.push([
                u * u * u * p0[0]
                    + 3.0 * u * u * t * c1[0]
                    + 3.0 * u * t * t * c2[0]
                    + t * t * t * p3[0],
                u * u * u * p0[1]
                    + 3.0 * u * u * t * c1[1]
                    + 3.0 * u * t * t * c2[1]
                    + t * t * t * p3[1],
            ]);
        }
        p0 = p3;
        i += 3;
    }
    out
}

struct Player {
    dc: Dc,
    objects: Vec<Option<Obj>>,
    /// BEGINPATH..ENDPATH contour accumulator (logical coords).
    path: Option<Vec<Vec<[f32; 2]>>>,
    /// The size of the recording device in pixels and in millimetres, used by
    /// the fixed physical mapping modes (MM_LOMETRIC..MM_TWIPS).
    dev_px: (f32, f32),
    dev_mm: (f32, f32),
}

impl Player {
    fn select(&mut self, ih: u32) {
        let obj = if ih & 0x8000_0000 != 0 {
            stock_obj(ih & 0x7FFF_FFFF)
        } else {
            self.objects.get(ih as usize).and_then(|o| o.clone())
        };
        match obj {
            Some(Obj::Pen(p)) => self.dc.pen = p,
            Some(Obj::Brush(b)) => self.dc.brush = b,
            Some(Obj::Font(f)) => self.dc.font = f,
            _ => {}
        }
    }

    fn store(&mut self, ih: u32, obj: Obj) {
        let i = ih as usize;
        if i >= self.objects.len() {
            if i > 4096 {
                return; // corrupt index — don't balloon the table
            }
            self.objects.resize(i + 1, None);
        }
        self.objects[i] = Some(obj);
    }

    /// Convert logical points to canvas space.
    fn map(&self, pts: &[[f32; 2]]) -> Vec<[f32; 2]> {
        pts.iter().map(|p| self.dc.to_canvas(p[0], p[1])).collect()
    }

    fn fill_and_stroke(&mut self, canvas: &mut Canvas, rings: &[Vec<[f32; 2]>], close: bool) {
        let mapped: Vec<Vec<[f32; 2]>> = rings.iter().map(|r| self.map(r)).collect();
        if !self.dc.brush.null && close {
            canvas.fill_polys(&mapped, self.dc.brush.color);
        }
        if !self.dc.pen.null {
            let w = self.dc.pen_px();
            for r in &mapped {
                if close && r.len() >= 2 {
                    let mut closed = r.clone();
                    closed.push(r[0]);
                    canvas.stroke_polyline(&closed, w, self.dc.pen.color);
                } else {
                    canvas.stroke_polyline(r, w, self.dc.pen.color);
                }
            }
        }
    }

    /// Points of a 16-bit poly record at `off`, `n` entries.
    fn pts16(rec: &[u8], off: usize, n: usize) -> Vec<[f32; 2]> {
        // `n` is a raw u32 out of the record — for POLYPOLYLINE it is the
        // per-ring count, which the `total > 400_000` check never bounds:
        // `u32::MAX` used to request a ~17 GB capacity up front and abort
        // on allocation failure. Only bytes present can be read (loop
        // below), so the capacity is sized from the record.
        let avail = rec.len().saturating_sub(off) / 4;
        let mut v = Vec::with_capacity(n.min(avail));
        for i in 0..n {
            let o = off + i * 4;
            if o + 4 > rec.len() {
                break;
            }
            v.push([i16_at(rec, o) as f32, i16_at(rec, o + 2) as f32]);
        }
        v
    }

    fn pts32(rec: &[u8], off: usize, n: usize) -> Vec<[f32; 2]> {
        let avail = rec.len().saturating_sub(off) / 8;
        let mut v = Vec::with_capacity(n.min(avail));
        for i in 0..n {
            let o = off + i * 8;
            if o + 8 > rec.len() {
                break;
            }
            v.push([i32_at(rec, o) as f32, i32_at(rec, o + 4) as f32]);
        }
        v
    }

    /// Plays one record of the kind `ty`.
    fn play(&mut self, canvas: &mut Canvas, ty: u32, rec: &[u8]) {
        match ty {
            9..=12 | 17 | 31 | 32 | 35 | 36 => self.play_mapping(ty, rec),
            18 if rec.len() >= 12 => self.dc.bk_mode = u32_at(rec, 8),
            22 if rec.len() >= 12 => self.dc.text_align = u32_at(rec, 8),
            24 if rec.len() >= 12 => self.dc.text_color = colorref(u32_at(rec, 8)),
            25 if rec.len() >= 12 => self.dc.bk_color = colorref(u32_at(rec, 8)),
            27 if rec.len() >= 16 => {
                self.dc.pos = (i32_at(rec, 8) as f32, i32_at(rec, 12) as f32);
                if let Some(path) = &mut self.path {
                    path.push(vec![[self.dc.pos.0, self.dc.pos.1]]);
                }
            }
            30 if rec.len() >= 24 => {
                let a =
                    self.dc.to_canvas(i32_at(rec, 8) as f32, i32_at(rec, 12) as f32);
                let b =
                    self.dc.to_canvas(i32_at(rec, 16) as f32, i32_at(rec, 20) as f32);
                let c = &mut canvas.clip;
                c.0 = c.0.max(a[0].min(b[0]));
                c.1 = c.1.max(a[1].min(b[1]));
                c.2 = c.2.min(a[0].max(b[0]));
                c.3 = c.3.min(a[1].max(b[1]));
            }
            33 => self.dc.save(canvas),
            34 => {
                let saved_dc = if rec.len() >= 12 { i32_at(rec, 8) } else { -1 };
                self.dc.restore_to(saved_dc, canvas);
            }
            37..=40 | 82 | 95 => self.play_object(ty, rec),
            42..=44 | 54 => self.play_shape(canvas, ty, rec),
            59..=64 => self.play_path(canvas, ty),
            76 | 77 | 80 | 81 => self.play_bitmap(canvas, ty, rec),
            83 | 84 if rec.len() >= 76 => self.play_text(canvas, ty == 84, rec),
            // The 16-bit forms of the poly records follow at 85.
            2..=8 if rec.len() >= 28 => self.play_poly(canvas, ty, true, rec),
            85..=91 if rec.len() >= 28 => self.play_poly(canvas, ty - 83, false, rec),
            _ => {}
        }
    }

    /// The records that change how logical units map to the device.
    fn play_mapping(&mut self, ty: u32, rec: &[u8]) {
        let (dev_x, dev_y) = self.dev_px;
        let (mm_x, mm_y) = self.dev_mm;
        match ty {
            9 if rec.len() >= 16 => {
                if matches!(self.dc.map_mode, 7 | 8) {
                    let (cx, cy) = (i32_at(rec, 8) as f32, i32_at(rec, 12) as f32);
                    if cx != 0.0 && cy != 0.0 {
                        self.dc.win_ext = (cx, cy);
                    }
                }
            }
            10 if rec.len() >= 16 => self.dc.win_org = (i32_at(rec, 8) as f32, i32_at(rec, 12) as f32),
            11 if rec.len() >= 16 => {
                if matches!(self.dc.map_mode, 7 | 8) {
                    let (cx, cy) = (i32_at(rec, 8) as f32, i32_at(rec, 12) as f32);
                    if cx != 0.0 && cy != 0.0 {
                        self.dc.vp_ext = (cx, cy);
                    }
                }
            }
            12 if rec.len() >= 16 => self.dc.vp_org = (i32_at(rec, 8) as f32, i32_at(rec, 12) as f32),
            17 if rec.len() >= 12 => {
                let mode = u32_at(rec, 8);
                self.dc.map_mode = mode;
                match mode {
                    1 => {
                        // MM_TEXT: 1 logical unit = 1 device pixel.
                        self.dc.win_ext = (1.0, 1.0);
                        self.dc.vp_ext = (1.0, 1.0);
                    }
                    2..=6 if dev_x > 0.0 && dev_y > 0.0 && mm_x > 0.0 && mm_y > 0.0 => {
                        let (wx, wy) = match mode {
                            2 => (mm_x * 10.0, -mm_y * 10.0),               // MM_LOMETRIC
                            3 => (mm_x * 100.0, -mm_y * 100.0),             // MM_HIMETRIC
                            4 => (mm_x * 100.0 / 25.4, -mm_y * 100.0 / 25.4), // MM_LOENGLISH
                            5 => (mm_x * 1000.0 / 25.4, -mm_y * 1000.0 / 25.4), // MM_HIENGLISH
                            _ => (mm_x * 1440.0 / 25.4, -mm_y * 1440.0 / 25.4), // MM_TWIPS
                        };
                        self.dc.win_ext = (wx, wy);
                        self.dc.vp_ext = (dev_x, dev_y);
                    }
                    _ => {}
                }
            }
            31 if rec.len() >= 24 => {
                if matches!(self.dc.map_mode, 7 | 8) {
                    let (xn, xd, yn, yd) = (
                        i32_at(rec, 8) as f32,
                        i32_at(rec, 12) as f32,
                        i32_at(rec, 16) as f32,
                        i32_at(rec, 20) as f32,
                    );
                    if xd != 0.0 && yd != 0.0 {
                        let (nx, ny) = (self.dc.vp_ext.0 * xn / xd, self.dc.vp_ext.1 * yn / yd);
                        if nx != 0.0 && ny != 0.0 {
                            self.dc.vp_ext = (nx, ny);
                        }
                    }
                }
            }
            32 if rec.len() >= 24 => {
                if matches!(self.dc.map_mode, 7 | 8) {
                    let (xn, xd, yn, yd) = (
                        i32_at(rec, 8) as f32,
                        i32_at(rec, 12) as f32,
                        i32_at(rec, 16) as f32,
                        i32_at(rec, 20) as f32,
                    );
                    if xd != 0.0 && yd != 0.0 {
                        let (nx, ny) = (self.dc.win_ext.0 * xn / xd, self.dc.win_ext.1 * yn / yd);
                        if nx != 0.0 && ny != 0.0 {
                            self.dc.win_ext = (nx, ny);
                        }
                    }
                }
            }
            35 if rec.len() >= 32 => self.dc.world = xform_at(rec, 8),
            36 if rec.len() >= 36 => {
                let x = xform_at(rec, 8);
                match u32_at(rec, 32) {
                    1 => self.dc.world = Xform::IDENTITY,
                    2 => self.dc.world = self.dc.world.mul(&x),
                    3 => self.dc.world = x.mul(&self.dc.world),
                    _ => self.dc.world = x,
                }
            }
            _ => {}
        }
    }

    /// The records that make, select and delete pens, brushes and fonts.
    fn play_object(&mut self, ty: u32, rec: &[u8]) {
        match ty {
            37 if rec.len() >= 12 => self.select(u32_at(rec, 8)),
            38 if rec.len() >= 28 => {
                let style = u32_at(rec, 12);
                self.store(
                    u32_at(rec, 8),
                    Obj::Pen(Pen {
                        color: colorref(u32_at(rec, 24)),
                        width: i32_at(rec, 16) as f32,
                        null: style & 0xF == 5,
                    }),
                );
            }
            39 if rec.len() >= 24 => {
                let style = u32_at(rec, 12);
                self.store(
                    u32_at(rec, 8),
                    Obj::Brush(Brush {
                        color: colorref(u32_at(rec, 16)),
                        null: style == 1,
                    }),
                );
            }
            40 if rec.len() >= 12 => {
                let ih = u32_at(rec, 8) as usize;
                if ih < self.objects.len() {
                    self.objects[ih] = None;
                }
            }
            82 if rec.len() >= 104 => {
                let mut name = String::new();
                for i in 0..32 {
                    let o = 40 + i * 2;
                    let c = u16_at(rec, o);
                    if c == 0 {
                        break;
                    }
                    name.push(char::from_u32(c as u32).unwrap_or('?'));
                }
                self.store(
                    u32_at(rec, 8),
                    Obj::Font(Font {
                        height: i32_at(rec, 12) as f32,
                        escapement: i32_at(rec, 20) as f32,
                        facename: name,
                        charset: rec[35], // lfCharSet: LOGFONT offset 23 → record 35
                        weight: i32_at(rec, 28),
                        italic: rec[32] != 0,
                        underline: rec[33] != 0,
                        strikeout: rec[34] != 0,
                    }),
                );
            }
            95 if rec.len() >= 48 => {
                let style = u32_at(rec, 28);
                self.store(
                    u32_at(rec, 8),
                    Obj::Pen(Pen {
                        color: colorref(u32_at(rec, 40)),
                        width: u32_at(rec, 32) as f32,
                        null: style & 0xF == 5,
                    }),
                );
            }
            _ => {}
        }
    }

    /// Rectangles, ellipses and single lines.
    fn play_shape(&mut self, canvas: &mut Canvas, ty: u32, rec: &[u8]) {
        match ty {
            42 | 43 if rec.len() >= 24 => {
                let (l, t, r, b) = (
                    i32_at(rec, 8) as f32,
                    i32_at(rec, 12) as f32,
                    i32_at(rec, 16) as f32,
                    i32_at(rec, 20) as f32,
                );
                let ring = if ty == 43 {
                    vec![[l, t], [r, t], [r, b], [l, b]]
                } else {
                    let (cx, cy) = ((l + r) * 0.5, (t + b) * 0.5);
                    let (rx, ry) = ((r - l) * 0.5, (b - t) * 0.5);
                    (0..64)
                        .map(|i| {
                            let a = i as f32 / 64.0 * std::f32::consts::TAU;
                            [cx + rx * a.cos(), cy + ry * a.sin()]
                        })
                        .collect()
                };
                self.fill_and_stroke(canvas, std::slice::from_ref(&ring), true);
            }
            44 if rec.len() >= 24 => {
                // ROUNDRECT — drawn square-cornered.
                let (l, t, r, b) = (
                    i32_at(rec, 8) as f32,
                    i32_at(rec, 12) as f32,
                    i32_at(rec, 16) as f32,
                    i32_at(rec, 20) as f32,
                );
                let ring = vec![[l, t], [r, t], [r, b], [l, b]];
                self.fill_and_stroke(canvas, std::slice::from_ref(&ring), true);
            }
            54 if rec.len() >= 16 => {
                let to = [i32_at(rec, 8) as f32, i32_at(rec, 12) as f32];
                if let Some(path) = &mut self.path {
                    match path.last_mut() {
                        Some(c) => c.push(to),
                        None => path.push(vec![[self.dc.pos.0, self.dc.pos.1], to]),
                    }
                } else if !self.dc.pen.null {
                    let seg = self.map(&[[self.dc.pos.0, self.dc.pos.1], to]);
                    let w = self.dc.pen_px();
                    canvas.stroke_polyline(&seg, w, self.dc.pen.color);
                }
                self.dc.pos = (to[0], to[1]);
            }
            _ => {}
        }
    }

    /// The records that open, close and draw a path.
    fn play_path(&mut self, canvas: &mut Canvas, ty: u32) {
        match ty {
            59 => self.path = Some(Vec::new()),
            61 => {
                if let Some(path) = &mut self.path {
                    if let Some(c) = path.last_mut() {
                        if let Some(&first) = c.first() {
                            c.push(first);
                        }
                    }
                }
            }
            62..=64 => {
                if let Some(path) = self.path.take() {
                    let close = ty != 64;
                    let stroke = ty != 62;
                    let saved_pen = self.dc.pen;
                    let saved_brush = self.dc.brush;
                    if !stroke {
                        self.dc.pen.null = true;
                    }
                    if ty == 64 {
                        self.dc.brush.null = true;
                    }
                    self.fill_and_stroke(canvas, &path, close);
                    self.dc.pen = saved_pen;
                    self.dc.brush = saved_brush;
                }
            }
            _ => {}
        }
    }

    /// The bitmap transfers, and the plain fills that one without a bitmap is.
    fn play_bitmap(&mut self, canvas: &mut Canvas, ty: u32, rec: &[u8]) {
        match ty {
            76 | 77 if rec.len() >= 100 => {
                let (xd, yd, cxd, cyd) = (
                    i32_at(rec, 24) as f32,
                    i32_at(rec, 28) as f32,
                    i32_at(rec, 32) as f32,
                    i32_at(rec, 36) as f32,
                );
                let rop = u32_at(rec, 40);
                let cb_bmi = u32_at(rec, 88) as usize;
                let cb_bits = u32_at(rec, 96) as usize;
                if cb_bits > 0 && cb_bmi > 0 {
                    let off_bmi = u32_at(rec, 84) as usize;
                    let off_bits = u32_at(rec, 92) as usize;
                    if let Some((bmi, bits)) = dib::ranges(rec, off_bmi, cb_bmi, off_bits, cb_bits)
                    {
                        if let Some((px, w, h)) = dib::decode(bmi, bits) {
                            let (sx, sy) = (i32_at(rec, 44) as f32, i32_at(rec, 48) as f32);
                            let (scx, scy) = if ty == 77 && rec.len() >= 108 {
                                (i32_at(rec, 100) as f32, i32_at(rec, 104) as f32)
                            } else {
                                (cxd, cyd)
                            };
                            let a = self.dc.to_canvas(xd, yd);
                            let b = self.dc.to_canvas(xd + cxd, yd + cyd);
                            canvas.blit_rop(
                                &px, w as usize, h as usize, sx, sy, scx, scy, a[0], a[1], b[0],
                                b[1], rop,
                            );
                        }
                    }
                } else {
                    let a = self.dc.to_canvas(xd, yd);
                    let b = self.dc.to_canvas(xd + cxd, yd + cyd);
                    let color = match rop {
                        0x00F0_0021 | 0x005A_0049 => Some(self.dc.brush.color), // PATCOPY / PATINVERT
                        0x0000_0042 => Some(Rgba([0, 0, 0, 255])),           // BLACKNESS
                        0x00FF_0062 => Some(Rgba([255, 255, 255, 255])),     // WHITENESS
                        _ => None,
                    };
                    if let Some(c) = color {
                        if !self.dc.brush.null || !matches!(rop, 0x00F0_0021 | 0x005A_0049) {
                            canvas.fill_rect(
                                a[0].min(b[0]),
                                a[1].min(b[1]),
                                a[0].max(b[0]),
                                a[1].max(b[1]),
                                c,
                            );
                        }
                    }
                }
            }
            80 if rec.len() >= 76 => {
                let (xd, yd) = (i32_at(rec, 24) as f32, i32_at(rec, 28) as f32);
                let (sx, sy, scx, scy) = (
                    i32_at(rec, 32) as f32,
                    i32_at(rec, 36) as f32,
                    i32_at(rec, 40) as f32,
                    i32_at(rec, 44) as f32,
                );
                let (off_bmi, cb_bmi, off_bits, cb_bits) = (
                    u32_at(rec, 48) as usize,
                    u32_at(rec, 52) as usize,
                    u32_at(rec, 56) as usize,
                    u32_at(rec, 60) as usize,
                );
                if let Some((bmi, bits)) = dib::ranges(rec, off_bmi, cb_bmi, off_bits, cb_bits) {
                    if let Some((px, w, h)) = dib::decode(bmi, bits) {
                        let a = self.dc.to_canvas(xd, yd);
                        let b = self.dc.to_canvas(xd + scx, yd + scy);
                        canvas.blit(
                            &px, w as usize, h as usize, sx, sy, scx, scy, a[0], a[1], b[0], b[1],
                        );
                    }
                }
            }
            81 if rec.len() >= 80 => {
                let (xd, yd) = (i32_at(rec, 24) as f32, i32_at(rec, 28) as f32);
                let (sx, sy, scx, scy) = (
                    i32_at(rec, 32) as f32,
                    i32_at(rec, 36) as f32,
                    i32_at(rec, 40) as f32,
                    i32_at(rec, 44) as f32,
                );
                let (off_bmi, cb_bmi, off_bits, cb_bits) = (
                    u32_at(rec, 48) as usize,
                    u32_at(rec, 52) as usize,
                    u32_at(rec, 56) as usize,
                    u32_at(rec, 60) as usize,
                );
                let rop = u32_at(rec, 68);
                let (cxd, cyd) = (i32_at(rec, 72) as f32, i32_at(rec, 76) as f32);
                if let Some((bmi, bits)) = dib::ranges(rec, off_bmi, cb_bmi, off_bits, cb_bits) {
                    if let Some((px, w, h)) = dib::decode(bmi, bits) {
                        let a = self.dc.to_canvas(xd, yd);
                        let b = self.dc.to_canvas(xd + cxd, yd + cyd);
                        canvas.blit_rop(
                            &px, w as usize, h as usize, sx, sy, scx, scy, a[0], a[1], b[0], b[1],
                            rop,
                        );
                    }
                }
            }
            _ => {}
        }
    }

    /// EXTTEXTOUTA, or EXTTEXTOUTW when `is_wide`.
    fn play_text(&mut self, canvas: &mut Canvas, is_wide: bool, rec: &[u8]) {
        let (rx, ry) = (i32_at(rec, 36) as f32, i32_at(rec, 40) as f32);
        let n = u32_at(rec, 44) as usize;
        let off_str = u32_at(rec, 48) as usize;
        let opts = u32_at(rec, 52);
        let rcl = [
            i32_at(rec, 56) as f32,
            i32_at(rec, 60) as f32,
            i32_at(rec, 64) as f32,
            i32_at(rec, 68) as f32,
        ];
        let off_dx = u32_at(rec, 72) as usize;
        if n == 0 || n > 4096 {
            return;
        }
        let s = if is_wide {
            let end = off_str + n * 2;
            if end > rec.len() {
                return;
            }
            let units: Vec<u16> = (0..n)
                .map(|i| u16_at(rec, off_str + i * 2))
                .collect();
            String::from_utf16_lossy(&units)
        } else {
            let end = off_str + n;
            if end > rec.len() {
                return;
            }
            text::decode_ansi(&rec[off_str..end], &self.dc.font)
        };
        let dx: Option<Vec<f32>> = if off_dx != 0 && off_dx + n * 4 <= rec.len() {
            Some((0..n).map(|i| i32_at(rec, off_dx + i * 4) as f32).collect())
        } else {
            None
        };
        let opaque = if opts & 2 != 0 { Some(rcl) } else { None };
        text::draw_text(canvas, &mut self.dc, rx, ry, &s, dx.as_deref(), opaque);
    }

    /// The poly records by their number in the 32-bit (`wide`) form.
    fn play_poly(&mut self, canvas: &mut Canvas, kind: u32, wide: bool, rec: &[u8]) {
        match kind {
            // POLYBEZIER(2)/POLYGON(3)/POLYLINE(4)/POLYBEZIERTO(5)/POLYLINETO(6)
            2..=6 => {
                let n = u32_at(rec, 24) as usize;
                if n == 0 || n > 200_000 {
                    return;
                }
                let mut pts = if wide {
                    Player::pts32(rec, 28, n)
                } else {
                    Player::pts16(rec, 28, n)
                };
                let to_variant = kind == 5 || kind == 6;
                if to_variant {
                    pts.insert(0, [self.dc.pos.0, self.dc.pos.1]);
                }
                if let Some(&last) = pts.last() {
                    if to_variant {
                        self.dc.pos = (last[0], last[1]);
                    }
                }
                let flat = if kind == 2 || kind == 5 {
                    flatten_beziers(&pts)
                } else {
                    pts
                };
                if let Some(path) = &mut self.path {
                    if to_variant {
                        match path.last_mut() {
                            Some(c) => c.extend_from_slice(&flat[1..]),
                            None => path.push(flat),
                        }
                    } else {
                        path.push(flat);
                    }
                } else if kind == 3 {
                    self.fill_and_stroke(canvas, std::slice::from_ref(&flat), true);
                } else if !self.dc.pen.null {
                    let mapped = self.map(&flat);
                    let w = self.dc.pen_px();
                    canvas.stroke_polyline(&mapped, w, self.dc.pen.color);
                }
            }
            // POLYPOLYLINE(7)/POLYPOLYGON(8)
            7 | 8 => {
                // The shared arm guard only promises 28 bytes, but
                // this sub-arm reads `total` at 28 and starts the
                // counts array at 32: `nSize = 28` records used to
                // panic `range end index 32 out of len 28`.
                if rec.len() < 32 {
                    return;
                }
                let n_polys = u32_at(rec, 24) as usize;
                let total = u32_at(rec, 28) as usize;
                if n_polys == 0 || n_polys > 100_000 || total > 400_000 {
                    return;
                }
                let counts_off = 32;
                let pts_off = counts_off + n_polys * 4;
                let mut rings = Vec::with_capacity(n_polys);
                let mut cursor = 0usize;
                for i in 0..n_polys {
                    let co = counts_off + i * 4;
                    if co + 4 > rec.len() {
                        break;
                    }
                    let c = u32_at(rec, co) as usize;
                    let ring = if wide {
                        Player::pts32(rec, pts_off + cursor * 8, c)
                    } else {
                        Player::pts16(rec, pts_off + cursor * 4, c)
                    };
                    cursor += c;
                    rings.push(ring);
                }
                if kind == 8 {
                    self.fill_and_stroke(canvas, &rings, true);
                } else if !self.dc.pen.null {
                    let w = self.dc.pen_px();
                    for r in rings {
                        let mapped = self.map(&r);
                        canvas.stroke_polyline(&mapped, w, self.dc.pen.color);
                    }
                }
            }
            _ => {}
        }
    }
}

/// The device-space box the picture fills (left, top, right, bottom): the
/// header's frame, which is what a player fits into the place of the
/// picture. The header's bounds only enclose the ink, and their right and
/// bottom are the last pixels of it, so a border there fell off the edge.
/// They stand in where the header states no usable frame.
fn picture_box(data: &[u8]) -> [f32; 4] {
    let int = |at: usize| f64::from(i32_at(data, at));
    let bounds = [8, 12, 16, 20].map(|at| int(at) as f32);
    let frame = [24, 28, 32, 36].map(int); // in 0.01 mm
    // The device's size in 0.01 mm, exact where the header has it in µm.
    let micro = u32_at(data, 4) >= 108 && data.len() >= 108 && int(100) > 0.0 && int(104) > 0.0;
    let (across, down) = if micro {
        (int(100) / 10.0, int(104) / 10.0)
    } else {
        (int(80) * 100.0, int(84) * 100.0)
    };
    let (kx, ky) = (int(72) / across, int(76) / down);
    let usable = across > 0.0
        && down > 0.0
        && kx > 0.0
        && ky > 0.0
        && frame[2] > frame[0]
        && frame[3] > frame[1];
    if !usable {
        return bounds;
    }
    [frame[0] * kx, frame[1] * ky, frame[2] * kx, frame[3] * ky].map(|v| v as f32)
}

pub fn render(data: &[u8], target: Target) -> Option<Rendered> {
    render_lined(data, target, 1.0)
}

/// [`render`] with the thinnest lines `hair` output pixels wide.
pub fn render_lined(data: &[u8], target: Target, hair: f32) -> Option<Rendered> {
    if data.len() < 88 || u32_at(data, 0) != 1 || &data[40..44] != b" EMF" {
        return None;
    }
    let [bl, bt, br, bb] = picture_box(data);
    let super::Frame {
        mut canvas,
        dev_scale,
        offset,
        full,
    } = canvas_for_box(br - bl, bb - bt, target)?;
    let mut p = Player {
        dc: Dc::new(),
        objects: Vec::new(),
        path: None,
        dev_px: (i32_at(data, 72) as f32, i32_at(data, 76) as f32),
        dev_mm: (i32_at(data, 80) as f32, i32_at(data, 84) as f32),
    };
    p.dc.dev_org = (bl, bt);
    p.dc.dev_scale = dev_scale;
    p.dc.canvas_off = offset;
    p.dc.ss = canvas.ss as f32;
    p.dc.hair = hair;

    let mut off = 0usize;
    let mut guard = 0usize;
    while off + 8 <= data.len() {
        guard += 1;
        if guard > 4_000_000 {
            break;
        }
        let ty = u32_at(data, off);
        let size = u32_at(data, off + 4) as usize;
        if size < 8 || !size.is_multiple_of(4) || off + size > data.len() {
            break;
        }
        let rec = &data[off..off + size];
        off += size;
        if ty == 14 {
            break; // EOF
        }
        p.play(&mut canvas, ty, rec);
    }

    Some(
        super::Frame {
            canvas,
            dev_scale,
            offset,
            full,
        }
        .finish(),
    )
}

#[cfg(test)]
mod polypoly_size_tests {
    use super::render;

    /// 88-byte EMR_HEADER (`iType=1`, `nSize=88`, bounds 0..100, `" EMF"`
    /// signature at 40) + raw records + EMR_EOF.
    pub(super) fn emf_with(records: &[Vec<u8>]) -> Vec<u8> {
        let mut emf = Vec::new();
        emf.extend_from_slice(&1u32.to_le_bytes());
        emf.extend_from_slice(&88u32.to_le_bytes());
        emf.extend_from_slice(&0i32.to_le_bytes()); // rclBounds
        emf.extend_from_slice(&0i32.to_le_bytes());
        emf.extend_from_slice(&100i32.to_le_bytes());
        emf.extend_from_slice(&100i32.to_le_bytes());
        emf.extend_from_slice(&[0u8; 16]); // rclFrame
        emf.extend_from_slice(b" EMF"); // dSignature @40
        emf.extend_from_slice(&[0u8; 44]);
        assert_eq!(emf.len(), 88);
        for rec in records {
            emf.extend_from_slice(rec);
        }
        emf.extend_from_slice(&14u32.to_le_bytes()); // EMR_EOF
        emf.extend_from_slice(&8u32.to_le_bytes());
        emf
    }

    /// Record with `iType`/`nSize` header + body (body length %4).
    pub(super) fn record(ty: u32, body: &[u8]) -> Vec<u8> {
        let mut rec = Vec::with_capacity(8 + body.len());
        rec.extend_from_slice(&ty.to_le_bytes());
        rec.extend_from_slice(&((8 + body.len()) as u32).to_le_bytes());
        rec.extend_from_slice(body);
        rec
    }

    /// `nSize = 28` (bounds + nPolys only): the arm guard accepts 28 but
    /// `7 | 8` reads `u32_at(rec, 28)` — `range end index 32 out of len 28`.
    #[test]
    fn a_28_byte_polypolyline_record_is_skipped_not_oob() {
        let rec = record(7, &[0u8; 20]);
        assert_eq!(rec.len(), 28);
        assert!(render(&emf_with(&[rec]), super::super::Target::DEFAULT).is_some());
    }

    /// `iType = 91` maps to kind 8 the same way (`ty - 83`).
    #[test]
    fn a_28_byte_polypolygon_record_is_skipped_not_oob() {
        let rec = record(91, &[0u8; 20]);
        assert_eq!(rec.len(), 28);
        assert!(render(&emf_with(&[rec]), super::super::Target::DEFAULT).is_some());
    }

    /// A well-formed record (nPolys + total + counts fit in 36 bytes) still
    /// goes through the reads at 24/28 — the fix must not skip it.
    #[test]
    fn a_full_size_polypolyline_record_still_renders() {
        let mut body = vec![0u8; 16]; // bounds
        body.extend_from_slice(&1u32.to_le_bytes()); // nPolys @24
        body.extend_from_slice(&1u32.to_le_bytes()); // total  @28
        body.extend_from_slice(&0u32.to_le_bytes()); // counts[0] @32 (empty ring)
        let rec = record(7, &body);
        assert_eq!(rec.len(), 36);
        assert!(render(&emf_with(&[rec]), super::super::Target::DEFAULT).is_some());
    }

    /// A per-ring point count is a raw u32 (`counts[0] @32`). `pts32` sized
    /// its vector straight from that field: `u32::MAX` requests a ~34 GB
    /// capacity and the allocator aborts the process. The `total > 400_000`
    /// check never bounds individual ring counts. Capacity must come from
    /// the bytes actually present.
    #[test]
    fn a_hostile_ring_point_count_is_sized_from_the_record_32bit() {
        let mut body = vec![0u8; 16]; // bounds
        body.extend_from_slice(&1u32.to_le_bytes()); // nPolys @24
        body.extend_from_slice(&1u32.to_le_bytes()); // total @28 (claimed, unused)
        body.extend_from_slice(&u32::MAX.to_le_bytes()); // counts[0] @32 ← defect
        body.extend_from_slice(&1i32.to_le_bytes()); // the one real point
        body.extend_from_slice(&2i32.to_le_bytes());
        let rec = record(7, &body);
        let pts = super::Player::pts32(&rec, 36, u32::MAX as usize);
        assert!(
            pts.capacity() <= rec.len() / 8 + 1,
            "pre-allocated {} slots",
            pts.capacity()
        );
        assert_eq!(pts, vec![[1.0, 2.0]]);
    }

    /// Same defect through `pts16` (non-wide records, iType 90 → kind 7).
    #[test]
    fn a_hostile_ring_point_count_is_sized_from_the_record_16bit() {
        let mut body = vec![0u8; 16]; // bounds
        body.extend_from_slice(&1u32.to_le_bytes()); // nPolys @24
        body.extend_from_slice(&1u32.to_le_bytes()); // total @28
        body.extend_from_slice(&u32::MAX.to_le_bytes()); // counts[0] @32 ← defect
        body.extend_from_slice(&3i16.to_le_bytes()); // the one real point
        body.extend_from_slice(&4i16.to_le_bytes());
        let rec = record(90, &body);
        let pts = super::Player::pts16(&rec, 36, u32::MAX as usize);
        assert!(
            pts.capacity() <= rec.len() / 4 + 1,
            "pre-allocated {} slots",
            pts.capacity()
        );
        assert_eq!(pts, vec![[3.0, 4.0]]);
    }

    /// End-to-end: the hostile count reaches `render` via EMR_POLYPOLYLINE
    /// and must still render the points that exist, without dying.
    #[test]
    fn a_hostile_ring_count_still_renders_the_points_that_exist() {
        let mut body = vec![0u8; 16]; // bounds
        body.extend_from_slice(&1u32.to_le_bytes()); // nPolys @24
        body.extend_from_slice(&1u32.to_le_bytes()); // total @28 (≤ cap, claimed)
        body.extend_from_slice(&u32::MAX.to_le_bytes()); // counts[0] @32 ← defect
        body.extend_from_slice(&0i32.to_le_bytes()); // point (0,0)
        body.extend_from_slice(&0i32.to_le_bytes());
        body.extend_from_slice(&50i32.to_le_bytes()); // point (50,0)
        body.extend_from_slice(&0i32.to_le_bytes());
        let rec = record(7, &body);
        assert!(render(&emf_with(&[rec]), super::super::Target::DEFAULT).is_some());
    }
}

#[cfg(test)]
pub(super) mod size_tests {
    use super::polypoly_size_tests::{emf_with, record};
    use super::render;
    use crate::scene::model::gdi::Target;

    fn point(ty: u32, x: i32, y: i32) -> Vec<u8> {
        let mut body = x.to_le_bytes().to_vec();
        body.extend_from_slice(&y.to_le_bytes());
        record(ty, &body)
    }

    /// A 100×100 picture: a one-pixel line across it at y = 50, black by
    /// default or in a cosmetic pen of `color` (COLORREF).
    pub fn hairline(color: Option<u32>) -> Vec<u8> {
        let mut records = Vec::new();
        if let Some(color) = color {
            let mut pen = 1u32.to_le_bytes().to_vec(); // ihPen
            pen.extend_from_slice(&0u32.to_le_bytes()); // PS_SOLID
            pen.extend_from_slice(&0i32.to_le_bytes()); // width 0: cosmetic
            pen.extend_from_slice(&0i32.to_le_bytes());
            pen.extend_from_slice(&color.to_le_bytes());
            records.push(record(38, &pen)); // EMR_CREATEPEN
            records.push(record(37, &1u32.to_le_bytes())); // EMR_SELECTOBJECT
        }
        records.push(point(27, 10, 50)); // EMR_MOVETOEX
        records.push(point(54, 90, 50)); // EMR_LINETO
        emf_with(&records)
    }

    fn rgb(r: &crate::scene::model::gdi::Rendered, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * r.width + x) * 4) as usize;
        [r.pixels[i], r.pixels[i + 1], r.pixels[i + 2]]
    }

    /// Drawn at the size it shows, a one-pixel line lights one whole row of
    /// pixels in its own colour, not two rows at half of it.
    #[test]
    fn a_hairline_lights_whole_pixels_in_its_own_colour() {
        for (color, ink) in [(None, [0, 0, 0]), (Some(0x0000_00FF), [255, 0, 0])] {
            let r = render(
                &hairline(color),
                Target {
                    long_side: 100,
                    region: None,
                },
            )
            .expect("renders");
            assert_eq!((r.width, r.height), (100, 100));
            assert_eq!(rgb(&r, 50, 50), ink, "the line's row, colour {color:?}");
            assert_eq!(rgb(&r, 50, 49), [255, 255, 255], "above it");
            assert_eq!(rgb(&r, 50, 51), [255, 255, 255], "below it");
        }
    }

    /// The whole picture is drawn at the size asked for, up to the size it
    /// had before the view was known.
    #[test]
    fn the_whole_picture_is_drawn_at_the_size_asked_for() {
        let size = |long_side| {
            let r = render(
                &hairline(None),
                Target {
                    long_side,
                    region: None,
                },
            )
            .expect("renders");
            (r.width, r.height, r.region)
        };
        assert_eq!(size(240), (240, 240, [0.0, 0.0, 1.0, 1.0]));
        assert_eq!(size(100_000), (1600, 1600, [0.0, 0.0, 1.0, 1.0]));
    }

    /// A region is drawn at the scale of the whole picture it belongs to,
    /// and its line stays one screen pixel wide.
    #[test]
    fn a_region_is_drawn_at_the_scale_of_its_whole_picture() {
        let r = render(
            &hairline(None),
            Target {
                long_side: 400,
                region: Some([0.25, 0.25, 0.75, 0.75]),
            },
        )
        .expect("renders");
        assert_eq!((r.width, r.height), (200, 200));
        assert_eq!(r.region, [0.25, 0.25, 0.75, 0.75]);
        // y = 50 of 100 is row 200 of the whole 400, row 100 of the region.
        assert_eq!(rgb(&r, 100, 100), [0, 0, 0]);
        assert_eq!(rgb(&r, 100, 99), [255, 255, 255]);
        assert_eq!(rgb(&r, 100, 101), [255, 255, 255]);
    }

    fn i32_pair(ty: u32, a: i32, b: i32) -> Vec<u8> {
        let mut body = a.to_le_bytes().to_vec();
        body.extend_from_slice(&b.to_le_bytes());
        record(ty, &body)
    }

    #[test]
    fn set_window_ext_is_ignored_in_mm_text() {
        // Office EMFs emit EMR_SETWINDOWEXTEX without EMR_SETMAPMODE (leaving MM_TEXT active).
        // Per GDI, window/viewport extents do not apply in MM_TEXT, so coordinates remain device pixels.
        let records = vec![
            i32_pair(9, 4632, 6883), // EMR_SETWINDOWEXTEX — must be ignored in MM_TEXT
            point(27, 10, 50),       // EMR_MOVETOEX
            point(54, 90, 50),       // EMR_LINETO
        ];
        let r = render(
            &emf_with(&records),
            Target {
                long_side: 100,
                region: None,
            },
        )
        .expect("renders");
        assert_eq!(rgb(&r, 50, 50), [0, 0, 0]);
    }

    #[test]
    fn set_map_mode_anisotropic_unlocks_extents_and_save_restore_restores_mode() {
        let records = vec![
            record(33, &[]),                     // EMR_SAVEDC (level 1, MM_TEXT)
            record(17, &8u32.to_le_bytes()),     // EMR_SETMAPMODE(MM_ANISOTROPIC = 8)
            i32_pair(9, 200, 200),               // EMR_SETWINDOWEXTEX(200, 200)
            i32_pair(11, 100, 100),              // EMR_SETVIEWPORTEXTEX(100, 100)
            point(27, 20, 40),                   // maps to (10, 20)
            point(54, 180, 40),                  // maps to (90, 20)
            record(34, &(-1i32).to_le_bytes()),   // EMR_RESTOREDC(-1) -> back to MM_TEXT
            i32_pair(9, 4632, 6883),             // ignored again in MM_TEXT
            point(27, 10, 70),                   // stays at y = 70
            point(54, 90, 70),
        ];
        let r = render(
            &emf_with(&records),
            Target {
                long_side: 100,
                region: None,
            },
        )
        .expect("renders");
        assert_eq!(rgb(&r, 50, 20), [0, 0, 0]);
        assert_eq!(rgb(&r, 50, 70), [0, 0, 0]);
    }

    #[test]
    fn stretch_dibits_srcpaint_and_srcand_blits_masked_bitmap() {
        // Construct two 1x1 32-bpp DIBs over an opaque green rectangle background:
        // pass 1 (SRCPAINT) with black (0,0,0) leaves background untouched;
        // pass 2 (SRCAND) with white (255,255,255) preserves background;
        // whereas masked region (mask=255,255,255 then color=255,0,0) paints pure red.
        let mut green_brush = 1u32.to_le_bytes().to_vec();
        green_brush.extend_from_slice(&0u32.to_le_bytes()); // BS_SOLID
        green_brush.extend_from_slice(&0x0000_FF00u32.to_le_bytes()); // green
        green_brush.extend_from_slice(&0u32.to_le_bytes()); // lbHatch (rec.len() == 24)
        let mut rect = vec![0u8; 16];
        rect[8..12].copy_from_slice(&100i32.to_le_bytes());
        rect[12..16].copy_from_slice(&100i32.to_le_bytes());

        let make_dib_rec = |x: i32, y: i32, w: i32, h: i32, rop: u32, bgra: [u8; 4]| {
            let mut body = vec![0u8; 72];
            body[16..20].copy_from_slice(&x.to_le_bytes());
            body[20..24].copy_from_slice(&y.to_le_bytes());
            body[24..28].copy_from_slice(&0i32.to_le_bytes()); // xSrc
            body[28..32].copy_from_slice(&0i32.to_le_bytes()); // ySrc
            body[32..36].copy_from_slice(&1i32.to_le_bytes()); // cxSrc
            body[36..40].copy_from_slice(&1i32.to_le_bytes()); // cySrc
            body[40..44].copy_from_slice(&80u32.to_le_bytes()); // offBmiSrc
            body[44..48].copy_from_slice(&40u32.to_le_bytes()); // cbBmiSrc
            body[48..52].copy_from_slice(&120u32.to_le_bytes()); // offBitsSrc
            body[52..56].copy_from_slice(&4u32.to_le_bytes()); // cbBitsSrc
            body[56..60].copy_from_slice(&0u32.to_le_bytes()); // iUsageSrc (DIB_RGB_COLORS)
            body[60..64].copy_from_slice(&rop.to_le_bytes());
            body[64..68].copy_from_slice(&w.to_le_bytes());
            body[68..72].copy_from_slice(&h.to_le_bytes());
            // BITMAPINFOHEADER (40 bytes at record offset 80)
            body.extend_from_slice(&40u32.to_le_bytes());
            body.extend_from_slice(&1i32.to_le_bytes());
            body.extend_from_slice(&1i32.to_le_bytes());
            body.extend_from_slice(&1u16.to_le_bytes());
            body.extend_from_slice(&32u16.to_le_bytes());
            body.extend_from_slice(&0u32.to_le_bytes());
            body.extend_from_slice(&4u32.to_le_bytes());
            body.extend_from_slice(&[0u8; 16]);
            body.extend_from_slice(&bgra);
            record(81, &body)
        };

        let records = vec![
            record(39, &green_brush),
            record(37, &1u32.to_le_bytes()),
            record(43, &rect), // EMR_RECTANGLE fills 0..100 green
            // Masked transparent region at (10,10..30,30): SRCPAINT(0) + SRCAND(255) keeps green
            make_dib_rec(10, 10, 20, 20, 0x00EE_0086, [0, 0, 0, 255]),
            make_dib_rec(10, 10, 20, 20, 0x0088_00C6, [255, 255, 255, 255]),
            // Opaque foreground region at (50,50..70,70): SRCPAINT(255) + SRCAND(red) yields red
            make_dib_rec(50, 50, 20, 20, 0x00EE_0086, [255, 255, 255, 255]),
            make_dib_rec(50, 50, 20, 20, 0x0088_00C6, [0, 0, 255, 255]),
        ];
        let r = render(
            &emf_with(&records),
            Target {
                long_side: 100,
                region: None,
            },
        )
        .expect("renders");
        assert_eq!(rgb(&r, 20, 20), [0, 255, 0], "transparent mask preserves green");
        assert_eq!(rgb(&r, 60, 60), [255, 0, 0], "foreground mask draws pure red");
    }
}

#[cfg(test)]
mod font_style_tests {
    use super::polypoly_size_tests::{emf_with, record};
    use super::render;
    use crate::scene::model::gdi::{Rendered, Target};
    use crate::text::sysfont;

    /// A family that has its own bold and italic faces, if any is installed.
    fn styled_family() -> Option<String> {
        ["Liberation Sans", "Arial", "DejaVu Sans"]
            .into_iter()
            .map(String::from)
            .chain(sysfont::families())
            .find(|f| {
                sysfont::styled_family(f, true, false).is_some()
                    && sysfont::styled_family(f, false, true).is_some()
            })
    }

    /// "HHH" 40 units high on the baseline y = 60 of a 100×100 picture.
    /// `style`: the LOGFONT's italic, underline and strikeout bytes.
    fn text(family: &str, weight: i32, style: [u8; 3]) -> Rendered {
        let mut font = 1u32.to_le_bytes().to_vec(); // ihFont
        for v in [-40i32, 0, 0, 0, weight] {
            font.extend_from_slice(&v.to_le_bytes());
        }
        font.extend_from_slice(&style);
        font.extend_from_slice(&[0; 5]); // charset, precisions, quality, pitch
        let mut name: Vec<u8> = family.encode_utf16().flat_map(u16::to_le_bytes).collect();
        name.resize(64, 0);
        font.extend_from_slice(&name);

        let mut out = vec![0u8; 16]; // rclBounds
        out.extend_from_slice(&1u32.to_le_bytes()); // GM_COMPATIBLE
        out.extend_from_slice(&[0; 8]); // exScale, eyScale
        for v in [5i32, 60] {
            out.extend_from_slice(&v.to_le_bytes()); // the reference point
        }
        for v in [3u32, 76, 0] {
            out.extend_from_slice(&v.to_le_bytes()); // count, text offset, options
        }
        out.extend_from_slice(&[0; 16]); // rcl
        out.extend_from_slice(&84u32.to_le_bytes()); // advance offset
        out.extend("HHH".encode_utf16().flat_map(u16::to_le_bytes));
        out.extend_from_slice(&[0; 2]);
        for _ in 0..3 {
            out.extend_from_slice(&30u32.to_le_bytes());
        }

        let records = [
            record(82, &font),
            record(37, &1u32.to_le_bytes()),  // EMR_SELECTOBJECT
            record(22, &24u32.to_le_bytes()), // EMR_SETTEXTALIGN: baseline
            record(84, &out),
        ];
        let target = Target {
            long_side: 400,
            region: None,
        };
        render(&emf_with(&records), target).expect("renders")
    }

    /// How dark the picture's rows are in all, between two heights (0..100).
    fn ink(r: &Rendered, rows: std::ops::Range<u32>) -> u64 {
        let row = |y: u32| (y * r.height / 100 * r.width * 4) as usize;
        r.pixels[row(rows.start)..row(rows.end)]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| 255 - u64::from(p[0]))
            .sum()
    }

    #[test]
    fn text_is_drawn_in_the_bold_and_the_italic_face_it_asks_for() {
        let Some(family) = styled_family() else {
            return;
        };
        let regular = text(&family, 400, [0; 3]);
        assert!(ink(&regular, 0..100) > 0, "the text shows");
        let bold = text(&family, 700, [0; 3]);
        assert!(
            ink(&bold, 0..100) * 10 > ink(&regular, 0..100) * 12,
            "bold stems are thicker"
        );
        let italic = text(&family, 400, [1, 0, 0]);
        assert!(italic.pixels != regular.pixels, "italic stems slant");
    }

    #[test]
    fn text_has_the_lines_under_and_through_it() {
        let Some(family) = styled_family() else {
            return;
        };
        let plain = text(&family, 400, [0; 3]);
        let under = text(&family, 400, [0, 1, 0]);
        let through = text(&family, 400, [0, 0, 1]);
        // An H has nothing below its baseline.
        assert_eq!(ink(&plain, 62..75), 0);
        assert!(ink(&under, 62..75) > 0, "a line under the text");
        assert_eq!(ink(&through, 62..75), 0);
        assert!(
            ink(&through, 30..60) > ink(&plain, 30..60),
            "a line through the text"
        );
    }
}

#[cfg(test)]
mod picture_box_tests {
    use super::polypoly_size_tests::{emf_with, record};
    use super::render;
    use crate::scene::model::gdi::{Rendered, Target};

    /// A frame drawn along the first and last pixels of a 100×50 device,
    /// 200 µm a pixel, in a header with the given frame (0.01 mm).
    fn bordered(frame: [i32; 4], micrometres: bool) -> Rendered {
        let point = |ty: u32, x: i32, y: i32| {
            let mut body = x.to_le_bytes().to_vec();
            body.extend_from_slice(&y.to_le_bytes());
            record(ty, &body)
        };
        let mut emf = emf_with(&[
            point(27, 0, 0),
            point(54, 99, 0),
            point(54, 99, 49),
            point(54, 0, 49),
            point(54, 0, 0),
        ]);
        let mut put = |at: usize, v: i32| emf[at..at + 4].copy_from_slice(&v.to_le_bytes());
        for (i, v) in [0, 0, 99, 49].into_iter().chain(frame).enumerate() {
            put(8 + i * 4, v); // rclBounds, rclFrame
        }
        for (i, v) in [100, 50, 20, 10].into_iter().enumerate() {
            put(72 + i * 4, v); // szlDevice, szlMillimeters
        }
        if micrometres {
            // The whole millimetres are rounded: the micrometres count.
            put(4, 108);
            put(80, 19);
            put(84, 9);
            let rest = [0i32, 0, 0, 20_000, 10_000].map(i32::to_le_bytes).concat();
            emf.splice(88..88, rest);
        }
        let target = Target {
            long_side: 400,
            region: None,
        };
        render(&emf, target).expect("renders")
    }

    fn dark(r: &Rendered, x: u32, y: u32) -> bool {
        r.pixels[((y * r.width + x) * 4) as usize] < 128
    }

    /// Whether any pixel of a short span across a border is dark.
    fn border(r: &Rendered, x: std::ops::Range<u32>, y: std::ops::Range<u32>) -> bool {
        x.into_iter().any(|x| y.clone().any(|y| dark(r, x, y)))
    }

    #[test]
    fn the_borders_on_the_last_pixels_show() {
        for micrometres in [false, true] {
            let r = bordered([0, 0, 2000, 1000], micrometres);
            assert_eq!((r.width, r.height), (400, 200));
            assert!(border(&r, 0..4, 100..101), "left");
            assert!(border(&r, 200..201, 0..4), "top");
            assert!(border(&r, 394..400, 100..101), "right");
            assert!(border(&r, 200..201, 194..200), "bottom");
        }
    }

    #[test]
    fn the_margin_of_a_frame_wider_than_the_ink_stays() {
        // 50 pixels of margin left and right.
        let r = bordered([-1000, 0, 3000, 1000], false);
        assert_eq!((r.width, r.height), (400, 100));
        assert!(!border(&r, 0..98, 50..51), "the left margin is empty");
        assert!(border(&r, 98..104, 50..51), "the left border");
        assert!(border(&r, 294..300, 50..51), "the right border");
        assert!(!border(&r, 302..400, 50..51), "the right margin is empty");
    }
}
