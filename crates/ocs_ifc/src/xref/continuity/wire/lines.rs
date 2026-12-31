// SPDX-License-Identifier: GPL-3.0-or-later
//! Stream the high-cardinality part of a saved view. Keep the same field
//! order as the sorted serde_json maps used by the original packet writer.
use super::*;
use serde::{ser::SerializeMap, Serialize, Serializer};

#[derive(Serialize)]
struct Id<'a> {
    scheme: &'a str,
    value: &'a str,
}
fn id(p: &PersistentId) -> Id<'_> {
    Id {
        scheme: &p.scheme,
        value: &p.value,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Label<'a> {
    Persistent(Id<'a>),
    Local(&'a str),
}
fn label(p: &Identity) -> Label<'_> {
    match p {
        Identity::Persistent(p) => Label::Persistent(id(p)),
        Identity::SnapshotLocal(s) => Label::Local(s),
    }
}

#[derive(Serialize)]
struct Key<'a> {
    identity: Label<'a>,
    source: Id<'a>,
}
#[derive(Serialize)]
struct Appearance<'a> {
    style: Option<&'a str>,
    tone: &'static str,
}
fn appearance(p: &Presentation) -> Appearance<'_> {
    Appearance {
        style: p.style.as_deref(),
        tone: match p.tone {
            Tone::Normal => "normal",
            Tone::Faint => "faint",
        },
    }
}

#[derive(Serialize)]
struct Contributor<'a> {
    kind: &'static str,
    material: Option<Key<'a>>,
    object: Key<'a>,
    part: Option<Label<'a>>,
    presentation: Appearance<'a>,
}
struct Contributors<'a>(&'a [ComparisonContributor]);
impl Serialize for Contributors<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.0.iter().map(|c| Contributor {
            kind: jkind(c.kind),
            material: c.material.as_ref().map(|m| Key {
                identity: label(&m.identity),
                source: id(&m.source),
            }),
            object: Key {
                identity: label(&c.object.identity),
                source: id(&c.object.source),
            },
            part: c.part.as_ref().map(label),
            presentation: appearance(&c.presentation),
        }))
    }
}

#[derive(Serialize)]
struct Line<'a> {
    contributors: Contributors<'a>,
    eligibility: Value,
    ends: &'a [[f64; 2]; 2],
    presentation: Appearance<'a>,
    role: &'static str,
}
struct Lines<'a>(&'a [ComparisonLine]);
impl Serialize for Lines<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.0.iter().map(|l| Line {
            contributors: Contributors(&l.contributors),
            eligibility: jeligibility(&l.eligibility),
            ends: &l.ends_metres,
            presentation: appearance(&l.presentation),
            role: match l.role {
                ProjectionRole::Cut => "cut",
                ProjectionRole::Projected => "projected",
            },
        }))
    }
}

// Fill the view.lines slot while serializing, without building another JSON
// tree or relying on string substitution in user-provided data.
struct WithField<'a, T>(&'a Value, &'static str, T);
impl<T: Serialize> Serialize for WithField<'_, T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let fields = self
            .0
            .as_object()
            .ok_or_else(|| serde::ser::Error::custom("Expected a snapshot object"))?;
        if !fields.contains_key(self.1) {
            return Err(serde::ser::Error::custom("Missing snapshot field"));
        }
        let mut map = s.serialize_map(Some(fields.len()))?;
        for (k, v) in fields {
            if k == self.1 {
                map.serialize_entry(k, &self.2)?;
            } else {
                map.serialize_entry(k, v)?;
            }
        }
        map.end()
    }
}

pub(super) fn encode(payload: &Value, lines: &[ComparisonLine]) -> Result<Vec<u8>, String> {
    let view = WithField(&payload["view"], "lines", Lines(lines));
    serde_json::to_vec(&WithField(payload, "view", view)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::super::original::jline;
    use super::*;

    #[test]
    fn ifc_streamed_lines_match_original_bytes() {
        let source = PersistentId {
            scheme: "a".into(),
            value: "b".into(),
        };
        let local = Identity::SnapshotLocal("window \"Ø\"".into());
        let presentation = Presentation {
            tone: Tone::Faint,
            style: Some("a\nb".into()),
        };
        let contributor = ComparisonContributor {
            object: ObjectKey {
                source: source.clone(),
                identity: Identity::Persistent(source.clone()),
            },
            part: Some(local.clone()),
            material: Some(ScopedIdentity {
                source,
                identity: local,
            }),
            kind: DerivationKind::SilhouetteEdge,
            presentation: presentation.clone(),
        };
        let mut line = ComparisonLine {
            contributors: vec![contributor.clone(), contributor],
            ends_metres: [[-0.0, 0.1], [1.0, 1.0e-7]],
            eligibility: LineEligibility::Ineligible(IneligibilityReason::SnapshotLocalIdentity),
            role: ProjectionRole::Projected,
            presentation,
        };
        let first = line.clone();
        line.contributors[0].material = None;
        line.contributors[0].part = None;
        line.presentation = Presentation {
            tone: Tone::Normal,
            style: None,
        };
        line.eligibility = LineEligibility::Eligible;
        line.role = ProjectionRole::Cut;
        let lines = [first, line];
        let mut payload = json!({"view":{"lines":null,"context":"lines"},"schema":4});
        for slice in [&lines[..0], &lines[..]] {
            let actual = encode(&payload, slice).unwrap();
            payload["view"]["lines"] = Value::Array(slice.iter().map(jline).collect());
            assert_eq!(actual, serde_json::to_vec(&payload).unwrap());
        }
    }
}
