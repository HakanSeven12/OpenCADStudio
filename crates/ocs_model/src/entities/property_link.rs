//! Drawing parameter references for numeric Properties rows. The native
//! property always holds the resolved number, including in another CAD editor.
use document::xdata::XDataValue;
use document::{Document, EntityType, Handle};

use super::{dim_override, dispatch};

pub const APP: &str = "OCS_PROPERTY_LINK";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    ArrowSize,
    DimensionTextHeight,
    MTextHeight,
}

impl Target {
    pub fn for_field(entity: &EntityType, field: &str) -> Option<Self> {
        match (entity, field) {
            (EntityType::Dimension(_), "dim_arrow_size") => Some(Self::ArrowSize),
            (EntityType::Dimension(_), "dim_text_height") => Some(Self::DimensionTextHeight),
            (EntityType::MText(_), "height") => Some(Self::MTextHeight),
            _ => None,
        }
    }

    /// The property's name in messages.
    pub fn label(self) -> &'static str {
        match self {
            Self::ArrowSize => "arrow size",
            Self::DimensionTextHeight => "dimension text height",
            Self::MTextHeight => "text height",
        }
    }

    pub fn field(self) -> &'static str {
        match self {
            Self::ArrowSize => "dim_arrow_size",
            Self::DimensionTextHeight => "dim_text_height",
            Self::MTextHeight => "height",
        }
    }

    pub fn accepts(self, value: f64) -> bool {
        super::common::typed_value_in_range(value)
            && (value > 0.0 || (self == Self::ArrowSize && value == 0.0))
    }

    pub fn accepts_literal(self, text: &str) -> bool {
        let length =
            crate::entities::common::parse_prop(text, crate::entities::common::PropKind::Length);
        match self {
            Self::MTextHeight => length.is_some_and(|value| value > 0.0),
            // The dimension rows read a size as a length; an empty one
            // clears the override.
            _ => text.trim().is_empty() || length.is_some(),
        }
    }

    fn stored(self, entity: &EntityType) -> Option<f64> {
        match (self, entity) {
            (Self::MTextHeight, EntityType::MText(text)) => Some(text.height),
            (_, EntityType::Dimension(_)) => dim_override::real(
                &entity.common().extended_data,
                dim_override::property_real_code(self.field())?,
            ),
            _ => None,
        }
    }

    pub fn write(self, doc: &mut Document, handle: Handle, number: f64) {
        let value = number.to_string();
        if self == Self::MTextHeight {
            if let Some(entity) = doc.get_entity_mut(handle) {
                dispatch::apply_geom_prop(entity, self.field(), &value);
            }
        } else {
            dim_override::set_property(doc, handle, self.field(), &value);
        }
    }
}

#[derive(Debug)]
pub struct Link<'a> {
    pub target: Target,
    pub name: &'a str,
    pub value: f64,
}

/// Text DXF writers may round the last decimal place of a stored size.
pub fn same_value(value: f64, stored: f64) -> bool {
    (value - stored).abs() <= 1e-13 * stored.abs()
}

/// A text style with a fixed height sizes the text, and Properties shows the
/// row read-only, so a link there could be neither seen nor replaced.
fn height_fixed_by_style(doc: &Document, entity: &EntityType, target: Target) -> bool {
    let fixed = |name: &str| {
        let name = if name.trim().is_empty() { "Standard" } else { name.trim() };
        doc.text_styles
            .iter()
            .any(|record| record.name.eq_ignore_ascii_case(name) && record.has_fixed_height())
    };
    match (target, entity) {
        (Target::MTextHeight, EntityType::MText(text)) => fixed(&text.style),
        (Target::DimensionTextHeight, EntityType::Dimension(dimension)) => {
            let data = &dimension.base().common.extended_data;
            if let Some(handle) = dim_override::handle(data, dim_override::DIMTXSTY) {
                return doc
                    .text_styles
                    .iter()
                    .any(|record| record.handle == handle && record.has_fixed_height());
            }
            let style = dimension.base().style_name.trim();
            let style = if style.is_empty() { "Standard" } else { style };
            doc.dim_styles
                .iter()
                .find(|record| record.name.eq_ignore_ascii_case(style))
                .is_some_and(|record| fixed(&record.dimtxsty))
        }
        _ => false,
    }
}

/// A foreign clipboard copy keeps its size. An independent edit to the
/// native property takes precedence, including one made in another editor.
pub fn links<'a>(doc: &'a Document, entity: &'a EntityType) -> impl Iterator<Item = Link<'a>> {
    let record = entity
        .common()
        .extended_data
        .get_record(APP)
        .filter(|_| doc.app_ids.contains(APP));
    let data = record
        .and_then(|r| r.values.split_first())
        .and_then(|(owner, rows)| {
            matches!(owner, XDataValue::String(id) if !id.is_empty()
            && id.eq_ignore_ascii_case(&doc.header.fingerprint_guid))
            .then_some(rows)
        });
    let data = data.filter(|_| {
        !matches!(entity, EntityType::MText(_)) || !super::annotative::is_annotative(doc, entity)
    });
    data.unwrap_or_default()
        .as_chunks::<3>().0
        .iter()
        .filter_map(move |row| {
            let [XDataValue::String(field), XDataValue::String(name), XDataValue::Real(value)] =
                row
            else {
                return None;
            };
            let target = Target::for_field(entity, field)?;
            let stored = target.stored(entity)?;
            (same_value(stored, *value) && !height_fixed_by_style(doc, entity, target)).then_some(Link {
                target,
                name,
                value: *value,
            })
        })
}

/// Replace a single row and retain its siblings. Also discard stale or
/// foreign references when the object acquires a link in this drawing.
pub fn set(doc: &mut Document, handle: Handle, target: Target, source: Option<(&str, f64)>) {
    let Some(entity) = doc.get_entity(handle) else {
        return;
    };
    if source.is_none() && entity.common().extended_data.get_record(APP).is_none() {
        return;
    }
    let rows = links(doc, entity)
        .filter(|link| link.target != target)
        .chain(source.map(|(name, value)| Link {
            target,
            name,
            value,
        }));
    let values = encode(&doc.header.fingerprint_guid, rows);
    dispatch::set_entity_xdata(doc, handle, APP, values);
}

/// Scan only drawings that have registered property links. Both the
/// parameter manager and the edit preflight use the same set of readers.
pub fn drawing_links(doc: &Document) -> impl Iterator<Item = (Handle, Link<'_>)> {
    doc.app_ids
        .contains(APP)
        .then(|| doc.entities())
        .into_iter()
        .flatten()
        .flat_map(|entity| links(doc, entity).map(move |link| (entity.common().handle, link)))
}

/// Discard a stale source after a native edit or cross-drawing paste.
pub fn prune(doc: &mut Document, handle: Handle) {
    let Some(entity) = doc.get_entity(handle) else {
        return;
    };
    let Some(record) = entity.common().extended_data.get_record(APP) else {
        return;
    };
    let links: Vec<_> = links(doc, entity).collect();
    if !links.is_empty() && record.values.len() == 1 + 3 * links.len() {
        return;
    }
    let values = encode(&doc.header.fingerprint_guid, links.into_iter());
    dispatch::set_entity_xdata(doc, handle, APP, values);
}

fn encode<'a>(owner: &str, links: impl Iterator<Item = Link<'a>>) -> Option<Vec<XDataValue>> {
    let mut values = vec![XDataValue::String(owner.into())];
    for link in links {
        values.extend([
            XDataValue::String(link.target.field().into()),
            XDataValue::String(link.name.into()),
            XDataValue::Real(link.value),
        ]);
    }
    (values.len() > 1).then_some(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::MText;

    #[test]
    fn copied_height_follows_only_in_its_drawing_and_a_native_edit_wins() {
        let mut doc = Document::new();
        doc.header.fingerprint_guid = "drawing-a".into();
        let mut text = MText::new();
        text.height = 4.0;
        let handle = doc.add_entity(EntityType::MText(Box::new(text))).unwrap();
        set(&mut doc, handle, Target::MTextHeight, Some(("size", 4.0)));
        let copied = doc.get_entity(handle).unwrap().clone();
        assert_eq!(links(&doc, &copied).next().unwrap().name, "size");

        let mut other = Document::new();
        other.header.fingerprint_guid = "drawing-b".into();
        assert!(links(&other, &copied).next().is_none());
        Target::MTextHeight.write(&mut doc, handle, 7.0);
        prune(&mut doc, handle);
        Target::MTextHeight.write(&mut doc, handle, 4.0);
        assert!(links(&doc, doc.get_entity(handle).unwrap())
            .next()
            .is_none());
    }

    #[test]
    fn a_height_fixed_by_its_text_style_has_no_active_link() {
        let mut doc = Document::new();
        doc.header.fingerprint_guid = "drawing-a".into();
        let mut text = MText::new();
        text.height = 4.0;
        text.style = "Fixed".into();
        let handle = doc.add_entity(EntityType::MText(Box::new(text))).unwrap();
        set(&mut doc, handle, Target::MTextHeight, Some(("size", 4.0)));
        assert_eq!(links(&doc, doc.get_entity(handle).unwrap()).count(), 1);
        let mut fixed = document::tables::TextStyle::new("Fixed");
        fixed.height = 2.5;
        let _ = doc.text_styles.add(fixed);
        assert_eq!(links(&doc, doc.get_entity(handle).unwrap()).count(), 0);
    }
}
