//! Consumer-owned IFC XREF persistence and bounded reconciliation. No UI or
//! process-global correspondence authority lives here.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::legacy;
pub mod anchors;
pub mod bootstrap;
pub mod reconcile;
#[cfg(not(target_arch = "wasm32"))]
pub mod reuse;
pub mod runtime;
pub mod storage;
pub mod transaction;
pub mod wire;
