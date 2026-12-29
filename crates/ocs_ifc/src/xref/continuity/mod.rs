//! Consumer-owned IFC XREF persistence and bounded reconciliation. No UI or
//! process-global correspondence authority lives here.
// SPDX-License-Identifier: GPL-3.0-or-later
pub mod anchors;
pub mod bootstrap;
pub mod reconcile;
pub mod staging;
pub mod storage;
pub mod transaction;
pub mod wire;
