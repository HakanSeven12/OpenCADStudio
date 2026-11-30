//! The drawing's named parameters (`ocs_session::named_parameters`), and
//! the scene's access to its table.

pub use ocs_session::named_parameters::*;

use super::Scene;

impl Scene {
    /// The document's named-parameter table. Use
    /// [`Scene::named_parameters_mut`] to
    /// define/redefine/remove a parameter.
    pub fn named_parameters(&self) -> &ParameterTable {
        &self.parametrics.named_parameters
    }

    pub fn named_parameters_mut(&mut self) -> &mut ParameterTable {
        &mut self.parametrics.named_parameters
    }
}
