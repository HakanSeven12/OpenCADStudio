//! What a paper viewport's complex linetypes are walked at: PSLTSCALE's
//! factor, and not at all where the pattern is under a pixel of the sheet.
//! Both are baked once the view settles, as the factor always was. Where the
//! walks of the references a viewport shows are long, a worker makes them
//! first and the view keeps the old ones until they are there (#5862).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, Weak};

use document::types::Handle;
use document::EntityType;
use rustc_hash::FxHashMap;

use crate::scene::cache::block_cache::InsertWalks;
use crate::scene::{Scene, ViewSpec, WireModel};

/// How the complex linetypes of a viewport's set are walked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportLt {
    /// PSLTSCALE's factor on the pattern: 1 / the viewport's scale.
    pub factor: f32,
    /// A pattern shorter than this, in model units, is not walked: it is
    /// under a pixel of the sheet. 0 walks every pattern.
    pub min_period: f64,
}

impl ViewportLt {
    /// The factor alone: every pattern walked.
    pub fn plain(factor: f32) -> Self {
        Self {
            factor,
            min_period: 0.0,
        }
    }

    /// What a resident set and the tessellation memo are keyed on.
    pub fn key(&self) -> u64 {
        u64::from(self.factor.to_bits()).rotate_left(32)
            ^ self
                .min_period
                .to_bits()
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
    }
}

/// One viewport's bake: its factor and the sheet's pixel when its view last
/// settled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ViewportLtBake {
    factor: f32,
    /// One sheet pixel in sheet units, rounded down to a power of two so a
    /// small zoom keeps the bake; 0 when no pixel applies (a plot).
    pixel: f64,
}

type Runs = FxHashMap<Handle, Vec<WireModel>>;

/// The runs of a viewport's references at the scale it came to rest at, whose
/// walks a worker makes.
pub(crate) struct WalksAhead {
    bake: ViewportLtBake,
    /// What the runs are drawn with besides: the memo guard, the drawing's
    /// geometry and the glyph atlas.
    context: (u64, u64, u64),
    layout: String,
    /// What the walks leave of each reference, as the view draws it now.
    kept: Runs,
    /// The walks, once they are all made, and when that was.
    pub(super) made: Arc<OnceLock<(Runs, iced::time::Instant)>>,
    cancelled: Arc<AtomicBool>,
}

impl WalksAhead {
    fn ready(&self) -> bool {
        self.made.get().is_some()
    }
}

impl Drop for WalksAhead {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

/// The resident set a viewport was drawn from, and the annotation scale and
/// the linetype scale it was drawn at.
pub(crate) struct ViewportSet {
    wires: Weak<Vec<WireModel>>,
    annotation: (Option<u32>, Option<Handle>),
    lt: Option<ViewportLt>,
    /// Geometry epoch and threshold already checked against this set.
    equivalent_detail: Option<(u64, f64)>,
}

/// A viewport whose references with walks have fewer points than this, the rest
/// of each reference counted in, expands them at once: the worker would only
/// delay them. About 0.1 s of work.
pub(crate) const WALKS_AHEAD_POINTS: usize = 200_000;

/// Makes `jobs` on a thread of their own, those of one viewport at a time.
/// `made` is set even when a job fails: the view then walks for itself.
fn make_walks(
    jobs: Vec<(Handle, InsertWalks)>,
    made: Arc<OnceLock<(Runs, iced::time::Instant)>>,
    cancelled: Arc<AtomicBool>,
) {
    struct Hand(Option<Runs>, Arc<OnceLock<(Runs, iced::time::Instant)>>);
    impl Hand {
        fn take(&mut self, runs: Runs) {
            self.0 = Some(runs);
        }
    }
    impl Drop for Hand {
        fn drop(&mut self) {
            let _ = self.1.set((self.0.take().unwrap_or_default(), iced::time::Instant::now()));
        }
    }
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let mut hand = Hand(None, made);
    let work = move || {
        let _one = ONE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut runs = Runs::default();
        for (handle, walks) in jobs {
            if cancelled.load(Ordering::Relaxed) {
                return;
            }
            let mut wires = walks();
            wires.iter_mut().for_each(WireModel::compact_resident_geometry);
            runs.insert(handle, wires);
        }
        hand.take(runs);
    };
    // A thread that does not start drops `work`, and `hand` with it.
    let _ = std::thread::Builder::new().name("linetype-walks".into()).spawn(work);
}

/// A reference's run without its walks, and without the empty wires that fill
/// the slots of a longer run it had: taken along, they grew it at every zoom.
fn without_walks(run: &[WireModel]) -> Vec<WireModel> {
    let empty = WireModel::solid(String::new(), Vec::new(), [0.0; 4], false);
    run.iter()
        .filter(|wire| {
            !wire.follows_scale()
                && (wire.render_instance.is_some()
                    || wire.point_marker.is_some()
                    || !wire.geom.same_geometry(&empty.geom))
        })
        .cloned()
        .collect()
}

impl Scene {
    /// One sheet pixel in sheet units, rounded down to a power of two; `None`
    /// off a sheet or before a frame of it.
    fn sheet_pixel(&self) -> Option<f64> {
        if self.session.current_layout == "Model" {
            return None;
        }
        let pixel = f64::from(self.layout_world_per_pixel()?);
        (pixel.is_finite() && pixel > 0.0).then(|| pixel.log2().floor().exp2())
    }

    /// Only a top-level entity's own complex linetype uses the sheet pixel
    /// in tessellate_entity. The walks inside a reference depend on the
    /// viewport factor, which zooming the sheet does not change.
    fn sheet_zoom_keeps_walks(
        &self,
        viewport: Handle,
        old: ViewportLtBake,
        pixel: f64,
    ) -> bool {
        // Bound both the walk of direct members and the number of lookups
        // in the linetype table. Never descend into a block or an XREF.
        const MAX_HOSTS: usize = 8192;
        const MAX_TYPES: usize = 256;
        let model = self.model_space_block_handle();
        if model.is_null() || self.block_edit.block_edit_block.is_some() {
            return false;
        }
        let members = self.caches.block_members_cache.borrow();
        let Some((epoch, by_block)) = members.as_ref() else {
            return false;
        };
        let Some(hosts) = by_block.get(&model).filter(|v| v.len() <= MAX_HOSTS) else {
            return false;
        };
        if *epoch != self.epochs.geometry_epoch || self.entity_block_map().is_empty() {
            return false;
        }
        let mut sets = self.tessellation.viewport_sets.borrow_mut();
        let Some(set) = sets.get_mut(&viewport) else {
            return false;
        };
        let factor = old.factor;
        let from = old.pixel * f64::from(factor);
        let to = pixel * f64::from(factor);
        if set.lt != Some(ViewportLt { factor, min_period: from }) {
            return false;
        }
        let document = &self.session.document;
        let attached = self.session.visibility.marks().attached;
        if attached.is_none() && set.equivalent_detail == Some((*epoch, to)) {
            return true;
        }
        let mut patterns = FxHashMap::default();
        for &handle in hosts {
            let Some(entity) = document.get_entity(handle) else {
                return false;
            };
            // Construction history and attached graphics may pass additional
            // entities to tessellation with the viewport's threshold.
            if matches!(entity, EntityType::Solid3D(_) | EntityType::Surface(_))
                || attached.is_some_and(|store| store.has(handle))
            {
                return false;
            }
            let name = crate::scene::view::render::linetype_name_for_viewport(
                document, entity, Some(viewport),
            );
            if patterns.len() >= MAX_TYPES && !patterns.contains_key(name) {
                return false;
            }
            let pattern = patterns
                .entry(name)
                .or_insert_with(|| crate::catalog::linetypes::resolve_complex_lt(document, name));
            if let Some(pattern) = pattern {
                // A shared linetype can cross a pixel on just one entity:
                // the entity scale is independent of the pattern definition.
                let scale = document.header.linetype_scale as f32
                    * entity.common().linetype_scale as f32
                    * factor;
                let period = crate::scene::convert::tess::complex_lt_period(pattern, scale.max(1e-4));
                if !period.is_finite() || (period >= from) != (period >= to) {
                    return false;
                }
            }
        }
        if attached.is_none() {
            set.equivalent_detail = Some((*epoch, to));
        }
        true
    }

    /// How `viewport`'s complex linetypes are walked. What it baked stays
    /// while the view moves. Once it settles a change of factor or of a
    /// pixel that affects the walks bakes them again. A drawing with no
    /// complex linetype gets `None`, which
    /// leaves its resident set alone. `plot` takes the current factor and
    /// walks every pattern.
    pub(super) fn viewport_complex_lt(&self, viewport: Handle, plot: bool) -> Option<ViewportLt> {
        if !crate::catalog::linetypes::defines_complex_lt(&self.session.document) {
            return None;
        }
        let plot = plot || self.tessellation.complex_lt_plot.get();
        let factor = self.viewport_psltscale_factor(viewport)?;
        // A perspective view has no one pixel size.
        let perspective = matches!(
            self.session.document.get_entity(viewport),
            Some(EntityType::Viewport(vp)) if vp.status.perspective
        );
        let pixel = if plot || perspective {
            0.0
        } else {
            self.sheet_pixel().unwrap_or(0.0)
        };
        let moving = !plot && self.navigating_lod();
        let mut baked = self.tessellation.viewport_complex_lt_baked.borrow_mut();
        let bake = ViewportLtBake { factor, pixel };
        let holds = baked.get(&viewport).is_some_and(|old| {
            moving
                || *old == bake
                || (!plot
                    && !perspective
                    && old.factor == factor
                    && self.sheet_zoom_keeps_walks(viewport, *old, pixel))
                || (!plot
                    && !baked.values().any(|other| *other == bake)
                    && self.waits_for_walks(viewport, bake))
        });
        if !holds {
            baked.insert(viewport, bake);
            // Hit-testing reads the projected copy of the old set.
            self.caches
                .paper_projected_cache
                .borrow_mut()
                .remove(&viewport);
        }
        let bake = baked[&viewport];
        Some(ViewportLt {
            factor: bake.factor,
            min_period: bake.pixel * f64::from(bake.factor),
        })
    }

    /// Whether `viewport` keeps its old walks for now: those of `bake` are
    /// being made, or are to be ([`Self::make_walks_ahead`]).
    fn waits_for_walks(&self, viewport: Handle, bake: ViewportLtBake) -> bool {
        if cfg!(target_arch = "wasm32") {
            return false;
        }
        let epoch = self.epochs.geometry_epoch;
        if let Some(ahead) = self.tessellation.walks_ahead.borrow().get(&viewport) {
            if ahead.bake == bake && ahead.context.1 == epoch {
                return !ahead.ready();
            }
        }
        let shown = self
            .tessellation
            .viewport_sets
            .borrow()
            .get(&viewport)
            .and_then(|set| set.wires.upgrade());
        // Expanding a reference here costs all of it, few as its walks may be.
        let points: usize = shown
            .iter()
            .flat_map(|wires| wires.chunk_by(|a, b| a.name == b.name))
            .filter(|run| run.iter().any(WireModel::follows_scale))
            .flatten()
            .map(|wire| wire.points.len())
            .sum();
        let waits = points >= self.tessellation.walks_ahead_points.get();
        if crate::perf::enabled() {
            crate::perf_record!("[perf] walks-ahead points={points} waits={waits}");
        }
        if waits {
            self.tessellation.walks_wanted.set(Some((viewport, bake)));
        }
        waits
    }

    /// After `viewport`'s set `wires` was read for `spec`: has the walks it
    /// waits for made, and lets go of those it draws by now.
    pub(super) fn make_walks_ahead(
        &self,
        viewport: Handle,
        spec: &ViewSpec,
        lt: Option<ViewportLt>,
        wires: &Arc<Vec<WireModel>>,
    ) {
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        self.note_viewport_set(viewport, spec, lt, wires);
        let wanted = self.tessellation.walks_wanted.take().filter(|(of, _)| *of == viewport);
        let mut all = self.tessellation.walks_ahead.borrow_mut();
        let Some((_, bake)) = wanted else {
            let drawn = self.tessellation.viewport_complex_lt_baked.borrow().get(&viewport).copied();
            if all.get(&viewport).is_some_and(|ahead| Some(ahead.bake) == drawn) {
                all.remove(&viewport);
            }
            return;
        };
        let spec = &self.wire_view_spec(spec);
        let anno = self.effective_anno(spec.anno_override);
        let avp = self.model_style_viewport(spec.style_viewport);
        let next = ViewportLt {
            factor: bake.factor,
            min_period: bake.pixel * f64::from(bake.factor),
        };
        let mut kept = Runs::default();
        let mut jobs = Vec::new();
        // Objects shown faded or taken apart one by one are left to the patch.
        let visibility = &self.session.visibility;
        if self.highlights.count_display.is_none()
            && visibility.refedit_keep.is_none()
            && !visibility.block_visibility_reveal
            && visibility.resolved_notes.is_empty()
        {
            let document = &self.session.document;
            let cache = self.block_cache_arc_for(spec.annotation_scale, spec.all_visible, spec.style_viewport);
            let attached = visibility.marks().attached;
            for run in wires.chunk_by(|a, b| a.name == b.name) {
                if !run.iter().any(WireModel::follows_scale) {
                    continue;
                }
                let Some(handle) = Self::handle_from_wire_name(&run[0].name) else {
                    continue;
                };
                if attached.is_some_and(|store| store.has(handle)) {
                    continue;
                }
                let walks = document.get_entity(handle).and_then(|entity| {
                    crate::scene::convert::tess::reference_walks(
                        document,
                        entity,
                        avp,
                        spec.bg,
                        anno,
                        spec.annotation_scale,
                        &cache,
                        &next,
                        self.display_options(),
                    )
                });
                if let Some(walks) = walks {
                    kept.insert(handle, without_walks(run));
                    jobs.push((handle, walks));
                }
            }
        }
        if crate::perf::enabled() {
            crate::perf_record!(
                "[perf] walks-ahead {:.1}ms references={}",
                crate::perf::elapsed_ms(started),
                jobs.len()
            );
        }
        let ahead = WalksAhead {
            bake,
            context: self.walks_context(spec),
            layout: self.session.current_layout.clone(),
            kept,
            made: Arc::default(),
            cancelled: Arc::default(),
        };
        make_walks(jobs, Arc::clone(&ahead.made), Arc::clone(&ahead.cancelled));
        all.insert(viewport, ahead);
    }

    /// Notes the set `viewport` is drawn from. The one it was drawn from at
    /// another linetype scale, and nothing else, goes with its walks: a view
    /// seldom comes back to a zoom, and each kept its own.
    fn note_viewport_set(
        &self,
        viewport: Handle,
        spec: &ViewSpec,
        lt: Option<ViewportLt>,
        wires: &Arc<Vec<WireModel>>,
    ) {
        let mut shown = self.tessellation.viewport_sets.borrow_mut();
        let annotation = (spec.anno_override.map(f32::to_bits), spec.annotation_scale);
        if shown.get(&viewport).is_some_and(|set| {
            set.wires.as_ptr() == Arc::as_ptr(wires) && set.annotation == annotation && set.lt == lt
        }) {
            return;
        }
        let now = ViewportSet {
            wires: Arc::downgrade(wires),
            annotation,
            lt,
            equivalent_detail: None,
        };
        let Some(left) = shown.insert(viewport, now) else {
            return;
        };
        if left.lt == lt
            || left.lt.is_none()
            || left.annotation != annotation
            || left.wires.as_ptr() == Arc::as_ptr(wires)
            || shown.values().any(|set| set.wires.ptr_eq(&left.wires))
            || self.tessellation.resident_memo_backing.borrow().set.ptr_eq(&left.wires)
        {
            return;
        }
        let mut sets = self.tessellation.resident_wire_sets.borrow_mut();
        let key = sets
            .iter()
            .find_map(|(key, set)| (Arc::as_ptr(&set.wires) == left.wires.as_ptr()).then_some(*key));
        if let Some(set) = key.and_then(|key| sets.remove(&key)) {
            let source = Arc::as_ptr(&set.wires) as usize;
            self.caches.interaction_index_cache.borrow_mut().retain(|(_, of, _, _)| *of != source);
            crate::scene::reaper::retire_wires(set);
        }
    }

    /// What a run of the set of `spec` is drawn with, besides the linetype scale.
    fn walks_context(&self, spec: &ViewSpec) -> (u64, u64, u64) {
        let guard = crate::scene::tess_memo_guard(
            None,
            self.effective_anno(spec.anno_override),
            spec.annotation_scale,
            spec.all_visible,
            self.key_bg(spec.bg),
            self.model_style_viewport(spec.style_viewport),
        );
        (guard, self.epochs.geometry_epoch, crate::scene::text::sdf_atlas::generation())
    }

    /// The run of `handle` a worker made for the set of `spec`, which is being
    /// brought to the scale in force.
    pub(super) fn run_made_ahead(&self, handle: Handle, spec: &ViewSpec) -> Option<Vec<WireModel>> {
        let all = self.tessellation.walks_ahead.borrow();
        if all.is_empty() {
            return None;
        }
        let lt = self.tessellation.viewport_complex_lt.get()?;
        let context = self.walks_context(spec);
        all.values().find_map(|ahead| {
            let min_period = ahead.bake.pixel * f64::from(ahead.bake.factor);
            if ahead.context != context || lt != (ViewportLt { factor: ahead.bake.factor, min_period }) {
                return None;
            }
            let walks = ahead.made.get()?.0.get(&handle)?;
            Some(ahead.kept.get(&handle)?.iter().chain(walks).cloned().collect())
        })
    }

    /// Whether a view waits for walks a worker makes, or has just been given
    /// them: the app asks for a frame now and then until they are drawn.
    pub fn walks_pending(&self) -> bool {
        self.tessellation.walks_ahead.borrow().values().any(|ahead| {
            ahead.context.1 == self.epochs.geometry_epoch
                && ahead.layout == self.session.current_layout
                && ahead.made.get().is_none_or(|(_, at)| at.elapsed().as_millis() < 1000)
        })
    }
}

#[cfg(test)]
#[test]
fn what_is_kept_of_a_run_has_neither_walks_nor_empty_slots() {
    let line = WireModel::solid("1".into(), vec![[0.0; 3], [1.0, 0.0, 0.0]], [1.0; 4], false);
    let blank = WireModel::solid("1".into(), Vec::new(), [0.0; 4], false);
    assert_eq!(without_walks(&[line, blank.clone(), blank]).len(), 1);
}
