use super::*;
use document::classes::aec::civil::{CorridorBaseline, CorridorRegion};
use document::xdata::ExtendedDataRecord;

fn rule(region: usize, subassembly: u64, lines: [u64; 2]) -> Crossfall {
    Crossfall { baseline: 0, region, subassembly, lines }
}

fn kept(rules: &[Crossfall]) -> ExtendedData {
    let mut data = ExtendedData::default();
    let mut record = ExtendedDataRecord::new(APP);
    record.values = values(rules, &[]).unwrap();
    data.add_record(record);
    data
}

#[test]
fn rules_are_read_as_written() {
    let rules = [rule(0, 0x2A, [0x30, 0x31]), Crossfall { baseline: 1, region: 2, subassembly: 0x2B, lines: [0x40, 0x41] }];
    assert_eq!(read(&kept(&rules)), Ok(rules.to_vec()));
    assert_eq!(read(&ExtendedData::default()), Ok(Vec::new()), "no record, no rule");
    // The strings are handles, followed when the drawing is copied.
    let record = kept(&rules[..1]);
    let stored = &record.get_record(APP).unwrap().values;
    assert!(matches!(stored[4..], [XDataValue::Handle(_), XDataValue::Handle(_), XDataValue::Handle(_)]));
    assert_eq!(values(&[], &[]), None, "no rule and no name take the record away");
}

#[test]
fn the_names_of_the_lines_are_read_beside_the_rules() {
    let rules = [rule(0, 0x2A, [0x30, 0x31])];
    let names = [(0x30, Named { how: How::StringName, text: "EOS".into() }), (0x55, Named { how: How::Layer, text: "KERBS".into() }), (0x56, Named { how: How::Name, text: "FL 1".into() })];
    let mut data = ExtendedData::default();
    let mut record = ExtendedDataRecord::new(APP);
    record.values = values(&rules, &names).unwrap();
    data.add_record(record);
    assert_eq!(read_all(&data), Ok((rules.to_vec(), names.to_vec())));
    // Names alone, of a corridor with no rule: kept too.
    record = ExtendedDataRecord::new(APP);
    record.values = values(&[], &names[1..]).unwrap();
    data.upsert_record(record);
    assert_eq!(read_all(&data), Ok((Vec::new(), names[1..].to_vec())));
    // The first version, rules alone, is still read.
    record = ExtendedDataRecord::new(APP);
    record.values = vec![XDataValue::Integer16(1), XDataValue::Integer16(0), XDataValue::Integer16(0)];
    record.values.extend([0x2A, 0x30, 0x31].map(|h| XDataValue::Handle(Handle::new(h))));
    data.upsert_record(record);
    assert_eq!(read_all(&data), Ok((rules.to_vec(), Vec::new())));
}

#[test]
fn a_version_not_known_is_left_alone() {
    let mut data = ExtendedData::default();
    let mut record = ExtendedDataRecord::new(APP);
    record.values = vec![XDataValue::Integer16(3), XDataValue::String("later".into())];
    data.add_record(record);
    assert_eq!(read(&data), Err(Unknown));
    // A rule cut short is not guessed at either.
    let mut short = kept(&[rule(0, 0x2A, [0x30, 0x31])]);
    let mut record = short.get_record(APP).unwrap().clone();
    record.values.pop();
    short.upsert_record(record);
    assert_eq!(read(&short), Err(Unknown));
}

fn region(start: f64, end: f64, assembly: u64) -> CorridorRegion {
    CorridorRegion { name: String::new(), assembly, start, end, frequency: Default::default(), targets: Vec::new() }
}

fn definition(regions: Vec<CorridorRegion>) -> CorridorDefinition {
    CorridorDefinition {
        baselines: vec![CorridorBaseline {
            name: String::new(),
            feature_line: 0,
            alignment: 7,
            profile: 8,
            regions,
            stations: Vec::new(),
            built: false,
        }],
        ..Default::default()
    }
}

#[test]
fn a_rule_follows_its_region() {
    let old = definition(vec![region(0.0, 100.0, 5), region(100.0, 200.0, 6)]);
    let rules = [rule(0, 0x2A, [0x30, 0x31]), rule(1, 0x2C, [0x32, 0x33])];
    assert_eq!(follow(&old, &old, &rules), rules, "unchanged");
    // The first region split at 40: both halves keep its rule.
    let split = definition(vec![region(0.0, 40.0, 5), region(40.0, 100.0, 5), region(100.0, 200.0, 6)]);
    let want = [rule(0, 0x2A, [0x30, 0x31]), rule(1, 0x2A, [0x30, 0x31]), rule(2, 0x2C, [0x32, 0x33])];
    assert_eq!(follow(&old, &split, &rules), want);
    // The first region removed: its rule goes, the second's moves up.
    let removed = definition(vec![region(100.0, 200.0, 6)]);
    assert_eq!(follow(&old, &removed, &rules), [rule(0, 0x2C, [0x32, 0x33])]);
    // The first region given another assembly: its rule goes, as targets do.
    let other = definition(vec![region(0.0, 100.0, 9), region(100.0, 200.0, 6)]);
    assert_eq!(follow(&old, &other, &rules), [rule(1, 0x2C, [0x32, 0x33])]);
    // A region made longer keeps it.
    let longer = definition(vec![region(0.0, 150.0, 5), region(150.0, 200.0, 6)]);
    assert_eq!(follow(&old, &longer, &rules), [rule(0, 0x2A, [0x30, 0x31]), rule(1, 0x2C, [0x32, 0x33])]);
}
