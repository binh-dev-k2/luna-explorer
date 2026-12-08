//! Authenticode & Windows Catalog signature verification, PE architecture, version info,
//! Mark of the Web detection, and background SHA-256 hashing.

#[path = "preview_sign_win.rs"]
mod win;

use std::fs::File;
use std::io::Read;

use sha2::{Digest, Sha256};

use crate::CancelToken;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustSeverity {
    Safe,
    Neutral,
    Warning,
    Danger,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrustState {
    Valid,
    CatalogValid,
    Unsigned,
    InvalidSignature,
    Revoked,
    UntrustedRoot,
    Error(String),
}

impl TrustState {
    pub fn severity(&self) -> TrustSeverity {
        match self {
            Self::Valid | Self::CatalogValid => TrustSeverity::Safe,
            Self::Unsigned => TrustSeverity::Neutral,
            Self::UntrustedRoot | Self::Error(_) => TrustSeverity::Warning,
            Self::InvalidSignature | Self::Revoked => TrustSeverity::Danger,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExeSafetyInfo {
    pub path: String,
    pub file_size: u64,
    pub arch: String,
    pub trust: TrustState,
    pub publisher: String,
    pub signed_at: String,
    pub company: String,
    pub product: String,
    pub file_version: String,
    pub zone_id: Option<u32>,
}

pub fn is_sign_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "exe" | "dll" | "msi" | "sys" | "ps1" | "cat"
    )
}

/// Inspects binary architecture, Authenticode / Catalog trust, version info, and Zone.Identifier.
pub fn inspect_executable(path: &str) -> Option<ExeSafetyInfo> {
    let meta = std::fs::metadata(path).ok()?;
    let file_size = meta.len();
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let arch = detect_arch(path, &ext);
    let (trust, publisher, signed_at) = win::verify_trust_offline(path);
    let (company, product, file_version) = win::read_version_info(path);
    let zone_id = crate::motw::zone_id(path);
    Some(ExeSafetyInfo {
        path: path.to_owned(),
        file_size,
        arch,
        trust,
        publisher,
        signed_at,
        company,
        product,
        file_version,
        zone_id,
    })
}

/// Maps WinVerifyTrust HRESULT status codes to structured trust verdicts.
pub fn classify_wintrust_status(status: i32, from_catalog: bool) -> TrustState {
    const TRUST_E_NOSIGNATURE: i32 = 0x800B_0100_u32 as i32;
    const TRUST_E_SUBJECT_FORM_UNKNOWN: i32 = 0x800B_0003_u32 as i32;
    const TRUST_E_PROVIDER_UNKNOWN: i32 = 0x800B_0001_u32 as i32;
    const TRUST_E_BAD_DIGEST: i32 = 0x8009_6010_u32 as i32;
    const TRUST_E_EXPLICIT_DISTRUST: i32 = 0x800B_0111_u32 as i32;
    const TRUST_E_SUBJECT_NOT_TRUSTED: i32 = 0x800B_0004_u32 as i32;
    const CERT_E_REVOKED: i32 = 0x800B_010C_u32 as i32;
    const CERT_E_UNTRUSTEDROOT: i32 = 0x800B_0109_u32 as i32;
    const CERT_E_CHAINING: i32 = 0x800B_010A_u32 as i32;
    const CRYPT_E_SECURITY_SETTINGS: i32 = 0x8009_2026_u32 as i32;
    match status {
        0 => {
            if from_catalog {
                TrustState::CatalogValid
            } else {
                TrustState::Valid
            }
        }
        TRUST_E_NOSIGNATURE | TRUST_E_SUBJECT_FORM_UNKNOWN | TRUST_E_PROVIDER_UNKNOWN => {
            TrustState::Unsigned
        }
        TRUST_E_BAD_DIGEST | TRUST_E_SUBJECT_NOT_TRUSTED => TrustState::InvalidSignature,
        CERT_E_REVOKED | TRUST_E_EXPLICIT_DISTRUST => TrustState::Revoked,
        CERT_E_UNTRUSTEDROOT | CERT_E_CHAINING => TrustState::UntrustedRoot,
        CRYPT_E_SECURITY_SETTINGS => TrustState::Error("Blocked by security policy".to_owned()),
        code => TrustState::Error(format!("0x{:08X}", code as u32)),
    }
}

/// Parses PE Machine word from leading bytes (`x86`, `x64`, `ARM64`, `ARM`, etc.).
pub fn parse_pe_arch(head: &[u8]) -> Option<&'static str> {
    if head.len() < 0x40 || &head[0..2] != b"MZ" {
        return None;
    }
    let pe_off = u32::from_le_bytes(head[0x3C..0x40].try_into().ok()?) as usize;
    if head.get(pe_off..pe_off + 4)? != b"PE\0\0" {
        return None;
    }
    let machine = u16::from_le_bytes(*head.get(pe_off + 4..pe_off + 6)?.first_chunk()?);
    Some(match machine {
        0x014C => "x86 (32-bit)",
        0x8664 => "x64 (64-bit)",
        0xAA64 => "ARM64",
        0x01C0 | 0x01C4 => "ARM",
        _ => "PE Binary",
    })
}

fn detect_arch(path: &str, ext: &str) -> String {
    if let Ok(mut f) = File::open(path) {
        let mut head = [0u8; 4096];
        if let Ok(n) = f.read(&mut head) {
            if let Some(a) = parse_pe_arch(&head[..n]) {
                return a.to_owned();
            }
        }
    }
    match ext {
        "msi" => "Windows Installer (MSI)".to_owned(),
        "ps1" => "PowerShell Script".to_owned(),
        "cat" => "Security Catalog".to_owned(),
        _ => "Binary".to_owned(),
    }
}

/// Streams a file to compute SHA-256 hex digest off the UI thread with progress + cancel support.
pub fn compute_sha256<F: FnMut(u64, u64)>(
    path: &str,
    cancel: &CancelToken,
    mut on_progress: F,
) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let total = f.metadata().ok()?.len();
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    loop {
        if cancel.is_cancelled() {
            return None;
        }
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        done += n as u64;
        on_progress(done, total);
    }
    let digest = hasher.finalize();
    Some(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// VirusTotal hash-lookup URL (never auto-fetched, opened only on explicit user action).
pub fn virustotal_hash_url(sha256: &str) -> String {
    let clean: String = sha256
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .take(64)
        .collect();
    format!("https://www.virustotal.com/gui/file/{clean}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pe_arch_and_classifies_trust_codes() {
        let mut pe = vec![0u8; 0x90];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        assert_eq!(parse_pe_arch(&pe), Some("x64 (64-bit)"));
        pe[0x84..0x86].copy_from_slice(&0xAA64u16.to_le_bytes());
        assert_eq!(parse_pe_arch(&pe), Some("ARM64"));
        pe[0x84..0x86].copy_from_slice(&0x014Cu16.to_le_bytes());
        assert_eq!(parse_pe_arch(&pe), Some("x86 (32-bit)"));
        assert_eq!(parse_pe_arch(b"bad"), None);

        assert_eq!(classify_wintrust_status(0, false), TrustState::Valid);
        assert_eq!(classify_wintrust_status(0, true), TrustState::CatalogValid);
        assert_eq!(
            classify_wintrust_status(0x800B_0100_u32 as i32, false),
            TrustState::Unsigned
        );
        assert_eq!(
            classify_wintrust_status(0x8009_6010_u32 as i32, false),
            TrustState::InvalidSignature
        );
        assert_eq!(
            classify_wintrust_status(0x800B_010C_u32 as i32, false),
            TrustState::Revoked
        );
        assert_eq!(
            classify_wintrust_status(0x800B_0109_u32 as i32, false),
            TrustState::UntrustedRoot
        );
    }

    #[test]
    fn hashes_sha256_and_checks_real_and_unsigned_exe() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("empty.bin");
        std::fs::write(&f, b"").unwrap();
        let hash = compute_sha256(f.to_str().unwrap(), &CancelToken::default(), |_, _| {}).unwrap();
        assert_eq!(
            hash,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            virustotal_hash_url(&hash),
            format!("https://www.virustotal.com/gui/file/{hash}")
        );

        let fake_exe = dir.path().join("unsigned.exe");
        std::fs::write(&fake_exe, b"MZ\0\0").unwrap();
        let info = inspect_executable(fake_exe.to_str().unwrap()).unwrap();
        assert_eq!(info.trust, TrustState::Unsigned);

        let notepad = r"C:\Windows\System32\notepad.exe";
        if std::path::Path::new(notepad).exists() {
            let np = inspect_executable(notepad).unwrap();
            assert!(matches!(
                np.trust,
                TrustState::Valid | TrustState::CatalogValid
            ));
        }
    }
}
