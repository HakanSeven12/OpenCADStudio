//! Discoverable creation contracts, shared by MCP preflight and the entity builder.
use serde_json::{json, Value};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn face3d_builds_from_three_or_four_corners() {
        let tri = json!({"type":"Face3D","corners":[[0,0,0],[10,0,0],[0,10,5]]});
        assert!(build_entity(&tri, None).is_ok());
        let quad = json!({"type":"Face3D","corners":[[0,0,0],[10,0,0],[10,10,5],[0,10,5]]});
        assert!(build_entity(&quad, None).is_ok());
        let bad = json!({"type":"Face3D","corners":[[0,0,0],[10,0,0]]});
        assert!(build_entity(&bad, None).is_err());
    }

    #[test]
    fn polyface_mesh_rejects_out_of_range_face_indices() {
        let good = json!({"type":"PolyfaceMesh","vertices":[[0,0,0],[1,0,0],[0,1,0]],"faces":[[0,1,2]]});
        assert!(build_entity(&good, None).is_ok());
        let bad = json!({"type":"PolyfaceMesh","vertices":[[0,0,0],[1,0,0],[0,1,0]],"faces":[[0,1,5]]});
        assert!(build_entity(&bad, None).is_err());
    }

    #[test]
    fn truecolor_mtext_attachment_and_hatch_aliases_build_cleanly() {
        let line_tc = json!({"type":"Line","start":[0,0],"end":[5,0],"true_color":[12,34,56]});
        validate_entity(&line_tc, "").unwrap();
        let built_tc = build_entity(&line_tc, None).unwrap();
        assert_eq!(
            built_tc.common().color,
            document::types::Color::from_rgb(12, 34, 56)
        );

        let circle_rgb =
            json!({"type":"Circle","center":[0,0],"radius":2,"color":{"rgb":[200,210,220]}});
        validate_entity(&circle_rgb, "").unwrap();
        let built_rgb = build_entity(&circle_rgb, None).unwrap();
        assert_eq!(
            built_rgb.common().color,
            document::types::Color::from_rgb(200, 210, 220)
        );

        let mtext = json!({
            "type":"MText",
            "value":"Centered",
            "position":[10,20],
            "attachment":"MiddleCenter"
        });
        validate_entity(&mtext, "").unwrap();
        let built_mt = build_entity(&mtext, None).unwrap();
        match built_mt {
            document::EntityType::MText(m) => {
                assert_eq!(
                    m.attachment_point,
                    document::entities::AttachmentPoint::MiddleCenter
                );
            }
            other => panic!("expected MText, got {other:?}"),
        }

        let hatch = json!({
            "type":"Hatch",
            "boundary":[[0,0],[10,0],[10,10],[0,10]],
            "pattern":"ANSI31",
            "scale":2.5,
            "angle_deg":45.0
        });
        validate_entity(&hatch, "").unwrap();
        let built_h = build_entity(&hatch, None).unwrap();
        match built_h {
            document::EntityType::Hatch(h) => {
                assert!((h.pattern_scale - 2.5).abs() < 1e-9);
                assert!((h.pattern_angle - 45.0_f64.to_radians()).abs() < 1e-9);
            }
            other => panic!("expected Hatch, got {other:?}"),
        }

        let snapped_lw = json!({"type":"Line","start":[0,0],"end":[1,0],"lineweight":12});
        let entity = build_entity(&snapped_lw, None).expect("non-standard 12 should snap to 13");
        assert_eq!(
            entity.common().line_weight,
            document::types::LineWeight::from_value(13)
        );
        let bad_lw = json!({"type":"Line","start":[0,0],"end":[1,0],"lineweight":999});
        let err = build_entity(&bad_lw, None).unwrap_err();
        assert_eq!(err["code"], "invalid_lineweight");
    }

    #[test]
    fn published_examples_build_with_the_real_factory() {
        let document = document::Document::new();
        for kind in TYPES {
            let contract = schema(kind).unwrap();
            for example in contract["examples"].as_array().unwrap() {
                validate_entity(example, "/entities/0").unwrap();
                let built = build_entity(example, Some(&document));
                assert!(built.is_ok(), "{kind}: {built:?}");
            }
        }
        for name in ["line", "LINE", "polyline", "Polyline", "LWPOLYLINE"] {
            let mut example = schema(name).unwrap()["examples"][0].clone();
            example["type"] = json!(name);
            validate_entity(&example, "").unwrap();
            assert!(build_entity(&example, Some(&document)).is_ok());
        }
        // JSON Schema integers include numerically integral float notation.
        let circle = json!({"type":"Circle","center":[0,0],"radius":2,"color":2.0});
        validate_entity(&circle, "").unwrap();
        assert_eq!(
            build_entity(&circle, Some(&document))
                .unwrap()
                .common()
                .color,
            document::types::Color::from_index(2)
        );
        let spline = json!({"type":"Spline","degree":2.0,"control_points":[[0,0],[5,10],[10,0]]});
        validate_entity(&spline, "").unwrap();
        let document::EntityType::Spline(built) = build_entity(&spline, Some(&document)).unwrap()
        else {
            panic!("expected spline")
        };
        assert_eq!(built.degree, 2);
    }

    /// ATTDEF, REGION and the lineweight, linetype and justification that
    /// MCP callers set at creation instead of patching afterwards.
    #[test]
    fn builds_attdef_region_and_creation_properties() {
        let document = document::Document::new();
        let spec = json!({"type":"AttDef","tag":"circuit","prompt":"Circuit","default":"7",
            "position":[10,20],"height":3,"justify":"MC","invisible":true,"preset":true,
            "lineweight":35,"layer":"TAGS"});
        validate_entity(&spec, "").unwrap();
        let built = build_entity(&spec, Some(&document)).unwrap();
        assert_eq!(built.common().line_weight.value(), 35);
        assert_eq!(built.common().layer, "TAGS");
        let document::EntityType::AttributeDefinition(definition) = built else {
            panic!("expected an attribute definition")
        };
        assert_eq!(definition.tag, "CIRCUIT");
        assert_eq!((definition.prompt.as_str(), definition.default_value.as_str()), ("Circuit", "7"));
        assert!(definition.flags.invisible && definition.flags.preset && !definition.flags.constant);
        assert_eq!((definition.alignment_point.x, definition.alignment_point.y), (10.0, 20.0));
        assert!(definition.insertion_point.x < 10.0, "start sits left of the centre");

        let region = json!({"type":"Region","loops":[[[0,0],[10,0],[10,10],[0,10]],[[3,3],[7,3],[7,7],[3,7]]]});
        let document::EntityType::Region(region) = build_entity(&region, Some(&document)).unwrap()
        else {
            panic!("expected a region")
        };
        assert!(region.acis_data.has_data());
        assert_eq!(region.wires.len(), 8, "outer square and hole edges");
        let crossing = json!({"type":"Region","loops":[[[0,0],[10,10],[10,0],[0,10]]]});
        assert!(build_entity(&crossing, None).is_err());

        let text = json!({"type":"Text","value":"A","position":[5,5],"justify":"TR"});
        let document::EntityType::Text(text) = build_entity(&text, Some(&document)).unwrap() else {
            panic!("expected text")
        };
        assert_eq!(text.alignment_point.map(|p| (p.x, p.y)), Some((5.0, 5.0)));
        let fit = json!({"type":"Text","value":"A","position":[0,0],"justify":"F"});
        assert_eq!(build_entity(&fit, None).unwrap_err()["code"], "second_point_required");

        let dashed = json!({"type":"Line","start":[0,0],"end":[1,0],"linetype":"NOSUCH"});
        assert_eq!(build_entity(&dashed, Some(&document)).unwrap_err()["code"], "invalid_linetype");
        let heavy = json!({"type":"Line","start":[0,0],"end":[1,0],"lineweight":33});
        assert!(validate_entity(&heavy, "").is_ok());
        let out_of_range = json!({"type":"Line","start":[0,0],"end":[1,0],"lineweight":500});
        assert!(validate_entity(&out_of_range, "").is_err());
    }

    #[test]
    fn rejects_bad_nested_fields_and_matches_geometry_constraints() {
        let cases = [
            (
                json!({"type":"Line","start":[0,0],"end":[1,"bad"]}),
                "/end/1",
            ),
            (json!({"type":"Circle","center":[0,0]}), "/radius"),
            (
                json!({"type":"Circle","center":[0,0],"radius":-1}),
                "/radius",
            ),
            (
                json!({"type":"Solid","corners":[[0,0],[1,0],[0,1]]}),
                "/corners/0",
            ),
            (
                json!({"type":"Point","location":[0,0],"color":32768}),
                "/color",
            ),
            (
                json!({"type":"Line","start":[0,0],"end":[1,1],"unsupported":true}),
                "/unsupported",
            ),
        ];
        for (spec, path) in cases {
            let error = validate_entity(&spec, "/entities/0").unwrap_err();
            assert!(error.contains(&format!("/entities/0{path}")), "{error}");
            assert!(build_entity(&spec, None).is_err());
        }
        for spec in [
            json!({"type":"Arc","center":[0,0],"radius":5,"start_angle_deg":45,"end_angle_deg":45}),
            json!({"type":"Spline","degree":3,"control_points":[[0,0],[1,1]]}),
            json!({"type":"Spline","degree":1,"control_points":[[0,0],[1,1]],"weights":[1]}),
            json!({"type":"Insert","block":"Example","position":[0,0],"scale":0}),
        ] {
            assert!(validate_entity(&spec, "").is_err());
            assert!(build_entity(&spec, None).is_err());
        }
        // The static path deliberately omits document-dependent style lookup.
        let spec = json!({"type":"Text","value":"Label","position":[0,0],"style":"missing_style"});
        assert!(validate_entity(&spec, "").is_ok());
        assert_eq!(
            build_entity(&spec, Some(&document::Document::new())).unwrap_err()["code"],
            "invalid_text_style"
        );
    }

    fn built_hatch(spec: Value) -> document::entities::Hatch {
        match build_entity(&spec, Some(&document::Document::new())) {
            Ok(document::EntityType::Hatch(hatch)) => *hatch,
            other => panic!("expected a hatch, built {other:?}"),
        }
    }

    /// A pattern hatch carries its pattern lines, the definition a drawing
    /// stores and other readers draw from: scaled and turned the way the
    /// Properties palette does it when the pattern is chosen there.
    #[test]
    fn a_created_pattern_hatch_stores_its_pattern_lines() {
        let hatch = built_hatch(json!({
            "type": "Hatch",
            "boundary": [[0, 0], [10, 0], [10, 10], [0, 10]],
            "pattern": "ANSI31",
            "pattern_scale": 2,
            "pattern_angle_deg": 30,
        }));
        let entry = crate::display::hatch_patterns::find("ANSI31").unwrap();
        let mut expected = crate::display::hatch_patterns::build_dxf_pattern(entry);
        crate::entities::hatch::scale_pattern_geometry(&mut expected, 2.0);
        crate::entities::hatch::rotate_pattern_geometry(&mut expected, 30f64.to_radians());
        assert!(!hatch.is_solid);
        assert_eq!(hatch.pattern.name, "ANSI31");
        assert!(
            !hatch.pattern.lines.is_empty(),
            "the ANSI31 hatch has no pattern lines"
        );
        assert_eq!(hatch.pattern.lines, expected.lines);
        assert_eq!(hatch.pattern_scale, 2.0);
        assert!((hatch.pattern_angle - 30f64.to_radians()).abs() < 1e-12);
    }

    #[test]
    fn a_created_hatch_named_solid_is_a_solid_fill() {
        let hatch = built_hatch(json!({
            "type": "Hatch",
            "boundary": [[0, 0], [10, 0], [10, 10]],
            "pattern": "solid",
        }));
        assert!(hatch.is_solid, "pattern SOLID built a pattern hatch");
        assert!(hatch.pattern.lines.is_empty());
    }

    #[test]
    fn a_created_hatch_refuses_a_pattern_outside_the_catalog() {
        let spec = json!({
            "type": "Hatch",
            "boundary": [[0, 0], [10, 0], [10, 10]],
            "pattern": "NO_SUCH_PATTERN",
        });
        assert_eq!(
            build_entity(&spec, Some(&document::Document::new())).unwrap_err()["code"],
            "invalid_pattern"
        );
    }
}

pub const TYPES: &[&str] = &[
    "Line",
    "Circle",
    "Arc",
    "Spline",
    "LwPolyline",
    "Point",
    "Text",
    "MText",
    "Insert",
    "Solid",
    "Hatch",
    "AttDef",
    "Region",
    "PolyfaceMesh",
    "Face3D",
    "Table",
    "MLeader",
];

/// Lineweights a drawing can store, in hundredths of a millimetre, with
/// ByLayer (-1), ByBlock (-2) and Default (-3).
const LINEWEIGHTS: [i16; 27] = [
    -3, -2, -1, 0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120,
    140, 158, 200, 211,
];

/// Validate or snap a DXF lineweight (in hundredths of a mm).
/// Exact values in `LINEWEIGHTS` return `Some((v, false))`; non-standard values
/// in `0..=211` snap to the nearest valid DXF lineweight (`Some((snapped, true))`);
/// values outside `-3..=211` return `None`.
pub fn snap_dxf_lineweight(raw: i16) -> Option<(i16, bool)> {
    if LINEWEIGHTS.contains(&raw) {
        return Some((raw, false));
    }
    if !(0..=211).contains(&raw) {
        return None;
    }
    let mut best = 0i16;
    let mut best_dist = i16::MAX;
    for &cand in &LINEWEIGHTS[3..] {
        let dist = (cand - raw).abs();
        if dist < best_dist || (dist == best_dist && cand > best) {
            best = cand;
            best_dist = dist;
        }
    }
    Some((best, true))
}

/// Justification keywords as TEXT and ATTDEF take them.
const JUSTIFY: [&str; 15] = [
    "L", "A", "F", "C", "M", "R", "TL", "TC", "TR", "ML", "MC", "MR", "BL", "BC", "BR",
];

fn point(min: usize, max: usize) -> Value {
    json!({"type":"array","items":{"type":"number"},"minItems":min,"maxItems":max})
}

fn canonical_type(name: &str) -> Option<&'static str> {
    let lookup = if name.eq_ignore_ascii_case("Polyline") {
        "LwPolyline"
    } else if name.eq_ignore_ascii_case("MultiLeader") {
        "MLeader"
    } else {
        name
    };
    TYPES
        .iter()
        .copied()
        .find(|kind| kind.eq_ignore_ascii_case(lookup))
}

/// Contracts are built once and shared by discovery, preflight and execution.
pub fn schema(name: &str) -> Result<Value, String> {
    use std::sync::OnceLock;
    static CONTRACTS: OnceLock<Vec<Value>> = OnceLock::new();
    let name = if name.eq_ignore_ascii_case("Polyline") {
        "LwPolyline"
    } else if name.eq_ignore_ascii_case("MultiLeader") {
        "MLeader"
    } else {
        name
    };
    let index = TYPES.iter().position(|kind| kind.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("/type: unknown entity type '{name}'; request entity_schema without type to list supported types"))?;
    let contracts = CONTRACTS.get_or_init(|| {
        TYPES
            .iter()
            .map(|kind| build_schema(kind).expect("known type"))
            .collect()
    });
    Ok(contracts[index].clone())
}

fn build_schema(name: &str) -> Result<Value, String> {
    let name = if name.eq_ignore_ascii_case("Polyline") {
        "LwPolyline"
    } else if name.eq_ignore_ascii_case("MultiLeader") {
        "MLeader"
    } else {
        name
    };
    let canonical = TYPES.iter().find(|t| t.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("/type: unknown entity type '{name}'; request entity_schema without type to list supported types"))?;
    let case_pattern = |name: &str| {
        name.chars()
            .map(|c| format!("[{}{}]", c.to_ascii_uppercase(), c.to_ascii_lowercase()))
            .collect::<String>()
    };
    let pattern = if *canonical == "LwPolyline" {
        format!(
            "^({}|{})$",
            case_pattern(canonical),
            case_pattern("Polyline")
        )
    } else if *canonical == "MLeader" {
        format!(
            "^({}|{})$",
            case_pattern(canonical),
            case_pattern("MultiLeader")
        )
    } else {
        format!("^{}$", case_pattern(canonical))
    };
    let number = json!({"type":"number"});
    let string = json!({"type":"string"});
    let boolean = json!({"type":"boolean"});
    let mut properties = json!({
        "type":{"type":"string","pattern":pattern},
        "layer":{"type":"string","description":"Missing layers are created; empty uses the default layer."},
        "color":{
            "anyOf":[
                {"type":"integer","minimum":-32768,"maximum":32767},
                {"type":"string","enum":["ByLayer","ByBlock"]},
                {"type":"object","properties":{"rgb":{"type":"array","items":{"type":"integer","minimum":0,"maximum":255},"minItems":3,"maxItems":3}},"required":["rgb"],"additionalProperties":false},
                {"type":"object","properties":{"Rgb":{"type":"object","properties":{"r":{"type":"integer","minimum":0,"maximum":255},"g":{"type":"integer","minimum":0,"maximum":255},"b":{"type":"integer","minimum":0,"maximum":255}},"required":["r","g","b"],"additionalProperties":false}},"required":["Rgb"],"additionalProperties":false}
            ],
            "description":"DXF indexed color (including ByLayer/ByBlock), 'ByLayer'/'ByBlock', or TrueColor {\"rgb\":[r,g,b]} / {\"Rgb\":{\"r\":r,\"g\":g,\"b\":b}}."
        },
        "true_color":{
            "type":"array",
            "items":{"type":"integer","minimum":0,"maximum":255},
            "minItems":3,
            "maxItems":3,
            "description":"Explicit 24-bit RGB TrueColor [r, g, b] (0..255)."
        },
        "lineweight":{"type":"integer","minimum":-3,"maximum":211,"description":"Hundredths of a millimetre (25 = 0.25 mm); -1 ByLayer, -2 ByBlock, -3 Default. Standard DXF values: -3,-2,-1,0,5,9,13,15,18,20,25,30,35,40,50,53,60,70,80,90,100,106,120,140,158,200,211. Non-standard values in 0..=211 snap to the nearest valid DXF lineweight with a warning."},
        "linetype":{"type":"string","description":"Nonempty linetype names must exist in the target document; empty or ByLayer keeps ByLayer."},
        "linetype_scale":{"type":"number","exclusiveMinimum":0,"description":"The object's own linetype scale (CELTSCALE of the object), > 0; default 1."}
    });
    let justify = json!({"type":"string","enum":JUSTIFY,"description":"L (default), A(lign), F(it), C, M, R, TL…BR. Except L, position is the justification point; A and F also take second_point."});
    let (required, example) = match *canonical {
        "Line" => {
            properties["start"] = point(2, 3);
            properties["end"] = point(2, 3);
            properties["thickness"] = number.clone();
            (
                vec!["start", "end"],
                json!({"type":"Line","start":[0,0],"end":[10,10]}),
            )
        }
        "Circle" | "Arc" => {
            properties["center"] = point(2, 3);
            properties["radius"] = if *canonical == "Arc" {
                json!({"type":"number","exclusiveMinimum":0})
            } else {
                json!({"type":"number","minimum":0})
            };
            if *canonical == "Arc" {
                properties["start_angle_deg"] = number.clone();
                properties["end_angle_deg"] = number.clone();
                properties["end_angle_deg"]["description"] = json!("Together with start_angle_deg, must define a finite, nonzero sweep using the CAD arc constructor.");
                (
                    vec!["center", "radius", "start_angle_deg", "end_angle_deg"],
                    json!({"type":"Arc","center":[0,0],"radius":5,"start_angle_deg":0,"end_angle_deg":90}),
                )
            } else {
                (
                    vec!["center", "radius"],
                    json!({"type":"Circle","center":[0,0],"radius":5}),
                )
            }
        }
        "Point" => {
            properties["location"] = point(2, 3);
            (vec!["location"], json!({"type":"Point","location":[0,0]}))
        }
        "LwPolyline" => {
            properties["vertices"] = json!({
                "type":"array",
                "minItems":2,
                "items":{
                    "anyOf":[
                        point(2,3),
                        {
                            "type":"object",
                            "required":["x","y"],
                            "additionalProperties":false,
                            "properties":{
                                "x":{"type":"number"},
                                "y":{"type":"number"},
                                "bulge":{"type":"number","description":"Vertex arc bulge (tan(sweep/4)); 0 for straight segment."}
                            }
                        }
                    ]
                },
                "description":"XY coordinates [x,y] (optional Z ignored) or {x, y, bulge} vertex objects."
            });
            properties["bulges"] = json!({
                "type":"array",
                "items":{"type":"number"},
                "description":"Optional per-vertex bulge values parallel to vertices (tan(sweep/4); 0 = straight segment)."
            });
            properties["closed"] = boolean.clone();
            properties["constant_width"] = number.clone();
            (
                vec!["vertices"],
                json!({"type":"LwPolyline","vertices":[[0,0],[10,0]],"closed":false}),
            )
        }
        "Text" | "MText" => {
            properties["value"] = json!({"type":"string","minLength":1});
            properties["position"] = point(2, 3);
            properties["height"] = json!({"type":"number","default":2.5,"description":"Absolute value, clamped to at least 0.000001."});
            properties["rotation_deg"] = number.clone();
            properties["style"] = json!({"type":"string","description":"Nonempty style names must exist in the target document."});
            if *canonical == "Text" {
                properties["justify"] = justify.clone();
                properties["second_point"] = point(2, 3);
            }
            if *canonical == "MText" {
                properties["value"] = json!({"type":"string","minLength":1,"description":"Text content; newline characters (\\n) are automatically converted to CAD paragraph breaks (\\P)."});
                properties["width"] = json!({"type":"number","description":"Positive values set the column width; otherwise 0 (no wrapping)."});
                properties["attachment"] = json!({"type":"string","description":"Attachment point: TopLeft (default), TopCenter, TopRight, MiddleLeft, MiddleCenter, MiddleRight, BottomLeft, BottomCenter, BottomRight, or short codes TL..BR / L, C, M, R."});
                properties["justify"] = json!({"type":"string","description":"Alias for attachment (TopLeft..BottomRight or TL..BR / L, C, M, R)."});
            }
            (
                vec!["value", "position"],
                json!({"type":canonical,"value":"Label","position":[0,0]}),
            )
        }
        "Insert" => {
            properties["block"] = json!({"type":"string","minLength":1});
            properties["position"] = point(2, 3);
            properties["rotation_deg"] = number.clone();
            properties["scale"] = json!({"anyOf":[{"type":"number","not":{"const":0}},{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","not":{"const":0}}}],"default":1,"description":"Nonzero uniform factor or three nonzero axis factors."});
            properties["attributes"] = json!({"type":"object","additionalProperties":{"type":"string"},"description":"Attribute values by tag (case-insensitive), e.g. {\"CIRCUIT\":\"3\"}. Every attribute the block defines is created; tags left out keep their default value. A tag the block does not define, or a constant one, is refused."});
            (
                vec!["block", "position"],
                json!({"type":"Insert","block":"DOOR_90","position":[0,0],"scale":1}),
            )
        }
        "Solid" => {
            properties["corners"] =
                json!({"type":"array","minItems":3,"maxItems":4,"items":point(3,3)});
            (
                vec!["corners"],
                json!({"type":"Solid","corners":[[0,0,0],[10,0,0],[0,10,0]]}),
            )
        }
        "Face3D" => {
            properties["corners"] = json!({"type":"array","minItems":3,"maxItems":4,"items":point(3,3),"description":"Three or four [x,y,z] corners; with three, the fourth repeats the third (a triangle)."});
            (
                vec!["corners"],
                json!({"type":"Face3D","corners":[[0,0,0],[10,0,0],[0,10,5]]}),
            )
        }
        "Hatch" => {
            properties["boundary"] = json!({"type":"array","minItems":3,"items":point(2,3),"description":"Closed XY boundary; optional Z is ignored."});
            properties["islands"] = json!({"type":"array","items":{"type":"array","minItems":3,"items":point(2,3)},"description":"Optional inner island/cutout loops; each loop is a closed XY polygon (>= 3 points)."});
            properties["solid"] = boolean.clone();
            properties["pattern"] = string.clone();
            properties["pattern_scale"] = json!({"type":"number","default":1,"description":"Absolute value, clamped to at least 0.000001."});
            properties["scale"] = json!({"type":"number","description":"Alias for pattern_scale."});
            properties["pattern_angle_deg"] = number.clone();
            properties["angle_deg"] = json!({"type":"number","description":"Alias for pattern_angle_deg."});
            (
                vec!["boundary"],
                json!({"type":"Hatch","boundary":[[0,0],[10,0],[0,10]],"solid":true}),
            )
        }
        "AttDef" => {
            properties["tag"] = json!({"type":"string","minLength":1,"pattern":"^\\S+$","description":"No spaces; stored upper case."});
            properties["prompt"] = string.clone();
            properties["default"] = json!({"type":"string","description":"Default value (the value of a constant attribute)."});
            properties["position"] = point(2, 3);
            properties["second_point"] = point(2, 3);
            properties["height"] = json!({"type":"number","default":2.5,"description":"Absolute value, clamped to at least 0.000001."});
            properties["rotation_deg"] = number.clone();
            properties["style"] = json!({"type":"string","description":"Nonempty style names must exist in the target document."});
            properties["justify"] = justify.clone();
            for key in ["invisible", "constant", "verify", "preset", "lock_position"] {
                properties[key] = boolean.clone();
            }
            (
                vec!["tag", "position"],
                json!({"type":"AttDef","tag":"CIRCUIT","prompt":"Circuit number","default":"1","position":[0,0],"height":2.5,"justify":"MC"}),
            )
        }
        "Region" => {
            properties["loops"] = json!({"type":"array","minItems":1,"items":{"type":"array","minItems":3,"items":point(2,3)},"description":"Closed coplanar boundaries as vertex lists: the first is the outer boundary, any others are holes."});
            (
                vec!["loops"],
                json!({"type":"Region","loops":[[[0,0],[10,0],[10,10],[0,10]],[[3,3],[7,3],[7,7],[3,7]]]}),
            )
        }
        "PolyfaceMesh" => {
            properties["vertices"] = json!({"type":"array","minItems":3,"maxItems":32767,"items":point(3,3),"description":"Mesh vertices as [x, y, z]. At most 32767 per mesh (polyface vertex numbers are 16-bit); split larger surfaces across several meshes."});
            properties["faces"] = json!({"type":"array","minItems":1,"items":{"type":"array","minItems":3,"maxItems":4,"items":{"type":"integer","minimum":0}},"description":"Faces as 0-based indices into vertices: three for a triangle, four for a quad."});
            (
                vec!["vertices", "faces"],
                json!({"type":"PolyfaceMesh","vertices":[[0,0,0],[10,0,0],[10,10,5],[0,10,5]],"faces":[[0,1,2],[0,2,3]]}),
            )
        }
        "Table" => {
            properties["position"] = point(2, 3);
            properties["rows"] = json!({
                "type":"array",
                "minItems":1,
                "items":{
                    "type":"array",
                    "minItems":1,
                    "items":{"anyOf":[{"type":"string"},{"type":"number"},{"type":"boolean"}]}
                },
                "description":"2D grid of cell values (rows of columns)."
            });
            properties["column_widths"] = json!({
                "type":"array",
                "minItems":1,
                "items":{"type":"number","exclusiveMinimum":0},
                "description":"Per-column widths in drawing units."
            });
            properties["column_width"] = json!({
                "type":"number",
                "exclusiveMinimum":0,
                "default":30.0,
                "description":"Fallback width for columns not listed in column_widths."
            });
            properties["row_heights"] = json!({
                "type":"array",
                "minItems":1,
                "items":{"type":"number","exclusiveMinimum":0},
                "description":"Per-row heights in drawing units."
            });
            properties["row_height"] = json!({
                "type":"number",
                "exclusiveMinimum":0,
                "default":8.0,
                "description":"Fallback height for rows not listed in row_heights."
            });
            (
                vec!["position", "rows"],
                json!({
                    "type":"Table",
                    "position":[0,100],
                    "rows":[["Item","Qty"],["Wall",12]],
                    "column_widths":[40,20],
                    "row_height":8
                }),
            )
        }
        "MLeader" => {
            properties["points"] = json!({
                "type":"array",
                "minItems":2,
                "items":point(2,3),
                "description":"Leader vertices from arrowhead (first point) to landing/elbow (last point)."
            });
            properties["text"] = json!({"type":"string","minLength":1,"description":"Callout text content."});
            properties["text_height"] = json!({"type":"number","exclusiveMinimum":0,"default":2.5,"description":"Text height in drawing units."});
            properties["arrowhead_size"] = json!({"type":"number","minimum":0,"default":2.5,"description":"Arrowhead size in drawing units."});
            properties["dogleg_length"] = json!({"type":"number","minimum":0,"default":2.5,"description":"Horizontal landing (dogleg) length."});
            properties["landing_gap"] = json!({"type":"number","minimum":0,"default":0.9,"description":"Gap between landing end and text."});
            properties["scale"] = json!({"type":"number","exclusiveMinimum":0,"default":1.0,"description":"Display scale multiplier for text, arrowhead, dogleg, and landing gap."});
            properties["style"] = json!({"type":"string","description":"Optional existing MLeaderStyle name."});
            (
                vec!["points", "text"],
                json!({
                    "type":"MLeader",
                    "points":[[0,0],[10,10]],
                    "text":"NOTE 1",
                    "text_height":2.5
                }),
            )
        }
        "Spline" => {
            properties["degree"] = json!({"type":"integer","minimum":1,"maximum":10,"default":3});
            for key in ["control_points", "fit_points"] {
                properties[key] = json!({"type":"array","minItems":2,"items":point(2,3)});
            }
            for key in ["knots", "weights"] {
                properties[key] = json!({"type":"array","minItems":1,"items":{"type":"number"}});
            }
            properties["control_points"]["description"] =
                json!("Requires more points than degree (default degree 3).");
            properties["knots"]["description"] = json!("Requires control_points; exactly control_points count + degree + 1 non-decreasing values.");
            properties["weights"]["description"] = json!("Requires control_points; one positive weight per control point. Sets rational=true unless overridden explicitly.");
            properties["weights"]["items"]["exclusiveMinimum"] = json!(0);
            for key in ["closed", "periodic", "rational", "planar", "linear"] {
                properties[key] = boolean.clone();
            }
            (
                vec![],
                json!({"type":"Spline","degree":2,"control_points":[[0,0],[5,10],[10,0]]}),
            )
        }
        _ => unreachable!(),
    };
    let mut required = required;
    required.insert(0, "type");
    let mut result = json!({"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":properties,"required":required,"additionalProperties":false,"examples":[example],"description":"Creation input, not serialized record properties. Type names are case-insensitive; Polyline aliases LwPolyline. Angles are degrees; coordinates and lengths use drawing units. Additional geometric constraints are checked by preflight and the builder."});
    if *canonical == "Spline" {
        result["anyOf"] = json!([{"required":["control_points"]},{"required":["fit_points"]}]);
    }
    Ok(result)
}

pub fn validate_entity(spec: &Value, path: &str) -> Result<(), String> {
    let kind = spec["type"]
        .as_str()
        .ok_or_else(|| format!("{path}/type: expected entity type string"))?;
    if let Some(canonical) = canonical_type(kind) {
        crate::schema_validation::validate_static_schema(
            canonical,
            || schema(canonical),
            spec,
            path,
        )?;
    } else {
        schema(kind).map_err(|e| format!("{path}{e}"))?;
    }
    build_entity(spec, None).map(|_| ()).map_err(|error| {
        format!(
            "{path}{}: {}",
            error["path"].as_str().unwrap_or(""),
            error["error"].as_str().unwrap_or("invalid entity")
        )
    })
}

type Parsed<T> = Result<T, Value>;

fn failure_at(code: &str, path: &str, error: impl ToString) -> Value {
    let mut result = failure(code, error);
    result["path"] = json!(path);
    result
}

fn failure(code: &str, error: impl ToString) -> Value {
    json!({"ok":false,"status":"failed","code":code,"error":error.to_string()})
}

/// Parse `[x,y]` or `[x,y,z]` without silently turning a malformed
/// coordinate into zero.
fn point_value(value: Option<&Value>, label: &str, code: &str) -> Parsed<document::types::Vector3> {
    let values = value
        .and_then(Value::as_array)
        .filter(|v| (2..=3).contains(&v.len()))
        .ok_or_else(|| failure(code, format!("{label} must be [x,y] or [x,y,z]")))?;
    let coord = |i: usize| {
        values[i]
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| failure(code, format!("{label} needs finite coordinates")))
    };
    let z = values
        .get(2)
        .map(|value| {
            value
                .as_f64()
                .filter(|v| v.is_finite())
                .ok_or_else(|| failure(code, format!("{label} needs finite coordinates")))
        })
        .transpose()?
        .unwrap_or(0.0);
    Ok(document::types::Vector3::new(coord(0)?, coord(1)?, z))
}

/// `[x,y]` or `[x,y,z]` (missing z = 0) from `req[key]`.
pub fn point_field(req: &Value, key: &str) -> Parsed<document::types::Vector3> {
    point_value(req.get(key), key, "invalid_point")
}

fn point_list_field(
    spec: &Value,
    key: &str,
    minimum: usize,
) -> Parsed<Vec<document::types::Vector3>> {
    let points = spec[key]
        .as_array()
        .filter(|points| points.len() >= minimum)
        .ok_or_else(|| {
            failure(
                "invalid_spline_points",
                format!("{key} needs at least {minimum} points"),
            )
        })?;
    points
        .iter()
        .enumerate()
        .map(|(index, point)| {
            point_value(
                Some(point),
                &format!("{key}[{index}]"),
                "invalid_spline_points",
            )
        })
        .collect()
}

fn finite_number_list_field(spec: &Value, key: &str) -> Parsed<Vec<f64>> {
    let values = spec[key]
        .as_array()
        .filter(|values| !values.is_empty())
        .ok_or_else(|| {
            failure(
                "invalid_spline_values",
                format!("{key} needs a non-empty array"),
            )
        })?;
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            value
                .as_f64()
                .filter(|value| value.is_finite())
                .ok_or_else(|| {
                    failure(
                        "invalid_spline_values",
                        format!("{key}[{index}] must be finite"),
                    )
                })
        })
        .collect()
}

pub fn deg_field(req: &Value, key: &str) -> f64 {
    req[key].as_f64().unwrap_or(0.0).to_radians()
}

/// Required finite angle in degrees, converted to radians without a default.
fn finite_angle_field(spec: &Value, key: &str) -> Parsed<f64> {
    let degrees = spec[key]
        .as_f64()
        .filter(|value| value.is_finite())
        .ok_or_else(|| failure("invalid_angle", format!("arc needs a finite {key}")))?;
    let radians = degrees.to_radians();
    radians
        .is_finite()
        .then_some(radians)
        .ok_or_else(|| failure("invalid_angle", format!("arc needs a finite {key}")))
}

fn apply_common_properties(
    spec: &Value,
    entity: &mut document::EntityType,
    document: Option<&document::Document>,
) -> Parsed<()> {
    if let Some(layer) = spec["layer"].as_str() {
        if !layer.is_empty()
            && !matches!(
                entity,
                document::EntityType::Block(_) | document::EntityType::BlockEnd(_)
            )
        {
            entity.common_mut().layer = layer.to_owned();
        }
    }
    if let Some(rgb) = spec.get("true_color").filter(|v| !v.is_null()) {
        let components = rgb
            .as_array()
            .filter(|a| a.len() == 3)
            .and_then(|a| {
                a.iter()
                    .map(|c| c.as_u64().and_then(|n| u8::try_from(n).ok()))
                    .collect::<Option<Vec<u8>>>()
            })
            .ok_or_else(|| {
                failure_at(
                    "invalid_color",
                    "/true_color",
                    "true_color must be [r, g, b] with integers 0..=255",
                )
            })?;
        entity.common_mut().color =
            document::types::Color::from_rgb(components[0], components[1], components[2]);
    } else if let Some(color_val) = spec.get("color").filter(|v| !v.is_null()) {
        if let Some(index) = color_val
            .as_f64()
            .filter(|n| n.fract() == 0.0 && (-32768.0..=32767.0).contains(n))
        {
            entity.common_mut().color = document::types::Color::from_index(index as i16);
        } else if let Some(s) = color_val.as_str() {
            if s.eq_ignore_ascii_case("ByLayer") {
                entity.common_mut().color = document::types::Color::ByLayer;
            } else if s.eq_ignore_ascii_case("ByBlock") {
                entity.common_mut().color = document::types::Color::ByBlock;
            } else {
                return Err(failure_at(
                    "invalid_color",
                    "/color",
                    format!("Unknown color string '{s}'; use ByLayer, ByBlock, ACI int, or {{\"rgb\":[r,g,b]}}"),
                ));
            }
        } else if let Some(obj) = color_val.as_object() {
            let rgb = if let Some(arr) = obj.get("rgb").and_then(Value::as_array) {
                if arr.len() == 3 {
                    arr.iter()
                        .map(|c| c.as_u64().and_then(|n| u8::try_from(n).ok()))
                        .collect::<Option<Vec<u8>>>()
                        .map(|v| (v[0], v[1], v[2]))
                } else {
                    None
                }
            } else if let Some(inner) = obj.get("Rgb").and_then(Value::as_object) {
                match (
                    inner.get("r").and_then(Value::as_u64).and_then(|n| u8::try_from(n).ok()),
                    inner.get("g").and_then(Value::as_u64).and_then(|n| u8::try_from(n).ok()),
                    inner.get("b").and_then(Value::as_u64).and_then(|n| u8::try_from(n).ok()),
                ) {
                    (Some(r), Some(g), Some(b)) => Some((r, g, b)),
                    _ => None,
                }
            } else {
                None
            };
            let (r, g, b) = rgb.ok_or_else(|| {
                failure_at(
                    "invalid_color",
                    "/color",
                    "color object must be {\"rgb\":[r,g,b]} or {\"Rgb\":{\"r\":r,\"g\":g,\"b\":b}} with 0..=255",
                )
            })?;
            entity.common_mut().color = document::types::Color::from_rgb(r, g, b);
        }
    }
    if let Some(weight) = spec["lineweight"].as_f64() {
        let (snapped, _) = Some(weight)
            .filter(|w| w.fract() == 0.0 && *w >= i16::MIN as f64 && *w <= i16::MAX as f64)
            .and_then(|w| snap_dxf_lineweight(w as i16))
            .ok_or_else(|| {
                failure_at(
                    "invalid_lineweight",
                    "/lineweight",
                    format!("lineweight must be in -3..=211 (standard DXF values: {LINEWEIGHTS:?})"),
                )
            })?;
        entity.common_mut().line_weight = document::types::LineWeight::from_value(snapped);
    }
    if let Some(linetype) = spec["linetype"].as_str().filter(|name| !name.is_empty()) {
        if !linetype.eq_ignore_ascii_case("ByLayer")
            && document.is_some_and(|document| !document.line_types.contains(linetype))
        {
            return Err(failure_at(
                "invalid_linetype",
                "/linetype",
                format!("Linetype '{linetype}' does not exist in the document"),
            ));
        }
        entity.common_mut().linetype = linetype.to_owned();
    }
    if let Some(scale) = spec.get("linetype_scale").filter(|v| !v.is_null()) {
        entity.common_mut().linetype_scale =
            scale.as_f64().filter(|s| s.is_finite() && *s > 0.0).ok_or_else(|| {
                failure_at(
                    "invalid_linetype_scale",
                    "/linetype_scale",
                    "linetype_scale must be a finite number greater than zero",
                )
            })?;
    }
    Ok(())
}

/// `justify` as the attribute-definition builder takes it; `None` is Left.
fn justify_field(spec: &Value) -> Parsed<crate::modules::draw::draw::attdef::Justify> {
    use crate::modules::draw::draw::attdef::Justify;
    match spec.get("justify") {
        None | Some(Value::Null) => Ok(Justify::Left),
        Some(value) => value.as_str().and_then(Justify::from_keyword).ok_or_else(|| {
            failure_at(
                "invalid_justify",
                "/justify",
                "justify must be one of L, A, F, C, M, R, TL, TC, TR, ML, MC, MR, BL, BC, BR",
            )
        }),
    }
}

/// Align and Fit run the baseline from `position` to `second_point`.
fn second_point_field(
    spec: &Value,
    justify: crate::modules::draw::draw::attdef::Justify,
) -> Parsed<Option<document::types::Vector3>> {
    let point = spec
        .get("second_point")
        .map(|_| point_field(spec, "second_point"))
        .transpose()?;
    if justify.two_point() && point.is_none() {
        return Err(failure_at(
            "second_point_required",
            "/second_point",
            "justify A or F needs second_point, the other end of the baseline",
        ));
    }
    Ok(point.filter(|_| justify.two_point()))
}

/// An explicit text style must exist in the current document; otherwise a
/// typo would silently fall back to the default style.
fn text_style_field(spec: &Value, document: Option<&document::Document>) -> Parsed<Option<String>> {
    let Some(style) = spec["style"].as_str().filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if document.is_some_and(|document| !document.text_styles.contains(style)) {
        return Err(failure(
            "invalid_text_style",
            format!("Text style '{style}' does not exist in the document"),
        ));
    }
    Ok(Some(style.to_owned()))
}

/// The attributes of a new Insert, built from its block's definitions the
/// way `-INSERT` builds them, with the values given by tag. Without a
/// document only the shape is checked, as for text styles; the scene then
/// fills a bare reference with the defaults.
fn insert_attributes(
    insert: &document::entities::Insert,
    values: &Value,
    document: Option<&document::Document>,
) -> Parsed<Vec<document::entities::AttributeEntity>> {
    let at = |tag: &str| format!("/attributes/{}", tag.replace('~', "~0").replace('/', "~1"));
    let object = values.as_object().ok_or_else(|| {
        failure_at(
            "invalid_attributes",
            "/attributes",
            "insert attributes map tags to text values",
        )
    })?;
    let mut given: Vec<(&str, &str)> = Vec::with_capacity(object.len());
    for (tag, value) in object {
        let value = value.as_str().ok_or_else(|| {
            failure_at("invalid_attributes", &at(tag), "attribute values are text")
        })?;
        if given.iter().any(|(seen, _)| seen.eq_ignore_ascii_case(tag)) {
            return Err(failure_at(
                "invalid_attributes",
                &at(tag),
                format!("attribute tag '{tag}' is given twice"),
            ));
        }
        given.push((tag, value));
    }
    let Some(document) = document else {
        return Ok(Vec::new());
    };
    let block = &insert.block_name;
    for (tag, _) in &given {
        let definition = document
            .entities_in_block(block)
            .find_map(|entity| match entity {
                document::EntityType::AttributeDefinition(definition)
                    if definition.tag.eq_ignore_ascii_case(tag) =>
                {
                    Some(definition)
                }
                _ => None,
            })
            .ok_or_else(|| {
                failure_at(
                    "unknown_attribute_tag",
                    &at(tag),
                    format!("block '{block}' defines no attribute tagged '{tag}'"),
                )
            })?;
        if definition.is_constant() {
            return Err(failure_at(
                "constant_attribute",
                &at(tag),
                format!("attribute '{tag}' of block '{block}' is constant"),
            ));
        }
    }
    Ok(crate::scene::Scene::attributes_from_definitions(
        document,
        insert,
        |definition| {
            given
                .iter()
                .find(|(tag, _)| tag.eq_ignore_ascii_case(&definition.tag))
                .map(|(_, value)| (*value).to_owned())
        },
    ))
}

/// One `entities` array entry → a real entity. Geometry validation happens
/// here so a bad definition aborts the whole batch before anything commits.
pub fn build_entity(
    spec: &Value,
    document: Option<&document::Document>,
) -> Parsed<document::EntityType> {
    use document::entities::*;
    use document::types::Vector3;
    let kind = spec["type"].as_str().unwrap_or("").to_ascii_uppercase();
    // Preserve the public unknown-field error while deriving allowed keys from
    // the published contract, rather than maintaining another field list.
    if let (Some(object), Ok(schema)) = (spec.as_object(), schema(&kind)) {
        for field in object.keys() {
            if schema["properties"].get(field).is_none() {
                return Err(failure(
                    "unknown_entity_field",
                    format!("Unknown field '{field}' for {kind} entity"),
                ));
            }
        }
    }
    let entity = match kind.as_str() {
        "LINE" => {
            let mut line = Line::from_points(point_field(spec, "start")?, point_field(spec, "end")?);
            if let Some(t) = spec["thickness"].as_f64() {
                line.thickness = t;
            }
            EntityType::Line(line)
        }
        "CIRCLE" => {
            let radius = spec["radius"]
                .as_f64()
                .filter(|r| r.is_finite() && *r >= 0.0)
                .ok_or_else(|| failure("invalid_radius", "circle needs a finite radius >= 0"))?;
            EntityType::Circle(Circle::from_center_radius(point_field(spec, "center")?, radius))
        }
        "ARC" => {
            let radius = spec["radius"]
                .as_f64()
                .filter(|r| r.is_finite() && *r > 0.0)
                .ok_or_else(|| failure("invalid_radius", "arc needs a finite radius > 0"))?;
            let arc = Arc::from_center_radius_angles(
                point_field(spec, "center")?,
                radius,
                finite_angle_field(spec, "start_angle_deg")?,
                finite_angle_field(spec, "end_angle_deg")?,
            );
            if !arc.sweep_angle().is_finite() || arc.sweep_angle() <= 0.0 {
                return Err(failure_at(
                    "invalid_sweep", "/end_angle_deg",
                    "arc start_angle_deg and end_angle_deg must define a finite non-zero sweep",
                ));
            }
            EntityType::Arc(arc)
        }
        "SPLINE" => {
            let control_points = if spec.get("control_points").is_some() {
                point_list_field(spec, "control_points", 2)?
            } else {
                Vec::new()
            };
            let fit_points = if spec.get("fit_points").is_some() {
                point_list_field(spec, "fit_points", 2)?
            } else {
                Vec::new()
            };
            if control_points.is_empty() && fit_points.is_empty() {
                return Err(failure(
                    "invalid_spline_points",
                    "spline needs control_points or fit_points (at least 2 points)",
                ));
            }
            let degree = match spec.get("degree") {
                None | Some(Value::Null) => 3,
                Some(value) => value
                    .as_f64()
                    .filter(|degree| degree.fract() == 0.0 && (1.0..=10.0).contains(degree))
                    .ok_or_else(|| {
                        failure("invalid_spline_values", "degree must be an integer 1..10")
                    })? as i32,
            };
            let count = control_points.len();
            if count > 0 && count <= degree as usize {
                return Err(failure_at(
                    "invalid_spline_values", "/control_points",
                    format!("a degree {degree} spline needs more than {degree} control_points"),
                ));
            }
            let mut spline = if control_points.is_empty() {
                let mut spline = Spline::from_fit_points(fit_points.clone());
                spline.degree = degree;
                spline
            } else {
                Spline::from_control_points(degree, control_points)
            };
            if !fit_points.is_empty() {
                spline.fit_points = fit_points;
            }
            if spec.get("knots").is_some() {
                if spline.control_points.is_empty() {
                    return Err(failure(
                        "invalid_spline_values",
                        "spline knots require control_points",
                    ));
                }
                let knots = finite_number_list_field(spec, "knots")?;
                if knots.len() != count + degree as usize + 1
                    || knots.windows(2).any(|pair| pair[1] < pair[0])
                {
                    return Err(failure_at(
                        "invalid_spline_values", "/knots",
                        format!(
                            "knots must be {} non-decreasing values (control_points + degree + 1)",
                            count + degree as usize + 1
                        ),
                    ));
                }
                spline.knots = knots;
            }
            if spec.get("weights").is_some() {
                if spline.control_points.is_empty() {
                    return Err(failure(
                        "invalid_spline_values",
                        "spline weights require control_points",
                    ));
                }
                let weights = finite_number_list_field(spec, "weights")?;
                if weights.len() != count || weights.iter().any(|weight| *weight <= 0.0) {
                    return Err(failure_at(
                        "invalid_spline_values", "/weights",
                        format!("weights must be {count} positive values, one per control point"),
                    ));
                }
                spline.weights = weights;
                spline.flags.rational = true;
            }
            if let Some(value) = spec["closed"].as_bool() {
                spline.flags.closed = value;
            }
            if let Some(value) = spec["periodic"].as_bool() {
                spline.flags.periodic = value;
            }
            if let Some(value) = spec["rational"].as_bool() {
                spline.flags.rational = value;
            }
            if let Some(value) = spec["planar"].as_bool() {
                spline.flags.planar = value;
            }
            if let Some(value) = spec["linear"].as_bool() {
                spline.flags.linear = value;
            }
            EntityType::Spline(Box::new(spline))
        }
        "LWPOLYLINE" | "POLYLINE" => {
            let vertices = spec["vertices"]
                .as_array()
                .filter(|v| v.len() >= 2)
                .ok_or_else(|| failure("invalid_vertices", "polyline needs vertices:[[x,y],…]"))?;
            let mut pline = LwPolyline::new();
            for (idx, point) in vertices.iter().enumerate() {
                let (x, y, bulge) = if let Some(obj) = point.as_object() {
                    let x = obj
                        .get("x")
                        .and_then(Value::as_f64)
                        .filter(|v| v.is_finite())
                        .ok_or_else(|| {
                            failure_at(
                                "invalid_vertices",
                                &format!("/vertices/{idx}/x"),
                                "polyline vertex object requires finite x",
                            )
                        })?;
                    let y = obj
                        .get("y")
                        .and_then(Value::as_f64)
                        .filter(|v| v.is_finite())
                        .ok_or_else(|| {
                            failure_at(
                                "invalid_vertices",
                                &format!("/vertices/{idx}/y"),
                                "polyline vertex object requires finite y",
                            )
                        })?;
                    let bulge = match obj.get("bulge") {
                        None | Some(Value::Null) => 0.0,
                        Some(v) => v.as_f64().filter(|b| b.is_finite()).ok_or_else(|| {
                            failure_at(
                                "invalid_vertices",
                                &format!("/vertices/{idx}/bulge"),
                                "polyline vertex bulge must be a finite number",
                            )
                        })?,
                    };
                    (x, y, bulge)
                } else {
                    let x = point[0].as_f64().filter(|v| v.is_finite()).ok_or_else(|| {
                        failure("invalid_vertices", "polyline vertices must be finite [x,y]")
                    })?;
                    let y = point[1].as_f64().filter(|v| v.is_finite()).ok_or_else(|| {
                        failure("invalid_vertices", "polyline vertices must be finite [x,y]")
                    })?;
                    (x, y, 0.0)
                };
                pline.add_point(document::types::Vector2::new(x, y));
                if bulge != 0.0 {
                    if let Some(v) = pline.vertices.last_mut() {
                        v.bulge = bulge;
                    }
                }
            }
            if let Some(bulges_val) = spec.get("bulges").filter(|v| !v.is_null()) {
                let bulges = bulges_val.as_array().ok_or_else(|| {
                    failure_at("invalid_bulges", "/bulges", "bulges must be an array of numbers")
                })?;
                if bulges.len() > pline.vertices.len() {
                    return Err(failure_at(
                        "invalid_bulges",
                        "/bulges",
                        "bulges cannot have more entries than vertices",
                    ));
                }
                for (idx, bval) in bulges.iter().enumerate() {
                    let b = bval.as_f64().filter(|v| v.is_finite()).ok_or_else(|| {
                        failure_at(
                            "invalid_bulges",
                            &format!("/bulges/{idx}"),
                            "bulges entries must be finite numbers",
                        )
                    })?;
                    pline.vertices[idx].bulge = b;
                }
            }
            if spec["closed"].as_bool().unwrap_or(false) {
                pline.close();
            }
            if let Some(width) = spec["constant_width"].as_f64() {
                pline.constant_width = width;
            }
            EntityType::LwPolyline(pline)
        }
        "POINT" => EntityType::Point(Point::at(point_field(spec, "location")?)),
        "TEXT" => {
            let value = spec["value"].as_str().unwrap_or("");
            if value.is_empty() {
                return Err(failure("invalid_text", "text needs a non-empty value"));
            }
            let mut text = Text::with_value(value, point_field(spec, "position")?)
                .with_height(spec["height"].as_f64().unwrap_or(2.5).abs().max(1e-6))
                .with_rotation(deg_field(spec, "rotation_deg"));
            if let Some(style) = text_style_field(spec, document)? {
                text.style = style;
            }
            let justify = justify_field(spec)?;
            let second = second_point_field(spec, justify)?;
            let (h, v) = justify.alignment();
            use document::entities::attribute_definition::{
                HorizontalAlignment as AH, VerticalAlignment as AV,
            };
            text.horizontal_alignment = match h {
                AH::Left => TextHorizontalAlignment::Left,
                AH::Center => TextHorizontalAlignment::Center,
                AH::Right => TextHorizontalAlignment::Right,
                AH::Aligned => TextHorizontalAlignment::Aligned,
                AH::Middle => TextHorizontalAlignment::Middle,
                AH::Fit => TextHorizontalAlignment::Fit,
            };
            text.vertical_alignment = match v {
                AV::Baseline => TextVerticalAlignment::Baseline,
                AV::Bottom => TextVerticalAlignment::Bottom,
                AV::Middle => TextVerticalAlignment::Middle,
                AV::Top => TextVerticalAlignment::Top,
            };
            // Except Left, the given point is where the justification puts
            // the text; Align and Fit run from it to second_point.
            text.alignment_point = second;
            if let Some(end) = second {
                text.rotation =
                    (end.y - text.insertion_point.y).atan2(end.x - text.insertion_point.x);
            }
            crate::entities::text::sync_text_alignment_point(&mut text);
            EntityType::Text(Box::new(text))
        }
        "MTEXT" => {
            let raw_value = spec["value"].as_str().unwrap_or("");
            if raw_value.is_empty() {
                return Err(failure("invalid_text", "mtext needs a non-empty value"));
            }
            let value = raw_value.replace("\r\n", "\\P").replace('\n', "\\P");
            let mut mtext = MText::with_value(value, point_field(spec, "position")?)
                .with_height(spec["height"].as_f64().unwrap_or(2.5).abs().max(1e-6));
            mtext.rectangle_width = spec["width"].as_f64().filter(|w| *w > 0.0).unwrap_or(0.0);
            if let Some(att_str) = spec["attachment"]
                .as_str()
                .or_else(|| spec["justify"].as_str())
                .filter(|s| !s.trim().is_empty())
            {
                use document::entities::AttachmentPoint;
                let normalized: String = att_str
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .map(|c| c.to_ascii_uppercase())
                    .collect();
                mtext.attachment_point = match normalized.as_str() {
                    "TOPLEFT" | "TL" | "L" | "LEFT" => AttachmentPoint::TopLeft,
                    "TOPCENTER" | "TC" | "C" | "CENTER" => AttachmentPoint::TopCenter,
                    "TOPRIGHT" | "TR" | "R" | "RIGHT" => AttachmentPoint::TopRight,
                    "MIDDLELEFT" | "ML" => AttachmentPoint::MiddleLeft,
                    "MIDDLECENTER" | "MC" | "M" | "MIDDLE" => AttachmentPoint::MiddleCenter,
                    "MIDDLERIGHT" | "MR" => AttachmentPoint::MiddleRight,
                    "BOTTOMLEFT" | "BL" => AttachmentPoint::BottomLeft,
                    "BOTTOMCENTER" | "BC" => AttachmentPoint::BottomCenter,
                    "BOTTOMRIGHT" | "BR" => AttachmentPoint::BottomRight,
                    _ => {
                        return Err(failure_at(
                            "invalid_attachment",
                            "/attachment",
                            format!("Unknown MText attachment '{att_str}'; use TopLeft..BottomRight or TL..BR"),
                        ));
                    }
                };
            }
            mtext.rotation = deg_field(spec, "rotation_deg");
            if let Some(style) = text_style_field(spec, document)? {
                mtext.style = style;
            }
            EntityType::MText(Box::new(mtext))
        }
        "INSERT" => {
            let block = spec["block"].as_str().unwrap_or("");
            if block.is_empty() {
                return Err(failure("block_required", "insert needs a block name"));
            }
            let mut insert = Insert::new(block, point_field(spec, "position")?)
                .with_rotation(deg_field(spec, "rotation_deg"));
            match &spec["scale"] {
                Value::Number(factor) => {
                    let factor = factor.as_f64().filter(|f| *f != 0.0).ok_or_else(|| {
                        failure("invalid_scale", "insert scale must be nonzero")
                    })?;
                    insert = insert.with_uniform_scale(factor);
                }
                Value::Array(factors) if factors.len() == 3 => {
                    let axis = |i: usize| {
                        factors[i].as_f64().filter(|f| *f != 0.0).ok_or_else(|| {
                            failure("invalid_scale", "insert scale components must be nonzero")
                        })
                    };
                    insert = insert.with_scale(axis(0)?, axis(1)?, axis(2)?);
                }
                _ => {}
            }
            if let Some(values) = spec.get("attributes") {
                insert.attributes = insert_attributes(&insert, values, document)?;
            }
            EntityType::Insert(Box::new(insert))
        }
        "SOLID" => {
            let raw_corners = spec["corners"]
                .as_array()
                .filter(|v| (3..=4).contains(&v.len()))
                .ok_or_else(|| failure("invalid_corners", "solid needs 3 or 4 corners"))?;
            let corners: Vec<Vector3> = raw_corners
                .iter()
                .enumerate()
                .map(|(index, value)| {
                    if value.as_array().is_none_or(|values| values.len() != 3) {
                        return Err(failure(
                            "invalid_corners",
                            format!("corners[{index}] must be [x,y,z]"),
                        ));
                    }
                    point_value(
                        Some(value),
                        &format!("corners[{index}]"),
                        "invalid_corners",
                    )
                })
                .collect::<Parsed<_>>()?;
            let solid = match corners.as_slice() {
                [first, second, third] => Solid::triangle(*first, *second, *third),
                [first, second, third, fourth] => Solid::new(*first, *second, *third, *fourth),
                _ => unreachable!("corner count was validated above"),
            };
            EntityType::Solid(Box::new(solid))
        }
        "HATCH" => {
            let boundary = spec["boundary"]
                .as_array()
                .filter(|v| v.len() >= 3)
                .ok_or_else(|| failure("invalid_boundary", "hatch needs boundary:[[x,y],…] (>= 3 points)"))?;
            let mut vertices = Vec::with_capacity(boundary.len());
            for point in boundary {
                let x = point[0].as_f64().filter(|v| v.is_finite()).ok_or_else(|| {
                    failure("invalid_boundary", "hatch boundary must be finite [x,y]")
                })?;
                let y = point[1].as_f64().filter(|v| v.is_finite()).ok_or_else(|| {
                    failure("invalid_boundary", "hatch boundary must be finite [x,y]")
                })?;
                vertices.push(document::types::Vector2::new(x, y));
            }
            let mut hatch = Hatch::new();
            if spec["solid"].as_bool().unwrap_or(false) {
                hatch.is_solid = true;
            } else {
                use crate::display::hatch_patterns;
                let name = spec["pattern"].as_str().unwrap_or("ANSI31");
                let entry = hatch_patterns::find(name).ok_or_else(|| {
                    failure_at(
                        "invalid_pattern",
                        "/pattern",
                        format!("unknown hatch pattern '{name}'; use a catalog pattern name"),
                    )
                })?;
                hatch.pattern_scale = spec["pattern_scale"]
                    .as_f64()
                    .or_else(|| spec["scale"].as_f64())
                    .unwrap_or(1.0)
                    .abs()
                    .max(1e-6);
                hatch.pattern_angle = if spec.get("pattern_angle_deg").and_then(Value::as_f64).is_some() {
                    deg_field(spec, "pattern_angle_deg")
                } else {
                    deg_field(spec, "angle_deg")
                };
                // A drawing stores the pattern as its lines, already scaled
                // and turned; readers draw from them, not from the name. Build
                // them the way the Properties palette does when a pattern is
                // chosen there.
                let mut pattern = hatch_patterns::build_dxf_pattern(entry);
                crate::entities::hatch::scale_pattern_geometry(&mut pattern, hatch.pattern_scale);
                crate::entities::hatch::rotate_pattern_geometry(&mut pattern, hatch.pattern_angle);
                let origin = hatch.pattern_origin();
                crate::entities::hatch::translate_pattern_geometry(&mut pattern, origin.x, origin.y);
                hatch.pattern = pattern;
                hatch.is_solid = matches!(
                    entry.gpu,
                    crate::display::hatch_model::HatchPattern::Solid
                );
            }
            let mut path = BoundaryPath::external();
            path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(vertices, true)));
            hatch.paths.push(path);
            if let Some(islands) = spec["islands"].as_array() {
                for (island_idx, loop_val) in islands.iter().enumerate() {
                    let loop_pts = loop_val.as_array().filter(|v| v.len() >= 3).ok_or_else(|| {
                        failure_at(
                            "invalid_islands",
                            &format!("/islands/{island_idx}"),
                            "each hatch island loop needs at least 3 [x,y] points",
                        )
                    })?;
                    let mut island_verts = Vec::with_capacity(loop_pts.len());
                    for (pt_idx, pt) in loop_pts.iter().enumerate() {
                        let x = pt[0].as_f64().filter(|v| v.is_finite()).ok_or_else(|| {
                            failure_at(
                                "invalid_islands",
                                &format!("/islands/{island_idx}/{pt_idx}"),
                                "hatch island points must be finite [x,y]",
                            )
                        })?;
                        let y = pt[1].as_f64().filter(|v| v.is_finite()).ok_or_else(|| {
                            failure_at(
                                "invalid_islands",
                                &format!("/islands/{island_idx}/{pt_idx}"),
                                "hatch island points must be finite [x,y]",
                            )
                        })?;
                        island_verts.push(document::types::Vector2::new(x, y));
                    }
                    let mut hole = BoundaryPath::new();
                    hole.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(island_verts, true)));
                    hatch.paths.push(hole);
                }
            }
            EntityType::Hatch(Box::new(hatch))
        }
        "ATTDEF" => {
            use crate::modules::draw::draw::attdef::{self as attdef, AttdefSpec};
            let tag = spec["tag"].as_str().unwrap_or("").trim();
            if tag.is_empty() || tag.contains(char::is_whitespace) {
                return Err(failure_at(
                    "invalid_tag",
                    "/tag",
                    "attribute tag needs a nonempty value without spaces",
                ));
            }
            let flag = |key: &str, bit: u8| if spec[key].as_bool() == Some(true) { bit } else { 0 };
            let justify = justify_field(spec)?;
            let second = second_point_field(spec, justify)?;
            let to_dvec = |p: Vector3| glam::DVec3::new(p.x, p.y, p.z);
            let attdef_spec = AttdefSpec {
                aflags: flag("invisible", attdef::AFLAG_INVISIBLE)
                    | flag("constant", attdef::AFLAG_CONSTANT)
                    | flag("verify", attdef::AFLAG_VERIFY)
                    | flag("preset", attdef::AFLAG_PRESET)
                    | flag("lock_position", attdef::AFLAG_LOCK),
                annotative: false,
                tag: tag.to_owned(),
                prompt: spec["prompt"].as_str().unwrap_or("").to_owned(),
                value: spec["default"].as_str().unwrap_or("").to_owned(),
                justify,
                style: text_style_field(spec, document)?.unwrap_or_else(|| "Standard".to_owned()),
                height: spec["height"].as_f64().unwrap_or(2.5).abs().max(1e-6),
                rotation: deg_field(spec, "rotation_deg"),
                width_factor: 1.0,
                oblique_angle: 0.0,
                boundary_width: 0.0,
                line_spacing: 1.0,
                field: None,
            };
            attdef::build(
                &attdef_spec,
                crate::entities::transform::WorkingPlane::default(),
                to_dvec(point_field(spec, "position")?),
                second.map(to_dvec),
            )
        }
        "REGION" => region_from_loops(spec)?,
        "POLYFACEMESH" => polyface_from_spec(spec)?,
        "FACE3D" => {
            let raw_corners = spec["corners"]
                .as_array()
                .filter(|v| (3..=4).contains(&v.len()))
                .ok_or_else(|| failure("invalid_corners", "3D face needs 3 or 4 corners"))?;
            let corners: Vec<Vector3> = raw_corners
                .iter()
                .enumerate()
                .map(|(index, value)| {
                    if value.as_array().is_none_or(|values| values.len() != 3) {
                        return Err(failure(
                            "invalid_corners",
                            format!("corners[{index}] must be [x,y,z]"),
                        ));
                    }
                    point_value(Some(value), &format!("corners[{index}]"), "invalid_corners")
                })
                .collect::<Parsed<_>>()?;
            let face = match corners.as_slice() {
                [first, second, third] => document::entities::Face3D::new(*first, *second, *third, *third),
                [first, second, third, fourth] => document::entities::Face3D::new(*first, *second, *third, *fourth),
                _ => unreachable!("corner count was validated above"),
            };
            EntityType::Face3D(Box::new(face))
        }
        "TABLE" => {
            let pos = point_field(spec, "position")?;
            let rows_val = spec["rows"]
                .as_array()
                .filter(|r| !r.is_empty())
                .ok_or_else(|| failure_at("invalid_rows", "/rows", "Table needs a non-empty rows array"))?;
            let mut grid: Vec<Vec<String>> = Vec::with_capacity(rows_val.len());
            let mut col_count = 0usize;
            for (r_idx, row_v) in rows_val.iter().enumerate() {
                let cols = row_v.as_array().filter(|c| !c.is_empty()).ok_or_else(|| {
                    failure_at(
                        "invalid_rows",
                        &format!("/rows/{r_idx}"),
                        "Each table row must be a non-empty array of cell values",
                    )
                })?;
                col_count = col_count.max(cols.len());
                let row_strings = cols
                    .iter()
                    .map(|cell| match cell {
                        Value::String(s) => s.clone(),
                        Value::Number(n) => n.to_string(),
                        Value::Bool(b) => b.to_string(),
                        Value::Null => String::new(),
                        other => other.to_string(),
                    })
                    .collect();
                grid.push(row_strings);
            }
            let default_col_w = spec["column_width"]
                .as_f64()
                .filter(|w| w.is_finite() && *w > 0.0)
                .unwrap_or(30.0);
            let default_row_h = spec["row_height"]
                .as_f64()
                .filter(|h| h.is_finite() && *h > 0.0)
                .unwrap_or(8.0);
            let col_widths = spec.get("column_widths").and_then(Value::as_array);
            let row_heights = spec.get("row_heights").and_then(Value::as_array);

            let mut table = document::entities::TableBuilder::new(grid.len(), col_count)
                .at(pos)
                .build();
            for (c, col) in table.columns.iter_mut().enumerate() {
                col.width = col_widths
                    .and_then(|arr| arr.get(c))
                    .and_then(Value::as_f64)
                    .filter(|w| w.is_finite() && *w > 0.0)
                    .unwrap_or(default_col_w);
            }
            for (r, row) in table.rows.iter_mut().enumerate() {
                row.height = row_heights
                    .and_then(|arr| arr.get(r))
                    .and_then(Value::as_f64)
                    .filter(|h| h.is_finite() && *h > 0.0)
                    .unwrap_or(default_row_h);
            }
            for (r, row_strings) in grid.iter().enumerate() {
                for (c, text) in row_strings.iter().enumerate() {
                    table.set_cell_text(r, c, text);
                }
            }
            EntityType::Table(Box::new(table))
        }
        "MLEADER" | "MULTILEADER" => {
            let raw_pts = spec["points"]
                .as_array()
                .filter(|v| v.len() >= 2)
                .ok_or_else(|| {
                    failure_at(
                        "invalid_points",
                        "/points",
                        "MLeader needs at least 2 points ([arrowhead, ..., elbow])",
                    )
                })?;
            let pts: Vec<Vector3> = raw_pts
                .iter()
                .enumerate()
                .map(|(idx, v)| point_value(Some(v), &format!("points[{idx}]"), "invalid_points"))
                .collect::<Parsed<_>>()?;
            let text = spec["text"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| failure_at("invalid_text", "/text", "MLeader needs non-empty text"))?;

            let arrow_pt = pts[0];
            let elbow_pt = *pts.last().expect("validated len >= 2");
            let leader_vertices = pts[..pts.len() - 1].to_vec();
            let mut ml = MultiLeader::with_text(text, elbow_pt, leader_vertices);
            if let Some(style_name) = spec["style"].as_str().filter(|s| !s.trim().is_empty()) {
                if let Some(doc) = document {
                    let found = doc
                        .objects
                        .values()
                        .find_map(|obj| match obj {
                            document::objects::ObjectType::MultiLeaderStyle(st)
                                if st.name.eq_ignore_ascii_case(style_name.trim()) =>
                            {
                                Some(st)
                            }
                            _ => None,
                        });
                    if let Some(st) = found {
                        crate::scene::annotative::apply_mleader_style(&mut ml, st);
                    } else {
                        return Err(failure_at(
                            "invalid_mleader_style",
                            "/style",
                            format!("Unknown MLeaderStyle '{style_name}'"),
                        ));
                    }
                }
            } else {
                ml.text_height = 2.5;
                ml.context.text_height = 2.5;
                ml.arrowhead_size = 2.5;
                ml.context.arrowhead_size = 2.5;
                ml.dogleg_length = 2.5;
            }
            if let Some(th) = spec["text_height"].as_f64().filter(|v| v.is_finite() && *v > 0.0) {
                ml.text_height = th;
            }
            if let Some(ah) = spec["arrowhead_size"].as_f64().filter(|v| v.is_finite() && *v >= 0.0) {
                ml.arrowhead_size = ah;
            }
            if let Some(dl) = spec["dogleg_length"].as_f64().filter(|v| v.is_finite() && *v >= 0.0) {
                ml.dogleg_length = dl;
            }
            if let Some(lg) = spec["landing_gap"].as_f64().filter(|v| v.is_finite() && *v >= 0.0) {
                ml.context.landing_gap = lg;
            }
            let display_scale = spec["scale"]
                .as_f64()
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(1.0);
            let landing_distance = ml.dogleg_length * display_scale;
            let landing_gap = ml.context.landing_gap * display_scale;
            ml.context.scale_factor = display_scale;
            ml.context.text_height = ml.text_height * display_scale;
            ml.context.arrowhead_size = ml.arrowhead_size * display_scale;
            ml.context.landing_gap = landing_gap;

            let to_right = elbow_pt.x >= arrow_pt.x;
            let sign = if to_right { 1.0 } else { -1.0 };
            crate::entities::multileader::set_mleader_text_side(&mut ml, to_right);
            ml.context.text_rotation = 0.0;
            ml.context.text_direction = Vector3::new(1.0, 0.0, 0.0);
            if let Some(root) = ml.context.leader_roots.first_mut() {
                root.direction = Vector3::new(sign, 0.0, 0.0);
                root.connection_point = elbow_pt;
                root.landing_distance = landing_distance;
            }
            let top = crate::entities::multileader::text_top_offset(&ml);
            let text_location = Vector3::new(
                elbow_pt.x + sign * (landing_distance + landing_gap),
                elbow_pt.y + top,
                elbow_pt.z,
            );
            let base = Vector3::new(
                elbow_pt.x + sign * landing_distance,
                elbow_pt.y,
                elbow_pt.z,
            );
            ml.context.text_location = text_location;
            ml.context.content_base_point = base;
            ml.context.word_break = false;
            crate::entities::multileader::end_leaders_at_connection(&mut ml);
            if let Some(doc) = document {
                crate::entities::multileader_text::settle(&mut ml, doc);
            }
            EntityType::MultiLeader(Box::new(ml))
        }
        other => {
            return Err(failure(
                "unknown_entity_type",
                format!(
                    "Unknown entity type '{other}'. Supported: Line, Circle, Arc, Spline, LwPolyline, Point, Text, MText, Insert, Solid, Hatch, AttDef, Region, PolyfaceMesh, Face3D, Table"
                ),
            ))
        }
    };
    let mut entity = entity;
    apply_common_properties(spec, &mut entity, document)?;
    // A polyface's vertices and faces carry their own layer, color and lineweight:
    // give them the mesh's so the whole entity lands on the requested layer.
    if let document::EntityType::PolyfaceMesh(mesh) = &mut entity {
        let (layer, color, weight) = (mesh.common.layer.clone(), mesh.common.color, mesh.common.line_weight);
        for vertex in &mut mesh.vertices {
            vertex.common.layer = layer.clone();
            vertex.common.color = color;
            vertex.common.line_weight = weight;
        }
        for face in &mut mesh.faces {
            face.common.layer = layer.clone();
            face.common.color = color;
            face.common.line_weight = weight;
        }
    }
    if let Some(canonical) = canonical_type(&kind) {
        crate::schema_validation::validate_static_schema(
            canonical,
            || schema(canonical),
            spec,
            "",
        )
        .map_err(|error| failure("invalid_entity_definition", error))?;
    } else {
        let contract =
            schema(&kind).map_err(|error| failure("invalid_entity_definition", error))?;
        crate::schema_validation::validate_shape(&contract, spec, "")
            .map_err(|error| failure("invalid_entity_definition", error))?;
    }
    Ok(entity)
}

/// A polyface mesh from `vertices:[[x,y,z],…]` and `faces:[[i,j,k],…]` (0-based
/// indices; three corners make a triangle, four a quad). Polyface vertex
/// numbers are 16-bit, so one mesh holds at most 32767 vertices.
fn polyface_from_spec(spec: &Value) -> Parsed<document::EntityType> {
    use document::entities::{PolyfaceFace, PolyfaceMesh, PolyfaceVertex};
    const MAX_VERTICES: usize = i16::MAX as usize;
    let invalid = |path: &str, error: String| failure_at("invalid_polyface_mesh", path, error);
    let points = point_list_field(spec, "vertices", 3).map_err(|_| {
        invalid("/vertices", "polyface mesh needs at least 3 finite [x,y,z] vertices".to_owned())
    })?;
    if points.len() > MAX_VERTICES {
        return Err(invalid(
            "/vertices",
            format!("a polyface mesh holds at most {MAX_VERTICES} vertices; split the surface across several meshes"),
        ));
    }
    let faces = spec["faces"]
        .as_array()
        .filter(|faces| !faces.is_empty())
        .ok_or_else(|| invalid("/faces", "polyface mesh needs faces:[[i,j,k],…]".to_owned()))?;
    let mut mesh = PolyfaceMesh::new();
    let ids: Vec<i16> = points
        .iter()
        .map(|p| mesh.add_vertex(PolyfaceVertex::new(document::types::Vector3::new(p.x, p.y, p.z))))
        .collect();
    for (n, face) in faces.iter().enumerate() {
        let path = format!("/faces/{n}");
        let corners = face
            .as_array()
            .ok_or_else(|| invalid(&path, format!("faces[{n}] must be a list of vertex indices")))?;
        let mut corner_ids = Vec::with_capacity(4);
        for corner in corners {
            let index = corner
                .as_u64()
                .filter(|index| (*index as usize) < ids.len())
                .ok_or_else(|| {
                    invalid(&path, format!("faces[{n}] references a vertex outside 0..{}", ids.len()))
                })?;
            corner_ids.push(ids[index as usize]);
        }
        match corner_ids.len() {
            3 => {
                mesh.add_face(PolyfaceFace::triangle(corner_ids[0], corner_ids[1], corner_ids[2]));
            }
            4 => {
                mesh.add_quad(corner_ids[0], corner_ids[1], corner_ids[2], corner_ids[3]);
            }
            _ => return Err(invalid(&path, format!("faces[{n}] needs 3 or 4 vertex indices"))),
        }
    }
    Ok(document::EntityType::PolyfaceMesh(Box::new(mesh)))
}

/// A REGION bounded by closed vertex loops, built by the geometry kernel the
/// way the REGION command builds one from closed polylines: the first loop
/// is the outer boundary, the others holes.
fn region_from_loops(spec: &Value) -> Parsed<document::EntityType> {
    let invalid = |error: &str| failure_at("invalid_region", "/loops", error);
    let loops = spec["loops"]
        .as_array()
        .filter(|loops| !loops.is_empty())
        .ok_or_else(|| invalid("region needs loops:[[[x,y],…],…]"))?;
    let mut plane = None;
    let mut curves = Vec::with_capacity(loops.len());
    for (index, vertices) in loops.iter().enumerate() {
        let points = point_list_field(&json!({ "loop": vertices }), "loop", 3)
            .map_err(|_| invalid(&format!("loops[{index}] needs at least 3 finite points")))?;
        let mut pline = document::entities::LwPolyline::new();
        pline.elevation = points[0].z;
        for point in &points {
            pline.add_point(document::types::Vector2::new(point.x, point.y));
        }
        pline.close();
        let Some((loop_plane, mut pieces, true)) =
            crate::scene::model::presspull_model::profile_geometry(
                &document::EntityType::LwPolyline(pline),
            )
        else {
            return Err(invalid(&format!(
                "loops[{index}] is not a closed planar boundary"
            )));
        };
        plane.get_or_insert(loop_plane);
        curves.append(&mut pieces);
    }
    let plane = plane.expect("at least one loop");
    let body = ocs_solid::model::planar_region(plane, &curves).ok_or_else(|| {
        invalid("the loops do not bound a region (self-intersecting, or a hole outside the boundary)")
    })?;
    let sat = crate::scene::convert::acis_export::solid_to_sat(&body)
        .ok_or_else(|| invalid("the region could not be encoded as ACIS"))?;
    let mut region = document::entities::Region::new();
    region.point_of_reference =
        document::types::Vector3::new(plane.origin[0], plane.origin[1], plane.origin[2]);
    region.wires = crate::scene::model::solid_model::edge_wires(&body);
    region.set_sat_document(&sat);
    Ok(document::EntityType::Region(Box::new(region)))
}
