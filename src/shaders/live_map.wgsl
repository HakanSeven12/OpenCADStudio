@group(0) @binding(0) var map_picture: texture_2d<f32>;
@group(0) @binding(1) var map_sampler: sampler;

struct Corner {
    @location(0) clip: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) behind: vec3<f32>,
    @location(3) opacity: f32,
};

struct Shown {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) behind: vec3<f32>,
    @location(2) opacity: f32,
};

@vertex
fn vs_main(corner: Corner) -> Shown {
    let never_clipped_by_depth = 0.5 * corner.clip.w;
    var shown: Shown;
    shown.clip = vec4<f32>(corner.clip.xy, never_clipped_by_depth, corner.clip.w);
    shown.uv = corner.uv;
    shown.behind = corner.behind;
    shown.opacity = corner.opacity;
    return shown;
}

@fragment
fn fs_main(shown: Shown) -> @location(0) vec4<f32> {
    let picture = textureSample(map_picture, map_sampler, shown.uv);
    return vec4<f32>(mix(shown.behind, picture.rgb, shown.opacity), picture.a);
}
