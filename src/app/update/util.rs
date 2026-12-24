//! Small pure helpers split out of `update.rs`.

use crate::scene::Scene;

/// Sync the model-space annotation scale into its named drawing variable and
/// numeric header mirror before a save.
///
/// The multiplier is a scale's own ratio whatever the drawing units, as
/// `Scene::sync_annotation_scale_from_header` reads it: a metre drawing's
/// "1:1" stays "1:1", though a viewport shows that ratio at 1:1000.
pub(in crate::app) fn sync_annotation_scale_header(scene: &mut Scene) {
    let anno = scene.display_settings.annotation_scale;
    let value = if anno.abs() > 1e-9 {
        1.0 / anno as f64
    } else {
        1.0
    };
    let draws_at_anno = |paper: f64, drawing: f64| {
        ((drawing / paper) as f32 - anno).abs() < 0.001 * anno.max(0.001)
    };
    let current = scene.session.document.header.current_annotation_scale.clone();
    let listed = scene.session.scale_paper_drawing(&current);
    // A scale the drawing names but does not hold has the ratio in its name.
    let ratio = listed.or_else(|| ratio_in_name(&current));
    let kept = ratio.filter(|&(paper, drawing)| draws_at_anno(paper, drawing));
    // The UI can display a fallback scale list for a drawing without SCALE
    // objects. Materialize it before saving a reference to one of its scales.
    scene.ensure_real_scale_list();
    let name = if kept.is_some() {
        current
    } else {
        scene
            .scale_list()
            .into_iter()
            .map(|(name, _, _)| name)
            .find(|name| {
                scene
                    .session
                    .scale_paper_drawing(name)
                    .is_some_and(|(paper, drawing)| draws_at_anno(paper, drawing))
            })
            .unwrap_or_else(|| format_annotation_scale_name(anno))
    };
    let hdr = &mut scene.session.document.header;
    hdr.current_annotation_scale = name.clone();
    hdr.annotation_scale_value = value;
    let _ = scene.current_annotation_scale_handle();
    if let (Some((paper, drawing)), None) = (kept, listed) {
        // The standard scale of that name is converted to the drawing's unit.
        let made = scene.session.scale_paper_drawing(&name);
        if made.is_some_and(|(paper, drawing)| !draws_at_anno(paper, drawing)) {
            scene.redefine_scale(&name, paper, drawing);
        }
    }
    crate::io::set_drawing_variable(&mut scene.session.document, "CANNOSCALE", &name);
}

/// The paper and drawing units a ratio name ("1:50") gives.
fn ratio_in_name(name: &str) -> Option<(f64, f64)> {
    let (paper, drawing) = name.split_once(':')?;
    let (paper, drawing) = (paper.trim().parse().ok()?, drawing.trim().parse().ok()?);
    (paper > 0.0 && drawing > 0.0).then_some((paper, drawing))
}

/// Format an annotation-scale multiplier as a ratio name: 50.0 -> "1:50",
/// 0.5 -> "2:1", 1.0 -> "1:1".
fn format_annotation_scale_name(anno: f32) -> String {
    if anno >= 1.0 {
        format!("1:{}", anno.round() as i64)
    } else if anno > 0.0 {
        format!("{}:1", (1.0 / anno).round() as i64)
    } else {
        "1:1".to_string()
    }
}

/// `<none>` / `<previous>` are pseudo-entries, not real page setups.
pub(super) fn is_special_entry(s: &str) -> bool {
    s == crate::ui::window::plot::SETUP_NONE || s == crate::ui::window::plot::SETUP_PREV
}

/// A page-setup list entry wrapped in `*…*` is a layout (its embedded page
/// setup), not a standalone named page setup.
pub(super) fn is_layout_entry(s: &str) -> bool {
    s.len() >= 2 && s.starts_with('*') && s.ends_with('*')
}

/// The layout name inside a `*name*` list entry.
pub(super) fn layout_entry_name(s: &str) -> &str {
    s.trim_start_matches('*').trim_end_matches('*')
}

/// Parse a scale string like "1:50" or "2:1" into (numerator, denominator).
/// Returns (1.0, 1.0) for "Fit" or unknown formats.
pub(in crate::app) fn parse_plot_scale(s: &str) -> (f64, f64) {
    if s == "Fit" {
        return (1.0, 1.0);
    }
    if let Some((a, b)) = s.split_once(':') {
        let num: f64 = a.trim().parse().unwrap_or(1.0);
        let den: f64 = b.trim().parse().unwrap_or(1.0);
        if den > 0.0 {
            return (num, den);
        }
    }
    (1.0, 1.0)
}
