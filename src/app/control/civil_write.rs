//! `civil_alignment_write` — build an AECC_ALIGNMENT (and, when PVIs are
//! supplied, its AECC_PROFILE) from edited design values, in one undo step.

use super::*;
use crate::scene::ChangeKind;
use document::classes::civil as c3d;
use document::types::Vector2;

fn finite(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64).filter(|x| x.is_finite())
}

impl OpenCADStudio {
    pub(crate) fn civil_alignment_write(&mut self, req: &Value) -> Result<Value, Value> {
        let pis = req
            .get("pis")
            .and_then(Value::as_array)
            .filter(|a| a.len() >= 2)
            .ok_or_else(|| {
                failure(
                    "pis_required",
                    "Supply pis:[{x,y,radius?,spiral_in?,spiral_out?}, ...] with two or more vertices",
                )
            })?;
        let mut points: Vec<Vector2> = Vec::with_capacity(pis.len());
        let mut curves: Vec<c3d::VertexCurve> = Vec::new();
        for (n, p) in pis.iter().enumerate() {
            let (Some(x), Some(y)) = (finite(p, "x"), finite(p, "y")) else {
                return Err(failure("invalid_pi", format!("pis[{n}] needs finite x and y")));
            };
            if let Some(prev) = points.last() {
                if 1e-6 > (x - prev.x).hypot(y - prev.y) {
                    return Err(failure(
                        "coincident_pis",
                        format!("pis[{n}] coincides with the previous vertex"),
                    ));
                }
            }
            points.push(Vector2::new(x, y));
            if n > 0 && n + 1 != pis.len() {
                let radius = finite(p, "radius").unwrap_or(0.0);
                let spiral_in = finite(p, "spiral_in").unwrap_or(0.0);
                let spiral_out = finite(p, "spiral_out").unwrap_or(0.0);
                if 0.0 > radius || 0.0 > spiral_in || 0.0 > spiral_out {
                    return Err(failure(
                        "invalid_curve",
                        format!("pis[{n}]: radius and spirals must not be negative"),
                    ));
                }
                curves.push(if 0.0 >= radius {
                    c3d::VertexCurve::None
                } else if 0.0 >= spiral_in && 0.0 >= spiral_out {
                    c3d::VertexCurve::Arc(radius)
                } else {
                    c3d::VertexCurve::SpiralCurveSpiral {
                        spiral_in,
                        radius,
                        spiral_out,
                    }
                });
            }
        }

        let mut pvis: Vec<Vector2> = Vec::new();
        let mut lengths: Vec<f64> = Vec::new();
        if let Some(list) = req.get("pvis").filter(|v| !v.is_null()) {
            let list = list
                .as_array()
                .filter(|a| a.len() >= 2)
                .ok_or_else(|| {
                    failure(
                        "pvis_invalid",
                        "pvis must list two or more {station, elevation, curve_length?}",
                    )
                })?;
            for (n, v) in list.iter().enumerate() {
                let (Some(s), Some(z)) = (finite(v, "station"), finite(v, "elevation")) else {
                    return Err(failure(
                        "invalid_pvi",
                        format!("pvis[{n}] needs finite station and elevation"),
                    ));
                };
                let len = finite(v, "curve_length").unwrap_or(0.0);
                if 0.0 > len {
                    return Err(failure(
                        "invalid_pvi",
                        format!("pvis[{n}]: curve_length must not be negative"),
                    ));
                }
                if let Some(prev) = pvis.last() {
                    if prev.x >= s {
                        return Err(failure(
                            "pvi_order",
                            format!("pvis[{n}] station must increase"),
                        ));
                    }
                }
                pvis.push(Vector2::new(s, z));
                lengths.push(len);
            }
            let last = pvis.len() - 1;
            for n in 1..last {
                let half = lengths[n] / 2.0;
                let used_before = if n >= 2 { lengths[n - 1] / 2.0 } else { 0.0 };
                let used_after = if last > n + 1 { lengths[n + 1] / 2.0 } else { 0.0 };
                if half + used_before > pvis[n].x - pvis[n - 1].x + 1e-9
                    || half + used_after > pvis[n + 1].x - pvis[n].x + 1e-9
                {
                    return Err(failure(
                        "vertical_curve_too_long",
                        format!(
                            "pvis[{n}]: curve length {:.3} does not fit between its neighbours",
                            lengths[n]
                        ),
                    ));
                }
            }
        }
        let pcurves: Vec<c3d::VerticalCurve> = if pvis.len() >= 2 {
            (1..pvis.len() - 1)
                .map(|n| {
                    if lengths[n] > 0.0 {
                        c3d::VerticalCurve::Parabola(lengths[n])
                    } else {
                        c3d::VerticalCurve::None
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        let i = self.active_tab;
        let document = &self.tabs[i].scene.session.document;
        let alignment_name = match req
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(name) => name.to_owned(),
            None => crate::app::civil::next_name(document, "AECC_ALIGNMENT", "Alignment"),
        };
        let profile_name = match req
            .get("profile_name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(name) => name.to_owned(),
            None => crate::app::civil::next_name(document, "AECC_PROFILE", "Profile"),
        };
        let layer = self.tabs[i].active_layer.clone();
        let refused = |e: document::error::DxfError| match e {
            document::error::DxfError::Parse(message) => message,
            e => e.to_string(),
        };

        self.push_undo_snapshot(i, "CIVILALIGNMENTWRITE");
        let doc = &mut self.tabs[i].scene.session.document;
        let alignment = c3d::add_alignment_of_kind(
            doc,
            &alignment_name,
            &points,
            &curves,
            c3d::AlignmentKind::Centerline,
            Some(layer.as_str()),
        )
        .map_err(|e| failure("alignment_refused", refused(e)))?;
        let mut changes = vec![(alignment, ChangeKind::Added)];
        let mut profile = Value::Null;
        let mut profile_error = Value::Null;
        if pvis.len() >= 2 {
            let doc = &mut self.tabs[i].scene.session.document;
            match c3d::add_profile_with_curves(
                doc,
                alignment,
                &profile_name,
                &pvis,
                &pcurves,
                Some(layer.as_str()),
            ) {
                Ok(h) => {
                    changes.push((alignment, ChangeKind::Modified));
                    changes.push((h, ChangeKind::Added));
                    profile = json!({ "handle": format!("{:X}", h.value()), "name": profile_name });
                }
                Err(e) => profile_error = json!(refused(e)),
            }
        }
        self.tabs[i].scene.bump_entities(&changes);
        self.tabs[i].dirty = true;

        Ok(json!({
            "alignment": { "handle": format!("{:X}", alignment.value()), "name": alignment_name },
            "profile": profile,
            "profile_error": profile_error,
        }))
    }
}
