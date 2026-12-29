//! What a plot fills of a shaded view: the faces of its solids, in the light the screen
//! shows them in, and its 3D faces.

use super::painting::{painted, Paint, Painted};
use super::*;
use crate::scene::model::wire_model::WireName;
use crate::scene::view::render::{
    resolve_rules_for_bg, DEFAULT_AMBIENT, DEFAULT_LIGHTS, FACE3D_SHADE,
};
use crate::scene::Scene;

/// What faces are filled with.
struct Look {
    /// The fill, before it has corners.
    fill: WireModel,
    /// How the light falls on a face of a solid. A 3D face is not lit.
    lit: Option<Lit>,
}

struct Lit {
    /// Its colour out of the light.
    ambient: [f32; 3],
    /// Light from behind counts too.
    two_sided: bool,
}

impl Scene {
    /// The faces of the solids `meshes` and the 3D faces of `wires` as `sight` shows them,
    /// in the order to paint them. The fills of the 3D faces are taken out of `wires`.
    pub(in crate::scene) fn shaded_faces(
        &self,
        sight: Sight,
        meshes: &[Arc<MeshLodSet>],
        wires: &mut [WireModel],
    ) -> Vec<WireModel> {
        let mut looks = Vec::new();
        let mut faces = Vec::new();
        for set in meshes {
            self.faces_of_solid(set, &mut looks, &mut faces);
        }
        let revealed = !self.session.visibility.revealed.is_empty();
        for wire in wires {
            let plots = || {
                let object = Self::handle_from_wire_name(&wire.name).filter(|_| revealed);
                wire.plot_visible && !object.is_some_and(|object| self.reveal_only(object))
            };
            if !wire.fill_is_3d || wire.fill_tris.is_empty() || !plots() {
                continue;
            }
            let corners: Vec<DVec3> = (0..wire.fill_tris.len())
                .map(|i| fill_corner(wire, i))
                .collect();
            let mut fill = WireModel {
                geom: Arc::default(),
                ..wire.clone()
            };
            set_fill(wire, &[]);
            resolve_rules_for_bg(std::slice::from_mut(&mut fill), self.current_bg());
            fill.bg_adapt = None;
            let [r, g, b, alpha] = fill.color;
            let [r, g, b] = [r, g, b].map(|channel| channel * FACE3D_SHADE);
            fill.color = [r, g, b, alpha];
            for corners in corners.as_chunks::<3>().0 {
                faces.push(Paint {
                    corners: *corners,
                    look: looks.len(),
                    opaque: alpha >= OPAQUE,
                });
            }
            looks.push(Look { fill, lit: None });
        }
        painted(sight, faces)
            .into_iter()
            .map(|painted| looks[painted.look].filled(&sight, &painted))
            .collect()
    }

    fn faces_of_solid(&self, set: &MeshLodSet, looks: &mut Vec<Look>, faces: &mut Vec<Paint>) {
        let Some(object) = set.entity_handle().filter(|_| self.mesh_set_plots(set)) else {
            return;
        };
        let mut corners = Vec::new();
        faces_of_mesh(set, &mut corners);
        // An analysis may give each face a colour of its own.
        let mut known: rustc_hash::FxHashMap<_, usize> = Default::default();
        for (triangle, face) in corners.into_iter().enumerate() {
            let (material, color) = set.face_look(triangle);
            let [r, g, b, alpha] = color;
            let ambient = material.map_or([r, g, b], |material| material.ambient);
            let two_sided = material.is_none_or(|material| material.two_sided);
            let key = (color.map(f32::to_bits), ambient.map(f32::to_bits), two_sided);
            let look = *known.entry(key).or_insert_with(|| {
                let name = WireName::from_handle(object);
                let mut fill = WireModel::solid_named(name, Vec::new(), color, false);
                fill.fill_is_3d = true;
                fill.set_effective_layer(set.effective_layer.clone());
                let lit = Some(Lit { ambient, two_sided });
                looks.push(Look { fill, lit });
                looks.len() - 1
            });
            faces.push(Paint {
                corners: face.corners,
                look,
                opaque: alpha >= OPAQUE,
            });
        }
    }
}

impl Look {
    fn filled(&self, sight: &Sight, painted: &Painted) -> WireModel {
        let mut fill = self.fill.clone();
        set_fill(&mut fill, &painted.corners);
        if let Some(Lit { ambient, two_sided }) = &self.lit {
            // The light hangs from the viewer.
            let direct: f64 = DEFAULT_LIGHTS
                .iter()
                .map(|(from, strength)| {
                    let from = from.as_dvec3().normalize();
                    let [right, up, eye] = sight.axes;
                    let from = right * from.x + up * from.y + eye * from.z;
                    let falls = painted.normal.dot(from);
                    let falls = if *two_sided { falls.abs() } else { falls.max(0.0) };
                    falls * f64::from(*strength)
                })
                .sum();
            let direct = direct as f32;
            let [r, g, b, alpha] = fill.color;
            // Colour 7 is white in the light and black out of it. No tone may end as
            // either, which a sheet swaps for the other.
            let neutral = |color: [f32; 3]| color == [1.0; 3] || color == [0.0; 3];
            let own = [r, g, b];
            let tone = |channel: usize| match neutral(own) && neutral(*ambient) {
                true => direct,
                false => ambient[channel] * DEFAULT_AMBIENT + own[channel] * direct,
            };
            let [r, g, b] = [0, 1, 2].map(|channel| tone(channel).clamp(0.001, 0.999));
            fill.color = [r, g, b, alpha];
        }
        fill
    }
}

#[cfg(test)]
mod tests;
