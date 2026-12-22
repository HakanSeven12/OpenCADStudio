//! Small ECW files built in memory, for tests: no binary fixture is needed.
//!
//! The streams are stored raw (type 1) or null (type 5) and the block index
//! is raw, so this is no encoder: it takes wavelet coefficients, not pixels.

/// What a sample file declares.
#[derive(Debug, Clone)]
pub struct Sample {
    /// Format version: 2 or 3.
    pub version: u8,
    /// Width of the image in pixels.
    pub width: u32,
    /// Height of the image in pixels.
    pub height: u32,
    /// Side of the square blocks, in coefficients.
    pub block: u16,
    /// Number of wavelet levels.
    pub levels: usize,
    /// Number of bands.
    pub bands: u16,
    /// Bands 0 to 2 are YCbCr.
    pub rgb: bool,
    /// The band declared as opacity (version 3 only).
    pub alpha: Option<u16>,
    /// `[origin_x, cell_x, origin_y, cell_y]` of the upper-left corner.
    pub georef: Option<[f64; 4]>,
}

impl Default for Sample {
    fn default() -> Self {
        Self {
            version: 2,
            width: 256,
            height: 192,
            block: 16,
            levels: 2,
            bands: 1,
            rgb: false,
            alpha: None,
            georef: None,
        }
    }
}

/// Quantisation step written for every level but the coarsest.
const STEP: u32 = 2;

fn mp4_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut v = (payload.len() as u32 + 8).to_be_bytes().to_vec();
    v.extend(kind);
    v.extend(payload);
    v
}

impl Sample {
    /// Sub-band sizes, coarsest level first.
    pub fn level_sizes(&self) -> Vec<(u32, u32)> {
        let mut sizes = Vec::new();
        let (mut w, mut h) = (self.width, self.height);
        for _ in 0..self.levels {
            (w, h) = (w.div_ceil(2), h.div_ceil(2));
            sizes.insert(0, (w, h));
        }
        sizes
    }

    /// The file whose coefficient at `(level, band, sub-band, x, y)` is
    /// `coeff`; sub-band 0 is the reduced picture (level 0 only), 1 to 3 the
    /// details.
    pub fn build(&self, coeff: impl Fn(usize, u16, u8, u32, u32) -> i16) -> Vec<u8> {
        let sizes = self.level_sizes();
        let side = u32::from(self.block);
        let mut blocks: Vec<Vec<u8>> = Vec::new();
        for (level, &(w, h)) in sizes.iter().enumerate() {
            for y0 in (0..h).step_by(side as usize) {
                for x0 in (0..w).step_by(side as usize) {
                    let mut streams: Vec<Vec<u8>> = Vec::new();
                    for band in 0..self.bands {
                        for sub in u8::from(level > 0)..4 {
                            let values: Vec<i16> = (y0..(y0 + side).min(h))
                                .flat_map(|y| (x0..(x0 + side).min(w)).map(move |x| (x, y)))
                                .map(|(x, y)| coeff(level, band, sub, x, y))
                                .collect();
                            streams.push(if values.iter().all(|&v| v == 0) {
                                vec![5]
                            } else {
                                let mut s = vec![1];
                                s.extend(values.iter().flat_map(|v| v.to_le_bytes()));
                                s
                            });
                        }
                    }
                    let mut block = Vec::new();
                    let mut end = 0u32;
                    for s in &streams[..streams.len() - 1] {
                        end += s.len() as u32;
                        block.extend(end.to_be_bytes());
                    }
                    block.extend(streams.concat());
                    blocks.push(block);
                }
            }
        }
        if self.version == 3 {
            self.version_3(&sizes, &blocks)
        } else {
            self.version_2(&sizes, &blocks)
        }
    }

    fn step(level: usize) -> u32 {
        if level == 0 {
            1
        } else {
            STEP
        }
    }

    fn version_2(&self, sizes: &[(u32, u32)], blocks: &[Vec<u8>]) -> Vec<u8> {
        let mut f = vec![0x65, 2, 1, 1 + u8::from(self.rgb), sizes.len() as u8, 4];
        f.extend(self.width.to_be_bytes());
        f.extend(self.height.to_be_bytes());
        for v in [self.bands, 1, self.block, self.block, 10] {
            f.extend(v.to_be_bytes());
        }
        f.push(1); // metres
        let [x, dx, y, dy] = self.georef.unwrap_or([0.0, 1.0, 0.0, -1.0]);
        for v in [dx, dy, x, y] {
            f.extend(v.to_le_bytes());
        }
        for _ in 0..2 {
            let mut name = [0u8; 16];
            name[..3].copy_from_slice(b"RAW");
            f.extend(name);
        }
        for (level, &(w, h)) in sizes.iter().enumerate() {
            f.push(level as u8);
            f.extend(w.to_be_bytes());
            f.extend(h.to_be_bytes());
            for _ in 0..self.bands {
                f.extend(Self::step(level).to_be_bytes());
            }
        }
        f.extend((1 + 8 * (blocks.len() as u32 + 1)).to_be_bytes());
        f.push(1); // raw index
        let mut at = 0u64;
        f.extend(at.to_le_bytes());
        for b in blocks {
            at += b.len() as u64;
            f.extend(at.to_le_bytes());
        }
        f.extend(blocks.concat());
        f
    }

    fn version_3(&self, sizes: &[(u32, u32)], blocks: &[Vec<u8>]) -> Vec<u8> {
        let mut f = mp4_box(b"ecw ", &[0x0a, 0x0d, 0x87, 0x0a, 0, 0, 0, 3]);
        let mut ihdr = vec![1, sizes.len() as u8, 1 + u8::from(self.rgb)];
        ihdr.extend(self.height.to_be_bytes());
        ihdr.extend(self.width.to_be_bytes());
        ihdr.extend(self.bands.to_be_bytes());
        ihdr.extend([1, 4]);
        ihdr.extend(self.block.to_be_bytes());
        ihdr.extend(self.block.to_be_bytes());
        ihdr.push(7);
        ihdr.extend(10u16.to_be_bytes());
        ihdr.resize(43, 0);
        let mut ecwh = mp4_box(b"ihdr", &ihdr);
        if let Some(alpha) = self.alpha {
            let mut cdef = 1u16.to_be_bytes().to_vec();
            for v in [alpha, 1, 0] {
                cdef.extend(v.to_be_bytes());
            }
            ecwh.extend(mp4_box(b"cdef", &cdef));
        }
        f.extend(mp4_box(b"ecwh", &ecwh));
        if let Some([x, dx, y, dy]) = self.georef {
            let mut keys = vec![0u8; 5];
            for (tag, values) in [
                (33922u16, vec![0.0, 0.0, 0.0, x, y, 0.0]),
                (33550, vec![dx, dy.abs(), 0.0]),
            ] {
                keys.extend(tag.to_be_bytes());
                keys.extend((8 * values.len() as u32).to_be_bytes());
                keys.extend(values.iter().flat_map(|v: &f64| v.to_le_bytes()));
            }
            f.extend(mp4_box(b"gtif", &keys));
        }
        let mut body = Vec::new();
        for (level, &(w, h)) in sizes.iter().enumerate() {
            for v in [level as u32, w, h] {
                body.extend(v.to_le_bytes());
            }
            for _ in 0..self.bands {
                body.extend(Self::step(level).to_le_bytes());
            }
        }
        body.extend(0u16.to_le_bytes());
        let mut at = (f.len() + 8 + body.len() + 12 * blocks.len()) as u64;
        for b in blocks {
            body.extend(at.to_le_bytes());
            body.extend((b.len() as u32).to_le_bytes());
            at += b.len() as u64;
        }
        body.extend(blocks.concat());
        f.extend(mp4_box(b"ecwc", &body));
        f
    }

    /// A picture of four flat quarters (upper left, upper right, lower left,
    /// lower right), each with the given value in every band.
    pub fn quarters(&self, bands: &[[i16; 4]]) -> Vec<u8> {
        assert_eq!(bands.len(), usize::from(self.bands));
        let (w, h) = self.level_sizes()[0];
        self.build(|level, band, sub, x, y| {
            if level > 0 || sub > 0 {
                return 0;
            }
            bands[usize::from(band)][usize::from(x >= w / 2) + 2 * usize::from(y >= h / 2)]
        })
    }

    /// A picture with every coefficient set, always the same for one `seed`.
    pub fn textured(&self, seed: u32) -> Vec<u8> {
        self.build(|level, band, sub, x, y| {
            let mut v = seed ^ (level as u32) << 28 ^ u32::from(band) << 24 ^ u32::from(sub) << 20;
            for k in [x, y] {
                v = (v ^ k).wrapping_mul(0x9e37_79b1);
                v ^= v >> 15;
            }
            let noise = (v % 41) as i16 - 20;
            if sub > 0 {
                noise
            } else if self.rgb && (1..3).contains(&band) {
                2 * noise
            } else {
                128 + 3 * noise
            }
        })
    }
}
