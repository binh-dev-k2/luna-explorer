//! Windows Recycle Bin enumeration, restore, permanent delete, empty, and change watcher.

use std::collections::HashSet;
use std::path::Path;

#[path = "recycle_info.rs"]
mod info;

use crate::ops::{execute, flags, shell_item, win_err, OpKind, OpOutcome};
use crate::path::to_wide_z;
use crate::CoreError;
use windows::core::{BOOL, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{E_UNEXPECTED, HWND, PROPERTYKEY, S_OK};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::UI::Shell::Common::{ITEMIDLIST, STRRET};
use windows::Win32::UI::Shell::{
    FMTID_Storage, FOLDERID_RecycleBinFolder, FileOperation, IEnumIDList, IFileOperation, ILFree,
    IShellFolder, IShellItem, IShellItem2, SHCNRF_InterruptLevel, SHCNRF_ShellLevel,
    SHChangeNotify, SHChangeNotifyDeregister, SHChangeNotifyEntry, SHChangeNotifyRegister,
    SHCreateItemWithParent, SHEmptyRecycleBinW, SHGetDesktopFolder, SHGetKnownFolderIDList,
    StrRetToBufW, FILEOPERATION_FLAGS, PID_DISPLACED_DATE, PID_DISPLACED_FROM, PSGUID_DISPLACED,
    SHCNE_CREATE, SHCNE_DELETE, SHCNE_MKDIR, SHCNE_RENAMEITEM, SHCNE_RMDIR, SHCNE_UPDATEDIR,
    SHCNE_UPDATEITEM, SHCNF_IDLIST, SHCNRF_SOURCE, SHCONTF_FOLDERS, SHCONTF_INCLUDEHIDDEN,
    SHCONTF_NONFOLDERS, SHGDNF, SHGDN_FOREDITING, SHGDN_FORPARSING, SHGDN_INFOLDER, SHGDN_NORMAL,
};

const PKEY_DISPLACED_FROM: PROPERTYKEY = PROPERTYKEY {
    fmtid: PSGUID_DISPLACED,
    pid: PID_DISPLACED_FROM,
};
const PKEY_DISPLACED_DATE: PROPERTYKEY = PROPERTYKEY {
    fmtid: PSGUID_DISPLACED,
    pid: PID_DISPLACED_DATE,
};
const PKEY_SIZE: PROPERTYKEY = PROPERTYKEY {
    fmtid: FMTID_Storage,
    pid: 12,
};
const ERROR_CANCELLED: HRESULT = HRESULT(0x8007_04C7_u32 as i32);

/// One entry inside the Windows Recycle Bin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecycleItem {
    pub name: String,
    pub original_dir: String,
    pub original_path: String,
    /// Deletion time as raw FILETIME (100 ns ticks since 1601), or 0 when unavailable.
    pub deleted: u64,
    pub size: u64,
    pub is_dir: bool,
    /// Shell parsing path (usually `C:\$Recycle.Bin\...\R...`).
    pub parsing_name: String,
}

struct Pidl(*mut ITEMIDLIST);

impl Drop for Pidl {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: PIDL came from a Shell allocator and is freed once here.
            unsafe { ILFree(Some(self.0)) };
        }
    }
}

struct ComGuard(bool);

impl ComGuard {
    fn new() -> Self {
        // SAFETY: Ensures a COM STA exists on the calling thread; uninitialized below if we opened it.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self(hr.is_ok())
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Balances the successful CoInitializeEx in ComGuard::new.
            unsafe { CoUninitialize() };
        }
    }
}

fn take_pwstr(pw: PWSTR) -> String {
    if pw.is_null() {
        return String::new();
    }
    // SAFETY: `pw` is a NUL-terminated CoTaskMem buffer returned by IShellItem2::GetString.
    let s = unsafe { pw.to_string() }.unwrap_or_default();
    // SAFETY: `pw` was allocated with CoTaskMemAlloc and is freed once here.
    unsafe { CoTaskMemFree(Some(pw.0.cast())) };
    s
}

fn strret_to_string(strret: &mut STRRET, pidl: *const ITEMIDLIST) -> Option<String> {
    let mut buf = [0u16; 1024];
    // SAFETY: `strret` came from `GetDisplayNameOf` for `pidl`; `buf` receives UTF-16 text.
    unsafe { StrRetToBufW(&raw mut *strret, Some(pidl), &mut buf) }.ok()?;
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

fn display_name(folder: &IShellFolder, child: *const ITEMIDLIST, flags: SHGDNF) -> Option<String> {
    let mut sr = STRRET::default();
    // SAFETY: `child` is a valid child PIDL belonging to `folder`.
    unsafe { folder.GetDisplayNameOf(child, flags, &raw mut sr) }.ok()?;
    strret_to_string(&mut sr, child)
}

fn bind_recycle_bin() -> Result<(Pidl, IShellFolder), CoreError> {
    // SAFETY: Requests the known Recycle Bin PIDL; `Pidl` frees it on drop.
    let rb_pidl = unsafe { SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, 0, None) }
        .map_err(|e| win_err(&e, "Recycle Bin"))?;
    let pidl = Pidl(rb_pidl);
    // SAFETY: Binds the desktop shell folder, then binds the Recycle Bin child folder.
    let folder: IShellFolder = unsafe {
        let desktop = SHGetDesktopFolder().map_err(|e| win_err(&e, "Desktop"))?;
        desktop
            .BindToObject(pidl.0, None)
            .map_err(|e| win_err(&e, "Recycle Bin"))?
    };
    Ok((pidl, folder))
}

fn enum_children(folder: &IShellFolder) -> Result<Option<IEnumIDList>, CoreError> {
    let mut enum_id: Option<IEnumIDList> = None;
    let flags = (SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0 | SHCONTF_INCLUDEHIDDEN.0) as u32;
    // SAFETY: Enumerates direct children of `folder` with no owner window.
    let hr = unsafe { folder.EnumObjects(HWND::default(), flags, &raw mut enum_id) };
    if hr.is_err() {
        return Err(CoreError::Win32 {
            code: hr.0 as u32,
            path: "Recycle Bin".into(),
        });
    }
    Ok(enum_id)
}

/// Enumerates items currently in the Windows Recycle Bin.
pub fn list() -> Result<Vec<RecycleItem>, CoreError> {
    let _com = ComGuard::new();
    let (rb_pidl, folder) = bind_recycle_bin()?;
    let Some(enum_id) = enum_children(&folder)? else {
        return Ok(Vec::new());
    };
    let mut items = Vec::new();
    let mut slot = [std::ptr::null_mut::<ITEMIDLIST>(); 1];
    let mut fetched = 0u32;
    // SAFETY: Reads child PIDLs one at a time until S_FALSE; each is freed by `Pidl`.
    while unsafe { enum_id.Next(&mut slot, Some(&raw mut fetched)) } == S_OK && fetched == 1 {
        let child = Pidl(slot[0]);
        let Some(parsing_name) =
            display_name(&folder, child.0, SHGDN_FORPARSING).filter(|s| !s.is_empty())
        else {
            continue;
        };
        let mut attrs = SFGAO_FOLDER.0 | SFGAO_STREAM.0;
        // SAFETY: Queries folder/stream attributes of `child` inside `folder`.
        let is_dir = unsafe { folder.GetAttributesOf(&[child.0], &raw mut attrs) }.is_ok()
            && (attrs & SFGAO_FOLDER.0) != 0
            && (attrs & SFGAO_STREAM.0) == 0;
        let (shell_dir, shell_deleted, shell_size) = shell_props(rb_pidl.0, &folder, child.0);
        let (name, original_dir, original_path, deleted, size) = info::resolve_fields(
            &parsing_name,
            is_dir,
            shell_dir,
            shell_deleted,
            shell_size,
            || {
                display_name(
                    &folder,
                    child.0,
                    SHGDNF(SHGDN_INFOLDER.0 | SHGDN_FOREDITING.0),
                )
                .or_else(|| display_name(&folder, child.0, SHGDN_INFOLDER))
                .or_else(|| display_name(&folder, child.0, SHGDN_NORMAL))
                .filter(|s| !s.is_empty())
            },
        );
        items.push(RecycleItem {
            name,
            original_dir,
            original_path,
            deleted,
            size,
            is_dir,
            parsing_name,
        });
    }
    Ok(items)
}

fn shell_props(
    rb_pidl: *const ITEMIDLIST,
    folder: &IShellFolder,
    child: *const ITEMIDLIST,
) -> (String, u64, u64) {
    // SAFETY: Binds an IShellItem2 for `child` inside `rb_pidl`/`folder`.
    let Ok(it) =
        (unsafe { SHCreateItemWithParent::<_, IShellItem2>(Some(rb_pidl), folder, child) })
    else {
        return (String::new(), 0, 0);
    };
    // SAFETY: Reading standard displaced/storage properties on our live IShellItem2.
    unsafe {
        let dir = it
            .GetString(&PKEY_DISPLACED_FROM)
            .ok()
            .map(take_pwstr)
            .unwrap_or_default();
        let ft = it.GetFileTime(&PKEY_DISPLACED_DATE).ok().map_or(0, |t| {
            (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
        });
        let sz = it.GetUInt64(&PKEY_SIZE).unwrap_or(0);
        (dir, ft, sz)
    }
}

fn new_op(op_flags: FILEOPERATION_FLAGS, owner: Option<HWND>) -> Result<IFileOperation, CoreError> {
    // SAFETY: Creates the in-proc copy engine on a COM STA thread.
    let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }
        .map_err(|e| win_err(&e, "IFileOperation"))?;
    // SAFETY: Configures flags and owner window on our own operation.
    unsafe {
        op.SetOperationFlags(op_flags)
            .map_err(|e| win_err(&e, "flags"))?;
        if let Some(h) = owner {
            op.SetOwnerWindow(h).map_err(|e| win_err(&e, "owner"))?;
        }
    }
    Ok(op)
}

fn cleanup_orphan_info(parsing_name: &str) {
    if !Path::new(parsing_name).exists() {
        if let Some(info) = info::bin_info_file(parsing_name) {
            let _ = std::fs::remove_file(info);
        }
    }
}

/// Restores `items` to their original locations using one `IFileOperation` batch.
pub fn restore(
    items: &[RecycleItem],
    owner: Option<HWND>,
    interactive: bool,
) -> Result<OpOutcome, CoreError> {
    let _com = ComGuard::new();
    let valid: Vec<&RecycleItem> = items
        .iter()
        .filter(|it| !it.parsing_name.is_empty() && !it.original_dir.is_empty())
        .collect();
    if valid.is_empty() {
        return Ok(OpOutcome::Done);
    }
    let op = new_op(flags(OpKind::Move, interactive), owner)?;
    for it in &valid {
        let _ = std::fs::create_dir_all(&it.original_dir);
        let src = shell_item(&it.parsing_name)?;
        let dst = shell_item(&it.original_dir)?;
        let name = to_wide_z(&it.name);
        // SAFETY: Queues MoveItem with live shell items; `name` is NUL-terminated.
        unsafe { op.MoveItem(&src, &dst, PCWSTR(name.as_ptr()), None) }
            .map_err(|e| win_err(&e, &it.parsing_name))?;
    }
    let outcome = execute(&op)?;
    for it in &valid {
        cleanup_orphan_info(&it.parsing_name);
    }
    notify_recycle_changed();
    Ok(outcome)
}

/// Permanently deletes the specified Recycle Bin items (shows confirmation when `interactive`).
pub fn delete_permanently(
    items: &[RecycleItem],
    owner: Option<HWND>,
    interactive: bool,
) -> Result<OpOutcome, CoreError> {
    let _com = ComGuard::new();
    let targets: HashSet<String> = items
        .iter()
        .filter(|it| !it.parsing_name.is_empty())
        .map(|it| it.parsing_name.to_lowercase())
        .collect();
    if targets.is_empty() {
        return Ok(OpOutcome::Done);
    }
    let (rb_pidl, folder) = bind_recycle_bin()?;
    let Some(enum_id) = enum_children(&folder)? else {
        return Ok(OpOutcome::Done);
    };
    let op_flags = if interactive {
        FILEOPERATION_FLAGS(0)
    } else {
        flags(OpKind::Delete, false)
    };
    let op = new_op(op_flags, owner)?;
    let mut queued = Vec::new();
    let mut slot = [std::ptr::null_mut::<ITEMIDLIST>(); 1];
    let mut fetched = 0u32;
    // SAFETY: Enumerates Recycle Bin children to queue permanent DeleteItem on matching entries.
    while unsafe { enum_id.Next(&mut slot, Some(&raw mut fetched)) } == S_OK && fetched == 1 {
        let child = Pidl(slot[0]);
        let Some(p) = display_name(&folder, child.0, SHGDN_FORPARSING) else {
            continue;
        };
        if !targets.contains(&p.to_lowercase()) {
            continue;
        }
        // SAFETY: Binds `IShellItem` inside `rb_pidl`/`folder` and queues DeleteItem on `op`.
        let item: IShellItem = unsafe { SHCreateItemWithParent(Some(rb_pidl.0), &folder, child.0) }
            .map_err(|e| win_err(&e, &p))?;
        // SAFETY: `item` is live and belongs to this thread's COM apartment.
        unsafe { op.DeleteItem(&item, None) }.map_err(|e| win_err(&e, &p))?;
        queued.push(p);
    }
    if queued.is_empty() {
        return Ok(OpOutcome::Done);
    }
    let outcome = execute(&op)?;
    for p in &queued {
        cleanup_orphan_info(p);
    }
    notify_recycle_changed();
    Ok(outcome)
}

/// Empties the Recycle Bin, showing the native shell confirmation only when `confirm` is true.
pub fn empty(owner: Option<HWND>, confirm: bool) -> Result<OpOutcome, CoreError> {
    let _com = ComGuard::new();
    let flags = if confirm { 0 } else { 0x0000_0001 };
    // SAFETY: Shows the system Empty Recycle Bin progress UI (and prompt if `confirm`) on `owner`.
    match unsafe { SHEmptyRecycleBinW(owner, PCWSTR::null(), flags) } {
        Ok(()) => Ok(OpOutcome::Done),
        Err(e) if e.code() == ERROR_CANCELLED || e.code() == E_UNEXPECTED => Ok(OpOutcome::Aborted),
        Err(e) => Err(win_err(&e, "Recycle Bin")),
    }
}

fn notify_recycle_changed() {
    // SAFETY: Requests known PIDL for Recycle Bin and emits a Shell update notification.
    if let Ok(raw) = unsafe { SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, 0, None) } {
        let pidl = Pidl(raw);
        // SAFETY: `pidl.0` is a valid full PIDL identifying the Recycle Bin folder.
        unsafe { SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_IDLIST, Some(pidl.0.cast()), None) };
    }
}

/// Shell change-notification watcher for `FOLDERID_RecycleBinFolder` (0% idle CPU).
pub struct RecycleWatcher {
    reg_id: u32,
}

impl RecycleWatcher {
    pub fn start(hwnd: HWND, msg: u32) -> Option<Self> {
        // SAFETY: Acquires Recycle Bin PIDL to register shell notifications for `hwnd`.
        let raw = unsafe { SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, 0, None) }.ok()?;
        let pidl = Pidl(raw);
        let entry = SHChangeNotifyEntry {
            pidl: pidl.0,
            fRecursive: BOOL(1),
        };
        let events = (SHCNE_CREATE.0
            | SHCNE_DELETE.0
            | SHCNE_MKDIR.0
            | SHCNE_RMDIR.0
            | SHCNE_RENAMEITEM.0
            | SHCNE_UPDATEDIR.0
            | SHCNE_UPDATEITEM.0) as i32;
        let sources = SHCNRF_SOURCE(SHCNRF_ShellLevel.0 | SHCNRF_InterruptLevel.0);
        // SAFETY: `entry.pidl` is valid for the duration of `SHChangeNotifyRegister`; `hwnd` owns `msg`.
        let reg_id =
            unsafe { SHChangeNotifyRegister(hwnd, sources, events, msg, 1, &raw const entry) };
        (reg_id != 0).then_some(Self { reg_id })
    }
}

impl Drop for RecycleWatcher {
    fn drop(&mut self) {
        // SAFETY: Deregisters the active notification handle registered in `RecycleWatcher::start`.
        unsafe {
            let _ = SHChangeNotifyDeregister(self.reg_id);
        }
    }
}

#[cfg(test)]
#[path = "recycle_tests.rs"]
mod tests;
