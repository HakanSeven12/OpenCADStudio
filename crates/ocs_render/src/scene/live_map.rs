use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use document::Handle;
use glam::{DVec3, Mat4, Vec4};
use iced::time::{Duration, Instant};

use super::model::image_model::DecodedImage;
use super::pipeline::uniforms::Uniforms;
use super::{Scene, ViewportInstance};
pub use crate::catalog::live_map::{GeoMapMode, MapKind, MapSource, MapTile, MapTileId, MAX_MAP_TILES};

const STRETCH_BEFORE_THE_NEXT_LEVEL: f32 = std::f32::consts::SQRT_2;
const LEVELS_ASKED_ABOVE: u8 = 3;
const LEVELS_SHOWN_BELOW: u8 = 2;
const MOST_IN_ONE_VIEW: usize = 400;
const PIXELS_FOR_ONE_HEIGHT: f32 = 8.0;
const CELLS_ALONG_A_TILE: usize = 16;
const CELLS_ALONG_A_TILE_AMONG_MANY: usize = 8;
const MANY_TILES: usize = 64;
const STRAIGHT_FROM_ABOVE: f32 = 1e-4;
const ENCODED_BYTES_KEPT: usize = 96 << 20;
const PICTURES_KEPT_BESIDE_THE_VIEW: usize = 128;
/// The longest side of a tile's picture. A texture larger than the graphics
/// card takes would end the program, and a tile is 256 or 512 pixels.
const LONGEST_TILE_SIDE: u32 = 2048;

#[derive(Debug, Clone)]
pub struct PlacedPicture {
    pub picture: DecodedImage,
    pub north_west: [f64; 2],
    pub south_east: [f64; 2],
    pub heights: Arc<Heights>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Heights {
    pub cells: usize,
    pub at_corners: Vec<f64>,
}

impl Heights {
    fn flat(height: f64) -> Self {
        Self { cells: 1, at_corners: vec![height; 4] }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MapInView {
    pub pictures: Vec<PlacedPicture>,
    pub opacity: f32,
    pub behind: [f32; 3],
    pub looking: [f64; 2],
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MapNotice {
    pub credits: Vec<String>,
    pub troubles: Vec<String>,
}

type Wishes = BTreeMap<String, Vec<MapTileId>>;

#[derive(Default)]
pub struct LiveMap {
    sources: Vec<(String, MapSource)>,
    lacking: RefCell<Option<Wishes>>,
    laid: RefCell<Laid>,
    asked: Wishes,
    asked_at: Option<Instant>,
    look_again: bool,
    postponed: bool,
}

impl LiveMap {
    pub fn set_sources(&mut self, owner: &str, sources: Vec<MapSource>) {
        self.sources.retain(|(by, _)| by != owner);
        self.sources.extend(sources.into_iter().map(|source| (owner.to_owned(), source)));
        self.asked.clear();
        self.laid.take();
    }

    pub fn source(&self, mode: GeoMapMode) -> Option<&MapSource> {
        let of = |kind: MapKind| self.sources.iter().map(|(_, source)| source).find(|source| source.kind == kind);
        match mode.kind()? {
            MapKind::Hybrid => of(MapKind::Hybrid).or_else(|| of(MapKind::Aerial)),
            kind => of(kind),
        }
    }

    fn ground(&self) -> Option<&MapSource> {
        self.sources.iter().map(|(_, source)| source).find(|source| source.kind == MapKind::Ground)
    }

    pub fn take_new_wishes(
        &mut self,
        shown: bool,
        now: Instant,
        at_least_apart: Duration,
    ) -> Vec<(String, String, Vec<MapTileId>)> {
        let too_soon = self.asked_at.is_some_and(|at| now.duration_since(at) < at_least_apart);
        self.postponed = too_soon && self.lacking.borrow().is_some();
        if too_soon {
            return Vec::new();
        }
        let lacking = match self.lacking.take() {
            None if self.asked.is_empty() => return Vec::new(),
            _ if !shown => Wishes::new(),
            Some(lacking) => lacking,
            None => return Vec::new(),
        };
        let nothing = Vec::new();
        let new: Vec<_> = self
            .sources
            .iter()
            .filter_map(|(owner, source)| {
                let tiles = lacking.get(&source.id).unwrap_or(&nothing);
                let before = self.asked.get(&source.id).unwrap_or(&nothing);
                (tiles != before).then(|| (owner.clone(), source.id.clone(), tiles.clone()))
            })
            .collect();
        if !new.is_empty() {
            self.asked_at = Some(now);
        }
        self.asked = lacking;
        new
    }

    pub fn after_a_message(&mut self, shown: bool, only_a_look: bool) {
        self.look_again = shown && !only_a_look;
    }

    pub fn wants_another_look(&self) -> bool {
        self.look_again || self.postponed || pictures().being_decoded > 0
    }
}

#[derive(Default)]
struct Kept {
    encoded: Arc<Vec<u8>>,
    picture: Option<DecodedImage>,
    being_decoded: bool,
    used: u64,
}

#[derive(Default)]
struct Pictures {
    kept: HashMap<Arc<str>, HashMap<MapTileId, Kept>>,
    troubles: HashMap<String, String>,
    being_decoded: usize,
    clock: u64,
}

static PICTURES: LazyLock<Mutex<Pictures>> = LazyLock::new(Mutex::default);

fn pictures() -> MutexGuard<'static, Pictures> {
    PICTURES.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn add_tiles(source: &str, tiles: Vec<MapTile>, trouble: Option<String>) {
    let mut pictures = pictures();
    match trouble {
        Some(trouble) => pictures.troubles.insert(source.to_owned(), trouble),
        None => pictures.troubles.remove(source),
    };
    let source: Arc<str> = source.into();
    let used = pictures.clock;
    for MapTile { id, picture } in tiles {
        let kept = Kept { encoded: Arc::new(picture), used, ..Kept::default() };
        pictures.kept.entry(source.clone()).or_default().insert(id, kept);
    }
    pictures.let_go();
}

enum Found {
    Picture(DecodedImage),
    OnItsWay,
    Nothing,
    Lacking,
}

impl Pictures {
    fn find(&mut self, source: &str, id: MapTileId) -> Found {
        let clock = self.clock;
        let Some(source) = self.kept.get_key_value(source).map(|(source, _)| source.clone()) else {
            return Found::Lacking;
        };
        let Some(kept) = self.kept.get_mut(&source).and_then(|tiles| tiles.get_mut(&id)) else {
            return Found::Lacking;
        };
        kept.used = clock;
        if kept.encoded.is_empty() {
            return Found::Nothing;
        }
        if let Some(picture) = &kept.picture {
            return Found::Picture(picture.clone());
        }
        #[cfg(target_arch = "wasm32")]
        {
            let picture = decode(&kept.encoded);
            self.decoded(&source, id, picture);
            self.find(&source, id)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !kept.being_decoded {
                kept.being_decoded = true;
                self.being_decoded += 1;
                decode_later(source, id, kept.encoded.clone());
            }
            Found::OnItsWay
        }
    }

    fn decoded(&mut self, source: &Arc<str>, id: MapTileId, picture: Option<DecodedImage>) {
        let Some(kept) = self.kept.get_mut(source).and_then(|tiles| tiles.get_mut(&id)) else {
            return;
        };
        kept.being_decoded = false;
        match picture {
            Some(picture) => kept.picture = Some(picture),
            None => kept.encoded = Arc::default(),
        }
    }

    fn ask_first_above(&mut self, source: &MapSource, id: MapTileId, asked: &mut Vec<MapTileId>) {
        let Some(coarse) = above(id, LEVELS_ASKED_ABOVE) else { return };
        if !asked.contains(&coarse) && matches!(self.find(&source.id, coarse), Found::Lacking) {
            asked.push(coarse);
        }
    }

    fn let_go(&mut self) {
        let clock = self.clock;
        let mut old: Vec<(u64, Arc<str>, MapTileId)> = self
            .kept
            .iter()
            .flat_map(|(source, tiles)| tiles.iter().map(|(id, kept)| (kept.used, source.clone(), *id)))
            .filter(|(used, ..)| *used < clock)
            .collect();
        old.sort_unstable_by_key(|(used, _, id)| (*used, std::cmp::Reverse(id.zoom)));
        let mut bytes: usize = self.kept.values().flat_map(HashMap::values).map(|kept| kept.encoded.len()).sum();
        let mut shown = self.kept.values().flat_map(HashMap::values).filter(|kept| kept.picture.is_some()).count();
        let mut most_shown = PICTURES_KEPT_BESIDE_THE_VIEW;
        most_shown += self.kept.values().flat_map(HashMap::values).filter(|kept| kept.used >= clock).count();
        for (_, source, id) in old {
            if bytes <= ENCODED_BYTES_KEPT && shown <= most_shown {
                break;
            }
            let Some(tiles) = self.kept.get_mut(&source) else { continue };
            if shown > most_shown {
                if let Some(kept) = tiles.get_mut(&id).filter(|kept| kept.picture.is_some()) {
                    kept.picture = None;
                    shown -= 1;
                }
            }
            if bytes > ENCODED_BYTES_KEPT {
                if let Some(gone) = tiles.remove(&id) {
                    bytes -= gone.encoded.len();
                }
            }
        }
    }
}

fn decode(encoded: &[u8]) -> Option<DecodedImage> {
    let picture = image::load_from_memory(encoded).ok()?.into_rgba8();
    let (width, height) = picture.dimensions();
    if width.max(height) > LONGEST_TILE_SIDE {
        return None;
    }
    let pixels = Arc::new(picture.into_raw());
    Some(DecodedImage { pixels, width, height, source_width: width, source_height: height })
}

#[cfg(not(target_arch = "wasm32"))]
fn decode_later(source: Arc<str>, id: MapTileId, encoded: Arc<Vec<u8>>) {
    type Work = (Arc<str>, MapTileId, Arc<Vec<u8>>);
    static WORK: LazyLock<Mutex<std::sync::mpsc::Sender<Work>>> = LazyLock::new(|| {
        let (give, take) = std::sync::mpsc::channel::<Work>();
        let _ = std::thread::Builder::new().name("live map".into()).spawn(move || {
            for (source, id, encoded) in take {
                let picture = decode(&encoded);
                let mut pictures = pictures();
                pictures.being_decoded -= 1;
                pictures.decoded(&source, id, picture);
            }
        });
        Mutex::new(give)
    });
    let _ = WORK.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).send((source, id, encoded));
}

struct View {
    eye: DVec3,
    projection: Mat4,
    pixels: [f32; 2],
    lowest: f64,
    highest: f64,
    behind: [f32; 3],
}

enum Seen {
    Outside,
    Across(f32, f32),
}

fn edges(source: &MapSource, id: MapTileId) -> ([f64; 2], [f64; 2]) {
    let side = source.side / f64::from(id.zoom).exp2();
    let corner = |x: u32, y: u32| [source.north_west[0] + f64::from(x) * side, source.north_west[1] - f64::from(y) * side];
    (corner(id.x, id.y), corner(id.x + 1, id.y + 1))
}

impl View {
    fn sees(&self, ([west, north], [east, south]): ([f64; 2], [f64; 2])) -> Seen {
        let at = |height: f64| {
            [[west, north], [east, north], [east, south], [west, south]].map(|[x, y]| {
                let from_eye = DVec3::new(x, y, height) - self.eye;
                self.projection * from_eye.as_vec3().extend(1.0)
            })
        };
        let (low, high) = (at(self.lowest), at(self.highest));
        let clip = [low, high].concat();
        let beyond = |far: fn(&Vec4) -> bool| clip.iter().all(far);
        if beyond(|c| c.w <= 0.0)
            || beyond(|c| c.x > c.w)
            || beyond(|c| c.x < -c.w)
            || beyond(|c| c.y > c.w)
            || beyond(|c| c.y < -c.w)
        {
            return Seen::Outside;
        }
        if clip.iter().any(|c| c.w <= f32::EPSILON) {
            return Seen::Across(f32::INFINITY, 0.0);
        }
        let on_screen = [low, high].map(|corners| corners.map(|c| [c.x / c.w * 0.5 * self.pixels[0], c.y / c.w * 0.5 * self.pixels[1]]));
        let edge = |corners: &[[f32; 2]; 4], i: usize| {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            (a[0] - b[0]).hypot(a[1] - b[1])
        };
        let longest = on_screen.iter().flat_map(|corners| (0..4).map(move |i| edge(corners, i))).fold(0.0, f32::max);
        let middle = [0, 1].map(|axis| on_screen.iter().flatten().map(|at| at[axis]).sum::<f32>() / 8.0);
        Seen::Across(longest, middle[0].hypot(middle[1]))
    }

    fn looking(&self) -> DVec3 {
        let [right, up] = [self.projection.row(0), self.projection.row(1)].map(|row| row.truncate().as_dvec3());
        let along = right.cross(up).normalize_or_zero();
        if along.z > 0.0 { -along } else { along }
    }

    fn is_straight_from_above(&self) -> bool {
        let looking = self.looking();
        self.projection.row(3).truncate().length() < f32::EPSILON && (looking.x.hypot(looking.y) as f32) < STRAIGHT_FROM_ABOVE
    }

    fn tiles(&self, source: &MapSource, pixels_for_one: f32) -> Vec<MapTileId> {
        let enough = f32::from(source.tile_pixels) * STRETCH_BEFORE_THE_NEXT_LEVEL * pixels_for_one;
        let mut level = vec![MapTileId { zoom: 0, x: 0, y: 0 }];
        let mut chosen: Vec<(f32, MapTileId)> = Vec::new();
        while !level.is_empty() {
            let mut finer = Vec::new();
            for id in level {
                let Seen::Across(longest, from_middle) = self.sees(edges(source, id)) else {
                    continue;
                };
                if longest > enough && id.zoom < source.deepest && chosen.len() + finer.len() < MOST_IN_ONE_VIEW {
                    finer.extend(children(id));
                } else {
                    chosen.push((from_middle, id));
                }
            }
            level = finer;
        }
        chosen.sort_by(|a, b| a.0.total_cmp(&b.0));
        chosen.into_iter().map(|(_, id)| id).collect()
    }
}

fn children(MapTileId { zoom, x, y }: MapTileId) -> [MapTileId; 4] {
    [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(east, south)| MapTileId { zoom: zoom + 1, x: x * 2 + east, y: y * 2 + south })
}

fn above(MapTileId { zoom, x, y }: MapTileId, levels: u8) -> Option<MapTileId> {
    Some(MapTileId { zoom: zoom.checked_sub(levels)?, x: x >> levels, y: y >> levels })
}

struct Ground<'a> {
    source: &'a MapSource,
    tiles: BTreeMap<MapTileId, DecodedImage>,
    levels_finest_first: Vec<u8>,
    range: Option<(f64, f64)>,
    elsewhere: f64,
}

#[derive(Default)]
struct Laid {
    on: Vec<(MapTileId, Arc<Vec<u8>>)>,
    cells: usize,
    heights: HashMap<[u64; 4], Arc<Heights>>,
}

impl Laid {
    fn lay_on(&mut self, ground: &Ground, cells: usize) {
        let is_the_same = self.cells == cells
            && self.on.len() == ground.tiles.len()
            && self.on.iter().zip(&ground.tiles).all(|((id, pixels), (now, tile))| id == now && Arc::ptr_eq(pixels, &tile.pixels));
        if !is_the_same {
            let on = ground.tiles.iter().map(|(id, tile)| (*id, tile.pixels.clone())).collect();
            *self = Self { on, cells, heights: HashMap::new() };
        }
    }

    fn under(&mut self, ground: &Ground, north_west: [f64; 2], south_east: [f64; 2]) -> Arc<Heights> {
        let place = [north_west, south_east].concat();
        let place = std::array::from_fn(|i| place[i].to_bits());
        let cells = self.cells;
        self.heights.entry(place).or_insert_with(|| Arc::new(ground.under(north_west, south_east, cells))).clone()
    }
}

struct Looked<T> {
    found: T,
    lacking: Vec<MapTileId>,
}

impl<'a> Ground<'a> {
    fn of(view: &View, source: &'a MapSource, pictures: &mut Pictures) -> Looked<Self> {
        let mut tiles = BTreeMap::new();
        let (mut lacking, mut lacking_above) = (Vec::new(), Vec::new());
        for id in view.tiles(source, PIXELS_FOR_ONE_HEIGHT) {
            match pictures.find(&source.id, id) {
                Found::Picture(heights) => {
                    tiles.insert(id, heights);
                    continue;
                }
                Found::Lacking => {
                    lacking.push(id);
                    pictures.ask_first_above(source, id, &mut lacking_above);
                }
                Found::OnItsWay | Found::Nothing => {}
            }
            let coarser = (1..=id.zoom).filter_map(|levels| above(id, levels)).find_map(|coarse| match pictures.find(&source.id, coarse) {
                Found::Picture(heights) => Some((coarse, heights)),
                _ => None,
            });
            tiles.extend(coarser);
        }
        lacking_above.append(&mut lacking);
        lacking_above.truncate(MAX_MAP_TILES);
        let mut levels_finest_first: Vec<u8> = tiles.keys().rev().map(|id| id.zoom).collect();
        levels_finest_first.dedup();
        let mut ground = Self { source, tiles, levels_finest_first, range: None, elsewhere: view.lowest };
        ground.range = ground.lowest_and_highest();
        if let Some((lowest, highest)) = ground.range {
            ground.elsewhere = (lowest + highest) / 2.0;
        }
        Looked { found: ground, lacking: lacking_above }
    }

    fn lowest_and_highest(&self) -> Option<(f64, f64)> {
        const APART: usize = 8;
        let sampled = self.tiles.values().flat_map(|tile| {
            let (width, height) = (tile.width as usize, tile.height as usize);
            (0..height).step_by(APART).flat_map(move |row| (0..width).step_by(APART).filter_map(move |column| pixel_height(tile, column, row)))
        });
        sampled.fold(None, |range, height| match range {
            Some((low, high)) => Some((height.min(low), height.max(high))),
            None => Some((height, height)),
        })
        .map(|(low, high): (f64, f64)| (low * self.source.metre, high * self.source.metre))
    }

    fn at(&self, x: f64, y: f64) -> f64 {
        const ON_AN_EDGE: f64 = 1e-6;
        let across = [(x - self.source.north_west[0]) / self.source.side, (self.source.north_west[1] - y) / self.source.side];
        let height = self.levels_finest_first.iter().find_map(|&zoom| {
            let [column, row] = across.map(|part| part * f64::from(zoom).exp2());
            [(ON_AN_EDGE, ON_AN_EDGE), (-ON_AN_EDGE, ON_AN_EDGE), (ON_AN_EDGE, -ON_AN_EDGE), (-ON_AN_EDGE, -ON_AN_EDGE)].into_iter().find_map(|(right, down)| {
                let id = MapTileId { zoom, x: (column + right).floor() as u32, y: (row + down).floor() as u32 };
                height_in(self.tiles.get(&id)?, column - f64::from(id.x), row - f64::from(id.y))
            })
        });
        height.map_or(self.elsewhere, |metres| metres * self.source.metre)
    }

    fn under(&self, [west, north]: [f64; 2], [east, south]: [f64; 2], cells: usize) -> Heights {
        let part = |step: usize| step as f64 / cells as f64;
        let row = |row: usize| (0..=cells).map(move |column| self.at(west + (east - west) * part(column), north + (south - north) * part(row)));
        Heights { cells, at_corners: (0..=cells).flat_map(row).collect() }
    }
}

fn pixel_height(tile: &DecodedImage, column: usize, row: usize) -> Option<f64> {
    let at = (row * tile.width as usize + column) * 4;
    let [red, green, blue, seen] = *tile.pixels.get(at..at + 4)? else { return None };
    (seen > 0).then(|| f64::from(red) * 256.0 + f64::from(green) + f64::from(blue) / 256.0 - 32768.0)
}

fn height_in(tile: &DecodedImage, across: f64, down: f64) -> Option<f64> {
    let place = |part: f64, size: u32| {
        let at = (part * f64::from(size) - 0.5).clamp(0.0, f64::from(size - 1));
        (at.floor() as usize, (at.floor() as usize + 1).min(size as usize - 1), at.fract())
    };
    let ((west, east, to_east), (north, south, to_south)) = (place(across, tile.width), place(down, tile.height));
    let along = |row: usize| Some(pixel_height(tile, west, row)? * (1.0 - to_east) + pixel_height(tile, east, row)? * to_east);
    match (along(north), along(south)) {
        (Some(upper), Some(lower)) => Some(upper * (1.0 - to_south) + lower * to_south),
        _ => pixel_height(tile, if to_east < 0.5 { west } else { east }, if to_south < 0.5 { north } else { south }),
    }
}

impl MapInView {
    fn of(view: &View, source: &MapSource, ground: Option<&Ground>, laid: &mut Laid, pictures: &mut Pictures) -> Looked<Self> {
        let mut shown: BTreeMap<MapTileId, DecodedImage> = BTreeMap::new();
        let (mut lacking, mut lacking_above) = (Vec::new(), Vec::new());
        for id in view.tiles(source, 1.0) {
            match pictures.find(&source.id, id) {
                Found::Picture(picture) => {
                    shown.insert(id, picture);
                    continue;
                }
                Found::Lacking => {
                    lacking.push(id);
                    pictures.ask_first_above(source, id, &mut lacking_above);
                }
                Found::OnItsWay | Found::Nothing => {}
            }
            let coarser = (1..=id.zoom).filter_map(|levels| above(id, levels)).find_map(|coarse| match pictures.find(&source.id, coarse) {
                Found::Picture(picture) => Some((coarse, picture)),
                _ => None,
            });
            shown.extend(coarser);
            let mut finer = children(id).to_vec();
            for _ in 0..LEVELS_SHOWN_BELOW {
                let mut still_finer = Vec::new();
                for id in finer {
                    match pictures.find(&source.id, id) {
                        Found::Picture(picture) => {
                            shown.insert(id, picture);
                        }
                        _ => still_finer.extend(children(id)),
                    }
                }
                finer = still_finer;
            }
        }
        let looking = view.looking();
        let cells = if shown.len() > MANY_TILES { CELLS_ALONG_A_TILE_AMONG_MANY } else { CELLS_ALONG_A_TILE };
        if let Some(ground) = ground {
            laid.lay_on(ground, cells);
        }
        let flat = Arc::new(Heights::flat(view.lowest));
        let mut placed: Vec<(u8, f64, PlacedPicture)> = shown
            .into_iter()
            .map(|(id, picture)| {
                let (north_west, south_east) = edges(source, id);
                let heights = ground.map_or_else(|| flat.clone(), |ground| laid.under(ground, north_west, south_east));
                let away = (north_west[0] + south_east[0]) * looking.x + (north_west[1] + south_east[1]) * looking.y;
                (id.zoom, away, PlacedPicture { picture, north_west, south_east, heights })
            })
            .collect();
        placed.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
        let map = Self {
            pictures: placed.into_iter().map(|(_, _, picture)| picture).collect(),
            opacity: source.opacity,
            behind: view.behind,
            looking: [looking.x, looking.y],
        };
        lacking_above.append(&mut lacking);
        lacking_above.truncate(MAX_MAP_TILES);
        Looked { found: map, lacking: lacking_above }
    }

    pub(in crate::scene) fn hash_into(&self, hasher: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        self.opacity.to_bits().hash(hasher);
        self.behind.map(f32::to_bits).hash(hasher);
        for placed in &self.pictures {
            (Arc::as_ptr(&placed.picture.pixels) as usize).hash(hasher);
            placed.north_west.map(f64::to_bits).hash(hasher);
            placed.heights.at_corners.iter().for_each(|height| height.to_bits().hash(hasher));
        }
    }
}

impl Scene {
    pub fn geo_map_mode(&self) -> GeoMapMode {
        if self.session.current_layout != "Model" {
            return self.session.active_viewport.map_or(GeoMapMode::OFF, |viewport| self.geo_map_mode_of(viewport));
        }
        let tiles = self.view_state.model_tiles.borrow();
        let active = self.view_state.active_model_tile.get().min(tiles.len().saturating_sub(1));
        tiles.get(active).map_or(GeoMapMode::OFF, |tile| tile.geo_map)
    }

    pub fn set_geo_map_mode(&mut self, mode: GeoMapMode) -> bool {
        if self.session.current_layout != "Model" {
            let Some(viewport) = self.session.active_viewport else {
                return false;
            };
            mode.store_in_viewport(&mut self.session.document, viewport);
            self.caches.ext_dict_cache.borrow_mut().1.clear();
        } else {
            let mut tiles = self.view_state.model_tiles.borrow_mut();
            let active = self.view_state.active_model_tile.get().min(tiles.len().saturating_sub(1));
            let Some(tile) = tiles.get_mut(active) else {
                return false;
            };
            tile.geo_map = mode;
        }
        true
    }

    fn geo_map_mode_of(&self, viewport: Handle) -> GeoMapMode {
        match self.extension_dictionary_cached(viewport) {
            Some(_) => GeoMapMode::of_viewport(&self.session.document, viewport),
            None => GeoMapMode::OFF,
        }
    }

    fn geo_map_modes_on_screen(&self) -> Vec<GeoMapMode> {
        if self.live_map.sources.is_empty() {
            return Vec::new();
        }
        if self.session.current_layout == "Model" {
            return self.view_state.model_tiles.borrow().iter().map(|tile| tile.geo_map).collect();
        }
        self.paper_viewport_handles().2.iter().map(|viewport| self.geo_map_mode_of(*viewport)).collect()
    }

    pub fn shows_a_live_map(&self) -> bool {
        self.geo_map_modes_on_screen().into_iter().any(|mode| self.live_map.source(mode).is_some())
    }

    pub fn live_map_notice(&self) -> Option<MapNotice> {
        let mut notice = MapNotice::default();
        let mut told = HashSet::new();
        for source in self.geo_map_modes_on_screen().into_iter().filter_map(|mode| self.live_map.source(mode)) {
            if told.insert(source.id.as_str()) {
                notice.credits.push(source.credit.clone());
                notice.troubles.extend(pictures().troubles.get(&source.id).cloned());
            }
        }
        (!told.is_empty()).then_some(notice)
    }

    pub(in crate::scene) fn live_map_behind(&self, instance: &ViewportInstance) -> Option<&MapSource> {
        if instance.paper_sheet || self.live_map.sources.is_empty() {
            return None;
        }
        let mode = match instance.tile_idx {
            Some(tile) => self.view_state.model_tiles.borrow().get(tile)?.geo_map,
            None => self.geo_map_mode_of(instance.handle),
        };
        self.live_map.source(mode)
    }

    pub(in crate::scene) fn map_in_view(
        &self,
        instance: &ViewportInstance,
        uniforms: &Uniforms,
    ) -> Option<Arc<MapInView>> {
        let source = self.live_map_behind(instance)?;
        let scale = super::view::render::device_scale();
        let [red, green, blue, _] = self.current_bg();
        let design_height = self.geo_data().map_or(0.0, |geo| geo.design_point.z);
        let mut view = View {
            eye: uniforms.eye(),
            projection: uniforms.view_rot,
            pixels: uniforms.viewport_size.map(|side| side * scale),
            behind: [red, green, blue],
            lowest: design_height,
            highest: design_height,
        };
        let mut pictures = pictures();
        pictures.clock += 1;
        let ground = self.live_map.ground().filter(|_| !view.is_straight_from_above()).map(|ground| Ground::of(&view, ground, &mut pictures));
        if let Some((lowest, highest)) = ground.as_ref().and_then(|ground| ground.found.range) {
            (view.lowest, view.highest) = (lowest, highest);
        }
        let map = MapInView::of(&view, source, ground.as_ref().map(|ground| &ground.found), &mut self.live_map.laid.borrow_mut(), &mut pictures);
        drop(pictures);
        let mut told = self.live_map.lacking.borrow_mut();
        let told = told.get_or_insert_default();
        let heights = ground.map(|ground| (ground.found.source.id.clone(), ground.lacking));
        for (source, lacking) in [(source.id.clone(), map.lacking)].into_iter().chain(heights) {
            let all = told.entry(source).or_default();
            all.extend(lacking);
            let mut seen = HashSet::new();
            all.retain(|id| seen.insert(*id));
        }
        Some(Arc::new(map.found))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: MapTileId = MapTileId { zoom: 0, x: 0, y: 0 };

    fn source(kind: MapKind, deepest: u8) -> MapSource {
        MapSource {
            id: format!("{kind:?}"),
            kind,
            name: String::new(),
            credit: String::new(),
            north_west: [0.0, 1000.0],
            side: 1000.0,
            tile_pixels: 256,
            deepest,
            opacity: 1.0,
            metre: 1.0,
        }
    }

    fn view(looking_from: DVec3) -> View {
        let eye = DVec3::new(500.0, 500.0, 0.0) + looking_from * 5000.0;
        let northward = if looking_from.x == 0.0 { DVec3::Y } else { DVec3::Z };
        let right = northward.cross(looking_from).normalize() / 500.0;
        let up = looking_from.cross(right);
        let [right, up] = [right, up].map(|row| row.as_vec3().extend(0.0));
        let projection = Mat4::from_cols(right, up, Vec4::ZERO, Vec4::W).transpose();
        View { eye, projection, pixels: [512.0, 512.0], lowest: 0.0, highest: 0.0, behind: [0.0; 3] }
    }

    fn arrive(pictures: &mut Pictures, source: &MapSource, id: MapTileId, pixel: impl Fn(u32) -> [u8; 4]) {
        let pixels = (0..64 * 64).flat_map(|at| pixel(at % 64)).collect();
        let picture = DecodedImage { pixels: Arc::new(pixels), width: 64, height: 64, source_width: 64, source_height: 64 };
        let kept = Kept { encoded: Arc::new(vec![1]), picture: Some(picture), ..Kept::default() };
        pictures.kept.entry(source.id.as_str().into()).or_default().insert(id, kept);
    }

    #[test]
    fn a_coarse_picture_stays_until_the_sharp_ones_are_there() {
        let (view, source, mut pictures) = (view(DVec3::Z), source(MapKind::Aerial, 1), Pictures::default());
        let corners = |map: &MapInView| map.pictures.iter().map(|placed| (placed.north_west, placed.south_east)).collect::<Vec<_>>();
        arrive(&mut pictures, &source, WHOLE, |_| [9, 9, 9, 255]);
        let blurred = MapInView::of(&view, &source, None, &mut Laid::default(), &mut pictures);
        assert_eq!(corners(&blurred.found), [([0.0, 1000.0], [1000.0, 0.0])]);
        assert_eq!(blurred.lacking.len(), 4, "{:?}", blurred.lacking);

        for id in children(WHOLE) {
            arrive(&mut pictures, &source, id, |_| [9, 9, 9, 255]);
        }
        let sharp = MapInView::of(&view, &source, None, &mut Laid::default(), &mut pictures);
        assert!(sharp.lacking.is_empty());
        assert_eq!(corners(&sharp.found).len(), 4);
        assert!(corners(&sharp.found).contains(&([500.0, 500.0], [1000.0, 0.0])));
    }

    #[test]
    fn a_picture_too_large_for_a_tile_is_refused() {
        let png = |side: u32| {
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::RgbaImage::new(side, 1).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
            bytes.into_inner()
        };
        assert!(decode(&png(LONGEST_TILE_SIDE)).is_some());
        assert!(decode(&png(LONGEST_TILE_SIDE + 1)).is_none());
    }

    #[test]
    fn in_a_view_from_aside_the_map_lies_on_the_ground() {
        let aside = view(DVec3::new(-1.0, 0.0, 1.0).normalize());
        assert!(!aside.is_straight_from_above() && view(DVec3::Z).is_straight_from_above());
        let (map, ground, mut pictures) = (source(MapKind::Aerial, 0), source(MapKind::Ground, 0), Pictures::default());
        arrive(&mut pictures, &map, WHOLE, |_| [9, 9, 9, 255]);
        arrive(&mut pictures, &ground, WHOLE, |column| [128, if column < 32 { 10 } else { 60 }, 128, 255]);
        let ground = Ground::of(&aside, &ground, &mut pictures).found;
        let map = MapInView::of(&aside, &map, Some(&ground), &mut Laid::default(), &mut pictures).found;
        let heights = &map.pictures[0].heights;
        assert_eq!((heights.at_corners.first(), heights.at_corners.last()), (Some(&10.5), Some(&60.5)));
    }
}
