//! The bodies of chosen IFC objects: their faces, for measuring against.
//!
//! The plan lines a drawing keeps say nothing of an object's faces, so they
//! are read again from the file, openings cut. Coordinates are those of the
//! file, in metres.
//!
//! Round faces come as flat pieces. Where the file states the radius, the
//! gap between a piece and the true curve is worked out from the pieces;
//! where it does not, an object that looks round is said to.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use crate::semantics::{self, Membership, SemanticIndex, StoreyScope};

pub type Triangle = [[f64; 3]; 3];

/// An object as the file lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub step_id: u32,
    /// Its GlobalId when no other object has the same.
    pub global_id: Option<String>,
    /// In capitals: IFCWALL.
    pub ifc_type: String,
    /// Empty when it has none.
    pub name: String,
    /// The name of its storey; empty when it is in none.
    pub storey: String,
}

/// The faces of an object.
#[derive(Clone, Debug, Default)]
pub struct Body {
    pub step_id: u32,
    /// Each piece the object is put together from.
    pub parts: Vec<Vec<Triangle>>,
    /// Something of it was left out or not cut as the file asks: why.
    pub doubt: Option<String>,
    /// The largest gap between its flat pieces and the true curve, metres,
    /// where the file states the radius; 0 for none.
    pub gap: f64,
    /// As `gap`, for curves whose radius the file does not state: taken from
    /// the pieces as if they were round.
    pub guess: f64,
}

/// Why the faces were not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotRead {
    Stopped,
    Refused(String),
}

/// What is not a thing that can be scanned.
fn no_body(kind: &str) -> bool {
    matches!(kind, "IFCSPACE" | "IFCSPATIALZONE" | "IFCOPENINGELEMENT" | "IFCOPENINGSTANDARDCASE" | "IFCVOIDINGFEATURE" | "IFCVIRTUALELEMENT")
}

/// The objects of a file, without their geometry.
pub fn list(path: &Path) -> Result<Vec<Listed>, String> {
    listed(&*semantics::index(path, &Default::default())?)
}

fn listed(index: &SemanticIndex) -> Result<Vec<Listed>, String> {
    let storeys: HashMap<u32, String> = index.storeys().iter().map(|s| (s.identity.key.step_id(), s.name.clone().unwrap_or_default())).collect();
    let all = index.elements(StoreyScope::All).map_err(|e| format!("{e:?}"))?;
    let one = |e: &&semantics::ElementRecord| Listed {
        step_id: e.identity.key.step_id(),
        global_id: e.identity.unique_global_id().map(str::to_owned),
        ifc_type: e.ifc_type.to_ascii_uppercase(),
        name: e.name.clone().unwrap_or_default(),
        storey: match &e.membership {
            Membership::Storey(key) => storeys.get(&key.step_id()).cloned().unwrap_or_default(),
            _ => String::new(),
        },
    };
    Ok(all.iter().filter(|e| !no_body(&e.ifc_type.to_ascii_uppercase())).map(one).collect())
}

#[cfg(target_arch = "wasm32")]
pub fn read(_path: &Path, _ids: &HashSet<u32>, _stop: Arc<AtomicBool>) -> Result<Vec<Body>, NotRead> {
    Err(NotRead::Refused("not on the web".into()))
}

/// The bodies of the objects `ids`, in the order of their numbers. One whose
/// geometry the file does not hold has no parts.
#[cfg(not(target_arch = "wasm32"))]
pub fn read(path: &Path, ids: &HashSet<u32>, stop: Arc<AtomicBool>) -> Result<Vec<Body>, NotRead> {
    let refused = |e: String| NotRead::Refused(e);
    let index = semantics::index(path, &Default::default()).map_err(refused)?;
    let bytes = std::fs::read(path).map_err(|e| refused(format!("{}: {e}", path.display())))?;
    native::read(&bytes, &index, ids, stop)
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use ifc_lite_core::{build_entity_index, AttributeValue, DecodedEntity, EntityDecoder};
    use ifc_lite_processing::{process, run_on_geometry_pool, Batching, ProcessingRequest, ProcessingSink, ProductGeometryAudit, TessellationQuality};
    use std::sync::atomic::Ordering;

    struct Audit(ProductGeometryAudit);

    impl ProcessingSink for Audit {
        fn product_geometry_audit(&self) -> Option<ProductGeometryAudit> {
            Some(self.0.clone())
        }
    }

    pub(super) fn read(bytes: &[u8], index: &SemanticIndex, ids: &HashSet<u32>, stop: Arc<AtomicBool>) -> Result<Vec<Body>, NotRead> {
        let refused = |e: String| NotRead::Refused(e);
        let stopped = || stop.load(Ordering::Relaxed);
        let text = std::str::from_utf8(bytes).map(std::borrow::Cow::Borrowed).unwrap_or_else(|_| String::from_utf8_lossy(bytes));
        let text = text.trim_start_matches('\u{feff}').trim();
        // The finest pieces there are, which also cuts the smallest openings.
        let request = ProcessingRequest::full_pass()
            .instancing(false)
            .quality(TessellationQuality::Highest)
            .ids(Some(Arc::new(ids.clone())))
            .batching(Batching::new(64, 64))
            .cancel(stop.clone());
        let mut audit = Audit(ProductGeometryAudit::default());
        if stopped() {
            return Err(NotRead::Stopped);
        }
        let result = run_on_geometry_pool(|| process(text.as_bytes(), &request, &mut audit)).map_err(|e| refused(e.to_string()))?;
        if stopped() {
            return Err(NotRead::Stopped);
        }
        if let Some(unit) = result.metadata.length_unit_refused {
            return Err(refused(format!("length unit #{unit}")));
        }
        let scale = result.metadata.length_unit_scale.unwrap_or(1.0);
        if !scale.is_finite() || scale <= 0.0 {
            return Err(refused("length unit".into()));
        }
        let world = result.frame.world_mapper();
        type Part = (Option<u32>, Option<u32>);
        let mut parts: HashMap<u32, Vec<(Part, Vec<Triangle>)>> = HashMap::new();
        let mut round: HashMap<u32, Vec<Fold>> = HashMap::new();
        for mesh in &result.meshes {
            if no_body(&mesh.ifc_type.to_ascii_uppercase()) || mesh.indices.is_empty() {
                continue;
            }
            let corners = mesh.positions.as_chunks::<3>().0;
            let fine = mesh.positions.len() % 3 == 0 && mesh.indices.len() % 3 == 0 && mesh.positions.iter().all(|v| v.is_finite());
            if !fine || mesh.indices.iter().any(|k| *k as usize >= corners.len()) {
                return Err(refused(format!("#{}", mesh.express_id)));
            }
            let faces = mesh.indices.as_chunks::<3>().0;
            let at = |k: u32| world(std::array::from_fn(|a| f64::from(corners[k as usize][a]) + mesh.origin[a]));
            let own = (mesh.geometry_item_id, mesh.material_id);
            let of = parts.entry(mesh.express_id).or_default();
            let k = of.iter().position(|(part, _)| *part == own).unwrap_or_else(|| {
                of.push((own, Vec::new()));
                of.len() - 1
            });
            of[k].1.extend(faces.iter().map(|f| f.map(at)));
            round.entry(mesh.express_id).or_default().extend(folds(corners, faces));
        }
        let entities = Arc::new(build_entity_index(text));
        let mut decoder = EntityDecoder::with_arc_index(text, entities);
        let keys: HashMap<u32, _> = index.elements(StoreyScope::All).map_err(|e| refused(format!("{e:?}")))?.into_iter().map(|e| (e.identity.key.step_id(), &e.identity.key)).collect();
        let mut order: Vec<u32> = ids.iter().copied().collect();
        order.sort_unstable();
        let mut bodies = Vec::with_capacity(order.len());
        for id in order {
            if stopped() {
                return Err(NotRead::Stopped);
            }
            let own = parts.remove(&id).unwrap_or_default();
            let folds = round.remove(&id).unwrap_or_default();
            let (mut gap, mut guess) = (0.0, 0.0);
            if !folds.is_empty() {
                // a round hole is stated by its opening, not by the wall
                let openings = keys.get(&id).and_then(|key| index.openings(key).ok()).unwrap_or(&[]);
                let products = std::iter::once(id).chain(openings.iter().map(|o| o.opening.step_id()));
                let radii: Vec<f64> = products.flat_map(|p| radii(p, &mut decoder)).map(|r| r * scale).collect();
                (gap, guess) = gaps(&folds, &radii);
            }
            let doubt = audit.0.require_complete(id).err().filter(|_| !own.is_empty());
            bodies.push(Body { step_id: id, parts: own.into_iter().map(|(_, t)| t).collect(), doubt, gap, guess });
        }
        Ok(bodies)
    }

    /// Two flat pieces that meet at a slight angle.
    #[derive(Clone, Copy)]
    struct Fold {
        /// The radius of the circle both touch at their corners.
        radius: f64,
        /// How far their middle is off it.
        gap: f64,
    }

    /// The edges where a mesh bends as a round face does.
    fn folds(corners: &[[f32; 3]], faces: &[[u32; 3]]) -> Vec<Fold> {
        let at = |k: u32| corners[k as usize].map(f64::from);
        let minus = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let size = |a: [f64; 3]| (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
        type Edge = ([u32; 3], [u32; 3]);
        let mut edges: HashMap<Edge, Vec<(usize, usize)>> = HashMap::new();
        for (f, face) in faces.iter().enumerate() {
            for k in 0..3 {
                // -0 and 0 are one place
                let bits = |k: u32| corners[k as usize].map(|v| (v + 0.0).to_bits());
                let (a, b) = (bits(face[k]), bits(face[(k + 1) % 3]));
                edges.entry((a.min(b), a.max(b))).or_default().push((f, k));
            }
        }
        // the face's square direction, and how far it reaches from an edge
        let of = |(f, k): (usize, usize)| {
            let [a, b, c] = [k, (k + 1) % 3, (k + 2) % 3].map(|k| at(faces[f][k]));
            let square = cross(minus(b, a), minus(c, a));
            let (twice, edge) = (size(square), size(minus(b, a)));
            (twice > 0.0 && edge > 0.0).then(|| (square.map(|v| v / twice), twice / edge))
        };
        let mut found = Vec::new();
        for pair in edges.values() {
            let [one, two] = pair[..] else { continue };
            let (Some((n, w)), Some((m, v))) = (of(one), of(two)) else { continue };
            let turn = size(cross(n, m)).atan2(n[0] * m[0] + n[1] * m[1] + n[2] * m[2]);
            // pieces of one curve are of one breadth
            let alike = (w - v).abs() <= 0.02 * w.max(v);
            if alike && (0.5f64.to_radians()..61f64.to_radians()).contains(&turn) {
                let breadth = (w + v) / 2.0;
                found.push(Fold { radius: breadth / (2.0 * (turn / 2.0).sin()), gap: breadth / 2.0 * (turn / 4.0).tan() });
            }
        }
        found
    }

    /// The largest gap of the folds that belong to a stated radius, and that of
    /// those that look round and belong to none.
    fn gaps(folds: &[Fold], radii: &[f64]) -> (f64, f64) {
        let near = |a: f64, b: f64| (a - b).abs() <= 0.02 * a.max(b);
        let mut gap = 0.0f64;
        let mut rest: Vec<Fold> = Vec::new();
        for fold in folds {
            if radii.iter().any(|r| near(*r, fold.radius)) {
                gap = gap.max(fold.gap);
            } else {
                rest.push(*fold);
            }
        }
        // A few folds are a bent plate; a curve has many alike.
        rest.sort_by(|a, b| a.radius.total_cmp(&b.radius));
        let mut guess = 0.0f64;
        let mut from = 0;
        for k in 0..rest.len() {
            while !near(rest[from].radius, rest[k].radius) {
                from += 1;
            }
            if k + 1 - from >= 6 {
                guess = rest[from..=k].iter().fold(guess, |g, f| g.max(f.gap));
            }
        }
        (gap, guess)
    }

    /// The radii a product's shape states, in the file's units.
    fn radii(product: u32, decoder: &mut EntityDecoder<'_>) -> Vec<f64> {
        /// Where the representation of an IfcProduct stands.
        const SHAPE: usize = 6;
        /// No shape takes more records than this to say its radii.
        const MOST: usize = 100_000;
        let Some(shape) = decoder.decode_by_id(product).ok().and_then(|e| e.get_ref(SHAPE)) else { return Vec::new() };
        let (mut seen, mut waiting, mut found) = (HashSet::from([shape]), vec![shape], Vec::new());
        while let Some(id) = waiting.pop() {
            let Ok(entity) = decoder.decode_by_id(id) else { continue };
            let kind = entity.ifc_type.name().to_ascii_uppercase();
            if matches!(kind.as_str(), "IFCFACETEDBREP" | "IFCTRIANGULATEDFACESET" | "IFCPOLYGONALFACESET" | "IFCPOLYLINE" | "IFCGEOMETRICREPRESENTATIONCONTEXT" | "IFCGEOMETRICREPRESENTATIONSUBCONTEXT") {
                continue;
            }
            found.extend(stated(&kind, &entity));
            entity.attributes.iter().for_each(|a| refs(a, &mut |r| {
                if seen.len() < MOST && seen.insert(r) {
                    waiting.push(r);
                }
            }));
        }
        found
    }

    fn refs(value: &AttributeValue, take: &mut dyn FnMut(u32)) {
        match value {
            AttributeValue::EntityRef(id) => take(*id),
            AttributeValue::List(all) => all.iter().for_each(|v| refs(v, take)),
            _ => {}
        }
    }

    /// The radii one record states.
    fn stated(kind: &str, entity: &DecodedEntity) -> Vec<f64> {
        let at = |slots: &[usize]| slots.iter().filter_map(|k| entity.get_float(*k)).collect::<Vec<f64>>();
        match kind {
            "IFCCIRCLE" | "IFCCYLINDRICALSURFACE" | "IFCSPHERICALSURFACE" | "IFCSPHERE" => at(&[1]),
            "IFCSWEPTDISKSOLID" | "IFCSWEPTDISKSOLIDPOLYGONAL" => at(&[1, 2]),
            "IFCRIGHTCIRCULARCYLINDER" => at(&[2]),
            "IFCCIRCLEPROFILEDEF" => at(&[3]),
            "IFCCIRCLEHOLLOWPROFILEDEF" => match at(&[3, 4])[..] {
                [outer, thick] => vec![outer, outer - thick],
                _ => at(&[3]),
            },
            "IFCROUNDEDRECTANGLEPROFILEDEF" => at(&[5]),
            _ => Vec::new(),
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "bodies_tests.rs"]
mod tests;
