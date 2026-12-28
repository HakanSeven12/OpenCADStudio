//! What the drawing keeps of how a point cloud was fitted onto others: where
//! its scanner stood, how well it fits and onto which clouds, and whether the
//! place was chosen by hand out of several.
//!
//! It is XDATA of the cloud under an application name of its own. A cloud
//! without it was never fitted, and older drawings open as before.

use document::entities::EntityCommon;
use document::xdata::XDataValue;

/// The application name of the record.
pub const APP: &str = "OCS_POINTCLOUD_ALIGN";

const VERSION: i16 = 1;

/// What a string of XDATA holds at most, in bytes.
const LONGEST: usize = 255;

/// A fit that was accepted. Lengths are metres.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CloudFit {
    /// The root of the mean square of the misses.
    pub rms: f64,
    /// The share of the cloud that found its partner, 0 to 1.
    pub overlap: f64,
    /// Chosen out of several places that fit about as well.
    pub by_hand: bool,
    /// The names of the clouds it was fitted onto.
    pub onto: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CloudAlign {
    /// Where the scanner stood, in the coordinates of the cloud's own file.
    pub scanner: Option<[f64; 3]>,
    pub fit: Option<CloudFit>,
}

pub(crate) fn cut(name: &str) -> String {
    let mut end = name.len().min(LONGEST);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name[..end].to_string()
}

impl CloudAlign {
    /// The record an entity carries; an empty one without it, or when a later
    /// version wrote it.
    pub fn of(common: &EntityCommon) -> Self {
        Self::read(common).unwrap_or_default()
    }

    fn read(common: &EntityCommon) -> Option<Self> {
        let record = common.extended_data.get_record(APP)?;
        let mut values = record.values.iter();
        let mut whole = || match values.next() {
            Some(XDataValue::Integer16(v)) => Some(*v),
            _ => None,
        };
        if whole()? != VERSION {
            return None;
        }
        let (has_scanner, has_fit, by_hand) = (whole()? != 0, whole()? != 0, whole()? != 0);
        let mut real = || match values.next() {
            Some(XDataValue::Real(v)) => Some(*v),
            _ => None,
        };
        let scanner = if has_scanner { Some([real()?, real()?, real()?]) } else { None };
        let numbers = if has_fit { Some((real()?, real()?)) } else { None };
        let onto = values
            .filter_map(|value| match value {
                XDataValue::String(name) => Some(name.clone()),
                _ => None,
            })
            .collect();
        let fit = numbers.map(|(rms, overlap)| CloudFit { rms, overlap, by_hand, onto });
        Some(Self { scanner, fit })
    }

    /// Writes the record on an entity of the document; an empty one is no
    /// XDATA at all.
    pub fn write(&self, document: &mut document::Document, handle: document::Handle) {
        let values = (*self != Self::default()).then(|| {
            let flag = |on: bool| XDataValue::Integer16(i16::from(on));
            let by_hand = self.fit.as_ref().is_some_and(|fit| fit.by_hand);
            let mut values =
                vec![XDataValue::Integer16(VERSION), flag(self.scanner.is_some()), flag(self.fit.is_some()), flag(by_hand)];
            values.extend(self.scanner.into_iter().flatten().map(XDataValue::Real));
            if let Some(fit) = &self.fit {
                values.extend([fit.rms, fit.overlap].map(XDataValue::Real));
                values.extend(fit.onto.iter().map(|name| XDataValue::String(cut(name))));
            }
            values
        });
        super::dispatch::set_entity_xdata(document, handle, APP, values);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_reads_back_as_written() {
        let mut document = document::Document::new();
        let handle = document.add_entity(document::EntityType::Point(Default::default())).expect("added");
        let of = |document: &document::Document| CloudAlign::of(document.get_entity(handle).expect("there").common());
        assert_eq!(of(&document), CloudAlign::default());
        let fit = CloudFit { rms: 0.0021, overlap: 0.63, by_hand: true, onto: vec!["pier".into(), "é".repeat(200)] };
        for record in [
            CloudAlign { scanner: Some([1.0, -2.0, 1.6]), fit: Some(fit.clone()) },
            CloudAlign { scanner: None, fit: Some(CloudFit { by_hand: false, onto: vec!["pier".into()], ..fit }) },
            CloudAlign { scanner: Some([1.0, -2.0, 1.6]), fit: None },
        ] {
            record.write(&mut document, handle);
            let read = of(&document);
            assert_eq!(read.scanner, record.scanner);
            let (Some(read), Some(record)) = (read.fit, record.fit) else { continue };
            assert_eq!((read.rms, read.overlap, read.by_hand), (record.rms, record.overlap, record.by_hand));
            assert_eq!(read.onto[0], "pier");
            assert!(read.onto.iter().zip(&record.onto).all(|(read, whole)| whole.starts_with(read.as_str())));
        }
        CloudAlign::default().write(&mut document, handle);
        assert_eq!(of(&document), CloudAlign::default());
    }
}
