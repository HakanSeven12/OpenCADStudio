//! The ground line of a surface profile, read from the surface as it is now.
//!
//! A profile sampled from a surface can hold the elevations found when it was
//! sampled. Those stay as they are when the surface or the alignment changes,
//! so a profile OCS samples is marked: a marked one, and one that holds no
//! elevations, is cut from its surface each time it is drawn. A profile
//! another program sampled may be one it keeps as it was, and shows what it
//! holds.

use super::*;
use document::classes::aec::civil::ProfileForm;
use document::xdata::XDataValue;

/// The application name of the mark.
const LIVE_APP: &str = "OCS_SURFACE_PROFILE";

/// Arcs are cut into chords at this many per radian (a 50 m radius is off
/// its chords by under 2 mm).
const CHORDS_PER_RADIAN: f64 = 64.0;

/// Stations and elevations this close are one point.
const SAME: f64 = 1e-6;

/// Marks the surface profile `profile` as one that follows its surface.
pub fn follow_surface(document: &mut document::Document, profile: Handle) {
    crate::entities::dispatch::set_entity_xdata(document, profile, LIVE_APP, Some(vec![XDataValue::Integer16(1)]));
}

/// The surface `surface` at `offset` from `alignment` (positive to the
/// right), as runs of station and elevation: a point at every triangle edge
/// crossed, a new run after each hole. Past a part of the alignment that is
/// not drawn nothing is read. `None` when one of them is not in the drawing
/// or cannot be read.
pub fn ground_runs(document: &document::Document, alignment: u64, surface: u64, offset: f64) -> Option<Vec<Vec<Vector2>>> {
    let path = crate::entities::corridor::path(arch_of(document, alignment, CivilKind::Alignment)?).ok()?;
    let cutter = current_cutter(document, Handle::new(surface))?;
    let mut out: Vec<Vec<Vector2>> = Vec::new();
    // Each piece on its own: beside a corner the line at an offset breaks.
    for piece in path.offset_pieces(offset, CHORDS_PER_RADIAN) {
        let line: Vec<ocs_tin::Vector2> = piece.iter().map(|(_, p)| ocs_tin::Vector2::new(p[0], p[1])).collect();
        let mut along = vec![0.0];
        for w in line.windows(2) {
            along.push(along[along.len() - 1] + (w[1].x - w[0].x).hypot(w[1].y - w[0].y));
        }
        let station = |chainage: f64| {
            let i = along.partition_point(|c| *c <= chainage).clamp(1, along.len() - 1);
            let (from, to) = (along[i - 1], along[i]);
            let (a, b) = (piece[i - 1].0, piece[i].0);
            if chainage >= to { b } else { a + (b - a) * ((chainage - from) / (to - from)).max(0.0) }
        };
        for cut in cutter.cut(&line).ok()? {
            let mut run: Vec<Vector2> = Vec::with_capacity(cut.len());
            for p in cut {
                let at = Vector2::new(station(p.chainage), p.position.z);
                if run.last().is_none_or(|q| at.x > q.x) {
                    run.push(at);
                }
            }
            if run.len() < 2 {
                continue;
            }
            match out.last_mut().filter(|before| before.last().is_some_and(|q| (run[0].x - q.x).abs() <= SAME)) {
                Some(before) => {
                    let end = before[before.len() - 1];
                    // A step at a corner stands upright.
                    run[0].x = end.x;
                    let level = (run[0].y - end.y).abs() <= SAME;
                    before.extend(run.into_iter().skip(usize::from(level)));
                }
                None => out.push(run),
            }
        }
    }
    Some(out)
}

/// The ground line of the profile `handle` when it follows its surface;
/// `None` for one that shows what it holds, or whose surface or alignment is
/// not there to be read.
pub(super) fn live_ground(document: &document::Document, handle: u64) -> Option<Vec<Vec<Vector2>>> {
    let entity = document.get_entity(Handle::new(handle))?;
    let data = civil_data(entity).filter(|d| d.civil_kind() == Some(CivilKind::Profile))?;
    let header = data.profile_header()?;
    // Sampled along the whole alignment: a part of it is another word.
    if !matches!(header.form(), ProfileForm::Sampled | ProfileForm::SampledInPieces) || header.kind == PART_SAMPLED {
        return None;
    }
    let marked = entity.common().extended_data.get_record(LIVE_APP).is_some();
    if !marked && !data.profile_pieces().is_empty() {
        return None;
    }
    ground_runs(document, data.profile_alignment()?, data.profile_surface()?, header.sample_offset)
}

/// The kind word of a profile sampled between two stations.
const PART_SAMPLED: i32 = 0x47;

/// The station and elevation runs the profile `handle` shows: its ground now
/// when it follows its surface, else what its record holds.
pub fn profile_runs(document: &document::Document, handle: u64) -> Vec<Vec<Vector2>> {
    live_ground(document, handle).unwrap_or_else(|| arch_of(document, handle, CivilKind::Profile).map(|p| p.profile_polylines()).unwrap_or_default())
}

/// Whether the elevations the profile `handle` holds lie on the ground it
/// draws; one that does not follow its surface draws what it holds.
pub fn holds_its_ground(document: &document::Document, handle: u64) -> bool {
    let Some(runs) = live_ground(document, handle) else { return true };
    let pvis = arch_of(document, handle, CivilKind::Profile).map(|p| p.profile_pvis()).unwrap_or_default();
    // At a corner two points stand at one station.
    let drawn = |v: Vector2| runs.iter().flatten().any(|p| (p.x - v.x).abs() <= SAME && (p.y - v.y).abs() <= SAME);
    pvis.iter().all(|v| elevation_at(&runs, v.point.x).is_some_and(|z| (z - v.point.y).abs() <= SAME) || drawn(v.point))
}

/// What the profiles among `handles` that follow a surface are read from.
pub(super) fn ground_sources(document: &document::Document, handles: &[u64]) -> Vec<u64> {
    let profiles = handles.iter().filter_map(|h| arch_of(document, *h, CivilKind::Profile));
    profiles.flat_map(|p| [p.profile_alignment(), p.profile_surface()]).flatten().collect()
}
