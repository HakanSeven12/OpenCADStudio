// Last-used command values for this session.

use std::cell::Cell;

thread_local! {
    static CIRCLE_RADIUS:   Cell<f64> = const { Cell::new(1.0) };
    static ROTATE_ANGLE:    Cell<f64> = const { Cell::new(0.0) };   // degrees
    static SCALE_FACTOR:    Cell<f64> = const { Cell::new(1.0) };
    static OFFSET_DIST:     Cell<f64> = const { Cell::new(1.0) };
    static FILLET_RADIUS:   Cell<f64> = const { Cell::new(0.0) };
    static CHAMFER_DIST1:   Cell<f64> = const { Cell::new(0.0) };
    static CHAMFER_DIST2:   Cell<f64> = const { Cell::new(0.0) };
    static CHAMFER_LENGTH:  Cell<f64> = const { Cell::new(0.0) };
    static CHAMFER_ANGLE:   Cell<f64> = const { Cell::new(0.0) };   // radians
    static CHAMFER_BY_ANGLE: Cell<bool> = const { Cell::new(false) };
    static ARRAY_ROWS:      Cell<f64> = const { Cell::new(3.0) };
    static ARRAY_COLS:      Cell<f64> = const { Cell::new(4.0) };
    static ARRAY_P_COUNT:   Cell<f64> = const { Cell::new(6.0) };
    static ARRAY_P_ANGLE:   Cell<f64> = const { Cell::new(360.0) }; // degrees
    static ARRAY_PATH_COUNT: Cell<f64> = const { Cell::new(6.0) };
    static ARRAY_PATH_SPACING: Cell<f64> = const { Cell::new(0.0) };
    static ARRAY_PATH_MEASURE: Cell<f64> = const { Cell::new(1.0) };
    static ARRAY_ASSOC:     Cell<f64> = const { Cell::new(1.0) }; // 1 = associative
    static POLYGON_SIDES:   Cell<f64> = const { Cell::new(6.0) };
    static RECT_ELEVATION:  Cell<f64> = const { Cell::new(0.0) };
    static RECT_THICKNESS:  Cell<f64> = const { Cell::new(0.0) };
    static RECT_WIDTH:      Cell<f64> = const { Cell::new(0.0) };
    static PLINE_WIDTH:     Cell<f64> = const { Cell::new(0.0) };   // PLINEWID
    static RECT_ROTATION:   Cell<f64> = const { Cell::new(0.0) };   // degrees
    static RECT_CHAMFER1:   Cell<f64> = const { Cell::new(0.0) };
    static RECT_CHAMFER2:   Cell<f64> = const { Cell::new(0.0) };
    static RECT_FILLET:     Cell<f64> = const { Cell::new(0.0) };
    static RECT_AREA:       Cell<f64> = const { Cell::new(100.0) };
    static RECT_LENGTH:     Cell<f64> = const { Cell::new(10.0) };
    static RECT_SIDE:       Cell<f64> = const { Cell::new(10.0) };
    static DONUT_INNER_DIAMETER: Cell<f64> = const { Cell::new(0.5) };
    static DONUT_OUTER_DIAMETER: Cell<f64> = const { Cell::new(1.0) };
    static HELIX_BASE_RADIUS: Cell<f64> = const { Cell::new(1.0) };
    static HELIX_HEIGHT: Cell<f64> = const { Cell::new(1.0) };
    static HELIX_TURNS: Cell<f64> = const { Cell::new(3.0) };
    static HELIX_COUNTER_CLOCKWISE: Cell<bool> = const { Cell::new(true) };
    static FILLET_TRIM:     Cell<bool> = const { Cell::new(true) };   // TRIMMODE
    static PELLIPSE:        Cell<bool> = const { Cell::new(false) };  // ELLIPSE draws a polyline
    static SCALE_PICK_MODE: Cell<u8>   = const { Cell::new(0) };      // SCALEPICKMODE
    // 0, not the Reference Application's 1 (inches): a unitless block keeps
    // its size unless the user asks otherwise (#706).
    static INSUNITS_DEF_SOURCE: Cell<i16> = const { Cell::new(0) }; // INSUNITSDEFSOURCE
    static INSUNITS_DEF_TARGET: Cell<i16> = const { Cell::new(0) }; // INSUNITSDEFTARGET
    static ISO_AXES: Cell<Option<[f64; 2]>> = const { Cell::new(None) }; // isometric drafting axes
}

macro_rules! accessors {
    ($get:ident, $set:ident, $var:ident) => {
        pub fn $get() -> f64 {
            $var.with(|c| c.get())
        }
        pub fn $set(v: f64) {
            $var.with(|c| c.set(v));
        }
    };
}

accessors!(get_circle_radius, set_circle_radius, CIRCLE_RADIUS);
pub fn get_circle_diam() -> f64 {
    get_circle_radius() * 2.0
}

pub fn set_circle_diam(value: f64) {
    set_circle_radius(value * 0.5);
}
accessors!(get_rotate_angle, set_rotate_angle, ROTATE_ANGLE);
accessors!(get_scale_factor, set_scale_factor, SCALE_FACTOR);
accessors!(get_offset_dist, set_offset_dist, OFFSET_DIST);
accessors!(get_fillet_radius, set_fillet_radius, FILLET_RADIUS);
accessors!(get_chamfer_dist1, set_chamfer_dist1, CHAMFER_DIST1);
accessors!(get_chamfer_dist2, set_chamfer_dist2, CHAMFER_DIST2);
accessors!(get_chamfer_length, set_chamfer_length, CHAMFER_LENGTH);
accessors!(get_chamfer_angle, set_chamfer_angle, CHAMFER_ANGLE);
/// Whether CHAMFER cuts by a length and an angle instead of two distances.
pub fn get_chamfer_by_angle() -> bool {
    CHAMFER_BY_ANGLE.with(Cell::get)
}
pub fn set_chamfer_by_angle(value: bool) {
    CHAMFER_BY_ANGLE.with(|c| c.set(value));
}
accessors!(get_array_rows, set_array_rows, ARRAY_ROWS);
accessors!(get_array_assoc, set_array_assoc, ARRAY_ASSOC);
accessors!(get_array_cols, set_array_cols, ARRAY_COLS);
accessors!(get_array_p_count, set_array_p_count, ARRAY_P_COUNT);
accessors!(get_array_p_angle, set_array_p_angle, ARRAY_P_ANGLE);
accessors!(get_array_path_count, set_array_path_count, ARRAY_PATH_COUNT);
accessors!(
    get_array_path_spacing,
    set_array_path_spacing,
    ARRAY_PATH_SPACING
);
accessors!(
    get_array_path_measure,
    set_array_path_measure,
    ARRAY_PATH_MEASURE
);
accessors!(get_polygon_sides, set_polygon_sides, POLYGON_SIDES);
accessors!(get_rect_elevation, set_rect_elevation, RECT_ELEVATION);
accessors!(get_rect_thickness, set_rect_thickness, RECT_THICKNESS);
accessors!(get_rect_width, set_rect_width, RECT_WIDTH);
accessors!(get_pline_width, set_pline_width, PLINE_WIDTH);
accessors!(get_rect_rotation, set_rect_rotation, RECT_ROTATION);
accessors!(get_rect_chamfer1, set_rect_chamfer1, RECT_CHAMFER1);
accessors!(get_rect_chamfer2, set_rect_chamfer2, RECT_CHAMFER2);
accessors!(get_rect_fillet, set_rect_fillet, RECT_FILLET);
accessors!(get_rect_area, set_rect_area, RECT_AREA);
accessors!(get_rect_length, set_rect_length, RECT_LENGTH);
accessors!(get_rect_side, set_rect_side, RECT_SIDE);
accessors!(
    get_helix_base_radius,
    set_helix_base_radius,
    HELIX_BASE_RADIUS
);
accessors!(get_helix_height, set_helix_height, HELIX_HEIGHT);
accessors!(get_helix_turns, set_helix_turns, HELIX_TURNS);
pub fn get_helix_counter_clockwise() -> bool {
    HELIX_COUNTER_CLOCKWISE.with(|value| value.get())
}

pub fn set_helix_counter_clockwise(value: bool) {
    HELIX_COUNTER_CLOCKWISE.with(|current| current.set(value));
}
/// The active isometric drafting axes (degrees in the working plane), or
/// `None` while isometric drafting is off. ELLIPSE offers Isocircle with them.
pub fn get_iso_axes() -> Option<[f64; 2]> {
    ISO_AXES.with(|value| value.get())
}

pub fn set_iso_axes(value: Option<[f64; 2]>) {
    ISO_AXES.with(|current| current.set(value));
}

pub fn get_pellipse() -> bool {
    PELLIPSE.with(|value| value.get())
}

pub fn set_pellipse(value: bool) {
    PELLIPSE.with(|current| current.set(value));
}

/// SCALEPICKMODE, a per-user setting: how SCALE reads a point picked at its
/// factor prompt. 0 = the distance from the base point is the factor; 1 = that
/// distance over half the larger side of the selection's extents.
pub fn get_scale_pick_mode() -> u8 {
    SCALE_PICK_MODE.with(|value| value.get())
}

pub fn set_scale_pick_mode(value: u8) {
    SCALE_PICK_MODE.with(|current| current.set(value.min(1)));
}

/// The highest INSUNITS code with a size (`entities::units::insunits_to_mm`).
pub const INSUNITS_DEF_MAX: i16 = 24;

/// INSUNITSDEFSOURCE, a per-user setting: the units of inserted content
/// whose own INSUNITS is 0. 0 = the content is not scaled.
pub fn get_insunits_def_source() -> i16 {
    INSUNITS_DEF_SOURCE.with(|value| value.get())
}

pub fn set_insunits_def_source(value: i16) {
    INSUNITS_DEF_SOURCE.with(|current| current.set(value.clamp(0, INSUNITS_DEF_MAX)));
}

/// INSUNITSDEFTARGET, a per-user setting: the units of the current drawing
/// when its INSUNITS is 0, for the scale of inserted content.
pub fn get_insunits_def_target() -> i16 {
    INSUNITS_DEF_TARGET.with(|value| value.get())
}

pub fn set_insunits_def_target(value: i16) {
    INSUNITS_DEF_TARGET.with(|current| current.set(value.clamp(0, INSUNITS_DEF_MAX)));
}
pub fn get_fillet_trim() -> bool {
    FILLET_TRIM.with(|value| value.get())
}

pub fn set_fillet_trim(value: bool) {
    FILLET_TRIM.with(|current| current.set(value));
}
accessors!(
    get_donut_inner_diameter,
    set_donut_inner_diameter,
    DONUT_INNER_DIAMETER
);
accessors!(
    get_donut_outer_diameter,
    set_donut_outer_diameter,
    DONUT_OUTER_DIAMETER
);
