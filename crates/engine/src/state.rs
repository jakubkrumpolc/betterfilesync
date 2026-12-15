//! Per-pair sync state types (the store arrives with the engine facade).

use crate::model::{Kind, Meta};
use crate::paths::{Key, RelPath};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What was in sync after the last Two-way or Update run.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairState {
    pub entries: BTreeMap<Key, StateEntry>,
}

/// This key was present and in sync on both sides after the last run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StateEntry {
    pub path: RelPath,
    pub kind: Kind,
    pub left: Meta,
    pub right: Meta,
}
