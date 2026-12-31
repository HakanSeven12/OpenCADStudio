//! MATCHPROP special-property kernels (#281).
//!
//! Free functions shared by the MATCHPROP handler and headless callers
//! (buttons, MCP, plugins). No `OpenCADStudio` state required.

/// MATCHPROP special properties (#281): copy every STYLE-affecting field from
/// `src` to `dst` when the destination supports it — never content (text
/// strings, block names) or placement (positions, rotations of the object
/// itself). Text formatting crosses TEXT ↔ MTEXT; the dimension style crosses
/// Dimension / Leader / Tolerance.
pub fn match_special_props(
    src: &document::EntityType,
    dst: &mut document::EntityType,
    opts: &MatchOpts,
) {
    use document::EntityType as E;

    match_text_format(src, dst, opts);
    match_dimension_style(src, dst, opts);

    // Hatch pattern / gradient — everything but the boundary.
    if let (true, E::Hatch(sh), E::Hatch(dh)) = (opts.has(MatchOpts::HATCH), src, dst as &mut E) {
        dh.pattern = sh.pattern.clone();
        dh.pattern_type = sh.pattern_type;
        dh.pattern_angle = sh.pattern_angle;
        dh.pattern_scale = sh.pattern_scale;
        dh.is_solid = sh.is_solid;
        dh.is_double = sh.is_double;
        dh.style = sh.style;
        dh.gradient_color = sh.gradient_color.clone();
    }

    // Polyline display style crosses lightweight and legacy 2D polylines.
    // Per-vertex/tapered widths are resampled over the destination vertices;
    // they must not be flattened into the source's constant-width field.
    if let Some(style) =
        PolylineMatchStyle::from_entity(src).filter(|_| opts.has(MatchOpts::POLYLINE))
    {
        style.apply_to(dst);
    }

    if let (true, E::Leader(sl), E::Leader(dl)) = (opts.has(MatchOpts::DIM), src, dst as &mut E) {
        dl.arrow_enabled = sl.arrow_enabled;
        dl.path_type = sl.path_type;
        dl.hookline_direction = sl.hookline_direction;
        dl.hookline_enabled = sl.hookline_enabled;
        dl.override_color = sl.override_color;
        dl.dimension_gap = sl.dimension_gap;
        dl.arrowhead_type = sl.arrowhead_type;
        dl.arrow_size = sl.arrow_size;
        dl.byblock_color = sl.byblock_color;
    }
    if let (true, E::Tolerance(st), E::Tolerance(dt)) =
        (opts.has(MatchOpts::DIM), src, dst as &mut E)
    {
        dt.dimension_style_handle = st.dimension_style_handle;
        dt.text_height = st.text_height;
        dt.dimension_gap = st.dimension_gap;
    }

    // Paper-space geometry and view position stay; viewport display/plot
    // styling and effective scale follow the source.
    if let (true, E::Viewport(sv), E::Viewport(dv)) =
        (opts.has(MatchOpts::VIEWPORT), src, dst as &mut E)
    {
        match_viewport(sv, dv);
    }

    if let (true, E::Table(st), E::Table(dt)) = (opts.has(MatchOpts::TABLE), src, dst as &mut E) {
        dt.table_style_handle = st.table_style_handle;
        dt.base_style = st.base_style.clone();
        dt.override_flag = st.override_flag;
        dt.override_border_color = st.override_border_color;
        dt.override_border_line_weight = st.override_border_line_weight;
        dt.override_border_visibility = st.override_border_visibility;
        dt.legacy_style_override = st.legacy_style_override.clone();
        dt.legacy_border_colors = st.legacy_border_colors.clone();
        dt.legacy_border_line_weights = st.legacy_border_line_weights.clone();
        dt.legacy_border_visibility = st.legacy_border_visibility.clone();
    }

    // Multi-line style: the display switch, like the images below.
    if let (true, E::MLine(sm), E::MLine(dm)) =
        (opts.has(MatchOpts::DISPLAY), src, dst as &mut E)
    {
        dm.style_handle = sm.style_handle;
        dm.style_name = sm.style_name.clone();
        dm.style_element_count = sm.style_element_count;
        dm.justification = sm.justification;
        dm.scale_factor = sm.scale_factor;
        // Stored segment offsets bake the old style into each vertex. Empty
        // data deliberately selects the renderer's style-derived fallback.
        for vertex in &mut dm.vertices {
            vertex.segments.clear();
        }
    }

    // MultiLeader style + every style-affecting override; content and
    // geometry (leader points, text, block handle) stay.
    if let (true, E::MultiLeader(sm), E::MultiLeader(dm)) =
        (opts.has(MatchOpts::MLEADER), src, dst as &mut E)
    {
        match_multileader(sm, dm);
    }

    // External-reference identity, placement and clip geometry stay. Only
    // display controls/appearance are matched, under the display switch.
    if let (true, E::RasterImage(si), E::RasterImage(di)) =
        (opts.has(MatchOpts::DISPLAY), src, dst as &mut E)
    {
        di.flags = si.flags;
        di.clipping_enabled = si.clipping_enabled;
        di.brightness = si.brightness;
        di.contrast = si.contrast;
        di.fade = si.fade;
        di.clip_boundary.clip_mode = si.clip_boundary.clip_mode;
    }
    if let (true, E::Wipeout(sw), E::Wipeout(dw)) =
        (opts.has(MatchOpts::DISPLAY), src, dst as &mut E)
    {
        dw.flags = sw.flags;
        dw.clipping_enabled = sw.clipping_enabled;
        dw.brightness = sw.brightness;
        dw.contrast = sw.contrast;
        dw.fade = sw.fade;
        dw.clip_mode = sw.clip_mode;
    }
    if let (true, E::Underlay(su), E::Underlay(du)) =
        (opts.has(MatchOpts::DISPLAY), src, dst as &mut E)
    {
        du.flags = su.flags;
        du.contrast = su.contrast;
        du.fade = su.fade;
        du.clip_inverted = su.clip_inverted;
    }

    // Centre marks: size, gap, extension and whether extensions show; the
    // source circle, rotation and grip-adjusted lengths stay. A relative
    // size or gap keeps its ratio to the destination's own diameter.
    // Centre lines are rebuilt from their source lines caller-side.
    if let (true, E::Line(sl), E::Line(dl)) = (opts.has(MatchOpts::CENTER), src, dst as &mut E) {
        match_center_mark(sl, dl);
    }
}

/// The dimension style and the automatic text place, between dimensions, leaders
/// and tolerances.
fn match_dimension_style(
    src: &document::EntityType,
    dst: &mut document::EntityType,
    opts: &MatchOpts,
) {
    use document::EntityType as E;

    // Dimension style name crosses the three dim-styled families.
    let dim_style = match src {
        _ if !opts.has(MatchOpts::DIM) => None,
        E::Dimension(d) => Some(d.base().style_name.clone()),
        E::Leader(l) => Some(l.dimension_style.clone()),
        E::Tolerance(t) => Some(t.dimension_style_name.clone()),
        _ => None,
    };
    // Text placement: a source whose text sits where its style puts it
    // sends the destination's text back to that automatic place (the style
    // overrides carry DIMTAD / DIMJUST / DIMTMOVE ...). A moved source text
    // has no portable meaning, so the destination keeps its own point.
    if let (true, E::Dimension(sd), E::Dimension(dd)) = (opts.has(MatchOpts::DIM), src, dst as &mut E) {
        if !sd.base().text_user_positioned {
            let b = dd.base_mut();
            b.text_middle_point = document::types::Vector3::ZERO;
            b.insertion_point = document::types::Vector3::ZERO;
            b.text_user_positioned = false;
            b.attachment_point = sd.base().attachment_point;
            b.text_rotation = sd.base().text_rotation;
        }
    }
    if let Some(ds) = dim_style {
        match dst {
            E::Dimension(d) => d.base_mut().style_name = ds,
            E::Leader(l) => l.dimension_style = ds,
            E::Tolerance(t) => t.dimension_style_name = ds,
            _ => {}
        }
    }
}

/// The text format, between TEXT, MTEXT and attributes.
fn match_text_format(
    src: &document::EntityType,
    dst: &mut document::EntityType,
    opts: &MatchOpts,
) {
    use document::EntityType as E;

    // Text-ish source formatting.
    let text_fmt = match src {
        _ if !opts.has(MatchOpts::TEXT) => None,
        E::Text(t) => Some((
            t.style.clone(),
            t.height,
            Some(t.width_factor),
            Some(t.oblique_angle),
        )),
        E::MText(m) => Some((m.style.clone(), m.height, None, None)),
        E::AttributeDefinition(a) => Some((
            a.text_style.clone(),
            a.height,
            Some(a.width_factor),
            Some(a.oblique_angle),
        )),
        E::AttributeEntity(a) => Some((
            a.text_style.clone(),
            a.height,
            Some(a.width_factor),
            Some(a.oblique_angle),
        )),
        _ => None,
    };
    if let Some((style, height, wf, ob)) = text_fmt {
        match dst {
            E::Text(t) => {
                t.style = style.clone();
                t.height = height;
                if let Some(value) = wf {
                    t.width_factor = value;
                }
                if let Some(value) = ob {
                    t.oblique_angle = value;
                }
            }
            E::MText(m) => {
                m.style = style.clone();
                m.height = height;
            }
            E::AttributeDefinition(a) => {
                a.text_style = style.clone();
                a.height = height;
                if let Some(value) = wf {
                    a.width_factor = value;
                }
                if let Some(value) = ob {
                    a.oblique_angle = value;
                }
            }
            E::AttributeEntity(a) => {
                a.text_style = style;
                a.height = height;
                if let Some(value) = wf {
                    a.width_factor = value;
                }
                if let Some(value) = ob {
                    a.oblique_angle = value;
                }
            }
            _ => {}
        }
    }
    // MText-only extras (line spacing, background fill).
    if let (true, E::MText(sm), E::MText(dm)) = (opts.has(MatchOpts::TEXT), src, dst as &mut E) {
        dm.drawing_direction = sm.drawing_direction;
        dm.line_spacing_factor = sm.line_spacing_factor;
        dm.line_spacing_style = sm.line_spacing_style;
        dm.background_fill_flags = sm.background_fill_flags;
        dm.background_scale = sm.background_scale;
        dm.background_color = sm.background_color;
        dm.background_transparency = sm.background_transparency;
    }
}

/// The display and plot settings of a viewport and its scale.
fn match_viewport(
    sv: &document::entities::Viewport,
    dv: &mut document::entities::Viewport,
) {
    let scale = crate::entities::viewport::vp_effective_scale(sv.custom_scale, sv.view_height, sv.height);
    dv.custom_scale = scale;
    if scale.abs() > 1e-9 {
        dv.view_height = dv.height / scale;
    }
    dv.status.locked = sv.status.locked;
    dv.status.hide_plot = sv.status.hide_plot;
    dv.render_mode = sv.render_mode;
    dv.style_sheet = sv.style_sheet.clone();
    dv.shade_plot_mode = sv.shade_plot_mode;
    dv.background_handle = sv.background_handle;
    dv.shade_plot_handle = sv.shade_plot_handle;
    dv.visual_style_handle = sv.visual_style_handle;
    dv.default_lighting = sv.default_lighting;
    dv.default_lighting_type = sv.default_lighting_type;
    dv.brightness = sv.brightness;
    dv.contrast = sv.contrast;
    dv.ambient_color = sv.ambient_color;
}

/// The style of a multileader and every override of it.
fn match_multileader(
    sm: &document::entities::MultiLeader,
    dm: &mut document::entities::MultiLeader,
) {
    dm.style_handle = sm.style_handle;
    dm.path_type = sm.path_type;
    dm.line_color = sm.line_color;
    dm.line_type_handle = sm.line_type_handle;
    dm.line_weight = sm.line_weight;
    dm.enable_landing = sm.enable_landing;
    dm.enable_dogleg = sm.enable_dogleg;
    dm.dogleg_length = sm.dogleg_length;
    dm.arrowhead_handle = sm.arrowhead_handle;
    dm.arrowhead_size = sm.arrowhead_size;
    dm.text_style_handle = sm.text_style_handle;
    dm.text_color = sm.text_color;
    dm.text_frame = sm.text_frame;
    dm.text_height = sm.text_height;
    dm.text_left_attachment = sm.text_left_attachment;
    dm.text_right_attachment = sm.text_right_attachment;
    dm.text_top_attachment = sm.text_top_attachment;
    dm.text_bottom_attachment = sm.text_bottom_attachment;
    dm.text_attachment_direction = sm.text_attachment_direction;
    dm.text_attachment_point = sm.text_attachment_point;
    dm.text_alignment = sm.text_alignment;
    dm.text_angle_type = sm.text_angle_type;
    dm.text_direction_negative = sm.text_direction_negative;
    dm.text_align_in_ipe = sm.text_align_in_ipe;
    dm.block_content_color = sm.block_content_color;
    dm.block_connection_type = sm.block_connection_type;
    dm.block_scale = sm.block_scale;
    dm.scale_factor = sm.scale_factor;
    dm.property_override_flags = sm.property_override_flags;
    dm.enable_annotation_scale = sm.enable_annotation_scale;
    dm.extend_leader_to_text = sm.extend_leader_to_text;
    dm.arrowhead_overrides = sm.arrowhead_overrides.clone();

    let sc = &sm.context;
    let dc = &mut dm.context;
    dc.scale_factor = sc.scale_factor;
    dc.text_height = sc.text_height;
    crate::entities::multileader::set_text_width(dm, sc.text_width);
    let dc = &mut dm.context;
    // The height stored beside a text says nothing of another one.
    if dc.column_type == 0 {
        dc.text_boundary_height = 0.0;
    }
    dc.line_spacing_factor = sc.line_spacing_factor;
    dc.line_spacing_style = sc.line_spacing_style;
    dc.text_color = sc.text_color;
    dc.text_attachment_point = sc.text_attachment_point;
    dc.text_flow_direction = sc.text_flow_direction;
    dc.text_alignment = sc.text_alignment;
    dc.text_left_attachment = sc.text_left_attachment;
    dc.text_right_attachment = sc.text_right_attachment;
    dc.text_top_attachment = sc.text_top_attachment;
    dc.text_bottom_attachment = sc.text_bottom_attachment;
    dc.text_height_automatic = sc.text_height_automatic;
    dc.word_break = sc.word_break;
    dc.text_style_handle = sc.text_style_handle;
    dc.block_content_scale = sc.block_content_scale;
    dc.block_content_color = sc.block_content_color;
    dc.block_connection_type = sc.block_connection_type;
    dc.column_type = sc.column_type;
    dc.column_width = sc.column_width;
    dc.column_gutter = sc.column_gutter;
    dc.column_flow_reversed = sc.column_flow_reversed;
    dc.column_sizes = sc.column_sizes.clone();
    dc.background_fill_enabled = sc.background_fill_enabled;
    dc.background_mask_fill_on = sc.background_mask_fill_on;
    dc.background_fill_color = sc.background_fill_color;
    dc.background_scale_factor = sc.background_scale_factor;
    dc.background_transparency = sc.background_transparency;
    dc.arrowhead_size = sc.arrowhead_size;
    dc.landing_gap = sc.landing_gap;
    dc.scale_handle = sc.scale_handle;
    for root in &mut dc.leader_roots {
        root.text_attachment_direction = sm.text_attachment_direction;
    }
}

/// The size, gap and extension of a centre mark.
fn match_center_mark(sl: &document::entities::Line, dl: &mut document::entities::Line) {
    use document::entities::CenterMarkAssociation as Mark;
    if let (Some(s), Some(mut d)) = (
        Mark::read(&sl.common.extended_data),
        Mark::read(&dl.common.extended_data),
    ) {
        let (sd, dd) = (s.radius * 2.0, d.radius * 2.0);
        let scaled = |value: f64, relative: bool| {
            if relative && sd > 1.0e-12 {
                value / sd * dd
            } else {
                value
            }
        };
        d.cross_size = scaled(s.cross_size, s.cross_size_relative);
        d.cross_gap = scaled(s.cross_gap, s.cross_gap_relative);
        d.cross_size_relative = s.cross_size_relative;
        d.cross_gap_relative = s.cross_gap_relative;
        d.extension_length = s.extension_length;
        d.show_extensions = s.show_extensions;
        crate::entities::centermark::update_carrier(dl, &d);
    }
}

pub struct PolylineMatchStyle {
    pub plinegen: bool,
    pub widths: Vec<(f64, f64)>,
}

impl PolylineMatchStyle {
    pub fn from_entity(entity: &document::EntityType) -> Option<Self> {
        use document::EntityType as E;

        match entity {
            E::LwPolyline(poly) => {
                let widths = if poly.vertices.is_empty() {
                    vec![(poly.constant_width, poly.constant_width)]
                } else {
                    poly.vertices
                        .iter()
                        .map(|v| {
                            (
                                width_or_default(v.start_width, poly.constant_width),
                                width_or_default(v.end_width, poly.constant_width),
                            )
                        })
                        .collect()
                };
                Some(Self {
                    plinegen: poly.plinegen,
                    widths,
                })
            }
            E::Polyline2D(poly) => {
                let widths = if poly.vertices.is_empty() {
                    vec![(poly.start_width, poly.end_width)]
                } else {
                    poly.vertices
                        .iter()
                        .map(|v| {
                            (
                                width_or_default(v.start_width, poly.start_width),
                                width_or_default(v.end_width, poly.end_width),
                            )
                        })
                        .collect()
                };
                Some(Self {
                    plinegen: poly.flags.bits()
                        & document::entities::PolylineFlags::LINETYPE_CONTINUOUS.bits()
                        != 0,
                    widths,
                })
            }
            _ => None,
        }
    }

    pub fn apply_to(&self, entity: &mut document::EntityType) {
        use document::EntityType as E;

        match entity {
            E::LwPolyline(poly) => {
                poly.plinegen = self.plinegen;
                let sampled = resample_widths(&self.widths, poly.vertices.len());
                let first = sampled.first().copied().unwrap_or((0.0, 0.0));
                let can_use_constant = widths_are_same(&sampled) && nearly_equal(first.0, first.1);
                poly.constant_width = if can_use_constant { first.0 } else { 0.0 };
                for (vertex, (start, end)) in poly.vertices.iter_mut().zip(sampled) {
                    if can_use_constant {
                        vertex.start_width = 0.0;
                        vertex.end_width = 0.0;
                    } else {
                        vertex.start_width = start;
                        vertex.end_width = end;
                    }
                }
            }
            E::Polyline2D(poly) => {
                let mut bits = poly.flags.bits();
                let flag = document::entities::PolylineFlags::LINETYPE_CONTINUOUS.bits();
                if self.plinegen {
                    bits |= flag;
                } else {
                    bits &= !flag;
                }
                poly.flags = document::entities::PolylineFlags::from_bits(bits);
                let sampled = resample_widths(&self.widths, poly.vertices.len());
                let first = sampled.first().copied().unwrap_or((0.0, 0.0));
                let can_use_defaults = widths_are_same(&sampled);
                if can_use_defaults {
                    poly.start_width = first.0;
                    poly.end_width = first.1;
                } else {
                    poly.start_width = 0.0;
                    poly.end_width = 0.0;
                }
                for (vertex, (start, end)) in poly.vertices.iter_mut().zip(sampled) {
                    if can_use_defaults {
                        vertex.start_width = 0.0;
                        vertex.end_width = 0.0;
                    } else {
                        vertex.start_width = start;
                        vertex.end_width = end;
                    }
                }
            }
            _ => {}
        }
    }
}

pub fn width_or_default(value: f64, default: f64) -> f64 {
    if value.abs() <= 1e-12 {
        default
    } else {
        value
    }
}

pub fn nearly_equal(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

pub fn widths_are_same(widths: &[(f64, f64)]) -> bool {
    let Some(first) = widths.first() else {
        return true;
    };
    widths
        .iter()
        .all(|value| nearly_equal(value.0, first.0) && nearly_equal(value.1, first.1))
}

pub fn resample_widths(source: &[(f64, f64)], count: usize) -> Vec<(f64, f64)> {
    if count == 0 || source.is_empty() {
        return Vec::new();
    }
    if count == 1 || source.len() == 1 {
        return vec![source[0]; count];
    }
    (0..count)
        .map(|index| {
            let source_index = index.saturating_mul(source.len() - 1) / count.saturating_sub(1);
            source[source_index]
        })
        .collect()
}

/// Why [`match_layer_kernel`] could not run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchLayerError {
    /// The source handle names no entity in the document.
    SourceNotFound,
}

/// LAYMATCH kernel: copy the source entity's layer onto every destination
/// entity, returning how many destinations were updated. Destination handles
/// that resolve to nothing are skipped. Lock-filtering, undo, dirty-state and
/// command-line echo stay caller-side in `handle_match_entity_layer`.
pub fn match_layer_kernel(
    doc: &mut document::Document,
    dest: &[document::Handle],
    src: document::Handle,
) -> Result<usize, MatchLayerError> {
    let layer = doc
        .get_entity(src)
        .map(|e| e.common().layer.clone())
        .ok_or(MatchLayerError::SourceNotFound)?;
    Ok(set_layer_kernel(doc, dest, &layer))
}

/// Moves `dest` to the named layer; how many objects were found.
pub fn set_layer_kernel(doc: &mut document::Document, dest: &[document::Handle], layer: &str) -> usize {
    let mut count = 0;
    for handle in dest {
        if let Some(e) = doc.get_entity_mut(*handle) {
            e.as_entity_mut().set_layer(layer.to_string());
            count += 1;
        }
    }
    count
}

thread_local! {
    /// MATCHMODE: which properties MATCHPROP transfers, one bit each. A
    /// profile value, kept here so the kernel, the hover preview and the
    /// command read the same one.
    static MATCH_MODE: std::cell::Cell<u32> = const { std::cell::Cell::new(MatchOpts::DEFAULT_MODE) };
}

pub fn match_mode() -> u32 {
    MATCH_MODE.get()
}

/// Kept as given: bits with no property of their own are stored too.
pub fn set_match_mode(mode: u32) {
    MATCH_MODE.set(mode);
}

/// MATCHPROP transfer switches: the MATCHMODE bitmask. The entity-level
/// transfers run inside [`match_properties_kernel`]; the document-level
/// ones (hatch background, dimension overrides, centre line rebuild) stay
/// caller-side in `handle_match_properties` under the same bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatchOpts(pub u32);

impl MatchOpts {
    pub const COLOR: u32 = 1;
    pub const LAYER: u32 = 2;
    pub const LTYPE: u32 = 4;
    pub const THICKNESS: u32 = 8;
    pub const LTSCALE: u32 = 16;
    pub const TEXT: u32 = 32;
    pub const DIM: u32 = 64;
    pub const HATCH: u32 = 128;
    pub const LINEWEIGHT: u32 = 256;
    pub const PLOTSTYLE: u32 = 512;
    pub const POLYLINE: u32 = 1024;
    pub const VIEWPORT: u32 = 2048;
    pub const TABLE: u32 = 4096;
    pub const MATERIAL: u32 = 8192;
    // 16384 has no switch of its own; it is kept as stored.
    pub const MLEADER: u32 = 32768;
    pub const TRANSPARENCY: u32 = 65536;
    pub const CENTER: u32 = 131072;
    // Display controls of an image, wipeout, underlay or multi-line: the
    // clip mode, the flags, the brightness and the fade.
    pub const DISPLAY: u32 = 262144;
    pub const ALL_BITS: u32 = 524287;
    /// Everything but the plot style.
    pub const DEFAULT_MODE: u32 = 523775;

    /// The order and names of the settings line (command-line tokens).
    pub const NAMES: [(u32, &'static str); 18] = [
        (Self::COLOR, "Color"),
        (Self::LAYER, "Layer"),
        (Self::LTYPE, "Ltype"),
        (Self::LTSCALE, "Ltscale"),
        (Self::LINEWEIGHT, "Lineweight"),
        (Self::TRANSPARENCY, "Transparency"),
        (Self::THICKNESS, "Thickness"),
        (Self::PLOTSTYLE, "PlotStyle"),
        (Self::DIM, "Dim"),
        (Self::TEXT, "Text"),
        (Self::HATCH, "Hatch"),
        (Self::POLYLINE, "Polyline"),
        (Self::VIEWPORT, "Viewport"),
        (Self::TABLE, "Table"),
        (Self::MATERIAL, "Material"),
        (Self::MLEADER, "Multileader"),
        (Self::CENTER, "Center object"),
        (Self::DISPLAY, "Display"),
    ];

    /// Every transfer enabled — what pasting with properties uses.
    pub fn all() -> Self {
        Self(Self::ALL_BITS)
    }

    /// The MATCHMODE in force.
    pub fn current() -> Self {
        Self(match_mode())
    }

    /// The MATCHMODE in force for `document`: a plot style only crosses
    /// between named plot styles, never under colour-dependent ones.
    pub fn for_document(document: &document::Document) -> Self {
        let mut opts = Self::current();
        if document.header.plotstyle_mode {
            opts.0 &= !Self::PLOTSTYLE;
        }
        opts
    }

    pub fn has(&self, bit: u32) -> bool {
        self.0 & bit != 0
    }
}

impl Default for MatchOpts {
    fn default() -> Self {
        Self::all()
    }
}

/// `Current active settings:  Color Layer … ` — the enabled names in their
/// fixed order, two spaces after the colon and one after the list.
pub fn active_settings_line(mode: u32) -> String {
    let names: Vec<&str> = MatchOpts::NAMES
        .iter()
        .filter(|(bit, _)| mode & bit != 0)
        .map(|(_, name)| *name)
        .collect();
    format!(
        "{}  {} ",
        crate::t!("Current active settings:"),
        names.join(" ")
    )
}

/// MATCHPROP kernel: transfer the source entity's properties onto one
/// destination entity, gated by `opts`. Covers the `&EntityType`-level work
/// from `handle_match_properties` — common fields, thickness and
/// [`match_special_props`]. The `&mut Document` paths (hatch-background
/// xdata, dim-override replace, dim-block invalidation, fill-model refresh)
/// stay caller-side; lock-filtering, undo, dirty-state, selection and echo
/// stay caller-side too.
pub fn match_properties_kernel(
    src: &document::EntityType,
    dst: &mut document::EntityType,
    opts: &MatchOpts,
) {
    let common = src.common();
    if opts.has(MatchOpts::LAYER) {
        dst.as_entity_mut().set_layer(common.layer.clone());
    }
    if opts.has(MatchOpts::COLOR) {
        crate::entities::dispatch::apply_color(dst, common.color);
        let dst_common = dst.common_mut();
        dst_common.color_name = common.color_name.clone();
        dst_common.color_book_handle = common.color_book_handle;
    }
    if opts.has(MatchOpts::LINEWEIGHT) {
        crate::entities::dispatch::apply_line_weight(dst, common.line_weight);
    }
    {
        let dst_common = dst.common_mut();
        if opts.has(MatchOpts::LTYPE) {
            dst_common.linetype = common.linetype.clone();
            dst_common.linetype_handle = common.linetype_handle;
        }
        if opts.has(MatchOpts::LTSCALE) {
            dst_common.linetype_scale = common.linetype_scale;
        }
        if opts.has(MatchOpts::TRANSPARENCY) {
            dst_common.transparency = common.transparency;
        }
        // Visual styles and shadows ride with the material: all three say
        // how the object renders.
        if opts.has(MatchOpts::MATERIAL) {
            dst_common.material_flags = common.material_flags;
            dst_common.material_handle = common.material_handle;
            dst_common.full_visual_style_handle = common.full_visual_style_handle;
            dst_common.face_visual_style_handle = common.face_visual_style_handle;
            dst_common.edge_visual_style_handle = common.edge_visual_style_handle;
            dst_common.shadow_flags = common.shadow_flags;
        }
        if opts.has(MatchOpts::PLOTSTYLE) {
            dst_common.plotstyle_flags = common.plotstyle_flags;
            dst_common.plotstyle_handle = common.plotstyle_handle;
        }
    }
    if opts.has(MatchOpts::THICKNESS) {
        if let Some(value) = crate::entities::dispatch::entity_thickness(src) {
            crate::entities::dispatch::set_entity_thickness(dst, value);
        }
    }
    match_special_props(src, dst, opts);
    // The hatch background and dimension overrides ride xdata through
    // `&mut Document`; the handler applies them under the same bits.
}

/// MATCHPROP of a dimension or text onto a multileader: what the leader has
/// an equivalent for follows the source. Needs the document, to
/// resolve the dimension's style and to turn style names into handles, so it
/// runs after [`match_properties_kernel`].
///
/// - from a dimension: the text height (DIMTXT), text style (DIMTXSTY), arrow
///   size (DIMASZ) and arrow block (DIMBLK) of the dimension's style with its
///   own overrides, each times DIMSCALE;
/// - from TEXT / MTEXT: its text height and text style.
///
/// Heights and sizes are drawing units on the source, so they are divided by
/// the multileader's scale factor (it draws them times that factor).
/// Not transferred, having no single equivalent: dimension text and
/// extension / dimension line colours, DIMGAP, text placement, frame, and the
/// text's width factor, oblique angle and justification. A classic leader
/// already takes the dimension style by name in [`match_special_props`].
/// Returns `None` when nothing changes.
pub fn match_annotation_onto_mleader(
    src: &document::EntityType,
    dst: &document::EntityType,
    doc: &document::Document,
    opts: &MatchOpts,
) -> Option<document::EntityType> {
    use document::entities::MultiLeaderPropertyOverrideFlags as Flag;
    use document::EntityType as E;
    let E::MultiLeader(target) = dst else {
        return None;
    };
    // (height, text style handle, (arrow size, arrow block)) in drawing units.
    let (height, style, arrow) = match src {
        E::Dimension(dim) if opts.has(MatchOpts::DIM) => {
            let source = crate::entities::dimension::dimension_source_style(doc, dim)?;
            let style = crate::entities::dimension::resolved_dimension_style(source, dim, doc);
            let scale = if style.dimscale > 0.0 { style.dimscale } else { 1.0 };
            let text_style = Some(style.dimtxsty_handle)
                .filter(|handle| !handle.is_null())
                .or_else(|| {
                    doc.text_styles
                        .iter()
                        .find(|record| record.name.eq_ignore_ascii_case(&style.dimtxsty))
                        .map(|record| record.handle)
                });
            (
                style.dimtxt * scale,
                text_style,
                Some((style.dimasz * scale, style.dimblk)),
            )
        }
        E::Text(_) | E::MText(_) if opts.has(MatchOpts::TEXT) => {
            let (name, height) = match src {
                E::Text(t) => (t.style.as_str(), t.height),
                E::MText(m) => (m.style.as_str(), m.height),
                _ => return None,
            };
            let handle = doc
                .text_styles
                .iter()
                .find(|record| record.name.eq_ignore_ascii_case(name))
                .map(|record| record.handle);
            (height, handle, None)
        }
        _ => return None,
    };
    let mut out = target.clone();
    let scale = out.context.scale_factor.max(1.0e-12);
    if height > 0.0 {
        out.text_height = height / scale;
        out.context.text_height = height;
        out.property_override_flags.insert(Flag::TEXT_HEIGHT);
    }
    if let Some(handle) = style {
        out.text_style_handle = Some(handle);
        out.context.text_style_handle = Some(handle);
        out.property_override_flags.insert(Flag::TEXT_STYLE);
    }
    if let Some((size, block)) = arrow {
        use document::entities::LeaderLinePropertyOverrideFlags as LineFlag;
        // No block is the default closed filled arrow, as for a dimension.
        let block = Some(block).filter(|handle| !handle.is_null());
        if size > 0.0 {
            out.arrowhead_size = size / scale;
            // The arrow is drawn from the context size, in drawing units.
            out.context.arrowhead_size = size;
            out.property_override_flags.insert(Flag::ARROWHEAD_SIZE);
        }
        out.arrowhead_handle = block;
        out.property_override_flags.insert(Flag::ARROWHEAD);
        // Each leader line carries its own arrow too.
        for line in out
            .context
            .leader_roots
            .iter_mut()
            .flat_map(|root| root.lines.iter_mut())
        {
            if size > 0.0 {
                line.arrowhead_size = size / scale;
                line.override_flags.insert(LineFlag::ARROWHEAD_SIZE);
            }
            line.arrowhead_handle = block;
            line.override_flags.insert(LineFlag::ARROWHEAD);
        }
    }
    crate::entities::multileader_text::settle(&mut out, doc);
    let out = E::MultiLeader(out);
    // Equality of the parts that changed is what matters; a clone compare of
    // the whole entity is not available, so compare the fields touched.
    let same = matches!(
        (&out, dst),
        (E::MultiLeader(a), E::MultiLeader(b))
            if a.text_height == b.text_height
                && a.arrowhead_size == b.arrowhead_size
                && a.context.arrowhead_size == b.context.arrowhead_size
                && a.text_style_handle == b.text_style_handle
                && a.arrowhead_handle == b.arrowhead_handle
                && a.property_override_flags == b.property_override_flags
    );
    (!same).then_some(out)
}

#[cfg(test)]
mod match_layer_kernel_tests {
    use super::{match_layer_kernel, MatchLayerError};

    fn line_on(layer: &str) -> document::EntityType {
        let mut line = document::entities::Line::new();
        line.common.layer = layer.to_string();
        document::EntityType::Line(line)
    }

    fn layer_of(doc: &document::Document, handle: document::Handle) -> String {
        doc.get_entity(handle).unwrap().common().layer.clone()
    }

    #[test]
    fn copies_src_layer_onto_every_dest_and_returns_count() {
        let mut doc = document::Document::new();
        let src = doc.add_entity(line_on("WALLS")).unwrap();
        let a = doc.add_entity(line_on("0")).unwrap();
        let b = doc.add_entity(line_on("0")).unwrap();

        let count = match_layer_kernel(&mut doc, &[a, b], src).unwrap();

        assert_eq!(count, 2);
        assert_eq!(layer_of(&doc, a), "WALLS");
        assert_eq!(layer_of(&doc, b), "WALLS");
        assert_eq!(layer_of(&doc, src), "WALLS");
    }

    #[test]
    fn missing_src_errors_and_leaves_dest_untouched() {
        let mut doc = document::Document::new();
        let dest = doc.add_entity(line_on("0")).unwrap();
        let missing = doc.allocate_handle();

        let err = match_layer_kernel(&mut doc, &[dest], missing).unwrap_err();

        assert_eq!(err, MatchLayerError::SourceNotFound);
        assert_eq!(layer_of(&doc, dest), "0");
    }

    #[test]
    fn skips_missing_dest_handles_but_counts_the_rest() {
        let mut doc = document::Document::new();
        let src = doc.add_entity(line_on("WALLS")).unwrap();
        let dest = doc.add_entity(line_on("0")).unwrap();
        let missing = doc.allocate_handle();

        let count = match_layer_kernel(&mut doc, &[dest, missing], src).unwrap();

        assert_eq!(count, 1);
        assert_eq!(layer_of(&doc, dest), "WALLS");
    }
}

#[cfg(test)]
mod match_properties_kernel_tests {
    use super::{match_properties_kernel, MatchOpts};
    use document::EntityType;

    fn line_src() -> EntityType {
        let mut line = document::entities::Line::new();
        line.common.layer = "WALLS".to_string();
        line.common.linetype_scale = 2.5;
        line.thickness = 1.25;
        EntityType::Line(line)
    }

    fn line_dst() -> EntityType {
        let mut line = document::entities::Line::new();
        line.common.layer = "0".to_string();
        line.common.linetype_scale = 1.0;
        line.thickness = 0.0;
        EntityType::Line(line)
    }

    #[test]
    fn transfers_common_fields_and_thickness_when_enabled() {
        let src = line_src();
        let mut dst = line_dst();

        match_properties_kernel(&src, &mut dst, &MatchOpts::all());

        assert_eq!(dst.common().layer, "WALLS");
        assert!((dst.common().linetype_scale - 2.5).abs() < 1e-9);
        assert!(
            crate::entities::dispatch::entity_thickness(&dst) == Some(1.25),
            "thickness must follow the source, got {:?}",
            crate::entities::dispatch::entity_thickness(&dst)
        );
    }

    #[test]
    fn transfers_text_style_via_special_props_flag() {
        let mut src_text = document::entities::Text::new();
        src_text.value = "SRC".into();
        src_text.style = "BIG".into();
        src_text.height = 5.0;
        let src = EntityType::Text(Box::new(src_text));
        let mut dst_text = document::entities::Text::new();
        dst_text.value = "DST".into();
        let mut dst = EntityType::Text(Box::new(dst_text));

        match_properties_kernel(&src, &mut dst, &MatchOpts::all());

        match &dst {
            EntityType::Text(t) => {
                assert_eq!(t.style, "BIG");
                assert!((t.height - 5.0).abs() < 1e-9);
                // Content never crosses.
                assert_eq!(t.value, "DST");
            }
            other => panic!("expected Text, got {other:?}"),
        }
    }

    #[test]
    fn respects_disabled_common_and_special_flags() {
        let src = line_src();
        let mut dst = line_dst();
        let opts = MatchOpts(MatchOpts::THICKNESS);

        match_properties_kernel(&src, &mut dst, &opts);

        assert_eq!(dst.common().layer, "0", "disabled common must not copy");
        assert!(
            crate::entities::dispatch::entity_thickness(&dst) == Some(1.25),
            "enabled thickness must still copy"
        );
    }

    /// The display transfer is a switch like the others. With every bit off
    /// the kernel must not repaint an image, wipeout or underlay; the
    /// default profile keeps the whole transfer on.
    #[test]
    fn display_only_transfers_are_gated_by_the_display_bit() {
        use document::entities::{Wipeout, WipeoutClipMode, WipeoutDisplayFlags};

        let src_w = Wipeout {
            brightness: 20,
            clip_mode: WipeoutClipMode::Inside,
            flags: source_display_flags(),
            ..Default::default()
        };
        let dst_w = Wipeout {
            brightness: 80,
            clip_mode: WipeoutClipMode::Outside,
            flags: WipeoutDisplayFlags::USE_CLIPPING_BOUNDARY,
            ..Default::default()
        };

        let src = EntityType::Wipeout(Box::new(src_w));
        let mut dst = EntityType::Wipeout(Box::new(dst_w.clone()));
        match_properties_kernel(&src, &mut dst, &MatchOpts(0));
        let EntityType::Wipeout(dst) = &dst else {
            unreachable!()
        };
        assert_eq!(dst.brightness, 80);
        assert_eq!(dst.clip_mode, WipeoutClipMode::Outside);
        assert_eq!(dst.flags, WipeoutDisplayFlags::USE_CLIPPING_BOUNDARY);

        let mut dst = EntityType::Wipeout(Box::new(dst_w));
        match_properties_kernel(&src, &mut dst, &MatchOpts::all());
        let EntityType::Wipeout(dst) = &dst else {
            unreachable!()
        };
        assert_eq!(dst.brightness, 20);
        assert_eq!(dst.clip_mode, WipeoutClipMode::Inside);
        assert_eq!(dst.flags, source_display_flags());

        // The default profile carries the display switch.
        assert_ne!(MatchOpts::DEFAULT_MODE & MatchOpts::DISPLAY, 0);
    }

    fn source_display_flags() -> document::entities::WipeoutDisplayFlags {
        document::entities::WipeoutDisplayFlags::SHOW_IMAGE
            | document::entities::WipeoutDisplayFlags::TRANSPARENCY_ON
    }

    #[test]
    fn display_settings_appear_in_the_settings_line() {
        let line = super::active_settings_line(super::MatchOpts::DEFAULT_MODE);
        assert!(line.contains("Display"), "{line}");
        let off = super::active_settings_line(0);
        assert!(!off.contains("Display"), "{off}");
    }
}

#[cfg(test)]
mod match_annotation_onto_mleader_tests {
    use super::{match_annotation_onto_mleader, match_special_props, MatchOpts};
    use document::entities::{DimensionLinear, MultiLeader, MultiLeaderPropertyOverrideFlags};
    use document::tables::{DimStyle, TextStyle};
    use document::types::Vector3;
    use document::{Document, EntityType};

    fn linear_dim(user_positioned: bool) -> EntityType {
        let mut d =
            DimensionLinear::horizontal(Vector3::new(0.0, 0.0, 0.0), Vector3::new(100.0, 0.0, 0.0));
        if user_positioned {
            d.base.text_middle_point = Vector3::new(50.0, 30.0, 0.0);
            d.base.text_user_positioned = true;
        }
        EntityType::Dimension(Box::new(document::entities::Dimension::Linear(d)))
    }

    fn base_of(e: &EntityType) -> &document::entities::DimensionBase {
        match e {
            EntityType::Dimension(d) => d.base(),
            _ => panic!("not a dimension"),
        }
    }

    /// 248: an auto-placed source sends a moved destination text home.
    #[test]
    fn a_dimension_with_automatic_text_resets_a_moved_destination_text() {
        let src = linear_dim(false);
        let mut dst = linear_dim(true);
        match_special_props(&src, &mut dst, &MatchOpts::all());
        let b = base_of(&dst);
        assert!(!b.text_user_positioned);
        assert_eq!(b.text_middle_point, Vector3::ZERO);
    }

    /// A moved source text is not copied as an absolute point.
    #[test]
    fn a_moved_source_text_keeps_the_destination_text_point() {
        let mut src = linear_dim(true);
        if let EntityType::Dimension(d) = &mut src {
            d.base_mut().text_middle_point = Vector3::new(7.0, 9.0, 0.0);
        }
        let mut dst = linear_dim(true);
        match_special_props(&src, &mut dst, &MatchOpts::all());
        let b = base_of(&dst);
        assert!(b.text_user_positioned);
        assert_eq!(b.text_middle_point, Vector3::new(50.0, 30.0, 0.0));
    }

    /// Without the Dim bit the placement stays.
    #[test]
    fn the_dim_bit_gates_the_text_placement() {
        let src = linear_dim(false);
        let mut dst = linear_dim(true);
        match_special_props(&src, &mut dst, &MatchOpts(MatchOpts::ALL_BITS & !MatchOpts::DIM));
        assert!(base_of(&dst).text_user_positioned);
    }

    /// A drawing with a text style "NOTES" and a dimension style "Plan" that
    /// writes 2.5 high text in it, with 1.8 arrows, DIMSCALE 2.
    fn drawing() -> (Document, document::Handle, document::Handle) {
        let mut doc = Document::default();
        let mut notes = TextStyle::new("NOTES");
        notes.handle = doc.allocate_handle();
        let notes_handle = notes.handle;
        doc.text_styles.add(notes).unwrap();
        let mut plan = DimStyle::new("Plan");
        plan.dimtxt = 2.5;
        plan.dimasz = 1.8;
        plan.dimscale = 2.0;
        plan.dimtxsty = "NOTES".to_string();
        plan.dimtxsty_handle = notes_handle;
        plan.dimblk = document::Handle::new(0x77);
        doc.dim_styles.add(plan).unwrap();
        (doc, notes_handle, document::Handle::new(0x77))
    }

    fn leader() -> EntityType {
        let mut ml = MultiLeader::new();
        ml.text_height = 0.18;
        ml.arrowhead_size = 0.18;
        EntityType::MultiLeader(Box::new(ml))
    }

    /// A dimension in style "Plan" gives the multileader its text height,
    /// text style and arrow.
    #[test]
    fn a_dimension_gives_a_multileader_its_text_and_arrow() {
        let (doc, notes, block) = drawing();
        let mut d =
            DimensionLinear::horizontal(Vector3::new(0.0, 0.0, 0.0), Vector3::new(100.0, 0.0, 0.0));
        d.base.style_name = "Plan".to_string();
        let src = EntityType::Dimension(Box::new(document::entities::Dimension::Linear(d)));
        let dst = leader();
        let out = match_annotation_onto_mleader(&src, &dst, &doc, &MatchOpts::all())
            .expect("the multileader changes");
        let EntityType::MultiLeader(ml) = out else {
            panic!("still a multileader")
        };
        assert!((ml.context.text_height - 5.0).abs() < 1e-9, "DIMTXT x DIMSCALE");
        assert!((ml.arrowhead_size - 3.6).abs() < 1e-9, "DIMASZ x DIMSCALE");
        assert_eq!(ml.text_style_handle, Some(notes));
        assert_eq!(ml.arrowhead_handle, Some(block));
        assert!(ml.property_override_flags.contains(
            MultiLeaderPropertyOverrideFlags::TEXT_HEIGHT
                | MultiLeaderPropertyOverrideFlags::TEXT_STYLE
                | MultiLeaderPropertyOverrideFlags::ARROWHEAD
                | MultiLeaderPropertyOverrideFlags::ARROWHEAD_SIZE
        ));
    }

    /// The arrow is drawn from the context size (drawing units) and each
    /// leader line keeps its own size and block: all of them follow the
    /// dimension, not only the value the property list shows.
    #[test]
    fn a_dimension_sets_the_drawn_arrow_and_every_leader_line() {
        let (doc, _, block) = drawing();
        let mut d =
            DimensionLinear::horizontal(Vector3::new(0.0, 0.0, 0.0), Vector3::new(100.0, 0.0, 0.0));
        d.base.style_name = "Plan".to_string();
        let src = EntityType::Dimension(Box::new(document::entities::Dimension::Linear(d)));
        let mut ml = MultiLeader::new();
        ml.scale_factor = 2.0;
        ml.context.scale_factor = 2.0;
        ml.arrowhead_size = 0.18;
        ml.context.arrowhead_size = 0.36;
        let root = ml.context.add_leader_root();
        let line = root.create_line(vec![Vector3::new(0.0, 0.0, 0.0)]);
        line.arrowhead_size = 0.18;
        let dst = EntityType::MultiLeader(Box::new(ml));
        let out = match_annotation_onto_mleader(&src, &dst, &doc, &MatchOpts::all())
            .expect("the multileader changes");
        let EntityType::MultiLeader(ml) = out else {
            panic!("still a multileader")
        };
        // DIMASZ 1.8 x DIMSCALE 2 = 3.6 drawn; the leader's own size is that
        // over its scale factor 2.
        assert!(
            (ml.arrowhead_size - 1.8).abs() < 1e-9,
            "{}",
            ml.arrowhead_size
        );
        assert!(
            (ml.context.arrowhead_size - 3.6).abs() < 1e-9,
            "drawn arrow {}",
            ml.context.arrowhead_size
        );
        for line in ml.context.leader_roots.iter().flat_map(|root| &root.lines) {
            assert!(
                (line.arrowhead_size - 1.8).abs() < 1e-9,
                "line {}",
                line.arrowhead_size
            );
            assert_eq!(line.arrowhead_handle, Some(block));
        }
    }

    /// A text gives the multileader its height and text style, and leaves the
    /// arrow alone.
    #[test]
    fn a_text_gives_a_multileader_its_height_and_style_only() {
        let (doc, notes, _) = drawing();
        let mut t = document::entities::Text::new();
        t.style = "notes".to_string();
        t.height = 7.0;
        let dst = leader();
        let out =
            match_annotation_onto_mleader(&EntityType::Text(Box::new(t)), &dst, &doc, &MatchOpts::all())
                .expect("the multileader changes");
        let (EntityType::MultiLeader(ml), EntityType::MultiLeader(before)) = (&out, &dst) else {
            panic!("still a multileader")
        };
        assert!((ml.context.text_height - 7.0).abs() < 1e-9);
        assert_eq!(ml.text_style_handle, Some(notes));
        assert_eq!(ml.arrowhead_size, before.arrowhead_size);
        assert_eq!(ml.arrowhead_handle, before.arrowhead_handle);
    }

    /// Other targets and the DIM / TEXT bits keep it out.
    #[test]
    fn only_a_multileader_target_and_the_matching_bits_take_part() {
        let (doc, _, _) = drawing();
        let mut t = document::entities::Text::new();
        t.height = 7.0;
        let text = EntityType::Text(Box::new(t));
        let line = EntityType::Line(document::entities::Line::new());
        assert!(match_annotation_onto_mleader(&text, &line, &doc, &MatchOpts::all()).is_none());
        let no_text = MatchOpts(MatchOpts::ALL_BITS & !MatchOpts::TEXT);
        assert!(match_annotation_onto_mleader(&text, &leader(), &doc, &no_text).is_none());
    }
}
