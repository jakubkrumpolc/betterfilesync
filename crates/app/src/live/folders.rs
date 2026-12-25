//! The folders a plan works in, with how far each one is. Every change goes
//! up to the root when it happens, so a page of rows costs nothing but the
//! rows, however many files there are.

use super::{copy_size, is_file};
use crate::views::{LiveFolderPage, LiveFolderState, LiveFolderView, rel_display};
use filesync_engine::{Kind, OpKind, Plan, RelPath};
use std::collections::{HashMap, HashSet};

pub(super) enum Change {
    Started,
    Bytes(u64),
    /// `held`: it never ran, because of a problem with another op.
    Ended {
        problem: bool,
        held: bool,
    },
}

#[derive(Default, Clone)]
struct Tally {
    ops: u32,
    started: u32,
    ended: u32,
    files: u32,
    files_started: u32,
    files_done: u32,
    bytes: u64,
    bytes_done: u64,
    problems: u32,
    held: u32,
}

impl Tally {
    fn plan(&mut self, file: bool, bytes: u64) {
        self.ops += 1;
        self.files += u32::from(file);
        self.bytes += bytes;
    }

    fn apply(&mut self, change: &Change, file: bool) {
        match change {
            Change::Started => {
                self.started += 1;
                self.files_started += u32::from(file);
            }
            Change::Bytes(n) => self.bytes_done += n,
            Change::Ended { problem, held } => {
                self.ended += 1;
                self.files_done += u32::from(file);
                self.problems += u32::from(*problem);
                self.held += u32::from(*held);
            }
        }
    }

    /// `over` once the run has ended: what is left won't come any more.
    fn state(&self, over: bool) -> LiveFolderState {
        // Folders are all created before the first copy, so one with files
        // is reached when its files are.
        let reached = if self.files > 0 {
            self.files_started + self.files_done
        } else {
            self.started + self.ended
        };
        if self.ended == self.ops {
            // Where the problem itself shows, nothing more needs saying.
            if self.held > 0 && self.problems == 0 {
                LiveFolderState::NotDone
            } else {
                LiveFolderState::Done
            }
        } else if over {
            LiveFolderState::NotDone
        } else if reached == 0 {
            LiveFolderState::Waiting
        } else {
            LiveFolderState::Running
        }
    }
}

struct Folder {
    /// As on disk; `""` is the root.
    path: RelPath,
    parent: Option<u32>,
    /// In the order of their names, once built.
    children: Vec<u32>,
    /// Everything in it.
    all: Tally,
    /// The files directly in it.
    loose: Tally,
}

/// Where an op counts.
#[derive(Clone, Copy)]
struct Place {
    folder: u32,
    /// Directly in the folder, rather than about the folder itself.
    loose: bool,
    file: bool,
}

#[derive(Default)]
pub(super) struct Folders {
    /// The root comes first. Empty without a plan.
    folders: Vec<Folder>,
    by_key: HashMap<String, u32>,
    /// By op id.
    places: Vec<Place>,
}

/// The parent of a `/`-separated path; `""` for one at the top.
fn parent_of(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..i])
}

impl Folders {
    pub fn new(plan: &Plan) -> Folders {
        let mut f = Folders::default();
        f.add("", "");
        // Copies come last and by folder, so the next is often in the same.
        let mut last: Option<(String, u32)> = None;
        for op in &plan.ops {
            let (key, path) = (op.key.as_str(), op.kind.path().as_str());
            let about_folder = matches!(
                op.kind,
                OpKind::CreateDir { .. }
                    | OpKind::Remove {
                        kind: Kind::Dir,
                        ..
                    }
            );
            let folder = if about_folder {
                f.add(key, path)
            } else {
                let parent = parent_of(key);
                match &last {
                    Some((k, id)) if k == parent => *id,
                    _ => {
                        let id = f.add(parent, parent_of(path));
                        last = Some((parent.to_string(), id));
                        id
                    }
                }
            };
            let place = Place {
                folder,
                loose: !about_folder,
                file: is_file(&op.kind),
            };
            let bytes = copy_size(&op.kind).unwrap_or(0);
            f.up_from(&place, |tally| tally.plan(place.file, bytes));
            f.places.push(place);
        }
        f.sort();
        f
    }

    /// The folder with this key, made with its parents if it is new.
    fn add(&mut self, key: &str, path: &str) -> u32 {
        if let Some(&id) = self.by_key.get(key) {
            return id;
        }
        let parent = (!key.is_empty()).then(|| self.add(parent_of(key), parent_of(path)));
        let id = super::count(self.folders.len());
        self.folders.push(Folder {
            path: RelPath::new(path),
            parent,
            children: Vec::new(),
            all: Tally::default(),
            loose: Tally::default(),
        });
        if let Some(parent) = parent {
            self.folders[parent as usize].children.push(id);
        }
        self.by_key.insert(key.to_string(), id);
        id
    }

    /// Children in the order of their keys, like the compare screen's rows.
    fn sort(&mut self) {
        let mut keys = vec![""; self.folders.len()];
        for (key, &id) in &self.by_key {
            keys[id as usize] = key;
        }
        for folder in &mut self.folders {
            folder
                .children
                .sort_unstable_by_key(|&id| keys[id as usize]);
        }
    }

    /// Runs `f` on every tally `place` counts in.
    fn up_from(&mut self, place: &Place, mut f: impl FnMut(&mut Tally)) {
        if place.loose {
            f(&mut self.folders[place.folder as usize].loose);
        }
        let mut at = Some(place.folder);
        while let Some(id) = at {
            let folder = &mut self.folders[id as usize];
            f(&mut folder.all);
            at = folder.parent;
        }
    }

    pub fn change(&mut self, op: usize, change: Change) {
        if let Some(&place) = self.places.get(op) {
            self.up_from(&place, |tally| tally.apply(&change, place.file));
        }
    }

    /// The rows `offset..offset + limit` with the folders in `open` opened.
    /// `over` once the run has ended.
    pub fn page(
        &self,
        open: &[RelPath],
        over: bool,
        offset: usize,
        limit: usize,
    ) -> LiveFolderPage {
        let open: HashSet<u32> = open
            .iter()
            .filter_map(|p| self.by_key.get(p.key().as_str()).copied())
            .collect();
        let mut list = Rows {
            folders: self,
            open,
            over,
            offset,
            limit,
            total: 0,
            rows: Vec::new(),
        };
        if !self.folders.is_empty() {
            list.under(0, 1);
        }
        LiveFolderPage {
            rows: list.rows,
            total: super::count(list.total),
        }
    }
}

/// Walks the open folders, and makes only the rows that are asked for.
struct Rows<'a> {
    folders: &'a Folders,
    open: HashSet<u32>,
    over: bool,
    offset: usize,
    limit: usize,
    total: usize,
    rows: Vec<LiveFolderView>,
}

impl Rows<'_> {
    fn under(&mut self, id: u32, level: u32) {
        let folder = &self.folders.folders[id as usize];
        for &child in &folder.children {
            let f = &self.folders.folders[child as usize];
            let opened = !f.children.is_empty() && self.open.contains(&child);
            self.row(f, &f.all, level, false, opened);
            if opened {
                self.under(child, level + 1);
            }
        }
        if folder.loose.ops > 0 {
            self.row(folder, &folder.loose, level, true, false);
        }
    }

    fn row(&mut self, f: &Folder, tally: &Tally, level: u32, loose_files: bool, open: bool) {
        let at = self.total;
        self.total += 1;
        if at < self.offset || self.rows.len() >= self.limit {
            return;
        }
        self.rows.push(LiveFolderView {
            path: rel_display(&f.path),
            name: if loose_files {
                String::new()
            } else {
                f.path.name().to_string()
            },
            level,
            loose_files,
            has_subfolders: !loose_files && !f.children.is_empty(),
            open,
            files: tally.files,
            files_done: tally.files_done,
            bytes: tally.bytes,
            bytes_done: tally.bytes_done,
            problems: tally.problems,
            state: tally.state(self.over),
        });
    }
}
