//! Interactive conflict resolution for Copy/Move with folder merge, numbered keep-both,
//! batched `IFileOperation` transfer (progress + cancel), same-folder copy without prompting,
//! and lossless Replace (moves overwritten files to Recycle Bin, prompting before permanent delete).

use std::path::Path;
use std::time::UNIX_EPOCH;

use super::{
    execute_tracked_partial, flags, perform_tracked, shell_item, win_err, OpKind, OpOutcome,
    OpRequest, Tracked,
};
use crate::ops_track::Change;
use crate::path::{join, to_wide_z};
use crate::CoreError;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::Shell::{FileOperation, IFileOperation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictChoice {
    Replace,
    /// User explicitly confirmed permanent replacement after Recycle Bin was unavailable.
    ReplacePermanent,
    Skip,
    KeepBoth,
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictInfo {
    pub name: String,
    pub src: String,
    pub dst: String,
    pub src_size: u64,
    pub src_mtime: u64,
    pub dst_size: u64,
    pub dst_mtime: u64,
    /// `true` when Recycle Bin is unavailable on the target drive and overwriting needs permanent delete confirmation.
    pub no_recycle_bin: bool,
}

/// Formats collision candidate `n` (for `n >= 2`), e.g. `("a.txt", 2) -> "a (2).txt"`.
pub fn numbered_name(name: &str, n: u32) -> String {
    if Path::new(name).is_dir() {
        return format!("{name} ({n})");
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => {
            format!("{stem} ({n}).{ext}")
        }
        _ => format!("{name} ({n})"),
    }
}

/// Returns the first non-colliding numbered name in `dir`, e.g. `"a (2).txt"`.
pub fn number_collision_name(dir: &Path, name: &str) -> String {
    let is_dir_like = dir.join(name).is_dir();
    for n in 2..10_000u32 {
        let candidate = if is_dir_like {
            format!("{name} ({n})")
        } else {
            numbered_name(name, n)
        };
        if !dir.join(&candidate).exists() {
            return candidate;
        }
    }
    format!("{name} (copy)")
}

fn file_stats(path: &str) -> (u64, u64) {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return (0, 0);
    };
    let size = if meta.is_dir() { 0 } else { meta.len() };
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    (size, mtime)
}

fn is_same_or_descendant(src: &str, dst_dir: &str) -> bool {
    let s = src.trim_end_matches('\\').to_lowercase();
    let d = dst_dir.trim_end_matches('\\').to_lowercase();
    d == s || (d.len() > s.len() && d.starts_with(&s) && d.as_bytes()[s.len()] == b'\\')
}

/// Executes all planned non-conflicting and resolved transfers in ONE `IFileOperation`
/// (showing native progress & cancel when `interactive`, without `FOF_SILENT`).
fn execute_batch(
    kind: OpKind,
    ops: &[(String, String, Option<String>)],
    owner: Option<HWND>,
    interactive: bool,
) -> Result<Tracked, CoreError> {
    if ops.is_empty() {
        return Ok((OpOutcome::Done, Vec::new()));
    }
    // SAFETY: Creates one `IFileOperation` for the whole batch on this COM STA thread.
    let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }
        .map_err(|e| win_err(&e, "IFileOperation"))?;
    // SAFETY: Configures interactive progress/undo without `FOF_SILENT` when `interactive`.
    unsafe {
        op.SetOperationFlags(flags(kind, interactive))
            .map_err(|e| win_err(&e, "flags"))?;
        if let Some(h) = owner {
            op.SetOwnerWindow(h).map_err(|e| win_err(&e, "owner"))?;
        }
    }
    for (src, dst_dir, new_name) in ops {
        let src_item = shell_item(src)?;
        let dst_item = shell_item(dst_dir)?;
        let wide_name = new_name.as_ref().map(|n| to_wide_z(n));
        let name_ptr = wide_name
            .as_ref()
            .map_or(PCWSTR::null(), |w| PCWSTR(w.as_ptr()));
        // SAFETY: Queues each transfer item onto the shared `IFileOperation`.
        unsafe {
            match kind {
                OpKind::Copy => op.CopyItem(&src_item, &dst_item, name_ptr, None),
                _ => op.MoveItem(&src_item, &dst_item, name_ptr, None),
            }
        }
        .map_err(|e| win_err(&e, src))?;
    }
    let (res, ch) = execute_tracked_partial(&op);
    res.map(|outcome| (outcome, ch))
}

fn try_recycle_dst(dst: &str, owner: Option<HWND>) -> Result<Vec<Change>, CoreError> {
    let req = OpRequest {
        kind: OpKind::Recycle,
        sources: vec![dst.to_owned()],
        dest: None,
    };
    let (_, ch) = perform_tracked(&req, owner, false)?;
    if Path::new(dst).exists() {
        return Err(CoreError::InvalidPath(
            "Recycle Bin unavailable for this item".into(),
        ));
    }
    Ok(ch)
}

fn delete_permanently(dst: &str, owner: Option<HWND>) -> Result<Vec<Change>, CoreError> {
    let del = OpRequest {
        kind: OpKind::Delete,
        sources: vec![dst.to_owned()],
        dest: None,
    };
    perform_tracked(&del, owner, false).map(|(_, ch)| ch)
}

struct PlanCtx<'a, F, R, D> {
    kind: OpKind,
    owner: Option<HWND>,
    apply_all: Option<ConflictChoice>,
    ops: Vec<(String, String, Option<String>)>,
    recycled_changes: Vec<Change>,
    empty_moved_dirs: Vec<String>,
    resolve: &'a mut F,
    recycle_fn: &'a mut R,
    delete_fn: &'a mut D,
}

impl<F, R, D> PlanCtx<'_, F, R, D>
where
    F: FnMut(&ConflictInfo) -> (ConflictChoice, bool),
    R: FnMut(&str, Option<HWND>) -> Result<Vec<Change>, CoreError>,
    D: FnMut(&str, Option<HWND>) -> Result<Vec<Change>, CoreError>,
{
    fn conflict_info(name: &str, src: &str, dst: &str, no_recycle_bin: bool) -> ConflictInfo {
        let (src_size, src_mtime) = file_stats(src);
        let (dst_size, dst_mtime) = file_stats(dst);
        ConflictInfo {
            name: name.to_owned(),
            src: src.to_owned(),
            dst: dst.to_owned(),
            src_size,
            src_mtime,
            dst_size,
            dst_mtime,
            no_recycle_bin,
        }
    }

    fn ask(&mut self, info: &ConflictInfo) -> ConflictChoice {
        let (c, all) = (self.resolve)(info);
        if all && c != ConflictChoice::Cancel {
            self.apply_all = Some(c);
        }
        c
    }

    fn plan_step(&mut self, src: &str, dst_dir: &str) -> Result<bool, CoreError> {
        let name = Path::new(src)
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| CoreError::InvalidPath(src.to_owned()))?;
        let dst = join(dst_dir, name);
        let src_is_dir = Path::new(src).is_dir();
        if src_is_dir && is_same_or_descendant(src, dst_dir) {
            return Err(CoreError::InvalidPath(
                "Cannot copy or move a folder into itself".into(),
            ));
        }
        if !Path::new(&dst).exists() {
            self.ops.push((src.to_owned(), dst_dir.to_owned(), None));
            return Ok(true);
        }
        // Same-folder paste: Copy duplicates silently ("a (2).txt"), Move is a no-op.
        if src.eq_ignore_ascii_case(&dst) {
            if self.kind == OpKind::Copy {
                let unique = number_collision_name(Path::new(dst_dir), name);
                self.ops
                    .push((src.to_owned(), dst_dir.to_owned(), Some(unique)));
            }
            return Ok(true);
        }
        // Directory + existing directory => merge children recursively (clean ones batch together).
        if src_is_dir && Path::new(&dst).is_dir() {
            let entries = std::fs::read_dir(src)
                .map_err(|e| CoreError::from_win32(e.raw_os_error().unwrap_or(0) as u32, src))?;
            for entry in entries {
                let entry = entry.map_err(|e| {
                    CoreError::from_win32(e.raw_os_error().unwrap_or(0) as u32, src)
                })?;
                let child = entry.path().to_string_lossy().into_owned();
                if !self.plan_step(&child, &dst)? {
                    return Ok(false);
                }
            }
            if self.kind == OpKind::Move {
                self.empty_moved_dirs.push(src.to_owned());
            }
            return Ok(true);
        }
        let choice = match self.apply_all {
            Some(c) => c,
            None => self.ask(&Self::conflict_info(name, src, &dst, false)),
        };
        match choice {
            ConflictChoice::Cancel => Ok(false),
            ConflictChoice::Skip => Ok(true),
            ConflictChoice::KeepBoth => {
                let unique = number_collision_name(Path::new(dst_dir), name);
                self.ops
                    .push((src.to_owned(), dst_dir.to_owned(), Some(unique)));
                Ok(true)
            }
            ConflictChoice::Replace | ConflictChoice::ReplacePermanent => {
                if let Ok(recycled) = (self.recycle_fn)(&dst, self.owner) {
                    self.recycled_changes.extend(recycled);
                    self.ops.push((src.to_owned(), dst_dir.to_owned(), None));
                    return Ok(true);
                }
                let perm = if choice == ConflictChoice::ReplacePermanent {
                    ConflictChoice::ReplacePermanent
                } else {
                    self.ask(&Self::conflict_info(name, src, &dst, true))
                };
                match perm {
                    ConflictChoice::ReplacePermanent => {
                        let deleted = (self.delete_fn)(&dst, self.owner)?;
                        self.recycled_changes.extend(deleted);
                        self.ops.push((src.to_owned(), dst_dir.to_owned(), None));
                        Ok(true)
                    }
                    ConflictChoice::KeepBoth => {
                        let unique = number_collision_name(Path::new(dst_dir), name);
                        self.ops
                            .push((src.to_owned(), dst_dir.to_owned(), Some(unique)));
                        Ok(true)
                    }
                    ConflictChoice::Skip => Ok(true),
                    ConflictChoice::Cancel | ConflictChoice::Replace => Ok(false),
                }
            }
        }
    }
}

pub(crate) fn perform_with_conflicts_impl<F, R, D>(
    req: &OpRequest,
    owner: Option<HWND>,
    interactive: bool,
    mut resolve: F,
    mut recycle_fn: R,
    mut delete_fn: D,
) -> Result<Tracked, CoreError>
where
    F: FnMut(&ConflictInfo) -> (ConflictChoice, bool),
    R: FnMut(&str, Option<HWND>) -> Result<Vec<Change>, CoreError>,
    D: FnMut(&str, Option<HWND>) -> Result<Vec<Change>, CoreError>,
{
    let Some(ref dest_dir) = req.dest else {
        return perform_tracked(req, owner, interactive);
    };
    if !matches!(req.kind, OpKind::Copy | OpKind::Move) || !interactive {
        return perform_tracked(req, owner, interactive);
    }
    let any_collision = req.sources.iter().any(|s| {
        Path::new(s)
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| Path::new(&join(dest_dir, n)).exists())
    });
    if !any_collision {
        return perform_tracked(req, owner, true);
    }
    let mut ctx = PlanCtx {
        kind: req.kind,
        owner,
        apply_all: None,
        ops: Vec::new(),
        recycled_changes: Vec::new(),
        empty_moved_dirs: Vec::new(),
        resolve: &mut resolve,
        recycle_fn: &mut recycle_fn,
        delete_fn: &mut delete_fn,
    };
    for s in &req.sources {
        if !ctx.plan_step(s, dest_dir)? {
            return Ok((OpOutcome::Aborted, ctx.recycled_changes));
        }
    }
    let (outcome, batch_changes) = execute_batch(req.kind, &ctx.ops, owner, true)?;
    let mut all_changes = ctx.recycled_changes;
    all_changes.extend(batch_changes);
    if outcome == OpOutcome::Done && req.kind == OpKind::Move {
        for d in ctx.empty_moved_dirs.iter().rev() {
            if std::fs::read_dir(d).is_ok_and(|mut it| it.next().is_none()) {
                let _ = std::fs::remove_dir(d);
            }
        }
    }
    Ok((outcome, all_changes))
}

/// Runs Copy/Move with interactive collision prompts (`Replace`, `Skip`, `KeepBoth`, `Cancel`),
/// batched folder merging, silent same-folder duplication, and confirmed fallback when Recycle fails.
pub fn perform_with_conflicts<F>(
    req: &OpRequest,
    owner: Option<HWND>,
    interactive: bool,
    resolve: F,
) -> Result<Tracked, CoreError>
where
    F: FnMut(&ConflictInfo) -> (ConflictChoice, bool),
{
    perform_with_conflicts_impl(
        req,
        owner,
        interactive,
        resolve,
        try_recycle_dst,
        delete_permanently,
    )
}

#[cfg(test)]
#[path = "ops_conflict_tests.rs"]
mod tests;
