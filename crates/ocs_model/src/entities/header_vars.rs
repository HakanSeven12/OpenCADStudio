//! The system variables kept in a field of the drawing header, as one
//! table: name, kind and field. SETVAR reads and writes them through it.

use super::entry::{parse_entry, EntryKind, LENGTH};
use super::prompt_values;
use document::document::HeaderVariables as Header;

/// How a header variable's value is written and read back.
pub enum HeaderValue {
    /// A real number; `positive` refuses zero and negative values. A
    /// `length` takes unit names (`2m`) and is in the drawing's unit; any
    /// value takes arithmetic.
    Real {
        get: fn(&Header) -> f64,
        set: fn(&mut Header, f64),
        positive: bool,
        length: bool,
    },
    /// A 16-bit integer, kept within `limit`.
    Int {
        get: fn(&Header) -> i16,
        set: fn(&mut Header, i16),
        limit: IntLimit,
    },
    /// An on/off switch, written as 0/1, ON/OFF or TRUE/FALSE.
    Bool {
        get: fn(&Header) -> bool,
        set: fn(&mut Header, bool),
    },
}

/// The range an integer header variable keeps to.
pub enum IntLimit {
    /// Any 16-bit value.
    None,
    /// A value outside `min..=max` is brought to the nearer end.
    Clamp(i16, i16),
    /// A value outside `min..=max` is refused.
    Range(i16, i16),
}

/// A system variable kept in the drawing header.
pub struct HeaderVar {
    pub name: &'static str,
    pub value: HeaderValue,
}

/// The header variables SETVAR reads and writes by name.
pub const HEADER_VARS: &[HeaderVar] = &[
    // The standalone LTSCALE and CELTSCALE commands
    // require a positive value; reaching the same
    // variable through SETVAR used to accept zero or a
    // negative one, which degenerates every dash
    // pattern in the drawing.
    HeaderVar {
        name: "LTSCALE",
        value: HeaderValue::Real {
            get: |h| h.linetype_scale,
            set: |h, x| h.linetype_scale = x,
            positive: true,
            length: false,
        },
    },
    HeaderVar {
        name: "CELTSCALE",
        value: HeaderValue::Real {
            get: |h| h.current_entity_linetype_scale,
            set: |h, x| h.current_entity_linetype_scale = x,
            positive: true,
            length: false,
        },
    },
    HeaderVar {
        name: "PDSIZE",
        value: HeaderValue::Real {
            get: |h| h.point_display_size,
            set: |h, x| h.point_display_size = x,
            positive: false,
            length: true,
        },
    },
    HeaderVar {
        name: "TEXTSIZE",
        value: HeaderValue::Real {
            get: |h| h.text_height,
            set: |h, x| h.text_height = x,
            positive: false,
            length: true,
        },
    },
    HeaderVar {
        name: "PDMODE",
        value: HeaderValue::Int {
            get: |h| h.point_display_mode,
            set: |h, x| h.point_display_mode = x,
            limit: IntLimit::None,
        },
    },
    HeaderVar {
        name: "ORTHOMODE",
        value: HeaderValue::Bool {
            get: |h| h.ortho_mode,
            set: |h, x| h.ortho_mode = x,
        },
    },
    HeaderVar {
        name: "FILLMODE",
        value: HeaderValue::Bool {
            get: |h| h.fill_mode,
            set: |h, x| h.fill_mode = x,
        },
    },
    HeaderVar {
        name: "MIRRTEXT",
        value: HeaderValue::Bool {
            get: |h| h.mirror_text,
            set: |h, x| h.mirror_text = x,
        },
    },
    HeaderVar {
        name: "ANGDIR",
        value: HeaderValue::Int {
            get: |h| h.angle_direction,
            set: |h, x| h.angle_direction = x,
            limit: IntLimit::Range(0, 1),
        },
    },
    HeaderVar {
        name: "REGENMODE",
        value: HeaderValue::Bool {
            get: |h| h.regen_mode,
            set: |h, x| h.regen_mode = x,
        },
    },
    HeaderVar {
        name: "BLIPMODE",
        value: HeaderValue::Bool {
            get: |h| h.blip_mode,
            set: |h, x| h.blip_mode = x,
        },
    },
    HeaderVar {
        name: "CAMERADISPLAY",
        value: HeaderValue::Bool {
            get: |h| h.camera_display,
            set: |h, x| h.camera_display = x,
        },
    },
    HeaderVar {
        name: "PLINEGEN",
        value: HeaderValue::Bool {
            get: |h| h.polyline_linetype_generation,
            set: |h, x| h.polyline_linetype_generation = x,
        },
    },
    HeaderVar {
        name: "PSLTSCALE",
        value: HeaderValue::Bool {
            get: |h| h.paper_space_linetype_scaling,
            set: |h, x| h.paper_space_linetype_scaling = x,
        },
    },
    HeaderVar {
        name: "DISPSILH",
        value: HeaderValue::Bool {
            get: |h| h.display_silhouette,
            set: |h, x| h.display_silhouette = x,
        },
    },
    HeaderVar {
        name: "WORLDVIEW",
        value: HeaderValue::Bool {
            get: |h| h.world_view,
            set: |h, x| h.world_view = x,
        },
    },
    HeaderVar {
        name: "LIMCHECK",
        value: HeaderValue::Bool {
            get: |h| h.limit_check,
            set: |h, x| h.limit_check = x,
        },
    },
    HeaderVar {
        name: "DRAGMODE",
        value: HeaderValue::Int {
            get: |h| h.drag_mode,
            set: |h, x| h.drag_mode = x,
            limit: IntLimit::Range(0, 2),
        },
    },
    HeaderVar {
        name: "LUNITS",
        value: HeaderValue::Int {
            get: |h| h.linear_unit_format,
            set: |h, x| h.linear_unit_format = x,
            limit: IntLimit::Range(1, 5),
        },
    },
    HeaderVar {
        name: "AUNITS",
        value: HeaderValue::Int {
            get: |h| h.angular_unit_format,
            set: |h, x| h.angular_unit_format = x,
            limit: IntLimit::Range(0, 4),
        },
    },
    HeaderVar {
        name: "THICKNESS",
        value: HeaderValue::Real {
            get: |h| h.thickness,
            set: |h, x| h.thickness = x,
            positive: false,
            length: true,
        },
    },
    HeaderVar {
        name: "ELEVATION",
        value: HeaderValue::Real {
            get: |h| h.elevation,
            set: |h, x| h.elevation = x,
            positive: false,
            length: true,
        },
    },
    HeaderVar {
        name: "INSUNITS",
        value: HeaderValue::Int {
            get: |h| h.insertion_units,
            set: |h, x| h.insertion_units = x,
            limit: IntLimit::Range(0, 24),
        },
    },
    HeaderVar {
        name: "SPLINETYPE",
        value: HeaderValue::Int {
            get: |h| h.spline_type,
            set: |h, x| h.spline_type = x,
            limit: IntLimit::Range(5, 6),
        },
    },
    HeaderVar {
        name: "DIMASO",
        value: HeaderValue::Bool {
            get: |h| h.associate_dimensions,
            set: |h, x| h.associate_dimensions = x,
        },
    },
    HeaderVar {
        name: "DIMSHO",
        value: HeaderValue::Bool {
            get: |h| h.update_dimensions_while_dragging,
            set: |h, x| h.update_dimensions_while_dragging = x,
        },
    },
    HeaderVar {
        name: "PLIMCHECK",
        value: HeaderValue::Bool {
            get: |h| h.paper_space_limit_check,
            set: |h, x| h.paper_space_limit_check = x,
        },
    },
    HeaderVar {
        name: "VISRETAIN",
        value: HeaderValue::Bool {
            get: |h| h.retain_xref_visibility,
            set: |h, x| h.retain_xref_visibility = x,
        },
    },
    HeaderVar {
        name: "USRTIMER",
        value: HeaderValue::Bool {
            get: |h| h.user_timer,
            set: |h, x| h.user_timer = x,
        },
    },
    HeaderVar {
        name: "COORDS",
        value: HeaderValue::Int {
            get: |h| h.coords_mode,
            set: |h, x| h.coords_mode = x,
            limit: IntLimit::Range(0, 3),
        },
    },
    HeaderVar {
        name: "PICKSTYLE",
        value: HeaderValue::Int {
            get: |h| h.pick_style,
            set: |h, x| h.pick_style = x,
            limit: IntLimit::Range(0, 3),
        },
    },
    HeaderVar {
        name: "SPLINESEGS",
        value: HeaderValue::Int {
            get: |h| h.spline_segments,
            set: |h, x| h.spline_segments = x,
            limit: IntLimit::None,
        },
    },
    HeaderVar {
        name: "SHADEDGE",
        value: HeaderValue::Int {
            get: |h| h.shade_edge,
            set: |h, x| h.shade_edge = x,
            limit: IntLimit::Range(0, 3),
        },
    },
    HeaderVar {
        name: "TEXTQLTY",
        value: HeaderValue::Int {
            get: |h| h.text_quality,
            set: |h, x| h.text_quality = x,
            limit: IntLimit::Range(0, 100),
        },
    },
    HeaderVar {
        name: "SORTENTS",
        value: HeaderValue::Int {
            get: |h| h.sort_entities,
            set: |h, x| h.sort_entities = x,
            limit: IntLimit::Range(0, 127),
        },
    },
    HeaderVar {
        name: "HALOGAP",
        value: HeaderValue::Int {
            get: |h| h.halo_gap,
            set: |h, x| h.halo_gap = x,
            limit: IntLimit::Range(0, 100),
        },
    },
    HeaderVar {
        name: "TRACEWID",
        value: HeaderValue::Real {
            get: |h| h.trace_width,
            set: |h, x| h.trace_width = x,
            positive: false,
            length: true,
        },
    },
    HeaderVar {
        name: "ATTREQ",
        value: HeaderValue::Bool {
            get: |h| h.attribute_request,
            set: |h, x| h.attribute_request = x,
        },
    },
    HeaderVar {
        name: "ATTDIA",
        value: HeaderValue::Bool {
            get: |h| h.attribute_dialog,
            set: |h, x| h.attribute_dialog = x,
        },
    },
    HeaderVar {
        name: "DIMASSOC",
        value: HeaderValue::Int {
            get: |h| h.dimension_associativity,
            set: |h, x| h.dimension_associativity = x,
            limit: IntLimit::Range(0, 2),
        },
    },
    HeaderVar {
        name: "LUPREC",
        value: HeaderValue::Int {
            get: |h| h.linear_unit_precision,
            set: |h, x| h.linear_unit_precision = x,
            limit: IntLimit::Clamp(0, 8),
        },
    },
    HeaderVar {
        name: "AUPREC",
        value: HeaderValue::Int {
            get: |h| h.angular_unit_precision,
            set: |h, x| h.angular_unit_precision = x,
            limit: IntLimit::Clamp(0, 8),
        },
    },
    HeaderVar {
        name: "UNITMODE",
        value: HeaderValue::Int {
            get: |h| h.unit_mode,
            set: |h, x| h.unit_mode = x,
            limit: IntLimit::Range(0, 1),
        },
    },
    HeaderVar {
        name: "MEASUREMENT",
        value: HeaderValue::Int {
            get: |h| h.measurement,
            set: |h, x| h.measurement = x,
            limit: IntLimit::Range(0, 1),
        },
    },
    HeaderVar {
        name: "QTEXTMODE",
        value: HeaderValue::Bool {
            get: |h| h.quick_text_mode,
            set: |h, x| h.quick_text_mode = x,
        },
    },
    HeaderVar {
        name: "SURFU",
        value: HeaderValue::Int {
            get: |h| h.surface_u_density,
            set: |h, x| h.surface_u_density = x,
            limit: IntLimit::Range(0, 200),
        },
    },
    HeaderVar {
        name: "SURFV",
        value: HeaderValue::Int {
            get: |h| h.surface_v_density,
            set: |h, x| h.surface_v_density = x,
            limit: IntLimit::Range(0, 200),
        },
    },
    HeaderVar {
        name: "MAXACTVP",
        value: HeaderValue::Int {
            get: |h| h.max_active_viewports,
            set: |h, x| h.max_active_viewports = x,
            limit: IntLimit::Range(2, 64),
        },
    },
];

/// The header variable called `name` (upper case), if it is one.
pub fn find(name: &str) -> Option<&'static HeaderVar> {
    HEADER_VARS.iter().find(|var| var.name == name)
}

/// A boolean given as 0/1, ON/OFF or TRUE/FALSE.
pub fn parse_bool(s: &str) -> Option<bool> {
    match s.to_uppercase().as_str() {
        "1" | "ON" | "TRUE" => Some(true),
        "0" | "OFF" | "FALSE" => Some(false),
        _ => None,
    }
}

/// An integer value: arithmetic works (`=2*4`), a fraction or a value past
/// 16 bits does not.
fn read_int(v: &str) -> Result<i16, ()> {
    parse_entry(v, EntryKind::Count)
        .ok()
        .filter(|x| (f64::from(i16::MIN)..=f64::from(i16::MAX)).contains(x))
        .map(|x| x as i16)
        .ok_or(())
}

impl HeaderVar {
    /// The value as SETVAR shows it: a number, or 0/1 for a switch.
    pub fn read(&self, h: &Header) -> String {
        match &self.value {
            HeaderValue::Real { get, .. } => get(h).to_string(),
            HeaderValue::Int { get, .. } => get(h).to_string(),
            HeaderValue::Bool { get, .. } => u8::from(get(h)).to_string(),
        }
    }

    /// SETVAR on this variable: with a value, write it and say so (`true`:
    /// the drawing changed); without one, say what it is. The error is the
    /// refusal to show.
    pub fn read_or_write(
        &self,
        h: &mut Header,
        value: Option<&str>,
    ) -> Result<(String, bool), String> {
        let name = self.name;
        match (&self.value, value) {
            (
                HeaderValue::Real {
                    set,
                    positive,
                    length,
                    ..
                },
                Some(v),
            ) => {
                let kind = if *length { LENGTH } else { EntryKind::Scalar };
                let parsed = parse_entry(v, kind);
                if *positive {
                    parsed
                        .ok()
                        .filter(|x| x.is_finite() && *x > 0.0)
                        .map(|x| {
                            set(h, x);
                            (format!("{name} = {}", real_text(x, *length)), true)
                        })
                        .ok_or_else(|| "SETVAR: positive numeric value required.".into())
                } else {
                    parsed
                        .map(|x| {
                            set(h, x);
                            (format!("{name} = {}", real_text(x, *length)), true)
                        })
                        .map_err(|_| "SETVAR: numeric value required.".into())
                }
            }
            (HeaderValue::Real { get, length, .. }, None) => {
                Ok((format!("{name} = {}", real_text(get(h), *length)), false))
            }
            (HeaderValue::Int { set, limit, .. }, Some(v)) => match (read_int(v), limit) {
                (Err(_), _) => Err("SETVAR: integer value required.".into()),
                (Ok(x), IntLimit::Range(min, max)) if !(*min..=*max).contains(&x) => {
                    Err(format!("SETVAR: value must be between {min} and {max}."))
                }
                // PDMODE is a figure 0-4 with a circle (32) or a square (64).
                (Ok(x), _) if name == "PDMODE" && !((0..128).contains(&x) && x % 32 <= 4) => {
                    Err("SETVAR: PDMODE takes 0 to 4, plus 32, 64 or 96.".into())
                }
                // A curve of no segments cannot be drawn; a negative number
                // asks for a fit curve.
                (Ok(0), _) if name == "SPLINESEGS" => {
                    Err("SETVAR: SPLINESEGS cannot be 0.".into())
                }
                (Ok(x), limit) => {
                    let x = match limit {
                        IntLimit::Clamp(min, max) => x.clamp(*min, *max),
                        _ => x,
                    };
                    set(h, x);
                    Ok((format!("{name} = {x}"), true))
                }
            },
            (HeaderValue::Int { get, .. }, None) => Ok((format!("{name} = {}", get(h)), false)),
            (HeaderValue::Bool { set, .. }, Some(v)) => parse_bool(v)
                .map(|b| {
                    set(h, b);
                    (format!("{name} = {}", b as i32), true)
                })
                .ok_or_else(|| "SETVAR: 0 or 1 required.".into()),
            (HeaderValue::Bool { get, .. }, None) => {
                Ok((format!("{name} = {}", get(h) as i32), false))
            }
        }
    }
}

/// A real as SETVAR writes it: a length in the drawing's units, any other
/// real at LUPREC.
fn real_text(value: f64, length: bool) -> String {
    if length {
        prompt_values::length(value)
    } else {
        prompt_values::decimal(value)
    }
}
