// Gradient fills, for `hatch.wgsl` and `hatch_texture.wgsl`: how much of its
// second colour a fill shows at a point. The shapes are those of the plots,
// `GradientBox::contours` and `GradientKind::blend`; `hatch_gpu::GradientShape`
// packs them.

const FILL_LINEAR: u32 = 2u;
const FILL_CYLINDER: u32 = 3u;
const FILL_CIRCLES: u32 = 4u;
const FILL_PARABOLAS: u32 = 5u;

fn gradient_blend(mode: u32, shape: vec4<f32>, across: f32, at: vec2<f32>) -> f32 {
    var share = 0.0;
    if mode == FILL_CIRCLES {
        // About `shape.xy`, from the radius `1 / shape.z` inwards.
        share = 1.0 - length(at - shape.xy) * shape.z;
    } else {
        let along = dot(at, shape.xy) - shape.z;
        if mode == FILL_PARABOLAS {
            // Down across the angle, sooner away from the axis.
            share = shape.w - dot(at, vec2<f32>(-shape.y, shape.x)) * across - along * along;
        } else {
            // From 0 to the peak at 1, and back `shape.w` times as fast.
            share = min(along, 1.0 - (along - 1.0) * shape.w);
        }
    }
    share = clamp(share, 0.0, 1.0);
    return select(sin(1.5707964 * share), share, mode == FILL_LINEAR);
}
