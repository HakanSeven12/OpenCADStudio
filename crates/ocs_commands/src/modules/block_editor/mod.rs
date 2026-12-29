//! Contextual "Block Editor" ribbon tab, shown only while a BEDIT session is
//! open: saving or discarding the block, attribute definitions, and the
//! constraint tools that drive parametric blocks.


pub mod action;
pub mod action_bar;
pub mod action_set;
pub mod alignment;
pub mod associate;
pub mod construction;
pub mod distance_parameter;
pub mod grip_set;
pub mod lookup_action;
pub mod orientation_parameter;
pub mod parameter_set;
pub mod point_parameter;
pub mod reset;
pub mod single_parameter;
pub mod visibility_parameter;

/// The alignment command for the first alignment grip of `insert`, as the
/// alignment benchmark drives it.
#[doc(hidden)]
pub fn bench_start_alignment_command(
    scene: &crate::scene::Scene,
    insert: document::Handle,
) -> Option<Box<dyn crate::command::CadCommand>> {
    let alignment = scene.alignment_grips(insert).into_iter().next()?;
    let targets =
        crate::scene::block_alignment::Targets::from_scene(scene, insert, alignment.plane);
    let cached_wires =
        scene.wires_for_entities(&[document::EntityType::Insert(Box::new(alignment.reference.clone()))]);
    Some(Box::new(alignment::AlignmentCommand::with_cached_wires(
        1,
        alignment,
        targets,
        cached_wires,
    )))
}
