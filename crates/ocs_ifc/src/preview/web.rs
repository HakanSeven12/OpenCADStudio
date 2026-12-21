//! Private transport between two WASM instances of the same OCS build.
//! Only the full response can supply CAD lines and comparison evidence.
use super::{
    raster::{self, Extent, Pixels},
    Full, PlanIndex, PlanModel,
};
use crate::{prepared_loader, shared_projection::ProjectedLines};
mod catalog;
pub(crate) use catalog::Prepared;
pub use catalog::{accept_features, needs_features};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

// Only two fixed layer names exist at this boundary. Send their roles so
// decoding never borrows a string from the temporary worker message.
#[derive(Serialize, Deserialize)]
enum Role {
    Cut,
    Visible,
}

impl Serialize for crate::PlanLine {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let role = match self.layer {
            crate::CUT_LAYER => Role::Cut,
            crate::PROJECTION_LAYER => Role::Visible,
            _ => return Err(serde::ser::Error::custom("Unexpected IFC line role")),
        };
        (self.start, self.end, role, &self.sources).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for crate::PlanLine {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let (start, end, role, sources) = <(_, _, Role, _)>::deserialize(d)?;
        let layer = match role {
            Role::Cut => crate::CUT_LAYER,
            Role::Visible => crate::PROJECTION_LAYER,
        };
        Ok(Self {
            start,
            end,
            layer,
            sources,
        })
    }
}

#[derive(Serialize, Deserialize)]
pub enum Request {
    Open(String),
    Features,
    Guide,
    Sketch(f64, f64, Option<Extent>),
    Exact(f64, f64, Option<Extent>),
}

#[derive(Serialize, Deserialize)]
pub struct Frame {
    pub image: Pixels,
    pub extent: Option<Extent>,
    pub count: usize,
}

#[derive(Serialize, Deserialize)]
pub struct Projection {
    revision: String,
    view: (f64, f64),
    lines: ProjectedLines,
}

impl Projection {
    pub fn bind(self, model: &Arc<PlanModel>, cut: f64, depth: f64) -> Result<Arc<Full>, String> {
        if self.revision != model.source_revision()
            || self.view != (cut, depth)
            || self
                .lines
                .evidence
                .as_ref()
                .is_none_or(|e| e.segments.len() != self.lines.lines.len())
        {
            return Err("IFC worker returned an unrelated projection".into());
        }
        Ok(Arc::new(Full {
            model: Arc::downgrade(model),
            origin: model.anchor,
            view: self.view,
            lines: self.lines,
        }))
    }
}

#[derive(Serialize, Deserialize)]
pub enum Reply {
    Opened(Box<catalog::Catalog>, Vec<(String, String)>),
    Features(String, Vec<catalog::Feature>),
    Guide(Option<(Pixels, [f64; 2])>),
    Sketch(Option<Frame>),
    Exact(Frame, Box<Projection>),
}

pub fn opened(reply: Reply, bytes: &[u8]) -> Result<Arc<PlanModel>, String> {
    let Reply::Opened(model, diagnostics) = reply else {
        return Err("Unexpected IFC model response".into());
    };
    prepared_loader::finish_model(bytes, Prepared::Remote(model), diagnostics).map(Arc::new)
}

#[derive(Default)]
pub struct Scene {
    model: Option<Arc<PlanModel>>,
    index: Option<PlanIndex>,
}

impl Scene {
    pub fn handle(&mut self, request: &[u8], bytes: &[u8]) -> Result<Vec<u8>, String> {
        let request: Request = bincode::deserialize(request).map_err(|e| e.to_string())?;
        if let Request::Open(label) = request {
            if self.model.is_some() {
                return Err("IFC worker already initialized".into());
            }
            let (model, diagnostics) =
                prepared_loader::prepare(bytes, &label, prepared_loader::Mode::Continuity(None))?;
            let reply = Reply::Opened(Box::new((&model).into()), diagnostics.clone());
            self.model = Some(Arc::new(prepared_loader::finish(
                bytes,
                (model, diagnostics),
            )?));
            return bincode::serialize(&reply).map_err(|e| e.to_string());
        }
        let model = self.model.as_ref().ok_or("Missing IFC model")?;
        let reply = match request {
            Request::Open(_) => unreachable!(),
            Request::Features => catalog::export(model)?,
            Request::Guide => {
                if self.index.is_none() {
                    self.index = super::index(model).ok();
                }
                Reply::Guide(self.index.as_ref().map(|index| {
                    let range = raster::range(index);
                    (raster::side(index, range), range)
                }))
            }
            Request::Sketch(cut, depth, extent) => {
                let sketch = self.index.as_ref().and_then(|i| i.sketch(cut, depth).ok());
                Reply::Sketch(sketch.map(|strokes| {
                    let (image, extent) = raster::plan(&strokes, extent, false);
                    Frame {
                        image,
                        extent,
                        count: strokes.len(),
                    }
                }))
            }
            Request::Exact(cut, depth, extent) => {
                let full = Full::project(model, cut, depth)?;
                let strokes = full.strokes().collect::<Vec<_>>();
                let (image, extent) = raster::plan(&strokes, extent, true);
                Reply::Exact(
                    Frame {
                        image,
                        extent,
                        count: full.len(),
                    },
                    Box::new(Projection {
                        revision: model.source_revision().to_owned(),
                        view: full.view,
                        lines: full.lines,
                    }),
                )
            }
        };
        bincode::serialize(&reply).map_err(|e| e.to_string())
    }
}
