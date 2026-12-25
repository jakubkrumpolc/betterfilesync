//! Turns a comparison plus the user's selection into an ordered list of operations.

use crate::compare::{Action, Comparison, Item};
use crate::kept::KeptFolders;
use crate::model::{Kind, Meta, Mode, PerSide, Side};
use crate::paths::{Key, RelPath};
use crate::selection::{Selection, present};
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub ops: Vec<Op>,
    pub bytes_total: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Op {
    /// The op's index in `Plan::ops`.
    pub id: usize,
    /// The key of the comparison item this op came from.
    pub key: Key,
    pub kind: OpKind,
    /// What the comparison saw of the file that the op removes or replaces.
    /// Without it, that file is always kept in the restore folder. A move's
    /// old file has none: the user was told that it moves, not that it goes.
    pub old: Option<Meta>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OpKind {
    Rename {
        on: Side,
        from: RelPath,
        to: RelPath,
    },
    Remove {
        on: Side,
        path: RelPath,
        kind: Kind,
    },
    CreateDir {
        on: Side,
        path: RelPath,
    },
    /// Renames `from`, a copy of the file that `path` is on the other side,
    /// to `path`. If it turns out to be another file, `path` is copied
    /// instead, and `from` is then removed only with `remove_old`.
    Move {
        on: Side,
        from: RelPath,
        path: RelPath,
        /// The source's meta at compare time.
        expect: Meta,
        remove_old: bool,
    },
    /// Writes to `from.other()`. `path` is the final name in the source's
    /// spelling, `replace` the target's spelling when a target existed and
    /// `expect` the source's meta at compare time.
    Copy {
        from: Side,
        path: RelPath,
        replace: Option<RelPath>,
        expect: Meta,
    },
}

impl OpKind {
    pub fn target_side(&self) -> Side {
        match self {
            OpKind::Rename { on, .. }
            | OpKind::Remove { on, .. }
            | OpKind::Move { on, .. }
            | OpKind::CreateDir { on, .. } => *on,
            OpKind::Copy { from, .. } => from.other(),
        }
    }

    /// The side the op reads from, when it is not the one it changes.
    pub fn source_side(&self) -> Option<Side> {
        match self {
            OpKind::Copy { from, .. } => Some(*from),
            OpKind::Move { on, .. } => Some(on.other()),
            _ => None,
        }
    }

    /// The path the op works on; for a rename, the old name, and for a move,
    /// the new one.
    pub fn path(&self) -> &RelPath {
        match self {
            OpKind::Rename { from, .. } => from,
            OpKind::Remove { path, .. }
            | OpKind::CreateDir { path, .. }
            | OpKind::Move { path, .. }
            | OpKind::Copy { path, .. } => path,
        }
    }

    /// Files are removed first, as one may be in the way of a move's new
    /// folder, and folders only once everything has been moved out of them.
    fn phase(&self) -> u8 {
        match self {
            OpKind::Rename { .. } => 0,
            OpKind::Remove {
                kind: Kind::File, ..
            } => 1,
            OpKind::Move { .. } => 2,
            OpKind::Remove {
                kind: Kind::Dir, ..
            } => 3,
            OpKind::CreateDir { .. } => 4,
            OpKind::Copy { .. } => 5,
        }
    }

    /// Whether this op and `other`, of another item, can run at the same
    /// time. What must come first is in an earlier phase, or for folders at
    /// another depth.
    pub(crate) fn runs_with(&self, other: &OpKind) -> bool {
        self.phase() == other.phase()
            && match self {
                OpKind::Rename { .. } => false,
                OpKind::Remove {
                    kind: Kind::Dir, ..
                }
                | OpKind::CreateDir { .. } => self.depth() == other.depth(),
                _ => true,
            }
    }

    fn depth(&self) -> usize {
        match self {
            OpKind::Rename { to, .. } => to.depth(),
            OpKind::Remove { path, .. }
            | OpKind::CreateDir { path, .. }
            | OpKind::Move { path, .. }
            | OpKind::Copy { path, .. } => path.depth(),
        }
    }
}

fn letter(side: Side) -> char {
    match side {
        Side::Left => 'L',
        Side::Right => 'R',
    }
}

impl fmt::Display for OpKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpKind::Rename { on, from, to } => {
                write!(
                    f,
                    "rename {} {} -> {}",
                    letter(*on),
                    from.as_str(),
                    to.as_str()
                )
            }
            OpKind::Remove { on, path, kind } => {
                let slash = if *kind == Kind::Dir { "/" } else { "" };
                write!(f, "remove {} {}{slash}", letter(*on), path.as_str())
            }
            OpKind::Move { on, from, path, .. } => {
                write!(
                    f,
                    "move {} {} -> {}",
                    letter(*on),
                    from.as_str(),
                    path.as_str()
                )
            }
            OpKind::CreateDir { on, path } => write!(f, "mkdir {} {}", letter(*on), path.as_str()),
            OpKind::Copy {
                from,
                path,
                replace,
                ..
            } => {
                let note = if replace.is_some() { " (replace)" } else { "" };
                write!(
                    f,
                    "copy {}->{} {}{note}",
                    letter(*from),
                    letter(from.other()),
                    path.as_str()
                )
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanOptions {
    /// The device names, used in "Keep both" names.
    pub labels: PerSide<String>,
}

/// `stem (from LABEL).ext`, then `stem (from LABEL 2).ext` and so on, until
/// `taken` is false for the name's key.
pub fn keep_both_name(path: &RelPath, label: &str, taken: &dyn Fn(&Key) -> bool) -> RelPath {
    let name = std::path::Path::new(path.name());
    let stem = name
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = name
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let parent = path.parent().unwrap_or_else(RelPath::root);
    (1..)
        .map(|n| {
            let tag = if n == 1 {
                label.to_string()
            } else {
                format!("{label} {n}")
            };
            parent.join(&format!("{stem} (from {tag}){ext}"))
        })
        .find(|candidate| !taken(&candidate.key()))
        .expect("an unbounded range always yields a free name")
}

pub fn build_plan(cmp: &Comparison, sel: &Selection, opts: &PlanOptions) -> Plan {
    let kept = KeptFolders::of(cmp, sel);
    let mut ops: Vec<(Key, OpKind)> = Vec::new();
    for (key, item) in &cmp.items {
        let mut push = |kind| ops.push((key.clone(), kind));
        match kept.apply(key, sel.effective_action(item)) {
            // The other half's op moves it.
            Action::Nothing | Action::MoveAway(_) => {}
            Action::Move(way) => {
                let old = item.moved.as_ref().and_then(|k| cmp.items.get(&**k));
                if let (Some(source), Some(old)) = (side_of(item, way.source()), old) {
                    push(OpKind::Move {
                        on: way.target(),
                        from: old.spelling(way.target()).clone(),
                        path: item.spelling(way.source()).clone(),
                        expect: source.meta,
                        remove_old: cmp.mode != Mode::Update,
                    });
                }
            }
            Action::Copy(way) | Action::Replace(way) => {
                expand_copy(item, way.source(), &mut push);
            }
            Action::Remove(side) => {
                if let Some(p) = side_of(item, side) {
                    push(OpKind::Remove {
                        on: side,
                        path: item.spelling(side).clone(),
                        kind: p.kind,
                    });
                }
            }
            Action::RenameCase(side) => push(OpKind::Rename {
                on: side,
                from: item.spelling(side).clone(),
                to: item.spelling(side.other()).clone(),
            }),
            Action::KeepBoth => {
                expand_keep_both(cmp, item, opts, &mut push);
            }
        }
    }
    // Stable sorts keep the item (key) order inside each group.
    ops.sort_by_key(|(_, k)| {
        let depth = match k {
            OpKind::Remove { .. } => usize::MAX - k.depth(),
            OpKind::Rename { .. } | OpKind::CreateDir { .. } => k.depth(),
            OpKind::Move { .. } | OpKind::Copy { .. } => 0,
        };
        (k.phase(), depth)
    });
    let bytes_total = ops
        .iter()
        .map(|(_, k)| match k {
            OpKind::Copy { expect, .. } => expect.size,
            _ => 0,
        })
        .sum();
    let ops = ops
        .into_iter()
        .enumerate()
        .map(|(id, (key, kind))| Op {
            id,
            old: old_file(&cmp.items[&key], &kind),
            key,
            kind,
        })
        .collect();
    Plan { ops, bytes_total }
}

/// See [`Op::old`].
fn old_file(item: &Item, op: &OpKind) -> Option<Meta> {
    let goes = matches!(
        op,
        OpKind::Remove {
            kind: Kind::File,
            ..
        } | OpKind::Copy {
            replace: Some(_),
            ..
        }
    );
    let there = present(item, op.target_side())?;
    (goes && there.kind == Kind::File).then_some(there.meta)
}

fn side_of(item: &Item, side: Side) -> Option<&crate::model::Present> {
    match side {
        Side::Left => item.left.as_ref(),
        Side::Right => item.right.as_ref(),
    }
}

/// Copy or replace from `src` to the other side.
fn expand_copy(item: &Item, src: Side, push: &mut dyn FnMut(OpKind)) {
    let tgt = src.other();
    let Some(source) = side_of(item, src) else {
        return;
    };
    let mut replace = None;
    if let Some(target) = side_of(item, tgt) {
        if target.kind == source.kind {
            if source.kind == Kind::Dir {
                return;
            }
            replace = Some(item.spelling(tgt).clone());
        } else {
            push(OpKind::Remove {
                on: tgt,
                path: item.spelling(tgt).clone(),
                kind: target.kind,
            });
        }
    }
    match source.kind {
        Kind::Dir => push(OpKind::CreateDir {
            on: tgt,
            path: item.spelling(src).clone(),
        }),
        Kind::File => push(OpKind::Copy {
            from: src,
            path: item.spelling(src).clone(),
            replace,
            expect: source.meta,
        }),
    }
}

fn expand_keep_both(
    cmp: &Comparison,
    item: &Item,
    opts: &PlanOptions,
    push: &mut dyn FnMut(OpKind),
) {
    let (Some(left), Some(right)) = (&item.left, &item.right) else {
        return;
    };
    let right_path = item.spelling(Side::Right);
    let renamed = keep_both_name(right_path, &opts.labels.right, &|k| {
        cmp.items.contains_key(k)
    });
    push(OpKind::Rename {
        on: Side::Right,
        from: right_path.clone(),
        to: renamed.clone(),
    });
    push(OpKind::Copy {
        from: Side::Right,
        path: renamed,
        replace: None,
        expect: right.meta,
    });
    push(OpKind::Copy {
        from: Side::Left,
        path: item.spelling(Side::Left).clone(),
        replace: None,
        expect: left.meta,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::compare;
    use crate::selection::Resolution;
    use crate::testutil::*;

    fn opts() -> PlanOptions {
        PlanOptions {
            labels: PerSide::new("This PC".into(), "HOMENAS".into()),
        }
    }
    fn lines(p: &Plan) -> Vec<String> {
        p.ops.iter().map(|o| o.kind.to_string()).collect()
    }

    #[test]
    fn ops_follow_phase_order() {
        let l = tree(&[
            ("Photo.JPG", 1, 100),
            ("new/n.txt", 3, 100),
            ("a.txt", 2, 200),
        ]);
        let r = tree(&[
            ("photo.jpg", 1, 100),
            ("old/sub/f", 1, 100),
            ("a.txt", 1, 100),
        ]);
        let p = build_plan(
            &compare(Mode::Mirror, l, r, None),
            &Selection::default(),
            &opts(),
        );
        assert_eq!(
            lines(&p),
            [
                "rename R photo.jpg -> Photo.JPG",
                "remove R old/sub/f",
                "remove R old/sub/",
                "remove R old/",
                "mkdir R new",
                "copy L->R a.txt (replace)",
                "copy L->R new/n.txt"
            ]
        );
        assert_eq!(p.bytes_total, 5);
        assert!(p.ops.iter().enumerate().all(|(i, o)| o.id == i));
    }

    #[test]
    fn mirror_kind_mismatch_removes_then_copies() {
        let p = build_plan(
            &compare(
                Mode::Mirror,
                tree(&[("x", 1, 100)]),
                tree(&[("x/inner", 1, 100)]),
                None,
            ),
            &Selection::default(),
            &opts(),
        );
        assert_eq!(
            lines(&p),
            ["remove R x/inner", "remove R x/", "copy L->R x"]
        );
        assert!(matches!(&p.ops[2].kind, OpKind::Copy { replace: None, .. }));
        assert_eq!(p.ops[1].key, key("x"));
        assert_eq!(p.ops[2].key, key("x"));
    }

    #[test]
    fn left_out_and_unresolved_items_produce_no_ops() {
        let c = compare(
            Mode::TwoWay,
            tree(&[("a", 1, 100), ("d/x", 1, 100)]),
            tree(&[("a", 2, 200)]),
            None,
        );
        let mut sel = Selection::default();
        sel.left_out.insert(key("d"));
        assert!(build_plan(&c, &sel, &opts()).ops.is_empty());
    }

    #[test]
    fn keep_both_renames_then_copies_both_ways() {
        let c = compare(
            Mode::TwoWay,
            tree(&[("a.txt", 1, 100)]),
            tree(&[("a.txt", 2, 200)]),
            None,
        );
        let mut sel = Selection::default();
        sel.resolutions.insert(key("a.txt"), Resolution::KeepBoth);
        let p = build_plan(&c, &sel, &opts());
        assert_eq!(
            lines(&p),
            [
                "rename R a.txt -> a (from HOMENAS).txt",
                "copy R->L a (from HOMENAS).txt",
                "copy L->R a.txt"
            ]
        );
        assert!(matches!(&p.ops[1].kind, OpKind::Copy { expect, .. } if *expect == m(2, 200)));
        assert!(p.ops.iter().all(|o| o.key == key("a.txt")));
    }

    #[test]
    fn keep_both_names_avoid_taken_names() {
        let taken = |k: &Key| *k == key("a (from HOMENAS).txt");
        assert_eq!(
            keep_both_name(&RelPath::new("d/a.txt"), "HOMENAS", &|_| false).as_str(),
            "d/a (from HOMENAS).txt"
        );
        assert_eq!(
            keep_both_name(&RelPath::new("a.txt"), "HOMENAS", &taken).as_str(),
            "a (from HOMENAS 2).txt"
        );
        assert_eq!(
            keep_both_name(&RelPath::new("Makefile"), "HOMENAS", &|_| false).as_str(),
            "Makefile (from HOMENAS)"
        );
        assert_eq!(
            keep_both_name(&RelPath::new(".bashrc"), "HOMENAS", &|_| false).as_str(),
            ".bashrc (from HOMENAS)"
        );
    }

    #[test]
    fn mirror_and_update_plans_never_target_the_left() {
        let l = tree(&[
            ("same", 1, 100),
            ("new", 1, 100),
            ("chg", 1, 200),
            ("Case", 1, 100),
            ("x", 1, 100),
        ]);
        let r = tree(&[
            ("same", 1, 100),
            ("chg", 2, 100),
            ("case", 1, 100),
            ("gone", 1, 100),
            ("x/y", 1, 100),
        ]);
        for mode in [Mode::Mirror, Mode::Update] {
            let p = build_plan(
                &compare(mode, l.clone(), r.clone(), None),
                &Selection::default(),
                &opts(),
            );
            assert!(
                p.ops.iter().all(|o| o.kind.target_side() == Side::Right),
                "{mode:?}"
            );
        }
    }
}
