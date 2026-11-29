//! Writing a Solidcore record as an exact ACIS `SatDocument`: analytic surfaces stay analytic
//! instead of becoming facets.

use document::entities::acis::{SabReader, SabWriter, SatDocument};
use ocs_solid::model::Brep;

/// The record as ACIS; `None` when it holds a form ACIS cannot carry, or what is written does
/// not read back as one body, in text and in binary.
pub fn solid_to_sat(body: &Brep) -> Option<SatDocument> {
    let mut document = SatDocument::new();
    ocs_solid::append(body, &mut document).ok()?;
    let document = SatDocument::parse(&document.to_sat_string()).ok()?;
    let valid = |candidate: &SatDocument| {
        let (restored, loss) = ocs_solid::lift(candidate);
        loss.is_empty() && restored.len() == 1
    };
    if !valid(&document) {
        return None;
    }
    let binary = SabWriter::write(&document);
    valid(&SabReader::read(&binary).ok()?).then_some(document)
}

