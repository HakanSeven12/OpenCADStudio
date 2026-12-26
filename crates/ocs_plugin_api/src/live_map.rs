use serde::{Deserialize, Serialize};

pub use crate::dialog::{MapTile, MapTileId, MAX_MAP_TILES};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MapKind {
    Aerial,
    Road,
    Hybrid,
    /// Not a map to look at: heights of the ground, on which the host lays the
    /// other maps in a view that is not straight from above. A pixel is a
    /// height in metres: red * 256 + green + blue / 256 - 32768. A transparent
    /// pixel has no height.
    Ground,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapSource {
    pub id: String,
    pub kind: MapKind,
    pub name: String,
    pub credit: String,
    pub north_west: [f64; 2],
    pub side: f64,
    pub tile_pixels: u16,
    pub deepest: u8,
    pub opacity: f32,
    /// Length of a metre in drawing units.
    pub metre: f64,
}

pub const MAX_MAP_SOURCES: usize = 16;
pub const DEEPEST_MAP_LEVEL: u8 = 30;

impl MapSource {
    pub fn is_usable(&self) -> bool {
        !self.id.is_empty()
            && self.north_west.iter().all(|v| v.is_finite())
            && self.side.is_finite()
            && self.side > 0.0
            && self.tile_pixels > 0
            && self.deepest <= DEEPEST_MAP_LEVEL
            && (0.0..=1.0).contains(&self.opacity)
            && self.metre.is_finite()
            && self.metre > 0.0
    }
}
