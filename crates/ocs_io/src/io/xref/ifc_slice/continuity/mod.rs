//! Host side of IFC XREF persistence and reconciliation; the document side is
//! `ocs_ifc::xref::continuity`. No UI or process-global authority lives here.
// SPDX-License-Identifier: GPL-3.0-or-later
pub use ocs_ifc::xref::continuity::{
    anchors, bootstrap, reconcile, staging, storage, transaction, wire,
};
#[cfg(not(target_arch = "wasm32"))]
pub mod reuse;
pub mod runtime;
