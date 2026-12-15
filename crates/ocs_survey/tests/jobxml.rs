//! Known-answer tests of the JobXML reader on a synthetic job written by
//! hand to the published JobXML layout (`data/synthetic_topo.jxl`).

use ocs_survey::jobxml::read;
use ocs_survey::{Attribute, Feature, PointSource, Precision};

fn job() -> ocs_survey::SurveyJob {
    read(include_str!("data/synthetic_topo.jxl")).expect("the synthetic job reads")
}

#[test]
fn reduced_points_in_measurement_order_without_deleted_ones() {
    let job = job();
    assert_eq!(job.name.as_deref(), Some("SYNTHETIC TOPO"));
    let names: Vec<&str> = job.points.iter().map(|p| p.name.as_str()).collect();
    // 3 was deleted (not in the reductions); OLD's record is marked deleted;
    // 4 is listed before 2 in the reductions but was measured after it.
    assert_eq!(names, ["STN1", "1", "2", "4", "CP1", "100"]);
    assert_eq!(job.deleted, 2, "the two field book records marked deleted");
    assert_eq!(job.skipped, ["NOGRID"], "a reduction without coordinates");
}

#[test]
fn coordinates_codes_and_descriptions() {
    let job = job();
    let p = &job.points[3];
    assert_eq!(p.name, "4");
    assert_eq!(
        (p.east, p.north, p.elevation),
        (500_010.0, 6_000_030.0, Some(25.3))
    );
    assert_eq!(p.code, "TK01 E", "control words stay in the code");
    assert_eq!(p.description1.as_deref(), Some("KERB"));
    assert_eq!(p.description2.as_deref(), Some("NORTH SIDE"));
    assert_eq!(p.record_id.as_deref(), Some("00000014"));
    assert_eq!(p.time_stamp.as_deref(), Some("2026-12-01T08:40:00"));
    let cp1 = &job.points[4];
    assert_eq!((cp1.east, cp1.north), (500_025.981, 6_000_015.0));
    let peg = &job.points[5];
    assert_eq!(peg.elevation, None, "an empty elevation is a 2D point");
}

#[test]
fn source_and_precision_of_each_point() {
    let job = job();
    let sources: Vec<PointSource> = job.points.iter().map(|p| p.source).collect();
    use PointSource::*;
    assert_eq!(
        sources,
        [KeyedIn, Gnss, Gnss, TotalStation, TotalStation, KeyedIn]
    );
    assert_eq!(job.count(Gnss), 2);
    assert_eq!(
        job.points[1].precision,
        Some(Precision {
            horizontal: Some(0.012),
            vertical: Some(0.018)
        })
    );
    assert_eq!(
        job.points[2].precision,
        Some(Precision {
            horizontal: Some(0.010),
            vertical: Some(0.015)
        })
    );
    assert_eq!(
        job.points[3].precision, None,
        "a total station shot has no precision in the file"
    );
    assert_eq!(job.points[0].classification.as_deref(), Some("Control"));
    assert_eq!(job.points[1].method.as_deref(), Some("GpsRTKQuickMark"));
}

#[test]
fn feature_attributes() {
    let job = job();
    assert_eq!(
        job.points[1].features,
        Some(vec![Feature {
            code: "TK01".into(),
            attributes: vec![
                Attribute {
                    name: "Type".into(),
                    value: "Barrier".into()
                },
                Attribute {
                    name: "Height".into(),
                    value: "0.150".into()
                },
            ],
        }])
    );
    assert_eq!(job.points[2].features, None);
}

#[test]
fn record_details_when_the_reduction_has_none() {
    // A reduction without its own descriptions takes its record's; a
    // reduction with no record falls back to its survey method.
    let text = r#"<JOBFile jobName="J">
      <FieldBook>
        <PointRecord ID="1"><Name>A</Name><Code>X</Code><Method>Coordinates</Method>
          <Deleted>false</Deleted><Description1>D1</Description1>
          <Grid><North>6000000</North><East>500000</East><Elevation>1</Elevation></Grid></PointRecord>
      </FieldBook>
      <Reductions>
        <Point><ID>1</ID><Name>A</Name><Code>X</Code>
          <Grid><North>6000000</North><East>500000</East><Elevation>1</Elevation></Grid></Point>
        <Point><Name>B</Name><Code>Y</Code><SurveyMethod>RTK</SurveyMethod>
          <Grid><North>6000001</North><East>500001</East><Elevation>2</Elevation></Grid></Point>
      </Reductions>
    </JOBFile>"#;
    let job = read(text).unwrap();
    assert_eq!(job.points[0].description1.as_deref(), Some("D1"));
    assert_eq!(job.points[0].source, PointSource::KeyedIn);
    assert_eq!(job.points[1].source, PointSource::Gnss);
    assert_eq!(job.points[1].record_id, None);
}

#[test]
fn feature_snapshot_presence_and_reduction_precedence() {
    // All four combinations of record/reduction presence, including a
    // reduction that explicitly clears the record's nonempty snapshot.
    fn features(record: &str, reduction: &str) -> Option<Vec<Feature>> {
        let xml = format!(
            r#"<JOBFile>
              <FieldBook><PointRecord ID="1">{record}</PointRecord></FieldBook>
              <Reductions><Point><ID>1</ID><Name>A</Name>
                <Grid><East>1</East><North>2</North></Grid>{reduction}
              </Point></Reductions>
            </JOBFile>"#
        );
        read(&xml).unwrap().points.remove(0).features
    }
    let old = r#"<Features><Feature Name="OLD"/></Features>"#;
    let new = r#"<Features><Feature Name="NEW"/></Features>"#;
    let empty = "<Features/>";
    let snapshot = |code: &str| {
        Some(vec![Feature {
            code: code.into(),
            attributes: Vec::new(),
        }])
    };

    assert_eq!(features("", ""), None);
    assert_eq!(features(old, ""), snapshot("OLD"));
    assert_eq!(features("", new), snapshot("NEW"));
    assert_eq!(features(old, new), snapshot("NEW"));
    assert_eq!(features(old, empty), Some(Vec::new()));
    assert_eq!(features(empty, ""), Some(Vec::new()));
    assert_eq!(features("", empty), Some(Vec::new()));
}
