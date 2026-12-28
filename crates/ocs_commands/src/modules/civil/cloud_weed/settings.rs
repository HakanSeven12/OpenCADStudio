//! What the user types and chooses. The spacings start empty and are asked for;
//! what is proposed for the rest is shown.

pub use ocs_cloud_align::weed::Rule;
use ocs_cloud_align::weed::{EdgeOptions, WeedOptions};

/// A field the user types in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Spacing,
    /// The spacing at edges; without it there is only one spacing.
    EdgeSpacing,
    /// How far around a point is looked to see how flat it is there.
    Radius,
    /// The thickness, in per cent of its width, up to which a place is flat.
    Flat,
}

/// What does not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    Missing(Field),
    /// Not a number this field can have.
    Number(Field),
    /// The spacing at edges is not finer than the other one.
    NotFiner,
}

/// The greatest thickness that can be typed: a ball is as thick as it is wide.
const MOST_FLAT: f64 = 50.0;

/// Everything typed and chosen, as typed.
#[derive(Clone, Debug, PartialEq)]
pub struct Typed {
    /// Every point stays: a copy, to save the classes in.
    pub every: bool,
    pub millimetres: bool,
    fields: [String; 4],
    /// What is done with each class.
    pub rules: [Rule; 256],
}

impl Default for Typed {
    fn default() -> Self {
        Self { every: false, millimetres: true, fields: Default::default(), rules: [Rule::Edges; 256] }
    }
}

/// A number without the zeros nobody typed.
fn plain(value: f64) -> String {
    let text = format!("{value:.6}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl Typed {
    pub fn get(&self, field: Field) -> &str {
        &self.fields[field as usize]
    }

    pub fn set(&mut self, field: Field, value: String) {
        self.fields[field as usize] = value;
    }

    fn unit(&self) -> f64 {
        if self.millimetres { 0.001 } else { 1.0 }
    }

    /// Changes the unit; what is typed stays the same length.
    pub fn show_in(&mut self, millimetres: bool) {
        if self.millimetres == millimetres {
            return;
        }
        let factor = if millimetres { 1000.0 } else { 0.001 };
        for field in [Field::Spacing, Field::EdgeSpacing, Field::Radius] {
            if let Ok(Some(v)) = self.number(field, f64::MAX) {
                self.set(field, plain(v * factor));
            }
        }
        self.millimetres = millimetres;
    }

    /// A number above zero, and not above `most`.
    fn number(&self, field: Field, most: f64) -> Result<Option<f64>, Wrong> {
        let text = self.get(field).trim();
        if text.is_empty() {
            return Ok(None);
        }
        let number = text.replace(',', ".").parse::<f64>().ok();
        number.filter(|v| *v > 0.0 && *v <= most).map(Some).ok_or(Wrong::Number(field))
    }

    /// A length in metres. Less than a hundredth of a millimetre is a slip.
    fn length(&self, field: Field) -> Result<Option<f64>, Wrong> {
        let metres = self.number(field, f64::MAX)?.map(|v| v * self.unit());
        metres.map_or(Ok(None), |v| if (1e-5..=1e4).contains(&v) { Ok(Some(v)) } else { Err(Wrong::Number(field)) })
    }

    /// What stands for a field left empty.
    pub fn proposed(&self, field: Field) -> Option<String> {
        match field {
            Field::Radius => self.length(Field::Spacing).ok().flatten().map(|v| plain(v * 2.0 / self.unit())),
            Field::Flat => Some("10".into()),
            Field::Spacing | Field::EdgeSpacing => None,
        }
    }

    /// Edges are asked for.
    pub fn with_edges(&self) -> bool {
        !self.get(Field::EdgeSpacing).trim().is_empty()
    }

    /// The rules as they are used: with one spacing a class is weeded or left
    /// out.
    pub fn rules_used(&self) -> [Rule; 256] {
        let edges = self.with_edges();
        self.rules.map(|rule| if edges || rule == Rule::LeftOut { rule } else { Rule::Coarse })
    }

    /// The settings, in metres.
    pub fn options(&self) -> Result<WeedOptions, Wrong> {
        let spacing = self.length(Field::Spacing)?.ok_or(Wrong::Missing(Field::Spacing))?;
        let Some(fine) = self.length(Field::EdgeSpacing)? else {
            return Ok(WeedOptions { spacing, edges: None });
        };
        if fine >= spacing {
            return Err(Wrong::NotFiner);
        }
        let radius = self.length(Field::Radius)?.unwrap_or(spacing * 2.0);
        let flat = self.number(Field::Flat, MOST_FLAT)?.unwrap_or(10.0) / 100.0;
        Ok(WeedOptions { spacing, edges: Some(EdgeOptions { spacing: fine, radius, flat }) })
    }

    /// What is asked for: how to weed, or none for a copy with every point.
    pub fn wanted(&self) -> Result<Option<WeedOptions>, Wrong> {
        if self.every { Ok(None) } else { self.options().map(Some) }
    }

    /// What the name of the new file says of the spacings: `40 mm`, `40-10 mm`.
    pub fn in_words(&self) -> Option<String> {
        let options = self.options().ok()?;
        let of = |metres: f64| plain(metres / self.unit());
        let edge = options.edges.map_or(String::new(), |e| format!("-{}", of(e.spacing)));
        Some(format!("{}{edge} {}", of(options.spacing), if self.millimetres { "mm" } else { "m" }))
    }
}
