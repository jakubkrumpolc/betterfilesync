//! Guard rails checked before Sync: some block it, some need confirmation.

use crate::compare::Comparison;
use crate::model::{Mode, PerSide, Side};
use crate::summary::Summary;
use serde::{Deserialize, Serialize};

/// More than this many removals on one side needs confirmation.
pub const LARGE_REMOVAL_FILES: u64 = 1_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Guard {
    /// Mirror from an empty source would wipe the destination.
    EmptySourceMirror,
    /// The side does not have room for what would be written.
    NotEnoughSpace { side: Side, need: u64, free: u64 },
    /// Many files would be removed; the user must confirm.
    LargeRemoval { side: Side, count: u64, of: u64 },
}

impl Guard {
    /// False only for `LargeRemoval`, which needs confirmation instead.
    pub fn is_blocking(&self) -> bool {
        !matches!(self, Guard::LargeRemoval { .. })
    }
}

/// Guards that fire, in order: empty source, space (left, right), removals (left, right).
pub fn check_guards(
    cmp: &Comparison,
    sum: &Summary,
    free: PerSide<u64>,
    keep_old: bool,
) -> Vec<Guard> {
    let mut out = Vec::new();
    let empty_source =
        cmp.mode == Mode::Mirror && cmp.entries.left == 0 && sum.side_files.right > 0;
    if empty_source {
        out.push(Guard::EmptySourceMirror);
    }
    for side in [Side::Left, Side::Right] {
        let (need, free) = (*sum.need_bytes(keep_old).get(side), *free.get(side));
        if need > free {
            out.push(Guard::NotEnoughSpace { side, need, free });
        }
    }
    // An empty-source mirror is already blocked; a removal prompt would only repeat it.
    for side in [Side::Left, Side::Right]
        .into_iter()
        .filter(|_| !empty_source)
    {
        let (count, of) = (*sum.remove_files.get(side), *sum.side_files.get(side));
        if count > LARGE_REMOVAL_FILES || count * 4 > of {
            out.push(Guard::LargeRemoval { side, count, of });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::compare;
    use crate::selection::Selection;
    use crate::summary::summarize;
    use crate::testutil::{key, tree, tree_owned};

    fn files(prefix: &str, n: usize) -> Vec<(String, u64, i64)> {
        (0..n).map(|i| (format!("{prefix}{i}"), 1, 100)).collect()
    }
    fn guards(c: &Comparison, free: u64) -> Vec<Guard> {
        check_guards(
            c,
            &summarize(c, &Selection::default()),
            PerSide::new(free, free),
            true,
        )
    }
    fn mirror(l: &[(String, u64, i64)], r: &[(String, u64, i64)]) -> Comparison {
        compare(Mode::Mirror, tree_owned(l), tree_owned(r), None)
    }

    #[test]
    fn mirror_from_empty_source_is_blocked() {
        let c = compare(Mode::Mirror, tree(&[]), tree(&[("a", 1, 100)]), None);
        assert_eq!(guards(&c, u64::MAX), [Guard::EmptySourceMirror]);
        assert!(Guard::EmptySourceMirror.is_blocking());
        assert!(
            guards(
                &compare(Mode::Update, tree(&[]), tree(&[("a", 1, 100)]), None),
                u64::MAX
            )
            .is_empty()
        );
        assert!(guards(&compare(Mode::Mirror, tree(&[]), tree(&[]), None), u64::MAX).is_empty());
    }

    #[test]
    fn more_than_1000_removals_need_confirmation() {
        let keep = files("k", 9_000);
        let r = |extra| {
            keep.iter()
                .cloned()
                .chain(files("x", extra))
                .collect::<Vec<_>>()
        };
        assert!(guards(&mirror(&keep, &r(1_000)), u64::MAX).is_empty());
        assert_eq!(
            guards(&mirror(&keep, &r(1_001)), u64::MAX),
            [Guard::LargeRemoval {
                side: Side::Right,
                count: 1_001,
                of: 10_001
            }]
        );
    }

    #[test]
    fn removing_more_than_a_quarter_needs_confirmation() {
        let r = |k, x| {
            files("k", k)
                .into_iter()
                .chain(files("x", x))
                .collect::<Vec<_>>()
        };
        assert!(guards(&mirror(&files("k", 6), &r(6, 2)), u64::MAX).is_empty());
        let g = guards(&mirror(&files("k", 5), &r(5, 3)), u64::MAX);
        assert_eq!(
            g,
            [Guard::LargeRemoval {
                side: Side::Right,
                count: 3,
                of: 8
            }]
        );
        assert!(!g[0].is_blocking());
    }

    #[test]
    fn files_replaced_by_folders_count_as_removals() {
        let c = compare(
            Mode::Mirror,
            tree(&[("a/", 0, 0), ("b", 1, 1)]),
            tree(&[("a", 1, 1), ("b", 1, 1)]),
            None,
        );
        assert_eq!(
            guards(&c, u64::MAX),
            [Guard::LargeRemoval {
                side: Side::Right,
                count: 1,
                of: 2
            }]
        );
    }

    #[test]
    fn left_out_removals_do_not_count() {
        let c = compare(
            Mode::Mirror,
            tree(&[("k", 1, 1)]),
            tree(&[("k", 1, 1), ("old/1", 1, 1), ("old/2", 1, 1)]),
            None,
        );
        let mut sel = Selection::default();
        sel.left_out.insert(key("old"));
        assert!(
            check_guards(
                &c,
                &summarize(&c, &sel),
                PerSide::new(u64::MAX, u64::MAX),
                true
            )
            .is_empty()
        );
    }

    #[test]
    fn not_enough_space_blocks_per_side() {
        let c = compare(Mode::Mirror, tree(&[("a", 30, 100)]), tree(&[]), None);
        assert_eq!(
            guards(&c, 29),
            [Guard::NotEnoughSpace {
                side: Side::Right,
                need: 30,
                free: 29
            }]
        );
        assert!(guards(&c, 30).is_empty());
        let c = compare(
            Mode::TwoWay,
            tree(&[("a", 10, 100)]),
            tree(&[("b", 20, 100)]),
            None,
        );
        assert_eq!(
            guards(&c, 15),
            [Guard::NotEnoughSpace {
                side: Side::Left,
                need: 20,
                free: 15
            }]
        );
    }
}
