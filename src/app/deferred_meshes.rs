//! The solids an open leaves to a background job.
//!
//! A drawing of solids imported from STEP can hold bodies that take minutes to
//! mesh: their ACIS data is lifted to a B-rep, seam by seam, before it can be
//! tessellated. An interactive open no longer waits for them. It shows the
//! drawing with its small solids, and a job meshes the rest, largest first,
//! while the drawing is in use. The status bar shows the job with a progress
//! bar, and the meshes are installed in batches as they arrive. A command that
//! needs every solid (plotting, exporting, FLATSHOT) waits for the rest first.

use crate::app::background_jobs::JobGuard;
use crate::app::OpenCADStudio;
use crate::scene::{DeferredMesh, DeferredMeshJob, MeshBuildSettings};
use iced::time::{Duration, Instant};
use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

/// Arrived meshes are installed at most this often while the job runs: each
/// install has the drawing's geometry drawn again.
const INSTALL_EVERY: Duration = Duration::from_millis(1500);

/// Commands that read every solid's mesh: they wait for the job.
const NEEDS_EVERY_SOLID: &[&str] = &[
    "PLOT",
    "PREVIEW",
    "PUBLISH",
    "EXPORT",
    "EXPORTPDF",
    "EXPORTLAYOUT",
    "EXPORTTOAUTOCAD",
    "FLATSHOT",
    "PNGOUT",
    "JPGOUT",
    "BMPOUT",
    "TIFOUT",
    "SAVEIMG",
    "RENDER",
    "STLOUT",
    "3DPRINT",
    "MASSPROP",
    "INTERFERE",
];

/// What the job sends.
enum Feed {
    Mesh(DeferredMesh),
    /// The job is over; the status-bar entry goes once its meshes are in.
    Done(JobGuard),
}

/// One drawing's background mesh job, as the UI thread follows it.
pub(crate) struct DeferredMeshFeed {
    tab_id: u64,
    generation: u64,
    feed: Receiver<Feed>,
    arrived: Vec<DeferredMesh>,
    last_install: Instant,
}

impl DeferredMeshFeed {
    /// Take what arrived and install it when due. Returns whether the job is
    /// over and everything it built is in.
    fn pump(&mut self, scene: &mut crate::scene::Scene) -> bool {
        let mut over = false;
        let mut guard = None;
        loop {
            match self.feed.try_recv() {
                Ok(Feed::Mesh(mesh)) => self.arrived.push(mesh),
                Ok(Feed::Done(done)) => {
                    guard = Some(done);
                    over = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    over = true;
                    break;
                }
            }
        }
        if !self.arrived.is_empty() && (over || self.last_install.elapsed() >= INSTALL_EVERY) {
            scene.install_deferred_meshes(std::mem::take(&mut self.arrived));
            self.last_install = Instant::now();
        }
        // Released only now, with the last meshes in: the status bar keeps the
        // job, and the window keeps waking, until then.
        drop(guard);
        over
    }
}

/// Mesh `jobs` on a thread of their own, largest first, sending each mesh as
/// it is built.
fn spawn(jobs: Vec<DeferredMeshJob>, settings: MeshBuildSettings) -> Receiver<Feed> {
    let total = jobs.len().max(1);
    let percent = Arc::new(AtomicU16::new(0));
    let guard = crate::app::background_jobs::register(
        crate::tf!("Building 3D solids ({total})").into_owned(),
        Some(Arc::clone(&percent)),
    );
    let (sender, feed) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("deferred-meshes".into())
        .spawn(move || {
            let done = AtomicUsize::new(0);
            // A panic in one body's kernel must not lose the others, nor the
            // status-bar entry.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                crate::par::background(|| {
                    use crate::par::prelude::*;
                    jobs.par_iter().with_max_len(1).for_each(|job| {
                        let mesh = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            crate::scene::build_deferred_mesh(job, settings)
                        }))
                        .unwrap_or(DeferredMesh {
                            handle: job.handle,
                            key: job.key,
                            settings,
                            mesh: None,
                        });
                        let _ = sender.send(Feed::Mesh(mesh));
                        let count = done.fetch_add(1, Ordering::Relaxed) + 1;
                        percent.store((count * 100 / total) as u16, Ordering::Relaxed);
                    });
                });
            }));
            let _ = sender.send(Feed::Done(guard));
        });
    if let Err(error) = spawned {
        log::warn!("deferred meshes: no thread ({error})");
    }
    feed
}

impl OpenCADStudio {
    /// Whether an open now may show its drawing before every solid is meshed:
    /// an interactive open. A script, an automation session or a headless run
    /// reads the drawing whole as soon as it is open.
    pub(in crate::app) fn solids_mesh_in_background(&self) -> bool {
        !self.lifecycle.headless
            && !(self.control.enabled && self.control.automation_seen)
            && !self.script_answers()
    }

    /// Start meshing the solids the open of tab `i` left, or mesh them now when
    /// nothing may wait for them.
    pub(in crate::app) fn start_deferred_meshes(&mut self, i: usize, handles: &[document::Handle]) {
        if handles.is_empty() {
            return;
        }
        if !self.solids_mesh_in_background() {
            self.tabs[i].scene.finish_pending_meshes();
            return;
        }
        let jobs = self.tabs[i].scene.take_deferred_mesh_jobs(handles);
        if jobs.is_empty() {
            self.tabs[i].scene.finish_pending_meshes();
            return;
        }
        let settings = self.tabs[i].scene.mesh_build_settings();
        self.command_line.push_info(
            crate::tf!(
                "{count} 3D solids are being built in the background; the drawing can be used meanwhile.",
                count = jobs.len()
            )
            .as_ref(),
        );
        let feed = spawn(jobs, settings);
        self.file_jobs.deferred_meshes.push(DeferredMeshFeed {
            tab_id: self.tabs[i].id,
            generation: self.tabs[i].document_generation,
            feed,
            arrived: Vec::new(),
            last_install: Instant::now(),
        });
    }

    /// Install the meshes the jobs have built since the last call.
    pub(in crate::app) fn pump_deferred_meshes(&mut self) {
        if self.file_jobs.deferred_meshes.is_empty() {
            return;
        }
        let mut feeds = std::mem::take(&mut self.file_jobs.deferred_meshes);
        let tabs = &mut self.tabs;
        feeds.retain_mut(|feed| {
            // A closed or replaced drawing drops its feed; the job's sends then
            // fail and it ends on its own.
            let Some(tab) = tabs
                .iter_mut()
                .find(|tab| tab.id == feed.tab_id && tab.document_generation == feed.generation)
            else {
                return false;
            };
            !feed.pump(&mut tab.scene)
        });
        self.file_jobs.deferred_meshes = feeds;
    }

    /// Before a command that reads every solid's mesh: build the solids still
    /// waiting in the active drawing now (the ones being lifted are waited for,
    /// not lifted again).
    pub(in crate::app) fn finish_deferred_meshes_before(&mut self, cmd: &str) {
        let name = cmd
            .trim()
            .trim_start_matches(['_', '.', '-', '+'])
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        if !NEEDS_EVERY_SOLID.contains(&name.as_str()) {
            return;
        }
        let i = self.active_tab;
        let Some(tab) = self.tabs.get_mut(i) else { return };
        if !tab.scene.has_pending_meshes() {
            return;
        }
        let built = tab.scene.finish_pending_meshes();
        self.command_line.push_info(
            crate::tf!("{built} 3D solids finished before {name}.", built = built, name = name).as_ref(),
        );
    }
}
