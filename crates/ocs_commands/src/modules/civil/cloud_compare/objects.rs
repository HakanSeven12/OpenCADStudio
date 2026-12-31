//! IFC objects to compare a cloud with: which of an attached file are chosen,
//! and their faces.
//!
//! What is chosen is kept as a rule ("every wall of the ground floor, but not
//! this one") and not as a list: it fits on the cloud, and it is the same
//! after the file came anew.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use document::Handle;
use glam::{DMat4, DVec3};
use ocs_cloud_align::bodies::{exposed, Found};
use ocs_cloud_align::faces::Faces;
use ocs_cloud_align::math::Vec3;
use ocs_cloud_align::watch::Watch;
pub use ocs_io::ifc_plan::bodies::{list, Listed};
use ocs_io::ifc_plan::bodies::{self, Body, NotRead};

/// Every type, or every storey.
const EVERY: &str = "*";

/// The type of an object: the ways a wall can be made are all walls.
pub fn kind(object: &Listed) -> &str {
    let kind = object.ifc_type.as_str();
    ["STANDARDCASE", "ELEMENTEDCASE"].iter().find_map(|end| kind.strip_suffix(end)).unwrap_or(kind)
}

/// A type as it is said: WALL.
pub fn short(kind: &str) -> &str {
    kind.strip_prefix("IFC").unwrap_or(kind)
}

/// How a rule names an object: its GlobalId, which stays when the file comes
/// anew, else its number in the file.
pub fn id(object: &Listed) -> String {
    object.global_id.clone().unwrap_or_else(|| format!("#{}", object.step_id))
}

/// Which objects of a file are chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pick {
    /// Types with their storey; [`EVERY`] stands for all.
    pub types: BTreeSet<(String, String)>,
    /// Words in names, as typed.
    pub names: BTreeSet<String>,
    /// Objects one by one.
    pub objects: BTreeSet<String>,
    /// Those the rest takes in and that are not wanted.
    pub not: BTreeSet<String>,
}

/// Not in a name of a storey that a rule can hold.
const APART: [char; 4] = [',', ';', '@', '"'];

impl Pick {
    pub fn is_empty(&self) -> bool {
        self.types.is_empty() && self.names.is_empty() && self.objects.is_empty()
    }

    fn takes(&self, object: &Listed) -> bool {
        let id = id(object);
        let is = |said: &str, own: &str| said == EVERY || said.eq_ignore_ascii_case(own);
        let by_type = || self.types.iter().any(|(k, storey)| is(k, kind(object)) && (storey == EVERY || storey.to_lowercase() == object.storey.to_lowercase()));
        let by_name = || {
            let name = object.name.to_lowercase();
            self.names.iter().any(|n| name.contains(&n.to_lowercase()))
        };
        !self.not.contains(&id) && (self.objects.contains(&id) || by_type() || by_name())
    }

    /// The numbers of the objects chosen.
    pub fn of(&self, all: &[Listed]) -> BTreeSet<u32> {
        all.iter().filter(|o| self.takes(o)).map(|o| o.step_id).collect()
    }

    /// How many of the objects said one by one the file does not have.
    pub fn missing(&self, all: &[Listed]) -> usize {
        let there: HashSet<String> = all.iter().map(id).collect();
        self.objects.iter().filter(|o| !there.contains(*o)).count()
    }

    /// The shortest rule that takes just `chosen`.
    pub fn just(all: &[Listed], chosen: &BTreeSet<u32>) -> Pick {
        let mut pick = Pick::default();
        let mut kinds: BTreeMap<&str, Vec<&Listed>> = BTreeMap::new();
        all.iter().for_each(|o| kinds.entry(kind(o)).or_default().push(o));
        let on = |o: &&Listed| chosen.contains(&o.step_id);
        for (kind, group) in kinds {
            if group.iter().all(on) {
                pick.types.insert((kind.to_string(), EVERY.to_string()));
                continue;
            }
            // storeys of one name are one to the user
            let mut storeys: BTreeMap<String, Vec<&Listed>> = BTreeMap::new();
            group.into_iter().for_each(|o| storeys.entry(o.storey.to_lowercase()).or_default().push(o));
            for group in storeys.into_values() {
                let (yes, no): (Vec<&Listed>, Vec<&Listed>) = group.iter().copied().partition(|o| on(o));
                let storey = &group[0].storey;
                let said = !storey.trim().is_empty() && storey != EVERY && !storey.contains(APART) && storey.trim() == storey;
                if said && yes.len() > no.len() {
                    pick.types.insert((kind.to_string(), storey.clone()));
                    pick.not.extend(no.into_iter().map(id));
                } else {
                    pick.objects.extend(yes.into_iter().map(id));
                }
            }
        }
        pick
    }

    /// The parts of the rule with the words they are said by.
    pub fn say(&self) -> Vec<(&'static str, String)> {
        let types = self.types.iter().map(|(kind, storey)| if storey == EVERY { short(kind).to_string() } else { format!("{}@{storey}", short(kind)) });
        let list = |all: &BTreeSet<String>, apart: &str| all.iter().cloned().collect::<Vec<_>>().join(apart);
        let all = [("TYPES", types.collect::<Vec<_>>().join(",")), ("NAMES", list(&self.names, ";")), ("OBJECTS", list(&self.objects, ",")), ("NOT", list(&self.not, ","))];
        all.into_iter().filter(|(_, v)| !v.is_empty()).collect()
    }

    /// Takes in a part [`Pick::say`] said. False when `key` is none of them.
    pub fn hear(&mut self, key: &str, value: &str) -> bool {
        let parts = |apart: &'static [char]| value.split(apart).map(str::trim).filter(|p| !p.is_empty()).map(String::from);
        match key {
            "TYPES" => self.types.extend(parts(&[',', ';']).map(|p| {
                let (kind, storey) = p.split_once('@').unwrap_or((&p, EVERY));
                let kind = kind.trim().to_uppercase();
                let kind = if kind == EVERY || kind.starts_with("IFC") { kind } else { format!("IFC{kind}") };
                (kind, storey.trim().to_string())
            })),
            "NAMES" => self.names.extend(parts(&[';'])),
            "OBJECTS" => self.objects.extend(parts(&[',', ';', ' '])),
            "NOT" => self.not.extend(parts(&[',', ';', ' '])),
            _ => return false,
        }
        true
    }
}

/// An attached IFC file with the objects chosen of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub insert: Handle,
    /// The name of the reference.
    pub name: String,
    /// The file, when it was found.
    pub path: Option<PathBuf>,
    /// From the file's coordinates in millimetres to the drawing.
    pub to_drawing: DMat4,
    pub pick: Pick,
}

/// The size of a file and when it was written.
pub type Stamp = (u64, Option<SystemTime>);

pub fn stamp(path: &Path) -> Option<Stamp> {
    // The path comes from a reference of the drawing.
    if !crate::servers::allowed(&path.to_string_lossy()) {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

/// An object chosen, with what there is to say of its faces.
#[derive(Clone, Debug)]
pub struct Chosen {
    pub object: Listed,
    /// The name of its reference.
    pub file: String,
    /// The file holds no body of it.
    pub empty: bool,
    /// It has an inside.
    pub closed: bool,
    /// Its faces, and those of them that lie on or in another body, in square
    /// metres.
    pub area: f64,
    pub buried: f64,
    /// Faces with too much on them to cut.
    pub unsure: usize,
    /// Why its body may not be as the file means it.
    pub doubt: Option<String>,
    /// The largest gap between its flat pieces and a round face whose radius is
    /// stated, and one that only looks round; metres, 0 for none.
    pub gap: f64,
    pub guess: f64,
}

/// The faces of the objects chosen, ready to measure to.
pub struct Ready {
    pub faces: Faces,
    /// One for each owner of a face, in its order.
    pub objects: Vec<Chosen>,
    /// Objects said one by one that are not in the file.
    pub missing: usize,
}

/// Why there are none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum No {
    Stopped,
    /// The file of the reference named could not be read, and why.
    Unread(String),
    /// Nothing is chosen of what the files hold.
    Objects,
    /// The files hold no body of what is chosen.
    Bodies,
}

type Key = Vec<(Option<PathBuf>, Option<Stamp>, [u64; 16], Pick, u64)>;

/// The faces used last: they are asked for again when only the way of
/// measuring changes.
static KEPT: Mutex<Option<(Key, Arc<Ready>)>> = Mutex::new(None);

/// Lets the faces used last go.
pub fn release() {
    *KEPT.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

/// The faces of the objects chosen of `sources`, in metres of the drawing; one
/// drawing unit is `metres` long. Takes long: call it on a worker.
pub fn ready(sources: &[Source], metres: f64, stop: &Arc<std::sync::atomic::AtomicBool>, watch: &Watch<'_>) -> Result<Arc<Ready>, No> {
    let key: Key = sources.iter().map(|s| (s.path.clone(), s.path.as_deref().and_then(stamp), s.to_drawing.to_cols_array().map(f64::to_bits), s.pick.clone(), metres.to_bits())).collect();
    if let Some((_, kept)) = KEPT.lock().unwrap_or_else(|p| p.into_inner()).as_ref().filter(|(k, _)| *k == key) {
        return Ok(Arc::clone(kept));
    }
    let (mut objects, mut faces, mut missing) = (Vec::new(), Vec::new(), 0);
    for source in sources {
        let unread = |why: String| No::Unread(format!("{}: {why}", source.name));
        let path = source.path.as_deref().ok_or_else(|| unread("file not found".into()))?;
        let all = bodies::list(path).map_err(unread)?;
        missing += source.pick.missing(&all);
        let chosen = source.pick.of(&all);
        if chosen.is_empty() {
            continue;
        }
        let found = bodies::read(path, &chosen.iter().copied().collect(), Arc::clone(stop)).map_err(|e| match e {
            NotRead::Stopped => No::Stopped,
            NotRead::Refused(why) => unread(why),
        })?;
        let listed: HashMap<u32, &Listed> = all.iter().map(|o| (o.step_id, o)).collect();
        let m = source.to_drawing * DMat4::from_scale(DVec3::splat(1000.0));
        let turned = m.determinant() < 0.0;
        let place = |p: [f64; 3]| {
            let p = m.transform_point3(DVec3::from(p)) * metres;
            Vec3::new(p.x, p.y, p.z)
        };
        // a gap grows with the reference
        let grows = [m.x_axis, m.y_axis, m.z_axis].iter().map(|a| a.truncate().length()).fold(0.0, f64::max) * metres;
        for Body { step_id, parts, doubt, gap, guess } in found {
            let Some(object) = listed.get(&step_id) else { continue };
            // a mirror turns every face round
            let of = |t: &bodies::Triangle| {
                let [a, b, c] = t.map(place);
                if turned { [a, c, b] } else { [a, b, c] }
            };
            faces.push(parts.iter().map(|p| p.iter().map(of).collect()).collect::<Vec<Vec<[Vec3; 3]>>>());
            objects.push(Chosen {
                object: (*object).clone(),
                file: source.name.clone(),
                empty: parts.iter().all(Vec::is_empty),
                closed: false,
                area: 0.0,
                buried: 0.0,
                unsure: 0,
                doubt,
                gap: gap * grows,
                guess: guess * grows,
            });
        }
    }
    if objects.is_empty() {
        return Err(No::Objects);
    }
    if objects.iter().all(|o| o.empty) {
        return Err(No::Bodies);
    }
    let found = exposed(&faces, watch).ok_or(No::Stopped)?;
    for (object, Found { closed, area, buried, unsure }) in objects.iter_mut().zip(found.found) {
        (object.closed, object.area, object.buried, object.unsure) = (closed, area, buried, unsure);
    }
    let ready = Arc::new(Ready { faces: found.faces, objects, missing });
    *KEPT.lock().unwrap_or_else(|p| p.into_inner()) = Some((key, Arc::clone(&ready)));
    Ok(ready)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(step_id: u32, ifc_type: &str, name: &str, storey: &str) -> Listed {
        Listed { step_id, global_id: (step_id != 9).then(|| format!("guid{step_id}")), ifc_type: ifc_type.into(), name: name.into(), storey: storey.into() }
    }

    fn some() -> Vec<Listed> {
        vec![
            object(1, "IFCWALL", "Outer wall 1", "Ground"),
            object(2, "IFCWALLSTANDARDCASE", "Outer wall 2", "Ground"),
            object(3, "IFCWALL", "Inner wall", "Ground"),
            object(4, "IFCWALL", "Outer wall 3", "First, east"),
            object(5, "IFCWALL", "Outer wall 4", "First, east"),
            object(6, "IFCSLAB", "Slab", "Ground"),
            object(7, "IFCSLAB", "Slab", "Roof"),
            object(8, "IFCCOLUMN", "", ""),
            object(9, "IFCCOLUMN", "Column", "Roof"),
        ]
    }

    fn heard(parts: &[(&str, &str)]) -> Pick {
        let mut pick = Pick::default();
        parts.iter().for_each(|(k, v)| assert!(pick.hear(k, v), "{k}"));
        pick
    }

    #[test]
    fn a_rule_takes_types_storeys_names_and_single_objects() {
        let all = some();
        let of = |parts: &[(&str, &str)]| heard(parts).of(&all).into_iter().collect::<Vec<_>>();
        assert_eq!(of(&[("TYPES", "wall")]), [1, 2, 3, 4, 5]);
        assert_eq!(of(&[("TYPES", "IfcWall@ground, SLAB@Roof")]), [1, 2, 3, 7]);
        assert_eq!(of(&[("TYPES", "*@Roof")]), [7, 9]);
        assert_eq!(of(&[("TYPES", "*")]).len(), 9);
        assert_eq!(of(&[("NAMES", "outer; column")]), [1, 2, 4, 5, 9]);
        assert_eq!(of(&[("OBJECTS", "guid3,#9 guid6"), ("NOT", "guid6")]), [3, 9]);
        assert_eq!(of(&[("TYPES", "WALL"), ("NOT", "guid3")]), [1, 2, 4, 5]);
        assert!(of(&[("TYPES", "ROOF")]).is_empty() && heard(&[]).is_empty());
        assert_eq!(heard(&[("OBJECTS", "guid3,gone")]).missing(&all), 1);
    }

    #[test]
    fn every_choice_has_a_rule_that_takes_just_it_and_is_read_back() {
        let all = some();
        for bits in 0u32..1 << 9 {
            let chosen: BTreeSet<u32> = (1..=9).filter(|k| bits >> (k - 1) & 1 == 1).collect();
            let pick = Pick::just(&all, &chosen);
            assert_eq!(pick.of(&all), chosen, "{pick:?}");
            let mut again = Pick::default();
            pick.say().iter().for_each(|(k, v)| assert!(again.hear(k, v)));
            assert_eq!(again, pick);
        }
        // a whole type is one word, however many there are
        assert_eq!(Pick::just(&all, &(1..=5).collect()).say(), [("TYPES", "WALL".to_string())]);
        assert_eq!(Pick::just(&all, &[1, 2, 6].into()).say(), [("TYPES", "SLAB@Ground,WALL@Ground".to_string()), ("NOT", "guid3".to_string())]);
    }
}
