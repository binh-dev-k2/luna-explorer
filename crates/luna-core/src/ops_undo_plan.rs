//! Batch planner for inverse undo/redo operations.

use crate::ops_track::Change;
use crate::path::parent;

pub(super) enum Batch {
    Rename {
        change: Change,
        path: String,
        new_name: String,
    },
    Move {
        dest: String,
        items: Vec<(Change, String)>,
    },
    Recycle {
        items: Vec<(Change, String)>,
    },
    Restore {
        items: Vec<(Change, String, String)>,
    },
}

fn name_of(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or(path).to_owned()
}

/// Groups `changes` in reverse chronological order so each batch maps to one `IFileOperation`.
pub(super) fn plan_batches(changes: &[Change]) -> Vec<Batch> {
    let mut batches: Vec<Batch> = Vec::new();
    for c in changes.iter().rev() {
        match c {
            Change::Renamed { from, to } => batches.push(Batch::Rename {
                change: c.clone(),
                path: to.clone(),
                new_name: name_of(from),
            }),
            Change::Moved { from, to } => {
                let dest = parent(from).unwrap_or_default();
                let entry = (c.clone(), to.clone());
                match batches.last_mut() {
                    Some(Batch::Move { dest: d, items }) if *d == dest => items.push(entry),
                    _ => batches.push(Batch::Move {
                        dest,
                        items: vec![entry],
                    }),
                }
            }
            Change::Copied { to } | Change::Created { path: to } => {
                let entry = (c.clone(), to.clone());
                match batches.last_mut() {
                    Some(Batch::Recycle { items }) => items.push(entry),
                    _ => batches.push(Batch::Recycle { items: vec![entry] }),
                }
            }
            Change::Recycled { from, bin } => {
                let entry = (c.clone(), bin.clone(), from.clone());
                match batches.last_mut() {
                    Some(Batch::Restore { items }) => items.push(entry),
                    _ => batches.push(Batch::Restore { items: vec![entry] }),
                }
            }
        }
    }
    batches
}

pub(super) fn batch_changes(batch: &Batch) -> Vec<Change> {
    match batch {
        Batch::Rename { change, .. } => vec![change.clone()],
        Batch::Move { items, .. } | Batch::Recycle { items } => {
            items.iter().map(|(c, _)| c.clone()).collect()
        }
        Batch::Restore { items } => items.iter().map(|(c, _, _)| c.clone()).collect(),
    }
}

/// The Recycle Bin's info file for a recycled item: `$Rxxxx.ext` -> `$Ixxxx.ext`.
pub(super) fn bin_info_file(bin: &str) -> Option<String> {
    let (dir, name) = bin.rsplit_once('\\')?;
    Some(format!("{dir}\\$I{}", name.strip_prefix("$R")?))
}
