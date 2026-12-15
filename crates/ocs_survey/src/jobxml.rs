//! The reduced points of a Trimble JobXML (`.jxl`) file.
//!
//! A JobXML file holds the job's field book (`FieldBook`: one
//! `PointRecord` per stored observation, in the order they were stored)
//! and, when exported with them, the controller's reductions
//! (`Reductions`: one `Point` per point name, with the grid coordinates
//! the controller settled on). The reductions are what the surveyor sees
//! on the controller, so they are what is read here; each one links to
//! its field book record by `ID`, which gives its method, precision and
//! time.
//!
//! Deleted points: the controller keeps a deleted observation in the field
//! book with `<Deleted>true</Deleted>` and leaves it out of the reductions.
//! The reader does the same, and also leaves out a reduction whose record
//! is marked deleted.

use crate::model::{Attribute, Feature, PointSource, Precision, SurveyJob, SurveyPoint};
use roxmltree::Node;
use std::collections::HashMap;

mod raw;
pub use raw::read_observations;

/// Why a file could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// Not well-formed XML, or nested too deeply to parse safely.
    Xml(String),
    /// Well-formed, but not a JobXML file (no `JOBFile` root).
    NotJobXml,
    /// A JobXML file exported without its reductions.
    NoReductions,
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReadError::Xml(e) => write!(f, "not a readable XML file: {e}"),
            ReadError::NotJobXml => write!(f, "not a JobXML file (no JOBFile element)"),
            ReadError::NoReductions => write!(
                f,
                "the JobXML file has no reduced points (export it with reductions)"
            ),
        }
    }
}

impl std::error::Error for ReadError {}

/// The deepest element nesting accepted. JobXML nests about seven deep;
/// roxmltree recurses once per level, so a hostile file nested thousands
/// deep would overflow the stack (see `ocs_base::xml_depth`).
const MAX_DEPTH: usize = 64;

/// The reduced points of the JobXML text `text`, in measurement order.
pub fn read(text: &str) -> Result<SurveyJob, ReadError> {
    if !within_depth(text, MAX_DEPTH) {
        return Err(ReadError::Xml(format!(
            "elements nested deeper than {MAX_DEPTH}"
        )));
    }
    let doc = roxmltree::Document::parse(text).map_err(|e| ReadError::Xml(e.to_string()))?;
    let root = doc.root_element();
    if root.tag_name().name() != "JOBFile" {
        return Err(ReadError::NotJobXml);
    }
    let records: Vec<Node> = child(root, "FieldBook")
        .map(|fb| {
            fb.children()
                .filter(|n| n.has_tag_name("PointRecord"))
                .collect()
        })
        .unwrap_or_default();
    let by_id: HashMap<&str, (usize, Node)> = records
        .iter()
        .enumerate()
        .filter_map(|(k, r)| Some((r.attribute("ID")?, (k, *r))))
        .collect();
    let deleted = records.iter().filter(|r| is_deleted(**r)).count();
    let reductions = child(root, "Reductions").ok_or(ReadError::NoReductions)?;

    let mut points = Vec::new();
    let mut skipped = Vec::new();
    for (k, point) in reductions
        .children()
        .filter(|n| n.has_tag_name("Point"))
        .enumerate()
    {
        let name = text_of(point, "Name").unwrap_or_default();
        let record = text_of(point, "ID").and_then(|id| by_id.get(id.as_str()).copied());
        if record.is_some_and(|(_, r)| is_deleted(r)) {
            continue;
        }
        let Some((east, north, elevation)) = grid(point) else {
            skipped.push(name);
            continue;
        };
        let record_node = record.map(|(_, r)| r);
        // Text that the reduction has, else its record's.
        let either =
            |tag: &str| text_of(point, tag).or_else(|| record_node.and_then(|r| text_of(r, tag)));
        // An explicitly empty reduction takes precedence over its record.
        // Absence at both levels means the source supplies no snapshot.
        let features = child(point, "Features")
            .or_else(|| record_node.and_then(|r| child(r, "Features")))
            .map(features);
        let order = record.map_or(records.len() + k, |(i, _)| i);
        points.push((
            order,
            SurveyPoint {
                name,
                record_id: text_of(point, "ID"),
                east,
                north,
                elevation,
                code: either("Code").unwrap_or_default(),
                description1: either("Description1"),
                description2: either("Description2"),
                features,
                source: source(record_node, text_of(point, "SurveyMethod").as_deref()),
                method: record_node.and_then(|r| text_of(r, "Method")),
                classification: either("Classification"),
                precision: record_node.and_then(precision),
                time_stamp: record_node
                    .and_then(|r| r.attribute("TimeStamp"))
                    .map(str::to_string),
                geodetic: child(point, "WGS84").and_then(|w| {
                    Some(crate::observations::Geodetic {
                        latitude: number(w, "Latitude")?,
                        longitude: number(w, "Longitude")?,
                        height: number(w, "Height"),
                    })
                }),
            },
        ));
    }
    // Measurement order is the field book's; the reductions follow it in
    // the files seen, and the sort is stable for the ones without a record.
    points.sort_by_key(|(order, _)| *order);
    Ok(SurveyJob {
        name: root.attribute("jobName").map(str::to_string),
        points: points.into_iter().map(|(_, p)| p).collect(),
        deleted,
        skipped,
    })
}

/// The first child element of `node` named `tag`.
fn child<'a, 'input>(node: Node<'a, 'input>, tag: &str) -> Option<Node<'a, 'input>> {
    node.children().find(|n| n.has_tag_name(tag))
}

/// The trimmed text of the child `tag` of `node`, when not empty.
fn text_of(node: Node, tag: &str) -> Option<String> {
    child(node, tag)
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
}

/// The number in the child `tag` of `node`, when it has a finite one.
fn number(node: Node, tag: &str) -> Option<f64> {
    text_of(node, tag)?
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

fn is_deleted(record: Node) -> bool {
    text_of(record, "Deleted").is_some_and(|d| d.eq_ignore_ascii_case("true"))
}

/// The grid easting, northing and (optional) elevation of a reduced point.
fn grid(point: Node) -> Option<(f64, f64, Option<f64>)> {
    let g = child(point, "Grid").or_else(|| child(point, "ComputedGrid"))?;
    Some((
        number(g, "East")?,
        number(g, "North")?,
        number(g, "Elevation"),
    ))
}

fn precision(record: Node) -> Option<Precision> {
    let p = child(record, "Precision")?;
    let precision = Precision {
        horizontal: number(p, "Horizontal"),
        vertical: number(p, "Vertical"),
    };
    (precision != Precision::default()).then_some(precision)
}

/// Feature attributes are original field data, not normalized identifiers.
/// Keep their decoded XML text, including whitespace and adjacent text parts.
/// Missing and empty still both map to the model's empty string.
fn feature_text(node: Node, tag: &str) -> String {
    child(node, tag)
        .map(|element| {
            element
                .children()
                .filter(|part| part.is_text())
                .filter_map(|part| part.text())
                .collect()
        })
        .unwrap_or_default()
}

fn features(node: Node) -> Vec<Feature> {
    node.children()
        .filter(|n| n.has_tag_name("Feature"))
        .map(|f| Feature {
            code: f.attribute("Name").unwrap_or_default().to_string(),
            attributes: f
                .children()
                .filter(|a| a.has_tag_name("Attribute"))
                .map(|a| Attribute {
                    name: feature_text(a, "Name"),
                    value: feature_text(a, "Value"),
                })
                .collect(),
        })
        .collect()
}

/// How the point was obtained: from its field book record's method and
/// observation elements, else from the reduction's survey method.
fn source(record: Option<Node>, survey_method: Option<&str>) -> PointSource {
    if let Some(r) = record {
        let method = text_of(r, "Method").unwrap_or_default();
        let has = |tag: &str| child(r, tag).is_some();
        if method.starts_with("Gps") || has("ECEFDeltas") || has("ECEF") {
            return PointSource::Gnss;
        }
        if matches!(
            method.as_str(),
            "DirectReading" | "MeanTurnedAngle" | "Resection"
        ) || has("Circle")
        {
            return PointSource::TotalStation;
        }
        match method.as_str() {
            "CopiedPoint" => return PointSource::Copied,
            "Coordinates" | "KeyedIn" => return PointSource::KeyedIn,
            _ => {}
        }
    }
    match survey_method {
        Some("RTK") => PointSource::Gnss,
        Some("KeyedIn") => PointSource::KeyedIn,
        Some("Copied") => PointSource::Copied,
        _ => PointSource::Other,
    }
}

/// True when no element of `text` nests deeper than `max`: a cheap scan
/// before roxmltree parses (it recurses per level). Comments, CDATA,
/// processing instructions and declarations are skipped; it may
/// overcount on malformed markup, which only rejects the file.
fn within_depth(text: &str, max: usize) -> bool {
    let mut depth = 0usize;
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        rest = &rest[at..];
        let skip_to = |end: &str| rest.find(end).map(|e| e + end.len());
        let step = if rest.starts_with("<!--") {
            skip_to("-->")
        } else if rest.starts_with("<![CDATA[") {
            skip_to("]]>")
        } else if rest.starts_with("<?") {
            skip_to("?>")
        } else if rest.starts_with("<!") {
            skip_to(">")
        } else {
            let end = tag_end(rest);
            let tag = &rest[..end.unwrap_or(rest.len())];
            if tag.starts_with("</") {
                depth = depth.saturating_sub(1);
            } else if !tag.ends_with("/>") {
                depth += 1;
                if depth > max {
                    return false;
                }
            }
            end
        };
        match step {
            Some(n) => rest = &rest[n..],
            None => return true,
        }
    }
    true
}

/// The length of the tag at the start of `s` up to and including its `>`,
/// skipping `>` inside quoted attribute values.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    for (k, c) in s.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if c == q => quote = None,
            (None, '>') => return Some(k + 1),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_check_counts_elements_not_markup() {
        assert!(within_depth(
            "<a><b x='>'><c/></b><!-- <d><d><d> --></a>",
            2
        ));
        assert!(!within_depth("<a><b><c></c></b></a>", 2));
        assert!(within_depth(
            "<?xml version=\"1.0\"?><a><![CDATA[<b><b><b>]]></a>",
            1
        ));
        let deep = "<a>".repeat(100_000);
        assert!(!within_depth(&deep, MAX_DEPTH));
        assert!(matches!(read(&deep), Err(ReadError::Xml(_))));
    }

    #[test]
    fn feature_attribute_text_is_not_trimmed() {
        let job = read(
            r#"
            <JOBFile>
              <FieldBook>
                <PointRecord ID="1">
                  <Features>
                    <Feature Name="TREE">
                      <Attribute><Name> Label </Name><Value> 00123 </Value></Attribute>
                      <Attribute><Name>Note</Name><Value>  &amp; ä </Value></Attribute>
                      <Attribute><Name>Empty</Name><Value/></Attribute>
                      <Attribute><Name>Whitespace</Name><Value>  </Value></Attribute>
                      <Attribute><Name>Combined</Name><Value>A<![CDATA[ B ]]><!-- split -->C</Value></Attribute>
                    </Feature>
                    <Feature Name="TREE"/>
                    <Feature Name="TREE">
                      <Attribute><Name> Label </Name><Value>second</Value></Attribute>
                      <Attribute><Name> Label </Name><Value>third</Value></Attribute>
                    </Feature>
                  </Features>
                </PointRecord>
              </FieldBook>
              <Reductions>
                <Point>
                  <ID>1</ID><Name> P1 </Name><Code> TREE B </Code>
                  <Grid><East> 400000 </East><North> 5600000 </North></Grid>
                </Point>
              </Reductions>
            </JOBFile>
        "#,
        )
        .unwrap();
        let point = &job.points[0];
        // Non-attribute fields keep their existing normalization.
        assert_eq!(point.name, "P1");
        assert_eq!(point.code, "TREE B");
        assert_eq!(point.east, 400000.0);
        let features = point.features.as_ref().unwrap();
        assert_eq!(features.len(), 3);
        assert!(features.iter().all(|feature| feature.code == "TREE"));
        let values = &features[0].attributes;
        assert_eq!(values.len(), 5);
        assert_eq!(
            values[0].name, " Label ",
            "JobXML feature attribute name was trimmed"
        );
        assert_eq!(values[0].value, " 00123 ");
        assert_eq!(values[1].value, "  & ä ");
        assert_eq!(values[2].value, "");
        assert_eq!(values[3].value, "  ");
        assert_eq!(values[4].value, "A B C");
        assert!(features[1].attributes.is_empty());
        assert_eq!(features[2].attributes.len(), 2);
        assert_eq!(features[2].attributes[0].name, " Label ");
        assert_eq!(features[2].attributes[0].value, "second");
        assert_eq!(features[2].attributes[1].name, " Label ");
        assert_eq!(features[2].attributes[1].value, "third");
    }

    #[test]
    fn not_a_job_file() {
        assert_eq!(read("<LandXML/>"), Err(ReadError::NotJobXml));
        assert_eq!(
            read("<JOBFile><FieldBook/></JOBFile>"),
            Err(ReadError::NoReductions)
        );
        assert!(matches!(read("<JOBFile>"), Err(ReadError::Xml(_))));
    }
}
