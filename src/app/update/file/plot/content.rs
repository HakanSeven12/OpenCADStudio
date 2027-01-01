//! What a plotted sheet shows: the drawn content, its areas, links and object data.

use super::*;

pub(crate) fn plot_content_extents(content: &PlotContent) -> Option<(f64, f64, f64, f64)> {
    let PlotContent {
        wires,
        hatches,
        wipeouts,
        images,
        ..
    } = content;
    let mut bounds = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    let mut include = |x: f64, y: f64| {
        if x.is_finite() && y.is_finite() {
            bounds.0 = bounds.0.min(x);
            bounds.1 = bounds.1.min(y);
            bounds.2 = bounds.2.max(x);
            bounds.3 = bounds.3.max(y);
        }
    };
    for wire in wires
        .iter()
        .filter(|wire| wire.name != "paper_printable_area")
    {
        let [x0, y0, x1, y1] = wire.aabb;
        include(x0 as f64, y0 as f64);
        include(x1 as f64, y1 as f64);
    }
    for hatch in wipeouts.iter().chain(hatches.iter()) {
        for &[x, y] in hatch.boundary.iter() {
            include(
                hatch.world_origin[0] + x as f64,
                hatch.world_origin[1] + y as f64,
            );
        }
    }
    for plot in images {
        let mut image_bounds = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for vertex in &plot.image.verts {
            for axis in 0..2 {
                let value = vertex.pos[axis] as f64 + vertex.pos_low[axis] as f64;
                image_bounds[axis] = image_bounds[axis].min(value);
                image_bounds[axis + 2] = image_bounds[axis + 2].max(value);
            }
        }
        for clip in &plot.clips {
            for axis in 0..2 {
                let min = clip.iter().map(|p| p[axis]).fold(f64::INFINITY, f64::min);
                let max = clip
                    .iter()
                    .map(|p| p[axis])
                    .fold(f64::NEG_INFINITY, f64::max);
                image_bounds[axis] = image_bounds[axis].max(min);
                image_bounds[axis + 2] = image_bounds[axis + 2].min(max);
            }
        }
        if image_bounds[0] < image_bounds[2] && image_bounds[1] < image_bounds[3] {
            include(image_bounds[0], image_bounds[1]);
            include(image_bounds[2], image_bounds[3]);
        }
    }
    (bounds.0.is_finite()
        && bounds.1.is_finite()
        && bounds.2.is_finite()
        && bounds.3.is_finite()
        && bounds.2 > bounds.0
        && bounds.3 > bounds.1)
        .then_some(bounds)
}

/// Stamp the owning entity's effective color index onto a plot wire so CTB
/// plot-style lookups (`wire.aci > 0`) apply.
///
/// Direct entities are resolved here from their authored color/layer. Expanded
/// block wires are different: `BlockCache` has already resolved their effective
/// ACI through ByBlock and layer-0/ByLayer inheritance. Their wire name points
/// at the host INSERT rather than the child entity that produced the geometry,
/// so resolving that INSERT again would destroy the child's effective ACI.
///
/// In particular, a true-color INSERT on an indexed-color layer would overwrite
/// an inherited child ACI with 0 and bypass the CTB entirely.
pub(crate) fn plot_owner_aci(scene: &crate::scene::Scene, wire: &mut crate::scene::WireModel) {
    let Some(handle) = crate::scene::Scene::handle_from_wire_name(&wire.name) else {
        return;
    };
    let Some(entity) = scene.session.document.get_entity(handle) else {
        return;
    };

    // Expanded block geometry already carries the effective ACI calculated by
    // BlockCache. `wire.name` identifies the host INSERT for picking, not the
    // block child whose color inheritance produced `wire.aci`.
    if matches!(entity, document::EntityType::Insert(_)) {
        return;
    }

    let common = entity.common();
    wire.aci = match &common.color {
        document::types::Color::Index(index) => *index,
        document::types::Color::ByLayer => scene
            .session.document
            .layers
            .get(&common.layer)
            .map(|layer| match &layer.color {
                document::types::Color::Index(index) => *index,
                _ => 0,
            })
            .unwrap_or(7),
        _ => 0,
    };
}


pub(super) fn is_orthographic(camera: &crate::scene::view::camera::Camera) -> bool {
    matches!(camera.projection, crate::scene::view::camera::Projection::Orthographic)
}

/// The view a plot of the Model tab goes by, so that it plots the way it is seen. Its
/// windows are framed in the view's own axes, right and up on the screen, from
/// the drawing's origin.
pub(in crate::app) struct PlotView {
    /// Right, up and towards the eye.
    axes: [glam::DVec3; 3],
    /// In-plane turn (radians) of a plan: its content stays in the drawing's
    /// coordinates and the page turns.
    pub(in crate::app) twist: f64,
    /// Of any other view, which lays its content flat from the point it looks at.
    pub(in crate::app) camera: Option<crate::scene::view::camera::Camera>,
}

impl PlotView {
    pub(in crate::app) fn plan(twist: f64) -> Self {
        let (sin, cos) = twist.sin_cos();
        let [right, up] = [[cos, sin, 0.0], [-sin, cos, 0.0]].map(glam::DVec3::from);
        Self { axes: [right, up, glam::DVec3::Z], twist, camera: None }
    }

    pub(in crate::app) fn of(camera: &crate::scene::view::camera::Camera) -> Self {
        let axes = [glam::Vec3::X, glam::Vec3::Y, glam::Vec3::Z]
            .map(|axis| (camera.rotation * axis).as_dvec3());
        let [right, _, eye] = axes;
        if is_orthographic(camera) && eye.x.abs() <= 1e-5 && eye.y.abs() <= 1e-5 && eye.z > 0.0 {
            let twist = right.y.atan2(right.x);
            return Self::plan(if twist.abs() < 1e-6 { 0.0 } else { twist });
        }
        Self { axes, twist: 0.0, camera: Some(camera.clone()) }
    }

    pub(in crate::app) fn right(&self) -> glam::DVec3 {
        self.axes[0]
    }

    /// Where a point of the drawing lies along the view's axes.
    pub(in crate::app) fn place(&self, at: glam::DVec3) -> glam::DVec2 {
        let [right, up, eye] = self.axes;
        let flat = |at: glam::DVec3| glam::DVec2::new(at.dot(right), at.dot(up));
        let Some(camera) = self.camera.as_ref().filter(|camera| !is_orthographic(camera)) else {
            return flat(at);
        };
        // Farther from the eye than the point it looks at, it shows smaller.
        let (offset, reach) = (at - camera.target, f64::from(camera.distance));
        let depth = (reach - offset.dot(eye)).max(1e-3);
        flat(camera.target) + flat(offset) * (reach / depth)
    }

    /// Where the content of a plot starts from along the view's axes.
    pub(super) fn content_origin(&self) -> glam::DVec2 {
        let target = self.camera.as_ref().map(|camera| camera.target);
        target.map_or(glam::DVec2::ZERO, |target| self.place(target))
    }

    /// The part of the Model tab that a plot in this view has in `window`, framed as
    /// the content of the plot is.
    pub(in crate::app) fn of_the_model(
        &self,
        scene: &crate::scene::Scene,
        mode: document::entities::ViewportRenderMode,
        window: [f64; 4],
    ) -> crate::app::control::ViewInPlot {
        let [x0, y0, x1, y1] = window;
        let mut camera = self.camera.clone().unwrap_or_else(|| {
            let rotation = glam::Quat::from_rotation_z(self.twist as f32);
            crate::scene::view::camera::Camera { rotation, ..Default::default() }
        });
        let full = if is_orthographic(&camera) {
            // The eye comes over the middle of the window.
            let [right, up, _] = self.axes;
            camera.target += right * ((x0 + x1) * 0.5) + up * ((y0 + y1) * 0.5);
            camera.distance = ((y1 - y0) * 0.5 / f64::from(camera.fov_y * 0.5).tan()) as f32;
            window
        } else {
            // The eye stays, and sees as far aside as the window reaches.
            let (across, along) = (x0.abs().max(x1.abs()), y0.abs().max(y1.abs()));
            camera.fov_y = 2.0 * (along / f64::from(camera.distance)).atan() as f32;
            [-across, -along, across, along]
        };
        if let Some((min, max)) = scene.model_space_extents() {
            camera.fit_depth_to_bounds_f64(min, max);
        }
        let view = crate::scene::view::render::PlottedView {
            viewport: document::Handle::NULL,
            camera,
            mode,
        };
        crate::app::control::ViewInPlot { view, full, shown: window, turn: self.twist }
    }
}

pub(crate) fn plot_scene_content(
    scene: &crate::scene::Scene,
    paper_space_last: bool,
    render_mode_override: Option<document::entities::ViewportRenderMode>,
) -> PlotContent {
    plot_scene_content_with_rasters(scene, paper_space_last, render_mode_override, Vec::new())
}

/// [`plot_scene_content`] with some viewports already rendered as rasters:
/// each replaces that viewport's projected model content, and its vector
/// edges are drawn over it.
pub(crate) fn plot_scene_content_with_rasters(
    scene: &crate::scene::Scene,
    paper_space_last: bool,
    render_mode_override: Option<document::entities::ViewportRenderMode>,
    rasters: Vec<crate::app::control::ShadedViewportPlot>,
) -> PlotContent {
    plot_scene_content_seen(scene, paper_space_last, render_mode_override, rasters, None)
}

/// What one space (the sheet, or the model seen through its viewports) plots.
#[derive(Default)]
struct PlotGroup {
    wires: Vec<crate::output::pdf_export::PlotWire>,
    hatches: Vec<crate::scene::HatchModel>,
    wipeouts: Vec<crate::scene::HatchModel>,
    images: Vec<crate::scene::PlotImage>,
}

impl PlotGroup {
    fn splits(&self) -> crate::output::pdf_export::PlotGroupSplits {
        crate::output::pdf_export::PlotGroupSplits {
            wires: self.wires.len(),
            hatches: self.hatches.len(),
            wipeouts: self.wipeouts.len(),
            images: self.images.len(),
        }
    }

    /// Plot `next` over this group.
    fn extend(&mut self, next: Self) {
        self.wires.extend(next.wires);
        self.hatches.extend(next.hatches);
        self.wipeouts.extend(next.wipeouts);
        self.images.extend(next.images);
    }

    /// The page content of these objects, those before `splits` below the rest.
    fn content(
        self,
        scene: &crate::scene::Scene,
        splits: crate::output::pdf_export::PlotGroupSplits,
    ) -> PlotContent {
        let entity_layers = plot_entity_layers(scene, &self.wires, &self.hatches, &self.wipeouts);
        let entity_plot_styles =
            plot_entity_styles(scene, &self.wires, &self.hatches, &self.wipeouts);
        let (object_data, object_of) =
            plot_object_data(scene, &self.wires, &self.hatches, &self.wipeouts);
        PlotContent {
            wires: std::sync::Arc::new(self.wires),
            hatches: self.hatches,
            wipeouts: self.wipeouts,
            images: self.images,
            group_splits: splits,
            entity_layers,
            entity_plot_styles,
            links: plot_links(scene),
            destination: None,
            sheet_name: Some(scene.session.current_layout.clone()),
            scales: plot_scale_areas(scene),
            object_data,
            object_of,
        }
    }
}

/// [`plot_scene_content_with_rasters`], the Model tab laid flat as the camera
/// `tab` shows it where one is given (see [`PlotView`]).
pub(super) fn plot_scene_content_seen(
    scene: &crate::scene::Scene,
    paper_space_last: bool,
    render_mode_override: Option<document::entities::ViewportRenderMode>,
    rasters: Vec<crate::app::control::ShadedViewportPlot>,
    tab: Option<&crate::scene::view::camera::Camera>,
) -> PlotContent {
    let _plotting = scene.plotting();
    let skip: Vec<document::Handle> = rasters.iter().map(|raster| raster.handle).collect();
    let (mut paper_wires, mut model_wires) =
        scene.plot_wire_groups_seen(render_mode_override, &skip, tab);
    // A viewport border plots whenever its layer plots, as in the reference
    // application: the page setup's plot-viewport-borders flag (off in its
    // layouts) does not hide it.
    paper_wires.retain(|wire| wire.plot_visible);
    model_wires.retain(|wire| wire.plot_visible);
    // The Selection Sets palette's reveal is for the screen only.
    let revealed = !scene.session.visibility.revealed.is_empty();
    let shown = |handle: Option<document::Handle>| !handle.is_some_and(|h| scene.reveal_only(h));
    if revealed {
        paper_wires.retain(|wire| shown(crate::scene::Scene::handle_from_wire_name(&wire.name)));
        model_wires.retain(|wire| shown(crate::scene::Scene::handle_from_wire_name(&wire.name)));
    }
    // A text / leader background mask is filled with the canvas colour so it
    // hides what is behind it; on paper that colour is the sheet's, not the
    // dark screen's. Mark such fills so the export paints them paper-white
    // instead of plotting the canvas colour (or turning it black). (#1072)
    let canvas = scene.current_bg();
    let with_depth = |wires: Vec<crate::scene::WireModel>| {
        let depths = scene.plot_wire_depths(&wires);
        wires
            .into_iter()
            .zip(depths)
            .map(|(mut wire, draw_depth)| {
                if !wire.fill_tris.is_empty() && wire.color[..3] == canvas[..3] {
                    wire.bg_adapt =
                        Some(Box::new(crate::scene::model::wire_model::BgAdaptInputs {
                            raw_color: wire.color,
                            canvas_color: true,
                            ..Default::default()
                        }));
                }
                plot_owner_aci(scene, &mut wire);
                // Paper-space and Model-layout wires keep the relative
                // tolerance: the plot scale is not known here.
                wire.resample_plot_curve(None);
                crate::output::pdf_export::PlotWire { wire, draw_depth }
            })
            .collect::<Vec<_>>()
    };
    let mut paper = PlotGroup { wires: with_depth(paper_wires), ..Default::default() };
    let mut model = PlotGroup { wires: with_depth(model_wires), ..Default::default() };
    let pattern_wires = |wires: Vec<(crate::scene::WireModel, f32)>| {
        wires
            .into_iter()
            .filter(|(wire, _)| wire.plot_visible)
            .map(|(mut wire, draw_depth)| {
                plot_owner_aci(scene, &mut wire);
                crate::output::pdf_export::PlotWire { wire, draw_depth }
            })
            .collect::<Vec<_>>()
    };
    (paper.hatches, paper.wipeouts, paper.images) = match tab {
        Some(camera) => {
            let (patterns, hatches, wipeouts, images) =
                scene.tab_view_fills(camera, render_mode_override);
            paper.wires.extend(pattern_wires(patterns));
            (hatches, wipeouts, images)
        }
        None => (
            scene.paper_plot_hatches().as_ref().clone(),
            scene.paper_plot_wipeouts().as_ref().clone(),
            scene.paper_plot_images(),
        ),
    };
    let model_layout = scene.session.current_layout == "Model";
    if tab.is_none() && model_layout {
        scene.hide_in_plan(
            render_mode_override,
            &mut paper.hatches,
            &mut paper.wipeouts,
            &mut paper.images,
        );
    }
    if revealed {
        paper.hatches.retain(|hatch| shown(hatch.entity));
        paper.wipeouts.retain(|wipeout| shown(wipeout.entity));
        paper.images.retain(|image| shown(image.image.entity));
    }
    if model_layout {
        let splits = paper.splits();
        let mut content = paper.content(scene, splits);
        // The areas of the links are those of a plan.
        if tab.is_some() {
            content.links = Vec::new();
        }
        // Nothing measures the same all over a perspective.
        if tab.is_some_and(|camera| !is_orthographic(camera)) {
            content.scales = Vec::new();
        }
        return content;
    }
    let model_pattern_wires;
    (model_pattern_wires, model.hatches, model.wipeouts, model.images) =
        scene.viewport_plot_fills_skipping(render_mode_override, &skip);
    model.wires.extend(pattern_wires(model_pattern_wires));
    // A raster's edges draw at its depth in the draw order, and an image
    // sorts before a wire of the same depth: the lines lie over the image.
    for raster in rasters {
        let draw_depth = raster.image.image.draw_depth;
        for wire in raster.edges {
            if !wire.plot_visible || !shown(crate::scene::Scene::handle_from_wire_name(&wire.name)) {
                continue;
            }
            // No owner ACI: a plot style pen would set the width of the
            // edges, which keep their own fine pen and shade.
            model.wires.push(crate::output::pdf_export::PlotWire { wire, draw_depth });
        }
        model.images.push(raster.image);
    }

    let (mut first, second) = if paper_space_last { (model, paper) } else { (paper, model) };
    let splits = first.splits();
    first.extend(second);
    first.content(scene, splits)
}

/// What a length on the page measures: paper units on a sheet, model units
/// on a Model plot and inside each viewport of a sheet. A perspective view
/// has no one scale and is left out.
fn plot_scale_areas(scene: &crate::scene::Scene) -> Vec<crate::output::plot::PlotScaleArea> {
    use crate::output::plot::PlotScaleArea;
    let document = &scene.session.document;
    let model_unit = crate::entities::units::insunits_sign(document.header.insertion_units);
    if scene.session.current_layout == "Model" {
        return vec![PlotScaleArea { area: None, ratio: 1.0, unit: model_unit }];
    }
    let units_per_mm = scene.paper_space_unit_factor();
    let unit = if (units_per_mm - 1.0).abs() < 1e-6 {
        "mm"
    } else if (units_per_mm * 25.4 - 1.0).abs() < 1e-4 {
        "in"
    } else {
        ""
    };
    let mut areas = vec![PlotScaleArea { area: None, ratio: 1.0, unit }];
    let (block, _, viewports) = scene.paper_viewport_handles();
    for handle in viewports.iter() {
        let Some(document::EntityType::Viewport(viewport)) = document.get_entity(*handle) else {
            continue;
        };
        let ratio = viewport.view_height / viewport.height;
        if viewport.common.owner_handle != block
            || !viewport.is_on()
            || viewport.status.perspective
            || !(ratio.is_finite() && ratio > 0.0)
        {
            continue;
        }
        let (x, y) = (viewport.center.x, viewport.center.y);
        let (w, h) = (viewport.width * 0.5, viewport.height * 0.5);
        areas.push(PlotScaleArea {
            area: Some([x - w, y - h, x + w, y + h]),
            ratio,
            unit: model_unit,
        });
    }
    areas
}

/// The block references among the plotted objects that carry attributes,
/// with the data a PDF lists for them (#4730): the block's name, its layer,
/// and every attribute, invisible ones too, by tag. Each attribute maps to
/// its reference, so its text belongs to the same object.
pub(crate) fn plot_object_data(
    scene: &crate::scene::Scene,
    wires: &[crate::output::pdf_export::PlotWire],
    hatches: &[crate::scene::model::hatch_model::HatchModel],
    wipeouts: &[crate::scene::model::hatch_model::HatchModel],
) -> (
    Vec<crate::output::plot::ObjectData>,
    std::collections::HashMap<document::Handle, usize>,
) {
    let doc = &scene.session.document;
    let handles = wires
        .iter()
        .filter_map(|wire| crate::scene::Scene::handle_from_wire_name(&wire.name))
        .chain(hatches.iter().chain(wipeouts).filter_map(|hatch| hatch.entity));
    let mut data = Vec::new();
    let mut of = std::collections::HashMap::new();
    for handle in handles {
        if of.contains_key(&handle) {
            continue;
        }
        let Some(document::EntityType::Insert(insert)) = doc.get_entity(handle) else {
            continue;
        };
        if insert.attributes.is_empty() {
            continue;
        }
        let (name, _, _) = crate::app::control::block_ops::resolve_effective_block(doc, insert);
        let mut properties = vec![
            ("BLOCK_NAME".to_string(), name.clone()),
            ("LAYER".to_string(), insert.common.layer.clone()),
        ];
        properties.extend(
            insert
                .attributes
                .iter()
                .map(|attribute| (attribute.tag.clone(), attribute.value.clone())),
        );
        let index = data.len();
        data.push(crate::output::plot::ObjectData { name, properties });
        of.insert(handle, index);
        for attribute in &insert.attributes {
            of.insert(attribute.common.handle, index);
        }
    }
    (data, of)
}

/// The hyperlinks the plot of the current layout carries, as the reference
/// application exports them: those of the layout's own objects, and of the
/// model-space objects a viewport of the layout shows (their area mapped onto
/// the sheet and cut to the viewport), on layers that plot. Block members
/// and attributes take no part. A relative file address is taken from
/// HYPERLINKBASE, else from the drawing's folder.
pub(crate) fn plot_links(scene: &crate::scene::Scene) -> Vec<crate::output::plot::PlotLink> {
    let doc = &scene.session.document;
    let owner = scene.current_layout_block_handle();
    let base = match doc.header.hyperlink_base.trim() {
        "" => scene.models.material_base_dir.clone(),
        base => Some(std::path::PathBuf::from(base)),
    };
    let linked = |entity: &document::EntityType| {
        let common = entity.common();
        if common.invisible {
            return None;
        }
        let link = crate::scene::hyperlink::Link::of(entity).filter(|link| !link.is_empty())?;
        doc.layers
            .get(&common.layer)
            .is_none_or(|layer| layer.is_plottable && !layer.flags.frozen && !layer.flags.off)
            .then_some(link)
    };
    let plot_link =
        |link: crate::scene::hyperlink::Link, entity, bounds| crate::output::plot::PlotLink {
            entity,
            bounds,
            url: link.url,
            location: link.location,
            base: base.clone(),
            destination: None,
        };
    let mut links = Vec::new();
    for entity in doc.entities() {
        if entity.common().owner_handle != owner {
            continue;
        }
        if let Some(link) = linked(entity) {
            links.push(plot_link(
                link,
                Some(entity.common().handle),
                link_bounds(doc, entity),
            ));
        }
    }
    if scene.session.current_layout == "Model" {
        return links;
    }
    let model = doc.header.model_space_block_handle;
    let (_, _, viewports) = scene.paper_viewport_handles();
    for &handle in viewports.iter() {
        let Some(document::EntityType::Viewport(viewport)) = doc.get_entity(handle) else {
            continue;
        };
        if viewport.common.owner_handle != owner || !viewport.is_on() {
            continue;
        }
        let Some(frame) = scene.viewport_frame(handle).filter(|f| f.is_plan()) else {
            continue;
        };
        let (cx, cy) = (viewport.center.x, viewport.center.y);
        let (hw, hh) = (viewport.width / 2.0, viewport.height / 2.0);
        for entity in doc.entities() {
            if entity.common().owner_handle != model {
                continue;
            }
            let Some(link) = linked(entity) else {
                continue;
            };
            // What the viewport does not show has no link either.
            if !viewport.frozen_layers.is_empty()
                && doc
                    .layers
                    .get(&entity.common().layer)
                    .is_some_and(|layer| viewport.frozen_layers.contains(&layer.handle))
            {
                continue;
            }
            let Some([x0, y0, x1, y1]) = link_bounds(doc, entity) else {
                continue;
            };
            let mut area = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            for (x, y) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
                let p = frame.model_to_paper(glam::DVec3::new(x, y, 0.0));
                area = [
                    area[0].min(p.x),
                    area[1].min(p.y),
                    area[2].max(p.x),
                    area[3].max(p.y),
                ];
            }
            let area = [
                area[0].max(cx - hw),
                area[1].max(cy - hh),
                area[2].min(cx + hw),
                area[3].min(cy + hh),
            ];
            if area[2] > area[0] && area[3] > area[1] {
                links.push(plot_link(link, None, Some(area)));
            }
        }
    }
    links
}

/// Pages of one drawing's layouts written into one file: a link to one of
/// these layouts (an address naming no file, or this drawing) opens its page.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn link_layouts_within(
    pages: &mut [crate::output::pdf_export::PdfPageInput],
    names: &[String],
    own: Option<&std::path::Path>,
) {
    let canonical =
        |path: &std::path::Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let own_file = own.map(canonical);
    let destination = |layout: &str| format!("OcsLayout {layout}");
    let mut targets = std::collections::HashSet::new();
    for page in pages.iter_mut() {
        for link in &mut page.content.links {
            let this_drawing = link.url.trim().is_empty()
                || link.drawing(own).is_some_and(|target| {
                    // A link can name a server the user has not allowed.
                    own == Some(target.as_path())
                        || crate::servers::allowed(&target.to_string_lossy())
                            && own_file.as_ref() == Some(&canonical(&target))
                });
            if !this_drawing {
                continue;
            }
            let layout = link.layout_candidates().into_iter().find_map(|candidate| {
                names
                    .iter()
                    .find(|name| name.eq_ignore_ascii_case(candidate))
            });
            if let Some(layout) = layout {
                link.destination = Some(destination(layout));
                targets.insert(layout.clone());
            }
        }
    }
    for (page, name) in pages.iter_mut().zip(names) {
        if targets.contains(name) {
            page.content.destination = Some(destination(name));
        }
    }
}

/// The area of a linked object that plots no ink, such as a text of spaces
/// stretched over a table row as the link of that row. A text between two
/// points (fit, aligned) spans them, from below its baseline to above its
/// height as the reference application sizes it (0.226 and 0.834 of the
/// height); other objects their extents (a block those of its contents, a
/// paragraph text those of its lines), a flat text given its height.
fn link_bounds(doc: &document::Document, entity: &document::EntityType) -> Option<[f64; 4]> {
    use document::entities::TextHorizontalAlignment as Horizontal;
    let (below, above) = (0.226, 0.834);
    let corners: Vec<[f64; 2]> = match entity {
        document::EntityType::Text(text)
            if matches!(
                text.horizontal_alignment,
                Horizontal::Fit | Horizontal::Aligned
            ) =>
        {
            let start = text.insertion_point;
            let end = text.alignment_point?;
            let (dx, dy) = (end.x - start.x, end.y - start.y);
            let length = dx.hypot(dy);
            if length <= 0.0 {
                return None;
            }
            // Up is to the left of the baseline.
            let (ux, uy) = (-dy / length * text.height, dx / length * text.height);
            [(start.x, start.y), (end.x, end.y)]
                .into_iter()
                .flat_map(|(x, y)| {
                    [
                        [x - ux * below, y - uy * below],
                        [x + ux * above, y + uy * above],
                    ]
                })
                .collect()
        }
        _ => {
            let (min, max) = crate::scene::convert::tess::entity_bounds_in(doc, entity);
            let (mut y0, mut y1) = (min[1], max[1]);
            if let document::EntityType::Text(text) = entity {
                if y1 - y0 <= 0.0 {
                    y0 -= text.height * below;
                    y1 += text.height * above;
                }
            }
            vec![[min[0], y0], [max[0], y1]]
        }
    };
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for [x, y] in corners {
        bounds = [
            bounds[0].min(x),
            bounds[1].min(y),
            bounds[2].max(x),
            bounds[3].max(y),
        ];
    }
    (bounds.iter().all(|v| v.is_finite()) && bounds[2] > bounds[0] && bounds[3] > bounds[1])
        .then_some(bounds)
}

/// Resolve the object style and ByLayer or ByBlock inheritance for the
/// plotted occurrence. Block wires keep the member and the outer INSERT.
pub(crate) fn plot_entity_styles(
    scene: &crate::scene::Scene,
    wires: &[crate::output::pdf_export::PlotWire],
    hatches: &[crate::scene::model::hatch_model::HatchModel],
    wipeouts: &[crate::scene::model::hatch_model::HatchModel],
) -> std::collections::HashMap<(document::Handle, Option<document::Handle>), String> {
    let doc = &scene.session.document;
    if doc.header.plotstyle_mode {
        return Default::default();
    }
    let objects = wires
        .iter()
        .filter_map(|wire| {
            crate::scene::Scene::handle_from_wire_name(&wire.name)
                .map(|handle| (handle, wire.block_member_handle(), wire.effective_layer_str()))
        })
        .chain(
            hatches
                .iter()
                .chain(wipeouts)
                .filter_map(|hatch| Some((hatch.entity?, None, hatch.effective_layer.as_deref()))),
        );
    let mut styles = std::collections::HashMap::new();
    for (handle, member, effective_layer) in objects {
        if styles.contains_key(&(handle, member)) {
            continue;
        }
        let Some(owner) = doc.get_entity(handle) else {
            continue;
        };
        let owner = owner.common();
        let child = member.and_then(|member| doc.get_entity(member));
        let style = match child.map(|child| child.common()) {
            Some(child) if child.plotstyle_flags != 1 => {
                plot_occurrence_style(doc, child, effective_layer)
            }
            _ => plot_occurrence_style(doc, owner, None),
        };
        styles.insert((handle, member), style);
    }
    styles
}

pub(crate) fn plot_occurrence_style(
    doc: &document::Document,
    common: &document::entities::EntityCommon,
    effective_layer: Option<&str>,
) -> String {
    let style_name = crate::app::properties::plot_style_name;
    match common.plotstyle_flags {
        0 => doc
            .layers
            .get(effective_layer.unwrap_or(&common.layer))
            .map(|layer| layer.plotstyle_handle)
            .filter(|h| !h.is_null())
            .map(|handle| style_name(doc, 3, Some(handle)))
            .filter(|name| name != "ByLayer")
            .unwrap_or_else(|| "Normal".to_string()),
        1 => "Normal".to_string(),
        flags => style_name(doc, flags, common.plotstyle_handle),
    }
}

/// Legacy handle-based layer fallback for direct and synthetic plot items.
/// Expanded block items carry their placement-specific `effective_layer`;
/// this map cannot represent one definition inserted on several layers.
pub(crate) fn plot_entity_layers(
    scene: &crate::scene::Scene,
    wires: &[crate::output::pdf_export::PlotWire],
    hatches: &[crate::scene::model::hatch_model::HatchModel],
    wipeouts: &[crate::scene::model::hatch_model::HatchModel],
) -> std::collections::HashMap<document::Handle, String> {
    let names = wires.iter().map(|wire| wire.name.as_str());
    let mut layers = std::collections::HashMap::new();
    for name in names {
        let Some(handle) = crate::scene::Scene::handle_from_wire_name(name) else {
            continue;
        };
        if layers.contains_key(&handle) {
            continue;
        }
        if let Some(entity) = scene.session.document.get_entity(handle) {
            layers.insert(handle, entity.common().layer.clone());
        }
    }
    // Hatch models carry the pattern name (not a handle) in `name`; their
    // drawing layer comes from the entity the model plots for.
    for hatch in hatches.iter().chain(wipeouts) {
        let Some(handle) = hatch.entity else {
            continue;
        };
        if layers.contains_key(&handle) {
            continue;
        }
        if let Some(entity) = scene.session.document.get_entity(handle) {
            layers.insert(handle, entity.common().layer.clone());
        }
    }
    layers
}
