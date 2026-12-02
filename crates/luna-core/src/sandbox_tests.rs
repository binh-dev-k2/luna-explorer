use super::*;
use std::io::Read;
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIsAppContainer,
};
use windows::Win32::System::JobObjects::IsProcessInJob;
use windows::Win32::System::Threading::WaitForSingleObject;
use windows_core::BOOL;

fn token_integrity_rid(tok: HANDLE) -> u32 {
    let mut len = 0u32;
    // SAFETY: Queries required buffer size for `TokenIntegrityLevel`.
    let _ = unsafe { GetTokenInformation(tok, TokenIntegrityLevel, None, 0, &raw mut len) };
    let mut buf = vec![0u8; len.max(64) as usize];
    // SAFETY: `buf` is sized per `GetTokenInformation` and holds `TOKEN_MANDATORY_LABEL`.
    unsafe {
        GetTokenInformation(
            tok,
            TokenIntegrityLevel,
            Some(buf.as_mut_ptr().cast()),
            buf.len() as u32,
            &raw mut len,
        )
    }
    .unwrap();
    // SAFETY: `buf` is sized by `GetTokenInformation` and starts with `TOKEN_MANDATORY_LABEL`.
    let tml = unsafe { &*(buf.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()) };
    // SAFETY: Reading sub-authority count & final RID from valid integrity SID.
    unsafe {
        let cnt = *GetSidSubAuthorityCount(tml.Label.Sid);
        *GetSidSubAuthority(tml.Label.Sid, u32::from(cnt - 1))
    }
}

#[test]
fn low_integrity_token_and_job_setup() {
    let job = create_restricted_job(HELPER_MEM_LIMIT).unwrap();
    assert!(!job.0.is_invalid());
    let tok = create_low_integrity_token().unwrap();
    assert_eq!(
        token_integrity_rid(tok.0),
        SECURITY_MANDATORY_LOW_RID as u32
    );
}

#[test]
fn sandboxed_child_runs_as_low_il_in_job_and_blocks_user_write() {
    let sys_root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let cmd = Path::new(&sys_root).join("System32").join("cmd.exe");
    let tmp = tempfile::tempdir().unwrap();
    let readable = tmp.path().join("ok.txt");
    let blocked = tmp.path().join("blocked_write.txt");
    std::fs::write(&readable, b"READ_OK").unwrap();

    let child = spawn_sandboxed(&cmd, &format!("/c type \"{}\"", readable.display())).unwrap();
    assert_eq!(child.level, SandboxLevel::LowIntegrityJob);

    let mut in_job = BOOL(0);
    // SAFETY: Queries job membership on valid process and job handles.
    unsafe {
        IsProcessInJob(
            child.process_handle(),
            Some(child.job_handle()),
            &raw mut in_job,
        )
    }
    .unwrap();
    assert!(in_job.as_bool());

    let mut tok = HANDLE::default();
    // SAFETY: Opens read-only query token of our own sandboxed child.
    unsafe { OpenProcessToken(child.process_handle(), TOKEN_QUERY, &raw mut tok) }.unwrap();
    let _tok_guard = OwnedHandle(tok);
    assert_eq!(token_integrity_rid(tok), SECURITY_MANDATORY_LOW_RID as u32);

    let mut is_ac = 0u32;
    let mut ret = 0u32;
    // SAFETY: Reads 4-byte `TokenIsAppContainer` flag.
    unsafe {
        GetTokenInformation(
            tok,
            TokenIsAppContainer,
            Some((&raw mut is_ac).cast()),
            size_of::<u32>() as u32,
            &raw mut ret,
        )
    }
    .unwrap();
    assert_eq!(is_ac, 0);

    let mut out = String::new();
    let mut stdout = child.stdout.try_clone().unwrap();
    // SAFETY: Waits up to 5s for child `cmd /c type` to finish reading.
    unsafe { WaitForSingleObject(child.process_handle(), 5000) };
    drop(child);
    let _ = stdout.read_to_string(&mut out);
    assert!(
        out.contains("READ_OK"),
        "Low IL must still read files: {out:?}"
    );

    let mut writer =
        spawn_sandboxed(&cmd, &format!("/c echo x > \"{}\"", blocked.display())).unwrap();
    // SAFETY: Waits for child write probe exit.
    unsafe { WaitForSingleObject(writer.process_handle(), 5000) };
    writer.kill();
    assert!(
        !blocked.exists(),
        "Low IL must not write into Medium IL user dirs"
    );
}
