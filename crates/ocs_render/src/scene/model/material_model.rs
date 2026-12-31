use document::objects::{Material, MaterialColor, MaterialMap, ObjectType};
use document::xdata::XDataValue;
use document::{Document, EntityType, Handle};
use std::path::Path;
use std::sync::Arc;

/// Render-ready subset of an AcDbMaterial.
///
/// The complete decoded object stays authoritative in `Document`; this
/// compact copy travels with a tessellated mesh so the GPU path does not need
/// to look back into the document. Map metadata is retained even when the
/// referenced image cannot be resolved, allowing a later texture upload to
/// replace the colour fallback without re-tessellating the solid.
#[derive(Clone, Debug)]
pub struct MeshMaterial {
    pub handle: Option<Handle>,
    pub name: String,
    pub description: String,
    pub diffuse: [f32; 4],
    /// The diffuse colour is the object's own (no colour of its own stored):
    /// a block child taking an inherited material keeps its own colour.
    pub diffuse_by_object: bool,
    /// How opaque the material itself is, 0 to 1. `diffuse` carries it times
    /// the object's own.
    pub opacity: f32,
    pub ambient: [f32; 3],
    pub specular: [f32; 3],
    pub gloss: f32,
    pub reflectivity: f32,
    pub self_illumination: f32,
    pub translucence: f32,
    pub refraction_index: f32,
    pub luminance: f32,
    pub two_sided: bool,
    pub illumination_model: i32,
    pub channel_flags: i32,
    pub mode: i32,
    pub indirect_bump_scale: f32,
    pub reflectance_scale: f32,
    pub transmittance_scale: f32,
    pub luminance_mode: i16,
    pub normal_map_method: i16,
    pub normal_map_strength: f32,
    pub is_anonymous: bool,
    pub global_illumination: i16,
    pub final_gather: i16,
    pub color_bleed_scale: f32,
    pub advanced_data_present: bool,
    pub mapper: Option<MeshMaterialMapper>,
    pub diffuse_map: MeshTextureMap,
    pub specular_map: MeshTextureMap,
    pub reflection_map: MeshTextureMap,
    pub opacity_map: MeshTextureMap,
    pub bump_map: MeshTextureMap,
    pub refraction_map: MeshTextureMap,
    pub normal_map: MeshTextureMap,
}

#[derive(Clone, Copy, Debug)]
pub struct MeshMaterialMapper {
    pub origin: [f64; 3],
    pub inverse_basis: [[f64; 3]; 3],
    pub normal_basis: [[f64; 3]; 3],
}

impl MeshMaterialMapper {
    pub fn map_position(&self, high: [f32; 3], low: [f32; 3]) -> [f32; 3] {
        let point = [
            high[0] as f64 + low[0] as f64 - self.origin[0],
            high[1] as f64 + low[1] as f64 - self.origin[1],
            high[2] as f64 + low[2] as f64 - self.origin[2],
        ];
        [
            (self.inverse_basis[0][0] * point[0]
                + self.inverse_basis[0][1] * point[1]
                + self.inverse_basis[0][2] * point[2]) as f32,
            (self.inverse_basis[1][0] * point[0]
                + self.inverse_basis[1][1] * point[1]
                + self.inverse_basis[1][2] * point[2]) as f32,
            (self.inverse_basis[2][0] * point[0]
                + self.inverse_basis[2][1] * point[1]
                + self.inverse_basis[2][2] * point[2]) as f32,
        ]
    }

    pub fn map_normal(&self, normal: [f32; 3]) -> [f32; 3] {
        let mapped = [
            self.normal_basis[0][0] * normal[0] as f64
                + self.normal_basis[0][1] * normal[1] as f64
                + self.normal_basis[0][2] * normal[2] as f64,
            self.normal_basis[1][0] * normal[0] as f64
                + self.normal_basis[1][1] * normal[1] as f64
                + self.normal_basis[1][2] * normal[2] as f64,
            self.normal_basis[2][0] * normal[0] as f64
                + self.normal_basis[2][1] * normal[1] as f64
                + self.normal_basis[2][2] * normal[2] as f64,
        ];
        let length = (mapped[0] * mapped[0] + mapped[1] * mapped[1] + mapped[2] * mapped[2]).sqrt();
        if length > f64::EPSILON {
            [
                (mapped[0] / length) as f32,
                (mapped[1] / length) as f32,
                (mapped[2] / length) as f32,
            ]
        } else {
            normal
        }
    }

    pub fn map_bounds(&self, bounds: [f32; 6]) -> [f32; 6] {
        let mut mapped = [
            f32::INFINITY,
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];
        for x in [bounds[0], bounds[3]] {
            for y in [bounds[1], bounds[4]] {
                for z in [bounds[2], bounds[5]] {
                    let point = self.map_position([x, y, z], [0.0; 3]);
                    for axis in 0..3 {
                        mapped[axis] = mapped[axis].min(point[axis]);
                        mapped[axis + 3] = mapped[axis + 3].max(point[axis]);
                    }
                }
            }
        }
        mapped
    }
}

#[derive(Clone, Debug)]
pub struct MeshTextureMap {
    pub blend_factor: f32,
    pub projection: u8,
    pub tiling: u8,
    pub auto_transform: u8,
    pub transform: [f32; 16],
    pub source: u8,
    pub file_name: String,
    pub procedural: bool,
    pub image: Option<Arc<MaterialImage>>,
}

#[derive(Clone, Debug)]
pub struct MaterialImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
    pub path: String,
}

impl Default for MeshTextureMap {
    fn default() -> Self {
        let mut transform = [0.0; 16];
        transform[0] = 1.0;
        transform[5] = 1.0;
        transform[10] = 1.0;
        transform[15] = 1.0;
        Self {
            blend_factor: 1.0,
            projection: 2,
            tiling: 1,
            auto_transform: 1,
            transform,
            source: 0,
            file_name: String::new(),
            procedural: false,
            image: None,
        }
    }
}

impl MeshTextureMap {
    fn from_dwg(map: &MaterialMap, base_dir: Option<&Path>) -> Self {
        let mut transform = [0.0; 16];
        for (dst, src) in transform.iter_mut().zip(map.transform) {
            *dst = src as f32;
        }
        Self {
            blend_factor: map.blend_factor.clamp(0.0, 1.0) as f32,
            projection: map.projection,
            tiling: map.tiling,
            auto_transform: map.auto_transform,
            transform,
            source: map.source,
            file_name: map.file_name.clone(),
            procedural: map.texture.is_some(),
            image: load_map_image(map, base_dir).or_else(|| procedural_map_image(map)),
        }
    }

    pub fn has_content(&self) -> bool {
        // A procedural texture counts whatever the native source says: a
        // checker asset attaches its texture without rewriting the source.
        (self.source == 1 && !self.file_name.trim().is_empty()) || self.procedural
    }
}

impl MeshMaterial {
    pub fn entity_color(color: [f32; 4]) -> Self {
        Self {
            handle: None,
            name: String::new(),
            description: String::new(),
            diffuse: color,
            diffuse_by_object: true,
            opacity: 1.0,
            ambient: [color[0], color[1], color[2]],
            // A dull, broad highlight: an object's colour is not a polished
            // material.
            specular: [0.03; 3],
            gloss: 0.25,
            reflectivity: 0.0,
            self_illumination: 0.0,
            translucence: 0.0,
            refraction_index: 1.0,
            luminance: 0.0,
            two_sided: true,
            illumination_model: 0,
            channel_flags: 127,
            mode: 0,
            indirect_bump_scale: 1.0,
            reflectance_scale: 1.0,
            transmittance_scale: 1.0,
            luminance_mode: 0,
            normal_map_method: 0,
            normal_map_strength: 1.0,
            is_anonymous: false,
            global_illumination: 0,
            final_gather: 0,
            color_bleed_scale: 1.0,
            advanced_data_present: false,
            mapper: None,
            diffuse_map: MeshTextureMap::default(),
            specular_map: MeshTextureMap::default(),
            reflection_map: MeshTextureMap::default(),
            opacity_map: MeshTextureMap::default(),
            bump_map: MeshTextureMap::default(),
            refraction_map: MeshTextureMap::default(),
            normal_map: MeshTextureMap::default(),
        }
    }

    fn from_dwg(
        handle: Handle,
        material: &Material,
        entity_color: [f32; 4],
        base_dir: Option<&Path>,
    ) -> Self {
        let diffuse_map = MeshTextureMap::from_dwg(&material.diffuse_map, base_dir);
        let specular_map = MeshTextureMap::from_dwg(&material.specular_map, base_dir);
        let reflection_map = MeshTextureMap::from_dwg(&material.reflection_map, base_dir);
        let opacity_map = MeshTextureMap::from_dwg(&material.opacity_map, base_dir);
        let bump_map = MeshTextureMap::from_dwg(&material.bump_map, base_dir);
        let refraction_map = MeshTextureMap::from_dwg(&material.refraction_map, base_dir);
        let normal_map = MeshTextureMap::from_dwg(&material.normal_map, base_dir);
        // The stored diffuse component remains authoritative when an external
        // image is unavailable. Replacing it with the entity colour would lose
        // a decoded material value and make the result depend on a guess about
        // the missing asset's intended appearance.
        let diffuse = material_color(&material.diffuse_color, entity_color);
        let ambient = material_color(&material.ambient_color, entity_color);
        // Without its own specular colour a material gets a soft sheen, not a
        // white hotspot.
        let specular = material_color(&material.specular_color, [0.2, 0.2, 0.2, 1.0]);
        let opacity = material.opacity_percent.clamp(0.0, 1.0) as f32;
        Self {
            handle: Some(handle),
            name: material.name.clone(),
            description: material.description.clone(),
            diffuse: [
                diffuse[0],
                diffuse[1],
                diffuse[2],
                entity_color[3] * opacity,
            ],
            diffuse_by_object: material.diffuse_color.flag != 1
                || material.diffuse_color.rgb.is_none(),
            opacity,
            ambient: [ambient[0], ambient[1], ambient[2]],
            specular: [specular[0], specular[1], specular[2]],
            gloss: material.specular_gloss_factor.clamp(0.0, 1.0) as f32,
            reflectivity: material.reflectivity.clamp(0.0, 1.0) as f32,
            self_illumination: material.self_illumination.clamp(0.0, 1.0) as f32,
            translucence: material.translucence.clamp(0.0, 1.0) as f32,
            refraction_index: material.refraction_index.max(0.0) as f32,
            luminance: material.luminance.max(0.0) as f32,
            two_sided: material.two_sided_material,
            illumination_model: material.illumination_model,
            channel_flags: material.channel_flags,
            mode: material.mode,
            indirect_bump_scale: material.indirect_bump_scale as f32,
            reflectance_scale: material.reflectance_scale as f32,
            transmittance_scale: material.transmittance_scale as f32,
            luminance_mode: material.luminance_mode,
            normal_map_method: material.normal_map_method,
            normal_map_strength: material.normal_map_strength.max(0.0) as f32,
            is_anonymous: material.is_anonymous,
            global_illumination: material.global_illumination,
            final_gather: material.final_gather,
            color_bleed_scale: material.color_bleed_scale as f32,
            advanced_data_present: material.advanced_data_present,
            mapper: None,
            diffuse_map,
            specular_map,
            reflection_map,
            opacity_map,
            bump_map,
            refraction_map,
            normal_map,
        }
    }

    pub fn apply_to(&self, set: &mut super::mesh_model::MeshLodSet) {
        // The material colours the faces; the edges keep the object's colour.
        if set.edge_color.is_none() {
            set.edge_color = set.display_color();
        }
        if set.instance_source.is_some() {
            set.instance_color = Some(self.diffuse);
        } else {
            for lod in &mut set.lods {
                lod.color = self.diffuse;
            }
        }
        set.material = Some(self.clone());
    }

    pub fn apply_to_with_face_overrides(
        &self,
        set: &mut super::mesh_model::MeshLodSet,
        document: &Document,
        base_dir: Option<&Path>,
    ) {
        self.apply_to(set);
        set.face_materials.clear();
        let handles: rustc_hash::FxHashSet<Handle> = set
            .geometry_lods()
            .iter()
            .flat_map(|lod| lod.triangle_material_handles.iter().flatten().copied())
            .collect();
        for handle in handles {
            let material = resolve_material_handle_with_base(document, handle, self, base_dir);
            set.face_materials.insert(handle, material);
        }
    }
}

fn material_color(value: &MaterialColor, current: [f32; 4]) -> [f32; 4] {
    let base = if value.flag == 1 {
        value.rgb.map_or(current, |packed| {
            let packed = packed as u32;
            [
                ((packed >> 16) & 0xff) as f32 / 255.0,
                ((packed >> 8) & 0xff) as f32 / 255.0,
                (packed & 0xff) as f32 / 255.0,
                current[3],
            ]
        })
    } else {
        current
    };
    let factor = value.factor.clamp(0.0, 1.0) as f32;
    [
        base[0] * factor,
        base[1] * factor,
        base[2] * factor,
        base[3],
    ]
}

fn procedural_map_image(map: &MaterialMap) -> Option<Arc<MaterialImage>> {
    let texture = map.texture.as_ref()?;
    let color1 = material_color(&texture.color1, [0.2, 0.2, 0.2, 1.0]);
    let color2 = material_color(&texture.color2, [0.8, 0.8, 0.8, 1.0]);
    let size = 64u32;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let color = if (x < size / 2) == (y < size / 2) {
                color1
            } else {
                color2
            };
            rgba.extend(color.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
    Some(Arc::new(MaterialImage {
        width: size,
        height: size,
        rgba: Arc::new(rgba),
        path: format!("procedural:{}", texture.mode),
    }))
}

/// Resolve an entity's effective material using AcDbEntity's material flags.
///
/// `by_block` supplies the enclosing INSERT's material for a block child.
/// Outside a block a ByBlock material has no owner source and falls back to
/// the entity colour, matching the existing ByBlock colour behaviour.
pub fn resolve_material_with_base(
    document: &Document,
    entity: &EntityType,
    entity_color: [f32; 4],
    by_block: Option<&MeshMaterial>,
    base_dir: Option<&Path>,
) -> MeshMaterial {
    let common = entity.common();
    if common.material_flags == 1 {
        let mut material = by_block
            .cloned()
            .unwrap_or_else(|| MeshMaterial::entity_color(entity_color));
        material.mapper = entity_material_mapper(entity);
        return material;
    }
    let handle = if common.material_flags == 3 {
        common.material_handle
    } else {
        document
            .layers
            .get(&common.layer)
            .map(|layer| layer.material)
            .filter(|handle| handle.is_valid())
    };
    let Some(handle) = handle else {
        return MeshMaterial::entity_color(entity_color);
    };
    let mut material = match document.objects.get(&handle) {
        Some(ObjectType::Material(material))
            if material.name.eq_ignore_ascii_case("ByLayer")
                || material.name.eq_ignore_ascii_case("ByBlock") =>
        {
            MeshMaterial::entity_color(entity_color)
        }
        Some(ObjectType::Material(material)) => {
            MeshMaterial::from_dwg(handle, material, entity_color, base_dir)
        }
        _ => MeshMaterial::entity_color(entity_color),
    };
    material.mapper = entity_material_mapper(entity);
    material
}

fn entity_material_mapper(entity: &EntityType) -> Option<MeshMaterialMapper> {
    let record = entity
        .common()
        .extended_data
        .get_record("ACAD_MATERIAL_MAPPER")?;
    let mut positions = record.values.iter().filter_map(|value| match value {
        XDataValue::Position3D(point) => Some([point.x, point.y, point.z]),
        _ => None,
    });
    let origin = positions.next()?;
    let x = positions.next()?;
    let y = positions.next()?;
    let z = positions.next()?;
    let basis = glam::DMat3::from_cols(
        glam::DVec3::from_array([x[0] - origin[0], x[1] - origin[1], x[2] - origin[2]]),
        glam::DVec3::from_array([y[0] - origin[0], y[1] - origin[1], y[2] - origin[2]]),
        glam::DVec3::from_array([z[0] - origin[0], z[1] - origin[1], z[2] - origin[2]]),
    );
    if basis.determinant().abs() <= f64::EPSILON {
        return None;
    }
    let inverse = basis.inverse().to_cols_array();
    Some(MeshMaterialMapper {
        origin,
        inverse_basis: [
            [inverse[0], inverse[3], inverse[6]],
            [inverse[1], inverse[4], inverse[7]],
            [inverse[2], inverse[5], inverse[8]],
        ],
        normal_basis: [
            [x[0] - origin[0], x[1] - origin[1], x[2] - origin[2]],
            [y[0] - origin[0], y[1] - origin[1], y[2] - origin[2]],
            [z[0] - origin[0], z[1] - origin[1], z[2] - origin[2]],
        ],
    })
}

pub fn resolve_layer_material_with_base(
    document: &Document,
    layer_name: &str,
    layer_color: [f32; 4],
    base_dir: Option<&Path>,
) -> MeshMaterial {
    let handle = document
        .layers
        .get(layer_name)
        .map(|layer| layer.material)
        .filter(|handle| handle.is_valid());
    match handle.and_then(|handle| document.objects.get(&handle).map(|object| (handle, object))) {
        Some((_, ObjectType::Material(material)))
            if material.name.eq_ignore_ascii_case("ByLayer")
                || material.name.eq_ignore_ascii_case("ByBlock") =>
        {
            MeshMaterial::entity_color(layer_color)
        }
        Some((handle, ObjectType::Material(material))) => {
            MeshMaterial::from_dwg(handle, material, layer_color, base_dir)
        }
        _ => MeshMaterial::entity_color(layer_color),
    }
}

pub fn resolve_material_handle_with_base(
    document: &Document,
    handle: Handle,
    fallback: &MeshMaterial,
    base_dir: Option<&Path>,
) -> MeshMaterial {
    match document.objects.get(&handle) {
        Some(ObjectType::Material(material)) if material.name.eq_ignore_ascii_case("ByLayer") => {
            fallback.clone()
        }
        Some(ObjectType::Material(material)) if material.name.eq_ignore_ascii_case("ByBlock") => {
            fallback.clone()
        }
        Some(ObjectType::Material(material)) => {
            let mut material = MeshMaterial::from_dwg(handle, material, fallback.diffuse, base_dir);
            material.mapper = fallback.mapper;
            material
        }
        _ => fallback.clone(),
    }
}

/// Decoded material textures are resident for the whole process lifetime;
/// past the budget the least recently used ones are dropped and re-decoded
/// on demand. Tunable with `OCS_MATERIAL_CACHE_MB`.
#[cfg(not(target_arch = "wasm32"))]
fn material_cache_budget_bytes() -> usize {
    const DEFAULT_MIB: usize = 64;
    std::env::var("OCS_MATERIAL_CACHE_MB")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(DEFAULT_MIB)
        .saturating_mul(1024 * 1024)
}

#[cfg(not(target_arch = "wasm32"))]
fn load_map_image(map: &MaterialMap, base_dir: Option<&Path>) -> Option<Arc<MaterialImage>> {
    use super::pdf_raster::BudgetedRasterCache;
    use std::path::PathBuf;
    use std::sync::{Mutex, OnceLock};

    static CACHE: OnceLock<Mutex<BudgetedRasterCache<PathBuf, Option<Arc<MaterialImage>>>>> =
        OnceLock::new();

    if map.source != 1 || map.file_name.trim().is_empty() {
        return None;
    }
    let normalized = map.file_name.trim().replace('\\', "/");
    let source = PathBuf::from(&normalized);
    let mut candidates = Vec::with_capacity(4);
    let allowed = crate::servers::allowed(&normalized);
    if source.is_absolute() && allowed {
        candidates.push(source.clone());
    }
    if let Some(base) = base_dir {
        if allowed {
            candidates.push(base.join(&source));
        }
        if let Some(name) = source.file_name() {
            candidates.push(base.join(name));
            for folder in ["Textures", "textures", "Materials", "materials"] {
                candidates.push(base.join(folder).join(name));
            }
        }
    }
    let path = candidates.into_iter().find(|path| path.is_file())?;
    let path = path.canonicalize().unwrap_or(path);
    let cache = CACHE.get_or_init(|| Mutex::new(BudgetedRasterCache::new()));
    if let Some(hit) = cache.lock().ok()?.get(&path) {
        return hit;
    }
    let loaded = std::fs::read(&path)
        .ok()
        .and_then(|bytes| image::load_from_memory(&bytes).ok())
        .map(|image| {
            let rgba = image.to_rgba8();
            Arc::new(MaterialImage {
                width: rgba.width(),
                height: rgba.height(),
                rgba: Arc::new(rgba.into_raw()),
                path: path.to_string_lossy().into_owned(),
            })
        });
    // The pixel buffer dominates; per-entry Arc/struct overhead is left uncharged.
    let cost = std::mem::size_of::<MaterialImage>()
        + path.as_os_str().len()
        + loaded.as_ref().map_or(0, |image| image.rgba.capacity());
    let budget = material_cache_budget_bytes();
    if cost <= budget {
        cache
            .lock()
            .ok()?
            .insert_with_budget(path, loaded.clone(), cost, budget);
    }
    loaded
}

#[cfg(target_arch = "wasm32")]
fn load_map_image(_map: &MaterialMap, _base_dir: Option<&Path>) -> Option<Arc<MaterialImage>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::Line;
    use document::objects::MaterialTexture;
    use document::types::Vector3;
    use document::xdata::{ExtendedDataRecord, XDataValue};

    #[test]
    fn procedural_checker_is_one_repeatable_two_by_two_tile() {
        let map = MaterialMap {
            texture: Some(MaterialTexture {
                color1: MaterialColor {
                    flag: 1,
                    factor: 1.0,
                    rgb: Some(0xFF0000),
                },
                color2: MaterialColor {
                    flag: 1,
                    factor: 1.0,
                    rgb: Some(0x00FF00),
                },
                ..MaterialTexture::default()
            }),
            ..MaterialMap::default()
        };

        let image = procedural_map_image(&map).expect("procedural image");
        let pixel = |x: usize, y: usize| &image.rgba[(y * 64 + x) * 4..][..4];
        assert_eq!(pixel(0, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(32, 0), [0, 255, 0, 255]);
        assert_eq!(pixel(0, 32), [0, 255, 0, 255]);
        assert_eq!(pixel(32, 32), [255, 0, 0, 255]);
    }

    #[test]
    fn entity_material_mapper_preserves_its_coordinate_frame() {
        let mut line = Line::new();
        let mut record = ExtendedDataRecord::new("ACAD_MATERIAL_MAPPER");
        record.values = vec![
            XDataValue::Integer16(2),
            XDataValue::Integer16(0),
            XDataValue::Integer16(0),
            XDataValue::Position3D(Vector3::new(10.0, 20.0, 30.0)),
            XDataValue::Position3D(Vector3::new(10.0, 22.0, 30.0)),
            XDataValue::Position3D(Vector3::new(7.0, 20.0, 30.0)),
            XDataValue::Position3D(Vector3::new(10.0, 20.0, 34.0)),
        ];
        line.common.extended_data.add_record(record);
        let mapper = entity_material_mapper(&EntityType::Line(line)).expect("valid mapper");

        assert_eq!(
            mapper.map_position([4.0, 22.0, 42.0], [0.0; 3]),
            [1.0, 2.0, 3.0]
        );
    }

    // ── Material texture cache byte budgets ──────────────────────────────

    /// Serialises the tests that shrink the process-wide material budget:
    /// the env override is shared by every test thread in this process.
    static MATERIAL_BUDGET_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct MaterialBudgetEnvGuard {
        previous: Option<std::ffi::OsString>,
    }

    impl MaterialBudgetEnvGuard {
        fn set(mib: &str) -> Self {
            let previous = std::env::var_os("OCS_MATERIAL_CACHE_MB");
            std::env::set_var("OCS_MATERIAL_CACHE_MB", mib);
            Self { previous }
        }
    }

    impl Drop for MaterialBudgetEnvGuard {
        fn drop(&mut self) {
            match self.previous.take() {
                Some(value) => std::env::set_var("OCS_MATERIAL_CACHE_MB", value),
                None => std::env::remove_var("OCS_MATERIAL_CACHE_MB"),
            }
        }
    }

    /// A registered 256×256 texture decodes to 256 KiB of RGBA, so a handful
    /// of distinct files passes a 1 MiB budget.
    fn budget_texture(tag: &str, side: u32) -> (MaterialMap, std::path::PathBuf) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let img = image::RgbaImage::from_fn(side, side, |x, y| {
            image::Rgba([x as u8, y as u8, 0x7f, 0xff])
        });
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("encode budget texture");
        let path = std::env::temp_dir().join(format!(
            "ocs-material-budget-{tag}-{}-{}.png",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, bytes).expect("write budget texture");
        let map = MaterialMap {
            source: 1,
            file_name: path.to_string_lossy().into_owned(),
            ..MaterialMap::default()
        };
        (map, path)
    }

    fn load_texture(map: &MaterialMap) -> Option<Arc<MaterialImage>> {
        load_map_image(map, None)
    }

    #[test]
    fn a_texture_on_a_server_loads_only_when_the_server_is_allowed() {
        let folder = tempfile::tempdir().unwrap();
        let picture = image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]));
        picture.save(folder.path().join("a.png")).unwrap();
        let Some(share) = crate::servers::for_tests::Share::of(folder.path()) else {
            return;
        };
        let map = MaterialMap {
            source: 1,
            file_name: share.path("a.png"),
            ..MaterialMap::default()
        };
        assert!(load_texture(&map).is_none());
        // The name beside the drawing needs no server.
        assert!(load_map_image(&map, Some(folder.path())).is_some());
        share.allow();
        assert!(load_texture(&map).is_some());
    }

    #[test]
    fn texture_sweep_past_budget_evicts_the_oldest() {
        let _lock = MATERIAL_BUDGET_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _budget = MaterialBudgetEnvGuard::set("1");
        let (a, pa) = budget_texture("sweep-a", 256);
        let (b, pb) = budget_texture("sweep-b", 256);
        let (c, pc) = budget_texture("sweep-c", 256);
        let (d, pd) = budget_texture("sweep-d", 256);
        let (e, pe) = budget_texture("sweep-e", 256);
        let oldest = load_texture(&a).expect("decode A");
        for map in [&b, &c, &d, &e] {
            drop(load_texture(map).expect("sweep decode"));
        }
        let again = load_texture(&a).expect("re-decode A");
        assert!(
            !Arc::ptr_eq(&oldest, &again),
            "the oldest texture must be evicted once the sweep passes the budget"
        );
        for path in [pa, pb, pc, pd, pe] {
            let _ = std::fs::remove_file(path);
        }
    }

    /// A cache hit must promote the entry: a re-touched older texture survives
    /// a sweep that evicts an untouched newer one. Two 256 KiB decodes fit the
    /// 1 MiB budget before the sweep pushes past it.
    #[test]
    fn re_touching_an_older_texture_keeps_it_cached_past_the_budget() {
        let _lock = MATERIAL_BUDGET_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _budget = MaterialBudgetEnvGuard::set("1");
        let (a, pa) = budget_texture("recency-a", 256);
        let (b, pb) = budget_texture("recency-b", 256);
        let (c, pc) = budget_texture("recency-c", 256);
        let (d, pd) = budget_texture("recency-d", 256);
        let oldest = load_texture(&a).expect("decode A");
        let middle = load_texture(&b).expect("decode B");
        let touched = load_texture(&a).expect("re-touch A");
        assert!(
            Arc::ptr_eq(&oldest, &touched),
            "re-touch reads the cached decode"
        );
        drop(touched);
        for map in [&c, &d] {
            drop(load_texture(map).expect("push decode"));
        }
        let b_again = load_texture(&b).expect("re-decode B");
        let b_cached = Arc::ptr_eq(&middle, &b_again);
        let a_again = load_texture(&a).expect("re-decode A");
        let a_cached = Arc::ptr_eq(&oldest, &a_again);
        // Recency under a shared budget: A must outlive B, not absolutely
        // survive — probing B re-inserts it and may evict A in turn.
        assert!(
            a_cached || !b_cached,
            "the re-touched texture outlives the untouched one under eviction"
        );
        for path in [pa, pb, pc, pd] {
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn recent_texture_survives_a_sweep_within_budget() {
        let _lock = MATERIAL_BUDGET_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _budget = MaterialBudgetEnvGuard::set("128");
        let (a, pa) = budget_texture("within-a", 256);
        let (b, pb) = budget_texture("within-b", 256);
        let first = load_texture(&a).expect("decode A");
        drop(load_texture(&b).expect("decode B"));
        let again = load_texture(&a).expect("re-read A");
        assert!(
            Arc::ptr_eq(&first, &again),
            "a texture within the budget stays cached across a sweep"
        );
        for path in [pa, pb] {
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn a_texture_larger_than_the_budget_is_not_retained() {
        let _lock = MATERIAL_BUDGET_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _budget = MaterialBudgetEnvGuard::set("1");
        let (big, path) = budget_texture("oversized", 1024);
        let first = load_texture(&big).expect("decode oversized");
        let again = load_texture(&big).expect("re-decode oversized");
        assert!(
            !Arc::ptr_eq(&first, &again),
            "a decode larger than the budget must not be retained"
        );
        let _ = std::fs::remove_file(path);
    }

    /// A memoised decode failure must not outlive its eviction: a corrupt file
    /// caches `None`, and once the budget sweeps that entry away a file that
    /// has since been fixed decodes instead of staying broken.
    #[test]
    fn an_evicted_decode_failure_retries_when_the_file_is_fixed() {
        let _lock = MATERIAL_BUDGET_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _budget = MaterialBudgetEnvGuard::set("1");
        let (broken, path) = budget_texture("late-arrival", 256);
        // The file exists but is not an image, so the decode fails and the
        // `None` is memoised (a missing file would never reach the cache).
        std::fs::write(&path, b"not an image").expect("write corrupt texture");
        assert!(load_texture(&broken).is_none(), "corrupt file stays None");
        for i in 0..5 {
            let (push, p) = budget_texture(&format!("late-push-{i}"), 256);
            drop(load_texture(&push).expect("push decode"));
            let _ = std::fs::remove_file(p);
        }
        let img = image::RgbaImage::from_fn(8, 8, |_, _| image::Rgba([1, 2, 3, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("encode late texture");
        std::fs::write(&path, bytes).expect("write fixed texture");
        let loaded = load_texture(&broken).expect("the evicted failure must retry");
        assert_eq!((loaded.width, loaded.height), (8, 8));
        let _ = std::fs::remove_file(path);
    }
}
