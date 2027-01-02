//! Plugins that exchange no codec type (API v90, #5337).
//!
//! The wire is bincode of the messages, so two builds that disagree on a codec
//! type can't exchange a message that holds one, and a plugin is matched on
//! `version_info::wire_schema` for that. A plugin that says it is
//! [`codec_free`](crate::host::BuiltinPlugin::codec_free) is not, so what
//! would cross with a codec type in it is stopped here, on the plugin's side
//! and before a byte is written: always, not only when the schemas differ, so
//! that its author sees it at the first try.

use std::sync::atomic::{AtomicBool, Ordering};

use super::protocol::{HostResponse, PluginRequest};
use super::transport::TransportError;
use crate::host::{CommandStep, TableOperation};

/// One plugin runs per process.
static CODEC_FREE: AtomicBool = AtomicBool::new(false);

pub(crate) fn declare() {
    CODEC_FREE.store(true, Ordering::Relaxed);
}

/// Refuses `request` when this process's plugin is codec-free and the request
/// or its answer carries a codec type.
pub(crate) fn check_request(request: &PluginRequest) -> Result<(), TransportError> {
    match carries_codec_type(request).filter(|_| CODEC_FREE.load(Ordering::Relaxed)) {
        Some(name) => Err(TransportError::Io(std::io::Error::other(refusal(name)))),
        None => Ok(()),
    }
}

/// `response`, or an error in its place when this process's plugin is
/// codec-free and the response carries a codec type.
pub(crate) fn check_response(response: HostResponse) -> HostResponse {
    if CODEC_FREE.load(Ordering::Relaxed) && response_carries_codec_type(&response) {
        let error = refusal("an entity in a command step or a grip answer");
        eprintln!("[plugin] {error}");
        return HostResponse::Error(error);
    }
    response
}

fn refusal(what: &str) -> String {
    format!(
        "{what} exchanges the codec's types, and this plugin says it is codec_free; use the \
         drawing.*@1 operations (ocs_plugin_api::drawing)"
    )
}

/// The request's name when it, or what the host answers, holds a codec type.
/// Every variant is named, so a new one has to be put on a side. A `Handle` is
/// a plain number on the wire and counts as none.
fn carries_codec_type(request: &PluginRequest) -> Option<&'static str> {
    use PluginRequest as R;
    Some(match request {
        R::AddEntity(_) => "add_entity",
        R::AddEntities(_) => "add_entities",
        R::UpdateEntity(_) => "update_entity",
        R::UpdateEntities(_) => "update_entities",
        R::UpdateEntitiesTransaction { .. } => "update_entities_transaction",
        R::GetEntitiesBatch { .. } => "entities_batch",
        R::EntityBounds { .. } => "entity_bounds",
        R::QueryEntities { .. } => "query_entities",
        R::DocumentSnapshot => "document",
        R::OpenDocumentView | R::OpenDocumentViewV4 { .. } => "document_view",
        R::ReadRecord { .. } => "read_record",
        R::WriteRecord { .. } => "write_record",
        R::CreateXRecord { .. } => "create_xrecord",
        R::ReadXRecord { .. } | R::ReadXRecords { .. } => "read_xrecord",
        R::UpdateXRecord { .. } | R::UpdateXRecords { .. } => "update_xrecord",
        R::DeleteXRecord { .. } => "delete_xrecord",
        R::ListXRecordsWithEntries { .. } => "list_xrecords_with_entries",
        R::AddLayer(_) => "add_layer",
        R::ModifyLayer(_) => "modify_layer",
        R::TableOperation { operation } => match operation {
            TableOperation::LayerCreate { .. }
            | TableOperation::LayerModify { .. }
            | TableOperation::LayerViewportColor { .. }
            | TableOperation::BlockEntityAdd { .. } => "this table_operation",
            _ => return None,
        },
        R::PushInfo(_)
        | R::PushOutput(_)
        | R::PushError(_)
        | R::RemoveEntity { .. }
        | R::RemoveEntities { .. }
        | R::BumpGeometry
        | R::RemoveRecord { .. }
        | R::PushUndo { .. }
        | R::SetDirty
        | R::StartInteractive { .. }
        | R::CloseDocumentViewV4 { .. }
        | R::GetTabId
        | R::DocumentPath { .. }
        | R::ExecuteCommand(_)
        | R::GetSystemVariable { .. }
        | R::SetSystemVariable { .. }
        | R::GetSelection
        | R::SetSelection { .. }
        | R::SolidOperation { .. }
        | R::RunCommand { .. }
        | R::ListXRecords { .. }
        | R::SetReferenceOnly { .. }
        | R::EntityGrips { .. }
        | R::GripDrag { .. }
        | R::SetPluginGrips { .. }
        | R::SetPluginGripsRef { .. }
        | R::SetPluginGripsBased { .. }
        | R::CreateConstraint { .. }
        | R::StageParametricChain { .. }
        | R::SampleParametric { .. }
        | R::ValidateParametricChain { .. }
        | R::RegisterPluginClass { .. }
        | R::StagePluginClassInstance { .. }
        | R::PluginClassInstanceProperties { .. }
        | R::ShowDialog(_)
        | R::RegisterPanel(_)
        | R::UpdatePanel { .. }
        | R::UpdatePanelValues { .. }
        | R::TogglePanel { .. }
        | R::PanelSnapshot { .. }
        | R::RefreshPanelTable { .. }
        | R::PanelSurfacePublish { .. }
        | R::PanelSurfacePatch { .. }
        | R::PanelSurfacePage { .. }
        | R::PanelSurfaceTablePatch { .. }
        | R::BeginUndoGroup { .. }
        | R::BeginUndoGroupJoining { .. }
        | R::EndUndoGroup
        | R::RegisterQuadPanels { .. }
        | R::UnregisterQuadPanels { .. }
        | R::SetGeoLocation { .. }
        | R::RemoveGeoLocation
        | R::Xrefs
        | R::SetRibbonEnabled { .. }
        | R::SetStatusText { .. }
        | R::OpInvoke { .. }
        | R::RegisterCommandName(_)
        | R::UnregisterCommandName(_)
        | R::PlotMediaNames { .. }
        | R::SetDrawOrder { .. }
        | R::SetSelectionProperties { .. }
        | R::SetEditableSelectionProperties { .. }
        | R::SetSelectionPropertiesLayout { .. }
        | R::SetMapSources { .. }
        | R::AddMapTiles { .. } => return None,
    })
}

fn response_carries_codec_type(response: &HostResponse) -> bool {
    let commits = |step: &CommandStep| {
        matches!(
            step,
            CommandStep::Commit(_)
                | CommandStep::CommitAndEnd(_)
                | CommandStep::CommitMany(_)
                | CommandStep::CommitManyAndEnd(_)
        )
    };
    match response {
        HostResponse::CommandStep(step) | HostResponse::UndoStep(Some(step)) => commits(step),
        HostResponse::CustomGrip(answer) => !answer.live_entities.is_empty(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::Handle;

    #[test]
    fn requests_with_an_entity_are_told_from_those_without() {
        let line = document::EntityType::Line(document::entities::Line::new());
        assert_eq!(carries_codec_type(&PluginRequest::AddEntity(line.clone())), Some("add_entity"));
        let table = |operation| carries_codec_type(&PluginRequest::TableOperation { operation });
        assert!(table(TableOperation::BlockEntityAdd { block: "B".into(), entity: line.clone() })
            .is_some());
        assert!(table(TableOperation::LayerSetCurrent { name: "0".into() }).is_none());
        assert!(response_carries_codec_type(&HostResponse::CommandStep(Box::new(
            CommandStep::Commit(line)
        ))));
        assert!(!response_carries_codec_type(&HostResponse::CommandStep(Box::new(
            CommandStep::Dispatch("LINE".into())
        ))));
        // A codec-free plugin still gets handles in notifications.
        assert_eq!(bincode::serialize(&Handle::new(0x2F1)).unwrap(), 0x2F1u64.to_le_bytes());
    }
}
