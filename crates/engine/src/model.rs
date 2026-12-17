//! Core data types shared by every engine module.

use crate::paths::RelPath;
use serde::{Deserialize, Serialize};

/// Two files differ when their mtimes are more than this far apart.
pub const TIME_TOLERANCE_NS: i64 = 2_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Mode {
    Mirror,
    Update,
    TwoWay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Kind {
    File,
    Dir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub size: u64,
    pub mtime_ns: i64,
    pub readonly: bool,
    pub hidden: bool,
}

impl Meta {
    /// Same size and mtimes within the tolerance.
    pub fn same_content(&self, other: &Meta) -> bool {
        self.size == other.size
            && self.mtime_ns.abs_diff(other.mtime_ns) <= TIME_TOLERANCE_NS as u64
    }

    /// True when this file's mtime is more than the tolerance after `other`'s.
    pub fn newer_than(&self, other: &Meta) -> bool {
        self.mtime_ns.saturating_sub(other.mtime_ns) > TIME_TOLERANCE_NS
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub path: RelPath,
    pub kind: Kind,
    pub meta: Meta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Present {
    pub kind: Kind,
    pub meta: Meta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PerSide<T> {
    pub left: T,
    pub right: T,
}

impl<T> PerSide<T> {
    pub fn new(left: T, right: T) -> PerSide<T> {
        PerSide { left, right }
    }

    pub fn get(&self, side: Side) -> &T {
        match side {
            Side::Left => &self.left,
            Side::Right => &self.right,
        }
    }

    pub fn get_mut(&mut self, side: Side) -> &mut T {
        match side {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(size: u64, secs: i64) -> Meta {
        Meta {
            size,
            mtime_ns: secs * 1_000_000_000,
            readonly: false,
            hidden: false,
        }
    }
    #[test]
    fn same_content_allows_two_seconds() {
        let a = m(10, 1000);
        assert!(a.same_content(&m(10, 1002)));
        assert!(!a.same_content(&Meta {
            mtime_ns: 1_002_000_000_001,
            ..a
        }));
        assert!(!a.same_content(&m(11, 1000)));
    }
    #[test]
    fn newer_than_needs_more_than_two_seconds() {
        assert!(m(1, 103).newer_than(&m(1, 100)));
        assert!(!m(1, 102).newer_than(&m(1, 100)));
    }
}
