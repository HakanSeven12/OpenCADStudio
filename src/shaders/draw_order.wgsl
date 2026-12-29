// Positive draw order moves geometry towards the camera. In dense blocks,
// child ranks occupy a narrow fraction of the INSERT depth band: a 0.001
// NDC bias can quantize two overlapping lines/masks to the same depth value,
// especially after changing view/zoom. Use a wider, yet bounded range for
// CAD 2D draw order. Limit displacement to less than half the available
// clip-space room, so we never push valid geometry across near/far planes.
// This is a screen-only GPU change; PDF order uses its own stable sorting.
//
// A viewport keeps all of that order except in the 3-D wireframe, where true
// depth decides overlaps: there only a hundredth of it is left
// (`Pipeline::set_draw_order_share`), far below any real gap in depth yet
// enough to settle objects in one plane, such as a line drawn on a hatch.
@group(0) @binding(8) var<uniform> draw_order_share: vec4<f32>;

// Seen straight from above in any style but the 2-D wireframe
// (`draw_order_share.y` is 2), an object marked as the ground the drawing is
// made on (`scene::backdrop`) goes to the far end of the depth range, in its
// true depth among its like. So it hides no line, text or solid of the drawing,
// whatever its height. Its order comes with `BACKDROP` added.
const BACKDROP: f32 = 4.0;

fn backdrop(order: f32) -> bool {
    return order > 3.0;
}

fn beneath_the_drawing(clip: vec4<f32>) -> vec4<f32> {
    if draw_order_share.y < 1.5 || clip.z < 0.0 || clip.z > clip.w {
        return clip;
    }
    return vec4<f32>(clip.xy, clip.w - (clip.w - clip.z) / 16.0, clip.w);
}

fn is_wireframe_2d() -> bool {
    return abs(draw_order_share.y - 1.0) < 0.5;
}

fn is_wireframe_3d() -> bool {
    return draw_order_share.x < 1.0;
}

// A wireframe has no faces, so no edge of a mesh has to stay on one.
fn is_wireframe() -> bool {
    return is_wireframe_2d() || is_wireframe_3d();
}

// The place in the depth range of what the order alone sorts. Only for what is
// inside the clip volume, so what the view clips stays clipped. Orders run from
// 0 to 2 (`Scene::draw_depth_map`), and a drawing read from a file spreads a
// block's members over all of it: the whole range maps into the depth, or
// everything past 1 would tie.
fn by_order_alone(clip: vec4<f32>, order: f32) -> vec4<f32> {
    if clip.z < 0.0 || clip.z > clip.w {
        return clip;
    }
    return vec4<f32>(clip.xy, clip.w * (0.5 - 0.225 * clamp(order, -2.0, 2.0)), clip.w);
}

fn apply_draw_order(clip: vec4<f32>, order: f32) -> vec4<f32> {
    // An instance hidden in place carries a depth no entity ever has: send it
    // outside the clip volume so it draws nothing until it is written back.
    if order > 1.0e30 {
        return vec4<f32>(2.0, 2.0, 2.0, 1.0);
    }
    if backdrop(order) {
        let own = order - BACKDROP;
        // A 3-D wireframe has no faces to tell heights apart: seen from above
        // the order sorts the ground, as on paper, or the bare net of a terrain
        // would lie over the photo drawn on it.
        if is_wireframe_3d() && draw_order_share.y > 1.5 {
            return beneath_the_drawing(by_order_alone(clip, own));
        }
        return beneath_the_drawing(in_draw_order(clip, own));
    }
    return in_draw_order(clip, order);
}

fn in_draw_order(clip: vec4<f32>, order: f32) -> vec4<f32> {
    // The page of a layout (order below -1, see `Scene::paper_sheet_fill`) is
    // the canvas: inside the depth range it goes to the far end, behind
    // whatever the sheet holds at any Z. Paper space is seen straight down,
    // and a sheet can hold objects far off its plane; a bias alone left those
    // behind the page's plane hidden by it. Outside the range it stays
    // clipped, like any other geometry.
    if order < -1.5 && clip.z >= 0.0 && clip.z <= clip.w {
        return vec4<f32>(clip.xy, clip.w * (1.0 - 1.0e-6), clip.w);
    }
    let kept = order * draw_order_share.x;
    // The 2-D wireframe sets the depth by the order alone: what is drawn later
    // lies over what is drawn before it, whatever their heights.
    if is_wireframe_2d() && clip.z >= 0.0 && clip.z <= clip.w {
        return by_order_alone(clip, kept);
    }
    let room = 0.5 * max(0.0, min(clip.z, clip.w - clip.z));
    let scale = min(0.02 * max(clip.w, 0.0), room / (1.0 + abs(kept)));
    return vec4<f32>(clip.xy, clip.z - kept * scale, clip.w);
}

// Draw order only sorts 2D among itself. The depth of the filled 3D meshes and
// 3-D faces in front, written before any 2D by a pass of its own
// (`Pipeline::render`), still hides a fragment whose real depth (`raw`, the clip
// z and w before `apply_draw_order`) is behind them, however far its order moved
// it forward.
// A fragment on a mesh's face is not behind it: that pass leaves the faces a
// few pixels' slope further back. Overlays drawn over everything (selection,
// previews) turn this off.
// A plain float texture, not `texture_depth_2d`: GLSL (OpenGL, WebGL) has no
// `textureLoad` from a depth texture.
@group(0) @binding(7) var mesh_depth: texture_2d<f32>;
override hidden_by_meshes: bool = true;

// See-through lines blend over what lies under them, so they are drawn after
// it (`Pipeline::render`). They write depth like any line: drawn earlier, they
// would keep out whatever is under them and drawn after them, and cut holes in
// it. 0 draws every line, 1
// leaves the see-through ones to that later pass while the view has any
// (`draw_order_share.z`), 2 draws only those.
override line_pass: i32 = 0;

fn left_to_other_pass(alpha: f32, transparency_enable: f32) -> bool {
    let see_through = alpha < 0.999 && transparency_enable > 0.5;
    if line_pass == 2 {
        return !see_through;
    }
    return line_pass == 1 && see_through && draw_order_share.z > 0.5;
}

// Text is smooth at its edges, so it too is drawn after what lies under it and
// before what lies over it. 0 draws every text, 1 the texts below the highest
// see-through line or fill (`draw_order_share.w`), 2 the others.
override text_pass: i32 = 0;

fn text_in_other_pass(order: f32) -> bool {
    let below = order < draw_order_share.w;
    return (text_pass == 1 && !below) || (text_pass == 2 && below);
}

fn behind_meshes(frag: vec4<f32>, raw: vec2<f32>) -> bool {
    if !hidden_by_meshes || raw.y <= 0.0 {
        return false;
    }
    let size = vec2<i32>(textureDimensions(mesh_depth));
    let pixel = vec2<i32>(floor(frag.xy));
    if any(pixel < vec2<i32>(0)) || any(pixel >= size) {
        return false;
    }
    return raw.x / raw.y > textureLoad(mesh_depth, pixel, 0).x;
}
