use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use lisp_core::{Env, LispError, Symbol, Value};

use crate::bridge::CadBridge;
use crate::ui_types::{
    DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue, HorizontalAlign, PanelDef,
    TextStyle, VerticalAlign,
};

/// Look up a key case-insensitively in an association list.
/// Handles both dotted pairs `(k . v)` and standard 2-element lists `(k v)`.
pub fn lookup_alist(key: &str, alist: &Value) -> Option<Value> {
    let mut curr = alist.clone();
    while let Value::Cons(c_rc) = curr {
        let pair = c_rc.borrow().car.clone();
        if let Value::Cons(p_rc) = &pair {
            let p_borrow = p_rc.borrow();
            let k_matches = match &p_borrow.car {
                Value::Str(s) => s.eq_ignore_ascii_case(key),
                Value::Sym(s) => s.as_str().eq_ignore_ascii_case(key),
                _ => false,
            };

            if k_matches {
                return Some(p_borrow.cdr.clone());
            }
        }
        curr = c_rc.borrow().cdr.clone();
    }
    None
}

/// Helper to extract string from either Value::Str or Value::Sym.
fn extract_str(val: &Value) -> Option<String> {
    match val {
        Value::Str(s) => Some(s.clone()),
        Value::Sym(s) => Some(s.as_str().to_string()),
        Value::Cons(c) => {
            if c.borrow().cdr.is_nil() {
                extract_str(&c.borrow().car)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Helper to extract a number as f64.
fn extract_num(val: &Value) -> Option<f64> {
    match val {
        Value::Real(r) => Some(*r),
        Value::Int(i) => Some(*i as f64),
        Value::Cons(c) => {
            if c.borrow().cdr.is_nil() {
                extract_num(&c.borrow().car)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn parse_align_h(val: &Value) -> Option<HorizontalAlign> {
    extract_str(val).and_then(|s| match s.to_ascii_lowercase().as_str() {
        "left" => Some(HorizontalAlign::Left),
        "center" => Some(HorizontalAlign::Center),
        "right" => Some(HorizontalAlign::Right),
        _ => None,
    })
}

fn parse_align_v(val: &Value) -> Option<VerticalAlign> {
    extract_str(val).and_then(|s| match s.to_ascii_lowercase().as_str() {
        "top" => Some(VerticalAlign::Top),
        "middle" => Some(VerticalAlign::Middle),
        "bottom" => Some(VerticalAlign::Bottom),
        _ => None,
    })
}

fn parse_text_style(val: &Value) -> TextStyle {
    match extract_str(val)
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("muted") => TextStyle::Muted,
        Some("strong") | Some("bold") => TextStyle::Strong,
        Some("heading") => TextStyle::Heading,
        Some("success") => TextStyle::Success,
        Some("warning") => TextStyle::Warning,
        Some("danger") | Some("error") => TextStyle::Danger,
        _ => TextStyle::Normal,
    }
}

/// Extract a boolean from either a dotted-pair value `(k . nil)` or a 2-element list `(k nil)`.
fn extract_bool(val: &Value) -> bool {
    match val {
        Value::Cons(c) if c.borrow().cdr.is_nil() => c.borrow().car.is_truthy(),
        other => other.is_truthy(),
    }
}

fn escape_xml_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn fmt_svg_num(n: f64) -> String {
    if (n - n.round()).abs() < 1e-9 {
        format!("{}", n.round() as i64)
    } else {
        format!("{:.4}", n)
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

fn append_svg_style_attrs(out: &mut String, props: &Value, default_stroke: Option<&str>, default_fill: Option<&str>) {
    let stroke = lookup_alist("stroke", props).and_then(|v| extract_str(&v));
    let fill = lookup_alist("fill", props).and_then(|v| extract_str(&v));
    let stroke_w = lookup_alist("stroke-width", props)
        .or_else(|| lookup_alist("stroke_width", props))
        .and_then(|v| extract_num(&v));
    let opacity = lookup_alist("opacity", props).and_then(|v| extract_num(&v));

    if let Some(s) = stroke.as_deref().or(default_stroke) {
        out.push_str(&format!(" stroke=\"{}\"", escape_xml_attr(s)));
    }
    if let Some(f) = fill.as_deref().or(default_fill) {
        out.push_str(&format!(" fill=\"{}\"", escape_xml_attr(f)));
    }
    if let Some(w) = stroke_w {
        out.push_str(&format!(" stroke-width=\"{}\"", fmt_svg_num(w)));
    }
    if let Some(op) = opacity {
        out.push_str(&format!(" opacity=\"{}\"", fmt_svg_num(op)));
    }
}

fn extract_svg_points(val: &Value) -> Option<String> {
    let pts = val.to_vec()?;
    let mut parts = Vec::with_capacity(pts.len());
    for pt in pts {
        let coords = pt.to_vec()?;
        if coords.len() >= 2 {
            let x = extract_num(&coords[0])?;
            let y = extract_num(&coords[1])?;
            parts.push(format!("{},{}", fmt_svg_num(x), fmt_svg_num(y)));
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

fn compile_svg_shape(shape: &Value) -> Result<String, LispError> {
    // Support pure-alist shape specs: '((type . rect) (x . 10) (y . 10) (w . 80) (h . 40) (stroke . "#fff"))
    if let Some(t_val) = lookup_alist("type", shape) {
        let kind = extract_str(&t_val)
            .ok_or_else(|| LispError::Eval("SVG shape 'type' must be a string or symbol".into()))?
            .to_ascii_lowercase();
        let mut out = String::new();
        match kind.as_str() {
            "line" => {
                let x1 = lookup_alist("x1", shape).and_then(|v| extract_num(&v)).unwrap_or(0.0);
                let y1 = lookup_alist("y1", shape).and_then(|v| extract_num(&v)).unwrap_or(0.0);
                let x2 = lookup_alist("x2", shape).and_then(|v| extract_num(&v)).unwrap_or(0.0);
                let y2 = lookup_alist("y2", shape).and_then(|v| extract_num(&v)).unwrap_or(0.0);
                out.push_str(&format!(
                    "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"",
                    fmt_svg_num(x1), fmt_svg_num(y1), fmt_svg_num(x2), fmt_svg_num(y2)
                ));
                append_svg_style_attrs(&mut out, shape, Some("#cccccc"), None);
                out.push_str("/>");
            }
            "rect" => {
                let x = lookup_alist("x", shape).and_then(|v| extract_num(&v)).unwrap_or(0.0);
                let y = lookup_alist("y", shape).and_then(|v| extract_num(&v)).unwrap_or(0.0);
                let w = lookup_alist("width", shape)
                    .or_else(|| lookup_alist("w", shape))
                    .and_then(|v| extract_num(&v))
                    .unwrap_or(0.0);
                let h = lookup_alist("height", shape)
                    .or_else(|| lookup_alist("h", shape))
                    .and_then(|v| extract_num(&v))
                    .unwrap_or(0.0);
                out.push_str(&format!(
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"",
                    fmt_svg_num(x), fmt_svg_num(y), fmt_svg_num(w), fmt_svg_num(h)
                ));
                if let Some(rx) = lookup_alist("rx", shape).and_then(|v| extract_num(&v)) {
                    out.push_str(&format!(" rx=\"{}\"", fmt_svg_num(rx)));
                }
                append_svg_style_attrs(&mut out, shape, Some("#cccccc"), Some("none"));
                out.push_str("/>");
            }
            "circle" => {
                let cx = lookup_alist("cx", shape)
                    .or_else(|| lookup_alist("x", shape))
                    .and_then(|v| extract_num(&v))
                    .unwrap_or(0.0);
                let cy = lookup_alist("cy", shape)
                    .or_else(|| lookup_alist("y", shape))
                    .and_then(|v| extract_num(&v))
                    .unwrap_or(0.0);
                let r = lookup_alist("r", shape)
                    .or_else(|| lookup_alist("radius", shape))
                    .and_then(|v| extract_num(&v))
                    .unwrap_or(0.0);
                out.push_str(&format!(
                    "<circle cx=\"{}\" cy=\"{}\" r=\"{}\"",
                    fmt_svg_num(cx), fmt_svg_num(cy), fmt_svg_num(r)
                ));
                append_svg_style_attrs(&mut out, shape, Some("#cccccc"), Some("none"));
                out.push_str("/>");
            }
            "ellipse" => {
                let cx = lookup_alist("cx", shape).and_then(|v| extract_num(&v)).unwrap_or(0.0);
                let cy = lookup_alist("cy", shape).and_then(|v| extract_num(&v)).unwrap_or(0.0);
                let rx = lookup_alist("rx", shape).and_then(|v| extract_num(&v)).unwrap_or(0.0);
                let ry = lookup_alist("ry", shape).and_then(|v| extract_num(&v)).unwrap_or(0.0);
                out.push_str(&format!(
                    "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"",
                    fmt_svg_num(cx), fmt_svg_num(cy), fmt_svg_num(rx), fmt_svg_num(ry)
                ));
                append_svg_style_attrs(&mut out, shape, Some("#cccccc"), Some("none"));
                out.push_str("/>");
            }
            "polyline" | "polygon" => {
                let pts_val = lookup_alist("points", shape).unwrap_or(Value::Nil);
                let pts_str = extract_svg_points(&pts_val).unwrap_or_default();
                out.push_str(&format!("<{kind} points=\"{pts_str}\""));
                append_svg_style_attrs(&mut out, shape, Some("#cccccc"), Some("none"));
                out.push_str("/>");
            }
            "text" => {
                let x = lookup_alist("x", shape).and_then(|v| extract_num(&v)).unwrap_or(0.0);
                let y = lookup_alist("y", shape).and_then(|v| extract_num(&v)).unwrap_or(0.0);
                let content = lookup_alist("text", shape)
                    .and_then(|v| extract_str(&v))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "<text x=\"{}\" y=\"{}\"",
                    fmt_svg_num(x), fmt_svg_num(y)
                ));
                if let Some(fs) = lookup_alist("font-size", shape)
                    .or_else(|| lookup_alist("size", shape))
                    .and_then(|v| extract_num(&v))
                {
                    out.push_str(&format!(" font-size=\"{}\"", fmt_svg_num(fs)));
                }
                if let Some(anchor) = lookup_alist("anchor", shape).and_then(|v| extract_str(&v)) {
                    out.push_str(&format!(" text-anchor=\"{}\"", escape_xml_attr(&anchor)));
                }
                append_svg_style_attrs(&mut out, shape, None, Some("#cccccc"));
                out.push_str(&format!(">{}</text>", escape_xml_attr(&content)));
            }
            other => {
                return Err(LispError::Eval(format!("Unknown SVG shape type: '{other}'")));
            }
        }
        return Ok(out);
    }

    // Positional shorthand: (rect x y w h [props]), (line x1 y1 x2 y2 [props]), (circle cx cy r [props]), etc.
    let items = shape
        .to_vec()
        .ok_or_else(|| LispError::Eval(format!("Invalid SVG shape specification: {shape}")))?;
    if items.is_empty() {
        return Ok(String::new());
    }
    let kind = extract_str(&items[0])
        .ok_or_else(|| LispError::Eval("SVG shape must begin with shape name".into()))?
        .to_ascii_lowercase();
    let mut out = String::new();
    match kind.as_str() {
        "line" if items.len() >= 5 => {
            let x1 = extract_num(&items[1]).unwrap_or(0.0);
            let y1 = extract_num(&items[2]).unwrap_or(0.0);
            let x2 = extract_num(&items[3]).unwrap_or(0.0);
            let y2 = extract_num(&items[4]).unwrap_or(0.0);
            let props = items.get(5).cloned().unwrap_or(Value::Nil);
            out.push_str(&format!(
                "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"",
                fmt_svg_num(x1), fmt_svg_num(y1), fmt_svg_num(x2), fmt_svg_num(y2)
            ));
            append_svg_style_attrs(&mut out, &props, Some("#cccccc"), None);
            out.push_str("/>");
        }
        "rect" if items.len() >= 5 => {
            let x = extract_num(&items[1]).unwrap_or(0.0);
            let y = extract_num(&items[2]).unwrap_or(0.0);
            let w = extract_num(&items[3]).unwrap_or(0.0);
            let h = extract_num(&items[4]).unwrap_or(0.0);
            let props = items.get(5).cloned().unwrap_or(Value::Nil);
            out.push_str(&format!(
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"",
                fmt_svg_num(x), fmt_svg_num(y), fmt_svg_num(w), fmt_svg_num(h)
            ));
            if let Some(rx) = lookup_alist("rx", &props).and_then(|v| extract_num(&v)) {
                out.push_str(&format!(" rx=\"{}\"", fmt_svg_num(rx)));
            }
            append_svg_style_attrs(&mut out, &props, Some("#cccccc"), Some("none"));
            out.push_str("/>");
        }
        "circle" if items.len() >= 4 => {
            let cx = extract_num(&items[1]).unwrap_or(0.0);
            let cy = extract_num(&items[2]).unwrap_or(0.0);
            let r = extract_num(&items[3]).unwrap_or(0.0);
            let props = items.get(4).cloned().unwrap_or(Value::Nil);
            out.push_str(&format!(
                "<circle cx=\"{}\" cy=\"{}\" r=\"{}\"",
                fmt_svg_num(cx), fmt_svg_num(cy), fmt_svg_num(r)
            ));
            append_svg_style_attrs(&mut out, &props, Some("#cccccc"), Some("none"));
            out.push_str("/>");
        }
        "ellipse" if items.len() >= 5 => {
            let cx = extract_num(&items[1]).unwrap_or(0.0);
            let cy = extract_num(&items[2]).unwrap_or(0.0);
            let rx = extract_num(&items[3]).unwrap_or(0.0);
            let ry = extract_num(&items[4]).unwrap_or(0.0);
            let props = items.get(5).cloned().unwrap_or(Value::Nil);
            out.push_str(&format!(
                "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"",
                fmt_svg_num(cx), fmt_svg_num(cy), fmt_svg_num(rx), fmt_svg_num(ry)
            ));
            append_svg_style_attrs(&mut out, &props, Some("#cccccc"), Some("none"));
            out.push_str("/>");
        }
        "polyline" | "polygon" if items.len() >= 2 => {
            let pts_str = extract_svg_points(&items[1]).unwrap_or_default();
            let props = items.get(2).cloned().unwrap_or(Value::Nil);
            out.push_str(&format!("<{kind} points=\"{pts_str}\""));
            append_svg_style_attrs(&mut out, &props, Some("#cccccc"), Some("none"));
            out.push_str("/>");
        }
        "text" if items.len() >= 4 => {
            let x = extract_num(&items[1]).unwrap_or(0.0);
            let y = extract_num(&items[2]).unwrap_or(0.0);
            let content = extract_str(&items[3]).unwrap_or_else(|| items[3].to_string());
            let props = items.get(4).cloned().unwrap_or(Value::Nil);
            out.push_str(&format!(
                "<text x=\"{}\" y=\"{}\"",
                fmt_svg_num(x), fmt_svg_num(y)
            ));
            if let Some(fs) = lookup_alist("font-size", &props)
                .or_else(|| lookup_alist("size", &props))
                .and_then(|v| extract_num(&v))
            {
                out.push_str(&format!(" font-size=\"{}\"", fmt_svg_num(fs)));
            }
            if let Some(anchor) = lookup_alist("anchor", &props).and_then(|v| extract_str(&v)) {
                out.push_str(&format!(" text-anchor=\"{}\"", escape_xml_attr(&anchor)));
            }
            append_svg_style_attrs(&mut out, &props, None, Some("#cccccc"));
            out.push_str(&format!(">{}</text>", escape_xml_attr(&content)));
        }
        other => {
            return Err(LispError::Eval(format!(
                "Invalid or unsupported SVG shape: '{other}'"
            )));
        }
    }
    Ok(out)
}

/// Resolve an SVG document string from an `oc-svg` options alist:
/// - `(file . "path.svg")` loads an SVG file from disk
/// - `(shapes . (...))` compiles declarative LISP shapes into a standalone `<svg>` document
/// - `(svg . "<svg ...>")` uses raw SVG markup directly
fn resolve_svg_source(opts: &Value) -> Result<String, LispError> {
    if let Some(raw) = lookup_alist("svg", opts).and_then(|v| extract_str(&v)) {
        if !raw.is_empty() {
            return Ok(raw);
        }
    }
    if let Some(path) = lookup_alist("file", opts).and_then(|v| extract_str(&v)) {
        return std::fs::read_to_string(&path).map_err(|e| {
            LispError::Eval(format!("oc-svg failed to read file '{path}': {e}"))
        });
    }
    if let Some(shapes_val) = lookup_alist("shapes", opts) {
        let w = lookup_alist("width", opts)
            .and_then(|v| extract_num(&v))
            .unwrap_or(200.0);
        let h = lookup_alist("view-height", opts)
            .or_else(|| lookup_alist("height", opts))
            .and_then(|v| extract_num(&v))
            .unwrap_or(120.0);
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {} {}\">",
            fmt_svg_num(w),
            fmt_svg_num(h)
        );
        if let Some(bg) = lookup_alist("background", opts).and_then(|v| extract_str(&v)) {
            svg.push_str(&format!(
                "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
                fmt_svg_num(w),
                fmt_svg_num(h),
                escape_xml_attr(&bg)
            ));
        }
        let shape_list = match shapes_val.to_vec() {
            Some(v) if v.len() == 1 && v[0].to_vec().is_some() && lookup_alist("type", &v[0]).is_none() => {
                // Handle 2-element list `(shapes ((rect ...)))` as well as dotted `(shapes . ((rect ...)))`
                let inner = v[0].to_vec().unwrap_or_default();
                if inner.first().and_then(extract_str).is_some() {
                    v
                } else {
                    inner
                }
            }
            Some(v) => v,
            None => Vec::new(),
        };
        for shape in &shape_list {
            let elem = compile_svg_shape(shape)?;
            svg.push_str(&elem);
        }
        svg.push_str("</svg>");
        return Ok(svg);
    }
    Err(LispError::Eval(
        "oc-svg requires one of (file . path), (shapes . list), or (svg . markup) in options alist"
            .into(),
    ))
}

/// Helper to convert a Lisp value to a DialogControl.
pub fn lisp_to_control(val: &Value) -> Result<DialogControl, LispError> {
    let type_val = lookup_alist("type", val).ok_or_else(|| {
        LispError::Eval(format!("Control definition missing 'type': {}", val))
    })?;
    let ctype = extract_str(&type_val)
        .ok_or_else(|| LispError::Eval("Control 'type' must be string or symbol".into()))?
        .to_ascii_uppercase();

    match ctype.as_str() {
        "ROW" => {
            let controls_val = lookup_alist("controls", val).unwrap_or(Value::Nil);
            let ctrl_vec = controls_val.to_vec().unwrap_or_default();
            let mut controls = Vec::new();
            for c in ctrl_vec {
                controls.push(lisp_to_control(&c)?);
            }
            let align_h = lookup_alist("align-h", val).as_ref().and_then(parse_align_h);
            let align_v = lookup_alist("align-v", val).as_ref().and_then(parse_align_v);
            Ok(DialogControl::Row { controls, align_h, align_v })
        }
        "COLUMN" => {
            let controls_val = lookup_alist("controls", val).unwrap_or(Value::Nil);
            let ctrl_vec = controls_val.to_vec().unwrap_or_default();
            let mut controls = Vec::new();
            for c in ctrl_vec {
                controls.push(lisp_to_control(&c)?);
            }
            let align_h = lookup_alist("align-h", val).as_ref().and_then(parse_align_h);
            let align_v = lookup_alist("align-v", val).as_ref().and_then(parse_align_v);
            Ok(DialogControl::Column { controls, align_h, align_v })
        }
        "TEXT" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .ok_or_else(|| LispError::Eval("Text control missing 'id'".into()))?;
            let label = extract_str(&lookup_alist("label", val).unwrap_or(Value::Nil))
                .unwrap_or_else(|| id.clone());
            let default = extract_str(&lookup_alist("default", val).unwrap_or(Value::Nil))
                .unwrap_or_default();
            Ok(DialogControl::Text { id, label, default })
        }
        "NUMBER" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .ok_or_else(|| LispError::Eval("Number control missing 'id'".into()))?;
            let label = extract_str(&lookup_alist("label", val).unwrap_or(Value::Nil))
                .unwrap_or_else(|| id.clone());
            let default = lookup_alist("default", val)
                .as_ref()
                .and_then(extract_num)
                .unwrap_or(0.0);
            let min = lookup_alist("min", val).as_ref().and_then(extract_num);
            let max = lookup_alist("max", val).as_ref().and_then(extract_num);
            let step = lookup_alist("step", val).as_ref().and_then(extract_num);
            Ok(DialogControl::Number {
                id,
                label,
                default,
                min,
                max,
                step,
            })
        }
        "CHECKBOX" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .ok_or_else(|| LispError::Eval("Checkbox control missing 'id'".into()))?;
            let label = extract_str(&lookup_alist("label", val).unwrap_or(Value::Nil))
                .unwrap_or_else(|| id.clone());
            let default = lookup_alist("default", val)
                .map(|v| v.is_truthy())
                .unwrap_or(false);
            Ok(DialogControl::Checkbox { id, label, default })
        }
        "CHOICE" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .ok_or_else(|| LispError::Eval("Choice control missing 'id'".into()))?;
            let label = extract_str(&lookup_alist("label", val).unwrap_or(Value::Nil))
                .unwrap_or_else(|| id.clone());
            let options_raw = lookup_alist("options", val)
                .and_then(|v| v.to_vec())
                .unwrap_or_default();
            let mut options = Vec::new();
            for opt in &options_raw {
                if let Some(s) = extract_str(opt) {
                    options.push(s);
                } else {
                    options.push(opt.to_string());
                }
            }

            let default_index = match lookup_alist("default", val) {
                Some(Value::Int(i)) => {
                    if i >= 0 && (i as usize) < options.len() {
                        i as usize
                    } else {
                        0
                    }
                }
                Some(ref v) => {
                    if let Some(s) = extract_str(v) {
                        options
                            .iter()
                            .position(|opt| opt.eq_ignore_ascii_case(&s))
                            .unwrap_or(0)
                    } else {
                        0
                    }
                }
                None => 0,
            };

            Ok(DialogControl::Choice {
                id,
                label,
                options,
                default_index,
            })
        }
        "COLOR" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .ok_or_else(|| LispError::Eval("Color control missing 'id'".into()))?;
            let label = extract_str(&lookup_alist("label", val).unwrap_or(Value::Nil))
                .unwrap_or_else(|| id.clone());
            let mut rgb = [0u8, 0, 0];
            if let Some(rgb_list) = lookup_alist("default", val).and_then(|v| v.to_vec()) {
                if rgb_list.len() >= 3 {
                    if let Value::Int(r) = rgb_list[0] {
                        rgb[0] = r.clamp(0, 255) as u8;
                    }
                    if let Value::Int(g) = rgb_list[1] {
                        rgb[1] = g.clamp(0, 255) as u8;
                    }
                    if let Value::Int(b) = rgb_list[2] {
                        rgb[2] = b.clamp(0, 255) as u8;
                    }
                }
            }
            Ok(DialogControl::Color {
                id,
                label,
                default: rgb,
            })
        }
        "FILE" | "FILEPICKER" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .ok_or_else(|| LispError::Eval("FilePicker control missing 'id'".into()))?;
            let label = extract_str(&lookup_alist("label", val).unwrap_or(Value::Nil))
                .unwrap_or_else(|| id.clone());
            let default_path = extract_str(&lookup_alist("default", val).unwrap_or(Value::Nil))
                .unwrap_or_default();
            let filter_name = extract_str(&lookup_alist("filter", val).unwrap_or(Value::Nil))
                .unwrap_or_else(|| "All Files".into());
            let mut extensions = Vec::new();
            if let Some(ext_list) = lookup_alist("extensions", val).and_then(|v| v.to_vec()) {
                for ext in ext_list {
                    if let Some(s) = extract_str(&ext) {
                        extensions.push(s);
                    }
                }
            }
            let save = lookup_alist("save", val)
                .map(|v| v.is_truthy())
                .unwrap_or(false);
            Ok(DialogControl::FilePicker {
                id,
                label,
                default_path,
                filter_name,
                extensions,
                save,
            })
        }
        "FIELDS" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .unwrap_or_else(|| "fields".into());
            let title = extract_str(&lookup_alist("title", val).unwrap_or(Value::Nil));
            let collapsed = lookup_alist("collapsed", val)
                .map(|v| v.is_truthy())
                .unwrap_or(false);
            let controls_val = lookup_alist("controls", val).unwrap_or(Value::Nil);
            let ctrl_vec = controls_val.to_vec().unwrap_or_default();
            let mut controls = Vec::new();
            for c in ctrl_vec {
                controls.push(lisp_to_control(&c)?);
            }
            Ok(DialogControl::Fields {
                id,
                title,
                controls,
                collapsed,
            })
        }
        "TABLE" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .ok_or_else(|| LispError::Eval("Table control missing 'id'".into()))?;
            let label = extract_str(&lookup_alist("label", val).unwrap_or(Value::Nil));
            let mut headers = Vec::new();
            if let Some(h_list) = lookup_alist("headers", val).and_then(|v| v.to_vec()) {
                for h in h_list {
                    if let Some(s) = extract_str(&h) {
                        headers.push(s);
                    } else {
                        headers.push(h.to_string());
                    }
                }
            }
            let mut rows = Vec::new();
            if let Some(r_list) = lookup_alist("rows", val).and_then(|v| v.to_vec()) {
                for r in r_list {
                    if let Some(cell_list) = r.to_vec() {
                        let row: Vec<String> = cell_list
                            .into_iter()
                            .map(|cell| extract_str(&cell).unwrap_or_else(|| cell.to_string()))
                            .collect();
                        rows.push(row);
                    }
                }
            }
            let allow_add = lookup_alist("allow_add", val)
                .map(|v| v.is_truthy())
                .unwrap_or(true);
            let allow_delete = lookup_alist("allow_delete", val)
                .map(|v| v.is_truthy())
                .unwrap_or(true);
            Ok(DialogControl::Table {
                id,
                label,
                headers,
                rows,
                allow_add,
                allow_delete,
            })
        }
        "BUTTON" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .ok_or_else(|| LispError::Eval("Button control missing 'id'".into()))?;
            let label = extract_str(&lookup_alist("label", val).unwrap_or(Value::Nil))
                .unwrap_or_else(|| id.clone());
            let action = extract_str(&lookup_alist("action", val).unwrap_or(Value::Nil));
            let align_h = lookup_alist("align-h", val).as_ref().and_then(parse_align_h);
            let width = lookup_alist("width", val).as_ref().and_then(extract_num).map(|w| w as f32);
            Ok(DialogControl::Button { id, label, action, align_h, width })
        }
        "INFO" | "INFOTEXT" => {
            let raw_text = extract_str(&lookup_alist("text", val).unwrap_or(Value::Nil))
                .unwrap_or_default();
            let align_h = lookup_alist("align-h", val).as_ref().and_then(parse_align_h);
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil));
            if let Some(id_str) = id {
                if !id_str.is_empty() {
                    return Ok(DialogControl::Label {
                        id: id_str,
                        text: raw_text,
                        align_h,
                    });
                }
            }
            Ok(DialogControl::InfoText { text: raw_text, align_h })
        }
        "LABEL" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .unwrap_or_default();
            let text = extract_str(&lookup_alist("text", val).unwrap_or(Value::Nil))
                .unwrap_or_default();
            let align_h = lookup_alist("align-h", val).as_ref().and_then(parse_align_h);
            if id.is_empty() {
                Ok(DialogControl::InfoText { text, align_h })
            } else {
                Ok(DialogControl::Label { id, text, align_h })
            }
        }
        "STYLEDTEXT" | "STYLED-TEXT" => {
            let text = extract_str(&lookup_alist("text", val).unwrap_or(Value::Nil))
                .unwrap_or_default();
            let style = lookup_alist("style", val)
                .as_ref()
                .map(parse_text_style)
                .unwrap_or_default();
            let align_h = lookup_alist("align-h", val).as_ref().and_then(parse_align_h);
            Ok(DialogControl::StyledText {
                text,
                style,
                align_h,
            })
        }
        "SVG" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .ok_or_else(|| LispError::Eval("Svg control missing 'id'".into()))?;
            let svg = resolve_svg_source(val)?;
            let height = lookup_alist("display-height", val)
                .or_else(|| lookup_alist("height", val))
                .as_ref()
                .and_then(extract_num)
                .map(|h| h as f32);
            Ok(DialogControl::Svg { id, svg, height })
        }
        "FOLDER" | "FOLDERPICKER" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .ok_or_else(|| LispError::Eval("FolderPicker control missing 'id'".into()))?;
            let label = extract_str(&lookup_alist("label", val).unwrap_or(Value::Nil))
                .unwrap_or_else(|| id.clone());
            let default_path = extract_str(&lookup_alist("default", val).unwrap_or(Value::Nil))
                .unwrap_or_default();
            Ok(DialogControl::FolderPicker {
                id,
                label,
                default_path,
            })
        }
        "DATE" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .ok_or_else(|| LispError::Eval("Date control missing 'id'".into()))?;
            let label = extract_str(&lookup_alist("label", val).unwrap_or(Value::Nil))
                .unwrap_or_else(|| id.clone());
            let default = extract_str(&lookup_alist("default", val).unwrap_or(Value::Nil))
                .unwrap_or_default();
            let format = extract_str(&lookup_alist("format", val).unwrap_or(Value::Nil))
                .unwrap_or_default();
            Ok(DialogControl::Date {
                id,
                label,
                default,
                format,
            })
        }
        "SLIDER" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .ok_or_else(|| LispError::Eval("Slider control missing 'id'".into()))?;
            let label = extract_str(&lookup_alist("label", val).unwrap_or(Value::Nil))
                .unwrap_or_else(|| id.clone());
            let min = lookup_alist("min", val)
                .as_ref()
                .and_then(extract_num)
                .unwrap_or(0.0);
            let max = lookup_alist("max", val)
                .as_ref()
                .and_then(extract_num)
                .unwrap_or(100.0);
            let default = lookup_alist("default", val)
                .as_ref()
                .and_then(extract_num)
                .unwrap_or(min);
            let step = lookup_alist("step", val).as_ref().and_then(extract_num);
            Ok(DialogControl::Slider {
                id,
                label,
                default,
                min,
                max,
                step,
            })
        }
        "RADIO" | "RADIOGROUP" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .ok_or_else(|| LispError::Eval("RadioGroup control missing 'id'".into()))?;
            let label = extract_str(&lookup_alist("label", val).unwrap_or(Value::Nil))
                .unwrap_or_default();
            let options = lookup_alist("options", val)
                .map(|v| extract_string_list(&v))
                .unwrap_or_default();
            let default_index = match lookup_alist("default", val)
                .or_else(|| lookup_alist("selected", val))
            {
                Some(ref v) => {
                    if let Some(n) = extract_num(v) {
                        let idx = (n.max(0.0)) as usize;
                        if options.is_empty() { 0 } else { idx.min(options.len() - 1) }
                    } else if let Some(s) = extract_str(v) {
                        options
                            .iter()
                            .position(|opt| opt.eq_ignore_ascii_case(&s))
                            .unwrap_or(0)
                    } else {
                        0
                    }
                }
                None => 0,
            };
            let horizontal = lookup_alist("horizontal", val)
                .map(|v| extract_bool(&v))
                .unwrap_or_else(|| {
                    lookup_alist("orientation", val)
                        .and_then(|v| extract_str(&v))
                        .is_some_and(|s| s.eq_ignore_ascii_case("horizontal") || s.eq_ignore_ascii_case("row"))
                });
            Ok(DialogControl::RadioGroup {
                id,
                label,
                options,
                default_index,
                horizontal,
            })
        }
        "LISTBOX" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .ok_or_else(|| LispError::Eval("ListBox control missing 'id'".into()))?;
            let label = extract_str(&lookup_alist("label", val).unwrap_or(Value::Nil))
                .unwrap_or_default();
            let options = lookup_alist("options", val)
                .map(|v| extract_string_list(&v))
                .unwrap_or_default();
            let multi_select = lookup_alist("multi-select", val)
                .or_else(|| lookup_alist("multi_select", val))
                .map(|v| extract_bool(&v))
                .unwrap_or(false);
            let height = lookup_alist("height", val)
                .as_ref()
                .and_then(extract_num)
                .map(|h| h as f32);
            let mut default_selected = Vec::new();
            if let Some(sel_val) = lookup_alist("selected", val)
                .or_else(|| lookup_alist("default", val))
            {
                if let Some(n) = extract_num(&sel_val) {
                    let idx = (n.max(0.0)) as usize;
                    if idx < options.len() {
                        default_selected.push(idx);
                    }
                } else if let Some(s) = extract_str(&sel_val) {
                    if let Some(pos) = options.iter().position(|opt| opt.eq_ignore_ascii_case(&s)) {
                        default_selected.push(pos);
                    }
                } else if let Some(items) = sel_val.to_vec() {
                    let effective = if items.len() == 1 && matches!(items[0], Value::Cons(_)) {
                        items[0].to_vec().unwrap_or(items)
                    } else {
                        items
                    };
                    for item in effective {
                        if let Some(n) = extract_num(&item) {
                            let idx = (n.max(0.0)) as usize;
                            if idx < options.len() && !default_selected.contains(&idx) {
                                default_selected.push(idx);
                            }
                        } else if let Some(s) = extract_str(&item) {
                            if let Some(pos) =
                                options.iter().position(|opt| opt.eq_ignore_ascii_case(&s))
                            {
                                if !default_selected.contains(&pos) {
                                    default_selected.push(pos);
                                }
                            }
                        }
                    }
                }
            }
            Ok(DialogControl::ListBox {
                id,
                label,
                options,
                default_selected,
                multi_select,
                height,
            })
        }
        "PASSWORD" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .ok_or_else(|| LispError::Eval("Password control missing 'id'".into()))?;
            let label = extract_str(&lookup_alist("label", val).unwrap_or(Value::Nil))
                .unwrap_or_else(|| id.clone());
            let default = extract_str(&lookup_alist("default", val).unwrap_or(Value::Nil))
                .unwrap_or_default();
            Ok(DialogControl::Password { id, label, default })
        }
        "IMAGEBUTTON" | "SVGBUTTON" | "SVG-BUTTON" => {
            let id = extract_str(&lookup_alist("id", val).unwrap_or(Value::Nil))
                .ok_or_else(|| LispError::Eval("ImageButton control missing 'id'".into()))?;
            let label = lookup_alist("label", val).and_then(|v| extract_str(&v));
            let svg = resolve_svg_source(val)?;
            let height = lookup_alist("display-height", val)
                .or_else(|| lookup_alist("height", val))
                .as_ref()
                .and_then(extract_num)
                .map(|h| h as f32);
            let action = lookup_alist("action", val).and_then(|v| extract_str(&v));
            Ok(DialogControl::ImageButton {
                id,
                label,
                svg,
                height,
                action,
            })
        }
        other => Err(LispError::Eval(format!("Unknown control type: '{other}'"))),
    }
}

/// Helper to convert a Lisp item into a DialogRow.
pub fn lisp_to_row(val: &Value) -> Result<DialogRow, LispError> {
    if let Some(ctype_val) = lookup_alist("type", val) {
        if let Some(ctype) = extract_str(&ctype_val) {
            if ctype.eq_ignore_ascii_case("ROW") {
                let controls_val = lookup_alist("controls", val).unwrap_or(Value::Nil);
                let ctrl_vec = controls_val.to_vec().unwrap_or_default();
                let mut controls = Vec::new();
                for c in ctrl_vec {
                    controls.push(lisp_to_control(&c)?);
                }
                let align_h = lookup_alist("align-h", val).as_ref().and_then(parse_align_h);
                let align_v = lookup_alist("align-v", val).as_ref().and_then(parse_align_v);
                let mut row = DialogRow::new(controls);
                row.align_h = align_h;
                row.align_v = align_v;
                return Ok(row);
            }
        }
    }

    // Single control wrapped in a row
    let ctrl = lisp_to_control(val)?;
    Ok(DialogRow::single(ctrl))
}

/// Convert a Lisp dialog structure into a DialogDef.
pub fn lisp_to_dialog_def(val: &Value) -> Result<DialogDef, LispError> {
    let title = extract_str(&lookup_alist("title", val).unwrap_or(Value::Nil))
        .unwrap_or_else(|| "OpenCAD Studio".to_string());
    let mut def = DialogDef::new(title);

    if let Some(w) = lookup_alist("width", val).as_ref().and_then(extract_num) {
        def.width = Some(w as f32);
    }
    if let Some(sub) = lookup_alist("submit", val).as_ref().and_then(extract_str) {
        def.submit_label = sub;
    }
    if let Some(can) = lookup_alist("cancel", val).as_ref().and_then(extract_str) {
        def.cancel_label = can;
    }
    if let Some(v) = lookup_alist("validate", val)
        .or_else(|| lookup_alist("validate-on-submit", val))
    {
        def.validate_on_submit = extract_bool(&v);
    }

    let rows_val = lookup_alist("rows", val).unwrap_or(Value::Nil);
    if let Some(row_vec) = rows_val.to_vec() {
        for r in row_vec {
            def.rows.push(lisp_to_row(&r)?);
        }
    }

    Ok(def)
}

/// Convert a host dialog value map into a LISP association list.
///
/// Preserves top-level `(section_id . sub_alist)` entries for `DialogValue::Fields`,
/// and also exposes flattened `(child_id . value)` entries at the top level (without
/// shadowing explicit top-level keys) so `(oc-get-* "eb_width" values)` works cleanly
/// for controls grouped inside `oc-fields`.
fn dialog_map_to_lisp_alist(values: HashMap<String, DialogValue>) -> Value {
    fn collect_flat(
        map: &HashMap<String, DialogValue>,
        seen: &mut std::collections::HashSet<String>,
        out: &mut Vec<Value>,
    ) {
        for (k, v) in map {
            if let DialogValue::Fields(inner) = v {
                collect_flat(inner, seen, out);
            } else if seen.insert(k.to_ascii_lowercase()) {
                out.push(Value::cons(Value::Str(k.clone()), dialog_value_to_lisp(v.clone())));
            }
        }
    }

    let mut seen: std::collections::HashSet<String> = values
        .keys()
        .map(|k| k.to_ascii_lowercase())
        .collect();
    let mut pairs = Vec::with_capacity(values.len());
    let mut flat_extras = Vec::new();
    for (k, v) in values {
        if let DialogValue::Fields(ref inner) = v {
            collect_flat(inner, &mut seen, &mut flat_extras);
        }
        pairs.push(Value::cons(Value::Str(k), dialog_value_to_lisp(v)));
    }
    pairs.extend(flat_extras);
    Value::from_slice(&pairs)
}

/// Convert a DialogValue from Rust back to a Lisp Value.
pub fn dialog_value_to_lisp(dv: DialogValue) -> Value {
    match dv {
        DialogValue::Text(s) => Value::Str(s),
        DialogValue::Number(n) => Value::Real(n),
        DialogValue::Bool(b) => {
            if b {
                Value::T
            } else {
                Value::Nil
            }
        }
        DialogValue::Choice { text, .. } => Value::Str(text),
        DialogValue::Color([r, g, b]) => Value::from_slice(&[
            Value::Int(r as i64),
            Value::Int(g as i64),
            Value::Int(b as i64),
        ]),
        DialogValue::FilePath(p) => Value::Str(p),
        DialogValue::Fields(map) => {
            let mut pairs = Vec::new();
            for (k, v) in map {
                pairs.push(Value::cons(Value::Str(k), dialog_value_to_lisp(v)));
            }
            Value::from_slice(&pairs)
        }
        DialogValue::Table(rows) => {
            let mut row_values = Vec::new();
            for row in rows {
                let cell_values: Vec<Value> = row.into_iter().map(Value::Str).collect();
                row_values.push(Value::from_slice(&cell_values));
            }
            Value::from_slice(&row_values)
        }
        DialogValue::ChoiceOptions { options, .. } => {
            let opt_vals: Vec<Value> = options.into_iter().map(Value::Str).collect();
            Value::from_slice(&opt_vals)
        }
        DialogValue::Enabled(b) | DialogValue::Visible(b) => {
            if b { Value::T } else { Value::Nil }
        }
        DialogValue::MultiChoice { texts, .. } => {
            let vals: Vec<Value> = texts.into_iter().map(Value::Str).collect();
            Value::from_slice(&vals)
        }
    }
}

/// Convert a Lisp Value into a DialogValue (e.g. for panel updates).
pub fn lisp_to_dialog_value(val: &Value) -> DialogValue {
    match val {
        Value::Str(s) => DialogValue::Text(s.clone()),
        Value::Sym(s) => DialogValue::Text(s.as_str().to_string()),
        Value::Real(r) => DialogValue::Number(*r),
        Value::Int(i) => DialogValue::Number(*i as f64),
        Value::T => DialogValue::Bool(true),
        Value::Nil => DialogValue::Bool(false),
        Value::Cons(_) => {
            if let Some(items) = val.to_vec() {
                if items.is_empty() {
                    return DialogValue::Table(Vec::new());
                }
                // Check if color list of 3 integers
                if items.len() == 3 && items.iter().all(|i| matches!(i, Value::Int(_))) {
                    let r = if let Value::Int(v) = items[0] { v.clamp(0, 255) as u8 } else { 0 };
                    let g = if let Value::Int(v) = items[1] { v.clamp(0, 255) as u8 } else { 0 };
                    let b = if let Value::Int(v) = items[2] { v.clamp(0, 255) as u8 } else { 0 };
                    return DialogValue::Color([r, g, b]);
                }
                // Check if table (list of lists)
                if items.iter().all(|i| i.to_vec().is_some()) {
                    let mut rows = Vec::new();
                    for row_val in items {
                        if let Some(cells) = row_val.to_vec() {
                            let row_strs: Vec<String> = cells
                                .into_iter()
                                .map(|c| extract_str(&c).unwrap_or_else(|| c.to_string()))
                                .collect();
                            rows.push(row_strs);
                        }
                    }
                    return DialogValue::Table(rows);
                }
                // Check if list of strings/symbols (for ChoiceOptions)
                if items.iter().all(|i| matches!(i, Value::Str(_) | Value::Sym(_))) {
                    let opt_strs: Vec<String> = items
                        .into_iter()
                        .filter_map(|c| extract_str(&c))
                        .collect();
                    return DialogValue::ChoiceOptions {
                        options: opt_strs,
                        selected_index: 0,
                    };
                }
                // Check if alist of fields
                let mut map = HashMap::new();
                let mut is_alist = true;
                for item in items {
                    if let Value::Cons(p_rc) = item {
                        let p = p_rc.borrow();
                        if let Some(k) = extract_str(&p.car) {
                            map.insert(k, lisp_to_dialog_value(&p.cdr));
                        } else {
                            is_alist = false;
                            break;
                        }
                    } else {
                        is_alist = false;
                        break;
                    }
                }
                if is_alist {
                    return DialogValue::Fields(map);
                }
            }
            DialogValue::Text(val.to_string())
        }
        _ => DialogValue::Text(val.to_string()),
    }
}

fn is_control_property_key(k: &str) -> bool {
    k.eq_ignore_ascii_case("enabled")
        || k.eq_ignore_ascii_case("isenabled")
        || k.eq_ignore_ascii_case("visible")
        || k.eq_ignore_ascii_case("isvisible")
        || k.eq_ignore_ascii_case("selected")
        || k.eq_ignore_ascii_case("index")
        || k.eq_ignore_ascii_case("selected-index")
        || k.eq_ignore_ascii_case("options")
        || k.eq_ignore_ascii_case("items")
        || k.eq_ignore_ascii_case("value")
}

/// Returns true if `val` is a non-empty association list whose keys are all
/// control-update properties (`enabled`, `visible`, `selected`, `options`, `value`).
fn is_control_property_alist(val: &Value) -> bool {
    let Some(items) = val.to_vec() else {
        return false;
    };
    if items.is_empty() {
        return false;
    }
    items.iter().all(|item| {
        if let Value::Cons(p_rc) = item {
            let p = p_rc.borrow();
            // Symbol keys only (`'((enabled . nil))`): string-keyed pairs such
            // as `(("Value" "12"))` are table rows, not property updates.
            matches!(&p.car, Value::Sym(k) if is_control_property_key(k.as_str()))
        } else {
            false
        }
    })
}

fn extract_string_list(val: &Value) -> Vec<String> {
    let Some(items) = val.to_vec() else {
        return Vec::new();
    };
    // Handle 2-element list `(options ("A" "B"))` as well as dotted `(options . ("A" "B"))`.
    let effective = if items.len() == 1 && matches!(items[0], Value::Cons(_)) {
        items[0].to_vec().unwrap_or(items)
    } else {
        items
    };
    effective
        .into_iter()
        .map(|item| extract_str(&item).unwrap_or_else(|| item.to_string()))
        .collect()
}

/// Expand a single `(control_id . val)` update entry into the host wire `HashMap<String, DialogValue>`.
///
/// Supports both:
/// - Simple value updates: `(cons "txt_name" "Beam A")`, `(cons "chk_join" T)`
/// - Pure property-alist updates:
///   `(cons "eb_width" '((enabled . nil) (visible . T) (value . 250.0)))`
///   `(cons "cmb_mat"  '((selected . 2)))`
///   `(cons "cmb_mat"  '((options . ("Steel" "Concrete")) (selected . 1) (enabled . T)))`
pub fn insert_lisp_control_updates(
    key: &str,
    val: &Value,
    updates: &mut HashMap<String, DialogValue>,
) {
    if is_control_property_alist(val) {
        if let Some(en_val) = lookup_alist("enabled", val).or_else(|| lookup_alist("isenabled", val))
        {
            updates.insert(
                format!("{key}:enabled"),
                DialogValue::Enabled(extract_bool(&en_val)),
            );
        }
        if let Some(vis_val) =
            lookup_alist("visible", val).or_else(|| lookup_alist("isvisible", val))
        {
            updates.insert(
                format!("{key}:visible"),
                DialogValue::Visible(extract_bool(&vis_val)),
            );
        }

        let opts_val = lookup_alist("options", val).or_else(|| lookup_alist("items", val));
        let sel_val = lookup_alist("selected", val)
            .or_else(|| lookup_alist("index", val))
            .or_else(|| lookup_alist("selected-index", val));

        if let Some(ov) = opts_val {
            let options = extract_string_list(&ov);
            let selected_index = match sel_val.as_ref() {
                Some(sv) => {
                    if let Some(n) = extract_num(sv) {
                        let idx = (n.max(0.0)) as usize;
                        if options.is_empty() {
                            0
                        } else {
                            idx.min(options.len() - 1)
                        }
                    } else if let Some(s) = extract_str(sv) {
                        options
                            .iter()
                            .position(|opt| opt.eq_ignore_ascii_case(&s))
                            .unwrap_or(0)
                    } else {
                        0
                    }
                }
                None => 0,
            };
            updates.insert(
                key.to_string(),
                DialogValue::ChoiceOptions {
                    options,
                    selected_index,
                },
            );
        } else if let Some(sv) = sel_val {
            if let Some(n) = extract_num(&sv) {
                updates.insert(
                    key.to_string(),
                    DialogValue::Choice {
                        index: (n.max(0.0)) as usize,
                        text: String::new(),
                    },
                );
            } else if sv.is_nil() {
                updates.insert(
                    key.to_string(),
                    DialogValue::MultiChoice {
                        indices: Vec::new(),
                        texts: Vec::new(),
                    },
                );
            } else if let Some(items) = sv.to_vec() {
                let effective = if items.len() == 1 && matches!(items[0], Value::Cons(_)) {
                    items[0].to_vec().unwrap_or(items)
                } else {
                    items
                };
                let mut indices = Vec::new();
                for item in effective {
                    if let Some(n) = extract_num(&item) {
                        let idx = (n.max(0.0)) as usize;
                        if !indices.contains(&idx) {
                            indices.push(idx);
                        }
                    }
                }
                updates.insert(
                    key.to_string(),
                    DialogValue::MultiChoice {
                        indices,
                        texts: Vec::new(),
                    },
                );
            }
        } else if let Some(v) = lookup_alist("value", val) {
            let unwrapped = match &v {
                Value::Cons(c)
                    if c.borrow().cdr.is_nil() && !matches!(c.borrow().car, Value::Cons(_)) =>
                {
                    c.borrow().car.clone()
                }
                _ => v,
            };
            let target_val = if (key.starts_with("tbl_")
                || key.contains("table")
                || key.contains("files")
                || key.contains("scripts"))
                && unwrapped.is_nil()
            {
                DialogValue::Table(Vec::new())
            } else {
                lisp_to_dialog_value(&unwrapped)
            };
            updates.insert(key.to_string(), target_val);
        }
        return;
    }

    let target_val = if (key.starts_with("tbl_")
        || key.contains("table")
        || key.contains("files")
        || key.contains("scripts"))
        && val.is_nil()
    {
        DialogValue::Table(Vec::new())
    } else {
        lisp_to_dialog_value(val)
    };
    updates.insert(key.to_string(), target_val);
}

pub fn lisp_to_action_response(val: &Value) -> Result<crate::ui_types::DialogActionResponse, String> {
    use crate::ui_types::DialogActionResponse;
    match val {
        Value::Nil => Ok(DialogActionResponse::None),
        Value::Sym(s) => match s.as_str().to_ascii_uppercase().as_str() {
            "SUBMIT" | "OK" => Ok(DialogActionResponse::Submit),
            "CLOSE" | "CANCEL" => Ok(DialogActionResponse::Close),
            "NONE" => Ok(DialogActionResponse::None),
            _ => Ok(DialogActionResponse::None),
        },
        Value::Cons(c_rc) => {
            // Returning an `(oc-dialog ...)` directly replaces the open modal dialog in place.
            if let Some(t_val) = lookup_alist("type", val) {
                if extract_str(&t_val).is_some_and(|s| s.eq_ignore_ascii_case("DIALOG")) {
                    let def = lisp_to_dialog_def(val).map_err(|e| e.to_string())?;
                    return Ok(DialogActionResponse::ReplaceDialog(Box::new(def)));
                }
            }
            // Also support explicit `(cons 'replace (oc-dialog ...))`.
            {
                let pair = c_rc.borrow();
                if extract_str(&pair.car).is_some_and(|s| s.eq_ignore_ascii_case("replace")) {
                    if let Some(t_val) = lookup_alist("type", &pair.cdr) {
                        if extract_str(&t_val).is_some_and(|s| s.eq_ignore_ascii_case("DIALOG")) {
                            let def = lisp_to_dialog_def(&pair.cdr).map_err(|e| e.to_string())?;
                            return Ok(DialogActionResponse::ReplaceDialog(Box::new(def)));
                        }
                    }
                }
            }

            if let Some(items) = val.to_vec() {
                let mut updates = HashMap::new();
                for item in items {
                    if let Value::Cons(p_rc) = item {
                        let p = p_rc.borrow();
                        if let Some(k) = extract_str(&p.car) {
                            insert_lisp_control_updates(&k, &p.cdr, &mut updates);
                        }
                    }
                }
                Ok(DialogActionResponse::UpdateValues(updates))
            } else {
                Ok(DialogActionResponse::None)
            }
        }
        _ => Ok(DialogActionResponse::None),
    }
}

/// Helper to create a standard Lisp association list pair `(key . value)`.
fn pair(key: &str, val: Value) -> Value {
    Value::cons(Value::Sym(Symbol::new(key)), val)
}

/// Register all OpenCAD GUI functions into the Lisp environment.
pub fn register_ui_builtins(env: &mut Env, bridge: Arc<Mutex<dyn CadBridge>>) {
    // ── 1. Traditional MSGBOX ───────────────────────────────────────────────
    let b = bridge.clone();
    let msgbox_fn = move |args: &[Value], _env: &mut _| -> Result<Value, LispError> {
        if args.is_empty() || args.len() > 4 {
            return Err(LispError::WrongArgCount {
                expected: "1 to 4 (prompt [title [buttons [icon]]])",
                actual: args.len(),
            });
        }
        let prompt = match &args[0] {
            Value::Str(s) => s.clone(),
            other => other.to_string(),
        };
        let title = if args.len() >= 2 && !args[1].is_nil() {
            Some(match &args[1] {
                Value::Str(s) => s.clone(),
                other => other.to_string(),
            })
        } else {
            Some("OpenCAD Studio".to_string())
        };

        let mut buttons = if args.len() >= 3 {
            match &args[2] {
                Value::Int(n) => *n as i32,
                _ => 0,
            }
        } else {
            0
        };

        if args.len() >= 4 {
            if let Value::Int(icon) = &args[3] {
                buttons |= *icon as i32;
            }
        }

        let mut br = b.lock().unwrap();
        let code = br
            .msg_box(&prompt, title.as_deref(), buttons)
            .map_err(LispError::Cad)?;
        Ok(Value::Int(code as i64))
    };

    env.def_subr("MSGBOX", msgbox_fn);

    // ── 2. Enhanced (OC-msgbox prompt [title] [buttons-arg]) ──────────────────
    let b = bridge.clone();
    env.def_subr("OC-MSGBOX", move |args, _| {
        if args.is_empty() || args.len() > 3 {
            return Err(LispError::WrongArgCount {
                expected: "1 to 3 (prompt [title] [buttons-arg])",
                actual: args.len(),
            });
        }
        let prompt = match &args[0] {
            Value::Str(s) => s.clone(),
            other => other.to_string(),
        };
        let title = if args.len() >= 2 && !args[1].is_nil() {
            Some(match &args[1] {
                Value::Str(s) => s.clone(),
                other => other.to_string(),
            })
        } else {
            Some("OpenCAD Studio".to_string())
        };

        let mut buttons = 0;
        if args.len() >= 3 {
            match &args[2] {
                Value::Int(n) => buttons = *n as i32,
                Value::Sym(s) => {
                    let s_str = s.as_str();
                    if s_str.eq_ignore_ascii_case("OKCANCEL") {
                        buttons = 1;
                    } else if s_str.eq_ignore_ascii_case("ABORTRETRYIGNORE") {
                        buttons = 2;
                    } else if s_str.eq_ignore_ascii_case("YESNOCANCEL") {
                        buttons = 3;
                    } else if s_str.eq_ignore_ascii_case("YESNO") {
                        buttons = 4;
                    } else if s_str.eq_ignore_ascii_case("RETRYCANCEL") {
                        buttons = 5;
                    }
                }
                Value::Str(s) => {
                    if s.eq_ignore_ascii_case("OKCANCEL") {
                        buttons = 1;
                    } else if s.eq_ignore_ascii_case("ABORTRETRYIGNORE") {
                        buttons = 2;
                    } else if s.eq_ignore_ascii_case("YESNOCANCEL") {
                        buttons = 3;
                    } else if s.eq_ignore_ascii_case("YESNO") {
                        buttons = 4;
                    } else if s.eq_ignore_ascii_case("RETRYCANCEL") {
                        buttons = 5;
                    }
                }
                Value::Cons(_) => {
                    if let Some(b_val) = lookup_alist("buttons", &args[2]) {
                        if let Some(s) = extract_str(&b_val) {
                            if s.eq_ignore_ascii_case("OKCANCEL") {
                                buttons = 1;
                            } else if s.eq_ignore_ascii_case("ABORTRETRYIGNORE") {
                                buttons = 2;
                            } else if s.eq_ignore_ascii_case("YESNOCANCEL") {
                                buttons = 3;
                            } else if s.eq_ignore_ascii_case("YESNO") {
                                buttons = 4;
                            } else if s.eq_ignore_ascii_case("RETRYCANCEL") {
                                buttons = 5;
                            }
                        } else if let Value::Int(n) = b_val {
                            buttons = n as i32;
                        }
                    }
                }
                _ => {}
            }
        }

        let mut br = b.lock().unwrap();
        let code = br
            .msg_box(&prompt, title.as_deref(), buttons)
            .map_err(LispError::Cad)?;

        let sym = match code {
            1 => "OK",
            2 => "CANCEL",
            3 => "ABORT",
            4 => "RETRY",
            5 => "IGNORE",
            6 => "YES",
            7 => "NO",
            _ => return Ok(Value::Int(code as i64)),
        };
        Ok(Value::Sym(Symbol::new(sym)))
    });

    // ── 3. Dialog and Control Constructors ─────────────────────────────────────

    // (OC-row [options] ctrl1 ctrl2 ...)
    env.def_subr("OC-ROW", |args, _| {
        let mut align_h_val = Value::Nil;
        let mut align_v_val = Value::Nil;
        let mut controls_slice = args;

        if !args.is_empty() && matches!(args[0], Value::Cons(_)) && lookup_alist("type", &args[0]).is_none() {
            if let Some(h) = lookup_alist("align-h", &args[0]) {
                align_h_val = h;
            }
            if let Some(v) = lookup_alist("align-v", &args[0]) {
                align_v_val = v;
            }
            controls_slice = &args[1..];
        } else if args.len() > 1 && matches!(args.last().unwrap(), Value::Cons(_)) && lookup_alist("type", args.last().unwrap()).is_none() {
            let last_opt = args.last().unwrap();
            if let Some(h) = lookup_alist("align-h", last_opt) {
                align_h_val = h;
            }
            if let Some(v) = lookup_alist("align-v", last_opt) {
                align_v_val = v;
            }
            controls_slice = &args[..args.len() - 1];
        }

        let controls = Value::from_slice(controls_slice);
        let mut items = vec![
            pair("TYPE", Value::Str("ROW".into())),
            pair("CONTROLS", controls),
        ];
        if !align_h_val.is_nil() {
            items.push(pair("ALIGN-H", align_h_val));
        }
        if !align_v_val.is_nil() {
            items.push(pair("ALIGN-V", align_v_val));
        }
        Ok(Value::from_slice(&items))
    });

    // (OC-column [options] ctrl1 ctrl2 ...)
    env.def_subr("OC-COLUMN", |args, _| {
        let mut align_h_val = Value::Nil;
        let mut align_v_val = Value::Nil;
        let mut controls_slice = args;

        if !args.is_empty() && matches!(args[0], Value::Cons(_)) && lookup_alist("type", &args[0]).is_none() {
            if let Some(h) = lookup_alist("align-h", &args[0]) {
                align_h_val = h;
            }
            if let Some(v) = lookup_alist("align-v", &args[0]) {
                align_v_val = v;
            }
            controls_slice = &args[1..];
        } else if args.len() > 1 && matches!(args.last().unwrap(), Value::Cons(_)) && lookup_alist("type", args.last().unwrap()).is_none() {
            let last_opt = args.last().unwrap();
            if let Some(h) = lookup_alist("align-h", last_opt) {
                align_h_val = h;
            }
            if let Some(v) = lookup_alist("align-v", last_opt) {
                align_v_val = v;
            }
            controls_slice = &args[..args.len() - 1];
        }

        let controls = Value::from_slice(controls_slice);
        let mut items = vec![
            pair("TYPE", Value::Str("COLUMN".into())),
            pair("CONTROLS", controls),
        ];
        if !align_h_val.is_nil() {
            items.push(pair("ALIGN-H", align_h_val));
        }
        if !align_v_val.is_nil() {
            items.push(pair("ALIGN-V", align_v_val));
        }
        Ok(Value::from_slice(&items))
    });

    // (OC-text id label [default])
    env.def_subr("OC-TEXT", |args, _| {
        if args.len() < 2 || args.len() > 3 {
            return Err(LispError::WrongArgCount {
                expected: "2 or 3 (id label [default])",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol id", actual: args[0].to_string() })?;
        let label = extract_str(&args[1])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol label", actual: args[1].to_string() })?;
        let default = if args.len() >= 3 {
            extract_str(&args[2]).unwrap_or_else(|| args[2].to_string())
        } else {
            String::new()
        };

        Ok(Value::from_slice(&[
            pair("TYPE", Value::Str("TEXT".into())),
            pair("ID", Value::Str(id)),
            pair("LABEL", Value::Str(label)),
            pair("DEFAULT", Value::Str(default)),
        ]))
    });

    // (OC-number id label [default_or_opts] [opts])
    env.def_subr("OC-NUMBER", |args, _| {
        if args.len() < 2 || args.len() > 4 {
            return Err(LispError::WrongArgCount {
                expected: "2 to 4 (id label [default|options] [options])",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol id", actual: args[0].to_string() })?;
        let label = extract_str(&args[1])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol label", actual: args[1].to_string() })?;

        let mut default = 0.0;
        let mut min_val = Value::Nil;
        let mut max_val = Value::Nil;
        let mut step_val = Value::Nil;

        if args.len() >= 3 {
            if let Some(num) = extract_num(&args[2]) {
                default = num;
            } else if matches!(args[2], Value::Cons(_)) {
                if let Some(d) = lookup_alist("default", &args[2]).as_ref().and_then(extract_num) {
                    default = d;
                }
                if let Some(m) = lookup_alist("min", &args[2]).as_ref().and_then(extract_num) {
                    min_val = Value::Real(m);
                }
                if let Some(m) = lookup_alist("max", &args[2]).as_ref().and_then(extract_num) {
                    max_val = Value::Real(m);
                }
                if let Some(s) = lookup_alist("step", &args[2]).as_ref().and_then(extract_num) {
                    step_val = Value::Real(s);
                }
            }
        }

        if args.len() >= 4 && matches!(args[3], Value::Cons(_)) {
            if let Some(m) = lookup_alist("min", &args[3]).as_ref().and_then(extract_num) {
                min_val = Value::Real(m);
            }
            if let Some(m) = lookup_alist("max", &args[3]).as_ref().and_then(extract_num) {
                max_val = Value::Real(m);
            }
            if let Some(s) = lookup_alist("step", &args[3]).as_ref().and_then(extract_num) {
                step_val = Value::Real(s);
            }
        }

        let mut items = vec![
            pair("TYPE", Value::Str("NUMBER".into())),
            pair("ID", Value::Str(id)),
            pair("LABEL", Value::Str(label)),
            pair("DEFAULT", Value::Real(default)),
        ];
        if !min_val.is_nil() {
            items.push(pair("MIN", min_val));
        }
        if !max_val.is_nil() {
            items.push(pair("MAX", max_val));
        }
        if !step_val.is_nil() {
            items.push(pair("STEP", step_val));
        }

        Ok(Value::from_slice(&items))
    });

    // (OC-checkbox id label [default-bool] [opts])
    env.def_subr("OC-CHECKBOX", |args, _| {
        if args.len() < 2 || args.len() > 4 {
            return Err(LispError::WrongArgCount {
                expected: "2, 3, or 4 (id label [default] [opts])",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol id", actual: args[0].to_string() })?;
        let label = extract_str(&args[1])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol label", actual: args[1].to_string() })?;
        let mut default = Value::Nil;
        let mut opts = None;

        if args.len() >= 3 {
            if matches!(args[2], Value::Cons(_)) && lookup_alist("type", &args[2]).is_none() {
                opts = Some(&args[2]);
            } else if args[2].is_truthy() {
                default = Value::T;
            }
        }
        if args.len() >= 4 && matches!(args[3], Value::Cons(_)) {
            opts = Some(&args[3]);
        }

        let mut items = vec![
            pair("TYPE", Value::Str("CHECKBOX".into())),
            pair("ID", Value::Str(id)),
            pair("LABEL", Value::Str(label)),
            pair("DEFAULT", default),
        ];
        if let Some(opt_val) = opts {
            if let Some(h) = lookup_alist("align-h", opt_val) {
                items.push(pair("ALIGN-H", h));
            }
            if let Some(v) = lookup_alist("align-v", opt_val) {
                items.push(pair("ALIGN-V", v));
            }
        }

        Ok(Value::from_slice(&items))
    });

    // (OC-choice id label options-list [default_or_opts])
    env.def_subr("OC-CHOICE", |args, _| {
        if args.len() < 3 || args.len() > 4 {
            return Err(LispError::WrongArgCount {
                expected: "3 or 4 (id label options [default|options])",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol id", actual: args[0].to_string() })?;
        let label = extract_str(&args[1])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol label", actual: args[1].to_string() })?;
        let options = args[2].clone();

        let mut default_val = Value::Int(0);
        if args.len() >= 4 {
            if matches!(args[3], Value::Cons(_)) {
                if let Some(def) = lookup_alist("default", &args[3]) {
                    default_val = def;
                }
            } else {
                default_val = args[3].clone();
            }
        }

        Ok(Value::from_slice(&[
            pair("TYPE", Value::Str("CHOICE".into())),
            pair("ID", Value::Str(id)),
            pair("LABEL", Value::Str(label)),
            pair("OPTIONS", options),
            pair("DEFAULT", default_val),
        ]))
    });

    // (OC-color id label [default_rgb])
    env.def_subr("OC-COLOR", |args, _| {
        if args.len() < 2 || args.len() > 3 {
            return Err(LispError::WrongArgCount {
                expected: "2 or 3 (id label [default-rgb])",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol id", actual: args[0].to_string() })?;
        let label = extract_str(&args[1])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol label", actual: args[1].to_string() })?;
        let default_rgb = if args.len() >= 3 {
            args[2].clone()
        } else {
            Value::from_slice(&[Value::Int(0), Value::Int(0), Value::Int(0)])
        };

        Ok(Value::from_slice(&[
            pair("TYPE", Value::Str("COLOR".into())),
            pair("ID", Value::Str(id)),
            pair("LABEL", Value::Str(label)),
            pair("DEFAULT", default_rgb),
        ]))
    });

    // (OC-file id label [default_path] [options])
    env.def_subr("OC-FILE", |args, _| {
        if args.len() < 2 || args.len() > 4 {
            return Err(LispError::WrongArgCount {
                expected: "2 to 4 (id label [default-path] [options])",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol id", actual: args[0].to_string() })?;
        let label = extract_str(&args[1])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol label", actual: args[1].to_string() })?;

        let mut default_path = String::new();
        let mut filter_val = Value::Str("All Files".into());
        let mut ext_val = Value::Nil;
        let mut save_val = Value::Nil;

        if args.len() >= 3 {
            if let Some(s) = extract_str(&args[2]) {
                default_path = s;
            } else if matches!(args[2], Value::Cons(_)) {
                if let Some(f) = lookup_alist("filter", &args[2]) {
                    filter_val = f;
                }
                if let Some(e) = lookup_alist("extensions", &args[2]) {
                    ext_val = e;
                }
                if let Some(s) = lookup_alist("save", &args[2]) {
                    save_val = s;
                }
            }
        }

        if args.len() >= 4 && matches!(args[3], Value::Cons(_)) {
            if let Some(f) = lookup_alist("filter", &args[3]) {
                filter_val = f;
            }
            if let Some(e) = lookup_alist("extensions", &args[3]) {
                ext_val = e;
            }
            if let Some(s) = lookup_alist("save", &args[3]) {
                save_val = s;
            }
        }

        Ok(Value::from_slice(&[
            pair("TYPE", Value::Str("FILE".into())),
            pair("ID", Value::Str(id)),
            pair("LABEL", Value::Str(label)),
            pair("DEFAULT", Value::Str(default_path)),
            pair("FILTER", filter_val),
            pair("EXTENSIONS", ext_val),
            pair("SAVE", save_val),
        ]))
    });

    // (OC-table id label headers [rows] [options])
    env.def_subr("OC-TABLE", |args, _| {
        if args.len() < 3 || args.len() > 5 {
            return Err(LispError::WrongArgCount {
                expected: "3 to 5 (id label headers [rows] [options])",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol id", actual: args[0].to_string() })?;
        let label = extract_str(&args[1])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol label", actual: args[1].to_string() })?;
        let headers = args[2].clone();

        let mut rows = Value::Nil;
        let mut allow_add = Value::T;
        let mut allow_delete = Value::T;

        if args.len() >= 4 {
            if matches!(args[3], Value::Cons(_)) {
                // If it contains allow_add or allow_delete, it's options; otherwise it's rows
                if lookup_alist("allow_add", &args[3]).is_some() || lookup_alist("allow_delete", &args[3]).is_some() {
                    if let Some(a) = lookup_alist("allow_add", &args[3]) {
                        allow_add = if a.is_truthy() { Value::T } else { Value::Nil };
                    }
                    if let Some(d) = lookup_alist("allow_delete", &args[3]) {
                        allow_delete = if d.is_truthy() { Value::T } else { Value::Nil };
                    }
                } else {
                    rows = args[3].clone();
                }
            }
        }

        if args.len() >= 5 && matches!(args[4], Value::Cons(_)) {
            if let Some(a) = lookup_alist("allow_add", &args[4]) {
                allow_add = if a.is_truthy() { Value::T } else { Value::Nil };
            }
            if let Some(d) = lookup_alist("allow_delete", &args[4]) {
                allow_delete = if d.is_truthy() { Value::T } else { Value::Nil };
            }
        }

        Ok(Value::from_slice(&[
            pair("TYPE", Value::Str("TABLE".into())),
            pair("ID", Value::Str(id)),
            pair("LABEL", Value::Str(label)),
            pair("HEADERS", headers),
            pair("ROWS", rows),
            pair("ALLOW_ADD", allow_add),
            pair("ALLOW_DELETE", allow_delete),
        ]))
    });

    // (OC-fields [id] title [options] ctrl1 ctrl2 ...)
    env.def_subr("OC-FIELDS", |args, _| {
        if args.is_empty() {
            return Err(LispError::WrongArgCount {
                expected: "at least 1 (title [options] ctrl1 ...)",
                actual: args.len(),
            });
        }

        let mut idx = 0;
        let mut id = String::new();
        let mut title = String::new();

        // Check if first two args are id and title strings
        if args.len() >= 2 && extract_str(&args[0]).is_some() && extract_str(&args[1]).is_some() {
            id = extract_str(&args[0]).unwrap();
            title = extract_str(&args[1]).unwrap();
            idx = 2;
        } else if let Some(t) = extract_str(&args[0]) {
            title = t.clone();
            id = t.to_ascii_lowercase().replace(' ', "_");
            idx = 1;
        }

        let mut collapsed = Value::Nil;
        if idx < args.len() && matches!(args[idx], Value::Cons(_)) {
            if let Some(c) = lookup_alist("collapsed", &args[idx]) {
                collapsed = if c.is_truthy() { Value::T } else { Value::Nil };
                idx += 1;
            }
        }

        let controls = Value::from_slice(&args[idx..]);
        Ok(Value::from_slice(&[
            pair("TYPE", Value::Str("FIELDS".into())),
            pair("ID", Value::Str(id)),
            pair("TITLE", Value::Str(title)),
            pair("COLLAPSED", collapsed),
            pair("CONTROLS", controls),
        ]))
    });

    // (OC-button id label [action_or_opts] [opts])
    env.def_subr("OC-BUTTON", |args, _| {
        if args.len() < 2 || args.len() > 4 {
            return Err(LispError::WrongArgCount {
                expected: "2 to 4 (id label [action|options] [options])",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol id", actual: args[0].to_string() })?;
        let label = extract_str(&args[1])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol label", actual: args[1].to_string() })?;

        let mut action = Value::Nil;
        let mut align_h = Value::Nil;
        let mut width = Value::Nil;

        for arg in &args[2..] {
            if matches!(arg, Value::Cons(_)) {
                if let Some(h) = lookup_alist("align-h", arg) {
                    align_h = h;
                }
                if let Some(w) = lookup_alist("width", arg) {
                    width = w;
                }
                if let Some(act) = lookup_alist("action", arg) {
                    action = act;
                }
            } else if let Some(s) = extract_str(arg) {
                action = Value::Str(s);
            }
        }

        let mut items = vec![
            pair("TYPE", Value::Str("BUTTON".into())),
            pair("ID", Value::Str(id)),
            pair("LABEL", Value::Str(label)),
            pair("ACTION", action),
        ];
        if !align_h.is_nil() {
            items.push(pair("ALIGN-H", align_h));
        }
        if !width.is_nil() {
            items.push(pair("WIDTH", width));
        }

        Ok(Value::from_slice(&items))
    });

    // (OC-info [id] text [options])
    env.def_subr("OC-INFO", |args, _| {
        if args.is_empty() || args.len() > 3 {
            return Err(LispError::WrongArgCount {
                expected: "1 to 3 ([id] text [options])",
                actual: args.len(),
            });
        }
        let (id, text, opts_idx) = if args.len() == 1 {
            (None, extract_str(&args[0]).unwrap_or_else(|| args[0].to_string()), 1)
        } else if args.len() == 2 {
            if matches!(args[1], Value::Cons(_)) && lookup_alist("align-h", &args[1]).is_some() {
                (None, extract_str(&args[0]).unwrap_or_else(|| args[0].to_string()), 1)
            } else {
                (extract_str(&args[0]), extract_str(&args[1]).unwrap_or_else(|| args[1].to_string()), 2)
            }
        } else {
            (extract_str(&args[0]), extract_str(&args[1]).unwrap_or_else(|| args[1].to_string()), 2)
        };

        let mut align_h = Value::Nil;
        if opts_idx < args.len() && matches!(args[opts_idx], Value::Cons(_)) {
            if let Some(h) = lookup_alist("align-h", &args[opts_idx]) {
                align_h = h;
            }
        }

        let mut items = vec![
            pair("TYPE", Value::Str("INFO".into())),
            pair("TEXT", Value::Str(text)),
        ];
        if let Some(id_str) = id {
            items.push(pair("ID", Value::Str(id_str)));
        }
        if !align_h.is_nil() {
            items.push(pair("ALIGN-H", align_h));
        }

        Ok(Value::from_slice(&items))
    });

    // (OC-label [id] text [options]) or (OC-label id label text [options])
    env.def_subr("OC-LABEL", |args, _| {
        if args.is_empty() || args.len() > 4 {
            return Err(LispError::WrongArgCount {
                expected: "1 to 4 ([id] text [options] or id label text [options])",
                actual: args.len(),
            });
        }
        let (id, text, opts_idx) = if args.len() == 1 {
            (None, extract_str(&args[0]).unwrap_or_else(|| args[0].to_string()), 1)
        } else if args.len() == 2 {
            if matches!(args[1], Value::Cons(_)) && lookup_alist("align-h", &args[1]).is_some() {
                (None, extract_str(&args[0]).unwrap_or_else(|| args[0].to_string()), 1)
            } else {
                (extract_str(&args[0]), extract_str(&args[1]).unwrap_or_else(|| args[1].to_string()), 2)
            }
        } else if args.len() == 3 {
            if matches!(args[2], Value::Cons(_)) {
                (extract_str(&args[0]), extract_str(&args[1]).unwrap_or_else(|| args[1].to_string()), 2)
            } else {
                let label = extract_str(&args[1]).unwrap_or_default();
                let txt = extract_str(&args[2]).unwrap_or_else(|| args[2].to_string());
                let full = if label.is_empty() { txt } else { format!("{label}: {txt}") };
                (extract_str(&args[0]), full, 3)
            }
        } else {
            let label = extract_str(&args[1]).unwrap_or_default();
            let txt = extract_str(&args[2]).unwrap_or_else(|| args[2].to_string());
            let full = if label.is_empty() { txt } else { format!("{label}: {txt}") };
            (extract_str(&args[0]), full, 3)
        };

        let mut align_h = Value::Nil;
        if opts_idx < args.len() && matches!(args[opts_idx], Value::Cons(_)) {
            if let Some(h) = lookup_alist("align-h", &args[opts_idx]) {
                align_h = h;
            }
        }

        let mut items = vec![
            pair("TYPE", Value::Str("LABEL".into())),
            pair("TEXT", Value::Str(text)),
        ];
        if let Some(id_str) = id {
            items.push(pair("ID", Value::Str(id_str)));
        }
        if !align_h.is_nil() {
            items.push(pair("ALIGN-H", align_h));
        }

        Ok(Value::from_slice(&items))
    });

    // (OC-styled-text text [options])
    // options alist: '((style . "normal"|"muted"|"strong"|"heading"|"success"|"warning"|"danger") (align-h . "left"|"center"|"right"))
    env.def_subr("OC-STYLED-TEXT", |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (text [options])",
                actual: args.len(),
            });
        }
        let text = extract_str(&args[0]).unwrap_or_else(|| args[0].to_string());
        let mut style_val = Value::Str("normal".into());
        let mut align_h = Value::Nil;

        if args.len() == 2 && !args[1].is_nil() {
            if matches!(args[1], Value::Cons(_)) {
                if let Some(s) = lookup_alist("style", &args[1]) {
                    style_val = s;
                }
                if let Some(h) = lookup_alist("align-h", &args[1]) {
                    align_h = h;
                }
            } else {
                return Err(LispError::TypeError {
                    expected: "options association list '((style . ...) (align-h . ...))",
                    actual: args[1].to_string(),
                });
            }
        }

        let mut items = vec![
            pair("TYPE", Value::Str("STYLEDTEXT".into())),
            pair("TEXT", Value::Str(text)),
            pair("STYLE", style_val),
        ];
        if !align_h.is_nil() {
            items.push(pair("ALIGN-H", align_h));
        }
        Ok(Value::from_slice(&items))
    });

    // (OC-svg id options)
    // options alist:
    //   '((file . "diagram.svg") (height . 180.0))
    //   '((width . 200) (height . 120) (background . "#1e1e1e") (shapes . ((rect 10 10 180 100 ((stroke . "#ccc"))) ...)))
    //   '((svg . "<svg ...>") (height . 180.0))
    env.def_subr("OC-SVG", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (id options)",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0]).ok_or_else(|| LispError::TypeError {
            expected: "string or symbol id",
            actual: args[0].to_string(),
        })?;
        if !matches!(args[1], Value::Cons(_)) {
            return Err(LispError::TypeError {
                expected: "options association list",
                actual: args[1].to_string(),
            });
        }

        let compiled_svg = resolve_svg_source(&args[1])?;
        let display_height = lookup_alist("display-height", &args[1])
            .or_else(|| lookup_alist("height", &args[1]))
            .as_ref()
            .and_then(extract_num);

        let mut items = vec![
            pair("TYPE", Value::Str("SVG".into())),
            pair("ID", Value::Str(id)),
            pair("SVG", Value::Str(compiled_svg)),
        ];
        if let Some(h) = display_height {
            items.push(pair("HEIGHT", Value::Real(h)));
        }
        Ok(Value::from_slice(&items))
    });

    // (OC-folder id label [default-path | options])
    env.def_subr("OC-FOLDER", |args, _| {
        if args.len() < 2 || args.len() > 3 {
            return Err(LispError::WrongArgCount {
                expected: "2 or 3 (id label [default-path | options])",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0]).ok_or_else(|| LispError::TypeError {
            expected: "string or symbol id",
            actual: args[0].to_string(),
        })?;
        let label = extract_str(&args[1]).ok_or_else(|| LispError::TypeError {
            expected: "string or symbol label",
            actual: args[1].to_string(),
        })?;
        let default_path = if args.len() == 3 {
            if matches!(args[2], Value::Cons(_)) {
                lookup_alist("default", &args[2])
                    .and_then(|v| extract_str(&v))
                    .unwrap_or_default()
            } else {
                extract_str(&args[2]).unwrap_or_default()
            }
        } else {
            String::new()
        };

        Ok(Value::from_slice(&[
            pair("TYPE", Value::Str("FOLDER".into())),
            pair("ID", Value::Str(id)),
            pair("LABEL", Value::Str(label)),
            pair("DEFAULT", Value::Str(default_path)),
        ]))
    });

    // (OC-date id label [default-str] [options])
    // options alist: '((format . "YYYY-MM-DD") (default . "2026-12-01"))
    env.def_subr("OC-DATE", |args, _| {
        if args.len() < 2 || args.len() > 4 {
            return Err(LispError::WrongArgCount {
                expected: "2 to 4 (id label [default] [options])",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0]).ok_or_else(|| LispError::TypeError {
            expected: "string or symbol id",
            actual: args[0].to_string(),
        })?;
        let label = extract_str(&args[1]).ok_or_else(|| LispError::TypeError {
            expected: "string or symbol label",
            actual: args[1].to_string(),
        })?;

        let mut default_str = String::new();
        let mut format_str = String::new();

        if args.len() >= 3 {
            if matches!(args[2], Value::Cons(_)) {
                if let Some(d) = lookup_alist("default", &args[2]).and_then(|v| extract_str(&v)) {
                    default_str = d;
                }
                if let Some(f) = lookup_alist("format", &args[2]).and_then(|v| extract_str(&v)) {
                    format_str = f;
                }
            } else if let Some(s) = extract_str(&args[2]) {
                default_str = s;
            }
        }
        if args.len() == 4 && !args[3].is_nil() {
            if matches!(args[3], Value::Cons(_)) {
                if let Some(f) = lookup_alist("format", &args[3]).and_then(|v| extract_str(&v)) {
                    format_str = f;
                }
            } else {
                return Err(LispError::TypeError {
                    expected: "options association list '((format . \"YYYY-MM-DD\"))",
                    actual: args[3].to_string(),
                });
            }
        }

        Ok(Value::from_slice(&[
            pair("TYPE", Value::Str("DATE".into())),
            pair("ID", Value::Str(id)),
            pair("LABEL", Value::Str(label)),
            pair("DEFAULT", Value::Str(default_str)),
            pair("FORMAT", Value::Str(format_str)),
        ]))
    });

    // (OC-slider id label [options])
    // options alist: '((default . 50.0) (min . 0.0) (max . 100.0) (step . 1.0))
    env.def_subr("OC-SLIDER", |args, _| {
        if args.len() < 2 || args.len() > 3 {
            return Err(LispError::WrongArgCount {
                expected: "2 or 3 (id label [options])",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0]).ok_or_else(|| LispError::TypeError {
            expected: "string or symbol id",
            actual: args[0].to_string(),
        })?;
        let label = extract_str(&args[1]).ok_or_else(|| LispError::TypeError {
            expected: "string or symbol label",
            actual: args[1].to_string(),
        })?;

        let mut min = 0.0;
        let mut max = 100.0;
        let mut default = None;
        let mut step = Value::Nil;

        if args.len() == 3 && !args[2].is_nil() {
            if matches!(args[2], Value::Cons(_)) {
                if let Some(m) = lookup_alist("min", &args[2]).as_ref().and_then(extract_num) {
                    min = m;
                }
                if let Some(m) = lookup_alist("max", &args[2]).as_ref().and_then(extract_num) {
                    max = m;
                }
                if let Some(d) = lookup_alist("default", &args[2])
                    .or_else(|| lookup_alist("value", &args[2]))
                    .as_ref()
                    .and_then(extract_num)
                {
                    default = Some(d);
                }
                if let Some(s) = lookup_alist("step", &args[2]).as_ref().and_then(extract_num) {
                    step = Value::Real(s);
                }
            } else {
                return Err(LispError::TypeError {
                    expected: "options association list '((default . ...) (min . ...) (max . ...) (step . ...))",
                    actual: args[2].to_string(),
                });
            }
        }

        let mut items = vec![
            pair("TYPE", Value::Str("SLIDER".into())),
            pair("ID", Value::Str(id)),
            pair("LABEL", Value::Str(label)),
            pair("DEFAULT", Value::Real(default.unwrap_or(min))),
            pair("MIN", Value::Real(min)),
            pair("MAX", Value::Real(max)),
        ];
        if !step.is_nil() {
            items.push(pair("STEP", step));
        }
        Ok(Value::from_slice(&items))
    });

    // (OC-radio id label options-list [options])
    // options alist: '((default . 0|"Steel") (orientation . "vertical"|"horizontal"))
    env.def_subr("OC-RADIO", |args, _| {
        if args.len() < 3 || args.len() > 4 {
            return Err(LispError::WrongArgCount {
                expected: "3 or 4 (id label options-list [options])",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0]).ok_or_else(|| LispError::TypeError {
            expected: "string or symbol id",
            actual: args[0].to_string(),
        })?;
        let label = extract_str(&args[1]).ok_or_else(|| LispError::TypeError {
            expected: "string or symbol label",
            actual: args[1].to_string(),
        })?;
        let options = args[2].clone();

        let mut default_val = Value::Int(0);
        let mut horizontal = Value::Nil;

        if args.len() == 4 && !args[3].is_nil() {
            if matches!(args[3], Value::Cons(_)) {
                if let Some(d) = lookup_alist("default", &args[3])
                    .or_else(|| lookup_alist("selected", &args[3]))
                {
                    default_val = d;
                }
                if let Some(h) = lookup_alist("horizontal", &args[3]) {
                    if extract_bool(&h) {
                        horizontal = Value::T;
                    }
                } else if let Some(o) =
                    lookup_alist("orientation", &args[3]).and_then(|v| extract_str(&v))
                {
                    if o.eq_ignore_ascii_case("horizontal") || o.eq_ignore_ascii_case("row") {
                        horizontal = Value::T;
                    }
                }
            } else {
                return Err(LispError::TypeError {
                    expected: "options association list '((default . ...) (orientation . \"vertical\"|\"horizontal\"))",
                    actual: args[3].to_string(),
                });
            }
        }

        Ok(Value::from_slice(&[
            pair("TYPE", Value::Str("RADIO".into())),
            pair("ID", Value::Str(id)),
            pair("LABEL", Value::Str(label)),
            pair("OPTIONS", options),
            pair("DEFAULT", default_val),
            pair("HORIZONTAL", horizontal),
        ]))
    });

    // (OC-listbox id label options-list [options])
    // options alist: '((selected . 0|(0 2)) (multi-select . T|nil) (height . 140.0))
    env.def_subr("OC-LISTBOX", |args, _| {
        if args.len() < 3 || args.len() > 4 {
            return Err(LispError::WrongArgCount {
                expected: "3 or 4 (id label options-list [options])",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0]).ok_or_else(|| LispError::TypeError {
            expected: "string or symbol id",
            actual: args[0].to_string(),
        })?;
        let label = extract_str(&args[1]).ok_or_else(|| LispError::TypeError {
            expected: "string or symbol label",
            actual: args[1].to_string(),
        })?;
        let options = args[2].clone();

        let mut selected = Value::Nil;
        let mut multi_select = Value::Nil;
        let mut height = Value::Nil;

        if args.len() == 4 && !args[3].is_nil() {
            if matches!(args[3], Value::Cons(_)) {
                if let Some(sel) = lookup_alist("selected", &args[3])
                    .or_else(|| lookup_alist("default", &args[3]))
                {
                    selected = sel;
                }
                if let Some(ms) = lookup_alist("multi-select", &args[3])
                    .or_else(|| lookup_alist("multi_select", &args[3]))
                {
                    if extract_bool(&ms) {
                        multi_select = Value::T;
                    }
                }
                if let Some(h) = lookup_alist("height", &args[3]).as_ref().and_then(extract_num) {
                    height = Value::Real(h);
                }
            } else {
                return Err(LispError::TypeError {
                    expected: "options association list '((selected . ...) (multi-select . T|nil) (height . ...))",
                    actual: args[3].to_string(),
                });
            }
        }

        let mut items = vec![
            pair("TYPE", Value::Str("LISTBOX".into())),
            pair("ID", Value::Str(id)),
            pair("LABEL", Value::Str(label)),
            pair("OPTIONS", options),
            pair("SELECTED", selected),
            pair("MULTI-SELECT", multi_select),
        ];
        if !height.is_nil() {
            items.push(pair("HEIGHT", height));
        }
        Ok(Value::from_slice(&items))
    });

    // (OC-password id label [default-or-options])
    env.def_subr("OC-PASSWORD", |args, _| {
        if args.len() < 2 || args.len() > 3 {
            return Err(LispError::WrongArgCount {
                expected: "2 or 3 (id label [default | options])",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0]).ok_or_else(|| LispError::TypeError {
            expected: "string or symbol id",
            actual: args[0].to_string(),
        })?;
        let label = extract_str(&args[1]).ok_or_else(|| LispError::TypeError {
            expected: "string or symbol label",
            actual: args[1].to_string(),
        })?;
        let default = if args.len() == 3 {
            if matches!(args[2], Value::Cons(_)) {
                lookup_alist("default", &args[2])
                    .and_then(|v| extract_str(&v))
                    .unwrap_or_default()
            } else {
                extract_str(&args[2]).unwrap_or_default()
            }
        } else {
            String::new()
        };

        Ok(Value::from_slice(&[
            pair("TYPE", Value::Str("PASSWORD".into())),
            pair("ID", Value::Str(id)),
            pair("LABEL", Value::Str(label)),
            pair("DEFAULT", Value::Str(default)),
        ]))
    });

    // (OC-svg-button id options)
    // options alist: '((file . "...") | (shapes . (...)) (label . "...") (height . 32.0) (action . "..."))
    env.def_subr("OC-SVG-BUTTON", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (id options)",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0]).ok_or_else(|| LispError::TypeError {
            expected: "string or symbol id",
            actual: args[0].to_string(),
        })?;
        if !matches!(args[1], Value::Cons(_)) {
            return Err(LispError::TypeError {
                expected: "options association list",
                actual: args[1].to_string(),
            });
        }
        let compiled_svg = resolve_svg_source(&args[1])?;
        let label = lookup_alist("label", &args[1]).and_then(|v| extract_str(&v));
        let display_height = lookup_alist("display-height", &args[1])
            .or_else(|| lookup_alist("height", &args[1]))
            .as_ref()
            .and_then(extract_num);
        let action = lookup_alist("action", &args[1]).and_then(|v| extract_str(&v));

        let mut items = vec![
            pair("TYPE", Value::Str("IMAGEBUTTON".into())),
            pair("ID", Value::Str(id)),
            pair("SVG", Value::Str(compiled_svg)),
        ];
        if let Some(lbl) = label {
            items.push(pair("LABEL", Value::Str(lbl)));
        }
        if let Some(h) = display_height {
            items.push(pair("HEIGHT", Value::Real(h)));
        }
        if let Some(act) = action {
            items.push(pair("ACTION", Value::Str(act)));
        }
        Ok(Value::from_slice(&items))
    });

    // (OC-dialog title [options] row1 row2 ...)
    env.def_subr("OC-DIALOG", |args, _| {
        if args.is_empty() {
            return Err(LispError::WrongArgCount {
                expected: "at least 1 (title [options] row1 ...)",
                actual: args.len(),
            });
        }
        let title = extract_str(&args[0])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol title", actual: args[0].to_string() })?;

        let mut idx = 1;
        let mut width = Value::Nil;
        let mut submit = Value::Str("OK".into());
        let mut cancel = Value::Str("Cancel".into());
        let mut validate = Value::Nil;

        if idx < args.len() && matches!(args[idx], Value::Cons(_)) {
            // Check if it's an options alist rather than a control/row
            let has_type = lookup_alist("type", &args[idx]).is_some();
            if !has_type {
                if let Some(w) = lookup_alist("width", &args[idx]).as_ref().and_then(extract_num) {
                    width = Value::Real(w);
                }
                if let Some(s) = lookup_alist("submit", &args[idx]).as_ref().and_then(extract_str) {
                    submit = Value::Str(s);
                }
                if let Some(c) = lookup_alist("cancel", &args[idx]).as_ref().and_then(extract_str) {
                    cancel = Value::Str(c);
                }
                if let Some(v) = lookup_alist("validate", &args[idx])
                    .or_else(|| lookup_alist("validate-on-submit", &args[idx]))
                {
                    if extract_bool(&v) {
                        validate = Value::T;
                    }
                }
                idx += 1;
            }
        }

        let rows = Value::from_slice(&args[idx..]);
        Ok(Value::from_slice(&[
            pair("TYPE", Value::Str("DIALOG".into())),
            pair("TITLE", Value::Str(title)),
            pair("WIDTH", width),
            pair("SUBMIT", submit),
            pair("CANCEL", cancel),
            pair("VALIDATE", validate),
            pair("ROWS", rows),
        ]))
    });

    // ── 4. Dialog Display: (OC-dialog-show dlg [action_callback]) ─────────────
    let b = bridge.clone();
    env.def_subr("OC-DIALOG-SHOW", move |args, env_rc| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (dialog-def [action_callback])",
                actual: args.len(),
            });
        }

        let def = lisp_to_dialog_def(&args[0])?;
        let json_str = serde_json::to_string(&def)
            .map_err(|e| LispError::Eval(format!("Failed to serialize dialog: {e}")))?;

        let callback_opt = if args.len() == 2 {
            Some(args[1].clone())
        } else {
            None
        };

        let mut br = b.lock().unwrap();

        let resp_json = if let Some(cb_val) = callback_opt {
            let mut cb = |evt_json: &str| -> Result<String, String> {
                let evt: crate::ui_types::DialogEvent = serde_json::from_str(evt_json)
                    .map_err(|e| format!("Failed to deserialize dialog event: {e}"))?;

                let id_val = Value::Str(evt.control_id.clone());
                let action_val = Value::Str(evt.action.clone());
                let current_alist = dialog_map_to_lisp_alist(evt.current_values);

                let eval_res = match &cb_val {
                    Value::Sym(sym) => {
                        let f = env_rc.borrow().get(sym)
                            .ok_or_else(|| format!("Unknown callback function: {sym}"))?;
                        lisp_core::eval::apply(&f, &[id_val, action_val, current_alist], env_rc)
                    }
                    _ => lisp_core::eval::apply(&cb_val, &[id_val, action_val, current_alist], env_rc),
                }.map_err(|e| format!("Dialog action callback error: {e}"))?;

                let action_response = lisp_to_action_response(&eval_res)?;
                serde_json::to_string(&action_response)
                    .map_err(|e| format!("Failed to serialize action response: {e}"))
            };

            br.show_dialog_interactive(&json_str, &mut cb).map_err(LispError::Cad)?
        } else {
            br.show_dialog(&json_str).map_err(LispError::Cad)?
        };

        let response: DialogResponse = serde_json::from_str(&resp_json)
            .map_err(|e| LispError::Eval(format!("Failed to parse dialog response: {e}")))?;

        match response {
            DialogResponse::Cancelled => Ok(Value::Nil),
            DialogResponse::Submitted(values) => Ok(dialog_map_to_lisp_alist(values)),
        }
    });

    // ── 5. Association-List Query Helpers ─────────────────────────────────────

    // (OC-get key alist)
    env.def_subr("OC-GET", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (key alist)",
                actual: args.len(),
            });
        }
        let key_str = match &args[0] {
            Value::Str(s) => s.clone(),
            Value::Sym(s) => s.as_str().to_string(),
            other => other.to_string(),
        };

        Ok(lookup_alist(&key_str, &args[1]).unwrap_or(Value::Nil))
    });

    // (OC-get-int key alist)
    env.def_subr("OC-GET-INT", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (key alist)",
                actual: args.len(),
            });
        }
        let key_str = extract_str(&args[0]).unwrap_or_else(|| args[0].to_string());
        if let Some(val) = lookup_alist(&key_str, &args[1]) {
            match val {
                Value::Int(i) => Ok(Value::Int(i)),
                Value::Real(r) => Ok(Value::Int(r as i64)),
                Value::Str(ref s) => {
                    if let Ok(i) = s.trim().parse::<i64>() {
                        Ok(Value::Int(i))
                    } else if let Ok(f) = s.trim().parse::<f64>() {
                        Ok(Value::Int(f as i64))
                    } else {
                        Ok(Value::Nil)
                    }
                }
                _ => Ok(Value::Nil),
            }
        } else {
            Ok(Value::Nil)
        }
    });

    // (OC-get-real key alist)
    env.def_subr("OC-GET-REAL", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (key alist)",
                actual: args.len(),
            });
        }
        let key_str = extract_str(&args[0]).unwrap_or_else(|| args[0].to_string());
        if let Some(val) = lookup_alist(&key_str, &args[1]) {
            match val {
                Value::Real(r) => Ok(Value::Real(r)),
                Value::Int(i) => Ok(Value::Real(i as f64)),
                Value::Str(ref s) => {
                    if let Ok(f) = s.trim().parse::<f64>() {
                        Ok(Value::Real(f))
                    } else {
                        Ok(Value::Nil)
                    }
                }
                _ => Ok(Value::Nil),
            }
        } else {
            Ok(Value::Nil)
        }
    });

    // (OC-get-str key alist)
    env.def_subr("OC-GET-STR", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (key alist)",
                actual: args.len(),
            });
        }
        let key_str = extract_str(&args[0]).unwrap_or_else(|| args[0].to_string());
        if let Some(val) = lookup_alist(&key_str, &args[1]) {
            match val {
                Value::Str(s) => Ok(Value::Str(s)),
                Value::Sym(s) => Ok(Value::Str(s.as_str().to_string())),
                Value::Int(i) => Ok(Value::Str(i.to_string())),
                Value::Real(r) => Ok(Value::Str(format!("{:.4}", r))),
                Value::Nil => Ok(Value::Str(String::new())),
                other => Ok(Value::Str(other.to_string())),
            }
        } else {
            Ok(Value::Str(String::new()))
        }
    });

    // (OC-get-bool key alist)
    env.def_subr("OC-GET-BOOL", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (key alist)",
                actual: args.len(),
            });
        }
        let key_str = extract_str(&args[0]).unwrap_or_else(|| args[0].to_string());
        if let Some(val) = lookup_alist(&key_str, &args[1]) {
            match val {
                Value::Nil => Ok(Value::Nil),
                Value::T => Ok(Value::T),
                Value::Int(i) => Ok(if i != 0 { Value::T } else { Value::Nil }),
                Value::Str(ref s) => {
                    if s == "0"
                        || s.eq_ignore_ascii_case("false")
                        || s.eq_ignore_ascii_case("nil")
                        || s.is_empty()
                    {
                        Ok(Value::Nil)
                    } else {
                        Ok(Value::T)
                    }
                }
                _ => Ok(Value::T),
            }
        } else {
            Ok(Value::Nil)
        }
    });

    // ── 6. Dockable Side Panels: (OC-panel-*) ─────────────────────────────────

    // (OC-panel-register id title [options] ctrl1 ctrl2 ...)
    let b = bridge.clone();
    env.def_subr("OC-PANEL-REGISTER", move |args, _| {
        if args.len() < 2 {
            return Err(LispError::WrongArgCount {
                expected: "at least 2 (id title [options] ctrl1 ...)",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol id", actual: args[0].to_string() })?;
        let title = extract_str(&args[1])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol title", actual: args[1].to_string() })?;

        let mut def = PanelDef::new(id, title);
        let mut idx = 2;

        if idx < args.len() && matches!(args[idx], Value::Cons(_)) {
            // Check if options alist rather than control
            let has_type = lookup_alist("type", &args[idx]).is_some();
            if !has_type {
                if let Some(w) = lookup_alist("width", &args[idx]).as_ref().and_then(extract_num) {
                    def.width = Some(w as f32);
                }
                if let Some(cmd) = lookup_alist("command", &args[idx]).as_ref().and_then(extract_str) {
                    def.command = Some(cmd);
                }
                if let Some(style) = lookup_alist("style", &args[idx]).as_ref().and_then(extract_str) {
                    let normalized = match style.trim().to_ascii_lowercase().as_str() {
                        "palette" => "palette".to_string(),
                        _ => "form".to_string(),
                    };
                    def.style = Some(normalized);
                }
                idx += 1;
            }
        }

        for ctrl_val in &args[idx..] {
            def.controls.push(lisp_to_control(ctrl_val)?);
        }

        let json_str = serde_json::to_string(&def)
            .map_err(|e| LispError::Eval(format!("Failed to serialize panel: {e}")))?;

        let mut br = b.lock().unwrap();
        let ok = br.register_panel(&json_str).map_err(LispError::Cad)?;
        Ok(if ok { Value::T } else { Value::Nil })
    });

    // (OC-panel-update id alist)
    let b = bridge.clone();
    env.def_subr("OC-PANEL-UPDATE", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (id alist)",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol id", actual: args[0].to_string() })?;

        let pairs = args[1].to_vec().ok_or_else(|| {
            LispError::TypeError { expected: "association list", actual: args[1].to_string() }
        })?;

        let mut map: HashMap<String, DialogValue> = HashMap::new();
        for item in pairs {
            if let Value::Cons(p_rc) = item {
                let p = p_rc.borrow();
                if let Some(k) = extract_str(&p.car) {
                    insert_lisp_control_updates(&k, &p.cdr, &mut map);
                }
            }
        }

        let json_str = serde_json::to_string(&map)
            .map_err(|e| LispError::Eval(format!("Failed to serialize panel values: {e}")))?;

        let mut br = b.lock().unwrap();
        let ok = br.update_panel(&id, &json_str).map_err(LispError::Cad)?;
        Ok(if ok { Value::T } else { Value::Nil })
    });

    // (OC-panel-toggle id [show])
    let b = bridge.clone();
    env.def_subr("OC-PANEL-TOGGLE", move |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (id [show])",
                actual: args.len(),
            });
        }
        let id = extract_str(&args[0])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol id", actual: args[0].to_string() })?;

        let show = if args.len() >= 2 {
            Some(args[1].is_truthy())
        } else {
            None
        };

        let mut br = b.lock().unwrap();
        let ok = br.toggle_panel(&id, show).map_err(LispError::Cad)?;
        Ok(if ok { Value::T } else { Value::Nil })
    });

    // (OC-panel-get panel-id control-id)
    let b = bridge.clone();
    env.def_subr("OC-PANEL-GET", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (panel-id control-id)",
                actual: args.len(),
            });
        }
        let panel_id = extract_str(&args[0])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol panel-id", actual: args[0].to_string() })?;
        let control_id = extract_str(&args[1])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol control-id", actual: args[1].to_string() })?;

        let br = b.lock().unwrap();
        if let Some(val_json) = br.get_panel_value(&panel_id, &control_id) {
            if let Ok(dv) = serde_json::from_str::<DialogValue>(&val_json) {
                return Ok(dialog_value_to_lisp(dv));
            }
        }
        Ok(Value::Nil)
    });

    // (OC-panel-get-bool panel-id control-id)
    let b = bridge.clone();
    env.def_subr("OC-PANEL-GET-BOOL", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (panel-id control-id)",
                actual: args.len(),
            });
        }
        let panel_id = extract_str(&args[0])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol panel-id", actual: args[0].to_string() })?;
        let control_id = extract_str(&args[1])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol control-id", actual: args[1].to_string() })?;

        let br = b.lock().unwrap();
        if let Some(val_json) = br.get_panel_value(&panel_id, &control_id) {
            if let Ok(dv) = serde_json::from_str::<DialogValue>(&val_json) {
                return match dv {
                    DialogValue::Bool(b) => Ok(if b { Value::T } else { Value::Nil }),
                    _ => Ok(Value::Nil),
                };
            }
        }
        Ok(Value::Nil)
    });

    // (OC-panel-get-str panel-id control-id)
    let b = bridge.clone();
    env.def_subr("OC-PANEL-GET-STR", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (panel-id control-id)",
                actual: args.len(),
            });
        }
        let panel_id = extract_str(&args[0])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol panel-id", actual: args[0].to_string() })?;
        let control_id = extract_str(&args[1])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol control-id", actual: args[1].to_string() })?;

        let br = b.lock().unwrap();
        if let Some(val_json) = br.get_panel_value(&panel_id, &control_id) {
            if let Ok(dv) = serde_json::from_str::<DialogValue>(&val_json) {
                return match dv {
                    DialogValue::Text(s) => Ok(Value::Str(s)),
                    DialogValue::Choice { text, .. } => Ok(Value::Str(text)),
                    DialogValue::FilePath(s) => Ok(Value::Str(s)),
                    _ => Ok(Value::Str(String::new())),
                };
            }
        }
        Ok(Value::Str(String::new()))
    });

    // (OC-panel-get-real panel-id control-id) / (OC-panel-get-num panel-id control-id)
    let b = bridge.clone();
    let num_fn = move |args: &[Value], _env: &mut _| -> Result<Value, LispError> {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (panel-id control-id)",
                actual: args.len(),
            });
        }
        let panel_id = extract_str(&args[0])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol panel-id", actual: args[0].to_string() })?;
        let control_id = extract_str(&args[1])
            .ok_or_else(|| LispError::TypeError { expected: "string or symbol control-id", actual: args[1].to_string() })?;

        let br = b.lock().unwrap();
        if let Some(val_json) = br.get_panel_value(&panel_id, &control_id) {
            if let Ok(dv) = serde_json::from_str::<DialogValue>(&val_json) {
                return match dv {
                    DialogValue::Number(n) => Ok(Value::Real(n)),
                    DialogValue::Text(s) => s.trim().parse::<f64>().map(Value::Real).or(Ok(Value::Real(0.0))),
                    _ => Ok(Value::Real(0.0)),
                };
            }
        }
        Ok(Value::Real(0.0))
    };
    env.def_subr("OC-PANEL-GET-REAL", num_fn.clone());
    env.def_subr("OC-PANEL-GET-NUM", num_fn);

    // ── 7. One-Time DCL Translator: (OC-dcl->lisp dcl-path [options]) ────────
    // options alist: '((mode . "dialog"|"panel") (dialog . "name") (out . "out.lsp") (lsp . "companion.lsp") (style . "form"|"palette"))
    env.def_subr("OC-DCL->LISP", |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (dcl-path [options])",
                actual: args.len(),
            });
        }
        let dcl_path_str = extract_str(&args[0]).ok_or_else(|| LispError::TypeError {
            expected: "string DCL file path",
            actual: args[0].to_string(),
        })?;

        let mut opts = crate::dcl::TranslateOptions::default();
        let mut out_path: Option<String> = None;

        if args.len() == 2 && !args[1].is_nil() {
            if matches!(args[1], Value::Cons(_)) {
                if let Some(m) = lookup_alist("mode", &args[1]).and_then(|v| extract_str(&v)) {
                    if m.eq_ignore_ascii_case("panel") {
                        opts.target = crate::dcl::TranslateTarget::Panel;
                    }
                }
                if let Some(d) = lookup_alist("dialog", &args[1]).and_then(|v| extract_str(&v)) {
                    opts.dialog_name = Some(d);
                }
                if let Some(o) = lookup_alist("out", &args[1]).and_then(|v| extract_str(&v)) {
                    out_path = Some(o);
                }
                if let Some(lsp_p) = lookup_alist("lsp", &args[1]).and_then(|v| extract_str(&v)) {
                    let src = std::fs::read_to_string(&lsp_p).map_err(|e| {
                        LispError::Eval(format!("oc-dcl->lisp failed to read companion LSP '{lsp_p}': {e}"))
                    })?;
                    opts.companion_lsp = Some(src);
                }
                if let Some(st) = lookup_alist("style", &args[1]).and_then(|v| extract_str(&v)) {
                    if st.eq_ignore_ascii_case("palette") {
                        opts.emit_panel_style = "palette";
                    }
                }
            } else if let Some(m) = extract_str(&args[1]) {
                if m.eq_ignore_ascii_case("panel") {
                    opts.target = crate::dcl::TranslateTarget::Panel;
                }
            }
        }

        let res = crate::dcl::translate_dcl_file(std::path::Path::new(&dcl_path_str), &opts)
            .map_err(LispError::Eval)?;

        if let Some(ref dest) = out_path {
            std::fs::write(dest, &res.lisp_code).map_err(|e| {
                LispError::Eval(format!("oc-dcl->lisp failed to write '{dest}': {e}"))
            })?;
        }

        Ok(Value::Str(res.lisp_code))
    });
}

