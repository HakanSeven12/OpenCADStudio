//! The commands of the Mechanical tab carried out.

use document::classes::mechanical::{add_mechanical_objects, MechanicalObject, NewMechanicalObject, PartReference, ToleranceSymbol};
use glam::DVec3;

use crate::app::building::{few_points, place, stored};
use crate::app::toolset_mep::size;
use crate::app::OpenCADStudio;
use crate::modules::mechanical::CHARACTERISTICS;
use crate::modules::surface::command::SurfaceRequest;

/// The symbols of [`CHARACTERISTICS`], in its order.
const SYMBOLS: [ToleranceSymbol; CHARACTERISTICS.len()] = [
    ToleranceSymbol::Position,
    ToleranceSymbol::Flatness,
    ToleranceSymbol::Straightness,
    ToleranceSymbol::Circularity,
    ToleranceSymbol::Perpendicularity,
    ToleranceSymbol::Parallelism,
    ToleranceSymbol::Concentricity,
    ToleranceSymbol::Runout,
];

/// What a part reference stores its options as.
const ATTRIBUTES: [(&str, &str); 5] =
    [("name", "NAME"), ("description", "DESCR"), ("material", "MATERIAL"), ("standard", "STANDARD"), ("quantity", "QTY")];

impl OpenCADStudio {
    /// Carries out a command of the Mechanical tab.
    pub(super) fn mechanical_part(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        // The drawing length of a length on paper, whose sizes are metric.
        let document = &self.tabs[i].scene.session.document;
        // A drawing without a unit is in millimetres, as parts are drawn.
        let metre = match document.header.insertion_units {
            0 => 1000.0,
            _ => 1.0 / crate::entities::civil::metres_per_unit(document),
        };
        let scale = crate::entities::civil::drawing_scale(document) * metre / 1000.0;
        let text = |key| req.text(key).unwrap_or_default().to_string();
        let new = |object, at: DVec3| NewMechanicalObject { object, place: place(at, DVec3::X, DVec3::Z), scale };
        let last = *req.points.last().ok_or_else(few_points)?;
        let leader: Vec<_> = req.points.iter().copied().map(stored).collect();
        let made = match req.command {
            "AMPARTREF" => {
                let attributes: Vec<_> = ATTRIBUTES
                    .iter()
                    .filter_map(|(key, name)| Some((name.to_string(), req.text(key)?.to_string())))
                    .filter(|(_, value)| !value.is_empty())
                    .collect();
                let part = |at: &DVec3| new(MechanicalObject::PartReference { attributes: attributes.clone() }, *at);
                req.points.iter().map(part).collect()
            }
            "AMBALLOON" => {
                let part = *req.objects[0].first().ok_or_else(|| crate::t!("Nothing selected.").into_owned())?;
                // From the part to the centre of the balloon.
                let record = document.native_record(part).ok();
                let from = record.and_then(|record| PartReference::of(&record));
                let leader = from.map(|part| part.insertion).into_iter().chain(leader).collect();
                vec![new(MechanicalObject::Balloon { part, leader }, last)]
            }
            "AMPARTLIST" => vec![new(MechanicalObject::PartsList, last)],
            "AMDATUMID" => vec![new(MechanicalObject::Datum { letter: text("letter"), leader }, last)],
            "AMNOTE" => vec![new(MechanicalObject::Note { text: text("text"), leader }, last)],
            "AMFCFRAME" => {
                let named = CHARACTERISTICS.iter().position(|known| Some(*known) == req.text("symbol"));
                let symbol = SYMBOLS[named.unwrap_or_default()];
                let datums = ["datum_a", "datum_b", "datum_c"].map(text);
                vec![new(MechanicalObject::ToleranceFrame { symbol, tolerance: text("tolerance"), datums, leader }, last)]
            }
            "AMWELDSYMBOL" => vec![new(MechanicalObject::Weld { text: text("text"), leader }, last)],
            "AMSECTIONLINE" => {
                // The label of the view stands below the line.
                let low = req.points.iter().copied().reduce(DVec3::min).unwrap_or(last);
                let high = req.points.iter().copied().reduce(DVec3::max).unwrap_or(last);
                let at = DVec3::new((low.x + high.x) / 2.0, low.y - 15.0 * scale, last.z);
                vec![new(MechanicalObject::SectionLine { path: leader, letter: text("letter") }, at)]
            }
            _ => vec![new(MechanicalObject::Detail { radius: size(req, "radius")?, letter: text("letter") }, last)],
        };
        self.add_toolset_parts(i, req, |document, _, owner| {
            add_mechanical_objects(document, metre, Some(owner), &made).map_err(|error| error.to_string())
        })
    }
}
