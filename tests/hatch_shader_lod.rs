const STORAGE_SHADER: &str = include_str!("../src/shaders/hatch.wgsl");
const TEXTURE_SHADER: &str = include_str!("../src/shaders/hatch_texture.wgsl");
const DRAW_ORDER_SHADER: &str = include_str!("../src/shaders/draw_order.wgsl");
const GRADIENT_SHADER: &str = include_str!("../src/shaders/gradient.wgsl");

fn assert_crowded_lines_thin(source: &str, name: &str) {
    let composed = format!("{DRAW_ORDER_SHADER}\n{GRADIENT_SHADER}\n{source}");
    let module = naga::front::wgsl::parse_str(&composed)
        .unwrap_or_else(|error| panic!("{name} WGSL must parse: {error}"));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .unwrap_or_else(|error| panic!("{name} WGSL must validate: {error}"));

    assert!(
        source.contains("fn thinning_stride") && source.contains("thinning_stride(abs(line_step)"),
        "{name} must thin each family's crowded lines"
    );
    assert!(
        !source.contains("all_families_subpixel"),
        "{name} must not swap crowded lines for a solid tone"
    );
    assert!(
        !source.contains("if is_subpixel") && !source.contains("visible_families"),
        "{name} must not skip individual families"
    );
    assert!(
        !source.contains("min_spacing_world"),
        "{name} must not solid-fill a complex pattern because of one dense family"
    );
}

#[test]
fn storage_hatch_thins_crowded_lines_instead_of_filling() {
    assert_crowded_lines_thin(STORAGE_SHADER, "storage hatch");
}

#[test]
fn texture_hatch_thins_crowded_lines_instead_of_filling() {
    assert_crowded_lines_thin(TEXTURE_SHADER, "texture hatch");
}
