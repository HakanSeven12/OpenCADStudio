//! The system variables kept in a field of the drawing header, as one
//! table: name, kind and field. SETVAR reads and writes them through it.

use document::document::HeaderVariables as Header;

/// How a header variable's value is written and read back.
pub enum HeaderValue {
    /// A real number; `positive` refuses zero and negative values.
    Real {
        get: fn(&Header) -> f64,
        set: fn(&mut Header, f64),
        positive: bool,
    },
    /// A 16-bit integer.
    Int {
        get: fn(&Header) -> i16,
        set: fn(&mut Header, i16),
    },
    /// An on/off switch, written as 0/1, ON/OFF or TRUE/FALSE.
    Bool {
        get: fn(&Header) -> bool,
        set: fn(&mut Header, bool),
    },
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
        },
    },
    HeaderVar {
        name: "CELTSCALE",
        value: HeaderValue::Real {
            get: |h| h.current_entity_linetype_scale,
            set: |h, x| h.current_entity_linetype_scale = x,
            positive: true,
        },
    },
    HeaderVar {
        name: "PDSIZE",
        value: HeaderValue::Real {
            get: |h| h.point_display_size,
            set: |h, x| h.point_display_size = x,
            positive: false,
        },
    },
    HeaderVar {
        name: "TEXTSIZE",
        value: HeaderValue::Real {
            get: |h| h.text_height,
            set: |h, x| h.text_height = x,
            positive: false,
        },
    },
    HeaderVar {
        name: "PDMODE",
        value: HeaderValue::Int {
            get: |h| h.point_display_mode,
            set: |h, x| h.point_display_mode = x,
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
        },
    },
    HeaderVar {
        name: "LUNITS",
        value: HeaderValue::Int {
            get: |h| h.linear_unit_format,
            set: |h, x| h.linear_unit_format = x,
        },
    },
    HeaderVar {
        name: "AUNITS",
        value: HeaderValue::Int {
            get: |h| h.angular_unit_format,
            set: |h, x| h.angular_unit_format = x,
        },
    },
    HeaderVar {
        name: "THICKNESS",
        value: HeaderValue::Real {
            get: |h| h.thickness,
            set: |h, x| h.thickness = x,
            positive: false,
        },
    },
    HeaderVar {
        name: "ELEVATION",
        value: HeaderValue::Real {
            get: |h| h.elevation,
            set: |h, x| h.elevation = x,
            positive: false,
        },
    },
    HeaderVar {
        name: "INSUNITS",
        value: HeaderValue::Int {
            get: |h| h.insertion_units,
            set: |h, x| h.insertion_units = x,
        },
    },
    HeaderVar {
        name: "SPLINETYPE",
        value: HeaderValue::Int {
            get: |h| h.spline_type,
            set: |h, x| h.spline_type = x,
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
        },
    },
    HeaderVar {
        name: "PICKSTYLE",
        value: HeaderValue::Int {
            get: |h| h.pick_style,
            set: |h, x| h.pick_style = x,
        },
    },
    HeaderVar {
        name: "SPLINESEGS",
        value: HeaderValue::Int {
            get: |h| h.spline_segments,
            set: |h, x| h.spline_segments = x,
        },
    },
    HeaderVar {
        name: "SHADEDGE",
        value: HeaderValue::Int {
            get: |h| h.shade_edge,
            set: |h, x| h.shade_edge = x,
        },
    },
    HeaderVar {
        name: "TEXTQLTY",
        value: HeaderValue::Int {
            get: |h| h.text_quality,
            set: |h, x| h.text_quality = x,
        },
    },
    HeaderVar {
        name: "SORTENTS",
        value: HeaderValue::Int {
            get: |h| h.sort_entities,
            set: |h, x| h.sort_entities = x,
        },
    },
    HeaderVar {
        name: "HALOGAP",
        value: HeaderValue::Int {
            get: |h| h.halo_gap,
            set: |h, x| h.halo_gap = x,
        },
    },
    HeaderVar {
        name: "TRACEWID",
        value: HeaderValue::Real {
            get: |h| h.trace_width,
            set: |h, x| h.trace_width = x,
            positive: false,
        },
    },
];

/// The header variable called `name` (upper case), if it is one.
pub fn find(name: &str) -> Option<&'static HeaderVar> {
    HEADER_VARS.iter().find(|var| var.name == name)
}

/// A boolean given as 0/1, ON/OFF or TRUE/FALSE.
fn parse_bool(s: &str) -> Option<bool> {
    match s.to_uppercase().as_str() {
        "1" | "ON" | "TRUE" => Some(true),
        "0" | "OFF" | "FALSE" => Some(false),
        _ => None,
    }
}

impl HeaderVar {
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
            (HeaderValue::Real { set, positive, .. }, Some(v)) => {
                let parsed = v.parse::<f64>();
                if *positive {
                    parsed
                        .ok()
                        .filter(|x| x.is_finite() && *x > 0.0)
                        .map(|x| {
                            set(h, x);
                            (format!("{name} = {x}"), true)
                        })
                        .ok_or_else(|| "SETVAR: positive numeric value required.".into())
                } else {
                    parsed
                        .map(|x| {
                            set(h, x);
                            (format!("{name} = {x}"), true)
                        })
                        .map_err(|_| "SETVAR: numeric value required.".into())
                }
            }
            (HeaderValue::Real { get, .. }, None) => Ok((format!("{name} = {}", get(h)), false)),
            (HeaderValue::Int { set, .. }, Some(v)) => v
                .parse::<i16>()
                .map(|x| {
                    set(h, x);
                    (format!("{name} = {x}"), true)
                })
                .map_err(|_| "SETVAR: integer value required.".into()),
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

