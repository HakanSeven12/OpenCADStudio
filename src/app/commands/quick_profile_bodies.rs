//! The IFC objects and 3D bodies of a Quick Profile in the application:
//! what the drawing holds is taken here, cut on a worker, and handed back
//! to the pallet.

use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::quick_profile_bodies::{self as bodies, BodySource, IfcSource, Shape};
use crate::ui::window::quick_profile::{BodiesDone, BodyJob, BodyState, QuickProfileMsg};
use document::EntityType;
use glam::{DMat4, DVec3};
use iced::Task;

/// How close two ends of a cut must be to be joined: a tenth of a
/// millimetre.
const JOIN_METRES: f64 = 1e-4;

impl OpenCADStudio {
    /// Starts the cut of the IFC objects and bodies over for the profile in
    /// front in tab `i`, in the background: the cut under way stops. Nothing
    /// when the box is not ticked.
    pub(in crate::app) fn quick_profile_bodies(&mut self, i: usize) -> Task<Message> {
        let Some(BodyJob { profile, job, path, stop }) = self.palettes.quick_profile.start_bodies(self.tabs[i].id) else { return Task::none() };
        let (ifcs, solids) = self.quick_profile_body_sources(i);
        let tol = JOIN_METRES / crate::entities::civil::metres_per_unit(&self.tabs[i].scene.session.document);
        let work = move || bodies::cut(&ifcs, &solids, &path, tol, &stop).unwrap_or_default();
        let label = crate::tr!("quick-profile", "ifc-reading");
        crate::app::update::background_task_with_progress(label, None, work, move |cut| {
            Message::QuickProfile(QuickProfileMsg::BodiesCut { profile, job, cut: BodiesDone(std::sync::Arc::new(cut)) })
        })
    }

    /// The cut of the bodies of the profile in front in tab `i` when they are
    /// ticked and none has started: a section just opened.
    pub(in crate::app) fn quick_profile_bodies_pending(&mut self, i: usize) -> Task<Message> {
        let waiting = self.palettes.quick_profile.profile(self.tabs[i].id).is_some_and(|p| p.bodies.on && matches!(p.bodies.state, BodyState::Idle));
        if waiting { self.quick_profile_bodies(i) } else { Task::none() }
    }

    /// Lets the IFC files read for the pallet go once no tab has its IFC
    /// objects ticked.
    pub(in crate::app) fn quick_profile_bodies_release(&self) {
        if !self.palettes.quick_profile.needs_bodies() {
            bodies::release();
        }
    }

    /// What model space shows in tab `i` that the line can cut: the
    /// attached IFC files with their placing, the 3D solids, and the bodies
    /// of walls, doors, windows and multi-view blocks. Whatever is on a
    /// layer that is off or frozen is left out, as the drawing leaves it.
    pub(in crate::app) fn quick_profile_body_sources(&self, i: usize) -> (Vec<IfcSource>, Vec<BodySource>) {
        let scene = &self.tabs[i].scene;
        let doc = &scene.session.document;
        let base = self.tabs[i].current_path.as_deref().and_then(std::path::Path::parent).map(std::path::Path::to_path_buf).unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let model = scene.model_space_block_handle();
        let Some(record) = doc.block_records.iter().find(|r| r.handle == model) else { return (Vec::new(), Vec::new()) };
        let shown = |e: &EntityType| {
            let common = e.common();
            !common.invisible && doc.layers.get(&common.layer).is_none_or(|l| !l.flags.off && !l.flags.frozen)
        };
        let (mut ifcs, mut solids) = (Vec::new(), Vec::new());
        let look = crate::entities::arch::Look::new(doc, None);
        for &handle in &record.entity_handles {
            let Some(entity) = doc.get_entity(handle).filter(|e| shown(e)) else { continue };
            match entity {
                EntityType::Insert(insert) => {
                    let Some(block) = doc.block_records.get(&insert.block_name) else { continue };
                    if !(block.flags.is_xref || block.flags.is_xref_overlay) || !crate::io::xref::ifc_slice::is_ifc(std::path::Path::new(&block.xref_path)) {
                        continue;
                    }
                    let t = crate::scene::render_graph::insert_transform(doc, insert);
                    ifcs.push(IfcSource { name: block.name.clone(), path: crate::io::xref::resolve_path(&block.xref_path, &base), to_drawing: matrix(|p| t.apply(p)) });
                }
                EntityType::Extended(extended) => {
                    let (document::entities::ExtendedEntityData::Arch(data) | document::entities::ExtendedEntityData::Aec(data)) = &extended.data else { continue };
                    let label = match data.dxf_name.as_str() {
                        "AEC_WALL" => crate::tr!("quick-profile", "body-wall"),
                        "AEC_DOOR" => crate::tr!("quick-profile", "body-door"),
                        "AEC_WINDOW" => crate::tr!("quick-profile", "body-window"),
                        "AEC_STAIR" => crate::tr!("quick-profile", "body-stair"),
                        _ => crate::tr!("quick-profile", "body-block"),
                    };
                    let body = match crate::entities::arch::model_block(entity, doc) {
                        Some(insert) => crate::entities::arch::block_body(doc, &insert.block_name).map(|b| {
                            let t = insert.get_transform();
                            let m = matrix(|p| t.apply(p));
                            b.triangles.iter().map(|tri| tri.map(|p| m.transform_point3(p))).collect::<Vec<_>>()
                        }),
                        None => crate::entities::arch::body(entity, doc, &look).map(|b| b.triangles),
                    };
                    if let Some(faces) = body.filter(|f| !f.is_empty()) {
                        let (low, high) = faces.iter().flatten().fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
                        solids.push(BodySource { label, shape: Shape::Faces(faces), low, high });
                    }
                }
                EntityType::Solid3D(solid) => {
                    // A solid read from the file has no body in memory until
                    // it is edited: its file record gives it, as drawing
                    // views take it.
                    let Some(brep) = scene.models.solid_models.get(&handle).cloned().or_else(|| crate::scene::convert::solid3d_tess::solid_record(solid)) else { continue };
                    let Some((low, high)) = crate::scene::model::solid_model::extent(&brep) else { continue };
                    solids.push(BodySource { label: crate::tr!("quick-profile", "body-solid"), shape: Shape::Solid(brep), low: DVec3::from(low), high: DVec3::from(high) });
                }
                _ => {}
            }
        }
        (ifcs, solids)
    }
}

/// The affine map `apply` as a matrix, read off where it takes the origin
/// and the three unit lengths.
fn matrix(apply: impl Fn(document::types::Vector3) -> document::types::Vector3) -> DMat4 {
    let at = |x: f64, y: f64, z: f64| {
        let p = apply(document::types::Vector3::new(x, y, z));
        DVec3::new(p.x, p.y, p.z)
    };
    let o = at(0., 0., 0.);
    DMat4::from_cols((at(1., 0., 0.) - o).extend(0.), (at(0., 1., 0.) - o).extend(0.), (at(0., 0., 1.) - o).extend(0.), o.extend(1.))
}
