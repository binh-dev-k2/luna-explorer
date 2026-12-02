//! Restricted Low Integrity token + Job Object (RAM limit, kill-on-close, UI limits)
//! sandbox for untrusted child helpers (`--thumb-helper`). Never silently downgrades.

use std::ffi::c_void;
use std::fs::File;
use std::os::windows::io::{FromRawHandle, RawHandle};
use std::path::Path;

use crate::path::to_wide_z;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, SetHandleInformation, HANDLE, HANDLE_FLAGS, HANDLE_FLAG_INHERIT,
    INVALID_HANDLE_VALUE,
};
use windows::Win32::Security::{
    AllocateAndInitializeSid, CreateRestrictedToken, FreeSid, SetTokenInformation,
    TokenIntegrityLevel, DISABLE_MAX_PRIVILEGE, PSID, SECURITY_ATTRIBUTES, SID_AND_ATTRIBUTES,
    SID_IDENTIFIER_AUTHORITY, TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
    TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicUIRestrictions,
    JobObjectExtendedLimitInformation, SetInformationJobObject, JOBOBJECT_BASIC_UI_RESTRICTIONS,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_READCLIPBOARD, JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS,
    JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::SystemServices::{SECURITY_MANDATORY_LOW_RID, SE_GROUP_INTEGRITY};
use windows::Win32::System::Threading::{
    CreateProcessAsUserW, DeleteProcThreadAttributeList, GetCurrentProcess,
    InitializeProcThreadAttributeList, OpenProcessToken, ResumeThread, TerminateProcess,
    UpdateProcThreadAttribute, CREATE_NO_WINDOW, CREATE_SUSPENDED, EXTENDED_STARTUPINFO_PRESENT,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    STARTF_USESHOWWINDOW, STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

const HELPER_MEM_LIMIT: usize = 256 * 1024 * 1024;
static MANDATORY_LABEL_AUTHORITY: SID_IDENTIFIER_AUTHORITY = SID_IDENTIFIER_AUTHORITY {
    Value: [0, 0, 0, 0, 0, 16],
};

/// Active confinement level applied to a spawned child process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SandboxLevel {
    /// Restricted token (`DISABLE_MAX_PRIVILEGE`) at Low Integrity (`S-1-16-4096`) + Job Object.
    LowIntegrityJob,
}

impl SandboxLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LowIntegrityJob => "LowIL+Job",
        }
    }
}

pub struct OwnedHandle(pub HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if self.0 != INVALID_HANDLE_VALUE && !self.0.is_invalid() {
            // SAFETY: Handle is exclusively owned by `OwnedHandle`.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

struct AllocatedSid(PSID);

impl Drop for AllocatedSid {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: SID was allocated by `AllocateAndInitializeSid` and is freed once here.
            let _ = unsafe { FreeSid(self.0) };
        }
    }
}

pub struct SandboxedChild {
    process: OwnedHandle,
    _job: OwnedHandle,
    pub stdin: File,
    pub stdout: File,
    pub level: SandboxLevel,
}

impl SandboxedChild {
    pub fn process_handle(&self) -> HANDLE {
        self.process.0
    }

    pub fn job_handle(&self) -> HANDLE {
        self._job.0
    }

    pub fn kill(&mut self) {
        // SAFETY: Terminates our sandboxed child handle on shutdown/timeout.
        let _ = unsafe { TerminateProcess(self.process.0, 1) };
    }
}

impl Drop for SandboxedChild {
    fn drop(&mut self) {
        self.kill();
    }
}

fn trace_sandbox(msg: &str, is_err: bool) {
    use std::io::Write;
    if is_err {
        eprintln!("luna_sandbox: {msg}");
    }
    if std::env::var_os("LUNA_TRACE").is_some() {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("luna-trace.log")
        {
            let _ = writeln!(f, "SANDBOX {msg}");
        }
    }
}

pub fn create_restricted_job(mem_limit_bytes: usize) -> Option<OwnedHandle> {
    // SAFETY: Creates an unnamed Job Object owned by `OwnedHandle`.
    let job = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.ok()?;
    let guard = OwnedHandle(job);

    let mut ext = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    ext.BasicLimitInformation.LimitFlags =
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    ext.ProcessMemoryLimit = mem_limit_bytes;
    // SAFETY: `ext` matches `JobObjectExtendedLimitInformation` layout and size.
    unsafe {
        SetInformationJobObject(
            guard.0,
            JobObjectExtendedLimitInformation,
            (&raw const ext).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    }
    .ok()?;

    let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_READCLIPBOARD
            | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
            | JOB_OBJECT_UILIMIT_DESKTOP
            | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
            | JOB_OBJECT_UILIMIT_EXITWINDOWS,
    };
    // SAFETY: `ui` matches `JobObjectBasicUIRestrictions` layout and size.
    unsafe {
        SetInformationJobObject(
            guard.0,
            JobObjectBasicUIRestrictions,
            (&raw const ui).cast(),
            size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>() as u32,
        )
    }
    .ok()?;
    Some(guard)
}

pub fn create_low_integrity_token() -> Result<OwnedHandle, String> {
    let mut cur_tok = HANDLE::default();
    // SAFETY: Opens the calling process's primary token for duplication/restriction.
    unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT | TOKEN_ASSIGN_PRIMARY,
            &raw mut cur_tok,
        )
    }
    .map_err(|e| format!("OpenProcessToken: {e}"))?;
    let cur_guard = OwnedHandle(cur_tok);

    let mut restricted = HANDLE::default();
    // SAFETY: Derives a restricted primary token with maximum privileges disabled.
    unsafe {
        CreateRestrictedToken(
            cur_guard.0,
            DISABLE_MAX_PRIVILEGE,
            None,
            None,
            None,
            &raw mut restricted,
        )
    }
    .map_err(|e| format!("CreateRestrictedToken: {e}"))?;
    let tok_guard = OwnedHandle(restricted);

    let mut low_sid = PSID::default();
    // SAFETY: Allocates the standard Low Mandatory Integrity SID (`S-1-16-4096`).
    unsafe {
        AllocateAndInitializeSid(
            &raw const MANDATORY_LABEL_AUTHORITY,
            1,
            SECURITY_MANDATORY_LOW_RID as u32,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            &raw mut low_sid,
        )
    }
    .map_err(|e| format!("AllocateAndInitializeSid(LowIL): {e}"))?;
    let sid_guard = AllocatedSid(low_sid);

    let tml = TOKEN_MANDATORY_LABEL {
        Label: SID_AND_ATTRIBUTES {
            Sid: sid_guard.0,
            Attributes: SE_GROUP_INTEGRITY as u32,
        },
    };
    // SAFETY: `tml` points to valid `low_sid` for the duration of `SetTokenInformation`.
    unsafe {
        SetTokenInformation(
            tok_guard.0,
            TokenIntegrityLevel,
            (&raw const tml).cast(),
            size_of::<TOKEN_MANDATORY_LABEL>() as u32,
        )
    }
    .map_err(|e| format!("SetTokenInformation(TokenIntegrityLevel): {e}"))?;
    Ok(tok_guard)
}

/// Spawns `exe` with `arg` using a Restricted Low Integrity token inside a restricted Job Object.
/// Fails explicitly (no silent fallback) if either confinement boundary cannot be established.
pub fn spawn_sandboxed(exe: &Path, arg: &str) -> Option<SandboxedChild> {
    match spawn_low_il_job(exe, arg) {
        Ok(child) => {
            trace_sandbox(
                &format!("spawned {} level={}", exe.display(), child.level.as_str()),
                false,
            );
            Some(child)
        }
        Err(err) => {
            trace_sandbox(&format!("failed to start {}: {err}", exe.display()), true);
            None
        }
    }
}

fn spawn_low_il_job(exe: &Path, arg: &str) -> Result<SandboxedChild, String> {
    let job = create_restricted_job(HELPER_MEM_LIMIT)
        .ok_or_else(|| "create_restricted_job failed".to_owned())?;
    let token = create_low_integrity_token()?;

    let sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: true.into(),
    };
    let (mut in_r, mut in_w) = (HANDLE::default(), HANDLE::default());
    let (mut out_r, mut out_w) = (HANDLE::default(), HANDLE::default());
    // SAFETY: Creates inheritable pipe pairs and launches `CreateProcessAsUserW` with handle list.
    unsafe {
        CreatePipe(&raw mut in_r, &raw mut in_w, Some(&raw const sa), 0)
            .map_err(|e| format!("CreatePipe(in): {e}"))?;
        let _in_r_guard = OwnedHandle(in_r);
        let in_w_guard = OwnedHandle(in_w);
        CreatePipe(&raw mut out_r, &raw mut out_w, Some(&raw const sa), 0)
            .map_err(|e| format!("CreatePipe(out): {e}"))?;
        let out_r_guard = OwnedHandle(out_r);
        let _out_w_guard = OwnedHandle(out_w);
        SetHandleInformation(in_w, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0))
            .map_err(|e| format!("SetHandleInformation(in_w): {e}"))?;
        SetHandleInformation(out_r, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0))
            .map_err(|e| format!("SetHandleInformation(out_r): {e}"))?;

        let mut inherit_handles = [in_r, out_w];
        let mut attr_size = 0usize;
        let _ = InitializeProcThreadAttributeList(None, 1, Some(0), &raw mut attr_size);
        let mut attr_buf = vec![0u8; attr_size.max(64)];
        let attr_list = LPPROC_THREAD_ATTRIBUTE_LIST(attr_buf.as_mut_ptr().cast::<c_void>());
        InitializeProcThreadAttributeList(Some(attr_list), 1, Some(0), &raw mut attr_size)
            .map_err(|e| format!("InitializeProcThreadAttributeList: {e}"))?;

        struct AttrGuard(LPPROC_THREAD_ATTRIBUTE_LIST);
        impl Drop for AttrGuard {
            fn drop(&mut self) {
                // SAFETY: `self.0` was initialized by `InitializeProcThreadAttributeList`.
                unsafe { DeleteProcThreadAttributeList(self.0) };
            }
        }
        let _attr_guard = AttrGuard(attr_list);

        UpdateProcThreadAttribute(
            attr_list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            Some(inherit_handles.as_mut_ptr().cast()),
            size_of_val(&inherit_handles),
            None,
            None,
        )
        .map_err(|e| format!("UpdateProcThreadAttribute: {e}"))?;

        let mut desktop_wide = to_wide_z(r"WinSta0\Default");
        let mut si = STARTUPINFOEXW::default();
        si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        si.StartupInfo.lpDesktop = PWSTR(desktop_wide.as_mut_ptr());
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES | STARTF_USESHOWWINDOW;
        si.StartupInfo.hStdInput = in_r;
        si.StartupInfo.hStdOutput = out_w;
        si.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
        si.lpAttributeList = attr_list;

        let exe_wide = to_wide_z(&exe.to_string_lossy());
        let mut cmd_wide = to_wide_z(&format!("\"{}\" {}", exe.display(), arg));
        let mut pi = PROCESS_INFORMATION::default();
        CreateProcessAsUserW(
            Some(token.0),
            PCWSTR(exe_wide.as_ptr()),
            Some(PWSTR(cmd_wide.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_NO_WINDOW | CREATE_SUSPENDED | EXTENDED_STARTUPINFO_PRESENT,
            None,
            None,
            &raw const si.StartupInfo,
            &raw mut pi,
        )
        .map_err(|e| format!("CreateProcessAsUserW: {e}"))?;

        let proc_guard = OwnedHandle(pi.hProcess);
        let _thread_guard = OwnedHandle(pi.hThread);
        if let Err(e) = AssignProcessToJobObject(job.0, proc_guard.0) {
            let _ = TerminateProcess(proc_guard.0, 1);
            return Err(format!("AssignProcessToJobObject: {e}"));
        }
        ResumeThread(pi.hThread);

        let stdin_raw = in_w_guard.0 .0 as RawHandle;
        let stdout_raw = out_r_guard.0 .0 as RawHandle;
        std::mem::forget(in_w_guard);
        std::mem::forget(out_r_guard);

        Ok(SandboxedChild {
            process: proc_guard,
            _job: job,
            stdin: File::from_raw_handle(stdin_raw),
            stdout: File::from_raw_handle(stdout_raw),
            level: SandboxLevel::LowIntegrityJob,
        })
    }
}

#[cfg(test)]
#[path = "sandbox_tests.rs"]
mod tests;
