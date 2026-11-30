//! What `Session` answers and changes that moved from the scene's
//! `modify.rs`: it reads and writes only the session.

use crate::*;


impl Session {
    pub fn solid_history_objects(
        &self,
        handle: Handle,
    ) -> Vec<(Handle, document::objects::ObjectType)> {
        let Some(graph) = self.document.solid_history_graph(handle) else {
            return Vec::new();
        };
        std::iter::once(graph.root)
            .chain(graph.nodes)
            .chain(graph.evaluation_graph)
            .filter_map(|object_handle| {
                self.document
                    .objects
                    .get(&object_handle)
                    .cloned()
                    .map(|object| (object_handle, object))
            })
            .collect()
    }
}
