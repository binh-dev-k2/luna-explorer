//! What a file operation actually changed, reported by the copy engine through
//! `IFileOperationProgressSink`, and the inverse of those changes (undo; undoing an undo is
//! redo). Conflict renames ("a (2).txt") and Recycle Bin locations come from the engine, so
//! undo touches exactly what was done.

use std::cell::RefCell;

use crate::path::{join, parent};
use windows::core::{implement, Ref, HRESULT, PCWSTR};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem, SIGDN,
    SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Renamed {
        from: String,
        to: String,
    },
    Moved {
        from: String,
        to: String,
    },
    Copied {
        to: String,
    },
    /// `bin` is the Recycle Bin item's shell parsing name.
    Recycled {
        from: String,
        bin: String,
    },
    Created {
        path: String,
    },
}

/// One step that reverses a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inverse {
    Rename {
        path: String,
        new_name: String,
    },
    /// Move `sources` into `dest`.
    Move {
        sources: Vec<String>,
        dest: String,
    },
    Recycle {
        paths: Vec<String>,
    },
    /// Put Recycle Bin items back: `(bin item, original path)`.
    Restore {
        items: Vec<(String, String)>,
    },
}

fn name_of(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or(path).to_owned()
}

/// The steps that undo `changes` (newest first, moves grouped by destination).
pub fn inverse(changes: &[Change]) -> Vec<Inverse> {
    let mut steps: Vec<Inverse> = Vec::new();
    for c in changes.iter().rev() {
        match c {
            Change::Renamed { from, to } => steps.push(Inverse::Rename {
                path: to.clone(),
                new_name: name_of(from),
            }),
            Change::Moved { from, to } => {
                let dest = parent(from).unwrap_or_default();
                match steps.last_mut() {
                    Some(Inverse::Move { sources, dest: d }) if *d == dest => {
                        sources.push(to.clone());
                    }
                    _ => steps.push(Inverse::Move {
                        sources: vec![to.clone()],
                        dest,
                    }),
                }
            }
            Change::Copied { to } | Change::Created { path: to } => match steps.last_mut() {
                Some(Inverse::Recycle { paths }) => paths.push(to.clone()),
                _ => steps.push(Inverse::Recycle {
                    paths: vec![to.clone()],
                }),
            },
            Change::Recycled { from, bin } => {
                let item = (bin.clone(), from.clone());
                match steps.last_mut() {
                    Some(Inverse::Restore { items }) => items.push(item),
                    _ => steps.push(Inverse::Restore { items: vec![item] }),
                }
            }
        }
    }
    steps
}

/// A short description for the status bar ("rename", "move 3 items"…).
pub fn describe(changes: &[Change]) -> (&'static str, usize) {
    let kind = match changes.first() {
        Some(Change::Renamed { .. }) => "rename",
        Some(Change::Moved { .. }) => "move",
        Some(Change::Copied { .. }) => "copy",
        Some(Change::Recycled { .. }) => "delete",
        Some(Change::Created { .. }) => "create",
        None => "",
    };
    (kind, changes.len())
}

fn display_name(item: &IShellItem, how: SIGDN) -> Option<String> {
    // SAFETY: The shell allocates the string; we copy it and free it once.
    unsafe {
        let p = item.GetDisplayName(how).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

fn path_of(item: Ref<IShellItem>) -> Option<String> {
    item.ok()
        .ok()
        .and_then(|i| display_name(i, SIGDN_FILESYSPATH))
}

/// Collects changes while an `IFileOperation` runs (advise it before `PerformOperations`).
#[implement(IFileOperationProgressSink)]
pub struct Sink {
    pub changes: RefCell<Vec<Change>>,
    pub access_denied: std::cell::Cell<bool>,
}

impl Sink {
    pub fn new() -> Self {
        Self {
            changes: RefCell::new(Vec::new()),
            access_denied: std::cell::Cell::new(false),
        }
    }

    fn note_hr(&self, hr: HRESULT) {
        if matches!(
            hr.0 as u32,
            0x8007_0005 | 0x8027_0002 | 0x8027_0020..=0x8027_0025
        ) {
            self.access_denied.set(true);
        }
    }
}

impl Default for Sink {
    fn default() -> Self {
        Self::new()
    }
}

fn ok(hr: HRESULT) -> bool {
    hr.is_ok()
}

impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: &PCWSTR,
        hr: HRESULT,
        created: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        self.note_hr(hr);
        if let (true, Some(from), Some(to)) = (ok(hr), path_of(item), path_of(created)) {
            self.changes.borrow_mut().push(Change::Renamed { from, to });
        }
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        if !crate::task_ops::sink_checkpoint() {
            return Err(windows::core::Error::from(HRESULT(0x8027_0000_u32 as i32)));
        }
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        hr: HRESULT,
        created: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        self.note_hr(hr);
        if let (true, Some(from), Some(to)) = (ok(hr), path_of(item), path_of(created)) {
            self.changes.borrow_mut().push(Change::Moved { from, to });
        }
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        if !crate::task_ops::sink_checkpoint() {
            return Err(windows::core::Error::from(HRESULT(0x8027_0000_u32 as i32)));
        }
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        hr: HRESULT,
        created: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        self.note_hr(hr);
        if let (true, Some(to)) = (ok(hr), path_of(created)) {
            self.changes.borrow_mut().push(Change::Copied { to });
        }
        Ok(())
    }
    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> windows::core::Result<()> {
        if !crate::task_ops::sink_checkpoint() {
            return Err(windows::core::Error::from(HRESULT(0x8027_0000_u32 as i32)));
        }
        Ok(())
    }
    fn PostDeleteItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        hr: HRESULT,
        created: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        self.note_hr(hr);
        // `created` is the item in the Recycle Bin; a permanent delete has none.
        let bin = created
            .ok()
            .ok()
            .and_then(|i| display_name(i, SIGDN_DESKTOPABSOLUTEPARSING));
        if let (true, Some(from), Some(bin)) = (ok(hr), path_of(item), bin) {
            self.changes
                .borrow_mut()
                .push(Change::Recycled { from, bin });
        }
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        hr: HRESULT,
        created: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        if let (true, Some(path)) = (ok(hr), path_of(created)) {
            self.changes.borrow_mut().push(Change::Created { path });
        }
        Ok(())
    }
    fn UpdateProgress(&self, iworktotal: u32, iworkssofar: u32) -> windows::core::Result<()> {
        if !crate::task_ops::sink_checkpoint() {
            return Err(windows::core::Error::from(HRESULT(0x8027_0000_u32 as i32)));
        }
        crate::task_ops::sink_notify(iworkssofar, iworktotal, self.changes.borrow().len());
        Ok(())
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Full path of `name` in the folder of `path` (rename targets).
pub fn sibling(path: &str, name: &str) -> String {
    join(&parent(path).unwrap_or_default(), name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverses_reverse_order_and_group() {
        let changes = vec![
            Change::Moved {
                from: r"C:\a\x.txt".into(),
                to: r"D:\b\x.txt".into(),
            },
            Change::Moved {
                from: r"C:\a\y.txt".into(),
                to: r"D:\b\y (2).txt".into(),
            },
            Change::Renamed {
                from: r"D:\b\z.txt".into(),
                to: r"D:\b\zz.txt".into(),
            },
        ];
        assert_eq!(
            inverse(&changes),
            vec![
                Inverse::Rename {
                    path: r"D:\b\zz.txt".into(),
                    new_name: "z.txt".into()
                },
                Inverse::Move {
                    sources: vec![r"D:\b\y (2).txt".into(), r"D:\b\x.txt".into()],
                    dest: r"C:\a".into()
                },
            ]
        );
        let copies = vec![
            Change::Copied {
                to: r"C:\a.txt".into(),
            },
            Change::Created {
                path: r"C:\New folder".into(),
            },
        ];
        assert_eq!(
            inverse(&copies),
            vec![Inverse::Recycle {
                paths: vec![r"C:\New folder".into(), r"C:\a.txt".into()]
            }]
        );
        let bin = vec![Change::Recycled {
            from: r"C:\a.txt".into(),
            bin: "::{645FF040}\\$R1.txt".into(),
        }];
        assert_eq!(
            inverse(&bin),
            vec![Inverse::Restore {
                items: vec![("::{645FF040}\\$R1.txt".into(), r"C:\a.txt".into())]
            }]
        );
        assert_eq!(describe(&bin), ("delete", 1));
        assert_eq!(
            describe(&[Change::Created {
                path: r"C:\a".into()
            }]),
            ("create", 1)
        );
        assert_eq!(sibling(r"C:\a\b.txt", "c.txt"), r"C:\a\c.txt");
    }
}
